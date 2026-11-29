<div align="center">

# Velox

**Ship Native, Gorgeous, Ultra-Fast Rust Apps — Without WebView Bloat or Months of Rebuilding Widgets.**

Write clean, declarative Rust once to deliver 60–120fps native experiences across **Desktop, Mobile & Web** — featuring **75+ modern themed widgets**, **native OS multi-window & file drag-and-drop**, **Slug 2.0 GPU vector typography**, **window-level GPU partial repaint (-41% to -77% frame time)**, **physics Motion 2.0**, and **0% CPU idle sleep**.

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
  <a href="#why-teams-choose-velox">Why Velox</a> &nbsp;·&nbsp;
  <a href="#velox-vs-leading-gui-frameworks">Comparison</a> &nbsp;·&nbsp;
  <a href="#whats-new-in-v05">v0.5 Highlights</a> &nbsp;·&nbsp;
  <a href="#30-second-quick-start">Quick Start</a> &nbsp;·&nbsp;
  <a href="#live-gallery-showcase">Live Showcase</a> &nbsp;·&nbsp;
  <a href="#built-for-high-impact-apps">Use Cases</a> &nbsp;·&nbsp;
  <a href="#license--commercial-use">Commercial License</a>
</p>

<img src="https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-overview-dark.png" alt="Velox Component Gallery" width="920" />

</div>

---

## Why Teams Choose Velox

Building a polished cross-platform app usually forces a painful trade-off between **heavy Electron/WebView memory & battery drain** and **bare-bones native toolkits that take months to style or charge steep commercial licensing fees**.

**Velox eliminates that trade-off:**

| Engineering & Product Impact | How Velox Delivers |
| --- | --- |
| **🚀 Faster Frames, Tiny VRAM, Zero Idle Drain** | **Window-level GPU partial repaint** cuts 1080p/4K local update frame time by **41%–77%**. Dual Kawase ping-pong pooling drops peak gallery offscreen VRAM from `30.19 MiB` to `4.19 MiB` (**-86% VRAM**). When animations settle, the event loop sleeps at **0% CPU**. |
| **🪟 Native Multi-Window & Declarative File Drop** | Launch multiple OS windows at startup or spawn/close/rename windows dynamically from any callback (`acx.open_window`, `acx.close_window_by_id`, `acx.set_window_title`) sharing a single `wgpu::Device` with automatic cross-window `Signal<T>` wakeups. Attach `div().on_file_hover(...)` & `div().on_file_drop(...)` for atomic multi-file OS drag-and-drop with modal occlusion and `stop_propagation()`. |
| **🎨 Ship SaaS-Grade Design on Day One** | **75+ Shadcn / Tailwind-inspired themed widgets** with smooth Dark/Light transitions and zero-restart i18n — password eye toggles, borderless grouped OTP cells, calendars, syntax code editor (with native IME caret tracking), animated charts, and AI chat streams out of the box. |
| **🔤 Print-Sharp, Resolution-Independent Text** | Hybrid **Slug 2.0 GPU curve rendering** (16B `f16` quadratic Beziers evaluated analytically on the GPU for `>= 28px` UI headings & canvas labels) plus optional **`swash`** OpenType GSUB/GPOS ligatures & variable fonts (`wght/wdth/slnt/opsz`). Multi-strip HiDPI software text precomputation also speeds up CPU fallback by **63%–65%**. |
| **✨ Fluid, Interruptible Physics Motion 2.0** | **1/16 px (Q4) subpixel second-order springs** inherit instantaneous velocity on mid-flight interruptions with zero stair-stepping; `.auto_animate()` + `.stagger()`, zero-config ghost exits, compositor `.flip_layout()` inverse corner radii, and hyperbolic rubberband overscroll come built in. |
| **🗺️ High-Density 2D Interactive Canvas** | `velox-canvas` separates 32B static geometry from 4B dynamic state for GPU-instanced SDF rendering — powering thousands of arbitrarily rotated OBBs, millisecond Hilbert R-Tree picking, semantic LOD, `Minimap`, 1M-row virtual `SheetGrid`, 100k-point LTTB plots, and custom WGSL shaders. |
| **🔌 One Codebase, 7 Platforms & Zero-Copy Host Interop** | Native support for **Windows, macOS, Linux (Wayland / X11), Android, iOS, HarmonyOS NEXT**, and **WebAssembly** — plus `gpu-interop` (DX12 / Vulkan DMA-BUF / Metal IOSurface) to embed Velox zero-copy inside existing **Qt6, WPF, WinUI 3, or GTK4** apps without a rewrite. |
| **🤖 Built for AI-Assisted Engineering** | Expressive Tailwind-style fluent Rust with **no macro DSLs and no external template toolchain**, paired with progressive-disclosure agent skills so AI coding assistants generate idiomatic, production-ready UIs immediately. |

