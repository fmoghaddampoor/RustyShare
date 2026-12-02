use crate::audio::{list_desktop_output_devices, list_microphone_devices, AudioDeviceInfo};
use crate::capture::CaptureRect;
use crate::config::VideoSettings;
use crate::recording::{LiveDrawingStroke, RecordingMode, RecordingState};
use crate::ui::theme::{styled_checkbox, with_usage_tip, AppPalette};
use egui::{
    Color32, CornerRadius, CursorIcon, FontId, Painter, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui, Vec2, ViewportCommand,
};
use std::sync::atomic::Ordering;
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

/// Renders the visual 3-2-1 recording countdown HUD with animated bluish ring and drag support.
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
                let (ring_rect, ring_resp) =
                    ui.allocate_exact_size(Vec2::new(76.0, 76.0), Sense::click_and_drag());
                handle_drag_response(ctx, &ring_resp);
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
                    arc_pts.push(Pos2::new(
                        center.x + radius * ang.cos(),
                        center.y + radius * ang.sin(),
                    ));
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
                let title_resp = ui
                    .label(
                        RichText::new("Starting video recording...")
                            .size(13.0)
                            .strong()
                            .color(palette.text_primary),
                    )
                    .interact(Sense::click_and_drag());
                handle_drag_response(ctx, &title_resp);

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let pad = ((ui.available_width() - 168.0) * 0.5).max(0.0);
                    ui.add_space(pad);
                    if with_usage_tip(
                        ui.add(
                            egui::Button::new(
                                RichText::new("Start Now").color(Color32::WHITE).strong(),
                            )
                            .fill(palette.accent)
                            .stroke(Stroke::new(1.0_f32, palette.accent)),
                        ),
                        "Skip Countdown & Start Recording",
                        "Immediately begins video recording without waiting for the remaining timer.",
                    )
                    .clicked()
                    {
                        event = CountdownEvent::StartNow;
                    }
                    if with_usage_tip(
                        ui.button("Cancel (Esc)"),
                        "Cancel Scheduled Recording",
                        "Abort recording setup and return to RustyShare.",
                    )
                    .clicked()
                    {
                        event = CountdownEvent::Cancel;
                    }
                });
            });
        });

    event
}

