//! 硬件帧缓冲像素格式抽象：`PixelFormat`、`Rgb565`、`Xrgb8888` 与 `SpriteFormat`。

use crate::style::Color;

/// 贴图与图标掩码像素格式。
#[repr(u8)]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum SpriteFormat {
    /// 4-bit Alpha 抗锯齿掩码（每字节 2 像素）。
    A4 = 0,
    /// 8-bit Alpha 抗锯齿掩码（每字节 1 像素）。
    A8 = 1,
    /// 16-bit RGB565 彩色位图（小端序每像素 2 字节）。
    Rgb565 = 2,
    /// 32-bit RGBA8888 彩色带透明通道位图（每像素 4 字节 `[R, G, B, A]`）。
    Rgba8888 = 5,
}


/// 硬件帧缓冲像素格式抽象。
pub trait PixelFormat: Copy + Clone + Default + PartialEq + Eq + Send + Sync + 'static {
    /// 全零/纯黑默认像素常量（供 `const fn` 静态帧缓冲初始化使用）。
    const BLACK: Self;
    /// 该像素格式在渐变渲染时是否需要 4×4 Bayer 有序抖动（仅 `Rgb565` 为 `true`，32-bit 格式编译期零开销消除）。
    const NEEDS_DITHER: bool = false;

    /// 从标准 `ARGB8888` 颜色转换。
    fn from_color(c: Color) -> Self;
    /// 带像素坐标 `(x, y)` 的有序抖动颜色转换：16-bit `Rgb565` 使用 4×4 Bayer 矩阵消除渐变色带，
    /// 32-bit 像素格式默认编译期零开销直通 [`Self::from_color`]。
    #[inline(always)]
    fn from_color_dithered(c: Color, _x: i16, _y: i16) -> Self {
        Self::from_color(c)
    }
    /// 转换回不透明 `ARGB8888` 颜色。
    fn to_color(self) -> Color;
    /// 将前景色 `fg` 以 `coverage`（`0..=255`）覆盖率混合到当前背景像素上（纯整数四舍五入运算）。
    #[inline(always)]
    fn blend(self, fg: Color, coverage: u8) -> Self {
        let alpha = (((fg.a() as u32) * (coverage as u32) + 127) / 255) as u16;
        if alpha == 0 {
            return self;
        }
        if alpha >= 255 {
            return Self::from_color(fg);
        }
        let bg = self.to_color();
        let inv = 255 - alpha;
        let r = (((fg.r() as u16) * alpha + (bg.r() as u16) * inv + 127) / 255) as u8;
        let g = (((fg.g() as u16) * alpha + (bg.g() as u16) * inv + 127) / 255) as u8;
        let b = (((fg.b() as u16) * alpha + (bg.b() as u16) * inv + 127) / 255) as u8;
        Self::from_color(Color::rgb(r, g, b))
    }

    /// 将单一前景色 `fg` 以固定覆盖率 `coverage`（`0..=255`）批量混合到连续像素跨度 `dst`。
    /// 32-bit 格式在 x86_64/AArch64 下重写为 SIMD 向量化实现，零额外内存开销。
    #[inline]
    fn blend_solid_span(dst: &mut [Self], fg: Color, coverage: u8) {
        if dst.is_empty() || fg.a() == 0 || coverage == 0 {
            return;
        }
        let sa = (((fg.a() as u32) * (coverage as u32) + 127) / 255) as u8;
        if sa == 0 {
            return;
        }
        if sa == 255 {
            dst.fill(Self::from_color(Color::rgba(fg.r(), fg.g(), fg.b(), 255)));
            return;
        }
        for px in dst.iter_mut() {
            *px = px.blend(fg, coverage);
        }
    }

    /// 将 A8 覆盖率掩码切片 `mask` 与前景色 `fg` 批量混合到等长像素跨度 `dst`（字形与抗锯齿热路径）。
    #[inline]
    fn blend_alpha_mask_span(dst: &mut [Self], mask: &[u8], fg: Color) {
        let len = dst.len().min(mask.len());
        if len == 0 || fg.a() == 0 {
            return;
        }
        for i in 0..len {
            let cov = mask[i];
            if cov > 0 {
                dst[i] = dst[i].blend(fg, cov);
            }
        }
    }
}

/// 16 位 `RGB565` 像素格式（面向 STM32 SPI/FSMC/DMA2D 显示屏）。
#[repr(transparent)]
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub struct Rgb565(pub u16);

/// 4×4 Bayer 有序抖动阈值表（值域 `0..=15`，专供 `Rgb565` 渐变消除 5-6-5 量化色带）。
const BAYER_4X4: [u8; 16] = [
    0, 8, 2, 10,
    12, 4, 14, 6,
    3, 11, 1, 9,
    15, 7, 13, 5,
];

impl PixelFormat for Rgb565 {
    const BLACK: Self = Self(0);
    const NEEDS_DITHER: bool = true;

    #[inline(always)]
    fn from_color(c: Color) -> Self {
        let r = ((c.r() as u16) >> 3) & 0x1F;
        let g = ((c.g() as u16) >> 2) & 0x3F;
        let b = ((c.b() as u16) >> 3) & 0x1F;
        Self((r << 11) | (g << 5) | b)
    }

    #[inline(always)]
    fn from_color_dithered(c: Color, x: i16, y: i16) -> Self {
        // 无偏 4×4 Bayer 有序抖动：精确按 31/255（R/B）与 63/255（G）比例分配残余误差，
        // 避免简单 `>> 3` 截断带来的中性灰偏亮，同时保证纯黑（0）与纯白（255）100% 精确无噪点。
        let t_off = ((BAYER_4X4[(((y as usize) & 3) << 2) | ((x as usize) & 3)] as u16) << 4) + 8;
        let nr = (c.r() as u16) * 31 + t_off;
        let ng = (c.g() as u16) * 63 + t_off;
        let nb = (c.b() as u16) * 31 + t_off;
        let r = ((nr + (nr >> 8)) >> 8).min(31);
        let g = ((ng + (ng >> 8)) >> 8).min(63);
        let b = ((nb + (nb >> 8)) >> 8).min(31);
        Self((r << 11) | (g << 5) | b)
    }

