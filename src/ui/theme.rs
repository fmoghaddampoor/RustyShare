use crate::config::{CustomThemeColors, ThemeMode, ThemePreset};
use crate::editor::fonts::{INTER, ROBOTO_MONO};
use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect, Response,
    Sense, Shadow, Stroke, StrokeKind, TextStyle, Theme, ThemePreference, Ui, Vec2, Visuals,
};
use std::sync::Arc;

/// Semantic color palette for one of the eight named RustyShare theme presets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPalette {
    pub mode: ThemeMode,
    pub preset: ThemePreset,
    pub window_bg: Color32,
    pub header_bg: Color32,
    pub sidebar_bg: Color32,
    pub card_bg: Color32,
    pub card_header_bg: Color32,
    pub card_border: Color32,
    pub hover_bg: Color32,
    pub selected_bg: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub accent: Color32,
    pub danger: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub toolbar_bg: Color32,
    pub toolbar_border: Color32,
    pub input_bg: Color32,
    /// Five syntax/mock-preview colors: keyword, comment, string, error, number.
    pub syntax: [Color32; 5],
}

/// Builds a color from a `0xRRGGBB` literal.
pub(crate) fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb(
        ((hex >> 16) & 0xff) as u8,
        ((hex >> 8) & 0xff) as u8,
        (hex & 0xff) as u8,
    )
}

/// Linearly blends two colors (`t = 0` returns `a`, `t = 1` returns `b`).
pub(crate) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let lerp = |x: u8, y: u8| -> u8 {
        (x as f32 + (y as f32 - x as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()))
}

