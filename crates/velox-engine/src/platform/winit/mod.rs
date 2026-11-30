//! 跨平台桌面窗口与事件驱动平台后端 `velox_engine::platform::winit`（Windows / macOS / Linux Wayland）。
//!
//! 模块职责划分：
//! - `mod`：[`WinitPlatform`]（及兼容别名 [`DesktopWindowRunner`]）对外构建器与 [`Platform`] / [`PlatformSurface`] 实现；
//! - `policy`：帧调度步长、尺寸合并、隐身显存回收、托盘焦点切换判定与 `VELOX_FRAME_TRACE` 统计；
//! - `slot`：`WinitWindowSlot` 单窗口显示表面（`softbuffer` / `wgpu` 热升舱）、帧提交与 DPI/IME/光标同步；
//! - `events`：单窗口原生输入事件分发与无边框 CSD 八向缩放/拖拽/系统菜单交互；
//! - `handler`：`WinitAppHandler` 多窗口应用宿主与原生事件循环调度；
//! - `tray`：原生系统托盘控制器；
//! - `nested`：[`run_nested_compositor_window`] 自定义合成器嵌套窗口宿主。

#[cfg(feature = "winit")]
mod events;
#[cfg(feature = "winit")]
mod handler;
pub mod multi_window;
mod nested;
#[cfg(feature = "winit")]
mod policy;
#[cfg(feature = "winit")]
mod slot;
#[cfg(feature = "winit")]
mod tray;

use std::eprintln;
use std::string::String;
use std::time::{Duration, Instant};

#[cfg(feature = "winit")]
use winit::event_loop::EventLoop;

#[cfg(feature = "winit")]
use handler::{WinitAppHandler, WinitUserEvent};
pub use multi_window::{
    CsdConfig, CsdHitZone, DetachedDockPanel, DockZone, MultiWindowId, MultiWindowManager,
    MultiWindowSpec, WindowRole, WindowSession,
};
pub use nested::run_nested_compositor_window;
pub use super::shm_driver::{
    write_uncompressed_png, ShmSlot, ShmSurfaceDriver, SoftwareSurfaceDriver, WaylandSurfaceDriver,
    WlBuffer, WlSurface,
};
use crate::prelude::*;

/// 桌面窗口运行器兼容别名。
pub type DesktopWindowRunner = WinitPlatform;

/// 基于 `winit` + `softbuffer` 的跨平台桌面窗口平台（支持 Linux Wayland、Windows、macOS）。
///
/// 实现 [`Platform`] 与 [`PlatformSurface`] 特征。
pub struct WinitPlatform {
    title: String,
    width: usize,
    height: usize,
    dpi_scale: usize,
    dpi_scale_explicit: bool,
    start_instant: Instant,
    driver: SoftwareSurfaceDriver,
    wl_surface: WlSurface,
}

impl WinitPlatform {
    /// 创建指定标题与逻辑尺寸 `(width, height)` 的跨平台 `WinitPlatform` 窗口运行器。
    pub fn new(title: impl Into<String>, width: usize, height: usize) -> Self {
        let dpi_scale = 2;
        Self {
            title: title.into(),
            width,
            height,
            dpi_scale,
            dpi_scale_explicit: false,
            start_instant: Instant::now(),
            driver: SoftwareSurfaceDriver::new(width * dpi_scale, height * dpi_scale),
            wl_surface: WlSurface::new(),
        }
    }

    /// 设置 HiDPI 缩放倍数（`1` 为原始像素，`2` 为 2× 高清矢量光栅化）。
    pub fn with_dpi_scale(mut self, scale: usize) -> Self {
        self.dpi_scale = scale.max(1);
        self.dpi_scale_explicit = true;
        self.driver
            .resize(self.width * self.dpi_scale, self.height * self.dpi_scale);
        self
    }

    /// 配置桌面渲染后端类型（默认采用 [`super::DesktopRenderBackend::default_desktop`]，即优先 `Wgpu` 2D SDF GPU 后端）。
    #[inline]
    pub fn with_backend(mut self, backend: super::DesktopRenderBackend) -> Self {
        self.driver.set_backend(backend);
        self
    }

    /// 动态切换桌面渲染后端类型。
    #[inline]
    pub fn set_backend(&mut self, backend: super::DesktopRenderBackend) {
        self.driver.set_backend(backend);
    }

    /// 返回当前激活的桌面渲染后端类型。
    #[inline]
    pub const fn backend(&self) -> super::DesktopRenderBackend {
        self.driver.backend()
    }

    /// 返回内部表面驱动器只读引用（用于检查单槽原位复用与局部光栅化脏矩形）。
    #[inline]
    pub const fn driver(&self) -> &SoftwareSurfaceDriver {
        &self.driver
    }

