use crate::capture::{capture_rect, CaptureRect};
use crossbeam_channel::Receiver;
use image::{imageops, RgbaImage};
use std::thread;
use std::time::Duration;

const MOUSEEVENTF_WHEEL: u32 = 0x0800;
const KEYEVENTF_KEYUP: u32 = 0x0002;
const VK_NEXT: u8 = 0x22;
const VK_DOWN: u8 = 0x28;

#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(vKey: i32) -> i16;
    fn mouse_event(dwFlags: u32, dx: i32, dy: i32, dwData: u32, dwExtraInfo: usize);
    fn keybd_event(bVk: u8, bScan: u8, dwFlags: u32, dwExtraInfo: usize);
    fn SetCursorPos(X: i32, Y: i32) -> i32;
}

/// Scroll input strategy used during automated scrolling capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScrollMethod {
    #[default]
    MouseWheel,
    PageDown,
    DownArrow,
}

/// Configuration for `capture_scrolling_region_with_options`.
#[derive(Debug, Clone, Copy)]
pub struct ScrollingOptions {
    pub max_frames: usize,
    pub delay_ms: u64,
    pub method: ScrollMethod,
    pub horizontal: bool,
    pub top_trim_px: u32,
    pub bottom_trim_px: u32,
    pub right_trim_px: u32,
    pub overlap_px: Option<u32>,
    pub start_delay_ms: u64,
    pub scroll_to_start: bool,
    pub auto_ignore_bottom_edge: bool,
}

impl Default for ScrollingOptions {
    fn default() -> Self {
        Self {
            max_frames: 30,
            delay_ms: 280,
            method: ScrollMethod::MouseWheel,
            horizontal: false,
            top_trim_px: 0,
            bottom_trim_px: 0,
            right_trim_px: 0,
            overlap_px: None,
            start_delay_ms: 120,
            scroll_to_start: false,
            auto_ignore_bottom_edge: false,
        }
    }
}

/// Progress / result event emitted by a background scrolling capture worker.
#[derive(Debug, Clone)]
pub enum ScrollingCaptureUpdate {
    Progress { frames: usize },
    Completed(RgbaImage),
    Failed(String),
}

fn mean_strip_diff(a: &RgbaImage, y_a: u32, b: &RgbaImage, y_b: u32, height: u32) -> f32 {
    let w = a.width().min(b.width());
    if w == 0 || height == 0 {
        return f32::MAX;
    }
    let x_start = (w / 10).min(w.saturating_sub(1));
    let x_end = ((w * 9) / 10).max(x_start + 1).min(w);
    let step_x = ((x_end - x_start) / 48).max(1);
    let step_y = (height / 16).max(1);

    let mut total = 0u64;
    let mut count = 0u64;
    let mut dy = 0u32;
    while dy < height {
        let mut x = x_start;
        while x < x_end {
            let pa = a.get_pixel(x, y_a + dy).0;
            let pb = b.get_pixel(x, y_b + dy).0;
            total += (pa[0] as i32 - pb[0] as i32).unsigned_abs() as u64
                + (pa[1] as i32 - pb[1] as i32).unsigned_abs() as u64
                + (pa[2] as i32 - pb[2] as i32).unsigned_abs() as u64;
            count += 3;
            x += step_x;
        }
        dy += step_y;
    }
    if count == 0 {
        f32::MAX
    } else {
        total as f32 / count as f32
    }
}

fn frames_nearly_identical(a: &RgbaImage, b: &RgbaImage) -> bool {
    if a.width() != b.width() || a.height() != b.height() || a.height() < 8 {
        return false;
    }
    let y0 = a.height() / 10;
    let h = ((a.height() * 8) / 10).max(1);
    mean_strip_diff(a, y0, b, y0, h) < 2.0
}

