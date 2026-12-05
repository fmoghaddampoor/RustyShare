//! Interactive removal of connected, similarly colored image backgrounds.

use egui::{ColorImage, Sense, TextureHandle, TextureOptions, Ui};
use image::RgbaImage;

/// Background-removal preview and the original image used to rebuild it.
pub(crate) struct BackgroundRemover {
    original: Option<RgbaImage>,
    preview: Option<RgbaImage>,
    texture: Option<TextureHandle>,
    sample: Option<(u32, u32)>,
    tolerance: u8,
    status: String,
}

impl Default for BackgroundRemover {
    fn default() -> Self {
        Self {
            original: None,
            preview: None,
            texture: None,
            sample: None,
            tolerance: 30,
            status: String::new(),
        }
    }
}

impl BackgroundRemover {
    /// Loads images, previews a sampled background, and exports the result as PNG.
    pub(crate) fn render(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if ui.button("Open image").clicked() {
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    match image::open(path) {
                        Ok(image) => {
                            self.original = Some(image.into_rgba8());
                            self.sample = None;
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
            if ui
                .add_enabled(self.sample.is_some(), egui::Button::new("Reset"))
                .clicked()
            {
                self.sample = None;
                self.update_preview(ui.ctx());
            }
            if let Some(preview) = self.preview.as_ref().filter(|_| self.sample.is_some()) {
                if ui.button("Save PNG").clicked() {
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
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
        if let (Some(texture), Some(original)) = (&self.texture, &self.original) {
            ui.label("Click the background to sample its color.");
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
                self.update_preview(ui.ctx());
            }
        }
    }

    fn update_preview(&mut self, ctx: &egui::Context) {
        let Some(original) = &self.original else {
            return;
        };
        let mut preview = original.clone();
        if let Some((x, y)) = self.sample {
            remove_connected_color(&mut preview, x, y, self.tolerance);
        }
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
