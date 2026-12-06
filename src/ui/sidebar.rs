use crate::config::{tr, AppSettings};
use crate::history::MediaFilter;
use crate::ui::icons::{paint_sidebar_icon, SidebarIcon};
use crate::ui::theme::{styled_checkbox, with_usage_tip, AppPalette};
use egui::{CornerRadius, RichText, Stroke, Ui, Vec2};

/// Active page inside the RustyShare main dashboard window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DashboardPage {
    Home,
    History(MediaFilter),
    Viewer(String),
    Editor,
    Tools,
    Hotkeys,
    Settings,
}

/// Action emitted by the left navigation sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarEvent {
    CaptureRegion,
    CaptureRegionLight,
    PinRegion,
    CaptureFullscreen,
    CaptureActiveWindow,
    ScrollingCapture,
    ScreenRuler,
    ScanQrRegion,
    OcrRegion,
    ColorPicker,
    UploadFile,
    UploadFolder,
    UploadClipboard,
    UploadText,
    UploadFromUrl,
    OpenUploadQueue,
    RepeatLastRegion,
    RecordVideoRegion,
    RecordVideoFullscreen,
    RecordGifRegion,
    RecordAudio,
    StopRecording,
    OpenImageEditor,
    OpenScreenshotsFolder,
    OpenAbout,
    Navigate(DashboardPage),
    SaveSettings,
}

