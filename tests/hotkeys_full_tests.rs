use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
use rustyshare::config::{
    egui_key_to_binding_name, parse_key_code, HotkeyAction, HotkeyBinding, HotkeySettings,
    HotkeyTaskOverride,
};
use rustyshare::hotkeys::HotkeyManager;
use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

static HOTKEY_OS_TEST_LOCK: Mutex<()> = Mutex::new(());

fn all_disabled_hotkeys() -> HotkeySettings {
    let mut settings = HotkeySettings::default();
    for &action in HotkeyAction::all() {
        *settings.get_mut(action) = HotkeyBinding::disabled();
    }
    settings
}

#[test]
fn all_hotkey_actions_have_metadata_distinct_defaults_and_mutable_accessors() {
    let actions = HotkeyAction::all();
    assert_eq!(actions.len(), 12);

    let mut seen_defaults = HashSet::new();
    let defaults = HotkeySettings::default();
    for &action in actions {
        assert!(!action.label().trim().is_empty());
        assert!(!action.description().trim().is_empty());
        assert_eq!(action.to_string(), action.label());

        let binding = defaults.get(action);
        assert!(binding.enabled);
        let signature = (
            binding.ctrl,
            binding.shift,
            binding.alt,
            binding.super_key,
            binding.key.to_ascii_uppercase(),
        );
        assert!(
            seen_defaults.insert(signature),
            "Duplicate default shortcut for {action:?}"
        );
    }

    let mut mutated = HotkeySettings::default();
    for (idx, &action) in actions.iter().enumerate() {
        let marker = format!("F{}", (idx % 12) + 1);
        mutated.get_mut(action).key = marker.clone();
        assert_eq!(mutated.get(action).key, marker);
    }
}

#[test]
fn egui_key_mapping_and_parse_key_code_roundtrip_all_supported_keys() {
    let supported_egui_keys = [
        egui::Key::A,
        egui::Key::B,
        egui::Key::C,
        egui::Key::D,
        egui::Key::E,
        egui::Key::F,
        egui::Key::G,
        egui::Key::H,
        egui::Key::I,
        egui::Key::J,
        egui::Key::K,
        egui::Key::L,
        egui::Key::M,
        egui::Key::N,
        egui::Key::O,
        egui::Key::P,
        egui::Key::Q,
        egui::Key::R,
        egui::Key::S,
        egui::Key::T,
        egui::Key::U,
        egui::Key::V,
        egui::Key::W,
        egui::Key::X,
        egui::Key::Y,
        egui::Key::Z,
        egui::Key::Num0,
        egui::Key::Num1,
        egui::Key::Num2,
        egui::Key::Num3,
        egui::Key::Num4,
        egui::Key::Num5,
        egui::Key::Num6,
        egui::Key::Num7,
        egui::Key::Num8,
        egui::Key::Num9,
        egui::Key::F1,
        egui::Key::F2,
        egui::Key::F3,
        egui::Key::F4,
        egui::Key::F5,
        egui::Key::F6,
        egui::Key::F7,
        egui::Key::F8,
        egui::Key::F9,
        egui::Key::F10,
        egui::Key::F11,
        egui::Key::F12,
        egui::Key::Space,
        egui::Key::Tab,
        egui::Key::Insert,
        egui::Key::Delete,
        egui::Key::Home,
        egui::Key::End,
        egui::Key::PageUp,
        egui::Key::PageDown,
        egui::Key::ArrowUp,
        egui::Key::ArrowDown,
        egui::Key::ArrowLeft,
        egui::Key::ArrowRight,
        egui::Key::Minus,
        egui::Key::Equals,
        egui::Key::Plus,
        egui::Key::OpenBracket,
        egui::Key::CloseBracket,
        egui::Key::Backslash,
        egui::Key::Semicolon,
        egui::Key::Quote,
        egui::Key::Comma,
        egui::Key::Period,
        egui::Key::Slash,
        egui::Key::Backtick,
    ];

    for key in supported_egui_keys {
        let name = egui_key_to_binding_name(key)
            .unwrap_or_else(|| panic!("Expected binding name for {key:?}"));
        parse_key_code(&name)
            .unwrap_or_else(|err| panic!("Expected parse_key_code({name:?}) to succeed: {err}"));
    }

    assert_eq!(egui_key_to_binding_name(egui::Key::Num1).as_deref(), Some("1"));
    assert_eq!(parse_key_code("1").unwrap(), Code::Digit1);
    assert_eq!(parse_key_code("digit1").unwrap(), Code::Digit1);
    assert_eq!(parse_key_code(" PrtSc ").unwrap(), Code::PrintScreen);
    assert_eq!(parse_key_code("snapshot").unwrap(), Code::PrintScreen);
    assert_eq!(parse_key_code("arrowup").unwrap(), Code::ArrowUp);
    assert_eq!(parse_key_code("backtick").unwrap(), Code::Backquote);
    assert_eq!(parse_key_code("numpad1").unwrap(), Code::Numpad1);
    assert_eq!(parse_key_code("pause").unwrap(), Code::Pause);
    assert_eq!(parse_key_code("scrolllock").unwrap(), Code::ScrollLock);

    assert_eq!(egui_key_to_binding_name(egui::Key::Escape), None);
    assert!(parse_key_code("NotARealKey").is_err());
}

