use crate::editor::AnnotationTool;
use crate::ui::theme::AppPalette;
use egui::{Color32, CornerRadius, FontId, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

/// Bespoke icon identifiers for RustyShare navigation & controls (distinct from ShareX).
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
        SidebarIcon::RepeatLastRegion => {
            // Dotted/bracket corner frame + circular replay arrow inside
            let b = r * 0.88;
            let seg = r * 0.34;
            for (sx, sy) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let corner = Pos2::new(c.x + sx * b, c.y + sy * b);
                painter.line_segment([corner, Pos2::new(corner.x - sx * seg, corner.y)], stroke);
                painter.line_segment([corner, Pos2::new(corner.x, corner.y - sy * seg)], stroke);
            }
            let arc_r = r * 0.42;
            let mut pts = Vec::with_capacity(11);
            for i in 0..=10 {
                let a = -0.3 + (i as f32 / 10.0) * (std::f32::consts::TAU * 0.72);
                pts.push(Pos2::new(c.x + arc_r * a.cos(), c.y + arc_r * a.sin()));
            }
            painter.add(egui::Shape::line(pts, Stroke::new(1.4_f32, Color32::from_rgb(6, 182, 212))));
            let tip = Pos2::new(c.x + arc_r, c.y - arc_r * 0.25);
            painter.add(egui::Shape::convex_polygon(
                vec![tip, tip + Vec2::new(-3.2, -1.5), tip + Vec2::new(-1.0, 2.8)],
                Color32::from_rgb(6, 182, 212),
                Stroke::NONE,
            ));
        }
        SidebarIcon::ScrollingCapture => {
            // Tall scroll page with up/down scroll chevrons
            let page = Rect::from_center_size(c, Vec2::new(r * 1.45, r * 1.85));
            painter.rect_stroke(page, CornerRadius::same(2), stroke, StrokeKind::Inside);
            let up = [
                Pos2::new(c.x - r * 0.34, c.y - r * 0.12),
                Pos2::new(c.x, c.y - r * 0.48),
                Pos2::new(c.x + r * 0.34, c.y - r * 0.12),
            ];
            let down = [
                Pos2::new(c.x - r * 0.34, c.y + r * 0.12),
                Pos2::new(c.x, c.y + r * 0.48),
                Pos2::new(c.x + r * 0.34, c.y + r * 0.12),
            ];
            let cyan = Stroke::new(1.4_f32, Color32::from_rgb(6, 182, 212));
            painter.add(egui::Shape::line(up.to_vec(), cyan));
            painter.add(egui::Shape::line(down.to_vec(), cyan));
        }
        SidebarIcon::ScreenRuler => {
            // Horizontal ruler bar with vertical calibration ticks
            let bar = Rect::from_center_size(c, Vec2::new(r * 1.9, r * 0.9));
            painter.rect_stroke(bar, CornerRadius::same(1), stroke, StrokeKind::Inside);
            for (idx, frac) in [-0.55_f32, -0.18, 0.18, 0.55].iter().enumerate() {
                let x = c.x + r * frac;
                let h = if idx % 2 == 0 { r * 0.45 } else { r * 0.28 };
                painter.line_segment(
                    [Pos2::new(x, bar.min.y), Pos2::new(x, bar.min.y + h)],
                    stroke,
                );
            }
        }
        SidebarIcon::ScanQr => {
            // 3 QR finder boxes + center module
            let q = r * 0.62;
            let tl = Rect::from_center_size(Pos2::new(c.x - r * 0.46, c.y - r * 0.46), Vec2::splat(q));
            let tr = Rect::from_center_size(Pos2::new(c.x + r * 0.46, c.y - r * 0.46), Vec2::splat(q));
            let bl = Rect::from_center_size(Pos2::new(c.x - r * 0.46, c.y + r * 0.46), Vec2::splat(q));
            painter.rect_stroke(tl, CornerRadius::ZERO, stroke, StrokeKind::Inside);
            painter.rect_stroke(tr, CornerRadius::ZERO, stroke, StrokeKind::Inside);
            painter.rect_stroke(bl, CornerRadius::ZERO, stroke, StrokeKind::Inside);
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(c.x + r * 0.42, c.y + r * 0.42), Vec2::splat(r * 0.42)),
                CornerRadius::ZERO,
                Color32::from_rgb(6, 182, 212),
            );
        }
        SidebarIcon::ColorPicker => {
            // Eyedropper pipette angled bottom-left to top-right
            let tip = Pos2::new(c.x - r * 0.72, c.y + r * 0.72);
            let collar = Pos2::new(c.x + r * 0.2, c.y - r * 0.2);
            let bulb = Pos2::new(c.x + r * 0.65, c.y - r * 0.65);
            painter.line_segment([tip, collar], stroke);
            painter.line_segment(
                [collar + Vec2::new(-r * 0.25, -r * 0.25), collar + Vec2::new(r * 0.25, r * 0.25)],
                Stroke::new(1.8_f32, color),
            );
            painter.line_segment([collar, bulb], Stroke::new(3.2_f32, color));
            painter.circle_filled(tip, 1.8_f32, Color32::from_rgb(6, 182, 212));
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
            // Frame around crisp 'T' & text scan lines
            let scan_r = Rect::from_center_size(c, Vec2::new(r * 1.75, r * 1.65));
            painter.rect_stroke(scan_r, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.line_segment(
                [Pos2::new(c.x - r * 0.48, c.y - r * 0.25), Pos2::new(c.x + r * 0.48, c.y - r * 0.25)],
                Stroke::new(1.4_f32, Color32::from_rgb(6, 182, 212)),
            );
            painter.line_segment(
                [Pos2::new(c.x - r * 0.48, c.y + r * 0.22), Pos2::new(c.x + r * 0.25, c.y + r * 0.22)],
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
        SidebarIcon::RecordAudio => {
            // Microphone capsule + U cradle + base stand
            let cap = Rect::from_center_size(c - Vec2::new(0.0, r * 0.22), Vec2::new(r * 0.72, r * 1.05));
            painter.rect_stroke(cap, CornerRadius::same(4), stroke, StrokeKind::Inside);
            let cradle = vec![
                Pos2::new(c.x - r * 0.62, c.y - r * 0.1),
                Pos2::new(c.x - r * 0.45, c.y + r * 0.42),
                Pos2::new(c.x + r * 0.45, c.y + r * 0.42),
                Pos2::new(c.x + r * 0.62, c.y - r * 0.1),
            ];
            painter.add(egui::Shape::line(cradle, stroke));
            painter.line_segment([Pos2::new(c.x, c.y + r * 0.42), Pos2::new(c.x, c.y + r * 0.78)], stroke);
            painter.line_segment([Pos2::new(c.x - r * 0.38, c.y + r * 0.78), Pos2::new(c.x + r * 0.38, c.y + r * 0.78)], stroke);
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
        SidebarIcon::AudioHistory => {
            // 4 balanced equalizer waveform bars
            let heights = [0.45_f32, 0.95, 0.65, 0.8];
            for (i, h) in heights.iter().enumerate() {
                let x = c.x + (i as f32 - 1.5) * (r * 0.44);
                painter.line_segment(
                    [Pos2::new(x, c.y - r * h * 0.72), Pos2::new(x, c.y + r * h * 0.72)],
                    Stroke::new(2.0_f32, color),
                );
            }
        }
        SidebarIcon::ImageEditor => {
            // Diagonal stylus nib
            painter.line_segment(
                [Pos2::new(c.x - r * 0.7, c.y + r * 0.7), Pos2::new(c.x + r * 0.65, c.y - r * 0.65)],
                Stroke::new(2.2_f32, color),
            );
            painter.circle_filled(Pos2::new(c.x - r * 0.72, c.y + r * 0.72), 1.8_f32, Color32::from_rgb(242, 100, 25));
        }
        SidebarIcon::Tools => {
            // Two crisp horizontal utility sliders (distinct from Settings gear)
            for (y_off, knob_x) in [(-r * 0.38, r * 0.25), (r * 0.38, -r * 0.28)] {
                painter.line_segment(
                    [Pos2::new(c.x - r * 0.85, c.y + y_off), Pos2::new(c.x + r * 0.85, c.y + y_off)],
                    stroke,
                );
                painter.circle_filled(Pos2::new(c.x + knob_x, c.y + y_off), 2.3_f32, color);
            }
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
            use std::f32::consts::{FRAC_PI_4, PI, TAU};

            // The two circles meet at the crescent's tips. Fill the strip between their arcs.
            let radius = r * 0.90;
            let direction = -FRAC_PI_4;
            let tip_angle = 1.16_f32;
            let cutout = c + Vec2::angled(direction) * (2.0 * radius * tip_angle.cos());
            let mut moon = egui::Mesh::default();
            let mut outline = Vec::with_capacity(34);
            for segment in 0..=16 {
                let t = segment as f32 / 16.0;
                let outer_angle = direction + tip_angle + t * (TAU - 2.0 * tip_angle);
                let inner_angle = direction + PI - tip_angle + t * (2.0 * tip_angle);
                let outer = c + Vec2::angled(outer_angle) * radius;
                let inner = cutout + Vec2::angled(inner_angle) * radius;
                moon.colored_vertex(outer, color);
                moon.colored_vertex(inner, color);
                outline.push(outer);
                if segment > 0 {
                    let vertex = 2 * segment;
                    moon.add_triangle(vertex - 2, vertex - 1, vertex);
                    moon.add_triangle(vertex - 1, vertex + 1, vertex);
                }
            }
            outline.extend((1..16).rev().map(|segment| moon.vertices[2 * segment + 1].pos));
            painter.add(egui::Shape::mesh(moon));
            painter.add(egui::Shape::closed_line(outline, Stroke::new(0.8_f32, color)));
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
        SidebarIcon::CanvasOps => {
            // Crisp canvas rectangle with bottom-right corner expand brackets & axis ticks
            let frame = Rect::from_center_size(c, Vec2::new(r * 1.55, r * 1.3));
            painter.rect_stroke(frame, CornerRadius::same(2), stroke, StrokeKind::Inside);
            // Inner diagonal resize arrow indicating canvas transform (rotate/resize/frame)
            let p1 = Pos2::new(c.x - r * 0.42, c.y + r * 0.32);
            let p2 = Pos2::new(c.x + r * 0.42, c.y - r * 0.32);
            painter.line_segment([p1, p2], stroke);
            painter.add(egui::Shape::convex_polygon(
                vec![p2, p2 + Vec2::new(-3.2, 0.2), p2 + Vec2::new(-0.2, 3.2)],
                color,
                Stroke::NONE,
            ));
            painter.add(egui::Shape::convex_polygon(
                vec![p1, p1 + Vec2::new(3.2, -0.2), p1 + Vec2::new(0.2, -3.2)],
                color,
                Stroke::NONE,
            ));
        }
        SidebarIcon::StarFilled | SidebarIcon::StarOutline => {
            let mut star = Vec::with_capacity(11);
            for i in 0..=10 {
                let rad = if i % 2 == 0 { r * 0.92 } else { r * 0.42 };
                let a = -std::f32::consts::FRAC_PI_2 + (i as f32) * (std::f32::consts::TAU / 10.0);
                star.push(Pos2::new(c.x + rad * a.cos(), c.y + rad * a.sin()));
            }
            if icon == SidebarIcon::StarFilled {
                star.pop();
                painter.add(egui::Shape::convex_polygon(
                    vec![star[0], star[2], star[4], star[6], star[8]],
                    color,
                    Stroke::NONE,
                ));
                painter.add(egui::Shape::closed_line(star, Stroke::new(1.3_f32, color)));
            } else {
                painter.add(egui::Shape::line(star, Stroke::new(1.3_f32, color)));
            }
        }
        SidebarIcon::DragOut => {
            // Rounded square tray + crisp top-right export arrow
            let tray = vec![
                Pos2::new(c.x, c.y - r * 0.72),
                Pos2::new(c.x - r * 0.72, c.y - r * 0.72),
                Pos2::new(c.x - r * 0.72, c.y + r * 0.72),
                Pos2::new(c.x + r * 0.72, c.y + r * 0.72),
                Pos2::new(c.x + r * 0.72, c.y),
            ];
            painter.add(egui::Shape::line(tray, stroke));
            let tip = Pos2::new(c.x + r * 0.78, c.y - r * 0.78);
            painter.line_segment([c + Vec2::new(-r * 0.15, r * 0.15), tip], Stroke::new(1.7_f32, color));
            painter.line_segment([tip, tip - Vec2::new(r * 0.48, 0.0)], stroke);
            painter.line_segment([tip, tip + Vec2::new(0.0, r * 0.48)], stroke);
        }
        SidebarIcon::ChevronDown => {
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(c.x - r * 0.52, c.y - r * 0.2),
                    Pos2::new(c.x, c.y + r * 0.34),
                    Pos2::new(c.x + r * 0.52, c.y - r * 0.2),
                ],
                stroke,
            ));
        }
        SidebarIcon::ChevronUp => {
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(c.x - r * 0.52, c.y + r * 0.24),
                    Pos2::new(c.x, c.y - r * 0.3),
                    Pos2::new(c.x + r * 0.52, c.y + r * 0.24),
                ],
                stroke,
            ));
        }
        SidebarIcon::ChevronLeft => {
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(c.x + r * 0.24, c.y - r * 0.52),
                    Pos2::new(c.x - r * 0.3, c.y),
                    Pos2::new(c.x + r * 0.24, c.y + r * 0.52),
                ],
                stroke,
            ));
        }
        SidebarIcon::ChevronRight => {
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(c.x - r * 0.24, c.y - r * 0.52),
                    Pos2::new(c.x + r * 0.3, c.y),
                    Pos2::new(c.x - r * 0.24, c.y + r * 0.52),
                ],
                stroke,
            ));
        }
    }
}

