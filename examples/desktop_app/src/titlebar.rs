//! 无边框一体化自定义标题栏（Client-Side Decorations / CSD）。
//!
//! 隐藏操作系统默认标题栏后，采用贴合 Windows 11 比例的紧凑 `36px`（`35px` 内容 + `1px` 底线）顶栏，
//! 并完全沿用画廊自身的语义化主题色板（`theme.sidebar` / `theme.border` / `theme.secondary`），
//! 与左侧导航栏及底部状态栏保持统一视觉语言：
//! - 左侧：Velox 图标、画廊标题、当前页面徽标与浏览历史前进/后退按钮；
//! - 中间：空白拖拽区（左键拖动移动窗口、双击最大化/还原、右键弹出 Windows 原生系统菜单）；
//! - 右侧：画廊功能按钮（Toast / HUD / 语言 / 明暗主题 / 关于）与 Windows 标准 `46×35` 窗口控制三键；
//!   所有按钮与组件均独立响应自身交互，左键不触发窗口拖拽/最大化，右键不弹出窗口系统菜单。

use crate::{GalleryApp, GalleryStory, VELOX_LOGO_SVG};
use velox_kit::component::{IconName, Svg};
use velox_kit::prelude::*;

const ARROW_LEFT_SVG: &str = "M19 12H5M12 19l-7-7 7-7";
const ARROW_RIGHT_SVG: &str = "M5 12h14M12 5l7 7-7 7";
const SUN_SVG: &str =
    "M12 17a5 5 0 1 0 0-10 5 5 0 0 0 0 10ZM12 1v2M12 21v2M4.22 4.22l1.42 1.42M18.36 18.36l1.42 1.42M1 12h2M21 12h2M4.22 19.78l1.42-1.42M18.36 5.64l1.42-1.42";
const MOON_SVG: &str = "M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79Z";
const WIN_CLOSE_SVG: &str = "M2 2L22 22M22 2L2 22";

/// 自定义标题栏标准高度（逻辑像素：`35px` 内容 + `1px` 底线，与 Windows 11 桌面工具栏比例一致）。
pub const TITLEBAR_HEIGHT: i16 = 36;

impl GalleryApp {
    /// 切换故事页并维护前进/后退浏览历史栈（供侧边栏与标题栏历史导航共用）。
    pub(crate) fn navigate_to_story(&mut self, story: GalleryStory) {
        if self.active_story == story {
            return;
        }
        self.active_story = story;
        if self.story_history_idx + 1 < self.story_history.len() {
            self.story_history.truncate(self.story_history_idx + 1);
        }
        self.story_history.push(story);
        if self.story_history.len() > 32 {
            self.story_history.remove(0);
        }
        self.story_history_idx = self.story_history.len().saturating_sub(1);
        self.event_count = self.event_count.saturating_add(1);
        self.last_synced_root_events = self.event_count;
        batch(|| {
            self.signals.active_story.set_if_changed(story);
            self.signals
                .event_count
                .update(|n| *n = n.saturating_add(1));
        });
    }

