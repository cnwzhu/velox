# 动效 2.0、物理弹簧与过程化 SDF 绘制（Motion 2.0 / Spring / Presence / img_shader）

**Contents:** [声明式动效 2.0（Q4 弹簧 / AutoAnimate / 幽灵退场 / FLIP）](#声明式动效-20q4-弹簧--autoanimate--幽灵退场--flip) · [命令式补间器 Tween、SpringAnimator 与 Presence](#命令式补间器-tween-springanimator-与-presence) · [缓动曲线、循环模式与无障碍减弱动效](#缓动曲线循环模式与无障碍减弱动效) · [零堆位图贴图与过程化 SurfacePainter](#零堆位图贴图与过程化-surfacepainter)

---

## 声明式动效 2.0（Q4 弹簧 / AutoAnimate / 幽灵退场 / FLIP）

当元素拥有稳定 `u32` ID（`.id(u32)` 或 `.key(...)`）时，`VeloxEngine` 会在 `MotionCache` 中跟踪上一帧状态并自动插值。v0.5.0 全面升级为 **Q4（1/16 px）亚像素二阶物理弹簧**（零结构体膨胀，中途打断自动继承瞬时速度，完成后严格收敛至 `0% CPU Wait`）：

```rust
// 1. 容器级零配置列表增删重排 + 交错延迟 + 幽灵快照退场
div()
    .id(500)
    .flex_col()
    .gap(8)
    .auto_animate()
    .stagger(Duration::from_millis(30))
    .children(cx, self.items.iter().map(|item| {
        div()
            .key(&item.id.to_le_bytes())
            .slide_in(0, 10, Duration::from_millis(200))
            .ease_spring()
            .slide_out(0, -10, Duration::from_millis(160))
            .child(cx, text(item.title))
    }))
```

| 方法 | 作用 |
| --- | --- |
| `.animate_color(dur)` / `.animate_bg(dur)` | 平滑插值背景色与边框色变更 |
| `.animate_bounds(dur)` / `.spring_bounds(dur)` | 几何坐标与尺寸过渡；`.spring_bounds(dur)` 启用 Q4 亚像素二阶速度继承物理弹簧 |
| `.animate_opacity(dur)` / `.animate_all(dur)` | 不透明度 `.opacity(0..=255)` 或全属性联动过渡 |
| `.enter_from(opacity, dx, dy, dur)` / `.fade_in(dur)` / `.slide_in(dx, dy, dur)` | 首次挂载入场动画（**注意**：首帧 `t=0` 时 `opacity = 0`，单测中如需立刻读取终态布局/命中框，需先调用 `engine.finish_animations()` + `engine.step_frame_dt(0)`） |
| `.fade_out(dur)` / `.slide_out(dx, dy, dur)` | **零配置幽灵快照退场**：节点从视图树卸载时由 `MotionCache` 自动接管快照播完退场动画，无需手写 `Presence` 状态机 |
| `.auto_animate()` / `.auto_animate_with(dur)` / `.stagger(step)` | 容器级自动布局重排（子节点增删/排序自动平滑滑移）与级联交错入场延迟 |
| `.flip_layout(dur)` | 合成层 FLIP 变换（含圆角逆缩放，避免大卡片缩放时圆角变形） |
| `.ease(Easing)` / `.ease_spring()` / `.duration(dur)` / `.delay(dur)` | 缓动曲线（`Easing::Spring` + `LoopMode::Once` 自动激活二阶物理弹簧）、时长与延迟 |
| `.ping_pong_bg(from_bg, dur)` / `.repeat_infinite()` / `.repeat_ping_pong()` | 往复呼吸脉冲或循环模式 |

---

## 命令式补间器 Tween、SpringAnimator 与 Presence

当需要驱动非布局数值（仪表盘角度、波形偏移、多通道联动弹簧）或精细控制延迟卸载时，可使用：

- **组件层多通道弹簧**：`velox_kit::component::{SpringAnimator, MotionPreset, SpringCard, SpringProgress, SpringReveal}`（内置 `Snappy` / `Gentle` / `Bouncy` 等预设，`animate_to` / `impulse` / `jump_to` / `is_active()`），以及 `velox_engine::motion::rubberband(...)` 双曲橡皮筋阻尼映射；
- **零堆 `Copy` 状态机**：`Tween` 与 `Presence`（直接嵌入 `View` 字段）：

```rust
struct PopupView {
    popup: Presence,
}

// 1. 事件中用 acx.now_ms() 触发入场/退场：
let on_toggle = cx.action(|this, acx| {
    this.popup.toggle(acx.now_ms());
});

// 2. 渲染中用 cx.now_ms() 采样并按需请求下一帧：
let now = cx.now_ms();
if self.popup.is_mounted(now) {
    root = root.child(
        cx,
        div()
            .id(90)
            .opacity(self.popup.opacity(now))
            .mt(self.popup.offset(now, 16))
            .child(cx, text("Fading Card")),
    );
}
// 当动画自然结束时返回 false，自动停止请求帧并回归 Wait 空闲休眠
cx.keep_animating(self.popup.is_animating(now));
```

`Tween` 核心方法：`Tween::new(val)`、`.with_easing(Easing)`、`.with_duration(ms)`、`.with_delay(ms)`、`animate_to(now_ms, to)`（打断进行中动画时从当前采样值连续平滑衔接）、`start(now_ms, from, to)`、`jump_to(val)`、`value(now_ms)`、`progress_256(now_ms)`、`is_running(now_ms)`。

---

## 缓动曲线、循环模式与无障碍减弱动效

`Easing` 内置 8 种纯粹基于整数定点数求值的曲线（无硬件浮点依赖）：

- `Linear`、`EaseIn`、`EaseOut`（默认）、`EaseInOut`
- `Spring`（二阶欠阻尼速度继承物理弹簧，在 `LoopMode::Once` 下启用 Q4 亚像素积分；注意 `260ms` 弹簧收敛至 `0.25px` 静止阈值通常约需 `26–45` 帧 @ 16ms）
- `EaseOutBack`（过冲回落，适合卡片与弹出面板入场）
- `Bounce`（落地多次弹跳）、`Elastic`（指数衰减弹性振荡）

- **快进与无障碍**：调用 `engine.finish_animations()` 立即结束所有单次过渡并停留在目标状态；调用 `engine.set_reduced_motion(true)` 开启系统级“减弱动态效果”无障碍模式。

---

## 零堆位图贴图与过程化 SurfacePainter

除了内置 `div()` 与 `text()`，图标、贴图与矢量自定义画布编译为 `DrawPayload::Sprite`：

- **静态/压缩位图原语**：
  - `img(w, h, bytes, SpriteFormat)`
  - `svg(w, h, alpha_mask)`（A8 预烘焙单色图标，配合 `.tint(color)` 着色） / `svg_a4(w, h, a4_mask)`（体积减半）
  - `img_rle_a8` / `img_rle_rgb565`（零解压缓冲直出）
  - `img_rotated_rgb565(cx, w, h, sw, sh, bytes, angle_deg10, scale_q8)`（任意 0.1° 旋转 + 定点缩放）
- **过程化矢量画布 `img_shader`**：

```rust
img_shader(cx, 120, 120, hash_of_state, move |surface: &mut dyn SurfacePainter| {
    let b = surface.bounds();
    let clip = surface.clip(); // 仅绘制落在脏矩形与裁剪窗口内的像素！
    // 使用 velox_engine::sdf::{dist_to_segment, sin_cos_deg10, isqrt_i32} + surface.blend_pixel(...)
    // 或 surface.draw_text(b, "42%", theme.foreground, 14)
})
```

`state_hash: u32` 必须反映所有影响画面输出的输入参数；`DamageTracker` 用 `state_hash` 判定该帧精灵内容是否真正变化。
