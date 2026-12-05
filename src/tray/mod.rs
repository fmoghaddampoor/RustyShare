use crossbeam_channel::{Receiver, Sender};
use std::sync::Arc;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// Tray mouse click kind routed to `AppSettings::tray_*_click`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayClickKind {
    LeftClick,
    MiddleClick,
    DoubleClick,
}

/// Commands triggered from the Windows system tray icon or context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    OpenDashboard,
    TrayClick(TrayClickKind),
    CaptureRegion,
    CaptureRegionLight,
    PinRegion,
    CaptureFullscreen,
    CaptureActiveWindow,
    ScrollingCapture,
    ScreenRuler,
    ScanQr,
    OcrRegion,
    ColorPicker,
    UploadFile,
    UploadClipboard,
    UploadText,
    OpenTools,
    RecordVideoRegion,
    RecordVideoFullscreen,
    RecordGifRegion,
    RecordAudio,
    StopRecording,
    OpenEditor,
    OpenScreenshotsFolder,
    OpenHotkeys,
    OpenSettings,
    OpenAbout,
    Exit,
}

/// Manages the persistent system tray icon and native menu items.
pub struct TrayController {
    tray_icon: TrayIcon,
    idle_icon: Icon,
    recording_icon: Icon,
    stop_item: MenuItem,
    menu_rx: Receiver<MenuEvent>,
    tray_rx: Receiver<TrayIconEvent>,
    id_open_dashboard: MenuId,
    id_capture_region: MenuId,
    id_capture_region_light: MenuId,
    id_pin_region: MenuId,
    id_capture_fullscreen: MenuId,
    id_capture_active_window: MenuId,
    id_scrolling_capture: MenuId,
    id_screen_ruler: MenuId,
    id_scan_qr: MenuId,
    id_ocr_region: MenuId,
    id_color_picker: MenuId,
    id_upload_file: MenuId,
    id_upload_clipboard: MenuId,
    id_upload_text: MenuId,
    id_open_tools: MenuId,
    id_record_video_region: MenuId,
    id_record_video_fullscreen: MenuId,
    id_record_gif_region: MenuId,
    id_record_audio: MenuId,
    id_stop_recording: MenuId,
    id_open_editor: MenuId,
    id_open_folder: MenuId,
    id_open_hotkeys: MenuId,
    id_open_settings: MenuId,
    id_open_about: MenuId,
    id_exit: MenuId,
}

