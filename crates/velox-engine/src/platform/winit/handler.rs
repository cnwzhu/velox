//! `winit` 多窗口原生应用宿主（`WinitAppHandler`）：
//! 负责 OS 原生窗口生命周期、跨窗口指令消费、共享 `wgpu::Device` 分配、系统托盘集成与全窗口 0% CPU 休眠调度。

#[cfg(feature = "winit")]
use std::collections::HashMap;
#[cfg(feature = "winit")]
use std::eprintln;
#[cfg(feature = "winit")]
use std::println;
#[cfg(feature = "winit")]
use std::sync::Arc;
#[cfg(all(feature = "winit", feature = "gpu"))]
use std::time::Duration;
#[cfg(feature = "winit")]
use std::time::Instant;
#[cfg(feature = "winit")]
use std::vec::Vec;

#[cfg(feature = "winit")]
use winit::application::ApplicationHandler;
#[cfg(feature = "winit")]
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalSize};
#[cfg(feature = "winit")]
use winit::event::WindowEvent;
#[cfg(feature = "winit")]
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
#[cfg(feature = "winit")]
use winit::window::{ImePurpose, Theme as WinitTheme, Window, WindowId};
#[cfg(all(feature = "winit", target_os = "windows"))]
use winit::platform::windows::{CornerPreference, WindowAttributesExtWindows};

#[cfg(feature = "winit")]
use super::super::shm_driver::{SoftwareSurfaceDriver, WlSurface};
#[cfg(feature = "winit")]
use super::super::DesktopRenderBackend;
#[cfg(feature = "winit")]
pub(super) use super::policy::WinitUserEvent;
#[cfg(all(feature = "winit", feature = "gpu"))]
use super::policy::{should_trim_hidden_gpu_memory, HIDDEN_TRIM_GRACE};
#[cfg(feature = "winit")]
use super::policy::{
    is_color_dark, plan_active_redraw_schedule, refresh_period_us_from_millihertz,
    should_defer_window_visible, should_reveal_on_tray_toggle, FrameTraceStats,
    RedrawScheduleAction,
};
#[cfg(feature = "winit")]
use super::slot::WinitWindowSlot;
#[cfg(feature = "winit")]
use crate::app::{AppWindowId, BuiltWindow, WindowCommand, WindowCommandQueue};
#[cfg(feature = "winit")]
use crate::prelude::*;

#[cfg(all(feature = "winit", target_os = "windows"))]
mod win_timer {
    #[link(name = "winmm")]
    unsafe extern "system" {
        fn timeBeginPeriod(u_period: u32) -> u32;
        fn timeEndPeriod(u_period: u32) -> u32;
    }

    /// 作用域 Windows 1ms 系统时钟精度守卫：
    /// 仅在至少存在一个活跃动画窗口（`ControlFlow::WaitUntil` 高刷起搏）时启用 `timeBeginPeriod(1)`，
    /// 消除 Windows 默认 15.6ms 粗粒度定时器导致 120Hz/165Hz 动画唤醒抖动；
    /// 全部窗口回归静止（`ControlFlow::Wait`）或退出时立即 `timeEndPeriod(1)` 还原 OS 节能态。
    pub(super) struct HighResTimerGuard {
        active: bool,
    }

    impl HighResTimerGuard {
        #[inline]
        pub(super) const fn new() -> Self {
            Self { active: false }
        }

        #[inline]
        pub(super) fn set_active(&mut self, enable: bool) {
            if self.active == enable {
                return;
            }
            unsafe {
                if enable {
                    let _ = timeBeginPeriod(1);
                } else {
                    let _ = timeEndPeriod(1);
                }
            }
            self.active = enable;
        }
    }

    impl Drop for HighResTimerGuard {
        fn drop(&mut self) {
            self.set_active(false);
        }
    }
}

