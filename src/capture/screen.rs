use crate::capture::monitors::{
    enumerate_monitors, get_active_window_rect, get_primary_monitor_rect, get_virtual_screen_rect,
    CaptureRect,
};
use crate::config::ImageFormatSetting;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType as PngCompression, FilterType as PngFilter, PngEncoder};
use image::imageops::FilterType;
use image::{DynamicImage, ExtendedColorType, ImageBuffer, ImageEncoder, ImageFormat, Rgba, RgbaImage};
use std::fs::{self, File};
use std::io::BufWriter;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::ptr;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
    SRCCOPY,
};

/// Raw captured RGBA desktop frame with its virtual desktop origin.
#[derive(Debug, Clone)]
pub struct CapturedFrame {
    pub width: u32,
    pub height: u32,
    pub origin_x: i32,
    pub origin_y: i32,
    pub rgba: Vec<u8>,
}

impl CapturedFrame {
    /// Converts this frame into an `image::RgbaImage`.
    pub fn to_rgba_image(&self) -> Result<RgbaImage, String> {
        ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(self.width, self.height, self.rgba.clone())
            .ok_or_else(|| "Captured buffer size mismatch".to_string())
    }

    /// Moves the backing pixel buffer into an `image::RgbaImage` without cloning.
    pub fn into_rgba_image(self) -> Result<RgbaImage, String> {
        ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(self.width, self.height, self.rgba)
            .ok_or_else(|| "Captured buffer size mismatch".to_string())
    }
}

/// Reusable Win32 GDI screen capturer for a fixed rectangular region.
pub struct GdiRegionCapturer {
    rect: CaptureRect,
    screen_dc: HDC,
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    bits_ptr: *const u8,
    bgra_bottom_up: Vec<u8>,
}

impl GdiRegionCapturer {
    /// Allocates GDI resources and a top-down DIBSection for the specified region.
    pub fn new(rect: CaptureRect) -> Result<Self, String> {
        if rect.width == 0 || rect.height == 0 {
            return Err("Capture rectangle must have non-zero width and height".to_string());
        }
        unsafe {
            let screen_dc = GetDC(None);
            if screen_dc.0.is_null() {
                return Err("GetDC(NULL) failed".to_string());
            }
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.0.is_null() {
                ReleaseDC(None, screen_dc);
                return Err("CreateCompatibleDC failed".to_string());
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: rect.width as i32,
                    biHeight: -(rect.height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [Default::default()],
            };
            let mut bits_raw: *mut std::ffi::c_void = ptr::null_mut();
            let bitmap = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_raw, None, 0)
                .map_err(|err| {
                    let _ = DeleteDC(mem_dc);
                    ReleaseDC(None, screen_dc);
                    format!("CreateDIBSection failed: {err}")
                })?;
            if bitmap.0.is_null() || bits_raw.is_null() {
                let _ = DeleteDC(mem_dc);
                ReleaseDC(None, screen_dc);
                return Err("CreateDIBSection returned null buffer".to_string());
            }
            let old_obj = SelectObject(mem_dc, bitmap);
            let byte_len = (rect.width as usize) * (rect.height as usize) * 4;
            Ok(Self {
                rect,
                screen_dc,
                mem_dc,
                bitmap,
                old_obj,
                bits_ptr: bits_raw as *const u8,
                bgra_bottom_up: vec![0u8; byte_len],
            })
        }
    }

    /// Returns the capture rectangle.
    pub fn rect(&self) -> CaptureRect {
        self.rect
    }

    fn blit(&self) -> Result<(), String> {
        unsafe {
            // Use SRCCOPY directly without CAPTUREBLT to avoid DWM composition stalls when capturing.
            BitBlt(
                self.mem_dc,
                0,
                0,
                self.rect.width as i32,
                self.rect.height as i32,
                self.screen_dc,
                self.rect.x,
                self.rect.y,
                SRCCOPY,
            )
            .map_err(|err| format!("BitBlt failed: {err}"))
        }
    }

