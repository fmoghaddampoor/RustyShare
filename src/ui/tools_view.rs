use crate::capture::{
    copy_text_to_clipboard, enumerate_detailed_windows, save_image_to_file, CaptureRect,
    DetailedWindowInfo,
};
use crate::config::{AppSettings, ImageFormatSetting};
use crate::recording::{convert_video_file, edit_video_advanced, generate_video_contact_sheet};
use crate::tools::{
    apply_dns_preset, apply_effect_preset, apply_effect_stack, batch_convert_images,
    combine_images, compute_file_hashes, create_thumbnail_image, decode_qr_from_image,
    format_color_variants, generate_directory_index,
    generate_qr_image, hsl_to_rgb, list_network_adapters,
    render_code_snippet_image, rgb_to_hsl, split_image_grid, CombineDirection, DnsPreset,
    FileHashReport, ImageEffectLayer, IndexFormat, NamedEffectPreset,
    WatermarkCorner,
};
use crate::ui::theme::{styled_checkbox, with_usage_tip, AppPalette};
use crate::ui::win32_window::{set_window_always_on_top, toggle_window_borderless};
use crate::uploader::{shorten_url_with_credentials, UploadQueueManager, UploadTaskStatus};
use egui::{
    Color32, ColorImage, CornerRadius, Pos2, Rect, RichText, Stroke, TextureHandle, TextureOptions,
    Ui, Vec2,
};
use image::RgbaImage;
use std::path::PathBuf;

/// Sub-tab inside the ShareX-style Tools & Utilities workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolsTab {
    QrCode,
    Combiner,
    Splitter,
    Effects,
    /// Remove a connected background color and export a transparent PNG.
    BackgroundRemover,
    /// Layered raster editing and editable project files.
    PhotoEditor,
    AutoCapture,
    ColorPicker,
    HashCheck,
    DirIndexer,
    MediaTools,
    MediaExtras,
    MouseHighlighter,
    Inspector,
    UrlTools,
    CodeShot,
    FtpClient,
    DnsChanger,
    UploadQueue,
    ClipboardViewer,
    NetworkMonitor,
}

/// Actions emitted by `ToolsViewState` back to `RustyShareApp`.
#[derive(Debug, Clone)]
pub enum ToolsViewEvent {
    ScanQrFromScreen,
    LaunchScreenColorPicker,
    CaptureWindowRect(CaptureRect),
    CopyImage(RgbaImage),
    SaveImageToHistory { image: RgbaImage, name_hint: String },
    PinImage { image: RgbaImage, title: String },
    SaveSettings,
    StartAutoCaptureRegion,
    StartAutoCaptureFullscreen,
    StopAutoCapture,
    UploadFromUrl(String),
    CancelUploadTask(String),
    RetryUploadTask(String),
    ClearUploadQueue,
    CopyText(String),
    Status(String),
}

/// UI state for ShareX Section 2 utilities (QR Code, Combiner, Splitter/Thumbnails, Effects, Auto Capture).
pub struct ToolsViewState {
    pub active_tab: ToolsTab,
    background_remover: super::background_remover::BackgroundRemover,
    photo_editor: super::photo_editor::PhotoEditor,
    clipboard_viewer: super::system_tools::ClipboardViewer,
    network_monitor: super::system_tools::NetworkMonitor,
    media_extras: super::media_extras::MediaExtras,
    mouse_highlighter: Option<super::mouse_highlighter::MouseHighlighter>,
    qr_input: String,
    qr_module_px: u32,
    qr_preview_tex: Option<TextureHandle>,
    qr_preview_img: Option<RgbaImage>,
    last_qr_key: String,
    pub decoded_qr_results: Vec<String>,
    pub decoded_qr_error: Option<String>,
    combine_paths: Vec<PathBuf>,
    combine_vertical: bool,
    combine_spacing: u32,
    split_source: Option<PathBuf>,
    split_rows: u32,
    split_cols: u32,
    thumb_sources: Vec<PathBuf>,
    thumb_max_w: u32,
    thumb_max_h: u32,
    // Effects preset naming & layer defaults
    new_preset_name: String,
    new_watermark_text: String,
    // Color Picker dialog
    picker_rgb: [u8; 3],
    picker_history: Vec<[u8; 3]>,
    // Hash Checker
    hash_target: Option<PathBuf>,
    hash_report: Option<FileHashReport>,
    hash_compare: String,
    // Directory Indexer
    index_dir: Option<PathBuf>,
    index_depth: usize,
    index_hidden: bool,
    index_format: IndexFormat,
    index_output: String,
    // Media Tools (Batch Image Converter + Video Thumbnailer + Video Converter)
    batch_img_inputs: Vec<PathBuf>,
    batch_img_fmt_idx: usize,
    batch_img_max_w: u32,
    vid_tool_source: Option<PathBuf>,
    vid_sheet_cols: u32,
    vid_sheet_rows: u32,
    vid_conv_width: u32,
    vid_conv_fps: u32,
    vid_conv_bitrate: u32,
    // Window Inspector & Monitor Test
    inspected_windows: Vec<DetailedWindowInfo>,
    monitor_test_color_idx: Option<usize>,
    // ShareX URL Tools, Code Snapshot, FTP Browser, DNS Changer, Advanced Video Edit
    url_upload_input: String,
    url_shorten_input: String,
    url_shorten_result: String,
    code_input: String,
    code_title: String,
    code_dark_theme: bool,
    code_preview_tex: Option<TextureHandle>,
    code_preview_img: Option<RgbaImage>,
    ftp_browser: super::ftp_browser::FtpBrowser,
    browse_s3: bool,
    s3_browser: super::s3_browser::S3Browser,
    net_adapters: Vec<String>,
    selected_adapter: String,
    dns_status: String,
    vid_adv_audio: Option<PathBuf>,
    vid_adv_trim_start: f32,
    vid_adv_trim_end: f32,
    vid_adv_speed: f32,
    vid_adv_mute: bool,
}

impl Default for ToolsViewState {
    fn default() -> Self {
        Self::new()
    }
}

impl ToolsViewState {
    pub(crate) fn edit_capture(&mut self, image: RgbaImage, name: String) {
        self.photo_editor.open_capture(image, name);
        self.active_tab = ToolsTab::PhotoEditor;
    }

    /// Creates default state for all utility tabs.
    pub fn new() -> Self {
        Self {
            clipboard_viewer: Default::default(),
            network_monitor: Default::default(),
            media_extras: Default::default(),
            mouse_highlighter: None,
            active_tab: ToolsTab::QrCode,
            background_remover: Default::default(),
            photo_editor: Default::default(),
            qr_input: "https://github.com/fmoghaddampoor/RustyShare".to_string(),
            qr_module_px: 8,
            qr_preview_tex: None,
            qr_preview_img: None,
            last_qr_key: String::new(),
            decoded_qr_results: Vec::new(),
            decoded_qr_error: None,
            combine_paths: Vec::new(),
            combine_vertical: true,
            combine_spacing: 8,
            split_source: None,
            split_rows: 2,
            split_cols: 2,
            thumb_sources: Vec::new(),
            thumb_max_w: 480,
            thumb_max_h: 300,
            new_preset_name: "My Effect Preset".to_string(),
            new_watermark_text: "RustyShare".to_string(),
            picker_rgb: [47, 124, 246],
            picker_history: vec![[47, 124, 246], [235, 64, 52], [48, 164, 108], [250, 204, 21]],
            hash_target: None,
            hash_report: None,
            hash_compare: String::new(),
            index_dir: None,
            index_depth: 3,
            index_hidden: false,
            index_format: IndexFormat::Markdown,
            index_output: String::new(),
            batch_img_inputs: Vec::new(),
            batch_img_fmt_idx: 2,
            batch_img_max_w: 0,
            vid_tool_source: None,
            vid_sheet_cols: 4,
            vid_sheet_rows: 3,
            vid_conv_width: 0,
            vid_conv_fps: 30,
            vid_conv_bitrate: 4000,
            inspected_windows: Vec::new(),
            monitor_test_color_idx: None,
            url_upload_input: String::new(),
            url_shorten_input: String::new(),
            url_shorten_result: String::new(),
            code_input: "fn main() {\n    println!(\"Hello, RustyShare!\");\n}".to_string(),
            code_title: "main.rs".to_string(),
            code_dark_theme: true,
            code_preview_tex: None,
            code_preview_img: None,
            ftp_browser: super::ftp_browser::FtpBrowser::default(),
            browse_s3: false,
            s3_browser: Default::default(),
            net_adapters: Vec::new(),
            selected_adapter: String::new(),
            dns_status: String::new(),
            vid_adv_audio: None,
            vid_adv_trim_start: 0.0,
            vid_adv_trim_end: 0.0,
            vid_adv_speed: 1.0,
            vid_adv_mute: false,
        }
    }

    /// Sets the active Color Picker RGB color and records it in palette history.
    pub fn set_picked_hex(&mut self, hex: &str) {
        let clean = hex.trim().trim_start_matches('#');
        if clean.len() == 6 {
            if let (Ok(r), Ok(g), Ok(b)) = (
                u8::from_str_radix(&clean[0..2], 16),
                u8::from_str_radix(&clean[2..4], 16),
                u8::from_str_radix(&clean[4..6], 16),
            ) {
                self.picker_rgb = [r, g, b];
                if !self.picker_history.contains(&self.picker_rgb) {
                    self.picker_history.insert(0, self.picker_rgb);
                    self.picker_history.truncate(12);
                }
            }
        }
    }

    /// Updates QR code generator input text and switches to the QR tab.
    pub fn show_qr_for_text(&mut self, text: impl Into<String>) {
        self.qr_input = text.into();
        self.active_tab = ToolsTab::QrCode;
    }

    /// Populates decoded QR strings from an external screen/history scan.
    pub fn set_decoded_qr(&mut self, payloads: Vec<String>) {
        self.active_tab = ToolsTab::QrCode;
        self.decoded_qr_results = payloads;
        self.decoded_qr_error = None;
    }

    /// Records a QR scan failure message to display cleanly in the QR tab.
    pub fn set_decoded_qr_error(&mut self, err: String) {
        self.active_tab = ToolsTab::QrCode;
        self.decoded_qr_results.clear();
        self.decoded_qr_error = Some(err);
    }

