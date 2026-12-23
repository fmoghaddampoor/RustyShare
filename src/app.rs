//! GPUI desktop application core: event-driven tray/hotkey/IPC loop, window orchestration, and workflows.

use crate::capture::{
    copy_text_to_clipboard, enumerate_monitors, get_primary_monitor_rect, CaptureRect,
    MonitorInfo, WindowInfo,
};
use crate::config::settings::{DashboardPlacement, WindowLayout};
use crate::config::{AppSettings, HotkeyAction, HotkeyTaskOverride, ThemePreset};
use crate::history::{HistoryStore, MediaFilter};
use crate::hotkeys::HotkeyManager;
use crate::ipc::{IpcRequest, IpcResponse, IpcServer, PendingIpcCommand};
use crate::logging::set_crash_breadcrumb;
use crate::recording::{RecordingManager, RecordingMode};
use crate::tools::{check_github_latest_release, UpdateCheckInfo};
use crate::tray::{TrayAction, TrayClickKind, TrayController};
use crate::ui::capture_overlay_gpui::CapturePurpose;
use crate::ui::dashboard::DashboardView;
use crate::ui::editor_page::EditorSession;
use crate::ui::viewer_page::ViewerState;
use crate::ui::gpui_image::ThumbnailCache;
use crate::ui::win32_window;
use crate::ui::{apply_theme_preset_with_custom, AppPalette};
use crate::uploader::queue::UploadPreferences;
use crate::uploader::oauth::OAuthSession;
use crate::uploader::{
    OAuthProvider, UploadQueueManager, UploaderProvider, WatchFolderTracker,
};
use crossbeam_channel::{Receiver, Sender};
use gpui::{
    point, px, size, AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, Context, Entity,
    Point, QuitMode, Size, TaskExt as _, TitlebarOptions, WindowBounds, WindowHandle, WindowKind,
    WindowOptions,
};
use image::RgbaImage;
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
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
    QrCode,
    Effects,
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
    AutoCapture,
    BackgroundRemover,
    PhotoEditor,
    UploadQueue,
}

impl ToolsTab {
    /// Returns all tools tabs in sidebar display order.
    pub fn all() -> &'static [ToolsTab] {
        &[
            ToolsTab::QrCode,
            ToolsTab::Effects,
            ToolsTab::Colors,
            ToolsTab::Combine,
            ToolsTab::Split,
            ToolsTab::BatchConvert,
            ToolsTab::HashCheck,
            ToolsTab::DirIndexer,
            ToolsTab::Ocr,
            ToolsTab::CodeShot,
            ToolsTab::DnsChanger,
            ToolsTab::Network,
            ToolsTab::AutoCapture,
            ToolsTab::BackgroundRemover,
            ToolsTab::PhotoEditor,
            ToolsTab::UploadQueue,
        ]
    }

    /// Human-readable tab label.
    pub fn label(self) -> &'static str {
        match self {
            ToolsTab::QrCode => "QR Code",
            ToolsTab::Effects => "Image Effects",
            ToolsTab::Colors => "Color Tools",
            ToolsTab::Combine => "Image Combiner",
            ToolsTab::Split => "Image Splitter",
            ToolsTab::BatchConvert => "Batch Convert",
            ToolsTab::HashCheck => "Hash Checker",
            ToolsTab::DirIndexer => "Directory Index",
            ToolsTab::Ocr => "OCR Text",
            ToolsTab::CodeShot => "Code Shot",
            ToolsTab::DnsChanger => "DNS Changer",
            ToolsTab::Network => "Network Adapters",
            ToolsTab::AutoCapture => "Auto Capture",
            ToolsTab::BackgroundRemover => "Background Remover",
            ToolsTab::PhotoEditor => "Photo Editor",
            ToolsTab::UploadQueue => "Upload Queue",
        }
    }

    /// Short caption shown under the tab title in the horizontal tab strip.
    pub fn subtitle(self) -> &'static str {
        match self {
            ToolsTab::QrCode => "QR Code Generator & Scanner",
            ToolsTab::Effects => "Stackable Image Effects Engine",
            ToolsTab::Colors => "ShareX Color Picker Dialog",
            ToolsTab::Combine => "Image Combiner",
            ToolsTab::Split => "Image Splitter & Thumbnailer",
            ToolsTab::BatchConvert => "Batch Image Converter",
            ToolsTab::HashCheck => "File Hash Calculator & Verifier",
            ToolsTab::DirIndexer => "Folder Tree Index Generator",
            ToolsTab::Ocr => "Windows OCR Text Extraction",
            ToolsTab::CodeShot => "Code Snippet Image Generator",
            ToolsTab::DnsChanger => "Quick DNS Preset Switcher",
            ToolsTab::Network => "Network Adapter Info",
            ToolsTab::AutoCapture => "Auto Capture (Timelapse)",
            ToolsTab::BackgroundRemover => "Remove an image background",
            ToolsTab::PhotoEditor => "Quick photo adjustments",
            ToolsTab::UploadQueue => "Live Upload Queue",
        }
    }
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

impl SettingsTab {
    /// Returns all settings tabs in display order.
    pub fn all() -> &'static [SettingsTab] {
        &[
            SettingsTab::General,
            SettingsTab::Image,
            SettingsTab::VideoAudio,
            SettingsTab::Uploaders,
            SettingsTab::McpControl,
            SettingsTab::Updates,
        ]
    }

    /// Human-readable tab label.
    pub fn label(self) -> &'static str {
        match self {
            SettingsTab::General => "General & Output",
            SettingsTab::Image => "Image & GIF",
            SettingsTab::VideoAudio => "Video & Audio",
            SettingsTab::Uploaders => "Uploaders & Watch",
            SettingsTab::McpControl => "MCP / IPC",
            SettingsTab::Updates => "Updates & FFmpeg",
        }
    }
}

/// Display style for the capture history page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryViewMode {
    Grid,
    List,
}

/// Sort order for the capture history page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistorySortOrder {
    Newest,
    Oldest,
    Largest,
    Name,
}

impl HistorySortOrder {
    /// Returns all sort orders.
    pub fn all() -> &'static [HistorySortOrder] {
        &[
            HistorySortOrder::Newest,
            HistorySortOrder::Oldest,
            HistorySortOrder::Largest,
            HistorySortOrder::Name,
        ]
    }

    /// Human-readable label.
    pub fn label(self) -> &'static str {
        match self {
            HistorySortOrder::Newest => "Newest first",
            HistorySortOrder::Oldest => "Oldest first",
            HistorySortOrder::Largest => "Largest first",
            HistorySortOrder::Name => "File name (A-Z)",
        }
    }
}

/// Pending screenshot launch for the GPUI capture overlay window.
#[derive(Clone)]
pub struct OverlayLaunch {
    pub id: u64,
    pub purpose: CapturePurpose,
    pub image: Arc<RgbaImage>,
    pub virtual_rect: CaptureRect,
    pub monitors: Vec<MonitorInfo>,
    pub windows: Vec<WindowInfo>,
}

impl OverlayLaunch {
    /// Topmost window under a virtual-desktop position.
    ///
    /// A window that covers several whole monitors is an invisible helper layer; proposing it
    /// would capture every monitor instead of the one the user points at.
    pub fn window_under(&self, virtual_x: i32, virtual_y: i32) -> Option<&WindowInfo> {
        self.windows.iter().find(|window| {
            let covered_monitor_count = self
                .monitors
                .iter()
                .filter(|monitor| window.rect.intersect(monitor.rect) == Some(monitor.rect))
                .count();
            window.rect.contains_point(virtual_x, virtual_y) && covered_monitor_count < 2
        })
    }
}

/// Data shown inside the post-capture toast window.
#[derive(Clone)]
pub struct ToastData {
    pub id: u64,
    pub entry: crate::history::HistoryEntry,
    pub image: Arc<RgbaImage>,
}

