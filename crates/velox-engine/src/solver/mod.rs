//! 四步一维解耦静态布局引擎（4-Pass O(N) Layout Solver）与零分配 `DrawOp` 扁平化器。
//!
//! 模块职责划分：
//! - `types`：几何矩形 [`Region`]、交互热区 [`HitRegion`]、[`InteractionState`] 与布局节点 `LayoutNode`；
//! - `layout`：布局树构建与 Pass 1–3 横纵解耦尺寸测量与分配；
//! - `flatten`：Pass 4 纵向坐标落位、滚动裁剪、过渡动画插值与扁平绘制指令输出。

mod flatten;
mod layout;
mod types;

use crate::arena::{ScratchArena, SmallVec};
use crate::element::Element;
use crate::motion::{DrawOp, MotionCache};
use crate::style::Length;

use flatten::{node_baseline_offset, pass4_vertical_assign_and_flatten, Pass4Ctx, Pass4Inherit};
use layout::{
    build_layout_tree, build_layout_tree_with_pool, pass1_horizontal_measure,
    pass1_horizontal_measure_with_pool, pass2_horizontal_assign,
    pass2_horizontal_assign_with_pool, pass3_vertical_measure, pass3_vertical_measure_with_pool,
};
pub use types::{HitRegion, InteractionState, Region};
pub(crate) use types::LayoutNode;
pub(crate) use types::SubViewPass4Cache;
use types::{
    clamp_h, clamp_w, outer_box_spec, NODE_FLAG_PROPAGATED_MASK, SUBVIEW_FLAG_CACHED_PASS1,
    SUBVIEW_FLAG_OWNER, SUBVIEW_FLAG_ROOT,
};

/// 执行完整的四步一维解耦布局求解，并将元素树拍平为 `DrawOp` 列表与 `HitRegion` 列表（返回本帧因容量上限丢弃的绘制指令数）。
pub fn solve_and_flatten<'a, const MAX_OPS: usize, const MAX_HITS: usize>(
    arena: &'a ScratchArena,
    root: &'a Element<'a>,
    viewport: Region,
    motion: &mut MotionCache,
    out_ops: &mut SmallVec<DrawOp<'a>, MAX_OPS>,
    out_hits: &mut SmallVec<HitRegion<'a>, MAX_HITS>,
) -> u32 {
    solve_and_flatten_with_state(
        arena,
        root,
        viewport,
        InteractionState::default(),
        motion,
        out_ops,
        out_hits,
    )
}

/// 携带交互状态（指针坐标、按下态、焦点序号）的四步布局求解与扁平化管线（返回本帧因容量上限丢弃的绘制指令数）。
#[inline(never)]
pub fn solve_and_flatten_with_state<'a, const MAX_OPS: usize, const MAX_HITS: usize>(
    arena: &'a ScratchArena,
    root: &'a Element<'a>,
    viewport: Region,
    interaction: InteractionState,
    motion: &mut MotionCache,
    out_ops: &mut SmallVec<DrawOp<'a>, MAX_OPS>,
    out_hits: &mut SmallVec<HitRegion<'a>, MAX_HITS>,
) -> u32 {
    let mut root_node = build_layout_tree(arena, root);

    // Pass 1：水平约束汇总（自底向上）
    pass1_horizontal_measure(&mut root_node);

    // Pass 2：水平宽度切分（自顶向下）
    root_node.x = viewport.x;
    root_node.w = match root {
        Element::Div(d) => match d.style.width {
            Length::Px(px) => clamp_w(root, px),
            Length::Pct(pct) => clamp_w(root, ((viewport.w as i32 * pct as i32) / 100) as i16),
            Length::Full | Length::Auto => clamp_w(root, viewport.w),
        },
        _ => viewport.w,
    };
    pass2_horizontal_assign(&mut root_node);

    // Pass 3：文本折行与垂直约束汇总（自底向上）
    pass3_vertical_measure(&mut root_node);

    // Pass 4：垂直高度切分与指令拍平（自顶向下）
    reflatten_pass4_only(
        arena,
        &mut root_node,
        viewport,
        interaction,
        motion,
        out_ops,
        out_hits,
        None,
    )
}

/// 执行 Pass 1~4 并将已求解完 Pass 1~3 的根 `LayoutNode` 保留在 `ScratchArena` 顶端临时区中，供后续帧直接运行 [`reflatten_pass4_only`]。
#[allow(dead_code)]
pub(crate) fn solve_and_flatten_retained<'a, const MAX_OPS: usize, const MAX_HITS: usize>(
    arena: &'a ScratchArena,
    root: &'a Element<'a>,
    viewport: Region,
    interaction: InteractionState,
    motion: &mut MotionCache,
    out_ops: &mut SmallVec<DrawOp<'a>, MAX_OPS>,
    out_hits: &mut SmallVec<HitRegion<'a>, MAX_HITS>,
) -> (*mut LayoutNode<'static, 'static>, u32) {
    solve_and_flatten_retained_with_pool(
        arena,
        root,
        None,
        viewport,
        interaction,
        motion,
        out_ops,
        out_hits,
        None,
    )
}

/// 携带 `PodPool` 子视图布局隔离边界缓存的 Pass 1~4 求解器：
/// 对未脏且外部分配宽度未变的 `SubView` 直接复用其 `LayoutNode` 子树与 Pass 1~3 测量结果。
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn solve_and_flatten_retained_with_pool<
    'a,
    const MAX_OPS: usize,
    const MAX_HITS: usize,
