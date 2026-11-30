//! 极简桌面应用启动层 `velox_engine::app`（参照 `gpui-kit` 启动范式，原生支持多窗口）。
//!
//! 让桌面端启动代码精简到极致（仅需数行，支持启动时打开多个原生窗口，亦可在运行期任意回调内动态开关窗口）：
//! ```no_run
//! use velox_engine::prelude::*;
//!
//! struct HelloWorld;
//! impl View for HelloWorld {
//!     fn render<'a>(&mut self, cx: &'a mut Scope<Self>) -> Element<'a> {
//!         div().size_full().items_center().justify_center().child(cx, text("Hello, World!")).into_element(cx)
//!     }
//! }
//!
//! fn main() {
//!     velox_engine::app::application().run(|cx| {
//!         velox_engine::app::init(cx);
//!         velox_engine::app::open_window(
//!             WindowOptions::new("Hello Velox").size(480, 320),
//!             cx,
//!             |cx| cx.new(|_| HelloWorld),
//!         )
//!         .expect("Failed to open window");
//!     });
//! }
//! ```

use core::fmt;
use std::string::String;
use std::sync::{Arc, Mutex};
use std::vec::Vec;

use crate::async_rt::{NativeStdScheduler, SchedulerBackend, Task};
use crate::element::View;
use crate::engine::VeloxEngine;
use crate::i18n::{DynamicCatalog, Locale, StaticCatalog};
use crate::platform::winit::WinitPlatform;
use crate::platform::DesktopRenderBackend;
use crate::pod::{CoreTheme, Handle};

/// 应用级原生窗口唯一标识符（多窗口模式下在启动回调、事件回调与宿主事件循环间稳定标识每个窗口）。
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct AppWindowId(pub u32);

/// 窗口打开与初始化过程中的错误类型。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum AppError {
    /// 保留的兼容错误变体（当前已全面支持多窗口，正常情况下不会触发）。
    WindowAlreadyOpen,
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WindowAlreadyOpen => {
                write!(f, "primary window has already been opened in this AppContext")
            }
        }
    }
}

impl std::error::Error for AppError {}

/// 桌面窗口创建配置项（参照 `gpui-kit` `WindowOptions`）。
#[derive(Clone, Debug)]
pub struct WindowOptions {
    /// 窗口标题。
    pub title: String,
    /// 初始逻辑宽度（像素，默认 `960`）。
    pub width: i16,
    /// 初始逻辑高度（像素，默认 `640`）。
    pub height: i16,
    /// 可选窗口级主题覆盖（未指定时继承 [`Application`] 全局主题，默认暗色）。
    pub theme: Option<CoreTheme>,
    /// 可选窗口级语言区域覆盖（未指定时继承 [`Application`] 全局语言）。
    pub locale: Option<Locale>,
    /// 可选固定 HiDPI 缩放倍率（`None` 时自动跟随操作系统缩放）。
    pub dpi_scale: Option<usize>,
    /// 桌面渲染后端（默认 [`DesktopRenderBackend::default_desktop`]）。
    pub backend: Option<DesktopRenderBackend>,
    /// 可选默认滚轮回退目标列表 ID。
    pub scroll_list_id: Option<u32>,
    /// 是否显示操作系统原生标题栏与边框（默认 `true`；设为 `false` 可隐藏系统默认标题栏并使用客户端自绘自定义标题栏 CSD）。
    pub decorations: bool,
    /// 无边框模式（`decorations == false`）下可拖拽移动/双击最大化/右键系统菜单的自定义标题栏高度（逻辑像素，默认 `36`）。
    pub titlebar_height: i16,
}

impl Default for WindowOptions {
    fn default() -> Self {
        Self {
            title: String::from("Velox Application"),
            width: 960,
            height: 640,
            theme: None,
            locale: None,
            dpi_scale: None,
            backend: None,
            scroll_list_id: None,
            decorations: true,
            titlebar_height: 36,
        }
    }
}

