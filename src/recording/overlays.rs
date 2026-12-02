use crate::capture::{get_cursor_screen_pos, CaptureRect};
use crate::config::WebcamCorner;
use image::{imageops::FilterType, DynamicImage, RgbaImage};
use std::time::Instant;

#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(vKey: i32) -> i16;
}

/// Freehand drawing stroke captured during live screen recording annotation.
#[derive(Debug, Clone)]
pub struct LiveDrawingStroke {
    pub points: Vec<(i32, i32)>,
    pub color_rgba: [u8; 4],
    pub thickness: f32,
}

#[derive(Debug, Clone)]
struct ClickRipple {
    screen_x: i32,
    screen_y: i32,
    color_rgba: [u8; 4],
    started: Instant,
}

/// Tracks real-time mouse clicks and keyboard shortcuts during recording for video overlays.
pub struct InputOverlayTracker {
    prev_lbutton: bool,
    prev_rbutton: bool,
    prev_mbutton: bool,
    prev_keys: Vec<(i32, &'static str, bool)>,
    ripples: Vec<ClickRipple>,
    active_key_text: Option<(String, Instant)>,
}

impl Default for InputOverlayTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl InputOverlayTracker {
    /// Creates a new tracker polling Win32 async key & mouse states.
    pub fn new() -> Self {
        let mut prev_keys = Vec::with_capacity(56);
        for (vk, label) in MONITORED_KEYS {
            prev_keys.push((*vk, *label, false));
        }
        Self {
            prev_lbutton: false,
            prev_rbutton: false,
            prev_mbutton: false,
            prev_keys,
            ripples: Vec::new(),
            active_key_text: None,
        }
    }

    /// Polls global mouse buttons and keyboard keys and updates timed ripples/HUD labels.
    pub fn poll(&mut self) {
        let now = Instant::now();
        self.ripples.retain(|r| now.duration_since(r.started).as_secs_f32() < 0.75);
        if let Some((_, since)) = &self.active_key_text {
            if now.duration_since(*since).as_secs_f32() >= 1.8 {
                self.active_key_text = None;
            }
        }

        let ldown = is_vk_down(0x01);
        let rdown = is_vk_down(0x02);
        let mdown = is_vk_down(0x04);
        if let Some((cx, cy)) = get_cursor_screen_pos() {
            if ldown && !self.prev_lbutton {
                self.ripples.push(ClickRipple {
                    screen_x: cx,
                    screen_y: cy,
                    color_rgba: [250, 204, 21, 235],
                    started: now,
                });
            }
            if rdown && !self.prev_rbutton {
                self.ripples.push(ClickRipple {
                    screen_x: cx,
                    screen_y: cy,
                    color_rgba: [56, 189, 248, 235],
                    started: now,
                });
            }
            if mdown && !self.prev_mbutton {
                self.ripples.push(ClickRipple {
                    screen_x: cx,
                    screen_y: cy,
                    color_rgba: [192, 132, 252, 235],
                    started: now,
                });
            }
        }
        self.prev_lbutton = ldown;
        self.prev_rbutton = rdown;
        self.prev_mbutton = mdown;

        let ctrl = is_vk_down(0x11);
        let shift = is_vk_down(0x10);
        let alt = is_vk_down(0x12);
        for (vk, label, prev) in &mut self.prev_keys {
            let down = is_vk_down(*vk);
            if down && !*prev {
                let mut parts: Vec<&str> = Vec::new();
                if ctrl {
                    parts.push("CTRL");
                }
                if alt {
                    parts.push("ALT");
                }
                if shift {
                    parts.push("SHIFT");
                }
                parts.push(*label);
                self.active_key_text = Some((parts.join("+"), now));
            }
            *prev = down;
        }
    }

    /// Manually injects a synthetic click ripple at screen coordinates (used by tests & callers).
    pub fn push_click(&mut self, screen_x: i32, screen_y: i32, color_rgba: [u8; 4]) {
        self.ripples.push(ClickRipple {
            screen_x,
            screen_y,
            color_rgba,
            started: Instant::now(),
        });
    }

