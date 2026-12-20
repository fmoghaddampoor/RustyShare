//! Framework-agnostic region-shape helpers shared by capture overlays and tools.

use crate::capture::CaptureRect;
use image::RgbaImage;

/// Shape mode used when capturing a non-rectangular screen region.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RegionShape {
    #[default]
    Rectangle,
    Ellipse,
    Freehand,
    Polygon,
}

impl RegionShape {
    /// Short button label.
    pub fn label(self) -> &'static str {
        match self {
            RegionShape::Rectangle => "Rect",
            RegionShape::Ellipse => "Ellipse",
            RegionShape::Freehand => "Freehand",
            RegionShape::Polygon => "Polygon",
        }
    }
}

/// Computes the screen bounding box covering a sequence of virtual-relative drag points.
pub fn bounding_rect_from_points(pts: &[[f32; 2]], virt_x: i32, virt_y: i32) -> Option<CaptureRect> {
    if pts.len() < 2 {
        return None;
    }
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;
    for &[px, py] in pts {
        min_x = min_x.min(px);
        min_y = min_y.min(py);
        max_x = max_x.max(px);
        max_y = max_y.max(py);
    }
    let w = (max_x - min_x).round().max(4.0) as u32;
    let h = (max_y - min_y).round().max(4.0) as u32;
    Some(CaptureRect::new(
        virt_x + min_x.floor() as i32,
        virt_y + min_y.floor() as i32,
        w,
        h,
    ))
}

/// Clears alpha outside an ellipse, freehand lasso, or polygon region.
pub fn mask_image_to_shape(img: &mut RgbaImage, shape: RegionShape, poly_local: &[[f32; 2]]) {
    let w = img.width();
    let h = img.height();
    match shape {
        RegionShape::Rectangle => {}
        RegionShape::Ellipse => {
            let rx = (w as f32 * 0.5).max(1.0);
            let ry = (h as f32 * 0.5).max(1.0);
            for y in 0..h {
                let dy = (y as f32 + 0.5 - ry) / ry;
                for x in 0..w {
                    let dx = (x as f32 + 0.5 - rx) / rx;
                    if dx * dx + dy * dy > 1.0 {
                        img.put_pixel(x, y, image::Rgba([0, 0, 0, 0]));
                    }
                }
            }
        }
        RegionShape::Freehand | RegionShape::Polygon => {
            if poly_local.len() < 3 {
                return;
            }
            for y in 0..h {
                let py = y as f32 + 0.5;
                for x in 0..w {
                    let px = x as f32 + 0.5;
                    if !point_in_polygon(px, py, poly_local) {
                        img.put_pixel(x, y, image::Rgba([0, 0, 0, 0]));
                    }
                }
            }
        }
    }
}

fn point_in_polygon(px: f32, py: f32, poly: &[[f32; 2]]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let xi = poly[i][0];
        let yi = poly[i][1];
        let xj = poly[j][0];
        let yj = poly[j][1];
        let intersect = ((yi > py) != (yj > py))
            && (px < (xj - xi) * (py - yi) / ((yj - yi) + 1e-6) + xi);
        if intersect {
            inside = !inside;
        }
        j = i;
    }
    inside
}
