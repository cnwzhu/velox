//! 跨桌面宿主框架零拷贝嵌入式渲染 C ABI 导出函数与宿主胶水模板。

use std::boxed::Box;

use super::{VeloxEmbedSession, VeloxSharedFrameDesc};

// ============================================================================
// C ABI 导出符号（供 Qt6 / GTK4 / WinUI 3 / WPF / C++ / C# / Swift / Kotlin 调用）
// ============================================================================

/// 查询嵌入会话是否处于 GPU 零拷贝共享导出模式（`1 = GPU`，`0 = Software`）。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn velox_embed_backend_is_gpu(session: *const VeloxEmbedSession) -> u8 {
    let Some(s) = (unsafe { session.as_ref() }) else {
        return 0;
    };
    if s.backend_is_gpu() { 1 } else { 0 }
}

/// 调整嵌入会话逻辑尺寸与 HiDPI 缩放比例。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn velox_embed_resize(
    session: *mut VeloxEmbedSession,
    logical_width: i16,
    logical_height: i16,
    scale_factor: f32,
) {
    if let Some(s) = unsafe { session.as_mut() } {
        s.resize(logical_width, logical_height, scale_factor);
    }
}

/// 推进一帧嵌入引擎并提交渲染（返回 `1` 表示有新画面产出，`0` 表示静止零重绘）。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn velox_embed_step_frame(
    session: *mut VeloxEmbedSession,
    dt_ms: u16,
) -> u8 {
    let Some(s) = (unsafe { session.as_mut() }) else {
        return 0;
    };
    if s.step_frame(dt_ms) { 1 } else { 0 }
}

/// 宿主获取当前最新共享显存帧句柄（GPU 模式零拷贝，无 GPU 时返回 CPU RGBA 回退指针）。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn velox_embed_acquire_shared_frame(
    session: *mut VeloxEmbedSession,
    out_frame: *mut VeloxSharedFrameDesc,
) -> u8 {
    let (Some(s), Some(out)) = (unsafe { session.as_mut() }, unsafe { out_frame.as_mut() }) else {
        return 0;
    };
    *out = s.acquire_shared_frame();
    1
}

/// 宿主归还已完成采样的共享帧租约。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn velox_embed_release_shared_frame(
    session: *mut VeloxEmbedSession,
    generation_id: u32,
    slot_index: u8,
) {
    if let Some(s) = unsafe { session.as_mut() } {
        s.release_shared_frame(generation_id, slot_index);
    }
}

/// 向嵌入会话注入指针输入事件。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn velox_embed_inject_pointer(
    session: *mut VeloxEmbedSession,
    phase: u8,
    x: i16,
    y: i16,
) -> u8 {
    let Some(s) = (unsafe { session.as_mut() }) else {
        return 0;
    };
    if s.inject_pointer(phase, x, y) { 1 } else { 0 }
}

/// 向嵌入会话注入滚轮滚动事件。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn velox_embed_inject_wheel(
    session: *mut VeloxEmbedSession,
    x: i16,
    y: i16,
    delta_y: i16,
) -> u8 {
    let Some(s) = (unsafe { session.as_mut() }) else {
        return 0;
    };
    if s.inject_wheel(x, y, delta_y) { 1 } else { 0 }
}

/// 向嵌入会话注入键盘按键事件。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn velox_embed_inject_key(
    session: *mut VeloxEmbedSession,
    code: u32,
    is_char: u8,
) -> u8 {
    let Some(s) = (unsafe { session.as_mut() }) else {
        return 0;
    };
    if s.inject_key(code, is_char != 0) { 1 } else { 0 }
}

/// 销毁由 `Box::into_raw(Box::new(VeloxEmbedSession::new(...)))` 创建的嵌入会话。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn velox_embed_destroy(session: *mut VeloxEmbedSession) {
    if !session.is_null() {
        unsafe {
            drop(Box::from_raw(session));
        }
    }
}

/// 供 Qt6 / GTK4 / WinUI 3 / WPF / C++ / Swift 宿主直接引用的标准 C 头文件模板。
pub const VELOX_EMBED_HEADER_H: &str = r#"#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct VeloxEmbedSession VeloxEmbedSession;

