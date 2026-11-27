use crate::capture::CaptureRect;
use crate::config::ThemeMode;
use crate::editor::model::AnnotationHandle;
use crate::editor::{Annotation, AnnotationStyle, AnnotationTool, EditorDocument};
use crate::ui::icons::paint_tool_icon;
use crate::ui::theme::{styled_checkbox, AppPalette};
use egui::{
    Align2, Color32, ColorImage, CornerRadius, FontId, Id, Pos2, Rect, RichText, Sense, Shadow,
    Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2,
};
use image::RgbaImage;
use std::path::PathBuf;

/// Actions returned by the floating ShareX annotation toolbar or standalone editor.
#[derive(Debug, Clone)]
pub enum EditorAction {
    None,
    Save,
    SaveAs,
    CopyToClipboard,
    Ocr,
    Cancel,
}

/// Interactive ShareX-style annotation editor state for standalone editing.
pub struct AnnotationEditorState {
    pub document: EditorDocument,
    pub source_file_path: Option<PathBuf>,
    pub active_tool: AnnotationTool,
    pub style: AnnotationStyle,
    pub zoom: f32,
    pub fit_to_window: bool,
    texture: TextureHandle,
    drag_start: Option<[f32; 2]>,
    drag_current: Option<[f32; 2]>,
    freehand_points: Vec<[f32; 2]>,
    moving_selected: bool,
    active_handle: Option<AnnotationHandle>,
    move_last_pos: Option<[f32; 2]>,
    crop_selection: Option<CaptureRect>,
    pending_text: Option<PendingTextBox>,
}

/// Pending inline text prompt for `Text` or `SpeechBalloon` placement.
#[derive(Debug, Clone)]
pub struct PendingTextBox {
    pub x: f32,
    pub y: f32,
    pub is_balloon: bool,
    pub text: String,
}

/// Preset color swatches matching ShareX's quick palette.
pub const PRESET_COLORS: &[[u8; 4]] = &[
    [235, 64, 52, 255],   // Red
    [255, 149, 0, 255],   // Orange
    [250, 204, 21, 255],  // Yellow
    [48, 164, 108, 255],  // Green
    [47, 124, 246, 255],  // Blue
    [168, 85, 247, 255],  // Purple
    [255, 255, 255, 255], // White
    [24, 24, 27, 255],    // Black
];

impl AnnotationEditorState {
    /// Creates a new editor around `image` and optional `source_file_path`.
    pub fn new(
        ctx: &egui::Context,
        image: RgbaImage,
        source_file_path: Option<PathBuf>,
    ) -> Self {
        let texture = upload_doc_texture(ctx, "editor_base", &image);
        Self {
            document: EditorDocument::new(image),
            source_file_path,
            active_tool: AnnotationTool::Arrow,
            style: AnnotationStyle::default(),
            zoom: 1.0,
            fit_to_window: true,
            texture,
            drag_start: None,
            drag_current: None,
            freehand_points: Vec::new(),
            moving_selected: false,
            active_handle: None,
            move_last_pos: None,
            crop_selection: None,
            pending_text: None,
        }
    }

    fn refresh_texture(&mut self, ctx: &egui::Context) {
        self.texture = upload_doc_texture(ctx, "editor_base", &self.document.base_image);
    }

