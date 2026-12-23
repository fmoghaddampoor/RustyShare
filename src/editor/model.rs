use crate::capture::CaptureRect;
use crate::editor::rasterizer::{draw_text_onto_rgba, rasterize_annotations};
use crate::tools::auto_crop_image;
use image::{imageops, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

/// Available ShareX-style annotation tools in the editor toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotationTool {
    Select,
    Rectangle,
    Ellipse,
    Line,
    Arrow,
    CurvedArrow,
    Freehand,
    Highlighter,
    Text,
    SpeechBalloon,
    StepBadge,
    Sticker,
    Blur,
    Pixelate,
    Spotlight,
    Magnifier,
    SmartEraser,
    CutOut,
    ImageOverlay,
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
            AnnotationTool::CurvedArrow => "Curved Arrow",
            AnnotationTool::Freehand => "Freehand Pen",
            AnnotationTool::Highlighter => "Highlighter",
            AnnotationTool::Text => "Text",
            AnnotationTool::SpeechBalloon => "Speech Balloon",
            AnnotationTool::StepBadge => "Step Number",
            AnnotationTool::Sticker => "Sticker / Stamp",
            AnnotationTool::Blur => "Blur",
            AnnotationTool::Pixelate => "Pixelate",
            AnnotationTool::Spotlight => "Spotlight (Dim Outside)",
            AnnotationTool::Magnifier => "Magnifier",
            AnnotationTool::SmartEraser => "Smart Eraser",
            AnnotationTool::CutOut => "Cut Out Band (Drag)",
            AnnotationTool::ImageOverlay => "Insert Image...",
            AnnotationTool::Crop => "Crop",
        }
    }

    /// Tells what the tool does and how to use it, shown as its button's tooltip.
    pub fn description(self) -> &'static str {
        match self {
            AnnotationTool::Select => "Select an annotation to move or delete it",
            AnnotationTool::Rectangle => "Draw a rectangle: drag from corner to corner",
            AnnotationTool::Ellipse => "Draw an ellipse: drag from corner to corner",
            AnnotationTool::Line => "Draw a straight line: drag from start to end",
            AnnotationTool::Arrow => "Draw an arrow: drag from start to tip",
            AnnotationTool::CurvedArrow => "Draw a curved arrow: drag from start to tip",
            AnnotationTool::Freehand => "Draw freely with a pen",
            AnnotationTool::Highlighter => "Mark text with a see-through stroke, like a highlighter pen",
            AnnotationTool::Text => "Write text: click where it should start",
            AnnotationTool::SpeechBalloon => "Add a speech balloon with text",
            AnnotationTool::StepBadge => "Add a numbered badge with each click: 1, 2, 3",
            AnnotationTool::Sticker => "Place a sticker such as a check mark, star or warning",
            AnnotationTool::Blur => "Blur an area to hide its content",
            AnnotationTool::Pixelate => "Hide an area behind large pixels",
            AnnotationTool::Spotlight => "Highlight an area by darkening everything around it",
            AnnotationTool::Magnifier => "Enlarge an area as if under a magnifying glass",
            AnnotationTool::SmartEraser => "Cover an area with its surrounding color",
            AnnotationTool::CutOut => "Cut a strip out of the image and join the rest",
            AnnotationTool::ImageOverlay => "Place another image on this picture",
            AnnotationTool::Crop => "Keep only the area that you drag over",
        }
    }
}

/// Built-in vector sticker stamps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum StickerKind {
    #[default]
    Check,
    Cross,
    Star,
    Warning,
    Info,
    Cursor,
    Heart,
    Pin,
}

impl StickerKind {
    /// All sticker kinds in picker order.
    pub fn all() -> &'static [StickerKind] {
        &[
            StickerKind::Check,
            StickerKind::Cross,
            StickerKind::Star,
            StickerKind::Warning,
            StickerKind::Info,
            StickerKind::Cursor,
            StickerKind::Heart,
            StickerKind::Pin,
        ]
    }

    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            StickerKind::Check => "Check",
            StickerKind::Cross => "Cross",
            StickerKind::Star => "Star",
            StickerKind::Warning => "Warning",
            StickerKind::Info => "Info",
            StickerKind::Cursor => "Cursor",
            StickerKind::Heart => "Heart",
            StickerKind::Pin => "Pin",
        }
    }
}

