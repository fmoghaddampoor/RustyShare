//! Phase 1 GPUI desktop application shell, event-driven tray/hotkey/IPC loop, and dashboard frame.

use crate::audio::{sounds, AudioControlCmd, AUDIO_SAMPLE_RATE};
use crate::capture::{
    capture_active_window, capture_monitor, capture_primary_monitor, capture_rect,
    capture_scrolling_region_with_options, capture_virtual_screen, copy_file_to_clipboard,
    copy_image_to_clipboard, copy_text_to_clipboard, draw_cursor_onto_rgba, enumerate_monitors,
    enumerate_visible_windows, generate_thumbnail, get_cursor_screen_pos, get_foreground_window_meta,
    get_primary_monitor_rect, get_virtual_screen_rect, read_image_from_clipboard,
    read_text_from_clipboard, save_image_to_file, save_image_with_options, CaptureRect,
    ScrollingCaptureUpdate, ScrollingOptions,
};
use crate::config::settings::DashboardPlacement;
use crate::config::{
    AppSettings, FilenameContext, HotkeyAction, HotkeyTaskOverride, ImageFormatSetting,
    ThemeMode, TrayClickAction, WindowLayout, WorkflowActionKind,
};
use crate::editor::{rasterize_annotations, Annotation};
use crate::history::{HistoryEntry, HistoryStore, MediaFilter, MediaKind};
use crate::hotkeys::HotkeyManager;
use crate::ipc::{IpcRequest, IpcResponse, IpcServer, PendingIpcCommand};
use crate::logging::set_crash_breadcrumb;
use crate::ocr::{recognize_rgba_image, OcrExtractionResult};
use crate::recording::{
    convert_mp4_to_gif, trim_mp4_clip, CompletedRecording, PostProcessResult, RecordingManager,
    RecordingMode,
};
use crate::tools::{
    apply_effect_layer, apply_effect_preset, apply_effect_stack, check_github_latest_release,
    create_thumbnail_image, decode_qr_from_image, ImageEffectLayer, UpdateCheckInfo, WatermarkCorner,
};
use crate::tray::{TrayAction, TrayClickKind, TrayController};
use crate::ui::capture_overlay_gpui::{CaptureOverlayView, CapturePurpose};
use crate::ui::capture_toast::{NOTIFICATION_WINDOW_HEIGHT, NOTIFICATION_WINDOW_WIDTH};
use crate::ui::hud_window_gpui::RecordingHudView;
use crate::ui::icons::{rustyshare_emblem, sidebar_icon, SidebarIcon};
use crate::ui::pinned_window_gpui::open_pinned_snip_window;
use crate::ui::toast_window_gpui::CaptureToastView;
use crate::ui::widgets::{
    accent_button, bind_text_input_keys, modal_backdrop, section_card, status_badge, styled_button,
    usage_tooltip, TextInput,
};
use crate::ui::{
    apply_theme_with_custom, configure_fonts, rgb_u8, rgba_u8, win32_window, AppPalette,
};
use crate::uploader::http_client::{track_upload, UploadTransfer};
use crate::uploader::oauth::OAuthSession;
use crate::uploader::queue::UploadPreferences;
use crate::uploader::{
    delete_remote_url, download_url_to_file, format_uploaded_url, resolve_provider_for_kind,
    run_external_cli_action, shorten_url_with_credentials, upload_file_with_settings,
    OAuthProvider, UploadContentKind, UploadOutcome, UploadQueueManager, UploaderProvider,
    UrlShortenerProvider, UrlShortenerSettings, WatchFolderHit, WatchFolderTracker,
};
use crossbeam_channel::{Receiver, Sender};
use gpui::{
    div, prelude::*, px, size, AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, Context,
    Entity, FontWeight, MouseButton, Point, QuitMode, Size, Subscription, TitlebarOptions,
    Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowOptions,
};
use image::{ImageFormat, RgbaImage};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

/// Active page inside the RustyShare main dashboard window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DashboardPage {
    Home,
    History(MediaFilter),
    Tools,
    Hotkeys,
    Settings,
    Viewer(String),
    Editor,
}

/// Sub-tab of the GPUI Tools & Utilities workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolsTab {
    UploadQueue,
    Effects,
    QrCode,
    Colors,
    Combine,
    Split,
    BatchConvert,
    HashCheck,
    DirIndexer,
    Ocr,
    CodeShot,
    DnsChanger,
    Network,
    BackgroundRemover,
    PhotoEditor,
}

/// Sub-tab of the GPUI Settings workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Image,
    VideoAudio,
    Uploaders,
    McpControl,
    Updates,
}

/// Display style for the capture history page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryViewMode {
    Grid,
    List,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WakeSignal {
    TrayEvent,
    HotkeyEvent,
    IpcEvent,
    ShowWindowEvent,
    BackgroundJob,
    ExitRequested,
}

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
    OcrFinished {
        name: String,
        result: Result<OcrExtractionResult, String>,
    },
}

/// Pending video recording delayed by the configured countdown.
#[derive(Debug, Clone)]
pub(crate) struct PendingVideoCountdown {
    pub rect: CaptureRect,
    pub max_duration_secs: Option<f64>,
    pub total_secs: u32,
    pub start_at: Instant,
}

/// Upload awaiting confirmation before it is sent to the provider.
pub(crate) struct PendingUpload {
    pub entry_id: String,
    pub file_path: PathBuf,
    pub copy_url: bool,
    pub provider: UploaderProvider,
    pub preferences: UploadPreferences,
}

