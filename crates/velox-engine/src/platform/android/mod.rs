//! Google Android（`ANativeWindow` / `Choreographer` / `WindowInsetsCompat` / JNI）专属平台宿主桥接层。
//!
//! 通过启用 `velox-engine/android` 或 `velox-kit/android` Feature 按需引入：
//! - [`AndroidHostBridge<V>`]：泛型封装任意 [`View`] 的 Android 宿主生命周期管理（`Surface` 尺寸、系统状态栏/挖孔屏/手势横条 `WindowInsets`、软键盘 `IME` 高度、`MotionEvent` 触控、`OnBackInvokedCallback` 返回键消费）；
//! - [`step_and_blit_android_surface`]：支持 `wgpu` (Vulkan) 硬件 Swapchain 直通或 `ANativeWindow_lock` (`WINDOW_FORMAT_RGBA_8888`) 步长对齐拷贝；
//! - [`export_android_app!`](crate::export_android_app)：一行宏为业务 [`View`] 自动生成完整 C ABI (`velox_android_app_*` / `velox_mobile_app_*`) 与 `com.velox.android.MainActivity` JNI 导出入口。

use std::boxed::Box;

use crate::element::View;
use crate::platform::mobile::{CDirtyRect, MobileEmbedApp, MobileOs, TouchPhase};
use crate::pod::{Handle, SafeAreaInsets};

/// 泛型 Android JNI / NDK 宿主桥接器（将任意业务 [`View`] 挂载至 [`MobileEmbedApp`] 并桥接 Android 视图生命周期）。
pub struct AndroidHostBridge<V: View + 'static> {
    app: *mut MobileEmbedApp,
    pub root_handle: Handle<V>,
}

impl<V: View + Default + 'static> AndroidHostBridge<V> {
    /// 使用 `V::default()` 创建指定视口尺寸与系统状态栏/手势导航条安全区的 Android 应用宿主。
    #[inline]
    pub fn new(width: i16, height: i16, status_bar_top: i16, gesture_bar_bottom: i16) -> Self {
        Self::with_root(
            width,
            height,
            status_bar_top,
            gesture_bar_bottom,
            V::default(),
        )
    }
}