    /// Manually sets the active keystroke HUD label (used by tests & callers).
    pub fn set_key_label(&mut self, label: impl Into<String>) {
        self.active_key_text = Some((label.into(), Instant::now()));
    }

    /// Composites click ripples, live freehand drawing strokes, and keystroke HUD pill onto bottom-up BGRA.
    pub fn paint_on_bgra_bottom_up(
        &self,
        bgra: &mut [u8],
        rect: CaptureRect,
        show_clicks: bool,
        show_keys: bool,
        live_strokes: &[LiveDrawingStroke],
    ) {
        // 1. Live freehand drawing annotations
        for stroke in live_strokes {
            if stroke.points.len() == 1 {
                let (px, py) = stroke.points[0];
                draw_disc_bgra_bottom_up(
                    bgra,
                    rect,
                    px - rect.x,
                    py - rect.y,
                    (stroke.thickness * 0.5).max(1.5),
                    stroke.color_rgba,
                );
            } else {
                for pair in stroke.points.windows(2) {
                    let (x0, y0) = (pair[0].0 - rect.x, pair[0].1 - rect.y);
                    let (x1, y1) = (pair[1].0 - rect.x, pair[1].1 - rect.y);
                    draw_thick_line_bgra_bottom_up(
                        bgra,
                        rect,
                        x0,
                        y0,
                        x1,
                        y1,
                        stroke.thickness.max(2.0),
                        stroke.color_rgba,
                    );
                }
            }
        }

        // 2. Animated click ripples
        if show_clicks {
            let now = Instant::now();
            for ripple in &self.ripples {
                let t = (now.duration_since(ripple.started).as_secs_f32() / 0.75).clamp(0.0, 1.0);
                let lx = ripple.screen_x - rect.x;
                let ly = ripple.screen_y - rect.y;
                let radius = 10.0 + t * 24.0;
                let alpha = ((1.0 - t) * (ripple.color_rgba[3] as f32)).round() as u8;
                let mut col = ripple.color_rgba;
                col[3] = alpha;
                draw_ring_bgra_bottom_up(bgra, rect, lx, ly, radius, 3.0, col);
            }
        }

        // 3. Keystroke HUD pill
        if show_keys {
            if let Some((ref text, _)) = self.active_key_text {
                draw_keystroke_pill_bgra_bottom_up(bgra, rect, text);
            }
        }
    }
}

/// Composites a rounded-border Picture-in-Picture webcam frame onto bottom-up BGRA.
pub fn paint_webcam_pip_on_bgra_bottom_up(
    bgra: &mut [u8],
    rect: CaptureRect,
    webcam_frame: &RgbaImage,
    corner: WebcamCorner,
    desired_width_px: u32,
) {
    let fw = rect.width as usize;
    let fh = rect.height as usize;
    if fw < 64 || fh < 64 || webcam_frame.width() == 0 || webcam_frame.height() == 0 {
        return;
    }
    let pip_w = desired_width_px.clamp(80, (rect.width / 3).max(80));
    let pip_h = ((webcam_frame.height() as f32 / webcam_frame.width() as f32) * (pip_w as f32))
        .round()
        .clamp(48.0, (rect.height / 3).max(48) as f32) as u32;
    let scaled = DynamicImage::ImageRgba8(webcam_frame.clone())
        .resize_exact(pip_w, pip_h, FilterType::Triangle)
        .to_rgba8();

    let margin = 14i32;
    let ox = match corner {
        WebcamCorner::BottomLeft | WebcamCorner::TopLeft => margin,
        WebcamCorner::BottomRight | WebcamCorner::TopRight => {
            (rect.width as i32 - pip_w as i32 - margin).max(0)
        }
    };
    let oy = match corner {
        WebcamCorner::TopLeft | WebcamCorner::TopRight => margin,
        WebcamCorner::BottomLeft | WebcamCorner::BottomRight => {
            (rect.height as i32 - pip_h as i32 - margin).max(0)
        }
    };

    let pw = pip_w as i32;
    let ph = pip_h as i32;
    for y in -2..(ph + 2) {
        let dy = oy + y;
        if dy < 0 || dy >= rect.height as i32 {
            continue;
        }
        let buf_row = (fh - 1 - dy as usize) * fw * 4;
        for x in -2..(pw + 2) {
            let dx = ox + x;
            if dx < 0 || dx >= rect.width as i32 {
                continue;
            }
            let off = buf_row + (dx as usize) * 4;
            if off + 3 >= bgra.len() {
                continue;
            }
            let is_border = x < 0 || y < 0 || x >= pw || y >= ph;
            if is_border {
                bgra[off] = 248;
                bgra[off + 1] = 189;
                bgra[off + 2] = 56;
                bgra[off + 3] = 255;
            } else {
                let p = scaled.get_pixel(x as u32, y as u32);
                bgra[off] = p[2];
                bgra[off + 1] = p[1];
                bgra[off + 2] = p[0];
                bgra[off + 3] = 255;
            }
        }
    }
}

fn is_vk_down(vk: i32) -> bool {
    unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
}

fn blend_px(bgra: &mut [u8], rect: CaptureRect, x: i32, y: i32, rgba: [u8; 4]) {
    let w = rect.width as i32;
    let h = rect.height as i32;
    if x < 0 || y < 0 || x >= w || y >= h || rgba[3] == 0 {
        return;
    }
    let buf_row = (h - 1 - y) as usize;
    let off = buf_row * (w as usize) * 4 + (x as usize) * 4;
    if off + 3 >= bgra.len() {
        return;
    }
    let a = (rgba[3] as f32) / 255.0;
    let inv = 1.0 - a;
    bgra[off] = (bgra[off] as f32 * inv + rgba[2] as f32 * a).round() as u8;
    bgra[off + 1] = (bgra[off + 1] as f32 * inv + rgba[1] as f32 * a).round() as u8;
    bgra[off + 2] = (bgra[off + 2] as f32 * inv + rgba[0] as f32 * a).round() as u8;
    bgra[off + 3] = 255;
}

fn draw_disc_bgra_bottom_up(
    bgra: &mut [u8],
    rect: CaptureRect,
    cx: i32,
    cy: i32,
    radius: f32,
    rgba: [u8; 4],
) {
    let r = radius.ceil() as i32;
    let r2 = radius * radius;
    for dy in -r..=r {
        for dx in -r..=r {
            if ((dx * dx + dy * dy) as f32) <= r2 {
                blend_px(bgra, rect, cx + dx, cy + dy, rgba);
            }
        }
    }
}

fn draw_ring_bgra_bottom_up(
    bgra: &mut [u8],
    rect: CaptureRect,
    cx: i32,
    cy: i32,
    radius: f32,
    width: f32,
    rgba: [u8; 4],
) {
    let outer = radius + width * 0.5;
    let inner = (radius - width * 0.5).max(0.0);
    let max_r = outer.ceil() as i32;
    for dy in -max_r..=max_r {
        for dx in -max_r..=max_r {
            let d = ((dx * dx + dy * dy) as f32).sqrt();
            if d >= inner && d <= outer {
                blend_px(bgra, rect, cx + dx, cy + dy, rgba);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_thick_line_bgra_bottom_up(
    bgra: &mut [u8],
    rect: CaptureRect,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    thickness: f32,
    rgba: [u8; 4],
) {
    let dx = (x1 - x0) as f32;
    let dy = (y1 - y0) as f32;
    let steps = dx.hypot(dy).ceil().max(1.0) as i32;
    let radius = (thickness * 0.5).max(1.0);
    for i in 0..=steps {
        let t = (i as f32) / (steps as f32);
        let px = (x0 as f32 + dx * t).round() as i32;
        let py = (y0 as f32 + dy * t).round() as i32;
        draw_disc_bgra_bottom_up(bgra, rect, px, py, radius, rgba);
    }
}

fn draw_keystroke_pill_bgra_bottom_up(bgra: &mut [u8], rect: CaptureRect, text: &str) {
    let chars: Vec<char> = text.chars().take(24).collect();
    if chars.is_empty() || rect.width < 120 || rect.height < 60 {
        return;
    }
    let scale = 2i32;
    let glyph_w = 5 * scale;
    let glyph_h = 7 * scale;
    let adv = 6 * scale;
    let text_w = (chars.len() as i32) * adv - scale;
    let pad_x = 14i32;
    let pad_y = 8i32;
    let pill_w = text_w + pad_x * 2;
    let pill_h = glyph_h + pad_y * 2;
    let start_x = ((rect.width as i32) - pill_w) / 2;
    let start_y = (rect.height as i32 - pill_h - 18).max(8);

    for py in 0..pill_h {
        for px in 0..pill_w {
            let is_border = px == 0 || py == 0 || px == pill_w - 1 || py == pill_h - 1;
            let col = if is_border {
                [56, 189, 248, 225]
            } else {
                [18, 22, 30, 215]
            };
            blend_px(bgra, rect, start_x + px, start_y + py, col);
        }
    }

    for (idx, ch) in chars.iter().enumerate() {
        let gx = start_x + pad_x + (idx as i32) * adv;
        let gy = start_y + pad_y;
        let rows = glyph_5x7(*ch);
        for (ry, bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (bits & (1 << (4 - rx))) != 0 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            blend_px(
                                bgra,
                                rect,
                                gx + (rx as i32) * scale + sx,
                                gy + (ry as i32) * scale + sy,
                                [248, 250, 252, 255],
                            );
                        }
                    }
                }
            }
        }
        let _ = glyph_w;
    }
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0E],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1F, 0x01, 0x02, 0x06, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        _ => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    }
}

