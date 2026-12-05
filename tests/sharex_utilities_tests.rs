use rustyshare::tools::{
    batch_convert_images, compute_file_hashes, crc32_hex, format_color_variants,
    generate_directory_index, hsl_to_rgb, md5_hex, rgb_to_cmyk, rgb_to_hsl, rgb_to_hsv, sha1_hex,
    sha512_hex, IndexFormat,
};
use rustyshare::config::ImageFormatSetting;
use image::{Rgba, RgbaImage};
use std::fs;

#[test]
fn color_conversions_match_expected_values() {
    let coral = [255, 0, 0];
    let (h, s, l) = rgb_to_hsl(coral);
    assert!((h - 0.0).abs() < 0.5);
    assert!((s - 100.0).abs() < 0.5);
    assert!((l - 50.0).abs() < 0.5);
    assert_eq!(hsl_to_rgb(h, s, l), coral);

    let (hv, sv, vv) = rgb_to_hsv([0, 255, 0]);
    assert!((hv - 120.0).abs() < 0.5);
    assert!((sv - 100.0).abs() < 0.5);
    assert!((vv - 100.0).abs() < 0.5);

    let (c, m, y, k) = rgb_to_cmyk([0, 0, 0]);
    assert_eq!((c, m, y, k), (0.0, 0.0, 0.0, 100.0));

    let vars = format_color_variants([24, 144, 255]);
    assert_eq!(vars.hex, "#1890FF");
    assert_eq!(vars.decimal, (24 << 16) | (144 << 8) | 255);
}

#[test]
fn hash_functions_match_standard_vectors_and_file_report() {
    // Known test vectors for "abc"
    assert_eq!(crc32_hex(b"123456789"), "cbf43926");
    assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
    assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
    assert_eq!(
        sha512_hex(b"abc"),
        "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a\
         2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
    );

    let tmp = std::env::temp_dir().join(format!("rustyshare_hash_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp).expect("mkdir");
    let f = tmp.join("payload.bin");
    fs::write(&f, b"abc").expect("write");

    let report = compute_file_hashes(&f).expect("hash report");
    assert_eq!(report.size_bytes, 3);
    assert_eq!(report.md5, "900150983cd24fb0d6963f7d28e17f72");
    assert_eq!(report.sha1, "a9993e364706816aba3e25717850c26c9cd0d89d");
    assert_eq!(
        report.sha256,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn directory_indexer_and_batch_image_converter_work() {
    let tmp = std::env::temp_dir().join(format!("rustyshare_util_{}", uuid::Uuid::new_v4()));
    let sub = tmp.join("sub");
    let out_dir = tmp.join("converted");
    fs::create_dir_all(&sub).expect("mkdir");

    let img_path = sub.join("shot.png");
    let img = RgbaImage::from_pixel(40, 20, Rgba([56, 189, 248, 255]));
    img.save(&img_path).expect("save png");

    let md = generate_directory_index(&tmp, 3, false, IndexFormat::Markdown).expect("md");
    assert!(md.contains("sub"));
    assert!(md.contains("shot.png"));

    let html = generate_directory_index(&tmp, 3, false, IndexFormat::Html).expect("html");
    assert!(html.contains("<!DOCTYPE html>"));
    assert!(html.contains("shot.png"));

    let txt = generate_directory_index(&tmp, 3, false, IndexFormat::PlainText).expect("txt");
    assert!(txt.contains("[DIR] sub/"));

    let count = batch_convert_images(&[img_path], &out_dir, ImageFormatSetting::WebP, 20)
        .expect("batch convert");
    assert_eq!(count, 1);
    let webp_out = out_dir.join("shot.webp");
    assert!(webp_out.exists());
    let decoded = image::open(&webp_out).expect("decode webp");
    assert_eq!(decoded.width(), 20);
    assert_eq!(decoded.height(), 10);

    let _ = fs::remove_dir_all(&tmp);
}