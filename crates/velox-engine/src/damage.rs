//! 前后帧绘制指令对比器与 `DamageTracker` 定长脏矩形合并器。
//!
//! 最多维护 8 个独立脏矩形（`SmallVec<Region, 8>`）：
//! - 当新矩形与现有矩形重叠时，直接合并为并集（Union）；
//! - 当队列已满 8 个时，计算两两合并后的面积膨胀代价 $\text{Area}(A \cup B) - \text{Area}(A) - \text{Area}(B)$，
//!   将代价最小的两个矩形合并，确保零动态内存分配且绝不溢出。

use crate::arena::SmallVec;
use crate::motion::{DrawOp, DrawOpSnapshot};
use crate::solver::Region;

/// 定长包围盒自动聚合脏矩形追踪器（最大容量 8）。
#[derive(Clone, Debug, Default)]
pub struct DamageTracker {
    regions: SmallVec<Region, 8>,
}

impl DamageTracker {
    /// 创建空的脏矩形追踪器。
    #[inline]
    pub const fn new() -> Self {
        Self {
            regions: SmallVec::new(),
        }
    }

    /// 清空当前帧记录的所有脏矩形。
    #[inline]
    pub fn clear(&mut self) {
        self.regions.clear();
    }

    /// 是否没有任何脏区域（画面完全静止）。
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }

    /// 获取当前合并后的脏矩形切片（最多 8 个）。
    #[inline]
    pub fn regions(&self) -> &[Region] {
        self.regions.as_slice()
    }

    /// 向追踪器提交一个脏矩形区域，执行重叠合并或最小面积膨胀代价聚合。
    pub fn add_region(&mut self, reg: Region) {
        if reg.is_empty() {
            return;
        }

        // 1. 若与现有某个矩形重叠，合并为并集并级联归并
        let mut merged_idx = None;
        for (i, existing) in self.regions.iter_mut().enumerate() {
            if existing.overlaps_or_touches(reg) {
                *existing = existing.union(reg);
                merged_idx = Some(i);
                break;
            }
        }

        if merged_idx.is_some() {
            self.cascade_merge_overlaps();
            return;
        }

        // 2. 若队列未满 8 个，直接压入
        if self.regions.len() < 8 {
            self.regions.push(reg);
            return;
        }

        // 3. 队列已满 8 个：在 8 个现有矩形 + 1 个新矩形（共 9 个候选）中，
        // 寻找合并面积膨胀代价 Cost(A, B) = Area(A ∪ B) - Area(A) - Area(B) 最小的一对进行合并
        let mut candidates = [Region::EMPTY; 9];
        for (i, &r) in self.regions.iter().enumerate() {
            candidates[i] = r;
        }
        candidates[8] = reg;

        let mut best_i = 0usize;
        let mut best_j = 1usize;
        let mut min_cost = i32::MAX;

        for i in 0..9 {
            for j in (i + 1)..9 {
                let cost = merge_expansion_cost(candidates[i], candidates[j]);
                if cost < min_cost {
                    min_cost = cost;
                    best_i = i;
                    best_j = j;
                }
            }
        }

        let merged = candidates[best_i].union(candidates[best_j]);
        self.regions.clear();
        for (idx, &cand) in candidates.iter().enumerate() {
            if idx == best_i {
                self.regions.push(merged);
            } else if idx != best_j {
                self.regions.push(cand);
            }
        }
        self.cascade_merge_overlaps();
    }

    /// 对比前后两帧的 `DrawOp` 数组（带滑动窗口重同步，避免中间插入或删除单个节点导致后续整段全部标脏）。
    pub fn diff_ops(&mut self, prev_ops: &[DrawOp<'_>], curr_ops: &[DrawOp<'_>]) {
        const WINDOW: usize = 8;
        let mut pi = 0usize;
        let mut ci = 0usize;
        while pi < prev_ops.len() && ci < curr_ops.len() {
            if prev_ops[pi] == curr_ops[ci] {
                pi += 1;
                ci += 1;
                continue;
            }
            // 检查是否为 curr_ops 插入了新指令（prev_ops[pi] 出现在 curr_ops[ci + 1..ci + WINDOW]）
            let ins_offset = (1..=WINDOW.min(curr_ops.len() - ci - 1))
                .find(|&k| prev_ops[pi] == curr_ops[ci + k]);
            // 检查是否为 prev_ops 删除了旧指令（curr_ops[ci] 出现在 prev_ops[pi + 1..pi + WINDOW]）
            let del_offset = (1..=WINDOW.min(prev_ops.len() - pi - 1))
                .find(|&k| curr_ops[ci] == prev_ops[pi + k]);

            match (ins_offset, del_offset) {
                (Some(k_ins), Some(k_del)) if k_ins <= k_del => {
                    for k in 0..k_ins {
                        let c = &curr_ops[ci + k];
                        self.add_region(c.effective_damage_bounds());
                    }
                    ci += k_ins;
                }
                (Some(k_ins), None) => {
                    for k in 0..k_ins {
                        let c = &curr_ops[ci + k];
                        self.add_region(c.effective_damage_bounds());
                    }
                    ci += k_ins;
                }
                (_, Some(k_del)) => {
                    for k in 0..k_del {
                        let p = &prev_ops[pi + k];
                        self.add_region(p.effective_damage_bounds());
                    }
                    pi += k_del;
                }
                (None, None) => {
                    let p = &prev_ops[pi];
                    let c = &curr_ops[ci];
                    self.add_region(p.effective_damage_bounds());
                    self.add_region(c.effective_damage_bounds());
                    pi += 1;
                    ci += 1;
                }
            }
        }
        while pi < prev_ops.len() {
            let p = &prev_ops[pi];
            self.add_region(p.effective_damage_bounds());
            pi += 1;
        }
        while ci < curr_ops.len() {
            let c = &curr_ops[ci];
            self.add_region(c.effective_damage_bounds());
            ci += 1;
        }
    }

    /// 对比上一帧的 `DrawOpSnapshot` 与当前帧的 `DrawOpSnapshot`（带滑动窗口重同步）。
    pub fn diff_snapshots(&mut self, prev_ops: &[DrawOpSnapshot], curr_ops: &[DrawOpSnapshot]) {
        const WINDOW: usize = 8;
        let mut pi = 0usize;
        let mut ci = 0usize;
        while pi < prev_ops.len() && ci < curr_ops.len() {
            if prev_ops[pi] == curr_ops[ci] {
                pi += 1;
                ci += 1;
                continue;
            }
            let ins_offset = (1..=WINDOW.min(curr_ops.len() - ci - 1))
                .find(|&k| prev_ops[pi] == curr_ops[ci + k]);
            let del_offset = (1..=WINDOW.min(prev_ops.len() - pi - 1))
                .find(|&k| curr_ops[ci] == prev_ops[pi + k]);

            match (ins_offset, del_offset) {
                (Some(k_ins), Some(k_del)) if k_ins <= k_del => {
                    for k in 0..k_ins {
                        self.add_region(curr_ops[ci + k].effective_bounds);
                    }
                    ci += k_ins;
                }
                (Some(k_ins), None) => {
                    for k in 0..k_ins {
                        self.add_region(curr_ops[ci + k].effective_bounds);
                    }
                    ci += k_ins;
                }
                (_, Some(k_del)) => {
                    for k in 0..k_del {
                        self.add_region(prev_ops[pi + k].effective_bounds);
                    }
                    pi += k_del;
                }
                (None, None) => {
                    self.add_region(prev_ops[pi].effective_bounds);
                    self.add_region(curr_ops[ci].effective_bounds);
                    pi += 1;
                    ci += 1;
                }
            }
        }
        while pi < prev_ops.len() {
            self.add_region(prev_ops[pi].effective_bounds);
            pi += 1;
        }
        while ci < curr_ops.len() {
            self.add_region(curr_ops[ci].effective_bounds);
            ci += 1;
        }
    }

    /// 原地流式比对并更新 `prev_snapshots`（Streaming In-Place Diff，带滑动窗口重同步）：
    /// 无需分配第二份 `curr_snapshots` 缓冲区，在比对 `curr_ops` 后直接更新 `prev_snapshots`。
    pub fn diff_and_update_in_place<const CAP: usize>(
        &mut self,
        prev_snapshots: &mut SmallVec<DrawOpSnapshot, CAP>,
        curr_ops: &[DrawOp<'_>],
        record_damage: bool,
    ) {
        let mut unchanged_prefix = 0;
        if record_damage {
            const WINDOW: usize = 8;
            let prev_slice = prev_snapshots.as_slice();
            let mut pi = 0usize;
            let mut ci = 0usize;
            while pi < prev_slice.len() && ci < curr_ops.len() {
                let c_snap = curr_ops[ci].to_snapshot();
                if prev_slice[pi] == c_snap {
                    if ci == unchanged_prefix && ci == pi {
                        unchanged_prefix += 1;
                    }
                    pi += 1;
                    ci += 1;
                    continue;
                }
                let ins_offset = (1..=WINDOW.min(curr_ops.len() - ci - 1))
                    .find(|&k| prev_slice[pi] == curr_ops[ci + k].to_snapshot());
                let del_offset = (1..=WINDOW.min(prev_slice.len() - pi - 1))
                    .find(|&k| c_snap == prev_slice[pi + k]);

                match (ins_offset, del_offset) {
                    (Some(k_ins), Some(k_del)) if k_ins <= k_del => {
                        for k in 0..k_ins {
                            self.add_region(curr_ops[ci + k].to_snapshot().effective_bounds);
                        }
                        ci += k_ins;
                    }
                    (Some(k_ins), None) => {
                        for k in 0..k_ins {
                            self.add_region(curr_ops[ci + k].to_snapshot().effective_bounds);
                        }
                        ci += k_ins;
                    }
                    (_, Some(k_del)) => {
                        for k in 0..k_del {
                            self.add_region(prev_slice[pi + k].effective_bounds);
                        }
                        pi += k_del;
                    }
                    (None, None) => {
                        if prev_slice[pi].effective_bounds == c_snap.effective_bounds {
                            if let crate::motion::DrawPayload::SceneCanvas(spec) =
                                curr_ops[ci].payload
                            {
                                if !spec.dirty_screen_rects.is_empty() {
                                    for &r in spec.dirty_screen_rects {
                                        let sub = r.intersect(c_snap.effective_bounds);
                                        if !sub.is_empty() {
                                            self.add_region(sub);
                                        }
                                    }
                                    pi += 1;
                                    ci += 1;
                                    continue;
                                }
                            }
                        }
                        self.add_region(prev_slice[pi].effective_bounds);
                        self.add_region(c_snap.effective_bounds);
                        pi += 1;
                        ci += 1;
                    }
                }
            }
            while pi < prev_slice.len() {
                self.add_region(prev_slice[pi].effective_bounds);
                pi += 1;
            }
            while ci < curr_ops.len() {
                self.add_region(curr_ops[ci].to_snapshot().effective_bounds);
                ci += 1;
            }
        }

        // The equal prefix already has current snapshots. Reuse it without rehashing.
        prev_snapshots.truncate(unchanged_prefix);
        for op in &curr_ops[unchanged_prefix..] {
            let _ = prev_snapshots.push(op.to_snapshot());
        }
    }

    fn cascade_merge_overlaps(&mut self) {
        loop {
            let mut merged_pair = None;
            let len = self.regions.len();
            'outer: for i in 0..len {
                for j in (i + 1)..len {
                    if self.regions[i].overlaps_or_touches(self.regions[j]) {
                        merged_pair = Some((i, j));
                        break 'outer;
                    }
                }
            }
            if let Some((i, j)) = merged_pair {
                let u = self.regions[i].union(self.regions[j]);
                self.regions[i] = u;
                self.regions.remove(j);
            } else {
                break;
            }
        }
    }
}

