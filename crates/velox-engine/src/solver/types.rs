//! 布局几何原语（`Region`）、交互热区（`HitRegion`、`InteractionState`）与瞬态 `LayoutNode` 定义。

use crate::element::{DivInteractivity, DivNode, Element, ElementNode};
use crate::pod::{ActionScope, CursorShape};
use crate::style::{AlignItems, Color, Edges, FlexDir, Justify, Length};

#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub struct Region {
    pub x: i16,
    pub y: i16,
    pub w: i16,
    pub h: i16,
}

impl Region {
    /// 空矩形常量。
    pub const EMPTY: Self = Self {
        x: 0,
        y: 0,
        w: 0,
        h: 0,
    };

    /// 构造矩形。
    #[inline(always)]
    pub const fn new(x: i16, y: i16, w: i16, h: i16) -> Self {
        Self { x, y, w, h }
    }

    /// 是否为空或无效区域。
    #[inline(always)]
    pub const fn is_empty(self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    /// 右边界坐标（`x + w`）。
    #[inline(always)]
    pub const fn right(self) -> i16 {
        self.x.saturating_add(self.w)
    }

    /// 下边界坐标（`y + h`）。
    #[inline(always)]
    pub const fn bottom(self) -> i16 {
        self.y.saturating_add(self.h)
    }

    /// 计算矩形面积（像素数）。
    #[inline(always)]
    pub const fn area(self) -> i32 {
        if self.w <= 0 || self.h <= 0 {
            0
        } else {
            (self.w as i32) * (self.h as i32)
        }
    }

    /// 判断点 `(px, py)` 是否落在该矩形内。
    #[inline(always)]
    pub const fn contains(self, px: i16, py: i16) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }

    /// 判断两个矩形是否相交或边缘接触。
    #[inline(always)]
    pub const fn overlaps_or_touches(self, other: Self) -> bool {
        if self.is_empty() || other.is_empty() {
            return false;
        }
        self.x <= other.right()
            && self.right() >= other.x
            && self.y <= other.bottom()
            && self.bottom() >= other.y
    }

    /// 求两个矩形的交集（裁剪框计算）。
    #[inline]
    pub fn intersect(self, other: Self) -> Self {
        let x1 = self.x.max(other.x);
        let y1 = self.y.max(other.y);
        let x2 = self.right().min(other.right());
        let y2 = self.bottom().min(other.bottom());
        if x2 <= x1 || y2 <= y1 {
            Self::EMPTY
        } else {
            Self {
                x: x1,
                y: y1,
                w: x2 - x1,
                h: y2 - y1,
            }
        }
    }

    /// 求两个矩形的最小包围并集（Union）。
    #[inline]
    pub fn union(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let x1 = self.x.min(other.x);
        let y1 = self.y.min(other.y);
        let x2 = self.right().max(other.right());
        let y2 = self.bottom().max(other.bottom());
        Self {
            x: x1,
            y: y1,
            w: x2.saturating_sub(x1),
            h: y2.saturating_sub(y1),
        }
    }
}

/// 引擎交互伪类与焦点状态（用于驱动 `hover_bg`、`active_bg` 与 `:focus-visible` 主题融合焦点边框）。
#[derive(Copy, Clone, Debug)]
pub struct InteractionState {
    pub pointer_pos: Option<(i16, i16)>,
    pub is_pressed: bool,
    pub focused_index: Option<u16>,
    /// 是否由键盘导航（`Tab` / `BackTab` / 方向键）激活可见焦点环（模拟标准 `:focus-visible`，鼠标点击普通控件不弹出多余方框）。
    pub focus_visible: bool,
    /// 当前生效主题的默认焦点边框色（由引擎同步自 `theme().ring`，彻底消除硬编码青蓝框）。
    pub focus_ring_color: Color,
}

impl InteractionState {
    /// 编译期默认交互状态常量（支持 `VeloxEngine::new` 的 `#![no_std]` `const fn` 构造）。
    #[inline(always)]
    pub const fn const_default() -> Self {
        Self {
            pointer_pos: None,
            is_pressed: false,
            focused_index: None,
            focus_visible: false,
            focus_ring_color: Color::TRANSPARENT,
        }
    }
}