---

## Velox vs. Leading GUI Frameworks

When choosing a Rust or cross-platform UI stack, teams typically compare **GPUI, Slint, Iced, egui, Tauri / Electron, Flutter, and Qt**. Here is how **Velox (`v0.5`)** stacks up across shipping velocity, runtime footprint, rendering pipeline, pro-app capabilities, and commercial licensing:

| Dimension | **Velox (`v0.5`)** | **GPUI** | **Slint** | **Iced** | **egui** | **Tauri / Electron** | **Flutter / Qt** |
| --- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **Language & Authoring** | **Pure Rust Tailwind-style API** (zero external DSL) | Pure Rust (Tailwind-style) | Custom `.slint` DSL + Rust/C++/JS | Pure Rust (Elm architecture) | Pure Rust (immediate mode) | HTML/CSS/JS + Rust/Node | Dart / C++ & QML |
| **Built-In Production Widgets** | **75+ Shadcn-style themed widgets** (CodeEditor, Charts, Calendar, OTP, AI Chat) | Core primitives (full suite via 3rd-party crates) | Standard desktop controls; SaaS styling takes work | Basic widgets; small styled suite | Tool/debug look; heavy styling effort | Large JS ecosystem to wire up | Rich suites, non-Rust stack |
| **Multi-Window & OS File Drop** | **Shared-GPU native multi-window + cross-window `Signal` + declarative `on_file_hover`/`on_file_drop`** | Native multi-window + file drop | Multi-window support | Multi-window daemon + file events | Multi-viewport + dropped files | OS multi-window + DOM drag/drop | Multi-window + OS drag/drop |
| **Renderer & Partial Repaint** | **wgpu persistent partial repaint (-41%–77%) + auto CPU fallback** | Custom GPU shaders (no built-in CPU fallback) | Skia / FemtoVG / software (buffer-reuse repaint) | wgpu / tiny-skia | Triangle mesh + atlas (typically full redraw) | OS WebView / Chromium compositor | Impeller / Skia / Qt Quick |
| **Vector Curve Text & Shaping** | **Hybrid Slug 2.0 GPU curves + `swash` OpenType/var-fonts + native IME** | OS native text rasterization | Via Skia / platform text | cosmic-text bitmap atlas | Basic bitmap glyph atlas | Browser text stack | Skia / HarfBuzz |
| **Footprint & Idle Power** | **Native binary · 4.19 MiB offscreen pool · 0% CPU idle** | Low memory, event-driven idle | Lightweight, event-driven | Lightweight, event-driven | Lightweight; needs explicit repaint gating | Higher WebView / Chromium RAM | Larger runtime (Dart VM / Qt libs) |
| **Declarative Physics Motion** | **Built-in Motion 2.0** (Q4 subpixel springs, `.auto_animate()`, ghost exits, FLIP) | Mostly manual animation state | Declarative property animations | Lightweight animation primitives | Manual interpolation | CSS / JS animations | Mature animation framework |
| **High-Density 2D Canvas & Data** | **Built-in `velox-canvas`** (GPU-instanced rotated OBBs, Hilbert R-Tree, 1M grid, 100k plots, WGSL) | Custom canvas required | Custom canvas required | Basic canvas; manual spatial indexing | Basic plots; custom work at scale | Canvas2D / WebGL bridge overhead | CustomPainter / QGraphicsView |
| **Platform Coverage** | **Win / macOS / Linux (Pure Wayland) / Android / iOS / HarmonyOS / WASM** | Desktop-focused (macOS / Linux / Win) | Desktop / Mobile / Web | Desktop / Web | Desktop / Web / Mobile | Desktop / Mobile | Mobile / Desktop / Web |
| **Zero-Copy Host Embedding** | **Built-in `gpu-interop` C ABI (DX12 / DMA-BUF / IOSurface into Qt / WPF / WinUI 3 / GTK4)** | Standalone window focus | Standalone / integrated | Standalone window focus | Can hook into host render loops | Hard to embed as zero-copy HUD | Tight host framework coupling |
| **Commercial Closed-Source Use** | **`MPL-2.0` (free static linking, $0 royalties)** | Apache-2.0 (ecosystem apps often GPL) | GPLv3 / Attribution or Paid Commercial | MIT | MIT / Apache-2.0 | MIT / Apache-2.0 | BSD (Flutter) / Paid Commercial (Qt) |