    /// 启动基于 `winit::event_loop::EventLoop` + `softbuffer` / `wgpu` 的原生跨平台单窗口事件循环
    /// （同时支持运行期通过 `ActionScope::open_window` 动态打开额外原生窗口）。
    pub fn run(self, mut core: VeloxEngine, scroll_list_id: Option<u32>) {
        let defaults = crate::app::AppWindowDefaults {
            theme: core.theme(),
            locale: Some(core.locale()),
            backend: self.driver.backend(),
            dpi_scale: if self.dpi_scale_explicit {
                Some(self.dpi_scale)
            } else {
                None
            },
            ..crate::app::AppWindowDefaults::default()
        };
        let window_cmds = crate::app::WindowCommandQueue::new(defaults);
        let id = window_cmds.alloc_id();
        core.attach_window_context(id, window_cmds.clone());

        let mut options = crate::app::WindowOptions::new(self.title)
            .size(
                self.width.clamp(1, i16::MAX as usize) as i16,
                self.height.clamp(1, i16::MAX as usize) as i16,
            )
            .backend(self.driver.backend());
        if self.dpi_scale_explicit {
            options = options.dpi_scale(self.dpi_scale);
        }
        if let Some(scroll_id) = scroll_list_id {
            options = options.scroll_list_id(scroll_id);
        }

        Self::run_windows(
            std::vec![crate::app::BuiltWindow {
                id,
                options,
                engine: core,
            }],
            window_cmds,
        );
    }

    /// 启动原生跨平台多窗口事件循环（共享单一 `wgpu::Device` / `Queue` / 磁盘 PSO 缓存与跨窗 `Signal` 同步，
    /// 并支持运行期通过 `ActionScope::open_window` / `close_window` / `set_window_title` 动态管理窗口）。
    pub(crate) fn run_windows(
        windows: std::vec::Vec<crate::app::BuiltWindow>,
        window_cmds: crate::app::WindowCommandQueue,
    ) {
        Self::run_windows_with_tray(windows, window_cmds, None, None);
    }

    /// 启动原生跨平台多窗口 + 系统托盘事件循环。
    pub(crate) fn run_windows_with_tray(
        mut windows: std::vec::Vec<crate::app::BuiltWindow>,
        window_cmds: crate::app::WindowCommandQueue,
        tray_options: Option<crate::tray::TrayOptions>,
        tray_handler: Option<crate::tray::TrayEventHandler>,
    ) {
        if windows.is_empty() {
            return;
        }
        #[cfg(feature = "winit")]
        {
            // 启动阶段后台线程并行预热系统主字体（CJK 语言下同步预热回退字库）
            #[cfg(not(target_arch = "wasm32"))]
            {
                let preload_cjk = windows.iter().any(|w| {
                    let loc = w.engine.locale();
                    let lang = loc.language();
                    lang == "zh" || lang == "ja" || lang == "ko"
                });
                crate::display::ttf_atlas::spawn_font_preload(preload_cjk);
            }

            let event_loop = match EventLoop::<WinitUserEvent>::with_user_event().build() {
                Ok(el) => el,
                Err(e) => {
                    eprintln!("[velox::platform::winit] 无法初始化显示服务器 EventLoop ({e})，回退至无头验证模式。");
                    for w in &mut windows {
                        let plat = WinitPlatform::new(
                            w.options.title.clone(),
                            w.options.width.max(1) as usize,
                            w.options.height.max(1) as usize,
                        )
                        .with_backend(
                            w.options
                                .backend
                                .unwrap_or_else(super::DesktopRenderBackend::default_desktop),
                        );
                        plat.run_headless(&mut w.engine, 10);
                    }
                    return;
                }
            };
            event_loop.listen_device_events(winit::event_loop::DeviceEvents::Never);

            let proxy = event_loop.create_proxy();
            {
                let wake_proxy = proxy.clone();
                window_cmds.set_waker(std::sync::Arc::new(move || {
                    let _ = wake_proxy.send_event(WinitUserEvent::WakeAsync);
                }));
            }

            // 只要任一初始窗口或默认配置启用 GPU 后端，即在后台线程并发初始化共享的 PreparedWgpuContext，
            // 供主窗口与后续所有动态打开的子窗口零重复设备初始化复用。
            #[cfg(feature = "gpu")]
            let wants_gpu = windows.iter().any(|w| {
                w.options
                    .backend
                    .unwrap_or_else(super::DesktopRenderBackend::default_desktop)
                    .is_gpu()
            }) || window_cmds.defaults().backend.is_gpu();
            #[cfg(feature = "gpu")]
            let gpu_warmup_in_flight = if wants_gpu {
                let gpu_proxy = proxy.clone();
                std::thread::Builder::new()
                    .name(String::from("velox-gpu-warmup"))
                    .stack_size(512 * 1024)
                    .spawn(move || {
                        let prepared = crate::renderers::wgpu::PreparedWgpuContext::init_headless();
                        let _ = gpu_proxy.send_event(WinitUserEvent::GpuReady(prepared));
                    })
                    .is_ok()
            } else {
                false
            };

            let app = std::boxed::Box::new(WinitAppHandler::new(
                windows,
                window_cmds,
                proxy,
                tray_options,
                tray_handler,
                #[cfg(feature = "gpu")]
                gpu_warmup_in_flight,
            ));

            run_winit_event_loop(event_loop, app);
        }
        #[cfg(not(feature = "winit"))]
        {
            let _ = (window_cmds, tray_options, tray_handler);
            eprintln!("[velox::platform::winit] 未启用 winit 特性，以无头模式步进 10 帧。");
            for w in &mut windows {
                let plat = WinitPlatform::new(
                    w.options.title.clone(),
                    w.options.width.max(1) as usize,
                    w.options.height.max(1) as usize,
                )
                .with_backend(
                    w.options
                        .backend
                        .unwrap_or_else(super::DesktopRenderBackend::default_desktop),
                );
                plat.run_headless(&mut w.engine, 10);
            }
        }
    }

