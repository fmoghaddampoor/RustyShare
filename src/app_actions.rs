//! Capture, recording, upload, OCR, history, and workflow actions for [`RustyShareCore`].

use crate::app::{
    BackgroundJobResult, DashboardPage, PinRequest, RustyShareCore, ToastData, WakeSignal, WinOp,
};
use crate::ui::capture_overlay_gpui::CapturePurpose;
use crate::capture::{
    capture_active_window, capture_monitor, capture_primary_monitor, capture_rect,
    capture_scrolling_region_with_options, capture_virtual_screen, copy_file_to_clipboard,
    copy_image_to_clipboard, copy_text_to_clipboard, draw_cursor_onto_rgba, generate_thumbnail,
    get_foreground_window_meta, get_primary_monitor_rect, read_image_from_clipboard,
    read_text_from_clipboard, save_image_to_file, save_image_with_options, ScrollingCaptureUpdate,
    ScrollingOptions,
};
use crate::config::{
    AppSettings, FilenameContext, ImageFormatSetting, TrayClickAction, WorkflowActionKind,
};
use crate::editor::rasterize_annotations;
use crate::history::{HistoryEntry, MediaKind, CLIPBOARD_ONLY_FILE_NAME};
use crate::ipc::IpcResponse;
use crate::logging::set_crash_breadcrumb;
use crate::ocr::recognize_rgba_image;
use crate::recording::{
    CompletedRecording, RecordingMode,
};
use crate::tools::{
    apply_effect_layer, apply_effect_preset, apply_effect_stack, combine_images,
    create_thumbnail_image, decode_qr_from_image, ImageEffectLayer, WatermarkCorner,
    CombineDirection,
};
use crate::ui::capture_overlay_gpui::CapturePurpose as Purpose;
use crate::ui::recording_border::RecordingBorderOverlay;
use crate::ui::win32_window;
use crate::uploader::http_client::{track_upload, UploadTransfer};
use crate::uploader::oauth::OAuthSession;
use crate::uploader::queue::UploadPreferences;
use crate::uploader::{
    delete_remote_url, download_url_to_file, format_uploaded_url, resolve_provider_for_kind,
    run_external_cli_action, shorten_url_with_credentials, upload_file_with_settings,
    OAuthProvider, UploadContentKind, UploaderProvider, UrlShortenerProvider,
    UrlShortenerSettings, WatchFolderHit,
};
use crate::app::PendingUpload;
use image::RgbaImage;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

impl RustyShareCore {
    // ------------------------------------------------------------------
    // Capture pipeline
    // ------------------------------------------------------------------

    /// Opens the capture overlay now, or schedules it after the configured delay.
    pub fn schedule_or_open_capture_overlay(&mut self, purpose: CapturePurpose) {
        if self.capture_delay_secs > 0 {
            let target = Instant::now() + Duration::from_secs(self.capture_delay_secs);
            self.pending_delayed_capture = Some((target, purpose));
            self.set_status(format!("Capturing in {}s...", self.capture_delay_secs));
        } else {
            self.open_capture_overlay(purpose);
        }
    }

    fn is_capture_overlay_open(&self) -> bool {
        self.overlay_window.is_some() || self.overlay_launch.is_some()
    }

    /// Keeps the toast, and the dashboard when requested, out of the next screen grab.
    ///
    /// Hiding a window needs its UI thread, which is busy while it captures, so the windows are
    /// excluded from capture instead. Pass the result to [`Self::end_capture_exclusion`].
    fn begin_capture_exclusion(&self, exclude_dashboard: bool) -> Vec<isize> {
        let dashboard = self.dashboard_hwnd.filter(|_| exclude_dashboard);
        let excluded: Vec<isize> = self.toast_hwnd.into_iter().chain(dashboard).collect();
        for &hwnd in &excluded {
            win32_window::set_exclude_from_capture(hwnd, true);
        }
        if !excluded.is_empty() {
            win32_window::flush_dwm();
            win32_window::flush_dwm();
        }
        excluded
    }

    fn end_capture_exclusion(&self, excluded: Vec<isize>) {
        for hwnd in excluded {
            win32_window::set_exclude_from_capture(hwnd, false);
        }
    }

    /// Freezes the virtual desktop and launches the GPUI capture overlay window.
    pub fn open_capture_overlay(&mut self, purpose: CapturePurpose) {
        if self.is_capture_overlay_open() {
            log::info!("Ignoring {purpose:?}: a capture overlay is already open");
            return;
        }
        self.remember_dashboard_placement();
        let keep_rustyshare_visible = self.settings.capture_rustyshare_window
            && !matches!(purpose, Purpose::PickVideoRegion | Purpose::PickGifRegion);
        self.overlay_opened_from_dashboard = self.dashboard_window.is_some();
        set_crash_breadcrumb(format!("open_capture_overlay:{purpose:?}"));
        log::info!(
            "open_capture_overlay(purpose={:?}, keep_rustyshare_visible={}, from_dashboard={})",
            purpose,
            keep_rustyshare_visible,
            self.overlay_opened_from_dashboard
        );
        // Dismiss any visible capture toast so it never appears in the frozen frame.
        self.toast_data = None;
        self.toast_hide_at = None;
        self.overlay_hid_dashboard = false;
        if self.dashboard_window.is_some() && !keep_rustyshare_visible {
            if let Some(hwnd) = self.dashboard_hwnd {
                let _ = self.winop_tx.send(WinOp::HideWindow(hwnd));
                self.overlay_hid_dashboard = true;
            }
        }
        let virtual_rect = crate::capture::get_virtual_screen_rect();
        let monitors = crate::capture::enumerate_monitors();
        let exclude_hwnd = if keep_rustyshare_visible { None } else { self.dashboard_hwnd };
        let windows = crate::capture::enumerate_visible_windows(exclude_hwnd);
        let excluded = self.begin_capture_exclusion(!keep_rustyshare_visible);
        let captured = {
            #[cfg(debug_assertions)]
            {
                if std::env::var_os("RUSTYSHARE_QA_FAKE_DESKTOP").is_some() {
                    Ok(synth_qa_desktop(
                        virtual_rect.width.max(64),
                        virtual_rect.height.max(64),
                    ))
                } else {
                    capture_virtual_screen().and_then(|f| f.into_rgba_image())
                }
            }
            #[cfg(not(debug_assertions))]
            {
                capture_virtual_screen().and_then(|f| f.into_rgba_image())
            }
        };
        self.end_capture_exclusion(excluded);
        match captured {
            Ok(mut img) => {
                if self.should_capture_cursor()
                    && matches!(
                        purpose,
                        Purpose::SnapshotAnnotate | Purpose::SnapshotLight | Purpose::PinRegion
                    )
                {
                    draw_cursor_onto_rgba(&mut img, virtual_rect.x, virtual_rect.y);
                }
                log::info!(
                    "Captured virtual desktop bitmap {}x{} for overlay ({} monitors, {} windows)",
                    img.width(),
                    img.height(),
                    monitors.len(),
                    windows.len()
                );
                self.overlay_seq += 1;
                self.overlay_launch = Some(crate::app::OverlayLaunch {
                    id: self.overlay_seq,
                    purpose,
                    image: Arc::new(img),
                    virtual_rect,
                    monitors,
                    windows,
                });
            }
            Err(err) => {
                self.set_status(format!("Capture failed: {err}"));
                if self.overlay_hid_dashboard {
                    self.restore_dashboard_after_overlay();
                }
            }
        }
    }

    fn restore_dashboard_after_overlay(&mut self) {
        if self.overlay_hid_dashboard {
            self.overlay_hid_dashboard = false;
            if let Some(hwnd) = self.dashboard_hwnd {
                let _ = self.winop_tx.send(WinOp::BringToForeground(hwnd));
            }
        }
    }

    /// Handles overlay cancellation (Esc / right-click / window closed externally).
    pub fn cancel_capture_overlay(&mut self) {
        self.active_hotkey_override = None;
        self.overlay_window = None;
        self.overlay_hwnd = None;
        self.overlay_launch = None;
        self.restore_dashboard_after_overlay();
    }

    /// Completes a color-picker overlay click with the sampled `#RRGGBB` value.
    pub fn complete_overlay_color_picked(&mut self, hex: String) {
        self.active_hotkey_override = None;
        self.overlay_window = None;
        self.overlay_hwnd = None;
        self.overlay_launch = None;
        self.set_tools_color_hex(&hex);
        let _ = copy_text_to_clipboard(&hex);
        self.tools_tab = crate::app::ToolsTab::Colors;
        self.set_status(format!("Picked {hex} (copied to clipboard)"));
        self.restore_dashboard_after_overlay();
        self.show_dashboard(DashboardPage::Tools);
    }

    /// Completes a screen-ruler overlay drag with its measurement summary.
    pub fn complete_overlay_ruler(&mut self, summary: String) {
        self.active_hotkey_override = None;
        self.overlay_window = None;
        self.overlay_hwnd = None;
        self.overlay_launch = None;
        self.set_status(format!("Measured {summary}"));
        self.restore_dashboard_after_overlay();
    }

    /// Dispatches a completed overlay selection according to its capture purpose.
    pub fn complete_overlay_selection(&mut self, purpose: CapturePurpose, rect: crate::capture::CaptureRect, image: RgbaImage) {
        self.overlay_window = None;
        self.overlay_hwnd = None;
        self.overlay_launch = None;
        self.last_capture_region = Some(rect);

        // Task overrides only apply to saved snapshots; never leak them into a later capture.
        if !matches!(purpose, Purpose::SnapshotLight | Purpose::PickScrollingRegion) {
            self.active_hotkey_override = None;
        }
        match purpose {
            Purpose::SnapshotAnnotate => {
                // Region snapshots open directly in the annotation editor so the capture
                // can be drawn on, cropped, or blurred before saving or copying.
                self.last_capture_region = Some(rect);
                self.restore_dashboard_after_overlay();
                self.open_raw_image_in_editor(image, None);
                self.set_status("Captured region — annotate, then Save or Copy");
            }
            Purpose::SnapshotLight => {
                self.last_capture_region = Some(rect);
                let copy_clip = self
                    .active_hotkey_override
                    .as_ref()
                    .and_then(|o| o.copy_image_to_clipboard)
                    .unwrap_or(self.settings.after_capture.copy_image_to_clipboard);
                let save_file = self
                    .active_hotkey_override
                    .as_ref()
                    .and_then(|o| o.save_image_to_file)
                    .unwrap_or(self.settings.after_capture.save_image_to_file);
                let open_editor = self
                    .active_hotkey_override
                    .as_ref()
                    .and_then(|o| o.open_in_editor)
                    .unwrap_or(self.settings.after_capture.open_in_editor);
                let mut img = image;
                let apply_fx = self
                    .active_hotkey_override
                    .as_ref()
                    .and_then(|o| o.apply_image_effect)
                    .unwrap_or(self.settings.image_effect_preset.enabled);
                if apply_fx || !self.settings.effect_layers.is_empty() {
                    let mut preset = self.settings.image_effect_preset.clone();
                    preset.enabled = apply_fx;
                    img = apply_effect_stack(&img, &preset, &self.settings.effect_layers);
                }
                match self.save_snapshot_image(&img, copy_clip, save_file) {
                    Ok(entry) => {
                        self.set_status(format!("Captured {}", entry.file_name));
                        self.finish_snapshot_capture(entry, img, open_editor, false);
                    }
                    Err(err) => {
                        self.set_status(format!("Capture save failed: {err}"));
                        self.restore_dashboard_after_overlay();
                    }
                }
            }
            Purpose::PinRegion => {
                self.pin_image(image, "Pinned region".to_string());
                self.set_status("Pinned region to screen");
                self.restore_dashboard_after_overlay();
            }
            Purpose::OcrRegion => {
                self.restore_dashboard_after_overlay();
                self.run_ocr_on_image("Region selection".to_string(), image);
            }
            Purpose::PickScrollingRegion => {
                self.restore_dashboard_after_overlay();
                self.begin_scrolling_capture(rect);
            }
            Purpose::ScanQrRegion => {
                let res = decode_qr_from_image(&image);
                if let Ok(list) = &res {
                    if let Some(first) = list.first() {
                        let _ = copy_text_to_clipboard(first);
                    }
                }
                self.tools_qr_decode = Some(res);
                self.tools_tab = crate::app::ToolsTab::QrCode;
                self.set_status("Scanned QR code region");
                self.show_dashboard(DashboardPage::Tools);
            }
            Purpose::PickVideoRegion => {
                self.restore_dashboard_after_overlay();
                self.begin_video_recording(rect, None);
            }
            Purpose::PickGifRegion => {
                self.restore_dashboard_after_overlay();
                self.begin_gif_recording(rect, None);
            }
            Purpose::ColorPicker | Purpose::ScreenRuler => {}
        }
    }

