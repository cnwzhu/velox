//! 基于 Guillotine（断头台）二维装箱的动态 `R8Unorm` 字形图集与跨帧驻留 `Rgba8Unorm` 精灵图集。

use ::wgpu;
use std::collections::HashMap;
use std::vec;
use std::vec::Vec;

use crate::display::measure_char_advance;

/// 轻量级 Guillotine 二维矩形装箱器（Best Short Side Fit + 短余轴分裂，参考 WebRender `etagere`）。
struct GuillotinePacker {
    width: u32,
    height: u32,
    free_rects: Vec<[u32; 4]>, // [x, y, w, h]
}

impl GuillotinePacker {
    fn new(width: u32, height: u32) -> Self {
        let mut free_rects = Vec::with_capacity(64);
        if width > 2 && height > 2 {
            free_rects.push([1, 1, width - 2, height - 2]);
        }
        Self {
            width,
            height,
            free_rects,
        }
    }

    fn reset(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        self.free_rects.clear();
        if width > 2 && height > 2 {
            self.free_rects.push([1, 1, width - 2, height - 2]);
        }
    }

    /// 分配带 1px 保护边（防采样渗色）的矩形区域；失败返回 `None`。
    fn alloc(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        let need_w = w.saturating_add(1);
        let need_h = h.saturating_add(1);
        if need_w == 0 || need_h == 0 || need_w > self.width || need_h > self.height {
            return None;
        }

        // Best Short Side Fit (BSSF) 启发式寻找碎片最小的空闲矩形
        let mut best_idx: Option<usize> = None;
        let mut best_short = u32::MAX;
        let mut best_long = u32::MAX;

        for (i, &[_, _, fw, fh]) in self.free_rects.iter().enumerate() {
            if fw >= need_w && fh >= need_h {
                let rem_w = fw - need_w;
                let rem_h = fh - need_h;
                let short_side = rem_w.min(rem_h);
                let long_side = rem_w.max(rem_h);
                if short_side < best_short || (short_side == best_short && long_side < best_long) {
                    best_short = short_side;
                    best_long = long_side;
                    best_idx = Some(i);
                    if short_side == 0 && long_side == 0 {
                        break;
                    }
                }
            }
        }

        let idx = best_idx?;
        let [fx, fy, fw, fh] = self.free_rects.swap_remove(idx);
        let rem_w = fw - need_w;
        let rem_h = fh - need_h;

        // Shorter Leftover Axis Split：沿剩余较短轴切分以尽量保留一整块大矩形
        if rem_w < rem_h {
            if rem_w > 0 {
                self.free_rects.push([fx + need_w, fy, rem_w, need_h]);
            }
            if rem_h > 0 {
                self.free_rects.push([fx, fy + need_h, fw, rem_h]);
            }
        } else {
            if rem_h > 0 {
                self.free_rects.push([fx, fy + need_h, need_w, rem_h]);
            }
            if rem_w > 0 {
                self.free_rects.push([fx + need_w, fy, rem_w, fh]);
            }
        }

        Some((fx, fy))
    }

    #[inline]
    fn occupancy_ratio(&self) -> f32 {
        let total = (self.width as u64).saturating_mul(self.height as u64);
        if total == 0 {
            return 0.0;
        }
        let free: u64 = self
            .free_rects
            .iter()
            .map(|r| (r[2] as u64).saturating_mul(r[3] as u64))
            .sum();
        let used = total.saturating_sub(free.min(total));
        (used as f32) / (total as f32)
    }
}

#[derive(Copy, Clone, Debug)]
pub(crate) struct GlyphAtlasEntry {
    pub(crate) uv: [f32; 4],
    pub(crate) width: i16,
    pub(crate) height: i16,
    pub(crate) xmin: i16,
    pub(crate) ymin: i16,
    #[allow(dead_code)]
    pub(crate) advance: i16,
}