/// Parses `--upload <path>` or `--edit <path>` CLI flags intended for a running instance.
pub fn parse_startup_cli_action(args: &[String]) -> Option<(bool, PathBuf)> {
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

/// Launches RustyShare's event-driven GPUI application runtime (`QuitMode::Explicit`).
pub fn run_gpui_app(
    start_minimized_override: bool,
    pending_startup_cli: Option<(bool, PathBuf)>,
) {
    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx: &mut App| {
            configure_fonts(cx);
            bind_text_input_keys(cx);

            let (wake_tx, wake_rx) = async_channel::unbounded::<WakeSignal>();
            let app_exited = Arc::new(AtomicBool::new(false));
            let core = cx.new(|_| {
                RustyShareCore::new(
                    start_minimized_override,
                    pending_startup_cli,
                    wake_tx.clone(),
                    Arc::clone(&app_exited),
                )
            });

            let start_minimized = core.read(cx).settings.start_minimized_to_tray;
            let window_closed_sub = cx.on_window_closed({
                let core = core.clone();
                move |cx, window_id| {
                    core.update(cx, |core, cx| {
                        let matches_dashboard = core
                            .dashboard_window
                            .as_ref()
                            .is_some_and(|handle| handle.window_id() == window_id);
                        if matches_dashboard {
                            core.dashboard_window = None;
                            core.dashboard_hwnd = None;
                            cx.notify();
                        }
                    });
                }
            });

            cx.spawn(async move |cx: &mut AsyncApp| {
                let _window_closed_guard = window_closed_sub;

                if !start_minimized {
                    if let Err(err) = open_or_focus_dashboard(&core, cx).await {
                        log::error!("Failed to open initial GPUI dashboard: {err:#}");
                    }
                } else {
                    log::info!(
                        "RustyShare GPUI shell started minimized in tray (0 windows open)"
                    );
                }

                let has_cli = cx.update(|cx| core.read(cx).pending_startup_cli.is_some());
                if has_cli {
                    process_startup_cli(&core, cx).await;
                }

                while let Ok(first_signal) = wake_rx.recv().await {
                    let mut signals = vec![first_signal];
                    while let Ok(extra) = wake_rx.try_recv() {
                        signals.push(extra);
                    }

                    let mut exit_now = signals.contains(&WakeSignal::ExitRequested);
                    if !exit_now {
                        exit_now = handle_wake_batch(&core, &signals, cx).await;
                    }

                    if exit_now {
                        cx.update(|cx| {
                            core.update(cx, |core, _| {
                                core.shutdown();
                            });
                            cx.quit();
                        });
                        break;
                    }
                }
                anyhow::Ok(())
            })
            .detach_and_log_err(cx);
        });
}

struct RustyShareCore {
    settings: AppSettings,
    palette: AppPalette,
    history: HistoryStore,
    recorder: RecordingManager,
    tray: Option<TrayController>,
    hotkey_mgr: Option<HotkeyManager>,
    ipc_server: Option<IpcServer>,
    ipc_tx: Sender<PendingIpcCommand>,
    ipc_rx: Receiver<PendingIpcCommand>,
    ipc_wake_fn: Arc<dyn Fn() + Send + Sync>,
    _show_window_waiter: Option<win32_window::ShowWindowWaiter>,
    wake_tx: async_channel::Sender<WakeSignal>,
    app_exited: Arc<AtomicBool>,
    dashboard_window: Option<AnyWindowHandle>,
    dashboard_hwnd: Option<isize>,
    dashboard_page: DashboardPage,
    is_dashboard_maximized: bool,
    saved_window_layout: WindowLayout,
    show_about_dialog: bool,
    status_message: Option<String>,
    available_update: Option<UpdateCheckInfo>,
    bg_job_tx: Sender<BackgroundJobResult>,
    bg_job_rx: Receiver<BackgroundJobResult>,
    pending_startup_cli: Option<(bool, PathBuf)>,
    exiting: bool,
    show_window_requested: bool,
    // Auxiliary windows
    overlay_window: Option<AnyWindowHandle>,
    overlay_hwnd: Option<isize>,
    overlay_opened_from_dashboard: bool,
    toast_window: Option<AnyWindowHandle>,
    toast_hwnd: Option<isize>,
    hud_window: Option<AnyWindowHandle>,
    hud_hwnd: Option<isize>,
    next_pin_offset: usize,
    // Capture / recording workflow state
    capture_delay_secs: u64,
    pending_delayed_capture: Option<(Instant, CapturePurpose)>,
    last_capture_region: Option<CaptureRect>,
    active_hotkey_override: Option<HotkeyTaskOverride>,
    scrolling_rx: Option<Receiver<ScrollingCaptureUpdate>>,
    scrolling_preview: Option<RgbaImage>,
    auto_capture_region: Option<CaptureRect>,
    auto_capture_next_at: Option<Instant>,
    auto_capture_count: u32,
    pending_recording_stop_reply: Option<Sender<IpcResponse>>,
    recording_border: Option<crate::ui::recording_border::RecordingBorderOverlay>,
    pending_video_countdown: Option<PendingVideoCountdown>,
    // Uploads and watch folders
    upload_queue: UploadQueueManager,
    pending_uploads: VecDeque<PendingUpload>,
    upload_results: VecDeque<(String, String)>,
    watch_tracker: WatchFolderTracker,
    next_watch_poll_at: Instant,
    next_history_check_at: Instant,
    // Modals and panel state
    upload_text_modal: Option<String>,
    upload_url_modal: Option<String>,
    oauth_modal: Option<(OAuthProvider, String, String)>,
    after_capture_menu: Option<(HistoryEntry, RgbaImage)>,
    show_ocr_dialog: bool,
    ocr_busy: bool,
    ocr_source_name: String,
    ocr_result: Option<Result<OcrExtractionResult, String>>,
    update_downloading: bool,
    ffmpeg_installing: bool,
    downloaded_update: Option<PathBuf>,
    history_view_mode: HistoryViewMode,
    history_search: String,
    history_selected: std::collections::HashSet<String>,
    history_show_favorites: bool,
    settings_tab: SettingsTab,
    tools_tab: ToolsTab,
    tools_status: Option<String>,
    tools_qr_text: String,
    tools_qr_image: Option<RgbaImage>,
    tools_qr_decode: Option<Result<Vec<String>, String>>,
    tools_preview_image: Option<RgbaImage>,
    tools_preview_name: String,
    tools_effect_preview: Option<RgbaImage>,
    tools_effect_source: Option<RgbaImage>,
    tools_combine_images: Vec<(String, RgbaImage)>,
    tools_split_images: Vec<RgbaImage>,
    tools_color_input: String,
    tools_color_result: Option<crate::tools::ColorVariants>,
    tools_hash_result: Option<Result<crate::tools::FileHashReport, String>>,
    tools_index_html: Option<String>,
    tools_code_text: String,
    tools_code_title: String,
    tools_network_adapters: Vec<String>,
    tools_selected_adapter: usize,
    tools_dns_status: Option<String>,
    tools_background_image: Option<(String, RgbaImage)>,
    tools_background_preview: Option<RgbaImage>,
    tools_background_tolerance: u8,
    pending_editor_image: Option<(Option<PathBuf>, RgbaImage)>,
    editor_view: Option<Entity<crate::ui::editor_gpui::EditorCanvasView>>,
}

