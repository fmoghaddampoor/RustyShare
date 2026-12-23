//! GPUI hardware-accelerated frozen-desktop capture overlay window.
//!
//! Mirrors the ShareX-style egui overlay: hovering auto-detects the window or
//! monitor under the cursor (Shift = monitor only, Ctrl = child control), a single
//! click captures that target, dragging selects a region, and the Save bar, shape
//! strip and annotation tools dock stay visible for live markup before capturing.

use crate::app::{OverlayLaunch, RustyShareCore};
use crate::capture::{copy_text_to_clipboard, get_child_control_rect_at, CaptureRect};
use crate::editor::{
    format_step_value, rasterize_annotations, Annotation, AnnotationStyle, AnnotationTool,
    EditorDocument, StepStyle, StickerKind,
};
use crate::ui::annotation_icons::{icon_chip, icon_label, AnnotationIcon};
use crate::ui::annotation_preview::AnnotationPreview;
use crate::ui::editor_page::{build_annotation_from_drag, EDITOR_COLORS, EDITOR_COLOR_NAMES};
use crate::ui::gpui_image::rgba_to_render_image;
use crate::ui::theme::{mix, rgb_u8, rgba_u8, AppPalette};
use crate::ui::widgets::{stepper, text_tooltip, TextInput};
use gpui::{
    canvas, div, fill, point, prelude::*, px, size, AnyElement, App, BorderStyle, Bounds, Context,
    Corners, CursorStyle, Div, Entity, FocusHandle, Focusable, FontWeight, Hsla, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, Render,
    Rgba, SharedString, Stateful, Window,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

/// Overlay frames rendered so far, read by the debug-only QA drag benchmark.
#[cfg(debug_assertions)]
pub(crate) static RENDERED_FRAMES: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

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
    /// Short title shown for the overlay purpose.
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

    /// Usage hint displayed while the overlay is idle.
    pub fn hint(self) -> &'static str {
        match self {
            CapturePurpose::ColorPicker => "Click any pixel to copy its hex color. Esc cancels.",
            CapturePurpose::ScreenRuler => "Drag to measure distance in pixels. Esc cancels.",
            _ => "Drag to select a region. Esc or right-click cancels.",
        }
    }
}

/// Shape mode used when capturing a region in the overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RegionShape {
    #[default]
    Rectangle,
    Ellipse,
    Freehand,
    Polygon,
}

