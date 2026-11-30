//! `Window & Drop` 故事页：
//! 端到端交互式展示 Velox 生产级原生桌面能力：
//! 1. **原生 OS 多窗口（Real Multi-Window）**：运行期通过 `acx.open_window(...)` 动态打开共享 GPU
//!    设备的子窗口，`Signal<T>` 跨窗口自动唤醒重绘，以及 `acx.set_window_title(...)` /
//!    `acx.close_window()` / `acx.close_window_by_id(...)`；
//! 2. **声明式 OS 文件拖放（File Drag-and-Drop）**：外层 + 嵌套优先子区域 `div().on_file_hover(...)`
//!    与 `div().on_file_drop(...)`，支持 `cx.is_file_hovering()` / `cx.file_drop_hover_pos()`、
//!    多文件原子批次投递与可切换的 `acx.stop_propagation()` 事件冒泡演示。

use super::{state_pill, story_header, story_section};
use crate::GalleryApp;
use velox_kit::component::{Badge, Button, Switch};
use velox_kit::prelude::*;

/// 单次文件拖放批次记录（保留投递区域、逻辑坐标与文件列表）。
#[derive(Clone, Debug)]
pub struct DropBatchRecord {
    pub zone: &'static str,
    pub x: i16,
    pub y: i16,
    pub paths: Vec<String>,
}

/// `Window & Drop` 故事页状态。
pub struct WindowDropDemoState {
    /// 主窗口与所有弹出子窗口共享的响应式计数器。
    pub shared_counter: Signal<i32>,
    /// 已通过 `acx.open_window` 打开的原生子窗口 ID 列表。
    pub child_window_ids: Vec<AppWindowId>,
    /// 子窗口打开序号（用于命名子窗口标题）。
    pub next_child_seq: u32,
    /// 主窗口标题动态重命名次数。
    pub main_title_epoch: u32,
    /// 最近一次窗口控制或拖放事件的状态摘要。
    pub last_action: String,
    /// 外层拖放区域当前是否处于 OS 文件悬停态。
    pub outer_hovering: bool,
    /// 嵌套优先子区域当前是否处于 OS 文件悬停态。
    pub priority_hovering: bool,
    /// 嵌套优先子区域是否调用 `acx.stop_propagation()` 拦截冒泡。
    pub priority_stop_propagation: bool,
    /// 最近一次文件悬停的窗口逻辑坐标。
    pub hover_pos: Option<(i16, i16)>,
    /// 文件拖放历史批次（按时间倒序保留最新 6 条）。
    pub drop_history: Vec<DropBatchRecord>,
    /// 系统托盘演示状态：当前托盘是否激活及提示文案更新次数。
    pub tray_active: bool,
    pub tray_tip_epoch: u32,
}

impl WindowDropDemoState {
    /// 初始化多窗口与文件拖放演示状态。
    pub fn new() -> Self {
        Self {
            shared_counter: Signal::new(1),
            child_window_ids: Vec::new(),
            next_child_seq: 1,
            main_title_epoch: 0,
            last_action: String::from(
                "Ready — launch a native child window or drag files from Explorer / Finder",
            ),
            outer_hovering: false,
            priority_hovering: false,
            priority_stop_propagation: true,
            hover_pos: None,
            drop_history: Vec::new(),
            tray_active: true,
            tray_tip_epoch: 0,
        }
    }

    fn push_drop_batch(&mut self, zone: &'static str, ev: &FileDropEvent) {
        let paths: Vec<String> = ev
            .paths
            .iter()
            .map(|p| {
                p.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| p.display().to_string())
            })
            .collect();
        self.last_action = format!(
            "Dropped {} file(s) on {} at ({}, {})",
            paths.len(),
            zone,
            ev.x,
            ev.y
        );
        self.drop_history.insert(
            0,
            DropBatchRecord {
                zone,
                x: ev.x,
                y: ev.y,
                paths,
            },
        );
        if self.drop_history.len() > 6 {
            self.drop_history.truncate(6);
        }
    }
}

