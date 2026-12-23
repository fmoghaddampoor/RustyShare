//! Theme preset picker cards rendering miniature previews for all eight themes.
//!
//! Layout matches the original egui implementation: 176x168 cards with a dedicated
//! per-theme vector glyph, a mini app preview (titlebar strip, sidebar, card, five
//! syntax-colored code bars), the theme name with a sun/moon badge, the tagline, and
//! an "Active" pill on the selected theme.

use crate::config::ThemePreset;
use crate::ui::icons::{theme_icon, theme_mode_badge, ThemeIcon};
use crate::ui::theme::{mix, rgb_u8, AppPalette};
use gpui::{div, prelude::*, px, Div, ElementId, Rgba, Stateful};

/// Width of one theme card in the picker grid.
pub const CARD_WIDTH: f32 = 176.0;
/// Height of one theme card in the picker grid.
pub const CARD_HEIGHT: f32 = 168.0;
/// Horizontal and vertical gap between cards.
pub const CARD_GAP: f32 = 8.0;
const PREVIEW_HEIGHT: f32 = 58.0;

fn syntax_colors(theme: &AppPalette) -> [Rgba; 5] {
    [
        theme.syntax_primary,
        theme.syntax_dim,
        theme.syntax_green,
        theme.syntax_red,
        theme.syntax_orange,
    ]
}

/// Renders the miniature app mock (titlebar, sidebar strip, card and syntax-colored code
/// bars) using the theme's own palette, inside a `(CARD_WIDTH - 20) x PREVIEW_HEIGHT` box.
fn theme_preview(preset: ThemePreset) -> impl IntoElement {
    let theme = AppPalette::for_preset(preset);
    let preview_w = CARD_WIDTH - 20.0;
    let inner_w = preview_w - 2.0;
    let inner_h = PREVIEW_HEIGHT - 2.0;
    let header_h = 11.0_f32;
    let sidebar_w = 24.0_f32;
    let card_left = sidebar_w + 5.0;
    let card_top = header_h + 4.0;
    let card_w = inner_w - sidebar_w - 10.0;
    let card_h = inner_h - header_h - 8.0;
    let bars = syntax_colors(&theme);
    let bar_widths = [0.62_f32, 0.44, 0.80, 0.36, 0.58];

    let content = div()
        .relative()
        .w(px(inner_w))
        .h(px(inner_h))
        .overflow_hidden()
        .child(
            // Titlebar strip.
            div()
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .w(px(inner_w))
                .h(px(header_h))
                .rounded_t(px(4.0))
                .bg(theme.header_bg)
                .child(
                    div()
                        .absolute()
                        .left(px(6.5 - 1.7))
                        .top(px(header_h * 0.5 - 1.7))
                        .size(px(3.4))
                        .rounded_full()
                        .bg(theme.accent),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(11.5))
                        .top(px(header_h * 0.5 - 1.2))
                        .w(px(22.0))
                        .h(px(2.4))
                        .rounded(px(1.0))
                        .bg(theme.text_secondary),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(inner_w - 6.0 - 1.15))
                        .top(px(header_h * 0.5 - 1.15))
                        .size(px(2.3))
                        .rounded_full()
                        .bg(theme.text_secondary),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(inner_w - 6.0 - 5.5 - 1.15))
                        .top(px(header_h * 0.5 - 1.15))
                        .size(px(2.3))
                        .rounded_full()
                        .bg(theme.text_secondary),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(inner_w - 6.0 - 11.0 - 1.15))
                        .top(px(header_h * 0.5 - 1.15))
                        .size(px(2.3))
                        .rounded_full()
                        .bg(theme.text_secondary),
                ),
        )
        .child(
            // Sidebar strip.
            div()
                .absolute()
                .left(px(0.0))
                .top(px(header_h))
                .w(px(sidebar_w))
                .h(px(inner_h - header_h))
                .rounded_bl(px(4.0))
                .bg(theme.sidebar_bg)
                .child(
                    div()
                        .absolute()
                        .left(px(5.0))
                        .top(px(7.0))
                        .w(px((sidebar_w - 10.0) * 0.78))
                        .h(px(2.4))
                        .rounded(px(1.0))
                        .bg(theme.accent),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(5.0))
                        .top(px(13.5))
                        .w(px((sidebar_w - 10.0) * 0.56))
                        .h(px(2.4))
                        .rounded(px(1.0))
                        .bg(theme.text_secondary),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(5.0))
                        .top(px(20.0))
                        .w(px((sidebar_w - 10.0) * 0.68))
                        .h(px(2.4))
                        .rounded(px(1.0))
                        .bg(theme.text_secondary),
                ),
        )
        .child(
            // Main content card.
            div()
                .absolute()
                .left(px(card_left))
                .top(px(card_top))
                .w(px(card_w))
                .h(px(card_h))
                .rounded(px(3.0))
                .bg(theme.card_bg)
                .overflow_hidden()
                .child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .top(px(0.0))
                        .w(px(card_w))
                        .h(px(5.0))
                        .rounded_t(px(3.0))
                        .bg(theme.card_header_bg),
                )
                .children(bar_widths.iter().enumerate().map(|(idx, frac)| {
                    div()
                        .absolute()
                        .left(px(5.0))
                        .top(px(5.0 + 4.5 + idx as f32 * 6.4))
                        .w(px((card_w - 10.0).max(8.0) * *frac))
                        .h(px(2.5))
                        .rounded(px(1.0))
                        .bg(bars[idx % bars.len()])
                })),
        );

    div()
        .relative()
        .w(px(preview_w))
        .h(px(PREVIEW_HEIGHT))
        .flex_none()
        .rounded(px(5.0))
        .overflow_hidden()
        .bg(theme.window_bg)
        .border(px(1.0))
        .border_color(theme.card_border)
        .p(px(1.0))
        .child(content)
}

