<div align="center">

# Velox

**告别 WebView 内存黑洞，告别手搓组件泥潭 —— 专为商业级产品打造的极速纯 Rust 原生 GUI 框架**

一套简洁的纯 Rust 声明式代码，直出覆盖 **桌面 · 移动 · Web** 的 60–120fps 原生应用。<br />
内置 **75+ 现代主题组件**、**原生 OS 多窗口与声明式文件拖放**、**Slug 2.0 GPU 矢量字形**、**窗口级 GPU 局部重绘（帧耗直降 41%–77%）**、**物理弹簧动效 2.0** 与 **0% CPU 静止休眠**。

<p>
  <a href="README.md">English</a> &nbsp;|&nbsp; <strong>简体中文</strong>
</p>

<p>
  <a href="https://crates.io/crates/velox-kit"><img src="https://img.shields.io/crates/v/velox-kit.svg?style=flat-square&color=3B82F6" alt="crates.io" /></a>
  <a href="https://docs.rs/velox-kit"><img src="https://img.shields.io/docsrs/velox-kit?style=flat-square" alt="docs.rs" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MPL--2.0-22C55E?style=flat-square" alt="License MPL-2.0" /></a>
  <img src="https://img.shields.io/badge/platforms-Win%20%7C%20macOS%20%7C%20Linux%20%7C%20Android%20%7C%20iOS%20%7C%20HarmonyOS%20%7C%20Web-18181B?style=flat-square" alt="Platforms" />
  <a href="https://github.com/cnwzhu/velox/stargazers"><img src="https://img.shields.io/github/stars/cnwzhu/velox?style=flat-square&color=F59E0B" alt="GitHub Stars" /></a>
</p>

<p>
  <a href="#核心价值为什么选择-velox">核心价值</a> &nbsp;·&nbsp;
  <a href="#velox-vs-主流-gui-框架">框架对比</a> &nbsp;·&nbsp;
  <a href="#v05-核心引擎突破">v0.5 亮点</a> &nbsp;·&nbsp;
  <a href="#30-秒极速上手">30 秒上手</a> &nbsp;·&nbsp;
  <a href="#实机效果预览">实机画廊</a> &nbsp;·&nbsp;
  <a href="#高价值商业落地场景">落地场景</a> &nbsp;·&nbsp;
  <a href="#开源协议与商业友好承诺">商业许可</a>
</p>

<img src="https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-overview-dark.png" alt="Velox Component Gallery" width="920" />

</div>

---

## 核心价值：为什么选择 Velox？

打造一款体验媲美原生、颜值媲美现代 SaaS 的跨平台客户端，通常意味着在 **“Electron 动辄几百 MB 内存与高耗电”** 和 **“原生 GUI 缺组件、开发慢、商业授权昂贵”** 之间痛苦妥协。

**Velox 让你不再做选择题：**