#[cfg(feature = "winit")]
pub(super) struct WinitAppHandler {
    slots: HashMap<WindowId, WinitWindowSlot>,
    app_id_to_winit: HashMap<AppWindowId, WindowId>,
    primary_window_id: Option<AppWindowId>,
    pending_spawn: Vec<BuiltWindow>,
    window_cmds: WindowCommandQueue,
    event_loop_proxy: EventLoopProxy<WinitUserEvent>,
    tray_options: Option<crate::tray::TrayOptions>,
    tray_handler: Option<crate::tray::TrayEventHandler>,
    tray_controller: Option<super::tray::NativeTrayController>,
    #[cfg(feature = "gpu")]
    shared_gpu: Option<crate::renderers::wgpu::PreparedWgpuContext>,
    #[cfg(feature = "gpu")]
    gpu_warmup_in_flight: bool,
    #[cfg(target_os = "windows")]
    win_high_res_timer: win_timer::HighResTimerGuard,
}

#[cfg(feature = "winit")]
impl WinitAppHandler {
    pub(super) fn new(
        initial_windows: Vec<BuiltWindow>,
        window_cmds: WindowCommandQueue,
        event_loop_proxy: EventLoopProxy<WinitUserEvent>,
        tray_options: Option<crate::tray::TrayOptions>,
        tray_handler: Option<crate::tray::TrayEventHandler>,
        #[cfg(feature = "gpu")] gpu_warmup_in_flight: bool,
    ) -> Self {
        let primary_window_id = initial_windows.first().map(|w| w.id);
        Self {
            slots: HashMap::new(),
            app_id_to_winit: HashMap::new(),
            primary_window_id,
            pending_spawn: initial_windows,
            window_cmds,
            event_loop_proxy,
            tray_options,
            tray_handler,
            tray_controller: None,
            #[cfg(feature = "gpu")]
            shared_gpu: None,
            #[cfg(feature = "gpu")]
            gpu_warmup_in_flight,
            #[cfg(target_os = "windows")]
            win_high_res_timer: win_timer::HighResTimerGuard::new(),
        }
    }
}


