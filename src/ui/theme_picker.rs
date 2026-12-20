use crate::config::ThemePreset;
use crate::ui::icons::{paint_theme_icon, paint_theme_mode_badge, ThemeIcon};
use crate::ui::theme::{mix, AppPalette};
use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Margin, Order, Pos2, Rect, Response, RichText, Sense,
    Shadow, Stroke, StrokeKind, Ui, Vec2,
};

/// Width of one theme card in the picker grid.
pub const CARD_WIDTH: f32 = 176.0;
/// Height of one theme card in the picker grid.
pub const CARD_HEIGHT: f32 = 168.0;
/// Horizontal and vertical gap between cards.
pub const CARD_GAP: f32 = 8.0;
const PREVIEW_HEIGHT: f32 = 58.0;

/// Outcome of rendering the titlebar theme popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemePopupAction {
    /// Popup stays open and nothing was chosen.
    None,
    /// User picked a preset; apply it and close the popup.
    Selected(ThemePreset),
    /// User pressed Escape or clicked outside; close the popup.
    Dismissed,
}

/// Paints a miniature app mock (titlebar, sidebar strip, card and syntax-colored code bars)
/// using the theme's own palette.
pub fn paint_theme_preview(painter: &egui::Painter, rect: Rect, theme: &AppPalette) {
    let radius = CornerRadius::same(5);
    painter.rect_filled(rect, radius, theme.window_bg);
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0_f32, theme.card_border),
        StrokeKind::Inside,
    );

    let inner = rect.shrink(1.0);
    let header_h = 11.0_f32;
    let sidebar_w = 24.0_f32;
    let header_rect = Rect::from_min_size(
        inner.min,
        Vec2::new(inner.width(), header_h),
    );
    // Titlebar strip with rounded top corners.
    painter.rect_filled(
        header_rect,
        CornerRadius {
            nw: 4,
            ne: 4,
            sw: 0,
            se: 0,
        },
        theme.header_bg,
    );
    // Emblem dot + title hint on the left.
    painter.circle_filled(
        Pos2::new(header_rect.left() + 6.5, header_rect.center().y),
        1.7_f32,
        theme.accent,
    );
    painter.rect_filled(
        Rect::from_min_size(
            Pos2::new(header_rect.left() + 11.5, header_rect.center().y - 1.2),
            Vec2::new(22.0, 2.4),
        ),
        CornerRadius::same(1),
        theme.text_secondary,
    );
    // Window controls on the right.
    for (idx, color) in [theme.text_secondary, theme.text_secondary, theme.text_secondary]
        .iter()
        .enumerate()
    {
        painter.circle_filled(
            Pos2::new(
                header_rect.right() - 6.0 - idx as f32 * 5.5,
                header_rect.center().y,
            ),
            1.15_f32,
            *color,
        );
    }

    // Sidebar strip.
    let sidebar_rect = Rect::from_min_max(
        Pos2::new(inner.left(), header_rect.bottom()),
        Pos2::new(inner.left() + sidebar_w, inner.bottom()),
    );
    painter.rect_filled(
        sidebar_rect,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: 4,
            se: 0,
        },
        theme.sidebar_bg,
    );
    for (idx, frac) in [0.78_f32, 0.56, 0.68].iter().enumerate() {
        let y = sidebar_rect.top() + 7.0 + idx as f32 * 6.5;
        let color = if idx == 0 { theme.accent } else { theme.text_secondary };
        painter.rect_filled(
            Rect::from_min_size(
                Pos2::new(sidebar_rect.left() + 5.0, y),
                Vec2::new((sidebar_w - 10.0) * *frac, 2.4),
            ),
            CornerRadius::same(1),
            color,
        );
    }

    // Main content card.
    let content = Rect::from_min_max(
        Pos2::new(sidebar_rect.right(), header_rect.bottom()),
        inner.max,
    );
    let card = content.shrink2(Vec2::new(5.0, 4.0));
    painter.rect_filled(card, CornerRadius::same(3), theme.card_bg);
    let card_header = Rect::from_min_size(card.min, Vec2::new(card.width(), 5.0));
    painter.rect_filled(
        card_header,
        CornerRadius {
            nw: 3,
            ne: 3,
            sw: 0,
            se: 0,
        },
        theme.card_header_bg,
    );

    // Five syntax-colored code bars.
    let widths = [0.62_f32, 0.44, 0.80, 0.36, 0.58];
    let bar_x = card.left() + 5.0;
    let bar_w = (card.width() - 10.0).max(8.0);
    let mut y = card_header.bottom() + 4.5;
    for (idx, frac) in widths.iter().enumerate() {
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(bar_x, y), Vec2::new(bar_w * frac, 2.5)),
            CornerRadius::same(1),
            theme.syntax[idx % theme.syntax.len()],
        );
        y += 6.4;
    }
}