#[test]
fn ctrl_one_and_modifier_combinations_display_and_convert_cleanly() {
    let ctrl_one = HotkeyBinding::new(true, false, false, false, "1");
    assert_eq!(ctrl_one.display_string(), "Ctrl + 1");
    let expected = HotKey::new(Some(Modifiers::CONTROL), Code::Digit1);
    assert_eq!(ctrl_one.to_global_hotkey().unwrap(), Some(expected));

    let all_mods = HotkeyBinding::new(true, true, true, true, "K");
    assert_eq!(all_mods.display_string(), "Ctrl + Alt + Shift + Win + K");
    assert_eq!(
        all_mods.to_global_hotkey().unwrap(),
        Some(HotKey::new(
            Some(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SHIFT | Modifiers::SUPER),
            Code::KeyK
        ))
    );

    let disabled = HotkeyBinding::disabled();
    assert_eq!(disabled.display_string(), "None");
    assert_eq!(disabled.to_global_hotkey().unwrap(), None);

    let whitespace_key = HotkeyBinding::new(true, false, false, false, "   ");
    assert_eq!(whitespace_key.display_string(), "None");
    assert_eq!(whitespace_key.to_global_hotkey().unwrap(), None);

    let mut settings = HotkeySettings::default();
    settings.capture_region = HotkeyBinding {
        enabled: true,
        ctrl: true,
        shift: false,
        alt: false,
        super_key: false,
        key: "1".to_string(),
        task_override: Some(HotkeyTaskOverride {
            enabled: true,
            copy_image_to_clipboard: Some(false),
            save_image_to_file: Some(true),
            open_in_editor: Some(true),
            auto_upload: Some(false),
            filename_template: Some("Region_%H-%M".to_string()),
            apply_image_effect: Some(true),
            external_cli_command: Some("echo {path}".to_string()),
            capture_cursor: Some(true),
            upload_provider: Some(rustyshare::uploader::UploaderProvider::Nextcloud),
            ..HotkeyTaskOverride::default()
        }),
    };

    let json = serde_json::to_string(&settings).unwrap();
    let roundtripped: HotkeySettings = serde_json::from_str(&json).unwrap();
    assert_eq!(roundtripped, settings);

    let partial_json = r#"{"capture_region":{"enabled":true,"ctrl":true,"shift":false,"alt":false,"super_key":false,"key":"1","task_override":null},"capture_fullscreen":{"enabled":true,"ctrl":true,"shift":true,"alt":false,"super_key":false,"key":"F","task_override":null},"capture_active_window":{"enabled":true,"ctrl":true,"shift":true,"alt":false,"super_key":false,"key":"W","task_override":null},"ocr_region":{"enabled":true,"ctrl":true,"shift":true,"alt":false,"super_key":false,"key":"O","task_override":null},"record_video_region":{"enabled":true,"ctrl":true,"shift":true,"alt":false,"super_key":false,"key":"R","task_override":null},"record_video_fullscreen":{"enabled":true,"ctrl":true,"shift":false,"alt":true,"super_key":false,"key":"R","task_override":null},"record_gif_region":{"enabled":true,"ctrl":true,"shift":true,"alt":false,"super_key":false,"key":"G","task_override":null},"stop_recording":{"enabled":true,"ctrl":true,"shift":true,"alt":false,"super_key":false,"key":"X","task_override":null},"open_last_in_editor":{"enabled":true,"ctrl":true,"shift":true,"alt":false,"super_key":false,"key":"E","task_override":null}}"#;
    let partial: HotkeySettings = serde_json::from_str(partial_json).unwrap();
    assert_eq!(partial.capture_region.display_string(), "Ctrl + 1");
    assert!(partial.repeat_last_region.enabled);
    assert!(partial.capture_monitor.enabled);
    assert!(partial.record_audio.enabled);
}

