use crate::tools::media_extras;
use crate::ui::theme::with_usage_tip;
use crossbeam_channel::{bounded, Receiver, TryRecvError};
use egui::{ColorImage, Rect, TextureHandle, TextureOptions, Ui, Vec2};
use image::RgbaImage;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Compare,
    Icon,
    Beautify,
    Gif,
    Metadata,
    Analyze,
}

pub(crate) struct MediaExtras {
    mode: Mode,
    source: Option<PathBuf>,
    images: [Option<TextureHandle>; 2],
    split: f32,
    wipe: bool,
    icon_size: u32,
    padding: u32,
    radius: u32,
    top: [u8; 3],
    bottom: [u8; 3],
    beautify_input: Option<RgbaImage>,
    beauty_preview: Option<TextureHandle>,
    frames: Vec<PathBuf>,
    delay: u16,
    looping: bool,
    repeat: u16,
    gif_preview: Option<(usize, Instant, TextureHandle)>,
    preview_repeats: u16,
    endpoint: String,
    model: String,
    key: String,
    prompt: String,
    message: String,
    job: Option<Receiver<Result<String, String>>>,
}

impl Default for MediaExtras {
    fn default() -> Self {
        Self {
            mode: Mode::default(),
            source: None,
            images: [None, None],
            split: 0.5,
            wipe: false,
            icon_size: 64,
            padding: 32,
            radius: 16,
            top: [60, 90, 195],
            bottom: [20, 30, 65],
            beautify_input: None,
            beauty_preview: None,
            frames: Vec::new(),
            delay: 150,
            looping: true,
            repeat: 0,
            gif_preview: None,
            preview_repeats: 0,
            endpoint: "https://api.openai.com/v1/chat/completions".into(),
            model: "gpt-4.1-mini".into(),
            key: String::new(),
            prompt: "Describe this image.".into(),
            message: String::new(),
            job: None,
        }
    }
}

impl MediaExtras {
    pub(crate) fn render(&mut self, ui: &mut Ui, ffmpeg: &str) {
        self.collect();
        let previous = self.mode;
        ui.horizontal_wrapped(|ui| {
            for (mode, name, usage) in [
                (
                    Mode::Compare,
                    "Image comparer",
                    "Open two images to compare them side by side or with a movable divider.",
                ),
                (
                    Mode::Icon,
                    "Icon converter",
                    "Choose an image and export a Windows ICO file.",
                ),
                (
                    Mode::Beautify,
                    "Image beautifier",
                    "Frame an image with a gradient, padding, and rounded corners.",
                ),
                (
                    Mode::Gif,
                    "Animated GIF maker",
                    "Choose and order the still images to animate.",
                ),
                (
                    Mode::Metadata,
                    "Metadata",
                    "Inspect embedded tags or save a copy with metadata removed.",
                ),
                (
                    Mode::Analyze,
                    "Analyze image",
                    "Send a selected image and question to an AI provider you configure.",
                ),
            ] {
                with_usage_tip(ui.selectable_value(&mut self.mode, mode, name), name, usage);
            }
        });
        if previous != self.mode && self.job.is_none() {
            self.message.clear();
        }
        ui.separator();
        ui.add_enabled_ui(self.job.is_none(), |ui| match self.mode {
            Mode::Compare => self.compare(ui),
            Mode::Icon => self.icon(ui),
            Mode::Beautify => self.beautify(ui),
            Mode::Gif => self.gif(ui),
            Mode::Metadata => self.metadata(ui, ffmpeg),
            Mode::Analyze => self.analyze(ui),
        });
        if self.job.is_some() {
            ui.spinner();
        }
        if !self.message.is_empty() {
            ui.add(
                egui::TextEdit::multiline(&mut self.message.as_str()).desired_width(f32::INFINITY),
            );
            if action(
                ui,
                "Copy result",
                "Copy the report or result to the clipboard.",
            ) {
                let _ = crate::capture::copy_text_to_clipboard(&self.message);
            }
        }
    }

