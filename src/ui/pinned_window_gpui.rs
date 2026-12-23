//! GPUI always-on-top pinned screenshot windows.

use crate::app::RustyShareCore;
use crate::capture::{copy_image_to_clipboard, copy_text_to_clipboard};
use crate::ui::gpui_image::rgba_to_render_image;
use crate::ui::widgets::help_tooltip;
use crate::ui::theme::AppPalette;
use gpui::{
    div, img, prelude::*, px, App, Context, Entity, FocusHandle, Focusable, ObjectFit,
    Render, Window, WindowControlArea,
};
use image::RgbaImage;
use std::sync::Arc;

/// Borderless floating snapshot window that stays above other applications.
pub struct PinnedSnipView {
    core: Entity<RustyShareCore>,
    palette: AppPalette,
    title: String,
    raw_image: Arc<RgbaImage>,
    render_image: Arc<gpui::RenderImage>,
    focus_handle: FocusHandle,
}

impl PinnedSnipView {
    /// Creates a pinned snapshot view.
    pub fn new(
        core: Entity<RustyShareCore>,
        title: String,
        image: RgbaImage,
        cx: &mut Context<Self>,
    ) -> Self {
        let palette = core.read(cx).palette.clone();
        let render_image = rgba_to_render_image(&image);
        Self {
            core,
            palette,
            title,
            raw_image: Arc::new(image),
            render_image,
            focus_handle: cx.focus_handle(),
        }
    }

    /// Focus handle used to route Escape to close the pin.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    fn header_chip(
        &self,
        id: &'static str,
        label: &'static str,
        palette: &AppPalette,
        on_click: impl Fn(&mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let hover = palette.hover_bg;
        let fg = palette.text_primary;
        div()
            .id(id)
            .tooltip(help_tooltip(palette, id))
            .px(px(6.0))
            .py(px(2.0))
            .rounded_sm()
            .text_size(px(11.0))
            .text_color(fg)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .on_click(move |_, window, cx| on_click(window, cx))
            .child(label)
    }
}

impl Render for PinnedSnipView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette.clone();
        let core_copy = self.core.clone();
        let core_save = self.core.clone();
        let raw_for_copy = Arc::clone(&self.raw_image);
        let raw_for_path = Arc::clone(&self.raw_image);
        let title_for_copy = self.title.clone();

        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .font_family("Inter")
            .bg(palette.card_bg)
            .border_1()
            .border_color(palette.accent)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|_, event: &gpui::KeyDownEvent, window, _| {
                if event.keystroke.key.eq_ignore_ascii_case("escape") {
                    window.remove_window();
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(28.0))
                    .px(px(8.0))
                    .bg(palette.header_bg)
                    .border_b_1()
                    .border_color(palette.card_border)
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .flex()
                            .items_center()
                            .window_control_area(WindowControlArea::Drag)
                            .text_size(px(12.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(palette.text_primary)
                            .overflow_hidden()
                            .child(self.title.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .child(self.header_chip("pin-copy", "Copy", &palette, move |_, cx| {
                                let _ = copy_image_to_clipboard(&raw_for_copy);
                                core_copy.update(cx, |core, cx| {
                                    core.set_status(format!("Copied pinned image '{title_for_copy}'"));
                                    cx.notify();
                                });
                            }))
                            .child(self.header_chip("pin-save", "Save", &palette, move |_, cx| {
                                core_save.update(cx, |core, cx| {
                                    core.pin_image_to_disk(&raw_for_path);
                                    cx.notify();
                                });
                            }))
                            .child(
                                div()
                                    .id("pin-close")
                                    .tooltip(help_tooltip(&palette, "pin-close"))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(20.0))
                                    .rounded_sm()
                                    .text_size(px(12.0))
                                    .text_color(crate::ui::theme::rgb_u8(255, 255, 255))
                                    .bg(palette.danger)
                                    .cursor_pointer()
                                    .on_click(|_, window, _| window.remove_window())
                                    .child("×"),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .overflow_hidden()
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        img(Arc::clone(&self.render_image))
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    ),
            )
    }
}

impl Focusable for PinnedSnipView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Helper used by the pin header to copy plain text (kept for API parity).
pub fn copy_pin_path_text(path: &str) {
    let _ = copy_text_to_clipboard(path);
}
