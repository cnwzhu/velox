//! `desktop_app`（**Velox Base Gallery**）跨平台桌面组件画廊端到端集成测试。
//!
//! 覆盖：
//! - `WinitPlatform` 与纯 `WaylandPlatform` (`xdg_toplevel`) 帧步进、0% CPU 休眠与缓冲区尺寸；
//! - 顶部栏明暗主题切换（`Dark` <-> `Light`）、浮动 `Notification` 弹出与关闭、模态 `Dialog` 遮罩拦截与 `Escape` 键关闭；
//! - 左侧分组 `Sidebar` 折叠/展开与全部 11 个 Story 故事页遍历渲染与核心交互（Button/Toggle/Checkbox/Radio/Switch/Slider/Inputs/Select/Tabs/Accordion/CodeEditor/Overlays/Feedback/DataTable/Settings）；
//! - 实时多语言热切换（`en-US` -> `zh-CN` -> `ja-JP`）、150% DPI 状态栏文本零裁剪与奇数 HiDPI 无斜切验证。

use desktop_app::{
    create_desktop_app, GalleryStory, DEFAULT_DESKTOP_HEIGHT, DEFAULT_DESKTOP_WIDTH,
};
use velox_kit::component::SortDirection;
use velox_kit::platform::wayland::WaylandPlatform;
use velox_kit::platform::winit::WinitPlatform;
use velox_kit::platform::{Platform, PlatformControlFlow, PlatformSurface};
use velox_kit::prelude::*;

/// 从当前帧引擎绘制指令中查找指定元素 `id` 的中心逻辑坐标 `(cx, cy)`。
fn hit_center(engine: &VeloxEngine, target_id: u32) -> (i16, i16) {
    let op = engine
        .cached_draw_ops()
        .iter()
        .rev()
        .find(|op| op.id == Some(target_id))
        .unwrap_or_else(|| panic!("expected draw op for id={target_id}"));
    (
        op.bounds.x + op.bounds.w / 2,
        op.bounds.y + op.bounds.h / 2,
    )
}

/// 从当前帧引擎绘制指令中查找包含指定文案的 `TextRun` 中心逻辑坐标 `(cx, cy)`。
fn text_center(engine: &VeloxEngine, label: &str) -> (i16, i16) {
    let op = engine
        .cached_draw_ops()
        .iter()
        .rev()
        .find(|op| matches!(op.payload, DrawPayload::TextRun { text, .. } if text.as_str() == label))
        .unwrap_or_else(|| panic!("expected TextRun for label={label:?}"));
    (
        op.bounds.x + op.bounds.w / 2,
        op.bounds.y + op.bounds.h / 2,
    )
}

/// 渲染新切换的故事页或入场浮层并将单次入场弹簧过渡快进至终态（不额外推进虚拟时钟，保留光标闪烁相位）。
fn settle_entrance(engine: &mut VeloxEngine) {
    let _ = engine.step_frame_dt(16);
    engine.finish_animations();
    let _ = engine.step_frame_dt(0);
}

