//! Background removal with a sampled color or an ONNX subject mask.

use crate::ui::theme::with_usage_tip;
use crossbeam_channel::{bounded, Receiver, TryRecvError};
use egui::{ColorImage, Sense, TextureHandle, TextureOptions, Ui};
use image::RgbaImage;
use std::path::PathBuf;

/// Background-removal preview and the original image used to rebuild it.
pub(crate) struct BackgroundRemover {
    original: Option<RgbaImage>,
    preview: Option<RgbaImage>,
    texture: Option<TextureHandle>,
    sample: Option<(u32, u32)>,
    tolerance: u8,
    status: String,
    runtime: Option<PathBuf>,
    model: Option<PathBuf>,
    inference: Option<Receiver<Result<RgbaImage, String>>>,
    model_applied: bool,
}

impl Default for BackgroundRemover {
    fn default() -> Self {
        let subject_asset = |name| {
            let directory = std::env::current_exe().ok()?;
            let path = directory.parent()?.join("subject").join(name);
            path.is_file().then_some(path)
        };
        Self {
            original: None,
            preview: None,
            texture: None,
            sample: None,
            tolerance: 30,
            status: String::new(),
            runtime: subject_asset("onnxruntime.dll"),
            model: subject_asset("u2netp.onnx"),
            inference: None,
            model_applied: false,
        }
    }
}

impl BackgroundRemover {
    /// Loads images, previews a sampled background, and exports the result as PNG.
    pub(crate) fn render(&mut self, ui: &mut Ui) {
        self.collect_inference(ui.ctx());
        ui.horizontal(|ui| {
            if with_usage_tip(
                ui.button("Open image"),
                "Open an image for background removal",
                "Choose an image, then sample its background or isolate the subject.",
            )
            .clicked() {
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    match image::open(path) {
                        Ok(image) => {
                            self.original = Some(image.into_rgba8());
                            self.sample = None;
                            self.inference = None;
                            self.status.clear();
                            self.update_preview(ui.ctx());
                        }
                        Err(err) => self.status = format!("Could not open image: {err}"),
                    }
                }
            }
            if ui
                .add(egui::Slider::new(&mut self.tolerance, 0..=255).text("Tolerance"))
                .changed()
                && self.sample.is_some()
            {
                self.update_preview(ui.ctx());
            }
            if with_usage_tip(
                ui.add_enabled(
                    self.sample.is_some() || self.model_applied,
                    egui::Button::new("Reset"),
                ),
                "Restore the original image",
                "Click to clear the current removal result and start over.",
            )
                .clicked()
            {
                self.sample = None;
                self.inference = None;
                self.update_preview(ui.ctx());
            }
            if let Some(preview) = self
                .preview
                .as_ref()
                .filter(|_| self.sample.is_some() || self.model_applied)
            {
                if with_usage_tip(
                    ui.button("Save PNG"),
                    "Save the result with transparency",
                    "Choose where to write the processed PNG.",
                )
                .clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("PNG image", &["png"])
                        .set_file_name("background-removed.png")
                        .save_file()
                    {
                        self.status = match preview.save_with_format(&path, image::ImageFormat::Png)
                        {
                            Ok(()) => format!("Saved {}", path.display()),
                            Err(err) => format!("Could not save PNG: {err}"),
                        };
                    }
                }
            }
        });
        self.render_model_controls(ui);
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
        if let (Some(texture), Some(original)) = (&self.texture, &self.original) {
            ui.label("Click the background for color removal, or run an ONNX model to isolate the subject.");
            let pixels = texture.size_vec2();
            let scale = (ui.available_width() / pixels.x)
                .min(440.0 / pixels.y)
                .min(1.0);
            let response =
                ui.add(egui::Image::new((texture.id(), pixels * scale)).sense(Sense::click()));
            if let Some(pos) = response
                .interact_pointer_pos()
                .filter(|_| response.clicked())
            {
                let x = (((pos.x - response.rect.left()) / response.rect.width())
                    * original.width() as f32) as u32;
                let y = (((pos.y - response.rect.top()) / response.rect.height())
                    * original.height() as f32) as u32;
                self.sample = Some((x.min(original.width() - 1), y.min(original.height() - 1)));
                self.inference = None;
                self.update_preview(ui.ctx());
            }
        }
    }

    fn render_model_controls(&mut self, ui: &mut Ui) {
        ui.add_enabled_ui(self.inference.is_none(), |ui| {
            ui.horizontal_wrapped(|ui| {
                if with_usage_tip(
                    ui.button("Select ONNX Runtime…"),
                    "Choose the runtime that runs the subject model",
                    "Select onnxruntime.dll from a trusted ONNX Runtime installation.",
                )
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("ONNX Runtime", &["dll"])
                        .pick_file()
                    {
                        self.runtime = Some(path);
                    }
                }
                if with_usage_tip(
                    ui.button("Select model…"),
                    "Choose a subject segmentation model",
                    "Select a compatible ONNX file, then click Isolate subject.",
                )
                .clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Segmentation model", &["onnx"])
                        .pick_file()
                    {
                        self.model = Some(path);
                    }
                }
                if let Some(model) = &self.model {
                    ui.label(model.file_name().unwrap_or_default().to_string_lossy());
                }
                let ready =
                    self.original.is_some() && self.runtime.is_some() && self.model.is_some();
                if with_usage_tip(
                    ui.add_enabled(ready, egui::Button::new("Isolate subject")),
                    "Remove the background using the selected model",
                    "Open an image, then click to generate a subject mask.",
                )
                    .clicked()
                {
                    if let (Some(original), Some(runtime), Some(model)) =
                        (&self.original, &self.runtime, &self.model)
                    {
                        let (send, receive) = bounded(1);
                        let (original, runtime, model) =
                            (original.clone(), runtime.clone(), model.clone());
                        let ctx = ui.ctx().clone();
                        std::thread::spawn(move || {
                            let _ = send.send(super::subject_mask::remove_background(
                                &original, &runtime, &model,
                            ));
                            ctx.request_repaint();
                        });
                        self.inference = Some(receive);
                        self.status.clear();
                    }
                }
            });
        });
        if self.inference.is_some() {
            ui.spinner();
        }
    }

    fn collect_inference(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.inference else { return };
        match job.try_recv() {
            Ok(Ok(preview)) => {
                self.sample = None;
                self.model_applied = true;
                self.set_preview(ctx, preview);
                self.status = "Subject mask applied".into();
            }
            Ok(Err(err)) => self.status = err,
            Err(TryRecvError::Disconnected) => {
                self.status = "Subject removal stopped unexpectedly".into()
            }
            Err(TryRecvError::Empty) => return,
        }
        self.inference = None;
    }

    fn update_preview(&mut self, ctx: &egui::Context) {
        let Some(original) = &self.original else {
            return;
        };
        let mut preview = original.clone();
        if let Some((x, y)) = self.sample {
            remove_connected_color(&mut preview, x, y, self.tolerance);
        }
        self.model_applied = false;
        self.set_preview(ctx, preview);
    }

    fn set_preview(&mut self, ctx: &egui::Context, preview: RgbaImage) {
        // Fit the preview to the renderer's texture limit. Export retains the original size.
        let limit = ctx.input(|input| input.max_texture_side) as u32;
        let display = if preview.width().max(preview.height()) > limit {
            crate::tools::create_thumbnail_image(&preview, limit, limit)
        } else {
            preview.clone()
        };
        let color_image = ColorImage::from_rgba_unmultiplied(
            [display.width() as usize, display.height() as usize],
            display.as_raw(),
        );
        self.texture = Some(ctx.load_texture(
            "background removal preview",
            color_image,
            TextureOptions::LINEAR,
        ));
        self.preview = Some(preview);
    }
}

