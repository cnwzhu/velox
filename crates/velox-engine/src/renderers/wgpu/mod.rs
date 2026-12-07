//! 自研轻量级 `wgpu` 2D SDF GPU 硬件加速渲染后端 `velox_engine::renderers::wgpu`。
//!
//! 模块划分：
//! - `shader.wgsl`：单 Pass / 单 Draw Call 2D SDF 合批着色器（Quad / 圆角裁切 / Evan Wallace 解析高斯阴影 / 字形 / 精灵 / 原生圆弧）；
//! - `atlas`：Guillotine 二维装箱动态 `R8Unorm` 字形图集与跨帧内容哈希驻留 `Rgba8Unorm` 精灵图集；
//! - `pipeline`：[`WgpuRenderer`] 核心管线、BindGroup、InstanceBuffer、文本排版缓存与 `DrawOp` 合批编码；
//! - `window`：[`WgpuWindowRenderer`] 跨平台 Swapchain 直出窗口渲染器（桌面 `winit` 与移动端共用）；
//! - `offscreen`：[`WgpuOffscreenRenderer`] 硬件离屏回读渲染器（无 GPU 自动回退 `software` 光栅）。

pub use ::wgpu;

mod atlas;
mod canvas_pipeline;
#[cfg(feature = "custom-shader")]
pub mod custom_shader;
mod effects_pass;
pub mod interop;
mod layer_pool;
mod offscreen;
mod pipeline;
mod pso_cache;
mod ramp;
mod shared_exporter;
mod slug_glyph;
mod window;

#[cfg(feature = "custom-shader")]
pub use custom_shader::{
    register_custom_shader, unregister_custom_shader, CustomShaderPrimitive, CustomShaderViewport,
};
pub use interop::{ExportedHandle, ExternalSyncHandle};
pub use offscreen::WgpuOffscreenRenderer;
pub use pipeline::{WgpuMemoryStats, WgpuRenderer};
pub use shared_exporter::{SharedFrameLease, SharedSlot, WgpuSharedExportRenderer};
pub use window::{PreparedWgpuContext, SurfacePresentOutcome, WgpuWindowRenderer};

use core::future::Future;
use core::pin::pin;
use core::task::{Context, Poll, Waker};
use std::sync::{Arc, Condvar, Mutex};
use std::task::Wake;
use std::vec::Vec;

use crate::motion::{DrawOp, DrawPayload};
use crate::renderers::software::{SpatialOcclusionGrid, compute_unoccluded_clip, with_spatial_occlusion};
use crate::solver::Region;
use crate::style::Color;

/// 单个 2D GPU 渲染图元热实例（严格对齐 1 个 GPU 64B Cache Line 与 WGSL `std430`，`4 × 16B = 64 Bytes`）。
///
/// 98%+ 的常规图元（纯色/双色渐变 `Quad`、圆角边框、`SoftShadow`、`Glyph`、`Sprite`、`Arc`）完全自包含在 64B 热结构中，
/// 零冷缓冲访问、PCIe 上传与 VRAM 显存占用直降 67%；仅多色标渐变、四角独立圆角、2D 仿射变换与带边框双色渐变按需索引冷扩展表 [`GpuPrimitiveExtra`]。
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct GpuPrimitive {
    /// `[x, y, w, h]` 物理像素绘制边界。
    pub bounds: [f32; 4],
    /// `[x0, y0, x1, y1]` 物理像素裁剪边界（片元级精确裁剪，避免打断合批）。
    pub clip: [f32; 4],
    /// 复用载荷：
    /// - `Quad`: `[corner_radius, border_width, clip_radius, 0.0]`
    /// - `Shadow`: `[corner_radius, blur_radius, clip_radius, 0.0]`
    /// - `Glyph`/`Sprite`: `[u0, v0, u1, v1]`
    /// - `Arc`: `[start_rad, sweep_rad, fill_rad, thickness_px]`
    pub data: [f32; 4],
    /// `[color0_rgba8, color1_or_border_rgba8, flags_and_clip_q4, extra_idx]`。
    pub packed: [u32; 4],
}

