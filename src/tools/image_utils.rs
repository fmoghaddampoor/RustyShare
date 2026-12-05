use crate::editor::rasterizer::draw_text_onto_rgba;
use image::{imageops, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Corner anchor used for watermark layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WatermarkCorner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
    Center,
}

impl WatermarkCorner {
    /// Human-readable label.
    pub fn label(self) -> &'static str {
        match self {
            WatermarkCorner::TopLeft => "Top Left",
            WatermarkCorner::TopRight => "Top Right",
            WatermarkCorner::BottomLeft => "Bottom Left",
            WatermarkCorner::BottomRight => "Bottom Right",
            WatermarkCorner::Center => "Center",
        }
    }

    /// All corner choices.
    pub fn all() -> &'static [WatermarkCorner] {
        &[
            WatermarkCorner::TopLeft,
            WatermarkCorner::TopRight,
            WatermarkCorner::BottomLeft,
            WatermarkCorner::BottomRight,
            WatermarkCorner::Center,
        ]
    }
}

/// Composable stackable ShareX-style image effect layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImageEffectLayer {
    BrightnessContrast {
        brightness: i32,
        contrast: f32,
    },
    Grayscale,
    Invert,
    Sepia,
    Sharpen {
        amount: f32,
    },
    Blur {
        sigma: f32,
    },
    TextWatermark {
        text: String,
        font_size: f32,
        color: [u8; 4],
        corner: WatermarkCorner,
        margin: u32,
    },
    TornEdges {
        depth: u32,
        wavelength: u32,
    },
    Reflection {
        height_pct: u32,
        opacity: f32,
        gap_px: u32,
    },
    GradientBackground {
        padding_px: u32,
        top_color: [u8; 4],
        bottom_color: [u8; 4],
    },
    AutoCrop {
        tolerance: u8,
    },
    Colorize {
        color: [u8; 4],
        strength: f32,
    },
    HueSaturation {
        hue_deg: f32,
        saturation_pct: f32,
        lightness_pct: f32,
    },
    Gamma {
        gamma: f32,
    },
    Pixelate {
        block_size: u32,
    },
    Outline {
        thickness: u32,
        color: [u8; 4],
    },
    Skew {
        horiz_deg: f32,
        vert_deg: f32,
        bg: [u8; 4],
    },
    Polaroid {
        caption: String,
        border_px: u32,
        bottom_px: u32,
    },
    Slice {
        min_slice_px: u32,
        max_shift_px: i32,
    },
    Checkerboard {
        tile_px: u32,
        color_a: [u8; 4],
        color_b: [u8; 4],
    },
    CanvasResize {
        width: u32,
        height: u32,
        anchor: WatermarkCorner,
        bg: [u8; 4],
    },
    ImageWatermark {
        image_path: PathBuf,
        scale_pct: u32,
        opacity: u8,
        corner: WatermarkCorner,
        margin: u32,
    },
    ReplaceColor { from: [u8; 4], to: [u8; 4], tolerance: u8 },
    Vignette { strength: f32 },
    RemoveBackground { tolerance: u8 },
    PerspectiveWarp { corners: [[f32; 2]; 4] },
}

