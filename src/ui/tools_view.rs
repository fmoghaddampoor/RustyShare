use crate::capture::{copy_text_to_clipboard, save_image_to_file};
use crate::config::AppSettings;
use crate::tools::{
    apply_effect_preset, combine_images, create_thumbnail_image, decode_qr_from_image,
    generate_qr_image, split_image_grid, CombineDirection,
};
use crate::ui::theme::{styled_checkbox, with_usage_tip, AppPalette};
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
    AutoCapture,
}

/// Actions emitted by `ToolsViewState` back to `RustyShareApp`.
#[derive(Debug, Clone)]
pub enum ToolsViewEvent {
    ScanQrFromScreen,
    CopyImage(RgbaImage),
    SaveImageToHistory { image: RgbaImage, name_hint: String },
    PinImage { image: RgbaImage, title: String },
    SaveSettings,
    StartAutoCaptureRegion,
    StartAutoCaptureFullscreen,
    StopAutoCapture,
    Status(String),
}

/// UI state for ShareX Section 2 utilities (QR Code, Combiner, Splitter/Thumbnails, Effects, Auto Capture).
pub struct ToolsViewState {
    pub active_tab: ToolsTab,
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
}

impl Default for ToolsViewState {
    fn default() -> Self {
        Self::new()
    }
}

impl ToolsViewState {
    /// Creates default state for all utility tabs.
    pub fn new() -> Self {
        Self {
            active_tab: ToolsTab::QrCode,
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
        }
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
    ) -> Option<ToolsViewEvent> {
        let mut event: Option<ToolsViewEvent> = None;

        ui.label(
            RichText::new("Tools & Image Utilities")
                .size(20.0)
                .strong()
                .color(palette.text_primary),
        );
        ui.add_space(6.0);

        ui.horizontal(|ui| {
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
                "Post-Capture Image Effects Preset",
                "Configure auto padding, borders, rounded corners, drop shadows, and max width.",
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
        });
        ui.add_space(10.0);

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
                    ToolsTab::AutoCapture => {
                        event = self.render_auto_capture_tab(
                            ui,
                            palette,
                            settings,
                            auto_capture_active,
                            auto_capture_count,
                        );
                    }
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
            ui.button("Apply Preset to Image File..."),
            "Apply effects to an existing image",
            "Click to pick any image on disk, apply these effects, and save the result to History.",
        )
        .clicked()
        {
            if let Some(src) = rfd::FileDialog::new()
                .add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp"])
                .pick_file()
            {
                match image::open(&src) {
                    Ok(img) => {
                        let styled = apply_effect_preset(&img.to_rgba8(), p);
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