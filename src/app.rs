use crate::audio::{sounds, AudioControlCmd, AUDIO_SAMPLE_RATE};
use crate::capture::{
    capture_active_window, capture_monitor, capture_primary_monitor, capture_rect,
    capture_scrolling_region_with_options, capture_virtual_screen, copy_image_to_clipboard,
    copy_file_to_clipboard, copy_text_to_clipboard, draw_cursor_onto_rgba, enumerate_monitors, enumerate_visible_windows,
    generate_thumbnail, get_cursor_screen_pos, get_foreground_window_meta, get_primary_monitor_rect,
    get_virtual_screen_rect, read_image_from_clipboard, read_text_from_clipboard, save_image_to_file,
    save_image_with_options, CaptureRect, ScrollingCaptureUpdate, ScrollingOptions,
};
use crate::config::settings::{DashboardPlacement, WindowLayout};
use crate::config::{
    AppSettings, FilenameContext, HotkeyAction, HotkeyTaskOverride, ImageFormatSetting, ThemePreset,
    TrayClickAction, WorkflowActionKind,
};
use crate::editor::rasterize_annotations;
use crate::history::{HistoryEntry, HistoryStore, MediaFilter, MediaKind};
use crate::hotkeys::HotkeyManager;
use crate::ipc::{IpcRequest, IpcResponse, IpcServer, PendingIpcCommand};
use crate::logging::set_crash_breadcrumb;
use crate::recording::{
    convert_mp4_to_gif, trim_mp4_clip, CompletedRecording, LiveDrawingStroke, PostProcessResult,
    RecordingManager, RecordingMode,
};
use crate::tools::{
    apply_effect_layer, apply_effect_preset, apply_effect_stack, check_github_latest_release,
    combine_images, create_thumbnail_image, decode_qr_from_image, reverse_image_search_url,
    CombineDirection, ImageEffectLayer, UpdateCheckInfo, WatermarkCorner,
};
use crate::tray::{TrayAction, TrayClickKind, TrayController};
use crate::ui::about_dialog::render_about_dialog;
use crate::ui::capture_overlay::{CaptureOverlayPurpose, CaptureOverlayState, OverlayOutcome};
use crate::ui::capture_toast::{
    CaptureToastEvent, CaptureToastManager, NOTIFICATION_WINDOW_HEIGHT, NOTIFICATION_WINDOW_WIDTH,
};
use crate::ui::editor_canvas::{AnnotationEditorState, EditorAction};
use crate::ui::history_view::{HistoryGridEvent, HistoryGridState};
use crate::ui::home_view::{render_home_shortcuts_card, HomeViewEvent};
use crate::ui::hotkeys_view::HotkeysViewState;
use crate::ui::icons::{
    paint_rustyshare_emblem, paint_sidebar_icon, paint_theme_icon, paint_theme_mode_badge,
    SidebarIcon, ThemeIcon,
};
use crate::ui::theme_picker::{show_theme_popup, ThemePopupAction};
use crate::ui::media_viewer::{MediaViewerEvent, MediaViewerState};
use crate::ui::ocr_dialog::OcrDialogState;
use crate::ui::pinned_window::{PinnedManagerEvent, PinnedSnipManager};
use crate::ui::recording_border::RecordingBorderOverlay;
use crate::ui::recording_hud::{
    render_live_drawing_overlay, render_recording_countdown, render_recording_hud, CountdownEvent,
    RecordingHudEvent, RecordingHudUiState,
};
use crate::ui::settings_view::{SettingsEvent, SettingsViewState};
use crate::ui::sidebar::{render_sidebar, DashboardPage, SidebarEvent};
use crate::ui::tools_view::{ToolsTab, ToolsViewEvent, ToolsViewState};
use crate::ui::win32_dragdrop;
use crate::ui::win32_window;
use crate::ui::window_layout::{remember_dialog, show_dialog};
use crate::ui::{apply_theme_with_custom, configure_fonts, AppPalette};
use crate::ui::theme::with_usage_tip;
use crate::uploader::{
    delete_remote_url, download_url_to_file,
    format_uploaded_url, run_external_cli_action,
    shorten_url_with_credentials, upload_file_with_settings, OAuthProvider, UploadOutcome,
    UploadQueueManager, UrlShortenerProvider, UrlShortenerSettings, WatchFolderTracker,
};
use crate::uploader::http_client::{track_upload, UploadTransfer};
use crate::uploader::oauth::OAuthSession;
use crate::uploader::queue::UploadPreferences;
use crossbeam_channel::{Receiver, Sender};
use egui::{Color32, RichText, ViewportCommand, WindowLevel};
use image::RgbaImage;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

