use crate::audio::AudioControlCmd;
use crate::capture::{
    capture_active_window, capture_monitor, capture_primary_monitor, capture_rect,
    capture_virtual_screen, copy_image_to_clipboard, copy_text_to_clipboard, enumerate_monitors,
    enumerate_visible_windows, get_cursor_screen_pos, get_primary_monitor_rect,
    get_virtual_screen_rect, save_image_to_file, CaptureRect,
};
use crate::config::{AppSettings, HotkeyAction, ThemeMode};
use crate::editor::rasterize_annotations;
use crate::history::{HistoryEntry, HistoryStore, MediaFilter, MediaKind};
use crate::hotkeys::HotkeyManager;
use crate::ipc::{IpcRequest, IpcResponse, IpcServer, PendingIpcCommand};
use crate::recording::{CompletedRecording, RecordingManager, RecordingMode};
use crate::tray::{TrayAction, TrayController};
use crate::ui::about_dialog::render_about_dialog;
use crate::ui::capture_overlay::{CaptureOverlayPurpose, CaptureOverlayState, OverlayOutcome};
use crate::ui::editor_canvas::{AnnotationEditorState, EditorAction};
use crate::ui::history_view::{HistoryGridEvent, HistoryGridState};
use crate::ui::home_view::{render_home_shortcuts_card, HomeViewEvent};
use crate::ui::hotkeys_view::HotkeysViewState;
use crate::ui::icons::{paint_rustyshare_emblem, paint_sidebar_icon, SidebarIcon};
use crate::ui::media_viewer::{MediaViewerEvent, MediaViewerState};
use crate::ui::ocr_dialog::OcrDialogState;
use crate::ui::recording_border::RecordingBorderOverlay;
use crate::ui::recording_hud::{
    render_recording_countdown, render_recording_hud, CountdownEvent, RecordingHudEvent,
    RecordingHudUiState,
};
use crate::ui::settings_view::{SettingsEvent, SettingsViewState};
use crate::ui::sidebar::{render_sidebar, DashboardPage, SidebarEvent};
use crate::ui::win32_window;
use crate::ui::{apply_theme, configure_fonts, AppPalette};
use crossbeam_channel::{Receiver, Sender};
use egui::{Color32, RichText, ViewportCommand, WindowLevel};
use image::RgbaImage;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowMode {
    HiddenInTray,
    MainDashboard,
    CaptureOverlay,
    RecordingCountdown,
    RecordingHud,
}

struct PendingVideoCountdown {
    rect: CaptureRect,
    max_duration_secs: Option<f64>,
    total_secs: u32,
    start_at: Instant,
}

/// Main RustyShare desktop application managing Tray, Hotkeys, IPC, Recording, Editor, and History UI.
pub struct RustyShareApp {
    hwnd: Option<isize>,
    mode: WindowMode,
    dashboard_page: DashboardPage,
    settings: AppSettings,
    palette: AppPalette,
    history: HistoryStore,
    history_grid: HistoryGridState,
    viewer: Option<MediaViewerState>,
    editor: Option<AnnotationEditorState>,
    overlay: Option<CaptureOverlayState>,
    settings_view: SettingsViewState,
    hotkeys_view: HotkeysViewState,
    ocr_dialog: OcrDialogState,
    show_about_dialog: bool,
    tray: Option<TrayController>,
    hotkey_mgr: Option<HotkeyManager>,
    recorder: RecordingManager,
    recording_border: Option<RecordingBorderOverlay>,
    recording_hud_ui: RecordingHudUiState,
    pending_video_countdown: Option<PendingVideoCountdown>,
    last_hud_size: (u32, u32),
    ipc_server: Option<IpcServer>,
    ipc_tx: Sender<PendingIpcCommand>,
    ipc_rx: Receiver<PendingIpcCommand>,
    wake_stop: Arc<AtomicBool>,
    is_hidden_in_tray: Arc<AtomicBool>,
    force_exit_requested: Arc<AtomicBool>,
    status_message: Option<(String, Instant)>,
    capture_delay_secs: u64,
    pending_delayed_capture: Option<(Instant, CaptureOverlayPurpose)>,
    last_capture_region: Option<CaptureRect>,
    exiting: bool,
    initial_hide_applied: bool,
    initial_maximize_applied: bool,
    is_dashboard_maximized: bool,
}

