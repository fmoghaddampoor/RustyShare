use crate::audio::{list_desktop_output_devices, list_microphone_devices, AudioDeviceInfo};
use crate::config::VideoSettings;
use crate::recording::{RecordingMode, RecordingState};
use crate::ui::theme::AppPalette;
use egui::{Color32, CornerRadius, FontId, Pos2, RichText, Stroke, Ui, Vec2};
use std::time::Instant;

/// Actions returned by the 3-2-1 visual recording countdown overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CountdownEvent {
    None,
    StartNow,
    Cancel,
}

/// User action from the compact floating Recording HUD, live audio alerts, or mid-recording Audio drawer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordingHudEvent {
    None,
    TogglePause,
    ToggleDesktopMute,
    ToggleMicMute,
    EnableDesktop,
    EnableMic,
    SelectDesktopDevice(Option<String>),
    SelectMicDevice(Option<String>),
    RetryAudioDevices,
    Stop,
}

/// Persistent UI state for live voice/sound alerts and mid-recording audio configuration in the HUD.
pub struct RecordingHudUiState {
    pub show_audio_drawer: bool,
    mic_voice_since: Option<Instant>,
    desktop_sound_since: Option<Instant>,
    mic_alert_dismissed: bool,
    desktop_alert_dismissed: bool,
    missing_mic_dismissed: bool,
    desktop_devices: Vec<AudioDeviceInfo>,
    mic_devices: Vec<AudioDeviceInfo>,
    devices_loaded: bool,
}

impl Default for RecordingHudUiState {
    fn default() -> Self {
        Self::new()
    }
}

impl RecordingHudUiState {
    /// Creates clean initial HUD state for a new recording session.
    pub fn new() -> Self {
        Self {
            show_audio_drawer: false,
            mic_voice_since: None,
            desktop_sound_since: None,
            mic_alert_dismissed: false,
            desktop_alert_dismissed: false,
            missing_mic_dismissed: false,
            desktop_devices: Vec::new(),
            mic_devices: Vec::new(),
            devices_loaded: false,
        }
    }

    /// Resets per-recording alert dismissals and refreshes audio device list on next open.
    pub fn reset_for_new_recording(&mut self) {
        self.show_audio_drawer = false;
        self.mic_voice_since = None;
        self.desktop_sound_since = None;
        self.mic_alert_dismissed = false;
        self.desktop_alert_dismissed = false;
        self.missing_mic_dismissed = false;
        self.devices_loaded = false;
    }

    /// Refreshes enumerated desktop loopback and microphone endpoints.
    pub fn refresh_devices(&mut self) {
        self.desktop_devices = list_desktop_output_devices().unwrap_or_default();
        self.mic_devices = list_microphone_devices().unwrap_or_default();
        self.devices_loaded = true;
    }
}