impl AppPalette {
    /// Returns the full color palette for a named `ThemePreset`.
    pub fn for_preset(preset: ThemePreset) -> Self {
        type Spec = (
            ThemeMode,
            u32,
            u32,
            u32,
            u32,
            u32,
            u32,
            u32,
            u32,
            u32,
            u32,
            [u32; 5],
        );
        let (mode, window, header, sidebar, card, card_header, border, hover, accent, text, secondary, syntax): Spec = match preset {
            ThemePreset::Graphite => (
                ThemeMode::Dark,
                0x18191d, 0x1c1e24, 0x1e1f24, 0x25262c, 0x2b2d35, 0x404552, 0x30333d, 0x2f7cf6,
                0xebedf3, 0xa0a6b4, [0x5b9bff, 0x6b7280, 0x3fb27f, 0xe5484d, 0xf5a623],
            ),
            ThemePreset::Abyss => (
                ThemeMode::Dark,
                0x0a1120, 0x0d1628, 0x0e1930, 0x13213c, 0x182948, 0x253a63, 0x1b2c4d, 0x8b9cff,
                0xe2e8fa, 0x93a1c4, [0x8b9cff, 0x4e5f85, 0x4ec9b0, 0xf07178, 0xffb454],
            ),
            ThemePreset::Ember => (
                ThemeMode::Dark,
                0x191411, 0x1f1814, 0x231b16, 0x2a201a, 0x33271f, 0x4a382c, 0x3a2b21, 0xf97316,
                0xf4ebe2, 0xb8a493, [0x6fa8dc, 0x7a6a5c, 0x9ece6a, 0xf7768e, 0xff9e64],
            ),
            ThemePreset::Void => (
                ThemeMode::Dark,
                0x000000, 0x050607, 0x07090b, 0x0c1013, 0x111619, 0x1e272c, 0x151c20, 0x2dd4bf,
                0xe6f1f1, 0x8fa3a6, [0x5eead4, 0x3f4b4f, 0x34d399, 0xfb7185, 0xfbbf24],
            ),
            ThemePreset::Fjord => (
                ThemeMode::Dark,
                0x1a2330, 0x1e2938, 0x212d3e, 0x273549, 0x2e3e55, 0x405472, 0x32445c, 0x7dd3fc,
                0xe8f1fa, 0xa3b5cc, [0x7dd3fc, 0x5a6e88, 0x6ee7b7, 0xfda4af, 0xfcd34d],
            ),
            ThemePreset::Moss => (
                ThemeMode::Dark,
                0x101812, 0x131d16, 0x16211a, 0x1b2a20, 0x213327, 0x31493a, 0x263a2d, 0x8fbf6f,
                0xe6f0e4, 0x9fb5a2, [0x7fb4c9, 0x5c7362, 0x98c379, 0xe06c75, 0xd19a66],
            ),
            ThemePreset::Paper => (
                ThemeMode::Light,
                0xf3ede0, 0xf8f3e8, 0xece3d2, 0xfbf8f0, 0xf2eadb, 0xd8c9b0, 0xe9dfcc, 0xb45309,
                0x3a2e37, 0x7a6a58, [0x4a6fa5, 0xa89880, 0x5c8a4a, 0xc0504d, 0xc2703d],
            ),
            ThemePreset::Snow => (
                ThemeMode::Light,
                0xeef2f8, 0xf7f9fc, 0xe6ecf5, 0xffffff, 0xf1f5fb, 0xc9d5e6, 0xdfe7f3, 0x2563eb,
                0x0f172a, 0x5a6b85, [0x3b82f6, 0x9aa9bf, 0x22a06b, 0xe5484d, 0xf59e0b],
            ),
        };
        let is_dark = mode == ThemeMode::Dark;
        let window_bg = rgb(window);
        let header_bg = rgb(header);
        let card_bg = rgb(card);
        let card_border = rgb(border);
        let accent = rgb(accent);
        let syntax = syntax.map(rgb);
        let input_bg = if is_dark {
            mix(card_bg, Color32::BLACK, 0.35)
        } else {
            card_bg
        };
        Self {
            mode,
            preset,
            window_bg,
            header_bg,
            sidebar_bg: rgb(sidebar),
            card_bg,
            card_header_bg: rgb(card_header),
            card_border,
            hover_bg: rgb(hover),
            selected_bg: accent,
            text_primary: rgb(text),
            text_secondary: rgb(secondary),
            accent,
            danger: syntax[3],
            success: syntax[2],
            warning: syntax[4],
            toolbar_bg: Color32::from_rgba_unmultiplied(
                header_bg.r(),
                header_bg.g(),
                header_bg.b(),
                if is_dark { 245 } else { 248 },
            ),
            toolbar_border: card_border,
            input_bg,
            syntax,
        }
    }

    /// Returns the palette for `ThemeMode::Dark` (Graphite) or `ThemeMode::Light` (Snow).
    pub fn for_mode(mode: ThemeMode) -> Self {
        Self::for_preset(ThemePreset::from_mode(mode))
    }

    /// Builds a palette from `preset` with optional user-customized RGB theme colors applied.
    pub fn for_preset_with_custom(preset: ThemePreset, custom: Option<&CustomThemeColors>) -> Self {
        let mut p = Self::for_preset(preset);
        if let Some(c) = custom.filter(|c| c.enabled) {
            p.window_bg = Color32::from_rgb(c.window_bg[0], c.window_bg[1], c.window_bg[2]);
            p.header_bg = Color32::from_rgb(c.header_bg[0], c.header_bg[1], c.header_bg[2]);
            p.sidebar_bg = Color32::from_rgb(c.sidebar_bg[0], c.sidebar_bg[1], c.sidebar_bg[2]);
            p.card_bg = Color32::from_rgb(c.card_bg[0], c.card_bg[1], c.card_bg[2]);
            p.accent = Color32::from_rgb(c.accent[0], c.accent[1], c.accent[2]);
            p.selected_bg = p.accent;
            p.text_primary = Color32::from_rgb(c.text_primary[0], c.text_primary[1], c.text_primary[2]);
            p.text_secondary = Color32::from_rgb(
                c.text_secondary[0],
                c.text_secondary[1],
                c.text_secondary[2],
            );
        }
        p
    }