enum BackgroundJobResult {
    Uploaded {
        queue_id: String,
        entry_id: String,
        copy_url: bool,
        preferences: UploadPreferences,
        outcome: Result<UploadOutcome, String>,
    },
    UrlDownloaded {
        url: String,
        result: Result<PathBuf, String>,
    },
    OAuthCompleted {
        provider: OAuthProvider,
        result: Result<OAuthSession, String>,
    },
    OAuthRefreshed {
        provider: OAuthProvider,
        previous_token: String,
        session: OAuthSession,
    },
    UpdateChecked(Result<UpdateCheckInfo, String>),
    UpdateDownloaded(Result<PathBuf, String>),
    FfmpegInstalled(Result<PathBuf, String>),
    FolderArchived(Result<PathBuf, String>),
    TrimmedMp4(Result<PostProcessResult, String>),
    ExportedGif(Result<PostProcessResult, String>),
    ShortenedClipboardUrl(Result<String, String>),
    RemoteDeleted(Result<String, String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowMode {
    HiddenInTray,
    MainDashboard,
    CaptureOverlay,
    CaptureNotification,
    RecordingCountdown,
    RecordingHud,
}

struct PendingVideoCountdown {
    rect: CaptureRect,
    max_duration_secs: Option<f64>,
    total_secs: u32,
    start_at: Instant,
}

/// An upload awaiting confirmation, including the destination shown to the user.
struct PendingUpload {
    entry_id: String,
    file_path: PathBuf,
    copy_url: bool,
    provider: crate::uploader::UploaderProvider,
    preferences: UploadPreferences,
}

struct ViewDumpState {
    out_dir: PathBuf,
    step_idx: usize,
    frames_in_step: u32,
    waiting_screenshot: bool,
    requested_at: Instant,
    sample_id: String,
    sample_img_path: PathBuf,
    sample_img: RgbaImage,
    sample_video_entry: Option<HistoryEntry>,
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
    tools_view: ToolsViewState,
    ocr_dialog: OcrDialogState,
    pinned_snips: PinnedSnipManager,
    capture_toast: CaptureToastManager,
    scrolling_rx: Option<Receiver<ScrollingCaptureUpdate>>,
    scrolling_preview: Option<(RgbaImage, egui::TextureHandle)>,
    auto_capture_region: Option<CaptureRect>,
    auto_capture_next_at: Option<Instant>,
    auto_capture_count: u32,
    show_about_dialog: bool,
    /// Whether the titlebar theme-preset dropdown is open.
    theme_menu_open: bool,
    /// Screen rect of the titlebar theme button, used to anchor the dropdown.
    theme_menu_anchor: Option<egui::Rect>,
    available_update: Option<UpdateCheckInfo>,
    update_downloading: bool,
    ffmpeg_installing: bool,
    downloaded_update: Option<PathBuf>,
    tray: Option<TrayController>,
    hotkey_mgr: Option<HotkeyManager>,
    recorder: RecordingManager,
    pending_recording_stop_reply: Option<Sender<IpcResponse>>,
    recording_border: Option<RecordingBorderOverlay>,
    recording_hud_ui: RecordingHudUiState,
    pending_video_countdown: Option<PendingVideoCountdown>,
    last_hud_size: (u32, u32),
    ipc_server: Option<IpcServer>,
    ipc_tx: Sender<PendingIpcCommand>,
    ipc_rx: Receiver<PendingIpcCommand>,
    ui_wake_fn: Arc<dyn Fn() + Send + Sync>,
    is_hidden_in_tray: Arc<AtomicBool>,
    force_exit_requested: Arc<AtomicBool>,
    show_window_requested: Arc<AtomicBool>,
    show_window_waiter: Option<win32_window::ShowWindowWaiter>,
    status_message: Option<(String, Instant)>,
    capture_delay_secs: u64,
    pending_delayed_capture: Option<(Instant, CaptureOverlayPurpose)>,
    last_capture_region: Option<CaptureRect>,
    active_live_draw_stroke: Arc<Mutex<Option<LiveDrawingStroke>>>,
    active_hotkey_override: Option<HotkeyTaskOverride>,
    bg_job_tx: Sender<BackgroundJobResult>,
    bg_job_rx: Receiver<BackgroundJobResult>,
    upload_queue: UploadQueueManager,
    pending_uploads: std::collections::VecDeque<PendingUpload>,
    upload_results: std::collections::VecDeque<(String, String)>,
    watch_tracker: WatchFolderTracker,
    next_watch_poll_at: Instant,
    next_history_check_at: Instant,
    exiting: bool,
    initial_hide_applied: bool,
    initial_dashboard_placement_applied: bool,
    is_dashboard_maximized: bool,
    saved_window_layout: WindowLayout,
    next_window_layout_save: Instant,
    overlay_opened_from_dashboard: bool,
    upload_text_modal: Option<String>,
    upload_url_modal: Option<String>,
    oauth_modal: Option<(OAuthProvider, String, String)>,
    after_capture_menu: Option<(HistoryEntry, RgbaImage)>,
    pending_startup_cli: Option<(bool, PathBuf)>,
    dump_views: Option<ViewDumpState>,
}

impl RustyShareApp {
    fn open_media_viewer(&mut self, ctx: &egui::Context, entry: HistoryEntry) {
        self.viewer = Some(MediaViewerState::open_with_audio_volume(
            ctx,
            entry,
            self.settings.audio_playback_volume,
        ));
    }

    /// Initializes the full RustyShare GUI + tray application state.
    pub fn new(cc: &eframe::CreationContext<'_>, start_minimized_override: bool) -> Self {
        let mut settings = AppSettings::load();
        let saved_window_layout = settings.window_layout.clone();
        let is_dashboard_maximized = saved_window_layout.dashboard.is_none_or(|d| d.maximized);
        if start_minimized_override {
            settings.start_minimized_to_tray = true;
        }
        configure_fonts(&cc.egui_ctx);
        let palette = apply_theme_with_custom(&cc.egui_ctx, settings.active_theme_preset(), Some(&settings.custom_theme));
        let hwnd = win32_window::extract_hwnd(cc);

        let is_hidden_in_tray = Arc::new(AtomicBool::new(settings.start_minimized_to_tray));
        let force_exit_requested = Arc::new(AtomicBool::new(false));
        let ui_wake_fn = build_ui_wake_fn(cc.egui_ctx.clone(), hwnd, Arc::clone(&is_hidden_in_tray));
        let show_window_requested = Arc::new(AtomicBool::new(false));
        let show_window_waiter = win32_window::ShowWindowEvent::create_default().and_then(|ev| {
            let flag = Arc::clone(&show_window_requested);
            let wake = Arc::clone(&ui_wake_fn);
            ev.spawn_waiter(move || {
                flag.store(true, Ordering::Release);
                wake();
            })
        });
        let hidden_flag_for_tray = Arc::clone(&is_hidden_in_tray);
        let exit_flag_for_tray = Arc::clone(&force_exit_requested);
        let ctx_for_tray = cc.egui_ctx.clone();
        let tray_wake_fn = Arc::clone(&ui_wake_fn);
        let tray = match TrayController::new(move |is_exit| {
            if is_exit {
                exit_flag_for_tray.store(true, Ordering::SeqCst);
                if let Some(raw) = hwnd {
                    if hidden_flag_for_tray.load(Ordering::Acquire)
                        && !win32_window::is_window_visible(raw)
                    {
                        win32_window::park_hidden_window_offscreen(raw);
                    }
                    win32_window::wake_hidden_window(raw);
                    win32_window::post_close_message(raw);
                }
                ctx_for_tray.request_repaint();
                thread::spawn(|| {
                    thread::sleep(Duration::from_millis(650));
                    log::warn!("Tray Exit watchdog forcing clean exit");
                    std::process::exit(0);
                });
            } else {
                tray_wake_fn();
            }
        }) {
            Ok(t) => Some(t),
            Err(err) => {
                log::warn!("Tray initialization failed: {err}");
                None
            }
        };
        let hk_wake_fn = Arc::clone(&ui_wake_fn);
        let hotkey_mgr = match HotkeyManager::new_with_wake(&settings.hotkeys, move || {
            hk_wake_fn();
        }) {
            Ok(m) => Some(m),
            Err(err) => {
                log::warn!("Global hotkey initialization failed: {err}");
                None
            }
        };

        let (ipc_tx, ipc_rx) = crossbeam_channel::unbounded::<PendingIpcCommand>();
        let ipc_server = if settings.mcp_ipc_enabled {
            match IpcServer::start(settings.mcp_ipc_port, ipc_tx.clone(), Arc::clone(&ui_wake_fn)) {
                Ok(srv) => Some(srv),
                Err(err) => {
                    log::warn!("Failed to start MCP IPC server: {err}");
                    None
                }
            }
        } else {
            None
        };

        let initial_mode = if settings.start_minimized_to_tray {
            WindowMode::HiddenInTray
        } else {
            WindowMode::MainDashboard
        };
        log::info!(
            "RustyShareApp initialized: hwnd={:?}, initial_mode={:?}, tray_ok={}, hotkeys_ok={}, ipc_ok={}, history_count={}",
            hwnd,
            initial_mode,
            tray.is_some(),
            hotkey_mgr.is_some(),
            ipc_server.is_some(),
            0usize
        );

        let mut ocr_dialog = OcrDialogState::new();
        ocr_dialog.set_preferred_language(settings.ocr_language.clone());
        let (bg_job_tx, bg_job_rx) = crossbeam_channel::unbounded::<BackgroundJobResult>();
        if settings.check_updates_on_startup {
            let tx_upd = bg_job_tx.clone();
            let wake = Arc::clone(&ui_wake_fn);
            thread::spawn(move || {
                let res = check_github_latest_release("fmoghaddampoor/RustyShare");
                send_bg_job(&tx_upd, &wake, BackgroundJobResult::UpdateChecked(res));
            });
        }
        let cli_args: Vec<String> = std::env::args().collect();
        let pending_startup_cli = parse_startup_cli_action(&cli_args);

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
            tools_view: ToolsViewState::new(),
            ocr_dialog,
            pinned_snips: PinnedSnipManager::new(),
            capture_toast: CaptureToastManager::new(),
            scrolling_rx: None,
            scrolling_preview: None,
            auto_capture_region: None,
            auto_capture_next_at: None,
            auto_capture_count: 0,
            show_about_dialog: false,
            theme_menu_open: false,
            theme_menu_anchor: None,
            pending_uploads: Default::default(),
            upload_results: Default::default(),
            available_update: None,
            update_downloading: false,
            ffmpeg_installing: false,
            downloaded_update: None,
            tray,
            hotkey_mgr,
            recorder: RecordingManager::new(),
            pending_recording_stop_reply: None,
            recording_border: None,
            recording_hud_ui: RecordingHudUiState::new(),
            pending_video_countdown: None,
            last_hud_size: (0, 0),
            ipc_server,
            ipc_tx,
            ipc_rx,
            ui_wake_fn,
            is_hidden_in_tray,
            force_exit_requested,
            show_window_requested,
            show_window_waiter,
            status_message: None,
            capture_delay_secs: 0,
            pending_delayed_capture: None,
            last_capture_region: None,
            active_live_draw_stroke: Arc::new(Mutex::new(None)),
            active_hotkey_override: None,
            bg_job_tx,
            bg_job_rx,
            upload_queue: UploadQueueManager::new(),
            watch_tracker: WatchFolderTracker::new(),
            next_watch_poll_at: Instant::now() + Duration::from_secs(2),
            next_history_check_at: Instant::now() + Duration::from_secs(2),
            exiting: false,
            initial_hide_applied: false,
            initial_dashboard_placement_applied: false,
            is_dashboard_maximized,
            saved_window_layout,
            next_window_layout_save: Instant::now(),
            overlay_opened_from_dashboard: false,
            upload_text_modal: None,
            upload_url_modal: None,
            oauth_modal: None,
            after_capture_menu: None,
            pending_startup_cli,
            dump_views: None,
        }
    }

    /// Initializes an isolated RustyShare instance used solely for `--dump-views` screenshot visual QA.
    pub fn new_for_view_dump(cc: &eframe::CreationContext<'_>, out_dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&out_dir);
        let samples_dir = out_dir.join("_samples");
        let _ = std::fs::create_dir_all(&samples_dir);

        let settings = AppSettings::default();
        configure_fonts(&cc.egui_ctx);
        let palette = apply_theme_with_custom(&cc.egui_ctx, settings.active_theme_preset(), Some(&settings.custom_theme));
        let hwnd = win32_window::extract_hwnd(cc);

        let mut history = HistoryStore::load_from_path(out_dir.join("_dump_history.json"))
            .unwrap_or_else(|_| HistoryStore::load_default());

        let specs: [(&str, [u8; 3], [u8; 3], bool, Vec<&str>); 4] = [
            ("Sample_Dashboard_01.png", [30, 41, 59], [56, 189, 248], true, vec!["ui", "v0.1.8"]),
            ("Sample_Editor_Shot_02.png", [24, 34, 48], [242, 100, 25], false, vec!["editor"]),
            ("Sample_Terminal_Trace_03.png", [17, 24, 39], [48, 164, 108], false, vec!["logs"]),
            ("Sample_Dialog_Check_04.png", [39, 39, 42], [245, 166, 35], true, vec!["ocr", "qa"]),
        ];
        let mut first_id = String::new();
        let mut first_path = PathBuf::new();
        let mut first_img = RgbaImage::new(640, 360);

        for (idx, (name, bg, fg, fav, tags)) in specs.iter().enumerate() {
            let mut img = RgbaImage::new(640, 360);
            for y in 0..360u32 {
                for x in 0..640u32 {
                    let stripe = ((x + y) / 48) % 2 == 0;
                    let border = x < 4 || x >= 636 || y < 4 || y >= 356;
                    let card = (48..592).contains(&x) && (42..318).contains(&y);
                    let header = (48..592).contains(&x) && (42..86).contains(&y);
                    let px = if border || header {
                        image::Rgba([fg[0], fg[1], fg[2], 255])
                    } else if card {
                        let tone = if stripe { 12u8 } else { 0u8 };
                        image::Rgba([
                            bg[0].saturating_add(tone + 16),
                            bg[1].saturating_add(tone + 18),
                            bg[2].saturating_add(tone + 20),
                            255,
                        ])
                    } else {
                        image::Rgba([bg[0], bg[1], bg[2], 255])
                    };
                    img.put_pixel(x, y, px);
                }
            }
            let p = samples_dir.join(name);
            let _ = img.save(&p);
            let mut entry = HistoryEntry::new(p.clone(), Some(p.clone()), MediaKind::Image, 640, 360, None);
            entry.favorite = *fav;
            entry.tags = tags.iter().map(|s| s.to_string()).collect();
            let id = entry.id.clone();
            let _ = history.add_entry(entry);
            if idx == 0 {
                first_id = id;
                first_path = p;
                first_img = img;
            }
        }

        let sample_video_path = samples_dir.join("Sample_Recorded_Clip_05.mp4");
        let sample_video_path_bg = sample_video_path.clone();
        let video_res = thread::Builder::new()
            .name("rustyshare-dump-sample-mp4".to_string())
            .spawn(move || create_sample_video_with_waveform(&sample_video_path_bg))
            .ok()
            .and_then(|h| h.join().ok());
        let sample_video_entry = match video_res {
            Some(Ok(())) => Some(HistoryEntry::new(
                sample_video_path,
                None,
                MediaKind::Video,
                640,
                360,
                Some(1.5),
            )),
            Some(Err(err)) => {
                log::warn!("Failed creating dump-views sample MP4: {err}");
                None
            }
            None => {
                log::warn!("Sample MP4 creation thread failed to complete");
                None
            }
        };

        let (_ipc_tx, ipc_rx) = crossbeam_channel::unbounded::<PendingIpcCommand>();
        let (bg_job_tx, bg_job_rx) = crossbeam_channel::unbounded::<BackgroundJobResult>();
        let is_hidden_in_tray = Arc::new(AtomicBool::new(false));
        let ui_wake_fn = build_ui_wake_fn(cc.egui_ctx.clone(), hwnd, Arc::clone(&is_hidden_in_tray));
        let mut ocr_dialog = OcrDialogState::new();
        ocr_dialog.set_preferred_language(settings.ocr_language.clone());

        Self {
            hwnd,
            mode: WindowMode::MainDashboard,
            dashboard_page: DashboardPage::Home,
            settings,
            palette,
            history,
            history_grid: HistoryGridState::new(),
            viewer: None,
            editor: None,
            overlay: None,
            settings_view: SettingsViewState::new(),
            hotkeys_view: HotkeysViewState::new(),
            tools_view: ToolsViewState::new(),
            ocr_dialog,
            pinned_snips: PinnedSnipManager::new(),
            capture_toast: CaptureToastManager::new(),
            scrolling_rx: None,
            scrolling_preview: None,
            auto_capture_region: None,
            auto_capture_next_at: None,
            auto_capture_count: 0,
            show_about_dialog: false,
            theme_menu_open: false,
            theme_menu_anchor: None,
            pending_uploads: Default::default(),
            upload_results: Default::default(),
            available_update: None,
            update_downloading: false,
            ffmpeg_installing: false,
            downloaded_update: None,
            tray: None,
            hotkey_mgr: None,
            recorder: RecordingManager::new(),
            pending_recording_stop_reply: None,
            recording_border: None,
            recording_hud_ui: RecordingHudUiState::new(),
            pending_video_countdown: None,
            last_hud_size: (0, 0),
            ipc_server: None,
            ipc_tx: _ipc_tx,
            ipc_rx,
            ui_wake_fn,
            is_hidden_in_tray,
            force_exit_requested: Arc::new(AtomicBool::new(false)),
            show_window_requested: Arc::new(AtomicBool::new(false)),
            show_window_waiter: None,
            status_message: None,
            capture_delay_secs: 0,
            pending_delayed_capture: None,
            last_capture_region: None,
            active_live_draw_stroke: Arc::new(Mutex::new(None)),
            active_hotkey_override: None,
            bg_job_tx,
            bg_job_rx,
            upload_queue: UploadQueueManager::new(),
            watch_tracker: WatchFolderTracker::new(),
            next_watch_poll_at: Instant::now() + Duration::from_secs(60),
            next_history_check_at: Instant::now() + Duration::from_secs(60),
            exiting: false,
            initial_hide_applied: true,
            initial_dashboard_placement_applied: true,
            is_dashboard_maximized: false,
            saved_window_layout: WindowLayout::default(),
            next_window_layout_save: Instant::now(),
            overlay_opened_from_dashboard: false,
            upload_text_modal: None,
            upload_url_modal: None,
            oauth_modal: None,
            after_capture_menu: None,
            pending_startup_cli: None,
            dump_views: Some(ViewDumpState {
                out_dir,
                step_idx: 0,
                frames_in_step: 0,
                waiting_screenshot: false,
                requested_at: Instant::now(),
                sample_id: first_id,
                sample_img_path: first_path,
                sample_img: first_img,
                sample_video_entry,
            }),
        }
    }

    fn set_status(&mut self, msg: impl Into<String>) {
        self.status_message = Some((msg.into(), Instant::now()));
    }

    fn poll_background_events(&mut self, ctx: &egui::Context) {
        if self.upload_queue.active_count() > 0 && self.mode != WindowMode::HiddenInTray {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
        if let Some((is_upload, path)) = self.pending_startup_cli.take() {
            if is_upload {
                match self.ingest_external_file(&path, true) {
                    Ok(entry) => {
                        self.set_status(format!("Uploading {}", entry.file_name));
                    }
                    Err(err) => {
                        self.set_status(format!("Upload failed: {err}"));
                    }
                }
            } else {
                self.open_image_file_in_editor(ctx, &path);
            }
        }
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

        if self.mode == WindowMode::MainDashboard && Instant::now() >= self.next_history_check_at {
            self.next_history_check_at = Instant::now() + Duration::from_secs(2);
            if self.history.reload_if_modified() {
                ctx.request_repaint();
            }
        }

        if self.show_window_requested.swap(false, Ordering::AcqRel) {
            self.show_dashboard(ctx, self.dashboard_page.clone());
            if let Some(hwnd) = self.hwnd {
                win32_window::bring_to_foreground(hwnd);
            }
        }

        if let (Some(region), Some(next_at)) = (self.auto_capture_region, self.auto_capture_next_at) {
            if Instant::now() >= next_at {
                let interval = Duration::from_secs(self.settings.auto_capture_interval_secs.max(1));
                self.auto_capture_next_at = Some(Instant::now() + interval);
                if let Ok((entry, _img)) = self.capture_snapshot_with_image(
                    "region",
                    Some(region),
                    None,
                    false,
                    &[],
                ) {
                    self.auto_capture_count += 1;
                    self.set_status(format!(
                        "Auto Capture #{}: {}",
                        self.auto_capture_count, entry.file_name
                    ));
                }
            }
            ctx.request_repaint_after(Duration::from_millis(250));
        }

        if let Some(rx) = self.scrolling_rx.take() {
            let mut completed_img = None;
            let mut failed_msg = None;
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    ScrollingCaptureUpdate::Progress { frames } => {
                        self.set_status(format!(
                            "Scrolling capture: {frames} frame(s)... (Esc to finish)"
                        ));
                    }
                    ScrollingCaptureUpdate::Completed(img) => {
                        completed_img = Some(img);
                    }
                    ScrollingCaptureUpdate::Failed(err) => {
                        failed_msg = Some(err);
                    }
                }
            }
            if let Some(img) = completed_img {
                if self.settings.scroll_preview {
                    let thumb = image::imageops::thumbnail(&img, 1600, 4096);
                    let preview = egui::ColorImage::from_rgba_unmultiplied(
                        [thumb.width() as usize, thumb.height() as usize], thumb.as_raw(),
                    );
                    let texture = ctx.load_texture("scroll-preview", preview, egui::TextureOptions::LINEAR);
                    self.scrolling_preview = Some((img, texture));
                    self.show_dashboard(ctx, DashboardPage::History(MediaFilter::All));
                } else {
                    self.save_scrolling_capture(ctx, img);
                }
            } else if let Some(err) = failed_msg {
                self.set_status(format!("Scrolling capture failed: {err}"));
                self.show_dashboard(ctx, DashboardPage::History(MediaFilter::All));
            } else {
                self.scrolling_rx = Some(rx);
                ctx.request_repaint_after(Duration::from_millis(80));
            }
        }

        if let Some(finished) = self.recorder.poll_finished() {
            self.on_recording_finished(ctx, finished);
        }

        while let Ok(job) = self.bg_job_rx.try_recv() {
            match job {
                BackgroundJobResult::Uploaded {
                    queue_id,
                    entry_id,
                    copy_url,
                    preferences,
                    outcome,
                } => match outcome {
                    Ok(res) => {
                        self.upload_queue.mark_completed(
                            &queue_id,
                            res.final_url.clone(),
                            res.deletion_url.clone(),
                        );
                        if self.settings.play_capture_sound {
                            sounds::play_upload_done_with(
                                self.settings.custom_upload_sound_wav.as_deref(),
                            );
                        }
                        let _ = self.history.set_uploaded_result(
                            &entry_id,
                            res.final_url.clone(),
                            res.deletion_url.clone(),
                        );
                        if let Some(ref mut v) = self.viewer {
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
                            self.set_status(format!(
                                "Uploaded via {}: {}",
                                res.provider_name, res.final_url
                            ));
                        }
                        if preferences.after_upload.open_url_in_browser {
                            win32_window::open_url_in_browser(&res.final_url);
                        }
                        if preferences.after_upload.show_qr_after_upload {
                            self.tools_view.show_qr_for_text(&res.final_url);
                            self.show_dashboard(ctx, DashboardPage::Tools);
                        }
                        if preferences.after_upload.show_result {
                            self.upload_results.push_back((file_name.clone(), res.final_url));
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
                            continue;
                        }
                        if self.settings.play_capture_sound {
                            sounds::play_error_with(
                                self.settings.custom_error_sound_wav.as_deref(),
                            );
                        }
                        self.set_status(format!("Upload failed: {err}"));
                    }
                },
                BackgroundJobResult::UrlDownloaded { url, result } => match result {
                    Ok(path) => {
                        match self.ingest_external_file(&path, true) {
                            Ok(entry) => {
                                self.set_status(format!(
                                    "Downloaded & queued upload from {url}: {}",
                                    entry.file_name
                                ));
                            }
                            Err(err) => self.set_status(format!("Downloaded ingest error: {err}")),
                        }
                    }
                    Err(err) => self.set_status(format!("Download from URL failed: {err}")),
                },
                BackgroundJobResult::OAuthCompleted { provider, result } => match result {
                    Ok(session) => {
                        self.settings.uploader.oauth_access_token(provider).clone_from(&session.access_token);
                        self.settings.uploader.oauth_sessions.insert(provider, session);
                        let _ = self.settings.save();
                        self.set_status(format!("Connected {} OAuth account", provider.label()));
                    }
                    Err(err) => self.set_status(format!("{} OAuth failed: {err}", provider.label())),
                },
                BackgroundJobResult::OAuthRefreshed { provider, previous_token, session } => {
                    let token = self.settings.uploader.oauth_access_token(provider);
                    if *token == previous_token {
                        token.clone_from(&session.access_token);
                        self.settings.uploader.oauth_sessions.insert(provider, session);
                        let _ = self.settings.save();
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
                            self.set_status(format!(
                                "RustyShare v{} is up to date",
                                info.current_version
                            ));
                        }
                    }
                    Err(err) => self.set_status(format!("Update check failed: {err}")),
                },
                BackgroundJobResult::FfmpegInstalled(result) => {
                    self.ffmpeg_installing = false;
                    match result {
                        Ok(path) => {
                            self.settings.video.ffmpeg_custom_path = path.to_string_lossy().into_owned();
                            match self.settings.save() {
                                Ok(()) => self.set_status("FFmpeg installed and configured"),
                                Err(err) => self.set_status(format!("FFmpeg installed but settings could not be saved: {err}")),
                            }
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
                    self.open_media_viewer(ctx, entry.clone());
                    self.show_dashboard(ctx, DashboardPage::Viewer(entry.id));
                    self.set_status(format!("Exported trimmed MP4: {}", entry.file_name));
                }
                BackgroundJobResult::TrimmedMp4(Err(err)) => {
                    self.set_status(format!("Video trim failed: {err}"));
                }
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
                    self.open_media_viewer(ctx, entry.clone());
                    self.show_dashboard(ctx, DashboardPage::Viewer(entry.id));
                    self.set_status(format!("Exported GIF: {}", entry.file_name));
                }
                BackgroundJobResult::ExportedGif(Err(err)) => {
                    self.set_status(format!("GIF export failed: {err}"));
                }
                BackgroundJobResult::ShortenedClipboardUrl(result) => {
                    match result.and_then(|url| copy_text_to_clipboard(&url)) {
                        Ok(()) => self.set_status("Copied shortened URL"),
                        Err(err) => self.set_status(format!("Could not shorten clipboard URL: {err}")),
                    }
                }
                BackgroundJobResult::FolderArchived(result) => {
                    match result.and_then(|path| self.ingest_external_file(&path, true)) {
                        Ok(entry) => self.set_status(format!("Queued {}", entry.file_name)),
                        Err(err) => self.set_status(format!("Folder upload failed: {err}")),
                    }
                }
            }
        }

        if !self.settings.watch_folders.is_empty() {
            let now = Instant::now();
            if now >= self.next_watch_poll_at {
                self.next_watch_poll_at = now + Duration::from_millis(1500);
                let hits = self.watch_tracker.poll_new_files(&self.settings.watch_folders);
                for hit in hits {
                    self.process_watch_folder_hit(hit);
                }
            }
            if self.mode != WindowMode::HiddenInTray {
                let wait = self
                    .next_watch_poll_at
                    .saturating_duration_since(Instant::now())
                    .max(Duration::from_millis(250));
                ctx.request_repaint_after(wait);
            }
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
            let wf_ids = self
                .hotkey_mgr
                .as_ref()
                .map(|m| m.poll_triggered_workflows())
                .unwrap_or_default();
            for wf_id in wf_ids {
                self.handle_custom_workflow(ctx, &wf_id);
            }
        }

        while let Ok(cmd) = self.ipc_rx.try_recv() {
            if matches!(&cmd.request, IpcRequest::StopRecording)
                && self.pending_recording_stop_reply.is_none()
                && self.recorder.is_recording()
            {
                self.pending_recording_stop_reply = Some(cmd.reply_tx);
                self.stop_active_recording(ctx);
                continue;
            }
            let response = self.handle_ipc_request(ctx, cmd.request);
            let _ = cmd.reply_tx.send(response);
        }
    }