impl RegionShape {
    /// Tooltip shown for the shape's icon.
    pub fn label(self) -> &'static str {
        match self {
            RegionShape::Rectangle => "Rectangle region",
            RegionShape::Ellipse => "Ellipse region",
            RegionShape::Freehand => "Freehand region",
            RegionShape::Polygon => "Polygon region",
        }
    }

    /// Tells how to select a region with this shape.
    pub fn description(self) -> &'static str {
        match self {
            RegionShape::Rectangle => "Select a rectangle: drag from corner to corner",
            RegionShape::Ellipse => "Select an ellipse: drag from corner to corner",
            RegionShape::Freehand => "Select any shape: draw around it with the mouse",
            RegionShape::Polygon => "Select a polygon: click each corner",
        }
    }

    fn icon(self) -> AnnotationIcon {
        match self {
            RegionShape::Rectangle => AnnotationIcon::Tool(AnnotationTool::Rectangle),
            RegionShape::Ellipse => AnnotationIcon::Tool(AnnotationTool::Ellipse),
            RegionShape::Freehand => AnnotationIcon::LassoShape,
            RegionShape::Polygon => AnnotationIcon::PolygonShape,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SelectionHandle {
    NorthWest,
    NorthEast,
    SouthWest,
    SouthEast,
    North,
    South,
    West,
    East,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragPhase {
    Idle,
    SelectingRegion,
    ResizingSelection(SelectionHandle),
    MovingSelection,
    DrawingAnnotation,
    MovingAnnotation,
}

#[derive(Clone)]
struct PendingText {
    x: f32,
    y: f32,
    is_balloon: bool,
}

/// Root GPUI view rendered in a borderless topmost window covering the virtual desktop.
pub struct CaptureOverlayView {
    core: Entity<RustyShareCore>,
    launch: OverlayLaunch,
    render_image: Arc<gpui::RenderImage>,
    focus_handle: FocusHandle,
    canvas_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    toolbars: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    finished: bool,

    hover_pos: Option<Point<Pixels>>,
    shift_held: bool,
    ctrl_held: bool,
    alt_held: bool,

    anchor_monitor: CaptureRect,
    selection: Option<CaptureRect>,
    region_shape: RegionShape,
    lasso_points: Vec<[f32; 2]>,
    polygon_points: Vec<[f32; 2]>,
    drag_phase: DragPhase,
    region_start: Option<[f32; 2]>,
    press_pos: Option<Point<Pixels>>,
    press_px: Option<[f32; 2]>,

    annot_doc: EditorDocument,
    active_tool: AnnotationTool,
    style: AnnotationStyle,
    annot_start: Option<[f32; 2]>,
    annot_current: Option<[f32; 2]>,
    freehand_points: Vec<[f32; 2]>,
    move_last: Option<[f32; 2]>,
    move_sel_last: Option<[f32; 2]>,
    pending_text: Option<PendingText>,
    text_input: Entity<TextInput>,
    text_focus: FocusHandle,
    text_value: Rc<RefCell<String>>,
    preview: AnnotationPreview,
}

impl CaptureOverlayView {
    /// Creates the overlay view from a frozen virtual-desktop capture.
    pub fn new(core: Entity<RustyShareCore>, launch: OverlayLaunch, cx: &mut Context<Self>) -> Self {
        let render_image = rgba_to_render_image(&launch.image);
        let palette = core.read(cx).palette.clone();
        let anchor_monitor = crate::capture::get_cursor_screen_pos()
            .and_then(|(cx_pos, cy_pos)| {
                launch
                    .monitors
                    .iter()
                    .find(|m| m.rect.contains_point(cx_pos, cy_pos))
                    .map(|m| m.rect)
            })
            .or_else(|| launch.monitors.iter().find(|m| m.is_primary).map(|m| m.rect))
            .or_else(|| launch.monitors.first().map(|m| m.rect))
            .unwrap_or(launch.virtual_rect);

        let text_value: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
        let value_change = Rc::clone(&text_value);
        let weak = cx.weak_entity();
        let text_input = cx.new(move |cx| {
            TextInput::new(cx, "", "Type text, Enter to add", palette)
                .on_change(move |text, _window, _cx| {
                    *value_change.borrow_mut() = text.to_string();
                })
                .on_submit(move |text, _window, cx| {
                    let text = text.to_string();
                    if let Some(view) = weak.upgrade() {
                        view.update(cx, |view, cx| {
                            view.commit_pending_text(Some(text));
                            cx.notify();
                        });
                    }
                })
        });
        let text_focus = text_input.read(cx).focus_handle(cx).clone();

        Self {
            core,
            launch,
            render_image,
            focus_handle: cx.focus_handle(),
            canvas_bounds: Rc::new(Cell::new(None)),
            toolbars: Rc::new(RefCell::new(Vec::new())),
            finished: false,
            hover_pos: None,
            shift_held: false,
            ctrl_held: false,
            alt_held: false,
            anchor_monitor,
            selection: None,
            region_shape: RegionShape::Rectangle,
            lasso_points: Vec::new(),
            polygon_points: Vec::new(),
            drag_phase: DragPhase::Idle,
            region_start: None,
            press_pos: None,
            press_px: None,
            annot_doc: EditorDocument::new(image::RgbaImage::new(2, 2)),
            active_tool: AnnotationTool::Select,
            style: AnnotationStyle::default(),
            annot_start: None,
            annot_current: None,
            freehand_points: Vec::new(),
            move_last: None,
            move_sel_last: None,
            pending_text: None,
            text_input,
            text_focus,
            text_value,
            preview: AnnotationPreview::default(),
        }
    }

    fn image_size(&self) -> (f32, f32) {
        (self.launch.image.width().max(1) as f32, self.launch.image.height().max(1) as f32)
    }

    /// Maps a window position into desktop-local image pixel coordinates.
    fn to_pixel(&self, pos: Point<Pixels>) -> Option<[f32; 2]> {
        let bounds = self.canvas_bounds.get()?;
        if bounds.size.width <= px(0.0) || bounds.size.height <= px(0.0) {
            return None;
        }
        let (iw, ih) = self.image_size();
        let x = ((pos.x - bounds.left()).as_f32() / bounds.size.width.as_f32() * iw).clamp(0.0, iw);
        let y = ((pos.y - bounds.top()).as_f32() / bounds.size.height.as_f32() * ih).clamp(0.0, ih);
        Some([x, y])
    }

    fn to_virtual(&self, p: [f32; 2]) -> (i32, i32) {
        let vr = self.launch.virtual_rect;
        (vr.x + p[0].round() as i32, vr.y + p[1].round() as i32)
    }

    fn capture_rect_to_screen(&self, r: CaptureRect) -> Option<Bounds<Pixels>> {
        let b = self.canvas_bounds.get()?;
        let (iw, ih) = self.image_size();
        let vr = self.launch.virtual_rect;
        let sx = b.size.width.as_f32() / iw;
        let sy = b.size.height.as_f32() / ih;
        Some(Bounds::new(
            point(b.left() + px((r.x - vr.x) as f32 * sx), b.top() + px((r.y - vr.y) as f32 * sy)),
            size(px(r.width as f32 * sx), px(r.height as f32 * sy)),
        ))
    }

    fn pixel_hex_at(&self, p: [f32; 2]) -> String {
        let px_x = (p[0] as u32).min(self.launch.image.width().saturating_sub(1));
        let px_y = (p[1] as u32).min(self.launch.image.height().saturating_sub(1));
        let pixel = self.launch.image.get_pixel(px_x, px_y);
        format!("#{:02X}{:02X}{:02X}", pixel[0], pixel[1], pixel[2])
    }

    fn is_over_toolbar(&self, pos: Point<Pixels>) -> bool {
        self.toolbars.borrow().iter().any(|b| b.contains(&pos))
    }

    fn resolve_hover_target(&self, vx: i32, vy: i32, shift: bool, ctrl: bool) -> (String, CaptureRect) {
        if ctrl {
            if let Some((lbl, r)) = get_child_control_rect_at(vx, vy) {
                return (truncate_title(&lbl, 44), r);
            }
        }
        if !shift {
            if let Some(win) = self.launch.window_under(vx, vy) {
                return (truncate_title(&win.title, 44), win.rect);
            }
        }
        if let Some(mon) = self.launch.monitors.iter().find(|m| m.rect.contains_point(vx, vy)) {
            return (format!("Screen {}", mon.index + 1), mon.rect);
        }
        ("Desktop".to_string(), self.anchor_monitor)
    }

    /// Updates the annotated preview, keeping the annotation under the pointer in its own layer.
    fn refresh_preview(&mut self) {
        let mut settled = self.annot_doc.annotations.clone();
        let live = match self.drag_phase {
            DragPhase::DrawingAnnotation => self.annot_start.and_then(|start| {
                let current = self.annot_current.unwrap_or(start);
                build_annotation_from_drag(
                    self.active_tool,
                    &self.style,
                    (start[0], start[1]),
                    (current[0], current[1]),
                    &self.freehand_points,
                    &self.annot_doc,
                )
            }),
            DragPhase::MovingAnnotation => self
                .annot_doc
                .selected_index
                .filter(|selected_index| *selected_index < settled.len())
                .map(|selected_index| settled.remove(selected_index)),
            _ => None,
        };
        self.preview.update(self.launch.image.as_ref(), settled, live);
    }

    /// Crops the frozen desktop to `sel`, flattens annotations, and masks the region shape.
    fn crop_and_flatten(&self, sel: CaptureRect) -> image::RgbaImage {
        let vr = self.launch.virtual_rect;
        let local_x = (sel.x - vr.x).max(0) as u32;
        let local_y = (sel.y - vr.y).max(0) as u32;
        let w = sel.width.min(self.launch.image.width().saturating_sub(local_x)).max(1);
        let h = sel.height.min(self.launch.image.height().saturating_sub(local_y)).max(1);
        let cropped = image::imageops::crop_imm(self.launch.image.as_ref(), local_x, local_y, w, h).to_image();
        let translated: Vec<Annotation> = self
            .annot_doc
            .annotations
            .iter()
            .cloned()
            .map(|mut a| {
                a.translate(-(local_x as f32), -(local_y as f32));
                a
            })
            .collect();
        let mut flat = rasterize_annotations(&cropped, &translated);
        let shape_pts: Vec<[f32; 2]> = match self.region_shape {
            RegionShape::Freehand => self
                .lasso_points
                .iter()
                .map(|p| [p[0] - local_x as f32, p[1] - local_y as f32])
                .collect(),
            RegionShape::Polygon => self
                .polygon_points
                .iter()
                .map(|p| [p[0] - local_x as f32, p[1] - local_y as f32])
                .collect(),
            _ => Vec::new(),
        };
        mask_image_to_shape(&mut flat, self.region_shape, &shape_pts);
        flat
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

    fn commit_pending_text(&mut self, text_override: Option<String>) {
        let Some(pending) = self.pending_text.take() else { return };
        let text = text_override.unwrap_or_else(|| self.text_value.borrow().clone());
        let text = text.trim_end().to_string();
        self.text_value.borrow_mut().clear();
        if text.is_empty() {
            return;
        }
        let color = self.style.effective_stroke_color();
        let font_size = self.style.font_size;
        let annotation = if pending.is_balloon {
            let w = (text.chars().count() as f32 * font_size * 0.62 + 36.0).max(160.0);
            let h = (font_size * 2.0 + 24.0).max(56.0);
            Annotation::SpeechBalloon {
                x: pending.x,
                y: pending.y,
                width: w,
                height: h,
                tail_x: pending.x + 24.0,
                tail_y: pending.y + h + 18.0,
                text,
                stroke_color: color,
                fill_color: [255, 255, 255, 240],
                text_color: [17, 24, 39, 255],
                stroke_width: 2.0,
                font_size,
            }
        } else {
            Annotation::StyledText {
                x: pending.x,
                y: pending.y,
                text,
                color,
                font_size,
                background_color: None,
                font_family: self.style.font_family,
                bold: self.style.bold,
                italic: self.style.italic,
                drop_shadow: self.style.drop_shadow,
                custom_font_name: None,
            }
        };
        self.annot_doc.push_annotation(annotation);
    }

    fn cancel_pending_text(&mut self) {
        self.pending_text = None;
        self.text_value.borrow_mut().clear();
    }

    /// Completes the overlay with an explicit purpose (Save / Copy / Pin / OCR actions).
    fn finish_as(&mut self, purpose: CapturePurpose, rect: CaptureRect, window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        let image = self.crop_and_flatten(rect);
        self.finished = true;
        self.core.update(cx, |core, cx| {
            core.complete_overlay_selection(purpose, rect, image);
            cx.notify();
        });
        window.remove_window();
    }

    /// Completes the overlay with the launch purpose (ruler, OCR, pin, recording, snapshot).
    fn finish_target(&mut self, rect: CaptureRect, window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        let purpose = self.launch.purpose;
        if purpose == CapturePurpose::ScreenRuler {
            let diag = (rect.width as f64).hypot(rect.height as f64);
            let angle = (rect.height as f64).atan2(rect.width as f64).to_degrees();
            let cm = diag / 96.0 * 2.54;
            let inches = diag / 96.0;
            let summary = format!(
                "X: {}, Y: {}, W: {} px, H: {} px, Dist: {:.1} px ({:.2} cm / {:.2} in), Angle: {:.1}°",
                rect.x, rect.y, rect.width, rect.height, diag, cm, inches, angle
            );
            let _ = copy_text_to_clipboard(&summary);
            self.finished = true;
            self.core.update(cx, |core, cx| {
                core.complete_overlay_ruler(summary);
                cx.notify();
            });
            window.remove_window();
            return;
        }
        if purpose == CapturePurpose::ColorPicker {
            return;
        }

        // The markup tools are part of the overlay, so a click finishes the capture right away
        // instead of handing an unsaved image to the editor page.
        if purpose == CapturePurpose::SnapshotAnnotate {
            self.finish_snapshot(rect, true, true, window, cx);
            return;
        }
        self.finish_as(purpose, rect, window, cx);
    }

    /// Completes an annotated snapshot (Save = copy + save, Copy = clipboard only).
    fn finish_snapshot(&mut self, rect: CaptureRect, copy: bool, save: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        let image = self.crop_and_flatten(rect);
        self.finished = true;
        self.core.update(cx, |core, cx| {
            core.complete_overlay_snapshot(rect, image, copy, save);
            cx.notify();
        });
        window.remove_window();
    }

    /// Handles the one-click capture of the hovered window/monitor target.
    fn complete_click_target(&mut self, rect: CaptureRect, window: &mut Window, cx: &mut Context<Self>) {
        match self.launch.purpose {
            CapturePurpose::PickGifRegion | CapturePurpose::PickScrollingRegion | CapturePurpose::ScreenRuler => {
                self.selection = Some(rect);
                self.lasso_points.clear();
                self.polygon_points.clear();
                self.drag_phase = DragPhase::Idle;
                cx.notify();
            }
            _ => self.finish_target(rect, window, cx),
        }
    }

    /// Starts a region drag, selection move/resize, or annotation stroke once past the click threshold.
    fn begin_drag(&mut self, origin_px: [f32; 2], p: [f32; 2], pos_screen: Point<Pixels>) {
        if self.selection.is_none() {
            if self.active_tool != AnnotationTool::Select && self.launch.purpose == CapturePurpose::SnapshotAnnotate {
                self.drag_phase = DragPhase::DrawingAnnotation;
                self.annot_start = Some(p);
                self.annot_current = Some(p);
                if matches!(self.active_tool, AnnotationTool::Freehand | AnnotationTool::Highlighter) {
                    self.freehand_points = vec![p];
                }
            } else {
                self.drag_phase = DragPhase::SelectingRegion;
                self.region_start = Some(origin_px);
                if self.region_shape == RegionShape::Freehand {
                    self.lasso_points = vec![p];
                }
                self.annot_doc.annotations.clear();
                self.annot_doc.next_step_number = 1;
            }
            return;
        }
        let Some(sel) = self.selection else { return };
        if self.active_tool == AnnotationTool::Select {
            let sel_screen = self.capture_rect_to_screen(sel);
            if let Some(sel_screen) = sel_screen {
                if let Some(handle) = hit_test_selection_handle(sel_screen, pos_screen) {
                    self.drag_phase = DragPhase::ResizingSelection(handle);
                    return;
                }
            }
            if let Some(idx) = self.annot_doc.hit_test(p[0], p[1]) {
                self.annot_doc.selected_index = Some(idx);
                self.annot_doc.checkpoint_undo();
                self.drag_phase = DragPhase::MovingAnnotation;
                self.move_last = Some(p);
            } else {
                let (vx, vy) = self.to_virtual(p);
                if sel.contains_point(vx, vy) {
                    self.drag_phase = DragPhase::MovingSelection;
                    self.move_sel_last = Some(p);
                } else {
                    self.drag_phase = DragPhase::SelectingRegion;
                    self.region_start = Some(origin_px);
                    self.annot_doc.annotations.clear();
                    self.annot_doc.next_step_number = 1;
                }
            }
        } else {
            self.drag_phase = DragPhase::DrawingAnnotation;
            self.annot_start = Some(p);
            self.annot_current = Some(p);
            if matches!(self.active_tool, AnnotationTool::Freehand | AnnotationTool::Highlighter) {
                self.freehand_points = vec![p];
            }
        }
    }

    /// Purposes that need no further input once the region drag is released.
    fn completes_on_drag_release(&self) -> bool {
        matches!(
            self.launch.purpose,
            CapturePurpose::OcrRegion
                | CapturePurpose::ScanQrRegion
                | CapturePurpose::SnapshotLight
                | CapturePurpose::PinRegion
                | CapturePurpose::PickVideoRegion
        )
    }

    fn left_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        window.focus(&self.focus_handle, cx);
        self.hover_pos = Some(event.position);
        self.shift_held = event.modifiers.shift;
        self.ctrl_held = event.modifiers.control;
        self.alt_held = event.modifiers.alt;
        if self.pending_text.is_some() || self.is_over_toolbar(event.position) {
            return;
        }
        self.press_pos = Some(event.position);
        self.press_px = self.to_pixel(event.position);
        cx.notify();
    }

    /// Moves the toolbars to the monitor under the pointer until the user starts working on one.
    fn follow_pointer_monitor(&mut self, pointer: Point<Pixels>) {
        if self.selection.is_some()
            || self.active_tool != AnnotationTool::Select
            || !self.polygon_points.is_empty()
            || !self.annot_doc.annotations.is_empty()
        {
            return;
        }
        let Some(pointer_pixel) = self.to_pixel(pointer) else { return };
        let (virtual_x, virtual_y) = self.to_virtual(pointer_pixel);
        if let Some(monitor) = self
            .launch
            .monitors
            .iter()
            .find(|monitor| monitor.rect.contains_point(virtual_x, virtual_y))
        {
            self.anchor_monitor = monitor.rect;
        }
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        self.hover_pos = Some(event.position);
        self.shift_held = event.modifiers.shift;
        self.ctrl_held = event.modifiers.control;
        self.alt_held = event.modifiers.alt;

        if self.drag_phase == DragPhase::Idle {
            if event.pressed_button == Some(MouseButton::Left) && self.pending_text.is_none() {
                if let (Some(press), Some(press_px), Some(p)) =
                    (self.press_pos, self.press_px, self.to_pixel(event.position))
                {
                    let dx = (event.position.x - press.x).as_f32();
                    let dy = (event.position.y - press.y).as_f32();
                    if (dx * dx + dy * dy).sqrt() >= 4.0 {
                        self.begin_drag(press_px, p, event.position);
                    }
                }
            } else if event.pressed_button.is_none() {
                self.follow_pointer_monitor(event.position);
            }
            cx.notify();
            return;
        }

        let Some(p) = self.to_pixel(event.position) else { return };
        match self.drag_phase {
            DragPhase::Idle => {}
            DragPhase::SelectingRegion => {
                if self.region_shape == RegionShape::Freehand {
                    let push = self.lasso_points.last().is_none_or(|last| {
                        let dx = p[0] - last[0];
                        let dy = p[1] - last[1];
                        dx * dx + dy * dy >= 6.0
                    });
                    if push {
                        self.lasso_points.push(p);
                    }
                    if let Some(bbox) = bounding_rect_from_points(
                        &self.lasso_points,
                        self.launch.virtual_rect.x,
                        self.launch.virtual_rect.y,
                    ) {
                        self.selection = Some(bbox);
                    }
                } else if let Some(press) = self.press_pos {
                    let dx = (event.position.x - press.x).as_f32();
                    let dy = (event.position.y - press.y).as_f32();
                    if (dx * dx + dy * dy).sqrt() >= 6.0 {
                        if let Some(start) = self.region_start {
                            let local = CaptureRect::from_points(
                                start[0].round() as i32,
                                start[1].round() as i32,
                                p[0].round() as i32,
                                p[1].round() as i32,
                            );
                            let vr = self.launch.virtual_rect;
                            let sel = CaptureRect::new(vr.x + local.x, vr.y + local.y, local.width, local.height);
                            self.selection = Some(sel);
                        }
                    }
                }
            }
            DragPhase::ResizingSelection(handle) => {
                if let Some(mut sel) = self.selection {
                    let (vx, vy) = self.to_virtual(p);
                    let mut left = sel.x;
                    let mut top = sel.y;
                    let mut right = sel.x + sel.width as i32;
                    let mut bottom = sel.y + sel.height as i32;
                    match handle {
                        SelectionHandle::NorthWest => {
                            left = vx.min(right - 8);
                            top = vy.min(bottom - 8);
                        }
                        SelectionHandle::NorthEast => {
                            right = vx.max(left + 8);
                            top = vy.min(bottom - 8);
                        }
                        SelectionHandle::SouthWest => {
                            left = vx.min(right - 8);
                            bottom = vy.max(top + 8);
                        }
                        SelectionHandle::SouthEast => {
                            right = vx.max(left + 8);
                            bottom = vy.max(top + 8);
                        }
                        SelectionHandle::North => {
                            top = vy.min(bottom - 8);
                        }
                        SelectionHandle::South => {
                            bottom = vy.max(top + 8);
                        }
                        SelectionHandle::West => {
                            left = vx.min(right - 8);
                        }
                        SelectionHandle::East => {
                            right = vx.max(left + 8);
                        }
                    }
                    sel.x = left;
                    sel.y = top;
                    sel.width = (right - left).max(8) as u32;
                    sel.height = (bottom - top).max(8) as u32;
                    self.selection = Some(sel);
                }
            }
            DragPhase::MovingSelection => {
                let cur = p;
                if let (Some(mut sel), Some(prev)) = (self.selection, self.move_sel_last) {
                    let dx = (cur[0] - prev[0]).round() as i32;
                    let dy = (cur[1] - prev[1]).round() as i32;
                    let vr = self.launch.virtual_rect;
                    let max_x = (vr.x + vr.width as i32 - sel.width as i32).max(vr.x);
                    let max_y = (vr.y + vr.height as i32 - sel.height as i32).max(vr.y);
                    sel.x = (sel.x + dx).clamp(vr.x, max_x);
                    sel.y = (sel.y + dy).clamp(vr.y, max_y);
                    self.selection = Some(sel);
                }
                self.move_sel_last = Some(cur);
            }
            DragPhase::MovingAnnotation => {
                if let (Some(idx), Some(prev)) = (self.annot_doc.selected_index, self.move_last) {
                    if let Some(ann) = self.annot_doc.annotations.get_mut(idx) {
                        ann.translate(p[0] - prev[0], p[1] - prev[1]);
                    }
                    self.move_last = Some(p);
                }
            }
            DragPhase::DrawingAnnotation => {
                self.annot_current = Some(p);
                if matches!(self.active_tool, AnnotationTool::Freehand | AnnotationTool::Highlighter) {
                    let push = self.freehand_points.last().is_none_or(|last| {
                        let dx = p[0] - last[0];
                        let dy = p[1] - last[1];
                        dx * dx + dy * dy >= 4.0
                    });
                    if push {
                        self.freehand_points.push(p);
                    }
                }
            }
        }
        cx.notify();
    }

    fn left_up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        let pos = event.position;
        self.hover_pos = Some(pos);
        self.shift_held = event.modifiers.shift;
        self.ctrl_held = event.modifiers.control;
        let press = self.press_pos.take();
        self.press_px = None;
        let phase = self.drag_phase;
        self.drag_phase = DragPhase::Idle;

        match phase {
            DragPhase::Idle => {
                if press.is_some() {
                    self.handle_click(pos, window, cx);
                }
            }
            DragPhase::SelectingRegion => {
                let tiny = press.is_some_and(|p| {
                    let dx = (pos.x - p.x).as_f32();
                    let dy = (pos.y - p.y).as_f32();
                    (dx * dx + dy * dy).sqrt() < 6.0
                });
                if tiny && self.active_tool == AnnotationTool::Select {
                    if let Some(p) = self.to_pixel(pos) {
                        let (vx, vy) = self.to_virtual(p);
                        let (_, target) = self.resolve_hover_target(vx, vy, self.shift_held, self.ctrl_held);
                        self.complete_click_target(target, window, cx);
                    }
                } else if self.completes_on_drag_release() {
                    if let Some(sel) = self.selection {
                        self.finish_target(sel, window, cx);
                    }
                }
            }
            DragPhase::DrawingAnnotation => {
                let start = self.annot_start.unwrap_or([0.0, 0.0]);
                let cur = self.annot_current.unwrap_or(start);
                let style = self.style.clone();
                if let Some(ann) = build_annotation_from_drag(
                    self.active_tool,
                    &style,
                    (start[0], start[1]),
                    (cur[0], cur[1]),
                    &self.freehand_points,
                    &self.annot_doc,
                ) {
                    self.annot_doc.push_annotation(ann);
                }
            }
            _ => {}
        }
        self.region_start = None;
        self.annot_start = None;
        self.annot_current = None;
        self.freehand_points.clear();
        self.move_last = None;
        self.move_sel_last = None;
        if !self.finished {
            cx.notify();
        }
    }

    fn handle_click(&mut self, pos: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.to_pixel(pos) else { return };
        let purpose = self.launch.purpose;
        if purpose == CapturePurpose::ColorPicker {
            let hex = self.pixel_hex_at(p);
            let _ = copy_text_to_clipboard(&hex);
            self.finished = true;
            self.core.update(cx, |core, cx| {
                core.complete_overlay_color_picked(hex);
                cx.notify();
            });
            window.remove_window();
            return;
        }
        if self.region_shape == RegionShape::Polygon
            && self.selection.is_none()
            && purpose == CapturePurpose::SnapshotAnnotate
        {
            self.polygon_points.push(p);
            return;
        }
        if self.selection.is_none() && self.active_tool == AnnotationTool::Select {
            let (vx, vy) = self.to_virtual(p);
            let (_, target) = self.resolve_hover_target(vx, vy, self.shift_held, self.ctrl_held);
            self.complete_click_target(target, window, cx);
            return;
        }
        if purpose == CapturePurpose::SnapshotAnnotate {
            match self.active_tool {
                AnnotationTool::Select => {
                    self.annot_doc.selected_index = self.annot_doc.hit_test(p[0], p[1]);
                }
                AnnotationTool::StepBadge => {
                    let num = self.annot_doc.next_step_number;
                    let color = self.style.effective_stroke_color();
                    self.annot_doc.push_annotation(Annotation::StepLabel {
                        x: p[0],
                        y: p[1],
                        label: format_step_value(num, self.style.step_style),
                        radius: (self.style.stroke_width * 2.5).max(14.0),
                        fill_color: color,
                        text_color: [255, 255, 255, 255],
                    });
                }
                AnnotationTool::Text | AnnotationTool::SpeechBalloon => {
                    let is_balloon = self.active_tool == AnnotationTool::SpeechBalloon;
                    self.pending_text = Some(PendingText { x: p[0], y: p[1], is_balloon });
                    self.text_value.borrow_mut().clear();
                    self.text_input.update(cx, |input, cx| input.set_value("", cx));
                    window.focus(&self.text_focus, cx);
                }
                AnnotationTool::Sticker => {
                    let color = self.style.effective_stroke_color();
                    self.annot_doc.push_annotation(Annotation::Sticker {
                        x: p[0],
                        y: p[1],
                        size: 48.0,
                        kind: self.style.sticker_kind,
                        color,
                    });
                }
                _ => {}
            }
        }
    }

    fn right_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        self.hover_pos = Some(event.position);
        if self.is_over_toolbar(event.position) {
            return;
        }
        if self.pending_text.is_some() {
            self.cancel_pending_text();
            cx.notify();
            return;
        }
        let vr = self.launch.virtual_rect;
        if self.region_shape == RegionShape::Polygon && self.polygon_points.len() >= 3 {
            if let Some(poly_rect) = bounding_rect_from_points(&self.polygon_points, vr.x, vr.y) {
                self.selection = Some(poly_rect);
                cx.notify();
                return;
            }
        }
        if self.selection.is_some() || !self.polygon_points.is_empty() {
            self.selection = None;
            self.lasso_points.clear();
            self.polygon_points.clear();
            self.annot_doc.annotations.clear();
            self.annot_doc.next_step_number = 1;
            self.drag_phase = DragPhase::Idle;
            self.press_pos = None;
            self.press_px = None;
            cx.notify();
        } else {
            self.cancel(window, cx);
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        let key = event.keystroke.key.to_ascii_lowercase();
        let ctrl = event.keystroke.modifiers.control;
        let shift = event.keystroke.modifiers.shift;

        if self.pending_text.is_some() {
            if key == "escape" {
                self.cancel_pending_text();
                cx.notify();
            }
            return;
        }
        if key == "escape" {
            self.cancel(window, cx);
            return;
        }
        if ctrl && key == "z" {
            if self.annot_doc.undo() {
                cx.notify();
            }
            return;
        }
        if ctrl && key == "y" {
            if self.annot_doc.redo() {
                cx.notify();
            }
            return;
        }
        if key == "delete" || key == "backspace" {
            if self.annot_doc.delete_selected() {
                cx.notify();
            }
            return;
        }
        if key == "c" && !ctrl {
            if let Some(p) = self.hover_pos.and_then(|pos| self.to_pixel(pos)) {
                let hex = self.pixel_hex_at(p);
                let _ = copy_text_to_clipboard(&hex);
            }
            return;
        }
        let step = if shift { 10 } else { 1 };
        let (dx, dy) = match key.as_str() {
            "left" => (-step, 0),
            "right" => (step, 0),
            "up" => (0, -step),
            "down" => (0, step),
            _ => (0, 0),
        };
        if (dx != 0 || dy != 0) && self.selection.is_some() {
            let vr = self.launch.virtual_rect;
            if let Some(sel) = self.selection.as_mut() {
                let max_x = (vr.x + vr.width as i32 - sel.width as i32).max(vr.x);
                let max_y = (vr.y + vr.height as i32 - sel.height as i32).max(vr.y);
                sel.x = (sel.x + dx).clamp(vr.x, max_x);
                sel.y = (sel.y + dy).clamp(vr.y, max_y);
            }
            cx.notify();
            return;
        }
        let purpose = self.launch.purpose;
        let target = self.selection.unwrap_or(self.anchor_monitor);
        if key == "enter" {
            match purpose {
                CapturePurpose::SnapshotAnnotate => self.finish_snapshot(target, true, true, window, cx),
                CapturePurpose::OcrRegion
                | CapturePurpose::ScanQrRegion
                | CapturePurpose::SnapshotLight
                | CapturePurpose::PinRegion
                | CapturePurpose::ScreenRuler
                | CapturePurpose::PickGifRegion
                | CapturePurpose::PickScrollingRegion
                | CapturePurpose::PickVideoRegion => self.finish_target(target, window, cx),
                CapturePurpose::ColorPicker => {}
            }
            return;
        }
        if ctrl && key == "c" {
            match purpose {
                CapturePurpose::SnapshotAnnotate => self.finish_snapshot(target, true, false, window, cx),
                CapturePurpose::ScreenRuler => self.finish_target(target, window, cx),
                _ => {}
            }
            return;
        }
        if ctrl && key == "s" && purpose == CapturePurpose::SnapshotAnnotate {
            self.finish_snapshot(target, true, true, window, cx);
        }
    }

    fn render_toolbars(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out: Vec<AnyElement> = Vec::new();
        let Some(anchor_screen) = self.capture_rect_to_screen(self.anchor_monitor) else {
            return out;
        };
        if self.drag_phase == DragPhase::SelectingRegion {
            return out;
        }
        let purpose = self.launch.purpose;
        let white = rgb_u8(255, 255, 255);
        let sink = Rc::clone(&self.toolbars);

        match purpose {
            CapturePurpose::SnapshotAnnotate => {
                // ---- Top-left Save bar ----
                let save_btn = dock_button(
                    "ov-save", "Save", palette, rgb_u8(22, 163, 74), rgb_u8(21, 128, 61), white,
                    rgb_u8(34, 180, 88), 68.0, 30.0, true,
                )
                .tooltip(text_tooltip(palette, "Save the region as a file and copy it (Enter)"))
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    let target = this.selection.unwrap_or(this.anchor_monitor);
                    this.finish_snapshot(target, true, true, window, cx);
                }));
                let copy_btn = dock_button(
                    "ov-copy", "Copy", palette, palette.accent, palette.accent, white,
                    palette.accent_hover(), 56.0, 30.0, false,
                )
                .tooltip(text_tooltip(palette, "Copy the region to the clipboard without saving a file (Ctrl+C)"))
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    let target = this.selection.unwrap_or(this.anchor_monitor);
                    this.finish_snapshot(target, true, false, window, cx);
                }));
                let pin_btn = dock_button(
                    "ov-pin", "Pin", palette, palette.card_bg, palette.card_border,
                    palette.text_primary, palette.hover_bg, 42.0, 30.0, false,
                )
                .tooltip(text_tooltip(palette, "Keep the region as an image on top of other windows"))
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    let target = this.selection.unwrap_or(this.anchor_monitor);
                    this.finish_as(CapturePurpose::PinRegion, target, window, cx);
                }));
                let ocr_btn = dock_button(
                    "ov-ocr", "OCR", palette, palette.card_bg, palette.card_border,
                    palette.text_primary, palette.hover_bg, 46.0, 30.0, false,
                )
                .tooltip(text_tooltip(palette, "Turn the text in the region into editable text"))
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    let target = this.selection.unwrap_or(this.anchor_monitor);
                    this.finish_as(CapturePurpose::OcrRegion, target, window, cx);
                }));
                let cancel_btn = dock_button(
                    "ov-cancel", "Cancel", palette, palette.card_bg, palette.card_border,
                    palette.text_primary, palette.hover_bg, 58.0, 30.0, false,
                )
                .tooltip(text_tooltip(palette, "Close without capturing (Esc)"))
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.cancel(window, cx);
                }));

                let save_bar = dock_shell(palette)
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .px(px(8.0))
                    .py(px(6.0))
                    .child(save_btn)
                    .child(copy_btn)
                    .child(pin_btn)
                    .child(ocr_btn)
                    .child(cancel_btn)
                    .child(track_bounds(Rc::clone(&sink)));
                out.push(
                    div()
                        .absolute()
                        .left(anchor_screen.left() + px(14.0))
                        .top(anchor_screen.top() + px(12.0))
                        .child(save_bar)
                        .into_any_element(),
                );

                // ---- Shape & fixed-preset strip ----
                let mut shape_bar = dock_shell(palette)
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(8.0));
                for shape in [
                    RegionShape::Rectangle,
                    RegionShape::Ellipse,
                    RegionShape::Freehand,
                    RegionShape::Polygon,
                ] {
                    let active = self.region_shape == shape;
                    shape_bar = shape_bar.child(
                        icon_chip(
                            format!("ov-shape-{:?}", shape),
                            shape.icon(),
                            shape.description(),
                            active,
                            true,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.region_shape = shape;
                            this.lasso_points.clear();
                            this.polygon_points.clear();
                            cx.notify();
                        })),
                    );
                }
                shape_bar = shape_bar
                    .child(sep_v(palette))
                    .child(
                        dock_button(
                            "ov-preset-720p", "1280×720", palette, palette.card_header_bg,
                            palette.card_border, palette.text_primary, palette.hover_bg, 58.0, 20.0, false,
                        )
                        .tooltip(text_tooltip(palette, "Select a region of exactly 1280×720 pixels"))
                        .text_size(px(11.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let a = this.anchor_monitor;
                            let vr = this.launch.virtual_rect;
                            let x = (a.x + (a.width as i32 - 1280) / 2).max(vr.x);
                            let y = (a.y + (a.height as i32 - 720) / 2).max(vr.y);
                            this.selection = Some(CaptureRect::new(
                                x,
                                y,
                                1280.min(a.width),
                                720.min(a.height),
                            ));
                            cx.notify();
                        })),
                    )
                    .child(track_bounds(Rc::clone(&sink)));
                out.push(
                    div()
                        .absolute()
                        .left(anchor_screen.left() + px(14.0))
                        .top(anchor_screen.top() + px(60.0))
                        .child(shape_bar)
                        .into_any_element(),
                );

                // ---- Top-center Edit Tools dock ----
                let mut row1 = div().flex().items_center().gap(px(5.0));
                let groups: [&[AnnotationTool]; 5] = [
                    &[AnnotationTool::Select],
                    &[
                        AnnotationTool::Rectangle,
                        AnnotationTool::Ellipse,
                        AnnotationTool::Line,
                        AnnotationTool::Arrow,
                        AnnotationTool::CurvedArrow,
                    ],
                    &[AnnotationTool::Freehand, AnnotationTool::Highlighter],
                    &[
                        AnnotationTool::Text,
                        AnnotationTool::SpeechBalloon,
                        AnnotationTool::StepBadge,
                        AnnotationTool::Sticker,
                    ],
                    &[
                        AnnotationTool::Blur,
                        AnnotationTool::Pixelate,
                        AnnotationTool::Spotlight,
                        AnnotationTool::Magnifier,
                        AnnotationTool::SmartEraser,
                    ],
                ];
                for (gi, group) in groups.iter().enumerate() {
                    if gi > 0 {
                        row1 = row1.child(sep_v(palette));
                    }
                    for &tool in group.iter() {
                        let active = self.active_tool == tool;
                        row1 = row1.child(
                            icon_chip(
                                format!("ov-tool-{:?}", tool),
                                AnnotationIcon::Tool(tool),
                                tool.description(),
                                active,
                                true,
                                palette,
                            )
                            .on_click(
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.active_tool = tool;
                                    cx.notify();
                                }),
                            ),
                        );
                    }
                }
                let can_undo = self.annot_doc.can_undo();
                let can_redo = self.annot_doc.can_redo();
                let undo_btn = icon_chip("ov-undo", AnnotationIcon::Undo, "Undo the last annotation (Ctrl+Z)", false, can_undo, palette).on_click(
                    cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        if this.annot_doc.undo() {
                            cx.notify();
                        }
                    }),
                );
                let redo_btn = icon_chip("ov-redo", AnnotationIcon::Redo, "Bring back the undone annotation (Ctrl+Y)", false, can_redo, palette).on_click(
                    cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        if this.annot_doc.redo() {
                            cx.notify();
                        }
                    }),
                );
                let del_btn = icon_chip("ov-del", AnnotationIcon::Delete, "Delete the selected annotation (Del)", false, can_undo, palette).on_click(
                    cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        if this.annot_doc.delete_selected() {
                            cx.notify();
                        }
                    }),
                );
                let clear_btn = icon_chip("ov-clear", AnnotationIcon::ClearAll, "Remove all annotations", false, can_undo, palette).on_click(
                    cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        if this.annot_doc.can_undo() {
                            this.annot_doc.clear_annotations();
                            cx.notify();
                        }
                    }),
                );
                row1 = row1
                    .child(sep_v(palette))
                    .child(undo_btn)
                    .child(redo_btn)
                    .child(del_btn)
                    .child(clear_btn);

                let mut row2 = div().flex().items_center().gap(px(6.0));
                for (idx, col) in EDITOR_COLORS.iter().enumerate() {
                    let col = *col;
                    let active = self.style.stroke_color == col;
                    row2 = row2.child(
                        color_swatch(format!("ov-color-{idx}"), col, active, palette)
                            .tooltip(text_tooltip(palette, format!("Draw in {}", EDITOR_COLOR_NAMES[idx].to_lowercase())))
                            .on_click(
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.style.stroke_color = col;
                                cx.notify();
                            }),
                        ),
                    );
                }
                row2 = row2
                    .child(sep_v(palette))
                    .child(icon_label("ov-width-icon", AnnotationIcon::StrokeWidth, "Line width", palette))
                    .child(stepper(
                        "ov-width",
                        format!("{:.0}", self.style.stroke_width),
                        palette,
                        {
                            let e = cx.entity();
                            move |_, cx| {
                                e.update(cx, |this, cx| {
                                    this.style.stroke_width = (this.style.stroke_width - 1.0).clamp(1.0, 20.0);
                                    cx.notify();
                                });
                            }
                        },
                        {
                            let e = cx.entity();
                            move |_, cx| {
                                e.update(cx, |this, cx| {
                                    this.style.stroke_width = (this.style.stroke_width + 1.0).clamp(1.0, 20.0);
                                    cx.notify();
                                });
                            }
                        },
                    ))
                    .child(
                        icon_chip("ov-fill", AnnotationIcon::Fill, "Fill new shapes with a light tint of the color", self.style.fill_color.is_some(), true, palette).on_click(
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.style.fill_color = if this.style.fill_color.is_some() {
                                    None
                                } else {
                                    let c = this.style.stroke_color;
                                    Some([c[0], c[1], c[2], 70])
                                };
                                cx.notify();
                            }),
                        ),
                    );

                if matches!(self.active_tool, AnnotationTool::Text | AnnotationTool::SpeechBalloon) {
                    row2 = row2
                        .child(sep_v(palette))
                        .child(icon_label("ov-font-icon", AnnotationIcon::Tool(AnnotationTool::Text), "Text size", palette))
                        .child(stepper(
                            "ov-font",
                            format!("{:.0}", self.style.font_size),
                            palette,
                            {
                                let e = cx.entity();
                                move |_, cx| {
                                    e.update(cx, |this, cx| {
                                        this.style.font_size = (this.style.font_size - 1.0).clamp(10.0, 56.0);
                                        cx.notify();
                                    });
                                }
                            },
                            {
                                let e = cx.entity();
                                move |_, cx| {
                                    e.update(cx, |this, cx| {
                                        this.style.font_size = (this.style.font_size + 1.0).clamp(10.0, 56.0);
                                        cx.notify();
                                    });
                                }
                            },
                        ))
                        .child(
                            icon_chip("ov-bold", AnnotationIcon::Bold, "Write new text in bold", self.style.bold, true, palette).on_click(
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.style.bold = !this.style.bold;
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(
                            icon_chip("ov-italic", AnnotationIcon::Italic, "Write new text in italics", self.style.italic, true, palette).on_click(
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.style.italic = !this.style.italic;
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(
                            icon_chip("ov-shadow", AnnotationIcon::Shadow, "Put a shadow behind new text", self.style.drop_shadow, true, palette).on_click(
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.style.drop_shadow = !this.style.drop_shadow;
                                    cx.notify();
                                }),
                            ),
                        );
                }
                if self.active_tool == AnnotationTool::StepBadge {
                    row2 = row2.child(sep_v(palette));
                    for st in [StepStyle::Numbers, StepStyle::UpperLetters, StepStyle::LowerLetters] {
                        let active = self.style.step_style == st;
                        row2 = row2.child(
                            icon_chip(
                                format!("ov-step-{:?}", st),
                                AnnotationIcon::Step(st),
                                step_description(st),
                                active,
                                true,
                                palette,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.style.step_style = st;
                                cx.notify();
                            })),
                        );
                    }
                }
                if self.active_tool == AnnotationTool::Sticker {
                    row2 = row2.child(sep_v(palette));
                    row2 = row2.child(
                        icon_chip(
                            "ov-sticker-kind",
                            AnnotationIcon::Sticker(self.style.sticker_kind),
                            "Switch to the next sticker",
                            false,
                            true,
                            palette,
                        )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                let all = StickerKind::all();
                                let idx = all
                                    .iter()
                                    .position(|k| *k == this.style.sticker_kind)
                                    .unwrap_or(0);
                                this.style.sticker_kind = all[(idx + 1) % all.len()];
                                cx.notify();
                            })),
                    );
                }
                row2 = row2
                    .child(sep_v(palette))
                    .child(icon_label("ov-alpha-icon", AnnotationIcon::Opacity, "Opacity", palette))
                    .child(stepper(
                        "ov-alpha",
                        format!("{}", self.style.opacity),
                        palette,
                        {
                            let e = cx.entity();
                            move |_, cx| {
                                e.update(cx, |this, cx| {
                                    this.style.opacity = this.style.opacity.saturating_sub(15).clamp(30, 255);
                                    cx.notify();
                                });
                            }
                        },
                        {
                            let e = cx.entity();
                            move |_, cx| {
                                e.update(cx, |this, cx| {
                                    this.style.opacity = this.style.opacity.saturating_add(15).clamp(30, 255);
                                    cx.notify();
                                });
                            }
                        },
                    ));
                if self.active_tool == AnnotationTool::Blur {
                    row2 = row2
                        .child(sep_v(palette))
                        .child(icon_label("ov-blur-icon", AnnotationIcon::Tool(AnnotationTool::Blur), "Blur strength", palette))
                        .child(stepper(
                            "ov-blur",
                            format!("{}", self.style.blur_radius),
                            palette,
                            {
                                let e = cx.entity();
                                move |_, cx| {
                                    e.update(cx, |this, cx| {
                                        this.style.blur_radius = this.style.blur_radius.saturating_sub(1).clamp(2, 24);
                                        cx.notify();
                                    });
                                }
                            },
                            {
                                let e = cx.entity();
                                move |_, cx| {
                                    e.update(cx, |this, cx| {
                                        this.style.blur_radius = this.style.blur_radius.saturating_add(1).clamp(2, 24);
                                        cx.notify();
                                    });
                                }
                            },
                        ));
                }
                if self.active_tool == AnnotationTool::Pixelate {
                    row2 = row2
                        .child(sep_v(palette))
                        .child(icon_label("ov-pixel-icon", AnnotationIcon::Tool(AnnotationTool::Pixelate), "Pixel size", palette))
                        .child(stepper(
                            "ov-pixel",
                            format!("{}", self.style.pixelate_block_size),
                            palette,
                            {
                                let e = cx.entity();
                                move |_, cx| {
                                    e.update(cx, |this, cx| {
                                        this.style.pixelate_block_size =
                                            this.style.pixelate_block_size.saturating_sub(1).clamp(4, 36);
                                        cx.notify();
                                    });
                                }
                            },
                            {
                                let e = cx.entity();
                                move |_, cx| {
                                    e.update(cx, |this, cx| {
                                        this.style.pixelate_block_size =
                                            this.style.pixelate_block_size.saturating_add(1).clamp(4, 36);
                                        cx.notify();
                                    });
                                }
                            },
                        ));
                }
                if self.active_tool == AnnotationTool::Magnifier {
                    row2 = row2
                        .child(sep_v(palette))
                        .child(icon_label("ov-zoom-icon", AnnotationIcon::Tool(AnnotationTool::Magnifier), "Magnification", palette))
                        .child(stepper(
                            "ov-zoom",
                            format!("{:.1}", self.style.magnifier_zoom),
                            palette,
                            {
                                let e = cx.entity();
                                move |_, cx| {
                                    e.update(cx, |this, cx| {
                                        this.style.magnifier_zoom = (this.style.magnifier_zoom - 0.5).clamp(1.5, 5.0);
                                        cx.notify();
                                    });
                                }
                            },
                            {
                                let e = cx.entity();
                                move |_, cx| {
                                    e.update(cx, |this, cx| {
                                        this.style.magnifier_zoom = (this.style.magnifier_zoom + 0.5).clamp(1.5, 5.0);
                                        cx.notify();
                                    });
                                }
                            },
                        ));
                }

                let tools_dock = dock_shell(palette)
                    .relative()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .px(px(12.0))
                    .py(px(7.0))
                    .child(row1)
                    .child(row2)
                    .child(track_bounds(Rc::clone(&sink)));
                out.push(
                    div()
                        .absolute()
                        .left(anchor_screen.left())
                        .top(anchor_screen.top() + px(12.0))
                        .w(anchor_screen.size.width)
                        .flex()
                        .justify_center()
                        .child(tools_dock)
                        .into_any_element(),
                );
            }
            CapturePurpose::PickGifRegion | CapturePurpose::PickScrollingRegion => {
                if self.selection.is_some() {
                    let label = if purpose == CapturePurpose::PickGifRegion {
                        "Start GIF Recording (Enter)"
                    } else {
                        "Start Scrolling Capture (Enter)"
                    };
                    let start_btn = dock_button(
                        "ov-pick-start",
                        label,
                        palette,
                        palette.danger,
                        palette.danger,
                        white,
                        mix(palette.danger, white, 0.12),
                        190.0,
                        28.0,
                        true,
                    )
                    .tooltip(text_tooltip(palette, "Use the selected region (Enter)"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        let sel = this.selection.unwrap_or(this.anchor_monitor);
                        this.finish_target(sel, window, cx);
                    }));
                    let reselect = dock_button(
                        "ov-pick-reselect",
                        "Re-select",
                        palette,
                        palette.card_bg,
                        palette.card_border,
                        palette.text_primary,
                        palette.hover_bg,
                        72.0,
                        28.0,
                        false,
                    )
                    .tooltip(text_tooltip(palette, "Discard this selection and select another region"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.selection = None;
                        this.lasso_points.clear();
                        this.polygon_points.clear();
                        this.annot_doc.annotations.clear();
                        cx.notify();
                    }));
                    let cancel_btn = dock_button(
                        "ov-pick-cancel",
                        "Cancel (Esc)",
                        palette,
                        palette.card_bg,
                        palette.card_border,
                        palette.text_primary,
                        palette.hover_bg,
                        92.0,
                        28.0,
                        false,
                    )
                    .tooltip(text_tooltip(palette, "Close without capturing (Esc)"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.cancel(window, cx);
                    }));
                    let dock = dock_shell(palette)
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .px(px(12.0))
                        .py(px(8.0))
                        .child(start_btn)
                        .child(reselect)
                        .child(cancel_btn)
                        .child(track_bounds(Rc::clone(&sink)));
                    out.push(
                        div()
                            .absolute()
                            .left(anchor_screen.left())
                            .top(anchor_screen.top() + px(12.0))
                            .w(anchor_screen.size.width)
                            .flex()
                            .justify_center()
                            .child(dock)
                            .into_any_element(),
                    );
                }
            }
            _ => {}
        }
        out
    }
}

