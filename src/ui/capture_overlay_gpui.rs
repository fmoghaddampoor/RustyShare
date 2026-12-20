//! GPUI hardware-accelerated frozen-desktop capture overlay window.

use crate::app::{OverlayLaunch, RustyShareCore};
use crate::capture::CaptureRect;
use crate::ui::gpui_image::rgba_to_render_image;
use crate::ui::theme::{rgb_u8, rgba_u8};
use gpui::{
    canvas, div, fill, point, prelude::*, px, size, App, Bounds, Context, Corners, Entity,
    FocusHandle, Focusable, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Render, Window,
};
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
    launch: OverlayLaunch,
    render_image: Arc<gpui::RenderImage>,
    focus_handle: FocusHandle,
    drag_start: Option<Point<Pixels>>,
    drag_current: Option<Point<Pixels>>,
    hover_pos: Option<Point<Pixels>>,
    canvas_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    finished: bool,
}

impl CaptureOverlayView {
    /// Creates the overlay view from a frozen virtual-desktop capture.
    pub fn new(core: Entity<RustyShareCore>, launch: OverlayLaunch, cx: &mut Context<Self>) -> Self {
        let render_image = rgba_to_render_image(&launch.image);
        Self {
            core,
            launch,
            render_image,
            focus_handle: cx.focus_handle(),
            drag_start: None,
            drag_current: None,
            hover_pos: None,
            canvas_bounds: Rc::new(Cell::new(None)),
            finished: false,
        }
    }

    fn image_size(&self) -> (f32, f32) {
        (self.launch.image.width().max(1) as f32, self.launch.image.height().max(1) as f32)
    }

    /// Normalized `(x, y, w, h)` selection inside the canvas.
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

    fn canvas_point(&self, pos: Point<Pixels>) -> Option<(f32, f32)> {
        let bounds = self.canvas_bounds.get()?;
        if bounds.size.width <= px(0.0) || bounds.size.height <= px(0.0) {
            return None;
        }
        let nx = ((pos.x - bounds.left()).as_f32() / bounds.size.width.as_f32()).clamp(0.0, 1.0);
        let ny = ((pos.y - bounds.top()).as_f32() / bounds.size.height.as_f32()).clamp(0.0, 1.0);
        Some((nx, ny))
    }

    fn pixel_hex_at(&self, nx: f32, ny: f32) -> String {
        let (iw, ih) = self.image_size();
        let px_x = ((nx * iw) as u32).min(self.launch.image.width().saturating_sub(1));
        let px_y = ((ny * ih) as u32).min(self.launch.image.height().saturating_sub(1));
        let pixel = self.launch.image.get_pixel(px_x, px_y);
        format!("#{:02X}{:02X}{:02X}", pixel[0], pixel[1], pixel[2])
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        self.finished = true;
        self.core.update(cx, |core, cx| {
            core.cancel_capture_overlay();
            cx.notify();
        });
        window.remove_window();
    }

    fn finish_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        let (iw, ih) = self.image_size();

        if self.launch.purpose == CapturePurpose::ColorPicker {
            let pos = self.drag_start.or(self.drag_current).or(self.hover_pos);
            let Some(pos) = pos else { return };
            let Some((nx, ny)) = self.canvas_point(pos) else { return };
            let hex = self.pixel_hex_at(nx, ny);
            self.finished = true;
            self.core.update(cx, |core, cx| {
                core.complete_overlay_color_picked(hex);
                cx.notify();
            });
            window.remove_window();
            return;
        }

        let Some((fx, fy, fw, fh)) = self.normalized_rect() else { return };
        if fw < 0.002 || fh < 0.002 {
            // Ignore accidental tiny clicks; keep the overlay open for a real drag.
            self.drag_start = None;
            self.drag_current = None;
            cx.notify();
            return;
        }

        let img_w = self.launch.image.width();
        let img_h = self.launch.image.height();
        let px_x = ((fx * iw).round() as i64).clamp(0, i64::from(img_w) - 1) as u32;
        let px_y = ((fy * ih).round() as i64).clamp(0, i64::from(img_h) - 1) as u32;
        let px_w = ((fw * iw).round() as i64).clamp(1, i64::from(img_w - px_x)) as u32;
        let px_h = ((fh * ih).round() as i64).clamp(1, i64::from(img_h - px_y)) as u32;
        let vr = self.launch.virtual_rect;
        let rect = CaptureRect {
            x: vr.x + px_x as i32,
            y: vr.y + px_y as i32,
            width: px_w,
            height: px_h,
        };