    fn handle_tray_action(&mut self, ctx: &egui::Context, action: TrayAction) {
        log::info!("TrayAction dispatched: {:?}", action);
        set_crash_breadcrumb(format!("tray_action:{action:?}"));
        match action {
            TrayAction::OpenDashboard => {
                self.show_dashboard(ctx, self.dashboard_page.clone());
                if let Some(hwnd) = self.hwnd {
                    win32_window::bring_to_foreground(hwnd);
                }
            }
            TrayAction::TrayClick(kind) => {
                let configured = match kind {
                    TrayClickKind::LeftClick => self.settings.tray_left_click,
                    TrayClickKind::MiddleClick => self.settings.tray_middle_click,
                    TrayClickKind::DoubleClick => self.settings.tray_double_click,
                };
                self.dispatch_tray_click_action(ctx, configured);
            }
            TrayAction::CaptureRegion => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::SnapshotAnnotate);
            }
            TrayAction::CaptureRegionLight => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::SnapshotLight);
            }
            TrayAction::PinRegion => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::PinRegion);
            }
            TrayAction::CaptureFullscreen => {
                self.capture_non_interactive(ctx, "fullscreen", None, None);
            }
            TrayAction::CaptureActiveWindow => {
                self.capture_non_interactive(ctx, "active_window", None, None);
            }
            TrayAction::ScrollingCapture => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::PickScrollingRegion);
            }
            TrayAction::ScreenRuler => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::ScreenRuler);
            }
            TrayAction::ScanQr => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::ScanQrRegion);
            }
            TrayAction::OpenTools => {
                self.show_dashboard(ctx, DashboardPage::Tools);
                if let Some(hwnd) = self.hwnd {
                    win32_window::bring_to_foreground(hwnd);
                }
            }
            TrayAction::OcrRegion => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::OcrRegion);
            }
            TrayAction::ColorPicker => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::ColorPicker);
            }
            TrayAction::UploadFile => {
                self.prompt_and_upload_file();
            }
            TrayAction::UploadClipboard => {
                self.upload_clipboard_content();
            }
            TrayAction::UploadText => {
                self.upload_text_modal = Some(String::new());
                self.show_dashboard(ctx, self.dashboard_page.clone());
                if let Some(hwnd) = self.hwnd {
                    win32_window::bring_to_foreground(hwnd);
                }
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
            TrayAction::RecordAudio => {
                self.begin_audio_recording(ctx);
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
                if let Some(hwnd) = self.hwnd {
                    win32_window::bring_to_foreground(hwnd);
                }
            }
            TrayAction::OpenSettings => {
                self.show_dashboard(ctx, DashboardPage::Settings);
                if let Some(hwnd) = self.hwnd {
                    win32_window::bring_to_foreground(hwnd);
                }
            }
            TrayAction::OpenAbout => {
                self.show_dashboard(ctx, self.dashboard_page.clone());
                self.show_about_dialog = true;
                if let Some(hwnd) = self.hwnd {
                    win32_window::bring_to_foreground(hwnd);
                }
            }
            TrayAction::Exit => {
                self.exit_application(ctx);
            }
        }
    }

    fn handle_hotkey_action(&mut self, ctx: &egui::Context, action: HotkeyAction) {
        if self.mode == WindowMode::CaptureOverlay
            && matches!(
                action,
                HotkeyAction::CaptureRegion
                    | HotkeyAction::OcrRegion
                    | HotkeyAction::RecordVideoRegion
                    | HotkeyAction::RecordGifRegion
            )
        {
            log::info!(
                "Ignoring {:?} hotkey while capture overlay is already active",
                action
            );
            return;
        }
        log::info!("HotkeyAction triggered: {:?}", action);
        set_crash_breadcrumb(format!("hotkey:{action:?}"));
        self.active_hotkey_override = self
            .settings
            .hotkeys
            .get(action)
            .task_override
            .clone()
            .filter(|ov| ov.enabled);
        match action {
            HotkeyAction::CaptureRegion => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::SnapshotAnnotate);
            }
            HotkeyAction::RepeatLastRegion => {
                if let Some(rect) = self.last_capture_region {
                    self.capture_non_interactive(ctx, "region", Some(rect), None);
                } else {
                    self.open_capture_overlay(ctx, CaptureOverlayPurpose::SnapshotAnnotate);
                }
            }
            HotkeyAction::CaptureFullscreen => {
                self.capture_non_interactive(ctx, "fullscreen", None, None);
            }
            HotkeyAction::CaptureMonitor => {
                self.capture_non_interactive(
                    ctx,
                    "monitor",
                    None,
                    Some(self.settings.capture_monitor_index),
                );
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
            HotkeyAction::RecordAudio => {
                self.begin_audio_recording(ctx);
            }
            HotkeyAction::StopRecording => {
                self.active_hotkey_override = None;
                self.stop_active_recording(ctx);
            }
            HotkeyAction::OpenLastInEditor => {
                self.active_hotkey_override = None;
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
            IpcRequest::StopRecording => IpcResponse::Error {
                message: if self.recorder.is_recording() {
                    "Recording is already being saved".to_string()
                } else {
                    "No active recording to stop".to_string()
                },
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
            IpcRequest::UploadFile { file_path } => match self.ingest_external_file(&file_path, true) {
                Ok(entry) => IpcResponse::Ok {
                    message: format!("Uploading {}", entry.file_name),
                    entry: Some(entry),
                    is_recording: self.recorder.is_recording(),
                    recording_mode: self.recorder.state().map(|s| s.mode),
                    output_path: Some(file_path),
                    elapsed_secs: None,
                },
                Err(message) => IpcResponse::Error { message },
            },
            IpcRequest::UploadFromBrowser { url } => {
                if self.settings.browser_extension_id.is_empty() || !crate::browser::is_web_url(&url) {
                    return IpcResponse::Error { message: "Browser uploads are not configured or the URL is invalid".into() };
                }
                self.spawn_upload_url_download(url);
                IpcResponse::Ok {
                    message: "Download queued in RustyShare".into(), entry: None,
                    is_recording: self.recorder.is_recording(), recording_mode: self.recorder.state().map(|state| state.mode),
                    output_path: None, elapsed_secs: None,
                }
            }
            IpcRequest::ReloadFromDisk => {
                let mut reloaded = AppSettings::load();
                reloaded.normalize_theme_preset();
                let theme_changed = reloaded.theme != self.settings.theme
                    || reloaded.active_theme_preset() != self.settings.active_theme_preset()
                    || reloaded.custom_theme != self.settings.custom_theme;
                let hotkeys_changed = reloaded.hotkeys != self.settings.hotkeys;
                self.settings = reloaded;
                if theme_changed {
                    self.palette = apply_theme_with_custom(
                        ctx,
                        self.settings.active_theme_preset(),
                        Some(&self.settings.custom_theme),
                    );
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
        log::info!(
            "show_dashboard(page={:?}, from_mode={:?})",
            page,
            self.mode
        );
        set_crash_breadcrumb(format!("show_dashboard:{page:?}"));
        self.dashboard_page = page;
        if self.mode == WindowMode::MainDashboard {
            ctx.request_repaint();
            return;
        }
        self.mode = WindowMode::MainDashboard;
        self.is_hidden_in_tray.store(false, Ordering::Release);
        ctx.send_viewport_cmd(ViewportCommand::Decorations(false));
        ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(egui::Vec2::new(800.0, 520.0)));
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if self.settings.always_on_top {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        }));
        if let Some(hwnd) = self.hwnd {
            win32_window::set_exclude_from_capture(hwnd, false);
        }
        self.restore_dashboard_placement();
        ctx.request_repaint();
    }

    fn restore_dashboard_placement(&mut self) {
        if let Some(hwnd) = self.hwnd {
            let saved = self.settings.window_layout.dashboard;
            if self.is_dashboard_maximized {
                if let Some(placement) = saved {
                    win32_window::place_dashboard(
                        hwnd,
                        placement.bounds,
                        true,
                        self.settings.always_on_top,
                    );
                } else {
                    win32_window::maximize_to_work_area(hwnd, self.settings.always_on_top);
                }
            } else if let Some(bounds) = saved
                .and_then(|placement| placement.restored_bounds)
                .filter(|bounds| !win32_window::bounds_fill_work_area(*bounds))
            {
                win32_window::place_dashboard(hwnd, bounds, false, self.settings.always_on_top);
            } else if let Some(bounds) = saved
                .map(|placement| placement.bounds)
                .filter(|bounds| !win32_window::bounds_fill_work_area(*bounds))
            {
                win32_window::place_dashboard(hwnd, bounds, false, self.settings.always_on_top);
            } else {
                win32_window::restore_centered_window(hwnd, 1200, 780, self.settings.always_on_top);
            }
        }
        self.initial_dashboard_placement_applied = true;
    }

    fn remember_dashboard_placement(&mut self) {
        if self.mode != WindowMode::MainDashboard || self.dump_views.is_some() {
            return;
        }
        let Some(raw) = self.hwnd else { return; };
        let Some(bounds) = win32_window::dashboard_bounds(raw) else {
            return;
        };
        // Windows can maximize the window on its own (Aero Snap, Win+Up, double-clicking the
        // native move loop). Treat that as maximized so the titlebar shows Restore and the
        // work-area rectangle never replaces the user's restored size.
        if win32_window::is_window_zoomed(raw) || win32_window::bounds_fill_work_area(bounds) {
            self.is_dashboard_maximized = true;
        }
        let previous = self.settings.window_layout.dashboard;
        self.settings.window_layout.dashboard = Some(DashboardPlacement {
            bounds,
            restored_bounds: if self.is_dashboard_maximized {
                previous
                    .and_then(|placement| placement.restored_bounds)
                    .filter(|bounds| !win32_window::bounds_fill_work_area(*bounds))
            } else {
                Some(bounds)
            },
            maximized: self.is_dashboard_maximized,
        });
    }

    fn set_dashboard_maximized(&mut self, maximized: bool) {
        self.remember_dashboard_placement();
        self.is_dashboard_maximized = maximized;
        if let Some(hwnd) = self.hwnd {
            if maximized {
                win32_window::maximize_to_work_area(hwnd, self.settings.always_on_top);
            } else if let Some(bounds) = self
                .settings
                .window_layout
                .dashboard
                .and_then(|placement| placement.restored_bounds)
                .filter(|bounds| !win32_window::bounds_fill_work_area(*bounds))
            {
                win32_window::place_dashboard(hwnd, bounds, false, self.settings.always_on_top);
            } else {
                win32_window::restore_centered_window(hwnd, 1200, 780, self.settings.always_on_top);
            }
        }
        self.remember_dashboard_placement();
    }

    fn save_window_layout(&mut self, ctx: &egui::Context, force: bool) {
        if self.dump_views.is_some() || self.settings.window_layout == self.saved_window_layout {
            return;
        }
        let now = Instant::now();
        if !force && now < self.next_window_layout_save {
            ctx.request_repaint_after(self.next_window_layout_save - now);
            return;
        }
        self.next_window_layout_save = now + Duration::from_millis(650);
        match self.settings.save() {
            Ok(()) => self.saved_window_layout.clone_from(&self.settings.window_layout),
            Err(err) => log::warn!("Could not save window placement: {err}"),
        }
    }

    fn hide_to_tray(&mut self, ctx: &egui::Context) {
        log::info!("hide_to_tray (prev_mode={:?})", self.mode);
        set_crash_breadcrumb("hide_to_tray");
        self.remember_dashboard_placement();
        self.save_window_layout(ctx, true);
        self.status_message = None;
        self.mode = WindowMode::HiddenInTray;
        self.is_hidden_in_tray.store(true, Ordering::Release);
        ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(egui::Vec2::ZERO));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
        if let Some(hwnd) = self.hwnd {
            win32_window::park_hidden_window_offscreen(hwnd);
        }
        // Re-run one frame after eframe/winit apply_diff so WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE persist.
        ctx.request_repaint();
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
        self.remember_dashboard_placement();
        let keep_rustyshare_visible = self.settings.capture_rustyshare_window
            && !matches!(
                purpose,
                CaptureOverlayPurpose::PickVideoRegion | CaptureOverlayPurpose::PickGifRegion
            );
        self.overlay_opened_from_dashboard = self.mode == WindowMode::MainDashboard;
        log::info!(
            "open_capture_overlay(purpose={:?}, keep_rustyshare_visible={}, from_dashboard={})",
            purpose,
            keep_rustyshare_visible,
            self.overlay_opened_from_dashboard
        );
        set_crash_breadcrumb(format!("open_capture_overlay:{purpose:?}"));
        if (self.mode == WindowMode::MainDashboard && !keep_rustyshare_visible)
            || self.mode == WindowMode::CaptureNotification
        {
            if self.mode == WindowMode::CaptureNotification {
                self.capture_toast.dismiss();
            }
            self.mode = WindowMode::HiddenInTray;
            self.is_hidden_in_tray.store(true, Ordering::Release);
            if let Some(hwnd) = self.hwnd {
                win32_window::hide_window(hwnd);
                win32_window::flush_dwm();
            }
        }
        let virtual_rect = get_virtual_screen_rect();
        let monitors = enumerate_monitors();
        let exclude_hwnd = if keep_rustyshare_visible {
            None
        } else {
            self.hwnd
        };
        let windows = enumerate_visible_windows(exclude_hwnd);
        let cursor_pos = get_cursor_screen_pos();
        match capture_virtual_screen().and_then(|f| f.into_rgba_image()) {
            Ok(mut img) => {
                if self.should_capture_cursor()
                    && matches!(
                        purpose,
                        CaptureOverlayPurpose::SnapshotAnnotate
                            | CaptureOverlayPurpose::SnapshotLight
                            | CaptureOverlayPurpose::PinRegion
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
                self.is_hidden_in_tray.store(false, Ordering::Release);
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
        let hide_before_capture = (was_dashboard && !self.settings.capture_rustyshare_window)
            || self.mode == WindowMode::CaptureNotification;
        if hide_before_capture {
            if self.mode == WindowMode::CaptureNotification {
                self.capture_toast.dismiss();
            }
            self.mode = WindowMode::HiddenInTray;
            self.is_hidden_in_tray.store(true, Ordering::Release);
            if let Some(hwnd) = self.hwnd {
                win32_window::hide_window(hwnd);
            }
            thread::sleep(Duration::from_millis(120));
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

        match self.capture_snapshot_with_image(
            mode,
            rect,
            monitor_index,
            copy_clip_final,
            &[],
        ) {
            Ok((entry, img)) => {
                self.set_status(format!("Captured {}", entry.file_name));
                let stay_on_dashboard = was_dashboard && self.settings.capture_rustyshare_window;
                self.finish_snapshot_capture(ctx, entry, img, open_ed_final, stay_on_dashboard);
            }
            Err(err) => {
                self.set_status(format!("Capture failed: {err}"));
                if was_dashboard {
                    self.show_dashboard(ctx, self.dashboard_page.clone());
                } else if hide_before_capture {
                    self.hide_to_tray(ctx);
                }
            }
        }
    }

    fn show_capture_notification(&mut self, ctx: &egui::Context) {
        log::info!("show_capture_notification (prev_mode={:?})", self.mode);
        set_crash_breadcrumb("show_capture_notification");
        self.mode = WindowMode::CaptureNotification;
        self.is_hidden_in_tray.store(false, Ordering::Release);
        ctx.send_viewport_cmd(ViewportCommand::Decorations(false));
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
        if let Some(hwnd) = self.hwnd {
            win32_window::set_exclude_from_capture(hwnd, false);
            win32_window::show_notification_window_bottom_right(
                hwnd,
                NOTIFICATION_WINDOW_WIDTH,
                NOTIFICATION_WINDOW_HEIGHT,
            );
        }
        ctx.request_repaint();
    }

    fn finish_snapshot_capture(
        &mut self,
        ctx: &egui::Context,
        entry: HistoryEntry,
        image: RgbaImage,
        open_in_editor: bool,
        stay_on_visible_dashboard: bool,
    ) {
        if self.settings.play_capture_sound {
            sounds::play_capture_shutter_with(self.settings.custom_capture_sound_wav.as_deref());
        }
        if self.settings.after_capture.pin_to_screen {
            self.pinned_snips.pin_image(image.clone(), entry.file_name.clone());
        }
        if self.settings.after_capture.scan_qr {
            match decode_qr_from_image(&image) {
                Ok(payloads) => self.tools_view.set_decoded_qr(payloads),
                Err(err) => self.tools_view.set_decoded_qr_error(err),
            }
        }
        if self.settings.after_capture.open_in_photo_editor {
            self.tools_view.edit_capture(image.clone(), entry.file_name.clone());
            self.show_dashboard(ctx, DashboardPage::Tools);
            if self.settings.show_capture_toast {
                self.capture_toast.show_capture(entry, &image);
            }
            return;
        }
        if open_in_editor {
            self.open_image_file_in_editor(ctx, &entry.file_path);
            if self.settings.show_capture_toast {
                self.capture_toast.show_capture(entry, &image);
            }
            return;
        }
        if self.settings.after_capture.show_action_menu {
            self.after_capture_menu = Some((entry.clone(), image.clone()));
        }
        if self.settings.after_capture.show_action_menu || self.settings.after_capture.scan_qr {
            if self.settings.show_capture_toast {
                self.capture_toast.show_capture(entry, &image);
            }
            let page = if self.settings.after_capture.scan_qr {
                DashboardPage::Tools
            } else {
                self.dashboard_page.clone()
            };
            self.show_dashboard(ctx, page);
            if let Some(hwnd) = self.hwnd {
                win32_window::bring_to_foreground(hwnd);
            }
            return;
        }
        if stay_on_visible_dashboard || self.settings.show_main_window_after_capture {
            if self.settings.show_capture_toast {
                self.capture_toast.show_capture(entry, &image);
            }
            let next_page = if stay_on_visible_dashboard {
                self.dashboard_page.clone()
            } else {
                DashboardPage::History(MediaFilter::All)
            };
            self.show_dashboard(ctx, next_page);
            return;
        }
        if self.settings.show_capture_toast {
            self.capture_toast.show_capture(entry, &image);
            self.show_capture_notification(ctx);
        } else {
            self.hide_to_tray(ctx);
        }
    }

    fn handle_capture_toast_event(&mut self, ctx: &egui::Context, tev: CaptureToastEvent) {
        match tev {
            CaptureToastEvent::OpenApp(_entry) => {
                self.show_dashboard(ctx, DashboardPage::History(MediaFilter::All));
                if let Some(hwnd) = self.hwnd {
                    win32_window::bring_to_foreground(hwnd);
                }
            }
            CaptureToastEvent::CopyImage(img) => {
                let _ = copy_image_to_clipboard(&img);
                self.set_status("Copied captured image to clipboard");
            }
            CaptureToastEvent::CopyFile(path) => {
                match copy_file_to_clipboard(&path) {
                    Ok(()) => self.set_status("Copied screenshot file to clipboard"),
                    Err(err) => self.set_status(format!("Could not copy screenshot file: {err}")),
                }
            }
            CaptureToastEvent::CopyPath(path) => {
                match copy_text_to_clipboard(&path.to_string_lossy()) {
                    Ok(()) => self.set_status("Copied screenshot path to clipboard"),
                    Err(err) => self.set_status(format!("Could not copy screenshot path: {err}")),
                }
            }
            CaptureToastEvent::OpenInEditor(entry) => {
                self.open_image_file_in_editor(ctx, &entry.file_path);
                if let Some(hwnd) = self.hwnd {
                    win32_window::bring_to_foreground(hwnd);
                }
            }
            CaptureToastEvent::PinImage(img, title) => {
                self.pinned_snips.pin_image(img, title);
                self.set_status("Pinned screenshot to screen");
                if self.mode == WindowMode::CaptureNotification {
                    self.show_dashboard(ctx, DashboardPage::History(MediaFilter::All));
                }
            }
            CaptureToastEvent::RevealInExplorer(entry) => {
                win32_window::reveal_file_in_explorer(&entry.file_path);
            }
        }
    }

    fn notify_snapshot_completed(&mut self, entry: &HistoryEntry, image: &RgbaImage) {
        if self.settings.play_capture_sound {
            sounds::play_capture_shutter_with(self.settings.custom_capture_sound_wav.as_deref());
        }
        if self.settings.show_capture_toast {
            self.capture_toast.show_capture(entry.clone(), image);
        }
    }

    fn begin_scrolling_capture(&mut self, ctx: &egui::Context, rect: CaptureRect) {
        if self.scrolling_rx.is_some() || self.scrolling_preview.is_some() {
            self.set_status("Finish the current scrolling capture first");
            return;
        }
        self.hide_to_tray(ctx);
        if self.hwnd.is_some() {
            win32_window::flush_dwm();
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
        ctx.request_repaint();
    }

    fn save_scrolling_capture(&mut self, ctx: &egui::Context, image: RgbaImage) {
        match self.save_snapshot_image(
            &image,
            self.settings.after_capture.copy_image_to_clipboard,
            self.settings.after_capture.save_image_to_file,
        ) {
            Ok(entry) => {
                self.set_status(format!("Finished scrolling capture {}", entry.file_name));
                self.finish_snapshot_capture(ctx, entry, image, self.settings.after_capture.open_in_editor, false);
            }
            Err(err) => {
                self.set_status(format!("Scrolling save failed: {err}"));
                self.show_dashboard(ctx, DashboardPage::History(MediaFilter::All));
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
        let (entry, _) =
            self.capture_snapshot_with_image(mode, rect, monitor_index, copy_clip, annotations)?;
        Ok(entry)
    }

    fn capture_snapshot_with_image(
        &mut self,
        mode: &str,
        rect: Option<CaptureRect>,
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
        let ov = self.active_hotkey_override.as_ref();
        let apply_fx = ov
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
        let save_file = ov
            .and_then(|o| o.save_image_to_file)
            .unwrap_or(self.settings.after_capture.save_image_to_file);
        let entry = self.save_snapshot_image(&image, copy_clip, save_file)?;
        Ok((entry, image))
    }

    fn save_snapshot_image(
        &mut self,
        image: &RgbaImage,
        copy_clip: bool,
        save_file: bool,
    ) -> Result<HistoryEntry, String> {
        let ov = self.active_hotkey_override.take();
        set_crash_breadcrumb(format!("save_snapshot_image({}x{}, save_file={save_file})", image.width(), image.height()));
        log::info!(
            "save_snapshot_image: {}x{}, copy_clip={}, save_file={}",
            image.width(),
            image.height(),
            copy_clip,
            save_file
        );
        if copy_clip {
            if let Err(err) = copy_image_to_clipboard(image) {
                log::warn!("copy_image_to_clipboard warning: {err}");
            }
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
                output_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("snap")
            ));
            let thumb_img = create_thumbnail_image(image, 480, 300);
            let _ = save_image_to_file(&thumb_img, &sibling_thumb, ImageFormatSetting::Png);
        }
        let thumb_name = format!(
            "{}_thumb.png",
            output_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("snap")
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
            self.ocr_dialog.run_on_image_with_prefs(
                added.file_name.clone(),
                image.clone(),
                self.settings.ocr_language.as_deref(),
                self.settings.ocr_auto_copy,
            );
        }
        let effective_cli = ov
            .as_ref()
            .and_then(|o| o.external_cli_command.as_deref())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                let g = self.settings.after_capture.global_external_cli.trim();
                if g.is_empty() {
                    None
                } else {
                    Some(g)
                }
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
            let copy_url = ov.as_ref().and_then(|o| o.copy_uploaded_url)
                .unwrap_or(self.settings.after_capture.auto_copy_uploaded_url);
            let preferences = UploadPreferences {
                provider: ov.as_ref().and_then(|o| o.upload_provider),
                after_upload: ov.and_then(|o| o.after_upload)
                    .unwrap_or_else(|| self.settings.after_upload.clone()),
                ..UploadPreferences::default()
            };
            self.spawn_upload_job_with_options(
                added.id.clone(),
                added.file_path.clone(),
                copy_url,
                preferences,
            );
        }
        Ok(added)
    }

    fn begin_video_recording(
        &mut self,
        ctx: &egui::Context,
        rect: CaptureRect,
        max_duration_secs: Option<f64>,
    ) {
        let cd = self.settings.video.countdown_secs;
        if cd > 0 && max_duration_secs.is_none() {
            let start_at = Instant::now() + Duration::from_secs(u64::from(cd));
            let even_rect = rect.clamp_to_even();
            self.recording_border = Some(RecordingBorderOverlay::start(even_rect, true));
            self.pending_video_countdown = Some(PendingVideoCountdown {
                rect: even_rect,
                max_duration_secs,
                total_secs: cd,
                start_at,
            });
            self.mode = WindowMode::RecordingCountdown;
            self.is_hidden_in_tray.store(false, Ordering::Release);
            ctx.send_viewport_cmd(ViewportCommand::Decorations(false));
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
            if let Some(hwnd) = self.hwnd {
                win32_window::set_exclude_from_capture(hwnd, true);
                let mon = enumerate_monitors()
                    .into_iter()
                    .find(|monitor| monitor.rect.contains_point(
                        rect.x + (rect.width / 2) as i32,
                        rect.y + (rect.height / 2) as i32,
                    ))
                    .map_or_else(get_primary_monitor_rect, |monitor| monitor.rect);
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
        log::info!(
            "start_video_recording_now: {}x{} at ({},{})",
            rect.width,
            rect.height,
            rect.x,
            rect.y
        );
        set_crash_breadcrumb("start_video_recording");
        match self.recorder.start_video(rect, &self.settings, max_duration_secs) {
            Ok(_) => self.on_recording_started(ctx, rect.clamp_to_even(), RecordingMode::Video),
            Err(err) => {
                log::error!("Failed to start video recording: {err}");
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
        log::info!(
            "begin_gif_recording: {}x{} at ({},{})",
            rect.width,
            rect.height,
            rect.x,
            rect.y
        );
        set_crash_breadcrumb("begin_gif_recording");
        match self.recorder.start_gif(rect, &self.settings, max_duration_secs) {
            Ok(_) => self.on_recording_started(ctx, rect, RecordingMode::Gif),
            Err(err) => {
                log::error!("Failed to start GIF recording: {err}");
                self.recording_border = None;
                self.set_status(format!("Failed to start GIF recording: {err}"));
                self.show_dashboard(ctx, self.dashboard_page.clone());
            }
        }
    }

    fn begin_audio_recording(&mut self, ctx: &egui::Context) {
        log::info!("begin_audio_recording");
        set_crash_breadcrumb("begin_audio_recording");
        self.active_hotkey_override = None;
        self.recording_border = None;
        match self.recorder.start_audio_only(&self.settings, None) {
            Ok(_) => {
                self.on_recording_started(
                    ctx,
                    CaptureRect {
                        x: 0,
                        y: 0,
                        width: 0,
                        height: 0,
                    },
                    RecordingMode::Audio,
                );
            }
            Err(err) => {
                log::error!("Failed to start audio recording: {err}");
                self.set_status(format!("Failed to start audio recording: {err}"));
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
        if self.settings.play_capture_sound {
            sounds::play_record_start();
        }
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
                RecordingMode::Video => "RustyShare — Recording Video",
                RecordingMode::Gif => "RustyShare — Recording Animated GIF",
                RecordingMode::Audio => "RustyShare — Recording Audio Only",
            };
            tray.set_recording(true, label);
        }
        self.mode = WindowMode::RecordingHud;
        self.is_hidden_in_tray.store(false, Ordering::Release);
        ctx.send_viewport_cmd(ViewportCommand::Decorations(false));
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
        let hud_w = match mode {
            RecordingMode::Video => 610u32,
            RecordingMode::Audio => 480u32,
            RecordingMode::Gif => 290u32,
        };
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
        if self.recorder.request_stop() {
            self.set_status("Saving recording...");
            ctx.request_repaint();
        }
    }

    fn on_recording_finished(
        &mut self,
        ctx: &egui::Context,
        result: Result<CompletedRecording, String>,
    ) {
        self.recording_border = None;
        let reply = self.pending_recording_stop_reply.take();
        match result {
            Ok(done) => {
                let entry = self.finalize_completed_recording(ctx, done);
                self.set_status(format!("Saved recording: {}", entry.file_name));
                if let Some(reply) = reply {
                    if reply.send(IpcResponse::Ok {
                        message: "Recording stopped and saved".to_string(),
                        output_path: Some(entry.file_path.clone()),
                        entry: Some(entry),
                        is_recording: false,
                        recording_mode: None,
                        elapsed_secs: None,
                    }).is_err() {
                        log::debug!("IPC client disconnected while the recording was saving");
                    }
                }
            }
            Err(err) => {
                if let Some(ref tray) = self.tray {
                    tray.set_recording(false, "Ready");
                }
                self.set_status(format!("Recording error: {err}"));
                self.show_dashboard(ctx, DashboardPage::History(MediaFilter::All));
                if let Some(reply) = reply {
                    if reply.send(IpcResponse::Error { message: err }).is_err() {
                        log::debug!("IPC client disconnected before receiving the recording error");
                    }
                }
            }
        }
    }

    fn finalize_completed_recording(
        &mut self,
        ctx: &egui::Context,
        done: CompletedRecording,
    ) -> HistoryEntry {
        self.recording_border = None;
        if self.settings.play_capture_sound {
            sounds::play_record_stop();
        }
        if let Some(ref tray) = self.tray {
            tray.set_recording(false, "Ready");
        }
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
        if self.settings.after_capture.auto_upload {
            self.spawn_upload_job(
                entry.id.clone(),
                entry.file_path.clone(),
                self.settings.after_capture.auto_copy_uploaded_url,
            );
        }
        self.open_media_viewer(ctx, entry.clone());
        self.show_dashboard(ctx, DashboardPage::Viewer(entry.id.clone()));
        entry
    }

    fn open_image_file_in_editor(&mut self, ctx: &egui::Context, path: &Path) {
        match image::open(path) {
            Ok(img) => {
                let rgba = img.to_rgba8();
                log::info!(
                    "Opening image in editor: {} ({}x{})",
                    path.display(),
                    rgba.width(),
                    rgba.height()
                );
                self.editor = Some(AnnotationEditorState::new(
                    ctx,
                    rgba,
                    Some(path.to_path_buf()),
                ));
                self.show_dashboard(ctx, DashboardPage::Editor);
            }
            Err(err) => {
                log::error!("Failed to open image in editor {}: {err}", path.display());
                self.set_status(format!("Failed to open image in editor: {err}"));
            }
        }
    }

    fn open_raw_image_in_editor(&mut self, ctx: &egui::Context, img: RgbaImage) {
        self.editor = Some(AnnotationEditorState::new(ctx, img, None));
        self.show_dashboard(ctx, DashboardPage::Editor);
    }

    fn apply_theme_preset(&mut self, ctx: &egui::Context, preset: ThemePreset) {
        self.settings.set_theme_preset(preset);
        self.palette = apply_theme_with_custom(ctx, preset, Some(&self.settings.custom_theme));
        let _ = self.settings.save();
        self.set_status(format!("Theme: {}", preset.label()));
        ctx.request_repaint();
    }

    fn exit_application(&mut self, ctx: &egui::Context) {
        set_crash_breadcrumb("exit_application");
        log::info!("Exiting RustyShare cleanly");
        self.remember_dashboard_placement();
        self.save_window_layout(ctx, true);
        self.exiting = true;
        self.recording_border = None;
        self.pending_video_countdown = None;
        if self.recorder.is_recording() {
            let _ = self.recorder.stop();
        }
        self.show_window_waiter = None;
        if let Some(tray) = self.tray.take() {
            tray.remove_icon();
            // Prevent muda-0.16.1 Windows MenuItem Drop Re-entrancy ("RefCell already borrowed") when exiting from menu callback.
            std::mem::forget(tray);
        }
        self.hotkey_mgr = None;
        self.ipc_server = None;
        std::thread::sleep(Duration::from_millis(60));
        ctx.send_viewport_cmd(ViewportCommand::Close);
        std::process::exit(0);
    }

    fn reload_ipc_server(&mut self, _ctx: &egui::Context) {
        self.ipc_server = None;
        if self.settings.mcp_ipc_enabled {
            match IpcServer::start(
                self.settings.mcp_ipc_port,
                self.ipc_tx.clone(),
                Arc::clone(&self.ui_wake_fn),
            ) {
                Ok(srv) => self.ipc_server = Some(srv),
                Err(err) => self.set_status(format!("IPC error: {err}")),
            }
        }
    }
}

impl eframe::App for RustyShareApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let [r, g, b, _] = self.palette.window_bg.to_array();
        [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.force_exit_requested.load(Ordering::SeqCst) {
            self.exit_application(ctx);
            return;
        }

        let active_preset = self.settings.active_theme_preset();
        let expect_dark = active_preset.is_dark();
        if ctx.style().visuals.dark_mode != expect_dark || self.palette.preset != active_preset {
            self.palette = apply_theme_with_custom(ctx, active_preset, Some(&self.settings.custom_theme));
        }

        if !self.initial_hide_applied && self.mode == WindowMode::HiddenInTray {
            self.initial_hide_applied = true;
            self.hide_to_tray(ctx);
        }
        if !self.initial_dashboard_placement_applied && self.mode == WindowMode::MainDashboard {
            self.restore_dashboard_placement();
        }
        self.remember_dashboard_placement();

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
            WindowMode::HiddenInTray => {
                if let Some(hwnd) = self.hwnd {
                    win32_window::park_hidden_window_offscreen(hwnd);
                }
            }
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
                            if self.overlay_opened_from_dashboard {
                                self.show_dashboard(ctx, self.dashboard_page.clone());
                            } else {
                                self.hide_to_tray(ctx);
                            }
                        }
                        OverlayOutcome::SnapshotCompleted {
                            image,
                            copy_to_clipboard,
                            save_to_file,
                        } => {
                            let open_ed_final = self
                                .active_hotkey_override
                                .as_ref()
                                .and_then(|o| o.open_in_editor)
                                .unwrap_or(self.settings.after_capture.open_in_editor);
                            let stay_on_dashboard = self.overlay_opened_from_dashboard
                                && self.settings.capture_rustyshare_window;
                            log::info!(
                                "OverlayOutcome::SnapshotCompleted ({}x{}, copy={}, save={}, open_editor={})",
                                image.width(),
                                image.height(),
                                copy_to_clipboard,
                                save_to_file,
                                open_ed_final
                            );
                            set_crash_breadcrumb("overlay_snapshot_completed");
                            match self.save_snapshot_image(&image, copy_to_clipboard, save_to_file)
                            {
                                Ok(entry) => {
                                    self.set_status(format!("Saved {}", entry.file_name));
                                    self.finish_snapshot_capture(
                                        ctx,
                                        entry,
                                        image,
                                        open_ed_final,
                                        stay_on_dashboard,
                                    );
                                }
                                Err(err) => {
                                    log::error!("Snapshot save error: {err}");
                                    self.set_status(format!("Snapshot error: {err}"));
                                    self.show_dashboard(ctx, self.dashboard_page.clone());
                                }
                            }
                        }
                        OverlayOutcome::PinImage(img) => {
                            self.pinned_snips.pin_image(img, "Capture");
                            self.set_status("Pinned screenshot to screen");
                            self.show_dashboard(ctx, self.dashboard_page.clone());
                        }
                        OverlayOutcome::StartScrollingRegion(rect) => {
                            self.last_capture_region = Some(rect);
                            self.begin_scrolling_capture(ctx, rect);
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
                        OverlayOutcome::QrRegionImage(img) => {
                            match decode_qr_from_image(&img) {
                                Ok(payloads) => {
                                    if let Some(first) = payloads.first() {
                                        let _ = copy_text_to_clipboard(first);
                                    }
                                    self.set_status("Decoded QR code (copied to clipboard)");
                                    self.tools_view.set_decoded_qr(payloads);
                                }
                                Err(err) => {
                                    self.set_status(err.clone());
                                    self.tools_view.set_decoded_qr_error(err);
                                }
                            }
                            self.show_dashboard(ctx, DashboardPage::Tools);
                        }
                        OverlayOutcome::RulerMeasured(summary) => {
                            self.set_status(format!("Copied measurement: {summary}"));
                            self.show_dashboard(ctx, self.dashboard_page.clone());
                        }
                        OverlayOutcome::StartAutoCapture(rect) => {
                            self.auto_capture_region = Some(rect);
                            self.auto_capture_next_at = Some(Instant::now());
                            self.auto_capture_count = 0;
                            self.tools_view.active_tab = ToolsTab::AutoCapture;
                            self.set_status("Started timelapse Auto Capture");
                            self.show_dashboard(ctx, DashboardPage::Tools);
                        }
                        OverlayOutcome::ColorPicked(hex) => {
                            self.tools_view.set_picked_hex(&hex);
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
                    if state.is_stopping() {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            ui.centered_and_justified(|ui| {
                                ui.label("Saving recording...");
                            });
                        });
                        ctx.request_repaint_after(Duration::from_millis(50));
                        return;
                    }
                    if state.mode == RecordingMode::Video {
                        render_live_drawing_overlay(
                            ctx,
                            &state,
                            state.rect,
                            &self.active_live_draw_stroke,
                        );
                    }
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
                            win32_window::resize_hud_window_preserve_pos(hwnd, want_w, want_h);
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
            WindowMode::CaptureNotification => {
                if let Some(tev) = self.capture_toast.render_window(ctx, &self.palette) {
                    self.handle_capture_toast_event(ctx, tev);
                }
                if self.mode == WindowMode::CaptureNotification && !self.capture_toast.is_active() {
                    self.hide_to_tray(ctx);
                }
            }
            WindowMode::MainDashboard => {
                self.render_dashboard(ctx);
                self.render_upload_dialogs(ctx);
            }
        }

        if self.mode == WindowMode::HiddenInTray
            && (!self.pending_uploads.is_empty() || !self.upload_results.is_empty())
        {
            self.show_dashboard(ctx, self.dashboard_page.clone());
        }

        // Render always-on-top floating pinned snips and in-app dashboard toast overlay
        let pin_events = self.pinned_snips.render_all(ctx, &self.palette);
        for pev in pin_events {
            match pev {
                PinnedManagerEvent::OpenInEditor(img) => {
                    self.open_raw_image_in_editor(ctx, img);
                }
                PinnedManagerEvent::Status(msg) => {
                    self.set_status(msg);
                }
            }
        }
        if self.mode == WindowMode::MainDashboard {
            if let Some(tev) = self.capture_toast.render(ctx, &self.palette) {
                self.handle_capture_toast_event(ctx, tev);
            }
        }

        if self.dump_views.is_some() {
            self.step_view_dump(ctx);
        }
        self.save_window_layout(ctx, false);
    }
}

impl RustyShareApp {
    fn step_view_dump(&mut self, ctx: &egui::Context) {
        const STEP_NAMES: [&str; 21] = [
            "01_home",
            "02_history_grid",
            "03_history_list",
            "04_media_viewer",
            "05_image_editor",
            "06_image_editor_canvas",
            "07_tools_qr",
            "08_tools_combiner",
            "09_tools_splitter",
            "10_tools_effects",
            "11_tools_autocapture",
            "12_hotkeys",
            "13_settings_general",
            "14_settings_image_gif",
            "15_settings_video_audio",
            "16_settings_uploaders",
            "17_settings_mcp",
            "18_about_dialog",
            "19_ocr_dialog",
            "20_video_viewer_waveform",
            "21_capture_notification",
        ];

        let Some(mut st) = self.dump_views.take() else {
            return;
        };

        if st.waiting_screenshot {
            let captured = ctx.input(|i| {
                i.events.iter().find_map(|ev| match ev {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            let timed_out = st.requested_at.elapsed() >= Duration::from_millis(900);
            if let Some(shot) = captured {
                let path = st.out_dir.join(format!("{}.png", STEP_NAMES[st.step_idx]));
                if let Some(rgba) = RgbaImage::from_raw(
                    shot.width() as u32,
                    shot.height() as u32,
                    shot.as_raw().to_vec(),
                ) {
                    let _ = rgba.save(&path);
                    log::info!("Saved visual audit screenshot: {}", path.display());
                }
                st.waiting_screenshot = false;
                st.step_idx += 1;
                st.frames_in_step = 0;
            } else if timed_out {
                // Fallback GDI capture of app window rect if renderer skips Screenshot event
                if let Some(outer) = ctx.input(|i| i.viewport().outer_rect) {
                    let rect = CaptureRect {
                        x: outer.min.x.round() as i32,
                        y: outer.min.y.round() as i32,
                        width: outer.width().round().max(100.0) as u32,
                        height: outer.height().round().max(100.0) as u32,
                    };
                    if let Ok(frame) = capture_rect(rect) {
                        let path = st.out_dir.join(format!("{}.png", STEP_NAMES[st.step_idx]));
                        if let Some(img) = RgbaImage::from_raw(frame.width, frame.height, frame.rgba) {
                            let _ = img.save(&path);
                        }
                        log::info!("Saved GDI fallback screenshot: {}", path.display());
                    }
                }
                st.waiting_screenshot = false;
                st.step_idx += 1;
                st.frames_in_step = 0;
            } else {
                self.dump_views = Some(st);
                ctx.request_repaint();
                return;
            }
        }

        if st.step_idx >= STEP_NAMES.len() {
            log::info!("All {} visual audit views captured; exiting.", STEP_NAMES.len());
            std::process::exit(0);
        }

        if st.frames_in_step == 0 {
            self.show_about_dialog = false;
            self.ocr_dialog.open = false;
            match st.step_idx {
                0 => {
                    self.dashboard_page = DashboardPage::Home;
                }
                1 => {
                    self.history_grid.view_mode = crate::ui::history_view::HistoryViewMode::Grid;
                    self.history_grid.active_filter = MediaFilter::All;
                    self.dashboard_page = DashboardPage::History(MediaFilter::All);
                }
                2 => {
                    self.history_grid.view_mode = crate::ui::history_view::HistoryViewMode::List;
                    self.dashboard_page = DashboardPage::History(MediaFilter::All);
                }
                3 => {
                    if let Some(entry) = self.history.find_by_id(&st.sample_id).cloned() {
                        self.open_media_viewer(ctx, entry);
                        self.dashboard_page = DashboardPage::Viewer(st.sample_id.clone());
                    }
                }
                4 => {
                    self.open_image_file_in_editor(ctx, &st.sample_img_path);
                    if let Some(ref mut ed) = self.editor {
                        ed.show_canvas_ops = false;
                    }
                }
                5 => {
                    if let Some(ref mut ed) = self.editor {
                        ed.show_canvas_ops = true;
                    }
                    self.dashboard_page = DashboardPage::Editor;
                }
                6 => {
                    self.tools_view.active_tab = ToolsTab::QrCode;
                    self.dashboard_page = DashboardPage::Tools;
                }
                7 => {
                    self.tools_view.active_tab = ToolsTab::Combiner;
                    self.dashboard_page = DashboardPage::Tools;
                }
                8 => {
                    self.tools_view.active_tab = ToolsTab::Splitter;
                    self.dashboard_page = DashboardPage::Tools;
                }
                9 => {
                    self.tools_view.active_tab = ToolsTab::Effects;
                    self.dashboard_page = DashboardPage::Tools;
                }
                10 => {
                    self.tools_view.active_tab = ToolsTab::AutoCapture;
                    self.dashboard_page = DashboardPage::Tools;
                }
                11 => {
                    self.dashboard_page = DashboardPage::Hotkeys;
                }
                12 => {
                    self.settings_view.active_tab = crate::ui::settings_view::SettingsTab::General;
                    self.dashboard_page = DashboardPage::Settings;
                }
                13 => {
                    self.settings_view.active_tab =
                        crate::ui::settings_view::SettingsTab::ImageAndGif;
                    self.dashboard_page = DashboardPage::Settings;
                }
                14 => {
                    self.settings_view.active_tab =
                        crate::ui::settings_view::SettingsTab::VideoAndAudio;
                    self.dashboard_page = DashboardPage::Settings;
                }
                15 => {
                    self.settings_view.active_tab =
                        crate::ui::settings_view::SettingsTab::UploadersAndWatch;
                    self.dashboard_page = DashboardPage::Settings;
                }
                16 => {
                    self.settings_view.active_tab =
                        crate::ui::settings_view::SettingsTab::McpControl;
                    self.dashboard_page = DashboardPage::Settings;
                }
                17 => {
                    self.dashboard_page = DashboardPage::Home;
                    self.show_about_dialog = true;
                }
                18 => {
                    self.dashboard_page = DashboardPage::History(MediaFilter::All);
                    self.ocr_dialog.run_on_image_with_prefs(
                        "Sample_Dashboard_01.png",
                        st.sample_img.clone(),
                        None,
                        false,
                    );
                }
                19 => {
                    if let Some(entry) = st.sample_video_entry.clone() {
                        let vid_id = entry.id.clone();
                        self.open_media_viewer(ctx, entry);
                        self.dashboard_page = DashboardPage::Viewer(vid_id);
                    }
                }
                20 => {
                    if let Some(entry) = self.history.find_by_id(&st.sample_id).cloned() {
                        self.capture_toast.show_capture(entry, &st.sample_img);
                        self.show_capture_notification(ctx);
                    }
                }
                _ => {}
            }
        }

        st.frames_in_step += 1;
        let ready_to_capture = if st.step_idx == 19 {
            let waveform_done = self
                .viewer
                .as_ref()
                .map(|v| v.is_video_waveform_ready())
                .unwrap_or(true);
            (waveform_done && st.frames_in_step >= 12) || st.frames_in_step >= 45
        } else if st.step_idx == 20 {
            st.frames_in_step >= 8
        } else {
            st.frames_in_step >= 5
        };
        if ready_to_capture {
            st.waiting_screenshot = true;
            st.requested_at = Instant::now();
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
        }
        self.dump_views = Some(st);
        ctx.request_repaint();
    }
    fn render_dashboard(&mut self, ctx: &egui::Context) {
        let palette = self.palette.clone();

        // The app title is on the left and the dashboard controls are on the right.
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
                let controls_left = ui.horizontal_centered(|ui| {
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
                        RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                            .size(11.5)
                            .strong()
                            .color(palette.text_secondary),
                    );
                    ui.label(
                        RichText::new("Capture · Edit · Record · OCR · MCP")
                            .size(12.0)
                            .color(palette.text_secondary),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;

                        let close_tip = if self.settings.close_to_tray {
                            (
                                "Close Window (Hide to System Tray)",
                                "Minimizes to tray and keeps global hotkeys active. Use tray -> Exit to quit.",
                            )
                        } else {
                            (
                                "Exit RustyShare",
                                "Closes RustyShare completely and unregisters global hotkeys.",
                            )
                        };
                        if titlebar_icon_button(
                            ui,
                            &palette,
                            SidebarIcon::WindowClose,
                            false,
                            true,
                            close_tip.0,
                            close_tip.1,
                        ) {
                            if self.settings.close_to_tray {
                                self.hide_to_tray(ctx);
                            } else {
                                self.exit_application(ctx);
                            }
                        }

                        let (max_icon, max_summary, max_usage) = if self.is_dashboard_maximized {
                            (
                                SidebarIcon::WindowRestore,
                                "Restore Dashboard Size",
                                "Return to the previous dashboard size and position.",
                            )
                        } else {
                            (
                                SidebarIcon::WindowMaximize,
                                "Maximize Dashboard Window",
                                "Fills the monitor work area cleanly without covering the taskbar.",
                            )
                        };
                        if titlebar_icon_button(
                            ui,
                            &palette,
                            max_icon,
                            false,
                            false,
                            max_summary,
                            max_usage,
                        ) {
                            self.set_dashboard_maximized(!self.is_dashboard_maximized);
                        }

                        if titlebar_icon_button(
                            ui,
                            &palette,
                            SidebarIcon::WindowMinimize,
                            false,
                            false,
                            "Minimize to System Tray",
                            "Hides the dashboard to the Windows notification area tray icon.",
                        ) {
                            self.hide_to_tray(ctx);
                        }

                        ui.add_space(2.0);
                        ui.separator();
                        ui.add_space(2.0);

                        let (pin_summary, pin_usage) = if self.settings.always_on_top {
                            (
                                "Always on Top: Enabled",
                                "Click to return the RustyShare window to normal stacking order.",
                            )
                        } else {
                            (
                                "Pin Dashboard Always on Top",
                                "Keep RustyShare floating above other application windows.",
                            )
                        };
                        if titlebar_icon_button(
                            ui,
                            &palette,
                            SidebarIcon::Pin,
                            self.settings.always_on_top,
                            false,
                            pin_summary,
                            pin_usage,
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

                        let active_preset = self.settings.active_theme_preset();
                        let theme_summary = format!(
                            "Theme: {} — {}",
                            active_preset.label(),
                            active_preset.tagline()
                        );
                        let theme_btn = titlebar_theme_button(
                            ui,
                            &palette,
                            active_preset,
                            self.theme_menu_open,
                            &theme_summary,
                            "Click to open the theme picker and choose one of the eight RustyShare themes. Changes apply instantly and are saved.",
                        );
                        self.theme_menu_anchor = Some(theme_btn.rect);
                        if theme_btn.clicked {
                            self.theme_menu_open = !self.theme_menu_open;
                        }

                        if titlebar_icon_button(
                            ui,
                            &palette,
                            SidebarIcon::About,
                            self.show_about_dialog,
                            false,
                            "About RustyShare",
                            "View version information and the session log.",
                        ) {
                            self.show_about_dialog = true;
                        }
                        ui.min_rect().left()
                    }).inner
                }).inner;

                // Drag or double-click empty header space to move / maximize-restore window
                let drag_rect = egui::Rect::from_min_max(
                    header_rect.min,
                    egui::pos2(controls_left.max(header_rect.min.x), header_rect.max.y),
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
                    self.set_dashboard_maximized(!self.is_dashboard_maximized);
                } else if drag_resp.drag_started() {
                    if self.is_dashboard_maximized {
                        self.set_dashboard_maximized(false);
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
                let ev_opt = egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        render_sidebar(
                            ui,
                            &palette,
                            &self.dashboard_page,
                            &mut self.settings,
                            is_rec,
                            &mut self.capture_delay_secs,
                            has_last_region,
                            self.upload_queue.active_count(),
                        )
                    })
                    .inner;
                if let Some(ev) = ev_opt {
                    match ev {
                        SidebarEvent::CaptureRegion => {
                            self.schedule_or_open_capture_overlay(
                                ctx,
                                CaptureOverlayPurpose::SnapshotAnnotate,
                            );
                        }
                        SidebarEvent::CaptureRegionLight => {
                            self.schedule_or_open_capture_overlay(
                                ctx,
                                CaptureOverlayPurpose::SnapshotLight,
                            );
                        }
                        SidebarEvent::PinRegion => {
                            self.open_capture_overlay(ctx, CaptureOverlayPurpose::PinRegion);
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
                        SidebarEvent::ScrollingCapture => {
                            self.schedule_or_open_capture_overlay(
                                ctx,
                                CaptureOverlayPurpose::PickScrollingRegion,
                            );
                        }
                        SidebarEvent::ScreenRuler => {
                            self.open_capture_overlay(ctx, CaptureOverlayPurpose::ScreenRuler);
                        }
                        SidebarEvent::ScanQrRegion => {
                            self.open_capture_overlay(ctx, CaptureOverlayPurpose::ScanQrRegion);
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
                        SidebarEvent::UploadFile => {
                            self.prompt_and_upload_file();
                        }
                        SidebarEvent::UploadFolder => {
                            self.prompt_and_upload_folder(ctx);
                        }
                        SidebarEvent::UploadClipboard => {
                            self.upload_clipboard_content();
                        }
                        SidebarEvent::UploadText => {
                            self.upload_text_modal = Some(String::new());
                        }
                        SidebarEvent::UploadFromUrl => {
                            self.upload_url_modal = Some(String::new());
                        }
                        SidebarEvent::OpenUploadQueue => {
                            self.tools_view.active_tab = ToolsTab::UploadQueue;
                            self.dashboard_page = DashboardPage::Tools;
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
                        SidebarEvent::RecordAudio => {
                            self.begin_audio_recording(ctx);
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
                            Some(MediaViewerEvent::AudioPlaybackVolume(volume)) => {
                                self.settings.audio_playback_volume = volume;
                                if let Err(error) = self.settings.save() {
                                    log::warn!("Could not save audio playback volume: {error}");
                                }
                                self.viewer = Some(viewer);
                            }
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
                                    self.open_media_viewer(ctx, next_entry);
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
                            Some(MediaViewerEvent::PinImage(img)) => {
                                let label = viewer.entry.file_name.clone();
                                self.pinned_snips.pin_image(img, label);
                                self.set_status("Pinned screenshot to screen");
                                self.viewer = Some(viewer);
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
                            Some(MediaViewerEvent::UploadEntry(id)) => {
                                self.spawn_upload_job(
                                    id,
                                    viewer.entry.file_path.clone(),
                                    self.settings.after_capture.auto_copy_uploaded_url,
                                );
                                self.viewer = Some(viewer);
                            }
                            Some(MediaViewerEvent::CopyUrl(url)) => {
                                let _ = copy_text_to_clipboard(&url);
                                self.set_status("Copied uploaded URL to clipboard");
                                self.viewer = Some(viewer);
                            }
                            Some(MediaViewerEvent::OpenUrl(url)) => {
                                win32_window::open_url_in_browser(&url);
                                self.viewer = Some(viewer);
                            }
                            Some(MediaViewerEvent::DeleteRemote(id)) => {
                                self.delete_remote_entry(&id);
                                self.viewer = Some(viewer);
                            }
                            Some(MediaViewerEvent::PrintImage(path)) => {
                                win32_window::print_image_file(&path);
                                self.viewer = Some(viewer);
                            }
                            Some(MediaViewerEvent::ReverseImageSearch { id, engine }) => {
                                if let Some(url) =
                                    self.history.find_by_id(&id).and_then(|e| e.uploaded_url.clone())
                                {
                                    let search_url = reverse_image_search_url(&url, engine);
                                    win32_window::open_url_in_browser(&search_url);
                                } else {
                                    self.set_status("Upload image first to run reverse image search");
                                }
                                self.viewer = Some(viewer);
                            }
                            Some(MediaViewerEvent::TrimVideo {
                                source,
                                start_secs,
                                end_secs,
                            }) => {
                                let tx = self.bg_job_tx.clone();
                                let wake = Arc::clone(&self.ui_wake_fn);
                                let out_res = self.settings.generate_output_path("mp4");
                                self.set_status("Trimming MP4 video clip in background...");
                                thread::spawn(move || {
                                    let res = out_res
                                        .and_then(|out| trim_mp4_clip(&source, &out, start_secs, end_secs));
                                    send_bg_job(&tx, &wake, BackgroundJobResult::TrimmedMp4(res));
                                });
                                self.viewer = Some(viewer);
                            }
                            Some(MediaViewerEvent::TrimGif {
                                player,
                                first_frame,
                                last_frame,
                            }) => {
                                let tx = self.bg_job_tx.clone();
                                let wake = Arc::clone(&self.ui_wake_fn);
                                let out_res = self.settings.generate_output_path("gif");
                                self.set_status("Trimming GIF in background...");
                                thread::spawn(move || {
                                    let res = out_res.and_then(|file_path| {
                                        let (width, height) = player.dimensions();
                                        let duration_secs = player.export_frames(&file_path, first_frame, last_frame)?;
                                        Ok(PostProcessResult { file_path, width, height, duration_secs })
                                    });
                                    send_bg_job(&tx, &wake, BackgroundJobResult::ExportedGif(res));
                                });
                                self.viewer = Some(viewer);
                            }
                            Some(MediaViewerEvent::ConvertVideoToGif {
                                source,
                                start_secs,
                                end_secs,
                                fps,
                                scale,
                            }) => {
                                let tx = self.bg_job_tx.clone();
                                let wake = Arc::clone(&self.ui_wake_fn);
                                let out_res = self.settings.generate_output_path("gif");
                                self.set_status("Exporting MP4 clip to animated GIF...");
                                thread::spawn(move || {
                                    let res = out_res.and_then(|out| {
                                        convert_mp4_to_gif(&source, &out, start_secs, end_secs, fps, scale)
                                    });
                                    send_bg_job(&tx, &wake, BackgroundJobResult::ExportedGif(res));
                                });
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
                            EditorAction::Pin => {
                                let rendered = editor.document.render_flattened();
                                let label = editor
                                    .source_file_path
                                    .as_ref()
                                    .and_then(|p| p.file_name())
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("Edited Image")
                                    .to_string();
                                self.pinned_snips.pin_image(rendered, label);
                                self.set_status("Pinned edited image to screen");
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
                            EditorAction::Print => {
                                let rendered = editor.document.render_flattened();
                                let print_path = std::env::temp_dir().join("rustyshare_print.png");
                                if save_image_to_file(
                                    &rendered,
                                    &print_path,
                                    ImageFormatSetting::Png,
                                )
                                .is_ok()
                                {
                                    win32_window::print_image_file(&print_path);
                                    self.set_status("Opened Windows print dialog");
                                }
                                self.editor = Some(editor);
                            }
                        }
                    } else {
                        self.dashboard_page = DashboardPage::History(MediaFilter::All);
                    }
                }
                DashboardPage::Tools => {
                    let is_ac = self.auto_capture_region.is_some();
                    if let Some(ev) = self.tools_view.render(
                        ui,
                        ctx,
                        &palette,
                        &mut self.settings,
                        is_ac,
                        self.auto_capture_count,
                        &self.upload_queue,
                    ) {
                        match ev {
                            ToolsViewEvent::ScanQrFromScreen => {
                                self.open_capture_overlay(ctx, CaptureOverlayPurpose::ScanQrRegion);
                            }
                            ToolsViewEvent::LaunchScreenColorPicker => {
                                self.open_capture_overlay(ctx, CaptureOverlayPurpose::ColorPicker);
                            }
                            ToolsViewEvent::CaptureWindowRect(rect) => {
                                self.capture_non_interactive(ctx, "region", Some(rect), None);
                            }
                            ToolsViewEvent::CopyImage(img) => {
                                let _ = copy_image_to_clipboard(&img);
                                self.set_status("Copied image to clipboard");
                            }
                            ToolsViewEvent::SaveImageToHistory { image, name_hint } => {
                                match self.save_snapshot_image(&image, true, true) {
                                    Ok(entry) => {
                                        self.notify_snapshot_completed(&entry, &image);
                                        self.set_status(format!("{name_hint} saved: {}", entry.file_name));
                                    }
                                    Err(err) => {
                                        self.set_status(format!("Save failed: {err}"));
                                    }
                                }
                            }
                            ToolsViewEvent::PinImage { image, title } => {
                                self.pinned_snips.pin_image(image, title);
                                self.set_status("Pinned to screen");
                            }
                            ToolsViewEvent::SaveSettings => {
                                let _ = self.settings.save();
                                self.set_status("Saved utility settings");
                            }
                            ToolsViewEvent::StartAutoCaptureRegion => {
                                self.open_capture_overlay(
                                    ctx,
                                    CaptureOverlayPurpose::PickAutoCaptureRegion,
                                );
                            }
                            ToolsViewEvent::StartAutoCaptureFullscreen => {
                                self.auto_capture_region = Some(get_primary_monitor_rect());
                                self.auto_capture_next_at = Some(Instant::now());
                                self.auto_capture_count = 0;
                                self.set_status("Started fullscreen Auto Capture");
                            }
                            ToolsViewEvent::StopAutoCapture => {
                                self.auto_capture_region = None;
                                self.auto_capture_next_at = None;
                                self.set_status("Stopped Auto Capture");
                            }
                            ToolsViewEvent::UploadFromUrl(url) => {
                                self.spawn_upload_url_download(url);
                            }
                            ToolsViewEvent::CancelUploadTask(qid) => {
                                if self.upload_queue.cancel(&qid) {
                                    self.set_status("Cancelling upload task…");
                                }
                            }
                            ToolsViewEvent::RetryUploadTask(qid) => {
                                if let Some((entry_id, file_path, copy_url)) =
                                    self.upload_queue.retry_payload(&qid)
                                {
                                    if let Some(preferences) = self.upload_queue.preferences(&qid) {
                                        self.spawn_upload_job_with_options(entry_id, file_path, copy_url, preferences);
                                    }
                                }
                            }
                            ToolsViewEvent::ClearUploadQueue => {
                                self.upload_queue.clear_finished();
                                self.set_status("Cleared finished uploads");
                            }
                            ToolsViewEvent::CopyText(text) => {
                                let _ = copy_text_to_clipboard(&text);
                                self.set_status("Copied text to clipboard");
                            }
                            ToolsViewEvent::Status(msg) => {
                                self.set_status(msg);
                            }
                        }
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
                            SettingsEvent::ThemeChanged(_mode) => {
                                self.settings.normalize_theme_preset();
                                self.palette = apply_theme_with_custom(
                                    ctx,
                                    self.settings.active_theme_preset(),
                                    Some(&self.settings.custom_theme),
                                );
                                let _ = self.settings.save();
                                self.set_status("Theme updated");
                            }
                            SettingsEvent::StartOAuth(provider) => {
                                let preset_id = match provider {
                                    OAuthProvider::Imgur => self.settings.uploader.imgur_client_id.clone(),
                                    _ => String::new(),
                                };
                                self.oauth_modal = Some((provider, preset_id, String::new()));
                            }
                            SettingsEvent::CheckUpdates => {
                                let tx = self.bg_job_tx.clone();
                                let wake = Arc::clone(&self.ui_wake_fn);
                                self.set_status("Checking GitHub Releases for updates...");
                                thread::spawn(move || {
                                    let res = check_github_latest_release("fmoghaddampoor/RustyShare");
                                    send_bg_job(&tx, &wake, BackgroundJobResult::UpdateChecked(res));
                                });
                            }
                            SettingsEvent::InstallFfmpeg => {
                                if !self.ffmpeg_installing {
                                    self.ffmpeg_installing = true;
                                    self.set_status("Downloading FFmpeg from Gyan.dev's GitHub release…");
                                    let tx = self.bg_job_tx.clone();
                                    let wake = Arc::clone(&self.ui_wake_fn);
                                    thread::spawn(move || {
                                        let root = AppSettings::config_directory().join("ffmpeg");
                                        let result = crate::tools::ffmpeg_setup::install_ffmpeg(&root);
                                        send_bg_job(
                                            &tx,
                                            &wake,
                                            BackgroundJobResult::FfmpegInstalled(result),
                                        );
                                    });
                                }
                            }
                            SettingsEvent::IpcConfigChanged => {
                                let _ = self.settings.save();
                                self.reload_ipc_server(ctx);
                                self.set_status("MCP IPC settings updated");
                            }
                            SettingsEvent::RegisterBrowserExtension(id) => {
                                let id = id.trim();
                                let registration = if id.is_empty() {
                                    Ok(())
                                } else {
                                    std::env::current_exe().map_err(|err| err.to_string())
                                        .and_then(|path| crate::browser::register_extension(&path, id))
                                };
                                match registration {
                                    Ok(()) => {
                                        self.settings.browser_extension_id = id.to_string();
                                        match self.settings.save() {
                                            Ok(()) if id.is_empty() => self.set_status("Disconnected browser uploads"),
                                            Ok(()) => self.set_status("Browser extension registered for Chrome and Edge"),
                                            Err(err) => self.set_status(format!("Could not save browser settings: {err}")),
                                        }
                                    }
                                    Err(err) => self.set_status(err),
                                }
                            }
                            SettingsEvent::CopyText(text) => {
                                let _ = copy_text_to_clipboard(&text);
                                self.set_status("Copied MCP config to clipboard");
                            }
                            SettingsEvent::Status(msg) => {
                                self.set_status(msg);
                            }
                        }
                    }
                }
            });

        if self.dashboard_page != DashboardPage::Editor {
            let dropped = ctx.input(|i| i.raw.dropped_files.clone());
            for file in dropped {
                if let Some(path) = file.path {
                    match self.ingest_external_file(&path, self.settings.after_capture.auto_upload) {
                        Ok(entry) => self.set_status(format!("Added {}", entry.file_name)),
                        Err(err) => self.set_status(format!("Drop error: {err}")),
                    }
                }
            }
        }

        if let Some(mut buf) = self.upload_text_modal.take() {
            let mut keep_open = true;
            let mut submit = false;
            let mut cancel_clicked = false;
            let window = egui::Window::new("Upload Text / Snippet")
                .collapsible(false)
                .resizable(true)
                .open(&mut keep_open);
            let (_, placement) = show_dialog(
                ctx,
                "upload_text",
                self.settings.window_layout.dialogs.get("upload_text").copied(),
                window,
                egui::vec2(480.0, 260.0),
                |ui| {
                    ui.label(
                        RichText::new(
                            "Paste text to save as .txt and upload to your configured destination:",
                        )
                        .color(palette.text_secondary),
                    );
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical()
                        .max_height(170.0)
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut buf)
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(7),
                            );
                        });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if with_usage_tip(
                            ui.button("Upload Text"),
                            "Send the entered text to the configured destination",
                            "Enter or paste text, then click to start the upload.",
                        )
                        .clicked() {
                            submit = true;
                        }
                        if with_usage_tip(
                            ui.button("Cancel"),
                            "Dismiss this dialog",
                            "Close it without starting the requested action.",
                        )
                        .clicked() {
                            cancel_clicked = true;
                        }
                    });
                },
            );
            remember_dialog(&mut self.settings.window_layout, "upload_text", placement);
            if submit {
                if buf.trim().is_empty() {
                    self.set_status("Enter text before uploading");
                    self.upload_text_modal = Some(buf);
                } else {
                    self.upload_raw_text(&buf);
                }
            } else if keep_open && !cancel_clicked {
                self.upload_text_modal = Some(buf);
            }
        }

        if let Some(mut url_buf) = self.upload_url_modal.take() {
            let mut keep_open = true;
            let mut submit = false;
            let mut cancel_clicked = false;
            let window = egui::Window::new("Upload From URL")
                .collapsible(false)
                .resizable(false)
                .open(&mut keep_open);
            let (_, placement) = show_dialog(
                ctx,
                "upload_url",
                self.settings.window_layout.dialogs.get("upload_url").copied(),
                window,
                egui::vec2(460.0, 120.0),
                |ui| {
                    ui.label(
                        RichText::new("Enter an HTTP/HTTPS file or image URL to download and upload:")
                            .color(palette.text_secondary),
                    );
                    ui.add_space(6.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut url_buf)
                            .hint_text("https://example.com/image.png")
                            .desired_width(420.0),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if with_usage_tip(
                            ui.button("Download & Upload"),
                            "Fetch a file from a URL and upload a copy",
                            "Paste the source URL, then click to send the file to your configured destination.",
                        )
                        .clicked() {
                            submit = true;
                        }
                        if with_usage_tip(
                            ui.button("Cancel"),
                            "Dismiss this dialog",
                            "Close it without starting the requested action.",
                        )
                        .clicked() {
                            cancel_clicked = true;
                        }
                    });
                },
            );
            remember_dialog(&mut self.settings.window_layout, "upload_url", placement);
            if submit {
                if url_buf.trim().is_empty() {
                    self.set_status("Enter a URL first");
                    self.upload_url_modal = Some(url_buf);
                } else {
                    self.spawn_upload_url_download(url_buf);
                }
            } else if keep_open && !cancel_clicked {
                self.upload_url_modal = Some(url_buf);
            }
        }

        if let Some((provider, mut client_id, mut client_secret)) = self.oauth_modal.take() {
            let mut keep_open = true;
            let mut launch = false;
            let mut cancel_clicked = false;
            let window = egui::Window::new(format!("{} OAuth Browser Sign-In", provider.label()))
                .collapsible(false)
                .resizable(false)
                .open(&mut keep_open);
            let (_, placement) = show_dialog(
                ctx,
                "oauth",
                self.settings.window_layout.dialogs.get("oauth").copied(),
                window,
                egui::vec2(440.0, 170.0),
                |ui| {
                    ui.label(
                        RichText::new("Redirect URI: http://127.0.0.1:48271/callback")
                            .monospace()
                            .color(palette.text_secondary),
                    );
                    ui.horizontal(|ui| {
                        ui.label("Client ID:");
                        ui.add(egui::TextEdit::singleline(&mut client_id).desired_width(300.0));
                    });
                    if provider != OAuthProvider::Imgur {
                        ui.horizontal(|ui| {
                            ui.label("Client Secret:");
                            ui.add(
                                egui::TextEdit::singleline(&mut client_secret)
                                    .password(true)
                                    .desired_width(280.0),
                            );
                        });
                    }
                    ui.horizontal(|ui| {
                        if with_usage_tip(
                            ui.button("Open Browser & Listen"),
                            "Start browser sign-in",
                            "Complete authorization in the browser while RustyShare waits for the sign-in result.",
                        )
                        .clicked() {
                            launch = true;
                        }
                        if with_usage_tip(
                            ui.button("Cancel"),
                            "Dismiss this dialog",
                            "Close it without starting the requested action.",
                        )
                        .clicked() {
                            cancel_clicked = true;
                        }
                    });
                },
            );
            remember_dialog(&mut self.settings.window_layout, "oauth", placement);
            if launch {
                if client_id.trim().is_empty() {
                    self.set_status("Enter an OAuth Client ID");
                    self.oauth_modal = Some((provider, client_id, client_secret));
                } else {
                    self.launch_oauth_flow(provider, client_id, client_secret);
                }
            } else if keep_open && !cancel_clicked {
                self.oauth_modal = Some((provider, client_id, client_secret));
            }
        }

        if let Some((entry, image)) = self.after_capture_menu.take() {
            let mut keep_open = true;
            let mut close_clicked = false;
            let window = egui::Window::new("After-Capture Quick Actions")
                .collapsible(false)
                .resizable(false)
                .open(&mut keep_open);
            let (_, placement) = show_dialog(
                ctx,
                "after_capture",
                self.settings.window_layout.dialogs.get("after_capture").copied(),
                window,
                egui::vec2(390.0, 210.0),
                |ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} ({} x {})",
                            entry.file_name, entry.width, entry.height
                        ))
                        .strong()
                        .color(palette.text_primary),
                    );
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        if with_usage_tip(
                            ui.button("Copy Image"),
                            "Copy the capture to the clipboard",
                            "Paste the image into another app with Ctrl+V.",
                        )
                        .clicked() {
                            let _ = copy_image_to_clipboard(&image);
                            self.set_status("Copied image to clipboard");
                            close_clicked = true;
                        }
                        if with_usage_tip(
                            ui.button("Open in Editor"),
                            "Open the capture for annotation",
                            "Click to edit, mark up, or crop the capture.",
                        )
                        .clicked() {
                            self.open_image_file_in_editor(ctx, &entry.file_path);
                            close_clicked = true;
                        }
                        if with_usage_tip(
                            ui.button("Upload Now"),
                            "Send the capture to your configured destination",
                            "Click to add this capture to the upload queue.",
                        )
                        .clicked() {
                            self.spawn_upload_job(
                                entry.id.clone(),
                                entry.file_path.clone(),
                                self.settings.after_capture.auto_copy_uploaded_url,
                            );
                            close_clicked = true;
                        }
                        if with_usage_tip(
                            ui.button("Pin to Screen"),
                            "Keep the capture visible above other windows",
                            "Click to open a movable pinned copy of the image.",
                        )
                        .clicked() {
                            self.pinned_snips.pin_image(image.clone(), entry.file_name.clone());
                            self.set_status("Pinned screenshot to screen");
                            close_clicked = true;
                        }
                        if with_usage_tip(
                            ui.button("OCR Text"),
                            "Recognize text in the capture",
                            "Click to read and copy the detected text.",
                        )
                        .clicked() {
                            self.ocr_dialog.run_on_image_with_prefs(
                                entry.file_name.clone(),
                                image.clone(),
                                self.settings.ocr_language.as_deref(),
                                self.settings.ocr_auto_copy,
                            );
                            close_clicked = true;
                        }
                        if with_usage_tip(
                            ui.button("Print"),
                            "Print the captured image",
                            "Open the Windows print workflow to select a printer.",
                        )
                        .clicked() {
                            win32_window::print_image_file(&entry.file_path);
                            close_clicked = true;
                        }
                        if with_usage_tip(
                            ui.button("Reveal in Explorer"),
                            "Find the capture on disk",
                            "Open File Explorer at the saved file.",
                        )
                        .clicked() {
                            win32_window::reveal_file_in_explorer(&entry.file_path);
                            close_clicked = true;
                        }
                        if with_usage_tip(
                            ui.button("Close"),
                            "Dismiss the capture actions",
                            "Close this menu to return to the dashboard.",
                        )
                        .clicked() {
                            close_clicked = true;
                        }
                    });
                },
            );
            remember_dialog(&mut self.settings.window_layout, "after_capture", placement);
            if keep_open && !close_clicked {
                self.after_capture_menu = Some((entry, image));
            }
        }

        if let Some(info) = self.available_update.clone() {
            let mut open = true;
            let mut install = false;
            let window = egui::Window::new("RustyShare update")
                .open(&mut open)
                .collapsible(false);
            let (_, placement) = show_dialog(
                ctx,
                "update",
                self.settings.window_layout.dialogs.get("update").copied(),
                window,
                egui::vec2(470.0, 220.0),
                |ui| {
                    ui.label(format!("RustyShare v{} is available", info.latest_version));
                    if !info.notes_summary.is_empty() {
                        ui.label(&info.notes_summary);
                    }
                    ui.hyperlink_to("View release on GitHub", &info.release_url);
                    if self.downloaded_update.is_some() {
                        install = with_usage_tip(
                            ui.button("Quit RustyShare and run installer"),
                            "Apply the downloaded update",
                            "Click to close RustyShare and launch setup.",
                        )
                        .clicked();
                    } else if self.update_downloading {
                        ui.spinner();
                        ui.label("Downloading installer…");
                        ctx.request_repaint_after(Duration::from_millis(150));
                    } else if info.installer_sha256.is_some() && with_usage_tip(
                        ui.button("Download installer"),
                        "Download the available update",
                        "Click to download and verify the installer before running it.",
                    )
                    .clicked() {
                        self.update_downloading = true;
                        let tx = self.bg_job_tx.clone();
                        let wake = Arc::clone(&self.ui_wake_fn);
                        thread::spawn(move || {
                            let result = crate::tools::updater::download_verified_installer(&info);
                            send_bg_job(&tx, &wake, BackgroundJobResult::UpdateDownloaded(result));
                        });
                    }
                },
            );
            remember_dialog(&mut self.settings.window_layout, "update", placement);
            if install {
                if let Some(path) = &self.downloaded_update {
                    match crate::tools::updater::launch_installer(path) {
                        Ok(_) => self.exit_application(ctx),
                        Err(err) => self.set_status(format!("Could not run update installer: {err}")),
                    }
                }
            }
            if !open && !self.update_downloading {
                self.available_update = None;
            }
        }

        if let Some((image, preview)) = self.scrolling_preview.take() {
            let mut open = true;
            let mut save = false;
            let mut discard = false;
            let window = egui::Window::new("Scrolling Capture Preview")
                .open(&mut open)
                .collapsible(false);
            let (_, placement) = show_dialog(
                ctx,
                "scrolling_preview",
                self.settings.window_layout.dialogs.get("scrolling_preview").copied(),
                window,
                egui::vec2(660.0, 440.0),
                |ui| {
                    ui.horizontal(|ui| {
                        save = with_usage_tip(
                            ui.button("Finish Capture"),
                            "Save the scrolling capture",
                            "Click after capturing the sections you want to stitch together.",
                        )
                        .clicked();
                        discard = with_usage_tip(
                            ui.button("Discard"),
                            "Discard the scrolling capture",
                            "Click to close the preview without saving the result.",
                        )
                        .clicked();
                        ui.label(format!("{} × {} px", image.width(), image.height()));
                    });
                    egui::ScrollArea::both().max_height(ctx.screen_rect().height() * 0.65).show(ui, |ui| {
                        let scale = (ui.available_width() / preview.size_vec2().x).min(1.0);
                        ui.image((preview.id(), preview.size_vec2() * scale));
                    });
                },
            );
            remember_dialog(&mut self.settings.window_layout, "scrolling_preview", placement);
            if save {
                self.save_scrolling_capture(ctx, image);
            } else if open && !discard {
                self.scrolling_preview = Some((image, preview));
            } else {
                self.set_status("Discarded scrolling capture");
            }
        }

        if let Some(toast) = render_about_dialog(ctx, &palette, &mut self.show_about_dialog, &mut self.settings.window_layout) {
            self.set_status(toast);
        }
        if let Some(toast) = self.ocr_dialog.render(ctx, &palette, &mut self.settings) {
            self.set_status(toast);
        }

        if self.theme_menu_open {
            if let Some(anchor) = self.theme_menu_anchor {
                match show_theme_popup(ctx, &palette, anchor, self.settings.active_theme_preset()) {
                    ThemePopupAction::Selected(preset) => {
                        self.apply_theme_preset(ctx, preset);
                        self.theme_menu_open = false;
                    }
                    ThemePopupAction::Dismissed => self.theme_menu_open = false,
                    ThemePopupAction::None => {}
                }
            }
        }

        render_bottom_center_toast(ctx, &palette, &mut self.status_message);
    }

    fn handle_history_event(&mut self, ctx: &egui::Context, ev: HistoryGridEvent) {
        match ev {
            HistoryGridEvent::OpenViewer(id) => {
                if let Some(entry) = self.history.find_by_id(&id).cloned() {
                    self.open_media_viewer(ctx, entry);
                    self.dashboard_page = DashboardPage::Viewer(id);
                }
            }
            HistoryGridEvent::OpenEditor(id) => {
                if let Some(entry) = self.history.find_by_id(&id).cloned() {
                    self.open_image_file_in_editor(ctx, &entry.file_path);
                }
            }
            HistoryGridEvent::PinImage(id) => {
                if let Some(entry) = self.history.find_by_id(&id).cloned() {
                    if let Ok(img) = image::open(&entry.file_path) {
                        self.pinned_snips.pin_image(img.to_rgba8(), entry.file_name);
                        self.set_status("Pinned image to screen");
                    }
                }
            }
            HistoryGridEvent::DecodeQr(id) => {
                if let Some(entry) = self.history.find_by_id(&id).cloned() {
                    if let Ok(img) = image::open(&entry.file_path) {
                        match decode_qr_from_image(&img.to_rgba8()) {
                            Ok(payloads) => {
                                if let Some(first) = payloads.first() {
                                    let _ = copy_text_to_clipboard(first);
                                }
                                self.set_status("Decoded QR code (copied to clipboard)");
                                self.tools_view.set_decoded_qr(payloads);
                            }
                            Err(err) => {
                                self.set_status(err.clone());
                                self.tools_view.set_decoded_qr_error(err);
                            }
                        }
                        self.dashboard_page = DashboardPage::Tools;
                    }
                }
            }
            HistoryGridEvent::ToggleFavorite(id) => {
                if let Ok(fav) = self.history.toggle_favorite(&id) {
                    self.set_status(if fav {
                        "Added to Favorites ★"
                    } else {
                        "Removed from Favorites"
                    });
                }
            }
            HistoryGridEvent::UpdateTags { id, tags } => {
                if self.history.set_tags(&id, tags).is_ok() {
                    self.set_status("Updated item tags");
                }
            }
            HistoryGridEvent::DragOutFile(path) => {
                log::info!("DragOutFile triggered for {}", path.display());
                set_crash_breadcrumb("drag_out_file");
                if win32_dragdrop::start_external_file_drag(&[path]) {
                    self.set_status("Dragging file — drop onto target application");
                }
            }
            HistoryGridEvent::BatchDelete(ids) => {
                if let Ok(count) = self.history.remove_entries(&ids, true) {
                    for id in &ids {
                        self.history_grid.invalidate_texture(id);
                    }
                    self.set_status(format!("Deleted {count} item(s)"));
                }
            }
            HistoryGridEvent::BatchCombine { ids, vertical } => {
                let mut imgs = Vec::new();
                for id in &ids {
                    if let Some(entry) = self.history.find_by_id(id) {
                        if let Ok(img) = image::open(&entry.file_path) {
                            imgs.push(img.to_rgba8());
                        }
                    }
                }
                let dir = if vertical {
                    CombineDirection::Vertical
                } else {
                    CombineDirection::Horizontal
                };
                match combine_images(&imgs, dir, 8, [24, 26, 32, 255]) {
                    Ok(combined) => match self.save_snapshot_image(&combined, true, true) {
                        Ok(entry) => {
                            self.notify_snapshot_completed(&entry, &combined);
                            self.set_status(format!("Combined {} images → {}", imgs.len(), entry.file_name));
                        }
                        Err(err) => self.set_status(format!("Combine save failed: {err}")),
                    },
                    Err(err) => self.set_status(err),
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
            HistoryGridEvent::CopyFile(id) => {
                if let Some(entry) = self.history.find_by_id(&id) {
                    match copy_file_to_clipboard(&entry.file_path) {
                        Ok(()) => self.set_status("Copied file to clipboard"),
                        Err(err) => self.set_status(format!("Could not copy file: {err}")),
                    }
                }
            }
            HistoryGridEvent::CopyPath(id) => {
                if let Some(entry) = self.history.find_by_id(&id) {
                    let _ = copy_text_to_clipboard(&entry.file_path.to_string_lossy());
                    self.set_status("Copied file path to clipboard");
                }
            }
            HistoryGridEvent::UploadEntry(id) => {
                if let Some(entry) = self.history.find_by_id(&id).cloned() {
                    self.spawn_upload_job(
                        entry.id,
                        entry.file_path,
                        self.settings.after_capture.auto_copy_uploaded_url,
                    );
                }
            }
            HistoryGridEvent::CopyUploadedUrl(id) => {
                if let Some(url) = self.history.find_by_id(&id).and_then(|e| e.uploaded_url.clone()) {
                    let _ = copy_text_to_clipboard(&url);
                    self.set_status("Copied uploaded URL to clipboard");
                }
            }
            HistoryGridEvent::CopyFormattedUrl { id, format } => {
                if let Some(entry) = self.history.find_by_id(&id) {
                    if let Some(ref url) = entry.uploaded_url {
                        let formatted = format_uploaded_url(url, &entry.file_name, format);
                        let _ = copy_text_to_clipboard(&formatted);
                        self.set_status(format!("Copied URL as {}", format.label()));
                    }
                }
            }
            HistoryGridEvent::OpenUploadedUrl(id) => {
                if let Some(url) = self.history.find_by_id(&id).and_then(|e| e.uploaded_url.clone()) {
                    win32_window::open_url_in_browser(&url);
                }
            }
            HistoryGridEvent::DeleteRemoteUrl(id) => {
                self.delete_remote_entry(&id);
            }
            HistoryGridEvent::ReverseImageSearch { id, engine } => {
                if let Some(url) = self.history.find_by_id(&id).and_then(|e| e.uploaded_url.clone()) {
                    win32_window::open_url_in_browser(&reverse_image_search_url(&url, engine));
                } else {
                    self.set_status("Upload image first to run reverse image search");
                }
            }
            HistoryGridEvent::ExportHistoryCsv => {
                if let Some(dest) = rfd::FileDialog::new()
                    .add_filter("CSV", &["csv"])
                    .set_file_name("rustyshare_history.csv")
                    .save_file()
                {
                    match self.history.export_csv(&dest) {
                        Ok(()) => self.set_status(format!("Exported CSV -> {}", dest.display())),
                        Err(err) => self.set_status(err),
                    }
                }
            }
            HistoryGridEvent::ExportHistoryHtml => {
                if let Some(dest) = rfd::FileDialog::new()
                    .add_filter("HTML", &["html"])
                    .set_file_name("rustyshare_history.html")
                    .save_file()
                {
                    match self.history.export_html(&dest) {
                        Ok(()) => self.set_status(format!("Exported HTML -> {}", dest.display())),
                        Err(err) => self.set_status(err),
                    }
                }
            }
            HistoryGridEvent::ExportHistoryJson => {
                if let Some(dest) = rfd::FileDialog::new()
                    .add_filter("JSON", &["json"])
                    .set_file_name("rustyshare_history.json")
                    .save_file()
                {
                    match self.history.export_json(&dest) {
                        Ok(()) => self.set_status(format!("Exported JSON -> {}", dest.display())),
                        Err(err) => self.set_status(err),
                    }
                }
            }
            HistoryGridEvent::ImportHistoryJson => {
                if let Some(src) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
                    match self.history.import_json(&src) {
                        Ok(cnt) => self.set_status(format!("Imported {cnt} history entry(s)")),
                        Err(err) => self.set_status(err),
                    }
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

    fn render_upload_dialogs(&mut self, ctx: &egui::Context) {
        if let Some(upload) = self.pending_uploads.front() {
            let mut confirm = false;
            let mut cancel = false;
            let dialog = egui::Modal::new(egui::Id::new("confirm_upload")).show(ctx, |ui| {
                ui.heading("Confirm upload");
                ui.label(upload.file_path.display().to_string());
                ui.label(format!("Destination: {}", upload.provider.label()));
                ui.horizontal(|ui| {
                    cancel = with_usage_tip(
                        ui.button("Cancel"),
                        "Dismiss this dialog",
                        "Close it without starting the requested action.",
                    )
                    .clicked();
                    confirm = with_usage_tip(
                        ui.button("Upload"),
                        "Confirm this upload",
                        "Review the file and destination first, then click to send it.",
                    )
                    .clicked();
                });
            });
            if confirm {
                if let Some(upload) = self.pending_uploads.pop_front() {
                    self.queue_upload(upload);
                }
            } else if cancel || dialog.should_close() {
                self.pending_uploads.pop_front();
                self.set_status("Upload cancelled");
            }
        } else if let Some((file_name, url)) = self.upload_results.front().cloned() {
            let mut close = false;
            let dialog = egui::Modal::new(egui::Id::new("upload_result")).show(ctx, |ui| {
                ui.heading("Upload complete");
                ui.label(file_name);
                ui.label(&url);
                ui.horizontal(|ui| {
                    if with_usage_tip(
                        ui.button("Copy link"),
                        "Copy the uploaded file's URL",
                        "Paste the link into another app to share it.",
                    )
                    .clicked() {
                        match copy_text_to_clipboard(&url) {
                            Ok(()) => self.set_status("Copied upload link"),
                            Err(err) => self.set_status(format!("Could not copy link: {err}")),
                        }
                    }
                    if with_usage_tip(
                        ui.button("Open link"),
                        "Open the uploaded URL in your browser",
                        "Click to check or view the uploaded result.",
                    )
                    .clicked() {
                        win32_window::open_url_in_browser(&url);
                    }
                    close = with_usage_tip(
                        ui.button("Done"),
                        "Close the upload result",
                        "Copy or open the link first if you need it.",
                    )
                    .clicked();
                });
            });
            if close || dialog.should_close() {
                self.upload_results.pop_front();
            }
        }
    }

    fn spawn_upload_job(&mut self, entry_id: String, file_path: PathBuf, copy_url: bool) {
        self.spawn_upload_job_with_options(entry_id, file_path, copy_url, UploadPreferences {
            after_upload: self.settings.after_upload.clone(),
            ..UploadPreferences::default()
        });
    }

    fn should_capture_cursor(&self) -> bool {
        self.active_hotkey_override.as_ref().and_then(|override_| override_.capture_cursor)
            .unwrap_or(self.settings.capture_cursor_in_screenshots)
    }

    fn spawn_upload_job_with_options(
        &mut self,
        entry_id: String,
        file_path: PathBuf,
        copy_url: bool,
        mut preferences: UploadPreferences,
    ) {
        let kind = crate::uploader::UploadContentKind::from_path(&file_path);
        let provider = preferences.provider.unwrap_or_else(|| {
            crate::uploader::resolve_provider_for_kind(&self.settings.uploader, kind)
        });
        preferences.provider = Some(provider);
        let upload = PendingUpload { entry_id, file_path, copy_url, provider, preferences };
        if self.settings.confirm_before_upload && provider != crate::uploader::UploaderProvider::None {
            self.pending_uploads.push_back(upload);
        } else {
            self.queue_upload(upload);
        }
    }

    fn queue_upload(&mut self, upload: PendingUpload) {
        let PendingUpload { entry_id, file_path, copy_url, provider, preferences } = upload;
        let mut up_settings = self.settings.uploader.clone();
        let short_settings = self.settings.url_shortener.clone();
        let shortener_api_key = self.settings.shortener_api_key.clone();
        let shortener_endpoint_url = self.settings.shortener_endpoint_url.clone();
        let tx = self.bg_job_tx.clone();
        let wake = Arc::clone(&self.ui_wake_fn);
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
            file_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("capture"),
            provider.label()
        ));
        thread::spawn(move || {
            if cancel_flag.load(Ordering::Relaxed) {
                send_bg_job(
                    &tx,
                    &wake,
                    BackgroundJobResult::Uploaded {
                        queue_id,
                        entry_id,
                        copy_url,
                        preferences,
                        outcome: Err("Upload cancelled by user".to_string()),
                    },
                );
                return;
            }
            let mut outcome = (|| {
                if let Some(oauth_provider) = OAuthProvider::for_uploader(provider) {
                    let previous_token = up_settings.oauth_access_token(oauth_provider).clone();
                    if let Some(session) = up_settings.oauth_sessions.get(&oauth_provider)
                        .filter(|session| session.access_token == previous_token)
                    {
                        if let Some(session) = session.refresh_if_needed(oauth_provider)? {
                            up_settings.oauth_access_token(oauth_provider).clone_from(&session.access_token);
                            send_bg_job(
                                &tx,
                                &wake,
                                BackgroundJobResult::OAuthRefreshed {
                                    provider: oauth_provider,
                                    previous_token,
                                    session,
                                },
                            );
                        }
                    }
                }
                track_upload(UploadTransfer { bytes_sent, cancel: cancel_flag.clone() }, || {
                    upload_file_with_settings(&file_path, &up_settings, &UrlShortenerSettings::default())
                })
            })();
            if let Ok(ref mut res) = outcome {
                if short_settings.provider != UrlShortenerProvider::None
                    && provider != crate::uploader::UploaderProvider::PrivateBin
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
            send_bg_job(
                &tx,
                &wake,
                BackgroundJobResult::Uploaded {
                    queue_id,
                    entry_id,
                    copy_url,
                    preferences,
                    outcome,
                },
            );
        });
    }

    fn spawn_upload_url_download(&mut self, url: String) {
        let dest_dir = self.settings.output_directory.clone();
        let tx = self.bg_job_tx.clone();
        let wake = Arc::clone(&self.ui_wake_fn);
        self.set_status(format!("Downloading {url}..."));
        thread::spawn(move || {
            let result = download_url_to_file(&url, &dest_dir);
            send_bg_job(&tx, &wake, BackgroundJobResult::UrlDownloaded { url, result });
        });
    }

    fn launch_oauth_flow(
        &mut self,
        provider: OAuthProvider,
        client_id: String,
        client_secret: String,
    ) {
        let tx = self.bg_job_tx.clone();
        let wake = Arc::clone(&self.ui_wake_fn);
        self.set_status(format!("Complete {} sign-in in browser...", provider.label()));
        thread::spawn(move || {
            let res = crate::uploader::oauth::browser_sign_in(
                provider, &client_id, &client_secret, win32_window::open_url_in_browser,
            ).and_then(|tokens| OAuthSession::from_sign_in(tokens, client_id, client_secret));
            send_bg_job(
                &tx,
                &wake,
                BackgroundJobResult::OAuthCompleted {
                    provider,
                    result: res,
                },
            );
        });
    }

    fn process_watch_folder_hit(&mut self, hit: crate::uploader::WatchFolderHit) {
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
                thumb = crate::capture::generate_thumbnail(
                    &rgba,
                    &AppSettings::thumbnails_directory().join(tname),
                    480,
                    300,
                )
                .ok();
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

    fn handle_custom_workflow(&mut self, ctx: &egui::Context, workflow_id: &str) {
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
            WorkflowActionKind::CaptureRegion => {
                self.schedule_or_open_capture_overlay(ctx, CaptureOverlayPurpose::SnapshotAnnotate);
            }
            WorkflowActionKind::CaptureRegionLight => {
                self.schedule_or_open_capture_overlay(ctx, CaptureOverlayPurpose::SnapshotLight);
            }
            WorkflowActionKind::CaptureFullscreen => {
                self.capture_non_interactive(ctx, "fullscreen", None, None);
            }
            WorkflowActionKind::CaptureMonitor => {
                self.capture_non_interactive(
                    ctx,
                    "monitor",
                    None,
                    Some(self.settings.capture_monitor_index),
                );
            }
            WorkflowActionKind::CaptureActiveWindow => {
                self.capture_non_interactive(ctx, "active_window", None, None);
            }
            WorkflowActionKind::RepeatLastRegion => {
                if let Some(r) = self.last_capture_region {
                    self.capture_non_interactive(ctx, "region", Some(r), None);
                } else {
                    self.schedule_or_open_capture_overlay(ctx, CaptureOverlayPurpose::SnapshotAnnotate);
                }
            }
            WorkflowActionKind::ScrollingCapture => {
                self.schedule_or_open_capture_overlay(ctx, CaptureOverlayPurpose::PickScrollingRegion);
            }
            WorkflowActionKind::PinRegion => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::PinRegion);
            }
            WorkflowActionKind::OcrRegion => {
                self.schedule_or_open_capture_overlay(ctx, CaptureOverlayPurpose::OcrRegion);
            }
            WorkflowActionKind::ColorPicker => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::ColorPicker);
            }
            WorkflowActionKind::ScreenRuler => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::ScreenRuler);
            }
            WorkflowActionKind::ScanQrRegion => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::ScanQrRegion);
            }
            WorkflowActionKind::RecordVideoRegion => {
                self.schedule_or_open_capture_overlay(ctx, CaptureOverlayPurpose::PickVideoRegion);
            }
            WorkflowActionKind::RecordVideoFullscreen => {
                let rect = get_primary_monitor_rect();
                self.begin_video_recording(ctx, rect, None);
            }
            WorkflowActionKind::RecordGifRegion => {
                self.schedule_or_open_capture_overlay(ctx, CaptureOverlayPurpose::PickGifRegion);
            }
            WorkflowActionKind::CaptureCustomRegion
            | WorkflowActionKind::RecordVideoCustomRegion
            | WorkflowActionKind::RecordGifCustomRegion => {
                if let Some(rect) = wf.region.intersect(get_virtual_screen_rect()) {
                    match wf.action {
                        WorkflowActionKind::CaptureCustomRegion => self.capture_non_interactive(ctx, "region", Some(rect), None),
                        WorkflowActionKind::RecordVideoCustomRegion => self.begin_video_recording(ctx, rect, None),
                        _ => self.begin_gif_recording(ctx, rect, None),
                    }
                } else {
                    self.active_hotkey_override = None;
                    self.set_status("The custom region is outside the desktop");
                }
            }
            WorkflowActionKind::RecordVideoActiveWindow | WorkflowActionKind::RecordGifActiveWindow => {
                let visible_rect = crate::capture::get_active_window_rect().and_then(|rect| {
                    rect.intersect(get_virtual_screen_rect()).ok_or_else(|| "The window is outside the desktop".to_owned())
                });
                match visible_rect {
                    Ok(rect) if wf.action == WorkflowActionKind::RecordVideoActiveWindow => {
                        self.begin_video_recording(ctx, rect, None);
                    }
                    Ok(rect) => self.begin_gif_recording(ctx, rect, None),
                    Err(err) => {
                        self.active_hotkey_override = None;
                        self.set_status(format!("Could not record the active window: {err}"));
                    }
                }
            }
            WorkflowActionKind::RecordVideoLastRegion | WorkflowActionKind::RecordGifLastRegion => {
                let video = wf.action == WorkflowActionKind::RecordVideoLastRegion;
                match self.last_capture_region.and_then(|r| r.intersect(get_virtual_screen_rect())) {
                    Some(rect) if video => self.begin_video_recording(ctx, rect, None),
                    Some(rect) => self.begin_gif_recording(ctx, rect, None),
                    None => self.schedule_or_open_capture_overlay(ctx, if video {
                        CaptureOverlayPurpose::PickVideoRegion
                    } else {
                        CaptureOverlayPurpose::PickGifRegion
                    }),
                }
            }
            WorkflowActionKind::RecordAudio => {
                self.begin_audio_recording(ctx);
            }
            WorkflowActionKind::StopRecording => {
                self.active_hotkey_override = None;
                self.stop_active_recording(ctx);
            }
            WorkflowActionKind::TogglePauseRecording => {
                self.active_hotkey_override = None;
                if let Some(paused) = self.recorder.toggle_pause() {
                    self.set_status(if paused {
                        "Recording paused"
                    } else {
                        "Recording resumed"
                    });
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
                } else {
                    self.upload_url_modal = Some(String::new());
                }
                self.show_dashboard(ctx, self.dashboard_page.clone());
            }
            WorkflowActionKind::OpenUploadQueue => {
                self.active_hotkey_override = None;
                self.tools_view.active_tab = ToolsTab::UploadQueue;
                self.show_dashboard(ctx, DashboardPage::Tools);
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
                self.show_dashboard(ctx, DashboardPage::History(MediaFilter::All));
            }
            WorkflowActionKind::OpenPhotoEditor | WorkflowActionKind::OpenBackgroundRemover => {
                self.active_hotkey_override = None;
                self.tools_view.active_tab = if wf.action == WorkflowActionKind::OpenPhotoEditor {
                    ToolsTab::PhotoEditor
                } else {
                    ToolsTab::BackgroundRemover
                };
                self.show_dashboard(ctx, DashboardPage::Tools);
            }
            WorkflowActionKind::OpenLastInEditor => {
                self.active_hotkey_override = None;
                if let Some(latest) = self.history.latest_image().cloned() {
                    self.open_image_file_in_editor(ctx, &latest.file_path);
                }
            }
        }
    }

    fn dispatch_tray_click_action(&mut self, ctx: &egui::Context, action: TrayClickAction) {
        match action {
            TrayClickAction::OpenDashboard => {
                self.show_dashboard(ctx, self.dashboard_page.clone());
                if let Some(hwnd) = self.hwnd {
                    win32_window::bring_to_foreground(hwnd);
                }
            }
            TrayClickAction::CaptureRegion => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::SnapshotAnnotate);
            }
            TrayClickAction::CaptureRegionLight => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::SnapshotLight);
            }
            TrayClickAction::CaptureFullscreen => {
                self.capture_non_interactive(ctx, "fullscreen", None, None);
            }
            TrayClickAction::CaptureActiveWindow => {
                self.capture_non_interactive(ctx, "active_window", None, None);
            }
            TrayClickAction::ScrollingCapture => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::PickScrollingRegion);
            }
            TrayClickAction::OcrRegion => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::OcrRegion);
            }
            TrayClickAction::ColorPicker => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::ColorPicker);
            }
            TrayClickAction::RecordVideoRegion => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::PickVideoRegion);
            }
            TrayClickAction::RecordGifRegion => {
                self.open_capture_overlay(ctx, CaptureOverlayPurpose::PickGifRegion);
            }
            TrayClickAction::UploadClipboard => {
                self.upload_clipboard_content();
            }
            TrayClickAction::UploadFile => {
                self.prompt_and_upload_file();
            }
            TrayClickAction::None => {}
        }
    }

    fn ingest_external_file(
        &mut self,
        path: &Path,
        auto_upload: bool,
    ) -> Result<HistoryEntry, String> {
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
                thumb = generate_thumbnail(
                    &rgba,
                    &AppSettings::thumbnails_directory().join(tname),
                    480,
                    300,
                )
                .ok();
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

    fn prompt_and_upload_file(&mut self) {
        if let Some(path) = rfd::FileDialog::new().pick_file() {
            match self.ingest_external_file(&path, true) {
                Ok(entry) => self.set_status(format!("Uploading {}", entry.file_name)),
                Err(err) => self.set_status(format!("Upload failed: {err}")),
            }
        }
    }

    fn prompt_and_upload_folder(&mut self, _ctx: &egui::Context) {
        let Some(folder) = rfd::FileDialog::new().pick_folder() else { return };
        let Ok(output) = self.settings.generate_output_path("zip") else {
            self.set_status("Could not create an output path for the folder archive");
            return;
        };
        let tx = self.bg_job_tx.clone();
        let wake = Arc::clone(&self.ui_wake_fn);
        self.set_status("Preparing folder archive…");
        thread::spawn(move || {
            use std::os::windows::process::CommandExt;

            let archive_name = format!(".rustyshare-{}.zip", uuid::Uuid::new_v4());
            let temporary = output.with_file_name(&archive_name);
            let result = (|| {
                let archived = std::process::Command::new("tar.exe")
                    .args(["-a", "-cf"]).arg(&temporary).arg("--exclude").arg(&archive_name)
                    .args(["-C"]).arg(&folder).args(["--", "."])
                    .creation_flags(0x08000000).output().map_err(|err| err.to_string())?;
                if !archived.status.success() {
                    return Err(String::from_utf8_lossy(&archived.stderr).trim().to_owned());
                }
                std::fs::rename(&temporary, &output).map_err(|err| err.to_string())?;
                Ok(output)
            })();
            let _ = std::fs::remove_file(&temporary);
            send_bg_job(&tx, &wake, BackgroundJobResult::FolderArchived(result));
        });
    }

    fn upload_clipboard_content(&mut self) {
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
            Ok(text) if !text.trim().is_empty() => {
                self.upload_raw_text(&text);
            }
            Ok(_) => self.set_status("Clipboard text is empty"),
            Err(err) => self.set_status(format!("Clipboard empty: {err}")),
        }
    }

    fn shorten_clipboard_url(&mut self) {
        let url = read_text_from_clipboard().ok().and_then(|text| url::Url::parse(text.trim()).ok())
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
        let wake = Arc::clone(&self.ui_wake_fn);
        thread::spawn(move || {
            let result = shorten_url_with_credentials(url.as_str(), &settings, &api_key, &endpoint);
            send_bg_job(
                &tx,
                &wake,
                BackgroundJobResult::ShortenedClipboardUrl(result),
            );
        });
    }

    fn upload_raw_text(&mut self, text: &str) {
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

    fn delete_remote_entry(&mut self, id: &str) {
        let Some(entry) = self.history.find_by_id(id).cloned() else {
            return;
        };
        let Some(del_url) = entry.deletion_url.clone() else {
            self.set_status("No remote deletion URL is stored for this item");
            return;
        };
        let tx = self.bg_job_tx.clone();
        let wake = Arc::clone(&self.ui_wake_fn);
        let fname = entry.file_name.clone();
        let extra_destinations = self.settings.uploader.extra_destinations.clone();
        self.set_status(format!("Requesting remote delete for {fname}..."));
        thread::spawn(move || {
            let res = crate::uploader::privatebin::delete_if_paste_url(&del_url, &extra_destinations)
                .unwrap_or_else(|| delete_remote_url(&del_url))
                .map(|()| format!("Remote upload deleted for {fname}"));
            send_bg_job(&tx, &wake, BackgroundJobResult::RemoteDeleted(res));
        });
    }
}