impl WindowOptions {
    /// 使用指定窗口标题创建默认尺寸（`960x640`）的窗口配置。
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            ..Self::default()
        }
    }

    /// 设置窗口标题。
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// 设置窗口初始逻辑宽高 `(width, height)`。
    #[inline]
    pub const fn size(mut self, width: i16, height: i16) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    /// 设置窗口初始主题。
    #[inline]
    pub const fn theme(mut self, theme: CoreTheme) -> Self {
        self.theme = Some(theme);
        self
    }

    /// 设置窗口初始语言区域。
    #[inline]
    pub const fn locale(mut self, locale: Locale) -> Self {
        self.locale = Some(locale);
        self
    }

    /// 显式锁定 HiDPI 缩放倍率（如 `1` / `2`）。
    #[inline]
    pub const fn dpi_scale(mut self, scale: usize) -> Self {
        self.dpi_scale = Some(scale);
        self
    }

    /// 配置渲染后端（GPU 或 Software）。
    #[inline]
    pub const fn backend(mut self, backend: DesktopRenderBackend) -> Self {
        self.backend = Some(backend);
        self
    }

    /// 使用内置多线程软件光栅渲染器。
    #[inline]
    pub const fn software(mut self) -> Self {
        self.backend = Some(DesktopRenderBackend::Software);
        self
    }

    /// 使用硬件加速 `wgpu` 2D SDF 渲染器。
    #[inline]
    pub const fn gpu(mut self) -> Self {
        self.backend = Some(DesktopRenderBackend::Wgpu);
        self
    }

    /// 设置是否显示操作系统原生标题栏与窗口装饰（设为 `false` 即启用客户端自定义标题栏 CSD）。
    #[inline]
    pub const fn decorations(mut self, decorations: bool) -> Self {
        self.decorations = decorations;
        self
    }

    /// 隐藏操作系统默认标题栏与边框（等同于 `.decorations(false)`，自动启用标题栏拖拽、双击最大化与八向边缘缩放）。
    #[inline]
    pub const fn borderless(mut self) -> Self {
        self.decorations = false;
        self
    }

    /// 设置无边框模式下的自定义标题栏高度（逻辑像素，用于空白区拖拽与双击最大化命中测试）。
    #[inline]
    pub const fn titlebar_height(mut self, height: i16) -> Self {
        self.titlebar_height = if height > 0 { height } else { 0 };
        self
    }

    /// 绑定未命中滚动容器时的回退滚动列表 ID。
    #[inline]
    pub const fn scroll_list_id(mut self, id: u32) -> Self {
        self.scroll_list_id = Some(id);
        self
    }
}

/// 已打开窗口的类型化根视图句柄（同时携带应用级 [`AppWindowId`] 供跨窗口控制）。
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct WindowHandle<V> {
    id: AppWindowId,
    root: Handle<V>,
}

impl<V> WindowHandle<V> {
    /// 获取该窗口的应用级唯一标识符 [`AppWindowId`]。
    #[inline(always)]
    pub const fn id(&self) -> AppWindowId {
        self.id
    }

    /// 获取窗口根视图的强类型 [`Handle<V>`]。
    #[inline(always)]
    pub const fn root(&self) -> Handle<V> {
        self.root
    }
}

/// 窗口初始化闭包上下文（在 [`open_window`] 回调中提供 `cx.new(|cx| ...)` 与子视图挂载能力）。
pub struct WindowContext<'a> {
    window_id: AppWindowId,
    engine: &'a mut VeloxEngine,
}

impl<'a> WindowContext<'a> {
    /// 获取当前正在初始化窗口的应用级 [`AppWindowId`]。
    #[inline(always)]
    pub const fn window_id(&self) -> AppWindowId {
        self.window_id
    }

    /// 构造并挂载窗口根视图（参照 `gpui-kit` `|cx| cx.new(|_| Example)` 写法）。
    #[inline]
    pub fn new<V: View>(&mut self, build: impl FnOnce(&mut Self) -> V) -> Handle<V> {
        let view = build(self);
        self.engine.mount_root(view)
    }