| 业务与工程收益 | Velox 实测能力与架构支撑 |
| --- | --- |
| **🚀 更快的交互，更低的显存与耗电** | **窗口级 GPU 持久化局部重绘**让 1080p/4K 局部交互帧耗时直降 **41%–77%**；Dual Kawase 乒乓池将画廊峰值离屏显存从 `30.19 MiB` 压至 `4.19 MiB`（**-86% VRAM**）；画面静止即刻进入 **0% CPU 休眠**，后台常驻零负担。 |
| **🪟 原生 OS 多窗口与声明式文件拖放** | 启动期或运行期任意回调均可动态开关、重命名原生窗口（`acx.open_window`、`acx.close_window_by_id`、`acx.set_window_title`），多窗口共享同一 `wgpu::Device` 且共享 `Signal<T>` 自动跨窗唤醒重绘；任意 `div()` 直接挂载 `.on_file_hover(...)` 与 `.on_file_drop(...)` 即可支持多文件原子拖放、模态遮挡与 `stop_propagation()`。 |
| **🎨 第一天就交付商业级高颜值 UI** | 内置 **75+ Shadcn / Tailwind 风格主题组件**，暗色/亮色主题平滑过渡与多语言零重启热切换开箱即用。从密码小眼睛、分格 OTP、日历、代码编辑器（原生 IME 光标精准跟随）到交互图表与 AI 对话流，省去数月重复造轮子成本。 |
| **🔤 印刷级无限缩放文字渲染** | 独创 **Slug 2.0 混合解析曲线管线**（16B `f16` 二次贝塞尔曲线 GPU 直接求交，`>= 28px` 标题与画布标签自动启用），配合可选 **`swash`** OpenType 编程连字与可变字体支持，任意 DPI 缩放锐利如刀；软件高 DPI 多条带文本预计算同步提速 **63%–65%**。 |
| **✨ 媲美 iOS / 现代旗舰应用的丝滑手感** | **声明式动效 2.0**：1/16 px（Q4）亚像素二阶物理弹簧（随时打断继承瞬时速度，0 阶梯抖动）、容器 `.auto_animate()` + `.stagger()`、零配置幽灵退场、合成层 `.flip_layout()` 圆角逆缩放与双曲橡皮筋回弹。 |
| **🗺️ 专业级高密度 2D 画布引擎** | `velox-canvas` 采用 32B 静态几何 + 4B 动态状态分离的 GPU Instanced SDF 架构，轻松驾驭**万级任意角旋转图元**、Hilbert R-Tree 毫秒拾取、语义 LOD、全景 `Minimap`、百万行虚拟电子表格、10 万点 LTTB 实时波形与自定义 WGSL 着色器。 |
| **🔌 一次编写跑 7 端，还能零拷贝嵌入旧系统** | 原生覆盖 **Windows / macOS / Linux（含 Pure Wayland）/ Android / iOS / HarmonyOS NEXT / WebAssembly**；通过 `gpu-interop`（DX12 / Vulkan DMA-BUF / Metal IOSurface）零拷贝嵌入 **Qt6 / WPF / WinUI 3 / GTK4**，平滑升级存量产品。 |
| **🤖 天生适配 AI 辅助编程** | 直观的 Tailwind 风格纯 Rust 链式 API，**零外部模板语言、零黑盒宏魔法**；仓库内置渐进式披露 Agent Skills，让 AI 编程助手开箱即写出可直接编译交付的高审美界面，大幅缩短迭代周期。 |

---

## Velox vs 主流 GUI 框架

在 Rust 与跨平台 GUI 选型中，开发者最常在 **GPUI、Slint、Iced、egui、Tauri / Electron、Flutter 与 Qt** 之间反复权衡。下表从**工程交付速度、运行时资源、渲染管线、专业场景能力与商业许可**等核心维度给出直观对比：

