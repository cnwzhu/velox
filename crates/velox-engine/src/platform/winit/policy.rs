//! `winit` 桌面事件循环核心策略、帧追踪统计、托盘切换判定与原生窗口辅助函数。

#[cfg(feature = "winit")]
use std::sync::OnceLock;
#[cfg(feature = "winit")]
use std::time::{Duration, Instant};
#[cfg(feature = "winit")]
use std::vec::Vec;

#[cfg(feature = "winit")]
use winit::window::CursorIcon;

#[cfg(feature = "winit")]
use crate::prelude::*;

#[cfg(feature = "winit")]
pub(super) enum WinitUserEvent {
    #[cfg(feature = "gpu")]
    GpuReady(Option<crate::renderers::wgpu::PreparedWgpuContext>),
    /// 后台线程池完成、定时器到期或运行期窗口控制指令触发 UI 主线程零轮询唤醒。
    WakeAsync,
    /// 原生系统托盘单击、双击或右键菜单点击事件。
    Tray(crate::tray::TrayEvent),
}

/// 窗口最小化/完全遮挡后的离屏显存回收宽限时间：
/// 短暂最小化或 Alt+Tab 切窗立即恢复时免重分配与首帧卡顿，长期后台闲置后自动回收显存。
#[cfg(all(feature = "winit", feature = "gpu"))]
pub(super) const HIDDEN_TRIM_GRACE: Duration = Duration::from_secs(15);

/// 点击任务栏托盘图标时，操作系统任务栏会短暂抢走当前前台窗口的焦点；
/// 在此宽限时间内失焦视为“点击托盘前主窗正处于前台激活态”，允许单击托盘将其收起隐藏，
/// 超过该时间则说明主窗此前已被其他应用遮挡在后台，单击托盘优先将其唤起到前台聚焦。
#[cfg(feature = "winit")]
pub(super) const TRAY_FOCUS_LOSS_GRACE: Duration = Duration::from_millis(350);

/// 判断单击托盘执行 `ToggleMainWindow` 时应当“显示并置前”（`true`）还是“隐藏至托盘”（`false`）。
#[cfg(feature = "winit")]
#[inline]
pub(super) fn should_reveal_on_tray_toggle(
    window_shown: bool,
    is_minimized: bool,
    is_focused: bool,
    last_focus_lost_at: Option<Instant>,
    now: Instant,
) -> bool {
    if !window_shown || is_minimized {
        return true;
    }
    if is_focused {
        return false;
    }
    // 刚刚在极短时间内失焦通常是点击任务栏托盘图标本身造成的焦点转移，判定为前台窗口收起至托盘
    if last_focus_lost_at
        .is_some_and(|lost_at| now.saturating_duration_since(lost_at) <= TRAY_FOCUS_LOSS_GRACE)
    {
        return false;
    }
    // 窗口可见但早已在后台失焦（被其他窗口盖住），点击托盘应提到前台而非隐藏
    true
}

#[cfg(feature = "winit")]
#[cfg_attr(not(feature = "gpu"), allow(dead_code))]
#[inline]
pub(super) fn frame_trace_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var("VELOX_FRAME_TRACE")
            .map(|v| v != "0" && !v.is_empty())
            .unwrap_or(false)
    })
}

/// 将同一轮事件批中的 `Resized` 与 `ScaleFactorChanged` 合并为最终非零尺寸与最新缩放因子，
/// 推迟至 `RedrawRequested` 绘制前一次性应用，避免最大化/拖拽缩放连续触发多次 `surface.configure()` 同步等 GPU 空闲。
#[cfg(feature = "winit")]
#[inline]
pub(super) fn coalesce_pending_resize(
    pending: &mut Option<(u32, u32, Option<f64>)>,
    phys_w: u32,
    phys_h: u32,
    os_scale: Option<f64>,
) {
    if phys_w == 0 || phys_h == 0 {
        return;
    }
    let merged_scale = os_scale.or_else(|| pending.and_then(|(_, _, s)| s));
    *pending = Some((phys_w, phys_h, merged_scale));
}

/// 判断已隐藏/最小化的窗口是否超过宽限期、应当回收离屏与持久显存。
#[cfg(all(feature = "winit", feature = "gpu"))]
#[inline]
pub(super) fn should_trim_hidden_gpu_memory(
    hidden_since: Option<Instant>,
    already_trimmed: bool,
    now: Instant,
) -> bool {
    !already_trimmed
        && hidden_since.is_some_and(|since| now.duration_since(since) >= HIDDEN_TRIM_GRACE)
}

