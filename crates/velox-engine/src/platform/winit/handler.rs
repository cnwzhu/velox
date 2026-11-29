//! `winit` 多窗口原生事件处理器（`WinitAppHandler` + `WinitWindowSlot`）：
//! 真实 OS 多窗口动态开关、共享 `wgpu::Device` 多表面局刷、跨窗 `Signal` 同步、
//! 多文件批量拖放、分数 DPI 同步、原生 IME 光标跟随与全窗口 0% CPU 休眠。

#[cfg(feature = "winit")]
use core::num::NonZeroU32;
#[cfg(feature = "winit")]
use std::collections::HashMap;
#[cfg(feature = "winit")]
use std::eprintln;
#[cfg(feature = "winit")]
use std::path::PathBuf;
#[cfg(feature = "winit")]
use std::println;
#[cfg(feature = "winit")]
use std::string::String;
#[cfg(feature = "winit")]
use std::sync::Arc;
#[cfg(feature = "winit")]
use std::time::{Duration, Instant};
#[cfg(feature = "winit")]
use std::vec::Vec;

#[cfg(feature = "winit")]
use winit::application::ApplicationHandler;
#[cfg(feature = "winit")]
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalSize};
#[cfg(feature = "winit")]
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
#[cfg(feature = "winit")]
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
#[cfg(feature = "winit")]
use winit::keyboard::{Key, NamedKey};
#[cfg(feature = "winit")]
use winit::window::{CursorIcon, ImePurpose, Theme as WinitTheme, Window, WindowId};

#[cfg(feature = "winit")]
use super::super::shm_driver::{SoftwareSurfaceDriver, WlSurface};
#[cfg(feature = "winit")]
use super::super::DesktopRenderBackend;
#[cfg(feature = "winit")]
use crate::app::{AppWindowId, BuiltWindow, WindowCommand, WindowCommandQueue};
#[cfg(feature = "winit")]
use crate::prelude::*;

#[cfg(feature = "winit")]
pub(super) enum WinitUserEvent {
    #[cfg(feature = "gpu")]
    GpuReady(Option<crate::renderers::wgpu::PreparedWgpuContext>),
    /// 后台线程池完成、定时器到期或运行期窗口控制指令触发 UI 主线程零轮询唤醒。
    WakeAsync,
}

#[cfg(feature = "winit")]
struct WinitWindowSlot {
    app_id: AppWindowId,
    title: String,
    logical_w: usize,
    logical_h: usize,
    phys_w: usize,
    phys_h: usize,
    scale_factor: f32,
    dpi_scale_explicit: bool,
    core: VeloxEngine,
    scroll_list_id: Option<u32>,
    driver: SoftwareSurfaceDriver,
    wl_surface: WlSurface,
    #[cfg(feature = "gpu")]
    gpu_surface: Option<crate::renderers::wgpu::WgpuWindowRenderer>,
    #[cfg(feature = "gpu")]
    pending_gpu_damage: Vec<Region>,
    #[cfg(feature = "gpu")]
    pending_gpu_full_repaint: bool,
    #[cfg(feature = "gpu")]
    gpu_present_retry_streak: u8,
    #[cfg(feature = "gpu")]
    gpu_retry_not_before: Option<Instant>,
    #[cfg(feature = "gpu")]
    window_occluded: bool,
    surface: Option<softbuffer::Surface<Arc<Window>, Arc<Window>>>,
    window: Arc<Window>,
    window_shown: bool,
    force_present_once: bool,
    last_window_theme_dark: Option<bool>,
    cursor_pos: (i16, i16),
    mouse_down: bool,
    last_tick: Instant,
    last_ime_area: Option<Region>,
    last_cursor: CursorShape,
    /// 同次 OS 拖放事件批次中缓冲的多文件路径（在 `RedrawRequested` / `about_to_wait` 合并为单次 `FileDropEvent` 派发）。
    pending_dropped_files: Vec<PathBuf>,
    pending_drop_pos: (i16, i16),
}

