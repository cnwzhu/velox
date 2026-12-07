<div align="center">

# Velox

**用纯 Rust 构建极速、现代的原生应用 —— 33k+ 元素平坦 O(1) 扩展、75+ 主题组件开箱即用、告别 WebView 臃肿。**

一套简洁的声明式 Rust 代码，覆盖 **桌面 · 移动 · Web**，带来 60–144fps 丝滑原生体验。<br />
自带 **深/浅色主题**、**多语言热切换**、**无边框自定义标题栏**、**原生系统托盘**、**原生多窗口与文件拖放**、**流畅弹簧动效** 与 **0.01% CPU 静止休眠**。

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
  <a href="#性能基准与跨框架对比">性能基准</a> &nbsp;·&nbsp;
  <a href="#快速开始">快速开始</a> &nbsp;·&nbsp;
  <a href="#实机画廊预览">实机预览</a> &nbsp;·&nbsp;
  <a href="#特性对比">特性对比</a> &nbsp;·&nbsp;
  <a href="#内置能力一览">组件与平台</a> &nbsp;·&nbsp;
  <a href="#开源协议">商业许可</a>
</p>

<img src="https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-overview-dark.png" alt="Velox Component Gallery" width="920" />

</div>

---

## 为什么选择 Velox？

开发跨平台客户端时，团队往往不得不在 **“Electron 占用大量内存与电量”** 和 **“原生工具包缺少现成组件、开发周期漫长”** 之间二选一。Velox 让你开箱即得现代审美与第一梯队原生性能：

- **⚡ 33k+ 元素平坦 O(1) 扩展与百万行满帧列表** — 离屏定高行延迟子树布局（`NODE_FLAG_DEFERRED_SUBTREE`）、精准 `HitRegion` 悬停保活 `SubViewPass4Cache`、O(log N) 二分列表裁剪、4096 槽位文本度量缓存、GPU 局部 Scissor 重绘，每行内存增量仅 **~2.4 KB**，静止时自动进入 **0.01% CPU（`0.11 ms/s`）** 零轮询休眠。
- **🎨 75+ 现代主题组件开箱即用** — 统一清爽的 Shadcn 风格设计，内置深/浅色主题平滑切换与零重启多语言支持。从按钮、表单、弹窗、侧边抽屉，到数据表、交互图表、语法高亮代码编辑器和 AI 对话流一应俱全。
- **🪟 完整原生桌面交互体验** — 支持运行期随时开关与管理多个原生系统窗口并自动同步状态；支持无边框一体化自定义顶栏（带拖拽、双击最大化、边缘缩放及 Windows 右键系统菜单）；内置原生系统托盘（自定义图标、右键菜单、托盘显隐切换与任务栏重启自动恢复）；支持直接从资源管理器/访达拖放单个或多个文件。
- **✨ 自然流畅的动效与现代视觉特效** — 少量代码即可获得弹性过渡、列表平滑重排、主题色渐变、实时背景毛玻璃、多色标 OKLab 渐变与 27 种 W3C / Porter-Duff 混合模式。
- **🗺️ 内置交互式 2D 画布** — 轻松承载数千旋转图形的平滑缩放与框选、AI 节点编排图、100 万行电子表格与 10 万点实时曲线图，并自带全景鹰眼缩略图。
- **🌍 全平台覆盖且商业友好** — 支持 **Windows、macOS、Linux、Android、iOS、HarmonyOS 与 Web**，支持平滑嵌入现有 Qt / WPF / WinUI 3 / GTK4 应用，采用免版税的 **`MPL-2.0`** 协议。

---

## 性能基准与跨框架对比

