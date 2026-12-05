use crate::capture::{
    copy_text_to_clipboard, get_child_control_rect_at, CaptureRect, MonitorInfo, WindowInfo,
};
use crate::editor::{rasterize_annotations, Annotation, AnnotationStyle, AnnotationTool, EditorDocument};
use crate::ui::editor_canvas::{
    build_in_progress_annotation, paint_annotations_preview_with_effects, render_editor_save_bar,
    render_editor_tools_bar, PendingTextBox, ToolbarCommand,
};
use crate::ui::theme::{with_usage_tip, AppPalette};
use egui::{
    Align2, Area, Color32, ColorImage, CornerRadius, FontId, Id, Order, Pos2, Rect, RichText,
    Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Vec2,
};
use image::RgbaImage;
use std::collections::HashMap;

/// Purpose of the fullscreen desktop region overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureOverlayPurpose {
    SnapshotAnnotate,
    SnapshotLight,
    PinRegion,
    OcrRegion,
    ScanQrRegion,
    ScreenRuler,
    ColorPicker,
    PickVideoRegion,
    PickGifRegion,
    PickScrollingRegion,
    PickAutoCaptureRegion,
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
    /// Short button label.
    pub fn label(self) -> &'static str {
        match self {
            RegionShape::Rectangle => "Rect",
            RegionShape::Ellipse => "Ellipse",
            RegionShape::Freehand => "Freehand",
            RegionShape::Polygon => "Polygon",
        }
    }
}

/// Outcome returned when the user completes or cancels the fullscreen overlay.
pub enum OverlayOutcome {
    None,
    Cancelled,
    SnapshotCompleted {
        image: RgbaImage,
        copy_to_clipboard: bool,
        save_to_file: bool,
    },
    PinImage(RgbaImage),
    OcrRegionImage(RgbaImage),
    QrRegionImage(RgbaImage),
    RulerMeasured(String),
    ColorPicked(String),
    StartVideoRegion(CaptureRect),
    StartGifRegion(CaptureRect),
    StartScrollingRegion(CaptureRect),
    StartAutoCapture(CaptureRect),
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

/// Fullscreen ShareX-style region selection + live annotation overlay.
pub struct CaptureOverlayState {
    pub virtual_rect: CaptureRect,
    pub purpose: CaptureOverlayPurpose,
    pub last_completed_rect: Option<CaptureRect>,
    desktop_image: RgbaImage,
    desktop_texture: TextureHandle,
    loupe_texture: TextureHandle,
    last_loupe_px: Option<(u32, u32)>,
    last_hover_query: Option<(i32, i32, bool, bool)>,
    monitors: Vec<MonitorInfo>,
    windows: Vec<WindowInfo>,
    anchor_monitor: CaptureRect,
    hovered_target: Option<(String, CaptureRect)>,
    selection: Option<CaptureRect>,
    region_shape: RegionShape,
    lasso_points: Vec<[f32; 2]>,
    polygon_points: Vec<[f32; 2]>,
    drag_phase: DragPhase,
    region_start: Option<Pos2>,
    click_start_screen: Option<Pos2>,
    annot_doc: EditorDocument,
    active_tool: AnnotationTool,
    style: AnnotationStyle,
    annot_start: Option<[f32; 2]>,
    annot_current: Option<[f32; 2]>,
    freehand_points: Vec<[f32; 2]>,
    move_last_pos: Option<[f32; 2]>,
    move_sel_last_px: Option<[i32; 2]>,
    pending_text: Option<PendingTextBox>,
    copied_color_hint: Option<String>,
    effect_cache: HashMap<String, TextureHandle>,
}

impl CaptureOverlayState {
    /// Initializes the overlay with a frozen screenshot of the entire virtual desktop.
    pub fn new(
        ctx: &egui::Context,
        virtual_rect: CaptureRect,
        desktop_image: RgbaImage,
        monitors: Vec<MonitorInfo>,
        windows: Vec<WindowInfo>,
        cursor_pos: Option<(i32, i32)>,
        purpose: CaptureOverlayPurpose,
    ) -> Self {
        let color_img = ColorImage::from_rgba_unmultiplied(
            [desktop_image.width() as usize, desktop_image.height() as usize],
            desktop_image.as_raw(),
        );
        let desktop_texture = ctx.load_texture("overlay_desktop", color_img, TextureOptions::NEAREST);
        let loupe_init = ColorImage::new([13, 13], Color32::from_rgb(20, 22, 28));
        let loupe_texture = ctx.load_texture("overlay_loupe", loupe_init, TextureOptions::NEAREST);
        let annot_doc = EditorDocument::new(RgbaImage::new(2, 2));
        let anchor_monitor = cursor_pos
            .and_then(|(cx, cy)| monitors.iter().find(|m| m.rect.contains_point(cx, cy)))
            .or_else(|| monitors.iter().find(|m| m.is_primary))
            .or_else(|| monitors.first())
            .map(|m| m.rect)
            .unwrap_or(virtual_rect);
        Self {
            virtual_rect,
            purpose,
            last_completed_rect: None,
            desktop_image,
            desktop_texture,
            loupe_texture,
            last_loupe_px: None,
            last_hover_query: None,
            monitors,
            windows,
            anchor_monitor,
            hovered_target: None,
            selection: None,
            region_shape: RegionShape::Rectangle,
            lasso_points: Vec::new(),
            polygon_points: Vec::new(),
            drag_phase: DragPhase::Idle,
            region_start: None,
            click_start_screen: None,
            annot_doc,
            active_tool: AnnotationTool::Select,
            style: AnnotationStyle::default(),
            annot_start: None,
            annot_current: None,
            freehand_points: Vec::new(),
            move_last_pos: None,
            move_sel_last_px: None,
            pending_text: None,
            copied_color_hint: None,
            effect_cache: HashMap::new(),
        }
    }

    fn resolve_hover_target(
        &self,
        vx: i32,
        vy: i32,
        shift_held: bool,
        ctrl_held: bool,
    ) -> (String, CaptureRect) {
        if ctrl_held {
            if let Some((lbl, r)) = get_child_control_rect_at(vx, vy) {
                return (truncate_title(&lbl, 44), r);
            }
        }
        if !shift_held {
            if let Some(win) = self.windows.iter().find(|w| w.rect.contains_point(vx, vy)) {
                return (truncate_title(&win.title, 44), win.rect);
            }
        }
        if let Some(mon) = self.monitors.iter().find(|m| m.rect.contains_point(vx, vy)) {
            return (format!("Screen {}", mon.index + 1), mon.rect);
        }
        ("Desktop".to_string(), self.anchor_monitor)
    }

    fn complete_capture_rect(&mut self, rect: CaptureRect) -> OverlayOutcome {
        self.last_completed_rect = Some(rect);
        match self.purpose {
            CaptureOverlayPurpose::SnapshotAnnotate | CaptureOverlayPurpose::SnapshotLight => {
                OverlayOutcome::SnapshotCompleted {
                    image: self.crop_and_flatten(rect),
                    copy_to_clipboard: true,
                    save_to_file: true,
                }
            }
            CaptureOverlayPurpose::PinRegion => {
                OverlayOutcome::PinImage(self.crop_and_flatten(rect))
            }
            CaptureOverlayPurpose::OcrRegion => {
                OverlayOutcome::OcrRegionImage(self.crop_and_flatten(rect))
            }
            CaptureOverlayPurpose::ScanQrRegion => {
                OverlayOutcome::QrRegionImage(self.crop_and_flatten(rect))
            }
            CaptureOverlayPurpose::ScreenRuler => {
                let diag = ((rect.width as f64).hypot(rect.height as f64)).max(0.0);
                let angle = (rect.height as f64).atan2(rect.width as f64).to_degrees();
                let cm = diag / 96.0 * 2.54;
                let inches = diag / 96.0;
                let summary = format!(
                    "X: {}, Y: {}, W: {} px, H: {} px, Dist: {:.1} px ({:.2} cm / {:.2} in), Angle: {:.1}°",
                    rect.x, rect.y, rect.width, rect.height, diag, cm, inches, angle
                );
                let _ = copy_text_to_clipboard(&summary);
                OverlayOutcome::RulerMeasured(summary)
            }
            CaptureOverlayPurpose::ColorPicker => OverlayOutcome::Cancelled,
            CaptureOverlayPurpose::PickVideoRegion => OverlayOutcome::StartVideoRegion(rect),
            CaptureOverlayPurpose::PickGifRegion => OverlayOutcome::StartGifRegion(rect),
            CaptureOverlayPurpose::PickScrollingRegion => {
                OverlayOutcome::StartScrollingRegion(rect)
            }
            CaptureOverlayPurpose::PickAutoCaptureRegion => OverlayOutcome::StartAutoCapture(rect),
        }
    }

