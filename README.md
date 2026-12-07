<div align="center">

# Velox

**Build ultra-fast, modern, native apps in pure Rust — O(1) scaling to 33k+ elements, 75+ themed widgets, zero WebView bloat.**

Write clean declarative Rust once and ship smooth 60–144fps native experiences across **Desktop, Mobile, and Web** — complete with **Dark/Light themes**, **live multi-language switching**, **borderless custom titlebars**, **system tray integration**, **native multi-window & file drag-and-drop**, **fluid spring animations**, and **0.01% CPU idle sleep**.

<p>
  <strong>English</strong> &nbsp;|&nbsp; <a href="README.zh-CN.md">简体中文</a>
</p>

<p>
  <a href="https://crates.io/crates/velox-kit"><img src="https://img.shields.io/crates/v/velox-kit.svg?style=flat-square&color=3B82F6" alt="crates.io" /></a>
  <a href="https://docs.rs/velox-kit"><img src="https://img.shields.io/docsrs/velox-kit?style=flat-square" alt="docs.rs" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MPL--2.0-22C55E?style=flat-square" alt="License MPL-2.0" /></a>
  <img src="https://img.shields.io/badge/platforms-Win%20%7C%20macOS%20%7C%20Linux%20%7C%20Android%20%7C%20iOS%20%7C%20HarmonyOS%20%7C%20Web-18181B?style=flat-square" alt="Platforms" />
  <a href="https://github.com/cnwzhu/velox/stargazers"><img src="https://img.shields.io/github/stars/cnwzhu/velox?style=flat-square&color=F59E0B" alt="GitHub Stars" /></a>
</p>

<p>
  <a href="#why-velox">Why Velox</a> &nbsp;·&nbsp;
  <a href="#benchmarks">Benchmarks</a> &nbsp;·&nbsp;
  <a href="#quick-start">Quick Start</a> &nbsp;·&nbsp;
  <a href="#gallery-showcase">Showcase</a> &nbsp;·&nbsp;
  <a href="#feature-comparison">Comparison</a> &nbsp;·&nbsp;
  <a href="#whats-included">Components</a> &nbsp;·&nbsp;
  <a href="#license">License</a>
</p>

<img src="https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-overview-dark.png" alt="Velox Component Gallery" width="920" />

</div>

---

## Why Velox?

Building a polished cross-platform desktop app usually means choosing between **heavy Electron/WebView memory usage** or **spending months styling basic native widgets from scratch**. Velox gives you modern design and top-tier native performance out of the box:

- **⚡ Flat O(1) Scaling to 33k+ Elements & 1M-Row Lists** — Deferred off-screen row layout (`NODE_FLAG_DEFERRED_SUBTREE`), exact `HitRegion`-preserving `SubViewPass4Cache`, O(log N) binary-search list culling, 4096-slot text metric cache, GPU partial-scissor repaints, **~2.4 KB/row** memory growth, and **0.01% CPU (`0.11 ms/s`)** when idle.
- **🎨 75+ Modern Components Ready on Day One** — Clean Shadcn-inspired styling, smooth Dark/Light themes, and instant multi-language switching. Includes buttons, forms, dialogs, drawers, tables, interactive charts, a syntax-highlighted code editor, and AI chat streams.
- **🪟 Complete Native Desktop Experience** — Dynamically spawn and manage multiple OS windows with shared live state, build borderless custom titlebars (with native drag, snap, resize, and Windows right-click system menus), integrate a native system tray (custom icon, right-click menu, hide-to-tray, Explorer-restart recovery), and handle multi-file drag-and-drop from Explorer or Finder.
- **✨ Smooth, Natural Animations & Material Effects** — Built-in spring physics, automatic list reflow, theme color interpolation, real-time frosted-glass backdrop blur, multi-stop OKLab gradients, and 27 W3C/Porter-Duff blend modes.
- **🗺️ Built-In Interactive 2D Canvas** — Pan, zoom, and pick across thousands of rotated shapes, AI node graphs, 1M-row spreadsheets, and 100k-point charts with a built-in minimap.
- **🌍 Runs Everywhere & Free for Commercial Use** — Supports **Windows, macOS, Linux, Android, iOS, HarmonyOS, and Web**, embeds cleanly into existing desktop apps (Qt, WPF, WinUI 3, GTK4), and uses the royalty-free **`MPL-2.0`** license.