| 对比维度 | **Velox (`v0.5`)** | **GPUI** | **Slint** | **Iced** | **egui** | **Tauri / Electron** | **Flutter / Qt** |
| --- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **开发语言与语法** | **纯 Rust Tailwind 链式 API**（零外部 DSL） | 纯 Rust（Tailwind 风格） | 专有 `.slint` DSL + Rust/C++/JS | 纯 Rust（Elm 架构） | 纯 Rust（即时模式） | HTML/CSS/JS + Rust/Node | Dart / C++ & QML |
| **开箱即用商业级组件** | **内置 75+ Shadcn 主题组件**（含代码编辑器/图表/日历/OTP/AI 对话） | 核心原语为主（完整组件需三方生态） | 标准桌面控件，现代 SaaS 风格需定制 | 基础控件为主，商业套件较少 | 偏工具/调试风，深度美化成本高 | 依赖庞大前端组件库生态 | 组件丰富，但非 Rust 原生 |
| **多窗口与 OS 文件拖放** | **共享 GPU 原生多窗口 + 跨窗 `Signal` + 声明式 `on_file_hover`/`on_file_drop`** | 原生多窗口 + 文件拖放 | 支持多窗口 | 多窗口 Daemon + 文件事件 | 多视口 + 文件拖放 | OS 多窗口 + DOM 拖放 | 多窗口 + OS 拖放 |
| **渲染引擎与局部重绘** | **wgpu 窗口级持久局刷（-41%–77%）+ 自动软件回退** | 自研 GPU 管线（无内置软光栅回退） | Skia / FemtoVG / 软件（支持缓冲复用局刷） | wgpu / tiny-skia | 三角网格 + 位图图集（多为整帧重绘） | 系统 WebView / Chromium 合成器 | Impeller / Skia / Qt Quick |
| **矢量曲线文字与排版** | **混合 Slug 2.0 GPU 曲线 + `swash` 连字/可变字体 + 原生 IME** | 平台原生字形光栅化 | 依赖 Skia / 平台字形 | cosmic-text 位图图集 | 基础位图字形图集 | 浏览器文本栈 | Skia / HarfBuzz |
| **内存体积与静止功耗** | **纯原生二进制 · 4.19 MiB 离屏池 · 0% CPU 休眠** | 低内存、事件驱动低功耗 | 轻量、事件驱动 | 轻量、事件驱动 | 轻量，但常需手动控制按需重绘 | WebView / Chromium 常驻内存较高 | 运行时体积偏大（Dart VM / Qt 库） |
| **声明式物理动效** | **内置动效 2.0**（Q4 亚像素二阶弹簧、`.auto_animate()`、幽灵退场、FLIP） | 动画需偏手工状态驱动 | 声明式属性过渡动画 | 动效生态较轻 | 需手写插值 | CSS / JS 动效 | 动效体系完善 |
| **高密度 2D 画布 & 大数据** | **内置 `velox-canvas`**（GPU 实例化旋转 OBB、Hilbert R-Tree、百万行表、10 万点波形、自定义 WGSL） | 需自行封装 Canvas | 需自行封装 | Canvas 原语需自建空间索引 | Plot 偏基础，超大场景需自研 | Canvas2D / WebGL 跨语言桥接开销大 | CustomPainter / QGraphicsView |
| **跨平台覆盖** | **Win / macOS / Linux (Pure Wayland) / Android / iOS / HarmonyOS / WASM** | 聚焦桌面端（macOS / Linux / Win） | 桌面 / 移动 / Web | 桌面 / Web | 桌面 / Web / Mobile | 桌面 / 移动 | 移动 / 桌面 / Web |
| **零拷贝嵌入既有应用** | **内置 `gpu-interop` C ABI（DX12 / DMA-BUF / IOSurface 嵌入 Qt / WPF / WinUI 3 / GTK4）** | 独立应用窗口为主 | 独立窗口 / 集成 | 独立窗口为主 | 可接入现有渲染循环 | 难以作为轻量 HUD 零拷贝内嵌 | 主体框架绑定强 |
| **商业闭源授权** | **`MPL-2.0`（闭源免费静态链接，零授权费）** | Apache-2.0（上层应用生态含 GPL） | GPLv3 / 署名免版税或付费商业许可 | MIT | MIT / Apache-2.0 | MIT / Apache-2.0 | BSD（Flutter） / 付费商业许可（Qt） |

> **一句话选型建议**：如果你想要 **GPUI 般的现代 Rust 审美与极致性能**、**Slint 级的低功耗局刷纪律**、**原生多窗口与文件拖放体验**、**Shadcn 级的 75+ 开箱即用商业组件**，同时需要 **桌面/移动/Web 全平台覆盖、百万行级专业画布能力与零授权费的 `MPL-2.0` 闭源商用保障** —— **Velox 就是为你准备的。**

---

## v0.5 核心引擎突破

> **`velox-kit = "0.5"` 已正式发布至 crates.io！** 本次版本聚焦真实生产环境的**帧耗、显存、原生桌面多窗与拖放体验、高 DPI 清晰度与物理动效精度**：