fn parse_startup_cli_action(args: &[String]) -> Option<(bool, PathBuf)> {
    let mut i = 1usize;
    while i < args.len() {
        if args[i] == "--upload" {
            if let Some(p) = args.get(i + 1) {
                return Some((true, PathBuf::from(p)));
            }
        } else if args[i] == "--edit" {
            if let Some(p) = args.get(i + 1) {
                return Some((false, PathBuf::from(p)));
            }
        }
        i += 1;
    }
    None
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

    let remaining = Duration::from_secs(4)
        .saturating_sub(elapsed)
        .max(Duration::from_millis(50));
    ctx.request_repaint_after(remaining);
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

struct TitlebarThemeButton {
    rect: egui::Rect,
    clicked: bool,
}

fn titlebar_theme_button(
    ui: &mut egui::Ui,
    palette: &AppPalette,
    preset: ThemePreset,
    open: bool,
    tip_summary: &str,
    tip_usage: &str,
) -> TitlebarThemeButton {
    let (rect, raw_resp) =
        ui.allocate_exact_size(egui::Vec2::new(30.0, 26.0), egui::Sense::click());
    raw_resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip_summary));
    let resp = with_usage_tip(raw_resp, tip_summary, tip_usage);
    let hovered = resp.hovered();
    let fill = if open || hovered {
        palette.hover_bg
    } else {
        Color32::TRANSPARENT
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(4), fill);
    if open || hovered {
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(4),
            egui::Stroke::new(
                1.0_f32,
                if open {
                    palette.accent
                } else {
                    palette.card_border
                },
            ),
            egui::StrokeKind::Inside,
        );
    }
    let icon_rect = egui::Rect::from_center_size(
        rect.center() - egui::Vec2::new(0.0, 1.0),
        egui::Vec2::new(16.0, 16.0),
    );
    paint_theme_icon(
        ui.painter(),
        icon_rect,
        ThemeIcon::for_preset(preset),
        palette.accent,
        palette.accent,
    );
    paint_theme_mode_badge(
        ui.painter(),
        egui::Pos2::new(icon_rect.right() - 1.0, icon_rect.bottom() + 0.5),
        4.2_f32,
        preset.is_dark(),
        palette.accent,
        if fill == Color32::TRANSPARENT {
            palette.header_bg
        } else {
            fill
        },
    );
    TitlebarThemeButton {
        rect,
        clicked: resp.clicked(),
    }
}