    /// 注册一个独立的子视图（L2 局部重排边界），返回其 [`Handle<V>`]。
    #[inline]
    pub fn insert_view<V: View>(&mut self, view: V) -> Handle<V> {
        self.engine.insert_view(view)
    }

    /// 直接挂载已构造好的根视图实例。
    #[inline]
    pub fn mount_root<V: View>(&mut self, view: V) -> Handle<V> {
        self.engine.mount_root(view)
    }

    /// 获取当前窗口绑定的 [`VeloxEngine`] 只读引用。
    #[inline(always)]
    pub fn engine(&self) -> &VeloxEngine {
        self.engine
    }

    /// 获取当前窗口绑定的 [`VeloxEngine`] 可变引用（可用于挂载复合子视图、设置初始状态或派生启动任务）。
    #[inline(always)]
    pub fn engine_mut(&mut self) -> &mut VeloxEngine {
        self.engine
    }

    /// 返回当前引擎绑定的调度器名称。
    #[inline]
    pub fn scheduler_name(&self) -> &'static str {
        self.engine.scheduler_name()
    }

    /// 在窗口初始化阶段为指定视图派生启动期前景异步任务。
    #[inline]
    pub fn spawn_for<V, T, F, Fut>(&mut self, handle: Handle<V>, f: F) -> Task<T>
    where
        V: View,
        T: 'static,
        F: FnOnce(Handle<V>, crate::async_rt::AsyncApp) -> Fut,
        Fut: core::future::Future<Output = T> + 'static,
    {
        self.engine.spawn_for(handle, f)
    }
}

/// 无头构建完成后返回的已初始化窗口与引擎（供自动化测试、`--headless`、`--save-png` 及原生多窗口宿主共用）。
pub struct BuiltWindow {
    pub id: AppWindowId,
    pub options: WindowOptions,
    pub engine: VeloxEngine,
}

/// 应用级默认窗口继承配置（供运行期通过 `ActionScope::open_window` 动态创建的新窗口自动继承）。
#[derive(Clone)]
pub(crate) struct AppWindowDefaults {
    pub(crate) scheduler: Arc<dyn SchedulerBackend>,
    pub(crate) theme: CoreTheme,
    pub(crate) locale: Option<Locale>,
    pub(crate) static_catalog: Option<&'static StaticCatalog>,
    pub(crate) dynamic_catalog: Option<Arc<DynamicCatalog>>,
    pub(crate) backend: DesktopRenderBackend,
    pub(crate) dpi_scale: Option<usize>,
}

impl Default for AppWindowDefaults {
    fn default() -> Self {
        Self {
            scheduler: NativeStdScheduler::global(),
            theme: CoreTheme::dark(),
            locale: None,
            static_catalog: None,
            dynamic_catalog: None,
            backend: DesktopRenderBackend::default_desktop(),
            dpi_scale: None,
        }
    }
}

/// 运行期跨窗口控制指令（由 `ActionScope` 排入，由 `winit` 多窗口事件循环或无头测试宿主消费执行）。
#[cfg_attr(not(feature = "winit"), allow(dead_code))]
pub(crate) enum WindowCommand {
    Open(BuiltWindow),
    Close(AppWindowId),
    SetTitle { id: AppWindowId, title: String },
    Minimize(AppWindowId),
    ToggleMaximize(AppWindowId),
    StartDrag(AppWindowId),
    ShowWindowMenu { id: AppWindowId, x: i16, y: i16 },
    ShowWindow(AppWindowId),
    HideWindow(AppWindowId),
    ShowMainWindow,
    HideMainWindow,
    ShowAllWindows,
    HideAllWindows,
    ToggleMainWindow,
    QuitApp,
    SetTray(crate::tray::TrayOptions),
    UpdateTrayTooltip(String),
    UpdateTrayIcon(crate::tray::TrayIcon),
    UpdateTrayMenu(Vec<crate::tray::TrayMenuItem>),
    RemoveTray,
}

