use crate::config::{
    egui_key_to_binding_name, AppSettings, CustomWorkflow, HotkeyAction, HotkeyBinding,
    HotkeySettings, HotkeyTaskOverride, WorkflowActionKind,
};
use crate::hotkeys::HotkeyManager;
use crate::ui::theme::{styled_checkbox, with_usage_tip, AppPalette};
use egui::{CornerRadius, RichText, Stroke, Ui};

/// Interactive ShareX-style Hotkey Settings view with live key recording, conflict detection, custom workflows, and task overrides.
pub struct HotkeysViewState {
    capturing_for: Option<HotkeyAction>,
    capturing_workflow_id: Option<String>,
    editing_override_for: Option<HotkeyAction>,
    editing_workflow_override_id: Option<String>,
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
            capturing_workflow_id: None,
            editing_override_for: None,
            editing_workflow_override_id: None,
        }
    }

    /// Returns true while waiting for the user to press a key combination.
    pub fn is_capturing(&self) -> bool {
        self.capturing_for.is_some() || self.capturing_workflow_id.is_some()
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

        // Capture pressed key combination when recording a shortcut (built-in or custom workflow)
        if self.capturing_for.is_some() || self.capturing_workflow_id.is_some() {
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
                self.capturing_workflow_id = None;
            } else if let Some(key_name) = pressed_key {
                if let Some(target_action) = self.capturing_for {
                    let binding = settings.hotkeys.get_mut(target_action);
                    binding.enabled = true;
                    binding.ctrl = mods.ctrl || mods.command;
                    binding.shift = mods.shift;
                    binding.alt = mods.alt;
                    binding.super_key = false;
                    binding.key = key_name;
                    self.capturing_for = None;
                    changed = true;
                } else if let Some(ref wf_id) = self.capturing_workflow_id {
                    if let Some(wf) = settings
                        .hotkeys
                        .custom_workflows
                        .iter_mut()
                        .find(|w| w.id == *wf_id)
                    {
                        wf.binding.enabled = true;
                        wf.binding.ctrl = mods.ctrl || mods.command;
                        wf.binding.shift = mods.shift;
                        wf.binding.alt = mods.alt;
                        wf.binding.super_key = false;
                        wf.binding.key = key_name;
                        changed = true;
                    }
                    self.capturing_workflow_id = None;
                }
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
                if with_usage_tip(
                    ui.button("Reset to Defaults"),
                    "Restore Default Hotkey Bindings",
                    "Resets all keyboard shortcuts to factory ShareX/RustyShare defaults.",
                )
                .clicked()
                {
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
            let clear_col_w = 124.0;
            let action_col_w = (total_w - on_col_w - shortcut_col_w - status_col_w - clear_col_w - 56.0).max(240.0);

            egui::ScrollArea::vertical().show(ui, |ui| {
                egui::Grid::new("hotkeys_grid")
                    .num_columns(5)
                    .spacing([14.0, 12.0])
                    .striped(true)
                    .show(ui, |ui| {
                        let heading = |text| RichText::new(text).strong().color(palette.text_secondary);
                        let left_aligned = egui::Layout::left_to_right(egui::Align::Center);
                        ui.add_sized([on_col_w, 20.0], egui::Label::new(heading("On")));
                        ui.allocate_ui_with_layout([action_col_w, 20.0].into(), left_aligned, |ui| {
                            ui.set_min_width(action_col_w);
                            ui.label(heading("Action"));
                        });
                        ui.add_sized([shortcut_col_w, 20.0], egui::Label::new(heading("Shortcut")));
                        ui.allocate_ui_with_layout([status_col_w, 20.0].into(), left_aligned, |ui| {
                            ui.set_min_width(status_col_w);
                            ui.label(heading("Status"));
                        });
                        ui.add_sized([clear_col_w, 20.0], egui::Label::new(""));
                        ui.end_row();

                        for &action in HotkeyAction::all() {
                            let binding = settings.hotkeys.get_mut(action);
                            ui.allocate_ui(egui::Vec2::new(on_col_w, 28.0), |ui| {
                                ui.centered_and_justified(|ui| {
                                    if with_usage_tip(
                                        styled_checkbox(ui, palette, &mut binding.enabled, ""),
                                        "Enable / Disable Global Hotkey",
                                        "Toggle whether Windows listens for this shortcut system-wide.",
                                    )
                                    .changed()
                                    {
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
                            if with_usage_tip(
                                ui.add(shortcut_btn),
                                "Record Key Combination",
                                "Click this box, then press your desired modifier + key combination (Esc cancels).",
                            )
                            .clicked()
                            {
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
                                left_aligned,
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
                                .min_size(egui::Vec2::new(56.0, 28.0));
                            let has_override = binding.task_override.as_ref().is_some_and(|o| o.enabled);
                            let ov_btn = egui::Button::new(
                                RichText::new("Task").color(if has_override {
                                    egui::Color32::WHITE
                                } else {
                                    palette.text_primary
                                }),
                            )
                            .fill(if has_override {
                                palette.accent
                            } else {
                                palette.card_header_bg
                            })
                            .stroke(egui::Stroke::new(1.0_f32, palette.card_border))
                            .min_size(egui::Vec2::new(56.0, 28.0));
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                if with_usage_tip(
                                    ui.add(clear_btn),
                                    "Unbind Shortcut",
                                    "Clears and disables the key combination for this action.",
                                )
                                .clicked()
                                {
                                    *binding = HotkeyBinding::disabled();
                                    if is_recording_this {
                                        self.capturing_for = None;
                                    }
                                    changed = true;
                                }
                                if with_usage_tip(
                                    ui.add(ov_btn),
                                    "Per-Hotkey Task Overrides & External CLI",
                                    "Override clipboard/save/editor/upload rules, template, effects, or CLI command.",
                                )
                                .clicked()
                                {
                                    self.editing_override_for = if self.editing_override_for == Some(action) {
                                        None
                                    } else {
                                        Some(action)
                                    };
                                }
                            });
                            ui.end_row();
                        }
                    });
            });
        });

        if let Some(ov_action) = self.editing_override_for {
            ui.add_space(10.0);
            egui::Frame::new()
                .fill(palette.card_header_bg)
                .stroke(Stroke::new(1.5_f32, palette.accent))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    let binding = settings.hotkeys.get_mut(ov_action);
                    let ov = binding
                        .task_override
                        .get_or_insert_with(HotkeyTaskOverride::default);
                    let mut close_clicked = false;
                    changed |= render_override_panel(
                        ui,
                        palette,
                        &format!("Per-Hotkey Task Override — {}", ov_action.label()),
                        ov,
                        &mut close_clicked,
                    );
                    if close_clicked {
                        self.editing_override_for = None;
                    }
                });
        }

        ui.add_space(12.0);
        let button_height = (ui.text_style_height(&egui::TextStyle::Button)
            + 2.0 * ui.spacing().button_padding.y)
            .max(ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), button_height),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label(
                    RichText::new("Custom Workflows (Unlimited Hotkey Profiles)")
                        .size(16.0)
                        .strong()
                        .color(palette.text_primary),
                );
                if with_usage_tip(
                    ui.button("+ Add Custom Workflow"),
                    "Create custom ShareX-style hotkey workflow",
                    "Bind any action (Scrolling Capture, Color Picker, Light Region, Upload Clipboard, etc.) with custom overrides.",
                )
                .clicked()
                {
                    let idx = settings.hotkeys.custom_workflows.len() + 1;
                    settings.hotkeys.custom_workflows.push(CustomWorkflow {
                        name: format!("Workflow #{idx}"),
                        ..CustomWorkflow::default()
                    });
                    changed = true;
                }
            },
        );

        let mut remove_wf_id: Option<String> = None;
        for wf in &mut settings.hotkeys.custom_workflows {
            ui.add_space(6.0);
            egui::Frame::new()
                .fill(palette.card_bg)
                .stroke(Stroke::new(1.0_f32, palette.card_border))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        changed |= styled_checkbox(ui, palette, &mut wf.binding.enabled, "").changed();
                        changed |= ui
                            .add(egui::TextEdit::singleline(&mut wf.name).desired_width(140.0))
                            .changed();
                        let combo = egui::ComboBox::from_id_salt(format!("wf_act_{}", wf.id))
                            .selected_text(wf.action.label())
                            .width(210.0)
                            .show_ui(ui, |ui| {
                                for &act in WorkflowActionKind::all() {
                                    if ui
                                        .selectable_value(&mut wf.action, act, act.label())
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                }
                            });
                        let _ = combo;
                        let rec = self.capturing_workflow_id.as_deref() == Some(wf.id.as_str());
                        let sc_txt = if rec {
                            "Press shortcut...".to_string()
                        } else {
                            wf.binding.display_string()
                        };
                        if ui
                            .add(
                                egui::Button::new(sc_txt)
                                    .fill(if rec { palette.accent } else { palette.card_header_bg })
                                    .min_size(egui::Vec2::new(150.0, 26.0)),
                            )
                            .clicked()
                        {
                            self.capturing_workflow_id = if rec { None } else { Some(wf.id.clone()) };
                            self.capturing_for = None;
                        }
                        if let Some(status) = hotkey_mgr.and_then(|m| m.workflow_status(&wf.id)) {
                            match status {
                                Ok(()) => {
                                    ui.colored_label(palette.success, "Active");
                                }
                                Err(msg) => {
                                    ui.colored_label(palette.text_secondary, msg);
                                }
                            }
                        }
                        if with_usage_tip(
                            ui.button("Task"),
                            "Set what this workflow does",
                            "Open the task settings to edit its output, capture area, or other options.",
                        )
                        .clicked() {
                            self.editing_workflow_override_id =
                                if self.editing_workflow_override_id.as_deref() == Some(wf.id.as_str()) {
                                    None
                                } else {
                                    Some(wf.id.clone())
                                };
                        }
                        if with_usage_tip(
                            ui.button(RichText::new("Delete").color(palette.danger)),
                            "Remove this custom workflow and its shortcut",
                            "Click beside the workflow you want to delete.",
                        ).clicked() {
                            remove_wf_id = Some(wf.id.clone());
                        }
                    });
                    if matches!(wf.action, WorkflowActionKind::CaptureCustomRegion
                        | WorkflowActionKind::RecordVideoCustomRegion
                        | WorkflowActionKind::RecordGifCustomRegion)
                    {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Desktop pixels");
                            changed |= ui.add(egui::DragValue::new(&mut wf.region.x).prefix("X ")).changed();
                            changed |= ui.add(egui::DragValue::new(&mut wf.region.y).prefix("Y ")).changed();
                            changed |= ui.add(egui::DragValue::new(&mut wf.region.width).prefix("Width ").range(1..=u32::MAX)).changed();
                            changed |= ui.add(egui::DragValue::new(&mut wf.region.height).prefix("Height ").range(1..=u32::MAX)).changed();
                        });
                    }
                    if self.editing_workflow_override_id.as_deref() == Some(wf.id.as_str()) {
                        ui.add_space(6.0);
                        let mut close = false;
                        changed |= render_override_panel(
                            ui,
                            palette,
                            &format!("Workflow Override — {}", wf.name),
                            &mut wf.task_override,
                            &mut close,
                        );
                        if close {
                            self.editing_workflow_override_id = None;
                        }
                    }
                });
        }
        if let Some(del_id) = remove_wf_id {
            settings.hotkeys.custom_workflows.retain(|w| w.id != del_id);
            changed = true;
        }

        changed
    }
}