impl RustyShareCore {
    fn new(
        start_minimized_override: bool,
        pending_startup_cli: Option<(bool, PathBuf)>,
        wake_tx: async_channel::Sender<WakeSignal>,
        app_exited: Arc<AtomicBool>,
    ) -> Self {
        let mut settings = AppSettings::load();
        if start_minimized_override {
            settings.start_minimized_to_tray = true;
        }
        let saved_window_layout = settings.window_layout.clone();
        let is_dashboard_maximized = saved_window_layout.dashboard.is_none_or(|d| d.maximized);
        let palette = apply_theme_with_custom(settings.theme, Some(&settings.custom_theme));

        let tx_show = wake_tx.clone();
        let show_window_waiter = win32_window::ShowWindowEvent::create_default().and_then(|ev| {
            ev.spawn_waiter(move || {
                let _ = tx_show.try_send(WakeSignal::ShowWindowEvent);
            })
        });

        let tx_tray = wake_tx.clone();
        let exit_flag = Arc::clone(&app_exited);
        let tray = match TrayController::new(move |is_exit| {
            if is_exit {
                let _ = tx_tray.try_send(WakeSignal::ExitRequested);
                let flag = Arc::clone(&exit_flag);
                thread::spawn(move || {
                    thread::sleep(Duration::from_millis(850));
                    if !flag.load(Ordering::Acquire) {
                        log::warn!("Tray Exit watchdog forcing clean exit");
                        std::process::exit(0);
                    }
                });
            } else {
                let _ = tx_tray.try_send(WakeSignal::TrayEvent);
            }
        }) {
            Ok(controller) => Some(controller),
            Err(err) => {
                log::warn!("Tray initialization failed: {err}");
                None
            }
        };

        let tx_hk = wake_tx.clone();
        let hotkey_mgr = match HotkeyManager::new_with_wake(&settings.hotkeys, move || {
            let _ = tx_hk.try_send(WakeSignal::HotkeyEvent);
        }) {
            Ok(manager) => Some(manager),
            Err(err) => {
                log::warn!("Global hotkey initialization failed: {err}");
                None
            }
        };

        let (ipc_tx, ipc_rx) = crossbeam_channel::unbounded::<PendingIpcCommand>();
        let tx_ipc_wake = wake_tx.clone();
        let ipc_wake_fn: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = tx_ipc_wake.try_send(WakeSignal::IpcEvent);
        });
        let ipc_server = if settings.mcp_ipc_enabled {
            match IpcServer::start(settings.mcp_ipc_port, ipc_tx, ipc_wake_fn) {
                Ok(srv) => Some(srv),
                Err(err) => {
                    log::warn!("Failed to start MCP IPC server: {err}");
                    None
                }
            }
        } else {
            None
        };

        let (bg_job_tx, bg_job_rx) = crossbeam_channel::unbounded::<BackgroundJobResult>();
        if settings.check_updates_on_startup {
            let tx_upd = bg_job_tx.clone();
            let tx_wake = wake_tx.clone();
            thread::spawn(move || {
                let res = check_github_latest_release("fmoghaddampoor/RustyShare");
                let _ = tx_upd.send(BackgroundJobResult::UpdateChecked(res));
                let _ = tx_wake.try_send(WakeSignal::BackgroundJob);
            });
        }

        let history = HistoryStore::load_default();
        log::info!(
            "RustyShare GPUI core ready: tray_ok={}, hotkeys_ok={}, ipc_ok={}, history_entries={}, start_minimized={}",
            tray.is_some(),
            hotkey_mgr.is_some(),
            ipc_server.is_some(),
            history.entries().len(),
            settings.start_minimized_to_tray
        );

        Self {
            settings,
            palette,
            history,
            recorder: RecordingManager::new(),
            tray,
            hotkey_mgr,
            ipc_server,
            ipc_rx,
            _show_window_waiter: show_window_waiter,
            wake_tx,
            app_exited,
            dashboard_window: None,
            dashboard_hwnd: None,
            dashboard_page: DashboardPage::Home,
            is_dashboard_maximized,
            saved_window_layout,
            show_about_dialog: false,
            status_message: None,
            available_update: None,
            bg_job_rx,
            pending_startup_cli,
            exiting: false,
        }
    }

    fn toggle_theme(&mut self) {
        self.settings.theme = match self.settings.theme {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        };
        self.palette =
            apply_theme_with_custom(self.settings.theme, Some(&self.settings.custom_theme));
        if let Err(err) = self.settings.save() {
            log::warn!("Failed to persist theme toggle: {err}");
        }
    }

    fn set_status(&mut self, msg: impl Into<String>) {
        self.status_message = Some(msg.into());
    }

    fn request_exit(&mut self) {
        self.exiting = true;
        self.shutdown();
        let _ = self.wake_tx.try_send(WakeSignal::ExitRequested);
    }

    fn shutdown(&mut self) {
        self.exiting = true;
        self.app_exited.store(true, Ordering::Release);
        self.save_dashboard_placement();
        if let Some(tray) = self.tray.take() {
            tray.remove_icon();
        }
        self.ipc_server.take();
        self.hotkey_mgr.take();
        self._show_window_waiter.take();
    }

    fn save_dashboard_placement(&mut self) {
        let Some(hwnd) = self.dashboard_hwnd else {
            return;
        };
        if let Some(bounds) = win32_window::dashboard_bounds(hwnd) {
            let previous_restored = self
                .saved_window_layout
                .dashboard
                .and_then(|d| d.restored_bounds)
                .or_else(|| self.saved_window_layout.dashboard.map(|d| d.bounds));
            let restored_bounds = if self.is_dashboard_maximized {
                previous_restored.or(Some(bounds))
            } else {
                Some(bounds)
            };
            let placement = DashboardPlacement {
                bounds,
                restored_bounds,
                maximized: self.is_dashboard_maximized,
            };
            self.saved_window_layout.dashboard = Some(placement);
            self.settings.window_layout.dashboard = Some(placement);
            if let Err(err) = self.settings.save() {
                log::warn!("Failed to persist dashboard window layout: {err}");
            }
        }
    }

    fn build_status_response(&self, message: &str) -> IpcResponse {
        IpcResponse::Ok {
            message: message.to_string(),
            entry: None,
            is_recording: self.recorder.is_recording(),
            recording_mode: self.recorder.state().map(|s| s.mode),
            output_path: None,
            elapsed_secs: self.recorder.state().map(|s| s.elapsed_secs()),
        }
    }
}