impl RustyShareApp {
    /// Initializes the full RustyShare GUI + tray application state.
    pub fn new(cc: &eframe::CreationContext<'_>, start_minimized_override: bool) -> Self {
        let mut settings = AppSettings::load();
        if start_minimized_override {
            settings.start_minimized_to_tray = true;
        }
        configure_fonts(&cc.egui_ctx);
        let palette = apply_theme(&cc.egui_ctx, settings.theme);
        let hwnd = win32_window::extract_hwnd(cc);

        let is_hidden_in_tray = Arc::new(AtomicBool::new(settings.start_minimized_to_tray));
        let force_exit_requested = Arc::new(AtomicBool::new(false));
        let hidden_flag_for_tray = Arc::clone(&is_hidden_in_tray);
        let exit_flag_for_tray = Arc::clone(&force_exit_requested);
        let ctx_for_tray = cc.egui_ctx.clone();
        let tray = match TrayController::new(move |is_exit| {
            if is_exit {
                exit_flag_for_tray.store(true, Ordering::SeqCst);
                if let Some(raw) = hwnd {
                    win32_window::post_close_message(raw);
                }
            } else if hidden_flag_for_tray.load(Ordering::Relaxed) {
                if let Some(raw) = hwnd {
                    win32_window::wake_window_no_activate(raw);
                }
            }
            ctx_for_tray.request_repaint();
        }) {
            Ok(t) => Some(t),
            Err(err) => {
                log::warn!("Tray initialization failed: {err}");
                None
            }
        };
        let hotkey_mgr = match HotkeyManager::new(&settings.hotkeys) {
            Ok(m) => Some(m),
            Err(err) => {
                log::warn!("Global hotkey initialization failed: {err}");
                None
            }
        };

        let (ipc_tx, ipc_rx) = crossbeam_channel::unbounded::<PendingIpcCommand>();
        let wake_stop = Arc::new(AtomicBool::new(false));
        let wake_fn = build_wake_fn(cc.egui_ctx.clone(), hwnd);

        let ipc_server = if settings.mcp_ipc_enabled {
            match IpcServer::start(settings.mcp_ipc_port, ipc_tx.clone(), Arc::clone(&wake_fn)) {
                Ok(srv) => Some(srv),
                Err(err) => {
                    log::warn!("Failed to start MCP IPC server: {err}");
                    None
                }
            }
        } else {
            None
        };

        // Background pulse ensures tray & global hotkeys still execute even when hidden in tray
        let wake_stop_bg = Arc::clone(&wake_stop);
        let _ = thread::Builder::new()
            .name("rustyshare-tray-waker".to_string())
            .spawn(move || {
                while !wake_stop_bg.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(120));
                    wake_fn();
                }
            });

        let initial_mode = if settings.start_minimized_to_tray {
            WindowMode::HiddenInTray
        } else {
            WindowMode::MainDashboard
        };

        let mut ocr_dialog = OcrDialogState::new();
        ocr_dialog.set_preferred_language(settings.ocr_language.clone());

        Self {
            hwnd,
            mode: initial_mode,
            dashboard_page: DashboardPage::Home,
            settings,
            palette,
            history: HistoryStore::load_default(),
            history_grid: HistoryGridState::new(),
            viewer: None,
            editor: None,
            overlay: None,
            settings_view: SettingsViewState::new(),
            hotkeys_view: HotkeysViewState::new(),
            ocr_dialog,
            show_about_dialog: false,
            tray,
            hotkey_mgr,
            recorder: RecordingManager::new(),
            recording_border: None,
            recording_hud_ui: RecordingHudUiState::new(),
            pending_video_countdown: None,
            last_hud_size: (0, 0),
            ipc_server,
            ipc_tx,
            ipc_rx,
            wake_stop,
            is_hidden_in_tray,
            force_exit_requested,
            status_message: None,
            capture_delay_secs: 0,
            pending_delayed_capture: None,
            last_capture_region: None,
            exiting: false,
            initial_hide_applied: false,
            initial_maximize_applied: false,
            is_dashboard_maximized: true,
        }
    }

    fn set_status(&mut self, msg: impl Into<String>) {
        self.status_message = Some((msg.into(), Instant::now()));
    }

    fn poll_background_events(&mut self, ctx: &egui::Context) {
        if let Some((target_at, purpose)) = self.pending_delayed_capture {
            let now = Instant::now();
            if now >= target_at {
                self.pending_delayed_capture = None;
                self.status_message = None;
                self.open_capture_overlay(ctx, purpose);
            } else {
                let rem = (target_at - now).as_secs_f64().ceil() as u64;
                self.set_status(format!("Capturing in {rem}s..."));
                ctx.request_repaint_after(Duration::from_millis(80));
            }
        }

        if self.history.reload_if_modified() {
            ctx.request_repaint();
        }

        if let Some(finished) = self.recorder.poll_finished() {
            self.on_recording_finished(ctx, finished);
        }

        let tray_actions = self
            .tray
            .as_ref()
            .map(|t| t.poll_actions())
            .unwrap_or_default();
        for action in tray_actions {
            self.handle_tray_action(ctx, action);
        }

        // Skip global hotkeys while the user is actively recording a new shortcut in Hotkey Settings
        if !self.hotkeys_view.is_capturing() {
            let hotkeys = self
                .hotkey_mgr
                .as_ref()
                .map(|m| m.poll_triggered())
                .unwrap_or_default();
            for hk in hotkeys {
                self.handle_hotkey_action(ctx, hk);
            }
        }

        while let Ok(cmd) = self.ipc_rx.try_recv() {
            let response = self.handle_ipc_request(ctx, cmd.request);
            let _ = cmd.reply_tx.send(response);
        }
    }

    fn handle_tray_action(&mut self, ctx: &egui::Context, action: TrayAction) {
        match action {
            TrayAction::OpenDashboard => {
                self.show_dashboard(ctx, DashboardPage::Home);
            }
            TrayAction::CaptureRegion => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::SnapshotAnnotate);
            }
            TrayAction::CaptureFullscreen => {
                self.capture_non_interactive(ctx, "fullscreen", None, None);
            }
            TrayAction::CaptureActiveWindow => {
                self.capture_non_interactive(ctx, "active_window", None, None);
            }
            TrayAction::OcrRegion => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::OcrRegion);
            }
            TrayAction::ColorPicker => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::ColorPicker);
            }
            TrayAction::RecordVideoRegion => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::PickVideoRegion);
            }
            TrayAction::RecordVideoFullscreen => {
                let rect = get_primary_monitor_rect();
                self.begin_video_recording(ctx, rect, None);
            }
            TrayAction::RecordGifRegion => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::PickGifRegion);
            }
            TrayAction::StopRecording => {
                self.stop_active_recording(ctx);
            }
            TrayAction::OpenEditor => {
                if let Some(latest) = self.history.latest_image().cloned() {
                    self.open_image_file_in_editor(ctx, &latest.file_path);
                } else {
                    self.open_capture_overlay(ctx, CaptureOverlayPurpose::SnapshotAnnotate);
                }
            }
            TrayAction::OpenScreenshotsFolder => {
                let _ = std::fs::create_dir_all(&self.settings.output_directory);
                win32_window::open_path_in_explorer(&self.settings.output_directory);
            }
            TrayAction::OpenHotkeys => {
                self.show_dashboard(ctx, DashboardPage::Hotkeys);
            }
            TrayAction::OpenSettings => {
                self.show_dashboard(ctx, DashboardPage::Settings);
            }
            TrayAction::OpenAbout => {
                self.show_dashboard(ctx, self.dashboard_page.clone());
                self.show_about_dialog = true;
            }
            TrayAction::Exit => {
                self.exit_application(ctx);
            }
        }
    }

    fn handle_hotkey_action(&mut self, ctx: &egui::Context, action: HotkeyAction) {
        match action {
            HotkeyAction::CaptureRegion => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::SnapshotAnnotate);
            }
            HotkeyAction::CaptureFullscreen => {
                self.capture_non_interactive(ctx, "fullscreen", None, None);
            }
            HotkeyAction::CaptureActiveWindow => {
                self.capture_non_interactive(ctx, "active_window", None, None);
            }
            HotkeyAction::OcrRegion => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::OcrRegion);
            }
            HotkeyAction::RecordVideoRegion => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::PickVideoRegion);
            }
            HotkeyAction::RecordVideoFullscreen => {
                let rect = get_primary_monitor_rect();
                self.begin_video_recording(ctx, rect, None);
            }
            HotkeyAction::RecordGifRegion => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::PickGifRegion);
            }
            HotkeyAction::StopRecording => {
                self.stop_active_recording(ctx);
            }
            HotkeyAction::OpenLastInEditor => {
                if let Some(latest) = self.history.latest_image().cloned() {
                    self.open_image_file_in_editor(ctx, &latest.file_path);
                }
            }
        }
    }

    fn handle_ipc_request(&mut self, ctx: &egui::Context, req: IpcRequest) -> IpcResponse {
        match req {
            IpcRequest::Ping => IpcResponse::Ok {
                message: "pong".to_string(),
                entry: None,
                is_recording: self.recorder.is_recording(),
                recording_mode: self.recorder.state().map(|s| s.mode),
                output_path: None,
                elapsed_secs: self.recorder.state().map(|s| s.elapsed_secs()),
            },
            IpcRequest::GetStatus => IpcResponse::Ok {
                message: "ok".to_string(),
                entry: None,
                is_recording: self.recorder.is_recording(),
                recording_mode: self.recorder.state().map(|s| s.mode),
                output_path: None,
                elapsed_secs: self.recorder.state().map(|s| s.elapsed_secs()),
            },
            IpcRequest::CaptureSnapshot {
                mode,
                rect,
                monitor_index,
                copy_to_clipboard,
                annotations,
            } => {
                if mode == "interactive" {
                    self.open_capture_overlay(ctx, CaptureOverlayPurpose::SnapshotAnnotate);
                    return IpcResponse::Ok {
                        message: "Interactive capture overlay opened".to_string(),
                        entry: None,
                        is_recording: self.recorder.is_recording(),
                        recording_mode: None,
                        output_path: None,
                        elapsed_secs: None,
                    };
                }
                match self.capture_snapshot_sync(
                    &mode,
                    rect,
                    monitor_index,
                    copy_to_clipboard,
                    &annotations,
                ) {
                    Ok(entry) => IpcResponse::Ok {
                        message: "Snapshot captured".to_string(),
                        output_path: Some(entry.file_path.clone()),
                        entry: Some(entry),
                        is_recording: self.recorder.is_recording(),
                        recording_mode: self.recorder.state().map(|s| s.mode),
                        elapsed_secs: None,
                    },
                    Err(message) => IpcResponse::Error { message },
                }
            }
            IpcRequest::StartVideoRecording {
                rect,
                monitor_index,
                fps,
                record_desktop_audio,
                record_microphone,
                desktop_device,
                mic_device,
                duration_seconds,
            } => {
                let mut temp_settings = self.settings.clone();
                if let Some(v) = fps {
                    temp_settings.video.fps = v.clamp(5, 60);
                }
                if let Some(v) = record_desktop_audio {
                    temp_settings.video.record_desktop_audio = v;
                }
                if let Some(v) = record_microphone {
                    temp_settings.video.record_microphone = v;
                }
                if desktop_device.is_some() {
                    temp_settings.video.desktop_audio_device = desktop_device;
                }
                if mic_device.is_some() {
                    temp_settings.video.microphone_device = mic_device;
                }
                let target_rect = resolve_rect(rect, monitor_index);
                match self.recorder.start_video(target_rect, &temp_settings, duration_seconds) {
                    Ok(path) => {
                        self.on_recording_started(ctx, target_rect, RecordingMode::Video);
                        IpcResponse::Ok {
                            message: "Video recording started".to_string(),
                            entry: None,
                            is_recording: true,
                            recording_mode: Some(RecordingMode::Video),
                            output_path: Some(path),
                            elapsed_secs: Some(0.0),
                        }
                    }
                    Err(message) => IpcResponse::Error { message },
                }
            }
            IpcRequest::StartGifRecording {
                rect,
                monitor_index,
                fps,
                scale,
                duration_seconds,
            } => {
                let mut temp_settings = self.settings.clone();
                if let Some(v) = fps {
                    temp_settings.gif.fps = v.clamp(2, 30);
                }
                if let Some(v) = scale {
                    temp_settings.gif.scale = v.clamp(0.25, 1.0);
                }
                let target_rect = resolve_rect(rect, monitor_index);
                match self.recorder.start_gif(target_rect, &temp_settings, duration_seconds) {
                    Ok(path) => {
                        self.on_recording_started(ctx, target_rect, RecordingMode::Gif);
                        IpcResponse::Ok {
                            message: "GIF recording started".to_string(),
                            entry: None,
                            is_recording: true,
                            recording_mode: Some(RecordingMode::Gif),
                            output_path: Some(path),
                            elapsed_secs: Some(0.0),
                        }
                    }
                    Err(message) => IpcResponse::Error { message },
                }
            }
            IpcRequest::StopRecording => match self.recorder.stop() {
                Ok(done) => {
                    let entry = self.finalize_completed_recording(ctx, done);
                    IpcResponse::Ok {
                        message: "Recording stopped and saved".to_string(),
                        output_path: Some(entry.file_path.clone()),
                        entry: Some(entry),
                        is_recording: false,
                        recording_mode: None,
                        elapsed_secs: None,
                    }
                }
                Err(message) => IpcResponse::Error { message },
            },
            IpcRequest::OpenEditor { file_path } => {
                self.open_image_file_in_editor(ctx, &file_path);
                IpcResponse::Ok {
                    message: "Opened in RustyShare editor".to_string(),
                    entry: None,
                    is_recording: self.recorder.is_recording(),
                    recording_mode: self.recorder.state().map(|s| s.mode),
                    output_path: Some(file_path),
                    elapsed_secs: None,
                }
            }
            IpcRequest::ReloadFromDisk => {
                let reloaded = AppSettings::load();
                let theme_changed = reloaded.theme != self.settings.theme;
                let hotkeys_changed = reloaded.hotkeys != self.settings.hotkeys;
                self.settings = reloaded;
                if theme_changed {
                    self.palette = apply_theme(ctx, self.settings.theme);
                }
                if hotkeys_changed {
                    if let Some(ref mut mgr) = self.hotkey_mgr {
                        mgr.reload(&self.settings.hotkeys);
                    }
                }
                let _ = self.history.reload_if_modified();
                IpcResponse::Ok {
                    message: "Reloaded settings and history".to_string(),
                    entry: None,
                    is_recording: self.recorder.is_recording(),
                    recording_mode: self.recorder.state().map(|s| s.mode),
                    output_path: None,
                    elapsed_secs: None,
                }
            }
        }
    }

    fn show_dashboard(&mut self, ctx: &egui::Context, page: DashboardPage) {
        self.dashboard_page = page;
        self.mode = WindowMode::MainDashboard;
        self.is_hidden_in_tray.store(false, Ordering::Relaxed);
        ctx.send_viewport_cmd(ViewportCommand::Decorations(false));
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if self.settings.always_on_top {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        }));
        if let Some(hwnd) = self.hwnd {
            win32_window::set_exclude_from_capture(hwnd, false);
            if self.is_dashboard_maximized {
                win32_window::maximize_to_work_area(hwnd, self.settings.always_on_top);
            } else {
                win32_window::restore_centered_window(hwnd, 1200, 780, self.settings.always_on_top);
            }
        }
        ctx.request_repaint();
    }

    fn hide_to_tray(&mut self, ctx: &egui::Context) {
        self.mode = WindowMode::HiddenInTray;
        self.is_hidden_in_tray.store(true, Ordering::Relaxed);
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        if let Some(hwnd) = self.hwnd {
            win32_window::hide_window(hwnd);
        }
    }

    fn schedule_or_open_capture_overlay(
        &mut self,
        ctx: &egui::Context,
        purpose: CaptureOverlayPurpose,
    ) {
        if self.capture_delay_secs > 0 {
            let target = Instant::now() + Duration::from_secs(self.capture_delay_secs);
            self.pending_delayed_capture = Some((target, purpose));
            self.set_status(format!("Capturing in {}s...", self.capture_delay_secs));
            ctx.request_repaint();
        } else {
            self.open_capture_overlay(ctx, purpose);
        }
    }

    fn open_capture_overlay(&mut self, ctx: &egui::Context, purpose: CaptureOverlayPurpose) {
        if self.mode == WindowMode::MainDashboard {
            if let Some(hwnd) = self.hwnd {
                win32_window::hide_window(hwnd);
                win32_window::flush_dwm();
            }
        }
        let virtual_rect = get_virtual_screen_rect();
        let monitors = enumerate_monitors();
        let windows = enumerate_visible_windows(self.hwnd);
        let cursor_pos = get_cursor_screen_pos();
        match capture_virtual_screen().and_then(|f| f.into_rgba_image()) {
            Ok(img) => {
                self.overlay = Some(CaptureOverlayState::new(
                    ctx,
                    virtual_rect,
                    img,
                    monitors,
                    windows,
                    cursor_pos,
                    purpose,
                ));
                self.mode = WindowMode::CaptureOverlay;
                self.is_hidden_in_tray.store(false, Ordering::Relaxed);
                ctx.send_viewport_cmd(ViewportCommand::Decorations(false));
                ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
                if let Some(hwnd) = self.hwnd {
                    win32_window::set_exclude_from_capture(hwnd, false);
                    win32_window::set_overlay_window_bounds(
                        hwnd,
                        virtual_rect.x,
                        virtual_rect.y,
                        virtual_rect.width,
                        virtual_rect.height,
                    );
                }
                ctx.request_repaint();
            }
            Err(err) => {
                self.set_status(format!("Capture failed: {err}"));
                self.show_dashboard(ctx, self.dashboard_page.clone());
            }
        }
    }

    fn capture_non_interactive(
        &mut self,
        ctx: &egui::Context,
        mode: &str,
        rect: Option<CaptureRect>,
        monitor_index: Option<usize>,
    ) {
        let was_dashboard = self.mode == WindowMode::MainDashboard;
        if was_dashboard {
            if let Some(hwnd) = self.hwnd {
                win32_window::hide_window(hwnd);
            }
            thread::sleep(Duration::from_millis(120));
        }

        match self.capture_snapshot_sync(
            mode,
            rect,
            monitor_index,
            self.settings.after_capture.copy_image_to_clipboard,
            &[],
        ) {
            Ok(entry) => {
                self.set_status(format!("Captured {}", entry.file_name));
                if self.settings.after_capture.open_in_editor {
                    self.open_image_file_in_editor(ctx, &entry.file_path);
                } else if was_dashboard {
                    self.show_dashboard(ctx, DashboardPage::History(MediaFilter::All));
                }
            }
            Err(err) => {
                self.set_status(format!("Capture failed: {err}"));
                if was_dashboard {
                    self.show_dashboard(ctx, self.dashboard_page.clone());
                }
            }
        }
    }

    fn capture_snapshot_sync(
        &mut self,
        mode: &str,
        rect: Option<CaptureRect>,
        monitor_index: Option<usize>,
        copy_clip: bool,
        annotations: &[crate::editor::Annotation],
    ) -> Result<HistoryEntry, String> {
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
        if !annotations.is_empty() {
            image = rasterize_annotations(&image, annotations);
        }
        self.save_snapshot_image(&image, copy_clip, self.settings.after_capture.save_image_to_file)
    }

    fn save_snapshot_image(
        &mut self,
        image: &RgbaImage,
        copy_clip: bool,
        save_file: bool,
    ) -> Result<HistoryEntry, String> {
        if copy_clip {
            let _ = copy_image_to_clipboard(image);
        }
        if !save_file {
            return Ok(HistoryEntry::new(
                PathBuf::from("clipboard.png"),
                None,
                MediaKind::Image,
                image.width(),
                image.height(),
                None,
            ));
        }
        let ext = self.settings.image_format.extension();
        let output_path = self.settings.generate_output_path(ext)?;
        save_image_to_file(image, &output_path, self.settings.image_format)?;
        if self.settings.after_capture.copy_file_path_to_clipboard {
            let _ = copy_text_to_clipboard(&output_path.to_string_lossy());
        }
        let thumb_name = format!(
            "{}_thumb.png",
            output_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("snap")
        );
        let thumb_path = crate::capture::generate_thumbnail(
            image,
            &AppSettings::thumbnails_directory().join(thumb_name),
            480,
            300,
        )
        .ok();
        let entry = HistoryEntry::new(
            output_path,
            thumb_path,
            MediaKind::Image,
            image.width(),
            image.height(),
            None,
        );
        self.history.add_entry(entry)
    }

    fn begin_video_recording(
        &mut self,
        ctx: &egui::Context,
        rect: CaptureRect,
        max_duration_secs: Option<f64>,
    ) {
        let cd = self.settings.video.countdown_secs;
        if cd > 0 && max_duration_secs.is_none() {
            let even_rect = rect.clamp_to_even();
            self.recording_border = Some(RecordingBorderOverlay::start(even_rect, true));
            self.pending_video_countdown = Some(PendingVideoCountdown {
                rect: even_rect,
                max_duration_secs,
                total_secs: cd,
                start_at: Instant::now() + Duration::from_secs(cd as u64),
            });
            self.mode = WindowMode::RecordingCountdown;
            self.is_hidden_in_tray.store(false, Ordering::Relaxed);
            ctx.send_viewport_cmd(ViewportCommand::Decorations(false));
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
            if let Some(hwnd) = self.hwnd {
                win32_window::set_exclude_from_capture(hwnd, true);
                let mon = get_primary_monitor_rect();
                let hud_w = 270u32;
                let hud_h = 185u32;
                let x = mon.x + ((mon.width as i32 - hud_w as i32) / 2);
                let y = mon.y + ((mon.height as i32 - hud_h as i32) / 2);
                win32_window::set_hud_window_bounds(hwnd, x, y, hud_w, hud_h);
            }
            ctx.request_repaint();
            return;
        }
        self.start_video_recording_now(ctx, rect, max_duration_secs);
    }

    fn start_video_recording_now(
        &mut self,
        ctx: &egui::Context,
        rect: CaptureRect,
        max_duration_secs: Option<f64>,
    ) {
        match self.recorder.start_video(rect, &self.settings, max_duration_secs) {
            Ok(_) => self.on_recording_started(ctx, rect.clamp_to_even(), RecordingMode::Video),
            Err(err) => {
                self.recording_border = None;
                self.set_status(format!("Failed to start video recording: {err}"));
                self.show_dashboard(ctx, self.dashboard_page.clone());
            }
        }
    }

    fn begin_gif_recording(
        &mut self,
        ctx: &egui::Context,
        rect: CaptureRect,
        max_duration_secs: Option<f64>,
    ) {
        match self.recorder.start_gif(rect, &self.settings, max_duration_secs) {
            Ok(_) => self.on_recording_started(ctx, rect, RecordingMode::Gif),
            Err(err) => {
                self.recording_border = None;
                self.set_status(format!("Failed to start GIF recording: {err}"));
                self.show_dashboard(ctx, self.dashboard_page.clone());
            }
        }
    }

    fn on_recording_started(
        &mut self,
        ctx: &egui::Context,
        rect: CaptureRect,
        mode: RecordingMode,
    ) {
        self.recording_hud_ui.reset_for_new_recording();
        if mode == RecordingMode::Video {
            if let Some(ref border) = self.recording_border {
                border.set_countdown(false);
            } else {
                self.recording_border = Some(RecordingBorderOverlay::start(rect, false));
            }
        } else {
            self.recording_border = None;
        }
        if let Some(ref tray) = self.tray {
            let label = match mode {
                RecordingMode::Video => "RustyShare — Recording MP4 Video",
                RecordingMode::Gif => "RustyShare — Recording Animated GIF",
            };
            tray.set_recording(true, label);
        }
        self.mode = WindowMode::RecordingHud;
        self.is_hidden_in_tray.store(false, Ordering::Relaxed);
        ctx.send_viewport_cmd(ViewportCommand::Decorations(false));
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
        let hud_w = if mode == RecordingMode::Video { 515u32 } else { 320u32 };
        let hud_h = 46u32;
        self.last_hud_size = (hud_w, hud_h);
        if let Some(hwnd) = self.hwnd {
            win32_window::set_exclude_from_capture(hwnd, true);
            let mon = get_primary_monitor_rect();
            let x = mon.x + ((mon.width as i32 - hud_w as i32) / 2);
            let y = mon.y + 12;
            win32_window::set_hud_window_bounds(hwnd, x, y, hud_w, hud_h);
        }
    }

    fn stop_active_recording(&mut self, ctx: &egui::Context) {
        self.recording_border = None;
        match self.recorder.stop() {
            Ok(done) => {
                let entry = self.finalize_completed_recording(ctx, done);
                self.set_status(format!("Saved recording: {}", entry.file_name));
            }
            Err(err) => {
                self.set_status(err);
            }
        }
    }

    fn on_recording_finished(
        &mut self,
        ctx: &egui::Context,
        result: Result<CompletedRecording, String>,
    ) {
        self.recording_border = None;
        match result {
            Ok(done) => {
                let entry = self.finalize_completed_recording(ctx, done);
                self.set_status(format!("Saved recording: {}", entry.file_name));
            }
            Err(err) => {
                if let Some(ref tray) = self.tray {
                    tray.set_recording(false, "Ready");
                }
                self.set_status(format!("Recording error: {err}"));
                self.show_dashboard(ctx, DashboardPage::History(MediaFilter::All));
            }
        }
    }

    fn finalize_completed_recording(
        &mut self,
        ctx: &egui::Context,
        done: CompletedRecording,
    ) -> HistoryEntry {
        self.recording_border = None;
        if let Some(ref tray) = self.tray {
            tray.set_recording(false, "Ready");
        }
        let kind = match done.mode {
            RecordingMode::Video => MediaKind::Video,
            RecordingMode::Gif => MediaKind::Gif,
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
        self.viewer = Some(MediaViewerState::open(ctx, entry.clone()));
        self.show_dashboard(ctx, DashboardPage::Viewer(entry.id.clone()));
        entry
    }

    fn open_image_file_in_editor(&mut self, ctx: &egui::Context, path: &Path) {
        match image::open(path) {
            Ok(img) => {
                self.editor = Some(AnnotationEditorState::new(
                    ctx,
                    img.to_rgba8(),
                    Some(path.to_path_buf()),
                ));
                self.show_dashboard(ctx, DashboardPage::Editor);
            }
            Err(err) => {
                self.set_status(format!("Failed to open image in editor: {err}"));
            }
        }
    }

    fn open_raw_image_in_editor(&mut self, ctx: &egui::Context, img: RgbaImage) {
        self.editor = Some(AnnotationEditorState::new(ctx, img, None));
        self.show_dashboard(ctx, DashboardPage::Editor);
    }

    fn toggle_theme(&mut self, ctx: &egui::Context) {
        self.settings.theme = match self.settings.theme {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        };
        self.palette = apply_theme(ctx, self.settings.theme);
        let _ = self.settings.save();
    }

    fn exit_application(&mut self, ctx: &egui::Context) {
        log::info!("Exiting RustyShare cleanly");
        self.exiting = true;
        self.recording_border = None;
        self.pending_video_countdown = None;
        if self.recorder.is_recording() {
            let _ = self.recorder.stop();
        }
        self.wake_stop.store(true, Ordering::Relaxed);
        if let Some(ref tray) = self.tray {
            tray.remove_icon();
        }
        self.tray = None;
        self.hotkey_mgr = None;
        self.ipc_server = None;
        std::thread::sleep(Duration::from_millis(60));
        ctx.send_viewport_cmd(ViewportCommand::Close);
        std::process::exit(0);
    }

    fn reload_ipc_server(&mut self, ctx: &egui::Context) {
        self.ipc_server = None;
        if self.settings.mcp_ipc_enabled {
            let wake_fn = build_wake_fn(ctx.clone(), self.hwnd);
            match IpcServer::start(self.settings.mcp_ipc_port, self.ipc_tx.clone(), wake_fn) {
                Ok(srv) => self.ipc_server = Some(srv),
                Err(err) => self.set_status(format!("IPC error: {err}")),
            }
        }
    }
}

