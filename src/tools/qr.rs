use image::{Rgba, RgbaImage};
use qrcode::{Color, QrCode};
use rqrr::PreparedImage;

/// Encodes `text` into a crisp black-on-white RGBA QR code image with a 4-module quiet zone.
pub fn generate_qr_image(text: &str, module_px: u32) -> Result<RgbaImage, String> {
    if text.is_empty() {
        return Err("QR content cannot be empty".to_string());
    }
    let code =
        QrCode::new(text.as_bytes()).map_err(|err| format!("Failed to encode QR code: {err}"))?;
    let grid_w = code.width() as u32;
    let scale = module_px.clamp(2, 32);
    let quiet = 4u32;
    let total_modules = grid_w + quiet * 2;
    let img_dim = total_modules * scale;

    let white = Rgba([255, 255, 255, 255]);
    let dark = Rgba([16, 18, 24, 255]);
    let mut img = RgbaImage::from_pixel(img_dim, img_dim, white);
    let colors = code.to_colors();

    for my in 0..grid_w {
        for mx in 0..grid_w {
            let idx = (my * grid_w + mx) as usize;
            if colors.get(idx) == Some(&Color::Dark) {
                let x0 = (mx + quiet) * scale;
                let y0 = (my + quiet) * scale;
                for py in y0..y0 + scale {
                    for px in x0..x0 + scale {
                        img.put_pixel(px, py, dark);
                    }
                }
            }
        }
    }

    Ok(img)
}

/// Scans `img` for QR codes and returns all decoded UTF-8 payloads.
pub fn decode_qr_from_image(img: &RgbaImage) -> Result<Vec<String>, String> {
    let w = img.width() as usize;
    let h = img.height() as usize;
    if w == 0 || h == 0 {
        return Err("Cannot scan empty image".to_string());
    }

    let mut prepared = PreparedImage::prepare_from_greyscale(w, h, |x, y| {
        let p = img.get_pixel(x as u32, y as u32).0;
        ((p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000) as u8
    });

    let mut payloads = Vec::new();
    for grid in prepared.detect_grids() {
        if let Ok((_meta, content)) = grid.decode() {
            if !content.is_empty() {
                payloads.push(content);
            }
        }
    }

    if payloads.is_empty() {
        Err("No readable QR code found in the selected region".to_string())
    } else {
        Ok(payloads)
    }
}