    /// Renders the full standalone ShareX Image Editor view.
    pub fn render(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        palette: &AppPalette,
    ) -> EditorAction {
        let mut out_action = EditorAction::None;

        // Keyboard shortcuts: Ctrl+Z, Ctrl+Y, Delete, Ctrl+Wheel zoom, and single-key tool switching
        let (undo_key, redo_key, del_key, scroll_y) = ctx.input(|i| {
            let mut wheel_y = 0.0f32;
            if i.modifiers.ctrl && i.raw_scroll_delta.y.abs() > 0.1 {
                wheel_y = i.raw_scroll_delta.y;
            }
            if !i.modifiers.ctrl
                && !i.modifiers.alt
                && !ctx.wants_keyboard_input()
                && self.pending_text.is_none()
            {
                let mappings = [
                    (egui::Key::V, AnnotationTool::Select),
                    (egui::Key::R, AnnotationTool::Rectangle),
                    (egui::Key::E, AnnotationTool::Ellipse),
                    (egui::Key::L, AnnotationTool::Line),
                    (egui::Key::A, AnnotationTool::Arrow),
                    (egui::Key::P, AnnotationTool::Freehand),
                    (egui::Key::H, AnnotationTool::Highlighter),
                    (egui::Key::T, AnnotationTool::Text),
                    (egui::Key::B, AnnotationTool::Blur),
                    (egui::Key::X, AnnotationTool::Pixelate),
                    (egui::Key::N, AnnotationTool::StepBadge),
                    (egui::Key::C, AnnotationTool::Crop),
                ];
                for (key, tool) in mappings {
                    if i.key_pressed(key) {
                        self.active_tool = tool;
                    }
                }
            }
            (
                i.modifiers.ctrl && i.key_pressed(egui::Key::Z),
                i.modifiers.ctrl
                    && (i.key_pressed(egui::Key::Y)
                        || (i.modifiers.shift && i.key_pressed(egui::Key::Z))),
                i.key_pressed(egui::Key::Delete),
                wheel_y,
            )
        });
        if scroll_y.abs() > 0.1 {
            self.fit_to_window = false;
            if scroll_y > 0.0 {
                self.zoom = (self.zoom * 1.12).min(6.0);
            } else {
                self.zoom = (self.zoom * 0.89).max(0.15);
            }
        }
        if undo_key {
            self.document.undo();
        }
        if redo_key {
            self.document.redo();
        }
        if del_key && self.pending_text.is_none() {
            self.document.delete_selected();
        }

        // Top chrome: Save bar (top-left) + Edit tools dock (horizontally centered at top)
        let avail_w = ui.available_width();
        let save_w_id = Id::new("standalone_editor_save_w");
        let tools_w_id = Id::new("standalone_editor_tools_w");
        let cached_save_w = ui.ctx().data(|d| d.get_temp::<f32>(save_w_id)).unwrap_or(280.0);
        let cached_tools_w = ui.ctx().data(|d| d.get_temp::<f32>(tools_w_id)).unwrap_or(680.0);
        let mut toolbar_cmd = ToolbarCommand::None;

        if avail_w >= 1160.0 && avail_w >= cached_save_w + cached_tools_w + 28.0 {
            let row_left = ui.cursor().min.x;
            ui.horizontal(|ui| {
                let save_resp = ui.scope(|ui| {
                    toolbar_cmd = pick_cmd(
                        toolbar_cmd,
                        render_editor_save_bar(
                            ui,
                            palette,
                            true,
                            self.crop_selection.is_some(),
                        ),
                    );
                });
                ui.ctx().data_mut(|d| d.insert_temp(save_w_id, save_resp.response.rect.width()));

                let desired_tools_left =
                    (row_left + (avail_w - cached_tools_w) * 0.5).max(save_resp.response.rect.max.x + 12.0);
                let gap = (desired_tools_left - ui.cursor().min.x).max(8.0);
                ui.add_space(gap);

                let tools_resp = ui.scope(|ui| {
                    toolbar_cmd = pick_cmd(
                        toolbar_cmd,
                        render_editor_tools_bar(
                            ui,
                            palette,
                            &mut self.active_tool,
                            &mut self.style,
                            true,
                            self.document.can_undo(),
                            self.document.can_redo(),
                        ),
                    );
                });
                ui.ctx().data_mut(|d| d.insert_temp(tools_w_id, tools_resp.response.rect.width()));
            });
        } else {
            ui.horizontal(|ui| {
                let save_resp = ui.scope(|ui| {
                    toolbar_cmd = pick_cmd(
                        toolbar_cmd,
                        render_editor_save_bar(
                            ui,
                            palette,
                            true,
                            self.crop_selection.is_some(),
                        ),
                    );
                });
                ui.ctx().data_mut(|d| d.insert_temp(save_w_id, save_resp.response.rect.width()));
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let pad = ((avail_w - cached_tools_w) * 0.5).max(0.0);
                ui.add_space(pad);
                let tools_resp = ui.scope(|ui| {
                    toolbar_cmd = pick_cmd(
                        toolbar_cmd,
                        render_editor_tools_bar(
                            ui,
                            palette,
                            &mut self.active_tool,
                            &mut self.style,
                            true,
                            self.document.can_undo(),
                            self.document.can_redo(),
                        ),
                    );
                });
                ui.ctx().data_mut(|d| d.insert_temp(tools_w_id, tools_resp.response.rect.width()));
            });
        }

        match toolbar_cmd {
            ToolbarCommand::None => {}
            ToolbarCommand::Undo => {
                self.document.undo();
            }
            ToolbarCommand::Redo => {
                self.document.redo();
            }
            ToolbarCommand::DeleteSelected => {
                self.document.delete_selected();
            }
            ToolbarCommand::ClearAll => {
                self.document.clear_annotations();
            }
            ToolbarCommand::ApplyCrop => {
                if let Some(rect) = self.crop_selection.take() {
                    self.document.apply_crop(rect);
                    self.refresh_texture(ctx);
                }
            }
            ToolbarCommand::Save => out_action = EditorAction::Save,
            ToolbarCommand::SaveAs => out_action = EditorAction::SaveAs,
            ToolbarCommand::Copy => out_action = EditorAction::CopyToClipboard,
            ToolbarCommand::Ocr => out_action = EditorAction::Ocr,
            ToolbarCommand::Cancel => out_action = EditorAction::Cancel,
        }

        ui.add_space(6.0);

        // Sleek bordered zoom & metadata pill bar
        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(Stroke::new(1.0_f32, palette.card_border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(egui::Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let fit_btn = egui::Button::new(
                        RichText::new("Fit").color(if self.fit_to_window {
                            Color32::WHITE
                        } else {
                            palette.text_primary
                        }),
                    )
                    .fill(if self.fit_to_window {
                        palette.accent
                    } else {
                        palette.card_header_bg
                    })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if self.fit_to_window {
                            palette.accent
                        } else {
                            palette.card_border
                        },
                    ))
                    .min_size(Vec2::new(42.0, 24.0));
                    if ui.add(fit_btn).clicked() {
                        self.fit_to_window = true;
                    }

                    let is_100 = !self.fit_to_window && (self.zoom - 1.0).abs() < 0.01;
                    let z100_btn = egui::Button::new(
                        RichText::new("100%").color(if is_100 {
                            Color32::WHITE
                        } else {
                            palette.text_primary
                        }),
                    )
                    .fill(if is_100 {
                        palette.accent
                    } else {
                        palette.card_header_bg
                    })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if is_100 {
                            palette.accent
                        } else {
                            palette.card_border
                        },
                    ))
                    .min_size(Vec2::new(50.0, 24.0));
                    if ui.add(z100_btn).clicked() {
                        self.fit_to_window = false;
                        self.zoom = 1.0;
                    }

