use crate::audio::{
    list_desktop_output_devices, list_microphone_devices, AudioDeviceInfo,
};
use crate::config::{
    AppSettings, AudioOnlyFormat, ImageFormatSetting, ThemeMode, VideoCodec, VideoContainer,
    WebcamCorner,
};
use crate::recording::{list_webcam_devices, WebcamDeviceInfo};
use crate::ui::theme::{styled_checkbox, with_usage_tip, AppPalette};
use crate::uploader::{
    CustomHttpBodyMode, FtpProtocol, UploaderProvider, UrlShortenerProvider, WatchFolderRule,
};
use egui::{CornerRadius, RichText, Stroke, Ui};

/// Active tab inside Application Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    ImageAndGif,
    VideoAndAudio,
    UploadersAndWatch,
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

/// Stateful helper holding refreshed WASAPI & webcam device lists for the Settings UI.
pub struct SettingsViewState {
    pub active_tab: SettingsTab,
    desktop_devices: Vec<AudioDeviceInfo>,
    mic_devices: Vec<AudioDeviceInfo>,
    webcam_devices: Vec<WebcamDeviceInfo>,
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
            webcam_devices: Vec::new(),
            devices_loaded: false,
        }
    }

    /// Refreshes active WASAPI desktop playback, microphone, and webcam endpoints.
    pub fn refresh_audio_devices(&mut self) {
        self.desktop_devices = list_desktop_output_devices().unwrap_or_default();
        self.mic_devices = list_microphone_devices().unwrap_or_default();
        self.webcam_devices = list_webcam_devices();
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
            tab_btn(
                ui,
                palette,
                &mut self.active_tab,
                SettingsTab::General,
                "General & Output",
                "General & Capture Output Settings",
                "Switch theme, save folder, filename tokens, target monitor, startup & toast alerts.",
            );
            tab_btn(
                ui,
                palette,
                &mut self.active_tab,
                SettingsTab::ImageAndGif,
                "Image & GIF",
                "Image Format & GIF Recording Settings",
                "Switch PNG/JPEG quality, GIF frame rate, scale, and color quantization speed.",
            );
            tab_btn(
                ui,
                palette,
                &mut self.active_tab,
                SettingsTab::VideoAndAudio,
                "Video & Audio",
                "Video, Audio & Webcam PiP Settings",
                "Configure MP4/WebM codec, FPS/bitrate, countdown, overlays, WASAPI audio & webcam.",
            );
            tab_btn(
                ui,
                palette,
                &mut self.active_tab,
                SettingsTab::UploadersAndWatch,
                "Uploaders & Watch",
                "Cloud Uploaders, URL Shortener & Watch Folders",
                "Configure Imgur, S3/R2, FTP/SFTP, Drive, Gist, Pastebin, custom HTTP & watch folders.",
            );
            tab_btn(
                ui,
                palette,
                &mut self.active_tab,
                SettingsTab::McpControl,
                "MCP / AI Control",
                "Model Context Protocol (AI Automation)",
                "Enable local IPC port and copy the ready-to-paste MCP server JSON config.",
            );
        });
        ui.add_space(10.0);

        let frame = egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(Stroke::new(1.0_f32, palette.card_border))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::same(16));

        frame.show(ui, |ui| {
            ui.spacing_mut().interact_size.y = 26.0;
            egui::ScrollArea::vertical().show(ui, |ui| match self.active_tab {
                SettingsTab::General => {
                    let mut changed = false;
                    let mut theme_changed = None;

                    ui.label(RichText::new("Appearance").strong().color(palette.text_primary));
                    ui.horizontal(|ui| {
                        ui.label("Theme Mode:");
                        if choice_btn(
                            ui,
                            palette,
                            settings.theme == ThemeMode::Dark,
                            "Dark Mode",
                            "Use dark UI palette",
                            "Click to apply the dark theme across the dashboard, editor, and overlays.",
                        ) && settings.theme != ThemeMode::Dark
                        {
                            settings.theme = ThemeMode::Dark;
                            theme_changed = Some(ThemeMode::Dark);
                            changed = true;
                        }
                        if choice_btn(
                            ui,
                            palette,
                            settings.theme == ThemeMode::Light,
                            "Light Mode",
                            "Use crisp light UI palette",
                            "Click to apply the bright light theme across all RustyShare windows.",
                        ) && settings.theme != ThemeMode::Light
                        {
                            settings.theme = ThemeMode::Light;
                            theme_changed = Some(ThemeMode::Light);
                            changed = true;
                        }
                    });
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.always_on_top,
                            "Keep main window always on top",
                        ),
                        "Pin main dashboard above other windows",
                        "Check to keep RustyShare floating on top while browsing other apps.",
                    )
                    .changed();

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(RichText::new("Capture Output").strong().color(palette.text_primary));
                    ui.horizontal(|ui| {
                        ui.label("Output Folder:");
                        let mut dir_str = settings.output_directory.to_string_lossy().to_string();
                        if with_usage_tip(
                            ui.add(egui::TextEdit::singleline(&mut dir_str).desired_width(320.0)),
                            "Capture save directory",
                            "Type or browse for the root folder where screenshots, GIFs, and videos are saved.",
                        )
                        .changed()
                        {
                            settings.output_directory = dir_str.into();
                            changed = true;
                        }
                        if with_usage_tip(
                            ui.button("Browse..."),
                            "Choose save folder",
                            "Click to open a Windows folder picker for captures.",
                        )
                        .clicked()
                        {
                            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                settings.output_directory = folder;
                                changed = true;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Filename Template:");
                        changed |= with_usage_tip(
                            ui.add(
                                egui::TextEdit::singleline(&mut settings.filename_template)
                                    .desired_width(260.0),
                            ),
                            "Auto-naming template with ShareX tokens",
                            "Customize names with %Y %m %d %H %M %S, %t (window), %pn (process), %i (counter), %width, %height.",
                        )
                        .changed();
                    });
                    ui.label(
                        RichText::new("Tokens: %Y %m %d %H %M %S  ·  %t (window title)  %pn (process)  %i (counter)  %width  %height")
                            .size(11.0)
                            .color(palette.text_secondary),
                    );
                    let monitors = crate::capture::enumerate_monitors();
                    if !monitors.is_empty() {
                        if settings.capture_monitor_index >= monitors.len() {
                            settings.capture_monitor_index = 0;
                        }
                        let cur_label = format!(
                            "Monitor {} ({}×{})",
                            settings.capture_monitor_index + 1,
                            monitors[settings.capture_monitor_index].rect.width,
                            monitors[settings.capture_monitor_index].rect.height
                        );
                        ui.horizontal(|ui| {
                            ui.label("Target Monitor (Hotkey):");
                            let mon_resp = egui::ComboBox::from_id_salt("settings_target_monitor")
                                .selected_text(cur_label)
                                .show_ui(ui, |ui| {
                                    for (idx, m) in monitors.iter().enumerate() {
                                        let lbl = format!(
                                            "Monitor {} ({}×{}{})",
                                            idx + 1,
                                            m.rect.width,
                                            m.rect.height,
                                            if m.is_primary { ", Primary" } else { "" }
                                        );
                                        if ui
                                            .selectable_value(
                                                &mut settings.capture_monitor_index,
                                                idx,
                                                lbl,
                                            )
                                            .changed()
                                        {
                                            changed = true;
                                        }
                                    }
                                });
                            with_usage_tip(
                                mon_resp.response,
                                "Target monitor for Capture Specific Monitor hotkey",
                                "Select which physical display is snapped when triggering the Monitor hotkey.",
                            );
                        });
                    }

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(RichText::new("System & Tray Behavior").strong().color(palette.text_primary));
                    if with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.start_with_windows,
                            "Start RustyShare automatically when signing into Windows",
                        ),
                        "Launch at Windows startup",
                        "Check to register RustyShare in Windows startup so hotkeys are always ready.",
                    )
                    .changed()
                    {
                        let _ = crate::ui::win32_window::set_start_with_windows(settings.start_with_windows);
                        changed = true;
                    }
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.start_minimized_to_tray,
                            "Start minimized to system tray",
                        ),
                        "Start silently in tray",
                        "Check to open only the system tray icon on launch; double-click tray icon anytime to show UI.",
                    )
                    .changed();
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.close_to_tray,
                            "Minimize to tray instead of exiting on close",
                        ),
                        "Hide to tray on window close (×)",
                        "When checked, clicking × hides to tray so global hotkeys keep running; use Tray -> Exit to quit.",
                    )
                    .changed();

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(RichText::new("After Capture & OCR Tasks").strong().color(palette.text_primary));
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.after_capture.copy_image_to_clipboard,
                            "Copy image to clipboard",
                        ),
                        "Auto-copy captured screenshots",
                        "Check to place new screenshots directly onto the clipboard for instant Ctrl+V pasting.",
                    )
                    .changed();
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.after_capture.save_image_to_file,
                            "Save image to file",
                        ),
                        "Auto-save captured screenshots to disk",
                        "Check to save files into Output Folder and index them inside History.",
                    )
                    .changed();
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.after_capture.open_in_editor,
                            "Open in RustyShare image editor",
                        ),
                        "Auto-open editor after capture",
                        "Check to launch the Image Editor immediately after every region/fullscreen snap.",
                    )
                    .changed();
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.after_capture.copy_file_path_to_clipboard,
                            "Copy file path to clipboard",
                        ),
                        "Auto-copy saved file path",
                        "Check to copy the Windows path on disk instead of image pixels after saving.",
                    )
                    .changed();
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.ocr_auto_copy,
                            "Auto-copy OCR extracted text to clipboard",
                        ),
                        "Auto-copy recognized OCR text",
                        "Check to automatically copy extracted text whenever OCR finishes.",
                    )
                    .changed();
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.show_capture_toast,
                            "Show bottom-right capture notification preview toast",
                        ),
                        "Show corner preview popup",
                        "Check to display a clickable 5s thumbnail preview popup with Edit/Pin/Copy buttons after captures.",
                    )
                    .changed();
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.play_capture_sound,
                            "Play shutter / recording notification sounds",
                        ),
                        "Play audio feedback cues",
                        "Check to play brief notification tones when snapping screenshots or toggling recordings.",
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
                        if choice_btn(
                            ui,
                            palette,
                            is_png,
                            "PNG (Lossless)",
                            "Save lossless PNG screenshots",
                            "Best for sharp UI text, diagrams, and transparency.",
                        ) && !is_png
                        {
                            settings.image_format = ImageFormatSetting::Png;
                            changed = true;
                        }
                        if choice_btn(
                            ui,
                            palette,
                            !is_png,
                            "JPEG",
                            "Save compressed JPEG screenshots",
                            "Smaller files for photos and web sharing; quality configurable below.",
                        ) && is_png
                        {
                            settings.image_format = ImageFormatSetting::Jpeg { quality: 92 };
                            changed = true;
                        }
                    });
                    if let ImageFormatSetting::Jpeg { quality } = &mut settings.image_format {
                        changed |= with_usage_tip(
                            ui.add(egui::Slider::new(quality, 50..=100).text("JPEG Quality")),
                            "JPEG compression quality (50–100)",
                            "Higher values preserve detail; 85–92 gives sharp text with compact size.",
                        )
                        .changed();
                    }

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(RichText::new("Animated GIF Recording").strong().color(palette.text_primary));
                    changed |= with_usage_tip(
                        ui.add(egui::Slider::new(&mut settings.gif.fps, 5..=30).text("GIF FPS")),
                        "GIF frame rate (5–30 fps)",
                        "Drag to balance smooth motion against GIF file size (12–15 fps recommended).",
                    )
                    .changed();
                    changed |= with_usage_tip(
                        ui.add(egui::Slider::new(&mut settings.gif.scale, 0.25..=1.0).text("GIF Scale")),
                        "GIF resolution scale",
                        "Drag to shrink recorded dimensions (0.5 = half width/height, 4x fewer pixels).",
                    )
                    .changed();
                    changed |= with_usage_tip(
                        ui.add(
                            egui::Slider::new(&mut settings.gif.quantization_speed, 1..=30)
                                .text("Color Speed (1=Best, 30=Fastest)"),
                        ),
                        "NeuQuant palette speed vs quality",
                        "Lower (1–10) yields cleaner gradients; higher (20–30) encodes faster with less CPU.",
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
                            if with_usage_tip(
                                ui.button("Refresh Audio Devices"),
                                "Rescan audio and webcam devices",
                                "Click if you plugged in a headset, microphone, or webcam after launch.",
                            )
                            .clicked()
                            {
                                self.refresh_audio_devices();
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Presets:").color(palette.text_secondary));
                        if with_usage_tip(
                            ui.button("Web Small (24fps / 2.5 Mbps)"),
                            "Apply compact web preset",
                            "Click to set 24 fps at 2,500 kbps for small chat/issue uploads.",
                        )
                        .clicked()
                        {
                            settings.video.fps = 24;
                            settings.video.bitrate_kbps = 2500;
                            changed = true;
                        }
                        if with_usage_tip(
                            ui.button("Balanced 1080p (30fps / 6 Mbps)"),
                            "Apply balanced 1080p preset",
                            "Click to set 30 fps at 6,000 kbps for crisp UI demos.",
                        )
                        .clicked()
                        {
                            settings.video.fps = 30;
                            settings.video.bitrate_kbps = 6000;
                            changed = true;
                        }
                        if with_usage_tip(
                            ui.button("High Quality (60fps / 12 Mbps)"),
                            "Apply high-bitrate 60 fps preset",
                            "Click to set 60 fps at 12,000 kbps for smooth high-motion recordings.",
                        )
                        .clicked()
                        {
                            settings.video.fps = 60;
                            settings.video.bitrate_kbps = 12000;
                            changed = true;
                        }
                    });
                    changed |= with_usage_tip(
                        ui.add(egui::Slider::new(&mut settings.video.fps, 10..=60).text("Video FPS")),
                        "Target video frame rate (10–60 fps)",
                        "Drag to set capture cadence for MP4/WebM recordings.",
                    )
                    .changed();
                    changed |= with_usage_tip(
                        ui.add(
                            egui::Slider::new(&mut settings.video.bitrate_kbps, 1000..=25000)
                                .text("Bitrate (kbps)"),
                        ),
                        "Video target bitrate (1,000–25,000 kbps)",
                        "Higher values reduce compression artifacts at the cost of larger video files.",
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
                            if choice_btn(
                                ui,
                                palette,
                                settings.video.countdown_secs == secs,
                                &label,
                                &format!("Set pre-recording countdown to {label}"),
                                "Click to wait this long after choosing a region before recording starts.",
                            ) {
                                settings.video.countdown_secs = secs;
                                changed = true;
                            }
                        }
                    });
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.video.show_cursor,
                            "Show mouse cursor in video recordings",
                        ),
                        "Capture mouse pointer in recordings",
                        "Check to include the desktop mouse cursor in recorded frames.",
                    )
                    .changed();
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.video.highlight_mouse_clicks,
                            "Highlight left/right/middle mouse click ripples during recording",
                        ),
                        "Draw animated click ripples",
                        "Check to highlight left (yellow), right (red), and middle (blue) clicks during video capture.",
                    )
                    .changed();
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.video.show_keystrokes_overlay,
                            "Show pressed keystrokes HUD overlay during recording",
                        ),
                        "Show live keystroke badges",
                        "Check to display pressed shortcuts (e.g. Ctrl+C) inside the recording HUD.",
                    )
                    .changed();

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Container:");
                        for c in [VideoContainer::Mp4, VideoContainer::Webm] {
                            if choice_btn(
                                ui,
                                palette,
                                settings.video.container == c,
                                c.label(),
                                &format!("Record into {} container", c.label()),
                                "Click to choose MP4 (broad compatibility) or WebM (web-optimized).",
                            ) {
                                settings.video.container = c;
                                if c == VideoContainer::Webm {
                                    settings.video.codec = VideoCodec::Vp9;
                                } else if settings.video.codec == VideoCodec::Vp9 {
                                    settings.video.codec = VideoCodec::H264;
                                }
                                changed = true;
                            }
                        }
                        ui.add_space(10.0);
                        ui.label("Codec:");
                        for codec in [VideoCodec::H264, VideoCodec::Hevc, VideoCodec::Vp9] {
                            if choice_btn(
                                ui,
                                palette,
                                settings.video.codec == codec,
                                codec.label(),
                                &format!("Encode video with {}", codec.label()),
                                "Choose H.264 for universal playback, HEVC for higher efficiency, or VP9 for WebM.",
                            ) {
                                settings.video.codec = codec;
                                changed = true;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Audio-Only Format:");
                        for fmt in [AudioOnlyFormat::Wav, AudioOnlyFormat::M4a] {
                            if choice_btn(
                                ui,
                                palette,
                                settings.video.audio_only_format == fmt,
                                fmt.label(),
                                &format!("Save audio-only clips as {}", fmt.label()),
                                "Choose lossless WAV or compact AAC/M4A for Record Audio Only.",
                            ) {
                                settings.video.audio_only_format = fmt;
                                changed = true;
                            }
                        }
                    });

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.label(RichText::new("Webcam Picture-in-Picture Overlay").strong().color(palette.text_primary));
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.video.webcam_pip_enabled,
                            "Overlay live webcam corner preview inside video recordings",
                        ),
                        "Enable webcam PiP overlay",
                        "Check to composite your webcam feed into a corner of recorded MP4/WebM videos.",
                    )
                    .changed();
                    ui.horizontal(|ui| {
                        ui.label("Camera:");
                        let cam_label = self
                            .webcam_devices
                            .get(settings.video.webcam_device_index)
                            .map(|d| d.name.as_str())
                            .unwrap_or(if self.webcam_devices.is_empty() {
                                "No camera detected"
                            } else {
                                "Default Camera"
                            });
                        let cam_resp = egui::ComboBox::from_id_salt("webcam_dev_combo")
                            .selected_text(cam_label)
                            .show_ui(ui, |ui| {
                                for cam in &self.webcam_devices {
                                    if ui
                                        .selectable_value(
                                            &mut settings.video.webcam_device_index,
                                            cam.index,
                                            &cam.name,
                                        )
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                }
                            });
                        with_usage_tip(
                            cam_resp.response,
                            "Select webcam input device",
                            "Click to pick which camera feeds the picture-in-picture overlay.",
                        );
                        ui.label("Corner:");
                        for corner in [
                            WebcamCorner::BottomRight,
                            WebcamCorner::BottomLeft,
                            WebcamCorner::TopRight,
                            WebcamCorner::TopLeft,
                        ] {
                            if choice_btn(
                                ui,
                                palette,
                                settings.video.webcam_corner == corner,
                                corner.label(),
                                &format!("Place webcam in {}", corner.label()),
                                "Click to anchor the webcam overlay to this corner of the recorded frame.",
                            ) {
                                settings.video.webcam_corner = corner;
                                changed = true;
                            }
                        }
                    });
                    changed |= with_usage_tip(
                        ui.add(
                            egui::Slider::new(&mut settings.video.webcam_width_px, 120..=420)
                                .text("Webcam PiP Width (px)"),
                        ),
                        "Webcam overlay width (120–420 px)",
                        "Drag to resize how wide the webcam inset appears in recordings.",
                    )
                    .changed();

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(RichText::new("Desktop Sound (WASAPI Loopback)").strong().color(palette.text_primary));
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.video.record_desktop_audio,
                            "Record desktop / system audio",
                        ),
                        "Capture system output audio",
                        "Check to include browser, game, or meeting speaker audio via WASAPI loopback.",
                    )
                    .changed();
                    changed |= device_combo(
                        ui,
                        "desktop_dev_combo",
                        "Desktop Output Device:",
                        &mut settings.video.desktop_audio_device,
                        &self.desktop_devices,
                        "Choose speaker/headset loopback source",
                        "Click to pick a specific output device or keep System Default.",
                    );
                    changed |= with_usage_tip(
                        ui.add(
                            egui::Slider::new(&mut settings.video.desktop_volume, 0.0..=2.0)
                                .text("Desktop Volume"),
                        ),
                        "Desktop audio gain (0x to 2.0x)",
                        "Drag to boost or attenuate recorded system audio relative to microphone.",
                    )
                    .changed();

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(RichText::new("User Microphone (WASAPI Input)").strong().color(palette.text_primary));
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.video.record_microphone,
                            "Record microphone audio",
                        ),
                        "Capture microphone voice input",
                        "Check to mix your microphone into video or audio-only recordings.",
                    )
                    .changed();
                    changed |= device_combo(
                        ui,
                        "mic_dev_combo",
                        "Microphone Device:",
                        &mut settings.video.microphone_device,
                        &self.mic_devices,
                        "Choose microphone input source",
                        "Click to select a specific mic or keep System Default.",
                    );
                    changed |= with_usage_tip(
                        ui.add(
                            egui::Slider::new(&mut settings.video.microphone_volume, 0.0..=2.0)
                                .text("Microphone Volume"),
                        ),
                        "Microphone input gain (0x to 2.0x)",
                        "Drag to boost or attenuate your recorded voice volume.",
                    )
                    .changed();

                    if changed {
                        event = Some(SettingsEvent::Saved);
                    }
                }
                SettingsTab::UploadersAndWatch => {
                    let mut changed = false;
                    ui.label(
                        RichText::new("After-Capture Uploading & Sharing")
                            .strong()
                            .color(palette.text_primary),
                    );
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.after_capture.auto_upload,
                            "Automatically upload saved captures to configured destination",
                        ),
                        "Auto-upload every saved capture",
                        "Check to send new captures automatically to the selected cloud/custom uploader.",
                    )
                    .changed();
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.after_capture.auto_copy_uploaded_url,
                            "Automatically copy uploaded / shortened URL to clipboard",
                        ),
                        "Auto-copy uploaded link",
                        "Check to put the final URL (after optional URL shortening) straight onto your clipboard.",
                    )
                    .changed();

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label("Upload Destination:");
                        let up_resp = egui::ComboBox::from_id_salt("uploader_provider_combo")
                            .selected_text(settings.uploader.provider.label())
                            .width(260.0)
                            .show_ui(ui, |ui| {
                                for &prov in UploaderProvider::all() {
                                    if ui
                                        .selectable_value(
                                            &mut settings.uploader.provider,
                                            prov,
                                            prov.label(),
                                        )
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                }
                            });
                        with_usage_tip(
                            up_resp.response,
                            "Select cloud or custom upload provider",
                            "Click to choose Imgur, S3/R2, FTP/SFTP, Dropbox, OneDrive, Google Drive, Gist, Pastebin, or Custom HTTP.",
                        );
                    });

                    ui.add_space(6.0);
                    match settings.uploader.provider {
                        UploaderProvider::None => {
                            ui.label(
                                RichText::new("Captures remain local until you configure a destination.")
                                    .color(palette.text_secondary),
                            );
                        }
                        UploaderProvider::Imgur => {
                            changed |= text_row(
                                ui,
                                "Imgur Client ID:",
                                &mut settings.uploader.imgur_client_id,
                                "Imgur API Client-ID",
                                "Paste your registered Imgur application Client-ID for anonymous image uploads.",
                            );
                            changed |= text_row(
                                ui,
                                "Or Bearer Token:",
                                &mut settings.uploader.imgur_bearer_token,
                                "Imgur OAuth Bearer Token",
                                "Optional OAuth access token to upload images into your personal Imgur account.",
                            );
                        }
                        UploaderProvider::S3Compatible => {
                            changed |= text_row(
                                ui,
                                "Endpoint URL:",
                                &mut settings.uploader.s3_endpoint_url,
                                "S3 / Cloudflare R2 endpoint",
                                "Enter https://s3.us-east-1.amazonaws.com or your R2 account endpoint URL.",
                            );
                            changed |= text_row(
                                ui,
                                "Bucket:",
                                &mut settings.uploader.s3_bucket,
                                "Target S3 bucket name",
                                "Enter the bucket name where captures will be uploaded via SigV4 PUT.",
                            );
                            changed |= text_row(
                                ui,
                                "Region (auto for R2):",
                                &mut settings.uploader.s3_region,
                                "S3 signing region",
                                "Enter AWS region (e.g. us-east-1) or 'auto' for Cloudflare R2.",
                            );
                            changed |= text_row(
                                ui,
                                "Access Key ID:",
                                &mut settings.uploader.s3_access_key,
                                "S3 Access Key ID",
                                "Paste your IAM or R2 API Access Key ID.",
                            );
                            changed |= secret_row(
                                ui,
                                "Secret Access Key:",
                                &mut settings.uploader.s3_secret_key,
                                "S3 Secret Access Key",
                                "Paste your IAM or R2 Secret Key (masked on screen).",
                            );
                            changed |= text_row(
                                ui,
                                "Object Key Prefix:",
                                &mut settings.uploader.s3_key_prefix,
                                "Folder prefix inside bucket",
                                "Optional path prefix such as 'screenshots/' prepended to uploaded keys.",
                            );
                            changed |= text_row(
                                ui,
                                "Public Base URL:",
                                &mut settings.uploader.s3_public_base_url,
                                "Public CDN / custom domain URL",
                                "Base URL combined with the uploaded object key to build your shareable link.",
                            );
                        }
                        UploaderProvider::FtpSftp => {
                            ui.horizontal(|ui| {
                                ui.label("Protocol:");
                                for proto in [FtpProtocol::Ftp, FtpProtocol::Ftps, FtpProtocol::Sftp] {
                                    if choice_btn(
                                        ui,
                                        palette,
                                        settings.uploader.ftp_protocol == proto,
                                        proto.scheme(),
                                        &format!("Use {} protocol", proto.scheme()),
                                        "Click to select FTP, FTPS (TLS), or SFTP (SSH).",
                                    ) {
                                        settings.uploader.ftp_protocol = proto;
                                        changed = true;
                                    }
                                }
                                ui.label("Port:");
                                changed |= with_usage_tip(
                                    ui.add(
                                        egui::DragValue::new(&mut settings.uploader.ftp_port)
                                            .range(1..=65535),
                                    ),
                                    "Remote server TCP port",
                                    "Drag or type server port (21 for FTP/FTPS, 22 for SFTP).",
                                )
                                .changed();
                            });
                            changed |= text_row(
                                ui,
                                "Host:",
                                &mut settings.uploader.ftp_host,
                                "FTP/SFTP server hostname or IP",
                                "Enter domain name or IP address of your file server.",
                            );
                            changed |= text_row(
                                ui,
                                "Username:",
                                &mut settings.uploader.ftp_username,
                                "Server login username",
                                "Enter your FTP/SFTP account username.",
                            );
                            changed |= secret_row(
                                ui,
                                "Password:",
                                &mut settings.uploader.ftp_password,
                                "Server login password",
                                "Enter password (masked on screen).",
                            );
                            changed |= text_row(
                                ui,
                                "Remote Directory:",
                                &mut settings.uploader.ftp_remote_dir,
                                "Remote upload directory",
                                "Enter target path on server (e.g. /var/www/uploads).",
                            );
                            changed |= text_row(
                                ui,
                                "Public Base URL:",
                                &mut settings.uploader.ftp_public_base_url,
                                "Public HTTP URL matching remote folder",
                                "Base URL used to build clipboard links (e.g. https://cdn.example.com/uploads).",
                            );
                        }
                        UploaderProvider::Dropbox => {
                            changed |= secret_row(
                                ui,
                                "OAuth Access Token:",
                                &mut settings.uploader.dropbox_access_token,
                                "Dropbox API OAuth token",
                                "Paste a Dropbox API access token with files.content.write + sharing permissions.",
                            );
                            changed |= text_row(
                                ui,
                                "Target Folder:",
                                &mut settings.uploader.dropbox_folder,
                                "Dropbox folder path",
                                "Enter destination path such as /RustyShare inside Dropbox.",
                            );
                        }
                        UploaderProvider::OneDrive => {
                            changed |= secret_row(
                                ui,
                                "OAuth Access Token:",
                                &mut settings.uploader.onedrive_access_token,
                                "Microsoft Graph OAuth token",
                                "Paste an OAuth access token with Files.ReadWrite scope.",
                            );
                            changed |= text_row(
                                ui,
                                "Target Folder:",
                                &mut settings.uploader.onedrive_folder,
                                "OneDrive target folder path",
                                "Enter destination folder relative to your OneDrive root.",
                            );
                        }
                        UploaderProvider::GoogleDrive => {
                            changed |= secret_row(
                                ui,
                                "OAuth Access Token:",
                                &mut settings.uploader.gdrive_access_token,
                                "Google Drive OAuth token",
                                "Paste a Google Drive API OAuth access token with drive.file scope.",
                            );
                            changed |= text_row(
                                ui,
                                "Optional Folder ID:",
                                &mut settings.uploader.gdrive_folder_id,
                                "Google Drive folder ID",
                                "Optional parent folder ID from the Drive URL (leave blank for Drive root).",
                            );
                        }
                        UploaderProvider::GitHubGist => {
                            changed |= secret_row(
                                ui,
                                "GitHub PAT Token:",
                                &mut settings.uploader.github_gist_token,
                                "GitHub Personal Access Token",
                                "Paste a GitHub token with the 'gist' scope.",
                            );
                            changed |= with_usage_tip(
                                styled_checkbox(
                                    ui,
                                    palette,
                                    &mut settings.uploader.github_gist_public,
                                    "Create public Gist (unchecked = secret)",
                                ),
                                "Public vs Secret Gist visibility",
                                "Check for public listed Gists; uncheck to create unlisted secret Gists.",
                            )
                            .changed();
                        }
                        UploaderProvider::Pastebin => {
                            changed |= secret_row(
                                ui,
                                "API Dev Key:",
                                &mut settings.uploader.pastebin_api_dev_key,
                                "Pastebin API Developer Key",
                                "Paste your Pastebin account API Dev Key for text/snippet uploads.",
                            );
                            changed |= text_row(
                                ui,
                                "Expire (N, 10M, 1H, 1D, 1M):",
                                &mut settings.uploader.pastebin_expire,
                                "Paste expiration code",
                                "Enter N (Never), 10M, 1H, 1D, 1W, 2W, or 1M.",
                            );
                        }
                        UploaderProvider::CustomHttp => {
                            changed |= text_row(
                                ui,
                                "Endpoint URL:",
                                &mut settings.uploader.custom_url,
                                "Custom REST upload URL",
                                "Enter the HTTPS endpoint URL accepting screenshot uploads.",
                            );
                            changed |= text_row(
                                ui,
                                "Method (POST/PUT):",
                                &mut settings.uploader.custom_method,
                                "HTTP request method",
                                "Type POST or PUT depending on your API endpoint.",
                            );
                            ui.horizontal(|ui| {
                                ui.label("Body Mode:");
                                if choice_btn(
                                    ui,
                                    palette,
                                    settings.uploader.custom_body_mode == CustomHttpBodyMode::MultipartForm,
                                    "Multipart Form",
                                    "Send file as multipart/form-data",
                                    "Standard browser-style form file upload.",
                                ) {
                                    settings.uploader.custom_body_mode = CustomHttpBodyMode::MultipartForm;
                                    changed = true;
                                }
                                if choice_btn(
                                    ui,
                                    palette,
                                    settings.uploader.custom_body_mode == CustomHttpBodyMode::RawBinary,
                                    "Raw Binary",
                                    "Send raw file bytes as request body",
                                    "Streams file bytes directly as application/octet-stream.",
                                ) {
                                    settings.uploader.custom_body_mode = CustomHttpBodyMode::RawBinary;
                                    changed = true;
                                }
                            });
                            if settings.uploader.custom_body_mode == CustomHttpBodyMode::MultipartForm {
                                changed |= text_row(
                                    ui,
                                    "Form Field Name:",
                                    &mut settings.uploader.custom_form_field,
                                    "Multipart form field name",
                                    "Enter the form key your server expects (usually 'file' or 'image').",
                                );
                            }
                            ui.label("Headers (one 'Key: Value' per line):");
                            changed |= with_usage_tip(
                                ui.add(
                                    egui::TextEdit::multiline(&mut settings.uploader.custom_headers)
                                        .desired_rows(3)
                                        .desired_width(420.0),
                                ),
                                "Custom HTTP headers",
                                "Add Authorization, X-API-Key, etc., formatted as one 'Header: Value' per line.",
                            )
                            .changed();
                            changed |= text_row(
                                ui,
                                "JSON URL Path (e.g. data.url):",
                                &mut settings.uploader.custom_json_path,
                                "JSON dot-path to extract link",
                                "Leave empty if response body is a plain URL, or enter path like 'data.url'.",
                            );
                            changed |= text_row(
                                ui,
                                "Optional URL Prefix:",
                                &mut settings.uploader.custom_url_prefix,
                                "Prefix prepended to extracted URL",
                                "Useful when your API returns only a relative filename or ID.",
                            );
                        }
                    }

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("URL Shortener")
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.horizontal(|ui| {
                        ui.label("Shortener:");
                        let sh_resp = egui::ComboBox::from_id_salt("url_shortener_combo")
                            .selected_text(settings.url_shortener.provider.label())
                            .width(200.0)
                            .show_ui(ui, |ui| {
                                for &prov in UrlShortenerProvider::all() {
                                    if ui
                                        .selectable_value(
                                            &mut settings.url_shortener.provider,
                                            prov,
                                            prov.label(),
                                        )
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                }
                            });
                        with_usage_tip(
                            sh_resp.response,
                            "URL shortener service",
                            "Automatically shorten uploaded URLs via is.gd, v.gd, TinyURL, or a custom endpoint.",
                        );
                    });
                    if settings.url_shortener.provider == UrlShortenerProvider::Custom {
                        changed |= text_row(
                            ui,
                            "URL Template ({url}):",
                            &mut settings.url_shortener.custom_url_template,
                            "Custom shortener GET template",
                            "Enter URL containing {url} placeholder where encoded long URL is injected.",
                        );
                        changed |= text_row(
                            ui,
                            "Optional JSON Path:",
                            &mut settings.url_shortener.custom_json_path,
                            "JSON key path for short link",
                            "Leave blank for plain-text response or specify key path (e.g. result.short).",
                        );
                    }

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Watch Folders (Auto-Process & Upload Dropped Files)")
                                .strong()
                                .color(palette.text_primary),
                        );
                        if with_usage_tip(
                            ui.button("+ Add Watch Folder..."),
                            "Monitor a folder automatically",
                            "Click to pick a folder; new images/videos dropped there are auto-indexed, styled, or uploaded.",
                        )
                        .clicked()
                        {
                            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                settings.watch_folders.push(WatchFolderRule {
                                    folder_path: folder,
                                    ..WatchFolderRule::default()
                                });
                                changed = true;
                            }
                        }
                    });
                    let mut remove_idx: Option<usize> = None;
                    for (idx, rule) in settings.watch_folders.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            changed |= with_usage_tip(
                                styled_checkbox(ui, palette, &mut rule.enabled, ""),
                                "Enable this watch folder rule",
                                "Uncheck to pause monitoring without removing the folder rule.",
                            )
                            .changed();
                            ui.label(
                                RichText::new(rule.folder_path.display().to_string())
                                    .monospace()
                                    .color(palette.text_primary),
                            );
                            changed |= with_usage_tip(
                                styled_checkbox(ui, palette, &mut rule.apply_effects, "Effects"),
                                "Apply Image Effects preset",
                                "Check to apply border/shadow/radius preset automatically to dropped images.",
                            )
                            .changed();
                            changed |= with_usage_tip(
                                styled_checkbox(ui, palette, &mut rule.auto_upload, "Upload"),
                                "Auto-upload dropped files",
                                "Check to upload newly detected files via your configured Upload Destination.",
                            )
                            .changed();
                            changed |= with_usage_tip(
                                styled_checkbox(ui, palette, &mut rule.copy_url, "Copy URL"),
                                "Copy link after upload",
                                "Check to place the uploaded URL onto your clipboard automatically.",
                            )
                            .changed();
                            if with_usage_tip(
                                ui.small_button("Remove"),
                                "Remove watch folder rule",
                                "Click to stop monitoring this directory.",
                            )
                            .clicked()
                            {
                                remove_idx = Some(idx);
                            }
                        });
                    }
                    if let Some(idx) = remove_idx {
                        settings.watch_folders.remove(idx);
                        changed = true;
                    }

                    if changed {
                        event = Some(SettingsEvent::Saved);
                    }
                }
                SettingsTab::McpControl => {
                    let mut ipc_changed = false;
                    ui.label(RichText::new("AI Control via MCP (Model Context Protocol)").strong().color(palette.text_primary));
                    ui.add_space(4.0);
                    ipc_changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.mcp_ipc_enabled,
                            "Enable local GUI IPC bridge for AI MCP control",
                        ),
                        "Enable local AI automation bridge",
                        "Check to let rustyshare-mcp.exe trigger captures, OCR, and history tools over localhost.",
                    )
                    .changed();
                    ui.horizontal(|ui| {
                        ui.label("Local IPC Port:");
                        let mut port_val = settings.mcp_ipc_port as u32;
                        if with_usage_tip(
                            ui.add(egui::DragValue::new(&mut port_val).range(1024..=65535)),
                            "Localhost MCP IPC port",
                            "Drag or type TCP port (1024–65535) for the local 127.0.0.1 bridge.",
                        )
                        .changed()
                        {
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
                    with_usage_tip(
                        ui.add(
                            egui::TextEdit::multiline(&mut snippet_text)
                                .code_editor()
                                .desired_rows(7)
                                .desired_width(ui.available_width()),
                        ),
                        "MCP Server JSON configuration preview",
                        "Paste this block into your AI client's mcp_config.json to connect RustyShare tools.",
                    );
                    if with_usage_tip(
                        ui.button("Copy MCP JSON Config"),
                        "Copy JSON config snippet",
                        "Click to copy this complete mcpServers JSON snippet to your clipboard.",
                    )
                    .clicked()
                    {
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

fn text_row(ui: &mut Ui, label: &str, buf: &mut String, tip_summary: &str, tip_usage: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.add_sized([180.0, 20.0], egui::Label::new(label));
        changed = with_usage_tip(
            ui.add(egui::TextEdit::singleline(buf).desired_width(300.0)),
            tip_summary,
            tip_usage,
        )
        .changed();
    });
    changed
}

fn secret_row(ui: &mut Ui, label: &str, buf: &mut String, tip_summary: &str, tip_usage: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.add_sized([180.0, 20.0], egui::Label::new(label));
        changed = with_usage_tip(
            ui.add(egui::TextEdit::singleline(buf).password(true).desired_width(300.0)),
            tip_summary,
            tip_usage,
        )
        .changed();
    });
    changed
}

fn tab_btn(
    ui: &mut Ui,
    palette: &AppPalette,
    current: &mut SettingsTab,
    target: SettingsTab,
    label: &str,
    tip_summary: &str,
    tip_usage: &str,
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
        .stroke(Stroke::new(1.0_f32, if active { palette.accent } else { palette.card_border }))
        .min_size(egui::Vec2::new(0.0, 28.0));
    if with_usage_tip(ui.add(btn), tip_summary, tip_usage).clicked() {
        *current = target;
    }
}

fn choice_btn(
    ui: &mut Ui,
    palette: &AppPalette,
    active: bool,
    label: &str,
    tip_summary: &str,
    tip_usage: &str,
) -> bool {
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
        ))
        .min_size(egui::Vec2::new(0.0, 26.0));
    with_usage_tip(ui.add(btn), tip_summary, tip_usage).clicked()
}

fn device_combo(
    ui: &mut Ui,
    combo_id: &str,
    label: &str,
    selected_id: &mut Option<String>,
    devices: &[AudioDeviceInfo],
    tip_summary: &str,
    tip_usage: &str,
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
        let resp = egui::ComboBox::from_id_salt(combo_id)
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
        with_usage_tip(resp.response, tip_summary, tip_usage);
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