impl TrayController {
    /// Creates and registers the RustyShare tray icon and native context menu with immediate wake callbacks.
    pub fn new(on_event: impl Fn(bool) + Send + Sync + 'static) -> Result<Self, String> {
        let idle_icon = build_tray_icon(false)?;
        let recording_icon = build_tray_icon(true)?;

        let open_dashboard = MenuItem::new("Open RustyShare", true, None);
        let capture_region = MenuItem::new("Capture Region (Annotate)", true, None);
        let capture_region_light = MenuItem::new("Capture Region (Light)", true, None);
        let pin_region = MenuItem::new("Pin Region to Screen", true, None);
        let capture_fullscreen = MenuItem::new("Capture Fullscreen", true, None);
        let capture_active_window = MenuItem::new("Capture Active Window", true, None);
        let scrolling_capture = MenuItem::new("Scrolling Capture (Region)", true, None);
        let screen_ruler = MenuItem::new("Screen Ruler", true, None);
        let scan_qr = MenuItem::new("Scan QR Code (Region)", true, None);
        let ocr_region = MenuItem::new("OCR Text (Region)", true, None);
        let color_picker = MenuItem::new("Screen Color Picker", true, None);
        let upload_file = MenuItem::new("Upload File...", true, None);
        let upload_clipboard = MenuItem::new("Upload Clipboard", true, None);
        let upload_text = MenuItem::new("Upload Text...", true, None);
        let open_tools = MenuItem::new("Tools & Utilities...", true, None);
        let record_video_region = MenuItem::new("Record Video (Region)", true, None);
        let record_video_fullscreen = MenuItem::new("Record Video (Fullscreen)", true, None);
        let record_gif_region = MenuItem::new("Record GIF (Region)", true, None);
        let record_audio = MenuItem::new("Record Audio Only (WAV/M4A)", true, None);
        let stop_recording = MenuItem::new("Stop Recording", false, None);
        let open_editor = MenuItem::new("Open Image Editor...", true, None);
        let open_folder = MenuItem::new("Screenshots Folder", true, None);
        let open_hotkeys = MenuItem::new("Hotkey Settings...", true, None);
        let open_settings = MenuItem::new("Application Settings...", true, None);
        let open_about = MenuItem::new("About RustyShare...", true, None);
        let exit = MenuItem::new("Exit", true, None);

        let id_exit = exit.id().clone();
        let (menu_tx, menu_rx): (Sender<MenuEvent>, Receiver<MenuEvent>) =
            crossbeam_channel::unbounded();
        let (tray_tx, tray_rx): (Sender<TrayIconEvent>, Receiver<TrayIconEvent>) =
            crossbeam_channel::unbounded();

        let notify: Arc<dyn Fn(bool) + Send + Sync> = Arc::new(on_event);
        let notify_menu = Arc::clone(&notify);
        let exit_id_for_menu = id_exit.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let is_exit = event.id == exit_id_for_menu;
            let _ = menu_tx.send(event);
            notify_menu(is_exit);
        }));
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            let should_wake = matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left | MouseButton::Middle,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            );
            let _ = tray_tx.send(event);
            if should_wake {
                notify(false);
            }
        }));

        let menu = Menu::new();
        menu.append(&open_dashboard).map_err(menu_err)?;
        menu.append(&PredefinedMenuItem::separator()).map_err(menu_err)?;
        menu.append(&capture_region).map_err(menu_err)?;
        menu.append(&capture_region_light).map_err(menu_err)?;
        menu.append(&pin_region).map_err(menu_err)?;
        menu.append(&capture_fullscreen).map_err(menu_err)?;
        menu.append(&capture_active_window).map_err(menu_err)?;
        menu.append(&scrolling_capture).map_err(menu_err)?;
        menu.append(&screen_ruler).map_err(menu_err)?;
        menu.append(&scan_qr).map_err(menu_err)?;
        menu.append(&ocr_region).map_err(menu_err)?;
        menu.append(&color_picker).map_err(menu_err)?;
        menu.append(&PredefinedMenuItem::separator()).map_err(menu_err)?;
        menu.append(&upload_file).map_err(menu_err)?;
        menu.append(&upload_clipboard).map_err(menu_err)?;
        menu.append(&upload_text).map_err(menu_err)?;
        menu.append(&PredefinedMenuItem::separator()).map_err(menu_err)?;
        menu.append(&record_video_region).map_err(menu_err)?;
        menu.append(&record_video_fullscreen).map_err(menu_err)?;
        menu.append(&record_gif_region).map_err(menu_err)?;
        menu.append(&record_audio).map_err(menu_err)?;
        menu.append(&stop_recording).map_err(menu_err)?;
        menu.append(&PredefinedMenuItem::separator()).map_err(menu_err)?;
        menu.append(&open_editor).map_err(menu_err)?;
        menu.append(&open_tools).map_err(menu_err)?;
        menu.append(&open_folder).map_err(menu_err)?;
        menu.append(&open_hotkeys).map_err(menu_err)?;
        menu.append(&open_settings).map_err(menu_err)?;
        menu.append(&open_about).map_err(menu_err)?;
        menu.append(&PredefinedMenuItem::separator()).map_err(menu_err)?;
        menu.append(&exit).map_err(menu_err)?;

        let tray_icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("RustyShare — Ready")
            .with_icon(idle_icon.clone())
            .build()
            .map_err(|err| format!("Failed to create tray icon: {err}"))?;

        let id_stop_recording = stop_recording.id().clone();
        Ok(Self {
            tray_icon,
            idle_icon,
            recording_icon,
            stop_item: stop_recording,
            menu_rx,
            tray_rx,
            id_open_dashboard: open_dashboard.id().clone(),
            id_capture_region: capture_region.id().clone(),
            id_capture_region_light: capture_region_light.id().clone(),
            id_pin_region: pin_region.id().clone(),
            id_capture_fullscreen: capture_fullscreen.id().clone(),
            id_capture_active_window: capture_active_window.id().clone(),
            id_scrolling_capture: scrolling_capture.id().clone(),
            id_screen_ruler: screen_ruler.id().clone(),
            id_scan_qr: scan_qr.id().clone(),
            id_ocr_region: ocr_region.id().clone(),
            id_color_picker: color_picker.id().clone(),
            id_upload_file: upload_file.id().clone(),
            id_upload_clipboard: upload_clipboard.id().clone(),
            id_upload_text: upload_text.id().clone(),
            id_open_tools: open_tools.id().clone(),
            id_record_video_region: record_video_region.id().clone(),
            id_record_video_fullscreen: record_video_fullscreen.id().clone(),
            id_record_gif_region: record_gif_region.id().clone(),
            id_record_audio: record_audio.id().clone(),
            id_stop_recording,
            id_open_editor: open_editor.id().clone(),
            id_open_folder: open_folder.id().clone(),
            id_open_hotkeys: open_hotkeys.id().clone(),
            id_open_settings: open_settings.id().clone(),
            id_open_about: open_about.id().clone(),
            id_exit,
        })
    }

    /// Hides the system tray icon immediately prior to process exit.
    pub fn remove_icon(&self) {
        let _ = self.tray_icon.set_visible(false);
    }

    /// Updates tray icon color, tooltip, and Stop Recording menu item state.
    pub fn set_recording(&self, recording: bool, label: &str) {
        self.stop_item.set_enabled(recording);
        if recording {
            let _ = self.tray_icon.set_icon(Some(self.recording_icon.clone()));
            let _ = self.tray_icon.set_tooltip(Some(label));
        } else {
            let _ = self.tray_icon.set_icon(Some(self.idle_icon.clone()));
            let _ = self.tray_icon.set_tooltip(Some("RustyShare — Ready"));
        }
    }

    /// Polls any pending tray click or context menu item events.
    pub fn poll_actions(&self) -> Vec<TrayAction> {
        let mut actions = Vec::new();
        let mut queued_open_dashboard = false;
        while let Ok(event) = self.menu_rx.try_recv() {
            if let Some(action) = self.map_menu_id(&event.id) {
                if action == TrayAction::OpenDashboard {
                    queued_open_dashboard = true;
                }
                actions.push(action);
            }
        }
        while let Ok(event) = self.tray_rx.try_recv() {
            match event {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } => {
                    if !queued_open_dashboard {
                        queued_open_dashboard = true;
                        actions.push(TrayAction::TrayClick(TrayClickKind::LeftClick));
                    }
                }
                TrayIconEvent::Click {
                    button: MouseButton::Middle,
                    button_state: MouseButtonState::Up,
                    ..
                } => {
                    actions.push(TrayAction::TrayClick(TrayClickKind::MiddleClick));
                }
                TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => {
                    if !queued_open_dashboard {
                        queued_open_dashboard = true;
                        actions.push(TrayAction::TrayClick(TrayClickKind::DoubleClick));
                    }
                }
                _ => {}
            }
        }
        actions
    }

    fn map_menu_id(&self, id: &MenuId) -> Option<TrayAction> {
        if *id == self.id_open_dashboard {
            Some(TrayAction::OpenDashboard)
        } else if *id == self.id_capture_region {
            Some(TrayAction::CaptureRegion)
        } else if *id == self.id_capture_region_light {
            Some(TrayAction::CaptureRegionLight)
        } else if *id == self.id_pin_region {
            Some(TrayAction::PinRegion)
        } else if *id == self.id_capture_fullscreen {
            Some(TrayAction::CaptureFullscreen)
        } else if *id == self.id_capture_active_window {
            Some(TrayAction::CaptureActiveWindow)
        } else if *id == self.id_scrolling_capture {
            Some(TrayAction::ScrollingCapture)
        } else if *id == self.id_screen_ruler {
            Some(TrayAction::ScreenRuler)
        } else if *id == self.id_scan_qr {
            Some(TrayAction::ScanQr)
        } else if *id == self.id_open_tools {
            Some(TrayAction::OpenTools)
        } else if *id == self.id_ocr_region {
            Some(TrayAction::OcrRegion)
        } else if *id == self.id_color_picker {
            Some(TrayAction::ColorPicker)
        } else if *id == self.id_upload_file {
            Some(TrayAction::UploadFile)
        } else if *id == self.id_upload_clipboard {
            Some(TrayAction::UploadClipboard)
        } else if *id == self.id_upload_text {
            Some(TrayAction::UploadText)
        } else if *id == self.id_record_video_region {
            Some(TrayAction::RecordVideoRegion)
        } else if *id == self.id_record_video_fullscreen {
            Some(TrayAction::RecordVideoFullscreen)
        } else if *id == self.id_record_gif_region {
            Some(TrayAction::RecordGifRegion)
        } else if *id == self.id_record_audio {
            Some(TrayAction::RecordAudio)
        } else if *id == self.id_stop_recording {
            Some(TrayAction::StopRecording)
        } else if *id == self.id_open_editor {
            Some(TrayAction::OpenEditor)
        } else if *id == self.id_open_folder {
            Some(TrayAction::OpenScreenshotsFolder)
        } else if *id == self.id_open_hotkeys {
            Some(TrayAction::OpenHotkeys)
        } else if *id == self.id_open_settings {
            Some(TrayAction::OpenSettings)
        } else if *id == self.id_open_about {
            Some(TrayAction::OpenAbout)
        } else if *id == self.id_exit {
            Some(TrayAction::Exit)
        } else {
            None
        }
    }
}

