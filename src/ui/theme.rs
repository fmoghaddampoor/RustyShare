//! Color palettes and font registration for RustyShare's GPUI interface.

use crate::config::{CustomThemeColors, ThemeMode};
use crate::editor::fonts::{INTER, ROBOTO_MONO};
use gpui::{App, Rgba};
use std::borrow::Cow;

/// Converts 8-bit sRGB channels `[r, g, b, a]` into a normalized `gpui::Rgba` color.
pub fn rgba_u8(r: u8, g: u8, b: u8, a: u8) -> Rgba {
    Rgba {
        r: f32::from(r) / 255.0,
        g: f32::from(g) / 255.0,
        b: f32::from(b) / 255.0,
        a: f32::from(a) / 255.0,
    }
}

/// Converts opaque 8-bit sRGB channels `[r, g, b]` into a `gpui::Rgba` color.
pub fn rgb_u8(r: u8, g: u8, b: u8) -> Rgba {
    rgba_u8(r, g, b, 255)
}

/// Semantic color palette supporting both RustyShare Dark Mode and Light Mode.
#[derive(Debug, Clone, PartialEq)]
pub struct AppPalette {
    pub mode: ThemeMode,
    pub window_bg: Rgba,
    pub header_bg: Rgba,
    pub sidebar_bg: Rgba,
    pub card_bg: Rgba,
    pub card_header_bg: Rgba,
    pub card_border: Rgba,
    pub hover_bg: Rgba,
    pub selected_bg: Rgba,
    pub text_primary: Rgba,
    pub text_secondary: Rgba,
    pub accent: Rgba,
    pub danger: Rgba,
    pub success: Rgba,
    pub warning: Rgba,
    pub toolbar_bg: Rgba,
    pub toolbar_border: Rgba,
    pub input_bg: Rgba,
}

impl AppPalette {
    /// Returns the full color palette for `ThemeMode::Dark` or `ThemeMode::Light`.
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                mode,
                window_bg: rgb_u8(24, 25, 29),
                header_bg: rgb_u8(28, 30, 36),
                sidebar_bg: rgb_u8(30, 31, 36),
                card_bg: rgb_u8(37, 38, 44),
                card_header_bg: rgb_u8(43, 45, 53),
                card_border: rgb_u8(64, 69, 82),
                hover_bg: rgb_u8(48, 51, 61),
                selected_bg: rgb_u8(47, 124, 246),
                text_primary: rgb_u8(235, 237, 243),
                text_secondary: rgb_u8(160, 166, 180),
                accent: rgb_u8(47, 124, 246),
                danger: rgb_u8(229, 72, 77),
                success: rgb_u8(48, 164, 108),
                warning: rgb_u8(245, 166, 35),
                toolbar_bg: rgba_u8(28, 30, 36, 245),
                toolbar_border: rgb_u8(66, 70, 84),
                input_bg: rgb_u8(22, 23, 28),
            },
            ThemeMode::Light => Self {
                mode,
                window_bg: rgb_u8(243, 244, 246),
                header_bg: rgb_u8(255, 255, 255),
                sidebar_bg: rgb_u8(233, 236, 241),
                card_bg: rgb_u8(255, 255, 255),
                card_header_bg: rgb_u8(240, 242, 246),
                card_border: rgb_u8(186, 193, 204),
                hover_bg: rgb_u8(224, 230, 240),
                selected_bg: rgb_u8(37, 99, 235),
                text_primary: rgb_u8(17, 24, 39),
                text_secondary: rgb_u8(75, 85, 99),
                accent: rgb_u8(37, 99, 235),
                danger: rgb_u8(220, 38, 38),
                success: rgb_u8(22, 163, 74),
                warning: rgb_u8(217, 119, 6),
                toolbar_bg: rgba_u8(250, 251, 253, 248),
                toolbar_border: rgb_u8(185, 192, 204),
                input_bg: rgb_u8(255, 255, 255),
            },
        }
    }

    /// Builds a palette from `mode` with optional user-customized RGB theme colors applied.
    pub fn for_mode_with_custom(mode: ThemeMode, custom: Option<&CustomThemeColors>) -> Self {
        let mut palette = Self::for_mode(mode);
        if let Some(c) = custom.filter(|c| c.enabled) {
            palette.window_bg = rgb_u8(c.window_bg[0], c.window_bg[1], c.window_bg[2]);
            palette.header_bg = rgb_u8(c.header_bg[0], c.header_bg[1], c.header_bg[2]);
            palette.sidebar_bg = rgb_u8(c.sidebar_bg[0], c.sidebar_bg[1], c.sidebar_bg[2]);
            palette.card_bg = rgb_u8(c.card_bg[0], c.card_bg[1], c.card_bg[2]);
            palette.accent = rgb_u8(c.accent[0], c.accent[1], c.accent[2]);
            palette.selected_bg = palette.accent;
            palette.text_primary = rgb_u8(c.text_primary[0], c.text_primary[1], c.text_primary[2]);
            palette.text_secondary = rgb_u8(
                c.text_secondary[0],
                c.text_secondary[1],
                c.text_secondary[2],
            );
        }
        palette
    }

    /// Background color for standard secondary buttons.
    pub fn control_bg(&self) -> Rgba {
        match self.mode {
            ThemeMode::Dark => rgb_u8(46, 49, 59),
            ThemeMode::Light => rgb_u8(236, 239, 245),
        }
    }

    /// Border color for secondary controls and buttons.
    pub fn button_border(&self) -> Rgba {
        match self.mode {
            ThemeMode::Dark => rgb_u8(86, 94, 112),
            ThemeMode::Light => rgb_u8(156, 166, 182),
        }
    }

    /// Subtle alternating surface background color.
    pub fn subtle_bg(&self) -> Rgba {
        match self.mode {
            ThemeMode::Dark => rgb_u8(32, 34, 40),
            ThemeMode::Light => rgb_u8(246, 248, 251),
        }
    }

    /// Slightly brightened accent color for checked hover states.
    pub fn accent_hover(&self) -> Rgba {
        Rgba {
            r: (self.accent.r + 14.0 / 255.0).min(1.0),
            g: (self.accent.g + 14.0 / 255.0).min(1.0),
            b: (self.accent.b + 14.0 / 255.0).min(1.0),
            a: self.accent.a,
        }
    }
}

