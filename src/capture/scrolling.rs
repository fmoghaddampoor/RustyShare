use crate::capture::{capture_rect, CaptureRect};
use crossbeam_channel::Receiver;
use image::{imageops, RgbaImage};
use std::thread;
use std::time::Duration;

const MOUSEEVENTF_WHEEL: u32 = 0x0800;

#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(vKey: i32) -> i16;
    fn mouse_event(dwFlags: u32, dx: i32, dy: i32, dwData: u32, dwExtraInfo: usize);
    fn SetCursorPos(X: i32, Y: i32) -> i32;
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
    let Some(first) = frames.first() else {
        return RgbaImage::new(1, 1);
    };
    if frames.len() == 1 {
        return first.clone();
    }

    let w = first.width();
    let mut slices: Vec<(RgbaImage, u32)> = vec![(first.clone(), 0)];
    let mut prev = first;

    for next in &frames[1..] {
        if next.width() != w || next.height() == 0 {
            continue;
        }
        if frames_nearly_identical(prev, next) {
            continue;
        }
        let start_y = match detect_vertical_overlap(prev, next) {
            Some(ov) if ov < next.height() => ov,
            _ => 0,
        };
        if start_y < next.height() {
            slices.push((next.clone(), start_y));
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
            let sub = imageops::crop_imm(&img, 0, start_y, w, copy_h).to_image();
            imageops::replace(&mut out, &sub, 0, dst_y);
            dst_y += copy_h as i64;
        }
    }
    out
}

/// Starts a background scrolling capture session over `rect` and streams status/result updates.
pub fn capture_scrolling_region_async(
    rect: CaptureRect,
    max_frames: usize,
    delay_ms: u64,
) -> Receiver<ScrollingCaptureUpdate> {
    let (tx, rx) = crossbeam_channel::unbounded();
    let max_frames = max_frames.clamp(2, 40);
    let delay_ms = delay_ms.clamp(120, 1500);

    thread::spawn(move || {
        thread::sleep(Duration::from_millis(120));
        let mut frames: Vec<RgbaImage> = Vec::with_capacity(max_frames);
        match capture_rect(rect).and_then(|f| f.to_rgba_image()) {
            Ok(first) => {
                frames.push(first);
                let _ = tx.send(ScrollingCaptureUpdate::Progress { frames: 1 });
            }
            Err(err) => {
                let _ = tx.send(ScrollingCaptureUpdate::Failed(err));
                return;
            }
        }

        let center_x = rect.x + (rect.width as i32) / 2;
        let center_y = rect.y + (rect.height as i32) / 2;
        let mut unchanged_streak = 0u32;

        for _ in 1..max_frames {
            // Allow Esc key at any time to stop scrolling cleanly and stitch what was captured so far
            const VK_ESCAPE: i32 = 0x1B;
            let esc_down = unsafe { (GetAsyncKeyState(VK_ESCAPE) as u16 & 0x8000) != 0 };
            if esc_down {
                break;
            }

            unsafe {
                let _ = SetCursorPos(center_x, center_y);
                mouse_event(MOUSEEVENTF_WHEEL, 0, 0, (-360i32) as u32, 0);
            }
            thread::sleep(Duration::from_millis(delay_ms));

            match capture_rect(rect).and_then(|f| f.to_rgba_image()) {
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

        let stitched = stitch_vertical_frames(&frames);
        let _ = tx.send(ScrollingCaptureUpdate::Completed(stitched));
    });

    rx
}