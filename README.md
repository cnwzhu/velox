<div align="center">

# Velox

**Build fast, modern, native apps in pure Rust — with 75+ ready-to-use components and zero WebView bloat.**

Write clean declarative Rust once and ship smooth 60–144fps native experiences across **Desktop, Mobile, and Web** — complete with **Dark/Light themes**, **live multi-language switching**, **borderless custom titlebars**, **system tray integration**, **native multi-window & file drag-and-drop**, **fluid animations**, and **0% CPU idle sleep**.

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
  <a href="#how-velox-compares">Comparison</a> &nbsp;·&nbsp;
  <a href="#whats-included">Components</a> &nbsp;·&nbsp;
  <a href="#license">License</a>
</p>

<img src="https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-overview-dark.png" alt="Velox Component Gallery" width="920" />

</div>

---

## Why Velox?

Building a polished cross-platform desktop app usually means choosing between **heavy Electron/WebView memory usage** or **spending months styling basic native widgets from scratch**. Velox gives you modern design and native performance out of the box:

- **🎨 75+ Modern Components Ready on Day One** — Clean Shadcn-inspired styling, smooth Dark/Light themes, and instant multi-language switching. Includes buttons, forms, dialogs, drawers, tables, interactive charts, a syntax-highlighted code editor, and AI chat streams.
- **🪟 Complete Native Desktop Experience** — Open and manage multiple OS windows dynamically with shared live state, build borderless custom titlebars (with native window drag, snap, resize, and Windows right-click system menus), integrate a native system tray (with custom icon, right-click menu, hide-to-tray, and Explorer-restart recovery), and handle multi-file drag-and-drop directly from Explorer or Finder.
- **⚡ Fast, Lightweight & Battery-Friendly** — GPU-accelerated rendering with persistent-target partial scissor repaints and automatic software fallback, O(1) retained SubView caching, O(log N) binary-search list culling, crisp text at any HiDPI scale, **~2.4 KB/row** memory growth, and **0.01% CPU (`0.11 ms/s`)** when idle.
- **✨ Smooth, Natural Animations** — Built-in spring physics, list reflow animations, smooth theme color transitions, and frosted-glass visual effects with minimal code.
- **🗺️ Built-In Interactive 2D Canvas** — Pan, zoom, and pick across thousands of interactive shapes, node graphs, large spreadsheets, and real-time charts with a built-in minimap.
- **🌍 Runs Everywhere & Free for Commercial Use** — Supports **Windows, macOS, Linux, Android, iOS, HarmonyOS, and Web**, embeds cleanly into existing desktop apps (Qt, WPF, WinUI 3, GTK4), and uses the royalty-free **`MPL-2.0`** license.

---

## Benchmarks