impl ImageEffectLayer {
    /// Short human-readable summary of this effect layer.
    pub fn label(&self) -> String {
        match self {
            ImageEffectLayer::BrightnessContrast { brightness, contrast } => {
                format!("Brightness/Contrast ({brightness:+}, {contrast:+.1})")
            }
            ImageEffectLayer::Grayscale => "Grayscale".to_string(),
            ImageEffectLayer::Invert => "Invert Colors".to_string(),
            ImageEffectLayer::Sepia => "Sepia Tone".to_string(),
            ImageEffectLayer::Sharpen { amount } => format!("Sharpen ({amount:.1})"),
            ImageEffectLayer::Blur { sigma } => format!("Gaussian Blur ({sigma:.1})"),
            ImageEffectLayer::TextWatermark { text, corner, .. } => {
                format!("Watermark \"{text}\" ({})", corner.label())
            }
            ImageEffectLayer::TornEdges { depth, .. } => format!("Torn Edges ({depth}px)"),
            ImageEffectLayer::Reflection { height_pct, .. } => format!("Reflection ({height_pct}%)"),
            ImageEffectLayer::GradientBackground { padding_px, .. } => {
                format!("Gradient Canvas (+{padding_px}px)")
            }
            ImageEffectLayer::AutoCrop { tolerance } => format!("Auto-Crop (tol {tolerance})"),
            ImageEffectLayer::Colorize { strength, .. } => format!("Colorize ({:.0}%)", strength * 100.0),
            ImageEffectLayer::HueSaturation { hue_deg, saturation_pct, .. } => {
                format!("HSL ({hue_deg:+.0}°, {saturation_pct:+.0}%)")
            }
            ImageEffectLayer::Gamma { gamma } => format!("Gamma ({gamma:.2})"),
            ImageEffectLayer::Pixelate { block_size } => format!("Pixelate ({block_size}px)"),
            ImageEffectLayer::Outline { thickness, .. } => format!("Outline ({thickness}px)"),
            ImageEffectLayer::Skew { horiz_deg, vert_deg, .. } => {
                format!("Skew ({horiz_deg:+.1}°, {vert_deg:+.1}°)")
            }
            ImageEffectLayer::Polaroid { border_px, .. } => format!("Polaroid Frame ({border_px}px)"),
            ImageEffectLayer::Slice { min_slice_px, max_shift_px } => {
                format!("Glitch Slice ({min_slice_px}px, ±{max_shift_px}px)")
            }
            ImageEffectLayer::Checkerboard { tile_px, .. } => format!("Checkerboard ({tile_px}px)"),
            ImageEffectLayer::CanvasResize { width, height, anchor, .. } => {
                format!("Canvas Resize ({width}×{height} {})", anchor.label())
            }
            ImageEffectLayer::ImageWatermark { scale_pct, corner, .. } => {
                format!("Logo Watermark ({scale_pct}% {})", corner.label())
            }
            ImageEffectLayer::ReplaceColor { .. } => "Replace Color".to_string(),
            ImageEffectLayer::Vignette { .. } => "Vignette".to_string(),
            ImageEffectLayer::RemoveBackground { .. } => "Remove Background".to_string(),
            ImageEffectLayer::PerspectiveWarp { .. } => "Perspective Warp".to_string(),
        }
    }
}

/// Named exportable/importable effect preset (`.sxie` compatible JSON).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NamedEffectPreset {
    pub name: String,
    pub base: ImageEffectPreset,
    pub layers: Vec<ImageEffectLayer>,
}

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

