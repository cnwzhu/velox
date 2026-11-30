//! `Dialog & Modal` 故事页：使用 `velox-component` 交互式唤起自带弹簧/回弹入场动画的
//! `Dialog`、`AlertDialog (Destructive)`、`Modal`、`Sheet` 与 `Notification`（支持遮罩拦截与 Esc 关闭）。

use super::{state_pill, story_header, story_section};
use crate::GalleryApp;
use velox_kit::component::Button;
use velox_kit::prelude::*;

const ICON_DIALOG: &str = "M3 5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5ZM3 9h18";
const ICON_ALERT: &str = "M10.29 3.86 1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0ZM12 9v4M12 17h.01";
const ICON_MODAL: &str = "M12 2 2 7l10 5 10-5-10-5ZM2 17l10 5 10-5M2 12l10 5 10-5";
const ICON_SHEET: &str = "M3 5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5ZM15 3v18";
const ICON_BELL: &str = "M18 8A6 6 0 0 0 6 8c0 7-3 9-3 9h18s-3-2-3-9M13.73 21a2 2 0 0 1-3.46 0";

impl GalleryApp {
    pub(crate) fn render_story_overlays<'a>(
        &self,
        cx: &'a Scope<Self>,
        theme: CoreTheme,
    ) -> Div<'a> {
        let on_open_dialog = cx.listener(|this, _: ClickEvent, _acx| {
            this.demo_dialog_open = true;
            this.last_overlay_result = "Opened Dialog (press Escape or Close)";
            this.event_count = this.event_count.saturating_add(1);
        });
        let on_open_alert = cx.listener(|this, _: ClickEvent, _acx| {
            this.demo_alert_dialog_open = true;
            this.last_overlay_result = "Opened Destructive AlertDialog (press Escape to cancel)";
            this.event_count = this.event_count.saturating_add(1);
        });
        let on_open_modal = cx.listener(|this, _: ClickEvent, _acx| {
            this.demo_modal_open = true;
            this.last_overlay_result = "Opened Modal (click backdrop or press Escape)";
            this.event_count = this.event_count.saturating_add(1);
        });
        let on_open_sheet = cx.listener(|this, _: ClickEvent, _acx| {
            this.demo_sheet_open = true;
            this.last_overlay_result = "Opened Right Sheet Drawer (press Escape to dismiss)";
            this.event_count = this.event_count.saturating_add(1);
        });
        let on_open_notif = cx.listener(|this, _: ClickEvent, _acx| {
            this.notification_open = true;
            this.last_overlay_result = "Spawned floating Notification toast";
            this.event_count = this.event_count.saturating_add(1);
        });

        let trigger_card = |id: u32,
                            icon_d: &'static str,
                            accent: Color,
                            title: &'a str,
                            desc: &'a str,
                            btn: Element<'a>|
         -> Div<'a> {
            div()
                .id(id)
                .flex_col()
                .flex_grow(1)
                .h(156)
                .p(16)
                .gap(10)
                .rounded(10)
                .bg(theme.card)
                .hover_bg(theme.secondary)
                .border(1, theme.border)
                .animate_color(Duration::from_millis(160))
                .justify_between()
                .child(
                    cx,
                    div()
                        .flex_col()
                        .gap(8)
                        .child(
                            cx,
                            div()
                                .flex_row()
                                .gap(8)
                                .items_center()
                                .child(
                                    cx,
                                    div()
                                        .w(26)
                                        .h(26)
                                        .rounded(6)
                                        .bg(accent.scale_alpha(32))
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            cx,
                                            svg_icon(14, 14, icon_d).tint(accent).stroke_width(18),
                                        ),
                                )
                                .child(cx, text(title).size(14).color(theme.foreground)),
                        )
                        .child(cx, text(desc).size(12).color(theme.muted_foreground)),
                )
                .child(cx, btn)
        };

        // 均分两行网格（3 + 2）：彻底消除 4+1 孤立卡片，按钮基线严格对齐
        let row_dialogs = div()
            .id(1650)
            .flex_row()
            .w_full()
            .gap(14)
            .auto_animate_with(Duration::from_millis(220))
            .stagger(Duration::from_millis(40))
            .child(
                cx,
                trigger_card(
                    1651,
                    ICON_DIALOG,
                    theme.primary,
                    "Standard Dialog",
                    "EaseOutBack spring entry, SVG close icon, ghost fade-out & Escape dismiss.",
                    Button::new(1601, "Open Dialog")
                        .primary()
                        .on_click(on_open_dialog)
                        .into_element(cx),
                ),
            )
            .child(
                cx,
                trigger_card(
                    1652,
                    ICON_ALERT,
                    theme.danger,
                    "AlertDialog (Destructive)",
                    "Destructive confirm button, spring entry, ghost fade-out & Escape cancel.",
                    Button::new(1602, "Delete Workspace")
                        .danger()
                        .on_click(on_open_alert)
                        .into_element(cx),
                ),
            )
            .child(
                cx,
                trigger_card(
                    1653,
                    ICON_MODAL,
                    theme.info,
                    "Centered Modal",
                    "Backdrop fade-in occlusion & click-outside / Escape dismissal.",
                    Button::new(1603, "Open Modal")
                        .outline()
                        .on_click(on_open_modal)
                        .into_element(cx),
                ),
            );

        let row_drawers = div()
            .id(1656)
            .flex_row()
            .w_full()
            .gap(14)
            .stagger(Duration::from_millis(45))
            .child(
                cx,
                trigger_card(
                    1654,
                    ICON_SHEET,
                    theme.primary,
                    "Side Sheet Drawer",
                    "Directional Spring slide-in & ghost slide-out drawer with Escape dismiss.",
                    Button::new(1604, "Open Sheet")
                        .outline()
                        .on_click(on_open_sheet)
                        .into_element(cx),
                ),
            )
            .child(
                cx,
                trigger_card(
                    1655,
                    ICON_BELL,
                    theme.success,
                    "Floating Notification",
                    "Spring slide-in top-right toast with zero-config ghost slide-out exit.",
                    Button::new(1605, "Show Notification")
                        .secondary()
                        .on_click(on_open_notif)
                        .into_element(cx),
                ),
            );

        let status_section = story_section(
            cx,
            theme,
            "Overlay Lifecycle & Escape Handling",
            "All overlays use .overlay().occlude_hit() + std spring enter animations + Escape dismissal",
        )
        .child(
            cx,
            div()
                .flex_row()
                .gap(10)
                .items_center()
                .child(cx, text("Last Action:").size(12).color(theme.muted_foreground))
                .child(cx, state_pill(cx, theme, self.last_overlay_result)),
        );

        div()
            .flex_col()
            .w_full()
            .gap(16)
            .child(
                cx,
                story_header(
                    cx,
                    theme,
                    "Dialog, AlertDialog, Modal & Sheet",
                    "Themed velox-component overlays with std spring entry animations, hit occlusion & Escape dismissal.",
                    "velox_component::{Dialog, AlertDialog, Modal, Sheet}",
                ),
            )
            .child(cx, row_dialogs)
            .child(cx, row_drawers)
            .child(cx, status_section)
    }
}