/// Pending floating pinned-image window request.
pub struct PinRequest {
    pub image: RgbaImage,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WakeSignal {
    TrayEvent,
    HotkeyEvent,
    IpcEvent,
    ShowWindowEvent,
    BackgroundJob,
    Tick,
    ExitRequested,
}

pub(crate) enum BackgroundJobResult {
    Uploaded {
        queue_id: String,
        entry_id: String,
        copy_url: bool,
        preferences: UploadPreferences,
        outcome: Result<crate::uploader::UploadOutcome, String>,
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
    UploadPathChosen { path: PathBuf, is_folder: bool },
    FolderArchived(Result<PathBuf, String>),
    TrimmedMp4(Result<crate::recording::PostProcessResult, String>),
    ExportedGif(Result<crate::recording::PostProcessResult, String>),
    ShortenedClipboardUrl(Result<String, String>),
    RemoteDeleted(Result<String, String>),
    OcrFinished {
        name: String,
        result: Result<crate::ocr::OcrExtractionResult, String>,
    },
}

/// Win32 placement commands executed on a dedicated worker thread so synchronous
/// `WM_MOVE`/`WM_SIZE` callbacks never re-enter a borrowed GPUI `App`.
pub(crate) enum WinOp {
    PlaceDashboard { hwnd: isize, bounds: CaptureRect, maximized: bool, always_on_top: bool },
    /// Restores the dashboard to `bounds` and immediately starts a native header drag.
    PlaceDashboardAndDrag { hwnd: isize, bounds: CaptureRect, always_on_top: bool },
    MaximizeDashboard { hwnd: isize, always_on_top: bool },
    RestoreCentered { hwnd: isize, width: u32, height: u32, always_on_top: bool },
    BringToForeground(isize),
    HideWindow(isize),
    OverlayBounds { hwnd: isize, x: i32, y: i32, width: u32, height: u32 },
    ToastPlace { hwnd: isize, logical_w: f32, logical_h: f32 },
    HudBounds { hwnd: isize, x: i32, y: i32, width: u32, height: u32, exclude: bool },
    PinSetup { hwnd: isize, x: i32, y: i32, width: i32, height: i32 },
    SetAlwaysOnTop { hwnd: isize, on_top: bool },
    OpenFolder(PathBuf),
}

pub(crate) fn spawn_winop_worker(rx: Receiver<WinOp>) {
    let _ = thread::Builder::new()
        .name("rustyshare-winops".into())
        .spawn(move || {
            for op in rx {
                match op {
                    WinOp::PlaceDashboard { hwnd, bounds, maximized, always_on_top } => {
                        win32_window::place_dashboard(hwnd, bounds, maximized, always_on_top);
                    }
                    WinOp::PlaceDashboardAndDrag { hwnd, bounds, always_on_top } => {
                        win32_window::place_dashboard(hwnd, bounds, false, always_on_top);
                        win32_window::start_window_drag(hwnd);
                    }
                    WinOp::MaximizeDashboard { hwnd, always_on_top } => {
                        win32_window::maximize_to_work_area(hwnd, always_on_top);
                    }
                    WinOp::RestoreCentered { hwnd, width, height, always_on_top } => {
                        win32_window::restore_centered_window(hwnd, width, height, always_on_top);
                    }
                    WinOp::BringToForeground(hwnd) => win32_window::bring_to_foreground(hwnd),
                    WinOp::HideWindow(hwnd) => win32_window::hide_window(hwnd),
                    WinOp::OverlayBounds { hwnd, x, y, width, height } => {
                        win32_window::set_overlay_window_bounds(hwnd, x, y, width, height);
                    }
                    WinOp::ToastPlace { hwnd, logical_w, logical_h } => {
                        win32_window::show_notification_window_bottom_right(hwnd, logical_w, logical_h);
                    }
                    WinOp::HudBounds { hwnd, x, y, width, height, exclude } => {
                        win32_window::set_exclude_from_capture(hwnd, exclude);
                        win32_window::set_hud_window_bounds(hwnd, x, y, width, height);
                    }
                    WinOp::PinSetup { hwnd, x, y, width, height } => {
                        win32_window::set_window_always_on_top(hwnd, true);
                        win32_window::set_exclude_from_capture(hwnd, true);
                        win32_window::set_toolwindow_style(hwnd, true);
                        win32_window::set_hud_window_bounds(hwnd, x, y, width as u32, height as u32);
                    }
                    WinOp::SetAlwaysOnTop { hwnd, on_top } => {
                        win32_window::set_window_always_on_top(hwnd, on_top);
                    }
                    WinOp::OpenFolder(dir) => {
                        let _ = std::fs::create_dir_all(&dir);
                        win32_window::open_path_in_explorer(&dir);
                    }
                }
            }
        });
}

/// Pending video recording delayed by the configured countdown.
#[derive(Debug, Clone)]
pub(crate) struct PendingVideoCountdown {
    pub rect: CaptureRect,
    pub max_duration_secs: Option<f64>,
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
            crate::ui::configure_fonts(cx);
            crate::ui::widgets::bind_text_input_keys(cx);

            let (wake_tx, wake_rx) = async_channel::unbounded::<WakeSignal>();
            let app_exited = Arc::new(AtomicBool::new(false));
            let (winop_tx, winop_rx) = crossbeam_channel::unbounded::<WinOp>();
            spawn_winop_worker(winop_rx);

            let core = cx.new(|_| {
                RustyShareCore::new(
                    pending_startup_cli,
                    wake_tx.clone(),
                    Arc::clone(&app_exited),
                    winop_tx,
                )
            });

            // Periodic timer thread driving delayed capture, auto capture, HUD repaint, watch folders.
            {
                let tx = wake_tx.clone();
                let fast = Arc::clone(&core.read(cx).tick_fast);
                let exited = Arc::clone(&app_exited);
                let _ = thread::Builder::new()
                    .name("rustyshare-ticker".into())
                    .spawn(move || {
                        while !exited.load(Ordering::Acquire) {
                            let dur = if fast.load(Ordering::Relaxed) {
                                Duration::from_millis(100)
                            } else {
                                Duration::from_millis(500)
                            };
                            thread::sleep(dur);
                            let _ = tx.try_send(WakeSignal::Tick);
                        }
                    });
            }

            let window_closed_sub = cx.on_window_closed({
                let core = core.clone();
                move |cx, window_id| {
                    core.update(cx, |core, cx| {
                        let mut changed = false;
                        if core.dashboard_window.is_some_and(|h| h.window_id() == window_id) {
                            core.dashboard_window = None;
                            core.dashboard_hwnd = None;

                            // Playback must not continue without a visible player.
                            core.viewer = None;
                            if matches!(core.dashboard_page, DashboardPage::Viewer(_)) {
                                core.dashboard_page = DashboardPage::History(crate::history::MediaFilter::All);
                            }
                            changed = true;
                        }
                        if core.overlay_window.is_some_and(|h| h.window_id() == window_id) {
                            core.overlay_window = None;
                            core.overlay_hwnd = None;
                            changed = true;
                            if !core.exiting {
                                core.cancel_capture_overlay();
                            }
                        }
                        if core.toast_window.is_some_and(|h| h.window_id() == window_id) {
                            core.toast_window = None;
                            core.toast_hwnd = None;
                            core.toast_shown_id = None;
                            changed = true;
                        }
                        if core.hud_window.is_some_and(|h| h.window_id() == window_id) {
                            core.hud_window = None;
                            core.hud_hwnd = None;
                            changed = true;
                        }
                        if changed {
                            cx.notify();
                        }
                    });
                }
            });

            cx.spawn(async move |cx: &mut AsyncApp| {
                let _window_closed_guard = window_closed_sub;

                let start_minimized = start_minimized_override
                    || cx.update(|cx| core.read(cx).settings.start_minimized_to_tray);
                if !start_minimized {
                    if let Err(err) = open_or_focus_dashboard(&core, cx).await {
                        log::error!("Failed to open initial GPUI dashboard: {err:#}");
                    }
                } else {
                    log::info!("RustyShare GPUI started minimized in tray (0 windows open)");
                }

                let has_cli = cx.update(|cx| core.read(cx).pending_startup_cli.is_some());
                if has_cli {
                    process_startup_cli(&core, cx).await;
                }
                if let Err(err) = sync_windows(&core, cx).await {
                    log::error!("Window sync error: {err:#}");
                }

                // Debug-only QA hook: open a capture overlay shortly after startup.
                #[cfg(debug_assertions)]
                if let Ok(kind) = std::env::var("RUSTYSHARE_QA_OVERLAY") {
                    use crate::ui::capture_overlay_gpui::CapturePurpose as QaPurpose;
                    let purpose = match kind.as_str() {
                        "pin" => QaPurpose::PinRegion,
                        "light" => QaPurpose::SnapshotLight,
                        "ruler" => QaPurpose::ScreenRuler,
                        "gif" => QaPurpose::PickGifRegion,
                        "video" => QaPurpose::PickVideoRegion,
                        "ocr" => QaPurpose::OcrRegion,
                        "color" => QaPurpose::ColorPicker,
                        "qr" => QaPurpose::ScanQrRegion,
                        _ => QaPurpose::SnapshotAnnotate,
                    };
                    cx.background_executor()
                        .timer(Duration::from_millis(900))
                        .await;
                    cx.update(|cx| {
                        core.update(cx, |core, cx| {
                            core.schedule_or_open_capture_overlay(purpose);
                            cx.notify();
                        });
                    });
                    if let Err(err) = sync_windows(&core, cx).await {
                        log::error!("QA overlay sync error: {err:#}");
                    }
                    qa_overlay_script(&core, cx).await;
                }

                while let Ok(first_signal) = wake_rx.recv().await {
                    let mut signals = vec![first_signal];
                    while let Ok(extra) = wake_rx.try_recv() {
                        signals.push(extra);
                    }

                    let exit_now = if signals.contains(&WakeSignal::ExitRequested) {
                        true
                    } else {
                        cx.update(|cx| {
                            core.update(cx, |core, cx| core.process_signals(&signals, cx))
                        })
                    };

                    if exit_now {
                        cx.update(|cx| {
                            core.update(cx, |core, _| core.shutdown());
                            cx.quit();
                        });
                        break;
                    }

                    if let Err(err) = sync_windows(&core, cx).await {
                        log::error!("Window sync error: {err:#}");
                    }
                }
                anyhow::Ok(())
            })
            .detach_and_log_err(cx);
        });
}

/// Processes any `--upload` or `--edit` path supplied on cold startup.
async fn process_startup_cli(core: &Entity<RustyShareCore>, cx: &mut AsyncApp) {
    let action = cx.update(|cx| core.update(cx, |core, _| core.pending_startup_cli.take()));
    let Some((is_upload, path)) = action else {
        return;
    };
    if is_upload {
        cx.update(|cx| {
            core.update(cx, |core, cx| {
                match core.ingest_external_file(&path, true) {
                    Ok(entry) => core.set_status(format!("Uploading {}", entry.file_name)),
                    Err(err) => core.set_status(format!("Upload failed: {err}")),
                }
                cx.notify();
            });
        });
    } else {
        cx.update(|cx| {
            core.update(cx, |core, cx| {
                core.open_image_file_in_editor(&path);
                cx.notify();
            });
        });
        if let Err(err) = open_or_focus_dashboard(core, cx).await {
            log::error!("Failed to open dashboard for --edit: {err:#}");
        }
    }
}

