use crate::capture::save_image_to_file;
use crate::config::ImageFormatSetting;
use crate::editor::model::{Annotation, FontFamilyChoice, StickerKind};
use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use image::{imageops, Rgba, RgbaImage};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform,
};

static SYSTEM_FONT: OnceLock<Option<FontArc>> = OnceLock::new();
static WINDOWS_FONTS: OnceLock<Vec<(String, PathBuf)>> = OnceLock::new();
static CUSTOM_FONT_CACHE: OnceLock<Mutex<HashMap<String, FontArc>>> = OnceLock::new();

/// Enumerates installed `.ttf` / `.otf` fonts under `C:\Windows\Fonts` sorted by display stem.
pub fn enumerate_windows_fonts() -> &'static [(String, PathBuf)] {
    WINDOWS_FONTS
        .get_or_init(|| {
            let mut list: Vec<(String, PathBuf)> = Vec::new();
            let fonts_dir = Path::new(r"C:\Windows\Fonts");
            if let Ok(rd) = std::fs::read_dir(fonts_dir) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    let ext = p
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|s| s.to_ascii_lowercase())
                        .unwrap_or_default();
                    if ext == "ttf" || ext == "otf" {
                        if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                            let label = stem.replace('_', " ");
                            if !label.is_empty() {
                                list.push((label, p));
                            }
                        }
                    }
                }
            }
            list.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));
            list.dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
            list
        })
        .as_slice()
}

fn load_named_windows_font(name: &str) -> Option<FontArc> {
    let cache = CUSTOM_FONT_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(found) = guard.get(name) {
            return Some(found.clone());
        }
    }
    let path = enumerate_windows_fonts()
        .iter()
        .find(|(label, _)| label.eq_ignore_ascii_case(name))
        .map(|(_, p)| p.clone())?;
    let bytes = std::fs::read(&path).ok()?;
    let font = FontArc::try_from_vec(bytes).ok()?;
    if let Ok(mut guard) = cache.lock() {
        guard.insert(name.to_string(), font.clone());
    }
    Some(font)
}

fn load_system_font() -> Option<&'static FontArc> {
    SYSTEM_FONT
        .get_or_init(|| {
            let candidates = [
                r"C:\Windows\Fonts\segoeuib.ttf",
                r"C:\Windows\Fonts\segoeui.ttf",
                r"C:\Windows\Fonts\arialbd.ttf",
                r"C:\Windows\Fonts\arial.ttf",
            ];
            for path in candidates {
                if let Ok(bytes) = std::fs::read(path) {
                    if let Ok(font) = FontArc::try_from_vec(bytes) {
                        return Some(font);
                    }
                }
            }
            None
        })
        .as_ref()
}

fn load_styled_font(family: FontFamilyChoice, bold: bool, italic: bool) -> Option<FontArc> {
    let candidates: &[&str] = match (family, bold, italic) {
        (FontFamilyChoice::SegoeUi, true, true) => &[r"C:\Windows\Fonts\segoeuiz.ttf", r"C:\Windows\Fonts\segoeuib.ttf"],
        (FontFamilyChoice::SegoeUi, true, false) => &[r"C:\Windows\Fonts\segoeuib.ttf", r"C:\Windows\Fonts\segoeui.ttf"],
        (FontFamilyChoice::SegoeUi, false, true) => &[r"C:\Windows\Fonts\segoeuii.ttf", r"C:\Windows\Fonts\segoeui.ttf"],
        (FontFamilyChoice::SegoeUi, false, false) => &[r"C:\Windows\Fonts\segoeui.ttf"],
        (FontFamilyChoice::Arial, true, true) => &[r"C:\Windows\Fonts\arialbi.ttf", r"C:\Windows\Fonts\arialbd.ttf"],
        (FontFamilyChoice::Arial, true, false) => &[r"C:\Windows\Fonts\arialbd.ttf", r"C:\Windows\Fonts\arial.ttf"],
        (FontFamilyChoice::Arial, false, true) => &[r"C:\Windows\Fonts\ariali.ttf", r"C:\Windows\Fonts\arial.ttf"],
        (FontFamilyChoice::Arial, false, false) => &[r"C:\Windows\Fonts\arial.ttf"],
        (FontFamilyChoice::Consolas, true, _) => &[r"C:\Windows\Fonts\consolab.ttf", r"C:\Windows\Fonts\consola.ttf"],
        (FontFamilyChoice::Consolas, false, true) => &[r"C:\Windows\Fonts\consolai.ttf", r"C:\Windows\Fonts\consola.ttf"],
        (FontFamilyChoice::Consolas, false, false) => &[r"C:\Windows\Fonts\consola.ttf"],
        (FontFamilyChoice::Georgia, true, _) => &[r"C:\Windows\Fonts\georgiab.ttf", r"C:\Windows\Fonts\georgia.ttf"],
        (FontFamilyChoice::Georgia, false, true) => &[r"C:\Windows\Fonts\georgiai.ttf", r"C:\Windows\Fonts\georgia.ttf"],
        (FontFamilyChoice::Georgia, false, false) => &[r"C:\Windows\Fonts\georgia.ttf"],
    };
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            if let Ok(font) = FontArc::try_from_vec(bytes) {
                return Some(font);
            }
        }
    }
    load_system_font().cloned()
}

