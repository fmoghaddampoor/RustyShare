//! Local image utilities, metadata handling, and optional image analysis.

use image::{imageops, DynamicImage, ImageDecoder, ImageFormat, ImageReader, Rgba, RgbaImage};
use serde_json::json;
use std::fs::{self, File};
use std::io::Cursor;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) fn write_icon(source: &Path, output: &Path, size: u32) -> Result<(), String> {
    let image = image::open(source)
        .map_err(|err| err.to_string())?
        .into_rgba8();
    let icon = fit_frame(&image, size, size);
    DynamicImage::ImageRgba8(icon)
        .save_with_format(output, ImageFormat::Ico)
        .map_err(|err| err.to_string())
}

fn fit_frame(image: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    let fitted = DynamicImage::ImageRgba8(image.clone())
        .resize(width, height, imageops::FilterType::Lanczos3)
        .into_rgba8();
    let mut canvas = RgbaImage::new(width, height);
    imageops::replace(
        &mut canvas,
        &fitted,
        i64::from((width - fitted.width()) / 2),
        i64::from((height - fitted.height()) / 2),
    );
    canvas
}

pub(crate) fn write_animated_gif(
    frames: &[PathBuf],
    output: &Path,
    delay_ms: u16,
    repeat: Option<u16>,
) -> Result<(), String> {
    if frames.len() < 2 {
        return Err("Choose at least two images".into());
    }
    let first = image::open(&frames[0])
        .map_err(|err| err.to_string())?
        .into_rgba8();
    let (width, height) = first.dimensions();
    let gif_width = u16::try_from(width).map_err(|_| "GIF canvas is too wide")?;
    let gif_height = u16::try_from(height).map_err(|_| "GIF canvas is too tall")?;
    let temporary = sibling_temporary(output);
    let result = (|| {
        let file = File::create(&temporary).map_err(|err| err.to_string())?;
        let mut encoder =
            gif::Encoder::new(file, gif_width, gif_height, &[]).map_err(|err| err.to_string())?;
        if let Some(count) = repeat {
            let repeat = if count == 0 {
                gif::Repeat::Infinite
            } else {
                gif::Repeat::Finite(count)
            };
            encoder.set_repeat(repeat).map_err(|err| err.to_string())?;
        }
        for (index, path) in frames.iter().enumerate() {
            let mut pixels = if index == 0 {
                first.clone()
            } else {
                let image = image::open(path)
                    .map_err(|err| format!("{}: {err}", path.display()))?
                    .into_rgba8();
                fit_frame(&image, width, height)
            }
            .into_raw();
            let mut frame = gif::Frame::from_rgba_speed(gif_width, gif_height, &mut pixels, 10);
            frame.delay = delay_ms.div_ceil(10).max(1);
            frame.dispose = gif::DisposalMethod::Background;
            encoder.write_frame(&frame).map_err(|err| err.to_string())?;
        }
        encoder.into_inner().map_err(|err| err.to_string())?;
        fs::rename(&temporary, output).map_err(|err| err.to_string())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

pub(crate) fn beautify_image(
    source: &RgbaImage,
    padding: u32,
    radius: u32,
    top: [u8; 3],
    bottom: [u8; 3],
) -> RgbaImage {
    let width = source.width() + padding * 2;
    let height = source.height() + padding * 2;
    let mut result = RgbaImage::from_fn(width, height, |_, y| {
        let t = y as f32 / height.saturating_sub(1).max(1) as f32;
        let channel =
            |i: usize| (f32::from(top[i]) * (1.0 - t) + f32::from(bottom[i]) * t).round() as u8;
        Rgba([channel(0), channel(1), channel(2), 255])
    });
    let radius = radius.min(source.width().min(source.height()) / 2) as f32;
    let mut rounded = source.clone();
    for (x, y, pixel) in rounded.enumerate_pixels_mut() {
        let dx = (radius - (x.min(source.width() - 1 - x) as f32 + 0.5)).max(0.0);
        let dy = (radius - (y.min(source.height() - 1 - y) as f32 + 0.5)).max(0.0);
        pixel[3] =
            (f32::from(pixel[3]) * (radius + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0)).round() as u8;
    }
    imageops::overlay(
        &mut result,
        &rounded,
        i64::from(padding),
        i64::from(padding),
    );
    result
}

pub(crate) fn inspect_metadata(path: &Path, ffmpeg: &str) -> Result<String, String> {
    let bytes = fs::metadata(path).map_err(|err| err.to_string())?.len();
    let mut report = format!("{}\nSize: {bytes} bytes\n", path.display());
    if let Ok(reader) = ImageReader::open(path).and_then(|reader| reader.with_guessed_format()) {
        let format = reader.format();
        if let Ok(mut decoder) = reader.into_decoder() {
            let (width, height) = decoder.dimensions();
            report.push_str(&format!(
                "Format: {format:?}\nDimensions: {width} × {height}\nColor: {:?}\n",
                decoder.color_type()
            ));
            if let Some(bytes) = decoder.exif_metadata().map_err(|err| err.to_string())? {
                match exif::Reader::new().read_raw(bytes) {
                    Ok(exif) => {
                        for field in exif.fields() {
                            report.push_str(&format!(
                                "{}: {}\n",
                                field.tag,
                                field.display_value().with_unit(&exif)
                            ));
                        }
                    }
                    Err(err) => report.push_str(&format!("EXIF could not be decoded: {err}\n")),
                }
            }
            if let Some(profile) = decoder.icc_profile().map_err(|err| err.to_string())? {
                report.push_str(&format!("ICC color profile: {} bytes\n", profile.len()));
            }
            if let Some(xmp) = decoder.xmp_metadata().map_err(|err| err.to_string())? {
                report.push_str("\nXMP\n");
                report.push_str(&String::from_utf8_lossy(&xmp));
            }
            return Ok(report);
        }
    }
    let ffmpeg = ffmpeg_exe(ffmpeg)?;
    let probe = Path::new(&ffmpeg).with_file_name("ffprobe.exe");
    let output = Command::new(probe)
        .creation_flags(0x08000000)
        .args([
            "-v",
            "error",
            "-show_format",
            "-show_streams",
            "-show_chapters",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(|err| format!("Could not run ffprobe: {err}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    report.push_str(&String::from_utf8_lossy(&output.stdout));
    Ok(report)
}

pub(crate) fn strip_metadata(source: &Path, output: &Path, ffmpeg: &str) -> Result<(), String> {
    if output.exists() {
        return Err("Choose a new file for the clean copy".into());
    }
    let temporary = sibling_temporary(output);
    let result = (|| {
        let reader = ImageReader::open(source)
            .and_then(|reader| reader.with_guessed_format())
            .map_err(|err| err.to_string())?;
        if matches!(
            reader.format(),
            Some(ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Bmp)
        ) {
            let mut decoder = reader.into_decoder().map_err(|err| err.to_string())?;
            let orientation = decoder.orientation().map_err(|err| err.to_string())?;
            let mut image = DynamicImage::from_decoder(decoder).map_err(|err| err.to_string())?;
            image.apply_orientation(orientation);
            image.save(&temporary).map_err(|err| err.to_string())?;
        } else {
            if source.extension().map(|x| x.to_ascii_lowercase())
                != output.extension().map(|x| x.to_ascii_lowercase())
            {
                return Err("Use the original file extension to preserve the media streams".into());
            }
            let exe = ffmpeg_exe(ffmpeg)?;
            let result = Command::new(exe)
                .creation_flags(0x08000000)
                .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-i"])
                .arg(source)
                .args([
                    "-map",
                    "0:v?",
                    "-map",
                    "0:a?",
                    "-map",
                    "0:s?",
                    "-map_metadata",
                    "-1",
                    "-map_metadata:s",
                    "-1",
                    "-map_chapters",
                    "-1",
                    "-c",
                    "copy",
                ])
                .arg(&temporary)
                .output()
                .map_err(|err| err.to_string())?;
            if !result.status.success() {
                return Err(String::from_utf8_lossy(&result.stderr).trim().to_owned());
            }
        }
        fs::rename(&temporary, output).map_err(|err| err.to_string())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn sibling_temporary(path: &Path) -> PathBuf {
    let leaf = format!(
        ".rustyshare-{}.{}",
        uuid::Uuid::new_v4(),
        path.extension().unwrap_or_default().to_string_lossy()
    );
    path.with_file_name(leaf)
}

fn ffmpeg_exe(configured: &str) -> Result<String, String> {
    crate::recording::resolve_ffmpeg_exe(configured)
        .ok_or_else(|| "Install FFmpeg in Recording settings to work with these formats".into())
}

pub(crate) fn analyze_image(
    path: &Path,
    endpoint: &str,
    model: &str,
    key: &str,
    prompt: &str,
) -> Result<String, String> {
    let endpoint = url::Url::parse(endpoint.trim()).map_err(|err| err.to_string())?;
    if endpoint.scheme() != "https"
        || endpoint.host().is_none()
        || !endpoint.username().is_empty()
        || endpoint.password().is_some()
    {
        return Err("Use the HTTPS chat completions endpoint of a provider you trust".into());
    }
    let image = image::open(path).map_err(|err| err.to_string())?.resize(
        2048,
        2048,
        imageops::FilterType::Lanczos3,
    );
    let mut png = Cursor::new(Vec::new());
    image
        .write_to(&mut png, ImageFormat::Png)
        .map_err(|err| err.to_string())?;
    let data = crate::uploader::crypto::base64_encode(png.get_ref());
    let body = json!({"model": model, "messages": [{"role": "user", "content": [
        {"type":"text", "text": prompt},
        {"type":"image_url", "image_url": {"url": format!("data:image/png;base64,{data}")}}
    ]}]})
    .to_string();
    let response = crate::uploader::http_client::send_http_request(
        "POST",
        endpoint.as_str(),
        &[
            ("Authorization".into(), format!("Bearer {key}")),
            ("Content-Type".into(), "application/json".into()),
        ],
        body.as_bytes(),
        60_000,
    )?;
    if !(200..300).contains(&response.status) {
        return Err(format!("Provider returned HTTP {}", response.status));
    }
    let value: serde_json::Value =
        serde_json::from_slice(&response.body).map_err(|err| err.to_string())?;
    value
        .pointer("/choices/0/message/content")
        .and_then(|value| value.as_str())
        .map(str::to_owned)
        .ok_or_else(|| "The provider returned no text response".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_icons_and_gif_frames_with_requested_dimensions_and_duration() {
        let folder =
            std::env::temp_dir().join(format!("rustyshare-media-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&folder).unwrap();
        let first = folder.join("first.png");
        let second = folder.join("second.png");
        let icon = folder.join("first.ico");
        let animation = folder.join("animation.gif");
        RgbaImage::from_pixel(4, 2, Rgba([255, 0, 0, 255]))
            .save(&first)
            .unwrap();
        RgbaImage::from_pixel(2, 2, Rgba([0, 0, 255, 255]))
            .save(&second)
            .unwrap();
        write_icon(&first, &icon, 32).unwrap();
        let icon = image::open(icon).unwrap().into_rgba8();
        assert_eq!(icon.dimensions(), (32, 32));
        assert_eq!(icon.get_pixel(0, 0)[3], 0);
        write_animated_gif(&[first, second], &animation, 57, Some(2)).unwrap();
        let mut gif = gif::DecodeOptions::new()
            .read_info(File::open(animation).unwrap())
            .unwrap();
        assert_eq!((gif.width(), gif.height()), (4, 2));
        assert_eq!(gif.read_next_frame().unwrap().unwrap().delay, 6);
        assert_eq!(gif.read_next_frame().unwrap().unwrap().delay, 6);
        assert!(gif.read_next_frame().unwrap().is_none());
        assert_eq!(gif.repeat(), gif::Repeat::Finite(2));
        drop(gif);
        fs::remove_dir_all(folder).unwrap();
    }
}