struct WindowCommandQueueInner {
    next_id: u32,
    defaults: AppWindowDefaults,
    commands: Vec<WindowCommand>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

/// 线程安全的多窗口控制指令队列（同一应用内的所有窗口共享同一句柄）。
#[derive(Clone)]
pub(crate) struct WindowCommandQueue {
    inner: Arc<Mutex<WindowCommandQueueInner>>,
}

impl WindowCommandQueue {
    pub(crate) fn new(defaults: AppWindowDefaults) -> Self {
        Self {
            inner: Arc::new(Mutex::new(WindowCommandQueueInner {
                next_id: 1,
                defaults,
                commands: Vec::new(),
                wake: None,
            })),
        }
    }

    pub(crate) fn alloc_id(&self) -> AppWindowId {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let id = AppWindowId(guard.next_id);
        guard.next_id = guard.next_id.saturating_add(1).max(1);
        id
    }

    pub(crate) fn update_defaults(&self, defaults: AppWindowDefaults) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.defaults = defaults;
    }

    pub(crate) fn defaults(&self) -> AppWindowDefaults {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.defaults.clone()
    }

    #[cfg_attr(not(feature = "winit"), allow(dead_code))]
    pub(crate) fn set_waker(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.wake = Some(wake);
    }

    pub(crate) fn push(&self, cmd: WindowCommand) {
        let waker = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.commands.push(cmd);
            guard.wake.clone()
        };
        if let Some(w) = waker {
            w();
        }
    }

    pub(crate) fn drain(&self) -> Vec<WindowCommand> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        core::mem::take(&mut guard.commands)
    }

    #[cfg_attr(not(feature = "winit"), allow(dead_code))]
    pub(crate) fn has_pending(&self) -> bool {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        !guard.commands.is_empty()
    }

    /// 构造并排入一个新的运行期窗口（供 `ActionScope::open_window` 与 `AppContext::open_window` 共用）。
    pub(crate) fn build_window<V: View>(
        &self,
        options: WindowOptions,
        build_root: impl FnOnce(&mut WindowContext<'_>) -> Handle<V>,
    ) -> (BuiltWindow, WindowHandle<V>) {
        let defaults = self.defaults();
        let id = self.alloc_id();
        let w = options.width.max(1);
        let h = options.height.max(1);
        let mut engine = VeloxEngine::new(w, h).with_scheduler(Arc::clone(&defaults.scheduler));
        engine.set_theme(options.theme.unwrap_or(defaults.theme));
        if let Some(loc) = options.locale.or(defaults.locale) {
            engine.set_locale(loc);
        }
        if let Some(cat) = defaults.static_catalog {
            engine.set_i18n_catalog(cat);
        }
        if let Some(cat) = &defaults.dynamic_catalog {
            engine.set_dynamic_catalog(Arc::clone(cat));
        }
        engine.attach_window_context(id, self.clone());

        let root = {
            let mut wcx = WindowContext {
                window_id: id,
                engine: &mut engine,
            };
            build_root(&mut wcx)
        };

        let mut merged_opts = options;
        if merged_opts.backend.is_none() {
            merged_opts.backend = Some(defaults.backend);
        }
        if merged_opts.dpi_scale.is_none() {
            merged_opts.dpi_scale = defaults.dpi_scale;
        }

        let built = BuiltWindow {
            id,
            options: merged_opts,
            engine,
        };
        (built, WindowHandle { id, root })
    }
}

/// 应用级启动上下文（传入 [`Application::run`] 回调，支持一次打开任意数量的原生窗口并配置系统托盘）。
pub struct AppContext {
    defaults: AppWindowDefaults,
    window_cmds: WindowCommandQueue,
    windows: Vec<BuiltWindow>,
    tray: Option<crate::tray::TrayOptions>,
    tray_handler: Option<crate::tray::TrayEventHandler>,
}

