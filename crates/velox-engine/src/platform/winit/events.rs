//! 单窗口原生事件分发与无边框自定义标题栏（CSD）八向缩放/拖拽/系统菜单交互。

#[cfg(feature = "winit")]
use std::time::{Duration, Instant};

#[cfg(feature = "winit")]
use winit::dpi::LogicalPosition;
#[cfg(feature = "winit")]
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
#[cfg(feature = "winit")]
use winit::keyboard::{Key, NamedKey};
#[cfg(feature = "winit")]
use winit::window::{CursorIcon, ResizeDirection, Theme as WinitTheme};

#[cfg(feature = "winit")]
use super::policy::{
    advance_animation_dt_ms, coalesce_pending_resize, physical_to_logical_coord,
    should_skip_redraw, to_winit_cursor,
};
#[cfg(feature = "winit")]
use super::slot::WinitWindowSlot;
#[cfg(feature = "winit")]
use crate::prelude::*;

#[cfg(feature = "winit")]
impl WinitWindowSlot {
    /// 无边框模式（`decorations == false`）下检测窗口八向边缘缩放热区及对应系统光标。
    fn csd_resize_direction(&mut self, px: i16, py: i16) -> Option<(ResizeDirection, CursorIcon)> {
        if self.decorations || self.window.is_maximized() {
            return None;
        }
        let w = self.logical_w.min(i16::MAX as usize) as i16;
        let h = self.logical_h.min(i16::MAX as usize) as i16;
        let b: i16 = 5;
        if w <= b * 2 || h <= b * 2 {
            return None;
        }
        // 标题栏上的可交互按钮/组件除最外圈 2px 边缘外，绝不被缩放热区抢占
        if py < self.csd_titlebar_height
            && py >= 2
            && px >= 2
            && px < w.saturating_sub(2)
            && self.core.has_interactive_hit(px, py)
        {
            return None;
        }
        let left = px < b;
        let right = px >= w.saturating_sub(b);
        let top = py < 3;
        let bottom = py >= h.saturating_sub(b);
        match (left, right, top, bottom) {
            (true, _, true, _) => Some((ResizeDirection::NorthWest, CursorIcon::NwseResize)),
            (_, true, true, _) => Some((ResizeDirection::NorthEast, CursorIcon::NeswResize)),
            (true, _, _, true) => Some((ResizeDirection::SouthWest, CursorIcon::NeswResize)),
            (_, true, _, true) => Some((ResizeDirection::SouthEast, CursorIcon::NwseResize)),
            (true, _, _, _) => Some((ResizeDirection::West, CursorIcon::EwResize)),
            (_, true, _, _) => Some((ResizeDirection::East, CursorIcon::EwResize)),
            (_, _, true, _) => Some((ResizeDirection::North, CursorIcon::NsResize)),
            (_, _, _, true) => Some((ResizeDirection::South, CursorIcon::NsResize)),
            _ => None,
        }
    }