---

## Benchmarks

Evaluated using the open-source [`gui-bench`](https://github.com/Zortax/gui-bench) dashboard workload (**1280×800 @ 144Hz**, 300 / 1,000 / 3,000 real non-virtualized rows = **3.5k / 11k / 33.2k elements**) and **1,000,000-row** virtualized list.

### Cross-Framework Comparison (`gui-bench` @ 144Hz)

| Framework | Hover @ 3.5k (300 rows) | Hover @ 33k (3k rows) | Slope / 1k elems | Missed refreshes (144Hz glide: 300 / 1k / 3k rows) |
| :--- | :---: | :---: | :---: | :---: |
| **Velox v0.5.5 (Native Win DX12 GPU)¹** | **`0.51 ms`** *(`sub` 0.35 ms)* | **`0.53 ms`** *(`sub` 0.34 ms)* | **`~0.00 ms`** | **`0.0%` / `0.0%` / `0.0%`** |
| **Velox v0.5.5 (Native Win CPU SW)¹** | **`0.24 ms`** | **`0.19 ms`** | **`~0.00 ms`** | **`0.6%` / `0.0%` / `0.0%`** |
| **Velox v0.5.5 (WSL2 Wayland CPU)²** | **`2.54 ms`** *(`nav` 1.07 ms)* | **`2.44 ms`** *(`nav` 0.87 ms)* | **`~0.00 ms`** | `4.2%` / `3.5%` / `10.6%` |
| **Velox v0.5.5 (WSL2 Wayland GPU)²** | `6.91 ms` *(DZN floor)* | `8.13 ms` *(DZN floor)* | **`0.04 ms`** | **`0.0%` / `1.4%` / `0.7%`** |
| **zgui**³ | 0.8 ms | 1.7 ms | 0.03 ms | 0% / 0% / 0% |
| **Iced**³ | 1.4 ms | 3.2 ms | 0.06 ms | 0% / 0% / 0% |
| **Freya**³ | 1.9 ms | 5.1 ms | 0.11 ms | 0% / 0% / — |
| **Tauri + Solid**³ | 3.1 ms | 4.3 ms | 0.03 ms | 25% / 28% / 26% |
| **Floem**³ | 2.7 ms | 7.6 ms | 0.16 ms | 0% / 44% / 80% |
| **Dioxus Native**³ | 3.6 ms | 10.8 ms | 0.24 ms | 0% / 0% / 31% |
| **egui**³ | 4.0 ms | 25.4 ms | 0.72 ms | 0% / 50% / 75% |
| **GPUI (`gpui-fast`)**³ | 6.4 ms | 55.5 ms | 1.64 ms | 15% / 67% / 89% |
| **GPUI**³ | 11.7 ms | 118.9 ms | 3.57 ms | 50% / 83% / 94% |
| **Vizia**³ | 17.4 ms | 182.0 ms | 5.50 ms | 93% / — / — |

> **Methodology & Transparency Notes**
> 1. **Native Windows (`win-bench`, Intel i7-12700H + NVIDIA RTX 3060 Laptop GPU, DX12 `Bgra8UnormSrgb` & Software CPU)**: Runs the exact `gui-bench` `Dashboard` & `OrderList` inside `VeloxEngine` + native `WgpuRenderer` (persistent partial-dirty + texture copy) / `SoftwareRenderer` without DWM VSync wait. The DX12 hover numbers above already include synchronous `device.poll(Wait)` GPU completion (`0.53 ms` @ 33k, `0.34 ms` submit); real windowed presentation adds ~0.3–1.0 ms DXGI Swapchain `Present` overhead.
> 2. **WSL2 Wayland (`gui-bench` `fakeland` compositor, same host)**: Runs the unmodified `gui-bench` runner end-to-end (`input_to_commit_p50`, including Wayland IPC). WSL2 GPU runs via Mesa Dozen (`/dev/dxg`, Vulkan-over-D3D12 + shm readback), which adds a ~4–5 ms fixed presentation floor even on 30 rows (`hover-row` scaling slope stays **`0.04 ms / 1k elems`**).
> 3. **Other Frameworks**: Reference numbers from the published [`gui-bench`](https://github.com/Zortax/gui-bench) Linux benchmark suite.

### Velox v0.5.5 Full Workload Breakdown (`app/3000` = 33,228 Elements & `list/1M`)

| Workload | Native Win DX12 GPU (`sub` / `gpu-done`) | Native Win CPU (SW) | WSL2 `gui-bench` CPU | WSL2 `gui-bench` GPU (DZN) |
| :--- | :---: | :---: | :---: | :---: |
| **Hover Nav (`hover-nav`)** | **`0.38 ms`** / **`0.51 ms`** | **`0.17 ms`** | **`0.87 ms`** | `4.19 ms` |
| **Hover Row (`hover-row` @ 33k)** | **`0.34 ms`** / **`0.53 ms`** | **`0.19 ms`** | **`2.44 ms`** | `8.13 ms` |
| **Text Input (`key-type`)** | **`0.22 ms`** / **`0.36 ms`** | **`0.03 ms`** | **`0.80 ms`** | `7.11 ms` |
| **Popup Menu (`click-menu`)** | **`0.36 ms`** / **`0.51 ms`** | **`1.89 ms`** | **`2.70 ms`** | `7.94 ms` |
| **Sort 3,000 Rows (`click-sort`)** | **`7.44 ms`** / **`7.79 ms`** | **`6.64 ms`** | **`7.72 ms`** | `19.58 ms` |
| **Status Filter (`click-filter`)** | **`5.03 ms`** / **`5.35 ms`** | **`4.78 ms`** | **`9.36 ms`** | `15.48 ms` |
| **Live Search (`key-search`)** | **`5.37 ms`** / **`5.66 ms`** | **`5.09 ms`** | **`9.31 ms`** | `13.89 ms` |
| **Page Switch (`messages` / `overview`)** | **`2.79 ms`** / **`1.40 ms`** | `11.89 ms` / `6.51 ms` | `13.07 ms` / `12.37 ms` | `9.81 ms` / `8.22 ms` |
| **144Hz Live Animation (`live`)** | **`0.32 ms`** / **`0.48 ms`** (**0% miss**) | **`0.16 ms`** (**0% miss**) | **`144.0 FPS`** (`0.44 ms/f`, **0% miss**) | `123.8 FPS` (`2.87 ms/f`) |
| **144Hz Smooth Scroll (`scroll` @ 3k)** | **`0.67 ms`** / **`1.45 ms`** (**0% miss**) | **`3.37 ms`** (**0% miss**) | `128.8 FPS` | **`143.0 FPS`** (**0.7% miss**) |
| **Window Resize (`resize` @ 3k)** | **`5.67 ms`** (**~176.4 FPS**) | **`7.56 ms`** (**~132.2 FPS**) | `40.5 FPS` | `27.9 FPS` *(WSL2 swapchain)* |
| **1M-Row Virtual List (`list/1M`)** | **`0.42 ms`** hover · **`1.06 ms`** scroll (**0% miss**) | **`0.21 ms`** hover · **`0.63 ms`** scroll (**0% miss**) | **`1.66 ms`** hover · **`144.0 FPS`** · **`23.7 MiB`** | `3.63 ms` hover · **`142.0 FPS`** |
| **Memory Growth (`30 → 3,000` rows)** | — | — | **`2.41 KB / row`** (`20.5 → 27.5 MiB`) | `122.1 → 133.6 MiB` |
| **Idle CPU (`app/3000`)** | — | — | **`0.11 ms/s`** (~0.01% CPU) | *(WSL2 driver thread)* |

**Why Velox scales flatly on huge UI trees**:
- **Deferred Off-Screen Row Layout (`NODE_FLAG_DEFERRED_SUBTREE`)**: Fixed-height rows inside vertical scroll containers skip Pass 1–3 when off-screen and materialize lazily in Pass 4 on first entry (including L2 in-place `SubView` relayouts like `click-sort`, cutting 3k-row sort latency by **2.3×**).
- **Exact `HitRegion`-Preserving `SubViewPass4Cache`**: Clean `SubView` subtrees copy cached `DrawOp`/`HitRegion` slices in O(1), staying hot even while the pointer moves inside them as long as no hover/active visual state flips.
- **4096-Slot Font-Generation Text Metric Cache**: Thread-local 4096-slot measurement & wrap cache with 8-byte head/tail collision guard and atomic custom-font generation invalidation.
- **Monotonic `FlexCol` Binary-Search Culling**: Monotonic vertical lists skip linear scans and jump straight to visible rows in O(log N + visible) via `partition_point`.
- **Persistent-Target GPU Partial Repaint & Direct Fast Path**: Single-pass 64×64 spatial occlusion culling + dirty-rect scissor blits on steady scenes, automatic direct-Swapchain submission for tiny scenes (`<= 48` trivial ops), and frame-safe `LayerTargetPool` backdrop eviction.

---

## Quick Start

Add `velox-kit` to your `Cargo.toml`:

```toml
[dependencies]
velox-kit = "0.5.5"
```

Create your first native Rust app in ~35 lines:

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

### Try the 17-Page Interactive Gallery

```bash
git clone https://github.com/cnwzhu/velox.git && cd velox
cargo run -p desktop_app

# Or jump directly to a specific demo page
cargo run -p desktop_app -- --story window                 # Multi-window & file drag-and-drop
cargo run -p desktop_app -- --story canvas                 # Interactive 2D canvas, AI node graph & 1M sheet
cargo run -p desktop_app -- --story effects                # Frosted glass, gradients & blend modes
cargo run -p desktop_app -- --story chat                   # AI streaming chat UI
cargo run -p desktop_app -- --story overview --light --lang zh
```

---

## Gallery Showcase

Every screenshot below is rendered natively by Velox at **1280×820 (2× HiDPI)** — **100% pure Rust, zero WebView**:

### Themes, Custom Titlebar & Live Localization

| Dark Theme (English) | Light Theme (Live Chinese Switch) |
| :---: | :---: |
| ![Overview Dark](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-overview-dark.png) | ![Overview Light ZH](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-overview-light-zh.png) |
| Borderless custom titlebar, organized 5-category sidebar, live gauges, async tasks, and semantic color palette. | Instant switching between Dark/Light themes and English, Chinese, and Japanese without restarting. |

### Native Multi-Window, File Drop & Overlays

| Multi-Window & OS File Drag-and-Drop | Dialogs, Modals, Sheets & Notifications |
| :---: | :---: |
| ![Window & Drop](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-window-drop.png) | ![Overlays](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-overlays.png) |
| Spawn and manage child windows with live shared state, plus drop zones for single or multiple files. | Animated dialogs, destructive alerts, centered modals, side drawers, and floating notifications. |

### Interactive 2D Canvas & Physics Animations

| 2D Interactive Canvas, Minimap & Node Graph | Spring Animations & Fluid Layout Transitions |
| :---: | :---: |
| ![Interactive Canvas](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-canvas.png) | ![Motion & Physics](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-motion.png) |
| Smooth pan/zoom over thousands of rotated shapes, minimap overview, AI node graphs, 1M-row spreadsheets, and 100k charts. | Natural spring motion, automatic list reflow, smooth enter/exit transitions, and overscroll bounce. |

### Visual Effects & Navigation Controls

| Frosted Glass, Gradients & Blend Modes | Tabs, Accordions, Steppers & Pagination |
| :---: | :---: |
| ![Effects & Shaders](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-effects.png) | ![Tabs & Navigation](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-navigation.png) |
| Real-time frosted glass blur, vivid linear/radial/conic OKLab gradients, and 27 compositing blend modes. | Segmented, spring-underlined, and pill tabs paired with collapsible accordions and step indicators. |

### AI Chat & Rich Media

| AI Streaming Chat Interface | Rich Text, Images & Vector Graphics |
| :---: | :---: |
| ![AI Chat](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-chat.png) | ![Engine Lab](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-engine.png) |
| Animated message bubbles, typing indicators, live token streaming, reactions, and quick prompt chips. | Multi-style rich text, emoji, built-in image rendering, nine-slice scaling, and vector drawing. |

### Forms, Feedback & Settings

| Inputs, OTP, Color Picker & Calendar | Alerts, Badges, Ratings & Bubbles |
| :---: | :---: |
| ![Inputs & Select](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-inputs.png) | ![Alerts & Badges](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-feedback.png) |
| Text/password fields, grouped OTP boxes, selects, color picker, and interactive calendar views. | Semantic alerts, closable tags, keyboard shortcuts, status avatars, star ratings, tooltips, and popovers. |

| Code Editor (Syntax Highlighting & IME) | Settings Panel & 21 Built-In Vector Icons |
| :---: | :---: |
| ![Code Editor](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-editor.png) | ![Settings & Icons](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-icons.png) |
| Multi-line Rust editor with soft wrap, drag selection, clipboard shortcuts, undo/redo, and IME support. | Grouped preference cards and 21 crisp built-in vector icons that stay sharp at any display scale. |

| Semantic Buttons & Toggle Groups | Sortable Tables, Trees & Animated Charts |
| :---: | :---: |
| ![Buttons & Toggle](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-buttons.png) | ![Data & Charts](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-data.png) |
| 8 semantic button styles, sizes, loading states, pills, and multi-select toggle groups. | Sortable data tables, metrics lists, expandable trees, diff views, and interactive charts. |

---

## Feature Comparison

| | **Velox** | **GPUI** | **Slint** | **Iced** | **egui** | **Tauri / Electron** |
| --- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Syntax** | Pure Rust (Tailwind-style) | Pure Rust | Custom `.slint` DSL | Pure Rust (Elm) | Pure Rust (Immediate) | HTML / CSS / JS |
| **33k-Elem Hover Scaling** | **`~0.00–0.04 ms / 1k`** | 1.64–3.57 ms / 1k | — | 0.06 ms / 1k | 0.72 ms / 1k | 0.03 ms / 1k |
| **Ready-Made Styled UI** | **75+ themed widgets** | Primitives + 3rd-party | Standard controls | Basic widgets | Tool / debug style | JS ecosystem |
| **Desktop Features** | **Multi-window, CSD titlebar, system tray, file drop** | Multi-window & drop | Multi-window | Multi-window & drop | Multi-viewport & drop | Full OS + Web |
| **Animations & Effects** | **Built-in springs, auto-animate, glass** | Manual state | Built-in transitions | Lightweight | Manual | CSS / JS |
| **2D Canvas & Data** | **Built-in canvas, minimap, node graph, 1M sheet** | Custom | Custom | Basic canvas | Basic plots | Canvas2D / WebGL |
| **Memory & Idle CPU** | **~2.4 KB/row · 0.01% idle CPU** | Lightweight | Lightweight | ~22 KB/row | Lightweight | Higher WebView RAM |
| **Platforms** | **Desktop, Mobile, HarmonyOS, Web** | Desktop | Desktop, Mobile, Web | Desktop, Web | Desktop, Web, Mobile | Desktop, Mobile |
| **Commercial License** | **`MPL-2.0` (Free)** | Apache-2.0 | GPLv3 / Paid | MIT | MIT / Apache-2.0 | MIT / Apache-2.0 |

---

## Great Fit For

- **AI Desktop Apps & Agent Workspaces** — Streaming chat, code blocks, multi-window tools, file attachments, and node graphs without Chromium's memory footprint.
- **Data, Finance & Developer Tools** — Fast tables, real-time charts, multi-monitor windows, code editors, and smooth dark/light themes.
- **2D Editors, Maps & Dashboards** — Smooth pan/zoom canvases with minimaps, custom shapes, and high-density interactive scenes.
- **Upgrading Existing Desktop Apps** — Embed Velox views smoothly inside existing Qt, WPF, WinUI 3, or GTK4 applications step by step.

---

## What's Included

### 75+ Built-In Components
- **Form Controls**: `Button`, `Toggle`, `ToggleGroup`, `Checkbox`, `RadioGroup`, `Switch`, `Slider`, `TextInput`, `NumberInput`, `OtpInput`, `Textarea`, `Select`, `Dropdown`, `ColorPicker`, `Calendar`
- **Navigation & Overlays**: `Sidebar`, `Tabs`, `Accordion`, `Breadcrumb`, `Stepper`, `Pagination`, `StatusBar`, `ResizableSplit`, `Dialog`, `AlertDialog`, `Modal`, `Sheet`, `Notification`, `Alert`, `Badge`, `Tag`, `Tooltip`, `Popover`, `ContextMenu`
- **Data & Workspaces**: `DataTable`, `List`, `Tree`, `Chart`, `Diff`, `DescriptionList`, `CodeEditor`, `SyntaxEditor`, `Message` / `Bubble` (AI Chat), `Settings`, `InteractiveCanvas`, `Minimap`
- **Visuals & Feedback**: `ProgressBar`, `ArcGauge`, `Spinner`, `Skeleton`, `Rating`, `Avatar`, `Kbd`, `RichText`, `Image`, `Svg`, `Icon` (21 built-in icons)

### Modular Crates & Optional Features

```toml
[dependencies]
# Recommended all-in-one crate (GPU accelerated + 75+ widgets + multi-window + 2D canvas)
velox-kit = "0.5.5"

# Optional extras: advanced OpenType shaping / variable fonts, Tokio async runtime, custom shaders, frame perf metrics
# velox-kit = { version = "0.5.5", features = ["swash", "tokio", "custom-shader", "frame-metrics"] }

# Lightweight pure-software mode (no GPU required)
# velox-kit = { version = "0.5.5", default-features = false, features = ["winit", "component"] }
```

| Crate | Role |
| --- | --- |
| **`velox-kit`** | All-in-one entry point for building apps |
| **`velox-component`** | 75+ themed widgets and animation helpers |
| **`velox-canvas`** | Interactive 2D canvas and minimap |
| **`velox-base`** | Unstyled UI primitives and code editor |
| **`velox-engine`** | Core layout, windowing, rendering, and text engine |
| **`velox-async`** | Optional `tokio` / `smol` integration |

> **AI-Friendly**: Clean fluent Rust API with zero macro DSLs, plus built-in agent guides ([skills/velox-kit](skills/velox-kit/SKILL.md) and [skills/velox-design-guides](skills/velox-design-guides/SKILL.md)).


---

## License

Licensed under the **Mozilla Public License 2.0 (`MPL-2.0`)** — see [LICENSE](LICENSE).

- **Free for commercial & closed-source apps** with zero per-seat royalties.
- Only changes made to Velox's own framework files need to remain under `MPL-2.0`.

<div align="center">

**If Velox helps you ship better Rust apps faster, please ⭐ Star the repo!**

</div>