#[cfg(feature = "winit")]
impl WinitAppHandler {
    /// 创建一个真实 OS 原生窗口并挂载到多窗口表（优先复用共享 `PreparedWgpuContext`，零重复设备初始化）。
    fn spawn_window(&mut self, event_loop: &ActiveEventLoop, built: BuiltWindow) {
        let BuiltWindow {
            id: app_id,
            options,
            mut engine,
        } = built;
        let logical_w = options.width.max(1) as usize;
        let logical_h = options.height.max(1) as usize;
        let dpi_scale_explicit = options.dpi_scale.is_some();
        let scale_factor = (options.dpi_scale.unwrap_or(2).max(1)) as f32;
        let backend = options
            .backend
            .unwrap_or_else(DesktopRenderBackend::default_desktop);

        engine.set_scale_factor(scale_factor);
        engine.set_pointer_kind(PointerKind::Mouse);
        let wake_proxy = self.event_loop_proxy.clone();
        engine.set_async_waker(move || {
            let _ = wake_proxy.send_event(WinitUserEvent::WakeAsync);
        });
        engine.attach_window_context(app_id, self.window_cmds.clone());

        let defer_visible = should_defer_window_visible();
        let initial_dark = is_color_dark(engine.theme().background);
        let mut attrs = Window::default_attributes()
            .with_title(&options.title)
            .with_decorations(options.decorations)
            .with_visible(!defer_visible)
            .with_theme(Some(if initial_dark {
                WinitTheme::Dark
            } else {
                WinitTheme::Light
            }));
        attrs = if dpi_scale_explicit {
            attrs.with_inner_size(PhysicalSize::new(
                ((logical_w as f32) * scale_factor).round().max(1.0) as u32,
                ((logical_h as f32) * scale_factor).round().max(1.0) as u32,
            ))
        } else {
            attrs.with_inner_size(LogicalSize::new(logical_w as u32, logical_h as u32))
        };
        #[cfg(target_os = "windows")]
        if !options.decorations {
            // 仅启用 Windows 11 原生圆角（`DWMWA_WINDOW_CORNER_PREFERENCE = Round` 自动附带原生 DWM 阴影与细边）；
            // 绝不可调用 `with_undecorated_shadow(true)`：winit 在 `WM_NCCALCSIZE` 中的 `top+=1; bottom+=1` Hack
            // 会导致 `GetClientRect()` 比 DWM 实际可见客户区多 1px，触发 DXGI `DXGI_SCALING_STRETCH`
            // 把整个窗口（如 1435px → 1434px）按双线性纵向拉伸，在屏幕中段造成高达 0.5px 的全屏文字/图标模糊。
            attrs = attrs.with_corner_preference(CornerPreference::Round);
        }

        let win = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("[velox::platform::winit] 创建窗口 #{:?} 失败 ({e})", app_id.0);
                if self.slots.is_empty() {
                    event_loop.exit();
                }
                return;
            }
        };
        let winit_id = win.id();
        win.set_ime_allowed(true);
        win.set_ime_purpose(ImePurpose::Normal);

        let phys_w = ((logical_w as f32) * scale_factor).round().max(1.0) as usize;
        let phys_h = ((logical_h as f32) * scale_factor).round().max(1.0) as usize;
        let mut driver = SoftwareSurfaceDriver::new(1, 1).with_backend(backend);
        driver.resize(1, 1);

        let refresh_period_us = refresh_period_us_from_millihertz(
            win.current_monitor()
                .and_then(|m| m.refresh_rate_millihertz()),
        );
        let mut slot = WinitWindowSlot {
            app_id,
            title: options.title,
            logical_w,
            logical_h,
            phys_w,
            phys_h,
            scale_factor,
            input_scale_factor: scale_factor,
            dpi_scale_explicit,
            core: engine,
            scroll_list_id: options.scroll_list_id,
            driver,
            wl_surface: WlSurface::new(),
            #[cfg(feature = "gpu")]
            gpu_surface: None,
            #[cfg(feature = "gpu")]
            pending_gpu_damage: Vec::new(),
            #[cfg(feature = "gpu")]
            pending_gpu_full_repaint: false,
            #[cfg(feature = "gpu")]
            gpu_present_retry_streak: 0,
            #[cfg(feature = "gpu")]
            gpu_retry_not_before: None,
            #[cfg(feature = "gpu")]
            window_occluded: false,
            #[cfg(feature = "gpu")]
            hidden_since: None,
            #[cfg(feature = "gpu")]
            gpu_memory_trimmed: false,
            surface: None,
            prev_sw_damage: Vec::new(),
            prev_sw_full_present: true,
            scroll_px_accum_y: 0.0,
            window: win.clone(),
            window_shown: false,
            window_focused: true,
            last_focus_lost_at: None,
            force_present_once: false,
            last_window_theme_dark: Some(initial_dark),
            cursor_pos: (0, 0),
            mouse_down: false,
            last_tick: Instant::now(),
            next_frame_at: None,
            dt_remainder_us: 0,
            refresh_period_us,
            redraw_queued: false,
            was_animating: false,
            resumed_from_hidden: false,
            pending_resize: None,
            frame_trace: FrameTraceStats::new(),
            #[cfg(feature = "frame-metrics")]
            last_perf_notify_at: None,
            last_ime_area: None,
            last_cursor: CursorShape::Default,
            pending_dropped_files: Vec::new(),
            pending_drop_pos: (0, 0),
            decorations: options.decorations,
            csd_titlebar_height: options.titlebar_height.max(0),
            csd_resize_cursor: None,
            last_titlebar_press: None,
            pending_titlebar_rclick: false,
        };

        let actual_size = win.inner_size();
        let actual_scale = win.scale_factor();
        if actual_size.width > 0 && actual_size.height > 0 {
            slot.sync_window_dimensions(actual_size.width, actual_size.height, Some(actual_scale));
        }

        #[allow(unused_mut)]
        let mut gpu_ready = false;
        #[cfg(feature = "gpu")]
        if slot.driver.backend() == DesktopRenderBackend::Wgpu {
            if let Some(prepared) = self.shared_gpu.as_mut() {
                if let Some(gpu_surf) = prepared.create_window_renderer(
                    win.clone(),
                    slot.phys_w.max(1) as u32,
                    slot.phys_h.max(1) as u32,
                ) {
                    gpu_ready = true;
                    println!(
                        "[Velox Winit + wgpu 2D SDF GPU Backend] 窗口 #{} 硬件加速已就绪 ({} / {}, scale={:.2}x, 逻辑 {}x{}, 物理 HiDPI {}x{})",
                        slot.app_id.0,
                        gpu_surf.adapter_name(),
                        gpu_surf.backend_name(),
                        slot.scale_factor,
                        slot.logical_w,
                        slot.logical_h,
                        slot.phys_w,
                        slot.phys_h
                    );
                    slot.gpu_surface = Some(gpu_surf);
                }
            } else if !self.gpu_warmup_in_flight {
                if let Some(gpu_surf) = crate::renderers::wgpu::WgpuWindowRenderer::new(
                    win.clone(),
                    slot.phys_w.max(1) as u32,
                    slot.phys_h.max(1) as u32,
                ) {
                    gpu_ready = true;
                    slot.gpu_surface = Some(gpu_surf);
                }
            }
        }

        if !gpu_ready {
            slot.attach_softbuffer_surface();
            #[cfg(feature = "gpu")]
            let warming_gpu = self.gpu_warmup_in_flight && slot.driver.backend().is_gpu();
            #[cfg(not(feature = "gpu"))]
            let warming_gpu = false;
            if warming_gpu {
                println!(
                    "[Velox Winit Backend] 窗口 #{} 首屏已就绪 (scale={:.2}x, 逻辑 {}x{}, 物理 HiDPI {}x{}) — 共享 GPU 管线后台热升舱中...",
                    slot.app_id.0, slot.scale_factor, slot.logical_w, slot.logical_h, slot.phys_w, slot.phys_h
                );
            } else {
                println!(
                    "[Velox Winit Backend] 窗口 #{} 已就绪 (逻辑 {}x{}, 物理 HiDPI {}x{})",
                    slot.app_id.0, slot.logical_w, slot.logical_h, slot.phys_w, slot.phys_h
                );
            }
        }

        // Zero-Flash First Paint：隐藏态预渲染首帧后再原子显窗
        slot.last_tick = Instant::now();
        let _ = slot.render_and_present_frame(16, defer_visible, true, false);

        if defer_visible {
            win.set_visible(true);
            win.focus_window();
            slot.window_shown = true;
            slot.refresh_monitor_period();
            slot.force_present_once = true;
            slot.request_redraw();
        } else {
            slot.window_shown = true;
            slot.refresh_monitor_period();
            slot.request_redraw();
        }

        self.app_id_to_winit.insert(app_id, winit_id);
        self.slots.insert(winit_id, slot);
    }

    /// 消费并执行所有运行期跨窗口控制指令（动态打开新窗、关闭指定窗、动态改标题）。
    ///
    /// 完整消费整批指令后再判断是否全部窗口均已关闭，支持同一回调中“先关旧窗再开新窗”而不误退应用。
    fn process_window_commands(&mut self, event_loop: &ActiveEventLoop) {
        let mut closed_any = false;
        while self.window_cmds.has_pending() {
            let cmds = self.window_cmds.drain();
            for cmd in cmds {
                match cmd {
                    WindowCommand::Open(built) => {
                        self.spawn_window(event_loop, built);
                    }
                    WindowCommand::Close(app_id) => {
                        let hide_on_close = self
                            .tray_options
                            .as_ref()
                            .is_some_and(|t| t.hide_on_close)
                            && self.tray_controller.is_some();
                        if hide_on_close && self.primary_window_id == Some(app_id) {
                            if let Some(&winit_id) = self.app_id_to_winit.get(&app_id) {
                                if let Some(slot) = self.slots.get_mut(&winit_id) {
                                    slot.window.set_visible(false);
                                    slot.window_shown = false;
                                    slot.resumed_from_hidden = true;
                                    #[cfg(feature = "gpu")]
                                    {
                                        slot.hidden_since.get_or_insert_with(Instant::now);
                                    }
                                }
                            }
                        } else {
                            if let Some(winit_id) = self.app_id_to_winit.remove(&app_id) {
                                self.slots.remove(&winit_id);
                            }
                            closed_any = true;
                        }
                    }
                    WindowCommand::SetTitle { id, title } => {
                        if let Some(&winit_id) = self.app_id_to_winit.get(&id) {
                            if let Some(slot) = self.slots.get_mut(&winit_id) {
                                slot.title = title;
                                slot.window.set_title(&slot.title);
                            }
                        }
                    }
                    WindowCommand::Minimize(id) => {
                        if let Some(&winit_id) = self.app_id_to_winit.get(&id) {
                            if let Some(slot) = self.slots.get(&winit_id) {
                                slot.window.set_minimized(true);
                            }
                        }
                    }
                    WindowCommand::ToggleMaximize(id) => {
                        if let Some(&winit_id) = self.app_id_to_winit.get(&id) {
                            if let Some(slot) = self.slots.get(&winit_id) {
                                slot.window.set_maximized(!slot.window.is_maximized());
                            }
                        }
                    }
                    WindowCommand::StartDrag(id) => {
                        if let Some(&winit_id) = self.app_id_to_winit.get(&id) {
                            if let Some(slot) = self.slots.get(&winit_id) {
                                let _ = slot.window.drag_window();
                            }
                        }
                    }
                    WindowCommand::ShowWindowMenu { id, x, y } => {
                        if let Some(&winit_id) = self.app_id_to_winit.get(&id) {
                            if let Some(slot) = self.slots.get(&winit_id) {
                                slot.window
                                    .show_window_menu(LogicalPosition::new(x as f64, y as f64));
                            }
                        }
                    }
                    WindowCommand::ShowWindow(id) => {
                        if let Some(&winit_id) = self.app_id_to_winit.get(&id) {
                            if let Some(slot) = self.slots.get_mut(&winit_id) {
                                Self::reveal_window_slot(slot);
                            }
                        }
                    }
                    WindowCommand::HideWindow(id) => {
                        if let Some(&winit_id) = self.app_id_to_winit.get(&id) {
                            if let Some(slot) = self.slots.get_mut(&winit_id) {
                                Self::hide_window_slot(slot);
                            }
                        }
                    }
                    WindowCommand::ShowMainWindow => {
                        if let Some(slot) = self.primary_slot_mut() {
                            Self::reveal_window_slot(slot);
                        }
                    }
                    WindowCommand::HideMainWindow => {
                        if let Some(slot) = self.primary_slot_mut() {
                            Self::hide_window_slot(slot);
                        }
                    }
                    WindowCommand::ShowAllWindows => {
                        for slot in self.slots.values_mut() {
                            Self::reveal_window_slot(slot);
                        }
                    }
                    WindowCommand::HideAllWindows => {
                        for slot in self.slots.values_mut() {
                            Self::hide_window_slot(slot);
                        }
                    }
                    WindowCommand::ToggleMainWindow => {
                        if let Some(slot) = self.primary_slot_mut() {
                            let is_min = slot.window.is_minimized() == Some(true);
                            if should_reveal_on_tray_toggle(
                                slot.window_shown,
                                is_min,
                                slot.window_focused,
                                slot.last_focus_lost_at,
                                Instant::now(),
                            ) {
                                Self::reveal_window_slot(slot);
                            } else {
                                Self::hide_window_slot(slot);
                            }
                        }
                    }
                    WindowCommand::QuitApp => {
                        self.tray_controller = None;
                        self.tray_options = None;
                        self.slots.clear();
                        self.app_id_to_winit.clear();
                        self.pending_spawn.clear();
                        event_loop.exit();
                        return;
                    }
                    WindowCommand::SetTray(opts) => {
                        self.tray_controller = super::tray::NativeTrayController::new(
                            &opts,
                            self.event_loop_proxy.clone(),
                        );
                        self.tray_options = Some(opts);
                    }
                    WindowCommand::UpdateTrayTooltip(tip) => {
                        if let Some(opts) = &mut self.tray_options {
                            opts.tooltip = tip.clone();
                        }
                        if let Some(ctrl) = &mut self.tray_controller {
                            ctrl.set_tooltip(&tip);
                        }
                    }
                    WindowCommand::UpdateTrayIcon(icon) => {
                        if let Some(ctrl) = &mut self.tray_controller {
                            ctrl.set_icon(&icon);
                        }
                        if let Some(opts) = &mut self.tray_options {
                            opts.icon = icon;
                        }
                    }
                    WindowCommand::UpdateTrayMenu(menu) => {
                        if let Some(opts) = &mut self.tray_options {
                            opts.menu = menu.clone();
                        }
                        if let Some(ctrl) = &mut self.tray_controller {
                            ctrl.set_menu(menu);
                        }
                    }
                    WindowCommand::RemoveTray => {
                        self.tray_controller = None;
                        self.tray_options = None;
                    }
                }
            }
        }
        if closed_any && self.slots.is_empty() && self.pending_spawn.is_empty() {
            self.tray_controller = None;
            event_loop.exit();
        }
    }

    fn primary_slot_mut(&mut self) -> Option<&mut WinitWindowSlot> {
        let target_id = self
            .primary_window_id
            .or_else(|| self.app_id_to_winit.keys().next().copied())?;
        let &winit_id = self.app_id_to_winit.get(&target_id)?;
        self.slots.get_mut(&winit_id)
    }

    fn reveal_window_slot(slot: &mut WinitWindowSlot) {
        slot.window.set_visible(true);
        slot.window.set_minimized(false);
        slot.window.focus_window();
        slot.window_shown = true;
        slot.window_focused = true;
        slot.last_focus_lost_at = None;
        slot.force_present_once = true;
        slot.resumed_from_hidden = true;
        slot.dt_remainder_us = 0;
        slot.refresh_monitor_period();
        #[cfg(feature = "gpu")]
        {
            slot.hidden_since = None;
            slot.window_occluded = false;
            slot.gpu_present_retry_streak = 0;
            slot.gpu_retry_not_before = None;
        }
        slot.request_redraw();
    }

    fn hide_window_slot(slot: &mut WinitWindowSlot) {
        slot.window.set_visible(false);
        slot.window_shown = false;
        slot.window_focused = false;
        slot.last_focus_lost_at = None;
        slot.resumed_from_hidden = true;
        slot.dt_remainder_us = 0;
        slot.redraw_queued = false;
        slot.frame_trace.reset_chain();
        #[cfg(feature = "gpu")]
        {
            slot.hidden_since.get_or_insert_with(Instant::now);
            slot.gpu_retry_not_before = None;
        }
    }

    /// 将跨窗口共享 `Signal<T>` 产生的脏标与异步任务状态传播至所有存活窗口。
    ///
    /// 仅负责传播脏状态，不直接调用 `request_redraw()`；统一交由 `about_to_wait` 按
    /// GPU VSync 单时钟 / 软光栅刷新周期节流、最小化/遮挡暂停与交换链退避策略决定重绘时机。
    fn sync_cross_window_signals(&mut self) {
        for slot in self.slots.values_mut() {
            slot.core.flush_signal_dirty_pods();
            let _ = slot.core.poll_async_tasks();
        }
    }
}

