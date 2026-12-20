//! Dialog geometry restoration and persistence relative to window work areas.

use crate::config::settings::{DialogPlacement, WindowLayout};
use crate::ui::geom::{Point2, Rect2, Vec2};

/// Computes clamped dialog placement within `screen`, restoring `saved` bounds when valid.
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
    let (raw_pos, raw_size) = if let Some(saved) = saved.filter(is_valid) {
        (Point2::from(saved.position), Vec2::from(saved.content_size))
    } else {
        let center = screen.center();
        let pos = Point2 {
            x: center.x - default_size.x * 0.5,
            y: center.y - default_size.y * 0.5,
        };
        (pos, default_size)
    };

    let size = raw_size.min(max_size);
    let max_x = (screen.max.x - size.x).max(screen.min.x);
    let max_y = (screen.max.y - size.y).max(screen.min.y);
    let pos = Point2 {
        x: raw_pos.x.clamp(screen.min.x, max_x),
        y: raw_pos.y.clamp(screen.min.y, max_y),
    };

    DialogPlacement {
        position: pos.into(),
        content_size: size.into(),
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
            position: [94.0, 71.0],
            content_size: [510.0, 320.0],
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
}