                    if ui
                        .add(
                            egui::Button::new("−")
                                .stroke(Stroke::new(1.0_f32, palette.card_border))
                                .min_size(Vec2::new(26.0, 24.0)),
                        )
                        .clicked()
                    {
                        self.fit_to_window = false;
                        self.zoom = (self.zoom * 0.8).max(0.15);
                    }
                    ui.label(
                        RichText::new(format!("{:.0}%", self.zoom * 100.0))
                            .monospace()
                            .size(12.5)
                            .color(palette.text_primary),
                    );
                    if ui
                        .add(
                            egui::Button::new("+")
                                .stroke(Stroke::new(1.0_f32, palette.card_border))
                                .min_size(Vec2::new(26.0, 24.0)),
                        )
                        .clicked()
                    {
                        self.fit_to_window = false;
                        self.zoom = (self.zoom * 1.25).min(6.0);
                    }
                    ui.separator();
                    ui.label(
                        RichText::new(format!(
                            "{} × {} px · {} annotations",
                            self.document.base_image.width(),
                            self.document.base_image.height(),
                            self.document.annotations.len()
                        ))
                        .size(12.5)
                        .color(palette.text_secondary),
                    );
                });
            });
        ui.add_space(6.0);

        // Inline text input popup when placing Text or SpeechBalloon
        if let Some(mut pending) = self.pending_text.take() {
            let mut commit = false;
            let mut cancel = false;
            egui::Frame::new()
                .fill(palette.card_bg)
                .stroke(Stroke::new(1.0_f32, palette.accent))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let label = if pending.is_balloon {
                            "Balloon Text:"
                        } else {
                            "Annotation Text:"
                        };
                        ui.label(RichText::new(label).strong().color(palette.text_primary));
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut pending.text).desired_width(260.0),
                        );
                        resp.request_focus();
                        if ui.button("Add").clicked()
                            || ctx.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            commit = true;
                        }
                        if ui.button("Cancel").clicked()
                            || ctx.input(|i| i.key_pressed(egui::Key::Escape))
                        {
                            cancel = true;
                        }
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
                self.document.push_annotation(ann);
            } else if !commit && !cancel {
                self.pending_text = Some(pending);
            }
        }

        // Main interactive studio canvas
        let is_dark = palette.mode == ThemeMode::Dark;
        let studio_bg = if is_dark {
            Color32::from_rgb(18, 20, 26)
        } else {
            Color32::from_rgb(226, 231, 240)
        };
        egui::Frame::new()
            .fill(studio_bg)
            .stroke(Stroke::new(1.0_f32, palette.card_border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                let avail = ui.available_size();
                let img_w = self.document.base_image.width().max(1) as f32;
                let img_h = self.document.base_image.height().max(1) as f32;
                if self.fit_to_window {
                    self.zoom = (avail.x / img_w).min(avail.y / img_h).min(2.0).max(0.1);
                }
                let draw_size = Vec2::new(img_w * self.zoom, img_h * self.zoom);

                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let pad_x = ((ui.available_width() - draw_size.x) * 0.5).max(0.0);
                        let pad_y = ((ui.available_height() - draw_size.y) * 0.5).max(0.0);
                        if pad_y > 0.0 {
                            ui.add_space(pad_y);
                        }
                        let (canvas_rect, resp) = ui.horizontal(|ui| {
                            if pad_x > 0.0 {
                                ui.add_space(pad_x);
                            }
                            ui.allocate_exact_size(draw_size, Sense::click_and_drag())
                        }).inner;
                        let painter = ui.painter_at(canvas_rect.expand(8.0));
                        painter.rect_filled(
                            canvas_rect.translate(Vec2::new(0.0, 3.0)).expand(2.0),
                            CornerRadius::same(3),
                            Color32::from_rgba_unmultiplied(0, 0, 0, if is_dark { 110 } else { 36 }),
                        );
                        painter.image(
                            self.texture.id(),
                            canvas_rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        painter.rect_stroke(
                            canvas_rect,
                            CornerRadius::ZERO,
                            Stroke::new(1.0_f32, palette.card_border),
                            StrokeKind::Outside,
                        );

                        let zoom = self.zoom;
                        let origin = canvas_rect.min;
                        let to_image = |pos: Pos2| -> [f32; 2] {
                            [
                                ((pos.x - origin.x) / zoom).clamp(0.0, img_w),
                                ((pos.y - origin.y) / zoom).clamp(0.0, img_h),
                            ]
                        };
                        let to_screen = |ix: f32, iy: f32| -> Pos2 {
                            Pos2::new(origin.x + ix * zoom, origin.y + iy * zoom)
                        };

                        self.handle_canvas_pointer(&resp, to_image);

                        let preview = build_in_progress_annotation(
                            self.active_tool,
                            &self.style,
                            self.drag_start,
                            self.drag_current,
                            &self.freehand_points,
                        );
                        let canvas_painter = ui.painter_at(canvas_rect);
                        paint_annotations_preview(
                            &canvas_painter,
                            &to_screen,
                            zoom,
                            &self.document.annotations,
                            self.document.selected_index,
                            preview.as_ref(),
                        );

                        if let Some(crop) = self.crop_selection {
                            let r = Rect::from_min_max(
                                to_screen(crop.x as f32, crop.y as f32),
                                to_screen(
                                    (crop.x + crop.width as i32) as f32,
                                    (crop.y + crop.height as i32) as f32,
                                ),
                            );
                            canvas_painter.rect_stroke(
                                r,
                                CornerRadius::ZERO,
                                Stroke::new(2.0_f32, palette.accent),
                                StrokeKind::Outside,
                            );
                        }
                    });
            });

        out_action
    }

    fn handle_canvas_pointer<F>(&mut self, resp: &egui::Response, to_image: F)
    where
        F: Fn(Pos2) -> [f32; 2],
    {
        let handle_tol = 10.0_f32 / self.zoom.max(0.25);
        if self.active_tool == AnnotationTool::Select {
            if let Some(pos) = resp.hover_pos() {
                let p = to_image(pos);
                if let Some(idx) = self.document.selected_index {
                    if let Some(ann) = self.document.annotations.get(idx) {
                        if let Some(handle) = ann.hit_test_handle(p[0], p[1], handle_tol) {
                            resp.ctx.set_cursor_icon(editor_handle_cursor(handle));
                        } else if ann.hit_test(p[0], p[1]) {
                            resp.ctx.set_cursor_icon(egui::CursorIcon::Move);
                        }
                    }
                }
            }
        }

        if resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let p = to_image(pos);
                match self.active_tool {
                    AnnotationTool::Select => {
                        self.document.selected_index = self.document.hit_test(p[0], p[1]);
                    }
                    AnnotationTool::StepBadge => {
                        let num = self.document.next_step_number;
                        self.document.push_annotation(Annotation::StepBadge {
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

        if resp.drag_started() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let p = to_image(pos);
                if self.active_tool == AnnotationTool::Select {
                    let hit_selected_handle = self.document.selected_index.and_then(|idx| {
                        self.document
                            .annotations
                            .get(idx)
                            .and_then(|ann| ann.hit_test_handle(p[0], p[1], handle_tol))
                    });
                    if let Some(handle) = hit_selected_handle {
                        self.document.checkpoint_undo();
                        self.active_handle = Some(handle);
                    } else if let Some(idx) = self.document.hit_test(p[0], p[1]) {
                        self.document.selected_index = Some(idx);
                        self.document.checkpoint_undo();
                        self.moving_selected = true;
                        self.move_last_pos = Some(p);
                    }
                } else {
                    self.drag_start = Some(p);
                    self.drag_current = Some(p);
                    if matches!(
                        self.active_tool,
                        AnnotationTool::Freehand | AnnotationTool::Highlighter
                    ) {
                        self.freehand_points = vec![p];
                    }
                }
            }
        }

        if resp.dragged() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let p = to_image(pos);
                if let (Some(idx), Some(handle)) = (self.document.selected_index, self.active_handle)
                {
                    if let Some(ann) = self.document.annotations.get_mut(idx) {
                        ann.apply_handle_drag(handle, p[0], p[1]);
                    }
                } else if self.moving_selected {
                    if let (Some(idx), Some(prev)) = (self.document.selected_index, self.move_last_pos) {
                        if let Some(ann) = self.document.annotations.get_mut(idx) {
                            ann.translate(p[0] - prev[0], p[1] - prev[1]);
                        }
                        self.move_last_pos = Some(p);
                    }
                } else if self.drag_start.is_some() {
                    self.drag_current = Some(p);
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
                    } else if self.active_tool == AnnotationTool::Crop {
                        if let Some(start) = self.drag_start {
                            self.crop_selection = Some(CaptureRect::from_points(
                                start[0].round() as i32,
                                start[1].round() as i32,
                                p[0].round() as i32,
                                p[1].round() as i32,
                            ));
                        }
                    }
                }
            }
        }

        if resp.drag_stopped() {
            self.moving_selected = false;
            self.active_handle = None;
            self.move_last_pos = None;
            if let Some(ann) = build_in_progress_annotation(
                self.active_tool,
                &self.style,
                self.drag_start,
                self.drag_current,
                &self.freehand_points,
            ) {
                self.document.push_annotation(ann);
            }
            self.drag_start = None;
            self.drag_current = None;
            self.freehand_points.clear();
        }
    }
}

