//! 双层响应式主题系统：
//! 1. 全局 `gpui_kit::component::Theme` 严格锁定「纯墨灰阶 × 朱砂红」明暗双模（驱动设置窗与共享组件）。
//! 2. 搜索窗专属 `SearchPalette` 独立消费 `appearance-config` 的 14 项自定义浅/深配色。

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{px, rgb, App, Hsla, Rgba};
use serde_json::Value;
use zerolaunch_platform_windows::WindowsThemeProvider;
use zerolaunch_plugin_api::services::theme::{Theme as SystemTheme, ThemeProvider as _};
use zerolaunch_rs_lib::core::config::ConfigManager;
use zerolaunch_rs_lib::state::app_state::AppState;

use crate::host::GpuiHost;

/// 唤醒搜索窗的独立色板。
#[derive(Debug, Clone, Copy)]
pub struct SearchPalette {
    pub bg_primary: Hsla,
    pub bg_secondary: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub border: Hsla,
    pub accent: Hsla,
    pub hover_bg: Hsla,
    pub row_hover: Hsla,
    pub danger: Hsla,
}

impl SearchPalette {
    /// 纯墨灰阶 × 朱砂红的搜索窗默认色板。
    pub fn defaults(is_dark: bool) -> Self {
        if is_dark {
            Self {
                bg_primary: rgb(0x181818).into(),
                bg_secondary: rgb(0x121212).into(),
                text_primary: rgb(0xececec).into(),
                text_secondary: rgb(0x8a8a8e).into(),
                border: rgb(0x2b2b2b).into(),
                accent: rgb(0xe55934).into(),
                hover_bg: rgb(0x282828).into(),
                row_hover: rgb(0x222222).into(),
                danger: rgb(0xe5484d).into(),
            }
        } else {
            Self {
                bg_primary: rgb(0xffffff).into(),
                bg_secondary: rgb(0xf4f4f4).into(),
                text_primary: rgb(0x141414).into(),
                text_secondary: rgb(0x6e6e73).into(),
                border: rgb(0xdfdfdf).into(),
                accent: rgb(0xd94826).into(),
                hover_bg: rgb(0xebebed).into(),
                row_hover: rgb(0xf0f0f2).into(),
                danger: rgb(0xc62828).into(),
            }
        }
    }

    /// 从配置管理器读取 `appearance-config` 构造当前深浅模式的搜索窗色板。
    pub fn from_config(config: &ConfigManager, is_dark: bool) -> Self {
        let settings = config.get_settings("appearance-config");
        Self::from_json(settings.as_ref(), is_dark)
    }

    /// 从 `appearance-config` JSON 解析搜索窗色板，缺失或非法色值自动回落至纯墨朱砂红默认色。
    pub fn from_json(settings: Option<&Value>, is_dark: bool) -> Self {
        let defaults = Self::defaults(is_dark);
        let Some(obj) = settings.and_then(Value::as_object) else {
            return defaults;
        };
        let pick = |key: &str, fallback: Hsla| -> Hsla {
            obj.get(key)
                .and_then(Value::as_str)
                .and_then(parse_css_color)
                .unwrap_or(fallback)
        };
        let (k_bg, k_sub, k_fg, k_muted, k_border, k_accent, k_hover) = if is_dark {
            (
                "dark_bg_primary",
                "dark_bg_secondary",
                "dark_text_primary",
                "dark_text_secondary",
                "dark_border_color",
                "dark_accent_color",
                "dark_hover_color",
            )
        } else {
            (
                "bg_primary",
                "bg_secondary",
                "text_primary",
                "text_secondary",
                "border_color",
                "accent_color",
                "hover_color",
            )
        };

        let bg_primary = pick(k_bg, defaults.bg_primary);
        let bg_secondary = pick(k_sub, defaults.bg_secondary);
        let text_primary = pick(k_fg, defaults.text_primary);
        let text_secondary = pick(k_muted, defaults.text_secondary);
        let border = pick(k_border, defaults.border);
        let accent = pick(k_accent, defaults.accent);
        let hover_bg = pick(k_hover, defaults.hover_bg);
        let row_hover = derive_subtle_hover(bg_primary, hover_bg, defaults.row_hover);

        Self {
            bg_primary,
            bg_secondary,
            text_primary,
            text_secondary,
            border,
            accent,
            hover_bg,
            row_hover,
            danger: defaults.danger,
        }
    }
}