        if self.launch.purpose == CapturePurpose::ScreenRuler {
            let diagonal = ((px_w as f64).hypot(px_h as f64)).round() as u32;
            let summary = format!("{px_w} × {px_h} px (diagonal {diagonal} px)");
            self.finished = true;
            self.core.update(cx, |core, cx| {
                core.complete_overlay_ruler(summary);
                cx.notify();
            });
            window.remove_window();
            return;
        }

        let cropped = image::imageops::crop_imm(&*self.launch.image, px_x, px_y, px_w, px_h).to_image();
        self.finished = true;
        let purpose = self.launch.purpose;
        self.core.update(cx, |core, cx| {
            core.complete_overlay_selection(purpose, rect, cropped);
            cx.notify();
        });
        window.remove_window();
    }

    fn hovered_window(&self) -> Option<(String, [f32; 4])> {
        let pos = self.hover_pos?;
        if self.drag_start.is_some() {
            return None;
        }
        let (nx, ny) = self.canvas_point(pos)?;
        let (iw, ih) = self.image_size();
        let vr = self.launch.virtual_rect;
        let vx = vr.x as f32 + nx * iw;
        let vy = vr.y as f32 + ny * ih;
        for w in &self.launch.windows {
            let r = w.rect;
            if vx >= r.x as f32
                && vx < (r.x + r.width as i32) as f32
                && vy >= r.y as f32
                && vy < (r.y + r.height as i32) as f32
            {
                let fx = (r.x as f32 - vr.x as f32) / iw;
                let fy = (r.y as f32 - vr.y as f32) / ih;
                let fw = r.width as f32 / iw;
                let fh = r.height as f32 / ih;
                return Some((w.title.clone(), [fx, fy, fw, fh]));
            }
        }
        None
    }
}