/// Renders all annotations onto a clone of `base_image` and returns the flattened RGBA image.
pub fn rasterize_annotations(base_image: &RgbaImage, annotations: &[Annotation]) -> RgbaImage {
    let mut output = base_image.clone();
    for annotation in annotations {
        match annotation {
            Annotation::Blur {
                x,
                y,
                width,
                height,
                radius,
            } => {
                apply_box_blur(&mut output, *x, *y, *width, *height, *radius);
            }
            Annotation::Pixelate {
                x,
                y,
                width,
                height,
                block_size,
            } => {
                apply_pixelate(&mut output, *x, *y, *width, *height, *block_size);
            }
            Annotation::Spotlight {
                x,
                y,
                width,
                height,
                dim_alpha,
            } => {
                apply_spotlight(&mut output, *x, *y, *width, *height, *dim_alpha);
            }
            Annotation::Magnifier { x, y, radius, zoom } => {
                apply_magnifier(&mut output, *x, *y, *radius, *zoom);
            }
            Annotation::SmartEraser {
                x,
                y,
                width,
                height,
                fill_color,
            } => {
                apply_smart_eraser(&mut output, *x, *y, *width, *height, *fill_color);
            }
            Annotation::ImageOverlay {
                x,
                y,
                width,
                height,
                image_width,
                image_height,
                rgba_pixels,
            } => {
                apply_image_overlay(
                    &mut output,
                    *x,
                    *y,
                    *width,
                    *height,
                    *image_width,
                    *image_height,
                    rgba_pixels,
                );
            }
            _ => {
                rasterize_vector_or_text(&mut output, annotation);
            }
        }
    }
    output
}

/// Loads `input_path`, applies `annotations`, and writes the flattened image to `output_path`.
pub fn annotate_image_file(
    input_path: &Path,
    output_path: &Path,
    annotations: &[Annotation],
    format: ImageFormatSetting,
) -> Result<(u32, u32, RgbaImage), String> {
    let dyn_img = image::open(input_path)
        .map_err(|err| format!("Failed to open image {}: {err}", input_path.display()))?;
    let base = dyn_img.to_rgba8();
    let flattened = rasterize_annotations(&base, annotations);
    save_image_to_file(&flattened, output_path, format)?;
    Ok((flattened.width(), flattened.height(), flattened))
}

fn clamp_region(img_w: u32, img_h: u32, x: f32, y: f32, w: f32, h: f32) -> Option<(u32, u32, u32, u32)> {
    let x0 = x.min(x + w).floor().max(0.0) as u32;
    let y0 = y.min(y + h).floor().max(0.0) as u32;
    let x1 = x.max(x + w).ceil().min(img_w as f32).max(0.0) as u32;
    let y1 = y.max(y + h).ceil().min(img_h as f32).max(0.0) as u32;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some((x0, y0, x1, y1))
}

/// Applies a fast 3-pass separable box blur approximating Gaussian blur to the target rectangle.
pub fn apply_box_blur(img: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, radius: u32) {
    let Some((x0, y0, x1, y1)) = clamp_region(img.width(), img.height(), x, y, w, h) else {
        return;
    };
    let r = radius.clamp(1, 32) as i32;
    let rw = (x1 - x0) as usize;
    let rh = (y1 - y0) as usize;
    let mut region = vec![[0u8; 4]; rw * rh];
    for py in 0..rh {
        for px in 0..rw {
            region[py * rw + px] = img.get_pixel(x0 + px as u32, y0 + py as u32).0;
        }
    }
    let mut temp = vec![[0u8; 4]; rw * rh];
    for _pass in 0..3 {
        // Horizontal pass
        for py in 0..rh {
            for px in 0..rw {
                let mut sums = [0u32; 4];
                let mut count = 0u32;
                let left = (px as i32 - r).max(0) as usize;
                let right = (px as i32 + r).min(rw as i32 - 1) as usize;
                for sx in left..=right {
                    let p = region[py * rw + sx];
                    sums[0] += p[0] as u32;
                    sums[1] += p[1] as u32;
                    sums[2] += p[2] as u32;
                    sums[3] += p[3] as u32;
                    count += 1;
                }
                temp[py * rw + px] = [
                    (sums[0] / count) as u8,
                    (sums[1] / count) as u8,
                    (sums[2] / count) as u8,
                    (sums[3] / count) as u8,
                ];
            }
        }
        // Vertical pass
        for py in 0..rh {
            let top = (py as i32 - r).max(0) as usize;
            let bottom = (py as i32 + r).min(rh as i32 - 1) as usize;
            for px in 0..rw {
                let mut sums = [0u32; 4];
                let mut count = 0u32;
                for sy in top..=bottom {
                    let p = temp[sy * rw + px];
                    sums[0] += p[0] as u32;
                    sums[1] += p[1] as u32;
                    sums[2] += p[2] as u32;
                    sums[3] += p[3] as u32;
                    count += 1;
                }
                region[py * rw + px] = [
                    (sums[0] / count) as u8,
                    (sums[1] / count) as u8,
                    (sums[2] / count) as u8,
                    (sums[3] / count) as u8,
                ];
            }
        }
    }
    for py in 0..rh {
        for px in 0..rw {
            img.put_pixel(x0 + px as u32, y0 + py as u32, Rgba(region[py * rw + px]));
        }
    }
}