impl<V: View + 'static> AndroidHostBridge<V> {
    /// Android `MotionEvent.ACTION_DOWN`。
    pub const ACTION_DOWN: u8 = 0;
    /// Android `MotionEvent.ACTION_UP`。
    pub const ACTION_UP: u8 = 1;
    /// Android `MotionEvent.ACTION_MOVE`。
    pub const ACTION_MOVE: u8 = 2;
    /// Android `MotionEvent.ACTION_CANCEL`。
    pub const ACTION_CANCEL: u8 = 3;

    /// 使用给定根视图实例 `root_view` 创建指定视口尺寸与安全区的 Android 应用宿主。
    pub fn with_root(
        width: i16,
        height: i16,
        status_bar_top: i16,
        gesture_bar_bottom: i16,
        root_view: V,
    ) -> Self {
        let safe_area = SafeAreaInsets::new(status_bar_top, 0, gesture_bar_bottom, 0);
        let mut embed = Box::new(MobileEmbedApp::new_for_os(
            MobileOs::Android,
            width,
            height,
            safe_area,
        ));
        let root_handle = embed.engine.mount_root(root_view);
        Self {
            app: Box::into_raw(embed),
            root_handle,
        }
    }

    /// 设置 Android `DisplayMetrics.density` 整数倍 HiDPI 缩放因子。
    #[inline]
    pub fn set_dpi_scale(&mut self, scale: i16) {
        unsafe { &mut *self.app }.set_dpi_scale(scale);
    }

    /// 响应屏幕旋转或分屏窗口大小改变（如竖屏 `390x844` 旋转为横屏 `844x390`）。
    #[inline]
    pub fn on_surface_changed(&mut self, width: i16, height: i16) {
        unsafe { &mut *self.app }.resize(width, height);
    }

    /// 同步 Android `WindowInsetsCompat.Type.systemBars() | displayCutout()` 安全区内边距。
    #[inline]
    pub fn on_window_insets(&mut self, top: i16, right: i16, bottom: i16, left: i16) {
        unsafe { &mut *self.app }.set_safe_area(SafeAreaInsets::new(top, right, bottom, left));
    }

    /// 同步 Android `WindowInsetsCompat.Type.ime()` 软键盘底部像素高度。
    #[inline]
    pub fn on_ime_inset(&mut self, ime_bottom_px: i16) {
        unsafe { &mut *self.app }.set_keyboard_inset(ime_bottom_px);
    }

    /// 分发 Android `MotionEvent`（自动将 `ACTION_DOWN/MOVE/UP/CANCEL` 映射为 [`TouchPhase`]）。
    #[inline]
    pub fn on_motion_event(&mut self, pointer_id: u32, action: u8, x: i16, y: i16) {
        let phase = TouchPhase::from_android_action(action);
        unsafe { &mut *self.app }.push_touch(pointer_id, phase, x, y);
    }

    /// 分发 Android `OnBackInvokedCallback` / `onBackPressed` 系统返回事件：
    /// 返回 `true` 表示应用内部已消费（关闭抽屉或回退二级页），返回 `false` 表示交由宿主 `Activity` 处理。
    #[inline]
    pub fn on_back_pressed(&mut self) -> bool {
        unsafe { &mut *self.app }.handle_back()
    }

    /// 响应 Android `Choreographer.FrameCallback.doFrame` 推进一帧，返回本帧脏矩形个数。
    #[inline]
    pub fn do_frame(&mut self, dt_ms: u16) -> usize {
        unsafe { &mut *self.app }.step_frame(dt_ms)
    }

    /// 获取 `RGBA8888` 像素缓冲区的只读字节切片（可直接写入 `ANativeWindow_Buffer.bits`）。
    #[inline]
    pub fn rgba_slice(&self) -> &[u8] {
        unsafe { &*self.app }.rgba_bytes()
    }

    /// 获取本帧脏矩形切片（供 `ANativeWindow_lock` 局部脏区域刷新使用）。
    #[inline]
    pub fn dirty_rects(&self) -> &[CDirtyRect] {
        unsafe { &*self.app }.dirty_rects()
    }

    /// 访问底层 [`MobileEmbedApp`] 只读引用。
    #[inline]
    pub fn embed_app(&self) -> &MobileEmbedApp {
        unsafe { &*self.app }
    }

    /// 访问底层 [`MobileEmbedApp`] 可变引用。
    #[inline]
    pub fn embed_app_mut(&mut self) -> &mut MobileEmbedApp {
        unsafe { &mut *self.app }
    }

    /// 查询当前 Android 宿主实例是否启用了基于轻量 `wgpu` (Vulkan) 2D SDF 的硬件 GPU 渲染后端。
    #[inline]
    pub fn is_gpu_backend(&self) -> bool {
        unsafe { &*self.app }.backend().is_gpu()
    }

    /// 取出内部裸指针供 FFI 使用（调用后不再由 `Drop` 自动释放）。
    #[inline]
    pub fn into_raw(mut self) -> *mut MobileEmbedApp {
        let ptr = self.app;
        self.app = core::ptr::null_mut();
        ptr
    }
}

impl<V: View + 'static> Drop for AndroidHostBridge<V> {
    fn drop(&mut self) {
        if !self.app.is_null() {
            unsafe {
                let _ = Box::from_raw(self.app);
            }
        }
    }
}

#[cfg(target_os = "android")]
#[repr(C)]
struct ANativeWindowBuffer {
    width: i32,
    height: i32,
    stride: i32,
    format: i32,
    bits: *mut core::ffi::c_void,
    reserved: [u32; 6],
}

