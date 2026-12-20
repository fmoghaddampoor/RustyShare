//! GPUI capture notification toast window shown after a snapshot.

use crate::app::RustyShareCore;
use crate::capture::{copy_file_to_clipboard, copy_image_to_clipboard, copy_text_to_clipboard};
use crate::history::HistoryEntry;
use crate::ui::theme::{rgb_u8, rgba_u8, AppPalette};
use crate::ui::win32_window;
use gpui::{
    div, img, prelude::*, px, App, Context, Entity, FocusHandle, Focusable, Render, Window,
};
use image::RgbaImage;
use std::sync::Arc;

/// Compact always-on-top notification card with quick post-capture actions.
pub struct CaptureToastView {
    core: Entity<RustyShareCore>,
    palette: AppPalette,
    entry: HistoryEntry,
    raw_image: Arc<RgbaImage>,
    render_image: Arc<gpui::RenderImage>,
    focus_handle: FocusHandle,
}

impl CaptureToastView {
    /// Creates a toast view for the given saved entry and captured image.
    pub fn new(
        core: Entity<RustyShareCore>,
        palette: AppPalette,
        entry: HistoryEntry,
        image: RgbaImage,
        cx: &mut Context<Self>,
    ) -> Self {
        let render_image = crate::ui::gpui_image::rgba_to_render_image(&image);
        Self {
            core,
            palette,
            entry,
            raw_image: Arc::new(image),
            render_image,
            focus_handle: cx.focus_handle(),
        }
    }
}

impl Render for CaptureToastView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette.clone();
        let entry = self.entry.clone();
        let raw_image = Arc::clone(&self.raw_image);
        let core_open = self.core.clone();
        let core_close = self.core.clone();
        let core_edit = self.core.clone();
        let core_pin = self.core.clone();
        let image_for_pin = Arc::clone(&self.raw_image);

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgba_u8(22, 24, 30, 248))
            .border_1()
            .border_color(palette.accent)
            .track_focus(&self.focus_handle)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .p(px(10.0))
                    .child(
                        div()
                            .w(px(110.0))
                            .h(px(72.0))
                            .rounded_md()
                            .overflow_hidden()
                            .border_1()
                            .border_color(palette.card_border)
                            .child(
                                img(Arc::clone(&self.render_image))
                                    .size_full()
                                    .object_fit(gpui::ObjectFit::Cover),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(palette.text_primary)
                                    .child("Capture saved"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(palette.text_secondary)
                                    .child(entry.file_name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(palette.text_secondary)
                                    .child(format!(
                                        "{} × {} · {}",
                                        entry.width,
                                        entry.height,
                                        entry.formatted_size()
                                    )),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap(px(6.0))
                    .px(px(10.0))
                    .pb(px(10.0))
                    .child(
                        self.chip("toast-open", "Open", &palette, move |window, cx| {
                            core_open.update(cx, |core, cx| core.open_dashboard_history(cx));
                            window.remove_window();
                        }),
                    )
                    .child(
                        self.chip("toast-edit", "Edit", &palette, move |window, cx| {
                            core_edit.update(cx, |core, cx| {
                                core.open_image_file_in_editor(&entry.file_path, cx);
                            });
                            window.remove_window();
                        }),
                    )
                    .child(
                        self.chip("toast-copy-img", "Copy Image", &palette, move |_, cx| {
                            let _ = copy_image_to_clipboard(&raw_image);
                            cx.update(|cx| {
                                core_close.update(cx, |core, cx| {
                                    core.set_status("Copied captured image to clipboard");
                                    cx.notify();
                                });
                            });
                        }),
                    )
                    .child(
                        self.chip("toast-copy-path", "Copy Path", &palette, {
                            let path_entry = self.entry.clone();
                            move |_, cx| {
                                let _ = copy_file_to_clipboard(&path_entry.file_path);
                                let _ = copy_text_to_clipboard(&path_entry.file_path.to_string_lossy());
                                cx.update(|cx| {
                                    core_close.update(cx, |core, cx| {
                                        core.set_status("Copied screenshot file and path to clipboard");
                                        cx.notify();
                                    });
                                });
                            }
                        }),
                    )
                    .child(
                        self.chip("toast-pin", "Pin", &palette, move |window, cx| {
                            core_pin.update(cx, |core, cx| {
                                core.pin_image((*image_for_pin).clone(), entry.file_name.clone(), cx);
                            });
                            window.remove_window();
                        }),
                    )
                    .child(
                        self.chip("toast-close", "Close", &palette, move |window, cx| {
                            let _ = win32_window::is_window_visible(0);
                            core_close.update(cx, |core, cx| core.dismiss_capture_toast(cx));
                            window.remove_window();
                        }),
                    ),
            )
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key.eq_ignore_ascii_case("escape") {
                    this.core.update(cx, |core, cx| core.dismiss_capture_toast(cx));
                    window.remove_window();
                }
            }))
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.focus(&window.root_view().unwrap().focus_handle(window, cx_ref_unavailable()), cx_ref_unavailable());
            })
    }
}

impl CaptureToastView {
    fn chip(
        &self,
        id: &'static str,
        label: &'static str,
        palette: &AppPalette,
        on_click: impl Fn(&mut Window, &mut gpui::App) + 'static,
    ) -> impl IntoElement {
        let hover = palette.hover_bg;
        div()
            .id(id)
            .px(px(8.0))
            .py(px(4.0))
            .rounded_md()
            .bg(palette.control_bg())
            .border_1()
            .border_color(palette.button_border())
            .text_size(px(11.5))
            .text_color(palette.text_primary)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .on_click(move |_, window, cx| on_click(window, cx))
            .child(label)
    }
}

impl Focusable for CaptureToastView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Unused helper; kept private to satisfy GPUI trait bounds in this module.
fn cx_ref_unavailable() -> &'static mut gpui::App {
    unreachable!()
}
