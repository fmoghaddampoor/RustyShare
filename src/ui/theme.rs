//! Color palettes (eight named themes) and font registration for RustyShare's GPUI interface.

use crate::config::{CustomThemeColors, ThemeMode, ThemePreset};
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

/// Linearly blends two `Rgba` colors (`t = 0` returns `a`, `t = 1` returns `b`).
pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

/// Converts opaque 8-bit sRGB channels `[r, g, b]` into a `gpui::Rgba` color.
pub fn rgb_u8(r: u8, g: u8, b: u8) -> Rgba {
    rgba_u8(r, g, b, 255)
}

/// Semantic color palette for one of the eight RustyShare themes.
#[derive(Debug, Clone, PartialEq)]
pub struct AppPalette {
    pub mode: ThemeMode,
    pub preset: ThemePreset,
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
    /// Secondary control surface background.
    pub control_bg_color: Rgba,
    /// Secondary control border color.
    pub button_border_color: Rgba,
    /// Alternating subtle surface background.
    pub subtle_bg_color: Rgba,
    /// Syntax preview colors used by the theme picker cards.
    pub syntax_primary: Rgba,
    pub syntax_dim: Rgba,
    pub syntax_green: Rgba,
    pub syntax_red: Rgba,
    pub syntax_orange: Rgba,
}

macro_rules! palette {
    ($preset:expr, $mode:expr, {
        window: ($wr:expr, $wg:expr, $wb:expr),
        header: ($hr:expr, $hg:expr, $hb:expr),
        sidebar: ($sr:expr, $sg:expr, $sb:expr),
        card: ($cr:expr, $cg:expr, $cb:expr),
        card_header: ($chr:expr, $chg:expr, $chb:expr),
        border: ($br:expr, $bg:expr, $bb:expr),
        hover: ($hor:expr, $hog:expr, $hob:expr),
        accent: ($ar:expr, $ag:expr, $ab:expr),
        text: ($tr:expr, $tg:expr, $tb:expr),
        text2: ($t2r:expr, $t2g:expr, $t2b:expr),
        danger: ($dr:expr, $dg:expr, $db:expr),
        success: ($sur:expr, $sug:expr, $sub:expr),
        warning: ($war:expr, $wag:expr, $wab:expr),
        input: ($ir:expr, $ig:expr, $ib:expr),
        control: ($cor:expr, $cog:expr, $cob:expr),
        ctrl_border: ($cbr:expr, $cbg:expr, $cbb:expr),
        subtle: ($sbr:expr, $sbg:expr, $sbb:expr),
        syn: ($s1r:expr, $s1g:expr, $s1b:expr),
        syn_dim: ($s2r:expr, $s2g:expr, $s2b:expr),
        syn_green: ($s3r:expr, $s3g:expr, $s3b:expr),
        syn_red: ($s4r:expr, $s4g:expr, $s4b:expr),
        syn_orange: ($s5r:expr, $s5g:expr, $s5b:expr),
    }) => {
        AppPalette {
            mode: $mode,
            preset: $preset,
            window_bg: rgb_u8($wr, $wg, $wb),
            header_bg: rgb_u8($hr, $hg, $hb),
            sidebar_bg: rgb_u8($sr, $sg, $sb),
            card_bg: rgb_u8($cr, $cg, $cb),
            card_header_bg: rgb_u8($chr, $chg, $chb),
            card_border: rgb_u8($br, $bg, $bb),
            hover_bg: rgb_u8($hor, $hog, $hob),
            selected_bg: rgb_u8($ar, $ag, $ab),
            text_primary: rgb_u8($tr, $tg, $tb),
            text_secondary: rgb_u8($t2r, $t2g, $t2b),
            accent: rgb_u8($ar, $ag, $ab),
            danger: rgb_u8($dr, $dg, $db),
            success: rgb_u8($sur, $sug, $sub),
            warning: rgb_u8($war, $wag, $wab),
            toolbar_bg: rgba_u8($hr, $hg, $hb, 245),
            toolbar_border: rgb_u8($br, $bg, $bb),
            input_bg: rgb_u8($ir, $ig, $ib),
            control_bg_color: rgb_u8($cor, $cog, $cob),
            button_border_color: rgb_u8($cbr, $cbg, $cbb),
            subtle_bg_color: rgb_u8($sbr, $sbg, $sbb),
            syntax_primary: rgb_u8($s1r, $s1g, $s1b),
            syntax_dim: rgb_u8($s2r, $s2g, $s2b),
            syntax_green: rgb_u8($s3r, $s3g, $s3b),
            syntax_red: rgb_u8($s4r, $s4g, $s4b),
            syntax_orange: rgb_u8($s5r, $s5g, $s5b),
        }
    };
}