struct DashboardView {
    core: Entity<RustyShareCore>,
    quick_filter_input: Entity<TextInput>,
    _core_sub: Subscription,
}

impl DashboardView {
    fn new(core: Entity<RustyShareCore>, cx: &mut Context<Self>) -> Self {
        let palette = core.read(cx).palette.clone();
        let quick_filter_input = cx.new(|cx| {
            TextInput::new(
                cx,
                "",
                "Quick command or filter (Phases 2-4 wire full views)...",
                palette,
            )
        });
        let _core_sub = cx.observe(&core, |this, core_entity, cx| {
            let palette = core_entity.read(cx).palette.clone();
            this.quick_filter_input.update(cx, |input, cx| {
                input.set_palette(palette, cx);
            });
            cx.notify();
        });
        Self {
            core,
            quick_filter_input,
            _core_sub,
        }
    }

    fn render_titlebar(
        &self,
        palette: &AppPalette,
        is_dark: bool,
        is_maximized: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_maximized = window.is_maximized() || is_maximized;
        let core_theme = self.core.clone();
        let core_close = self.core.clone();

        div()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .h(px(38.0))
            .px(px(12.0))
            .bg(palette.header_bg)
            .border_b_1()
            .border_color(palette.card_border)
            .child(
                div()
                    .id("titlebar-drag-area")
                    .flex()
                    .flex_1()
                    .items_center()
                    .gap(px(8.0))
                    .h_full()
                    .on_mouse_down(MouseButton::Left, |event, window, _| {
                        if event.click_count >= 2 {
                            window.zoom_window();
                        } else {
                            window.start_window_move();
                        }
                    })
                    .child(rustyshare_emblem(18.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.text_primary)
                            .child(concat!("RustyShare v", env!("CARGO_PKG_VERSION"))),
                    )
                    .child(status_badge(
                        "GPUI Phase 1",
                        rgba_u8(47, 124, 246, 36),
                        palette.accent,
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child({
                        let tip_palette = palette.clone();
                        let hover_bg = palette.hover_bg;
                        div()
                            .id("titlebar-theme-btn")
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(28.0))
                            .h(px(26.0))
                            .rounded_sm()
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover_bg))
                            .tooltip(move |_window, cx| {
                                usage_tooltip(
                                    &tip_palette,
                                    "Toggle Color Theme",
                                    "Switch between Dark Mode and Light Mode.",
                                    cx,
                                )
                            })
                            .on_click(move |_, _, cx| {
                                core_theme.update(cx, |core, cx| {
                                    core.toggle_theme();
                                    cx.notify();
                                });
                            })
                            .child(sidebar_icon(
                                if is_dark {
                                    SidebarIcon::ThemeSun
                                } else {
                                    SidebarIcon::ThemeMoon
                                },
                                15.0,
                                palette.text_primary,
                            ))
                    })
                    .child({
                        let hover = palette.hover_bg;
                        let fg = palette.text_primary;
                        div()
                            .id("titlebar-min-btn")
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(30.0))
                            .h(px(26.0))
                            .rounded_sm()
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover))
                            .on_click(|_, window, _| {
                                window.minimize_window();
                            })
                            .child(sidebar_icon(SidebarIcon::WindowMinimize, 14.0, fg))
                    })
                    .child({
                        let hover = palette.hover_bg;
                        let fg = palette.text_primary;
                        let core_max = self.core.clone();
                        div()
                            .id("titlebar-max-btn")
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(30.0))
                            .h(px(26.0))
                            .rounded_sm()
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover))
                            .on_click(move |_, window, cx| {
                                window.zoom_window();
                                core_max.update(cx, |core, cx| {
                                    core.is_dashboard_maximized = window.is_maximized();
                                    core.save_dashboard_placement();
                                    cx.notify();
                                });
                            })
                            .child(sidebar_icon(
                                if is_maximized {
                                    SidebarIcon::WindowRestore
                                } else {
                                    SidebarIcon::WindowMaximize
                                },
                                14.0,
                                fg,
                            ))
                    })
                    .child({
                        let danger = palette.danger;
                        let fg = palette.text_primary;
                        div()
                            .id("titlebar-close-btn")
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(30.0))
                            .h(px(26.0))
                            .rounded_sm()
                            .cursor_pointer()
                            .hover(move |s| s.bg(danger))
                            .on_click(move |_, window, cx| {
                                let close_to_tray = core_close.update(cx, |core, _| {
                                    core.save_dashboard_placement();
                                    core.settings.close_to_tray
                                });
                                if close_to_tray {
                                    window.remove_window();
                                } else {
                                    core_close.update(cx, |core, _| {
                                        core.shutdown();
                                    });
                                    cx.quit();
                                }
                            })
                            .child(sidebar_icon(SidebarIcon::WindowClose, 14.0, fg))
                    }),
            )
    }

    fn render_sidebar_rail(
        &self,
        palette: &AppPalette,
        current_page: &DashboardPage,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let nav_items: &[(DashboardPage, SidebarIcon, &str, &str)] = &[
            (
                DashboardPage::Home,
                SidebarIcon::HomeShortcuts,
                "Home",
                "nav-home",
            ),
            (
                DashboardPage::History(MediaFilter::All),
                SidebarIcon::History,
                "History",
                "nav-history",
            ),
            (
                DashboardPage::Tools,
                SidebarIcon::Tools,
                "Tools",
                "nav-tools",
            ),
            (
                DashboardPage::Hotkeys,
                SidebarIcon::Hotkeys,
                "Hotkeys",
                "nav-hotkeys",
            ),
            (
                DashboardPage::Settings,
                SidebarIcon::Settings,
                "Settings",
                "nav-settings",
            ),
        ];

        let mut rail = div()
            .flex()
            .flex_col()
            .justify_between()
            .w(px(210.0))
            .h_full()
            .p(px(12.0))
            .bg(palette.sidebar_bg)
            .border_r_1()
            .border_color(palette.card_border);

        let mut top = div().flex().flex_col().gap(px(6.0)).child(
            div()
                .px(px(8.0))
                .pb(px(4.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.text_secondary)
                .child("DASHBOARD (PHASE 1 SHELL)"),
        );

        for (page, icon, label, id_str) in nav_items {
            let active = matches_page(current_page, page);
            let target_page = page.clone();
            let core_nav = self.core.clone();
            let bg = if active {
                palette.accent
            } else {
                rgba_u8(0, 0, 0, 0)
            };
            let hover_bg = if active {
                palette.accent_hover()
            } else {
                palette.hover_bg
            };
            let fg = if active {
                rgb_u8(255, 255, 255)
            } else {
                palette.text_primary
            };

            top = top.child(
                div()
                    .id(*id_str)
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded_md()
                    .bg(bg)
                    .text_size(px(13.0))
                    .text_color(fg)
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .on_click(move |_, _, cx| {
                        core_nav.update(cx, |core, cx| {
                            core.dashboard_page = target_page.clone();
                            cx.notify();
                        });
                    })
                    .child(sidebar_icon(*icon, 16.0, fg))
                    .child(*label),
            );
        }

        let core_about = self.core.clone();
        let core_folder = self.core.clone();
        let bottom = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .pt(px(8.0))
            .border_t_1()
            .border_color(palette.card_border)
            .child(
                styled_button("nav-folder", "Screenshots Folder", palette).on_click(
                    move |_, _, cx| {
                        let dir = core_folder.read(cx).settings.output_directory.clone();
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
                    },
                ),
            )
            .child(
                styled_button("nav-about", "About RustyShare", palette).on_click(move |_, _, cx| {
                    core_about.update(cx, |core, cx| {
                        core.show_about_dialog = true;
                        cx.notify();
                    });
                }),
            );

        rail = rail.child(top).child(bottom);
        let _ = cx;
        rail
    }
}