/// Renders a selectable theme card: per-theme icon, mini app preview, name with
/// dark/light badge, tagline, and an "Active" pill when selected.
pub fn theme_card(
    id: impl Into<ElementId>,
    preset: ThemePreset,
    active: bool,
    palette: &AppPalette,
    on_click: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> Stateful<Div> {
    let theme = AppPalette::for_preset(preset);
    let accent = palette.accent;
    let hover_fill = palette.hover_bg;
    let active_fill = mix(palette.card_bg, theme.accent, 0.10);
    let base_fill = if active {
        active_fill
    } else {
        palette.card_header_bg
    };
    let base_border = if active {
        accent
    } else {
        palette.card_border
    };
    let hover_border = mix(palette.card_border, palette.text_secondary, 0.45);
    let text_primary = palette.text_primary;
    let text_secondary = palette.text_secondary;
    let border_width = if active { 1.8_f32 } else { 1.0_f32 };

    let name_row = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(13.0))
                .text_color(text_primary)
                .child(preset.label()),
        )
        .child(theme_mode_badge(
            5.0,
            preset.is_dark(),
            text_secondary,
            base_fill,
        ));

    div()
        .id(id)
        .tooltip(crate::ui::widgets::text_tooltip(palette, format!("Use the {} theme", preset.label())))
        .relative()
        .w(px(CARD_WIDTH))
        .h(px(CARD_HEIGHT))
        .flex_none()
        .rounded(px(8.0))
        .bg(base_fill)
        .border(px(border_width))
        .border_color(base_border)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_fill).border_color(hover_border))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(
            div()
                .absolute()
                .left(px(10.0))
                .top(px(9.0))
                .child(theme_icon(
                    ThemeIcon::for_preset(preset),
                    16.0,
                    theme.accent,
                    mix(theme.accent, text_primary, 0.35),
                )),
        )
        .when(active, |d| {
            d.child(
                div()
                    .absolute()
                    .right(px(10.0))
                    .top(px(8.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(15.0))
                    .px(px(5.0))
                    .rounded(px(7.0))
                    .bg(accent)
                    .text_size(px(9.5))
                    .text_color(rgb_u8(255, 255, 255))
                    .child("Active"),
            )
        })
        .child(
            div()
                .absolute()
                .left(px(10.0))
                .top(px(31.0))
                .child(theme_preview(preset)),
        )
        .child(
            div()
                .absolute()
                .left(px(10.0))
                .top(px(31.0 + PREVIEW_HEIGHT + 8.0))
                .right(px(10.0))
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(name_row)
                .child(
                    div()
                        .text_size(px(10.5))
                        .line_height(px(12.0))
                        .text_color(text_secondary)
                        .child(preset.tagline()),
                ),
        )
}

/// Renders the theme cards in a `columns`-wide grid.
pub fn theme_grid(
    palette: &AppPalette,
    current: ThemePreset,
    columns: usize,
    mut on_pick: impl FnMut(ThemePreset) -> Box<dyn Fn(&mut gpui::Window, &mut gpui::App) + 'static>,
) -> Div {
    let columns = columns.max(1);
    let mut grid = div().flex().flex_col().gap(px(CARD_GAP));
    for row in ThemePreset::all().chunks(columns) {
        let mut row_div = div().flex().items_start().gap(px(CARD_GAP));
        for &preset in row {
            let id = format!("theme-card-{:?}", preset);
            row_div = row_div.child(theme_card(
                id,
                preset,
                preset == current,
                palette,
                on_pick(preset),
            ));
        }
        grid = grid.child(row_div);
    }
    grid
}

/// Renders the same eight-card theme grid used by the titlebar picker inside Settings.
pub fn render_theme_gallery(
    palette: &AppPalette,
    active: ThemePreset,
    available_width: f32,
    on_pick: impl FnMut(ThemePreset) -> Box<dyn Fn(&mut gpui::Window, &mut gpui::App) + 'static>,
) -> Div {
    let available = available_width.max(CARD_WIDTH);
    let columns = (((available + CARD_GAP) / (CARD_WIDTH + CARD_GAP)).floor() as usize).clamp(1, 4);
    theme_grid(palette, active, columns, on_pick)
}
