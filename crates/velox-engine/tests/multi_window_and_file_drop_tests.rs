//! 生产级多窗口（启动多窗、运行期 `ActionScope` 动态开关窗/改标题、跨窗 `Signal` 同步）与
//! 声明式文件拖放（`div().on_file_hover` / `on_file_drop` / `cx.file_drop_hover_pos` / 冒泡与模态遮罩拦截）集成测试。

#![cfg(feature = "std")]

use std::path::PathBuf;
use velox_engine::prelude::*;

struct SharedInspectorView {
    count: Signal<i32>,
    closed_clicked: bool,
}

impl View for SharedInspectorView {
    fn render<'a>(&mut self, cx: &'a mut Scope<Self>) -> Element<'a> {
        let val = self.count.get();
        let on_close = cx.listener(|this, _: ClickEvent, acx| {
            this.closed_clicked = true;
            acx.close_window();
        });
        div()
            .id(200)
            .size_full()
            .flex_col()
            .gap(8)
            .p(16)
            .bg(cx.theme().background)
            .child(
                cx,
                text(fmt!(cx, "Inspector Count: {}", val))
                    .size(16)
                    .color(cx.theme().foreground),
            )
            .child(
                cx,
                div()
                    .id(201)
                    .w(120)
                    .h(32)
                    .bg(cx.theme().danger)
                    .on_click(cx, on_close)
                    .child(cx, text("Close Me").size(13).color(Color::WHITE)),
            )
            .into_element(cx)
    }
}

struct MainMultiWindowView {
    count: Signal<i32>,
    spawned_inspector_id: Option<AppWindowId>,
}

impl View for MainMultiWindowView {
    fn render<'a>(&mut self, cx: &'a mut Scope<Self>) -> Element<'a> {
        let val = self.count.get();
        let on_inc = cx.listener(|this, _: ClickEvent, acx| {
            let next = this.count.get_untracked() + 1;
            this.count.set(next);
            acx.set_window_title(std::format!("Main ({next})"));
        });
        let on_open_inspector = cx.listener(|this, _: ClickEvent, acx| {
            let shared = this.count;
            if let Some(h) = acx.open_window(
                WindowOptions::new("Runtime Inspector")
                    .size(360, 240)
                    .software(),
                |wcx| {
                    wcx.new(|_| SharedInspectorView {
                        count: shared,
                        closed_clicked: false,
                    })
                },
            ) {
                this.spawned_inspector_id = Some(h.id());
            }
        });
        let on_close_spawned = cx.listener(|this, _: ClickEvent, acx| {
            if let Some(id) = this.spawned_inspector_id.take() {
                acx.close_window_by_id(id);
            }
        });

        div()
            .id(100)
            .size_full()
            .flex_col()
            .gap(10)
            .p(16)
            .bg(cx.theme().background)
            .child(
                cx,
                text(fmt!(cx, "Main Count: {}", val))
                    .size(16)
                    .color(cx.theme().foreground),
            )
            .child(
                cx,
                div()
                    .id(101)
                    .w(140)
                    .h(32)
                    .bg(cx.theme().primary)
                    .on_click(cx, on_inc)
                    .child(cx, text("Inc + Title").size(13).color(Color::WHITE)),
            )
            .child(
                cx,
                div()
                    .id(102)
                    .w(160)
                    .h(32)
                    .bg(cx.theme().secondary)
                    .on_click(cx, on_open_inspector)
                    .child(cx, text("Open Inspector").size(13).color(cx.theme().foreground)),
            )
            .child(
                cx,
                div()
                    .id(103)
                    .w(160)
                    .h(32)
                    .bg(cx.theme().danger)
                    .on_click(cx, on_close_spawned)
                    .child(cx, text("Close Inspector").size(13).color(Color::WHITE)),
            )
            .into_element(cx)
    }
}

fn op_center(engine: &VeloxEngine, id: u32) -> (i16, i16) {
    let op = engine
        .cached_draw_ops()
        .iter()
        .rev()
        .find(|op| op.id == Some(id))
        .unwrap_or_else(|| panic!("missing draw op id={id}"));
    (op.bounds.x + op.bounds.w / 2, op.bounds.y + op.bounds.h / 2)
}