/// Opens the GPUI dashboard window if closed, or focuses and restores it if already open.
pub(crate) async fn open_or_focus_dashboard(
    core: &Entity<RustyShareCore>,
    cx: &mut AsyncApp,
) -> anyhow::Result<()> {
    let (existing, hwnd_opt, always_on_top, saved, is_maximized, winop_tx) = cx.update(|cx| {
        // Keep the position the user last moved the window to.
        core.update(cx, |core, _| core.remember_dashboard_placement());
        let c = core.read(cx);
        (
            c.dashboard_window,
            c.dashboard_hwnd,
            c.settings.always_on_top,
            c.saved_window_layout.dashboard,
            c.is_dashboard_maximized,
            c.winop_tx.clone(),
        )
    });

    if let Some(handle) = existing {
        cx.update(|cx| {
            let _ = handle.update(cx, |_, window, _| {
                window.activate_window();
            });
        });
        if let Some(raw_hwnd) = hwnd_opt {
            if let Some(placement) = saved {
                let _ = winop_tx.send(WinOp::PlaceDashboard {
                    hwnd: raw_hwnd,
                    bounds: placement.bounds,
                    maximized: placement.maximized || is_maximized,
                    always_on_top,
                });
            } else {
                let _ = winop_tx.send(WinOp::BringToForeground(raw_hwnd));
            }
        }
        return Ok(());
    }

    let (work_x, work_y, work_w, work_h) = win32_window::get_primary_monitor_work_area_logical();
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
        window_min_size: Some(size(px(860.0), px(560.0))),
        ..Default::default()
    };

    let core_for_view = core.clone();
    let core_for_close = core.clone();
    let handle: WindowHandle<DashboardView> = cx
        .open_window(options, move |window, cx| {
            let core_close = core_for_close.clone();
            window.on_window_should_close(cx, move |window, cx| {
                core_close.update(cx, |core, _| {
                    core.remember_dashboard_placement();
                    if !core.settings.close_to_tray && !core.exiting {
                        core.request_exit();
                    }
                });
                true
            });
            cx.new(|cx| DashboardView::new(core_for_view.clone(), cx))
        })
        .await?;

    let any_handle: AnyWindowHandle = handle.into();
    cx.update(|cx| {
        let _ = handle.update(cx, |_, window, cx| {
            let hwnd = win32_window::extract_hwnd(window);
            core.update(cx, |core, cx| {
                core.dashboard_window = Some(any_handle);
                core.dashboard_hwnd = hwnd;
                core.show_window_requested = false;
                cx.notify();
            });
            window.activate_window();
        });
        anyhow::Ok(())
    })?;

    if let Some(raw_hwnd) = cx.update(|cx| core.read(cx).dashboard_hwnd) {
        if let Some(placement) = saved {
            let _ = winop_tx.send(WinOp::PlaceDashboard {
                hwnd: raw_hwnd,
                bounds: placement.bounds,
                maximized: placement.maximized || is_maximized,
                always_on_top,
            });
        } else if is_maximized {
            let _ = winop_tx.send(WinOp::MaximizeDashboard { hwnd: raw_hwnd, always_on_top });
        } else {
            let _ = winop_tx.send(WinOp::RestoreCentered {
                hwnd: raw_hwnd,
                width: 1200,
                height: 780,
                always_on_top,
            });
        }
    }
    Ok(())
}

/// Reconciles auxiliary GPUI windows (overlay, toast, recording HUD, pinned snips) with core state.
pub(crate) async fn sync_windows(core: &Entity<RustyShareCore>, cx: &mut AsyncApp) -> anyhow::Result<()> {
    // 1. Dashboard show requests (tray/hotkey/IPC).
    let show_req = cx.update(|cx| {
        let req = core.read(cx).show_window_requested;
        if req {
            core.update(cx, |c, _| c.show_window_requested = false);
        }
        req
    });
    if show_req {
        open_or_focus_dashboard(core, cx).await?;
    }

    // 2. Capture overlay launch.
    let launch = cx.update(|cx| core.update(cx, |c, _| c.overlay_launch.take()));
    if let Some(launch) = launch {
        open_overlay_window(core, launch, cx).await?;
    }

    // 3. Toast window.
    sync_toast_window(core, cx).await?;

    // 4. Recording HUD / countdown window.
    sync_hud_window(core, cx).await?;

    // 5. Pinned snip windows.
    loop {
        let pin = cx.update(|cx| core.update(cx, |c, _| c.pending_pins.pop_front()));
        let Some(pin) = pin else { break };
        open_pin_window(core, pin, cx).await?;
    }

    Ok(())
}

async fn open_overlay_window(
    core: &Entity<RustyShareCore>,
    launch: OverlayLaunch,
    cx: &mut AsyncApp,
) -> anyhow::Result<()> {
    let vr = launch.virtual_rect;
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(vr.x as f32), px(vr.y as f32)),
            size: size(px(vr.width.max(64) as f32), px(vr.height.max(64) as f32)),
        })),
        titlebar: None,
        kind: WindowKind::PopUp,
        focus: true,
        show: true,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    let core_for_view = core.clone();
    let handle: WindowHandle<crate::ui::capture_overlay_gpui::CaptureOverlayView> = cx
        .open_window(options, move |_window, cx| {
            cx.new(|cx| {
                crate::ui::capture_overlay_gpui::CaptureOverlayView::new(
                    core_for_view.clone(),
                    launch,
                    cx,
                )
            })
        })
        .await?;
    let any_handle: AnyWindowHandle = handle.into();
    let hwnd = cx.update(|cx| {
        let mut out = None;
        let _ = handle.update(cx, |_, window, cx| {
            out = win32_window::extract_hwnd(window);
            window.activate_window();
            core.update(cx, |core, cx| {
                core.overlay_window = Some(any_handle);
                core.overlay_hwnd = out;
                cx.notify();
            });
        });
        out
    });
    let winop_tx = cx.update(|cx| core.read(cx).winop_tx.clone());
    if let Some(hwnd) = hwnd {
        let _ = winop_tx.send(WinOp::OverlayBounds {
            hwnd,
            x: vr.x,
            y: vr.y,
            width: vr.width,
            height: vr.height,
        });
    }
    Ok(())
}

async fn sync_toast_window(core: &Entity<RustyShareCore>, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let (toast, shown_id, handle) = cx.update(|cx| {
        let c = core.read(cx);
        (c.toast_data.clone(), c.toast_shown_id, c.toast_window)
    });

    match (&toast, handle) {
        (Some(data), Some(_)) if shown_id == Some(data.id) => {}
        (Some(data), existing) => {
            if let Some(old) = existing {
                cx.update(|cx| {
                    let _ = old.update(cx, |_, window, _| window.remove_window());
                });
            }
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(40.0), px(40.0)),
                    size: size(px(420.0), px(210.0)),
                })),
                titlebar: None,
                kind: WindowKind::PopUp,
                focus: false,
                show: true,
                is_movable: true,
                is_resizable: false,
                is_minimizable: false,
                ..Default::default()
            };
            let core_view = core.clone();
            let data_for_view = data.clone();
            let new_handle: WindowHandle<crate::ui::toast_window_gpui::CaptureToastView> = cx
                .open_window(options, move |window, cx| {
                    cx.new(|cx| {
                        crate::ui::toast_window_gpui::CaptureToastView::new(
                            core_view.clone(),
                            data_for_view.clone(),
                            window,
                            cx,
                        )
                    })
                })
                .await?;
            let any_handle: AnyWindowHandle = new_handle.into();
            let hwnd = cx.update(|cx| {
                let mut out = None;
                let _ = new_handle.update(cx, |_, window, cx| {
                    out = win32_window::extract_hwnd(window);
                    core.update(cx, |core, cx| {
                        core.toast_window = Some(any_handle);
                        core.toast_hwnd = out;
                        core.toast_shown_id = Some(data.id);
                        cx.notify();
                    });
                });
                out
            });
            let winop_tx = cx.update(|cx| core.read(cx).winop_tx.clone());
            if let Some(hwnd) = hwnd {
                let _ = winop_tx.send(WinOp::ToastPlace {
                    hwnd,
                    logical_w: 420.0,
                    logical_h: 210.0,
                });
            }
        }
        (None, Some(old)) => {
            cx.update(|cx| {
                let _ = old.update(cx, |_, window, _| window.remove_window());
                core.update(cx, |core, cx| {
                    core.toast_window = None;
                    core.toast_hwnd = None;
                    core.toast_shown_id = None;
                    cx.notify();
                });
            });
        }
        (None, None) => {}
    }
    Ok(())
}

async fn sync_hud_window(core: &Entity<RustyShareCore>, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let (needed, handle, countdown, mode, hwnd) = cx.update(|cx| {
        let c = core.read(cx);
        (
            c.recorder.is_recording() || c.pending_video_countdown.is_some(),
            c.hud_window,
            c.pending_video_countdown.is_some(),
            c.recorder.state().map(|s| s.mode),
            c.hud_hwnd,
        )
    });

    if needed && handle.is_none() {
        let (w, h) = if countdown {
            (270.0, 185.0)
        } else {
            match mode.unwrap_or(RecordingMode::Video) {
                RecordingMode::Video => (640.0, 46.0),
                RecordingMode::Audio => (480.0, 46.0),
                RecordingMode::Gif => (300.0, 46.0),
            }
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(60.0), px(60.0)),
                size: size(px(w), px(h)),
            })),
            titlebar: None,
            kind: WindowKind::PopUp,
            focus: false,
            show: true,
            is_movable: true,
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        };
        let core_view = core.clone();
        let new_handle: WindowHandle<crate::ui::hud_window_gpui::RecordingHudView> = cx
            .open_window(options, move |_window, cx| {
                cx.new(|cx| {
                    crate::ui::hud_window_gpui::RecordingHudView::new(core_view.clone(), cx)
                })
            })
            .await?;
        let any_handle: AnyWindowHandle = new_handle.into();
        let hwnd = cx.update(|cx| {
            let mut out = None;
            let _ = new_handle.update(cx, |_, window, cx| {
                out = win32_window::extract_hwnd(window);
                core.update(cx, |core, cx| {
                    core.hud_window = Some(any_handle);
                    core.hud_hwnd = out;
                    cx.notify();
                });
            });
            out
        });
        if let Some(hwnd) = hwnd {
            send_hud_bounds(core, hwnd, countdown, mode, cx);
        }
    } else if needed {
        // Reposition only when the layout changes, so the user can drag the HUD elsewhere.
        let is_placed = cx.update(|cx| core.read(cx).hud_layout == Some((countdown, mode)));
        if let Some(hwnd) = hwnd.filter(|_| !is_placed) {
            send_hud_bounds(core, hwnd, countdown, mode, cx);
        }
    } else if let Some(old) = handle {
        cx.update(|cx| {
            let _ = old.update(cx, |_, window, _| window.remove_window());
            core.update(cx, |core, cx| {
                core.hud_window = None;
                core.hud_hwnd = None;
                cx.notify();
            });
        });
    }
    Ok(())
}