    /// Builds a palette from `mode` with optional user-customized RGB theme colors applied.
    pub fn for_mode_with_custom(mode: ThemeMode, custom: Option<&CustomThemeColors>) -> Self {
        Self::for_preset_with_custom(ThemePreset::from_mode(mode), custom)
    }
}

/// Configures the bundled Inter and Roboto Mono typefaces with egui's open fallbacks.
pub fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    for (name, data, family) in [
        ("Inter", INTER, FontFamily::Proportional),
        ("Roboto Mono", ROBOTO_MONO, FontFamily::Monospace),
    ] {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(data)));
        fonts.families.entry(family).or_default().insert(0, name.into());
    }

    ctx.set_fonts(fonts);
}

/// Applies the selected `ThemeMode` visuals & crisp typography scale and returns `AppPalette`.
pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode) -> AppPalette {
    apply_theme_with_custom(ctx, ThemePreset::from_mode(mode), None)
}

/// Applies `ThemePreset` visuals with optional custom ShareX theme overrides and returns `AppPalette`.
pub fn apply_theme_with_custom(
    ctx: &egui::Context,
    preset: ThemePreset,
    custom: Option<&CustomThemeColors>,
) -> AppPalette {
    let mode = preset.mode();
    let preference = match mode {
        ThemeMode::Dark => ThemePreference::Dark,
        ThemeMode::Light => ThemePreference::Light,
    };
    ctx.set_theme(preference);

    let palette = AppPalette::for_preset_with_custom(preset, custom);
    let mut visuals = match mode {
        ThemeMode::Dark => Visuals::dark(),
        ThemeMode::Light => Visuals::light(),
    };
    let is_dark = mode == ThemeMode::Dark;
    let button_border = mix(palette.card_border, palette.text_secondary, 0.28);
    let control_bg = palette.hover_bg;
    let disabled_bg = mix(palette.window_bg, palette.card_bg, 0.55);
    let stripe_bg = mix(palette.window_bg, palette.card_bg, 0.35);
    let popup_shadow_alpha = if is_dark { 130 } else { 38 };

    visuals.dark_mode = is_dark;
    visuals.window_fill = palette.card_bg;
    visuals.window_stroke = Stroke::new(1.0_f32, palette.card_border);
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.menu_corner_radius = CornerRadius::same(6);
    visuals.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 12,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(0, 0, 0, popup_shadow_alpha),
    };
    visuals.panel_fill = palette.window_bg;
    visuals.faint_bg_color = stripe_bg;
    visuals.extreme_bg_color = palette.input_bg;
    visuals.code_bg_color = palette.input_bg;
    visuals.hyperlink_color = palette.accent;
    visuals.warn_fg_color = palette.warning;
    visuals.error_fg_color = palette.danger;
    visuals.slider_trailing_fill = true;
    visuals.selection.bg_fill = palette.accent;
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);

    visuals.widgets.noninteractive.bg_fill = palette.card_bg;
    visuals.widgets.noninteractive.weak_bg_fill = disabled_bg;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, palette.card_border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, palette.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = control_bg;
    visuals.widgets.inactive.weak_bg_fill = palette.card_header_bg;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, button_border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, palette.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = palette.hover_bg;
    visuals.widgets.hovered.weak_bg_fill = palette.hover_bg;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, palette.accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, palette.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

    visuals.widgets.active.bg_fill = palette.selected_bg;
    visuals.widgets.active.weak_bg_fill = palette.selected_bg;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, palette.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);

    visuals.widgets.open.bg_fill = palette.hover_bg;
    visuals.widgets.open.weak_bg_fill = palette.hover_bg;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, palette.accent);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, palette.text_primary);
    visuals.widgets.open.corner_radius = CornerRadius::same(6);

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(20.0_f32, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Body,
        FontId::new(13.5_f32, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(13.0_f32, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(12.5_f32, FontFamily::Monospace),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.5_f32, FontFamily::Proportional),
    );
    style.spacing.item_spacing = Vec2::new(8.0_f32, 6.0_f32);
    style.spacing.button_padding = Vec2::new(10.0_f32, 5.0_f32);
    style.interaction.tooltip_delay = 0.25;

    ctx.set_style_of(Theme::Dark, style.clone());
    ctx.set_style_of(Theme::Light, style.clone());
    ctx.set_style(style);

    palette
}