/// Renders the always-on-top movable capture-excluded Recording HUD with vector icons,
/// live waveforms, voice/sound detection alerts, and mid-recording Audio controls.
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
    let has_audio_controls = matches!(state.mode, RecordingMode::Video | RecordingMode::Audio);
    let mic_muted = state.is_mic_muted();
    let desktop_muted = state.is_desktop_muted();
    let mic_avail = state.is_mic_available();
    let desktop_avail = state.is_desktop_available();

    let now = Instant::now();
    if has_audio_controls && mic_muted && mic_avail && state.mic_raw_peak() > 0.035 {
        let _ = hud_ui.mic_voice_since.get_or_insert(now);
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

    if has_audio_controls && desktop_muted && desktop_avail && state.desktop_raw_peak() > 0.025 {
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

    let show_mic_voice_alert = has_audio_controls
        && mic_muted
        && !hud_ui.mic_alert_dismissed
        && hud_ui
            .mic_voice_since
            .is_some_and(|s| s.elapsed().as_millis() >= 220);
    let show_desktop_sound_alert = has_audio_controls
        && desktop_muted
        && !hud_ui.desktop_alert_dismissed
        && hud_ui
            .desktop_sound_since
            .is_some_and(|s| s.elapsed().as_millis() >= 220);
    let show_missing_mic_alert = has_audio_controls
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
                    ui.spacing_mut().item_spacing.x = 6.0;

                    // 6-dot drag grip makes it clear the HUD can be dragged anywhere on screen
                    let (grip_rect, grip_resp) =
                        ui.allocate_exact_size(Vec2::new(12.0, 24.0), Sense::click_and_drag());
                    paint_drag_grip(ui.painter(), grip_rect, palette.text_secondary);
                    handle_drag_response(ctx, &grip_resp.on_hover_text("Drag to move recording bar"));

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
                        ui.allocate_exact_size(Vec2::new(10.0, 10.0), Sense::hover());
                    ui.painter().circle_filled(dot_rect.center(), 4.5, dot_color);

                    let mode_text = match state.mode {
                        RecordingMode::Video => "REC",
                        RecordingMode::Gif => "GIF",
                        RecordingMode::Audio => "AUD",
                    };
                    let mode_resp = ui
                        .label(RichText::new(mode_text).strong().color(palette.text_primary))
                        .interact(Sense::click_and_drag());
                    handle_drag_response(ctx, &mode_resp);

                    let total = elapsed.floor() as u64;
                    let mins = total / 60;
                    let secs = total % 60;
                    let time_resp = ui
                        .label(
                            RichText::new(format!("{mins:02}:{secs:02}"))
                                .monospace()
                                .strong()
                                .color(palette.text_primary),
                        )
                        .interact(Sense::click_and_drag());
                    handle_drag_response(ctx, &time_resp);

                    if has_audio_controls {
                        let d_wave = state.desktop_waveform();
                        if draw_audio_waveform(
                            ui,
                            palette,
                            true,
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
                            false,
                            &m_wave,
                            mic_muted,
                            mic_avail,
                            "Microphone audio — click to mute/unmute",
                        ) {
                            event = RecordingHudEvent::ToggleMicMute;
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;

                        if hud_stop_button(ui, palette) {
                            event = RecordingHudEvent::Stop;
                        }

                        if hud_pause_button(ui, palette, paused) {
                            event = RecordingHudEvent::TogglePause;
                        }

                        if has_audio_controls
                            && hud_audio_drawer_button(ui, palette, hud_ui.show_audio_drawer)
                        {
                            hud_ui.show_audio_drawer = !hud_ui.show_audio_drawer;
                            if hud_ui.show_audio_drawer {
                                hud_ui.refresh_devices();
                            }
                        }

                        if is_video {
                            let draw_on = state.drawing_enabled.load(Ordering::Relaxed);
                            let draw_btn = egui::Button::new(
                                RichText::new(if draw_on { "Draw ON" } else { "Draw" })
                                    .size(11.5)
                                    .color(if draw_on {
                                        Color32::WHITE
                                    } else {
                                        palette.text_primary
                                    }),
                            )
                            .fill(if draw_on {
                                palette.accent
                            } else {
                                palette.card_bg
                            })
                            .stroke(Stroke::new(1.0_f32, palette.card_border))
                            .min_size(Vec2::new(48.0, 24.0));
                            if with_usage_tip(
                                ui.add(draw_btn),
                                "Live Screen Drawing While Recording",
                                "When ON, captures mouse drags over the recording region and burns strokes into video.",
                            )
                            .clicked()
                            {
                                state.drawing_enabled.store(!draw_on, Ordering::Relaxed);
                            }

                            let has_ink = state
                                .live_strokes
                                .lock()
                                .is_ok_and(|g| !g.is_empty());
                            if has_ink
                                && with_usage_tip(
                                    ui.add(
                                        egui::Button::new(RichText::new("Clear").size(11.0))
                                            .min_size(Vec2::new(38.0, 24.0)),
                                    ),
                                    "Clear Live Drawing Ink",
                                    "Erases all currently visible freehand strokes from the live recording.",
                                )
                                .clicked()
                            {
                                if let Ok(mut g) = state.live_strokes.lock() {
                                    g.clear();
                                }
                            }
                        }
                    });
                });

                if is_video && state.drawing_enabled.load(Ordering::Relaxed) {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Live Ink:")
                                .size(11.0)
                                .color(palette.text_secondary),
                        );
                        let cur_col = state
                            .draw_color_rgba
                            .lock()
                            .map(|g| *g)
                            .unwrap_or([239, 68, 68, 255]);
                        for rgba in [
                            [239, 68, 68, 255],
                            [56, 189, 248, 255],
                            [250, 204, 21, 255],
                            [34, 197, 94, 255],
                        ] {
                            let c = Color32::from_rgb(rgba[0], rgba[1], rgba[2]);
                            let selected = cur_col == rgba;
                            let btn = egui::Button::new(" ")
                                .fill(c)
                                .stroke(Stroke::new(
                                    if selected { 2.0_f32 } else { 1.0_f32 },
                                    if selected {
                                        Color32::WHITE
                                    } else {
                                        palette.card_border
                                    },
                                ))
                                .min_size(Vec2::new(18.0, 18.0));
                            if with_usage_tip(
                                ui.add(btn),
                                "Select Live Ink Color",
                                "Sets the brush color used when dragging inside the recording area.",
                            )
                            .clicked()
                            {
                                if let Ok(mut g) = state.draw_color_rgba.lock() {
                                    *g = rgba;
                                }
                            }
                        }
                        let mut clicks = state.highlight_clicks.load(Ordering::Relaxed);
                        if with_usage_tip(
                            styled_checkbox(ui, palette, &mut clicks, "Clicks"),
                            "Mouse Click Ripple Visualizer",
                            "Highlight left, right, and middle mouse clicks with animated rings in the video.",
                        )
                        .changed()
                        {
                            state.highlight_clicks.store(clicks, Ordering::Relaxed);
                        }
                        let mut keys = state.show_keystrokes.load(Ordering::Relaxed);
                        if with_usage_tip(
                            styled_checkbox(ui, palette, &mut keys, "Keys"),
                            "Keystroke HUD Overlay",
                            "Show pressed keyboard shortcuts as an on-screen pill near the bottom edge.",
                        )
                        .changed()
                        {
                            state.show_keystrokes.store(keys, Ordering::Relaxed);
                        }
                    });
                }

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
                                            if with_usage_tip(
                                                ui.small_button("×"),
                                                "Dismiss Alert",
                                                "Hide this muted microphone reminder.",
                                            )
                                            .clicked()
                                            {
                                                hud_ui.mic_alert_dismissed = true;
                                            }
                                            if with_usage_tip(
                                                ui.add(
                                                    egui::Button::new(
                                                        RichText::new("Audio...").size(11.5),
                                                    )
                                                    .min_size(Vec2::new(0.0, 20.0)),
                                                ),
                                                "Open Audio Source Drawer",
                                                "Pick microphone or desktop playback endpoints mid-recording.",
                                            )
                                            .clicked()
                                            {
                                                hud_ui.show_audio_drawer = true;
                                                hud_ui.refresh_devices();
                                            }
                                            if with_usage_tip(
                                                ui.add(
                                                    egui::Button::new(
                                                        RichText::new("Enable Mic")
                                                            .size(11.5)
                                                            .color(Color32::WHITE),
                                                    )
                                                    .fill(palette.success)
                                                    .min_size(Vec2::new(0.0, 20.0)),
                                                ),
                                                "Unmute Microphone Now",
                                                "Immediately begins mixing microphone input into the active recording.",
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
                                            if with_usage_tip(
                                                ui.small_button("×"),
                                                "Dismiss Alert",
                                                "Hide this muted desktop sound reminder.",
                                            )
                                            .clicked()
                                            {
                                                hud_ui.desktop_alert_dismissed = true;
                                            }
                                            if with_usage_tip(
                                                ui.add(
                                                    egui::Button::new(
                                                        RichText::new("Enable Desktop")
                                                            .size(11.5)
                                                            .color(Color32::WHITE),
                                                    )
                                                    .fill(palette.success)
                                                    .min_size(Vec2::new(0.0, 20.0)),
                                                ),
                                                "Unmute Desktop / Teams Audio",
                                                "Immediately captures system loopback sound into the active recording.",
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
                                            if with_usage_tip(
                                                ui.small_button("×"),
                                                "Dismiss Notice",
                                                "Hide missing microphone banner.",
                                            )
                                            .clicked()
                                            {
                                                hud_ui.missing_mic_dismissed = true;
                                            }
                                            if with_usage_tip(
                                                ui.small_button("Audio..."),
                                                "Open Audio Drawer",
                                                "Select a specific microphone device manually.",
                                            )
                                            .clicked()
                                            {
                                                hud_ui.show_audio_drawer = true;
                                                hud_ui.refresh_devices();
                                            }
                                            if with_usage_tip(
                                                ui.small_button("Retry"),
                                                "Re-scan Audio Devices",
                                                "Hot-detect newly plugged USB/Bluetooth microphones mid-recording.",
                                            )
                                            .clicked()
                                            {
                                                hud_ui.refresh_devices();
                                                event = RecordingHudEvent::RetryAudioDevices;
                                            }
                                        },
                                    );
                                }
                            });
                        });
                }

                // Expandable mid-recording Audio source drawer (uses common styled_checkbox)
                if hud_ui.show_audio_drawer && has_audio_controls {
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
                                    if with_usage_tip(
                                        styled_checkbox(
                                            ui,
                                            palette,
                                            &mut desk_on,
                                            "Desktop / Teams Audio",
                                        ),
                                        "Record System / Desktop Audio",
                                        "Toggle live loopback capture of speakers/headset audio.",
                                    )
                                    .changed()
                                    {
                                        event = RecordingHudEvent::ToggleDesktopMute;
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if with_usage_tip(
                                                ui.small_button("Refresh"),
                                                "Refresh WASAPI Endpoints",
                                                "Re-enumerate playback & microphone devices now.",
                                            )
                                            .clicked()
                                            {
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
                                            let desk_combo = egui::ComboBox::from_id_salt("hud_desk_combo")
                                                .selected_text(selected_desk)
                                                .width(230.0)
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
                                            with_usage_tip(
                                                desk_combo.response,
                                                "Desktop Loopback Output Device",
                                                "Switch which speaker/headset playback stream is recorded live.",
                                            );
                                        },
                                    );
                                });
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    let mut mic_on = !mic_muted;
                                    if with_usage_tip(
                                        styled_checkbox(ui, palette, &mut mic_on, "Microphone"),
                                        "Record Microphone Input",
                                        "Toggle capturing your microphone into the recording.",
                                    )
                                    .changed()
                                    {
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
                                            let mic_combo = egui::ComboBox::from_id_salt("hud_mic_combo")
                                                .selected_text(selected_mic)
                                                .width(230.0)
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
                                            with_usage_tip(
                                                mic_combo.response,
                                                "Microphone Input Device",
                                                "Switch active microphone source live without stopping.",
                                            );
                                        },
                                    );
                                });
                            });
                        });
                }
            });
        });

    let desired_w = if is_video {
        610u32
    } else if has_audio_controls {
        480u32
    } else {
        290u32
    };
    let mut desired_h = 46u32;
    if is_video && state.drawing_enabled.load(Ordering::Relaxed) {
        desired_h += 28;
    }
    if has_banner {
        desired_h += 38;
    }
    if hud_ui.show_audio_drawer && has_audio_controls {
        desired_h += 76;
    }
    (event, desired_w, desired_h)
}

