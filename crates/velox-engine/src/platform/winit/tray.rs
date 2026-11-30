//! 原生桌面系统托盘控制器（`NativeTrayController`）：
//! - **Windows**：零额外第三方依赖，直接调用 Win32 `Shell_NotifyIconW`（`NOTIFYICON_VERSION_4`）+
//!   32-bit BGRA Alpha `HICON` + 原生 `CreatePopupMenu`/`TrackPopupMenuEx` + `TaskbarCreated` 断线自愈，
//!   事件经 `EventLoopProxy<WinitUserEvent>` 零轮询唤醒 UI 主线程，析构自动 `NIM_DELETE` 不留残影；
//! - **macOS / Linux**：保留统一零依赖接口与编译兼容层。

#[cfg(feature = "winit")]
use std::vec::Vec;

#[cfg(feature = "winit")]
use winit::event_loop::EventLoopProxy;

#[cfg(feature = "winit")]
use super::handler::WinitUserEvent;
#[cfg(feature = "winit")]
use crate::tray::{TrayEvent, TrayIcon, TrayMenuItem, TrayOptions};

#[cfg(all(feature = "winit", target_os = "windows"))]
mod win32 {
    use super::*;
    use core::ffi::c_void;
    use core::ptr::{null, null_mut};
    use std::boxed::Box;
    use std::sync::OnceLock;

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
        DeleteObject, GetDC, ReleaseDC,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
        NIM_SETVERSION, NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
        DestroyIcon, DestroyMenu, DestroyWindow, GWLP_USERDATA, GetCursorPos, GetWindowLongPtrW,
        HICON, ICONINFO, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, PostMessageW,
        RegisterClassW, RegisterWindowMessageW, SetForegroundWindow, SetWindowLongPtrW,
        TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_APP, WM_CONTEXTMENU,
        WM_LBUTTONDBLCLK, WM_NULL, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_OVERLAPPED,
    };

    const WM_TRAY_CALLBACK: u32 = WM_APP + 101;
    const TRAY_UID: u32 = 1;
    /// Win32 `shellapi.h` 常量：`NIN_KEYSELECT = NIN_SELECT | NINF_KEY (0x1)`。
    pub(super) const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub(super) enum Win32TrayMsgAction {
        Click,
        DoubleClick,
        ContextMenu,
        Ignore,
    }

    /// `NOTIFYICON_VERSION_4` 消息规范映射：
    /// - 左键单击会连续到达 `WM_LBUTTONUP` + `NIN_SELECT`，仅响应 `NIN_SELECT | NIN_KEYSELECT` 防止一次点击触发两次切换；
    /// - 右键单击会连续到达 `WM_RBUTTONUP` + `WM_CONTEXTMENU`，仅响应 `WM_CONTEXTMENU` 防止连弹两次菜单。
    #[inline]
    pub(super) fn classify_win32_tray_msg(event_msg: u32) -> Win32TrayMsgAction {
        match event_msg {
            NIN_SELECT | NIN_KEYSELECT => Win32TrayMsgAction::Click,
            WM_LBUTTONDBLCLK => Win32TrayMsgAction::DoubleClick,
            WM_CONTEXTMENU => Win32TrayMsgAction::ContextMenu,
            _ => Win32TrayMsgAction::Ignore,
        }
    }

    fn encode_wide(s: &str) -> Vec<u16> {
        let mut out: Vec<u16> = s.encode_utf16().collect();
        out.push(0);
        out
    }

    fn write_tip_buf(dst: &mut [u16; 128], tip: &str) {
        dst.fill(0);
        for (i, ch) in tip.encode_utf16().take(127).enumerate() {
            dst[i] = ch;
        }
    }

    fn taskbar_created_msg() -> u32 {
        static MSG: OnceLock<u32> = OnceLock::new();
        *MSG.get_or_init(|| {
            let name = encode_wide("TaskbarCreated");
            unsafe { RegisterWindowMessageW(name.as_ptr()) }
        })
    }

    fn ensure_tray_window_class() -> &'static [u16] {
        static CLASS_NAME: OnceLock<Vec<u16>> = OnceLock::new();
        CLASS_NAME.get_or_init(|| {
            let class_name = encode_wide("VeloxSystemTrayWindow");
            unsafe {
                let hinstance = GetModuleHandleW(null());
                let wc = WNDCLASSW {
                    style: 0,
                    lpfnWndProc: Some(tray_wnd_proc),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: hinstance,
                    hIcon: null_mut(),
                    hCursor: null_mut(),
                    hbrBackground: null_mut(),
                    lpszMenuName: null(),
                    lpszClassName: class_name.as_ptr(),
                };
                let _ = RegisterClassW(&wc);
            }
            class_name
        })
    }

    /// 将 RGBA8888 像素转换为带完整 Alpha 通道的 Win32 32-bit BGRA `HICON`。
    unsafe fn create_hicon_from_rgba(icon: &TrayIcon) -> Option<HICON> {
        let w = icon.width as i32;
        let h = icon.height as i32;
        if w <= 0 || h <= 0 || icon.rgba.len() != (icon.width as usize) * (icon.height as usize) * 4
        {
            return None;
        }
        unsafe {
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: core::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top-down DIB
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [core::mem::zeroed(); 1],
            };
            let mut bits: *mut c_void = null_mut();
            let hdc = GetDC(null_mut());
            let hbm_color = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if !hdc.is_null() {
                ReleaseDC(null_mut(), hdc);
            }
            if hbm_color.is_null() || bits.is_null() {
                if !hbm_color.is_null() {
                    DeleteObject(hbm_color);
                }
                return None;
            }
            let pixel_count = (icon.width as usize) * (icon.height as usize);
            let dst = core::slice::from_raw_parts_mut(bits as *mut u8, pixel_count * 4);
            for i in 0..pixel_count {
                let r = icon.rgba[i * 4];
                let g = icon.rgba[i * 4 + 1];
                let b = icon.rgba[i * 4 + 2];
                let a = icon.rgba[i * 4 + 3];
                // Win32 32bpp alpha icon 使用 BGRA 字节序
                dst[i * 4] = b;
                dst[i * 4 + 1] = g;
                dst[i * 4 + 2] = r;
                dst[i * 4 + 3] = a;
            }
            let hbm_mask = CreateBitmap(w, h, 1, 1, null());
            let ii = ICONINFO {
                fIcon: 1,
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: hbm_mask,
                hbmColor: hbm_color,
            };
            let hicon = CreateIconIndirect(&ii);
            DeleteObject(hbm_color);
            if !hbm_mask.is_null() {
                DeleteObject(hbm_mask);
            }
            if hicon.is_null() { None } else { Some(hicon) }
        }
    }

    struct Win32TrayState {
        hwnd: HWND,
        hicon: HICON,
        tooltip: std::string::String,
        menu: Vec<TrayMenuItem>,
        proxy: EventLoopProxy<WinitUserEvent>,
    }

    impl Win32TrayState {
        unsafe fn register_notify_icon(&self) -> bool {
            unsafe {
                let mut nid: NOTIFYICONDATAW = core::mem::zeroed();
                nid.cbSize = core::mem::size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = self.hwnd;
                nid.uID = TRAY_UID;
                nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
                nid.uCallbackMessage = WM_TRAY_CALLBACK;
                nid.hIcon = self.hicon;
                write_tip_buf(&mut nid.szTip, &self.tooltip);
                if Shell_NotifyIconW(NIM_ADD, &nid) == 0 {
                    return false;
                }
                nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);
                true
            }
        }

        unsafe fn show_context_menu(&self) {
            if self.menu.is_empty() {
                return;
            }
            unsafe {
                let hmenu = CreatePopupMenu();
                if hmenu.is_null() {
                    return;
                }
                for item in &self.menu {
                    match item {
                        TrayMenuItem::Separator => {
                            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
                        }
                        TrayMenuItem::Item {
                            id,
                            label,
                            enabled,
                            checked,
                        } => {
                            let mut flags = MF_STRING;
                            if !*enabled {
                                flags |= MF_GRAYED;
                            }
                            if *checked {
                                flags |= MF_CHECKED;
                            }
                            let wide = encode_wide(label);
                            let _ = AppendMenuW(hmenu, flags, (*id) as usize, wide.as_ptr());
                        }
                    }
                }
                let mut pt = POINT { x: 0, y: 0 };
                let _ = GetCursorPos(&mut pt);
                let _ = SetForegroundWindow(self.hwnd);
                let cmd = TrackPopupMenuEx(
                    hmenu,
                    TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
                    pt.x,
                    pt.y,
                    self.hwnd,
                    null(),
                );
                let _ = DestroyMenu(hmenu);
                let _ = PostMessageW(self.hwnd, WM_NULL, 0, 0);
                if cmd > 0 {
                    let _ = self
                        .proxy
                        .send_event(WinitUserEvent::Tray(TrayEvent::MenuItem(cmd as u32)));
                }
            }
        }
    }

    unsafe extern "system" fn tray_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        unsafe {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Win32TrayState;
            if !ptr.is_null() {
                let state = &*ptr;
                if msg == WM_TRAY_CALLBACK {
                    let event_msg = (lparam as usize & 0xFFFF) as u32;
                    match classify_win32_tray_msg(event_msg) {
                        Win32TrayMsgAction::Click => {
                            let _ = state
                                .proxy
                                .send_event(WinitUserEvent::Tray(TrayEvent::Click));
                        }
                        Win32TrayMsgAction::DoubleClick => {
                            let _ = state
                                .proxy
                                .send_event(WinitUserEvent::Tray(TrayEvent::DoubleClick));
                        }
                        Win32TrayMsgAction::ContextMenu => {
                            state.show_context_menu();
                        }
                        Win32TrayMsgAction::Ignore => {}
                    }
                    return 0;
                }
                let tc = taskbar_created_msg();
                if tc != 0 && msg == tc {
                    let _ = state.register_notify_icon();
                    return 0;
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }

    pub(crate) struct NativeTrayController {
        state_ptr: *mut Win32TrayState,
    }

    impl NativeTrayController {
        pub(crate) fn new(
            options: &TrayOptions,
            proxy: EventLoopProxy<WinitUserEvent>,
        ) -> Option<Self> {
            let class_name = ensure_tray_window_class();
            let _ = taskbar_created_msg();
            unsafe {
                let hicon = create_hicon_from_rgba(&options.icon)?;
                let hinstance = GetModuleHandleW(null());
                // 必须创建隐藏的顶层工具窗口（而非 HWND_MESSAGE 仅消息窗口），
                // 否则 Explorer 重启时无法收到发往顶层窗口的 TaskbarCreated 广播。
                let hwnd = CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    class_name.as_ptr(),
                    null(),
                    WS_OVERLAPPED,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    hinstance,
                    null(),
                );
                if hwnd.is_null() {
                    let _ = DestroyIcon(hicon);
                    return None;
                }
                let state = Box::new(Win32TrayState {
                    hwnd,
                    hicon,
                    tooltip: options.tooltip.clone(),
                    menu: options.menu.clone(),
                    proxy,
                });
                let state_ptr = Box::into_raw(state);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
                if !(*state_ptr).register_notify_icon() {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    let _ = DestroyWindow(hwnd);
                    let state = Box::from_raw(state_ptr);
                    if !state.hicon.is_null() {
                        let _ = DestroyIcon(state.hicon);
                    }
                    return None;
                }
                Some(Self { state_ptr })
            }
        }

        pub(crate) fn set_tooltip(&mut self, tooltip: &str) {
            unsafe {
                let state = &mut *self.state_ptr;
                state.tooltip.clear();
                state.tooltip.push_str(tooltip);
                let mut nid: NOTIFYICONDATAW = core::mem::zeroed();
                nid.cbSize = core::mem::size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = state.hwnd;
                nid.uID = TRAY_UID;
                nid.uFlags = NIF_TIP | NIF_SHOWTIP;
                write_tip_buf(&mut nid.szTip, &state.tooltip);
                let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
            }
        }

        pub(crate) fn set_icon(&mut self, icon: &TrayIcon) {
            unsafe {
                let Some(new_hicon) = create_hicon_from_rgba(icon) else {
                    return;
                };
                let state = &mut *self.state_ptr;
                let old_hicon = state.hicon;
                state.hicon = new_hicon;
                let mut nid: NOTIFYICONDATAW = core::mem::zeroed();
                nid.cbSize = core::mem::size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = state.hwnd;
                nid.uID = TRAY_UID;
                nid.uFlags = NIF_ICON;
                nid.hIcon = new_hicon;
                let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
                if !old_hicon.is_null() {
                    let _ = DestroyIcon(old_hicon);
                }
            }
        }

        pub(crate) fn set_menu(&mut self, menu: Vec<TrayMenuItem>) {
            unsafe {
                (*self.state_ptr).menu = menu;
            }
        }
    }

    impl Drop for NativeTrayController {
        fn drop(&mut self) {
            if self.state_ptr.is_null() {
                return;
            }
            unsafe {
                let state = Box::from_raw(self.state_ptr);
                self.state_ptr = null_mut();
                SetWindowLongPtrW(state.hwnd, GWLP_USERDATA, 0);
                let mut nid: NOTIFYICONDATAW = core::mem::zeroed();
                nid.cbSize = core::mem::size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = state.hwnd;
                nid.uID = TRAY_UID;
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                let _ = DestroyWindow(state.hwnd);
                if !state.hicon.is_null() {
                    let _ = DestroyIcon(state.hicon);
                }
            }
        }
    }
}