- **🖥️ 原生 OS 多窗口与声明式文件拖放**：支持启动期多窗口及运行期任意回调动态控制（`acx.open_window`、`acx.close_window` / `close_window_by_id`、`acx.set_window_title`），共享单一 `wgpu::Device` 并自动通过跨窗 `Signal<T>` 唤醒重绘，内置 `application().build_headless_multi(...)` 多窗无头测试驱动；任意 `div()` 直接挂载 `.on_file_hover(...)` 与 `.on_file_drop(...)` 即可处理多文件原子批次拖放、悬停高亮、`stop_propagation()` 冒泡控制与模态遮挡隔离。
- **🪟 窗口级 GPU 局部重绘（Partial Repaint）**：引入持久化渲染目标，自动区分全帧与复用缓冲状态，仅对脏区裁剪编码并回拷显示；1080p / 4K 局部交互实测帧耗降低 **41%–77%**，并针对高倍 DPI 细线亚像素偏移、圆角裁剪溢出长文本与交换链退避重试完成像素级加固。
- **🔤 混合全局 Slug 2.0 矢量字形 + `swash` 塑形**：`>= 28px` UI 标题与 `velox-canvas` 共享同一套 16B `f16` 曲线缓冲，大幅降低显存重复占用；可选开启 `features = ["swash"]` 获得完整 OpenType GSUB/GPOS 连字、可变字体轴（`wght/wdth/slnt/opsz`）与多脚本自动分项（中英混排零缺失）。
- **🪶 LayerPool 离屏显存直降 86%**：重构 Dual Kawase 模糊与离屏图层池释放策略，画廊峰值离屏显存从 **30.19 MiB 降至 4.19 MiB**。
- **🌀 Q4 亚像素（1/16 px）二阶物理弹簧**：利用现有对齐空洞实现 **0 字节结构体膨胀** 的 1/16 像素级平滑飞行，小字号动效飞行中自动线性采样、静止后切回最近邻保持像素级锐利。
- **⚡ HiDPI 多条带软件文本度量预计算**：1.5× / 2.0× 高分屏多条带软件光栅路径耗时直降 **63%–65%**，无硬件 GPU 环境下依然轻快流畅。

---

## 30 秒极速上手

在 `Cargo.toml` 中引入唯一推荐入口 `velox-kit`：

```toml
[dependencies]
velox-kit = "0.5"
```

不到 40 行纯 Rust，启动你的第一个 GPU 硬件加速原生应用：

```rust
use velox_kit::prelude::*;

pub struct HelloWorld {
    clicks: u32,
}

impl View for HelloWorld {
    fn render<'a>(&mut self, cx: &'a mut Scope<Self>) -> Element<'a> {
        let on_click = cx.listener(|this, _: ClickEvent, _| {
            this.clicks += 1;
        });

        div()
            .flex_col()
            .gap(12)
            .size_full()
            .items_center()
            .justify_center()
            .bg(cx.theme().background)
            .child(
                cx,
                text(fmt!(cx, "Hello, Velox! ({})", self.clicks))
                    .size(20)
                    .color(cx.theme().foreground),
            )
            .child(
                cx,
                Button::new(1, "Let's Go!")
                    .primary()
                    .medium()
                    .on_click(on_click),
            )
            .into_element(cx)
    }
}

fn main() {
    velox_kit::application().run(|cx| {
        velox_kit::init(cx);
        velox_kit::open_window(
            WindowOptions::new("Hello Velox").size(480, 320),
            cx,
            |cx| cx.new(|_| HelloWorld { clicks: 0 }),
        )
        .expect("Failed to open window");
    });
}
```

### 一条命令亲身体验 17 页实机组件画廊

```bash
# 克隆仓库并立即运行原生 GPU 硬件加速桌面画廊（1280×820）
git clone https://github.com/cnwzhu/velox.git && cd velox
cargo run -p desktop_app

# 直达高光演示页（支持亮色主题与中/英/日三语实时热切换）
cargo run -p desktop_app -- --story window                 # 原生多窗口与声明式 OS 文件拖放
cargo run -p desktop_app -- --story canvas                 # 2,300+ 旋转 OBB 画布 & 全景鹰眼
cargo run -p desktop_app -- --story motion                 # 动效 2.0（AutoAnimate / FLIP / 二阶弹簧）
cargo run -p desktop_app -- --story effects                # 实时毛玻璃、OKLab 渐变、27 种混合模式
cargo run -p desktop_app -- --story chat                   # AI 流式对话 & 思维链波浪
cargo run -p desktop_app -- --story inputs --light --lang zh
```