/// Renders an interactive transparent topmost live-drawing viewport covering `rect` during video recording.
pub fn render_live_drawing_overlay(
    ctx: &egui::Context,
    state: &std::sync::Arc<RecordingState>,
    rect: CaptureRect,
    active_stroke: &std::sync::Arc<std::sync::Mutex<Option<LiveDrawingStroke>>>,
) {
    let vp_id = egui::ViewportId::from_hash_of("rustyshare_live_recording_draw_overlay");
    if !state.drawing_enabled.load(Ordering::Relaxed) || rect.width == 0 || rect.height == 0 {
        ctx.send_viewport_cmd_to(vp_id, ViewportCommand::Close);
        return;
    }

    let state_clone = std::sync::Arc::clone(state);
    let active_clone = std::sync::Arc::clone(active_stroke);
    let builder = egui::ViewportBuilder::default()
        .with_title("RustyShare Live Draw")
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_taskbar(false)
        .with_position(Pos2::new(rect.x as f32, rect.y as f32))
        .with_inner_size(Vec2::new(rect.width as f32, rect.height as f32));

    ctx.show_viewport_deferred(vp_id, builder, move |ctx, _class| {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::from_rgba_unmultiplied(0, 0, 0, 6)))
            .show(ctx, |ui| {
                let area = ui.max_rect();
                let resp = ui.allocate_rect(area, Sense::drag());
                let painter = ui.painter();
                painter.rect_stroke(
                    area.shrink(1.0),
                    CornerRadius::ZERO,
                    Stroke::new(2.0_f32, Color32::from_rgb(56, 189, 248)),
                    StrokeKind::Inside,
                );

                if let Some(pos) = resp.interact_pointer_pos() {
                    let sx = rect.x + pos.x.round() as i32;
                    let sy = rect.y + pos.y.round() as i32;
                    if resp.drag_started() {
                        let col = state_clone
                            .draw_color_rgba
                            .lock()
                            .map(|g| *g)
                            .unwrap_or([239, 68, 68, 255]);
                        if let Ok(mut g) = active_clone.lock() {
                            *g = Some(LiveDrawingStroke {
                                points: vec![(sx, sy)],
                                color_rgba: col,
                                thickness: 4.0,
                            });
                        }
                    } else if resp.dragged() {
                        if let Ok(mut g) = active_clone.lock() {
                            if let Some(ref mut st) = *g {
                                st.points.push((sx, sy));
                            }
                        }
                    }
                }
                if resp.drag_stopped() {
                    if let Ok(mut g) = active_clone.lock() {
                        if let Some(done) = g.take() {
                            if let Ok(mut all) = state_clone.live_strokes.lock() {
                                all.push(done);
                            }
                        }
                    }
                }

                let paint_stroke = |st: &LiveDrawingStroke| {
                    let c = Color32::from_rgba_unmultiplied(
                        st.color_rgba[0],
                        st.color_rgba[1],
                        st.color_rgba[2],
                        st.color_rgba[3],
                    );
                    let pts: Vec<Pos2> = st
                        .points
                        .iter()
                        .map(|(x, y)| Pos2::new((*x - rect.x) as f32, (*y - rect.y) as f32))
                        .collect();
                    if pts.len() >= 2 {
                        painter.add(egui::Shape::line(pts, Stroke::new(st.thickness, c)));
                    }
                };

                if let Ok(all) = state_clone.live_strokes.lock() {
                    for st in all.iter() {
                        paint_stroke(st);
                    }
                }
                if let Ok(cur) = active_clone.lock() {
                    if let Some(ref st) = *cur {
                        paint_stroke(st);
                    }
                }
            });
    });
}

