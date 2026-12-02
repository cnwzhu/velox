//! 全局主题配色令牌 `Theme` / `CoreTheme`（现代 Shadcn Zinc 中性暗/亮色板）。

use crate::style::Color;

/// 核心主题配色令牌（供 `cx.theme()` 直接访问，包含亮色/暗色双模式）。
///
/// 色板采用现代 Shadcn / Zinc 中性桌面风格，提供完整的表面层级、交互状态、
/// 语义警示（`danger` / `success` / `warning` / `info`）、输入框边框（`input`）、
/// 键盘焦点环（`ring`）与侧边栏/列表高亮令牌。
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct CoreTheme {
    pub background: Color,
    pub foreground: Color,
    pub card: Color,
    pub card_foreground: Color,
    pub popover: Color,
    pub popover_foreground: Color,
    pub primary: Color,
    pub primary_foreground: Color,
    pub secondary: Color,
    pub secondary_foreground: Color,
    pub muted: Color,
    pub muted_foreground: Color,
    pub accent: Color,
    pub accent_foreground: Color,
    pub danger: Color,
    pub danger_foreground: Color,
    pub success: Color,
    pub success_foreground: Color,
    pub warning: Color,
    pub warning_foreground: Color,
    pub info: Color,
    pub info_foreground: Color,
    pub border: Color,
    pub input: Color,
    pub ring: Color,
    pub sidebar: Color,
    pub sidebar_foreground: Color,
    pub list_hover: Color,
    pub list_active: Color,
}

/// `CoreTheme` 的标准别名。
pub type Theme = CoreTheme;

impl CoreTheme {
    /// 默认暗色主题（低眩光高级炭灰暗色色板，告别纯黑高反差眩光，久看通透舒适）。
    pub const fn dark() -> Self {
        Self {
            background: Color::rgb(17, 18, 21),              // Deep Charcoal (#111215)
            foreground: Color::rgb(232, 234, 239),           // Soft Off-White (#E8EAEF)
            card: Color::rgb(27, 28, 33),                    // Elevated Slate (#1B1C21)
            card_foreground: Color::rgb(232, 234, 239),      // #E8EAEF
            popover: Color::rgb(31, 33, 39),                 // Popover Surface (#1F2127)
            popover_foreground: Color::rgb(232, 234, 239),
            primary: Color::rgb(59, 130, 246),               // Blue 500 (#3B82F6)
            primary_foreground: Color::rgb(255, 255, 255),
            secondary: Color::rgb(42, 44, 52),               // #2A2C34
            secondary_foreground: Color::rgb(226, 228, 233), // #E2E4E9
            muted: Color::rgb(35, 37, 44),                   // #23252C
            muted_foreground: Color::rgb(154, 159, 170),     // #9A9FAA
            accent: Color::rgb(42, 44, 52),                  // #2A2C34
            accent_foreground: Color::rgb(232, 234, 239),
            danger: Color::rgb(239, 68, 68),                 // Red 500  (#EF4444)
            danger_foreground: Color::rgb(255, 255, 255),
            success: Color::rgb(34, 197, 94),                // Green 500 (#22C55E)
            success_foreground: Color::rgb(255, 255, 255),
            warning: Color::rgb(245, 158, 11),               // Amber 500 (#F59E0B)
            warning_foreground: Color::rgb(24, 24, 27),
            info: Color::rgb(59, 130, 246),                  // Blue 500 (#3B82F6)
            info_foreground: Color::rgb(255, 255, 255),
            border: Color::rgb(49, 51, 60),                  // #31333C
            input: Color::rgb(68, 71, 82),                   // #444752
            ring: Color::rgb(91, 139, 217),                  // 柔和低饱和钢蓝焦环
            sidebar: Color::rgb(22, 23, 27),                 // Sidebar Charcoal (#16171B)
            sidebar_foreground: Color::rgb(212, 215, 222),   // #D4D7DE
            list_hover: Color::rgb(36, 38, 45),              // #24262D
            list_active: Color::rgb(47, 50, 60),             // #2F323C
        }
    }

    /// 明亮日间主题（Shadcn Zinc Light 清爽日间色板）。
    pub const fn light() -> Self {
        Self {
            background: Color::rgb(255, 255, 255),      // Pure White (#FFFFFF)
            foreground: Color::rgb(9, 9, 11),           // Zinc 950 (#09090B)
            card: Color::rgb(255, 255, 255),            // Pure White
            card_foreground: Color::rgb(9, 9, 11),      // Zinc 950
            popover: Color::rgb(255, 255, 255),         // Pure White
            popover_foreground: Color::rgb(9, 9, 11),
            primary: Color::rgb(37, 99, 235),           // Blue 600 (#2563EB)
            primary_foreground: Color::rgb(255, 255, 255),
            secondary: Color::rgb(244, 244, 245),       // Zinc 100 (#F4F4F5)
            secondary_foreground: Color::rgb(24, 24, 27), // Zinc 900
            muted: Color::rgb(244, 244, 245),           // Zinc 100 (#F4F4F5)
            muted_foreground: Color::rgb(113, 113, 122), // Zinc 500 (#71717A)
            accent: Color::rgb(244, 244, 245),          // Zinc 100
            accent_foreground: Color::rgb(24, 24, 27),
            danger: Color::rgb(220, 38, 38),            // Red 600  (#DC2626)
            danger_foreground: Color::rgb(255, 255, 255),
            success: Color::rgb(22, 163, 74),           // Green 600 (#16A34A)
            success_foreground: Color::rgb(255, 255, 255),
            warning: Color::rgb(217, 119, 6),           // Amber 600 (#D97706)
            warning_foreground: Color::rgb(255, 255, 255),
            info: Color::rgb(37, 99, 235),              // Blue 600 (#2563EB)
            info_foreground: Color::rgb(255, 255, 255),
            border: Color::rgb(228, 228, 231),          // Zinc 200 (#E4E4E7)
            input: Color::rgb(212, 212, 216),           // Zinc 300 (#D4D4D8)
            ring: Color::rgb(96, 145, 232),             // 柔和清爽天蓝焦环（与亮色 Zinc 表面自然融合）
            sidebar: Color::rgb(250, 250, 250),         // Zinc 50  (#FAFAFA)
            sidebar_foreground: Color::rgb(39, 39, 42), // Zinc 800
            list_hover: Color::rgb(244, 244, 245),      // Zinc 100
            list_active: Color::rgb(228, 228, 231),     // Zinc 200
        }
    }
}

impl Default for CoreTheme {
    fn default() -> Self {
        Self::dark()
    }
}