/// Numbering / lettering sequence mode for Step Badges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum StepStyle {
    #[default]
    Numbers,
    UpperLetters,
    LowerLetters,
}

impl StepStyle {
    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            StepStyle::Numbers => "1, 2, 3",
            StepStyle::UpperLetters => "A, B, C",
            StepStyle::LowerLetters => "a, b, c",
        }
    }
}

/// Font family preset for text annotations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FontFamilyChoice {
    #[default]
    #[serde(alias = "segoe_ui", alias = "arial")]
    Inter,
    #[serde(alias = "consolas")]
    RobotoMono,
    #[serde(alias = "georgia")]
    SourceSerif4,
}

impl FontFamilyChoice {
    /// All supported font families.
    pub fn all() -> &'static [FontFamilyChoice] {
        &[
            FontFamilyChoice::Inter,
            FontFamilyChoice::RobotoMono,
            FontFamilyChoice::SourceSerif4,
        ]
    }

    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            FontFamilyChoice::Inter => "Inter",
            FontFamilyChoice::RobotoMono => "Roboto Mono",
            FontFamilyChoice::SourceSerif4 => "Source Serif 4",
        }
    }
}

/// Seam style for CutOut splice bands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CutoutStyle {
    #[default]
    Dashed,
    Zigzag,
    Wave,
}

impl CutoutStyle {
    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            CutoutStyle::Dashed => "Dashed",
            CutoutStyle::Zigzag => "Zigzag",
            CutoutStyle::Wave => "Wave",
        }
    }
}

/// Formats a 1-based step index using the active `StepStyle`.
pub fn format_step_value(number: u32, style: StepStyle) -> String {
    match style {
        StepStyle::Numbers => number.to_string(),
        StepStyle::UpperLetters => {
            let idx = (number.saturating_sub(1) % 26) as u8;
            ((b'A' + idx) as char).to_string()
        }
        StepStyle::LowerLetters => {
            let idx = (number.saturating_sub(1) % 26) as u8;
            ((b'a' + idx) as char).to_string()
        }
    }
}

/// Visual styling properties shared by newly created annotations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnnotationStyle {
    pub stroke_color: [u8; 4],
    pub fill_color: Option<[u8; 4]>,
    pub stroke_width: f32,
    pub font_size: f32,
    pub blur_radius: u32,
    pub pixelate_block_size: u32,
    pub magnifier_zoom: f32,
    pub opacity: u8,
    pub font_family: FontFamilyChoice,
    pub bold: bool,
    pub italic: bool,
    pub drop_shadow: bool,
    pub step_style: StepStyle,
    pub sticker_kind: StickerKind,
    pub cutout_style: CutoutStyle,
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
            magnifier_zoom: 2.0,
            opacity: 255,
            font_family: FontFamilyChoice::default(),
            bold: true,
            italic: false,
            drop_shadow: true,
            step_style: StepStyle::Numbers,
            sticker_kind: StickerKind::Check,
            cutout_style: CutoutStyle::Dashed,
        }
    }
}