/// Clears the alpha of the sampled region while leaving disconnected colors intact.
fn remove_connected_color(image: &mut RgbaImage, x: u32, y: u32, tolerance: u8) {
    let sample = *image.get_pixel(x, y);
    let mut pending = vec![(x, y)];
    let width = image.width();
    let height = image.height();
    let mut visited = vec![false; width as usize * height as usize];
    while let Some((x, y)) = pending.pop() {
        let index = y as usize * width as usize + x as usize;
        if std::mem::replace(&mut visited[index], true) {
            continue;
        }
        let pixel = image.get_pixel_mut(x, y);
        if pixel.0[..3]
            .iter()
            .zip(sample.0)
            .any(|(&a, b)| a.abs_diff(b) > tolerance)
        {
            continue;
        }
        pixel.0[3] = 0;
        if x > 0 {
            pending.push((x - 1, y));
        }
        if x + 1 < width {
            pending.push((x + 1, y));
        }
        if y > 0 {
            pending.push((x, y - 1));
        }
        if y + 1 < height {
            pending.push((x, y + 1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn clears_only_matching_pixels_connected_to_the_sample() {
        let mut image = RgbaImage::from_pixel(4, 2, Rgba([102, 100, 100, 255]));
        image.put_pixel(0, 0, Rgba([100, 100, 100, 255]));
        for y in 0..2 {
            image.put_pixel(2, y, Rgba([0, 0, 0, 255]));
        }
        remove_connected_color(&mut image, 0, 0, 2);
        assert_eq!(image.get_pixel(1, 1).0[3], 0);
        assert_eq!(image.get_pixel(2, 1).0[3], 255);
        assert_eq!(image.get_pixel(3, 1).0[3], 255);
    }
}
