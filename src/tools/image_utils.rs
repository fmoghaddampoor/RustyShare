use image::{imageops, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

/// Layout direction for combining multiple screenshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombineDirection {
    Horizontal,
    Vertical,
}

/// Persisted ShareX-style automatic post-capture image effect preset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageEffectPreset {
    pub enabled: bool,
    pub border_px: u32,
    pub border_color: [u8; 4],
    pub padding_px: u32,
    pub shadow_px: u32,
    pub corner_radius_px: u32,
    pub max_width: u32,
}

impl Default for ImageEffectPreset {
    fn default() -> Self {
        Self {
            enabled: false,
            border_px: 2,
            border_color: [47, 124, 246, 255],
            padding_px: 18,
            shadow_px: 12,
            corner_radius_px: 8,
            max_width: 0,
        }
    }
}

/// Stitches `images` side-by-side (`Horizontal`) or stacked (`Vertical`) with optional spacing.
pub fn combine_images(
    images: &[RgbaImage],
    direction: CombineDirection,
    spacing: u32,
    bg: [u8; 4],
) -> Result<RgbaImage, String> {
    if images.is_empty() {
        return Err("Select at least one image to combine".to_string());
    }
    let gap = spacing.min(120);
    let gaps = gap * (images.len().saturating_sub(1) as u32);
    let (out_w, out_h) = match direction {
        CombineDirection::Horizontal => {
            let w = images.iter().map(|i| i.width()).sum::<u32>() + gaps;
            let h = images.iter().map(|i| i.height()).max().unwrap_or(1);
            (w.max(1), h.max(1))
        }
        CombineDirection::Vertical => {
            let w = images.iter().map(|i| i.width()).max().unwrap_or(1);
            let h = images.iter().map(|i| i.height()).sum::<u32>() + gaps;
            (w.max(1), h.max(1))
        }
    };

    let mut out = RgbaImage::from_pixel(out_w, out_h, Rgba(bg));
    let mut cursor = 0i64;
    for img in images {
        match direction {
            CombineDirection::Horizontal => {
                imageops::replace(&mut out, img, cursor, 0);
                cursor += img.width() as i64 + gap as i64;
            }
            CombineDirection::Vertical => {
                imageops::replace(&mut out, img, 0, cursor);
                cursor += img.height() as i64 + gap as i64;
            }
        }
    }
    Ok(out)
}

/// Splits `image` evenly into `rows * cols` rectangular tiles (row-major order).
pub fn split_image_grid(image: &RgbaImage, rows: u32, cols: u32) -> Vec<RgbaImage> {
    let r = rows.clamp(1, 16);
    let c = cols.clamp(1, 16);
    let w = image.width();
    let h = image.height();
    let mut tiles = Vec::with_capacity((r * c) as usize);
    for row in 0..r {
        let y0 = (row * h) / r;
        let y1 = ((row + 1) * h) / r;
        for col in 0..c {
            let x0 = (col * w) / c;
            let x1 = ((col + 1) * w) / c;
            let tw = x1.saturating_sub(x0).max(1);
            let th = y1.saturating_sub(y0).max(1);
            let tile = imageops::crop_imm(image, x0, y0, tw, th).to_image();
            tiles.push(tile);
        }
    }
    tiles
}

/// Scales `image` down proportionally to fit within `max_w x max_h` (never upscaling).
pub fn create_thumbnail_image(image: &RgbaImage, max_w: u32, max_h: u32) -> RgbaImage {
    let mw = max_w.max(16);
    let mh = max_h.max(16);
    imageops::thumbnail(image, mw, mh)
}

/// Applies ShareX-style resize, rounded corners, border, outer padding, and drop shadow.
pub fn apply_effect_preset(image: &RgbaImage, preset: &ImageEffectPreset) -> RgbaImage {
    let mut working = if preset.max_width > 0 && image.width() > preset.max_width {
        let ratio = preset.max_width as f32 / image.width() as f32;
        let new_h = (image.height() as f32 * ratio).round().max(1.0) as u32;
        imageops::resize(image, preset.max_width, new_h, imageops::FilterType::Lanczos3)
    } else {
        image.clone()
    };

    // Mask outer corner pixels cleanly when corner_radius_px > 0
    if preset.corner_radius_px > 0 {
        let r = (preset.corner_radius_px as f32).min((working.width().min(working.height()) as f32) * 0.45);
        let w = working.width();
        let h = working.height();
        let r_int = r.ceil() as u32;
        for y in 0..r_int.min(h) {
            for x in 0..r_int.min(w) {
                let corners = [
                    (x, y, r - 0.5, r - 0.5),
                    (w - 1 - x, y, r - 0.5, r - 0.5),
                    (x, h - 1 - y, r - 0.5, r - 0.5),
                    (w - 1 - x, h - 1 - y, r - 0.5, r - 0.5),
                ];
                let dx = r - (x as f32 + 0.5);
                let dy = r - (y as f32 + 0.5);
                if dx > 0.0 && dy > 0.0 && dx * dx + dy * dy > r * r {
                    for &(cx, cy, _, _) in &corners {
                        if cx < w && cy < h {
                            working.put_pixel(cx, cy, Rgba([0, 0, 0, 0]));
                        }
                    }
                }
            }
        }
    }

    let pad = preset.padding_px.min(120);
    let border = preset.border_px.min(32);
    if pad == 0 && border == 0 {
        return working;
    }

    let iw = working.width();
    let ih = working.height();
    let out_w = iw + (pad + border) * 2;
    let out_h = ih + (pad + border) * 2;
    let mut out = RgbaImage::from_pixel(out_w, out_h, Rgba([26, 29, 36, 255]));

    if preset.shadow_px > 0 && pad >= 2 {
        let sp = preset.shadow_px.min(pad * 2) as i32;
        let bx0 = pad as i32;
        let by0 = pad as i32;
        let bw = (iw + border * 2) as i32;
        let bh = (ih + border * 2) as i32;
        for py in (by0 + 2)..(by0 + bh + sp).min(out_h as i32) {
            for px in (bx0 + 2)..(bx0 + bw + sp).min(out_w as i32) {
                let dx = (px - (bx0 + bw)).max(bx0 - px).max(0);
                let dy = (py - (by0 + bh)).max(by0 - py).max(0);
                let dist = ((dx * dx + dy * dy) as f32).sqrt();
                if dist <= sp as f32 {
                    let a = ((1.0 - dist / (sp as f32 + 1.0)) * 0.45).clamp(0.0, 0.55);
                    let p = out.get_pixel_mut(px as u32, py as u32);
                    p.0[0] = (p.0[0] as f32 * (1.0 - a)) as u8;
                    p.0[1] = (p.0[1] as f32 * (1.0 - a)) as u8;
                    p.0[2] = (p.0[2] as f32 * (1.0 - a)) as u8;
                }
            }
        }
    }

    if border > 0 {
        let bx0 = pad;
        let by0 = pad;
        let bw = iw + border * 2;
        let bh = ih + border * 2;
        for py in by0..by0 + bh {
            for px in bx0..bx0 + bw {
                if px < bx0 + border
                    || px >= bx0 + border + iw
                    || py < by0 + border
                    || py >= by0 + border + ih
                {
                    out.put_pixel(px, py, Rgba(preset.border_color));
                }
            }
        }
    }

    imageops::overlay(&mut out, &working, (pad + border) as i64, (pad + border) as i64);
    out
}