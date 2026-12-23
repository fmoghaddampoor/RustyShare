//! Bespoke vector brand emblem and monochrome geometric icons painted via GPUI paths and quads.

use crate::ui::theme::{rgb_u8, rgba_u8};
use gpui::{
    Bounds, IntoElement, PathBuilder, Pixels, Point, Rgba, StrokeOptions, Window, canvas, point,
    prelude::*, px, quad, size,
};

/// Bespoke icon identifiers for RustyShare navigation & controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarIcon {
    CaptureRegion,
    RepeatLastRegion,
    CaptureFullscreen,
    CaptureActiveWindow,
    ScrollingCapture,
    ScreenRuler,
    ScanQr,
    ColorPicker,
    OcrRegion,
    RecordVideoRegion,
    RecordVideoScreen,
    RecordGif,
    RecordAudio,
    StopRecording,
    HomeShortcuts,
    History,
    ImageHistory,
    GifHistory,
    VideoHistory,
    AudioHistory,
    ImageEditor,
    Tools,
    Settings,
    Hotkeys,
    Folder,
    About,
    ThemeMoon,
    ThemeSun,
    Pin,
    CanvasOps,
    StarFilled,
    StarOutline,
    DragOut,
    ChevronDown,
    ChevronUp,
    ChevronLeft,
    ChevronRight,
    WindowMinimize,
    WindowMaximize,
    WindowRestore,
    WindowClose,
}

/// Renders RustyShare's forged-rust Hex-Shutter emblem inside a `size_px x size_px` GPUI element.
pub fn rustyshare_emblem(size_px: f32) -> impl IntoElement {
    canvas(
        move |_, _, _| {},
        move |bounds, _, window, _| {
            paint_rustyshare_emblem(bounds, window);
        },
    )
    .size(px(size_px))
    .flex_none()
}

/// Renders a bespoke geometric `SidebarIcon` inside a `size_px x size_px` GPUI element.
pub fn sidebar_icon(icon: SidebarIcon, size_px: f32, color: Rgba) -> impl IntoElement {
    canvas(
        move |_, _, _| {},
        move |bounds, _, window, _| {
            paint_sidebar_icon(bounds, window, icon, color);
        },
    )
    .size(px(size_px))
    .flex_none()
}

/// Paints RustyShare's original forged-rust Hex-Shutter emblem inside `bounds`.
pub fn paint_rustyshare_emblem(bounds: Bounds<Pixels>, window: &mut Window) {
    let rust_orange = rgb_u8(242, 100, 25);
    let warm_amber = rgb_u8(255, 166, 43);
    let cyber_cyan = rgb_u8(6, 182, 212);
    let deep_slate = rgb_u8(20, 24, 33);

    let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
    let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
    let radius = f32::from(bounds.size.width).min(f32::from(bounds.size.height)) * 0.45;
    if radius <= 0.0 {
        return;
    }

    let mut hex_pts = Vec::with_capacity(6);
    for i in 0..6 {
        let angle = (i as f32) * (std::f32::consts::TAU / 6.0) - std::f32::consts::FRAC_PI_6;
        hex_pts.push(pt(cx + radius * angle.cos(), cy + radius * angle.sin()));
    }
    paint_polygon_filled(window, &hex_pts, deep_slate);
    paint_polyline(
        window,
        &hex_pts,
        true,
        (radius * 0.14).max(1.5),
        rust_orange,
    );

    let d_r = radius * 0.58;
    let diamond = [
        pt(cx, cy - d_r),
        pt(cx + d_r, cy),
        pt(cx, cy + d_r),
        pt(cx - d_r, cy),
    ];
    paint_polyline(window, &diamond, true, (radius * 0.11).max(1.2), cyber_cyan);

    paint_circle_filled(window, cx, cy, (radius * 0.22).max(2.2), warm_amber);
    paint_circle_stroke(window, cx, cy, (radius * 0.31).max(3.0), 1.2, cyber_cyan);
}

