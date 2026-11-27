use image::{Rgba, RgbaImage};
use rustyshare::editor::{rasterize_annotations, Annotation};
use rustyshare::ocr::{list_available_ocr_languages, recognize_rgba_image};

#[test]
fn windows_ocr_recognizes_rendered_text_on_image() {
    let langs = list_available_ocr_languages().unwrap();
    assert!(!langs.is_empty(), "Expected at least one Windows OCR language pack");

    let base = RgbaImage::from_pixel(540, 140, Rgba([255, 255, 255, 255]));
    let rendered = rasterize_annotations(
        &base,
        &[Annotation::Text {
            x: 24.0,
            y: 36.0,
            text: "HELLO RUSTYSHARE 2026".to_string(),
            color: [0, 0, 0, 255],
            font_size: 40.0,
            background_color: None,
        }],
    );

    let result = recognize_rgba_image(&rendered, None).unwrap();
    let upper = result.full_text.to_ascii_uppercase();
    assert!(
        upper.contains("HELLO") && upper.contains("RUSTYSHARE"),
        "Unexpected OCR output: '{}'",
        result.full_text
    );
}