    /// 处理单个窗口的原生事件；返回 `true` 表示请求关闭当前窗口。
    pub(super) fn handle_window_event(
        &mut self,
        event: WindowEvent,
        #[cfg(feature = "gpu")] shared_gpu: &mut Option<
            crate::renderers::wgpu::PreparedWgpuContext,
        >,
    ) -> bool {
        match event {
            WindowEvent::CloseRequested => return true,
            WindowEvent::Focused(focused) => {
                self.window_focused = focused;
                if focused {
                    self.last_focus_lost_at = None;
                    self.refresh_monitor_period();
                } else {
                    self.last_focus_lost_at = Some(Instant::now());
                }
            }
            WindowEvent::Moved(_) => {
                self.refresh_monitor_period();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                // 立即更新指针/触控输入换算倍率与显示器刷新周期，防止在合并重绘前到达的
                // CursorMoved/MouseInput 仍按旧 DPI 换算导致自定义标题栏按钮与拖拽命中偏移。
                if !self.dpi_scale_explicit {
                    self.input_scale_factor = (scale_factor as f32).clamp(0.5, 4.0);
                }
                self.refresh_monitor_period();
                let inner = self.window.inner_size();
                let target_w = if inner.width > 0 {
                    inner.width
                } else {
                    self.phys_w as u32
                };
                let target_h = if inner.height > 0 {
                    inner.height
                } else {
                    self.phys_h as u32
                };
                coalesce_pending_resize(
                    &mut self.pending_resize,
                    target_w,
                    target_h,
                    Some(scale_factor),
                );
                self.request_redraw();
            }
            WindowEvent::Resized(size) => {
                if size.width == 0 || size.height == 0 {
                    // 最小化时先暂停提交并记录隐藏起点，不立即销毁持久显存；
                    // 超过 HIDDEN_TRIM_GRACE 后再由 about_to_wait 惰性回收，消除短暂最小化恢复的首帧重分配卡顿。
                    self.pending_resize = None;
                    self.resumed_from_hidden = true;
                    self.frame_trace.reset_chain();
                    #[cfg(feature = "gpu")]
                    {
                        self.hidden_since.get_or_insert_with(Instant::now);
                        self.gpu_retry_not_before = None;
                    }
                    return false;
                }
                #[cfg(feature = "gpu")]
                {
                    self.hidden_since = None;
                    self.window_occluded = false;
                }
                // 仅合并记录目标尺寸，推迟到 RedrawRequested 绘制前一次性执行 sync_window_dimensions / surface.configure()
                coalesce_pending_resize(&mut self.pending_resize, size.width, size.height, None);
                self.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let px = physical_to_logical_coord(position.x, self.input_scale_factor);
                let py = physical_to_logical_coord(position.y, self.input_scale_factor);
                if (px, py) != self.cursor_pos {
                    self.cursor_pos = (px, py);
                    let prev_resize = self.csd_resize_cursor;
                    let next_resize = self.csd_resize_direction(px, py).map(|(_, icon)| icon);
                    self.csd_resize_cursor = next_resize;
                    self.core.dispatch_pointer_move(px, py);
                    if prev_resize.is_some() && next_resize.is_none() {
                        self.last_cursor = self.core.cursor_shape();
                        self.window.set_cursor(to_winit_cursor(self.last_cursor));
                    } else {
                        self.sync_cursor_shape();
                    }
                    if self.mouse_down || self.core.needs_redraw() {
                        self.request_redraw_paced();
                    }
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.csd_resize_cursor = None;
                let changed = self.core.dispatch_pointer_leave();
                self.sync_cursor_shape();
                if changed {
                    self.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                let (px, py) = self.cursor_pos;
                match state {
                    ElementState::Pressed => {
                        if let Some((dir, _)) = self.csd_resize_direction(px, py) {
                            let _ = self.window.drag_resize_window(dir);
                            return false;
                        }
                        let is_interactive = self.core.has_interactive_hit(px, py);
                        self.mouse_down = true;
                        let hit_ui = self.core.dispatch_mouse_down(px, py);
                        if is_interactive || hit_ui {
                            self.last_titlebar_press = None;
                            self.pending_titlebar_rclick = false;
                        } else if !self.decorations && py >= 0 && py < self.csd_titlebar_height {
                            self.mouse_down = false;
                            let _ = self.core.dispatch_event(InputEvent::PointerCancel);
                            let now = Instant::now();
                            let is_double = self.last_titlebar_press.is_some_and(
                                |(prev_t, prev_x, prev_y)| {
                                    now.duration_since(prev_t) <= Duration::from_millis(380)
                                        && (px - prev_x).abs() <= 6
                                        && (py - prev_y).abs() <= 6
                                },
                            );
                            if is_double {
                                self.last_titlebar_press = None;
                                self.window.set_maximized(!self.window.is_maximized());
                            } else {
                                self.last_titlebar_press = Some((now, px, py));
                                let _ = self.window.drag_window();
                                self.refresh_monitor_period();
                            }
                            return false;
                        }
                    }
                    ElementState::Released => {
                        self.mouse_down = false;
                        self.core.dispatch_pointer_up(px, py);
                    }
                }
                self.sync_cursor_shape();
                if self.core.needs_redraw() {
                    self.request_redraw();
                }
                self.sync_ime_cursor_area();
            }
            WindowEvent::Touch(touch) => {
                let tx = physical_to_logical_coord(touch.location.x, self.input_scale_factor);
                let ty = physical_to_logical_coord(touch.location.y, self.input_scale_factor);
                self.cursor_pos = (tx, ty);
                match touch.phase {
                    TouchPhase::Started => {
                        self.mouse_down = true;
                        self.core.dispatch_touch_down(tx, ty);
                    }
                    TouchPhase::Moved => {
                        self.core.dispatch_pointer_move(tx, ty);
                    }
                    TouchPhase::Ended => {
                        self.mouse_down = false;
                        self.core.dispatch_pointer_up(tx, ty);
                    }
                    TouchPhase::Cancelled => {
                        self.mouse_down = false;
                        self.core.dispatch_event(InputEvent::PointerCancel);
                    }
                }
                if self.core.needs_redraw() {
                    if matches!(touch.phase, TouchPhase::Moved) {
                        self.request_redraw_paced();
                    } else {
                        self.request_redraw();
                    }
                }
                self.sync_ime_cursor_area();
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Right,
                ..
            } => {
                let (px, py) = self.cursor_pos;
                match state {
                    ElementState::Pressed => {
                        let is_interactive = self.core.has_interactive_hit(px, py);
                        let handled = self.core.dispatch_pointer_secondary_down(px, py);
                        self.pending_titlebar_rclick = !is_interactive
                            && !handled
                            && !self.decorations
                            && py >= 0
                            && py < self.csd_titlebar_height;
                        if self.core.needs_redraw() {
                            self.request_redraw();
                        }
                    }
                    ElementState::Released => {
                        let show_menu = self.pending_titlebar_rclick;
                        self.pending_titlebar_rclick = false;
                        if show_menu
                            && !self.decorations
                            && py >= 0
                            && py < self.csd_titlebar_height
                            && !self.core.has_interactive_hit(px, py)
                        {
                            self.window
                                .show_window_menu(LogicalPosition::new(px as f64, py as f64));
                        }
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                // `LineDelta`: 标准鼠标滚轮每格按 20px 逻辑位移换算；
                // `PixelDelta`: 触控板 / 高精度 Wayland axis 按真实逻辑像素 1:1 透传并保留亚像素余数，
                // 彻底消除微小像素步长被量化放大至 ±20px 导致的滚速漂移。
                let raw_dy = match delta {
                    MouseScrollDelta::LineDelta(_x, y) => -y * 20.0,
                    MouseScrollDelta::PixelDelta(pos) => {
                        -(pos.y as f32) / self.input_scale_factor.max(0.5)
                    }
                };
                if raw_dy.abs() > 1e-4 {
                    if (self.scroll_px_accum_y > 0.0 && raw_dy < 0.0)
                        || (self.scroll_px_accum_y < 0.0 && raw_dy > 0.0)
                    {
                        self.scroll_px_accum_y = 0.0;
                    }
                    self.scroll_px_accum_y += raw_dy;
                    let step_i32 = self.scroll_px_accum_y.trunc() as i32;
                    if step_i32 != 0 {
                        self.scroll_px_accum_y -= step_i32 as f32;
                        let step = step_i32.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                        let (px, py) = self.cursor_pos;
                        let handled = self.core.dispatch_event(InputEvent::Scroll {
                            x: px,
                            y: py,
                            delta_y: step,
                        });
                        if !handled {
                            if let Some(list_id) = self.scroll_list_id {
                                self.core.scroll(list_id, step);
                            }
                        }
                        if self.core.needs_redraw() {
                            self.request_redraw_paced();
                        }
                    }
                }
            }
            WindowEvent::ModifiersChanged(mods) => {
                let state = mods.state();
                let mut km = KeyModifiers::NONE;
                if state.shift_key() {
                    km = km.with(KeyModifiers::SHIFT);
                }
                if state.control_key() {
                    km = km.with(KeyModifiers::CTRL);
                }
                if state.alt_key() {
                    km = km.with(KeyModifiers::ALT);
                }
                if state.super_key() {
                    km = km.with(KeyModifiers::LOGO);
                }
                self.core.dispatch_event(InputEvent::ModifiersChanged(km));
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let pressed = event.state == ElementState::Pressed;
                let dispatch = |core: &mut VeloxEngine, kc: KeyCode| {
                    if pressed {
                        core.dispatch_key(kc)
                    } else {
                        core.dispatch_key_up(kc)
                    }
                };
                match &event.logical_key {
                    Key::Named(NamedKey::Escape) => {
                        if pressed {
                            if !self.core.dispatch_key(KeyCode::Escape) {
                                return true;
                            }
                        } else {
                            self.core.dispatch_key_up(KeyCode::Escape);
                        }
                    }
                    Key::Named(NamedKey::Tab) => {
                        let kc = if self.core.modifiers().shift() {
                            KeyCode::BackTab
                        } else {
                            KeyCode::Tab
                        };
                        dispatch(&mut self.core, kc);
                    }
                    Key::Named(NamedKey::ArrowDown) => {
                        dispatch(&mut self.core, KeyCode::Down);
                    }
                    Key::Named(NamedKey::ArrowUp) => {
                        dispatch(&mut self.core, KeyCode::Up);
                    }
                    Key::Named(NamedKey::ArrowLeft) => {
                        dispatch(&mut self.core, KeyCode::Left);
                    }
                    Key::Named(NamedKey::ArrowRight) => {
                        dispatch(&mut self.core, KeyCode::Right);
                    }
                    Key::Named(NamedKey::Backspace) => {
                        dispatch(&mut self.core, KeyCode::Backspace);
                    }
                    Key::Named(NamedKey::Delete) => {
                        dispatch(&mut self.core, KeyCode::Delete);
                    }
                    Key::Named(NamedKey::Home) => {
                        dispatch(&mut self.core, KeyCode::Home);
                    }
                    Key::Named(NamedKey::End) => {
                        dispatch(&mut self.core, KeyCode::End);
                    }
                    Key::Named(NamedKey::PageUp) => {
                        dispatch(&mut self.core, KeyCode::PageUp);
                    }
                    Key::Named(NamedKey::PageDown) => {
                        dispatch(&mut self.core, KeyCode::PageDown);
                    }
                    Key::Named(NamedKey::Enter) => {
                        dispatch(&mut self.core, KeyCode::Enter);
                    }
                    Key::Named(NamedKey::Space) => {
                        if pressed && !self.decorations && self.core.modifiers().alt() {
                            self.window.show_window_menu(LogicalPosition::new(
                                8.0,
                                self.csd_titlebar_height.max(0) as f64,
                            ));
                        } else {
                            dispatch(&mut self.core, KeyCode::Space);
                        }
                    }
                    Key::Character(s) => {
                        let ctrl = self.core.modifiers().ctrl();
                        for ch in s.chars() {
                            let norm = if ctrl && ('\x01'..='\x1a').contains(&ch) {
                                ((ch as u8) - 1 + b'a') as char
                            } else {
                                ch
                            };
                            dispatch(&mut self.core, KeyCode::Char(norm));
                        }
                    }
                    _ => {}
                }
                if self.core.needs_redraw() {
                    self.request_redraw();
                }
                self.sync_ime_cursor_area();
            }
            WindowEvent::Ime(ime) => {
                let changed = match ime {
                    Ime::Enabled => {
                        self.last_ime_area = None;
                        self.core.dispatch_event(InputEvent::ImeEnabled)
                    }
                    Ime::Disabled => self.core.dispatch_event(InputEvent::ImeDisabled),
                    Ime::Preedit(text, cursor) => self.core.dispatch_ime_preedit(&text, cursor),
                    Ime::Commit(text) => self.core.dispatch_ime_commit(&text),
                };
                self.sync_ime_cursor_area();
                if changed || self.core.needs_redraw() {
                    self.request_redraw();
                }
            }
            WindowEvent::ThemeChanged(theme) => {
                let dark = matches!(theme, WinitTheme::Dark);
                if self.core.dispatch_event(InputEvent::SystemThemeChanged { dark }) {
                    self.request_redraw();
                }
            }
            WindowEvent::HoveredFile(_) => {
                let (x, y) = self.cursor_pos;
                if self.core.dispatch_file_hover(x, y) {
                    self.request_redraw();
                }
            }
            WindowEvent::HoveredFileCancelled => {
                if self.core.dispatch_file_hover_cancelled() {
                    self.request_redraw();
                }
            }
            WindowEvent::DroppedFile(path) => {
                // 缓冲同批次拖入的多个文件，待本轮 OS 事件批末合并为单次原子 `FileDropEvent` 派发
                self.pending_drop_pos = self.cursor_pos;
                self.pending_dropped_files.push(path);
                self.request_redraw();
            }
            WindowEvent::PinchGesture { delta, .. } => {
                let (x, y) = self.cursor_pos;
                let d = (delta * 1000.0)
                    .round()
                    .clamp(i16::MIN as f64, i16::MAX as f64) as i16;
                if self.core.dispatch_event(InputEvent::Pinch {
                    x,
                    y,
                    delta_scale_x1000: d,
                }) {
                    self.request_redraw();
                }
            }
            WindowEvent::RotationGesture { delta, .. } => {
                let (x, y) = self.cursor_pos;
                let d = (delta * 10.0)
                    .round()
                    .clamp(i16::MIN as f32, i16::MAX as f32) as i16;
                if self.core.dispatch_event(InputEvent::Rotate {
                    x,
                    y,
                    delta_deg10: d,
                }) {
                    self.request_redraw();
                }
            }
            WindowEvent::Occluded(occ) => {
                #[cfg(feature = "gpu")]
                {
                    self.window_occluded = occ;
                    if occ {
                        // 完全遮挡时先暂停提交并记录隐藏起点；超过 HIDDEN_TRIM_GRACE 后再按闲置时长回收显存，
                        // 短暂切窗/Alt+Tab 立即恢复时保留持久渲染目标避免首帧重分配停顿。
                        self.gpu_retry_not_before = None;
                        self.hidden_since.get_or_insert_with(Instant::now);
                        self.resumed_from_hidden = true;
                        self.frame_trace.reset_chain();
                    } else {
                        self.hidden_since = None;
                        self.gpu_present_retry_streak = 0;
                        self.gpu_retry_not_before = None;
                        if self.gpu_memory_trimmed
                            || self.pending_gpu_full_repaint
                            || !self.pending_gpu_damage.is_empty()
                            || self.core.needs_redraw()
                        {
                            self.request_redraw();
                        }
                    }
                }
                #[cfg(not(feature = "gpu"))]
                let _ = occ;
            }
            WindowEvent::RedrawRequested => {
                self.redraw_queued = false;
                // 若存在刚刚到达的文件拖放批次，先原子派发再渲染本帧
                let _ = self.flush_pending_file_drops();
                let inner = self.window.inner_size();
                if should_skip_redraw(self.window_shown, inner.width, inner.height) {
                    // 窗口已被主动隐藏（例如动画期间点击关闭/托盘隐藏）或最小化收缩为 0 尺寸：
                    // 直接跳过队列中残留的重绘请求，绝不再调用 set_visible(true) 把窗口弹回前台。
                    if inner.width == 0 || inner.height == 0 {
                        self.pending_resize = None;
                    }
                    self.resumed_from_hidden = true;
                    self.dt_remainder_us = 0;
                    self.next_frame_at = None;
                    self.frame_trace.reset_chain();
                    #[cfg(feature = "gpu")]
                    {
                        self.hidden_since.get_or_insert_with(Instant::now);
                    }
                    return false;
                }
                // 将同轮事件批合并的 Resized / ScaleFactorChanged 在绘制前一次性应用，确保每次绘制至多触发一次 surface.configure()
                let pending = self.pending_resize.take();
                let target_scale = pending.and_then(|(_, _, s)| s);
                let resized_now = pending.is_some()
                    || inner.width as usize != self.phys_w
                    || inner.height as usize != self.phys_h;
                if resized_now {
                    self.sync_window_dimensions(inner.width, inner.height, target_scale);
                    #[cfg(feature = "gpu")]
                    if shared_gpu.is_some() {
                        self.try_promote_to_gpu(shared_gpu);
                    }
                }

                let now = Instant::now();
                let elapsed_us = now.duration_since(self.last_tick).as_micros();
                let is_continuous_active_frame = self.was_animating && !self.resumed_from_hidden;
                let dt_ms = advance_animation_dt_ms(
                    elapsed_us,
                    self.target_pacing_period_us(),
                    self.was_animating,
                    self.resumed_from_hidden,
                    &mut self.dt_remainder_us,
                );
                self.last_tick = now;
                self.resumed_from_hidden = false;

                let force = self.force_present_once;
                self.force_present_once = false;
                #[cfg(feature = "frame-metrics")]
                let prev_animating = self.was_animating;
                let presented = self.render_and_present_frame(
                    dt_ms,
                    false,
                    force,
                    is_continuous_active_frame,
                );
                self.was_animating = self.core.needs_redraw();
                #[cfg(feature = "frame-metrics")]
                if presented {
                    let should_notify = if self.was_animating {
                        // 活跃动画期间以 ~5Hz（200ms）节流推送实时快照，保证 L2/Pass4 动画下 HUD 实时刷新且不抢占主渲染预算
                        self.last_perf_notify_at
                            .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(200))
                    } else {
                        // 首帧就绪或刚从连续动画收敛到静止的那一帧推送终态快照；纯静止态绝不再触发回调，100% 保持 0% CPU 休眠
                        prev_animating || self.last_perf_notify_at.is_none()
                    };
                    if should_notify {
                        self.last_perf_notify_at = Some(now);
                        self.core.notify_frame_perf_observer();
                        self.core.flush_signal_dirty_pods();
                    }
                }
                if !self.was_animating {
                    self.dt_remainder_us = 0;
                    self.next_frame_at = None;
                    self.frame_trace.reset_chain();
                } else if !self.uses_gpu_vsync() && self.next_frame_at.is_none() {
                    self.next_frame_at = Some(
                        now + Duration::from_micros(self.target_pacing_period_us() as u64),
                    );
                } else if presented && self.uses_gpu_vsync() {
                    // GPU 硬件加速路径以 AutoVsync 垂直同步作为唯一节拍时钟：
                    // 本帧提交后直接请求下一帧，彻底消除 8ms 软件定时器与 60/120Hz VSync 互相打拍子。
                    #[cfg(feature = "gpu")]
                    let can_continue =
                        !self.window_occluded && self.gpu_retry_not_before.is_none();
                    #[cfg(not(feature = "gpu"))]
                    let can_continue = false;
                    if can_continue {
                        self.request_redraw();
                    }
                }
            }
            _ => {}
        }
        false
    }
}