#[test]
fn hotkey_manager_registers_reloads_detects_conflicts_and_frees_on_drop() {
    let _guard = HOTKEY_OS_TEST_LOCK.lock().unwrap();

    let mut settings = all_disabled_hotkeys();
    settings.capture_region = HotkeyBinding::new(true, true, true, false, "F11");
    settings.ocr_region = HotkeyBinding::new(true, false, false, false, "NotARealKey");

    let mut mgr = HotkeyManager::new_with_wake(&settings, || {}).unwrap();
    assert_eq!(mgr.status(HotkeyAction::CaptureRegion), Some(&Ok(())));
    assert!(mgr.registered_id(HotkeyAction::CaptureRegion).is_some());
    assert!(matches!(
        mgr.status(HotkeyAction::OcrRegion),
        Some(Err(msg)) if msg.contains("Unsupported hotkey key name")
    ));
    assert_eq!(
        mgr.status(HotkeyAction::CaptureFullscreen),
        Some(&Err("Disabled".to_string()))
    );

    // Duplicate key triggers OS/manager conflict error on the second action
    settings.ocr_region = HotkeyBinding::disabled();
    settings.capture_fullscreen = HotkeyBinding::new(true, true, true, false, "F11");
    mgr.reload(&settings);
    assert_eq!(mgr.status(HotkeyAction::CaptureRegion), Some(&Ok(())));
    assert!(matches!(
        mgr.status(HotkeyAction::CaptureFullscreen),
        Some(Err(msg)) if msg.contains("Conflict")
    ));

    // Rebinding swaps F11 off CaptureRegion cleanly before binding CaptureFullscreen
    settings.capture_region = HotkeyBinding::new(true, true, true, false, "F12");
    mgr.reload(&settings);
    assert_eq!(mgr.status(HotkeyAction::CaptureRegion), Some(&Ok(())));
    assert_eq!(mgr.status(HotkeyAction::CaptureFullscreen), Some(&Ok(())));
    assert_ne!(
        mgr.registered_id(HotkeyAction::CaptureRegion),
        mgr.registered_id(HotkeyAction::CaptureFullscreen)
    );

    drop(mgr);

    // Dropping the previous manager must unregister F11 so a fresh manager can bind it
    let mut fresh_settings = all_disabled_hotkeys();
    fresh_settings.capture_region = HotkeyBinding::new(true, true, true, false, "F11");
    let fresh_mgr = HotkeyManager::new_with_wake(&fresh_settings, || {}).unwrap();
    assert_eq!(fresh_mgr.status(HotkeyAction::CaptureRegion), Some(&Ok(())));
}

#[test]
fn hotkey_manager_wakes_on_press_filters_release_and_deduplicates_bursts() {
    let _guard = HOTKEY_OS_TEST_LOCK.lock().unwrap();

    let mut settings = all_disabled_hotkeys();
    settings.capture_region = HotkeyBinding::new(true, true, true, false, "9");

    let wakes = Arc::new(AtomicUsize::new(0));
    let wakes_cb = Arc::clone(&wakes);
    let mgr = HotkeyManager::new_with_wake(&settings, move || {
        wakes_cb.fetch_add(1, Ordering::SeqCst);
    })
    .unwrap();
    assert_eq!(mgr.status(HotkeyAction::CaptureRegion), Some(&Ok(())));

    let region_id = mgr.registered_id(HotkeyAction::CaptureRegion).unwrap();
    mgr.dispatch_event(GlobalHotKeyEvent {
        id: region_id,
        state: HotKeyState::Pressed,
    });
    mgr.dispatch_event(GlobalHotKeyEvent {
        id: region_id,
        state: HotKeyState::Pressed,
    });
    mgr.dispatch_event(GlobalHotKeyEvent {
        id: region_id,
        state: HotKeyState::Pressed,
    });
    mgr.dispatch_event(GlobalHotKeyEvent {
        id: region_id,
        state: HotKeyState::Released,
    });
    mgr.dispatch_event(GlobalHotKeyEvent {
        id: 999_999,
        state: HotKeyState::Pressed,
    });

    // Wake fires once per Pressed event (4 times), never for Released
    assert_eq!(wakes.load(Ordering::SeqCst), 4);
    assert_eq!(mgr.poll_triggered(), vec![HotkeyAction::CaptureRegion]);
    assert_eq!(mgr.poll_triggered(), Vec::<HotkeyAction>::new());
}