/// Paints the dedicated 16x16 vector glyph for a named theme preset.
///
/// `color` is the theme's primary text tint and `accent` its accent tint, so each glyph
/// reads correctly on both dark and light theme cards.
pub fn paint_theme_icon(
    painter: &Painter,
    rect: Rect,
    icon: ThemeIcon,
    color: Color32,
    accent: Color32,
) {
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_3, PI, TAU};

    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.42;
    let stroke = Stroke::new(1.4_f32, color);
    let accent_stroke = Stroke::new(1.4_f32, accent);

    match icon {
        ThemeIcon::Graphite => {
            // Faceted graphite crystal / pencil-tip hexagon with inner facets.
            let mut hex = Vec::with_capacity(6);
            for i in 0..6 {
                let a = (i as f32) * (TAU / 6.0) - FRAC_PI_2;
                hex.push(Pos2::new(c.x + r * 0.92 * a.cos(), c.y + r * 0.92 * a.sin()));
            }
            painter.add(egui::Shape::closed_line(hex.clone(), stroke));
            for i in [1usize, 3, 5] {
                painter.line_segment([c, hex[i]], Stroke::new(1.0_f32, color));
            }
            painter.add(egui::Shape::convex_polygon(
                vec![c, hex[0], hex[1]],
                accent,
                Stroke::NONE,
            ));
            painter.circle_filled(c, 1.3_f32, accent);
        }
        ThemeIcon::Abyss => {
            // Concentric depth rings descending into ocean waves.
            for (i, frac) in [0.92_f32, 0.62, 0.32].iter().enumerate() {
                let radius = r * frac;
                let mut pts = Vec::with_capacity(25);
                for s in 0..=24 {
                    let a = PI + (s as f32 / 24.0) * PI;
                    pts.push(Pos2::new(c.x + radius * a.cos(), c.y + r * 0.12 + radius * a.sin()));
                }
                let s = if i == 0 { stroke } else { accent_stroke };
                painter.add(egui::Shape::line(pts, s));
            }
            let mut wave = Vec::with_capacity(13);
            for s in 0..=12 {
                let t = s as f32 / 12.0;
                let x = c.x - r * 0.95 + t * r * 1.9;
                let y = c.y + r * 0.68 + (t * TAU * 1.5).sin() * r * 0.12;
                wave.push(Pos2::new(x, y));
            }
            painter.add(egui::Shape::line(wave, accent_stroke));
        }
        ThemeIcon::Ember => {
            // Flame silhouette with a bright inner tongue.
            let tip = Pos2::new(c.x + r * 0.08, c.y - r * 0.95);
            let mut outline = Vec::with_capacity(28);
            outline.push(tip);
            // Right flank curving down to the rounded base.
            for s in 1..=12 {
                let t = s as f32 / 12.0;
                let a = -FRAC_PI_2 + t * PI * 0.95;
                outline.push(Pos2::new(
                    c.x + r * 0.1 + r * 0.62 * a.cos().max(-0.25) + t * r * 0.12,
                    c.y + r * 0.34 + r * 0.58 * a.sin() + (1.0 - t) * r * 0.22,
                ));
            }
            for s in 1..=10 {
                let t = s as f32 / 10.0;
                let a = FRAC_PI_2 + t * PI * 0.85;
                outline.push(Pos2::new(
                    c.x - r * 0.18 + r * 0.52 * a.cos(),
                    c.y + r * 0.3 + r * 0.56 * a.sin(),
                ));
            }
            painter.add(egui::Shape::closed_line(outline, stroke));
            let inner = vec![
                Pos2::new(c.x + r * 0.06, c.y - r * 0.22),
                Pos2::new(c.x + r * 0.32, c.y + r * 0.34),
                Pos2::new(c.x + r * 0.06, c.y + r * 0.72),
                Pos2::new(c.x - r * 0.24, c.y + r * 0.34),
            ];
            painter.add(egui::Shape::convex_polygon(inner, accent, Stroke::NONE));
        }
        ThemeIcon::Void => {
            // Eclipse / black-hole ring with a glowing accretion arc.
            painter.circle_stroke(c, r * 0.72, Stroke::new(1.7_f32, accent));
            painter.circle_stroke(c, r * 0.4, Stroke::new(1.2_f32, color));
            let mut glow = Vec::with_capacity(9);
            for s in 0..=8 {
                let a = -PI * 0.75 + (s as f32 / 8.0) * PI * 0.62;
                glow.push(Pos2::new(c.x + r * 1.02 * a.cos(), c.y + r * 1.02 * a.sin()));
            }
            painter.add(egui::Shape::line(glow, Stroke::new(1.8_f32, accent)));
            painter.circle_filled(c, r * 0.14, accent);
        }
        ThemeIcon::Fjord => {
            // Two mountain peaks above a frost water line.
            let peaks = vec![
                Pos2::new(c.x - r * 0.98, c.y + r * 0.28),
                Pos2::new(c.x - r * 0.34, c.y - r * 0.62),
                Pos2::new(c.x + r * 0.02, c.y - r * 0.06),
                Pos2::new(c.x + r * 0.34, c.y - r * 0.46),
                Pos2::new(c.x + r * 0.98, c.y + r * 0.28),
            ];
            painter.add(egui::Shape::line(peaks, stroke));
            // Snow cap on the taller peak.
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(c.x - r * 0.52, c.y - r * 0.36),
                    Pos2::new(c.x - r * 0.34, c.y - r * 0.42),
                    Pos2::new(c.x - r * 0.2, c.y - r * 0.32),
                ],
                accent_stroke,
            ));
            for (idx, y) in [0.56_f32, 0.8].iter().enumerate() {
                let mut wave = Vec::with_capacity(9);
                for s in 0..=8 {
                    let t = s as f32 / 8.0;
                    wave.push(Pos2::new(
                        c.x - r * 0.95 + t * r * 1.9,
                        c.y + r * y + if idx == 0 { (t * TAU).sin() * r * 0.07 } else { 0.0 },
                    ));
                }
                painter.add(egui::Shape::line(wave, accent_stroke));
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
                // Rotate -40 degrees so the leaf points up-right.
                let rot = -0.7_f32;
                leaf.push(Pos2::new(
                    c.x + x * rot.cos() - y * rot.sin(),
                    c.y + x * rot.sin() + y * rot.cos(),
                ));
            }
            painter.add(egui::Shape::closed_line(leaf, stroke));
            let base = Pos2::new(c.x - r * 0.55, c.y + r * 0.58);
            let tip = Pos2::new(c.x + r * 0.62, c.y - r * 0.6);
            painter.line_segment([base, tip], accent_stroke);
            painter.line_segment(
                [Pos2::new(c.x - r * 0.2, c.y + r * 0.22), Pos2::new(c.x + r * 0.14, c.y + r * 0.02)],
                Stroke::new(1.1_f32, color),
            );
            painter.line_segment(
                [Pos2::new(c.x + r * 0.08, c.y - r * 0.08), Pos2::new(c.x + r * 0.24, c.y - r * 0.34)],
                Stroke::new(1.1_f32, color),
            );
        }
        ThemeIcon::Paper => {
            // Sheet of paper with a folded top-right corner and text lines.
            let fold = r * 0.34;
            let left = c.x - r * 0.66;
            let right = c.x + r * 0.66;
            let top = c.y - r * 0.84;
            let bottom = c.y + r * 0.84;
            let outline = vec![
                Pos2::new(left, top),
                Pos2::new(right - fold, top),
                Pos2::new(right, top + fold),
                Pos2::new(right, bottom),
                Pos2::new(left, bottom),
                Pos2::new(left, top),
            ];
            painter.add(egui::Shape::line(outline, stroke));
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(right - fold, top),
                    Pos2::new(right - fold, top + fold),
                    Pos2::new(right, top + fold),
                ],
                accent_stroke,
            ));
            for (idx, frac) in [0.34_f32, 0.56, 0.78].iter().enumerate() {
                let y = top + (bottom - top) * frac;
                let x2 = if idx == 2 { right - r * 0.5 } else { right - r * 0.26 };
                painter.line_segment(
                    [Pos2::new(left + r * 0.26, y), Pos2::new(x2, y)],
                    Stroke::new(1.1_f32, if idx == 0 { accent } else { color }),
                );
            }
        }
        ThemeIcon::Snow => {
            // Six-spoke snowflake with branch ticks.
            for i in 0..6 {
                let a = (i as f32) * (TAU / 6.0) + FRAC_PI_2;
                let dir = Vec2::new(a.cos(), a.sin());
                let outer = c + dir * (r * 0.95);
                painter.line_segment([c, outer], stroke);
                for frac in [0.52_f32, 0.76] {
                    let branch_base = c + dir * (r * 0.95 * frac);
                    for sign in [-1.0_f32, 1.0_f32] {
                        let ba = a + sign * FRAC_PI_3;
                        let tip = branch_base + Vec2::new(ba.cos(), ba.sin()) * (r * 0.26);
                        painter.line_segment([branch_base, tip], accent_stroke);
                    }
                }
            }
            painter.circle_filled(c, 1.4_f32, accent);
        }
    }
}