    /// Completes an overlay annotation snapshot (Save / Copy / Enter) with explicit copy and save flags.
    pub fn complete_overlay_snapshot(
        &mut self,
        rect: crate::capture::CaptureRect,
        image: RgbaImage,
        copy_to_clipboard: bool,
        save_to_file: bool,
    ) {
        self.overlay_window = None;
        self.overlay_hwnd = None;
        self.overlay_launch = None;
        self.last_capture_region = Some(rect);
        let open_ed_final = self
            .active_hotkey_override
            .as_ref()
            .and_then(|o| o.open_in_editor)
            .unwrap_or(self.settings.after_capture.open_in_editor);
        let stay_on_dashboard =
            self.overlay_opened_from_dashboard && self.settings.capture_rustyshare_window;
        log::info!(
            "complete_overlay_snapshot ({}x{}, copy={}, save={}, open_editor={})",
            image.width(),
            image.height(),
            copy_to_clipboard,
            save_to_file,
            open_ed_final
        );
        self.restore_dashboard_after_overlay();
        match self.save_snapshot_image(&image, copy_to_clipboard, save_to_file) {
            Ok(entry) => {
                self.set_status(if entry.is_saved_to_file() {
                    format!("Saved {}", entry.file_name)
                } else {
                    "Copied capture to the clipboard".to_string()
                });
                self.finish_snapshot_capture(entry, image, open_ed_final, stay_on_dashboard);
            }
            Err(err) => {
                log::error!("Snapshot save error: {err}");
                self.set_status(format!("Snapshot error: {err}"));
            }
        }
    }

    /// Captures without the overlay (fullscreen, monitor, active window, or last region).
    pub fn capture_non_interactive(
        &mut self,
        mode: &str,
        rect: Option<crate::capture::CaptureRect>,
        monitor_index: Option<usize>,
    ) {
        if self.is_capture_overlay_open() {
            log::info!("Ignoring {mode} capture: a capture overlay is already open");
            return;
        }
        self.remember_dashboard_placement();
        let was_dashboard = self.dashboard_window.is_some();
        let hide_before_capture = was_dashboard && !self.settings.capture_rustyshare_window;
        self.toast_data = None;
        self.toast_hide_at = None;

        // The dashboard is hidden after this handler returns, so "active window" means the
        // window behind it.
        let (mut mode, mut rect) = (mode, rect);
        if mode == "active_window" && hide_before_capture {
            if let Some(hwnd) = self.dashboard_hwnd.filter(|&hwnd| win32_window::is_window_foreground(hwnd)) {
                let window_behind = crate::capture::enumerate_visible_windows(Some(hwnd))
                    .into_iter()
                    .find(|window| !window.title.trim().is_empty());
                if let Some(window_behind) = window_behind {
                    mode = "region";
                    rect = Some(window_behind.rect);
                }
            }
        }
        let excluded = self.begin_capture_exclusion(hide_before_capture);
        if hide_before_capture {
            if let Some(hwnd) = self.dashboard_hwnd {
                let _ = self.winop_tx.send(WinOp::HideWindow(hwnd));
            }
        }

        let ov = self.active_hotkey_override.take();
        let copy_clip_final = ov
            .as_ref()
            .and_then(|o| o.copy_image_to_clipboard)
            .unwrap_or(self.settings.after_capture.copy_image_to_clipboard);
        let open_ed_final = ov
            .as_ref()
            .and_then(|o| o.open_in_editor)
            .unwrap_or(self.settings.after_capture.open_in_editor);
        self.active_hotkey_override = ov;

        let captured = self.capture_snapshot_with_image(mode, rect, monitor_index, copy_clip_final, &[]);
        self.end_capture_exclusion(excluded);
        self.active_hotkey_override = None;
        match captured {
            Ok((entry, img)) => {
                self.set_status(format!("Captured {}", entry.file_name));
                let stay_on_dashboard = was_dashboard && self.settings.capture_rustyshare_window;
                self.finish_snapshot_capture(entry, img, open_ed_final, stay_on_dashboard);
            }
            Err(err) => {
                self.set_status(format!("Capture failed: {err}"));
                if was_dashboard {
                    if let Some(hwnd) = self.dashboard_hwnd {
                        let _ = self.winop_tx.send(WinOp::BringToForeground(hwnd));
                    }
                }
            }
        }
    }

    /// Runs the post-capture pipeline: sound, pin, QR, photo editor, editor, action menu, toast.
    pub fn finish_snapshot_capture(
        &mut self,
        entry: HistoryEntry,
        image: RgbaImage,
        open_in_editor: bool,
        stay_on_visible_dashboard: bool,
    ) {
        if self.settings.play_capture_sound {
            crate::audio::sounds::play_capture_shutter_with(self.settings.custom_capture_sound_wav.as_deref());
        }
        if self.settings.after_capture.pin_to_screen {
            self.pin_image(image.clone(), entry.file_name.clone());
        }
        if self.settings.after_capture.scan_qr {
            self.tools_qr_decode = Some(decode_qr_from_image(&image));
        }
        if self.settings.after_capture.open_in_photo_editor {
            self.open_in_photo_editor(image.clone(), entry.file_name.clone());
            self.show_dashboard(DashboardPage::Tools);
            self.show_capture_toast(&entry, &image);
            return;
        }
        if open_in_editor {
            self.open_capture_in_editor(&entry, &image);
            self.show_capture_toast(&entry, &image);
            return;
        }
        if self.settings.after_capture.show_action_menu {
            self.after_capture_menu = Some((entry.clone(), image.clone()));
        }
        if self.settings.after_capture.show_action_menu || self.settings.after_capture.scan_qr {
            self.show_capture_toast(&entry, &image);
            let page = if self.settings.after_capture.scan_qr {
                self.tools_tab = crate::app::ToolsTab::QrCode;
                DashboardPage::Tools
            } else {
                self.dashboard_page.clone()
            };
            self.show_dashboard(page);
            return;
        }
        if stay_on_visible_dashboard || self.settings.show_main_window_after_capture {
            self.show_capture_toast(&entry, &image);
            let next_page = if stay_on_visible_dashboard {
                self.dashboard_page.clone()
            } else {
                DashboardPage::History(crate::history::MediaFilter::All)
            };
            self.show_dashboard(next_page);
            return;
        }
        if self.settings.show_capture_toast {
            self.show_capture_toast(&entry, &image);
        }
    }

    /// Shows the bottom-right capture toast for `entry` when enabled.
    pub fn show_capture_toast(&mut self, entry: &HistoryEntry, image: &RgbaImage) {
        if !self.settings.show_capture_toast {
            return;
        }
        self.toast_seq += 1;
        self.toast_data = Some(ToastData {
            id: self.toast_seq,
            entry: entry.clone(),
            image: Arc::new(image.clone()),
        });
        self.toast_hide_at = Some(Instant::now() + Duration::from_secs(10));
    }

    /// Dismisses the active capture toast.
    pub fn dismiss_capture_toast(&mut self) {
        self.toast_data = None;
        self.toast_hide_at = None;
    }

    /// Captures synchronously and saves the resulting history entry.
    pub fn capture_snapshot_sync(
        &mut self,
        mode: &str,
        rect: Option<crate::capture::CaptureRect>,
        monitor_index: Option<usize>,
        copy_clip: bool,
        annotations: &[crate::editor::Annotation],
    ) -> Result<HistoryEntry, String> {
        let (entry, _) = self.capture_snapshot_with_image(mode, rect, monitor_index, copy_clip, annotations)?;
        Ok(entry)
    }

    /// Captures a frame, applies cursor/annotations/effects/watermark, and saves it.
    pub fn capture_snapshot_with_image(
        &mut self,
        mode: &str,
        rect: Option<crate::capture::CaptureRect>,
        monitor_index: Option<usize>,
        copy_clip: bool,
        annotations: &[crate::editor::Annotation],
    ) -> Result<(HistoryEntry, RgbaImage), String> {
        let frame = match mode {
            "primary" => capture_primary_monitor()?,
            "monitor" => capture_monitor(monitor_index.unwrap_or(0))?,
            "active_window" => capture_active_window()?,
            "region" => {
                let r = rect.ok_or_else(|| "region capture requires rect".to_string())?;
                capture_rect(r)?
            }
            _ => capture_virtual_screen()?,
        };
        let mut image = frame.to_rgba_image()?;
        if self.should_capture_cursor() {
            draw_cursor_onto_rgba(&mut image, frame.origin_x, frame.origin_y);
        }
        if !annotations.is_empty() {
            image = rasterize_annotations(&image, annotations);
        }
        let apply_fx = self
            .active_hotkey_override
            .as_ref()
            .and_then(|o| o.apply_image_effect)
            .unwrap_or(self.settings.image_effect_preset.enabled);
        if apply_fx || !self.settings.effect_layers.is_empty() {
            let mut preset_for_stack = self.settings.image_effect_preset.clone();
            preset_for_stack.enabled = apply_fx;
            image = apply_effect_stack(&image, &preset_for_stack, &self.settings.effect_layers);
        }
        if self.settings.after_capture.apply_watermark
            && !self.settings.after_capture.watermark_text.trim().is_empty()
        {
            let wm_layer = ImageEffectLayer::TextWatermark {
                text: self.settings.after_capture.watermark_text.clone(),
                font_size: 20.0,
                color: [255, 255, 255, 190],
                corner: WatermarkCorner::BottomRight,
                margin: 16,
            };
            image = apply_effect_layer(&image, &wm_layer);
        }
        let save_file = self
            .active_hotkey_override
            .as_ref()
            .and_then(|o| o.save_image_to_file)
            .unwrap_or(self.settings.after_capture.save_image_to_file);
        let entry = self.save_snapshot_image(&image, copy_clip, save_file)?;
        Ok((entry, image))
    }

