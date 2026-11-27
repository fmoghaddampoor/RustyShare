use crate::capture::CaptureRect;
use crate::editor::rasterizer::rasterize_annotations;
use image::RgbaImage;
use serde::{Deserialize, Serialize};

/// Available ShareX-style annotation tools in the editor toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotationTool {
    Select,
    Rectangle,
    Ellipse,
    Line,
    Arrow,
    Freehand,
    Highlighter,
    Text,
    SpeechBalloon,
    StepBadge,
    Blur,
    Pixelate,
    Crop,
}

impl AnnotationTool {
    /// Short tooltip / button label.
    pub fn label(self) -> &'static str {
        match self {
            AnnotationTool::Select => "Select / Move",
            AnnotationTool::Rectangle => "Rectangle",
            AnnotationTool::Ellipse => "Ellipse",
            AnnotationTool::Line => "Line",
            AnnotationTool::Arrow => "Arrow",
            AnnotationTool::Freehand => "Freehand Pen",
            AnnotationTool::Highlighter => "Highlighter",
            AnnotationTool::Text => "Text",
            AnnotationTool::SpeechBalloon => "Speech Balloon",
            AnnotationTool::StepBadge => "Step Number",
            AnnotationTool::Blur => "Blur",
            AnnotationTool::Pixelate => "Pixelate",
            AnnotationTool::Crop => "Crop",
        }
    }

    /// Compact icon badge shown inside toolbar buttons.
    pub fn short_icon(self) -> &'static str {
        match self {
            AnnotationTool::Select => "Sel",
            AnnotationTool::Rectangle => "Rect",
            AnnotationTool::Ellipse => "Oval",
            AnnotationTool::Line => "Line",
            AnnotationTool::Arrow => "Arr",
            AnnotationTool::Freehand => "Pen",
            AnnotationTool::Highlighter => "Hi",
            AnnotationTool::Text => "T",
            AnnotationTool::SpeechBalloon => "Msg",
            AnnotationTool::StepBadge => "#1",
            AnnotationTool::Blur => "Blur",
            AnnotationTool::Pixelate => "Pix",
            AnnotationTool::Crop => "Crop",
        }
    }
}

/// Visual styling properties shared by newly created annotations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnnotationStyle {
    pub stroke_color: [u8; 4],
    pub fill_color: Option<[u8; 4]>,
    pub stroke_width: f32,
    pub font_size: f32,
    pub blur_radius: u32,
    pub pixelate_block_size: u32,
}

impl Default for AnnotationStyle {
    fn default() -> Self {
        Self {
            stroke_color: [235, 64, 52, 255],
            fill_color: None,
            stroke_width: 4.0,
            font_size: 20.0,
            blur_radius: 8,
            pixelate_block_size: 12,
        }
    }
}

/// Serializable annotation primitives rendered onto captured screenshots.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Annotation {
    Rectangle {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        stroke_color: [u8; 4],
        fill_color: Option<[u8; 4]>,
        stroke_width: f32,
    },
    Ellipse {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        stroke_color: [u8; 4],
        fill_color: Option<[u8; 4]>,
        stroke_width: f32,
    },
    Line {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        color: [u8; 4],
        stroke_width: f32,
    },
    Arrow {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        color: [u8; 4],
        stroke_width: f32,
    },
    Freehand {
        points: Vec<[f32; 2]>,
        color: [u8; 4],
        stroke_width: f32,
    },
    Highlighter {
        points: Vec<[f32; 2]>,
        color: [u8; 4],
        stroke_width: f32,
    },
    Text {
        x: f32,
        y: f32,
        text: String,
        color: [u8; 4],
        font_size: f32,
        background_color: Option<[u8; 4]>,
    },
    SpeechBalloon {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        tail_x: f32,
        tail_y: f32,
        text: String,
        stroke_color: [u8; 4],
        fill_color: [u8; 4],
        text_color: [u8; 4],
        stroke_width: f32,
        font_size: f32,
    },
    StepBadge {
        x: f32,
        y: f32,
        number: u32,
        radius: f32,
        fill_color: [u8; 4],
        text_color: [u8; 4],
    },
    Blur {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: u32,
    },
    Pixelate {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        block_size: u32,
    },
}

