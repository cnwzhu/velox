<div align="center">

# Velox

**用纯 Rust 轻松构建极速、现代的原生应用 —— 内置 75+ 开箱即用组件，告别 WebView 臃肿。**

一套简洁的声明式 Rust 代码，覆盖 **桌面 · 移动 · Web**，带来 60–144fps 丝滑原生体验。<br />
自带 **深/浅色主题**、**多语言热切换**、**无边框自定义标题栏**、**原生系统托盘**、**原生多窗口与文件拖放**、**流畅弹簧动效** 与 **0% CPU 静止休眠**。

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
  <a href="#为什么选择-velox">为什么选择</a> &nbsp;·&nbsp;
  <a href="#性能基准测试">性能基准</a> &nbsp;·&nbsp;
  <a href="#快速开始">快速开始</a> &nbsp;·&nbsp;
  <a href="#实机画廊预览">实机预览</a> &nbsp;·&nbsp;
  <a href="#框架对比">框架对比</a> &nbsp;·&nbsp;
  <a href="#内置能力一览">组件与平台</a> &nbsp;·&nbsp;
  <a href="#开源协议">商业许可</a>
</p>

<img src="https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-overview-dark.png" alt="Velox Component Gallery" width="920" />

</div>

---

## 为什么选择 Velox？

开发跨平台客户端时，团队往往不得不在 **“Electron 占用大量内存与电量”** 和 **“原生工具包缺少现成组件、开发周期漫长”** 之间二选一。Velox 让你开箱即得现代审美与原生性能：

- **🎨 75+ 现代主题组件开箱即用** — 统一清爽的设计风格，内置深/浅色主题平滑切换与零重启多语言支持。从按钮、表单、弹窗、侧边抽屉，到数据表、交互图表、语法高亮代码编辑器和 AI 对话流一应俱全。
- **🪟 完整原生桌面交互体验** — 支持随时开关与管理多个原生系统窗口并自动同步状态；支持隐藏系统标题栏打造一体化自定义顶栏（带拖拽、双击最大化、边缘缩放及 Windows 右键系统菜单）；内置原生系统托盘（支持自定义图标、右键菜单、托盘显隐切换与任务栏重启自动恢复）；支持直接从资源管理器/访达拖放单个或多个文件。
- **⚡ 轻快省电、高分屏锐利清晰** — 默认 GPU 硬件加速（支持持久化离屏局部 Scissor 重绘）并可无 GPU 自动软件回退，内置 O(1) Clean SubView 缓存与 O(log N) 列表二分裁剪，任意缩放倍率下文字图标锐利清晰，每行内存增量仅 **~2.4 KB**，静止时自动进入 **0.01% CPU（`0.11 ms/s`）** 零轮询休眠。
- **✨ 自然流畅的内置动效** — 少量代码即可获得弹性过渡、列表平滑重排、主题色渐变与实时毛玻璃效果。
- **🗺️ 内置交互式 2D 画布** — 轻松承载数千图形元素的平滑缩放与框选、全景鹰眼缩略图、节点编排图、大表格与实时曲线图。
- **🌍 全平台覆盖且商业友好** — 支持 **Windows、macOS、Linux、Android、iOS、HarmonyOS 与 Web**，支持平滑嵌入现有 Qt / WPF / WinUI 3 / GTK4 应用，采用免版税的 **`MPL-2.0`** 协议。

---

## 性能基准测试