/// Applies block-averaging pixelation to the target rectangle.
pub fn apply_pixelate(img: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, block_size: u32) {
    let Some((x0, y0, x1, y1)) = clamp_region(img.width(), img.height(), x, y, w, h) else {
        return;
    };
    let step = block_size.clamp(2, 64);
    let mut by = y0;
    while by < y1 {
        let block_y_end = (by + step).min(y1);
        let mut bx = x0;
        while bx < x1 {
            let block_x_end = (bx + step).min(x1);
            let mut sums = [0u64; 4];
            let mut count = 0u64;
            for py in by..block_y_end {
                for px in bx..block_x_end {
                    let p = img.get_pixel(px, py).0;
                    sums[0] += p[0] as u64;
                    sums[1] += p[1] as u64;
                    sums[2] += p[2] as u64;
                    sums[3] += p[3] as u64;
                    count += 1;
                }
            }
            let avg = Rgba([
                (sums[0] / count) as u8,
                (sums[1] / count) as u8,
                (sums[2] / count) as u8,
                (sums[3] / count) as u8,
            ]);
            for py in by..block_y_end {
                for px in bx..block_x_end {
                    img.put_pixel(px, py, avg);
                }
            }
            bx += step;
        }
        by += step;
    }
}

/// Computes a blurred sub-image patch for live UI preview at `(x, y, w, h)`.
pub fn blur_region_patch(base: &RgbaImage, x: f32, y: f32, w: f32, h: f32, radius: u32) -> Option<RgbaImage> {
    let (x0, y0, x1, y1) = clamp_region(base.width(), base.height(), x, y, w, h)?;
    let rw = x1 - x0;
    let rh = y1 - y0;
    let mut patch = imageops::crop_imm(base, x0, y0, rw, rh).to_image();
    apply_box_blur(&mut patch, 0.0, 0.0, rw as f32, rh as f32, radius);
    Some(patch)
}

/// Computes a pixelated sub-image patch for live UI preview at `(x, y, w, h)`.
pub fn pixelate_region_patch(
    base: &RgbaImage,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    block_size: u32,
) -> Option<RgbaImage> {
    let (x0, y0, x1, y1) = clamp_region(base.width(), base.height(), x, y, w, h)?;
    let rw = x1 - x0;
    let rh = y1 - y0;
    let mut patch = imageops::crop_imm(base, x0, y0, rw, rh).to_image();
    apply_pixelate(&mut patch, 0.0, 0.0, rw as f32, rh as f32, block_size);
    Some(patch)
}

/// Computes a circular magnified patch around `(cx, cy)` for live UI preview and final flattening.
pub fn magnify_circle_patch(base: &RgbaImage, cx: f32, cy: f32, radius: f32, zoom: f32) -> RgbaImage {
    let r = radius.max(12.0).round() as i32;
    let dim = (r * 2 + 1) as u32;
    let mut out = RgbaImage::new(dim, dim);
    let z = zoom.max(1.25);
    let iw = base.width().max(1) as i32;
    let ih = base.height().max(1) as i32;

    for dy in -r..=r {
        for dx in -r..=r {
            let dist = ((dx * dx + dy * dy) as f32).sqrt();
            if dist <= r as f32 {
                let ox = (dx + r) as u32;
                let oy = (dy + r) as u32;
                if dist >= r as f32 - 2.2 {
                    out.put_pixel(ox, oy, Rgba([255, 255, 255, 245]));
                } else {
                    let sx = (cx + dx as f32 / z).round().clamp(0.0, (iw - 1) as f32) as u32;
                    let sy = (cy + dy as f32 / z).round().clamp(0.0, (ih - 1) as f32) as u32;
                    let mut px = base.get_pixel(sx, sy).0;
                    px[3] = 255;
                    out.put_pixel(ox, oy, Rgba(px));
                }
            }
        }
    }
    out
}

/// Dims everything outside the spotlight rectangle `(x, y, w, h)`.
pub fn apply_spotlight(img: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, dim_alpha: u8) {
    let Some((x0, y0, x1, y1)) = clamp_region(img.width(), img.height(), x, y, w, h) else {
        return;
    };
    let factor = 1.0 - (dim_alpha as f32 / 255.0).clamp(0.0, 0.92);
    for py in 0..img.height() {
        for px in 0..img.width() {
            if px < x0 || px >= x1 || py < y0 || py >= y1 {
                let p = img.get_pixel_mut(px, py);
                p.0[0] = (p.0[0] as f32 * factor).round() as u8;
                p.0[1] = (p.0[1] as f32 * factor).round() as u8;
                p.0[2] = (p.0[2] as f32 * factor).round() as u8;
            }
        }
    }
}

