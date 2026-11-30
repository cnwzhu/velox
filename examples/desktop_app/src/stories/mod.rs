//! `Velox Component Gallery` 交互式组件画廊故事页面集合（按功能域分组组织）。

mod buttons;
pub(crate) mod canvas;
pub(crate) mod chat;
mod data;
mod editor;
mod effects;
mod engine_lab;
mod feedback;
mod icons_settings;
mod inputs;
pub(crate) mod motion;
mod navigation;
mod overlays;
mod overview;
mod selection;
mod sliders;
pub(crate) mod window_drop;

use velox_kit::prelude::*;

/// 统一渲染 Story 页头（标题 + 副标题说明 + 模块 API 徽标 + 底部分隔线）。
pub(crate) fn story_header<'a>(
    cx: &'a FrameScope,
    theme: CoreTheme,
    title: impl Into<StrRef<'a>>,
    subtitle: impl Into<StrRef<'a>>,
    api_tag: &'a str,
) -> Div<'a> {
    div()
        .flex_col()
        .w_full()
        .gap(12)
        .child(
            cx,
            div()
                .flex_row()
                .w_full()
                .gap(16)
                .items_center()
                .justify_between()
                .child(
                    cx,
                    div()
                        .flex_col()
                        .flex_grow(1)
                        .gap(4)
                        .child(cx, text(title).size(20).color(theme.foreground))
                        .child(cx, text(subtitle).size(12).color(theme.muted_foreground)),
                )
                .child(
                    cx,
                    div()
                        .px(10)
                        .py(5)
                        .rounded(6)
                        .bg(theme.secondary)
                        .border(1, theme.border)
                        .child(
                            cx,
                            text(api_tag)
                                .size(11)
                                .color(theme.secondary_foreground)
                                .text_center()
                                .nowrap(),
                        ),
                ),
        )
        .child(cx, div().w_full().h(1).bg(theme.border))
}

/// 统一渲染 Story 分组卡片容器（Shadcn 风格圆角卡片，带微点标题装饰与清晰留白）。
pub(crate) fn story_section<'a>(
    cx: &'a FrameScope,
    theme: CoreTheme,
    title: &'a str,
    hint: &'a str,
) -> Div<'a> {
    let title_group = div()
        .flex_row()
        .gap(8)
        .items_center()
        .child(cx, div().w(6).h(6).rounded(3).bg(theme.primary))
        .child(cx, text(title).size(13).color(theme.foreground).nowrap());
    let mut header = div()
        .flex_row()
        .w_full()
        .gap(12)
        .items_center()
        .justify_between()
        .child(cx, title_group);
    if !hint.is_empty() {
        header = header.child(
            cx,
            text(hint)
                .size(11)
                .color(theme.muted_foreground)
                .ellipsis(),
        );
    }
    div()
        .flex_col()
        .w_full()
        .p(18)
        .gap(14)
        .rounded(10)
        .bg(theme.card)
        .border(1, theme.border)
        .child(cx, header)
        .child(cx, div().w_full().h(1).bg(theme.border))
}

/// 统一渲染卡片内部均分子面板（用于多列对比展示，避免右侧大面积留白）。
pub(crate) fn story_subpanel<'a>(
    cx: &'a FrameScope,
    theme: CoreTheme,
    label: &'a str,
) -> Div<'a> {
    let mut box_div = div()
        .flex_col()
        .flex_grow(1)
        .p(14)
        .gap(10)
        .rounded(8)
        .bg(theme.background)
        .border(1, theme.border);
    if !label.is_empty() {
        box_div = box_div.child(cx, text(label).size(11).color(theme.muted_foreground));
    }
    box_div
}

/// 渲染紧凑的状态回显标签（实时展示交互结果）。
pub(crate) fn state_pill<'a>(
    cx: &'a FrameScope,
    theme: CoreTheme,
    label: impl Into<StrRef<'a>>,
) -> Div<'a> {
    div()
        .px(8)
        .py(3)
        .rounded(6)
        .bg(theme.secondary)
        .border(1, theme.border)
        .child(cx, text(label).size(11).color(theme.muted_foreground))
}