    /// Renders the fullscreen overlay, magnifier loupe, selection handles, and live ShareX toolbar.
    pub fn render(
        &mut self,
        ctx: &egui::Context,
        palette: &AppPalette,
        video_countdown_secs: &mut u32,
    ) -> OverlayOutcome {
        let mut outcome = OverlayOutcome::None;

        let (
            esc,
            enter,
            copy_shortcut,
            undo,
            redo,
            del,
            copy_hex,
            shift_held,
            alt_held,
            ctrl_held,
            hover_pos,
            right_clicked,
            arrow_delta,
        ) = ctx.input(|i| {
            let step = if i.modifiers.shift { 10 } else { 1 };
            let mut dx = 0i32;
            let mut dy = 0i32;
            if i.key_pressed(egui::Key::ArrowLeft) {
                dx -= step;
            }
            if i.key_pressed(egui::Key::ArrowRight) {
                dx += step;
            }
            if i.key_pressed(egui::Key::ArrowUp) {
                dy -= step;
            }
            if i.key_pressed(egui::Key::ArrowDown) {
                dy += step;
            }
            (
                i.key_pressed(egui::Key::Escape),
                i.key_pressed(egui::Key::Enter),
                i.modifiers.ctrl && i.key_pressed(egui::Key::C),
                i.modifiers.ctrl && i.key_pressed(egui::Key::Z),
                i.modifiers.ctrl && i.key_pressed(egui::Key::Y),
                i.key_pressed(egui::Key::Delete),
                !i.modifiers.ctrl && i.key_pressed(egui::Key::C),
                i.modifiers.shift,
                i.modifiers.alt,
                i.modifiers.ctrl,
                i.pointer.hover_pos(),
                i.pointer.secondary_clicked(),
                (dx, dy),
            )
        });

        if esc && self.pending_text.is_none() {
            return OverlayOutcome::Cancelled;
        }
        if self.pending_text.is_none() && (arrow_delta.0 != 0 || arrow_delta.1 != 0) {
            if let Some(ref mut sel) = self.selection {
                let max_x = (self.virtual_rect.x + self.virtual_rect.width as i32
                    - sel.width as i32)
                    .max(self.virtual_rect.x);
                let max_y = (self.virtual_rect.y + self.virtual_rect.height as i32
                    - sel.height as i32)
                    .max(self.virtual_rect.y);
                sel.x = (sel.x + arrow_delta.0).clamp(self.virtual_rect.x, max_x);
                sel.y = (sel.y + arrow_delta.1).clamp(self.virtual_rect.y, max_y);
            }
        }
        if undo {
            self.annot_doc.undo();
        }
        if redo {
            self.annot_doc.redo();
        }
        if del && self.pending_text.is_none() {
            self.annot_doc.delete_selected();
        }

        let screen_rect = ctx.screen_rect();
        let img_w = self.desktop_image.width().max(1) as f32;
        let img_h = self.desktop_image.height().max(1) as f32;
        let scale_x = img_w / screen_rect.width().max(1.0);
        let scale_y = img_h / screen_rect.height().max(1.0);

        let to_pixel = |pos: Pos2| -> [f32; 2] {
            [
                ((pos.x - screen_rect.min.x) * scale_x).clamp(0.0, img_w),
                ((pos.y - screen_rect.min.y) * scale_y).clamp(0.0, img_h),
            ]
        };
        let to_screen = |px: f32, py: f32| -> Pos2 {
            Pos2::new(
                screen_rect.min.x + px / scale_x,
                screen_rect.min.y + py / scale_y,
            )
        };
        let virt_x = self.virtual_rect.x;
        let virt_y = self.virtual_rect.y;
        let capture_rect_to_screen = |r: CaptureRect| -> Rect {
            Rect::from_min_max(
                to_screen((r.x - virt_x) as f32, (r.y - virt_y) as f32),
                to_screen(
                    (r.x - virt_x + r.width as i32) as f32,
                    (r.y - virt_y + r.height as i32) as f32,
                ),
            )
        };
        let anchor_screen = capture_rect_to_screen(self.anchor_monitor);

        // Background desktop layer
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let resp = ui.allocate_rect(screen_rect, Sense::click_and_drag());
                let painter = ui.painter_at(screen_rect);
                painter.image(
                    self.desktop_texture.id(),
                    screen_rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );

                // Detect hover over floating Foreground/Tooltip toolbars only (ignore CentralPanel)
                let pointer_over_toolbar = hover_pos.is_some_and(|pos| {
                    ctx.layer_id_at(pos)
                        .is_some_and(|l| l.order == Order::Foreground || l.order == Order::Tooltip)
                });

                if right_clicked && !pointer_over_toolbar && self.pending_text.is_none() {
                    if self.region_shape == RegionShape::Polygon && self.polygon_points.len() >= 3 {
                        if let Some(poly_rect) = bounding_rect_from_points(
                            &self.polygon_points,
                            self.virtual_rect.x,
                            self.virtual_rect.y,
                        ) {
                            self.selection = Some(poly_rect);
                        }
                    } else if self.selection.is_some() || !self.polygon_points.is_empty() {
                        self.selection = None;
                        self.lasso_points.clear();
                        self.polygon_points.clear();
                        self.annot_doc.annotations.clear();
                        self.annot_doc.next_step_number = 1;
                    } else {
                        outcome = OverlayOutcome::Cancelled;
                    }
                }

                if self.selection.is_none()
                    && self.drag_phase == DragPhase::Idle
                    && !pointer_over_toolbar
                {
                    if let Some(pos) = hover_pos {
                        let px = to_pixel(pos);
                        let vx = self.virtual_rect.x + px[0].round() as i32;
                        let vy = self.virtual_rect.y + px[1].round() as i32;
                        let query = (vx, vy, shift_held, ctrl_held);
                        if self.last_hover_query != Some(query) {
                            self.last_hover_query = Some(query);
                            self.hovered_target =
                                Some(self.resolve_hover_target(vx, vy, shift_held, ctrl_held));
                        }
                    } else if self.hovered_target.is_none() {
                        self.hovered_target = Some((
                            "Screen 1".to_string(),
                            self.anchor_monitor,
                        ));
                    }
                }

                // Update cursor feedback for resizable/movable selection box
                if !pointer_over_toolbar && self.active_tool == AnnotationTool::Select {
                    if let (Some(sel), Some(pos)) = (self.selection, hover_pos) {
                        let sel_screen = capture_rect_to_screen(sel);
                        if let Some(handle) = hit_test_selection_handle(sel_screen, pos) {
                            ctx.set_cursor_icon(handle_cursor_icon(handle));
                        } else if sel_screen.contains(pos) {
                            let p = to_pixel(pos);
                            if self.annot_doc.hit_test(p[0], p[1]).is_none() {
                                ctx.set_cursor_icon(egui::CursorIcon::Move);
                            }
                        }
                    }
                }

                if !pointer_over_toolbar || self.drag_phase != DragPhase::Idle {
                    if let Some(clicked_outcome) = self.handle_pointer(
                        &resp,
                        to_pixel,
                        &capture_rect_to_screen,
                        hover_pos,
                        shift_held,
                        ctrl_held,
                    ) {
                        outcome = clicked_outcome;
                    }
                }

                // Dim outside selection or outside hovered window/monitor proposal (skip dim for ColorPicker)
                let dim = Color32::from_rgba_unmultiplied(0, 0, 0, 115);
                if self.purpose == CaptureOverlayPurpose::ColorPicker {
                    ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                } else if let Some(sel) = self.selection {
                    let sel_screen = capture_rect_to_screen(sel);
                    paint_dim_around_rect(&painter, screen_rect, sel_screen, dim);

                    // Crisp ShareX cyan border + shape preview + corner handles
                    let border_col = Color32::from_rgb(56, 189, 248);
                    painter.rect_stroke(
                        sel_screen,
                        CornerRadius::ZERO,
                        Stroke::new(2.0_f32, border_col),
                        StrokeKind::Outside,
                    );
                    if self.region_shape == RegionShape::Ellipse {
                        let pts: Vec<Pos2> = (0..48)
                            .map(|i| {
                                let a = (i as f32 / 48.0) * std::f32::consts::TAU;
                                Pos2::new(
                                    sel_screen.center().x + a.cos() * sel_screen.width() * 0.5,
                                    sel_screen.center().y + a.sin() * sel_screen.height() * 0.5,
                                )
                            })
                            .collect();
                        painter.add(egui::Shape::closed_line(
                            pts,
                            Stroke::new(2.0_f32, Color32::from_rgb(250, 204, 21)),
                        ));
                    } else if self.region_shape == RegionShape::Freehand
                        && self.lasso_points.len() >= 2
                    {
                        let pts: Vec<Pos2> = self
                            .lasso_points
                            .iter()
                            .map(|p| to_screen(p[0], p[1]))
                            .collect();
                        painter.add(egui::Shape::closed_line(
                            pts,
                            Stroke::new(2.0_f32, Color32::from_rgb(250, 204, 21)),
                        ));
                    } else if self.region_shape == RegionShape::Polygon
                        && self.polygon_points.len() >= 2
                    {
                        let pts: Vec<Pos2> = self
                            .polygon_points
                            .iter()
                            .map(|p| to_screen(p[0], p[1]))
                            .collect();
                        painter.add(egui::Shape::closed_line(
                            pts,
                            Stroke::new(2.0_f32, Color32::from_rgb(250, 204, 21)),
                        ));
                    }
                    for corner in [
                        sel_screen.left_top(),
                        sel_screen.right_top(),
                        sel_screen.left_bottom(),
                        sel_screen.right_bottom(),
                    ] {
                        painter.rect_filled(
                            Rect::from_center_size(corner, Vec2::new(8.0, 8.0)),
                            CornerRadius::same(1),
                            Color32::WHITE,
                        );
                        painter.rect_stroke(
                            Rect::from_center_size(corner, Vec2::new(8.0, 8.0)),
                            CornerRadius::same(1),
                            Stroke::new(1.5_f32, border_col),
                            StrokeKind::Outside,
                        );
                    }
                    if self.purpose == CaptureOverlayPurpose::ScreenRuler {
                        let a = sel_screen.left_top();
                        let b = sel_screen.right_bottom();
                        let diag = (sel.width as f64).hypot(sel.height as f64);
                        let angle = (sel.height as f64).atan2(sel.width as f64).to_degrees();
                        painter.line_segment(
                            [a, b],
                            Stroke::new(2.0_f32, Color32::from_rgb(250, 204, 21)),
                        );
                        let cm = diag / 96.0 * 2.54;
                        let inches = diag / 96.0;
                        let ruler_txt = format!(
                            "W: {} px  H: {} px  ·  Dist: {:.1} px ({:.2} cm / {:.2} in)  ·  Angle: {:.1}°  (Enter: Copy & Close)",
                            sel.width, sel.height, diag, cm, inches, angle
                        );
                        let badge_r = Rect::from_min_size(
                            Pos2::new(
                                (sel_screen.min.x + 8.0).min(screen_rect.max.x - 460.0).max(10.0),
                                (sel_screen.min.y - 32.0).max(screen_rect.min.y + 10.0),
                            ),
                            Vec2::new(450.0, 24.0),
                        );
                        painter.rect_filled(
                            badge_r,
                            CornerRadius::same(6),
                            Color32::from_rgba_unmultiplied(15, 18, 26, 232),
                        );
                        painter.rect_stroke(
                            badge_r,
                            CornerRadius::same(6),
                            Stroke::new(1.0_f32, Color32::from_rgb(250, 204, 21)),
                            StrokeKind::Inside,
                        );
                        painter.text(
                            badge_r.center(),
                            Align2::CENTER_CENTER,
                            ruler_txt,
                            FontId::monospace(11.5),
                            Color32::WHITE,
                        );
                    }
                } else {
                    if self.region_shape == RegionShape::Polygon && !self.polygon_points.is_empty() {
                        let mut pts: Vec<Pos2> = self
                            .polygon_points
                            .iter()
                            .map(|p| to_screen(p[0], p[1]))
                            .collect();
                        if let Some(hp) = hover_pos {
                            pts.push(hp);
                        }
                        if pts.len() >= 2 {
                            painter.add(egui::Shape::line(
                                pts,
                                Stroke::new(2.0_f32, Color32::from_rgb(250, 204, 21)),
                            ));
                        }
                    }
                    if self.active_tool == AnnotationTool::Select {
                    if let Some((ref target_label, target_rect)) = self.hovered_target {
                        let target_screen = capture_rect_to_screen(target_rect);
                        paint_dim_around_rect(&painter, screen_rect, target_screen, dim);

                        // Outer glow + crisp cyan proposal border + inner white hairline
                        painter.rect_stroke(
                            target_screen,
                            CornerRadius::same(2),
                            Stroke::new(5.0_f32, Color32::from_rgba_unmultiplied(56, 189, 248, 70)),
                            StrokeKind::Outside,
                        );
                        painter.rect_stroke(
                            target_screen,
                            CornerRadius::same(2),
                            Stroke::new(2.5_f32, Color32::from_rgb(56, 189, 248)),
                            StrokeKind::Outside,
                        );
                        painter.rect_stroke(
                            target_screen,
                            CornerRadius::ZERO,
                            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 160)),
                            StrokeKind::Inside,
                        );

                        // Badge pill proposing one-click capture
                        let badge_text = format!(
                            "Click to capture · {}  ({}×{})",
                            target_label, target_rect.width, target_rect.height
                        );
                        let badge_w = (badge_text.chars().count() as f32 * 6.8 + 20.0).clamp(210.0, 480.0);
                        let min_top_y = if target_screen.min.y < anchor_screen.min.y + 106.0
                            && (target_screen.min.x - anchor_screen.min.x).abs() < anchor_screen.width()
                        {
                            anchor_screen.min.y + 108.0
                        } else {
                            target_screen.min.y + 10.0
                        };
                        let min_x = screen_rect.min.x + 10.0;
                        let max_x = (screen_rect.max.x - badge_w - 10.0).max(min_x);
                        let min_y = screen_rect.min.y + 10.0;
                        let max_y = (screen_rect.max.y - 36.0).max(min_y);
                        let badge_pos = Pos2::new(
                            (target_screen.min.x + 12.0).clamp(min_x, max_x),
                            min_top_y.clamp(min_y, max_y),
                        );
                        let badge_rect = Rect::from_min_size(badge_pos, Vec2::new(badge_w, 24.0));
                        painter.rect_filled(
                            badge_rect,
                            CornerRadius::same(12),
                            Color32::from_rgba_unmultiplied(15, 18, 26, 226),
                        );
                        painter.rect_stroke(
                            badge_rect,
                            CornerRadius::same(12),
                            Stroke::new(1.0_f32, Color32::from_rgb(56, 189, 248)),
                            StrokeKind::Inside,
                        );
                        painter.text(
                            badge_rect.center(),
                            Align2::CENTER_CENTER,
                            badge_text,
                            FontId::proportional(11.5),
                            Color32::WHITE,
                        );
                    } else {
                        painter.rect_filled(screen_rect, CornerRadius::ZERO, dim);
                    }
                }
                }