/// Renders the left sidebar navigation panel with bespoke RustyShare vector icons and rich usage tooltips.
pub fn render_sidebar(
    ui: &mut Ui,
    palette: &AppPalette,
    current_page: &DashboardPage,
    settings: &mut AppSettings,
    is_recording: bool,
    capture_delay_secs: &mut u64,
    has_last_region: bool,
    active_uploads: usize,
) -> Option<SidebarEvent> {
    let mut event: Option<SidebarEvent> = None;
    let mut changed = false;
    let lang = settings.ui_language;

    ui.spacing_mut().item_spacing = Vec2::new(6.0, 1.5);
    ui.add_space(1.0);

    section_label(ui, palette, tr(lang, "section.capture"));
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::CaptureRegion,
        tr(lang, "capture.region"),
        false,
        "Region Snapshot & Live Annotation",
        "Drag any box or click a highlighted window. Draw arrows/blur before saving.",
    ) {
        event = Some(SidebarEvent::CaptureRegion);
    }
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::CaptureRegion,
        "Region (Light / Pin)",
        false,
        "Instant Light Region Capture",
        "Drag a box and save/copy immediately without opening the annotation toolbar (right-click or Tray for Pin Region).",
    ) {
        event = Some(SidebarEvent::CaptureRegionLight);
    }
    if has_last_region
        && sidebar_button(
            ui,
            palette,
            SidebarIcon::RepeatLastRegion,
            "Repeat Last Region",
            false,
            "Repeat Previous Capture Region",
            "Instantly captures the exact rectangle used in your last region snip.",
        )
    {
        event = Some(SidebarEvent::RepeatLastRegion);
    }
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::CaptureFullscreen,
        "Capture Fullscreen",
        false,
        "Capture Entire Virtual Desktop",
        "Hides RustyShare briefly and captures all connected monitors together.",
    ) {
        event = Some(SidebarEvent::CaptureFullscreen);
    }
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::CaptureActiveWindow,
        "Capture Active Window",
        false,
        "Capture Foreground Window",
        "Hides RustyShare and snapshots the currently active desktop window.",
    ) {
        event = Some(SidebarEvent::CaptureActiveWindow);
    }
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::ScrollingCapture,
        "Scrolling Capture",
        false,
        "Auto-Scroll & Stitch Tall Capture",
        "Select a scrollable panel/webpage; RustyShare scrolls and stitches frames (Esc stops early).",
    ) {
        event = Some(SidebarEvent::ScrollingCapture);
    }
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::ScreenRuler,
        "Screen Ruler",
        false,
        "On-Screen Pixel & Angle Ruler",
        "Drag across two points to measure width, height, diagonal px, and degrees; copies result.",
    ) {
        event = Some(SidebarEvent::ScreenRuler);
    }
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::ScanQr,
        "Scan QR Code",
        false,
        "Decode QR Code From Screen",
        "Drag around any on-screen QR code to decode and auto-copy its payload.",
    ) {
        event = Some(SidebarEvent::ScanQrRegion);
    }
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::OcrRegion,
        "OCR Text (Region)",
        false,
        "Extract Editable Text via Windows OCR",
        "Select a region containing text to recognize, edit, and copy words.",
    ) {
        event = Some(SidebarEvent::OcrRegion);
    }
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::ColorPicker,
        "Screen Color Picker",
        false,
        "Sample Screen Pixel Color",
        "Hover any pixel with live loupe zoom; click to copy its #RRGGBB hex code.",
    ) {
        event = Some(SidebarEvent::ColorPicker);
    }

    ui.add_space(6.0);
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), 24.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.add_space(8.0);
            with_usage_tip(
                ui.label(
                    RichText::new("Delay:")
                        .size(12.0)
                        .color(palette.text_secondary),
                ),
                "Capture Start Delay",
                "Select 0s, 3s, or 5s wait time before capturing (useful for menus and tooltips).",
            );
            ui.add_space(4.0);
            for d in [0u64, 3, 5] {
                let active = *capture_delay_secs == d;
                let pill = egui::Button::new(
                    RichText::new(format!("{d}s"))
                        .size(11.5)
                        .color(if active {
                            egui::Color32::WHITE
                        } else {
                            palette.text_primary
                        }),
                )
                .fill(if active {
                    palette.accent
                } else {
                    palette.card_bg
                })
                .stroke(Stroke::new(
                    1.0_f32,
                    if active {
                        palette.accent
                    } else {
                        palette.card_border
                    },
                ))
                .corner_radius(CornerRadius::same(4))
                .min_size(Vec2::new(32.0, 22.0));
                if with_usage_tip(
                    ui.add(pill),
                    &format!("Set Capture Delay to {d}s"),
                    if d == 0 {
                        "Capture opens immediately without waiting."
                    } else {
                        "Waits before freezing screen so you can open dropdowns or hover states."
                    },
                )
                .clicked()
                {
                    *capture_delay_secs = d;
                }
            }
        },
    );

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        changed |= with_usage_tip(
            styled_checkbox(
                ui,
                palette,
                &mut settings.capture_rustyshare_window,
                "Capture RustyShare UI",
            ),
            "Include RustyShare Window in Screenshots",
            "Keep RustyShare visible when capturing so you can take screenshots of RustyShare itself.",
        )
        .changed();
    });

    ui.add_space(2.0);
    section_label(ui, palette, "RECORDING");
    if !is_recording {
        if sidebar_button(
            ui,
            palette,
            SidebarIcon::RecordVideoRegion,
            "Record Video (Region)",
            false,
            "Record Screen Region Video + Audio",
            "Select an area to record MP4/WebM with Desktop audio, Mic, Clicks, Keystrokes & Webcam PiP.",
        ) {
            event = Some(SidebarEvent::RecordVideoRegion);
        }
        if sidebar_button(
            ui,
            palette,
            SidebarIcon::RecordVideoScreen,
            "Record Video (Screen)",
            false,
            "Record Primary Monitor Video + Audio",
            "Starts full primary monitor video recording with configured countdown and HUD.",
        ) {
            event = Some(SidebarEvent::RecordVideoFullscreen);
        }
        if sidebar_button(
            ui,
            palette,
            SidebarIcon::RecordGif,
            "Record GIF (Region)",
            false,
            "Record Looping Animated GIF",
            "Select an area to capture an animated GIF saved straight to History.",
        ) {
            event = Some(SidebarEvent::RecordGifRegion);
        }
        if sidebar_button(
            ui,
            palette,
            SidebarIcon::RecordAudio,
            "Record Audio Only",
            false,
            "Record Desktop & Microphone Audio",
            "Captures system sound and/or mic to WAV or M4A (format in Settings -> Video & Audio).",
        ) {
            event = Some(SidebarEvent::RecordAudio);
        }
    } else {
        let stop_btn = egui::Button::new(
            RichText::new("Stop Recording")
                .color(egui::Color32::WHITE)
                .strong(),
        )
        .fill(palette.danger)
        .min_size(Vec2::new(ui.available_width(), 30.0));
        if with_usage_tip(
            ui.add(stop_btn),
            "Stop Active Recording",
            "Finalize the active video, GIF, or audio recording and open it in History.",
        )
        .clicked()
        {
            event = Some(SidebarEvent::StopRecording);
        }
    }

    ui.add_space(2.0);
    ui.separator();
    ui.add_space(2.0);

    section_label(ui, palette, tr(lang, "section.upload"));
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::Folder,
        tr(lang, "upload.file"),
        false,
        "Upload Any Local File",
        "Pick an image, document, or archive to upload via your configured File/Image destination.",
    ) {
        event = Some(SidebarEvent::UploadFile);
    }
    if sidebar_button(
        ui, palette, SidebarIcon::Folder, "Upload Folder…", false,
        "Share an entire folder as a ZIP archive",
        "Choose a folder to package and send to your file destination.",
    ) {
        event = Some(SidebarEvent::UploadFolder);
    }
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::ImageEditor,
        tr(lang, "upload.clipboard"),
        false,
        "Upload Clipboard Image or Text",
        "Reads an image or text from your clipboard, saves it, and uploads immediately.",
    ) {
        event = Some(SidebarEvent::UploadClipboard);
    }
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::OcrRegion,
        tr(lang, "upload.text"),
        false,
        "Paste & Upload Text Snippet",
        "Opens a quick text box to upload snippets to Pastebin, GitHub Gist, or your Text Uploader.",
    ) {
        event = Some(SidebarEvent::UploadText);
    }
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::CaptureRegion,
        tr(lang, "upload.url"),
        false,
        "Download & Upload From URL",
        "Downloads a remote HTTP/HTTPS file or image and uploads/imports it into RustyShare.",
    ) {
        event = Some(SidebarEvent::UploadFromUrl);
    }
    let queue_label = if active_uploads > 0 {
        format!("{} ({active_uploads})", tr(lang, "upload.queue"))
    } else {
        tr(lang, "upload.queue").to_string()
    };
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::History,
        &queue_label,
        false,
        "Live Upload Queue & Progress",
        "Monitor active, finished, or failed uploads, cancel in-flight transfers, or retry errors.",
    ) {
        event = Some(SidebarEvent::OpenUploadQueue);
    }

    ui.add_space(2.0);
    ui.separator();
    ui.add_space(2.0);

    section_label(ui, palette, tr(lang, "section.library"));
    let is_home = matches!(current_page, DashboardPage::Home);
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::HomeShortcuts,
        "Shortcuts (Home)",
        is_home,
        "Quick Hotkeys Dashboard",
        "View active global keyboard shortcuts and launch actions with one click.",
    ) {
        event = Some(SidebarEvent::Navigate(DashboardPage::Home));
    }
    let is_all = matches!(current_page, DashboardPage::History(MediaFilter::All));
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::History,
        "History",
        is_all,
        "All Capture History",
        "Browse images, GIFs, videos, and audio with search, favorites, tags, batch combine & drag-out.",
    ) {
        event = Some(SidebarEvent::Navigate(DashboardPage::History(
            MediaFilter::All,
        )));
    }
    let is_img = matches!(current_page, DashboardPage::History(MediaFilter::Images));
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::ImageHistory,
        "Image history",
        is_img,
        "Saved Images Only",
        "Filter History to show only PNG and JPEG screenshots.",
    ) {
        event = Some(SidebarEvent::Navigate(DashboardPage::History(
            MediaFilter::Images,
        )));
    }
    let is_gif = matches!(current_page, DashboardPage::History(MediaFilter::Gifs));
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::GifHistory,
        "GIF history",
        is_gif,
        "Saved GIFs Only",
        "Filter History to show only animated GIF recordings and exports.",
    ) {
        event = Some(SidebarEvent::Navigate(DashboardPage::History(
            MediaFilter::Gifs,
        )));
    }
    let is_vid = matches!(current_page, DashboardPage::History(MediaFilter::Videos));
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::VideoHistory,
        "Video history",
        is_vid,
        "Saved Videos Only",
        "Filter History to show recorded MP4/WebM clips (with trim & GIF export).",
    ) {
        event = Some(SidebarEvent::Navigate(DashboardPage::History(
            MediaFilter::Videos,
        )));
    }
    let is_aud = matches!(current_page, DashboardPage::History(MediaFilter::Audio));
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::AudioHistory,
        "Audio history",
        is_aud,
        "Saved Audio Clips Only",
        "Filter History to show WAV and M4A audio-only recordings.",
    ) {
        event = Some(SidebarEvent::Navigate(DashboardPage::History(
            MediaFilter::Audio,
        )));
    }
    let is_editor = matches!(current_page, DashboardPage::Editor);
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::ImageEditor,
        "Image Editor...",
        is_editor,
        "Standalone Image Annotation Editor",
        "Open or paste images to annotate, blur, pixelate, crop, resize, frame, or watermark.",
    ) {
        event = Some(SidebarEvent::OpenImageEditor);
    }
    let is_tools = matches!(current_page, DashboardPage::Tools);
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::Tools,
        tr(lang, "nav.tools"),
        is_tools,
        "ShareX Image & Automation Tools",
        "QR Generator/Scanner, Image Combiner, Grid Splitter & Thumbnails, Effects & Timelapse.",
    ) {
        event = Some(SidebarEvent::Navigate(DashboardPage::Tools));
    }

    ui.add_space(2.0);
    ui.separator();
    ui.add_space(2.0);

    section_label(ui, palette, tr(lang, "section.after_capture"));
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        ui.vertical(|ui| {
            changed |= with_usage_tip(
                styled_checkbox(
                    ui,
                    palette,
                    &mut settings.after_capture.copy_image_to_clipboard,
                    "Copy image to clipboard",
                ),
                "Auto-Copy Snapshot Image",
                "Automatically puts every captured image onto the Windows clipboard for instant pasting.",
            )
            .changed();
            changed |= with_usage_tip(
                styled_checkbox(
                    ui,
                    palette,
                    &mut settings.after_capture.save_image_to_file,
                    "Save image to file",
                ),
                "Auto-Save Snapshot to Disk",
                "Writes captured images to your configured output folder and adds them to History.",
            )
            .changed();
            changed |= with_usage_tip(
                styled_checkbox(
                    ui,
                    palette,
                    &mut settings.after_capture.open_in_editor,
                    "Open in image editor",
                ),
                "Open After Capture in Editor",
                "Automatically opens the Image Editor right after capturing a screenshot.",
            )
            .changed();
            changed |= with_usage_tip(
                styled_checkbox(
                    ui,
                    palette,
                    &mut settings.show_capture_toast,
                    "Show capture notification",
                ),
                "Show Screenshot Notification Popup",
                "Shows a bottom-right preview popup with the captured screenshot; click it to open RustyShare.",
            )
            .changed();
        });
    });
    if changed && event.is_none() {
        event = Some(SidebarEvent::SaveSettings);
    }

    ui.add_space(2.0);
    ui.separator();
    ui.add_space(2.0);

    section_label(ui, palette, tr(lang, "section.config"));
    let is_settings = matches!(current_page, DashboardPage::Settings);
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::Settings,
        tr(lang, "nav.settings"),
        is_settings,
        "Configure RustyShare Settings",
        "Customize output paths, filename tokens, video codecs, webcam PiP, uploaders & MCP.",
    ) {
        event = Some(SidebarEvent::Navigate(DashboardPage::Settings));
    }
    let is_hotkeys = matches!(current_page, DashboardPage::Hotkeys);
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::Hotkeys,
        "Hotkey settings...",
        is_hotkeys,
        "Configure Hotkeys & Task Overrides",
        "Rebind global shortcuts or attach per-hotkey overrides and external CLI scripts.",
    ) {
        event = Some(SidebarEvent::Navigate(DashboardPage::Hotkeys));
    }
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::Folder,
        "Screenshots folder...",
        false,
        "Open Screenshots Output Folder",
        "Opens your configured save directory in Windows File Explorer.",
    ) {
        event = Some(SidebarEvent::OpenScreenshotsFolder);
    }
    if sidebar_button(
        ui,
        palette,
        SidebarIcon::About,
        "About...",
        false,
        "About & Session Logs",
        "Show version info and open/reveal active session diagnostic & crash log files.",
    ) {
        event = Some(SidebarEvent::OpenAbout);
    }

    event
}