/// 冷路径图元扩展参数（严格对齐 WGSL `std430`，`6 × vec4<f32> = 96 Bytes`）。
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct GpuPrimitiveExtra {
    /// 2 色渐变终点色（带边框时）或精确浮点主色覆盖（`meta[3]` bit 0 置位，供 `clear_backdrop`）。
    pub color1: [f32; 4],
    /// 四角独立圆角 `[tl, tr, br, bl]`（物理像素）。
    pub radii: [f32; 4],
    /// 渐变几何参数 A（Linear:`[sx,sy,ex,ey]`；Radial:`[cx,cy,r1,fx]`；Conic:`[cx,cy,start_rad,sweep_rad]`）。
    pub grad_a: [f32; 4],
    /// 渐变几何参数 B 与 2D 变换平移量 `[fy, r0, tx_px, ty_px]`。
    pub grad_b: [f32; 4],
    /// 2D 仿射变换逆线性矩阵 `[inv_a, inv_b, inv_c, inv_d]`（无变换时为单位阵 `[1.0, 0.0, 0.0, 1.0]`）。
    pub xform: [f32; 4],
    /// `[grad_kind(0=2color,1=linear,2=radial,3=conic), ramp_v, extend_mode(0=pad,1=repeat,2=reflect), extra_flags]`。
    pub meta: [f32; 4],
}

const _: () = assert!(core::mem::size_of::<GpuPrimitive>() == 64);
const _: () = assert!(core::mem::size_of::<GpuPrimitiveExtra>() == 96);

pub(crate) const KIND_QUAD_U32: u32 = 0;
pub(crate) const KIND_SHADOW_U32: u32 = 1;
pub(crate) const KIND_GLYPH_U32: u32 = 2;
pub(crate) const KIND_SPRITE_U32: u32 = 3;
pub(crate) const KIND_ARC_U32: u32 = 4;

pub(crate) const PRIM_FLAG_SUBPX: u32 = 1 << 3;
pub(crate) const PRIM_FLAG_HAS_EXTRA: u32 = 1 << 4;
pub(crate) const PRIM_FLAG_TWO_COLOR_GRAD: u32 = 1 << 5;
pub(crate) const PRIM_FLAG_HORIZ_GRAD: u32 = 1 << 6;
pub(crate) const PRIM_FLAG_HAS_XFORM: u32 = 1 << 7;
pub(crate) const PRIM_FLAG_HAS_RADII4: u32 = 1 << 8;

pub(crate) const IDENTITY_XFORM: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

#[inline(always)]
pub(crate) const fn pack_rgba8(c: Color) -> u32 {
    (c.r() as u32) | ((c.g() as u32) << 8) | ((c.b() as u32) << 16) | ((c.a() as u32) << 24)
}

#[inline(always)]
pub(crate) fn pack_clip_radius_q4(clip_radius: f32) -> u32 {
    if clip_radius <= 0.0 {
        0
    } else {
        ((clip_radius * 16.0).round().clamp(0.0, 65535.0) as u32) << 16
    }
}

#[inline(always)]
pub(crate) fn make_glyph_primitive(
    bounds: [f32; 4],
    clip: [f32; 4],
    uv: [f32; 4],
    color_u32: u32,
    clip_radius_q4_shifted: u32,
    has_subpx: bool,
) -> GpuPrimitive {
    let flags = KIND_GLYPH_U32
        | (if has_subpx { PRIM_FLAG_SUBPX } else { 0 })
        | clip_radius_q4_shifted;
    GpuPrimitive {
        bounds,
        clip,
        data: uv,
        packed: [color_u32, 0, flags, 0],
    }
}

