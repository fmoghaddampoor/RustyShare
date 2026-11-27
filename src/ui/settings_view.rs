use crate::audio::{
    list_desktop_output_devices, list_microphone_devices, AudioDeviceInfo,
};
use crate::config::{AppSettings, ImageFormatSetting, ThemeMode};
use crate::ui::theme::{styled_checkbox, AppPalette};
use egui::{CornerRadius, RichText, Stroke, Ui};

/// Active tab inside Application Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    ImageAndGif,
    VideoAndAudio,
    McpControl,
}

/// Result emitted by the Settings panel when user modifies preferences.
#[derive(Debug, Clone)]
pub enum SettingsEvent {
    Saved,
    ThemeChanged(ThemeMode),
    IpcConfigChanged,
    CopyText(String),
}

/// Stateful helper holding refreshed WASAPI device lists for the Settings UI.
pub struct SettingsViewState {
    pub active_tab: SettingsTab,
    desktop_devices: Vec<AudioDeviceInfo>,
    mic_devices: Vec<AudioDeviceInfo>,
    devices_loaded: bool,
}

impl Default for SettingsViewState {
    fn default() -> Self {
        Self::new()
    }
}

impl SettingsViewState {
    /// Creates a new `SettingsViewState`.
    pub fn new() -> Self {
        Self {
            active_tab: SettingsTab::General,
            desktop_devices: Vec::new(),
            mic_devices: Vec::new(),
            devices_loaded: false,
        }
    }

    /// Refreshes active WASAPI desktop playback and microphone endpoints.
    pub fn refresh_audio_devices(&mut self) {
        self.desktop_devices = list_desktop_output_devices().unwrap_or_default();
        self.mic_devices = list_microphone_devices().unwrap_or_default();
        self.devices_loaded = true;
    }

