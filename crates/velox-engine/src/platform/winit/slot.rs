//! 单个原生窗口槽位（`WinitWindowSlot`）：
//! 负责显示表面绑定（`softbuffer` / `wgpu` 热升舱）、脏区渲染呈现、分数 DPI 尺寸同步与 IME/光标/主题同步。

#[cfg(feature = "winit")]
use core::num::NonZeroU32;
#[cfg(all(feature = "winit", feature = "gpu"))]
use std::eprintln;
#[cfg(feature = "winit")]
use std::path::PathBuf;
#[cfg(all(feature = "winit", feature = "gpu"))]
use std::println;
#[cfg(feature = "winit")]
use std::string::String;
#[cfg(feature = "winit")]
use std::sync::Arc;
#[cfg(feature = "winit")]
use std::time::Duration;
#[cfg(feature = "winit")]
use std::time::Instant;
#[cfg(feature = "winit")]
use std::vec::Vec;

#[cfg(feature = "winit")]
use winit::dpi::{LogicalPosition, LogicalSize};
#[cfg(feature = "winit")]
use winit::window::{CursorIcon, Theme as WinitTheme, Window};

#[cfg(feature = "winit")]
use super::super::shm_driver::{SoftwareSurfaceDriver, WlSurface};
#[cfg(all(feature = "winit", feature = "gpu"))]
use super::policy::frame_trace_enabled;
#[cfg(feature = "winit")]
use super::policy::{
    compute_pacing_period_us, infer_scene_bg, is_color_dark, refresh_period_us_from_millihertz,
    target_fps_override_period_us, to_winit_cursor, FrameTraceStats,
};
#[cfg(feature = "winit")]
use crate::app::AppWindowId;
#[cfg(feature = "winit")]
use crate::prelude::*;

