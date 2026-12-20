use rustyshare::config::{ThemeMode, ThemePreset};
use rustyshare::history::{HistoryEntry, MediaKind};
use rustyshare::logging::{current_crash_breadcrumb, set_crash_breadcrumb};
use rustyshare::ui::toast_window_gpui::{NOTIFICATION_WINDOW_HEIGHT, NOTIFICATION_WINDOW_WIDTH};
use rustyshare::ui::{apply_theme, apply_theme_preset_with_custom, AppPalette};
use std::path::PathBuf;

#[test]
fn crash_breadcrumb_updates_atomically() {
    set_crash_breadcrumb("capture_region_overlay");
    assert_eq!(current_crash_breadcrumb(), "capture_region_overlay");

    set_crash_breadcrumb("save_snapshot_image");
    assert_eq!(current_crash_breadcrumb(), "save_snapshot_image");
}

#[test]
fn all_eight_theme_presets_produce_distinct_usable_palettes() {
    let mut backgrounds = std::collections::HashSet::new();
    for preset in ThemePreset::all() {
        let palette = AppPalette::for_preset(*preset);
        assert_eq!(palette.preset, *preset);
        assert_eq!(palette.mode, preset.mode());
        assert_ne!(palette.window_bg, palette.card_bg);
        assert_ne!(palette.text_primary, palette.text_secondary);
        backgrounds.insert(format!("{:?}", palette.window_bg));
        assert!(palette.accent_soft().a < 1.0);
    }
    assert_eq!(backgrounds.len(), 8);

    let dark = apply_theme(ThemeMode::Dark);
    let light = apply_theme(ThemeMode::Light);
    assert_ne!(dark.window_bg, light.window_bg);
    let custom = apply_theme_preset_with_custom(ThemePreset::Void, None);
    assert_eq!(custom.preset, ThemePreset::Void);
}

#[test]
fn gpu_capture_toast_dimensions_fit_the_bottom_corner() {
    assert!(NOTIFICATION_WINDOW_WIDTH >= 380.0);
    assert!(NOTIFICATION_WINDOW_HEIGHT >= 180.0);
    assert!(NOTIFICATION_WINDOW_HEIGHT < NOTIFICATION_WINDOW_WIDTH);
}

#[test]
fn history_entry_formats_are_stable_for_toast_and_history_cards() {
    let entry = HistoryEntry::new(
        PathBuf::from(r"C://Temp//sample_toast.png"),
        None,
        MediaKind::Image,
        320,
        180,
        Some(2.0),
    );
    assert_eq!(entry.file_name, "sample_toast.png");
    assert_eq!(entry.formatted_duration().as_deref(), Some("00:02"));
    assert!(entry.formatted_size().ends_with("B"));
}
