//! GPUI hardware-accelerated frozen-desktop capture overlay window.

use crate::app::RustyShareCore;
use crate::capture::{CaptureRect, MonitorInfo, WindowInfo};
use crate::ui::theme::{rgb_u8, rgba_u8, AppPalette};
use gpui::{
    canvas, div, fill, img, point, prelude::*, px, size, Bounds, Context, Corners, FocusHandle,
    Focusable, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, Render, Window,
};
use image::RgbaImage;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

/// Action that the capture overlay performs after the user selects a region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapturePurpose {
    /// Standard region snapshot, saved through the normal after-capture pipeline.
    SnapshotAnnotate,
    /// Lightweight region snapshot without extra annotation tooling.
    SnapshotLight,
    /// Pin the selected region as a floating always-on-top image.
    PinRegion,
    /// Run Windows OCR on the selected region.
    OcrRegion,
    /// Pick a region for stitched scrolling capture.
    PickScrollingRegion,
    /// Pick a single screen color and copy its hex value.
    ColorPicker,
    /// Measure a region in pixels.
    ScreenRuler,
    /// Scan a QR code inside the selected region.
    ScanQrRegion,
    /// Pick a region and start video recording.
    PickVideoRegion,
    /// Pick a region and start GIF recording.
    PickGifRegion,
}

impl CapturePurpose {
    /// Short title shown in the overlay hint bar.
    pub fn title(self) -> &'static str {
        match self {
            CapturePurpose::SnapshotAnnotate => "Capture Region",
            CapturePurpose::SnapshotLight => "Light Snapshot",
            CapturePurpose::PinRegion => "Pin Region",
            CapturePurpose::OcrRegion => "OCR Region",
            CapturePurpose::PickScrollingRegion => "Scrolling Capture Region",
            CapturePurpose::ColorPicker => "Color Picker",
            CapturePurpose::ScreenRuler => "Screen Ruler",
            CapturePurpose::ScanQrRegion => "Scan QR Region",
            CapturePurpose::PickVideoRegion => "Record Video Region",
            CapturePurpose::PickGifRegion => "Record GIF Region",
        }
    }

    /// Usage hint displayed in the overlay banner.
    pub fn hint(self) -> &'static str {
        match self {
            CapturePurpose::ColorPicker => "Click any pixel to copy its hex color. Esc cancels.",
            CapturePurpose::ScreenRuler => "Drag to measure distance in pixels. Esc cancels.",
            _ => "Drag to select a region. Esc or right-click cancels.",
        }
    }
}

/// Root GPUI view rendered in a borderless topmost window covering the virtual desktop.
pub struct CaptureOverlayView {
    core: Entity<RustyShareCore>,
    purpose: CapturePurpose,
    palette: AppPalette,
    raw_image: Arc<RgbaImage>,
    render_image: Arc<gpui::RenderImage>,
    image_width: u32,
    image_height: u32,
    virtual_rect: CaptureRect,
    monitors: Vec<MonitorInfo>,
    windows: Vec<WindowInfo>,
    focus_handle: FocusHandle,
    drag_start: Option<Point<Pixels>>,
    drag_current: Option<Point<Pixels>>,
    canvas_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    finished: bool,
}