impl Default for InteractionState {
    #[inline(always)]
    fn default() -> Self {
        Self::const_default()
    }
}

/// 可交互热区条目（在 Pass 4 拍平时同步生成，用于 $O(N)$ 逆序命中测试、光标解析、触摸拖拽与按键焦点导航，体积仅 40B）。
#[derive(Copy, Clone)]
pub struct HitRegion<'a> {
    pub id: Option<u32>,
    pub bounds: Region,
    pub clip: Region,
    pub focus_index: Option<u16>,
    pub owner_pod: u16,
    pub scroll_target: Option<(u32, i16)>,
    pub interact: Option<&'a DivInteractivity<'a>>,
    pub occlude: bool,
    pub auto_repeat: bool,
    pub has_hover_bg: bool,
    pub has_active_bg: bool,
    pub scroll_horizontal: bool,
    pub cursor: Option<CursorShape>,
}

impl<'a> HitRegion<'a> {
    #[inline(always)]
    pub fn on_click(&self) -> Option<&'a dyn Fn(&mut ActionScope)> {
        self.interact.and_then(|i| i.on_click)
    }

    #[inline(always)]
    pub fn on_long_press(&self) -> Option<&'a dyn Fn(&mut ActionScope)> {
        self.interact.and_then(|i| i.rare).and_then(|r| r.on_long_press)
    }

    #[inline(always)]
    pub fn on_drag(&self) -> Option<&'a dyn Fn(&mut ActionScope)> {
        self.interact.and_then(|i| i.rare).and_then(|r| r.on_drag)
    }

    #[inline(always)]
    pub fn on_hover(&self) -> Option<&'a dyn Fn(bool, &mut ActionScope)> {
        self.interact.and_then(|i| i.rare).and_then(|r| r.on_hover)
    }

    #[inline(always)]
    pub fn on_pointer_move(&self) -> Option<&'a dyn Fn(&mut ActionScope)> {
        self.interact
            .and_then(|i| i.rare)
            .and_then(|r| r.on_pointer_move)
    }

    #[inline(always)]
    pub fn on_wheel(&self) -> Option<&'a dyn Fn(crate::pod::WheelEvent, &mut ActionScope)> {
        self.interact.and_then(|i| i.rare).and_then(|r| r.on_wheel)
    }

    #[inline(always)]
    pub fn on_pinch(&self) -> Option<&'a dyn Fn(crate::pod::PinchEvent, &mut ActionScope)> {
        self.interact.and_then(|i| i.rare).and_then(|r| r.on_pinch)
    }

    #[inline(always)]
    pub fn on_swipe(&self) -> Option<&'a dyn Fn(crate::pod::SwipeDir, &mut ActionScope)> {
        self.interact.and_then(|i| i.rare).and_then(|r| r.on_swipe)
    }

    #[inline(always)]
    pub fn on_key_input(&self) -> Option<&'a dyn Fn(crate::pod::KeyCode, &mut ActionScope)> {
        self.interact.and_then(|i| i.rare).and_then(|r| r.on_key_input)
    }

    #[inline(always)]
    pub fn on_key_nav(&self) -> Option<&'a dyn Fn(crate::pod::KeyCode, &mut ActionScope)> {
        self.interact.and_then(|i| i.rare).and_then(|r| r.on_key_nav)
    }

    #[inline(always)]
    pub fn on_navigate_back(&self) -> Option<&'a dyn Fn(&mut ActionScope)> {
        self.interact.and_then(|i| i.rare).and_then(|r| r.on_navigate_back)
    }

    #[inline(always)]
    pub fn on_secondary_click(&self) -> Option<&'a dyn Fn(&mut ActionScope)> {
        self.interact.and_then(|i| i.rare).and_then(|r| r.on_secondary_click)
    }

    #[inline(always)]
    pub fn on_file_hover(&self) -> Option<&'a dyn Fn(crate::pod::FileHoverEvent, &mut ActionScope)> {
        self.interact.and_then(|i| i.rare).and_then(|r| r.on_file_hover)
    }

    #[inline(always)]
    pub fn on_file_drop(&self) -> Option<&'a dyn Fn(crate::pod::FileDropEvent, &mut ActionScope)> {
        self.interact.and_then(|i| i.rare).and_then(|r| r.on_file_drop)
    }
}