/// Paints a bespoke geometric vector icon for a sidebar item or header action.
pub fn paint_sidebar_icon(
    bounds: Bounds<Pixels>,
    window: &mut Window,
    icon: SidebarIcon,
    color: Rgba,
) {
    let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
    let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
    let r = f32::from(bounds.size.width).min(f32::from(bounds.size.height)) * 0.42;
    if r <= 0.0 {
        return;
    }
    let stroke_w = 1.5_f32;
    let cyan = rgb_u8(6, 182, 212);
    let orange = rgb_u8(242, 100, 25);
    let amber = rgb_u8(245, 166, 35);

    match icon {
        SidebarIcon::CaptureRegion => {
            let b = r * 0.85;
            let seg = r * 0.42;
            for (sx, sy) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let corner_x = cx + sx * b;
                let corner_y = cy + sy * b;
                paint_line(
                    window,
                    pt(corner_x, corner_y),
                    pt(corner_x - sx * seg, corner_y),
                    stroke_w,
                    color,
                );
                paint_line(
                    window,
                    pt(corner_x, corner_y),
                    pt(corner_x, corner_y - sy * seg),
                    stroke_w,
                    color,
                );
            }
            paint_circle_filled(window, cx, cy, 2.0, cyan);
        }
        SidebarIcon::RepeatLastRegion => {
            let b = r * 0.88;
            let seg = r * 0.34;
            for (sx, sy) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let corner_x = cx + sx * b;
                let corner_y = cy + sy * b;
                paint_line(
                    window,
                    pt(corner_x, corner_y),
                    pt(corner_x - sx * seg, corner_y),
                    stroke_w,
                    color,
                );
                paint_line(
                    window,
                    pt(corner_x, corner_y),
                    pt(corner_x, corner_y - sy * seg),
                    stroke_w,
                    color,
                );
            }
            let arc_r = r * 0.42;
            let mut pts = Vec::with_capacity(11);
            for i in 0..=10 {
                let a = -0.3 + (i as f32 / 10.0) * (std::f32::consts::TAU * 0.72);
                pts.push(pt(cx + arc_r * a.cos(), cy + arc_r * a.sin()));
            }
            paint_polyline(window, &pts, false, 1.4, cyan);
            let tip_x = cx + arc_r;
            let tip_y = cy - arc_r * 0.25;
            paint_polygon_filled(
                window,
                &[
                    pt(tip_x, tip_y),
                    pt(tip_x - 3.2, tip_y - 1.5),
                    pt(tip_x - 1.0, tip_y + 2.8),
                ],
                cyan,
            );
        }
        SidebarIcon::ScrollingCapture => {
            paint_rect_stroke_center(window, cx, cy, r * 1.45, r * 1.85, 2.0, stroke_w, color);
            let up = [
                pt(cx - r * 0.34, cy - r * 0.12),
                pt(cx, cy - r * 0.48),
                pt(cx + r * 0.34, cy - r * 0.12),
            ];
            let down = [
                pt(cx - r * 0.34, cy + r * 0.12),
                pt(cx, cy + r * 0.48),
                pt(cx + r * 0.34, cy + r * 0.12),
            ];
            paint_polyline(window, &up, false, 1.4, cyan);
            paint_polyline(window, &down, false, 1.4, cyan);
        }
        SidebarIcon::ScreenRuler => {
            let bar_w = r * 1.9;
            let bar_h = r * 0.9;
            let bar_top = cy - bar_h * 0.5;
            paint_rect_stroke_center(window, cx, cy, bar_w, bar_h, 1.0, stroke_w, color);
            for (idx, frac) in [-0.55_f32, -0.18, 0.18, 0.55].iter().enumerate() {
                let x = cx + r * frac;
                let h = if idx % 2 == 0 { r * 0.45 } else { r * 0.28 };
                paint_line(window, pt(x, bar_top), pt(x, bar_top + h), stroke_w, color);
            }
        }
        SidebarIcon::ScanQr => {
            let q = r * 0.62;
            paint_rect_stroke_center(window, cx - r * 0.46, cy - r * 0.46, q, q, 0.0, stroke_w, color);
            paint_rect_stroke_center(window, cx + r * 0.46, cy - r * 0.46, q, q, 0.0, stroke_w, color);
            paint_rect_stroke_center(window, cx - r * 0.46, cy + r * 0.46, q, q, 0.0, stroke_w, color);
            paint_rect_filled_center(window, cx + r * 0.42, cy + r * 0.42, r * 0.42, r * 0.42, 0.0, cyan);
        }
        SidebarIcon::ColorPicker => {
            let tip = pt(cx - r * 0.72, cy + r * 0.72);
            let collar_x = cx + r * 0.2;
            let collar_y = cy - r * 0.2;
            let bulb = pt(cx + r * 0.65, cy - r * 0.65);
            paint_line(window, tip, pt(collar_x, collar_y), stroke_w, color);
            paint_line(
                window,
                pt(collar_x - r * 0.25, collar_y - r * 0.25),
                pt(collar_x + r * 0.25, collar_y + r * 0.25),
                1.8,
                color,
            );
            paint_line(window, pt(collar_x, collar_y), bulb, 3.2, color);
            paint_circle_filled(window, cx - r * 0.72, cy + r * 0.72, 1.8, cyan);
        }
        SidebarIcon::CaptureFullscreen => {
            let w = r * 1.9;
            let h = r * 1.45;
            paint_rect_stroke_center(window, cx, cy, w, h, 2.0, stroke_w, color);
            paint_line(
                window,
                pt(cx - w * 0.5 + 2.0, cy - h * 0.5 + 2.0),
                pt(cx + w * 0.5 - 2.0, cy + h * 0.5 - 2.0),
                1.1,
                color,
            );
        }
        SidebarIcon::CaptureActiveWindow => {
            let w = r * 1.85;
            let h = r * 1.55;
            let bar_y = cy - h * 0.5 + r * 0.48;
            paint_rect_stroke_center(window, cx, cy, w, h, 2.0, stroke_w, color);
            paint_line(window, pt(cx - w * 0.5, bar_y), pt(cx + w * 0.5, bar_y), stroke_w, color);
        }
        SidebarIcon::OcrRegion => {
            paint_rect_stroke_center(window, cx, cy, r * 1.75, r * 1.65, 2.0, stroke_w, color);
            paint_line(
                window,
                pt(cx - r * 0.48, cy - r * 0.25),
                pt(cx + r * 0.48, cy - r * 0.25),
                1.4,
                cyan,
            );
            paint_line(
                window,
                pt(cx - r * 0.48, cy + r * 0.22),
                pt(cx + r * 0.25, cy + r * 0.22),
                stroke_w,
                color,
            );
        }
        SidebarIcon::RecordVideoRegion | SidebarIcon::RecordVideoScreen => {
            let cam_cx = cx - r * 0.15;
            let cam_w = r * 1.35;
            let cam_h = r * 1.1;
            paint_rect_stroke_center(window, cam_cx, cy, cam_w, cam_h, 2.0, stroke_w, color);
            let cam_right = cam_cx + cam_w * 0.5;
            paint_polygon_filled(
                window,
                &[
                    pt(cam_right + 1.0, cy),
                    pt(cx + r * 0.95, cy - r * 0.42),
                    pt(cx + r * 0.95, cy + r * 0.42),
                ],
                color,
            );
            if icon == SidebarIcon::RecordVideoRegion {
                paint_circle_filled(window, cam_cx, cy, 2.2, orange);
            }
        }
        SidebarIcon::RecordGif => {
            paint_rect_stroke_center(window, cx, cy, r * 2.0, r * 1.35, 4.0, stroke_w, color);
            paint_circle_filled(window, cx - r * 0.42, cy, 2.1, amber);
            paint_circle_filled(window, cx + r * 0.35, cy, 2.1, cyan);
        }
        SidebarIcon::RecordAudio => {
            paint_rect_stroke_center(window, cx, cy - r * 0.22, r * 0.72, r * 1.05, 4.0, stroke_w, color);
            let cradle = [
                pt(cx - r * 0.62, cy - r * 0.1),
                pt(cx - r * 0.45, cy + r * 0.42),
                pt(cx + r * 0.45, cy + r * 0.42),
                pt(cx + r * 0.62, cy - r * 0.1),
            ];
            paint_polyline(window, &cradle, false, stroke_w, color);
            paint_line(window, pt(cx, cy + r * 0.42), pt(cx, cy + r * 0.78), stroke_w, color);
            paint_line(
                window,
                pt(cx - r * 0.38, cy + r * 0.78),
                pt(cx + r * 0.38, cy + r * 0.78),
                stroke_w,
                color,
            );
        }
        SidebarIcon::StopRecording => {
            paint_rect_filled_center(window, cx, cy, r * 1.25, r * 1.25, 2.0, rgb_u8(255, 255, 255));
        }
        SidebarIcon::HomeShortcuts => {
            paint_rect_stroke_center(window, cx, cy, r * 1.75, r * 1.75, 3.0, stroke_w, color);
            let bolt = [
                pt(cx + r * 0.15, cy - r * 0.55),
                pt(cx - r * 0.3, cy + r * 0.05),
                pt(cx + r * 0.05, cy + r * 0.05),
                pt(cx - r * 0.15, cy + r * 0.55),
            ];
            paint_polyline(window, &bolt, false, stroke_w, color);
        }
        SidebarIcon::History => {
            let gap = 1.5_f32;
            let sz = r * 0.72;
            for (ox, oy) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                paint_rect_stroke_center(
                    window,
                    cx + ox * (sz * 0.5 + gap * 0.5),
                    cy + oy * (sz * 0.5 + gap * 0.5),
                    sz,
                    sz,
                    1.0,
                    stroke_w,
                    color,
                );
            }
        }
        SidebarIcon::ImageHistory => {
            let w = r * 1.8;
            let h = r * 1.45;
            paint_rect_stroke_center(window, cx, cy, w, h, 2.0, stroke_w, color);
            let left = cx - w * 0.5;
            let right = cx + w * 0.5;
            let bottom = cy + h * 0.5;
            paint_polyline(
                window,
                &[
                    pt(left + 2.0, bottom - 2.0),
                    pt(cx - r * 0.15, cy),
                    pt(right - 2.0, bottom - 2.0),
                ],
                false,
                stroke_w,
                color,
            );
        }
        SidebarIcon::GifHistory => {
            paint_circle_stroke(window, cx, cy, r * 0.82, stroke_w, color);
            paint_polygon_filled(
                window,
                &[
                    pt(cx - r * 0.2, cy - r * 0.38),
                    pt(cx + r * 0.45, cy),
                    pt(cx - r * 0.2, cy + r * 0.38),
                ],
                color,
            );
        }
        SidebarIcon::VideoHistory => {
            paint_rect_stroke_center(window, cx, cy, r * 1.85, r * 1.4, 2.0, stroke_w, color);
            paint_polygon_filled(
                window,
                &[
                    pt(cx - r * 0.22, cy - r * 0.35),
                    pt(cx + r * 0.42, cy),
                    pt(cx - r * 0.22, cy + r * 0.35),
                ],
                color,
            );
        }
        SidebarIcon::AudioHistory => {
            let heights = [0.45_f32, 0.95, 0.65, 0.8];
            for (i, h) in heights.iter().enumerate() {
                let x = cx + (i as f32 - 1.5) * (r * 0.44);
                paint_line(
                    window,
                    pt(x, cy - r * h * 0.72),
                    pt(x, cy + r * h * 0.72),
                    2.0,
                    color,
                );
            }
        }
        SidebarIcon::ImageEditor => {
            paint_line(
                window,
                pt(cx - r * 0.7, cy + r * 0.7),
                pt(cx + r * 0.65, cy - r * 0.65),
                2.2,
                color,
            );
            paint_circle_filled(window, cx - r * 0.72, cy + r * 0.72, 1.8, orange);
        }
        SidebarIcon::Tools => {
            for (y_off, knob_x) in [(-r * 0.38, r * 0.25), (r * 0.38, -r * 0.28)] {
                paint_line(
                    window,
                    pt(cx - r * 0.85, cy + y_off),
                    pt(cx + r * 0.85, cy + y_off),
                    stroke_w,
                    color,
                );
                paint_circle_filled(window, cx + knob_x, cy + y_off, 2.3, color);
            }
        }
        SidebarIcon::Settings => {
            let mut pts = Vec::with_capacity(6);
            for i in 0..6 {
                let a = (i as f32) * (std::f32::consts::TAU / 6.0);
                pts.push(pt(cx + r * 0.85 * a.cos(), cy + r * 0.85 * a.sin()));
            }
            paint_polyline(window, &pts, true, stroke_w, color);
            paint_circle_stroke(window, cx, cy, r * 0.32, stroke_w, color);
        }
        SidebarIcon::Hotkeys => {
            paint_rect_stroke_center(window, cx, cy, r * 1.9, r * 1.35, 3.0, stroke_w, color);
            paint_line(
                window,
                pt(cx - r * 0.45, cy + r * 0.25),
                pt(cx + r * 0.45, cy + r * 0.25),
                stroke_w,
                color,
            );
        }
        SidebarIcon::Folder => {
            let body_cx = cx;
            let body_cy = cy + r * 0.15;
            let body_w = r * 1.85;
            let body_h = r * 1.25;
            paint_rect_stroke_center(window, body_cx, body_cy, body_w, body_h, 2.0, stroke_w, color);
            let tab_left = body_cx - body_w * 0.5;
            let tab_top = body_cy - body_h * 0.5 - r * 0.32;
            let tab_w = r * 0.8;
            let tab_h = r * 0.34;
            paint_rect_stroke(window, tab_left, tab_top, tab_w, tab_h, 1.0, stroke_w, color);
        }
        SidebarIcon::About => {
            paint_circle_stroke(window, cx, cy, r * 0.86, stroke_w, color);
            paint_circle_filled(window, cx, cy - r * 0.38, 1.3, color);
            paint_line(window, pt(cx, cy - r * 0.1), pt(cx, cy + r * 0.46), 1.8, color);
        }
        SidebarIcon::ThemeMoon => {
            use std::f32::consts::{FRAC_PI_4, PI, TAU};
            let radius = r * 0.90;
            let direction = -FRAC_PI_4;
            let tip_angle = 1.16_f32;
            let offset = 2.0 * radius * tip_angle.cos();
            let cutout_x = cx + direction.cos() * offset;
            let cutout_y = cy + direction.sin() * offset;
            let mut polygon = Vec::with_capacity(34);
            for segment in 0..=16 {
                let t = segment as f32 / 16.0;
                let angle = direction + tip_angle + t * (TAU - 2.0 * tip_angle);
                polygon.push(pt(cx + angle.cos() * radius, cy + angle.sin() * radius));
            }
            for segment in (0..=16).rev() {
                let t = segment as f32 / 16.0;
                let angle = direction + PI - tip_angle + t * (2.0 * tip_angle);
                polygon.push(pt(cutout_x + angle.cos() * radius, cutout_y + angle.sin() * radius));
            }
            paint_polygon_filled(window, &polygon, color);
            paint_polyline(window, &polygon, true, 0.8, color);
        }
        SidebarIcon::ThemeSun => {
            paint_circle_stroke(window, cx, cy, r * 0.45, stroke_w, color);
            for i in 0..8 {
                let a = (i as f32) * (std::f32::consts::TAU / 8.0);
                paint_line(
                    window,
                    pt(cx + r * 0.65 * a.cos(), cy + r * 0.65 * a.sin()),
                    pt(cx + r * 0.95 * a.cos(), cy + r * 0.95 * a.sin()),
                    stroke_w,
                    color,
                );
            }
        }
        SidebarIcon::Pin => {
            let p_top_l = pt(cx - r * 0.1, cy - r * 0.72);
            let p_top_r = pt(cx + r * 0.72, cy + r * 0.1);
            let p_mid_l = pt(cx - r * 0.48, cy - r * 0.1);
            let p_mid_r = pt(cx + r * 0.1, cy + r * 0.48);
            paint_line(window, p_top_l, p_top_r, 1.8, color);
            paint_line(window, p_top_l, p_mid_l, stroke_w, color);
            paint_line(window, p_top_r, p_mid_r, stroke_w, color);
            paint_line(window, p_mid_l, p_mid_r, 1.8, color);
            paint_line(
                window,
                pt(cx - r * 0.19, cy + r * 0.19),
                pt(cx - r * 0.78, cy + r * 0.78),
                1.7,
                color,
            );
        }
        SidebarIcon::WindowMinimize => {
            paint_line(window, pt(cx - r * 0.7, cy), pt(cx + r * 0.7, cy), stroke_w, color);
        }
        SidebarIcon::WindowMaximize => {
            paint_rect_stroke_center(window, cx, cy, r * 1.45, r * 1.45, 1.0, stroke_w, color);
        }
        SidebarIcon::WindowRestore => {
            let front_cx = cx - r * 0.15;
            let front_cy = cy + r * 0.15;
            let front_sz = r * 1.15;
            let front_left = front_cx - front_sz * 0.5;
            let front_right = front_cx + front_sz * 0.5;
            let front_top = front_cy - front_sz * 0.5;
            let front_bottom = front_cy + front_sz * 0.5;
            let shift_x = r * 0.25;
            let shift_y = -r * 0.25;
            paint_polyline(
                window,
                &[
                    pt(front_left + shift_x, front_top + shift_y),
                    pt(front_right + shift_x, front_top + shift_y),
                    pt(front_right + shift_x, front_bottom + shift_y),
                ],
                false,
                stroke_w,
                color,
            );
            paint_rect_stroke(
                window,
                front_left,
                front_top,
                front_sz,
                front_sz,
                1.0,
                stroke_w,
                color,
            );
        }
        SidebarIcon::WindowClose => {
            let d = r * 0.65;
            paint_line(window, pt(cx - d, cy - d), pt(cx + d, cy + d), 1.6, color);
            paint_line(window, pt(cx + d, cy - d), pt(cx - d, cy + d), 1.6, color);
        }
        SidebarIcon::CanvasOps => {
            paint_rect_stroke_center(window, cx, cy, r * 1.55, r * 1.3, 2.0, stroke_w, color);
            let p1 = pt(cx - r * 0.42, cy + r * 0.32);
            let p2 = pt(cx + r * 0.42, cy - r * 0.32);
            paint_line(window, p1, p2, stroke_w, color);
            paint_polygon_filled(
                window,
                &[
                    p2,
                    pt(cx + r * 0.42 - 3.2, cy - r * 0.32 + 0.2),
                    pt(cx + r * 0.42 - 0.2, cy - r * 0.32 + 3.2),
                ],
                color,
            );
            paint_polygon_filled(
                window,
                &[
                    p1,
                    pt(cx - r * 0.42 + 3.2, cy + r * 0.32 - 0.2),
                    pt(cx - r * 0.42 + 0.2, cy + r * 0.32 - 3.2),
                ],
                color,
            );
        }
        SidebarIcon::StarFilled | SidebarIcon::StarOutline => {
            let mut star = Vec::with_capacity(10);
            for i in 0..10 {
                let rad = if i % 2 == 0 { r * 0.92 } else { r * 0.42 };
                let a = -std::f32::consts::FRAC_PI_2 + (i as f32) * (std::f32::consts::TAU / 10.0);
                star.push(pt(cx + rad * a.cos(), cy + rad * a.sin()));
            }
            if icon == SidebarIcon::StarFilled {
                paint_polygon_filled(
                    window,
                    &[star[0], star[2], star[4], star[6], star[8]],
                    color,
                );
                paint_polyline(window, &star, true, 1.3, color);
            } else {
                paint_polyline(window, &star, true, 1.3, color);
            }
        }
        SidebarIcon::DragOut => {
            let tray = [
                pt(cx, cy - r * 0.72),
                pt(cx - r * 0.72, cy - r * 0.72),
                pt(cx - r * 0.72, cy + r * 0.72),
                pt(cx + r * 0.72, cy + r * 0.72),
                pt(cx + r * 0.72, cy),
            ];
            paint_polyline(window, &tray, false, stroke_w, color);
            let tip_x = cx + r * 0.78;
            let tip_y = cy - r * 0.78;
            let tip = pt(tip_x, tip_y);
            paint_line(window, pt(cx - r * 0.15, cy + r * 0.15), tip, 1.7, color);
            paint_line(window, tip, pt(tip_x - r * 0.48, tip_y), stroke_w, color);
            paint_line(window, tip, pt(tip_x, tip_y + r * 0.48), stroke_w, color);
        }
        SidebarIcon::ChevronDown => {
            paint_polyline(
                window,
                &[
                    pt(cx - r * 0.52, cy - r * 0.2),
                    pt(cx, cy + r * 0.34),
                    pt(cx + r * 0.52, cy - r * 0.2),
                ],
                false,
                stroke_w,
                color,
            );
        }
        SidebarIcon::ChevronUp => {
            paint_polyline(
                window,
                &[
                    pt(cx - r * 0.52, cy + r * 0.24),
                    pt(cx, cy - r * 0.3),
                    pt(cx + r * 0.52, cy + r * 0.24),
                ],
                false,
                stroke_w,
                color,
            );
        }
        SidebarIcon::ChevronLeft => {
            paint_polyline(
                window,
                &[
                    pt(cx + r * 0.24, cy - r * 0.52),
                    pt(cx - r * 0.3, cy),
                    pt(cx + r * 0.24, cy + r * 0.52),
                ],
                false,
                stroke_w,
                color,
            );
        }
        SidebarIcon::ChevronRight => {
            paint_polyline(
                window,
                &[
                    pt(cx - r * 0.24, cy - r * 0.52),
                    pt(cx + r * 0.3, cy),
                    pt(cx - r * 0.24, cy + r * 0.52),
                ],
                false,
                stroke_w,
                color,
            );
        }
    }
}