/// Renders the visual 3-2-1 recording countdown HUD with animated bluish ring and quick actions.
pub fn render_recording_countdown(
    ctx: &egui::Context,
    palette: &AppPalette,
    remaining_secs: f32,
    total_secs: u32,
) -> CountdownEvent {
    let mut event = CountdownEvent::None;
    ctx.request_repaint_after(std::time::Duration::from_millis(33));

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        return CountdownEvent::Cancel;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
        return CountdownEvent::StartNow;
    }

    let ceil_sec = remaining_secs.ceil().max(1.0) as u32;
    let total = (total_secs.max(1)) as f32;
    let frac = (remaining_secs / total).clamp(0.0, 1.0);

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.toolbar_bg)
                .stroke(Stroke::new(2.0_f32, Color32::from_rgb(56, 189, 248)))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(egui::Margin::symmetric(16, 12)),
        )
        .show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                let (ring_rect, _) =
                    ui.allocate_exact_size(Vec2::new(76.0, 76.0), egui::Sense::hover());
                let center = ring_rect.center();
                let radius = 32.0;
                let painter = ui.painter();
                let blue_glow = Color32::from_rgba_unmultiplied(56, 189, 248, 55);
                let blue_core = Color32::from_rgb(56, 189, 248);

                painter.circle_stroke(center, radius + 3.0, Stroke::new(5.0_f32, blue_glow));
                painter.circle_stroke(center, radius, Stroke::new(3.0_f32, palette.card_border));

                let steps = 48usize;
                let lit = ((steps as f32) * frac).round().max(1.0) as usize;
                let mut arc_pts = Vec::with_capacity(lit + 1);
                for s in 0..=lit {
                    let ang = -std::f32::consts::FRAC_PI_2
                        + (s as f32 / steps as f32) * std::f32::consts::TAU;
                    arc_pts.push(Pos2::new(center.x + radius * ang.cos(), center.y + radius * ang.sin()));
                }
                if arc_pts.len() >= 2 {
                    painter.add(egui::Shape::line(arc_pts, Stroke::new(3.5_f32, blue_core)));
                }
                painter.text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    ceil_sec.to_string(),
                    FontId::proportional(32.0),
                    palette.text_primary,
                );

                ui.add_space(6.0);
                ui.label(
                    RichText::new("Starting video recording...")
                        .size(13.0)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let pad = ((ui.available_width() - 168.0) * 0.5).max(0.0);
                    ui.add_space(pad);
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Start Now").color(Color32::WHITE).strong())
                                .fill(palette.accent)
                                .stroke(Stroke::new(1.0_f32, palette.accent)),
                        )
                        .clicked()
                    {
                        event = CountdownEvent::StartNow;
                    }
                    if ui.button("Cancel (Esc)").clicked() {
                        event = CountdownEvent::Cancel;
                    }
                });
            });
        });

    event
}