    /// Renders the Application Settings screen.
    pub fn render(
        &mut self,
        ui: &mut Ui,
        palette: &AppPalette,
        settings: &mut AppSettings,
        ipc_listening: bool,
    ) -> Option<SettingsEvent> {
        if !self.devices_loaded {
            self.refresh_audio_devices();
        }

        let mut event: Option<SettingsEvent> = None;

        ui.label(
            RichText::new("Application Settings")
                .size(20.0)
                .strong()
                .color(palette.text_primary),
        );
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            tab_btn(ui, palette, &mut self.active_tab, SettingsTab::General, "General & Output");
            tab_btn(ui, palette, &mut self.active_tab, SettingsTab::ImageAndGif, "Image & GIF");
            tab_btn(ui, palette, &mut self.active_tab, SettingsTab::VideoAndAudio, "Video & Audio");
            tab_btn(ui, palette, &mut self.active_tab, SettingsTab::McpControl, "MCP / AI Control");
        });
        ui.add_space(10.0);

        let frame = egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(Stroke::new(1.0_f32, palette.card_border))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::same(14));

        frame.show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| match self.active_tab {
                SettingsTab::General => {
                    let mut changed = false;
                    let mut theme_changed = None;

                    ui.label(RichText::new("Appearance").strong().color(palette.text_primary));
                    ui.horizontal(|ui| {
                        ui.label("Theme Mode:");
                        if choice_btn(ui, palette, settings.theme == ThemeMode::Dark, "Dark Mode")
                            && settings.theme != ThemeMode::Dark
                        {
                            settings.theme = ThemeMode::Dark;
                            theme_changed = Some(ThemeMode::Dark);
                            changed = true;
                        }
                        if choice_btn(ui, palette, settings.theme == ThemeMode::Light, "Light Mode")
                            && settings.theme != ThemeMode::Light
                        {
                            settings.theme = ThemeMode::Light;
                            theme_changed = Some(ThemeMode::Light);
                            changed = true;
                        }
                    });
                    changed |= styled_checkbox(
                        ui,
                        palette,
                        &mut settings.always_on_top,
                        "Keep main window always on top",
                    )
                    .changed();

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(RichText::new("Capture Output").strong().color(palette.text_primary));
                    ui.horizontal(|ui| {
                        ui.label("Output Folder:");
                        let mut dir_str = settings.output_directory.to_string_lossy().to_string();
                        if ui
                            .add(egui::TextEdit::singleline(&mut dir_str).desired_width(320.0))
                            .changed()
                        {
                            settings.output_directory = dir_str.into();
                            changed = true;
                        }
                        if ui.button("Browse...").clicked() {
                            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                settings.output_directory = folder;
                                changed = true;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Filename Template:");
                        changed |= ui
                            .add(
                                egui::TextEdit::singleline(&mut settings.filename_template)
                                    .desired_width(260.0),
                            )
                            .changed();
                    });

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(RichText::new("System & Tray Behavior").strong().color(palette.text_primary));
                    if styled_checkbox(
                        ui,
                        palette,
                        &mut settings.start_with_windows,
                        "Start RustyShare automatically when signing into Windows",
                    )
                    .changed()
                    {
                        let _ = crate::ui::win32_window::set_start_with_windows(settings.start_with_windows);
                        changed = true;
                    }
                    changed |= styled_checkbox(
                        ui,
                        palette,
                        &mut settings.start_minimized_to_tray,
                        "Start minimized to system tray",
                    )
                    .changed();
                    changed |= styled_checkbox(
                        ui,
                        palette,
                        &mut settings.close_to_tray,
                        "Minimize to tray instead of exiting on close",
                    )
                    .changed();

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(RichText::new("After Capture & OCR Tasks").strong().color(palette.text_primary));
                    changed |= styled_checkbox(
                        ui,
                        palette,
                        &mut settings.after_capture.copy_image_to_clipboard,
                        "Copy image to clipboard",
                    )
                    .changed();
                    changed |= styled_checkbox(
                        ui,
                        palette,
                        &mut settings.after_capture.save_image_to_file,
                        "Save image to file",
                    )
                    .changed();
                    changed |= styled_checkbox(
                        ui,
                        palette,
                        &mut settings.after_capture.open_in_editor,
                        "Open in RustyShare image editor",
                    )
                    .changed();
                    changed |= styled_checkbox(
                        ui,
                        palette,
                        &mut settings.after_capture.copy_file_path_to_clipboard,
                        "Copy file path to clipboard",
                    )
                    .changed();
                    changed |= styled_checkbox(
                        ui,
                        palette,
                        &mut settings.ocr_auto_copy,
                        "Auto-copy OCR extracted text to clipboard",
                    )
                    .changed();

                    if let Some(mode) = theme_changed {
                        event = Some(SettingsEvent::ThemeChanged(mode));
                    } else if changed {
                        event = Some(SettingsEvent::Saved);
                    }
                }
                SettingsTab::ImageAndGif => {
                    let mut changed = false;
                    ui.label(RichText::new("Snapshot Image Format").strong().color(palette.text_primary));
                    let is_png = matches!(settings.image_format, ImageFormatSetting::Png);
                    ui.horizontal(|ui| {
                        if choice_btn(ui, palette, is_png, "PNG (Lossless)") && !is_png {
                            settings.image_format = ImageFormatSetting::Png;
                            changed = true;
                        }
                        if choice_btn(ui, palette, !is_png, "JPEG") && is_png {
                            settings.image_format = ImageFormatSetting::Jpeg { quality: 92 };
                            changed = true;
                        }
                    });
                    if let ImageFormatSetting::Jpeg { quality } = &mut settings.image_format {
                        changed |= ui
                            .add(egui::Slider::new(quality, 50..=100).text("JPEG Quality"))
                            .changed();
                    }

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(RichText::new("Animated GIF Recording").strong().color(palette.text_primary));
                    changed |= ui
                        .add(egui::Slider::new(&mut settings.gif.fps, 5..=30).text("GIF FPS"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut settings.gif.scale, 0.25..=1.0).text("GIF Scale"))
                        .changed();
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut settings.gif.quantization_speed, 1..=30)
                                .text("Color Speed (1=Best, 30=Fastest)"),
                        )
                        .changed();

                    if changed {
                        event = Some(SettingsEvent::Saved);
                    }
                }
                SettingsTab::VideoAndAudio => {
                    let mut changed = false;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("MP4 Video Encoding (H.264)").strong().color(palette.text_primary));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Refresh Audio Devices").clicked() {
                                self.refresh_audio_devices();
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Presets:").color(palette.text_secondary));
                        if ui.button("Web Small (24fps / 2.5 Mbps)").clicked() {
                            settings.video.fps = 24;
                            settings.video.bitrate_kbps = 2500;
                            changed = true;
                        }
                        if ui.button("Balanced 1080p (30fps / 6 Mbps)").clicked() {
                            settings.video.fps = 30;
                            settings.video.bitrate_kbps = 6000;
                            changed = true;
                        }
                        if ui.button("High Quality (60fps / 12 Mbps)").clicked() {
                            settings.video.fps = 60;
                            settings.video.bitrate_kbps = 12000;
                            changed = true;
                        }
                    });
                    changed |= ui
                        .add(egui::Slider::new(&mut settings.video.fps, 10..=60).text("Video FPS"))
                        .changed();
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut settings.video.bitrate_kbps, 1000..=25000)
                                .text("Bitrate (kbps)"),
                        )
                        .changed();
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Video Countdown:").color(palette.text_secondary));
                        for secs in [0u32, 3, 5] {
                            let label = if secs == 0 {
                                "0s (Instant)".to_string()
                            } else {
                                format!("{secs}s")
                            };
                            if choice_btn(ui, palette, settings.video.countdown_secs == secs, &label) {
                                settings.video.countdown_secs = secs;
                                changed = true;
                            }
                        }
                    });
                    changed |= styled_checkbox(
                        ui,
                        palette,
                        &mut settings.video.show_cursor,
                        "Show mouse cursor in video recordings",
                    )
                    .changed();

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(RichText::new("Desktop Sound (WASAPI Loopback)").strong().color(palette.text_primary));
                    changed |= styled_checkbox(
                        ui,
                        palette,
                        &mut settings.video.record_desktop_audio,
                        "Record desktop / system audio",
                    )
                    .changed();
                    changed |= device_combo(
                        ui,
                        "desktop_dev_combo",
                        "Desktop Output Device:",
                        &mut settings.video.desktop_audio_device,
                        &self.desktop_devices,
                    );
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut settings.video.desktop_volume, 0.0..=2.0)
                                .text("Desktop Volume"),
                        )
                        .changed();

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(RichText::new("User Microphone (WASAPI Input)").strong().color(palette.text_primary));
                    changed |= styled_checkbox(
                        ui,
                        palette,
                        &mut settings.video.record_microphone,
                        "Record microphone audio",
                    )
                    .changed();
                    changed |= device_combo(
                        ui,
                        "mic_dev_combo",
                        "Microphone Device:",
                        &mut settings.video.microphone_device,
                        &self.mic_devices,
                    );
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut settings.video.microphone_volume, 0.0..=2.0)
                                .text("Microphone Volume"),
                        )
                        .changed();

                    if changed {
                        event = Some(SettingsEvent::Saved);
                    }
                }
                SettingsTab::McpControl => {
                    let mut ipc_changed = false;
                    ui.label(RichText::new("AI Control via MCP (Model Context Protocol)").strong().color(palette.text_primary));
                    ui.add_space(4.0);
                    ipc_changed |= styled_checkbox(
                        ui,
                        palette,
                        &mut settings.mcp_ipc_enabled,
                        "Enable local GUI IPC bridge for AI MCP control",
                    )
                    .changed();
                    ui.horizontal(|ui| {
                        ui.label("Local IPC Port:");
                        let mut port_val = settings.mcp_ipc_port as u32;
                        if ui.add(egui::DragValue::new(&mut port_val).range(1024..=65535)).changed() {
                            settings.mcp_ipc_port = port_val as u16;
                            ipc_changed = true;
                        }
                        let (status_text, status_color) = if !settings.mcp_ipc_enabled {
                            ("Disabled", palette.text_secondary)
                        } else if ipc_listening {
                            ("Listening on 127.0.0.1", palette.success)
                        } else {
                            ("Port unavailable", palette.warning)
                        };
                        ui.label(RichText::new(status_text).color(status_color).strong());
                    });

                    ui.add_space(10.0);
                    let mcp_exe = resolve_mcp_exe_path();
                    let snippet = serde_json::json!({
                        "mcpServers": {
                            "rustyshare": {
                                "command": mcp_exe,
                                "args": []
                            }
                        }
                    });
                    let mut snippet_text = serde_json::to_string_pretty(&snippet).unwrap_or_default();
                    ui.label(
                        RichText::new("Add this MCP server entry to Antigravity / Claude Desktop / Cursor:")
                            .color(palette.text_secondary),
                    );
                    ui.add(
                        egui::TextEdit::multiline(&mut snippet_text)
                            .code_editor()
                            .desired_rows(7)
                            .desired_width(ui.available_width()),
                    );
                    if ui.button("Copy MCP JSON Config").clicked() {
                        event = Some(SettingsEvent::CopyText(snippet_text));
                    }

                    if ipc_changed && event.is_none() {
                        event = Some(SettingsEvent::IpcConfigChanged);
                    }
                }
            });
        });

        event
    }
}

