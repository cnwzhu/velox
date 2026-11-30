//! 供 Android JNI、iOS Swift `xcframework` 与鸿蒙 ArkTS N-API 共享复用的底层 C ABI 辅助函数模块。

use std::boxed::Box;

use super::{CDirtyRect, MobileEmbedApp, TouchPhase};
use crate::pod::SafeAreaInsets;

/// 销毁通过 FFI 创建的 [`MobileEmbedApp`] 实例。
#[inline]
pub unsafe fn destroy(app: *mut MobileEmbedApp) {
    if !app.is_null() {
        unsafe {
            drop(Box::from_raw(app));
        }
    }
}

/// 查询当前移动端实例是否启用了基于轻量 `wgpu` 2D SDF 的硬件 GPU 渲染后端。
#[inline]
pub unsafe fn backend_is_gpu(app: *const MobileEmbedApp) -> bool {
    if let Some(app_ref) = unsafe { app.as_ref() } {
        app_ref.backend().is_gpu()
    } else {
        false
    }
}

/// 调整屏幕旋转或窗口分屏后的逻辑尺寸。
#[inline]
pub unsafe fn resize(app: *mut MobileEmbedApp, width: i16, height: i16) {
    if let Some(app_ref) = unsafe { app.as_mut() } {
        app_ref.resize(width, height);
    }
}

/// 设置屏幕整数倍像素缩放因子（`@1x` / `@2x` / `@3x`）。
#[inline]
pub unsafe fn set_dpi_scale(app: *mut MobileEmbedApp, scale: i16) {
    if let Some(app_ref) = unsafe { app.as_mut() } {
        app_ref.set_dpi_scale(scale);
    }
}

/// 更新移动端异形屏安全区域内边距。
#[inline]
pub unsafe fn set_safe_area(
    app: *mut MobileEmbedApp,
    top: i16,
    right: i16,
    bottom: i16,
    left: i16,
) {
    if let Some(app_ref) = unsafe { app.as_mut() } {
        app_ref.set_safe_area(SafeAreaInsets::new(top, right, bottom, left));
    }
}

/// 更新移动端软键盘底部遮挡高度。
#[inline]
pub unsafe fn set_keyboard_inset(app: *mut MobileEmbedApp, height_px: i16) {
    if let Some(app_ref) = unsafe { app.as_mut() } {
        app_ref.set_keyboard_inset(height_px);
    }
}

/// 注入已归一化的 [`TouchPhase`] 触控事件。
#[inline]
pub unsafe fn push_touch(
    app: *mut MobileEmbedApp,
    touch_id: u32,
    phase: TouchPhase,
    x: i16,
    y: i16,
) {
    if let Some(app_ref) = unsafe { app.as_mut() } {
        app_ref.push_touch(touch_id, phase, x, y);
    }
}

/// 注入原始数值编码（`0=Began, 1=Moved, 2=Ended, 3=Cancelled`）的触控事件。
#[inline]
pub unsafe fn push_touch_raw(
    app: *mut MobileEmbedApp,
    touch_id: u32,
    phase: u8,
    x: i16,
    y: i16,
) {
    let p = match phase {
        0 => TouchPhase::Began,
        1 => TouchPhase::Moved,
        2 => TouchPhase::Ended,
        _ => TouchPhase::Cancelled,
    };
    unsafe {
        push_touch(app, touch_id, p, x, y);
    }
}

/// 触发系统返回手势或返回按键，返回 `true` 表示已被应用内部消费。
#[inline]
pub unsafe fn handle_back(app: *mut MobileEmbedApp) -> bool {
    if let Some(app_ref) = unsafe { app.as_mut() } {
        app_ref.handle_back()
    } else {
        false
    }
}

/// 在移动端 UI 主线程排空所有已就绪的前景异步协程与 `defer` 回调。
#[inline]
pub unsafe fn poll_async_tasks(app: *mut MobileEmbedApp) -> bool {
    if let Some(app_ref) = unsafe { app.as_mut() } {
        app_ref.poll_async_tasks()
    } else {
        false
    }
}

/// 检查当前实例是否存在待重绘脏区、活跃动画或已就绪异步任务。
#[inline]
pub unsafe fn needs_redraw(app: *const MobileEmbedApp) -> bool {
    if let Some(app_ref) = unsafe { app.as_ref() } {
        app_ref.needs_redraw()
    } else {
        false
    }
}

/// 推进一帧（`dt_ms` 毫秒），返回本帧脏矩形数量。
#[inline]
pub unsafe fn step_frame(app: *mut MobileEmbedApp, dt_ms: u16) -> usize {
    if let Some(app_ref) = unsafe { app.as_mut() } {
        app_ref.step_frame(dt_ms)
    } else {
        0
    }
}

/// 获取 `RGBA8888` 像素缓冲区的只读首地址。
#[inline]
pub unsafe fn framebuffer_ptr(app: *const MobileEmbedApp) -> *const u8 {
    if let Some(app_ref) = unsafe { app.as_ref() } {
        app_ref.rgba_bytes().as_ptr()
    } else {
        core::ptr::null()
    }
}

/// 获取本帧脏矩形数组的首地址。
#[inline]
pub unsafe fn dirty_rects_ptr(app: *const MobileEmbedApp) -> *const CDirtyRect {
    if let Some(app_ref) = unsafe { app.as_ref() } {
        app_ref.dirty_rects().as_ptr()
    } else {
        core::ptr::null()
    }
}

/// 获取本帧脏矩形数组的元素个数。
#[inline]
pub unsafe fn dirty_rects_count(app: *const MobileEmbedApp) -> usize {
    if let Some(app_ref) = unsafe { app.as_ref() } {
        app_ref.dirty_rects().len()
    } else {
        0
    }
}