impl CaptureOverlayView {
    /// Creates the overlay view from a captured virtual desktop frame.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        core: Entity<RustyShareCore>,
        purpose: CapturePurpose,
        palette: AppPalette,
        raw_image: RgbaImage,
        virtual_rect: CaptureRect,
        monitors: Vec<MonitorInfo>,
        windows: Vec<WindowInfo>,
        cx: &mut Context<Self>,
    ) -> Self {
        let image_width = raw_image.width();
        let image_height = raw_image.height();
        let render_image = crate::ui::gpui_image::rgba_to_render_image(&raw_image);
        Self {
            core,
            purpose,
            palette,
            raw_image: Arc::new(raw_image),
            render_image,
            image_width,
            image_height,
            virtual_rect,
            monitors,
            windows,
            focus_handle: cx.focus_handle(),
            drag_start: None,
            drag_current: None,
            canvas_bounds: Rc::new(Cell::new(None)),
            finished: false,
        }
    }

    fn normalized_rect(&self) -> Option<(f32, f32, f32, f32)> {
        let start = self.drag_start?;
        let current = self.drag_current?;
        let bounds = self.canvas_bounds.get()?;
        if bounds.size.width <= px(0.0) || bounds.size.height <= px(0.0) {
            return None;
        }
        let x0 = (start.x - bounds.left()).clamp(px(0.0), bounds.size.width);
        let y0 = (start.y - bounds.top()).clamp(px(0.0), bounds.size.height);
        let x1 = (current.x - bounds.left()).clamp(px(0.0), bounds.size.width);
        let y1 = (current.y - bounds.top()).clamp(px(0.0), bounds.size.height);
        let left = x0.min(x1);
        let top = y0.min(y1);
        let width = (x0 - x1).abs();
        let height = (y0 - y1).abs();
        Some((
            left.as_f32() / bounds.size.width.as_f32(),
            top.as_f32() / bounds.size.height.as_f32(),
            width.as_f32() / bounds.size.width.as_f32(),
            height.as_f32() / bounds.size.height.as_f32(),
        ))
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        self.finished = true;
        self.core.update(cx, |core, cx| {
            core.cancel_capture_overlay(cx);
        });
        window.remove_window();
    }

    fn finish_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        let Some((fx, fy, fw, fh)) = self.normalized_rect() else {
            return;
        };

        if self.purpose == CapturePurpose::ColorPicker {
            let bounds = self.canvas_bounds.get();
            let Some(bounds) = bounds else { return };
            let start = self.drag_start.unwrap_or_default();
            let nx = ((start.x - bounds.left()).as_f32() / bounds.size.width.as_f32()).clamp(0.0, 0.9999);
            let ny = ((start.y - bounds.top()).as_f32() / bounds.size.height.as_f32()).clamp(0.0, 0.9999);
            let px_x = (nx * self.image_width as f32) as u32;
            let px_y = (ny * self.image_height as f32) as u32;
            let pixel = self.raw_image.get_pixel(px_x.min(self.image_width - 1), px_y.min(self.image_height - 1));
            let hex = format!("#{:02X}{:02X}{:02X}", pixel[0], pixel[1], pixel[2]);
            self.finished = true;
            self.core.update(cx, |core, cx| {
                core.complete_overlay_color_picked(hex, cx);
            });
            window.remove_window();
            return;
        }

        if fw < 0.002 || fh < 0.002 {
            // Ignore accidental tiny clicks; keep the overlay open for a real drag.
            self.drag_start = None;
            self.drag_current = None;
            cx.notify();
            return;
        }

        let px_x = ((fx * self.image_width as f32).round() as i64).clamp(0, i64::from(self.image_width) - 1) as u32;
        let px_y = ((fy * self.image_height as f32).round() as i64).clamp(0, i64::from(self.image_height) - 1) as u32;
        let px_w = ((fw * self.image_width as f32).round() as i64).clamp(1, i64::from(self.image_width - px_x)) as u32;
        let px_h = ((fh * self.image_height as f32).round() as i64).clamp(1, i64::from(self.image_height - px_y)) as u32;
        let rect = CaptureRect {
            x: self.virtual_rect.x + px_x as i32,
            y: self.virtual_rect.y + px_y as i32,
            width: px_w,
            height: px_h,
        };

        if self.purpose == CapturePurpose::ScreenRuler {
            let diagonal = ((px_w as f64).hypot(px_h as f64)).round() as u32;
            let summary = format!("{px_w} × {px_h} px (diagonal {diagonal} px)");
            self.finished = true;
            self.core.update(cx, |core, cx| {
                core.complete_overlay_ruler(summary, cx);
            });
            window.remove_window();
            return;
        }

        let cropped = image::imageops::crop_imm(&*self.raw_image, px_x, px_y, px_w, px_h).to_image();
        self.finished = true;
        let purpose = self.purpose;
        self.core.update(cx, |core, cx| {
            core.complete_overlay_selection(purpose, rect, cropped, cx);
        });
        window.remove_window();
    }
}

