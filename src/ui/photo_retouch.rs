//! Selection and brush operations on the active photo layer.

use egui::{Pos2, Rect};
use image::RgbaImage;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum PhotoTool {
    #[default]
    Rectangle,
    Ellipse,
    Lasso,
    Wand,
    Soften,
    Clone,
}

impl PhotoTool {
    pub fn is_selection(self) -> bool {
        matches!(
            self,
            Self::Rectangle | Self::Ellipse | Self::Lasso | Self::Wand
        )
    }
}

pub(super) struct Selection {
    pub bounds: Rect,
    pub ellipse: bool,
    pub detail: Option<SelectionDetail>,
}

pub(super) enum SelectionDetail {
    Polygon(Vec<Pos2>),
    Pixels(image::GrayImage),
}

impl Selection {
    pub fn contains(&self, point: Pos2) -> bool {
        if !self.bounds.contains(point) {
            return false;
        }
        if let Some(detail) = &self.detail {
            return match detail {
                SelectionDetail::Polygon(points) => polygon_contains(points, point),
                SelectionDetail::Pixels(mask) => mask
                    .get_pixel_checked(point.x as u32, point.y as u32)
                    .is_some_and(|value| value[0] == 255),
            };
        }
        if !self.ellipse {
            return true;
        }
        let radii = self.bounds.size() * 0.5;
        let offset = point - self.bounds.center();
        (offset.x / radii.x).powi(2) + (offset.y / radii.y).powi(2) <= 1.0
    }

    pub fn lasso(points: &[Pos2]) -> Option<Self> {
        let bounds = points.iter().fold(Rect::NOTHING, |mut rect, point| {
            rect.extend_with(*point);
            rect
        });
        (points.len() >= 3 && bounds.is_positive()).then(|| Self {
            bounds,
            ellipse: false,
            detail: Some(SelectionDetail::Polygon(points.to_vec())),
        })
    }

    pub fn wand(image: &RgbaImage, point: Pos2, tolerance: u8) -> Option<Self> {
        let start = (point.x as u32, point.y as u32);
        let color = image.get_pixel_checked(start.0, start.1)?;
        let mut mask = image::GrayImage::new(image.width(), image.height());
        let mut queue = std::collections::VecDeque::from([start]);
        mask.put_pixel(start.0, start.1, image::Luma([255]));
        let mut bounds = Rect::NOTHING;
        while let Some((x, y)) = queue.pop_front() {
            bounds.extend_with(egui::pos2(x as f32, y as f32));
            bounds.extend_with(egui::pos2((x + 1) as f32, (y + 1) as f32));
            for (nx, ny) in [
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x, y.wrapping_sub(1)),
                (x, y + 1),
            ] {
                let Some(value) = mask.get_pixel_mut_checked(nx, ny) else {
                    continue;
                };
                if value[0] != 0 {
                    continue;
                }
                let matches = image
                    .get_pixel(nx, ny)
                    .0
                    .iter()
                    .zip(color.0)
                    .all(|(a, b)| a.abs_diff(b) <= tolerance);
                value[0] = if matches { 255 } else { 1 };
                if matches {
                    queue.push_back((nx, ny));
                }
            }
        }
        Some(Self {
            bounds,
            ellipse: false,
            detail: Some(SelectionDetail::Pixels(mask)),
        })
    }
}

fn polygon_contains(points: &[Pos2], point: Pos2) -> bool {
    let mut inside = false;
    for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
        if (a.y > point.y) != (b.y > point.y)
            && point.x < a.x + (point.y - a.y) * (b.x - a.x) / (b.y - a.y)
        {
            inside = !inside;
        }
    }
    inside
}

pub(super) struct Stroke<'a> {
    pub original: &'a RgbaImage,
    pub layer_origin: Pos2,
    pub selection: Option<&'a Selection>,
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
    fn wand_selects_only_connected_pixels_within_tolerance() {
        let mut image = RgbaImage::from_pixel(4, 1, Rgba([20, 20, 20, 255]));
        image.put_pixel(1, 0, Rgba([23, 20, 20, 255]));
        image.put_pixel(2, 0, Rgba([27, 20, 20, 255]));
        let selection = Selection::wand(&image, egui::pos2(0.5, 0.5), 4).unwrap();
        assert!(selection.contains(egui::pos2(1.5, 0.5)));
        assert!(!selection.contains(egui::pos2(2.5, 0.5)));
        assert!(!selection.contains(egui::pos2(3.5, 0.5)));
    }

    #[test]
    fn lasso_excludes_pixels_outside_the_polygon() {
        let selection = Selection::lasso(&[
            egui::pos2(0.0, 0.0),
            egui::pos2(4.0, 0.0),
            egui::pos2(0.0, 4.0),
        ])
        .unwrap();
        assert!(selection.contains(egui::pos2(1.0, 1.0)));
        assert!(!selection.contains(egui::pos2(3.0, 3.0)));
    }

    #[test]
    fn clone_respects_canvas_selection_and_layer_offset() {
        let mut image = RgbaImage::from_pixel(5, 5, Rgba([0, 0, 0, 255]));
        image.put_pixel(0, 0, Rgba([200, 0, 0, 255]));
        let original = image.clone();
        let selection = Selection {
            bounds: Rect::from_min_max(egui::pos2(12.0, 22.0), egui::pos2(13.0, 23.0)),
            ellipse: false,
            detail: None,
        };
        let stroke = Stroke {
            original: &original,
            layer_origin: egui::pos2(10.0, 20.0),
            selection: Some(&selection),
            radius: 3.0,
            clone_offset: Some(egui::vec2(-2.0, -2.0)),
        };
        stroke.dab(&mut image, egui::pos2(12.5, 22.5));
        assert_eq!(image.get_pixel(2, 2).0, [170, 0, 0, 255]);
        assert_eq!(image.get_pixel(1, 2).0, [0, 0, 0, 255]);
    }
}