fn detect_vertical_overlap(prev: &RgbaImage, next: &RgbaImage) -> Option<u32> {
    let h = prev.height().min(next.height());
    if h < 48 || prev.width() != next.width() {
        return None;
    }
    // Skip static sticky headers/footers on top/bottom edges when matching scrolled content
    let pad = (h / 16).min(12);
    if h <= pad * 2 + 20 {
        return None;
    }
    let min_ov = (pad * 2 + 16).min(h - 4);
    let max_ov = h - 4;

    let eval_overlap = |ov: u32| -> f32 {
        let cmp_h = ov.saturating_sub(pad * 2).min(96);
        if cmp_h < 12 {
            return f32::MAX;
        }
        let y_next = pad;
        let y_prev = y_next + (h - ov);
        if y_prev + cmp_h > prev.height() || y_next + cmp_h > next.height() {
            return f32::MAX;
        }
        mean_strip_diff(prev, y_prev, next, y_next, cmp_h)
    };

    let mut best_ov = None;
    let mut best_err = f32::MAX;

    let mut ov = min_ov;
    while ov <= max_ov {
        let err = eval_overlap(ov);
        if err < best_err {
            best_err = err;
            best_ov = Some(ov);
        }
        ov += 4;
    }

    if let Some(coarse) = best_ov {
        let lo = coarse.saturating_sub(4).max(min_ov);
        let hi = (coarse + 4).min(max_ov);
        for fine in lo..=hi {
            let err = eval_overlap(fine);
            if err < best_err {
                best_err = err;
                best_ov = Some(fine);
            }
        }
    }

    if best_err < 10.0 {
        best_ov
    } else {
        None
    }
}

/// Stitches consecutive vertically-scrolled screenshots into a single tall `RgbaImage`.
pub fn stitch_vertical_frames(frames: &[RgbaImage]) -> RgbaImage {
    stitch_vertical_with_overlap(frames, None)
}

fn stitch_vertical_with_overlap(frames: &[RgbaImage], overlap: Option<u32>) -> RgbaImage {
    let Some(first) = frames.first() else {
        return RgbaImage::new(1, 1);
    };
    if frames.len() == 1 {
        return first.clone();
    }

    let w = first.width();
    let mut slices = vec![(first, 0)];
    let mut prev = first;

    for next in &frames[1..] {
        if next.width() != w || next.height() == 0 {
            continue;
        }
        if frames_nearly_identical(prev, next) {
            continue;
        }
        let start_y = match overlap.map(|n| n.min(next.height() - 1)).or_else(|| detect_vertical_overlap(prev, next)) {
            Some(ov) if ov < next.height() => ov,
            _ => 0,
        };
        if start_y < next.height() {
            slices.push((next, start_y));
        }
        prev = next;
    }

    let total_h: u32 = slices
        .iter()
        .map(|(img, sy)| img.height().saturating_sub(*sy))
        .sum::<u32>()
        .max(1);

    let mut out = RgbaImage::new(w, total_h);
    let mut dst_y = 0i64;
    for (img, start_y) in slices {
        let copy_h = img.height().saturating_sub(start_y);
        if copy_h > 0 {
            let sub = imageops::crop_imm(img, 0, start_y, w, copy_h).to_image();
            imageops::replace(&mut out, &sub, 0, dst_y);
            dst_y += copy_h as i64;
        }
    }
    out
}

/// Stitches horizontally scrolled frames left-to-right into one panoramic `RgbaImage`.
pub fn stitch_horizontal_frames(frames: &[RgbaImage]) -> RgbaImage {
    stitch_horizontal_with_overlap(frames, None)
}