#[cfg(feature = "winit")]
pub(super) struct WinitWindowSlot {
    pub(super) app_id: AppWindowId,
    pub(super) title: String,
    pub(super) logical_w: usize,
    pub(super) logical_h: usize,
    pub(super) phys_w: usize,
    pub(super) phys_h: usize,
    /// 最近一次已应用至渲染器/视口的 DPI 缩放倍率。
    pub(super) scale_factor: f32,
    /// 用于实时换算指针/触控物理坐标的输入 DPI 缩放倍率（在 `ScaleFactorChanged` 到达时立即生效，
    /// 避免尺寸/交换链重配推迟至 `RedrawRequested` 期间产生标题栏命中偏移）。
    pub(super) input_scale_factor: f32,
    pub(super) dpi_scale_explicit: bool,
    pub(super) core: VeloxEngine,
    pub(super) scroll_list_id: Option<u32>,
    pub(super) driver: SoftwareSurfaceDriver,
    pub(super) wl_surface: WlSurface,
    #[cfg(feature = "gpu")]
    pub(super) gpu_surface: Option<crate::renderers::wgpu::WgpuWindowRenderer>,
    #[cfg(feature = "gpu")]
    pub(super) pending_gpu_damage: Vec<Region>,
    #[cfg(feature = "gpu")]
    pub(super) pending_gpu_full_repaint: bool,
    #[cfg(feature = "gpu")]
    pub(super) gpu_present_retry_streak: u8,
    #[cfg(feature = "gpu")]
    pub(super) gpu_retry_not_before: Option<Instant>,
    #[cfg(feature = "gpu")]
    pub(super) window_occluded: bool,
    #[cfg(feature = "gpu")]
    pub(super) hidden_since: Option<Instant>,
    #[cfg(feature = "gpu")]
    pub(super) gpu_memory_trimmed: bool,
    pub(super) surface: Option<softbuffer::Surface<Arc<Window>, Arc<Window>>>,
    /// 上一帧通过 `softbuffer` 提交给合成器的物理像素脏区（供双缓冲 `buffer.age() == 2` 增量拷贝复用）。
    pub(super) prev_sw_damage: Vec<softbuffer::Rect>,
    /// 上一帧软件呈现是否为全屏提交（首次/缩放后强制刷新，防止 `age == 2` 时漏拷）。
    pub(super) prev_sw_full_present: bool,
    /// 高频触控板/滚轮 `PixelDelta` 垂直亚像素余数累加器（逻辑像素）。
    pub(super) scroll_px_accum_y: f32,
    pub(super) window: Arc<Window>,
    pub(super) window_shown: bool,
    pub(super) window_focused: bool,
    pub(super) last_focus_lost_at: Option<Instant>,
    pub(super) force_present_once: bool,
    pub(super) last_window_theme_dark: Option<bool>,
    pub(super) cursor_pos: (i16, i16),
    pub(super) mouse_down: bool,
    pub(super) last_tick: Instant,
    /// 锁相帧率起搏的下一帧截止时刻（避免 Windows 高精度定时器 ~0.8ms 唤醒抖动逐帧累积掉速，
    /// 同时约束高频鼠标移动/滚轮不冲破当前显示器刷新率上限；进入静止休眠时清空以保证唤醒首帧零延迟）。
    pub(super) next_frame_at: Option<Instant>,
    /// 亚毫秒帧间隔微秒余数累加器（0..1000），消除 `as_millis()` 截断导致的 60Hz 时钟漂移与抖动。
    pub(super) dt_remainder_us: u32,
    /// 当前显示器真实刷新周期（微秒，默认 60Hz = 16_667us），跨屏拖动时动态刷新。
    pub(super) refresh_period_us: u32,
    /// 是否已向 OS 提交尚未消费的 `RedrawRequested`，避免重复入队与与 VSync 争拍。
    pub(super) redraw_queued: bool,
    pub(super) was_animating: bool,
    pub(super) resumed_from_hidden: bool,
    /// 同轮事件批中合并后的待应用尺寸/缩放，推迟到 `RedrawRequested` 绘制前一次性应用。
    pub(super) pending_resize: Option<(u32, u32, Option<f64>)>,
    /// 仅在 `VELOX_FRAME_TRACE=1` 或 `frame-metrics` 时记录的连续活跃帧呈现间隔统计。
    pub(super) frame_trace: FrameTraceStats,
    /// `frame-metrics` 活跃动画期间向应用层观察者节流推送快照的上次时间戳（避免每帧重复唤醒 HUD）。
    #[cfg(feature = "frame-metrics")]
    pub(super) last_perf_notify_at: Option<Instant>,
    pub(super) last_ime_area: Option<Region>,
    pub(super) last_cursor: CursorShape,
    /// 同次 OS 拖放事件批次中缓冲的多文件路径（在 `RedrawRequested` / `about_to_wait` 合并为单次 `FileDropEvent` 派发）。
    pub(super) pending_dropped_files: Vec<PathBuf>,
    pub(super) pending_drop_pos: (i16, i16),
    /// 是否启用操作系统原生标题栏（`false` 时启用客户端自定义标题栏 CSD 拖拽/双击最大化/八向边缘缩放）。
    pub(super) decorations: bool,
    pub(super) csd_titlebar_height: i16,
    pub(super) csd_resize_cursor: Option<CursorIcon>,
    pub(super) last_titlebar_press: Option<(Instant, i16, i16)>,
    pub(super) pending_titlebar_rclick: bool,
}


#[cfg(feature = "winit")]
impl WinitWindowSlot {
    /// 统一请求下一次重绘并标记排队状态。
    #[inline]
    pub(super) fn request_redraw(&mut self) {
        self.redraw_queued = true;
        self.window.request_redraw();
    }

    /// 面向高频连续输入（`CursorMoved` / `MouseWheel` / `Touch::Moved`）的节拍对齐重绘请求：
    /// 静止首帧或已到锁相节拍时立即重绘（零延迟），动画节拍期内则交由 `about_to_wait` 严格按显示器刷新率合并提交。
    #[inline]
    pub(super) fn request_redraw_paced(&mut self) {
        let now = Instant::now();
        if super::policy::should_request_paced_input_redraw(
            self.uses_gpu_vsync(),
            self.redraw_queued,
            self.next_frame_at,
            now,
        ) {
            if !self.uses_gpu_vsync() {
                let interval = Duration::from_micros(self.target_pacing_period_us() as u64);
                self.next_frame_at = Some(match self.next_frame_at {
                    Some(prev) if prev + interval > now => prev + interval,
                    _ => now + interval,
                });
            }
            self.request_redraw();
        }
    }