    /// 渲染与画廊主题完全一致的无边框自定义标题栏（总高 `36px` = `35px` 内容 + `1px` 底线）。
    pub(crate) fn render_custom_titlebar<'a>(
        &self,
        cx: &'a Scope<Self>,
        theme: CoreTheme,
        on_cycle_locale: &'a dyn Fn(ClickEvent, &mut ActionScope),
        on_trigger_toast: &'a dyn Fn(ClickEvent, &mut ActionScope),
        on_toggle_theme: &'a dyn Fn(ClickEvent, &mut ActionScope),
        on_open_about: &'a dyn Fn(ClickEvent, &mut ActionScope),
        on_toggle_hud: &'a dyn Fn(ClickEvent, &mut ActionScope),
    ) -> Div<'a> {
        let is_dark = self.theme_mode.is_dark();
        let hover_bg = theme.secondary;
        let active_bg = theme.border;
        // 极微 alpha=1 透明填充：视觉上完全融入 theme.sidebar，同时保证渲染管线输出带 `id` 与精确边界的 DrawOp
        let ghost_bg = if is_dark {
            Color::rgba(255, 255, 255, 1)
        } else {
            Color::rgba(15, 23, 42, 1)
        };
        let fg_text = theme.foreground;
        let muted_fg = theme.muted_foreground;

        let can_back = self.story_history_idx > 0;
        let can_fwd = self.story_history_idx + 1 < self.story_history.len();
        let on_hist_back = cx.listener(|this, _: ClickEvent, _acx| {
            if this.story_history_idx > 0 {
                this.story_history_idx -= 1;
                let target = this.story_history[this.story_history_idx];
                this.active_story = target;
                this.signals.active_story.set_if_changed(target);
                this.event_count = this.event_count.saturating_add(1);
            }
        });
        let on_hist_fwd = cx.listener(|this, _: ClickEvent, _acx| {
            if this.story_history_idx + 1 < this.story_history.len() {
                this.story_history_idx += 1;
                let target = this.story_history[this.story_history_idx];
                this.active_story = target;
                this.signals.active_story.set_if_changed(target);
                this.event_count = this.event_count.saturating_add(1);
            }
        });
        let on_brand_home = cx.listener(|this, _: ClickEvent, _acx| {
            this.navigate_to_story(GalleryStory::Overview);
        });

        // 右上角原生窗口控制按钮回调（最小化 / 最大化切换 / 关闭）
        let on_win_min = cx.listener(|_this, _: ClickEvent, acx| {
            acx.minimize_window();
            acx.skip_notify();
        });
        let on_win_max = cx.listener(|_this, _: ClickEvent, acx| {
            acx.toggle_maximize();
            acx.skip_notify();
        });
        let on_win_close = cx.listener(|_this, _: ClickEvent, acx| {
            acx.close_window();
            acx.skip_notify();
        });

        let active_story_label = cx.t(self.active_story.i18n_key());

        // 1. 左侧：Velox Logo + 画廊名称 + 细分隔线 + 当前故事页徽标 + 浏览历史前进/后退
        let left_cluster = div()
            .flex_row()
            .h_full()
            .pl(10)
            .gap(6)
            .items_center()
            .child(
                cx,
                div()
                    .id(112)
                    .h(24)
                    .px(6)
                    .gap(7)
                    .rounded(5)
                    .flex_row()
                    .items_center()
                    .bg(ghost_bg)
                    .hover_bg(hover_bg)
                    .active_bg(active_bg)
                    .cursor(CursorShape::Pointer)
                    .on_click(cx, on_brand_home)
                    .child(cx, Svg::new(105, VELOX_LOGO_SVG).square(18))
                    .child(
                        cx,
                        text(cx.t("app.title"))
                            .size(12)
                            .color(fg_text)
                            .nowrap(),
                    ),
            )
            .child(cx, div().w(1).h(13).mx(1).bg(theme.border))
            .child(
                cx,
                div()
                    .h(22)
                    .px(8)
                    .rounded(5)
                    .bg(theme.secondary)
                    .items_center()
                    .justify_center()
                    .child(
                        cx,
                        text(active_story_label)
                            .size(11)
                            .color(theme.secondary_foreground)
                            .nowrap(),
                    ),
            )
            .child(
                cx,
                div()
                    .flex_row()
                    .gap(2)
                    .ml(2)
                    .items_center()
                    .child(
                        cx,
                        div()
                            .id(118)
                            .w(24)
                            .h(24)
                            .rounded(5)
                            .items_center()
                            .justify_center()
                            .bg(ghost_bg)
                            .hover_bg(hover_bg)
                            .active_bg(active_bg)
                            .cursor(if can_back {
                                CursorShape::Pointer
                            } else {
                                CursorShape::Default
                            })
                            .on_click(cx, on_hist_back)
                            .child(
                                cx,
                                svg_icon(12, 12, ARROW_LEFT_SVG)
                                    .tint(if can_back {
                                        fg_text
                                    } else {
                                        muted_fg.scale_alpha(110)
                                    })
                                    .stroke_width(18),
                            ),
                    )
                    .child(
                        cx,
                        div()
                            .id(119)
                            .w(24)
                            .h(24)
                            .rounded(5)
                            .items_center()
                            .justify_center()
                            .bg(ghost_bg)
                            .hover_bg(hover_bg)
                            .active_bg(active_bg)
                            .cursor(if can_fwd {
                                CursorShape::Pointer
                            } else {
                                CursorShape::Default
                            })
                            .on_click(cx, on_hist_fwd)
                            .child(
                                cx,
                                svg_icon(12, 12, ARROW_RIGHT_SVG)
                                    .tint(if can_fwd {
                                        fg_text
                                    } else {
                                        muted_fg.scale_alpha(110)
                                    })
                                    .stroke_width(18),
                            ),
                    ),
            );

        // 2. 右侧：画廊功能按钮（Toast / HUD / 语言 / 主题 / 关于）+ 细分隔线 + Windows 标准 46×35 窗口控制三键
        let hud_bg = if self.inspector_enabled {
            theme.primary.scale_alpha(44)
        } else {
            ghost_bg
        };
        let hud_fg = if self.inspector_enabled {
            theme.primary
        } else {
            fg_text
        };
        let theme_icon_d = if is_dark { SUN_SVG } else { MOON_SVG };
        let theme_short = if is_dark {
            cx.t("toolbar.light_mode")
        } else {
            cx.t("toolbar.dark_mode")
        };
        let info_d = IconName::Info.svg_path().unwrap_or(WIN_CLOSE_SVG);

        #[cfg_attr(not(feature = "frame-metrics"), allow(unused_mut))]
        let mut action_row = div()
            .flex_row()
            .gap(3)
            .pr(8)
            .items_center();

        #[cfg(feature = "frame-metrics")]
        {
            if let Some(badge_handle) = self.fps_badge_view {
                action_row = action_row.child(
                    cx,
                    div()
                        .id(115)
                        .w(104)
                        .h(22)
                        .cursor(CursorShape::Pointer)
                        .on_click(cx, on_toggle_hud)
                        .child(cx, badge_handle),
                );
            } else {
                let perf = cx.frame_perf();
                let backend_tag = if perf.is_gpu_backend { "GPU" } else { "SW" };
                let fps_label = if perf.fps_x10 > 0 {
                    fmt!(
                        cx,
                        "{}.{} FPS · {}",
                        perf.fps_x10 / 10,
                        perf.fps_x10 % 10,
                        backend_tag
                    )
                } else if perf.presented_frames > 0 {
                    fmt!(cx, "--/{}Hz · {}", perf.refresh_hz, backend_tag)
                } else {
                    fmt!(cx, "--/{}Hz", perf.refresh_hz)
                };
                let fps_color = if perf.fps_x10 > 0 {
                    theme.primary
                } else {
                    muted_fg
                };
                action_row = action_row.child(
                    cx,
                    div()
                        .id(115)
                        .h(22)
                        .px(7)
                        .rounded(5)
                        .flex_row()
                        .items_center()
                        .bg(theme
                            .primary
                            .scale_alpha(if perf.fps_x10 > 0 { 22 } else { 10 }))
                        .cursor(CursorShape::Pointer)
                        .on_click(cx, on_toggle_hud)
                        .child(cx, text(fps_label).size(11).color(fps_color).nowrap()),
                );
            }
        }

        let right_cluster = div()
            .flex_row()
            .h_full()
            .items_center()
            .child(
                cx,
                action_row
                    .child(
                        cx,
                        div()
                            .id(101)
                            .h(24)
                            .px(8)
                            .rounded(5)
                            .flex_row()
                            .items_center()
                            .bg(ghost_bg)
                            .hover_bg(hover_bg)
                            .active_bg(active_bg)
                            .cursor(CursorShape::Pointer)
                            .on_click(cx, on_trigger_toast)
                            .child(
                                cx,
                                text(cx.t("toolbar.toast"))
                                    .size(12)
                                    .color(fg_text)
                                    .nowrap(),
                            ),
                    )
                    .child(
                        cx,
                        div()
                            .id(106)
                            .h(24)
                            .px(8)
                            .rounded(5)
                            .flex_row()
                            .items_center()
                            .bg(hud_bg)
                            .hover_bg(hover_bg)
                            .active_bg(active_bg)
                            .cursor(CursorShape::Pointer)
                            .on_click(cx, on_toggle_hud)
                            .child(cx, text(cx.t("toolbar.hud")).size(12).color(hud_fg).nowrap()),
                    )
                    .child(
                        cx,
                        div()
                            .id(104)
                            .h(24)
                            .px(8)
                            .rounded(5)
                            .flex_row()
                            .items_center()
                            .bg(ghost_bg)
                            .hover_bg(hover_bg)
                            .active_bg(active_bg)
                            .cursor(CursorShape::Pointer)
                            .on_click(cx, on_cycle_locale)
                            .child(
                                cx,
                                text(self.locale.native_short_name())
                                    .size(12)
                                    .color(fg_text)
                                    .nowrap(),
                            ),
                    )
                    .child(
                        cx,
                        div()
                            .id(102)
                            .h(24)
                            .px(8)
                            .gap(5)
                            .rounded(5)
                            .flex_row()
                            .items_center()
                            .bg(ghost_bg)
                            .hover_bg(hover_bg)
                            .active_bg(active_bg)
                            .cursor(CursorShape::Pointer)
                            .on_click(cx, on_toggle_theme)
                            .child(
                                cx,
                                svg_icon(12, 12, theme_icon_d)
                                    .tint(if is_dark {
                                        Color::rgb(250, 204, 21)
                                    } else {
                                        theme.primary
                                    })
                                    .stroke_width(18),
                            )
                            .child(cx, text(theme_short).size(12).color(fg_text).nowrap()),
                    )
                    .child(
                        cx,
                        div()
                            .id(103)
                            .w(24)
                            .h(24)
                            .rounded(5)
                            .items_center()
                            .justify_center()
                            .bg(ghost_bg)
                            .hover_bg(hover_bg)
                            .active_bg(active_bg)
                            .cursor(CursorShape::Pointer)
                            .on_click(cx, on_open_about)
                            .child(cx, svg_icon(13, 13, info_d).tint(fg_text).stroke_width(18)),
                    ),
            )
            .child(cx, div().w(1).h(14).bg(theme.border))
            .child(
                cx,
                div()
                    .id(107)
                    .w(46)
                    .h(35)
                    .items_center()
                    .justify_center()
                    .bg(ghost_bg)
                    .hover_bg(hover_bg)
                    .active_bg(active_bg)
                    .cursor(CursorShape::Pointer)
                    .on_click(cx, on_win_min)
                    // 原生 10×1 像素对齐 SDF 横线（175% DPI 下精确 18×2px，与 Win11 原生最小化图标完全一致）
                    .child(cx, div().w(10).h(1).bg(fg_text)),
            )
            .child(
                cx,
                div()
                    .id(108)
                    .w(46)
                    .h(35)
                    .items_center()
                    .justify_center()
                    .bg(ghost_bg)
                    .hover_bg(hover_bg)
                    .active_bg(active_bg)
                    .cursor(CursorShape::Pointer)
                    .on_click(cx, on_win_max)
                    // 原生 10×10 微圆角 1px SDF 方框（175% DPI 下精确 18×18px / 2px 线宽，与 Win11 Fluent 最大化图标完全一致）
                    .child(cx, div().w(10).h(10).rounded(1).border(1, fg_text)),
            )
            .child(
                cx,
                div()
                    .id(109)
                    .w(46)
                    .h(35)
                    .items_center()
                    .justify_center()
                    .bg(ghost_bg)
                    .hover_bg(Color::rgb(232, 17, 35))
                    .active_bg(Color::rgb(196, 15, 30))
                    .cursor(CursorShape::Pointer)
                    .on_click(cx, on_win_close)
                    // 满幅对角线路径（12×12 × 20/24 = 10×10 逻辑跨度，175% DPI 下与最小化/最大化图标同尺寸同线宽）
                    .child(
                        cx,
                        svg_icon(12, 12, WIN_CLOSE_SVG)
                            .tint(fg_text)
                            .stroke_width(22),
                    ),
            );

        div()
            .id(100)
            .flex_col()
            .w_full()
            .h(TITLEBAR_HEIGHT)
            .bg(theme.sidebar)
            .animate_color(Duration::from_millis(180))
            .child(
                cx,
                div()
                    .flex_row()
                    .w_full()
                    .h(TITLEBAR_HEIGHT - 1)
                    .items_center()
                    .justify_between()
                    .child(cx, left_cluster)
                    // 仅此处空白拖拽区响应左键移窗 / 双击最大化 / 右键原生系统菜单
                    .child(cx, div().flex_grow(1).h_full())
                    .child(cx, right_cluster),
            )
            .child(cx, div().w_full().h(1).bg(theme.border))
    }
}