impl AnnotationStyle {
    /// Returns `stroke_color` with `opacity` applied.
    pub fn effective_stroke_color(&self) -> [u8; 4] {
        let mut c = self.stroke_color;
        c[3] = ((c[3] as u16 * self.opacity as u16) / 255) as u8;
        c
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
    CurvedArrow {
        x1: f32,
        y1: f32,
        cx: f32,
        cy: f32,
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
    StyledText {
        x: f32,
        y: f32,
        text: String,
        color: [u8; 4],
        font_size: f32,
        background_color: Option<[u8; 4]>,
        font_family: FontFamilyChoice,
        bold: bool,
        italic: bool,
        drop_shadow: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        custom_font_name: Option<String>,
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
    StepLabel {
        x: f32,
        y: f32,
        label: String,
        radius: f32,
        fill_color: [u8; 4],
        text_color: [u8; 4],
    },
    Sticker {
        x: f32,
        y: f32,
        size: f32,
        kind: StickerKind,
        color: [u8; 4],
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
    Spotlight {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        dim_alpha: u8,
    },
    Magnifier {
        x: f32,
        y: f32,
        radius: f32,
        zoom: f32,
    },
    SmartEraser {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        fill_color: [u8; 4],
    },
    ImageOverlay {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        image_width: u32,
        image_height: u32,
        rgba_pixels: Vec<u8>,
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
            | Annotation::Spotlight { x, y, width, height, .. }
            | Annotation::SmartEraser { x, y, width, height, .. }
            | Annotation::ImageOverlay { x, y, width, height, .. }
            | Annotation::SpeechBalloon { x, y, width, height, .. } => {
                let x0 = x.min(x + width);
                let y0 = y.min(y + height);
                let x1 = x.max(x + width);
                let y1 = y.max(y + height);
                (x0, y0, x1, y1)
            }
            Annotation::Magnifier { x, y, radius, .. } => {
                (*x - *radius, *y - *radius, *x + *radius, *y + *radius)
            }
            Annotation::Line { x1, y1, x2, y2, .. } | Annotation::Arrow { x1, y1, x2, y2, .. } => {
                (x1.min(*x2) - 8.0, y1.min(*y2) - 8.0, x1.max(*x2) + 8.0, y1.max(*y2) + 8.0)
            }
            Annotation::CurvedArrow {
                x1, y1, cx, cy, x2, y2, ..
            } => (
                x1.min(*x2).min(*cx) - 8.0,
                y1.min(*y2).min(*cy) - 8.0,
                x1.max(*x2).max(*cx) + 8.0,
                y1.max(*y2).max(*cy) + 8.0,
            ),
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
            Annotation::Text { x, y, text, font_size, .. }
            | Annotation::StyledText { x, y, text, font_size, .. } => {
                let est_w = (text.chars().count().max(1) as f32) * font_size * 0.65;
                let est_h = font_size * 1.4;
                (*x - 4.0, *y - 4.0, *x + est_w + 8.0, *y + est_h + 4.0)
            }
            Annotation::StepBadge { x, y, radius, .. }
            | Annotation::StepLabel { x, y, radius, .. } => {
                (*x - *radius, *y - *radius, *x + *radius, *y + *radius)
            }
            Annotation::Sticker { x, y, size, .. } => {
                let half = *size * 0.5;
                (*x - half, *y - half, *x + half, *y + half)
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
            Annotation::CurvedArrow {
                x1, y1, cx, cy, x2, y2, ..
            } => {
                if near(*x1, *y1) {
                    Some(AnnotationHandle::Start)
                } else if near(*cx, *cy) {
                    Some(AnnotationHandle::ControlPoint)
                } else if near(*x2, *y2) {
                    Some(AnnotationHandle::End)
                } else {
                    None
                }
            }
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
            | Annotation::Spotlight { x, y, width, height, .. }
            | Annotation::SmartEraser { x, y, width, height, .. }
            | Annotation::ImageOverlay { x, y, width, height, .. }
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
                Annotation::CurvedArrow { cx, cy, .. },
                AnnotationHandle::ControlPoint,
            ) => {
                *cx = px;
                *cy = py;
            }
            (
                Annotation::Line { x1, y1, x2, y2, .. }
                | Annotation::Arrow { x1, y1, x2, y2, .. }
                | Annotation::CurvedArrow { x1, y1, x2, y2, .. },
                AnnotationHandle::Start,
            ) => {
                let _ = (x2, y2);
                *x1 = px;
                *y1 = py;
            }
            (
                Annotation::Line { x1, y1, x2, y2, .. }
                | Annotation::Arrow { x1, y1, x2, y2, .. }
                | Annotation::CurvedArrow { x1, y1, x2, y2, .. },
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
                | Annotation::Spotlight { x, y, width, height, .. }
                | Annotation::SmartEraser { x, y, width, height, .. }
                | Annotation::ImageOverlay { x, y, width, height, .. }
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
            | Annotation::StyledText { x, y, .. }
            | Annotation::StepBadge { x, y, .. }
            | Annotation::StepLabel { x, y, .. }
            | Annotation::Sticker { x, y, .. }
            | Annotation::Blur { x, y, .. }
            | Annotation::Pixelate { x, y, .. }
            | Annotation::Spotlight { x, y, .. }
            | Annotation::Magnifier { x, y, .. }
            | Annotation::SmartEraser { x, y, .. }
            | Annotation::ImageOverlay { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
            Annotation::CurvedArrow {
                x1, y1, cx, cy, x2, y2, ..
            } => {
                *x1 += dx;
                *y1 += dy;
                *cx += dx;
                *cy += dy;
                *x2 += dx;
                *y2 += dy;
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
    ControlPoint,
    End,
    NorthWest,
    NorthEast,
    SouthWest,
    SouthEast,
}

#[derive(Debug, Clone)]
struct DocumentSnapshot {
    base_image: Option<RgbaImage>,
    annotations: Vec<Annotation>,
}

/// Interactive annotation document supporting undo/redo, selection, crop, canvas ops, and flattening.
#[derive(Debug, Clone)]
pub struct EditorDocument {
    pub base_image: RgbaImage,
    pub annotations: Vec<Annotation>,
    pub selected_index: Option<usize>,
    pub next_step_number: u32,
    undo_stack: Vec<DocumentSnapshot>,
    redo_stack: Vec<DocumentSnapshot>,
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
        self.undo_stack.push(DocumentSnapshot {
            base_image: None,
            annotations: self.annotations.clone(),
        });
        self.redo_stack.clear();
        if matches!(
            annotation,
            Annotation::StepBadge { .. } | Annotation::StepLabel { .. }
        ) {
            self.next_step_number += 1;
        }
        self.annotations.push(annotation);
        self.selected_index = Some(self.annotations.len().saturating_sub(1));
    }

    /// Records a snapshot onto the undo stack before modifying an existing annotation.
    pub fn checkpoint_undo(&mut self) {
        self.undo_stack.push(DocumentSnapshot {
            base_image: None,
            annotations: self.annotations.clone(),
        });
        self.redo_stack.clear();
    }

    fn checkpoint_full_undo(&mut self) {
        self.undo_stack.push(DocumentSnapshot {
            base_image: Some(self.base_image.clone()),
            annotations: self.annotations.clone(),
        });
        self.redo_stack.clear();
    }

    /// Undoes the last annotation or canvas edit.
    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        let redo_img = prev.base_image.as_ref().map(|_| self.base_image.clone());
        self.redo_stack.push(DocumentSnapshot {
            base_image: redo_img,
            annotations: self.annotations.clone(),
        });
        if let Some(img) = prev.base_image {
            self.base_image = img;
        }
        self.annotations = prev.annotations;
        self.selected_index = None;
        true
    }

    /// Redoes the last undone annotation or canvas edit.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let undo_img = next.base_image.as_ref().map(|_| self.base_image.clone());
        self.undo_stack.push(DocumentSnapshot {
            base_image: undo_img,
            annotations: self.annotations.clone(),
        });
        if let Some(img) = next.base_image {
            self.base_image = img;
        }
        self.annotations = next.annotations;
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

    /// Returns number of redo steps currently available.
    pub fn redo_count(&self) -> usize {
        self.redo_stack.len()
    }

    /// Returns readable descriptions of every recorded undo checkpoint (oldest -> newest).
    pub fn undo_history_summary(&self) -> Vec<String> {
        self.undo_stack
            .iter()
            .enumerate()
            .map(|(idx, snap)| {
                let n = idx + 1;
                if snap.base_image.is_some() {
                    format!("#{n}: Canvas / Image Transform ({} annotations)", snap.annotations.len())
                } else {
                    format!("#{n}: Annotations State ({} items)", snap.annotations.len())
                }
            })
            .collect()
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
        let cropped = imageops::crop_imm(&self.base_image, cx, cy, cw, ch).to_image();
        self.checkpoint_full_undo();
        self.base_image = cropped;
        for ann in &mut self.annotations {
            ann.translate(-(cx as f32), -(cy as f32));
        }
    }

    /// Samples the median/average background color just outside `(x, y, w, h)` for Smart Eraser.
    pub fn sample_smart_eraser_color(&self, x: i32, y: i32, w: u32, h: u32) -> [u8; 4] {
        let iw = self.base_image.width() as i32;
        let ih = self.base_image.height() as i32;
        if iw == 0 || ih == 0 {
            return [255, 255, 255, 255];
        }
        let x0 = x.clamp(0, iw - 1);
        let y0 = y.clamp(0, ih - 1);
        let x1 = (x + w as i32).clamp(0, iw - 1);
        let y1 = (y + h as i32).clamp(0, ih - 1);

        let sample_pts = [
            ((x0 - 2).max(0), y0),
            ((x1 + 2).min(iw - 1), y0),
            (x0, (y0 - 2).max(0)),
            (x0, (y1 + 2).min(ih - 1)),
            ((x0 + x1) / 2, (y0 - 2).max(0)),
            ((x0 + x1) / 2, (y1 + 2).min(ih - 1)),
        ];
        let mut sums = [0u32; 3];
        for &(sx, sy) in &sample_pts {
            let p = self.base_image.get_pixel(sx as u32, sy as u32).0;
            sums[0] += p[0] as u32;
            sums[1] += p[1] as u32;
            sums[2] += p[2] as u32;
        }
        let n = sample_pts.len() as u32;
        [
            (sums[0] / n) as u8,
            (sums[1] / n) as u8,
            (sums[2] / n) as u8,
            255,
        ]
    }

    /// Rotates the document (with flattened annotations) 90 degrees clockwise.
    pub fn rotate_90_cw(&mut self) {
        let flat = self.render_flattened();
        self.checkpoint_full_undo();
        self.base_image = imageops::rotate90(&flat);
        self.annotations.clear();
        self.selected_index = None;
    }

    /// Rotates the document 90 degrees counter-clockwise.
    pub fn rotate_90_ccw(&mut self) {
        let flat = self.render_flattened();
        self.checkpoint_full_undo();
        self.base_image = imageops::rotate270(&flat);
        self.annotations.clear();
        self.selected_index = None;
    }

    /// Flips the document horizontally.
    pub fn flip_horizontal(&mut self) {
        let flat = self.render_flattened();
        self.checkpoint_full_undo();
        self.base_image = imageops::flip_horizontal(&flat);
        self.annotations.clear();
        self.selected_index = None;
    }

    /// Flips the document vertically.
    pub fn flip_vertical(&mut self) {
        let flat = self.render_flattened();
        self.checkpoint_full_undo();
        self.base_image = imageops::flip_vertical(&flat);
        self.annotations.clear();
        self.selected_index = None;
    }

    /// Resizes the document canvas using Lanczos3 resampling.
    pub fn resize_canvas(&mut self, new_w: u32, new_h: u32) {
        let flat = self.render_flattened();
        self.checkpoint_full_undo();
        self.base_image =
            imageops::resize(&flat, new_w.max(1), new_h.max(1), imageops::FilterType::Lanczos3);
        self.annotations.clear();
        self.selected_index = None;
    }

    /// Cuts a horizontal or vertical band out of the image and joins the remaining pieces with a dashed seam line.
    pub fn apply_cutout(&mut self, is_horizontal: bool, start: i32, end: i32) {
        self.apply_cutout_styled(is_horizontal, start, end, CutoutStyle::Dashed);
    }

    /// Cuts a horizontal or vertical band out of the image with a `Dashed`, `Zigzag`, or `Wave` seam.
    pub fn apply_cutout_styled(
        &mut self,
        is_horizontal: bool,
        start: i32,
        end: i32,
        cutout_style: CutoutStyle,
    ) {
        let flat = self.render_flattened();
        let w = flat.width();
        let h = flat.height();
        let (a, b) = (start.min(end), start.max(end));
        if is_horizontal {
            let y0 = (a.max(0) as u32).min(h.saturating_sub(2));
            let y1 = (b.max(0) as u32).min(h);
            if y1 <= y0 + 2 || h <= (y1 - y0) + 4 {
                return;
            }
            let cut_h = y1 - y0;
            let new_h = h - cut_h;
            let mut out = RgbaImage::new(w, new_h);
            if y0 > 0 {
                let top = imageops::crop_imm(&flat, 0, 0, w, y0).to_image();
                imageops::replace(&mut out, &top, 0, 0);
            }
            let bot_h = h - y1;
            if bot_h > 0 {
                let bot = imageops::crop_imm(&flat, 0, y1, w, bot_h).to_image();
                imageops::replace(&mut out, &bot, 0, y0 as i64);
            }
            for x in 0..w {
                let offset = match cutout_style {
                    CutoutStyle::Dashed => ((x / 6) % 2) as i32,
                    CutoutStyle::Zigzag => {
                        let phase = (x % 12) as i32;
                        if phase < 6 { phase - 3 } else { 9 - phase }
                    }
                    CutoutStyle::Wave => (((x as f32 / 14.0) * std::f32::consts::TAU).sin() * 3.0).round() as i32,
                };
                let seam_y = (y0 as i32 + offset).clamp(0, new_h as i32 - 1) as u32;
                out.put_pixel(x, seam_y, Rgba([220, 226, 236, 255]));
            }
            self.checkpoint_full_undo();
            self.base_image = out;
            self.annotations.clear();
            self.selected_index = None;
        } else {
            let x0 = (a.max(0) as u32).min(w.saturating_sub(2));
            let x1 = (b.max(0) as u32).min(w);
            if x1 <= x0 + 2 || w <= (x1 - x0) + 4 {
                return;
            }
            let cut_w = x1 - x0;
            let new_w = w - cut_w;
            let mut out = RgbaImage::new(new_w, h);
            if x0 > 0 {
                let left = imageops::crop_imm(&flat, 0, 0, x0, h).to_image();
                imageops::replace(&mut out, &left, 0, 0);
            }
            let right_w = w - x1;
            if right_w > 0 {
                let right = imageops::crop_imm(&flat, x1, 0, right_w, h).to_image();
                imageops::replace(&mut out, &right, x0 as i64, 0);
            }
            for y in 0..h {
                let offset = match cutout_style {
                    CutoutStyle::Dashed => ((y / 6) % 2) as i32,
                    CutoutStyle::Zigzag => {
                        let phase = (y % 12) as i32;
                        if phase < 6 { phase - 3 } else { 9 - phase }
                    }
                    CutoutStyle::Wave => (((y as f32 / 14.0) * std::f32::consts::TAU).sin() * 3.0).round() as i32,
                };
                let seam_x = (x0 as i32 + offset).clamp(0, new_w as i32 - 1) as u32;
                out.put_pixel(seam_x, y, Rgba([220, 226, 236, 255]));
            }
            self.checkpoint_full_undo();
            self.base_image = out;
            self.annotations.clear();
            self.selected_index = None;
        }
    }

    /// Moves the currently selected annotation to the top of the draw stack.
    pub fn bring_selected_to_front(&mut self) -> bool {
        let Some(idx) = self.selected_index else {
            return false;
        };
        if idx + 1 >= self.annotations.len() {
            return false;
        }
        self.checkpoint_undo();
        let item = self.annotations.remove(idx);
        self.annotations.push(item);
        self.selected_index = Some(self.annotations.len() - 1);
        true
    }

    /// Moves the currently selected annotation to the bottom of the draw stack.
    pub fn send_selected_to_back(&mut self) -> bool {
        let Some(idx) = self.selected_index else {
            return false;
        };
        if idx == 0 || idx >= self.annotations.len() {
            return false;
        }
        self.checkpoint_undo();
        let item = self.annotations.remove(idx);
        self.annotations.insert(0, item);
        self.selected_index = Some(0);
        true
    }

    /// Moves the currently selected annotation one step forward in Z-order.
    pub fn move_selected_up(&mut self) -> bool {
        let Some(idx) = self.selected_index else {
            return false;
        };
        if idx + 1 >= self.annotations.len() {
            return false;
        }
        self.checkpoint_undo();
        self.annotations.swap(idx, idx + 1);
        self.selected_index = Some(idx + 1);
        true
    }

    /// Moves the currently selected annotation one step backward in Z-order.
    pub fn move_selected_down(&mut self) -> bool {
        let Some(idx) = self.selected_index else {
            return false;
        };
        if idx == 0 || idx >= self.annotations.len() {
            return false;
        }
        self.checkpoint_undo();
        self.annotations.swap(idx, idx - 1);
        self.selected_index = Some(idx - 1);
        true
    }

    /// Automatically trims uniform outer borders from the base image (flattening annotations first).
    pub fn auto_crop(&mut self, tolerance: u8) {
        let flat = self.render_flattened();
        let cropped = auto_crop_image(&flat, tolerance);
        self.checkpoint_full_undo();
        self.base_image = cropped;
        self.annotations.clear();
        self.selected_index = None;
    }

    /// Expands the canvas non-destructively on all sides by `pad` pixels, shifting annotations cleanly.
    pub fn expand_canvas(&mut self, pad: u32, bg: [u8; 4]) {
        let p = pad.clamp(1, 512);
        let new_w = self.base_image.width() + p * 2;
        let new_h = self.base_image.height() + p * 2;
        let mut out = RgbaImage::from_pixel(new_w, new_h, Rgba(bg));
        imageops::overlay(&mut out, &self.base_image, p as i64, p as i64);
        self.checkpoint_full_undo();
        self.base_image = out;
        for ann in &mut self.annotations {
            ann.translate(p as f32, p as f32);
        }
    }

    /// Adds ShareX-style outer padding, border, and soft drop shadow around the image.
    pub fn apply_border_and_shadow(
        &mut self,
        padding: u32,
        border_px: u32,
        border_color: [u8; 4],
        shadow_px: u32,
        bg_color: [u8; 4],
    ) {
        let flat = self.render_flattened();
        let iw = flat.width();
        let ih = flat.height();
        let out_w = iw + (padding + border_px) * 2;
        let out_h = ih + (padding + border_px) * 2;
        let mut out = RgbaImage::from_pixel(out_w, out_h, Rgba(bg_color));

        // Soft drop shadow beneath image box
        if shadow_px > 0 && padding >= 2 {
            let box_x0 = padding as i32;
            let box_y0 = padding as i32;
            let box_w = (iw + border_px * 2) as i32;
            let box_h = (ih + border_px * 2) as i32;
            let sp = shadow_px as i32;
            for py in (box_y0 + 3)..(box_y0 + box_h + sp).min(out_h as i32) {
                for px in (box_x0 + 2)..(box_x0 + box_w + sp).min(out_w as i32) {
                    let dx = (px - (box_x0 + box_w)).max(box_x0 - px).max(0);
                    let dy = (py - (box_y0 + box_h)).max(box_y0 - py).max(0);
                    let dist = ((dx * dx + dy * dy) as f32).sqrt();
                    if dist <= shadow_px as f32 {
                        let a = ((1.0 - dist / (shadow_px as f32 + 1.0)) * 0.42).clamp(0.0, 0.5);
                        let p = out.get_pixel_mut(px as u32, py as u32);
                        p.0[0] = (p.0[0] as f32 * (1.0 - a)) as u8;
                        p.0[1] = (p.0[1] as f32 * (1.0 - a)) as u8;
                        p.0[2] = (p.0[2] as f32 * (1.0 - a)) as u8;
                    }
                }
            }
        }

        // Border frame
        let bx0 = padding;
        let by0 = padding;
        let bw = iw + border_px * 2;
        let bh = ih + border_px * 2;
        for py in by0..by0 + bh {
            for px in bx0..bx0 + bw {
                if px < bx0 + border_px
                    || px >= bx0 + border_px + iw
                    || py < by0 + border_px
                    || py >= by0 + border_px + ih
                {
                    out.put_pixel(px, py, Rgba(border_color));
                }
            }
        }

        imageops::replace(&mut out, &flat, (padding + border_px) as i64, (padding + border_px) as i64);
        self.checkpoint_full_undo();
        self.base_image = out;
        self.annotations.clear();
        self.selected_index = None;
    }

    /// Stamps a watermark label cleanly in the bottom-right corner of the image.
    pub fn apply_watermark(&mut self, text: &str, font_size: f32, color: [u8; 4]) {
        if text.trim().is_empty() {
            return;
        }
        let mut flat = self.render_flattened();
        let est_w = (text.chars().count().max(1) as f32) * font_size * 0.58 + 18.0;
        let tx = (flat.width() as f32 - est_w).max(12.0);
        let ty = (flat.height() as f32 - font_size * 1.45 - 10.0).max(10.0);
        draw_text_onto_rgba(&mut flat, tx + 1.0, ty + 1.0, text, [0, 0, 0, 140], font_size, false);
        draw_text_onto_rgba(&mut flat, tx, ty, text, color, font_size, false);
        self.checkpoint_full_undo();
        self.base_image = flat;
        self.annotations.clear();
        self.selected_index = None;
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