fn section_label(ui: &mut Ui, palette: &AppPalette, title: &str) {
    ui.label(
        RichText::new(title)
            .size(10.5)
            .strong()
            .color(palette.text_secondary),
    );
}

#[allow(clippy::too_many_arguments)]
fn sidebar_button(
    ui: &mut Ui,
    palette: &AppPalette,
    icon: SidebarIcon,
    text: &str,
    active: bool,
    tip_summary: &str,
    tip_usage: &str,
) -> bool {
    let w = ui.available_width();
    let (rect, raw_resp) = ui.allocate_exact_size(Vec2::new(w, 22.0), egui::Sense::click());
    let resp = with_usage_tip(raw_resp, tip_summary, tip_usage);
    let fill = if active {
        palette.accent
    } else if resp.hovered() {
        palette.hover_bg
    } else {
        egui::Color32::TRANSPARENT
    };
    let fg = if active {
        egui::Color32::WHITE
    } else {
        palette.text_primary
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(5), fill);
    if active {
        painter.rect_stroke(
            rect,
            CornerRadius::same(5),
            Stroke::new(1.0_f32, palette.accent),
            egui::StrokeKind::Inside,
        );
    } else if resp.hovered() {
        painter.rect_stroke(
            rect,
            CornerRadius::same(5),
            Stroke::new(1.0_f32, palette.card_border),
            egui::StrokeKind::Inside,
        );
    }

    let icon_rect = egui::Rect::from_min_size(
        rect.min + Vec2::new(8.0, 3.0),
        Vec2::new(16.0, 16.0),
    );
    paint_sidebar_icon(painter, icon_rect, icon, fg);
    painter.text(
        egui::Pos2::new(rect.min.x + 32.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        egui::FontId::proportional(13.0),
        fg,
    );

    resp.clicked()
}