pub(super) const SUBVIEW_FLAG_ROOT: u8 = 1 << 0;
pub(super) const SUBVIEW_FLAG_CACHED_PASS1: u8 = 1 << 1;
pub(super) const SUBVIEW_FLAG_SKIP_PASS3: u8 = 1 << 2;
/// 仅用于非 `SubView` 节点（`SUBVIEW_FLAG_ROOT == 0`）：标记纵向滚动容器内的定高定/满宽子行，
/// 跳过全局 Pass 1–3 子树递归与离屏文本测宽，仅在 Pass 4 落入可视区时按需就地物化。
pub(super) const NODE_FLAG_DEFERRED_SUBTREE: u8 = SUBVIEW_FLAG_SKIP_PASS3;
pub(super) const SUBVIEW_FLAG_OWNER: u8 = 1 << 3;
/// 子树包含 `.overlay()` 顶层浮层节点（用于 overlay 第二遍扫描快速剪枝与视口裁剪豁免）。
pub(super) const NODE_FLAG_HAS_OVERLAY: u8 = 1 << 4;
/// 子树包含不可被视口裁剪跳过的特殊 Pass 4 节点（`sticky_top`、`is_ime_caret`、`transition_spec`、
/// 显式 `pos` 定位、负外边距、非平凡变换/滤镜或持续旋转 `SpriteSource::Arc`）。
pub(super) const NODE_FLAG_HAS_SPECIAL_PASS4: u8 = 1 << 5;
/// 子树包含 `focusable()` 节点（存在活动键盘焦点时保留焦点序号一致性）。
pub(super) const NODE_FLAG_HAS_FOCUSABLE: u8 = 1 << 6;
/// 节点本地标记（不向上冒泡）：该 `FlexCol` 容器已完成垂直排布且直接子节点严格单调非重叠排列，
/// 允许 `reflatten_pass4_only` 跳过重复的 O(N) 垂直布局 / `scroll_max` / `z_index` 扫描，并对可见子项执行 O(log N) 二分裁剪。
pub(super) const NODE_FLAG_V_LAYOUT_MONOTONIC: u8 = 1 << 7;
/// 跨 Pass 1~4 与缓存复用必须始终保留并向上冒泡的子树静态特征位掩码。
pub(super) const NODE_FLAG_PROPAGATED_MASK: u8 =
    NODE_FLAG_HAS_OVERLAY | NODE_FLAG_HAS_SPECIAL_PASS4 | NODE_FLAG_HAS_FOCUSABLE;

/// 单个未脏 `SubView` 的 Pass 4 原始 `DrawOp` / `HitRegion` 区间缓存条目（仅 `std` 启用，零 `#![no_std]` 堆开销）。
#[derive(Copy, Clone, Default)]
pub(crate) struct SubViewPass4Entry {
    pub valid: bool,
    pub parent_pod: u16,
    pub op_start: u32,
    pub op_end: u32,
    pub hit_start: u32,
    pub hit_end: u32,
    pub bounds: Region,
    pub parent_clip: Region,
    pub parent_clip_radius: u8,
    pub parent_clip_corners: u8,
    pub opacity: u8,
    pub offset: (i16, i16),
    pub subpx_q4: (i8, i8),
    pub path_hash: u32,
    pub text_size: Option<u8>,
    pub text_color: Option<Color>,
    pub prev_pointer: Option<(i16, i16)>,
    pub prev_pressed: bool,
    pub pointer_inside_prev: bool,
    pub focus_start: u16,
    pub focus_delta: u16,
    pub prev_focused_index: Option<u16>,
    pub prev_focus_visible: bool,
    pub prev_focus_ring_color: Color,
    pub scroll_hash: u64,
}