Evaluated on the open-source [`gui-bench`](https://github.com/Zortax/gui-bench) (`fakeland` Wayland compositor, **1280×800 @ 144Hz**) stress suite across a full dashboard app (**3,000 real non-virtualized rows / 33,228 elements**) and a **1,000,000-row** virtualized list:

> **Test Environment**: WSL2 Debian on Intel i7-12700H (pure CPU software renderer) & NVIDIA RTX 3060 Laptop GPU via Mesa Dozen (`/dev/dxg`, Vulkan-over-D3D12). Native Linux/Windows GPU drivers eliminate WSL2 translation overhead (~2.5–3 ms/frame floor) for even lower GPU latency.

### 33,228-Element Dashboard (`app/144hz/3000`) & 1M-Row List (`list/1M`)

| Workload | Velox CPU (Software) | Velox GPU (WSL2 RTX 3060) | Notes |
| :--- | :---: | :---: | :--- |
| **144Hz Live Animation (`live`)** | **`144.0 FPS`** (`0.69 ms/f`, **0% miss**) | **`131.0 FPS`** (`3.20 ms/f`) | Flat O(1) from 30 → 3,000 rows |
| **Hover Nav / Row (`hover-nav` / `hover-row`)** | **`0.87 ms`** / **`3.12 ms`** | `3.06 ms` / `6.58 ms` | Scaling slope **`-0.023 ms / 1k`** elements (O(1)) |
| **Text Input (`key-type`)** | **`1.43 ms`** (`1.60 ms/f`) | `8.61 ms` (`5.66 ms/f`) | Retained SubView skips 3k-row rebuild |
| **Popup Menu (`click-menu`)** | **`3.94 ms`** (`4.86 ms/f`) | **`7.29 ms`** (`3.98 ms/f`) | Overlay isolated from main table |
| **Page Switch (`messages` / `overview`)** | `19.21 ms` / `20.91 ms` | **`10.69 ms`** / **`8.90 ms`** | Flat O(1) across 30 → 3,000 rows on GPU |
| **Search Filter (`hide` / `restore`)** | **`3.24 ms`** / `23.98 ms` | `8.54 ms` / `29.60 ms` | Instant hide; full 3k-row restore |
| **Sort 3,000 Rows (`click-sort`)** | **`17.74 ms`** | `20.66 ms` | Full 3k-row reorder + layout solve |
| **Window Resize (`resize`)** | **`14.30 ms`** | `55.57 ms` *(WSL2 swapchain)* | Responsive full-tree relayout |
| **144Hz Smooth Scroll (`300` / `1k` / `3k` miss)** | `4.2%` / `3.5%` / `2.8%` | **`0.0%` / `0.0%` / `0.7%`** | Fling @ 3k rows: **`144.0 FPS` (0% miss)** |
| **1M-Row Virtual List (`list/1M`)** | **`142–144 FPS`** (`4.81 ms/f`, `23.8 MiB`) | **`144.0 FPS`** (`2.80 ms/f`, **0% miss**) | Glide & fling both lock 144Hz |
| **Memory Growth (`30 → 3,000` rows)** | **`2.45 KB / row`** (`20.4 → 27.5 MiB`) | **`2.40 KB / row`** (`128.2 → 135.1 MiB`) | Arena-backed compact layout tree |
| **Idle CPU (`app/3000`)** | **`0.11 ms/s`** (~0.01% CPU) | *(WSL2 driver thread)* | Event-driven zero-polling sleep |

**How Velox stays O(1) on large trees**:
- **Clean SubView Pass-4 Caching (`SubViewPass4Cache`)**: Unchanged `SubView` subtrees copy their cached raw `DrawOp` and `HitRegion` slices directly without re-traversing descendants.
- **Monotonic `FlexCol` Binary-Search Culling**: Monotonic vertical containers cache child layout and locate visible items in O(log N + visible) via `partition_point` — even when keyboard focus is active.
- **Persistent-Target GPU Partial Repaint**: Single-pass 64×64 spatial occlusion culling + dirty-rect scissor blits skip redrawing clean regions and eliminate duplicate GPU occlusion passes.
- **Zero-Allocation Frame Arena**: Bump-allocated layout trees with accurate live-byte watermarks recycle across tens of thousands of frames without heap churn.

---

## Quick Start

Add `velox-kit` to your `Cargo.toml`:

```toml
[dependencies]
velox-kit = "0.5.4"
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
cargo run -p desktop_app -- --story canvas                 # Interactive 2D canvas & minimap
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
| Smooth pan/zoom over thousands of rotated shapes, minimap overview, node graphs, spreadsheets, and charts. | Natural spring motion, automatic list reflow, smooth enter/exit transitions, and overscroll bounce. |

### Visual Effects & Navigation Controls

| Frosted Glass, Gradients & Blend Modes | Tabs, Accordions, Steppers & Pagination |
| :---: | :---: |
| ![Effects & Shaders](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-effects.png) | ![Tabs & Navigation](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-navigation.png) |
| Real-time frosted glass blur, vivid linear/radial/conic gradients, and rich compositing blend modes. | Segmented, spring-underlined, and pill tabs paired with collapsible accordions and step indicators. |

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

## How Velox Compares

| | **Velox** | **GPUI** | **Slint** | **Iced** | **egui** | **Tauri / Electron** |
| --- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Syntax** | Pure Rust (Tailwind-style) | Pure Rust | Custom `.slint` DSL | Pure Rust (Elm) | Pure Rust (Immediate) | HTML / CSS / JS |
| **Ready-Made Styled UI** | **75+ themed widgets** | Primitives + 3rd-party | Standard controls | Basic widgets | Tool / debug style | JS ecosystem |
| **Desktop Features** | **Multi-window, CSD titlebar, system tray, file drop** | Multi-window & drop | Multi-window | Multi-window & drop | Multi-viewport & drop | Full OS + Web |
| **Animations & Effects** | **Built-in springs, auto-animate, glass** | Manual state | Built-in transitions | Lightweight | Manual | CSS / JS |
| **2D Canvas & Data** | **Built-in canvas, minimap, charts** | Custom | Custom | Basic canvas | Basic plots | Canvas2D / WebGL |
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
velox-kit = "0.5.4"

# Optional extras: advanced OpenType shaping / variable fonts, Tokio async runtime, custom shaders, frame perf metrics
# velox-kit = { version = "0.5.4", features = ["swash", "tokio", "custom-shader", "frame-metrics"] }

# Lightweight pure-software mode (no GPU required)
# velox-kit = { version = "0.5.4", default-features = false, features = ["winit", "component"] }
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