fn editor_handle_cursor(handle: AnnotationHandle) -> egui::CursorIcon {
    match handle {
        AnnotationHandle::Start | AnnotationHandle::End => egui::CursorIcon::Crosshair,
        AnnotationHandle::NorthWest | AnnotationHandle::SouthEast => egui::CursorIcon::ResizeNwSe,
        AnnotationHandle::NorthEast | AnnotationHandle::SouthWest => egui::CursorIcon::ResizeNeSw,
    }
}

/// Commands emitted by the shared annotation toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarCommand {
    None,
    Undo,
    Redo,
    DeleteSelected,
    ClearAll,
    ApplyCrop,
    Save,
    SaveAs,
    Copy,
    Ocr,
    Cancel,
}

fn pick_cmd(current: ToolbarCommand, next: ToolbarCommand) -> ToolbarCommand {
    if next != ToolbarCommand::None {
        next
    } else {
        current
    }
}

fn dock_frame(palette: &AppPalette, margin: egui::Margin) -> egui::Frame {
    egui::Frame::new()
        .fill(palette.toolbar_bg)
        .stroke(Stroke::new(1.0_f32, palette.toolbar_border))
        .corner_radius(CornerRadius::same(10))
        .shadow(Shadow {
            offset: [0, 3],
            blur: 10,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(
                0,
                0,
                0,
                if palette.mode == ThemeMode::Dark { 95 } else { 34 },
            ),
        })
        .inner_margin(margin)
}

