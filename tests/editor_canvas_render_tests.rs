use image::RgbaImage;
use rustyshare::config::ThemeMode;
use rustyshare::ui::editor_canvas::AnnotationEditorState;
use rustyshare::ui::theme::apply_theme;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

#[test]
fn standalone_image_editor_renders_without_deadlocking() {
    let (tx, rx) = mpsc::channel::<Result<(), String>>();

    thread::spawn(move || {
        let ctx = egui::Context::default();
        let palette = apply_theme(&ctx, ThemeMode::Dark);
        let img = RgbaImage::new(1920, 1032);
        let mut editor = AnnotationEditorState::new(
            &ctx,
            img,
            Some(PathBuf::from("RustyShare_2026-11-27_15-38-03.png")),
        );

        for _ in 0..2 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let _ = editor.render(ui, ctx, &palette);
                });
            });
        }

        let _ = tx.send(Ok(()));
    });

    let outcome = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("AnnotationEditorState::render deadlocked or exceeded 5s timeout");
    assert!(outcome.is_ok());
}