/// 跨帧 Clean SubView Pass 4 区间复用缓存（双缓冲保存未经前向遮挡裁剪的原始 `DrawOp` 与 `HitRegion`）。
#[derive(Default)]
pub(crate) struct SubViewPass4Cache {
    pub prev_raw_ops: std::vec::Vec<crate::motion::DrawOp<'static>>,
    pub prev_hits: std::vec::Vec<HitRegion<'static>>,
    pub prev_entries: std::vec::Vec<SubViewPass4Entry>,
    pub next_entries: std::vec::Vec<SubViewPass4Entry>,
    /// 持久保留各 `PodId` 的父级 `owner_pod` 拓扑，确保即使外层 SubView 连续多帧整段复用，
    /// 深层嵌套子 SubView 变脏时依然能精确沿祖先链阻断外层复用。
    pub pod_parents: std::vec::Vec<u16>,
    pub blocked_pods: std::vec::Vec<u8>,
    pub reuse_enabled: bool,
    pub scroll_hash: u64,
    pub hit_count: u32,
}

impl SubViewPass4Cache {
    #[inline]
    pub fn clear(&mut self) {
        self.prev_raw_ops.clear();
        self.prev_hits.clear();
        self.prev_entries.clear();
        self.next_entries.clear();
        self.pod_parents.clear();
        self.blocked_pods.clear();
        self.reuse_enabled = false;
    }

    #[inline]
    pub fn shrink_to_fit(&mut self) {
        let op_cap = self.prev_raw_ops.len().saturating_add(64);
        let hit_cap = self.prev_hits.len().saturating_add(32);
        self.prev_raw_ops.shrink_to(op_cap);
        self.prev_hits.shrink_to(hit_cap);
        self.next_entries.shrink_to(self.prev_entries.len().saturating_add(8));
        self.blocked_pods.shrink_to(self.pod_parents.len().saturating_add(8));
    }

    /// 进入 Pass 4 前准备本帧复用状态，并将本帧脏 `SubView` 及其全部祖先标记为不可复用。
    pub fn begin_frame(
        &mut self,
        allow_reuse: bool,
        dirty_pods: &[crate::pod::PodId],
        scroll_hash: u64,
    ) {
        self.scroll_hash = scroll_hash;
        self.next_entries.clear();
        self.blocked_pods.clear();
        self.reuse_enabled = allow_reuse && !self.prev_entries.is_empty();
        if !self.reuse_enabled {
            return;
        }
        if !dirty_pods.is_empty() {
            let cap = self.prev_entries.len().max(self.pod_parents.len());
            self.blocked_pods.resize(cap, 0);
            for &pid in dirty_pods {
                let mut cur = pid.0 as usize;
                let mut hops = 0u32;
                while cur < cap && hops < 64 {
                    if self.blocked_pods[cur] != 0 {
                        break;
                    }
                    self.blocked_pods[cur] = 1;
                    let parent = self.pod_parents.get(cur).copied().unwrap_or(u16::MAX);
                    if parent == u16::MAX {
                        break;
                    }
                    cur = parent as usize;
                    hops += 1;
                }
            }
        }
    }

    #[inline]
    pub fn is_blocked(&self, pod_id: u16) -> bool {
        self.blocked_pods
            .get(pod_id as usize)
            .is_some_and(|&v| v != 0)
    }

    #[inline]
    pub fn record_parent(&mut self, pod_id: u16, parent_pod: u16) {
        let idx = pod_id as usize;
        if idx >= self.pod_parents.len() {
            self.pod_parents.resize(idx + 1, u16::MAX);
        }
        self.pod_parents[idx] = parent_pod;
    }

    #[inline]
    pub fn record_next(&mut self, pod_id: u16, entry: SubViewPass4Entry) {
        self.record_parent(pod_id, entry.parent_pod);
        let idx = pod_id as usize;
        if idx >= self.next_entries.len() {
            self.next_entries.resize(idx + 1, SubViewPass4Entry::default());
        }
        self.next_entries[idx] = entry;
    }