impl Default for WindowDropDemoState {
    fn default() -> Self {
        Self::new()
    }
}

/// 由画廊运行期通过 `acx.open_window(...)` 动态弹出的真实原生 OS 子窗口视图。
///
/// 与主画廊共享同一个 `wgpu::Device`、`Signal<i32>` 计数器与 `Signal<ThemeMode>` 主题，
/// 并自带独立的 `on_file_hover` / `on_file_drop` 拖放区、动态改标题与自我关闭按钮。
pub struct ChildCounterWindowView {
    pub seq: u32,
    pub shared_counter: Signal<i32>,
    pub theme_mode: Signal<ThemeMode>,
    pub rename_count: u32,
    pub local_hovering: bool,
    pub local_drops: Vec<String>,
}

impl View for ChildCounterWindowView {
    fn render<'a>(&mut self, cx: &'a mut Scope<Self>) -> Element<'a> {
        let count = self.shared_counter.get();
        let theme = self.theme_mode.get().to_theme();
        cx.override_theme(theme);

        let on_dec = cx.listener(|this, _: ClickEvent, _acx| {
            this.shared_counter.update(|v| *v -= 1);
        });
        let on_inc = cx.listener(|this, _: ClickEvent, _acx| {
            this.shared_counter.update(|v| *v += 1);
        });
        let on_reset = cx.listener(|this, _: ClickEvent, _acx| {
            this.shared_counter.set(0);
        });
        let on_rename = cx.listener(|this, _: ClickEvent, acx| {
            this.rename_count = this.rename_count.saturating_add(1);
            let next_title = format!(
                "Velox Child #{} (Renamed #{})",
                this.seq, this.rename_count
            );
            acx.set_window_title(next_title);
        });
        let on_close = cx.listener(|_this, _: ClickEvent, acx| {
            acx.close_window();
        });
        let on_hover = cx.listener(|this, ev: FileHoverEvent, _acx| {
            this.local_hovering = ev.hovering;
        });
        let on_drop = cx.listener(|this, ev: FileDropEvent, acx| {
            this.local_hovering = false;
            this.local_drops = ev
                .paths
                .iter()
                .map(|p| {
                    p.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| p.display().to_string())
                })
                .collect();
            acx.stop_propagation();
        });

        let header_title = fmt!(cx, "Native Child Window #{}", self.seq);
        let counter_text = fmt!(cx, "{}", count);
        let drop_hint = if this_or_empty(&self.local_drops) {
            if self.local_hovering || cx.is_file_hovering() {
                StrRef::from("Release to drop files into this child window...")
            } else {
                StrRef::from("Drop OS files directly into this child window")
            }
        } else {
            fmt!(
                cx,
                "Received {} file(s): {}",
                self.local_drops.len(),
                self.local_drops.join(", ")
            )
        };

        let drop_border = if self.local_hovering || cx.is_file_hovering() {
            theme.primary
        } else {
            theme.border
        };

        div()
            .id(3900)
            .size_full()
            .flex_col()
            .p(18)
            .gap(14)
            .bg(theme.background)
            .child(
                cx,
                div()
                    .flex_row()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(cx, text(header_title).size(16).color(theme.foreground))
                    .child(cx, Badge::new("Shared GPU + Signal").info()),
            )
            .child(
                cx,
                div()
                    .flex_col()
                    .w_full()
                    .p(14)
                    .gap(10)
                    .rounded(8)
                    .bg(theme.card)
                    .border(1, theme.border)
                    .child(
                        cx,
                        text("Cross-Window Shared Signal<i32>")
                            .size(12)
                            .color(theme.muted_foreground),
                    )
                    .child(
                        cx,
                        div()
                            .flex_row()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(cx, text(counter_text).size(28).color(theme.primary))
                            .child(
                                cx,
                                div()
                                    .flex_row()
                                    .gap(8)
                                    .child(cx, Button::new(3901, "-1").outline().small().on_click(on_dec))
                                    .child(cx, Button::new(3902, "+1").primary().small().on_click(on_inc))
                                    .child(cx, Button::new(3903, "Reset").secondary().small().on_click(on_reset)),
                            ),
                    ),
            )
            .child(
                cx,
                div()
                    .id(3910)
                    .w_full()
                    .flex_grow(1)
                    .p(12)
                    .rounded(8)
                    .bg(if self.local_hovering {
                        theme.secondary
                    } else {
                        theme.card
                    })
                    .border(2, drop_border)
                    .items_center()
                    .justify_center()
                    .on_file_hover(on_hover)
                    .on_file_drop(on_drop)
                    .child(cx, text(drop_hint).size(12).color(theme.foreground)),
            )
            .child(
                cx,
                div()
                    .flex_row()
                    .w_full()
                    .gap(8)
                    .justify_end()
                    .child(
                        cx,
                        Button::new(3904, "Rename Window")
                            .outline()
                            .small()
                            .on_click(on_rename),
                    )
                    .child(
                        cx,
                        Button::new(3905, "Close Window")
                            .danger()
                            .small()
                            .on_click(on_close),
                    ),
            )
            .into_element(cx)
    }
}