typedef struct VeloxDirtyRect {
    int16_t x;
    int16_t y;
    int16_t w;
    int16_t h;
} VeloxDirtyRect;

typedef enum VeloxHandleKind {
    VELOX_HANDLE_NONE = 0,
    VELOX_HANDLE_WIN32_DX12_NT = 1,
    VELOX_HANDLE_LINUX_DMABUF_FD = 2,
    VELOX_HANDLE_APPLE_IOSURFACE = 3,
    VELOX_HANDLE_ANDROID_AHB = 4,
    VELOX_HANDLE_SOFTWARE_RGBA_PTR = 5,
} VeloxHandleKind;

typedef enum VeloxSyncKind {
    VELOX_SYNC_NONE = 0,
    VELOX_SYNC_WIN32_DX12_FENCE_NT = 1,
    VELOX_SYNC_LINUX_SEMAPHORE_FD = 2,
    VELOX_SYNC_APPLE_METAL_SHARED_EVENT = 3,
    VELOX_SYNC_ANDROID_SYNC_FD = 4,
} VeloxSyncKind;

typedef struct VeloxHostAdapterConfig {
    uint8_t has_luid;
    uint8_t adapter_luid[8];
    uint8_t has_uuid;
    uint8_t device_uuid[16];
    uint8_t prefer_gpu;
    uint8_t transparent_bg;
} VeloxHostAdapterConfig;

typedef struct VeloxSharedFrameDesc {
    uint32_t generation_id;
    uint8_t slot_index;
    uint8_t is_fresh;
    uint8_t handle_kind;
    uint8_t sync_kind;
    uint32_t width;
    uint32_t height;
    uint32_t pixel_format;
    uint64_t raw_handle;
    uint64_t sync_handle;
    uint64_t fence_value;
    uint32_t stride;
    uint32_t offset;
    uint32_t drm_format;
    uint64_t drm_modifier;
    const uint8_t* software_rgba_ptr;
    const VeloxDirtyRect* dirty_rects_ptr;
    uint32_t dirty_rect_count;
} VeloxSharedFrameDesc;

uint8_t velox_embed_backend_is_gpu(const VeloxEmbedSession* session);
void    velox_embed_resize(VeloxEmbedSession* session, int16_t logical_width, int16_t logical_height, float scale_factor);
uint8_t velox_embed_step_frame(VeloxEmbedSession* session, uint16_t dt_ms);
uint8_t velox_embed_acquire_shared_frame(VeloxEmbedSession* session, VeloxSharedFrameDesc* out_frame);
void    velox_embed_release_shared_frame(VeloxEmbedSession* session, uint32_t generation_id, uint8_t slot_index);
uint8_t velox_embed_inject_pointer(VeloxEmbedSession* session, uint8_t phase, int16_t x, int16_t y);
uint8_t velox_embed_inject_wheel(VeloxEmbedSession* session, int16_t x, int16_t y, int16_t delta_y);
uint8_t velox_embed_inject_key(VeloxEmbedSession* session, uint32_t code, uint8_t is_char);
void    velox_embed_destroy(VeloxEmbedSession* session);

#ifdef __cplusplus
}
#endif
"#;

/// Qt6 `QQuickRhiItem` 零拷贝集成模板（支持 Windows DX12 NT `HANDLE` 与 Linux Vulkan `dma_buf` fd）。
pub const QT6_QQUICK_RHI_ITEM_CPP: &str = r#"// Velox -> Qt6 QQuickRhiItem Zero-Copy Bridge Template
#include "velox_embed.h"
#include <QQuickRhiItem>
#include <rhi/qrhi.h>

