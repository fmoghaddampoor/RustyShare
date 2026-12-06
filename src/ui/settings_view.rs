use crate::audio::{
    list_desktop_output_devices, list_microphone_devices, AudioDeviceInfo,
};
use crate::config::{
    AppSettings, AudioOnlyFormat, FfmpegVideoCodec, ImageFormatSetting, ScrollMethodSetting,
    ThemeMode, TrayClickAction, UiLanguage, UrlCopyFormat, VideoCodec, VideoContainer,
    WebcamCorner,
};
use crate::recording::{list_webcam_devices, WebcamDeviceInfo};
use crate::ui::theme::{styled_checkbox, with_usage_tip, AppPalette};
use crate::uploader::{
    parse_sxcu_json, serialize_sxcu_json, CustomHttpBodyMode, FtpProtocol, OAuthProvider,
    UploaderProvider, UrlShortenerProvider, WatchFolderRule,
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
    StartOAuth(OAuthProvider),
    CheckUpdates,
    InstallFfmpeg,
    RegisterBrowserExtension(String),
    CopyText(String),
    Status(String),
}

/// Stateful helper holding refreshed WASAPI & webcam device lists for the Settings UI.
pub struct SettingsViewState {
    pub active_tab: SettingsTab,
    desktop_devices: Vec<AudioDeviceInfo>,
    mic_devices: Vec<AudioDeviceInfo>,
    webcam_devices: Vec<WebcamDeviceInfo>,
    devices_loaded: bool,
    browser_extension_id: String,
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
            browser_extension_id: String::new(),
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
                        ui.add_space(10.0);
                        ui.label("UI Language:");
                        egui::ComboBox::from_id_salt("ui_language_combo")
                            .selected_text(settings.ui_language.label())
                            .show_ui(ui, |ui| {
                                for &lang in UiLanguage::all() {
                                    if ui
                                        .selectable_value(
                                            &mut settings.ui_language,
                                            lang,
                                            lang.label(),
                                        )
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                }
                            });
                    });
                    ui.horizontal(|ui| {
                        if styled_checkbox(
                            ui,
                            palette,
                            &mut settings.custom_theme.enabled,
                            "Custom Theme Colors:",
                        )
                        .changed()
                        {
                            theme_changed = Some(settings.theme);
                            changed = true;
                        }
                        if settings.custom_theme.enabled {
                            ui.label("Accent:");
                            if ui.color_edit_button_srgb(&mut settings.custom_theme.accent).changed() {
                                theme_changed = Some(settings.theme);
                                changed = true;
                            }
                            ui.label("Window:");
                            if ui.color_edit_button_srgb(&mut settings.custom_theme.window_bg).changed() {
                                theme_changed = Some(settings.theme);
                                changed = true;
                            }
                            ui.label("Sidebar:");
                            if ui.color_edit_button_srgb(&mut settings.custom_theme.sidebar_bg).changed() {
                                theme_changed = Some(settings.theme);
                                changed = true;
                            }
                            ui.label("Card:");
                            if ui.color_edit_button_srgb(&mut settings.custom_theme.card_bg).changed() {
                                theme_changed = Some(settings.theme);
                                changed = true;
                            }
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
                        ui.label("Subfolder Template:");
                        changed |= with_usage_tip(
                            ui.add(
                                egui::TextEdit::singleline(&mut settings.subfolder_template)
                                    .hint_text("e.g. %Y-%m-%d (blank = flat folder)")
                                    .desired_width(220.0),
                            ),
                            "Date/Folder grouping template",
                            "Chrono pattern appended under Output Folder (blank saves directly in Output Folder).",
                        )
                        .changed();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Filename Template:");
                        changed |= with_usage_tip(
                            ui.add(
                                egui::TextEdit::singleline(&mut settings.filename_template)
                                    .desired_width(260.0),
                            ),
                            "Auto-naming template with ShareX tokens",
                            "Customize names with %Y %m %d %H %M %S, %t (window), %pn (process), %i (counter), %ra, %rn, %ul, %width, %height.",
                        )
                        .changed();
                    });
                    ui.label(
                        RichText::new("Tokens: %Y %m %d %H %M %S  ·  %t (title)  %pn (proc)  %i (counter)  %ra (rand alnum)  %rn (rand num)  %ul (uuid)  %width  %height")
                            .size(11.0)
                            .color(palette.text_secondary),
                    );
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.use_dxgi_capture,
                            "Use DXGI Desktop Duplication when available (auto-fallback to GDI)",
                        ),
                        "GPU-accelerated screen capture",
                        "Uses DXGI Desktop Duplication for smooth recording and falls back to GDI over RDP/VMs.",
                    )
                    .changed();
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.capture_cursor_in_screenshots,
                            "Include mouse cursor in captured screenshots",
                        ),
                        "Capture cursor pointer in snapshots",
                        "Draws the current mouse pointer onto region, window, and fullscreen screenshots.",
                    )
                    .changed();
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
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.capture_rustyshare_window,
                            "Keep RustyShare window visible during screenshots (capture RustyShare UI)",
                        ),
                        "Allow Capturing RustyShare Window",
                        "When checked, region/window/fullscreen screenshots keep the RustyShare UI on screen instead of hiding it first.",
                    )
                    .changed();
                    if with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.explorer_context_menu,
                            "Add 'Upload with RustyShare' & 'Edit with RustyShare' to Windows Explorer menu",
                        ),
                        "Windows Explorer right-click integration",
                        "Registers per-user HKCU shell verbs so you can upload or edit any file from File Explorer.",
                    )
                    .changed()
                    {
                        match crate::ui::win32_window::set_explorer_context_menu(
                            settings.explorer_context_menu,
                        ) {
                            Ok(()) => changed = true,
                            Err(err) => {
                                settings.explorer_context_menu = !settings.explorer_context_menu;
                                event = Some(SettingsEvent::Status(format!(
                                    "Explorer menu error: {err}"
                                )));
                            }
                        }
                    }
                    if styled_checkbox(
                        ui,
                        palette,
                        &mut settings.send_to_menu_enabled,
                        "Add 'RustyShare' shortcut to Windows Send-To menu",
                    )
                    .changed()
                    {
                        match crate::ui::win32_window::set_sendto_menu(settings.send_to_menu_enabled) {
                            Ok(()) => changed = true,
                            Err(err) => {
                                settings.send_to_menu_enabled = !settings.send_to_menu_enabled;
                                event = Some(SettingsEvent::Status(format!(
                                    "Send-To menu error: {err}"
                                )));
                            }
                        }
                    }
                    ui.horizontal(|ui| {
                        changed |= styled_checkbox(
                            ui,
                            palette,
                            &mut settings.check_updates_on_startup,
                            "Check GitHub Releases for updates automatically on startup",
                        )
                        .changed();
                        if with_usage_tip(
                            ui.button("Check Updates Now"),
                            "Check for a newer RustyShare release",
                            "Click to contact GitHub and see whether an update is available.",
                        )
                        .clicked() {
                            event = Some(SettingsEvent::CheckUpdates);
                        }
                    });

                    ui.horizontal(|ui| {
                        ui.label("Tray Left Click:");
                        changed |= tray_click_combo(ui, "tray_left_combo", &mut settings.tray_left_click);
                        ui.label("Middle:");
                        changed |= tray_click_combo(ui, "tray_mid_combo", &mut settings.tray_middle_click);
                        ui.label("Double:");
                        changed |= tray_click_combo(ui, "tray_dbl_combo", &mut settings.tray_double_click);
                    });

                    ui.horizontal(|ui| {
                        let mut portable = AppSettings::is_portable_mode();
                        if with_usage_tip(
                            styled_checkbox(ui, palette, &mut portable, "Portable Mode (store config beside .exe)"),
                            "Portable Configuration Folder",
                            "Creates portable.txt next to rustyshare.exe to store settings & history in RustyShare_Data.",
                        )
                        .changed()
                        {
                            match AppSettings::set_portable_mode(portable) {
                                Ok(dir) => {
                                    let _ = settings.save();
                                    event = Some(SettingsEvent::Status(format!(
                                        "Config directory: {}",
                                        dir.display()
                                    )));
                                }
                                Err(err) => {
                                    event = Some(SettingsEvent::Status(err));
                                }
                            }
                        }
                        if with_usage_tip(
                            ui.button("Export Settings..."),
                            "Save a settings backup",
                            "Choose where to write your configuration as a JSON file.",
                        )
                        .clicked() {
                            if let Some(dest) = rfd::FileDialog::new()
                                .add_filter("JSON", &["json"])
                                .set_file_name("rustyshare_settings_backup.json")
                                .save_file()
                            {
                                match settings.export_settings_bundle(&dest) {
                                    Ok(()) => {
                                        event = Some(SettingsEvent::Status(format!(
                                            "Exported settings to {}",
                                            dest.display()
                                        )));
                                    }
                                    Err(err) => event = Some(SettingsEvent::Status(err)),
                                }
                            }
                        }
                        if with_usage_tip(
                            ui.button("Import Settings..."),
                            "Restore a settings backup",
                            "Choose a RustyShare settings JSON file to load its configuration.",
                        )
                        .clicked() {
                            if let Some(src) = rfd::FileDialog::new()
                                .add_filter("JSON", &["json"])
                                .pick_file()
                            {
                                match AppSettings::import_settings_bundle(&src) {
                                    Ok(loaded) => {
                                        *settings = loaded;
                                        changed = true;
                                        event = Some(SettingsEvent::Status(
                                            "Imported settings backup".to_string(),
                                        ));
                                    }
                                    Err(err) => event = Some(SettingsEvent::Status(err)),
                                }
                            }
                        }
                    });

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
                        styled_checkbox(ui, palette, &mut settings.after_capture.copy_file_to_clipboard, "Copy saved file to clipboard"),
                        "Copy the actual capture file",
                        "Enable Save image to file, then paste the saved file into Explorer or a file attachment field.",
                    ).changed();
                    changed |= with_usage_tip(
                        styled_checkbox(ui, palette, &mut settings.after_capture.open_in_photo_editor, "Open in layered photo editor"),
                        "Send new captures to the Photo Editor",
                        "Enable this to add each captured image to the layered editor automatically.",
                    ).changed();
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
                            "Show capture notification with screenshot (click to open RustyShare)",
                        ),
                        "Show corner preview popup",
                        "Check to display a clickable 5s screenshot preview notification; click it to open RustyShare or Edit/Pin/Copy.",
                    )
                    .changed();
                    changed |= with_usage_tip(
                        styled_checkbox(
                            ui,
                            palette,
                            &mut settings.show_main_window_after_capture,
                            "Open RustyShare main window immediately after capture",
                        ),
                        "Auto-Open Dashboard After Capture",
                        "When unchecked (default), captures show only the corner screenshot notification until you click it.",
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
                    changed |= styled_checkbox(
                        ui,
                        palette,
                        &mut settings.after_capture.show_action_menu,
                        "Show 'After Capture' quick action menu popup",
                    )
                    .changed();
                    for (task, label) in [
                        (&mut settings.after_capture.pin_to_screen, "Pin screenshot to the screen after capture"),
                        (&mut settings.after_capture.scan_qr, "Scan screenshot for QR codes after capture"),
                        (&mut settings.after_capture.reveal_in_explorer, "Reveal saved screenshot in Explorer"),
                        (&mut settings.after_capture.copy_folder_path_to_clipboard, "Copy the saved screenshot folder path"),
                    ] {
                        changed |= styled_checkbox(ui, palette, task, label).changed();
                    }
                    changed |= styled_checkbox(
                        ui,
                        palette,
                        &mut settings.after_capture.perform_ocr,
                        "Automatically run Windows OCR after every capture",
                    )
                    .changed();
                    changed |= styled_checkbox(
                        ui,
                        palette,
                        &mut settings.after_capture.print_image,
                        "Print screenshot automatically after capture",
                    )
                    .changed();
                    changed |= styled_checkbox(
                        ui,
                        palette,
                        &mut settings.after_capture.save_thumbnail,
                        "Also save a *_thumb.png thumbnail copy beside the screenshot",
                    )
                    .changed();
                    ui.horizontal(|ui| {
                        changed |= styled_checkbox(
                            ui,
                            palette,
                            &mut settings.after_capture.apply_watermark,
                            "Stamp watermark:",
                        )
                        .changed();
                        changed |= ui
                            .add(
                                egui::TextEdit::singleline(&mut settings.after_capture.watermark_text)
                                    .desired_width(180.0),
                            )
                            .changed();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Global Post-Capture CLI:");
                        changed |= ui
                            .add(
                                egui::TextEdit::singleline(&mut settings.after_capture.global_external_cli)
                                    .hint_text("Optional command (%file%, %dir%, %name%)")
                                    .desired_width(300.0),
                            )
                            .changed();
                    });

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(RichText::new("Custom Audio Feedback (.wav) & Scrolling Capture").strong().color(palette.text_primary));
                    for (lbl, slot) in [
                        ("Capture Sound (.wav):", &mut settings.custom_capture_sound_wav),
                        ("Upload Done Sound (.wav):", &mut settings.custom_upload_sound_wav),
                        ("Error Sound (.wav):", &mut settings.custom_error_sound_wav),
                    ] {
                        ui.horizontal(|ui| {
                            ui.label(lbl);
                            let cur = slot
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .unwrap_or_else(|| "(Built-in Tone)".to_string());
                            ui.label(RichText::new(cur).monospace().color(palette.text_secondary));
                            if with_usage_tip(
                                ui.small_button("Browse..."),
                                "Choose a replacement sound",
                                "Select a WAV file to use for this notification.",
                            )
                            .clicked() {
                                if let Some(p) = rfd::FileDialog::new().add_filter("WAV Audio", &["wav"]).pick_file() {
                                    *slot = Some(p);
                                    changed = true;
                                }
                            }
                            if slot.is_some() && with_usage_tip(
                                ui.small_button("Reset"),
                                "Restore the built-in notification sound",
                                "Click to clear the custom sound file for this event.",
                            )
                            .clicked() {
                                *slot = None;
                                changed = true;
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        ui.label("Scroll Method:");
                        for &m in ScrollMethodSetting::all() {
                            if choice_btn(
                                ui,
                                palette,
                                settings.scroll_method == m,
                                m.label(),
                                m.label(),
                                "Choose how Scrolling Capture scrolls target windows.",
                            ) {
                                settings.scroll_method = m;
                                changed = true;
                            }
                        }
                        changed |= styled_checkbox(
                            ui,
                            palette,
                            &mut settings.scroll_horizontal,
                            "Horizontal Scroll",
                        )
                        .changed();
                    });
                    ui.horizontal(|ui| {
                        let mut mf = settings.scroll_max_frames as u32;
                        if ui.add(egui::Slider::new(&mut mf, 3..=100).text("Max Frames")).changed() {
                            settings.scroll_max_frames = mf as usize;
                            changed = true;
                        }
                        let mut dl = settings.scroll_delay_ms as u32;
                        if ui.add(egui::Slider::new(&mut dl, 80..=1500).text("Delay ms")).changed() {
                            settings.scroll_delay_ms = dl as u64;
                            changed = true;
                        }
                        changed |= ui
                            .add(egui::DragValue::new(&mut settings.scroll_top_trim_px).range(0..=300).prefix("Top trim px: "))
                            .changed();
                        changed |= ui
                            .add(egui::DragValue::new(&mut settings.scroll_bottom_trim_px).range(0..=300).prefix("Bottom trim px: "))
                            .changed();
                    });
                    ui.horizontal(|ui| {
                        changed |= ui.add(egui::DragValue::new(&mut settings.scroll_right_trim_px)
                            .range(0..=300).prefix("Right trim px: "))
                            .on_hover_text("Trim the right edge to remove a vertical scrollbar.").changed();
                        changed |= ui.add(egui::DragValue::new(&mut settings.scroll_overlap_px)
                            .range(0..=8192).prefix("Overlap px: "))
                            .on_hover_text("Use 0 for automatic overlap, or set a fixed number of pixels between frames.").changed();
                    });

                    ui.horizontal_wrapped(|ui| {
                        changed |= ui.checkbox(&mut settings.scroll_preview, "Preview before saving").changed();
                        changed |= ui.checkbox(&mut settings.scroll_to_start, "Scroll to start first").changed();
                        changed |= ui.checkbox(&mut settings.scroll_auto_ignore_bottom, "Ignore fixed bottom edge").changed();
                        changed |= ui.add(egui::DragValue::new(&mut settings.scroll_start_delay_ms)
                            .range(120..=10_000).prefix("Start delay ms ")).changed();
                    });

                    if let Some(mode) = theme_changed {
                        event = Some(SettingsEvent::ThemeChanged(mode));
                    } else if changed && event.is_none() {
                        event = Some(SettingsEvent::Saved);
                    } else if changed {
                        let _ = settings.save();
                    }
                }
                SettingsTab::ImageAndGif => {
                    let mut changed = false;
                    ui.label(RichText::new("Snapshot Image Format").strong().color(palette.text_primary));
                    let is_png = matches!(settings.image_format, ImageFormatSetting::Png);
                    let is_jpg = matches!(settings.image_format, ImageFormatSetting::Jpeg { .. });
                    let is_webp = matches!(settings.image_format, ImageFormatSetting::WebP);
                    let is_bmp = matches!(settings.image_format, ImageFormatSetting::Bmp);
                    let is_tiff = matches!(settings.image_format, ImageFormatSetting::Tiff);
                    let is_gif = matches!(settings.image_format, ImageFormatSetting::Gif);
                    ui.horizontal_wrapped(|ui| {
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
                            is_jpg,
                            "JPEG",
                            "Save compressed JPEG screenshots",
                            "Smaller files for photos and web sharing; quality configurable below.",
                        ) && !is_jpg
                        {
                            settings.image_format = ImageFormatSetting::Jpeg { quality: 92 };
                            changed = true;
                        }
                        if choice_btn(
                            ui,
                            palette,
                            is_webp,
                            "WebP",
                            "Save modern WebP screenshots",
                            "Compact web-friendly format with full alpha transparency.",
                        ) && !is_webp
                        {
                            settings.image_format = ImageFormatSetting::WebP;
                            changed = true;
                        }
                        if choice_btn(
                            ui,
                            palette,
                            is_bmp,
                            "BMP",
                            "Save uncompressed BMP screenshots",
                            "Legacy lossless bitmap format.",
                        ) && !is_bmp
                        {
                            settings.image_format = ImageFormatSetting::Bmp;
                            changed = true;
                        }
                        if choice_btn(
                            ui,
                            palette,
                            is_tiff,
                            "TIFF",
                            "Save archival TIFF screenshots",
                            "High-fidelity uncompressed/lossless archival format.",
                        ) && !is_tiff
                        {
                            settings.image_format = ImageFormatSetting::Tiff;
                            changed = true;
                        }
                        if choice_btn(
                            ui,
                            palette,
                            is_gif,
                            "GIF",
                            "Save static GIF screenshots",
                            "8-bit palette GIF image.",
                        ) && !is_gif
                        {
                            settings.image_format = ImageFormatSetting::Gif;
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
                    changed |= styled_checkbox(
                        ui,
                        palette,
                        &mut settings.optimize_png,
                        "Optimize PNG compression (Best zlib + adaptive filtering)",
                    )
                    .changed();
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut settings.auto_jpeg_threshold_kb, 0..=4096)
                                .text("Auto-switch PNG -> JPEG above KB (0 = disabled)"),
                        )
                        .changed();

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

                    if changed && event.is_none() {
                        event = Some(SettingsEvent::Saved);
                    } else if changed {
                        let _ = settings.save();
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
                    changed |= styled_checkbox(
                        ui,
                        palette,
                        &mut settings.video.use_hardware_encoder,
                        "Enable GPU hardware video encoding (NVENC / QSV / AMF with automatic software fallback)",
                    )
                    .changed();
                    ui.horizontal(|ui| {
                        ui.label("Optional FFmpeg Path:");
                        changed |= ui
                            .add(
                                egui::TextEdit::singleline(&mut settings.video.ffmpeg_custom_path)
                                    .hint_text("e.g. C:\\ffmpeg\\bin\\ffmpeg.exe (blank uses PATH)")
                                    .desired_width(260.0),
                            )
                            .changed();
                        ui.label("Args:");
                        changed |= ui
                            .add(
                                egui::TextEdit::singleline(&mut settings.video.ffmpeg_custom_args)
                                    .hint_text("-preset fast -crf 22")
                                    .desired_width(150.0),
                            )
                            .changed();
                        if with_usage_tip(
                            ui.button("Download FFmpeg…"),
                            "Install the optional FFmpeg tools",
                            "Click to download and verify FFmpeg for recording and conversion.",
                        )
                        .clicked() {
                            event = Some(SettingsEvent::InstallFfmpeg);
                        }
                    });

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Container:");
                        for c in [VideoContainer::Mp4, VideoContainer::Webm, VideoContainer::Mkv] {
                            if choice_btn(
                                ui,
                                palette,
                                settings.video.container == c,
                                c.label(),
                                &format!("Record into {} container", c.label()),
                                "Click to choose MP4, WebM, or Matroska MKV.",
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
                        changed |= styled_checkbox(
                            ui,
                            palette,
                            &mut settings.video.ffmpeg_use_for_recording,
                            "Use FFmpeg Screen Recording Pipeline (x264/x265/NVENC/AMF/QSV/VP9/AV1)",
                        )
                        .changed();
                        if settings.video.ffmpeg_use_for_recording || settings.video.container == VideoContainer::Mkv {
                            egui::ComboBox::from_id_salt("ffmpeg_rec_codec")
                                .selected_text(settings.video.ffmpeg_codec.label())
                                .show_ui(ui, |ui| {
                                    for &fc in FfmpegVideoCodec::all() {
                                        if ui
                                            .selectable_value(&mut settings.video.ffmpeg_codec, fc, fc.label())
                                            .changed()
                                        {
                                            changed = true;
                                        }
                                    }
                                });
                            changed |= ui
                                .add(egui::Slider::new(&mut settings.video.ffmpeg_crf, 12..=40).text("CRF"))
                                .changed();
                            ui.label("Preset:");
                            changed |= ui
                                .add(egui::TextEdit::singleline(&mut settings.video.ffmpeg_preset).desired_width(80.0))
                                .changed();
                        }
                    });
                    if settings.video.ffmpeg_use_for_recording || settings.video.container == VideoContainer::Mkv {
                        changed |= styled_checkbox(
                            ui,
                            palette,
                            &mut settings.video.ffmpeg_separate_audio_tracks,
                            "Include separate desktop and microphone audio tracks",
                        ).changed();
                    }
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

                    if changed && event.is_none() {
                        event = Some(SettingsEvent::Saved);
                    } else if changed {
                        let _ = settings.save();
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
                        ui.label("Image / Default Uploader:");
                        let up_resp = egui::ComboBox::from_id_salt("uploader_provider_combo")
                            .selected_text(settings.uploader.provider.label())
                            .width(240.0)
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
                            "Select default / image upload provider",
                            "Handles image uploads and acts as fallback for text/files unless overridden below.",
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Text Uploader Override:");
                        changed |= optional_provider_combo(
                            ui,
                            "text_provider_combo",
                            &mut settings.uploader.text_provider,
                        );
                        ui.label("File Uploader Override:");
                        changed |= optional_provider_combo(
                            ui,
                            "file_provider_combo",
                            &mut settings.uploader.file_provider,
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("After-Upload Copy Format:");
                        for &fmt in UrlCopyFormat::all() {
                            if choice_btn(
                                ui,
                                palette,
                                settings.after_upload.copy_url_format == fmt,
                                fmt.label(),
                                "URL clipboard format",
                                "Format applied when copying newly uploaded URLs.",
                            ) {
                                settings.after_upload.copy_url_format = fmt;
                                changed = true;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        changed |= styled_checkbox(
                            ui,
                            palette,
                            &mut settings.after_upload.open_url_in_browser,
                            "Open URL in browser after upload",
                        )
                        .changed();
                        changed |= styled_checkbox(
                            ui,
                            palette,
                            &mut settings.after_upload.show_qr_after_upload,
                            "Show QR code for uploaded URL",
                        )
                        .changed();
                        changed |= styled_checkbox(
                            ui,
                            palette,
                            &mut settings.after_upload.delete_local_after_upload,
                            "Delete local file after upload",
                        )
                        .changed();
                    });
                    ui.horizontal_wrapped(|ui| {
                        changed |= styled_checkbox(ui, palette, &mut settings.confirm_before_upload,
                            "Confirm before uploading").changed();
                        changed |= styled_checkbox(ui, palette, &mut settings.after_upload.show_result,
                            "Show upload result").changed();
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
                            if with_usage_tip(
                                ui.button("Sign In with Imgur OAuth (Browser)..."),
                                "Connect an Imgur account",
                                "Complete sign-in in your browser, then return to RustyShare.",
                            )
                            .clicked() {
                                event = Some(SettingsEvent::StartOAuth(OAuthProvider::Imgur));
                            }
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
                                        let default_port = |protocol| if protocol == FtpProtocol::Sftp { 22 } else { 21 };
                                        if settings.uploader.ftp_port == default_port(settings.uploader.ftp_protocol) {
                                            settings.uploader.ftp_port = default_port(proto);
                                        }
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
                                    "Use 21 for FTP or explicit FTPS, 990 for implicit FTPS, or 22 for SFTP unless your server uses another port.",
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
                            if settings.uploader.ftp_protocol == FtpProtocol::Sftp {
                                ui.label("SFTP checks the server’s RSA host key in your Windows OpenSSH known_hosts file.");
                            }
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
                            if with_usage_tip(
                                ui.button("Sign In with Dropbox OAuth (Browser)..."),
                                "Connect a Dropbox account",
                                "Complete sign-in in your browser to authorize uploads.",
                            )
                            .clicked() {
                                event = Some(SettingsEvent::StartOAuth(OAuthProvider::Dropbox));
                            }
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
                            if with_usage_tip(
                                ui.button("Sign In with OneDrive OAuth (Browser)..."),
                                "Connect a OneDrive account",
                                "Complete sign-in in your browser to authorize uploads.",
                            )
                            .clicked() {
                                event = Some(SettingsEvent::StartOAuth(OAuthProvider::OneDrive));
                            }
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
                            if with_usage_tip(
                                ui.button("Sign In with Google Drive OAuth (Browser)..."),
                                "Connect a Google Drive account",
                                "Complete sign-in in your browser to authorize uploads.",
                            )
                            .clicked() {
                                event = Some(SettingsEvent::StartOAuth(OAuthProvider::GoogleDrive));
                            }
                        }
                        UploaderProvider::GoogleCloudStorage => {
                            let extra = &mut settings.uploader.extra_destinations;
                            changed |= text_row(ui, "Bucket", &mut extra.gcs_bucket,
                                "Google Cloud Storage bucket", "Enter the bucket name.");
                            changed |= text_row(ui, "Object prefix", &mut extra.gcs_prefix,
                                "Optional object path prefix", "For example, captures/desktop.");
                            changed |= secret_row(ui, "Access token", &mut extra.gcs_access_token,
                                "Google Cloud Storage OAuth token", "Use a token with the devstorage.read_write scope.");
                            if with_usage_tip(
                                ui.button("Sign in to Google Cloud Storage"),
                                "Authorize Cloud Storage uploads",
                                "Complete Google sign-in in your browser before uploading to the configured bucket.",
                            )
                            .clicked() {
                                event = Some(SettingsEvent::StartOAuth(OAuthProvider::GoogleCloudStorage));
                            }
                        }
                        UploaderProvider::Immich => {
                            let extra = &mut settings.uploader.extra_destinations;
                            changed |= text_row(ui, "Server URL", &mut extra.immich_url,
                                "Immich web app URL", "For example, https://photos.example.com.");
                            changed |= secret_row(ui, "API key", &mut extra.immich_api_key,
                                "Immich API key", "Allow asset upload and, for public links, shared-link creation.");
                            changed |= ui.checkbox(&mut extra.immich_public_link, "Create a public link").changed();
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
                        UploaderProvider::PrivateBin => {
                            let extra = &mut settings.uploader.extra_destinations;
                            changed |= text_row(ui, "Server URL", &mut extra.privatebin_url,
                                "PrivateBin installation", "Enter its HTTPS address.");
                            changed |= text_row(ui, "HTTP username", &mut extra.privatebin_username,
                                "Optional Basic authentication", "Leave blank for a public server.");
                            changed |= secret_row(ui, "HTTP password", &mut extra.privatebin_http_password,
                                "Server password", "Used only for HTTP Basic authentication.");
                            changed |= secret_row(ui, "Paste password", &mut extra.privatebin_paste_password,
                                "Optional paste password", "Recipients need this password along with the link.");
                            changed |= text_row(ui, "Expiration", &mut extra.privatebin_expire,
                                "PrivateBin expiration policy", "Use a server value such as 1hour, 1day or 1week. Blank uses 1week.");
                            changed |= ui.checkbox(&mut extra.privatebin_burn, "Burn after reading").changed();
                        }
                        UploaderProvider::Seafile => {
                            let extra = &mut settings.uploader.extra_destinations;
                            changed |= text_row(ui, "Server URL", &mut extra.seafile_server, "Seafile server", "Enter the HTTPS address of your server.");
                            changed |= secret_row(ui, "API token", &mut extra.seafile_token, "Seafile authentication", "Enter a token with access to the library and share-link creation.");
                            changed |= text_row(ui, "Library ID", &mut extra.seafile_library, "Destination library", "Enter the ID of the library to upload into.");
                            changed |= text_row(ui, "Folder", &mut extra.seafile_folder, "Folder within the library", "Enter an existing folder path or leave blank for the library root.");
                        }
                        UploaderProvider::Streamable => {
                            let extra = &mut settings.uploader.extra_destinations;
                            changed |= text_row(ui, "Email", &mut extra.streamable_email, "Streamable account", "Enter the account email for authenticated video uploads.");
                            changed |= secret_row(ui, "Password", &mut extra.streamable_password, "Streamable authentication", "Enter the account password, or leave both account fields blank if anonymous uploads are available.");
                        }
                        UploaderProvider::Plik => {
                            let extra = &mut settings.uploader.extra_destinations;
                            changed |= text_row(ui, "Server URL", &mut extra.plik_server, "Plik server", "Enter the HTTPS address of the Plik server.");
                            changed |= secret_row(ui, "Upload token", &mut extra.plik_token, "Optional Plik authentication", "Provide a token if your server requires one.");
                            changed |= with_usage_tip(ui.add(egui::DragValue::new(&mut extra.plik_ttl_seconds).suffix(" s")),
                                "Upload expiration", "Enter a lifetime in seconds, or use zero for the server default.").changed();
                            changed |= with_usage_tip(ui.checkbox(&mut extra.plik_one_shot, "Single download"),
                                "Expire the link after its first download", "Enable single-download sharing on servers that allow it.").changed();
                        }
                        UploaderProvider::MediaFire => {
                            let extra = &mut settings.uploader.extra_destinations;
                            changed |= text_row(ui, "Email", &mut extra.mediafire_email,
                                "MediaFire account email", "Enter the email used to sign in.");
                            changed |= secret_row(ui, "Password", &mut extra.mediafire_password,
                                "MediaFire account password", "Used to request an upload session.");
                            changed |= text_row(ui, "Application ID", &mut extra.mediafire_app_id,
                                "MediaFire application ID", "Enter your MediaFire developer application ID.");
                            changed |= secret_row(ui, "API key", &mut extra.mediafire_api_key,
                                "MediaFire API key", "Enter the key for this application ID.");
                            changed |= text_row(ui, "Path", &mut extra.mediafire_path,
                                "MediaFire upload path", "Leave blank to use the default folder.");
                        }
                        UploaderProvider::DiscordWebhook => {
                            changed |= secret_row(
                                ui,
                                "Discord Webhook URL:",
                                &mut settings.uploader.discord_webhook_url,
                                "Discord channel webhook URL",
                                "Paste your https://discord.com/api/webhooks/... URL to post captures and get CDN links.",
                            );
                        }
                        UploaderProvider::SxcuCustom => {
                            ui.horizontal(|ui| {
                                if with_usage_tip(
                                    ui.button("Import .sxcu File..."),
                                    "Load a ShareX custom uploader",
                                    "Choose an .sxcu file to add its upload configuration.",
                                )
                                .clicked() {
                                    if let Some(p) = rfd::FileDialog::new()
                                        .add_filter("ShareX Custom Uploader", &["sxcu", "json"])
                                        .pick_file()
                                    {
                                        if let Ok(raw) = std::fs::read_to_string(&p) {
                                            match parse_sxcu_json(&raw) {
                                                Ok(sxcu) => {
                                                    settings.uploader.active_sxcu_name = sxcu.name.clone();
                                                    settings.uploader.sxcu_profiles.retain(|x| x.name != sxcu.name);
                                                    settings.uploader.sxcu_profiles.push(sxcu);
                                                    changed = true;
                                                    event = Some(SettingsEvent::Status("Imported .sxcu uploader".to_string()));
                                                }
                                                Err(err) => {
                                                    event = Some(SettingsEvent::Status(err));
                                                }
                                            }
                                        }
                                    }
                                }
                                if let Some(cur) = settings
                                    .uploader
                                    .sxcu_profiles
                                    .iter()
                                    .find(|p| p.name == settings.uploader.active_sxcu_name)
                                    .or_else(|| settings.uploader.sxcu_profiles.first())
                                {
                                    if with_usage_tip(
                                        ui.button("Export Active .sxcu..."),
                                        "Save the selected custom uploader",
                                        "Choose a location for the ShareX-compatible .sxcu file.",
                                    )
                                    .clicked() {
                                        if let Some(dest) = rfd::FileDialog::new()
                                            .add_filter("ShareX Custom Uploader", &["sxcu"])
                                            .set_file_name(format!("{}.sxcu", cur.name))
                                            .save_file()
                                        {
                                            if let Ok(json) = serialize_sxcu_json(cur) {
                                                let _ = std::fs::write(&dest, json.as_bytes());
                                                event = Some(SettingsEvent::Status(format!(
                                                    "Exported {}",
                                                    dest.display()
                                                )));
                                            }
                                        }
                                    }
                                }
                            });
                            if settings.uploader.sxcu_profiles.is_empty() {
                                ui.label(
                                    RichText::new("No .sxcu profiles imported yet. Import any ShareX .sxcu file above.")
                                        .color(palette.text_secondary),
                                );
                            } else {
                                ui.horizontal(|ui| {
                                    ui.label("Active Profile:");
                                    egui::ComboBox::from_id_salt("sxcu_active_combo")
                                        .selected_text(&settings.uploader.active_sxcu_name)
                                        .show_ui(ui, |ui| {
                                            for p in &settings.uploader.sxcu_profiles {
                                                if ui
                                                    .selectable_value(
                                                        &mut settings.uploader.active_sxcu_name,
                                                        p.name.clone(),
                                                        format!("{} ({})", p.name, p.request_url),
                                                    )
                                                    .changed()
                                                {
                                                    changed = true;
                                                }
                                            }
                                        });
                                });
                            }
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
                        UploaderProvider::BackblazeB2 => {
                            changed |= text_row(ui, "Key ID:", &mut settings.uploader.b2_key_id, "Backblaze B2 Key ID", "Paste your Backblaze Application Key ID.");
                            changed |= secret_row(ui, "Application Key:", &mut settings.uploader.b2_app_key, "Backblaze B2 Application Key", "Paste your Backblaze secret Application Key.");
                            changed |= text_row(ui, "Bucket ID:", &mut settings.uploader.b2_bucket_id, "Backblaze B2 Bucket ID", "Paste the 24-character Bucket ID.");
                            changed |= text_row(ui, "Bucket Name:", &mut settings.uploader.b2_bucket_name, "Backblaze B2 Bucket Name", "Bucket name used in friendly download URLs.");
                        }
                        UploaderProvider::AzureBlob => {
                            changed |= secret_row(
                                ui,
                                "Container SAS URL:",
                                &mut settings.uploader.azure_sas_url,
                                "Azure Blob Container SAS URL",
                                "Paste https://<account>.blob.core.windows.net/<container>?sv=... SAS URL.",
                            );
                        }
                        UploaderProvider::Nextcloud => {
                            changed |= text_row(ui, "Server URL", &mut settings.uploader.nextcloud_url, "Nextcloud HTTPS URL", "https://cloud.example.com");
                            changed |= text_row(ui, "Username", &mut settings.uploader.nextcloud_username, "Nextcloud username", "Account name");
                            changed |= secret_row(ui, "App password", &mut settings.uploader.nextcloud_password, "Nextcloud app password", "Create a revocable app password in Nextcloud security settings.");
                            changed |= text_row(ui, "Folder", &mut settings.uploader.nextcloud_folder, "Existing Nextcloud folder", "Leave blank for the root of your files.");
                            changed |= ui.checkbox(&mut settings.uploader.nextcloud_public_link, "Create a public read-only link").changed();
                        }
                        UploaderProvider::Box => {
                            changed |= secret_row(ui, "Access token", &mut settings.uploader.box_access_token, "Box access token", "Paste a Box API access token with write access.");
                            changed |= text_row(ui, "Folder ID", &mut settings.uploader.box_folder_id, "Numeric Box folder ID", "Leave blank for the root folder.");
                            changed |= ui.checkbox(&mut settings.uploader.box_public_link, "Create a public link").changed();
                        }
                        UploaderProvider::Chevereto => {
                            changed |= text_row(ui, "Site Base URL:", &mut settings.uploader.chevereto_url, "Chevereto server URL", "e.g. https://img.example.com");
                            changed |= secret_row(ui, "API Key:", &mut settings.uploader.chevereto_api_key, "Chevereto API v1 Key", "Paste your Chevereto X-API-Key.");
                        }
                        UploaderProvider::Flickr => {
                            let extra = &mut settings.uploader.extra_destinations;
                            changed |= text_row(ui, "Consumer key", &mut extra.flickr_key, "Flickr OAuth consumer key", "Flickr app key");
                            changed |= secret_row(ui, "Consumer secret", &mut extra.flickr_secret, "Flickr OAuth consumer secret", "Flickr app secret");
                            changed |= secret_row(ui, "Access token", &mut extra.flickr_token, "Flickr OAuth access token", "Token authorized to upload images");
                            changed |= secret_row(ui, "Token secret", &mut extra.flickr_token_secret, "Flickr OAuth token secret", "Secret paired with the access token");
                            changed |= ui.checkbox(&mut extra.flickr_public, "Make uploaded photos public").changed();
                        }
                        UploaderProvider::ImageShack => {
                            let extra = &mut settings.uploader.extra_destinations;
                            changed |= secret_row(ui, "API key", &mut extra.imageshack_key, "ImageShack API key", "ImageShack developer key");
                            changed |= secret_row(ui, "Auth token", &mut extra.imageshack_token, "ImageShack auth token", "Token for your ImageShack account");
                            changed |= ui.checkbox(&mut extra.imageshack_public, "Make uploaded images public").changed();
                        }
                        UploaderProvider::Mega => {
                            let extra = &mut settings.uploader.extra_destinations;
                            changed |= text_row(ui, "MEGAclient.exe", &mut extra.mega_client_path, "Path to a signed-in MEGAcmd installation", "C:\\path\\to\\MEGAclient.exe");
                            changed |= text_row(ui, "Remote folder", &mut extra.mega_folder, "MEGA folder for exported files", "Files are uploaded and exported with public links.");
                        }
                        UploaderProvider::SmtpEmail => {
                            changed |= text_row(ui, "SMTP Host:", &mut settings.uploader.smtp_host, "SMTP hostname", "e.g. smtp.gmail.com");
                            ui.horizontal(|ui| {
                                ui.label("Port:");
                                changed |= ui.add(egui::DragValue::new(&mut settings.uploader.smtp_port).range(1..=65535)).changed();
                            });
                            changed |= text_row(ui, "Username / From:", &mut settings.uploader.smtp_user, "SMTP login email", "Sender email address.");
                            changed |= secret_row(ui, "Password / App Password:", &mut settings.uploader.smtp_pass, "SMTP password", "Account or app-specific password.");
                            changed |= text_row(ui, "Recipient Email (To):", &mut settings.uploader.smtp_to, "Destination email address", "Recipient email address for captured files.");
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
                    } else if matches!(
                        settings.url_shortener.provider,
                        UrlShortenerProvider::Bitly
                            | UrlShortenerProvider::Kutt
                            | UrlShortenerProvider::Shlink
                            | UrlShortenerProvider::Yourls
                    ) {
                        changed |= secret_row(
                            ui,
                            "Shortener API Key / Signature:",
                            &mut settings.shortener_api_key,
                            "Shortener API token",
                            "Bitly Bearer token, Kutt/Shlink X-API-Key, or YOURLS signature.",
                        );
                        if matches!(
                            settings.url_shortener.provider,
                            UrlShortenerProvider::Kutt
                                | UrlShortenerProvider::Shlink
                                | UrlShortenerProvider::Yourls
                        ) {
                            changed |= text_row(
                                ui,
                                "Shortener Endpoint URL:",
                                &mut settings.shortener_endpoint_url,
                                "Self-hosted API base URL",
                                "Base URL for Kutt, Shlink, or YOURLS yourls-api.php endpoint.",
                            );
                        }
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
                            changed |= styled_checkbox(
                                ui,
                                palette,
                                &mut rule.delete_after_upload,
                                "Delete src",
                            )
                            .changed();
                            ui.label("Filter:");
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(&mut rule.filter_glob)
                                        .hint_text("*.png;*.jpg")
                                        .desired_width(90.0),
                                )
                                .changed();
                            if with_usage_tip(
                                ui.small_button("Move To..."),
                                "Choose a destination for uploaded files",
                                "Select the folder this rule moves files to after a successful upload.",
                            )
                            .clicked() {
                                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                    rule.move_to_folder = Some(dir);
                                    changed = true;
                                }
                            }
                            if rule.move_to_folder.is_some() && with_usage_tip(
                                ui.small_button("Clr Move"),
                                "Clear the post-upload move folder",
                                "Click to keep files in the watched folder after uploading.",
                            )
                            .clicked() {
                                rule.move_to_folder = None;
                                changed = true;
                            }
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

                    if changed && event.is_none() {
                        event = Some(SettingsEvent::Saved);
                    } else if changed {
                        let _ = settings.save();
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

                    ui.separator();
                    ui.label("Browser uploads · Chrome and Edge");
                    ui.label("Load the RustyShare browser folder as an unpacked extension, then enter its ID.");
                    if with_usage_tip(
                        ui.button("Open browser extension folder"),
                        "Find the bundled browser extension",
                        "Open the folder to select it when loading an unpacked extension.",
                    )
                    .clicked() {
                        if let Ok(executable) = std::env::current_exe() {
                            let folder = executable.with_file_name("browser");
                            if folder.is_dir() {
                                crate::ui::win32_window::open_path_in_explorer(&folder);
                            } else {
                                event = Some(SettingsEvent::Status("Install RustyShare to get the browser extension folder".into()));
                            }
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.browser_extension_id).hint_text("Browser extension ID"));
                        if with_usage_tip(
                            ui.button("Register browser extension"),
                            "Connect the extension to RustyShare",
                            "Enter the installed extension ID, then register the local browser connection.",
                        )
                        .clicked() {
                            event = Some(SettingsEvent::RegisterBrowserExtension(self.browser_extension_id.clone()));
                        }
                        if !settings.browser_extension_id.is_empty() && with_usage_tip(
                            ui.button("Disconnect extension"),
                            "Remove the local browser connection",
                            "Click to unregister the extension from RustyShare.",
                        )
                        .clicked() {
                            event = Some(SettingsEvent::RegisterBrowserExtension(String::new()));
                        }
                    });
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

fn tray_click_combo(ui: &mut Ui, id: &str, val: &mut TrayClickAction) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(id)
        .selected_text(val.label())
        .width(150.0)
        .show_ui(ui, |ui| {
            for &act in TrayClickAction::all() {
                if ui.selectable_value(val, act, act.label()).changed() {
                    changed = true;
                }
            }
        });
    changed
}

fn optional_provider_combo(ui: &mut Ui, id: &str, val: &mut Option<UploaderProvider>) -> bool {
    let mut changed = false;
    let cur = match val {
        None => "Same as Default".to_string(),
        Some(p) => p.label().to_string(),
    };
    egui::ComboBox::from_id_salt(id)
        .selected_text(cur)
        .width(180.0)
        .show_ui(ui, |ui| {
            if ui.selectable_value(val, None, "Same as Default").changed() {
                changed = true;
            }
            for &p in UploaderProvider::all() {
                if ui.selectable_value(val, Some(p), p.label()).changed() {
                    changed = true;
                }
            }
        });
    changed
}
