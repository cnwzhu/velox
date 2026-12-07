//! `WgpuRenderer` 核心 2D SDF 渲染管线（单 RenderPass / 单 Draw Call 合批编码、分数 DPI Pixel Snapping 与提交）。

use ::wgpu;
use std::collections::HashMap;
use std::string::String;
use std::sync::Arc;
use std::vec::Vec;

use crate::display::{measure_char_advance, measure_char_kerning, Rgba8888};
use crate::element::SpriteSource;
use crate::motion::{DrawOp, DrawPayload};
use crate::renderers::software::{
    align_offset_x, compute_scaled_text_box, compute_unoccluded_clip, rasterize_sprite_source,
    split_text_lines, with_spatial_occlusion,
};
use crate::solver::Region;
use crate::style::Color;

use super::atlas::{GlyphAtlas, SpriteAtlas, SpriteCacheKey, GLYPH_ATLAS_INIT_SIZE};
use super::effects_pass::{
    clamp_rect_u32, EffectUniform, GpuEffectsEngine, GpuPassStep, EFFECT_KIND_BACKDROP,
    EFFECT_KIND_BLIT, EFFECT_KIND_COMPOSITE, EFFECT_KIND_EXTERNAL_TEX, EFFECT_KIND_SHADOW_EXTRACT,
};
use super::ramp::GradientRampAtlas;
use super::{
    color_to_f32, make_arc_primitive, make_glyph_primitive, make_quad_primitive,
    make_shadow_primitive, make_sprite_primitive, make_styled_quad_primitive,
    pack_clip_radius_q4, pack_rgba8, pod_as_bytes, snap_bounds, snap_clip, GpuPrimitive,
    GpuPrimitiveExtra, ViewportUniform, IDENTITY_XFORM, KIND_QUAD_U32, PRIM_FLAG_HAS_EXTRA,
};
use crate::paint::{BlendMode, ExternalTextureId, LayerSpec, Paint, StyledQuad};
use crate::renderers::software::{ops_have_layers_or_blend, snap_bounds_region_scaled, snap_clip_region_scaled};

const SDF_WGSL: &str = include_str!("shader.wgsl");
const INITIAL_INSTANCE_CAPACITY: usize = 512;
const INITIAL_EXTRA_CAPACITY: usize = 32;
const MAX_TEXT_LAYOUT_CACHE_ENTRIES: usize = 1024;

#[derive(Copy, Clone, PartialEq, Eq, Hash)]
struct TextLayoutKey {
    text_hash: u64,
    text_len: u32,
    logical_font_size: u8,
    font_size_q4: u16,
    max_width: i16,
    text_flags: u8,
    use_ttf: bool,
}

#[derive(Copy, Clone)]
struct ShapedGlyphPos {
    ch: char,
    rel_x: i16,
    rel_y: i16,
    subpx_x: u8,
}

/// 预绑定图集 UV 与字形偏移的扁平字形缓存项（命中当前 `glyph_atlas.generation` 时零 HashMap 查询直出 64B `GpuPrimitive`）。
#[derive(Copy, Clone)]
struct PackedAtlasGlyph {
    rel_x: i16,
    rel_y: i16,
    width: i16,
    height: i16,
    uv: [f32; 4],
}

struct CachedTextLayout {
    text: String,
    total_h: i16,
    glyphs: Vec<ShapedGlyphPos>,
    packed_atlas_gen: u64,
    packed_glyphs: Vec<PackedAtlasGlyph>,
}