/// Renders the compact Save & output action bar anchored at the top-left of the editor or overlay.
pub fn render_editor_save_bar(
    ui: &mut Ui,
    palette: &AppPalette,
    show_save_as: bool,
    crop_ready: bool,
) -> ToolbarCommand {
    let mut cmd = ToolbarCommand::None;

    dock_frame(palette, egui::Margin::symmetric(8, 6)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;

            let save_fill = Color32::from_rgb(22, 163, 74);
            let save_border = Color32::from_rgb(21, 128, 61);
            let save_btn = egui::Button::new(RichText::new("Save").strong().color(Color32::WHITE))
                .fill(save_fill)
                .stroke(Stroke::new(1.0_f32, save_border))
                .corner_radius(CornerRadius::same(6))
                .min_size(Vec2::new(68.0, 30.0));
            if ui.add(save_btn).on_hover_text("Save capture & copy to clipboard (Enter)").clicked() {
                cmd = ToolbarCommand::Save;
            }

            let copy_btn = egui::Button::new(RichText::new("Copy").color(Color32::WHITE))
                .fill(palette.accent)
                .stroke(Stroke::new(1.0_f32, palette.accent))
                .corner_radius(CornerRadius::same(6))
                .min_size(Vec2::new(56.0, 30.0));
            if ui.add(copy_btn).on_hover_text("Copy image to clipboard (Ctrl+C)").clicked() {
                cmd = ToolbarCommand::Copy;
            }

            if show_save_as {
                let save_as_btn = egui::Button::new("Save As...")
                    .stroke(Stroke::new(1.0_f32, palette.card_border))
                    .corner_radius(CornerRadius::same(6))
                    .min_size(Vec2::new(74.0, 30.0));
                if ui.add(save_as_btn).clicked() {
                    cmd = ToolbarCommand::SaveAs;
                }
            }

            if show_save_as && crop_ready {
                let crop_btn =
                    egui::Button::new(RichText::new("Apply Crop").strong().color(Color32::WHITE))
                        .fill(save_fill)
                        .stroke(Stroke::new(1.0_f32, save_border))
                        .corner_radius(CornerRadius::same(6))
                        .min_size(Vec2::new(86.0, 30.0));
                if ui.add(crop_btn).clicked() {
                    cmd = ToolbarCommand::ApplyCrop;
                }
            }

            let ocr_btn = egui::Button::new("OCR")
                .stroke(Stroke::new(1.0_f32, palette.card_border))
                .corner_radius(CornerRadius::same(6))
                .min_size(Vec2::new(46.0, 30.0));
            if ui.add(ocr_btn).on_hover_text("Extract text via Windows OCR").clicked() {
                cmd = ToolbarCommand::Ocr;
            }

            let cancel_btn = egui::Button::new("Cancel")
                .stroke(Stroke::new(1.0_f32, palette.card_border))
                .corner_radius(CornerRadius::same(6))
                .min_size(Vec2::new(58.0, 30.0));
            if ui.add(cancel_btn).on_hover_text("Cancel (Esc)").clicked() {
                cmd = ToolbarCommand::Cancel;
            }
        });
    });

    cmd
}

/// Renders the horizontally-centered Edit Tools dock + contextual style strip at the top of the screen.
pub fn render_editor_tools_bar(
    ui: &mut Ui,
    palette: &AppPalette,
    active_tool: &mut AnnotationTool,
    style: &mut AnnotationStyle,
    show_crop: bool,
    can_undo: bool,
    can_redo: bool,
) -> ToolbarCommand {
    let mut cmd = ToolbarCommand::None;

    dock_frame(palette, egui::Margin::symmetric(12, 7)).show(ui, |ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;

                let mut groups: Vec<&[AnnotationTool]> = vec![
                    &[AnnotationTool::Select],
                    &[
                        AnnotationTool::Rectangle,
                        AnnotationTool::Ellipse,
                        AnnotationTool::Line,
                        AnnotationTool::Arrow,
                    ],
                    &[AnnotationTool::Freehand, AnnotationTool::Highlighter],
                    &[
                        AnnotationTool::Text,
                        AnnotationTool::SpeechBalloon,
                        AnnotationTool::StepBadge,
                    ],
                    &[AnnotationTool::Blur, AnnotationTool::Pixelate],
                ];
                let crop_group = [AnnotationTool::Crop];
                if show_crop {
                    groups.push(&crop_group);
                }

                for (group_idx, group) in groups.iter().enumerate() {
                    if group_idx > 0 {
                        ui.separator();
                    }
                    for &tool in *group {
                        let selected = *active_tool == tool;
                        let (btn_rect, resp) =
                            ui.allocate_exact_size(Vec2::new(34.0, 30.0), Sense::click());
                        let fill = if selected {
                            palette.accent
                        } else if resp.hovered() {
                            palette.hover_bg
                        } else {
                            palette.card_bg
                        };
                        let fg = if selected {
                            Color32::WHITE
                        } else {
                            palette.text_primary
                        };
                        let border = if selected {
                            palette.accent
                        } else if resp.hovered() {
                            palette.accent
                        } else {
                            palette.card_border
                        };
                        ui.painter().rect_filled(btn_rect, CornerRadius::same(6), fill);
                        ui.painter().rect_stroke(
                            btn_rect,
                            CornerRadius::same(6),
                            Stroke::new(1.0_f32, border),
                            StrokeKind::Inside,
                        );
                        paint_tool_icon(ui.painter(), btn_rect, tool, fg);
                        if resp.on_hover_text(tool.label()).clicked() {
                            *active_tool = tool;
                        }
                    }
                }

                ui.separator();
                let undo_btn = egui::Button::new("Undo")
                    .stroke(Stroke::new(1.0_f32, palette.card_border))
                    .corner_radius(CornerRadius::same(6))
                    .min_size(Vec2::new(48.0, 30.0));
                if ui
                    .add_enabled(can_undo, undo_btn)
                    .on_hover_text("Ctrl+Z")
                    .clicked()
                {
                    cmd = ToolbarCommand::Undo;
                }

                let redo_btn = egui::Button::new("Redo")
                    .stroke(Stroke::new(1.0_f32, palette.card_border))
                    .corner_radius(CornerRadius::same(6))
                    .min_size(Vec2::new(48.0, 30.0));
                if ui
                    .add_enabled(can_redo, redo_btn)
                    .on_hover_text("Ctrl+Y")
                    .clicked()
                {
                    cmd = ToolbarCommand::Redo;
                }

                let del_btn = egui::Button::new("Del")
                    .stroke(Stroke::new(1.0_f32, palette.card_border))
                    .corner_radius(CornerRadius::same(6))
                    .min_size(Vec2::new(40.0, 30.0));
                if ui.add(del_btn).on_hover_text("Delete selected (Del)").clicked() {
                    cmd = ToolbarCommand::DeleteSelected;
                }

                let clear_btn = egui::Button::new("Clear")
                    .stroke(Stroke::new(1.0_f32, palette.card_border))
                    .corner_radius(CornerRadius::same(6))
                    .min_size(Vec2::new(46.0, 30.0));
                if ui
                    .add_enabled(can_undo, clear_btn)
                    .on_hover_text("Clear all annotations")
                    .clicked()
                {
                    cmd = ToolbarCommand::ClearAll;
                }
            });

            ui.add_space(5.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new("Color:").size(12.0).color(palette.text_secondary));
                for &swatch in PRESET_COLORS {
                    let c = Color32::from_rgba_unmultiplied(swatch[0], swatch[1], swatch[2], swatch[3]);
                    let is_active = style.stroke_color == swatch;
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(18.0, 18.0), Sense::click());
                    let center = rect.center();
                    ui.painter().circle_filled(center, 7.5, c);
                    ui.painter().circle_stroke(
                        center,
                        7.5,
                        Stroke::new(1.0_f32, palette.card_border),
                    );
                    if is_active {
                        ui.painter().circle_stroke(
                            center,
                            9.5,
                            Stroke::new(2.0_f32, palette.accent),
                        );
                    }
                    if resp.clicked() {
                        style.stroke_color = swatch;
                    }
                }
                ui.color_edit_button_srgba_unmultiplied(&mut style.stroke_color);

                ui.separator();
                ui.add(
                    egui::Slider::new(&mut style.stroke_width, 1.0..=20.0)
                        .text("Width")
                        .max_decimals(0),
                );

                let mut fill_enabled = style.fill_color.is_some();
                if styled_checkbox(ui, palette, &mut fill_enabled, "Fill").changed() {
                    style.fill_color = if fill_enabled {
                        Some([
                            style.stroke_color[0],
                            style.stroke_color[1],
                            style.stroke_color[2],
                            70,
                        ])
                    } else {
                        None
                    };
                }

                if matches!(
                    *active_tool,
                    AnnotationTool::Text | AnnotationTool::SpeechBalloon
                ) {
                    ui.separator();
                    ui.add(
                        egui::Slider::new(&mut style.font_size, 10.0..=56.0)
                            .text("Font")
                            .max_decimals(0),
                    );
                }
                if *active_tool == AnnotationTool::Blur {
                    ui.separator();
                    ui.add(egui::Slider::new(&mut style.blur_radius, 2..=24).text("Blur Radius"));
                }
                if *active_tool == AnnotationTool::Pixelate {
                    ui.separator();
                    ui.add(
                        egui::Slider::new(&mut style.pixelate_block_size, 4..=36).text("Pixel Size"),
                    );
                }
            });
        });
    });

    cmd
}