#[cfg(feature = "winit")]
impl ApplicationHandler<WinitUserEvent> for WinitAppHandler {
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: WinitUserEvent) {
        match event {
            #[cfg(feature = "gpu")]
            WinitUserEvent::GpuReady(prepared) => {
                self.gpu_warmup_in_flight = false;
                if let Some(ctx) = prepared {
                    self.shared_gpu = Some(ctx);
                    for slot in self.slots.values_mut() {
                        slot.try_promote_to_gpu(&mut self.shared_gpu);
                    }
                } else {
                    println!(
                        "[Velox Winit Backend] 未检测到可用硬件 GPU，继续以内置多线程 SDF 软件光栅稳定运行"
                    );
                }
            }
            WinitUserEvent::WakeAsync => {
                self.process_window_commands(event_loop);
                self.sync_cross_window_signals();
            }
            WinitUserEvent::Tray(tray_ev) => {
                if let Some(handler) = &self.tray_handler {
                    let mut tcx = crate::tray::TrayActionContext::new(&self.window_cmds);
                    handler(tray_ev, &mut tcx);
                } else {
                    // 未显式注册回调时：单击智能切换主窗显隐，双击始终唤起置顶主窗（避免与第一击互相抵消）
                    match tray_ev {
                        crate::tray::TrayEvent::Click => {
                            self.window_cmds.push(WindowCommand::ToggleMainWindow);
                        }
                        crate::tray::TrayEvent::DoubleClick => {
                            self.window_cmds.push(WindowCommand::ShowMainWindow);
                        }
                        crate::tray::TrayEvent::MenuItem(_) => {}
                    }
                }
                self.process_window_commands(event_loop);
                self.sync_cross_window_signals();
            }
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.tray_controller.is_none() {
            if let Some(opts) = &self.tray_options {
                self.tray_controller = super::tray::NativeTrayController::new(
                    opts,
                    self.event_loop_proxy.clone(),
                );
            }
        }
        let initial = core::mem::take(&mut self.pending_spawn);
        for built in initial {
            self.spawn_window(event_loop, built);
        }
        self.process_window_commands(event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let should_close = {
            let Some(slot) = self.slots.get_mut(&window_id) else {
                return;
            };
            slot.handle_window_event(
                event,
                #[cfg(feature = "gpu")]
                &mut self.shared_gpu,
            )
        };

        if should_close {
            let hide_on_close = self
                .tray_options
                .as_ref()
                .is_some_and(|t| t.hide_on_close)
                && self.tray_controller.is_some();
            let is_primary = self
                .slots
                .get(&window_id)
                .is_some_and(|s| self.primary_window_id == Some(s.app_id));
            if hide_on_close && is_primary {
                if let Some(slot) = self.slots.get_mut(&window_id) {
                    Self::hide_window_slot(slot);
                }
            } else if let Some(removed) = self.slots.remove(&window_id) {
                self.app_id_to_winit.remove(&removed.app_id);
            }
        }

        // 先消费本轮事件可能排入的 `acx.open_window` / `close_window` / `set_window_title` / 托盘整批指令，
        // 再判断是否所有窗口已关闭；最后将跨窗共享信号传播至各存活窗口交由 `about_to_wait` 统一帧率调度。
        self.process_window_commands(event_loop);
        if should_close && self.slots.is_empty() && self.pending_spawn.is_empty() {
            self.tray_controller = None;
            event_loop.exit();
            return;
        }
        if self.slots.len() > 1 {
            self.sync_cross_window_signals();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.window_cmds.has_pending() {
            self.process_window_commands(event_loop);
        }
        if self.slots.is_empty() {
            #[cfg(target_os = "windows")]
            self.win_high_res_timer.set_active(false);
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }

        let now = Instant::now();
        let mut earliest_deadline: Option<Instant> = None;

        for slot in self.slots.values_mut() {
            // 将本轮 OS 事件批末缓冲的多文件拖放合并派发，并同步跨窗共享 Signal 脏标与异步任务
            let _ = slot.flush_pending_file_drops();
            slot.core.flush_signal_dirty_pods();
            let _ = slot.core.poll_async_tasks();

            let sz = slot.window.inner_size();
            let minimized = !slot.window_shown
                || sz.width == 0
                || sz.height == 0
                || slot.window.is_minimized() == Some(true);
            #[cfg(feature = "gpu")]
            let occluded = slot.window_occluded;
            #[cfg(not(feature = "gpu"))]
            let occluded = false;

            if minimized || occluded {
                slot.resumed_from_hidden = true;
                slot.dt_remainder_us = 0;
                slot.next_frame_at = None;
                slot.redraw_queued = false;
                slot.frame_trace.reset_chain();
                #[cfg(feature = "gpu")]
                {
                    slot.gpu_retry_not_before = None;
                    let since = *slot.hidden_since.get_or_insert(now);
                    if should_trim_hidden_gpu_memory(
                        slot.hidden_since,
                        slot.gpu_memory_trimmed,
                        now,
                    ) {
                        slot.pending_gpu_damage.clear();
                        slot.pending_gpu_full_repaint = true;
                        slot.gpu_memory_trimmed = true;
                        slot.core.trim_idle_memory();
                        if let Some(gpu_surf) = &mut slot.gpu_surface {
                            gpu_surf.trim_gpu_memory();
                        }
                    } else if !slot.gpu_memory_trimmed && slot.gpu_surface.is_some() {
                        let trim_at = since + HIDDEN_TRIM_GRACE;
                        earliest_deadline = Some(match earliest_deadline {
                            Some(cur) => cur.min(trim_at),
                            None => trim_at,
                        });
                    }
                }
                continue;
            }
            #[cfg(feature = "gpu")]
            {
                slot.hidden_since = None;
            }

            if slot.pending_resize.is_some() {
                if !slot.redraw_queued {
                    slot.request_redraw();
                }
                continue;
            }

            #[cfg(feature = "gpu")]
            if let Some(retry_at) = slot.gpu_retry_not_before {
                if now >= retry_at {
                    slot.gpu_retry_not_before = None;
                    slot.request_redraw();
                    let next = now + Duration::from_millis(50);
                    earliest_deadline = Some(match earliest_deadline {
                        Some(cur) => cur.min(next),
                        None => next,
                    });
                    continue;
                }
                if !slot.core.needs_redraw() {
                    earliest_deadline = Some(match earliest_deadline {
                        Some(cur) => cur.min(retry_at),
                        None => retry_at,
                    });
                    continue;
                }
            }

            if !slot.core.needs_redraw() {
                slot.next_frame_at = None;
                continue;
            }

            let uses_vsync = slot.uses_gpu_vsync();
            let pacing_us = slot.target_pacing_period_us();
            match plan_active_redraw_schedule(
                uses_vsync,
                slot.redraw_queued,
                &mut slot.next_frame_at,
                pacing_us,
                now,
            ) {
                RedrawScheduleAction::AlreadyQueued => {}
                RedrawScheduleAction::RequestImmediately => {
                    slot.request_redraw();
                }
                RedrawScheduleAction::RequestAndWaitUntil(deadline) => {
                    slot.request_redraw();
                    earliest_deadline = Some(match earliest_deadline {
                        Some(cur) => cur.min(deadline),
                        None => deadline,
                    });
                }
                RedrawScheduleAction::WaitUntil(deadline) => {
                    earliest_deadline = Some(match earliest_deadline {
                        Some(cur) => cur.min(deadline),
                        None => deadline,
                    });
                }
            }
        }

        match earliest_deadline {
            Some(deadline) => {
                #[cfg(target_os = "windows")]
                self.win_high_res_timer.set_active(true);
                event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
            }
            None => {
                #[cfg(target_os = "windows")]
                self.win_high_res_timer.set_active(false);
                event_loop.set_control_flow(ControlFlow::Wait);
            }
        }
    }
}
