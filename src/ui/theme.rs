use crate::config::{CustomThemeColors, ThemeMode};
use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect, Response,
    Sense, Shadow, Stroke, StrokeKind, TextStyle, Theme, ThemePreference, Ui, Vec2, Visuals,
};
use std::sync::Arc;

/// Semantic color palette supporting both RustyShare Dark Mode and Light Mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPalette {
    pub mode: ThemeMode,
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
}

impl AppPalette {
    /// Returns the full color palette for `ThemeMode::Dark` or `ThemeMode::Light`.
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                mode,
                window_bg: Color32::from_rgb(24, 25, 29),
                header_bg: Color32::from_rgb(28, 30, 36),
                sidebar_bg: Color32::from_rgb(30, 31, 36),
                card_bg: Color32::from_rgb(37, 38, 44),
                card_header_bg: Color32::from_rgb(43, 45, 53),
                card_border: Color32::from_rgb(64, 69, 82),
                hover_bg: Color32::from_rgb(48, 51, 61),
                selected_bg: Color32::from_rgb(47, 124, 246),
                text_primary: Color32::from_rgb(235, 237, 243),
                text_secondary: Color32::from_rgb(160, 166, 180),
                accent: Color32::from_rgb(47, 124, 246),
                danger: Color32::from_rgb(229, 72, 77),
                success: Color32::from_rgb(48, 164, 108),
                warning: Color32::from_rgb(245, 166, 35),
                toolbar_bg: Color32::from_rgba_unmultiplied(28, 30, 36, 245),
                toolbar_border: Color32::from_rgb(66, 70, 84),
                input_bg: Color32::from_rgb(22, 23, 28),
            },
            ThemeMode::Light => Self {
                mode,
                window_bg: Color32::from_rgb(243, 244, 246),
                header_bg: Color32::from_rgb(255, 255, 255),
                sidebar_bg: Color32::from_rgb(233, 236, 241),
                card_bg: Color32::from_rgb(255, 255, 255),
                card_header_bg: Color32::from_rgb(240, 242, 246),
                card_border: Color32::from_rgb(186, 193, 204),
                hover_bg: Color32::from_rgb(224, 230, 240),
                selected_bg: Color32::from_rgb(37, 99, 235),
                text_primary: Color32::from_rgb(17, 24, 39),
                text_secondary: Color32::from_rgb(75, 85, 99),
                accent: Color32::from_rgb(37, 99, 235),
                danger: Color32::from_rgb(220, 38, 38),
                success: Color32::from_rgb(22, 163, 74),
                warning: Color32::from_rgb(217, 119, 6),
                toolbar_bg: Color32::from_rgba_unmultiplied(250, 251, 253, 248),
                toolbar_border: Color32::from_rgb(185, 192, 204),
                input_bg: Color32::from_rgb(255, 255, 255),
            },
        }
    }

    /// Builds a palette from `mode` with optional user-customized RGB theme colors applied.
    pub fn for_mode_with_custom(mode: ThemeMode, custom: Option<&CustomThemeColors>) -> Self {
        let mut p = Self::for_mode(mode);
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
}

/// Loads native Windows Segoe UI & Consolas/Cascadia fonts so typography is crisp and modern.
pub fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let proportional_candidates = [
        r"C:\Windows\Fonts\SegUIVar.ttf",
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ];
    for path in proportional_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("win_ui".to_string(), Arc::new(FontData::from_owned(bytes)));
            if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
                list.insert(0, "win_ui".to_string());
            }
            break;
        }
    }

    let mono_candidates = [
        r"C:\Windows\Fonts\CascadiaMono.ttf",
        r"C:\Windows\Fonts\consola.ttf",
    ];
    for path in mono_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "win_mono".to_string(),
                Arc::new(FontData::from_owned(bytes)),
            );
            if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
                list.insert(0, "win_mono".to_string());
            }
            break;
        }
    }

    ctx.set_fonts(fonts);
}

/// Applies the selected `ThemeMode` visuals & crisp typography scale and returns `AppPalette`.
pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode) -> AppPalette {
    apply_theme_with_custom(ctx, mode, None)
}

/// Applies `ThemeMode` visuals with optional custom ShareX theme overrides and returns `AppPalette`.
pub fn apply_theme_with_custom(
    ctx: &egui::Context,
    mode: ThemeMode,
    custom: Option<&CustomThemeColors>,
) -> AppPalette {
    let preference = match mode {
        ThemeMode::Dark => ThemePreference::Dark,
        ThemeMode::Light => ThemePreference::Light,
    };
    ctx.set_theme(preference);

    let palette = AppPalette::for_mode_with_custom(mode, custom);
    let mut visuals = match mode {
        ThemeMode::Dark => Visuals::dark(),
        ThemeMode::Light => Visuals::light(),
    };
    let is_dark = mode == ThemeMode::Dark;
    let button_border = if is_dark {
        Color32::from_rgb(86, 94, 112)
    } else {
        Color32::from_rgb(156, 166, 182)
    };
    let control_bg = if is_dark {
        Color32::from_rgb(46, 49, 59)
    } else {
        Color32::from_rgb(236, 239, 245)
    };
    let disabled_bg = if is_dark {
        Color32::from_rgb(33, 35, 42)
    } else {
        Color32::from_rgb(245, 246, 249)
    };
    let stripe_bg = if is_dark {
        Color32::from_rgb(32, 34, 40)
    } else {
        Color32::from_rgb(246, 248, 251)
    };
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
    resp.on_hover_ui(|ui| {
        ui.set_max_width(320.0);
        ui.label(egui::RichText::new(summary).strong());
        if !usage.is_empty() {
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(format!("Usage: {usage}"))
                    .size(11.5)
                    .weak(),
            );
        }
    })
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
            Color32::from_rgb(33, 35, 42)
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
            Color32::from_rgb(245, 246, 249)
        );
        assert_eq!(light_style.visuals.widgets.open.bg_fill, light_palette.hover_bg);
        assert!(!ctx.style_of(Theme::Dark).visuals.dark_mode);
        assert!(!ctx.style_of(Theme::Light).visuals.dark_mode);
    }
}