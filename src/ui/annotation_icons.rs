//! RustyShare-original vector icons for the annotation toolbars of the capture overlay and the image editor.

use crate::editor::{AnnotationTool, CutoutStyle, StepStyle, StickerKind};
use crate::ui::icons::{
    paint_circle_filled, paint_circle_stroke, paint_line, paint_polygon_filled, paint_polyline,
    paint_rect_filled_center, paint_rect_stroke_center,
};
use crate::ui::theme::{mix, rgb_u8, AppPalette};
use crate::ui::widgets::text_tooltip;
use gpui::{
    canvas, div, point, prelude::*, px, Bounds, Div, IntoElement, Pixels, Point, Rgba, SharedString,
    Stateful, Window,
};

/// Side length of the square grid the icons are drawn on.
const GRID_SIZE: f32 = 24.0;

/// Everything the annotation toolbar shows as an icon instead of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotationIcon {
    Tool(AnnotationTool),
    LassoShape,
    PolygonShape,
    Undo,
    Redo,
    Delete,
    ClearAll,
    StrokeWidth,
    Fill,
    Opacity,
    Shadow,
    Bold,
    Italic,
    Sticker(StickerKind),
    Step(StepStyle),
    Cutout(CutoutStyle),
    Save,
    SaveAs,
    Copy,
    AddToHistory,
    RotateClockwise,
    RotateCounterclockwise,
    FlipHorizontal,
    FlipVertical,
    AutoCrop,
    ZoomOut,
    ZoomIn,
    ZoomFit,
}

/// Renders `icon` inside a square element of `size_px`.
pub fn annotation_icon(icon: AnnotationIcon, size_px: f32, color: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let mut brush = IconBrush { window, bounds, color };
            brush.paint(icon);
        },
    )
    .size(px(size_px))
    .flex_none()
}

/// Icon-only toolbar button; its name appears as a tooltip.
pub fn icon_chip(
    id: impl Into<SharedString>,
    icon: AnnotationIcon,
    tooltip: &'static str,
    active: bool,
    enabled: bool,
    palette: &AppPalette,
) -> Stateful<Div> {
    let fill = if active { palette.accent } else { palette.card_bg };
    let hover = if active { palette.accent_hover() } else { palette.hover_bg };
    let border = if active { palette.accent } else { palette.card_border };
    let icon_color = if active {
        rgb_u8(255, 255, 255)
    } else if enabled {
        palette.text_primary
    } else {
        mix(palette.card_bg, palette.text_secondary, 0.5)
    };
    let hover_border = palette.accent;
    div()
        .id(id.into())
        .flex()
        .items_center()
        .justify_center()
        .w(px(32.0))
        .h(px(28.0))
        .flex_none()
        .rounded(px(6.0))
        .bg(fill)
        .border_1()
        .border_color(border)
        .cursor_pointer()
        .hover(move |style| style.bg(hover).border_color(hover_border))
        .tooltip(text_tooltip(palette, tooltip))
        .child(annotation_icon(icon, 18.0, icon_color))
}

/// Icon standing in for a text label in front of a stepper.
pub fn icon_label(
    id: &'static str,
    icon: AnnotationIcon,
    tooltip: &'static str,
    palette: &AppPalette,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .tooltip(text_tooltip(palette, tooltip))
        .child(annotation_icon(icon, 16.0, palette.text_secondary))
}

/// Draws strokes and fills given in grid units into the icon's bounds.
struct IconBrush<'a> {
    window: &'a mut Window,
    bounds: Bounds<Pixels>,
    color: Rgba,
}