impl Render for DashboardView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (
            palette,
            page,
            page_title,
            tray_ok,
            hk_ok,
            ipc_port,
            ipc_enabled,
            ipc_running,
            history_count,
            status_msg,
            show_about,
            update_tag,
            is_dark,
            core_is_maximized,
        ) = {
            let core_ref = self.core.read(cx);
            (
                core_ref.palette.clone(),
                core_ref.dashboard_page.clone(),
                page_heading(&core_ref.dashboard_page),
                core_ref.tray.is_some(),
                core_ref.hotkey_mgr.is_some(),
                core_ref.settings.mcp_ipc_port,
                core_ref.settings.mcp_ipc_enabled,
                core_ref.ipc_server.is_some(),
                core_ref.history.entries().len(),
                core_ref.status_message.clone(),
                core_ref.show_about_dialog,
                core_ref
                    .available_update
                    .as_ref()
                    .map(|u| u.latest_version.clone()),
                core_ref.settings.theme == ThemeMode::Dark,
                core_ref.is_dashboard_maximized,
            )
        };

        let tray_badge = if tray_ok {
            status_badge("Tray: Active", rgba_u8(48, 164, 108, 36), palette.success)
        } else {
            status_badge(
                "Tray: Unavailable",
                rgba_u8(229, 72, 77, 36),
                palette.danger,
            )
        };
        let hk_badge = if hk_ok {
            status_badge(
                "Hotkeys: Registered",
                rgba_u8(48, 164, 108, 36),
                palette.success,
            )
        } else {
            status_badge("Hotkeys: Failed", rgba_u8(245, 166, 35, 36), palette.warning)
        };
        let ipc_label = if !ipc_enabled {
            "IPC: Disabled".to_string()
        } else if ipc_running {
            format!("IPC: 127.0.0.1:{ipc_port}")
        } else {
            format!("IPC: Failed ({ipc_port})")
        };
        let ipc_badge = if ipc_running {
            status_badge(ipc_label, rgba_u8(47, 124, 246, 36), palette.accent)
        } else {
            status_badge(ipc_label, rgba_u8(245, 166, 35, 36), palette.warning)
        };

        let core_hide = self.core.clone();
        let core_quit = self.core.clone();
        let core_about_close = self.core.clone();
        let tip_hide_palette = palette.clone();

        let body = div()
            .flex()
            .flex_1()
            .w_full()
            .h_full()
            .overflow_hidden()
            .child(self.render_sidebar_rail(&palette, &page, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .h_full()
                    .p(px(20.0))
                    .gap(px(16.0))
                    .bg(palette.window_bg)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .text_size(px(20.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(palette.text_primary)
                                            .child(page_title),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(palette.text_secondary)
                                            .child(format!(
                                                "Retained-mode GPUI 0.3.0 / Direct3D 11 runtime • {history_count} history entries loaded"
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(tray_badge)
                                    .child(hk_badge)
                                    .child(ipc_badge),
                            ),
                    )
                    .child(
                        section_card(
                            "Event-Driven Architecture Active",
                            Some(
                                "0% idle CPU via QuitMode::Explicit and async_channel background wakeups."
                                    .into(),
                            ),
                            &palette,
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(palette.text_primary)
                                .child("Phase 1 establishes the core GPUI foundation (fonts, theme tokens, vector icons, controls, tray/hotkey/IPC loop, and single-instance wakeup). Phases 2-4 port all dashboard pages, overlays, editor canvas, and dialogs onto GPUI."),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(palette.text_secondary)
                                        .child("GPUI TextInput check (supports cursor, selection, Ctrl+A/C/X/V):"),
                                )
                                .child(self.quick_filter_input.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .pt(px(4.0))
                                .child(
                                    accent_button("btn-hide-tray", "Close to Tray (Zero Windows)", &palette)
                                        .tooltip(move |_w, cx| {
                                            usage_tooltip(
                                                &tip_hide_palette,
                                                "Hide Dashboard to System Tray",
                                                "Removes the GPUI window cleanly while tray, hotkeys, and MCP IPC stay active at 0% idle CPU.",
                                                cx,
                                            )
                                        })
                                        .on_click(move |_, window, cx| {
                                            core_hide.update(cx, |core, _| {
                                                core.save_dashboard_placement();
                                            });
                                            window.remove_window();
                                        }),
                                )
                                .child(
                                    styled_button("btn-quit-app", "Quit RustyShare", &palette)
                                        .on_click(move |_, _, cx| {
                                            core_quit.update(cx, |core, _| {
                                                core.shutdown();
                                            });
                                            cx.quit();
                                        }),
                                ),
                        ),
                    )
                    .when_some(status_msg, |d, msg| {
                        d.child(
                            div()
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded_md()
                                .bg(palette.card_header_bg)
                                .border_1()
                                .border_color(palette.accent)
                                .text_size(px(12.5))
                                .text_color(palette.text_primary)
                                .child(msg),
                        )
                    })
                    .when_some(update_tag, |d, tag| {
                        d.child(
                            div()
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded_md()
                                .bg(palette.card_bg)
                                .border_1()
                                .border_color(palette.card_border)
                                .text_size(px(12.0))
                                .text_color(palette.text_secondary)
                                .child(format!("Release tag detected on GitHub: {tag}")),
                        )
                    }),
            );

        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(palette.window_bg)
            .text_color(palette.text_primary)
            .child(self.render_titlebar(&palette, is_dark, core_is_maximized, window, cx))
            .child(body)
            .when(show_about, |d| {
                d.child(
                    modal_backdrop("about-modal-backdrop", &palette).child(
                        section_card(
                            concat!("About RustyShare v", env!("CARGO_PKG_VERSION")),
                            Some("Native Rust screenshot, video/GIF recording, OCR, and uploader suite.".into()),
                            &palette,
                        )
                        .w(px(420.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(palette.text_secondary)
                                .child("GPUI 0.3.0 hardware-accelerated Direct3D 11 interface (Phase 1 runtime verified)."),
                        )
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .pt(px(6.0))
                                .child(
                                    accent_button("about-close-btn", "Close", &palette).on_click(
                                        move |_, _, cx| {
                                            core_about_close.update(cx, |core, cx| {
                                                core.show_about_dialog = false;
                                                cx.notify();
                                            });
                                        },
                                    ),
                                ),
                        ),
                    ),
                )
            })
    }
}

/// Processes a coalesced batch of background wake signals and returns `true` if exit was requested.
async fn handle_wake_batch(
    core: &Entity<RustyShareCore>,
    signals: &[WakeSignal],
    cx: &mut AsyncApp,
) -> bool {
    let mut need_dashboard = false;

    if signals.contains(&WakeSignal::ShowWindowEvent) {
        need_dashboard = true;
    }

    if signals.contains(&WakeSignal::TrayEvent) {
        let tray_actions = cx.update(|cx| {
            core.read(cx)
                .tray
                .as_ref()
                .map(|t| t.poll_actions())
                .unwrap_or_default()
        });
        for action in tray_actions {
            match action {
                TrayAction::Exit => return true,
                TrayAction::OpenDashboard => {
                    need_dashboard = true;
                }
                TrayAction::TrayClick(kind) => {
                    let click_action = cx.update(|cx| {
                        let c = core.read(cx);
                        match kind {
                            TrayClickKind::LeftClick => c.settings.tray_left_click,
                            TrayClickKind::MiddleClick => c.settings.tray_middle_click,
                            TrayClickKind::DoubleClick => c.settings.tray_double_click,
                        }
                    });
                    if click_action == TrayClickAction::OpenDashboard {
                        need_dashboard = true;
                    } else if click_action != TrayClickAction::None {
                        cx.update(|cx| {
                            core.update(cx, |core, cx| {
                                core.set_status(format!(
                                    "Tray click action {:?} is queued for Phase 2 UI port.",
                                    click_action
                                ));
                                cx.notify();
                            });
                        });
                    }
                }
                TrayAction::OpenTools => {
                    cx.update(|cx| {
                        core.update(cx, |core, _| {
                            core.dashboard_page = DashboardPage::Tools;
                        });
                    });
                    need_dashboard = true;
                }
                TrayAction::OpenHotkeys => {
                    cx.update(|cx| {
                        core.update(cx, |core, _| {
                            core.dashboard_page = DashboardPage::Hotkeys;
                        });
                    });
                    need_dashboard = true;
                }
                TrayAction::OpenSettings => {
                    cx.update(|cx| {
                        core.update(cx, |core, _| {
                            core.dashboard_page = DashboardPage::Settings;
                        });
                    });
                    need_dashboard = true;
                }
                TrayAction::OpenAbout => {
                    cx.update(|cx| {
                        core.update(cx, |core, _| {
                            core.show_about_dialog = true;
                        });
                    });
                    need_dashboard = true;
                }
                TrayAction::OpenScreenshotsFolder => {
                    let dir = cx.update(|cx| core.read(cx).settings.output_directory.clone());
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
                }
                other => {
                    cx.update(|cx| {
                        core.update(cx, |core, cx| {
                            core.set_status(format!(
                                "{other:?} will be enabled when Phases 2-3 complete."
                            ));
                            cx.notify();
                        });
                    });
                }
            }
        }
    }

    if signals.contains(&WakeSignal::HotkeyEvent) {
        let (hotkeys, workflows) = cx.update(|cx| {
            if let Some(hk) = core.read(cx).hotkey_mgr.as_ref() {
                (hk.poll_triggered(), hk.poll_triggered_workflows())
            } else {
                (Vec::new(), Vec::new())
            }
        });
        for action in hotkeys {
            if matches!(action, HotkeyAction::OpenLastInEditor) {
                need_dashboard = true;
            }
            cx.update(|cx| {
                core.update(cx, |core, cx| {
                    core.set_status(format!(
                        "Global hotkey {action:?} captured (Phases 2-3 wire capture flows)."
                    ));
                    cx.notify();
                });
            });
        }
        for wf in workflows {
            cx.update(|cx| {
                core.update(cx, |core, cx| {
                    core.set_status(format!(
                        "Workflow hotkey '{wf}' captured (Phases 2-3 wire execution)."
                    ));
                    cx.notify();
                });
            });
        }
    }

    if signals.contains(&WakeSignal::IpcEvent) {
        let commands: Vec<PendingIpcCommand> = cx.update(|cx| {
            let core_ref = core.read(cx);
            let mut batch = Vec::new();
            while let Ok(cmd) = core_ref.ipc_rx.try_recv() {
                batch.push(cmd);
            }
            batch
        });
        for cmd in commands {
            let (reply, open_window) = cx.update(|cx| {
                core.update(cx, |core, cx| match cmd.request {
                    IpcRequest::Ping => (core.build_status_response("pong"), false),
                    IpcRequest::GetStatus => (core.build_status_response("ok"), false),
                    IpcRequest::ReloadFromDisk => {
                        let reloaded = core.history.reload_if_modified();
                        cx.notify();
                        (
                            core.build_status_response(if reloaded {
                                "Reloaded history from disk"
                            } else {
                                "History already up to date"
                            }),
                            false,
                        )
                    }
                    IpcRequest::OpenEditor { file_path } => {
                        core.set_status(format!(
                            "Editor requested for {} (Phase 3 wires editor canvas).",
                            file_path.display()
                        ));
                        cx.notify();
                        (
                            core.build_status_response("GPUI Phase 1 acknowledged OpenEditor"),
                            true,
                        )
                    }
                    other => (
                        IpcResponse::Error {
                            message: format!(
                                "Operation {:?} is not yet wired in GPUI Phase 1 shell.",
                                std::mem::discriminant(&other)
                            ),
                        },
                        false,
                    ),
                })
            });
            let _ = cmd.reply_tx.send(reply);
            if open_window {
                need_dashboard = true;
            }
        }
    }

    if signals.contains(&WakeSignal::BackgroundJob) {
        let jobs: Vec<BackgroundJobResult> = cx.update(|cx| {
            let core_ref = core.read(cx);
            let mut batch = Vec::new();
            while let Ok(job) = core_ref.bg_job_rx.try_recv() {
                batch.push(job);
            }
            batch
        });
        cx.update(|cx| {
            core.update(cx, |core, cx| {
                for job in jobs {
                    match job {
                        BackgroundJobResult::UpdateChecked(Ok(info)) => {
                            core.available_update = Some(info);
                        }
                        BackgroundJobResult::UpdateChecked(Err(err)) => {
                            log::debug!("Startup update check skipped/failed: {err}");
                        }
                    }
                }
                cx.notify();
            });
        });
    }

    if need_dashboard {
        if let Err(err) = open_or_focus_dashboard(core, cx).await {
            log::error!("Failed to open or focus dashboard window: {err:#}");
        }
    }

    cx.update(|cx| core.read(cx).exiting)
}

/// Processes any `--upload` or `--edit` path supplied on cold startup.
async fn process_startup_cli(core: &Entity<RustyShareCore>, cx: &mut AsyncApp) {
    let action = cx.update(|cx| core.update(cx, |core, _| core.pending_startup_cli.take()));
    let Some((is_upload, path)) = action else {
        return;
    };
    cx.update(|cx| {
        core.update(cx, |core, cx| {
            let verb = if is_upload { "Upload" } else { "Edit" };
            core.set_status(format!(
                "Startup {verb} queued for {} (Phases 2-3 complete workflow).",
                path.display()
            ));
            cx.notify();
        });
    });
    if !is_upload {
        let _ = open_or_focus_dashboard(core, cx).await;
    }
}

/// Opens the GPUI dashboard window if closed, or focuses and restores it if already open.
async fn open_or_focus_dashboard(
    core: &Entity<RustyShareCore>,
    cx: &mut AsyncApp,
) -> anyhow::Result<()> {
    let existing = cx.update(|cx| {
        let c = core.read(cx);
        (c.dashboard_window, c.dashboard_hwnd, c.saved_window_layout.dashboard)
    });

    if let (Some(handle), hwnd_opt, saved_placement) = existing {
        cx.update(|cx| {
            if let Some(raw_hwnd) = hwnd_opt {
                if let Some(placement) = saved_placement {
                    let always_on_top = core.read(cx).settings.always_on_top;
                    win32_window::place_dashboard(
                        raw_hwnd,
                        placement.bounds,
                        placement.maximized,
                        always_on_top,
                    );
                } else {
                    win32_window::bring_to_foreground(raw_hwnd);
                }
            }
            cx.activate(true);
            let _ = handle.update(cx, |_, window, _| {
                window.activate_window();
            });
        });
        return Ok(());
    }

    let (work_x, work_y, work_w, work_h) = win32_window::get_primary_monitor_work_area_logical();
    let is_maximized = cx.update(|cx| core.read(cx).is_dashboard_maximized);
    let default_bounds = Bounds {
        origin: Point {
            x: px(work_x),
            y: px(work_y),
        },
        size: Size {
            width: px(work_w),
            height: px(work_h),
        },
    };
    let window_bounds = if is_maximized {
        WindowBounds::Maximized(default_bounds)
    } else {
        WindowBounds::Windowed(default_bounds)
    };

    let options = WindowOptions {
        window_bounds: Some(window_bounds),
        titlebar: Some(TitlebarOptions {
            title: Some(concat!("RustyShare v", env!("CARGO_PKG_VERSION")).into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        focus: true,
        show: true,
        window_min_size: Some(size(px(800.0), px(520.0))),
        ..Default::default()
    };

    let core_for_view = core.clone();
    let handle: WindowHandle<DashboardView> = cx
        .open_window(options, move |_, cx| {
            cx.new(|cx| DashboardView::new(core_for_view.clone(), cx))
        })
        .await?;

    let core_for_close = core.clone();
    let core_for_state = core.clone();
    let any_handle: AnyWindowHandle = handle.into();
    cx.update(|cx| {
        cx.activate(true);
        handle.update(cx, |_, window, cx| {
            let hwnd = win32_window::extract_hwnd(window);
            let (saved, always_on_top) = core_for_state.update(cx, |core, cx| {
                core.dashboard_window = Some(any_handle);
                core.dashboard_hwnd = hwnd;
                cx.notify();
                (core.saved_window_layout.dashboard, core.settings.always_on_top)
            });

            if let Some(raw_hwnd) = hwnd {
                if let Some(placement) = saved {
                    win32_window::place_dashboard(
                        raw_hwnd,
                        placement.bounds,
                        placement.maximized,
                        always_on_top,
                    );
                } else {
                    win32_window::set_window_always_on_top(raw_hwnd, always_on_top);
                }
            }

            window.on_window_should_close(cx, move |window, cx| {
                core_for_close.update(cx, |core, _| {
                    core.is_dashboard_maximized = window.is_maximized();
                    core.save_dashboard_placement();
                    if !core.settings.close_to_tray && !core.exiting {
                        core.request_exit();
                    }
                });
                true
            });

            window.activate_window();
        })?;
        anyhow::Ok(())
    })?;

    Ok(())
}

/// Checks whether a sidebar navigation entry matches the active `DashboardPage`.
fn matches_page(current: &DashboardPage, target: &DashboardPage) -> bool {
    match (current, target) {
        (DashboardPage::Home, DashboardPage::Home) => true,
        (DashboardPage::History(_), DashboardPage::History(_)) => true,
        (DashboardPage::Tools, DashboardPage::Tools) => true,
        (DashboardPage::Hotkeys, DashboardPage::Hotkeys) => true,
        (DashboardPage::Settings, DashboardPage::Settings) => true,
        _ => false,
    }
}

/// Returns the header title displayed for the active `DashboardPage`.
fn page_heading(page: &DashboardPage) -> &'static str {
    match page {
        DashboardPage::Home => "Dashboard Home",
        DashboardPage::History(_) => "Capture History",
        DashboardPage::Tools => "Productivity Tools",
        DashboardPage::Hotkeys => "Global Hotkeys",
        DashboardPage::Settings => "Settings",
    }
}