---

## 实机效果预览

以下全部截图均由 Velox 原生引擎在 **1280×820（2× HiDPI）** 下实机渲染导出 —— **0 WebView、0 HTML/CSS、100% 纯 Rust**：

### 亮色 / 暗色主题与多语言实时热切换

| 暗色主题（英文） | 亮色主题（中文零重启切换） |
| :---: | :---: |
| ![Overview Dark](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-overview-dark.png) | ![Overview Light ZH](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-overview-light-zh.png) |
| 完整应用壳层、细粒度响应式仪表盘、Tokio 异步任务演示与现代语义色板。 | 顶栏一键即时切换亮/暗主题与静态多语言目录，全部组件同步平滑过渡。 |

### 原生多窗口、OS 文件拖放与模态浮层

| 原生 OS 多窗口（共享 GPU）与声明式文件拖放 | 对话框、抽屉与模态防穿透遮罩 |
| :---: | :---: |
| ![Window & Drop](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-window-drop.png) | ![Overlays](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-overlays.png) |
| 运行期 `acx.open_window`、跨窗 `Signal<T>` 同步、动态改标题与嵌套 `on_file_drop` 拖放区。 | 物理弹簧 `Dialog`、`AlertDialog`、`Modal`、四向 `Sheet` 与 `.occlude_hit()` 遮挡拦截。 |

### 高密度 2D 交互画布 & 声明式物理动效 2.0

| 2D 旋转 OBB 画布、全景 Minimap 与 LiquidGlass | 动效 2.0（AutoAnimate / FLIP / 橡皮筋 / 二阶弹簧） |
| :---: | :---: |
| ![Interactive Canvas](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-canvas.png) | ![Motion & Physics](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-motion.png) |
| 多槽 GPU 实例化 2,300+ 旋转 OBB 座位、全景鹰眼、AI 节点图、百万行表格与 10 万点波形。 | 容器零配置增删重排与幽灵退场、合成层 FLIP 圆角逆缩放、橡皮筋阻尼与 0% CPU 收敛。 |

### GPU 特效实验室 & 导航选项卡 / 手风琴

| 实时毛玻璃、OKLab 渐变与 27 种混合模式 | 悬浮分段页签、共享元素弹簧下划线与手风琴 |
| :---: | :---: |
| ![Effects & Shaders](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-effects.png) | ![Tabs & Navigation](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-navigation.png) |
| 感知均匀 OKLab 渐变、双圆焦点径向光球、实时 Acrylic 毛玻璃、27 种混合模式与 SVG 裁剪。 | 立体深槽 `Segmented`、`Underline` 共享元素单线弹簧滑块、对称开关 `Accordion` 与分页器。 |

### AI 流式对话 & 富文本 / 矢量画布

| AI 对话流与流式打字机 | 富文本 BiDi / Emoji、图片管线与矢量雷达 |
| :---: | :---: |
| ![AI Chat](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-chat.png) | ![Engine Lab](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-engine.png) |
| 弹簧弹入消息气泡、3 点思考波浪、流式光标、互动表情与回底悬浮按钮。 | 多字族/编程连字/双向文本排版、严格预算 PNG 图片缓存、九宫格拉伸与抗锯齿矢量画布。 |

### 现代输入表单 & 原生代码编辑器

| 密码小眼睛、分格 OTP、选择器与日历 | 多行 Rust 语法高亮代码编辑器（原生 IME 光标跟随） |
| :---: | :---: |
| ![Inputs & Select](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-inputs.png) | ![Code Editor](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-editor.png) |
| 一键清空输入、带小眼睛切换的密码框、无外框分组 OTP 验证码、取色器与对称开关弹层。 | 增量语法高亮、软折行、亚像素鼠标拖选、双/三击选词选行、系统剪贴板与像素级输入法跟随。 |

### 语义按钮体系 & 数据表与交互图表