impl Render for CaptureOverlayView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(debug_assertions)]
        RENDERED_FRAMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let palette = self.core.read(cx).palette.clone();
        let bounds_opt = self.canvas_bounds.get();
        if bounds_opt.is_none() {
            cx.notify();
        }
        if self.hover_pos.is_none() {
            self.hover_pos = Some(window.mouse_position());
        }
        let purpose = self.launch.purpose;
        let (iw, ih) = self.image_size();
        let vr = self.launch.virtual_rect;
        let anchor = self.anchor_monitor;

        // The toolbars register their bounds again while this frame is laid out, so test the
        // pointer against the previous frame before clearing them.
        let over_toolbar = self.hover_pos.is_some_and(|p| self.is_over_toolbar(p));
        self.toolbars.borrow_mut().clear();

        // Resolve the hovered window/monitor proposal when idle without a selection.
        let hovered: Option<(String, CaptureRect)> = if self.selection.is_none()
            && self.drag_phase == DragPhase::Idle
            && self.active_tool == AnnotationTool::Select
            && self.pending_text.is_none()
            && !over_toolbar
        {
            self.hover_pos.and_then(|pos| {
                let p = self.to_pixel(pos)?;
                let (vx, vy) = self.to_virtual(p);
                Some(self.resolve_hover_target(vx, vy, self.shift_held, self.ctrl_held))
            })
        } else {
            None
        };

        self.refresh_preview();
        let annotation_patch = self.preview.live_patch();
        let dim: Hsla = rgba_u8(0, 0, 0, 115).into();
        let cyan: Hsla = rgb_u8(56, 189, 248).into();
        let yellow: Hsla = rgb_u8(250, 204, 21).into();
        let white: Hsla = rgb_u8(255, 255, 255).into();

        let desktop_render = Arc::clone(&self.render_image);
        let desktop_img = Arc::clone(&self.launch.image);
        let preview_render = self.preview.settled_render();
        let selection_paint = self.selection;
        let hover_rect = hovered.as_ref().map(|(_, r)| *r);
        let active_tool = self.active_tool;
        let region_shape = self.region_shape;
        let lasso_points = self.lasso_points.clone();
        let polygon_points = self.polygon_points.clone();
        let hover_pos_px = self.hover_pos;
        let hover_canvas_px = self.hover_pos.and_then(|p| self.to_pixel(p));
        let show_loupe = purpose == CapturePurpose::ColorPicker
            || (self.selection.is_none()
                && self.active_tool == AnnotationTool::Select
                && self.drag_phase == DragPhase::Idle
                && !over_toolbar)
            || (self.drag_phase == DragPhase::SelectingRegion && self.alt_held);
        let ruler_active = purpose == CapturePurpose::ScreenRuler && self.selection.is_some();
        let bounds_cell = Rc::clone(&self.canvas_bounds);

        let canvas_element = canvas(
            move |bounds, _window, _cx| {
                bounds_cell.set(Some(bounds));
            },
            move |bounds, _, window, _cx| {
                let sx = bounds.size.width.as_f32() / iw;
                let sy = bounds.size.height.as_f32() / ih;
                let to_scr = |vx: f32, vy: f32| -> Point<Pixels> {
                    point(
                        bounds.left() + px((vx - vr.x as f32) * sx),
                        bounds.top() + px((vy - vr.y as f32) * sy),
                    )
                };
                let rect_scr = |r: CaptureRect| -> Bounds<Pixels> {
                    Bounds::new(
                        to_scr(r.x as f32, r.y as f32),
                        size(px(r.width as f32 * sx), px(r.height as f32 * sy)),
                    )
                };
                let to_scr_img = |p: [f32; 2]| -> Point<Pixels> { to_scr(vr.x as f32 + p[0], vr.y as f32 + p[1]) };

                // 1) Frozen desktop (or annotated preview when annotations exist).
                let img = preview_render.clone().unwrap_or_else(|| Arc::clone(&desktop_render));
                let _ = window.paint_image(bounds, bounds, Corners::default(), img, 0, false);
                if let Some(patch) = &annotation_patch {
                    patch.paint(window, bounds, (iw, ih));
                }

                // 2) Dim + proposal / selection chrome.
                if purpose != CapturePurpose::ColorPicker {
                    if let Some(sel) = selection_paint {
                        let sel_scr = rect_scr(sel);
                        paint_dim_around(window, bounds, sel_scr, dim);
                        if region_shape == RegionShape::Ellipse {
                            let center = sel_scr.center();
                            let rx = sel_scr.size.width.as_f32() * 0.5;
                            let ry = sel_scr.size.height.as_f32() * 0.5;
                            let mut pts = Vec::with_capacity(49);
                            for i in 0..48 {
                                let a = i as f32 / 48.0 * std::f32::consts::TAU;
                                pts.push(point(center.x + px(a.cos() * rx), center.y + px(a.sin() * ry)));
                            }
                            paint_polyline(window, &pts, true, 2.0, yellow);
                        } else if region_shape == RegionShape::Freehand && lasso_points.len() >= 2 {
                            let pts: Vec<Point<Pixels>> = lasso_points.iter().map(|p| to_scr_img(*p)).collect();
                            paint_polyline(window, &pts, true, 2.0, yellow);
                        } else if region_shape == RegionShape::Polygon && polygon_points.len() >= 2 {
                            let pts: Vec<Point<Pixels>> = polygon_points.iter().map(|p| to_scr_img(*p)).collect();
                            paint_polyline(window, &pts, true, 2.0, yellow);
                        }
                        // Crisp cyan border (2px).
                        window.paint_quad(gpui::quad(
                            sel_scr,
                            px(0.0),
                            Hsla::transparent_black(),
                            px(2.0),
                            cyan,
                            BorderStyle::Solid,
                        ));
                        // Corner handles.
                        let corners = [
                            sel_scr.origin,
                            point(sel_scr.right() - px(8.0), sel_scr.top()),
                            point(sel_scr.left(), sel_scr.bottom() - px(8.0)),
                            point(sel_scr.right() - px(8.0), sel_scr.bottom() - px(8.0)),
                        ];
                        for corner in corners {
                            let hb = Bounds::new(corner, size(px(8.0), px(8.0)));
                            window.paint_quad(gpui::quad(
                                hb,
                                px(1.0),
                                white,
                                px(1.5),
                                cyan,
                                BorderStyle::Solid,
                            ));
                        }
                        if ruler_active {
                            let a = sel_scr.origin;
                            let b = point(sel_scr.right(), sel_scr.bottom());
                            paint_polyline(window, &[a, b], false, 2.0, yellow);
                        }
                    } else if active_tool == AnnotationTool::Select {
                        if let Some(target) = hover_rect {
                            let t = rect_scr(target);
                            paint_dim_around(window, bounds, t, dim);
                            let glow = Bounds::new(
                                point(t.left() - px(2.5), t.top() - px(2.5)),
                                size(t.size.width + px(5.0), t.size.height + px(5.0)),
                            );
                            window.paint_quad(gpui::quad(
                                glow,
                                px(2.0),
                                Hsla::transparent_black(),
                                px(5.0),
                                rgba_u8(56, 189, 248, 70),
                                BorderStyle::Solid,
                            ));
                            let border = Bounds::new(
                                point(t.left() - px(1.25), t.top() - px(1.25)),
                                size(t.size.width + px(2.5), t.size.height + px(2.5)),
                            );
                            window.paint_quad(gpui::quad(
                                border,
                                px(2.0),
                                Hsla::transparent_black(),
                                px(2.5),
                                cyan,
                                BorderStyle::Solid,
                            ));
                            window.paint_quad(gpui::quad(
                                t,
                                px(0.0),
                                Hsla::transparent_black(),
                                px(1.0),
                                rgba_u8(255, 255, 255, 160),
                                BorderStyle::Solid,
                            ));
                        } else {
                            window.paint_quad(fill(bounds, dim));
                        }
                    }
                }

                // 3) In-progress polygon lasso line.
                if selection_paint.is_none()
                    && region_shape == RegionShape::Polygon
                    && !polygon_points.is_empty()
                {
                    let mut pts: Vec<Point<Pixels>> = polygon_points.iter().map(|p| to_scr_img(*p)).collect();
                    if let Some(hp) = hover_pos_px {
                        pts.push(hp);
                    }
                    if pts.len() >= 2 {
                        paint_polyline(window, &pts, false, 2.0, yellow);
                    }
                }

                // 4) Pixel loupe near the cursor.
                if show_loupe {
                    if let (Some(cursor), Some(pxs)) = (hover_pos_px, hover_canvas_px) {
                        let img_w = desktop_img.width();
                        let img_h = desktop_img.height();
                        let pxx = (pxs[0] as u32).min(img_w.saturating_sub(1));
                        let pyy = (pxs[1] as u32).min(img_h.saturating_sub(1));
                        let off_x = if cursor.x + px(140.0) < bounds.right() { 76.0 } else { -76.0 };
                        let off_y = if cursor.y - px(140.0) > bounds.top() { -76.0 } else { 76.0 };
                        let center = point(cursor.x + px(off_x), cursor.y + px(off_y));
                        let loupe = Bounds::new(
                            point(center.x - px(52.0), center.y - px(52.0)),
                            size(px(104.0), px(104.0)),
                        );
                        let bg = Bounds::new(
                            point(loupe.left() - px(3.0), loupe.top() - px(3.0)),
                            size(px(110.0), px(110.0)),
                        );
                        window.paint_quad(gpui::quad(
                            bg,
                            px(8.0),
                            rgb_u8(20, 22, 28),
                            px(0.0),
                            Hsla::transparent_black(),
                            BorderStyle::Solid,
                        ));
                        for dy in -6i32..=6 {
                            for dx in -6i32..=6 {
                                let sx_i = (pxx as i32 + dx).clamp(0, img_w as i32 - 1) as u32;
                                let sy_i = (pyy as i32 + dy).clamp(0, img_h as i32 - 1) as u32;
                                let p = desktop_img.get_pixel(sx_i, sy_i);
                                let cell = Bounds::new(
                                    point(
                                        loupe.left() + px((dx + 6) as f32 * 8.0),
                                        loupe.top() + px((dy + 6) as f32 * 8.0),
                                    ),
                                    size(px(8.0), px(8.0)),
                                );
                                window.paint_quad(fill(cell, rgb_u8(p[0], p[1], p[2])));
                            }
                        }
                        window.paint_quad(fill(
                            Bounds::new(point(loupe.left(), center.y - px(0.5)), size(px(104.0), px(1.0))),
                            cyan,
                        ));
                        window.paint_quad(fill(
                            Bounds::new(point(center.x - px(0.5), loupe.top()), size(px(1.0), px(104.0))),
                            cyan,
                        ));
                        let border = Bounds::new(
                            point(loupe.left() - px(2.0), loupe.top() - px(2.0)),
                            size(px(108.0), px(108.0)),
                        );
                        window.paint_quad(gpui::quad(
                            border,
                            px(6.0),
                            Hsla::transparent_black(),
                            px(2.0),
                            white,
                            BorderStyle::Solid,
                        ));
                    }
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full();

        let mut root = div()
            .relative()
            .size_full()
            .font_family("Inter")
            .bg(rgb_u8(8, 10, 14))
            .cursor(CursorStyle::Crosshair)
            .track_focus(&self.focus_handle)
            .key_context("CaptureOverlay")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.on_key_down(event, window, cx);
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, event: &MouseDownEvent, window, cx| {
                this.right_down(event, window, cx);
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, window, cx| {
                this.left_down(event, window, cx);
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                this.mouse_move(event, window, cx);
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, event: &MouseUpEvent, window, cx| {
                this.left_up(event, window, cx);
            }))
            .child(canvas_element);

        // Hover target proposal badge.
        if let (Some((label, trect)), Some(b)) = (hovered.as_ref(), bounds_opt) {
            if let Some(t) = self.capture_rect_to_screen(*trect) {
                let badge_text = format!("Click to capture · {}  ({}×{})", label, trect.width, trect.height);
                let badge_w = (badge_text.chars().count() as f32 * 6.8 + 20.0).clamp(210.0, 480.0);
                let anchor_s = self.capture_rect_to_screen(anchor).unwrap_or(b);
                let min_top_y = if t.top() < anchor_s.top() + px(106.0)
                    && (t.left() - anchor_s.left()).as_f32().abs() < anchor_s.size.width.as_f32()
                {
                    anchor_s.top() + px(108.0)
                } else {
                    t.top() + px(10.0)
                };
                let min_x = b.left() + px(10.0);
                let max_x = (b.right() - px(badge_w + 10.0)).max(min_x);
                let x = (t.left() + px(12.0)).clamp(min_x, max_x);
                let min_y = b.top() + px(10.0);
                let max_y = (b.bottom() - px(36.0)).max(min_y);
                let y = min_top_y.clamp(min_y, max_y);
                root = root.child(
                    div()
                        .absolute()
                        .left(x)
                        .top(y)
                        .h(px(24.0))
                        .px(px(10.0))
                        .flex()
                        .items_center()
                        .rounded(px(12.0))
                        .bg(rgba_u8(15, 18, 26, 226))
                        .border_1()
                        .border_color(rgb_u8(56, 189, 248))
                        .text_size(px(11.5))
                        .text_color(rgb_u8(255, 255, 255))
                        .child(badge_text),
                );
            }
        }

        // Loupe hex label.
        if show_loupe {
            if let (Some(cursor), Some(b), Some(pxs)) = (self.hover_pos, bounds_opt, hover_canvas_px) {
                let hex = self.pixel_hex_at(pxs);
                let off_x = if cursor.x + px(140.0) < b.right() { 76.0 } else { -76.0 };
                let off_y = if cursor.y - px(140.0) > b.top() { -76.0 } else { 76.0 };
                let cx_l = cursor.x.as_f32() + off_x;
                let cy_l = cursor.y.as_f32() + off_y + 52.0 + 14.0 - 7.0;
                root = root.child(
                    div()
                        .absolute()
                        .left(px(cx_l - 40.0))
                        .top(px(cy_l))
                        .w(px(80.0))
                        .flex()
                        .justify_center()
                        .font_family("Roboto Mono")
                        .text_size(px(11.0))
                        .text_color(rgb_u8(255, 255, 255))
                        .child(hex),
                );
            }
        }

        // Bottom-left coordinate / hint HUD.
        if let (Some(pxs), Some(b)) = (hover_canvas_px, bounds_opt) {
            let img_w = self.launch.image.width();
            let img_h = self.launch.image.height();
            let pxx = (pxs[0] as u32).min(img_w.saturating_sub(1));
            let pyy = (pxs[1] as u32).min(img_h.saturating_sub(1));
            let rgbp = self.launch.image.get_pixel(pxx, pyy);
            let hex = format!("#{:02X}{:02X}{:02X}", rgbp[0], rgbp[1], rgbp[2]);
            let hud_text = if purpose == CapturePurpose::ColorPicker {
                format!(
                    "Screen Color Picker · Click to copy {hex} · rgb({}, {}, {}) · Esc: cancel  |  X: {}  Y: {}",
                    rgbp[0],
                    rgbp[1],
                    rgbp[2],
                    vr.x + pxx as i32,
                    vr.y + pyy as i32
                )
            } else if let Some(sel) = self.selection {
                format!(
                    "X: {}  Y: {}  W: {}  H: {}   |   Arrows: nudge · Right-click: clear   |   {} (C)",
                    sel.x, sel.y, sel.width, sel.height, hex
                )
            } else {
                format!(
                    "Click to capture window/screen · Shift: full monitor · Drag: region · Right-click/Esc: cancel  |  X: {}  Y: {}  {} (C)",
                    vr.x + pxx as i32,
                    vr.y + pyy as i32,
                    hex
                )
            };
            let anchor_s = self.capture_rect_to_screen(anchor).unwrap_or(b);
            root = root.child(
                div()
                    .absolute()
                    .left(anchor_s.left() + px(14.0))
                    .top(anchor_s.bottom() - px(38.0))
                    .h(px(24.0))
                    .px(px(10.0))
                    .flex()
                    .items_center()
                    .rounded(px(6.0))
                    .bg(rgba_u8(15, 17, 22, 224))
                    .border_1()
                    .border_color(rgba_u8(255, 255, 255, 40))
                    .font_family("Roboto Mono")
                    .text_size(px(11.5))
                    .text_color(rgb_u8(255, 255, 255))
                    .child(hud_text),
            );
        }

        // Inline text prompt for the Text / Speech Balloon tools.
        if let Some(pending) = self.pending_text.clone() {
            if let Some(b) = bounds_opt {
                let sx = b.size.width.as_f32() / iw;
                let sy = b.size.height.as_f32() / ih;
                let raw_x = b.left().as_f32() + pending.x * sx;
                let raw_y = b.top().as_f32() + pending.y * sy;
                let x = raw_x.clamp(b.left().as_f32(), (b.right().as_f32() - 380.0).max(b.left().as_f32()));
                let y = raw_y.clamp(b.top().as_f32(), (b.bottom().as_f32() - 48.0).max(b.top().as_f32()));
                let input = self.text_input.clone();
                let add_btn = dock_button(
                    "ov-text-add", "Add", &palette, palette.accent, palette.accent,
                    rgb_u8(255, 255, 255), palette.accent_hover(), 44.0, 26.0, true,
                )
                .tooltip(text_tooltip(&palette, "Place the text on the image (Enter)"))
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.commit_pending_text(None);
                    cx.notify();
                }));
                let cancel_btn = dock_button(
                    "ov-text-cancel", "Cancel", &palette, palette.card_bg, palette.card_border,
                    palette.text_primary, palette.hover_bg, 56.0, 26.0, false,
                )
                .tooltip(text_tooltip(&palette, "Discard the text (Esc)"))
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.cancel_pending_text();
                    cx.notify();
                }));
                root = root.child(
                    div()
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .p(px(8.0))
                        .rounded(px(6.0))
                        .bg(palette.card_bg)
                        .border(px(1.5))
                        .border_color(palette.accent)
                        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                            cx.stop_propagation();
                        }))
                        .child(div().w(px(220.0)).child(input))
                        .child(add_btn)
                        .child(cancel_btn),
                );
            }
        }

        // Floating overlay toolbars.
        let toolbars = self.render_toolbars(&palette, cx);
        for tb in toolbars {
            root = root.child(tb);
        }

        root.into_any_element()
    }
}