/// Renders one theme card: icon, mini app preview, name with dark/light badge, and tagline.
pub fn theme_card(
    ui: &mut Ui,
    palette: &AppPalette,
    preset: ThemePreset,
    active: bool,
    width: f32,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, CARD_HEIGHT), Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            true,
            format!("{} theme — {}", preset.label(), preset.tagline()),
        )
    });
    let hovered = resp.hovered();
    let theme = AppPalette::for_preset(preset);
    let painter = ui.painter();

    let fill = if active {
        mix(palette.card_bg, theme.accent, 0.10)
    } else if hovered {
        palette.hover_bg
    } else {
        palette.card_header_bg
    };
    let border = if active {
        palette.accent
    } else if hovered {
        mix(palette.card_border, palette.text_secondary, 0.45)
    } else {
        palette.card_border
    };
    let border_width = if active { 1.8_f32 } else { 1.0_f32 };
    painter.rect_filled(rect, CornerRadius::same(8), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(border_width, border),
        StrokeKind::Inside,
    );

    // 1. Dedicated per-theme icon.
    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 10.0, rect.top() + 9.0),
        Vec2::splat(16.0),
    );
    paint_theme_icon(
        painter,
        icon_rect,
        ThemeIcon::for_preset(preset),
        theme.accent,
        mix(theme.accent, palette.text_primary, 0.35),
    );

    // Active badge in the top-right corner.
    if active {
        let galley = painter.layout_no_wrap(
            "Active".to_owned(),
            FontId::proportional(9.5_f32),
            Color32::WHITE,
        );
        let pill = Rect::from_min_size(
            Pos2::new(
                rect.right() - 10.0 - galley.size().x - 10.0,
                rect.top() + 8.0,
            ),
            Vec2::new(galley.size().x + 10.0, 15.0),
        );
        painter.rect_filled(pill, CornerRadius::same(7), palette.accent);
        painter.galley(
            Pos2::new(
                pill.left() + 5.0,
                pill.center().y - galley.size().y * 0.5,
            ),
            galley,
            Color32::WHITE,
        );
    }

    // 2. Mini app preview using the theme's own colors.
    let preview_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 10.0, rect.top() + 31.0),
        Pos2::new(rect.right() - 10.0, rect.top() + 31.0 + PREVIEW_HEIGHT),
    );
    paint_theme_preview(painter, preview_rect, &theme);

    // 3. Theme name with a tiny dark/light sun-or-moon badge beside it.
    let name_pos = Pos2::new(rect.left() + 10.0, preview_rect.bottom() + 8.0);
    let name_galley = painter.layout_no_wrap(
        preset.label().to_owned(),
        FontId::proportional(13.0_f32),
        palette.text_primary,
    );
    let name_size = name_galley.size();
    painter.galley(name_pos, name_galley, palette.text_primary);
    paint_theme_mode_badge(
        painter,
        Pos2::new(name_pos.x + name_size.x + 8.5, name_pos.y + name_size.y * 0.5),
        5.0_f32,
        preset.is_dark(),
        palette.text_secondary,
        fill,
    );

    // 4. Tagline.
    let tagline_galley = painter.layout(
        preset.tagline().to_owned(),
        FontId::proportional(10.5_f32),
        palette.text_secondary,
        width - 20.0,
    );
    painter.galley(
        Pos2::new(rect.left() + 10.0, name_pos.y + name_size.y + 3.0),
        tagline_galley,
        palette.text_secondary,
    );

    resp
}

/// Renders the eight theme cards in a `columns`-wide grid and returns the clicked preset.
pub fn render_theme_grid(
    ui: &mut Ui,
    palette: &AppPalette,
    active: ThemePreset,
    columns: usize,
    card_width: f32,
) -> Option<ThemePreset> {
    let mut chosen = None;
    let columns = columns.max(1);
    for row in ThemePreset::all().chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = CARD_GAP;
            ui.spacing_mut().item_spacing.y = 0.0;
            for &preset in row {
                let resp = theme_card(ui, palette, preset, preset == active, card_width);
                if resp.clicked() {
                    chosen = Some(preset);
                }
            }
        });
        ui.add_space(CARD_GAP);
    }
    chosen
}