/// Automatically trims uniform solid borders around `image` within per-channel `tolerance`.
pub fn auto_crop_image(image: &RgbaImage, tolerance: u8) -> RgbaImage {
    let w = image.width();
    let h = image.height();
    if w < 4 || h < 4 {
        return image.clone();
    }
    let bg = image.get_pixel(0, 0).0;
    let is_bg = |p: [u8; 4]| -> bool {
        (p[0] as i16 - bg[0] as i16).unsigned_abs() <= tolerance as u16
            && (p[1] as i16 - bg[1] as i16).unsigned_abs() <= tolerance as u16
            && (p[2] as i16 - bg[2] as i16).unsigned_abs() <= tolerance as u16
            && (p[3] as i16 - bg[3] as i16).unsigned_abs() <= tolerance as u16
    };

    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    for y in 0..h {
        for x in 0..w {
            if !is_bg(image.get_pixel(x, y).0) {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if min_x > max_x || min_y > max_y {
        return image.clone();
    }
    let cw = (max_x - min_x + 1).max(1);
    let ch = (max_y - min_y + 1).max(1);
    imageops::crop_imm(image, min_x, min_y, cw, ch).to_image()
}

/// Applies a single `ImageEffectLayer` onto `image` returning the processed image.
pub fn apply_effect_layer(image: &RgbaImage, layer: &ImageEffectLayer) -> RgbaImage {
    match layer {
        ImageEffectLayer::RemoveBackground { tolerance } => remove_border_background(image, *tolerance),
        ImageEffectLayer::PerspectiveWarp { corners } => warp_perspective(image, *corners),
        ImageEffectLayer::ReplaceColor { from, to, tolerance } => {
            let tolerance = i32::from(*tolerance).pow(2) * 3;
            RgbaImage::from_fn(image.width(), image.height(), |x, y| {
                let pixel = image.get_pixel(x, y);
                let distance: i32 = (0..3).map(|channel| {
                    (i32::from(pixel[channel]) - i32::from(from[channel])).pow(2)
                }).sum();
                if distance <= tolerance {
                    Rgba([to[0], to[1], to[2], (u16::from(pixel[3]) * u16::from(to[3]) / 255) as u8])
                } else {
                    *pixel
                }
            })
        }
        ImageEffectLayer::Vignette { strength } => {
            let (width, height) = image.dimensions();
            RgbaImage::from_fn(width, height, |x, y| {
                let mut pixel = *image.get_pixel(x, y);
                let nx = (2.0 * x as f32 + 1.0) / width as f32 - 1.0;
                let ny = (2.0 * y as f32 + 1.0) / height as f32 - 1.0;
                let edge = ((nx * nx + ny * ny) * 0.5).clamp(0.0, 1.0);
                let gain = 1.0 - strength.clamp(0.0, 1.0) * edge;
                for rgb in &mut pixel.0[..3] {
                    *rgb = (f32::from(*rgb) * gain).round() as u8;
                }
                pixel
            })
        }
        ImageEffectLayer::BrightnessContrast { brightness, contrast } => {
            let mut out = imageops::brighten(image, (*brightness).clamp(-100, 100));
            if contrast.abs() > 0.01 {
                out = imageops::contrast(&out, (*contrast).clamp(-80.0, 80.0));
            }
            out
        }
        ImageEffectLayer::Grayscale => {
            let mut out = image.clone();
            for p in out.pixels_mut() {
                let lum = (0.299 * p.0[0] as f32 + 0.587 * p.0[1] as f32 + 0.114 * p.0[2] as f32)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                p.0[0] = lum;
                p.0[1] = lum;
                p.0[2] = lum;
            }
            out
        }
        ImageEffectLayer::Invert => {
            let mut out = image.clone();
            imageops::invert(&mut out);
            out
        }
        ImageEffectLayer::Sepia => {
            let mut out = image.clone();
            for p in out.pixels_mut() {
                let r = p.0[0] as f32;
                let g = p.0[1] as f32;
                let b = p.0[2] as f32;
                p.0[0] = (0.393 * r + 0.769 * g + 0.189 * b).min(255.0) as u8;
                p.0[1] = (0.349 * r + 0.686 * g + 0.168 * b).min(255.0) as u8;
                p.0[2] = (0.272 * r + 0.534 * g + 0.131 * b).min(255.0) as u8;
            }
            out
        }
        ImageEffectLayer::Sharpen { amount } => {
            let strength = amount.clamp(0.2, 3.0);
            let blurred = imageops::blur(image, 1.2);
            let mut out = image.clone();
            for (dst, blur_px) in out.pixels_mut().zip(blurred.pixels()) {
                for ch in 0..3 {
                    let orig = dst.0[ch] as f32;
                    let diff = orig - blur_px.0[ch] as f32;
                    dst.0[ch] = (orig + diff * strength).clamp(0.0, 255.0) as u8;
                }
            }
            out
        }
        ImageEffectLayer::Blur { sigma } => imageops::blur(image, sigma.clamp(0.3, 24.0)),
        ImageEffectLayer::TextWatermark {
            text,
            font_size,
            color,
            corner,
            margin,
        } => {
            let mut out = image.clone();
            if text.trim().is_empty() {
                return out;
            }
            let fs = font_size.clamp(10.0, 96.0);
            let est_w = (text.chars().count().max(1) as f32) * fs * 0.56 + 12.0;
            let est_h = fs * 1.35;
            let m = *margin as f32;
            let w = out.width() as f32;
            let h = out.height() as f32;
            let (tx, ty) = match corner {
                WatermarkCorner::TopLeft => (m, m),
                WatermarkCorner::TopRight => ((w - est_w - m).max(4.0), m),
                WatermarkCorner::BottomLeft => (m, (h - est_h - m).max(4.0)),
                WatermarkCorner::BottomRight => ((w - est_w - m).max(4.0), (h - est_h - m).max(4.0)),
                WatermarkCorner::Center => (((w - est_w) * 0.5).max(4.0), ((h - est_h) * 0.5).max(4.0)),
            };
            let shadow_alpha = ((color[3] as f32) * 0.55).round() as u8;
            draw_text_onto_rgba(&mut out, tx + 1.5, ty + 1.5, text, [0, 0, 0, shadow_alpha], fs, false);
            draw_text_onto_rgba(&mut out, tx, ty, text, *color, fs, false);
            out
        }
        ImageEffectLayer::TornEdges { depth, wavelength } => {
            let mut out = image.clone();
            let d = (*depth).clamp(2, 24) as f32;
            let wl = (*wavelength).clamp(6, 80) as f32;
            let w = out.width();
            let h = out.height();
            for y in 0..h {
                let left_cut = (((y as f32 / wl) * std::f32::consts::TAU).sin() * 0.5 + 0.5) * d;
                let right_cut = (((y as f32 / wl + 1.3) * std::f32::consts::TAU).sin() * 0.5 + 0.5) * d;
                for x in 0..w {
                    if (x as f32) < left_cut || (x as f32) > (w as f32 - 1.0 - right_cut) {
                        out.put_pixel(x, y, Rgba([0, 0, 0, 0]));
                    }
                }
            }
            for x in 0..w {
                let top_cut = (((x as f32 / wl + 0.7) * std::f32::consts::TAU).sin() * 0.5 + 0.5) * d;
                let bot_cut = (((x as f32 / wl + 2.1) * std::f32::consts::TAU).sin() * 0.5 + 0.5) * d;
                for y in 0..h {
                    if (y as f32) < top_cut || (y as f32) > (h as f32 - 1.0 - bot_cut) {
                        out.put_pixel(x, y, Rgba([0, 0, 0, 0]));
                    }
                }
            }
            out
        }
        ImageEffectLayer::Reflection {
            height_pct,
            opacity,
            gap_px,
        } => {
            let w = image.width();
            let h = image.height();
            let ref_h = ((h as f32 * (*height_pct).clamp(5, 60) as f32) / 100.0).round().max(4.0) as u32;
            let gap = (*gap_px).min(24);
            let mut out = RgbaImage::from_pixel(w, h + gap + ref_h, Rgba([0, 0, 0, 0]));
            imageops::overlay(&mut out, image, 0, 0);
            let max_op = opacity.clamp(0.05, 0.9);
            for ry in 0..ref_h {
                let src_y = h.saturating_sub(1 + ry);
                let fade = 1.0 - (ry as f32 / ref_h as f32);
                let alpha_scale = max_op * fade * fade;
                for x in 0..w {
                    let mut px = image.get_pixel(x, src_y).0;
                    px[3] = ((px[3] as f32) * alpha_scale).round().clamp(0.0, 255.0) as u8;
                    out.put_pixel(x, h + gap + ry, Rgba(px));
                }
            }
            out
        }
        ImageEffectLayer::GradientBackground {
            padding_px,
            top_color,
            bottom_color,
        } => {
            let pad = (*padding_px).clamp(4, 160);
            let out_w = image.width() + pad * 2;
            let out_h = image.height() + pad * 2;
            let mut out = RgbaImage::new(out_w, out_h);
            for y in 0..out_h {
                let t = y as f32 / (out_h.saturating_sub(1).max(1) as f32);
                let r = (top_color[0] as f32 * (1.0 - t) + bottom_color[0] as f32 * t).round() as u8;
                let g = (top_color[1] as f32 * (1.0 - t) + bottom_color[1] as f32 * t).round() as u8;
                let b = (top_color[2] as f32 * (1.0 - t) + bottom_color[2] as f32 * t).round() as u8;
                let a = (top_color[3] as f32 * (1.0 - t) + bottom_color[3] as f32 * t).round() as u8;
                for x in 0..out_w {
                    out.put_pixel(x, y, Rgba([r, g, b, a]));
                }
            }
            imageops::overlay(&mut out, image, pad as i64, pad as i64);
            out
        }
        ImageEffectLayer::AutoCrop { tolerance } => auto_crop_image(image, *tolerance),
        ImageEffectLayer::Colorize { color, strength } => {
            let s = strength.clamp(0.0, 1.0);
            let mut out = image.clone();
            for p in out.pixels_mut() {
                let lum = (0.299 * p.0[0] as f32 + 0.587 * p.0[1] as f32 + 0.114 * p.0[2] as f32) / 255.0;
                for c in 0..3 {
                    let tinted = (color[c] as f32) * lum;
                    p.0[c] = ((p.0[c] as f32) * (1.0 - s) + tinted * s).round().clamp(0.0, 255.0) as u8;
                }
            }
            out
        }
        ImageEffectLayer::HueSaturation {
            hue_deg,
            saturation_pct,
            lightness_pct,
        } => {
            let mut out = image.clone();
            for p in out.pixels_mut() {
                let (h, s, l) = crate::tools::rgb_to_hsl([p.0[0], p.0[1], p.0[2]]);
                let nh = (h + hue_deg).rem_euclid(360.0);
                let ns = (s + saturation_pct).clamp(0.0, 100.0);
                let nl = (l + lightness_pct).clamp(0.0, 100.0);
                let rgb = crate::tools::hsl_to_rgb(nh, ns, nl);
                p.0[0] = rgb[0];
                p.0[1] = rgb[1];
                p.0[2] = rgb[2];
            }
            out
        }
        ImageEffectLayer::Gamma { gamma } => {
            let inv = 1.0 / gamma.clamp(0.1, 5.0);
            let mut lut = [0u8; 256];
            for (i, slot) in lut.iter_mut().enumerate() {
                *slot = ((i as f32 / 255.0).powf(inv) * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            let mut out = image.clone();
            for p in out.pixels_mut() {
                p.0[0] = lut[p.0[0] as usize];
                p.0[1] = lut[p.0[1] as usize];
                p.0[2] = lut[p.0[2] as usize];
            }
            out
        }
        ImageEffectLayer::Pixelate { block_size } => {
            let mut out = image.clone();
            crate::editor::apply_pixelate(&mut out, 0.0, 0.0, image.width() as f32, image.height() as f32, (*block_size).clamp(2, 64));
            out
        }
        ImageEffectLayer::Outline { thickness, color } => {
            let t = (*thickness).clamp(1, 32);
            let w = image.width();
            let h = image.height();
            let mut out = RgbaImage::from_pixel(w, h, Rgba([0, 0, 0, 0]));
            let r_i = t as i32;
            for y in 0..h {
                for x in 0..w {
                    let cur = image.get_pixel(x, y).0;
                    if cur[3] > 20 {
                        out.put_pixel(x, y, Rgba(cur));
                        continue;
                    }
                    let mut hit = false;
                    'outer: for dy in -r_i..=r_i {
                        for dx in -r_i..=r_i {
                            if dx * dx + dy * dy > r_i * r_i {
                                continue;
                            }
                            let sx = x as i32 + dx;
                            let sy = y as i32 + dy;
                            if sx >= 0 && sy >= 0 && (sx as u32) < w && (sy as u32) < h {
                                if image.get_pixel(sx as u32, sy as u32).0[3] > 20 {
                                    hit = true;
                                    break 'outer;
                                }
                            }
                        }
                    }
                    if hit {
                        out.put_pixel(x, y, Rgba(*color));
                    }
                }
            }
            out
        }
        ImageEffectLayer::Skew {
            horiz_deg,
            vert_deg,
            bg,
        } => {
            let kx = horiz_deg.clamp(-45.0, 45.0).to_radians().tan();
            let ky = vert_deg.clamp(-45.0, 45.0).to_radians().tan();
            let w = image.width();
            let h = image.height();
            let extra_x = ((h as f32) * kx.abs()).ceil() as u32;
            let extra_y = ((w as f32) * ky.abs()).ceil() as u32;
            let out_w = (w + extra_x).max(1);
            let out_h = (h + extra_y).max(1);
            let off_x = if kx < 0.0 { extra_x as f32 } else { 0.0 };
            let off_y = if ky < 0.0 { extra_y as f32 } else { 0.0 };
            let mut out = RgbaImage::from_pixel(out_w, out_h, Rgba(*bg));
            for y in 0..h {
                for x in 0..w {
                    let dx = ((x as f32) + kx * (y as f32) + off_x).round() as i32;
                    let dy = ((y as f32) + ky * (x as f32) + off_y).round() as i32;
                    if dx >= 0 && dy >= 0 && (dx as u32) < out_w && (dy as u32) < out_h {
                        out.put_pixel(dx as u32, dy as u32, *image.get_pixel(x, y));
                    }
                }
            }
            out
        }
        ImageEffectLayer::Polaroid {
            caption,
            border_px,
            bottom_px,
        } => {
            let b = (*border_px).clamp(4, 80);
            let bot = (*bottom_px).clamp(b, 160);
            let out_w = image.width() + b * 2;
            let out_h = image.height() + b + bot;
            let mut out = RgbaImage::from_pixel(out_w, out_h, Rgba([248, 248, 245, 255]));
            imageops::overlay(&mut out, image, b as i64, b as i64);
            if !caption.trim().is_empty() {
                let ty = (image.height() + b + bot / 3) as f32;
                draw_text_onto_rgba(&mut out, b as f32, ty, caption.trim(), [40, 44, 52, 255], 18.0, false);
            }
            out
        }
        ImageEffectLayer::Slice {
            min_slice_px,
            max_shift_px,
        } => {
            let slice_h = (*min_slice_px).clamp(4, 120);
            let shift_mag = (*max_shift_px).clamp(-80, 80);
            let w = image.width();
            let h = image.height();
            let mut out = RgbaImage::from_pixel(w, h, Rgba([0, 0, 0, 0]));
            let mut band = 0i32;
            for y in 0..h {
                if y % slice_h == 0 {
                    band = band.wrapping_add(1);
                }
                let shift = if shift_mag == 0 {
                    0
                } else {
                    (((band * 73) % 7) - 3) * shift_mag / 3
                };
                for x in 0..w {
                    let sx = (x as i32 - shift).clamp(0, w as i32 - 1) as u32;
                    out.put_pixel(x, y, *image.get_pixel(sx, y));
                }
            }
            out
        }
        ImageEffectLayer::Checkerboard {
            tile_px,
            color_a,
            color_b,
        } => {
            let tile = (*tile_px).clamp(4, 128);
            let w = image.width();
            let h = image.height();
            let mut out = RgbaImage::new(w, h);
            for y in 0..h {
                for x in 0..w {
                    let even = ((x / tile) + (y / tile)) % 2 == 0;
                    let bg = if even { color_a } else { color_b };
                    out.put_pixel(x, y, Rgba(*bg));
                }
            }
            imageops::overlay(&mut out, image, 0, 0);
            out
        }
        ImageEffectLayer::CanvasResize {
            width,
            height,
            anchor,
            bg,
        } => {
            let cw = (*width).clamp(1, 8192);
            let ch = (*height).clamp(1, 8192);
            let iw = image.width() as i64;
            let ih = image.height() as i64;
            let (ox, oy) = match anchor {
                WatermarkCorner::TopLeft => (0i64, 0i64),
                WatermarkCorner::TopRight => (cw as i64 - iw, 0),
                WatermarkCorner::BottomLeft => (0, ch as i64 - ih),
                WatermarkCorner::BottomRight => (cw as i64 - iw, ch as i64 - ih),
                WatermarkCorner::Center => ((cw as i64 - iw) / 2, (ch as i64 - ih) / 2),
            };
            let mut out = RgbaImage::from_pixel(cw, ch, Rgba(*bg));
            imageops::overlay(&mut out, image, ox, oy);
            out
        }
        ImageEffectLayer::ImageWatermark {
            image_path,
            scale_pct,
            opacity,
            corner,
            margin,
        } => {
            let mut out = image.clone();
            let Ok(logo_dyn) = image::open(image_path) else {
                return out;
            };
            let logo_rgba = logo_dyn.to_rgba8();
            let target_w = ((image.width() as f32) * ((*scale_pct).clamp(5, 80) as f32 / 100.0))
                .round()
                .max(8.0) as u32;
            let ratio = target_w as f32 / (logo_rgba.width().max(1) as f32);
            let target_h = (logo_rgba.height() as f32 * ratio).round().max(8.0) as u32;
            let mut scaled = imageops::resize(&logo_rgba, target_w, target_h, imageops::FilterType::Lanczos3);
            let op = *opacity as f32 / 255.0;
            for p in scaled.pixels_mut() {
                p.0[3] = ((p.0[3] as f32) * op).round().clamp(0.0, 255.0) as u8;
            }
            let m = *margin as i64;
            let (lx, ly) = match corner {
                WatermarkCorner::TopLeft => (m, m),
                WatermarkCorner::TopRight => ((image.width() as i64 - target_w as i64 - m).max(0), m),
                WatermarkCorner::BottomLeft => (m, (image.height() as i64 - target_h as i64 - m).max(0)),
                WatermarkCorner::BottomRight => (
                    (image.width() as i64 - target_w as i64 - m).max(0),
                    (image.height() as i64 - target_h as i64 - m).max(0),
                ),
                WatermarkCorner::Center => (
                    ((image.width() as i64 - target_w as i64) / 2).max(0),
                    ((image.height() as i64 - target_h as i64) / 2).max(0),
                ),
            };
            imageops::overlay(&mut out, &scaled, lx, ly);
            out
        }
    }
}

fn remove_border_background(image: &RgbaImage, tolerance: u8) -> RgbaImage {
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return image.clone();
    }
    let colors = [(0, 0), (width - 1, 0), (0, height - 1), (width - 1, height - 1)]
        .map(|(x, y)| *image.get_pixel(x, y));
    let threshold = i32::from(tolerance).pow(2) * 3;
    let mut result = image.clone();
    let mut visited = vec![false; width as usize * height as usize];
    let mut queue = std::collections::VecDeque::new();
    let mut visit = |x: u32, y: u32, queue: &mut std::collections::VecDeque<(u32, u32)>| {
        let index = y as usize * width as usize + x as usize;
        if visited[index] {
            return;
        }
        visited[index] = true;
        let pixel = image.get_pixel(x, y);
        if pixel[3] == 0 || colors.iter().any(|color| {
            (0..3).map(|channel| (i32::from(pixel[channel]) - i32::from(color[channel])).pow(2)).sum::<i32>() <= threshold
        }) {
            queue.push_back((x, y));
        }
    };
    for x in 0..width {
        visit(x, 0, &mut queue);
        visit(x, height - 1, &mut queue);
    }
    for y in 0..height {
        visit(0, y, &mut queue);
        visit(width - 1, y, &mut queue);
    }
    while let Some((x, y)) = queue.pop_front() {
        result.get_pixel_mut(x, y)[3] = 0;
        if x > 0 { visit(x - 1, y, &mut queue); }
        if y > 0 { visit(x, y - 1, &mut queue); }
        if x + 1 < width { visit(x + 1, y, &mut queue); }
        if y + 1 < height { visit(x, y + 1, &mut queue); }
    }
    result
}

fn warp_perspective(image: &RgbaImage, corners: [[f32; 2]; 4]) -> RgbaImage {
    let [[x0, y0], [x1, y1], [x2, y2], [x3, y3]] = corners.map(|point| point.map(|value| value.clamp(0.0, 1.0)));
    let dx1 = x1 - x2;
    let dx2 = x3 - x2;
    let dy1 = y1 - y2;
    let dy2 = y3 - y2;
    let determinant = dx1 * dy2 - dx2 * dy1;
    if determinant.abs() < 0.0001 || image.width() < 2 || image.height() < 2 {
        return image.clone();
    }
    let dx3 = x0 - x1 + x2 - x3;
    let dy3 = y0 - y1 + y2 - y3;
    let g = (dx3 * dy2 - dx2 * dy3) / determinant;
    let h = (dx1 * dy3 - dx3 * dy1) / determinant;
    let a = x1 - x0 + g * x1;
    let b = x3 - x0 + h * x3;
    let d = y1 - y0 + g * y1;
    let e = y3 - y0 + h * y3;
    let max_x = (image.width() - 1) as f32;
    let max_y = (image.height() - 1) as f32;
    RgbaImage::from_fn(image.width(), image.height(), |x, y| {
        let x = x as f32 / max_x;
        let y = y as f32 / max_y;
        let m = a - g * x;
        let n = b - h * x;
        let p = d - g * y;
        let q = e - h * y;
        let divisor = m * q - n * p;
        let u = ((x - x0) * q - (y - y0) * n) / divisor;
        let v = (m * (y - y0) - p * (x - x0)) / divisor;
        if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
            *image.get_pixel((u * max_x).round() as u32, (v * max_y).round() as u32)
        } else {
            Rgba([0; 4])
        }
    })
}

/// Runs the stackable `layers` followed by the `base` preset (when `base.enabled` is true).
pub fn apply_effect_stack(
    image: &RgbaImage,
    base: &ImageEffectPreset,
    layers: &[ImageEffectLayer],
) -> RgbaImage {
    let mut current = image.clone();
    for layer in layers {
        current = apply_effect_layer(&current, layer);
    }
    if base.enabled {
        current = apply_effect_preset(&current, base);
    }
    current
}