/// 单个滚动容器的帧间纯像素平移提示（供软件光栅器 `copy_within` 搬移未变化像素，零额外内存）。
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ScrollBlitHint {
    /// 发生纯平移的裁剪视口区域（逻辑像素）。
    pub clip: Region,
    /// 内容像素水平平移量（内容左移为负，右移为正）。
    pub dx: i16,
    /// 内容像素垂直平移量（内容上移/向下滚动为负，内容下移为正）。
    pub dy: i16,
}

/// 软件光栅器滚动 Blit 执行计划：先对 `blit.clip` 执行 `(dx, dy)` 内存搬移，再仅光栅 `dirty` 增量脏区。
#[derive(Clone, Debug, Default)]
pub struct ScrollBlitPlan {
    pub blit: ScrollBlitHint,
    pub dirty: SmallVec<Region, 8>,
}

/// 检测单滚动容器纯位移帧，基于前后两帧 `DrawOp` 精确求解滚动 Blit 后的最小补绘脏区。
///
/// 数学完备性保证：凡在 `blit.clip` 存留带内未与平移后上一帧完全等价的图元（如悬停变色行、
/// 固定浮层、新露出边缘、裁剪边界变化、渐变/阴影圆角进入等）都会自动进入 `plan.dirty` 重绘，
/// 确保像素输出与全量重绘 100% 逐像素等价；若仍需重绘面积 ≥ 60% 裁剪区则放弃 Blit 返回 `None`。
pub(crate) fn compute_scroll_blit_plan(
    prev_ops: &[DrawOp<'_>],
    curr_ops: &[DrawOp<'_>],
    blit: ScrollBlitHint,
    viewport: Region,
) -> Option<ScrollBlitPlan> {
    let clip = blit.clip.intersect(viewport);
    if clip.is_empty() || (blit.dx == 0 && blit.dy == 0) || (blit.dx != 0 && blit.dy != 0) {
        return None;
    }
    if blit.dx.abs() >= clip.w || blit.dy.abs() >= clip.h || clip.area() < 4096 {
        return None;
    }
    // 禁止包含离屏滤镜/混合图层/旋转变换/矢量画布或视口固定圆角遮罩相交滚动区，确保整块像素平移 100% 精确
    let has_complex = |ops: &[DrawOp<'_>]| {
        ops.iter().any(|op| {
            let eff = op.effective_damage_bounds();
            if eff.intersect(clip).is_empty() {
                return false;
            }
            // 圆角裁剪遮罩固定在视口坐标上，不能随矩形像素直接平移；受圆角裁剪影响的滚动安全回退普通重绘
            if op.clip_radius > 0 {
                return true;
            }
            let encloses_clip = op.bounds.x <= clip.x
                && op.bounds.right() >= clip.right()
                && op.bounds.y <= clip.y
                && op.bounds.bottom() >= clip.bottom();
            matches!(
                op.payload,
                crate::motion::DrawPayload::PushLayer(_)
                    | crate::motion::DrawPayload::PopLayer
                    | crate::motion::DrawPayload::SceneCanvas(_)
                    | crate::motion::DrawPayload::Vector(_)
                    | crate::motion::DrawPayload::ExternalTexture(_)
            ) || matches!(
                op.payload,
                crate::motion::DrawPayload::Quad { rounded, .. } if rounded > 0 && encloses_clip
            ) || matches!(
                op.payload,
                crate::motion::DrawPayload::StyledQuad(sq)
                    if sq.transform.is_some()
                        || !sq.blend_mode.is_normal()
                        || !matches!(sq.paint, crate::paint::Paint::Solid(_))
                        || (!sq.radii.is_zero() && encloses_clip)
            )
        })
    };
    if has_complex(prev_ops) || has_complex(curr_ops) {
        return None;
    }

    let (exposed, surv) = if blit.dy < 0 {
        let strip_h = -blit.dy;
        (
            Region::new(clip.x, clip.bottom().saturating_sub(strip_h), clip.w, strip_h),
            Region::new(clip.x, clip.y, clip.w, clip.h.saturating_sub(strip_h)),
        )
    } else if blit.dy > 0 {
        let strip_h = blit.dy;
        (
            Region::new(clip.x, clip.y, clip.w, strip_h),
            Region::new(clip.x, clip.y.saturating_add(strip_h), clip.w, clip.h.saturating_sub(strip_h)),
        )
    } else if blit.dx < 0 {
        let strip_w = -blit.dx;
        (
            Region::new(clip.right().saturating_sub(strip_w), clip.y, strip_w, clip.h),
            Region::new(clip.x, clip.y, clip.w.saturating_sub(strip_w), clip.h),
        )
    } else {
        let strip_w = blit.dx;
        (
            Region::new(clip.x, clip.y, strip_w, clip.h),
            Region::new(clip.x.saturating_add(strip_w), clip.y, clip.w.saturating_sub(strip_w), clip.h),
        )
    };
    if surv.is_empty() {
        return None;
    }

    #[inline]
    fn shift_reg(r: Region, dx: i16, dy: i16) -> Region {
        Region::new(r.x.saturating_add(dx), r.y.saturating_add(dy), r.w, r.h)
    }

    #[inline]
    fn op_in_surv_after_shift(op: &DrawOp<'_>, blit: ScrollBlitHint, clip: Region, surv: Region) -> bool {
        let eff = op.effective_damage_bounds();
        if eff.intersect(clip).is_empty() {
            return true;
        }
        // 跨满整条滚动轴的背景/直边阴影保留参与比对
        let spans_axis = if blit.dy != 0 {
            eff.y <= clip.y && eff.bottom() >= clip.bottom()
        } else {
            eff.x <= clip.x && eff.right() >= clip.right()
        };
        if spans_axis {
            return true;
        }
        !shift_reg(eff, blit.dx, blit.dy).intersect(surv).is_empty()
    }

    #[inline]
    fn op_touches_surv_or_outside(op: &DrawOp<'_>, clip: Region, surv: Region) -> bool {
        let eff = op.effective_damage_bounds();
        if eff.intersect(clip).is_empty() {
            return true;
        }
        !eff.intersect(surv).is_empty()
    }

    #[inline]
    fn ops_match_under_scroll(
        prev: &DrawOp<'_>,
        curr: &DrawOp<'_>,
        blit: ScrollBlitHint,
        clip: Region,
        surv: Region,
    ) -> bool {
        // 先比廉价整型字段（id / clip_radius / subpx_q4 / 几何），绝大多数不匹配 2 周期早退，避免无谓比对文本字节
        if prev.id != curr.id
            || prev.clip_radius != curr.clip_radius
            || prev.subpx_q4 != curr.subpx_q4
            || prev.bounds.w != curr.bounds.w
        {
            return false;
        }
        let p_eff = prev.effective_damage_bounds();
        let c_eff = curr.effective_damage_bounds();
        let p_out = p_eff.intersect(clip).is_empty();
        let c_out = c_eff.intersect(clip).is_empty();
        if p_out && c_out {
            return prev.bounds == curr.bounds
                && prev.clip == curr.clip
                && prev.payload == curr.payload;
        }
        if p_out != c_out {
            return false;
        }
        // 情况 A：普通随滚动容器一起平移的内部图元
        let bounds_shifted = prev.bounds.x.saturating_add(blit.dx) == curr.bounds.x
            && prev.bounds.y.saturating_add(blit.dy) == curr.bounds.y
            && prev.bounds.h == curr.bounds.h;
        if bounds_shifted {
            let clip_ok = (prev.clip == curr.clip && prev.clip.intersect(clip) == prev.clip)
                || shift_reg(prev.clip, blit.dx, blit.dy).intersect(surv)
                    == curr.clip.intersect(surv);
            if clip_ok {
                return prev.payload == curr.payload;
            }
        }
        // 情况 B：完全横跨滚动视口轴的纯平背景或直边阴影（平移后存留带内像素 100% 不变）
        if blit.dy != 0
            && prev.bounds.x == curr.bounds.x
            && prev.clip == curr.clip
            && prev.payload == curr.payload
        {
            match curr.payload {
                crate::motion::DrawPayload::Quad {
                    bg,
                    bg_grad,
                    border_color,
                    rounded,
                    border_width,
                } => {
                    let bw = (border_width & 0x7F) as i16;
                    let is_soft_shadow = border_color.a() == 0 && bw > 0;
                    if is_soft_shadow {
                        let safe = (rounded as i16)
                            .saturating_add(bw.saturating_mul(2))
                            .saturating_add(4);
                        if prev.bounds.y.saturating_add(safe) <= surv.y
                            && prev.bounds.bottom().saturating_sub(safe) >= surv.bottom()
                            && curr.bounds.y.saturating_add(safe) <= surv.y
                            && curr.bounds.bottom().saturating_sub(safe) >= surv.bottom()
                        {
                            return true;
                        }
                    } else if bg == bg_grad && bw == 0 {
                        let r = rounded as i16;
                        if prev.bounds.y.saturating_add(r) <= surv.y
                            && prev.bounds.bottom().saturating_sub(r) >= surv.bottom()
                            && curr.bounds.y.saturating_add(r) <= surv.y
                            && curr.bounds.bottom().saturating_sub(r) >= surv.bottom()
                        {
                            return true;
                        }
                    }
                }
                _ => {}
            }
        }
        false
    }

    let mut tracker = DamageTracker::new();
    tracker.add_region(exposed);

    const WINDOW: usize = 64;
    let mut pi = 0usize;
    let mut ci = 0usize;
    while pi < prev_ops.len() && ci < curr_ops.len() {
        if !op_in_surv_after_shift(&prev_ops[pi], blit, clip, surv) {
            pi += 1;
            continue;
        }
        if !op_touches_surv_or_outside(&curr_ops[ci], clip, surv) {
            ci += 1;
            continue;
        }
        if ops_match_under_scroll(&prev_ops[pi], &curr_ops[ci], blit, clip, surv) {
            pi += 1;
            ci += 1;
            continue;
        }

        // 在滑动窗口内寻找重同步点（跳过顶/底滚出或滚入的整行指令）
        let ins_offset = (1..=WINDOW.min(curr_ops.len() - ci - 1))
            .find(|&k| ops_match_under_scroll(&prev_ops[pi], &curr_ops[ci + k], blit, clip, surv));
        let del_offset = (1..=WINDOW.min(prev_ops.len() - pi - 1))
            .find(|&k| ops_match_under_scroll(&prev_ops[pi + k], &curr_ops[ci], blit, clip, surv));

        match (ins_offset, del_offset) {
            (Some(k_ins), Some(k_del)) if k_ins <= k_del => {
                for k in 0..k_ins {
                    let eff = curr_ops[ci + k].effective_damage_bounds();
                    if eff.intersect(clip).is_empty() {
                        tracker.add_region(eff);
                    } else {
                        tracker.add_region(eff.intersect(surv));
                    }
                }
                ci += k_ins;
            }
            (Some(k_ins), None) => {
                for k in 0..k_ins {
                    let eff = curr_ops[ci + k].effective_damage_bounds();
                    if eff.intersect(clip).is_empty() {
                        tracker.add_region(eff);
                    } else {
                        tracker.add_region(eff.intersect(surv));
                    }
                }
                ci += k_ins;
            }
            (_, Some(k_del)) => {
                for k in 0..k_del {
                    if op_in_surv_after_shift(&prev_ops[pi + k], blit, clip, surv) {
                        let eff = prev_ops[pi + k].effective_damage_bounds();
                        if eff.intersect(clip).is_empty() {
                            tracker.add_region(eff);
                        } else {
                            tracker.add_region(shift_reg(eff, blit.dx, blit.dy).intersect(surv));
                        }
                    }
                }
                pi += k_del;
            }
            (None, None) => {
                let p_eff = prev_ops[pi].effective_damage_bounds();
                let c_eff = curr_ops[ci].effective_damage_bounds();
                if p_eff.intersect(clip).is_empty() {
                    tracker.add_region(p_eff);
                } else {
                    tracker.add_region(shift_reg(p_eff, blit.dx, blit.dy).intersect(surv));
                }
                if c_eff.intersect(clip).is_empty() {
                    tracker.add_region(c_eff);
                } else {
                    tracker.add_region(c_eff.intersect(surv));
                }
                pi += 1;
                ci += 1;
            }
        }
    }
    while pi < prev_ops.len() {
        if op_in_surv_after_shift(&prev_ops[pi], blit, clip, surv) {
            let eff = prev_ops[pi].effective_damage_bounds();
            if eff.intersect(clip).is_empty() {
                tracker.add_region(eff);
            } else {
                tracker.add_region(shift_reg(eff, blit.dx, blit.dy).intersect(surv));
            }
        }
        pi += 1;
    }
    while ci < curr_ops.len() {
        if op_touches_surv_or_outside(&curr_ops[ci], clip, surv) {
            let eff = curr_ops[ci].effective_damage_bounds();
            if eff.intersect(clip).is_empty() {
                tracker.add_region(eff);
            } else {
                tracker.add_region(eff.intersect(surv));
            }
        }
        ci += 1;
    }

    // 校验滚动 Blit 净收益：若补绘面积仍超过滚动区 60%，回退常规脏区光栅（避免白做 memmove）
    let mut dirty_in_clip_area: i64 = 0;
    for &r in tracker.regions() {
        dirty_in_clip_area += r.intersect(clip).area() as i64;
    }
    if dirty_in_clip_area * 10 >= (clip.area() as i64) * 6 {
        return None;
    }

    Some(ScrollBlitPlan {
        blit: ScrollBlitHint {
            clip,
            dx: blit.dx,
            dy: blit.dy,
        },
        dirty: tracker.regions,
    })
}

/// 计算两个矩形合并后的面积膨胀代价：$\text{Area}(A \cup B) - \text{Area}(A) - \text{Area}(B)$。
#[inline]
pub fn merge_expansion_cost(a: Region, b: Region) -> i32 {
    let union_area = a.union(b).area();
    union_area - a.area() - b.area()
}