/// Renders the same eight-card theme grid used by the titlebar picker inside Settings.
pub fn render_theme_gallery(
    ui: &mut Ui,
    palette: &AppPalette,
    active: ThemePreset,
) -> Option<ThemePreset> {
    let available = ui.available_width().max(CARD_WIDTH);
    let columns = (((available + CARD_GAP) / (CARD_WIDTH + CARD_GAP)).floor() as usize).clamp(1, 4);
    render_theme_grid(ui, palette, active, columns, CARD_WIDTH)
}

/// Shows the titlebar theme dropdown anchored just below `anchor`, right-aligned to it.
pub fn show_theme_popup(
    ctx: &egui::Context,
    palette: &AppPalette,
    anchor: Rect,
    active: ThemePreset,
) -> ThemePopupAction {
    let mut chosen = None;
    let content_width = CARD_WIDTH * 2.0 + CARD_GAP;
    let popup = egui::Area::new(Id::new("rustyshare_theme_picker_popup"))
        .order(Order::Foreground)
        .pivot(Align2::RIGHT_TOP)
        .fixed_pos(Pos2::new(anchor.right(), anchor.bottom() + 6.0))
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(palette.card_bg)
                .stroke(Stroke::new(1.0_f32, palette.card_border))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(10))
                .shadow(Shadow {
                    offset: [0, 6],
                    blur: 18,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(
                        0,
                        0,
                        0,
                        if palette.mode == crate::config::ThemeMode::Dark {
                            140
                        } else {
                            50
                        },
                    ),
                })
                .show(ui, |ui| {
                    ui.set_min_width(content_width);
                    ui.set_max_width(content_width);
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Choose Theme")
                                .size(13.5_f32)
                                .strong()
                                .color(palette.text_primary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new("Applies instantly")
                                    .size(10.5_f32)
                                    .color(palette.text_secondary),
                            );
                        });
                    });
                    chosen = render_theme_grid(ui, palette, active, 2, CARD_WIDTH);
                });
        });
    if let Some(preset) = chosen {
        return ThemePopupAction::Selected(preset);
    }
    let popup_rect = popup.response.rect;
    let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let clicked_outside = ctx.input(|i| {
        i.pointer.any_click()
            && i.pointer
                .interact_pos()
                .map(|pos| !popup_rect.contains(pos) && !anchor.expand(4.0).contains(pos))
                .unwrap_or(false)
    });
    if escape || clicked_outside {
        ThemePopupAction::Dismissed
    } else {
        ThemePopupAction::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ThemePreset;

    fn input_with(events: Vec<egui::Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 780.0))),
            events,
            ..Default::default()
        }
    }

    #[test]
    fn every_preset_has_a_distinct_theme_icon() {
        let icons: Vec<ThemeIcon> = ThemePreset::all()
            .iter()
            .map(|&preset| ThemeIcon::for_preset(preset))
            .collect();
        assert_eq!(icons.len(), 8);
        for (i, icon) in icons.iter().enumerate() {
            for (j, other) in icons.iter().enumerate() {
                if i != j {
                    assert_ne!(icon, other, "presets {i} and {j} share an icon");
                }
            }
        }
    }

    #[test]
    fn clicking_a_theme_card_reports_its_preset() {
        let ctx = egui::Context::default();
        let palette = AppPalette::for_preset(ThemePreset::Graphite);
        let mut rect = Rect::NOTHING;
        let mut chosen = None;
        let frame = |ctx: &egui::Context,
                     events: Vec<egui::Event>,
                     rect: &mut Rect,
                     chosen: &mut Option<ThemePreset>| {
            let _ = ctx.run(input_with(events), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let resp = theme_card(ui, &palette, ThemePreset::Paper, false, CARD_WIDTH);
                    *rect = resp.rect;
                    if resp.clicked() {
                        *chosen = Some(ThemePreset::Paper);
                    }
                });
            });
        };
        frame(&ctx, Vec::new(), &mut rect, &mut chosen);
        let center = rect.center();
        frame(
            &ctx,
            vec![
                egui::Event::PointerMoved(center),
                egui::Event::PointerButton {
                    pos: center,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::default(),
                },
            ],
            &mut rect,
            &mut chosen,
        );
        frame(
            &ctx,
            vec![egui::Event::PointerButton {
                pos: center,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::default(),
            }],
            &mut rect,
            &mut chosen,
        );
        assert_eq!(chosen, Some(ThemePreset::Paper));
    }

    #[test]
    fn popup_renders_and_closes_on_escape() {
        let ctx = egui::Context::default();
        let palette = AppPalette::for_preset(ThemePreset::Graphite);
        let anchor = Rect::from_min_size(Pos2::new(1100.0, 6.0), Vec2::new(30.0, 26.0));
        // Warm-up frame lays out fonts and the popup area.
        let _ = ctx.run(input_with(Vec::new()), |ctx| {
            let action = show_theme_popup(ctx, &palette, anchor, ThemePreset::Graphite);
            assert_eq!(action, ThemePopupAction::None);
        });
        let mut output = None;
        let _ = ctx.run(
            input_with(vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::default(),
            }]),
            |ctx| {
                output = Some(show_theme_popup(ctx, &palette, anchor, ThemePreset::Graphite));
            },
        );
        assert_eq!(output, Some(ThemePopupAction::Dismissed));
    }

    fn pointer_click(pos: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        }
    }

    #[test]
    fn clicking_outside_the_popup_dismisses_it() {
        let ctx = egui::Context::default();
        let palette = AppPalette::for_preset(ThemePreset::Graphite);
        let anchor = Rect::from_min_size(Pos2::new(1100.0, 6.0), Vec2::new(30.0, 26.0));
        let _ = ctx.run(input_with(Vec::new()), |ctx| {
            let _ = show_theme_popup(ctx, &palette, anchor, ThemePreset::Graphite);
        });
        let far = Pos2::new(10.0, 760.0);
        let _ = ctx.run(input_with(vec![egui::Event::PointerMoved(far)]), |ctx| {
            let _ = show_theme_popup(ctx, &palette, anchor, ThemePreset::Graphite);
        });
        let mut output = None;
        let _ = ctx.run(
            input_with(vec![
                pointer_click(far, true),
                pointer_click(far, false),
            ]),
            |ctx| {
                output = Some(show_theme_popup(ctx, &palette, anchor, ThemePreset::Graphite));
            },
        );
        assert_eq!(output, Some(ThemePopupAction::Dismissed));
    }

    #[test]
    fn clicking_paper_card_in_popup_selects_paper() {
        let ctx = egui::Context::default();
        let palette = AppPalette::for_preset(ThemePreset::Graphite);
        let anchor = Rect::from_min_size(Pos2::new(1100.0, 6.0), Vec2::new(30.0, 26.0));
        let _ = ctx.run(input_with(Vec::new()), |ctx| {
            let _ = show_theme_popup(ctx, &palette, anchor, ThemePreset::Graphite);
        });
        let popup_rect = ctx.memory(|m| m.area_rect(Id::new("rustyshare_theme_picker_popup")))
            .expect("theme popup area laid out");
        // Paper is the first card of the fourth (last) row in the 2-column grid.
        let paper_center = Pos2::new(
            popup_rect.left() + 10.0 + CARD_WIDTH * 0.5,
            popup_rect.bottom() - 10.0 - CARD_GAP - CARD_HEIGHT * 0.5,
        );
        let _ = ctx.run(input_with(vec![egui::Event::PointerMoved(paper_center)]), |ctx| {
            let _ = show_theme_popup(ctx, &palette, anchor, ThemePreset::Graphite);
        });
        let mut pressed = None;
        let _ = ctx.run(input_with(vec![pointer_click(paper_center, true)]), |ctx| {
            pressed = Some(show_theme_popup(ctx, &palette, anchor, ThemePreset::Graphite));
        });
        assert_eq!(pressed, Some(ThemePopupAction::None));
        let mut released = None;
        let _ = ctx.run(input_with(vec![pointer_click(paper_center, false)]), |ctx| {
            released = Some(show_theme_popup(ctx, &palette, anchor, ThemePreset::Graphite));
        });
        assert_eq!(released, Some(ThemePopupAction::Selected(ThemePreset::Paper)));
    }
}