/// 紧凑动态字形图集（初始 `1024×1024`，支持 4 相位水平亚像素字形、Guillotine 二维装箱，满格倍增至 `2048×2048`）：
/// - `lcd_subpixel = true` 时使用 `Rgba8Unorm` 存放 ClearType LCD RGB 三通道亚像素覆盖率（配合 `DUAL_SOURCE_BLENDING`）；
/// - `lcd_subpixel = false` 时使用 `R8Unorm` 存放单通道灰度抗锯齿覆盖率。
pub(crate) struct GlyphAtlas {
    texture: wgpu::Texture,
    pub(crate) view: wgpu::TextureView,
    pub(crate) width: u32,
    height: u32,
    lcd_subpixel: bool,
    packer: GuillotinePacker,
    entries: HashMap<(char, u16, u8), GlyphAtlasEntry>,
    /// 图集重置/扩容代数，供 `TextLayoutCache` 的预打包字形切片 O(1) 校验 UV 有效性。
    pub(crate) generation: u64,
    /// ASCII `0x20..=0x7E`（95 字符）`O(1)` 快速查表缓存（16px 与 32px 两档离散基准字号，专供画布 Zoom Font Lock 通道）。
    ascii_16: [Option<GlyphAtlasEntry>; 95],
    ascii_32: [Option<GlyphAtlasEntry>; 95],
}

pub(crate) const GLYPH_ATLAS_INIT_SIZE: u32 = 1024;
const GLYPH_ATLAS_MAX_SIZE: u32 = 2048;

impl GlyphAtlas {
    pub(crate) fn new(device: &wgpu::Device, size: u32, lcd_subpixel: bool) -> Self {
        let format = if lcd_subpixel {
            wgpu::TextureFormat::Rgba8Unorm
        } else {
            wgpu::TextureFormat::R8Unorm
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("velox_glyph_atlas"),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            texture,
            view,
            width: size,
            height: size,
            lcd_subpixel,
            packer: GuillotinePacker::new(size, size),
            entries: HashMap::with_capacity(256),
            generation: 1,
            ascii_16: [None; 95],
            ascii_32: [None; 95],
        }
    }

    pub(crate) fn reset_or_grow(&mut self, device: &wgpu::Device) -> bool {
        let next_gen = self.generation.wrapping_add(1).max(1);
        let next_size = (self.width * 2).min(GLYPH_ATLAS_MAX_SIZE);
        self.entries.clear();
        self.ascii_16 = [None; 95];
        self.ascii_32 = [None; 95];
        if next_size > self.width {
            *self = Self::new(device, next_size, self.lcd_subpixel);
            self.generation = next_gen;
            true
        } else {
            self.packer.reset(self.width, self.height);
            self.generation = next_gen;
            false
        }
    }

    #[inline]
    pub(crate) fn gpu_bytes(&self) -> usize {
        let bpp = if self.lcd_subpixel { 4 } else { 1 };
        (self.width as usize)
            .saturating_mul(self.height as usize)
            .saturating_mul(bpp)
    }

    #[inline]
    pub(crate) fn entry_count(&self) -> usize {
        self.entries.len()
    }

    #[inline]
    pub(crate) fn occupancy_ratio(&self) -> f32 {
        self.packer.occupancy_ratio()
    }

    /// 画布缩放防抖（Zoom Font Lock）与短 ASCII 编号（座位号/集装箱号）`O(1)` 数组查表通道：
    /// `base_px` 锁定在 `16` 或 `32`，直接绕过 `HashMap` 查找与多行文本排版。
    #[inline]
    pub(crate) fn get_ascii_fast(
        &mut self,
        queue: &wgpu::Queue,
        byte: u8,
        large_32: bool,
    ) -> Option<GlyphAtlasEntry> {
        if !(0x20..=0x7E).contains(&byte) {
            return None;
        }
        let idx = (byte - 0x20) as usize;
        if let Some(hit) = if large_32 {
            self.ascii_32[idx]
        } else {
            self.ascii_16[idx]
        } {
            return Some(hit);
        }
        let q4 = if large_32 { 32u16 * 4 } else { 16u16 * 4 };
        let entry = self.get_or_insert(queue, byte as char, q4, true)?;
        if large_32 {
            self.ascii_32[idx] = Some(entry);
        } else {
            self.ascii_16[idx] = Some(entry);
        }
        Some(entry)
    }

