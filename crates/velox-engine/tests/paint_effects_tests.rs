//! 完整渐变（Linear/Radial/Conic + Pad/Repeat/Reflect + sRGB/LinearRgb/OKLab）、
//! 四角独立圆角、27 种 Porter-Duff/W3C 混合模式、组级隔离透明度、模糊/ColorMatrix/DropShadow 滤镜、
//! 实时毛玻璃（`backdrop-filter` / Acrylic）、2D 仿射变换、SVG Path 裁剪遮罩与 GPU/软件双后端一致性测试。

use velox_engine::motion::{DrawOp, DrawOpSnapshot};
use velox_engine::paint::{BlendMode, ColorStop, CornerRadii, ExtendMode, GradientSpace, Paint};
use velox_engine::prelude::*;
use velox_engine::solver::{solve_and_flatten, HitRegion};

fn render_to_rgba<'a, const N: usize>(
    root: &'a Element<'a>,
    cx: &'a FrameScope,
    w: i16,
    h: i16,
) -> [Rgba8888; N] {
    let vp = Region::new(0, 0, w, h);
    let mut motion = MotionCache::new();
    let mut ops: SmallVec<DrawOp<'_>, 64> = SmallVec::new();
    let mut hits: SmallVec<HitRegion<'_>, 64> = SmallVec::new();
    solve_and_flatten(cx.arena(), root, vp, &mut motion, &mut ops, &mut hits);
    let mut buf = [Rgba8888(0); N];
    rasterize_region(ops.as_slice(), vp, 0, 0, w as usize, &mut buf);
    buf
}

#[inline]
fn px_at(buf: &[Rgba8888], w: usize, x: usize, y: usize) -> Color {
    buf[y * w + x].to_color()
}