/// Paints a tiny sun or crescent-moon micro-badge (dark/light cue) at `center`.
pub fn paint_theme_mode_badge(painter: &Painter, center: Pos2, radius: f32, is_dark: bool, color: Color32, bg: Color32) {
    use std::f32::consts::TAU;
    painter.circle_filled(center, radius + 1.2_f32, bg);
    if is_dark {
        // Crescent moon.
        let r = radius * 0.86;
        painter.circle_filled(center, r, color);
        painter.circle_filled(center + Vec2::new(r * 0.52, -r * 0.34), r * 0.82, bg);
    } else {
        // Small sun.
        let r = radius * 0.42;
        painter.circle_filled(center, r, color);
        for i in 0..8 {
            let a = (i as f32) * (TAU / 8.0);
            let dir = Vec2::new(a.cos(), a.sin());
            painter.line_segment(
                [center + dir * (radius * 0.68), center + dir * radius],
                Stroke::new(0.9_f32, color),
            );
        }
    }
}

/// Renders a crisp bordered icon-only square button with balanced padding and hover accent.
pub fn icon_square_button(
    ui: &mut Ui,
    palette: &AppPalette,
    icon: SidebarIcon,
    size: Vec2,
    sense: Sense,
    active: bool,
    fg_override: Option<Color32>,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let hovered = resp.hovered();
    let fill = if active {
        palette.accent
    } else if hovered {
        palette.hover_bg
    } else {
        palette.card_bg
    };
    let border = if active || hovered {
        palette.accent
    } else {
        palette.card_border
    };
    let fg = fg_override.unwrap_or(if active {
        Color32::WHITE
    } else {
        palette.text_primary
    });
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(4), fill);
    painter.rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.0_f32, border), StrokeKind::Inside);
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat((size.x.min(size.y) - 6.0).max(12.0)));
    paint_sidebar_icon(painter, icon_rect, icon, fg);
    resp
}