#[cfg(all(feature = "winit", not(target_os = "windows")))]
mod fallback {
    use super::*;

    pub(crate) struct NativeTrayController {
        _tooltip: std::string::String,
        _menu: Vec<TrayMenuItem>,
    }

    impl NativeTrayController {
        pub(crate) fn new(
            options: &TrayOptions,
            _proxy: EventLoopProxy<WinitUserEvent>,
        ) -> Option<Self> {
            Some(Self {
                _tooltip: options.tooltip.clone(),
                _menu: options.menu.clone(),
            })
        }

        pub(crate) fn set_tooltip(&mut self, tooltip: &str) {
            self._tooltip.clear();
            self._tooltip.push_str(tooltip);
        }

        pub(crate) fn set_icon(&mut self, _icon: &TrayIcon) {}

        pub(crate) fn set_menu(&mut self, menu: Vec<TrayMenuItem>) {
            self._menu = menu;
        }
    }
}

#[cfg(all(feature = "winit", target_os = "windows"))]
pub(crate) use win32::NativeTrayController;

#[cfg(all(feature = "winit", not(target_os = "windows")))]
pub(crate) use fallback::NativeTrayController;

#[cfg(all(test, feature = "winit", target_os = "windows"))]
mod tests {
    use super::win32::{NIN_KEYSELECT, Win32TrayMsgAction, classify_win32_tray_msg};
    use windows_sys::Win32::UI::Shell::NIN_SELECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONDOWN,
        WM_RBUTTONUP,
    };

    #[test]
    fn test_win32_v4_tray_message_deduplication() {
        // NOTIFYICON_VERSION_4 下左键单击会依次发送 WM_LBUTTONDOWN -> WM_LBUTTONUP -> NIN_SELECT，
        // 仅允许 NIN_SELECT / NIN_KEYSELECT 触发 Click，防止一次单击触发两次显隐切换互相抵消。
        assert_eq!(classify_win32_tray_msg(WM_LBUTTONDOWN), Win32TrayMsgAction::Ignore);
        assert_eq!(classify_win32_tray_msg(WM_LBUTTONUP), Win32TrayMsgAction::Ignore);
        assert_eq!(classify_win32_tray_msg(NIN_SELECT), Win32TrayMsgAction::Click);
        assert_eq!(classify_win32_tray_msg(NIN_KEYSELECT), Win32TrayMsgAction::Click);

        // 左键双击单独触发 DoubleClick
        assert_eq!(
            classify_win32_tray_msg(WM_LBUTTONDBLCLK),
            Win32TrayMsgAction::DoubleClick
        );

        // 右键单击会依次发送 WM_RBUTTONDOWN -> WM_RBUTTONUP -> WM_CONTEXTMENU，
        // 仅允许 WM_CONTEXTMENU 弹出菜单，防止连续弹两次菜单。
        assert_eq!(classify_win32_tray_msg(WM_RBUTTONDOWN), Win32TrayMsgAction::Ignore);
        assert_eq!(classify_win32_tray_msg(WM_RBUTTONUP), Win32TrayMsgAction::Ignore);
        assert_eq!(
            classify_win32_tray_msg(WM_CONTEXTMENU),
            Win32TrayMsgAction::ContextMenu
        );
    }
}