/// 1. 严守核心数据结构零体积膨胀红线。
#[test]
fn test_core_struct_memory_footprint_invariants() {
    assert_eq!(core::mem::size_of::<Style>(), 24);
    assert_eq!(core::mem::size_of::<DivNode<'_>>(), 64);
    assert_eq!(core::mem::size_of::<DivVisual<'_>>(), 64);
    assert_eq!(core::mem::size_of::<DrawOpSnapshot>(), 12);
}

/// 2. 完整多色标渐变（任意角度 Linear、焦点 Radial、Conic、Pad/Repeat/Reflect、OKLab vs sRGB）。
#[test]
fn test_multi_stop_gradients_extend_modes_and_oklab() {
    const W: usize = 64;
    const H: usize = 64;
    const N: usize = W * H;

    // 2a. 三色标 135°（CSS 左上至右下）对角线性渐变（红 -> 绿 -> 蓝）
    {
        static STOPS: [ColorStop; 3] = [
            ColorStop::new(0.0, Color::rgb(255, 0, 0)),
            ColorStop::new(0.5, Color::rgb(0, 255, 0)),
            ColorStop::new(1.0, Color::rgb(0, 0, 255)),
        ];
        let cx = FrameScope::new();
        let root = div()
            .w(W as i16)
            .h(H as i16)
            .bg_linear_gradient(&cx, 135.0, &STOPS)
            .into_element(&cx);
        let buf = render_to_rgba::<N>(&root, &cx, W as i16, H as i16);
        let tl = px_at(&buf, W, 2, 2);
        let mid = px_at(&buf, W, 32, 32);
        let br = px_at(&buf, W, 61, 61);
        assert!(tl.r() > 210 && tl.b() < 40, "top-left should be red: {tl:?}");
        assert!(
            mid.g() > 200 && mid.r() < 60 && mid.b() < 60,
            "center should be green: {mid:?}"
        );
        assert!(br.b() > 210 && br.r() < 40, "bottom-right should be blue: {br:?}");
    }

    // 2b. OKLab vs sRGB 感知均匀插值：红(#FF0000) 到 绿(#00FF00) 中点，OKLab 亮度显著高于 sRGB 泥色中点
    {
        static RG: [ColorStop; 2] = [
            ColorStop::new(0.0, Color::rgb(255, 0, 0)),
            ColorStop::new(1.0, Color::rgb(0, 255, 0)),
        ];
        let cx_srgb = FrameScope::new();
        let r_srgb = div()
            .w(W as i16)
            .h(H as i16)
            .bg_linear_gradient(&cx_srgb, 90.0, &RG)
            .bg_gradient_space(GradientSpace::Srgb)
            .into_element(&cx_srgb);
        let b_srgb = render_to_rgba::<N>(&r_srgb, &cx_srgb, W as i16, H as i16);

        let cx_ok = FrameScope::new();
        let r_ok = div()
            .w(W as i16)
            .h(H as i16)
            .bg_linear_gradient(&cx_ok, 90.0, &RG)
            .bg_gradient_space(GradientSpace::Oklab)
            .into_element(&cx_ok);
        let b_ok = render_to_rgba::<N>(&r_ok, &cx_ok, W as i16, H as i16);

        let m_srgb = px_at(&b_srgb, W, 32, 32);
        let m_ok = px_at(&b_ok, W, 32, 32);
        let sum_srgb = m_srgb.r() as u32 + m_srgb.g() as u32;
        let sum_ok = m_ok.r() as u32 + m_ok.g() as u32;
        assert!(
            sum_ok > sum_srgb + 40,
            "OKLab midpoint ({m_ok:?}, sum={sum_ok}) should be noticeably brighter than sRGB ({m_srgb:?}, sum={sum_srgb})"
        );
    }

    // 2c. 焦点径向渐变（Focal Radial）
    {
        static STOPS: [ColorStop; 2] = [
            ColorStop::new(0.0, Color::rgb(255, 255, 255)),
            ColorStop::new(1.0, Color::rgb(0, 0, 200)),
        ];
        let cx = FrameScope::new();
        let root = div()
            .w(W as i16)
            .h(H as i16)
            .bg_radial_focal_gradient(&cx, [0.5, 0.5], 0.6, [0.25, 0.25], 0.0, &STOPS)
            .into_element(&cx);
        let buf = render_to_rgba::<N>(&root, &cx, W as i16, H as i16);
        let focal = px_at(&buf, W, 16, 16);
        let corner = px_at(&buf, W, 62, 62);
        assert!(
            focal.r() > 220 && focal.g() > 220,
            "focal point should be bright white: {focal:?}"
        );
        assert!(
            corner.r() < 40 && corner.b() > 170,
            "far corner should be deep blue: {corner:?}"
        );
    }

    // 2d. 锥形（角度）渐变（Conic：12 点钟方向 0° 顺时针旋转）
    {
        static STOPS: [ColorStop; 4] = [
            ColorStop::new(0.0, Color::rgb(255, 0, 0)),
            ColorStop::new(0.25, Color::rgb(0, 255, 0)),
            ColorStop::new(0.5, Color::rgb(0, 0, 255)),
            ColorStop::new(1.0, Color::rgb(255, 0, 0)),
        ];
        let cx = FrameScope::new();
        let root = div()
            .w(W as i16)
            .h(H as i16)
            .bg_conic_gradient(&cx, 0.0, &STOPS)
            .into_element(&cx);
        let buf = render_to_rgba::<N>(&root, &cx, W as i16, H as i16);
        let top = px_at(&buf, W, 33, 8); // ~0° -> 红
        let right = px_at(&buf, W, 56, 32); // ~90° (t=0.25) -> 绿
        let bottom = px_at(&buf, W, 32, 56); // ~180° (t=0.5) -> 蓝
        let left = px_at(&buf, W, 8, 32); // ~270° (t=0.75) -> 紫红过渡
        assert!(top.r() > 180, "12 o'clock (0 deg) should be red: {top:?}");
        assert!(right.g() > 180, "3 o'clock (90 deg) should be green: {right:?}");
        assert!(bottom.b() > 180, "6 o'clock (180 deg) should be blue: {bottom:?}");
        assert!(
            left.r() > 80 && left.b() > 80,
            "9 o'clock (270 deg) should blend blue/red: {left:?}"
        );
    }

    // 2e. ExtendMode: Pad vs Repeat vs Reflect
    {
        static STOPS: [ColorStop; 2] = [
            ColorStop::new(0.0, Color::rgb(255, 0, 0)),
            ColorStop::new(1.0, Color::rgb(0, 0, 255)),
        ];
        let sample_at_x = |extend: ExtendMode, x: usize| -> Color {
            let cx = FrameScope::new();
            let root = div()
                .w(W as i16)
                .h(16)
                .bg_paint(Paint::LinearGradient {
                    start: [0.0, 0.5],
                    end: [0.25, 0.5],
                    stops: &STOPS,
                    extend,
                    space: GradientSpace::Srgb,
                })
                .into_element(&cx);
            let buf = render_to_rgba::<{ W * 16 }>(&root, &cx, W as i16, 16);
            px_at(&buf, W, x, 8)
        };
        // x = 18 -> t = 18.5/16 = 1.156:
        // Pad => t=1.0 (纯蓝); Repeat => t=0.156 (偏红); Reflect at x=32 (t=2.03) => 回到 0.03 (纯红)
        let pad_c = sample_at_x(ExtendMode::Pad, 18);
        let rep_c = sample_at_x(ExtendMode::Repeat, 18);
        let ref_c = sample_at_x(ExtendMode::Reflect, 32);
        assert!(
            pad_c.b() > 240 && pad_c.r() < 15,
            "Pad should clamp to blue: {pad_c:?}"
        );
        assert!(
            rep_c.r() > 180,
            "Repeat at t=1.15 should wrap back near red: {rep_c:?}"
        );
        assert!(
            ref_c.r() > 210,
            "Reflect at t=2.0 should bounce back to red: {ref_c:?}"
        );
    }
}

/// 3. 四角独立圆角（`CornerRadii`）：验证指定圆角被精确裁透、直角保持完全不透明。
#[test]
fn test_per_corner_radii_quad() {
    const W: usize = 64;
    const H: usize = 64;
    let cx = FrameScope::new();
    let root = div()
        .w(W as i16)
        .h(H as i16)
        .bg(Color::rgb(20, 180, 120))
        .rounded_corners(CornerRadii::new(16, 0, 16, 0))
        .into_element(&cx);
    let buf = render_to_rgba::<{ W * H }>(&root, &cx, W as i16, H as i16);

    assert_eq!(px_at(&buf, W, 1, 1).a(), 0, "TL rounded corner must be transparent");
    assert_eq!(px_at(&buf, W, 62, 1).a(), 255, "TR sharp corner must be opaque");
    assert_eq!(px_at(&buf, W, 62, 62).a(), 0, "BR rounded corner must be transparent");
    assert_eq!(px_at(&buf, W, 1, 62).a(), 255, "BL sharp corner must be opaque");
    assert_eq!(px_at(&buf, W, 32, 32).a(), 255, "Center must be opaque");
}

/// 4. 27 种 Porter-Duff / W3C 混合模式与 2D 仿射旋转（零堆路径即可运行）。
#[test]
fn test_blend_modes_and_styled_quad_transform() {
    const W: usize = 48;
    const H: usize = 48;

    let blend_pair = |dst: Color, src: Color, mode: BlendMode| -> Color {
        let cx = FrameScope::new();
        let root = div()
            .w(W as i16)
            .h(H as i16)
            .bg(dst)
            .child(
                &cx,
                div()
                    .pos(0, 0)
                    .w(W as i16)
                    .h(H as i16)
                    .bg(src)
                    .blend_mode(mode),
            )
            .into_element(&cx);
        let buf = render_to_rgba::<{ W * H }>(&root, &cx, W as i16, H as i16);
        px_at(&buf, W, 24, 24)
    };

    // Multiply: (200, 100, 255) * (128, 255, 0) -> (~100, ~100, 0)
    let mul = blend_pair(
        Color::rgb(200, 100, 255),
        Color::rgb(128, 255, 0),
        BlendMode::Multiply,
    );
    assert!(
        (mul.r() as i16 - 100).abs() <= 4 && (mul.g() as i16 - 100).abs() <= 4 && mul.b() <= 2,
        "Multiply: {mul:?}"
    );

    // Screen: (128, 0, 0) screen (0, 128, 0) -> (128, 128, 0)
    let scr = blend_pair(
        Color::rgb(128, 0, 0),
        Color::rgb(0, 128, 0),
        BlendMode::Screen,
    );
    assert!(
        (scr.r() as i16 - 128).abs() <= 3 && (scr.g() as i16 - 128).abs() <= 3,
        "Screen: {scr:?}"
    );

    // Difference: |200 - 50| = 150, |40 - 200| = 160
    let diff = blend_pair(
        Color::rgb(200, 40, 100),
        Color::rgb(50, 200, 100),
        BlendMode::Difference,
    );
    assert!(
        (diff.r() as i16 - 150).abs() <= 3
            && (diff.g() as i16 - 160).abs() <= 3
            && diff.b() <= 3,
        "Difference: {diff:?}"
    );

    // Plus (Lighter): clamp(180 + 180) = 255
    let plus = blend_pair(
        Color::rgb(180, 60, 0),
        Color::rgb(180, 70, 50),
        BlendMode::Plus,
    );
    assert!(
        plus.r() >= 253
            && (plus.g() as i16 - 130).abs() <= 3
            && (plus.b() as i16 - 50).abs() <= 3,
        "Plus: {plus:?}"
    );

    // DstOut: opaque src punches full hole in dst -> alpha 0
    let dst_out = blend_pair(
        Color::rgb(255, 0, 0),
        Color::rgb(0, 255, 0),
        BlendMode::DstOut,
    );
    assert_eq!(dst_out.a(), 0, "DstOut should punch transparent hole: {dst_out:?}");

    // Luminosity: 保留底层色相/饱和度，替换为顶层高亮度
    let lum = blend_pair(
        Color::rgb(120, 20, 20),
        Color::rgb(220, 220, 220),
        BlendMode::Luminosity,
    );
    assert!(
        lum.r() > 220 && lum.g() > 160 && lum.r() > lum.g(),
        "Luminosity should lighten red while preserving red hue: {lum:?}"
    );

    // 45° 旋转 StyledQuad：在 64×64 画布中央放 32×32 正方形并旋转 45°
    // 旋转后顶点向上下左右伸展约 22.6px（超过原 16px 半宽），原正方形四角 (17,17) 变为画布外透明
    {
        const S: usize = 64;
        let cx = FrameScope::new();
        let root = div()
            .w(S as i16)
            .h(S as i16)
            .child(
                &cx,
                div()
                    .pos(16, 16)
                    .w(32)
                    .h(32)
                    .bg(Color::rgb(255, 80, 40))
                    .rotate_deg(45.0),
            )
            .into_element(&cx);
        let buf = render_to_rgba::<{ S * S }>(&root, &cx, S as i16, S as i16);
        let center = px_at(&buf, S, 32, 32);
        let tip_top = px_at(&buf, S, 32, 12);
        let old_corner = px_at(&buf, S, 17, 17);
        assert_eq!(center.a(), 255, "rotated center must be filled");
        assert!(
            tip_top.a() > 200,
            "rotated diamond top tip at (32,12) must be filled: {tip_top:?}"
        );
        assert_eq!(
            old_corner.a(),
            0,
            "original corner (17,17) must be empty after 45° rotation: {old_corner:?}"
        );
    }
}

/// 5. 脏矩形自动膨胀：带模糊或旋转的 `DrawOp::to_snapshot()` 必须覆盖溢出边界以防残影。
#[test]
fn test_damage_snapshot_expands_for_blur_and_transform() {
    let cx = FrameScope::new();
    let root = div()
        .w(200)
        .h(200)
        .child(
            &cx,
            div()
                .pos(50, 50)
                .w(40)
                .h(40)
                .bg(Color::rgb(255, 0, 0))
                .blur(8)
                .drop_shadow(6, 10, 12, Color::rgba(0, 0, 0, 180)),
        )
        .into_element(&cx);

    let vp = Region::new(0, 0, 200, 200);
    let mut motion = MotionCache::new();
    let mut ops: SmallVec<DrawOp<'_>, 32> = SmallVec::new();
    let mut hits: SmallVec<HitRegion<'_>, 32> = SmallVec::new();
    solve_and_flatten(cx.arena(), &root, vp, &mut motion, &mut ops, &mut hits);

    let layer_snap = ops
        .as_slice()
        .iter()
        .find(|op| matches!(op.payload, DrawPayload::PushLayer(_)))
        .expect("should emit PushLayer for blur+drop_shadow")
        .to_snapshot();

    assert!(
        layer_snap.effective_bounds.x < 50,
        "blur snapshot should expand left: {:?}",
        layer_snap.effective_bounds
    );
    assert!(
        layer_snap.effective_bounds.y < 50,
        "blur snapshot should expand top: {:?}",
        layer_snap.effective_bounds
    );
    assert!(
        layer_snap.effective_bounds.right() > 100,
        "drop_shadow+blur snapshot should expand right past 100: {:?}",
        layer_snap.effective_bounds
    );
    assert!(
        layer_snap.effective_bounds.bottom() > 102,
        "drop_shadow+blur snapshot should expand bottom past 102: {:?}",
        layer_snap.effective_bounds
    );
}

mod std_effects_tests {
    use super::*;
    use std::vec;
    use std::vec::Vec;

    fn render_std<'a>(root: &'a Element<'a>, cx: &'a FrameScope, w: i16, h: i16) -> Vec<Rgba8888> {
        let vp = Region::new(0, 0, w, h);
        let mut motion = MotionCache::new();
        let mut ops: SmallVec<DrawOp<'_>, 128> = SmallVec::new();
        let mut hits: SmallVec<HitRegion<'_>, 128> = SmallVec::new();
        solve_and_flatten(cx.arena(), root, vp, &mut motion, &mut ops, &mut hits);
        let mut buf = vec![Rgba8888(0); (w as usize) * (h as usize)];
        rasterize_region(ops.as_slice(), vp, 0, 0, w as usize, &mut buf);
        buf
    }

    /// 6. 组级隔离透明度（`.isolate().opacity(128)`）：重叠子块绝不互相透底。
    #[test]
    fn test_group_opacity_isolation_vs_per_node_opacity() {
        const W: i16 = 80;
        const H: i16 = 80;

        let build = |isolate: bool| -> Vec<Rgba8888> {
            let cx = FrameScope::new();
            let mut group = div()
                .pos(10, 10)
                .w(60)
                .h(60)
                .opacity(128)
                .child(&cx, div().pos(0, 0).w(40).h(40).bg(Color::rgb(255, 0, 0)))
                .child(&cx, div().pos(20, 20).w(40).h(40).bg(Color::rgb(255, 0, 0)));
            if isolate {
                group = group.isolate();
            }
            let root = div()
                .w(W)
                .h(H)
                .bg(Color::WHITE)
                .child(&cx, group)
                .into_element(&cx);
            render_std(&root, &cx, W, H)
        };

        let iso = build(true);
        let non_iso = build(false);

        // 单块覆盖点 (20, 20) vs 重叠区 (35, 35)
        let iso_single = px_at(&iso, W as usize, 20, 20);
        let iso_overlap = px_at(&iso, W as usize, 35, 35);
        assert!(
            (iso_single.g() as i16 - iso_overlap.g() as i16).abs() <= 2,
            "Isolated group overlap ({iso_overlap:?}) must match single block ({iso_single:?})"
        );

        let non_single = px_at(&non_iso, W as usize, 20, 20);
        let non_overlap = px_at(&non_iso, W as usize, 35, 35);
        assert!(
            non_overlap.g() + 30 < non_single.g(),
            "Non-isolated overlap ({non_overlap:?}) should darken green channel compared to single ({non_single:?})"
        );
    }

    /// 7. 图层模糊（Blur）、ColorMatrix（灰度/反相）与任意子树 DropShadow。
    #[test]
    fn test_layer_blur_color_matrix_and_drop_shadow() {
        const W: i16 = 100;
        const H: i16 = 100;

        // 7a. Blur 溢出光晕
        {
            let cx = FrameScope::new();
            let root = div()
                .w(W)
                .h(H)
                .bg(Color::BLACK)
                .child(&cx, div().pos(30, 30).w(40).h(40).bg(Color::WHITE).blur(6))
                .into_element(&cx);
            let buf = render_std(&root, &cx, W, H);
            let halo = px_at(&buf, W as usize, 27, 50); // 矩形外 3px
            let far = px_at(&buf, W as usize, 5, 5);
            assert!(
                halo.r() > 20 && halo.r() < 245,
                "blur halo 3px outside should be mid-gray: {halo:?}"
            );
            assert!(far.r() < 5, "far pixel should stay black: {far:?}");
        }

        // 7b. ColorMatrix: grayscale & invert
        {
            let cx = FrameScope::new();
            let root = div()
                .w(W)
                .h(H)
                .bg(Color::BLACK)
                .child(
                    &cx,
                    div()
                        .pos(10, 10)
                        .w(30)
                        .h(30)
                        .bg(Color::rgb(255, 0, 0))
                        .grayscale(1.0),
                )
                .child(
                    &cx,
                    div()
                        .pos(60, 10)
                        .w(30)
                        .h(30)
                        .bg(Color::rgb(255, 0, 0))
                        .invert(1.0),
                )
                .into_element(&cx);
            let buf = render_std(&root, &cx, W, H);
            let gray = px_at(&buf, W as usize, 25, 25);
            let inv = px_at(&buf, W as usize, 75, 25);
            assert!(
                (gray.r() as i16 - gray.g() as i16).abs() <= 2
                    && (gray.g() as i16 - gray.b() as i16).abs() <= 2
                    && gray.r() > 40
                    && gray.r() < 120,
                "grayscale(red) should be neutral gray (~54): {gray:?}"
            );
            assert!(
                inv.r() < 5 && inv.g() > 250 && inv.b() > 250,
                "invert(red) should be cyan: {inv:?}"
            );
        }

        // 7c. DropShadow 偏移投影
        {
            let cx = FrameScope::new();
            let root = div()
                .w(W)
                .h(H)
                .bg(Color::WHITE)
                .child(
                    &cx,
                    div()
                        .pos(25, 25)
                        .w(40)
                        .h(40)
                        .bg(Color::rgb(240, 240, 240))
                        .drop_shadow(4, 10, 10, Color::rgba(0, 0, 0, 220)),
                )
                .into_element(&cx);
            let buf = render_std(&root, &cx, W, H);
            let shadow_pt = px_at(&buf, W as usize, 70, 70); // 右下偏移区
            let clear_pt = px_at(&buf, W as usize, 15, 15); // 左上无阴影区
            assert!(
                shadow_pt.r() < 160,
                "drop shadow region (70,70) should be darkened: {shadow_pt:?}"
            );
            assert!(
                clear_pt.r() > 250,
                "opposite region (15,15) should remain white: {clear_pt:?}"
            );
        }
    }

    /// 8. 实时毛玻璃（`backdrop_blur` / `backdrop_acrylic`）验证对下层双色背景的实时模糊融合。
    #[test]
    fn test_backdrop_blur_and_acrylic() {
        const W: i16 = 120;
        const H: i16 = 80;
        let cx = FrameScope::new();
        let root = div()
            .w(W)
            .h(H)
            .child(&cx, div().pos(0, 0).w(60).h(H).bg(Color::rgb(255, 0, 0)))
            .child(&cx, div().pos(60, 0).w(60).h(H).bg(Color::rgb(0, 0, 255)))
            .child(
                &cx,
                div()
                    .pos(20, 15)
                    .w(80)
                    .h(50)
                    .rounded(8)
                    .backdrop_acrylic(10, Color::rgba(255, 255, 255, 45)),
            )
            .into_element(&cx);
        let buf = render_std(&root, &cx, W, H);

        // 毛玻璃覆盖交界处 (60, 40) 应同时混合红蓝两通道
        let glass_seam = px_at(&buf, W as usize, 60, 40);
        assert!(
            glass_seam.r() > 60 && glass_seam.b() > 60,
            "backdrop acrylic over red/blue seam should mix both red & blue: {glass_seam:?}"
        );
        // 卡片外部上方 (55, 5) 仍保持纯红，(65, 5) 仍保持纯蓝
        let out_red = px_at(&buf, W as usize, 55, 5);
        let out_blue = px_at(&buf, W as usize, 65, 5);
        assert!(
            out_red.r() > 250 && out_red.b() < 5,
            "outside glass left must stay pure red: {out_red:?}"
        );
        assert!(
            out_blue.b() > 250 && out_blue.r() < 5,
            "outside glass right must stay pure blue: {out_blue:?}"
        );
    }

    /// 9. 任意 SVG Path 矢量裁剪遮罩与带子节点的 2D 变换离屏层。
    #[test]
    fn test_svg_clip_path_and_container_transform() {
        const W: i16 = 80;
        const H: i16 = 80;

        // 9a. 三角形 SVG Path 裁剪（标准 24×24 归一化坐标，自动适配 80×80）
        {
            let cx = FrameScope::new();
            let root = div()
                .w(W)
                .h(H)
                .bg(Color::rgb(10, 20, 30))
                .child(
                    &cx,
                    div()
                        .pos(0, 0)
                        .w(W)
                        .h(H)
                        .bg(Color::rgb(255, 60, 60))
                        .clip_path("M12 2 L22 22 L2 22 Z"),
                )
                .into_element(&cx);
            let buf = render_std(&root, &cx, W, H);
            let tl = px_at(&buf, W as usize, 6, 6);
            let tr = px_at(&buf, W as usize, 74, 6);
            let inside = px_at(&buf, W as usize, 40, 56);
            assert!(tl.r() < 25, "outside triangle top-left must show dark bg: {tl:?}");
            assert!(tr.r() < 25, "outside triangle top-right must show dark bg: {tr:?}");
            assert!(inside.r() > 240, "inside triangle must show red fill: {inside:?}");
        }

        // 9b. 带子节点的容器 45° 旋转（触发离屏层整体变换）
        {
            let cx = FrameScope::new();
            let root = div()
                .w(W)
                .h(H)
                .bg(Color::BLACK)
                .child(
                    &cx,
                    div()
                        .pos(20, 20)
                        .w(40)
                        .h(40)
                        .bg(Color::rgb(0, 200, 100))
                        .rotate_deg(45.0)
                        .child(&cx, div().pos(10, 10).w(20).h(20).bg(Color::rgb(255, 220, 0))),
                )
                .into_element(&cx);
            let buf = render_std(&root, &cx, W, H);
            let center = px_at(&buf, W as usize, 40, 40);
            let tip = px_at(&buf, W as usize, 40, 15);
            let corner = px_at(&buf, W as usize, 22, 22);
            assert!(
                center.r() > 220 && center.g() > 190,
                "rotated inner child center should be yellow: {center:?}"
            );
            assert!(tip.g() > 150, "rotated parent diamond tip should be green: {tip:?}");
            assert!(
                corner.g() < 15,
                "original corner (22,22) should be empty black after 45° rotation: {corner:?}"
            );
        }
    }

    /// 10. 真实硬件 GPU (`wgpu`) 离屏管线与软件光栅双后端像素级校验。
    #[cfg(feature = "gpu")]
    #[test]
    fn test_wgpu_hardware_pipeline_gradients_blends_filters_backdrop_clip() {
        use velox_engine::renderers::wgpu::WgpuOffscreenRenderer;

        let mut off = WgpuOffscreenRenderer::new(128, 128);
        if !off.ensure_gpu() {
            return;
        }

        fn gpu_render<'a>(
            off: &mut WgpuOffscreenRenderer,
            root: &'a Element<'a>,
            cx: &'a FrameScope,
            w: i16,
            h: i16,
        ) -> Vec<Color> {
            let vp = Region::new(0, 0, w, h);
            let mut motion = MotionCache::new();
            let mut ops: SmallVec<DrawOp<'_>, 128> = SmallVec::new();
            let mut hits: SmallVec<HitRegion<'_>, 128> = SmallVec::new();
            solve_and_flatten(cx.arena(), root, vp, &mut motion, &mut ops, &mut hits);
            let ok = off.render_draw_ops_scaled(ops.as_slice(), vp, 1.0);
            assert!(ok, "hardware WgpuOffscreenRenderer must succeed");
            off.rgba_buffer
                .chunks_exact(4)
                .map(|c| Color::rgba(c[0], c[1], c[2], c[3]))
                .collect()
        }

        // 场景 A：OKLab 渐变 + 四角独立圆角 + 45° 旋转（单 Draw Call `shader.wgsl` + `GradientRampAtlas`）
        {
            static STOPS: [ColorStop; 3] = [
                ColorStop::new(0.0, Color::rgb(255, 0, 0)),
                ColorStop::new(0.5, Color::rgb(0, 255, 0)),
                ColorStop::new(1.0, Color::rgb(0, 0, 255)),
            ];
            let cx = FrameScope::new();
            let root = div()
                .w(128)
                .h(128)
                .bg(Color::BLACK)
                .child(
                    &cx,
                    div()
                        .pos(0, 0)
                        .w(64)
                        .h(64)
                        .bg_linear_gradient(&cx, 135.0, &STOPS)
                        .bg_gradient_space(GradientSpace::Oklab)
                        .rounded_corners(CornerRadii::new(16, 0, 16, 0)),
                )
                .child(
                    &cx,
                    div()
                        .pos(80, 16)
                        .w(32)
                        .h(32)
                        .bg(Color::rgb(255, 160, 0))
                        .rotate_deg(45.0),
                )
                .into_element(&cx);

            let gpu = gpu_render(&mut off, &root, &cx, 128, 128);
            let sw = render_std(&root, &cx, 128, 128);

            assert!(gpu[1 * 128 + 1].r() < 10, "GPU TL rounded corner must show black bg");
            assert!(
                gpu[32 * 128 + 32].g() > 190,
                "GPU OKLab diagonal center must be bright green: {:?}",
                gpu[32 * 128 + 32]
            );
            assert!(
                gpu[12 * 128 + 96].r() > 200,
                "GPU rotated diamond top tip must be orange: {:?}",
                gpu[12 * 128 + 96]
            );
            let sw_mid = px_at(&sw, 128, 32, 32);
            let gp_mid = gpu[32 * 128 + 32];
            assert!(
                (sw_mid.g() as i16 - gp_mid.g() as i16).abs() <= 16,
                "GPU ({gp_mid:?}) vs SW ({sw_mid:?}) gradient center mismatch"
            );
        }

        // 场景 B：Multiply & Difference 可编程混合模式（`effects.wgsl`）
        {
            let cx = FrameScope::new();
            let root = div()
                .w(128)
                .h(64)
                .bg(Color::rgb(200, 100, 255))
                .child(
                    &cx,
                    div()
                        .pos(0, 0)
                        .w(64)
                        .h(64)
                        .bg(Color::rgb(128, 255, 0))
                        .blend_mode(BlendMode::Multiply),
                )
                .child(
                    &cx,
                    div()
                        .pos(64, 0)
                        .w(64)
                        .h(64)
                        .bg(Color::rgb(50, 200, 100))
                        .blend_mode(BlendMode::Difference),
                )
                .into_element(&cx);

            let gpu = gpu_render(&mut off, &root, &cx, 128, 64);
            let mul = gpu[32 * 128 + 32];
            let dif = gpu[32 * 128 + 96];
            assert!(
                (mul.r() as i16 - 100).abs() <= 6
                    && (mul.g() as i16 - 100).abs() <= 6
                    && mul.b() <= 4,
                "GPU Multiply mismatch: {mul:?}"
            );
            assert!(
                (dif.r() as i16 - 150).abs() <= 6
                    && (dif.g() as i16 - 100).abs() <= 6
                    && (dif.b() as i16 - 155).abs() <= 6,
                "GPU Difference mismatch: {dif:?}"
            );
        }

        // 场景 C：隔离透明度 + Dual Kawase Blur + ColorMatrix + DropShadow
        {
            let cx = FrameScope::new();
            let root = div()
                .w(128)
                .h(128)
                .bg(Color::WHITE)
                .child(
                    &cx,
                    div()
                        .pos(10, 10)
                        .w(50)
                        .h(50)
                        .opacity(128)
                        .isolate()
                        .child(&cx, div().pos(0, 0).w(35).h(35).bg(Color::rgb(255, 0, 0)))
                        .child(&cx, div().pos(15, 15).w(35).h(35).bg(Color::rgb(255, 0, 0))),
                )
                .child(
                    &cx,
                    div()
                        .pos(74, 16)
                        .w(36)
                        .h(36)
                        .bg(Color::rgb(255, 0, 0))
                        .grayscale(1.0)
                        .drop_shadow(4, 8, 8, Color::rgba(0, 0, 0, 210)),
                )
                .child(
                    &cx,
                    div()
                        .pos(32, 76)
                        .w(40)
                        .h(30)
                        .bg(Color::rgb(0, 0, 0))
                        .blur(6),
                )
                .into_element(&cx);

            let gpu = gpu_render(&mut off, &root, &cx, 128, 128);
            let iso_a = gpu[18 * 128 + 18];
            let iso_b = gpu[32 * 128 + 32];
            assert!(
                (iso_a.g() as i16 - iso_b.g() as i16).abs() <= 4,
                "GPU isolated group opacity overlap ({iso_b:?}) should match single ({iso_a:?})"
            );
            let gray = gpu[34 * 128 + 92];
            assert!(
                (gray.r() as i16 - gray.g() as i16).abs() <= 4
                    && gray.r() > 35
                    && gray.r() < 120,
                "GPU grayscale(red) should be neutral gray: {gray:?}"
            );
            let sh = gpu[55 * 128 + 113];
            assert!(
                sh.r() < 200,
                "GPU drop shadow region should darken white bg: {sh:?}"
            );
            let bl = gpu[91 * 128 + 29];
            assert!(
                bl.r() > 15 && bl.r() < 245,
                "GPU Kawase blur edge should soften: {bl:?}"
            );
        }

        // 场景 D：实时毛玻璃（Backdrop Acrylic）+ SVG Path 三角形矢量裁剪
        {
            let cx = FrameScope::new();
            let root = div()
                .w(128)
                .h(128)
                .child(&cx, div().pos(0, 0).w(64).h(64).bg(Color::rgb(255, 0, 0)))
                .child(&cx, div().pos(64, 0).w(64).h(64).bg(Color::rgb(0, 0, 255)))
                .child(
                    &cx,
                    div()
                        .pos(16, 12)
                        .w(96)
                        .h(40)
                        .rounded(8)
                        .backdrop_acrylic(8, Color::rgba(255, 255, 255, 50)),
                )
                .child(&cx, div().pos(0, 64).w(128).h(64).bg(Color::rgb(12, 18, 28)))
                .child(
                    &cx,
                    div()
                        .pos(32, 64)
                        .w(64)
                        .h(64)
                        .bg(Color::rgb(40, 220, 120))
                        .clip_path("M12 2 L22 22 L2 22 Z"),
                )
                .into_element(&cx);

            let gpu = gpu_render(&mut off, &root, &cx, 128, 128);
            let seam = gpu[32 * 128 + 64];
            assert!(
                seam.r() > 50 && seam.b() > 50,
                "GPU backdrop acrylic over red/blue seam should blend both channels: {seam:?}"
            );
            let tri_out = gpu[70 * 128 + 36];
            let tri_in = gpu[112 * 128 + 64];
            assert!(
                tri_out.g() < 40,
                "GPU SVG clip outside triangle should show dark bg: {tri_out:?}"
            );
            assert!(
                tri_in.g() > 190,
                "GPU SVG clip inside triangle should show green fill: {tri_in:?}"
            );
        }
    }

    #[cfg(feature = "gpu")]
    #[test]
    fn test_wgpu_dual_source_lcd_cleartype_pipeline_compiles_and_renders() {
        use velox_engine::renderers::wgpu::{wgpu, PreparedWgpuContext};

        let Some(mut ctx) = PreparedWgpuContext::init_headless() else {
            return;
        };
        let fmt = wgpu::TextureFormat::Bgra8UnormSrgb;
        let device = ctx.device().clone();
        let queue = ctx.queue().clone();
        let mut renderer = ctx.take_or_create_renderer(fmt);
        let has_dual_src = device
            .features()
            .contains(wgpu::Features::DUAL_SOURCE_BLENDING);
        if cfg!(feature = "swash") && has_dual_src {
            assert!(
                renderer.lcd_subpixel_enabled(),
                "window renderer must enable ClearType LCD subpixel blending when DUAL_SOURCE_BLENDING + swash are available"
            );
        }

        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("velox_test_lcd_rt"),
            size: wgpu::Extent3d {
                width: 256,
                height: 64,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: fmt,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());

        let cx = FrameScope::new();
        let root = div()
            .w(256)
            .h(64)
            .bg(Color::WHITE)
            .p(8)
            .child(
                &cx,
                text("llll TextInput")
                    .size(13)
                    .color(Color::rgb(9, 9, 11)),
            )
            .into_element(&cx);

        let mut ops: SmallVec<DrawOp<'_>, MAX_DRAW_OPS> = SmallVec::new();
        let mut hits: SmallVec<HitRegion<'_>, MAX_HIT_REGIONS> = SmallVec::new();
        let mut motion = MotionCache::new();
        let vp = Region::new(0, 0, 256, 64);
        solve_and_flatten(cx.arena(), &root, vp, &mut motion, &mut ops, &mut hits);
        renderer.render_to_view(
            &device,
            &queue,
            ops.as_slice(),
            vp,
            1.0,
            &view,
            256,
            64,
            wgpu::Color::WHITE,
        );

        // 回读真实 GPU Bgra8UnormSrgb 像素，验证：(1) 纯竖笔 "llll" 核心达到深黑；(2) RGB 亚像素左暖(R>B)右冷(B>R)与 Windows ClearType 一致
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("velox_test_lcd_readback"),
            size: (256 * 4 * 64) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("velox_test_lcd_copy"),
        });
        enc.copy_texture_to_buffer(
            tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256 * 4),
                    rows_per_image: Some(64),
                },
            },
            wgpu::Extent3d {
                width: 256,
                height: 64,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([enc.finish()]);
        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv().unwrap().unwrap();
        let data = slice.get_mapped_range().unwrap();

        let mut min_stem_g = 255u8;
        let mut left_warm_hits = 0usize;
        let mut right_cool_hits = 0usize;
        let mut left_wrong_cool = 0usize;
        let mut right_wrong_warm = 0usize;
        for y in 11..18usize {
            for x in 1..255usize {
                let off = (y * 256 + x) * 4;
                // Bgra8UnormSrgb 字节序为 [B, G, R, A]
                let g = data[off + 1];
                // 仅在纯竖笔 "llll" 区域（x = 8..24）检测竖笔核心黑度，避免被横笔掩盖
                if (8..24).contains(&x) && g < min_stem_g {
                    min_stem_g = g;
                }
                if g < 90 {
                    let loff = (y * 256 + (x - 1)) * 4;
                    let lb = data[loff];
                    let lg = data[loff + 1];
                    let lr = data[loff + 2];
                    if (lr as i16 - lb as i16).abs() >= 10 && lg > 80 {
                        if lr > lb {
                            left_warm_hits += 1;
                        } else {
                            left_wrong_cool += 1;
                        }
                    }
                    let roff = (y * 256 + (x + 1)) * 4;
                    let rb = data[roff];
                    let rg = data[roff + 1];
                    let rr = data[roff + 2];
                    if (rb as i16 - rr as i16).abs() >= 10 && rg > 80 {
                        if rb > rr {
                            right_cool_hits += 1;
                        } else {
                            right_wrong_warm += 1;
                        }
                    }
                }
            }
        }
        drop(data);
        readback.unmap();

        assert!(
            min_stem_g < 35,
            "13px pure vertical stem ('llll') core must reach deep black (<35), got min_stem_g={min_stem_g}"
        );
        if renderer.lcd_subpixel_enabled() {
            assert!(
                left_warm_hits > left_wrong_cool && right_cool_hits > right_wrong_warm,
                "RGB ClearType fringes must be warm-left (R>B) and cool-right (B>R): left_warm={left_warm_hits} vs wrong={left_wrong_cool}, right_cool={right_cool_hits} vs wrong={right_wrong_warm}"
            );
        }
        assert!(renderer.last_primitive_count() >= 8);

        // 验证 1.75x HiDPI 下 12px 文本（'e' 横笔）严格对齐物理像素网格：横笔核心达实心前景色，上方紧邻行保持纯背景无纵向模糊
        {
            let cx2 = FrameScope::new();
            let root2 = div()
                .w(160)
                .h(40)
                .bg(Color::rgb(250, 250, 250))
                .p(4)
                .child(&cx2, text("Settings").size(12).color(Color::rgb(39, 39, 42)))
                .into_element(&cx2);
            let mut ops2: SmallVec<DrawOp<'_>, MAX_DRAW_OPS> = SmallVec::new();
            let mut hits2: SmallVec<HitRegion<'_>, MAX_HIT_REGIONS> = SmallVec::new();
            let mut motion2 = MotionCache::new();
            let vp2 = Region::new(0, 0, 160, 40);
            solve_and_flatten(cx2.arena(), &root2, vp2, &mut motion2, &mut ops2, &mut hits2);
            renderer.render_to_view(
                &device,
                &queue,
                ops2.as_slice(),
                vp2,
                1.75,
                &view,
                256,
                64,
                wgpu::Color::WHITE,
            );
            let mut enc2 =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            enc2.copy_texture_to_buffer(
                tex.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(256 * 4),
                        rows_per_image: Some(64),
                    },
                },
                wgpu::Extent3d {
                    width: 256,
                    height: 64,
                    depth_or_array_layers: 1,
                },
            );
            queue.submit([enc2.finish()]);
            let sl2 = readback.slice(..);
            let (tx2, rx2) = std::sync::mpsc::channel();
            sl2.map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx2.send(r);
            });
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            rx2.recv().unwrap().unwrap();
            let d2 = sl2.get_mapped_range().unwrap();
            let mut found_crisp_crossbar = false;
            for y in 12..26usize {
                for x in 18..28usize {
                    let g_mid = d2[(y * 256 + x) * 4 + 1];
                    let g_mid2 = d2[(y * 256 + x + 1) * 4 + 1];
                    let g_mid3 = d2[(y * 256 + x + 2) * 4 + 1];
                    let g_above = d2[((y - 1) * 256 + x + 1) * 4 + 1];
                    if g_mid <= 42 && g_mid2 <= 42 && g_mid3 <= 42 && g_above >= 248 {
                        found_crisp_crossbar = true;
                        break;
                    }
                }
            }
            drop(d2);
            readback.unmap();
            assert!(
                found_crisp_crossbar,
                "1.75x 12px hinted 'e' horizontal crossbar must snap crisply to physical pixel row"
            );
        }
    }

    #[test]
    fn test_wgpu_backdrop_acrylic_srgb_lcd_multi_frame_and_scroll() {
        use velox_engine::renderers::wgpu::{wgpu, PreparedWgpuContext, WgpuRenderer};

        let Some(mut ctx) = PreparedWgpuContext::init_headless() else {
            return;
        };
        let fmt = wgpu::TextureFormat::Bgra8UnormSrgb;
        let device = ctx.device().clone();
        let queue = ctx.queue().clone();
        let mut renderer = ctx.take_or_create_renderer(fmt);
        let w = 512u32;
        let h = 256u32;
        let sf = 1.25f32;
        let pw = (w as f32 * sf).round() as u32;
        let ph = (h as f32 * sf).round() as u32;
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("backdrop_diag_rt"),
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
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("backdrop_diag_rb"),
            size: (pw * ph * 4) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let build_and_render = |renderer: &mut WgpuRenderer, y_off: i16, blur: u8, with_extra: bool, dirty: Option<&[Region]>| -> Vec<u8> {
            static BG_STOPS: [ColorStop; 3] = [
                ColorStop::new(0.0, Color::rgb(15, 23, 42)),
                ColorStop::new(0.5, Color::rgb(79, 70, 229)),
                ColorStop::new(1.0, Color::rgb(14, 116, 144)),
            ];
            let cx = FrameScope::new();
            let frosted = div()
                .id(2160)
                .pos(74, 18)
                .w(342)
                .h(92)
                .p(14)
                .flex_col()
                .justify_between()
                .rounded(14)
                .border(1, Color::rgba(255, 255, 255, 115))
                .backdrop_acrylic(blur, Color::rgba(18, 22, 34, 72))
                .child(
                    &cx,
                    text("Acrylic Frosted Glass Surface")
                        .size(13)
                        .color(Color::WHITE),
                )
                .child(
                    &cx,
                    text("Live background sampling • Dual Kawase on GPU")
                        .size(11)
                        .color(Color::rgba(241, 245, 249, 210)),
                );
            let stage = div()
                .id(2159)
                .pos(10, y_off)
                .w(490)
                .h(128)
                .rounded(12)
                .overflow_hidden()
                .bg_linear_gradient(&cx, 120.0, &BG_STOPS)
                .bg_gradient_space(GradientSpace::Oklab)
                .child(&cx, div().pos(24, 16).w(110).h(96).rounded(48).bg(Color::rgb(249, 115, 22)))
                .child(&cx, div().pos(170, 10).w(130).h(52).rounded(14).bg(Color::rgb(16, 185, 129)))
                .child(&cx, div().pos(240, 62).w(150).h(56).rounded(18).bg(Color::rgb(236, 72, 153)))
                .child(&cx, div().pos(390, 22).w(80).h(84).rounded(40).bg(Color::rgb(250, 204, 21)))
                .child(&cx, frosted);
            let mut root_div = div()
                .w(w as i16)
                .h(h as i16)
                .bg(Color::rgb(15, 23, 42))
                .child(&cx, stage);
            if with_extra {
                // 模拟滚动使 Section 3/4 新尺寸图层首次进入视口，在 targets.len() == 32 时触发池满淘汰
                let extra_shadow = div()
                    .pos(20, 155)
                    .w(210)
                    .h(84)
                    .rounded(10)
                    .bg(Color::rgb(56, 189, 248))
                    .drop_shadow(4, 6, 8, Color::rgba(0, 0, 0, 180));
                root_div = root_div.child(&cx, extra_shadow);
            }
            let root = root_div.into_element(&cx);

            let vp = Region::new(0, 0, w as i16, h as i16);
            let mut ops: SmallVec<DrawOp<'_>, 256> = SmallVec::new();
            let mut hits: SmallVec<HitRegion<'_>, 256> = SmallVec::new();
            let mut motion = MotionCache::new();
            solve_and_flatten(cx.arena(), &root, vp, &mut motion, &mut ops, &mut hits);
            renderer.render_to_view_with_damage_hints(
                &device,
                &queue,
                ops.as_slice(),
                vp,
                sf,
                &view,
                pw,
                ph,
                wgpu::Color::BLACK,
                dirty,
            );
            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            enc.copy_texture_to_buffer(
                tex.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(pw * 4),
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
            let sl = readback.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            sl.map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            rx.recv().unwrap().unwrap();
            let data = sl.get_mapped_range().unwrap().to_vec();
            readback.unmap();
            data
        };

        let sample = |buf: &[u8], lx: u32, ly: u32| -> (u8, u8, u8) {
            let px = ((lx as f32) * sf).round() as usize;
            let py = ((ly as f32) * sf).round() as usize;
            let off = (py * pw as usize + px) * 4;
            (buf[off + 2], buf[off + 1], buf[off])
        };

        // 连续滚动 36 帧（产生 36 个不同 sy 的毛玻璃缓存键，突破 MAX_POOLED_TARGETS=32），
        // 第 30 帧起引入新尺寸的 DropShadow 图层（模拟滚入 Section 4），断言毛玻璃绝不因帧内覆写已引用槽位而变黑花屏！
        for step in 0..36i16 {
            let y_off = 4 + (step % 36);
            let with_extra = step >= 28;
            let frame = build_and_render(
                &mut renderer,
                y_off,
                10,
                with_extra,
                Some(&[Region::new(0, 0, w as i16, h as i16)]),
            );
            let mid = sample(&frame, 260, (y_off + 18 + 46) as u32);
            let right = sample(&frame, 350, (y_off + 18 + 46) as u32);
            assert!(
                mid.0 as u16 + mid.1 as u16 + mid.2 as u16 > 180
                    && right.0 as u16 + right.1 as u16 + right.2 as u16 > 180,
                "step={step}: frosted glass corrupted to black/stale texture! mid={mid:?} right={right:?}"
            );
        }
    }
}