#[test]
fn test_multi_window_startup_runtime_open_close_title_and_shared_signal() {
    let shared_count = signal(10i32);
    let mut main_id = AppWindowId(0);
    let mut second_id = AppWindowId(0);

    let mut host = application()
        .with_theme(CoreTheme::dark())
        .build_headless_multi(|cx| {
            init(cx);
            let h1 = open_window(
                WindowOptions::new("Main Window").size(640, 420).software(),
                cx,
                |wcx| {
                    wcx.new(|_| MainMultiWindowView {
                        count: shared_count,
                        spawned_inspector_id: None,
                    })
                },
            )
            .expect("open primary window");
            let h2 = open_window(
                WindowOptions::new("Initial Inspector")
                    .size(320, 220)
                    .software(),
                cx,
                |wcx| {
                    wcx.new(|_| SharedInspectorView {
                        count: shared_count,
                        closed_clicked: false,
                    })
                },
            )
            .expect("open second window");
            main_id = h1.id();
            second_id = h2.id();
            assert_eq!(cx.window_count(), 2);
            assert_ne!(main_id, second_id);
        });

    assert_eq!(host.window_count(), 2);
    assert_eq!(host.step_all_dt(16), 2);

    // 1. 在窗口 1 点击 "+1 & 改标题"：窗口 1 标题立即更新，窗口 2 经共享 Signal 自动同步渲染 "Inspector Count: 11"
    let (inc_x, inc_y) = op_center(&host.window(main_id).unwrap().engine, 101);
    assert!(host
        .window_mut(main_id)
        .unwrap()
        .engine
        .dispatch_click(inc_x, inc_y));
    assert_eq!(host.process_window_commands(), 1);
    assert_eq!(host.window(main_id).unwrap().options.title, "Main (11)");

    assert_eq!(host.step_all_dt(16), 2);
    let has_synced_text = host
        .window(second_id)
        .unwrap()
        .engine
        .cached_draw_ops()
        .iter()
        .any(|op| {
            matches!(op.payload, DrawPayload::TextRun { text, .. } if text.as_str() == "Inspector Count: 11")
        });
    assert!(
        has_synced_text,
        "window 2 must automatically re-render updated shared Signal value"
    );

    // 2. 在窗口 1 点击 "Open Inspector"：运行期通过 `acx.open_window` 动态创建第 3 个原生窗口
    let (open_x, open_y) = op_center(&host.window(main_id).unwrap().engine, 102);
    assert!(host
        .window_mut(main_id)
        .unwrap()
        .engine
        .dispatch_click(open_x, open_y));
    assert_eq!(host.step_all_dt(16), 3);

    let third_id = host.windows()[2].id;
    assert_eq!(host.window(third_id).unwrap().options.title, "Runtime Inspector");
    let third_has_val = host
        .window(third_id)
        .unwrap()
        .engine
        .cached_draw_ops()
        .iter()
        .any(|op| {
            matches!(op.payload, DrawPayload::TextRun { text, .. } if text.as_str() == "Inspector Count: 11")
        });
    assert!(third_has_val, "runtime-spawned window 3 must render shared Signal immediately");

    // 3. 在窗口 2 内点击 "Close Me"（触发 `acx.close_window()`）：仅关闭窗口 2，窗口 1 与窗口 3 保持存活
    let (c2_x, c2_y) = op_center(&host.window(second_id).unwrap().engine, 201);
    assert!(host
        .window_mut(second_id)
        .unwrap()
        .engine
        .dispatch_click(c2_x, c2_y));
    assert_eq!(host.step_all_dt(16), 2);
    assert!(host.window(second_id).is_none());
    assert!(host.window(main_id).is_some());
    assert!(host.window(third_id).is_some());

    // 4. 在窗口 1 点击 "Close Inspector"（触发 `acx.close_window_by_id(third_id)`）：关闭窗口 3，仅剩窗口 1
    let (c3_x, c3_y) = op_center(&host.window(main_id).unwrap().engine, 103);
    assert!(host
        .window_mut(main_id)
        .unwrap()
        .engine
        .dispatch_click(c3_x, c3_y));
    assert_eq!(host.step_all_dt(16), 1);
    assert!(host.window(third_id).is_none());
    assert!(host.window(main_id).is_some());
}

struct FileDropZoneApp {
    hover_a: bool,
    hover_b: bool,
    stop_child_propagation: bool,
    modal_open: bool,
    parent_drops: Vec<PathBuf>,
    child_a_drops: Vec<PathBuf>,
    child_b_drops: Vec<PathBuf>,
    last_render_saw_hover: Option<(i16, i16)>,
}