fn titlebar_icon_button(
    ui: &mut egui::Ui,
    palette: &AppPalette,
    icon: SidebarIcon,
    active: bool,
    danger_hover: bool,
    tip_summary: &str,
    tip_usage: &str,
) -> bool {
    let (rect, raw_resp) = ui.allocate_exact_size(egui::Vec2::new(30.0, 26.0), egui::Sense::click());
    raw_resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip_summary));
    let resp = with_usage_tip(raw_resp, tip_summary, tip_usage);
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
    resp.clicked()
}

fn build_ui_wake_fn(
    ctx: egui::Context,
    hwnd: Option<isize>,
    is_hidden_in_tray: Arc<AtomicBool>,
) -> Arc<dyn Fn() + Send + Sync> {
    Arc::new(move || {
        if is_hidden_in_tray.load(Ordering::Acquire) {
            if let Some(raw) = hwnd {
                if !win32_window::is_window_visible(raw) {
                    win32_window::park_hidden_window_offscreen(raw);
                }
            }
        }
        // Native WM_PAINT wake: winit's own user-event -> request_redraw path can be
        // dropped by egui's repaint gating on some display drivers (seen on VMs), after
        // which every later request_repaint() is swallowed and the event loop sleeps
        // forever. Invalidating the HWND guarantees a paint pass that drains tray,
        // hotkey, IPC and show-window events.
        if let Some(raw) = hwnd {
            win32_window::wake_hidden_window(raw);
        }
        ctx.request_repaint();
    })
}