fn handle_drag_response(ctx: &egui::Context, resp: &egui::Response) {
    if resp.dragged() || (resp.hovered() && ctx.input(|i| i.pointer.primary_down())) {
        ctx.set_cursor_icon(CursorIcon::Grabbing);
    } else if resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::Grab);
    }
    if resp.drag_started() {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

fn paint_drag_grip(painter: &Painter, rect: Rect, color: Color32) {
    let cx = rect.center().x;
    let cy = rect.center().y;
    for row in [-4.5_f32, 0.0, 4.5] {
        for col in [-2.2_f32, 2.2] {
            painter.circle_filled(Pos2::new(cx + col, cy + row), 1.15, color);
        }
    }
}

fn hud_stop_button(ui: &mut Ui, palette: &AppPalette) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(62.0, 26.0), Sense::click());
    let hovered = resp.hovered();
    let fill = if hovered {
        Color32::from_rgb(245, 86, 90)
    } else {
        palette.danger
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), fill);

    let sq = Rect::from_center_size(
        Pos2::new(rect.min.x + 14.0, rect.center().y),
        Vec2::splat(9.0),
    );
    painter.rect_filled(sq, CornerRadius::same(2), Color32::WHITE);
    painter.text(
        Pos2::new(rect.min.x + 24.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        "Stop",
        FontId::proportional(12.5),
        Color32::WHITE,
    );
    with_usage_tip(
        resp,
        "Stop & Save Recording",
        "Finalizes video/GIF/audio encoding and opens the result in History (Ctrl+Shift+X).",
    )
    .clicked()
}

