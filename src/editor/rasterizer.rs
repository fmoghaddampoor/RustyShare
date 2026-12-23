use super::fonts::annotation_font;
use crate::capture::save_image_to_file;
use crate::config::ImageFormatSetting;
use crate::editor::model::{Annotation, FontFamilyChoice, StickerKind};
use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use image::{imageops, Rgba, RgbaImage};
use std::path::Path;
use std::sync::OnceLock;
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform,
};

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

/// Returns the pixel region `(left, top, width, height)` that drawing `annotation` can touch.
///
/// The region is generous (strokes, arrow heads, shadows, overflowing text) and clamped to the
/// image. Returns `None` when the annotation lies completely outside it.
fn painted_region(
    annotation: &Annotation,
    image_width: u32,
    image_height: u32,
) -> Option<(u32, u32, u32, u32)> {
    let (mut left, mut top, mut right, mut bottom) = annotation.bounding_box();
    let mut include_text = |text: &str, text_x: f32, text_y: f32, font_size: f32| {
        let longest_line = text.lines().map(|line| line.chars().count()).max().unwrap_or(0);
        let line_count = text.lines().count().max(1);
        left = left.min(text_x - font_size);
        top = top.min(text_y - font_size);
        right = right.max(text_x + (longest_line as f32 + 1.0) * font_size * 1.3);
        bottom = bottom.max(text_y + (line_count as f32 + 1.0) * font_size * 1.6);
    };
    let stroke_width = match annotation {
        // The spotlight dims everything around its rectangle.
        Annotation::Spotlight { .. } => return Some((0, 0, image_width, image_height)),
        Annotation::Rectangle { stroke_width, .. }
        | Annotation::Ellipse { stroke_width, .. }
        | Annotation::Line { stroke_width, .. }
        | Annotation::Arrow { stroke_width, .. }
        | Annotation::CurvedArrow { stroke_width, .. }
        | Annotation::Freehand { stroke_width, .. }
        | Annotation::Highlighter { stroke_width, .. } => *stroke_width,
        Annotation::Text { x, y, text, font_size, .. }
        | Annotation::StyledText { x, y, text, font_size, .. } => {
            include_text(text, *x, *y, *font_size);
            0.0
        }
        Annotation::SpeechBalloon {
            x, y, width, height, tail_x, tail_y, text, stroke_width, font_size, ..
        } => {
            include_text(text, x.min(x + width), y.min(y + height), *font_size);
            left = left.min(*tail_x);
            top = top.min(*tail_y);
            right = right.max(*tail_x).max(left + 40.0);
            bottom = bottom.max(*tail_y).max(top + 28.0);
            *stroke_width
        }
        Annotation::StepLabel { x, y, label, radius, .. } => {
            let half_text_width = label.chars().count() as f32 * radius * 1.5;
            left = left.min(x - half_text_width);
            right = right.max(x + half_text_width);
            top = top.min(y - radius * 2.0);
            bottom = bottom.max(y + radius * 2.0);
            0.0
        }
        Annotation::StepBadge { x, number, radius, .. } => {
            let half_text_width = number.to_string().len() as f32 * radius * 1.5;
            left = left.min(x - half_text_width);
            right = right.max(x + half_text_width);
            0.0
        }
        Annotation::Sticker { size, .. } => *size * 0.25,
        Annotation::Blur { .. }
        | Annotation::Pixelate { .. }
        | Annotation::Magnifier { .. }
        | Annotation::SmartEraser { .. }
        | Annotation::ImageOverlay { .. } => 0.0,
    };
    let margin = 16.0 + stroke_width * 3.0;
    let (region_left, region_top, region_right, region_bottom) = clamp_region(
        image_width,
        image_height,
        left - margin,
        top - margin,
        right - left + margin * 2.0,
        bottom - top + margin * 2.0,
    )?;
    Some((region_left, region_top, region_right - region_left, region_bottom - region_top))
}

/// Draws one annotation over the part of `base` it touches.
///
/// Returns the patch with its top-left corner in image pixels, or `None` when the annotation is
/// completely outside the image.
pub fn render_annotation_patch(
    base: &RgbaImage,
    annotation: &Annotation,
) -> Option<(u32, u32, RgbaImage)> {
    let (left, top, width, height) = painted_region(annotation, base.width(), base.height())?;
    let background = imageops::crop_imm(base, left, top, width, height).to_image();
    let mut local_annotation = annotation.clone();
    local_annotation.translate(-(left as f32), -(top as f32));
    Some((left, top, rasterize_annotations(&background, &[local_annotation])))
}