    /// 查找或光栅化并上传字形（按 0.25px 量化字号 `font_size_q4` 与 4 相位水平亚像素 `subpx_phase` 精确光栅化）；
    /// 若图集已满返回 `None` 触发扩容并重编本帧。
    #[inline]
    pub(crate) fn get_or_insert(
        &mut self,
        queue: &wgpu::Queue,
        ch: char,
        font_size_q4: u16,
        use_ttf: bool,
    ) -> Option<GlyphAtlasEntry> {
        self.get_or_insert_subpx(queue, ch, font_size_q4, 0, use_ttf)
    }

    /// 查找或光栅化并上传指定 4 相位水平亚像素（`subpx_phase: 0..=3` → `0 / 0.25 / 0.5 / 0.75px`）的字形。
    pub(crate) fn get_or_insert_subpx(
        &mut self,
        queue: &wgpu::Queue,
        ch: char,
        font_size_q4: u16,
        subpx_phase: u8,
        use_ttf: bool,
    ) -> Option<GlyphAtlasEntry> {
        let q4 = font_size_q4.clamp(32, 1020);
        let phase = if use_ttf { subpx_phase & 3 } else { 0 };
        let key = (ch, q4, phase);
        if let Some(&entry) = self.entries.get(&key) {
            return Some(entry);
        }

        let font_size_u8 = ((q4 + 2) >> 2).clamp(8, 255) as u8;
        if use_ttf {
            let glyph_opt = if self.lcd_subpixel {
                #[cfg(feature = "swash")]
                {
                    crate::display::ttf_atlas::get_cached_glyph_q4_subpx_lcd(ch, q4, phase)
                        .or_else(|| crate::display::ttf_atlas::get_cached_glyph_q4_subpx(ch, q4, phase))
                }
                #[cfg(not(feature = "swash"))]
                {
                    crate::display::ttf_atlas::get_cached_glyph_q4_subpx(ch, q4, phase)
                }
            } else {
                crate::display::ttf_atlas::get_cached_glyph_q4_subpx(ch, q4, phase)
            };
            let Some(g) = glyph_opt else {
                let empty = GlyphAtlasEntry {
                    uv: [0.0; 4],
                    width: 0,
                    height: 0,
                    xmin: 0,
                    ymin: 0,
                    advance: measure_char_advance(ch, font_size_u8),
                };
                self.entries.insert(key, empty);
                return Some(empty);
            };
            if g.width == 0 || g.height == 0 {
                let empty = GlyphAtlasEntry {
                    uv: [0.0; 4],
                    width: 0,
                    height: 0,
                    xmin: g.xmin as i16,
                    ymin: g.ymin as i16,
                    advance: g.advance_width,
                };
                self.entries.insert(key, empty);
                return Some(empty);
            }
            let gw = g.width as u32;
            let gh = g.height as u32;
            let (ax, ay) = self.packer.alloc(gw, gh)?;
            if self.lcd_subpixel {
                let expected = (gw as usize).saturating_mul(gh as usize).saturating_mul(4);
                let rgba_fallback;
                let upload_slice: &[u8] = if g.bitmap.len() >= expected {
                    &g.bitmap[..expected]
                } else {
                    rgba_fallback = g
                        .bitmap
                        .iter()
                        .flat_map(|&c| [c, c, c, c])
                        .collect::<Vec<u8>>();
                    &rgba_fallback
                };
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d { x: ax, y: ay, z: 0 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    upload_slice,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(gw * 4),
                        rows_per_image: Some(gh),
                    },
                    wgpu::Extent3d {
                        width: gw,
                        height: gh,
                        depth_or_array_layers: 1,
                    },
                );
            } else {
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d { x: ax, y: ay, z: 0 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    &g.bitmap,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(gw),
                        rows_per_image: Some(gh),
                    },
                    wgpu::Extent3d {
                        width: gw,
                        height: gh,
                        depth_or_array_layers: 1,
                    },
                );
            }
            let inv_w = 1.0 / (self.width as f32);
            let inv_h = 1.0 / (self.height as f32);
            let entry = GlyphAtlasEntry {
                uv: [
                    (ax as f32) * inv_w,
                    (ay as f32) * inv_h,
                    ((ax + gw) as f32) * inv_w,
                    ((ay + gh) as f32) * inv_h,
                ],
                width: g.width as i16,
                height: g.height as i16,
                xmin: g.xmin as i16,
                ymin: g.ymin as i16,
                advance: g.advance_width,
            };
            self.entries.insert(key, entry);
            Some(entry)
        } else {
            // 无系统 TTF 字体时回退到 Velox 内建 SDF/点阵字形覆盖率采样
            let adv = measure_char_advance(ch, font_size_u8).max(1);
            let char_h = (font_size_u8 as i16).max(8);
            let gw = adv as u32;
            let gh = char_h as u32;
            let mut bitmap = vec![0u8; (gw * gh) as usize];
            let mut non_empty = false;
            for r in 0..char_h {
                for c in 0..adv {
                    let cov = crate::display::sample_glyph_coverage(ch, c, r, adv, char_h);
                    if cov > 0 {
                        bitmap[(r as usize) * (gw as usize) + (c as usize)] = cov;
                        non_empty = true;
                    }
                }
            }
            if !non_empty {
                let empty = GlyphAtlasEntry {
                    uv: [0.0; 4],
                    width: 0,
                    height: 0,
                    xmin: 0,
                    ymin: 0,
                    advance: adv,
                };
                self.entries.insert(key, empty);
                return Some(empty);
            }
            let (ax, ay) = self.packer.alloc(gw, gh)?;
            if self.lcd_subpixel {
                let rgba_fallback: Vec<u8> =
                    bitmap.iter().flat_map(|&c| [c, c, c, c]).collect();
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d { x: ax, y: ay, z: 0 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    &rgba_fallback,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(gw * 4),
                        rows_per_image: Some(gh),
                    },
                    wgpu::Extent3d {
                        width: gw,
                        height: gh,
                        depth_or_array_layers: 1,
                    },
                );
            } else {
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d { x: ax, y: ay, z: 0 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    &bitmap,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(gw),
                        rows_per_image: Some(gh),
                    },
                    wgpu::Extent3d {
                        width: gw,
                        height: gh,
                        depth_or_array_layers: 1,
                    },
                );
            }
            let inv_w = 1.0 / (self.width as f32);
            let inv_h = 1.0 / (self.height as f32);
            let entry = GlyphAtlasEntry {
                uv: [
                    (ax as f32) * inv_w,
                    (ay as f32) * inv_h,
                    ((ax + gw) as f32) * inv_w,
                    ((ay + gh) as f32) * inv_h,
                ],
                width: adv,
                height: char_h,
                xmin: 0,
                ymin: 0,
                advance: adv,
            };
            self.entries.insert(key, entry);
            Some(entry)
        }
    }
}