#[inline(always)]
pub(crate) fn make_sprite_primitive(
    bounds: [f32; 4],
    clip: [f32; 4],
    uv: [f32; 4],
    clip_radius: f32,
) -> GpuPrimitive {
    GpuPrimitive {
        bounds,
        clip,
        data: uv,
        packed: [0xFFFF_FFFF, 0, KIND_SPRITE_U32 | pack_clip_radius_q4(clip_radius), 0],
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub(crate) struct ViewportUniform {
    pub(crate) size: [f32; 2],
    pub(crate) is_srgb: f32,
    pub(crate) lcd_glyph: f32,
}

#[inline]
pub(crate) fn pod_as_bytes<T: Copy>(slice: &[T]) -> &[u8] {
    unsafe {
        core::slice::from_raw_parts(
            slice.as_ptr() as *const u8,
            core::mem::size_of_val(slice),
        )
    }
}

#[inline(always)]
pub(crate) fn color_to_f32(c: Color) -> [f32; 4] {
    const INV: f32 = 1.0 / 255.0;
    [
        (c.r() as f32) * INV,
        (c.g() as f32) * INV,
        (c.b() as f32) * INV,
        (c.a() as f32) * INV,
    ]
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn make_quad_primitive(
    bounds: [f32; 4],
    clip: [f32; 4],
    clip_radius: f32,
    corner_radius: f32,
    border_width: f32,
    horiz_grad: bool,
    bg: Color,
    bg_grad: Color,
    border_color: Color,
    extra_out: Option<&mut Vec<GpuPrimitiveExtra>>,
) -> GpuPrimitive {
    let has_grad = bg != bg_grad;
    let has_border = border_width > 0.0 && border_color.a() > 0;
    let mut flags = KIND_QUAD_U32;
    if has_grad {
        flags |= PRIM_FLAG_TWO_COLOR_GRAD;
        if horiz_grad {
            flags |= PRIM_FLAG_HORIZ_GRAD;
        }
    }
    if has_grad && has_border {
        let extra_idx = if let Some(extras) = extra_out {
            let idx = extras.len() as u32;
            extras.push(GpuPrimitiveExtra {
                color1: color_to_f32(bg_grad),
                radii: [corner_radius; 4],
                grad_a: [0.0; 4],
                grad_b: [0.0; 4],
                xform: IDENTITY_XFORM,
                meta: [0.0; 4],
            });
            flags |= PRIM_FLAG_HAS_EXTRA;
            idx
        } else {
            0
        };
        GpuPrimitive {
            bounds,
            clip,
            data: [corner_radius, border_width, clip_radius, 0.0],
            packed: [pack_rgba8(bg), pack_rgba8(border_color), flags, extra_idx],
        }
    } else if has_grad {
        // 无边框 2 色渐变：终点色直接打包至 packed[1]，零冷缓冲访问！
        GpuPrimitive {
            bounds,
            clip,
            data: [corner_radius, 0.0, clip_radius, 0.0],
            packed: [pack_rgba8(bg), pack_rgba8(bg_grad), flags, 0],
        }
    } else {
        GpuPrimitive {
            bounds,
            clip,
            data: [corner_radius, border_width, clip_radius, 0.0],
            packed: [pack_rgba8(bg), pack_rgba8(border_color), flags, 0],
        }
    }
}

#[inline]
pub(crate) fn make_shadow_primitive(
    bounds: [f32; 4],
    clip: [f32; 4],
    clip_radius: f32,
    corner_radius: f32,
    blur_radius: f32,
    color: Color,
) -> GpuPrimitive {
    GpuPrimitive {
        bounds,
        clip,
        data: [corner_radius, blur_radius, clip_radius, 0.0],
        packed: [pack_rgba8(color), 0, KIND_SHADOW_U32, 0],
    }
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn make_arc_primitive(
    bounds: [f32; 4],
    clip: [f32; 4],
    clip_radius: f32,
    thickness_px: f32,
    start_deg10: u16,
    sweep_deg10: u16,
    fill_sweep_deg10: u16,
    track_color: Color,
    fill_color: Color,
) -> GpuPrimitive {
    const DEG10_TO_RAD: f32 = core::f32::consts::PI / 1800.0;
    let start_rad = ((start_deg10 % 3600) as f32) * DEG10_TO_RAD;
    let sweep_rad = (sweep_deg10.clamp(20, 3590) as f32) * DEG10_TO_RAD;
    let fill_rad = (fill_sweep_deg10.min(sweep_deg10) as f32) * DEG10_TO_RAD;
    GpuPrimitive {
        bounds,
        clip,
        data: [start_rad, sweep_rad, fill_rad, thickness_px],
        packed: [
            pack_rgba8(track_color),
            pack_rgba8(fill_color),
            KIND_ARC_U32 | pack_clip_radius_q4(clip_radius),
            0,
        ],
    }
}

/// 构造高级 [`crate::paint::StyledQuad`] 对应的 GPU 图元（四角独立圆角 + 多色标渐变 LUT + 2D 仿射变换）。
#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn make_styled_quad_primitive(
    bounds: [f32; 4],
    clip: [f32; 4],
    clip_radius: f32,
    sq: &crate::paint::StyledQuad<'_>,
    scale: f32,
    ramp_v: Option<f32>,
    extra_out: Option<&mut Vec<GpuPrimitiveExtra>>,
) -> Option<GpuPrimitive> {
    let radii = [
        (sq.radii.tl as f32) * scale,
        (sq.radii.tr as f32) * scale,
        (sq.radii.br as f32) * scale,
        (sq.radii.bl as f32) * scale,
    ];
    let uniform_r = sq.radii.tl == sq.radii.tr && sq.radii.tl == sq.radii.br && sq.radii.tl == sq.radii.bl;
    let bw = if sq.border_width == 0 {
        0.0
    } else {
        ((sq.border_width as f32) * scale).round().max(1.0)
    };
    let (has_xform, xform, tx, ty) = if let Some(t) = sq.transform {
        if !t.is_identity() {
            let linear_only = crate::paint::Transform2D::new(t.a, t.b, t.c, t.d, 0.0, 0.0);
            let inv = linear_only.invert()?;
            (true, [inv.a, inv.b, inv.c, inv.d], t.e * scale, t.f * scale)
        } else {
            (false, IDENTITY_XFORM, 0.0, 0.0)
        }
    } else {
        (false, IDENTITY_XFORM, 0.0, 0.0)
    };

    let (solid_c, grad_kind, grad_a, grad_b, extend_f) = match sq.paint {
        crate::paint::Paint::Solid(c) => {
            (c.scale_alpha(sq.opacity), 0.0, [0.0; 4], [0.0, 0.0, tx, ty], 0.0)
        }
        crate::paint::Paint::LinearGradient {
            start, end, extend, ..
        } => (
            Color::TRANSPARENT,
            1.0,
            [start[0], start[1], end[0], end[1]],
            [0.0, 0.0, tx, ty],
            extend as u8 as f32,
        ),
        crate::paint::Paint::RadialGradient {
            center,
            radius,
            focal,
            focal_radius,
            extend,
            ..
        } => (
            Color::TRANSPARENT,
            2.0,
            [center[0], center[1], radius, focal[0]],
            [focal[1], focal_radius, tx, ty],
            extend as u8 as f32,
        ),
        crate::paint::Paint::ConicGradient {
            center,
            start_angle_deg,
            sweep_deg,
            extend,
            ..
        } => {
            let start_rad = (start_angle_deg * (core::f32::consts::PI / 180.0))
                .rem_euclid(core::f32::consts::TAU);
            let sweep_rad = (sweep_deg.abs().max(1e-3) * (core::f32::consts::PI / 180.0))
                .min(core::f32::consts::TAU);
            (
                Color::TRANSPARENT,
                3.0,
                [center[0], center[1], start_rad, sweep_rad],
                [0.0, 0.0, tx, ty],
                extend as u8 as f32,
            )
        }
    };

    let needs_extra = grad_kind > 0.5 || has_xform || !uniform_r;
    let mut flags = KIND_QUAD_U32;
    if has_xform {
        flags |= PRIM_FLAG_HAS_XFORM;
    }
    if !uniform_r {
        flags |= PRIM_FLAG_HAS_RADII4;
    }
    let extra_idx = if needs_extra {
        if let Some(extras) = extra_out {
            let idx = extras.len() as u32;
            extras.push(GpuPrimitiveExtra {
                color1: color_to_f32(solid_c),
                radii,
                grad_a,
                grad_b,
                xform,
                meta: [grad_kind, ramp_v.unwrap_or(0.0), extend_f, 0.0],
            });
            flags |= PRIM_FLAG_HAS_EXTRA;
            idx
        } else {
            0
        }
    } else {
        0
    };

    Some(GpuPrimitive {
        bounds,
        clip,
        data: [radii[0], bw, clip_radius, 0.0],
        packed: [pack_rgba8(solid_c), pack_rgba8(sq.border_color), flags, extra_idx],
    })
}

/// 将逻辑矩形按分数/整数 `scale` 映射并对齐至物理像素边界（Pixel Snapping）。
///
/// 对 `1px` 细线元素（如分割线、代码缩进参考线与文本输入光标）锁定恒定物理线宽 `scale.round().max(1.0)`，
/// 消除 125% / 150% / 175% 分数 DPI 下因端点各自取整导致的 1px/2px 粗细跳变。
#[inline(always)]
pub(crate) fn snap_bounds(r: Region, scale: f32) -> [f32; 4] {
    let x0 = ((r.x as f32) * scale).round();
    let y0 = ((r.y as f32) * scale).round();
    let w = if r.w == 1 {
        scale.round().max(1.0)
    } else {
        (((r.right() as f32) * scale).round() - x0).max(0.0)
    };
    let h = if r.h == 1 {
        scale.round().max(1.0)
    } else {
        (((r.bottom() as f32) * scale).round() - y0).max(0.0)
    };
    [x0, y0, w, h]
}

/// 将逻辑裁剪框按 `scale` 映射并对齐至 `[x0, y0, x1, y1]` 物理像素边界。
#[inline(always)]
pub(crate) fn snap_clip(r: Region, scale: f32) -> [f32; 4] {
    [
        ((r.x as f32) * scale).round(),
        ((r.y as f32) * scale).round(),
        ((r.right() as f32) * scale).round(),
        ((r.bottom() as f32) * scale).round(),
    ]
}

#[cfg(target_os = "windows")]
fn detect_windows_dxc_path() -> Option<std::string::String> {
    let mut dirs = std::vec::Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            dirs.push(parent.to_path_buf());
        }
    }
    if let Some(sys_root) = std::env::var_os("SystemRoot") {
        dirs.push(std::path::PathBuf::from(sys_root).join("System32"));
    }
    for dir in dirs {
        let dxc = dir.join("dxcompiler.dll");
        let dxil = dir.join("dxil.dll");
        if dxc.is_file() && dxil.is_file() {
            if let Some(s) = dxc.to_str() {
                return Some(std::string::String::from(s));
            }
        }
    }
    None
}

/// 创建低内存配置的 `wgpu::Instance`（Windows 优先使用环境变量 `WGPU_DX12_COMPILER` 指定的编译器，
/// 其次自动探测程序目录/系统目录的 `dxcompiler.dll` + `dxil.dll` 以启用高速 DXC，缺失时安全回退至系统 FXC；
/// 默认不加载体积庞大的 SDK 验证层，需要调试底层图形 API 校验错误时仍可通过 `WGPU_VALIDATION=1` 按需开启）。
pub(crate) fn create_wgpu_instance(backends: ::wgpu::Backends) -> ::wgpu::Instance {
    let mut backend_options = ::wgpu::BackendOptions::from_env_or_default();
    #[cfg(target_os = "windows")]
    if ::wgpu::Dx12Compiler::from_env().is_none() {
        backend_options.dx12.shader_compiler =
            if let Some(dxc_path) = detect_windows_dxc_path() {
                ::wgpu::Dx12Compiler::DynamicDxc { dxc_path }
            } else {
                ::wgpu::Dx12Compiler::Fxc
            };
    }
    ::wgpu::Instance::new(::wgpu::InstanceDescriptor {
        backends,
        flags: ::wgpu::InstanceFlags::empty().with_env(),
        backend_options,
        memory_budget_thresholds: ::wgpu::MemoryBudgetThresholds::default(),
        display: None,
    })
}

/// 阻塞推进同步 `wgpu` 初始化 Future（零外部 async runtime 依赖）。
pub(crate) fn block_on<F: Future>(fut: F) -> F::Output {
    struct ThreadSignal {
        ready: Mutex<bool>,
        cv: Condvar,
    }
    impl Wake for ThreadSignal {
        fn wake(self: Arc<Self>) {
            self.wake_by_ref();
        }
        fn wake_by_ref(self: &Arc<Self>) {
            if let Ok(mut guard) = self.ready.lock() {
                *guard = true;
                self.cv.notify_one();
            }
        }
    }

    let signal = Arc::new(ThreadSignal {
        ready: Mutex::new(false),
        cv: Condvar::new(),
    });
    let waker = Waker::from(signal.clone());
    let mut cx = Context::from_waker(&waker);
    let mut fut = pin!(fut);
    loop {
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(out) => return out,
            Poll::Pending => {
                if let Ok(mut guard) = signal.ready.lock() {
                    while !*guard {
                        guard = match signal.cv.wait(guard) {
                            Ok(g) => g,
                            Err(poisoned) => poisoned.into_inner(),
                        };
                    }
                    *guard = false;
                }
            }
        }
    }
}

