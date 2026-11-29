# 高密度 2D 交互画布与现代视觉特效（`velox-canvas` & Paint Effects）

**Contents:** [高密度 2D 交互画布 `velox-canvas`](#高密度-2d-交互画布-velox-canvas) · [自定义 WGSL 着色器逃生舱 `custom-shader`](#自定义-wgsl-着色器逃生舱-custom-shader) · [Paint 特效管线（渐变 / 毛玻璃 / 混合模式 / 裁剪）](#paint-特效管线渐变--毛玻璃--混合模式--裁剪) · [富文本 / 矢量画布 / 零拷贝外部纹理](#富文本--矢量画布--零拷贝外部纹理)

---

## 高密度 2D 交互画布 `velox-canvas`

启用 `velox-kit` 的 `canvas` feature（**默认开启**）后，可通过 `velox_kit::canvas::*` 使用高性能 2D 空间画布，适用于万级旋转图元、票务选座、机舱/船舱配载、DAG 节点图与交互式数据大屏：

- **数据与空间索引分离**：
  - `SceneStore` 将 **32B 静态几何**（`CanvasStaticGeom::rounded_rect_rotated(...)`）与 **4B 动态状态**（`CanvasItemState`、`CANVAS_STATE_SELECTED` 等位标记）分离，单图元状态切换无需重建几何，仅上传增量状态缓冲并投射局部屏幕脏区（`store.take_dirty_screen_rects(...)`）；
  - `FlatRTree` 基于 Hilbert 曲线排序打包，提供零堆分配块级视锥裁剪（`cull_chunks`）、OBB 逆旋转拾取（`hit_test`）、多边形背景拾取（`hit_test_polygon`）与矩形框选（`query_marquee`）。
- **相机与语义 LOD**：
  - `ViewportController` 内置 Zoom-to-Cursor、Pinch-to-Zoom、橡皮筋框选（`CanvasDragMode`）、惯性滑动、边界回弹与 120ms Zoom Font Lock；
  - `LodPolicy` / `LodLevel` 按投影像素尺寸自动在全景/中景/近景标签间切换；
  - `InteractiveCanvas` 与 `Minimap` 直接以声明式 `Widget<'a>` 挂载到 `Div` 树中，可用 `world_to_overlay_anchor(...)` 将浮层 `Popover` 精准锚定到世界坐标。

```rust
use velox_kit::canvas::{
    CanvasDragMode, InteractiveCanvas, LodPolicy, Minimap, SceneStore, ViewportController,
};
use velox_kit::prelude::*;

// 在宿主 View 中持久保存 store 与 controller，render 中零拷贝挂载：
let canvas_widget = InteractiveCanvas::new(7100, &self.store, &self.controller)
    .lod(LodPolicy::default())
    .drag_mode(CanvasDragMode::Pan);

let minimap_widget = Minimap::new(7101, &self.store, &self.controller)
    .size(168, 108);
```

---

## 自定义 WGSL 着色器逃生舱 `custom-shader`

开启 `velox-kit = { version = "0.5", features = ["custom-shader"] }` 后，可注册自定义 `wgpu::RenderPipeline` 并按严格 Z 序嵌入 Velox 的 2D UI 渲染流程：

- `velox_kit::canvas::register_custom_shader(...)` / `unregister_custom_shader(...)`；
- 实现 `CustomShaderPrimitive`，渲染回调接收 `CustomShaderViewport`（含物理视口尺寸、缩放因子与裁剪区），便于叠加自定义实时波形、热力图、粒子或后期着色器。

---

## Paint 特效管线（渐变 / 毛玻璃 / 混合模式 / 裁剪）

所有高级视觉特效直接链式挂在 `div()` 上，GPU 与内置软件光栅后端双端一致支持：

| 方法 | 作用与注意事项 |
| --- | --- |
| `.bg_paint(Paint)` | 多色标线性（任意角度）、双圆焦点径向或锥形渐变，支持 `GradientSpace::{Oklab, LinearRgb, Srgb}` 与 `ExtendMode::{Pad, Repeat, Reflect}` |
| `.rounded_corners(CornerRadii)` | 四角独立圆角半径（`(tl, tr, br, bl)`） |
| `.backdrop_blur(radius)` / `.backdrop_acrylic(radius, tint)` | 实时背景毛玻璃 / Acrylic 材质（GPU 使用 Dual Kawase 乒乓离屏池，峰值 VRAM 受严格预算控制） |
| `.blend_mode(BlendMode)` | 27 种 Porter-Duff 与 W3C 混合模式（`Multiply`、`Screen`、`Overlay`、`Difference`、`Plus`、`ColorDodge`、`Hue`、`Luminosity` 等） |
| `.isolate()` | 为容器创建独立隔离合成层，使子节点的 `.opacity(...)` 或 `.blend_mode(...)` 作为整体合成，杜绝重叠节点双倍 Alpha 渗色 |
| `.filter(LayerFilter)` / `.drop_shadow(blur, ox, oy, color)` | 子树模糊、色彩矩阵滤镜与高斯柔和投影 |
| `.transform(Transform2D)` | 2D 仿射变换（旋转、缩放、斜切与平移） |
| `.clip_path(d)` / `.clip_path_str(cx, d)` | 任意 SVG Path 矢量裁剪遮罩（`24×24` 或归一化矢量路径） |
| `.ime_caret()` | 标记自定义输入控件的光标节点，向操作系统输入法实时汇报精确物理光标矩形（像素级跟随候选框） |

---

## 富文本 / 矢量画布 / 零拷贝外部纹理

- **富文本与高级排版**：`RichText` 支持多字族、编程连字、BiDi 双向文本与 Emoji；开启 `features = ["swash"]` 后自动启用零拷贝 OpenType GSUB/GPOS 塑形、多脚本自动分项（中英混排零豆腐块）与可变字体轴（`wght` / `wdth` / `slnt` / `opsz`）。
- **原生 2D 矢量画布**：`VectorCanvas` 与 `Svg::new(id, svg_str)` 支持直接解析并抗锯齿渲染路径、贝塞尔曲线、圆弧与多色矢量图形。
- **内置图片与九宫格**：`Image` 内置纯 Rust PNG/BMP 解码、严格字节预算 LRU 缓存与 `NineSlice` 拉伸。
- **零拷贝外部纹理与跨框架嵌入（`features = ["gpu-interop"]`）**：
  - 使用 `SurfaceCanvas` 或 `div().external_texture(id).external_texture_uv(...)` 将 3D 渲染器、地图或视频解码纹理零拷贝合入 Velox UI；
  - 通过统一 C ABI + DX12 NT Handle / Vulkan DMA-BUF / Metal IOSurface，将 Velox 作为透明 GPU HUD 嵌入 Qt6、WPF、WinUI 3 或 GTK4 既有应用。