impl eframe::App for RustyShareApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.force_exit_requested.load(Ordering::SeqCst) {
            self.exit_application(ctx);
            return;
        }

        let expect_dark = self.settings.theme == ThemeMode::Dark;
        if ctx.style().visuals.dark_mode != expect_dark {
            self.palette = apply_theme(ctx, self.settings.theme);
        }

        if !self.initial_hide_applied && self.mode == WindowMode::HiddenInTray {
            self.initial_hide_applied = true;
            self.hide_to_tray(ctx);
        }
        if !self.initial_maximize_applied && self.mode == WindowMode::MainDashboard {
            self.initial_maximize_applied = true;
            if let Some(hwnd) = self.hwnd {
                win32_window::maximize_to_work_area(hwnd, self.settings.always_on_top);
            }
        }

        // Minimize to tray when user clicks Minimize (-) or Close (X) unless explicitly exiting
        if self.mode == WindowMode::MainDashboard
            && self.settings.close_to_tray
            && ctx.input(|i| i.viewport().minimized) == Some(true)
        {
            self.hide_to_tray(ctx);
            return;
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            if !self.exiting && self.settings.close_to_tray {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.hide_to_tray(ctx);
                return;
            }
            self.exit_application(ctx);
        }

        self.poll_background_events(ctx);

        match self.mode {
            WindowMode::HiddenInTray => {}
            WindowMode::CaptureOverlay => {
                if let Some(mut overlay) = self.overlay.take() {
                    let prev_countdown = self.settings.video.countdown_secs;
                    let outcome = overlay.render(
                        ctx,
                        &self.palette,
                        &mut self.settings.video.countdown_secs,
                    );
                    if self.settings.video.countdown_secs != prev_countdown {
                        let _ = self.settings.save();
                    }
                    if let Some(r) = overlay.last_completed_rect {
                        self.last_capture_region = Some(r);
                    }
                    match outcome {
                        OverlayOutcome::None => {
                            self.overlay = Some(overlay);
                        }
                        OverlayOutcome::Cancelled => {
                            self.show_dashboard(ctx, self.dashboard_page.clone());
                        }
                        OverlayOutcome::SnapshotCompleted {
                            image,
                            copy_to_clipboard,
                            save_to_file,
                        } => {
                            match self.save_snapshot_image(&image, copy_to_clipboard, save_to_file)
                            {
                                Ok(entry) => {
                                    self.set_status(format!("Saved {}", entry.file_name));
                                    self.show_dashboard(
                                        ctx,
                                        DashboardPage::History(MediaFilter::All),
                                    );
                                }
                                Err(err) => {
                                    self.set_status(format!("Snapshot error: {err}"));
                                    self.show_dashboard(ctx, self.dashboard_page.clone());
                                }
                            }
                        }
                        OverlayOutcome::OcrRegionImage(img) => {
                            self.ocr_dialog.run_on_image_with_prefs(
                                "Screen Region",
                                img,
                                self.settings.ocr_language.as_deref(),
                                self.settings.ocr_auto_copy,
                            );
                            self.show_dashboard(ctx, self.dashboard_page.clone());
                        }
                        OverlayOutcome::ColorPicked(hex) => {
                            self.set_status(format!("Copied color {hex} to clipboard"));
                            self.show_dashboard(ctx, self.dashboard_page.clone());
                        }
                        OverlayOutcome::StartVideoRegion(rect) => {
                            self.last_capture_region = Some(rect);
                            self.begin_video_recording(ctx, rect, None);
                        }
                        OverlayOutcome::StartGifRegion(rect) => {
                            self.last_capture_region = Some(rect);
                            self.begin_gif_recording(ctx, rect, None);
                        }
                    }
                }
            }
            WindowMode::RecordingCountdown => {
                if let Some(cd) = self.pending_video_countdown.take() {
                    let now = Instant::now();
                    if now >= cd.start_at {
                        self.start_video_recording_now(ctx, cd.rect, cd.max_duration_secs);
                    } else {
                        let rem = (cd.start_at - now).as_secs_f32();
                        match render_recording_countdown(ctx, &self.palette, rem, cd.total_secs) {
                            CountdownEvent::None => {
                                self.pending_video_countdown = Some(cd);
                            }
                            CountdownEvent::StartNow => {
                                self.start_video_recording_now(ctx, cd.rect, cd.max_duration_secs);
                            }
                            CountdownEvent::Cancel => {
                                self.recording_border = None;
                                self.show_dashboard(ctx, self.dashboard_page.clone());
                            }
                        }
                    }
                } else {
                    self.recording_border = None;
                    self.show_dashboard(ctx, self.dashboard_page.clone());
                }
            }
            WindowMode::RecordingHud => {
                if let Some(state) = self.recorder.state().cloned() {
                    let (ev, want_w, want_h) = render_recording_hud(
                        ctx,
                        &self.palette,
                        &state,
                        &mut self.recording_hud_ui,
                        &self.settings.video,
                    );
                    if (want_w, want_h) != self.last_hud_size {
                        self.last_hud_size = (want_w, want_h);
                        if let Some(hwnd) = self.hwnd {
                            let mon = get_primary_monitor_rect();
                            let x = mon.x + ((mon.width as i32 - want_w as i32) / 2);
                            let y = mon.y + 12;
                            win32_window::set_hud_window_bounds(hwnd, x, y, want_w, want_h);
                        }
                    }
                    match ev {
                        RecordingHudEvent::None => {}
                        RecordingHudEvent::TogglePause => {
                            let _ = self.recorder.toggle_pause();
                        }
                        RecordingHudEvent::ToggleDesktopMute => {
                            let muted = state.toggle_desktop_mute();
                            self.settings.video.record_desktop_audio = !muted;
                            let _ = self.settings.save();
                        }
                        RecordingHudEvent::ToggleMicMute => {
                            let muted = state.toggle_mic_mute();
                            self.settings.video.record_microphone = !muted;
                            let _ = self.settings.save();
                        }
                        RecordingHudEvent::EnableDesktop => {
                            state.send_audio_cmd(AudioControlCmd::SetDesktopMuted(false));
                            self.settings.video.record_desktop_audio = true;
                            let _ = self.settings.save();
                        }
                        RecordingHudEvent::EnableMic => {
                            state.send_audio_cmd(AudioControlCmd::SetMicMuted(false));
                            self.settings.video.record_microphone = true;
                            let _ = self.settings.save();
                        }
                        RecordingHudEvent::SelectDesktopDevice(dev_id) => {
                            self.settings.video.desktop_audio_device = dev_id.clone();
                            self.settings.video.record_desktop_audio = true;
                            let _ = self.settings.save();
                            state.send_audio_cmd(AudioControlCmd::SetDesktopMuted(false));
                            state.send_audio_cmd(AudioControlCmd::SwitchDesktopDevice(dev_id));
                        }
                        RecordingHudEvent::SelectMicDevice(dev_id) => {
                            self.settings.video.microphone_device = dev_id.clone();
                            self.settings.video.record_microphone = true;
                            let _ = self.settings.save();
                            state.send_audio_cmd(AudioControlCmd::SetMicMuted(false));
                            state.send_audio_cmd(AudioControlCmd::SwitchMicDevice(dev_id));
                        }
                        RecordingHudEvent::RetryAudioDevices => {
                            state.send_audio_cmd(AudioControlCmd::RetryDevices);
                        }
                        RecordingHudEvent::Stop => {
                            self.stop_active_recording(ctx);
                        }
                    }
                } else {
                    self.recording_border = None;
                    self.show_dashboard(ctx, DashboardPage::History(MediaFilter::All));
                }
            }
            WindowMode::MainDashboard => {
                self.render_dashboard(ctx);
            }
        }
    }
}

