use rustyshare::config::{
    default_output_directory, egui_key_to_binding_name, AppSettings, HotkeyAction, HotkeyBinding,
    HotkeySettings, ThemeMode,
};
use rustyshare::logging::build_session_log_path;
use rustyshare::ui::AppPalette;
use std::fs;
use uuid::Uuid;

#[test]
fn settings_and_theme_roundtrip_and_unique_paths() {
    let default_dir = default_output_directory();
    let default_str = default_dir.to_string_lossy().to_ascii_lowercase();
    assert!(default_str.contains("rustyshare"));
    assert!(default_str.contains("screenshots"));
    assert!(!default_str.contains("\\pictures\\"));
    assert!(!default_str.contains("\\documents\\"));
    assert!(!default_str.contains("\\desktop\\"));

    let temp_dir = std::env::temp_dir().join(format!("rustyshare_cfg_{}", Uuid::new_v4()));
    fs::create_dir_all(&temp_dir).unwrap();
    let settings_path = temp_dir.join("settings.json");

    let log_path = build_session_log_path(&temp_dir);
    assert!(log_path.to_string_lossy().contains("logs"));
    assert!(log_path
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("rustyshare_"));
    assert_eq!(log_path.extension().unwrap(), "log");

    let mut settings = AppSettings::default();
    assert!(!settings.capture_rustyshare_window);
    assert!(settings.show_capture_toast);
    assert!(!settings.show_main_window_after_capture);
    assert_eq!(settings.audio_playback_volume, 1.0);
    let legacy: AppSettings = serde_json::from_str("{}").unwrap();
    assert_eq!(legacy.audio_playback_volume, 1.0);
    settings.theme = ThemeMode::Light;
    settings.always_on_top = true;
    settings.capture_rustyshare_window = true;
    settings.show_capture_toast = false;
    settings.show_main_window_after_capture = true;
    settings.audio_playback_volume = 0.35;
    settings.output_directory = temp_dir.join("captures");
    settings.filename_template = "FixedCaptureName".to_string();
    settings.save_to_path(&settings_path).unwrap();

    let loaded = AppSettings::load_from_path(&settings_path).unwrap();
    assert_eq!(loaded.theme, ThemeMode::Light);
    assert!(loaded.always_on_top);
    assert!(loaded.capture_rustyshare_window);
    assert!(!loaded.show_capture_toast);
    assert!(loaded.show_main_window_after_capture);
    assert_eq!(loaded.audio_playback_volume, 0.35);
    assert_eq!(loaded.output_directory, settings.output_directory);

    let p1 = loaded.generate_output_path("png").unwrap();
    let expected_date_dir = chrono::Local::now().format("%Y-%m-%d").to_string();
    assert_eq!(
        p1.parent().and_then(|p| p.file_name()).and_then(|s| s.to_str()),
        Some(expected_date_dir.as_str())
    );
    fs::write(&p1, b"first").unwrap();
    let p2 = loaded.generate_output_path("png").unwrap();
    assert_ne!(p1, p2);
    assert!(p2.file_name().unwrap().to_string_lossy().contains("_01"));

    let dark_palette = AppPalette::for_mode(ThemeMode::Dark);
    let light_palette = AppPalette::for_mode(ThemeMode::Light);
    assert_ne!(dark_palette.window_bg, light_palette.window_bg);
    assert_ne!(dark_palette.text_primary, light_palette.text_primary);

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn hotkey_bindings_display_and_convert_to_global_hotkey() {
    let defaults = HotkeySettings::default();
    for &action in HotkeyAction::all() {
        let binding = defaults.get(action);
        assert!(binding.enabled);
        let parsed = binding.to_global_hotkey().unwrap();
        assert!(parsed.is_some(), "Expected valid hotkey for {action:?}");
    }

    let custom = HotkeyBinding::new(true, true, false, false, "PrintScreen");
    assert_eq!(custom.display_string(), "Ctrl + Shift + PrintScreen");
    assert!(custom.to_global_hotkey().unwrap().is_some());

    let ctrl_one = HotkeyBinding::new(true, false, false, false, "1");
    assert_eq!(ctrl_one.display_string(), "Ctrl + 1");
    assert!(ctrl_one.to_global_hotkey().unwrap().is_some());

    let disabled = HotkeyBinding::disabled();
    assert_eq!(disabled.display_string(), "None");
    assert!(disabled.to_global_hotkey().unwrap().is_none());

    assert_eq!(egui_key_to_binding_name(egui::Key::S).as_deref(), Some("S"));
    assert_eq!(egui_key_to_binding_name(egui::Key::F9).as_deref(), Some("F9"));
}