class VeloxRhiRenderer : public QQuickRhiItemRenderer {
    VeloxEmbedSession* m_session = nullptr;
    uint32_t m_gen = 0;
public:
    explicit VeloxRhiRenderer(VeloxEmbedSession* s) : m_session(s) {}
    void render(QRhiCommandBuffer* cb) override {
        velox_embed_step_frame(m_session, 16);
        VeloxSharedFrameDesc frame{};
        if (!velox_embed_acquire_shared_frame(m_session, &frame)) return;
        // 1. 若 frame.generation_id != m_gen，通过 ID3D12Device::OpenSharedHandle / vkImportMemoryFdKHR 导入 frame.raw_handle
        // 2. 在 GPU 队列等待 (frame.sync_handle, frame.fence_value) 后直接采样合成预乘 Alpha 纹理
        m_gen = frame.generation_id;
        velox_embed_release_shared_frame(m_session, frame.generation_id, frame.slot_index);
    }
};
"#;

/// WPF `D3DImage` 零拷贝集成模板（通过 DX12->D3D11On12 共享 NT `HANDLE` 直呈）。
pub const WPF_D3DIMAGE_HOST_CS: &str = r#"// Velox -> WPF D3DImage Zero-Copy Bridge Template (C#)
using System;
using System.Runtime.InteropServices;

public static class VeloxEmbedNative {
    [DllImport("velox_app")] public static extern byte velox_embed_step_frame(IntPtr session, ushort dtMs);
    [DllImport("velox_app")] public static extern byte velox_embed_acquire_shared_frame(IntPtr session, out VeloxSharedFrameDesc desc);
    [DllImport("velox_app")] public static extern void velox_embed_release_shared_frame(IntPtr session, uint genId, byte slotIdx);
    // 打开 desc.raw_handle (DX12 NT HANDLE) 经 ID3D11Device1::OpenSharedResource1 绑定至 D3DImage.SetBackBuffer
}
"#;

/// WinUI 3 `SurfaceImageSource` / DirectComposition 零拷贝集成模板（C++/WinRT）。
pub const WINUI3_SURFACE_HOST_CPP: &str = r#"// Velox -> WinUI 3 / DirectComposition Zero-Copy Bridge Template
#include "velox_embed.h"
// 1. 查询宿主 IDXGIDevice -> IDXGIAdapter -> DXGI_ADAPTER_DESC::AdapterLuid 填入 VeloxHostAdapterConfig
// 2. 调用 velox_embed_acquire_shared_frame 获取 Win32 DX12 NT HANDLE 与 ID3D12Fence NT HANDLE
// 3. 在 ID3D12Device::OpenSharedHandle 打开后，经 ID3D12CommandQueue::Wait 与 SwapChainPanel 零拷贝合成
"#;

/// GTK4 `GdkDmabufTextureBuilder` 零拷贝集成模板（Linux Wayland / Vulkan `dma_buf` fd 直通）。
pub const GTK4_DMABUF_WIDGET_C: &str = r#"// Velox -> GTK4 GdkDmabufTextureBuilder Zero-Copy Bridge Template (C)
#include "velox_embed.h"
#include <gtk/gtk.h>

static GdkTexture* velox_gtk4_acquire_texture(VeloxEmbedSession* session) {
    velox_embed_step_frame(session, 16);
    VeloxSharedFrameDesc f = {0};
    if (!velox_embed_acquire_shared_frame(session, &f)) return NULL;
    if (f.handle_kind == VELOX_HANDLE_LINUX_DMABUF_FD) {
        GdkDmabufTextureBuilder* b = gdk_dmabuf_texture_builder_new();
        gdk_dmabuf_texture_builder_set_width(b, f.width);
        gdk_dmabuf_texture_builder_set_height(b, f.height);
        gdk_dmabuf_texture_builder_set_fourcc(b, f.drm_format);
        gdk_dmabuf_texture_builder_set_modifier(b, f.drm_modifier);
        gdk_dmabuf_texture_builder_set_n_planes(b, 1);
        gdk_dmabuf_texture_builder_set_fd(b, 0, (int)f.raw_handle);
        gdk_dmabuf_texture_builder_set_stride(b, 0, f.stride);
        gdk_dmabuf_texture_builder_set_offset(b, 0, f.offset);
        GdkTexture* tex = gdk_dmabuf_texture_builder_build(b, NULL, NULL, NULL);
        g_object_unref(b);
        return tex;
    }
    return NULL;
}
"#;
