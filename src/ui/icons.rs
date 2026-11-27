use crate::editor::AnnotationTool;
use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};

/// Bespoke icon identifiers for RustyShare navigation & controls (distinct from ShareX).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarIcon {
    CaptureRegion,
    CaptureFullscreen,
    CaptureActiveWindow,
    OcrRegion,
    RecordVideoRegion,
    RecordVideoScreen,
    RecordGif,
    StopRecording,
    HomeShortcuts,
    History,
    ImageHistory,
    GifHistory,
    VideoHistory,
    ImageEditor,
    Settings,
    Hotkeys,
    Folder,
    About,
    ThemeMoon,
    ThemeSun,
    Pin,
    WindowMinimize,
    WindowMaximize,
    WindowRestore,
    WindowClose,
}

/// Paints RustyShare's original forged-rust Hex-Shutter emblem (distinct from ShareX's swirl).
pub fn paint_rustyshare_emblem(painter: &Painter, center: Pos2, radius: f32) {
    let rust_orange = Color32::from_rgb(242, 100, 25);
    let warm_amber = Color32::from_rgb(255, 166, 43);
    let cyber_cyan = Color32::from_rgb(6, 182, 212);
    let deep_slate = Color32::from_rgb(20, 24, 33);

    // Outer hexagonal frame
    let mut hex_pts = Vec::with_capacity(6);
    for i in 0..6 {
        let angle = (i as f32) * (std::f32::consts::TAU / 6.0) - std::f32::consts::FRAC_PI_6;
        hex_pts.push(Pos2::new(
            center.x + radius * angle.cos(),
            center.y + radius * angle.sin(),
        ));
    }
    painter.add(egui::Shape::convex_polygon(
        hex_pts.clone(),
        deep_slate,
        Stroke::new((radius * 0.14).max(1.5_f32), rust_orange),
    ));

    // Inner rotated shutter diamond
    let d_r = radius * 0.58;
    let diamond = vec![
        Pos2::new(center.x, center.y - d_r),
        Pos2::new(center.x + d_r, center.y),
        Pos2::new(center.x, center.y + d_r),
        Pos2::new(center.x - d_r, center.y),
    ];
    painter.add(egui::Shape::convex_polygon(
        diamond,
        Color32::TRANSPARENT,
        Stroke::new((radius * 0.11).max(1.2_f32), cyber_cyan),
    ));

    // Accent notch + bright optical core
    painter.circle_filled(center, (radius * 0.22).max(2.2_f32), warm_amber);
    painter.circle_stroke(
        center,
        (radius * 0.31).max(3.0_f32),
        Stroke::new(1.2_f32, cyber_cyan),
    );
}