> **The Bottom Line**: If you want **GPUI-caliber pure-Rust ergonomics and speed**, **Slint-grade partial-repaint efficiency**, **native multi-window + file drag-and-drop**, and **75+ Shadcn-ready commercial widgets out of the box** — backed by **Desktop/Mobile/Web reach, million-row canvas capabilities, zero-copy host interop, and royalty-free `MPL-2.0` licensing** — **Velox is built for you.**

---

## What's New in v0.5

> **`velox-kit = "0.5"` is live on crates.io!** This release targets real-world **frame latency, GPU memory efficiency, native desktop ergonomics, HiDPI clarity, and subpixel motion fidelity**:

- **🖥️ Native Multi-Window & Declarative File Drag-and-Drop**: Open multiple native OS windows at startup or dynamically via `acx.open_window(...)`, `acx.close_window()` / `acx.close_window_by_id(id)`, and `acx.set_window_title(...)` sharing one `wgpu::Device` with automatic cross-window `Signal<T>` wakeups and `application().build_headless_multi(...)` testing. Bind `div().on_file_hover(...)` & `div().on_file_drop(...)` + `cx.is_file_hovering()` for atomic multi-file drops with `.occlude_hit()` modal blocking and `acx.stop_propagation()`.
- **🪟 Window GPU Partial Repaint**: Persistent offscreen render target following strict `NewBuffer` / `ReusedBuffer` invalidation rules cuts 1080p & 4K local update frame times by **41%–77%**, hardened for HiDPI subpixel hairlines, rounded-parent-clipped text, and retryable swapchain backoff with pending damage accumulation.
- **🔤 Hybrid Global Slug 2.0 + `swash` Shaping**: Shared 16B `f16` Bezier curve cache across `>= 28px` UI headings and `velox-canvas` labels; optional `features = ["swash"]` enables OpenType GSUB/GPOS ligatures, variable font axes, and multi-script itemization (mixed Latin + CJK with zero missing glyphs).
- **🪶 -86% LayerPool VRAM**: Ping-pong Dual Kawase intermediate target recycling slashes gallery peak offscreen VRAM from **30.19 MiB down to 4.19 MiB**.
- **🌀 Q4 Subpixel Physics Springs (0B Struct Bloat)**: 1/16 px subpixel motion precision packed into existing alignment padding, with clamped linear glyph filtering during flight and crisp pixel snapping at rest.
- **⚡ HiDPI Multi-Strip Software Text Precomputation**: Eliminates redundant per-strip layout passes, cutting 1.5× / 2.0× software text cost by **63%–65%**.

---

## 30-Second Quick Start

Add `velox-kit` to your `Cargo.toml`:

```toml
[dependencies]
velox-kit = "0.5"
```

Launch your first GPU-accelerated native Rust app in under 40 lines:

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