    /// 当前窗口是否已绑定依赖硬件阻塞 VSync（`Fifo` / `AutoVsync`）节拍的 GPU Swapchain。
    #[inline]
    pub(super) fn uses_gpu_vsync(&self) -> bool {
        #[cfg(feature = "gpu")]
        {
            self.gpu_surface
                .as_ref()
                .is_some_and(|s| s.uses_vsync_blocking_present())
        }
        #[cfg(not(feature = "gpu"))]
        {
            false
        }
    }

    /// 当前窗口是否处于 GPU 非阻塞三缓冲（`Mailbox` / `Immediate`）高刷呈现路径。
    #[inline]
    pub(super) fn uses_gpu_mailbox(&self) -> bool {
        #[cfg(feature = "gpu")]
        {
            self.gpu_surface
                .as_ref()
                .is_some_and(|s| !s.uses_vsync_blocking_present())
        }
        #[cfg(not(feature = "gpu"))]
        {
            false
        }
    }

    /// 返回当前窗口活跃动画的目标帧节拍周期（微秒）。
    #[inline]
    pub(super) fn target_pacing_period_us(&self) -> u32 {
        compute_pacing_period_us(
            self.refresh_period_us,
            self.uses_gpu_mailbox(),
            target_fps_override_period_us(),
        )
    }

    /// 刷新当前所在显示器的真实刷新周期（微秒）；跨屏切换刷新率时立即重置锁相节拍与帧统计链。
    #[inline]
    pub(super) fn refresh_monitor_period(&mut self) {
        let mhz = self
            .window
            .current_monitor()
            .and_then(|m| m.refresh_rate_millihertz());
        let next_period = refresh_period_us_from_millihertz(mhz);
        if next_period != self.refresh_period_us {
            self.refresh_period_us = next_period;
            self.next_frame_at = None;
            self.frame_trace.reset_chain();
        }
    }

    /// 初始化 `softbuffer` 软件呈现表面（仅耗时 ~5ms，用于首屏秒开或无 GPU 回退）。
    pub(super) fn attach_softbuffer_surface(&mut self) {
        self.driver.resize(self.phys_w.max(1), self.phys_h.max(1));
        if let Ok(ctx) = softbuffer::Context::new(self.window.clone()) {
            if let Ok(mut surf) = softbuffer::Surface::new(&ctx, self.window.clone()) {
                if let (Some(nw), Some(nh)) = (
                    NonZeroU32::new(self.phys_w.max(1) as u32),
                    NonZeroU32::new(self.phys_h.max(1) as u32),
                ) {
                    let _ = surf.resize(nw, nh);
                }
                self.surface = Some(surf);
                self.prev_sw_damage.clear();
                self.prev_sw_full_present = true;
            }
        }
    }

    /// 将当前窗口热升舱绑定到共享的 [`PreparedWgpuContext`]，并释放临时软件双缓冲内存。
    #[cfg(feature = "gpu")]
    pub(super) fn try_promote_to_gpu(
        &mut self,
        shared_gpu: &mut Option<crate::renderers::wgpu::PreparedWgpuContext>,
    ) {
        if self.gpu_surface.is_some()
            || !self.driver.backend().is_gpu()
            || self.phys_w == 0
            || self.phys_h == 0
        {
            return;
        }
        let Some(prepared) = shared_gpu.as_mut() else {
            return;
        };

        self.refresh_monitor_period();
        let actual_size = self.window.inner_size();
        if actual_size.width == 0 || actual_size.height == 0 {
            return;
        }
        let actual_scale = self.window.scale_factor();
        self.sync_window_dimensions(actual_size.width, actual_size.height, Some(actual_scale));
        self.core.ensure_frame_ops_ready();

        // 先释放 GDI/softbuffer 句柄再绑定 DXGI/Vulkan/Metal Swapchain
        self.surface = None;

        if let Some(mut gpu_surf) = prepared.create_window_renderer(
            self.window.clone(),
            self.phys_w.max(1) as u32,
            self.phys_h.max(1) as u32,
        ) {
            let viewport = self.core.viewport_region();
            let ops = self.core.cached_draw_ops();
            let sf = self.core.scale_factor();
            let scene_bg = infer_scene_bg(ops, self.core.theme().background);
            if !ops.is_empty() && gpu_surf.render_scaled_with_clear(ops, viewport, sf, scene_bg) {
                gpu_surf.flush_and_wait();
                self.force_present_once = false;
                self.last_tick = Instant::now();
            }

            println!(
                "[Velox Winit + wgpu Backend] 窗口 #{} 硬件加速已就绪 ({} / {} / {:?} / {}, scale={:.2}x, 逻辑 {}x{}, 物理 HiDPI {}x{})",
                self.app_id.0,
                gpu_surf.adapter_name(),
                gpu_surf.backend_name(),
                gpu_surf.present_mode(),
                if gpu_surf.lcd_subpixel_enabled() {
                    "ClearType-LCD"
                } else {
                    "Grayscale-AA"
                },
                self.scale_factor,
                self.logical_w,
                self.logical_h,
                self.phys_w,
                self.phys_h
            );
            self.gpu_surface = Some(gpu_surf);
            self.core.set_scroll_blit_enabled(true);
            self.driver.resize(1, 1);
            self.wl_surface = WlSurface::new();
        self.prev_sw_damage.clear();
        self.prev_sw_full_present = true;
        } else {
            self.attach_softbuffer_surface();
            self.force_present_once = true;
            self.request_redraw();
        }
    }

