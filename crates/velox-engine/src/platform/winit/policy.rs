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

/// 默认显示器刷新周期（60 Hz ≈ 16.667 ms，以微秒表示避免整毫秒截断漂移）。
#[cfg(feature = "winit")]
pub(super) const DEFAULT_REFRESH_PERIOD_US: u32 = 16_667;

/// 连续动画掉帧时单帧推进时间上限（100 ms，与 `Spring::step` / `MotionCache::step_spring` 的 `<= 4ms` 子步进上限对齐）。
#[cfg(feature = "winit")]
pub(super) const MAX_ANIM_DT_MS: u16 = 100;

/// 根据操作系统上报的显示器刷新率（毫赫兹，如 `60_000` / `120_000` / `144_000`）计算单帧名义周期（微秒）。
#[cfg(feature = "winit")]
#[inline]
pub(super) fn refresh_period_us_from_millihertz(mhz: Option<u32>) -> u32 {
    match mhz {
        Some(rate) if rate >= 30_000 && rate <= 500_000 => {
            ((1_000_000_000u64 + (rate as u64 / 2)) / (rate as u64)).clamp(2_000, 33_333) as u32
        }
        _ => DEFAULT_REFRESH_PERIOD_US,
    }
}

/// 计算本帧动画推进步长（毫秒），带微秒级小数余数累加：
/// - **动画启动首帧 / 休眠或隐藏恢复首帧**：按当前显示器真实刷新周期 `refresh_period_us` 推进（如 60Hz→16.67ms、120Hz→8.33ms），
///   彻底消除过去写死 `8ms` 导致 60Hz 屏起步只走半步的“顿一下”观感；
/// - **连续动画帧**：以微秒精确计量并把余数留存到 `remainder_us`，在 60Hz 下稳定输出 `16/17/17`（3 帧严格等于 `50.0ms` 零漂移），
///   并将掉帧单帧上限放宽至 `100ms`（底层弹簧积分器内置 `<= 4ms` 子步进确保稳定，掉帧不再拖慢动画节奏）。
#[cfg(feature = "winit")]
#[inline]
pub(super) fn advance_animation_dt_ms(
    elapsed_us: u128,
    refresh_period_us: u32,
    was_animating: bool,
    resumed_from_hidden: bool,
    remainder_us: &mut u32,
) -> u16 {
    let period_us = refresh_period_us.clamp(2_000, 33_333) as u128;
    if !was_animating || resumed_from_hidden {
        *remainder_us = (period_us % 1_000) as u32;
        return ((period_us / 1_000).clamp(1, MAX_ANIM_DT_MS as u128)) as u16;
    }
    let max_us = (MAX_ANIM_DT_MS as u128) * 1_000;
    let clamped_us = elapsed_us.min(max_us);
    let total_us = clamped_us.saturating_add(*remainder_us as u128);
    if total_us < 1_000 {
        *remainder_us = 0;
        return 1;
    }
    let dt_ms = (total_us / 1_000).min(MAX_ANIM_DT_MS as u128) as u16;
    *remainder_us = if dt_ms >= MAX_ANIM_DT_MS {
        0
    } else {
        (total_us % 1_000) as u32
    };
    dt_ms.max(1)
}

/// 解析可选的 `VELOX_TARGET_FPS` 环境变量（30..=500），未设置时返回 `None`。
#[cfg(feature = "winit")]
#[inline]
pub(super) fn target_fps_override_period_us() -> Option<u32> {
    static OVERRIDE: OnceLock<Option<u32>> = OnceLock::new();
    *OVERRIDE.get_or_init(|| {
        std::env::var("VELOX_TARGET_FPS")
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
            .filter(|&fps| (30..=500).contains(&fps))
            .map(|fps| ((1_000_000u64 + (fps as u64 / 2)) / (fps as u64)).clamp(2_000, 33_333) as u32)
    })
}