fn send_hud_bounds(
    core: &Entity<RustyShareCore>,
    hwnd: isize,
    countdown: bool,
    mode: Option<RecordingMode>,
    cx: &mut AsyncApp,
) {
    let winop_tx = cx.update(|cx| {
        core.update(cx, |core, _| core.hud_layout = Some((countdown, mode)));
        core.read(cx).winop_tx.clone()
    });
    if countdown {
        let (rect, w, h) = cx.update(|cx| {
            let c = core.read(cx);
            let rect = c.pending_video_countdown.as_ref().map(|cd| cd.rect).unwrap_or_else(get_primary_monitor_rect);
            (rect, 270.0f32, 185.0f32)
        });
        let mon = enumerate_monitors()
            .into_iter()
            .find(|m| m.rect.contains_point(rect.x + (rect.width / 2) as i32, rect.y + (rect.height / 2) as i32))
            .map_or_else(get_primary_monitor_rect, |m| m.rect);
        let scale = win32_window::monitor_scale_at(mon.x + 1, mon.y + 1);
        let (w, h) = ((w * scale).round() as i32, (h * scale).round() as i32);
        let x = mon.x + (mon.width as i32 - w) / 2;
        let y = mon.y + (mon.height as i32 - h) / 2;
        let _ = winop_tx.send(WinOp::HudBounds { hwnd, x, y, width: w as u32, height: h as u32, exclude: true });
    } else {
        let (w, h) = match mode.unwrap_or(RecordingMode::Video) {
            RecordingMode::Video => (640.0f32, 46.0f32),
            RecordingMode::Audio => (480.0, 46.0),
            RecordingMode::Gif => (300.0, 46.0),
        };
        let mon = get_primary_monitor_rect();
        let scale = win32_window::monitor_scale_at(mon.x + 1, mon.y + 1);
        let (w, h) = ((w * scale).round() as u32, (h * scale).round() as u32);
        let x = mon.x + (mon.width as i32 - w as i32) / 2;
        let y = mon.y + (12.0 * scale) as i32;
        let _ = winop_tx.send(WinOp::HudBounds { hwnd, x, y, width: w, height: h, exclude: true });
    }
}

async fn open_pin_window(
    core: &Entity<RustyShareCore>,
    pin: PinRequest,
    cx: &mut AsyncApp,
) -> anyhow::Result<()> {
    let img_w = pin.image.width().max(1) as f32;
    let img_h = pin.image.height().max(1) as f32;
    let (work_x, work_y, work_w, work_h) = win32_window::get_primary_monitor_work_area_logical();
    let max_w = (work_w * 0.72).max(160.0);
    let max_h = (work_h * 0.72).max(120.0);
    let scale = (max_w / img_w).min(max_h / img_h).min(1.0);
    let win_w = (img_w * scale).max(180.0);
    let win_h = (img_h * scale + 28.0).max(120.0);
    let offset_idx = cx.update(|cx| {
        core.update(cx, |c, _| {
            c.next_pin_offset = (c.next_pin_offset + 1) % 5;
            c.next_pin_offset
        })
    });
    let offset = offset_idx as f32 * 30.0;
    let x = (work_x + (work_w - win_w) * 0.5 + offset - 60.0).max(work_x);
    let y = (work_y + (work_h - win_h) * 0.5 + offset - 60.0).max(work_y);

    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(x), px(y)),
            size: size(px(win_w), px(win_h)),
        })),
        titlebar: None,
        kind: WindowKind::Normal,
        focus: true,
        show: true,
        is_movable: true,
        is_resizable: false,
        is_minimizable: false,
        window_min_size: Some(size(px(120.0), px(90.0))),
        ..Default::default()
    };
    let core_view = core.clone();
    let handle: WindowHandle<crate::ui::pinned_window_gpui::PinnedSnipView> = cx
        .open_window(options, move |window, cx| {
            let core_close = core_view.clone();
            window.on_window_should_close(cx, move |_, _| {
                let _ = core_close;
                true
            });
            cx.new(|cx| {
                crate::ui::pinned_window_gpui::PinnedSnipView::new(
                    core_view.clone(),
                    pin.title.clone(),
                    pin.image,
                    cx,
                )
            })
        })
        .await?;
    let hwnd = cx.update(|cx| {
        let mut out = None;
        let _ = handle.update(cx, |_, window, _| {
            out = win32_window::extract_hwnd(window);
            window.activate_window();
        });
        out
    });
    let winop_tx = cx.update(|cx| core.read(cx).winop_tx.clone());
    if let Some(hwnd) = hwnd {
        let dpi_scale = win32_window::monitor_scale_at(0, 0);
        let _ = winop_tx.send(WinOp::PinSetup {
            hwnd,
            x: (x * dpi_scale) as i32,
            y: (y * dpi_scale) as i32,
            width: (win_w * dpi_scale) as i32,
            height: (win_h * dpi_scale) as i32,
        });
    }
    Ok(())
}

/// Identifies the inline text field currently being edited inside the dashboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineEdit {
    pub key: String,
    pub value: String,
    pub hint: String,
    pub password: bool,
}

/// Target of an in-progress hotkey recording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyCapture {
    Action(HotkeyAction),
    Workflow(String),
}

/// Central application state shared by all GPUI windows.
pub struct RustyShareCore {
    pub settings: AppSettings,
    pub palette: AppPalette,
    pub history: HistoryStore,
    pub recorder: RecordingManager,
    pub tray: Option<TrayController>,
    pub hotkey_mgr: Option<HotkeyManager>,
    pub ipc_server: Option<IpcServer>,
    pub ipc_tx: Sender<PendingIpcCommand>,
    ipc_rx: Receiver<PendingIpcCommand>,
    ipc_wake_fn: Arc<dyn Fn() + Send + Sync>,
    _show_window_waiter: Option<win32_window::ShowWindowWaiter>,
    pub(crate) wake_tx: async_channel::Sender<WakeSignal>,
    app_exited: Arc<AtomicBool>,
    pub(crate) winop_tx: Sender<WinOp>,
    pub tick_fast: Arc<AtomicBool>,
    // Windows
    pub dashboard_window: Option<AnyWindowHandle>,
    pub dashboard_hwnd: Option<isize>,
    pub dashboard_page: DashboardPage,
    pub is_dashboard_maximized: bool,
    saved_window_layout: WindowLayout,
    pub show_about_dialog: bool,
    pub status_message: Option<(String, Instant)>,
    pub available_update: Option<UpdateCheckInfo>,
    pub(crate) bg_job_tx: Sender<BackgroundJobResult>,
    bg_job_rx: Receiver<BackgroundJobResult>,
    pub pending_startup_cli: Option<(bool, PathBuf)>,
    pub exiting: bool,
    pub show_window_requested: bool,
    // Auxiliary windows
    pub overlay_window: Option<AnyWindowHandle>,
    pub overlay_hwnd: Option<isize>,
    pub overlay_opened_from_dashboard: bool,
    pub overlay_hid_dashboard: bool,
    pub overlay_launch: Option<OverlayLaunch>,
    pub overlay_seq: u64,
    pub toast_window: Option<AnyWindowHandle>,
    pub toast_hwnd: Option<isize>,
    pub toast_data: Option<ToastData>,
    pub toast_shown_id: Option<u64>,
    pub toast_hide_at: Option<Instant>,
    pub toast_seq: u64,
    pub hud_window: Option<AnyWindowHandle>,
    pub hud_hwnd: Option<isize>,
    pub next_pin_offset: usize,
    pub pending_pins: VecDeque<PinRequest>,
    // Capture / recording workflow
    pub capture_delay_secs: u64,
    pub pending_delayed_capture: Option<(Instant, CapturePurpose)>,
    pub last_capture_region: Option<CaptureRect>,
    pub active_hotkey_override: Option<HotkeyTaskOverride>,
    pub scrolling_rx: Option<Receiver<crate::capture::ScrollingCaptureUpdate>>,
    pub scrolling_preview: Option<Arc<RgbaImage>>,
    /// Settings changed by typing or dragging, written on the next timer tick.
    pub settings_save_pending: bool,
    /// Countdown flag and recording mode the HUD window was last sized for.
    hud_layout: Option<(bool, Option<RecordingMode>)>,
    pub auto_capture_region: Option<CaptureRect>,
    pub auto_capture_next_at: Option<Instant>,
    pub auto_capture_count: u32,
    pub pending_recording_stop_reply: Option<Sender<IpcResponse>>,
    pub recording_border: Option<crate::ui::recording_border::RecordingBorderOverlay>,
    pub(crate) pending_video_countdown: Option<PendingVideoCountdown>,
    // Uploads and watch folders
    pub upload_queue: UploadQueueManager,
    pub(crate) pending_uploads: VecDeque<PendingUpload>,
    pub upload_results: VecDeque<(String, String)>,
    watch_tracker: WatchFolderTracker,
    next_watch_poll_at: Instant,
    next_history_check_at: Instant,
    // Modals
    pub upload_text_modal: Option<String>,
    pub upload_url_modal: Option<String>,
    pub oauth_modal: Option<(OAuthProvider, String, String)>,
    pub after_capture_menu: Option<(crate::history::HistoryEntry, RgbaImage)>,
    pub show_ocr_dialog: bool,
    pub ocr_busy: bool,
    pub ocr_source_name: String,
    pub ocr_result: Option<Result<crate::ocr::OcrExtractionResult, String>>,
    pub ocr_auto_copy_pending: bool,
    pub update_downloading: bool,
    pub ffmpeg_installing: bool,
    pub downloaded_update: Option<PathBuf>,
    // Inline text editing
    pub inline_edit: Option<InlineEdit>,
    pub edit_seq: u64,
    pub hotkey_capture: Option<HotkeyCapture>,
    // History page state
    pub history_view_mode: HistoryViewMode,
    pub history_filter: MediaFilter,
    pub history_search: String,
    pub history_sort: HistorySortOrder,
    pub history_selected: HashSet<String>,
    pub history_show_favorites: bool,
    pub history_thumbs: ThumbnailCache,
    pub history_tag_edit: Option<(String, String)>,
    pub history_limit: usize,
    // Settings page state
    pub settings_tab: SettingsTab,
    // Tools page state
    pub tools_tab: ToolsTab,
    pub tools_status: Option<String>,
    pub tools_qr_text: String,
    pub tools_qr_image: Option<RgbaImage>,
    pub tools_qr_decode: Option<Result<Vec<String>, String>>,
    pub tools_preview_image: Option<RgbaImage>,
    pub tools_preview_name: String,
    pub tools_effect_source: Option<RgbaImage>,
    pub tools_effect_preview: Option<RgbaImage>,
    pub tools_combine_images: Vec<(String, RgbaImage)>,
    pub tools_split_images: Vec<(String, RgbaImage)>,
    pub tools_color_rgb: [u8; 3],
    pub tools_color_history: Vec<[u8; 3]>,
    pub tools_hash_result: Option<Result<crate::tools::FileHashReport, String>>,
    pub tools_index_html: Option<String>,
    pub tools_code_text: String,
    pub tools_code_title: String,
    pub tools_code_dark: bool,
    pub tools_network_adapters: Vec<String>,
    pub tools_selected_adapter: usize,
    pub tools_dns_status: Option<String>,
    pub tools_background_image: Option<(String, RgbaImage)>,
    pub tools_background_preview: Option<RgbaImage>,
    pub tools_background_tolerance: u8,
    pub tools_photo_source: Option<(String, RgbaImage)>,
    pub tools_photo_preview: Option<RgbaImage>,
    pub tools_photo_brightness: i32,
    pub tools_photo_contrast: f32,
    pub tools_photo_blur: f32,
    pub tools_photo_grayscale: bool,
    pub tools_photo_sepia: bool,
    pub tools_photo_invert: bool,
    pub tools_ui: crate::ui::tools_page::ToolsUiState,
    // Viewer & editor sessions
    pub viewer: Option<ViewerState>,
    pub editor: Option<EditorSession>,
}