                // Render live annotations either inside selection or directly over desktop
                if self.selection.is_some()
                    || !self.annot_doc.annotations.is_empty()
                    || self.drag_phase == DragPhase::DrawingAnnotation
                {
                    let in_progress = build_in_progress_annotation(
                        self.active_tool,
                        &self.style,
                        self.annot_start,
                        self.annot_current,
                        &self.freehand_points,
                    );
                    let desktop_to_screen = |ix: f32, iy: f32| -> Pos2 { to_screen(ix, iy) };
                    paint_annotations_preview_with_effects(
                        &painter,
                        &desktop_to_screen,
                        1.0 / scale_x.max(0.01),
                        &self.annot_doc.annotations,
                        self.annot_doc.selected_index,
                        in_progress.as_ref(),
                        Some((&self.desktop_image, &mut self.effect_cache, ctx)),
                    );
                }

                // Pixel magnifier loupe + coordinate & hex readout near cursor
                if let Some(cursor_pos) = hover_pos {
                    let px_coords = to_pixel(cursor_pos);
                    let px = (px_coords[0] as u32).min(self.desktop_image.width().saturating_sub(1));
                    let py = (px_coords[1] as u32).min(self.desktop_image.height().saturating_sub(1));
                    let rgb = self.desktop_image.get_pixel(px, py).0;
                    let hex = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);