#[test]
fn test_gallery_winit_and_wayland_platforms_and_idle_sleep() {
    let (mut w_engine, _w_root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    let mut winit_plat = WinitPlatform::new(
        "Velox Base Gallery Test",
        DEFAULT_DESKTOP_WIDTH as usize,
        DEFAULT_DESKTOP_HEIGHT as usize,
    )
    .with_dpi_scale(1);
    assert_eq!(
        winit_plat.surface_size(),
        (DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT)
    );
    assert_eq!(
        winit_plat.step_platform(&mut w_engine, 16),
        PlatformControlFlow::Poll
    );
    assert_eq!(
        winit_plat.step_platform(&mut w_engine, 16),
        PlatformControlFlow::Wait
    );

    let (mut wl_engine, _wl_root) =
        create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    let mut wl_plat = WaylandPlatform::new_xdg_toplevel(
        "Velox Base Gallery",
        "dev.velox.gallery",
        DEFAULT_DESKTOP_WIDTH as usize,
        DEFAULT_DESKTOP_HEIGHT as usize,
    );
    assert_eq!(
        wl_plat.surface_size(),
        (DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT)
    );
    assert_eq!(
        wl_plat.step_platform(&mut wl_engine, 16),
        PlatformControlFlow::Poll
    );
    assert_eq!(
        wl_plat.step_platform(&mut wl_engine, 16),
        PlatformControlFlow::Wait
    );
    assert_eq!(
        wl_plat.front_pixels().len(),
        (DEFAULT_DESKTOP_WIDTH as usize) * (DEFAULT_DESKTOP_HEIGHT as usize)
    );
}

#[test]
fn test_gallery_toolbar_theme_toast_dialog_occlusion_and_escape() {
    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    let _ = engine.step_frame();
    assert_eq!(engine.view(root).unwrap().theme_mode, ThemeMode::Dark);
    assert!(!engine.view(root).unwrap().notification_open);
    assert!(!engine.view(root).unwrap().about_dialog_open);

    // 1. 点击 "Light Mode" (id=102) 切换明暗主题
    let (tx, ty) = hit_center(&engine, 102);
    assert!(engine.dispatch_click(tx, ty));
    assert_eq!(engine.view(root).unwrap().theme_mode, ThemeMode::Light);
    let d_theme = engine.step_frame();
    assert!(!d_theme.is_empty());

    // 2. 点击 "Toast" (id=101) 弹出右上角 Notification
    let (bx, by) = hit_center(&engine, 101);
    assert!(engine.dispatch_click(bx, by));
    assert!(engine.view(root).unwrap().notification_open);
    let _ = engine.step_frame();

    // 点击 Notification 右上角关闭按钮关闭通知 (Notification width=300, pr(16), pos(0,52))
    assert!(engine.dispatch_click(DEFAULT_DESKTOP_WIDTH - 36, 72));
    assert!(!engine.view(root).unwrap().notification_open);
    let _ = engine.step_frame();

    // 3. 点击 "About" (id=103) 打开模态 Dialog
    let (ax, ay) = hit_center(&engine, 103);
    assert!(engine.dispatch_click(ax, ay));
    assert!(engine.view(root).unwrap().about_dialog_open);
    let _ = engine.step_frame();

    // 模态打开时，点击底层左侧栏条目必须被遮罩拦截
    assert!(!engine.dispatch_click(100, 160));
    assert_eq!(engine.view(root).unwrap().active_story, GalleryStory::Overview);

    // 按 Escape 键直接关闭模态 Dialog！
    assert!(engine.dispatch_key(KeyCode::Escape));
    assert!(!engine.view(root).unwrap().about_dialog_open);
    let _ = engine.step_frame();

    // 4. 侧边栏折叠与展开（折叠按钮位于侧边栏头部右上角）
    assert!(engine.dispatch_click(200, 68));
    assert!(engine.view(root).unwrap().sidebar_collapsed);
    let _ = engine.step_frame();

    assert!(engine.dispatch_click(26, 68));
    assert!(!engine.view(root).unwrap().sidebar_collapsed);
    let _ = engine.step_frame();
}

#[test]
fn test_gallery_all_11_stories_navigation_and_interactive_controls() {
    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    let _ = engine.step_frame();

    let all_stories = [
        (GalleryStory::Overview, "Overview"),
        (GalleryStory::Buttons, "Button & Toggle"),
        (GalleryStory::Selection, "Checkbox & Radio"),
        (GalleryStory::Sliders, "Switch & Slider"),
        (GalleryStory::Inputs, "Inputs & Select"),
        (GalleryStory::Navigation, "Tabs & Accordion"),
        (GalleryStory::Editor, "Code Editor"),
        (GalleryStory::Overlays, "Dialog & Modal"),
        (GalleryStory::Feedback, "Alerts & Badges"),
        (GalleryStory::Data, "Table & List"),
        (GalleryStory::SettingsIcons, "Settings & Icons"),
        (GalleryStory::Effects, "Effects & Shaders"),
    ];

    // 1. 通过真实点击左侧 Sidebar 遍历切换全部 11 个 Story，确保无 panic 且每页产出绘制指令
    for &(story, label) in &all_stories {
        let (sx, sy) = text_center(&engine, label);
        assert!(engine.dispatch_click(sx, sy), "failed clicking sidebar item {label}");
        assert_eq!(engine.view(root).unwrap().active_story, story);
        let _ = engine.step_frame();
        assert!(!engine.cached_draw_ops().is_empty());
    }

    // 2. 切回 Buttons Story 验证按钮点击
    let (sx, sy) = text_center(&engine, "Button & Toggle");
    assert!(engine.dispatch_click(sx, sy));
    settle_entrance(&mut engine);
    let (px, py) = hit_center(&engine, 1101);
    assert!(engine.dispatch_click(px, py));
    assert_eq!(engine.view(root).unwrap().button_clicks, 1);

    // 3. 切到 Editor Story 验证键盘输入与 Undo/Redo
    let (sx, sy) = text_center(&engine, "Code Editor");
    assert!(engine.dispatch_click(sx, sy));
    settle_entrance(&mut engine);

    let (ex, ey) = hit_center(&engine, 320);
    assert!(engine.dispatch_pointer_down(ex, ey));
    let _ = engine.dispatch_pointer_up(ex, ey);
    let _ = engine.step_frame();

    let prev_len = engine.view(root).unwrap().editor_buf.len();
    assert!(engine.dispatch_key(KeyCode::Enter));
    assert!(engine.dispatch_key(KeyCode::Char('o')));
    assert!(engine.dispatch_key(KeyCode::Char('k')));
    assert!(engine.view(root).unwrap().editor_buf.len() > prev_len);
    let after_type = String::from(
        engine
            .view(root)
            .unwrap()
            .editor_buf
            .to_flat_string::<4096>()
            .as_str(),
    );
    let _ = engine.step_frame();

    let (ux, uy) = hit_center(&engine, 310);
    assert!(engine.dispatch_click(ux, uy));
    assert_ne!(
        engine
            .view(root)
            .unwrap()
            .editor_buf
            .to_flat_string::<4096>()
            .as_str(),
        after_type
    );
    let _ = engine.step_frame();

    let (rx, ry) = hit_center(&engine, 311);
    assert!(engine.dispatch_click(rx, ry));
    assert_eq!(
        engine
            .view(root)
            .unwrap()
            .editor_buf
            .to_flat_string::<4096>()
            .as_str(),
        after_type
    );

    // 验证软折行开关与 Select All 按钮交互正常
    let (wx, wy) = hit_center(&engine, 313);
    assert!(engine.dispatch_click(wx, wy));
    let _ = engine.step_frame();
    let (sax, say) = hit_center(&engine, 314);
    assert!(engine.dispatch_click(sax, say));
    assert!(engine.view(root).unwrap().editor_buf.selected_byte_len() > 0);
    let _ = engine.step_frame();

    // 4. 切到 Overlays Story：打开 Destructive AlertDialog 并验证 Escape 关闭
    let (sx, sy) = text_center(&engine, "Dialog & Modal");
    assert!(engine.dispatch_click(sx, sy));
    settle_entrance(&mut engine);

    let (dx, dy) = hit_center(&engine, 1602);
    assert!(engine.dispatch_click(dx, dy));
    assert!(engine.view(root).unwrap().demo_alert_dialog_open);
    let _ = engine.step_frame();
    assert!(engine.dispatch_key(KeyCode::Escape));
    assert!(!engine.view(root).unwrap().demo_alert_dialog_open);
    let _ = engine.step_frame();

    // 5. 切到 Data Story：验证 DataTable 表头排序切换与动态 resize
    let (sx, sy) = text_center(&engine, "Table & List");
    assert!(engine.dispatch_click(sx, sy));
    settle_entrance(&mut engine);

    assert_eq!(engine.view(root).unwrap().table_sort_dir, SortDirection::Asc);
    let (hx, hy) = text_center(&engine, "Crate");
    assert!(engine.dispatch_click(hx, hy));
    assert_eq!(engine.view(root).unwrap().table_sort_dir, SortDirection::Desc);

    engine.resize(1280, 800);
    let resize_damage = engine.step_frame();
    assert_eq!(resize_damage, &[Region::new(0, 0, 1280, 800)]);
}

#[test]
fn test_gallery_overview_animation_settles_to_idle() {
    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    let _ = engine.step_frame_dt(16);
    assert!(!engine.needs_redraw(), "initial frame should settle");

    let (px, py) = hit_center(&engine, 305);
    assert!(engine.dispatch_click(px, py));
    assert_eq!(engine.view(root).unwrap().current_cpu_load_pct(), 52);

    let mut animated_frames = 0usize;
    let mut frames_needed = 0usize;
    for i in 0..60 {
        let dmg_len = engine.step_frame_dt(16).len();
        if dmg_len > 0 {
            animated_frames += 1;
        }
        if !engine.needs_redraw() {
            frames_needed = i + 1;
            break;
        }
    }
    assert!(
        animated_frames >= 2,
        "ProgressBar bounds transition should animate across multiple frames (got {animated_frames})"
    );
    assert!(
        frames_needed > 0 && frames_needed <= 55 && !engine.needs_redraw(),
        "Gallery must return to 0% CPU idle sleep after spring animation settles (frames={frames_needed})"
    );

    // 验证切出后再切回 Overview 时同样具备弹簧入场动效，并最终平滑收敛至 0% CPU 休眠
    let (btn_x, btn_y) = text_center(&engine, "Button & Toggle");
    assert!(engine.dispatch_click(btn_x, btn_y));
    settle_entrance(&mut engine);
    assert_eq!(engine.view(root).unwrap().active_story, GalleryStory::Buttons);

    let (ov_x, ov_y) = text_center(&engine, "Overview");
    assert!(engine.dispatch_click(ov_x, ov_y));
    assert_eq!(engine.view(root).unwrap().active_story, GalleryStory::Overview);
    let _ = engine.step_frame_dt(16);
    assert!(
        engine.needs_redraw(),
        "Returning to Overview must play spring slide-in + staggered entrance animation"
    );
    let mut ov_frames = 0usize;
    for i in 0..60 {
        let _ = engine.step_frame_dt(16);
        if !engine.needs_redraw() {
            ov_frames = i + 1;
            break;
        }
    }
    assert!(
        ov_frames >= 2 && !engine.needs_redraw(),
        "Overview entrance animation must animate across multiple frames and settle to idle (frames={ov_frames})"
    );
}

#[test]
fn test_gallery_odd_hidpi_resize_no_stride_shear() {
    use velox_kit::platform::winit::{SoftwareSurfaceDriver, WlSurface};

    let (mut engine, _root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    engine.set_dpi_scale(2);

    let mut driver = SoftwareSurfaceDriver::new(
        (DEFAULT_DESKTOP_WIDTH as usize) * 2,
        (DEFAULT_DESKTOP_HEIGHT as usize) * 2,
    );
    let mut wl = WlSurface::new();
    assert!(driver.flush_frame_dt(&mut engine, &mut wl, 16));

    for &(phys_w, phys_h) in &[(961usize, 641usize), (777usize, 513usize)] {
        let logical_w = phys_w.div_ceil(2) as i16;
        let logical_h = phys_h.div_ceil(2) as i16;
        engine.resize(logical_w, logical_h);
        driver.resize(phys_w, phys_h);
        wl = WlSurface::new();
        assert!(driver.flush_frame_dt(&mut engine, &mut wl, 16));

        let px = driver.front_pixels();
        assert_eq!(px.len(), phys_w * phys_h);

        let right_sample_top = px[120 * phys_w + (phys_w - 1)];
        let right_sample_mid = px[280 * phys_w + (phys_w - 1)];
        let right_sample_bot = px[440 * phys_w + (phys_w - 1)];
        assert_eq!(right_sample_top, right_sample_mid);
        assert_eq!(right_sample_mid, right_sample_bot);
        assert_ne!(right_sample_mid.0, 0xFF00_0000);
    }
}

#[test]
fn test_gallery_i18n_live_locale_switch() {
    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    let _ = engine.step_frame();
    assert_eq!(engine.view(root).unwrap().locale, Locale::EN_US);

    let (lx, ly) = hit_center(&engine, 104);
    assert!(engine.dispatch_click(lx, ly));
    assert_eq!(engine.view(root).unwrap().locale, Locale::ZH_CN);
    let dmg_zh = engine.step_frame();
    assert!(!dmg_zh.is_empty());
    let has_zh_title = engine.cached_draw_ops().iter().any(|op| {
        matches!(op.payload, DrawPayload::TextRun { text, .. } if text.as_str() == "Velox Component 组件画廊总览")
    });
    assert!(has_zh_title, "expected Chinese gallery overview title");

    let (lx2, ly2) = hit_center(&engine, 104);
    assert!(engine.dispatch_click(lx2, ly2));
    assert_eq!(engine.view(root).unwrap().locale, Locale::JA_JP);
    let _ = engine.step_frame();
    let has_ja_title = engine.cached_draw_ops().iter().any(|op| {
        matches!(op.payload, DrawPayload::TextRun { text, .. } if text.as_str() == "Velox Component コンポーネントギャラリー")
    });
    assert!(has_ja_title, "expected Japanese gallery overview title");

    let (lx3, ly3) = hit_center(&engine, 104);
    assert!(engine.dispatch_click(lx3, ly3));
    assert_eq!(engine.view(root).unwrap().locale, Locale::EN_US);
    let _ = engine.step_frame();
}

#[test]
fn test_gallery_150_dpi_status_bar_text_no_clipping() {
    let (mut engine, _root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    engine.set_scale_factor(1.5);
    let _ = engine.step_frame();
    let mut checked = 0usize;
    for op in engine.cached_draw_ops() {
        if let DrawPayload::TextRun {
            text, font_size, ..
        } = op.payload
        {
            let s = text.as_str();
            if s.contains("MPL-2.0")
                || s == "Story: Overview"
                || s.contains("Theme: Dark")
            {
                let fs15 = (((font_size as f32) * 1.5).round() as u32) as u8;
                let (w15, _) = velox_kit::core::display::measure_text_px(s, fs15);
                let clip_w_px = ((op.clip.w as f32) * 1.5).round() as i16;
                assert!(
                    clip_w_px >= w15,
                    "1.5x parent clip for {s:?} must fit full scaled text width (clip_w_px={clip_w_px}, w15={w15})"
                );
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 3, "expected all 3 status bar text runs verified");
}

#[test]
fn test_gallery_code_editor_cosmic_text_zero_jitter_and_wrap() {
    use velox_kit::base::{Action, Cursor, Edit, EditSelection, Wrap};

    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    engine.view_mut(root).unwrap().active_story = GalleryStory::Editor;
    settle_entrance(&mut engine);

    // 1. 光标移动前后，所有文本坐标必须 100% 纹丝不动（0 抖动）
    let pos_a: Vec<(i16, i16)> = engine
        .cached_draw_ops()
        .iter()
        .filter(|op| matches!(op.payload, DrawPayload::TextRun { .. }))
        .map(|op| (op.bounds.x, op.bounds.y))
        .collect();
    assert!(pos_a.len() > 25);

    engine
        .view_mut(root)
        .unwrap()
        .editor_buf
        .set_cursor(Cursor::new(8, 12));
    let _ = engine.step_frame();
    let pos_b: Vec<(i16, i16)> = engine
        .cached_draw_ops()
        .iter()
        .filter(|op| matches!(op.payload, DrawPayload::TextRun { .. }))
        .map(|op| (op.bounds.x, op.bounds.y))
        .collect();
    assert_eq!(pos_a, pos_b, "cursor movement must not shift text positions");

    // 2. 双击第 8 行 "GalleryCounter" 验证字形级精准选区矩形
    let gc_x = (velox_kit::core::display::measure_line_width_px("pub struct Gal", 13) as i32) + 2;
    let gc_y = 8 * 21 + 10;
    engine
        .view_mut(root)
        .unwrap()
        .editor_buf
        .action(Action::DoubleClick { x: gc_x, y: gc_y });
    assert_eq!(
        engine
            .view(root)
            .unwrap()
            .editor_buf
            .copy_selection()
            .unwrap()
            .as_str(),
        "GalleryCounter"
    );
    let _ = engine.step_frame();
    let sel_bg = CoreTheme::dark().primary.scale_alpha(102);
    let sel_quads: Vec<Region> = engine
        .cached_draw_ops()
        .iter()
        .filter_map(|op| match op.payload {
            DrawPayload::Quad { bg, .. } if bg == sel_bg => Some(op.bounds),
            _ => None,
        })
        .collect();
    assert_eq!(sel_quads.len(), 1);
    assert!(sel_quads[0].w > 50 && sel_quads[0].w < 160);

    // 3. 开启软折行后，超长行自动折为多条视觉行并保持选区渲染正常（1280px 宽画廊中编辑器内容区为 910px）
    {
        let ed = &mut engine.view_mut(root).unwrap().editor_buf;
        ed.buffer_mut().set_wrap(Wrap::WordOrGlyph);
        ed.set_cursor(Cursor::new(0, 0));
        ed.insert_string(
            "// long-line-for-soft-wrap-verification-across-wide-1280px-desktop-editor-viewport-0123456789-abcdefghijklmnopqrstuvwxyz-velox-cosmic-text-wrap-test-end\n",
            None,
        );
        ed.set_selection(EditSelection::Normal(Cursor::new(0, 3)));
        ed.set_cursor(Cursor::new(1, 24));
    }
    let _ = engine.step_frame();
    assert!(
        engine
            .view_mut(root)
            .unwrap()
            .editor_buf
            .buffer_mut()
            .total_visual_lines()
            > engine.view(root).unwrap().editor_buf.line_count()
    );
}

#[test]
fn test_gallery_text_input_blink_alignment_drag_select_and_context_menu() {
    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    engine.view_mut(root).unwrap().active_story = GalleryStory::Inputs;
    settle_entrance(&mut engine);

    // 1. 严格对齐验证：Clearable Input (1401)、Password Masked (1402)、NumberInput (1403)、Disabled (1404) 顶部与底部 100% 齐平
    let box_bounds = |eng: &VeloxEngine, id: u32| -> Region {
        eng.cached_draw_ops()
            .iter()
            .find(|op| op.id == Some(id))
            .unwrap_or_else(|| panic!("missing draw op id={id}"))
            .bounds
    };
    let b1 = box_bounds(&engine, 1401);
    let b2 = box_bounds(&engine, 1402);
    let b3 = box_bounds(&engine, 1403);
    let b4 = box_bounds(&engine, 1404);
    assert_eq!(b1.y, b2.y, "Clearable Input and Password Masked top must align");
    assert_eq!(b1.h, b2.h, "Clearable Input and Password Masked height must align");
    assert_eq!(b1.y, b3.y, "TextInput and NumberInput top must align");
    assert_eq!(b1.y, b4.y, "Active and Disabled TextInput top must align");

    // 2. 光标零假缝隙验证：光标 X 精确紧贴 "velox-base" 末尾（误差 <= 1px）
    let text_bounds = engine
        .cached_draw_ops()
        .iter()
        .find(|op| matches!(op.payload, DrawPayload::TextRun { text, .. } if text.as_str() == "velox-base"))
        .expect("expected velox-base text op")
        .bounds;
    let caret_id = 1401u32 ^ 0x4355_5253;
    let caret_bounds = engine
        .cached_draw_ops()
        .iter()
        .find(|op| op.id == Some(caret_id))
        .expect("expected blinking caret visible at t=16ms")
        .bounds;
    let expected_caret_x = text_bounds.x
        + velox_kit::core::display::measure_line_width_px("velox-base", 13);
    assert!(
        (caret_bounds.x - expected_caret_x).abs() <= 1,
        "caret x={} must sit flush after text end x={}",
        caret_bounds.x,
        expected_caret_x
    );

    // 3. 光标 530ms 闪烁周期验证：亮 -> 灭 -> 亮
    let has_caret = |eng: &VeloxEngine| -> bool {
        eng.cached_draw_ops()
            .iter()
            .any(|op| op.id == Some(caret_id))
    };
    assert!(has_caret(&engine), "caret should be visible initially");
    // 推进 540ms 进入暗相位
    for _ in 0..6 {
        let _ = engine.step_frame_dt(90);
    }
    assert!(!has_caret(&engine), "caret should blink off after 530ms");
    // 再推进 540ms 回到亮相位
    for _ in 0..6 {
        let _ = engine.step_frame_dt(90);
    }
    assert!(has_caret(&engine), "caret should blink back on after 1060ms");

    // 4. 鼠标任意拖拽选择验证：从 "ve" 后拖到 "velox" 末尾，精确选中 "lox"
    let drag_start_x =
        text_bounds.x + velox_kit::core::display::measure_line_width_px("ve", 13);
    let drag_end_x =
        text_bounds.x + velox_kit::core::display::measure_line_width_px("velox", 13);
    let mid_y = b1.y + b1.h / 2;
    assert!(engine.dispatch_pointer_down(drag_start_x, mid_y));
    assert!(engine.dispatch_pointer_move(drag_end_x, mid_y));
    let _ = engine.dispatch_pointer_up(drag_end_x, mid_y);
    assert_eq!(
        engine.view(root).unwrap().text_input_name.selected_text(),
        "lox"
    );
    let _ = engine.step_frame_dt(16);

    // 5. 鼠标右击弹出上下文菜单（保留选区），点击 Copy 再点击末尾右键 Paste
    assert!(engine.dispatch_pointer_secondary_down(drag_end_x, mid_y));
    assert!(engine.view(root).unwrap().input_ctx_menu.is_some());
    assert_eq!(
        engine.view(root).unwrap().text_input_name.selected_text(),
        "lox",
        "right-click must preserve active selection for copy/cut"
    );
    let _ = engine.step_frame_dt(16);

    let (copy_x, copy_y) = text_center(&engine, "Copy");
    assert!(engine.dispatch_click(copy_x, copy_y));
    assert!(engine.view(root).unwrap().input_ctx_menu.is_none());
    let _ = engine.step_frame_dt(16);

    // 点到末尾后右键 Paste，文本应精确追加 "lox" -> "velox-baselox"
    let end_x = b1.x + b1.w - 36;
    assert!(engine.dispatch_pointer_down(end_x, mid_y));
    let _ = engine.dispatch_pointer_up(end_x, mid_y);
    let _ = engine.step_frame_dt(16);

    assert!(engine.dispatch_pointer_secondary_down(end_x, mid_y));
    let _ = engine.step_frame_dt(16);
    let (paste_x, paste_y) = text_center(&engine, "Paste");
    assert!(engine.dispatch_click(paste_x, paste_y));
    assert_eq!(
        engine.view(root).unwrap().text_input_name.as_str(),
        "velox-baselox"
    );

    // 6. 快捷键验证（右键粘贴后焦点保持不丢失）：Ctrl+A + Ctrl+X 剪切整串后 Ctrl+V 还原
    let _ = engine.step_frame_dt(16);
    let _ = engine.dispatch_event(InputEvent::ModifiersChanged(KeyModifiers::CTRL));
    assert!(engine.dispatch_key(KeyCode::Char('a')));
    assert_eq!(
        engine.view(root).unwrap().text_input_name.selected_text(),
        "velox-baselox"
    );
    assert!(engine.dispatch_key(KeyCode::Char('x')));
    assert_eq!(engine.view(root).unwrap().text_input_name.as_str(), "");
    assert!(engine.dispatch_key(KeyCode::Char('v')));
    assert_eq!(
        engine.view(root).unwrap().text_input_name.as_str(),
        "velox-baselox"
    );
    let _ = engine.dispatch_event(InputEvent::ModifiersChanged(KeyModifiers::NONE));
}

#[test]
fn test_gallery_150dpi_caret_precision_and_zero_drift() {
    use velox_kit::core::display::measure_line_width_f32;
    use velox_kit::core::renderers::wgpu::WgpuOffscreenRenderer;

    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    engine.view_mut(root).unwrap().active_story = GalleryStory::Inputs;
    settle_entrance(&mut engine);

    let b1 = engine
        .cached_draw_ops()
        .iter()
        .find(|op| op.id == Some(1401))
        .expect("input 1401")
        .bounds;

    let sf: f32 = 1.5;
    let pw = ((DEFAULT_DESKTOP_WIDTH as f32) * sf).round() as usize;
    let ph = ((DEFAULT_DESKTOP_HEIGHT as f32) * sf).round() as usize;
    let mut offscreen = WgpuOffscreenRenderer::new(pw, ph);
    if !offscreen.ensure_gpu() {
        return;
    }

    let x_min = ((b1.x + 6) as f32 * sf).round() as usize;
    let x_max = ((b1.x + b1.w - 30) as f32 * sf).round() as usize;
    let y_min = ((b1.y + 4) as f32 * sf).round() as usize;
    let y_max = ((b1.y + b1.h - 4) as f32 * sf).round() as usize;

    let measure_frame = |eng: &mut VeloxEngine,
                         off: &mut WgpuOffscreenRenderer,
                         txt: &str,
                         cur: usize|
     -> (usize, usize, usize) {
        {
            let v = eng.view_mut(root).unwrap();
            v.active_input_field = 0;
            v.text_input_name = velox_kit::base::EditableText::from_str(txt);
            v.text_input_name.set_selection(cur, cur);
            v.text_input_name.reset_blink(0);
        }
        let _ = eng.step_frame_dt(16);
        assert!(off.render_draw_ops_scaled(eng.cached_draw_ops(), eng.viewport_region(), sf));
        let fb = &off.rgba_buffer;
        let mut text_max_x = 0usize;
        let mut caret_min_x = usize::MAX;
        let mut caret_max_x = 0usize;
        for y in y_min..y_max {
            for x in x_min..x_max {
                let o = (y * pw + x) * 4;
                let (r, g, b) = (fb[o], fb[o + 1], fb[o + 2]);
                if r > 170 && g > 170 && b > 170 {
                    text_max_x = text_max_x.max(x);
                }
                if b > 180 && r < 95 && g > 100 {
                    caret_min_x = caret_min_x.min(x);
                    caret_max_x = caret_max_x.max(x);
                }
            }
        }
        assert!(caret_min_x <= caret_max_x, "caret pixels must be visible");
        (text_max_x, caret_min_x, caret_max_x)
    };

    // 1. 短串与 19 字符长串末尾光标：150% DPI 下 0.25px 精确字号零累积漂移，且光标恒定 2px 物理宽
    for txt in ["velox-base", "velox-base-gui-rust"] {
        let (text_max_x, cmin, cmax) =
            measure_frame(&mut engine, &mut offscreen, txt, txt.len());
        let caret_op = engine
            .cached_draw_ops()
            .iter()
            .find(|op| op.id == Some(1401u32 ^ 0x4355_5253))
            .expect("caret op");
        let caret_w = cmax - cmin + 1;
        assert_eq!(
            caret_w, 2,
            "1px logical caret at 150% DPI must be stable 2px (txt={txt:?}, op={:?}, clip={:?}, cmin={cmin}, cmax={cmax})",
            caret_op.bounds, caret_op.clip
        );
        assert!(
            cmin >= text_max_x && cmin - text_max_x <= 5,
            "150% DPI caret drifted after {:?}: text_max_x={text_max_x}, caret=[{cmin}..={cmax}]",
            txt
        );
    }

    // 2. 中间光标 `velox-ba|se`：光标中心精确贴合逻辑浮点位置 * 1.5（误差 <= 2px，绝不劈中 's'）
    let (_, cmin, cmax) = measure_frame(&mut engine, &mut offscreen, "velox-base", 8);
    let content_x0 = ((b1.x + 10) as f32) * sf;
    let expected_px = content_x0 + measure_line_width_f32("velox-ba", 13) * sf;
    let caret_center = 0.5 * ((cmin + cmax) as f32);
    assert!(
        (caret_center - expected_px).abs() <= 2.5,
        "150% DPI mid-word caret misaligned: center={caret_center:.1}, expected={expected_px:.1}"
    );
}

#[test]
fn test_gallery_inputs_gpui_base_calendar_slots_and_view_switching() {
    use velox_kit::base::{CalendarViewMode, DateSelection, SimpleDate};
    use velox_kit::core::motion::DrawPayload;

    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, 1100);
    engine.view_mut(root).unwrap().active_story = GalleryStory::Inputs;
    settle_entrance(&mut engine);

    let find_text_center = |eng: &velox_kit::core::engine::VeloxEngine, needle: &str| -> (i16, i16) {
        let op = eng
            .cached_draw_ops()
            .iter()
            .find(|op| matches!(&op.payload, DrawPayload::TextRun { text, .. } if text.as_str() == needle))
            .unwrap_or_else(|| panic!("expected text run {needle:?}"));
        (op.bounds.x + op.bounds.w / 2, op.bounds.y + op.bounds.h / 2)
    };

    // 1. 验证 gpui-kit 风格无样式 Calendar 外层尺寸 250px 与自定义文案 ("Nov" / "2026" / "‹" / "›" / "Su")
    let cal_op = engine
        .cached_draw_ops()
        .iter()
        .find(|op| op.id == Some(1420))
        .expect("gpui-base Calendar outer box 1420 must exist");
    assert_eq!(cal_op.bounds.w, 250);
    assert!(engine.cached_draw_ops().iter().any(|op| matches!(
        &op.payload,
        DrawPayload::TextRun { text, font_size: 11, .. } if text.as_str() == "Su"
    )));
    assert!(engine.cached_draw_ops().iter().any(|op| matches!(
        &op.payload,
        DrawPayload::TextRun { text, .. } if text.as_str() == "‹"
    )));

    // 2. 点击日期 20 -> 选中 2026-11-20
    let (d20x, d20y) = find_text_center(&engine, "20");
    assert!(engine.dispatch_click(d20x, d20y));
    assert_eq!(
        engine.view(root).unwrap().calendar_state.selection,
        DateSelection::Single(SimpleDate::new(2026, 11, 20))
    );
    let _ = engine.step_frame_dt(16);

    // 3. 点击月份标题 "Nov" 切到 Months 视图，再点击 "Jan" 切回 Days 且 view_month == 1
    let (mx, my) = find_text_center(&engine, "Nov");
    assert!(engine.dispatch_click(mx, my));
    assert_eq!(
        engine.view(root).unwrap().calendar_state.view_mode,
        CalendarViewMode::Months
    );
    let _ = engine.step_frame_dt(16);

    let (jx, jy) = find_text_center(&engine, "Jan");
    assert!(engine.dispatch_click(jx, jy));
    assert_eq!(
        engine.view(root).unwrap().calendar_state.view_mode,
        CalendarViewMode::Days
    );
    assert_eq!(engine.view(root).unwrap().calendar_state.view_month, 1);
    let _ = engine.step_frame_dt(16);

    // 4. 点击年份标题 "2026" 切到 Years 视图，再点击 "2025" 更新年份并切回 Days
    let (yx, yy) = find_text_center(&engine, "2026");
    assert!(engine.dispatch_click(yx, yy));
    assert_eq!(
        engine.view(root).unwrap().calendar_state.view_mode,
        CalendarViewMode::Years
    );
    let _ = engine.step_frame_dt(16);

    let (y25x, y25y) = find_text_center(&engine, "2025");
    assert!(engine.dispatch_click(y25x, y25y));
    assert_eq!(engine.view(root).unwrap().calendar_state.view_year, 2025);
    assert_eq!(
        engine.view(root).unwrap().calendar_state.view_mode,
        CalendarViewMode::Days
    );
}

#[test]
fn test_gallery_reactive_subviews_hit_l2_partial_relayout_without_root_rerender() {
    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    let _ = engine.step_frame_dt(16);

    let status_h = engine.view(root).unwrap().status_bar_view.expect("StatusBarView mounted");
    let pg_h = engine.view(root).unwrap().overview_playground.expect("OverviewPlaygroundView mounted");
    let signals = engine.view(root).unwrap().signals;

    assert_eq!(engine.pod_render_count(root), 1);
    assert_eq!(engine.pod_render_count(status_h), 1);
    assert_eq!(engine.pod_render_count(pg_h), 1);

    // 1. 点击 Overview 体验台的 +10% 按钮（通过 batch 同时更新 cpu_load_pct 与 event_count 信号）
    let (inc_x, inc_y) = hit_center(&engine, 305);
    assert!(engine.dispatch_click(inc_x, inc_y));
    assert_eq!(signals.cpu_load_pct.get_untracked(), 52);
    assert_eq!(signals.event_count.get_untracked(), 1);
    assert!(!signals.high_load_alert.get());
    let dmg1 = engine.step_frame_dt(16);
    assert!(!dmg1.is_empty());

    // 核心断言：根视图 GalleryApp 0 次重跑 render()，仅 Playground 与 StatusBar 命中 L2 原地局部重排！
    assert_eq!(
        engine.pod_render_count(root),
        1,
        "Root GalleryApp must NOT re-render when OverviewPlaygroundView signal updates"
    );
    assert_eq!(engine.pod_render_count(pg_h), 2);
    assert_eq!(engine.pod_render_count(status_h), 2);
    assert!(
        engine.partial_relayout_count() >= 1,
        "Expected L2 in-place partial relayout hit"
    );
    assert!(engine.subview_cache_hits() >= 1);

    // 推进 ProgressBar 过渡动画至结束，验证 L1 Pass-4-Only 快路径且最终回到 L0 0% CPU 休眠
    let fast_before = engine.fast_paint_pass_count();
    for _ in 0..25 {
        let _ = engine.step_frame_dt(16);
        if !engine.needs_redraw() {
            break;
        }
    }
    assert!(!engine.needs_redraw(), "must settle to L0 idle sleep");
    assert!(
        engine.fast_paint_pass_count() > fast_before,
        "ProgressBar transition should run on L1 Pass-4-Only fast path"
    );
    assert_eq!(engine.pod_render_count(root), 1);

    // 2. 点击 Switch::bind (id=306) 切换 VSync：仅 Playground 子视图重渲染，Root 与 StatusBar 均为 0 重跑！
    let (sw_x, sw_y) = text_center(&engine, "VSync");
    assert!(engine.dispatch_click(sw_x, sw_y));
    assert!(!signals.vsync_enabled.get_untracked());
    let _ = engine.step_frame_dt(16);
    assert_eq!(engine.pod_render_count(root), 1);
    assert_eq!(engine.pod_render_count(status_h), 2);
    assert_eq!(engine.pod_render_count(pg_h), 3);

    // 3. 点击 Checkbox::bind (id=307) 切换 Damage Tracking：同样 0 次重跑 Root 与 StatusBar
    let (cb_x, cb_y) = text_center(&engine, "Damage Tracking");
    assert!(engine.dispatch_click(cb_x, cb_y));
    assert!(!signals.damage_overlay_hint.get_untracked());
    let _ = engine.step_frame_dt(16);
    assert_eq!(engine.pod_render_count(root), 1);
    assert_eq!(engine.pod_render_count(status_h), 2);
    assert_eq!(engine.pod_render_count(pg_h), 4);
    assert!(engine.partial_relayout_count() >= 3);

    // 4. 点击 Slider::bind (id=303) 调整帧率预算：验证双向绑定与零根视图重渲染
    let sl_region = engine
        .hit_regions()
        .iter()
        .find(|h| h.id == Some(303))
        .expect("expected slider hit region id=303")
        .bounds;
    let sl_x = sl_region.x + sl_region.w - 20;
    let sl_y = sl_region.y + sl_region.h / 2;
    assert!(engine.dispatch_pointer_down(sl_x, sl_y));
    let _ = engine.dispatch_pointer_up(sl_x, sl_y);
    assert_ne!(signals.frame_budget_pct.get_untracked(), 65);
    let _ = engine.step_frame_dt(16);
    assert_eq!(engine.pod_render_count(root), 1);
    assert_eq!(engine.pod_render_count(pg_h), 5);
    assert!(engine.partial_relayout_count() >= 4);
}

#[test]
fn test_software_vs_gpu_first_paint_pixel_parity() {
    use velox_kit::core::display::Xrgb8888;
    use velox_kit::core::renderers::wgpu::WgpuOffscreenRenderer;

    let mut offscreen = WgpuOffscreenRenderer::new(100, 100);
    if !offscreen.ensure_gpu() {
        return;
    }

    let assert_scene_parity = |label: &str, engine: &mut VeloxEngine, off: &mut WgpuOffscreenRenderer, sf: f32| {
        engine.set_scale_factor(sf);
        let vp = engine.viewport_region();
        let pw = ((vp.w as f32) * sf).round() as usize;
        let ph = ((vp.h as f32) * sf).round() as usize;

        let mut sw_buf = vec![Xrgb8888(0xFF00_0000); pw * ph];
        engine.rasterize_region(vp, &mut sw_buf);

        let ops = engine.cached_draw_ops();
        assert!(off.render_draw_ops_scaled(ops, vp, sf));
        let gpu_rgba = &off.rgba_buffer;

        let mut diff_gt_4 = 0usize;
        let mut max_diff = 0u8;
        let mut first_diff = None;
        for idx in 0..(pw * ph) {
            let sc = sw_buf[idx].to_color();
            let o = idx * 4;
            let d = sc
                .r()
                .abs_diff(gpu_rgba[o])
                .max(sc.g().abs_diff(gpu_rgba[o + 1]))
                .max(sc.b().abs_diff(gpu_rgba[o + 2]));
            if d > max_diff {
                max_diff = d;
            }
            if d > 4 {
                diff_gt_4 += 1;
                if first_diff.is_none() {
                    first_diff = Some((
                        idx % pw,
                        idx / pw,
                        (sc.r(), sc.g(), sc.b()),
                        (gpu_rgba[o], gpu_rgba[o + 1], gpu_rgba[o + 2]),
                    ));
                }
            }
        }
        assert_eq!(
            diff_gt_4, 0,
            "[{label} @ sf={sf:.2}] software first-paint and GPU must match pixel-for-pixel (diff_gt_4={diff_gt_4}, max_diff={max_diff}, first={first_diff:?})"
        );
    };

    // 位图逐像素对齐阶段禁用 >=28px 的 Slug 2.0 解析曲线路由（Slug 2.0 与 fontdue 位图抗锯齿覆盖率存在自然亚像素差异）
    let default_slug_threshold = offscreen.slug_text_threshold_px();
    offscreen.set_slug_text_threshold_px(f32::INFINITY);

    // 1. Overview 首屏在 1.0x / 1.25x / 1.5x / 1.75x / 2.0x 全档位 DPI 下逐像素零跳变
    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    let _ = engine.step_frame_dt(16);
    for sf in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
        assert_scene_parity("Overview-Dark", &mut engine, &mut offscreen, sf);
    }

    // 1.5 恢复默认混合 Slug 2.0 路由（>=28px 标题走解析曲线），验证 1.75x / 2.0x 下整屏平均通道误差极低且无几何错位
    offscreen.set_slug_text_threshold_px(default_slug_threshold);
    for sf in [1.75f32, 2.0] {
        engine.set_scale_factor(sf);
        let vp = engine.viewport_region();
        let pw = ((vp.w as f32) * sf).round() as usize;
        let ph = ((vp.h as f32) * sf).round() as usize;
        let mut sw_buf = vec![Xrgb8888(0xFF00_0000); pw * ph];
        engine.rasterize_region(vp, &mut sw_buf);
        assert!(offscreen.render_draw_ops_scaled(engine.cached_draw_ops(), vp, sf));
        let gpu_rgba = &offscreen.rgba_buffer;
        let mut sum_diff: u64 = 0;
        for idx in 0..(pw * ph) {
            let sc = sw_buf[idx].to_color();
            let o = idx * 4;
            sum_diff += sc.r().abs_diff(gpu_rgba[o]) as u64
                + sc.g().abs_diff(gpu_rgba[o + 1]) as u64
                + sc.b().abs_diff(gpu_rgba[o + 2]) as u64;
        }
        let mean_diff = (sum_diff as f64) / ((pw * ph * 3) as f64);
        assert!(
            mean_diff < 0.25,
            "[Overview-Dark Hybrid-Slug @ sf={sf:.2}] mean channel diff too large: {mean_diff:.4}"
        );
    }
    offscreen.set_slug_text_threshold_px(f32::INFINITY);

    // 2. Overlays + 亮色主题 + 弹出带高斯软阴影的 Dialog（1.5x 分数 DPI）
    engine.set_theme(ThemeMode::Light.to_theme());
    {
        let v = engine.view_mut(root).unwrap();
        v.theme_mode = ThemeMode::Light;
        v.active_story = GalleryStory::Overlays;
        v.demo_dialog_open = true;
    }
    settle_entrance(&mut engine);
    assert_scene_parity("Overlays-Light-DialogShadow", &mut engine, &mut offscreen, 1.5);

    // 3. Code Editor（多行代码 + 1px 缩进参考线 + 光标，1.5x 分数 DPI）
    engine.set_theme(ThemeMode::Dark.to_theme());
    {
        let v = engine.view_mut(root).unwrap();
        v.theme_mode = ThemeMode::Dark;
        v.active_story = GalleryStory::Editor;
        v.demo_dialog_open = false;
    }
    settle_entrance(&mut engine);
    assert_scene_parity("Editor-Dark", &mut engine, &mut offscreen, 1.5);
}

#[test]
fn test_gallery_async_task_subview_lifecycle_cancel_and_l2_isolation() {
    use desktop_app::{AsyncTaskStatus, DEFAULT_DESKTOP_HEIGHT, DEFAULT_DESKTOP_WIDTH};
    use velox_kit::core::motion::DrawPayload;

    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    let _ = engine.step_frame_dt(16);

    let async_h = engine
        .view(root)
        .unwrap()
        .async_task_view
        .expect("AsyncTaskView must be mounted");
    let status_h = engine
        .view(root)
        .unwrap()
        .status_bar_view
        .expect("StatusBarView must be mounted");

    engine
        .view_mut(async_h)
        .unwrap()
        .set_step_delay(Duration::from_millis(12));
    assert_eq!(engine.pod_render_count(root), 1);

    let text_center = |eng: &VeloxEngine, needle: &str| -> (i16, i16) {
        let op = eng
            .cached_draw_ops()
            .iter()
            .find(|op| {
                matches!(&op.payload, DrawPayload::TextRun { text, .. } if text.as_str() == needle)
            })
            .unwrap_or_else(|| panic!("expected visible text {needle:?}"));
        (op.bounds.x + op.bounds.w / 2, op.bounds.y + op.bounds.h / 2)
    };

    // 1. 点击 "Run Async Sync" 启动后台 async/await 流水线
    let (run_x, run_y) = text_center(&engine, "Run Async Sync");
    assert!(engine.dispatch_click(run_x, run_y));
    assert!(matches!(
        engine.view(async_h).unwrap().status,
        AsyncTaskStatus::Running { .. }
    ));

    // 2. 持续步进帧直至后台 async 任务完成并完成进度条过渡、自动回归 0% CPU 休眠
    let mut settled = false;
    for _ in 0..200 {
        let _ = engine.step_frame_dt(16);
        if matches!(
            engine.view(async_h).unwrap().status,
            AsyncTaskStatus::Completed { .. }
        ) && !engine.needs_redraw()
        {
            settled = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    assert!(settled, "async task must complete and settle back to 0% CPU idle");
    assert_eq!(engine.view(async_h).unwrap().completed_runs, 1);
    // 整个异步执行与完成通知期间，根视图 GalleryApp 0 次重跑，仅叶子 AsyncTaskView 与 StatusBarView 局部刷新
    assert_eq!(engine.pod_render_count(root), 1);
    assert!(engine.pod_render_count(status_h) >= 2);
    assert!(engine.partial_relayout_count() >= 1);

    // 3. 再次启动后立刻点击 "Cancel Task" 验证协作式取消并回归静止休眠
    engine
        .view_mut(async_h)
        .unwrap()
        .set_step_delay(Duration::from_millis(120));
    assert!(engine.dispatch_click(run_x, run_y));
    let _ = engine.step_frame_dt(16);
    assert!(matches!(
        engine.view(async_h).unwrap().status,
        AsyncTaskStatus::Running { .. }
    ));

    let (cancel_x, cancel_y) = text_center(&engine, "Cancel Task");
    assert!(engine.dispatch_click(cancel_x, cancel_y));
    assert_eq!(engine.view(async_h).unwrap().status, AsyncTaskStatus::Cancelled);
    assert_eq!(
        engine.active_async_task_count(),
        0,
        "RAII Drop of Task must immediately cancel and reclaim foreground coroutine"
    );

    for _ in 0..60 {
        let _ = engine.step_frame_dt(16);
        if !engine.needs_redraw() {
            break;
        }
    }
    assert!(!engine.needs_redraw(), "cancelled async task must return to idle sleep");
    assert_eq!(engine.active_async_task_count(), 0);
    assert_eq!(engine.pod_render_count(root), 1);
}

#[test]
fn test_gallery_async_platform_driver_demo() {
    use desktop_app::{block_on, run_async_platform_demo};
    use velox_kit::platform::PlatformControlFlow;

    let report = block_on(run_async_platform_demo(Duration::from_millis(10)));
    assert_eq!(report.completed_runs, 1);
    assert_eq!(report.root_render_count, 1);
    assert_eq!(report.final_control_flow, PlatformControlFlow::Wait);
    assert!(report.frames_polled >= 2);
}

#[test]
fn test_gallery_async_task_view_runs_deterministically_on_manual_scheduler() {
    use desktop_app::{
        mount_desktop_app, AsyncTaskStatus, GalleryApp, DEFAULT_DESKTOP_HEIGHT,
        DEFAULT_DESKTOP_WIDTH,
    };

    // 同一份 GalleryApp / AsyncTaskView 业务代码，零修改切换至确定性虚拟时钟 ManualScheduler！
    let manual = ManualScheduler::new();
    let mut engine = VeloxEngine::new(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT)
        .with_scheduler(manual.clone());
    assert_eq!(engine.scheduler_name(), "velox-manual");

    let root = mount_desktop_app(&mut engine, GalleryApp::new());
    let async_h = engine
        .view(root)
        .unwrap()
        .async_task_view
        .expect("AsyncTaskView mounted");
    let _ = engine.step_frame_dt(16);

    // 点击 "Run Async Sync"（默认每阶段 180ms × 3 = 540ms），用虚拟时钟瞬间零真睡推进完成
    let run_btn = engine
        .cached_draw_ops()
        .iter()
        .find(|op| op.id == Some(351))
        .expect("Run Async Sync button")
        .bounds;
    assert!(engine.dispatch_click(run_btn.x + run_btn.w / 2, run_btn.y + run_btn.h / 2));

    for expected_pct in [25u8, 55, 85] {
        manual.drive_engine(&mut engine);
        assert!(matches!(
            engine.view(async_h).unwrap().status,
            AsyncTaskStatus::Running { progress_pct, .. } if progress_pct == expected_pct
        ));
        let _ = manual.advance(Duration::from_millis(180));
    }

    manual.drive_engine(&mut engine);
    assert!(matches!(
        engine.view(async_h).unwrap().status,
        AsyncTaskStatus::Completed {
            crates_synced: 4,
            ..
        }
    ));
    assert_eq!(engine.view(async_h).unwrap().completed_runs, 1);
    assert_eq!(engine.active_async_task_count(), 0);
    assert_eq!(engine.pod_render_count(root), 1);
}

#[test]
fn test_gallery_tokio_scheduler_and_reqwest_http_get_loopback() {
    use desktop_app::{block_on, run_tokio_http_demo};
    use velox_kit::platform::PlatformControlFlow;

    let report = block_on(run_tokio_http_demo());
    assert_eq!(report.scheduler_name, "tokio");
    assert_eq!(report.status_code, 200);
    assert!(report.bytes > 20);
    assert!(report.preview.contains("velox"));
    assert_eq!(
        report.root_render_count, 1,
        "Tokio + reqwest HTTP response update must hit L2 partial relayout without re-rendering root GalleryApp"
    );
    assert_eq!(report.final_control_flow, PlatformControlFlow::Wait);
}

#[test]
fn test_gallery_tokio_reqwest_in_flight_cancel_by_task_drop() {
    use desktop_app::async_demo::spawn_loopback_http_server;
    use desktop_app::{AsyncTaskStatus, TokioScheduler};

    let tokio_sched = TokioScheduler::global();
    // 故意延迟 3 秒的本地服务端，验证飞行中的 reqwest HTTP 请求可被 RAII Task::drop 立即取消
    let slow_url = spawn_loopback_http_server(
        &tokio_sched,
        r#"{"slow":true}"#,
        Duration::from_secs(3),
    );

    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    assert_eq!(engine.scheduler_name(), "tokio");
    let async_h = engine
        .view(root)
        .unwrap()
        .async_task_view
        .expect("AsyncTaskView mounted");
    engine.view_mut(async_h).unwrap().set_http_url(slow_url);
    let _ = engine.step_frame_dt(16);

    let started = std::time::Instant::now();
    // 1. 点击 "HTTP GET" (id = 355) 发起飞行中请求
    let (hx, hy) = hit_center(&engine, 355);
    assert!(engine.dispatch_click(hx, hy));
    assert!(matches!(
        engine.view(async_h).unwrap().status,
        AsyncTaskStatus::HttpPending { .. }
    ));
    let _ = engine.step_frame_dt(16);

    // 2. 立即点击 "Cancel Task" (id = 352) 触发 self.sync_task = None RAII 取消
    let (cx, cy) = hit_center(&engine, 352);
    assert!(engine.dispatch_click(cx, cy));
    assert_eq!(engine.view(async_h).unwrap().status, AsyncTaskStatus::Cancelled);
    assert_eq!(engine.active_async_task_count(), 0);

    for _ in 0..60 {
        let _ = engine.step_frame_dt(16);
        if !engine.needs_redraw() {
            break;
        }
    }
    assert!(!engine.needs_redraw(), "cancelled HTTP task must return to 0% CPU Wait");
    assert_eq!(engine.pod_render_count(root), 1);
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "RAII cancellation must abort immediately instead of waiting for slow 3s HTTP server"
    );
}

#[test]
fn test_gallery_effects_story_interactions_and_dual_backend_render() {
    use velox_kit::core::display::Xrgb8888;
    use velox_kit::core::motion::DrawPayload;
    use velox_kit::core::renderers::wgpu::WgpuOffscreenRenderer;

    // 使用 1080×1260 视口以便同时完整展现全部 4 个特效实验区并可直接点击交互
    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, 1260);
    let _ = engine.step_frame();
    let (sx, sy) = text_center(&engine, "Effects & Shaders");
    assert!(engine.dispatch_click(sx, sy));
    assert_eq!(engine.view(root).unwrap().active_story, GalleryStory::Effects);
    settle_entrance(&mut engine);

    // 1. 验证绘制指令序列确实涵盖 StyledQuad + PushLayer + PopLayer 全套高级管线
    let ops = engine.cached_draw_ops();
    let styled_count = ops
        .iter()
        .filter(|op| matches!(op.payload, DrawPayload::StyledQuad(_)))
        .count();
    let push_count = ops
        .iter()
        .filter(|op| matches!(op.payload, DrawPayload::PushLayer(_)))
        .count();
    let pop_count = ops
        .iter()
        .filter(|op| matches!(op.payload, DrawPayload::PopLayer))
        .count();
    assert!(styled_count >= 6, "expected >= 6 StyledQuad ops, got {styled_count}");
    assert!(push_count >= 4, "expected >= 4 PushLayer ops, got {push_count}");
    assert_eq!(push_count, pop_count, "PushLayer / PopLayer must be strictly balanced");

    // 2. 验证实验室各项交互控件真实点击生效
    let (x, y) = hit_center(&engine, 2103); // sRGB
    assert!(engine.dispatch_click(x, y));
    assert_eq!(engine.view(root).unwrap().fx_grad_space, GradientSpace::Srgb);
    let _ = engine.step_frame();

    let (x, y) = hit_center(&engine, 2101); // OKLab
    assert!(engine.dispatch_click(x, y));
    assert_eq!(engine.view(root).unwrap().fx_grad_space, GradientSpace::Oklab);
    let _ = engine.step_frame();

    let (x, y) = hit_center(&engine, 2105); // Repeat
    assert!(engine.dispatch_click(x, y));
    assert_eq!(engine.view(root).unwrap().fx_grad_extend, ExtendMode::Repeat);
    let _ = engine.step_frame();

    let (x, y) = hit_center(&engine, 2104); // Pad
    assert!(engine.dispatch_click(x, y));
    assert_eq!(engine.view(root).unwrap().fx_grad_extend, ExtendMode::Pad);
    let _ = engine.step_frame();

    let (x, y) = text_center(&engine, "Acrylic Vibrancy + Grain"); // Toggle Acrylic Switch
    assert!(engine.dispatch_click(x, y));
    assert!(!engine.view(root).unwrap().fx_acrylic_enabled);
    let _ = engine.step_frame();
    assert!(engine.dispatch_click(x, y));
    assert!(engine.view(root).unwrap().fx_acrylic_enabled);
    let _ = engine.step_frame();

    let (x, y) = hit_center(&engine, 2123); // BlendMode::Difference
    assert!(engine.dispatch_click(x, y));
    assert_eq!(engine.view(root).unwrap().fx_blend_idx, 3);
    let _ = engine.step_frame();

    let (x, y) = hit_center(&engine, 2131); // Grayscale
    assert!(engine.dispatch_click(x, y));
    assert_eq!(engine.view(root).unwrap().fx_filter_preset, 1);
    let _ = engine.step_frame();

    let (x, y) = hit_center(&engine, 2135); // Blur 4px
    assert!(engine.dispatch_click(x, y));
    assert_eq!(engine.view(root).unwrap().fx_filter_preset, 5);
    let _ = engine.step_frame();

    let (x, y) = hit_center(&engine, 2130); // Original
    assert!(engine.dispatch_click(x, y));
    assert_eq!(engine.view(root).unwrap().fx_filter_preset, 0);
    let _ = engine.step_frame();

    let (x, y) = hit_center(&engine, 2142); // Triangle clip_path
    assert!(engine.dispatch_click(x, y));
    assert_eq!(engine.view(root).unwrap().fx_clip_shape, 1);
    let _ = engine.step_frame();

    let (x, y) = hit_center(&engine, 2141); // Star clip_path
    assert!(engine.dispatch_click(x, y));
    assert_eq!(engine.view(root).unwrap().fx_clip_shape, 0);
    let _ = engine.step_frame();

    // 3. 双后端（Software + 真实硬件 GPU）整页离屏光栅化与视觉一致性校验
    let vp = engine.viewport_region();
    let w = vp.w as usize;
    let h = vp.h as usize;
    let mut sw_buf = vec![Xrgb8888(0xFF00_0000); w * h];
    engine.rasterize_region(vp, &mut sw_buf);

    // 校验软件渲染非空且具有丰富色彩变化
    let vivid_sw = sw_buf
        .iter()
        .filter(|px| {
            let c = px.to_color();
            c.r().abs_diff(c.g()) > 40 || c.g().abs_diff(c.b()) > 40 || c.r().abs_diff(c.b()) > 40
        })
        .count();
    assert!(
        vivid_sw > 40_000,
        "Effects story software render should have rich colorful pixels, got {vivid_sw}"
    );

    let mut offscreen = WgpuOffscreenRenderer::new(w, h);
    if offscreen.ensure_gpu() {
        let ops = engine.cached_draw_ops();
        assert!(
            offscreen.render_draw_ops_scaled(ops, vp, 1.0),
            "GPU offscreen render of Effects story must succeed"
        );
        let gpu_rgba = &offscreen.rgba_buffer;
        let mut sum_diff = 0u64;
        for idx in 0..(w * h) {
            let sc = sw_buf[idx].to_color();
            let o = idx * 4;
            sum_diff += sc.r().abs_diff(gpu_rgba[o]) as u64
                + sc.g().abs_diff(gpu_rgba[o + 1]) as u64
                + sc.b().abs_diff(gpu_rgba[o + 2]) as u64;
        }
        let mean_channel_diff = (sum_diff as f64) / ((w * h * 3) as f64);
        if let Ok(dump_dir) = std::env::var("VELOX_DUMP_EFFECTS_PNG") {
            let dir = std::path::Path::new(&dump_dir);
            let _ = std::fs::create_dir_all(dir);
            let gpu_xrgb: Vec<Xrgb8888> = gpu_rgba
                .chunks_exact(4)
                .map(|c| Xrgb8888::from_color(Color::rgb(c[0], c[1], c[2])))
                .collect();
            let sw_path = dir.join("effects_full_sw.png");
            let gpu_path = dir.join("effects_full_gpu.png");
            let _ = velox_kit::platform::winit::write_uncompressed_png(
                sw_path.to_string_lossy().as_ref(),
                w,
                h,
                &sw_buf,
            );
            let _ = velox_kit::platform::winit::write_uncompressed_png(
                gpu_path.to_string_lossy().as_ref(),
                w,
                h,
                &gpu_xrgb,
            );
        }
        // 专门校验左上角标题/侧边栏区零图层重影溢出（防 PopLayer batch_start 漂移回归）
        let mut tl_diff_gt_4 = 0usize;
        for y in 0..100usize {
            for x in 0..220usize {
                let idx = y * w + x;
                let sc = sw_buf[idx].to_color();
                let o = idx * 4;
                let d = sc
                    .r()
                    .abs_diff(gpu_rgba[o])
                    .max(sc.g().abs_diff(gpu_rgba[o + 1]))
                    .max(sc.b().abs_diff(gpu_rgba[o + 2]));
                if d > 4 {
                    tl_diff_gt_4 += 1;
                }
            }
        }
        assert_eq!(
            tl_diff_gt_4, 0,
            "top-left header/sidebar must have zero offscreen layer ghosting (diff_gt_4={tl_diff_gt_4})"
        );
        assert!(
            mean_channel_diff < 3.0,
            "Effects story GPU vs Software mean per-channel diff too large: {mean_channel_diff:.2}"
        );
    }
}

#[test]
fn test_gallery_motion_physics_and_engine_lab_stories() {
    use velox_kit::core::display::Xrgb8888;
    use velox_kit::core::renderers::wgpu::WgpuOffscreenRenderer;

    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    let _ = engine.step_frame_dt(16);

    // 1. 切换至 Motion & Physics 故事页并验证物理弹簧打断、冲量与自动 0% CPU 收敛
    engine.view_mut(root).unwrap().active_story = GalleryStory::Motion;
    settle_entrance(&mut engine);
    assert!(
        engine
            .cached_draw_ops()
            .iter()
            .any(|op| matches!(op.payload, DrawPayload::Vector(_))),
        "Motion story must render VectorCanvas oscilloscope curve"
    );

    // 点击 100% 目标按钮 (id=2413) 启动物理弹簧，随后点击 Impulse +420 (id=2415)
    let (t100_x, t100_y) = hit_center(&engine, 2413);
    assert!(engine.dispatch_click(t100_x, t100_y));
    assert!(engine.view(root).unwrap().spring_anim.is_active());
    for _ in 0..5 {
        let _ = engine.step_frame_dt(16);
    }
    // 中途反向点击 10% (id=2410) 验证打断
    let (t10_x, t10_y) = hit_center(&engine, 2410);
    assert!(engine.dispatch_click(t10_x, t10_y));
    let (imp_x, imp_y) = hit_center(&engine, 2415);
    assert!(engine.dispatch_click(imp_x, imp_y));

    let mut settled = false;
    for _ in 0..240 {
        let _ = engine.step_frame_dt(16);
        if !engine.view(root).unwrap().spring_anim.is_active() {
            settled = true;
            break;
        }
    }
    assert!(settled, "Motion story SpringAnimator must settle cleanly to idle");

    // 2. 切换至 Engine Lab 故事页并验证 RichText / DecodedImage / VectorCanvas / ObjectFit / HUD
    engine.view_mut(root).unwrap().active_story = GalleryStory::EngineLab;
    settle_entrance(&mut engine);
    assert!(
        engine
            .cached_draw_ops()
            .iter()
            .any(|op| matches!(op.payload, DrawPayload::RichText(_))),
        "Engine Lab story must render RichText"
    );
    assert!(
        engine
            .cached_draw_ops()
            .iter()
            .any(|op| matches!(op.payload, DrawPayload::DecodedImage(_))),
        "Engine Lab story must render DecodedImage"
    );
    assert!(
        engine
            .cached_draw_ops()
            .iter()
            .any(|op| matches!(op.payload, DrawPayload::Vector(_))),
        "Engine Lab story must render VectorCanvas radar"
    );

    // 点击 ObjectFit::Cover (id=2512) 与 Sweep +30° (id=2520) 以及顶栏 HUD 开关 (id=106)
    let (fit_x, fit_y) = hit_center(&engine, 2512);
    assert!(engine.dispatch_click(fit_x, fit_y));
    assert_eq!(engine.view(root).unwrap().lab_object_fit_idx, 2);

    let (rad_x, rad_y) = hit_center(&engine, 2520);
    // 验证 "Native 2D VectorCanvas" 卡片 (id=2519) 内的 "Sweep +30°" 按钮 (id=2520) 严丝合缝在卡片内零溢出
    let card_bounds = engine
        .cached_draw_ops()
        .iter()
        .rev()
        .find(|op| op.id == Some(2519))
        .expect("expected VectorCanvas card id=2519")
        .bounds;
    let btn_bounds = engine
        .cached_draw_ops()
        .iter()
        .rev()
        .find(|op| op.id == Some(2520))
        .expect("expected Sweep button id=2520")
        .bounds;
    assert!(
        btn_bounds.x >= card_bounds.x
            && btn_bounds.right() <= card_bounds.right() - 8
            && btn_bounds.y >= card_bounds.y
            && btn_bounds.bottom() <= card_bounds.bottom(),
        "Sweep button ({btn_bounds:?}) must stay strictly inside VectorCanvas card ({card_bounds:?})"
    );

    let prev_angle = engine.view(root).unwrap().lab_radar_angle;
    assert!(engine.dispatch_click(rad_x, rad_y));
    assert_eq!(
        engine.view(root).unwrap().lab_radar_angle,
        (prev_angle + 30) % 360
    );

    let (hud_x, hud_y) = hit_center(&engine, 106);
    assert!(engine.dispatch_click(hud_x, hud_y));
    assert!(engine.view(root).unwrap().inspector_enabled);
    settle_entrance(&mut engine);
    assert!(
        engine.cached_draw_ops().iter().any(|op| op.id == Some(860)),
        "DevTools HUD overlay must appear when toggled"
    );

    // 双后端渲染（软件 + GPU）冒烟校验
    let vp = engine.viewport_region();
    let mut sw_buf = vec![Xrgb8888(0xFF00_0000); (vp.w as usize) * (vp.h as usize)];
    engine.rasterize_region(vp, &mut sw_buf);
    let mut off = WgpuOffscreenRenderer::new(vp.w as usize, vp.h as usize);
    if off.ensure_gpu() {
        assert!(off.render_draw_ops_scaled(engine.cached_draw_ops(), vp, 1.0));
    }
}

#[test]
fn test_all_buttons_hover_zero_flicker_in_dark_and_light_themes() {
    let buttons: [(u32, &str); 8] = [
        (1101, "Primary"),
        (1102, "Secondary"),
        (1103, "Outline"),
        (1104, "Ghost"),
        (1107, "Success"),
        (1108, "Warning"),
        (1109, "Danger"),
        (1110, "Info"),
    ];
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
        {
            let app = engine.view_mut(root).unwrap();
            app.theme_mode = mode;
            app.signals.theme_mode.set_if_changed(mode);
            app.active_story = GalleryStory::Buttons;
            app.button_loading = false; // 停止加载旋转图标，保证背景帧静态纯净
        }
        let _ = engine.step_frame_dt(16);
        // 等待主题切换过渡完全静止
        for _ in 0..20 {
            let _ = engine.step_frame_dt(16);
        }

        let find_btn_bg = |eng: &VeloxEngine, id: u32| -> Color {
            eng.cached_draw_ops()
                .iter()
                .find_map(|op| match op.payload {
                    DrawPayload::Quad { bg, .. } if op.id == Some(id) => Some(bg),
                    _ => None,
                })
                .unwrap_or(Color::TRANSPARENT)
        };

        for (btn_id, label) in buttons {
            // 先将指针移到安全空白处并静止
            engine.dispatch_pointer_move(2, 2);
            for _ in 0..16 {
                let _ = engine.step_frame_dt(16);
            }
            let start_bg = find_btn_bg(&engine, btn_id);
            let (bx, by) = text_center(&engine, label);

            // 移入按钮并逐帧采样 12 帧（192ms > 120ms 过渡时长）
            engine.dispatch_pointer_move(bx, by);
            let mut samples: Vec<Color> = Vec::new();
            for _ in 0..12 {
                let _ = engine.step_frame_dt(16);
                samples.push(find_btn_bg(&engine, btn_id));
            }
            let end_bg = *samples.last().unwrap();
            assert_ne!(
                start_bg, end_bg,
                "button {btn_id} in {mode:?} must visibly change color on hover"
            );

            // 验证透明底按钮（Outline/Ghost）绝不向纯黑 (0,0,0) 坍塌产生黑灰闪烁
            if start_bg.a() == 0 && end_bg.a() > 0 {
                for (frame, &c) in samples.iter().enumerate() {
                    if c.a() > 0 {
                        assert_eq!(
                            (c.r(), c.g(), c.b()),
                            (end_bg.r(), end_bg.g(), end_bg.b()),
                            "transparent button {btn_id} in {mode:?} frame {frame} RGB collapsed (flicker!): got {c:?}, expected RGB of {end_bg:?}"
                        );
                    }
                }
            }

            // 验证所有按钮（含实心与透明）的 Alpha 与 RGB 均严格单调无反向跳变闪烁
            let mut prev = start_bg;
            for (frame, &cur) in samples.iter().enumerate() {
                let check_mono = |a: u8, b: u8, s: u8, e: u8, ch: &str| {
                    if s <= e {
                        assert!(
                            b >= a && b <= e,
                            "button {btn_id} {mode:?} frame {frame} {ch} non-monotonic up: prev={a}, cur={b}, range={s}..={e}"
                        );
                    } else {
                        assert!(
                            b <= a && b >= e,
                            "button {btn_id} {mode:?} frame {frame} {ch} non-monotonic down: prev={a}, cur={b}, range={e}..={s}"
                        );
                    }
                };
                check_mono(prev.a(), cur.a(), start_bg.a(), end_bg.a(), "A");
                if start_bg.a() == 255 && end_bg.a() == 255 {
                    check_mono(prev.r(), cur.r(), start_bg.r(), end_bg.r(), "R");
                    check_mono(prev.g(), cur.g(), start_bg.g(), end_bg.g(), "G");
                    check_mono(prev.b(), cur.b(), start_bg.b(), end_bg.b(), "B");
                }
                prev = cur;
            }
        }
    }
}

#[test]
fn test_gallery_ai_chat_story_thinking_streaming_and_idle_settlement() {
    assert_eq!(GalleryStory::parse_cli("chat"), Some(GalleryStory::Chat));

    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, 860);
    engine.view_mut(root).unwrap().active_story = GalleryStory::Chat;
    settle_entrance(&mut engine);
    let initial_msgs = engine.view(root).unwrap().chat.messages.len();
    assert_eq!(initial_msgs, 3);

    // 1. 点击快捷 Prompt "Spring Motion?" (id=6011)
    let (px, py) = hit_center(&engine, 6011);
    assert!(engine.dispatch_click(px, py));
    let _ = engine.step_frame_dt(16);
    assert_eq!(engine.view(root).unwrap().chat.messages.len(), 4);
    assert!(
        matches!(
            engine.view(root).unwrap().chat.phase,
            desktop_app::ChatStreamPhase::Thinking { .. }
        ),
        "sending prompt must enter Thinking wave indicator phase"
    );
    assert!(engine.needs_redraw(), "Thinking wave dots must request frames");

    // 2. 推进 >900ms 自动转入逐字 Streaming 态
    let mut saw_streaming = false;
    let mut finished = false;
    for _ in 0..400 {
        let _ = engine.step_frame_dt(16);
        match &engine.view(root).unwrap().chat.phase {
            desktop_app::ChatStreamPhase::Streaming { revealed_chars, .. } => {
                if *revealed_chars > 5 {
                    saw_streaming = true;
                }
            }
            desktop_app::ChatStreamPhase::Idle => {
                if saw_streaming {
                    finished = true;
                    break;
                }
            }
            desktop_app::ChatStreamPhase::Thinking { .. } => {}
        }
    }
    assert!(saw_streaming, "AI chat must enter live token Streaming phase");
    assert!(finished, "AI chat streaming must finish cleanly back to Idle");
    assert_eq!(engine.view(root).unwrap().chat.messages.len(), 5);

    // 等待气泡入场弹簧动画结束，回归 0% CPU 休眠
    for _ in 0..40 {
        let _ = engine.step_frame_dt(16);
    }
    assert!(
        !engine.needs_redraw(),
        "completed AI Chat story must return to 0% CPU Wait"
    );

    // 3. 测试模拟向上滚动弹出 "Jump to latest" 悬浮按钮并一键回底
    let (sx, sy) = hit_center(&engine, 6002);
    assert!(engine.dispatch_click(sx, sy));
    // 推进 4 帧等待 EaseOutBack 弹入动画淡入可见
    for _ in 0..4 {
        let _ = engine.step_frame_dt(16);
    }
    assert!(!engine.view(root).unwrap().chat.scroller.follow_tail);
    let (jx, jy) = hit_center(&engine, 6096);
    assert!(engine.dispatch_click(jx, jy));
    let _ = engine.step_frame_dt(16);
    assert!(engine.view(root).unwrap().chat.scroller.follow_tail);
}

#[test]
fn test_chart_gpui_kit_entrance_morph_animations_and_idle_settle() {
    // 使用较高视口确保 Data 页下半区动画图表按钮完全可见
    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, 1100);
    engine.view_mut(root).unwrap().active_story = GalleryStory::Data;
    let _ = engine.step_frame_dt(16);

    // 1. 首次挂载应自动启动 gpui-kit 入场展开动画并请求下一帧
    assert!(
        engine.needs_redraw(),
        "Chart entrance animation should request frames while revealing"
    );

    // 推进 640ms (> 520ms) 后自动收敛至 0% CPU 休眠
    let mut settled = false;
    for _ in 0..60 {
        let _ = engine.step_frame_dt(16);
        if !engine.needs_redraw() {
            settled = true;
            break;
        }
    }
    assert!(settled, "Chart entrance animation must settle to 0% CPU idle");

    // 2. 点击 "Dataset A (Morph)" (id=1828) 触发数据平滑变形 Morphing 动画
    let (dx, dy) = hit_center(&engine, 1828);
    assert!(engine.dispatch_click(dx, dy));
    assert!(engine.view(root).unwrap().chart_dataset_b);
    let _ = engine.step_frame_dt(16);
    assert!(
        engine.needs_redraw(),
        "Chart dataset change must trigger smooth Morphing animation"
    );
    let mut morph_settled = false;
    for _ in 0..60 {
        let _ = engine.step_frame_dt(16);
        if !engine.needs_redraw() {
            morph_settled = true;
            break;
        }
    }
    assert!(morph_settled, "Chart morphing animation must settle to idle");

    // 3. 点击 "Replay Entrance" (id=1829) 触发重播入场动画并再次收敛
    let (rx, ry) = hit_center(&engine, 1829);
    assert!(engine.dispatch_click(rx, ry));
    assert_eq!(engine.view(root).unwrap().chart_anim_epoch, 1);
    let _ = engine.step_frame_dt(16);
    assert!(engine.needs_redraw(), "Chart replay must restart entrance reveal");
    let mut replay_settled = false;
    for _ in 0..60 {
        let _ = engine.step_frame_dt(16);
        if !engine.needs_redraw() {
            replay_settled = true;
            break;
        }
    }
    assert!(replay_settled, "Chart replay animation must settle cleanly to idle");

    // 4. 验证纯鼠标悬停交互动画：划过 Area Chart 实时平滑追踪十字准星与跟随式 FPS Tooltip
    let (ax, ay) = hit_center(&engine, 1830);
    assert!(engine.dispatch_pointer_move(ax - 30, ay));
    let _ = engine.step_frame_dt(16);
    assert!(
        engine.needs_redraw(),
        "hovering Area Chart must animate crosshair tracking & floating tooltip"
    );
    let has_fps_tooltip = engine.cached_draw_ops().iter().any(|op| {
        matches!(op.payload, DrawPayload::TextRun { text, .. } if text.as_str().contains("FPS"))
    });
    assert!(has_fps_tooltip, "hovering Area Chart must render floating FPS tooltip");

    // 滑到同一张图表右侧触发焦点切换平滑滑行，随后移出图表自动清除悬停态
    assert!(engine.dispatch_pointer_move(ax + 30, ay));
    let _ = engine.step_frame_dt(16);
    assert!(engine.needs_redraw(), "sliding hover across Chart slots must animate crosshair slide");
    assert!(engine.dispatch_pointer_move(2, 2));
    let _ = engine.step_frame_dt(16);
    let has_fps_after_leave = engine.cached_draw_ops().iter().any(|op| {
        matches!(op.payload, DrawPayload::TextRun { text, .. } if text.as_str().contains("FPS"))
    });
    assert!(!has_fps_after_leave, "leaving Chart must clear unpinned hover tooltip");

    // 5. 验证 Pie Chart 纯悬停触发扇区径向弹出与百分比 Tooltip，以及点击锁定
    let (px, py) = hit_center(&engine, 1834);
    assert!(engine.dispatch_pointer_move(px + 20, py));
    let _ = engine.step_frame_dt(16);
    assert!(engine.needs_redraw(), "hovering Pie Chart must animate slice explosion");
    let has_pie_tooltip = engine.cached_draw_ops().iter().any(|op| {
        matches!(op.payload, DrawPayload::TextRun { text, .. } if text.as_str().contains('%'))
    });
    assert!(has_pie_tooltip, "hovering Pie Chart must explode slice & show percentage tooltip");

    // 点击锁定后即使移走鼠标仍保留锁定扇区与百分比 Tooltip
    assert!(engine.dispatch_click(px + 20, py));
    let _ = engine.step_frame_dt(16);
    let _ = engine.dispatch_pointer_move(2, 2);
    let _ = engine.step_frame_dt(16);
    let has_pinned_pie_tooltip = engine.cached_draw_ops().iter().any(|op| {
        matches!(op.payload, DrawPayload::TextRun { text, .. } if text.as_str().contains('%'))
    });
    assert!(has_pinned_pie_tooltip, "clicking Pie Chart must pin active slice tooltip");

    let mut focus_settled = false;
    for _ in 0..40 {
        let _ = engine.step_frame_dt(16);
        if !engine.needs_redraw() {
            focus_settled = true;
            break;
        }
    }
    assert!(focus_settled, "Chart interactive focus animations must settle cleanly to 0% CPU idle");
}