impl Drop for TrayController {
    fn drop(&mut self) {
        let _ = self.tray_icon.set_visible(false);
    }
}

fn menu_err(err: tray_icon::menu::Error) -> String {
    format!("Tray menu setup error: {err}")
}

/// Generates RustyShare's original `size`x`size` RGBA Hex-Shutter icon (forged rust hexagon + cyan shutter).
pub fn build_app_icon_rgba(size: u32, recording: bool) -> Vec<u8> {
    let sz = size.max(16) as usize;
    let mut rgba = vec![0u8; sz * sz * 4];
    let scale = 32.0f32 / (sz as f32);
    let half = (sz as f32 - 1.0) * 0.5;

    for y in 0..sz {
        for x in 0..sz {
            let dx = (x as f32 - half) * scale;
            let dy = (y as f32 - half) * scale;
            let ax = dx.abs();
            let ay = dy.abs();
            // Pointy-top regular hexagon distance metric
            let hex_dist = (ax * 0.8660254 + ay * 0.5).max(ay);
            // Inner rotated shutter diamond (L1 norm)
            let diamond_dist = ax + ay;
            let euclid = (dx * dx + dy * dy).sqrt();
            let idx = (y * sz + x) * 4;

            if hex_dist <= 13.6 {
                let (r, g, b) = if hex_dist >= 10.2 {
                    // Forged rust-orange outer hexagon frame
                    (242u8, 100u8, 25u8)
                } else if (diamond_dist - 8.2).abs() <= 1.35 {
                    // Cyber-cyan optical shutter diamond
                    (6, 182, 212)
                } else if euclid <= 3.6 {
                    if recording {
                        (235, 52, 46)
                    } else {
                        (255, 166, 43)
                    }
                } else {
                    (20, 24, 33)
                };

                let alpha = if hex_dist > 12.6 {
                    ((13.6 - hex_dist).clamp(0.0, 1.0) * 255.0) as u8
                } else {
                    255
                };
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = alpha;
            }

            if recording {
                let bdx = x as f32 * scale - 24.5;
                let bdy = y as f32 * scale - 24.5;
                let bdist = (bdx * bdx + bdy * bdy).sqrt();
                if bdist <= 6.0 {
                    if bdist >= 4.6 {
                        rgba[idx] = 255;
                        rgba[idx + 1] = 255;
                        rgba[idx + 2] = 255;
                        rgba[idx + 3] = 255;
                    } else {
                        rgba[idx] = 235;
                        rgba[idx + 1] = 52;
                        rgba[idx + 2] = 46;
                        rgba[idx + 3] = 255;
                    }
                }
            }
        }
    }

    rgba
}

/// Generates RustyShare's original 32x32 tray `Icon`.
pub fn build_tray_icon(recording: bool) -> Result<Icon, String> {
    let rgba = build_app_icon_rgba(32, recording);
    Icon::from_rgba(rgba, 32, 32)
        .map_err(|err| format!("Failed to construct tray icon: {err}"))
}