    /// Captures a top-down RGBA byte buffer (`width * height * 4` bytes).
    pub fn capture_rgba(&mut self) -> Result<Vec<u8>, String> {
        self.blit()?;
        let byte_len = (self.rect.width as usize) * (self.rect.height as usize) * 4;
        let src = unsafe { std::slice::from_raw_parts(self.bits_ptr, byte_len) };
        let mut rgba = vec![0u8; byte_len];
        for (dst_px, src_px) in rgba.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
            dst_px[0] = src_px[2];
            dst_px[1] = src_px[1];
            dst_px[2] = src_px[0];
            dst_px[3] = 255;
        }
        Ok(rgba)
    }

    /// Captures a bottom-up BGRA slice suitable for Windows Media Foundation `MFVideoFormat_RGB32`.
    pub fn capture_bgra_bottom_up(&mut self) -> Result<&[u8], String> {
        self.blit()?;
        let width = self.rect.width as usize;
        let height = self.rect.height as usize;
        let stride = width * 4;
        let src = unsafe { std::slice::from_raw_parts(self.bits_ptr, stride * height) };
        for y in 0..height {
            let src_start = y * stride;
            let dst_start = (height - 1 - y) * stride;
            self.bgra_bottom_up[dst_start..dst_start + stride]
                .copy_from_slice(&src[src_start..src_start + stride]);
        }
        Ok(&self.bgra_bottom_up)
    }
}

impl Drop for GdiRegionCapturer {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.mem_dc, self.old_obj);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.mem_dc);
            ReleaseDC(None, self.screen_dc);
        }
    }
}

/// Captures an explicit virtual-desktop rectangle as a `CapturedFrame`.
pub fn capture_rect(rect: CaptureRect) -> Result<CapturedFrame, String> {
    let mut capturer = GdiRegionCapturer::new(rect)?;
    let rgba = capturer.capture_rgba()?;
    Ok(CapturedFrame {
        width: rect.width,
        height: rect.height,
        origin_x: rect.x,
        origin_y: rect.y,
        rgba,
    })
}

/// Captures the entire virtual desktop spanning all connected monitors.
pub fn capture_virtual_screen() -> Result<CapturedFrame, String> {
    capture_rect(get_virtual_screen_rect())
}

/// Captures the primary monitor.
pub fn capture_primary_monitor() -> Result<CapturedFrame, String> {
    capture_rect(get_primary_monitor_rect())
}

/// Captures a specific monitor by index.
pub fn capture_monitor(index: usize) -> Result<CapturedFrame, String> {
    let monitors = enumerate_monitors();
    let monitor = monitors
        .get(index)
        .ok_or_else(|| format!("Monitor index {index} not found (count={})", monitors.len()))?;
    capture_rect(monitor.rect)
}

/// Captures the current foreground active window.
pub fn capture_active_window() -> Result<CapturedFrame, String> {
    let rect = get_active_window_rect()?;
    capture_rect(rect)
}

/// Saves an `RgbaImage` in PNG, JPEG, WebP, BMP, TIFF, or GIF format.
pub fn save_image_to_file(
    image: &RgbaImage,
    path: &Path,
    format: ImageFormatSetting,
) -> Result<(), String> {
    save_image_internal(image, path, format, false)
}