impl View for FileDropZoneApp {
    fn render<'a>(&mut self, cx: &'a mut Scope<Self>) -> Element<'a> {
        self.last_render_saw_hover = cx.file_drop_hover_pos();

        let on_parent_drop = cx.listener(|this, ev: FileDropEvent, _| {
            this.parent_drops = ev.paths;
        });
        let on_hover_a = cx.listener(|this, ev: FileHoverEvent, acx| {
            this.hover_a = ev.hovering;
            acx.stop_propagation();
        });
        let on_drop_a = cx.listener(|this, ev: FileDropEvent, acx| {
            this.child_a_drops = ev.paths;
            if this.stop_child_propagation {
                acx.stop_propagation();
            }
        });
        let on_hover_b = cx.listener(|this, ev: FileHoverEvent, acx| {
            this.hover_b = ev.hovering;
            acx.stop_propagation();
        });
        let on_drop_b = cx.listener(|this, ev: FileDropEvent, acx| {
            this.child_b_drops = ev.paths;
            acx.stop_propagation();
        });

        let mut root = div()
            .id(1)
            .size_full()
            .flex_row()
            .p(16)
            .gap(16)
            .bg(cx.theme().background)
            .child(
                cx,
                div()
                    .id(10)
                    .w(420)
                    .h(240)
                    .p(12)
                    .gap(12)
                    .flex_row()
                    .bg(cx.theme().card)
                    .on_file_drop(on_parent_drop)
                    .child(
                        cx,
                        div()
                            .id(11)
                            .w(180)
                            .h(200)
                            .bg(if self.hover_a {
                                cx.theme().primary
                            } else {
                                cx.theme().secondary
                            })
                            .on_file_hover(on_hover_a)
                            .on_file_drop(on_drop_a),
                    )
                    .child(
                        cx,
                        div()
                            .id(12)
                            .w(180)
                            .h(200)
                            .bg(if self.hover_b {
                                cx.theme().success
                            } else {
                                cx.theme().secondary
                            })
                            .on_file_hover(on_hover_b)
                            .on_file_drop(on_drop_b),
                    ),
            );

        if self.modal_open {
            root = root.child(
                cx,
                div()
                    .id(99)
                    .pos(0, 0)
                    .size_full()
                    .overlay()
                    .occlude_hit()
                    .bg(Color::rgba(0, 0, 0, 140)),
            );
        }

        root.into_element(cx)
    }
}