                    if copy_hex && self.pending_text.is_none() {
                        let _ = copy_text_to_clipboard(&hex);
                        self.copied_color_hint = Some(format!("Copied {hex}"));
                    }

                    // Draw textured 8x pixel loupe when idle before selection (or ColorPicker, or Alt during drag)
                    let show_loupe = self.purpose == CaptureOverlayPurpose::ColorPicker
                        || (self.selection.is_none()
                            && self.active_tool == AnnotationTool::Select
                            && self.drag_phase == DragPhase::Idle)
                        || (self.drag_phase == DragPhase::SelectingRegion && alt_held);
                    if show_loupe {
                        if self.last_loupe_px != Some((px, py)) {
                            update_loupe_texture(&mut self.loupe_texture, &self.desktop_image, px, py);
                            self.last_loupe_px = Some((px, py));
                        }
                        paint_magnifier_loupe(
                            &painter,
                            self.loupe_texture.id(),
                            cursor_pos,
                            &hex,
                            screen_rect,
                        );
                    }

                    // Bottom-left coordinate HUD
                    let hud_text = if self.purpose == CaptureOverlayPurpose::ColorPicker {
                        format!(
                            "Screen Color Picker · Click to copy {hex} · rgb({}, {}, {}) · Esc: cancel  |  X: {}  Y: {}",
                            rgb[0],
                            rgb[1],
                            rgb[2],
                            self.virtual_rect.x + px as i32,
                            self.virtual_rect.y + py as i32,
                        )
                    } else if let Some(sel) = self.selection {
                        format!(
                            "X: {}  Y: {}  W: {}  H: {}   |   Arrows: nudge · Right-click: clear   |   {} (C)",
                            sel.x, sel.y, sel.width, sel.height, hex
                        )
                    } else {
                        format!(
                            "Click to capture window/screen · Shift: full monitor · Drag: region · Right-click/Esc: cancel  |  X: {}  Y: {}  {} (C)",
                            self.virtual_rect.x + px as i32,
                            self.virtual_rect.y + py as i32,
                            hex
                        )
                    };
                    let hud_w = if self.selection.is_some() { 560.0 } else { 770.0 };
                    let hud_rect = Rect::from_min_size(
                        Pos2::new(anchor_screen.min.x + 14.0, anchor_screen.max.y - 38.0),
                        Vec2::new(hud_w, 24.0),
                    );
                    painter.rect_filled(
                        hud_rect,
                        CornerRadius::same(6),
                        Color32::from_rgba_unmultiplied(15, 17, 22, 224),
                    );
                    painter.rect_stroke(
                        hud_rect,
                        CornerRadius::same(6),
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 40)),
                        StrokeKind::Inside,
                    );
                    painter.text(
                        hud_rect.left_center() + Vec2::new(10.0, 0.0),
                        Align2::LEFT_CENTER,
                        hud_text,
                        FontId::monospace(11.5),
                        Color32::WHITE,
                    );
                }
            });

        // Always-visible Top-Left Save bar + Top-Center Edit Tools dock (when not actively dragging a region)
        if self.drag_phase != DragPhase::SelectingRegion {
            match self.purpose {
                CaptureOverlayPurpose::SnapshotAnnotate => {
                    let target_for_save = self.selection.unwrap_or(self.anchor_monitor);
                    let mut toolbar_cmd = ToolbarCommand::None;

                    // Top-left Save bar
                    let save_pos = Pos2::new(anchor_screen.min.x + 14.0, anchor_screen.min.y + 12.0);
                    let save_area = Area::new(Id::new("overlay_save_bar"))
                        .order(Order::Foreground)
                        .fixed_pos(save_pos)
                        .show(ctx, |ui| {
                            let cmd = render_editor_save_bar(ui, palette, false, false);
                            if cmd != ToolbarCommand::None {
                                toolbar_cmd = cmd;
                            }
                        });

                    // Region Shape & Fixed Preset strip directly below Save bar
                    let shape_pos = Pos2::new(anchor_screen.min.x + 14.0, save_area.response.rect.max.y + 6.0);
                    Area::new(Id::new("overlay_shape_bar"))
                        .order(Order::Foreground)
                        .fixed_pos(shape_pos)
                        .show(ctx, |ui| {
                            egui::Frame::new()
                                .fill(palette.toolbar_bg)
                                .stroke(Stroke::new(1.0_f32, palette.toolbar_border))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(egui::Margin::symmetric(8, 4))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        ui.label(
                                            RichText::new("Shape:")
                                                .size(11.0)
                                                .color(palette.text_secondary),
                                        );
                                        for shape in [
                                            RegionShape::Rectangle,
                                            RegionShape::Ellipse,
                                            RegionShape::Freehand,
                                            RegionShape::Polygon,
                                        ] {
                                            let active = self.region_shape == shape;
                                            let btn = egui::Button::new(
                                                RichText::new(shape.label()).size(11.0).color(if active {
                                                    Color32::WHITE
                                                } else {
                                                    palette.text_primary
                                                }),
                                            )
                                            .fill(if active {
                                                palette.accent
                                            } else {
                                                palette.card_header_bg
                                            })
                                            .min_size(Vec2::new(42.0, 20.0));
                                            if ui.add(btn).clicked() {
                                                self.region_shape = shape;
                                                self.lasso_points.clear();
                                                self.polygon_points.clear();
                                            }
                                        }
                                        ui.separator();
                                        if with_usage_tip(
                                            ui.small_button("1280×720"),
                                            "Fixed 720p Region",
                                            "Places a centered 1280×720 selection rectangle you can drag.",
                                        )
                                        .clicked()
                                        {
                                            let cx = self.anchor_monitor.x + (self.anchor_monitor.width as i32 - 1280) / 2;
                                            let cy = self.anchor_monitor.y + (self.anchor_monitor.height as i32 - 720) / 2;
                                            self.selection = Some(CaptureRect::new(
                                                cx.max(self.virtual_rect.x),
                                                cy.max(self.virtual_rect.y),
                                                1280.min(self.anchor_monitor.width),
                                                720.min(self.anchor_monitor.height),
                                            ));
                                        }
                                    });
                                });
                        });

                    // Top-center Edit Tools dock
                    let tools_w_id = Id::new("overlay_tools_w");
                    let cached_tools_w = ctx.data(|d| d.get_temp::<f32>(tools_w_id)).unwrap_or(620.0);
                    let min_tools_x = save_area.response.rect.max.x + 14.0;
                    let centered_x = (anchor_screen.center().x - cached_tools_w * 0.5).max(min_tools_x);
                    let tools_pos = Pos2::new(centered_x, anchor_screen.min.y + 12.0);
                    let tools_area = Area::new(Id::new("overlay_edit_tools"))
                        .order(Order::Foreground)
                        .fixed_pos(tools_pos)
                        .show(ctx, |ui| {
                            let cmd = render_editor_tools_bar(
                                ui,
                                palette,
                                &mut self.active_tool,
                                &mut self.style,
                                false,
                                self.annot_doc.can_undo(),
                                self.annot_doc.can_redo(),
                            );
                            if cmd != ToolbarCommand::None {
                                toolbar_cmd = cmd;
                            }
                        });
                    ctx.data_mut(|d| d.insert_temp(tools_w_id, tools_area.response.rect.width()));

                    match toolbar_cmd {
                        ToolbarCommand::Undo => {
                            self.annot_doc.undo();
                        }
                        ToolbarCommand::Redo => {
                            self.annot_doc.redo();
                        }
                        ToolbarCommand::DeleteSelected => {
                            self.annot_doc.delete_selected();
                        }
                        ToolbarCommand::ClearAll => {
                            self.annot_doc.clear_annotations();
                        }
                        ToolbarCommand::Copy => {
                            self.last_completed_rect = Some(target_for_save);
                            outcome = OverlayOutcome::SnapshotCompleted {
                                image: self.crop_and_flatten(target_for_save),
                                copy_to_clipboard: true,
                                save_to_file: false,
                            };
                        }
                        ToolbarCommand::Pin => {
                            self.last_completed_rect = Some(target_for_save);
                            outcome = OverlayOutcome::PinImage(
                                self.crop_and_flatten(target_for_save),
                            );
                        }
                        ToolbarCommand::Save => {
                            self.last_completed_rect = Some(target_for_save);
                            outcome = OverlayOutcome::SnapshotCompleted {
                                image: self.crop_and_flatten(target_for_save),
                                copy_to_clipboard: true,
                                save_to_file: true,
                            };
                        }
                        ToolbarCommand::Ocr => {
                            self.last_completed_rect = Some(target_for_save);
                            outcome = OverlayOutcome::OcrRegionImage(
                                self.crop_and_flatten(target_for_save),
                            );
                        }
                        ToolbarCommand::Cancel => {
                            outcome = OverlayOutcome::Cancelled;
                        }
                        _ => {}
                    }

                    if enter && self.pending_text.is_none() {
                        self.last_completed_rect = Some(target_for_save);
                        outcome = OverlayOutcome::SnapshotCompleted {
                            image: self.crop_and_flatten(target_for_save),
                            copy_to_clipboard: true,
                            save_to_file: true,
                        };
                    } else if copy_shortcut && self.pending_text.is_none() {
                        self.last_completed_rect = Some(target_for_save);
                        outcome = OverlayOutcome::SnapshotCompleted {
                            image: self.crop_and_flatten(target_for_save),
                            copy_to_clipboard: true,
                            save_to_file: false,
                        };
                    }
                }
                CaptureOverlayPurpose::OcrRegion
                | CaptureOverlayPurpose::ScanQrRegion
                | CaptureOverlayPurpose::SnapshotLight
                | CaptureOverlayPurpose::PinRegion => {
                    if let Some(sel) = self.selection {
                        outcome = self.complete_capture_rect(sel);
                    }
                }
                CaptureOverlayPurpose::ScreenRuler => {
                    if let Some(sel) = self.selection {
                        if enter || copy_shortcut {
                            outcome = self.complete_capture_rect(sel);
                        }
                    }
                }
                CaptureOverlayPurpose::ColorPicker => {}
                CaptureOverlayPurpose::PickVideoRegion
                | CaptureOverlayPurpose::PickGifRegion
                | CaptureOverlayPurpose::PickScrollingRegion
                | CaptureOverlayPurpose::PickAutoCaptureRegion => {
                    if let Some(sel) = self.selection {
                        let picker_w_id = Id::new("overlay_rec_picker_w");
                        let cached_w = ctx.data(|d| d.get_temp::<f32>(picker_w_id)).unwrap_or(440.0);
                        let picker_pos = Pos2::new(
                            (anchor_screen.center().x - cached_w * 0.5)
                                .max(anchor_screen.min.x + 14.0),
                            anchor_screen.min.y + 12.0,
                        );
                        let picker_area = Area::new(Id::new("overlay_rec_picker"))
                            .order(Order::Foreground)
                            .fixed_pos(picker_pos)
                            .show(ctx, |ui| {
                                egui::Frame::new()
                                    .fill(palette.toolbar_bg)
                                    .stroke(Stroke::new(1.0_f32, palette.toolbar_border))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(egui::Margin::symmetric(12, 8))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let label = if self.purpose == CaptureOverlayPurpose::PickVideoRegion {
                                                "Start Video Recording (Enter)"
                                            } else if self.purpose == CaptureOverlayPurpose::PickGifRegion {
                                                "Start GIF Recording (Enter)"
                                            } else if self.purpose == CaptureOverlayPurpose::PickAutoCaptureRegion {
                                                "Start Auto Capture (Enter)"
                                            } else {
                                                "Start Scrolling Capture (Enter)"
                                            };
                                            let tip_desc = match self.purpose {
                                                CaptureOverlayPurpose::PickVideoRegion => "Begin MP4/WebM video recording of the selected rectangle.",
                                                CaptureOverlayPurpose::PickGifRegion => "Begin animated GIF recording of the selected rectangle.",
                                                CaptureOverlayPurpose::PickAutoCaptureRegion => "Start repeating timed captures of this rectangle.",
                                                _ => "Start automated scroll-and-stitch capture of this window/panel.",
                                            };
                                            if with_usage_tip(
                                                ui.add(
                                                    egui::Button::new(
                                                        RichText::new(label).color(Color32::WHITE).strong(),
                                                    )
                                                    .fill(palette.danger)
                                                    .stroke(Stroke::new(1.0_f32, palette.danger)),
                                                ),
                                                label,
                                                &format!("{tip_desc} Shortcut: Enter."),
                                            )
                                            .clicked()
                                            {
                                                outcome = self.complete_capture_rect(sel);
                                            }
                                            if self.purpose == CaptureOverlayPurpose::PickVideoRegion {
                                                ui.separator();
                                                with_usage_tip(
                                                    ui.label(
                                                        RichText::new("Countdown:")
                                                            .size(11.5)
                                                            .color(palette.text_secondary),
                                                    ),
                                                    "Pre-Recording Countdown",
                                                    "Wait time before video capture begins (0s, 3s, or 5s).",
                                                );
                                                for secs in [0u32, 3, 5] {
                                                    let active = *video_countdown_secs == secs;
                                                    let pill = egui::Button::new(
                                                        RichText::new(format!("{secs}s"))
                                                            .size(11.5)
                                                            .color(if active {
                                                                Color32::WHITE
                                                            } else {
                                                                palette.text_primary
                                                            }),
                                                    )
                                                    .fill(if active {
                                                        palette.accent
                                                    } else {
                                                        palette.card_header_bg
                                                    })
                                                    .stroke(Stroke::new(
                                                        1.0_f32,
                                                        if active {
                                                            palette.accent
                                                        } else {
                                                            palette.card_border
                                                        },
                                                    ))
                                                    .min_size(Vec2::new(28.0, 22.0));
                                                    if with_usage_tip(
                                                        ui.add(pill),
                                                        &format!("Countdown: {secs}s"),
                                                        "Sets delay before video recording starts.",
                                                    )
                                                    .clicked()
                                                    {
                                                        *video_countdown_secs = secs;
                                                    }
                                                }
                                            }
                                            if with_usage_tip(
                                                ui.button("Re-select"),
                                                "Clear Selection Box",
                                                "Clear current rectangle and drag a new region.",
                                            )
                                            .clicked()
                                            {
                                                self.selection = None;
                                            }
                                            if with_usage_tip(
                                                ui.button("Cancel (Esc)"),
                                                "Cancel Capture",
                                                "Exit overlay and return to RustyShare (shortcut: Esc).",
                                            )
                                            .clicked()
                                            {
                                                outcome = OverlayOutcome::Cancelled;
                                            }
                                        });
                                    });
                            });
                        ctx.data_mut(|d| d.insert_temp(picker_w_id, picker_area.response.rect.width()));

                        if enter {
                            outcome = self.complete_capture_rect(sel);
                        }
                    }
                }
            }
        }

        // Inline text prompt inside overlay
        if let Some(mut pending) = self.pending_text.take() {
            let screen_pos = to_screen(pending.x, pending.y);
            let mut commit = false;
            let mut cancel = false;
            Area::new(Id::new("overlay_text_prompt"))
                .order(Order::Tooltip)
                .fixed_pos(screen_pos)
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(palette.card_bg)
                        .stroke(Stroke::new(1.5_f32, palette.accent))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let resp = with_usage_tip(
                                    ui.add(
                                        egui::TextEdit::singleline(&mut pending.text)
                                            .desired_width(220.0),
                                    ),
                                    "Enter Annotation Text",
                                    "Type your note, then press Enter or click Add.",
                                );
                                resp.request_focus();
                                if with_usage_tip(
                                    ui.button("Add"),
                                    "Place Text Annotation",
                                    "Adds this label at the clicked position (shortcut: Enter).",
                                )
                                .clicked()
                                    || ctx.input(|i| i.key_pressed(egui::Key::Enter))
                                {
                                    commit = true;
                                }
                                if with_usage_tip(
                                    ui.button("Cancel"),
                                    "Discard Text Box",
                                    "Cancel without adding text (shortcut: Esc).",
                                )
                                .clicked()
                                    || esc
                                {
                                    cancel = true;
                                }
                            });
                        });
                });
            if commit && !pending.text.trim().is_empty() {
                let ann = if pending.is_balloon {
                    let est_w = (pending.text.chars().count().max(6) as f32) * self.style.font_size * 0.62 + 24.0;
                    let est_h = self.style.font_size * 1.6 + 16.0;
                    Annotation::SpeechBalloon {
                        x: pending.x,
                        y: pending.y,
                        width: est_w.max(120.0),
                        height: est_h.max(46.0),
                        tail_x: pending.x + 28.0,
                        tail_y: pending.y + est_h + 36.0,
                        text: pending.text,
                        stroke_color: self.style.stroke_color,
                        fill_color: [255, 255, 255, 245],
                        text_color: [20, 20, 24, 255],
                        stroke_width: self.style.stroke_width,
                        font_size: self.style.font_size,
                    }
                } else {
                    Annotation::Text {
                        x: pending.x,
                        y: pending.y,
                        text: pending.text,
                        color: self.style.stroke_color,
                        font_size: self.style.font_size,
                        background_color: self.style.fill_color,
                    }
                };
                self.annot_doc.push_annotation(ann);
            } else if !commit && !cancel {
                self.pending_text = Some(pending);
            }
        }

        outcome
    }

    fn handle_pointer<F, G>(
        &mut self,
        resp: &egui::Response,
        to_pixel: F,
        rect_to_screen: G,
        hover_pos: Option<Pos2>,
        shift_held: bool,
        ctrl_held: bool,
    ) -> Option<OverlayOutcome>
    where
        F: Fn(Pos2) -> [f32; 2],
        G: Fn(CaptureRect) -> Rect,
    {
        if resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos().or(hover_pos) {
                let p = to_pixel(pos);
                if self.purpose == CaptureOverlayPurpose::ColorPicker {
                    let px = (p[0].round() as u32).min(self.desktop_image.width().saturating_sub(1));
                    let py = (p[1].round() as u32).min(self.desktop_image.height().saturating_sub(1));
                    let rgb = self.desktop_image.get_pixel(px, py).0;
                    let hex = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
                    let _ = copy_text_to_clipboard(&hex);
                    return Some(OverlayOutcome::ColorPicked(hex));
                }
                if self.region_shape == RegionShape::Polygon
                    && self.selection.is_none()
                    && self.purpose == CaptureOverlayPurpose::SnapshotAnnotate
                {
                    self.polygon_points.push(p);
                    return None;
                }
                if self.selection.is_none() && self.active_tool == AnnotationTool::Select {
                    let vx = self.virtual_rect.x + p[0].round() as i32;
                    let vy = self.virtual_rect.y + p[1].round() as i32;
                    let (_, target_rect) = self
                        .hovered_target
                        .clone()
                        .unwrap_or_else(|| self.resolve_hover_target(vx, vy, shift_held, ctrl_held));
                    match self.purpose {
                        CaptureOverlayPurpose::PickVideoRegion
                        | CaptureOverlayPurpose::PickGifRegion
                        | CaptureOverlayPurpose::PickScrollingRegion
                        | CaptureOverlayPurpose::PickAutoCaptureRegion
                        | CaptureOverlayPurpose::ScreenRuler => {
                            self.selection = Some(target_rect);
                            return None;
                        }
                        _ => return Some(self.complete_capture_rect(target_rect)),
                    }
                } else if self.purpose == CaptureOverlayPurpose::SnapshotAnnotate {
                    match self.active_tool {
                        AnnotationTool::Select => {
                            self.annot_doc.selected_index = self.annot_doc.hit_test(p[0], p[1]);
                        }
                        AnnotationTool::StepBadge => {
                            let num = self.annot_doc.next_step_number;
                            self.annot_doc.push_annotation(Annotation::StepBadge {
                                x: p[0],
                                y: p[1],
                                number: num,
                                radius: (self.style.stroke_width * 2.5).max(14.0),
                                fill_color: self.style.stroke_color,
                                text_color: [255, 255, 255, 255],
                            });
                        }
                        AnnotationTool::Text => {
                            self.pending_text = Some(PendingTextBox {
                                x: p[0],
                                y: p[1],
                                is_balloon: false,
                                text: String::new(),
                            });
                        }
                        AnnotationTool::SpeechBalloon => {
                            self.pending_text = Some(PendingTextBox {
                                x: p[0],
                                y: p[1],
                                is_balloon: true,
                                text: String::new(),
                            });
                        }
                        _ => {}
                    }
                }
            }
        }

        if resp.drag_started() {
            if let Some(pos) = resp.interact_pointer_pos() {
                self.click_start_screen = Some(pos);
                let p = to_pixel(pos);
                if self.selection.is_none() {
                    if self.active_tool != AnnotationTool::Select
                        && self.purpose == CaptureOverlayPurpose::SnapshotAnnotate
                    {
                        self.drag_phase = DragPhase::DrawingAnnotation;
                        self.annot_start = Some(p);
                        self.annot_current = Some(p);
                        if matches!(
                            self.active_tool,
                            AnnotationTool::Freehand | AnnotationTool::Highlighter
                        ) {
                            self.freehand_points = vec![p];
                        }
                    } else {
                        self.drag_phase = DragPhase::SelectingRegion;
                        self.region_start = Some(pos);
                        if self.region_shape == RegionShape::Freehand {
                            self.lasso_points = vec![p];
                        }
                        self.annot_doc.annotations.clear();
                        self.annot_doc.next_step_number = 1;
                    }
                } else if let Some(sel) = self.selection {
                    let sel_screen = rect_to_screen(sel);
                    if self.active_tool == AnnotationTool::Select {
                        if let Some(handle) = hit_test_selection_handle(sel_screen, pos) {
                            self.drag_phase = DragPhase::ResizingSelection(handle);
                        } else if let Some(idx) = self.annot_doc.hit_test(p[0], p[1]) {
                            self.annot_doc.selected_index = Some(idx);
                            self.annot_doc.checkpoint_undo();
                            self.drag_phase = DragPhase::MovingAnnotation;
                            self.move_last_pos = Some(p);
                        } else if sel_screen.contains(pos) {
                            self.drag_phase = DragPhase::MovingSelection;
                            self.move_sel_last_px =
                                Some([p[0].round() as i32, p[1].round() as i32]);
                        } else {
                            self.drag_phase = DragPhase::SelectingRegion;
                            self.region_start = Some(pos);
                            self.annot_doc.annotations.clear();
                            self.annot_doc.next_step_number = 1;
                        }
                    } else {
                        self.drag_phase = DragPhase::DrawingAnnotation;
                        self.annot_start = Some(p);
                        self.annot_current = Some(p);
                        if matches!(
                            self.active_tool,
                            AnnotationTool::Freehand | AnnotationTool::Highlighter
                        ) {
                            self.freehand_points = vec![p];
                        }
                    }
                }
            }
        }

        if resp.dragged() {
            if let Some(pos) = resp.interact_pointer_pos() {
                match self.drag_phase {
                    DragPhase::SelectingRegion => {
                        if self.region_shape == RegionShape::Freehand {
                            let c_px = to_pixel(pos);
                            let push = self.lasso_points.last().is_none_or(|last| {
                                let dx = c_px[0] - last[0];
                                let dy = c_px[1] - last[1];
                                dx * dx + dy * dy >= 6.0
                            });
                            if push {
                                self.lasso_points.push(c_px);
                            }
                            if let Some(bbox) = bounding_rect_from_points(
                                &self.lasso_points,
                                self.virtual_rect.x,
                                self.virtual_rect.y,
                            ) {
                                self.selection = Some(bbox);
                            }
                        } else if let Some(start) = self.region_start {
                            if start.distance(pos) >= 6.0 {
                                let s_px = to_pixel(start);
                                let c_px = to_pixel(pos);
                                let local = CaptureRect::from_points(
                                    s_px[0].round() as i32,
                                    s_px[1].round() as i32,
                                    c_px[0].round() as i32,
                                    c_px[1].round() as i32,
                                );
                                self.selection = Some(CaptureRect::new(
                                    self.virtual_rect.x + local.x,
                                    self.virtual_rect.y + local.y,
                                    local.width,
                                    local.height,
                                ));
                            }
                        }
                    }
                    DragPhase::ResizingSelection(handle) => {
                        if let Some(mut sel) = self.selection {
                            let p = to_pixel(pos);
                            let vx = self.virtual_rect.x + p[0].round() as i32;
                            let vy = self.virtual_rect.y + p[1].round() as i32;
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
                        let p = to_pixel(pos);
                        let cur = [p[0].round() as i32, p[1].round() as i32];
                        if let (Some(mut sel), Some(prev)) = (self.selection, self.move_sel_last_px) {
                            let dx = cur[0] - prev[0];
                            let dy = cur[1] - prev[1];
                            let max_x = (self.virtual_rect.x + self.virtual_rect.width as i32
                                - sel.width as i32)
                                .max(self.virtual_rect.x);
                            let max_y = (self.virtual_rect.y + self.virtual_rect.height as i32
                                - sel.height as i32)
                                .max(self.virtual_rect.y);
                            sel.x = (sel.x + dx).clamp(self.virtual_rect.x, max_x);
                            sel.y = (sel.y + dy).clamp(self.virtual_rect.y, max_y);
                            self.selection = Some(sel);
                        }
                        self.move_sel_last_px = Some(cur);
                    }
                    DragPhase::MovingAnnotation => {
                        let p = to_pixel(pos);
                        if let (Some(idx), Some(prev)) =
                            (self.annot_doc.selected_index, self.move_last_pos)
                        {
                            if let Some(ann) = self.annot_doc.annotations.get_mut(idx) {
                                ann.translate(p[0] - prev[0], p[1] - prev[1]);
                            }
                            self.move_last_pos = Some(p);
                        }
                    }
                    DragPhase::DrawingAnnotation => {
                        let p = to_pixel(pos);
                        self.annot_current = Some(p);
                        if matches!(
                            self.active_tool,
                            AnnotationTool::Freehand | AnnotationTool::Highlighter
                        ) {
                            let should_push = self.freehand_points.last().is_none_or(|last| {
                                let dx = p[0] - last[0];
                                let dy = p[1] - last[1];
                                dx * dx + dy * dy >= 4.0
                            });
                            if should_push {
                                self.freehand_points.push(p);
                            }
                        }
                    }
                    DragPhase::Idle => {}
                }
            }
        }

        if resp.drag_stopped() {
            let mut click_outcome = None;
            if self.drag_phase == DragPhase::SelectingRegion {
                let is_tiny_click = self
                    .click_start_screen
                    .zip(resp.interact_pointer_pos().or(hover_pos))
                    .is_some_and(|(s, e)| s.distance(e) < 6.0);
                if is_tiny_click && self.active_tool == AnnotationTool::Select {
                    let pos = resp
                        .interact_pointer_pos()
                        .or(hover_pos)
                        .or(self.click_start_screen)
                        .unwrap_or(Pos2::ZERO);
                    let p = to_pixel(pos);
                    let vx = self.virtual_rect.x + p[0].round() as i32;
                    let vy = self.virtual_rect.y + p[1].round() as i32;
                    let (_, target_rect) = self
                        .hovered_target
                        .clone()
                        .unwrap_or_else(|| self.resolve_hover_target(vx, vy, shift_held, ctrl_held));
                    match self.purpose {
                        CaptureOverlayPurpose::PickVideoRegion
                        | CaptureOverlayPurpose::PickGifRegion
                        | CaptureOverlayPurpose::PickScrollingRegion
                        | CaptureOverlayPurpose::PickAutoCaptureRegion
                        | CaptureOverlayPurpose::ScreenRuler => {
                            self.selection = Some(target_rect);
                        }
                        _ => {
                            click_outcome = Some(self.complete_capture_rect(target_rect));
                        }
                    }
                } else if matches!(
                    self.purpose,
                    CaptureOverlayPurpose::SnapshotLight | CaptureOverlayPurpose::PinRegion
                ) {
                    if let Some(sel) = self.selection {
                        click_outcome = Some(self.complete_capture_rect(sel));
                    }
                }
            } else if self.drag_phase == DragPhase::DrawingAnnotation {
                if let Some(ann) = build_in_progress_annotation(
                    self.active_tool,
                    &self.style,
                    self.annot_start,
                    self.annot_current,
                    &self.freehand_points,
                ) {
                    self.annot_doc.push_annotation(ann);
                }
            }
            self.drag_phase = DragPhase::Idle;
            self.region_start = None;
            self.click_start_screen = None;
            self.annot_start = None;
            self.annot_current = None;
            self.freehand_points.clear();
            self.move_last_pos = None;
            self.move_sel_last_px = None;
            return click_outcome;
        }

        None
    }

    fn crop_and_flatten(&self, sel: CaptureRect) -> RgbaImage {
        let local_x = (sel.x - self.virtual_rect.x).max(0) as u32;
        let local_y = (sel.y - self.virtual_rect.y).max(0) as u32;
        let w = sel
            .width
            .min(self.desktop_image.width().saturating_sub(local_x))
            .max(1);
        let h = sel
            .height
            .min(self.desktop_image.height().saturating_sub(local_y))
            .max(1);
        let cropped =
            image::imageops::crop_imm(&self.desktop_image, local_x, local_y, w, h).to_image();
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
}

