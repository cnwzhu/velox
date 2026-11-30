//! 跨平台系统托盘（System Tray / Notification Area）声明式配置与事件模型。
//!
//! - 支持从 RGBA8888 像素、内置纯 Rust PNG 解码或默认 Velox 矢量徽标构造 [`TrayIcon`]；
//! - 支持自定义右键上下文菜单（普通项、禁用项、勾选态与分隔线）、动态更新提示文本/图标/菜单；
//! - 支持 `hide_on_close`（关闭主窗时最小化/隐藏至系统托盘而不退出进程）与 `quit()` 显式退出；
//! - 在 `HeadlessMultiWindowApp` 中提供完整无头状态仿真，实现 100% 确定性自动化测试。

use std::boxed::Box;
use std::string::String;
use std::vec;
use std::vec::Vec;

use crate::app::{AppWindowId, WindowCommand, WindowCommandQueue};

/// 系统托盘图标位图数据（预乘/直通 RGBA8888，推荐 `16x16` / `32x32` 物理像素）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayIcon {
    /// 紧凑排列的 RGBA8888 字节数组（长度严格等于 `width * height * 4`）。
    pub rgba: Vec<u8>,
    /// 图标宽度（像素）。
    pub width: u32,
    /// 图标高度（像素）。
    pub height: u32,
}

impl TrayIcon {
    /// 从原始 RGBA8888 字节构建托盘图标（校验宽高非零与缓冲区长度一致）。
    pub fn from_rgba(rgba: Vec<u8>, width: u32, height: u32) -> Option<Self> {
        let expected = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        if width == 0 || height == 0 || rgba.len() != expected {
            return None;
        }
        Some(Self {
            rgba,
            width,
            height,
        })
    }

    /// 使用引擎内置纯 Rust PNG 解码器直接从 PNG 字节流构建托盘图标（零第三方图片依赖）。
    pub fn from_png(bytes: &[u8]) -> Option<Self> {
        let (width, height, rgba) = crate::image_pipeline::decode_png(bytes)?;
        Self::from_rgba(rgba, width, height)
    }