    fn compare(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            for (index, label) in ["Choose first image…", "Choose second image…"]
                .into_iter()
                .enumerate()
            {
                if action(ui, label, "Select one of the images to compare.") {
                    if let Some(path) = rfd::FileDialog::new().pick_file() {
                        match image::open(path) {
                            Ok(image) => {
                                self.images[index] = Some(texture(ui, &image.into_rgba8()))
                            }
                            Err(err) => self.message = err.to_string(),
                        }
                    }
                }
            }
            ui.checkbox(&mut self.wipe, "Overlay with divider");
        });
        let area = ui.available_width().max(1.0);
        if let [Some(first), Some(second)] = &self.images {
            if self.wipe {
                ui.add(egui::Slider::new(&mut self.split, 0.0..=1.0).text("Divider"));
                let size = fitted_size(first, area, 450.0);
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                let uv = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
                ui.painter()
                    .image(first.id(), rect, uv, egui::Color32::WHITE);
                let second_size = fitted_size(second, size.x, size.y);
                let second_rect = Rect::from_center_size(rect.center(), second_size);
                let x = egui::lerp(rect.x_range(), self.split);
                let clip = Rect::from_min_max(egui::pos2(x, rect.top()), rect.max);
                ui.painter().with_clip_rect(clip).image(
                    second.id(),
                    second_rect,
                    uv,
                    egui::Color32::WHITE,
                );
                ui.painter()
                    .vline(x, rect.y_range(), ui.visuals().widgets.active.fg_stroke);
                return;
            }
        }
        ui.horizontal(|ui| {
            for image in self.images.iter().flatten() {
                ui.image((image.id(), fitted_size(image, area * 0.47, 450.0)));
            }
        });
    }

    fn choose_source(&mut self, ui: &mut Ui) {
        if action(ui, "Choose file…", "Select the source file for this tool.") {
            if let Some(path) = rfd::FileDialog::new().pick_file() {
                self.source = Some(path);
            }
        }
        if let Some(path) = &self.source {
            ui.label(path.to_string_lossy());
        }
    }

    fn icon(&mut self, ui: &mut Ui) {
        self.choose_source(ui);
        egui::ComboBox::from_label("Icon size")
            .selected_text(format!("{} px", self.icon_size))
            .show_ui(ui, |ui| {
                for size in [16, 24, 32, 48, 64, 128, 256] {
                    ui.selectable_value(&mut self.icon_size, size, format!("{size} px"));
                }
            });
        if let Some(source) = self.source.clone() {
            if action(
                ui,
                "Export ICO…",
                "Save the selected size as a Windows icon.",
            ) {
                if let Some(output) = save_path("ico", "icon.ico") {
                    let size = self.icon_size;
                    self.start(ui, move || {
                        media_extras::write_icon(&source, &output, size).map(|_| saved(&output))
                    });
                }
            }
        }
    }

    fn beautify(&mut self, ui: &mut Ui) {
        let mut changed = false;
        if action(
            ui,
            "Choose image…",
            "Open an image for the decorative frame.",
        ) {
            if let Some(path) = rfd::FileDialog::new().pick_file() {
                match image::open(path) {
                    Ok(image) => {
                        self.beautify_input = Some(image.into_rgba8());
                        changed = true;
                    }
                    Err(err) => self.message = err.to_string(),
                }
            }
        }
        ui.horizontal_wrapped(|ui| {
            changed |= ui
                .add(egui::Slider::new(&mut self.padding, 0..=256).text("Padding"))
                .changed();
            changed |= ui
                .add(egui::Slider::new(&mut self.radius, 0..=128).text("Corner radius"))
                .changed();
            ui.label("Gradient top");
            changed |= ui.color_edit_button_srgb(&mut self.top).changed();
            ui.label("Bottom");
            changed |= ui.color_edit_button_srgb(&mut self.bottom).changed();
        });
        if let Some(image) = &self.beautify_input {
            if changed {
                let preview = crate::tools::create_thumbnail_image(image, 640, 480);
                self.beauty_preview = Some(texture(
                    ui,
                    &media_extras::beautify_image(
                        &preview,
                        self.padding,
                        self.radius,
                        self.top,
                        self.bottom,
                    ),
                ));
            }
            if let Some(preview) = &self.beauty_preview {
                ui.image((
                    preview.id(),
                    fitted_size(preview, ui.available_width(), 400.0),
                ));
            }
            if action(
                ui,
                "Export PNG…",
                "Save the decorated image while keeping the source file intact.",
            ) {
                if let Some(output) = save_path("png", "beautified.png") {
                    let (image, padding, radius, top, bottom) = (
                        image.clone(),
                        self.padding,
                        self.radius,
                        self.top,
                        self.bottom,
                    );
                    self.start(ui, move || {
                        media_extras::beautify_image(&image, padding, radius, top, bottom)
                            .save(&output)
                            .map(|_| saved(&output))
                            .map_err(|err| err.to_string())
                    });
                }
            }
        }
    }

    fn gif(&mut self, ui: &mut Ui) {
        if action(
            ui,
            "Add frames…",
            "Select the images to animate, then arrange them below.",
        ) {
            if let Some(paths) = rfd::FileDialog::new().pick_files() {
                self.frames.extend(paths);
            }
        }
        let mut reorder = None;
        let mut remove = None;
        for (index, path) in self.frames.iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.label(path.file_name().unwrap_or_default().to_string_lossy());
                if index > 0 && action(ui, "↑", "Move this frame earlier in the animation.") {
                    reorder = Some((index, index - 1));
                }
                if index + 1 < self.frames.len()
                    && action(ui, "↓", "Move this frame later in the animation.")
                {
                    reorder = Some((index, index + 1));
                }
                if action(ui, "Remove", "Remove this image from the frame list.") {
                    remove = Some(index);
                }
            });
        }
        if let Some((index, other)) = reorder {
            self.frames.swap(index, other);
            self.gif_preview = None;
        }
        if let Some(index) = remove {
            self.frames.remove(index);
            self.gif_preview = None;
        }
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::DragValue::new(&mut self.delay)
                    .range(10..=5000)
                    .suffix(" ms/frame"),
            );
            ui.checkbox(&mut self.looping, "Loop");
            if self.looping {
                ui.add(egui::DragValue::new(&mut self.repeat).prefix("Repeats (0 = infinite): "));
            }
        });
        if self.frames.len() >= 2 {
            if action(
                ui,
                if self.gif_preview.is_some() {
                    "Stop preview"
                } else {
                    "Preview"
                },
                "Play or stop the currently ordered frames.",
            ) {
                if self.gif_preview.take().is_none() {
                    self.preview_repeats = 0;
                    self.load_gif_preview(ui, 0);
                }
            }
            if action(
                ui,
                "Create GIF…",
                "Encode the ordered images with the selected delay and looping options.",
            ) {
                if let Some(output) = save_path("gif", "animation.gif") {
                    let (paths, delay, repeat) = (
                        self.frames.clone(),
                        self.delay,
                        self.looping.then_some(self.repeat),
                    );
                    self.start(ui, move || {
                        media_extras::write_animated_gif(&paths, &output, delay, repeat)
                            .map(|_| saved(&output))
                    });
                }
            }
        }
        if let Some((index, since, _)) = &self.gif_preview {
            let delay = Duration::from_millis(u64::from(self.delay));
            if since.elapsed() >= delay {
                let next = *index + 1;
                if next < self.frames.len() {
                    self.load_gif_preview(ui, next);
                } else if self.looping && (self.repeat == 0 || self.preview_repeats < self.repeat) {
                    self.preview_repeats = self.preview_repeats.saturating_add(1);
                    self.load_gif_preview(ui, 0);
                } else {
                    self.gif_preview = None;
                }
            }
            if let Some((_, _, image)) = &self.gif_preview {
                ui.image((image.id(), fitted_size(image, ui.available_width(), 300.0)));
                ui.ctx().request_repaint_after(delay);
            }
        }
    }

    fn load_gif_preview(&mut self, ui: &Ui, index: usize) {
        match image::open(&self.frames[index]) {
            Ok(image) => {
                self.gif_preview = Some((index, Instant::now(), texture(ui, &image.into_rgba8())))
            }
            Err(err) => {
                self.gif_preview = None;
                self.message = err.to_string();
            }
        }
    }

    fn metadata(&mut self, ui: &mut Ui, ffmpeg: &str) {
        self.choose_source(ui);
        let Some(source) = self.source.clone() else {
            return;
        };
        if action(
            ui,
            "Inspect metadata",
            "Read image tags or use FFprobe to inspect media streams and container tags.",
        ) {
            let (source, ffmpeg) = (source.clone(), ffmpeg.to_owned());
            self.start(ui, move || media_extras::inspect_metadata(&source, &ffmpeg));
        }
        if action(
            ui,
            "Save clean copy…",
            "Remove supported metadata and save the result to a separate file.",
        ) {
            let ext = source
                .extension()
                .and_then(|ext| ext.to_str())
                .unwrap_or("png");
            let default = format!("clean.{ext}");
            if let Some(output) = save_path(ext, &default) {
                let ffmpeg = ffmpeg.to_owned();
                self.start(ui, move || {
                    media_extras::strip_metadata(&source, &output, &ffmpeg).map(|_| saved(&output))
                });
            }
        }
    }

    fn analyze(&mut self, ui: &mut Ui) {
        self.choose_source(ui);
        ui.label("The selected image and prompt are sent to the configured provider when you click Send.");
        ui.horizontal_wrapped(|ui| {
            ui.label("HTTPS endpoint");
            ui.text_edit_singleline(&mut self.endpoint);
            ui.label("Vision model");
            ui.text_edit_singleline(&mut self.model);
            ui.label("API key");
            ui.add(egui::TextEdit::singleline(&mut self.key).password(true));
        });
        ui.add(
            egui::TextEdit::multiline(&mut self.prompt)
                .desired_rows(3)
                .hint_text("Ask about the selected image"),
        );
        if let Some(source) = self.source.clone().filter(|_| {
            !self.key.is_empty() && !self.prompt.trim().is_empty() && !self.model.trim().is_empty()
        }) {
            if action(
                ui,
                "Send to provider",
                "Upload the selected image and prompt to the endpoint above.",
            ) {
                let (endpoint, model, key, prompt) = (
                    self.endpoint.clone(),
                    self.model.clone(),
                    self.key.clone(),
                    self.prompt.clone(),
                );
                self.start(ui, move || {
                    media_extras::analyze_image(&source, &endpoint, &model, &key, &prompt)
                });
            }
        }
    }

    fn start(&mut self, ui: &Ui, work: impl FnOnce() -> Result<String, String> + Send + 'static) {
        let (tx, rx) = bounded(1);
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
        self.job = Some(rx);
        self.message.clear();
    }

    fn collect(&mut self) {
        let Some(job) = &self.job else { return };
        self.message = match job.try_recv() {
            Ok(Ok(result)) | Ok(Err(result)) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => "The tool did not finish".into(),
        };
        self.job = None;
    }
}

fn action(ui: &mut Ui, label: &str, usage: &str) -> bool {
    with_usage_tip(ui.button(label), label, usage).clicked()
}

fn texture(ui: &Ui, image: &RgbaImage) -> TextureHandle {
    let limit = ui.input(|input| input.max_texture_side) as u32;
    let resized = crate::tools::create_thumbnail_image(image, limit, limit);
    let data = ColorImage::from_rgba_unmultiplied(
        [resized.width() as usize, resized.height() as usize],
        resized.as_raw(),
    );
    ui.ctx()
        .load_texture("media utility preview", data, TextureOptions::LINEAR)
}

fn fitted_size(texture: &TextureHandle, width: f32, height: f32) -> Vec2 {
    let size = texture.size_vec2();
    size * (width / size.x).min(height / size.y).min(1.0)
}

fn save_path(ext: &str, name: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter(ext, &[ext])
        .set_file_name(name)
        .save_file()
}

fn saved(path: &Path) -> String {
    format!("Saved {}", path.display())
}