fn send_bg_job(
    tx: &Sender<BackgroundJobResult>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    job: BackgroundJobResult,
) {
    let _ = tx.send(job);
    wake();
}

fn create_sample_video_with_waveform(path: &std::path::Path) -> Result<(), String> {
    let width = 640u32;
    let height = 360u32;
    let fps = 30u32;
    let total_frames = 45i64;
    let writer = crate::recording::video_mp4::Mp4SinkWriter::create(
        path, width, height, fps, 1_500, true,
    )?;

    let stride = (width * 4) as usize;
    let mut frame_bgra = vec![0u8; stride * (height as usize)];
    for y in 0..(height as usize) {
        for x in 0..(width as usize) {
            let off = y * stride + x * 4;
            let header = (40..78).contains(&y) && (44..596).contains(&x);
            let card = (40..320).contains(&y) && (44..596).contains(&x);
            if header {
                frame_bgra[off] = 246;
                frame_bgra[off + 1] = 124;
                frame_bgra[off + 2] = 47;
            } else if card {
                frame_bgra[off] = 52;
                frame_bgra[off + 1] = 44;
                frame_bgra[off + 2] = 36;
            } else {
                frame_bgra[off] = 34;
                frame_bgra[off + 1] = 26;
                frame_bgra[off + 2] = 22;
            }
            frame_bgra[off + 3] = 255;
        }
    }

    let frame_dur_hns = 10_000_000i64 / (fps as i64);
    for idx in 0..total_frames {
        writer.write_video_frame(&frame_bgra, idx * frame_dur_hns, frame_dur_hns)?;
    }

    let chunk_frames = (AUDIO_SAMPLE_RATE / 50) as usize;
    let mut pcm = vec![0i16; chunk_frames * 2];
    for chunk_idx in 0..75i64 {
        let phase_sec = (chunk_idx as f32) * 0.02;
        // Modulate amplitude over time (loud bursts + brief quiet dip) so waveform bars show clear shape.
        let envelope = if (0.88..=1.08).contains(&phase_sec) {
            0.0
        } else {
            0.35 + 0.65 * (phase_sec * 5.2).sin().abs()
        };
        for i in 0..chunk_frames {
            let t = ((chunk_idx as usize * chunk_frames + i) as f32) / (AUDIO_SAMPLE_RATE as f32);
            let sample = ((t * 440.0 * std::f32::consts::TAU).sin() * 18_000.0 * envelope) as i16;
            pcm[i * 2] = sample;
            pcm[i * 2 + 1] = sample;
        }
        writer.write_audio_pcm(&pcm, chunk_idx * 200_000, 200_000)?;
    }

    writer.finalize()
}