    /// 生成内置默认 32×32 抗锯齿 Velox 蓝黑圆角徽标托盘图标（开箱即用，无需外部图标文件）。
    pub fn default_velox() -> Self {
        const SIZE: usize = 32;
        let mut rgba = vec![0u8; SIZE * SIZE * 4];
        let half = (SIZE as f32) * 0.5;
        let radius = 7.0f32;
        let box_half = half - 1.5;

        let blend = |buf: &mut [u8], x: usize, y: usize, r: u8, g: u8, b: u8, a: f32| {
            if a <= 0.0 {
                return;
            }
            let a = a.clamp(0.0, 1.0);
            let idx = (y * SIZE + x) * 4;
            let dst_a = buf[idx + 3] as f32 / 255.0;
            let out_a = a + dst_a * (1.0 - a);
            if out_a <= 1e-5 {
                return;
            }
            let mix = |src: u8, dst: u8| -> u8 {
                let s = src as f32;
                let d = dst as f32;
                ((s * a + d * dst_a * (1.0 - a)) / out_a)
                    .round()
                    .clamp(0.0, 255.0) as u8
            };
            buf[idx] = mix(r, buf[idx]);
            buf[idx + 1] = mix(g, buf[idx + 1]);
            buf[idx + 2] = mix(b, buf[idx + 2]);
            buf[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
        };

        let dist_seg = |px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32| -> f32 {
            let vx = bx - ax;
            let vy = by - ay;
            let wx = px - ax;
            let wy = py - ay;
            let len_sq = vx * vx + vy * vy;
            let t = if len_sq > 1e-6 {
                ((wx * vx + wy * vy) / len_sq).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let cx = ax + vx * t;
            let cy = ay + vy * t;
            ((px - cx) * (px - cx) + (py - cy) * (py - cy)).sqrt()
        };

        for y in 0..SIZE {
            for x in 0..SIZE {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;

                // 1. 深色圆角底板 + 蓝色描边（解析圆角矩形 SDF）
                let qx = (px - half).abs() - (box_half - radius);
                let qy = (py - half).abs() - (box_half - radius);
                let out_d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
                let in_d = qx.max(qy).min(0.0);
                let sdf = out_d + in_d - radius;
                let bg_cov = (0.75 - sdf).clamp(0.0, 1.0);
                if bg_cov > 0.0 {
                    blend(&mut rgba, x, y, 15, 23, 42, bg_cov);
                    let border_cov = (1.6 - (sdf + 0.8).abs()).clamp(0.0, 1.0) * bg_cov;
                    if border_cov > 0.0 {
                        blend(&mut rgba, x, y, 59, 130, 246, border_cov);
                    }
                }

                // 2. 亮蓝色抗锯齿 "V" 字标
                let d1 = dist_seg(px, py, 8.5, 10.0, 16.0, 23.0);
                let d2 = dist_seg(px, py, 23.5, 10.0, 16.0, 23.0);
                let v_d = d1.min(d2);
                let v_cov = (2.1 - v_d).clamp(0.0, 1.0);
                if v_cov > 0.0 {
                    blend(&mut rgba, x, y, 96, 165, 250, v_cov);
                }

                // 3. 顶部白色小高光点
                let dot_d = ((px - 16.0).powi(2) + (py - 8.2).powi(2)).sqrt();
                let dot_cov = (1.9 - dot_d).clamp(0.0, 1.0);
                if dot_cov > 0.0 {
                    blend(&mut rgba, x, y, 248, 250, 252, dot_cov);
                }
            }
        }

        Self {
            rgba,
            width: SIZE as u32,
            height: SIZE as u32,
        }
    }
}

impl Default for TrayIcon {
    fn default() -> Self {
        Self::default_velox()
    }
}

/// 系统托盘右键上下文菜单项（[`TrayMenuItem`]）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayMenuItem {
    /// 可点击的普通/勾选菜单项。
    Item {
        /// 菜单项唯一业务 ID（点击后通过 [`TrayEvent::MenuItem`] 回传，应使用非零值）。
        id: u32,
        /// 显示文案。
        label: String,
        /// 是否可点击（`false` 时灰显禁用）。
        enabled: bool,
        /// 是否显示勾选标记。
        checked: bool,
    },
    /// 菜单水平分隔线。
    Separator,
}

impl TrayMenuItem {
    /// 创建一个启用的托盘菜单项。
    pub fn item(id: u32, label: impl Into<String>) -> Self {
        Self::Item {
            id,
            label: label.into(),
            enabled: true,
            checked: false,
        }
    }

    /// 创建一条菜单水平分隔线。
    #[inline]
    pub const fn separator() -> Self {
        Self::Separator
    }

    /// 设置当前菜单项是否可点击。
    pub fn enabled(mut self, enabled: bool) -> Self {
        if let Self::Item {
            enabled: ref mut e, ..
        } = self
        {
            *e = enabled;
        }
        self
    }

    /// 设置当前菜单项是否显示勾选状态。
    pub fn checked(mut self, checked: bool) -> Self {
        if let Self::Item {
            checked: ref mut c, ..
        } = self
        {
            *c = checked;
        }
        self
    }
}

/// 系统托盘初始化与更新配置（[`TrayOptions`]）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayOptions {
    /// 鼠标悬停托盘图标时的提示文案（Tooltip）。
    pub tooltip: String,
    /// 托盘图标位图（默认使用内置 32×32 Velox 徽标）。
    pub icon: TrayIcon,
    /// 右键托盘图标时弹出的原生系统菜单项列表。
    pub menu: Vec<TrayMenuItem>,
    /// 点击窗口关闭按钮时是否改为隐藏至系统托盘而不退出应用（默认 `false`）。
    pub hide_on_close: bool,
}

impl Default for TrayOptions {
    fn default() -> Self {
        Self {
            tooltip: String::from("Velox Application"),
            icon: TrayIcon::default_velox(),
            menu: Vec::new(),
            hide_on_close: false,
        }
    }
}

impl TrayOptions {
    /// 使用指定悬停提示文案创建系统托盘配置。
    pub fn new(tooltip: impl Into<String>) -> Self {
        Self {
            tooltip: tooltip.into(),
            ..Self::default()
        }
    }