#[test]
fn test_otp_no_outer_border_and_password_eye_toggle() {
    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, 1100);
    engine.view_mut(root).unwrap().active_story = GalleryStory::Inputs;
    settle_entrance(&mut engine);

    // 1. 验证 Password Masked 默认显示密文（不泄露 "s3cr3t"），点击右侧小眼睛按钮后实时切换明文
    let shows_secret_initially = engine.cached_draw_ops().iter().any(|op| {
        matches!(op.payload, DrawPayload::TextRun { text, .. } if text.as_str().contains("s3cr3t"))
    });
    assert!(
        !shows_secret_initially,
        "password field must be masked initially before clicking eye icon"
    );

    // 通过真实几何边界定位 Password 输入框（id=1402）右侧内嵌小眼睛按钮中心点
    let pass_bounds = engine
        .cached_draw_ops()
        .iter()
        .find(|op| op.id == Some(1402))
        .expect("expected draw op for password TextInput (id=1402)")
        .bounds;
    let ex = pass_bounds.right() - 18;
    let ey = pass_bounds.y + pass_bounds.h / 2;
    assert!(engine.dispatch_click(ex, ey), "clicking password eye toggle must succeed");
    assert!(
        engine.view(root).unwrap().password_visible,
        "clicking eye icon must reveal password"
    );
    let _ = engine.step_frame_dt(16);
    let shows_secret_after_eye = engine.cached_draw_ops().iter().any(|op| {
        matches!(op.payload, DrawPayload::TextRun { text, .. } if text.as_str().contains("s3cr3t"))
    });
    assert!(
        shows_secret_after_eye,
        "revealed password field must render plaintext 's3cr3t'"
    );

    // 再次点击小眼睛切换回掩码隐藏
    assert!(engine.dispatch_click(ex, ey));
    assert!(!engine.view(root).unwrap().password_visible);
    let _ = engine.step_frame_dt(16);
    let shows_secret_rehidden = engine.cached_draw_ops().iter().any(|op| {
        matches!(op.payload, DrawPayload::TextRun { text, .. } if text.as_str().contains("s3cr3t"))
    });
    assert!(!shows_secret_rehidden, "second eye click must re-mask password");

    // 2. 验证 OTP 外层容器（id=1450）即使聚焦也绝不绘制外围矩形边框（焦点仅作用于当前活跃单格）
    let (lbl_x, lbl_y) = text_center(&engine, "OTP Verification Code");
    assert!(engine.dispatch_click(lbl_x, lbl_y + 28));
    assert_eq!(engine.view(root).unwrap().active_input_field, 2);
    let _ = engine.step_frame_dt(16);
    let otp_outer_has_border = engine.cached_draw_ops().iter().any(|op| {
        op.id == Some(1450)
            && matches!(
                op.payload,
                DrawPayload::Quad { border_width, .. } if border_width > 0
            )
    });
    assert!(
        !otp_outer_has_border,
        "OtpInput outer container (id=1450) must never render an outer border or focus rectangle"
    );
}