/// Renders a circular magnifier lens centered at `(cx, cy)`.
pub fn apply_magnifier(img: &mut RgbaImage, cx: f32, cy: f32, radius: f32, zoom: f32) {
    let patch = magnify_circle_patch(img, cx, cy, radius, zoom);
    let r = (patch.width() as i32) / 2;
    let start_x = cx.round() as i32 - r;
    let start_y = cy.round() as i32 - r;
    for py in 0..patch.height() {
        for px in 0..patch.width() {
            let p = patch.get_pixel(px, py).0;
            if p[3] == 0 {
                continue;
            }
            let dx = start_x + px as i32;
            let dy = start_y + py as i32;
            if dx >= 0 && dy >= 0 && (dx as u32) < img.width() && (dy as u32) < img.height() {
                img.put_pixel(dx as u32, dy as u32, Rgba(p));
            }
        }
    }
}

/// Fills a rectangular smart-eraser patch using the sampled background color.
pub fn apply_smart_eraser(img: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, fill_color: [u8; 4]) {
    let Some((x0, y0, x1, y1)) = clamp_region(img.width(), img.height(), x, y, w, h) else {
        return;
    };
    for py in y0..y1 {
        for px in x0..x1 {
            img.put_pixel(px, py, Rgba(fill_color));
        }
    }
}

/// Scales and alpha-blends an embedded overlay image onto `img`.
pub fn apply_image_overlay(
    img: &mut RgbaImage,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    src_w: u32,
    src_h: u32,
    rgba_pixels: &[u8],
) {
    let Some(src_img) = RgbaImage::from_raw(src_w.max(1), src_h.max(1), rgba_pixels.to_vec()) else {
        return;
    };
    let rx = x.min(x + w).round() as i32;
    let ry = y.min(y + h).round() as i32;
    let rw = w.abs().round().max(1.0) as u32;
    let rh = h.abs().round().max(1.0) as u32;
    let scaled = imageops::resize(&src_img, rw, rh, imageops::FilterType::Lanczos3);
    imageops::overlay(img, &scaled, rx as i64, ry as i64);
}

fn to_skia_color(rgba: [u8; 4]) -> Color {
    Color::from_rgba8(rgba[0], rgba[1], rgba[2], rgba[3])
}

fn make_paint(rgba: [u8; 4]) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(to_skia_color(rgba));
    paint.anti_alias = true;
    paint
}

fn make_stroke(width: f32) -> Stroke {
    Stroke {
        width: width.max(1.0),
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    }
}