/// Constructs an annotation from active drag geometry when creating shapes.
pub fn build_in_progress_annotation(
    tool: AnnotationTool,
    style: &AnnotationStyle,
    start: Option<[f32; 2]>,
    current: Option<[f32; 2]>,
    freehand: &[[f32; 2]],
) -> Option<Annotation> {
    let (s, c) = (start?, current?);
    let dx = (c[0] - s[0]).abs();
    let dy = (c[1] - s[1]).abs();
    if dx < 2.0 && dy < 2.0 && freehand.len() < 2 {
        return None;
    }
    let rx = s[0].min(c[0]);
    let ry = s[1].min(c[1]);
    let rw = dx.max(1.0);
    let rh = dy.max(1.0);

    match tool {
        AnnotationTool::Rectangle => Some(Annotation::Rectangle {
            x: rx,
            y: ry,
            width: rw,
            height: rh,
            stroke_color: style.stroke_color,
            fill_color: style.fill_color,
            stroke_width: style.stroke_width,
        }),
        AnnotationTool::Ellipse => Some(Annotation::Ellipse {
            x: rx,
            y: ry,
            width: rw,
            height: rh,
            stroke_color: style.stroke_color,
            fill_color: style.fill_color,
            stroke_width: style.stroke_width,
        }),
        AnnotationTool::Line => Some(Annotation::Line {
            x1: s[0],
            y1: s[1],
            x2: c[0],
            y2: c[1],
            color: style.stroke_color,
            stroke_width: style.stroke_width,
        }),
        AnnotationTool::Arrow => Some(Annotation::Arrow {
            x1: s[0],
            y1: s[1],
            x2: c[0],
            y2: c[1],
            color: style.stroke_color,
            stroke_width: style.stroke_width,
        }),
        AnnotationTool::Freehand => Some(Annotation::Freehand {
            points: freehand.to_vec(),
            color: style.stroke_color,
            stroke_width: style.stroke_width,
        }),
        AnnotationTool::Highlighter => Some(Annotation::Highlighter {
            points: freehand.to_vec(),
            color: style.stroke_color,
            stroke_width: style.stroke_width.max(14.0),
        }),
        AnnotationTool::Blur => Some(Annotation::Blur {
            x: rx,
            y: ry,
            width: rw,
            height: rh,
            radius: style.blur_radius,
        }),
        AnnotationTool::Pixelate => Some(Annotation::Pixelate {
            x: rx,
            y: ry,
            width: rw,
            height: rh,
            block_size: style.pixelate_block_size,
        }),
        _ => None,
    }
}