impl AppContext {
    /// 设置全局默认异步调度器后端（后续打开的窗口将自动继承）。
    pub fn set_scheduler(&mut self, scheduler: Arc<dyn SchedulerBackend>) {
        self.defaults.scheduler = scheduler;
        self.window_cmds.update_defaults(self.defaults.clone());
    }

    /// 返回当前应用配置的异步调度器名称。
    #[inline]
    pub fn scheduler_name(&self) -> &'static str {
        self.defaults.scheduler.name()
    }

    /// 设置全局默认主题。
    #[inline]
    pub fn set_theme(&mut self, theme: CoreTheme) {
        self.defaults.theme = theme;
        self.window_cmds.update_defaults(self.defaults.clone());
    }

    /// 设置全局默认语言区域。
    #[inline]
    pub fn set_locale(&mut self, locale: Locale) {
        self.defaults.locale = Some(locale);
        self.window_cmds.update_defaults(self.defaults.clone());
    }

    /// 注册全局静态多语言翻译词典。
    #[inline]
    pub fn set_i18n_catalog(&mut self, catalog: &'static StaticCatalog) {
        self.defaults.static_catalog = Some(catalog);
        self.window_cmds.update_defaults(self.defaults.clone());
    }

    /// 注册全局动态多语言翻译词典。
    #[inline]
    pub fn set_dynamic_catalog(&mut self, catalog: Arc<DynamicCatalog>) {
        self.defaults.dynamic_catalog = Some(catalog);
        self.window_cmds.update_defaults(self.defaults.clone());
    }

    /// 设置默认桌面渲染后端。
    #[inline]
    pub fn set_backend(&mut self, backend: DesktopRenderBackend) {
        self.defaults.backend = backend;
        self.window_cmds.update_defaults(self.defaults.clone());
    }

    /// 配置应用系统托盘图标、提示文案与右键菜单。
    pub fn set_tray(&mut self, options: crate::tray::TrayOptions) {
        self.tray = Some(options);
    }

    /// 注册系统托盘交互事件回调（单击/双击/右键菜单项点击）。
    pub fn on_tray_event(
        &mut self,
        handler: impl Fn(crate::tray::TrayEvent, &mut crate::tray::TrayActionContext<'_>) + 'static,
    ) {
        self.tray_handler = Some(std::boxed::Box::new(handler));
    }

    /// 返回当前已在初始化回调中注册的窗口数量。
    #[inline]
    pub fn window_count(&self) -> usize {
        self.windows.len()
    }

    /// 打开桌面窗口并挂载根视图（可多次调用以同时启动多个原生窗口）。
    pub fn open_window<V: View>(
        &mut self,
        options: WindowOptions,
        build_root: impl FnOnce(&mut WindowContext<'_>) -> Handle<V>,
    ) -> Result<WindowHandle<V>, AppError> {
        let (built, handle) = self.window_cmds.build_window(options, build_root);
        self.windows.push(built);
        Ok(handle)
    }
}

/// 极简跨平台桌面应用启动构建器（由 [`application`] 创建，原生支持单窗口、多窗口与系统托盘）。
pub struct Application {
    defaults: AppWindowDefaults,
    tray: Option<crate::tray::TrayOptions>,
    tray_handler: Option<crate::tray::TrayEventHandler>,
}

impl Default for Application {
    fn default() -> Self {
        Self::new()
    }
}

impl Application {
    /// 创建一个使用内置零依赖 [`NativeStdScheduler`] 与默认暗色主题的 [`Application`] 构建器。
    pub fn new() -> Self {
        Self {
            defaults: AppWindowDefaults::default(),
            tray: None,
            tray_handler: None,
        }
    }

    /// 注入自定义可插拔异步调度器后端（如 `velox-async` 的 `TokioScheduler::global()` 或 `SmolScheduler::global()`）。
    pub fn with_scheduler(mut self, scheduler: Arc<dyn SchedulerBackend>) -> Self {
        self.defaults.scheduler = scheduler;
        self
    }

    /// 配置应用级默认主题。
    #[inline]
    pub const fn with_theme(mut self, theme: CoreTheme) -> Self {
        self.defaults.theme = theme;
        self
    }

    /// 配置应用级默认语言区域。
    #[inline]
    pub const fn with_locale(mut self, locale: Locale) -> Self {
        self.defaults.locale = Some(locale);
        self
    }

    /// 注册应用级静态多语言翻译目录。
    #[inline]
    pub const fn with_i18n_catalog(mut self, catalog: &'static StaticCatalog) -> Self {
        self.defaults.static_catalog = Some(catalog);
        self
    }

    /// 注册应用级动态多语言翻译目录。
    pub fn with_dynamic_catalog(mut self, catalog: Arc<DynamicCatalog>) -> Self {
        self.defaults.dynamic_catalog = Some(catalog);
        self
    }

    /// 配置应用级默认桌面渲染后端（GPU / Software）。
    #[inline]
    pub const fn with_backend(mut self, backend: DesktopRenderBackend) -> Self {
        self.defaults.backend = backend;
        self
    }

    /// 显式锁定 HiDPI 缩放倍率。
    #[inline]
    pub const fn with_dpi_scale(mut self, scale: usize) -> Self {
        self.defaults.dpi_scale = Some(scale);
        self
    }

    /// 启用并配置应用级系统托盘图标、提示文案与右键菜单。
    pub fn with_tray(mut self, options: crate::tray::TrayOptions) -> Self {
        self.tray = Some(options);
        self
    }

    /// 注册系统托盘交互事件处理器（左键单击、双击与右键菜单点击）。
    pub fn on_tray_event(
        mut self,
        handler: impl Fn(crate::tray::TrayEvent, &mut crate::tray::TrayActionContext<'_>) + 'static,
    ) -> Self {
        self.tray_handler = Some(std::boxed::Box::new(handler));
        self
    }

    fn into_context(self) -> AppContext {
        let window_cmds = WindowCommandQueue::new(self.defaults.clone());
        AppContext {
            defaults: self.defaults,
            window_cmds,
            windows: Vec::new(),
            tray: self.tray,
            tray_handler: self.tray_handler,
        }
    }

    /// 以无头模式执行应用初始化回调并返回首个已配置好的 [`BuiltWindow`]（兼容单窗口测试与 `--headless`）。
    pub fn build_headless(self, setup: impl FnOnce(&mut AppContext)) -> Option<BuiltWindow> {
        let mut windows = self.build_headless_windows(setup);
        if windows.is_empty() {
            None
        } else {
            Some(windows.remove(0))
        }
    }

    /// 以无头模式执行应用初始化回调并返回全部已打开的 [`BuiltWindow`] 列表（专供多窗口集成测试与无头验证）。
    pub fn build_headless_windows(self, setup: impl FnOnce(&mut AppContext)) -> Vec<BuiltWindow> {
        let mut cx = self.into_context();
        setup(&mut cx);
        cx.windows
    }

    /// 以无头多窗口宿主模式构建应用（完整模拟运行期窗口开关、标题修改、系统托盘事件与跨窗信号同步）。
    pub fn build_headless_multi(self, setup: impl FnOnce(&mut AppContext)) -> HeadlessMultiWindowApp {
        let mut cx = self.into_context();
        setup(&mut cx);
        let hidden_windows = Vec::new();
        HeadlessMultiWindowApp {
            windows: cx.windows,
            window_cmds: cx.window_cmds,
            tray: cx.tray,
            tray_handler: cx.tray_handler,
            hidden_windows,
            quit_requested: false,
        }
    }

    /// 启动桌面应用主事件循环：执行 `setup` 打开一个或多个原生窗口，并接管多窗口 `winit` 事件循环、运行期窗口指令与系统托盘。
    pub fn run(self, setup: impl FnOnce(&mut AppContext)) {
        let mut cx = self.into_context();
        setup(&mut cx);
        if cx.windows.is_empty() {
            return;
        }
        WinitPlatform::run_windows_with_tray(
            cx.windows,
            cx.window_cmds,
            cx.tray,
            cx.tray_handler,
        );
    }
}

/// 确定性无头多窗口应用宿主（供 CI、自动化测试与无显示器环境验证多窗口动态开关、系统托盘与跨窗 `Signal` 同步）。
pub struct HeadlessMultiWindowApp {
    windows: Vec<BuiltWindow>,
    window_cmds: WindowCommandQueue,
    tray: Option<crate::tray::TrayOptions>,
    tray_handler: Option<crate::tray::TrayEventHandler>,
    hidden_windows: Vec<AppWindowId>,
    quit_requested: bool,
}

impl HeadlessMultiWindowApp {
    /// 返回当前存活窗口数量。
    #[inline]
    pub fn window_count(&self) -> usize {
        self.windows.len()
    }

    /// 返回当前激活的系统托盘配置（未设置或已移除时返回 `None`）。
    #[inline]
    pub fn tray_options(&self) -> Option<&crate::tray::TrayOptions> {
        self.tray.as_ref()
    }

    /// 判断指定窗口当前是否处于可见状态（存活且未被隐藏至托盘）。
    #[inline]
    pub fn is_window_visible(&self, id: AppWindowId) -> bool {
        self.windows.iter().any(|w| w.id == id) && !self.hidden_windows.contains(&id)
    }

    /// 是否已收到显式退出应用请求（`TrayActionContext::quit` / `ActionScope::quit_app`）。
    #[inline]
    pub const fn quit_requested(&self) -> bool {
        self.quit_requested
    }

    /// 模拟用户点击指定窗口的系统关闭按钮（若托盘开启 `hide_on_close` 则隐藏主窗而非销毁）。
    pub fn request_close_window(&mut self, id: AppWindowId) {
        let hide_on_close = self.tray.as_ref().is_some_and(|t| t.hide_on_close);
        let is_primary = self.windows.first().is_some_and(|w| w.id == id);
        if hide_on_close && is_primary {
            if !self.hidden_windows.contains(&id) {
                self.hidden_windows.push(id);
            }
        } else {
            self.windows.retain(|w| w.id != id);
            self.hidden_windows.retain(|&h| h != id);
        }
    }

    /// 模拟操作系统派发一次系统托盘事件（单击 / 双击 / 菜单项点击），并立即消费回调产生的窗口与托盘指令。
    pub fn dispatch_tray_event(&mut self, event: crate::tray::TrayEvent) -> usize {
        if let Some(handler) = &self.tray_handler {
            let mut tcx = crate::tray::TrayActionContext::new(&self.window_cmds);
            handler(event, &mut tcx);
        }
        self.process_window_commands()
    }

    /// 只读访问全部存活窗口切片。
    #[inline]
    pub fn windows(&self) -> &[BuiltWindow] {
        &self.windows
    }

    /// 可变访问全部存活窗口切片。
    #[inline]
    pub fn windows_mut(&mut self) -> &mut [BuiltWindow] {
        &mut self.windows
    }

    /// 按 [`AppWindowId`] 查找窗口只读引用。
    pub fn window(&self, id: AppWindowId) -> Option<&BuiltWindow> {
        self.windows.iter().find(|w| w.id == id)
    }

    /// 按 [`AppWindowId`] 查找窗口可变引用。
    pub fn window_mut(&mut self, id: AppWindowId) -> Option<&mut BuiltWindow> {
        self.windows.iter_mut().find(|w| w.id == id)
    }

    /// 处理全部待执行的运行期窗口与系统托盘指令，返回本次处理的指令数。
    pub fn process_window_commands(&mut self) -> usize {
        let cmds = self.window_cmds.drain();
        let count = cmds.len();
        for cmd in cmds {
            match cmd {
                WindowCommand::Open(built) => self.windows.push(built),
                WindowCommand::Close(id) => {
                    self.request_close_window(id);
                }
                WindowCommand::SetTitle { id, title } => {
                    if let Some(w) = self.window_mut(id) {
                        w.options.title = title;
                    }
                }
                WindowCommand::Minimize(_)
                | WindowCommand::ToggleMaximize(_)
                | WindowCommand::StartDrag(_)
                | WindowCommand::ShowWindowMenu { .. } => {}
                WindowCommand::ShowWindow(id) => {
                    self.hidden_windows.retain(|&h| h != id);
                }
                WindowCommand::HideWindow(id) => {
                    if self.windows.iter().any(|w| w.id == id) && !self.hidden_windows.contains(&id)
                    {
                        self.hidden_windows.push(id);
                    }
                }
                WindowCommand::ShowMainWindow => {
                    if let Some(primary) = self.windows.first().map(|w| w.id) {
                        self.hidden_windows.retain(|&h| h != primary);
                    }
                }
                WindowCommand::HideMainWindow => {
                    if let Some(primary) = self.windows.first().map(|w| w.id) {
                        if !self.hidden_windows.contains(&primary) {
                            self.hidden_windows.push(primary);
                        }
                    }
                }
                WindowCommand::ShowAllWindows => {
                    self.hidden_windows.clear();
                }
                WindowCommand::HideAllWindows => {
                    self.hidden_windows = self.windows.iter().map(|w| w.id).collect();
                }
                WindowCommand::ToggleMainWindow => {
                    if let Some(primary) = self.windows.first().map(|w| w.id) {
                        if self.hidden_windows.contains(&primary) {
                            self.hidden_windows.retain(|&h| h != primary);
                        } else {
                            self.hidden_windows.push(primary);
                        }
                    }
                }
                WindowCommand::QuitApp => {
                    self.quit_requested = true;
                    self.tray = None;
                    self.windows.clear();
                    self.hidden_windows.clear();
                }
                WindowCommand::SetTray(opts) => {
                    self.tray = Some(opts);
                }
                WindowCommand::UpdateTrayTooltip(tip) => {
                    if let Some(t) = &mut self.tray {
                        t.tooltip = tip;
                    }
                }
                WindowCommand::UpdateTrayIcon(icon) => {
                    if let Some(t) = &mut self.tray {
                        t.icon = icon;
                    }
                }
                WindowCommand::UpdateTrayMenu(menu) => {
                    if let Some(t) = &mut self.tray {
                        t.menu = menu;
                    }
                }
                WindowCommand::RemoveTray => {
                    self.tray = None;
                }
            }
        }
        count
    }

    /// 推进全部存活窗口一帧（同时消费待处理窗口指令与跨窗响应式信号脏标记），返回仍存活的窗口数。
    pub fn step_all_dt(&mut self, dt_ms: u16) -> usize {
        self.process_window_commands();
        for win in &mut self.windows {
            let _ = win.engine.step_frame_dt(dt_ms);
        }
        self.process_window_commands();
        self.windows.len()
    }
}

/// 创建桌面应用启动构建器（对齐 `gpui_kit::application()`）。
#[inline]
pub fn application() -> Application {
    Application::new()
}

/// 初始化 Velox 应用默认环境（对齐 `gpui_kit::init(cx)` 习惯；保留作为扩展初始化锚点）。
#[inline]
pub fn init(_cx: &mut AppContext) {}

/// 在应用启动回调中打开桌面窗口并挂载根视图（可重复调用以打开多个原生窗口）。
#[inline]
pub fn open_window<V: View>(
    options: WindowOptions,
    cx: &mut AppContext,
    build_root: impl FnOnce(&mut WindowContext<'_>) -> Handle<V>,
) -> Result<WindowHandle<V>, AppError> {
    cx.open_window(options, build_root)
}