fn hud_pause_button(ui: &mut Ui, palette: &AppPalette, paused: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(30.0, 26.0), Sense::click());
    let hovered = resp.hovered();
    let fill = if hovered {
        palette.hover_bg
    } else if paused {
        palette.accent
    } else {
        palette.card_header_bg
    };
    let border = if hovered || paused {
        palette.accent
    } else {
        palette.card_border
    };
    let fg = if paused {
        Color32::WHITE
    } else {
        palette.text_primary
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );

    let c = rect.center();
    if paused {
        // Play triangle to resume
        let pts = vec![
            Pos2::new(c.x - 4.0, c.y - 5.5),
            Pos2::new(c.x + 5.5, c.y),
            Pos2::new(c.x - 4.0, c.y + 5.5),
        ];
        painter.add(egui::Shape::convex_polygon(pts, fg, Stroke::NONE));
    } else {
        // Crisp two vertical pause bars
        let b1 = Rect::from_center_size(Pos2::new(c.x - 3.2, c.y), Vec2::new(3.0, 11.0));
        let b2 = Rect::from_center_size(Pos2::new(c.x + 3.2, c.y), Vec2::new(3.0, 11.0));
        painter.rect_filled(b1, CornerRadius::same(1), fg);
        painter.rect_filled(b2, CornerRadius::same(1), fg);
    }

    let (tip_s, tip_u) = if paused {
        ("Resume Recording", "Continue capturing video/audio frames into the same output file.")
    } else {
        ("Pause Recording", "Temporarily freeze capture; resume cleanly without splitting the clip.")
    };
    with_usage_tip(resp, tip_s, tip_u).clicked()
}