#[cfg(target_os = "android")]
#[link(name = "android")]
unsafe extern "C" {
    fn ANativeWindow_fromSurface(
        env: *mut core::ffi::c_void,
        surface: *mut core::ffi::c_void,
    ) -> *mut core::ffi::c_void;
    fn ANativeWindow_release(window: *mut core::ffi::c_void);
    fn ANativeWindow_setBuffersGeometry(
        window: *mut core::ffi::c_void,
        width: i32,
        height: i32,
        format: i32,
    ) -> i32;
    fn ANativeWindow_lock(
        window: *mut core::ffi::c_void,
        out_buffer: *mut ANativeWindowBuffer,
        in_out_dirty_bounds: *mut core::ffi::c_void,
    ) -> i32;
    fn ANativeWindow_unlockAndPost(window: *mut core::ffi::c_void) -> i32;
}

/// 推进一帧 [`MobileEmbedApp`] 并将像素提交至 Android `Surface` / `ANativeWindow`。
///
/// 若已挂载轻量 `wgpu` (Vulkan) 2D SDF Swapchain，则在 `step_frame` 内直接完成硬件零拷贝呈现；
/// 否则在 `aarch64` Android 环境中通过 `ANativeWindow_lock` 步长对齐写入 `RGBA_8888` 缓冲区。
///
/// # Safety
/// `app_ptr` 必须为有效的 [`MobileEmbedApp`] 指针或空指针；在 `aarch64` Android 下 `env` 与 `surface` 必须为合法 JNI `JNIEnv*` 与 `jobject Surface`。
pub unsafe fn step_and_blit_android_surface(
    env: *mut core::ffi::c_void,
    app_ptr: *mut MobileEmbedApp,
    surface: *mut core::ffi::c_void,
    dt_ms: i32,
) -> i32 {
    let Some(app_ref) = (unsafe { app_ptr.as_mut() }) else {
        return 0;
    };
    let dirty = app_ref.step_frame(dt_ms.max(1) as u16);
    if dirty == 0 || surface.is_null() {
        return dirty as i32;
    }
    if app_ref.has_active_gpu_window() {
        return dirty as i32;
    }

    #[cfg(target_os = "android")]
    unsafe {
        let win = ANativeWindow_fromSurface(env, surface);
        if !win.is_null() {
            let (w, h) = (
                app_ref.physical_width() as i32,
                app_ref.physical_height() as i32,
            );
            // WINDOW_FORMAT_RGBA_8888 = 1
            let _ = ANativeWindow_setBuffersGeometry(win, w, h, 1);
            let mut buf = ANativeWindowBuffer {
                width: 0,
                height: 0,
                stride: 0,
                format: 0,
                bits: core::ptr::null_mut(),
                reserved: [0; 6],
            };
            if ANativeWindow_lock(win, &mut buf, core::ptr::null_mut()) == 0 && !buf.bits.is_null()
            {
                let src = app_ref.rgba_bytes();
                let copy_w = (w.min(buf.width).max(0) as usize) * 4;
                let copy_h = h.min(buf.height).max(0) as usize;
                let dst_base = buf.bits as *mut u8;
                let dst_stride = (buf.stride.max(w) as usize) * 4;
                let src_stride = (w as usize) * 4;
                for row in 0..copy_h {
                    core::ptr::copy_nonoverlapping(
                        src.as_ptr().add(row * src_stride),
                        dst_base.add(row * dst_stride),
                        copy_w,
                    );
                }
                let _ = ANativeWindow_unlockAndPost(win);
            }
            ANativeWindow_release(win);
        }
    }
    #[cfg(not(target_os = "android"))]
    let _ = env;

    dirty as i32
}


mod templates;
pub use templates::{
    emit_android_host_project, generate_android_main_activity_java,
    generate_android_manifest_xml, ANDROID_SURFACE_VIEW_KT,
};
