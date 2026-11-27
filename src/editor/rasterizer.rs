use crate::config::ImageFormatSetting;
use crate::editor::model::Annotation;
use crate::capture::save_image_to_file;
use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use image::{Rgba, RgbaImage};
use std::path::Path;
use std::sync::OnceLock;
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform,
};

static SYSTEM_FONT: OnceLock<Option<FontArc>> = OnceLock::new();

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
            let head_len = (stroke_width * 4.6).clamp(14.0, len * 0.55);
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
        Annotation::Blur { .. } | Annotation::Pixelate { .. } => {}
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

fn draw_text_onto_rgba(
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