/// Computes the screen bounding box covering a sequence of virtual-relative drag points.
pub fn bounding_rect_from_points(pts: &[[f32; 2]], virt_x: i32, virt_y: i32) -> Option<CaptureRect> {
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

/// Masks `img` outside an Ellipse, Freehand lasso, or Polygon region by clearing outer alpha to 0.
pub fn mask_image_to_shape(img: &mut RgbaImage, shape: RegionShape, poly_local: &[[f32; 2]]) {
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
        let intersect = ((yi > py) != (yj > py))
            && (px < (xj - xi) * (py - yi) / ((yj - yi) + 1e-6) + xi);
        if intersect {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn paint_dim_around_rect(painter: &egui::Painter, outer: Rect, inner: Rect, dim: Color32) {
    let clamped = inner.intersect(outer);
    if !clamped.is_positive() {
        painter.rect_filled(outer, CornerRadius::ZERO, dim);
        return;
    }
    if clamped.min.y > outer.min.y {
        painter.rect_filled(
            Rect::from_min_max(outer.min, Pos2::new(outer.max.x, clamped.min.y)),
            CornerRadius::ZERO,
            dim,
        );
    }
    if clamped.max.y < outer.max.y {
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(outer.min.x, clamped.max.y), outer.max),
            CornerRadius::ZERO,
            dim,
        );
    }
    if clamped.min.x > outer.min.x {
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(outer.min.x, clamped.min.y),
                Pos2::new(clamped.min.x, clamped.max.y),
            ),
            CornerRadius::ZERO,
            dim,
        );
    }
    if clamped.max.x < outer.max.x {
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(clamped.max.x, clamped.min.y),
                Pos2::new(outer.max.x, clamped.max.y),
            ),
            CornerRadius::ZERO,
            dim,
        );
    }
}

