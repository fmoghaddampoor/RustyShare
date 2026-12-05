use crate::config::{AppSettings, HotkeyAction};
use crate::hotkeys::HotkeyManager;
use crate::ui::theme::{with_usage_tip, AppPalette};
use egui::{Color32, CornerRadius, Pos2, RichText, Stroke, Ui, Vec2};

/// Events emitted by the ShareX 22.5-style Shortcuts-on-Load Home card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeViewEvent {
    TriggerAction(HotkeyAction),
    OpenHotkeySettings,
    OpenHistory,
}

/// Renders the centered ShareX-style hotkeys card shown on startup when viewing Home.
pub fn render_home_shortcuts_card(
    ui: &mut Ui,
    palette: &AppPalette,
    settings: &AppSettings,
    hotkey_mgr: Option<&HotkeyManager>,
    history_count: usize,
) -> Option<HomeViewEvent> {
    let mut event: Option<HomeViewEvent> = None;

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let avail_h = ui.available_height();
            let top_pad = ((avail_h - 620.0) * 0.35).max(12.0);
            ui.add_space(top_pad);

            ui.vertical_centered(|ui| {
                let card_w = (ui.available_width() - 64.0).clamp(520.0, 900.0);
                let frame = egui::Frame::new()
                    .fill(palette.card_bg)
                    .stroke(Stroke::new(1.0_f32, palette.card_border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(28, 18));

                frame.show(ui, |ui| {
                    ui.set_width(card_w);

                    ui.vertical_centered(|ui| {
                        let title_galley = egui::WidgetText::from(
                            RichText::new("RustyShare hotkeys")
                                .size(20.0)
                                .strong()
                                .color(palette.text_primary),
                        )
                        .into_galley(
                            ui,
                            Some(egui::TextWrapMode::Extend),
                            f32::INFINITY,
                            egui::TextStyle::Body,
                        );
                        let icon_w = 24.0;
                        let icon_h = 16.0;
                        let gap = 8.0;
                        let row_w = icon_w + gap + title_galley.size().x;
                        let row_h = title_galley.size().y.max(icon_h);
                        let (row_rect, _) = ui.allocate_exact_size(
                            Vec2::new(row_w, row_h),
                            egui::Sense::hover(),
                        );
                        let kb_rect = egui::Rect::from_center_size(
                            Pos2::new(row_rect.min.x + icon_w * 0.5, row_rect.center().y + 1.0),
                            Vec2::new(icon_w, icon_h),
                        );
                        paint_keyboard_glyph(ui.painter(), kb_rect, palette.accent);
                        let text_pos = Pos2::new(
                            row_rect.min.x + icon_w + gap,
                            row_rect.center().y - title_galley.size().y * 0.5,
                        );
                        ui.painter().galley(text_pos, title_galley, palette.text_primary);
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Use a hotkey to capture or record. Your results will appear in History as thumbnails.")
                                .size(13.0)
                                .color(palette.text_secondary),
                        );
                    });

                    ui.add_space(12.0);

                    for (idx, &action) in HotkeyAction::all().iter().enumerate() {
                        if idx > 0 {
                            ui.separator();
                        }
                        let binding = settings.hotkeys.get(action);
                        let status = hotkey_mgr.and_then(|m| m.status(action));
                        let (icon_color, tooltip) = match status {
                            Some(Ok(())) => (palette.accent, "Active global hotkey — click row to run"),
                            Some(Err(msg)) if msg == "Disabled" => {
                                (palette.text_secondary, "Disabled — click to run action")
                            }
                            Some(Err(_)) => (palette.warning, "OS hotkey conflict — click to run action"),
                            None => (palette.accent, "Click to run action"),
                        };

                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            let (check_rect, _) = ui.allocate_exact_size(
                                Vec2::new(22.0, 24.0),
                                egui::Sense::hover(),
                            );
                            paint_check_circle(ui.painter(), check_rect.center(), 8.5, icon_color);

                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(binding.display_string())
                                    .monospace()
                                    .size(13.5)
                                    .color(palette.text_primary),
                            );

                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let shortcut_disp = binding.display_string();
                                let action_btn = egui::Button::new(
                                    RichText::new(action.label())
                                        .size(13.0)
                                        .color(palette.text_primary),
                                )
                                .fill(palette.card_header_bg)
                                .stroke(Stroke::new(1.0_f32, palette.card_border))
                                .min_size(Vec2::new(260.0, 24.0));
                                if with_usage_tip(
                                    ui.add(action_btn),
                                    action.description(),
                                    &format!("{tooltip}. Global shortcut: {shortcut_disp}."),
                                )
                                .clicked()
                                {
                                    event = Some(HomeViewEvent::TriggerAction(action));
                                }
                            });
                        });
                        ui.add_space(2.0);
                    }

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        if with_usage_tip(
                            ui.button("Hotkey settings..."),
                            "Configure Global Hotkeys & Task Overrides",
                            "Customize key bindings or assign per-hotkey after-capture rules & scripts.",
                        )
                        .clicked()
                        {
                            event = Some(HomeViewEvent::OpenHotkeySettings);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let hist_label = if history_count == 0 {
                                "View History".to_string()
                            } else {
                                format!("View History ({history_count})")
                            };
                            if with_usage_tip(
                                ui.add(
                                    egui::Button::new(
                                        RichText::new(hist_label).color(Color32::WHITE),
                                    )
                                    .fill(palette.accent),
                                ),
                                "Browse Capture History",
                                "View, edit, search, pin, combine, upload, or drag captures out.",
                            )
                            .clicked()
                            {
                                event = Some(HomeViewEvent::OpenHistory);
                            }
                        });
                    });
                });
            });
        });

    event
}

fn paint_check_circle(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    painter.circle_stroke(center, radius, Stroke::new(1.5_f32, color));
    let p1 = Pos2::new(center.x - radius * 0.42, center.y + radius * 0.05);
    let p2 = Pos2::new(center.x - radius * 0.1, center.y + radius * 0.38);
    let p3 = Pos2::new(center.x + radius * 0.46, center.y - radius * 0.34);
    painter.line_segment([p1, p2], Stroke::new(1.6_f32, color));
    painter.line_segment([p2, p3], Stroke::new(1.6_f32, color));
}

fn paint_keyboard_glyph(painter: &egui::Painter, rect: egui::Rect, color: Color32) {
    painter.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(1.5_f32, color),
        egui::StrokeKind::Inside,
    );
    let top_y = rect.min.y + 4.5;
    let mid_y = rect.min.y + 8.0;
    let bot_y = rect.max.y - 3.8;
    for i in 0..4 {
        let kx = rect.min.x + 4.0 + (i as f32) * 4.5;
        painter.line_segment([Pos2::new(kx, top_y), Pos2::new(kx + 2.5, top_y)], Stroke::new(1.4_f32, color));
        painter.line_segment([Pos2::new(kx, mid_y), Pos2::new(kx + 2.5, mid_y)], Stroke::new(1.4_f32, color));
    }
    painter.line_segment(
        [Pos2::new(rect.min.x + 6.5, bot_y), Pos2::new(rect.max.x - 6.5, bot_y)],
        Stroke::new(1.6_f32, color),
    );
}