/// 计算本帧动画推进步长（毫秒）：
/// - 区分“从静止休眠唤醒 / 隐藏恢复首帧”（使用 `nominal_dt` 避免把后台等待时长算进动画）
///   与“窗口可见期间连续动画掉帧”（严格按 `raw_dt.clamp(1, 33)` 单调推进，消除 `49ms -> 33ms` 到 `51ms -> 8ms` 的速度断崖）。
#[cfg(feature = "winit")]
#[inline]
pub(super) fn compute_animation_dt_ms(
    raw_dt_ms: u128,
    nominal_dt: u16,
    was_animating: bool,
    resumed_from_hidden: bool,
) -> u16 {
    if !was_animating || resumed_from_hidden {
        nominal_dt
    } else {
        (raw_dt_ms.min(33) as u16).max(1)
    }
}

/// 判断当前窗口是否应当跳过 `RedrawRequested`（已显式隐藏至托盘，或尺寸收缩为 0）。
#[cfg(feature = "winit")]
#[inline]
pub(super) fn should_skip_redraw(window_shown: bool, phys_w: u32, phys_h: u32) -> bool {
    !window_shown || phys_w == 0 || phys_h == 0
}

/// 按当前输入缩放倍率将物理指针坐标换算为引擎逻辑坐标。
#[cfg(feature = "winit")]
#[inline]
pub(super) fn physical_to_logical_coord(pos: f64, scale_factor: f32) -> i16 {
    let sf = scale_factor.clamp(0.5, 4.0) as f64;
    ((pos / sf).round() as i32).clamp(0, i16::MAX as i32) as i16
}