/// Renders the always-on-top capture-excluded Recording HUD with live waveforms,
/// voice/sound detection notifications, and expandable mid-recording Audio controls.
/// Returns `(event, desired_hud_width, desired_hud_height)`.
pub fn render_recording_hud(
    ctx: &egui::Context,
    palette: &AppPalette,
    state: &RecordingState,
    hud_ui: &mut RecordingHudUiState,
    video_settings: &VideoSettings,
) -> (RecordingHudEvent, u32, u32) {
    let mut event = RecordingHudEvent::None;
    ctx.request_repaint_after(std::time::Duration::from_millis(50));

    let is_video = state.mode == RecordingMode::Video;
    let mic_muted = state.is_mic_muted();
    let desktop_muted = state.is_desktop_muted();
    let mic_avail = state.is_mic_available();
    let desktop_avail = state.is_desktop_available();

    // Sustain voice/sound detection while muted for >= 220ms before raising alert
    let now = Instant::now();
    if is_video && mic_muted && mic_avail && state.mic_raw_peak() > 0.035 {
        let since = hud_ui.mic_voice_since.get_or_insert(now);
        if !hud_ui.mic_alert_dismissed && since.elapsed().as_millis() < 220 {
            // Still accumulating confirmation window
        }
    } else if !mic_muted {
        hud_ui.mic_voice_since = None;
        hud_ui.mic_alert_dismissed = false;
    } else if state.mic_raw_peak() <= 0.015 {
        if let Some(since) = hud_ui.mic_voice_since {
            if since.elapsed().as_secs() >= 6 {
                hud_ui.mic_voice_since = None;
            }
        }
    }

    if is_video && desktop_muted && desktop_avail && state.desktop_raw_peak() > 0.025 {
        let _ = hud_ui.desktop_sound_since.get_or_insert(now);
    } else if !desktop_muted {
        hud_ui.desktop_sound_since = None;
        hud_ui.desktop_alert_dismissed = false;
    } else if state.desktop_raw_peak() <= 0.01 {
        if let Some(since) = hud_ui.desktop_sound_since {
            if since.elapsed().as_secs() >= 6 {
                hud_ui.desktop_sound_since = None;
            }
        }
    }

    let show_mic_voice_alert = is_video
        && mic_muted
        && !hud_ui.mic_alert_dismissed
        && hud_ui
            .mic_voice_since
            .is_some_and(|s| s.elapsed().as_millis() >= 220);
    let show_desktop_sound_alert = is_video
        && desktop_muted
        && !hud_ui.desktop_alert_dismissed
        && hud_ui
            .desktop_sound_since
            .is_some_and(|s| s.elapsed().as_millis() >= 220);
    let show_missing_mic_alert = is_video
        && !mic_muted
        && !mic_avail
        && !hud_ui.missing_mic_dismissed;

    let has_banner = show_mic_voice_alert || show_desktop_sound_alert || show_missing_mic_alert;

    if hud_ui.show_audio_drawer && !hud_ui.devices_loaded {
        hud_ui.refresh_devices();
    }

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.toolbar_bg)
                .stroke(Stroke::new(1.5_f32, Color32::from_rgb(56, 189, 248)))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(10, 7)),
        )
        .show(ctx, |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    let paused = state.is_paused();
                    let elapsed = state.elapsed_secs();
                    let blink_on = paused || ((elapsed * 2.0) as u64).is_multiple_of(2);
                    let dot_color = if paused {
                        palette.warning
                    } else if blink_on {
                        palette.danger
                    } else {
                        Color32::from_rgb(120, 35, 35)
                    };
                    let (dot_rect, _) =
                        ui.allocate_exact_size(Vec2::new(12.0, 12.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot_rect.center(), 5.0, dot_color);

                    let mode_text = match state.mode {
                        RecordingMode::Video => "REC",
                        RecordingMode::Gif => "GIF",
                    };
                    ui.label(RichText::new(mode_text).strong().color(palette.text_primary));

                    let total = elapsed.floor() as u64;
                    let mins = total / 60;
                    let secs = total % 60;
                    ui.label(
                        RichText::new(format!("{mins:02}:{secs:02}"))
                            .monospace()
                            .strong()
                            .color(palette.text_primary),
                    );

                    if is_video {
                        let d_wave = state.desktop_waveform();
                        if draw_audio_waveform(
                            ui,
                            palette,
                            "D",
                            &d_wave,
                            desktop_muted,
                            desktop_avail,
                            "Desktop & Teams audio — click to mute/unmute",
                        ) {
                            event = RecordingHudEvent::ToggleDesktopMute;
                        }
                        let m_wave = state.mic_waveform();
                        if draw_audio_waveform(
                            ui,
                            palette,
                            "M",
                            &m_wave,
                            mic_muted,
                            mic_avail,
                            "Microphone audio — click to mute/unmute",
                        ) {
                            event = RecordingHudEvent::ToggleMicMute;
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Stop").color(Color32::WHITE).strong(),
                                )
                                .fill(palette.danger)
                                .stroke(Stroke::new(1.0_f32, palette.danger)),
                            )
                            .clicked()
                        {
                            event = RecordingHudEvent::Stop;
                        }
                        let pause_label = if paused { "Resume" } else { "Pause" };
                        if ui.button(pause_label).clicked() {
                            event = RecordingHudEvent::TogglePause;
                        }
                        if is_video {
                            let audio_label = if hud_ui.show_audio_drawer {
                                "Audio ▴"
                            } else {
                                "Audio ▾"
                            };
                            let audio_btn = egui::Button::new(RichText::new(audio_label).size(12.0))
                                .fill(if hud_ui.show_audio_drawer {
                                    palette.hover_bg
                                } else {
                                    palette.card_header_bg
                                })
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if hud_ui.show_audio_drawer {
                                        palette.accent
                                    } else {
                                        palette.card_border
                                    },
                                ));
                            if ui
                                .add(audio_btn)
                                .on_hover_text("Configure mic & desktop/Teams sound mid-recording")
                                .clicked()
                            {
                                hud_ui.show_audio_drawer = !hud_ui.show_audio_drawer;
                                if hud_ui.show_audio_drawer {
                                    hud_ui.refresh_devices();
                                }
                            }
                        }
                    });
                });

                // Smart sound/voice detection notification banner
                if has_banner {
                    ui.add_space(5.0);
                    egui::Frame::new()
                        .fill(palette.card_bg)
                        .stroke(Stroke::new(1.0_f32, palette.warning))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if show_mic_voice_alert {
                                    ui.label(
                                        RichText::new("Mic voice detected (currently muted)")
                                            .size(12.0)
                                            .color(palette.warning)
                                            .strong(),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.small_button("×").clicked() {
                                                hud_ui.mic_alert_dismissed = true;
                                            }
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new("Audio ▾").size(11.5),
                                                    )
                                                    .min_size(Vec2::new(0.0, 20.0)),
                                                )
                                                .clicked()
                                            {
                                                hud_ui.show_audio_drawer = true;
                                                hud_ui.refresh_devices();
                                            }
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new("Enable Mic")
                                                            .size(11.5)
                                                            .color(Color32::WHITE),
                                                    )
                                                    .fill(palette.success)
                                                    .min_size(Vec2::new(0.0, 20.0)),
                                                )
                                                .clicked()
                                            {
                                                event = RecordingHudEvent::EnableMic;
                                            }
                                        },
                                    );
                                } else if show_desktop_sound_alert {
                                    ui.label(
                                        RichText::new(
                                            "Desktop/Teams audio detected (currently muted)",
                                        )
                                        .size(12.0)
                                        .color(palette.warning)
                                        .strong(),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.small_button("×").clicked() {
                                                hud_ui.desktop_alert_dismissed = true;
                                            }
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new("Enable Desktop")
                                                            .size(11.5)
                                                            .color(Color32::WHITE),
                                                    )
                                                    .fill(palette.success)
                                                    .min_size(Vec2::new(0.0, 20.0)),
                                                )
                                                .clicked()
                                            {
                                                event = RecordingHudEvent::EnableDesktop;
                                            }
                                        },
                                    );
                                } else if show_missing_mic_alert {
                                    ui.label(
                                        RichText::new("No active microphone detected")
                                            .size(12.0)
                                            .color(palette.text_secondary),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.small_button("×").clicked() {
                                                hud_ui.missing_mic_dismissed = true;
                                            }
                                            if ui.small_button("Audio ▾").clicked() {
                                                hud_ui.show_audio_drawer = true;
                                                hud_ui.refresh_devices();
                                            }
                                            if ui.small_button("Retry").clicked() {
                                                hud_ui.refresh_devices();
                                                event = RecordingHudEvent::RetryAudioDevices;
                                            }
                                        },
                                    );
                                }
                            });
                        });
                }

                // Expandable mid-recording Audio source drawer
                if hud_ui.show_audio_drawer && is_video {
                    ui.add_space(6.0);
                    egui::Frame::new()
                        .fill(palette.card_bg)
                        .stroke(Stroke::new(1.0_f32, palette.card_border))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    let mut desk_on = !desktop_muted;
                                    if ui.checkbox(&mut desk_on, "Desktop / Teams Audio").changed()
                                    {
                                        event = RecordingHudEvent::ToggleDesktopMute;
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.small_button("Refresh").clicked() {
                                                hud_ui.refresh_devices();
                                                event = RecordingHudEvent::RetryAudioDevices;
                                            }
                                            let selected_desk = video_settings
                                                .desktop_audio_device
                                                .as_deref()
                                                .and_then(|id| {
                                                    hud_ui
                                                        .desktop_devices
                                                        .iter()
                                                        .find(|d| d.id == id)
                                                        .map(|d| d.name.clone())
                                                })
                                                .unwrap_or_else(|| {
                                                    "System Default (+ Teams)".to_string()
                                                });
                                            egui::ComboBox::from_id_salt("hud_desk_combo")
                                                .selected_text(selected_desk)
                                                .width(235.0)
                                                .show_ui(ui, |ui| {
                                                    if ui
                                                        .selectable_label(
                                                            video_settings
                                                                .desktop_audio_device
                                                                .is_none(),
                                                            "System Default (+ Teams)",
                                                        )
                                                        .clicked()
                                                    {
                                                        event =
                                                            RecordingHudEvent::SelectDesktopDevice(
                                                                None,
                                                            );
                                                    }
                                                    for dev in &hud_ui.desktop_devices {
                                                        let sel = video_settings
                                                            .desktop_audio_device
                                                            .as_deref()
                                                            == Some(dev.id.as_str());
                                                        if ui
                                                            .selectable_label(sel, &dev.name)
                                                            .clicked()
                                                        {
                                                            event = RecordingHudEvent::SelectDesktopDevice(Some(
                                                                dev.id.clone(),
                                                            ));
                                                        }
                                                    }
                                                });
                                        },
                                    );
                                });
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    let mut mic_on = !mic_muted;
                                    if ui.checkbox(&mut mic_on, "Microphone").changed() {
                                        event = RecordingHudEvent::ToggleMicMute;
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let selected_mic = video_settings
                                                .microphone_device
                                                .as_deref()
                                                .and_then(|id| {
                                                    hud_ui
                                                        .mic_devices
                                                        .iter()
                                                        .find(|d| d.id == id)
                                                        .map(|d| d.name.clone())
                                                })
                                                .unwrap_or_else(|| "System Default".to_string());
                                            egui::ComboBox::from_id_salt("hud_mic_combo")
                                                .selected_text(selected_mic)
                                                .width(235.0)
                                                .show_ui(ui, |ui| {
                                                    if ui
                                                        .selectable_label(
                                                            video_settings
                                                                .microphone_device
                                                                .is_none(),
                                                            "System Default",
                                                        )
                                                        .clicked()
                                                    {
                                                        event =
                                                            RecordingHudEvent::SelectMicDevice(None);
                                                    }
                                                    for dev in &hud_ui.mic_devices {
                                                        let sel = video_settings
                                                            .microphone_device
                                                            .as_deref()
                                                            == Some(dev.id.as_str());
                                                        if ui
                                                            .selectable_label(sel, &dev.name)
                                                            .clicked()
                                                        {
                                                            event =
                                                                RecordingHudEvent::SelectMicDevice(
                                                                    Some(dev.id.clone()),
                                                                );
                                                        }
                                                    }
                                                });
                                        },
                                    );
                                });
                            });
                        });
                }
            });
        });

    let desired_w = if is_video { 515u32 } else { 320u32 };
    let mut desired_h = 46u32;
    if has_banner {
        desired_h += 38;
    }
    if hud_ui.show_audio_drawer && is_video {
        desired_h += 76;
    }
    (event, desired_w, desired_h)
}

