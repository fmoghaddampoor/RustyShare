use image::RgbaImage;
use rustyshare::editor::{rasterize_annotations, Annotation};
use rustyshare::ui::editor_page::EditorSession;

#[test]
fn short_arrow_preview_and_rasterize_do_not_panic() {
    let base = RgbaImage::new(320, 240);
    let arrows = vec![
        Annotation::Arrow {
            x1: 50.0,
            y1: 50.0,
            x2: 50.0,
            y2: 50.0,
            color: [235, 64, 52, 255],
            stroke_width: 4.0,
        },
        Annotation::Arrow {
            x1: 60.0,
            y1: 60.0,
            x2: 61.0,
            y2: 60.0,
            color: [235, 64, 52, 255],
            stroke_width: 4.0,
        },
        Annotation::Arrow {
            x1: 70.0,
            y1: 70.0,
            x2: 75.0,
            y2: 70.0,
            color: [235, 64, 52, 255],
            stroke_width: 4.0,
        },
        Annotation::Arrow {
            x1: 80.0,
            y1: 80.0,
            x2: 93.0,
            y2: 80.0,
            color: [235, 64, 52, 255],
            stroke_width: 4.0,
        },
        Annotation::Arrow {
            x1: 100.0,
            y1: 100.0,
            x2: 125.0,
            y2: 100.0,
            color: [235, 64, 52, 255],
            stroke_width: 4.0,
        },
        Annotation::Arrow {
            x1: 140.0,
            y1: 140.0,
            x2: 220.0,
            y2: 140.0,
            color: [235, 64, 52, 255],
            stroke_width: 4.0,
        },
    ];

    let rasterized = rasterize_annotations(&base, &arrows);
    assert_eq!(rasterized.width(), 320);
    assert_eq!(rasterized.height(), 240);

    let mut session = EditorSession::new(base, None);
    for arrow in arrows {
        session.doc.push_annotation(arrow);
    }
    let flat = session.doc.render_flattened();
    assert_eq!(flat.dimensions(), (320, 240));
    assert_eq!(session.doc.annotations.len(), 6);
}
