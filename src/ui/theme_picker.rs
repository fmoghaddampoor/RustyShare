//! Theme preset picker cards rendering miniature previews for all eight themes.

use crate::config::ThemePreset;
use crate::ui::theme::{rgb_u8, AppPalette};
use gpui::{div, prelude::*, px, Div, ElementId, FontWeight, Rgba, Stateful};

fn preview_line(color: Rgba, width_pct: f32) -> Div {
    div()
        .h(px(4.0))
        .w(px(150.0 * width_pct))
        .rounded_full()
        .bg(color)
}

/// Renders a selectable theme card with a miniature app preview, name, and tagline.
pub fn theme_card(
    id: impl Into<ElementId>,
    preset: ThemePreset,
    active: bool,
    palette: &AppPalette,
    on_click: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> Stateful<Div> {
    let p = AppPalette::for_preset(preset);
    let border = if active { palette.accent } else { palette.card_border };
    let hover_border = palette.accent;
    let card_bg = if active { palette.accent_soft() } else { palette.card_bg };

    let preview = div()
        .relative()
        .w_full()
        .h(px(76.0))
        .rounded_md()
        .overflow_hidden()
        .bg(p.window_bg)
        .border_1()
        .border_color(p.card_border)
        .child(
            div()
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .bottom(px(0.0))
                .w(px(24.0))
                .bg(p.sidebar_bg)
                .flex()
                .flex_col()
                .gap(px(4.0))
                .p(px(5.0))
                .child(div().h(px(3.0)).w_full().rounded_full().bg(p.syntax_primary))
                .child(div().h(px(3.0)).w_full().rounded_full().bg(p.syntax_dim))
                .child(div().h(px(3.0)).w_full().rounded_full().bg(p.syntax_dim)),
        )
        .child(
            div()
                .absolute()
                .left(px(32.0))
                .top(px(9.0))
                .right(px(8.0))
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(preview_line(p.syntax_primary, 0.58))
                .child(preview_line(p.syntax_green, 0.46))
                .child(preview_line(p.syntax_dim, 0.68))
                .child(preview_line(p.syntax_red, 0.8))
                .child(preview_line(p.syntax_orange, 0.36))
                .child(
                    div()
                        .text_size(px(8.0))
                        .text_color(p.text_primary)
                        .child("main.rs"),
                ),
        );

    div()
        .id(id)
        .flex()
        .flex_col()
        .gap(px(6.0))
        .p(px(8.0))
        .w(px(206.0))
        .rounded_lg()
        .bg(card_bg)
        .border_1()
        .border_color(border)
        .cursor_pointer()
        .hover(move |s| s.border_color(hover_border))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(preview)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.text_primary)
                        .child(preset.label()),
                )
                .when(active, |d| {
                    d.child(
                        div()
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded_full()
                            .bg(palette.accent)
                            .text_size(px(9.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb_u8(255, 255, 255))
                            .child("ACTIVE"),
                    )
                }),
        )
        .child(
            div()
                .text_size(px(11.0))
                .text_color(palette.text_secondary)
                .child(preset.description()),
        )
}

/// Renders the full 4-column theme grid.
pub fn theme_grid(
    palette: &AppPalette,
    current: ThemePreset,
    mut on_pick: impl FnMut(ThemePreset) -> Box<dyn Fn(&mut gpui::Window, &mut gpui::App) + 'static>,
) -> Div {
    let mut grid = div().flex().flex_wrap().gap(px(10.0));
    for preset in ThemePreset::all() {
        let id = format!("theme-card-{:?}", preset);
        grid = grid.child(theme_card(
            id,
            *preset,
            *preset == current,
            palette,
            on_pick(*preset),
        ));
    }
    grid
}