    #[inline(always)]
    fn to_color(self) -> Color {
        let r5 = ((self.0 >> 11) & 0x1F) as u8;
        let g6 = ((self.0 >> 5) & 0x3F) as u8;
        let b5 = (self.0 & 0x1F) as u8;
        let r = (r5 << 3) | (r5 >> 2);
        let g = (g6 << 2) | (g6 >> 4);
        let b = (b5 << 3) | (b5 >> 2);
        Color::rgb(r, g, b)
    }

    /// 面向嵌入式 MCU 榨干级特化：32-bit 隔槽 SWAR 单乘法 RGB565 Alpha 混合（**0 次除法**、2 次 32-bit 乘法）。
    ///
    /// 将 16 位 RGB565 展开到 `0x07E0_F81F`（`00000_GGGGGG_00000_RRRRR_000000_BBBBB`），
    /// 三个通道间留有 ≥5 bit 隔离防进位间隙，量化 `a5 ∈ 0..=32` 后一次并行完成 R/G/B 三通道混合。
    #[inline(always)]
    fn blend(self, fg: Color, coverage: u8) -> Self {
        let fg_a = fg.a() as u32;
        if fg_a == 0 || coverage == 0 {
            return self;
        }
        let alpha = if fg_a == 255 {
            coverage as u32
        } else {
            (((fg_a * (coverage as u32)) + 128) * 257) >> 16
        };
        if alpha == 0 {
            return self;
        }
        let fg565 = Self::from_color(fg).0 as u32;
        let a5 = (alpha + 4) >> 3; // 0..=32
        if a5 >= 32 {
            return Self(fg565 as u16);
        }
        if a5 == 0 {
            return self;
        }
        let bg = self.0 as u32;
        let bg_sp = (bg | (bg << 16)) & 0x07E0_F81F;
        let fg_sp = (fg565 | (fg565 << 16)) & 0x07E0_F81F;
        let inv = 32 - a5;
        let res = ((bg_sp * inv + fg_sp * a5) >> 5) & 0x07E0_F81F;
        Self((res | (res >> 16)) as u16)
    }
}


/// 32 位 `XRGB8888` 像素格式（面向 Linux Wayland `wl_shm` 与桌面窗口）。
#[repr(transparent)]
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub struct Xrgb8888(pub u32);

impl PixelFormat for Xrgb8888 {
    const BLACK: Self = Self(0);

    #[inline(always)]
    fn from_color(c: Color) -> Self {
        Self(0xFF00_0000 | (c.0 & 0x00FF_FFFF))
    }

    #[inline(always)]
    fn to_color(self) -> Color {
        Color(0xFF00_0000 | (self.0 & 0x00FF_FFFF))
    }

    #[inline]
    fn blend_solid_span(dst: &mut [Self], fg: Color, coverage: u8) {
        let sa = (((fg.a() as u32) * (coverage as u32) + 127) / 255) as u16;
        if dst.is_empty() || sa == 0 {
            return;
        }
        if sa >= 255 {
            dst.fill(Self::from_color(fg));
            return;
        }
        // Xrgb8888 内存小端字节序为 [B, G, R, 0xFF]
        // SAFETY: Xrgb8888 为 #[repr(transparent)] u32。
        let raw = unsafe { core::slice::from_raw_parts_mut(dst.as_mut_ptr() as *mut u32, dst.len()) };
        blend_solid_u32_span(raw, [fg.b(), fg.g(), fg.r(), 255], sa, true);
    }

    #[inline]
    fn blend_alpha_mask_span(dst: &mut [Self], mask: &[u8], fg: Color) {
        let len = dst.len().min(mask.len());
        if len == 0 || fg.a() == 0 {
            return;
        }
        let raw = unsafe { core::slice::from_raw_parts_mut(dst.as_mut_ptr() as *mut u32, len) };
        blend_mask_u32_span(raw, &mask[..len], [fg.b(), fg.g(), fg.r(), 255], fg.a(), true);
    }
}

/// 32 位 `RGBA8888`（内存字节序 `[R, G, B, A]`，小端序 `0xAABBGGRR`）像素格式。
///
/// 原生适配 WebAssembly HTML5 `<canvas>` `ImageData`、Android `ANativeWindow` (`WINDOW_FORMAT_RGBA_8888`)
/// 以及 iOS CoreGraphics `CGBitmapContext` (`kCGImageAlphaPremultipliedLast`)，零通道转换开销。
#[repr(transparent)]
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub struct Rgba8888(pub u32);

impl Rgba8888 {
    /// 获取小端序 `[R, G, B, A]` 4 字节数组。
    #[inline(always)]
    pub const fn to_rgba_bytes(self) -> [u8; 4] {
        self.0.to_le_bytes()
    }
}

impl PixelFormat for Rgba8888 {
    const BLACK: Self = Self(0xFF00_0000);

    #[inline(always)]
    fn from_color(c: Color) -> Self {
        let r = c.r() as u32;
        let g = (c.g() as u32) << 8;
        let b = (c.b() as u32) << 16;
        let a = (c.a() as u32) << 24;
        Self(a | b | g | r)
    }

    #[inline(always)]
    fn to_color(self) -> Color {
        let r = (self.0 & 0xFF) as u8;
        let g = ((self.0 >> 8) & 0xFF) as u8;
        let b = ((self.0 >> 16) & 0xFF) as u8;
        let a = ((self.0 >> 24) & 0xFF) as u8;
        Color::rgba(r, g, b, a)
    }

    #[inline(always)]
    fn blend(self, fg: Color, coverage: u8) -> Self {
        let sa = (((fg.a() as u32) * (coverage as u32) + 127) / 255) as u16;
        if sa == 0 {
            return self;
        }
        if sa >= 255 {
            return Self::from_color(Color::rgba(fg.r(), fg.g(), fg.b(), 255));
        }
        let bg = self.to_color();
        let da = bg.a() as u16;
        let inv = 255 - sa;
        let out_a = sa + ((da * inv + 127) / 255);
        let r = (((fg.r() as u16) * sa + (bg.r() as u16) * inv + 127) / 255) as u8;
        let g = (((fg.g() as u16) * sa + (bg.g() as u16) * inv + 127) / 255) as u8;
        let b = (((fg.b() as u16) * sa + (bg.b() as u16) * inv + 127) / 255) as u8;
        Self::from_color(Color::rgba(r, g, b, out_a.min(255) as u8))
    }