impl Render for CaptureOverlayView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.core.read(cx).palette.clone();
        let render_image = Arc::clone(&self.render_image);
        let bounds_cell = Rc::clone(&self.canvas_bounds);
        let norm = self.normalized_rect();
        let purpose = self.launch.purpose;
        let (iw, ih) = self.image_size();
        let dim: Hsla = rgba_u8(0, 0, 0, 120).into();
        let accent: Hsla = palette.accent.into();
        let white: Hsla = rgb_u8(255, 255, 255).into();
        let hovered = self.hovered_window();
        let hover_norm = hovered.as_ref().map(|(_, r)| *r);
        let hover_title = hovered.as_ref().map(|(t, _)| t.clone());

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
        let hover_bounds = hover_norm.and_then(|r| {
            let bounds = bounds_cell.get()?;
            Some(Bounds::new(
                point(
                    bounds.left() + bounds.size.width * r[0],
                    bounds.top() + bounds.size.height * r[1],
                ),
                size(bounds.size.width * r[2], bounds.size.height * r[3]),
            ))
        });

        let hover_canvas_pos = self.hover_pos.and_then(|p| self.canvas_point(p));
        let color_loupe = if purpose == CapturePurpose::ColorPicker {
            hover_canvas_pos.map(|(nx, ny)| {
                let hex = self.pixel_hex_at(nx, ny);
                (nx, ny, hex)
            })
        } else {
            None
        };
        let loupe_hex = color_loupe.as_ref().map(|(_, _, h)| h.clone());
        let hover_virtual = hover_canvas_pos.map(|(nx, ny)| {
            let vr = self.launch.virtual_rect;
            (
                vr.x + (nx * iw).round() as i32,
                vr.y + (ny * ih).round() as i32,
            )
        });

        let size_label = match purpose {
            CapturePurpose::ColorPicker => None,
            _ => norm.map(|(_, _, fw, fh)| {
                format!("{} × {} px", (fw * iw).round() as u32, (fh * ih).round() as u32)
            }),
        };

        let cursor_style = if purpose == CapturePurpose::ColorPicker {
            gpui::CursorStyle::Crosshair
        } else {
            gpui::CursorStyle::Crosshair
        };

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
                if let Some(hb) = hover_bounds {
                    window.paint_quad(gpui::quad(
                        hb,
                        px(0.0),
                        Hsla::transparent_black(),
                        px(2.0),
                        accent,
                        gpui::BorderStyle::Solid,
                    ));
                }
                if let Some(sel) = selection_bounds {
                    let dim_top = Bounds::new(
                        bounds.origin,
                        size(bounds.size.width, (sel.top() - bounds.top()).max(px(0.0))),
                    );
                    let dim_bottom = Bounds::new(
                        point(bounds.left(), sel.bottom()),
                        size(bounds.size.width, (bounds.bottom() - sel.bottom()).max(px(0.0))),
                    );
                    let dim_left = Bounds::new(
                        point(bounds.left(), sel.top()),
                        size((sel.left() - bounds.left()).max(px(0.0)), sel.size.height),
                    );
                    let dim_right = Bounds::new(
                        point(sel.right(), sel.top()),
                        size((bounds.right() - sel.right()).max(px(0.0)), sel.size.height),
                    );
                    window.paint_quad(fill(dim_top, dim));
                    window.paint_quad(fill(dim_bottom, dim));
                    window.paint_quad(fill(dim_left, dim));
                    window.paint_quad(fill(dim_right, dim));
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
                        px(2.0),
                        accent,
                        gpui::BorderStyle::Solid,
                    ));
                } else if hover_bounds.is_none() {
                    window.paint_quad(fill(bounds, dim));
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full();

        let count_text = if purpose == CapturePurpose::ColorPicker {
            String::new()
        } else if self.launch.monitors.len() > 1 {
            format!("{} monitors · {} windows", self.launch.monitors.len(), self.launch.windows.len())
        } else {
            String::new()
        };

        let coord_text = hover_virtual.map(|(x, y)| format!("X {x}  Y {y}")).unwrap_or_default();

        div()
            .relative()
            .size_full()
            .font_family("Inter")
            .bg(rgb_u8(8, 10, 14))
            .cursor(cursor_style)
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
                    this.hover_pos = Some(event.position);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _window, cx| {
                this.hover_pos = Some(event.position);
                if this.drag_start.is_some() {
                    this.drag_current = Some(event.position);
                }
                cx.notify();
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
                            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(purpose.title()))
                            .child(div().text_color(palette.text_secondary).child(purpose.hint()))
                            .when(!count_text.is_empty(), |d| {
                                d.child(div().text_color(palette.text_secondary).child(count_text))
                            }),
                    ),
            )
            .when_some(size_label.clone().or(loupe_hex.clone()), |d, label| {
                d.child(
                    div()
                        .absolute()
                        .bottom(px(16.0))
                        .left(px(16.0))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded_md()
                        .bg(rgba_u8(18, 20, 26, 220))
                        .text_size(px(12.5))
                        .text_color(white)
                        .when_some(loupe_hex, |d, hex| {
                            let rgb = crate::ui::capture_overlay_gpui::hex_to_rgb(&hex);
                            d.child(
                                div()
                                    .size(px(14.0))
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(white)
                                    .bg(rgb_u8(rgb[0], rgb[1], rgb[2])),
                            )
                            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(hex))
                        })
                        .when_some(size_label, |d, label| d.child(label)),
                )
            })
            .when(!coord_text.is_empty(), |d| {
                let coord = coord_text.clone();
                d.child(
                    div()
                        .absolute()
                        .bottom(px(16.0))
                        .right(px(16.0))
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded_md()
                        .bg(rgba_u8(18, 20, 26, 220))
                        .text_size(px(12.0))
                        .text_color(palette.text_secondary)
                        .child(coord),
                )
            })
            .when_some(hover_title, |d, title| {
                d.child(
                    div()
                        .absolute()
                        .top(px(52.0))
                        .left(px(16.0))
                        .max_w(px(420.0))
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded_sm()
                        .bg(rgba_u8(18, 20, 26, 210))
                        .text_size(px(11.5))
                        .text_color(palette.text_secondary)
                        .child(title),
                )
            })
    }
}

fn hex_to_rgb(hex: &str) -> [u8; 3] {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&clean[0..2], 16),
            u8::from_str_radix(&clean[2..4], 16),
            u8::from_str_radix(&clean[4..6], 16),
        ) {
            return [r, g, b];
        }
    }
    [0, 0, 0]
}

impl Focusable for CaptureOverlayView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
