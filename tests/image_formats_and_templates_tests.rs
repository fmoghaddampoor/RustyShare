use image::{Rgba, RgbaImage};
use rustyshare::capture::{save_image_to_file, save_image_with_options};
use rustyshare::config::{AppSettings, FilenameContext, ImageFormatSetting};
use std::fs;

fn sample_test_image(w: u32, h: u32) -> RgbaImage {
    let mut img = RgbaImage::new(w, h);
    let mut state: u64 = 0x1234_5678_9abc_def0;
    for y in 0..h {
        for x in 0..w {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let r = ((state >> 24) & 0xff) as u8;
            let g = ((state >> 32) & 0xff) as u8;
            let b = ((state >> 40) & 0xff) as u8;
            img.put_pixel(x, y, Rgba([r, g, b, 255]));
        }
    }
    img
}

#[test]
fn saves_all_sharex_image_formats_to_disk() {
    let tmp = std::env::temp_dir().join(format!("rustyshare_fmt_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp).expect("mkdir");
    let img = sample_test_image(48, 32);

    let formats = [
        ("webp", ImageFormatSetting::WebP),
        ("bmp", ImageFormatSetting::Bmp),
        ("tiff", ImageFormatSetting::Tiff),
        ("gif", ImageFormatSetting::Gif),
    ];
    for (ext, fmt) in formats {
        let p = tmp.join(format!("sample.{ext}"));
        save_image_to_file(&img, &p, fmt).expect("save format");
        let meta = fs::metadata(&p).expect("stat file");
        assert!(meta.len() > 20, "expected non-empty {ext} file");
        let reopened = image::open(&p).expect("decode saved format");
        assert_eq!(reopened.width(), 48);
        assert_eq!(reopened.height(), 32);
    }

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn save_image_with_options_supports_png_optimize_and_auto_jpeg_fallback() {
    let tmp = std::env::temp_dir().join(format!("rustyshare_autojpg_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp).expect("mkdir");
    let img = sample_test_image(128, 128);

    // Threshold 1 KB forces the noisy 128x128 PNG over 1 KB and falls back to .jpg
    let requested = tmp.join("large_capture.png");
    let actual = save_image_with_options(&img, &requested, ImageFormatSetting::Png, true, 1)
        .expect("save with auto-jpeg");
    assert_eq!(actual.extension().and_then(|e| e.to_str()), Some("jpg"));
    assert!(actual.exists());

    // Without threshold it writes the optimized PNG at requested path
    let png_path = tmp.join("opt_capture.png");
    let actual_png = save_image_with_options(&img, &png_path, ImageFormatSetting::Png, true, 0)
        .expect("save opt png");
    assert_eq!(actual_png, png_path);
    assert!(png_path.exists());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn templates_subfolder_counter_and_settings_bundle_roundtrip() {
    let tmp = std::env::temp_dir().join(format!("rustyshare_tpl_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp).expect("mkdir");

    let mut settings = AppSettings::default();
    settings.output_directory = tmp.clone();
    settings.subfolder_template = "2026-Projects/%pn".to_string();
    settings.filename_template = "Shot_%pn_%ra_%rn_%ul_%i".to_string();
    let fn_ctx = FilenameContext {
        window_title: Some("Main Window".to_string()),
        process_name: Some("Code".to_string()),
        width: 1920,
        height: 1080,
    };

    let p1 = settings
        .generate_output_path_with_context("png", &fn_ctx)
        .expect("path1");
    let s1 = p1.to_string_lossy().to_string();
    assert!(s1.contains("2026-Projects"));
    assert!(s1.contains("Code"));
    assert!(!s1.contains("%ra"));
    assert!(!s1.contains("%rn"));
    assert!(!s1.contains("%ul"));
    assert!(!s1.contains("%i"));

    settings.sync_filename_counter();
    assert!(settings.filename_counter >= 2);

    let bundle_path = tmp.join("backup_settings.json");
    settings.export_settings_bundle(&bundle_path).expect("export");
    let restored = AppSettings::import_settings_bundle(&bundle_path).expect("import");
    assert_eq!(restored.subfolder_template, "2026-Projects/%pn");
    assert_eq!(restored.filename_counter, settings.filename_counter);

    let _ = fs::remove_dir_all(&tmp);
}