impl IconBrush<'_> {
    fn scale(&self) -> f32 {
        self.bounds.size.width.as_f32() / GRID_SIZE
    }

    fn position(&self, (grid_x, grid_y): (f32, f32)) -> Point<Pixels> {
        let scale = self.scale();
        point(
            self.bounds.left() + px(grid_x * scale),
            self.bounds.top() + px(grid_y * scale),
        )
    }

    fn stroke_width(&self) -> f32 {
        (2.0 * self.scale()).max(1.2)
    }

    fn faded(&self, opacity: f32) -> Rgba {
        Rgba { a: self.color.a * opacity, ..self.color }
    }

    fn line(&mut self, start: (f32, f32), end: (f32, f32)) {
        let (start, end) = (self.position(start), self.position(end));
        let stroke_width = self.stroke_width();
        paint_line(self.window, start, end, stroke_width, self.color);
    }

    fn thick_line(&mut self, start: (f32, f32), end: (f32, f32), grid_width: f32, color: Rgba) {
        let (start, end) = (self.position(start), self.position(end));
        let stroke_width = grid_width * self.scale();
        paint_line(self.window, start, end, stroke_width, color);
    }

    fn polyline(&mut self, grid_points: &[(f32, f32)], closed: bool) {
        let positions: Vec<_> = grid_points.iter().map(|grid_point| self.position(*grid_point)).collect();
        let stroke_width = self.stroke_width();
        paint_polyline(self.window, &positions, closed, stroke_width, self.color);
    }

    fn polygon(&mut self, grid_points: &[(f32, f32)], color: Rgba) {
        let positions: Vec<_> = grid_points.iter().map(|grid_point| self.position(*grid_point)).collect();
        paint_polygon_filled(self.window, &positions, color);
    }

    fn rectangle(&mut self, center: (f32, f32), width: f32, height: f32, corner_radius: f32) {
        let (center, scale) = (self.position(center), self.scale());
        let stroke_width = self.stroke_width();
        paint_rect_stroke_center(
            self.window, center.x.as_f32(), center.y.as_f32(), width * scale, height * scale,
            corner_radius * scale, stroke_width, self.color,
        );
    }

    fn filled_rectangle(&mut self, center: (f32, f32), width: f32, height: f32, corner_radius: f32, color: Rgba) {
        let (center, scale) = (self.position(center), self.scale());
        paint_rect_filled_center(
            self.window, center.x.as_f32(), center.y.as_f32(), width * scale, height * scale,
            corner_radius * scale, color,
        );
    }

    fn circle(&mut self, center: (f32, f32), radius: f32) {
        let (center, scale) = (self.position(center), self.scale());
        let stroke_width = self.stroke_width();
        paint_circle_stroke(
            self.window, center.x.as_f32(), center.y.as_f32(), radius * scale, stroke_width, self.color,
        );
    }

    fn dot(&mut self, center: (f32, f32), radius: f32, color: Rgba) {
        let (center, scale) = (self.position(center), self.scale());
        paint_circle_filled(self.window, center.x.as_f32(), center.y.as_f32(), radius * scale, color);
    }

    /// Strokes an elliptical arc; angles are in degrees, clockwise from the right.
    fn arc(&mut self, center: (f32, f32), radii: (f32, f32), start_degrees: f32, end_degrees: f32) {
        let arc_points = arc_points(center, radii, start_degrees, end_degrees);
        self.polyline(&arc_points, false);
    }

    fn paint(&mut self, icon: AnnotationIcon) {
        let color = self.color;
        match icon {
            AnnotationIcon::Tool(tool) => self.paint_tool(tool),
            AnnotationIcon::LassoShape => {
                self.arc((12.0, 9.5), (8.5, 5.5), 110.0, 440.0);
                self.arc((9.0, 16.5), (2.2, 2.2), 0.0, 360.0);
                self.polyline(&[(9.5, 18.7), (9.0, 20.5), (7.0, 21.5)], false);
            }
            AnnotationIcon::PolygonShape => {
                let corners = [(12.0, 3.5), (20.5, 10.0), (17.0, 20.0), (6.0, 18.5), (3.5, 9.0)];
                self.polyline(&corners, true);
                for corner in corners {
                    self.dot(corner, 2.0, color);
                }
            }
            AnnotationIcon::Undo => {
                self.arc((12.5, 14.0), (6.5, 5.5), 270.0, 450.0);
                self.line((12.5, 8.5), (4.5, 8.5));
                self.polyline(&[(8.5, 4.5), (4.5, 8.5), (8.5, 12.5)], false);
            }
            AnnotationIcon::Redo => {
                self.arc((11.5, 14.0), (6.5, 5.5), 90.0, 270.0);
                self.line((11.5, 8.5), (19.5, 8.5));
                self.polyline(&[(15.5, 4.5), (19.5, 8.5), (15.5, 12.5)], false);
            }
            AnnotationIcon::Delete => {
                self.line((4.0, 6.5), (20.0, 6.5));
                self.polyline(&[(9.0, 6.0), (9.0, 3.5), (15.0, 3.5), (15.0, 6.0)], false);
                self.polyline(&[(6.0, 7.0), (7.0, 20.5), (17.0, 20.5), (18.0, 7.0)], false);
                self.line((10.0, 11.0), (10.0, 16.5));
                self.line((14.0, 11.0), (14.0, 16.5));
            }
            AnnotationIcon::ClearAll => {
                self.line((20.0, 3.5), (13.0, 11.0));
                self.polyline(&[(9.5, 8.5), (15.5, 14.0), (11.5, 20.5), (3.5, 14.5)], true);
                self.line((9.5, 14.0), (7.5, 17.0));
            }
            AnnotationIcon::StrokeWidth => {
                self.thick_line((4.0, 5.0), (20.0, 5.0), 1.5, color);
                self.thick_line((4.0, 11.0), (20.0, 11.0), 3.0, color);
                self.thick_line((4.5, 18.5), (19.5, 18.5), 5.0, color);
            }
            AnnotationIcon::Fill => {
                self.rectangle((12.0, 12.0), 17.0, 15.0, 2.0);
                self.filled_rectangle((12.0, 12.0), 11.0, 9.0, 1.0, color);
            }
            AnnotationIcon::Opacity => {
                self.circle((12.0, 12.0), 8.5);
                let half_disc = arc_points((12.0, 12.0), (7.8, 7.8), 90.0, 270.0);
                self.polygon(&half_disc, color);
            }
            AnnotationIcon::Shadow => {
                let shadow_color = self.faded(0.45);
                self.filled_rectangle((14.5, 14.5), 13.0, 13.0, 2.0, shadow_color);
                self.filled_rectangle((9.5, 9.5), 13.0, 13.0, 2.0, color);
            }
            AnnotationIcon::Bold => {
                let letter = [
                    (7.5, 4.5), (13.0, 4.5), (15.8, 6.0), (15.8, 9.8), (13.0, 11.5), (16.0, 12.8),
                    (17.0, 15.5), (16.0, 18.2), (13.0, 19.5), (7.5, 19.5),
                ];
                for edge in letter.windows(2) {
                    self.thick_line(edge[0], edge[1], 3.2, color);
                }
                self.thick_line((7.5, 4.5), (7.5, 19.5), 3.2, color);
                self.thick_line((7.5, 11.5), (13.0, 11.5), 3.2, color);
            }
            AnnotationIcon::Italic => {
                self.line((10.0, 4.5), (18.0, 4.5));
                self.line((6.0, 19.5), (14.0, 19.5));
                self.line((14.0, 4.5), (10.0, 19.5));
            }
            AnnotationIcon::Sticker(kind) => self.paint_sticker(kind),
            AnnotationIcon::Step(style) => {
                self.circle((12.0, 12.0), 9.0);
                match style {
                    StepStyle::Numbers => self.polyline(&[(9.8, 9.2), (12.5, 7.3), (12.5, 16.7)], false),
                    StepStyle::UpperLetters => {
                        self.polyline(&[(8.5, 16.3), (12.0, 7.2), (15.5, 16.3)], false);
                        self.line((9.8, 13.3), (14.2, 13.3));
                    }
                    StepStyle::LowerLetters => {
                        self.circle((11.4, 12.6), 3.4);
                        self.line((14.9, 9.2), (14.9, 16.0));
                    }
                }
            }
            AnnotationIcon::Cutout(style) => {
                self.line((3.5, 4.0), (20.5, 4.0));
                self.line((3.5, 20.0), (20.5, 20.0));
                match style {
                    CutoutStyle::Dashed => {
                        for dash_start in [3.5, 10.0, 16.5] {
                            self.line((dash_start, 12.0), (dash_start + 4.0, 12.0));
                        }
                    }
                    CutoutStyle::Zigzag => self.polyline(
                        &[(3.5, 14.0), (6.9, 10.0), (10.3, 14.0), (13.7, 10.0), (17.1, 14.0), (20.5, 10.0)],
                        false,
                    ),
                    CutoutStyle::Wave => {
                        let wave: Vec<_> = (0..=34)
                            .map(|step| {
                                let wave_x = 3.5 + step as f32 * 0.5;
                                (wave_x, 12.0 + 2.6 * ((wave_x - 3.5) * std::f32::consts::TAU / 8.5).sin())
                            })
                            .collect();
                        self.polyline(&wave, false);
                    }
                }
            }
            AnnotationIcon::Save => {
                self.polyline(&[(4.0, 4.0), (16.5, 4.0), (20.0, 7.5), (20.0, 20.0), (4.0, 20.0)], true);
                self.polyline(&[(8.0, 4.0), (8.0, 8.5), (15.0, 8.5), (15.0, 4.0)], false);
                self.polyline(&[(7.5, 20.0), (7.5, 13.5), (16.5, 13.5), (16.5, 20.0)], false);
            }
            AnnotationIcon::SaveAs => {
                self.polyline(&[(11.0, 19.5), (3.5, 19.5), (3.5, 4.0), (14.5, 4.0), (18.0, 7.5), (18.0, 9.0)], false);
                self.polyline(&[(7.0, 4.0), (7.0, 8.5), (13.5, 8.5), (13.5, 4.0)], false);
                self.polyline(&[(12.8, 18.0), (18.8, 12.0), (21.3, 14.5), (15.3, 20.5), (12.3, 21.0)], true);
            }
            AnnotationIcon::Copy => {
                self.rectangle((14.5, 14.5), 12.5, 12.5, 2.0);
                self.polyline(&[(5.0, 15.5), (3.5, 14.0), (3.5, 5.0), (5.0, 3.5), (14.0, 3.5), (15.5, 5.0)], false);
            }
            AnnotationIcon::AddToHistory => {
                self.arc((12.0, 12.0), (8.5, 8.5), 85.0, 360.0);
                self.polyline(&[(12.0, 7.0), (12.0, 12.0), (15.5, 13.5)], false);
                self.line((18.5, 15.5), (18.5, 21.5));
                self.line((15.5, 18.5), (21.5, 18.5));
            }
            AnnotationIcon::RotateClockwise => {
                self.arc((12.0, 13.0), (7.5, 7.5), 0.0, 290.0);
                self.polyline(&[(11.3, 2.5), (15.0, 6.2), (10.8, 9.3)], false);
            }
            AnnotationIcon::RotateCounterclockwise => {
                self.arc((12.0, 13.0), (7.5, 7.5), 180.0, -110.0);
                self.polyline(&[(12.7, 2.5), (9.0, 6.2), (13.2, 9.3)], false);
            }
            AnnotationIcon::FlipHorizontal => {
                self.line((12.0, 3.0), (12.0, 21.0));
                self.polygon(&[(9.0, 6.0), (9.0, 18.0), (2.5, 18.0)], color);
                self.polyline(&[(15.0, 6.0), (15.0, 18.0), (21.5, 18.0)], true);
            }
            AnnotationIcon::FlipVertical => {
                self.line((3.0, 12.0), (21.0, 12.0));
                self.polygon(&[(6.0, 9.0), (18.0, 9.0), (18.0, 2.5)], color);
                self.polyline(&[(6.0, 15.0), (18.0, 15.0), (18.0, 21.5)], true);
            }
            AnnotationIcon::AutoCrop => {
                for (sign_x, sign_y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    self.polyline(
                        &[
                            (12.0 + sign_x * 4.5, 12.0 + sign_y * 8.5),
                            (12.0 + sign_x * 8.5, 12.0 + sign_y * 8.5),
                            (12.0 + sign_x * 8.5, 12.0 + sign_y * 4.5),
                        ],
                        false,
                    );
                }
                self.filled_rectangle((12.0, 12.0), 8.0, 8.0, 1.0, color);
            }
            AnnotationIcon::ZoomOut | AnnotationIcon::ZoomIn => {
                self.circle((10.0, 10.0), 6.8);
                self.thick_line((15.2, 15.2), (20.3, 20.3), 3.0, color);
                self.line((7.2, 10.0), (12.8, 10.0));
                if icon == AnnotationIcon::ZoomIn {
                    self.line((10.0, 7.2), (10.0, 12.8));
                }
            }
            AnnotationIcon::ZoomFit => {
                for (sign_x, sign_y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    self.line((12.0 + sign_x * 3.0, 12.0 + sign_y * 3.0), (12.0 + sign_x * 8.5, 12.0 + sign_y * 8.5));
                    self.polyline(
                        &[
                            (12.0 + sign_x * 3.5, 12.0 + sign_y * 8.5),
                            (12.0 + sign_x * 8.5, 12.0 + sign_y * 8.5),
                            (12.0 + sign_x * 8.5, 12.0 + sign_y * 3.5),
                        ],
                        false,
                    );
                }
            }
        }
    }

    fn paint_sticker(&mut self, kind: StickerKind) {
        let color = self.color;
        match kind {
            StickerKind::Check => {
                self.thick_line((4.5, 12.5), (9.8, 18.0), 3.2, color);
                self.thick_line((9.8, 18.0), (19.5, 6.5), 3.2, color);
            }
            StickerKind::Cross => {
                self.thick_line((6.0, 6.0), (18.0, 18.0), 3.2, color);
                self.thick_line((18.0, 6.0), (6.0, 18.0), 3.2, color);
            }
            StickerKind::Star => {
                let star: Vec<_> = (0..10)
                    .map(|corner| {
                        let radius = if corner % 2 == 0 { 9.5 } else { 4.2 };
                        let (sine, cosine) = (corner as f32 * 36.0 - 90.0).to_radians().sin_cos();
                        (12.0 + radius * cosine, 12.5 + radius * sine)
                    })
                    .collect();
                self.polygon(&star, color);
            }
            StickerKind::Warning => {
                self.polyline(&[(12.0, 3.5), (21.5, 20.0), (2.5, 20.0)], true);
                self.line((12.0, 9.5), (12.0, 14.0));
                self.dot((12.0, 17.0), 1.3, color);
            }
            StickerKind::Info => {
                self.circle((12.0, 12.0), 9.0);
                self.dot((12.0, 7.8), 1.4, color);
                self.line((12.0, 11.5), (12.0, 16.8));
            }
            StickerKind::Cursor => self.paint_tool(AnnotationTool::Select),
            StickerKind::Heart => {
                self.polygon(
                    &[
                        (12.0, 20.5), (3.8, 12.5), (2.8, 9.0), (4.0, 5.8), (6.8, 4.2), (9.8, 4.8),
                        (12.0, 7.5), (14.2, 4.8), (17.2, 4.2), (20.0, 5.8), (21.2, 9.0), (20.2, 12.5),
                    ],
                    color,
                );
            }
            StickerKind::Pin => {
                self.arc((12.0, 9.5), (6.5, 6.5), 150.0, 390.0);
                self.polyline(&[(6.4, 12.7), (12.0, 21.0), (17.6, 12.7)], false);
                self.dot((12.0, 9.5), 2.2, color);
            }
        }
    }

    fn paint_tool(&mut self, tool: AnnotationTool) {
        let color = self.color;
        match tool {
            AnnotationTool::Select => {
                self.polygon(&[(5.5, 2.5), (19.0, 13.0), (12.8, 13.6), (9.3, 19.2)], color);
                self.thick_line((12.0, 13.5), (15.2, 20.0), 3.0, color);
            }
            AnnotationTool::Rectangle => self.rectangle((12.0, 12.0), 18.0, 14.0, 1.5),
            AnnotationTool::Ellipse => self.arc((12.0, 12.0), (9.0, 7.0), 0.0, 360.0),
            AnnotationTool::Line => self.line((4.5, 19.5), (19.5, 4.5)),
            AnnotationTool::Arrow => {
                self.line((4.5, 19.5), (18.5, 5.5));
                self.polyline(&[(9.5, 4.5), (19.5, 4.5), (19.5, 14.5)], false);
            }
            AnnotationTool::CurvedArrow => {
                self.arc((18.0, 19.0), (13.5, 11.0), 180.0, 270.0);
                self.polyline(&[(13.5, 3.0), (19.0, 8.0), (13.5, 13.0)], false);
            }
            AnnotationTool::Freehand => {
                self.polyline(&[(4.0, 20.0), (5.5, 14.5), (16.0, 4.0), (20.0, 8.0), (9.5, 18.5)], true);
                self.line((13.2, 6.8), (17.2, 10.8));
            }
            AnnotationTool::Highlighter => {
                let marker_color = self.faded(0.5);
                self.polyline(&[(8.5, 11.0), (15.5, 3.5), (20.5, 8.5), (13.0, 15.5)], true);
                self.polygon(&[(8.5, 11.0), (13.0, 15.5), (9.5, 17.0), (6.0, 17.0)], color);
                self.thick_line((4.5, 20.7), (19.5, 20.7), 3.4, marker_color);
            }
            AnnotationTool::Text => {
                self.polyline(&[(5.0, 7.5), (5.0, 4.5), (19.0, 4.5), (19.0, 7.5)], false);
                self.line((12.0, 4.5), (12.0, 19.5));
                self.line((9.0, 19.5), (15.0, 19.5));
            }
            AnnotationTool::SpeechBalloon => {
                self.polyline(
                    &[
                        (5.0, 3.5), (19.0, 3.5), (21.0, 5.5), (21.0, 14.0), (19.0, 16.0),
                        (12.0, 16.0), (7.0, 21.0), (7.0, 16.0), (5.0, 16.0), (3.0, 14.0), (3.0, 5.5),
                    ],
                    true,
                );
                self.line((7.5, 8.0), (16.5, 8.0));
                self.line((7.5, 11.8), (13.5, 11.8));
            }
            AnnotationTool::StepBadge => {
                self.circle((12.0, 12.0), 9.0);
                self.polyline(&[(9.8, 9.2), (12.5, 7.3), (12.5, 16.7)], false);
            }
            AnnotationTool::Sticker => {
                self.circle((12.0, 12.0), 9.0);
                self.dot((8.7, 9.5), 1.4, color);
                self.dot((15.3, 9.5), 1.4, color);
                self.arc((12.0, 12.5), (4.6, 4.2), 20.0, 160.0);
            }
            AnnotationTool::Blur => {
                self.polyline(
                    &[
                        (12.0, 2.8), (16.2, 8.2), (18.4, 12.6), (18.4, 15.8), (16.2, 19.6), (12.0, 21.2),
                        (7.8, 19.6), (5.6, 15.8), (5.6, 12.6), (7.8, 8.2),
                    ],
                    true,
                );
                self.arc((12.0, 14.8), (3.2, 3.2), 90.0, 180.0);
            }
            AnnotationTool::Pixelate => {
                for (row, column) in (0..4).flat_map(|row| (0..4).map(move |column| (row, column))) {
                    let opacity = if (row + column) % 2 == 0 { 1.0 } else { 0.3 };
                    let tile_color = self.faded(opacity);
                    let tile_center = (4.5 + 5.0 * column as f32, 4.5 + 5.0 * row as f32);
                    self.filled_rectangle(tile_center, 5.0, 5.0, 0.0, tile_color);
                }
            }
            AnnotationTool::Spotlight => {
                self.circle((12.0, 12.0), 4.2);
                for ray in 0..8 {
                    let (sine, cosine) = (ray as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                    self.line(
                        (12.0 + cosine * 7.4, 12.0 + sine * 7.4),
                        (12.0 + cosine * 10.0, 12.0 + sine * 10.0),
                    );
                }
            }
            AnnotationTool::Magnifier => {
                self.circle((10.0, 10.0), 6.8);
                self.thick_line((15.2, 15.2), (20.3, 20.3), 3.0, color);
                self.line((10.0, 7.2), (10.0, 12.8));
                self.line((7.2, 10.0), (12.8, 10.0));
            }
            AnnotationTool::SmartEraser => {
                self.polyline(&[(3.5, 14.5), (13.5, 4.5), (20.0, 11.0), (11.5, 19.5), (8.5, 19.5)], true);
                self.polygon(&[(3.5, 14.5), (8.0, 10.0), (14.5, 16.5), (11.5, 19.5), (8.5, 19.5)], color);
                self.line((12.0, 20.0), (20.5, 20.0));
            }
            AnnotationTool::CutOut => {
                self.circle((6.5, 6.5), 3.0);
                self.circle((6.5, 17.5), 3.0);
                self.line((9.0, 8.3), (20.0, 17.5));
                self.line((9.0, 15.7), (20.0, 6.5));
            }
            AnnotationTool::ImageOverlay => {
                self.rectangle((12.0, 12.0), 18.0, 15.0, 1.5);
                self.dot((8.2, 9.0), 1.7, color);
                self.polyline(&[(4.5, 17.5), (10.0, 12.5), (13.0, 15.5), (16.0, 11.5), (20.0, 16.0)], false);
            }
            AnnotationTool::Crop => {
                self.polyline(&[(6.5, 2.5), (6.5, 17.5), (21.5, 17.5)], false);
                self.polyline(&[(2.5, 6.5), (17.5, 6.5), (17.5, 21.5)], false);
            }
        }
    }
}

fn arc_points(center: (f32, f32), radii: (f32, f32), start_degrees: f32, end_degrees: f32) -> Vec<(f32, f32)> {
    const SEGMENTS: usize = 28;
    (0..=SEGMENTS)
        .map(|segment| {
            let progress = segment as f32 / SEGMENTS as f32;
            let angle = (start_degrees + (end_degrees - start_degrees) * progress).to_radians();
            (center.0 + radii.0 * angle.cos(), center.1 + radii.1 * angle.sin())
        })
        .collect()
}
