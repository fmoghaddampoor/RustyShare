//! GPUI always-on-top pinned screenshot windows.

use crate::app::RustyShareCore;
use crate::capture::{copy_image_to_clipboard, copy_text_to_clipboard, get_primary_monitor_rect};
use crate::ui::theme::{rgb_u8, rgba_u8, AppPalette};
use crate::ui::win32_window;
use gpui::{
    div, img, point, prelude::*, px, size, App, Bounds, Context, Entity, FocusHandle, Focusable,
    MouseButton, ObjectFit, Render, TitlebarOptions, Window, WindowBounds, WindowOptions,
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
    fn new(
        core: Entity<RustyShareCore>,
        palette: AppPalette,
        title: String,
        image: RgbaImage,
        cx: &mut Context<Self>,
    ) -> Self {
        let render_image = crate::ui::gpui_image::rgba_to_render_image(&image);
        Self {
            core,
            palette,
            title,
            raw_image: Arc::new(image),
            render_image,
            focus_handle: cx.focus_handle(),
        }
    }
}

impl Render for PinnedSnipView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette.clone();
        let core_copy = self.core.clone();
        let raw_for_copy = Arc::clone(&self.raw_image);
        let raw_for_path = Arc::clone(&self.raw_image);

        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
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
                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                        window.start_window_move();
                    })
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(palette.text_primary)
                            .child(self.title.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .id("pin-copy")
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded_sm()
                                    .text_size(px(11.0))
                                    .text_color(palette.text_primary)
                                    .cursor_pointer()
                                    .hover({
                                        let hover = palette.hover_bg;
                                        move |s| s.bg(hover)
                                    })
                                    .on_click(move |_, _, _| {
                                        let _ = copy_image_to_clipboard(&raw_for_copy);
                                    })
                                    .child("Copy"),
                            )
                            .child(
                                div()
                                    .id("pin-path")
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded_sm()
                                    .text_size(px(11.0))
                                    .text_color(palette.text_primary)
                                    .cursor_pointer()
                                    .hover({
                                        let hover = palette.hover_bg;
                                        move |s| s.bg(hover)
                                    })
                                    .on_click(move |_, _, cx| {
                                        core_copy.update(cx, |core, cx| {
                                            core.pin_image_to_disk(
                                                &raw_for_path,
                                                cx,
                                            );
                                        });
                                    })
                                    .child("Save"),
                            )
                            .child(
                                div()
                                    .id("pin-close")
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(20.0))
                                    .rounded_sm()
                                    .text_size(px(12.0))
                                    .text_color(rgb_u8(255, 255, 255))
                                    .bg(palette.danger)
                                    .cursor_pointer()
                                    .on_click(|_, window, _| window.remove_window())
                                    .child("×"),
                            ),
                    ),
            )
            .child(
                div().flex_1().w_full().overflow_hidden().child(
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

/// Opens a new pinned screenshot window centered near the primary monitor.
pub fn open_pinned_snip_window(
    core: Entity<RustyShareCore>,
    image: RgbaImage,
    title: String,
    palette: AppPalette,
    cx: &mut App,
) -> anyhow::Result<()> {
    let img_w = image.width().max(1) as f32;
    let img_h = image.height().max(1) as f32;
    let (work_x, work_y, work_w, work_h) = win32_window::get_primary_monitor_work_area_logical();
    let max_w = (work_w * 0.72).max(160.0);
    let max_h = (work_h * 0.72).max(120.0);
    let scale = (max_w / img_w).min(max_h / img_h).min(1.0);
    let win_w = (img_w * scale).max(180.0);
    let win_h = (img_h * scale + 28.0).max(120.0);
    let offset = (rand_offset(core.clone(), cx) * 36.0).clamp(0.0, 180.0);
    let x = (work_x + (work_w - win_w) * 0.5 + offset - 18.0).max(work_x);
    let y = (work_y + (work_h - win_h) * 0.5 + offset - 18.0).max(work_y);

    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(x), px(y)),
            size: size(px(win_w), px(win_h)),
        })),
        titlebar: Some(TitlebarOptions {
            title: Some("RustyShare Pin".into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        focus: true,
        show: true,
        is_movable: true,
        is_resizable: true,
        window_min_size: Some(size(px(120.0), px(90.0))),
        ..Default::default()
    };

    let task = cx.open_window(options, move |window, cx| {
        let hwnd = win32_window::extract_hwnd(window);
        cx.new(|cx| PinnedSnipView::new(core, palette, title, image, cx))
    });
    cx.spawn(async move |cx| {
        if let Ok(handle) = task.await {
            cx.update(|cx| {
                let _ = handle.update(cx, |_, window, _| {
                    if let Some(hwnd) = win32_window::extract_hwnd(window) {
                        win32_window::set_window_always_on_top(hwnd, true);
                        win32_window::set_exclude_from_capture(hwnd, true);
                        win32_window::set_toolwindow_style(hwnd, true);
                    }
                    window.activate_window();
                });
            });
        }
    })
    .detach();
    let _ = (get_primary_monitor_rect(), rgba_u8(0, 0, 0, 0));
    Ok(())
}

fn rand_offset(core: Entity<RustyShareCore>, cx: &mut App) -> f32 {
    core.update(cx, |core, _| {
        core.next_pin_offset = (core.next_pin_offset + 1) % 5;
        core.next_pin_offset as f32
    })
}