/// Attaches a structured hover tooltip showing what a control does and how to use it.
pub fn with_usage_tip(resp: Response, summary: &str, usage: &str) -> Response {
    if summary.is_empty() && usage.is_empty() {
        return resp;
    }
    let show_help = |ui: &mut Ui| {
        ui.set_max_width(320.0);
        if !summary.is_empty() {
            ui.label(egui::RichText::new(summary).color(ui.visuals().text_color()));
        }
        if !usage.is_empty() {
            if !summary.is_empty() {
                ui.add_space(2.0);
            }
            ui.label(
                egui::RichText::new(format!("Usage: {usage}"))
                    .size(11.5)
                    .weak(),
            );
        }
    };
    if resp.enabled() {
        resp.on_hover_ui(show_help)
    } else {
        resp.on_disabled_hover_ui(show_help)
    }
}

/// Renders a crisp modern rounded accent-filled checkbox matching Windows 11 styling.
pub fn styled_checkbox(
    ui: &mut Ui,
    palette: &AppPalette,
    checked: &mut bool,
    label: &str,
) -> Response {
    let box_size = 17.0_f32;
    let has_label = !label.is_empty();
    let label_galley = if has_label {
        Some(ui.painter().layout_no_wrap(
            label.to_string(),
            FontId::proportional(13.0_f32),
            palette.text_primary,
        ))
    } else {
        None
    };
    let total_w = match &label_galley {
        Some(g) => box_size + 8.0_f32 + g.size().x + 4.0_f32,
        None => box_size,
    };
    let height = ui.spacing().interact_size.y.max(22.0_f32);
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(total_w, height), Sense::click());

    if resp.clicked() {
        *checked = !*checked;
        resp.mark_changed();
    }

    if ui.is_rect_visible(rect) {
        let box_rect = Rect::from_min_size(
            Pos2::new(rect.min.x, rect.center().y - box_size * 0.5_f32),
            Vec2::splat(box_size),
        );
        let hovered = resp.hovered();
        let painter = ui.painter();

        if *checked {
            let fill = if hovered {
                Color32::from_rgb(
                    palette.accent.r().saturating_add(14),
                    palette.accent.g().saturating_add(14),
                    palette.accent.b().saturating_add(14),
                )
            } else {
                palette.accent
            };
            painter.rect_filled(box_rect, CornerRadius::same(4), fill);
            painter.rect_stroke(
                box_rect,
                CornerRadius::same(4),
                Stroke::new(1.0_f32, fill),
                StrokeKind::Inside,
            );
            // Crisp bold white checkmark
            let c = box_rect.center();
            let p1 = Pos2::new(c.x - 4.2_f32, c.y + 0.2_f32);
            let p2 = Pos2::new(c.x - 1.1_f32, c.y + 3.4_f32);
            let p3 = Pos2::new(c.x + 4.5_f32, c.y - 3.2_f32);
            let check_stroke = Stroke::new(2.0_f32, Color32::WHITE);
            painter.line_segment([p1, p2], check_stroke);
            painter.line_segment([p2, p3], check_stroke);
        } else {
            let fill = if hovered {
                palette.hover_bg
            } else {
                palette.input_bg
            };
            let border = if hovered {
                palette.accent
            } else {
                palette.card_border
            };
            painter.rect_filled(box_rect, CornerRadius::same(4), fill);
            painter.rect_stroke(
                box_rect,
                CornerRadius::same(4),
                Stroke::new(1.4_f32, border),
                StrokeKind::Inside,
            );
        }

        if let Some(galley) = label_galley {
            let text_pos = Pos2::new(
                box_rect.max.x + 8.0_f32,
                rect.center().y - galley.size().y * 0.5_f32,
            );
            painter.galley(text_pos, galley, palette.text_primary);
        }
    }

    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_theme_updates_all_widget_states_and_slots() {
        let ctx = egui::Context::default();

        let dark_palette = apply_theme(&ctx, ThemeMode::Dark);
        let dark_style = ctx.style();
        assert!(dark_style.visuals.dark_mode);
        assert_eq!(dark_style.visuals.window_fill, dark_palette.card_bg);
        assert_eq!(
            dark_style.visuals.widgets.inactive.weak_bg_fill,
            dark_palette.card_header_bg
        );
        assert_eq!(
            dark_style.visuals.widgets.noninteractive.weak_bg_fill,
            mix(dark_palette.window_bg, dark_palette.card_bg, 0.55)
        );
        assert_eq!(dark_style.visuals.widgets.open.bg_fill, dark_palette.hover_bg);
        assert!(ctx.style_of(Theme::Dark).visuals.dark_mode);
        assert!(ctx.style_of(Theme::Light).visuals.dark_mode);

        let light_palette = apply_theme(&ctx, ThemeMode::Light);
        let light_style = ctx.style();
        assert!(!light_style.visuals.dark_mode);
        assert_eq!(light_style.visuals.window_fill, light_palette.card_bg);
        assert_eq!(
            light_style.visuals.widgets.inactive.weak_bg_fill,
            light_palette.card_header_bg
        );
        assert_eq!(
            light_style.visuals.widgets.noninteractive.weak_bg_fill,
            mix(light_palette.window_bg, light_palette.card_bg, 0.55)
        );
        assert_eq!(light_style.visuals.widgets.open.bg_fill, light_palette.hover_bg);
        assert!(!ctx.style_of(Theme::Dark).visuals.dark_mode);
        assert!(!ctx.style_of(Theme::Light).visuals.dark_mode);
    }

    #[test]
    fn every_preset_uses_its_documented_palette() {
        use ThemePreset::*;
        let expected = [
            (Graphite, 0x18191d, 0x1c1e24, 0x1e1f24, 0x25262c, 0x2b2d35, 0x404552, 0x30333d, 0x2f7cf6, 0xebedf3, 0xa0a6b4, [0x5b9bff, 0x6b7280, 0x3fb27f, 0xe5484d, 0xf5a623]),
            (Abyss, 0x0a1120, 0x0d1628, 0x0e1930, 0x13213c, 0x182948, 0x253a63, 0x1b2c4d, 0x8b9cff, 0xe2e8fa, 0x93a1c4, [0x8b9cff, 0x4e5f85, 0x4ec9b0, 0xf07178, 0xffb454]),
            (Ember, 0x191411, 0x1f1814, 0x231b16, 0x2a201a, 0x33271f, 0x4a382c, 0x3a2b21, 0xf97316, 0xf4ebe2, 0xb8a493, [0x6fa8dc, 0x7a6a5c, 0x9ece6a, 0xf7768e, 0xff9e64]),
            (Void, 0x000000, 0x050607, 0x07090b, 0x0c1013, 0x111619, 0x1e272c, 0x151c20, 0x2dd4bf, 0xe6f1f1, 0x8fa3a6, [0x5eead4, 0x3f4b4f, 0x34d399, 0xfb7185, 0xfbbf24]),
            (Fjord, 0x1a2330, 0x1e2938, 0x212d3e, 0x273549, 0x2e3e55, 0x405472, 0x32445c, 0x7dd3fc, 0xe8f1fa, 0xa3b5cc, [0x7dd3fc, 0x5a6e88, 0x6ee7b7, 0xfda4af, 0xfcd34d]),
            (Moss, 0x101812, 0x131d16, 0x16211a, 0x1b2a20, 0x213327, 0x31493a, 0x263a2d, 0x8fbf6f, 0xe6f0e4, 0x9fb5a2, [0x7fb4c9, 0x5c7362, 0x98c379, 0xe06c75, 0xd19a66]),
            (Paper, 0xf3ede0, 0xf8f3e8, 0xece3d2, 0xfbf8f0, 0xf2eadb, 0xd8c9b0, 0xe9dfcc, 0xb45309, 0x3a2e37, 0x7a6a58, [0x4a6fa5, 0xa89880, 0x5c8a4a, 0xc0504d, 0xc2703d]),
            (Snow, 0xeef2f8, 0xf7f9fc, 0xe6ecf5, 0xffffff, 0xf1f5fb, 0xc9d5e6, 0xdfe7f3, 0x2563eb, 0x0f172a, 0x5a6b85, [0x3b82f6, 0x9aa9bf, 0x22a06b, 0xe5484d, 0xf59e0b]),
        ];
        assert_eq!(ThemePreset::ALL.len(), expected.len());
        for (preset, window, header, sidebar, card, card_header, border, hover, accent, text, secondary, syntax) in expected {
            let p = AppPalette::for_preset(preset);
            assert_eq!(p.preset, preset, "{preset:?}");
            assert_eq!(p.window_bg, rgb(window), "{preset:?} window");
            assert_eq!(p.header_bg, rgb(header), "{preset:?} header");
            assert_eq!(p.sidebar_bg, rgb(sidebar), "{preset:?} sidebar");
            assert_eq!(p.card_bg, rgb(card), "{preset:?} card");
            assert_eq!(p.card_header_bg, rgb(card_header), "{preset:?} card header");
            assert_eq!(p.card_border, rgb(border), "{preset:?} border");
            assert_eq!(p.hover_bg, rgb(hover), "{preset:?} hover");
            assert_eq!(p.accent, rgb(accent), "{preset:?} accent");
            assert_eq!(p.text_primary, rgb(text), "{preset:?} text");
            assert_eq!(p.text_secondary, rgb(secondary), "{preset:?} secondary");
            assert_eq!(p.syntax, syntax.map(rgb), "{preset:?} syntax");
            assert_eq!(p.mode, preset.mode(), "{preset:?} mode");
            assert_eq!(preset.label().is_empty(), false);
            assert_eq!(preset.tagline().is_empty(), false);
        }
        assert_eq!(ThemePreset::from_mode(ThemeMode::Dark), ThemePreset::Graphite);
        assert_eq!(ThemePreset::from_mode(ThemeMode::Light), ThemePreset::Snow);
        assert!(ThemePreset::Paper.mode() == ThemeMode::Light && ThemePreset::Snow.mode() == ThemeMode::Light);
        assert!(ThemePreset::Void.mode() == ThemeMode::Dark);
    }

    #[test]
    fn custom_colors_override_the_selected_preset() {
        let custom = CustomThemeColors {
            enabled: true,
            accent: [255, 0, 128],
            ..CustomThemeColors::default()
        };
        let p = AppPalette::for_preset_with_custom(ThemePreset::Paper, Some(&custom));
        assert_eq!(p.accent, Color32::from_rgb(255, 0, 128));
        assert_eq!(p.selected_bg, p.accent);
        assert_eq!(p.preset, ThemePreset::Paper);
        // Default custom colors override the preset's card color while custom mode is enabled.
        assert_eq!(p.card_bg, Color32::from_rgb(37, 38, 44));
        let disabled = CustomThemeColors {
            enabled: false,
            ..custom
        };
        assert_eq!(
            AppPalette::for_preset_with_custom(ThemePreset::Paper, Some(&disabled)).card_bg,
            rgb(0xfbf8f0)
        );
    }
}