impl RustyShareApp {
    fn render_dashboard(&mut self, ctx: &egui::Context) {
        let palette = self.palette.clone();

        // Integrated custom title bar: Logo + Title on left, [Theme] [Pin] | [Min] [Max] [Close] on right
        egui::TopBottomPanel::top("rustyshare_header")
            .exact_height(38.0)
            .frame(
                egui::Frame::new()
                    .fill(palette.header_bg)
                    .stroke(egui::Stroke::new(1.0_f32, palette.card_border))
                    .inner_margin(egui::Margin::symmetric(10, 5)),
            )
            .show(ctx, |ui| {
                let header_rect = ui.max_rect();
                ui.horizontal(|ui| {
                    let (logo_rect, _) =
                        ui.allocate_exact_size(egui::Vec2::new(26.0, 26.0), egui::Sense::hover());
                    paint_rustyshare_emblem(ui.painter(), logo_rect.center(), 11.5_f32);
                    ui.label(
                        RichText::new("RustyShare")
                            .size(15.5)
                            .strong()
                            .color(palette.accent),
                    );
                    ui.label(
                        RichText::new("Capture · Edit · Record · OCR · MCP")
                            .size(12.0)
                            .color(palette.text_secondary),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;

                        let close_tip = if self.settings.close_to_tray {
                            "Close (Minimize to System Tray)"
                        } else {
                            "Exit RustyShare"
                        };
                        if titlebar_icon_button(
                            ui,
                            &palette,
                            SidebarIcon::WindowClose,
                            false,
                            true,
                            close_tip,
                        ) {
                            if self.settings.close_to_tray {
                                self.hide_to_tray(ctx);
                            } else {
                                self.exit_application(ctx);
                            }
                        }

                        let (max_icon, max_tip) = if self.is_dashboard_maximized {
                            (SidebarIcon::WindowRestore, "Restore Window")
                        } else {
                            (SidebarIcon::WindowMaximize, "Maximize Window")
                        };
                        if titlebar_icon_button(ui, &palette, max_icon, false, false, max_tip) {
                            self.is_dashboard_maximized = !self.is_dashboard_maximized;
                            if let Some(hwnd) = self.hwnd {
                                if self.is_dashboard_maximized {
                                    win32_window::maximize_to_work_area(
                                        hwnd,
                                        self.settings.always_on_top,
                                    );
                                } else {
                                    win32_window::restore_centered_window(
                                        hwnd,
                                        1200,
                                        780,
                                        self.settings.always_on_top,
                                    );
                                }
                            }
                        }

                        if titlebar_icon_button(
                            ui,
                            &palette,
                            SidebarIcon::WindowMinimize,
                            false,
                            false,
                            "Minimize to System Tray",
                        ) {
                            self.hide_to_tray(ctx);
                        }

                        ui.add_space(2.0);
                        ui.separator();
                        ui.add_space(2.0);

                        let pin_tip = if self.settings.always_on_top {
                            "Always on Top: On (Click to Unpin)"
                        } else {
                            "Pin Window Always on Top"
                        };
                        if titlebar_icon_button(
                            ui,
                            &palette,
                            SidebarIcon::Pin,
                            self.settings.always_on_top,
                            false,
                            pin_tip,
                        ) {
                            self.settings.always_on_top = !self.settings.always_on_top;
                            let _ = self.settings.save();
                            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(
                                if self.settings.always_on_top {
                                    WindowLevel::AlwaysOnTop
                                } else {
                                    WindowLevel::Normal
                                },
                            ));
                        }

                        let (theme_icon, theme_tip) = match self.settings.theme {
                            ThemeMode::Dark => (SidebarIcon::ThemeSun, "Switch to Light Mode"),
                            ThemeMode::Light => (SidebarIcon::ThemeMoon, "Switch to Dark Mode"),
                        };
                        if titlebar_icon_button(ui, &palette, theme_icon, false, false, theme_tip) {
                            self.toggle_theme(ctx);
                        }
                    });
                });

                // Drag or double-click empty header space to move / maximize-restore window
                let drag_rect = egui::Rect::from_min_max(
                    header_rect.min,
                    egui::pos2((header_rect.max.x - 190.0).max(header_rect.min.x), header_rect.max.y),
                );
                let drag_resp =
                    ui.interact(drag_rect, egui::Id::new("titlebar_drag_area"), egui::Sense::click_and_drag());
                if drag_resp.dragged()
                    || (drag_resp.hovered() && ctx.input(|i| i.pointer.primary_down()))
                {
                    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                } else if drag_resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                }
                if drag_resp.double_clicked() {
                    self.is_dashboard_maximized = !self.is_dashboard_maximized;
                    if let Some(hwnd) = self.hwnd {
                        if self.is_dashboard_maximized {
                            win32_window::maximize_to_work_area(hwnd, self.settings.always_on_top);
                        } else {
                            win32_window::restore_centered_window(
                                hwnd,
                                1200,
                                780,
                                self.settings.always_on_top,
                            );
                        }
                    }
                } else if drag_resp.drag_started() {
                    if self.is_dashboard_maximized {
                        self.is_dashboard_maximized = false;
                        if let Some(hwnd) = self.hwnd {
                            win32_window::restore_centered_window(
                                hwnd,
                                1200,
                                780,
                                self.settings.always_on_top,
                            );
                        }
                    }
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
            });

        // Left ShareX-style Sidebar
        egui::SidePanel::left("rustyshare_sidebar")
            .exact_width(225.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(palette.sidebar_bg)
                    .stroke(egui::Stroke::new(1.0_f32, palette.card_border))
                    .inner_margin(egui::Margin::symmetric(10, 8)),
            )
            .show(ctx, |ui| {
                let is_rec = self.recorder.is_recording();
                let has_last_region = self.last_capture_region.is_some();
                if let Some(ev) = render_sidebar(
                    ui,
                    &palette,
                    &self.dashboard_page,
                    &mut self.settings,
                    is_rec,
                    &mut self.capture_delay_secs,
                    has_last_region,
                ) {
                    match ev {
                        SidebarEvent::CaptureRegion => {
                            self.schedule_or_open_capture_overlay(
                                ctx,
                                CaptureOverlayPurpose::SnapshotAnnotate,
                            );
                        }
                        SidebarEvent::RepeatLastRegion => {
                            if let Some(rect) = self.last_capture_region {
                                self.capture_non_interactive(ctx, "region", Some(rect), None);
                            }
                        }
                        SidebarEvent::CaptureFullscreen => {
                            self.capture_non_interactive(ctx, "fullscreen", None, None);
                        }
                        SidebarEvent::CaptureActiveWindow => {
                            self.capture_non_interactive(ctx, "active_window", None, None);
                        }
                        SidebarEvent::OcrRegion => {
                            self.schedule_or_open_capture_overlay(
                                ctx,
                                CaptureOverlayPurpose::OcrRegion,
                            );
                        }
                        SidebarEvent::ColorPicker => {
                            self.open_capture_overlay(ctx, CaptureOverlayPurpose::ColorPicker);
                        }
                        SidebarEvent::RecordVideoRegion => {
                            self.schedule_or_open_capture_overlay(
                                ctx,
                                CaptureOverlayPurpose::PickVideoRegion,
                            );
                        }
                        SidebarEvent::RecordVideoFullscreen => {
                            let rect = get_primary_monitor_rect();
                            self.begin_video_recording(ctx, rect, None);
                        }
                        SidebarEvent::RecordGifRegion => {
                            self.schedule_or_open_capture_overlay(
                                ctx,
                                CaptureOverlayPurpose::PickGifRegion,
                            );
                        }
                        SidebarEvent::StopRecording => {
                            self.stop_active_recording(ctx);
                        }
                        SidebarEvent::OpenImageEditor => {
                            if self.editor.is_some() {
                                self.dashboard_page = DashboardPage::Editor;
                            } else if let Some(latest) = self.history.latest_image().cloned() {
                                self.open_image_file_in_editor(ctx, &latest.file_path);
                            } else {
                                self.open_capture_overlay(
                                    ctx,
                                    CaptureOverlayPurpose::SnapshotAnnotate,
                                );
                            }
                        }
                        SidebarEvent::OpenScreenshotsFolder => {
                            let _ = std::fs::create_dir_all(&self.settings.output_directory);
                            win32_window::open_path_in_explorer(&self.settings.output_directory);
                        }
                        SidebarEvent::OpenAbout => {
                            self.show_about_dialog = true;
                        }
                        SidebarEvent::Navigate(page) => {
                            if let DashboardPage::History(filter) = page {
                                self.history_grid.active_filter = filter;
                            }
                            self.dashboard_page = page;
                        }
                        SidebarEvent::SaveSettings => {
                            let _ = self.settings.save();
                        }
                    }
                }
            });

        // Main Workspace Area
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette.window_bg)
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(ctx, |ui| match self.dashboard_page.clone() {
                DashboardPage::Home => {
                    if let Some(ev) = render_home_shortcuts_card(
                        ui,
                        &palette,
                        &self.settings,
                        self.hotkey_mgr.as_ref(),
                        self.history.entries().len(),
                    ) {
                        match ev {
                            HomeViewEvent::TriggerAction(action) => {
                                self.handle_hotkey_action(ctx, action);
                            }
                            HomeViewEvent::OpenHotkeySettings => {
                                self.dashboard_page = DashboardPage::Hotkeys;
                            }
                            HomeViewEvent::OpenHistory => {
                                self.history_grid.active_filter = MediaFilter::All;
                                self.dashboard_page = DashboardPage::History(MediaFilter::All);
                            }
                        }
                    }
                }
                DashboardPage::History(_) => {
                    if let Some(ev) = self.history_grid.render(ui, ctx, &palette, &self.history) {
                        self.handle_history_event(ctx, ev);
                    }
                }
                DashboardPage::Viewer(_) => {
                    if let Some(mut viewer) = self.viewer.take() {
                        let ev = viewer.render(ui, ctx, &palette);
                        match ev {
                            None => self.viewer = Some(viewer),
                            Some(MediaViewerEvent::BackToHistory) => {
                                self.dashboard_page =
                                    DashboardPage::History(self.history_grid.active_filter);
                            }
                            Some(MediaViewerEvent::NavigateDelta(delta)) => {
                                let entries = self.history.entries();
                                if let Some(cur_pos) =
                                    entries.iter().position(|e| e.id == viewer.entry.id)
                                {
                                    let len = entries.len() as isize;
                                    let next_idx = ((cur_pos as isize + delta).rem_euclid(len)) as usize;
                                    let next_entry = entries[next_idx].clone();
                                    let next_id = next_entry.id.clone();
                                    self.viewer = Some(MediaViewerState::open(ctx, next_entry));
                                    self.dashboard_page = DashboardPage::Viewer(next_id);
                                } else {
                                    self.viewer = Some(viewer);
                                }
                            }
                            Some(MediaViewerEvent::EditImageFile(path)) => {
                                self.open_image_file_in_editor(ctx, &path);
                            }
                            Some(MediaViewerEvent::EditFrameImage(img)) => {
                                self.open_raw_image_in_editor(ctx, img);
                            }
                            Some(MediaViewerEvent::OcrImage(img)) => {
                                let label = viewer.entry.file_name.clone();
                                self.ocr_dialog.run_on_image_with_prefs(
                                    label,
                                    img,
                                    self.settings.ocr_language.as_deref(),
                                    self.settings.ocr_auto_copy,
                                );
                                self.viewer = Some(viewer);
                            }
                            Some(MediaViewerEvent::CopyImage(img)) => {
                                let _ = copy_image_to_clipboard(&img);
                                self.set_status("Copied image to clipboard");
                                self.viewer = Some(viewer);
                            }
                            Some(MediaViewerEvent::CopyPath(path)) => {
                                let _ = copy_text_to_clipboard(&path.to_string_lossy());
                                self.set_status("Copied file path");
                                self.viewer = Some(viewer);
                            }
                            Some(MediaViewerEvent::OpenExternal(path)) => {
                                win32_window::open_path_default(&path);
                                self.viewer = Some(viewer);
                            }
                            Some(MediaViewerEvent::DeleteEntry(id)) => {
                                let _ = self.history.remove_entry(&id, true);
                                self.dashboard_page =
                                    DashboardPage::History(self.history_grid.active_filter);
                            }
                        }
                    } else {
                        self.dashboard_page = DashboardPage::History(MediaFilter::All);
                    }
                }
                DashboardPage::Editor => {
                    if let Some(mut editor) = self.editor.take() {
                        match editor.render(ui, ctx, &palette) {
                            EditorAction::None => {
                                self.editor = Some(editor);
                            }
                            EditorAction::CopyToClipboard => {
                                let rendered = editor.document.render_flattened();
                                let _ = copy_image_to_clipboard(&rendered);
                                self.set_status("Copied annotated image to clipboard");
                                self.editor = Some(editor);
                            }
                            EditorAction::Ocr => {
                                let rendered = editor.document.render_flattened();
                                let label = editor
                                    .source_file_path
                                    .as_ref()
                                    .and_then(|p| p.file_name())
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("Edited Image")
                                    .to_string();
                                self.ocr_dialog.run_on_image_with_prefs(
                                    label,
                                    rendered,
                                    self.settings.ocr_language.as_deref(),
                                    self.settings.ocr_auto_copy,
                                );
                                self.editor = Some(editor);
                            }
                            EditorAction::Save => {
                                let rendered = editor.document.render_flattened();
                                if let Some(ref existing_path) = editor.source_file_path {
                                    if let Err(err) = save_image_to_file(
                                        &rendered,
                                        existing_path,
                                        self.settings.image_format,
                                    ) {
                                        self.set_status(format!("Save failed: {err}"));
                                    } else {
                                        let thumb_name = format!(
                                            "{}_thumb.png",
                                            existing_path
                                                .file_stem()
                                                .and_then(|s| s.to_str())
                                                .unwrap_or("edit")
                                        );
                                        let thumb_path = crate::capture::generate_thumbnail(
                                            &rendered,
                                            &AppSettings::thumbnails_directory().join(thumb_name),
                                            480,
                                            300,
                                        )
                                        .ok();
                                        if let Ok(Some(updated)) = self.history.refresh_entry_file(
                                            existing_path,
                                            rendered.width(),
                                            rendered.height(),
                                            thumb_path,
                                        ) {
                                            self.history_grid.invalidate_texture(&updated.id);
                                        }
                                        let _ = copy_image_to_clipboard(&rendered);
                                        self.set_status("Saved edited image");
                                        self.dashboard_page =
                                            DashboardPage::History(MediaFilter::All);
                                    }
                                } else {
                                    match self.save_snapshot_image(&rendered, true, true) {
                                        Ok(entry) => {
                                            self.set_status(format!("Saved {}", entry.file_name));
                                            self.dashboard_page =
                                                DashboardPage::History(MediaFilter::All);
                                        }
                                        Err(err) => {
                                            self.set_status(format!("Save failed: {err}"));
                                            self.editor = Some(editor);
                                        }
                                    }
                                }
                            }
                            EditorAction::SaveAs => {
                                let rendered = editor.document.render_flattened();
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("PNG Image", &["png"])
                                    .add_filter("JPEG Image", &["jpg", "jpeg"])
                                    .save_file()
                                {
                                    let fmt = if path
                                        .extension()
                                        .and_then(|e| e.to_str())
                                        .is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"))
                                    {
                                        crate::config::ImageFormatSetting::Jpeg { quality: 92 }
                                    } else {
                                        crate::config::ImageFormatSetting::Png
                                    };
                                    if save_image_to_file(&rendered, &path, fmt).is_ok() {
                                        let entry = HistoryEntry::new(
                                            path,
                                            None,
                                            MediaKind::Image,
                                            rendered.width(),
                                            rendered.height(),
                                            None,
                                        );
                                        let _ = self.history.add_entry(entry);
                                        self.set_status("Saved edited copy");
                                    }
                                }
                                self.editor = Some(editor);
                            }
                            EditorAction::Cancel => {
                                self.dashboard_page = DashboardPage::History(MediaFilter::All);
                            }
                        }
                    } else {
                        self.dashboard_page = DashboardPage::History(MediaFilter::All);
                    }
                }
                DashboardPage::Hotkeys => {
                    if self.hotkeys_view.render(
                        ui,
                        ctx,
                        &palette,
                        &mut self.settings,
                        self.hotkey_mgr.as_ref(),
                    ) {
                        let _ = self.settings.save();
                        if let Some(ref mut mgr) = self.hotkey_mgr {
                            mgr.reload(&self.settings.hotkeys);
                        }
                        self.set_status("Hotkeys updated");
                    }
                }
                DashboardPage::Settings => {
                    let ipc_up = self.ipc_server.is_some();
                    if let Some(ev) =
                        self.settings_view
                            .render(ui, &palette, &mut self.settings, ipc_up)
                    {
                        match ev {
                            SettingsEvent::Saved => {
                                let _ = self.settings.save();
                                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(
                                    if self.settings.always_on_top {
                                        WindowLevel::AlwaysOnTop
                                    } else {
                                        WindowLevel::Normal
                                    },
                                ));
                                self.set_status("Settings saved");
                            }
                            SettingsEvent::ThemeChanged(mode) => {
                                self.palette = apply_theme(ctx, mode);
                                let _ = self.settings.save();
                                self.set_status("Theme updated");
                            }
                            SettingsEvent::IpcConfigChanged => {
                                let _ = self.settings.save();
                                self.reload_ipc_server(ctx);
                                self.set_status("MCP IPC settings updated");
                            }
                            SettingsEvent::CopyText(text) => {
                                let _ = copy_text_to_clipboard(&text);
                                self.set_status("Copied MCP config to clipboard");
                            }
                        }
                    }
                }
            });

        if let Some(toast) = render_about_dialog(ctx, &palette, &mut self.show_about_dialog) {
            self.set_status(toast);
        }
        if let Some(toast) = self.ocr_dialog.render(ctx, &palette, &mut self.settings) {
            self.set_status(toast);
        }

        render_bottom_center_toast(ctx, &palette, &mut self.status_message);
    }

    fn handle_history_event(&mut self, ctx: &egui::Context, ev: HistoryGridEvent) {
        match ev {
            HistoryGridEvent::OpenViewer(id) => {
                if let Some(entry) = self.history.find_by_id(&id).cloned() {
                    self.viewer = Some(MediaViewerState::open(ctx, entry));
                    self.dashboard_page = DashboardPage::Viewer(id);
                }
            }
            HistoryGridEvent::OpenEditor(id) => {
                if let Some(entry) = self.history.find_by_id(&id).cloned() {
                    self.open_image_file_in_editor(ctx, &entry.file_path);
                }
            }
            HistoryGridEvent::OcrItem(id) => {
                if let Some(entry) = self.history.find_by_id(&id).cloned() {
                    match image::open(&entry.file_path) {
                        Ok(img) => {
                            self.ocr_dialog.run_on_image_with_prefs(
                                entry.file_name,
                                img.to_rgba8(),
                                self.settings.ocr_language.as_deref(),
                                self.settings.ocr_auto_copy,
                            );
                        }
                        Err(err) => {
                            self.set_status(format!("Failed to load image for OCR: {err}"));
                        }
                    }
                }
            }
            HistoryGridEvent::CopyImage(id) => {
                if let Some(entry) = self.history.find_by_id(&id) {
                    if let Ok(img) = image::open(&entry.file_path) {
                        let _ = copy_image_to_clipboard(&img.to_rgba8());
                        self.set_status("Copied image to clipboard");
                    }
                }
            }
            HistoryGridEvent::CopyPath(id) => {
                if let Some(entry) = self.history.find_by_id(&id) {
                    let _ = copy_text_to_clipboard(&entry.file_path.to_string_lossy());
                    self.set_status("Copied file path to clipboard");
                }
            }
            HistoryGridEvent::RevealInExplorer(id) => {
                if let Some(entry) = self.history.find_by_id(&id) {
                    win32_window::reveal_file_in_explorer(&entry.file_path);
                }
            }
            HistoryGridEvent::DeleteItem { id, delete_file } => {
                let _ = self.history.remove_entry(&id, delete_file);
                self.history_grid.invalidate_texture(&id);
                self.set_status("Removed item from history");
            }
        }
    }
}