fn truncate_title(title: &str, max_chars: usize) -> String {
    let count = title.chars().count();
    if count <= max_chars {
        title.to_string()
    } else {
        let mut s: String = title.chars().take(max_chars.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

fn hit_test_selection_handle(sel_screen: Rect, pos: Pos2) -> Option<SelectionHandle> {
    let tol = 8.0_f32;
    let c = sel_screen.center();
    let near = |pt: Pos2| pt.distance(pos) <= tol;
    if near(sel_screen.left_top()) {
        return Some(SelectionHandle::NorthWest);
    }
    if near(sel_screen.right_top()) {
        return Some(SelectionHandle::NorthEast);
    }
    if near(sel_screen.left_bottom()) {
        return Some(SelectionHandle::SouthWest);
    }
    if near(sel_screen.right_bottom()) {
        return Some(SelectionHandle::SouthEast);
    }
    if near(Pos2::new(c.x, sel_screen.top()))
        || ((pos.y - sel_screen.top()).abs() <= tol
            && pos.x >= sel_screen.left() + tol
            && pos.x <= sel_screen.right() - tol)
    {
        return Some(SelectionHandle::North);
    }
    if near(Pos2::new(c.x, sel_screen.bottom()))
        || ((pos.y - sel_screen.bottom()).abs() <= tol
            && pos.x >= sel_screen.left() + tol
            && pos.x <= sel_screen.right() - tol)
    {
        return Some(SelectionHandle::South);
    }
    if near(Pos2::new(sel_screen.left(), c.y))
        || ((pos.x - sel_screen.left()).abs() <= tol
            && pos.y >= sel_screen.top() + tol
            && pos.y <= sel_screen.bottom() - tol)
    {
        return Some(SelectionHandle::West);
    }
    if near(Pos2::new(sel_screen.right(), c.y))
        || ((pos.x - sel_screen.right()).abs() <= tol
            && pos.y >= sel_screen.top() + tol
            && pos.y <= sel_screen.bottom() - tol)
    {
        return Some(SelectionHandle::East);
    }
    None
}

fn handle_cursor_icon(handle: SelectionHandle) -> egui::CursorIcon {
    match handle {
        SelectionHandle::NorthWest | SelectionHandle::SouthEast => egui::CursorIcon::ResizeNwSe,
        SelectionHandle::NorthEast | SelectionHandle::SouthWest => egui::CursorIcon::ResizeNeSw,
        SelectionHandle::North | SelectionHandle::South => egui::CursorIcon::ResizeVertical,
        SelectionHandle::West | SelectionHandle::East => egui::CursorIcon::ResizeHorizontal,
    }
}

fn update_loupe_texture(tex: &mut TextureHandle, img: &RgbaImage, px: u32, py: u32) {
    let grid_half = 6i32;
    let dim = (grid_half * 2 + 1) as usize;
    let max_x = img.width().saturating_sub(1) as i32;
    let max_y = img.height().saturating_sub(1) as i32;
    let mut pixels = Vec::with_capacity(dim * dim);
    for dy in -grid_half..=grid_half {
        for dx in -grid_half..=grid_half {
            let sx = (px as i32 + dx).clamp(0, max_x) as u32;
            let sy = (py as i32 + dy).clamp(0, max_y) as u32;
            let p = img.get_pixel(sx, sy).0;
            pixels.push(Color32::from_rgb(p[0], p[1], p[2]));
        }
    }
    let color_img = ColorImage {
        size: [dim, dim],
        pixels,
    };
    tex.set(color_img, TextureOptions::NEAREST);
}

fn paint_magnifier_loupe(
    painter: &egui::Painter,
    loupe_tex_id: egui::TextureId,
    cursor_pos: Pos2,
    hex: &str,
    screen_rect: Rect,
) {
    let size = 104.0f32;
    let half = size * 0.5;
    let offset_x = if cursor_pos.x + 140.0 < screen_rect.max.x {
        76.0
    } else {
        -76.0
    };
    let offset_y = if cursor_pos.y - 140.0 > screen_rect.min.y {
        -76.0
    } else {
        76.0
    };
    let center = Pos2::new(cursor_pos.x + offset_x, cursor_pos.y + offset_y);
    let loupe_rect = Rect::from_center_size(center, Vec2::splat(size));

    painter.rect_filled(
        loupe_rect.expand(3.0),
        CornerRadius::same(8),
        Color32::from_rgb(20, 22, 28),
    );
    painter.image(
        loupe_tex_id,
        loupe_rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );

    // Crosshair inside loupe
    let cyan = Color32::from_rgb(56, 189, 248);
    painter.line_segment(
        [Pos2::new(center.x - half, center.y), Pos2::new(center.x + half, center.y)],
        Stroke::new(1.0_f32, cyan),
    );
    painter.line_segment(
        [Pos2::new(center.x, center.y - half), Pos2::new(center.x, center.y + half)],
        Stroke::new(1.0_f32, cyan),
    );
    painter.rect_stroke(
        loupe_rect,
        CornerRadius::same(6),
        Stroke::new(2.0_f32, Color32::WHITE),
        StrokeKind::Outside,
    );
    painter.text(
        Pos2::new(center.x, center.y + half + 14.0),
        Align2::CENTER_CENTER,
        hex,
        FontId::monospace(11.0),
        Color32::WHITE,
    );
}