### Run the 17-Story Interactive Gallery in One Command

```bash
# Clone and launch the native GPU-accelerated component gallery (1280×820)
git clone https://github.com/cnwzhu/velox.git && cd velox
cargo run -p desktop_app

# Jump straight to highlight demos (with optional Light mode & live i18n)
cargo run -p desktop_app -- --story window                 # Native multi-window & OS file drag-and-drop
cargo run -p desktop_app -- --story canvas                 # 2,300+ rotated OBB canvas & Minimap
cargo run -p desktop_app -- --story motion                 # Motion 2.0 (AutoAnimate / FLIP / Springs)
cargo run -p desktop_app -- --story effects                # Live frosted glass, OKLab & 27 blend modes
cargo run -p desktop_app -- --story chat                   # Animated AI chat & token streaming
cargo run -p desktop_app -- --story inputs --light --lang zh
```

---

## Live Gallery Showcase

Every screenshot below is rendered natively by Velox at **1280×820 (2× HiDPI)** — **zero WebView, zero HTML/CSS, 100% pure Rust**:

### Instant Dark / Light Themes & Live Localization

| Dark Theme (English) | Light Theme (Live Chinese Switch) |
| :---: | :---: |
| ![Overview Dark](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-overview-dark.png) | ![Overview Light ZH](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-overview-light-zh.png) |
| Full app shell, fine-grained reactive gauges, Tokio async workflow demo, and semantic tokens. | Zero-restart switching between Light/Dark themes and static localization catalogs. |

### Native OS Multi-Window, File Drag-and-Drop & Overlays

| Native Multi-Window (Shared GPU) & Declarative File Drop | Modals, Dialogs, Sheets & Occlusion Barriers |
| :---: | :---: |
| ![Window & Drop](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-window-drop.png) | ![Overlays](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-overlays.png) |
| Runtime `acx.open_window`, cross-window `Signal<T>` sync, dynamic window titles & nested `on_file_drop` zones. | Spring-animated `Dialog`, `AlertDialog`, `Modal`, 4-sided `Sheet`, and `.occlude_hit()` hit barriers. |

### High-Density 2D Interactive Canvas & Declarative Motion 2.0

| 2D Rotated OBB Canvas, Minimap & LiquidGlass | Motion 2.0 (AutoAnimate / FLIP / Rubberband / Springs) |
| :---: | :---: |
| ![Interactive Canvas](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-canvas.png) | ![Motion & Physics](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-motion.png) |
| Multi-slot GPU-instanced 2,300+ rotated OBB seats, Minimap, AI NodeGraph, 1M SheetGrid & 100k LTTB plots. | Zero-config list reflow & ghost exits, compositor FLIP inverse radii, rubberband damping & 0% CPU idle. |

### GPU Effects Lab & Navigation Tabs / Accordion

| Real-Time Frosted Glass, OKLab Gradients & 27 Blend Modes | Elevated Segmented, Shared-Element Spring Underline & Accordion |
| :---: | :---: |
| ![Effects & Shaders](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-effects.png) | ![Tabs & Navigation](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-navigation.png) |
| Perceptually uniform OKLab gradients, focal radial orb, live Acrylic backdrop blur, 27 blend modes & SVG clipping. | Crisp dark-mode `Segmented`, native single-line spring `Underline`, symmetric `Accordion` & `Pagination`. |

### AI Streaming Chat & RichText / Vector Canvas

| Animated AI Chat & Token Streaming | RichText BiDi / Emoji, Image Pipeline & VectorCanvas |
| :---: | :---: |
| ![AI Chat](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-chat.png) | ![Engine Lab](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-engine.png) |
| Spring message bubbles, 3-dot wave typing indicator, live token cursor, reactions & jump-to-latest pill. | Multi-family typography, ligatures, BiDi reordering, strict-budget PNG image cache, NineSlice & antialiased 2D radar. |

### Modern Forms & Native Code Editor

