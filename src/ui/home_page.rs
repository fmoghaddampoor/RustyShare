//! GPUI Home page: the original centered "RustyShare hotkeys" shortcuts card.

use crate::app::DashboardPage;
use crate::config::HotkeyAction;
use crate::ui::dashboard::DashboardView;
use crate::ui::icons::{sidebar_icon, SidebarIcon};
use crate::ui::theme::{rgb_u8, AppPalette};
use crate::ui::widgets::{help_tooltip, styled_button, text_tooltip};
use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight, SharedString};

impl DashboardView {
    pub(crate) fn render_home_page(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let (history_count, rows) = {
            let c = self.core.read(cx);
            let history_count = c.history.entries().len();
            let mgr = c.hotkey_mgr.as_ref();
            let rows: Vec<(HotkeyAction, String, String, u8)> = HotkeyAction::all()
                .iter()
                .map(|&action| {
                    let binding = c.settings.hotkeys.get(action);
                    let color_tag = match mgr.and_then(|m| m.status(action)) {
                        Some(Ok(())) => 0u8,
                        Some(Err(msg)) if msg == "Disabled" => 1u8,
                        Some(Err(_)) => 2u8,
                        None => 0u8,
                    };
                    (
                        action,
                        binding.display_string(),
                        action.label().to_string(),
                        color_tag,
                    )
                })
                .collect();
            (history_count, rows)
        };

        let mut card = div()
            .flex()
            .flex_col()
            .w(px(860.0))
            .max_w_full()
            .px(px(28.0))
            .py(px(18.0))
            .rounded_lg()
            .bg(palette.card_bg)
            .border_1()
            .border_color(palette.card_border)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.0))
                    .pb(px(4.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(sidebar_icon(SidebarIcon::Hotkeys, 22.0, palette.accent))
                            .child(
                                div()
                                    .text_size(px(20.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(palette.text_primary)
                                    .child("RustyShare hotkeys"),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(palette.text_secondary)
                            .text_align(gpui::TextAlign::Center)
                            .child("Use a hotkey to capture or record. Your results will appear in History as thumbnails."),
                    ),
            )
            .child(div().h(px(12.0)));

        for (idx, (action, key_label, action_label, color_tag)) in rows.into_iter().enumerate() {
            if idx > 0 {
                card = card.child(
                    div()
                        .h(px(1.0))
                        .w_full()
                        .my(px(2.0))
                        .bg(palette.card_border),
                );
            }
            let icon_color = match color_tag {
                1 => palette.text_secondary,
                2 => palette.warning,
                _ => palette.accent,
            };
            let core_trigger = self.core.clone();
            let action_button = div()
                .id(SharedString::from(format!("home-action-{action:?}")))
                .tooltip(text_tooltip(palette, action.description()))
                .flex()
                .items_center()
                .justify_center()
                .min_w(px(260.0))
                .h(px(24.0))
                .px(px(10.0))
                .rounded_md()
                .bg(palette.card_header_bg)
                .border_1()
                .border_color(palette.card_border)
                .text_size(px(13.0))
                .text_color(palette.text_primary)
                .cursor_pointer()
                .hover({
                    let hover = palette.hover_bg;
                    move |s| s.bg(hover)
                })
                .on_click(move |_, _, cx| {
                    core_trigger.update(cx, |core, cx| {
                        core.trigger_hotkey_action(action);
                        cx.notify();
                    });
                })
                .child(action_label);

            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .h(px(30.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .min_w(px(0.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(18.0))
                                    .flex_none()
                                    .rounded_full()
                                    .border_2()
                                    .border_color(icon_color)
                                    .text_size(px(10.0))
                                    .text_color(icon_color)
                                    .child("✓"),
                            )
                            .child(
                                div()
                                    .font_family("Roboto Mono")
                                    .text_size(px(13.5))
                                    .text_color(palette.text_primary)
                                    .child(key_label),
                            ),
                    )
                    .child(action_button),
            );
        }

        let core_hotkeys = self.core.clone();
        let core_history = self.core.clone();
        let hist_label = if history_count == 0 {
            "View History".to_string()
        } else {
            format!("View History ({history_count})")
        };
        card = card
            .child(
                div()
                    .h(px(1.0))
                    .w_full()
                    .my(px(10.0))
                    .bg(palette.card_border),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        styled_button("home-open-hotkeys", "Hotkey settings...", palette).on_click(
                            move |_, _, cx| {
                                core_hotkeys.update(cx, |core, cx| {
                                    core.dashboard_page = DashboardPage::Hotkeys;
                                    core.inline_edit = None;
                                    cx.notify();
                                });
                            },
                        ),
                    )
                    .child(
                        div()
                            .id("home-view-history")
                            .tooltip(help_tooltip(palette, "home-view-history"))
                            .flex()
                            .items_center()
                            .justify_center()
                            .px(px(12.0))
                            .py(px(5.0))
                            .rounded_md()
                            .bg(palette.accent)
                            .text_size(px(12.5))
                            .text_color(rgb_u8(255, 255, 255))
                            .cursor_pointer()
                            .hover({
                                let hover = palette.accent_hover();
                                move |s| s.bg(hover)
                            })
                            .on_click(move |_, _, cx| {
                                core_history.update(cx, |core, cx| {
                                    core.dashboard_page =
                                        DashboardPage::History(crate::history::MediaFilter::All);
                                    core.inline_edit = None;
                                    cx.notify();
                                });
                            })
                            .child(hist_label),
                    ),
            );

        // Outer scroll container centers the card and keeps top breathing room like the old layout.
        div()
            .id("home-scroll")
            .flex()
            .flex_col()
            .items_center()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .overflow_y_scroll()
            .px(px(32.0))
            .pt(px(34.0))
            .pb(px(24.0))
            .child(card)
            .into_any_element()
    }
}