    /// Saves `image` to the output folder (and history), honoring hotkey task overrides.
    pub fn save_snapshot_image(
        &mut self,
        image: &RgbaImage,
        copy_clip: bool,
        save_file: bool,
    ) -> Result<HistoryEntry, String> {
        let ov = self.active_hotkey_override.take();
        set_crash_breadcrumb(format!(
            "save_snapshot_image({}x{}, save_file={save_file})",
            image.width(),
            image.height()
        ));
        if copy_clip {
            if let Err(err) = copy_image_to_clipboard(image) {
                log::warn!("copy_image_to_clipboard warning: {err}");
            }
        }
        if !save_file {
            return Ok(HistoryEntry::new(
                PathBuf::from(CLIPBOARD_ONLY_FILE_NAME),
                None,
                MediaKind::Image,
                image.width(),
                image.height(),
                None,
            ));
        }
        let format = ov.as_ref().and_then(|o| o.image_format).unwrap_or(self.settings.image_format);
        let ext = format.extension();
        let (window_title, process_name) = get_foreground_window_meta();
        let fn_ctx = FilenameContext {
            window_title,
            process_name,
            width: image.width(),
            height: image.height(),
        };
        let mut settings_for_path = self.settings.clone();
        if let Some(directory) = ov.as_ref().and_then(|o| o.output_directory.as_ref()) {
            settings_for_path.output_directory.clone_from(directory);
        }
        if let Some(tmpl) = ov
            .as_ref()
            .and_then(|o| o.filename_template.as_ref())
            .filter(|s| !s.trim().is_empty())
        {
            settings_for_path.filename_template = tmpl.clone();
        }
        let requested_path = settings_for_path.generate_output_path_with_context(ext, &fn_ctx)?;
        self.settings.sync_filename_counter();
        let _ = self.settings.save();
        log::info!("Writing screenshot to {}", requested_path.display());
        let output_path = save_image_with_options(
            image,
            &requested_path,
            format,
            self.settings.optimize_png,
            self.settings.auto_jpeg_threshold_kb,
        )?;
        if self.settings.after_capture.copy_file_to_clipboard {
            if let Err(err) = copy_file_to_clipboard(&output_path) {
                self.set_status(err);
            }
        } else if self.settings.after_capture.copy_file_path_to_clipboard {
            let _ = copy_text_to_clipboard(&output_path.to_string_lossy());
        } else if self.settings.after_capture.copy_folder_path_to_clipboard {
            if let Some(folder) = output_path.parent() {
                let _ = copy_text_to_clipboard(&folder.to_string_lossy());
            }
        }
        if self.settings.after_capture.reveal_in_explorer {
            win32_window::reveal_file_in_explorer(&output_path);
        }
        if self.settings.after_capture.save_thumbnail {
            let sibling_thumb = output_path.with_file_name(format!(
                "{}_thumb.png",
                output_path.file_stem().and_then(|s| s.to_str()).unwrap_or("snap")
            ));
            let thumb_img = create_thumbnail_image(image, 480, 300);
            let _ = save_image_to_file(&thumb_img, &sibling_thumb, ImageFormatSetting::Png);
        }
        let thumb_name = format!(
            "{}_thumb.png",
            output_path.file_stem().and_then(|s| s.to_str()).unwrap_or("snap")
        );
        let thumb_path = generate_thumbnail(
            image,
            &AppSettings::thumbnails_directory().join(thumb_name),
            480,
            300,
        )
        .ok();
        let entry = HistoryEntry::new(
            output_path.clone(),
            thumb_path,
            MediaKind::Image,
            image.width(),
            image.height(),
            None,
        );
        let added = self.history.add_entry(entry)?;
        log::info!("Snapshot saved and indexed in history: {}", added.file_name);
        if self.settings.after_capture.print_image {
            win32_window::print_image_file(&added.file_path);
        }
        if self.settings.after_capture.perform_ocr {
            self.run_ocr_on_image(added.file_name.clone(), image.clone());
        }
        let effective_cli = ov
            .as_ref()
            .and_then(|o| o.external_cli_command.as_deref())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                let g = self.settings.after_capture.global_external_cli.trim();
                if g.is_empty() { None } else { Some(g) }
            });
        if let Some(cli) = effective_cli {
            if let Err(err) = run_external_cli_action(cli, &added.file_path) {
                log::warn!("External CLI action error: {err}");
            }
        }
        let should_upload = ov
            .as_ref()
            .and_then(|o| o.auto_upload)
            .unwrap_or(self.settings.after_capture.auto_upload);
        if should_upload {
            let copy_url = ov
                .as_ref()
                .and_then(|o| o.copy_uploaded_url)
                .unwrap_or(self.settings.after_capture.auto_copy_uploaded_url);
            let preferences = UploadPreferences {
                provider: ov.as_ref().and_then(|o| o.upload_provider),
                after_upload: ov
                    .and_then(|o| o.after_upload)
                    .unwrap_or_else(|| self.settings.after_upload.clone()),
                ..UploadPreferences::default()
            };
            self.spawn_upload_job_with_options(added.id.clone(), added.file_path.clone(), copy_url, preferences);
        }
        Ok(added)
    }

    fn should_capture_cursor(&self) -> bool {
        self.active_hotkey_override
            .as_ref()
            .and_then(|o| o.capture_cursor)
            .unwrap_or(self.settings.capture_cursor_in_screenshots)
    }

    // ------------------------------------------------------------------
    // Scrolling capture
    // ------------------------------------------------------------------

    /// Starts a stitched scrolling capture of `rect`.
    pub fn begin_scrolling_capture(&mut self, rect: crate::capture::CaptureRect) {
        if self.scrolling_rx.is_some() || self.scrolling_preview.is_some() {
            self.set_status("Finish the current scrolling capture first");
            return;
        }
        self.toast_data = None;
        if let Some(hwnd) = self.dashboard_hwnd {
            let _ = self.winop_tx.send(WinOp::HideWindow(hwnd));
            self.overlay_hid_dashboard = true;
        }
        self.set_status("Scrolling capture running... (press Esc to stop early)");
        let opts = ScrollingOptions {
            method: self.settings.scroll_method.to_scroll_method(),
            max_frames: self.settings.scroll_max_frames,
            delay_ms: self.settings.scroll_delay_ms,
            horizontal: self.settings.scroll_horizontal,
            top_trim_px: self.settings.scroll_top_trim_px,
            bottom_trim_px: self.settings.scroll_bottom_trim_px,
            right_trim_px: self.settings.scroll_right_trim_px,
            overlap_px: Some(self.settings.scroll_overlap_px).filter(|&px| px > 0),
            start_delay_ms: self.settings.scroll_start_delay_ms,
            scroll_to_start: self.settings.scroll_to_start,
            auto_ignore_bottom_edge: self.settings.scroll_auto_ignore_bottom,
        };
        self.scrolling_rx = Some(capture_scrolling_region_with_options(rect, opts));
    }

    /// Polls scrolling capture progress; returns `true` when state changed.
    pub fn poll_scrolling_capture(&mut self) -> bool {
        let Some(rx) = self.scrolling_rx.take() else { return false };
        let mut completed_img = None;
        let mut failed_msg = None;
        let mut changed = false;
        while let Ok(msg) = rx.try_recv() {
            match msg {
                ScrollingCaptureUpdate::Progress { frames } => {
                    self.set_status(format!("Scrolling capture: {frames} frame(s)... (Esc to finish)"));
                    changed = true;
                }
                ScrollingCaptureUpdate::Completed(img) => completed_img = Some(img),
                ScrollingCaptureUpdate::Failed(err) => failed_msg = Some(err),
            }
        }
        if let Some(img) = completed_img {
            if self.settings.scroll_preview {
                self.scrolling_preview = Some(Arc::new(img));
                self.show_dashboard(DashboardPage::History(crate::history::MediaFilter::All));
                self.set_status("Scrolling capture complete — review and save or discard");
            } else {
                self.save_scrolling_capture(img);
            }
            true
        } else if let Some(err) = failed_msg {
            self.set_status(format!("Scrolling capture failed: {err}"));
            self.restore_dashboard_after_overlay();
            self.show_dashboard(DashboardPage::History(crate::history::MediaFilter::All));
            true
        } else {
            self.scrolling_rx = Some(rx);
            changed
        }
    }

    /// Saves a completed scrolling capture through the normal snapshot pipeline.
    pub fn save_scrolling_capture(&mut self, image: RgbaImage) {
        match self.save_snapshot_image(
            &image,
            self.settings.after_capture.copy_image_to_clipboard,
            self.settings.after_capture.save_image_to_file,
        ) {
            Ok(entry) => {
                self.set_status(format!("Finished scrolling capture {}", entry.file_name));
                self.finish_snapshot_capture(entry, image, self.settings.after_capture.open_in_editor, false);
            }
            Err(err) => {
                self.set_status(format!("Scrolling save failed: {err}"));
                self.show_dashboard(DashboardPage::History(crate::history::MediaFilter::All));
            }
        }
    }

    // ------------------------------------------------------------------
    // Recording
    // ------------------------------------------------------------------

    /// Reports and refuses a new recording while one is running or counting down.
    fn refuse_second_recording(&mut self) -> bool {
        let busy = self.recorder.is_recording() || self.pending_video_countdown.is_some();
        if busy {
            self.set_status("A recording is already in progress");
        }
        busy
    }

    /// Starts a video recording, honoring the configured countdown.
    pub fn begin_video_recording(&mut self, rect: crate::capture::CaptureRect, max_duration_secs: Option<f64>) {
        self.active_hotkey_override = None;
        if self.refuse_second_recording() {
            return;
        }
        let cd = self.settings.video.countdown_secs;
        if cd > 0 && max_duration_secs.is_none() {
            let start_at = Instant::now() + Duration::from_secs(u64::from(cd));
            let even_rect = rect.clamp_to_even();
            log::info!("Video recording of {even_rect:?} starts in {cd}s");
            self.recording_border = Some(RecordingBorderOverlay::start(even_rect, true));
            self.pending_video_countdown = Some(crate::app::PendingVideoCountdown {
                rect: even_rect,
                max_duration_secs,
                start_at,
            });
            self.set_status(format!("Recording starts in {cd}s..."));
            return;
        }
        self.start_video_recording_now(rect, max_duration_secs);
    }

    /// Starts video recording immediately.
    pub fn start_video_recording_now(&mut self, rect: crate::capture::CaptureRect, max_duration_secs: Option<f64>) {
        log::info!(
            "start_video_recording_now: {}x{} at ({},{})",
            rect.width,
            rect.height,
            rect.x,
            rect.y
        );
        set_crash_breadcrumb("start_video_recording");
        match self.recorder.start_video(rect, &self.settings, max_duration_secs) {
            Ok(_) => self.on_recording_started(rect.clamp_to_even(), RecordingMode::Video),
            Err(err) => {
                log::error!("Failed to start video recording: {err}");
                self.recording_border = None;
                self.set_status(format!("Failed to start video recording: {err}"));
                self.restore_dashboard_after_overlay();
                self.show_dashboard(self.dashboard_page.clone());
            }
        }
    }

    /// Starts an animated GIF recording.
    pub fn begin_gif_recording(&mut self, rect: crate::capture::CaptureRect, max_duration_secs: Option<f64>) {
        self.active_hotkey_override = None;
        if self.refuse_second_recording() {
            return;
        }
        log::info!(
            "begin_gif_recording: {}x{} at ({},{})",
            rect.width,
            rect.height,
            rect.x,
            rect.y
        );
        set_crash_breadcrumb("begin_gif_recording");
        match self.recorder.start_gif(rect, &self.settings, max_duration_secs) {
            Ok(_) => self.on_recording_started(rect, RecordingMode::Gif),
            Err(err) => {
                log::error!("Failed to start GIF recording: {err}");
                self.recording_border = None;
                self.set_status(format!("Failed to start GIF recording: {err}"));
                self.restore_dashboard_after_overlay();
                self.show_dashboard(self.dashboard_page.clone());
            }
        }
    }

    /// Starts an audio-only recording.
    pub fn begin_audio_recording(&mut self) {
        log::info!("begin_audio_recording");
        set_crash_breadcrumb("begin_audio_recording");
        self.active_hotkey_override = None;
        if self.refuse_second_recording() {
            return;
        }
        self.recording_border = None;
        match self.recorder.start_audio_only(&self.settings, None) {
            Ok(_) => self.on_recording_started(
                crate::capture::CaptureRect { x: 0, y: 0, width: 0, height: 0 },
                RecordingMode::Audio,
            ),
            Err(err) => {
                log::error!("Failed to start audio recording: {err}");
                self.set_status(format!("Failed to start audio recording: {err}"));
                self.show_dashboard(self.dashboard_page.clone());
            }
        }
    }

    /// Shared bookkeeping once a recording starts.
    pub fn on_recording_started(&mut self, rect: crate::capture::CaptureRect, mode: RecordingMode) {
        if self.settings.play_capture_sound {
            crate::audio::sounds::play_record_start();
        }
        if mode == RecordingMode::Video {
            if let Some(border) = &self.recording_border {
                border.set_countdown(false);
            } else {
                self.recording_border = Some(RecordingBorderOverlay::start(rect, false));
            }
        } else {
            self.recording_border = None;
        }
        if let Some(tray) = &self.tray {
            let label = match mode {
                RecordingMode::Video => "RustyShare — Recording Video",
                RecordingMode::Gif => "RustyShare — Recording Animated GIF",
                RecordingMode::Audio => "RustyShare — Recording Audio Only",
            };
            tray.set_recording(true, label);
        }
        self.toast_data = None;
        self.pending_video_countdown = None;
        self.set_status(match mode {
            RecordingMode::Video => "Recording video...",
            RecordingMode::Gif => "Recording GIF...",
            RecordingMode::Audio => "Recording audio...",
        });
    }

    /// Requests the active recording to stop and save.
    pub fn stop_active_recording(&mut self) {
        if self.pending_video_countdown.is_some() {
            self.cancel_recording_countdown();
            return;
        }
        if self.recorder.request_stop() {
            self.set_status("Saving recording...");
        }
    }

    /// Cancels a pending recording countdown.
    pub fn cancel_recording_countdown(&mut self) {
        if self.pending_video_countdown.take().is_some() {
            self.recording_border = None;
            self.set_status("Recording cancelled");
        }
    }

    /// Handles a finished recording (success or error).
    pub fn on_recording_finished(&mut self, result: Result<CompletedRecording, String>) {
        self.recording_border = None;
        let reply = self.pending_recording_stop_reply.take();
        match result {
            Ok(done) => {
                let entry = self.finalize_completed_recording(done);
                self.set_status(format!("Saved recording: {}", entry.file_name));
                if let Some(reply) = reply {
                    let _ = reply.send(IpcResponse::Ok {
                        message: "Recording stopped and saved".to_string(),
                        output_path: Some(entry.file_path.clone()),
                        entry: Some(entry),
                        is_recording: false,
                        recording_mode: None,
                        elapsed_secs: None,
                    });
                }
            }
            Err(err) => {
                log::error!("Recording failed: {err}");
                if let Some(tray) = &self.tray {
                    tray.set_recording(false, "Ready");
                }
                self.set_status(format!("Recording error: {err}"));
                self.show_dashboard(DashboardPage::History(crate::history::MediaFilter::All));
                if let Some(reply) = reply {
                    let _ = reply.send(IpcResponse::Error { message: err });
                }
            }
        }
    }

    /// Adds a finished recording to the history.
    pub(crate) fn add_recording_to_history(&mut self, done: CompletedRecording) -> HistoryEntry {
        let kind = match done.mode {
            RecordingMode::Video => MediaKind::Video,
            RecordingMode::Gif => MediaKind::Gif,
            RecordingMode::Audio => MediaKind::Audio,
        };
        let entry = HistoryEntry::new(
            done.file_path,
            done.thumbnail_path,
            kind,
            done.width,
            done.height,
            Some(done.duration_secs),
        );
        let _ = self.history.add_entry(entry.clone());
        entry
    }

    /// Adds a completed recording to history and opens it in the viewer.
    pub fn finalize_completed_recording(&mut self, done: CompletedRecording) -> HistoryEntry {
        self.recording_border = None;
        if self.settings.play_capture_sound {
            crate::audio::sounds::play_record_stop();
        }
        if let Some(tray) = &self.tray {
            tray.set_recording(false, "Ready");
        }
        let entry = self.add_recording_to_history(done);
        if self.settings.after_capture.auto_upload {
            self.spawn_upload_job(
                entry.id.clone(),
                entry.file_path.clone(),
                self.settings.after_capture.auto_copy_uploaded_url,
            );
        }
        self.open_media_viewer(entry.clone());
        self.show_dashboard(DashboardPage::Viewer(entry.id.clone()));
        entry
    }

    // ------------------------------------------------------------------
    // Editor, viewer, pins, OCR
    // ------------------------------------------------------------------

    /// Opens an image file in the GPUI annotation editor page.
    pub fn open_image_file_in_editor(&mut self, path: &Path) {
        match image::open(path) {
            Ok(img) => {
                let rgba = img.to_rgba8();
                log::info!(
                    "Opening image in editor: {} ({}x{})",
                    path.display(),
                    rgba.width(),
                    rgba.height()
                );
                self.editor = Some(crate::ui::editor_page::EditorSession::new(
                    rgba,
                    Some(path.to_path_buf()),
                ));
                self.dashboard_page = DashboardPage::Editor;
                self.show_window_requested = true;
            }
            Err(err) => {
                log::error!("Failed to open image in editor {}: {err}", path.display());
                self.set_status(format!("Failed to open image in editor: {err}"));
            }
        }
    }

    /// Opens a capture in the editor, using its pixels when it was never saved to a file.
    pub fn open_capture_in_editor(&mut self, entry: &HistoryEntry, image: &RgbaImage) {
        if entry.is_saved_to_file() && entry.file_path.is_file() {
            self.open_image_file_in_editor(&entry.file_path);
        } else {
            self.open_raw_image_in_editor(image.clone(), None);
        }
    }

    /// Opens raw RGBA pixels in the annotation editor.
    pub fn open_raw_image_in_editor(&mut self, img: RgbaImage, path: Option<PathBuf>) {
        self.editor = Some(crate::ui::editor_page::EditorSession::new(img, path));
        self.dashboard_page = DashboardPage::Editor;
        self.show_window_requested = true;
    }

    /// Trims a video clip in the background and adds the result to History.
    pub fn trim_video_clip(&mut self, source: PathBuf, start_secs: f64, end_secs: f64) {
        let tx = self.bg_job_tx.clone();
        let wake = self.wake_tx.clone();
        let out_res = self.settings.generate_output_path("mp4");
        self.set_status("Trimming MP4 video clip in background...");
        thread::spawn(move || {
            let res = out_res.and_then(|out| {
                crate::recording::trim_mp4_clip(&source, &out, start_secs, end_secs)
            });
            let _ = tx.send(BackgroundJobResult::TrimmedMp4(res));
            let _ = wake.try_send(WakeSignal::BackgroundJob);
        });
    }

    /// Converts a video range into an animated GIF in the background and adds it to History.
    pub fn export_video_clip_to_gif(
        &mut self,
        source: PathBuf,
        start_secs: f64,
        end_secs: f64,
        fps: u32,
        scale: f32,
    ) {
        let tx = self.bg_job_tx.clone();
        let wake = self.wake_tx.clone();
        let out_res = self.settings.generate_output_path("gif");
        self.set_status("Exporting MP4 clip to animated GIF...");
        thread::spawn(move || {
            let res = out_res.and_then(|out| {
                crate::recording::convert_mp4_to_gif(&source, &out, start_secs, end_secs, fps, scale)
            });
            let _ = tx.send(BackgroundJobResult::ExportedGif(res));
            let _ = wake.try_send(WakeSignal::BackgroundJob);
        });
    }

    /// Opens a history entry in the media viewer page.
    pub fn open_media_viewer(&mut self, entry: HistoryEntry) {
        let volume = self.settings.audio_playback_volume;
        self.viewer = Some(crate::ui::viewer_page::ViewerState::open(entry, volume));
    }

    /// Opens the media viewer for a history entry id and switches to the Viewer page.
    pub fn open_viewer_for_id(&mut self, id: &str) {
        if let Some(entry) = self.history.find_by_id(id).cloned() {
            self.open_media_viewer(entry);
            self.dashboard_page = DashboardPage::Viewer(id.to_string());
        }
    }

    /// Pins an image as a floating always-on-top window.
    pub fn pin_image(&mut self, image: RgbaImage, title: String) {
        self.pending_pins.push_back(PinRequest { image, title });
    }

    /// Saves a pinned image to the output directory.
    pub fn pin_image_to_disk(&mut self, image: &RgbaImage) {
        match self.save_snapshot_image(image, false, true) {
            Ok(entry) => self.set_status(format!("Saved pinned image: {}", entry.file_name)),
            Err(err) => self.set_status(format!("Could not save pinned image: {err}")),
        }
    }

    /// Runs Windows OCR on an image in a background thread.
    pub fn run_ocr_on_image(&mut self, name: String, image: RgbaImage) {
        self.ocr_busy = true;
        self.show_ocr_dialog = true;
        self.ocr_source_name = name.clone();
        self.ocr_result = None;
        self.ocr_auto_copy_pending = self.settings.ocr_auto_copy;
        let lang = self.settings.ocr_language.clone();
        let tx = self.bg_job_tx.clone();
        let wake = self.wake_tx.clone();
        self.set_status(format!("Running OCR on {name}..."));
        thread::spawn(move || {
            let result = recognize_rgba_image(&image, lang.as_deref());
            let _ = tx.send(BackgroundJobResult::OcrFinished { name, result });
            let _ = wake.try_send(WakeSignal::BackgroundJob);
        });
    }

    // ------------------------------------------------------------------
    // Uploads
    // ------------------------------------------------------------------

    /// Queues an upload for a history entry using the default after-upload preferences.
    pub fn spawn_upload_job(&mut self, entry_id: String, file_path: PathBuf, copy_url: bool) {
        let preferences = UploadPreferences {
            after_upload: self.settings.after_upload.clone(),
            ..UploadPreferences::default()
        };
        self.spawn_upload_job_with_options(entry_id, file_path, copy_url, preferences);
    }

    /// Queues an upload with explicit provider and after-upload preferences.
    pub(crate) fn spawn_upload_job_with_options(
        &mut self,
        entry_id: String,
        file_path: PathBuf,
        copy_url: bool,
        mut preferences: UploadPreferences,
    ) {
        let kind = UploadContentKind::from_path(&file_path);
        let provider = preferences
            .provider
            .unwrap_or_else(|| resolve_provider_for_kind(&self.settings.uploader, kind));
        preferences.provider = Some(provider);
        let upload = PendingUpload { entry_id, file_path, copy_url, provider, preferences };
        if self.settings.confirm_before_upload && provider != UploaderProvider::None {
            self.pending_uploads.push_back(upload);
            self.show_dashboard(self.dashboard_page.clone());
        } else {
            self.queue_upload(upload);
        }
    }

    /// Spawns the actual upload worker thread for a confirmed upload.
    pub(crate) fn queue_upload(&mut self, upload: PendingUpload) {
        let PendingUpload { entry_id, file_path, copy_url, provider, preferences } = upload;
        let mut up_settings = self.settings.uploader.clone();
        let short_settings = self.settings.url_shortener.clone();
        let shortener_api_key = self.settings.shortener_api_key.clone();
        let shortener_endpoint_url = self.settings.shortener_endpoint_url.clone();
        let tx = self.bg_job_tx.clone();
        let wake = self.wake_tx.clone();
        up_settings.provider = provider;
        up_settings.text_provider = None;
        up_settings.file_provider = None;
        let (queue_id, bytes_sent, cancel_flag) = self.upload_queue.enqueue(
            entry_id.clone(),
            file_path.clone(),
            provider.label(),
            copy_url,
        );
        self.upload_queue.set_preferences(&queue_id, preferences.clone());
        self.set_status(format!(
            "Uploading {} via {}...",
            file_path.file_name().and_then(|n| n.to_str()).unwrap_or("capture"),
            provider.label()
        ));
        thread::spawn(move || {
            if cancel_flag.load(Ordering::Relaxed) {
                let _ = tx.send(BackgroundJobResult::Uploaded {
                    queue_id,
                    entry_id,
                    copy_url,
                    preferences,
                    outcome: Err("Upload cancelled by user".to_string()),
                });
                let _ = wake.try_send(WakeSignal::BackgroundJob);
                return;
            }
            let mut outcome = (|| {
                if let Some(oauth_provider) = OAuthProvider::for_uploader(provider) {
                    let previous_token = up_settings.oauth_access_token(oauth_provider).clone();
                    if let Some(session) = up_settings
                        .oauth_sessions
                        .get(&oauth_provider)
                        .filter(|session| session.access_token == previous_token)
                    {
                        if let Some(session) = session.refresh_if_needed(oauth_provider)? {
                            up_settings
                                .oauth_access_token(oauth_provider)
                                .clone_from(&session.access_token);
                            let _ = tx.send(BackgroundJobResult::OAuthRefreshed {
                                provider: oauth_provider,
                                previous_token,
                                session,
                            });
                            let _ = wake.try_send(WakeSignal::BackgroundJob);
                        }
                    }
                }
                track_upload(UploadTransfer { bytes_sent, cancel: cancel_flag.clone() }, || {
                    upload_file_with_settings(&file_path, &up_settings, &UrlShortenerSettings::default())
                })
            })();
            if let Ok(ref mut res) = outcome {
                if short_settings.provider != UrlShortenerProvider::None
                    && provider != UploaderProvider::PrivateBin
                    && !cancel_flag.load(Ordering::Relaxed)
                {
                    if let Ok(short) = shorten_url_with_credentials(
                        &res.direct_url,
                        &short_settings,
                        &shortener_api_key,
                        &shortener_endpoint_url,
                    ) {
                        res.shortened_url = Some(short.clone());
                        res.final_url = short;
                    }
                }
            }
            let _ = tx.send(BackgroundJobResult::Uploaded {
                queue_id,
                entry_id,
                copy_url,
                preferences,
                outcome,
            });
            let _ = wake.try_send(WakeSignal::BackgroundJob);
        });
    }

    /// Downloads a URL in the background and then ingests it for upload.
    pub fn spawn_upload_url_download(&mut self, url: String) {
        let dest_dir = self.settings.output_directory.clone();
        let tx = self.bg_job_tx.clone();
        let wake = self.wake_tx.clone();
        self.set_status(format!("Downloading {url}..."));
        thread::spawn(move || {
            let result = download_url_to_file(&url, &dest_dir);
            let _ = tx.send(BackgroundJobResult::UrlDownloaded { url, result });
            let _ = wake.try_send(WakeSignal::BackgroundJob);
        });
    }

    /// Launches the OAuth browser sign-in flow for `provider`.
    pub fn launch_oauth_flow(&mut self, provider: OAuthProvider, client_id: String, client_secret: String) {
        let tx = self.bg_job_tx.clone();
        let wake = self.wake_tx.clone();
        self.set_status(format!("Complete {} sign-in in browser...", provider.label()));
        thread::spawn(move || {
            let res = crate::uploader::oauth::browser_sign_in(
                provider,
                &client_id,
                &client_secret,
                win32_window::open_url_in_browser,
            )
            .and_then(|tokens| OAuthSession::from_sign_in(tokens, client_id, client_secret));
            let _ = tx.send(BackgroundJobResult::OAuthCompleted { provider, result: res });
            let _ = wake.try_send(WakeSignal::BackgroundJob);
        });
    }

    pub(crate) fn process_watch_folder_hit(&mut self, hit: WatchFolderHit) {
        let ext = hit
            .file_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let kind = match ext.as_str() {
            "gif" => MediaKind::Gif,
            "mp4" | "webm" | "mkv" | "mov" => MediaKind::Video,
            "wav" | "m4a" => MediaKind::Audio,
            _ => MediaKind::Image,
        };
        let (mut w, mut h) = (0u32, 0u32);
        let mut thumb = None;
        if kind == MediaKind::Image {
            if let Ok(img) = image::open(&hit.file_path) {
                let mut rgba = img.to_rgba8();
                if hit.apply_effects {
                    rgba = apply_effect_preset(&rgba, &self.settings.image_effect_preset);
                    let _ = save_image_to_file(&rgba, &hit.file_path, self.settings.image_format);
                }
                w = rgba.width();
                h = rgba.height();
                let tname = format!("{}_watch_thumb.png", uuid::Uuid::new_v4());
                thumb = generate_thumbnail(&rgba, &AppSettings::thumbnails_directory().join(tname), 480, 300).ok();
            }
        }
        let entry = HistoryEntry::new(hit.file_path.clone(), thumb, kind, w, h, None);
        if let Ok(added) = self.history.add_entry(entry) {
            self.set_status(format!("Watch folder ingested {}", added.file_name));
            if hit.auto_upload {
                self.spawn_upload_job_with_options(
                    added.id,
                    added.file_path,
                    hit.copy_url,
                    UploadPreferences {
                        after_upload: self.settings.after_upload.clone(),
                        move_to_folder: hit.move_to_folder,
                        delete_after_upload: hit.delete_after_upload,
                        ..UploadPreferences::default()
                    },
                );
            } else if let Some(dest_dir) = hit.move_to_folder {
                if std::fs::create_dir_all(&dest_dir).is_ok() {
                    let target = dest_dir.join(&added.file_name);
                    if std::fs::rename(&added.file_path, &target).is_err()
                        && std::fs::copy(&added.file_path, &target).is_ok()
                    {
                        let _ = std::fs::remove_file(&added.file_path);
                    }
                }
            }
        }
    }

    /// Executes a user-defined workflow profile triggered by its hotkey.
    pub fn handle_custom_workflow(&mut self, workflow_id: &str) {
        let Some(wf) = self
            .settings
            .hotkeys
            .custom_workflows
            .iter()
            .find(|w| w.id == workflow_id)
            .cloned()
        else {
            return;
        };
        if !wf.binding.enabled {
            return;
        }
        self.active_hotkey_override = Some(wf.task_override.clone()).filter(|ov| ov.enabled);
        log::info!("Dispatching custom workflow '{}' ({:?})", wf.name, wf.action);
        match wf.action {
            WorkflowActionKind::CaptureRegion => self.schedule_or_open_capture_overlay(Purpose::SnapshotAnnotate),
            WorkflowActionKind::CaptureRegionLight => self.schedule_or_open_capture_overlay(Purpose::SnapshotLight),
            WorkflowActionKind::CaptureFullscreen => self.capture_non_interactive("fullscreen", None, None),
            WorkflowActionKind::CaptureMonitor => {
                let idx = self.settings.capture_monitor_index;
                self.capture_non_interactive("monitor", None, Some(idx));
            }
            WorkflowActionKind::CaptureActiveWindow => self.capture_non_interactive("active_window", None, None),
            WorkflowActionKind::RepeatLastRegion => {
                if let Some(r) = self.last_capture_region {
                    self.capture_non_interactive("region", Some(r), None);
                } else {
                    self.schedule_or_open_capture_overlay(Purpose::SnapshotAnnotate);
                }
            }
            WorkflowActionKind::ScrollingCapture => self.schedule_or_open_capture_overlay(Purpose::PickScrollingRegion),
            WorkflowActionKind::PinRegion => self.open_capture_overlay(Purpose::PinRegion),
            WorkflowActionKind::OcrRegion => self.schedule_or_open_capture_overlay(Purpose::OcrRegion),
            WorkflowActionKind::ColorPicker => self.open_capture_overlay(Purpose::ColorPicker),
            WorkflowActionKind::ScreenRuler => self.open_capture_overlay(Purpose::ScreenRuler),
            WorkflowActionKind::ScanQrRegion => self.open_capture_overlay(Purpose::ScanQrRegion),
            WorkflowActionKind::RecordVideoRegion => self.schedule_or_open_capture_overlay(Purpose::PickVideoRegion),
            WorkflowActionKind::RecordVideoFullscreen => {
                let rect = get_primary_monitor_rect();
                self.begin_video_recording(rect, None);
            }
            WorkflowActionKind::RecordGifRegion => self.schedule_or_open_capture_overlay(Purpose::PickGifRegion),
            WorkflowActionKind::CaptureCustomRegion
            | WorkflowActionKind::RecordVideoCustomRegion
            | WorkflowActionKind::RecordGifCustomRegion => {
                if let Some(rect) = wf.region.intersect(crate::capture::get_virtual_screen_rect()) {
                    match wf.action {
                        WorkflowActionKind::CaptureCustomRegion => self.capture_non_interactive("region", Some(rect), None),
                        WorkflowActionKind::RecordVideoCustomRegion => self.begin_video_recording(rect, None),
                        _ => self.begin_gif_recording(rect, None),
                    }
                } else {
                    self.active_hotkey_override = None;
                    self.set_status("The custom region is outside the desktop");
                }
            }
            WorkflowActionKind::RecordVideoActiveWindow | WorkflowActionKind::RecordGifActiveWindow => {
                let visible_rect = crate::capture::get_active_window_rect().and_then(|rect| {
                    rect.intersect(crate::capture::get_virtual_screen_rect())
                        .ok_or_else(|| "The window is outside the desktop".to_owned())
                });
                match visible_rect {
                    Ok(rect) if wf.action == WorkflowActionKind::RecordVideoActiveWindow => {
                        self.begin_video_recording(rect, None);
                    }
                    Ok(rect) => self.begin_gif_recording(rect, None),
                    Err(err) => {
                        self.active_hotkey_override = None;
                        self.set_status(format!("Could not record the active window: {err}"));
                    }
                }
            }
            WorkflowActionKind::RecordVideoLastRegion | WorkflowActionKind::RecordGifLastRegion => {
                let video = wf.action == WorkflowActionKind::RecordVideoLastRegion;
                match self.last_capture_region.and_then(|r| r.intersect(crate::capture::get_virtual_screen_rect())) {
                    Some(rect) if video => self.begin_video_recording(rect, None),
                    Some(rect) => self.begin_gif_recording(rect, None),
                    None => self.schedule_or_open_capture_overlay(if video {
                        Purpose::PickVideoRegion
                    } else {
                        Purpose::PickGifRegion
                    }),
                }
            }
            WorkflowActionKind::RecordAudio => self.begin_audio_recording(),
            WorkflowActionKind::StopRecording => {
                self.active_hotkey_override = None;
                self.stop_active_recording();
            }
            WorkflowActionKind::TogglePauseRecording => {
                self.active_hotkey_override = None;
                if let Some(paused) = self.recorder.toggle_pause() {
                    self.set_status(if paused { "Recording paused" } else { "Recording resumed" });
                }
            }
            WorkflowActionKind::ToggleAutoCapture => {
                self.active_hotkey_override = None;
                if self.auto_capture_region.is_some() {
                    self.auto_capture_region = None;
                    self.auto_capture_next_at = None;
                    self.set_status("Stopped Auto Capture");
                } else {
                    self.auto_capture_region = Some(get_primary_monitor_rect());
                    self.auto_capture_next_at = Some(Instant::now());
                    self.auto_capture_count = 0;
                    self.set_status("Started fullscreen Auto Capture");
                }
            }
            WorkflowActionKind::UploadFile => {
                self.active_hotkey_override = None;
                self.prompt_and_upload_file();
            }
            WorkflowActionKind::UploadClipboard => {
                self.active_hotkey_override = None;
                self.upload_clipboard_content();
            }
            WorkflowActionKind::UploadText | WorkflowActionKind::UploadFromUrl => {
                self.active_hotkey_override = None;
                if wf.action == WorkflowActionKind::UploadText {
                    self.upload_text_modal = Some(String::new());
                    self.begin_edit("modal.upload_text", "", "Paste or type the text to upload...", false);
                } else {
                    self.upload_url_modal = Some(String::new());
                    self.begin_edit("modal.upload_url", "", "https://example.com/file.png", false);
                }
                self.show_dashboard(self.dashboard_page.clone());
            }
            WorkflowActionKind::OpenUploadQueue => {
                self.active_hotkey_override = None;
                self.tools_tab = crate::app::ToolsTab::UploadQueue;
                self.show_dashboard(DashboardPage::Tools);
            }
            WorkflowActionKind::StopUploads => {
                self.active_hotkey_override = None;
                let count = self.upload_queue.cancel_all() + self.pending_uploads.len();
                self.pending_uploads.clear();
                self.set_status(format!("Stopped {count} upload(s)"));
            }
            WorkflowActionKind::ShortenClipboardUrl => {
                self.active_hotkey_override = None;
                self.shorten_clipboard_url();
            }
            WorkflowActionKind::OpenHistory => {
                self.active_hotkey_override = None;
                self.show_dashboard(DashboardPage::History(crate::history::MediaFilter::All));
            }
            WorkflowActionKind::OpenPhotoEditor | WorkflowActionKind::OpenBackgroundRemover => {
                self.active_hotkey_override = None;
                self.tools_tab = if wf.action == WorkflowActionKind::OpenPhotoEditor {
                    crate::app::ToolsTab::PhotoEditor
                } else {
                    crate::app::ToolsTab::BackgroundRemover
                };
                self.show_dashboard(DashboardPage::Tools);
            }
            WorkflowActionKind::OpenLastInEditor => {
                self.active_hotkey_override = None;
                if let Some(latest) = self.history.latest_image().cloned() {
                    self.open_image_file_in_editor(&latest.file_path);
                }
            }
        }
    }

    /// Dispatches the action configured for a tray mouse click.
    pub fn dispatch_tray_click_action(&mut self, action: TrayClickAction) {
        match action {
            TrayClickAction::OpenDashboard => self.show_dashboard(self.dashboard_page.clone()),
            TrayClickAction::CaptureRegion => self.open_capture_overlay(Purpose::SnapshotAnnotate),
            TrayClickAction::CaptureRegionLight => self.open_capture_overlay(Purpose::SnapshotLight),
            TrayClickAction::CaptureFullscreen => self.capture_non_interactive("fullscreen", None, None),
            TrayClickAction::CaptureActiveWindow => self.capture_non_interactive("active_window", None, None),
            TrayClickAction::ScrollingCapture => self.open_capture_overlay(Purpose::PickScrollingRegion),
            TrayClickAction::OcrRegion => self.open_capture_overlay(Purpose::OcrRegion),
            TrayClickAction::ColorPicker => self.open_capture_overlay(Purpose::ColorPicker),
            TrayClickAction::RecordVideoRegion => self.open_capture_overlay(Purpose::PickVideoRegion),
            TrayClickAction::RecordGifRegion => self.open_capture_overlay(Purpose::PickGifRegion),
            TrayClickAction::UploadClipboard => self.upload_clipboard_content(),
            TrayClickAction::UploadFile => self.prompt_and_upload_file(),
            TrayClickAction::None => {}
        }
    }

    /// Adds an external file to history and optionally queues it for upload.
    pub fn ingest_external_file(&mut self, path: &Path, auto_upload: bool) -> Result<HistoryEntry, String> {
        if !path.exists() {
            return Err(format!("File not found: {}", path.display()));
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let kind = match ext.as_str() {
            "gif" => MediaKind::Gif,
            "mp4" | "webm" | "mkv" | "mov" => MediaKind::Video,
            "wav" | "m4a" | "mp3" | "ogg" => MediaKind::Audio,
            _ => MediaKind::Image,
        };
        let (mut w, mut h) = (0u32, 0u32);
        let mut thumb = None;
        if kind == MediaKind::Image {
            if let Ok(img) = image::open(path) {
                let rgba = img.to_rgba8();
                w = rgba.width();
                h = rgba.height();
                let tname = format!("{}_thumb.png", uuid::Uuid::new_v4());
                thumb = generate_thumbnail(&rgba, &AppSettings::thumbnails_directory().join(tname), 480, 300).ok();
            }
        }
        let entry = HistoryEntry::new(path.to_path_buf(), thumb, kind, w, h, None);
        let added = self.history.add_entry(entry)?;
        if auto_upload {
            self.spawn_upload_job(
                added.id.clone(),
                added.file_path.clone(),
                self.settings.after_capture.auto_copy_uploaded_url,
            );
        }
        Ok(added)
    }

    /// Opens a file picker and uploads the chosen file.
    pub fn prompt_and_upload_file(&mut self) {
        self.prompt_upload_path(false);
    }

    fn prompt_upload_path(&self, is_folder: bool) {
        let tx = self.bg_job_tx.clone();
        let wake = self.wake_tx.clone();
        crate::ui::file_dialog::choose_on_thread(
            rfd::FileDialog::new(),
            move |dialog| if is_folder { dialog.pick_folder() } else { dialog.pick_file() },
            move |path| {
                let _ = tx.send(BackgroundJobResult::UploadPathChosen { path, is_folder });
                let _ = wake.try_send(WakeSignal::BackgroundJob);
            },
        );
    }

    /// Archives a chosen folder to ZIP and uploads the archive.
    pub fn prompt_and_upload_folder(&mut self) {
        self.prompt_upload_path(true);
    }

    fn archive_and_upload_folder(&mut self, folder: PathBuf) {
        let Ok(output) = self.settings.generate_output_path("zip") else {
            self.set_status("Could not create an output path for the folder archive");
            return;
        };
        let tx = self.bg_job_tx.clone();
        let wake = self.wake_tx.clone();
        self.set_status("Preparing folder archive…");
        thread::spawn(move || {
            use std::os::windows::process::CommandExt;
            let archive_name = format!(".rustyshare-{}.zip", uuid::Uuid::new_v4());
            let temporary = output.with_file_name(&archive_name);
            let result = (|| {
                let archived = std::process::Command::new("tar.exe")
                    .args(["-a", "-cf"])
                    .arg(&temporary)
                    .arg("--exclude")
                    .arg(&archive_name)
                    .args(["-C"])
                    .arg(&folder)
                    .args(["--", "."])
                    .creation_flags(0x08000000)
                    .output()
                    .map_err(|err| err.to_string())?;
                if !archived.status.success() {
                    return Err(String::from_utf8_lossy(&archived.stderr).trim().to_owned());
                }
                std::fs::rename(&temporary, &output).map_err(|err| err.to_string())?;
                Ok(output)
            })();
            let _ = std::fs::remove_file(&temporary);
            let _ = tx.send(BackgroundJobResult::FolderArchived(result));
            let _ = wake.try_send(WakeSignal::BackgroundJob);
        });
    }

    /// Uploads clipboard image or text.
    pub fn upload_clipboard_content(&mut self) {
        if let Ok(img) = read_image_from_clipboard() {
            match self.save_snapshot_image(&img, false, true) {
                Ok(entry) => {
                    self.spawn_upload_job(
                        entry.id,
                        entry.file_path,
                        self.settings.after_capture.auto_copy_uploaded_url,
                    );
                }
                Err(err) => self.set_status(format!("Clipboard upload failed: {err}")),
            }
            return;
        }
        match read_text_from_clipboard() {
            Ok(text) if !text.trim().is_empty() => self.upload_raw_text(&text),
            Ok(_) => self.set_status("Clipboard text is empty"),
            Err(err) => self.set_status(format!("Clipboard empty: {err}")),
        }
    }

    /// Shortens the HTTP(S) URL currently in the clipboard.
    pub fn shorten_clipboard_url(&mut self) {
        let url = read_text_from_clipboard()
            .ok()
            .and_then(|text| url::Url::parse(text.trim()).ok())
            .filter(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some());
        let Some(url) = url else {
            self.set_status("The clipboard does not contain an HTTP or HTTPS URL");
            return;
        };
        if url.fragment().is_some() {
            self.set_status("URL fragments stay local. Remove the fragment to shorten the link.");
            return;
        }
        let settings = self.settings.url_shortener.clone();
        if settings.provider == UrlShortenerProvider::None {
            self.set_status("Configure a URL shortener in Settings first");
            return;
        }
        let api_key = self.settings.shortener_api_key.clone();
        let endpoint = self.settings.shortener_endpoint_url.clone();
        let tx = self.bg_job_tx.clone();
        let wake = self.wake_tx.clone();
        thread::spawn(move || {
            let result = shorten_url_with_credentials(url.as_str(), &settings, &api_key, &endpoint);
            let _ = tx.send(BackgroundJobResult::ShortenedClipboardUrl(result));
            let _ = wake.try_send(WakeSignal::BackgroundJob);
        });
    }

    /// Writes text to a temporary `.txt` capture and uploads it.
    pub fn upload_raw_text(&mut self, text: &str) {
        let out_path = match self.settings.generate_output_path("txt") {
            Ok(p) => p,
            Err(err) => {
                self.set_status(format!("Failed to create text upload path: {err}"));
                return;
            }
        };
        if let Some(parent) = out_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Err(err) = std::fs::write(&out_path, text.as_bytes()) {
            self.set_status(format!("Failed to write text file: {err}"));
            return;
        }
        match self.ingest_external_file(&out_path, true) {
            Ok(entry) => self.set_status(format!("Uploading {}", entry.file_name)),
            Err(err) => self.set_status(format!("Text upload failed: {err}")),
        }
    }

    /// Requests remote deletion of an uploaded entry.
    pub fn delete_remote_entry(&mut self, id: &str) {
        let Some(entry) = self.history.find_by_id(id).cloned() else { return };
        let Some(del_url) = entry.deletion_url.clone() else {
            self.set_status("No remote deletion URL is stored for this item");
            return;
        };
        let tx = self.bg_job_tx.clone();
        let wake = self.wake_tx.clone();
        let fname = entry.file_name.clone();
        let extra_destinations = self.settings.uploader.extra_destinations.clone();
        self.set_status(format!("Requesting remote delete for {fname}..."));
        thread::spawn(move || {
            let res = crate::uploader::privatebin::delete_if_paste_url(&del_url, &extra_destinations)
                .unwrap_or_else(|| delete_remote_url(&del_url))
                .map(|()| format!("Remote upload deleted for {fname}"));
            let _ = tx.send(BackgroundJobResult::RemoteDeleted(res));
            let _ = wake.try_send(WakeSignal::BackgroundJob);
        });
    }

    /// Processes background job completions other than OCR.
    pub(crate) fn process_bg_job_actions(&mut self, job: BackgroundJobResult) {
        match job {
            BackgroundJobResult::Uploaded { queue_id, entry_id, copy_url, preferences, outcome } => {
                match outcome {
                    Ok(res) => {
                        self.upload_queue.mark_completed(
                            &queue_id,
                            res.final_url.clone(),
                            res.deletion_url.clone(),
                        );
                        if self.settings.play_capture_sound {
                            crate::audio::sounds::play_upload_done_with(
                                self.settings.custom_upload_sound_wav.as_deref(),
                            );
                        }
                        let _ = self.history.set_uploaded_result(
                            &entry_id,
                            res.final_url.clone(),
                            res.deletion_url.clone(),
                        );
                        if let Some(v) = self.viewer.as_mut() {
                            if v.entry.id == entry_id {
                                v.entry.uploaded_url = Some(res.final_url.clone());
                                v.entry.deletion_url = res.deletion_url.clone();
                            }
                        }
                        let (file_name, local_path) = self
                            .history
                            .find_by_id(&entry_id)
                            .map(|e| (e.file_name.clone(), Some(e.file_path.clone())))
                            .unwrap_or_else(|| ("capture".to_string(), None));
                        if copy_url {
                            let formatted = format_uploaded_url(
                                &res.final_url,
                                &file_name,
                                preferences.after_upload.copy_url_format,
                            );
                            let _ = copy_text_to_clipboard(&formatted);
                            self.set_status(format!(
                                "Uploaded via {} (copied {}): {}",
                                res.provider_name,
                                preferences.after_upload.copy_url_format.label(),
                                res.final_url
                            ));
                        } else {
                            self.set_status(format!("Uploaded via {}: {}", res.provider_name, res.final_url));
                        }
                        if preferences.after_upload.open_url_in_browser {
                            win32_window::open_url_in_browser(&res.final_url);
                        }
                        if preferences.after_upload.show_qr_after_upload {
                            self.show_qr_for_text(res.final_url.clone());
                            self.show_dashboard(DashboardPage::Tools);
                        }
                        if preferences.after_upload.show_result {
                            self.upload_results.push_back((file_name.clone(), res.final_url));
                            self.show_dashboard(self.dashboard_page.clone());
                        }
                        if let Some(dest_dir) = preferences.move_to_folder {
                            if let Some(ref src_p) = local_path {
                                if src_p.exists() && std::fs::create_dir_all(&dest_dir).is_ok() {
                                    let target = dest_dir.join(&file_name);
                                    if std::fs::rename(src_p, &target).is_err()
                                        && std::fs::copy(src_p, &target).is_ok()
                                    {
                                        let _ = std::fs::remove_file(src_p);
                                    }
                                }
                            }
                        } else if preferences.after_upload.delete_local_after_upload
                            || preferences.delete_after_upload
                        {
                            if let Some(p) = local_path {
                                if p.exists() {
                                    let _ = std::fs::remove_file(&p);
                                }
                            }
                        }
                    }
                    Err(err) => {
                        self.upload_queue.mark_failed(&queue_id, err.clone());
                        if err == "Upload cancelled by user" {
                            self.set_status("Upload cancelled");
                            return;
                        }
                        if self.settings.play_capture_sound {
                            crate::audio::sounds::play_error_with(
                                self.settings.custom_error_sound_wav.as_deref(),
                            );
                        }
                        self.set_status(format!("Upload failed: {err}"));
                    }
                }
            }
            BackgroundJobResult::UrlDownloaded { url, result } => match result {
                Ok(path) => match self.ingest_external_file(&path, true) {
                    Ok(entry) => self.set_status(format!(
                        "Downloaded & queued upload from {url}: {}",
                        entry.file_name
                    )),
                    Err(err) => self.set_status(format!("Downloaded ingest error: {err}")),
                },
                Err(err) => self.set_status(format!("Download from URL failed: {err}")),
            },
            BackgroundJobResult::OAuthCompleted { provider, result } => match result {
                Ok(session) => {
                    self.settings
                        .uploader
                        .oauth_access_token(provider)
                        .clone_from(&session.access_token);
                    self.settings.uploader.oauth_sessions.insert(provider, session);
                    self.persist_settings();
                    self.oauth_modal = None;
                    self.set_status(format!("Connected {} OAuth account", provider.label()));
                }
                Err(err) => self.set_status(format!("{} OAuth failed: {err}", provider.label())),
            },
            BackgroundJobResult::OAuthRefreshed { provider, previous_token, session } => {
                let token = self.settings.uploader.oauth_access_token(provider);
                if *token == previous_token {
                    token.clone_from(&session.access_token);
                    self.settings.uploader.oauth_sessions.insert(provider, session);
                    self.persist_settings();
                }
            }
            BackgroundJobResult::UpdateChecked(res) => match res {
                Ok(info) => {
                    if info.is_newer {
                        self.set_status(format!(
                            "Update available: v{} (current v{})",
                            info.latest_version, info.current_version
                        ));
                        self.available_update = Some(info);
                    } else {
                        self.set_status(format!("RustyShare v{} is up to date", info.current_version));
                    }
                }
                Err(err) => self.set_status(format!("Update check failed: {err}")),
            },
            BackgroundJobResult::FfmpegInstalled(result) => {
                self.ffmpeg_installing = false;
                match result {
                    Ok(path) => {
                        self.settings.video.ffmpeg_custom_path = path.to_string_lossy().into_owned();
                        self.persist_settings();
                        self.set_status("FFmpeg installed and configured");
                    }
                    Err(err) => self.set_status(format!("FFmpeg setup failed: {err}")),
                }
            }
            BackgroundJobResult::UpdateDownloaded(result) => {
                self.update_downloading = false;
                match result {
                    Ok(path) => {
                        self.downloaded_update = Some(path);
                        self.set_status("Update ready to install");
                    }
                    Err(err) => self.set_status(format!("Update download failed: {err}")),
                }
            }
            BackgroundJobResult::RemoteDeleted(res) => match res {
                Ok(msg) => self.set_status(msg),
                Err(err) => self.set_status(format!("Remote delete failed: {err}")),
            },
            BackgroundJobResult::TrimmedMp4(Ok(res)) => {
                let entry = HistoryEntry::new(
                    res.file_path.clone(),
                    None,
                    MediaKind::Video,
                    res.width,
                    res.height,
                    Some(res.duration_secs),
                );
                let _ = self.history.add_entry(entry.clone());
                self.open_media_viewer(entry.clone());
                self.show_dashboard(DashboardPage::Viewer(entry.id));
                self.set_status(format!("Exported trimmed MP4: {}", entry.file_name));
            }
            BackgroundJobResult::TrimmedMp4(Err(err)) => self.set_status(format!("Video trim failed: {err}")),
            BackgroundJobResult::ExportedGif(Ok(res)) => {
                let entry = HistoryEntry::new(
                    res.file_path.clone(),
                    None,
                    MediaKind::Gif,
                    res.width,
                    res.height,
                    Some(res.duration_secs),
                );
                let _ = self.history.add_entry(entry.clone());
                self.open_media_viewer(entry.clone());
                self.show_dashboard(DashboardPage::Viewer(entry.id));
                self.set_status(format!("Exported GIF: {}", entry.file_name));
            }
            BackgroundJobResult::ExportedGif(Err(err)) => self.set_status(format!("GIF export failed: {err}")),
            BackgroundJobResult::ShortenedClipboardUrl(result) => {
                match result.and_then(|url| copy_text_to_clipboard(&url)) {
                    Ok(()) => self.set_status("Copied shortened URL"),
                    Err(err) => self.set_status(format!("Could not shorten clipboard URL: {err}")),
                }
            }
            BackgroundJobResult::UploadPathChosen { path, is_folder: true } => self.archive_and_upload_folder(path),
            BackgroundJobResult::UploadPathChosen { path, is_folder: false } => match self.ingest_external_file(&path, true) {
                Ok(entry) => self.set_status(format!("Uploading {}", entry.file_name)),
                Err(err) => self.set_status(format!("Upload failed: {err}")),
            },
            BackgroundJobResult::FolderArchived(result) => {
                match result.and_then(|path| self.ingest_external_file(&path, true)) {
                    Ok(entry) => self.set_status(format!("Queued {}", entry.file_name)),
                    Err(err) => self.set_status(format!("Folder upload failed: {err}")),
                }
            }
            BackgroundJobResult::OcrFinished { .. } => {}
        }
    }

    // ------------------------------------------------------------------
    // Updates & FFmpeg
    // ------------------------------------------------------------------

    /// Checks GitHub for a newer release in the background.
    pub fn check_for_updates(&mut self) {
        self.set_status("Checking GitHub for updates...");
        let tx = self.bg_job_tx.clone();
        let wake = self.wake_tx.clone();
        thread::spawn(move || {
            let res = crate::tools::check_github_latest_release("fmoghaddampoor/RustyShare");
            let _ = tx.send(BackgroundJobResult::UpdateChecked(res));
            let _ = wake.try_send(WakeSignal::BackgroundJob);
        });
    }

    /// Downloads the available update installer in the background.
    pub fn download_update(&mut self) {
        let Some(info) = self.available_update.clone() else {
            self.set_status("Check for updates first");
            return;
        };
        if self.update_downloading {
            return;
        }
        self.update_downloading = true;
        self.set_status("Downloading update...");
        let tx = self.bg_job_tx.clone();
        let wake = self.wake_tx.clone();
        thread::spawn(move || {
            let result = crate::tools::updater::download_verified_installer(&info);
            let _ = tx.send(BackgroundJobResult::UpdateDownloaded(result));
            let _ = wake.try_send(WakeSignal::BackgroundJob);
        });
    }

    /// Launches a downloaded update installer.
    pub fn install_downloaded_update(&mut self) {
        let Some(path) = self.downloaded_update.clone() else { return };
        match crate::tools::updater::launch_installer(&path) {
            Ok(()) => self.set_status("Update installer launched"),
            Err(err) => self.set_status(format!("Could not launch update installer: {err}")),
        }
    }

    /// Downloads and configures a local FFmpeg build.
    pub fn install_ffmpeg(&mut self) {
        if self.ffmpeg_installing {
            return;
        }
        self.ffmpeg_installing = true;
        self.set_status("Installing FFmpeg...");
        let tx = self.bg_job_tx.clone();
        let wake = self.wake_tx.clone();
        let root = AppSettings::config_directory().join("tools");
        thread::spawn(move || {
            let result = crate::tools::ffmpeg_setup::install_ffmpeg(&root);
            let _ = tx.send(BackgroundJobResult::FfmpegInstalled(result));
            let _ = wake.try_send(WakeSignal::BackgroundJob);
        });
    }

    // ------------------------------------------------------------------
    // Media helpers used by tools / editor / history
    // ------------------------------------------------------------------

    /// Sets the color tool RGB and records it in recent history.
    pub fn set_tools_color_hex(&mut self, hex: &str) {
        let clean = hex.trim().trim_start_matches('#');
        if clean.len() == 6 {
            if let (Ok(r), Ok(g), Ok(b)) = (
                u8::from_str_radix(&clean[0..2], 16),
                u8::from_str_radix(&clean[2..4], 16),
                u8::from_str_radix(&clean[4..6], 16),
            ) {
                self.tools_color_rgb = [r, g, b];
                if !self.tools_color_history.contains(&self.tools_color_rgb) {
                    self.tools_color_history.insert(0, self.tools_color_rgb);
                    self.tools_color_history.truncate(12);
                }
            }
        }
    }

    /// Fills the QR generator input with `text` and activates the QR tab.
    pub fn show_qr_for_text(&mut self, text: String) {
        self.tools_qr_text = text;
        self.tools_tab = crate::app::ToolsTab::QrCode;
    }

    /// Opens an image inside the Tools Photo Editor tab.
    pub fn open_in_photo_editor(&mut self, image: RgbaImage, name: String) {
        self.tools_photo_source = Some((name, image.clone()));
        self.tools_photo_preview = Some(image);
        self.tools_photo_brightness = 0;
        self.tools_photo_contrast = 1.0;
        self.tools_photo_blur = 0.0;
        self.tools_photo_grayscale = false;
        self.tools_photo_sepia = false;
        self.tools_photo_invert = false;
        self.tools_tab = crate::app::ToolsTab::PhotoEditor;
    }

    /// Applies the Photo Editor adjustment stack to the source image.
    pub fn refresh_photo_editor_preview(&mut self) {
        let Some((_, src)) = &self.tools_photo_source else {
            self.tools_photo_preview = None;
            return;
        };
        let mut layers: Vec<ImageEffectLayer> = Vec::new();
        if self.tools_photo_grayscale {
            layers.push(ImageEffectLayer::Grayscale);
        }
        if self.tools_photo_invert {
            layers.push(ImageEffectLayer::Invert);
        }
        if self.tools_photo_sepia {
            layers.push(ImageEffectLayer::Sepia);
        }
        if self.tools_photo_brightness != 0 || (self.tools_photo_contrast - 1.0).abs() > 0.01 {
            layers.push(ImageEffectLayer::BrightnessContrast {
                brightness: self.tools_photo_brightness,
                contrast: self.tools_photo_contrast,
            });
        }
        if self.tools_photo_blur > 0.05 {
            layers.push(ImageEffectLayer::Blur { sigma: self.tools_photo_blur });
        }
        let mut out = src.clone();
        for layer in &layers {
            out = apply_effect_layer(&out, layer);
        }
        self.tools_photo_preview = Some(out);
    }

    /// Applies the Background Remover tolerance to the source image.
    pub fn refresh_background_remover_preview(&mut self) {
        let Some((_, src)) = &self.tools_background_image else {
            self.tools_background_preview = None;
            return;
        };
        let out = apply_effect_layer(
            src,
            &ImageEffectLayer::RemoveBackground { tolerance: self.tools_background_tolerance },
        );
        self.tools_background_preview = Some(out);
    }

    /// Combines the queued images into one and stores it as the tools preview.
    pub fn combine_tool_images(&mut self, vertical: bool, spacing: u32) -> Result<(), String> {
        let imgs: Vec<RgbaImage> = self.tools_combine_images.iter().map(|(_, i)| i.clone()).collect();
        if imgs.is_empty() {
            return Err("Add at least one image to combine".to_string());
        }
        let dir = if vertical { CombineDirection::Vertical } else { CombineDirection::Horizontal };
        let combined = combine_images(&imgs, dir, spacing, [24, 26, 32, 255])?;
        self.tools_preview_name = "combined.png".to_string();
        self.tools_preview_image = Some(combined);
        Ok(())
    }

    /// Saves a tool-produced image to the output folder and history.
    pub fn save_tool_image(&mut self, image: RgbaImage, copy_clip: bool) -> Result<HistoryEntry, String> {
        let entry = self.save_snapshot_image(&image, copy_clip, true)?;
        self.set_status(format!("Saved {}", entry.file_name));
        Ok(entry)
    }

    /// Applies an inline edit value to the matching settings or tool field.
    pub fn apply_inline_edit_to_state(&mut self, key: &str, text: &str) {
        let value = text.to_string();
        match key {
            "output_directory" => self.settings.output_directory = PathBuf::from(text),
            "filename_template" => self.settings.filename_template = value,
            "subfolder_template" => self.settings.subfolder_template = value,
            "ocr_service_url" => self.settings.ocr_service_url = value,
            "ocr_language" => {
                let trimmed = text.trim();
                self.settings.ocr_language = if trimmed.is_empty() { None } else { Some(trimmed.to_string()) };
            }
            "after_capture.watermark_text" => self.settings.after_capture.watermark_text = value,
            "after_capture.global_external_cli" => self.settings.after_capture.global_external_cli = value,
            "video.desktop_audio_device" => {
                let trimmed = text.trim();
                self.settings.video.desktop_audio_device = if trimmed.is_empty() { None } else { Some(trimmed.to_string()) };
            }
            "video.microphone_device" => {
                let trimmed = text.trim();
                self.settings.video.microphone_device = if trimmed.is_empty() { None } else { Some(trimmed.to_string()) };
            }
            "video.ffmpeg_preset" => self.settings.video.ffmpeg_preset = value,
            "video.ffmpeg_custom_path" => self.settings.video.ffmpeg_custom_path = value,
            "video.ffmpeg_custom_args" => self.settings.video.ffmpeg_custom_args = value,
            "uploader.oauth_token_field" => match self.settings.uploader.provider {
                UploaderProvider::Dropbox => self.settings.uploader.dropbox_access_token = value,
                UploaderProvider::OneDrive => self.settings.uploader.onedrive_access_token = value,
                UploaderProvider::GoogleDrive => self.settings.uploader.gdrive_access_token = value,
                _ => {}
            },
            "browser_extension_id" => self.settings.browser_extension_id = value,
            "mcp_port" => {
                if let Ok(port) = text.trim().parse::<u16>() {
                    self.settings.mcp_ipc_port = port;
                }
            }
            "uploader.imgur_client_id" => self.settings.uploader.imgur_client_id = value,
            "uploader.imgur_bearer_token" => self.settings.uploader.imgur_bearer_token = value,
            "uploader.s3_endpoint_url" => self.settings.uploader.s3_endpoint_url = value,
            "uploader.s3_bucket" => self.settings.uploader.s3_bucket = value,
            "uploader.s3_region" => self.settings.uploader.s3_region = value,
            "uploader.s3_access_key" => self.settings.uploader.s3_access_key = value,
            "uploader.s3_secret_key" => self.settings.uploader.s3_secret_key = value,
            "uploader.s3_key_prefix" => self.settings.uploader.s3_key_prefix = value,
            "uploader.s3_public_base_url" => self.settings.uploader.s3_public_base_url = value,
            "uploader.ftp_host" => self.settings.uploader.ftp_host = value,
            "uploader.ftp_port" => {
                if let Ok(port) = text.trim().parse::<u16>() {
                    self.settings.uploader.ftp_port = port;
                }
            }
            "uploader.ftp_username" => self.settings.uploader.ftp_username = value,
            "uploader.ftp_password" => self.settings.uploader.ftp_password = value,
            "uploader.ftp_remote_dir" => self.settings.uploader.ftp_remote_dir = value,
            "uploader.ftp_public_base_url" => self.settings.uploader.ftp_public_base_url = value,
            "uploader.nextcloud_url" => self.settings.uploader.nextcloud_url = value,
            "uploader.nextcloud_username" => self.settings.uploader.nextcloud_username = value,
            "uploader.nextcloud_password" => self.settings.uploader.nextcloud_password = value,
            "uploader.nextcloud_folder" => self.settings.uploader.nextcloud_folder = value,
            "uploader.box_access_token" => self.settings.uploader.box_access_token = value,
            "uploader.box_folder_id" => self.settings.uploader.box_folder_id = value,
            "uploader.dropbox_access_token" => self.settings.uploader.dropbox_access_token = value,
            "uploader.dropbox_folder" => self.settings.uploader.dropbox_folder = value,
            "uploader.onedrive_access_token" => self.settings.uploader.onedrive_access_token = value,
            "uploader.onedrive_folder" => self.settings.uploader.onedrive_folder = value,
            "uploader.gdrive_access_token" => self.settings.uploader.gdrive_access_token = value,
            "uploader.gdrive_folder_id" => self.settings.uploader.gdrive_folder_id = value,
            "uploader.github_gist_token" => self.settings.uploader.github_gist_token = value,
            "uploader.pastebin_api_dev_key" => self.settings.uploader.pastebin_api_dev_key = value,
            "uploader.pastebin_expire" => self.settings.uploader.pastebin_expire = value,
            "uploader.discord_webhook_url" => self.settings.uploader.discord_webhook_url = value,
            "uploader.b2_key_id" => self.settings.uploader.b2_key_id = value,
            "uploader.b2_app_key" => self.settings.uploader.b2_app_key = value,
            "uploader.b2_bucket_id" => self.settings.uploader.b2_bucket_id = value,
            "uploader.b2_bucket_name" => self.settings.uploader.b2_bucket_name = value,
            "uploader.azure_sas_url" => self.settings.uploader.azure_sas_url = value,
            "uploader.chevereto_url" => self.settings.uploader.chevereto_url = value,
            "uploader.chevereto_api_key" => self.settings.uploader.chevereto_api_key = value,
            "uploader.smtp_host" => self.settings.uploader.smtp_host = value,
            "uploader.smtp_port" => {
                if let Ok(port) = text.trim().parse::<u16>() {
                    self.settings.uploader.smtp_port = port;
                }
            }
            "uploader.smtp_user" => self.settings.uploader.smtp_user = value,
            "uploader.smtp_pass" => self.settings.uploader.smtp_pass = value,
            "uploader.smtp_to" => self.settings.uploader.smtp_to = value,
            "uploader.custom_url" => self.settings.uploader.custom_url = value,
            "uploader.custom_method" => self.settings.uploader.custom_method = value,
            "uploader.custom_headers" => self.settings.uploader.custom_headers = value,
            "uploader.custom_form_field" => self.settings.uploader.custom_form_field = value,
            "uploader.custom_json_path" => self.settings.uploader.custom_json_path = value,
            "uploader.custom_url_prefix" => self.settings.uploader.custom_url_prefix = value,
            "shortener.api_key" => self.settings.shortener_api_key = value,
            "shortener.endpoint" => self.settings.shortener_endpoint_url = value,
            "shortener.custom_template" => self.settings.url_shortener.custom_url_template = value,
            "shortener.custom_json_path" => self.settings.url_shortener.custom_json_path = value,
            "tools.qr_text" => self.tools_qr_text = value,
            "tools.color_hex" => self.set_tools_color_hex(text),
            "tools.hash_compare" => {}
            "tools.code_text" => self.tools_code_text = text.to_string(),
            "tools.code_title" => self.tools_code_title = value,
            _ => {
                let workflow_id = key.strip_prefix("wf.").and_then(|rest| rest.strip_suffix(".name"));
                let workflows = &mut self.settings.hotkeys.custom_workflows;
                if let Some(workflow) = workflows.iter_mut().find(|workflow| Some(workflow.id.as_str()) == workflow_id) {
                    workflow.name = value;
                }
            }
        }
        if !key.starts_with("tools.") && !key.starts_with("editor.") {
            self.settings_save_pending = true;
        }
    }
    /// Commits the active inline edit (Enter pressed) and performs any follow-up action.
    pub fn submit_inline_edit(&mut self) {
        let Some(edit) = self.inline_edit.clone() else { return };
        let key = edit.key.clone();
        if key == "modal.upload_text" {
            let text = self.upload_text_modal.take().unwrap_or_default();
            self.cancel_edit();
            if !text.trim().is_empty() {
                self.upload_raw_text(&text);
            }
            return;
        }
        if key == "modal.upload_url" {
            let url = self.upload_url_modal.take().unwrap_or_default();
            self.cancel_edit();
            if !url.trim().is_empty() {
                self.spawn_upload_url_download(url);
            }
            return;
        }
        if let Some(id) = key.strip_prefix("history.tags.") {
            let raw = self
                .history_tag_edit
                .take()
                .map(|(_, text)| text)
                .unwrap_or_default();
            let tags: Vec<String> = raw
                .split(',')
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .collect();
            if self.history.set_tags(id, tags).is_ok() {
                self.set_status("Updated item tags");
            }
            self.cancel_edit();
            return;
        }
        if key == "watch.add" {
            let trimmed = edit.value.trim().to_string();
            self.cancel_edit();
            if !trimmed.is_empty() {
                let mut rule = crate::uploader::WatchFolderRule::default();
                rule.folder_path = PathBuf::from(&trimmed);
                self.settings.watch_folders.push(rule);
                self.persist_settings();
                self.set_status(format!("Added watch folder: {trimmed}"));
            }
            return;
        }
        if key == "editor.text" {
            let text = edit.value.clone();
            self.cancel_edit();
            if let Some(editor) = self.editor.as_mut() {
                editor.commit_text(text);
            }
            return;
        }
        if let Some(rest) = key.strip_prefix("oauth.") {
            let mut parts = rest.splitn(2, '.');
            let _provider_tag = parts.next().unwrap_or_default();
            let field = parts.next().unwrap_or_default();
            if field == "id" {
                // Move to the client secret field.
                let (secret, hint, tag) = self
                    .oauth_modal
                    .as_ref()
                    .map(|(p, _, s)| (s.clone(), format!("{} OAuth client secret", p.label()), format!("{p:?}")))
                    .unwrap_or_default();
                self.begin_edit(&format!("oauth.{tag}.secret"), &secret, &hint, true);
            } else {
                self.cancel_edit();
            }
            return;
        }
        self.cancel_edit();
    }

}