    /// Renders the ShareX Tools & Utilities dashboard page.
    pub fn render(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        palette: &AppPalette,
        settings: &mut AppSettings,
        auto_capture_active: bool,
        auto_capture_count: u32,
        upload_queue: &UploadQueueManager,
    ) -> Option<ToolsViewEvent> {
        let mut event: Option<ToolsViewEvent> = None;

        ui.label(
            RichText::new("Tools & Image Utilities")
                .size(20.0)
                .strong()
                .color(palette.text_primary),
        );
        ui.add_space(6.0);

        ui.horizontal_wrapped(|ui| {
            tab_btn(
                ui,
                palette,
                &mut self.active_tab,
                ToolsTab::QrCode,
                "QR Code",
                "QR Code Generator & Scanner",
                "Generate QR codes from text/URLs or decode QR codes from screen or image files.",
            );
            tab_btn(
                ui,
                palette,
                &mut self.active_tab,
                ToolsTab::Combiner,
                "Image Combiner",
                "Image Combiner",
                "Stitch multiple screenshots vertically or horizontally with configurable spacing.",
            );
            tab_btn(
                ui,
                palette,
                &mut self.active_tab,
                ToolsTab::Splitter,
                "Splitter & Thumbnails",
                "Image Splitter & Batch Thumbnailer",
                "Slice an image into a grid of tiles or batch-resize multiple images into thumbnails.",
            );
            tab_btn(
                ui,
                palette,
                &mut self.active_tab,
                ToolsTab::Effects,
                "Image Effects",
                "Stackable Image Effects Engine",
                "Configure borders, shadows, watermarks, color adjustments, torn edges, and .sxie presets.",
            );
            tab_btn(
                ui,
                palette,
                &mut self.active_tab,
                ToolsTab::AutoCapture,
                if auto_capture_active {
                    "Auto Capture (Running)"
                } else {
                    "Auto Capture"
                },
                "Auto Capture (Timelapse)",
                "Repeatedly capture a screen region or full monitor on a timed interval.",
            );
            tab_btn(ui, palette, &mut self.active_tab, ToolsTab::BackgroundRemover,
                "Background Remover", "Remove an image background",
                "Sample a connected background color and export a transparent PNG.");
            tab_btn(ui, palette, &mut self.active_tab, ToolsTab::PhotoEditor,
                "Photo Editor", "Edit images in layers",
                "Arrange image layers, apply masks, and save a project or export a PNG.");
            tab_btn(
                ui,
                palette,
                &mut self.active_tab,
                ToolsTab::ColorPicker,
                "Color Picker",
                "ShareX Color Picker Dialog",
                "Inspect and convert RGB, Hex, HSL, HSV, CMYK, and Decimal colors.",
            );
            tab_btn(
                ui,
                palette,
                &mut self.active_tab,
                ToolsTab::HashCheck,
                "Hash Checker",
                "File Hash Calculator & Verifier",
                "Compute CRC32, MD5, SHA-1, SHA-256, and SHA-512 checksums for any file.",
            );
            tab_btn(
                ui,
                palette,
                &mut self.active_tab,
                ToolsTab::DirIndexer,
                "Directory Indexer",
                "Folder Tree Index Generator",
                "Export clean HTML, Markdown, or text trees for any folder.",
            );
            tab_btn(
                ui,
                palette,
                &mut self.active_tab,
                ToolsTab::MediaTools,
                "Media & Video Tools",
                "Batch Image Converter, Video Thumbnailer & Converter",
                "Batch convert images to WebP/PNG/JPG, generate video contact sheets, or re-encode videos.",
            );
            tab_btn(
                ui,
                palette,
                &mut self.active_tab,
                ToolsTab::Inspector,
                "Window & Monitor",
                "Window Inspector & Monitor Test",
                "Inspect window bounds/PIDs, toggle Borderless/TopMost, or run a dead-pixel Monitor Test.",
            );
            tab_btn(
                ui,
                palette,
                &mut self.active_tab,
                ToolsTab::UrlTools,
                "URL Tools",
                "Upload From URL & URL Shortener",
                "Download and upload files directly from any web URL or shorten URLs.",
            );
            tab_btn(
                ui,
                palette,
                &mut self.active_tab,
                ToolsTab::CodeShot,
                "Code Snapshot",
                "Code Snippet Image Generator",
                "Render syntax-styled code cards ready to copy or upload.",
            );
            tab_btn(
                ui,
                palette,
                &mut self.active_tab,
                ToolsTab::FtpClient,
                "Remote Storage",
                "Browse, Download & Delete Remote Files",
                "Browse FTP, FTPS, SFTP, and S3-compatible storage.",
            );
            tab_btn(
                ui,
                palette,
                &mut self.active_tab,
                ToolsTab::DnsChanger,
                "DNS Changer",
                "Quick DNS Preset Switcher",
                "Switch adapter DNS between DHCP, Cloudflare 1.1.1.1, Google 8.8.8.8, and Quad9.",
            );
            tab_btn(ui, palette, &mut self.active_tab, ToolsTab::ClipboardViewer,
                "Clipboard Viewer", "Inspect clipboard content", "Read text, files, or images from the clipboard.");
            tab_btn(ui, palette, &mut self.active_tab, ToolsTab::NetworkMonitor,
                "Network Monitor", "Monitor TCP connectivity", "Check connection latency to a host and port.");
            tab_btn(ui, palette, &mut self.active_tab, ToolsTab::MediaExtras,
                "Media Utilities", "Compare, convert, animate, and inspect images", "Open image comparison, ICO export, beautifier, GIF maker, metadata or AI analysis.");
            tab_btn(ui, palette, &mut self.active_tab, ToolsTab::MouseHighlighter,
                "Mouse Highlighter", "Highlight the pointer across the desktop", "Start the overlay before a demonstration and return here to turn it off.");
            let q_cnt = upload_queue.active_count();
            let q_lbl = if q_cnt > 0 {
                format!("Upload Queue ({q_cnt})")
            } else {
                "Upload Queue".to_string()
            };
            tab_btn(
                ui,
                palette,
                &mut self.active_tab,
                ToolsTab::UploadQueue,
                &q_lbl,
                "Live Upload Queue",
                "View upload progress bars, cancel in-flight uploads, retry failures, or clear finished items.",
            );
        });
        ui.add_space(10.0);
        if self.active_tab != ToolsTab::NetworkMonitor {
            self.network_monitor.stop();
        }

        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(Stroke::new(1.0_f32, palette.card_border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.spacing_mut().interact_size.y = 26.0;
                egui::ScrollArea::vertical().show(ui, |ui| match self.active_tab {
                    ToolsTab::QrCode => {
                        event = self.render_qr_tab(ui, ctx, palette);
                    }
                    ToolsTab::Combiner => {
                        event = self.render_combiner_tab(ui, palette);
                    }
                    ToolsTab::Splitter => {
                        event = self.render_splitter_tab(ui, palette);
                    }
                    ToolsTab::Effects => {
                        event = self.render_effects_tab(ui, palette, settings);
                    }
                    ToolsTab::BackgroundRemover => self.background_remover.render(ui),
                    ToolsTab::PhotoEditor => self.photo_editor.render(ui),
                    ToolsTab::AutoCapture => {
                        event = self.render_auto_capture_tab(
                            ui,
                            palette,
                            settings,
                            auto_capture_active,
                            auto_capture_count,
                        );
                    }
                    ToolsTab::ColorPicker => {
                        event = self.render_color_picker_tab(ui, palette);
                    }
                    ToolsTab::HashCheck => {
                        event = self.render_hash_check_tab(ui, palette);
                    }
                    ToolsTab::DirIndexer => {
                        event = self.render_dir_indexer_tab(ui, palette);
                    }
                    ToolsTab::MediaTools => {
                        event = self.render_media_tools_tab(ui, palette, settings);
                    }
                    ToolsTab::MediaExtras => self.media_extras.render(ui, &settings.video.ffmpeg_custom_path),
                    ToolsTab::MouseHighlighter => {
                        if let Some(err) = self.mouse_highlighter.as_ref().and_then(|overlay| overlay.error()) {
                            event = Some(ToolsViewEvent::Status(err));
                            self.mouse_highlighter = None;
                        }
                        let enabled = self.mouse_highlighter.is_some();
                        if with_usage_tip(
                            ui.button(if enabled { "Stop highlighter" } else { "Start highlighter" }),
                            "Toggle the desktop pointer highlight",
                            "A click-through ring follows the pointer across monitors. Return here to stop it.",
                        ).clicked() {
                            self.mouse_highlighter = if enabled { None } else {
                                match super::mouse_highlighter::MouseHighlighter::start() {
                                    Ok(overlay) => {
                                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                                        Some(overlay)
                                    }
                                    Err(err) => { event = Some(ToolsViewEvent::Status(err.to_string())); None }
                                }
                            };
                        }
                    }
                    ToolsTab::Inspector => {
                        event = self.render_inspector_tab(ui, ctx, palette);
                    }
                    ToolsTab::UrlTools => {
                        event = self.render_url_tools_tab(ui, palette, settings);
                    }
                    ToolsTab::CodeShot => {
                        event = self.render_code_shot_tab(ui, ctx, palette);
                    }
                    ToolsTab::FtpClient => {
                        event = self.render_ftp_client_tab(ui, settings);
                    }
                    ToolsTab::DnsChanger => {
                        event = self.render_dns_changer_tab(ui, palette);
                    }
                    ToolsTab::UploadQueue => {
                        event = self.render_upload_queue_tab(ui, palette, upload_queue);
                    }
                    ToolsTab::ClipboardViewer => self.clipboard_viewer.render(ui),
                    ToolsTab::NetworkMonitor => self.network_monitor.render(ui),
                });
            });

        event
    }

