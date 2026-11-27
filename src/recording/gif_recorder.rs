use crate::capture::{generate_thumbnail, CaptureRect, GdiRegionCapturer};
use crate::config::GifSettings;
use crate::recording::{CompletedRecording, RecordingMode, RecordingState};
use gif::{Encoder, Frame, Repeat};
use image::imageops::FilterType;
use image::{DynamicImage, ImageBuffer, Rgba, RgbaImage};
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

/// Encodes a sequence of RGBA frames into an infinite-looping animated GIF file.
pub fn encode_rgba_frames_to_gif(
    output_path: &Path,
    frames: &[(RgbaImage, u16)],
    quantization_speed: i32,
) -> Result<(), String> {
    let Some((first_img, _)) = frames.first() else {
        return Err("Cannot encode GIF with zero frames".to_string());
    };
    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("Failed to create GIF parent dir: {err}"))?;
    }
    let width = first_img.width() as u16;
    let height = first_img.height() as u16;
    let file = File::create(output_path)
        .map_err(|err| format!("Failed to create GIF {}: {err}", output_path.display()))?;
    let writer = BufWriter::new(file);
    let mut encoder = Encoder::new(writer, width, height, &[])
        .map_err(|err| format!("Failed to initialize GIF encoder: {err}"))?;
    encoder
        .set_repeat(Repeat::Infinite)
        .map_err(|err| format!("Failed to set GIF loop repeat: {err}"))?;

    let speed = quantization_speed.clamp(1, 30);
    for (img, delay_cs) in frames {
        let mut raw = img.as_raw().clone();
        let mut frame = Frame::from_rgba_speed(width, height, &mut raw, speed);
        frame.delay = (*delay_cs).max(2);
        encoder
            .write_frame(&frame)
            .map_err(|err| format!("Failed to write GIF frame: {err}"))?;
    }
    Ok(())
}

/// Spawns a background animated GIF recording thread for `rect`.
pub fn run_gif_recording_thread(
    rect: CaptureRect,
    output_path: PathBuf,
    thumbnail_path: PathBuf,
    gif_settings: GifSettings,
    max_duration_secs: Option<f64>,
    shared: Arc<RecordingState>,
) -> thread::JoinHandle<Result<CompletedRecording, String>> {
    thread::Builder::new()
        .name("rustyshare-gif-rec".to_string())
        .spawn(move || {
            record_gif_loop(
                rect,
                output_path,
                thumbnail_path,
                gif_settings,
                max_duration_secs,
                shared,
            )
        })
        .expect("Failed to spawn GIF recording thread")
}

fn record_gif_loop(
    rect: CaptureRect,
    output_path: PathBuf,
    thumbnail_path: PathBuf,
    gif_settings: GifSettings,
    max_duration_secs: Option<f64>,
    shared: Arc<RecordingState>,
) -> Result<CompletedRecording, String> {
    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("Failed to create GIF dir {}: {err}", parent.display()))?;
    }

    let mut capturer = GdiRegionCapturer::new(rect)?;
    let scale = gif_settings.scale.clamp(0.25, 1.0);
    let target_w = ((rect.width as f32 * scale).round() as u32).max(2);
    let target_h = ((rect.height as f32 * scale).round() as u32).max(2);

    let file = File::create(&output_path)
        .map_err(|err| format!("Failed to create GIF {}: {err}", output_path.display()))?;
    let writer = BufWriter::new(file);
    let mut encoder = Encoder::new(writer, target_w as u16, target_h as u16, &[])
        .map_err(|err| format!("Failed to initialize GIF encoder: {err}"))?;
    encoder
        .set_repeat(Repeat::Infinite)
        .map_err(|err| format!("Failed to set GIF repeat: {err}"))?;

    let fps = gif_settings.fps.clamp(2, 30);
    let delay_cs = ((100.0 / (fps as f32)).round() as u16).max(2);
    let frame_interval = Duration::from_secs_f64(1.0 / (fps as f64));
    let speed = gif_settings.quantization_speed.clamp(1, 30);

    let mut thumb_saved: Option<PathBuf> = None;
    let mut active_elapsed = Duration::ZERO;
    let mut last_tick = Instant::now();
    let mut next_frame_at = Duration::ZERO;

    while !shared.stop_flag.load(Ordering::Relaxed) {
        let now = Instant::now();
        let delta = now.saturating_duration_since(last_tick);
        last_tick = now;

        if shared.paused_flag.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(20));
            continue;
        }

        active_elapsed += delta;
        shared
            .elapsed_ms
            .store(active_elapsed.as_millis() as u64, Ordering::Relaxed);

        if let Some(limit) = max_duration_secs {
            if active_elapsed.as_secs_f64() >= limit {
                break;
            }
        }

        if active_elapsed >= next_frame_at {
            let rgba = capturer.capture_rgba()?;
            let mut img = ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(rect.width, rect.height, rgba)
                .ok_or_else(|| "GIF frame size mismatch".to_string())?;
            if target_w != rect.width || target_h != rect.height {
                img = DynamicImage::ImageRgba8(img)
                    .resize_exact(target_w, target_h, FilterType::Triangle)
                    .to_rgba8();
            }
            if thumb_saved.is_none() {
                thumb_saved = generate_thumbnail(&img, &thumbnail_path, 480, 300).ok();
            }
            let mut raw = img.into_raw();
            let mut frame =
                Frame::from_rgba_speed(target_w as u16, target_h as u16, &mut raw, speed);
            frame.delay = delay_cs;
            encoder
                .write_frame(&frame)
                .map_err(|err| format!("Failed to encode GIF frame: {err}"))?;

            next_frame_at += frame_interval;
            if next_frame_at + frame_interval < active_elapsed {
                next_frame_at = active_elapsed;
            }
        }

        thread::sleep(Duration::from_millis(8));
    }

    let duration_secs = active_elapsed.as_secs_f64().max(0.1);
    Ok(CompletedRecording {
        mode: RecordingMode::Gif,
        file_path: output_path,
        thumbnail_path: thumb_saved,
        width: target_w,
        height: target_h,
        duration_secs,
    })
}