fn pt(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

/// Paints the crisp white checkbox checkmark inside `bounds`, matching the original geometry.
pub fn paint_checkmark(window: &mut Window, bounds: Bounds<Pixels>, color: Rgba) {
    let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
    let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
    let points = [
        pt(cx - 4.2, cy + 0.2),
        pt(cx - 1.1, cy + 3.4),
        pt(cx + 4.5, cy - 3.2),
    ];
    paint_polyline(window, &points, false, 2.0, color);
}

pub(crate) fn paint_line(
    window: &mut Window,
    start: Point<Pixels>,
    end: Point<Pixels>,
    width: f32,
    color: Rgba,
) {
    let mut builder = PathBuilder::stroke(px(width)).with_style(gpui::PathStyle::Stroke(
        StrokeOptions {
            line_width: width,
            line_cap: gpui::LineCap::Round,
            line_join: gpui::LineJoin::Round,
            ..Default::default()
        },
    ));
    builder.move_to(start);
    builder.line_to(end);
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

pub(crate) fn paint_polyline(
    window: &mut Window,
    points: &[Point<Pixels>],
    closed: bool,
    width: f32,
    color: Rgba,
) {
    if points.len() < 2 {
        return;
    }
    let mut builder = PathBuilder::stroke(px(width)).with_style(gpui::PathStyle::Stroke(
        StrokeOptions {
            line_width: width,
            line_cap: gpui::LineCap::Round,
            line_join: gpui::LineJoin::Round,
            ..Default::default()
        },
    ));
    builder.add_polygon(points, closed);
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

pub(crate) fn paint_polygon_filled(window: &mut Window, points: &[Point<Pixels>], color: Rgba) {
    if points.len() < 3 {
        return;
    }
    let mut builder = PathBuilder::fill();
    builder.add_polygon(points, true);
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

pub(crate) fn paint_rect_filled_center(
    window: &mut Window,
    cx: f32,
    cy: f32,
    width: f32,
    height: f32,
    radius: f32,
    color: Rgba,
) {
    let rect = Bounds::new(
        point(px(cx - width * 0.5), px(cy - height * 0.5)),
        size(px(width), px(height)),
    );
    window.paint_quad(quad(
        rect,
        px(radius),
        color,
        px(0.0),
        rgba_u8(0, 0, 0, 0),
        Default::default(),
    ));
}

pub(crate) fn paint_rect_stroke_center(
    window: &mut Window,
    cx: f32,
    cy: f32,
    width: f32,
    height: f32,
    radius: f32,
    stroke_w: f32,
    color: Rgba,
) {
    paint_rect_stroke(
        window,
        cx - width * 0.5,
        cy - height * 0.5,
        width,
        height,
        radius,
        stroke_w,
        color,
    );
}

fn paint_rect_stroke(
    window: &mut Window,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    radius: f32,
    stroke_w: f32,
    color: Rgba,
) {
    let rect = Bounds::new(point(px(left), px(top)), size(px(width), px(height)));
    window.paint_quad(quad(
        rect,
        px(radius),
        rgba_u8(0, 0, 0, 0),
        px(stroke_w),
        color,
        Default::default(),
    ));
}

pub(crate) fn paint_circle_filled(window: &mut Window, cx: f32, cy: f32, radius: f32, color: Rgba) {
    paint_rect_filled_center(window, cx, cy, radius * 2.0, radius * 2.0, radius, color);
}

pub(crate) fn paint_circle_stroke(
    window: &mut Window,
    cx: f32,
    cy: f32,
    radius: f32,
    stroke_w: f32,
    color: Rgba,
) {
    paint_rect_stroke_center(
        window,
        cx,
        cy,
        radius * 2.0,
        radius * 2.0,
        radius,
        stroke_w,
        color,
    );
}
/// Dedicated RustyShare-original glyph for each named theme preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeIcon {
    /// Faceted graphite crystal / pencil-tip hexagon.
    Graphite,
    /// Concentric depth rings with ocean waves.
    Abyss,
    /// Flame.
    Ember,
    /// Eclipse / black-hole ring.
    Void,
    /// Mountain peaks above a water line.
    Fjord,
    /// Leaf.
    Moss,
    /// Sheet of paper with a folded corner.
    Paper,
    /// Snowflake.
    Snow,
}

impl ThemeIcon {
    /// Maps a persisted theme preset to its glyph.
    pub fn for_preset(preset: crate::config::ThemePreset) -> Self {
        use crate::config::ThemePreset;
        match preset {
            ThemePreset::Graphite => ThemeIcon::Graphite,
            ThemePreset::Abyss => ThemeIcon::Abyss,
            ThemePreset::Ember => ThemeIcon::Ember,
            ThemePreset::Void => ThemeIcon::Void,
            ThemePreset::Fjord => ThemeIcon::Fjord,
            ThemePreset::Moss => ThemeIcon::Moss,
            ThemePreset::Paper => ThemeIcon::Paper,
            ThemePreset::Snow => ThemeIcon::Snow,
        }
    }
}

/// Renders a theme preset glyph inside a `size_px x size_px` GPUI element.
pub fn theme_icon(icon: ThemeIcon, size_px: f32, color: Rgba, accent: Rgba) -> impl IntoElement {
    canvas(
        move |_, _, _| {},
        move |bounds, _, window, _| {
            paint_theme_icon(bounds, window, icon, color, accent);
        },
    )
    .size(px(size_px))
    .flex_none()
}

/// Renders a tiny sun or crescent-moon micro-badge (dark/light cue) centered in its box.
pub fn theme_mode_badge(
    radius: f32,
    is_dark: bool,
    color: Rgba,
    bg: Rgba,
) -> impl IntoElement {
    let box_size = radius * 2.0 + 2.4;
    canvas(
        move |_, _, _| {},
        move |bounds, _, window, _| {
            let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
            let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
            paint_theme_mode_badge(window, cx, cy, radius, is_dark, color, bg);
        },
    )
    .size(px(box_size))
    .flex_none()
}

/// Paints the dedicated 16x16 vector glyph for a named theme preset inside `bounds`.
pub fn paint_theme_icon(
    bounds: Bounds<Pixels>,
    window: &mut Window,
    icon: ThemeIcon,
    color: Rgba,
    accent: Rgba,
) {
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_3, PI, TAU};

    let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
    let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
    let r = f32::from(bounds.size.width).min(f32::from(bounds.size.height)) * 0.42;

    match icon {
        ThemeIcon::Graphite => {
            // Faceted graphite crystal / pencil-tip hexagon with inner facets.
            let mut hex = Vec::with_capacity(6);
            for i in 0..6 {
                let a = (i as f32) * (TAU / 6.0) - FRAC_PI_2;
                hex.push(pt(cx + r * 0.92 * a.cos(), cy + r * 0.92 * a.sin()));
            }
            paint_polyline(window, &hex, true, 1.4, color);
            for i in [1usize, 3, 5] {
                paint_line(window, pt(cx, cy), hex[i], 1.0, color);
            }
            paint_polygon_filled(window, &[pt(cx, cy), hex[0], hex[1]], accent);
            paint_circle_filled(window, cx, cy, 1.3, accent);
        }
        ThemeIcon::Abyss => {
            // Concentric depth rings descending into ocean waves.
            for (i, frac) in [0.92_f32, 0.62, 0.32].iter().enumerate() {
                let radius = r * frac;
                let mut pts = Vec::with_capacity(25);
                for s in 0..=24 {
                    let a = PI + (s as f32 / 24.0) * PI;
                    pts.push(pt(
                        cx + radius * a.cos(),
                        cy + r * 0.12 + radius * a.sin(),
                    ));
                }
                paint_polyline(window, &pts, false, 1.4, if i == 0 { color } else { accent });
            }
            let mut wave = Vec::with_capacity(13);
            for s in 0..=12 {
                let t = s as f32 / 12.0;
                let x = cx - r * 0.95 + t * r * 1.9;
                let y = cy + r * 0.68 + (t * TAU * 1.5).sin() * r * 0.12;
                wave.push(pt(x, y));
            }
            paint_polyline(window, &wave, false, 1.4, accent);
        }
        ThemeIcon::Ember => {
            // Flame silhouette with a bright inner tongue.
            let tip = pt(cx + r * 0.08, cy - r * 0.95);
            let mut outline = Vec::with_capacity(28);
            outline.push(tip);
            for s in 1..=12 {
                let t = s as f32 / 12.0;
                let a = -FRAC_PI_2 + t * PI * 0.95;
                outline.push(pt(
                    cx + r * 0.1 + r * 0.62 * a.cos().max(-0.25) + t * r * 0.12,
                    cy + r * 0.34 + r * 0.58 * a.sin() + (1.0 - t) * r * 0.22,
                ));
            }
            for s in 1..=10 {
                let t = s as f32 / 10.0;
                let a = FRAC_PI_2 + t * PI * 0.85;
                outline.push(pt(
                    cx - r * 0.18 + r * 0.52 * a.cos(),
                    cy + r * 0.3 + r * 0.56 * a.sin(),
                ));
            }
            paint_polyline(window, &outline, true, 1.4, color);
            let inner = [
                pt(cx + r * 0.06, cy - r * 0.22),
                pt(cx + r * 0.32, cy + r * 0.34),
                pt(cx + r * 0.06, cy + r * 0.72),
                pt(cx - r * 0.24, cy + r * 0.34),
            ];
            paint_polygon_filled(window, &inner, accent);
        }
        ThemeIcon::Void => {
            // Eclipse / black-hole ring with a glowing accretion arc.
            paint_circle_stroke(window, cx, cy, r * 0.72, 1.7, accent);
            paint_circle_stroke(window, cx, cy, r * 0.4, 1.2, color);
            let mut glow = Vec::with_capacity(9);
            for s in 0..=8 {
                let a = -PI * 0.75 + (s as f32 / 8.0) * PI * 0.62;
                glow.push(pt(cx + r * 1.02 * a.cos(), cy + r * 1.02 * a.sin()));
            }
            paint_polyline(window, &glow, false, 1.8, accent);
            paint_circle_filled(window, cx, cy, r * 0.14, accent);
        }
        ThemeIcon::Fjord => {
            // Two mountain peaks above a frost water line.
            let peaks = [
                pt(cx - r * 0.98, cy + r * 0.28),
                pt(cx - r * 0.34, cy - r * 0.62),
                pt(cx + r * 0.02, cy - r * 0.06),
                pt(cx + r * 0.34, cy - r * 0.46),
                pt(cx + r * 0.98, cy + r * 0.28),
            ];
            paint_polyline(window, &peaks, false, 1.4, color);
            let snow_cap = [
                pt(cx - r * 0.52, cy - r * 0.36),
                pt(cx - r * 0.34, cy - r * 0.42),
                pt(cx - r * 0.2, cy - r * 0.32),
            ];
            paint_polyline(window, &snow_cap, false, 1.4, accent);
            for (idx, y) in [0.56_f32, 0.8].iter().enumerate() {
                let mut wave = Vec::with_capacity(9);
                for s in 0..=8 {
                    let t = s as f32 / 8.0;
                    wave.push(pt(
                        cx - r * 0.95 + t * r * 1.9,
                        cy + r * y
                            + if idx == 0 {
                                (t * TAU).sin() * r * 0.07
                            } else {
                                0.0
                            },
                    ));
                }
                paint_polyline(window, &wave, false, 1.4, accent);
            }
        }
        ThemeIcon::Moss => {
            // Pointed leaf with midrib and stem.
            let mut leaf = Vec::with_capacity(25);
            for s in 0..=24 {
                let t = s as f32 / 24.0;
                let a = t * TAU;
                let x = (a.cos() * 0.55 + 0.15) * r * 0.95;
                let y = a.sin() * r * 0.62;
                let rot = -0.7_f32;
                leaf.push(pt(
                    cx + x * rot.cos() - y * rot.sin(),
                    cy + x * rot.sin() + y * rot.cos(),
                ));
            }
            paint_polyline(window, &leaf, true, 1.4, color);
            let base = pt(cx - r * 0.55, cy + r * 0.58);
            let tip = pt(cx + r * 0.62, cy - r * 0.6);
            paint_line(window, base, tip, 1.4, accent);
            paint_line(
                window,
                pt(cx - r * 0.2, cy + r * 0.22),
                pt(cx + r * 0.14, cy + r * 0.02),
                1.1,
                color,
            );
            paint_line(
                window,
                pt(cx + r * 0.08, cy - r * 0.08),
                pt(cx + r * 0.24, cy - r * 0.34),
                1.1,
                color,
            );
        }
        ThemeIcon::Paper => {
            // Sheet of paper with a folded top-right corner and text lines.
            let fold = r * 0.34;
            let left = cx - r * 0.66;
            let right = cx + r * 0.66;
            let top = cy - r * 0.84;
            let bottom = cy + r * 0.84;
            let outline = [
                pt(left, top),
                pt(right - fold, top),
                pt(right, top + fold),
                pt(right, bottom),
                pt(left, bottom),
                pt(left, top),
            ];
            paint_polyline(window, &outline, false, 1.4, color);
            let corner = [
                pt(right - fold, top),
                pt(right - fold, top + fold),
                pt(right, top + fold),
            ];
            paint_polyline(window, &corner, false, 1.4, accent);
            for (idx, frac) in [0.34_f32, 0.56, 0.78].iter().enumerate() {
                let y = top + (bottom - top) * frac;
                let x2 = if idx == 2 {
                    right - r * 0.5
                } else {
                    right - r * 0.26
                };
                paint_line(
                    window,
                    pt(left + r * 0.26, y),
                    pt(x2, y),
                    1.1,
                    if idx == 0 { accent } else { color },
                );
            }
        }
        ThemeIcon::Snow => {
            // Six-spoke snowflake with branch ticks.
            for i in 0..6 {
                let a = (i as f32) * (TAU / 6.0) + FRAC_PI_2;
                let dir = (a.cos(), a.sin());
                let outer = pt(cx + dir.0 * r * 0.95, cy + dir.1 * r * 0.95);
                paint_line(window, pt(cx, cy), outer, 1.4, color);
                for frac in [0.52_f32, 0.76] {
                    let bx = cx + dir.0 * r * 0.95 * frac;
                    let by = cy + dir.1 * r * 0.95 * frac;
                    for sign in [-1.0_f32, 1.0_f32] {
                        let ba = a + sign * FRAC_PI_3;
                        let tip = pt(
                            bx + ba.cos() * r * 0.26,
                            by + ba.sin() * r * 0.26,
                        );
                        paint_line(window, pt(bx, by), tip, 1.4, accent);
                    }
                }
            }
            paint_circle_filled(window, cx, cy, 1.4, accent);
        }
    }
}

/// Paints a tiny sun or crescent-moon micro-badge (dark/light cue) centered at `(cx, cy)`.
pub fn paint_theme_mode_badge(
    window: &mut Window,
    cx: f32,
    cy: f32,
    radius: f32,
    is_dark: bool,
    color: Rgba,
    bg: Rgba,
) {
    use std::f32::consts::TAU;
    paint_circle_filled(window, cx, cy, radius + 1.2, bg);
    if is_dark {
        // Crescent moon.
        let r = radius * 0.86;
        paint_circle_filled(window, cx, cy, r, color);
        paint_circle_filled(window, cx + r * 0.52, cy - r * 0.34, r * 0.82, bg);
    } else {
        // Small sun.
        let r = radius * 0.42;
        paint_circle_filled(window, cx, cy, r, color);
        for i in 0..8 {
            let a = (i as f32) * (TAU / 8.0);
            let dir = (a.cos(), a.sin());
            paint_line(
                window,
                pt(cx + dir.0 * radius * 0.68, cy + dir.1 * radius * 0.68),
                pt(cx + dir.0 * radius, cy + dir.1 * radius),
                0.9,
                color,
            );
        }
    }
}