    /// Pass 4 结束后、前向遮挡预计算之前调用：保存纯净原始 `DrawOp` 与 `HitRegion` 切片供下一帧复用。
    pub fn finish_frame<'a>(
        &mut self,
        raw_ops: &[crate::motion::DrawOp<'a>],
        hits: &[HitRegion<'a>],
    ) {
        self.prev_raw_ops.clear();
        // SAFETY: 所有可缓存 SubView 均通过 `arena.save_mark()` 不变校验，确保其 `DrawOp` / `HitRegion`
        // 内部引用 100% 驻留在 `0..tree_cursor_mark`；且任何 `arena.rewind()` / `invalidate_layout_cache()`
        // 前均立即调用 `self.clear()` 释放缓存。
        let static_ops: &[crate::motion::DrawOp<'static>] = unsafe {
            core::slice::from_raw_parts(
                raw_ops.as_ptr() as *const crate::motion::DrawOp<'static>,
                raw_ops.len(),
            )
        };
        self.prev_raw_ops.extend_from_slice(static_ops);

        self.prev_hits.clear();
        let static_hits: &[HitRegion<'static>] = unsafe {
            core::slice::from_raw_parts(
                hits.as_ptr() as *const HitRegion<'static>,
                hits.len(),
            )
        };
        self.prev_hits.extend_from_slice(static_hits);

        core::mem::swap(&mut self.prev_entries, &mut self.next_entries);
        self.next_entries.clear();
    }
}

/// 布局中间节点（分配在布局瞬态池中，利用水平/垂直求解生命周期不相交特性，复用 `min_size` / `pref_size` 字段）。
pub(crate) struct LayoutNode<'a, 'b> {
    pub(super) element: &'a Element<'a>,
    pub(super) min_size: i16,
    pub(super) pref_size: i16,
    pub(super) flex_grow: u8,
    pub(super) subview_flags: u8,
    pub(super) x: i16,
    pub(super) y: i16,
    pub(super) w: i16,
    pub(super) h: i16,
    pub(super) subview_pod: u16,
    pub(super) children: &'b mut [LayoutNode<'a, 'b>],
}

#[derive(Copy, Clone, PartialEq, Eq)]
pub(super) struct OuterBoxSpec {
    pub(super) kind: u8,
    pub(super) width: Length,
    pub(super) height: Length,
    pub(super) min_w: i16,
    pub(super) max_w: i16,
    pub(super) min_h: i16,
    pub(super) max_h: i16,
    pub(super) margin: Edges<i16>,
    pub(super) pos: Option<(i16, i16)>,
    pub(super) flex_grow: u8,
    pub(super) align_self: Option<AlignItems>,
    pub(super) flex_dir: FlexDir,
    pub(super) justify: Justify,
}

#[inline]
pub(super) fn outer_box_spec(elem: &Element<'_>) -> OuterBoxSpec {
    match elem {
        Element::Div(d) => OuterBoxSpec {
            kind: 1,
            width: d.style.width,
            height: d.style.height,
            min_w: d.min_w,
            max_w: d.max_w,
            min_h: d.min_h,
            max_h: d.max_h,
            margin: child_margin(elem),
            pos: d.pos(),
            flex_grow: d.style.flex_grow(),
            align_self: d.align_self(),
            flex_dir: d.style.flex_dir(),
            justify: d.style.justify(),
        },
        Element::Text(_) => OuterBoxSpec {
            kind: 2,
            width: Length::Auto,
            height: Length::Auto,
            min_w: 0,
            max_w: 0,
            min_h: 0,
            max_h: 0,
            margin: Edges::all(0),
            pos: None,
            flex_grow: 0,
            align_self: None,
            flex_dir: FlexDir::Col,
            justify: Justify::Start,
        },
        Element::Img(img) => OuterBoxSpec {
            kind: 3,
            width: Length::Px(img.width),
            height: Length::Px(img.height),
            min_w: img.width,
            max_w: img.width,
            min_h: img.height,
            max_h: img.height,
            margin: Edges::all(0),
            pos: None,
            flex_grow: 0,
            align_self: None,
            flex_dir: FlexDir::Col,
            justify: Justify::Start,
        },
        Element::RichText(_) => OuterBoxSpec {
            kind: 2,
            width: Length::Auto,
            height: Length::Auto,
            min_w: 0,
            max_w: 0,
            min_h: 0,
            max_h: 0,
            margin: Edges::all(0),
            pos: None,
            flex_grow: 0,
            align_self: None,
            flex_dir: FlexDir::Col,
            justify: Justify::Start,
        },
        Element::DecodedImage(img) => OuterBoxSpec {
            kind: 3,
            width: Length::Px(img.width),
            height: Length::Px(img.height),
            min_w: img.width,
            max_w: img.width,
            min_h: img.height,
            max_h: img.height,
            margin: Edges::all(0),
            pos: None,
            flex_grow: 0,
            align_self: None,
            flex_dir: FlexDir::Col,
            justify: Justify::Start,
        },
        Element::Vector(vec_spec) => OuterBoxSpec {
            kind: 3,
            width: Length::Px(vec_spec.width),
            height: Length::Px(vec_spec.height),
            min_w: vec_spec.width,
            max_w: vec_spec.width,
            min_h: vec_spec.height,
            max_h: vec_spec.height,
            margin: Edges::all(0),
            pos: None,
            flex_grow: 0,
            align_self: None,
            flex_dir: FlexDir::Col,
            justify: Justify::Start,
        },
        Element::SceneCanvas(spec) => OuterBoxSpec {
            kind: 3,
            width: Length::Px(spec.width),
            height: Length::Px(spec.height),
            min_w: spec.width,
            max_w: spec.width,
            min_h: spec.height,
            max_h: spec.height,
            margin: Edges::all(0),
            pos: None,
            flex_grow: 0,
            align_self: None,
            flex_dir: FlexDir::Col,
            justify: Justify::Start,
        },
        Element::SubView { .. } => OuterBoxSpec {
            kind: 4,
            width: Length::Auto,
            height: Length::Auto,
            min_w: 0,
            max_w: 0,
            min_h: 0,
            max_h: 0,
            margin: Edges::all(0),
            pos: None,
            flex_grow: 0,
            align_self: None,
            flex_dir: FlexDir::Col,
            justify: Justify::Start,
        },
    }
}


pub(super) fn count_children(mut cur: Option<&ElementNode<'_>>) -> usize {
    let mut n = 0;
    while let Some(node) = cur {
        n += 1;
        cur = node.next_sibling.get();
    }
    n
}

#[inline(always)]
pub(super) fn child_pos(elem: &Element<'_>) -> Option<(i16, i16)> {
    match elem {
        Element::Div(d) => d.pos(),
        _ => None,
    }
}

#[inline(always)]
pub(super) fn child_is_overlay(elem: &Element<'_>) -> bool {
    matches!(elem, Element::Div(d) if d.is_overlay())
}

#[inline(always)]
pub(super) fn div_padding(div: &DivNode<'_>) -> Edges<i16> {
    Edges {
        top: (div.style.padding.top as i16).saturating_add(div.extra_padding.top),
        right: (div.style.padding.right as i16).saturating_add(div.extra_padding.right),
        bottom: (div.style.padding.bottom as i16).saturating_add(div.extra_padding.bottom),
        left: (div.style.padding.left as i16).saturating_add(div.extra_padding.left),
    }
}

#[inline(always)]
pub(super) fn child_margin(elem: &Element<'_>) -> Edges<i16> {
    match elem {
        Element::Div(d) => {
            let base = d.style.margin_px() as i16;
            Edges {
                top: d.margin.top.saturating_add(base),
                right: d.margin.right.saturating_add(base),
                bottom: d.margin.bottom.saturating_add(base),
                left: d.margin.left.saturating_add(base),
            }
        }
        _ => Edges::all(0),
    }
}

#[inline(always)]
pub(super) fn clamp_w(elem: &Element<'_>, w: i16) -> i16 {
    if let Element::Div(d) = elem {
        let mut res = w.max(d.min_w);
        if d.max_w > 0 {
            res = res.min(d.max_w);
        }
        res
    } else {
        w
    }
}

#[inline(always)]
pub(super) fn clamp_h(elem: &Element<'_>, h: i16) -> i16 {
    if let Element::Div(d) = elem {
        let mut res = h.max(d.min_h);
        if d.max_h > 0 {
            res = res.min(d.max_h);
        }
        res
    } else {
        h
    }
}