基于开源 [`gui-bench`](https://github.com/Zortax/gui-bench) 标准仪表盘压测场景（**1280×800 @ 144Hz**，300 / 1,000 / 3,000 条真实非虚拟化订单行 = **3.5k / 11k / 33.2k 元素**）与 **100 万行**虚拟列表实测。

### 主流 GUI 框架横向实测对比（`gui-bench` @ 144Hz）

| 框架 | Hover @ 3.5k（300 行） | Hover @ 33k（3k 行） | 扩展斜率 / 1k 元素 | 144Hz 平滑滑屏漏帧率（300 / 1k / 3k 行） |
| :--- | :---: | :---: | :---: | :---: |
| **Velox v0.5.5（原生 Win DX12 GPU）¹** | **`0.51 ms`** *（提交 0.35 ms）* | **`0.53 ms`** *（提交 0.34 ms）* | **`~0.00 ms`** | **`0.0%` / `0.0%` / `0.0%`** |
| **Velox v0.5.5（原生 Win 软件 CPU）¹** | **`0.24 ms`** | **`0.19 ms`** | **`~0.00 ms`** | **`0.6%` / `0.0%` / `0.0%`** |
| **Velox v0.5.5（WSL2 Wayland CPU）²** | **`2.54 ms`** *（`nav` 1.07 ms）* | **`2.44 ms`** *（`nav` 0.87 ms）* | **`~0.00 ms`** | `4.2%` / `3.5%` / `10.6%` |
| **Velox v0.5.5（WSL2 Wayland GPU）²** | `6.91 ms` *（DZN 底噪）* | `8.13 ms` *（DZN 底噪）* | **`0.04 ms`** | **`0.0%` / `1.4%` / `0.7%`** |
| **zgui**³ | 0.8 ms | 1.7 ms | 0.03 ms | 0% / 0% / 0% |
| **Iced**³ | 1.4 ms | 3.2 ms | 0.06 ms | 0% / 0% / 0% |
| **Freya**³ | 1.9 ms | 5.1 ms | 0.11 ms | 0% / 0% / — |
| **Tauri + Solid**³ | 3.1 ms | 4.3 ms | 0.03 ms | 25% / 28% / 26% |
| **Floem**³ | 2.7 ms | 7.6 ms | 0.16 ms | 0% / 44% / 80% |
| **Dioxus Native**³ | 3.6 ms | 10.8 ms | 0.24 ms | 0% / 0% / 31% |
| **egui**³ | 4.0 ms | 25.4 ms | 0.72 ms | 0% / 50% / 75% |
| **GPUI（`gpui-fast`）**³ | 6.4 ms | 55.5 ms | 1.64 ms | 15% / 67% / 89% |
| **GPUI**³ | 11.7 ms | 118.9 ms | 3.57 ms | 50% / 83% / 94% |
| **Vizia**³ | 17.4 ms | 182.0 ms | 5.50 ms | 93% / — / — |

> **测试环境与口径说明**
> 1. **原生 Windows（Intel i7-12700H + NVIDIA RTX 3060 Laptop GPU，DX12 `Bgra8UnormSrgb` 与软件 CPU）**：直接运行 `gui-bench` 同款 `Dashboard` / `OrderList`（持久纹理局部重绘 + 全屏拷贝，未叠加 DWM VSync 等待）。上表 DX12 悬停数据已包含强制同步 `device.poll(Wait)` 等待显卡硬件完全光栅结束（33k 下 `0.53 ms`，提交端仅 `0.34 ms`）；实窗运行时再叠加约 0.3–1.0 ms DXGI `Present` 开销。
> 2. **WSL2 Wayland（未修改版 `gui-bench` + `fakeland` 合成器，同机实测）**：包含完整 Wayland IPC 与合成器提交（`input_to_commit_p50`）。WSL2 GPU 经由 Mesa Dozen（`/dev/dxg` Vulkan-over-D3D12 + SHM 读回）引入了约 4–5 ms 的固定桥接底噪（30 行亦然），引擎自身扩展斜率仅 **`0.04 ms / 1k 元素`**。
> 3. **其余框架数据**：引自开源 [`gui-bench`](https://github.com/Zortax/gui-bench) 官方 Linux 基准测试公开报告。

### Velox v0.5.5 全场景详细实测（33,228 元素仪表盘与百万行列表）

| 测试项 | 原生 Win DX12 GPU（`提交` / `GPU完成`） | 原生 Win CPU（软件） | WSL2 `gui-bench` CPU | WSL2 `gui-bench` GPU（DZN） |
| :--- | :---: | :---: | :---: | :---: |
| **导航悬停（`hover-nav`）** | **`0.38 ms`** / **`0.51 ms`** | **`0.17 ms`** | **`0.87 ms`** | `4.19 ms` |
| **行悬停（`hover-row` @ 33k）** | **`0.34 ms`** / **`0.53 ms`** | **`0.19 ms`** | **`2.44 ms`** | `8.13 ms` |
| **键盘输入（`key-type`）** | **`0.22 ms`** / **`0.36 ms`** | **`0.03 ms`** | **`0.80 ms`** | `7.11 ms` |
| **弹出菜单（`click-menu`）** | **`0.36 ms`** / **`0.51 ms`** | **`1.89 ms`** | **`2.70 ms`** | `7.94 ms` |
| **3,000 行排序（`click-sort`）** | **`7.44 ms`** / **`7.79 ms`** | **`6.64 ms`** | **`7.72 ms`** | `19.58 ms` |
| **状态筛选（`click-filter`）** | **`5.03 ms`** / **`5.35 ms`** | **`4.78 ms`** | **`9.36 ms`** | `15.48 ms` |
| **实时搜索（`key-search`）** | **`5.37 ms`** / **`5.66 ms`** | **`5.09 ms`** | **`9.31 ms`** | `13.89 ms` |
| **页面切换（`messages` / `overview`）** | **`2.79 ms`** / **`1.40 ms`** | `11.89 ms` / `6.51 ms` | `13.07 ms` / `12.37 ms` | `9.81 ms` / `8.22 ms` |
| **144Hz 实时动画（`live`）** | **`0.32 ms`** / **`0.48 ms`**（**0% 漏帧**） | **`0.16 ms`**（**0% 漏帧**） | **`144.0 FPS`**（`0.44 ms/f`，**0% 漏帧**） | `123.8 FPS`（`2.87 ms/f`） |
| **144Hz 平滑滚动（`scroll` @ 3k）** | **`0.67 ms`** / **`1.45 ms`**（**0% 漏帧**） | **`3.37 ms`**（**0% 漏帧**） | `128.8 FPS` | **`143.0 FPS`**（**0.7% 漏帧**） |
| **窗口拖拽缩放（`resize` @ 3k）** | **`5.67 ms`**（**~176.4 FPS**） | **`7.56 ms`**（**~132.2 FPS**） | `40.5 FPS` | `27.9 FPS` *（WSL2 换链）* |
| **100 万行虚拟列表（`list/1M`）** | **`0.42 ms`** 悬停 · **`1.06 ms`** 滑屏（**0% 漏帧**） | **`0.21 ms`** 悬停 · **`0.63 ms`** 滑屏（**0% 漏帧**） | **`1.66 ms`** 悬停 · **`144.0 FPS`** · **`23.7 MiB`** | `3.63 ms` 悬停 · **`142.0 FPS`** |
| **内存增量（30 → 3,000 行）** | — | — | **`2.41 KB / 行`**（`20.5 → 27.5 MiB`） | `122.1 → 133.6 MiB` |
| **待机空闲 CPU（`app/3000`）** | — | — | **`0.11 ms/s`**（约 0.01% CPU） | *（WSL2 驱动线程）* |

**大节点树保持 O(1) 延迟的核心架构机制**：
- **离屏定高行延迟子树布局（`NODE_FLAG_DEFERRED_SUBTREE`）**：纵向滚动容器中的定高子行在离屏时跳过 Pass 1–3，仅在 Pass 4 首次进入视口时就地物化；且滚动上下文通过 `PodSlot` 零增量位标志穿透至 L2 `SubView` 就地重排，使 3,000 行排序延迟直接提速 **2.3 倍**。
- **精准 `HitRegion` 视觉态保活 `SubViewPass4Cache`**：未脏子视图以 O(1) 直接复制缓存的 `DrawOp` 与 `HitRegion` 切片；即使指针在子视图内部移动，只要没有任何带悬停/按下样式的区域发生状态翻转，依然保持缓存命中。
- **4096 槽位字体代号文本度量缓存**：线程局部 4096 槽位测宽/折行缓存，配合首尾 8 字节防撞指纹与自定义字体注册原子代号失效机制。
- **单调 `FlexCol` 二分视口裁剪**：单调纵向列表通过 `partition_point` 以 O(log N + 可见行数) 直达可见子项，告别线性遍历。
- **GPU 持久目标局部 Scissor 重绘与极简直出快径**：单遍 64×64 空间分桶遮挡剔除 + 脏区局部提交，极简场景（`<= 48` 轻量图元）直绘 Swapchain 跳过多余 Blit，并保障 `LayerTargetPool` 帧内安全回收。

---

## 快速开始

在 `Cargo.toml` 中添加 `velox-kit`：

```toml
[dependencies]
velox-kit = "0.5.5"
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
cargo run -p desktop_app -- --story canvas                 # 交互式 2D 画布、AI 节点图与百万表格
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
| 流畅平移缩放数千图形元素，配套鹰眼缩略图、AI 节点编排、百万行表格与十万点曲线图。 | 自然物理弹簧、容器自动重排、顺滑进出场过渡与边缘回弹手感。 |

### 视觉特效与导航控件

| 实时毛玻璃、渐变与混合模式 | 页签、折叠面板、步骤条与分页 |
| :---: | :---: |
| ![Effects & Shaders](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-effects.png) | ![Tabs & Navigation](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-navigation.png) |
| 实时背景毛玻璃模糊、线性/径向/锥形 OKLab 渐变以及 27 种图层混合模式。 | 分段、弹簧下划线与胶囊三种页签，搭配手风琴折叠、步骤条与分页器。 |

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

## 特性对比

| 对比项 | **Velox** | **GPUI** | **Slint** | **Iced** | **egui** | **Tauri / Electron** |
| --- | :---: | :---: | :---: | :---: | :---: | :---: |
| **开发方式** | 纯 Rust（Tailwind 风格） | 纯 Rust | 专有 `.slint` 语法 | 纯 Rust（Elm） | 纯 Rust（即时模式） | HTML / CSS / JS |
| **33k 元素悬停斜率** | **`~0.00–0.04 ms / 1k`** | 1.64–3.57 ms / 1k | — | 0.06 ms / 1k | 0.72 ms / 1k | 0.03 ms / 1k |
| **现成主题组件** | **内置 75+ 现代组件** | 原语为主 + 三方生态 | 标准桌面控件 | 基础控件为主 | 偏工具/调试风 | 依赖前端生态 |
| **原生桌面体验** | **多窗口、自定义标题栏、系统托盘、文件拖放** | 多窗口与拖放 | 多窗口 | 多窗口与拖放 | 多视口与拖放 | 完整桌面 + Web |
| **动效与视觉特效** | **内置弹簧、自动重排、毛玻璃** | 偏手动驱动 | 内置属性过渡 | 轻量动效 | 手动插值 | CSS / JS |
| **2D 画布与数据** | **内置画布、鹰眼、节点图、百万表格** | 需自研 | 需自研 | 基础画布 | 基础图表 | Canvas2D / WebGL |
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
velox-kit = "0.5.5"

# 按需开启高级排版/可变字体、Tokio 异步运行时、自定义着色器与帧性能指标导出
# velox-kit = { version = "0.5.5", features = ["swash", "tokio", "custom-shader", "frame-metrics"] }

# 轻量纯软件渲染模式（无需 GPU）
# velox-kit = { version = "0.5.5", default-features = false, features = ["winit", "component"] }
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