    /// 自定义托盘图标。
    pub fn icon(mut self, icon: TrayIcon) -> Self {
        self.icon = icon;
        self
    }

    /// 设置右键托盘上下文菜单项列表。
    pub fn menu(mut self, items: impl Into<Vec<TrayMenuItem>>) -> Self {
        self.menu = items.into();
        self
    }

    /// 开启/关闭“关闭主窗口时隐藏到系统托盘而非退出进程”。
    #[inline]
    pub const fn hide_on_close(mut self, hide: bool) -> Self {
        self.hide_on_close = hide;
        self
    }
}

/// 操作系统派发的系统托盘交互事件（[`TrayEvent`]）。
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TrayEvent {
    /// 左键单击托盘图标。
    Click,
    /// 左键双击托盘图标。
    DoubleClick,
    /// 点击了托盘右键菜单中指定 `id` 的条目。
    MenuItem(u32),
}

/// 托盘事件回调执行期上下文（[`TrayActionContext`]），支持显隐/切换窗口、动态更新托盘与退出应用。
pub struct TrayActionContext<'a> {
    cmds: &'a WindowCommandQueue,
}

impl<'a> TrayActionContext<'a> {
    #[inline]
    pub(crate) fn new(cmds: &'a WindowCommandQueue) -> Self {
        Self { cmds }
    }

    /// 显示并置前聚焦指定窗口。
    #[inline]
    pub fn show_window(&mut self, id: AppWindowId) {
        self.cmds.push(WindowCommand::ShowWindow(id));
    }

    /// 隐藏指定窗口至后台/托盘。
    #[inline]
    pub fn hide_window(&mut self, id: AppWindowId) {
        self.cmds.push(WindowCommand::HideWindow(id));
    }

    /// 显示并置前聚焦全部存活窗口。
    #[inline]
    pub fn show_all_windows(&mut self) {
        self.cmds.push(WindowCommand::ShowAllWindows);
    }

    /// 隐藏全部存活窗口至托盘。
    #[inline]
    pub fn hide_all_windows(&mut self) {
        self.cmds.push(WindowCommand::HideAllWindows);
    }

    /// 显示并置前聚焦主窗口（若已隐藏或最小化则恢复）。
    #[inline]
    pub fn show_main_window(&mut self) {
        self.cmds.push(WindowCommand::ShowMainWindow);
    }

    /// 隐藏主窗口至系统托盘。
    #[inline]
    pub fn hide_main_window(&mut self) {
        self.cmds.push(WindowCommand::HideMainWindow);
    }

    /// 智能切换主窗口显隐状态：
    /// - 主窗口已隐藏、最小化或在后台被其他窗口遮挡时，恢复并置前聚焦；
    /// - 主窗口正处于前台激活态时，隐藏至系统托盘。
    #[inline]
    pub fn toggle_main_window(&mut self) {
        self.cmds.push(WindowCommand::ToggleMainWindow);
    }

    /// 动态更新托盘悬停提示文案。
    #[inline]
    pub fn set_tooltip(&mut self, tooltip: impl Into<String>) {
        self.cmds
            .push(WindowCommand::UpdateTrayTooltip(tooltip.into()));
    }

    /// 动态更新托盘图标。
    #[inline]
    pub fn set_icon(&mut self, icon: TrayIcon) {
        self.cmds.push(WindowCommand::UpdateTrayIcon(icon));
    }

    /// 动态替换托盘右键菜单。
    #[inline]
    pub fn set_menu(&mut self, items: impl Into<Vec<TrayMenuItem>>) {
        self.cmds.push(WindowCommand::UpdateTrayMenu(items.into()));
    }

    /// 动态移除系统托盘图标。
    #[inline]
    pub fn remove_tray(&mut self) {
        self.cmds.push(WindowCommand::RemoveTray);
    }

    /// 显式退出整个桌面应用（即使开启了 `hide_on_close` 也会立即移除托盘并终止事件循环）。
    #[inline]
    pub fn quit(&mut self) {
        self.cmds.push(WindowCommand::QuitApp);
    }
}

/// 托盘事件回调函数类型别名。
pub type TrayEventHandler = Box<dyn Fn(TrayEvent, &mut TrayActionContext<'_>)>;