fn stitch_horizontal_with_overlap(frames: &[RgbaImage], overlap: Option<u32>) -> RgbaImage {
    if frames.is_empty() {
        return RgbaImage::new(1, 1);
    }
    if frames.len() == 1 {
        return frames[0].clone();
    }
    let w = frames[0].width();
    let h = frames[0].height();
    let mut slices = vec![(&frames[0], 0)];
    for frame in &frames[1..] {
        if frame.width() != w || frame.height() != h {
            continue;
        }
        let prev = slices.last().unwrap().0;
        if frames_nearly_identical(prev, frame) {
            continue;
        }
        let overlap_col = overlap.map(|n| n.min(w.saturating_sub(1))).or_else(|| find_horizontal_overlap(prev, frame));
        let start_x = overlap_col.unwrap_or(0);
        if start_x < w {
            slices.push((frame, start_x));
        }
    }
    let total_w: u32 = slices
        .iter()
        .map(|(img, sx)| img.width().saturating_sub(*sx))
        .sum::<u32>()
        .max(1);
    let mut out = RgbaImage::new(total_w, h);
    let mut dst_x = 0i64;
    for (img, start_x) in slices {
        let copy_w = img.width().saturating_sub(start_x);
        if copy_w > 0 {
            let sub = imageops::crop_imm(img, start_x, 0, copy_w, h).to_image();
            imageops::replace(&mut out, &sub, dst_x, 0);
            dst_x += copy_w as i64;
        }
    }
    out
}

fn find_horizontal_overlap(prev: &RgbaImage, next: &RgbaImage) -> Option<u32> {
    let w = prev.width();
    let h = prev.height();
    let sample_h = h.min(120);
    let y_step = (h / sample_h.max(1)).max(1);
    let band_w = (w / 4).clamp(16, 80);
    if w <= band_w + 8 {
        return None;
    }
    let src_x = w - band_w;
    let mut best_x = None;
    let mut best_err = u64::MAX;
    for cand_x in 0..(w - band_w) {
        let mut err = 0u64;
        let mut count = 0u64;
        for dx in (0..band_w).step_by(2) {
            for y in (0..h).step_by(y_step as usize) {
                let p1 = prev.get_pixel(src_x + dx, y).0;
                let p2 = next.get_pixel(cand_x + dx, y).0;
                err += (p1[0] as i32 - p2[0] as i32).unsigned_abs() as u64
                    + (p1[1] as i32 - p2[1] as i32).unsigned_abs() as u64
                    + (p1[2] as i32 - p2[2] as i32).unsigned_abs() as u64;
                count += 3;
            }
        }
        let avg = err / count.max(1);
        if avg < 8 && err < best_err {
            best_err = err;
            best_x = Some(cand_x + band_w);
        }
    }
    best_x
}

/// Starts a background scrolling capture session over `rect` and streams status/result updates.
pub fn capture_scrolling_region_async(
    rect: CaptureRect,
    max_frames: usize,
    delay_ms: u64,
) -> Receiver<ScrollingCaptureUpdate> {
    capture_scrolling_region_with_options(
        rect,
        ScrollingOptions {
            max_frames,
            delay_ms,
            ..ScrollingOptions::default()
        },
    )
}