/// Registers the bundled Inter and Roboto Mono typefaces with GPUI's text system.
pub fn configure_fonts(cx: &App) {
    let fonts = vec![Cow::Borrowed(INTER), Cow::Borrowed(ROBOTO_MONO)];
    if let Err(err) = cx.text_system().add_fonts(fonts) {
        log::warn!("Failed to register bundled GPUI fonts: {err}");
    }
}

/// Resolves the semantic `AppPalette` for `mode`.
pub fn apply_theme(mode: ThemeMode) -> AppPalette {
    apply_theme_with_custom(mode, None)
}

/// Resolves the semantic `AppPalette` for `mode` with optional custom ShareX theme overrides.
pub fn apply_theme_with_custom(mode: ThemeMode, custom: Option<&CustomThemeColors>) -> AppPalette {
    AppPalette::for_mode_with_custom(mode, custom)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_theme_resolves_dark_light_and_custom_slots() {
        let dark = apply_theme(ThemeMode::Dark);
        let light = apply_theme(ThemeMode::Light);
        assert_eq!(dark.mode, ThemeMode::Dark);
        assert_eq!(light.mode, ThemeMode::Light);
        assert_ne!(dark.window_bg, light.window_bg);
        assert_ne!(dark.text_primary, light.text_primary);
        assert_eq!(dark.control_bg(), rgb_u8(46, 49, 59));
        assert_eq!(light.control_bg(), rgb_u8(236, 239, 245));

        let custom = CustomThemeColors {
            enabled: true,
            window_bg: [12, 14, 18],
            header_bg: [16, 19, 24],
            sidebar_bg: [18, 22, 28],
            card_bg: [25, 29, 36],
            accent: [242, 100, 25],
            text_primary: [245, 246, 250],
            text_secondary: [180, 188, 200],
        };
        let themed = apply_theme_with_custom(ThemeMode::Dark, Some(&custom));
        assert_eq!(themed.window_bg, rgb_u8(12, 14, 18));
        assert_eq!(themed.accent, rgb_u8(242, 100, 25));
        assert_eq!(themed.selected_bg, themed.accent);
        assert_eq!(themed.text_primary, rgb_u8(245, 246, 250));
    }
}