fn hud_audio_drawer_button(ui: &mut Ui, palette: &AppPalette, open: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(36.0, 26.0), Sense::click());
    let hovered = resp.hovered();
    let fill = if hovered || open {
        palette.hover_bg
    } else {
        palette.card_header_bg
    };
    let border = if hovered || open {
        palette.accent
    } else {
        palette.card_border
    };
    let fg = if open {
        palette.accent
    } else {
        palette.text_primary
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );

    // Three equalizer/mixer fader sliders icon + tiny open/closed chevron
    let c = Pos2::new(rect.center().x - 5.0, rect.center().y);
    let st = Stroke::new(1.5_f32, fg);
    for (dx, knob_dy) in [(-4.5_f32, -2.5_f32), (0.0, 2.5), (4.5, -1.5)] {
        let x = c.x + dx;
        painter.line_segment([Pos2::new(x, c.y - 5.5), Pos2::new(x, c.y + 5.5)], st);
        painter.circle_filled(Pos2::new(x, c.y + knob_dy), 1.9, fg);
    }

    let cx = rect.max.x - 8.5;
    let cy = rect.center().y;
    let dir = if open { -2.2_f32 } else { 2.2_f32 };
    let chev = Stroke::new(1.4_f32, fg);
    painter.line_segment([Pos2::new(cx - 3.0, cy - dir * 0.5), Pos2::new(cx, cy + dir)], chev);
    painter.line_segment([Pos2::new(cx, cy + dir), Pos2::new(cx + 3.0, cy - dir * 0.5)], chev);

    with_usage_tip(
        resp,
        "Mid-Recording Audio Sources",
        "Open or close live device selection for Desktop loopback and Microphone inputs.",
    )
    .clicked()
}

fn draw_audio_waveform(
    ui: &mut Ui,
    palette: &AppPalette,
    is_desktop: bool,
    bars: &[f32; 16],
    muted: bool,
    available: bool,
    tooltip: &str,
) -> bool {
    let (icon_rect, icon_resp) = ui.allocate_exact_size(Vec2::new(26.0, 24.0), Sense::click());
    let hovered = icon_resp.hovered();
    let fill = if muted {
        palette.danger
    } else if hovered {
        palette.hover_bg
    } else if !available {
        palette.card_bg
    } else {
        palette.card_header_bg
    };
    let border = if muted {
        palette.danger
    } else if hovered {
        palette.accent
    } else {
        palette.card_border
    };
    let fg = if muted || !available {
        Color32::WHITE
    } else {
        palette.text_primary
    };

    let painter = ui.painter();
    painter.rect_filled(icon_rect, CornerRadius::same(5), fill);
    painter.rect_stroke(
        icon_rect,
        CornerRadius::same(5),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    if is_desktop {
        paint_speaker_icon(painter, icon_rect.center(), fg, muted);
    } else {
        paint_mic_icon(painter, icon_rect.center(), fg, muted);
    }
    let clicked = with_usage_tip(
        icon_resp,
        if is_desktop {
            "Toggle Desktop / System Audio"
        } else {
            "Toggle Microphone Input"
        },
        tooltip,
    )
    .clicked();

    // 16-bar live waveform box
    let wave_w = 56.0;
    let wave_h = 24.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(wave_w, wave_h), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(5), palette.card_bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(1.0_f32, palette.card_border),
        StrokeKind::Inside,
    );

    let bar_count = bars.len();
    let inner = rect.shrink2(Vec2::new(3.0, 3.0));
    let slot_w = inner.width() / (bar_count as f32);
    let cy = inner.center().y;
    for (idx, &raw_lvl) in bars.iter().enumerate() {
        let boosted = (raw_lvl * 3.5).clamp(0.0, 1.0).sqrt();
        let bar_h = (boosted * inner.height()).max(2.0);
        let bx = inner.min.x + (idx as f32) * slot_w + 0.5;
        let bw = (slot_w - 1.2).max(1.5);
        let bar_rect = Rect::from_center_size(Pos2::new(bx + bw * 0.5, cy), Vec2::new(bw, bar_h));
        let col = if !available {
            Color32::from_gray(95)
        } else if muted {
            Color32::from_rgba_unmultiplied(245, 166, 35, if raw_lvl > 0.03 { 200 } else { 70 })
        } else if raw_lvl > 0.85 {
            palette.danger
        } else if !is_desktop {
            Color32::from_rgb(56, 189, 248)
        } else {
            palette.success
        };
        painter.rect_filled(bar_rect, CornerRadius::same(1), col);
    }

    clicked
}