fn rasterize_vector_or_text(img: &mut RgbaImage, annotation: &Annotation) {
    let width = img.width();
    let height = img.height();
    let Some(mut pixmap) = Pixmap::new(width, height) else {
        return;
    };
    // Convert straight RGBA -> premultiplied RGBA for tiny-skia Pixmap
    {
        let dst = pixmap.data_mut();
        let src = img.as_raw();
        for i in (0..src.len()).step_by(4) {
            let a = src[i + 3] as u16;
            dst[i] = ((src[i] as u16 * a) / 255) as u8;
            dst[i + 1] = ((src[i + 1] as u16 * a) / 255) as u8;
            dst[i + 2] = ((src[i + 2] as u16 * a) / 255) as u8;
            dst[i + 3] = a as u8;
        }
    }

    let mut deferred_text: Option<(f32, f32, String, [u8; 4], f32, bool)> = None;
    let mut deferred_styled: Option<(f32, f32, String, [u8; 4], f32, FontFamilyChoice, bool, bool, bool, Option<String>)> = None;

    match annotation {
        Annotation::Rectangle {
            x,
            y,
            width: rw,
            height: rh,
            stroke_color,
            fill_color,
            stroke_width,
        } => {
            let rx = x.min(x + rw);
            let ry = y.min(y + rh);
            let w = rw.abs().max(1.0);
            let h = rh.abs().max(1.0);
            if let Some(rect) = tiny_skia::Rect::from_xywh(rx, ry, w, h) {
                let path = PathBuilder::from_rect(rect);
                if let Some(fill) = fill_color {
                    pixmap.fill_path(&path, &make_paint(*fill), FillRule::Winding, Transform::identity(), None);
                }
                pixmap.stroke_path(&path, &make_paint(*stroke_color), &make_stroke(*stroke_width), Transform::identity(), None);
            }
        }
        Annotation::Ellipse {
            x,
            y,
            width: rw,
            height: rh,
            stroke_color,
            fill_color,
            stroke_width,
        } => {
            let rx = x.min(x + rw);
            let ry = y.min(y + rh);
            let w = rw.abs().max(1.0);
            let h = rh.abs().max(1.0);
            if let Some(rect) = tiny_skia::Rect::from_xywh(rx, ry, w, h) {
                if let Some(path) = PathBuilder::from_oval(rect) {
                    if let Some(fill) = fill_color {
                        pixmap.fill_path(&path, &make_paint(*fill), FillRule::Winding, Transform::identity(), None);
                    }
                    pixmap.stroke_path(&path, &make_paint(*stroke_color), &make_stroke(*stroke_width), Transform::identity(), None);
                }
            }
        }
        Annotation::Line {
            x1,
            y1,
            x2,
            y2,
            color,
            stroke_width,
        } => {
            let mut pb = PathBuilder::new();
            pb.move_to(*x1, *y1);
            pb.line_to(*x2, *y2);
            if let Some(path) = pb.finish() {
                pixmap.stroke_path(&path, &make_paint(*color), &make_stroke(*stroke_width), Transform::identity(), None);
            }
        }
        Annotation::Arrow {
            x1,
            y1,
            x2,
            y2,
            color,
            stroke_width,
        } => {
            let dx = *x2 - *x1;
            let dy = *y2 - *y1;
            let len = (dx * dx + dy * dy).sqrt().max(1.0);
            let ux = dx / len;
            let uy = dy / len;
            let head_len = (stroke_width * 4.6).max(14.0).min(len * 0.55).max(1.0);
            let head_half_w = head_len * 0.42;
            let notch_len = head_len * 0.76;
            let shaft_end_x = *x2 - ux * notch_len;
            let shaft_end_y = *y2 - uy * notch_len;
            let base_x = *x2 - ux * head_len;
            let base_y = *y2 - uy * head_len;
            let notch_x = *x2 - ux * notch_len;
            let notch_y = *y2 - uy * notch_len;
            let px = -uy;
            let py = ux;

            let draw_arrow = |pm: &mut Pixmap, ox: f32, oy: f32, rgba: [u8; 4]| {
                let mut pb = PathBuilder::new();
                pb.move_to(*x1 + ox, *y1 + oy);
                pb.line_to(shaft_end_x + ox, shaft_end_y + oy);
                if let Some(shaft) = pb.finish() {
                    pm.stroke_path(
                        &shaft,
                        &make_paint(rgba),
                        &make_stroke(*stroke_width),
                        Transform::identity(),
                        None,
                    );
                }

                let mut head_pb = PathBuilder::new();
                head_pb.move_to(*x2 + ox, *y2 + oy);
                head_pb.line_to(base_x + px * head_half_w + ox, base_y + py * head_half_w + oy);
                head_pb.line_to(notch_x + ox, notch_y + oy);
                head_pb.line_to(base_x - px * head_half_w + ox, base_y - py * head_half_w + oy);
                head_pb.close();
                if let Some(head) = head_pb.finish() {
                    pm.fill_path(
                        &head,
                        &make_paint(rgba),
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                }
            };

            draw_arrow(&mut pixmap, 1.5, 2.0, [0, 0, 0, 70]);
            draw_arrow(&mut pixmap, 0.0, 0.0, *color);
        }
        Annotation::CurvedArrow {
            x1,
            y1,
            cx,
            cy,
            x2,
            y2,
            color,
            stroke_width,
        } => {
            let dx = *x2 - *cx;
            let dy = *y2 - *cy;
            let len = (dx * dx + dy * dy).sqrt().max(1.0);
            let ux = dx / len;
            let uy = dy / len;
            let head_len = (stroke_width * 4.6).max(14.0).min(len * 0.65).max(1.0);
            let head_half_w = head_len * 0.42;
            let notch_len = head_len * 0.76;
            let base_x = *x2 - ux * head_len;
            let base_y = *y2 - uy * head_len;
            let notch_x = *x2 - ux * notch_len;
            let notch_y = *y2 - uy * notch_len;
            let px = -uy;
            let py = ux;

            let draw_curved = |pm: &mut Pixmap, ox: f32, oy: f32, rgba: [u8; 4]| {
                let mut pb = PathBuilder::new();
                pb.move_to(*x1 + ox, *y1 + oy);
                pb.quad_to(*cx + ox, *cy + oy, notch_x + ox, notch_y + oy);
                if let Some(shaft) = pb.finish() {
                    pm.stroke_path(
                        &shaft,
                        &make_paint(rgba),
                        &make_stroke(*stroke_width),
                        Transform::identity(),
                        None,
                    );
                }
                let mut head_pb = PathBuilder::new();
                head_pb.move_to(*x2 + ox, *y2 + oy);
                head_pb.line_to(base_x + px * head_half_w + ox, base_y + py * head_half_w + oy);
                head_pb.line_to(notch_x + ox, notch_y + oy);
                head_pb.line_to(base_x - px * head_half_w + ox, base_y - py * head_half_w + oy);
                head_pb.close();
                if let Some(head) = head_pb.finish() {
                    pm.fill_path(
                        &head,
                        &make_paint(rgba),
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                }
            };
            draw_curved(&mut pixmap, 1.5, 2.0, [0, 0, 0, 70]);
            draw_curved(&mut pixmap, 0.0, 0.0, *color);
        }
        Annotation::Freehand {
            points,
            color,
            stroke_width,
        } => {
            stroke_polyline(&mut pixmap, points, *color, *stroke_width);
        }
        Annotation::Highlighter {
            points,
            color,
            stroke_width,
        } => {
            let mut c = *color;
            c[3] = ((c[3] as f32) * 0.35).round() as u8;
            stroke_polyline(&mut pixmap, points, c, stroke_width.max(14.0));
        }
        Annotation::Text {
            x,
            y,
            text,
            color,
            font_size,
            background_color,
        } => {
            if let Some(bg) = background_color {
                let est_w = (text.chars().count().max(1) as f32) * font_size * 0.6 + 12.0;
                let est_h = font_size * 1.35 + 8.0;
                if let Some(rect) = tiny_skia::Rect::from_xywh(*x - 4.0, *y - 4.0, est_w, est_h) {
                    let path = PathBuilder::from_rect(rect);
                    pixmap.fill_path(&path, &make_paint(*bg), FillRule::Winding, Transform::identity(), None);
                }
            }
            deferred_text = Some((*x, *y, text.clone(), *color, *font_size, false));
        }
        Annotation::StyledText {
            x,
            y,
            text,
            color,
            font_size,
            background_color,
            font_family,
            bold,
            italic,
            drop_shadow,
            custom_font_name,
        } => {
            if let Some(bg) = background_color {
                let est_w = (text.chars().count().max(1) as f32) * font_size * 0.6 + 12.0;
                let est_h = font_size * 1.35 + 8.0;
                if let Some(rect) = tiny_skia::Rect::from_xywh(*x - 4.0, *y - 4.0, est_w, est_h) {
                    let path = PathBuilder::from_rect(rect);
                    pixmap.fill_path(&path, &make_paint(*bg), FillRule::Winding, Transform::identity(), None);
                }
            }
            deferred_styled = Some((
                *x,
                *y,
                text.clone(),
                *color,
                *font_size,
                *font_family,
                *bold,
                *italic,
                *drop_shadow,
                custom_font_name.clone(),
            ));
        }
        Annotation::SpeechBalloon {
            x,
            y,
            width: rw,
            height: rh,
            tail_x,
            tail_y,
            text,
            stroke_color,
            fill_color,
            text_color,
            stroke_width,
            font_size,
        } => {
            let rx = x.min(x + rw);
            let ry = y.min(y + rh);
            let w = rw.abs().max(40.0);
            let h = rh.abs().max(28.0);
            let cx = rx + w * 0.5;
            let cy = ry + h * 0.5;
            if let Some(rect) = tiny_skia::Rect::from_xywh(rx, ry, w, h) {
                let box_path = PathBuilder::from_rect(rect);
                pixmap.fill_path(&box_path, &make_paint(*fill_color), FillRule::Winding, Transform::identity(), None);
                pixmap.stroke_path(&box_path, &make_paint(*stroke_color), &make_stroke(*stroke_width), Transform::identity(), None);
            }
            // Pointer triangle from box center edge toward tail
            let mut tail_pb = PathBuilder::new();
            tail_pb.move_to(cx - 10.0, cy);
            tail_pb.line_to(*tail_x, *tail_y);
            tail_pb.line_to(cx + 10.0, cy);
            tail_pb.close();
            if let Some(tail) = tail_pb.finish() {
                pixmap.fill_path(&tail, &make_paint(*fill_color), FillRule::Winding, Transform::identity(), None);
                pixmap.stroke_path(&tail, &make_paint(*stroke_color), &make_stroke(*stroke_width * 0.7), Transform::identity(), None);
            }
            if let Some(rect) = tiny_skia::Rect::from_xywh(rx, ry, w, h) {
                let box_path = PathBuilder::from_rect(rect);
                pixmap.fill_path(&box_path, &make_paint(*fill_color), FillRule::Winding, Transform::identity(), None);
            }
            deferred_text = Some((rx + 8.0, ry + 8.0, text.clone(), *text_color, *font_size, false));
        }
        Annotation::StepBadge {
            x,
            y,
            number,
            radius,
            fill_color,
            text_color,
        } => {
            if let Some(circle) = PathBuilder::from_circle(*x, *y, *radius) {
                pixmap.fill_path(&circle, &make_paint(*fill_color), FillRule::Winding, Transform::identity(), None);
                pixmap.stroke_path(&circle, &make_paint([255, 255, 255, 255]), &make_stroke(2.0), Transform::identity(), None);
            }
            deferred_text = Some((*x, *y, number.to_string(), *text_color, *radius * 1.15, true));
        }
        Annotation::StepLabel {
            x,
            y,
            label,
            radius,
            fill_color,
            text_color,
        } => {
            if let Some(circle) = PathBuilder::from_circle(*x, *y, *radius) {
                pixmap.fill_path(&circle, &make_paint(*fill_color), FillRule::Winding, Transform::identity(), None);
                pixmap.stroke_path(&circle, &make_paint([255, 255, 255, 255]), &make_stroke(2.0), Transform::identity(), None);
            }
            deferred_text = Some((*x, *y, label.clone(), *text_color, *radius * 1.15, true));
        }
        Annotation::Sticker {
            x,
            y,
            size,
            kind,
            color,
        } => {
            rasterize_sticker(&mut pixmap, *x, *y, *size, *kind, *color);
        }
        Annotation::Blur { .. }
        | Annotation::Pixelate { .. }
        | Annotation::Spotlight { .. }
        | Annotation::Magnifier { .. }
        | Annotation::SmartEraser { .. }
        | Annotation::ImageOverlay { .. } => {}
    }

    // Un-premultiply back into img
    let src = pixmap.data();
    let dst = img.as_mut();
    for i in (0..dst.len()).step_by(4) {
        let a = src[i + 3];
        if a == 0 {
            dst[i] = 0;
            dst[i + 1] = 0;
            dst[i + 2] = 0;
            dst[i + 3] = 0;
        } else if a == 255 {
            dst[i] = src[i];
            dst[i + 1] = src[i + 1];
            dst[i + 2] = src[i + 2];
            dst[i + 3] = 255;
        } else {
            let af = a as f32 / 255.0;
            dst[i] = ((src[i] as f32 / af).min(255.0)) as u8;
            dst[i + 1] = ((src[i + 1] as f32 / af).min(255.0)) as u8;
            dst[i + 2] = ((src[i + 2] as f32 / af).min(255.0)) as u8;
            dst[i + 3] = a;
        }
    }

    if let Some((tx, ty, text, color, font_size, centered)) = deferred_text {
        draw_text_onto_rgba(img, tx, ty, &text, color, font_size, centered);
    }
    if let Some((tx, ty, text, color, font_size, family, bold, italic, drop_shadow, custom_font)) = deferred_styled {
        let chosen = custom_font
            .as_deref()
            .and_then(load_named_windows_font)
            .or_else(|| load_styled_font(family, bold, italic));
        if let Some(font) = chosen {
            if drop_shadow {
                let sa = ((color[3] as f32) * 0.55).round() as u8;
                draw_text_using_arc(img, &font, tx + 1.5, ty + 1.5, &text, [0, 0, 0, sa], font_size, false);
            }
            draw_text_using_arc(img, &font, tx, ty, &text, color, font_size, false);
        } else {
            draw_text_onto_rgba(img, tx, ty, &text, color, font_size, false);
        }
    }
}

fn rasterize_sticker(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    size: f32,
    kind: StickerKind,
    color: [u8; 4],
) {
    let r = (size * 0.48).max(8.0);
    if let Some(bg) = PathBuilder::from_circle(x, y, r) {
        pixmap.fill_path(&bg, &make_paint(color), FillRule::Winding, Transform::identity(), None);
        pixmap.stroke_path(&bg, &make_paint([255, 255, 255, 235]), &make_stroke(2.0), Transform::identity(), None);
    }
    let white = [255, 255, 255, 255];
    let sw = (r * 0.22).max(2.0);
    match kind {
        StickerKind::Check => {
            let mut pb = PathBuilder::new();
            pb.move_to(x - r * 0.42, y + r * 0.05);
            pb.line_to(x - r * 0.1, y + r * 0.36);
            pb.line_to(x + r * 0.46, y - r * 0.32);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &make_paint(white), &make_stroke(sw), Transform::identity(), None);
            }
        }
        StickerKind::Cross => {
            for (ax, ay, bx, by) in [
                (x - r * 0.35, y - r * 0.35, x + r * 0.35, y + r * 0.35),
                (x + r * 0.35, y - r * 0.35, x - r * 0.35, y + r * 0.35),
            ] {
                let mut pb = PathBuilder::new();
                pb.move_to(ax, ay);
                pb.line_to(bx, by);
                if let Some(p) = pb.finish() {
                    pixmap.stroke_path(&p, &make_paint(white), &make_stroke(sw), Transform::identity(), None);
                }
            }
        }
        StickerKind::Star | StickerKind::Heart => {
            let mut pb = PathBuilder::new();
            for i in 0..10 {
                let ang = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::PI / 5.0;
                let rad = if i % 2 == 0 { r * 0.56 } else { r * 0.25 };
                let px = x + ang.cos() * rad;
                let py = y + ang.sin() * rad;
                if i == 0 { pb.move_to(px, py); } else { pb.line_to(px, py); }
            }
            pb.close();
            if let Some(p) = pb.finish() {
                pixmap.fill_path(&p, &make_paint(white), FillRule::Winding, Transform::identity(), None);
            }
        }
        StickerKind::Warning => {
            let mut pb = PathBuilder::new();
            pb.move_to(x, y - r * 0.42);
            pb.line_to(x, y + r * 0.12);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &make_paint(white), &make_stroke(sw), Transform::identity(), None);
            }
            if let Some(dot) = PathBuilder::from_circle(x, y + r * 0.34, sw * 0.65) {
                pixmap.fill_path(&dot, &make_paint(white), FillRule::Winding, Transform::identity(), None);
            }
        }
        StickerKind::Info => {
            if let Some(dot) = PathBuilder::from_circle(x, y - r * 0.34, sw * 0.65) {
                pixmap.fill_path(&dot, &make_paint(white), FillRule::Winding, Transform::identity(), None);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(x, y - r * 0.08);
            pb.line_to(x, y + r * 0.42);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &make_paint(white), &make_stroke(sw), Transform::identity(), None);
            }
        }
        StickerKind::Cursor => {
            let mut pb = PathBuilder::new();
            pb.move_to(x - r * 0.25, y - r * 0.45);
            pb.line_to(x - r * 0.25, y + r * 0.4);
            pb.line_to(x + r * 0.02, y + r * 0.15);
            pb.line_to(x + r * 0.42, y + r * 0.12);
            pb.close();
            if let Some(p) = pb.finish() {
                pixmap.fill_path(&p, &make_paint(white), FillRule::Winding, Transform::identity(), None);
            }
        }
        StickerKind::Pin => {
            if let Some(c) = PathBuilder::from_circle(x, y - r * 0.15, r * 0.26) {
                pixmap.fill_path(&c, &make_paint(white), FillRule::Winding, Transform::identity(), None);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(x, y + r * 0.08);
            pb.line_to(x, y + r * 0.48);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &make_paint(white), &make_stroke(sw * 0.8), Transform::identity(), None);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
#[allow(dead_code)]
fn draw_text_with_font(
    img: &mut RgbaImage,
    x: f32,
    y: f32,
    text: &str,
    color: [u8; 4],
    font_size: f32,
    centered: bool,
    family: FontFamilyChoice,
    bold: bool,
    italic: bool,
) {
    let Some(font) = load_styled_font(family, bold, italic) else {
        draw_fallback_blocks(img, x, y, text, color, font_size);
        return;
    };
    draw_text_using_arc(img, &font, x, y, text, color, font_size, centered);
}

fn stroke_polyline(pixmap: &mut Pixmap, points: &[[f32; 2]], color: [u8; 4], stroke_width: f32) {
    if points.is_empty() {
        return;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(points[0][0], points[0][1]);
    if points.len() == 1 {
        pb.line_to(points[0][0] + 0.5, points[0][1] + 0.5);
    } else {
        for p in &points[1..] {
            pb.line_to(p[0], p[1]);
        }
    }
    if let Some(path) = pb.finish() {
        pixmap.stroke_path(
            &path,
            &make_paint(color),
            &make_stroke(stroke_width),
            Transform::identity(),
            None,
        );
    }
}

pub fn draw_text_onto_rgba(
    img: &mut RgbaImage,
    x: f32,
    y: f32,
    text: &str,
    color: [u8; 4],
    font_size: f32,
    centered: bool,
) {
    let Some(font) = load_system_font() else {
        draw_fallback_blocks(img, x, y, text, color, font_size);
        return;
    };
    draw_text_using_arc(img, font, x, y, text, color, font_size, centered);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_emoji_stamp(symbol: &str) -> Option<RgbaImage> {
    let windows = std::env::var_os("WINDIR")?;
    let file = std::path::PathBuf::from(windows).join("Fonts").join("seguiemj.ttf");
    let font = FontArc::try_from_vec(std::fs::read(file).ok()?).ok()?;
    let mut image = RgbaImage::new(112, 112);
    draw_text_using_arc(&mut image, &font, 56.0, 7.0, symbol, [255, 182, 53, 255], 96.0, true);
    image.pixels().any(|pixel| pixel[3] > 0).then_some(image)
}

fn draw_text_using_arc(
    img: &mut RgbaImage,
    font: &FontArc,
    x: f32,
    y: f32,
    text: &str,
    color: [u8; 4],
    font_size: f32,
    centered: bool,
) {
    let scale = PxScale::from(font_size.max(8.0));
    let scaled = font.as_scaled(scale);
    let mut total_width = 0.0f32;
    for ch in text.chars() {
        total_width += scaled.h_advance(font.glyph_id(ch));
    }
    let start_x = if centered { x - total_width * 0.5 } else { x };
    let baseline_y = if centered {
        y + (scaled.ascent() - scaled.descent()) * 0.35
    } else {
        y + scaled.ascent()
    };

    let mut cursor_x = start_x;
    let img_w = img.width() as i32;
    let img_h = img.height() as i32;

    for ch in text.chars() {
        if ch == '\n' {
            cursor_x = start_x;
            continue;
        }
        let glyph_id = font.glyph_id(ch);
        let glyph = glyph_id.with_scale_and_position(scale, ab_glyph::point(cursor_x, baseline_y));
        cursor_x += scaled.h_advance(glyph_id);
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, coverage| {
                let px = bounds.min.x as i32 + gx as i32;
                let py = bounds.min.y as i32 + gy as i32;
                if px < 0 || py < 0 || px >= img_w || py >= img_h {
                    return;
                }
                let alpha = (coverage * (color[3] as f32 / 255.0)).clamp(0.0, 1.0);
                if alpha <= 0.004 {
                    return;
                }
                let dst = img.get_pixel_mut(px as u32, py as u32);
                let inv = 1.0 - alpha;
                dst.0[0] = (color[0] as f32 * alpha + dst.0[0] as f32 * inv).round() as u8;
                dst.0[1] = (color[1] as f32 * alpha + dst.0[1] as f32 * inv).round() as u8;
                dst.0[2] = (color[2] as f32 * alpha + dst.0[2] as f32 * inv).round() as u8;
                dst.0[3] = 255;
            });
        }
    }
}

fn draw_fallback_blocks(
    img: &mut RgbaImage,
    x: f32,
    y: f32,
    text: &str,
    color: [u8; 4],
    font_size: f32,
) {
    let w = ((text.chars().count().max(1) as f32) * font_size * 0.5) as i32;
    let h = font_size.max(8.0) as i32;
    let x0 = x.max(0.0) as i32;
    let y0 = y.max(0.0) as i32;
    for py in y0..(y0 + h).min(img.height() as i32) {
        for px in x0..(x0 + w).min(img.width() as i32) {
            img.put_pixel(px as u32, py as u32, Rgba(color));
        }
    }
}