impl Render for CaptureOverlayView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette.clone();
        let render_image = Arc::clone(&self.render_image);
        let bounds_cell = Rc::clone(&self.canvas_bounds);
        let norm = self.normalized_rect();
        let dim: Hsla = rgba_u8(0, 0, 0, 120).into();
        let accent: Hsla = palette.accent.into();
        let white: Hsla = rgb_u8(255, 255, 255).into();

        let selection_bounds = norm.and_then(|(fx, fy, fw, fh)| {
            let bounds = bounds_cell.get()?;
            Some(Bounds::new(
                point(
                    bounds.left() + bounds.size.width * fx,
                    bounds.top() + bounds.size.height * fy,
                ),
                size(bounds.size.width * fw, bounds.size.height * fh),
            ))
        });

        let size_label = norm.map(|(_, _, fw, fh)| {
            format!(
                "{} × {} px",
                (fw * self.image_width as f32).round() as u32,
                (fh * self.image_height as f32).round() as u32
            )
        });

        let canvas_element = canvas(
            move |bounds, _window, _cx| {
                bounds_cell.set(Some(bounds));
            },
            move |bounds, _, window, _cx| {
                let _ = window.paint_image(
                    bounds,
                    bounds,
                    Corners::default(),
                    Arc::clone(&render_image),
                    0,
                    false,
                );
                if let Some(sel) = selection_bounds {
                    let dim_top = Bounds::new(
                        bounds.origin,
                        size(bounds.size.width, (sel.top() - bounds.top()).max(px(0.0))),
                    );
                    let dim_bottom = Bounds::new(
                        point(bounds.left(), sel.bottom()),
                        size(
                            bounds.size.width,
                            (bounds.bottom() - sel.bottom()).max(px(0.0)),
                        ),
                    );
                    window.paint_quad(fill(dim_top, dim));
                    window.paint_quad(fill(dim_bottom, dim));
                    let _ = window.paint_image(
                        sel,
                        bounds,
                        Corners::default(),
                        Arc::clone(&render_image),
                        0,
                        false,
                    );
                    window.paint_quad(gpui::quad(
                        sel,
                        px(0.0),
                        Hsla::transparent_black(),
                        px(1.5),
                        accent,
                        gpui::BorderStyle::Solid,
                    ));
                } else {
                    window.paint_quad(fill(bounds, dim));
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full();

        let count_text = if self.purpose == CapturePurpose::ColorPicker {
            String::new()
        } else if self.monitors.len() > 1 {
            format!("{} monitors · {} windows", self.monitors.len(), self.windows.len())
        } else {
            String::new()
        };

        div()
            .relative()
            .size_full()
            .bg(rgb_u8(8, 10, 14))
            .track_focus(&self.focus_handle)
            .key_context("CaptureOverlay")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key.eq_ignore_ascii_case("escape") {
                    this.cancel(window, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _: &MouseDownEvent, window, cx| this.cancel(window, cx)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus_handle, cx);
                    this.drag_start = Some(event.position);
                    this.drag_current = Some(event.position);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _window, cx| {
                if this.drag_start.is_some() {
                    this.drag_current = Some(event.position);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, window, cx| {
                    if this.drag_start.is_some() {
                        this.drag_current = Some(event.position);
                        this.finish_selection(window, cx);
                    }
                }),
            )
            .child(canvas_element)
            .child(
                div()
                    .absolute()
                    .top(px(12.0))
                    .left(px(0.0))
                    .right(px(0.0))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .px(px(14.0))
                            .py(px(7.0))
                            .rounded_lg()
                            .bg(rgba_u8(18, 20, 26, 232))
                            .border_1()
                            .border_color(palette.accent)
                            .text_size(px(13.0))
                            .text_color(palette.text_primary)
                            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(self.purpose.title()))
                            .child(div().text_color(palette.text_secondary).child(self.purpose.hint()))
                            .when(!count_text.is_empty(), |d| {
                                d.child(div().text_color(palette.text_secondary).child(count_text))
                            }),
                    ),
            )
            .when_some(size_label, |d, label| {
                d.child(
                    div()
                        .absolute()
                        .bottom(px(16.0))
                        .left(px(16.0))
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded_md()
                        .bg(rgba_u8(18, 20, 26, 220))
                        .text_size(px(12.5))
                        .text_color(white)
                        .child(label),
                )
            })
    }
}

impl Focusable for CaptureOverlayView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