/// Starts a background scrolling capture session using explicit `ScrollingOptions`.
pub fn capture_scrolling_region_with_options(
    rect: CaptureRect,
    options: ScrollingOptions,
) -> Receiver<ScrollingCaptureUpdate> {
    let (tx, rx) = crossbeam_channel::unbounded();
    let max_frames = options.max_frames.clamp(2, 100);
    let delay_ms = options.delay_ms.clamp(120, 1500);
    let method = options.method;
    let horizontal = options.horizontal;
    let top_trim = options.top_trim_px;
    let bottom_trim = options.bottom_trim_px;

    let available_trim = rect.height.saturating_sub(16);
    let top = top_trim.min(available_trim);
    let bottom = bottom_trim.min(available_trim - top);
    let right = options.right_trim_px.min(rect.width.saturating_sub(16));
    let eff_rect = CaptureRect::new(rect.x, rect.y + top as i32, rect.width - right, rect.height - top - bottom);

    thread::spawn(move || {
        thread::sleep(Duration::from_millis(options.start_delay_ms.clamp(120, 10_000)));
        if options.scroll_to_start {
            let center_x = eff_rect.x + eff_rect.width as i32 / 2;
            let center_y = eff_rect.y + eff_rect.height as i32 / 2;
            unsafe {
                let _ = SetCursorPos(center_x, center_y);
                keybd_event(0x11, 0, 0, 0); // Ctrl+Home
                keybd_event(0x24, 0, 0, 0);
                keybd_event(0x24, 0, KEYEVENTF_KEYUP, 0);
                keybd_event(0x11, 0, KEYEVENTF_KEYUP, 0);
            }
            thread::sleep(Duration::from_millis(delay_ms));
        }
        let mut frames: Vec<RgbaImage> = Vec::with_capacity(max_frames);
        match capture_rect(eff_rect).and_then(|f| f.to_rgba_image()) {
            Ok(first) => {
                frames.push(first);
                let _ = tx.send(ScrollingCaptureUpdate::Progress { frames: 1 });
            }
            Err(err) => {
                let _ = tx.send(ScrollingCaptureUpdate::Failed(err));
                return;
            }
        }

        let center_x = eff_rect.x + (eff_rect.width as i32) / 2;
        let center_y = eff_rect.y + (eff_rect.height as i32) / 2;
        let mut unchanged_streak = 0u32;

        for _ in 1..max_frames {
            const VK_ESCAPE: i32 = 0x1B;
            const VK_RIGHT: u8 = 0x27;
            let esc_down = unsafe { (GetAsyncKeyState(VK_ESCAPE) as u16 & 0x8000) != 0 };
            if esc_down {
                break;
            }

            unsafe {
                let _ = SetCursorPos(center_x, center_y);
                if horizontal {
                    for _ in 0..4 {
                        keybd_event(VK_RIGHT, 0, 0, 0);
                        keybd_event(VK_RIGHT, 0, KEYEVENTF_KEYUP, 0);
                    }
                } else {
                    match method {
                        ScrollMethod::MouseWheel => {
                            mouse_event(MOUSEEVENTF_WHEEL, 0, 0, (-360i32) as u32, 0);
                        }
                        ScrollMethod::PageDown => {
                            keybd_event(VK_NEXT, 0, 0, 0);
                            keybd_event(VK_NEXT, 0, KEYEVENTF_KEYUP, 0);
                        }
                        ScrollMethod::DownArrow => {
                            for _ in 0..3 {
                                keybd_event(VK_DOWN, 0, 0, 0);
                                keybd_event(VK_DOWN, 0, KEYEVENTF_KEYUP, 0);
                            }
                        }
                    }
                }
            }
            thread::sleep(Duration::from_millis(delay_ms));

            match capture_rect(eff_rect).and_then(|f| f.to_rgba_image()) {
                Ok(next) => {
                    let same = frames
                        .last()
                        .is_some_and(|prev| frames_nearly_identical(prev, &next));
                    if same {
                        unchanged_streak += 1;
                        if unchanged_streak >= 2 {
                            break;
                        }
                    } else {
                        unchanged_streak = 0;
                        frames.push(next);
                        let _ = tx.send(ScrollingCaptureUpdate::Progress {
                            frames: frames.len(),
                        });
                    }
                }
                Err(_) => break,
            }
        }

        if !horizontal && options.auto_ignore_bottom_edge {
            trim_shared_footer(&mut frames);
        }
        let stitched = if horizontal {
            stitch_horizontal_with_overlap(&frames, options.overlap_px)
        } else {
            stitch_vertical_with_overlap(&frames, options.overlap_px)
        };
        let _ = tx.send(ScrollingCaptureUpdate::Completed(stitched));
    });

    rx
}

fn trim_shared_footer(frames: &mut [RgbaImage]) {
    let Some(first) = frames.first() else { return };
    if frames.len() < 2 {
        return;
    }
    let (width, height) = first.dimensions();
    let stride = width as usize * 4;
    let identical_rows = (1..=height / 4)
        .take_while(|&offset| {
            let start = (height - offset) as usize * stride;
            let row = &first.as_raw()[start..start + stride];
            frames[1..].iter().all(|image| &image.as_raw()[start..start + stride] == row)
        })
        .count() as u32;
    // Require a distinct boundary so a large stationary area is not mistaken for a footer.
    if identical_rows >= 4 && identical_rows < height / 4 {
        for image in frames {
            *image = imageops::crop_imm(image, 0, 0, width, height - identical_rows).to_image();
        }
    }
}