/// 在背景色与选中色之间派生轻柔悬停态（避免半透明自定义 hover 色被过度稀释）。
fn derive_subtle_hover(bg: Hsla, selected: Hsla, fallback: Hsla) -> Hsla {
    let bg_rgba: Rgba = bg.into();
    let sel_rgba: Rgba = selected.into();
    if sel_rgba.a < 0.99 {
        return Rgba {
            r: sel_rgba.r,
            g: sel_rgba.g,
            b: sel_rgba.b,
            a: (sel_rgba.a * 0.7).clamp(0.02, 1.0),
        }
        .into();
    }
    let mixed = Rgba {
        r: bg_rgba.r * 0.45 + sel_rgba.r * 0.55,
        g: bg_rgba.g * 0.45 + sel_rgba.g * 0.55,
        b: bg_rgba.b * 0.45 + sel_rgba.b * 0.55,
        a: 1.0,
    };
    if mixed.r.is_finite() && mixed.g.is_finite() && mixed.b.is_finite() {
        mixed.into()
    } else {
        fallback
    }
}

/// 解析常见 CSS 颜色字符串：`#RGB`、`#RRGGBB`、`#RRGGBBAA`、`rgb(r, g, b)`、`rgba(r, g, b, a)`。
pub fn parse_css_color(text: &str) -> Option<Hsla> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(hex) = trimmed.strip_prefix('#') {
        return parse_hex(hex);
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(inner) = lower
        .strip_prefix("rgba(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        if parts.len() != 4 {
            return None;
        }
        let r = parse_u8_channel(parts[0])?;
        let g = parse_u8_channel(parts[1])?;
        let b = parse_u8_channel(parts[2])?;
        let a = parts[3].parse::<f32>().ok()?;
        if !a.is_finite() {
            return None;
        }
        return Some(
            Rgba {
                r,
                g,
                b,
                a: a.clamp(0.0, 1.0),
            }
            .into(),
        );
    }
    if let Some(inner) = lower.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        if parts.len() != 3 {
            return None;
        }
        let r = parse_u8_channel(parts[0])?;
        let g = parse_u8_channel(parts[1])?;
        let b = parse_u8_channel(parts[2])?;
        return Some(Rgba { r, g, b, a: 1.0 }.into());
    }
    None
}

fn parse_u8_channel(part: &str) -> Option<f32> {
    let value = part.parse::<f32>().ok()?;
    if !value.is_finite() {
        return None;
    }
    Some((value.clamp(0.0, 255.0)) / 255.0)
}

fn parse_hex(hex: &str) -> Option<Hsla> {
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            Some(
                Rgba {
                    r: r as f32 / 255.0,
                    g: g as f32 / 255.0,
                    b: b as f32 / 255.0,
                    a: 1.0,
                }
                .into(),
            )
        }
        6 => {
            let raw = u32::from_str_radix(hex, 16).ok()?;
            Some(rgb(raw).into())
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
            Some(
                Rgba {
                    r: r as f32 / 255.0,
                    g: g as f32 / 255.0,
                    b: b as f32 / 255.0,
                    a: a as f32 / 255.0,
                }
                .into(),
            )
        }
        _ => None,
    }
}

/// 根据背景相对亮度选择可读前景色（白字 `#FFFFFF` 或墨黑 `#141414`）。
pub fn contrast_foreground(bg: Hsla) -> Hsla {
    let rgba: Rgba = bg.into();
    let luminance = 0.2126 * rgba.r + 0.7152 * rgba.g + 0.0722 * rgba.b;
    if luminance > 0.58 {
        rgb(0x141414).into()
    } else {
        rgb(0xffffff).into()
    }
}