| Password Eye Toggle, Clean Grouped OTP & Slot Calendar | Multi-Line Rust Code Editor (Native IME Caret Tracking) |
| :---: | :---: |
| ![Inputs & Select](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-inputs.png) | ![Code Editor](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-editor.png) |
| Clearable inputs, password eye visibility toggle, crisp grouped OTP cells, color picker & symmetric animated popovers. | Incremental Rust highlighting, soft wrap, subpixel drag selection, OS clipboard & pixel-accurate IME candidate tracking. |

### Semantic Buttons & Interactive Data Views

| 8 Semantic Variants & Toggle Groups | Sortable Tables, Lists & Animated Interactive Charts |
| :---: | :---: |
| ![Buttons & Toggle](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-buttons.png) | ![Data & Charts](https://raw.githubusercontent.com/cnwzhu/velox/main/docs/screenshots/gallery-data.png) |
| 8 semantic styles, flicker-free hover transitions, loading spinners, pills & `ToggleGroup`. | Sortable `DataTable`, expandable `Tree`, `Diff` viewer, and animated `Chart` with hover tracking & slice explosion. |

---

## Built for High-Impact Apps

- **🤖 AI-Native Desktop Clients & Agent Workspaces**: Ship streaming token bubbles, thinking wave indicators, syntax-highlighted code blocks, multi-window inspectors, file drop attachments, and DAG node graphs with **0% CPU** background idle — no bloated Chromium process eating user RAM.
- **📊 Financial Terminals, Trading & Scientific Instruments**: Combine multi-monitor native windows sharing one GPU device, 1M-row virtual `SheetGrid`, 100k-point LTTB real-time plots, animated candlestick/area/pie charts, and L2 in-place partial relayout for rock-solid high-frequency feeds.
- **🗺️ Interactive 2D Editors, Seat Maps & Control Dashboards**: Leverage `velox-canvas` GPU-instanced SDFs, Hilbert R-Tree spatial indexing, semantic LOD, `Minimap`, and custom WGSL shaders for silky pan/zoom at scale.
- **🧩 Risk-Free Modernization for Qt / WPF / WinUI 3 / GTK4 Apps**: Enable `gpu-interop` to embed transparent, GPU-accelerated Velox surfaces directly inside legacy hosts with zero-copy texture sharing — modernize screen by screen without a rewrite.

---

## 75+ Built-In Components

| Category | Widgets Included |
| --- | --- |
| **Inputs & Forms** | `Button`, `Toggle`, `ToggleGroup`, `Checkbox` (tri-state), `RadioGroup`, `Switch`, `Slider`, `TextInput` (clearable / password eye toggle / drag select / OS clipboard), `NumberInput`, `OtpInput`, `Textarea`, `Select`, `Dropdown`, `ColorPicker`, `Calendar` |
| **Navigation & Layout** | `Sidebar`, `Tabs` (Segmented / Underline / Pill), `Accordion`, `Breadcrumb`, `Stepper`, `Pagination`, `StatusBar`, `ResizableSplit`, `VirtualList`, `Navigator` |
| **Overlays & Feedback** | `Dialog`, `AlertDialog`, `Modal`, `Sheet` (4-sided drawer), `Notification`, `Toast`, `Alert`, `Badge`, `Tag`, `Tooltip`, `Popover`, `ContextMenu`, `ProgressBar`, `ArcGauge`, `Spinner`, `Skeleton`, `Rating`, `Avatar`, `Kbd` |
| **Data & Pro Apps** | `DataTable`, `List`, `Tree`, `Chart` (Line / Area / Bar / Donut Pie / Candlestick with hover tracking & morphing), `Diff`, `DescriptionList`, `CodeEditor`, `SyntaxEditor`, `Message` / `Bubble` / `MessageScroller` (AI Chat), `Settings` |
| **Effects, Motion & Graphics** | `SpringAnimator`, `SpringProgress`, `SpringCard`, `SpringReveal`, `Carousel`, `Roller`, `VectorCanvas`, `RichText`, `Image` (built-in PNG/BMP & `NineSlice`), `Svg`, `Icon` (21 built-in Lucide vector icons), `SurfaceCanvas` (zero-copy external textures) |

---

## Platforms & Feature Flags

| Target | Support | Examples |
| --- | --- | --- |
| **Windows / macOS / Linux** | Native multi-window (`wgpu` shared GPU partial repaint / software fallback / Pure Wayland) + OS file drag-and-drop | `examples/desktop_app`, `examples/hello_world` |
| **Android / iOS / HarmonyOS** | Native Surface / Metal / XComponent host integration | `examples/android_app`, `examples/ios_app`, `examples/harmony_app` |
| **Web (WASM)** | WebAssembly Canvas / WebGPU runtime | `examples/web_app` |
| **Zero-Copy Host Interop** | Unified C ABI + DX12 / Vulkan DMA-BUF / Metal IOSurface (Qt6 / WPF / WinUI 3 / GTK4) | `features = ["gpu-interop"]` |

Pay only for what you use:

```toml
[dependencies]
# Batteries included: native multi-window + file drop + GPU partial repaint + Slug 2.0 + 75+ themed widgets + 2D canvas
velox-kit = "0.5"

# Add OpenType shaping / variable fonts, Tokio scheduler & custom WGSL shaders
# velox-kit = { version = "0.5", features = ["swash", "tokio", "custom-shader"] }

# Zero-copy cross-framework GPU interop (embed inside Qt, WPF, WinUI 3, GTK4, etc.)
# velox-kit = { version = "0.5", features = ["gpu-interop"] }

# Ultra-lightweight pure software renderer (headless / remote desktop / minimal footprint)
# velox-kit = { version = "0.5", default-features = false, features = ["winit", "component"] }
```

---

## Modular Workspace Architecture

| Crate | Purpose |
| --- | --- |
| **`velox-kit`** | Recommended all-in-one entry crate for building applications |
| **`velox-component`** | 75+ Shadcn-inspired themed widgets & `motion` spring animation suite |
| **`velox-canvas`** | High-density 2D interactive canvas (Hilbert R-Tree, semantic LOD, viewport & `Minimap`) |
| **`velox-base`** | Headless composable primitives, code editor, virtual lists & router |
| **`velox-engine`** | Core layout, multi-window & file drop runtime, GPU partial repaint, Slug 2.0 typography, Motion 2.0, effects, RichText & image pipeline |
| **`velox-async`** | Optional `tokio` / `smol` async scheduler adapters |

> **AI-Ready Out of the Box**: Ships with progressive-disclosure agent skills ([skills/velox-kit](skills/velox-kit/SKILL.md) and [skills/velox-design-guides](skills/velox-design-guides/SKILL.md)) so AI coding assistants write idiomatic, high-craft Velox interfaces immediately.

---

## Useful Commands

```bash
# Run the full workspace unit & gallery integration test suite
cargo test --workspace

# Export a crisp 2x HiDPI lossless PNG snapshot of any gallery story
cargo run -p desktop_app -- --story window --scale 2 --save-png preview.png

# Run with the built-in software renderer
cargo run -p desktop_app -- --software
```

Available `--story` pages: `overview` · `buttons` · `selection` · `sliders` · `inputs` · `navigation` · `editor` · `overlays` · `feedback` · `data` · `icons` · `effects` · `motion` · `engine` · `chat` · `canvas` · `window`


---

## License & Commercial Use

Licensed under the **Mozilla Public License 2.0 (`MPL-2.0`)**. See [LICENSE](LICENSE) for full terms.

- ✅ **Commercial-Friendly & Free**: Statically link unmodified Velox crates into open-source or closed-source proprietary commercial software with **zero per-seat royalties**;
- ✅ **Fair File-Level Copyleft**: Only modifications to Velox framework source files themselves need to be shared under `MPL-2.0`.

<div align="center">

**If Velox saves you weeks of UI engineering or upgrades your Rust app's polish — please ⭐ Star the repo to support ongoing development!**

</div>
