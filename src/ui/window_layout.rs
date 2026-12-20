//! Dialog geometry restoration and persistence relative to window work areas.

use crate::config::settings::{DialogPlacement, WindowLayout};
use crate::ui::geom::{Point2, Rect2, Vec2};

/// Computes dialog placement within `screen`. Saved positions are stored relative to the
/// screen center so dialogs stay centered across maximize/restore and window resizes;
/// legacy absolute placements are re-centered once.
pub(crate) fn resolve_dialog_placement(
    screen: Rect2,
    saved: Option<DialogPlacement>,
    default_size: Vec2,
) -> DialogPlacement {
    let screen_size = screen.size();
    let max_size = Vec2 {
        x: screen_size.x.max(1.0),
        y: screen_size.y.max(1.0),
    };
    let center = screen.center();
    let (raw_pos, raw_size) = match saved.filter(is_valid) {
        Some(saved) if saved.relative_to_center => (
            Point2 {
                x: center.x + saved.position[0],
                y: center.y + saved.position[1],
            },
            Vec2::from(saved.content_size),
        ),
        Some(saved) => (
            Point2 {
                x: center.x - saved.content_size[0] * 0.5,
                y: center.y - saved.content_size[1] * 0.5,
            },
            Vec2::from(saved.content_size),
        ),
        None => (
            Point2 {
                x: center.x - default_size.x * 0.5,
                y: center.y - default_size.y * 0.5,
            },
            default_size,
        ),
    };

    let size = raw_size.min(max_size);
    let max_x = (screen.max.x - size.x).max(screen.min.x);
    let max_y = (screen.max.y - size.y).max(screen.min.y);
    let pos = Point2 {
        x: raw_pos.x.clamp(screen.min.x, max_x),
        y: raw_pos.y.clamp(screen.min.y, max_y),
    };

    DialogPlacement {
        position: [pos.x - center.x, pos.y - center.y],
        content_size: size.into(),
        relative_to_center: true,
    }
}

fn is_valid(placement: &DialogPlacement) -> bool {
    placement.position.iter().all(|value| value.is_finite())
        && placement
            .content_size
            .iter()
            .all(|value| value.is_finite() && *value > 0.0)
}

/// Persists updated dialog placement if it differs from the previously stored entry.
pub(crate) fn remember_dialog(
    layout: &mut WindowLayout,
    key: &str,
    placement: Option<DialogPlacement>,
) {
    if let Some(placement) =
        placement.filter(|placement| layout.dialogs.get(key) != Some(placement))
    {
        layout.dialogs.insert(key.to_owned(), placement);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppSettings;

    #[test]
    fn saved_dialog_size_and_position_restore_in_a_new_session() {
        let mut expected = AppSettings::default();
        let placement = DialogPlacement {
            position: [-160.0, -100.0],
            content_size: [510.0, 320.0],
            relative_to_center: true,
        };
        remember_dialog(&mut expected.window_layout, "about", Some(placement));
        let json = serde_json::to_string(&expected).unwrap();
        let loaded: AppSettings = serde_json::from_str(&json).unwrap();
        let saved = loaded.window_layout.dialogs.get("about").copied();

        let screen = Rect2::from_min_size(Point2::ZERO, Vec2 { x: 1200.0, y: 800.0 });
        let restored = resolve_dialog_placement(
            screen,
            saved,
            Vec2 { x: 420.0, y: 250.0 },
        );
        assert_eq!(restored, placement);
    }

    #[test]
    fn centered_dialog_stays_centered_across_dashboard_sizes() {
        let centered = DialogPlacement {
            position: [-255.0, -160.0],
            content_size: [510.0, 320.0],
            relative_to_center: true,
        };
        for (w, h) in [(1200.0, 780.0), (1920.0, 1032.0)] {
            let screen = Rect2::from_min_size(Point2::ZERO, Vec2 { x: w, y: h });
            let actual = resolve_dialog_placement(
                screen,
                Some(centered),
                Vec2 { x: 420.0, y: 250.0 },
            );
            assert_eq!(actual, centered, "dialog shifted for {w}x{h} window");
        }
    }

    #[test]
    fn legacy_absolute_dialog_placement_is_recentered() {
        let legacy = DialogPlacement {
            position: [682.0, 346.0],
            content_size: [510.0, 320.0],
            relative_to_center: false,
        };
        let screen = Rect2::from_min_size(Point2::ZERO, Vec2 { x: 1200.0, y: 780.0 });
        let actual = resolve_dialog_placement(
            screen,
            Some(legacy),
            Vec2 { x: 420.0, y: 250.0 },
        );
        assert!(actual.relative_to_center);
        assert_eq!(actual.position, [-255.0, -160.0]);
    }
}
