//! RustyShare-original vector icons for the annotation toolbar of the capture overlay.

use crate::editor::AnnotationTool;
use crate::ui::icons::{
    paint_circle_filled, paint_circle_stroke, paint_line, paint_polygon_filled, paint_polyline,
    paint_rect_filled_center, paint_rect_stroke_center,
};
use gpui::{canvas, point, prelude::*, px, Bounds, IntoElement, Pixels, Point, Rgba, Window};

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