#[test]
fn test_declarative_file_hover_drop_bubbling_occlusion_and_fallback() {
    let mut engine = VeloxEngine::new(640, 360);
    let root = engine.mount_root(FileDropZoneApp {
        hover_a: false,
        hover_b: false,
        stop_child_propagation: false,
        modal_open: false,
        parent_drops: Vec::new(),
        child_a_drops: Vec::new(),
        child_b_drops: Vec::new(),
        last_render_saw_hover: None,
    });
    let _ = engine.step_frame_dt(16);

    let (ax, ay) = op_center(&engine, 11);
    let (bx, by) = op_center(&engine, 12);

    // 1. 悬停进入 Zone A -> hover_a = true，FrameScope::file_drop_hover_pos() 同步可见
    assert!(engine.dispatch_event(InputEvent::FileHovered { x: ax, y: ay }));
    assert!(engine.view(root).unwrap().hover_a);
    assert!(!engine.view(root).unwrap().hover_b);
    let _ = engine.step_frame_dt(16);
    assert_eq!(engine.view(root).unwrap().last_render_saw_hover, Some((ax, ay)));

    // 2. 悬停从 Zone A 移至 Zone B -> Zone A 收到 hovering=false，Zone B 收到 hovering=true
    assert!(engine.dispatch_event(InputEvent::FileHovered { x: bx, y: by }));
    assert!(!engine.view(root).unwrap().hover_a);
    assert!(engine.view(root).unwrap().hover_b);

    // 3. 悬停取消 -> Zone B 收到 hovering=false 且悬停坐标清零
    assert!(engine.dispatch_event(InputEvent::FileHoverCancelled));
    assert!(!engine.view(root).unwrap().hover_b);
    let _ = engine.step_frame_dt(16);
    assert_eq!(engine.view(root).unwrap().last_render_saw_hover, None);

    // 4. 多文件拖放到 Zone A（未 stop_propagation）-> Zone A 与父容器均收到完整 2 个文件
    let f1 = PathBuf::from("/tmp/readme.md");
    let f2 = PathBuf::from("/tmp/chart.png");
    assert!(engine.dispatch_file_drop(vec![f1.clone(), f2.clone()], ax, ay));
    assert_eq!(engine.view(root).unwrap().child_a_drops, vec![f1.clone(), f2.clone()]);
    assert_eq!(engine.view(root).unwrap().parent_drops, vec![f1.clone(), f2.clone()]);
    assert!(engine.take_dropped_files().is_empty(), "handled drops should not pile up in fallback queue");

    // 5. 开启 stop_propagation 后拖放到 Zone A -> 仅 Zone A 收到，父容器不再收到新文件
    {
        let v = engine.view_mut(root).unwrap();
        v.stop_child_propagation = true;
        v.parent_drops.clear();
        v.child_a_drops.clear();
    }
    let _ = engine.step_frame_dt(16);
    let f3 = PathBuf::from("/tmp/only_child.rs");
    assert!(engine.dispatch_file_drop(vec![f3.clone()], ax, ay));
    assert_eq!(engine.view(root).unwrap().child_a_drops, vec![f3.clone()]);
    assert!(engine.view(root).unwrap().parent_drops.is_empty());

    // 6. 兼容旧路径：push_dropped_file + InputEvent::FileDropped 自动驱动 on_file_drop
    engine.push_dropped_file(PathBuf::from("/tmp/via_event.txt"), bx, by);
    assert!(engine.dispatch_event(InputEvent::FileDropped { x: bx, y: by }));
    assert_eq!(
        engine.view(root).unwrap().child_b_drops,
        vec![PathBuf::from("/tmp/via_event.txt")]
    );

    // 7. 模态遮罩 `.overlay().occlude_hit()` 必须拦截穿透到底层拖放区
    {
        let v = engine.view_mut(root).unwrap();
        v.modal_open = true;
        v.child_a_drops.clear();
    }
    let _ = engine.step_frame_dt(16);
    let f_blocked = PathBuf::from("/tmp/blocked_by_modal.bin");
    assert!(!engine.dispatch_file_drop(vec![f_blocked.clone()], ax, ay));
    assert!(engine.view(root).unwrap().child_a_drops.is_empty());
    // 被模态遮罩挡住且模态未监听 on_file_drop 时，退回 take_dropped_files 供宿主兜底读取
    assert_eq!(engine.take_dropped_files(), vec![f_blocked]);

    // 8. 拖放到空白未监听区域（右下角 600, 320）-> 未被任何容器消费，完整保留至 take_dropped_files
    engine.view_mut(root).unwrap().modal_open = false;
    let _ = engine.step_frame_dt(16);
    let f_fallback = PathBuf::from("/tmp/unhandled.log");
    assert!(!engine.dispatch_file_drop(vec![f_fallback.clone()], 600, 320));
    assert_eq!(engine.take_dropped_files(), vec![f_fallback]);
}

#[cfg(feature = "gpu")]
#[test]
fn test_shared_prepared_wgpu_context_multi_renderer_reuse() {
    let Some(mut ctx) = velox_engine::renderers::wgpu::PreparedWgpuContext::init_headless() else {
        return;
    };
    let r1 = ctx.take_or_create_renderer(wgpu::TextureFormat::Bgra8Unorm);
    let r2 = ctx.take_or_create_renderer(wgpu::TextureFormat::Bgra8Unorm);
    assert_eq!(r1.slug_text_threshold_px(), r2.slug_text_threshold_px());
}

