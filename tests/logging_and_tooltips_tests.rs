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
fn dark_mode_icon_has_a_filled_crescent_and_open_cutout_at_titlebar_size() {
    use rustyshare::ui::icons::{paint_sidebar_icon, SidebarIcon};

    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(egui::pos2(32.0, 32.0), egui::vec2(16.0, 16.0));
    let output = ctx.run(RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            paint_sidebar_icon(ui.painter(), rect, SidebarIcon::ThemeMoon, egui::Color32::BLACK);
        });
    });
    let moon = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Mesh(mesh) => Some(mesh),
        _ => None,
    }).expect("the moon uses a filled mesh");
    let filled = |x, y| {
        let point = rect.min + egui::vec2(x, y);
        moon.indices.chunks_exact(3).any(|triangle| {
            let vertex = |i: usize| moon.vertices[triangle[i] as usize].pos;
            let side = |a, b| {
                let edge = vertex(b) - vertex(a);
                let offset = point - vertex(a);
                edge.x * offset.y - edge.y * offset.x
            };
            let sides = [side(0, 1), side(1, 2), side(2, 0)];
            sides.iter().all(|side| *side > 0.0) || sides.iter().all(|side| *side < 0.0)
        })
    };
    assert!(filled(4.2, 9.8));
    assert!(filled(9.1, 12.9));
    assert!(!filled(11.0, 5.0));
}

#[test]
fn theme_configures_snappy_tooltip_delay_and_with_usage_tip_renders() {
    for (mode, enabled) in [
        (ThemeMode::Dark, true),
        (ThemeMode::Light, true),
        (ThemeMode::Dark, false),
        (ThemeMode::Light, false),
    ] {
        let ctx = egui::Context::default();
        let palette = apply_theme(&ctx, mode);
        assert!(
            ctx.style().interaction.tooltip_delay <= 0.3,
            "tooltip_delay should be <= 0.3s for snappy hover feedback"
        );
        ctx.style_mut(|style| {
            style.interaction.tooltip_delay = 0.0;
            style.interaction.show_tooltips_only_when_still = false;
        });
        let position = std::cell::Cell::new(egui::Pos2::ZERO);
        let draw = |ctx: &egui::Context| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let resp = ui.add_enabled(enabled, egui::Button::new("Sample Action"));
                position.set(resp.rect.center());
                assert!(!with_usage_tip(resp, "Sample tooltip title", "Click to test.").clicked());
            });
        };
        let _ = ctx.run(RawInput::default(), &draw);
        let mut shown = None;
        for frame in 0..3 {
            let output = ctx.run(
                RawInput {
                    time: Some(1.0 + f64::from(frame) / 60.0),
                    events: vec![egui::Event::PointerMoved(position.get())],
                    ..RawInput::default()
                },
                &draw,
            );
            let find = |label| {
                output.shapes.iter().find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(shape) if shape.galley.text() == label => Some(shape),
                    _ => None,
                })
            };
            if let (Some(title), Some(usage)) =
                (find("Sample tooltip title"), find("Usage: Click to test."))
            {
                let color = title.galley.job.sections[0].format.color;
                let color = title.override_text_color.unwrap_or_else(|| {
                    if color == egui::Color32::PLACEHOLDER {
                        title.fallback_color
                    } else {
                        color
                    }
                });
                shown = Some((color, title.pos.y, usage.pos.y));
                break;
            }
        }
        let (color, title_y, usage_y) = shown.expect("hover displays both tooltip lines");
        assert_eq!(color, palette.text_primary);
        assert!(title_y < usage_y);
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
    for label in ["Edit", "Copy Image", "Copy File", "Copy Path", "Folder", "Pin", "×"] {
        action_bounds(label);
    }
    let copy_file_pos = action_bounds("Copy File").center();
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

    manager.show_capture(entry.clone(), &image);
    let _ = ctx.run(RawInput { screen_rect: Some(window_rect), ..RawInput::default() }, |ctx| {
        manager.render_window(ctx, &palette);
    });
    let triggered_file = click(&mut manager, copy_file_pos);
    assert!(matches!(triggered_file, Some(CaptureToastEvent::CopyFile(ref captured)) if captured == &path));
    let _ = std::fs::remove_file(&path);

    manager.show_capture(entry, &image);
    let _ = ctx.run(RawInput { screen_rect: Some(window_rect), ..RawInput::default() }, |ctx| {
        manager.render_window(ctx, &palette);
    });
    assert!(click(&mut manager, action_bounds("×").center()).is_none());
    assert!(!manager.is_active(), "the close button should dismiss the toast");
}