impl RustyShareCore {
    pub(crate) fn new(
        pending_startup_cli: Option<(bool, PathBuf)>,
        wake_tx: async_channel::Sender<WakeSignal>,
        app_exited: Arc<AtomicBool>,
        winop_tx: Sender<WinOp>,
    ) -> Self {
        let settings = AppSettings::load();
        let saved_window_layout = settings.window_layout.clone();
        let is_dashboard_maximized = saved_window_layout.dashboard.is_none_or(|d| d.maximized);
        let palette = apply_theme_preset_with_custom(settings.active_theme_preset(), Some(&settings.custom_theme));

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
            match IpcServer::start(settings.mcp_ipc_port, ipc_tx.clone(), Arc::clone(&ipc_wake_fn)) {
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

        let tick_fast = Arc::new(AtomicBool::new(false));
        Self {
            settings,
            palette,
            history,
            recorder: RecordingManager::new(),
            tray,
            hotkey_mgr,
            ipc_server,
            ipc_tx,
            ipc_rx,
            ipc_wake_fn,
            _show_window_waiter: show_window_waiter,
            wake_tx,
            app_exited,
            winop_tx,
            tick_fast,
            dashboard_window: None,
            dashboard_hwnd: None,
            dashboard_page: DashboardPage::Home,
            is_dashboard_maximized,
            saved_window_layout,
            show_about_dialog: false,
            status_message: None,
            available_update: None,
            bg_job_tx,
            bg_job_rx,
            pending_startup_cli,
            exiting: false,
            show_window_requested: false,
            overlay_window: None,
            overlay_hwnd: None,
            overlay_opened_from_dashboard: false,
            overlay_hid_dashboard: false,
            overlay_launch: None,
            overlay_seq: 0,
            toast_window: None,
            toast_hwnd: None,
            toast_data: None,
            toast_shown_id: None,
            toast_hide_at: None,
            toast_seq: 0,
            hud_window: None,
            hud_hwnd: None,
            next_pin_offset: 0,
            pending_pins: VecDeque::new(),
            capture_delay_secs: 0,
            pending_delayed_capture: None,
            last_capture_region: None,
            active_hotkey_override: None,
            scrolling_rx: None,
            scrolling_preview: None,
            settings_save_pending: false,
            hud_layout: None,
            auto_capture_region: None,
            auto_capture_next_at: None,
            auto_capture_count: 0,
            pending_recording_stop_reply: None,
            recording_border: None,
            pending_video_countdown: None,
            upload_queue: UploadQueueManager::new(),
            pending_uploads: VecDeque::new(),
            upload_results: VecDeque::new(),
            watch_tracker: WatchFolderTracker::new(),
            next_watch_poll_at: Instant::now() + Duration::from_secs(2),
            next_history_check_at: Instant::now() + Duration::from_secs(2),
            upload_text_modal: None,
            upload_url_modal: None,
            oauth_modal: None,
            after_capture_menu: None,
            show_ocr_dialog: false,
            ocr_busy: false,
            ocr_source_name: String::new(),
            ocr_result: None,
            ocr_auto_copy_pending: false,
            update_downloading: false,
            ffmpeg_installing: false,
            downloaded_update: None,
            inline_edit: None,
            edit_seq: 0,
            hotkey_capture: None,
            history_view_mode: HistoryViewMode::Grid,
            history_filter: MediaFilter::All,
            history_search: String::new(),
            history_sort: HistorySortOrder::Newest,
            history_selected: HashSet::new(),
            history_show_favorites: false,
            history_thumbs: ThumbnailCache::new(),
            history_tag_edit: None,
            history_limit: 120,
            settings_tab: SettingsTab::General,
            tools_tab: ToolsTab::QrCode,
            tools_status: None,
            tools_qr_text: "https://github.com/fmoghaddampoor/RustyShare".to_string(),
            tools_qr_image: None,
            tools_qr_decode: None,
            tools_preview_image: None,
            tools_preview_name: String::new(),
            tools_effect_source: None,
            tools_effect_preview: None,
            tools_combine_images: Vec::new(),
            tools_split_images: Vec::new(),
            tools_color_rgb: [47, 124, 246],
            tools_color_history: vec![[47, 124, 246], [235, 64, 52], [48, 164, 108], [250, 204, 21]],
            tools_hash_result: None,
            tools_index_html: None,
            tools_code_text: "fn main() {\n    println!(\"Hello, RustyShare!\");\n}".to_string(),
            tools_code_title: "main.rs".to_string(),
            tools_code_dark: true,
            tools_network_adapters: Vec::new(),
            tools_selected_adapter: 0,
            tools_dns_status: None,
            tools_background_image: None,
            tools_background_preview: None,
            tools_background_tolerance: 32,
            tools_photo_source: None,
            tools_photo_preview: None,
            tools_photo_brightness: 0,
            tools_photo_contrast: 1.0,
            tools_photo_blur: 0.0,
            tools_photo_grayscale: false,
            tools_photo_sepia: false,
            tools_photo_invert: false,
            tools_ui: crate::ui::tools_page::ToolsUiState::default(),
            viewer: None,
            editor: None,
        }
    }

    /// Updates the transient status banner text.
    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.status_message = Some((msg.into(), Instant::now()));
    }

    /// Saves settings, reporting failures through the status banner.
    pub fn persist_settings(&mut self) {
        if let Err(err) = self.settings.save() {
            self.set_status(format!("Could not save settings: {err}"));
        }
    }

    /// Toggles between the default dark (Graphite) and light (Snow) themes.
    pub fn toggle_theme(&mut self) {
        let next = if self.settings.active_theme_preset().is_dark() {
            ThemePreset::Snow
        } else {
            ThemePreset::Graphite
        };
        self.set_theme_preset(next);
    }

    /// Selects a named theme preset, refreshes the palette, and persists settings.
    pub fn set_theme_preset(&mut self, preset: ThemePreset) {
        self.settings.set_theme_preset(preset);
        self.refresh_palette();
        self.persist_settings();
    }

    /// Rebuilds the palette after the theme or custom theme colors changed.
    pub fn refresh_palette(&mut self) {
        self.palette = apply_theme_preset_with_custom(
            self.settings.active_theme_preset(),
            Some(&self.settings.custom_theme),
        );
    }

    /// Requests a clean process exit through the event loop.
    pub fn request_exit(&mut self) {
        self.exiting = true;
        self.shutdown();
        let _ = self.wake_tx.try_send(WakeSignal::ExitRequested);
    }

    /// Releases tray/hotkey/IPC resources.
    pub fn shutdown(&mut self) {
        self.exiting = true;
        self.app_exited.store(true, Ordering::Release);

        // Finalize a running recording; an MP4 without its index cannot be played.
        self.pending_video_countdown = None;
        self.recording_border = None;
        if self.recorder.is_recording() {
            match self.recorder.stop() {
                Ok(done) => {
                    self.add_recording_to_history(done);
                }
                Err(err) => log::error!("Could not finish the recording on exit: {err}"),
            }
        }
        if std::mem::take(&mut self.settings_save_pending) {
            self.persist_settings();
        }
        self.save_dashboard_placement();
        if let Some(tray) = self.tray.take() {
            tray.remove_icon();
            std::mem::forget(tray);
        }
        self.ipc_server.take();
        self.hotkey_mgr.take();
        self._show_window_waiter.take();
    }

    /// Shows the dashboard (or switches its active page) and requests the window be opened/focused.
    pub fn show_dashboard(&mut self, page: DashboardPage) {
        self.dashboard_page = page;
        self.show_window_requested = true;
    }

    /// Saves the dashboard's physical bounds into the persisted window layout.
    pub fn save_dashboard_placement(&mut self) {
        self.remember_dashboard_placement();
        if self.settings.window_layout != self.saved_window_layout {
            if let Err(err) = self.settings.save() {
                log::warn!("Could not save window placement: {err}");
            } else {
                self.saved_window_layout = self.settings.window_layout.clone();
            }
        }
    }

    pub(crate) fn remember_dashboard_placement(&mut self) {
        let Some(hwnd) = self.dashboard_hwnd else { return };
        let Some(bounds) = win32_window::dashboard_bounds(hwnd) else { return };
        if win32_window::is_window_zoomed(hwnd) || win32_window::bounds_fill_work_area(bounds) {
            self.is_dashboard_maximized = true;
        }
        self.record_dashboard_bounds(bounds);
    }

