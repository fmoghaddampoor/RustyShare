use image::RgbaImage;
use rustyshare::editor::{Annotation, AnnotationStyle, AnnotationTool, EditorDocument};
use rustyshare::ui::editor_page::{EditorSession, EDITOR_TOOLS};
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

#[test]
fn standalone_image_editor_renders_without_deadlocking() {
    let (tx, rx) = mpsc::channel::<Result<(), String>>();

    thread::spawn(move || {
        let img = RgbaImage::new(1920, 1032);
        let mut session = EditorSession::new(
            img,
            Some(PathBuf::from("RustyShare_2026-11-27_15-38-03.png")),
        );

        // Exercise the same document pipeline the GPUI editor canvas uses.
        let mut doc = EditorDocument::new(RgbaImage::new(320, 200));
        doc.push_annotation(Annotation::Rectangle {
            x: 10.0,
            y: 10.0,
            width: 40.0,
            height: 20.0,
            stroke_color: [235, 64, 52, 255],
            fill_color: None,
            stroke_width: 3.0,
        });
        assert!(doc.has_annotations());
        let flat = doc.render_flattened();
        assert_eq!(flat.dimensions(), (320, 200));
        assert!(doc.undo());
        assert!(!doc.has_annotations());
        assert!(doc.redo());
        assert!(doc.has_annotations());

        session.tool = AnnotationTool::Text;
        session.style = AnnotationStyle::default();
        session.pending_text_pos = Some((30.0, 40.0));
        session.commit_text("GPUI editor".to_string());
        assert_eq!(session.doc.annotations.len(), 1);
        let flat = session.doc.render_flattened();
        assert_eq!(flat.dimensions(), (1920, 1032));

        let _ = tx.send(Ok(()));
    });

    let outcome = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("GPUI editor session pipeline deadlocked or exceeded 5s timeout");
    assert!(outcome.is_ok());
    assert!(!EDITOR_TOOLS.is_empty());
}