#[test]
fn test_scale_factor_change_forces_full_repaint_and_slug_bbox_norm_high_zoom() {
    struct DpiSlugView {
        shifted: bool,
    }
    impl View for DpiSlugView {
        fn render<'a>(&mut self, cx: &'a mut Scope<Self>) -> Element<'a> {
            div()
                .id(1)
                .size_full()
                .flex_col()
                .bg(Color::rgb(12, 16, 24))
                .p(16)
                .child(
                    cx,
                    div()
                        .id(2)
                        .w(if self.shifted { 240 } else { 120 })
                        .h(40)
                        .rounded(8)
                        .bg(Color::rgb(59, 130, 246))
                        .spring_bounds(Duration::from_millis(300)),
                )
                .child(
                    cx,
                    text("Il|Velox 繁體龍")
                        .size(48)
                        .color(Color::WHITE),
                )
                .into_element(cx)
        }
    }

    let mut engine = VeloxEngine::new(480, 200);
    engine.set_scale_factor(1.0);
    let root = engine.mount_root(DpiSlugView { shifted: false });
    let _ = engine.step_frame_dt(16);
    assert!(engine.step_frame_dt(16).is_empty());

    // 启动 Q4 亚像素弹簧过渡，在飞行途中模拟跨显示器 DPI 变化 (1.0 -> 2.0)
    engine.view_mut(root).unwrap().shifted = true;
    let _ = engine.step_frame_dt(16);
    assert!(engine.needs_redraw(), "spring animation should be mid-flight");

    engine.set_scale_factor(2.0);
    let dmg = engine.step_frame_dt(16);
    assert_eq!(
        dmg,
        &[Region::new(0, 0, 480, 200)],
        "DPI scale change must force full viewport repaint"
    );

    #[cfg(feature = "gpu")]
    {
        use velox_engine::renderers::wgpu::WgpuOffscreenRenderer;
        let mut gpu = WgpuOffscreenRenderer::new(960, 400);
        if gpu.ensure_gpu() {
            let ops = engine.cached_draw_ops();
            assert!(gpu.render_draw_ops_scaled(ops, engine.viewport_region(), 2.0));
            let lit_white = gpu
                .rgba_buffer
                .chunks_exact(4)
                .filter(|px| px[0] > 200 && px[1] > 200 && px[2] > 200)
                .count();
            assert!(
                lit_white > 1500,
                "BBox-normalized f16 Slug 2.0 must render crisp high-zoom narrow ASCII + CJK text, got {lit_white} white px"
            );
        }
    }
}

#[test]
fn test_web_canvas_integer_dpi_scale_switch_repaints_full_framebuffer() {
    use velox_engine::platform::web::WebCanvasApp;

    struct SolidView;
    impl View for SolidView {
        fn render<'a>(&mut self, cx: &'a mut Scope<Self>) -> Element<'a> {
            div()
                .id(1)
                .size_full()
                .bg(Color::rgb(30, 64, 175))
                .into_element(cx)
        }
    }

    let mut web = WebCanvasApp::new(160, 100);
    web.engine.mount_root(SolidView);
    assert!(web.step_frame(16) > 0);
    // 静止帧收敛为 0 脏区
    assert_eq!(web.step_frame(16), 0);

    // 从 1x 整数 DPI 切换至 2x：必须触发全视口脏区并填满整个 320x200 物理帧缓冲（右下角无透明空白）
    web.set_dpi_scale(2);
    let dirty_count = web.step_frame(16);
    assert!(
        dirty_count > 0,
        "set_dpi_scale(1 -> 2) on idle WebCanvasApp must emit full-viewport dirty rect"
    );
    assert_eq!(web.dirty_rects()[0].w, 320);
    assert_eq!(web.dirty_rects()[0].h, 200);
    let bytes = web.rgba_bytes();
    assert_eq!(bytes.len(), 320 * 200 * 4);
    let transparent_px = bytes.chunks_exact(4).filter(|px| px[3] == 0).count();
    assert_eq!(
        transparent_px, 0,
        "2x WebCanvasApp framebuffer must have 0 transparent/stale pixels after DPI switch"
    );
}

#[test]
fn test_close_last_window_then_open_new_window_in_same_callback() {
    struct ReplacementView;
    impl View for ReplacementView {
        fn render<'a>(&mut self, cx: &'a mut Scope<Self>) -> Element<'a> {
            div()
                .id(200)
                .size_full()
                .bg(Color::rgb(16, 185, 129))
                .into_element(cx)
        }
    }

    struct ReplaceTriggerView;
    impl View for ReplaceTriggerView {
        fn render<'a>(&mut self, cx: &'a mut Scope<Self>) -> Element<'a> {
            let on_replace = cx.listener(|_this, _: ClickEvent, acx| {
                // 同一回调中先关闭最后一个旧窗口，再打开新窗口
                acx.close_window();
                let _ = acx.open_window(
                    WindowOptions::new("Replacement Window").size(360, 240),
                    |wcx| wcx.new(|_| ReplacementView),
                );
            });
            div()
                .id(100)
                .size_full()
                .bg(Color::rgb(15, 23, 42))
                .on_click(cx, on_replace)
                .into_element(cx)
        }
    }

    let mut app = velox_engine::app::application().build_headless_multi(|cx| {
        let _ = velox_engine::app::open_window(
            WindowOptions::new("Initial Window").size(320, 200),
            cx,
            |wcx| wcx.new(|_| ReplaceTriggerView),
        );
    });
    let old_id = app.windows()[0].id;
    let _ = app.step_all_dt(16);
    assert!(app.window_mut(old_id).unwrap().engine.dispatch_click(50, 50));
    let alive = app.step_all_dt(16);
    assert_eq!(alive, 1, "closing last window then opening a new window in one callback must keep 1 window alive");
    assert_ne!(app.windows()[0].id, old_id);
    assert_eq!(app.windows()[0].options.title, "Replacement Window");
}