const MONITORED_KEYS: &[(i32, &str)] = &[
    (0x08, "BKSP"),
    (0x09, "TAB"),
    (0x0D, "ENTER"),
    (0x1B, "ESC"),
    (0x20, "SPACE"),
    (0x25, "LEFT"),
    (0x26, "UP"),
    (0x27, "RIGHT"),
    (0x28, "DOWN"),
    (0x2D, "INS"),
    (0x2E, "DEL"),
    (0x30, "0"),
    (0x31, "1"),
    (0x32, "2"),
    (0x33, "3"),
    (0x34, "4"),
    (0x35, "5"),
    (0x36, "6"),
    (0x37, "7"),
    (0x38, "8"),
    (0x39, "9"),
    (0x41, "A"),
    (0x42, "B"),
    (0x43, "C"),
    (0x44, "D"),
    (0x45, "E"),
    (0x46, "F"),
    (0x47, "G"),
    (0x48, "H"),
    (0x49, "I"),
    (0x4A, "J"),
    (0x4B, "K"),
    (0x4C, "L"),
    (0x4D, "M"),
    (0x4E, "N"),
    (0x4F, "O"),
    (0x50, "P"),
    (0x51, "Q"),
    (0x52, "R"),
    (0x53, "S"),
    (0x54, "T"),
    (0x55, "U"),
    (0x56, "V"),
    (0x57, "W"),
    (0x58, "X"),
    (0x59, "Y"),
    (0x5A, "Z"),
    (0x70, "F1"),
    (0x71, "F2"),
    (0x72, "F3"),
    (0x73, "F4"),
    (0x74, "F5"),
    (0x75, "F6"),
    (0x76, "F7"),
    (0x77, "F8"),
    (0x78, "F9"),
    (0x79, "F10"),
    (0x7A, "F11"),
    (0x7B, "F12"),
];