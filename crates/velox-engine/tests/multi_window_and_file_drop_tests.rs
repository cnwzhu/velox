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