>(
    arena: &'a ScratchArena,
    root: &'a Element<'a>,
    pool: Option<&crate::pod::PodPool>,
    viewport: Region,
    interaction: InteractionState,
    motion: &mut MotionCache,
    out_ops: &mut SmallVec<DrawOp<'a>, MAX_OPS>,
    out_hits: &mut SmallVec<HitRegion<'a>, MAX_HITS>,
    subview_cache: Option<&mut SubViewPass4Cache>,
) -> (*mut LayoutNode<'static, 'static>, u32) {
    if let Some(p) = pool {
        p.begin_layout_pass();
    }
    let root_node = arena.alloc_layout(build_layout_tree_with_pool(
        arena, root, pool, true, true, false,
    ));

    // Pass 1：水平约束汇总（自底向上，未脏 SubView 直接复用 pass1 缓存）
    pass1_horizontal_measure_with_pool(root_node, pool);

    // Pass 2：水平宽度切分（自顶向下，宽度未变的未脏 SubView 跳过子树 Pass 2）
    root_node.x = viewport.x;
    root_node.w = match root {
        Element::Div(d) => match d.style.width {
            Length::Px(px) => clamp_w(root, px),
            Length::Pct(pct) => clamp_w(root, ((viewport.w as i32 * pct as i32) / 100) as i16),
            Length::Full | Length::Auto => clamp_w(root, viewport.w),
        },
        _ => viewport.w,
    };
    pass2_horizontal_assign_with_pool(root_node, pool);

    // Pass 3：文本折行与垂直约束汇总（自底向上，宽度未变的未脏 SubView 跳过子树 Pass 3）
    pass3_vertical_measure_with_pool(root_node, pool, true);

    let dropped_ops = reflatten_pass4_only(
        arena,
        root_node,
        viewport,
        interaction,
        motion,
        out_ops,
        out_hits,
        subview_cache,
    );
    let raw_ptr = root_node as *mut LayoutNode<'a, '_> as *mut LayoutNode<'static, 'static>;
    (raw_ptr, dropped_ops)
}

/// 尝试在保留的 `LayoutNode` 树上仅对脏 `SubView` 执行 $O(\text{dirty\_pod})$ 原地局部重排（Relayout Boundary）：
///
/// 若所有脏 `SubView` 的外部盒模型规格不变，且其水平/垂直测量满足布局隔离边界条件（不改变父容器及兄弟节点的尺寸分配），
/// 则直接原地替换脏 `SubView` 的 `LayoutNode` 子树并跳过全局 `build_layout_tree` 与全局 Pass 1~3。
pub(crate) fn try_relayout_dirty_subviews_in_place<'a>(
    arena: &'a ScratchArena,
    pool: &crate::pod::PodPool,
    dirty_ids: &[crate::pod::PodId],
) -> bool {
    if dirty_ids.is_empty() || dirty_ids.len() > 8 {
        return false;
    }

    struct PendingCommit<'a, 'b> {
        id: crate::pod::PodId,
        target_ptr: *mut LayoutNode<'a, 'b>,
        new_node: LayoutNode<'a, 'b>,
        min_w: i16,
        pref_w: i16,
        x: i16,
        w: i16,
        min_h: i16,
        pref_h: i16,
    }

    let saved_mark = arena.save_mark();
    let saved_temp = arena.save_temp_mark();
    let mut commits: SmallVec<PendingCommit<'a, 'a>, 8> = SmallVec::new();

    for &dirty_id in dirty_ids {
        let Some(target_raw_ptr) = pool.can_relayout_subview_in_place(dirty_id, arena) else {
            unsafe {
                arena.rollback_speculative_marks(saved_mark, saved_temp);
            }
            return false;
        };
        let target_ptr = target_raw_ptr as *mut LayoutNode<'a, 'a>;
        let old_node = unsafe { &*target_ptr };
        let Some(new_elem_static) = pool.get_subview_cached_element(dirty_id, arena) else {
            unsafe {
                arena.rollback_speculative_marks(saved_mark, saved_temp);
            }
            return false;
        };
        let new_elem: &'a Element<'a> =
            unsafe { &*(new_elem_static as *const Element<'static> as *const Element<'a>) };
        if matches!(new_elem, Element::SubView { .. }) {
            unsafe {
                arena.rollback_speculative_marks(saved_mark, saved_temp);
            }
            return false;
        }

        let spec = outer_box_spec(new_elem);
        if spec != outer_box_spec(old_node.element) {
            unsafe {
                arena.rollback_speculative_marks(saved_mark, saved_temp);
            }
            return false;
        }

        let (old_min_w, old_pref_w) = pool.get_subview_pass1(dirty_id);
        let (old_x, old_w) = pool.get_subview_solved_xw(dirty_id);
        let (old_min_h, old_pref_h) = pool.get_subview_pass3(dirty_id);
        let old_y = old_node.y;
        let old_h = old_node.h;

        if old_x != old_node.x
            || old_w != old_node.w
            || old_min_h != old_node.min_size
            || old_pref_h != old_node.pref_size
        {
            unsafe {
                arena.rollback_speculative_marks(saved_mark, saved_temp);
            }
            return false;
        }

        let parent_non_auto_w = pool.subview_parent_non_auto_w(dirty_id);
        let parent_non_auto_h = pool.subview_parent_non_auto_h(dirty_id);
        let parent_in_v_scroll = pool.subview_in_v_scroll(dirty_id);
        let child_non_auto_w = match new_elem {
            Element::Div(d) => {
                let scroll_horizontal = d.style.flex_dir() == crate::style::FlexDir::Row
                    && d.grid_cols() == 0
                    && !d.style.flex_wrap();
                parent_non_auto_w
                    && !matches!(d.style.width, Length::Auto)
                    && !(d.scrollable_max().is_some() && scroll_horizontal)
                    && !d.style.flex_wrap()
            }
            _ => false,
        };
        let child_non_auto_h = match new_elem {
            Element::Div(d) => {
                let scroll_horizontal = d.style.flex_dir() == crate::style::FlexDir::Row
                    && d.grid_cols() == 0
                    && !d.style.flex_wrap();
                parent_non_auto_h
                    && !matches!(d.style.height, Length::Auto)
                    && !(d.scrollable_max() == Some(i16::MAX) && !scroll_horizontal)
                    && d.grid_cols() == 0
                    && !d.style.flex_wrap()
                    && !d.items_baseline()
            }
            _ => false,
        };

        let mut new_node = build_layout_tree_with_pool(
            arena,
            new_elem,
            Some(pool),
            child_non_auto_w,
            child_non_auto_h,
            parent_in_v_scroll,
        );
        let new_prop = new_node.subview_flags & NODE_FLAG_PROPAGATED_MASK;
        let old_prop = old_node.subview_flags & NODE_FLAG_PROPAGATED_MASK;
        if (new_prop & !old_prop) != 0 {
            // 新子树新增了此前未向上冒泡的 overlay / special / focusable 特征，回退全局重排以确保祖先剪枝位图一致。
            unsafe {
                arena.rollback_speculative_marks(saved_mark, saved_temp);
            }
            return false;
        }
        new_node.subview_flags = new_prop | SUBVIEW_FLAG_ROOT | SUBVIEW_FLAG_OWNER;
        new_node.subview_pod = dirty_id.0;

        pass1_horizontal_measure_with_pool(&mut new_node, Some(pool));
        let new_min_w = new_node.min_size;
        let new_pref_w = new_node.pref_size;

        let horiz_isolated = (new_min_w == old_min_w && new_pref_w == old_pref_w)
            || (parent_non_auto_w
                && matches!(spec.width, Length::Px(px) if old_w == clamp_w(new_elem, px))
                && new_pref_w == old_pref_w
                && new_min_w <= old_w)
            || (parent_non_auto_w
                && matches!(spec.width, Length::Full)
                && old_w > spec.min_w
                && new_min_w <= old_w);

        if !horiz_isolated {
            unsafe {
                arena.rollback_speculative_marks(saved_mark, saved_temp);
            }
            return false;
        }

        new_node.x = old_x;
        new_node.w = old_w;
        pass2_horizontal_assign_with_pool(&mut new_node, Some(pool));
        pass3_vertical_measure_with_pool(&mut new_node, Some(pool), false);

        let new_min_h = new_node.min_size;
        let new_pref_h = new_node.pref_size;

        let vert_isolated = (new_min_h == old_min_h && new_pref_h == old_pref_h)
            || (parent_non_auto_h
                && matches!(spec.height, Length::Px(px) if old_h == clamp_h(new_elem, px))
                && new_pref_h == old_pref_h
                && new_min_h <= old_h)
            || (parent_non_auto_h
                && matches!(spec.height, Length::Full)
                && old_h > spec.min_h
                && new_min_h <= old_h);

        if !vert_isolated {
            unsafe {
                arena.rollback_speculative_marks(saved_mark, saved_temp);
            }
            return false;
        }

        new_node.y = old_y;
        new_node.h = old_h;
        if !parent_non_auto_h
            && !parent_in_v_scroll
            && node_baseline_offset(&new_node) != node_baseline_offset(old_node)
        {
            unsafe {
                arena.rollback_speculative_marks(saved_mark, saved_temp);
            }
            return false;
        }

        new_node.subview_flags = (new_node.subview_flags & NODE_FLAG_PROPAGATED_MASK)
            | SUBVIEW_FLAG_ROOT
            | SUBVIEW_FLAG_CACHED_PASS1
            | SUBVIEW_FLAG_OWNER;
        let _ = commits.push(PendingCommit {
            id: dirty_id,
            target_ptr,
            new_node,
            min_w: new_min_w,
            pref_w: new_pref_w,
            x: old_x,
            w: old_w,
            min_h: new_min_h,
            pref_h: new_pref_h,
        });
    }

    for commit in commits.as_mut_slice() {
        commit_subtree_cache_ptrs(&mut commit.new_node, pool);
        unsafe {
            *commit.target_ptr = core::ptr::read(&commit.new_node);
        }
        pool.save_subview_pass1(commit.id, commit.min_w, commit.pref_w);
        pool.save_subview_solved_xw(commit.id, commit.x, commit.w);
        pool.save_subview_pass3_and_node(
            commit.id,
            commit.min_h,
            commit.pref_h,
            commit.target_ptr as *mut u8,
        );
        pool.mark_subview_subtree_clean(commit.id);
        pool.record_relayout_boundary_hit();
    }

    true
}