/// 精灵缓存键（结合尺寸与内容哈希，实现跨帧驻留免重复光栅与上传）。
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct SpriteCacheKey {
    pub(crate) w: u32,
    pub(crate) h: u32,
    pub(crate) hash: u64,
}

/// 惰性动态 `Rgba8Unorm` 精灵/Shader 画布图集（无精灵时仅 `1×1 = 4 B` 占位；
/// 使用 Guillotine 装箱 + 跨帧驻留缓存，静态图标与过程化画布命中后零上传）。
pub(crate) struct SpriteAtlas {
    texture: wgpu::Texture,
    pub(crate) view: wgpu::TextureView,
    pub(crate) width: u32,
    height: u32,
    packer: GuillotinePacker,
    entries: HashMap<SpriteCacheKey, [f32; 4]>,
    pub(crate) cache_hits: u64,
}

const SPRITE_ATLAS_MIN_ACTIVE_SIZE: u32 = 512;
const SPRITE_ATLAS_MAX_SIZE: u32 = 2048;

impl SpriteAtlas {
    pub(crate) fn new(device: &wgpu::Device, size: u32) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("velox_sprite_atlas"),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            texture,
            view,
            width: size,
            height: size,
            packer: GuillotinePacker::new(size, size),
            entries: HashMap::with_capacity(64),
            cache_hits: 0,
        }
    }

    #[inline]
    pub(crate) fn lookup(&mut self, key: SpriteCacheKey) -> Option<[f32; 4]> {
        let uv = self.entries.get(&key).copied()?;
        self.cache_hits = self.cache_hits.wrapping_add(1);
        Some(uv)
    }

    #[inline]
    pub(crate) fn gpu_bytes(&self) -> usize {
        (self.width as usize)
            .saturating_mul(self.height as usize)
            .saturating_mul(4)
    }

    #[inline]
    pub(crate) fn entry_count(&self) -> usize {
        self.entries.len()
    }

    #[inline]
    pub(crate) fn occupancy_ratio(&self) -> f32 {
        self.packer.occupancy_ratio()
    }

    /// 扩容或清空已满的精灵图集；返回 `(texture_recreated, can_retry)`。
    pub(crate) fn reset_or_grow(
        &mut self,
        device: &wgpu::Device,
        need_w: u32,
        need_h: u32,
    ) -> (bool, bool) {
        let min_need = need_w.max(need_h).saturating_add(4);
        if min_need > SPRITE_ATLAS_MAX_SIZE {
            return (false, false);
        }
        let had_entries = !self.entries.is_empty();
        self.entries.clear();
        let mut next = self.width.max(SPRITE_ATLAS_MIN_ACTIVE_SIZE);
        if self.width >= SPRITE_ATLAS_MIN_ACTIVE_SIZE {
            next = (self.width * 2).max(min_need.next_power_of_two());
        } else {
            next = next.max(min_need.next_power_of_two());
        }
        next = next.min(SPRITE_ATLAS_MAX_SIZE);
        if next > self.width {
            let hits = self.cache_hits;
            *self = Self::new(device, next);
            self.cache_hits = hits;
            (true, true)
        } else if had_entries {
            // 图集已达最大尺寸，清空旧驻留条目以便本帧重试打包
            self.packer.reset(self.width, self.height);
            (false, true)
        } else {
            (false, false)
        }
    }

    pub(crate) fn insert_and_upload(
        &mut self,
        queue: &wgpu::Queue,
        key: SpriteCacheKey,
        rgba_bytes: &[u8],
    ) -> Option<[f32; 4]> {
        if self.width < 4 || key.w + 2 > self.width || key.h + 2 > self.height {
            return None;
        }
        let (ax, ay) = self.packer.alloc(key.w, key.h)?;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: ax, y: ay, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            rgba_bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(key.w * 4),
                rows_per_image: Some(key.h),
            },
            wgpu::Extent3d {
                width: key.w,
                height: key.h,
                depth_or_array_layers: 1,
            },
        );
        let inv_w = 1.0 / (self.width as f32);
        let inv_h = 1.0 / (self.height as f32);
        let uv = [
            (ax as f32) * inv_w,
            (ay as f32) * inv_h,
            ((ax + key.w) as f32) * inv_w,
            ((ay + key.h) as f32) * inv_h,
        ];
        self.entries.insert(key, uv);
        Some(uv)
    }
}