impl Annotation {
    /// Returns the approximate bounding box `(min_x, min_y, max_x, max_y)` in image space.
    pub fn bounding_box(&self) -> (f32, f32, f32, f32) {
        match self {
            Annotation::Rectangle { x, y, width, height, .. }
            | Annotation::Ellipse { x, y, width, height, .. }
            | Annotation::Blur { x, y, width, height, .. }
            | Annotation::Pixelate { x, y, width, height, .. }
            | Annotation::SpeechBalloon { x, y, width, height, .. } => {
                let x0 = x.min(x + width);
                let y0 = y.min(y + height);
                let x1 = x.max(x + width);
                let y1 = y.max(y + height);
                (x0, y0, x1, y1)
            }
            Annotation::Line { x1, y1, x2, y2, .. } | Annotation::Arrow { x1, y1, x2, y2, .. } => {
                (x1.min(*x2) - 8.0, y1.min(*y2) - 8.0, x1.max(*x2) + 8.0, y1.max(*y2) + 8.0)
            }
            Annotation::Freehand { points, stroke_width, .. }
            | Annotation::Highlighter { points, stroke_width, .. } => {
                let pad = stroke_width.max(6.0);
                let mut min_x = f32::MAX;
                let mut min_y = f32::MAX;
                let mut max_x = f32::MIN;
                let mut max_y = f32::MIN;
                for [px, py] in points {
                    min_x = min_x.min(*px);
                    min_y = min_y.min(*py);
                    max_x = max_x.max(*px);
                    max_y = max_y.max(*py);
                }
                if points.is_empty() {
                    (0.0, 0.0, 0.0, 0.0)
                } else {
                    (min_x - pad, min_y - pad, max_x + pad, max_y + pad)
                }
            }
            Annotation::Text { x, y, text, font_size, .. } => {
                let est_w = (text.chars().count().max(1) as f32) * font_size * 0.65;
                let est_h = font_size * 1.4;
                (*x - 4.0, *y - 4.0, *x + est_w + 8.0, *y + est_h + 4.0)
            }
            Annotation::StepBadge { x, y, radius, .. } => {
                (*x - *radius, *y - *radius, *x + *radius, *y + *radius)
            }
        }
    }

    /// Returns true if `(px, py)` falls within this annotation's hit region.
    pub fn hit_test(&self, px: f32, py: f32) -> bool {
        let (x0, y0, x1, y1) = self.bounding_box();
        let pad = 6.0;
        px >= x0 - pad && px <= x1 + pad && py >= y0 - pad && py <= y1 + pad
    }