| 8 档语义按钮与切换组 | 可排序数据表、指标列表与交互式动画图表 |
| :---: | :---: |
| ![Buttons & Toggle](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-buttons.png) | ![Data & Charts](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-data.png) |
| 8 种语义变体、无闪烁平滑悬停过渡、Loading 加载态、圆角胶囊与 `ToggleGroup`。 | 支持排序与选中的 `DataTable`、树形目录、Diff 对比及带悬停追踪与扇区弹出动画的 `Chart`。 |

---

## 高价值商业落地场景

- **🤖 AI 原生客户端与多 Agent 工作台**：开箱拥有流式对话气泡、思考波浪指示器、代码高亮块、独立悬浮检视子窗口、文件拖放上传与 AI DAG 节点编排图，告别 Electron 吃满用户内存的痛点，后台常驻 **0% CPU**。
- **📊 金融终端、量化看盘与科学仪器软件**：多屏多窗口共享单一 GPU 设备，配合百万行虚拟电子表格、10 万点 LTTB 降采样实时波形、K 线/折线/面积/柱状/环形图表与 L2 原地局部重排，高频行情推送稳如磐石。
- **🗺️ 交互式 2D 编辑器、票务选座与工业监控大屏**：依托 `velox-canvas` 的 GPU 实例化 SDF 与 Hilbert R-Tree，海量旋转节点丝滑平移缩放，还可注入自定义 WGSL 着色器。
- **🧩 存量桌面软件（Qt / WPF / WinUI 3 / GTK4）平滑焕新**：无需推倒重来，启用 `gpu-interop` 即可将 Velox 作为零拷贝透明 GPU 面板嵌入现有业务主窗体，快速上线现代 UI 模块。

---

## 75+ 开箱即用组件生态

| 类别 | 内置组件 |
| --- | --- |
| **基础与表单** | `Button`、`Toggle`、`ToggleGroup`、`Checkbox`（三态）、`RadioGroup`、`Switch`、`Slider`、`TextInput`（清空 / 密码小眼睛 / 拖选 / 右键剪贴板）、`NumberInput`、`OtpInput`、`Textarea`、`Select`、`Dropdown`、`ColorPicker`、`Calendar` |
| **导航与布局** | `Sidebar`、`Tabs`（分段 / 下划线 / 胶囊）、`Accordion`、`Breadcrumb`、`Stepper`、`Pagination`、`StatusBar`、`ResizableSplit`、`VirtualList`、`Navigator` |
| **反馈与浮层** | `Dialog`、`AlertDialog`、`Modal`、`Sheet`（四向抽屉）、`Notification`、`Toast`、`Alert`、`Badge`、`Tag`、`Tooltip`、`Popover`、`ContextMenu`、`ProgressBar`、`ArcGauge`、`Spinner`、`Skeleton`、`Rating`、`Avatar`、`Kbd` |
| **数据与专业场景** | `DataTable`、`List`、`Tree`、`Chart`（折线 / 面积 / 柱状 / 环形饼图 / K 线，含悬停追踪与 Morphing 动效）、`Diff`、`DescriptionList`、`CodeEditor`、`SyntaxEditor`、`Message` / `Bubble` / `MessageScroller`（AI 对话流）、`Settings` |
| **特效、动效与图形** | `SpringAnimator`、`SpringProgress`、`SpringCard`、`SpringReveal`、`Carousel`、`Roller`、`VectorCanvas`、`RichText`、`Image`（内置 PNG/BMP 解码与 `NineSlice`）、`Svg`、`Icon`（21 个内置 Lucide 矢量图标）、`SurfaceCanvas`（外部零拷贝纹理） |

---

## 全平台矩阵与按需特性