#[inline]
fn hash_layout_text(text: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in text.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[inline]
fn mix_u64(h: &mut u64, v: u64) {
    *h ^= v;
    *h = h.wrapping_mul(0x0100_0000_01b3);
}

#[inline]
fn mix_region(h: &mut u64, r: Region) {
    let packed = ((r.x as u16 as u64) << 48)
        | ((r.y as u16 as u64) << 32)
        | ((r.w as u16 as u64) << 16)
        | (r.h as u16 as u64);
    mix_u64(h, packed);
}

/// 判断逻辑脏矩形切片映射到物理像素并外扩 1px 保护边后，是否与毛玻璃外扩采样区 `[sx, sy, sw, sh]` 相交。
fn dirty_intersects_phys_rect(
    dirty_regions: &[Region],
    sx: u32,
    sy: u32,
    sw: u32,
    sh: u32,
    sf: f32,
) -> bool {
    let bx0 = sx as i64;
    let by0 = sy as i64;
    let bx1 = bx0 + sw as i64;
    let by1 = by0 + sh as i64;
    for &d in dirty_regions {
        if d.is_empty() {
            continue;
        }
        let dx0 = ((d.x as f32) * sf).floor() as i64 - 1;
        let dy0 = ((d.y as f32) * sf).floor() as i64 - 1;
        let dx1 = ((d.right() as f32) * sf).ceil() as i64 + 1;
        let dy1 = ((d.bottom() as f32) * sf).ceil() as i64 + 1;
        if dx0 < bx1 && dx1 > bx0 && dy0 < by1 && dy1 > by0 {
            return true;
        }
    }
    false
}

/// 计算当前毛玻璃之前、落在外扩采样框 `sample_logical` 内的所有背景图元内容特征哈希。
///
/// 若下方存在外部实时视频/雷达纹理（内容可能脱离 `DrawOp` 变更），返回 `None` 禁止跨帧复用以保证实时性。
fn compute_backdrop_underlay_hash(
    ops_before: &[DrawOp<'_>],
    sample_logical: Region,
    clear_color: wgpu::Color,
) -> Option<u64> {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    mix_u64(&mut h, clear_color.r.to_bits());
    mix_u64(&mut h, clear_color.g.to_bits());
    mix_u64(&mut h, clear_color.b.to_bits());
    mix_u64(&mut h, clear_color.a.to_bits());

    for op in ops_before {
        let always_affect = matches!(
            op.payload,
            DrawPayload::PushLayer(_)
                | DrawPayload::PopLayer
                | DrawPayload::ExternalTexture(_)
                | DrawPayload::StyledQuad(_)
        );
        if !always_affect && op.bounds.intersect(sample_logical).is_empty() {
            continue;
        }
        if matches!(op.payload, DrawPayload::ExternalTexture(_))
            && !op.bounds.intersect(sample_logical).is_empty()
        {
            return None;
        }
        if let DrawPayload::StyledQuad(sq) = op.payload {
            if sq.transform.is_none() && op.bounds.intersect(sample_logical).is_empty() {
                continue;
            }
        }
        let snap = op.to_snapshot();
        mix_region(&mut h, snap.effective_bounds);
        mix_region(&mut h, op.clip);
        mix_u64(&mut h, snap.payload_hash as u64);
        match op.payload {
            DrawPayload::SceneCanvas(sc) => {
                mix_u64(&mut h, sc.content_hash() as u64);
            }
            DrawPayload::Vector(vs) => {
                let mut vh = 0x5645_4354u32;
                vs.mix_hash(&mut vh);
                mix_u64(&mut h, vh as u64);
            }
            DrawPayload::DecodedImage(img) => {
                mix_u64(&mut h, img.id.0 as u64);
                mix_u64(&mut h, crate::image_pipeline::image_revision(img.id).unwrap_or(0));
            }
            _ => {}
        }
    }
    Some(h)
}

/// 256 字节对齐的动态 `ViewportUniform` 槽位（供多 Pass 离屏图层共享单个 `viewport_buf`）。
#[repr(C)]
#[derive(Copy, Clone, Debug)]
struct AlignedViewportSlot {
    uniform: ViewportUniform,
    _pad: [u8; 256 - core::mem::size_of::<ViewportUniform>()],
}

impl Default for AlignedViewportSlot {
    fn default() -> Self {
        Self {
            uniform: ViewportUniform::default(),
            _pad: [0u8; 256 - core::mem::size_of::<ViewportUniform>()],
        }
    }
}

const _: () = assert!(core::mem::size_of::<AlignedViewportSlot>() == 256);
const INIT_VIEWPORT_SLOTS: usize = 8;

/// 编码重试原因（任一图集满格触发扩容重编）。
struct AtlasGrowNeed {
    glyph_full: bool,
    sprite_need: Option<(u32, u32)>,
    ramp_full: bool,
}

/// 外部零拷贝 GPU 纹理注册条目（由外部渲染引擎共享 `wgpu::TextureView` 与可选采样器）。
pub(crate) struct ExternalTextureEntry {
    pub(crate) view: wgpu::TextureView,
    pub(crate) sampler: Option<wgpu::Sampler>,
    pub(crate) generation: u64,
}

/// `WgpuRenderer` GPU 与伴随 CPU 缓存字节统计快照（用于四层内存账本剖析）。
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct WgpuMemoryStats {
    pub glyph_atlas_size: u32,
    pub glyph_atlas_bytes: usize,
    pub glyph_atlas_entries: usize,
    pub glyph_atlas_occupancy: f32,
    pub sprite_atlas_size: u32,
    pub sprite_atlas_bytes: usize,
    pub sprite_atlas_entries: usize,
    pub sprite_atlas_occupancy: f32,
    pub ramp_atlas_bytes: usize,
    pub instance_buf_bytes: usize,
    pub uploaded_primitives_cpu_bytes: usize,
    pub layer_pool_targets: usize,
    pub layer_pool_target_bytes: usize,
    pub layer_pool_masks: usize,
    pub layer_pool_mask_bytes: usize,
    pub canvas_scenes: usize,
    pub canvas_gpu_bytes: usize,
    pub slug_cached_glyphs: usize,
    pub slug_gpu_bytes: usize,
    pub slug_last_drawn_glyphs: usize,
    pub text_layout_cache_entries: usize,
    pub backdrop_blur_cache_hits: u64,
    pub backdrop_blur_cache_misses: u64,
}

impl WgpuMemoryStats {
    /// 估算该渲染器持有的全部 GPU 纹理与缓冲总字节。
    #[inline]
    pub const fn total_gpu_bytes(&self) -> usize {
        self.glyph_atlas_bytes
            + self.sprite_atlas_bytes
            + self.ramp_atlas_bytes
            + self.instance_buf_bytes
            + self.layer_pool_target_bytes
            + self.layer_pool_mask_bytes
            + self.canvas_gpu_bytes
            + self.slug_gpu_bytes
    }
}

/// 默认全局 UI `text()` 自动切换至 Slug 2.0 GPU 曲线字形的物理像素字号阈值。
///
/// 小于该阈值的常规小字号 UI 正文继续走 `512×512` `GlyphAtlas`（兼顾片元吞吐与像素网格锐度）；
/// 大于等于该阈值的大字号标题与缩放文本自动走零图集 Slug 2.0 曲线管线，避免撑爆字形图集与触发重光栅化。
pub const DEFAULT_SLUG_TEXT_THRESHOLD_PX: f32 = 28.0;

/// 1:1 逐像素全屏三角形上屏 Blit 着色器（`textureLoad` 零采样插值）：
/// 规避部分 GPU 驱动（如 NVIDIA RTX DX12）在两个 `RENDER_ATTACHMENT` 纹理间执行
/// `CopyTextureRegion`（`copy_texture_to_texture`）时因硬件 DCC 压缩瓦片误解导致的 1–2px 边框断缝。
const PRESENT_BLIT_WGSL: &str = r#"
@group(0) @binding(0) var src_tex: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(3.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    return vec4<f32>(pos[vid], 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return textureLoad(src_tex, vec2<i32>(pos.xy), 0);
}
"#;

struct PresentBlitPipeline {
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
}

/// 自研轻量级 `wgpu` 2D SDF 渲染管线核心（绑定任意目标 `TextureView` 即可渲染）。
pub struct WgpuRenderer {
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
    present_blit: Option<PresentBlitPipeline>,
    scroll_scratch_tex: Option<(wgpu::Texture, u32, u32)>,
    viewport_buf: wgpu::Buffer,
    viewport_capacity: usize,
    viewport_slots: Vec<AlignedViewportSlot>,
    last_viewport_slot0: Option<[u32; 4]>,
    instance_buf: wgpu::Buffer,
    instance_capacity: usize,
    extra_buf: wgpu::Buffer,
    extra_capacity: usize,
    extra_prims: Vec<GpuPrimitiveExtra>,
    uploaded_extra_prims: Vec<GpuPrimitiveExtra>,
    extra_buf_dirty_all: bool,
    sampler: wgpu::Sampler,
    linear_sampler: wgpu::Sampler,
    glyph_atlas: GlyphAtlas,
    sprite_atlas: SpriteAtlas,
    ramp_atlas: GradientRampAtlas,
    effects: Option<GpuEffectsEngine>,
    canvas_engine: Option<super::canvas_pipeline::CanvasGpuEngine>,
    /// 面向全局 UI `text()` 的懒初始化 Slug 2.0 GPU 曲线字形子引擎（默认物理字号 `>= 28px` 启用）。
    ui_slug_engine: Option<super::slug_glyph::SlugTextEngine>,
    /// 全局 UI `text()` 路由至 Slug 2.0 的物理字号阈值（像素）。
    slug_text_threshold_px: f32,
    /// 单 Pass 路径的 Z-order 交错分段：`(prim_start, prim_end, slug_start, slug_end)`（无 Slug 文本时为空，零开销）。
    ui_slug_segments: Vec<(u32, u32, u32, u32)>,
    pipeline_cache: Option<Arc<super::pso_cache::DiskPipelineCache>>,
    bg_slug_rx: Option<std::sync::mpsc::Receiver<super::slug_glyph::SlugTextEngine>>,
    bg_effects_rx: Option<std::sync::mpsc::Receiver<GpuEffectsEngine>>,
    bg_canvas_rx: Option<std::sync::mpsc::Receiver<super::canvas_pipeline::CanvasGpuEngine>>,
    external_textures: HashMap<ExternalTextureId, ExternalTextureEntry>,
    next_external_id: u32,
    next_external_gen: u64,
    target_format: wgpu::TextureFormat,
    primitives: Vec<GpuPrimitive>,
    /// 上一帧已上传到 GPU `instance_buf` 的实例镜像，用于增量局部区间 `queue.write_buffer`。
    uploaded_primitives: Vec<GpuPrimitive>,
    instance_buf_dirty_all: bool,
    last_uploaded_instance_bytes: usize,
    sprite_scratch: Vec<Rgba8888>,
    #[cfg(not(target_endian = "little"))]
    sprite_bytes_scratch: Vec<u8>,
    text_layout_cache: HashMap<TextLayoutKey, (u64, Arc<CachedTextLayout>)>,
    text_layout_epoch: u64,
    text_layout_hits: u64,
    target_is_srgb: bool,
    lcd_subpixel: bool,
    /// 调用方已对本帧 `ops` 执行过前向遮挡预裁剪（如 `VeloxEngine::cached_draw_ops()`）时为 `true`，
    /// 跳过 GPU 侧二次 `SpatialOcclusionGrid` 建网与遮挡查询。
    ops_pre_occluded: bool,
}

impl WgpuRenderer {
    /// 基于已有 `wgpu::Device` 与目标表面像素格式创建 2D SDF 渲染管线。
    pub fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> Self {
        Self::new_with_options(device, target_format, None, false)
    }

    /// 基于已有 `wgpu::Device`、目标表面像素格式与可选持久化磁盘 `PipelineCache` 创建 2D SDF 渲染管线（默认单源灰度抗锯齿）。
    pub(crate) fn new_with_cache(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        pipeline_cache: Option<Arc<super::pso_cache::DiskPipelineCache>>,
    ) -> Self {
        Self::new_with_options(device, target_format, pipeline_cache, false)
    }

    /// 面向桌面窗口创建启用硬件 ClearType LCD RGB 亚像素抗锯齿（`DUAL_SOURCE_BLENDING`）的 2D SDF 渲染管线；
    /// 若硬件或特性不支持则自动零感回退至单源灰度抗锯齿。
    pub(crate) fn new_window_with_cache(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        pipeline_cache: Option<Arc<super::pso_cache::DiskPipelineCache>>,
    ) -> Self {
        Self::new_with_options(device, target_format, pipeline_cache, true)
    }

    pub(crate) fn new_with_options(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        pipeline_cache: Option<Arc<super::pso_cache::DiskPipelineCache>>,
        request_lcd_subpixel: bool,
    ) -> Self {
        let trace = std::env::var_os("VELOX_STARTUP_TRACE").is_some();
        let t0 = std::time::Instant::now();
        let lcd_subpixel = request_lcd_subpixel
            && cfg!(feature = "swash")
            && device
                .features()
                .contains(wgpu::Features::DUAL_SOURCE_BLENDING)
            && std::env::var("VELOX_DISABLE_LCD_TEXT")
                .map(|v| v == "0" || v.is_empty())
                .unwrap_or(true);
        let shader_src = if lcd_subpixel {
            let mut s = String::with_capacity(SDF_WGSL.len() + 256);
            s.push_str("enable dual_source_blending;\n");
            s.push_str(SDF_WGSL);
            s.push_str(
                "\nstruct DualFragOut {\n    @location(0) @blend_src(0) color: vec4<f32>,\n    @location(0) @blend_src(1) blend: vec4<f32>,\n};\n@fragment\nfn fs_main(in: VsOut) -> DualFragOut {\n    let r = fs_eval(in);\n    return DualFragOut(r.color, r.mask);\n}\n",
            );
            s
        } else {
            let mut s = String::with_capacity(SDF_WGSL.len() + 128);
            s.push_str(SDF_WGSL);
            s.push_str(
                "\n@fragment\nfn fs_main(in: VsOut) -> @location(0) vec4<f32> {\n    return fs_eval(in).color;\n}\n",
            );
            s
        };
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(if lcd_subpixel {
                "velox_wgpu_2d_shader_lcd"
            } else {
                "velox_wgpu_2d_shader"
            }),
            source: wgpu::ShaderSource::Wgsl(shader_src.into()),
        });
        let t_shader = t0.elapsed();

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("velox_wgpu_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(
                            core::mem::size_of::<ViewportUniform>() as u64,
                        ),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("velox_wgpu_pipeline_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let blend_state = if lcd_subpixel {
            wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::OneMinusSrc1,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::OneMinusSrc1Alpha,
                    operation: wgpu::BlendOperation::Add,
                },
            }
        } else {
            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING
        };

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(if lcd_subpixel {
                "velox_wgpu_2d_pipeline_lcd"
            } else {
                "velox_wgpu_2d_pipeline"
            }),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(blend_state),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: pipeline_cache.as_deref().map(|c| c.wgpu_cache()),
        });
        let t_pso = t0.elapsed();
        if let Some(c) = &pipeline_cache {
            c.persist();
        }
        if trace {
            std::println!(
                "[VELOX_STARTUP_TRACE]   pipeline detail: create_shader_module={:.1}ms, create_render_pipeline=+{:.1}ms, pso_cache_hit={}",
                t_shader.as_secs_f64() * 1000.0,
                (t_pso - t_shader).as_secs_f64() * 1000.0,
                pipeline_cache.as_ref().is_some_and(|c| c.loaded_from_disk()),
            );
        }

        let viewport_buf = Self::create_viewport_buffer(device, INIT_VIEWPORT_SLOTS);
        let instance_buf = Self::create_instance_buffer(device, INITIAL_INSTANCE_CAPACITY);
        let extra_buf = Self::create_extra_buffer(device, INITIAL_EXTRA_CAPACITY);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("velox_atlas_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let linear_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("velox_linear_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let glyph_atlas = GlyphAtlas::new(device, GLYPH_ATLAS_INIT_SIZE, lcd_subpixel);
        let sprite_atlas = SpriteAtlas::new(device, 1);
        let ramp_atlas = GradientRampAtlas::new(device);
        let bind_group = Self::create_bind_group(
            device,
            &bind_group_layout,
            &viewport_buf,
            &instance_buf,
            &extra_buf,
            &glyph_atlas.view,
            &sprite_atlas.view,
            &sampler,
            &ramp_atlas.view,
            &linear_sampler,
        );

        Self {
            pipeline,
            bind_group_layout,
            bind_group,
            present_blit: None,
            scroll_scratch_tex: None,
            viewport_buf,
            viewport_capacity: INIT_VIEWPORT_SLOTS,
            viewport_slots: Vec::with_capacity(INIT_VIEWPORT_SLOTS),
            last_viewport_slot0: None,
            instance_buf,
            instance_capacity: INITIAL_INSTANCE_CAPACITY,
            extra_buf,
            extra_capacity: INITIAL_EXTRA_CAPACITY,
            extra_prims: Vec::with_capacity(INITIAL_EXTRA_CAPACITY),
            uploaded_extra_prims: Vec::new(),
            extra_buf_dirty_all: true,
            sampler,
            linear_sampler,
            glyph_atlas,
            sprite_atlas,
            ramp_atlas,
            effects: None,
            canvas_engine: None,
            ui_slug_engine: None,
            slug_text_threshold_px: DEFAULT_SLUG_TEXT_THRESHOLD_PX,
            ui_slug_segments: Vec::new(),
            pipeline_cache,
            bg_slug_rx: None,
            bg_effects_rx: None,
            bg_canvas_rx: None,
            external_textures: HashMap::new(),
            next_external_id: 1,
            next_external_gen: 1,
            target_format,
            primitives: Vec::with_capacity(INITIAL_INSTANCE_CAPACITY),
            uploaded_primitives: Vec::with_capacity(INITIAL_INSTANCE_CAPACITY),
            instance_buf_dirty_all: true,
            last_uploaded_instance_bytes: 0,
            sprite_scratch: Vec::new(),
            #[cfg(not(target_endian = "little"))]
            sprite_bytes_scratch: Vec::new(),
            text_layout_cache: HashMap::with_capacity(64),
            text_layout_epoch: 0,
            text_layout_hits: 0,
            target_is_srgb: target_format.is_srgb(),
            lcd_subpixel,
            ops_pre_occluded: false,
        }
    }

    fn create_viewport_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("velox_wgpu_viewport"),
            size: (capacity.max(1) * core::mem::size_of::<AlignedViewportSlot>()) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn create_instance_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("velox_wgpu_instances"),
            size: (capacity.max(1) * core::mem::size_of::<GpuPrimitive>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn create_extra_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("velox_wgpu_extra_prims"),
            size: (capacity.max(1) * core::mem::size_of::<GpuPrimitiveExtra>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_bind_group(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        viewport_buf: &wgpu::Buffer,
        instance_buf: &wgpu::Buffer,
        extra_buf: &wgpu::Buffer,
        glyph_view: &wgpu::TextureView,
        sprite_view: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
        ramp_view: &wgpu::TextureView,
        linear_sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("velox_wgpu_bg"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: viewport_buf,
                        offset: 0,
                        size: wgpu::BufferSize::new(core::mem::size_of::<ViewportUniform>() as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: instance_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(glyph_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(sprite_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(ramp_view),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::Sampler(linear_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: extra_buf.as_entire_binding(),
                },
            ],
        })
    }

    /// 返回当前是否已启用硬件 ClearType LCD RGB 亚像素抗锯齿（`DUAL_SOURCE_BLENDING`）。
    #[inline]
    pub const fn lcd_subpixel_enabled(&self) -> bool {
        self.lcd_subpixel
    }

    /// 返回最近一帧合批提交的 [`GpuPrimitive`] 实例数量。
    #[inline]
    pub fn last_primitive_count(&self) -> usize {
        self.uploaded_primitives.len()
    }

    /// 返回当前字形图集与精灵图集的物理像素边长 `(glyph_size, sprite_size)`。
    #[inline]
    pub const fn atlas_sizes(&self) -> (u32, u32) {
        (self.glyph_atlas.width, self.sprite_atlas.width)
    }

    /// 返回静态精灵跨帧驻留缓存累计命中次数。
    #[inline]
    pub const fn sprite_cache_hits(&self) -> u64 {
        self.sprite_atlas.cache_hits
    }

    /// 返回跨帧文本行排版缓存（`TextLayoutCache`）累计命中次数。
    #[inline]
    pub const fn text_layout_cache_hits(&self) -> u64 {
        self.text_layout_hits
    }

    /// 返回跨帧文本行排版缓存当前驻留条目数。
    #[inline]
    pub fn text_layout_cache_len(&self) -> usize {
        self.text_layout_cache.len()
    }

    /// 注册一张外部零拷贝 GPU 纹理（如海图、雷达、视频解码器或 3D 视口产出的 `wgpu::TextureView`），
    /// 返回可供 `div().external_texture(id)` 或 `SurfaceCanvas` 引用的句柄 ID。
    pub fn register_external_texture(
        &mut self,
        view: wgpu::TextureView,
        sampler: Option<wgpu::Sampler>,
    ) -> ExternalTextureId {
        let mut id = self.next_external_id;
        while id == 0 || self.external_textures.contains_key(&ExternalTextureId(id)) {
            id = id.wrapping_add(1);
        }
        self.next_external_id = id.wrapping_add(1).max(1);
        let generation = self.next_external_gen;
        self.next_external_gen = self.next_external_gen.wrapping_add(1).max(1);
        let tex_id = ExternalTextureId(id);
        self.external_textures.insert(
            tex_id,
            ExternalTextureEntry {
                view,
                sampler,
                generation,
            },
        );
        tex_id
    }

    /// 按显式 ID 注册或替换外部零拷贝 GPU 纹理（便于固定槽位号与跨语言 FFI 绑定）。
    pub fn register_external_texture_with_id(
        &mut self,
        id: ExternalTextureId,
        view: wgpu::TextureView,
        sampler: Option<wgpu::Sampler>,
    ) {
        let generation = self.next_external_gen;
        self.next_external_gen = self.next_external_gen.wrapping_add(1).max(1);
        self.external_textures.insert(
            id,
            ExternalTextureEntry {
                view,
                sampler,
                generation,
            },
        );
    }

    /// 原地更新已注册外部纹理的 `wgpu::TextureView`（如外部引擎 Resize 或双缓冲翻页时调用）。
    pub fn update_external_texture(&mut self, id: ExternalTextureId, view: wgpu::TextureView) -> bool {
        if let Some(entry) = self.external_textures.get_mut(&id) {
            entry.view = view;
            let generation = self.next_external_gen;
            self.next_external_gen = self.next_external_gen.wrapping_add(1).max(1);
            entry.generation = generation;
            true
        } else {
            false
        }
    }

    /// 注销外部零拷贝纹理槽位并释放 `TextureView` 引用。
    pub fn unregister_external_texture(&mut self, id: ExternalTextureId) -> bool {
        self.external_textures.remove(&id).is_some()
    }

    /// 返回当前已注册的外部零拷贝 GPU 纹理数量。
    #[inline]
    pub fn external_texture_count(&self) -> usize {
        self.external_textures.len()
    }

    /// 返回当前离屏图层纹理池占用的估算 GPU 显存字节数（无特效子引擎时为 `0`）。
    #[inline]
    pub fn layer_pool_bytes(&self) -> usize {
        self.effects.as_ref().map(|fx| fx.pool.target_bytes()).unwrap_or(0)
    }

    /// 返回当前离屏图层纹理池中驻留的纹理数量。
    #[inline]
    pub fn layer_pool_target_count(&self) -> usize {
        self.effects.as_ref().map(|fx| fx.pool.target_count()).unwrap_or(0)
    }

    /// 返回当前 SVG Path 遮罩缓存占用的估算 GPU 显存字节数。
    #[inline]
    pub fn layer_mask_cache_bytes(&self) -> usize {
        self.effects.as_ref().map(|fx| fx.pool.mask_bytes()).unwrap_or(0)
    }

    /// 返回当前 SVG Path 遮罩缓存驻留的条目数量。
    #[inline]
    pub fn layer_mask_cache_count(&self) -> usize {
        self.effects.as_ref().map(|fx| fx.pool.mask_count()).unwrap_or(0)
    }

    /// 返回内部已加载的持久化磁盘 PSO 缓存是否命中（仅在支持 `Features::PIPELINE_CACHE` 的后端上为 `true`）。
    #[inline]
    pub fn pso_cache_loaded_from_disk(&self) -> bool {
        self.pipeline_cache
            .as_ref()
            .is_some_and(|c| c.loaded_from_disk())
    }

    /// 在低优先级后台线程异步预编译 `SlugTextEngine`（大字号矢量曲线文本）、`GpuEffectsEngine`（Dual Kawase / 混合模式）
    /// 与 `CanvasGpuEngine` PSO，首屏不阻塞且消除首次切换至大标题/特效/画布页时的主线程同步编译卡顿。
    pub fn spawn_background_pipeline_warmup(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let need_slug = self.ui_slug_engine.is_none() && self.bg_slug_rx.is_none();
        let need_effects = self.effects.is_none() && self.bg_effects_rx.is_none();
        let need_canvas = self.canvas_engine.is_none() && self.bg_canvas_rx.is_none();
        if !need_slug && !need_effects && !need_canvas {
            return;
        }
        struct WarmupPayload {
            device: wgpu::Device,
            queue: wgpu::Queue,
            fmt: wgpu::TextureFormat,
            cache: Option<Arc<super::pso_cache::DiskPipelineCache>>,
            slug_tx: Option<std::sync::mpsc::Sender<super::slug_glyph::SlugTextEngine>>,
            fx_tx: Option<std::sync::mpsc::Sender<GpuEffectsEngine>>,
            cv_tx: Option<std::sync::mpsc::Sender<super::canvas_pipeline::CanvasGpuEngine>>,
        }
        // SAFETY: `wgpu::Device`/`Queue` 底层均为 `Arc` 跨线程安全句柄，显式实现避免 `wgpu 30` 深层 `Hub` 递归校验警告。
        unsafe impl Send for WarmupPayload {}

        let payload = WarmupPayload {
            device: device.clone(),
            queue: queue.clone(),
            fmt: self.target_format,
            cache: self.pipeline_cache.clone(),
            slug_tx: if need_slug {
                let (tx, rx) = std::sync::mpsc::channel();
                self.bg_slug_rx = Some(rx);
                Some(tx)
            } else {
                None
            },
            fx_tx: if need_effects {
                let (tx, rx) = std::sync::mpsc::channel();
                self.bg_effects_rx = Some(rx);
                Some(tx)
            } else {
                None
            },
            cv_tx: if need_canvas {
                let (tx, rx) = std::sync::mpsc::channel();
                self.bg_canvas_rx = Some(rx);
                Some(tx)
            } else {
                None
            },
        };

        let _ = std::thread::Builder::new()
            .name(String::from("velox-pso-warmup"))
            .stack_size(512 * 1024)
            .spawn(move || {
                let payload = payload;
                let trace = std::env::var_os("VELOX_STARTUP_TRACE").is_some();
                let t0 = std::time::Instant::now();
                let raw_cache = payload.cache.as_deref().map(|c| c.wgpu_cache());
                if let Some(tx) = payload.slug_tx {
                    let slug = super::slug_glyph::SlugTextEngine::new(
                        &payload.device,
                        payload.fmt,
                        raw_cache,
                    );
                    if let Some(c) = &payload.cache {
                        c.persist();
                    }
                    let _ = tx.send(slug);
                }
                let t_slug = t0.elapsed();
                if let Some(tx) = payload.fx_tx {
                    let fx = GpuEffectsEngine::new(
                        &payload.device,
                        &payload.queue,
                        payload.fmt,
                        raw_cache,
                    );
                    if let Some(c) = &payload.cache {
                        c.persist();
                    }
                    let _ = tx.send(fx);
                }
                let t_fx = t0.elapsed();
                if let Some(tx) = payload.cv_tx {
                    let cv = super::canvas_pipeline::CanvasGpuEngine::new(
                        &payload.device,
                        payload.fmt,
                        raw_cache,
                    );
                    if let Some(c) = &payload.cache {
                        c.persist();
                    }
                    let _ = tx.send(cv);
                }
                if trace {
                    let t_all = t0.elapsed();
                    std::println!(
                        "[VELOX_STARTUP_TRACE] async bg sub-pipeline warmup: slug={:.1}ms, effects=+{:.1}ms, canvas=+{:.1}ms, total={:.1}ms",
                        t_slug.as_secs_f64() * 1000.0,
                        (t_fx - t_slug).as_secs_f64() * 1000.0,
                        (t_all - t_fx).as_secs_f64() * 1000.0,
                        t_all.as_secs_f64() * 1000.0,
                    );
                }
            });
    }

    /// 非阻塞收割已在后台线程预热完毕的曲线字形、特效与画布子引擎（0.0ms）。
    pub(crate) fn poll_warmed_subengines(&mut self) {
        if self.ui_slug_engine.is_none() {
            if let Some(rx) = &self.bg_slug_rx {
                match rx.try_recv() {
                    Ok(slug) => {
                        self.ui_slug_engine = Some(slug);
                        self.bg_slug_rx = None;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        self.bg_slug_rx = None;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                }
            }
        }
        if self.effects.is_none() {
            if let Some(rx) = &self.bg_effects_rx {
                match rx.try_recv() {
                    Ok(fx) => {
                        self.effects = Some(fx);
                        self.bg_effects_rx = None;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        self.bg_effects_rx = None;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                }
            }
        }
        if self.canvas_engine.is_none() {
            if let Some(rx) = &self.bg_canvas_rx {
                match rx.try_recv() {
                    Ok(cv) => {
                        self.canvas_engine = Some(cv);
                        self.bg_canvas_rx = None;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        self.bg_canvas_rx = None;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                }
            }
        }
    }

    /// 确保 `ui_slug_engine` 已就绪：若后台预热线程已在编译中，直接收割复用而绝不重复同步编译第二份。
    fn ensure_ui_slug_engine(&mut self, device: &wgpu::Device) {
        self.poll_warmed_subengines();
        if self.ui_slug_engine.is_some() {
            return;
        }
        if let Some(rx) = self.bg_slug_rx.take() {
            if let Ok(slug) = rx.recv() {
                self.ui_slug_engine = Some(slug);
                return;
            }
        }
        let raw_cache = self.pipeline_cache.as_deref().map(|c| c.wgpu_cache());
        self.ui_slug_engine = Some(super::slug_glyph::SlugTextEngine::new(
            device,
            self.target_format,
            raw_cache,
        ));
        if let Some(c) = &self.pipeline_cache {
            c.persist();
        }
    }

    /// 确保 `effects` 已就绪：若后台预热线程已在编译中，直接收割复用而绝不重复同步编译第二份。
    fn ensure_effects_engine(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        self.poll_warmed_subengines();
        if self.effects.is_some() {
            return;
        }
        if let Some(rx) = self.bg_effects_rx.take() {
            if let Ok(fx) = rx.recv() {
                self.effects = Some(fx);
                return;
            }
        }
        let raw_cache = self.pipeline_cache.as_deref().map(|c| c.wgpu_cache());
        self.effects = Some(GpuEffectsEngine::new(
            device,
            queue,
            self.target_format,
            raw_cache,
        ));
        if let Some(c) = &self.pipeline_cache {
            c.persist();
        }
    }

    /// 确保 `canvas_engine` 已就绪：若后台预热线程已在编译中，直接收割复用而绝不重复同步编译第二份。
    fn ensure_canvas_engine(&mut self, device: &wgpu::Device) {
        self.poll_warmed_subengines();
        if self.canvas_engine.is_some() {
            return;
        }
        if let Some(rx) = self.bg_canvas_rx.take() {
            if let Ok(cv) = rx.recv() {
                self.canvas_engine = Some(cv);
                return;
            }
        }
        let raw_cache = self.pipeline_cache.as_deref().map(|c| c.wgpu_cache());
        self.canvas_engine = Some(super::canvas_pipeline::CanvasGpuEngine::new(
            device,
            self.target_format,
            raw_cache,
        ));
        if let Some(c) = &self.pipeline_cache {
            c.persist();
        }
    }

    /// 等待后台子管线预热线程完成并收割结果（主要用于测试基准验证或应用显式预热屏障）。
    pub fn wait_background_pipeline_warmup(&mut self) {
        if let Some(rx) = self.bg_slug_rx.take() {
            if let Ok(slug) = rx.recv() {
                if self.ui_slug_engine.is_none() {
                    self.ui_slug_engine = Some(slug);
                }
            }
        }
        if let Some(rx) = self.bg_effects_rx.take() {
            if let Ok(fx) = rx.recv() {
                if self.effects.is_none() {
                    self.effects = Some(fx);
                }
            }
        }
        if let Some(rx) = self.bg_canvas_rx.take() {
            if let Ok(cv) = rx.recv() {
                if self.canvas_engine.is_none() {
                    self.canvas_engine = Some(cv);
                }
            }
        }
    }

    /// 返回跨帧毛玻璃（`backdrop-filter`）模糊小纹理缓存命中与未命中统计 `(hits, misses)`。
    #[inline]
    pub fn backdrop_blur_cache_stats(&self) -> (u64, u64) {
        self.effects
            .as_ref()
            .map(|fx| fx.pool.backdrop_cache_stats())
            .unwrap_or((0, 0))
    }

    /// 配置全局 UI `text()` 自动路由至 Slug 2.0 矢量字形的物理像素字号阈值（默认 `28.0 px`）。
    ///
    /// - 默认 `28.0`：大字号标题（`>= 28px`）走零图集 Slug 2.0 曲线管线，小字号正文保留 `GlyphAtlas`；
    /// - 设为 `0.0`：全部常规 UI `text()` 走 Slug 2.0 渲染（便于全量矢量 A/B 对比）；
    /// - 设为 `f32::INFINITY`：全部回退至位图图集。
    #[inline]
    pub fn set_slug_text_threshold_px(&mut self, threshold_px: f32) {
        self.slug_text_threshold_px = threshold_px.max(0.0);
    }

    /// 查询当前全局 UI `text()` 路由至 Slug 2.0 矢量字形的物理字号阈值（像素）。
    #[inline]
    pub const fn slug_text_threshold_px(&self) -> f32 {
        self.slug_text_threshold_px
    }

    /// 返回当前 `WgpuRenderer` 各子池（字形/精灵/渐变图集、实例缓冲、离屏图层池、Canvas 场景缓冲与共享 Slug 曲线池）完整内存快照。
    pub fn memory_stats(&self) -> WgpuMemoryStats {
        let (canvas_scenes, canvas_gpu_bytes) = self
            .canvas_engine
            .as_ref()
            .map(|c| (c.scene_count(), c.total_gpu_bytes()))
            .unwrap_or((0, 0));
        let (slug_cached_glyphs, slug_gpu_bytes, slug_last_drawn_glyphs) = self
            .ui_slug_engine
            .as_ref()
            .map(|s| (s.cached_glyph_count(), s.gpu_bytes(), s.last_drawn_glyphs()))
            .unwrap_or((0, 0, 0));
        let (backdrop_blur_cache_hits, backdrop_blur_cache_misses) = self.backdrop_blur_cache_stats();
        WgpuMemoryStats {
            glyph_atlas_size: self.glyph_atlas.width,
            glyph_atlas_bytes: self.glyph_atlas.gpu_bytes(),
            glyph_atlas_entries: self.glyph_atlas.entry_count(),
            glyph_atlas_occupancy: self.glyph_atlas.occupancy_ratio(),
            sprite_atlas_size: self.sprite_atlas.width,
            sprite_atlas_bytes: self.sprite_atlas.gpu_bytes(),
            sprite_atlas_entries: self.sprite_atlas.entry_count(),
            sprite_atlas_occupancy: self.sprite_atlas.occupancy_ratio(),
            ramp_atlas_bytes: (super::ramp::RAMP_WIDTH as usize)
                .saturating_mul(self.ramp_atlas.rows as usize)
                .saturating_mul(4),
            instance_buf_bytes: self
                .instance_capacity
                .saturating_mul(core::mem::size_of::<GpuPrimitive>())
                .saturating_add(
                    self.extra_capacity
                        .saturating_mul(core::mem::size_of::<GpuPrimitiveExtra>()),
                ),
            uploaded_primitives_cpu_bytes: self
                .uploaded_primitives
                .capacity()
                .saturating_add(self.primitives.capacity())
                .saturating_mul(core::mem::size_of::<GpuPrimitive>())
                .saturating_add(
                    self.extra_prims
                        .capacity()
                        .saturating_add(self.uploaded_extra_prims.capacity())
                        .saturating_mul(core::mem::size_of::<GpuPrimitiveExtra>()),
                ),
            layer_pool_targets: self.layer_pool_target_count(),
            layer_pool_target_bytes: self.layer_pool_bytes(),
            layer_pool_masks: self.layer_mask_cache_count(),
            layer_pool_mask_bytes: self.layer_mask_cache_bytes(),
            canvas_scenes,
            canvas_gpu_bytes,
            slug_cached_glyphs,
            slug_gpu_bytes,
            slug_last_drawn_glyphs,
            text_layout_cache_entries: self.text_layout_cache.len(),
            backdrop_blur_cache_hits,
            backdrop_blur_cache_misses,
        }
    }

    /// 主动回收渲染器在峰值大页之后的冷文本排版缓存、临时精灵草稿与多余 CPU 实例缓冲容量。
    pub fn trim_idle_memory(&mut self) {
        let keep_prims = self.uploaded_primitives.len().max(INITIAL_INSTANCE_CAPACITY);
        self.primitives.clear();
        self.primitives.shrink_to(keep_prims);
        self.uploaded_primitives.shrink_to(keep_prims);
        let keep_extra = self.uploaded_extra_prims.len().max(INITIAL_EXTRA_CAPACITY);
        self.extra_prims.clear();
        self.extra_prims.shrink_to(keep_extra);
        self.uploaded_extra_prims.shrink_to(keep_extra);
        self.sprite_scratch.clear();
        self.sprite_scratch.shrink_to(0);
        self.scroll_scratch_tex = None;
        let cur_epoch = self.text_layout_epoch;
        self.text_layout_cache
            .retain(|_, (last_used, _)| cur_epoch.saturating_sub(*last_used) <= 16);
        self.text_layout_cache.shrink_to(self.text_layout_cache.len().max(64));
        if let Some(fx) = &mut self.effects {
            if fx.pool.trim_all_idle() {
                fx.prune_stale_bind_groups();
            }
        }
    }

    /// 配置离屏图层纹理池的空闲字节预算（超出时在帧末按 LRU 立即回收）。
    pub fn set_layer_pool_idle_budget(&mut self, bytes: usize) {
        if let Some(fx) = &mut self.effects {
            if fx.pool.set_idle_target_budget_bytes(bytes) {
                fx.prune_stale_bind_groups();
            }
        }
    }

    /// 配置离屏图层纹理池的最大闲置帧数（切回普通页超过该帧数后自动回收）。
    pub fn set_layer_pool_idle_max_age_frames(&mut self, frames: u64) {
        if let Some(fx) = &mut self.effects {
            if fx.pool.set_idle_target_max_age_frames(frames) {
                fx.prune_stale_bind_groups();
            }
        }
    }

    /// 配置 SVG Path 遮罩缓存的显存字节预算。
    pub fn set_layer_mask_cache_budget(&mut self, bytes: usize) {
        if let Some(fx) = &mut self.effects {
            if fx.pool.set_mask_budget_bytes(bytes) {
                fx.prune_stale_bind_groups();
            }
        }
    }

    /// 视口尺寸缩小或变更时调用，立即回收远大于新视口的空闲离屏大纹理。
    pub fn on_viewport_resized(&mut self, phys_width: u32, phys_height: u32) {
        if let Some(fx) = &mut self.effects {
            fx.on_viewport_resized(phys_width, phys_height);
        }
    }

    /// 后台化或收到内存警告时主动回收全部空闲 GPU 离屏纹理、SVG 遮罩缓存与 Canvas 场景缓冲。
    pub fn trim_gpu_memory(&mut self) {
        if let Some(fx) = &mut self.effects {
            fx.trim_idle_all();
        }
        if let Some(canvas) = &mut self.canvas_engine {
            canvas.trim_idle_scenes();
        }
    }

    /// 返回最近一帧增量上传至 GPU `instance_buf` 的实际字节数（用于观测增量上传收益）。
    #[inline]
    pub fn last_uploaded_instance_bytes(&self) -> usize {
        self.last_uploaded_instance_bytes
    }

    /// 显式移除并释放指定 `SceneCanvas` 场景的 GPU 显存缓冲。
    #[inline]
    pub fn remove_canvas_scene(&mut self, scene_id: crate::canvas_scene::StaticSceneId) -> bool {
        self.canvas_engine
            .as_mut()
            .is_some_and(|c| c.remove_scene(scene_id))
    }

    /// 返回 `CanvasGpuEngine` 当前缓存的所有场景 GPU 显存总字节数。
    #[inline]
    pub fn canvas_cache_bytes(&self) -> usize {
        self.canvas_engine
            .as_ref()
            .map(|c| c.total_gpu_bytes())
            .unwrap_or(0)
    }

    /// 返回 `CanvasGpuEngine` 当前缓存的场景数量。
    #[inline]
    pub fn canvas_scene_count(&self) -> usize {
        self.canvas_engine
            .as_ref()
            .map(|c| c.scene_count())
            .unwrap_or(0)
    }

    /// 返回最近一次 `SceneCanvas` 动态状态增量上传的实际字节数。
    #[inline]
    pub fn canvas_last_state_upload_bytes(&self) -> usize {
        self.canvas_engine
            .as_ref()
            .map(|c| c.last_state_upload_bytes())
            .unwrap_or(0)
    }

    /// 配置 `CanvasGpuEngine` 空闲场景显存预算（超出时按 LRU 淘汰切走的旧场景）。
    #[inline]
    pub fn set_canvas_idle_budget(&mut self, bytes: usize) {
        if let Some(c) = &mut self.canvas_engine {
            c.set_idle_budget_bytes(bytes);
        }
    }

    /// 配置 `CanvasGpuEngine` 空闲场景最大存活帧数。
    #[inline]
    pub fn set_canvas_idle_max_age_frames(&mut self, frames: u64) {
        if let Some(c) = &mut self.canvas_engine {
            c.set_idle_max_age_frames(frames);
        }
    }

    #[inline]
    fn write_buffer_direct(queue: &wgpu::Queue, buffer: &wgpu::Buffer, offset: u64, bytes: &[u8]) {
        if let Some(size) = wgpu::BufferSize::new(bytes.len() as u64) {
            if let Some(mut view) = queue.write_buffer_with(buffer, offset, size) {
                view.copy_from_slice(bytes);
                return;
            }
            queue.write_buffer(buffer, offset, bytes);
        }
    }

    #[inline]
    fn sync_viewport_slot0(&mut self, queue: &wgpu::Queue, pw: u32, ph: u32) {
        let key = [
            pw,
            ph,
            self.target_is_srgb as u32,
            self.lcd_subpixel as u32,
        ];
        if self.last_viewport_slot0 == Some(key) {
            return;
        }
        let uniform = ViewportUniform {
            size: [pw as f32, ph as f32],
            is_srgb: if self.target_is_srgb { 1.0 } else { 0.0 },
            lcd_glyph: if self.lcd_subpixel { 1.0 } else { 0.0 },
        };
        Self::write_buffer_direct(queue, &self.viewport_buf, 0, pod_as_bytes(&[uniform]));
        self.last_viewport_slot0 = Some(key);
    }

    /// 将当前帧 `self.primitives` 增量同步至 GPU `instance_buf`：
    /// - 新建或扩容缓冲时经 `write_buffer_with` 零二次拷贝直写 Staging 缓冲；
    /// - 稳态帧按 192B 实例逐项位级比对，合并相邻变更区间（间隙 <= 16 项），仅对实际改动区间局部直写。
    fn sync_instance_buffer(&mut self, queue: &wgpu::Queue) {
        const INSTANCE_STRIDE: usize = core::mem::size_of::<GpuPrimitive>();
        const INSTANCE_MERGE_GAP: usize = 16;

        let new_len = self.primitives.len();
        if new_len == 0 {
            self.uploaded_primitives.clear();
            self.last_uploaded_instance_bytes = 0;
            self.sync_extra_buffer(queue);
            return;
        }

        if self.instance_buf_dirty_all || self.uploaded_primitives.is_empty() {
            let bytes = pod_as_bytes(&self.primitives);
            Self::write_buffer_direct(queue, &self.instance_buf, 0, bytes);
            self.last_uploaded_instance_bytes = bytes.len();
            core::mem::swap(&mut self.uploaded_primitives, &mut self.primitives);
            self.instance_buf_dirty_all = false;
            self.sync_extra_buffer(queue);
            return;
        }

        let old_len = self.uploaded_primitives.len();
        let common = old_len.min(new_len);
        let new_bytes = pod_as_bytes(&self.primitives);
        let old_bytes = pod_as_bytes(&self.uploaded_primitives);

        let mut uploaded_bytes = 0usize;
        let mut run_start: Option<usize> = None;
        let mut run_end: usize = 0;

        for i in 0..new_len {
            let changed = if i < common {
                let off = i * INSTANCE_STRIDE;
                new_bytes[off..off + INSTANCE_STRIDE] != old_bytes[off..off + INSTANCE_STRIDE]
            } else {
                true
            };
            if changed {
                match run_start {
                    None => {
                        run_start = Some(i);
                        run_end = i + 1;
                    }
                    Some(rs) => {
                        if i.saturating_sub(run_end) <= INSTANCE_MERGE_GAP {
                            run_end = i + 1;
                        } else {
                            let b_start = rs * INSTANCE_STRIDE;
                            let b_end = run_end * INSTANCE_STRIDE;
                            Self::write_buffer_direct(
                                queue,
                                &self.instance_buf,
                                b_start as u64,
                                &new_bytes[b_start..b_end],
                            );
                            uploaded_bytes += b_end - b_start;
                            run_start = Some(i);
                            run_end = i + 1;
                        }
                    }
                }
            }
        }
        if let Some(rs) = run_start {
            let b_start = rs * INSTANCE_STRIDE;
            let b_end = run_end * INSTANCE_STRIDE;
            Self::write_buffer_direct(
                queue,
                &self.instance_buf,
                b_start as u64,
                &new_bytes[b_start..b_end],
            );
            uploaded_bytes += b_end - b_start;
        }

        if uploaded_bytes > 0 || old_len != new_len {
            core::mem::swap(&mut self.uploaded_primitives, &mut self.primitives);
        }
        self.last_uploaded_instance_bytes = uploaded_bytes;
        self.sync_extra_buffer(queue);
    }

    fn sync_extra_buffer(&mut self, queue: &wgpu::Queue) {
        // 冷扩展表（仅含多色标渐变 / 四角独立圆角 / 2D 变换 / 带边框渐变 / clear_backdrop）：常规帧多为空，零 PCIe 写入
        if !self.extra_prims.is_empty() {
            let need_upload = self.extra_buf_dirty_all
                || self.extra_prims.len() != self.uploaded_extra_prims.len()
                || pod_as_bytes(&self.extra_prims) != pod_as_bytes(&self.uploaded_extra_prims);
            if need_upload {
                let bytes = pod_as_bytes(&self.extra_prims);
                Self::write_buffer_direct(queue, &self.extra_buf, 0, bytes);
                core::mem::swap(&mut self.uploaded_extra_prims, &mut self.extra_prims);
                self.extra_buf_dirty_all = false;
            }
        } else {
            self.uploaded_extra_prims.clear();
        }
    }

    fn ensure_instance_and_extra_capacity(&mut self, device: &wgpu::Device) -> bool {
        let mut dirty = false;
        if self.primitives.len() > self.instance_capacity {
            self.instance_capacity = self.primitives.len().next_power_of_two();
            self.instance_buf = Self::create_instance_buffer(device, self.instance_capacity);
            self.instance_buf_dirty_all = true;
            dirty = true;
        }
        if self.extra_prims.len() > self.extra_capacity {
            self.extra_capacity = self.extra_prims.len().next_power_of_two();
            self.extra_buf = Self::create_extra_buffer(device, self.extra_capacity);
            self.extra_buf_dirty_all = true;
            dirty = true;
        }
        dirty
    }

    fn rebuild_bind_group(&mut self, device: &wgpu::Device) {
        self.bind_group = Self::create_bind_group(
            device,
            &self.bind_group_layout,
            &self.viewport_buf,
            &self.instance_buf,
            &self.extra_buf,
            &self.glyph_atlas.view,
            &self.sprite_atlas.view,
            &self.sampler,
            &self.ramp_atlas.view,
            &self.linear_sampler,
        );
    }

    #[inline]
    fn sprite_cache_hash(sprite: SpriteSource<'_>, rel_x: i16, rel_y: i16, sb_w: i16, sb_h: i16) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |h: &mut u64, v: u64| {
            *h ^= v;
            *h = h.wrapping_mul(0x0100_0000_01b3);
        };
        mix(&mut h, ((rel_x as u16 as u64) << 16) | (rel_y as u16 as u64));
        mix(&mut h, ((sb_w as u16 as u64) << 16) | (sb_h as u16 as u64));
        match sprite {
            SpriteSource::Bitmap {
                bytes,
                format,
                tint,
            } => {
                mix(&mut h, 1);
                mix(&mut h, bytes.as_ptr() as usize as u64);
                mix(&mut h, bytes.len() as u64);
                mix(&mut h, format as u64);
                mix(&mut h, tint.0 as u64);
            }
            SpriteSource::Shader { state_hash, .. } => {
                mix(&mut h, 2);
                mix(&mut h, state_hash as u64);
            }
            SpriteSource::Svg {
                source,
                is_path_only,
                tint,
                stroke_width_x10,
            } => {
                mix(&mut h, 3);
                mix(&mut h, if is_path_only { 1 } else { 0 });
                mix(&mut h, stroke_width_x10 as u64);
                mix(&mut h, tint.0 as u64);
                let s = source.as_str().as_bytes();
                mix(&mut h, s.len() as u64);
                for &b in s {
                    mix(&mut h, b as u64);
                }
            }
            SpriteSource::Arc { .. } => {}
        }
        h
    }

    /// 将单条非图层 `DrawOp` 编码追加到 `self.primitives`（或大字号文本自动路由至 `ui_slug_engine`），
    /// 并将所有屏幕坐标减去 `(origin_x, origin_y)`。
    #[allow(clippy::too_many_arguments)]
    fn encode_single_op(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        op: &DrawOp<'_>,
        eff_clip: Region,
        viewport: Region,
        sf: f32,
        use_ttf: bool,
        origin_x: f32,
        origin_y: f32,
        target_w: u32,
        target_h: u32,
    ) -> Result<(), AtlasGrowNeed> {
        let mut sb_f = snap_bounds(op.bounds, sf);
        if op.subpx_q4 != 0 {
            let (dx_q4, dy_q4) = crate::motion::unpack_subpx_q4(op.subpx_q4);
            sb_f[0] += (dx_q4 as f32) * (sf * 0.0625);
            sb_f[1] += (dy_q4 as f32) * (sf * 0.0625);
        }
        let clip_region = if op.clip_radius > 0 { op.clip } else { eff_clip };
        let mut sc_f = snap_clip(clip_region, sf);
        if (op.bounds.w == 1 && eff_clip.w == 1) || (op.bounds.h == 1 && eff_clip.h == 1) {
            let vp_clip_f = snap_clip(viewport, sf);
            if op.bounds.w == 1 && eff_clip.w == 1 {
                sc_f[2] = sc_f[2].max(sb_f[0] + sb_f[2]).min(vp_clip_f[2]);
            }
            if op.bounds.h == 1 && eff_clip.h == 1 {
                sc_f[3] = sc_f[3].max(sb_f[1] + sb_f[3]).min(vp_clip_f[3]);
            }
        }
        let clip_radius_px = (op.clip_radius as f32) * sf;
        let shifted_sb = [sb_f[0] - origin_x, sb_f[1] - origin_y, sb_f[2], sb_f[3]];
        let shifted_sc = [
            sc_f[0] - origin_x,
            sc_f[1] - origin_y,
            sc_f[2] - origin_x,
            sc_f[3] - origin_y,
        ];

        match op.payload {
            DrawPayload::Quad {
                bg,
                bg_grad,
                border_color,
                rounded,
                border_width,
            } => {
                let raw_bw = border_width & 0x7F;
                let bw = if raw_bw == 0 {
                    0.0
                } else {
                    ((raw_bw as f32) * sf).round().max(1.0)
                };
                let horiz = (border_width & 0x80) != 0;
                let r = (rounded as f32) * sf;
                let is_shadow = border_color.a() == 0 && raw_bw > 0;
                if is_shadow {
                    if bg.a() > 0 {
                        self.primitives.push(make_shadow_primitive(
                            shifted_sb,
                            shifted_sc,
                            clip_radius_px,
                            r,
                            (raw_bw as f32) * sf,
                            bg,
                        ));
                    }
                } else if bg.a() > 0 || bg_grad.a() > 0 || (bw > 0.0 && border_color.a() > 0) {
                    self.primitives.push(make_quad_primitive(
                        shifted_sb,
                        shifted_sc,
                        clip_radius_px,
                        r,
                        bw,
                        horiz,
                        bg,
                        bg_grad,
                        border_color,
                        Some(&mut self.extra_prims),
                    ));
                }
            }
            DrawPayload::StyledQuad(sq) => {
                let ramp_v = match sq.paint {
                    Paint::Solid(_) => None,
                    Paint::LinearGradient { stops, space, .. }
                    | Paint::RadialGradient { stops, space, .. }
                    | Paint::ConicGradient { stops, space, .. } => {
                        let Some(v) = self.ramp_atlas.get_or_insert(queue, stops, space, sq.opacity)
                        else {
                            return Err(AtlasGrowNeed {
                                glyph_full: false,
                                sprite_need: None,
                                ramp_full: true,
                            });
                        };
                        Some(v)
                    }
                };
                if let Some(prim) = make_styled_quad_primitive(
                    shifted_sb,
                    shifted_sc,
                    clip_radius_px,
                    sq,
                    sf,
                    ramp_v,
                    Some(&mut self.extra_prims),
                ) {
                    self.primitives.push(prim);
                }
            }
            DrawPayload::TextRun {
                text,
                color,
                font_size,
                text_flags,
            } => {
                if text.is_empty() || color.a() == 0 {
                    return Ok(());
                }
                let sb_x0 = sb_f[0].floor();
                let sb_y0 = sb_f[1].floor();
                let subpx_frac_x = sb_f[0] - sb_x0;
                let subpx_frac_y = sb_f[1] - sb_y0;
                let sb = Region::new(
                    sb_x0 as i16,
                    sb_y0 as i16,
                    sb_f[2] as i16,
                    sb_f[3] as i16,
                );
                let sc = Region::new(
                    sc_f[0].floor() as i16,
                    sc_f[1].floor() as i16,
                    (sc_f[2] - sc_f[0]).max(0.0).ceil() as i16,
                    (sc_f[3] - sc_f[1]).max(0.0).ceil() as i16,
                );
                let (adj_bounds, adj_sc, adj_flags, logical_fs, fs_q4) = compute_scaled_text_box(
                    op.bounds,
                    op.clip,
                    viewport,
                    sb,
                    sc,
                    text.as_str(),
                    font_size,
                    text_flags,
                    sf,
                );
                let adj_sc_f = [
                    adj_sc.x as f32 - origin_x,
                    adj_sc.y as f32 - origin_y,
                    adj_sc.right() as f32 - origin_x,
                    adj_sc.bottom() as f32 - origin_y,
                ];
                let prim_before = self.primitives.len();
                if !self.encode_text_run(
                    device,
                    queue,
                    adj_bounds,
                    adj_sc,
                    adj_sc_f,
                    clip_radius_px,
                    text.as_str(),
                    color,
                    logical_fs,
                    fs_q4,
                    adj_flags,
                    use_ttf,
                    subpx_frac_x,
                    subpx_frac_y,
                    origin_x,
                    origin_y,
                    target_w,
                    target_h,
                ) {
                    return Err(AtlasGrowNeed {
                        glyph_full: true,
                        sprite_need: None,
                        ramp_full: false,
                    });
                }
                if origin_x != 0.0 || origin_y != 0.0 {
                    for p in &mut self.primitives[prim_before..] {
                        p.bounds[0] -= origin_x;
                        p.bounds[1] -= origin_y;
                    }
                }
            }
            DrawPayload::Sprite(SpriteSource::Arc {
                thickness,
                start_deg10,
                sweep_deg10,
                fill_sweep_deg10,
                track_color,
                fill_color,
                ..
            }) => {
                self.primitives.push(make_arc_primitive(
                    shifted_sb,
                    shifted_sc,
                    clip_radius_px,
                    ((thickness.max(1) as f32) * sf).max(1.5),
                    start_deg10,
                    sweep_deg10,
                    fill_sweep_deg10,
                    track_color,
                    fill_color,
                ));
            }
            DrawPayload::Sprite(sprite) => {
                sb_f[0] = sb_f[0].round();
                sb_f[1] = sb_f[1].round();
                let sb = Region::new(
                    sb_f[0] as i16,
                    sb_f[1] as i16,
                    sb_f[2].round() as i16,
                    sb_f[3].round() as i16,
                );
                let sc = Region::new(
                    sc_f[0] as i16,
                    sc_f[1] as i16,
                    (sc_f[2] - sc_f[0]).max(0.0) as i16,
                    (sc_f[3] - sc_f[1]).max(0.0) as i16,
                );
                let eff = sc.intersect(sb);
                if eff.is_empty() {
                    return Ok(());
                }
                let w = eff.w.max(1) as usize;
                let h = eff.h.max(1) as usize;
                let cache_key = SpriteCacheKey {
                    w: w as u32,
                    h: h as u32,
                    hash: Self::sprite_cache_hash(
                        sprite,
                        eff.x.saturating_sub(sb.x),
                        eff.y.saturating_sub(sb.y),
                        sb.w,
                        sb.h,
                    ),
                };

                let uv = if let Some(cached_uv) = self.sprite_atlas.lookup(cache_key) {
                    cached_uv
                } else {
                    let len = w * h;
                    if self.sprite_scratch.len() < len {
                        self.sprite_scratch.resize(len, Rgba8888(0));
                    }
                    let slice = &mut self.sprite_scratch[..len];
                    slice.fill(Rgba8888(0));
                    rasterize_sprite_source(sb, eff, sprite, eff.x, eff.y, w, slice);

                    #[cfg(target_endian = "little")]
                    let rgba_bytes: &[u8] = pod_as_bytes(slice);
                    #[cfg(not(target_endian = "little"))]
                    let rgba_bytes: &[u8] = {
                        self.sprite_bytes_scratch.clear();
                        self.sprite_bytes_scratch.reserve(len * 4);
                        for px in slice.iter() {
                            self.sprite_bytes_scratch
                                .extend_from_slice(&px.to_rgba_bytes());
                        }
                        &self.sprite_bytes_scratch
                    };

                    let Some(uv) = self
                        .sprite_atlas
                        .insert_and_upload(queue, cache_key, rgba_bytes)
                    else {
                        return Err(AtlasGrowNeed {
                            glyph_full: false,
                            sprite_need: Some((w as u32, h as u32)),
                            ramp_full: false,
                        });
                    };
                    uv
                };

                self.primitives.push(make_sprite_primitive(
                    [
                        eff.x as f32 - origin_x,
                        eff.y as f32 - origin_y,
                        w as f32,
                        h as f32,
                    ],
                    shifted_sc,
                    uv,
                    clip_radius_px,
                ));
            }
            DrawPayload::RichText(rt) => {
                // 启用 `swash` 特性时，对携带可变字体轴或大字号的单行简单富文本直通 Swash -> 共享 Slug 2.0 曲线管线，
                // 支持弹簧驱动连续可变字重（wght）与字宽（wdth）过渡，免除 CPU 反复光栅化与 SpriteAtlas 抖动。
                #[cfg(feature = "swash")]
                if use_ttf && clip_radius_px <= 0.0 && !rt.rtl_paragraph && !rt.spans.is_empty() {
                    let has_var = rt.spans.iter().any(|sp| sp.has_variable_axes());
                    let max_fs_px = rt
                        .spans
                        .iter()
                        .map(|sp| sp.font_size.unwrap_or(rt.default_font_size).max(8) as f32 * sf)
                        .fold(0.0f32, f32::max);
                    let simple_single_line = (has_var
                        || (self.slug_text_threshold_px.is_finite()
                            && max_fs_px >= self.slug_text_threshold_px))
                        && rt.spans.iter().all(|sp| {
                            sp.bg_color.is_none()
                                && sp.decoration.0 == 0
                                && sp.letter_spacing_q4 == 0
                                && !sp.text.as_str().contains('\n')
                                && !sp.text.as_str().chars().any(crate::text_rich::is_emoji_char)
                        });
                    if simple_single_line {
                        let mut shaped_runs: Vec<(
                            std::sync::Arc<crate::swash_shaper::ShapedGlyphRun>,
                            f32,
                            [f32; 4],
                            [Option<crate::swash_shaper::FontVariationAxis>; 2],
                        )> = Vec::with_capacity(rt.spans.len());
                        let mut total_adv = 0.0f32;
                        let mut all_ok = true;
                        for sp in rt.spans {
                            let s = sp.text.as_str();
                            if s.is_empty() {
                                continue;
                            }
                            let span_fs =
                                (sp.font_size.unwrap_or(rt.default_font_size).max(8) as f32) * sf;
                            let mut vars: [Option<crate::swash_shaper::FontVariationAxis>; 2] =
                                [None, None];
                            let mut var_buf: [crate::swash_shaper::FontVariationAxis; 2] = [
                                crate::swash_shaper::FontVariationAxis::weight(400.0),
                                crate::swash_shaper::FontVariationAxis::width(100.0),
                            ];
                            let mut var_len = 0usize;
                            if sp.var_weight_x10 != 0 {
                                let ax = crate::swash_shaper::FontVariationAxis::weight(
                                    (sp.var_weight_x10 as f32) * 0.1,
                                );
                                vars[var_len] = Some(ax);
                                var_buf[var_len] = ax;
                                var_len += 1;
                            }
                            if sp.var_width_x10 != 0 {
                                let ax = crate::swash_shaper::FontVariationAxis::width(
                                    (sp.var_width_x10 as f32) * 0.1,
                                );
                                vars[var_len] = Some(ax);
                                var_buf[var_len] = ax;
                                var_len += 1;
                            }
                            let Some(run) = crate::swash_shaper::shape_text_run_swash(
                                s,
                                sp.font,
                                span_fs,
                                sp.ligatures,
                                &var_buf[..var_len],
                            ) else {
                                all_ok = false;
                                break;
                            };
                            total_adv += run.total_advance;
                            let col = color_to_f32(sp.color.unwrap_or(rt.default_color));
                            shaped_runs.push((run, span_fs, col, vars));
                        }
                        let tol = (max_fs_px * 0.25).max(4.0);
                        if all_ok
                            && !shaped_runs.is_empty()
                            && (rt.nowrap || total_adv <= sb_f[2] + tol)
                        {
                            self.ensure_ui_slug_engine(device);
                            let is_srgb = self.target_is_srgb;
                            let mut slug = self.ui_slug_engine.take().unwrap();
                            let align_x = match rt.align {
                                crate::style::TextAlign::Center => {
                                    ((sb_f[2] - total_adv).max(0.0)) * 0.5
                                }
                                crate::style::TextAlign::Right => (sb_f[2] - total_adv).max(0.0),
                                crate::style::TextAlign::Left => 0.0,
                            };
                            let ascent = crate::display::ttf_atlas::get_font_ascent_f32(max_fs_px)
                                as f32;
                            let baseline_y = shifted_sb[1] + ascent;
                            let mut pen_x = shifted_sb[0] + align_x;
                            let mut total_pushed = 0usize;
                            for (run, span_fs, col, vars) in &shaped_runs {
                                let mut var_buf: [crate::swash_shaper::FontVariationAxis; 2] = [
                                    crate::swash_shaper::FontVariationAxis::weight(400.0),
                                    crate::swash_shaper::FontVariationAxis::width(100.0),
                                ];
                                let mut var_len = 0usize;
                                for v in vars.iter().flatten() {
                                    var_buf[var_len] = *v;
                                    var_len += 1;
                                }
                                total_pushed += slug.push_swash_run(
                                    run,
                                    pen_x,
                                    baseline_y,
                                    *span_fs,
                                    &var_buf[..var_len],
                                    shifted_sc,
                                    *col,
                                    target_w,
                                    target_h,
                                    is_srgb,
                                );
                                pen_x += run.total_advance;
                            }
                            self.ui_slug_engine = Some(slug);
                            if total_pushed > 0 {
                                return Ok(());
                            }
                        }
                    }
                }
                let sb = snap_bounds_region_scaled(op.bounds, sf);
                let sc = Region::new(
                    sc_f[0] as i16,
                    sc_f[1] as i16,
                    (sc_f[2] - sc_f[0]).max(0.0) as i16,
                    (sc_f[3] - sc_f[1]).max(0.0) as i16,
                );
                let eff = sc.intersect(sb);
                if eff.is_empty() {
                    return Ok(());
                }
                let w = eff.w.max(1) as usize;
                let h = eff.h.max(1) as usize;
                let mut kh: u32 = 0x5254_4558;
                rt.mix_hash(&mut kh);
                let hash = ((kh as u64) << 32)
                    | (((eff.x.saturating_sub(sb.x) as u16 as u64) << 16)
                        | (eff.y.saturating_sub(sb.y) as u16 as u64))
                    ^ ((sf * 16.0).round() as u64);
                let cache_key = SpriteCacheKey {
                    w: w as u32,
                    h: h as u32,
                    hash,
                };
                let uv = if let Some(cached) = self.sprite_atlas.lookup(cache_key) {
                    cached
                } else {
                    let len = w * h;
                    if self.sprite_scratch.len() < len {
                        self.sprite_scratch.resize(len, Rgba8888(0));
                    }
                    let slice = &mut self.sprite_scratch[..len];
                    slice.fill(Rgba8888(0));
                    crate::renderers::software::rasterize_rich_text(
                        rt, sb, eff, sf, eff.x, eff.y, w, slice,
                    );
                    let rgba_bytes = pod_as_bytes(slice);
                    let Some(u) = self.sprite_atlas.insert_and_upload(queue, cache_key, rgba_bytes)
                    else {
                        return Err(AtlasGrowNeed {
                            glyph_full: false,
                            sprite_need: Some((w as u32, h as u32)),
                            ramp_full: false,
                        });
                    };
                    u
                };
                self.primitives.push(make_sprite_primitive(
                    [
                        eff.x as f32 - origin_x,
                        eff.y as f32 - origin_y,
                        w as f32,
                        h as f32,
                    ],
                    shifted_sc,
                    uv,
                    clip_radius_px,
                ));
            }
            DrawPayload::DecodedImage(img) => {
                let sb = snap_bounds_region_scaled(op.bounds, sf);
                let sc = Region::new(
                    sc_f[0] as i16,
                    sc_f[1] as i16,
                    (sc_f[2] - sc_f[0]).max(0.0) as i16,
                    (sc_f[3] - sc_f[1]).max(0.0) as i16,
                );
                let eff = sc.intersect(sb);
                if eff.is_empty() {
                    return Ok(());
                }
                let w = eff.w.max(1) as usize;
                let h = eff.h.max(1) as usize;
                // 从轻量资产元数据读取版本号，不触发 CPU 像素缓存查询，CPU 像素淘汰后也不会退化为 0。
                let cache_rev = crate::image_pipeline::image_revision(img.id).unwrap_or(0);
                let mut kh: u32 = 0x4449_4D47 ^ (cache_rev as u32);
                img.mix_hash(&mut kh);
                let hash = ((kh as u64) << 32)
                    | (((eff.x.saturating_sub(sb.x) as u16 as u64) << 16)
                        | (eff.y.saturating_sub(sb.y) as u16 as u64))
                    ^ ((sf * 16.0).round() as u64);
                let cache_key = SpriteCacheKey {
                    w: w as u32,
                    h: h as u32,
                    hash,
                };
                let uv = if let Some(cached) = self.sprite_atlas.lookup(cache_key) {
                    cached
                } else {
                    let len = w * h;
                    if self.sprite_scratch.len() < len {
                        self.sprite_scratch.resize(len, Rgba8888(0));
                    }
                    let slice = &mut self.sprite_scratch[..len];
                    slice.fill(Rgba8888(0));
                    crate::renderers::software::rasterize_decoded_image(
                        img, sb, eff, sf, eff.x, eff.y, w, slice,
                    );
                    let rgba_bytes = pod_as_bytes(slice);
                    let Some(u) = self.sprite_atlas.insert_and_upload(queue, cache_key, rgba_bytes)
                    else {
                        return Err(AtlasGrowNeed {
                            glyph_full: false,
                            sprite_need: Some((w as u32, h as u32)),
                            ramp_full: false,
                        });
                    };
                    u
                };
                self.primitives.push(make_sprite_primitive(
                    [
                        eff.x as f32 - origin_x,
                        eff.y as f32 - origin_y,
                        w as f32,
                        h as f32,
                    ],
                    shifted_sc,
                    uv,
                    clip_radius_px,
                ));
            }
            DrawPayload::Vector(vec_spec) => {
                let sb = snap_bounds_region_scaled(op.bounds, sf);
                let sc = Region::new(
                    sc_f[0] as i16,
                    sc_f[1] as i16,
                    (sc_f[2] - sc_f[0]).max(0.0) as i16,
                    (sc_f[3] - sc_f[1]).max(0.0) as i16,
                );
                let eff = sc.intersect(sb);
                if eff.is_empty() {
                    return Ok(());
                }
                let w = eff.w.max(1) as usize;
                let h = eff.h.max(1) as usize;
                let mut kh: u32 = 0x5645_4354;
                vec_spec.mix_hash(&mut kh);
                let hash = ((kh as u64) << 32)
                    | (((eff.x.saturating_sub(sb.x) as u16 as u64) << 16)
                        | (eff.y.saturating_sub(sb.y) as u16 as u64))
                    ^ ((sf * 16.0).round() as u64);
                let cache_key = SpriteCacheKey {
                    w: w as u32,
                    h: h as u32,
                    hash,
                };
                let uv = if let Some(cached) = self.sprite_atlas.lookup(cache_key) {
                    cached
                } else {
                    let len = w * h;
                    if self.sprite_scratch.len() < len {
                        self.sprite_scratch.resize(len, Rgba8888(0));
                    }
                    let slice = &mut self.sprite_scratch[..len];
                    slice.fill(Rgba8888(0));
                    crate::vector_canvas::rasterize_vector_spec(
                        vec_spec, sb, eff, sf, eff.x, eff.y, w, slice,
                    );
                    let rgba_bytes = pod_as_bytes(slice);
                    let Some(u) = self.sprite_atlas.insert_and_upload(queue, cache_key, rgba_bytes)
                    else {
                        return Err(AtlasGrowNeed {
                            glyph_full: false,
                            sprite_need: Some((w as u32, h as u32)),
                            ramp_full: false,
                        });
                    };
                    u
                };
                self.primitives.push(make_sprite_primitive(
                    [
                        eff.x as f32 - origin_x,
                        eff.y as f32 - origin_y,
                        w as f32,
                        h as f32,
                    ],
                    shifted_sc,
                    uv,
                    clip_radius_px,
                ));
            }
            DrawPayload::SceneCanvas(spec) => {
                // 隔离图层/多 Pass 兜底路径：通过软件光栅同步到精灵图集以保持与复杂混合模式兼容
                let sb = snap_bounds_region_scaled(op.bounds, sf);
                let sc = Region::new(
                    sc_f[0] as i16,
                    sc_f[1] as i16,
                    (sc_f[2] - sc_f[0]).max(0.0) as i16,
                    (sc_f[3] - sc_f[1]).max(0.0) as i16,
                );
                let eff = sc.intersect(sb);
                if eff.is_empty() {
                    return Ok(());
                }
                let w = eff.w.max(1) as usize;
                let h = eff.h.max(1) as usize;
                let hash = ((spec.content_hash() as u64) << 32)
                    | (((eff.x.saturating_sub(sb.x) as u16 as u64) << 16)
                        | (eff.y.saturating_sub(sb.y) as u16 as u64))
                    ^ ((sf * 16.0).round() as u64);
                let cache_key = SpriteCacheKey {
                    w: w as u32,
                    h: h as u32,
                    hash,
                };
                let uv = if let Some(cached) = self.sprite_atlas.lookup(cache_key) {
                    cached
                } else {
                    let len = w * h;
                    if self.sprite_scratch.len() < len {
                        self.sprite_scratch.resize(len, Rgba8888(0));
                    }
                    let slice = &mut self.sprite_scratch[..len];
                    slice.fill(Rgba8888(0));
                    crate::canvas_scene::rasterize_scene_canvas(
                        sb, eff, spec, sf, eff.x, eff.y, w, slice,
                    );
                    let rgba_bytes = pod_as_bytes(slice);
                    let Some(u) = self.sprite_atlas.insert_and_upload(queue, cache_key, rgba_bytes)
                    else {
                        return Err(AtlasGrowNeed {
                            glyph_full: false,
                            sprite_need: Some((w as u32, h as u32)),
                            ramp_full: false,
                        });
                    };
                    u
                };
                self.primitives.push(make_sprite_primitive(
                    [
                        eff.x as f32 - origin_x,
                        eff.y as f32 - origin_y,
                        w as f32,
                        h as f32,
                    ],
                    shifted_sc,
                    uv,
                    clip_radius_px,
                ));
            }
            DrawPayload::PushLayer(_)
            | DrawPayload::PopLayer
            | DrawPayload::ExternalTexture(_) => {}
        }
        Ok(())
    }

    /// 单 Pass 无图层快路径：将 `DrawOp` 编码为 `self.primitives`（大字号文本自动路由至 Slug 2.0 并记录 Z-order 分段），
    /// 并按需上传字形、精灵与渐变图集。
    fn try_encode_ops(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ops: &[DrawOp<'_>],
        viewport: Region,
        scale_factor: f32,
        phys_w: u32,
        phys_h: u32,
    ) -> Result<(), AtlasGrowNeed> {
        self.try_encode_ops_filtered(
            device,
            queue,
            ops,
            viewport,
            scale_factor,
            phys_w,
            phys_h,
            None,
            None,
        )
    }

    /// 将单条逻辑脏矩形转换为物理 Scissor 矩形 `(sx, sy, sw, sh)`：
    /// 联合 `snap_clip_region_scaled` 与 `snap_bounds_region_scaled` 两种像素对齐规则，
    /// 并按 `sf` 动态计算物理余量 `ceil(0.5 * sf) + 1`，严格覆盖高倍 DPI（最高 400%）下
    /// Q4 亚像素偏移（±7/16 * sf）、1px 恒宽细线与边缘抗锯齿，杜绝删除/移动残影。
    #[inline]
    fn dirty_region_to_phys_scissor(
        dirty: Region,
        viewport: Region,
        sf: f32,
        pw: u32,
        ph: u32,
    ) -> (u32, u32, u32, u32) {
        let clipped = dirty.intersect(viewport);
        if clipped.is_empty() {
            return (0, 0, 0, 0);
        }
        let pc = snap_clip_region_scaled(clipped, sf);
        let pb = snap_bounds_region_scaled(clipped, sf);
        // Q4 亚像素最大偏移 ±(7/16)*sf（4.0x 下为 ±1.75px）+ 取整/抗锯齿 1px -> ceil(0.5*sf) + 1
        let margin = ((sf * 0.5).ceil() as i16).saturating_add(1);
        let x0 = pc.x.min(pb.x).saturating_sub(margin).max(0) as u32;
        let y0 = pc.y.min(pb.y).saturating_sub(margin).max(0) as u32;
        let x1 = (pc.right().max(pb.right()).saturating_add(margin).max(0) as u32).min(pw);
        let y1 = (pc.bottom().max(pb.bottom()).saturating_add(margin).max(0) as u32).min(ph);
        let sx = x0.min(pw);
        let sy = y0.min(ph);
        let sw = x1.saturating_sub(sx);
        let sh = y1.saturating_sub(sy);
        (sx, sy, sw, sh)
    }

    /// 声明当前帧传入的 `ops` 是否已由引擎完成前向遮挡预裁剪（供 `WgpuWindowRenderer` 内部复用）。
    #[cfg_attr(not(feature = "winit"), allow(dead_code))]
    #[inline]
    pub(crate) fn set_ops_pre_occluded(&mut self, pre_occluded: bool) {
        self.ops_pre_occluded = pre_occluded;
    }

    /// 将 `wgpu::Color` 清屏色转换回 `GpuPrimitive` 所用的直通 `[0.0..=1.0]` RGBA（若目标为 sRGB 则逆转回 sRGB，与 `shader.wgsl` 闭环零偏差）。
    #[inline]
    fn wgpu_clear_to_primitive_rgba(clear_color: wgpu::Color, target_is_srgb: bool) -> [f32; 4] {
        let ch = |v: f64| -> f32 {
            let c = v.clamp(0.0, 1.0);
            if !target_is_srgb {
                c as f32
            } else if c <= 0.0031308 {
                (c * 12.92) as f32
            } else {
                (1.055 * c.powf(1.0 / 2.4) - 0.055) as f32
            }
        };
        [
            ch(clear_color.r),
            ch(clear_color.g),
            ch(clear_color.b),
            clear_color.a.clamp(0.0, 1.0) as f32,
        ]
    }

    /// 构造局部 Scissor 重绘专用的不透明清屏垫底图元（在 `LoadOp::Load` 模式下安全覆写脏区旧像素，
    /// 彻底规避前向遮挡裁剪缩小 `ops[0].clip` 或根容器无背景色导致的局部重绘误杀与残影）。
    #[inline]
    fn push_clear_backdrop_primitive(
        &mut self,
        dirty_phys_union: Region,
        clear_color: wgpu::Color,
    ) {
        let rgba = Self::wgpu_clear_to_primitive_rgba(clear_color, self.target_is_srgb);
        let x0 = dirty_phys_union.x.max(0) as f32;
        let y0 = dirty_phys_union.y.max(0) as f32;
        let w = dirty_phys_union.w.max(0) as f32;
        let h = dirty_phys_union.h.max(0) as f32;
        let extra_idx = self.extra_prims.len() as u32;
        self.extra_prims.push(GpuPrimitiveExtra {
            color1: rgba,
            radii: [0.0; 4],
            grad_a: [0.0; 4],
            grad_b: [0.0; 4],
            xform: IDENTITY_XFORM,
            meta: [0.0, 0.0, 0.0, 1.0],
        });
        self.primitives.push(GpuPrimitive {
            bounds: [x0, y0, w, h],
            clip: [x0, y0, x0 + w, y0 + h],
            data: [0.0; 4],
            packed: [0, 0, KIND_QUAD_U32 | PRIM_FLAG_HAS_EXTRA, extra_idx],
        });
    }

    /// 支持按逻辑脏区包围盒 `dirty_union` 与物理脏区包围盒 `dirty_phys_union` 预过滤非脏区图元的编码路径
    /// （专供持久目标局部 Scissor 重绘，在保持遮挡裁剪与实际绘制边界 100% 同源的前提下跳过未触及脏区的 CPU 编码与 GPU 实例上传）。
    #[allow(clippy::too_many_arguments)]
    fn try_encode_ops_filtered(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ops: &[DrawOp<'_>],
        viewport: Region,
        scale_factor: f32,
        phys_w: u32,
        phys_h: u32,
        dirty_filter: Option<(Region, Region)>,
        clear_backdrop: Option<(Region, wgpu::Color)>,
    ) -> Result<(), AtlasGrowNeed> {
        self.primitives.clear();
        self.extra_prims.clear();
        self.ui_slug_segments.clear();
        if let Some(slug) = &mut self.ui_slug_engine {
            slug.begin_frame();
        }
        if viewport.is_empty() {
            return Ok(());
        }
        if let Some((dirty_phys_union, clear_color)) = clear_backdrop {
            self.push_clear_backdrop_primitive(dirty_phys_union, clear_color);
        }

        let sf = scale_factor.clamp(0.5, 4.0);
        let use_ttf = crate::display::ttf_atlas::has_system_font();
        let mut batch_prim_start = 0u32;

        // 局部重绘快路径：先按逻辑脏区 `du` O(1) 预筛选极稀疏的候选图元切片，
        // 避免每帧为千级图元构建全屏 SpatialOcclusionGrid；与 `du` 相交的后续遮挡者均完整保留，遮挡语义严格等价。
        let mut sparse_dirty_ops: Vec<DrawOp<'_>> = Vec::new();
        let active_ops: &[DrawOp<'_>] = if let Some((du, _)) = dirty_filter {
            sparse_dirty_ops.reserve(ops.len().min(64));
            for op in ops {
                let maybe_touches = match op.payload {
                    DrawPayload::TextRun { text, color, .. } => {
                        !text.is_empty()
                            && color.a() > 0
                            && !viewport.intersect(op.clip).intersect(du).is_empty()
                    }
                    DrawPayload::StyledQuad(sq) if sq.transform.is_some() => {
                        !viewport.intersect(op.clip).intersect(du).is_empty()
                    }
                    _ => !viewport
                        .intersect(op.clip)
                        .intersect(op.bounds)
                        .intersect(du)
                        .is_empty(),
                };
                if maybe_touches {
                    sparse_dirty_ops.push(*op);
                }
            }
            sparse_dirty_ops.as_slice()
        } else {
            ops
        };

        let pre_occluded = self.ops_pre_occluded;
        let mut encode_active =
            |occlusion: Option<&crate::renderers::software::SpatialOcclusionGrid>, skip_occ: bool| -> Result<(), AtlasGrowNeed> {
                for (idx, op) in active_ops.iter().enumerate() {
                    let raw_clip = match op.payload {
                        DrawPayload::StyledQuad(sq) if sq.transform.is_some() => {
                            viewport.intersect(op.clip)
                        }
                        _ => viewport.intersect(op.clip).intersect(op.bounds),
                    };
                    if raw_clip.is_empty() {
                        continue;
                    }
                    let eff_clip = if skip_occ {
                        raw_clip
                    } else {
                        match occlusion {
                            Some(grid) => grid.clip_region(raw_clip, idx),
                            None => compute_unoccluded_clip(raw_clip, &active_ops[(idx + 1)..]),
                        }
                    };
                    if eff_clip.is_empty() {
                        continue;
                    }
                    if let Some((du, du_phys)) = dirty_filter {
                        let touches_dirty = match op.payload {
                            DrawPayload::TextRun {
                                text,
                                color,
                                font_size,
                                text_flags,
                            } => {
                                if text.is_empty() || color.a() == 0 {
                                    false
                                } else if viewport.intersect(op.clip).intersect(du).is_empty() {
                                    // 任何文本都不会绘制到父裁剪框之外：O(1) 零度量剔除
                                    false
                                } else if !raw_clip.intersect(du).is_empty() {
                                    // 原始布局框已与脏区相交，直接放行
                                    true
                                } else {
                                    // 无论 1x 还是 HiDPI、无论普通父裁剪还是圆角父裁剪（op.clip_radius > 0），
                                    // 均与 `encode_single_op` 完全同源地计算最终物理绘制裁剪框 `adj_sc` 再与 `du_phys` 求交：
                                    // - 1x 圆角父裁剪下 `clip_reg = op.clip`，`nowrap` 文本外溢进父容器绝不被误剔除；
                                    // - HiDPI 下 `compute_scaled_text_box` 横向/纵向扩展与实际编码严格一致。
                                    let sb_phys = snap_bounds_region_scaled(op.bounds, sf);
                                    let clip_reg = if op.clip_radius > 0 { op.clip } else { eff_clip };
                                    let sc_phys = snap_clip_region_scaled(clip_reg, sf);
                                    let (_, adj_sc, _, _, _) = compute_scaled_text_box(
                                        op.bounds,
                                        op.clip,
                                        viewport,
                                        sb_phys,
                                        sc_phys,
                                        text.as_str(),
                                        font_size,
                                        text_flags,
                                        sf,
                                    );
                                    !adj_sc.intersect(du_phys).is_empty()
                                }
                            }
                            DrawPayload::StyledQuad(sq) if sq.transform.is_some() => {
                                !op.clip.intersect(du).is_empty()
                            }
                            _ => !eff_clip.intersect(du).is_empty(),
                        };
                        if !touches_dirty {
                            continue;
                        }
                    }
                    let prim_before = self.primitives.len() as u32;
                    let slug_before = self
                        .ui_slug_engine
                        .as_ref()
                        .map(|s| s.instance_count())
                        .unwrap_or(0);
                    self.encode_single_op(
                        device, queue, op, eff_clip, viewport, sf, use_ttf, 0.0, 0.0, phys_w, phys_h,
                    )?;
                    let slug_after = self
                        .ui_slug_engine
                        .as_ref()
                        .map(|s| s.instance_count())
                        .unwrap_or(0);
                    if slug_after > slug_before {
                        self.ui_slug_segments.push((
                            batch_prim_start,
                            prim_before,
                            slug_before,
                            slug_after,
                        ));
                        batch_prim_start = prim_before;
                    }
                }
                Ok(())
            };
        if pre_occluded {
            encode_active(None, true)?;
        } else {
            with_spatial_occlusion(active_ops, |occlusion| encode_active(occlusion, false))?;
        }
        if !self.ui_slug_segments.is_empty() {
            let final_prim = self.primitives.len() as u32;
            if final_prim > batch_prim_start {
                self.ui_slug_segments.push((batch_prim_start, final_prim, 0, 0));
            }
        }
        Ok(())
    }

    fn get_or_build_text_layout(
        &mut self,
        text: &str,
        logical_font_size: u8,
        font_size_q4: u16,
        max_width: i16,
        text_flags: u8,
        use_ttf: bool,
    ) -> Arc<CachedTextLayout> {
        let logical_fs = logical_font_size.max(8);
        let q4 = font_size_q4.clamp(32, 1020);
        let key = TextLayoutKey {
            text_hash: hash_layout_text(text),
            text_len: text.len() as u32,
            logical_font_size: logical_fs,
            font_size_q4: q4,
            max_width,
            text_flags,
            use_ttf,
        };
        if let Some((last_used, hit)) = self.text_layout_cache.get_mut(&key) {
            if hit.text.as_str() == text {
                *last_used = self.text_layout_epoch;
                self.text_layout_hits = self.text_layout_hits.wrapping_add(1);
                return Arc::clone(hit);
            }
        }

        let render_fs = (q4 as f32) * 0.25;
        let fs_u8 = ((q4 + 2) >> 2).clamp(8, 255) as u8;
        let scale_ratio = render_fs / (logical_fs as f32);
        let is_ellipsis = (text_flags & 0x04) != 0;
        let is_nowrap = (text_flags & 0x08) != 0;
        let lines = if use_ttf {
            let logical_max_w = ((max_width as f32) / scale_ratio)
                .round()
                .clamp(1.0, i16::MAX as f32) as i16;
            split_text_lines(text, logical_fs, logical_max_w, is_nowrap || is_ellipsis)
        } else {
            split_text_lines(text, fs_u8, max_width, is_nowrap || is_ellipsis)
        };
        let line_count = lines.len();
        let char_h = if use_ttf {
            (render_fs.round() as i16).max(8)
        } else {
            (fs_u8 as i16).max(8)
        };
        let line_step = if use_ttf {
            ((render_fs * 1.25).round() as i16).max(char_h)
        } else {
            ((fs_u8 as i16) * 5 / 4).max(char_h)
        };
        let ascent = if use_ttf {
            crate::display::ttf_atlas::get_font_ascent_f32(render_fs) as i16
        } else {
            char_h
        };
        let dot_w = measure_char_advance('.', fs_u8);
        let dot_adv_f = if use_ttf {
            crate::display::ttf_atlas::measure_ttf_char_advance_f32('.', logical_fs)
                .map(|a| a * scale_ratio)
                .unwrap_or(dot_w as f32)
        } else {
            dot_w as f32
        };
        let total_h = if line_count == 0 {
            0
        } else {
            char_h.saturating_add(line_step.saturating_mul((line_count as i16) - 1))
        };

        let mut glyphs = Vec::with_capacity(text.len().min(128));
        for (line_idx, &(b_start, b_end, raw_line_w_orig)) in lines.as_slice().iter().enumerate() {
            let line_str = &text[b_start..b_end];
            let raw_line_w = if use_ttf {
                (crate::display::measure_line_width_f32(line_str, logical_fs) * scale_ratio).ceil()
                    as i16
            } else {
                raw_line_w_orig
            };
            let need_ellipsis = is_ellipsis && raw_line_w > max_width && max_width > dot_w * 3;
            let eff_w = if need_ellipsis {
                max_width
            } else {
                raw_line_w.min(max_width)
            };
            let start_rel_x = align_offset_x(max_width, eff_w, text_flags);
            let rel_y = if use_ttf {
                ascent.saturating_add((line_idx as i16).saturating_mul(line_step))
            } else {
                (line_idx as i16).saturating_mul(line_step)
            };

            if use_ttf {
                let mut pen_x = start_rel_x as f32;
                let max_x_before_dots_f = (max_width as f32) - dot_adv_f * 3.0;
                let mut prev_ch: Option<char> = None;
                for ch in line_str.chars() {
                    if let Some(p) = prev_ch {
                        pen_x += crate::display::ttf_atlas::measure_ttf_kerning_f32(
                            p, ch, logical_fs,
                        ) * scale_ratio;
                    }
                    let adv_f =
                        crate::display::ttf_atlas::measure_ttf_char_advance_f32(ch, logical_fs)
                            .map(|a| a * scale_ratio)
                            .unwrap_or_else(|| {
                                (measure_char_advance(ch, logical_fs) as f32) * scale_ratio
                            });
                    if need_ellipsis && pen_x + adv_f > max_x_before_dots_f + 0.01 {
                        for _ in 0..3 {
                            let qx = (pen_x * 4.0).round() as i32;
                            glyphs.push(ShapedGlyphPos {
                                ch: '.',
                                rel_x: qx.div_euclid(4).clamp(i16::MIN as i32, i16::MAX as i32) as i16,
                                rel_y,
                                subpx_x: qx.rem_euclid(4) as u8,
                            });
                            pen_x += dot_adv_f;
                        }
                        break;
                    }
                    if ch != ' ' {
                        let qx = (pen_x * 4.0).round() as i32;
                        glyphs.push(ShapedGlyphPos {
                            ch,
                            rel_x: qx.div_euclid(4).clamp(i16::MIN as i32, i16::MAX as i32) as i16,
                            rel_y,
                            subpx_x: qx.rem_euclid(4) as u8,
                        });
                    }
                    pen_x += adv_f;
                    prev_ch = Some(ch);
                }
            } else {
                let mut rel_x = start_rel_x;
                let max_x_before_dots = max_width.saturating_sub(dot_w * 3);
                let mut prev_ch: Option<char> = None;
                for ch in line_str.chars() {
                    if let Some(p) = prev_ch {
                        rel_x = rel_x.saturating_add(measure_char_kerning(p, ch, fs_u8));
                    }
                    let adv = measure_char_advance(ch, fs_u8);
                    if need_ellipsis && rel_x.saturating_add(adv) > max_x_before_dots {
                        for _ in 0..3 {
                            glyphs.push(ShapedGlyphPos {
                                ch: '.',
                                rel_x,
                                rel_y,
                                subpx_x: 0,
                            });
                            rel_x = rel_x.saturating_add(dot_w);
                        }
                        break;
                    }
                    if ch != ' ' {
                        glyphs.push(ShapedGlyphPos {
                            ch,
                            rel_x,
                            rel_y,
                            subpx_x: 0,
                        });
                    }
                    rel_x = rel_x.saturating_add(adv);
                    prev_ch = Some(ch);
                }
            }
        }

        let built = Arc::new(CachedTextLayout {
            text: String::from(text),
            total_h,
            glyphs,
            packed_atlas_gen: 0,
            packed_glyphs: Vec::new(),
        });
        if self.text_layout_cache.len() >= MAX_TEXT_LAYOUT_CACHE_ENTRIES {
            let cur_epoch = self.text_layout_epoch;
            self.text_layout_cache
                .retain(|_, (last_used, _)| cur_epoch.saturating_sub(*last_used) <= 4);
            if self.text_layout_cache.len() >= MAX_TEXT_LAYOUT_CACHE_ENTRIES {
                self.text_layout_cache
                    .retain(|_, (last_used, _)| *last_used == cur_epoch);
            }
        }
        self.text_layout_cache
            .insert(key, (self.text_layout_epoch, Arc::clone(&built)));
        built
    }

    #[allow(clippy::too_many_arguments)]
    fn encode_text_run(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: Region,
        clip: Region,
        clip_f32: [f32; 4],
        clip_radius_px: f32,
        text: &str,
        color: Color,
        logical_font_size: u8,
        font_size_q4: u16,
        text_flags: u8,
        use_ttf: bool,
        subpx_frac_x: f32,
        subpx_frac_y: f32,
        origin_x: f32,
        origin_y: f32,
        target_w: u32,
        target_h: u32,
    ) -> bool {
        let col_f32 = color_to_f32(color);
        let col_u32 = pack_rgba8(color);
        let clip_r_q4_shifted = pack_clip_radius_q4(clip_radius_px);
        let render_fs = (font_size_q4.clamp(32, 1020) as f32) * 0.25;
        let slug_offset_x = subpx_frac_x - origin_x;
        let slug_offset_y = subpx_frac_y - origin_y;
        let has_subpx = subpx_frac_x != 0.0 || subpx_frac_y != 0.0;
        let route_to_slug = use_ttf
            && clip_radius_px <= 0.0
            && self.slug_text_threshold_px.is_finite()
            && render_fs >= self.slug_text_threshold_px;

        // 启用 `swash` 且命中单行 Slug 快路径时，直接绕过旧版 `get_or_build_text_layout` 避免重复排版
        #[cfg(feature = "swash")]
        if route_to_slug {
            let is_ellipsis = (text_flags & 0x04) != 0;
            let is_nowrap = (text_flags & 0x08) != 0;
            if !is_ellipsis
                && !text.contains('\n')
                && !text.chars().any(crate::text_rich::is_emoji_char)
            {
                if let Some(run) = crate::swash_shaper::shape_text_run_swash(
                    text,
                    crate::text_rich::FontSpec::SANS,
                    render_fs,
                    true,
                    &[],
                ) {
                    let tol = (render_fs * 0.25).max(4.0);
                    if is_nowrap || run.total_advance <= (bounds.w as f32) + tol {
                        self.ensure_ui_slug_engine(device);
                        let is_srgb = self.target_is_srgb;
                        let mut slug = self.ui_slug_engine.take().unwrap();
                        let line_h = (render_fs.round() as i16).max(8);
                        let top_y = bounds
                            .y
                            .saturating_add(bounds.h.saturating_sub(line_h).max(0) >> 1);
                        let eff_w = (run.total_advance.ceil() as i16).clamp(0, bounds.w);
                        let align_x = align_offset_x(bounds.w, eff_w, text_flags) as f32;
                        let ascent =
                            crate::display::ttf_atlas::get_font_ascent_f32(render_fs) as i16;
                        let baseline_y =
                            (top_y.saturating_add(ascent) as f32) + slug_offset_y;
                        let pen_x0 = (bounds.x as f32) + align_x + slug_offset_x;
                        let pushed = slug.push_swash_run(
                            &run,
                            pen_x0,
                            baseline_y,
                            render_fs,
                            &[],
                            clip_f32,
                            col_f32,
                            target_w,
                            target_h,
                            is_srgb,
                        );
                        self.ui_slug_engine = Some(slug);
                        if pushed > 0 {
                            return true;
                        }
                    }
                }
            }
        }

        let layout = self.get_or_build_text_layout(
            text,
            logical_font_size,
            font_size_q4,
            bounds.w,
            text_flags,
            use_ttf,
        );
        if layout.glyphs.is_empty() {
            return true;
        }
        let top_y = bounds
            .y
            .saturating_add(bounds.h.saturating_sub(layout.total_h).max(0) >> 1);

        if route_to_slug {
            self.ensure_ui_slug_engine(device);
            let is_srgb = self.target_is_srgb;
            let mut slug = self.ui_slug_engine.take().unwrap();
            let mut ok = true;
            for g in &layout.glyphs {
                let pen_x = (bounds.x.saturating_add(g.rel_x) as f32)
                    + (g.subpx_x as f32) * 0.25
                    + slug_offset_x;
                let baseline_y = (top_y.saturating_add(g.rel_y) as f32) + slug_offset_y;
                if !slug.push_ui_glyph(
                    g.ch,
                    pen_x,
                    baseline_y,
                    render_fs,
                    clip_f32,
                    col_f32,
                    target_w,
                    target_h,
                    is_srgb,
                ) {
                    // 无 TTF 矢量轮廓字符（例如彩色 Emoji）自动回退单字到位图字形图集，绝不丢字
                    let Some(entry) = self.glyph_atlas.get_or_insert_subpx(
                        queue,
                        g.ch,
                        font_size_q4,
                        g.subpx_x,
                        use_ttf,
                    ) else {
                        ok = false;
                        break;
                    };
                    if entry.width > 0 && entry.height > 0 {
                        let gx = bounds
                            .x
                            .saturating_add(g.rel_x)
                            .saturating_add(entry.xmin);
                        let gy = top_y
                            .saturating_add(g.rel_y)
                            .saturating_sub(entry.height)
                            .saturating_sub(entry.ymin);
                        let greg = Region::new(gx, gy, entry.width, entry.height);
                        if !clip.intersect(greg).is_empty() {
                            self.primitives.push(make_glyph_primitive(
                                [
                                    (gx as f32) + subpx_frac_x,
                                    (gy as f32) + subpx_frac_y,
                                    entry.width as f32,
                                    entry.height as f32,
                                ],
                                clip_f32,
                                entry.uv,
                                col_u32,
                                clip_r_q4_shifted,
                                has_subpx,
                            ));
                        }
                    }
                }
            }
            self.ui_slug_engine = Some(slug);
            return ok;
        }

        // 预打包字形图集快路径：当 `CachedTextLayout` 已绑定当前 `glyph_atlas.generation`（含自定义字体代数），
        // 直接顺序遍历紧凑 `PackedAtlasGlyph` 切片并零 HashMap 查询直出 64B `GpuPrimitive`。
        let atlas_gen = self
            .glyph_atlas
            .generation
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ (crate::display::ttf_atlas::custom_font_generation() as u64);
        let atlas_gen = if atlas_gen == 0 { 1 } else { atlas_gen };
        if layout.packed_atlas_gen == atlas_gen {
            self.primitives.reserve(layout.packed_glyphs.len());
            for pg in &layout.packed_glyphs {
                let gx = bounds.x.saturating_add(pg.rel_x);
                let gy = top_y.saturating_add(pg.rel_y);
                let greg = Region::new(gx, gy, pg.width, pg.height);
                if !clip.intersect(greg).is_empty() {
                    self.primitives.push(make_glyph_primitive(
                        [
                            (gx as f32) + subpx_frac_x,
                            (gy as f32) + subpx_frac_y,
                            pg.width as f32,
                            pg.height as f32,
                        ],
                        clip_f32,
                        pg.uv,
                        col_u32,
                        clip_r_q4_shifted,
                        has_subpx,
                    ));
                }
            }
            return true;
        }

        let mut packed = Vec::with_capacity(layout.glyphs.len());
        self.primitives.reserve(layout.glyphs.len());
        for g in &layout.glyphs {
            let Some(entry) = self.glyph_atlas.get_or_insert_subpx(
                queue,
                g.ch,
                font_size_q4,
                g.subpx_x,
                use_ttf,
            ) else {
                return false;
            };
            if entry.width > 0 && entry.height > 0 {
                let rel_x = g.rel_x.saturating_add(entry.xmin);
                let rel_y = if use_ttf {
                    g.rel_y
                        .saturating_sub(entry.height)
                        .saturating_sub(entry.ymin)
                } else {
                    g.rel_y
                };
                packed.push(PackedAtlasGlyph {
                    rel_x,
                    rel_y,
                    width: entry.width,
                    height: entry.height,
                    uv: entry.uv,
                });
                let gx = bounds.x.saturating_add(rel_x);
                let gy = top_y.saturating_add(rel_y);
                let greg = Region::new(gx, gy, entry.width, entry.height);
                if !clip.intersect(greg).is_empty() {
                    self.primitives.push(make_glyph_primitive(
                        [
                            (gx as f32) + subpx_frac_x,
                            (gy as f32) + subpx_frac_y,
                            entry.width as f32,
                            entry.height as f32,
                        ],
                        clip_f32,
                        entry.uv,
                        col_u32,
                        clip_r_q4_shifted,
                        has_subpx,
                    ));
                }
            }
        }
        // 将本段预打包图集 UV 回写到 `text_layout_cache`，后续稳态/滚动帧完全跳过每字符 HashMap 查询
        let layout_key = TextLayoutKey {
            text_hash: hash_layout_text(text),
            text_len: text.len() as u32,
            logical_font_size: logical_font_size.max(8),
            font_size_q4: font_size_q4.clamp(32, 1020),
            max_width: bounds.w,
            text_flags,
            use_ttf,
        };
        if let Some((_, entry_arc)) = self.text_layout_cache.get_mut(&layout_key) {
            if entry_arc.text.as_str() == text {
                let updated = Arc::new(CachedTextLayout {
                    text: entry_arc.text.clone(),
                    total_h: entry_arc.total_h,
                    glyphs: entry_arc.glyphs.clone(),
                    packed_atlas_gen: atlas_gen,
                    packed_glyphs: packed,
                });
                *entry_arc = updated;
            }
        }
        true
    }

    fn handle_atlas_grow(&mut self, device: &wgpu::Device, need: AtlasGrowNeed) -> (bool, bool) {
        let mut dirty = false;
        let mut can_retry = true;
        if need.glyph_full && self.glyph_atlas.reset_or_grow(device) {
            dirty = true;
        }
        if need.ramp_full && self.ramp_atlas.reset_or_grow(device) {
            dirty = true;
        }
        if let Some((sw, sh)) = need.sprite_need {
            let (recreated, retry) = self.sprite_atlas.reset_or_grow(device, sw, sh);
            if recreated {
                dirty = true;
            }
            if !retry {
                can_retry = false;
            }
        }
        (dirty, can_retry)
    }

    /// 将当前帧 `ops` 直接渲染至目标 `target_view`：
    /// - 无图层/混合模式时走单 RenderPass / 单 Draw Call 直出快路径（0 离屏拷贝）；
    /// - 含 `PushLayer` / 混合 / 毛玻璃 / 滤镜时自动通过 `GpuEffectsEngine` 在单 `CommandEncoder` 内完成多 Pass 离屏合成。
    #[allow(clippy::too_many_arguments)]
    pub fn render_to_view(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ops: &[DrawOp<'_>],
        viewport: Region,
        scale_factor: f32,
        target_view: &wgpu::TextureView,
        phys_width: u32,
        phys_height: u32,
        clear_color: wgpu::Color,
    ) {
        self.render_to_view_with_damage_hints(
            device,
            queue,
            ops,
            viewport,
            scale_factor,
            target_view,
            phys_width,
            phys_height,
            clear_color,
            None,
        );
    }

    /// 面向 Swapchain 整帧清屏呈现的入口，同时接受可选的 `damage_hints` 脏区切片供多 Pass 毛玻璃
    /// 执行外扩采样框交集剪枝与模糊小纹理跨帧复用（绝不跳过 Swapchain 整屏清屏）。
    #[allow(clippy::too_many_arguments)]
    pub fn render_to_view_with_damage_hints(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ops: &[DrawOp<'_>],
        viewport: Region,
        scale_factor: f32,
        target_view: &wgpu::TextureView,
        phys_width: u32,
        phys_height: u32,
        clear_color: wgpu::Color,
        damage_hints: Option<&[Region]>,
    ) {
        self.text_layout_epoch = self.text_layout_epoch.wrapping_add(1);
        self.poll_warmed_subengines();
        if ops_have_layers_or_blend(ops) && !viewport.is_empty() {
            self.render_to_view_multi_pass(
                device,
                queue,
                ops,
                viewport,
                scale_factor,
                target_view,
                phys_width,
                phys_height,
                clear_color,
                damage_hints,
            );
            return;
        }

        if ops
            .iter()
            .any(|op| matches!(op.payload, DrawPayload::SceneCanvas(_)))
            && !viewport.is_empty()
        {
            self.render_to_view_with_scene_canvas(
                device,
                queue,
                ops,
                viewport,
                scale_factor,
                target_view,
                phys_width,
                phys_height,
                clear_color,
            );
            return;
        }

        let mut bind_group_dirty = false;
        for _attempt in 0..4 {
            match self.try_encode_ops(
                device,
                queue,
                ops,
                viewport,
                scale_factor,
                phys_width.max(1),
                phys_height.max(1),
            ) {
                Ok(()) => break,
                Err(need) => {
                    let (dirty, can_retry) = self.handle_atlas_grow(device, need);
                    if dirty {
                        bind_group_dirty = true;
                    }
                    if !can_retry {
                        break;
                    }
                }
            }
        }
        if let Some(slug) = &mut self.ui_slug_engine {
            slug.sync_and_finalize(device, queue);
        }

        if self.ensure_instance_and_extra_capacity(device) {
            bind_group_dirty = true;
        }
        if bind_group_dirty {
            self.rebuild_bind_group(device);
        }

        let slot0 = AlignedViewportSlot {
            uniform: ViewportUniform {
                size: [phys_width.max(1) as f32, phys_height.max(1) as f32],
                is_srgb: if self.target_is_srgb { 1.0 } else { 0.0 },
                lcd_glyph: if self.lcd_subpixel { 1.0 } else { 0.0 },
            },
            _pad: [0u8; 256 - core::mem::size_of::<ViewportUniform>()],
        };
        queue.write_buffer(&self.viewport_buf, 0, pod_as_bytes(&[slot0]));
        self.sync_instance_buffer(queue);

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("velox_wgpu_render_encoder"),
        });
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("velox_wgpu_render_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear_color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            if self.ui_slug_segments.is_empty() {
                if !self.uploaded_primitives.is_empty() {
                    rpass.set_pipeline(&self.pipeline);
                    rpass.set_bind_group(0, &self.bind_group, &[0]);
                    rpass.draw(0..6, 0..(self.uploaded_primitives.len() as u32));
                }
            } else {
                for &(p_start, p_end, s_start, s_end) in &self.ui_slug_segments {
                    if p_end > p_start {
                        rpass.set_pipeline(&self.pipeline);
                        rpass.set_bind_group(0, &self.bind_group, &[0]);
                        rpass.draw(0..6, p_start..p_end);
                    }
                    if s_end > s_start {
                        if let Some(slug) = &self.ui_slug_engine {
                            slug.draw_range(&mut rpass, s_start, s_end);
                        }
                    }
                }
            }
        }
        queue.submit([encoder.finish()]);
        if let Some(fx) = &mut self.effects {
            fx.tick_idle_frame();
        }
        if let Some(canvas) = &mut self.canvas_engine {
            canvas.tick_frame_reclaim();
        }
    }

    /// 面向持久离屏画布的 GPU 硬件脏区 Scissor 局部增量渲染（仅重绘 `dirty_regions` 覆盖的物理像素，保留未脏区域以压低 4K 功耗）。
    ///
    /// 若本帧包含复杂离屏图层/毛玻璃或 `dirty_regions` 为空，自动无缝回退至标准整帧 `render_to_view`。
    #[allow(clippy::too_many_arguments)]
    pub fn render_to_view_dirty(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ops: &[DrawOp<'_>],
        viewport: Region,
        scale_factor: f32,
        target_view: &wgpu::TextureView,
        phys_width: u32,
        phys_height: u32,
        dirty_regions: &[Region],
        clear_color: wgpu::Color,
    ) {
        let _ = self.render_to_view_dirty_with_copy(
            device,
            queue,
            ops,
            viewport,
            scale_factor,
            target_view,
            phys_width,
            phys_height,
            dirty_regions,
            clear_color,
            None,
        );
    }

    fn ensure_present_blit(&mut self, device: &wgpu::Device) -> &PresentBlitPipeline {
        if self.present_blit.is_none() {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("velox_present_blit_shader"),
                source: wgpu::ShaderSource::Wgsl(PRESENT_BLIT_WGSL.into()),
            });
            let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("velox_present_blit_bgl"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                }],
            });
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("velox_present_blit_layout"),
                bind_group_layouts: &[Some(&bgl)],
                immediate_size: 0,
            });
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("velox_present_blit_pipeline"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: self.target_format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: self.pipeline_cache.as_deref().map(|c| c.wgpu_cache()),
            });
            self.present_blit = Some(PresentBlitPipeline { pipeline, bgl });
        }
        self.present_blit.as_ref().unwrap()
    }

    /// 为持久离屏主纹理视图创建并缓存 1:1 全屏 `textureLoad` 上屏 Blit 用的 `BindGroup`。
    pub(crate) fn create_present_blit_bind_group(
        &mut self,
        device: &wgpu::Device,
        src_view: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        let blit = self.ensure_present_blit(device);
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("velox_present_blit_bg"),
            layout: &blit.bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(src_view),
            }],
        })
    }

    #[inline]
    fn encode_present_blit_pass(
        blit: &PresentBlitPipeline,
        encoder: &mut wgpu::CommandEncoder,
        src_bg: &wgpu::BindGroup,
        dst_view: &wgpu::TextureView,
    ) {
        let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("velox_present_blit_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: dst_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::DontCare(unsafe { wgpu::LoadOpDontCare::enabled() }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
            multiview_mask: None,
        });
        rpass.set_pipeline(&blit.pipeline);
        rpass.set_bind_group(0, src_bg, &[]);
        rpass.draw(0..3, 0..1);
    }

    /// 面向持久渲染目标的局部 Scissor 渲染 + 同 `CommandEncoder` 1:1 全屏 `textureLoad` Blit 上屏（单次 `queue.submit`）。
    ///
    /// 相比 `copy_texture_to_texture`，通过采样读 + 渲染目标写完成 1:1 搬运可彻底规避部分 GPU 驱动
    /// （如 NVIDIA RTX DX12）在两个 `RENDER_ATTACHMENT` 间执行 `CopyTextureRegion` 时触发的 DCC 压缩瓦片 1px 边框错位。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_to_view_dirty_with_blit(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ops: &[DrawOp<'_>],
        viewport: Region,
        scale_factor: f32,
        target_view: &wgpu::TextureView,
        phys_width: u32,
        phys_height: u32,
        dirty_regions: &[Region],
        clear_color: wgpu::Color,
        post_blit: Option<(&wgpu::BindGroup, &wgpu::TextureView)>,
    ) -> bool {
        self.render_to_view_dirty_inner(
            device,
            queue,
            ops,
            viewport,
            scale_factor,
            target_view,
            phys_width,
            phys_height,
            dirty_regions,
            clear_color,
            None,
            None,
            post_blit,
        )
    }

    /// 面向持久渲染目标的 GPU `Scroll-Blit` 滚动像素复用 + 局部 Scissor 重绘 + 同 `CommandEncoder` 上屏搬运（单次 `queue.submit`）。
    ///
    /// 当提供 `scroll_blit = Some((persistent_tex, plan))` 且当前缩放为整数倍时：
    /// 1. 在同一 `CommandEncoder` 内先经无 `RENDER_ATTACHMENT` 标记的惰性暂存纹理完成 `src_rect → dst_rect` 无错位搬移；
    /// 2. 仅对新露出的 1–2 行窄带（`plan.dirty_rects`）编码图元并 Scissor 重绘；
    /// 3. 同编码器完成上屏搬运，整帧 GPU 编码与片元着色开销直降 80%–90%。
    #[allow(clippy::too_many_arguments)]
    pub fn render_to_view_dirty_with_scroll_blit(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ops: &[DrawOp<'_>],
        viewport: Region,
        scale_factor: f32,
        target_view: &wgpu::TextureView,
        phys_width: u32,
        phys_height: u32,
        dirty_regions: &[Region],
        scroll_blit: Option<(&wgpu::Texture, &crate::damage::ScrollBlitPlan)>,
        clear_color: wgpu::Color,
        post_copy: Option<(&wgpu::Texture, &wgpu::Texture)>,
        post_blit: Option<(&wgpu::BindGroup, &wgpu::TextureView)>,
    ) -> bool {
        if post_blit.is_none() {
            if let Some((src_tex, dst_tex)) = post_copy {
                if src_tex.usage().contains(wgpu::TextureUsages::TEXTURE_BINDING)
                    && dst_tex.usage().contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
                    && dst_tex.format() == self.target_format
                {
                    let src_view = src_tex.create_view(&wgpu::TextureViewDescriptor::default());
                    let dst_view = dst_tex.create_view(&wgpu::TextureViewDescriptor::default());
                    let src_bg = self.create_present_blit_bind_group(device, &src_view);
                    return self.render_to_view_dirty_inner(
                        device,
                        queue,
                        ops,
                        viewport,
                        scale_factor,
                        target_view,
                        phys_width,
                        phys_height,
                        dirty_regions,
                        clear_color,
                        scroll_blit,
                        None,
                        Some((&src_bg, &dst_view)),
                    );
                }
            }
        }
        self.render_to_view_dirty_inner(
            device,
            queue,
            ops,
            viewport,
            scale_factor,
            target_view,
            phys_width,
            phys_height,
            dirty_regions,
            clear_color,
            scroll_blit,
            post_copy,
            post_blit,
        )
    }

    /// 面向持久渲染目标的局部 Scissor 渲染 + 同 `CommandEncoder` 上屏搬运（单次 `queue.submit`）。
    ///
    /// - 若源/目标纹理分别支持 `TEXTURE_BINDING` 与 `RENDER_ATTACHMENT`，自动走 1:1 `textureLoad` 全屏 Blit
    ///   以规避部分驱动 `CopyTextureRegion` DCC 瓦片错位；否则退回 `copy_texture_to_texture`。
    /// - 返回 `true` 表示本次实际命中了 `LoadOp::Load + set_scissor_rect` 局部增量重绘（并跳过非脏区图元 CPU 编码）；
    /// - 返回 `false` 表示因透明底、多 Pass 图层或 `SceneCanvas` 退化为整屏重绘（若传入 `post_copy`，同样在提交后完成上屏）。
    #[allow(clippy::too_many_arguments)]
    pub fn render_to_view_dirty_with_copy(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ops: &[DrawOp<'_>],
        viewport: Region,
        scale_factor: f32,
        target_view: &wgpu::TextureView,
        phys_width: u32,
        phys_height: u32,
        dirty_regions: &[Region],
        clear_color: wgpu::Color,
        post_copy: Option<(&wgpu::Texture, &wgpu::Texture)>,
    ) -> bool {
        if let Some((src_tex, dst_tex)) = post_copy {
            if src_tex.usage().contains(wgpu::TextureUsages::TEXTURE_BINDING)
                && dst_tex.usage().contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
                && dst_tex.format() == self.target_format
            {
                let src_view = src_tex.create_view(&wgpu::TextureViewDescriptor::default());
                let dst_view = dst_tex.create_view(&wgpu::TextureViewDescriptor::default());
                let src_bg = self.create_present_blit_bind_group(device, &src_view);
                return self.render_to_view_dirty_inner(
                    device,
                    queue,
                    ops,
                    viewport,
                    scale_factor,
                    target_view,
                    phys_width,
                    phys_height,
                    dirty_regions,
                    clear_color,
                    None,
                    None,
                    Some((&src_bg, &dst_view)),
                );
            }
        }
        self.render_to_view_dirty_inner(
            device,
            queue,
            ops,
            viewport,
            scale_factor,
            target_view,
            phys_width,
            phys_height,
            dirty_regions,
            clear_color,
            None,
            post_copy,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_to_view_dirty_inner(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ops: &[DrawOp<'_>],
        viewport: Region,
        scale_factor: f32,
        target_view: &wgpu::TextureView,
        phys_width: u32,
        phys_height: u32,
        dirty_regions: &[Region],
        clear_color: wgpu::Color,
        scroll_blit: Option<(&wgpu::Texture, &crate::damage::ScrollBlitPlan)>,
        post_copy: Option<(&wgpu::Texture, &wgpu::Texture)>,
        post_blit: Option<(&wgpu::BindGroup, &wgpu::TextureView)>,
    ) -> bool {
        self.text_layout_epoch = self.text_layout_epoch.wrapping_add(1);
        let pw = phys_width.max(1);
        let ph = phys_height.max(1);
        if post_blit.is_some() {
            let _ = self.ensure_present_blit(device);
        }
        let submit_present_only =
            |blit_pipe: Option<&PresentBlitPipeline>,
             post_copy: Option<(&wgpu::Texture, &wgpu::Texture)>,
             post_blit: Option<(&wgpu::BindGroup, &wgpu::TextureView)>| {
                if let (Some(blit), Some((src_bg, dst_view))) = (blit_pipe, post_blit) {
                    let mut blit_enc =
                        device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("velox_wgpu_persistent_blit_encoder"),
                        });
                    Self::encode_present_blit_pass(blit, &mut blit_enc, src_bg, dst_view);
                    queue.submit([blit_enc.finish()]);
                } else if let Some((src_tex, dst_tex)) = post_copy {
                    let mut copy_enc =
                        device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("velox_wgpu_persistent_copy_encoder"),
                        });
                    copy_enc.copy_texture_to_texture(
                        src_tex.as_image_copy(),
                        dst_tex.as_image_copy(),
                        wgpu::Extent3d {
                            width: pw,
                            height: ph,
                            depth_or_array_layers: 1,
                        },
                    );
                    queue.submit([copy_enc.finish()]);
                }
            };

        if dirty_regions.is_empty() {
            self.render_to_view(
                device,
                queue,
                ops,
                viewport,
                scale_factor,
                target_view,
                pw,
                ph,
                clear_color,
            );
            submit_present_only(self.present_blit.as_ref(), post_copy, post_blit);
            return false;
        }
        if crate::renderers::software::ops_have_layers_or_blend(ops) && !viewport.is_empty() {
            // 透传精确脏区列表供 `backdrop-filter` 执行外扩采样框交集跳过与模糊小纹理复用
            self.render_to_view_multi_pass(
                device,
                queue,
                ops,
                viewport,
                scale_factor,
                target_view,
                pw,
                ph,
                clear_color,
                Some(dirty_regions),
            );
            submit_present_only(self.present_blit.as_ref(), post_copy, post_blit);
            return false;
        }
        // A load-and-repaint pass is safe if either `ops[0]` already covers the full viewport
        // opaquely, or `clear_color` is opaque (we then inject a single scissor-clipped opaque
        // backdrop quad at `primitives[0]` to wipe prior pixels even when forward occlusion
        // culling shrank `ops[0].clip` under sidebars/topbars).
        let ops_cover_viewport = ops.first().is_some_and(|op| {
            matches!(op.payload, DrawPayload::Quad { rounded: 0, border_width: 0, .. })
                && op.clip_radius == 0
                && crate::renderers::software::opaque_core_rect(op).intersect(viewport) == viewport
        });
        let clear_is_opaque = clear_color.a >= 0.999;
        if (!ops_cover_viewport && !clear_is_opaque)
            || ops.iter().any(|op| matches!(op.payload, DrawPayload::SceneCanvas(_)))
        {
            self.render_to_view(
                device,
                queue,
                ops,
                viewport,
                scale_factor,
                target_view,
                pw,
                ph,
                clear_color,
            );
            submit_present_only(self.present_blit.as_ref(), post_copy, post_blit);
            return false;
        }

        let sf = scale_factor.clamp(0.5, 4.0);
        // 校验 GPU Scroll-Blit 几何（仅整数缩放比下像素网格完全对齐，零亚像素重采样模糊）
        let active_scroll_copy: Option<(&wgpu::Texture, u32, u32, u32, u32, u32, u32)> =
            if let Some((ptex, plan)) = scroll_blit {
                let is_int_sf = (sf - sf.round()).abs() < 0.001;
                let s_int = sf.round().max(1.0) as i32;
                let clip = plan.blit.clip.intersect(viewport);
                let dx = plan.blit.dx;
                let dy = plan.blit.dy;
                let (src, dst) = if dy < 0 {
                    let h = clip.h.saturating_add(dy);
                    (
                        Region::new(clip.x, clip.y.saturating_sub(dy), clip.w, h),
                        Region::new(clip.x, clip.y, clip.w, h),
                    )
                } else if dy > 0 {
                    let h = clip.h.saturating_sub(dy);
                    (
                        Region::new(clip.x, clip.y, clip.w, h),
                        Region::new(clip.x, clip.y.saturating_add(dy), clip.w, h),
                    )
                } else if dx < 0 {
                    let w = clip.w.saturating_add(dx);
                    (
                        Region::new(clip.x.saturating_sub(dx), clip.y, w, clip.h),
                        Region::new(clip.x, clip.y, w, clip.h),
                    )
                } else if dx > 0 {
                    let w = clip.w.saturating_sub(dx);
                    (
                        Region::new(clip.x, clip.y, w, clip.h),
                        Region::new(clip.x.saturating_add(dx), clip.y, w, clip.h),
                    )
                } else {
                    (Region::EMPTY, Region::EMPTY)
                };
                if is_int_sf
                    && !src.is_empty()
                    && src.w == dst.w
                    && src.h == dst.h
                    && ptex.usage().contains(wgpu::TextureUsages::COPY_SRC)
                    && ptex.usage().contains(wgpu::TextureUsages::COPY_DST)
                {
                    let sx = (src.x.max(0) as i32 * s_int) as u32;
                    let sy = (src.y.max(0) as i32 * s_int) as u32;
                    let ddx = (dst.x.max(0) as i32 * s_int) as u32;
                    let ddy = (dst.y.max(0) as i32 * s_int) as u32;
                    let cw = (src.w.max(0) as i32 * s_int) as u32;
                    let ch = (src.h.max(0) as i32 * s_int) as u32;
                    if cw > 0
                        && ch > 0
                        && sx.saturating_add(cw) <= pw
                        && sy.saturating_add(ch) <= ph
                        && ddx.saturating_add(cw) <= pw
                        && ddy.saturating_add(ch) <= ph
                    {
                        Some((ptex, sx, sy, ddx, ddy, cw, ch))
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };
        let eff_dirty_regions: &[Region] = match (active_scroll_copy.is_some(), scroll_blit) {
            (true, Some((_, plan))) => plan.dirty.as_slice(),
            _ => dirty_regions,
        };
        if active_scroll_copy.is_none() && eff_dirty_regions.is_empty() {
            submit_present_only(self.present_blit.as_ref(), post_copy, post_blit);
            return true;
        }

        // 计算所有脏矩形在逻辑空间与物理空间中的并集包围盒（物理包围盒严格与 Scissor 同源，包含细线与取整余量）
        let mut du_x0 = i16::MAX;
        let mut du_y0 = i16::MAX;
        let mut du_x1 = i16::MIN;
        let mut du_y1 = i16::MIN;
        let mut phys_x0 = u32::MAX;
        let mut phys_y0 = u32::MAX;
        let mut phys_x1 = 0u32;
        let mut phys_y1 = 0u32;
        for &d in eff_dirty_regions {
            let c = d.intersect(viewport);
            if !c.is_empty() {
                du_x0 = du_x0.min(c.x);
                du_y0 = du_y0.min(c.y);
                du_x1 = du_x1.max(c.right());
                du_y1 = du_y1.max(c.bottom());
                let (sx, sy, sw, sh) = Self::dirty_region_to_phys_scissor(d, viewport, sf, pw, ph);
                if sw > 0 && sh > 0 {
                    phys_x0 = phys_x0.min(sx);
                    phys_y0 = phys_y0.min(sy);
                    phys_x1 = phys_x1.max(sx.saturating_add(sw));
                    phys_y1 = phys_y1.max(sy.saturating_add(sh));
                }
            }
        }
        let has_dirty_draw = du_x0 < du_x1 && du_y0 < du_y1 && phys_x0 < phys_x1 && phys_y0 < phys_y1;
        if !has_dirty_draw && active_scroll_copy.is_none() {
            submit_present_only(self.present_blit.as_ref(), post_copy, post_blit);
            return true;
        }
        let dirty_union = if has_dirty_draw {
            Region::new(
                du_x0.saturating_sub(2),
                du_y0.saturating_sub(2),
                du_x1.saturating_sub(du_x0).saturating_add(4),
                du_y1.saturating_sub(du_y0).saturating_add(4),
            )
            .intersect(viewport)
        } else {
            Region::EMPTY
        };
        let dirty_phys_union = if has_dirty_draw {
            Region::new(
                phys_x0.min(i16::MAX as u32) as i16,
                phys_y0.min(i16::MAX as u32) as i16,
                phys_x1.saturating_sub(phys_x0).min(i16::MAX as u32) as i16,
                phys_y1.saturating_sub(phys_y0).min(i16::MAX as u32) as i16,
            )
        } else {
            Region::EMPTY
        };

        let clear_backdrop = if has_dirty_draw && !ops_cover_viewport && clear_is_opaque {
            Some((dirty_phys_union, clear_color))
        } else {
            None
        };

        let mut bind_group_dirty = false;
        if has_dirty_draw {
            for _attempt in 0..4 {
                match self.try_encode_ops_filtered(
                    device,
                    queue,
                    ops,
                    viewport,
                    sf,
                    pw,
                    ph,
                    Some((dirty_union, dirty_phys_union)),
                    clear_backdrop,
                ) {
                    Ok(()) => break,
                    Err(need) => {
                        let (dirty, can_retry) = self.handle_atlas_grow(device, need);
                        if dirty {
                            bind_group_dirty = true;
                        }
                        if !can_retry {
                            break;
                        }
                    }
                }
            }
            if let Some(slug) = &mut self.ui_slug_engine {
                slug.sync_and_finalize(device, queue);
            }
            if self.ensure_instance_and_extra_capacity(device) {
                bind_group_dirty = true;
            }
            if bind_group_dirty {
                self.rebuild_bind_group(device);
            }

            self.sync_viewport_slot0(queue, pw, ph);
            self.sync_instance_buffer(queue);
        }

        if let Some((_, _, _, _, _, cw, ch)) = active_scroll_copy {
            let need_realloc = match &self.scroll_scratch_tex {
                Some((_, sw, sh)) => *sw < cw || *sh < ch,
                None => true,
            };
            if need_realloc {
                let scratch = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("velox_wgpu_scroll_scratch"),
                    size: wgpu::Extent3d {
                        width: cw,
                        height: ch,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.target_format,
                    usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                self.scroll_scratch_tex = Some((scratch, cw, ch));
            }
        }

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("velox_wgpu_dirty_scissor_encoder"),
        });
        if let (Some((ptex, sx, sy, dx, dy, cw, ch)), Some((scratch, _, _))) =
            (active_scroll_copy, &self.scroll_scratch_tex)
        {
            let extent = wgpu::Extent3d {
                width: cw,
                height: ch,
                depth_or_array_layers: 1,
            };
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: ptex,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: sx, y: sy, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyTextureInfo {
                    texture: scratch,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                extent,
            );
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: scratch,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyTextureInfo {
                    texture: ptex,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: dx, y: dy, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                extent,
            );
        }
        if has_dirty_draw {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("velox_wgpu_dirty_scissor_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            if !self.uploaded_primitives.is_empty() || !self.ui_slug_segments.is_empty() {
                for &d in eff_dirty_regions {
                    let (sx, sy, sw, sh) =
                        Self::dirty_region_to_phys_scissor(d, viewport, sf, pw, ph);
                    if sw > 0 && sh > 0 {
                        rpass.set_scissor_rect(sx, sy, sw, sh);
                        if self.ui_slug_segments.is_empty() {
                            rpass.set_pipeline(&self.pipeline);
                            rpass.set_bind_group(0, &self.bind_group, &[0]);
                            rpass.draw(0..6, 0..(self.uploaded_primitives.len() as u32));
                        } else {
                            for &(p_start, p_end, s_start, s_end) in &self.ui_slug_segments {
                                if p_end > p_start {
                                    rpass.set_pipeline(&self.pipeline);
                                    rpass.set_bind_group(0, &self.bind_group, &[0]);
                                    rpass.draw(0..6, p_start..p_end);
                                }
                                if s_end > s_start {
                                    if let Some(slug) = &self.ui_slug_engine {
                                        slug.draw_range(&mut rpass, s_start, s_end);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        // 在同一个 CommandEncoder 末尾将持久渲染目标 1:1 上屏（优先 `textureLoad` 全屏 Blit 规避 DX12 `CopyTextureRegion` DCC 瓦片错位）
        if let (Some(blit), Some((src_bg, dst_view))) = (self.present_blit.as_ref(), post_blit) {
            Self::encode_present_blit_pass(blit, &mut encoder, src_bg, dst_view);
        } else if let Some((src_tex, dst_tex)) = post_copy {
            encoder.copy_texture_to_texture(
                src_tex.as_image_copy(),
                dst_tex.as_image_copy(),
                wgpu::Extent3d {
                    width: pw,
                    height: ph,
                    depth_or_array_layers: 1,
                },
            );
        }
        queue.submit([encoder.finish()]);
        if let Some(fx) = &mut self.effects {
            fx.tick_idle_frame();
        }
        if let Some(canvas) = &mut self.canvas_engine {
            canvas.tick_frame_reclaim();
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn render_to_view_multi_pass(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ops: &[DrawOp<'_>],
        viewport: Region,
        scale_factor: f32,
        target_view: &wgpu::TextureView,
        phys_width: u32,
        phys_height: u32,
        clear_color: wgpu::Color,
        dirty_regions: Option<&[Region]>,
    ) {
        let pw = phys_width.max(1);
        let ph = phys_height.max(1);
        let sf = scale_factor.clamp(0.5, 4.0);
        let use_ttf = crate::display::ttf_atlas::has_system_font();
        let is_srgb = self.target_is_srgb;

        self.ensure_effects_engine(device, queue);
        if ops
            .iter()
            .any(|op| matches!(op.payload, DrawPayload::SceneCanvas(_)))
        {
            self.ensure_canvas_engine(device);
            self.ensure_ui_slug_engine(device);
        }

        let mut bind_group_dirty = false;
        for _attempt in 0..4 {
            match self.try_plan_multi_pass(
                device,
                queue,
                ops,
                viewport,
                sf,
                use_ttf,
                pw,
                ph,
                clear_color,
                is_srgb,
                dirty_regions,
            ) {
                Ok(()) => break,
                Err(need) => {
                    let (dirty, can_retry) = self.handle_atlas_grow(device, need);
                    if dirty {
                        bind_group_dirty = true;
                    }
                    if !can_retry {
                        break;
                    }
                }
            }
        }

        if let Some(slug) = &mut self.ui_slug_engine {
            slug.sync_and_finalize(device, queue);
        }

        if self.ensure_instance_and_extra_capacity(device) {
            bind_group_dirty = true;
        }
        if self.viewport_slots.len() > self.viewport_capacity {
            self.viewport_capacity = self.viewport_slots.len().next_power_of_two();
            self.viewport_buf = Self::create_viewport_buffer(device, self.viewport_capacity);
            self.last_viewport_slot0 = None;
            bind_group_dirty = true;
        }
        if bind_group_dirty {
            self.rebuild_bind_group(device);
        }

        if !self.viewport_slots.is_empty() {
            Self::write_buffer_direct(
                queue,
                &self.viewport_buf,
                0,
                pod_as_bytes(&self.viewport_slots),
            );
            self.last_viewport_slot0 = None;
        }
        self.sync_instance_buffer(queue);

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("velox_wgpu_multi_pass_encoder"),
        });
        let raw_cache = self.pipeline_cache.as_deref().map(|c| c.wgpu_cache());
        let had_canvas = self.canvas_engine.is_some();
        if let Some(ref mut fx) = self.effects {
            fx.execute_steps(
                device,
                queue,
                &mut encoder,
                &self.pipeline,
                &self.bind_group,
                &self.linear_sampler,
                &self.external_textures,
                ops,
                &mut self.canvas_engine,
                &mut self.ui_slug_engine,
                raw_cache,
                self.target_format,
                target_view,
            );
        }
        if !had_canvas && self.canvas_engine.is_some() {
            if let Some(c) = &self.pipeline_cache {
                c.persist();
            }
        }
        queue.submit([encoder.finish()]);
        if let Some(fx) = &mut self.effects {
            fx.end_frame_reclaim();
        }
        if let Some(canvas) = &mut self.canvas_engine {
            canvas.tick_frame_reclaim();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn try_plan_multi_pass(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ops: &[DrawOp<'_>],
        viewport: Region,
        sf: f32,
        use_ttf: bool,
        pw: u32,
        ph: u32,
        clear_color: wgpu::Color,
        is_srgb: bool,
        dirty_regions: Option<&[Region]>,
    ) -> Result<(), AtlasGrowNeed> {
        struct LayerFrame<'a> {
            tex_idx: usize,
            active_w: u32,
            active_h: u32,
            origin_x: f32,
            origin_y: f32,
            viewport_slot: u32,
            cleared: bool,
            clear_col: wgpu::Color,
            batch_start: u32,
            spec: Option<&'a LayerSpec<'a>>,
            body_phys: Region,
            buf_rect: Region,
            parent_clip_phys: Region,
        }

        self.primitives.clear();
        self.extra_prims.clear();
        self.viewport_slots.clear();
        if let Some(slug) = &mut self.ui_slug_engine {
            slug.begin_frame();
        }
        let mut fx = self.effects.take().expect("effects engine initialized");
        fx.begin_frame();

        let root_idx = fx.pool.acquire(device, pw, ph);
        let root_tex_sz = (fx.pool.get(root_idx).width, fx.pool.get(root_idx).height);
        let root_vp_slot = 0u32;
        self.viewport_slots.push(AlignedViewportSlot {
            uniform: ViewportUniform {
                size: [root_tex_sz.0 as f32, root_tex_sz.1 as f32],
                is_srgb: if is_srgb { 1.0 } else { 0.0 },
                lcd_glyph: if self.lcd_subpixel { 1.0 } else { 0.0 },
            },
            _pad: [0u8; 256 - core::mem::size_of::<ViewportUniform>()],
        });

        let mut stack: Vec<LayerFrame<'_>> = Vec::with_capacity(8);
        let mut pending_backdrop_pins: Vec<(usize, super::layer_pool::BackdropCacheKey, u64)> =
            Vec::new();
        stack.push(LayerFrame {
            tex_idx: root_idx,
            active_w: pw,
            active_h: ph,
            origin_x: 0.0,
            origin_y: 0.0,
            viewport_slot: root_vp_slot,
            cleared: false,
            clear_col: clear_color,
            batch_start: 0,
            spec: None,
            body_phys: Region::new(0, 0, pw as i16, ph as i16),
            buf_rect: Region::new(0, 0, pw as i16, ph as i16),
            parent_clip_phys: Region::new(0, 0, pw as i16, ph as i16),
        });

        let flush_top = |stack: &mut [LayerFrame<'_>], fx: &mut GpuEffectsEngine, prim_len: u32| {
            let Some(top) = stack.last_mut() else {
                return;
            };
            if !top.cleared || prim_len > top.batch_start {
                let clear = if !top.cleared {
                    top.cleared = true;
                    Some(top.clear_col)
                } else {
                    None
                };
                fx.steps.push(GpuPassStep::DrawBatch {
                    target_idx: top.tex_idx,
                    clear,
                    viewport_slot: top.viewport_slot,
                    prim_start: top.batch_start,
                    prim_end: prim_len,
                });
                top.batch_start = prim_len;
            }
        };

        let result: Result<(), AtlasGrowNeed> = (|| {
            for (op_idx, op) in ops.iter().enumerate() {
                match op.payload {
                    DrawPayload::PushLayer(spec) => {
                        flush_top(&mut stack, &mut fx, self.primitives.len() as u32);
                        let parent = stack.last().unwrap();
                        let parent_idx = parent.tex_idx;
                        let parent_aw = parent.active_w;
                        let parent_ah = parent.active_h;
                        let parent_ox = parent.origin_x;
                        let parent_oy = parent.origin_y;
                        let parent_tex_sz = (fx.pool.get(parent_idx).width, fx.pool.get(parent_idx).height);

                        let body_phys = snap_bounds_region_scaled(spec.bounds, sf);
                        let parent_clip_phys = snap_clip_region_scaled(op.clip, sf);

                        // 1. 实时毛玻璃 `backdrop-filter`
                        if !spec.backdrop_filter.is_empty() && !body_phys.is_empty() {
                            let bd = spec.backdrop_filter;
                            let blur_px = (bd.blur_radius as f32) * sf;
                            let pad = (blur_px * 2.0).ceil() as i16;
                            let local_body = Region::new(
                                body_phys.x.saturating_sub(parent_ox as i16),
                                body_phys.y.saturating_sub(parent_oy as i16),
                                body_phys.w,
                                body_phys.h,
                            );
                            let raw_sample = Region::new(
                                local_body.x.saturating_sub(pad),
                                local_body.y.saturating_sub(pad),
                                local_body.w.saturating_add(pad.saturating_mul(2)),
                                local_body.h.saturating_add(pad.saturating_mul(2)),
                            );
                            let (sx, sy, sw, sh) = clamp_rect_u32(raw_sample, parent_aw, parent_ah);
                            if sw > 0 && sh > 0 {
                                // 脏矩形锥体剪枝（Dirty-Tile Blur Culling）：
                                // 仅当位于根图层、外扩采样区 `[sx, sy, sw, sh]` 与本帧所有脏区无交集，
                                // 且下方覆盖该采样区的背景图元特征哈希严格未变时，直接复用上一帧已模糊小纹理，跳过全部 Kawase Pass。
                                let bd_cache_key = super::layer_pool::BackdropCacheKey {
                                    sx,
                                    sy,
                                    sw,
                                    sh,
                                    blur_px_q4: (blur_px * 4.0).round().clamp(0.0, u16::MAX as f32) as u16,
                                    is_srgb,
                                };
                                let underlay_hash_opt = if stack.len() == 1 && blur_px >= 0.5 {
                                    let sample_logical = Region::new(
                                        ((sx as f32) / sf).floor().max(0.0) as i16,
                                        ((sy as f32) / sf).floor().max(0.0) as i16,
                                        ((sw as f32) / sf).ceil().max(1.0) as i16,
                                        ((sh as f32) / sf).ceil().max(1.0) as i16,
                                    );
                                    compute_backdrop_underlay_hash(&ops[..op_idx], sample_logical, clear_color)
                                } else {
                                    None
                                };
                                let can_reuse_backdrop = underlay_hash_opt.is_some()
                                    && dirty_regions.is_some_and(|dirty| {
                                        !dirty.is_empty()
                                            && !dirty_intersects_phys_rect(dirty, sx, sy, sw, sh, sf)
                                    });
                                let (bd_blurred, reused_cached_blur) = if can_reuse_backdrop {
                                    let uh = underlay_hash_opt.unwrap();
                                    if let Some(hit_idx) = fx.pool.lookup_backdrop(bd_cache_key, uh) {
                                        (hit_idx, true)
                                    } else {
                                        let bd_raw = fx.pool.acquire(device, sw, sh);
                                        fx.steps.push(GpuPassStep::CopyRect {
                                            src_idx: parent_idx,
                                            src_origin: (sx, sy),
                                            dst_idx: bd_raw,
                                            dst_origin: (0, 0),
                                            size: (sw, sh),
                                        });
                                        let b = fx.plan_kawase_blur(device, bd_raw, sw, sh, blur_px, is_srgb);
                                        if b != bd_raw {
                                            fx.pool.release(bd_raw);
                                        }
                                        (b, false)
                                    }
                                } else {
                                    let bd_raw = fx.pool.acquire(device, sw, sh);
                                    fx.steps.push(GpuPassStep::CopyRect {
                                        src_idx: parent_idx,
                                        src_origin: (sx, sy),
                                        dst_idx: bd_raw,
                                        dst_origin: (0, 0),
                                        size: (sw, sh),
                                    });
                                    let b = if blur_px >= 0.5 {
                                        let blurred = fx.plan_kawase_blur(device, bd_raw, sw, sh, blur_px, is_srgb);
                                        if blurred != bd_raw {
                                            fx.pool.release(bd_raw);
                                        }
                                        blurred
                                    } else {
                                        bd_raw
                                    };
                                    (b, false)
                                };

                                let dst_rect_bd = [
                                    local_body.x as f32,
                                    local_body.y as f32,
                                    local_body.w as f32,
                                    local_body.h as f32,
                                ];
                                let clip_rect_bd = [
                                    parent_clip_phys.x as f32 - parent_ox,
                                    parent_clip_phys.y as f32 - parent_oy,
                                    parent_clip_phys.right() as f32 - parent_ox,
                                    parent_clip_phys.bottom() as f32 - parent_oy,
                                ];
                                let (snap_idx, snap_ox, snap_oy, snap_tw, snap_th) = fx
                                    .acquire_subrect_snapshot(
                                        device,
                                        parent_idx,
                                        parent_aw,
                                        parent_ah,
                                        dst_rect_bd,
                                        clip_rect_bd,
                                    );

                                let bd_tex_sz = (fx.pool.get(bd_blurred).width, fx.pool.get(bd_blurred).height);
                                let mut u = EffectUniform::default();
                                u.tex_sizes = [
                                    parent_tex_sz.0 as f32,
                                    parent_tex_sz.1 as f32,
                                    bd_tex_sz.0 as f32,
                                    bd_tex_sz.1 as f32,
                                ];
                                u.dst_rect = dst_rect_bd;
                                u.src_rect = [sx as f32, sy as f32, sw as f32, sh as f32];
                                u.clip_rect = clip_rect_bd;
                                u.body_rect = u.dst_rect;
                                u.radii = [
                                    (spec.clip_radii.tl as f32) * sf,
                                    (spec.clip_radii.tr as f32) * sf,
                                    (spec.clip_radii.br as f32) * sf,
                                    (spec.clip_radii.bl as f32) * sf,
                                ];
                                u.params = [
                                    (spec.opacity as f32) * (1.0 / 255.0),
                                    0.0,
                                    EFFECT_KIND_BACKDROP,
                                    0.0,
                                ];
                                u.set_color_matrix(bd.color_matrix);
                                u.flags[1] = if spec.clip_path.is_some() { 1.0 } else { 0.0 };
                                u.flags[2] = (bd.noise_amount as f32) * (1.0 / 255.0) * 0.12;
                                u.flags[3] = if is_srgb { 1.0 } else { 0.0 };
                                u.tint = color_to_f32(bd.tint);
                                u.extra = [snap_ox, snap_oy, snap_tw, snap_th];

                                let slot = fx.push_slot(u);
                                let mask_path = spec.clip_path.map(|p| {
                                    (
                                        std::string::String::from(p.as_str()),
                                        local_body.w.max(1) as u32,
                                        local_body.h.max(1) as u32,
                                    )
                                });
                                fx.steps.push(GpuPassStep::Effect {
                                    dst_idx: parent_idx,
                                    clear_dst: false,
                                    dont_care_scissor: None,
                                    src_idx: bd_blurred,
                                    dst_snap_idx: snap_idx,
                                    mask_path,
                                    effect_slot: slot,
                                    use_hw_blend: false,
                                });
                                if !reused_cached_blur {
                                    if let Some(uh) = underlay_hash_opt {
                                        // 延迟至 `try_plan_multi_pass` 整体成功后才钉住缓存，
                                        // 避免中途因 `AtlasGrowNeed` 触发重试时把尚未执行的未初始化纹理钉进跨帧缓存；
                                        // 同时本帧保持 `bd_blurred` 处于 `in_use = true`，防止同帧后续 Pass 覆写其内容。
                                        pending_backdrop_pins.push((bd_blurred, bd_cache_key, uh));
                                    } else {
                                        fx.pool.release(bd_blurred);
                                    }
                                } else {
                                    fx.pool.release(bd_blurred);
                                }
                                fx.pool.release(snap_idx);
                            }
                        }

                        // 2. 为新隔离图层分配离屏目标并压栈
                        let (fl, ft, fr, fb) = spec.filter.outset();
                        let pl = ((fl as f32) * sf).ceil() as i16;
                        let pt = ((ft as f32) * sf).ceil() as i16;
                        let pr = ((fr as f32) * sf).ceil() as i16;
                        let pb = ((fb as f32) * sf).ceil() as i16;
                        let buf_rect = Region::new(
                            body_phys.x.saturating_sub(pl),
                            body_phys.y.saturating_sub(pt),
                            body_phys.w.saturating_add(pl).saturating_add(pr).max(1),
                            body_phys.h.saturating_add(pt).saturating_add(pb).max(1),
                        );
                        let lw = buf_rect.w.max(1) as u32;
                        let lh = buf_rect.h.max(1) as u32;
                        let layer_tex = fx.pool.acquire(device, lw, lh);
                        let ltex_sz = (fx.pool.get(layer_tex).width, fx.pool.get(layer_tex).height);
                        let vp_slot = self.viewport_slots.len() as u32;
                        self.viewport_slots.push(AlignedViewportSlot {
                            uniform: ViewportUniform {
                                size: [ltex_sz.0 as f32, ltex_sz.1 as f32],
                                is_srgb: if is_srgb { 1.0 } else { 0.0 },
                                lcd_glyph: if self.lcd_subpixel { 1.0 } else { 0.0 },
                            },
                            _pad: [0u8; 256 - core::mem::size_of::<ViewportUniform>()],
                        });

                        stack.push(LayerFrame {
                            tex_idx: layer_tex,
                            active_w: lw,
                            active_h: lh,
                            origin_x: buf_rect.x as f32,
                            origin_y: buf_rect.y as f32,
                            viewport_slot: vp_slot,
                            cleared: false,
                            clear_col: wgpu::Color::TRANSPARENT,
                            batch_start: self.primitives.len() as u32,
                            spec: Some(spec),
                            body_phys,
                            buf_rect,
                            parent_clip_phys,
                        });
                    }

                    DrawPayload::PopLayer => {
                        if stack.len() <= 1 {
                            continue;
                        }
                        flush_top(&mut stack, &mut fx, self.primitives.len() as u32);
                        let layer = stack.pop().unwrap();
                        if let Some(parent_mut) = stack.last_mut() {
                            parent_mut.batch_start = self.primitives.len() as u32;
                        }
                        let Some(spec) = layer.spec else {
                            continue;
                        };
                        let parent = stack.last().unwrap();
                        let parent_idx = parent.tex_idx;
                        let parent_aw = parent.active_w;
                        let parent_ah = parent.active_h;
                        let parent_ox = parent.origin_x;
                        let parent_oy = parent.origin_y;
                        let parent_tex_sz = (fx.pool.get(parent_idx).width, fx.pool.get(parent_idx).height);

                        let local_buf = [
                            layer.buf_rect.x as f32 - parent_ox,
                            layer.buf_rect.y as f32 - parent_oy,
                            layer.buf_rect.w as f32,
                            layer.buf_rect.h as f32,
                        ];
                        let local_body = [
                            layer.body_phys.x as f32 - parent_ox,
                            layer.body_phys.y as f32 - parent_oy,
                            layer.body_phys.w as f32,
                            layer.body_phys.h as f32,
                        ];
                        let clip_f = [
                            layer.parent_clip_phys.x as f32 - parent_ox,
                            layer.parent_clip_phys.y as f32 - parent_oy,
                            layer.parent_clip_phys.right() as f32 - parent_ox,
                            layer.parent_clip_phys.bottom() as f32 - parent_oy,
                        ];

                        // 计算经 2D 仿射变换后的目标绘制矩形
                        let dst_rect = if let Some(mut t) = spec.transform {
                            if !t.is_identity() {
                                t.e *= sf;
                                t.f *= sf;
                                let cx = local_body[0] + local_body[2] * 0.5;
                                let cy = local_body[1] + local_body[3] * 0.5;
                                let xreg = t.centered_at(cx, cy).transform_region(Region::new(
                                    local_buf[0] as i16,
                                    local_buf[1] as i16,
                                    local_buf[2] as i16,
                                    local_buf[3] as i16,
                                ));
                                [xreg.x as f32, xreg.y as f32, xreg.w as f32, xreg.h as f32]
                            } else {
                                local_buf
                            }
                        } else {
                            local_buf
                        };

                        // 1. 若启用任意子树 `drop_shadow`：提取 Alpha（含 SVG Path 遮罩）-> Kawase Blur -> 变换偏移合成到父层
                        if let Some(ds) = spec.filter.drop_shadow {
                            if ds.is_active() {
                                let sh_raw = fx.pool.acquire(device, layer.active_w, layer.active_h);
                                let lsz = (fx.pool.get(layer.tex_idx).width, fx.pool.get(layer.tex_idx).height);
                                let sh_sz = (fx.pool.get(sh_raw).width, fx.pool.get(sh_raw).height);
                                let mut eu = EffectUniform::default();
                                eu.tex_sizes = [sh_sz.0 as f32, sh_sz.1 as f32, lsz.0 as f32, lsz.1 as f32];
                                eu.dst_rect = [0.0, 0.0, layer.active_w as f32, layer.active_h as f32];
                                eu.src_rect = eu.dst_rect;
                                eu.body_rect = [
                                    (layer.body_phys.x - layer.buf_rect.x) as f32,
                                    (layer.body_phys.y - layer.buf_rect.y) as f32,
                                    layer.body_phys.w as f32,
                                    layer.body_phys.h as f32,
                                ];
                                eu.params = [1.0, 0.0, EFFECT_KIND_SHADOW_EXTRACT, 0.0];
                                eu.flags[1] = if spec.clip_path.is_some() { 1.0 } else { 0.0 };
                                eu.flags[3] = if is_srgb { 1.0 } else { 0.0 };
                                eu.tint = color_to_f32(ds.color);
                                let eslot = fx.push_slot(eu);
                                let sh_mask = spec.clip_path.map(|p| {
                                    (
                                        std::string::String::from(p.as_str()),
                                        layer.body_phys.w.max(1) as u32,
                                        layer.body_phys.h.max(1) as u32,
                                    )
                                });
                                fx.steps.push(GpuPassStep::Effect {
                                    dst_idx: sh_raw,
                                    clear_dst: true,
                                    dont_care_scissor: None,
                                    src_idx: layer.tex_idx,
                                    dst_snap_idx: layer.tex_idx,
                                    mask_path: sh_mask,
                                    effect_slot: eslot,
                                    use_hw_blend: false,
                                });

                                let ds_blur = (ds.blur as f32) * sf;
                                let sh_final = if ds_blur >= 0.5 {
                                    let b = fx.plan_kawase_blur(
                                        device,
                                        sh_raw,
                                        layer.active_w,
                                        layer.active_h,
                                        ds_blur,
                                        is_srgb,
                                    );
                                    if b != sh_raw {
                                        fx.pool.release(sh_raw);
                                    }
                                    b
                                } else {
                                    sh_raw
                                };

                                let sh_tex_sz = (fx.pool.get(sh_final).width, fx.pool.get(sh_final).height);
                                let ox = (ds.offset_x as f32) * sf;
                                let oy = (ds.offset_y as f32) * sf;
                                let sh_dst_rect = [
                                    dst_rect[0] + ox,
                                    dst_rect[1] + oy,
                                    dst_rect[2],
                                    dst_rect[3],
                                ];
                                let sh_hw_blend = spec.blend_mode.is_normal();
                                let (sh_snap_opt, snap_ox, snap_oy, snap_tw, snap_th) = if sh_hw_blend {
                                    (None, 0.0, 0.0, 1.0, 1.0)
                                } else {
                                    let (sidx, sx0, sy0, stw, sth) = fx.acquire_subrect_snapshot(
                                        device,
                                        parent_idx,
                                        parent_aw,
                                        parent_ah,
                                        sh_dst_rect,
                                        clip_f,
                                    );
                                    (Some(sidx), sx0, sy0, stw, sth)
                                };

                                let mut cu = EffectUniform::default();
                                cu.tex_sizes = [
                                    parent_tex_sz.0 as f32,
                                    parent_tex_sz.1 as f32,
                                    sh_tex_sz.0 as f32,
                                    sh_tex_sz.1 as f32,
                                ];
                                cu.dst_rect = sh_dst_rect;
                                cu.src_rect = local_buf;
                                cu.clip_rect = clip_f;
                                cu.body_rect = local_body;
                                cu.params = [
                                    (spec.opacity as f32) * (1.0 / 255.0),
                                    if sh_hw_blend {
                                        -1.0
                                    } else {
                                        spec.blend_mode as u8 as f32
                                    },
                                    EFFECT_KIND_COMPOSITE,
                                    0.0,
                                ];
                                cu.set_color_matrix(None);
                                cu.set_transform(spec.transform, sf);
                                cu.tint = [snap_ox, snap_oy, 0.0, 0.0];
                                cu.extra[0] += ox;
                                cu.extra[1] += oy;
                                cu.extra[2] = snap_tw;
                                cu.extra[3] = snap_th;
                                let cslot = fx.push_slot(cu);
                                fx.steps.push(GpuPassStep::Effect {
                                    dst_idx: parent_idx,
                                    clear_dst: false,
                                    dont_care_scissor: None,
                                    src_idx: sh_final,
                                    dst_snap_idx: sh_snap_opt.unwrap_or(sh_final),
                                    mask_path: None,
                                    effect_slot: cslot,
                                    use_hw_blend: sh_hw_blend,
                                });
                                fx.pool.release(sh_final);
                                if let Some(sidx) = sh_snap_opt {
                                    fx.pool.release(sidx);
                                }
                            }
                        }

                        // 2. 图层本体模糊（Dual Kawase Blur）
                        let blur_px = (spec.filter.blur_radius as f32) * sf;
                        let src_final = if blur_px >= 0.5 {
                            let b = fx.plan_kawase_blur(
                                device,
                                layer.tex_idx,
                                layer.active_w,
                                layer.active_h,
                                blur_px,
                                is_srgb,
                            );
                            if b != layer.tex_idx {
                                fx.pool.release(layer.tex_idx);
                            }
                            b
                        } else {
                            layer.tex_idx
                        };

                        // 3. 合成回父层（SrcOver 走零拷贝硬件混合直出；其余 26 种混合模式走局部包围盒快照）
                        let use_hw_blend = spec.blend_mode.is_normal();
                        let (snap_opt, snap_ox, snap_oy, snap_tw, snap_th) = if use_hw_blend {
                            (None, 0.0, 0.0, 1.0, 1.0)
                        } else {
                            let (sidx, sx0, sy0, stw, sth) = fx.acquire_subrect_snapshot(
                                device,
                                parent_idx,
                                parent_aw,
                                parent_ah,
                                dst_rect,
                                clip_f,
                            );
                            (Some(sidx), sx0, sy0, stw, sth)
                        };
                        let src_tex_sz = (fx.pool.get(src_final).width, fx.pool.get(src_final).height);

                        let mut cu = EffectUniform::default();
                        cu.tex_sizes = [
                            parent_tex_sz.0 as f32,
                            parent_tex_sz.1 as f32,
                            src_tex_sz.0 as f32,
                            src_tex_sz.1 as f32,
                        ];
                        cu.dst_rect = dst_rect;
                        cu.src_rect = local_buf;
                        cu.clip_rect = clip_f;
                        cu.body_rect = local_body;
                        cu.radii = [
                            (spec.clip_radii.tl as f32) * sf,
                            (spec.clip_radii.tr as f32) * sf,
                            (spec.clip_radii.br as f32) * sf,
                            (spec.clip_radii.bl as f32) * sf,
                        ];
                        cu.params = [
                            (spec.opacity as f32) * (1.0 / 255.0),
                            if use_hw_blend {
                                -1.0
                            } else {
                                spec.blend_mode as u8 as f32
                            },
                            EFFECT_KIND_COMPOSITE,
                            0.0,
                        ];
                        cu.set_color_matrix(spec.filter.color_matrix);
                        cu.flags[1] = if spec.clip_path.is_some() { 1.0 } else { 0.0 };
                        cu.flags[3] = if is_srgb { 1.0 } else { 0.0 };
                        cu.set_transform(spec.transform, sf);
                        cu.tint = [snap_ox, snap_oy, 0.0, 0.0];
                        cu.extra[2] = snap_tw;
                        cu.extra[3] = snap_th;
                        let cslot = fx.push_slot(cu);

                        let mask_path = spec.clip_path.map(|p| {
                            (
                                std::string::String::from(p.as_str()),
                                layer.body_phys.w.max(1) as u32,
                                layer.body_phys.h.max(1) as u32,
                            )
                        });
                        fx.steps.push(GpuPassStep::Effect {
                            dst_idx: parent_idx,
                            clear_dst: false,
                            dont_care_scissor: None,
                            src_idx: src_final,
                            dst_snap_idx: snap_opt.unwrap_or(src_final),
                            mask_path,
                            effect_slot: cslot,
                            use_hw_blend,
                        });
                        fx.pool.release(src_final);
                        if let Some(sidx) = snap_opt {
                            fx.pool.release(sidx);
                        }
                    }

                    // 单图元非 `SrcOver` 混合：自动借用微型临时层执行精确 27 种 W3C 混合模式
                    DrawPayload::StyledQuad(sq) if !sq.blend_mode.is_normal() => {
                        flush_top(&mut stack, &mut fx, self.primitives.len() as u32);
                        let parent = stack.last().unwrap();
                        let parent_idx = parent.tex_idx;
                        let parent_aw = parent.active_w;
                        let parent_ah = parent.active_h;
                        let parent_ox = parent.origin_x;
                        let parent_oy = parent.origin_y;
                        let parent_tex_sz = (fx.pool.get(parent_idx).width, fx.pool.get(parent_idx).height);

                        let body_phys = snap_bounds_region_scaled(op.bounds, sf);
                        let buf_rect = if let Some(mut t) = sq.transform {
                            if !t.is_identity() {
                                t.e *= sf;
                                t.f *= sf;
                                let cx = body_phys.x as f32 + body_phys.w as f32 * 0.5;
                                let cy = body_phys.y as f32 + body_phys.h as f32 * 0.5;
                                t.centered_at(cx, cy).transform_region(body_phys)
                            } else {
                                body_phys
                            }
                        } else {
                            body_phys
                        };
                        let lw = buf_rect.w.max(1) as u32;
                        let lh = buf_rect.h.max(1) as u32;
                        let tmp_tex = fx.pool.acquire(device, lw, lh);
                        let tmp_sz = (fx.pool.get(tmp_tex).width, fx.pool.get(tmp_tex).height);
                        let vp_slot = self.viewport_slots.len() as u32;
                        self.viewport_slots.push(AlignedViewportSlot {
                            uniform: ViewportUniform {
                                size: [tmp_sz.0 as f32, tmp_sz.1 as f32],
                                is_srgb: if is_srgb { 1.0 } else { 0.0 },
                                lcd_glyph: if self.lcd_subpixel { 1.0 } else { 0.0 },
                            },
                            _pad: [0u8; 256 - core::mem::size_of::<ViewportUniform>()],
                        });

                        let normal_sq = StyledQuad {
                            blend_mode: BlendMode::SrcOver,
                            ..*sq
                        };
                        let tmp_op = DrawOp {
                            payload: DrawPayload::StyledQuad(&normal_sq),
                            ..*op
                        };
                        let pstart = self.primitives.len() as u32;
                        let slug_before = self
                            .ui_slug_engine
                            .as_ref()
                            .map(|s| s.instance_count())
                            .unwrap_or(0);
                        self.encode_single_op(
                            device,
                            queue,
                            &tmp_op,
                            op.clip,
                            viewport,
                            sf,
                            use_ttf,
                            buf_rect.x as f32,
                            buf_rect.y as f32,
                            tmp_sz.0,
                            tmp_sz.1,
                        )?;
                        let pend = self.primitives.len() as u32;
                        let slug_after = self
                            .ui_slug_engine
                            .as_ref()
                            .map(|s| s.instance_count())
                            .unwrap_or(0);
                        fx.steps.push(GpuPassStep::DrawBatch {
                            target_idx: tmp_tex,
                            clear: Some(wgpu::Color::TRANSPARENT),
                            viewport_slot: vp_slot,
                            prim_start: pstart,
                            prim_end: pend,
                        });
                        if slug_after > slug_before {
                            fx.steps.push(GpuPassStep::DrawSlugBatch {
                                target_idx: tmp_tex,
                                clear: None,
                                slug_start: slug_before,
                                slug_end: slug_after,
                            });
                        }
                        if let Some(top) = stack.last_mut() {
                            top.batch_start = pend;
                        }

                        let clip_phys = snap_clip_region_scaled(op.clip, sf);
                        let local_buf = [
                            buf_rect.x as f32 - parent_ox,
                            buf_rect.y as f32 - parent_oy,
                            buf_rect.w as f32,
                            buf_rect.h as f32,
                        ];
                        let clip_f = [
                            clip_phys.x as f32 - parent_ox,
                            clip_phys.y as f32 - parent_oy,
                            clip_phys.right() as f32 - parent_ox,
                            clip_phys.bottom() as f32 - parent_oy,
                        ];
                        let (snap_idx, snap_ox, snap_oy, snap_tw, snap_th) = fx
                            .acquire_subrect_snapshot(
                                device,
                                parent_idx,
                                parent_aw,
                                parent_ah,
                                local_buf,
                                clip_f,
                            );
                        let mut cu = EffectUniform::default();
                        cu.tex_sizes = [
                            parent_tex_sz.0 as f32,
                            parent_tex_sz.1 as f32,
                            tmp_sz.0 as f32,
                            tmp_sz.1 as f32,
                        ];
                        cu.dst_rect = local_buf;
                        cu.src_rect = local_buf;
                        cu.clip_rect = clip_f;
                        cu.body_rect = local_buf;
                        cu.params = [1.0, sq.blend_mode as u8 as f32, EFFECT_KIND_COMPOSITE, 0.0];
                        cu.set_color_matrix(None);
                        cu.tint = [snap_ox, snap_oy, 0.0, 0.0];
                        cu.inv_xform = [1.0, 0.0, 0.0, 1.0];
                        cu.extra = [0.0, 0.0, snap_tw, snap_th];
                        let cslot = fx.push_slot(cu);
                        fx.steps.push(GpuPassStep::Effect {
                            dst_idx: parent_idx,
                            clear_dst: false,
                            dont_care_scissor: None,
                            src_idx: tmp_tex,
                            dst_snap_idx: snap_idx,
                            mask_path: None,
                            effect_slot: cslot,
                            use_hw_blend: false,
                        });
                        fx.pool.release(tmp_tex);
                        fx.pool.release(snap_idx);
                    }

                    // 外部零拷贝 GPU 纹理采样（直接消费外部引擎共享的 `wgpu::TextureView`）
                    DrawPayload::ExternalTexture(ext) => {
                        let raw_clip = viewport.intersect(op.clip).intersect(op.bounds);
                        if raw_clip.is_empty() {
                            continue;
                        }
                        if self.external_textures.contains_key(&ext.id) {
                            flush_top(&mut stack, &mut fx, self.primitives.len() as u32);
                            let parent = stack.last().unwrap();
                            let parent_idx = parent.tex_idx;
                            let parent_aw = parent.active_w;
                            let parent_ah = parent.active_h;
                            let parent_ox = parent.origin_x;
                            let parent_oy = parent.origin_y;
                            let parent_tex_sz =
                                (fx.pool.get(parent_idx).width, fx.pool.get(parent_idx).height);

                            let body_phys = snap_bounds_region_scaled(op.bounds, sf);
                            let clip_phys = snap_clip_region_scaled(raw_clip, sf);
                            let local_body = [
                                body_phys.x as f32 - parent_ox,
                                body_phys.y as f32 - parent_oy,
                                body_phys.w as f32,
                                body_phys.h as f32,
                            ];
                            let clip_f = [
                                clip_phys.x as f32 - parent_ox,
                                clip_phys.y as f32 - parent_oy,
                                clip_phys.right() as f32 - parent_ox,
                                clip_phys.bottom() as f32 - parent_oy,
                            ];

                            let use_hw_blend = ext.blend_mode.is_normal();
                            let (snap_opt, snap_ox, snap_oy, snap_tw, snap_th) = if use_hw_blend {
                                (None, 0.0, 0.0, 1.0, 1.0)
                            } else {
                                let (sidx, sx0, sy0, stw, sth) = fx.acquire_subrect_snapshot(
                                    device,
                                    parent_idx,
                                    parent_aw,
                                    parent_ah,
                                    local_body,
                                    clip_f,
                                );
                                (Some(sidx), sx0, sy0, stw, sth)
                            };

                            let mut eu = EffectUniform::default();
                            eu.tex_sizes = [
                                parent_tex_sz.0 as f32,
                                parent_tex_sz.1 as f32,
                                1.0,
                                1.0,
                            ];
                            eu.dst_rect = local_body;
                            eu.src_rect = ext.uv_rect;
                            eu.clip_rect = clip_f;
                            eu.body_rect = local_body;
                            eu.radii = [
                                (ext.radii.tl as f32) * sf,
                                (ext.radii.tr as f32) * sf,
                                (ext.radii.br as f32) * sf,
                                (ext.radii.bl as f32) * sf,
                            ];
                            eu.params = [
                                (ext.opacity as f32) * (1.0 / 255.0),
                                if use_hw_blend {
                                    -1.0
                                } else {
                                    ext.blend_mode as u8 as f32
                                },
                                EFFECT_KIND_EXTERNAL_TEX,
                                0.0,
                            ];
                            eu.flags = [
                                if ext.premultiplied { 1.0 } else { 0.0 },
                                0.0,
                                0.0,
                                if is_srgb { 1.0 } else { 0.0 },
                            ];
                            eu.inv_xform = [1.0, 0.0, 0.0, 1.0];
                            eu.extra = [snap_ox, snap_oy, snap_tw, snap_th];
                            let eslot = fx.push_slot(eu);

                            fx.steps.push(GpuPassStep::DrawExternal {
                                dst_idx: parent_idx,
                                dst_snap_idx: snap_opt.unwrap_or(root_idx),
                                tex_id: ext.id,
                                effect_slot: eslot,
                                use_hw_blend,
                            });
                            if let Some(sidx) = snap_opt {
                                fx.pool.release(sidx);
                            }
                        } else if ext.fallback_bg.a() > 0 {
                            let fallback_sq = StyledQuad {
                                paint: Paint::Solid(ext.fallback_bg),
                                border_color: Color::TRANSPARENT,
                                border_width: 0,
                                radii: ext.radii,
                                opacity: ext.opacity,
                                blend_mode: BlendMode::SrcOver,
                                transform: None,
                            };
                            let tmp_op = DrawOp {
                                payload: DrawPayload::StyledQuad(&fallback_sq),
                                ..*op
                            };
                            let (ox, oy, tw, th) = {
                                let top = stack.last().unwrap();
                                let t = fx.pool.get(top.tex_idx);
                                (top.origin_x, top.origin_y, t.width, t.height)
                            };
                            self.encode_single_op(
                                device, queue, &tmp_op, raw_clip, viewport, sf, use_ttf, ox, oy, tw, th,
                            )?;
                        }
                    }

                    // 含图层/毛玻璃页内的 `SceneCanvas` 依然原地走原生硬件 `CanvasGpuEngine` 实例化管线（0 CPU 光栅、0 大图集拷贝）
                    DrawPayload::SceneCanvas(spec) => {
                        let raw_clip = viewport.intersect(op.clip).intersect(op.bounds);
                        if raw_clip.is_empty() {
                            continue;
                        }
                        let (parent_idx, ox, oy) = {
                            let top = stack.last().unwrap();
                            (top.tex_idx, top.origin_x, top.origin_y)
                        };
                        let raw_b = snap_bounds(op.bounds, sf);
                        let raw_c = snap_clip(raw_clip, sf);
                        let bounds_phys = [raw_b[0] - ox, raw_b[1] - oy, raw_b[2], raw_b[3]];
                        let clip_phys = [raw_c[0] - ox, raw_c[1] - oy, raw_c[2] - ox, raw_c[3] - oy];
                        let raw_sc = snap_clip_region_scaled(raw_clip, sf);
                        let scissor = Region::new(
                            raw_sc.x.saturating_sub(ox.round() as i16),
                            raw_sc.y.saturating_sub(oy.round() as i16),
                            raw_sc.w,
                            raw_sc.h,
                        );
                        if spec.bg.a() > 0 && spec.opacity > 0 {
                            let bg = spec.bg.scale_alpha(spec.opacity);
                            self.primitives.push(make_quad_primitive(
                                bounds_phys,
                                clip_phys,
                                (op.clip_radius as f32) * sf,
                                0.0,
                                0.0,
                                false,
                                bg,
                                Color::TRANSPARENT,
                                Color::TRANSPARENT,
                                Some(&mut self.extra_prims),
                            ));
                        }
                        flush_top(&mut stack, &mut fx, self.primitives.len() as u32);
                        fx.steps.push(GpuPassStep::DrawSceneCanvas {
                            target_idx: parent_idx,
                            op_idx,
                            bounds_phys,
                            clip_phys,
                            scissor,
                            sf,
                            is_srgb,
                        });
                        self.encode_canvas_overlay_primitives(
                            queue,
                            spec,
                            bounds_phys,
                            clip_phys,
                            (op.clip_radius as f32) * sf,
                            sf,
                        )?;
                    }

                    _ => {
                        let raw_clip = match op.payload {
                            DrawPayload::StyledQuad(sq) if sq.transform.is_some() => {
                                viewport.intersect(op.clip)
                            }
                            _ => viewport.intersect(op.clip).intersect(op.bounds),
                        };
                        if raw_clip.is_empty() {
                            continue;
                        }
                        let (ox, oy, tw, th) = {
                            let top = stack.last().unwrap();
                            let t = fx.pool.get(top.tex_idx);
                            (top.origin_x, top.origin_y, t.width, t.height)
                        };
                        let prim_before = self.primitives.len() as u32;
                        let slug_before = self
                            .ui_slug_engine
                            .as_ref()
                            .map(|s| s.instance_count())
                            .unwrap_or(0);
                        self.encode_single_op(
                            device, queue, op, raw_clip, viewport, sf, use_ttf, ox, oy, tw, th,
                        )?;
                        let slug_after = self
                            .ui_slug_engine
                            .as_ref()
                            .map(|s| s.instance_count())
                            .unwrap_or(0);
                        if slug_after > slug_before {
                            flush_top(&mut stack, &mut fx, prim_before);
                            let top = stack.last_mut().unwrap();
                            let clear = if !top.cleared {
                                top.cleared = true;
                                Some(top.clear_col)
                            } else {
                                None
                            };
                            fx.steps.push(GpuPassStep::DrawSlugBatch {
                                target_idx: top.tex_idx,
                                clear,
                                slug_start: slug_before,
                                slug_end: slug_after,
                            });
                        }
                    }
                }
            }

            // 冲刷根画布最后一批图元并 Blit 至外部 `target_view`
            flush_top(&mut stack, &mut fx, self.primitives.len() as u32);
            let mut blit_u = EffectUniform::default();
            blit_u.tex_sizes = [pw as f32, ph as f32, root_tex_sz.0 as f32, root_tex_sz.1 as f32];
            blit_u.dst_rect = [0.0, 0.0, pw as f32, ph as f32];
            blit_u.src_rect = [0.0, 0.0, pw as f32, ph as f32];
            blit_u.params = [1.0, 0.0, EFFECT_KIND_BLIT, 0.0];
            let blit_slot = fx.push_slot(blit_u);
            fx.steps.push(GpuPassStep::BlitToTarget {
                src_idx: root_idx,
                effect_slot: blit_slot,
            });
            Ok(())
        })();

        if result.is_ok() {
            for (bd_idx, key, uh) in pending_backdrop_pins {
                fx.pool.pin_backdrop(bd_idx, key, uh);
            }
        }
        self.effects = Some(fx);
        result
    }

    /// 针对包含 `DrawPayload::SceneCanvas` 的无图层帧执行零离屏拷贝交错渲染：
    /// 画布前 UI → 背景填充 → `CanvasGpuEngine`（bg_shaders + StaticMesh + 32B+4B Instanced SDF + fg_shaders）
    /// → ASCII 快速字形标签（含 Zoom Font Lock）+ 橡皮筋框选 → 画布后浮层 UI（Tooltip / Minimap）。
    #[allow(clippy::too_many_arguments)]
    fn render_to_view_with_scene_canvas(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ops: &[DrawOp<'_>],
        viewport: Region,
        scale_factor: f32,
        target_view: &wgpu::TextureView,
        phys_width: u32,
        phys_height: u32,
        clear_color: wgpu::Color,
    ) {
        enum InterleavedStep {
            UiBatch(u32, u32),
            UiSlugBatch(u32, u32),
            Canvas {
                op_idx: usize,
                bounds_phys: [f32; 4],
                clip_phys: [f32; 4],
                scissor: Region,
            },
        }

        let sf = scale_factor.clamp(0.5, 4.0);
        let pw = phys_width.max(1);
        let ph = phys_height.max(1);
        let use_ttf = crate::display::ttf_atlas::has_system_font();
        let mut steps: Vec<InterleavedStep> = Vec::with_capacity(8);

        let mut bind_group_dirty = false;
        for _attempt in 0..4 {
            self.primitives.clear();
            self.extra_prims.clear();
            steps.clear();
            if let Some(slug) = &mut self.ui_slug_engine {
                slug.begin_frame();
            }
            let mut batch_start = 0u32;
            let mut err_need: Option<AtlasGrowNeed> = None;

            for (op_idx, op) in ops.iter().enumerate() {
                let raw_clip = match op.payload {
                    DrawPayload::StyledQuad(sq) if sq.transform.is_some() => {
                        viewport.intersect(op.clip)
                    }
                    _ => viewport.intersect(op.clip).intersect(op.bounds),
                };
                if raw_clip.is_empty() {
                    continue;
                }
                if let DrawPayload::SceneCanvas(spec) = op.payload {
                    let bounds_phys = snap_bounds(op.bounds, sf);
                    let clip_phys = snap_clip(raw_clip, sf);
                    let scissor = snap_clip_region_scaled(raw_clip, sf);

                    // 1. 先向 UI 批次推入画布纯色背景（位于 CustomShader / StaticMesh 下方）
                    if spec.bg.a() > 0 && spec.opacity > 0 {
                        let bg = spec.bg.scale_alpha(spec.opacity);
                        self.primitives.push(make_quad_primitive(
                            bounds_phys,
                            clip_phys,
                            (op.clip_radius as f32) * sf,
                            0.0,
                            0.0,
                            false,
                            bg,
                            Color::TRANSPARENT,
                            Color::TRANSPARENT,
                            Some(&mut self.extra_prims),
                        ));
                    }
                    let batch_end = self.primitives.len() as u32;
                    if batch_end > batch_start {
                        steps.push(InterleavedStep::UiBatch(batch_start, batch_end));
                        batch_start = batch_end;
                    }

                    // 2. 插入画布 GPU Instanced + Mesh + CustomShader Pass
                    steps.push(InterleavedStep::Canvas {
                        op_idx,
                        bounds_phys,
                        clip_phys,
                        scissor,
                    });

                    // 3. 画布上方编码 ASCII 快速字形标签（Zoom Font Lock）与橡皮筋框选
                    if let Err(need) = self.encode_canvas_overlay_primitives(
                        queue,
                        spec,
                        bounds_phys,
                        clip_phys,
                        (op.clip_radius as f32) * sf,
                        sf,
                    ) {
                        err_need = Some(need);
                        break;
                    }
                } else {
                    let prim_before = self.primitives.len() as u32;
                    let slug_before = self
                        .ui_slug_engine
                        .as_ref()
                        .map(|s| s.instance_count())
                        .unwrap_or(0);
                    if let Err(need) = self.encode_single_op(
                        device, queue, op, raw_clip, viewport, sf, use_ttf, 0.0, 0.0, pw, ph,
                    ) {
                        err_need = Some(need);
                        break;
                    }
                    let slug_after = self
                        .ui_slug_engine
                        .as_ref()
                        .map(|s| s.instance_count())
                        .unwrap_or(0);
                    if slug_after > slug_before {
                        if prim_before > batch_start {
                            steps.push(InterleavedStep::UiBatch(batch_start, prim_before));
                        }
                        steps.push(InterleavedStep::UiSlugBatch(slug_before, slug_after));
                        batch_start = prim_before;
                    }
                }
            }

            if let Some(need) = err_need {
                let (dirty, can_retry) = self.handle_atlas_grow(device, need);
                if dirty {
                    bind_group_dirty = true;
                }
                if !can_retry {
                    break;
                }
            } else {
                let final_end = self.primitives.len() as u32;
                if final_end > batch_start {
                    steps.push(InterleavedStep::UiBatch(batch_start, final_end));
                }
                break;
            }
        }
        if let Some(slug) = &mut self.ui_slug_engine {
            slug.sync_and_finalize(device, queue);
        }

        if self.ensure_instance_and_extra_capacity(device) {
            bind_group_dirty = true;
        }
        if bind_group_dirty {
            self.rebuild_bind_group(device);
        }

        self.sync_viewport_slot0(queue, pw, ph);
        self.sync_instance_buffer(queue);

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("velox_wgpu_scene_canvas_encoder"),
        });

        let mut cleared = false;
        let is_srgb = self.target_is_srgb;
        self.ensure_canvas_engine(device);
        self.ensure_ui_slug_engine(device);
        let mut canvas_eng = self.canvas_engine.take().unwrap();

        for step in &steps {
            match *step {
                InterleavedStep::UiBatch(start, end) => {
                    let load = if !cleared {
                        cleared = true;
                        wgpu::LoadOp::Clear(clear_color)
                    } else {
                        wgpu::LoadOp::Load
                    };
                    let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("velox_canvas_ui_batch"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: target_view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load,
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        occlusion_query_set: None,
                        timestamp_writes: None,
                        multiview_mask: None,
                    });
                    if end > start {
                        rpass.set_pipeline(&self.pipeline);
                        rpass.set_bind_group(0, &self.bind_group, &[0]);
                        rpass.draw(0..6, start..end);
                    }
                }
                InterleavedStep::UiSlugBatch(start, end) => {
                    let load = if !cleared {
                        cleared = true;
                        wgpu::LoadOp::Clear(clear_color)
                    } else {
                        wgpu::LoadOp::Load
                    };
                    let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("velox_canvas_ui_slug_batch"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: target_view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load,
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        occlusion_query_set: None,
                        timestamp_writes: None,
                        multiview_mask: None,
                    });
                    if let Some(slug) = &self.ui_slug_engine {
                        slug.draw_range(&mut rpass, start, end);
                    }
                }
                InterleavedStep::Canvas {
                    op_idx,
                    bounds_phys,
                    clip_phys,
                    scissor,
                } => {
                    if !cleared {
                        cleared = true;
                        let _clear_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some("velox_canvas_clear"),
                            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                view: target_view,
                                depth_slice: None,
                                resolve_target: None,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Clear(clear_color),
                                    store: wgpu::StoreOp::Store,
                                },
                            })],
                            depth_stencil_attachment: None,
                            occlusion_query_set: None,
                            timestamp_writes: None,
                            multiview_mask: None,
                        });
                    }
                    if let DrawPayload::SceneCanvas(spec) = ops[op_idx].payload {
                        let slug_eng = self.ui_slug_engine.as_mut().unwrap();
                        canvas_eng.render_canvas(
                            device,
                            queue,
                            &mut encoder,
                            target_view,
                            pw,
                            ph,
                            bounds_phys,
                            clip_phys,
                            scissor,
                            sf,
                            is_srgb,
                            spec,
                            slug_eng,
                        );
                    }
                }
            }
        }

        canvas_eng.tick_frame_reclaim();
        self.canvas_engine = Some(canvas_eng);
        queue.submit([encoder.finish()]);
        if let Some(fx) = &mut self.effects {
            fx.tick_idle_frame();
        }
    }

    /// 编码画布近景 ASCII 快速标签（手势缩放时自动锁定 16px/32px 离散基准字号 + `O(1)` 查表防图集抖动）与橡皮筋框选矩形。
    fn encode_canvas_overlay_primitives(
        &mut self,
        queue: &wgpu::Queue,
        spec: &crate::canvas_scene::SceneCanvasSpec<'_>,
        bounds_phys: [f32; 4],
        clip_phys: [f32; 4],
        clip_radius_px: f32,
        sf: f32,
    ) -> Result<(), AtlasGrowNeed> {
        let vp_zoom = spec.viewport.zoom * sf;
        let vp_ox = bounds_phys[0] + spec.viewport.offset_x * sf;
        let vp_oy = bounds_phys[1] + spec.viewport.offset_y * sf;

        // 1. 存在系统 TrueType 字体时，所有画布世界标签已由 `CanvasGpuEngine` 内的 Slug GPU 二次贝塞尔曲线管线
        //    在同一 RenderPass 中无限清晰直出（零图集、零缩放重光栅化）；仅在无 TTF 的极简环境中走内置位图兜底。
        if !crate::display::ttf_atlas::has_system_font() {
            for lbl in spec.labels {
            if lbl.text.is_empty() {
                continue;
            }
            let target_px = (lbl.font_px * sf).clamp(6.0, 48.0);
            let lbl_col = lbl.color.scale_alpha(spec.opacity);
            let col_u32 = pack_rgba8(lbl_col);
            let center_x = lbl.wx * vp_zoom + vp_ox;
            let center_y = lbl.wy * vp_zoom + vp_oy;

            // Zoom Font Lock：缩放态锁定 16px / 32px 离散基准字号并顶点缩放纹理，手势停稳 120ms 后恢复 0.25px 精确光栅化
            let use_fast_lock = spec.zooming || lbl.text.is_ascii();
            if use_fast_lock && lbl.text.is_ascii() {
                let (large_32, base_px, q4_exact) = if spec.zooming {
                    let large = target_px > 20.0;
                    (large, if large { 32.0 } else { 16.0 }, 0u16)
                } else {
                    let q4 = (target_px * 4.0).round().clamp(24.0, 192.0) as u16;
                    (false, target_px, q4)
                };
                let ratio = if spec.zooming {
                    target_px / base_px
                } else {
                    1.0
                };
                let mut total_adv = 0.0f32;
                let mut cached_entries: [Option<super::atlas::GlyphAtlasEntry>; 16] = [None; 16];
                let bytes = lbl.text.as_bytes();
                let count = bytes.len().min(16);
                for i in 0..count {
                    let b = bytes[i];
                    let entry = if spec.zooming {
                        self.glyph_atlas.get_ascii_fast(queue, b, large_32)
                    } else {
                        self.glyph_atlas.get_or_insert(queue, b as char, q4_exact, true)
                    };
                    let Some(e) = entry else {
                        return Err(AtlasGrowNeed {
                            glyph_full: true,
                            sprite_need: None,
                            ramp_full: false,
                        });
                    };
                    total_adv += (e.advance.max(4) as f32) * ratio;
                    cached_entries[i] = Some(e);
                }
                let mut pen_x = center_x - total_adv * 0.5;
                let baseline_y = center_y + target_px * 0.34;
                for i in 0..count {
                    if let Some(e) = cached_entries[i] {
                        if e.width > 0 && e.height > 0 {
                            let gw = (e.width as f32) * ratio;
                            let gh = (e.height as f32) * ratio;
                            let gx = pen_x + (e.xmin as f32) * ratio;
                            let gy = baseline_y - gh - (e.ymin as f32) * ratio;
                            if gx + gw >= clip_phys[0]
                                && gx <= clip_phys[2]
                                && gy + gh >= clip_phys[1]
                                && gy <= clip_phys[3]
                            {
                                self.primitives.push(make_glyph_primitive(
                                    [gx, gy, gw, gh],
                                    clip_phys,
                                    e.uv,
                                    col_u32,
                                    pack_clip_radius_q4(clip_radius_px),
                                    false,
                                ));
                            }
                        }
                        pen_x += (e.advance.max(4) as f32) * ratio;
                    }
                }
            }
            }
        }

        // 2. 橡皮筋框选矩形
        if let Some([mx0, my0, mx1, my1]) = spec.marquee {
            let x0 = bounds_phys[0] + mx0.min(mx1) * sf;
            let y0 = bounds_phys[1] + my0.min(my1) * sf;
            let w = (mx1 - mx0).abs() * sf;
            let h = (my1 - my0).abs() * sf;
            if w > 1.0 && h > 1.0 {
                self.primitives.push(make_quad_primitive(
                    [x0, y0, w, h],
                    clip_phys,
                    clip_radius_px,
                    2.0 * sf,
                    1.5 * sf,
                    false,
                    spec.marquee_color.scale_alpha(52),
                    Color::TRANSPARENT,
                    spec.marquee_color.scale_alpha(220),
                    Some(&mut self.extra_prims),
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod present_blit_tests {
    use super::*;

    #[test]
    fn test_present_blit_preserves_sharp_borders_without_dx12_copy_corruption() {
        let backends = if cfg!(target_os = "windows") {
            wgpu::Backends::DX12
        } else {
            wgpu::Backends::PRIMARY
        };
        let instance = super::super::create_wgpu_instance(backends);
        let adapters = super::super::block_on(instance.enumerate_adapters(backends));
        let mut tested = 0usize;
        for adapter in adapters {
            let info = adapter.get_info();
            if info.device_type == wgpu::DeviceType::Cpu {
                continue;
            }
            let req_limits = wgpu::Limits {
                max_inter_stage_shader_variables: 15,
                ..wgpu::Limits::default()
            };
            let Some((device, queue, _)) = super::super::pso_cache::request_device_with_pso_cache(
                &adapter,
                "velox_present_blit_test_dev",
                req_limits,
            ) else {
                continue;
            };
            let fmt = wgpu::TextureFormat::Bgra8UnormSrgb;
            let sf = 1.5f32;
            let vp = Region::new(0, 0, 1280, 820);
            let pw = ((vp.w as f32) * sf).round() as u32;
            let ph = ((vp.h as f32) * sf).round() as u32;
            let white = Color::rgb(255, 255, 255);
            let blue = Color::rgb(37, 99, 235);
            let alert_bg = Color::rgb(239, 246, 255);
            let alert_bd = Color::rgb(96, 165, 250);
            let ops = [
                DrawOp {
                    id: None,
                    bounds: vp,
                    clip: vp,
                    clip_radius: 0,
                    subpx_q4: 0,
                    payload: DrawPayload::Quad {
                        bg: white,
                        bg_grad: white,
                        border_color: Color::TRANSPARENT,
                        rounded: 0,
                        border_width: 0,
                    },
                },
                DrawOp {
                    id: Some(2),
                    bounds: Region::new(277, 229, 75, 32),
                    clip: vp,
                    clip_radius: 0,
                    subpx_q4: 0,
                    payload: DrawPayload::Quad {
                        bg: blue,
                        bg_grad: blue,
                        border_color: Color::TRANSPARENT,
                        rounded: 6,
                        border_width: 0,
                    },
                },
                DrawOp {
                    id: Some(4),
                    bounds: Region::new(263, 300, 500, 60),
                    clip: vp,
                    clip_radius: 0,
                    subpx_q4: 0,
                    payload: DrawPayload::Quad {
                        bg: alert_bg,
                        bg_grad: alert_bg,
                        border_color: alert_bd,
                        rounded: 10,
                        border_width: 1,
                    },
                },
            ];

            let mut ren = WgpuRenderer::new_window_with_cache(&device, fmt, None);
            let p_tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("velox_test_persistent"),
                size: wgpu::Extent3d {
                    width: pw,
                    height: ph,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: fmt,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let p_view = p_tex.create_view(&wgpu::TextureViewDescriptor::default());
            let p_bg = ren.create_present_blit_bind_group(&device, &p_view);

            let dst_tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("velox_test_swap_dst"),
                size: wgpu::Extent3d {
                    width: pw,
                    height: ph,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: fmt,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let dst_view = dst_tex.create_view(&wgpu::TextureViewDescriptor::default());

            // 1. 首帧整屏写入持久纹理并 Blit 到目标
            let _ = ren.render_to_view_dirty_with_blit(
                &device,
                &queue,
                &ops,
                vp,
                sf,
                &p_view,
                pw,
                ph,
                &[],
                wgpu::Color::WHITE,
                Some((&p_bg, &dst_view)),
            );
            // 2. 局部脏区 Scissor 重绘并同 Encoder Blit 到目标
            let used_partial = ren.render_to_view_dirty_with_blit(
                &device,
                &queue,
                &ops,
                vp,
                sf,
                &p_view,
                pw,
                ph,
                &[Region::new(260, 225, 510, 140)],
                wgpu::Color::WHITE,
                Some((&p_bg, &dst_view)),
            );
            assert!(used_partial, "localized damage must hit partial Scissor + Blit fast path");

            let padded = (pw * 4).div_ceil(256) * 256;
            let rb = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("velox_test_rb"),
                size: (padded * ph) as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut enc = device.create_command_encoder(&Default::default());
            enc.copy_texture_to_buffer(
                dst_tex.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &rb,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded),
                        rows_per_image: Some(ph),
                    },
                },
                wgpu::Extent3d {
                    width: pw,
                    height: ph,
                    depth_or_array_layers: 1,
                },
            );
            queue.submit([enc.finish()]);
            let slice = rb.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            rx.recv().unwrap().unwrap();
            let data = slice.get_mapped_range().unwrap();

            // 验证 Alert 顶边（ay0=450）：y=449 为纯白，y=450..451 为连续 2px 蓝边框，y=452 为浅蓝填充（零 1px 断缝！）
            let ay0 = (300.0 * sf).round() as u32;
            let acx = (263.0 * sf).round() as u32 + 250;
            let px_rgb = |x: u32, y: u32| -> [u8; 3] {
                let p = (y * padded + x * 4) as usize;
                [data[p + 2], data[p + 1], data[p]]
            };
            assert_eq!(px_rgb(acx, ay0 - 1), [255, 255, 255], "adapter={} alert above-top must be white", info.name);
            assert_eq!(px_rgb(acx, ay0), [96, 165, 250], "adapter={} alert top border row 0 must be solid", info.name);
            assert_eq!(px_rgb(acx, ay0 + 1), [96, 165, 250], "adapter={} alert top border row 1 must be solid", info.name);
            assert_eq!(px_rgb(acx, ay0 + 2), [239, 246, 255], "adapter={} alert interior fill must start cleanly", info.name);

            // 验证 Primary 按钮顶边（by0=344）与左边（bx0=416）无 1px/2px 分离断缝
            let bx0 = (277.0 * sf).round() as u32;
            let by0 = (229.0 * sf).round() as u32;
            let bcx = bx0 + ((75.0 * sf).round() as u32) / 2;
            let bcy = by0 + ((32.0 * sf).round() as u32) / 2;
            assert_eq!(px_rgb(bcx, by0 - 1), [255, 255, 255], "adapter={} button above-top must be white", info.name);
            assert_eq!(px_rgb(bcx, by0), [37, 99, 235], "adapter={} button top edge must be solid blue", info.name);
            assert_eq!(px_rgb(bcx, by0 + 1), [37, 99, 235], "adapter={} button row 1 must be solid blue", info.name);
            assert_eq!(px_rgb(bx0 - 1, bcy), [255, 255, 255], "adapter={} button outside-left must be white", info.name);
            assert_eq!(px_rgb(bx0, bcy), [37, 99, 235], "adapter={} button left edge must be solid blue", info.name);
            assert_eq!(px_rgb(bx0 + 1, bcy), [37, 99, 235], "adapter={} button col 1 must be solid blue", info.name);

            drop(data);
            rb.unmap();
            tested += 1;
            if tested >= 2 {
                break;
            }
        }
    }

    #[test]
    fn test_wgpu_clear_to_primitive_rgba_roundtrip() {
        let srgb_to_lin = |c: u8| -> f64 {
            let s = (c as f64) / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        for &(r, g, b) in &[(0u8, 0u8, 0u8), (248, 250, 252), (15, 23, 42), (79, 70, 229), (255, 255, 255)] {
            let lin = wgpu::Color {
                r: srgb_to_lin(r),
                g: srgb_to_lin(g),
                b: srgb_to_lin(b),
                a: 1.0,
            };
            let back = WgpuRenderer::wgpu_clear_to_primitive_rgba(lin, true);
            assert_eq!((back[0] * 255.0).round() as u8, r);
            assert_eq!((back[1] * 255.0).round() as u8, g);
            assert_eq!((back[2] * 255.0).round() as u8, b);
            assert_eq!(back[3], 1.0);
        }
        let non_srgb = WgpuRenderer::wgpu_clear_to_primitive_rgba(
            wgpu::Color { r: 0.25, g: 0.5, b: 0.75, a: 1.0 },
            false,
        );
        assert!((non_srgb[0] - 0.25).abs() < 1e-6);
        assert!((non_srgb[1] - 0.5).abs() < 1e-6);
        assert!((non_srgb[2] - 0.75).abs() < 1e-6);
    }

    #[test]
    fn test_dirty_partial_repaint_with_occluded_root_bg() {
        let instance = crate::renderers::wgpu::create_wgpu_instance(wgpu::Backends::PRIMARY);
        let Some(adapter) = crate::renderers::wgpu::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::None,
            compatible_surface: None,
            force_fallback_adapter: false,
            ..Default::default()
        }))
        .ok() else {
            return;
        };
        let (device, queue) = crate::renderers::wgpu::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("test_occluded_partial"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            trace: wgpu::Trace::default(),
            experimental_features: wgpu::ExperimentalFeatures::default(),
        }))
        .unwrap();

        let (w, h) = (320u32, 200u32);
        let vp = Region::new(0, 0, w as i16, h as i16);
        let fmt = wgpu::TextureFormat::Bgra8UnormSrgb;
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test_persistent_rt"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: fmt,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let mut renderer = WgpuRenderer::new(&device, fmt);

        let bg_col = Color::rgb(248, 250, 252);
        let sidebar_col = Color::rgb(15, 23, 42);
        let item_col_a = Color::rgb(30, 41, 59);
        let item_col_b = Color::rgb(79, 70, 229);
        let clear = wgpu::Color { r: 0.94, g: 0.96, b: 0.97, a: 1.0 };

        // 模拟前向遮挡裁剪将 ops[0].clip 从全屏 (0,0,320,200) 缩小为 (80,0,240,200)
        let make_ops = |item_col: Color| -> [DrawOp<'static>; 3] {
            [
                DrawOp {
                    id: None,
                    bounds: vp,
                    clip: Region::new(80, 0, 240, 200),
                    clip_radius: 0,
                    subpx_q4: 0,
                    payload: DrawPayload::Quad {
                        bg: bg_col,
                        bg_grad: bg_col,
                        border_color: Color::TRANSPARENT,
                        rounded: 0,
                        border_width: 0,
                    },
                },
                DrawOp {
                    id: None,
                    bounds: Region::new(0, 0, 80, 200),
                    clip: vp,
                    clip_radius: 0,
                    subpx_q4: 0,
                    payload: DrawPayload::Quad {
                        bg: sidebar_col,
                        bg_grad: sidebar_col,
                        border_color: Color::TRANSPARENT,
                        rounded: 0,
                        border_width: 0,
                    },
                },
                DrawOp {
                    id: None,
                    bounds: Region::new(10, 40, 60, 24),
                    clip: Region::new(0, 0, 80, 200),
                    clip_radius: 4,
                    subpx_q4: 0,
                    payload: DrawPayload::Quad {
                        bg: item_col,
                        bg_grad: item_col,
                        border_color: Color::TRANSPARENT,
                        rounded: 4,
                        border_width: 0,
                    },
                },
            ]
        };

        // 首帧整屏写入持久纹理
        let ops_a = make_ops(item_col_a);
        renderer.render_to_view(&device, &queue, &ops_a, vp, 1.0, &view, w, h, clear);

        // 第二帧仅变更侧边栏条目，必须命中局部重绘（返回 true）而非误杀退化为整屏重绘
        let ops_b = make_ops(item_col_b);
        let dirty = [Region::new(10, 40, 60, 24)];
        let used_partial = renderer.render_to_view_dirty_with_copy(
            &device, &queue, &ops_b, vp, 1.0, &view, w, h, &dirty, clear, None,
        );
        assert!(used_partial, "occluded root bg must still hit GPU partial repaint");

        // 回读验证：脏区内已更新为 item_col_b，脏区外侧边栏与主背景完好无损
        let padded = (w * 4).div_ceil(256) * 256;
        let rb = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("test_occluded_partial_rb"),
            size: (padded * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &rb,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        queue.submit([enc.finish()]);
        let slice = rb.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| { let _ = tx.send(r); });
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv().unwrap().unwrap();
        let data = slice.get_mapped_range().unwrap();
        let px_rgb = |x: u32, y: u32| -> [u8; 3] {
            let p = (y * padded + x * 4) as usize;
            [data[p + 2], data[p + 1], data[p]]
        };
        assert_eq!(px_rgb(40, 52), [79, 70, 229], "dirty item must update to new color");
        assert_eq!(px_rgb(40, 120), [15, 23, 42], "outside dirty sidebar must remain intact");
        assert_eq!(px_rgb(200, 100), [248, 250, 252], "outside dirty main bg must remain intact");
        drop(data);
        rb.unmap();
    }

    #[test]
    fn test_wgpu_scroll_blit_matches_full_render_bit_exact() {
        use crate::element::{div, text, Element, IntoElement, View};
        use crate::engine::VeloxEngine;
        use crate::pod::{InputEvent, Scope};
        use crate::style::Styled;

        let instance = crate::renderers::wgpu::create_wgpu_instance(wgpu::Backends::PRIMARY);
        let Some(adapter) = crate::renderers::wgpu::block_on(instance.request_adapter(
            &wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::None,
                compatible_surface: None,
                force_fallback_adapter: false,
                ..Default::default()
            },
        ))
        .ok() else {
            return;
        };
        let (device, queue) =
            crate::renderers::wgpu::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("test_gpu_scroll_blit"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::MemoryUsage,
                trace: wgpu::Trace::default(),
                experimental_features: wgpu::ExperimentalFeatures::default(),
            }))
            .unwrap();

        struct ScrollListView;
        impl View for ScrollListView {
            fn render<'a>(&mut self, cx: &'a mut Scope<Self>) -> Element<'a> {
                let mut list = div()
                    .id(901)
                    .w_full()
                    .h_full()
                    .flex_col()
                    .scrollable_auto()
                    .bg(Color::rgb(248, 250, 252));
                for i in 0..80u32 {
                    let row_bg = if i % 2 == 0 {
                        Color::rgb(255, 255, 255)
                    } else {
                        Color::rgb(241, 245, 249)
                    };
                    let accent = Color::rgb(
                        ((i * 37) % 200 + 30) as u8,
                        ((i * 73) % 180 + 40) as u8,
                        ((i * 19) % 210 + 30) as u8,
                    );
                    let label = cx.arena().alloc_fmt(format_args!("Row #{:03} item", i));
                    list = list.child(
                        cx,
                        div()
                            .w_full()
                            .h(32)
                            .flex_row()
                            .items_center()
                            .gap(8)
                            .px(12)
                            .bg(row_bg)
                            .border(1, Color::rgb(226, 232, 240))
                            .child(cx, div().w(14).h(14).rounded(4).bg(accent))
                            .child(cx, text(label).size(13).color(Color::rgb(15, 23, 42))),
                    );
                }
                div()
                    .w_full()
                    .h_full()
                    .flex_col()
                    .bg(Color::rgb(248, 250, 252))
                    .child(
                        cx,
                        div()
                            .w_full()
                            .h(36)
                            .bg(Color::rgb(15, 23, 42))
                            .px(12)
                            .items_center()
                            .child(cx, text("Header").size(14).color(Color::WHITE)),
                    )
                    .child(cx, div().w_full().flex_grow(1).child(cx, list))
                    .into_element(cx)
            }
        }

        let (w, h) = (320u32, 240u32);
        let vp = Region::new(0, 0, w as i16, h as i16);
        let fmt = wgpu::TextureFormat::Bgra8UnormSrgb;
        let mk_tex = |label: &str| {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: fmt,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            (tex, view)
        };
        let (tex_blit, view_blit) = mk_tex("test_scroll_blit_persistent");
        let (tex_full, view_full) = mk_tex("test_scroll_blit_ref");
        let mut r_blit = WgpuRenderer::new(&device, fmt);
        let mut r_full = WgpuRenderer::new(&device, fmt);

        let mut engine = VeloxEngine::new(w as i16, h as i16);
        engine.set_scroll_blit_enabled(true);
        let _root = engine.mount_root(ScrollListView);

        let clear = wgpu::Color {
            r: 0.94,
            g: 0.96,
            b: 0.97,
            a: 1.0,
        };

        // 首帧整屏渲染
        let _ = engine.step_frame_dt(16);
        r_blit.render_to_view(
            &device,
            &queue,
            engine.cached_draw_ops(),
            vp,
            1.0,
            &view_blit,
            w,
            h,
            clear,
        );

        let padded = (w * 4).div_ceil(256) * 256;
        let readback = |tex: &wgpu::Texture| -> std::vec::Vec<u8> {
            let rb = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("scroll_blit_rb"),
                size: (padded * h) as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut enc = device.create_command_encoder(&Default::default());
            enc.copy_texture_to_buffer(
                tex.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &rb,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded),
                        rows_per_image: Some(h),
                    },
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
            queue.submit([enc.finish()]);
            let slice = rb.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            rx.recv().unwrap().unwrap();
            let bytes = slice.get_mapped_range().unwrap().to_vec();
            rb.unmap();
            bytes
        };

        let mut gpu_blit_hits = 0usize;
        for delta in [40i16, 40, 40, -40, -40] {
            let _ = engine.dispatch_event(InputEvent::Scroll {
                x: 160,
                y: 120,
                delta_y: delta,
            });
            let dirty = engine.step_frame_dt(7).to_vec();
            let plan = engine.last_scroll_blit().cloned();
            let ops = engine.cached_draw_ops();
            let hit = r_blit.render_to_view_dirty_with_scroll_blit(
                &device,
                &queue,
                ops,
                vp,
                1.0,
                &view_blit,
                w,
                h,
                &dirty,
                plan.as_ref().map(|p| (&tex_blit, p)),
                clear,
                None,
                None,
            );
            if hit && plan.is_some() {
                gpu_blit_hits += 1;
            }
            if !hit {
                r_blit.render_to_view(&device, &queue, ops, vp, 1.0, &view_blit, w, h, clear);
            }
            r_full.render_to_view(&device, &queue, ops, vp, 1.0, &view_full, w, h, clear);

            let img_blit = readback(&tex_blit);
            let img_full = readback(&tex_full);
            for y in 0..h {
                let row_s = (y * padded) as usize;
                let row_e = row_s + (w * 4) as usize;
                assert_eq!(
                    &img_blit[row_s..row_e],
                    &img_full[row_s..row_e],
                    "GPU scroll-blit row {y} (delta={delta}) must be bit-for-bit identical to full render"
                );
            }
        }
        assert!(
            gpu_blit_hits >= 4,
            "expected GPU scroll-blit fast path to hit on >=4/5 frames, got {gpu_blit_hits}"
        );

        // 验证 idle trim 释放滚动暂存纹理且可安全再次渲染
        r_blit.trim_idle_memory();
        assert!(r_blit.scroll_scratch_tex.is_none());
    }

    #[test]
    fn test_rounded_scroll_list_falls_back_cleanly_zero_pixel_diff_dx12_and_sw() {
        use crate::display::{PixelFormat, Rgba8888};
        use crate::element::{div, text, Element, IntoElement, View};
        use crate::engine::VeloxEngine;
        use crate::pod::{InputEvent, Scope};
        use crate::renderers::software::SoftwareRenderer;
        use crate::style::Styled;

        struct RoundedScrollListView;
        impl View for RoundedScrollListView {
            fn render<'a>(&mut self, cx: &'a mut Scope<Self>) -> Element<'a> {
                let mut list = div()
                    .id(950)
                    .w(280)
                    .h(200)
                    .rounded(24)
                    .overflow_hidden()
                    .flex_col()
                    .scrollable_auto()
                    .bg(Color::rgb(248, 250, 252))
                    .border(1, Color::rgb(148, 163, 184));
                for i in 0..40u32 {
                    let row_bg = if i % 2 == 0 {
                        Color::rgb(255, 255, 255)
                    } else {
                        Color::rgb(226, 232, 240)
                    };
                    let label = cx.arena().alloc_fmt(format_args!("Rounded Row #{:02}", i));
                    list = list.child(
                        cx,
                        div()
                            .w_full()
                            .h(32)
                            .flex_row()
                            .items_center()
                            .px(12)
                            .bg(row_bg)
                            .child(cx, text(label).size(13).color(Color::rgb(15, 23, 42))),
                    );
                }
                div()
                    .w_full()
                    .h_full()
                    .p(20)
                    .bg(Color::rgb(15, 23, 42))
                    .child(cx, list)
                    .into_element(cx)
            }
        }

        let (w, h) = (320u32, 240u32);
        let vp = Region::new(0, 0, w as i16, h as i16);
        let mut engine = VeloxEngine::new(w as i16, h as i16);
        engine.set_scroll_blit_enabled(true);
        let _root = engine.mount_root(RoundedScrollListView);

        // 1. 软件渲染 0 像素差异验证
        let mut sw = SoftwareRenderer::new();
        let mut fb_inc = std::vec![Rgba8888::BLACK; (w * h) as usize];
        let mut fb_full = std::vec![Rgba8888::BLACK; (w * h) as usize];
        let d0 = engine.step_frame_dt(16).to_vec();
        sw.render(engine.cached_draw_ops(), &d0, &mut fb_inc, w as usize);

        // 2. 若本机有 DX12/GPU 适配器，同步验证 GPU 渲染 0 像素差异
        let gpu_ctx = {
            let instance = crate::renderers::wgpu::create_wgpu_instance(wgpu::Backends::PRIMARY);
            crate::renderers::wgpu::block_on(instance.request_adapter(
                &wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::None,
                    compatible_surface: None,
                    force_fallback_adapter: false,
                    ..Default::default()
                },
            ))
            .ok()
            .map(|adapter| {
                let (device, queue) = crate::renderers::wgpu::block_on(adapter.request_device(
                    &wgpu::DeviceDescriptor {
                        label: Some("test_rounded_scroll_gpu"),
                        required_features: wgpu::Features::empty(),
                        required_limits: wgpu::Limits::default(),
                        memory_hints: wgpu::MemoryHints::MemoryUsage,
                        trace: wgpu::Trace::default(),
                        experimental_features: wgpu::ExperimentalFeatures::default(),
                    },
                ))
                .unwrap();
                let fmt = wgpu::TextureFormat::Bgra8UnormSrgb;
                let mk = |label: &str| {
                    let t = device.create_texture(&wgpu::TextureDescriptor {
                        label: Some(label),
                        size: wgpu::Extent3d {
                            width: w,
                            height: h,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: fmt,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                            | wgpu::TextureUsages::COPY_SRC
                            | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                    });
                    let v = t.create_view(&wgpu::TextureViewDescriptor::default());
                    (t, v)
                };
                let (t_inc, v_inc) = mk("rounded_scroll_inc");
                let (t_ref, v_ref) = mk("rounded_scroll_ref");
                let mut r_inc = WgpuRenderer::new(&device, fmt);
                let r_ref = WgpuRenderer::new(&device, fmt);
                let clear = wgpu::Color {
                    r: 0.05,
                    g: 0.09,
                    b: 0.16,
                    a: 1.0,
                };
                r_inc.render_to_view(
                    &device,
                    &queue,
                    engine.cached_draw_ops(),
                    vp,
                    1.0,
                    &v_inc,
                    w,
                    h,
                    clear,
                );
                (device, queue, t_inc, v_inc, t_ref, v_ref, r_inc, r_ref, clear)
            })
        };

        let mut gpu_ctx = gpu_ctx;
        let padded = (w * 4).div_ceil(256) * 256;

        for step in 0..5 {
            let _ = engine.dispatch_event(InputEvent::Scroll {
                x: 160,
                y: 120,
                delta_y: 40,
            });
            let dirty = engine.step_frame_dt(7).to_vec();
            let plan = engine.last_scroll_blit().cloned();
            assert!(
                plan.is_none(),
                "rounded(24) scroll container must fall back instead of emitting ScrollBlitPlan (step={step})"
            );

            let ops = engine.cached_draw_ops();
            sw.render_with_scroll_blit(ops, &dirty, plan.as_ref(), &mut fb_inc, w as usize);
            fb_full.fill(Rgba8888::BLACK);
            sw.render(ops, &[vp], &mut fb_full, w as usize);
            assert_eq!(
                fb_inc, fb_full,
                "software rounded(24) scroll step {step} must have 0 pixel diff vs full render"
            );

            if let Some((device, queue, t_inc, v_inc, t_ref, v_ref, r_inc, r_ref, clear)) =
                gpu_ctx.as_mut()
            {
                let hit = r_inc.render_to_view_dirty_with_scroll_blit(
                    device,
                    queue,
                    ops,
                    vp,
                    1.0,
                    v_inc,
                    w,
                    h,
                    &dirty,
                    plan.as_ref().map(|p| (&*t_inc, p)),
                    *clear,
                    None,
                    None,
                );
                if !hit {
                    r_inc.render_to_view(device, queue, ops, vp, 1.0, v_inc, w, h, *clear);
                }
                r_ref.render_to_view(device, queue, ops, vp, 1.0, v_ref, w, h, *clear);

                let rb_tex = |tex: &wgpu::Texture| -> std::vec::Vec<u8> {
                    let rb = device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("rounded_scroll_rb"),
                        size: (padded * h) as u64,
                        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                        mapped_at_creation: false,
                    });
                    let mut enc = device.create_command_encoder(&Default::default());
                    enc.copy_texture_to_buffer(
                        tex.as_image_copy(),
                        wgpu::TexelCopyBufferInfo {
                            buffer: &rb,
                            layout: wgpu::TexelCopyBufferLayout {
                                offset: 0,
                                bytes_per_row: Some(padded),
                                rows_per_image: Some(h),
                            },
                        },
                        wgpu::Extent3d {
                            width: w,
                            height: h,
                            depth_or_array_layers: 1,
                        },
                    );
                    queue.submit([enc.finish()]);
                    let slice = rb.slice(..);
                    let (tx, rx) = std::sync::mpsc::channel();
                    slice.map_async(wgpu::MapMode::Read, move |r| {
                        let _ = tx.send(r);
                    });
                    let _ = device.poll(wgpu::PollType::wait_indefinitely());
                    rx.recv().unwrap().unwrap();
                    let bytes = slice.get_mapped_range().unwrap().to_vec();
                    rb.unmap();
                    bytes
                };

                let img_inc = rb_tex(t_inc);
                let img_ref = rb_tex(t_ref);
                for y in 0..h {
                    let s = (y * padded) as usize;
                    let e = s + (w * 4) as usize;
                    assert_eq!(
                        &img_inc[s..e],
                        &img_ref[s..e],
                        "DX12 GPU rounded(24) scroll step {step} row {y} must have 0 pixel diff vs full render"
                    );
                }
            }
        }
    }
}