/// 轻量 CPU 侧 `wgpu` 场景图元记录（用于无头驱动统计与测试断言，无需初始化 GPU 上下文）。
#[derive(Clone, Debug, Default)]
pub struct WgpuScene {
    pub primitives: Vec<GpuPrimitive>,
    pub quad_count: usize,
    pub shadow_count: usize,
    pub text_run_count: usize,
    pub sprite_count: usize,
    pub arc_count: usize,
}

impl WgpuScene {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.primitives.clear();
        self.quad_count = 0;
        self.shadow_count = 0;
        self.text_run_count = 0;
        self.sprite_count = 0;
        self.arc_count = 0;
    }

    /// 将 [`DrawOp`] 流降维统计并收集为 CPU 侧 [`WgpuScene`]。
    pub fn record_draw_ops(
        &mut self,
        ops: &[DrawOp<'_>],
        dpi_scale: i16,
        dirty_regions: &[Region],
    ) -> usize {
        self.clear();
        if dirty_regions.is_empty() {
            return 0;
        }
        with_spatial_occlusion(ops, |occlusion| {
            self.record_visible_ops(ops, dpi_scale, dirty_regions, occlusion)
        })
    }

    fn record_visible_ops(
        &mut self,
        ops: &[DrawOp<'_>],
        dpi_scale: i16,
        dirty_regions: &[Region],
        occlusion: Option<&SpatialOcclusionGrid>,
    ) -> usize {
        let s = (dpi_scale.max(1)) as f32;
        for &dirty in dirty_regions {
            if dirty.is_empty() {
                continue;
            }
            for (idx, op) in ops.iter().enumerate() {
                let raw_clip = dirty.intersect(op.clip).intersect(op.bounds);
                if raw_clip.is_empty() {
                    continue;
                }
                let eff_clip = match occlusion {
                    Some(grid) => grid.clip_region(raw_clip, idx),
                    None => compute_unoccluded_clip(raw_clip, &ops[(idx + 1)..]),
                };
                if eff_clip.is_empty() {
                    continue;
                }
                let sb = snap_bounds(op.bounds, s);
                let clip_region = if op.clip_radius > 0 { op.clip } else { eff_clip };
                let sc = snap_clip(clip_region, s);
                let cr = (op.clip_radius as f32) * s;
                match op.payload {
                    DrawPayload::Quad {
                        bg,
                        bg_grad,
                        border_color,
                        rounded,
                        border_width,
                    } => {
                        let bw = ((border_width & 0x7F) as f32) * s;
                        let horiz = (border_width & 0x80) != 0;
                        let r = (rounded as f32) * s;
                        let is_shadow = border_color.a() == 0 && (border_width & 0x7F) > 0;
                        if is_shadow {
                            if bg.a() > 0 {
                                self.shadow_count += 1;
                                self.primitives
                                    .push(make_shadow_primitive(sb, sc, cr, r, bw, bg));
                            }
                        } else if bg.a() > 0 || bg_grad.a() > 0 || (bw > 0.0 && border_color.a() > 0)
                        {
                            self.quad_count += 1;
                            self.primitives.push(make_quad_primitive(
                                sb,
                                sc,
                                cr,
                                r,
                                bw,
                                horiz,
                                bg,
                                bg_grad,
                                border_color,
                                None,
                            ));
                        }
                    }
                    DrawPayload::TextRun { text, color, .. } => {
                        if !text.is_empty() && color.a() > 0 {
                            self.text_run_count += 1;
                        }
                    }
                    DrawPayload::Sprite(crate::element::SpriteSource::Arc {
                        thickness,
                        start_deg10,
                        sweep_deg10,
                        fill_sweep_deg10,
                        track_color,
                        fill_color,
                        ..
                    }) => {
                        self.arc_count += 1;
                        self.primitives.push(make_arc_primitive(
                            sb,
                            sc,
                            cr,
                            (thickness as f32) * s,
                            start_deg10,
                            sweep_deg10,
                            fill_sweep_deg10,
                            track_color,
                            fill_color,
                        ));
                    }
                    DrawPayload::Sprite(_) => {
                        self.sprite_count += 1;
                    }
                    DrawPayload::StyledQuad(sq) => {
                        if let Some(prim) = make_styled_quad_primitive(sb, sc, cr, sq, s, None, None) {
                            self.quad_count += 1;
                            self.primitives.push(prim);
                        }
                    }
                    DrawPayload::PushLayer(_) | DrawPayload::PopLayer => {}
                    DrawPayload::ExternalTexture(_)
                    | DrawPayload::RichText(_)
                    | DrawPayload::DecodedImage(_)
                    | DrawPayload::Vector(_)
                    | DrawPayload::SceneCanvas(_) => {
                        self.sprite_count += 1;
                    }
                }
            }
        }
        self.primitives.len() + self.text_run_count + self.sprite_count
    }
}