/// Renders a compact bordered `[icon] label [chevron]` button at uniform toolbar height.
pub fn icon_text_chevron_button(
    ui: &mut Ui,
    palette: &AppPalette,
    left_icon: SidebarIcon,
    text: &str,
    right_chevron: Option<SidebarIcon>,
    active: bool,
    height: f32,
    corner_radius: u8,
) -> egui::Response {
    let fg = if active {
        Color32::WHITE
    } else {
        palette.text_primary
    };
    let galley = ui.painter().layout_no_wrap(
        text.to_string(),
        FontId::proportional(13.0),
        fg,
    );
    let chev_w = if right_chevron.is_some() { 14.0 } else { 0.0 };
    let total_w = 8.0 + 15.0 + 6.0 + galley.size().x + if right_chevron.is_some() { 4.0 + chev_w } else { 0.0 } + 8.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, height), Sense::click());
    let hovered = resp.hovered();
    let fill = if active {
        palette.accent
    } else if hovered {
        palette.hover_bg
    } else {
        palette.card_header_bg
    };
    let border = if active || hovered {
        palette.accent
    } else {
        palette.card_border
    };
    let cr = CornerRadius::same(corner_radius);
    let painter = ui.painter();
    painter.rect_filled(rect, cr, fill);
    painter.rect_stroke(rect, cr, Stroke::new(1.0_f32, border), StrokeKind::Inside);

    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.min.x + 8.0, rect.center().y - 7.5),
        Vec2::splat(15.0),
    );
    paint_sidebar_icon(painter, icon_rect, left_icon, fg);
    let text_pos = Pos2::new(icon_rect.max.x + 6.0, rect.center().y - galley.size().y * 0.5);
    painter.galley(text_pos, galley, fg);
    if let Some(chev) = right_chevron {
        let chev_rect = Rect::from_min_size(
            Pos2::new(rect.max.x - 8.0 - 12.0, rect.center().y - 6.0),
            Vec2::splat(12.0),
        );
        paint_sidebar_icon(painter, chev_rect, chev, fg);
    }
    resp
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
        AnnotationTool::CurvedArrow => {
            let pts = vec![
                Pos2::new(c.x - r * 0.75, c.y + r * 0.65),
                Pos2::new(c.x - r * 0.2, c.y - r * 0.55),
                Pos2::new(c.x + r * 0.7, c.y - r * 0.45),
            ];
            painter.add(egui::Shape::line(pts, Stroke::new(2.0_f32, color)));
            let tip = Pos2::new(c.x + r * 0.75, c.y - r * 0.42);
            painter.circle_filled(tip, 2.4, color);
        }
        AnnotationTool::Sticker => {
            let mut pts = Vec::with_capacity(10);
            for i in 0..10 {
                let ang = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::PI / 5.0;
                let rad = if i % 2 == 0 { r * 0.85 } else { r * 0.4 };
                pts.push(Pos2::new(c.x + ang.cos() * rad, c.y + ang.sin() * rad));
            }
            painter.add(egui::Shape::closed_line(pts, stroke));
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
            // Smooth water droplet / frosted privacy blur shape
            let top = Pos2::new(c.x, c.y - r * 0.85);
            let left = Pos2::new(c.x - r * 0.62, c.y + r * 0.18);
            let bot = Pos2::new(c.x, c.y + r * 0.78);
            let right = Pos2::new(c.x + r * 0.62, c.y + r * 0.18);
            painter.add(egui::Shape::convex_polygon(
                vec![top, right, bot, left],
                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 85),
                stroke,
            ));
            painter.circle_filled(c + Vec2::new(0.0, r * 0.15), r * 0.34, color);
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
        AnnotationTool::Spotlight => {
            // Dimmed outer frame + bright spotlight focus beam circle
            let outer = Rect::from_center_size(c, Vec2::new(r * 1.75, r * 1.35));
            painter.rect_filled(
                outer,
                CornerRadius::same(2),
                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 55),
            );
            painter.rect_stroke(outer, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.circle_stroke(c, r * 0.44, Stroke::new(1.8_f32, color));
        }
        AnnotationTool::Magnifier => {
            let lens_c = c + Vec2::new(-r * 0.18, -r * 0.18);
            painter.circle_stroke(lens_c, r * 0.56, stroke);
            painter.line_segment(
                [lens_c + Vec2::new(r * 0.38, r * 0.38), c + Vec2::new(r * 0.78, r * 0.78)],
                Stroke::new(2.2_f32, color),
            );
        }
        AnnotationTool::SmartEraser => {
            // Tilted two-tone eraser block + baseline sweep
            let body = Rect::from_center_size(c - Vec2::new(0.0, r * 0.12), Vec2::new(r * 1.35, r * 0.85));
            painter.rect_filled(
                Rect::from_min_max(body.min, Pos2::new(c.x - r * 0.08, body.max.y)),
                CornerRadius::same(2),
                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 120),
            );
            painter.rect_stroke(body, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.line_segment(
                [Pos2::new(c.x - r * 0.75, c.y + r * 0.65), Pos2::new(c.x + r * 0.75, c.y + r * 0.65)],
                Stroke::new(1.5_f32, Color32::from_rgb(6, 182, 212)),
            );
        }
        AnnotationTool::CutOut => {
            // Torn slice gap across a page (top half + zig-zag + bottom half)
            painter.line_segment(
                [Pos2::new(c.x - r * 0.8, c.y - r * 0.5), Pos2::new(c.x + r * 0.8, c.y - r * 0.5)],
                stroke,
            );
            let zig = vec![
                Pos2::new(c.x - r * 0.8, c.y - r * 0.05),
                Pos2::new(c.x - r * 0.35, c.y + r * 0.2),
                Pos2::new(c.x + r * 0.15, c.y - r * 0.2),
                Pos2::new(c.x + r * 0.8, c.y + r * 0.1),
            ];
            painter.add(egui::Shape::line(zig, Stroke::new(1.4_f32, Color32::from_rgb(242, 100, 25))));
            painter.line_segment(
                [Pos2::new(c.x - r * 0.8, c.y + r * 0.55), Pos2::new(c.x + r * 0.8, c.y + r * 0.55)],
                stroke,
            );
        }
        AnnotationTool::ImageOverlay => {
            let frame = Rect::from_center_size(c, Vec2::new(r * 1.7, r * 1.3));
            painter.rect_stroke(frame, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.circle_filled(Pos2::new(frame.min.x + r * 0.45, frame.min.y + r * 0.4), r * 0.16, color);
            let mountain = vec![
                Pos2::new(frame.min.x + r * 0.2, frame.max.y - r * 0.15),
                Pos2::new(c.x, c.y),
                Pos2::new(frame.max.x - r * 0.2, frame.max.y - r * 0.15),
            ];
            painter.add(egui::Shape::convex_polygon(mountain, color, Stroke::NONE));
        }
    }
}