/// Paints interactive GPU previews of all committed annotations + active drag preview.
pub fn paint_annotations_preview<F>(
    painter: &egui::Painter,
    to_screen: &F,
    zoom: f32,
    annotations: &[Annotation],
    selected_index: Option<usize>,
    in_progress: Option<&Annotation>,
) where
    F: Fn(f32, f32) -> Pos2,
{
    for (idx, ann) in annotations.iter().enumerate() {
        paint_single_annotation(painter, to_screen, zoom, ann);
        if selected_index == Some(idx) {
            let accent = Color32::from_rgb(56, 189, 248);
            match ann {
                Annotation::Line { x1, y1, x2, y2, .. }
                | Annotation::Arrow { x1, y1, x2, y2, .. } => {
                    for pt in [to_screen(*x1, *y1), to_screen(*x2, *y2)] {
                        painter.circle_filled(pt, 4.5, Color32::WHITE);
                        painter.circle_stroke(pt, 4.5, Stroke::new(1.5_f32, accent));
                    }
                }
                _ => {
                    let (x0, y0, x1, y1) = ann.bounding_box();
                    let sel_rect = Rect::from_min_max(to_screen(x0, y0), to_screen(x1, y1)).expand(4.0);
                    painter.rect_stroke(
                        sel_rect,
                        CornerRadius::same(2),
                        Stroke::new(1.5_f32, accent),
                        StrokeKind::Outside,
                    );
                    let c = sel_rect.center();
                    for handle_pt in [
                        sel_rect.left_top(),
                        Pos2::new(c.x, sel_rect.top()),
                        sel_rect.right_top(),
                        Pos2::new(sel_rect.right(), c.y),
                        sel_rect.right_bottom(),
                        Pos2::new(c.x, sel_rect.bottom()),
                        sel_rect.left_bottom(),
                        Pos2::new(sel_rect.left(), c.y),
                    ] {
                        let hr = Rect::from_center_size(handle_pt, Vec2::new(7.0, 7.0));
                        painter.rect_filled(hr, CornerRadius::same(1), Color32::WHITE);
                        painter.rect_stroke(
                            hr,
                            CornerRadius::same(1),
                            Stroke::new(1.5_f32, accent),
                            StrokeKind::Outside,
                        );
                    }
                }
            }
        }
    }
    if let Some(ann) = in_progress {
        paint_single_annotation(painter, to_screen, zoom, ann);
    }
}