// ---------------------------------------------------------------------------
// Geometry & painting helpers
// ---------------------------------------------------------------------------

fn truncate_title(title: &str, max_chars: usize) -> String {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return "Untitled window".to_string();
    }
    let count = trimmed.chars().count();
    if count <= max_chars {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn hit_test_selection_handle(sel_screen: Bounds<Pixels>, pos: Point<Pixels>) -> Option<SelectionHandle> {
    let tol = px(8.0);
    let near = |pt: Point<Pixels>| -> bool {
        let dx = (pt.x - pos.x).as_f32();
        let dy = (pt.y - pos.y).as_f32();
        (dx * dx + dy * dy).sqrt() <= tol.as_f32()
    };
    let left = sel_screen.left();
    let right = sel_screen.right();
    let top = sel_screen.top();
    let bottom = sel_screen.bottom();
    let cx = sel_screen.center().x;
    let cy = sel_screen.center().y;
    if near(point(left, top)) {
        return Some(SelectionHandle::NorthWest);
    }
    if near(point(right, top)) {
        return Some(SelectionHandle::NorthEast);
    }
    if near(point(left, bottom)) {
        return Some(SelectionHandle::SouthWest);
    }
    if near(point(right, bottom)) {
        return Some(SelectionHandle::SouthEast);
    }
    let within_x = pos.x >= left + tol && pos.x <= right - tol;
    if near(point(cx, top)) || ((pos.y - top).as_f32().abs() <= tol.as_f32() && within_x) {
        return Some(SelectionHandle::North);
    }
    if near(point(cx, bottom)) || ((pos.y - bottom).as_f32().abs() <= tol.as_f32() && within_x) {
        return Some(SelectionHandle::South);
    }
    let within_y = pos.y >= top + tol && pos.y <= bottom - tol;
    if near(point(left, cy)) || ((pos.x - left).as_f32().abs() <= tol.as_f32() && within_y) {
        return Some(SelectionHandle::West);
    }
    if near(point(right, cy)) || ((pos.x - right).as_f32().abs() <= tol.as_f32() && within_y) {
        return Some(SelectionHandle::East);
    }
    None
}

fn bounding_rect_from_points(pts: &[[f32; 2]], virt_x: i32, virt_y: i32) -> Option<CaptureRect> {
    if pts.len() < 2 {
        return None;
    }
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;
    for &[px, py] in pts {
        min_x = min_x.min(px);
        min_y = min_y.min(py);
        max_x = max_x.max(px);
        max_y = max_y.max(py);
    }
    let w = (max_x - min_x).round().max(4.0) as u32;
    let h = (max_y - min_y).round().max(4.0) as u32;
    Some(CaptureRect::new(
        virt_x + min_x.floor() as i32,
        virt_y + min_y.floor() as i32,
        w,
        h,
    ))
}

fn mask_image_to_shape(img: &mut image::RgbaImage, shape: RegionShape, poly_local: &[[f32; 2]]) {
    let w = img.width();
    let h = img.height();
    match shape {
        RegionShape::Rectangle => {}
        RegionShape::Ellipse => {
            let rx = (w as f32 * 0.5).max(1.0);
            let ry = (h as f32 * 0.5).max(1.0);
            for y in 0..h {
                let dy = (y as f32 + 0.5 - ry) / ry;
                for x in 0..w {
                    let dx = (x as f32 + 0.5 - rx) / rx;
                    if dx * dx + dy * dy > 1.0 {
                        img.put_pixel(x, y, image::Rgba([0, 0, 0, 0]));
                    }
                }
            }
        }
        RegionShape::Freehand | RegionShape::Polygon => {
            if poly_local.len() < 3 {
                return;
            }
            for y in 0..h {
                let py = y as f32 + 0.5;
                for x in 0..w {
                    let px = x as f32 + 0.5;
                    if !point_in_polygon(px, py, poly_local) {
                        img.put_pixel(x, y, image::Rgba([0, 0, 0, 0]));
                    }
                }
            }
        }
    }
}

fn point_in_polygon(px: f32, py: f32, poly: &[[f32; 2]]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let xi = poly[i][0];
        let yi = poly[i][1];
        let xj = poly[j][0];
        let yj = poly[j][1];
        let intersect =
            ((yi > py) != (yj > py)) && (px < (xj - xi) * (py - yi) / ((yj - yi) + 1e-6) + xi);
        if intersect {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn paint_dim_around(window: &mut Window, outer: Bounds<Pixels>, inner: Bounds<Pixels>, dim: Hsla) {
    let clamped = inner.intersect(&outer);
    if clamped.size.width <= px(0.0) || clamped.size.height <= px(0.0) {
        window.paint_quad(fill(outer, dim));
        return;
    }
    let top_h = (clamped.top() - outer.top()).max(px(0.0));
    let bottom_h = (outer.bottom() - clamped.bottom()).max(px(0.0));
    let left_w = (clamped.left() - outer.left()).max(px(0.0));
    let right_w = (outer.right() - clamped.right()).max(px(0.0));
    window.paint_quad(fill(Bounds::new(outer.origin, size(outer.size.width, top_h)), dim));
    window.paint_quad(fill(
        Bounds::new(point(outer.left(), clamped.bottom()), size(outer.size.width, bottom_h)),
        dim,
    ));
    window.paint_quad(fill(
        Bounds::new(point(outer.left(), clamped.top()), size(left_w, clamped.size.height)),
        dim,
    ));
    window.paint_quad(fill(
        Bounds::new(point(clamped.right(), clamped.top()), size(right_w, clamped.size.height)),
        dim,
    ));
}

fn paint_polyline(
    window: &mut Window,
    points: &[Point<Pixels>],
    closed: bool,
    width: f32,
    color: Hsla,
) {
    if points.len() < 2 {
        return;
    }
    let mut builder = PathBuilder::stroke(px(width)).with_style(gpui::PathStyle::Stroke(
        gpui::StrokeOptions {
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

// ---------------------------------------------------------------------------
// Toolbar widgets
// ---------------------------------------------------------------------------

fn dock_shell(palette: &AppPalette) -> Div {
    div()
        .rounded(px(10.0))
        .bg(palette.toolbar_bg)
        .border_1()
        .border_color(palette.toolbar_border)
}

fn sep_v(palette: &AppPalette) -> Div {
    div().w(px(1.0)).h(px(18.0)).flex_none().bg(palette.card_border)
}

fn track_bounds(sink: Rc<RefCell<Vec<Bounds<Pixels>>>>) -> impl IntoElement {
    canvas(
        move |bounds, _, _| {
            sink.borrow_mut().push(bounds);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .left(px(0.0))
    .top(px(0.0))
    .size_full()
}

#[allow(clippy::too_many_arguments)]
fn dock_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    palette: &AppPalette,
    fill: Rgba,
    border: Rgba,
    fg: Rgba,
    hover_fill: Rgba,
    min_w: f32,
    height: f32,
    bold: bool,
) -> Stateful<Div> {
    let hover_border = mix(border, palette.text_primary, 0.25);
    let mut btn = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(height))
        .min_w(px(min_w))
        .px(px(8.0))
        .flex_none()
        .rounded(px(6.0))
        .bg(fill)
        .border_1()
        .border_color(border)
        .text_size(px(12.0))
        .text_color(fg)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_fill).border_color(hover_border));
    if bold {
        btn = btn.font_weight(FontWeight::SEMIBOLD);
    }
    btn.child(label.into())
}

fn step_description(step_style: StepStyle) -> &'static str {
    match step_style {
        StepStyle::Numbers => "Count step badges 1, 2, 3",
        StepStyle::UpperLetters => "Count step badges A, B, C",
        StepStyle::LowerLetters => "Count step badges a, b, c",
    }
}

fn color_swatch(id: String, rgba: [u8; 4], active: bool, palette: &AppPalette) -> Stateful<Div> {
    let ring = if active { palette.accent } else { rgba_u8(0, 0, 0, 0) };
    div()
        .id(SharedString::from(id))
        .flex()
        .items_center()
        .justify_center()
        .size(px(21.0))
        .flex_none()
        .rounded_full()
        .border(px(2.0))
        .border_color(ring)
        .cursor_pointer()
        .child(
            div()
                .size(px(15.0))
                .rounded_full()
                .bg(rgb_u8(rgba[0], rgba[1], rgba[2]))
                .border_1()
                .border_color(palette.card_border),
        )
}

impl Focusable for CaptureOverlayView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