fn render_override_panel(
    ui: &mut Ui,
    palette: &AppPalette,
    title: &str,
    ov: &mut HotkeyTaskOverride,
    close_clicked: &mut bool,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong().color(palette.text_primary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if with_usage_tip(
                ui.button("Close"),
                "Close the workflow task settings",
                "Return to the hotkey list to continue editing workflows.",
            )
            .clicked() {
                *close_clicked = true;
            }
        });
    });
    changed |= styled_checkbox(
        ui,
        palette,
        &mut ov.enabled,
        "Enable custom overrides when triggered by this hotkey",
    )
    .changed();
    ui.horizontal_wrapped(|ui| {
        if with_usage_tip(
            ui.button("Choose screenshot folder…"),
            "Set a folder for this workflow",
            "Choose where screenshots from this workflow will be saved.",
        )
        .clicked() {
            if let Some(path) = rfd::FileDialog::new().pick_folder() {
                ov.output_directory = Some(path);
                changed = true;
            }
        }
        if let Some(path) = &ov.output_directory {
            ui.label(path.display().to_string());
            if with_usage_tip(
                ui.button("Use default folder"),
                "Use the standard screenshot folder",
                "Clear the folder override so the workflow follows application settings.",
            )
            .clicked() {
                ov.output_directory = None;
                changed = true;
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("Image format");
        egui::ComboBox::from_id_salt((title, "capture image format"))
            .selected_text(ov.image_format.map_or("Use default", |format| format.label()))
            .show_ui(ui, |ui| {
                changed |= ui.selectable_value(&mut ov.image_format, None, "Use default").changed();
                use crate::config::ImageFormatSetting::*;
                for format in [Png, Jpeg { quality: 90 }, WebP, Bmp, Tiff, Gif] {
                    changed |= ui.selectable_value(&mut ov.image_format, Some(format), format.label()).changed();
                }
            });
        ui.label("Screenshot cursor");
        egui::ComboBox::from_id_salt((title, "cursor"))
            .selected_text(match ov.capture_cursor {
                Some(true) => "Include",
                Some(false) => "Hide",
                None => "Use default",
            })
            .show_ui(ui, |ui| {
                changed |= ui.selectable_value(&mut ov.capture_cursor, None, "Use default").changed();
                changed |= ui.selectable_value(&mut ov.capture_cursor, Some(true), "Include").changed();
                changed |= ui.selectable_value(&mut ov.capture_cursor, Some(false), "Hide").changed();
            });
        ui.label("Upload destination");
        egui::ComboBox::from_id_salt((title, "destination"))
            .selected_text(ov.upload_provider.map_or("Use default", |provider| provider.label()))
            .show_ui(ui, |ui| {
                changed |= ui.selectable_value(&mut ov.upload_provider, None, "Use default").changed();
                for &provider in crate::uploader::UploaderProvider::all() {
                    changed |= ui.selectable_value(&mut ov.upload_provider, Some(provider), provider.label()).changed();
                }
            });
    });
    let mut override_after_upload = ov.after_upload.is_some();
    if ui.checkbox(&mut override_after_upload, "Override after-upload actions").changed() {
        ov.after_upload = override_after_upload.then(Default::default);
        changed = true;
    }
    if let Some(actions) = &mut ov.after_upload {
        ui.horizontal_wrapped(|ui| {
            let mut copy_link = ov.copy_uploaded_url.unwrap_or(true);
            if ui.checkbox(&mut copy_link, "Copy URL").changed() {
                ov.copy_uploaded_url = Some(copy_link);
                changed = true;
            }
            changed |= ui.checkbox(&mut actions.open_url_in_browser, "Open URL").changed();
            changed |= ui.checkbox(&mut actions.show_qr_after_upload, "Show QR code").changed();
            changed |= ui.checkbox(&mut actions.delete_local_after_upload, "Delete local file").changed();
            egui::ComboBox::from_id_salt((title, "url format"))
                .selected_text(actions.copy_url_format.label()).show_ui(ui, |ui| {
                    for &format in crate::config::UrlCopyFormat::all() {
                        changed |= ui.selectable_value(&mut actions.copy_url_format, format, format.label()).changed();
                    }
                });
        });
    } else {
        ov.copy_uploaded_url = None;
    }
    ui.horizontal(|ui| {
        let mut copy_img = ov.copy_image_to_clipboard.unwrap_or(true);
        if styled_checkbox(ui, palette, &mut copy_img, "Copy image").changed() {
            ov.copy_image_to_clipboard = Some(copy_img);
            changed = true;
        }
        let mut save_img = ov.save_image_to_file.unwrap_or(true);
        if styled_checkbox(ui, palette, &mut save_img, "Save file").changed() {
            ov.save_image_to_file = Some(save_img);
            changed = true;
        }
        let mut open_ed = ov.open_in_editor.unwrap_or(false);
        if styled_checkbox(ui, palette, &mut open_ed, "Open editor").changed() {
            ov.open_in_editor = Some(open_ed);
            changed = true;
        }
        let mut auto_up = ov.auto_upload.unwrap_or(false);
        if styled_checkbox(ui, palette, &mut auto_up, "Auto-upload").changed() {
            ov.auto_upload = Some(auto_up);
            changed = true;
        }
        let mut apply_fx = ov.apply_image_effect.unwrap_or(false);
        if styled_checkbox(ui, palette, &mut apply_fx, "Apply Image Effect").changed() {
            ov.apply_image_effect = Some(apply_fx);
            changed = true;
        }
    });
    ui.horizontal(|ui| {
        ui.label("Filename Template Override:");
        let mut tmpl = ov.filename_template.clone().unwrap_or_default();
        if ui
            .add(
                egui::TextEdit::singleline(&mut tmpl)
                    .hint_text("Leave blank to use global template")
                    .desired_width(280.0),
            )
            .changed()
        {
            ov.filename_template = if tmpl.trim().is_empty() { None } else { Some(tmpl) };
            changed = true;
        }
    });
    ui.horizontal(|ui| {
        ui.label("External CLI Action:");
        let mut cli = ov.external_cli_command.clone().unwrap_or_default();
        if ui
            .add(
                egui::TextEdit::singleline(&mut cli)
                    .hint_text("e.g. code \"%file%\"")
                    .desired_width(420.0),
            )
            .changed()
        {
            ov.external_cli_command = if cli.trim().is_empty() { None } else { Some(cli) };
            changed = true;
        }
    });
    changed
}