    /// 合并并派发同批次拖入窗口的所有 OS 文件路径。
    pub(super) fn flush_pending_file_drops(&mut self) -> bool {
        if self.pending_dropped_files.is_empty() {
            return false;
        }
        let paths = core::mem::take(&mut self.pending_dropped_files);
        let (x, y) = self.pending_drop_pos;
        let _ = self.core.dispatch_file_drop(paths, x, y);
        self.request_redraw();
        true
    }

    /// 根据当前场景背景亮度同步操作系统窗口原生标题栏明暗主题（Windows 11 / macOS）。
    pub(super) fn sync_window_theme(&mut self, bg: Color) {
        let dark = is_color_dark(bg);
        if self.last_window_theme_dark != Some(dark) {
            self.last_window_theme_dark = Some(dark);
            self.window.set_theme(Some(if dark {
                WinitTheme::Dark
            } else {
                WinitTheme::Light
            }));
        }
    }

    /// 渲染并提交当前帧至 GPU Swapchain 或 `softbuffer`（被首帧隐身预渲染与 `RedrawRequested` 共用）。
    pub(super) fn render_and_present_frame(
        &mut self,
        dt_ms: u16,
        #[allow(unused_variables)] wait_gpu_sync: bool,
        force_present: bool,
        #[allow(unused_variables)] is_continuous_active_frame: bool,
    ) -> bool {
        #[cfg(feature = "gpu")]
        if let Some(gpu_surf) = &mut self.gpu_surface {
            let trace = frame_trace_enabled();
            let viewport = self.core.viewport_region();
            let had_prior_damage =
                !self.pending_gpu_damage.is_empty() || self.pending_gpu_full_repaint;
            let t_step = Instant::now();
            let curr_damage: Vec<Region> = self.core.step_frame_dt(dt_ms.max(1)).to_vec();
            let step_us = t_step.elapsed().as_micros().min(u32::MAX as u128) as u64;
            for r in curr_damage {
                let clipped = r.intersect(viewport);
                if clipped.is_empty() {
                    continue;
                }
                if !self.pending_gpu_full_repaint {
                    if self.pending_gpu_damage.len() >= 8 {
                        self.pending_gpu_full_repaint = true;
                        self.pending_gpu_damage.clear();
                    } else {
                        self.pending_gpu_damage.push(clipped);
                    }
                }
            }
            if force_present || !self.window_shown {
                self.pending_gpu_full_repaint = true;
            }
            if self.pending_gpu_damage.is_empty() && !self.pending_gpu_full_repaint {
                // 空脏区跳过呈现（如光标闪烁等待期或低速整数平台期）：重置连续呈现间隔链，
                // 避免下一次真实变化时将整段静默等待时间误记为单帧严重掉帧。
                self.frame_trace.reset_chain();
                self.sync_ime_cursor_area();
                self.sync_cursor_shape();
                return false;
            }
            // 若处于交换链瞬态失败的退避窗口期内：动画与引擎脏区已推进并累积，
            // 但推迟本次交换链纹理获取直至退避截止时刻，避免活跃动画绕过退避反复撞击异常表面。
            if let Some(retry_at) = self.gpu_retry_not_before {
                if Instant::now() < retry_at {
                    self.sync_ime_cursor_area();
                    self.sync_cursor_shape();
                    return false;
                }
                self.gpu_retry_not_before = None;
            }
            let ops = self.core.cached_draw_ops();
            let sf = self.core.scale_factor();
            let scene_bg = infer_scene_bg(ops, self.core.theme().background);
            let full_vp = [viewport];
            let submit_damage: &[Region] = if self.pending_gpu_full_repaint {
                &full_vp
            } else {
                self.pending_gpu_damage.as_slice()
            };
            let scroll_plan = if !had_prior_damage && !self.pending_gpu_full_repaint {
                self.core.last_scroll_blit()
            } else {
                None
            };
            let t_gpu = Instant::now();
            let outcome = gpu_surf.render_cached_ops_dirty_scroll_status(
                ops,
                viewport,
                sf,
                scene_bg,
                submit_damage,
                scroll_plan,
            );
            let gpu_total_us = t_gpu.elapsed().as_micros().min(u32::MAX as u128) as u64;
            let configure_us = gpu_surf.take_last_configure_us();
            let acquire_us = gpu_surf.last_acquire_us();
            let partial = gpu_surf.last_frame_used_partial_repaint();
            let presented = match outcome {
                crate::renderers::wgpu::SurfacePresentOutcome::Presented => {
                    if wait_gpu_sync {
                        gpu_surf.flush_and_wait();
                    }
                    self.wl_surface.committed_damage = submit_damage.to_vec();
                    self.wl_surface.commit();
                    self.pending_gpu_damage.clear();
                    self.pending_gpu_full_repaint = false;
                    self.gpu_present_retry_streak = 0;
                    self.gpu_retry_not_before = None;
                    self.window_occluded = false;
                    self.hidden_since = None;
                    self.gpu_memory_trimmed = false;
                    #[cfg(feature = "frame-metrics")]
                    self.frame_trace
                        .record_configure_us(configure_us.min(u32::MAX as u64) as u32);
                    let (gap_ms, periodic) = self
                        .frame_trace
                        .record_present(Instant::now(), is_continuous_active_frame);
                    let need_p95 = cfg!(feature = "frame-metrics") || trace;
                    let (p95, max_gap) = if need_p95 {
                        self.frame_trace.p95_max()
                    } else {
                        (0.0, 0.0)
                    };
                    #[cfg(feature = "frame-metrics")]
                    {
                        let refresh_hz = ((1_000_000u32 + self.refresh_period_us / 2)
                            / self.refresh_period_us.max(2_000))
                        .clamp(30, 500) as u16;
                        self.core.set_frame_perf(crate::devtools::FramePerfSnapshot {
                            fps_x10: self.frame_trace.smooth_fps_x10(),
                            refresh_hz,
                            present_gap_us: self.frame_trace.last_gap_us(),
                            p95_gap_us: (p95 * 1000.0).round().clamp(0.0, u32::MAX as f32) as u32,
                            max_gap_us: (max_gap * 1000.0).round().clamp(0.0, u32::MAX as f32)
                                as u32,
                            step_us: step_us.min(u32::MAX as u64) as u32,
                            gpu_us: gpu_total_us.min(u32::MAX as u64) as u32,
                            acquire_us: acquire_us.min(u32::MAX as u64) as u32,
                            configure_us: configure_us.min(u32::MAX as u64) as u32,
                            last_configure_us: self.frame_trace.last_nonzero_configure_us,
                            presented_frames: self
                                .frame_trace
                                .presented_frames
                                .min(u32::MAX as u64) as u32,
                            frame_path: 0,
                            partial_repaint: partial,
                            is_gpu_backend: true,
                        });
                    }
                    if trace {
                        let total_ms = (configure_us + step_us + gpu_total_us) as f32 / 1000.0;
                        if configure_us > 0 || total_ms >= 8.0 || periodic {
                            eprintln!(
                                "[Velox FrameTrace] win=#{} frame=#{} dt={}ms partial={} | configure={:.2}ms step_frame={:.2}ms acquire={:.2}ms gpu_total={:.2}ms | gap={:.2}ms (active_P95={:.2}ms max={:.2}ms)",
                                self.app_id.0,
                                self.frame_trace.presented_frames,
                                dt_ms,
                                partial,
                                configure_us as f32 / 1000.0,
                                step_us as f32 / 1000.0,
                                acquire_us as f32 / 1000.0,
                                gpu_total_us as f32 / 1000.0,
                                gap_ms.unwrap_or(0.0),
                                p95,
                                max_gap
                            );
                        }
                    }
                    true
                }
                crate::renderers::wgpu::SurfacePresentOutcome::Occluded => {
                    self.pending_gpu_full_repaint = true;
                    self.window_occluded = true;
                    self.hidden_since.get_or_insert_with(Instant::now);
                    self.resumed_from_hidden = true;
                    self.frame_trace.reset_chain();
                    self.gpu_present_retry_streak = 0;
                    self.gpu_retry_not_before = None;
                    gpu_surf.invalidate_persistent_target();
                    false
                }
                crate::renderers::wgpu::SurfacePresentOutcome::RetryableFailure => {
                    self.pending_gpu_full_repaint = true;
                    gpu_surf.invalidate_persistent_target();
                    let streak = self.gpu_present_retry_streak.saturating_add(1);
                    self.gpu_present_retry_streak = streak;
                    if streak <= 2 {
                        self.gpu_retry_not_before = None;
                        self.request_redraw();
                    } else {
                        let backoff_ms = match streak {
                            3 => 50,
                            4 => 100,
                            5 => 250,
                            _ => 500,
                        };
                        self.gpu_retry_not_before =
                            Some(Instant::now() + Duration::from_millis(backoff_ms));
                    }
                    false
                }
            };
            self.sync_window_theme(scene_bg);
            self.sync_ime_cursor_area();
            self.sync_cursor_shape();
            return presented;
        }

        if let Some(old_id) = self.wl_surface.attached_buffer_id {
            self.driver.release_buffer(old_id);
        }
        #[cfg(feature = "frame-metrics")]
        let t_sw_step = Instant::now();
        let updated =
            self.driver
                .flush_frame_dt(&mut self.core, &mut self.wl_surface, dt_ms.max(1));
        #[cfg(feature = "frame-metrics")]
        let sw_step_us = t_sw_step.elapsed().as_micros().min(u32::MAX as u128) as u32;
        let scene_bg = infer_scene_bg(self.core.cached_draw_ops(), self.core.theme().background);
        self.sync_window_theme(scene_bg);
        self.sync_ime_cursor_area();
        self.sync_cursor_shape();

        if let Some(surf) = &mut self.surface {
            #[cfg(feature = "frame-metrics")]
            let t_sw_present = Instant::now();
            if let Ok(mut buffer) = surf.buffer_mut() {
                let dst_stride = buffer.width().get() as usize;
                let dst_h = buffer.height().get() as usize;
                let src_stride = self.driver.width();
                let src_h = self.driver.height();
                let age = buffer.age();
                if (!updated
                    && !force_present
                    && age > 0
                    && src_stride == dst_stride
                    && src_h == dst_h)
                    || self.driver.front_pixels().is_empty()
                {
                    self.frame_trace.reset_chain();
                    return false;
                }
                let src_u32: &[u32] = unsafe {
                    core::slice::from_raw_parts(
                        self.driver.front_pixels().as_ptr() as *const u32,
                        self.driver.front_pixels().len(),
                    )
                };

                let damage_rects: Vec<softbuffer::Rect> = self
                    .wl_surface
                    .committed_damage
                    .iter()
                    .filter_map(|r| {
                        let sf = self.scale_factor;
                        let x = (((r.x.max(0) as f32) * sf).floor() as u32).min(dst_stride as u32);
                        let y = (((r.y.max(0) as f32) * sf).floor() as u32).min(dst_h as u32);
                        let x1 =
                            (((r.right().max(0) as f32) * sf).ceil() as u32).min(dst_stride as u32);
                        let y1 =
                            (((r.bottom().max(0) as f32) * sf).ceil() as u32).min(dst_h as u32);
                        let w = NonZeroU32::new(x1.saturating_sub(x))?;
                        let h = NonZeroU32::new(y1.saturating_sub(y))?;
                        Some(softbuffer::Rect {
                            x,
                            y,
                            width: w,
                            height: h,
                        })
                    })
                    .collect();

                let copy_damage_rects = |buf: &mut [u32], rects: &[softbuffer::Rect]| {
                    for rect in rects {
                        let rx = rect.x as usize;
                        let ry = rect.y as usize;
                        let rw = rect.width.get() as usize;
                        let rh = rect.height.get() as usize;
                        for row in ry..ry.saturating_add(rh) {
                            let start = row.saturating_mul(dst_stride).saturating_add(rx);
                            let end = start.saturating_add(rw);
                            if end <= buf.len() && end <= src_u32.len() {
                                buf[start..end].copy_from_slice(&src_u32[start..end]);
                            }
                        }
                    }
                };

                let can_present_damage = !force_present
                    && updated
                    && !damage_rects.is_empty()
                    && src_stride == dst_stride
                    && src_h == dst_h;

                #[cfg_attr(not(feature = "frame-metrics"), allow(unused_variables))]
                let copied_partial = if can_present_damage && age == 1 {
                    copy_damage_rects(&mut buffer, &damage_rects);
                    true
                } else if can_present_damage
                    && age == 2
                    && !self.prev_sw_full_present
                    && !self.prev_sw_damage.is_empty()
                {
                    // 双缓冲复用两帧前的旧缓冲：补齐上一帧变化区域 + 本帧变化区域即可与最新前缓冲完全一致，
                    // 彻底省去 1280x800 整屏 memcpy。
                    copy_damage_rects(&mut buffer, &self.prev_sw_damage);
                    copy_damage_rects(&mut buffer, &damage_rects);
                    true
                } else {
                    if src_stride == dst_stride {
                        let len = buffer.len().min(src_u32.len());
                        buffer[..len].copy_from_slice(&src_u32[..len]);
                    } else {
                        let copy_w = src_stride.min(dst_stride);
                        let copy_h = src_h.min(dst_h);
                        for row in 0..copy_h {
                            let s0 = row.saturating_mul(src_stride);
                            let d0 = row.saturating_mul(dst_stride);
                            let s1 = s0.saturating_add(copy_w).min(src_u32.len());
                            let d1 = d0.saturating_add(copy_w).min(buffer.len());
                            let n = s1.saturating_sub(s0).min(d1.saturating_sub(d0));
                            if n > 0 {
                                buffer[d0..d0 + n].copy_from_slice(&src_u32[s0..s0 + n]);
                            }
                        }
                    }
                    false
                };

                if can_present_damage {
                    let _ = buffer.present_with_damage(&damage_rects);
                    self.prev_sw_damage = damage_rects;
                    self.prev_sw_full_present = false;
                } else {
                    let _ = buffer.present();
                    self.prev_sw_damage.clear();
                    self.prev_sw_full_present = true;
                }
                let _ = self
                    .frame_trace
                    .record_present(Instant::now(), is_continuous_active_frame);
                #[cfg(feature = "frame-metrics")]
                {
                    let sw_present_us =
                        t_sw_present.elapsed().as_micros().min(u32::MAX as u128) as u32;
                    let (p95, max_gap) = self.frame_trace.p95_max();
                    let refresh_hz = ((1_000_000u32 + self.refresh_period_us / 2)
                        / self.refresh_period_us.max(2_000))
                    .clamp(30, 500) as u16;
                    self.core.set_frame_perf(crate::devtools::FramePerfSnapshot {
                        fps_x10: self.frame_trace.smooth_fps_x10(),
                        refresh_hz,
                        present_gap_us: self.frame_trace.last_gap_us(),
                        p95_gap_us: (p95 * 1000.0).round().clamp(0.0, u32::MAX as f32) as u32,
                        max_gap_us: (max_gap * 1000.0).round().clamp(0.0, u32::MAX as f32) as u32,
                        step_us: sw_step_us,
                        gpu_us: sw_present_us,
                        acquire_us: 0,
                        configure_us: 0,
                        last_configure_us: 0,
                        presented_frames: self
                            .frame_trace
                            .presented_frames
                            .min(u32::MAX as u64) as u32,
                        frame_path: 0,
                        partial_repaint: copied_partial,
                        is_gpu_backend: false,
                    });
                }
                return true;
            }
        }
        false
    }