fn resolve_rect(rect: Option<CaptureRect>, monitor_index: Option<usize>) -> CaptureRect {
    if let Some(r) = rect {
        return r;
    }
    if let Some(idx) = monitor_index {
        let monitors = crate::capture::enumerate_monitors();
        if let Some(m) = monitors.get(idx) {
            return m.rect;
        }
    }
    get_primary_monitor_rect()
}

fn render_bottom_center_toast(
    ctx: &egui::Context,
    palette: &AppPalette,
    status_message: &mut Option<(String, Instant)>,
) {
    let Some((msg, ts)) = status_message.as_ref() else {
        return;
    };
    let elapsed = ts.elapsed();
    if elapsed >= Duration::from_secs(4) {
        *status_message = None;
        return;
    }

    ctx.request_repaint_after(Duration::from_millis(120));
    egui::Area::new(egui::Id::new("rustyshare_bottom_toast"))
        .order(egui::Order::Tooltip)
        .anchor(egui::Align2::CENTER_BOTTOM, egui::Vec2::new(0.0, -24.0))
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(palette.toolbar_bg)
                .stroke(egui::Stroke::new(1.2_f32, palette.accent))
                .corner_radius(egui::CornerRadius::same(18))
                .inner_margin(egui::Margin::symmetric(16, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (dot_rect, _) =
                            ui.allocate_exact_size(egui::Vec2::new(10.0, 10.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot_rect.center(), 4.5, palette.success);
                        ui.label(
                            RichText::new(msg)
                                .size(13.0)
                                .strong()
                                .color(palette.text_primary),
                        );
                    });
                });
        });
}

