//! GPUI capture notification toast window shown after a snapshot.

use crate::app::{DashboardPage, RustyShareCore, ToastData};
use crate::capture::{copy_file_to_clipboard, copy_image_to_clipboard, copy_text_to_clipboard};
use crate::history::MediaFilter;
use crate::ui::gpui_image::rgba_to_render_image;
use crate::ui::theme::{rgb_u8, rgba_u8, AppPalette};
use gpui::{
    div, img, prelude::*, px, App, Context, Entity, FocusHandle, Focusable, ObjectFit, Render,
    Subscription, Window,
};
use image::RgbaImage;
use std::sync::Arc;

/// Logical width of the toast window.
pub const NOTIFICATION_WINDOW_WIDTH: f32 = 420.0;
/// Logical height of the toast window.
pub const NOTIFICATION_WINDOW_HEIGHT: f32 = 210.0;

/// Compact always-on-top notification card with quick post-capture actions.
pub struct CaptureToastView {
    core: Entity<RustyShareCore>,
    toast_id: u64,
    palette: AppPalette,
    entry: crate::history::HistoryEntry,
    raw_image: Arc<RgbaImage>,
    render_image: Arc<gpui::RenderImage>,
    focus_handle: FocusHandle,
    _sub: Option<Subscription>,
}

impl CaptureToastView {
    /// Creates a toast view for the given saved entry and captured image.
    pub fn new(
        core: Entity<RustyShareCore>,
        data: ToastData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let palette = core.read(cx).palette.clone();
        let render_image = rgba_to_render_image(&data.image);
        let toast_id = data.id;
        let observed_core = core.clone();
        let sub = window.observe(&core, cx, move |_, window, cx| {
            let alive = observed_core
                .read(cx)
                .toast_data
                .as_ref()
                .is_some_and(|toast| toast.id == toast_id);
            if !alive {
                window.remove_window();
            }
        });
        Self {
            core,
            toast_id,
            palette,
            entry: data.entry,
            raw_image: data.image,
            render_image,
            focus_handle: cx.focus_handle(),
            _sub: Some(sub),
        }
    }

    fn chip(
        &self,
        id: &'static str,
        label: &'static str,
        palette: &AppPalette,
        accent: bool,
        on_click: impl Fn(&mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let hover = if accent {
            palette.accent_hover()
        } else {
            palette.hover_bg
        };
        let bg = if accent { palette.accent } else { palette.control_bg() };
        let fg = if accent {
            rgb_u8(255, 255, 255)
        } else {
            palette.text_primary
        };
        div()
            .id(id)
            .px(px(9.0))
            .py(px(4.0))
            .rounded_md()
            .bg(bg)
            .border_1()
            .border_color(if accent {
                palette.accent
            } else {
                palette.button_border()
            })
            .text_size(px(11.5))
            .text_color(fg)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .on_click(move |_, window, cx| on_click(window, cx))
            .child(label)
    }
}

impl Render for CaptureToastView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette.clone();
        let entry = self.entry.clone();
        let raw_image = Arc::clone(&self.raw_image);
        let core_open = self.core.clone();
        let core_close = self.core.clone();
        let core_edit = self.core.clone();
        let core_pin = self.core.clone();
        let core_copy = self.core.clone();
        let core_path = self.core.clone();
        let core_upload = self.core.clone();
        let image_for_pin = Arc::clone(&self.raw_image);
        let entry_for_edit = entry.clone();
        let entry_for_path = entry.clone();
        let entry_for_open = entry.clone();
        let entry_for_upload = entry.clone();
        let _ = self.toast_id;

        div()
            .flex()
            .flex_col()
            .size_full()
            .font_family("Inter")
            .rounded_lg()
            .overflow_hidden()
            .bg(rgba_u8(22, 24, 30, 250))
            .border_1()
            .border_color(palette.accent)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key.eq_ignore_ascii_case("escape") {
                    this.core.update(cx, |core, cx| {
                        core.dismiss_capture_toast();
                        cx.notify();
                    });
                    window.remove_window();
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .p(px(10.0))
                    .flex_1()
                    .child(
                        div()
                            .w(px(124.0))
                            .h(px(86.0))
                            .rounded_md()
                            .overflow_hidden()
                            .border_1()
                            .border_color(palette.card_border)
                            .bg(palette.input_bg)
                            .child(
                                img(Arc::clone(&self.render_image))
                                    .size_full()
                                    .object_fit(ObjectFit::Cover),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.0))
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(palette.text_primary)
                                    .child("Capture saved"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(palette.text_secondary)
                                    .overflow_hidden()
                                    .child(entry.file_name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(palette.text_secondary)
                                    .child(format!(
                                        "{} × {} · {} · {}",
                                        entry.width,
                                        entry.height,
                                        entry.formatted_size(),
                                        entry.media_kind.label()
                                    )),
                            )
                            .when_some(entry.uploaded_url.clone(), |d, url| {
                                d.child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(palette.success)
                                        .overflow_hidden()
                                        .child(url),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap(px(5.0))
                    .px(px(10.0))
                    .pb(px(10.0))
                    .child(self.chip("toast-open", "Open", &palette, true, move |window, cx| {
                        core_open.update(cx, |core, cx| {
                            core.dismiss_capture_toast();
                            core.show_dashboard(DashboardPage::History(MediaFilter::All));
                            cx.notify();
                        });
                        window.remove_window();
                    }))
                    .child(self.chip("toast-edit", "Edit", &palette, false, move |window, cx| {
                        core_edit.update(cx, |core, cx| {
                            core.dismiss_capture_toast();
                            core.open_image_file_in_editor(&entry_for_edit.file_path);
                            cx.notify();
                        });
                        window.remove_window();
                    }))
                    .child(self.chip("toast-copy-img", "Copy Image", &palette, false, move |_, cx| {
                        let _ = copy_image_to_clipboard(&raw_image);
                        core_copy.update(cx, |core, cx| {
                            core.set_status("Copied captured image to clipboard");
                            cx.notify();
                        });
                    }))
                    .child(self.chip("toast-copy-path", "Copy Path", &palette, false, move |_, cx| {
                        let _ = copy_file_to_clipboard(&entry_for_path.file_path);
                        let _ = copy_text_to_clipboard(&entry_for_path.file_path.to_string_lossy());
                        core_path.update(cx, |core, cx| {
                            core.set_status("Copied screenshot file and path to clipboard");
                            cx.notify();
                        });
                    }))
                    .child(self.chip("toast-pin", "Pin", &palette, false, move |window, cx| {
                        core_pin.update(cx, |core, cx| {
                            core.dismiss_capture_toast();
                            core.pin_image((*image_for_pin).clone(), entry.file_name.clone());
                            cx.notify();
                        });
                        window.remove_window();
                    }))
                    .child(self.chip("toast-upload", "Upload", &palette, false, move |_, cx| {
                        core_upload.update(cx, |core, cx| {
                            core.spawn_upload_job(
                                entry_for_upload.id.clone(),
                                entry_for_upload.file_path.clone(),
                                core.settings.after_capture.auto_copy_uploaded_url,
                            );
                            cx.notify();
                        });
                    }))
                    .child(self.chip("toast-close", "Close", &palette, false, move |window, cx| {
                        core_close.update(cx, |core, cx| {
                            core.dismiss_capture_toast();
                            cx.notify();
                        });
                        window.remove_window();
                    })),
            )
    }
}

impl Focusable for CaptureToastView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