#[inline]
fn this_or_empty(v: &[String]) -> bool {
    v.is_empty()
}

impl GalleryApp {
    pub(crate) fn render_story_window_drop<'a>(
        &self,
        cx: &'a Scope<Self>,
        theme: CoreTheme,
    ) -> Div<'a> {
        // 仅在当前故事页激活时订阅共享计数器，保证跨窗口修改立即唤醒本页重绘
        let shared_val = self.window_drop.shared_counter.get();
        let global_hover_pos = cx.file_drop_hover_pos();
        let any_file_hovering = cx.is_file_hovering()
            || self.window_drop.outer_hovering
            || self.window_drop.priority_hovering;

        // 1. 多窗口交互回调
        let on_open_child = cx.listener(|this, _: ClickEvent, acx| {
            let seq = this.window_drop.next_child_seq;
            this.window_drop.next_child_seq = seq.saturating_add(1);
            let shared_counter = this.window_drop.shared_counter.clone();
            let theme_mode = this.signals.theme_mode.clone();
            let title = format!("Velox Child Window #{seq} — Shared Signal");
            if let Some(win_handle) = acx.open_window(
                WindowOptions::new(title).size(440, 320),
                move |wcx| {
                    wcx.new(|_| ChildCounterWindowView {
                        seq,
                        shared_counter,
                        theme_mode,
                        rename_count: 0,
                        local_hovering: false,
                        local_drops: Vec::new(),
                    })
                },
            ) {
                let win_id = win_handle.id();
                this.window_drop.child_window_ids.push(win_id);
                this.window_drop.last_action = format!(
                    "Opened native OS child window #{seq} (AppWindowId={}) sharing GPU device",
                    win_id.0
                );
            } else {
                this.window_drop.last_action = String::from(
                    "Window command queue unavailable (run inside application().run / build_headless_multi)",
                );
            }
            this.event_count = this.event_count.saturating_add(1);
        });

        let on_inc_shared = cx.listener(|this, _: ClickEvent, _acx| {
            this.window_drop.shared_counter.update(|v| *v += 1);
            let cur = this.window_drop.shared_counter.get_untracked();
            this.window_drop.last_action = format!(
                "Updated shared Signal<i32> to {cur} — all open windows wake automatically"
            );
            this.event_count = this.event_count.saturating_add(1);
        });

        let on_reset_shared = cx.listener(|this, _: ClickEvent, _acx| {
            this.window_drop.shared_counter.set(0);
            this.window_drop.last_action =
                String::from("Reset shared Signal<i32> to 0 across all windows");
            this.event_count = this.event_count.saturating_add(1);
        });

        let on_rename_main = cx.listener(|this, _: ClickEvent, acx| {
            this.window_drop.main_title_epoch =
                this.window_drop.main_title_epoch.saturating_add(1);
            let epoch = this.window_drop.main_title_epoch;
            let new_title = format!("Velox Component Gallery — Dynamic Title #{epoch}");
            acx.set_window_title(new_title.clone());
            this.window_drop.last_action =
                format!("Called acx.set_window_title({new_title:?})");
            this.event_count = this.event_count.saturating_add(1);
        });

        let on_close_last_child = cx.listener(|this, _: ClickEvent, acx| {
            if let Some(last_id) = this.window_drop.child_window_ids.pop() {
                acx.close_window_by_id(last_id);
                this.window_drop.last_action = format!(
                    "Requested remote close via acx.close_window_by_id({})",
                    last_id.0
                );
            } else {
                this.window_drop.last_action =
                    String::from("No spawned child windows to close");
            }
            this.event_count = this.event_count.saturating_add(1);
        });

        // 2. 声明式 OS 文件拖放回调（外层容器 + 嵌套优先子区域）
        let on_toggle_stop_prop = cx.listener(|this, checked: bool, _acx| {
            this.window_drop.priority_stop_propagation = checked;
            this.window_drop.last_action = if checked {
                String::from("Priority Sub-Zone now calls acx.stop_propagation()")
            } else {
                String::from("Priority Sub-Zone lets FileDropEvent bubble to Outer Zone")
            };
            this.event_count = this.event_count.saturating_add(1);
        });

        let on_clear_drops = cx.listener(|this, _: ClickEvent, _acx| {
            this.window_drop.drop_history.clear();
            this.window_drop.last_action = String::from("Cleared file drop batch history");
            this.event_count = this.event_count.saturating_add(1);
        });

        let on_outer_hover = cx.listener(|this, ev: FileHoverEvent, _acx| {
            this.window_drop.outer_hovering = ev.hovering;
            this.window_drop.hover_pos = if ev.hovering {
                Some((ev.x, ev.y))
            } else {
                None
            };
        });

        let on_outer_drop = cx.listener(|this, ev: FileDropEvent, _acx| {
            this.window_drop.outer_hovering = false;
            this.window_drop.hover_pos = None;
            this.window_drop.push_drop_batch("Outer Zone", &ev);
            this.event_count = this.event_count.saturating_add(1);
        });

        let on_priority_hover = cx.listener(|this, ev: FileHoverEvent, _acx| {
            this.window_drop.priority_hovering = ev.hovering;
            this.window_drop.hover_pos = if ev.hovering {
                Some((ev.x, ev.y))
            } else {
                None
            };
        });

        let on_priority_drop = cx.listener(|this, ev: FileDropEvent, acx| {
            this.window_drop.priority_hovering = false;
            this.window_drop.hover_pos = None;
            if this.window_drop.priority_stop_propagation {
                this.window_drop
                    .push_drop_batch("Priority Sub-Zone (stopped)", &ev);
                acx.stop_propagation();
            } else {
                this.window_drop
                    .push_drop_batch("Priority Sub-Zone (bubbled)", &ev);
            }
            this.event_count = this.event_count.saturating_add(1);
        });

        // Section 1: Native OS Multi-Window
        let counter_pill = fmt!(cx, "Shared Signal: {}", shared_val);
        let child_count_pill = fmt!(
            cx,
            "Spawned Children: {}",
            self.window_drop.child_window_ids.len()
        );
        let title_epoch_pill = fmt!(cx, "Title Renames: {}", self.window_drop.main_title_epoch);

        let mut child_badges = div().flex_row().flex_wrap().gap(6).items_center();
        if self.window_drop.child_window_ids.is_empty() {
            child_badges = child_badges.child(
                cx,
                text("No child windows open yet — click \"Open Child Window\" to spawn a live OS window.")
                    .size(11)
                    .color(theme.muted_foreground),
            );
        } else {
            for wid in &self.window_drop.child_window_ids {
                child_badges = child_badges.child(
                    cx,
                    Badge::new(fmt!(cx, "Window #{}", wid.0)).info(),
                );
            }
        }

        let multi_window_section = story_section(
            cx,
            theme,
            "Native OS Multi-Window & Shared GPU Device",
            "acx.open_window() · acx.close_window_by_id() · acx.set_window_title() · Cross-window Signal<T>",
        )
        .child(
            cx,
            div()
                .flex_row()
                .flex_wrap()
                .w_full()
                .gap(8)
                .items_center()
                .child(cx, state_pill(cx, theme, counter_pill))
                .child(cx, state_pill(cx, theme, child_count_pill))
                .child(cx, state_pill(cx, theme, title_epoch_pill))
                .child(cx, Badge::new("Shared wgpu::Device").success())
                .child(cx, Badge::new("Independent Partial Repaint").info()),
        )
        .child(
            cx,
            div()
                .flex_row()
                .flex_wrap()
                .w_full()
                .gap(8)
                .items_center()
                .child(
                    cx,
                    Button::new(2910, "Open Child Window")
                        .primary()
                        .small()
                        .on_click(on_open_child),
                )
                .child(
                    cx,
                    Button::new(2911, "+1 Shared Counter")
                        .secondary()
                        .small()
                        .on_click(on_inc_shared),
                )
                .child(
                    cx,
                    Button::new(2912, "Reset Counter")
                        .outline()
                        .small()
                        .on_click(on_reset_shared),
                )
                .child(
                    cx,
                    Button::new(2913, "Rename Main Window")
                        .outline()
                        .small()
                        .on_click(on_rename_main),
                )
                .child(
                    cx,
                    Button::new(2914, "Close Last Child")
                        .danger()
                        .small()
                        .on_click(on_close_last_child),
                ),
        )
        .child(
            cx,
            div()
                .flex_col()
                .w_full()
                .p(10)
                .gap(6)
                .rounded(6)
                .bg(theme.background)
                .border(1, theme.border)
                .child(cx, child_badges)
                .child(
                    cx,
                    text(cx.arena().alloc_str(&self.window_drop.last_action))
                        .size(11)
                        .color(theme.foreground),
                ),
        );

        // Section 2: Declarative OS File Drag-and-Drop
        let hover_pos = global_hover_pos.or(self.window_drop.hover_pos);
        let hover_pill = match hover_pos {
            Some((hx, hy)) => fmt!(cx, "Hovering at ({}, {})", hx, hy),
            None => StrRef::from("Hover: Idle"),
        };
        let batch_pill = fmt!(cx, "Batches: {}", self.window_drop.drop_history.len());

        let outer_border = if self.window_drop.outer_hovering || any_file_hovering {
            theme.primary
        } else {
            theme.border
        };
        let outer_bg = if self.window_drop.outer_hovering {
            theme.secondary
        } else {
            theme.background
        };

        let priority_border = if self.window_drop.priority_hovering {
            theme.success
        } else if self.window_drop.priority_stop_propagation {
            theme.primary
        } else {
            theme.border
        };
        let priority_bg = if self.window_drop.priority_hovering {
            theme.secondary
        } else {
            theme.card
        };

        let mut history_box = div()
            .flex_col()
            .w_full()
            .p(10)
            .gap(6)
            .rounded(6)
            .bg(theme.background)
            .border(1, theme.border);
        if self.window_drop.drop_history.is_empty() {
            history_box = history_box.child(
                cx,
                text("No files dropped yet. Drag single or multiple files from Explorer / Finder into either zone above.")
                    .size(11)
                    .color(theme.muted_foreground),
            );
        } else {
            for (idx, rec) in self.window_drop.drop_history.iter().take(4).enumerate() {
                let files_joined = rec.paths.join(", ");
                let line = fmt!(
                    cx,
                    "#{} [{}] ({}, {}) -> {} file(s): {}",
                    idx + 1,
                    rec.zone,
                    rec.x,
                    rec.y,
                    rec.paths.len(),
                    files_joined
                );
                history_box = history_box.child(
                    cx,
                    div()
                        .flex_row()
                        .w_full()
                        .gap(8)
                        .items_center()
                        .child(
                            cx,
                            if rec.zone.starts_with("Priority") {
                                Badge::new("Sub-Zone").success()
                            } else {
                                Badge::new("Outer").info()
                            },
                        )
                        .child(cx, text(line).size(11).color(theme.foreground).ellipsis()),
                );
            }
        }

        let file_drop_section = story_section(
            cx,
            theme,
            "Declarative OS File Drag-and-Drop",
            "div().on_file_hover() · div().on_file_drop() · cx.is_file_hovering() · Atomic multi-file batches",
        )
        .child(
            cx,
            div()
                .flex_row()
                .flex_wrap()
                .w_full()
                .justify_between()
                .items_center()
                .gap(8)
                .child(
                    cx,
                    div()
                        .flex_row()
                        .gap(12)
                        .items_center()
                        .child(
                            cx,
                            Switch::new(2905, self.window_drop.priority_stop_propagation)
                                .label("Sub-Zone stop_propagation()")
                                .on_change(on_toggle_stop_prop),
                        )
                        .child(cx, state_pill(cx, theme, hover_pill))
                        .child(cx, state_pill(cx, theme, batch_pill)),
                )
                .child(
                    cx,
                    Button::new(2906, "Clear Log")
                        .outline()
                        .small()
                        .on_click(on_clear_drops),
                ),
        )
        .child(
            cx,
            div()
                .id(2900)
                .w_full()
                .p(16)
                .gap(14)
                .rounded(10)
                .bg(outer_bg)
                .border(2, outer_border)
                .flex_row()
                .items_center()
                .justify_between()
                .on_file_hover(on_outer_hover)
                .on_file_drop(on_outer_drop)
                .child(
                    cx,
                    div()
                        .flex_col()
                        .flex_grow(1)
                        .gap(6)
                        .child(
                            cx,
                            div()
                                .flex_row()
                                .gap(8)
                                .items_center()
                                .child(
                                    cx,
                                    text("Outer Drop Zone (id = 2900)")
                                        .size(14)
                                        .color(theme.foreground),
                                )
                                .child(
                                    cx,
                                    if self.window_drop.outer_hovering {
                                        Badge::new("HOVERING").primary()
                                    } else {
                                        Badge::new("on_file_drop").secondary()
                                    },
                                ),
                        )
                        .child(
                            cx,
                            text("Drag one or more files from your OS file manager anywhere in this container.")
                                .size(12)
                                .color(theme.muted_foreground),
                        )
                        .child(
                            cx,
                            text("Multi-file drops arrive atomically as Vec<PathBuf>; modals with .occlude_hit() block drops automatically.")
                                .size(11)
                                .color(theme.muted_foreground),
                        ),
                )
                .child(
                    cx,
                    div()
                        .id(2901)
                        .w(340)
                        .p(14)
                        .gap(6)
                        .rounded(8)
                        .bg(priority_bg)
                        .border(2, priority_border)
                        .flex_col()
                        .on_file_hover(on_priority_hover)
                        .on_file_drop(on_priority_drop)
                        .child(
                            cx,
                            div()
                                .flex_row()
                                .w_full()
                                .justify_between()
                                .items_center()
                                .child(
                                    cx,
                                    text("Nested Priority Sub-Zone")
                                        .size(13)
                                        .color(theme.foreground),
                                )
                                .child(
                                    cx,
                                    if self.window_drop.priority_stop_propagation {
                                        Badge::new("stop_propagation").success()
                                    } else {
                                        Badge::new("Bubbles Up").warning()
                                    },
                                ),
                        )
                        .child(
                            cx,
                            text(if self.window_drop.priority_hovering {
                                "Release now — Priority Sub-Zone targeted!"
                            } else {
                                "Drop here to test hit-testing priority & event bubbling."
                            })
                            .size(11)
                            .color(theme.muted_foreground),
                        ),
                ),
        )
        .child(cx, history_box);

        // Section 3: Native System Tray
        let on_hide_to_tray = cx.listener(|this, _: ClickEvent, acx| {
            this.window_drop.last_action =
                String::from("Window hidden to System Tray — click tray icon to restore");
            acx.hide_window();
            this.event_count = this.event_count.saturating_add(1);
        });
        let on_update_tray_tip = cx.listener(|this, _: ClickEvent, acx| {
            let epoch = this.window_drop.tray_tip_epoch.saturating_add(1);
            this.window_drop.tray_tip_epoch = epoch;
            let tip = format!("Velox Gallery (Counter: {} · Tip #{})", this.window_drop.shared_counter.get_untracked(), epoch);
            acx.set_tray_tooltip(tip.clone());
            this.window_drop.last_action = format!("Updated System Tray tooltip -> \"{tip}\"");
            this.event_count = this.event_count.saturating_add(1);
        });
        let on_toggle_tray = cx.listener(|this, _: ClickEvent, acx| {
            if this.window_drop.tray_active {
                acx.remove_tray();
                this.window_drop.tray_active = false;
                this.window_drop.last_action = String::from("Removed System Tray icon");
            } else {
                acx.set_tray(
                    TrayOptions::new("Velox Component Gallery")
                        .icon(TrayIcon::default_velox())
                        .menu(vec![
                            TrayMenuItem::item(1, "Show / Hide Gallery"),
                            TrayMenuItem::item(2, "Show All Windows"),
                            TrayMenuItem::separator(),
                            TrayMenuItem::item(99, "Quit Velox Gallery"),
                        ]),
                );
                this.window_drop.tray_active = true;
                this.window_drop.last_action = String::from("Restored System Tray icon & menu");
            }
            this.event_count = this.event_count.saturating_add(1);
        });

        let tray_section = story_section(
            cx,
            theme,
            "Native System Tray & Background Resident Mode",
            "Application::with_tray() · acx.hide_window() · acx.set_tray_tooltip() · acx.remove_tray()",
        )
        .child(
            cx,
            div()
                .flex_row()
                .flex_wrap()
                .gap(8)
                .items_center()
                .child(
                    cx,
                    if self.window_drop.tray_active {
                        Badge::new("Tray Active").success()
                    } else {
                        Badge::new("Tray Removed").secondary()
                    },
                )
                .child(
                    cx,
                    state_pill(
                        cx,
                        theme,
                        fmt!(cx, "Tooltip Updates: {}", self.window_drop.tray_tip_epoch),
                    ),
                )
                .child(
                    cx,
                    Button::new(2930, "Hide to Tray")
                        .primary()
                        .small()
                        .on_click(on_hide_to_tray),
                )
                .child(
                    cx,
                    Button::new(2931, "Update Tray Tooltip")
                        .outline()
                        .small()
                        .on_click(on_update_tray_tip),
                )
                .child(
                    cx,
                    Button::new(
                        2932,
                        if self.window_drop.tray_active {
                            "Remove Tray Icon"
                        } else {
                            "Restore Tray Icon"
                        },
                    )
                    .secondary()
                    .small()
                    .on_click(on_toggle_tray),
                ),
        );

        div()
            .flex_col()
            .w_full()
            .gap(14)
            .child(
                cx,
                story_header(
                    cx,
                    theme,
                    "Native Multi-Window & OS File Drop",
                    "Shared GPU multi-window spawning, cross-window Signal sync, native System Tray & declarative file drag-and-drop",
                    "velox_engine::app + tray + div",
                ),
            )
            .child(cx, multi_window_section)
            .child(cx, file_drop_section)
            .child(cx, tray_section)
    }
}