/// Draws a vector or text annotation, converting only the pixels it can touch.
fn rasterize_vector_or_text(img: &mut RgbaImage, annotation: &Annotation) {
    let Some((left, top, width, height)) = painted_region(annotation, img.width(), img.height())
    else {
        return;
    };
    if (width, height) == img.dimensions() {
        rasterize_vector_or_text_region(img, annotation);
        return;
    }
    let mut region = imageops::crop_imm(img, left, top, width, height).to_image();
    let mut local_annotation = annotation.clone();
    local_annotation.translate(-(left as f32), -(top as f32));
    rasterize_vector_or_text_region(&mut region, &local_annotation);
    imageops::replace(img, &region, i64::from(left), i64::from(top));
}

fn rasterize_vector_or_text_region(img: &mut RgbaImage, annotation: &Annotation) {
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
    let mut deferred_styled: Option<(f32, f32, String, [u8; 4], f32, FontFamilyChoice, bool, bool, bool)> = None;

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
            ..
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
    if let Some((tx, ty, text, color, font_size, family, bold, italic, drop_shadow)) = deferred_styled {
        if let Some(font) = annotation_font(family, bold, italic) {
            if drop_shadow {
                let sa = ((color[3] as f32) * 0.55).round() as u8;
                draw_text_using_arc(img, font, tx + 1.5, ty + 1.5, &text, [0, 0, 0, sa], font_size, false);
            }
            draw_text_using_arc(img, font, tx, ty, &text, color, font_size, false);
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
    let Some(font) = annotation_font(family, bold, italic) else {
        draw_fallback_blocks(img, x, y, text, color, font_size);
        return;
    };
    draw_text_using_arc(img, font, x, y, text, color, font_size, centered);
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
    let Some(font) = annotation_font(FontFamilyChoice::default(), true, false) else {
        draw_fallback_blocks(img, x, y, text, color, font_size);
        return;
    };
    draw_text_using_arc(img, font, x, y, text, color, font_size, centered);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_emoji_stamp(symbol: &str) -> Option<RgbaImage> {
    static FONT: OnceLock<Option<FontArc>> = OnceLock::new();
    let font = FONT.get_or_init(|| {
        FontArc::try_from_slice(epaint_default_fonts::NOTO_EMOJI_REGULAR).ok()
    }).as_ref()?;
    if !symbol.chars().any(|character| font.glyph_id(character).0 != 0) {
        return None;
    }
    let mut image = RgbaImage::new(112, 112);
    draw_text_using_arc(&mut image, font, 56.0, 7.0, symbol, [255, 182, 53, 255], 96.0, true);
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

#[cfg(test)]
mod patch_tests {
    use super::*;
    use crate::editor::StickerKind;

    fn textured_base() -> RgbaImage {
        RgbaImage::from_fn(420, 320, |x, y| {
            Rgba([(x % 251) as u8, (y % 241) as u8, ((x * 3 + y * 5) % 256) as u8, 255])
        })
    }

    fn sample_annotations() -> Vec<Annotation> {
        let color = [235, 64, 52, 200];
        let points = vec![[90.5, 90.0], [150.0, 130.5], [200.0, 95.0]];
        vec![
            Annotation::Rectangle { x: 90.5, y: 80.25, width: 90.0, height: 60.0, stroke_color: color, fill_color: Some([20, 200, 90, 70]), stroke_width: 20.0 },
            Annotation::Ellipse { x: 180.0, y: 140.0, width: -90.0, height: -60.0, stroke_color: color, fill_color: None, stroke_width: 5.0 },
            Annotation::Line { x1: 80.0, y1: 80.0, x2: 200.0, y2: 80.0, color, stroke_width: 20.0 },
            Annotation::Arrow { x1: 80.0, y1: 100.0, x2: 240.0, y2: 100.0, color, stroke_width: 20.0 },
            Annotation::CurvedArrow { x1: 80.0, y1: 100.0, cx: 150.0, cy: 60.0, x2: 220.0, y2: 140.0, color, stroke_width: 12.0 },
            Annotation::Freehand { points: points.clone(), color, stroke_width: 8.0 },
            Annotation::Highlighter { points, color, stroke_width: 18.0 },
            Annotation::Text { x: 90.0, y: 90.0, text: "WWWW\nWide".into(), color, font_size: 28.0, background_color: Some([0, 0, 0, 160]) },
            Annotation::StyledText { x: 90.0, y: 90.0, text: "WWMM gj".into(), color, font_size: 24.0, background_color: None, font_family: FontFamilyChoice::Inter, bold: true, italic: true, drop_shadow: true, custom_font_name: None },
            Annotation::SpeechBalloon { x: 110.0, y: 80.0, width: 20.0, height: 10.0, tail_x: 60.0, tail_y: 200.0, text: "Overflowing".into(), stroke_color: color, fill_color: [255, 255, 255, 240], text_color: [0, 0, 0, 255], stroke_width: 2.0, font_size: 20.0 },
            Annotation::StepBadge { x: 160.0, y: 120.0, number: 128, radius: 16.0, fill_color: color, text_color: [255; 4] },
            Annotation::StepLabel { x: 160.0, y: 120.0, label: "WWW".into(), radius: 16.0, fill_color: color, text_color: [255; 4] },
            Annotation::Blur { x: 90.0, y: 80.0, width: 60.0, height: 50.0, radius: 6 },
            Annotation::Pixelate { x: 90.0, y: 80.0, width: 60.0, height: 50.0, block_size: 9 },
            Annotation::Spotlight { x: 90.0, y: 80.0, width: 60.0, height: 50.0, dim_alpha: 140 },
            Annotation::Magnifier { x: 160.0, y: 120.0, radius: 50.0, zoom: 2.0 },
            Annotation::SmartEraser { x: 90.0, y: 80.0, width: 60.0, height: 50.0, fill_color: [9, 8, 7, 255] },
            Annotation::ImageOverlay { x: 90.0, y: 80.0, width: 60.0, height: 50.0, image_width: 2, image_height: 1, rgba_pixels: vec![255, 0, 0, 255, 0, 0, 255, 128] },
        ]
        .into_iter()
        .chain(StickerKind::all().iter().map(|kind| Annotation::Sticker {
            x: 160.0, y: 120.0, size: 48.0, kind: *kind, color,
        }))
        .collect()
    }

    fn assert_images_match(actual: &RgbaImage, expected: &RgbaImage, description: &str) {
        assert_eq!(actual.dimensions(), expected.dimensions());
        for (x, y, expected_pixel) in expected.enumerate_pixels() {
            let actual_pixel = actual.get_pixel(x, y);
            let largest_difference = (0..4)
                .map(|channel| actual_pixel[channel].abs_diff(expected_pixel[channel]))
                .max();

            // Curves are flattened relative to their origin, so an anti-aliased edge pixel may
            // round differently. A clipped stroke or glyph differs by far more than this.
            assert!(
                largest_difference <= Some(16),
                "{description} at {x},{y}: {actual_pixel:?} instead of {expected_pixel:?}"
            );
        }
    }

    #[test]
    fn drawing_only_the_touched_region_matches_drawing_on_the_whole_image() {
        let base = textured_base();
        for annotation in sample_annotations() {
            let mut whole_image = base.clone();
            rasterize_vector_or_text_region(&mut whole_image, &annotation);
            let mut touched_region = base.clone();
            rasterize_vector_or_text(&mut touched_region, &annotation);
            assert_images_match(&touched_region, &whole_image, &format!("{annotation:?}"));
        }
    }

    #[test]
    fn a_live_patch_matches_the_flattened_annotation_even_across_the_image_edge() {
        let base = textured_base();
        for annotation in sample_annotations() {
            for (offset_x, offset_y) in [(0.0, 0.0), (-110.0, -100.0), (200.0, 170.0)] {
                let mut moved_annotation = annotation.clone();
                moved_annotation.translate(offset_x, offset_y);
                let flattened = rasterize_annotations(&base, std::slice::from_ref(&moved_annotation));
                let mut patched = base.clone();
                if let Some((left, top, patch)) = render_annotation_patch(&base, &moved_annotation) {
                    imageops::replace(&mut patched, &patch, i64::from(left), i64::from(top));
                }
                assert_images_match(&patched, &flattened, &format!("{moved_annotation:?}"));
            }
        }
    }

    #[test]
    fn an_annotation_outside_the_image_has_no_patch() {
        let annotation = Annotation::Blur { x: 900.0, y: 900.0, width: 20.0, height: 20.0, radius: 4 };
        assert!(render_annotation_patch(&textured_base(), &annotation).is_none());
    }
}