fn commit_subtree_cache_ptrs(node: &mut LayoutNode<'_, '_>, pool: &crate::pod::PodPool) {
    for child in node.children.iter_mut() {
        if (child.subview_flags & SUBVIEW_FLAG_ROOT) != 0 {
            let id = crate::pod::PodId(child.subview_pod);
            pool.save_subview_pass3_and_node(
                id,
                child.min_size,
                child.pref_size,
                child as *mut LayoutNode<'_, '_> as *mut u8,
            );
            pool.mark_subview_subtree_clean(id);
        }
        if !child.children.is_empty() {
            commit_subtree_cache_ptrs(child, pool);
        }
    }
}

/// Pass-4-Only 极速重拍平路径：当本帧无任何 `Pod` 状态变更（仅发生指针悬停/按下、焦点切换、滚动偏移或过渡动画插值）时，
/// 直接跳过 `View::render()` 与 Pass 1~3 水平/折行求解，仅在保留的 `LayoutNode` 树上执行 Pass 4 生成最新 `DrawOp` 与 `HitRegion`。
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn reflatten_pass4_only<'a, const MAX_OPS: usize, const MAX_HITS: usize>(
    arena: &'a ScratchArena,
    root_node: &mut LayoutNode<'a, 'a>,
    viewport: Region,
    interaction: InteractionState,
    motion: &mut MotionCache,
    out_ops: &mut SmallVec<DrawOp<'a>, MAX_OPS>,
    out_hits: &mut SmallVec<HitRegion<'a>, MAX_HITS>,
    subview_cache: Option<&mut SubViewPass4Cache>,
) -> u32 {
    let root = root_node.element;
    root_node.y = viewport.y;
    root_node.h = match root {
        Element::Div(d) => match d.style.height {
            Length::Px(px) => clamp_h(root, px),
            Length::Pct(pct) => clamp_h(root, ((viewport.h as i32 * pct as i32) / 100) as i16),
            Length::Full | Length::Auto => clamp_h(root, viewport.h),
        },
        _ => viewport.h,
    };
    let root_owner = if (root_node.subview_flags & (SUBVIEW_FLAG_ROOT | SUBVIEW_FLAG_OWNER)) != 0 {
        root_node.subview_pod
    } else {
        u16::MAX
    };
    motion.begin_frame();
    let mut ctx = Pass4Ctx {
        arena,
        viewport,
        interaction,
        overlay_pass: false,
        has_overlays: false,
        focus_counter: 0,
        dropped_ops: 0,
        motion,
        out_ops,
        out_hits,
        subview_cache,
    };
    let root_inherit = Pass4Inherit {
        owner_pod: root_owner,
        path_hash: 0x811c_9dc5,
        parent_origin: (0, 0),
        parent_clip: viewport,
        parent_clip_radius: 0,
        parent_clip_corners: 0,
        opacity: 255,
        offset: (0, 0),
        subpx_q4: (0, 0),
        text_size: None,
        text_color: None,
        in_overlay: false,
    };
    pass4_vertical_assign_and_flatten(&mut ctx, root_node, root_inherit, None);
    // 若树中存在标记了 `.overlay()` 的顶层浮层/弹窗节点，在第二遍扫描中将其统一拍平至 Z-Order 最顶层
    if ctx.has_overlays {
        ctx.overlay_pass = true;
        pass4_vertical_assign_and_flatten(&mut ctx, root_node, root_inherit, None);
    }
    let mut dropped_ops = ctx.dropped_ops;
    // 回收本帧已从元素树中消失的过渡动画槽位，并发射正在执行零配置退场动画的幽灵 DrawOp 快照
    motion.end_frame_with_ghosts(arena, out_ops, &mut dropped_ops);
    dropped_ops
}