    /// Drops the stored placement while Windows still has to centre a restored dashboard.
    fn forget_dashboard_bounds(&mut self) {
        self.saved_window_layout.dashboard = None;
        self.settings.window_layout.dashboard = None;
    }

    /// Stores `bounds` as the dashboard placement for its current maximized state.
    fn record_dashboard_bounds(&mut self, bounds: CaptureRect) {
        let previous = self.saved_window_layout.dashboard;
        let placement = DashboardPlacement {
            bounds,
            restored_bounds: if self.is_dashboard_maximized {
                previous
                    .and_then(|d| d.restored_bounds)
                    .filter(|b| !win32_window::bounds_fill_work_area(*b))
            } else {
                Some(bounds)
            },
            maximized: self.is_dashboard_maximized,
        };
        self.saved_window_layout.dashboard = Some(placement);
        self.settings.window_layout.dashboard = Some(placement);
    }

    /// Restores a maximized dashboard to its saved bounds and hands the gesture to a native header drag.
    ///
    /// The saved restored size is reused and placed so the header stays under the pointer.
    pub fn restore_dashboard_for_drag(&mut self) {
        if !self.is_dashboard_maximized {
            return;
        }
        let Some(hwnd) = self.dashboard_hwnd else { return };
        self.is_dashboard_maximized = false;
        let always_on_top = self.settings.always_on_top;
        let saved = self
            .settings
            .window_layout
            .dashboard
            .and_then(|placement| placement.restored_bounds)
            .filter(|bounds| !win32_window::bounds_fill_work_area(*bounds));
        if let Some(saved_bounds) = saved {
            let bounds = win32_window::restored_bounds_under_cursor(hwnd, saved_bounds);
            win32_window::release_mouse_capture();
            let _ = self.winop_tx.send(WinOp::PlaceDashboardAndDrag {
                hwnd,
                bounds,
                always_on_top,
            });
            let placement = DashboardPlacement {
                bounds,
                restored_bounds: Some(bounds),
                maximized: false,
            };
            self.settings.window_layout.dashboard = Some(placement);
            self.saved_window_layout.dashboard = Some(placement);
        } else {
            let _ = self.winop_tx.send(WinOp::RestoreCentered {
                hwnd,
                width: 1200,
                height: 780,
                always_on_top,
            });
            self.forget_dashboard_bounds();
        }
        let _ = self.settings.save();
    }

    /// Maximizes the dashboard to the monitor work area or restores the previous bounds.
    pub fn set_dashboard_maximized(&mut self, maximized: bool) {
        self.remember_dashboard_placement();
        self.is_dashboard_maximized = maximized;
        if let Some(hwnd) = self.dashboard_hwnd {
            let always_on_top = self.settings.always_on_top;
            if maximized {
                let _ = self
                    .winop_tx
                    .send(WinOp::MaximizeDashboard { hwnd, always_on_top });
                if let Some(bounds) = win32_window::dashboard_bounds(hwnd) {
                    self.record_dashboard_bounds(bounds);
                }
            } else if let Some(bounds) = self
                .settings
                .window_layout
                .dashboard
                .and_then(|placement| placement.restored_bounds)
                .filter(|bounds| !win32_window::bounds_fill_work_area(*bounds))
            {
                let _ = self.winop_tx.send(WinOp::PlaceDashboard {
                    hwnd,
                    bounds,
                    maximized: false,
                    always_on_top,
                });

                // The window is still maximized until the worker has placed it, so record the
                // requested bounds. Reading them back now would mark it as maximized again.
                self.record_dashboard_bounds(bounds);
            } else {
                let _ = self.winop_tx.send(WinOp::RestoreCentered {
                    hwnd,
                    width: 1200,
                    height: 780,
                    always_on_top,
                });
                self.forget_dashboard_bounds();
            }
        }
        let _ = self.settings.save();
    }

    /// Rebuilds the IPC server after MCP settings change.
    pub fn reload_ipc_server(&mut self) {
        self.ipc_server = None;
        if self.settings.mcp_ipc_enabled {
            match IpcServer::start(self.settings.mcp_ipc_port, self.ipc_tx.clone(), Arc::clone(&self.ipc_wake_fn)) {
                Ok(srv) => self.ipc_server = Some(srv),
                Err(err) => self.set_status(format!("IPC error: {err}")),
            }
        }
    }

    /// Reloads hotkey bindings after the user edited them.
    pub fn reload_hotkeys(&mut self) {
        if let Some(mgr) = self.hotkey_mgr.as_mut() {
            mgr.reload(&self.settings.hotkeys);
        }
    }

    /// Builds a standard `IpcResponse::Ok` carrying current recording state.
    pub fn build_status_response(&self, message: &str) -> IpcResponse {
        IpcResponse::Ok {
            message: message.to_string(),
            entry: None,
            is_recording: self.recorder.is_recording(),
            recording_mode: self.recorder.state().map(|s| s.mode),
            output_path: None,
            elapsed_secs: self.recorder.state().map(|s| s.elapsed_secs()),
        }
    }

    /// Processes a coalesced batch of wake signals; returns `true` when the app should quit.
    pub(crate) fn process_signals(&mut self, signals: &[WakeSignal], cx: &mut Context<Self>) -> bool {
        let mut dirty = false;

        if signals.contains(&WakeSignal::ShowWindowEvent) {
            self.show_window_requested = true;
            dirty = true;
        }

        if signals.contains(&WakeSignal::TrayEvent) {
            let actions = self.tray.as_ref().map(|t| t.poll_actions()).unwrap_or_default();
            for action in actions {
                dirty = true;
                if matches!(action, TrayAction::Exit) {
                    self.request_exit();
                    return true;
                }
                self.handle_tray_action(action);
            }
        }

        if signals.contains(&WakeSignal::HotkeyEvent) {
            if self.hotkey_capture.is_none() {
                let hotkeys = self.hotkey_mgr.as_ref().map(|m| m.poll_triggered()).unwrap_or_default();
                for hk in hotkeys {
                    self.handle_hotkey_action(hk);
                    dirty = true;
                }
                let wf_ids = self.hotkey_mgr.as_ref().map(|m| m.poll_triggered_workflows()).unwrap_or_default();
                for wf_id in wf_ids {
                    self.handle_custom_workflow(&wf_id);
                    dirty = true;
                }
            }
        }

        if signals.contains(&WakeSignal::IpcEvent) {
            while let Ok(cmd) = self.ipc_rx.try_recv() {
                if matches!(&cmd.request, IpcRequest::StopRecording)
                    && self.pending_recording_stop_reply.is_none()
                    && self.recorder.is_recording()
                {
                    self.pending_recording_stop_reply = Some(cmd.reply_tx);
                    self.stop_active_recording();
                    dirty = true;
                    continue;
                }
                let response = self.handle_ipc_request(cmd.request);
                let _ = cmd.reply_tx.send(response);
                dirty = true;
            }
        }

        if signals.contains(&WakeSignal::BackgroundJob) {
            while let Ok(job) = self.bg_job_rx.try_recv() {
                self.process_bg_job(job);
                dirty = true;
            }
        }

        if signals.contains(&WakeSignal::Tick) {
            dirty |= self.tick();
        }

        if dirty {
            cx.notify();
        }
        self.exiting
    }

    fn tick(&mut self) -> bool {
        let now = Instant::now();
        let mut dirty = false;

        if std::mem::take(&mut self.settings_save_pending) {
            self.persist_settings();
        }

        if let Some((_, at)) = &self.status_message {
            if now.duration_since(*at) > Duration::from_secs(9) {
                self.status_message = None;
                dirty = true;
            }
        }

        if let Some(at) = self.toast_hide_at {
            if now >= at {
                self.toast_hide_at = None;
                if self.toast_data.is_some() {
                    self.toast_data = None;
                    dirty = true;
                }
            }
        }

        if let Some((target_at, purpose)) = self.pending_delayed_capture {
            if now >= target_at {
                self.pending_delayed_capture = None;
                self.status_message = None;
                self.open_capture_overlay(purpose);
                dirty = true;
            } else {
                let rem = (target_at - now).as_secs_f64().ceil() as u64;
                let msg = format!("Capturing in {rem}s...");
                if self.status_text() != msg {
                    self.set_status(msg);
                    dirty = true;
                }
            }
        }

        if let Some(cd) = &self.pending_video_countdown {
            if now >= cd.start_at {
                if let Some(cd) = self.pending_video_countdown.take() {
                    self.start_video_recording_now(cd.rect, cd.max_duration_secs);
                }
                dirty = true;
            } else {
                dirty = true;
            }
        }

        if let (Some(region), Some(next_at)) = (self.auto_capture_region, self.auto_capture_next_at) {
            if now >= next_at {
                let interval = Duration::from_secs(self.settings.auto_capture_interval_secs.max(1));
                self.auto_capture_next_at = Some(now + interval);
                match self.capture_snapshot_with_image("region", Some(region), None, false, &[]) {
                    Ok((entry, _img)) => {
                        self.auto_capture_count += 1;
                        self.set_status(format!(
                            "Auto Capture #{}: {}",
                            self.auto_capture_count, entry.file_name
                        ));
                    }
                    Err(err) => self.set_status(format!("Auto capture failed: {err}")),
                }
                dirty = true;
            }
        }

        if self.scrolling_rx.is_some() {
            dirty |= self.poll_scrolling_capture();
        }

        if let Some(finished) = self.recorder.poll_finished() {
            self.on_recording_finished(finished);
            dirty = true;
        }

        if self.recorder.is_recording() {
            dirty = true;
        }

        if !self.settings.watch_folders.is_empty() && now >= self.next_watch_poll_at {
            self.next_watch_poll_at = now + Duration::from_millis(1500);
            let hits = self.watch_tracker.poll_new_files(&self.settings.watch_folders);
            for hit in hits {
                self.process_watch_folder_hit(hit);
                dirty = true;
            }
        }

        if self.dashboard_window.is_some() && now >= self.next_history_check_at {
            self.next_history_check_at = now + Duration::from_secs(2);
            if self.history.reload_if_modified() {
                dirty = true;
            }
        }

        if self.upload_queue.active_count() > 0 && self.dashboard_window.is_some() {
            dirty = true;
        }

        let fast = self.pending_delayed_capture.is_some()
            || self.pending_video_countdown.is_some()
            || self.recorder.is_recording()
            || self.scrolling_rx.is_some()
            || self.upload_queue.active_count() > 0
            || self.auto_capture_region.is_some()
            || !self.settings.watch_folders.is_empty();
        self.tick_fast.store(fast, Ordering::Relaxed);

        dirty
    }