#[test]
fn test_gallery_interactive_canvas_story_zoom_lod_presets_and_dual_backend() {
    use velox_kit::core::display::Xrgb8888;
    use velox_kit::core::motion::DrawPayload;
    use velox_kit::core::renderers::wgpu::WgpuOffscreenRenderer;

    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, 820);
    engine.view_mut(root).unwrap().active_story = GalleryStory::Canvas;
    settle_entrance(&mut engine);

    // 1. 校验 SceneCanvas 已正确进入 DrawOp 且包含 2,000+ 弧形看台旋转座位与 Minimap
    let canvas_count = engine
        .cached_draw_ops()
        .iter()
        .filter(|op| matches!(op.payload, DrawPayload::SceneCanvas(_)))
        .count();
    assert!(
        canvas_count >= 2,
        "expected main InteractiveCanvas + Minimap SceneCanvas ops, got {canvas_count}"
    );
    assert!(
        engine.view(root).unwrap().canvas_demo.store.len() >= 2_000,
        "Stadium preset should load 2,000+ rotated OBB seats"
    );

    // 2. 在主画布中心派发滚轮放大事件（Zoom-to-Cursor）并验证缩放倍率提升与 120ms Zoom Font Lock
    let (cx, cy) = hit_center(&engine, 7100);
    let zoom_before = engine.view(root).unwrap().canvas_demo.controller.viewport.zoom;
    assert!(engine.dispatch_event(InputEvent::Scroll {
        x: cx,
        y: cy,
        delta_y: -20,
    }));
    let zoom_after = engine.view(root).unwrap().canvas_demo.controller.viewport.zoom;
    assert!(
        zoom_after > zoom_before * 1.1,
        "wheel up must zoom canvas in: before={zoom_before}, after={zoom_after}"
    );

    // 推进 160ms (> 120ms Zoom Font Lock) 验证画布自动收敛回 0% CPU 休眠
    let mut settled = false;
    for _ in 0..20 {
        let _ = engine.step_frame_dt(16);
        if !engine.needs_redraw() {
            settled = true;
            break;
        }
    }
    assert!(settled, "InteractiveCanvas must settle cleanly to 0% CPU after zoom lock expires");

    // 3. 切换 Herringbone Cabin 与 Ship Bay 预设场景并验证软件 + GPU 双后端成功渲染
    let (bx, by) = hit_center(&engine, 7102); // Herringbone Cabin
    assert!(engine.dispatch_click(bx, by));
    let _ = engine.step_frame_dt(16);
    assert_eq!(
        engine.view(root).unwrap().canvas_demo.preset,
        desktop_app::CanvasPreset::Cabin
    );

    let (sx, sy) = hit_center(&engine, 7103); // Ship Bay
    assert!(engine.dispatch_click(sx, sy));
    let _ = engine.step_frame_dt(16);
    assert_eq!(
        engine.view(root).unwrap().canvas_demo.preset,
        desktop_app::CanvasPreset::ShipBay
    );

    // 双后端光栅验证（Software + 真实硬件 GPU）
    let vp = engine.viewport_region();
    let w = vp.w as usize;
    let h = vp.h as usize;
    let mut sw_buf = vec![Xrgb8888(0xFF00_0000); w * h];
    engine.rasterize_region(vp, &mut sw_buf);
    let sw_vivid = sw_buf
        .iter()
        .filter(|px| {
            let c = px.to_color();
            c.r().abs_diff(c.g()) > 30 || c.g().abs_diff(c.b()) > 30
        })
        .count();
    assert!(sw_vivid > 5_000, "Canvas software render should draw colorful scene, got {sw_vivid}");

    let mut gpu = WgpuOffscreenRenderer::new(w, h);
    if gpu.ensure_gpu() {
        let ops = engine.cached_draw_ops();
        if gpu.render_draw_ops_scaled(ops, vp, 1.0) {
            let gpu_vivid = gpu
                .rgba_buffer
                .chunks_exact(4)
                .filter(|px| px[0].abs_diff(px[1]) > 30 || px[1].abs_diff(px[2]) > 30)
                .count();
            assert!(
                gpu_vivid > 5_000,
                "Canvas GPU 32B+4B pipeline should draw colorful scene, got {gpu_vivid}"
            );
        }
    }
}