/// 根据显示器刷新周期计算目标帧节拍周期（微秒）：
/// - 默认严格跟随当前窗口所在显示器的真实刷新率 `refresh_period_us`（如 60Hz→60 FPS、100Hz→100 FPS、165Hz→165 FPS）；
/// - 配合 `PresentMode::Mailbox` 三缓冲非阻塞提交，既不超出屏幕物理刷新率浪费 GPU 算力，又彻底避免 `Fifo` VSync 死锁掉帧；
/// - 如需手工指定固定目标帧率，仍可通过 `VELOX_TARGET_FPS` 覆盖。
#[cfg(feature = "winit")]
#[inline]
pub(super) fn compute_pacing_period_us(
    refresh_period_us: u32,
    _uses_gpu_mailbox: bool,
    override_period_us: Option<u32>,
) -> u32 {
    if let Some(p) = override_period_us {
        return p.clamp(2_000, 33_333);
    }
    refresh_period_us.clamp(2_000, 33_333)
}

/// 活跃动画窗口在 `about_to_wait` 中的重绘调度决策：
/// - GPU 硬件阻塞 VSync（`Fifo` / `AutoVsync`）以 Swapchain 垂直同步作为单时钟，不叠加定时器；
/// - GPU 非阻塞三缓冲（`Mailbox`）与软件渲染窗口通过 `winit` 亚毫秒高精度 `WaitUntil` 精准起搏，
///   既可在 120Hz/165Hz 满血流畅运行，又避免无节流空跑烧卡，动画结束瞬间归零 0% CPU。
#[cfg(feature = "winit")]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum RedrawScheduleAction {
    /// 已有重绘请求在 OS 队列中，直接等待派发即可（不设额外定时器）。
    AlreadyQueued,
    /// 立即发出 `request_redraw()`，不设置 `WaitUntil` 定时器（GPU 阻塞 VSync 单时钟路径）。
    RequestImmediately,
    /// 立即发出 `request_redraw()`，并设置高精度起搏下一次截止时刻。
    RequestAndWaitUntil(Instant),
    /// 尚未到达起搏截止时刻，继续高精度等待至该时刻再请求重绘。
    WaitUntil(Instant),
}

#[cfg(feature = "winit")]
#[inline]
pub(super) fn plan_active_redraw_schedule(
    uses_gpu_vsync: bool,
    redraw_queued: bool,
    next_frame_at: &mut Option<Instant>,
    pacing_period_us: u32,
    now: Instant,
) -> RedrawScheduleAction {
    if redraw_queued {
        return RedrawScheduleAction::AlreadyQueued;
    }
    if uses_gpu_vsync {
        *next_frame_at = None;
        return RedrawScheduleAction::RequestImmediately;
    }
    let interval = Duration::from_micros(pacing_period_us.clamp(2_000, 33_333) as u64);
    match *next_frame_at {
        None => {
            // 从静止唤醒首帧：立即绘制并锚定后续相位网格，零首帧延迟
            let next = now + interval;
            *next_frame_at = Some(next);
            RedrawScheduleAction::RequestAndWaitUntil(next)
        }
        Some(deadline) if now >= deadline => {
            // 锁相推进（deadline + interval），自动吸收 OS 定时器亚毫秒唤醒抖动，杜绝逐帧累积掉速；
            // 若发生严重掉帧导致 deadline + interval 仍落后于 now，则重新对齐到 now + interval 防止连发追帧。
            let mut next = deadline + interval;
            if next <= now {
                next = now + interval;
            }
            *next_frame_at = Some(next);
            RedrawScheduleAction::RequestAndWaitUntil(next)
        }
        Some(deadline) => RedrawScheduleAction::WaitUntil(deadline),
    }
}