    fn render_qr_tab(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        palette: &AppPalette,
    ) -> Option<ToolsViewEvent> {
        let mut event: Option<ToolsViewEvent> = None;

        ui.label(RichText::new("QR Code Generator").strong().color(palette.text_primary));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Content:");
            with_usage_tip(
                ui.add(
                    egui::TextEdit::multiline(&mut self.qr_input)
                        .desired_rows(2)
                        .desired_width(420.0),
                ),
                "QR Code content text or URL",
                "Type any URL, Wi-Fi string, or text to update the QR code preview live.",
            );
        });
        ui.horizontal(|ui| {
            with_usage_tip(
                ui.add(egui::Slider::new(&mut self.qr_module_px, 4..=16).text("Module Size (px)")),
                "QR pixel scale",
                "Drag to adjust pixels per QR square (4–16 px) to control output image size.",
            );
            if with_usage_tip(
                ui.add(
                    egui::Button::new(RichText::new("Scan QR from Screen").color(Color32::WHITE))
                        .fill(palette.accent),
                ),
                "Scan a QR code on screen",
                "Click, then drag a rectangle over any visible QR code to decode its text.",
            )
            .clicked()
            {
                event = Some(ToolsViewEvent::ScanQrFromScreen);
            }
            if with_usage_tip(
                ui.button("Scan QR from Image..."),
                "Decode QR from saved image",
                "Click to choose a PNG/JPG/BMP/GIF file and extract embedded QR payloads.",
            )
            .clicked()
            {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Images", &["png", "jpg", "jpeg", "bmp", "gif"])
                    .pick_file()
                {
                    match image::open(&path) {
                        Ok(img) => match decode_qr_from_image(&img.to_rgba8()) {
                            Ok(payloads) => {
                                self.decoded_qr_results = payloads;
                                self.decoded_qr_error = None;
                            }
                            Err(err) => {
                                self.decoded_qr_results.clear();
                                self.decoded_qr_error = Some(err);
                            }
                        },
                        Err(err) => {
                            self.decoded_qr_error = Some(format!("Failed to load image: {err}"));
                        }
                    }
                }
            }
        });

        let qr_key = format!("{}::{}", self.qr_input, self.qr_module_px);
        if qr_key != self.last_qr_key {
            self.last_qr_key = qr_key;
            if let Ok(img) = generate_qr_image(&self.qr_input, self.qr_module_px) {
                let cimg = ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    img.as_raw(),
                );
                self.qr_preview_tex =
                    Some(ctx.load_texture("tools_qr_preview", cimg, TextureOptions::NEAREST));
                self.qr_preview_img = Some(img);
            } else {
                self.qr_preview_tex = None;
                self.qr_preview_img = None;
            }
        }

        if let (Some(tex), Some(img)) = (&self.qr_preview_tex, &self.qr_preview_img) {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let sz = (tex.size_vec2().x).clamp(160.0, 260.0);
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(sz), egui::Sense::hover());
                ui.painter().image(
                    tex.id(),
                    rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                ui.vertical(|ui| {
                    if with_usage_tip(
                        ui.button("Copy QR Image"),
                        "Copy QR PNG to clipboard",
                        "Click to copy the generated QR code image for pasting into apps or docs.",
                    )
                    .clicked()
                    {
                        event = Some(ToolsViewEvent::CopyImage(img.clone()));
                    }
                    if with_usage_tip(
                        ui.button("Save QR to History"),
                        "Save QR PNG into History",
                        "Click to save the generated QR code to disk and index it in History.",
                    )
                    .clicked()
                    {
                        event = Some(ToolsViewEvent::SaveImageToHistory {
                            image: img.clone(),
                            name_hint: "QRCode".to_string(),
                        });
                    }
                    if with_usage_tip(
                        ui.button("Pin QR to Screen"),
                        "Pin QR code always-on-top",
                        "Click to float this QR code on screen for scanning with your phone.",
                    )
                    .clicked()
                    {
                        event = Some(ToolsViewEvent::PinImage {
                            image: img.clone(),
                            title: "QR Code".to_string(),
                        });
                    }
                });
            });
        }

        if !self.decoded_qr_results.is_empty() || self.decoded_qr_error.is_some() {
            ui.add_space(12.0);
            ui.separator();
            ui.add_space(6.0);
            ui.label(RichText::new("Decoded QR Result").strong().color(palette.text_primary));
            if let Some(ref err) = self.decoded_qr_error {
                ui.colored_label(palette.warning, err);
            }
            for (idx, item) in self.decoded_qr_results.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("#{}:", idx + 1)).strong());
                    ui.label(RichText::new(item).monospace().color(palette.text_primary));
                    if with_usage_tip(
                        ui.button("Copy"),
                        "Copy decoded QR text",
                        "Click to copy this extracted QR string or URL to your clipboard.",
                    )
                    .clicked()
                    {
                        let _ = copy_text_to_clipboard(item);
                        event = Some(ToolsViewEvent::Status("Copied decoded QR text".to_string()));
                    }
                });
            }
        }

        event
    }

    fn render_combiner_tab(
        &mut self,
        ui: &mut Ui,
        palette: &AppPalette,
    ) -> Option<ToolsViewEvent> {
        let mut event: Option<ToolsViewEvent> = None;
        ui.label(RichText::new("Image Combiner").strong().color(palette.text_primary));
        ui.label(
            RichText::new("Stitch multiple screenshots horizontally or vertically (also available via History multi-select).")
                .color(palette.text_secondary),
        );
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            if with_usage_tip(
                ui.button("Add Images..."),
                "Add images to combine queue",
                "Click to select multiple PNG/JPG/BMP/WebP files to stitch together.",
            )
            .clicked()
            {
                if let Some(files) = rfd::FileDialog::new()
                    .add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp"])
                    .pick_files()
                {
                    self.combine_paths.extend(files);
                }
            }
            if !self.combine_paths.is_empty()
                && with_usage_tip(
                    ui.button("Clear List"),
                    "Clear combine queue",
                    "Click to remove all queued images from this list.",
                )
                .clicked()
            {
                self.combine_paths.clear();
            }
            ui.separator();
            with_usage_tip(
                ui.selectable_value(&mut self.combine_vertical, true, "Vertical Stack"),
                "Stack top-to-bottom",
                "Click to arrange queued images vertically in one tall image.",
            );
            with_usage_tip(
                ui.selectable_value(&mut self.combine_vertical, false, "Horizontal Row"),
                "Arrange side-by-side",
                "Click to place queued images left-to-right in one wide image.",
            );
            with_usage_tip(
                ui.add(egui::Slider::new(&mut self.combine_spacing, 0..=48).text("Gap (px)")),
                "Spacing between combined images",
                "Drag to add 0–48 px padding between adjacent stitched images.",
            );
        });
        ui.add_space(6.0);

        let mut swap_req: Option<(usize, usize)> = None;
        let mut remove_idx: Option<usize> = None;
        for (idx, p) in self.combine_paths.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(format!("{}. {}", idx + 1, p.display()));
                if idx > 0
                    && with_usage_tip(
                        ui.small_button("↑"),
                        "Move image earlier",
                        "Click to swap this image up in the stitch order.",
                    )
                    .clicked()
                {
                    swap_req = Some((idx, idx - 1));
                }
                if idx + 1 < self.combine_paths.len()
                    && with_usage_tip(
                        ui.small_button("↓"),
                        "Move image later",
                        "Click to swap this image down in the stitch order.",
                    )
                    .clicked()
                {
                    swap_req = Some((idx, idx + 1));
                }
                if with_usage_tip(
                    ui.small_button("×"),
                    "Remove image from queue",
                    "Click to exclude this file from combining.",
                )
                .clicked()
                {
                    remove_idx = Some(idx);
                }
            });
        }
        if let Some((a, b)) = swap_req {
            self.combine_paths.swap(a, b);
        }
        if let Some(i) = remove_idx {
            self.combine_paths.remove(i);
        }

        if !self.combine_paths.is_empty() {
            ui.add_space(8.0);
            if with_usage_tip(
                ui.add(
                    egui::Button::new(RichText::new("Combine & Save to History").color(Color32::WHITE))
                        .fill(palette.accent),
                ),
                "Stitch and save combined PNG",
                "Click to merge the queued images in order and add the result to History.",
            )
            .clicked()
            {
                let mut imgs = Vec::new();
                for p in &self.combine_paths {
                    if let Ok(dyn_img) = image::open(p) {
                        imgs.push(dyn_img.to_rgba8());
                    }
                }
                let dir = if self.combine_vertical {
                    CombineDirection::Vertical
                } else {
                    CombineDirection::Horizontal
                };
                match combine_images(&imgs, dir, self.combine_spacing, [24, 26, 32, 255]) {
                    Ok(combined) => {
                        event = Some(ToolsViewEvent::SaveImageToHistory {
                            image: combined,
                            name_hint: "Combined".to_string(),
                        });
                    }
                    Err(err) => {
                        event = Some(ToolsViewEvent::Status(err));
                    }
                }
            }
        }

        event
    }

    fn render_splitter_tab(
        &mut self,
        ui: &mut Ui,
        palette: &AppPalette,
    ) -> Option<ToolsViewEvent> {
        let mut event: Option<ToolsViewEvent> = None;

        ui.label(RichText::new("Image Splitter").strong().color(palette.text_primary));
        ui.horizontal(|ui| {
            if with_usage_tip(
                ui.button("Choose Image..."),
                "Pick source image to split",
                "Click to browse for an image file to slice into a grid of tiles.",
            )
            .clicked()
            {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp"])
                    .pick_file()
                {
                    self.split_source = Some(p);
                }
            }
            if let Some(ref p) = self.split_source {
                ui.label(p.display().to_string());
            }
        });
        ui.horizontal(|ui| {
            with_usage_tip(
                ui.add(egui::Slider::new(&mut self.split_rows, 1..=8).text("Rows")),
                "Grid row count",
                "Drag between 1 and 8 horizontal rows to split the source image into.",
            );
            with_usage_tip(
                ui.add(egui::Slider::new(&mut self.split_cols, 1..=8).text("Cols")),
                "Grid column count",
                "Drag between 1 and 8 vertical columns to split the source image into.",
            );
            if let Some(ref src_path) = self.split_source {
                if with_usage_tip(
                    ui.button("Split into Folder..."),
                    "Slice image into PNG tiles",
                    "Click to choose an output folder and write all numbered tile PNGs.",
                )
                .clicked()
                {
                    if let Some(out_dir) = rfd::FileDialog::new().pick_folder() {
                        match image::open(src_path) {
                            Ok(img) => {
                                let tiles =
                                    split_image_grid(&img.to_rgba8(), self.split_rows, self.split_cols);
                                let stem = src_path
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("tile");
                                for (i, tile) in tiles.iter().enumerate() {
                                    let dest = out_dir.join(format!("{stem}_{:02}.png", i + 1));
                                    let _ = save_image_to_file(
                                        tile,
                                        &dest,
                                        crate::config::ImageFormatSetting::Png,
                                    );
                                }
                                event = Some(ToolsViewEvent::Status(format!(
                                    "Saved {} tiles to {}",
                                    tiles.len(),
                                    out_dir.display()
                                )));
                            }
                            Err(err) => {
                                event = Some(ToolsViewEvent::Status(format!(
                                    "Split failed: {err}"
                                )));
                            }
                        }
                    }
                }
            }
        });

        ui.add_space(12.0);
        ui.separator();
        ui.add_space(8.0);
        ui.label(RichText::new("Batch Thumbnailer").strong().color(palette.text_primary));
        ui.horizontal(|ui| {
            if with_usage_tip(
                ui.button("Select Images..."),
                "Select images for batch resizing",
                "Click to choose one or more image files to resize into thumbnails.",
            )
            .clicked()
            {
                if let Some(files) = rfd::FileDialog::new()
                    .add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp"])
                    .pick_files()
                {
                    self.thumb_sources = files;
                }
            }
            ui.label(format!("{} selected", self.thumb_sources.len()));
        });
        ui.horizontal(|ui| {
            with_usage_tip(
                ui.add(egui::Slider::new(&mut self.thumb_max_w, 64..=1920).text("Max W")),
                "Maximum thumbnail width (px)",
                "Drag to cap width while preserving aspect ratio (64–1920 px).",
            );
            with_usage_tip(
                ui.add(egui::Slider::new(&mut self.thumb_max_h, 64..=1080).text("Max H")),
                "Maximum thumbnail height (px)",
                "Drag to cap height while preserving aspect ratio (64–1080 px).",
            );
            if !self.thumb_sources.is_empty()
                && with_usage_tip(
                    ui.button("Export Thumbnails..."),
                    "Resize and export *_thumb.png files",
                    "Click to choose an output directory and generate all resized thumbnails.",
                )
                .clicked()
            {
                if let Some(out_dir) = rfd::FileDialog::new().pick_folder() {
                    let mut saved = 0usize;
                    for src in &self.thumb_sources {
                        if let Ok(img) = image::open(src) {
                            let th = create_thumbnail_image(
                                &img.to_rgba8(),
                                self.thumb_max_w,
                                self.thumb_max_h,
                            );
                            let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("img");
                            let dest = out_dir.join(format!("{stem}_thumb.png"));
                            if save_image_to_file(
                                &th,
                                &dest,
                                crate::config::ImageFormatSetting::Png,
                            )
                            .is_ok()
                            {
                                saved += 1;
                            }
                        }
                    }
                    event = Some(ToolsViewEvent::Status(format!(
                        "Exported {saved} thumbnails to {}",
                        out_dir.display()
                    )));
                }
            }
        });

        event
    }

    fn render_effects_tab(
        &mut self,
        ui: &mut Ui,
        palette: &AppPalette,
        settings: &mut AppSettings,
    ) -> Option<ToolsViewEvent> {
        let mut event: Option<ToolsViewEvent> = None;
        let p = &mut settings.image_effect_preset;
        let mut changed = false;

        ui.label(RichText::new("Post-Capture Image Effects Preset").strong().color(palette.text_primary));
        changed |= with_usage_tip(
            styled_checkbox(
                ui,
                palette,
                &mut p.enabled,
                "Auto-apply preset (border, rounded corners, padding, shadow, max-width) to new captures",
            ),
            "Enable automatic post-capture styling",
            "Check to apply the canvas border, radius, shadow, and resize settings to every new screenshot.",
        )
        .changed();
        ui.add_space(6.0);
        changed |= with_usage_tip(
            ui.add(egui::Slider::new(&mut p.padding_px, 0..=80).text("Outer Padding (px)")),
            "Outer canvas margin",
            "Drag to add 0–80 px transparent/canvas padding around the screenshot.",
        )
        .changed();
        changed |= with_usage_tip(
            ui.add(egui::Slider::new(&mut p.border_px, 0..=16).text("Border Width (px)")),
            "Frame border thickness",
            "Drag to draw a 0–16 px solid border frame around the image.",
        )
        .changed();
        changed |= with_usage_tip(
            ui.add(egui::Slider::new(&mut p.corner_radius_px, 0..=36).text("Rounded Corners (px)")),
            "Corner rounding radius",
            "Drag to round the screenshot corners (0 = sharp, up to 36 px).",
        )
        .changed();
        changed |= with_usage_tip(
            ui.add(egui::Slider::new(&mut p.shadow_px, 0..=32).text("Drop Shadow (px)")),
            "Soft drop shadow size",
            "Drag to add a soft outer drop shadow (requires outer padding or auto-expands canvas).",
        )
        .changed();
        changed |= with_usage_tip(
            ui.add(egui::Slider::new(&mut p.max_width, 0..=3840).text("Max Width (0 = original)")),
            "Maximum output width clamp",
            "Set above 0 to automatically downscale wider screenshots to this width.",
        )
        .changed();
        ui.horizontal(|ui| {
            ui.label("Border Color:");
            if with_usage_tip(
                ui.color_edit_button_srgba_unmultiplied(&mut p.border_color),
                "Pick preset border color",
                "Click to choose RGBA border tint and opacity.",
            )
            .changed()
            {
                changed = true;
            }
        });

        ui.add_space(8.0);
        if with_usage_tip(
            ui.button("Apply Stack to Image File..."),
            "Apply base + stackable layers to an existing image",
            "Click to pick any image on disk, apply the preset & effect stack, and save to History.",
        )
        .clicked()
        {
            if let Some(src) = rfd::FileDialog::new()
                .add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp"])
                .pick_file()
            {
                match image::open(&src) {
                    Ok(img) => {
                        let styled = apply_effect_stack(&img.to_rgba8(), p, &settings.effect_layers);
                        event = Some(ToolsViewEvent::SaveImageToHistory {
                            image: styled,
                            name_hint: "Effect".to_string(),
                        });
                    }
                    Err(err) => {
                        event = Some(ToolsViewEvent::Status(format!("Effect failed: {err}")));
                    }
                }
            }
        }

        ui.add_space(12.0);
        ui.separator();
        ui.add_space(6.0);
        ui.label(
            RichText::new("Stackable Effect Pipeline (Applied Before Frame/Shadow)")
                .strong()
                .color(palette.text_primary),
        );
        ui.horizontal_wrapped(|ui| {
            if with_usage_tip(
                ui.button("+ Brightness/Contrast"),
                "Adjust lightness and the difference between light and dark pixels.",
                "Click to add the effect to the stack, then adjust its settings below.",
            )
            .clicked() {
                settings.effect_layers.push(ImageEffectLayer::BrightnessContrast {
                    brightness: 8,
                    contrast: 12.0,
                });
                changed = true;
            }
            if with_usage_tip(
                ui.button("+ Grayscale"),
                "Convert colors to shades of gray according to their brightness.",
                "Click to add the effect to the stack, then adjust its settings below.",
            )
            .clicked() {
                settings.effect_layers.push(ImageEffectLayer::Grayscale);
                changed = true;
            }
            if with_usage_tip(
                ui.button("+ Sepia"),
                "Apply a warm brown tint.",
                "Click to add the effect to the stack, then adjust its settings below.",
            )
            .clicked() {
                settings.effect_layers.push(ImageEffectLayer::Sepia);
                changed = true;
            }
            if with_usage_tip(
                ui.button("+ Invert"),
                "Replace each color with its opposite.",
                "Click to add the effect to the stack, then adjust its settings below.",
            )
            .clicked() {
                settings.effect_layers.push(ImageEffectLayer::Invert);
                changed = true;
            }
            if with_usage_tip(
                ui.button("+ Sharpen"),
                "Make edges and fine details more distinct.",
                "Click to add the effect to the stack, then adjust its settings below.",
            )
            .clicked() {
                settings.effect_layers.push(ImageEffectLayer::Sharpen { amount: 0.8 });
                changed = true;
            }
            if with_usage_tip(
                ui.button("+ Blur"),
                "Soften details in the image.",
                "Click to add the effect to the stack, then adjust its settings below.",
            )
            .clicked() {
                settings.effect_layers.push(ImageEffectLayer::Blur { sigma: 2.5 });
                changed = true;
            }
            if with_usage_tip(
                ui.button("+ Torn Edges"),
                "Give the image a rough, torn-paper border.",
                "Click to add the effect to the stack, then adjust its settings below.",
            )
            .clicked() {
                settings.effect_layers.push(ImageEffectLayer::TornEdges {
                    depth: 8,
                    wavelength: 20,
                });
                changed = true;
            }
            if with_usage_tip(
                ui.button("+ Reflection"),
                "Add a faded mirror image below the original.",
                "Click to add the effect to the stack, then adjust its settings below.",
            )
            .clicked() {
                settings.effect_layers.push(ImageEffectLayer::Reflection {
                    height_pct: 25,
                    opacity: 0.45,
                    gap_px: 4,
                });
                changed = true;
            }
            if with_usage_tip(
                ui.button("+ Gradient Canvas"),
                "Place a gradient behind the image.",
                "Click to add the effect to the stack, then adjust its settings below.",
            )
            .clicked() {
                settings.effect_layers.push(ImageEffectLayer::GradientBackground {
                    padding_px: 28,
                    top_color: [37, 99, 235, 255],
                    bottom_color: [15, 23, 42, 255],
                });
                changed = true;
            }
            if with_usage_tip(
                ui.button("+ Auto-Crop"),
                "Trim the border around the image content.",
                "Click to add the effect to the stack, then adjust its settings below.",
            )
            .clicked() {
                settings.effect_layers.push(ImageEffectLayer::AutoCrop { tolerance: 12 });
                changed = true;
            }
            if with_usage_tip(
                ui.button("+ Colorize"),
                "Tint the image with a chosen color.",
                "Click to add the effect to the stack, then adjust its settings below.",
            )
            .clicked() {
                settings.effect_layers.push(ImageEffectLayer::Colorize {
                    color: [37, 99, 235, 255],
                    strength: 0.45,
                });
                changed = true;
            }
            if with_usage_tip(
                ui.button("+ Hue/Sat"),
                "Shift hues and adjust color saturation.",
                "Click to add the effect to the stack, then adjust its settings below.",
            )
            .clicked() {
                settings.effect_layers.push(ImageEffectLayer::HueSaturation {
                    hue_deg: 25.0,
                    saturation_pct: 25.0,
                    lightness_pct: 0.0,
                });
                changed = true;
            }
            if with_usage_tip(
                ui.button("+ Gamma"),
                "Adjust midtone brightness.",
                "Click to add the effect to the stack, then adjust its settings below.",
            )
            .clicked() {
                settings.effect_layers.push(ImageEffectLayer::Gamma { gamma: 1.25 });
                changed = true;
            }
            if with_usage_tip(
                ui.button("+ Pixelate"),
                "Turn image detail into visible blocks.",
                "Click to add the effect to the stack, then adjust its settings below.",
            )
            .clicked() {
                settings.effect_layers.push(ImageEffectLayer::Pixelate { block_size: 10 });
                changed = true;
            }
            if with_usage_tip(
                ui.button("+ Outline"),
                "Draw a border around the image.",
                "Click to add the effect to the stack, then adjust its settings below.",
            )
            .clicked() {
                settings.effect_layers.push(ImageEffectLayer::Outline {
                    thickness: 4,
                    color: [239, 68, 68, 255],
                });
                changed = true;
            }
            if with_usage_tip(
                ui.button("+ Skew"),
                "Slant the image horizontally or vertically.",
                "Click to add the effect to the stack, then adjust its settings below.",
            )
            .clicked() {
                settings.effect_layers.push(ImageEffectLayer::Skew {
                    horiz_deg: 8.0,
                    vert_deg: 0.0,
                    bg: [0, 0, 0, 0],
                });
                changed = true;
            }
            if with_usage_tip(
                ui.button("+ Polaroid"),
                "Add a photo frame with space below the image.",
                "Click to add the effect to the stack, then adjust its settings below.",
            )
            .clicked() {
                settings.effect_layers.push(ImageEffectLayer::Polaroid {
                    caption: "RustyShare".to_string(),
                    border_px: 14,
                    bottom_px: 44,
                });
                changed = true;
            }
            if with_usage_tip(
                ui.button("+ Slice"),
                "Shift or break up a band of the image.",
                "Click to add the effect to the stack, then adjust its settings below.",
            )
            .clicked() {
                settings.effect_layers.push(ImageEffectLayer::Slice {
                    min_slice_px: 6,
                    max_shift_px: 12,
                });
                changed = true;
            }
            if with_usage_tip(
                ui.button("+ Checkerboard"),
                "Add a checkerboard background.",
                "Click to add the effect to the stack, then adjust its settings below.",
            )
            .clicked() {
                settings.effect_layers.push(ImageEffectLayer::Checkerboard {
                    tile_px: 16,
                    color_a: [235, 235, 235, 255],
                    color_b: [200, 200, 200, 255],
                });
                changed = true;
            }
            if with_usage_tip(
                ui.button("+ Canvas Expand"),
                "Add space around the image.",
                "Click to add the effect to the stack, then adjust its settings below.",
            )
            .clicked() {
                settings.effect_layers.push(ImageEffectLayer::CanvasResize {
                    width: 1920,
                    height: 1080,
                    anchor: WatermarkCorner::BottomRight,
                    bg: [15, 23, 42, 255],
                });
                changed = true;
            }
            if with_usage_tip(
                ui.button("+ Image Watermark..."),
                "Overlay a logo or other image",
                "Choose an image file, then set its position and opacity in the stack.",
            )
            .clicked() {
                if let Some(wm_path) = rfd::FileDialog::new()
                    .add_filter("Image", &["png", "jpg", "jpeg", "webp"])
                    .pick_file()
                {
                    settings.effect_layers.push(ImageEffectLayer::ImageWatermark {
                        image_path: wm_path,
                        scale_pct: 18,
                        opacity: 190,
                        corner: WatermarkCorner::BottomRight,
                        margin: 14,
                    });
                    changed = true;
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Watermark text:");
            ui.add(egui::TextEdit::singleline(&mut self.new_watermark_text).desired_width(180.0));
            if with_usage_tip(
                ui.button("+ Watermark Layer"),
                "Overlay a text watermark",
                "Enter the watermark text, then click to add it to the stack.",
            )
            .clicked() && !self.new_watermark_text.trim().is_empty() {
                settings.effect_layers.push(ImageEffectLayer::TextWatermark {
                    text: self.new_watermark_text.clone(),
                    font_size: 20.0,
                    color: [255, 255, 255, 210],
                    corner: WatermarkCorner::BottomRight,
                    margin: 14,
                });
                changed = true;
            }
        });

        let advanced_effects = ui.menu_button("Add advanced effect", |ui| {
            let choices = [
                ("Colorize", ImageEffectLayer::Colorize { color: [64, 140, 255, 255], strength: 0.4 }),
                ("Hue / Saturation", ImageEffectLayer::HueSaturation { hue_deg: 20.0, saturation_pct: 0.0, lightness_pct: 0.0 }),
                ("Gamma", ImageEffectLayer::Gamma { gamma: 1.2 }),
                ("Pixelate", ImageEffectLayer::Pixelate { block_size: 8 }),
                ("Outline", ImageEffectLayer::Outline { thickness: 2, color: [0, 0, 0, 255] }),
                ("Skew", ImageEffectLayer::Skew { horiz_deg: 8.0, vert_deg: 0.0, bg: [0; 4] }),
                ("Polaroid frame", ImageEffectLayer::Polaroid { caption: String::new(), border_px: 12, bottom_px: 48 }),
                ("Glitch slice", ImageEffectLayer::Slice { min_slice_px: 8, max_shift_px: 12 }),
                ("Checkerboard", ImageEffectLayer::Checkerboard { tile_px: 16, color_a: [235, 235, 235, 255], color_b: [190, 190, 190, 255] }),
                ("Canvas resize", ImageEffectLayer::CanvasResize { width: 1280, height: 720, anchor: WatermarkCorner::Center, bg: [0; 4] }),
                ("Replace color", ImageEffectLayer::ReplaceColor { from: [255, 0, 0, 255], to: [0, 120, 255, 255], tolerance: 25 }),
                ("Vignette", ImageEffectLayer::Vignette { strength: 0.8 }),
                ("Remove background", ImageEffectLayer::RemoveBackground { tolerance: 30 }),
                ("Perspective warp", ImageEffectLayer::PerspectiveWarp { corners: [[0.12, 0.0], [0.88, 0.0], [1.0, 1.0], [0.0, 1.0]] }),
            ];
            for (label, layer) in choices {
                if with_usage_tip(
                    ui.button(label),
                    "Add this image effect",
                    "Choose an effect, then adjust its settings in the stack below.",
                ).clicked() {
                    settings.effect_layers.push(layer);
                    changed = true;
                    ui.close_menu();
                }
            }
            if with_usage_tip(
                ui.button("Logo watermark…"),
                "Overlay a logo image",
                "Choose a logo file and adjust the new effect in the stack.",
            )
            .clicked() {
                ui.close_menu();
                if let Some(image_path) = rfd::FileDialog::new()
                    .add_filter("Logo image", &["png", "jpg", "jpeg", "bmp", "webp"])
                    .pick_file()
                {
                    settings.effect_layers.push(ImageEffectLayer::ImageWatermark {
                        image_path, scale_pct: 15, opacity: 210,
                        corner: WatermarkCorner::BottomRight, margin: 14,
                    });
                    changed = true;
                }
            }
        });
        with_usage_tip(
            advanced_effects.response,
            "Browse additional image effects",
            "Open the menu and choose an effect to add to the stack.",
        );

        let mut layer_swap: Option<(usize, usize)> = None;
        let mut layer_del: Option<usize> = None;
        let n_layers = settings.effect_layers.len();
        for (idx, layer) in settings.effect_layers.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.label(format!("{}. {}", idx + 1, layer.label()));
                if idx > 0 && with_usage_tip(
                    ui.small_button("↑"),
                    "Move this effect earlier in the stack",
                    "Click to apply it before the effect above it.",
                )
                .clicked() {
                    layer_swap = Some((idx, idx - 1));
                }
                if idx + 1 < n_layers && with_usage_tip(
                    ui.small_button("↓"),
                    "Move this effect later in the stack",
                    "Click to apply it after the effect below it.",
                )
                .clicked() {
                    layer_swap = Some((idx, idx + 1));
                }
                if with_usage_tip(
                    ui.small_button("×"),
                    "Remove this effect from the stack",
                    "Click the button beside the layer you want to remove.",
                )
                .clicked() {
                    layer_del = Some(idx);
                }
            });
            ui.push_id(idx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    changed |= render_advanced_effect_controls(ui, layer);
                });
            });
        }
        if let Some((a, b)) = layer_swap {
            settings.effect_layers.swap(a, b);
            changed = true;
        }
        if let Some(d) = layer_del {
            settings.effect_layers.remove(d);
            changed = true;
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Preset Name:");
            ui.add(egui::TextEdit::singleline(&mut self.new_preset_name).desired_width(160.0));
            if with_usage_tip(
                ui.button("Save Preset"),
                "Store the current effect stack",
                "Enter a preset name, then click to save it for reuse.",
            )
            .clicked() && !self.new_preset_name.trim().is_empty() {
                settings.saved_effect_presets.push(NamedEffectPreset {
                    name: self.new_preset_name.trim().to_string(),
                    base: settings.image_effect_preset.clone(),
                    layers: settings.effect_layers.clone(),
                });
                changed = true;
            }
            if with_usage_tip(
                ui.button("Export RustyShare preset…"),
                "Save the effect stack to a file",
                "Choose a destination for the RustyShare preset.",
            )
            .clicked() {
                let preset = NamedEffectPreset {
                    name: self.new_preset_name.trim().to_string(),
                    base: settings.image_effect_preset.clone(),
                    layers: settings.effect_layers.clone(),
                };
                if let Some(dest) = rfd::FileDialog::new()
                    .add_filter("RustyShare Effect Preset", &["json"])
                    .set_file_name("effect_preset.json")
                    .save_file()
                {
                    if let Ok(json) = serde_json::to_string_pretty(&preset) {
                        let _ = std::fs::write(&dest, json.as_bytes());
                        event = Some(ToolsViewEvent::Status(format!(
                            "Exported preset to {}",
                            dest.display()
                        )));
                    }
                }
            }
            if with_usage_tip(
                ui.button("Import .sxie..."),
                "Load effects from a ShareX preset",
                "Choose an .sxie file and review the effects it adds.",
            )
            .clicked() {
                if let Some(src) = rfd::FileDialog::new()
                    .add_filter("ShareX Effect Preset", &["sxie", "json"])
                    .pick_file()
                {
                    match crate::tools::sharex_preset::import_effect_preset(&src) {
                        Ok((imported, skipped)) => {
                            settings.image_effect_preset = imported.base.clone();
                            settings.effect_layers = imported.layers.clone();
                            settings.saved_effect_presets.push(imported);
                            changed = true;
                            event = Some(ToolsViewEvent::Status(if skipped.is_empty() {
                                "Imported effect preset".to_string()
                            } else {
                                format!("Imported supported effects. Skipped {}", skipped.join(", "))
                            }));
                        }
                        Err(err) => event = Some(ToolsViewEvent::Status(format!("Could not import effect preset: {err}"))),
                    }
                }
            }
        });
        let mut load_preset_idx: Option<usize> = None;
        let mut del_preset_idx: Option<usize> = None;
        for (idx, preset) in settings.saved_effect_presets.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(format!("• {} ({} layers)", preset.name, preset.layers.len()));
                if with_usage_tip(
                    ui.small_button("Load"),
                    "Apply a saved effect preset",
                    "Click beside the preset you want to load into the stack.",
                )
                .clicked() {
                    load_preset_idx = Some(idx);
                }
                if with_usage_tip(
                    ui.small_button("Delete"),
                    "Remove this saved effect preset",
                    "Click beside the preset you want to delete.",
                ).clicked() {
                    del_preset_idx = Some(idx);
                }
            });
        }
        if let Some(i) = load_preset_idx {
            let chosen = settings.saved_effect_presets[i].clone();
            settings.image_effect_preset = chosen.base;
            settings.effect_layers = chosen.layers;
            changed = true;
        }
        if let Some(i) = del_preset_idx {
            settings.saved_effect_presets.remove(i);
            changed = true;
        }
        let _ = apply_effect_preset;

        if changed && event.is_none() {
            event = Some(ToolsViewEvent::SaveSettings);
        }
        event
    }

    fn render_auto_capture_tab(
        &mut self,
        ui: &mut Ui,
        palette: &AppPalette,
        settings: &mut AppSettings,
        active: bool,
        count: u32,
    ) -> Option<ToolsViewEvent> {
        let mut event: Option<ToolsViewEvent> = None;

        ui.label(RichText::new("Auto Capture (Timelapse)").strong().color(palette.text_primary));
        ui.label(
            RichText::new("Repeatedly capture a selected screen region or full screen on an interval.")
                .color(palette.text_secondary),
        );
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui.label("Interval (seconds):");
            for secs in [2u64, 5, 10, 30] {
                let is_cur = settings.auto_capture_interval_secs == secs;
                let btn = egui::Button::new(
                    RichText::new(format!("{secs}s")).color(if is_cur {
                        Color32::WHITE
                    } else {
                        palette.text_primary
                    }),
                )
                .fill(if is_cur {
                    palette.accent
                } else {
                    palette.card_header_bg
                });
                if with_usage_tip(
                    ui.add(btn),
                    &format!("Set timelapse interval to {secs} seconds"),
                    "Click to quickly choose how often Auto Capture snaps a screenshot.",
                )
                .clicked()
                {
                    settings.auto_capture_interval_secs = secs;
                    event = Some(ToolsViewEvent::SaveSettings);
                }
            }
            if with_usage_tip(
                ui.add(
                    egui::Slider::new(&mut settings.auto_capture_interval_secs, 1..=300)
                        .text("Custom"),
                ),
                "Custom timelapse interval (1–300s)",
                "Drag to configure any interval between 1 second and 5 minutes.",
            )
            .changed()
            {
                event = Some(ToolsViewEvent::SaveSettings);
            }
        });

        ui.add_space(10.0);
        if active {
            ui.label(
                RichText::new(format!(
                    "Timelapse running · {} captures taken · every {}s",
                    count, settings.auto_capture_interval_secs
                ))
                .strong()
                .color(palette.success),
            );
            ui.add_space(6.0);
            if with_usage_tip(
                ui.add(
                    egui::Button::new(RichText::new("Stop Auto Capture").color(Color32::WHITE))
                        .fill(palette.danger),
                ),
                "Stop running timelapse",
                "Click to end background timed captures immediately.",
            )
            .clicked()
            {
                event = Some(ToolsViewEvent::StopAutoCapture);
            }
        } else {
            ui.horizontal(|ui| {
                if with_usage_tip(
                    ui.add(
                        egui::Button::new(
                            RichText::new("Start Region Timelapse").color(Color32::WHITE),
                        )
                        .fill(palette.accent),
                    ),
                    "Start timelapse of a screen region",
                    "Click to select a screen area; RustyShare snaps it every interval until stopped.",
                )
                .clicked()
                {
                    event = Some(ToolsViewEvent::StartAutoCaptureRegion);
                }
                if with_usage_tip(
                    ui.button("Start Fullscreen Timelapse"),
                    "Start timelapse of primary screen",
                    "Click to begin snapping the full screen on your configured interval.",
                )
                .clicked()
                {
                    event = Some(ToolsViewEvent::StartAutoCaptureFullscreen);
                }
            });
        }

        event
    }

    fn render_color_picker_tab(&mut self, ui: &mut Ui, palette: &AppPalette) -> Option<ToolsViewEvent> {
        let mut event = None;
        ui.label(RichText::new("ShareX Color Picker & Converter").strong().color(palette.text_primary));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let mut srgba = Color32::from_rgb(self.picker_rgb[0], self.picker_rgb[1], self.picker_rgb[2]);
            if ui.color_edit_button_srgba(&mut srgba).changed() {
                self.picker_rgb = [srgba.r(), srgba.g(), srgba.b()];
                if !self.picker_history.contains(&self.picker_rgb) {
                    self.picker_history.insert(0, self.picker_rgb);
                    self.picker_history.truncate(12);
                }
            }
            if ui
                .add(
                    egui::Button::new(RichText::new("Pick from Screen...").color(Color32::WHITE))
                        .fill(palette.accent),
                )
                .clicked()
            {
                event = Some(ToolsViewEvent::LaunchScreenColorPicker);
            }
        });

        let (mut h, mut s, mut l) = rgb_to_hsl(self.picker_rgb);
        let mut hsl_changed = false;
        hsl_changed |= ui.add(egui::Slider::new(&mut h, 0.0..=360.0).text("Hue")).changed();
        hsl_changed |= ui.add(egui::Slider::new(&mut s, 0.0..=100.0).text("Saturation")).changed();
        hsl_changed |= ui.add(egui::Slider::new(&mut l, 0.0..=100.0).text("Lightness")).changed();
        if hsl_changed {
            self.picker_rgb = hsl_to_rgb(h, s, l);
        }

        let vars = format_color_variants(self.picker_rgb);
        ui.add_space(6.0);
        for (lbl, val) in [
            ("HEX", vars.hex.clone()),
            ("RGB", vars.rgb.clone()),
            ("HSL", vars.hsl.clone()),
            ("HSV", vars.hsv.clone()),
            ("CMYK", vars.cmyk.clone()),
            ("Decimal", vars.decimal.to_string()),
        ] {
            ui.horizontal(|ui| {
                ui.add_sized([80.0, 20.0], egui::Label::new(RichText::new(lbl).strong()));
                ui.label(RichText::new(&val).monospace());
                if with_usage_tip(
                    ui.small_button("Copy"),
                    "Copy the color in this format",
                    "Click beside the format you need, then paste the value.",
                ).clicked() {
                    let _ = copy_text_to_clipboard(&val);
                    event = Some(ToolsViewEvent::Status(format!("Copied {lbl}: {val}")));
                }
            });
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Recent:");
            for &swatch in &self.picker_history.clone() {
                let c = Color32::from_rgb(swatch[0], swatch[1], swatch[2]);
                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::click());
                ui.painter().rect_filled(rect, CornerRadius::same(4), c);
                if resp.clicked() {
                    self.picker_rgb = swatch;
                }
            }
        });
        event
    }

    fn render_hash_check_tab(&mut self, ui: &mut Ui, palette: &AppPalette) -> Option<ToolsViewEvent> {
        let mut event = None;
        ui.label(RichText::new("File Hash Checker (CRC32 / MD5 / SHA-1 / SHA-256 / SHA-512)").strong().color(palette.text_primary));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui
                .add(egui::Button::new(RichText::new("Select File...").color(Color32::WHITE)).fill(palette.accent))
                .clicked()
            {
                if let Some(p) = rfd::FileDialog::new().pick_file() {
                    match compute_file_hashes(&p) {
                        Ok(rep) => {
                            self.hash_target = Some(p);
                            self.hash_report = Some(rep);
                        }
                        Err(err) => {
                            event = Some(ToolsViewEvent::Status(err));
                        }
                    }
                }
            }
            if let Some(ref p) = self.hash_target {
                ui.label(p.display().to_string());
            }
        });
        if let Some(ref rep) = self.hash_report {
            ui.add_space(6.0);
            for (name, digest) in [
                ("CRC-32", rep.crc32.as_str()),
                ("MD5", rep.md5.as_str()),
                ("SHA-1", rep.sha1.as_str()),
                ("SHA-256", rep.sha256.as_str()),
                ("SHA-512", rep.sha512.as_str()),
            ] {
                ui.horizontal(|ui| {
                    ui.add_sized([70.0, 20.0], egui::Label::new(RichText::new(name).strong()));
                    ui.label(RichText::new(digest).monospace().size(11.5));
                    if with_usage_tip(
                        ui.small_button("Copy"),
                        "Copy the file checksum",
                        "Click beside a hash algorithm to copy its result.",
                    ).clicked() {
                        let _ = copy_text_to_clipboard(digest);
                        event = Some(ToolsViewEvent::Status(format!("Copied {name}")));
                    }
                });
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Verify Target Hash:");
                ui.add(egui::TextEdit::singleline(&mut self.hash_compare).desired_width(360.0));
                let target = self.hash_compare.trim().to_ascii_lowercase();
                if !target.is_empty() {
                    let matched = [
                        &rep.crc32,
                        &rep.md5,
                        &rep.sha1,
                        &rep.sha256,
                        &rep.sha512,
                    ]
                    .iter()
                    .any(|d| d.eq_ignore_ascii_case(&target));
                    if matched {
                        ui.colored_label(palette.success, "MATCH");
                    } else {
                        ui.colored_label(palette.danger, "NO MATCH");
                    }
                }
            });
        }
        event
    }

    fn render_dir_indexer_tab(&mut self, ui: &mut Ui, palette: &AppPalette) -> Option<ToolsViewEvent> {
        let mut event = None;
        ui.label(RichText::new("Directory Indexer").strong().color(palette.text_primary));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if with_usage_tip(
                ui.button("Choose Folder..."),
                "Select a folder to index",
                "Choose the source folder, then configure the index options.",
            )
            .clicked() {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    self.index_dir = Some(dir);
                }
            }
            if let Some(ref d) = self.index_dir {
                ui.label(d.display().to_string());
            }
        });
        ui.horizontal(|ui| {
            ui.add(egui::Slider::new(&mut self.index_depth, 1..=8).text("Depth"));
            styled_checkbox(ui, palette, &mut self.index_hidden, "Include dotfiles");
            ui.selectable_value(&mut self.index_format, IndexFormat::Markdown, "Markdown");
            ui.selectable_value(&mut self.index_format, IndexFormat::Html, "HTML");
            ui.selectable_value(&mut self.index_format, IndexFormat::PlainText, "Plain Text");
            if let Some(ref d) = self.index_dir {
                if ui
                    .add(egui::Button::new(RichText::new("Generate Index").color(Color32::WHITE)).fill(palette.accent))
                    .clicked()
                {
                    match generate_directory_index(d, self.index_depth, self.index_hidden, self.index_format) {
                        Ok(txt) => self.index_output = txt,
                        Err(err) => event = Some(ToolsViewEvent::Status(err)),
                    }
                }
            }
        });
        if !self.index_output.is_empty() {
            ui.horizontal(|ui| {
                if with_usage_tip(
                    ui.button("Copy Index"),
                    "Copy the generated directory index",
                    "Paste it into a document or text editor.",
                )
                .clicked() {
                    let _ = copy_text_to_clipboard(&self.index_output);
                    event = Some(ToolsViewEvent::Status("Copied directory index".to_string()));
                }
                if with_usage_tip(
                    ui.button("Save Index File..."),
                    "Save the generated directory index",
                    "Choose a destination for the index file.",
                )
                .clicked() {
                    let ext = match self.index_format {
                        IndexFormat::Html => "html",
                        IndexFormat::Markdown => "md",
                        IndexFormat::PlainText => "txt",
                    };
                    if let Some(dest) = rfd::FileDialog::new()
                        .set_file_name(format!("directory_index.{ext}"))
                        .save_file()
                    {
                        let _ = std::fs::write(&dest, self.index_output.as_bytes());
                        event = Some(ToolsViewEvent::Status(format!("Saved {}", dest.display())));
                    }
                }
            });
            ui.add(
                egui::TextEdit::multiline(&mut self.index_output)
                    .code_editor()
                    .desired_rows(12)
                    .desired_width(ui.available_width()),
            );
        }
        event
    }

    fn render_media_tools_tab(
        &mut self,
        ui: &mut Ui,
        palette: &AppPalette,
        settings: &AppSettings,
    ) -> Option<ToolsViewEvent> {
        let mut event = None;
        ui.label(RichText::new("Batch Image Converter").strong().color(palette.text_primary));
        ui.horizontal(|ui| {
            if with_usage_tip(
                ui.button("Select Images..."),
                "Choose images for batch conversion",
                "Select one or more input files, then choose an output format.",
            )
            .clicked() {
                if let Some(files) = rfd::FileDialog::new()
                    .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp", "tiff", "gif"])
                    .pick_files()
                {
                    self.batch_img_inputs = files;
                }
            }
            ui.label(format!("{} files", self.batch_img_inputs.len()));
            let formats = [
                ImageFormatSetting::Png,
                ImageFormatSetting::Jpeg { quality: 92 },
                ImageFormatSetting::WebP,
                ImageFormatSetting::Bmp,
                ImageFormatSetting::Tiff,
            ];
            let cur_lbl = formats[self.batch_img_fmt_idx.min(formats.len() - 1)].label();
            egui::ComboBox::from_id_salt("batch_img_fmt")
                .selected_text(cur_lbl)
                .show_ui(ui, |ui| {
                    for (idx, f) in formats.iter().enumerate() {
                        ui.selectable_value(&mut self.batch_img_fmt_idx, idx, f.label());
                    }
                });
            ui.add(egui::Slider::new(&mut self.batch_img_max_w, 0..=3840).text("Max Width"));
            if !self.batch_img_inputs.is_empty() && with_usage_tip(
                ui.button("Convert to Folder..."),
                "Convert the selected images in a batch",
                "Set the output format and choose a destination folder.",
            )
            .clicked() {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    let fmt = formats[self.batch_img_fmt_idx.min(formats.len() - 1)];
                    match batch_convert_images(&self.batch_img_inputs, &dir, fmt, self.batch_img_max_w) {
                        Ok(n) => {
                            event = Some(ToolsViewEvent::Status(format!(
                                "Converted {n} image(s) to {} in {}",
                                fmt.extension(),
                                dir.display()
                            )));
                        }
                        Err(err) => event = Some(ToolsViewEvent::Status(err)),
                    }
                }
            }
        });

        ui.add_space(12.0);
        ui.separator();
        ui.add_space(8.0);
        ui.label(
            RichText::new("Video Thumbnailer (Contact Sheet) & Video Converter")
                .strong()
                .color(palette.text_primary),
        );
        ui.horizontal(|ui| {
            if with_usage_tip(
                ui.button("Select Video File..."),
                "Open a video for processing",
                "Choose a source video to enable the conversion and frame tools.",
            )
            .clicked() {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Video", &["mp4", "mkv", "mov", "webm", "avi"])
                    .pick_file()
                {
                    self.vid_tool_source = Some(p);
                }
            }
            if let Some(ref p) = self.vid_tool_source {
                ui.label(p.display().to_string());
            }
        });
        if let Some(ref src) = self.vid_tool_source.clone() {
            ui.horizontal(|ui| {
                ui.add(egui::Slider::new(&mut self.vid_sheet_cols, 1..=6).text("Cols"));
                ui.add(egui::Slider::new(&mut self.vid_sheet_rows, 1..=6).text("Rows"));
                if with_usage_tip(
                    ui.button("Generate Contact Sheet PNG..."),
                    "Create one image containing sampled video frames",
                    "Set the layout and choose where to save the PNG.",
                )
                .clicked() {
                    if let Some(dest) = rfd::FileDialog::new()
                        .add_filter("PNG", &["png"])
                        .set_file_name("contact_sheet.png")
                        .save_file()
                    {
                        match generate_video_contact_sheet(
                            src,
                            &dest,
                            self.vid_sheet_cols,
                            self.vid_sheet_rows,
                            320,
                        ) {
                            Ok(res) => {
                                event = Some(ToolsViewEvent::Status(format!(
                                    "Saved contact sheet {}x{} -> {}",
                                    res.width,
                                    res.height,
                                    dest.display()
                                )));
                            }
                            Err(err) => event = Some(ToolsViewEvent::Status(err)),
                        }
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.add(egui::Slider::new(&mut self.vid_conv_width, 0..=3840).text("Scale W (0=keep)"));
                ui.add(egui::Slider::new(&mut self.vid_conv_fps, 10..=60).text("FPS"));
                ui.add(egui::Slider::new(&mut self.vid_conv_bitrate, 500..=20000).text("kbps"));
                if with_usage_tip(
                    ui.button("Convert / Re-encode MP4..."),
                    "Create an MP4 copy of the source video",
                    "Set the video options, then choose an output file.",
                )
                .clicked() {
                    if let Some(dest) = rfd::FileDialog::new()
                        .add_filter("MP4", &["mp4"])
                        .set_file_name("converted.mp4")
                        .save_file()
                    {
                        let tw = if self.vid_conv_width >= 64 {
                            Some(self.vid_conv_width)
                        } else {
                            None
                        };
                        match convert_video_file(
                            src,
                            &dest,
                            tw,
                            self.vid_conv_fps,
                            self.vid_conv_bitrate,
                            Some(&settings.video.ffmpeg_custom_path),
                            Some(&settings.video.ffmpeg_custom_args),
                        ) {
                            Ok(_) => {
                                event = Some(ToolsViewEvent::Status(format!(
                                    "Converted video -> {}",
                                    dest.display()
                                )));
                            }
                            Err(err) => event = Some(ToolsViewEvent::Status(err)),
                        }
                    }
                }
            });
            ui.add_space(6.0);
            ui.label(RichText::new("Advanced Video Edit (Trim / Speed / Audio Replace)").strong());
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut self.vid_adv_trim_start).speed(0.5).range(0.0..=3600.0).prefix("Start s: "));
                ui.add(egui::DragValue::new(&mut self.vid_adv_trim_end).speed(0.5).range(0.0..=3600.0).prefix("End s (0=full): "));
                ui.add(egui::Slider::new(&mut self.vid_adv_speed, 0.25..=4.0).text("Speed"));
                styled_checkbox(ui, palette, &mut self.vid_adv_mute, "Mute Audio");
                if with_usage_tip(
                    ui.button("Replace Audio..."),
                    "Choose a new audio track for the video",
                    "Select an audio file before exporting the edited video.",
                )
                .clicked() {
                    if let Some(a) = rfd::FileDialog::new()
                        .add_filter("Audio", &["mp3", "wav", "m4a", "aac", "ogg"])
                        .pick_file()
                    {
                        self.vid_adv_audio = Some(a);
                    }
                }
                if with_usage_tip(
                    ui.button("Export Edited Video..."),
                    "Save the edited video as a new file",
                    "Choose the output path after configuring the edits.",
                )
                .clicked() {
                    if let Some(dest) = rfd::FileDialog::new()
                        .add_filter("MP4", &["mp4"])
                        .set_file_name("edited.mp4")
                        .save_file()
                    {
                        let end_secs = if self.vid_adv_trim_end > self.vid_adv_trim_start {
                            self.vid_adv_trim_end as f64
                        } else {
                            0.0
                        };
                        match edit_video_advanced(
                            src,
                            &dest,
                            self.vid_adv_trim_start as f64,
                            end_secs,
                            self.vid_adv_speed,
                            self.vid_adv_mute,
                            self.vid_adv_audio.as_deref(),
                            &settings.video.ffmpeg_custom_path,
                        ) {
                            Ok(_) => {
                                event = Some(ToolsViewEvent::Status(format!(
                                    "Saved edited video -> {}",
                                    dest.display()
                                )));
                            }
                            Err(err) => event = Some(ToolsViewEvent::Status(err)),
                        }
                    }
                }
            });
        }
        event
    }

    fn render_inspector_tab(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        palette: &AppPalette,
    ) -> Option<ToolsViewEvent> {
        let mut event = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Window Inspector & Monitor Test").strong().color(palette.text_primary));
            if with_usage_tip(
                ui.button("Refresh Windows"),
                "Update the list of open windows",
                "Click after opening, closing, or switching windows.",
            )
            .clicked() || self.inspected_windows.is_empty() {
                self.inspected_windows = enumerate_detailed_windows(None);
            }
            if ui
                .add(egui::Button::new(RichText::new("Start Monitor Test").color(Color32::WHITE)).fill(palette.accent))
                .clicked()
            {
                self.monitor_test_color_idx = Some(0);
            }
        });

        if let Some(idx) = self.monitor_test_color_idx {
            let test_colors = [
                ("Black", Color32::BLACK),
                ("White", Color32::WHITE),
                ("Red", Color32::from_rgb(255, 0, 0)),
                ("Green", Color32::from_rgb(0, 255, 0)),
                ("Blue", Color32::from_rgb(0, 0, 255)),
                ("Gray 50%", Color32::from_rgb(128, 128, 128)),
            ];
            let (cname, col) = test_colors[idx % test_colors.len()];
            egui::Area::new(egui::Id::new("monitor_test_overlay"))
                .order(egui::Order::Tooltip)
                .fixed_pos(Pos2::ZERO)
                .show(ctx, |ui| {
                    let sr = ctx.screen_rect();
                    let resp = ui.allocate_rect(sr, egui::Sense::click());
                    ui.painter().rect_filled(sr, CornerRadius::ZERO, col);
                    ui.painter().text(
                        Pos2::new(sr.center().x, sr.min.y + 28.0),
                        egui::Align2::CENTER_CENTER,
                        format!("Monitor Test: {cname}  —  Click / Space for next color, Esc to exit"),
                        egui::FontId::proportional(15.0),
                        if col == Color32::WHITE { Color32::BLACK } else { Color32::WHITE },
                    );
                    if resp.clicked() || ctx.input(|i| i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::ArrowRight)) {
                        self.monitor_test_color_idx = Some((idx + 1) % test_colors.len());
                    }
                    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.monitor_test_color_idx = None;
                    }
                });
        }

        ui.add_space(6.0);
        for win in &self.inspected_windows {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&win.title).strong());
                ui.label(
                    RichText::new(format!(
                        "[{}] PID {}  ({}×{} @ {},{})",
                        win.class_name, win.pid, win.rect.width, win.rect.height, win.rect.x, win.rect.y
                    ))
                    .size(11.5)
                    .color(palette.text_secondary),
                );
                if with_usage_tip(
                    ui.small_button("Snap"),
                    "Capture this window",
                    "Click beside the window you want to capture.",
                )
                .clicked() {
                    event = Some(ToolsViewEvent::CaptureWindowRect(win.rect));
                }
                if with_usage_tip(
                    ui.small_button("TopMost"),
                    "Toggle whether this window stays above others",
                    "Click beside the target window to change its placement behavior.",
                )
                .clicked() {
                    set_window_always_on_top(win.hwnd, true);
                }
                if with_usage_tip(
                    ui.small_button("Borderless"),
                    "Remove the selected window's frame",
                    "Click beside the target window to apply borderless mode.",
                )
                .clicked() {
                    toggle_window_borderless(win.hwnd, true);
                }
                if with_usage_tip(
                    ui.small_button("Restore"),
                    "Restore the window frame and turn off always on top",
                    "Click beside the window after changing its frame or position in the stack.",
                )
                .clicked() {
                    set_window_always_on_top(win.hwnd, false);
                    toggle_window_borderless(win.hwnd, false);
                }
            });
        }
        event
    }

    fn render_url_tools_tab(
        &mut self,
        ui: &mut Ui,
        palette: &AppPalette,
        settings: &AppSettings,
    ) -> Option<ToolsViewEvent> {
        let mut event = None;
        ui.label(RichText::new("Upload From URL").strong().color(palette.text_primary));
        ui.horizontal(|ui| {
            ui.label("Source URL:");
            ui.add(
                egui::TextEdit::singleline(&mut self.url_upload_input)
                    .hint_text("https://example.com/image.png")
                    .desired_width(360.0),
            );
            if ui
                .add(egui::Button::new(RichText::new("Download & Upload").color(Color32::WHITE)).fill(palette.accent))
                .clicked()
                && !self.url_upload_input.trim().is_empty()
            {
                event = Some(ToolsViewEvent::UploadFromUrl(
                    self.url_upload_input.trim().to_string(),
                ));
            }
        });
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        ui.label(
            RichText::new(format!(
                "URL Shortener ({})",
                settings.url_shortener.provider.label()
            ))
            .strong()
            .color(palette.text_primary),
        );
        ui.horizontal(|ui| {
            ui.label("Long URL:");
            ui.add(
                egui::TextEdit::singleline(&mut self.url_shorten_input)
                    .hint_text("https://very-long-url.example/path")
                    .desired_width(360.0),
            );
            if with_usage_tip(
                ui.button("Shorten URL"),
                "Create a shorter shareable link",
                "Enter a URL and click to use the configured shortening service.",
            )
            .clicked() && !self.url_shorten_input.trim().is_empty() {
                match shorten_url_with_credentials(
                    self.url_shorten_input.trim(),
                    &settings.url_shortener,
                    &settings.shortener_api_key,
                    &settings.shortener_endpoint_url,
                ) {
                    Ok(short) => {
                        self.url_shorten_result = short.clone();
                        event = Some(ToolsViewEvent::CopyText(short));
                    }
                    Err(err) => event = Some(ToolsViewEvent::Status(err)),
                }
            }
        });
        if !self.url_shorten_result.is_empty() {
            ui.horizontal(|ui| {
                ui.label("Shortened:");
                ui.label(RichText::new(&self.url_shorten_result).monospace().strong());
                if with_usage_tip(
                    ui.button("Copy"),
                    "Copy the shortened URL",
                    "Paste the shortened link wherever you want to share it.",
                ).clicked() {
                    let _ = copy_text_to_clipboard(&self.url_shorten_result);
                    event = Some(ToolsViewEvent::Status("Copied shortened URL".to_string()));
                }
            });
        }
        event
    }

    fn render_code_shot_tab(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        palette: &AppPalette,
    ) -> Option<ToolsViewEvent> {
        let mut event = None;
        ui.label(RichText::new("Code Snippet Image Generator").strong().color(palette.text_primary));
        ui.horizontal(|ui| {
            ui.label("Title:");
            ui.add(egui::TextEdit::singleline(&mut self.code_title).desired_width(180.0));
            styled_checkbox(ui, palette, &mut self.code_dark_theme, "Dark Card Theme");
            if ui
                .add(egui::Button::new(RichText::new("Render Preview").color(Color32::WHITE)).fill(palette.accent))
                .clicked()
            {
                let img = render_code_snippet_image(&self.code_input, &self.code_title, self.code_dark_theme);
                let ci = ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    img.as_raw(),
                );
                self.code_preview_tex = Some(ctx.load_texture("code_shot_preview", ci, TextureOptions::LINEAR));
                self.code_preview_img = Some(img);
            }
            if let Some(ref img) = self.code_preview_img {
                if with_usage_tip(
                    ui.button("Copy Image"),
                    "Copy the generated image to the clipboard",
                    "Paste it into another app that accepts images.",
                )
                .clicked() {
                    event = Some(ToolsViewEvent::CopyImage(img.clone()));
                }
                if with_usage_tip(
                    ui.button("Save to History"),
                    "Keep the generated image in History",
                    "Click to save a copy for later use.",
                )
                .clicked() {
                    event = Some(ToolsViewEvent::SaveImageToHistory {
                        image: img.clone(),
                        name_hint: "CodeShot".to_string(),
                    });
                }
            }
        });
        ui.add(
            egui::TextEdit::multiline(&mut self.code_input)
                .desired_rows(7)
                .desired_width(f32::INFINITY)
                .code_editor(),
        );
        if let Some(ref tex) = self.code_preview_tex {
            ui.add_space(6.0);
            let sz = tex.size_vec2();
            let scale = (560.0 / sz.x.max(1.0)).min(1.0);
            ui.image(egui::load::SizedTexture::new(tex.id(), sz * scale));
        }
        event
    }

    fn render_ftp_client_tab(
        &mut self,
        ui: &mut Ui,
        settings: &AppSettings,
    ) -> Option<ToolsViewEvent> {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.browse_s3, false, "FTP / SFTP");
            ui.selectable_value(&mut self.browse_s3, true, "S3 / R2");
        });
        if self.browse_s3 {
            self.s3_browser.render(ui, &settings.uploader);
        } else {
            self.ftp_browser.render(ui, &settings.uploader);
        }
        None
    }

    fn render_dns_changer_tab(&mut self, ui: &mut Ui, palette: &AppPalette) -> Option<ToolsViewEvent> {
        let mut event = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Windows DNS Preset Switcher").strong().color(palette.text_primary));
            if with_usage_tip(
                ui.button("Refresh Adapters"),
                "Reload available network adapters",
                "Click after connecting or disconnecting a network interface.",
            )
            .clicked() || self.net_adapters.is_empty() {
                self.net_adapters = list_network_adapters();
                if self.selected_adapter.is_empty() {
                    if let Some(first) = self.net_adapters.first() {
                        self.selected_adapter = first.clone();
                    }
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Adapter:");
            egui::ComboBox::from_id_salt("dns_adapter_combo")
                .selected_text(if self.selected_adapter.is_empty() {
                    "(None)"
                } else {
                    &self.selected_adapter
                })
                .show_ui(ui, |ui| {
                    for a in &self.net_adapters {
                        ui.selectable_value(&mut self.selected_adapter, a.clone(), a);
                    }
                });
        });
        ui.horizontal_wrapped(|ui| {
            for &preset in DnsPreset::all() {
                if with_usage_tip(
                    ui.button(preset.label()),
                    "Change DNS settings for the selected network adapter",
                    "Select an adapter, then click the DNS preset you want to apply.",
                ).clicked() {
                    match apply_dns_preset(&self.selected_adapter, preset) {
                        Ok(msg) => {
                            self.dns_status = msg.clone();
                            event = Some(ToolsViewEvent::Status(msg));
                        }
                        Err(err) => self.dns_status = err,
                    }
                }
            }
        });
        if !self.dns_status.is_empty() {
            ui.label(RichText::new(&self.dns_status).color(palette.text_secondary));
        }
        event
    }

    fn render_upload_queue_tab(
        &mut self,
        ui: &mut Ui,
        palette: &AppPalette,
        upload_queue: &UploadQueueManager,
    ) -> Option<ToolsViewEvent> {
        let mut event = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Upload Queue").strong().color(palette.text_primary));
            if with_usage_tip(
                ui.button("Clear Finished / Failed"),
                "Remove finished, failed, and canceled rows from the queue",
                "Copy any links you need before clearing the list.",
            )
            .clicked() {
                event = Some(ToolsViewEvent::ClearUploadQueue);
            }
        });
        let tasks = upload_queue.entries();
        if tasks.is_empty() {
            ui.label(
                RichText::new("No uploads queued yet. Capture, drop a file, or use Upload File / URL.")
                    .color(palette.text_secondary),
            );
            return event;
        }
        for t in tasks {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&t.file_name).strong());
                ui.label(format!("[{}]", t.provider_label));
                let frac = t.progress_fraction();
                ui.add(egui::ProgressBar::new(frac).desired_width(140.0).show_percentage());
                match &t.status {
                    UploadTaskStatus::Queued => {
                        ui.label("Queued");
                    }
                    UploadTaskStatus::Uploading => {
                        ui.label(format!("{:.0} KB/s", t.speed_kbps()));
                        if with_usage_tip(
                            ui.small_button("Cancel"),
                            "Stop this upload",
                            "Click the button on the upload you want to cancel.",
                        )
                        .clicked() {
                            event = Some(ToolsViewEvent::CancelUploadTask(t.id.clone()));
                        }
                    }
                    UploadTaskStatus::Cancelling => {
                        ui.label("Cancelling…");
                    }
                    UploadTaskStatus::Completed { final_url, .. } => {
                        if with_usage_tip(
                            ui.small_button("Copy URL"),
                            "Copy this upload's result link",
                            "Paste it into the app where you want to share it.",
                        )
                        .clicked() {
                            event = Some(ToolsViewEvent::CopyText(final_url.clone()));
                        }
                    }
                    UploadTaskStatus::Failed(err) => {
                        ui.label(RichText::new(err).color(Color32::from_rgb(239, 68, 68)));
                        if with_usage_tip(
                            ui.small_button("Retry"),
                            "Try the upload again",
                            "Click beside a failed or canceled upload after resolving the problem.",
                        )
                        .clicked() {
                            event = Some(ToolsViewEvent::RetryUploadTask(t.id.clone()));
                        }
                    }
                    UploadTaskStatus::Cancelled => {
                        ui.label("Cancelled");
                        if with_usage_tip(
                            ui.small_button("Retry"),
                            "Try the upload again",
                            "Click beside a failed or canceled upload after resolving the problem.",
                        )
                        .clicked() {
                            event = Some(ToolsViewEvent::RetryUploadTask(t.id.clone()));
                        }
                    }
                }
            });
        }
        event
    }
}