    /// Current status banner text, if any.
    pub fn status_text(&self) -> String {
        self.status_message.as_ref().map(|(m, _)| m.clone()).unwrap_or_default()
    }

    /// Runs a tray/sidebar action from UI code, matching tray-menu behavior exactly.
    pub fn run_tray_action(&mut self, action: TrayAction) {
        self.handle_tray_action(action);
    }

    fn handle_tray_action(&mut self, action: TrayAction) {
        log::info!("TrayAction dispatched: {:?}", action);
        set_crash_breadcrumb(format!("tray_action:{action:?}"));
        match action {
            TrayAction::OpenDashboard => self.show_dashboard(self.dashboard_page.clone()),
            TrayAction::TrayClick(kind) => {
                let configured = match kind {
                    TrayClickKind::LeftClick => self.settings.tray_left_click,
                    TrayClickKind::MiddleClick => self.settings.tray_middle_click,
                    TrayClickKind::DoubleClick => self.settings.tray_double_click,
                };
                self.dispatch_tray_click_action(configured);
            }
            TrayAction::CaptureRegion => self.open_capture_overlay(CapturePurpose::SnapshotAnnotate),
            TrayAction::CaptureRegionLight => self.open_capture_overlay(CapturePurpose::SnapshotLight),
            TrayAction::PinRegion => self.open_capture_overlay(CapturePurpose::PinRegion),
            TrayAction::CaptureFullscreen => self.capture_non_interactive("fullscreen", None, None),
            TrayAction::CaptureActiveWindow => self.capture_non_interactive("active_window", None, None),
            TrayAction::ScrollingCapture => self.open_capture_overlay(CapturePurpose::PickScrollingRegion),
            TrayAction::ScreenRuler => self.open_capture_overlay(CapturePurpose::ScreenRuler),
            TrayAction::ScanQr => self.open_capture_overlay(CapturePurpose::ScanQrRegion),
            TrayAction::OcrRegion => self.open_capture_overlay(CapturePurpose::OcrRegion),
            TrayAction::ColorPicker => self.open_capture_overlay(CapturePurpose::ColorPicker),
            TrayAction::UploadFile => self.prompt_and_upload_file(),
            TrayAction::UploadClipboard => self.upload_clipboard_content(),
            TrayAction::UploadText => {
                self.upload_text_modal = Some(String::new());
                self.begin_edit("modal.upload_text", "", "Paste or type the text to upload...", false);
                self.show_dashboard(self.dashboard_page.clone());
            }
            TrayAction::RecordVideoRegion => self.open_capture_overlay(CapturePurpose::PickVideoRegion),
            TrayAction::RecordVideoFullscreen => {
                let rect = get_primary_monitor_rect();
                self.begin_video_recording(rect, None);
            }
            TrayAction::RecordGifRegion => self.open_capture_overlay(CapturePurpose::PickGifRegion),
            TrayAction::RecordAudio => self.begin_audio_recording(),
            TrayAction::StopRecording => self.stop_active_recording(),
            TrayAction::OpenEditor => {
                if let Some(latest) = self.history.latest_image().cloned() {
                    self.open_image_file_in_editor(&latest.file_path);
                } else {
                    self.open_capture_overlay(CapturePurpose::SnapshotAnnotate);
                }
            }
            TrayAction::OpenScreenshotsFolder => {
                let dir = self.settings.output_directory.clone();
                let _ = self.winop_tx.send(WinOp::OpenFolder(dir));
            }
            TrayAction::OpenTools => self.show_dashboard(DashboardPage::Tools),
            TrayAction::OpenHotkeys => self.show_dashboard(DashboardPage::Hotkeys),
            TrayAction::OpenSettings => self.show_dashboard(DashboardPage::Settings),
            TrayAction::OpenAbout => {
                self.show_about_dialog = true;
                self.show_dashboard(self.dashboard_page.clone());
            }
            TrayAction::Exit => self.request_exit(),
        }
    }

    fn handle_hotkey_action(&mut self, action: HotkeyAction) {
        if self.overlay_window.is_some()
            && matches!(
                action,
                HotkeyAction::CaptureRegion
                    | HotkeyAction::OcrRegion
                    | HotkeyAction::RecordVideoRegion
                    | HotkeyAction::RecordGifRegion
            )
        {
            log::info!("Ignoring {:?} hotkey while capture overlay is already active", action);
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
            HotkeyAction::CaptureRegion => self.open_capture_overlay(CapturePurpose::SnapshotAnnotate),
            HotkeyAction::RepeatLastRegion => {
                if let Some(rect) = self.last_capture_region {
                    self.capture_non_interactive("region", Some(rect), None);
                } else {
                    self.open_capture_overlay(CapturePurpose::SnapshotAnnotate);
                }
            }
            HotkeyAction::CaptureFullscreen => self.capture_non_interactive("fullscreen", None, None),
            HotkeyAction::CaptureMonitor => {
                let idx = self.settings.capture_monitor_index;
                self.capture_non_interactive("monitor", None, Some(idx));
            }
            HotkeyAction::CaptureActiveWindow => self.capture_non_interactive("active_window", None, None),
            HotkeyAction::OcrRegion => self.open_capture_overlay(CapturePurpose::OcrRegion),
            HotkeyAction::RecordVideoRegion => self.open_capture_overlay(CapturePurpose::PickVideoRegion),
            HotkeyAction::RecordVideoFullscreen => {
                let rect = get_primary_monitor_rect();
                self.begin_video_recording(rect, None);
            }
            HotkeyAction::RecordGifRegion => self.open_capture_overlay(CapturePurpose::PickGifRegion),
            HotkeyAction::RecordAudio => self.begin_audio_recording(),
            HotkeyAction::StopRecording => {
                self.active_hotkey_override = None;
                self.stop_active_recording();
            }
            HotkeyAction::OpenLastInEditor => {
                self.active_hotkey_override = None;
                if let Some(latest) = self.history.latest_image().cloned() {
                    self.open_image_file_in_editor(&latest.file_path);
                }
            }
        }
    }

    fn handle_ipc_request(&mut self, req: IpcRequest) -> IpcResponse {
        match req {
            IpcRequest::Ping => self.build_status_response("pong"),
            IpcRequest::GetStatus => self.build_status_response("ok"),
            IpcRequest::CaptureSnapshot {
                mode,
                rect,
                monitor_index,
                copy_to_clipboard,
                annotations,
            } => {
                if mode == "interactive" {
                    self.open_capture_overlay(CapturePurpose::SnapshotAnnotate);
                    return IpcResponse::Ok {
                        message: "Interactive capture overlay opened".to_string(),
                        entry: None,
                        is_recording: self.recorder.is_recording(),
                        recording_mode: None,
                        output_path: None,
                        elapsed_secs: None,
                    };
                }
                match self.capture_snapshot_sync(&mode, rect, monitor_index, copy_to_clipboard, &annotations) {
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
                        self.on_recording_started(target_rect, RecordingMode::Video);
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
                        self.on_recording_started(target_rect, RecordingMode::Gif);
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
                self.open_image_file_in_editor(&file_path);
                self.show_window_requested = true;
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
                    return IpcResponse::Error {
                        message: "Browser uploads are not configured or the URL is invalid".into(),
                    };
                }
                self.spawn_upload_url_download(url);
                IpcResponse::Ok {
                    message: "Download queued in RustyShare".into(),
                    entry: None,
                    is_recording: self.recorder.is_recording(),
                    recording_mode: self.recorder.state().map(|state| state.mode),
                    output_path: None,
                    elapsed_secs: None,
                }
            }
            IpcRequest::ReloadFromDisk => {
                let reloaded = AppSettings::load();
                let theme_changed = reloaded.theme != self.settings.theme
                    || reloaded.custom_theme != self.settings.custom_theme;
                let hotkeys_changed = reloaded.hotkeys != self.settings.hotkeys;
                self.settings = reloaded;
                if theme_changed {
                    self.refresh_palette();
                }
                if hotkeys_changed {
                    self.reload_hotkeys();
                }
                let _ = self.history.reload_if_modified();
                self.build_status_response("Reloaded settings and history")
            }
        }
    }

    fn process_bg_job(&mut self, job: BackgroundJobResult) {
        match job {
            BackgroundJobResult::OcrFinished { name, result } => {
                self.ocr_busy = false;
                self.show_ocr_dialog = true;
                self.ocr_source_name = name;
                let is_text_copied = self.ocr_auto_copy_pending
                    && result.as_ref().is_ok_and(|ocr| !ocr.full_text.trim().is_empty());
                if !is_text_copied {
                    // The result dialog lives in the dashboard.
                    self.show_dashboard(self.dashboard_page.clone());
                }
                if let Ok(res) = &result {
                    if self.ocr_auto_copy_pending && !res.full_text.trim().is_empty() {
                        let _ = copy_text_to_clipboard(&res.full_text);
                        self.set_status("OCR complete (copied text to clipboard)");
                    } else {
                        self.set_status("OCR complete");
                    }
                } else if let Err(err) = &result {
                    self.set_status(format!("OCR failed: {err}"));
                }
                self.ocr_auto_copy_pending = false;
                self.ocr_result = Some(result);
            }
            other => self.process_bg_job_actions(other),
        }
    }

    /// Applies an inline text edit initiated with [`Self::begin_edit`].
    pub fn begin_edit(&mut self, key: &str, initial: &str, hint: &str, password: bool) {
        self.edit_seq += 1;
        self.inline_edit = Some(InlineEdit {
            key: key.to_string(),
            value: initial.to_string(),
            hint: hint.to_string(),
            password,
        });
    }