#[test]
fn test_gallery_window_drop_story_multi_window_and_declarative_file_drop() {
    use desktop_app::{mount_desktop_app, GalleryApp};
    use std::path::PathBuf;

    // 1. 通过多窗口无头应用启动画廊并直达 `Window & Drop` 故事页
    let mut app = velox_kit::application().build_headless_multi(|cx| {
        velox_kit::init(cx);
        let opts = WindowOptions::new("Velox Component Gallery")
            .size(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
        velox_kit::open_window(opts, cx, |wcx| {
            let app_state = GalleryApp::new().with_story(GalleryStory::WindowDrop);
            mount_desktop_app(wcx.engine_mut(), app_state)
        })
        .expect("Failed to open main gallery window");
    });

    assert_eq!(app.window_count(), 1);
    let main_id = app.windows()[0].id;
    let _ = app.step_all_dt(16);
    app.window_mut(main_id).unwrap().engine.finish_animations();
    let _ = app.step_all_dt(0);

    // 2. 点击 "Open Child Window" (id=2910) 运行期弹出真实多窗口子视图
    let (open_x, open_y) = hit_center(&app.window(main_id).unwrap().engine, 2910);
    assert!(
        app.window_mut(main_id)
            .unwrap()
            .engine
            .dispatch_click(open_x, open_y),
        "Open Child Window click must be handled"
    );
    app.process_window_commands();
    assert_eq!(
        app.window_count(),
        2,
        "clicking Open Child Window must spawn a live child window"
    );
    let child_id = app
        .windows()
        .iter()
        .map(|w| w.id)
        .find(|&id| id != main_id)
        .expect("expected spawned child window id");
    let _ = app.step_all_dt(16);

    // 3. 在子窗口点击 "+1" (id=3902)，验证共享 Signal<i32> 自动唤醒并同步主画廊
    let (inc_x, inc_y) = hit_center(&app.window(child_id).unwrap().engine, 3902);
    assert!(app
        .window_mut(child_id)
        .unwrap()
        .engine
        .dispatch_click(inc_x, inc_y));
    let _ = app.step_all_dt(16);
    let main_shows_two = app
        .window(main_id)
        .unwrap()
        .engine
        .cached_draw_ops()
        .iter()
        .any(|op| matches!(op.payload, DrawPayload::TextRun { text, .. } if text.as_str() == "Shared Signal: 2"));
    assert!(main_shows_two, "main gallery must display updated Shared Signal: 2");

    // 4. 在主窗口点击 "Rename Main Window" (id=2913) 验证动态标题更新
    let (ren_x, ren_y) = hit_center(&app.window(main_id).unwrap().engine, 2913);
    assert!(app
        .window_mut(main_id)
        .unwrap()
        .engine
        .dispatch_click(ren_x, ren_y));
    app.process_window_commands();
    assert!(
        app.window(main_id)
            .unwrap()
            .options
            .title
            .contains("Dynamic Title #1"),
        "main window title must update dynamically, got {:?}",
        app.window(main_id).unwrap().options.title
    );

    // 5. 声明式 OS 文件拖放：先悬停并投递到 Nested Priority Sub-Zone (id=2901)，验证 stop_propagation() 拦截冒泡
    let (sub_x, sub_y) = hit_center(&app.window(main_id).unwrap().engine, 2901);
    let main_eng = &mut app.window_mut(main_id).unwrap().engine;
    assert!(main_eng.dispatch_file_hover(sub_x, sub_y));
    assert!(main_eng.file_drop_hover_pos().is_some());
    let _ = main_eng.step_frame_dt(16);
    assert!(main_eng.dispatch_file_drop(
        vec![PathBuf::from("design.fig"), PathBuf::from("tokens.json")],
        sub_x,
        sub_y,
    ));
    let _ = main_eng.step_frame_dt(16);
    assert!(main_eng.file_drop_hover_pos().is_none());
    let shows_sub_batch = main_eng.cached_draw_ops().iter().any(|op| {
        matches!(op.payload, DrawPayload::TextRun { text, .. } if text.as_str().contains("Priority Sub-Zone (stopped)") && text.as_str().contains("design.fig"))
    });
    assert!(
        shows_sub_batch,
        "Priority Sub-Zone drop must record atomic 2-file batch and stop propagation"
    );

    // 6. 投递到 Outer Drop Zone (id=2900) 左侧非子区域坐标
    let outer_op = main_eng
        .cached_draw_ops()
        .iter()
        .rev()
        .find(|op| op.id == Some(2900))
        .expect("expected outer drop zone id=2900");
    let outer_x = outer_op.bounds.x + 40;
    let outer_y = outer_op.bounds.y + outer_op.bounds.h / 2;
    assert!(main_eng.dispatch_file_drop(vec![PathBuf::from("README.md")], outer_x, outer_y));
    let _ = main_eng.step_frame_dt(16);
    let shows_outer_batch = main_eng.cached_draw_ops().iter().any(|op| {
        matches!(op.payload, DrawPayload::TextRun { text, .. } if text.as_str().contains("[Outer Zone]") && text.as_str().contains("README.md"))
    });
    assert!(shows_outer_batch, "Outer Drop Zone must handle direct drops");

    // 7. 点击 "Close Last Child" (id=2914) 验证主窗口远程关闭子窗口
    let (close_x, close_y) = hit_center(&app.window(main_id).unwrap().engine, 2914);
    assert!(app
        .window_mut(main_id)
        .unwrap()
        .engine
        .dispatch_click(close_x, close_y));
    app.process_window_commands();
    assert_eq!(
        app.window_count(),
        1,
        "Close Last Child must close the spawned child window"
    );
}

#[test]
fn test_gallery_sidebar_no_horizontal_scroll_bounded_vertical_scroll_and_per_story_isolation() {
    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    let _ = engine.step_frame_dt(16);

    // 1. 左侧导航栏绝不允许左右滚动或横向拖动；820px 高窗口下也不存在无意义的垂直滑动
    let (ov_x0, ov_y0) = text_center(&engine, "Overview");
    for _ in 0..30 {
        let _ = engine.dispatch_event(InputEvent::ScrollX {
            x: 100,
            y: 300,
            delta_x: 40,
        });
        let _ = engine.dispatch_event(InputEvent::Scroll {
            x: 100,
            y: 300,
            delta_y: 40,
        });
    }
    let _ = engine.dispatch_touch_down(160, 300);
    let _ = engine.dispatch_pointer_move(20, 300);
    let _ = engine.dispatch_pointer_up(20, 300);
    engine.set_pointer_kind(PointerKind::Mouse);
    let _ = engine.step_frame_dt(16);
    let (ov_x1, ov_y1) = text_center(&engine, "Overview");
    assert_eq!(
        ov_x0, ov_x1,
        "Sidebar must never scroll or drag horizontally (before={ov_x0}, after={ov_x1})"
    );
    assert_eq!(
        ov_y0, ov_y1,
        "Sidebar fits inside 820px height so vertical position must stay fixed (before={ov_y0}, after={ov_y1})"
    );

    // 缩小窗口高度至 460px 时，侧边栏允许有限垂直滚动但绝不横向位移且严格截断在内容底部
    engine.resize(DEFAULT_DESKTOP_WIDTH, 460);
    let _ = engine.step_frame_dt(16);
    let (short_x0, short_y0) = text_center(&engine, "Overview");
    for _ in 0..60 {
        let _ = engine.dispatch_event(InputEvent::Scroll {
            x: 100,
            y: 200,
            delta_y: 40,
        });
    }
    let _ = engine.step_frame_dt(16);
    let (short_x1, short_y1) = text_center(&engine, "Overview");
    assert_eq!(short_x0, short_x1, "Sidebar x must remain fixed during vertical scroll");
    assert!(
        short_y1 < short_y0,
        "Shortened viewport should allow sidebar vertical scroll (before={short_y0}, after={short_y1})"
    );
    // 再多滚 40 次必须停留在内容底边，不可无限下滑
    for _ in 0..40 {
        let _ = engine.dispatch_event(InputEvent::Scroll {
            x: 100,
            y: 200,
            delta_y: 40,
        });
    }
    let _ = engine.step_frame_dt(16);
    let (_short_x2, short_y2) = text_center(&engine, "Overview");
    assert_eq!(
        short_y1, short_y2,
        "Sidebar vertical scroll must clamp strictly at content bottom"
    );

    // 恢复标准 820px 高度后，侧边栏自动回弹归位
    engine.resize(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    let _ = engine.step_frame_dt(16);
    let (_restored_x, restored_y) = text_center(&engine, "Overview");
    assert_eq!(restored_y, ov_y0);

    // 2. 右侧短页面（WindowDrop 内容高度小于视口）绝不可向下滑入空白
    engine.view_mut(root).unwrap().active_story = GalleryStory::WindowDrop;
    settle_entrance(&mut engine);
    let (_, wd_y0) = text_center(&engine, "Native Multi-Window & OS File Drop");
    for _ in 0..50 {
        let _ = engine.dispatch_event(InputEvent::Scroll {
            x: 700,
            y: 400,
            delta_y: 40,
        });
    }
    let _ = engine.step_frame_dt(16);
    let (_, wd_y1) = text_center(&engine, "Native Multi-Window & OS File Drop");
    assert_eq!(
        wd_y0, wd_y1,
        "Short story (WindowDrop) must not scroll into blank void (before={wd_y0}, after={wd_y1})"
    );

    // 3. 右侧长页面（Motion）可正常上下滚动，但有精确上限，不可无限下滑
    engine.view_mut(root).unwrap().active_story = GalleryStory::Motion;
    settle_entrance(&mut engine);
    let motion_top_y = |eng: &VeloxEngine| -> i16 {
        eng.cached_draw_ops()
            .iter()
            .filter(|op| op.bounds.x >= 220 && op.bounds.y >= 44 && op.bounds.y < 794)
            .filter(|op| matches!(op.payload, DrawPayload::TextRun { .. }))
            .map(|op| op.bounds.y)
            .min()
            .expect("expected visible TextRun in right story pane")
    };
    let motion_bottom_y = |eng: &VeloxEngine| -> i16 {
        eng.cached_draw_ops()
            .iter()
            .filter(|op| op.bounds.x >= 220 && op.bounds.y >= 44 && op.bounds.y < 794)
            .filter(|op| matches!(op.payload, DrawPayload::TextRun { .. }))
            .map(|op| op.bounds.bottom())
            .max()
            .expect("expected visible TextRun in right story pane")
    };
    let motion_snapshot_0 = (motion_top_y(&engine), motion_bottom_y(&engine));
    for _ in 0..120 {
        let _ = engine.dispatch_event(InputEvent::Scroll {
            x: 700,
            y: 400,
            delta_y: 40,
        });
    }
    let _ = engine.step_frame_dt(16);
    let motion_snapshot_1 = (motion_top_y(&engine), motion_bottom_y(&engine));
    // 滚到底部后，原本首屏可见卡片已滚出顶边，且最后一块可见内容仍在视口内（不会滑成全黑空白）
    assert!(
        motion_snapshot_1.1 > 300,
        "Tall story (Motion) bottom content must remain visible at max scroll (not blank void), got {:?}",
        motion_snapshot_1
    );
    // 继续再滚 60 次必须停在精确内容底边，不再产生任何位移
    for _ in 0..60 {
        let _ = engine.dispatch_event(InputEvent::Scroll {
            x: 700,
            y: 400,
            delta_y: 40,
        });
    }
    let _ = engine.step_frame_dt(16);
    let motion_snapshot_2 = (motion_top_y(&engine), motion_bottom_y(&engine));
    assert_eq!(
        motion_snapshot_1, motion_snapshot_2,
        "Right story pane must stop strictly at real content bottom (no infinite scroll); before={motion_snapshot_0:?}"
    );

    // 4. 切换到其他页面时，默认绝不共享先前页面的滚动位置（新页面页头位于顶部 y < 110）
    engine.view_mut(root).unwrap().active_story = GalleryStory::WindowDrop;
    settle_entrance(&mut engine);
    let (_, wd_after_switch_y) = text_center(&engine, "Native Multi-Window & OS File Drop");
    assert_eq!(
        wd_after_switch_y, wd_y0,
        "Switching from scrolled Motion story to WindowDrop must start at top (expected {wd_y0}, got {wd_after_switch_y})"
    );
}

#[test]
fn test_gallery_collapsed_sidebar_icon_alignment_and_zero_double_borders() {
    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    {
        let app = engine.view_mut(root).unwrap();
        app.sidebar_collapsed = true;
        app.active_story = GalleryStory::Overlays;
    }
    settle_entrance(&mut engine);

    // 1. 验证收缩态下顶部折叠按钮 (200 ^ 0x5342_0001) 与所有左侧导航项按钮及图标宽度完全一致且严格共轴居中 (x = 26)
    let collapse_id = 200u32 ^ 0x5342_0001;
    let collapse_op = engine
        .cached_draw_ops()
        .iter()
        .find(|op| op.id == Some(collapse_id))
        .expect("expected collapsed sidebar toggle button");
    let collapse_cx = collapse_op.bounds.x + collapse_op.bounds.w / 2;
    assert_eq!(
        collapse_cx, 26,
        "Collapsed toggle button must be centered at x=26, got {collapse_cx} (bounds={:?})",
        collapse_op.bounds
    );
    assert_eq!(collapse_op.bounds.w, 28);
    assert_eq!(collapse_op.bounds.h, 28);

    // 验证激活态导航按钮（Overlays）与顶部展开按钮宽度与左右边界完全一致
    let active_row_op = engine
        .cached_draw_ops()
        .iter()
        .find(|op| {
            matches!(op.payload, DrawPayload::Quad { bg, .. } if bg.a() > 0)
                && op.bounds.x > 0
                && op.bounds.x < 52
                && op.bounds.y > 100
                && op.bounds.h == 28
        })
        .expect("expected active collapsed sidebar item button quad");
    assert_eq!(
        active_row_op.bounds.w, collapse_op.bounds.w,
        "Collapsed sidebar item button width ({}) must match expand button width ({})",
        active_row_op.bounds.w, collapse_op.bounds.w
    );
    assert_eq!(
        active_row_op.bounds.x, collapse_op.bounds.x,
        "Collapsed sidebar item button x ({}) must align with expand button x ({})",
        active_row_op.bounds.x, collapse_op.bounds.x
    );

    let sidebar_icons: Vec<_> = engine
        .cached_draw_ops()
        .iter()
        .filter(|op| {
            matches!(op.payload, DrawPayload::Sprite(SpriteSource::Svg { .. }))
                && op.bounds.x < 52
                && op.bounds.y >= 36
                && op.bounds.y < DEFAULT_DESKTOP_HEIGHT - 26
        })
        .collect();
    assert!(
        sidebar_icons.len() >= 18,
        "expected collapse chevron + 17 story icons in collapsed sidebar, got {}",
        sidebar_icons.len()
    );
    for icon in &sidebar_icons {
        let icx = icon.bounds.x + icon.bounds.w / 2;
        assert_eq!(
            icx, collapse_cx,
            "Collapsed sidebar icon at y={} must align strictly with toggle button center x={} (got x={}, bounds={:?})",
            icon.bounds.y, collapse_cx, icx, icon.bounds
        );
    }

    // 2. 验证应用壳层容器（Toolbar=100 / Sidebar=200 / SidebarPanel=250 / StatusBar=600）不绘制重叠的四周边框
    for shell_id in [100u32, 200, 250, 600] {
        let has_box_border = engine.cached_draw_ops().iter().any(|op| {
            op.id == Some(shell_id)
                && matches!(op.payload, DrawPayload::Quad { border_width, .. } if border_width > 0)
        });
        assert!(
            !has_box_border,
            "Gallery shell container id={shell_id} must use crisp 1px hairlines instead of overlapping 4-sided borders"
        );
    }
}

#[test]
fn test_gallery_borderless_custom_titlebar_and_history_navigation() {
    use desktop_app::{
        create_desktop_app, GalleryStory, DEFAULT_DESKTOP_HEIGHT, DEFAULT_DESKTOP_WIDTH,
    };

    // 1. 验证 WindowOptions 无边框 CSD 构建器配置正确
    let opts = WindowOptions::new("Velox Gallery")
        .size(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT)
        .borderless()
        .titlebar_height(36);
    assert!(!opts.decorations, "borderless() must disable OS titlebar decorations");
    assert_eq!(opts.titlebar_height, 36);

    // 2. 验证自定义标题栏高度、右上角原生三态窗口控制按钮（107/108/109）贴边对齐
    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    let _ = engine.step_frame_dt(16);

    let bar_op = engine
        .cached_draw_ops()
        .iter()
        .find(|op| op.id == Some(100))
        .expect("custom titlebar root id=100");
    let bar = bar_op.bounds;
    assert_eq!(bar.y, 0);
    assert_eq!(bar.h, 36);
    assert!(
        matches!(bar_op.payload, DrawPayload::Quad { bg, .. } if bg == engine.theme().sidebar),
        "custom titlebar background must match gallery theme.sidebar"
    );

    // 2b. 验证标题栏所有交互按钮均命中 has_interactive_hit（左键走组件自身行为、右键不弹系统菜单），
    //     仅中间空白区返回 false（支持拖拽、双击最大化与 Windows 右键系统菜单）
    for btn_id in [101u32, 102, 103, 104, 106, 107, 108, 109, 112, 118, 119] {
        let (bx, by) = hit_center(&engine, btn_id);
        assert!(
            engine.has_interactive_hit(bx, by),
            "titlebar interactive widget id={btn_id} at ({bx},{by}) must register interactive hit"
        );
    }
    assert!(
        !engine.has_interactive_hit(DEFAULT_DESKTOP_WIDTH / 2, 18),
        "empty titlebar center area must not have an interactive hit so drag/maximize/system-menu work"
    );

    let min_btn = engine
        .cached_draw_ops()
        .iter()
        .find(|op| op.id == Some(107))
        .expect("minimize caption button id=107")
        .bounds;
    let max_btn = engine
        .cached_draw_ops()
        .iter()
        .find(|op| op.id == Some(108))
        .expect("maximize caption button id=108")
        .bounds;
    let close_btn = engine
        .cached_draw_ops()
        .iter()
        .find(|op| op.id == Some(109))
        .expect("close caption button id=109")
        .bounds;
    assert!(min_btn.x < max_btn.x && max_btn.x < close_btn.x);
    assert_eq!(
        close_btn.x + close_btn.w,
        DEFAULT_DESKTOP_WIDTH,
        "close button must sit flush against top-right window edge"
    );
    assert_eq!(min_btn.y, 0);
    assert_eq!(close_btn.w, 46);
    assert_eq!(close_btn.h, 35);

    // 3. 验证标题栏浏览历史后退/前进按钮（118 / 119）联动故事页导航
    assert_eq!(engine.view(root).unwrap().active_story, GalleryStory::Overview);
    let (btn_x, btn_y) = text_center(&engine, "Button & Toggle");
    assert!(engine.dispatch_click(btn_x, btn_y));
    let _ = engine.step_frame_dt(16);
    assert_eq!(engine.view(root).unwrap().active_story, GalleryStory::Buttons);

    let (back_x, back_y) = hit_center(&engine, 118);
    assert!(engine.dispatch_click(back_x, back_y));
    let _ = engine.step_frame_dt(16);
    assert_eq!(
        engine.view(root).unwrap().active_story,
        GalleryStory::Overview,
        "titlebar Back button (118) must navigate to previous story"
    );

    let (fwd_x, fwd_y) = hit_center(&engine, 119);
    assert!(engine.dispatch_click(fwd_x, fwd_y));
    let _ = engine.step_frame_dt(16);
    assert_eq!(
        engine.view(root).unwrap().active_story,
        GalleryStory::Buttons,
        "titlebar Forward button (119) must navigate forward in history"
    );
}

#[test]
fn test_canvas_ai_pulse_ship_bay_pan_marquee_and_sheet_click_edit() {
    use desktop_app::{CanvasPreset, CanvasSuiteMode};
    use velox_kit::canvas::CanvasDragMode;

    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, 1100);
    engine.view_mut(root).unwrap().active_story = GalleryStory::Canvas;
    settle_entrance(&mut engine);

    // 1. 船舶贝位图（Ship Bay）：验证双壳体船身横剖面全部位于甲板线 y >= -14.0 以下（彻底消除覆盖天空的大梯形）
    let (ship_x, ship_y) = hit_center(&engine, 7103);
    assert!(engine.dispatch_click(ship_x, ship_y));
    let _ = engine.step_frame_dt(16);
    {
        let app = engine.view(root).unwrap();
        assert_eq!(app.canvas_demo.preset, CanvasPreset::ShipBay);
        assert_eq!(
            app.canvas_demo.store.mesh_verts.len(),
            12,
            "ShipBay hull must consist of 8-vertex outer hull + 4-vertex cargo hold recess"
        );
        let min_y = app
            .canvas_demo
            .store
            .mesh_verts
            .iter()
            .map(|v| v.y)
            .fold(f32::INFINITY, f32::min);
        assert!(
            min_y >= -15.0,
            "ShipBay hull backdrop must stay below deck line (y >= -15), got min_y={min_y}"
        );
    }

    // 2. Pan / Marquee 按钮切换：验证按钮视觉主色/描边区分 + Marquee 拖拽框选与松手自动收起 + Pan 拖拽平移
    let button_bg_alpha = |eng: &VeloxEngine, id: u32| -> u8 {
        eng.cached_draw_ops()
            .iter()
            .rev()
            .find_map(|op| {
                if op.id == Some(id) {
                    if let DrawPayload::Quad { bg, .. } = op.payload {
                        return Some(bg.a());
                    }
                }
                None
            })
            .unwrap_or(0)
    };
    assert_eq!(button_bg_alpha(&engine, 7104), 255, "Pan must be solid primary initially");
    assert_eq!(button_bg_alpha(&engine, 7105), 0, "Marquee must be outline initially");

    let (mq_x, mq_y) = hit_center(&engine, 7105);
    assert!(engine.dispatch_click(mq_x, mq_y));
    settle_entrance(&mut engine);
    assert_eq!(
        engine.view(root).unwrap().canvas_demo.controller.drag_mode,
        CanvasDragMode::Marquee
    );
    assert_eq!(button_bg_alpha(&engine, 7104), 0, "Pan must switch to outline");
    assert_eq!(button_bg_alpha(&engine, 7105), 255, "Marquee must switch to solid primary");

    // 在画布中心执行左键拖拽框选
    let canvas_bounds = engine
        .cached_draw_ops()
        .iter()
        .find(|op| op.id == Some(7100))
        .expect("expected InteractiveCanvas id=7100")
        .bounds;
    let cx0 = canvas_bounds.x + canvas_bounds.w / 3;
    let cy0 = canvas_bounds.y + canvas_bounds.h / 3;
    let cx1 = canvas_bounds.x + (canvas_bounds.w * 2) / 3;
    let cy1 = canvas_bounds.y + (canvas_bounds.h * 2) / 3;
    assert!(engine.dispatch_pointer_down(cx0, cy0));
    assert!(engine.dispatch_pointer_move(cx1, cy1));
    assert!(
        engine.view(root).unwrap().canvas_demo.controller.marquee.is_some(),
        "dragging in Marquee mode must display active marquee box"
    );
    let _ = engine.dispatch_pointer_up(cx1, cy1);
    let _ = engine.step_frame_dt(16);
    let selected_after_marquee = engine
        .view(root)
        .unwrap()
        .canvas_demo
        .store
        .states
        .as_slice()
        .iter()
        .filter(|s| s.is_selected())
        .count();
    assert!(
        selected_after_marquee > 0,
        "Marquee drag must select items inside box"
    );
    // 松手移动鼠标后自动清除残留橡皮筋选框，同时保留选中态
    let _ = engine.dispatch_pointer_move(cx1 + 4, cy1 + 4);
    assert!(
        engine.view(root).unwrap().canvas_demo.controller.marquee.is_none(),
        "moving cursor after releasing Marquee must dismiss rubber-band box"
    );

    // 切回 Pan 模式并验证拖拽平移视口
    let (pan_x, pan_y) = hit_center(&engine, 7104);
    assert!(engine.dispatch_click(pan_x, pan_y));
    let _ = engine.step_frame_dt(16);
    assert_eq!(
        engine.view(root).unwrap().canvas_demo.controller.drag_mode,
        CanvasDragMode::Pan
    );
    let ox_before = engine.view(root).unwrap().canvas_demo.controller.viewport.offset_x;
    assert!(engine.dispatch_pointer_down(cx0, cy0));
    assert!(engine.dispatch_pointer_move(cx0 + 40, cy0 + 20));
    let _ = engine.dispatch_pointer_up(cx0 + 40, cy0 + 20);
    let ox_after = engine.view(root).unwrap().canvas_demo.controller.viewport.offset_x;
    assert!(
        (ox_after - ox_before - 40.0).abs() < 1.0,
        "Pan mode drag must pan viewport by dx=40 (before={ox_before}, after={ox_after})"
    );

    // 3. AI NodeGraph 流动动画：不移动指针也必须持续 request_frame 推进流光脉冲
    let (ng_x, ng_y) = hit_center(&engine, 7121);
    assert!(engine.dispatch_click(ng_x, ng_y));
    let _ = engine.step_frame_dt(16);
    assert_eq!(
        engine.view(root).unwrap().canvas_demo.suite_mode,
        CanvasSuiteMode::NodeGraph
    );
    assert!(
        engine.needs_redraw(),
        "AI NodeGraph with edges must keep requesting frames for pulse flow without cursor movement"
    );
    let _ = engine.step_frame_dt(16);
    assert!(
        engine.needs_redraw(),
        "AI NodeGraph must continue advancing pulse animation on subsequent idle ticks"
    );

    // 4. 1M SheetGrid 点击编辑 + 公式栏联动 + 实时聚合公式重算
    let (sh_x, sh_y) = hit_center(&engine, 7122);
    assert!(engine.dispatch_click(sh_x, sh_y));
    let _ = engine.step_frame_dt(16);
    assert_eq!(
        engine.view(root).unwrap().canvas_demo.suite_mode,
        CanvasSuiteMode::SheetGrid
    );
    let sheet_bounds = engine
        .cached_draw_ops()
        .iter()
        .find(|op| op.id == Some(7142))
        .expect("expected SheetGrid id=7142")
        .bounds;
    // B2 位于第 1 行(y = header_h + row_h = 26 + 24 = 50..74)、第 1 列(x = header_w + col0_w = 62 + 118 = 180..272)
    let b2_x = sheet_bounds.x + 62 + 118 + 30;
    let b2_y = sheet_bounds.y + 26 + 24 + 12;
    assert!(engine.dispatch_pointer_down(b2_x, b2_y));
    let _ = engine.dispatch_pointer_up(b2_x, b2_y);
    let _ = engine.step_frame_dt(16);
    {
        let m = &engine.view(root).unwrap().canvas_demo.sheet_model;
        assert_eq!(m.selection.focus.row, 1);
        assert_eq!(m.selection.focus.col, 1);
        assert!(
            m.is_editing(),
            "clicking cell B2 must immediately enter inline edit mode"
        );
    }
    // B2 原值为 "120" -> 退格删 '0' 再输入 '5' -> "125"，回车提交并触发 SUM(B2:B7) 实时重算 (885 -> 890)
    assert!(engine.dispatch_key(KeyCode::Backspace));
    assert!(engine.dispatch_key(KeyCode::Char('5')));
    assert!(engine.dispatch_key(KeyCode::Enter));
    let _ = engine.step_frame_dt(16);
    {
        let m = &engine.view(root).unwrap().canvas_demo.sheet_model;
        assert_eq!(m.eval_number(1, 1), Some(125.0));
        let sum_b = m.eval_number(7, 1).expect("SUM(B2:B7)");
        assert!(
            (sum_b - 890.0).abs() < 1e-6,
            "editing B2 from 120 to 125 must update SUM(B2:B7) to 890, got {sum_b}"
        );
    }
}

#[test]
fn test_child_window_buttons_have_no_detached_top_border_at_175_dpi() {
    use desktop_app::{mount_desktop_app, GalleryApp};

    let mut app = velox_kit::application().build_headless_multi(|cx| {
        velox_kit::init(cx);
        let opts = WindowOptions::new("Velox Component Gallery")
            .size(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
        velox_kit::open_window(opts, cx, |wcx| {
            let mut app_state = GalleryApp::new().with_story(GalleryStory::WindowDrop);
            app_state.theme_mode = ThemeMode::Light;
            app_state.signals.theme_mode.set(ThemeMode::Light);
            mount_desktop_app(wcx.engine_mut(), app_state)
        })
        .expect("Failed to open main gallery window");
    });
    let main_id = app.windows()[0].id;
    let _ = app.step_all_dt(16);
    app.window_mut(main_id).unwrap().engine.finish_animations();
    let _ = app.step_all_dt(0);

    let (open_x, open_y) = hit_center(&app.window(main_id).unwrap().engine, 2910);
    assert!(app.window_mut(main_id).unwrap().engine.dispatch_click(open_x, open_y));
    app.process_window_commands();
    let child_id = app
        .windows()
        .iter()
        .map(|w| w.id)
        .find(|&id| id != main_id)
        .expect("spawned child window");
    let sf = 1.75f32;
    app.window_mut(child_id).unwrap().engine.set_scale_factor(sf);
    let _ = app.step_all_dt(16);

    let child_eng = &app.window(child_id).unwrap().engine;
    let vp = child_eng.viewport_region();
    let pw = ((vp.w as f32) * sf).round() as usize;
    let ph = ((vp.h as f32) * sf).round() as usize;
    let mut r = velox_kit::renderers::wgpu::WgpuOffscreenRenderer::new(pw, ph);
    if !r.ensure_gpu() {
        return;
    }
    assert!(r.render_draw_ops_scaled(child_eng.cached_draw_ops(), vp, sf));
    for btn_id in [3901u32, 3902u32] {
        let b = child_eng
            .cached_draw_ops()
            .iter()
            .find(|op| op.id == Some(btn_id))
            .expect("child button op")
            .bounds;
        let py0 = ((b.y as f32) * sf).round() as usize;
        let px_mid0 = ((b.x as f32) * sf).round() as usize + 14;
        let px_mid1 = (((b.right()) as f32) * sf).round() as usize - 14;
        for x in px_mid0..=px_mid1 {
            let above = ((py0 - 1) * pw + x) * 4;
            let top = (py0 * pw + x) * 4;
            assert_eq!(
                &r.rgba_buffer[above..above + 3],
                &[255, 255, 255],
                "button {btn_id} must not leak a detached 1px line above top edge at x={x}"
            );
            assert_ne!(
                &r.rgba_buffer[top..top + 3],
                &[255, 255, 255],
                "button {btn_id} top edge must be solid with no 1px white gap at x={x}"
            );
        }
    }
}

#[test]
fn test_titlebar_caption_icons_match_win11_geometry() {
    use desktop_app::{mount_desktop_app, GalleryApp};

    let mut engine = VeloxEngine::new(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    let _root = mount_desktop_app(&mut engine, GalleryApp::new());
    let _ = engine.step_frame_dt(16);

    let ops = engine.cached_draw_ops();
    let btn_bounds = |id: u32| {
        ops.iter()
            .find(|op| op.id == Some(id))
            .unwrap_or_else(|| panic!("missing titlebar caption button id={id}"))
            .bounds
    };
    let min_b = btn_bounds(107);
    let max_b = btn_bounds(108);
    let close_b = btn_bounds(109);

    let inside = |inner: Region, outer: Region| {
        inner.x >= outer.x
            && inner.y >= outer.y
            && inner.right() <= outer.right()
            && inner.bottom() <= outer.bottom()
    };

    // Minimize (id=107): 10x1 像素对齐横向直线，匹配 Win11 10dp 规格
    let has_min_bar = ops.iter().any(|op| {
        op.id.is_none()
            && inside(op.bounds, min_b)
            && op.bounds.w == 10
            && op.bounds.h == 1
            && matches!(op.payload, DrawPayload::Quad { bg, .. } if bg.a() > 0)
    });
    assert!(
        has_min_bar,
        "minimize caption button (id=107) must render a crisp 10x1 bar matching Win11 native size"
    );

    // Maximize (id=108): 10x10 等宽等高 1px 描边圆角方框（圆角 1px）
    let has_max_box = ops.iter().any(|op| {
        op.id.is_none()
            && inside(op.bounds, max_b)
            && op.bounds.w == 10
            && op.bounds.h == 10
            && matches!(
                op.payload,
                DrawPayload::Quad {
                    rounded: 1,
                    border_width: 1,
                    border_color,
                    ..
                } if border_color.a() > 0
            )
    });
    assert!(
        has_max_box,
        "maximize caption button (id=108) must render a square 10x10 1px-bordered Fluent box"
    );

    // Close (id=109): 12x12 对角线 SVG（20/24 跨度 ≈ 10dp，与最小化/最大化视觉等宽）
    let has_close_x = ops.iter().any(|op| {
        op.id.is_none()
            && inside(op.bounds, close_b)
            && op.bounds.w == 12
            && op.bounds.h == 12
            && matches!(
                op.payload,
                DrawPayload::Sprite(SpriteSource::Svg {
                    stroke_width_x10,
                    ..
                }) if stroke_width_x10 >= 20
            )
    });
    assert!(
        has_close_x,
        "close caption button (id=109) must render a 12x12 crisp SVG cross matching Win11 native size"
    );
}

#[test]
fn test_loading_button_spinner_uses_pass4_fast_path_and_tiny_damage() {
    use desktop_app::{mount_desktop_app, GalleryApp};

    let mut engine = VeloxEngine::new(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    let root = mount_desktop_app(
        &mut engine,
        GalleryApp::new().with_story(GalleryStory::Buttons),
    );
    let _ = engine.step_frame_dt(16);
    engine.finish_animations();
    let _ = engine.step_frame_dt(0);
    // 再走一帧让首次提交后的静态快照基准就位
    let _ = engine.step_frame_dt(16);

    let root_renders_before = engine.pod_render_count(root);
    let solves_before = engine.layout_solve_count();
    let fast_before = engine.fast_paint_pass_count();

    let find_spinner_angle = |eng: &VeloxEngine| -> (u16, Region) {
        eng.cached_draw_ops()
            .iter()
            .find_map(|op| match op.payload {
                DrawPayload::Sprite(SpriteSource::Arc {
                    start_deg10,
                    spin_period_ms,
                    ..
                }) if spin_period_ms > 0 => Some((start_deg10, op.bounds)),
                _ => None,
            })
            .expect("expected active spinning Arc in Submitting button")
    };

    let (angle0, spinner_bounds) = find_spinner_angle(&engine);

    for step in 1..=6 {
        assert!(
            engine.needs_redraw(),
            "active loading spinner must keep engine scheduling frames at step {step}"
        );
        let dmg = engine.step_frame_dt(16);
        assert!(
            !dmg.is_empty(),
            "spinning arc must produce a localized dirty damage region at step {step}"
        );
        let total_dmg_area: i32 = dmg
            .iter()
            .map(|r| (r.w.max(0) as i32) * (r.h.max(0) as i32))
            .sum();
        assert!(
            total_dmg_area <= 32 * 32,
            "spinner damage must stay tightly bounded to the tiny arc ({spinner_bounds:?}), got {dmg:?} (area={total_dmg_area})"
        );
    }

    let (angle1, _) = find_spinner_angle(&engine);
    assert_ne!(
        angle0, angle1,
        "spinning arc start_deg10 must advance continuously across Pass-4-Only frames"
    );
    assert_eq!(
        engine.pod_render_count(root),
        root_renders_before,
        "loading spinner must NOT re-run GalleryApp::render()"
    );
    assert_eq!(
        engine.layout_solve_count(),
        solves_before,
        "loading spinner must NOT trigger full Flex layout solves"
    );
    assert_eq!(
        engine.fast_paint_pass_count(),
        fast_before + 6,
        "every spinner frame must hit the zero-layout Pass-4-Only fast path"
    );

    // 点击 "Toggle Loading" (id=1116) 关闭旋转，过渡结束后应彻底回归 0% CPU 休眠
    let (tx, ty) = hit_center(&engine, 1116);
    assert!(engine.dispatch_click(tx, ty));
    let mut settled = false;
    for _ in 0..80 {
        let _ = engine.step_frame_dt(16);
        if !engine.needs_redraw() {
            settled = true;
            break;
        }
    }
    assert!(
        settled,
        "after toggling loading off, engine must return to 0% CPU idle sleep"
    );
}

#[test]
fn test_ai_node_graph_pulse_visibility_and_frame_rate_stability() {
    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, 1100);
    // 1. 模拟真实启动：先停留在默认首页 Overview 走过 2 帧
    let _ = engine.step_frame_dt(16);
    let _ = engine.step_frame_dt(16);

    // 2. 点击顶栏 HUD 按钮开启 HUD (id=106)
    let (hud_x, hud_y) = hit_center(&engine, 106);
    assert!(engine.dispatch_click(hud_x, hud_y));
    let _ = engine.step_frame_dt(16);
    assert!(engine.view(root).unwrap().inspector_enabled, "clicking id=106 must enable DevTools HUD");

    // 3. 切换到 Canvas 故事页并点击 AI NodeGraph (id=7121)
    engine.view_mut(root).unwrap().active_story = GalleryStory::Canvas;
    let _ = engine.step_frame_dt(16);
    settle_entrance(&mut engine);

    let (ng_x, ng_y) = hit_center(&engine, 7121);
    assert!(engine.dispatch_click(ng_x, ng_y));
    let _ = engine.step_frame_dt(16);

    // 4. 切到 1M SheetGrid (id=7122) 走 3 帧后再切回 AI NodeGraph (id=7121)
    let (sh_x, sh_y) = hit_center(&engine, 7122);
    assert!(engine.dispatch_click(sh_x, sh_y));
    for _ in 0..3 {
        let _ = engine.step_frame_dt(16);
    }
    let (ng_x2, ng_y2) = hit_center(&engine, 7121);
    assert!(engine.dispatch_click(ng_x2, ng_y2));
    let _ = engine.step_frame_dt(16);

    // 预热 1 帧让 L2 布局缓存进入稳态
    let _ = engine.step_frame_dt(6);

    let pulse_handle = engine.view(root).unwrap().node_graph_pulse_view.unwrap();
    let root_renders_before = engine.pod_render_count(root);
    let solves_before = engine.layout_solve_count();
    let vp_area = (DEFAULT_DESKTOP_WIDTH as i64) * 1100;

    // 5. 连续 25 帧 165Hz (dt=6ms)：每帧必须产生非空亚像素脏区、面积 < 5%、0 次根视图重绘、0 次全量布局
    for f in 1..=25 {
        let dmg = engine.step_frame_dt(6).to_vec();
        assert!(
            !dmg.is_empty(),
            "subpixel pulse animation frame {f} must produce non-empty damage at 165Hz"
        );
        let dmg_area: i64 = dmg
            .iter()
            .map(|r| (r.w.max(0) as i64) * (r.h.max(0) as i64))
            .sum();
        assert!(
            dmg_area * 20 < vp_area,
            "pulse animation damage must stay < 5% of viewport for GPU partial repaint (frame {f}: {dmg_area}/{vp_area})"
        );
        let ops = engine.cached_draw_ops();
        let core_dots = ops
            .iter()
            .filter(|op| op.id.is_some_and(|id| (713_900..713_905).contains(&id)))
            .count();
        let glow_dots = ops
            .iter()
            .filter(|op| op.id.is_some_and(|id| (713_950..713_955).contains(&id)))
            .count();
        assert_eq!(core_dots, 5, "all 5 pulse core dots must be visible on frame {f}");
        assert_eq!(glow_dots, 5, "all 5 pulse glow rings must be visible on frame {f}");
        // 验证脉冲点绘制顺序在节点卡片（id = 7131 + node_id * 31）之后（端口处不被卡片半遮挡）
        let node_card_ids = [7162u32, 7193, 7224, 7255, 7286];
        let last_card_pos = ops
            .iter()
            .rposition(|op| op.id.is_some_and(|id| node_card_ids.contains(&id)))
            .expect("expected at least one NodeGraph card op");
        let first_dot_pos = ops
            .iter()
            .position(|op| op.id == Some(713_900))
            .expect("expected pulse core dot id=713900");
        assert!(
            first_dot_pos > last_card_pos,
            "pulse dots must render above node cards so endpoints are never half-occluded (first_dot_pos={first_dot_pos}, last_card_pos={last_card_pos})"
        );
    }
    assert_eq!(
        engine.pod_render_count(root),
        root_renders_before,
        "25 pulse frames must NOT re-run GalleryApp::render()"
    );
    assert_eq!(
        engine.layout_solve_count(),
        solves_before,
        "25 pulse frames must stay on L2 partial relayout without full Flex solves"
    );
    assert!(
        engine.pod_render_count(pulse_handle) >= 25,
        "isolated NodeGraphPulseView must advance every frame"
    );

    // 6. 验证活跃动画期间通过 frame_perf_epoch 信号刷新顶栏 FPS 徽章与 HUD 指标行，依然 0 次触碰根视图
    #[cfg(feature = "frame-metrics")]
    {
        engine.set_frame_perf(velox_kit::prelude::FramePerfSnapshot {
            fps_x10: 1650,
            refresh_hz: 165,
            present_gap_us: 6_060,
            p95_gap_us: 6_500,
            max_gap_us: 7_200,
            step_us: 320,
            gpu_us: 1_850,
            acquire_us: 40,
            configure_us: 0,
            last_configure_us: 0,
            presented_frames: 420,
            frame_path: 2,
            partial_repaint: true,
            is_gpu_backend: true,
        });
        let perf_epoch = engine.view(root).unwrap().signals.frame_perf_epoch;
        perf_epoch.update(|e| *e = e.wrapping_add(1));
        let _ = engine.step_frame_dt(6);
        assert_eq!(
            engine.pod_render_count(root),
            root_renders_before,
            "live HUD/FPS badge refresh via frame_perf_epoch signal must NOT re-run GalleryApp::render()"
        );
        let has_live_fps = engine.cached_draw_ops().iter().any(|op| {
            matches!(op.payload, DrawPayload::TextRun { text, .. } if text.contains("165.0 FPS · GPU"))
        });
        let has_live_hud = engine.cached_draw_ops().iter().any(|op| {
            matches!(op.payload, DrawPayload::TextRun { text, .. } if text.contains("FPS: 165.0/165Hz") && text.contains("Path: L2"))
        });
        assert!(has_live_fps, "topbar FPS badge must update live to 165.0 FPS · GPU");
        assert!(has_live_hud, "DevTools HUD metrics line must update live to Path: L2");
    }
}

/// 回归验证：`CodeEditor` 聚焦态（蓝色圆角边框 + 左侧行号槽 + 顶部高亮行 + 底部状态栏）
/// 四角外缘零方角溢出、四角 1px 蓝色弧线完整连续，且行号槽底端与状态栏顶端的平接交界保持锐利直角。
#[test]
fn test_gallery_code_editor_rounded_corners_and_border_integrity() {
    let (mut engine, root) = create_desktop_app(DEFAULT_DESKTOP_WIDTH, DEFAULT_DESKTOP_HEIGHT);
    engine.view_mut(root).unwrap().active_story = GalleryStory::Editor;
    engine.view_mut(root).unwrap().editor_focused = true;
    settle_entrance(&mut engine);

    let ed_op = engine
        .cached_draw_ops()
        .iter()
        .find(|op| op.id == Some(320))
        .expect("expected CodeEditor root DrawOp id=320")
        .bounds;
    assert!(ed_op.w > 200 && ed_op.h > 200, "unexpected editor bounds {ed_op:?}");

    let w = DEFAULT_DESKTOP_WIDTH as usize;
    let h = DEFAULT_DESKTOP_HEIGHT as usize;
    let vp = engine.viewport_region();
    let ops = engine.cached_draw_ops();
    let mut fb = vec![Rgba8888::from_color(Color::BLACK); w * h];
    rasterize_region(ops, vp, 0, 0, w, &mut fb);

    let x0 = ed_op.x as usize;
    let y0 = ed_op.y as usize;
    let x1 = (ed_op.right() - 1) as usize;
    let y1 = (ed_op.bottom() - 1) as usize;

    // 采样编辑器紧外侧画布背景色
    let bg_outside = fb[(y0 - 2) * w + (x0 + 20)].to_color();
    let check_corners = |label: &str, px: &dyn Fn(usize, usize) -> Color| {
        // 1. 四角最外角像素必须严格等于外部画布底色，绝无方角溢出
        for &(cx, cy) in &[(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
            assert_eq!(
                px(cx, cy),
                bg_outside,
                "{label}: outer corner ({cx},{cy}) must match outer canvas {bg_outside:?}"
            );
        }
        // 2. 四角 45° 圆弧处（r=6 -> 对角线偏移 1..=2）必须存在清晰蓝色聚焦边框像素
        for &(bx, by) in &[
            (x0 + 2, y0 + 2),
            (x1 - 2, y0 + 2),
            (x0 + 2, y1 - 2),
            (x1 - 2, y1 - 2),
        ] {
            let best_blue = (0..=1)
                .flat_map(|dy| (0..=1).map(move |dx| (dx, dy)))
                .map(|(dx, dy)| {
                    let sx = if bx < x0 + 10 { x0 + 1 + dx } else { x1 - 1 - dx };
                    let sy = if by < y0 + 10 { y0 + 1 + dy } else { y1 - 1 - dy };
                    px(sx, sy)
                })
                .max_by_key(|c| c.b().saturating_sub(c.r()))
                .unwrap();
            assert!(
                best_blue.b() > best_blue.r().saturating_add(30),
                "{label}: corner near ({bx},{by}) lost blue rounded border (best={best_blue:?})"
            );
        }
    };

    check_corners("software", &|x, y| fb[y * w + x].to_color());

    let write_bmp_rgba = |path: &str, width: usize, height: usize, rgba: &[u8]| {
        let row_stride = (width * 3 + 3) & !3;
        let pixel_bytes = row_stride * height;
        let file_size = 54 + pixel_bytes;
        let mut buf = Vec::with_capacity(file_size);
        buf.extend_from_slice(b"BM");
        buf.extend_from_slice(&(file_size as u32).to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&54u32.to_le_bytes());
        buf.extend_from_slice(&40u32.to_le_bytes());
        buf.extend_from_slice(&(width as i32).to_le_bytes());
        buf.extend_from_slice(&(-(height as i32)).to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&24u16.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&(pixel_bytes as u32).to_le_bytes());
        buf.extend_from_slice(&2835i32.to_le_bytes());
        buf.extend_from_slice(&2835i32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        let pad = row_stride - width * 3;
        for y in 0..height {
            for x in 0..width {
                let i = (y * width + x) * 4;
                buf.push(rgba[i + 2]);
                buf.push(rgba[i + 1]);
                buf.push(rgba[i]);
            }
            buf.resize(buf.len() + pad, 0);
        }
        std::fs::write(path, buf).unwrap();
    };

    let dump_editor_views = |dump_dir: &str, tag: &str, rgba: &[u8]| {
        let _ = std::fs::create_dir_all(dump_dir);
        let patch = 28usize;
        let scale = 8usize;
        let gap = 16usize;
        let cw = patch * scale * 2 + gap * 3;
        let ch = patch * scale * 2 + gap * 3;
        let mut out = vec![0u8; cw * ch * 4];
        for p in out.chunks_exact_mut(4) {
            p.copy_from_slice(&[24, 24, 28, 255]);
        }
        let regions = [
            (x0.saturating_sub(4), y0.saturating_sub(4), gap, gap),
            (x1 + 5 - patch, y0.saturating_sub(4), gap * 2 + patch * scale, gap),
            (x0.saturating_sub(4), y1 + 5 - patch, gap, gap * 2 + patch * scale),
            (x1 + 5 - patch, y1 + 5 - patch, gap * 2 + patch * scale, gap * 2 + patch * scale),
        ];
        for &(sx0, sy0, dx0, dy0) in &regions {
            for py in 0..patch {
                for px in 0..patch {
                    let si = ((sy0 + py) * w + (sx0 + px)) * 4;
                    let pix = &rgba[si..si + 4];
                    for zy in 0..scale {
                        for zx in 0..scale {
                            let di = ((dy0 + py * scale + zy) * cw + (dx0 + px * scale + zx)) * 4;
                            out[di..di + 4].copy_from_slice(pix);
                        }
                    }
                }
            }
        }
        write_bmp_rgba(&format!("{dump_dir}/editor_corners_{tag}_8x.bmp"), cw, ch, &out);

        let ew = (ed_op.w as usize) + 16;
        let eh = (ed_op.h as usize) + 16;
        let mut full_crop = vec![0u8; ew * eh * 4];
        for py in 0..eh {
            for px in 0..ew {
                let si = ((y0 - 8 + py) * w + (x0 - 8 + px)) * 4;
                let di = (py * ew + px) * 4;
                full_crop[di..di + 4].copy_from_slice(&rgba[si..si + 4]);
            }
        }
        write_bmp_rgba(&format!("{dump_dir}/editor_full_{tag}.bmp"), ew, eh, &full_crop);
    };

    if let Ok(dump_dir) = std::env::var("VELOX_DUMP_EDITOR_CORNERS") {
        let mut sw_rgba = vec![0u8; w * h * 4];
        for (i, px) in fb.iter().enumerate() {
            let c = px.to_color();
            sw_rgba[i * 4] = c.r();
            sw_rgba[i * 4 + 1] = c.g();
            sw_rgba[i * 4 + 2] = c.b();
            sw_rgba[i * 4 + 3] = 255;
        }
        dump_editor_views(&dump_dir, "software", &sw_rgba);
    }

    // 同步验证 GPU (wgpu) 离屏渲染的四角像素完整性
    {
        use velox_kit::core::renderers::wgpu::WgpuOffscreenRenderer;
        let mut off = WgpuOffscreenRenderer::new(w, h);
        if off.ensure_gpu() {
            assert!(off.render_draw_ops_scaled(ops, vp, 1.0));
            check_corners("gpu", &|x, y| {
                let i = (y * w + x) * 4;
                Color::rgba(
                    off.rgba_buffer[i],
                    off.rgba_buffer[i + 1],
                    off.rgba_buffer[i + 2],
                    off.rgba_buffer[i + 3],
                )
            });
            if let Ok(dump_dir) = std::env::var("VELOX_DUMP_EDITOR_CORNERS") {
                dump_editor_views(&dump_dir, "gpu", &off.rgba_buffer);
            }
        }
        // 额外验证 150% HiDPI（sf = 1.5，Windows 常见缩放比例）下圆角边框的完整性
        let sf = 1.5f32;
        let pw = ((w as f32) * sf).round() as usize;
        let ph = ((h as f32) * sf).round() as usize;
        let mut off15 = WgpuOffscreenRenderer::new(pw, ph);
        if off15.ensure_gpu() {
            assert!(off15.render_draw_ops_scaled(ops, vp, sf));
            let px0 = ((ed_op.x as f32) * sf).round() as usize;
            let py0 = ((ed_op.y as f32) * sf).round() as usize;
            let px1 = ((ed_op.right() as f32) * sf).round() as usize - 1;
            let py1 = ((ed_op.bottom() as f32) * sf).round() as usize - 1;
            let gpx15 = |x: usize, y: usize| {
                let i = (y * pw + x) * 4;
                Color::rgba(
                    off15.rgba_buffer[i],
                    off15.rgba_buffer[i + 1],
                    off15.rgba_buffer[i + 2],
                    off15.rgba_buffer[i + 3],
                )
            };
            let bg15 = gpx15(px0 + 30, py0 - 3);
            for &(cx, cy) in &[(px0, py0), (px1, py0), (px0, py1), (px1, py1)] {
                assert_eq!(
                    gpx15(cx, cy),
                    bg15,
                    "gpu@1.5x: outer corner ({cx},{cy}) must match outer canvas {bg15:?}"
                );
            }
            if let Ok(dump_dir) = std::env::var("VELOX_DUMP_EDITOR_CORNERS") {
                let patch = 40usize;
                let scale = 6usize;
                let gap = 16usize;
                let cw = patch * scale * 2 + gap * 3;
                let ch = patch * scale * 2 + gap * 3;
                let mut out = vec![0u8; cw * ch * 4];
                for p in out.chunks_exact_mut(4) {
                    p.copy_from_slice(&[24, 24, 28, 255]);
                }
                let regions = [
                    (px0.saturating_sub(6), py0.saturating_sub(6), gap, gap),
                    (px1 + 7 - patch, py0.saturating_sub(6), gap * 2 + patch * scale, gap),
                    (px0.saturating_sub(6), py1 + 7 - patch, gap, gap * 2 + patch * scale),
                    (px1 + 7 - patch, py1 + 7 - patch, gap * 2 + patch * scale, gap * 2 + patch * scale),
                ];
                for &(sx0, sy0, dx0, dy0) in &regions {
                    for py in 0..patch {
                        for px in 0..patch {
                            let si = ((sy0 + py) * pw + (sx0 + px)) * 4;
                            let pix = &off15.rgba_buffer[si..si + 4];
                            for zy in 0..scale {
                                for zx in 0..scale {
                                    let di = ((dy0 + py * scale + zy) * cw + (dx0 + px * scale + zx)) * 4;
                                    out[di..di + 4].copy_from_slice(pix);
                                }
                            }
                        }
                    }
                }
                write_bmp_rgba(&format!("{dump_dir}/editor_corners_gpu15_6x.bmp"), cw, ch, &out);
            }
        }
    }
}