#[test]
fn test_tray_icon_builders_and_validation() {
    let default_icon = TrayIcon::default_velox();
    assert_eq!(default_icon.width, 32);
    assert_eq!(default_icon.height, 32);
    assert_eq!(default_icon.rgba.len(), 32 * 32 * 4);
    assert!(
        default_icon.rgba.chunks_exact(4).any(|px| px[3] > 200),
        "default Velox tray icon must contain opaque badge pixels"
    );

    // 校验非法尺寸与长度不匹配的 RGBA 均安全返回 None
    assert!(TrayIcon::from_rgba(vec![0; 16], 0, 4).is_none());
    assert!(TrayIcon::from_rgba(vec![0; 12], 2, 2).is_none());
    let custom = TrayIcon::from_rgba(vec![255; 16], 2, 2).expect("valid 2x2 RGBA icon");
    assert_eq!(custom.width, 2);
    assert_eq!(custom.height, 2);
}

#[test]
fn test_system_tray_hide_on_close_menu_updates_and_quit() {
    struct TrayDemoView;
    impl View for TrayDemoView {
        fn render<'a>(&mut self, cx: &'a mut Scope<Self>) -> Element<'a> {
            let on_hide = cx.listener(|_this, _: ClickEvent, acx| {
                acx.set_tray_tooltip("Velox Tray (Updated)");
                acx.hide_window();
            });
            div()
                .id(1)
                .size_full()
                .bg(Color::rgb(20, 24, 34))
                .on_click(cx, on_hide)
                .into_element(cx)
        }
    }

    let mut app = velox_engine::app::application()
        .with_tray(
            TrayOptions::new("Velox Tray Demo")
                .menu(vec![
                    TrayMenuItem::item(1, "Show / Hide"),
                    TrayMenuItem::item(2, "Update Menu").checked(true),
                    TrayMenuItem::separator(),
                    TrayMenuItem::item(99, "Quit"),
                ])
                .hide_on_close(true),
        )
        .on_tray_event(|ev, tcx| match ev {
            TrayEvent::Click => {
                tcx.toggle_main_window();
            }
            TrayEvent::DoubleClick | TrayEvent::MenuItem(1) => {
                tcx.show_main_window();
            }
            TrayEvent::MenuItem(2) => {
                tcx.set_tooltip("Menu Clicked");
                tcx.set_menu(vec![TrayMenuItem::item(99, "Quit Now")]);
            }
            TrayEvent::MenuItem(3) => {
                tcx.hide_main_window();
            }
            TrayEvent::MenuItem(99) => {
                tcx.quit();
            }
            _ => {}
        })
        .build_headless_multi(|cx| {
            let _ = velox_engine::app::open_window(
                WindowOptions::new("Tray Main").size(320, 200),
                cx,
                |wcx| wcx.new(|_| TrayDemoView),
            );
        });

    let main_id = app.windows()[0].id;
    let _ = app.step_all_dt(16);
    assert!(app.is_window_visible(main_id));
    assert_eq!(
        app.tray_options().map(|t| t.tooltip.as_str()),
        Some("Velox Tray Demo")
    );

    // 1. 开启 hide_on_close 时点击主窗关闭仅隐藏至托盘，进程与窗口仍存活
    app.request_close_window(main_id);
    assert_eq!(app.window_count(), 1);
    assert!(!app.is_window_visible(main_id));
    assert!(!app.quit_requested());

    // 2. 单击系统托盘图标立即恢复显示主窗；随后双击保持显示不反向隐藏
    app.dispatch_tray_event(TrayEvent::Click);
    assert!(app.is_window_visible(main_id));
    app.dispatch_tray_event(TrayEvent::DoubleClick);
    assert!(app.is_window_visible(main_id));

    // 2.5 显式菜单项 hide_main_window / show_main_window 确定性切换
    app.dispatch_tray_event(TrayEvent::MenuItem(3));
    assert!(!app.is_window_visible(main_id));
    app.dispatch_tray_event(TrayEvent::MenuItem(1));
    assert!(app.is_window_visible(main_id));

    // 3. 视图内通过 ActionScope 动态更新托盘 Tooltip 并主动隐藏至托盘
    assert!(app.window_mut(main_id).unwrap().engine.dispatch_click(40, 40));
    let _ = app.step_all_dt(16);
    assert!(!app.is_window_visible(main_id));
    assert_eq!(
        app.tray_options().map(|t| t.tooltip.as_str()),
        Some("Velox Tray (Updated)")
    );

    // 4. 点击托盘菜单项动态刷新菜单与提示
    app.dispatch_tray_event(TrayEvent::MenuItem(2));
    assert_eq!(
        app.tray_options().map(|t| t.tooltip.as_str()),
        Some("Menu Clicked")
    );
    assert_eq!(app.tray_options().unwrap().menu.len(), 1);

    // 5. 点击托盘 Quit 菜单项干净移除托盘并请求退出
    app.dispatch_tray_event(TrayEvent::MenuItem(99));
    assert!(app.quit_requested());
    assert!(app.tray_options().is_none());
    assert_eq!(app.window_count(), 0);
}