impl AppPalette {
    /// Returns the palette for `ThemeMode::Dark` (Graphite) or `ThemeMode::Light` (Snow).
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::for_preset(ThemePreset::Graphite),
            ThemeMode::Light => Self::for_preset(ThemePreset::Snow),
        }
    }

    /// Returns the full color palette for one of the eight named theme presets.
    pub fn for_preset(preset: ThemePreset) -> Self {
        match preset {
            ThemePreset::Graphite => palette!(ThemePreset::Graphite, ThemeMode::Dark, {
                window: (24, 25, 29), header: (28, 30, 36), sidebar: (30, 31, 36),
                card: (37, 38, 44), card_header: (43, 45, 53), border: (64, 69, 82),
                hover: (48, 51, 61), accent: (47, 124, 246), text: (235, 237, 243),
                text2: (160, 166, 180), danger: (229, 72, 77), success: (48, 164, 108),
                warning: (245, 166, 35), input: (22, 23, 28), control: (46, 49, 59),
                ctrl_border: (86, 94, 112), subtle: (32, 34, 40),
                syn: (91, 155, 255), syn_dim: (107, 114, 128), syn_green: (63, 178, 127),
                syn_red: (229, 72, 77), syn_orange: (245, 166, 35),
            }),
            ThemePreset::Abyss => palette!(ThemePreset::Abyss, ThemeMode::Dark, {
                window: (10, 17, 32), header: (13, 22, 40), sidebar: (14, 25, 48),
                card: (19, 33, 60), card_header: (24, 41, 72), border: (37, 58, 99),
                hover: (27, 44, 77), accent: (139, 156, 255), text: (226, 232, 250),
                text2: (147, 161, 196), danger: (241, 106, 114), success: (63, 199, 160),
                warning: (245, 185, 85), input: (8, 14, 26), control: (24, 40, 70),
                ctrl_border: (52, 74, 122), subtle: (15, 26, 48),
                syn: (139, 156, 255), syn_dim: (78, 95, 133), syn_green: (78, 201, 176),
                syn_red: (240, 113, 120), syn_orange: (255, 180, 84),
            }),
            ThemePreset::Ember => palette!(ThemePreset::Ember, ThemeMode::Dark, {
                window: (25, 20, 17), header: (31, 24, 20), sidebar: (35, 27, 22),
                card: (42, 32, 26), card_header: (51, 39, 31), border: (74, 56, 44),
                hover: (58, 43, 33), accent: (249, 115, 22), text: (244, 235, 226),
                text2: (184, 164, 147), danger: (239, 83, 80), success: (127, 176, 105),
                warning: (242, 180, 65), input: (20, 16, 13), control: (49, 38, 30),
                ctrl_border: (94, 72, 56), subtle: (31, 25, 20),
                syn: (111, 168, 220), syn_dim: (122, 106, 92), syn_green: (158, 206, 106),
                syn_red: (247, 118, 142), syn_orange: (255, 158, 100),
            }),
            ThemePreset::Void => palette!(ThemePreset::Void, ThemeMode::Dark, {
                window: (0, 0, 0), header: (5, 6, 7), sidebar: (7, 9, 11),
                card: (12, 16, 19), card_header: (17, 22, 25), border: (30, 39, 44),
                hover: (21, 28, 32), accent: (45, 212, 191), text: (230, 241, 241),
                text2: (143, 163, 166), danger: (255, 92, 92), success: (45, 212, 191),
                warning: (240, 180, 41), input: (4, 5, 6), control: (17, 23, 26),
                ctrl_border: (40, 54, 58), subtle: (8, 11, 13),
                syn: (94, 234, 212), syn_dim: (63, 75, 79), syn_green: (52, 211, 153),
                syn_red: (251, 113, 133), syn_orange: (251, 191, 36),
            }),
            ThemePreset::Fjord => palette!(ThemePreset::Fjord, ThemeMode::Dark, {
                window: (26, 35, 48), header: (30, 41, 56), sidebar: (33, 45, 62),
                card: (39, 53, 73), card_header: (46, 62, 85), border: (64, 84, 114),
                hover: (50, 68, 92), accent: (125, 211, 252), text: (232, 241, 250),
                text2: (163, 181, 204), danger: (248, 113, 113), success: (74, 222, 128),
                warning: (251, 191, 36), input: (21, 29, 41), control: (44, 60, 82),
                ctrl_border: (78, 100, 132), subtle: (30, 41, 56),
                syn: (125, 211, 252), syn_dim: (90, 110, 136), syn_green: (110, 231, 183),
                syn_red: (253, 164, 175), syn_orange: (252, 211, 77),
            }),
            ThemePreset::Moss => palette!(ThemePreset::Moss, ThemeMode::Dark, {
                window: (16, 24, 18), header: (19, 29, 22), sidebar: (22, 33, 26),
                card: (27, 42, 32), card_header: (33, 51, 39), border: (49, 73, 58),
                hover: (38, 58, 45), accent: (143, 191, 111), text: (230, 240, 228),
                text2: (159, 181, 162), danger: (224, 108, 117), success: (143, 191, 111),
                warning: (229, 192, 123), input: (12, 19, 14), control: (32, 48, 37),
                ctrl_border: (64, 92, 72), subtle: (20, 30, 23),
                syn: (127, 180, 201), syn_dim: (92, 115, 98), syn_green: (152, 195, 121),
                syn_red: (224, 108, 117), syn_orange: (209, 154, 102),
            }),
            ThemePreset::Paper => palette!(ThemePreset::Paper, ThemeMode::Light, {
                window: (243, 237, 224), header: (248, 243, 232), sidebar: (236, 227, 210),
                card: (251, 248, 240), card_header: (242, 234, 219), border: (216, 201, 176),
                hover: (233, 223, 204), accent: (180, 83, 9), text: (58, 46, 37),
                text2: (122, 106, 88), danger: (192, 57, 43), success: (78, 122, 58),
                warning: (183, 121, 31), input: (255, 253, 248), control: (236, 227, 211),
                ctrl_border: (196, 178, 150), subtle: (247, 242, 232),
                syn: (74, 111, 165), syn_dim: (168, 152, 128), syn_green: (92, 138, 74),
                syn_red: (192, 80, 77), syn_orange: (194, 112, 61),
            }),
            ThemePreset::Snow => palette!(ThemePreset::Snow, ThemeMode::Light, {
                window: (238, 242, 248), header: (247, 249, 252), sidebar: (230, 236, 245),
                card: (255, 255, 255), card_header: (241, 245, 251), border: (201, 213, 230),
                hover: (223, 231, 243), accent: (37, 99, 235), text: (15, 23, 42),
                text2: (90, 107, 133), danger: (220, 38, 38), success: (22, 163, 74),
                warning: (217, 119, 6), input: (255, 255, 255), control: (236, 239, 245),
                ctrl_border: (156, 166, 182), subtle: (246, 248, 251),
                syn: (59, 130, 246), syn_dim: (154, 169, 191), syn_green: (34, 160, 107),
                syn_red: (229, 72, 77), syn_orange: (245, 158, 11),
            }),
        }
    }

    /// Builds a palette from `mode` with optional user-customized RGB theme colors applied.
    pub fn for_mode_with_custom(mode: ThemeMode, custom: Option<&CustomThemeColors>) -> Self {
        Self::for_preset_with_custom(
            match mode {
                ThemeMode::Dark => ThemePreset::Graphite,
                ThemeMode::Light => ThemePreset::Snow,
            },
            custom,
        )
    }

    /// Builds a preset palette with optional user-customized RGB color overrides applied.
    pub fn for_preset_with_custom(preset: ThemePreset, custom: Option<&CustomThemeColors>) -> Self {
        let mut palette = Self::for_preset(preset);
        if let Some(c) = custom.filter(|c| c.enabled) {
            palette.window_bg = rgb_u8(c.window_bg[0], c.window_bg[1], c.window_bg[2]);
            palette.header_bg = rgb_u8(c.header_bg[0], c.header_bg[1], c.header_bg[2]);
            palette.sidebar_bg = rgb_u8(c.sidebar_bg[0], c.sidebar_bg[1], c.sidebar_bg[2]);
            palette.card_bg = rgb_u8(c.card_bg[0], c.card_bg[1], c.card_bg[2]);
            palette.accent = rgb_u8(c.accent[0], c.accent[1], c.accent[2]);
            palette.selected_bg = palette.accent;
            palette.text_primary = rgb_u8(c.text_primary[0], c.text_primary[1], c.text_primary[2]);
            palette.text_secondary =
                rgb_u8(c.text_secondary[0], c.text_secondary[1], c.text_secondary[2]);
        }
        palette
    }

    /// Background color for standard secondary buttons.
    pub fn control_bg(&self) -> Rgba {
        self.control_bg_color
    }

    /// Border color for secondary controls and buttons.
    pub fn button_border(&self) -> Rgba {
        self.button_border_color
    }

    /// Subtle alternating surface background color.
    pub fn subtle_bg(&self) -> Rgba {
        self.subtle_bg_color
    }

    /// Slightly brightened accent color for hover states.
    pub fn accent_hover(&self) -> Rgba {
        Rgba {
            r: (self.accent.r + 14.0 / 255.0).min(1.0),
            g: (self.accent.g + 14.0 / 255.0).min(1.0),
            b: (self.accent.b + 14.0 / 255.0).min(1.0),
            a: self.accent.a,
        }
    }

    /// Soft tinted accent background for selected rows and badges.
    pub fn accent_soft(&self) -> Rgba {
        Rgba {
            r: self.accent.r,
            g: self.accent.g,
            b: self.accent.b,
            a: 0.16,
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

/// Resolves the semantic `AppPalette` for `mode` with optional custom theme overrides.
pub fn apply_theme_with_custom(mode: ThemeMode, custom: Option<&CustomThemeColors>) -> AppPalette {
    AppPalette::for_mode_with_custom(mode, custom)
}

/// Resolves the semantic `AppPalette` for a named preset with optional custom overrides.
pub fn apply_theme_preset_with_custom(preset: ThemePreset, custom: Option<&CustomThemeColors>) -> AppPalette {
    AppPalette::for_preset_with_custom(preset, custom)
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

    #[test]
    fn all_eight_presets_resolve_distinct_palettes() {
        let mut windows = std::collections::HashSet::new();
        for preset in ThemePreset::all() {
            let p = AppPalette::for_preset(*preset);
            assert_eq!(p.preset, *preset);
            assert_eq!(p.mode, preset.mode());
            windows.insert((p.window_bg.r.to_bits(), p.window_bg.g.to_bits(), p.window_bg.b.to_bits()));
        }
        assert_eq!(windows.len(), 8);
    }
}