fn paint_speaker_icon(painter: &Painter, c: Pos2, fg: Color32, muted: bool) {
    let cone = vec![
        Pos2::new(c.x - 6.0, c.y - 2.2),
        Pos2::new(c.x - 3.2, c.y - 2.2),
        Pos2::new(c.x + 0.5, c.y - 5.2),
        Pos2::new(c.x + 0.5, c.y + 5.2),
        Pos2::new(c.x - 3.2, c.y + 2.2),
        Pos2::new(c.x - 6.0, c.y + 2.2),
    ];
    painter.add(egui::Shape::convex_polygon(cone, fg, Stroke::NONE));

    let st = Stroke::new(1.4_f32, fg);
    if !muted {
        painter.line_segment(
            [Pos2::new(c.x + 3.0, c.y - 2.5), Pos2::new(c.x + 4.2, c.y),],
            st,
        );
        painter.line_segment(
            [Pos2::new(c.x + 4.2, c.y), Pos2::new(c.x + 3.0, c.y + 2.5)],
            st,
        );
        painter.line_segment(
            [Pos2::new(c.x + 5.4, c.y - 4.4), Pos2::new(c.x + 6.9, c.y)],
            st,
        );
        painter.line_segment(
            [Pos2::new(c.x + 6.9, c.y), Pos2::new(c.x + 5.4, c.y + 4.4)],
            st,
        );
    } else {
        let slash = Stroke::new(1.7_f32, Color32::WHITE);
        painter.line_segment(
            [Pos2::new(c.x + 2.5, c.y - 3.0), Pos2::new(c.x + 6.5, c.y + 3.0)],
            slash,
        );
        painter.line_segment(
            [Pos2::new(c.x + 6.5, c.y - 3.0), Pos2::new(c.x + 2.5, c.y + 3.0)],
            slash,
        );
    }
}

fn paint_mic_icon(painter: &Painter, c: Pos2, fg: Color32, muted: bool) {
    let cap = Rect::from_center_size(Pos2::new(c.x, c.y - 2.0), Vec2::new(5.4, 8.2));
    painter.rect_filled(cap, CornerRadius::same(3), fg);
    let st = Stroke::new(1.4_f32, fg);
    painter.line_segment(
        [Pos2::new(c.x - 4.4, c.y - 1.5), Pos2::new(c.x - 4.4, c.y + 1.5)],
        st,
    );
    painter.line_segment(
        [Pos2::new(c.x - 4.4, c.y + 1.5), Pos2::new(c.x, c.y + 3.8)],
        st,
    );
    painter.line_segment(
        [Pos2::new(c.x, c.y + 3.8), Pos2::new(c.x + 4.4, c.y + 1.5)],
        st,
    );
    painter.line_segment(
        [Pos2::new(c.x + 4.4, c.y + 1.5), Pos2::new(c.x + 4.4, c.y - 1.5)],
        st,
    );
    painter.line_segment([Pos2::new(c.x, c.y + 3.8), Pos2::new(c.x, c.y + 6.5)], st);
    painter.line_segment(
        [Pos2::new(c.x - 3.0, c.y + 6.5), Pos2::new(c.x + 3.0, c.y + 6.5)],
        st,
    );
    if muted {
        painter.line_segment(
            [Pos2::new(c.x - 6.0, c.y + 5.5), Pos2::new(c.x + 6.0, c.y - 6.0)],
            Stroke::new(1.8_f32, Color32::WHITE),
        );
    }
}