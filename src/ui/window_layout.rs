use crate::config::settings::{DialogPlacement, WindowLayout};
use egui::{Context, InnerResponse, Pos2, Ui, Vec2, Window};

/// Restores in-app geometry for a new session and records it after layout.
pub(crate) fn show_dialog<R>(
    ctx: &Context,
    key: &str,
    saved: Option<DialogPlacement>,
    window: Window<'_>,
    default_size: Vec2,
    content: impl FnOnce(&mut Ui) -> R,
) -> (Option<InnerResponse<Option<R>>>, Option<DialogPlacement>) {
    let screen = ctx.screen_rect();
    let (position, size) = if let Some(saved) = saved.filter(is_valid) {
        (Pos2::from(saved.position), Vec2::from(saved.content_size))
    } else {
        (screen.center() - default_size * 0.5, default_size)
    };
    let mut content_size = Vec2::ZERO;
    let response = window
        .id(egui::Id::new(("dialog-placement", key)))
        .default_pos(position)
        .default_size(size.min(screen.size()))
        .constrain_to(screen)
        .show(ctx, |ui| {
            content_size = ui.available_size_before_wrap();
            content(ui)
        });
    let placement = response
        .as_ref()
        .map(|response| DialogPlacement {
            position: response.response.rect.min.into(),
            content_size: content_size.into(),
        })
        .filter(is_valid);
    (response, placement)
}

fn is_valid(placement: &DialogPlacement) -> bool {
    placement.position.iter().all(|value| value.is_finite())
        && placement
            .content_size
            .iter()
            .all(|value| value.is_finite() && *value > 0.0)
}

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

        let ctx = Context::default();
        let mut recorded = None;
        for _ in 0..3 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        Pos2::ZERO,
                        Vec2::new(1200.0, 800.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    let (_, actual) = show_dialog(
                        ctx,
                        "about",
                        saved,
                        Window::new("About").collapsible(false),
                        Vec2::new(420.0, 250.0),
                        |ui| {
                            ui.allocate_space(ui.available_size());
                        },
                    );
                    recorded = actual;
                },
            );
        }
        assert_eq!(recorded, Some(placement));
    }
}