| 目标平台 | 支持形态 | 示例入口 |
| --- | --- | --- |
| **Windows / macOS / Linux** | 原生多窗口（`wgpu` 共享 GPU 局刷加速 / 自动软件回退 / Pure Wayland）+ OS 文件拖放 | `examples/desktop_app`、`examples/hello_world` |
| **Android / iOS / HarmonyOS** | 原生 Surface / Metal / XComponent 宿主桥接 | `examples/android_app`、`examples/ios_app`、`examples/harmony_app` |
| **Web (WASM)** | WebAssembly Canvas / WebGPU 运行时 | `examples/web_app` |
| **既有桌面框架零拷贝嵌入** | 统一 C ABI + DX12 / Vulkan DMA-BUF / Metal IOSurface（Qt6 / WPF / WinUI 3 / GTK4） | `features = ["gpu-interop"]` |

按项目需要自由裁剪特性，**用不到的依赖零引入**：

```toml
[dependencies]
# 默认开箱即用：原生多窗口 + 文件拖放 + GPU 硬件局刷 + Slug 2.0 + 75+ 主题组件 + 2D 交互画布
velox-kit = "0.5"

# 启用 OpenType 高级塑形/可变字体、Tokio 异步调度与自定义 WGSL 着色器
# velox-kit = { version = "0.5", features = ["swash", "tokio", "custom-shader"] }

# 启用跨框架零拷贝 GPU 互操作（嵌入 Qt / WPF / WinUI 3 / GTK4 等存量应用）
# velox-kit = { version = "0.5", features = ["gpu-interop"] }

# 极简轻量纯软件渲染模式（无 GPU 环境 / 远程桌面 / 极限小体积）
# velox-kit = { version = "0.5", default-features = false, features = ["winit", "component"] }
```

---

## 模块化工作区架构

| Crate | 职责定位 |
| --- | --- |
| **`velox-kit`** | 推荐应用层一站式入口，统一整合引擎、组件、交互画布与异步适配 |
| **`velox-component`** | 75+ Shadcn 风格主题组件库与 `motion` 物理弹簧动效体系 |
| **`velox-canvas`** | 高密度 2D 交互画布（Hilbert R-Tree、语义 LOD、视口控制器与 `Minimap`） |
| **`velox-base`** | 无头可组合组件原语、代码编辑器、虚拟列表与路由栈 |
| **`velox-engine`** | 核心布局、原生多窗口与文件拖放运行时、窗口 GPU 局刷、Slug 2.0 字形、动效 2.0、富文本与图片解码 |
| **`velox-async`** | 可选 `tokio` / `smol` 异步调度器集成 |

> **AI 辅助开发开箱增强**：仓库内置遵循渐进式披露规范的编码与界面设计技能（[skills/velox-kit](skills/velox-kit/SKILL.md)、[skills/velox-design-guides](skills/velox-design-guides/SKILL.md)），接入即可让 AI 编码助手写出地道、高颜值且符合性能最佳实践的 Velox 应用。

---

## 常用开发与验收命令

```bash
# 运行全工作区自动化单元测试与画廊集成测试
cargo test --workspace

# 导出任意故事页的 2x HiDPI 无损 PNG 快照
cargo run -p desktop_app -- --story window --scale 2 --save-png preview.png

# 切换内置纯软件光栅渲染器运行
cargo run -p desktop_app -- --software
```

可用 `--story` 页面：`overview` · `buttons` · `selection` · `sliders` · `inputs` · `navigation` · `editor` · `overlays` · `feedback` · `data` · `icons` · `effects` · `motion` · `engine` · `chat` · `canvas` · `window`


---

## 开源协议与商业友好承诺

本项目基于 **Mozilla Public License 2.0 (`MPL-2.0`)** 开源，完整条款见 [LICENSE](LICENSE)。

- ✅ **闭源商业软件完全免费可用**：你可以自由地将未修改的 Velox 静态链接至开源项目或闭源商业产品中，**零按席位授权费、零闭源传染**；
- ✅ **生态共建公平透明**：仅当你修改了 Velox 框架自身的源代码文件时，需将对应框架文件的修改按 `MPL-2.0` 开源回馈社区。

<div align="center">

**如果 Velox 帮你省下了数周造轮子时间，或让你的 Rust 客户端焕然一新 —— 欢迎点亮右上角 ⭐ Star 支持项目持续演进！**

</div>
