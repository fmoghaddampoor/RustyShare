use egui::RawInput;
use image::{Rgba, RgbaImage};
use rustyshare::config::ThemeMode;
use rustyshare::history::{HistoryEntry, MediaKind};
use rustyshare::logging::{current_crash_breadcrumb, set_crash_breadcrumb};
use rustyshare::ui::capture_toast::{
    CaptureToastEvent, CaptureToastManager, NOTIFICATION_WINDOW_HEIGHT, NOTIFICATION_WINDOW_WIDTH,
};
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

#[test]
fn capture_toast_window_click_emits_open_app_event() {
    let ctx = egui::Context::default();
    let palette = apply_theme(&ctx, ThemeMode::Dark);
    let mut manager = CaptureToastManager::new();
    let img = RgbaImage::from_pixel(320, 180, Rgba([40, 110, 220, 255]));
    let entry = HistoryEntry::new(
        PathBuf::from(r"C:\Temp\sample_toast_click.png"),
        None,
        MediaKind::Image,
        320,
        180,
        None,
    );
    manager.show_capture(entry.clone(), &img);

    let window_rect = egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::Vec2::new(NOTIFICATION_WINDOW_WIDTH, NOTIFICATION_WINDOW_HEIGHT),
    );
    let thumb_click_pos = egui::pos2(60.0, 60.0);

    // Frame 1: lay out toast card rectangles
    let mut initial_input = RawInput::default();
    initial_input.screen_rect = Some(window_rect);
    let _ = ctx.run(initial_input, |ctx| {
        let _ = manager.render_window(ctx, &palette);
    });

    // Frame 2: press left mouse button on the screenshot thumbnail
    let mut press_input = RawInput::default();
    press_input.screen_rect = Some(window_rect);
    press_input.events.push(egui::Event::PointerMoved(thumb_click_pos));
    press_input.events.push(egui::Event::PointerButton {
        pos: thumb_click_pos,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    let _ = ctx.run(press_input, |ctx| {
        let _ = manager.render_window(ctx, &palette);
    });

    // Frame 3: release left mouse button on the screenshot thumbnail
    let mut release_input = RawInput::default();
    release_input.screen_rect = Some(window_rect);
    release_input.events.push(egui::Event::PointerMoved(thumb_click_pos));
    release_input.events.push(egui::Event::PointerButton {
        pos: thumb_click_pos,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    let mut triggered = None;
    let _ = ctx.run(release_input, |ctx| {
        triggered = manager.render_window(ctx, &palette);
    });

    assert!(
        matches!(triggered, Some(CaptureToastEvent::OpenApp(ref e)) if e.id == entry.id),
        "Expected clicking capture notification thumbnail to emit OpenApp, got {triggered:?}"
    );
    assert!(!manager.is_active());
}

#[test]
fn capture_toast_copy_path_emits_the_saved_screenshot_path() {
    let ctx = egui::Context::default();
    let palette = apply_theme(&ctx, ThemeMode::Dark);
    let mut manager = CaptureToastManager::new();
    let image = RgbaImage::from_pixel(320, 180, Rgba([40, 110, 220, 255]));
    let path = std::env::temp_dir().join(format!(
        "rustyshare-toast-with-a-long-screenshot-filename-{}.png",
        uuid::Uuid::new_v4()
    ));
    image.save(&path).expect("save screenshot fixture");
    let entry = HistoryEntry::new(path.clone(), None, MediaKind::Image, 320, 180, None);
    manager.show_capture(entry.clone(), &image);
    std::fs::remove_file(&path).expect("remove screenshot fixture");

    let window_rect = egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(NOTIFICATION_WINDOW_WIDTH, NOTIFICATION_WINDOW_HEIGHT),
    );
    let output = ctx.run(RawInput { screen_rect: Some(window_rect), ..RawInput::default() }, |ctx| {
        manager.render_window(ctx, &palette);
    });
    let card = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Rect(rect) if rect.fill == palette.toolbar_bg && rect.stroke.color == palette.accent => Some(rect.rect),
        _ => None,
    }).expect("toast card must be rendered");
    assert!(window_rect.expand(0.5).contains_rect(card), "toast card exceeds the window: {card:?}");

    let action_bounds = |label: &str| {
        let (bounds, clip) = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label => {
                Some((egui::Rect::from_min_size(text.pos, text.galley.size()), shape.clip_rect))
            }
            _ => None,
        }).unwrap_or_else(|| panic!("missing toast button {label}"));
        assert!(card.shrink(2.0).contains_rect(bounds), "{label} exceeds the toast card: {bounds:?}");
        assert!(clip.intersect(window_rect).contains_rect(bounds), "{label} is clipped: {bounds:?}");
        bounds
    };
    for label in ["Edit", "Copy Image", "Folder", "Pin", "×"] {
        action_bounds(label);
    }
    let button_pos = action_bounds("Copy Path").center();

    for (label, color, stroke_width) in [
        ("Copy Path", palette.accent, 1.0),
        ("×", palette.danger, 2.0),
    ] {
        let input = RawInput {
            screen_rect: Some(window_rect),
            events: vec![egui::Event::PointerMoved(action_bounds(label).center())],
            ..RawInput::default()
        };
        let _ = ctx.run(input, |ctx| {
            manager.render_window(ctx, &palette);
        });
        let hovered = ctx.run(RawInput { screen_rect: Some(window_rect), ..RawInput::default() }, |ctx| {
            manager.render_window(ctx, &palette);
        });
        let halo: Vec<_> = hovered.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect)
                if rect.stroke_kind == egui::StrokeKind::Outside
                    && rect.stroke.width == stroke_width
                    && [0.55, 0.26, 0.12].iter().any(|alpha| rect.stroke.color == color.gamma_multiply(*alpha)) => Some(rect.rect),
            _ => None,
        }).collect();
        assert_eq!(halo.len(), 3, "expected a hover glow around {label}");
        assert!(halo.iter().all(|rect| card.contains_rect(rect.expand(stroke_width))),
            "{label} glow exceeds the toast");
        if label == "×" {
            let button = halo[0];
            assert!(button.top() - card.top() <= 9.0, "close button must be at the top of the toast");
            assert!(card.right() - button.right() <= 9.0, "close button must be at the right of the toast");
        }
    }

    let click = |manager: &mut CaptureToastManager, pos| {
        let mut triggered = None;
        for pressed in [true, false] {
            let input = RawInput {
                screen_rect: Some(window_rect),
                events: vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos, button: egui::PointerButton::Primary, pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..RawInput::default()
            };
            let _ = ctx.run(input, |ctx| {
                triggered = manager.render_window(ctx, &palette);
            });
        }
        triggered
    };
    let triggered = click(&mut manager, button_pos);
    assert!(matches!(triggered, Some(CaptureToastEvent::CopyPath(ref captured)) if captured == &path));

    manager.show_capture(entry, &image);
    let _ = ctx.run(RawInput { screen_rect: Some(window_rect), ..RawInput::default() }, |ctx| {
        manager.render_window(ctx, &palette);
    });
    assert!(click(&mut manager, action_bounds("×").center()).is_none());
    assert!(!manager.is_active(), "the close button should dismiss the toast");
}