    #[inline]
    fn blend_solid_span(dst: &mut [Self], fg: Color, coverage: u8) {
        let sa = (((fg.a() as u32) * (coverage as u32) + 127) / 255) as u16;
        if dst.is_empty() || sa == 0 {
            return;
        }
        if sa >= 255 {
            dst.fill(Self::from_color(Color::rgba(fg.r(), fg.g(), fg.b(), 255)));
            return;
        }
        // Rgba8888 内存小端字节序为 [R, G, B, A]
        // SAFETY: Rgba8888 为 #[repr(transparent)] u32。
        let raw = unsafe { core::slice::from_raw_parts_mut(dst.as_mut_ptr() as *mut u32, dst.len()) };
        blend_solid_u32_span(raw, [fg.r(), fg.g(), fg.b(), 255], sa, false);
    }

    #[inline]
    fn blend_alpha_mask_span(dst: &mut [Self], mask: &[u8], fg: Color) {
        let len = dst.len().min(mask.len());
        if len == 0 || fg.a() == 0 {
            return;
        }
        let raw = unsafe { core::slice::from_raw_parts_mut(dst.as_mut_ptr() as *mut u32, len) };
        blend_mask_u32_span(raw, &mask[..len], [fg.r(), fg.g(), fg.b(), 255], fg.a(), false);
    }
}

/// 零除法精确 `÷255` 近似：`((x + 128) + ((x + 128) >> 8)) >> 8`，在 `0..=65025` 全域与 `(x + 127) / 255` 100% 逐位等价。
#[inline(always)]
fn div255_u16(x: u16) -> u8 {
    let t = x + 128;
    ((t + (t >> 8)) >> 8) as u8
}

