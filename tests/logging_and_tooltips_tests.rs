use egui::RawInput;
use image::{Rgba, RgbaImage};
use rustyshare::config::ThemeMode;
use rustyshare::history::{HistoryEntry, MediaKind};
use rustyshare::logging::{current_crash_breadcrumb, set_crash_breadcrumb};
use rustyshare::ui::capture_toast::CaptureToastManager;
use rustyshare::ui::theme::{apply_theme, with_usage_tip};
use std::path::PathBuf;

#[test]
fn crash_breadcrumb_updates_atomically() {
    set_crash_breadcrumb("capture_region_overlay");
    assert_eq!(current_crash_breadcrumb(), "capture_region_overlay");

    set_crash_breadcrumb("save_snapshot_image");
    assert_eq!(current_crash_breadcrumb(), "save_snapshot_image");
}

#[test]
fn theme_configures_snappy_tooltip_delay_and_with_usage_tip_renders() {
    let ctx = egui::Context::default();
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let palette = apply_theme(&ctx, mode);
        assert!(
            ctx.style().interaction.tooltip_delay <= 0.3,
            "tooltip_delay should be <= 0.3s for snappy hover feedback"
        );
        let mut clicked = false;
        let _ = ctx.run(RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let resp = ui.button("Sample Action");
                if with_usage_tip(resp, "Sample tooltip title", "Click to test.").clicked() {
                    clicked = true;
                }
            });
        });
        assert!(!clicked);
        assert_eq!(palette.mode, mode);
    }
}

#[test]
fn capture_toast_renders_in_app_without_secondary_viewport() {
    let ctx = egui::Context::default();
    let palette = apply_theme(&ctx, ThemeMode::Dark);
    let mut manager = CaptureToastManager::new();
    let img = RgbaImage::from_pixel(320, 180, Rgba([40, 110, 220, 255]));
    let entry = HistoryEntry::new(
        PathBuf::from(r"C:\Temp\sample_toast.png"),
        None,
        MediaKind::Image,
        320,
        180,
        None,
    );
    manager.show_capture(entry, &img);
    assert!(manager.is_active());

    let mut triggered = None;
    let _ = ctx.run(RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |_ui| {
            triggered = manager.render(ctx, &palette);
        });
    });
    assert!(triggered.is_none());
    assert!(manager.is_active());
}