fn render_advanced_effect_controls(ui: &mut Ui, layer: &mut ImageEffectLayer) -> bool {
    use ImageEffectLayer::*;
    let mut changed = false;
    let mut position = |ui: &mut Ui, value: &mut WatermarkCorner| {
        egui::ComboBox::from_id_salt("effect_anchor")
            .selected_text(value.label())
            .show_ui(ui, |ui| {
                for &corner in WatermarkCorner::all() {
                    changed |= ui.selectable_value(value, corner, corner.label()).changed();
                }
            });
    };
    match layer {
        RemoveBackground { tolerance } => changed |= ui.add(egui::DragValue::new(tolerance).prefix("Background tolerance ")).changed(),
        PerspectiveWarp { corners } => {
            for (label, point) in ["Top left", "Top right", "Bottom right", "Bottom left"].into_iter().zip(corners) {
                ui.label(label);
                changed |= ui.add(egui::DragValue::new(&mut point[0]).range(0.0..=1.0).speed(0.01).prefix("X ")).changed();
                changed |= ui.add(egui::DragValue::new(&mut point[1]).range(0.0..=1.0).speed(0.01).prefix("Y ")).changed();
            }
        }
        ReplaceColor { from, to, tolerance } => {
            changed |= ui.color_edit_button_srgba_unmultiplied(from).changed();
            changed |= ui.color_edit_button_srgba_unmultiplied(to).changed();
            changed |= ui.add(egui::DragValue::new(tolerance).prefix("Tolerance ")).changed();
        }
        Vignette { strength } => changed |= ui.add(egui::Slider::new(strength, 0.0..=1.0).text("Strength")).changed(),
        Colorize { color, strength } => {
            changed |= ui.color_edit_button_srgba_unmultiplied(color).changed();
            changed |= ui.add(egui::Slider::new(strength, 0.0..=1.0).text("Strength")).changed();
        }
        HueSaturation { hue_deg, saturation_pct, lightness_pct } => {
            changed |= ui.add(egui::DragValue::new(hue_deg).range(-180.0..=180.0).prefix("Hue ")).changed();
            changed |= ui.add(egui::DragValue::new(saturation_pct).range(-100.0..=100.0).prefix("Saturation ")).changed();
            changed |= ui.add(egui::DragValue::new(lightness_pct).range(-100.0..=100.0).prefix("Lightness ")).changed();
        }
        Gamma { gamma } => changed |= ui.add(egui::Slider::new(gamma, 0.1..=5.0).text("Gamma")).changed(),
        Pixelate { block_size } => changed |= ui.add(egui::DragValue::new(block_size).range(2..=96).prefix("Block size ")).changed(),
        Outline { thickness, color } => {
            changed |= ui.add(egui::DragValue::new(thickness).range(1..=32).prefix("Thickness ")).changed();
            changed |= ui.color_edit_button_srgba_unmultiplied(color).changed();
        }
        Skew { horiz_deg, vert_deg, bg } => {
            changed |= ui.add(egui::DragValue::new(horiz_deg).range(-45.0..=45.0).prefix("Horizontal ")).changed();
            changed |= ui.add(egui::DragValue::new(vert_deg).range(-45.0..=45.0).prefix("Vertical ")).changed();
            changed |= ui.color_edit_button_srgba_unmultiplied(bg).changed();
        }
        Polaroid { caption, border_px, bottom_px } => {
            changed |= ui.add(egui::TextEdit::singleline(caption).hint_text("Caption")).changed();
            changed |= ui.add(egui::DragValue::new(border_px).range(1..=256).prefix("Border ")).changed();
            changed |= ui.add(egui::DragValue::new(bottom_px).range(1..=512).prefix("Bottom ")).changed();
        }
        Slice { min_slice_px, max_shift_px } => {
            changed |= ui.add(egui::DragValue::new(min_slice_px).range(1..=256).prefix("Slice height ")).changed();
            changed |= ui.add(egui::DragValue::new(max_shift_px).range(0..=256).prefix("Maximum shift ")).changed();
        }
        Checkerboard { tile_px, color_a, color_b } => {
            changed |= ui.add(egui::DragValue::new(tile_px).range(2..=256).prefix("Tile size ")).changed();
            changed |= ui.color_edit_button_srgba_unmultiplied(color_a).changed();
            changed |= ui.color_edit_button_srgba_unmultiplied(color_b).changed();
        }
        CanvasResize { width, height, anchor, bg } => {
            position(ui, anchor);
            changed |= ui.add(egui::DragValue::new(width).range(1..=8192).prefix("Width ")).changed();
            changed |= ui.add(egui::DragValue::new(height).range(1..=8192).prefix("Height ")).changed();
            changed |= ui.color_edit_button_srgba_unmultiplied(bg).changed();
        }
        ImageWatermark { image_path, scale_pct, opacity, corner, margin } => {
            position(ui, corner);
            if let Some(name) = image_path.file_name() {
                ui.label(name.to_string_lossy());
            }
            changed |= ui.add(egui::DragValue::new(scale_pct).range(1..=100).prefix("Scale ").suffix("%")).changed();
            changed |= ui.add(egui::DragValue::new(opacity).prefix("Opacity ")).changed();
            changed |= ui.add(egui::DragValue::new(margin).range(0..=300).prefix("Margin ")).changed();
        }
        _ => {}
    }
    changed
}

fn tab_btn(
    ui: &mut Ui,
    palette: &AppPalette,
    cur: &mut ToolsTab,
    target: ToolsTab,
    label: &str,
    tip_summary: &str,
    tip_usage: &str,
) {
    let active = *cur == target;
    let btn = egui::Button::new(
        RichText::new(label).color(if active {
            Color32::WHITE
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
    .corner_radius(CornerRadius::same(6))
    .min_size(Vec2::new(0.0, 28.0));
    if with_usage_tip(ui.add(btn), tip_summary, tip_usage).clicked() {
        *cur = target;
    }
}