#[cfg(all(test, feature = "std"))]
mod perf_opt_tests {
    use super::types::NODE_FLAG_DEFERRED_SUBTREE;
    use super::*;
    use crate::element::{div, text, Element, IntoElement, View};
    use crate::motion::DrawPayload;
    use crate::pod::{FrameScope, Handle, PodPool, Scope};
    use crate::style::{Color, Styled};
    use std::vec::Vec;

    fn alloc_fmt<'a>(cx: &'a FrameScope, s: &str) -> &'a str {
        let buf = cx.arena().alloc_bytes(s.len());
        buf.copy_from_slice(s.as_bytes());
        unsafe { core::str::from_utf8_unchecked(buf) }
    }

    struct DeferredListSubView {
        count: usize,
        reversed: bool,
    }

    impl View for DeferredListSubView {
        fn render<'a>(&mut self, cx: &'a mut Scope<Self>) -> Element<'a> {
            let mut list = div().w_full().flex_col();
            for i in 0..self.count {
                let row_idx = if self.reversed {
                    self.count - 1 - i
                } else {
                    i
                };
                let label = alloc_fmt(cx, &std::format!("Row #{row_idx}"));
                let row = div()
                    .id(10_000 + row_idx as u32)
                    .w_full()
                    .h(40)
                    .flex_col()
                    .bg(Color::rgb(240, 240, 240))
                    .hover_bg(Color::rgb(210, 220, 255))
                    .child(
                        cx,
                        div()
                            .w_full()
                            .h(39)
                            .flex_row()
                            .items_center()
                            .px(12)
                            .child(cx, text(label).size(14).color(Color::rgb(20, 20, 20)).nowrap()),
                    )
                    .child(cx, div().w_full().h(1).bg(Color::rgb(220, 220, 220)));
                list = list.child(cx, row);
            }
            // 模拟 `card().w_full().child(cx, list)`（默认 FlexDir::Row 单子包装容器）
            div()
                .w_full()
                .bg(Color::rgb(255, 255, 255))
                .child(cx, list)
                .into_element(cx)
        }
    }

    struct DeferredRootView {
        list: Handle<DeferredListSubView>,
    }

    impl View for DeferredRootView {
        fn render<'a>(&mut self, cx: &'a mut Scope<Self>) -> Element<'a> {
            div()
                .size_full()
                .flex_col()
                .child(
                    cx,
                    div()
                        .id(9001)
                        .flex_1()
                        .w_full()
                        .overflow_y_scroll()
                        .child(cx, div().w_full().flex_col().child(cx, self.list)),
                )
                .into_element(cx)
        }
    }

    fn count_deferred_rows(node: &LayoutNode<'_, '_>) -> usize {
        let mut n = usize::from(
            (node.subview_flags & (SUBVIEW_FLAG_ROOT | NODE_FLAG_DEFERRED_SUBTREE))
                == NODE_FLAG_DEFERRED_SUBTREE,
        );
        for c in node.children.iter() {
            n += count_deferred_rows(c);
        }
        n
    }

    fn count_deferred_rows_with_zero_children(node: &LayoutNode<'_, '_>) -> usize {
        let mut n = usize::from(
            (node.subview_flags & (SUBVIEW_FLAG_ROOT | NODE_FLAG_DEFERRED_SUBTREE))
                == NODE_FLAG_DEFERRED_SUBTREE
                && node.children.is_empty(),
        );
        for c in node.children.iter() {
            n += count_deferred_rows_with_zero_children(c);
        }
        n
    }

    #[test]
    fn test_deferred_scroll_rows_materialize_and_l2_relayout() {
        let mut pool = PodPool::new();
        let list_h = pool.insert(DeferredListSubView {
            count: 120,
            reversed: false,
        });
        let root_h = pool.insert(DeferredRootView { list: list_h });

        let mut frame = FrameScope::new();
        let mut motion = MotionCache::new();
        let mut cache = SubViewPass4Cache::default();
        let viewport = Region::new(0, 0, 640, 240);

        let retained_ptr = {
            let (root_elem, arena) = pool.render_pod_in_arena(root_h.id, &mut frame).unwrap();
            let mut ops: SmallVec<DrawOp<'_>, 512> = SmallVec::new();
            let mut hits: SmallVec<HitRegion<'_>, 256> = SmallVec::new();
            cache.begin_frame(false, &[], 0);
            let (retained_ptr, dropped) = solve_and_flatten_retained_with_pool(
                arena,
                root_elem,
                Some(&pool),
                viewport,
                InteractionState::default(),
                &mut motion,
                &mut ops,
                &mut hits,
                Some(&mut cache),
            );
            cache.finish_frame(ops.as_slice(), hits.as_slice());
            assert_eq!(dropped, 0);

            // 视口仅高 240px（约 6 行可见），120 行中绝大多数离屏行必须保持延迟状态且零子 LayoutNode 分配
            let root_node = unsafe { &mut *(retained_ptr as *mut LayoutNode<'_, '_>) };
            let deferred_after_f1 = count_deferred_rows(root_node);
            let zero_child_deferred = count_deferred_rows_with_zero_children(root_node);
            assert!(
                deferred_after_f1 >= 105,
                "expected >=105 deferred rows after frame 1, got {deferred_after_f1}"
            );
            assert_eq!(
                zero_child_deferred, deferred_after_f1,
                "every deferred row must allocate 0 child LayoutNodes prior to Pass 4 materialization"
            );
            assert!(ops.as_slice().iter().any(|op| matches!(
                op.payload,
                DrawPayload::TextRun { text, .. } if text.as_str() == "Row #0"
            )));
            assert!(!ops.as_slice().iter().any(|op| matches!(
                op.payload,
                DrawPayload::TextRun { text, .. } if text.as_str() == "Row #60"
            )));

            // 向下滚动 2400px（落入 Row #60..#66），验证目标行就地物化并输出精确文本与坐标
            motion.set_scroll_offset(9001, 2400);
            ops.clear();
            hits.clear();
            cache.begin_frame(true, &[], 1);
            let dropped2 = reflatten_pass4_only(
                arena,
                root_node,
                viewport,
                InteractionState::default(),
                &mut motion,
                &mut ops,
                &mut hits,
                Some(&mut cache),
            );
            cache.finish_frame(ops.as_slice(), hits.as_slice());
            assert_eq!(dropped2, 0);

            let row60_text = ops.as_slice().iter().find(|op| {
                matches!(
                    op.payload,
                    DrawPayload::TextRun { text, .. } if text.as_str() == "Row #60"
                )
            });
            let row60_text = row60_text.expect("Row #60 must materialize when scrolled into view");
            assert!(
                row60_text.bounds.w > 0 && row60_text.bounds.h > 0,
                "materialized Row #60 text must have valid bounds: {:?}",
                row60_text.bounds
            );
            let deferred_after_scroll = count_deferred_rows(root_node);
            assert!(
                deferred_after_scroll < deferred_after_f1 && deferred_after_scroll >= 95,
                "expected newly visible rows materialized while others stay deferred: before={deferred_after_f1}, after={deferred_after_scroll}"
            );
            retained_ptr
        };

        // 仅修改 ListSubView 状态（模拟 click-sort 的 L2 就地重排），验证 in_v_scroll 标志延续且离屏行仍延迟
        pool.clear_dirty();
        let _ = pool.update(list_h, |v| v.reversed = true);
        let dirty_ids = [list_h.id];
        let (_root_elem2, arena2) = pool.render_pod_in_arena(root_h.id, &mut frame).unwrap();
        let l2_ok = try_relayout_dirty_subviews_in_place(arena2, &pool, &dirty_ids);
        assert!(l2_ok, "L2 in-place relayout must succeed on fixed-count sort");

        let root_node2 = unsafe { &mut *(retained_ptr as *mut LayoutNode<'_, '_>) };
        let deferred_after_l2_before_p4 = count_deferred_rows(root_node2);
        assert_eq!(
            deferred_after_l2_before_p4, 120,
            "all 120 rows must be deferred after L2 relayout before Pass 4"
        );

        let mut ops2: SmallVec<DrawOp<'_>, 512> = SmallVec::new();
        let mut hits2: SmallVec<HitRegion<'_>, 256> = SmallVec::new();
        cache.begin_frame(true, &dirty_ids, 1);
        let _ = reflatten_pass4_only(
            arena2,
            root_node2,
            viewport,
            InteractionState::default(),
            &mut motion,
            &mut ops2,
            &mut hits2,
            Some(&mut cache),
        );
        cache.finish_frame(ops2.as_slice(), hits2.as_slice());
        // 滚动位置仍在 2400px（第 60 行），反转后应显示 Row #59（119 - 60）
        assert!(ops2.as_slice().iter().any(|op| matches!(
            op.payload,
            DrawPayload::TextRun { text, .. } if text.as_str() == "Row #59"
        )));
        let deferred_after_l2_p4 = count_deferred_rows(root_node2);
        assert!(
            deferred_after_l2_p4 >= 105,
            "off-screen rows must remain deferred after L2 Pass 4, got {deferred_after_l2_p4}"
        );
    }

    struct HoverCardSubView;

    impl View for HoverCardSubView {
        fn render<'a>(&mut self, cx: &'a mut Scope<Self>) -> Element<'a> {
            div()
                .w(400)
                .h(120)
                .flex_row()
                .p(20)
                .bg(Color::rgb(245, 245, 245))
                .child(
                    cx,
                    div()
                        .id(77)
                        .w(100)
                        .h(30)
                        .bg(Color::rgb(20, 80, 200))
                        .hover_bg(Color::rgb(220, 40, 40)),
                )
                .into_element(cx)
        }
    }

    struct HoverRootView {
        card: Handle<HoverCardSubView>,
    }

    impl View for HoverRootView {
        fn render<'a>(&mut self, cx: &'a mut Scope<Self>) -> Element<'a> {
            div()
                .size_full()
                .flex_col()
                .child(cx, self.card)
                .into_element(cx)
        }
    }

    #[test]
    fn test_subview_pass4_cache_preserves_pointer_without_hover_flip() {
        let mut pool = PodPool::new();
        let card_h = pool.insert(HoverCardSubView);
        let root_h = pool.insert(HoverRootView { card: card_h });

        let mut frame = FrameScope::new();
        let mut motion = MotionCache::new();
        let mut cache = SubViewPass4Cache::default();
        let viewport = Region::new(0, 0, 500, 200);

        let (root_elem, arena) = pool.render_pod_in_arena(root_h.id, &mut frame).unwrap();
        let mut ops: SmallVec<DrawOp<'_>, 64> = SmallVec::new();
        let mut hits: SmallVec<HitRegion<'_>, 32> = SmallVec::new();

        // Frame 1: 指针在 SubView 外部，建立初始缓存
        cache.begin_frame(false, &[], 0);
        let (retained_ptr, _) = solve_and_flatten_retained_with_pool(
            arena,
            root_elem,
            Some(&pool),
            viewport,
            InteractionState::default(),
            &mut motion,
            &mut ops,
            &mut hits,
            Some(&mut cache),
        );
        cache.finish_frame(ops.as_slice(), hits.as_slice());
        let root_node = unsafe { &mut *(retained_ptr as *mut LayoutNode<'_, '_>) };

        let find_btn_bg = |ops: &[DrawOp<'_>]| -> Color {
            ops.iter()
                .find_map(|op| match (op.id, op.payload) {
                    (Some(77), DrawPayload::Quad { bg, .. }) => Some(bg),
                    _ => None,
                })
                .expect("button id=77 quad must exist")
        };
        assert_eq!(find_btn_bg(ops.as_slice()), Color::rgb(20, 80, 200));

        // Frame 2 & 3: 指针在 SubView 内空白区域移动（未触发任何 hover/active 翻转）→ 必须命中缓存
        for pos in [(220, 35), (260, 40)] {
            ops.clear();
            hits.clear();
            let before_hits = cache.hit_count;
            cache.begin_frame(true, &[], 0);
            let _ = reflatten_pass4_only(
                arena,
                root_node,
                viewport,
                InteractionState {
                    pointer_pos: Some(pos),
                    ..InteractionState::default()
                },
                &mut motion,
                &mut ops,
                &mut hits,
                Some(&mut cache),
            );
            cache.finish_frame(ops.as_slice(), hits.as_slice());
            assert_eq!(
                cache.hit_count,
                before_hits + 1,
                "SubViewPass4Cache must hit when pointer moves inside blank area {pos:?}"
            );
            assert_eq!(find_btn_bg(ops.as_slice()), Color::rgb(20, 80, 200));
        }

        // Frame 4: 指针进入按钮 (50, 35) → hover 状态翻转，缓存必须失效并立即切换悬停红
        ops.clear();
        hits.clear();
        let before_enter = cache.hit_count;
        cache.begin_frame(true, &[], 0);
        let _ = reflatten_pass4_only(
            arena,
            root_node,
            viewport,
            InteractionState {
                pointer_pos: Some((50, 35)),
                ..InteractionState::default()
            },
            &mut motion,
            &mut ops,
            &mut hits,
            Some(&mut cache),
        );
        cache.finish_frame(ops.as_slice(), hits.as_slice());
        assert_eq!(cache.hit_count, before_enter);
        assert_eq!(find_btn_bg(ops.as_slice()), Color::rgb(220, 40, 40));

        // Frame 5: 指针在同一按钮内微移 (80, 38) → hover 状态未翻转，缓存再次命中且保持悬停红
        ops.clear();
        hits.clear();
        let before_inside = cache.hit_count;
        cache.begin_frame(true, &[], 0);
        let _ = reflatten_pass4_only(
            arena,
            root_node,
            viewport,
            InteractionState {
                pointer_pos: Some((80, 38)),
                ..InteractionState::default()
            },
            &mut motion,
            &mut ops,
            &mut hits,
            Some(&mut cache),
        );
        cache.finish_frame(ops.as_slice(), hits.as_slice());
        assert_eq!(cache.hit_count, before_inside + 1);
        assert_eq!(find_btn_bg(ops.as_slice()), Color::rgb(220, 40, 40));

        // Frame 6: 指针离开按钮回到空白区 (220, 35) → hover 状态翻转，缓存失效并恢复默认蓝
        ops.clear();
        hits.clear();
        let before_leave = cache.hit_count;
        cache.begin_frame(true, &[], 0);
        let _ = reflatten_pass4_only(
            arena,
            root_node,
            viewport,
            InteractionState {
                pointer_pos: Some((220, 35)),
                ..InteractionState::default()
            },
            &mut motion,
            &mut ops,
            &mut hits,
            Some(&mut cache),
        );
        cache.finish_frame(ops.as_slice(), hits.as_slice());
        assert_eq!(cache.hit_count, before_leave);
        assert_eq!(find_btn_bg(ops.as_slice()), Color::rgb(20, 80, 200));
    }

    #[test]
    fn test_text_metric_cache_deterministic_and_high_capacity() {
        let mut expected = Vec::with_capacity(600);
        for i in 0..600 {
            let s = std::format!("ORD-{i:04} Customer Name #{i}");
            let m = crate::display::measure_text_px(&s, 14);
            assert!(m.0 > 0 && m.1 > 0);
            expected.push((s, m));
        }
        // 再次查询 600 条不同文本（远超旧 256 槽上限），应全部精确一致
        for (s, exp) in &expected {
            assert_eq!(crate::display::measure_text_px(s, 14), *exp);
        }
        // 不同首尾字符的等长短串不得互相污染
        let a = crate::display::measure_text_px("iiii", 14);
        let b = crate::display::measure_text_px("WWWW", 14);
        assert_ne!(a, b);
        assert_eq!(crate::display::measure_text_px("iiii", 14), a);
        assert_eq!(crate::display::measure_text_px("WWWW", 14), b);
    }

    #[test]
    fn test_simd_pixel_span_matches_scalar_bit_exact() {
        use crate::display::{PixelFormat, Rgba8888, Xrgb8888};

        let len = 37; // 覆盖 AVX2 8px 主循环 + 非对齐尾部
        let fg = Color::rgba(59, 130, 246, 173);
        let mut mask = Vec::with_capacity(len);
        for i in 0..len {
            mask.push(if i % 7 == 0 {
                0
            } else {
                ((i * 29 + 13) & 0xFF) as u8
            });
        }

        // 1. Rgba8888 solid span & alpha mask span
        let mut rgba_simd: Vec<Rgba8888> = (0..len)
            .map(|i| {
                Rgba8888::from_color(Color::rgba(
                    (i * 11) as u8,
                    (255 - i * 5) as u8,
                    (i * 7 + 40) as u8,
                    220,
                ))
            })
            .collect();
        let mut rgba_scalar = rgba_simd.clone();
        Rgba8888::blend_solid_span(&mut rgba_simd, fg, 197);
        for px in &mut rgba_scalar {
            *px = px.blend(fg, 197);
        }
        assert_eq!(
            rgba_simd, rgba_scalar,
            "Rgba8888 solid span must match scalar bit-for-bit"
        );

        Rgba8888::blend_alpha_mask_span(&mut rgba_simd, &mask, fg);
        for i in 0..len {
            if mask[i] > 0 {
                rgba_scalar[i] = rgba_scalar[i].blend(fg, mask[i]);
            }
        }
        assert_eq!(
            rgba_simd, rgba_scalar,
            "Rgba8888 mask span must match scalar bit-for-bit"
        );

        // 2. Xrgb8888 solid span & alpha mask span
        let mut xrgb_simd: Vec<Xrgb8888> = (0..len)
            .map(|i| {
                Xrgb8888::from_color(Color::rgb(
                    (i * 13) as u8,
                    (200 - i * 3) as u8,
                    (i * 9 + 20) as u8,
                ))
            })
            .collect();
        let mut xrgb_scalar = xrgb_simd.clone();
        Xrgb8888::blend_solid_span(&mut xrgb_simd, fg, 197);
        for px in &mut xrgb_scalar {
            *px = px.blend(fg, 197);
        }
        assert_eq!(
            xrgb_simd, xrgb_scalar,
            "Xrgb8888 solid span must match scalar bit-for-bit"
        );

        Xrgb8888::blend_alpha_mask_span(&mut xrgb_simd, &mask, fg);
        for i in 0..len {
            if mask[i] > 0 {
                xrgb_scalar[i] = xrgb_scalar[i].blend(fg, mask[i]);
            }
        }
        assert_eq!(
            xrgb_simd, xrgb_scalar,
            "Xrgb8888 mask span must match scalar bit-for-bit"
        );
    }

    #[test]
    fn test_software_scroll_blit_bit_exact_with_hover_and_scroll() {
        use crate::display::{PixelFormat, Rgba8888};
        use crate::engine::VeloxEngine;
        use crate::pod::InputEvent;
        use crate::renderers::software::SoftwareRenderer;

        let w = 480i16;
        let h = 240i16;
        let mut engine = VeloxEngine::new(w, h);
        engine.set_scroll_blit_enabled(true);
        let list_h = engine.insert_view(DeferredListSubView {
            count: 60,
            reversed: false,
        });
        let _root_h = engine.mount_root(DeferredRootView { list: list_h });

        let mut sw = SoftwareRenderer::new();
        let mut fb_blit = std::vec![Rgba8888::BLACK; (w as usize) * (h as usize)];
        let mut fb_full = std::vec![Rgba8888::BLACK; (w as usize) * (h as usize)];

        // Frame 1: 完整首帧渲染
        let dirty1 = engine.step_frame_dt(16).to_vec();
        sw.render(engine.cached_draw_ops(), &dirty1, &mut fb_blit, w as usize);

        // 将鼠标停在滚屏区域内，验证滚动时新/旧悬停行同样被精准重绘
        let _ = engine.dispatch_event(InputEvent::PointerMove { x: 120, y: 100 });
        let dirty_hov = engine.step_frame_dt(16).to_vec();
        sw.render(
            engine.cached_draw_ops(),
            &dirty_hov,
            &mut fb_blit,
            w as usize,
        );

        // 连续向下滚动 5 帧（每次 40px）再向上滚动 2 帧（每次 -40px），逐帧比对 Blit 结果与全量重绘 100% 逐像素一致
        let mut blit_hits = 0usize;
        for delta in [40i16, 40, 40, 40, 40, -40, -40] {
            let _ = engine.dispatch_event(InputEvent::Scroll {
                x: 120,
                y: 100,
                delta_y: delta,
            });
            let dirty = engine.step_frame_dt(7).to_vec();
            let plan = engine.last_scroll_blit().cloned();
            if plan.is_some() {
                blit_hits += 1;
            }
            sw.render_with_scroll_blit(
                engine.cached_draw_ops(),
                &dirty,
                plan.as_ref(),
                &mut fb_blit,
                w as usize,
            );
            fb_full.fill(Rgba8888::BLACK);
            sw.render(
                engine.cached_draw_ops(),
                &[Region::new(0, 0, w, h)],
                &mut fb_full,
                w as usize,
            );
            assert_eq!(
                fb_blit, fb_full,
                "scroll-blit frame (delta={delta}) must be bit-for-bit identical to full render"
            );
        }
        assert!(
            blit_hits >= 5,
            "expected scroll-blit fast path to trigger on >=5/7 scroll frames, got {blit_hits}"
        );
    }

    #[test]
    fn test_resize_zero_rerender_and_o1_deferrable_bit() {
        use crate::element::{div, text, Element, IntoElement, View};
        use crate::engine::VeloxEngine;
        use crate::pod::Scope;
        use crate::style::{Color, Styled};

        // 1. 验证 O(1) NON_DEFERRABLE_SUBTREE_BIT 底向上传播及 grid_cols 掩码隔离
        let scope = crate::pod::FrameScope::new();
        let pure_row = div()
            .w_full()
            .h(32)
            .grid(3)
            .child(&scope, div().bg(Color::WHITE).child(&scope, text("ok")))
            .into_element(&scope);
        if let Element::Div(d) = pure_row {
            assert_eq!(d.grid_cols(), 3);
            assert!(!d.has_non_deferrable_subtree());
        } else {
            panic!("expected Div");
        }

        let focus_row = div()
            .w_full()
            .h(32)
            .grid(4)
            .child(&scope, div().child(&scope, div().focusable()))
            .into_element(&scope);
        if let Element::Div(d) = focus_row {
            assert_eq!(d.grid_cols(), 4);
            assert!(d.has_non_deferrable_subtree());
        } else {
            panic!("expected Div");
        }

        let spin_row = div()
            .w_full()
            .h(32)
            .child(
                &scope,
                crate::element::img_arc_spinning(
                    16,
                    16,
                    2,
                    0,
                    900,
                    900,
                    Color::TRANSPARENT,
                    Color::WHITE,
                    800,
                ),
            )
            .into_element(&scope);
        if let Element::Div(d) = spin_row {
            assert!(d.has_non_deferrable_subtree());
        } else {
            panic!("expected Div");
        }

        // 2. 验证 VeloxEngine::resize() 零 View::render 重建且正确按新视口重新布局
        struct ResizeRoot {
            renders: u32,
        }
        impl View for ResizeRoot {
            fn render<'a>(&mut self, cx: &'a mut Scope<Self>) -> Element<'a> {
                self.renders += 1;
                div()
                    .w_full()
                    .h_full()
                    .bg(Color::rgb(20, 24, 30))
                    .child(cx, div().w_full().h(40).bg(Color::rgb(59, 130, 246)))
                    .into_element(cx)
            }
        }

        let mut engine = VeloxEngine::new(400, 300);
        let root = engine.mount_root(ResizeRoot { renders: 0 });

        let d1 = engine.step_frame_dt(16).to_vec();
        assert!(!d1.is_empty());
        assert_eq!(engine.view(root).unwrap().renders, 1);
        assert_eq!(engine.cached_draw_ops()[0].bounds, Region::new(0, 0, 400, 300));

        // 连续 10 次 resize 交替尺寸：render_count 必须保持 1（零 View::render），但布局框与脏区精确更新！
        for i in 0..10 {
            let (nw, nh) = if i % 2 == 0 { (640, 480) } else { (320, 240) };
            engine.resize(nw, nh);
            assert!(engine.needs_redraw());
            let d = engine.step_frame_dt(16).to_vec();
            assert_eq!(d, std::vec![Region::new(0, 0, nw, nh)]);
            assert_eq!(
                engine.view(root).unwrap().renders,
                1,
                "resize #{i} must reuse retained Element tree without re-running View::render()"
            );
            assert_eq!(
                engine.cached_draw_ops()[0].bounds,
                Region::new(0, 0, nw, nh)
            );
            assert_eq!(
                engine.cached_draw_ops()[1].bounds,
                Region::new(0, 0, nw, 40)
            );
        }

        // 3. 验证 Grid 完整 0..=255 列数范围（含 .grid(128)、.grid(255) 与直接写 pub grid_cols = 128）且不破坏 64B 布局与 O(1) 延迟位
        assert_eq!(core::mem::size_of::<crate::element::DivNode<'static>>(), 64);
        let g128 = div().grid(128).into_element(&scope);
        if let Element::Div(d) = g128 {
            assert_eq!(d.grid_cols, 128);
            assert_eq!(d.grid_cols(), 128);
            assert!(!d.has_non_deferrable_subtree());
        } else {
            panic!("expected Div");
        }
        let g255 = div().grid(255).into_element(&scope);
        if let Element::Div(d) = g255 {
            assert_eq!(d.grid_cols, 255);
            assert_eq!(d.grid_cols(), 255);
        } else {
            panic!("expected Div");
        }
        let mut g_pub = div().child(&scope, div().focusable());
        g_pub.grid_cols = 128;
        if let Element::Div(d) = g_pub.into_element(&scope) {
            assert_eq!(d.grid_cols, 128);
            assert_eq!(d.grid_cols(), 128);
            assert!(d.has_non_deferrable_subtree());
        } else {
            panic!("expected Div");
        }
    }

    #[test]
    fn test_12k_nodes_continuous_resize_never_rerenders_clean_view() {
        use crate::element::{div, Element, IntoElement, View};
        use crate::engine::VeloxEngine;
        use crate::pod::Scope;
        use crate::style::{Color, Styled};

        struct HeavyCleanView {
            renders: u32,
        }
        impl View for HeavyCleanView {
            fn render<'a>(&mut self, cx: &'a mut Scope<Self>) -> Element<'a> {
                self.renders += 1;
                // 构造 12,000 个非延迟节点（不放进滚动容器，确保每次 resize 都完整分配 12,000 个 LayoutNode）
                let mut root = div().w_full().h_full().flex_col().bg(Color::rgb(15, 23, 42));
                for _ in 0..12_000 {
                    root.push_child(cx, div().w_full().h(1));
                }
                root.into_element(cx)
            }
        }

        let mut engine = VeloxEngine::new(1280, 800);
        let root = engine.mount_root(HeavyCleanView { renders: 0 });
        let _ = engine.step_frame_dt(16);
        assert_eq!(engine.view(root).unwrap().renders, 1);

        // 连续 30 次 resize：由于 LayoutNode 驻留在独立可回收 layout_bump 中，render_count 必须始终保持 1（绝不周期性重建）
        for i in 0..30 {
            let (nw, nh) = if i % 2 == 0 { (1020, 720) } else { (1280, 800) };
            engine.resize(nw, nh);
            let d = engine.step_frame_dt(16).to_vec();
            assert_eq!(d, std::vec![Region::new(0, 0, nw, nh)]);
            assert_eq!(
                engine.view(root).unwrap().renders,
                1,
                "12k-node clean view must NOT re-render on continuous resize #{i}"
            );
        }
    }

    #[test]
    fn test_alloc_fmt_long_string_invokes_display_strictly_once() {
        use core::cell::Cell;
        use core::fmt;

        struct CountingDisplay {
            calls: Cell<usize>,
            payload_len: usize,
        }
        impl fmt::Display for CountingDisplay {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                let n = self.calls.get() + 1;
                self.calls.set(n);
                write!(f, "[call={n}]")?;
                for i in 0..self.payload_len {
                    write!(f, "{}", (b'a' + (i % 26) as u8) as char)?;
                }
                Ok(())
            }
        }

        let arena = crate::arena::ScratchArena::<4992>::new();
        // 短字符串（<= 128B 栈快径）、边界（正好 128B）与超长字符串（> 128B 无缝迁移至 arena）均严格只调用 1 次 Display::fmt
        for &payload_len in &[16usize, 110, 120, 200, 1024] {
            let c = CountingDisplay {
                calls: Cell::new(0),
                payload_len,
            };
            let s = arena.alloc_fmt(format_args!("pre-{c}-post"));
            assert_eq!(
                c.calls.get(),
                1,
                "Display::fmt must execute strictly once for payload_len={payload_len}"
            );
            let mut expected = std::string::String::from("pre-[call=1]");
            for i in 0..payload_len {
                expected.push((b'a' + (i % 26) as u8) as char);
            }
            expected.push_str("-post");
            assert_eq!(s.as_str(), expected.as_str());
        }
    }
}