#[test]
fn test_scale_factor_change_preserves_ongoing_transition_animation() {
    struct AnimatedBoxView {
        expanded: bool,
    }
    impl View for AnimatedBoxView {
        fn render<'a>(&mut self, cx: &'a mut Scope<Self>) -> Element<'a> {
            let w = if self.expanded { 240 } else { 80 };
            let on_toggle = cx.listener(|this, _: ClickEvent, _acx| {
                this.expanded = !this.expanded;
            });
            div()
                .id(1)
                .size_full()
                .bg(Color::rgb(15, 23, 42))
                .child(
                    cx,
                    div()
                        .id(2)
                        .w(w)
                        .h(48)
                        .bg(Color::rgb(59, 130, 246))
                        .animate_bounds(core::time::Duration::from_millis(300))
                        .on_click(cx, on_toggle),
                )
                .into_element(cx)
        }
    }

    let mut engine = VeloxEngine::new(400, 200);
    engine.set_scale_factor(1.0);
    engine.mount_root(AnimatedBoxView { expanded: false });
    let _ = engine.step_frame_dt(16);

    // 触发 300ms 宽度过渡动画并推进到中段（约 64ms）
    assert!(engine.dispatch_click(20, 20));
    let _ = engine.step_frame_dt(32);
    let _ = engine.step_frame_dt(32);
    assert!(
        engine.needs_redraw(),
        "transition animation should keep engine active mid-flight"
    );
    let mid_w_before = engine
        .cached_draw_ops()
        .iter()
        .rev()
        .find(|op| op.id == Some(2))
        .expect("animated box draw op")
        .bounds
        .w;
    assert!(
        mid_w_before > 80 && mid_w_before < 240,
        "expected intermediate width before DPI switch, got {mid_w_before}"
    );

    // 模拟跨屏拖拽触发 DPI 切换（1.0x -> 1.5x）：
    // 必须触发全屏脏区重绘，且绝不把正在进行的过渡动画提前 snap 到终点 240px
    engine.set_scale_factor(1.5);
    let dmg = engine.step_frame_dt(16).to_vec();
    assert_eq!(
        dmg,
        vec![Region::new(0, 0, 400, 200)],
        "DPI switch must still force a full viewport repaint"
    );
    assert!(
        engine.needs_redraw(),
        "DPI switch must not prematurely finish ongoing transition animations"
    );
    let mid_w_after = engine
        .cached_draw_ops()
        .iter()
        .rev()
        .find(|op| op.id == Some(2))
        .expect("animated box draw op after DPI switch")
        .bounds
        .w;
    assert!(
        mid_w_after < 240 && mid_w_after >= mid_w_before,
        "animation should continue smoothly after DPI switch instead of snapping to 240, before={mid_w_before}, after={mid_w_after}"
    );
}
