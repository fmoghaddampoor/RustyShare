use image::RgbaImage;
use rustyshare::config::ThemeMode;
use rustyshare::editor::{rasterize_annotations, Annotation};
use rustyshare::ui::editor_canvas::AnnotationEditorState;
use rustyshare::ui::theme::apply_theme;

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

    let ctx = egui::Context::default();
    let palette = apply_theme(&ctx, ThemeMode::Dark);
    let mut editor = AnnotationEditorState::new(&ctx, base, None);
    for arrow in arrows {
        editor.document.push_annotation(arrow);
    }

    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let _ = editor.render(ui, ctx, &palette);
        });
    });
}