/// Saves an `RgbaImage` with PNG optimization and optional auto-JPEG fallback when exceeding `auto_jpeg_threshold_kb`.
pub fn save_image_with_options(
    image: &RgbaImage,
    path: &Path,
    format: ImageFormatSetting,
    optimize_png: bool,
    auto_jpeg_threshold_kb: u32,
) -> Result<PathBuf, String> {
    if format == ImageFormatSetting::Png && auto_jpeg_threshold_kb > 0 {
        let mut png_buf = Vec::new();
        let compression = if optimize_png {
            PngCompression::Best
        } else {
            PngCompression::Default
        };
        let filter = if optimize_png {
            PngFilter::Adaptive
        } else {
            PngFilter::Sub
        };
        let encoder = PngEncoder::new_with_quality(&mut png_buf, compression, filter);
        encoder
            .write_image(
                image.as_raw(),
                image.width(),
                image.height(),
                ExtendedColorType::Rgba8,
            )
            .map_err(|err| format!("Failed to encode PNG: {err}"))?;
        let threshold_bytes = (auto_jpeg_threshold_kb as usize) * 1024;
        if png_buf.len() > threshold_bytes {
            let jpg_path = path.with_extension("jpg");
            save_image_internal(image, &jpg_path, ImageFormatSetting::Jpeg { quality: 92 }, false)?;
            return Ok(jpg_path);
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("Failed to create parent dir {}: {err}", parent.display()))?;
        }
        fs::write(path, &png_buf)
            .map_err(|err| format!("Failed to write PNG {}: {err}", path.display()))?;
        return Ok(path.to_path_buf());
    }
    save_image_internal(image, path, format, optimize_png)?;
    Ok(path.to_path_buf())
}

fn save_image_internal(
    image: &RgbaImage,
    path: &Path,
    format: ImageFormatSetting,
    optimize_png: bool,
) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Failed to create parent dir {}: {err}", parent.display()))?;
    }
    match format {
        ImageFormatSetting::Png => {
            if optimize_png {
                let file = File::create(path)
                    .map_err(|err| format!("Failed to create PNG {}: {err}", path.display()))?;
                let writer = BufWriter::new(file);
                let encoder = PngEncoder::new_with_quality(
                    writer,
                    PngCompression::Best,
                    PngFilter::Adaptive,
                );
                encoder
                    .write_image(
                        image.as_raw(),
                        image.width(),
                        image.height(),
                        ExtendedColorType::Rgba8,
                    )
                    .map_err(|err| format!("Failed to save optimized PNG {}: {err}", path.display()))
            } else {
                image
                    .save_with_format(path, ImageFormat::Png)
                    .map_err(|err| format!("Failed to save PNG {}: {err}", path.display()))
            }
        }
        ImageFormatSetting::Jpeg { quality } => {
            let file = File::create(path)
                .map_err(|err| format!("Failed to create JPEG {}: {err}", path.display()))?;
            let writer = BufWriter::new(file);
            let rgb = DynamicImage::ImageRgba8(image.clone()).to_rgb8();
            let mut encoder = JpegEncoder::new_with_quality(writer, quality.clamp(10, 100));
            encoder
                .encode_image(&rgb)
                .map_err(|err| format!("Failed to encode JPEG {}: {err}", path.display()))
        }
        ImageFormatSetting::WebP => image
            .save_with_format(path, ImageFormat::WebP)
            .map_err(|err| format!("Failed to save WebP {}: {err}", path.display())),
        ImageFormatSetting::Bmp => {
            let rgb = DynamicImage::ImageRgba8(image.clone()).to_rgb8();
            rgb.save_with_format(path, ImageFormat::Bmp)
                .map_err(|err| format!("Failed to save BMP {}: {err}", path.display()))
        }
        ImageFormatSetting::Tiff => image
            .save_with_format(path, ImageFormat::Tiff)
            .map_err(|err| format!("Failed to save TIFF {}: {err}", path.display())),
        ImageFormatSetting::Gif => image
            .save_with_format(path, ImageFormat::Gif)
            .map_err(|err| format!("Failed to save GIF {}: {err}", path.display())),
    }
}

/// Generates and saves a downscaled PNG thumbnail for fast History Grid previews.
pub fn generate_thumbnail(
    image: &RgbaImage,
    output_path: &Path,
    max_width: u32,
    max_height: u32,
) -> Result<PathBuf, String> {
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Failed to create thumb dir {}: {err}", parent.display()))?;
    }
    let dyn_img = DynamicImage::ImageRgba8(image.clone());
    let thumb = dyn_img.resize(max_width, max_height, FilterType::Triangle);
    thumb
        .save(output_path)
        .map_err(|err| format!("Failed to save thumbnail {}: {err}", output_path.display()))?;
    Ok(output_path.to_path_buf())
}