fn draw_audio_waveform(
    ui: &mut Ui,
    palette: &AppPalette,
    label: &str,
    bars: &[f32; 16],
    muted: bool,
    available: bool,
    tooltip: &str,
) -> bool {
    let btn = egui::Button::new(
        RichText::new(label)
            .size(10.5)
            .strong()
            .color(if muted || !available {
                Color32::WHITE
            } else {
                palette.text_primary
            }),
    )
    .fill(if muted {
        palette.danger
    } else if !available {
        palette.card_bg
    } else {
        palette.card_header_bg
    })
    .stroke(Stroke::new(
        1.0_f32,
        if muted {
            palette.danger
        } else {
            palette.card_border
        },
    ))
    .corner_radius(CornerRadius::same(4))
    .min_size(Vec2::new(20.0, 20.0));

    let clicked = ui.add(btn).on_hover_text(tooltip).clicked();

    // 16-bar live waveform box
    let wave_w = 58.0;
    let wave_h = 20.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(wave_w, wave_h), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(4), palette.card_bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0_f32, palette.card_border),
        egui::StrokeKind::Inside,
    );

    let bar_count = bars.len();
    let inner = rect.shrink2(Vec2::new(3.0, 2.0));
    let slot_w = inner.width() / (bar_count as f32);
    let cy = inner.center().y;
    for (idx, &raw_lvl) in bars.iter().enumerate() {
        // Gentle logarithmic curve so normal speech produces clear visible waves
        let boosted = (raw_lvl * 3.5).clamp(0.0, 1.0).sqrt();
        let bar_h = (boosted * inner.height()).max(2.0);
        let bx = inner.min.x + (idx as f32) * slot_w + 0.5;
        let bw = (slot_w - 1.2).max(1.5);
        let bar_rect = egui::Rect::from_center_size(Pos2::new(bx + bw * 0.5, cy), Vec2::new(bw, bar_h));
        let col = if !available {
            Color32::from_gray(95)
        } else if muted {
            // Subtle amber ghost wave when muted so detected voice/sound is still visible!
            Color32::from_rgba_unmultiplied(245, 166, 35, if raw_lvl > 0.03 { 200 } else { 70 })
        } else if raw_lvl > 0.85 {
            palette.danger
        } else if label == "M" {
            Color32::from_rgb(56, 189, 248)
        } else {
            palette.success
        };
        painter.rect_filled(bar_rect, CornerRadius::same(1), col);
    }

    clicked
}