fn to_color32(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

fn paint_single_annotation<F>(
    painter: &egui::Painter,
    to_screen: &F,
    zoom: f32,
    ann: &Annotation,
) where
    F: Fn(f32, f32) -> Pos2,
{
    match ann {
        Annotation::Rectangle {
            x,
            y,
            width,
            height,
            stroke_color,
            fill_color,
            stroke_width,
        } => {
            let r = Rect::from_min_max(to_screen(*x, *y), to_screen(x + width, y + height));
            let sw = (*stroke_width * zoom).max(1.0);
            let shadow = Color32::from_rgba_unmultiplied(0, 0, 0, 75);
            painter.rect_stroke(
                r.translate(Vec2::new(1.5, 2.0)),
                CornerRadius::ZERO,
                Stroke::new(sw, shadow),
                StrokeKind::Middle,
            );
            if let Some(fill) = fill_color {
                painter.rect_filled(r, CornerRadius::ZERO, to_color32(*fill));
            }
            painter.rect_stroke(
                r,
                CornerRadius::ZERO,
                Stroke::new(sw, to_color32(*stroke_color)),
                StrokeKind::Middle,
            );
        }
        Annotation::Ellipse {
            x,
            y,
            width,
            height,
            stroke_color,
            fill_color,
            stroke_width,
        } => {
            let r = Rect::from_min_max(to_screen(*x, *y), to_screen(x + width, y + height));
            let center = r.center();
            let rx = r.width() * 0.5;
            let ry = r.height() * 0.5;
            let sw = (*stroke_width * zoom).max(1.0);
            let pts: Vec<Pos2> = (0..48)
                .map(|i| {
                    let a = (i as f32 / 48.0) * std::f32::consts::TAU;
                    Pos2::new(center.x + rx * a.cos(), center.y + ry * a.sin())
                })
                .collect();
            let shadow_pts: Vec<Pos2> = pts.iter().map(|p| *p + Vec2::new(1.5, 2.0)).collect();
            painter.add(egui::Shape::closed_line(
                shadow_pts,
                Stroke::new(sw, Color32::from_rgba_unmultiplied(0, 0, 0, 75)),
            ));
            if let Some(fill) = fill_color {
                painter.add(egui::Shape::convex_polygon(
                    pts.clone(),
                    to_color32(*fill),
                    Stroke::NONE,
                ));
            }
            painter.add(egui::Shape::closed_line(
                pts,
                Stroke::new(sw, to_color32(*stroke_color)),
            ));
        }
        Annotation::Line {
            x1,
            y1,
            x2,
            y2,
            color,
            stroke_width,
        } => {
            let a = to_screen(*x1, *y1);
            let b = to_screen(*x2, *y2);
            let sw = (*stroke_width * zoom).max(1.0);
            painter.line_segment(
                [a + Vec2::new(1.5, 2.0), b + Vec2::new(1.5, 2.0)],
                Stroke::new(sw, Color32::from_rgba_unmultiplied(0, 0, 0, 75)),
            );
            painter.line_segment([a, b], Stroke::new(sw, to_color32(*color)));
        }
        Annotation::Arrow {
            x1,
            y1,
            x2,
            y2,
            color,
            stroke_width,
        } => {
            let p1 = to_screen(*x1, *y1);
            let p2 = to_screen(*x2, *y2);
            let sw = (*stroke_width * zoom).max(1.5);
            let col = to_color32(*color);
            let dx = p2.x - p1.x;
            let dy = p2.y - p1.y;
            let len = (dx * dx + dy * dy).sqrt().max(1.0);
            let ux = dx / len;
            let uy = dy / len;
            let head_len = (sw * 4.6).clamp(14.0, len * 0.55);
            let head_half_w = head_len * 0.42;
            let notch_len = head_len * 0.78;
            let shaft_end = Pos2::new(p2.x - ux * notch_len, p2.y - uy * notch_len);
            let base = Pos2::new(p2.x - ux * head_len, p2.y - uy * head_len);
            let px = -uy;
            let py = ux;
            let left_wing = Pos2::new(base.x + px * head_half_w, base.y + py * head_half_w);
            let right_wing = Pos2::new(base.x - px * head_half_w, base.y - py * head_half_w);

            let paint_arrow = |offset: Vec2, c: Color32| {
                painter.circle_filled(p1 + offset, sw * 0.5, c);
                painter.line_segment([p1 + offset, shaft_end + offset], Stroke::new(sw, c));
                painter.add(egui::Shape::convex_polygon(
                    vec![p2 + offset, left_wing + offset, shaft_end + offset],
                    c,
                    Stroke::NONE,
                ));
                painter.add(egui::Shape::convex_polygon(
                    vec![p2 + offset, shaft_end + offset, right_wing + offset],
                    c,
                    Stroke::NONE,
                ));
            };

            paint_arrow(Vec2::new(1.5, 2.0), Color32::from_rgba_unmultiplied(0, 0, 0, 80));
            paint_arrow(Vec2::ZERO, col);
        }
        Annotation::Freehand {
            points,
            color,
            stroke_width,
        } => {
            if points.len() >= 2 {
                let screen_pts: Vec<Pos2> = points.iter().map(|p| to_screen(p[0], p[1])).collect();
                painter.add(egui::Shape::line(
                    screen_pts,
                    Stroke::new((*stroke_width * zoom).max(1.0), to_color32(*color)),
                ));
            }
        }
        Annotation::Highlighter {
            points,
            color,
            stroke_width,
        } => {
            if points.len() >= 2 {
                let mut c = *color;
                c[3] = ((c[3] as f32) * 0.35).round() as u8;
                let screen_pts: Vec<Pos2> = points.iter().map(|p| to_screen(p[0], p[1])).collect();
                painter.add(egui::Shape::line(
                    screen_pts,
                    Stroke::new((stroke_width.max(14.0) * zoom).max(4.0), to_color32(c)),
                ));
            }
        }
        Annotation::Text {
            x,
            y,
            text,
            color,
            font_size,
            background_color,
        } => {
            let pos = to_screen(*x, *y);
            let fsize = (*font_size * zoom).max(8.0);
            if let Some(bg) = background_color {
                let est_w = (text.chars().count().max(1) as f32) * fsize * 0.6 + 10.0;
                let rect = Rect::from_min_size(pos - Vec2::new(4.0, 2.0), Vec2::new(est_w, fsize * 1.35));
                painter.rect_filled(rect, CornerRadius::same(3), to_color32(*bg));
            }
            painter.text(
                pos,
                Align2::LEFT_TOP,
                text,
                FontId::proportional(fsize),
                to_color32(*color),
            );
        }
        Annotation::SpeechBalloon {
            x,
            y,
            width,
            height,
            tail_x,
            tail_y,
            text,
            stroke_color,
            fill_color,
            text_color,
            stroke_width,
            font_size,
        } => {
            let r = Rect::from_min_max(to_screen(*x, *y), to_screen(x + width, y + height));
            let tail = to_screen(*tail_x, *tail_y);
            let c = r.center();
            painter.add(egui::Shape::convex_polygon(
                vec![Pos2::new(c.x - 10.0, c.y), tail, Pos2::new(c.x + 10.0, c.y)],
                to_color32(*fill_color),
                Stroke::new((*stroke_width * zoom * 0.7).max(1.0), to_color32(*stroke_color)),
            ));
            painter.rect_filled(r, CornerRadius::same(6), to_color32(*fill_color));
            painter.rect_stroke(
                r,
                CornerRadius::same(6),
                Stroke::new((*stroke_width * zoom).max(1.0), to_color32(*stroke_color)),
                StrokeKind::Middle,
            );
            painter.text(
                r.min + Vec2::new(8.0 * zoom, 8.0 * zoom),
                Align2::LEFT_TOP,
                text,
                FontId::proportional((*font_size * zoom).max(8.0)),
                to_color32(*text_color),
            );
        }
        Annotation::StepBadge {
            x,
            y,
            number,
            radius,
            fill_color,
            text_color,
        } => {
            let center = to_screen(*x, *y);
            let r = (*radius * zoom).max(8.0);
            painter.circle_filled(
                center + Vec2::new(1.5, 2.0),
                r,
                Color32::from_rgba_unmultiplied(0, 0, 0, 80),
            );
            painter.circle_filled(center, r, to_color32(*fill_color));
            painter.circle_stroke(center, r, Stroke::new(2.0_f32, Color32::WHITE));
            painter.text(
                center,
                Align2::CENTER_CENTER,
                number.to_string(),
                FontId::proportional(r * 1.15),
                to_color32(*text_color),
            );
        }
        Annotation::Blur {
            x,
            y,
            width,
            height,
            ..
        } => {
            let r = Rect::from_min_max(to_screen(*x, *y), to_screen(x + width, y + height));
            painter.rect_filled(
                r,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(120, 140, 170, 110),
            );
            painter.rect_stroke(
                r,
                CornerRadius::ZERO,
                Stroke::new(1.5_f32, Color32::from_rgb(120, 180, 255)),
                StrokeKind::Inside,
            );
            painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                "BLUR",
                FontId::proportional(11.0),
                Color32::WHITE,
            );
        }
        Annotation::Pixelate {
            x,
            y,
            width,
            height,
            ..
        } => {
            let r = Rect::from_min_max(to_screen(*x, *y), to_screen(x + width, y + height));
            painter.rect_filled(
                r,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(90, 90, 105, 125),
            );
            painter.rect_stroke(
                r,
                CornerRadius::ZERO,
                Stroke::new(1.5_f32, Color32::from_rgb(250, 204, 21)),
                StrokeKind::Inside,
            );
            painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                "PIXELATE",
                FontId::proportional(11.0),
                Color32::WHITE,
            );
        }
    }
}

fn upload_doc_texture(ctx: &egui::Context, name: &str, img: &RgbaImage) -> TextureHandle {
    let color_img = ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    );
    ctx.load_texture(name, color_img, TextureOptions::LINEAR)
}