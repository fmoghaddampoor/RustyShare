//! Selection and brush operations on the active photo layer.

use egui::{Pos2, Rect};
use image::RgbaImage;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum PhotoTool {
    #[default]
    Rectangle,
    Ellipse,
    Soften,
    Clone,
}

impl PhotoTool {
    pub fn is_selection(self) -> bool {
        matches!(self, Self::Rectangle | Self::Ellipse)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Selection {
    pub bounds: Rect,
    pub ellipse: bool,
}

impl Selection {
    pub fn contains(self, point: Pos2) -> bool {
        if !self.bounds.contains(point) {
            return false;
        }
        if !self.ellipse {
            return true;
        }
        let radii = self.bounds.size() * 0.5;
        let offset = point - self.bounds.center();
        (offset.x / radii.x).powi(2) + (offset.y / radii.y).powi(2) <= 1.0
    }
}

pub(super) struct Stroke<'a> {
    pub original: &'a RgbaImage,
    pub layer_origin: Pos2,
    pub selection: Option<Selection>,
    pub radius: f32,
    pub clone_offset: Option<egui::Vec2>,
}

impl Stroke<'_> {
    /// Paints a soft-edged dab from a stable image sampled at the start of the stroke.
    pub fn dab(&self, image: &mut RgbaImage, canvas_pos: Pos2) {
        let center = canvas_pos - self.layer_origin;
        let left = (center.x - self.radius).floor().max(0.0) as u32;
        let right = ((center.x + self.radius).ceil() as u32).min(image.width());
        let top = (center.y - self.radius).floor().max(0.0) as u32;
        let bottom = ((center.y + self.radius).ceil() as u32).min(image.height());
        for y in top..bottom {
            for x in left..right {
                let xy = egui::vec2(x as f32 + 0.5, y as f32 + 0.5);
                let distance = (xy - center).length();
                if distance >= self.radius
                    || self
                        .selection
                        .is_some_and(|area| !area.contains(self.layer_origin + xy))
                {
                    continue;
                }
                let strength = (1.0 - distance / self.radius).min(0.85);
                let target = if let Some(offset) = self.clone_offset {
                    let source = xy + offset;
                    if source.x < 0.0 || source.y < 0.0 {
                        continue;
                    }
                    let Some(pixel) = self
                        .original
                        .get_pixel_checked(source.x as u32, source.y as u32)
                    else {
                        continue;
                    };
                    pixel.0
                } else {
                    average(self.original, x, y)
                };
                let pixel = image.get_pixel_mut(x, y);
                for channel in 0..4 {
                    pixel[channel] = (f32::from(pixel[channel]) * (1.0 - strength)
                        + f32::from(target[channel]) * strength)
                        .round() as u8;
                }
            }
        }
    }
}

fn average(image: &RgbaImage, x: u32, y: u32) -> [u8; 4] {
    let mut sums = [0u16; 3];
    for dy in [-2, 0, 2] {
        for dx in [-2, 0, 2] {
            let pixel = image.get_pixel(
                x.saturating_add_signed(dx).min(image.width() - 1),
                y.saturating_add_signed(dy).min(image.height() - 1),
            );
            for channel in 0..3 {
                sums[channel] += u16::from(pixel[channel]);
            }
        }
    }
    [
        (sums[0] / 9) as u8,
        (sums[1] / 9) as u8,
        (sums[2] / 9) as u8,
        image.get_pixel(x, y)[3],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn clone_respects_canvas_selection_and_layer_offset() {
        let mut image = RgbaImage::from_pixel(5, 5, Rgba([0, 0, 0, 255]));
        image.put_pixel(0, 0, Rgba([200, 0, 0, 255]));
        let original = image.clone();
        let stroke = Stroke {
            original: &original,
            layer_origin: egui::pos2(10.0, 20.0),
            selection: Some(Selection {
                bounds: Rect::from_min_max(egui::pos2(12.0, 22.0), egui::pos2(13.0, 23.0)),
                ellipse: false,
            }),
            radius: 3.0,
            clone_offset: Some(egui::vec2(-2.0, -2.0)),
        };
        stroke.dab(&mut image, egui::pos2(12.5, 22.5));
        assert_eq!(image.get_pixel(2, 2).0, [170, 0, 0, 255]);
        assert_eq!(image.get_pixel(1, 2).0, [0, 0, 0, 255]);
    }
}