    /// Hit-tests interactive endpoint / corner resize handles for a selected annotation.
    pub fn hit_test_handle(&self, px: f32, py: f32, tol: f32) -> Option<AnnotationHandle> {
        let tol_sq = tol * tol;
        let near = |hx: f32, hy: f32| (px - hx) * (px - hx) + (py - hy) * (py - hy) <= tol_sq;
        match self {
            Annotation::Line { x1, y1, x2, y2, .. } | Annotation::Arrow { x1, y1, x2, y2, .. } => {
                if near(*x1, *y1) {
                    Some(AnnotationHandle::Start)
                } else if near(*x2, *y2) {
                    Some(AnnotationHandle::End)
                } else {
                    None
                }
            }
            Annotation::Rectangle { x, y, width, height, .. }
            | Annotation::Ellipse { x, y, width, height, .. }
            | Annotation::Blur { x, y, width, height, .. }
            | Annotation::Pixelate { x, y, width, height, .. }
            | Annotation::SpeechBalloon { x, y, width, height, .. } => {
                let x0 = x.min(x + width);
                let y0 = y.min(y + height);
                let x1 = x.max(x + width);
                let y1 = y.max(y + height);
                if near(x0, y0) {
                    Some(AnnotationHandle::NorthWest)
                } else if near(x1, y0) {
                    Some(AnnotationHandle::NorthEast)
                } else if near(x0, y1) {
                    Some(AnnotationHandle::SouthWest)
                } else if near(x1, y1) {
                    Some(AnnotationHandle::SouthEast)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// Resizes or repositions an endpoint/corner handle of an annotation in image coordinates.
    pub fn apply_handle_drag(&mut self, handle: AnnotationHandle, px: f32, py: f32) {
        match (self, handle) {
            (
                Annotation::Line { x1, y1, x2, y2, .. } | Annotation::Arrow { x1, y1, x2, y2, .. },
                AnnotationHandle::Start,
            ) => {
                let _ = (x2, y2);
                *x1 = px;
                *y1 = py;
            }
            (
                Annotation::Line { x1, y1, x2, y2, .. } | Annotation::Arrow { x1, y1, x2, y2, .. },
                AnnotationHandle::End,
            ) => {
                let _ = (x1, y1);
                *x2 = px;
                *y2 = py;
            }
            (
                Annotation::Rectangle { x, y, width, height, .. }
                | Annotation::Ellipse { x, y, width, height, .. }
                | Annotation::Blur { x, y, width, height, .. }
                | Annotation::Pixelate { x, y, width, height, .. }
                | Annotation::SpeechBalloon { x, y, width, height, .. },
                h,
            ) => {
                let mut x0 = x.min(*x + *width);
                let mut y0 = y.min(*y + *height);
                let mut x1 = x.max(*x + *width);
                let mut y1 = y.max(*y + *height);
                match h {
                    AnnotationHandle::NorthWest => {
                        x0 = px.min(x1 - 4.0);
                        y0 = py.min(y1 - 4.0);
                    }
                    AnnotationHandle::NorthEast => {
                        x1 = px.max(x0 + 4.0);
                        y0 = py.min(y1 - 4.0);
                    }
                    AnnotationHandle::SouthWest => {
                        x0 = px.min(x1 - 4.0);
                        y1 = py.max(y0 + 4.0);
                    }
                    AnnotationHandle::SouthEast => {
                        x1 = px.max(x0 + 4.0);
                        y1 = py.max(y0 + 4.0);
                    }
                    _ => {}
                }
                *x = x0;
                *y = y0;
                *width = (x1 - x0).max(4.0);
                *height = (y1 - y0).max(4.0);
            }
            _ => {}
        }
    }

    /// Translates the annotation in image-space by `(dx, dy)`.
    pub fn translate(&mut self, dx: f32, dy: f32) {
        match self {
            Annotation::Rectangle { x, y, .. }
            | Annotation::Ellipse { x, y, .. }
            | Annotation::Text { x, y, .. }
            | Annotation::StepBadge { x, y, .. }
            | Annotation::Blur { x, y, .. }
            | Annotation::Pixelate { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
            Annotation::SpeechBalloon {
                x,
                y,
                tail_x,
                tail_y,
                ..
            } => {
                *x += dx;
                *y += dy;
                *tail_x += dx;
                *tail_y += dy;
            }
            Annotation::Line { x1, y1, x2, y2, .. } | Annotation::Arrow { x1, y1, x2, y2, .. } => {
                *x1 += dx;
                *y1 += dy;
                *x2 += dx;
                *y2 += dy;
            }
            Annotation::Freehand { points, .. } | Annotation::Highlighter { points, .. } => {
                for p in points {
                    p[0] += dx;
                    p[1] += dy;
                }
            }
        }
    }
}

/// Draggable handle identifiers for resizing or re-aiming selected annotations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotationHandle {
    Start,
    End,
    NorthWest,
    NorthEast,
    SouthWest,
    SouthEast,
}

/// Interactive annotation document supporting undo/redo, selection, crop, and flattening.
#[derive(Debug, Clone)]
pub struct EditorDocument {
    pub base_image: RgbaImage,
    pub annotations: Vec<Annotation>,
    pub selected_index: Option<usize>,
    pub next_step_number: u32,
    undo_stack: Vec<Vec<Annotation>>,
    redo_stack: Vec<Vec<Annotation>>,
}

impl EditorDocument {
    /// Creates a new `EditorDocument` around a base screenshot image.
    pub fn new(base_image: RgbaImage) -> Self {
        Self {
            base_image,
            annotations: Vec::new(),
            selected_index: None,
            next_step_number: 1,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    /// Appends an annotation and pushes the previous state onto the undo stack.
    pub fn push_annotation(&mut self, annotation: Annotation) {
        self.undo_stack.push(self.annotations.clone());
        self.redo_stack.clear();
        if matches!(annotation, Annotation::StepBadge { .. }) {
            self.next_step_number += 1;
        }
        self.annotations.push(annotation);
        self.selected_index = Some(self.annotations.len().saturating_sub(1));
    }

    /// Records a snapshot onto the undo stack before modifying an existing annotation.
    pub fn checkpoint_undo(&mut self) {
        self.undo_stack.push(self.annotations.clone());
        self.redo_stack.clear();
    }

    /// Undoes the last annotation edit.
    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(self.annotations.clone());
        self.annotations = prev;
        self.selected_index = None;
        true
    }

    /// Redoes the last undone annotation edit.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(self.annotations.clone());
        self.annotations = next;
        self.selected_index = None;
        true
    }

    /// Deletes the currently selected annotation if any.
    pub fn delete_selected(&mut self) -> bool {
        let Some(idx) = self.selected_index else {
            return false;
        };
        if idx >= self.annotations.len() {
            self.selected_index = None;
            return false;
        }
        self.checkpoint_undo();
        self.annotations.remove(idx);
        self.selected_index = None;
        true
    }

    /// Returns true if undo is available.
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Returns true if redo is available.
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Removes all annotations cleanly (undoable).
    pub fn clear_annotations(&mut self) {
        if self.annotations.is_empty() {
            return;
        }
        self.checkpoint_undo();
        self.annotations.clear();
        self.selected_index = None;
        self.next_step_number = 1;
    }

    /// Finds the topmost annotation under `(x, y)`.
    pub fn hit_test(&self, x: f32, y: f32) -> Option<usize> {
        for (idx, ann) in self.annotations.iter().enumerate().rev() {
            if ann.hit_test(x, y) {
                return Some(idx);
            }
        }
        None
    }

    /// Crops the base image and offsets all annotations accordingly.
    pub fn apply_crop(&mut self, rect: CaptureRect) {
        let img_w = self.base_image.width();
        let img_h = self.base_image.height();
        let cx = rect.x.max(0) as u32;
        let cy = rect.y.max(0) as u32;
        let cw = rect.width.min(img_w.saturating_sub(cx)).max(1);
        let ch = rect.height.min(img_h.saturating_sub(cy)).max(1);
        let cropped = image::imageops::crop_imm(&self.base_image, cx, cy, cw, ch).to_image();
        self.checkpoint_undo();
        self.base_image = cropped;
        for ann in &mut self.annotations {
            ann.translate(-(cx as f32), -(cy as f32));
        }
    }

    /// Renders the base image with all annotations flattened onto a new `RgbaImage`.
    pub fn render_flattened(&self) -> RgbaImage {
        rasterize_annotations(&self.base_image, &self.annotations)
    }

    /// Returns true if any annotations exist.
    pub fn has_annotations(&self) -> bool {
        !self.annotations.is_empty()
    }
}