    pub(super) fn sync_cursor_shape(&mut self) {
        if let Some(resize_icon) = self.csd_resize_cursor {
            self.window.set_cursor(resize_icon);
            return;
        }
        let next = self.core.cursor_shape();
        if next != self.last_cursor {
            self.last_cursor = next;
            self.window.set_cursor(to_winit_cursor(next));
        }
    }

    pub(super) fn sync_ime_cursor_area(&mut self) {
        let area = self.core.ime_cursor_bounds();
        if area != self.last_ime_area {
            self.last_ime_area = area;
            if let Some(r) = area {
                self.window.set_ime_cursor_area(
                    LogicalPosition::new(r.x.max(0) as f64, r.y.max(0) as f64),
                    LogicalSize::new(
                        r.w.max(2) as f64,
                        r.h.saturating_add(4).max(16) as f64,
                    ),
                );
            }
        }
    }

    pub(super) fn sync_window_dimensions(&mut self, phys_w: u32, phys_h: u32, os_scale_factor: Option<f64>) {
        if phys_w == 0 || phys_h == 0 {
            return;
        }
        self.refresh_monitor_period();
        let new_scale = if !self.dpi_scale_explicit {
            os_scale_factor
                .map(|sf| (sf as f32).clamp(0.5, 4.0))
                .unwrap_or(self.scale_factor)
        } else {
            self.scale_factor
        };
        let new_phys_w = phys_w as usize;
        let new_phys_h = phys_h as usize;
        let new_logical_w = ((new_phys_w as f32) / new_scale)
            .ceil()
            .clamp(1.0, i16::MAX as f32) as usize;
        let new_logical_h = ((new_phys_h as f32) / new_scale)
            .ceil()
            .clamp(1.0, i16::MAX as f32) as usize;

        let scale_changed = (new_scale - self.scale_factor).abs() >= 0.001;
        self.input_scale_factor = new_scale;
        if new_phys_w == self.phys_w
            && new_phys_h == self.phys_h
            && !scale_changed
            && new_logical_w == self.logical_w
            && new_logical_h == self.logical_h
        {
            return;
        }

        self.scale_factor = new_scale;
        self.phys_w = new_phys_w;
        self.phys_h = new_phys_h;
        self.logical_w = new_logical_w;
        self.logical_h = new_logical_h;

        self.core.set_scale_factor(self.scale_factor);
        self.core
            .resize(self.logical_w as i16, self.logical_h as i16);
        let use_sw_driver = {
            #[cfg(feature = "gpu")]
            {
                self.gpu_surface.is_none() && !self.driver.backend().is_gpu()
            }
            #[cfg(not(feature = "gpu"))]
            {
                true
            }
        };
        if use_sw_driver || self.surface.is_some() {
            self.driver.resize(self.phys_w, self.phys_h);
        }
        self.wl_surface = WlSurface::new();
        self.prev_sw_damage.clear();
        self.prev_sw_full_present = true;

        #[cfg(feature = "gpu")]
        {
            // 窗口尺寸或跨屏 DPI 变更后清空旧坐标系下的待提交脏区，强制下一帧按 NewBuffer 语义重建持久目标
            self.pending_gpu_damage.clear();
            self.pending_gpu_full_repaint = true;
            if let Some(gpu_surf) = &mut self.gpu_surface {
                gpu_surf.resize(self.phys_w as u32, self.phys_h as u32);
                if scale_changed {
                    gpu_surf.invalidate_persistent_target();
                }
            }
        }
        if let Some(surf) = &mut self.surface {
            if let (Some(nw), Some(nh)) = (
                NonZeroU32::new(self.phys_w as u32),
                NonZeroU32::new(self.phys_h as u32),
            ) {
                let _ = surf.resize(nw, nh);
            }
        }
    }

}