/// 连续高频输入事件（鼠标移动 / 滚轮 / 触控拖拽）是否允许立即发出重绘请求：
/// - 若当前处于静止唤醒（`next_frame_at == None`）或已到达下一锁相节拍（`now >= deadline`），立即放行保证零输入延迟；
/// - 若正处于活跃动画周期内且未到下一节拍，则交由 `about_to_wait` 按显示器刷新率统一节拍，杜绝 1000Hz 鼠标回报率冲破 60/100/165Hz 上限。
#[cfg(feature = "winit")]
#[inline]
pub(super) fn should_request_paced_input_redraw(
    uses_gpu_vsync: bool,
    redraw_queued: bool,
    next_frame_at: Option<Instant>,
    now: Instant,
) -> bool {
    if redraw_queued {
        return false;
    }
    if uses_gpu_vsync {
        return true;
    }
    match next_frame_at {
        None => true,
        Some(deadline) => now >= deadline,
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

/// 计算呈现间隔滚动样本的 `(P95, Max)`（毫秒）。
#[cfg(all(feature = "winit", any(feature = "gpu", feature = "frame-metrics", test)))]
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

/// 平台呈现间隔与实时 FPS 采样器（同时服务于 `VELOX_FRAME_TRACE=1` 日志与内置实时帧率 HUD）：
/// - 使用单调递增的 `presented_frames` 触发每 30 帧一次的汇总输出（避免样本满 120 后每帧排序写 stderr）；
/// - 仅在连续活跃动画帧之间记录 `intervals_ms`，不混入空闲停顿，也不丢弃 `>= 500ms` 的真实严重掉帧；
/// - 另记录最近一次交互/离散呈现间隔（`<= 250ms` 时用于实时估算跟手 FPS），以及最近一次非零 `surface.configure` 耗时。
#[cfg(feature = "winit")]
pub(super) struct FrameTraceStats {
    last_present_at: Option<Instant>,
    intervals_ms: Vec<f32>,
    #[cfg(any(feature = "frame-metrics", test))]
    last_gap_ms: f32,
    #[cfg(any(all(feature = "gpu", feature = "frame-metrics"), test))]
    pub(super) last_nonzero_configure_us: u32,
    pub(super) presented_frames: u64,
}

#[cfg(feature = "winit")]
impl FrameTraceStats {
    const MAX_SAMPLES: usize = 120;
    const LOG_EVERY_FRAMES: u64 = 30;

    #[inline]
    pub(super) fn new() -> Self {
        Self {
            last_present_at: None,
            intervals_ms: Vec::new(),
            #[cfg(any(feature = "frame-metrics", test))]
            last_gap_ms: 0.0,
            #[cfg(any(all(feature = "gpu", feature = "frame-metrics"), test))]
            last_nonzero_configure_us: 0,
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
        let raw_gap_ms = self
            .last_present_at
            .map(|prev| now.duration_since(prev).as_secs_f32() * 1000.0);
        #[cfg(any(feature = "frame-metrics", test))]
        if let Some(ms) = raw_gap_ms {
            if is_continuous_active_frame || ms <= 250.0 {
                self.last_gap_ms = ms;
            }
        }
        let gap_ms = if is_continuous_active_frame {
            raw_gap_ms.inspect(|&ms| {
                if self.intervals_ms.len() >= Self::MAX_SAMPLES {
                    self.intervals_ms.remove(0);
                }
                self.intervals_ms.push(ms);
            })
        } else {
            None
        };
        self.last_present_at = Some(now);
        let periodic = self.presented_frames % Self::LOG_EVERY_FRAMES == 0;
        (gap_ms, periodic)
    }

    /// 记录本帧 `surface.configure` 耗时（若非零则刷新最近峰值缓存，供 `frame-metrics` 快照导出）。
    #[cfg(any(all(feature = "gpu", feature = "frame-metrics"), test))]
    #[inline]
    pub(super) fn record_configure_us(&mut self, configure_us: u32) {
        if configure_us > 0 {
            self.last_nonzero_configure_us = configure_us;
        }
    }

    /// 返回最近呈现间隔（微秒）。
    #[cfg(any(feature = "frame-metrics", test))]
    #[inline]
    pub(super) fn last_gap_us(&self) -> u32 {
        (self.last_gap_ms * 1000.0).round().clamp(0.0, u32::MAX as f32) as u32
    }

    /// 基于最近最多 16 个连续活跃帧间隔（无连续样本时回退至最近有效交互间隔）计算平滑 FPS × 10。
    #[cfg(any(feature = "frame-metrics", test))]
    pub(super) fn smooth_fps_x10(&self) -> u16 {
        let avg_ms = if !self.intervals_ms.is_empty() {
            let n = self.intervals_ms.len();
            let start = n.saturating_sub(16);
            let slice = &self.intervals_ms[start..];
            let sum: f32 = slice.iter().copied().sum();
            sum / (slice.len() as f32)
        } else if self.last_gap_ms > 0.25 && self.last_gap_ms <= 250.0 {
            self.last_gap_ms
        } else {
            return 0;
        };
        if avg_ms <= 0.1 {
            return 0;
        }
        ((10_000.0 / avg_ms).round().clamp(1.0, 9_999.0)) as u16
    }

    #[cfg(any(feature = "gpu", feature = "frame-metrics", test))]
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
    fn test_animation_dt_fractional_accumulator_real_refresh_and_hitch_cap() {
        // 1. 60Hz 显示器（16_667 us）：动画首帧不再写死 8ms，而是按真实 60Hz 周期走 16ms 并保留 667us 余数
        let mut rem = 0u32;
        let period_60 = refresh_period_us_from_millihertz(Some(60_000));
        assert_eq!(period_60, 16_667);
        let f0 = advance_animation_dt_ms(4_000_000, period_60, false, false, &mut rem);
        let f1 = advance_animation_dt_ms(16_667, period_60, true, false, &mut rem);
        let f2 = advance_animation_dt_ms(16_667, period_60, true, false, &mut rem);
        assert_eq!((f0, f1, f2), (16, 17, 17));
        assert_eq!(f0 + f1 + f2, 50, "3 frames at 60Hz must sum to exact 50ms");

        // 2. 120Hz 显示器（8_333 us）：首帧自动匹配 8ms 并保留 333us 余数
        let period_120 = refresh_period_us_from_millihertz(Some(120_000));
        assert_eq!(period_120, 8_333);
        let h0 = advance_animation_dt_ms(4_000_000, period_120, false, false, &mut rem);
        assert_eq!(h0, 8);
        assert_eq!(rem, 333);

        // 3. 连续动画期间掉帧：单调推进并放宽至 100ms（匹配弹簧内部 4ms 子步进上限）
        rem = 0;
        assert_eq!(advance_animation_dt_ms(49_000, period_60, true, false, &mut rem), 49);
        assert_eq!(advance_animation_dt_ms(51_000, period_60, true, false, &mut rem), 51);
        assert_eq!(advance_animation_dt_ms(180_000, period_60, true, false, &mut rem), 100);
        assert_eq!(rem, 0);

        // 4. 从最小化/隐藏恢复首帧：重置为显示器单帧名义周期，不把后台挂起时长算进动画跳变
        assert_eq!(
            advance_animation_dt_ms(4_000_000, period_60, true, true, &mut rem),
            16
        );
    }

    #[test]
    fn test_active_redraw_schedule_uses_vsync_single_clock_and_phase_locked_pacing() {
        let t0 = Instant::now();
        let period_60 = DEFAULT_REFRESH_PERIOD_US;
        let interval = Duration::from_micros(period_60 as u64);

        // 1. GPU VSync 路径：已排队时不叠加任何 WaitUntil 定时器；未排队时立即请求重绘
        let mut next_vsync = Some(t0 + interval);
        assert_eq!(
            plan_active_redraw_schedule(true, true, &mut next_vsync, period_60, t0 + Duration::from_millis(2)),
            RedrawScheduleAction::AlreadyQueued
        );
        assert_eq!(
            plan_active_redraw_schedule(true, false, &mut next_vsync, period_60, t0 + Duration::from_millis(2)),
            RedrawScheduleAction::RequestImmediately
        );
        assert!(next_vsync.is_none());

        // 2. Mailbox / 软件渲染路径：静止唤醒首帧零延迟立即绘制，并锚定锁相网格
        let mut next_frame = None;
        let first = plan_active_redraw_schedule(false, false, &mut next_frame, period_60, t0);
        assert_eq!(first, RedrawScheduleAction::RequestAndWaitUntil(t0 + interval));
        assert_eq!(next_frame, Some(t0 + interval));

        // 3. 周期内高频输入不得冲破刷新率上限；未到截止时刻仅 WaitUntil
        assert!(!should_request_paced_input_redraw(
            false,
            false,
            next_frame,
            t0 + Duration::from_millis(5)
        ));
        let wait_mid = plan_active_redraw_schedule(
            false,
            false,
            &mut next_frame,
            period_60,
            t0 + Duration::from_millis(5),
        );
        assert_eq!(wait_mid, RedrawScheduleAction::WaitUntil(t0 + interval));

        // 4. 模拟 Windows 定时器晚醒 +1.2ms：锁相网格仍精确推进到 t0 + 2*interval，零累积掉速！
        let wake_late = t0 + interval + Duration::from_micros(1_200);
        assert!(should_request_paced_input_redraw(false, false, next_frame, wake_late));
        let second = plan_active_redraw_schedule(false, false, &mut next_frame, period_60, wake_late);
        assert_eq!(second, RedrawScheduleAction::RequestAndWaitUntil(t0 + interval * 2));
        assert_eq!(next_frame, Some(t0 + interval * 2));

        // 5. 模拟严重卡顿落后 > 2 周期：自动重对齐到 now + interval，避免连发追帧
        let stall = t0 + interval * 5;
        let after_stall = plan_active_redraw_schedule(false, false, &mut next_frame, period_60, stall);
        assert_eq!(after_stall, RedrawScheduleAction::RequestAndWaitUntil(stall + interval));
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

    #[test]
    fn test_frame_trace_stats_smooth_fps_and_configure_retention() {
        let mut stats = FrameTraceStats::new();
        let mut t = Instant::now();
        let _ = stats.record_present(t, false);
        assert_eq!(stats.smooth_fps_x10(), 0);

        // 单次交互帧间隔 20ms -> 50.0 FPS
        t += Duration::from_millis(20);
        let _ = stats.record_present(t, false);
        assert_eq!(stats.last_gap_us(), 20_000);
        assert_eq!(stats.smooth_fps_x10(), 500);

        // 连续 16 帧 120Hz (8.333ms) -> ~120.0 FPS
        for _ in 0..16 {
            t += Duration::from_micros(8_333);
            let _ = stats.record_present(t, true);
        }
        let fps = stats.smooth_fps_x10();
        assert!(
            (1195..=1205).contains(&fps),
            "expected ~120.0 FPS (1195..=1205), got {fps}"
        );

        // 记录非零 surface.configure 耗时后，后续 0us 帧应保留最近一次峰值
        stats.record_configure_us(18_400);
        stats.record_configure_us(0);
        assert_eq!(stats.last_nonzero_configure_us, 18_400);

        // 空脏区跳过呈现时调用 reset_chain()：随后 500ms 静默间隔绝不得污染连续帧率
        stats.reset_chain();
        t += Duration::from_millis(500);
        let (skipped_gap, _) = stats.record_present(t, true);
        assert!(
            skipped_gap.is_none(),
            "first present after empty-damage reset_chain must not record silent gap"
        );
        let fps_after_reset = stats.smooth_fps_x10();
        assert!(
            (1195..=1205).contains(&fps_after_reset),
            "FPS must remain ~120.0 after silent empty-damage skip, got {fps_after_reset}"
        );
    }

    #[test]
    fn test_compute_pacing_period_us_follows_monitor_refresh_and_override() {
        // 默认严格跟随当前显示器真实刷新率：60Hz -> 16667us, 100Hz -> 10000us, 165Hz -> 6061us
        assert_eq!(compute_pacing_period_us(16_667, true, None), 16_667);
        assert_eq!(compute_pacing_period_us(16_667, false, None), 16_667);
        assert_eq!(compute_pacing_period_us(10_000, true, None), 10_000);
        assert_eq!(compute_pacing_period_us(6_061, true, None), 6_061);
        assert_eq!(compute_pacing_period_us(6_061, false, None), 6_061);

        // 显式覆写目标帧率（例如 240 FPS = 4167us）优先生效
        assert_eq!(compute_pacing_period_us(16_667, true, Some(4_167)), 4_167);
    }
}
