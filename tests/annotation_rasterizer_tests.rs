use image::{Rgba, RgbaImage};
use rustyshare::capture::CaptureRect;
use rustyshare::editor::{rasterize_annotations, Annotation, EditorDocument};

#[test]
fn rasterizer_draws_all_sharex_annotation_primitives() {
    let mut base = RgbaImage::from_pixel(320, 240, Rgba([240, 240, 240, 255]));
    // High-contrast checkerboard block in bottom-right for blur/pixelate verification
    for y in 150..220 {
        for x in 180..300 {
            let white = ((x / 4) + (y / 4)) % 2 == 0;
            let px = if white {
                Rgba([255, 255, 255, 255])
            } else {
                Rgba([10, 10, 10, 255])
            };
            base.put_pixel(x, y, px);
        }
    }

    let mut doc = EditorDocument::new(base);
    doc.push_annotation(Annotation::Rectangle {
        x: 10.0,
        y: 10.0,
        width: 80.0,
        height: 50.0,
        stroke_color: [235, 64, 52, 255],
        fill_color: None,
        stroke_width: 4.0,
    });
    doc.push_annotation(Annotation::Ellipse {
        x: 110.0,
        y: 10.0,
        width: 70.0,
        height: 50.0,
        stroke_color: [47, 124, 246, 255],
        fill_color: Some([47, 124, 246, 80]),
        stroke_width: 3.0,
    });
    doc.push_annotation(Annotation::Line {
        x1: 10.0,
        y1: 80.0,
        x2: 90.0,
        y2: 80.0,
        color: [0, 0, 0, 255],
        stroke_width: 3.0,
    });
    doc.push_annotation(Annotation::Arrow {
        x1: 20.0,
        y1: 110.0,
        x2: 140.0,
        y2: 110.0,
        color: [235, 64, 52, 255],
        stroke_width: 4.0,
    });
    doc.push_annotation(Annotation::Freehand {
        points: vec![[20.0, 140.0], [50.0, 155.0], [85.0, 140.0]],
        color: [48, 164, 108, 255],
        stroke_width: 3.0,
    });
    doc.push_annotation(Annotation::Highlighter {
        points: vec![[20.0, 180.0], [120.0, 180.0]],
        color: [250, 204, 21, 255],
        stroke_width: 16.0,
    });
    doc.push_annotation(Annotation::StepBadge {
        x: 220.0,
        y: 40.0,
        number: 1,
        radius: 16.0,
        fill_color: [235, 64, 52, 255],
        text_color: [255, 255, 255, 255],
    });
    doc.push_annotation(Annotation::Text {
        x: 20.0,
        y: 200.0,
        text: "ShareX Rust".to_string(),
        color: [20, 20, 20, 255],
        font_size: 18.0,
        background_color: Some([255, 255, 255, 255]),
    });
    doc.push_annotation(Annotation::SpeechBalloon {
        x: 170.0,
        y: 75.0,
        width: 120.0,
        height: 44.0,
        tail_x: 150.0,
        tail_y: 135.0,
        text: "Look here".to_string(),
        stroke_color: [30, 30, 30, 255],
        fill_color: [255, 255, 255, 255],
        text_color: [20, 20, 20, 255],
        stroke_width: 2.0,
        font_size: 14.0,
    });
    doc.push_annotation(Annotation::Blur {
        x: 184.0,
        y: 154.0,
        width: 50.0,
        height: 50.0,
        radius: 6,
    });
    doc.push_annotation(Annotation::Pixelate {
        x: 242.0,
        y: 154.0,
        width: 48.0,
        height: 48.0,
        block_size: 12,
    });

    assert_eq!(doc.annotations.len(), 11);
    assert!(doc.hit_test(220.0, 40.0).is_some());

    let out = doc.render_flattened();
    assert_eq!(out.width(), 320);
    assert_eq!(out.height(), 240);

    // Arrow shaft pixel at (80, 110) must be reddish
    let arrow_px = out.get_pixel(80, 110).0;
    assert!(arrow_px[0] > 200 && arrow_px[1] < 100);

    // Blurred checkerboard center should be averaged gray, not pure black or pure white
    let blurred_px = out.get_pixel(208, 178).0;
    assert!(blurred_px[0] > 40 && blurred_px[0] < 220);

    // Pixelated checkerboard block should be averaged gray
    let pix_px = out.get_pixel(260, 170).0;
    assert!(pix_px[0] > 40 && pix_px[0] < 220);

    // Undo / redo & crop checks
    assert!(doc.undo());
    assert_eq!(doc.annotations.len(), 10);
    assert!(doc.redo());
    assert_eq!(doc.annotations.len(), 11);

    doc.apply_crop(CaptureRect::new(10, 10, 200, 150));
    let cropped = rasterize_annotations(&doc.base_image, &doc.annotations);
    assert_eq!(cropped.width(), 200);
    assert_eq!(cropped.height(), 150);
}