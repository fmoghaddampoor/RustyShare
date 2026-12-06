use egui::Ui;
use image::{imageops, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(super) struct LayerGroup {
    pub id: u32,
    pub name: String,
    pub visible: bool,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct LayerExtras {
    pub group: Option<u32>,
    pub adjustment: Option<Adjustment>,
    pub style: LayerStyle,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub(super) struct Adjustment {
    brightness: i16,
    contrast: i16,
    saturation: i16,
}

impl Adjustment {
    pub fn controls(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            changed |= ui
                .add(egui::Slider::new(&mut self.brightness, -100..=100).text("Brightness"))
                .changed();
            changed |= ui
                .add(egui::Slider::new(&mut self.contrast, -100..=100).text("Contrast"))
                .changed();
            changed |= ui
                .add(egui::Slider::new(&mut self.saturation, -100..=100).text("Saturation"))
                .changed();
        });
        changed
    }

    pub fn apply(self, canvas: &mut RgbaImage, opacity: u8) {
        let contrast = 1.0 + f32::from(self.contrast) / 100.0;
        let saturation = 1.0 + f32::from(self.saturation) / 100.0;
        let brightness = f32::from(self.brightness) * 2.55;
        let mix = f32::from(opacity) / 255.0;
        for pixel in canvas.pixels_mut() {
            let luminance = 0.2126 * f32::from(pixel[0])
                + 0.7152 * f32::from(pixel[1])
                + 0.0722 * f32::from(pixel[2]);
            for channel in &mut pixel.0[..3] {
                let original = f32::from(*channel);
                let saturated = luminance + (original - luminance) * saturation;
                let adjusted =
                    ((saturated - 127.5) * contrast + 127.5 + brightness).clamp(0.0, 255.0);
                *channel = (original + (adjusted - original) * mix).round() as u8;
            }
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct LayerStyle {
    shadow: bool,
    glow: bool,
    stroke: u8,
    overlay: bool,
    color: [u8; 3],
    overlay_strength: u8,
}

impl Default for LayerStyle {
    fn default() -> Self {
        Self {
            shadow: false,
            glow: false,
            stroke: 0,
            overlay: false,
            color: [75, 143, 243],
            overlay_strength: 128,
        }
    }
}

impl LayerStyle {
    pub fn controls(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        ui.collapsing("Layer styles", |ui| {
            ui.horizontal_wrapped(|ui| {
                changed |= ui.checkbox(&mut self.shadow, "Drop shadow").changed();
                changed |= ui.checkbox(&mut self.glow, "Outer glow").changed();
                changed |= ui
                    .add(egui::Slider::new(&mut self.stroke, 0..=8).text("Stroke (px)"))
                    .changed();
                changed |= ui.checkbox(&mut self.overlay, "Color overlay").changed();
                changed |= ui.color_edit_button_srgb(&mut self.color).changed();
                if self.overlay {
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut self.overlay_strength, 0..=255)
                                .text("Color strength"),
                        )
                        .changed();
                }
            });
        });
        changed
    }

    pub fn paint(self, canvas: &mut RgbaImage, pixels: &mut RgbaImage, x: i64, y: i64) {
        if self.shadow || self.glow || self.stroke > 0 {
            const PAD: u32 = 12;
            let mut alpha =
                image::GrayImage::new(pixels.width() + PAD * 2, pixels.height() + PAD * 2);
            for (x, y, pixel) in pixels.enumerate_pixels() {
                alpha.put_pixel(x + PAD, y + PAD, image::Luma([pixel[3]]));
            }
            if self.shadow || self.glow {
                let blurred = imageops::blur(&alpha, 3.5);
                if self.shadow {
                    let shadow = tinted_alpha(&blurred, [0, 0, 0], 0.72);
                    imageops::overlay(
                        canvas,
                        &shadow,
                        x - i64::from(PAD) + 5,
                        y - i64::from(PAD) + 6,
                    );
                }
                if self.glow {
                    let glow = tinted_alpha(&blurred, self.color, 0.9);
                    imageops::overlay(canvas, &glow, x - i64::from(PAD), y - i64::from(PAD));
                }
            }
            if self.stroke > 0 {
                let radius = u32::from(self.stroke);
                let horizontal =
                    image::GrayImage::from_fn(alpha.width(), alpha.height(), |x, y| {
                        let opacity = (x.saturating_sub(radius)
                            ..=x.saturating_add(radius).min(alpha.width() - 1))
                            .map(|at| alpha.get_pixel(at, y)[0])
                            .max()
                            .unwrap_or_default();
                        image::Luma([opacity])
                    });
                let expanded = image::GrayImage::from_fn(alpha.width(), alpha.height(), |x, y| {
                    let opacity = (y.saturating_sub(radius)
                        ..=y.saturating_add(radius).min(alpha.height() - 1))
                        .map(|at| horizontal.get_pixel(x, at)[0])
                        .max()
                        .unwrap_or_default();
                    image::Luma([opacity.saturating_sub(alpha.get_pixel(x, y)[0])])
                });
                let outline = tinted_alpha(&expanded, self.color, 1.0);
                imageops::overlay(canvas, &outline, x - i64::from(PAD), y - i64::from(PAD));
            }
        }
        if self.overlay {
            let mix = u32::from(self.overlay_strength);
            for pixel in pixels.pixels_mut() {
                for (channel, color) in pixel.0[..3].iter_mut().zip(self.color) {
                    *channel = ((u32::from(*channel) * (255 - mix) + u32::from(color) * mix + 127)
                        / 255) as u8;
                }
            }
        }
    }
}

fn tinted_alpha(mask: &image::GrayImage, color: [u8; 3], opacity: f32) -> RgbaImage {
    RgbaImage::from_fn(mask.width(), mask.height(), |x, y| {
        let [r, g, b] = color;
        Rgba([
            r,
            g,
            b,
            (f32::from(mask.get_pixel(x, y)[0]) * opacity).round() as u8,
        ])
    })
}