    /// 无头模式运行指定帧数（用于 CI 或无显示服务器环境验证）。
    pub fn run_headless(&self, core: &mut VeloxEngine, frames: usize) {
        let scale = self.dpi_scale.max(1);
        core.set_dpi_scale(scale as i16);
        let mut driver = SoftwareSurfaceDriver::new(self.width * scale, self.height * scale)
            .with_backend(self.driver.backend());
        let mut wl_surface = WlSurface::new();
        for _ in 0..frames {
            if let Some(id) = wl_surface.attached_buffer_id {
                driver.release_buffer(id);
            }
            let _ = driver.flush_frame_dt(core, &mut wl_surface, 16);
        }
    }

    /// 渲染一帧并将前台 `Xrgb8888` 像素缓冲保存为无损 PNG 图像文件。
    pub fn render_to_png(&self, core: &mut VeloxEngine, path: &str) -> std::io::Result<()> {
        let scale = self.dpi_scale.max(1);
        core.set_dpi_scale(scale as i16);
        // 强制将当前已完成动画步进的完整帧重新提交给全新离屏驱动，避免引擎处于 0% CPU 休眠态时产出空缓冲
        core.force_full_repaint();
        let phys_w = self.width * scale;
        let phys_h = self.height * scale;
        let mut driver =
            SoftwareSurfaceDriver::new(phys_w, phys_h).with_backend(self.driver.backend());
        let mut wl_surface = WlSurface::new();
        driver.flush_frame_dt(core, &mut wl_surface, 16);
        write_uncompressed_png(path, phys_w, phys_h, driver.front_pixels())
    }
}


#[cfg(feature = "winit")]
#[inline(never)]
fn run_winit_event_loop(
    event_loop: EventLoop<WinitUserEvent>,
    mut app: std::boxed::Box<WinitAppHandler>,
) {
    let _ = event_loop.run_app(&mut *app);
}

impl PlatformSurface for WinitPlatform {
    #[inline(always)]
    fn surface_size(&self) -> (i16, i16) {
        (self.width as i16, self.height as i16)
    }

    fn flush_frame_dt(&mut self, engine: &mut VeloxEngine, dt_ms: u16) -> FlushReport {
        engine.set_dpi_scale(self.dpi_scale.max(1) as i16);
        if let Some(old_id) = self.wl_surface.attached_buffer_id {
            self.driver.release_buffer(old_id);
        }
        if self
            .driver
            .flush_frame_dt(engine, &mut self.wl_surface, dt_ms)
        {
            let rects = self.wl_surface.committed_damage.len();
            let px: usize = self
                .wl_surface
                .committed_damage
                .iter()
                .map(|r| (r.w.max(0) as usize) * (r.h.max(0) as usize))
                .sum();
            FlushReport::with_engine(rects, 1, px, engine)
        } else {
            FlushReport::default()
        }
    }
}

impl Platform for WinitPlatform {
    #[inline]
    fn duration_since_start(&self) -> Duration {
        self.start_instant.elapsed()
    }

    fn step_platform(&mut self, engine: &mut VeloxEngine, dt_ms: u16) -> PlatformControlFlow {
        let report = self.flush_frame_dt(engine, dt_ms);
        if report.has_updates() || engine.needs_redraw() {
            PlatformControlFlow::Poll
        } else {
            PlatformControlFlow::Wait
        }
    }

    fn run_event_loop(self, engine: VeloxEngine) {
        self.run(engine, None);
    }
}