基于开源 [`gui-bench`](https://github.com/Zortax/gui-bench)（`fakeland` Wayland 合成器，**1280×800 @ 144Hz**）标准套件实测，覆盖完整仪表盘场景（**3,000 条真实非虚拟化订单行 / 33,228 个元素**）与 **100 万行**虚拟列表场景：

> **测试环境**：WSL2 Debian · Intel i7-12700H（纯 CPU 软件渲染）与 NVIDIA RTX 3060 Laptop GPU（Mesa Dozen `/dev/dxg` Vulkan-over-D3D12）。在原生 Linux / Windows 显卡驱动下可进一步消除 WSL2 翻译层约 2.5–3 ms/帧的固定呈现开销。

### 33,228 元素仪表盘（`app/144hz/3000`）与百万行列表（`list/1M`）实测数据

| 测试项 | Velox CPU（软件渲染） | Velox GPU（WSL2 RTX 3060） | 说明 |
| :--- | :---: | :---: | :--- |
| **144Hz 实时动画（`live`）** | **`144.0 FPS`**（`0.69 ms/f`，**0% 掉帧**） | **`131.0 FPS`**（`3.20 ms/f`） | 30 → 3,000 行全程 O(1) 平坦 |
| **悬停延迟（`hover-nav` / `hover-row`）** | **`0.87 ms`** / **`3.12 ms`** | `3.06 ms` / `6.58 ms` | 规模斜率 **`-0.023 ms / 1k`** 元素（纯 O(1)） |
| **键盘输入（`key-type`）** | **`1.43 ms`**（`1.60 ms/f`） | `8.61 ms`（`5.66 ms/f`） | 子视图保留缓存跳过 3,000 行重建 |
| **弹出菜单（`click-menu`）** | **`3.94 ms`**（`4.86 ms/f`） | **`7.29 ms`**（`3.98 ms/f`） | 浮层与主表完全隔离 |
| **页面切换（`messages` / `overview`）** | `19.21 ms` / `20.91 ms` | **`10.69 ms`** / **`8.90 ms`** | GPU 模式 30 → 3,000 行几乎零增长 |
| **实时搜索（`hide` / `restore`）** | **`3.24 ms`** / `23.98 ms` | `8.54 ms` / `29.60 ms` | 瞬时隐藏；全量 3,000 行恢复重建 |
| **3,000 行排序（`click-sort`）** | **`17.74 ms`** | `20.66 ms` | 全量重排与布局求解 |
| **窗口缩放（`resize`）** | **`14.30 ms`** | `55.57 ms` *（WSL2 换链开销）* | 整树响应式重算 |
| **144Hz 平滑滚动掉帧率（300 / 1k / 3k）** | `4.2%` / `3.5%` / `2.8%` | **`0.0%` / `0.0%` / `0.7%`** | 3k 行惯性快滑（fling）：**`144.0 FPS`（0% 掉帧）** |
| **100 万行虚拟列表（`list/1M`）** | **`142–144 FPS`**（`4.81 ms/f`，`23.8 MiB`） | **`144.0 FPS`**（`2.80 ms/f`，**0% 掉帧**） | 平滑滑与惯性滑双满帧 144Hz |
| **内存增量（30 → 3,000 行）** | **`2.45 KB / 行`**（`20.4 → 27.5 MiB`） | **`2.40 KB / 行`**（`128.2 → 135.1 MiB`） | 紧凑帧池与布局节点设计 |
| **待机空闲 CPU（`app/3000`）** | **`0.11 ms/s`**（约 0.01% CPU） | *（WSL2 驱动线程）* | 事件驱动零轮询休眠 |

**大节点树保持 O(1) 延迟的核心机制**：
- **Clean SubView Pass-4 区间复用（`SubViewPass4Cache`）**：未脏且几何/裁剪/滚动/焦点一致的子视图直接批量复用上一帧纯净 `DrawOp` 与 `HitRegion` 切片，零遍历跳过整棵子树。
- **单调 `FlexCol` 缓存与 O(log N) 二分裁剪**：单调纵向容器跳过重复线性排布，通过 `partition_point` 精准定位可视区子项（即使在存在活动键盘焦点时也保持二分快路径）。
- **GPU 持久化目标局部 Scissor 重绘**：单遍 64×64 空间分桶遮挡剔除 + 脏矩形局部提交，跳过干净区域重绘与重复遮挡网格构建。
- **零堆抖动帧级内存池**：基于实际写入字节水位线的 Bump Arena 增量保留机制，可连续跨数万帧复用子树并避免堆分配抖动。

---

## 快速开始

在 `Cargo.toml` 中添加 `velox-kit`：

```toml
[dependencies]
velox-kit = "0.5.4"
```

约 35 行纯 Rust 即可启动你的第一个原生桌面应用：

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

### 一条命令体验 17 页交互式组件画廊

```bash
git clone https://github.com/cnwzhu/velox.git && cd velox
cargo run -p desktop_app

# 或直接打开指定演示页面
cargo run -p desktop_app -- --story window                 # 多窗口与文件拖放
cargo run -p desktop_app -- --story canvas                 # 交互式 2D 画布与鹰眼
cargo run -p desktop_app -- --story effects                # 毛玻璃、渐变与混合模式
cargo run -p desktop_app -- --story chat                   # AI 流式对话界面
cargo run -p desktop_app -- --story overview --light --lang zh
```

---

## 实机画廊预览

以下截图均由 Velox 在 **1280×820（2× 高分屏）** 下原生实机渲染导出 —— **100% 纯 Rust，无 WebView**：

### 主题切换、自定义标题栏与实时多语言

| 深色主题（英文） | 浅色主题（中文零重启切换） |
| :---: | :---: |
| ![Overview Dark](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-overview-dark.png) | ![Overview Light ZH](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-overview-light-zh.png) |
| 无边框一体化标题栏、五类清晰目录导航、实时仪表盘、异步任务与语义色板。 | 无需重启即可在深/浅色主题与中、英、日三语之间平滑切换。 |

### 原生多窗口、文件拖放与浮层组件

| 原生多窗口与文件拖放 | 对话框、抽屉与浮动通知 |
| :---: | :---: |
| ![Window & Drop](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-window-drop.png) | ![Overlays](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-overlays.png) |
| 运行期动态创建/关闭/重命名子窗口并共享实时状态，支持单/多文件拖放区域。 | 弹性入场对话框、高危确认弹窗、居中模态框、侧边抽屉与右上角浮动通知。 |

### 交互式 2D 画布与弹性动效

| 2D 交互画布、全景鹰眼与节点图 | 物理弹簧动效与列表平滑重排 |
| :---: | :---: |
| ![Interactive Canvas](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-canvas.png) | ![Motion & Physics](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-motion.png) |
| 流畅平移缩放数千图形元素，配套鹰眼缩略图、节点编排、电子表格与曲线图。 | 自然物理弹簧、容器自动重排、顺滑进出场过渡与边缘回弹手感。 |

### 视觉特效与导航控件

| 实时毛玻璃、渐变与混合模式 | 页签、折叠面板、步骤条与分页 |
| :---: | :---: |
| ![Effects & Shaders](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-effects.png) | ![Tabs & Navigation](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-navigation.png) |
| 实时背景毛玻璃模糊、线性/径向/锥形渐变以及丰富的图层混合模式。 | 分段、弹簧下划线与胶囊三种页签，搭配手风琴折叠、步骤条与分页器。 |

### AI 对话流与富媒体展示

| AI 流式对话界面 | 富文本、图片与矢量绘图 |
| :---: | :---: |
| ![AI Chat](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-chat.png) | ![Engine Lab](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-engine.png) |
| 弹性消息气泡、思考波浪指示器、流式打字效果、快捷提问与互动表情。 | 多样式富文本、Emoji、内置图片显示、九宫格缩放与抗锯齿矢量图形。 |

### 表单、反馈与系统设置

| 输入框、验证码、取色器与日历 | 警示横幅、徽章、评分与对话气泡 |
| :---: | :---: |
| ![Inputs & Select](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-inputs.png) | ![Alerts & Badges](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-feedback.png) |
| 带清空/密码显隐的输入框、分格 OTP 验证码、下拉选择、取色器与日历。 | 语义警示横幅、可关闭标签、快捷键徽标、在线状态头像、星级评分与弹层提示。 |

| 代码编辑器（语法高亮与输入法跟随） | 设置面板与 21 枚内置矢量图标 |
| :---: | :---: |
| ![Code Editor](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-editor.png) | ![Settings & Icons](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-icons.png) |
| 多行 Rust 语法高亮编辑器，支持软折行、鼠标拖选、系统剪贴板、撤销重做与中文输入法。 | 分组偏好设置面板与 21 枚高分屏无损缩放矢量图标。 |

| 语义按钮体系与切换组 | 可排序数据表、树形目录与动画图表 |
| :---: | :---: |
| ![Buttons & Toggle](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-buttons.png) | ![Data & Charts](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-data.png) |
| 8 种语义按钮变体、多档尺寸、加载状态、胶囊样式与多选切换组。 | 支持排序与选中的表格、指标列表、树形目录、代码差异对比与交互图表。 |

---

## 框架对比

| 对比项 | **Velox** | **GPUI** | **Slint** | **Iced** | **egui** | **Tauri / Electron** |
| --- | :---: | :---: | :---: | :---: | :---: | :---: |
| **开发方式** | 纯 Rust（Tailwind 风格） | 纯 Rust | 专有 `.slint` 语法 | 纯 Rust（Elm） | 纯 Rust（即时模式） | HTML / CSS / JS |
| **现成主题组件** | **内置 75+ 现代组件** | 原语为主 + 三方生态 | 标准桌面控件 | 基础控件为主 | 偏工具/调试风 | 依赖前端生态 |
| **原生桌面体验** | **多窗口、自定义标题栏、系统托盘、文件拖放** | 多窗口与拖放 | 多窗口 | 多窗口与拖放 | 多视口与拖放 | 完整桌面 + Web |
| **动效与视觉特效** | **内置弹簧、自动重排、毛玻璃** | 偏手动驱动 | 内置属性过渡 | 轻量动效 | 手动插值 | CSS / JS |
| **2D 画布与数据** | **内置画布、鹰眼、交互图表** | 需自研 | 需自研 | 基础画布 | 基础图表 | Canvas2D / WebGL |
| **内存与待机功耗** | **~2.4 KB/行 · 0.01% 静止 CPU** | 轻量 | 轻量 | ~22 KB/行 | 轻量 | WebView 内存较高 |
| **平台覆盖** | **桌面、移动、鸿蒙、Web** | 桌面端 | 桌面、移动、Web | 桌面、Web | 桌面、Web、移动 | 桌面、移动 |
| **商业闭源授权** | **`MPL-2.0`（免费）** | Apache-2.0 | GPLv3 / 付费 | MIT | MIT / Apache-2.0 | MIT / Apache-2.0 |

---

## 适合哪些产品？

- **AI 桌面客户端与多 Agent 工作台** — 开箱即用的流式对话、代码高亮、多窗口协作、文件拖放上传与节点图，告别 Electron 高内存占用。
- **数据看板、金融工具与开发软件** — 流畅的数据表、实时交互图表、多屏窗口、代码编辑器与原生深/浅色主题。
- **2D 图形编辑器、选座图与监控大屏** — 丝滑缩放平移的交互式画布、鹰眼缩略图与高密度场景拾取。
- **存量桌面应用渐进焕新** — 无需推倒重写，可将 Velox 界面直接嵌入现有 Qt、WPF、WinUI 3 或 GTK4 程序中。

---

## 内置能力一览

### 75+ 开箱即用组件
- **表单控件**：`Button`、`Toggle`、`ToggleGroup`、`Checkbox`、`RadioGroup`、`Switch`、`Slider`、`TextInput`、`NumberInput`、`OtpInput`、`Textarea`、`Select`、`Dropdown`、`ColorPicker`、`Calendar`
- **导航与浮层**：`Sidebar`、`Tabs`、`Accordion`、`Breadcrumb`、`Stepper`、`Pagination`、`StatusBar`、`ResizableSplit`、`Dialog`、`AlertDialog`、`Modal`、`Sheet`、`Notification`、`Alert`、`Badge`、`Tag`、`Tooltip`、`Popover`、`ContextMenu`
- **数据与工作台**：`DataTable`、`List`、`Tree`、`Chart`、`Diff`、`DescriptionList`、`CodeEditor`、`SyntaxEditor`、`Message` / `Bubble`（AI 对话）、`Settings`、`InteractiveCanvas`、`Minimap`
- **反馈与媒体**：`ProgressBar`、`ArcGauge`、`Spinner`、`Skeleton`、`Rating`、`Avatar`、`Kbd`、`RichText`、`Image`、`Svg`、`Icon`（21 枚内置图标）

### 模块结构与可选特性

```toml
[dependencies]
# 推荐一站式入口（GPU 加速 + 75+ 组件 + 多窗口与文件拖放 + 2D 画布）
velox-kit = "0.5.4"

# 按需开启高级排版/可变字体、Tokio 异步运行时、自定义着色器与帧性能指标导出
# velox-kit = { version = "0.5.4", features = ["swash", "tokio", "custom-shader", "frame-metrics"] }

# 轻量纯软件渲染模式（无需 GPU）
# velox-kit = { version = "0.5.4", default-features = false, features = ["winit", "component"] }
```

| Crate | 说明 |
| --- | --- |
| **`velox-kit`** | 推荐应用开发一站式入口 |
| **`velox-component`** | 75+ 主题组件与动效工具 |
| **`velox-canvas`** | 交互式 2D 画布与鹰眼缩略图 |
| **`velox-base`** | 无样式基础控件原语与代码编辑器 |
| **`velox-engine`** | 核心布局、窗口、渲染与排版引擎 |
| **`velox-async`** | 可选 `tokio` / `smol` 异步集成 |

> **对 AI 编程友好**：直观的纯 Rust 链式 API，无复杂外部模板语法，并随仓附带渐进式开发指南（[skills/velox-kit](skills/velox-kit/SKILL.md)、[skills/velox-design-guides](skills/velox-design-guides/SKILL.md)）。


---

## 开源协议

基于 **Mozilla Public License 2.0 (`MPL-2.0`)** 开源，完整条款见 [LICENSE](LICENSE)。

- **商业闭源免费使用**：静态链接未修改的 Velox 无需任何授权费。
- 仅当你修改了 Velox 框架自身的源代码文件时，才需按 `MPL-2.0` 开源对应文件的改动。

<div align="center">

**如果 Velox 帮你更快打造出更出色的 Rust 应用，欢迎点亮右上角 ⭐ Star 支持！**

</div>
