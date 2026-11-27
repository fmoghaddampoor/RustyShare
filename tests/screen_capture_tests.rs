use image::{Rgba, RgbaImage};
use rustyshare::capture::{
    capture_rect, enumerate_monitors, get_primary_monitor_rect, get_virtual_screen_rect,
    save_image_to_file, CaptureRect,
};
use rustyshare::config::ImageFormatSetting;
use std::fs;
use uuid::Uuid;

#[test]
fn monitor_enumeration_and_gdi_capture_save_png_and_jpeg() {
    let monitors = enumerate_monitors();
    assert!(!monitors.is_empty());

    let virt = get_virtual_screen_rect();
    assert!(virt.width > 0 && virt.height > 0);

    let primary = get_primary_monitor_rect();
    let sample_rect = CaptureRect::new(primary.x, primary.y, 160, 120);

    // On interactive Windows desktops this captures real pixels; in isolated/headless runner desktops
    // GDI BitBlt returns a clean error without panicking.
    let img = match capture_rect(sample_rect) {
        Ok(frame) => {
            assert_eq!(frame.width, 160);
            assert_eq!(frame.height, 120);
            assert_eq!(frame.rgba.len(), 160 * 120 * 4);
            frame.to_rgba_image().unwrap()
        }
        Err(err) => {
            assert!(
                err.contains("BitBlt failed") || err.contains("GetDC"),
                "Unexpected capture error: {err}"
            );
            RgbaImage::from_pixel(160, 120, Rgba([40, 120, 220, 255]))
        }
    };

    let temp_dir = std::env::temp_dir().join(format!("rustyshare_cap_{}", Uuid::new_v4()));
    fs::create_dir_all(&temp_dir).unwrap();

    let png_path = temp_dir.join("test.png");
    let jpg_path = temp_dir.join("test.jpg");
    save_image_to_file(&img, &png_path, ImageFormatSetting::Png).unwrap();
    save_image_to_file(&img, &jpg_path, ImageFormatSetting::Jpeg { quality: 90 }).unwrap();

    assert!(fs::metadata(&png_path).unwrap().len() > 100);
    assert!(fs::metadata(&jpg_path).unwrap().len() > 100);

    let _ = fs::remove_dir_all(&temp_dir);
}