/// Debug-only synthetic desktop used for overlay QA on headless/disconnected sessions.
#[cfg(debug_assertions)]
fn synth_qa_desktop(w: u32, h: u32) -> RgbaImage {
    let mut img = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let r = (30 + (x * 60 / w.max(1))) as u8;
            let g = (40 + (y * 50 / h.max(1))) as u8;
            let b = (70 + ((x + y) * 50 / (w + h).max(1))) as u8;
            let grid = if x % 160 == 0 || y % 120 == 0 { 28 } else { 0 };
            img.put_pixel(x, y, image::Rgba([r.saturating_add(grid), g.saturating_add(grid), b.saturating_add(grid), 255]));
        }
    }
    let boxes: [(u32, u32, u32, u32, [u8; 3]); 4] = [
        (120, 120, 520, 300, [200, 80, 70]),
        (760, 180, 420, 240, [70, 160, 200]),
        (300, 560, 640, 320, [230, 190, 70]),
        (1100, 500, 500, 380, [120, 200, 120]),
    ];
    for (bx, by, bw, bh, color) in boxes {
        for y in by..(by + bh).min(h) {
            for x in bx..(bx + bw).min(w) {
                img.put_pixel(x, y, image::Rgba([color[0], color[1], color[2], 255]));
            }
        }
    }
    img
}