#[cfg(feature = "winit")]
pub(super) struct WinitAppHandler {
    slots: HashMap<WindowId, WinitWindowSlot>,
    app_id_to_winit: HashMap<AppWindowId, WindowId>,
    pending_spawn: Vec<BuiltWindow>,
    window_cmds: WindowCommandQueue,
    event_loop_proxy: EventLoopProxy<WinitUserEvent>,
    #[cfg(feature = "gpu")]
    shared_gpu: Option<crate::renderers::wgpu::PreparedWgpuContext>,
    #[cfg(feature = "gpu")]
    gpu_warmup_in_flight: bool,
}

#[cfg(feature = "winit")]
impl WinitAppHandler {
    pub(super) fn new(
        initial_windows: Vec<BuiltWindow>,
        window_cmds: WindowCommandQueue,
        event_loop_proxy: EventLoopProxy<WinitUserEvent>,
        #[cfg(feature = "gpu")] gpu_warmup_in_flight: bool,
    ) -> Self {
        Self {
            slots: HashMap::new(),
            app_id_to_winit: HashMap::new(),
            pending_spawn: initial_windows,
            window_cmds,
            event_loop_proxy,
            #[cfg(feature = "gpu")]
            shared_gpu: None,
            #[cfg(feature = "gpu")]
            gpu_warmup_in_flight,
        }
    }
}