#[inline]
fn blend_solid_u32_scalar(dst: &mut [u32], fg_lanes: [u8; 4], sa: u16, opaque_alpha: bool) {
    let inv = 255 - sa;
    let f0 = fg_lanes[0] as u16 * sa;
    let f1 = fg_lanes[1] as u16 * sa;
    let f2 = fg_lanes[2] as u16 * sa;
    let f3 = 255u16 * sa;
    for px in dst.iter_mut() {
        let b = px.to_le_bytes();
        let o0 = div255_u16(f0 + b[0] as u16 * inv);
        let o1 = div255_u16(f1 + b[1] as u16 * inv);
        let o2 = div255_u16(f2 + b[2] as u16 * inv);
        let o3 = if opaque_alpha {
            255
        } else {
            div255_u16(f3 + b[3] as u16 * inv)
        };
        *px = u32::from_le_bytes([o0, o1, o2, o3]);
    }
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn cpu_has_avx2() -> bool {
    #[cfg(target_feature = "avx2")]
    {
        true
    }
    #[cfg(not(target_feature = "avx2"))]
    {
        std::is_x86_feature_detected!("avx2")
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[inline(always)]
fn cpu_has_sse2() -> bool {
    #[cfg(target_feature = "sse2")]
    {
        true
    }
    #[cfg(not(target_feature = "sse2"))]
    {
        std::is_x86_feature_detected!("sse2")
    }
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn cpu_has_neon() -> bool {
    #[cfg(target_feature = "neon")]
    {
        true
    }
    #[cfg(not(target_feature = "neon"))]
    {
        std::arch::is_aarch64_feature_detected!("neon")
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "sse2")]
unsafe fn blend_solid_u32_sse2(dst: &mut [u32], fg_lanes: [u8; 4], sa: u16, opaque_alpha: bool) {
    #[cfg(target_arch = "x86")]
    use core::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64::*;

    let inv = (255 - sa) as i16;
    let v_inv = _mm_set1_epi16(inv);
    let v_zero = _mm_setzero_si128();
    let v_fg = _mm_setr_epi16(
        (fg_lanes[0] as u16 * sa + 128) as i16,
        (fg_lanes[1] as u16 * sa + 128) as i16,
        (fg_lanes[2] as u16 * sa + 128) as i16,
        (255u16 * sa + 128) as i16,
        (fg_lanes[0] as u16 * sa + 128) as i16,
        (fg_lanes[1] as u16 * sa + 128) as i16,
        (fg_lanes[2] as u16 * sa + 128) as i16,
        (255u16 * sa + 128) as i16,
    );
    let v_alpha_mask = _mm_set1_epi32(0xFF00_0000u32 as i32);

    let mut ptr = dst.as_mut_ptr();
    let mut rem = dst.len();
    while rem >= 4 {
        let bg = unsafe { _mm_loadu_si128(ptr as *const __m128i) };
        let lo = _mm_unpacklo_epi8(bg, v_zero);
        let hi = _mm_unpackhi_epi8(bg, v_zero);

        let t_lo = _mm_add_epi16(_mm_mullo_epi16(lo, v_inv), v_fg);
        let t_hi = _mm_add_epi16(_mm_mullo_epi16(hi, v_inv), v_fg);

        let r_lo = _mm_srli_epi16(_mm_add_epi16(t_lo, _mm_srli_epi16(t_lo, 8)), 8);
        let r_hi = _mm_srli_epi16(_mm_add_epi16(t_hi, _mm_srli_epi16(t_hi, 8)), 8);

        let mut packed = _mm_packus_epi16(r_lo, r_hi);
        if opaque_alpha {
            packed = _mm_or_si128(packed, v_alpha_mask);
        }
        unsafe { _mm_storeu_si128(ptr as *mut __m128i, packed) };
        ptr = unsafe { ptr.add(4) };
        rem -= 4;
    }
    if rem > 0 {
        let tail = unsafe { core::slice::from_raw_parts_mut(ptr, rem) };
        blend_solid_u32_scalar(tail, fg_lanes, sa, opaque_alpha);
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn blend_solid_u32_avx2(dst: &mut [u32], fg_lanes: [u8; 4], sa: u16, opaque_alpha: bool) {
    use core::arch::x86_64::*;

    let inv = (255 - sa) as i16;
    let v_inv = _mm256_set1_epi16(inv);
    let v_zero = _mm256_setzero_si256();
    let v_fg = _mm256_setr_epi16(
        (fg_lanes[0] as u16 * sa + 128) as i16,
        (fg_lanes[1] as u16 * sa + 128) as i16,
        (fg_lanes[2] as u16 * sa + 128) as i16,
        (255u16 * sa + 128) as i16,
        (fg_lanes[0] as u16 * sa + 128) as i16,
        (fg_lanes[1] as u16 * sa + 128) as i16,
        (fg_lanes[2] as u16 * sa + 128) as i16,
        (255u16 * sa + 128) as i16,
        (fg_lanes[0] as u16 * sa + 128) as i16,
        (fg_lanes[1] as u16 * sa + 128) as i16,
        (fg_lanes[2] as u16 * sa + 128) as i16,
        (255u16 * sa + 128) as i16,
        (fg_lanes[0] as u16 * sa + 128) as i16,
        (fg_lanes[1] as u16 * sa + 128) as i16,
        (fg_lanes[2] as u16 * sa + 128) as i16,
        (255u16 * sa + 128) as i16,
    );
    let v_alpha_mask = _mm256_set1_epi32(0xFF00_0000u32 as i32);

    let mut ptr = dst.as_mut_ptr();
    let mut rem = dst.len();
    while rem >= 8 {
        let bg = unsafe { _mm256_loadu_si256(ptr as *const __m256i) };
        let lo = _mm256_unpacklo_epi8(bg, v_zero);
        let hi = _mm256_unpackhi_epi8(bg, v_zero);

        let t_lo = _mm256_add_epi16(_mm256_mullo_epi16(lo, v_inv), v_fg);
        let t_hi = _mm256_add_epi16(_mm256_mullo_epi16(hi, v_inv), v_fg);

        let r_lo = _mm256_srli_epi16(_mm256_add_epi16(t_lo, _mm256_srli_epi16(t_lo, 8)), 8);
        let r_hi = _mm256_srli_epi16(_mm256_add_epi16(t_hi, _mm256_srli_epi16(t_hi, 8)), 8);

        let mut packed = _mm256_packus_epi16(r_lo, r_hi);
        if opaque_alpha {
            packed = _mm256_or_si256(packed, v_alpha_mask);
        }
        unsafe { _mm256_storeu_si256(ptr as *mut __m256i, packed) };
        ptr = unsafe { ptr.add(8) };
        rem -= 8;
    }
    if rem >= 4 {
        let tail = unsafe { core::slice::from_raw_parts_mut(ptr, rem) };
        // SAFETY: AVX2 为 SSE2 的超集。
        unsafe { blend_solid_u32_sse2(tail, fg_lanes, sa, opaque_alpha) };
    } else if rem > 0 {
        let tail = unsafe { core::slice::from_raw_parts_mut(ptr, rem) };
        blend_solid_u32_scalar(tail, fg_lanes, sa, opaque_alpha);
    }
}

#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
unsafe fn blend_solid_u32_neon(dst: &mut [u32], fg_lanes: [u8; 4], sa: u16, opaque_alpha: bool) {
    use core::arch::aarch64::*;

    let v_inv = vdupq_n_u16(255 - sa);
    let fg_arr: [u16; 8] = [
        fg_lanes[0] as u16 * sa + 128,
        fg_lanes[1] as u16 * sa + 128,
        fg_lanes[2] as u16 * sa + 128,
        255u16 * sa + 128,
        fg_lanes[0] as u16 * sa + 128,
        fg_lanes[1] as u16 * sa + 128,
        fg_lanes[2] as u16 * sa + 128,
        255u16 * sa + 128,
    ];
    let v_fg = unsafe { vld1q_u16(fg_arr.as_ptr()) };
    let alpha_arr: [u8; 16] = [
        0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255,
    ];
    let v_alpha_mask = unsafe { vld1q_u8(alpha_arr.as_ptr()) };

    let mut ptr = dst.as_mut_ptr();
    let mut rem = dst.len();
    while rem >= 4 {
        let bg = unsafe { vld1q_u8(ptr as *const u8) };
        let lo = vmovl_u8(vget_low_u8(bg));
        let hi = vmovl_u8(vget_high_u8(bg));

        let t_lo = vmlaq_u16(v_fg, lo, v_inv);
        let t_hi = vmlaq_u16(v_fg, hi, v_inv);

        let r_lo = vshrq_n_u16::<8>(vaddq_u16(t_lo, vshrq_n_u16::<8>(t_lo)));
        let r_hi = vshrq_n_u16::<8>(vaddq_u16(t_hi, vshrq_n_u16::<8>(t_hi)));

        let mut packed = vcombine_u8(vmovn_u16(r_lo), vmovn_u16(r_hi));
        if opaque_alpha {
            packed = vorrq_u8(packed, v_alpha_mask);
        }
        unsafe { vst1q_u8(ptr as *mut u8, packed) };
        ptr = unsafe { ptr.add(4) };
        rem -= 4;
    }
    if rem > 0 {
        let tail = unsafe { core::slice::from_raw_parts_mut(ptr, rem) };
        blend_solid_u32_scalar(tail, fg_lanes, sa, opaque_alpha);
    }
}

/// 多级自适应 SIMD 混合派发：
/// - `x86_64`: `AVX2 (8px) → SSE2 (4px) → Scalar (1px)`（无 AVX2 老 CPU 自动安全回退至 SSE2，绝不触发非法指令）
/// - `x86`: `SSE2 (4px，运行期 CPUID 检测) → Scalar (1px)`
/// - `aarch64`: `NEON (4px，编译期/运行期检测) → Scalar (1px)`
/// - 其它架构（ARM Cortex-M / RISC-V / WASM 等）及短 span：100% 标量安全路径
#[inline]
fn blend_solid_u32_span(dst: &mut [u32], fg_lanes: [u8; 4], sa: u16, opaque_alpha: bool) {
    #[cfg(target_arch = "x86_64")]
    if dst.len() >= 8 && cpu_has_avx2() {
        // SAFETY: 已在编译期或运行期检测 AVX2 支持。
        unsafe { blend_solid_u32_avx2(dst, fg_lanes, sa, opaque_alpha) };
        return;
    }
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    if dst.len() >= 4 && cpu_has_sse2() {
        // SAFETY: 已在编译期或运行期检测 SSE2 支持。
        unsafe { blend_solid_u32_sse2(dst, fg_lanes, sa, opaque_alpha) };
        return;
    }
    #[cfg(target_arch = "aarch64")]
    if dst.len() >= 4 && cpu_has_neon() {
        // SAFETY: 已在编译期或运行期检测 NEON 支持。
        unsafe { blend_solid_u32_neon(dst, fg_lanes, sa, opaque_alpha) };
        return;
    }
    blend_solid_u32_scalar(dst, fg_lanes, sa, opaque_alpha);
}

#[inline]
fn blend_mask_u32_scalar(
    dst: &mut [u32],
    mask: &[u8],
    fg_lanes: [u8; 4],
    fg_a: u8,
    opaque_alpha: bool,
) {
    if fg_a == 0 {
        return;
    }
    let fg_a_u16 = fg_a as u16;
    let f0_u16 = fg_lanes[0] as u16;
    let f1_u16 = fg_lanes[1] as u16;
    let f2_u16 = fg_lanes[2] as u16;
    let n = dst.len().min(mask.len());
    let mut i = 0usize;
    while i < n {
        // 纯标量全平台 8 字节全零透明空白快跳（零 SIMD 依赖，适用于所有 CPU / MCU）
        if i + 8 <= n {
            let chunk: [u8; 8] = [
                mask[i],
                mask[i + 1],
                mask[i + 2],
                mask[i + 3],
                mask[i + 4],
                mask[i + 5],
                mask[i + 6],
                mask[i + 7],
            ];
            if u64::from_ne_bytes(chunk) == 0 {
                i += 8;
                continue;
            }
        }
        let cov = mask[i];
        if cov == 0 {
            i += 1;
            continue;
        }
        let sa = if fg_a == 255 {
            cov as u16
        } else {
            div255_u16(fg_a_u16 * cov as u16) as u16
        };
        if sa == 0 {
            i += 1;
            continue;
        }
        if sa >= 255 {
            dst[i] = u32::from_le_bytes([fg_lanes[0], fg_lanes[1], fg_lanes[2], 255]);
            i += 1;
            continue;
        }
        let inv = 255 - sa;
        let b = dst[i].to_le_bytes();
        let o0 = div255_u16(f0_u16 * sa + b[0] as u16 * inv);
        let o1 = div255_u16(f1_u16 * sa + b[1] as u16 * inv);
        let o2 = div255_u16(f2_u16 * sa + b[2] as u16 * inv);
        let o3 = if opaque_alpha {
            255
        } else {
            div255_u16(255u16 * sa + b[3] as u16 * inv)
        };
        dst[i] = u32::from_le_bytes([o0, o1, o2, o3]);
        i += 1;
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "sse2")]
unsafe fn blend_mask_u32_sse2(
    dst: &mut [u32],
    mask: &[u8],
    fg_lanes: [u8; 4],
    fg_a: u8,
    opaque_alpha: bool,
) {
    #[cfg(target_arch = "x86")]
    use core::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64::*;

    let v_zero = _mm_setzero_si128();
    let v_255 = _mm_set1_epi16(255);
    let v_128 = _mm_set1_epi16(128);
    let v_fg_a = _mm_set1_epi16(fg_a as i16);
    let v_fg_rgba = _mm_setr_epi16(
        fg_lanes[0] as i16,
        fg_lanes[1] as i16,
        fg_lanes[2] as i16,
        255,
        fg_lanes[0] as i16,
        fg_lanes[1] as i16,
        fg_lanes[2] as i16,
        255,
    );
    let v_alpha_mask = _mm_set1_epi32(0xFF00_0000u32 as i32);

    let mut i = 0usize;
    let n = dst.len().min(mask.len());
    while i + 4 <= n {
        let m4 = unsafe { (mask.as_ptr().add(i) as *const u32).read_unaligned() };
        if m4 == 0 {
            i += 4;
            continue;
        }
        let cov_lo = _mm_setr_epi16(
            mask[i] as i16,
            mask[i] as i16,
            mask[i] as i16,
            mask[i] as i16,
            mask[i + 1] as i16,
            mask[i + 1] as i16,
            mask[i + 1] as i16,
            mask[i + 1] as i16,
        );
        let cov_hi = _mm_setr_epi16(
            mask[i + 2] as i16,
            mask[i + 2] as i16,
            mask[i + 2] as i16,
            mask[i + 2] as i16,
            mask[i + 3] as i16,
            mask[i + 3] as i16,
            mask[i + 3] as i16,
            mask[i + 3] as i16,
        );
        let (sa_lo, sa_hi) = if fg_a == 255 {
            (cov_lo, cov_hi)
        } else {
            let t0 = _mm_add_epi16(_mm_mullo_epi16(cov_lo, v_fg_a), v_128);
            let t1 = _mm_add_epi16(_mm_mullo_epi16(cov_hi, v_fg_a), v_128);
            (
                _mm_srli_epi16(_mm_add_epi16(t0, _mm_srli_epi16(t0, 8)), 8),
                _mm_srli_epi16(_mm_add_epi16(t1, _mm_srli_epi16(t1, 8)), 8),
            )
        };
        let inv_lo = _mm_sub_epi16(v_255, sa_lo);
        let inv_hi = _mm_sub_epi16(v_255, sa_hi);

        let bg = unsafe { _mm_loadu_si128(dst.as_ptr().add(i) as *const __m128i) };
        let bg_lo = _mm_unpacklo_epi8(bg, v_zero);
        let bg_hi = _mm_unpackhi_epi8(bg, v_zero);

        let sum_lo = _mm_add_epi16(
            _mm_add_epi16(
                _mm_mullo_epi16(v_fg_rgba, sa_lo),
                _mm_mullo_epi16(bg_lo, inv_lo),
            ),
            v_128,
        );
        let sum_hi = _mm_add_epi16(
            _mm_add_epi16(
                _mm_mullo_epi16(v_fg_rgba, sa_hi),
                _mm_mullo_epi16(bg_hi, inv_hi),
            ),
            v_128,
        );
        let r_lo = _mm_srli_epi16(_mm_add_epi16(sum_lo, _mm_srli_epi16(sum_lo, 8)), 8);
        let r_hi = _mm_srli_epi16(_mm_add_epi16(sum_hi, _mm_srli_epi16(sum_hi, 8)), 8);

        let mut packed = _mm_packus_epi16(r_lo, r_hi);
        if opaque_alpha {
            packed = _mm_or_si128(packed, v_alpha_mask);
        }
        unsafe { _mm_storeu_si128(dst.as_mut_ptr().add(i) as *mut __m128i, packed) };
        i += 4;
    }
    if i < n {
        blend_mask_u32_scalar(&mut dst[i..n], &mask[i..n], fg_lanes, fg_a, opaque_alpha);
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn blend_mask_u32_avx2(
    dst: &mut [u32],
    mask: &[u8],
    fg_lanes: [u8; 4],
    fg_a: u8,
    opaque_alpha: bool,
) {
    use core::arch::x86_64::*;

    let v_zero = _mm256_setzero_si256();
    let v_255 = _mm256_set1_epi16(255);
    let v_128 = _mm256_set1_epi16(128);
    let v_fg_a = _mm256_set1_epi16(fg_a as i16);
    let v_fg_rgba = _mm256_setr_epi16(
        fg_lanes[0] as i16,
        fg_lanes[1] as i16,
        fg_lanes[2] as i16,
        255,
        fg_lanes[0] as i16,
        fg_lanes[1] as i16,
        fg_lanes[2] as i16,
        255,
        fg_lanes[0] as i16,
        fg_lanes[1] as i16,
        fg_lanes[2] as i16,
        255,
        fg_lanes[0] as i16,
        fg_lanes[1] as i16,
        fg_lanes[2] as i16,
        255,
    );
    let v_alpha_mask = _mm256_set1_epi32(0xFF00_0000u32 as i32);

    let mut i = 0usize;
    let n = dst.len().min(mask.len());
    while i + 8 <= n {
        // 一次探测 8 字节掩码：全透明空白区单周期整块跳过
        let m8 = unsafe { (mask.as_ptr().add(i) as *const u64).read_unaligned() };
        if m8 == 0 {
            i += 8;
            continue;
        }
        // `unpacklo_epi8` 处理 lane0:[p0,p1] + lane1:[p4,p5]，`unpackhi_epi8` 处理 lane0:[p2,p3] + lane1:[p6,p7]
        let cov_lo = _mm256_setr_epi16(
            mask[i] as i16, mask[i] as i16, mask[i] as i16, mask[i] as i16,
            mask[i + 1] as i16, mask[i + 1] as i16, mask[i + 1] as i16, mask[i + 1] as i16,
            mask[i + 4] as i16, mask[i + 4] as i16, mask[i + 4] as i16, mask[i + 4] as i16,
            mask[i + 5] as i16, mask[i + 5] as i16, mask[i + 5] as i16, mask[i + 5] as i16,
        );
        let cov_hi = _mm256_setr_epi16(
            mask[i + 2] as i16, mask[i + 2] as i16, mask[i + 2] as i16, mask[i + 2] as i16,
            mask[i + 3] as i16, mask[i + 3] as i16, mask[i + 3] as i16, mask[i + 3] as i16,
            mask[i + 6] as i16, mask[i + 6] as i16, mask[i + 6] as i16, mask[i + 6] as i16,
            mask[i + 7] as i16, mask[i + 7] as i16, mask[i + 7] as i16, mask[i + 7] as i16,
        );
        let (sa_lo, sa_hi) = if fg_a == 255 {
            (cov_lo, cov_hi)
        } else {
            let t0 = _mm256_add_epi16(_mm256_mullo_epi16(cov_lo, v_fg_a), v_128);
            let t1 = _mm256_add_epi16(_mm256_mullo_epi16(cov_hi, v_fg_a), v_128);
            (
                _mm256_srli_epi16(_mm256_add_epi16(t0, _mm256_srli_epi16(t0, 8)), 8),
                _mm256_srli_epi16(_mm256_add_epi16(t1, _mm256_srli_epi16(t1, 8)), 8),
            )
        };
        let inv_lo = _mm256_sub_epi16(v_255, sa_lo);
        let inv_hi = _mm256_sub_epi16(v_255, sa_hi);

        let bg = unsafe { _mm256_loadu_si256(dst.as_ptr().add(i) as *const __m256i) };
        let bg_lo = _mm256_unpacklo_epi8(bg, v_zero);
        let bg_hi = _mm256_unpackhi_epi8(bg, v_zero);

        let sum_lo = _mm256_add_epi16(
            _mm256_add_epi16(
                _mm256_mullo_epi16(v_fg_rgba, sa_lo),
                _mm256_mullo_epi16(bg_lo, inv_lo),
            ),
            v_128,
        );
        let sum_hi = _mm256_add_epi16(
            _mm256_add_epi16(
                _mm256_mullo_epi16(v_fg_rgba, sa_hi),
                _mm256_mullo_epi16(bg_hi, inv_hi),
            ),
            v_128,
        );
        let r_lo = _mm256_srli_epi16(_mm256_add_epi16(sum_lo, _mm256_srli_epi16(sum_lo, 8)), 8);
        let r_hi = _mm256_srli_epi16(_mm256_add_epi16(sum_hi, _mm256_srli_epi16(sum_hi, 8)), 8);

        let mut packed = _mm256_packus_epi16(r_lo, r_hi);
        if opaque_alpha {
            packed = _mm256_or_si256(packed, v_alpha_mask);
        }
        unsafe { _mm256_storeu_si256(dst.as_mut_ptr().add(i) as *mut __m256i, packed) };
        i += 8;
    }
    if i + 4 <= n {
        // SAFETY: AVX2 为 SSE2 的超集。
        unsafe { blend_mask_u32_sse2(&mut dst[i..n], &mask[i..n], fg_lanes, fg_a, opaque_alpha) };
    } else if i < n {
        blend_mask_u32_scalar(&mut dst[i..n], &mask[i..n], fg_lanes, fg_a, opaque_alpha);
    }
}

#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
unsafe fn blend_mask_u32_neon(
    dst: &mut [u32],
    mask: &[u8],
    fg_lanes: [u8; 4],
    fg_a: u8,
    opaque_alpha: bool,
) {
    use core::arch::aarch64::*;

    let v_255 = vdupq_n_u16(255);
    let v_128 = vdupq_n_u16(128);
    let v_fg_a = vdupq_n_u16(fg_a as u16);
    let fg_arr: [u16; 8] = [
        fg_lanes[0] as u16,
        fg_lanes[1] as u16,
        fg_lanes[2] as u16,
        255,
        fg_lanes[0] as u16,
        fg_lanes[1] as u16,
        fg_lanes[2] as u16,
        255,
    ];
    let v_fg_rgba = unsafe { vld1q_u16(fg_arr.as_ptr()) };
    let alpha_arr: [u8; 16] = [
        0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255,
    ];
    let v_alpha_mask = unsafe { vld1q_u8(alpha_arr.as_ptr()) };

    let mut i = 0usize;
    let n = dst.len().min(mask.len());
    while i + 4 <= n {
        let m4 = unsafe { (mask.as_ptr().add(i) as *const u32).read_unaligned() };
        if m4 == 0 {
            i += 4;
            continue;
        }
        let cov_lo_arr: [u16; 8] = [
            mask[i] as u16,
            mask[i] as u16,
            mask[i] as u16,
            mask[i] as u16,
            mask[i + 1] as u16,
            mask[i + 1] as u16,
            mask[i + 1] as u16,
            mask[i + 1] as u16,
        ];
        let cov_hi_arr: [u16; 8] = [
            mask[i + 2] as u16,
            mask[i + 2] as u16,
            mask[i + 2] as u16,
            mask[i + 2] as u16,
            mask[i + 3] as u16,
            mask[i + 3] as u16,
            mask[i + 3] as u16,
            mask[i + 3] as u16,
        ];
        let cov_lo = unsafe { vld1q_u16(cov_lo_arr.as_ptr()) };
        let cov_hi = unsafe { vld1q_u16(cov_hi_arr.as_ptr()) };
        let (sa_lo, sa_hi) = if fg_a == 255 {
            (cov_lo, cov_hi)
        } else {
            let t0 = vmlaq_u16(v_128, cov_lo, v_fg_a);
            let t1 = vmlaq_u16(v_128, cov_hi, v_fg_a);
            (
                vshrq_n_u16::<8>(vaddq_u16(t0, vshrq_n_u16::<8>(t0))),
                vshrq_n_u16::<8>(vaddq_u16(t1, vshrq_n_u16::<8>(t1))),
            )
        };
        let inv_lo = vsubq_u16(v_255, sa_lo);
        let inv_hi = vsubq_u16(v_255, sa_hi);

        let bg = unsafe { vld1q_u8(dst.as_ptr().add(i) as *const u8) };
        let bg_lo = vmovl_u8(vget_low_u8(bg));
        let bg_hi = vmovl_u8(vget_high_u8(bg));

        let sum_lo = vmlaq_u16(vmlaq_u16(v_128, v_fg_rgba, sa_lo), bg_lo, inv_lo);
        let sum_hi = vmlaq_u16(vmlaq_u16(v_128, v_fg_rgba, sa_hi), bg_hi, inv_hi);

        let r_lo = vshrq_n_u16::<8>(vaddq_u16(sum_lo, vshrq_n_u16::<8>(sum_lo)));
        let r_hi = vshrq_n_u16::<8>(vaddq_u16(sum_hi, vshrq_n_u16::<8>(sum_hi)));

        let mut packed = vcombine_u8(vmovn_u16(r_lo), vmovn_u16(r_hi));
        if opaque_alpha {
            packed = vorrq_u8(packed, v_alpha_mask);
        }
        unsafe { vst1q_u8(dst.as_mut_ptr().add(i) as *mut u8, packed) };
        i += 4;
    }
    if i < n {
        blend_mask_u32_scalar(&mut dst[i..n], &mask[i..n], fg_lanes, fg_a, opaque_alpha);
    }
}

/// 多级自适应 SIMD 掩码混合派发：
/// - `x86_64`: `AVX2 (8px) → SSE2 (4px) → Scalar (1px)`
/// - `x86`: `SSE2 (4px，运行期 CPUID 检测) → Scalar (1px)`
/// - `aarch64`: `NEON (4px，编译期/运行期检测) → Scalar (1px)`
/// - 其它架构（ARM Cortex-M / RISC-V / WASM 等）及短 span：100% 标量安全路径
#[inline]
fn blend_mask_u32_span(
    dst: &mut [u32],
    mask: &[u8],
    fg_lanes: [u8; 4],
    fg_a: u8,
    opaque_alpha: bool,
) {
    let n = dst.len().min(mask.len());
    if fg_a == 0 || n == 0 {
        return;
    }
    let dst = &mut dst[..n];
    let mask = &mask[..n];
    #[cfg(target_arch = "x86_64")]
    if n >= 8 && cpu_has_avx2() {
        // SAFETY: 已在编译期或运行期检测 AVX2 支持。
        unsafe { blend_mask_u32_avx2(dst, mask, fg_lanes, fg_a, opaque_alpha) };
        return;
    }
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    if n >= 4 && cpu_has_sse2() {
        // SAFETY: 已在编译期或运行期检测 SSE2 支持。
        unsafe { blend_mask_u32_sse2(dst, mask, fg_lanes, fg_a, opaque_alpha) };
        return;
    }
    #[cfg(target_arch = "aarch64")]
    if n >= 4 && cpu_has_neon() {
        // SAFETY: 已在编译期或运行期检测 NEON 支持。
        unsafe { blend_mask_u32_neon(dst, mask, fg_lanes, fg_a, opaque_alpha) };
        return;
    }
    blend_mask_u32_scalar(dst, mask, fg_lanes, fg_a, opaque_alpha);
}

#[cfg(all(test, feature = "std"))]
mod simd_fallback_tests {
    use super::*;

    #[test]
    fn test_all_simd_tiers_and_scalar_fallback_match_bit_exact() {
        let lens = [0usize, 1, 2, 3, 4, 5, 7, 8, 9, 15, 16, 17, 31, 32, 33, 63, 64, 67];
        let fg_lanes = [0x3Au8, 0x82, 0xF6, 0xFF];
        let alphas = [0u8, 1, 64, 128, 197, 254, 255];

        for &len in &lens {
            let base: std::vec::Vec<u32> = (0..len)
                .map(|i| {
                    u32::from_le_bytes([
                        ((i * 37 + 11) & 0xFF) as u8,
                        ((i * 53 + 29) & 0xFF) as u8,
                        ((i * 97 + 7) & 0xFF) as u8,
                        ((i * 19 + 180) & 0xFF) as u8,
                    ])
                })
                .collect();
            let mask: std::vec::Vec<u8> = (0..len)
                .map(|i| match i % 11 {
                    0..=3 => 0,
                    4 => 1,
                    5 => 64,
                    6 => 128,
                    7 => 191,
                    8 => 254,
                    _ => 255,
                })
                .collect();

            for &opaque_alpha in &[false, true] {
                let src_base: std::vec::Vec<u32> = if opaque_alpha {
                    // Xrgb8888 像素高位字节恒为 0xFF
                    base.iter().map(|&px| px | 0xFF00_0000).collect()
                } else {
                    base.clone()
                };
                for &sa in &alphas {
                    // 1. 标量参考结果
                    let mut ref_solid = src_base.clone();
                    if sa > 0 {
                        blend_solid_u32_scalar(&mut ref_solid, fg_lanes, sa as u16, opaque_alpha);
                    }
                    let mut ref_mask = src_base.clone();
                    blend_mask_u32_scalar(&mut ref_mask, &mask, fg_lanes, sa, opaque_alpha);

                    // 2. 动态派发入口（覆盖当前 CPU 最优路径）
                    let mut dyn_solid = src_base.clone();
                    if sa > 0 {
                        blend_solid_u32_span(&mut dyn_solid, fg_lanes, sa as u16, opaque_alpha);
                    }
                    assert_eq!(
                        dyn_solid, ref_solid,
                        "dispatch solid mismatch len={len} sa={sa} opaque={opaque_alpha}"
                    );
                    let mut dyn_mask = src_base.clone();
                    blend_mask_u32_span(&mut dyn_mask, &mask, fg_lanes, sa, opaque_alpha);
                    assert_eq!(
                        dyn_mask, ref_mask,
                        "dispatch mask mismatch len={len} sa={sa} opaque={opaque_alpha}"
                    );

                    // 3. 强制独立验证 SSE2 中间回退层（即便本机支持 AVX2 也必须单测 SSE2！）
                    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                    if cpu_has_sse2() {
                        let mut sse_solid = src_base.clone();
                        if sa > 0 {
                            unsafe {
                                blend_solid_u32_sse2(
                                    &mut sse_solid,
                                    fg_lanes,
                                    sa as u16,
                                    opaque_alpha,
                                );
                            }
                        }
                        assert_eq!(
                            sse_solid, ref_solid,
                            "SSE2 solid mismatch len={len} sa={sa} opaque={opaque_alpha}"
                        );
                        let mut sse_mask = src_base.clone();
                        if sa > 0 {
                            unsafe {
                                blend_mask_u32_sse2(
                                    &mut sse_mask,
                                    &mask,
                                    fg_lanes,
                                    sa,
                                    opaque_alpha,
                                );
                            }
                        }
                        assert_eq!(
                            sse_mask, ref_mask,
                            "SSE2 mask mismatch len={len} sa={sa} opaque={opaque_alpha}"
                        );
                    }

                    // 4. 强制独立验证 AVX2 层
                    #[cfg(target_arch = "x86_64")]
                    if cpu_has_avx2() {
                        let mut avx_solid = src_base.clone();
                        if sa > 0 {
                            unsafe {
                                blend_solid_u32_avx2(
                                    &mut avx_solid,
                                    fg_lanes,
                                    sa as u16,
                                    opaque_alpha,
                                );
                            }
                        }
                        assert_eq!(
                            avx_solid, ref_solid,
                            "AVX2 solid mismatch len={len} sa={sa} opaque={opaque_alpha}"
                        );
                        let mut avx_mask = src_base.clone();
                        if sa > 0 {
                            unsafe {
                                blend_mask_u32_avx2(
                                    &mut avx_mask,
                                    &mask,
                                    fg_lanes,
                                    sa,
                                    opaque_alpha,
                                );
                            }
                        }
                        assert_eq!(
                            avx_mask, ref_mask,
                            "AVX2 mask mismatch len={len} sa={sa} opaque={opaque_alpha}"
                        );
                    }

                    // 5. 强制独立验证 AArch64 NEON 层
                    #[cfg(target_arch = "aarch64")]
                    if cpu_has_neon() {
                        let mut neon_solid = src_base.clone();
                        if sa > 0 {
                            unsafe {
                                blend_solid_u32_neon(
                                    &mut neon_solid,
                                    fg_lanes,
                                    sa as u16,
                                    opaque_alpha,
                                );
                            }
                        }
                        assert_eq!(
                            neon_solid, ref_solid,
                            "NEON solid mismatch len={len} sa={sa} opaque={opaque_alpha}"
                        );
                        let mut neon_mask = src_base.clone();
                        if sa > 0 {
                            unsafe {
                                blend_mask_u32_neon(
                                    &mut neon_mask,
                                    &mask,
                                    fg_lanes,
                                    sa,
                                    opaque_alpha,
                                );
                            }
                        }
                        assert_eq!(
                            neon_mask, ref_mask,
                            "NEON mask mismatch len={len} sa={sa} opaque={opaque_alpha}"
                        );
                    }
                }
            }
        }
    }
}
