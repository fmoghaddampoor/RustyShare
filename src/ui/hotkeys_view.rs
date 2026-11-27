use crate::config::{
    egui_key_to_binding_name, AppSettings, HotkeyAction, HotkeyBinding, HotkeySettings,
};
use crate::hotkeys::HotkeyManager;
use crate::ui::theme::{styled_checkbox, AppPalette};
use egui::{CornerRadius, RichText, Stroke, Ui};

/// Interactive ShareX-style Hotkey Settings view with live key recording and conflict detection.
pub struct HotkeysViewState {
    capturing_for: Option<HotkeyAction>,
}

impl Default for HotkeysViewState {
    fn default() -> Self {
        Self::new()
    }
}

impl HotkeysViewState {
    /// Creates a new `HotkeysViewState`.
    pub fn new() -> Self {
        Self {
            capturing_for: None,
        }
    }

    /// Returns true while waiting for the user to press a key combination.
    pub fn is_capturing(&self) -> bool {
        self.capturing_for.is_some()
    }

    /// Renders the Hotkey Settings table and returns `true` when bindings changed and should reload.
    pub fn render(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        palette: &AppPalette,
        settings: &mut AppSettings,
        hotkey_mgr: Option<&HotkeyManager>,
    ) -> bool {
        let mut changed = false;

        // Capture pressed key combination when recording a shortcut
        if let Some(target_action) = self.capturing_for {
            let (escape_pressed, mods, pressed_key) = ctx.input(|i| {
                let esc = i.key_pressed(egui::Key::Escape);
                let mut found = None;
                for event in &i.events {
                    if let egui::Event::Key {
                        key,
                        pressed: true,
                        ..
                    } = event
                    {
                        if let Some(name) = egui_key_to_binding_name(*key) {
                            found = Some(name);
                            break;
                        }
                    }
                }
                (esc, i.modifiers, found)
            });

            if escape_pressed {
                self.capturing_for = None;
            } else if let Some(key_name) = pressed_key {
                let binding = settings.hotkeys.get_mut(target_action);
                binding.enabled = true;
                binding.ctrl = mods.ctrl || mods.command;
                binding.shift = mods.shift;
                binding.alt = mods.alt;
                binding.super_key = false;
                binding.key = key_name;
                self.capturing_for = None;
                changed = true;
            }
        }

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Hotkey Settings")
                    .size(20.0)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Reset to Defaults").clicked() {
                    settings.hotkeys = HotkeySettings::default();
                    self.capturing_for = None;
                    changed = true;
                }
            });
        });
        ui.label(
            RichText::new("Click any shortcut button, then press your desired key combination (Esc to cancel).")
                .color(palette.text_secondary),
        );
        ui.add_space(10.0);

        let frame = egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(Stroke::new(1.0_f32, palette.card_border))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::same(12));

        frame.show(ui, |ui| {
            let total_w = ui.available_width();
            ui.set_width(total_w);
            let on_col_w = 40.0;
            let shortcut_col_w = 210.0;
            let status_col_w = 130.0;
            let clear_col_w = 76.0;
            let action_col_w = (total_w - on_col_w - shortcut_col_w - status_col_w - clear_col_w - 56.0).max(260.0);

            egui::ScrollArea::vertical().show(ui, |ui| {
                egui::Grid::new("hotkeys_grid")
                    .num_columns(5)
                    .spacing([14.0, 12.0])
                    .striped(true)
                    .show(ui, |ui| {
                        ui.add_sized([on_col_w, 20.0], egui::Label::new(RichText::new("On").strong().color(palette.text_secondary)));
                        ui.add_sized([action_col_w, 20.0], egui::Label::new(RichText::new("Action").strong().color(palette.text_secondary)));
                        ui.add_sized([shortcut_col_w, 20.0], egui::Label::new(RichText::new("Shortcut").strong().color(palette.text_secondary)));
                        ui.add_sized([status_col_w, 20.0], egui::Label::new(RichText::new("Status").strong().color(palette.text_secondary)));
                        ui.add_sized([clear_col_w, 20.0], egui::Label::new(""));
                        ui.end_row();

                        for &action in HotkeyAction::all() {
                            let binding = settings.hotkeys.get_mut(action);
                            ui.allocate_ui(egui::Vec2::new(on_col_w, 28.0), |ui| {
                                ui.centered_and_justified(|ui| {
                                    if styled_checkbox(ui, palette, &mut binding.enabled, "").changed() {
                                        changed = true;
                                    }
                                });
                            });

                            ui.allocate_ui(egui::Vec2::new(action_col_w, 36.0), |ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(action.label())
                                            .strong()
                                            .color(palette.text_primary),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(action.description())
                                                .size(11.5)
                                                .color(palette.text_secondary),
                                        )
                                        .wrap(),
                                    );
                                });
                            });

                            let is_recording_this = self.capturing_for == Some(action);
                            let btn_text = if is_recording_this {
                                "Press shortcut...".to_string()
                            } else {
                                binding.display_string()
                            };
                            let btn_fill = if is_recording_this {
                                palette.accent
                            } else {
                                palette.card_header_bg
                            };
                            let btn_fg = if is_recording_this {
                                egui::Color32::WHITE
                            } else {
                                palette.text_primary
                            };
                            let btn_border = if is_recording_this {
                                palette.accent
                            } else {
                                palette.card_border
                            };
                            let shortcut_btn = egui::Button::new(RichText::new(btn_text).color(btn_fg))
                                .fill(btn_fill)
                                .stroke(egui::Stroke::new(1.0_f32, btn_border))
                                .min_size(egui::Vec2::new(shortcut_col_w, 28.0));
                            if ui.add(shortcut_btn).clicked() {
                                self.capturing_for = if is_recording_this {
                                    None
                                } else {
                                    Some(action)
                                };
                            }

                            let (status_text, status_color, status_tooltip) =
                                match hotkey_mgr.and_then(|m| m.status(action)) {
                                    Some(Ok(())) => (
                                        "Active".to_string(),
                                        palette.success,
                                        "Global hotkey is registered and active".to_string(),
                                    ),
                                    Some(Err(msg)) if msg == "Disabled" => (
                                        "Disabled".to_string(),
                                        palette.text_secondary,
                                        "Hotkey is disabled".to_string(),
                                    ),
                                    Some(Err(msg)) => (
                                        msg.clone(),
                                        palette.warning,
                                        msg.clone(),
                                    ),
                                    None => (
                                        "Pending".to_string(),
                                        palette.text_secondary,
                                        "Hotkey registration pending".to_string(),
                                    ),
                                };
                            ui.allocate_ui_with_layout(
                                egui::Vec2::new(status_col_w, 28.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&status_text).color(status_color),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(status_tooltip);
                                },
                            );

                            let clear_btn = egui::Button::new("Clear")
                                .stroke(egui::Stroke::new(1.0_f32, palette.card_border))
                                .min_size(egui::Vec2::new(clear_col_w, 28.0));
                            if ui.add(clear_btn).clicked() {
                                *binding = HotkeyBinding::disabled();
                                if is_recording_this {
                                    self.capturing_for = None;
                                }
                                changed = true;
                            }
                            ui.end_row();
                        }
                    });
            });
        });

        changed
    }
}