#[cfg(feature = "winit")]
#[inline]
fn to_winit_cursor(shape: CursorShape) -> CursorIcon {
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
fn is_color_dark(c: Color) -> bool {
    let luma = (c.r() as u32) * 299 + (c.g() as u32) * 587 + (c.b() as u32) * 114;
    luma < 128_000
}

#[cfg(feature = "winit")]
#[inline]
fn infer_scene_bg(ops: &[DrawOp<'_>], fallback: Color) -> Color {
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
fn should_defer_window_visible() -> bool {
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

#[cfg(feature = "winit")]
impl WinitWindowSlot {
    /// 初始化 `softbuffer` 软件呈现表面（仅耗时 ~5ms，用于首屏秒开或无 GPU 回退）。
    fn attach_softbuffer_surface(&mut self) {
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
            }
        }
    }

    /// 将当前窗口热升舱绑定到共享的 [`PreparedWgpuContext`]，并释放临时软件双缓冲内存。
    #[cfg(feature = "gpu")]
    fn try_promote_to_gpu(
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
                "[Velox Winit + wgpu Backend] 窗口 #{:?} 硬件加速已就绪 ({} / {}, scale={:.2}x, 逻辑 {}x{}, 物理 HiDPI {}x{})",
                self.app_id.0,
                gpu_surf.adapter_name(),
                gpu_surf.backend_name(),
                self.scale_factor,
                self.logical_w,
                self.logical_h,
                self.phys_w,
                self.phys_h
            );
            self.gpu_surface = Some(gpu_surf);
            self.driver.resize(1, 1);
            self.wl_surface = WlSurface::new();
        } else {
            self.attach_softbuffer_surface();
            self.force_present_once = true;
            self.window.request_redraw();
        }
    }

    /// 合并并派发同批次拖入窗口的所有 OS 文件路径。
    fn flush_pending_file_drops(&mut self) -> bool {
        if self.pending_dropped_files.is_empty() {
            return false;
        }
        let paths = core::mem::take(&mut self.pending_dropped_files);
        let (x, y) = self.pending_drop_pos;
        let _ = self.core.dispatch_file_drop(paths, x, y);
        self.window.request_redraw();
        true
    }

    /// 根据当前场景背景亮度同步操作系统窗口原生标题栏明暗主题（Windows 11 / macOS）。
    fn sync_window_theme(&mut self, bg: Color) {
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
    fn render_and_present_frame(
        &mut self,
        dt_ms: u16,
        #[allow(unused_variables)] wait_gpu_sync: bool,
        force_present: bool,
    ) -> bool {
        #[cfg(feature = "gpu")]
        if let Some(gpu_surf) = &mut self.gpu_surface {
            let viewport = self.core.viewport_region();
            let curr_damage: Vec<Region> = self.core.step_frame_dt(dt_ms.max(1)).to_vec();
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
            let outcome = gpu_surf.render_scaled_with_clear_dirty_status(
                ops,
                viewport,
                sf,
                scene_bg,
                submit_damage,
            );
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
                    true
                }
                crate::renderers::wgpu::SurfacePresentOutcome::Occluded => {
                    self.pending_gpu_full_repaint = true;
                    self.window_occluded = true;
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
                        self.window.request_redraw();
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
        let updated =
            self.driver
                .flush_frame_dt(&mut self.core, &mut self.wl_surface, dt_ms.max(1));
        let scene_bg = infer_scene_bg(self.core.cached_draw_ops(), self.core.theme().background);
        self.sync_window_theme(scene_bg);
        self.sync_ime_cursor_area();
        self.sync_cursor_shape();

        if let Some(surf) = &mut self.surface {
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

                let copied_partial = if !force_present
                    && age == 1
                    && !damage_rects.is_empty()
                    && src_stride == dst_stride
                    && src_h == dst_h
                {
                    for rect in &damage_rects {
                        let rx = rect.x as usize;
                        let ry = rect.y as usize;
                        let rw = rect.width.get() as usize;
                        let rh = rect.height.get() as usize;
                        for row in ry..ry.saturating_add(rh) {
                            let start = row.saturating_mul(dst_stride).saturating_add(rx);
                            let end = start.saturating_add(rw);
                            if end <= buffer.len() && end <= src_u32.len() {
                                buffer[start..end].copy_from_slice(&src_u32[start..end]);
                            }
                        }
                    }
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

                if copied_partial {
                    let _ = buffer.present_with_damage(&damage_rects);
                } else {
                    let _ = buffer.present();
                }
                return true;
            }
        }
        false
    }

    fn sync_cursor_shape(&mut self) {
        let next = self.core.cursor_shape();
        if next != self.last_cursor {
            self.last_cursor = next;
            self.window.set_cursor(to_winit_cursor(next));
        }
    }

    fn sync_ime_cursor_area(&mut self) {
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

    fn sync_window_dimensions(&mut self, phys_w: u32, phys_h: u32, os_scale_factor: Option<f64>) {
        if phys_w == 0 || phys_h == 0 {
            return;
        }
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

        if new_phys_w == self.phys_w
            && new_phys_h == self.phys_h
            && (new_scale - self.scale_factor).abs() < 0.001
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

        #[cfg(feature = "gpu")]
        if let Some(gpu_surf) = &mut self.gpu_surface {
            gpu_surf.resize(self.phys_w as u32, self.phys_h as u32);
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

    /// 处理单个窗口的原生事件；返回 `true` 表示请求关闭当前窗口。
    fn handle_window_event(
        &mut self,
        event: WindowEvent,
        #[cfg(feature = "gpu")] shared_gpu: &mut Option<
            crate::renderers::wgpu::PreparedWgpuContext,
        >,
    ) -> bool {
        match event {
            WindowEvent::CloseRequested => return true,
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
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
                self.sync_window_dimensions(target_w, target_h, Some(scale_factor));
                self.window.request_redraw();
            }
            WindowEvent::Resized(size) => {
                self.sync_window_dimensions(size.width, size.height, None);
                if size.width > 0 && size.height > 0 {
                    #[cfg(feature = "gpu")]
                    if shared_gpu.is_some() {
                        self.try_promote_to_gpu(shared_gpu);
                    }
                    self.window.request_redraw();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let px = ((position.x / (self.scale_factor as f64)).round() as i32)
                    .clamp(0, i16::MAX as i32) as i16;
                let py = ((position.y / (self.scale_factor as f64)).round() as i32)
                    .clamp(0, i16::MAX as i32) as i16;
                if (px, py) != self.cursor_pos {
                    self.cursor_pos = (px, py);
                    self.core.dispatch_pointer_move(px, py);
                    self.sync_cursor_shape();
                    if self.mouse_down || self.core.needs_redraw() {
                        self.window.request_redraw();
                    }
                }
            }
            WindowEvent::CursorLeft { .. } => {
                let changed = self.core.dispatch_pointer_leave();
                self.sync_cursor_shape();
                if changed {
                    self.window.request_redraw();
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
                        self.mouse_down = true;
                        self.core.dispatch_mouse_down(px, py);
                    }
                    ElementState::Released => {
                        self.mouse_down = false;
                        self.core.dispatch_pointer_up(px, py);
                    }
                }
                self.sync_cursor_shape();
                if self.core.needs_redraw() {
                    self.window.request_redraw();
                }
                self.sync_ime_cursor_area();
            }
            WindowEvent::Touch(touch) => {
                let tx = ((touch.location.x / (self.scale_factor as f64)).round() as i32)
                    .clamp(0, i16::MAX as i32) as i16;
                let ty = ((touch.location.y / (self.scale_factor as f64)).round() as i32)
                    .clamp(0, i16::MAX as i32) as i16;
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
                    self.window.request_redraw();
                }
                self.sync_ime_cursor_area();
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Right,
                ..
            } => {
                if matches!(state, ElementState::Pressed) {
                    let (px, py) = self.cursor_pos;
                    self.core.dispatch_pointer_secondary_down(px, py);
                    if self.core.needs_redraw() {
                        self.window.request_redraw();
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let sy = match delta {
                    MouseScrollDelta::LineDelta(_x, y) => y,
                    MouseScrollDelta::PixelDelta(pos) => (pos.y as f32) / 20.0,
                };
                if sy.abs() > 0.01 {
                    let step = if sy > 0.0 { -20 } else { 20 };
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
                        self.window.request_redraw();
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
                        dispatch(&mut self.core, KeyCode::Space);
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
                    self.window.request_redraw();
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
                    self.window.request_redraw();
                }
            }
            WindowEvent::ThemeChanged(theme) => {
                let dark = matches!(theme, WinitTheme::Dark);
                if self.core.dispatch_event(InputEvent::SystemThemeChanged { dark }) {
                    self.window.request_redraw();
                }
            }
            WindowEvent::HoveredFile(_) => {
                let (x, y) = self.cursor_pos;
                if self.core.dispatch_file_hover(x, y) {
                    self.window.request_redraw();
                }
            }
            WindowEvent::HoveredFileCancelled => {
                if self.core.dispatch_file_hover_cancelled() {
                    self.window.request_redraw();
                }
            }
            WindowEvent::DroppedFile(path) => {
                // 缓冲同批次拖入的多个文件，待本轮 OS 事件批末合并为单次原子 `FileDropEvent` 派发
                self.pending_drop_pos = self.cursor_pos;
                self.pending_dropped_files.push(path);
                self.window.request_redraw();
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
                    self.window.request_redraw();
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
                    self.window.request_redraw();
                }
            }
            WindowEvent::Occluded(occ) => {
                #[cfg(feature = "gpu")]
                {
                    self.window_occluded = occ;
                    if occ {
                        self.gpu_retry_not_before = None;
                    } else if self.pending_gpu_full_repaint || !self.pending_gpu_damage.is_empty() {
                        self.gpu_present_retry_streak = 0;
                        self.gpu_retry_not_before = None;
                        self.window.request_redraw();
                    }
                }
                #[cfg(not(feature = "gpu"))]
                let _ = occ;
            }
            WindowEvent::RedrawRequested => {
                // 若存在刚刚到达的文件拖放批次，先原子派发再渲染本帧
                let _ = self.flush_pending_file_drops();
                let inner = self.window.inner_size();
                if inner.width == 0 || inner.height == 0 {
                    return false;
                }
                if inner.width as usize != self.phys_w || inner.height as usize != self.phys_h {
                    self.sync_window_dimensions(inner.width, inner.height, None);
                }

                let now = Instant::now();
                let raw_dt = now.duration_since(self.last_tick).as_millis();
                let nominal_dt: u16 = if self.driver.backend().is_gpu() { 8 } else { 16 };
                let dt_ms: u16 = if raw_dt > 50 {
                    nominal_dt
                } else {
                    (raw_dt as u16).clamp(1, 33)
                };
                self.last_tick = now;

                let force = self.force_present_once;
                self.force_present_once = false;
                let _ = self.render_and_present_frame(dt_ms, false, force);

                if !self.window_shown {
                    self.window.set_visible(true);
                    self.window_shown = true;
                }
            }
            _ => {}
        }
        false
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

        let mut slot = WinitWindowSlot {
            app_id,
            title: options.title,
            logical_w,
            logical_h,
            phys_w,
            phys_h,
            scale_factor,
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
            surface: None,
            window: win.clone(),
            window_shown: false,
            force_present_once: false,
            last_window_theme_dark: Some(initial_dark),
            cursor_pos: (0, 0),
            mouse_down: false,
            last_tick: Instant::now(),
            last_ime_area: None,
            last_cursor: CursorShape::Default,
            pending_dropped_files: Vec::new(),
            pending_drop_pos: (0, 0),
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
        let _ = slot.render_and_present_frame(16, defer_visible, true);

        if defer_visible {
            win.set_visible(true);
            win.focus_window();
            slot.window_shown = true;
            slot.force_present_once = true;
            win.request_redraw();
        } else {
            slot.window_shown = true;
            win.request_redraw();
        }

        self.app_id_to_winit.insert(app_id, winit_id);
        self.slots.insert(winit_id, slot);
    }

    /// 消费并执行所有运行期跨窗口控制指令（动态打开新窗、关闭指定窗、动态改标题）。
    fn process_window_commands(&mut self, event_loop: &ActiveEventLoop) {
        let cmds = self.window_cmds.drain();
        for cmd in cmds {
            match cmd {
                WindowCommand::Open(built) => {
                    self.spawn_window(event_loop, built);
                }
                WindowCommand::Close(app_id) => {
                    if let Some(winit_id) = self.app_id_to_winit.remove(&app_id) {
                        self.slots.remove(&winit_id);
                    }
                    if self.slots.is_empty() && self.pending_spawn.is_empty() {
                        event_loop.exit();
                        return;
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
            }
        }
    }

    /// 将跨窗口共享 `Signal<T>` 产生的脏标同步至所有存活窗口，确保窗口 A 改信号后窗口 B 立即重绘。
    fn sync_cross_window_signals(&mut self) {
        for slot in self.slots.values_mut() {
            slot.core.flush_signal_dirty_pods();
            let _ = slot.core.poll_async_tasks();
            if slot.core.needs_redraw() {
                slot.window.request_redraw();
            }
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
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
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
            if let Some(removed) = self.slots.remove(&window_id) {
                self.app_id_to_winit.remove(&removed.app_id);
            }
            if self.slots.is_empty() && self.pending_spawn.is_empty() {
                event_loop.exit();
                return;
            }
        }

        // 处理本次交互中可能触发的 `acx.open_window` / `close_window` / `set_window_title` 及跨窗共享信号更新
        self.process_window_commands(event_loop);
        if self.slots.len() > 1 {
            self.sync_cross_window_signals();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.window_cmds.has_pending() {
            self.process_window_commands(event_loop);
        }
        if self.slots.is_empty() {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }

        let now = Instant::now();
        let mut earliest_deadline: Option<Instant> = None;

        for slot in self.slots.values_mut() {
            // 将本轮 OS 事件批末缓冲的多文件拖放合并派发
            let _ = slot.flush_pending_file_drops();
            let _ = slot.core.poll_async_tasks();

            let sz = slot.window.inner_size();
            let minimized = sz.width == 0
                || sz.height == 0
                || slot.window.is_minimized() == Some(true);
            #[cfg(feature = "gpu")]
            let occluded = slot.window_occluded;
            #[cfg(not(feature = "gpu"))]
            let occluded = false;

            if minimized || occluded {
                #[cfg(feature = "gpu")]
                {
                    slot.gpu_retry_not_before = None;
                }
                continue;
            }

            #[cfg(feature = "gpu")]
            if let Some(retry_at) = slot.gpu_retry_not_before {
                if now >= retry_at {
                    slot.gpu_retry_not_before = None;
                    slot.window.request_redraw();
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
                continue;
            }

            let frame_interval = Duration::from_millis(if slot.driver.backend().is_gpu() {
                8
            } else {
                16
            });
            let next_frame = slot.last_tick + frame_interval;
            let deadline = if now >= next_frame {
                slot.window.request_redraw();
                now + frame_interval
            } else {
                next_frame
            };
            earliest_deadline = Some(match earliest_deadline {
                Some(cur) => cur.min(deadline),
                None => deadline,
            });
        }

        match earliest_deadline {
            Some(deadline) => event_loop.set_control_flow(ControlFlow::WaitUntil(deadline)),
            None => event_loop.set_control_flow(ControlFlow::Wait),
        }
    }
}