/// 解析主题模式配置字符串与系统深浅状态。
pub fn resolve_is_dark(mode: &str, system_is_dark: impl FnOnce() -> bool) -> bool {
    match mode {
        "dark" => true,
        "light" => false,
        _ => system_is_dark(),
    }
}

/// 从 `AppState` 读取当前应生效的深浅模式（`system` 时实时查询 Windows 注册表）。
pub fn resolve_current_is_dark(state: &AppState) -> bool {
    let mode = state
        .get_config_manager()
        .get_component_setting("appearance-config", "theme")
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "system".to_string());
    resolve_is_dark(&mode, || {
        matches!(
            WindowsThemeProvider.current_system_theme(),
            Ok(SystemTheme::Dark)
        )
    })
}

/// 应用全局「纯墨灰阶 × 朱砂红」主题到 GPUI 并同步双窗 Win32 DWM 深色模式。
/// 参数：state - 内核状态；host - GPUI 宿主；cx - GPUI 应用上下文。
/// 返回：当前是否处于深色模式。
pub fn apply_global_theme(state: &AppState, host: &GpuiHost, cx: &mut App) -> bool {
    let is_dark = resolve_current_is_dark(state);
    let mode = if is_dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };

    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| {
        theme.font_size = px(16.);
        theme.mono_font_size = px(13.);
        theme.radius = px(6.);
        theme.radius_lg = px(8.);
        theme.window_radius = px(0.);
        theme.shadow = false;

        if is_dark {
            theme.colors.background = rgb(0x181818).into();
            theme.colors.foreground = rgb(0xececec).into();
            theme.colors.border = rgb(0x2b2b2b).into();
            theme.colors.input = rgb(0x3d3d3d).into();
            theme.colors.muted = rgb(0x282828).into();
            theme.colors.muted_foreground = rgb(0x8a8a8e).into();
            theme.colors.secondary = rgb(0x121212).into();
            theme.colors.secondary_hover = rgb(0x222222).into();
            theme.colors.secondary_active = rgb(0x2b2b2b).into();
            theme.colors.secondary_foreground = rgb(0xececec).into();
            let primary: Hsla = rgb(0xe55934).into();
            let primary_fg = contrast_foreground(primary);
            theme.colors.primary = primary;
            theme.colors.primary_hover = rgb(0xec6d4b).into();
            theme.colors.primary_active = rgb(0xcf4d2b).into();
            theme.colors.primary_foreground = primary_fg;
            theme.colors.button = rgb(0x212121).into();
            theme.colors.button_hover = rgb(0x282828).into();
            theme.colors.button_active = rgb(0x303030).into();
            theme.colors.button_foreground = rgb(0xececec).into();
            theme.colors.button_primary = primary;
            theme.colors.button_primary_hover = rgb(0xec6d4b).into();
            theme.colors.button_primary_active = rgb(0xcf4d2b).into();
            theme.colors.button_primary_foreground = primary_fg;
            theme.colors.button_secondary = rgb(0x212121).into();
            theme.colors.button_secondary_hover = rgb(0x282828).into();
            theme.colors.button_secondary_active = rgb(0x303030).into();
            theme.colors.button_secondary_foreground = rgb(0xececec).into();
            theme.colors.button_danger = rgb(0xe5484d).into();
            theme.colors.button_danger_hover = rgb(0xee6266).into();
            theme.colors.button_danger_active = rgb(0xcc3a3f).into();
            theme.colors.button_danger_foreground = rgb(0xffffff).into();
            theme.colors.button_warning = rgb(0xe5933a).into();
            theme.colors.button_warning_hover = rgb(0xeda454).into();
            theme.colors.button_warning_active = rgb(0xce7f2a).into();
            theme.colors.button_warning_foreground = rgb(0x141414).into();
            theme.colors.accent = rgb(0x282828).into();
            theme.colors.accent_foreground = rgb(0xececec).into();
            theme.colors.list = rgb(0x181818).into();
            theme.colors.list_hover = rgb(0x222222).into();
            theme.colors.list_active = rgb(0x282828).into();
            theme.colors.list_active_border = rgb(0x3d3d3d).into();
            theme.colors.list_even = rgb(0x181818).into();
            theme.colors.sidebar = rgb(0x121212).into();
            theme.colors.sidebar_foreground = rgb(0xececec).into();
            theme.colors.sidebar_accent = rgb(0x282828).into();
            theme.colors.sidebar_accent_foreground = rgb(0xececec).into();
            theme.colors.sidebar_border = rgb(0x2b2b2b).into();
            theme.colors.title_bar = rgb(0x121212).into();
            theme.colors.title_bar_border = rgb(0x2b2b2b).into();
            theme.colors.tab_bar = rgb(0x121212).into();
            theme.colors.tab_bar_segmented = rgb(0x282828).into();
            theme.colors.tab = rgb(0x181818).into();
            theme.colors.tab_active = rgb(0x181818).into();
            theme.colors.tab_foreground = rgb(0x8a8a8e).into();
            theme.colors.tab_active_foreground = rgb(0xececec).into();
            theme.colors.link = primary;
            theme.colors.link_hover = rgb(0xec6d4b).into();
            theme.colors.link_active = rgb(0xcf4d2b).into();
            theme.colors.ring = rgb(0xe55934).into();
            theme.colors.caret = rgb(0xe55934).into();
            theme.colors.switch = rgb(0x3d3d3d).into();
            theme.colors.switch_thumb = rgb(0xffffff).into();
            theme.colors.selection = rgb(0x3a3a3d).into();
            theme.colors.scrollbar = rgb(0x181818).into();
            theme.colors.scrollbar_thumb = rgb(0x383838).into();
            theme.colors.scrollbar_thumb_hover = rgb(0x525252).into();
            theme.colors.popover = rgb(0x212121).into();
            theme.colors.popover_foreground = rgb(0xececec).into();
            theme.colors.group_box = rgb(0x181818).into();
            theme.colors.group_box_foreground = rgb(0xececec).into();
            theme.colors.danger = rgb(0xe5484d).into();
            theme.colors.danger_hover = rgb(0xee6266).into();
            theme.colors.danger_active = rgb(0xcc3a3f).into();
            theme.colors.danger_foreground = rgb(0xffffff).into();
            theme.colors.warning = rgb(0xe5933a).into();
            theme.colors.warning_hover = rgb(0xeda454).into();
            theme.colors.warning_active = rgb(0xce7f2a).into();
            theme.colors.warning_foreground = rgb(0x141414).into();
        } else {
            theme.colors.background = rgb(0xffffff).into();
            theme.colors.foreground = rgb(0x141414).into();
            theme.colors.border = rgb(0xdfdfdf).into();
            theme.colors.input = rgb(0xc8c8cc).into();
            theme.colors.muted = rgb(0xebebed).into();
            theme.colors.muted_foreground = rgb(0x6e6e73).into();
            theme.colors.secondary = rgb(0xf4f4f4).into();
            theme.colors.secondary_hover = rgb(0xe8e8ec).into();
            theme.colors.secondary_active = rgb(0xdddde2).into();
            theme.colors.secondary_foreground = rgb(0x141414).into();
            let primary: Hsla = rgb(0xd94826).into();
            let primary_fg = contrast_foreground(primary);
            theme.colors.primary = primary;
            theme.colors.primary_hover = rgb(0xc53e1e).into();
            theme.colors.primary_active = rgb(0xae3519).into();
            theme.colors.primary_foreground = primary_fg;
            theme.colors.button = rgb(0xf4f4f4).into();
            theme.colors.button_hover = rgb(0xebebed).into();
            theme.colors.button_active = rgb(0xe2e2e5).into();
            theme.colors.button_foreground = rgb(0x141414).into();
            theme.colors.button_primary = primary;
            theme.colors.button_primary_hover = rgb(0xc53e1e).into();
            theme.colors.button_primary_active = rgb(0xae3519).into();
            theme.colors.button_primary_foreground = primary_fg;
            theme.colors.button_secondary = rgb(0xffffff).into();
            theme.colors.button_secondary_hover = rgb(0xf0f0f2).into();
            theme.colors.button_secondary_active = rgb(0xe5e5e8).into();
            theme.colors.button_secondary_foreground = rgb(0x141414).into();
            theme.colors.button_danger = rgb(0xc62828).into();
            theme.colors.button_danger_hover = rgb(0xb32020).into();
            theme.colors.button_danger_active = rgb(0x9a1a1a).into();
            theme.colors.button_danger_foreground = rgb(0xffffff).into();
            theme.colors.button_warning = rgb(0xb45309).into();
            theme.colors.button_warning_hover = rgb(0x9f4908).into();
            theme.colors.button_warning_active = rgb(0x883e06).into();
            theme.colors.button_warning_foreground = rgb(0xffffff).into();
            theme.colors.accent = rgb(0xebebed).into();
            theme.colors.accent_foreground = rgb(0x141414).into();
            theme.colors.list = rgb(0xffffff).into();
            theme.colors.list_hover = rgb(0xf0f0f2).into();
            theme.colors.list_active = rgb(0xebebed).into();
            theme.colors.list_active_border = rgb(0xc8c8cc).into();
            theme.colors.list_even = rgb(0xffffff).into();
            theme.colors.sidebar = rgb(0xf4f4f4).into();
            theme.colors.sidebar_foreground = rgb(0x141414).into();
            theme.colors.sidebar_accent = rgb(0xebebed).into();
            theme.colors.sidebar_accent_foreground = rgb(0x141414).into();
            theme.colors.sidebar_border = rgb(0xdfdfdf).into();
            theme.colors.title_bar = rgb(0xf4f4f4).into();
            theme.colors.title_bar_border = rgb(0xdfdfdf).into();
            theme.colors.tab_bar = rgb(0xf4f4f4).into();
            theme.colors.tab_bar_segmented = rgb(0xebebed).into();
            theme.colors.tab = rgb(0xffffff).into();
            theme.colors.tab_active = rgb(0xffffff).into();
            theme.colors.tab_foreground = rgb(0x6e6e73).into();
            theme.colors.tab_active_foreground = rgb(0x141414).into();
            theme.colors.link = primary;
            theme.colors.link_hover = rgb(0xc53e1e).into();
            theme.colors.link_active = rgb(0xae3519).into();
            theme.colors.ring = rgb(0xd94826).into();
            theme.colors.caret = rgb(0xd94826).into();
            theme.colors.switch = rgb(0xc8c8cc).into();
            theme.colors.switch_thumb = rgb(0xffffff).into();
            theme.colors.selection = rgb(0xdcdce2).into();
            theme.colors.scrollbar = rgb(0xffffff).into();
            theme.colors.scrollbar_thumb = rgb(0xd4d4d8).into();
            theme.colors.scrollbar_thumb_hover = rgb(0xa1a1aa).into();
            theme.colors.popover = rgb(0xffffff).into();
            theme.colors.popover_foreground = rgb(0x141414).into();
            theme.colors.group_box = rgb(0xffffff).into();
            theme.colors.group_box_foreground = rgb(0x141414).into();
            theme.colors.danger = rgb(0xc62828).into();
            theme.colors.danger_hover = rgb(0xb32020).into();
            theme.colors.danger_active = rgb(0x9a1a1a).into();
            theme.colors.danger_foreground = rgb(0xffffff).into();
            theme.colors.warning = rgb(0xb45309).into();
            theme.colors.warning_hover = rgb(0x9f4908).into();
            theme.colors.warning_active = rgb(0x883e06).into();
            theme.colors.warning_foreground = rgb(0xffffff).into();
        }
    });
    host.sync_window_dark_mode(is_dark);
    is_dark
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_rgba_near(actual: Hsla, expected: Rgba) {
        let actual: Rgba = actual.into();
        assert!(
            (actual.r - expected.r).abs() < 0.015
                && (actual.g - expected.g).abs() < 0.015
                && (actual.b - expected.b).abs() < 0.015
                && (actual.a - expected.a).abs() < 0.015,
            "color mismatch: actual={actual:?}, expected={expected:?}"
        );
    }

    #[test]
    fn parse_css_color_supports_hex_rgb_and_rgba() {
        assert_rgba_near(
            parse_css_color("#fff").expect("#fff"),
            Rgba {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            },
        );
        assert_rgba_near(parse_css_color("#d94826").expect("#d94826"), rgb(0xd94826));
        assert_rgba_near(
            parse_css_color("#181818cc").expect("#181818cc"),
            Rgba {
                r: 0x18 as f32 / 255.0,
                g: 0x18 as f32 / 255.0,
                b: 0x18 as f32 / 255.0,
                a: 0xcc as f32 / 255.0,
            },
        );
        assert_rgba_near(
            parse_css_color("rgb(20, 20, 20)").expect("rgb"),
            rgb(0x141414),
        );
        assert_rgba_near(
            parse_css_color("rgba(0, 0, 0, 0.04)").expect("rgba dark"),
            Rgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.04,
            },
        );
        assert_rgba_near(
            parse_css_color("rgba(255,255,255,0.06)").expect("rgba light"),
            Rgba {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.06,
            },
        );
        assert!(parse_css_color("").is_none());
        assert!(parse_css_color("not-a-color").is_none());
        assert!(parse_css_color("#12345").is_none());
    }

    #[test]
    fn parse_css_color_rejects_non_ascii_and_signed_hex_without_panicking() {
        assert!(parse_css_color("#红").is_none());
        assert!(parse_css_color("#红绿ab").is_none());
        assert!(parse_css_color("#+12345").is_none());
        assert!(parse_css_color("#-12345").is_none());
    }

    #[test]
    fn resolve_is_dark_handles_all_modes() {
        assert!(resolve_is_dark("dark", || false));
        assert!(!resolve_is_dark("light", || true));
        assert!(resolve_is_dark("system", || true));
        assert!(!resolve_is_dark("system", || false));
        assert!(resolve_is_dark("unknown", || true));
    }

    #[test]
    fn search_palette_uses_ink_defaults_and_falls_back_on_invalid_config() {
        let light = SearchPalette::defaults(false);
        assert_rgba_near(light.bg_primary, rgb(0xffffff));
        assert_rgba_near(light.bg_secondary, rgb(0xf4f4f4));
        assert_rgba_near(light.text_primary, rgb(0x141414));
        assert_rgba_near(light.text_secondary, rgb(0x6e6e73));
        assert_rgba_near(light.border, rgb(0xdfdfdf));
        assert_rgba_near(light.accent, rgb(0xd94826));
        assert_rgba_near(light.hover_bg, rgb(0xebebed));

        let dark = SearchPalette::defaults(true);
        assert_rgba_near(dark.bg_primary, rgb(0x181818));
        assert_rgba_near(dark.bg_secondary, rgb(0x121212));
        assert_rgba_near(dark.text_primary, rgb(0xececec));
        assert_rgba_near(dark.text_secondary, rgb(0x8a8a8e));
        assert_rgba_near(dark.border, rgb(0x2b2b2b));
        assert_rgba_near(dark.accent, rgb(0xe55934));
        assert_rgba_near(dark.hover_bg, rgb(0x282828));

        let config = ConfigManager::new(std::path::PathBuf::new());
        let fallback = SearchPalette::from_config(&config, true);
        assert_rgba_near(fallback.bg_primary, rgb(0x181818));
        assert_rgba_near(fallback.accent, rgb(0xe55934));

        let custom = serde_json::json!({
            "dark_bg_primary": "#111111",
            "dark_accent_color": "not-a-color",
            "dark_hover_color": "rgba(255,255,255,0.06)"
        });
        let parsed = SearchPalette::from_json(Some(&custom), true);
        assert_rgba_near(parsed.bg_primary, rgb(0x111111));
        assert_rgba_near(parsed.accent, rgb(0xe55934));
        assert_rgba_near(
            parsed.hover_bg,
            Rgba {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.06,
            },
        );
    }

    #[test]
    fn contrast_foreground_picks_readable_text_color() {
        assert_rgba_near(contrast_foreground(rgb(0xd94826).into()), rgb(0xffffff));
        assert_rgba_near(contrast_foreground(rgb(0xffee58).into()), rgb(0x141414));
    }
}