    /// Cancels any active inline text edit.
    pub fn cancel_edit(&mut self) {
        self.inline_edit = None;
    }

    /// Applies edited text to the state identified by the inline edit key.
    pub fn apply_inline_edit(&mut self, text: &str) {
        let Some(edit) = self.inline_edit.as_mut() else { return };
        edit.value = text.to_string();
        let key = edit.key.clone();
        if key == "modal.upload_text" {
            if let Some(slot) = self.upload_text_modal.as_mut() {
                *slot = text.to_string();
            }
            return;
        }
        if key == "modal.upload_url" {
            if let Some(slot) = self.upload_url_modal.as_mut() {
                *slot = text.to_string();
            }
            return;
        }
        if let Some(id) = key.strip_prefix("history.tags.") {
            self.history_tag_edit = Some((id.to_string(), text.to_string()));
            return;
        }
        if let Some(rest) = key.strip_prefix("oauth.") {
            let mut parts = rest.splitn(2, '.');
            let provider_tag = parts.next().unwrap_or_default();
            let field = parts.next().unwrap_or_default();
            if let Some((provider, client_id, client_secret)) = self.oauth_modal.as_mut() {
                if format!("{provider:?}") == provider_tag {
                    if field == "id" {
                        *client_id = text.to_string();
                    } else {
                        *client_secret = text.to_string();
                    }
                }
            }
            return;
        }
        self.apply_inline_edit_to_state(&key, text);
    }

    /// Runs a global hotkey action programmatically (used by the Home shortcuts list).
    pub fn trigger_hotkey_action(&mut self, action: HotkeyAction) {
        self.handle_hotkey_action(action);
    }

    /// Handles `--upload <path>` from an Explorer right-click without a dashboard.
    pub fn ingest_for_external_action(&mut self, path: &std::path::Path) {
        match self.ingest_external_file(path, true) {
            Ok(entry) => self.set_status(format!("Uploading {}", entry.file_name)),
            Err(err) => self.set_status(format!("Upload failed: {err}")),
        }
    }
}

fn resolve_rect(rect: Option<CaptureRect>, monitor_index: Option<usize>) -> CaptureRect {
    if let Some(r) = rect {
        return r;
    }
    let index = monitor_index.unwrap_or(0);
    enumerate_monitors()
        .into_iter()
        .find(|m| m.index == index)
        .map(|m| m.rect)
        .unwrap_or_else(get_primary_monitor_rect)
}

/// Debug-only scripted pointer input for exercising the capture overlay without OS input.
#[cfg(debug_assertions)]
async fn qa_overlay_script(core: &Entity<RustyShareCore>, cx: &mut AsyncApp) {
    let Ok(script) = std::env::var("RUSTYSHARE_QA_OVERLAY_SCRIPT") else {
        return;
    };
    let mut handle = None;
    for _ in 0..80 {
        cx.background_executor()
            .timer(Duration::from_millis(120))
            .await;
        handle = cx.update(|cx| core.read(cx).overlay_window);
        if handle.is_some() {
            break;
        }
    }
    let Some(handle) = handle else {
        log::warn!("QA script: overlay window never opened");
        return;
    };
    log::info!("QA script: running {script}");
    cx.background_executor()
        .timer(Duration::from_millis(700))
        .await;
    for step in script.split(';') {
        let step = step.trim();
        if step.is_empty() {
            continue;
        }
        let (cmd, arg) = step.split_once(':').unwrap_or((step, ""));
        let nums: Vec<f32> = arg
            .split(',')
            .filter_map(|s| s.trim().parse::<f32>().ok())
            .collect();
        match cmd {
            "wait" => {
                let ms = nums.first().copied().unwrap_or(100.0) as u64;
                cx.background_executor().timer(Duration::from_millis(ms)).await;
            }
            "m" if nums.len() >= 2 => {
                qa_dispatch(cx, handle, qa_move_event(nums[0], nums[1], None));
                cx.background_executor().timer(Duration::from_millis(120)).await;
            }
            "d" if nums.len() >= 2 => {
                qa_dispatch(cx, handle, qa_down_event(nums[0], nums[1]));
                cx.background_executor().timer(Duration::from_millis(100)).await;
            }
            "u" if nums.len() >= 2 => {
                qa_dispatch(cx, handle, qa_up_event(nums[0], nums[1]));
                cx.background_executor().timer(Duration::from_millis(180)).await;
            }
            "click" if nums.len() >= 2 => {
                qa_dispatch(cx, handle, qa_move_event(nums[0], nums[1], None));
                cx.background_executor().timer(Duration::from_millis(120)).await;
                qa_dispatch(cx, handle, qa_down_event(nums[0], nums[1]));
                cx.background_executor().timer(Duration::from_millis(90)).await;
                qa_dispatch(cx, handle, qa_up_event(nums[0], nums[1]));
                cx.background_executor().timer(Duration::from_millis(220)).await;
            }
            "drag" if nums.len() >= 4 => {
                let (x1, y1, x2, y2) = (nums[0], nums[1], nums[2], nums[3]);
                qa_dispatch(cx, handle, qa_move_event(x1, y1, None));
                cx.background_executor().timer(Duration::from_millis(120)).await;
                qa_dispatch(cx, handle, qa_down_event(x1, y1));
                cx.background_executor().timer(Duration::from_millis(90)).await;
                for i in 1..=8 {
                    let t = i as f32 / 8.0;
                    let x = x1 + (x2 - x1) * t;
                    let y = y1 + (y2 - y1) * t;
                    qa_dispatch(cx, handle, qa_move_event(x, y, Some(gpui::MouseButton::Left)));
                    cx.background_executor().timer(Duration::from_millis(45)).await;
                }
                qa_dispatch(cx, handle, qa_up_event(x2, y2));
                cx.background_executor().timer(Duration::from_millis(260)).await;
            }
            // Drags for about 1.5 s with a mouse-like event rate and logs the frame rate.
            "bench" if nums.len() >= 4 => {
                use crate::ui::capture_overlay_gpui::RENDERED_FRAMES;
                let (x1, y1, x2, y2) = (nums[0], nums[1], nums[2], nums[3]);
                qa_dispatch(cx, handle, qa_move_event(x1, y1, None));
                qa_dispatch(cx, handle, qa_down_event(x1, y1));
                let first_frame = RENDERED_FRAMES.load(Ordering::Relaxed);
                let started = Instant::now();
                let mut slowest_step = Duration::ZERO;
                while started.elapsed() < Duration::from_millis(1500) {
                    let step_started = Instant::now();
                    let t = (started.elapsed().as_secs_f32() / 1.5).min(1.0);
                    let x = x1 + (x2 - x1) * t;
                    let y = y1 + (y2 - y1) * t;
                    qa_dispatch(cx, handle, qa_move_event(x, y, Some(gpui::MouseButton::Left)));
                    cx.background_executor().timer(Duration::from_millis(8)).await;
                    slowest_step = slowest_step.max(step_started.elapsed());
                }
                let frames = RENDERED_FRAMES.load(Ordering::Relaxed) - first_frame;
                log::info!(
                    "QA bench: {:.0} frames/s, slowest step {} ms",
                    frames as f32 / started.elapsed().as_secs_f32(),
                    slowest_step.as_millis()
                );
                qa_dispatch(cx, handle, qa_up_event(x2, y2));
                cx.background_executor().timer(Duration::from_millis(260)).await;
            }
            _ => {
                log::warn!("QA script: unknown step {step}");
            }
        }
    }
    log::info!("QA script: done");
}

#[cfg(debug_assertions)]
fn qa_dispatch(cx: &mut AsyncApp, handle: AnyWindowHandle, event: gpui::PlatformInput) {
    cx.update(|cx| {
        let _ = handle.update(cx, |_view, window, cx| {
            window.dispatch_event(event, cx);
        });
    });
}

#[cfg(debug_assertions)]
fn qa_move_event(x: f32, y: f32, pressed: Option<gpui::MouseButton>) -> gpui::PlatformInput {
    gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
        position: gpui::point(gpui::px(x), gpui::px(y)),
        pressed_button: pressed,
        modifiers: gpui::Modifiers::default(),
    })
}

#[cfg(debug_assertions)]
fn qa_down_event(x: f32, y: f32) -> gpui::PlatformInput {
    gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
        button: gpui::MouseButton::Left,
        position: gpui::point(gpui::px(x), gpui::px(y)),
        modifiers: gpui::Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    })
}

#[cfg(debug_assertions)]
fn qa_up_event(x: f32, y: f32) -> gpui::PlatformInput {
    gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
        button: gpui::MouseButton::Left,
        position: gpui::point(gpui::px(x), gpui::px(y)),
        modifiers: gpui::Modifiers::default(),
        click_count: 1,
    })
}

#[cfg(test)]
mod overlay_launch_tests {
    use super::*;

    fn window(title: &str, rect: CaptureRect) -> WindowInfo {
        WindowInfo { title: title.to_string(), rect }
    }

    #[test]
    fn a_window_stretched_over_all_monitors_is_not_a_click_target() {
        let left_monitor = CaptureRect::new(-1920, 0, 1920, 1080);
        let right_monitor = CaptureRect::new(0, 0, 1920, 1080);
        let monitors = [left_monitor, right_monitor]
            .into_iter()
            .enumerate()
            .map(|(index, rect)| MonitorInfo {
                index,
                name: format!("Monitor {index}"),
                rect,
                is_primary: rect.x == 0,
            })
            .collect();
        let launch = OverlayLaunch {
            id: 1,
            purpose: CapturePurpose::SnapshotAnnotate,
            image: Arc::new(RgbaImage::new(1, 1)),
            virtual_rect: CaptureRect::new(-1920, 0, 3840, 1080),
            monitors,
            windows: vec![
                window("Helper layer", CaptureRect::new(-1920, 0, 3840, 1080)),
                window("Maximized editor", CaptureRect::new(0, 0, 1920, 1080)),
            ],
        };

        let target_title = |x, y| launch.window_under(x, y).map(|target| target.title.as_str());
        assert_eq!(target_title(400, 300), Some("Maximized editor"));
        assert_eq!(target_title(-400, 300), None);
    }
}