fn tab_btn(
    ui: &mut Ui,
    palette: &AppPalette,
    current: &mut SettingsTab,
    target: SettingsTab,
    label: &str,
) {
    let active = *current == target;
    let fill = if active {
        palette.accent
    } else {
        palette.card_bg
    };
    let fg = if active {
        egui::Color32::WHITE
    } else {
        palette.text_primary
    };
    let btn = egui::Button::new(RichText::new(label).color(fg))
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, if active { palette.accent } else { palette.card_border }));
    if ui.add(btn).clicked() {
        *current = target;
    }
}

fn choice_btn(ui: &mut Ui, palette: &AppPalette, active: bool, label: &str) -> bool {
    let fill = if active {
        palette.accent
    } else {
        palette.card_header_bg
    };
    let fg = if active {
        egui::Color32::WHITE
    } else {
        palette.text_primary
    };
    let btn = egui::Button::new(RichText::new(label).color(fg))
        .fill(fill)
        .stroke(Stroke::new(
            1.0_f32,
            if active {
                palette.accent
            } else {
                palette.card_border
            },
        ));
    ui.add(btn).clicked()
}

fn device_combo(
    ui: &mut Ui,
    combo_id: &str,
    label: &str,
    selected_id: &mut Option<String>,
    devices: &[AudioDeviceInfo],
) -> bool {
    let mut changed = false;
    let selected_name = match selected_id {
        None => "System Default".to_string(),
        Some(id) => devices
            .iter()
            .find(|d| &d.id == id)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| "System Default".to_string()),
    };

    ui.horizontal(|ui| {
        ui.label(label);
        egui::ComboBox::from_id_salt(combo_id)
            .selected_text(selected_name)
            .width(340.0)
            .show_ui(ui, |ui| {
                if ui.selectable_label(selected_id.is_none(), "System Default").clicked() {
                    *selected_id = None;
                    changed = true;
                }
                for dev in devices {
                    let is_sel = selected_id.as_deref() == Some(dev.id.as_str());
                    let display = if dev.is_default {
                        format!("{} (Default)", dev.name)
                    } else {
                        dev.name.clone()
                    };
                    if ui.selectable_label(is_sel, display).clicked() {
                        *selected_id = Some(dev.id.clone());
                        changed = true;
                    }
                }
            });
    });
    changed
}

fn resolve_mcp_exe_path() -> String {
    if let Ok(exe) = std::env::current_exe() {
        let sibling = exe.with_file_name("rustyshare-mcp.exe");
        if sibling.exists() {
            return sibling.to_string_lossy().to_string();
        }
        return sibling.to_string_lossy().to_string();
    }
    "rustyshare-mcp.exe".to_string()
}