/// Paints a bespoke 16x16 geometric vector icon for a sidebar item or header action.
pub fn paint_sidebar_icon(painter: &Painter, rect: Rect, icon: SidebarIcon, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.42;
    let stroke = Stroke::new(1.5_f32, color);

    match icon {
        SidebarIcon::CaptureRegion => {
            // Dashed-style corner brackets + center crosshair
            let b = r * 0.85;
            let seg = r * 0.42;
            for (sx, sy) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let corner = Pos2::new(c.x + sx * b, c.y + sy * b);
                painter.line_segment([corner, Pos2::new(corner.x - sx * seg, corner.y)], stroke);
                painter.line_segment([corner, Pos2::new(corner.x, corner.y - sy * seg)], stroke);
            }
            painter.circle_filled(c, 2.0_f32, Color32::from_rgb(6, 182, 212));
        }
        SidebarIcon::CaptureFullscreen => {
            let box_r = Rect::from_center_size(c, Vec2::new(r * 1.9, r * 1.45));
            painter.rect_stroke(box_r, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.line_segment(
                [box_r.left_top() + Vec2::new(2.0, 2.0), box_r.right_bottom() - Vec2::new(2.0, 2.0)],
                Stroke::new(1.1_f32, color),
            );
        }
        SidebarIcon::CaptureActiveWindow => {
            let win_r = Rect::from_center_size(c, Vec2::new(r * 1.85, r * 1.55));
            painter.rect_stroke(win_r, CornerRadius::same(2), stroke, StrokeKind::Inside);
            let bar_y = win_r.min.y + r * 0.48;
            painter.line_segment([Pos2::new(win_r.min.x, bar_y), Pos2::new(win_r.max.x, bar_y)], stroke);
        }
        SidebarIcon::OcrRegion => {
            // Magnifying frame around "A" text scan lines
            let scan_r = Rect::from_center_size(c, Vec2::new(r * 1.75, r * 1.65));
            painter.rect_stroke(scan_r, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.line_segment(
                [Pos2::new(c.x - r * 0.48, c.y - r * 0.25), Pos2::new(c.x + r * 0.48, c.y - r * 0.25)],
                Stroke::new(1.4_f32, Color32::from_rgb(6, 182, 212)),
            );
            painter.line_segment(
                [Pos2::new(c.x - r * 0.48, c.y + r * 0.2), Pos2::new(c.x + r * 0.25, c.y + r * 0.2)],
                stroke,
            );
        }
        SidebarIcon::RecordVideoRegion | SidebarIcon::RecordVideoScreen => {
            let cam_r = Rect::from_center_size(c - Vec2::new(r * 0.15, 0.0), Vec2::new(r * 1.35, r * 1.1));
            painter.rect_stroke(cam_r, CornerRadius::same(2), stroke, StrokeKind::Inside);
            let tri = vec![
                Pos2::new(cam_r.max.x + 1.0, c.y),
                Pos2::new(c.x + r * 0.95, c.y - r * 0.42),
                Pos2::new(c.x + r * 0.95, c.y + r * 0.42),
            ];
            painter.add(egui::Shape::convex_polygon(tri, color, Stroke::NONE));
            if icon == SidebarIcon::RecordVideoRegion {
                painter.circle_filled(cam_r.center(), 2.2_f32, Color32::from_rgb(242, 100, 25));
            }
        }
        SidebarIcon::RecordGif => {
            let pill = Rect::from_center_size(c, Vec2::new(r * 2.0, r * 1.35));
            painter.rect_stroke(pill, CornerRadius::same(4), stroke, StrokeKind::Inside);
            painter.circle_filled(Pos2::new(c.x - r * 0.42, c.y), 2.1_f32, Color32::from_rgb(245, 166, 35));
            painter.circle_filled(Pos2::new(c.x + r * 0.35, c.y), 2.1_f32, Color32::from_rgb(6, 182, 212));
        }
        SidebarIcon::StopRecording => {
            let sq = Rect::from_center_size(c, Vec2::splat(r * 1.25));
            painter.rect_filled(sq, CornerRadius::same(2), Color32::WHITE);
        }
        SidebarIcon::HomeShortcuts => {
            // Lightning bolt inside rounded keycap
            let key_r = Rect::from_center_size(c, Vec2::splat(r * 1.75));
            painter.rect_stroke(key_r, CornerRadius::same(3), stroke, StrokeKind::Inside);
            let pts = vec![
                Pos2::new(c.x + r * 0.15, c.y - r * 0.55),
                Pos2::new(c.x - r * 0.3, c.y + r * 0.05),
                Pos2::new(c.x + r * 0.05, c.y + r * 0.05),
                Pos2::new(c.x - r * 0.15, c.y + r * 0.55),
            ];
            painter.add(egui::Shape::line(pts, Stroke::new(1.5_f32, color)));
        }
        SidebarIcon::History => {
            // 2x2 mosaic grid
            let gap = 1.5_f32;
            let sz = r * 0.72;
            for (ox, oy) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let cell = Rect::from_center_size(
                    Pos2::new(c.x + ox * (sz * 0.5 + gap * 0.5), c.y + oy * (sz * 0.5 + gap * 0.5)),
                    Vec2::splat(sz),
                );
                painter.rect_stroke(cell, CornerRadius::same(1), stroke, StrokeKind::Inside);
            }
        }
        SidebarIcon::ImageHistory => {
            let frame = Rect::from_center_size(c, Vec2::new(r * 1.8, r * 1.45));
            painter.rect_stroke(frame, CornerRadius::same(2), stroke, StrokeKind::Inside);
            let mountain = vec![
                Pos2::new(frame.min.x + 2.0, frame.max.y - 2.0),
                Pos2::new(c.x - r * 0.15, c.y),
                Pos2::new(frame.max.x - 2.0, frame.max.y - 2.0),
            ];
            painter.add(egui::Shape::line(mountain, stroke));
        }
        SidebarIcon::GifHistory => {
            painter.circle_stroke(c, r * 0.82, stroke);
            let tri = vec![
                Pos2::new(c.x - r * 0.2, c.y - r * 0.38),
                Pos2::new(c.x + r * 0.45, c.y),
                Pos2::new(c.x - r * 0.2, c.y + r * 0.38),
            ];
            painter.add(egui::Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        SidebarIcon::VideoHistory => {
            let film = Rect::from_center_size(c, Vec2::new(r * 1.85, r * 1.4));
            painter.rect_stroke(film, CornerRadius::same(2), stroke, StrokeKind::Inside);
            let tri = vec![
                Pos2::new(c.x - r * 0.22, c.y - r * 0.35),
                Pos2::new(c.x + r * 0.42, c.y),
                Pos2::new(c.x - r * 0.22, c.y + r * 0.35),
            ];
            painter.add(egui::Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        SidebarIcon::ImageEditor => {
            // Diagonal stylus nib
            painter.line_segment(
                [Pos2::new(c.x - r * 0.7, c.y + r * 0.7), Pos2::new(c.x + r * 0.65, c.y - r * 0.65)],
                Stroke::new(2.2_f32, color),
            );
            painter.circle_filled(Pos2::new(c.x - r * 0.72, c.y + r * 0.72), 1.8_f32, Color32::from_rgb(242, 100, 25));
        }
        SidebarIcon::Settings => {
            // Hex nut / gear ring
            let mut pts = Vec::with_capacity(7);
            for i in 0..=6 {
                let a = (i as f32) * (std::f32::consts::TAU / 6.0);
                pts.push(Pos2::new(c.x + r * 0.85 * a.cos(), c.y + r * 0.85 * a.sin()));
            }
            painter.add(egui::Shape::line(pts, stroke));
            painter.circle_stroke(c, r * 0.32, stroke);
        }
        SidebarIcon::Hotkeys => {
            let cap = Rect::from_center_size(c, Vec2::new(r * 1.9, r * 1.35));
            painter.rect_stroke(cap, CornerRadius::same(3), stroke, StrokeKind::Inside);
            painter.line_segment(
                [Pos2::new(c.x - r * 0.45, c.y + r * 0.25), Pos2::new(c.x + r * 0.45, c.y + r * 0.25)],
                stroke,
            );
        }
        SidebarIcon::Folder => {
            let body = Rect::from_center_size(c + Vec2::new(0.0, r * 0.15), Vec2::new(r * 1.85, r * 1.25));
            painter.rect_stroke(body, CornerRadius::same(2), stroke, StrokeKind::Inside);
            let tab = Rect::from_min_size(
                Pos2::new(body.min.x, body.min.y - r * 0.32),
                Vec2::new(r * 0.8, r * 0.34),
            );
            painter.rect_stroke(tab, CornerRadius::same(1), stroke, StrokeKind::Inside);
        }
        SidebarIcon::About => {
            painter.circle_stroke(c, r * 0.86, stroke);
            painter.circle_filled(Pos2::new(c.x, c.y - r * 0.38), 1.3_f32, color);
            painter.line_segment(
                [Pos2::new(c.x, c.y - r * 0.1), Pos2::new(c.x, c.y + r * 0.46)],
                Stroke::new(1.8_f32, color),
            );
        }
        SidebarIcon::ThemeMoon => {
            painter.circle_stroke(c, r * 0.78, stroke);
            painter.circle_filled(Pos2::new(c.x + r * 0.28, c.y - r * 0.22), r * 0.45, color);
        }
        SidebarIcon::ThemeSun => {
            painter.circle_stroke(c, r * 0.45, stroke);
            for i in 0..8 {
                let a = (i as f32) * (std::f32::consts::TAU / 8.0);
                painter.line_segment(
                    [
                        Pos2::new(c.x + r * 0.65 * a.cos(), c.y + r * 0.65 * a.sin()),
                        Pos2::new(c.x + r * 0.95 * a.cos(), c.y + r * 0.95 * a.sin()),
                    ],
                    stroke,
                );
            }
        }
        SidebarIcon::Pin => {
            // Crisp tilted pushpin glyph (top head, collar bar, pointed needle)
            let p_top_l = Pos2::new(c.x - r * 0.1, c.y - r * 0.72);
            let p_top_r = Pos2::new(c.x + r * 0.72, c.y + r * 0.1);
            let p_mid_l = Pos2::new(c.x - r * 0.48, c.y - r * 0.1);
            let p_mid_r = Pos2::new(c.x + r * 0.1, c.y + r * 0.48);
            painter.line_segment([p_top_l, p_top_r], Stroke::new(1.8_f32, color));
            painter.line_segment([p_top_l, p_mid_l], stroke);
            painter.line_segment([p_top_r, p_mid_r], stroke);
            painter.line_segment([p_mid_l, p_mid_r], Stroke::new(1.8_f32, color));
            let base = Pos2::new(c.x - r * 0.19, c.y + r * 0.19);
            let tip = Pos2::new(c.x - r * 0.78, c.y + r * 0.78);
            painter.line_segment([base, tip], Stroke::new(1.7_f32, color));
        }
        SidebarIcon::WindowMinimize => {
            painter.line_segment(
                [Pos2::new(c.x - r * 0.7, c.y), Pos2::new(c.x + r * 0.7, c.y)],
                stroke,
            );
        }
        SidebarIcon::WindowMaximize => {
            let box_r = Rect::from_center_size(c, Vec2::splat(r * 1.45));
            painter.rect_stroke(box_r, CornerRadius::same(1), stroke, StrokeKind::Inside);
        }
        SidebarIcon::WindowRestore => {
            let front = Rect::from_center_size(
                c + Vec2::new(-r * 0.15, r * 0.15),
                Vec2::splat(r * 1.15),
            );
            let back_r = front.right_top() + Vec2::new(r * 0.25, -r * 0.25);
            let back_l = front.left_top() + Vec2::new(r * 0.25, -r * 0.25);
            let back_b = front.right_bottom() + Vec2::new(r * 0.25, -r * 0.25);
            painter.add(egui::Shape::line(vec![back_l, back_r, back_b], stroke));
            painter.rect_stroke(front, CornerRadius::same(1), stroke, StrokeKind::Inside);
        }
        SidebarIcon::WindowClose => {
            let d = r * 0.65;
            painter.line_segment(
                [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
                Stroke::new(1.6_f32, color),
            );
            painter.line_segment(
                [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)],
                Stroke::new(1.6_f32, color),
            );
        }
    }
}

/// Paints bespoke geometric vector icons for each ShareX-style annotation tool button.
pub fn paint_tool_icon(painter: &Painter, rect: Rect, tool: AnnotationTool, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.36;
    let stroke = Stroke::new(1.6_f32, color);

    match tool {
        AnnotationTool::Select => {
            let pts = vec![
                Pos2::new(c.x - r * 0.55, c.y - r * 0.75),
                Pos2::new(c.x - r * 0.55, c.y + r * 0.65),
                Pos2::new(c.x - r * 0.1, c.y + r * 0.25),
                Pos2::new(c.x + r * 0.65, c.y + r * 0.2),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        AnnotationTool::Rectangle => {
            let box_r = Rect::from_center_size(c, Vec2::new(r * 1.75, r * 1.35));
            painter.rect_stroke(box_r, CornerRadius::same(1), stroke, StrokeKind::Inside);
        }
        AnnotationTool::Ellipse => {
            painter.circle_stroke(c, r * 0.82, stroke);
        }
        AnnotationTool::Line => {
            painter.line_segment(
                [Pos2::new(c.x - r * 0.75, c.y + r * 0.65), Pos2::new(c.x + r * 0.75, c.y - r * 0.65)],
                Stroke::new(2.0_f32, color),
            );
        }
        AnnotationTool::Arrow => {
            let p1 = Pos2::new(c.x - r * 0.75, c.y + r * 0.65);
            let p2 = Pos2::new(c.x + r * 0.75, c.y - r * 0.65);
            painter.line_segment([p1, p2], Stroke::new(2.0_f32, color));
            let head = vec![
                p2,
                Pos2::new(p2.x - r * 0.65, p2.y + r * 0.08),
                Pos2::new(p2.x - r * 0.08, p2.y + r * 0.65),
            ];
            painter.add(egui::Shape::convex_polygon(head, color, Stroke::NONE));
        }
        AnnotationTool::Freehand => {
            let pts = vec![
                Pos2::new(c.x - r * 0.8, c.y + r * 0.4),
                Pos2::new(c.x - r * 0.25, c.y - r * 0.55),
                Pos2::new(c.x + r * 0.25, c.y + r * 0.45),
                Pos2::new(c.x + r * 0.8, c.y - r * 0.35),
            ];
            painter.add(egui::Shape::line(pts, Stroke::new(1.8_f32, color)));
        }
        AnnotationTool::Highlighter => {
            painter.line_segment(
                [Pos2::new(c.x - r * 0.7, c.y + r * 0.35), Pos2::new(c.x + r * 0.7, c.y - r * 0.35)],
                Stroke::new(5.0_f32, Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 150)),
            );
        }
        AnnotationTool::Text => {
            painter.line_segment(
                [Pos2::new(c.x - r * 0.7, c.y - r * 0.65), Pos2::new(c.x + r * 0.7, c.y - r * 0.65)],
                Stroke::new(2.0_f32, color),
            );
            painter.line_segment(
                [Pos2::new(c.x, c.y - r * 0.65), Pos2::new(c.x, c.y + r * 0.75)],
                Stroke::new(2.0_f32, color),
            );
        }
        AnnotationTool::SpeechBalloon => {
            let b = Rect::from_center_size(c - Vec2::new(0.0, r * 0.15), Vec2::new(r * 1.7, r * 1.15));
            painter.rect_stroke(b, CornerRadius::same(3), stroke, StrokeKind::Inside);
            painter.line_segment(
                [Pos2::new(c.x - r * 0.25, b.max.y), Pos2::new(c.x - r * 0.45, c.y + r * 0.85)],
                stroke,
            );
        }
        AnnotationTool::StepBadge => {
            painter.circle_filled(c, r * 0.82, color);
            painter.text(
                c,
                egui::Align2::CENTER_CENTER,
                "1",
                egui::FontId::proportional(r * 1.1),
                Color32::from_rgb(20, 24, 30),
            );
        }
        AnnotationTool::Blur => {
            painter.circle_stroke(c, r * 0.82, stroke);
            painter.circle_filled(c, r * 0.42, Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 120));
        }
        AnnotationTool::Pixelate => {
            let sz = r * 0.75;
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(c.x - sz, c.y - sz), Vec2::splat(sz)),
                CornerRadius::ZERO,
                color,
            );
            painter.rect_filled(
                Rect::from_min_size(c, Vec2::splat(sz)),
                CornerRadius::ZERO,
                color,
            );
            painter.rect_stroke(
                Rect::from_center_size(c, Vec2::splat(sz * 2.0)),
                CornerRadius::ZERO,
                Stroke::new(1.0_f32, color),
                StrokeKind::Inside,
            );
        }
        AnnotationTool::Crop => {
            let p1 = Pos2::new(c.x - r * 0.75, c.y - r * 0.35);
            let p2 = Pos2::new(c.x + r * 0.45, c.y - r * 0.35);
            let p3 = Pos2::new(c.x + r * 0.45, c.y + r * 0.85);
            painter.add(egui::Shape::line(vec![p1, p2, p3], stroke));
            let q1 = Pos2::new(c.x - r * 0.45, c.y - r * 0.85);
            let q2 = Pos2::new(c.x - r * 0.45, c.y + r * 0.35);
            let q3 = Pos2::new(c.x + r * 0.75, c.y + r * 0.35);
            painter.add(egui::Shape::line(vec![q1, q2, q3], stroke));
        }
    }
}