/// 计算呈现间隔滚动样本的 `(P95, Max)`（毫秒，仅在开启 `VELOX_FRAME_TRACE=1` 且输出日志时调用）。
#[cfg(feature = "winit")]
#[cfg_attr(not(feature = "gpu"), allow(dead_code))]
pub(super) fn present_interval_p95_max(samples: &[f32]) -> (f32, f32) {
    if samples.is_empty() {
        return (0.0, 0.0);
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let n = sorted.len();
    let p95_idx = ((n.saturating_mul(95)).div_ceil(100))
        .saturating_sub(1)
        .min(n - 1);
    (sorted[p95_idx], sorted[n - 1])
}

/// `VELOX_FRAME_TRACE=1` 呈现间隔采样器：
/// - 使用单调递增的 `presented_frames` 触发每 30 帧一次的汇总输出（避免样本满 120 后每帧排序写 stderr）；
/// - 仅在连续活跃动画帧之间记录呈现间隔，不混入空闲停顿，也不丢弃 `>= 500ms` 的真实严重掉帧。
#[cfg(feature = "winit")]
#[cfg_attr(not(feature = "gpu"), allow(dead_code))]
pub(super) struct FrameTraceStats {
    last_present_at: Option<Instant>,
    intervals_ms: Vec<f32>,
    pub(super) presented_frames: u64,
}

#[cfg(feature = "winit")]
#[cfg_attr(not(feature = "gpu"), allow(dead_code))]
impl FrameTraceStats {
    const MAX_SAMPLES: usize = 120;
    const LOG_EVERY_FRAMES: u64 = 30;

    #[inline]
    pub(super) fn new() -> Self {
        Self {
            last_present_at: None,
            intervals_ms: Vec::new(),
            presented_frames: 0,
        }
    }

    #[inline]
    pub(super) fn reset_chain(&mut self) {
        self.last_present_at = None;
    }

    /// 记录一次成功呈现；返回 `(连续活跃帧间隔ms, 是否到达周期性汇总帧)`。
    pub(super) fn record_present(
        &mut self,
        now: Instant,
        is_continuous_active_frame: bool,
    ) -> (Option<f32>, bool) {
        self.presented_frames = self.presented_frames.saturating_add(1);
        let gap_ms = if is_continuous_active_frame {
            self.last_present_at.map(|prev| {
                let ms = now.duration_since(prev).as_secs_f32() * 1000.0;
                if self.intervals_ms.len() >= Self::MAX_SAMPLES {
                    self.intervals_ms.remove(0);
                }
                self.intervals_ms.push(ms);
                ms
            })
        } else {
            None
        };
        self.last_present_at = Some(now);
        let periodic = self.presented_frames % Self::LOG_EVERY_FRAMES == 0;
        (gap_ms, periodic)
    }

    #[inline]
    pub(super) fn p95_max(&self) -> (f32, f32) {
        present_interval_p95_max(&self.intervals_ms)
    }
}


#[cfg(feature = "winit")]
#[inline]
pub(super) fn to_winit_cursor(shape: CursorShape) -> CursorIcon {
    match shape {
        CursorShape::Default => CursorIcon::Default,
        CursorShape::Pointer => CursorIcon::Pointer,
        CursorShape::Text => CursorIcon::Text,
        // Windows 原生系统光标集不含 Grab/Grabbing，回退为标准小手 Pointer 避免退化成箭头或十字
        #[cfg(target_os = "windows")]
        CursorShape::Grab | CursorShape::Grabbing => CursorIcon::Pointer,
        #[cfg(not(target_os = "windows"))]
        CursorShape::Grab => CursorIcon::Grab,
        #[cfg(not(target_os = "windows"))]
        CursorShape::Grabbing => CursorIcon::Grabbing,
        CursorShape::NotAllowed => CursorIcon::NotAllowed,
        CursorShape::Progress => CursorIcon::Progress,
        CursorShape::Move => CursorIcon::Move,
        CursorShape::Crosshair => CursorIcon::Crosshair,
        CursorShape::ResizeNS => CursorIcon::NsResize,
        CursorShape::ResizeEW => CursorIcon::EwResize,
        CursorShape::ResizeNWSE => CursorIcon::NwseResize,
        CursorShape::ResizeNESW => CursorIcon::NeswResize,
    }
}

#[cfg(feature = "winit")]
#[inline]
pub(super) fn is_color_dark(c: Color) -> bool {
    let luma = (c.r() as u32) * 299 + (c.g() as u32) * 587 + (c.b() as u32) * 114;
    luma < 128_000
}

#[cfg(feature = "winit")]
#[inline]
pub(super) fn infer_scene_bg(ops: &[DrawOp<'_>], fallback: Color) -> Color {
    for op in ops {
        if let DrawPayload::Quad { bg, .. } = op.payload {
            if bg.a() >= 250 {
                return bg;
            }
        }
    }
    fallback
}

#[cfg(feature = "winit")]
#[inline]
pub(super) fn should_defer_window_visible() -> bool {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        true
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        // Linux Wayland 由合成器在首次提交缓冲时原子上屏，不会白屏且隐身可能延迟 configure；X11 则延迟显窗防白屏
        std::env::var_os("WAYLAND_DISPLAY").is_none()
    }
}


#[cfg(all(test, feature = "winit"))]
mod tests {
    use super::*;

    #[test]
    fn test_coalesce_pending_resize_merges_sizes_and_preserves_scale() {
        let mut pending = None;
        coalesce_pending_resize(&mut pending, 1280, 820, None);
        coalesce_pending_resize(&mut pending, 1920, 1080, Some(1.5));
        // 后续纯 Resized 不应覆盖已合并的 ScaleFactorChanged 缩放因子
        coalesce_pending_resize(&mut pending, 2560, 1440, None);
        // 0 尺寸事件不得覆盖已记录的非零目标尺寸
        coalesce_pending_resize(&mut pending, 0, 0, None);
        assert_eq!(pending, Some((2560, 1440, Some(1.5))));
    }

    #[test]
    fn test_animation_dt_is_monotonic_during_visible_hitches_and_resets_on_resume() {
        // 1. 窗口可见且连续动画期间：49ms 与 51ms 均单调钳至 33ms，绝不再出现 33ms -> 8ms 断崖
        assert_eq!(compute_animation_dt_ms(8, 8, true, false), 8);
        assert_eq!(compute_animation_dt_ms(16, 8, true, false), 16);
        assert_eq!(compute_animation_dt_ms(49, 8, true, false), 33);
        assert_eq!(compute_animation_dt_ms(51, 8, true, false), 33);
        assert_eq!(compute_animation_dt_ms(180, 8, true, false), 33);

        // 2. 从静止休眠唤醒或从最小化/遮挡恢复首帧：使用名义步长，不把后台时长算进动画跳变
        assert_eq!(compute_animation_dt_ms(4000, 8, false, false), 8);
        assert_eq!(compute_animation_dt_ms(4000, 16, false, false), 16);
        assert_eq!(compute_animation_dt_ms(4000, 8, true, true), 8);
    }

    #[cfg(feature = "gpu")]
    #[test]
    fn test_hidden_gpu_trim_waits_for_grace_period() {
        let t0 = Instant::now();
        assert!(!should_trim_hidden_gpu_memory(
            Some(t0),
            false,
            t0 + Duration::from_secs(3)
        ));
        assert!(should_trim_hidden_gpu_memory(
            Some(t0),
            false,
            t0 + HIDDEN_TRIM_GRACE
        ));
        assert!(!should_trim_hidden_gpu_memory(
            Some(t0),
            true,
            t0 + HIDDEN_TRIM_GRACE + Duration::from_secs(10)
        ));
    }

    #[test]
    fn test_present_interval_p95_max_stats() {
        let mut samples = Vec::new();
        for i in 1..=100 {
            samples.push(i as f32);
        }
        let (p95, max_v) = present_interval_p95_max(&samples);
        assert_eq!(p95, 95.0);
        assert_eq!(max_v, 100.0);
    }

    #[test]
    fn test_should_skip_redraw_respects_hidden_window_and_zero_size() {
        // 隐藏到托盘的窗口即使物理尺寸仍非零，也必须跳过队列残留 RedrawRequested
        assert!(should_skip_redraw(false, 1280, 820));
        // 最小化收缩为 0 尺寸也必须跳过
        assert!(should_skip_redraw(true, 0, 820));
        assert!(should_skip_redraw(true, 1280, 0));
        // 正常可见且非零尺寸才允许渲染
        assert!(!should_skip_redraw(true, 1280, 820));
    }

    #[test]
    fn test_physical_to_logical_coord_uses_live_input_scale_factor() {
        // 物理坐标 (360, 27) 在 1.5x 屏上为 (240, 18)，在 2.0x 屏上为 (180, 14)
        assert_eq!(physical_to_logical_coord(360.0, 1.5), 240);
        assert_eq!(physical_to_logical_coord(27.0, 1.5), 18);
        assert_eq!(physical_to_logical_coord(360.0, 2.0), 180);
        assert_eq!(physical_to_logical_coord(27.0, 2.0), 14);
        assert_eq!(physical_to_logical_coord(-10.0, 1.5), 0);
    }

    #[test]
    fn test_frame_trace_stats_periodic_after_120_and_excludes_idle_while_keeping_real_hitches() {
        let mut stats = FrameTraceStats::new();
        let mut t = Instant::now();

        // 1. 首帧与空闲后唤醒首帧不计入呈现间隔样本
        let (g0, p0) = stats.record_present(t, false);
        assert!(g0.is_none());
        assert!(!p0);

        // 2. 连续 150 帧活跃动画（超过 120 样本上限）：仅在第 30/60/90/120/150 帧触发周期汇总，
        //    绝不在满 120 后每帧都触发 periodic == true
        let mut periodic_hits = 0usize;
        for _ in 0..149 {
            t += Duration::from_millis(8);
            let (g, periodic) = stats.record_present(t, true);
            assert!(g.is_some());
            if periodic {
                periodic_hits += 1;
            }
        }
        assert_eq!(stats.presented_frames, 150);
        assert_eq!(stats.intervals_ms.len(), FrameTraceStats::MAX_SAMPLES);
        assert_eq!(
            periodic_hits, 5,
            "150 frames must trigger periodic summary exactly 5 times (30,60,90,120,150), not every frame after 120"
        );

        // 3. 空闲停顿 320ms 后再唤醒（is_continuous_active_frame == false）：不混入 P95/max
        t += Duration::from_millis(320);
        let (idle_gap, _) = stats.record_present(t, false);
        assert!(idle_gap.is_none());
        let (_p95_before, max_before) = stats.p95_max();
        assert!(
            max_before < 20.0,
            "idle pause must not pollute active frame max, got {max_before}"
        );

        // 4. 连续活跃动画期间出现真实 650ms 严重卡顿：不得被 <500ms 阈值静默丢弃
        t += Duration::from_millis(650);
        let (hitch_gap, _) = stats.record_present(t, true);
        assert!(hitch_gap.is_some_and(|ms| ms >= 640.0));
        let (_p95_after, max_after) = stats.p95_max();
        assert!(
            max_after >= 640.0,
            "real >=500ms stutter during active animation must be preserved in max, got {max_after}"
        );
    }

    #[test]
    fn test_should_reveal_on_tray_toggle_matrix() {
        let now = Instant::now();
        // 1. 已隐藏或已最小化 -> 必须恢复显示
        assert!(should_reveal_on_tray_toggle(false, false, false, None, now));
        assert!(should_reveal_on_tray_toggle(true, true, false, None, now));
        // 2. 当前正处于前台聚焦 -> 隐藏到托盘
        assert!(!should_reveal_on_tray_toggle(true, false, true, None, now));
        // 3. 刚在宽限时间内失焦（点击任务栏托盘图标瞬间抢走焦点）-> 隐藏到托盘
        let recent_loss = now.checked_sub(Duration::from_millis(120)).unwrap_or(now);
        assert!(!should_reveal_on_tray_toggle(
            true,
            false,
            false,
            Some(recent_loss),
            now
        ));
        // 4. 早已失去焦点（主窗被其他应用挡在后面）-> 唤起到前台，不误隐藏
        let old_loss = now - Duration::from_secs(2);
        assert!(should_reveal_on_tray_toggle(
            true,
            false,
            false,
            Some(old_loss),
            now
        ));
        // 5. 未聚焦且无近期失焦记录 -> 唤起到前台
        assert!(should_reveal_on_tray_toggle(true, false, false, None, now));
    }
}