fn titlebar_icon_button(
    ui: &mut egui::Ui,
    palette: &AppPalette,
    icon: SidebarIcon,
    active: bool,
    danger_hover: bool,
    tooltip: &str,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::Vec2::new(30.0, 26.0), egui::Sense::click());
    let hovered = resp.hovered();
    let fill = if active {
        palette.accent
    } else if hovered && danger_hover {
        palette.danger
    } else if hovered {
        palette.hover_bg
    } else {
        Color32::TRANSPARENT
    };
    let fg = if active || (hovered && danger_hover) {
        Color32::WHITE
    } else {
        palette.text_primary
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(4), fill);
    if active {
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(4),
            egui::Stroke::new(1.0_f32, palette.accent),
            egui::StrokeKind::Inside,
        );
    } else if hovered && danger_hover {
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(4),
            egui::Stroke::new(1.0_f32, palette.danger),
            egui::StrokeKind::Inside,
        );
    } else if hovered {
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(4),
            egui::Stroke::new(1.0_f32, palette.card_border),
            egui::StrokeKind::Inside,
        );
    }
    let icon_rect = egui::Rect::from_center_size(rect.center(), egui::Vec2::new(16.0, 16.0));
    paint_sidebar_icon(ui.painter(), icon_rect, icon, fg);
    resp.on_hover_text(tooltip).clicked()
}

fn build_wake_fn(ctx: egui::Context, hwnd: Option<isize>) -> Arc<dyn Fn() + Send + Sync> {
    Arc::new(move || {
        ctx.request_repaint();
        if let Some(raw) = hwnd {
            win32_window::wake_hidden_window(raw);
        }
    })
}