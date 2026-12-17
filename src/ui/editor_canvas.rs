use crate::capture::{read_image_from_clipboard, CaptureRect};
use crate::config::ThemeMode;
use crate::editor::model::AnnotationHandle;
use crate::editor::{
    blur_region_patch, format_step_value, magnify_circle_patch,
    pixelate_region_patch, Annotation, AnnotationStyle, AnnotationTool, CutoutStyle,
    EditorDocument, FontFamilyChoice, StepStyle, StickerKind,
};
use crate::ui::icons::{icon_text_chevron_button, paint_tool_icon, SidebarIcon};
use crate::ui::theme::{styled_checkbox, with_usage_tip, AppPalette};
use egui::{
    Align2, Color32, ColorImage, CornerRadius, FontId, Id, Pos2, Rect, RichText, Sense, Shadow,
    Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2,
};
use image::RgbaImage;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// Actions returned by the floating ShareX annotation toolbar or standalone editor.
#[derive(Debug, Clone)]
pub enum EditorAction {
    None,
    Save,
    SaveAs,
    CopyToClipboard,
    Pin,
    Ocr,
    Print,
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
    effect_cache: HashMap<String, TextureHandle>,
    drag_start: Option<[f32; 2]>,
    drag_current: Option<[f32; 2]>,
    freehand_points: Vec<[f32; 2]>,
    moving_selected: bool,
    active_handle: Option<AnnotationHandle>,
    move_last_pos: Option<[f32; 2]>,
    crop_selection: Option<CaptureRect>,
    pending_text: Option<PendingTextBox>,
    pub show_canvas_ops: bool,
    pub show_history_panel: bool,
    resize_w_buf: String,
    resize_h_buf: String,
    watermark_text: String,
    selected_undo_armed: bool,
    last_selected_index: Option<usize>,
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
        let rw = image.width().to_string();
        let rh = image.height().to_string();
        Self {
            document: EditorDocument::new(image),
            source_file_path,
            active_tool: AnnotationTool::Arrow,
            style: AnnotationStyle::default(),
            zoom: 1.0,
            fit_to_window: true,
            texture,
            effect_cache: HashMap::new(),
            drag_start: None,
            drag_current: None,
            freehand_points: Vec::new(),
            moving_selected: false,
            active_handle: None,
            move_last_pos: None,
            crop_selection: None,
            pending_text: None,
            show_canvas_ops: false,
            show_history_panel: false,
            resize_w_buf: rw,
            resize_h_buf: rh,
            watermark_text: "RustyShare".to_string(),
            selected_undo_armed: false,
            last_selected_index: None,
        }
    }

    /// Replaces the current editor document with a newly loaded or pasted image.
    pub fn load_image(&mut self, ctx: &egui::Context, image: RgbaImage, path: Option<PathBuf>) {
        self.resize_w_buf = image.width().to_string();
        self.resize_h_buf = image.height().to_string();
        self.document = EditorDocument::new(image);
        self.source_file_path = path;
        self.crop_selection = None;
        self.pending_text = None;
        self.fit_to_window = true;
        self.refresh_texture(ctx);
    }

    fn refresh_texture(&mut self, ctx: &egui::Context) {
        self.texture = upload_doc_texture(ctx, "editor_base", &self.document.base_image);
        self.effect_cache.clear();
        self.resize_w_buf = self.document.base_image.width().to_string();
        self.resize_h_buf = self.document.base_image.height().to_string();
    }

    fn insert_overlay_image(&mut self, img: RgbaImage) {
        let iw = img.width().max(1);
        let ih = img.height().max(1);
        let scale = (420.0 / iw as f32).min(320.0 / ih as f32).min(1.0);
        let disp_w = (iw as f32 * scale).max(24.0);
        let disp_h = (ih as f32 * scale).max(24.0);
        let x = ((self.document.base_image.width() as f32 - disp_w) * 0.5).max(8.0);
        let y = ((self.document.base_image.height() as f32 - disp_h) * 0.5).max(8.0);
        self.document.push_annotation(Annotation::ImageOverlay {
            x,
            y,
            width: disp_w,
            height: disp_h,
            image_width: iw,
            image_height: ih,
            rgba_pixels: img.into_raw(),
        });
        self.active_tool = AnnotationTool::Select;
    }

    /// Renders the full standalone ShareX Image Editor view.
    pub fn render(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        palette: &AppPalette,
    ) -> EditorAction {
        let mut out_action = EditorAction::None;

        // Keyboard shortcuts: Ctrl+Z, Ctrl+Y, Ctrl+V, Delete, Ctrl+Wheel zoom, and single-key tool switching
        let wants_keyboard_input = ctx.wants_keyboard_input();
        let (undo_key, redo_key, paste_key, del_key, scroll_y, dropped_files) = ctx.input(|i| {
            let mut wheel_y = 0.0f32;
            if i.modifiers.ctrl && i.raw_scroll_delta.y.abs() > 0.1 {
                wheel_y = i.raw_scroll_delta.y;
            }
            if !i.modifiers.ctrl
                && !i.modifiers.alt
                && !wants_keyboard_input
                && self.pending_text.is_none()
            {
                let mappings = [
                    (egui::Key::V, AnnotationTool::Select),
                    (egui::Key::R, AnnotationTool::Rectangle),
                    (egui::Key::E, AnnotationTool::Ellipse),
                    (egui::Key::L, AnnotationTool::Line),
                    (egui::Key::A, AnnotationTool::Arrow),
                    (egui::Key::Q, AnnotationTool::CurvedArrow),
                    (egui::Key::P, AnnotationTool::Freehand),
                    (egui::Key::H, AnnotationTool::Highlighter),
                    (egui::Key::T, AnnotationTool::Text),
                    (egui::Key::B, AnnotationTool::Blur),
                    (egui::Key::X, AnnotationTool::Pixelate),
                    (egui::Key::S, AnnotationTool::Spotlight),
                    (egui::Key::M, AnnotationTool::Magnifier),
                    (egui::Key::K, AnnotationTool::SmartEraser),
                    (egui::Key::N, AnnotationTool::StepBadge),
                    (egui::Key::J, AnnotationTool::Sticker),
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
                i.modifiers.ctrl && !wants_keyboard_input && i.key_pressed(egui::Key::V),
                i.key_pressed(egui::Key::Delete) && !wants_keyboard_input,
                wheel_y,
                i.raw.dropped_files.clone(),
            )
        });
        for file in dropped_files {
            if let Some(path) = file.path {
                if let Ok(img) = image::open(&path) {
                    self.load_image(ctx, img.to_rgba8(), Some(path));
                    break;
                }
            }
        }
        if paste_key {
            if let Ok(img) = read_image_from_clipboard() {
                self.insert_overlay_image(img);
            }
        }
        if scroll_y.abs() > 0.1 {
            self.fit_to_window = false;
            if scroll_y > 0.0 {
                self.zoom = (self.zoom * 1.12).min(6.0);
            } else {
                self.zoom = (self.zoom * 0.89).max(0.15);
            }
        }
        if undo_key && self.document.undo() {
            self.refresh_texture(ctx);
        }
        if redo_key && self.document.redo() {
            self.refresh_texture(ctx);
        }
        if del_key && self.pending_text.is_none() {
            self.document.delete_selected();
        }
        if self.document.selected_index != self.last_selected_index {
            self.last_selected_index = self.document.selected_index;
            self.selected_undo_armed = true;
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
                if self.document.undo() {
                    self.refresh_texture(ctx);
                }
            }
            ToolbarCommand::Redo => {
                if self.document.redo() {
                    self.refresh_texture(ctx);
                }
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
            ToolbarCommand::Pin => out_action = EditorAction::Pin,
            ToolbarCommand::Ocr => out_action = EditorAction::Ocr,
            ToolbarCommand::Print => out_action = EditorAction::Print,
            ToolbarCommand::ImportSticker => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Sticker Images", &["png", "jpg", "jpeg", "gif", "webp", "bmp"])
                    .pick_file()
                {
                    if let Ok(img) = image::open(&path) {
                        self.insert_overlay_image(img.to_rgba8());
                    }
                }
            }
            ToolbarCommand::InsertEmoji(symbol) => {
                if let Some(image) = crate::editor::rasterizer::render_emoji_stamp(symbol) {
                    self.insert_overlay_image(image);
                }
            }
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
                    ui.spacing_mut().interact_size.y = 26.0;
                    ui.spacing_mut().item_spacing.x = 6.0;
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
                    if with_usage_tip(
                        ui.add(fit_btn),
                        "Fit Image to Window",
                        "Scale canvas automatically so the entire image stays visible.",
                    )
                    .clicked()
                    {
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
                    if with_usage_tip(
                        ui.add(z100_btn),
                        "Actual Pixel Size (100%)",
                        "View image at 1:1 native pixel resolution for crisp detail editing.",
                    )
                    .clicked()
                    {
                        self.fit_to_window = false;
                        self.zoom = 1.0;
                    }

                    if with_usage_tip(
                        ui.add(
                            egui::Button::new("−")
                                .stroke(Stroke::new(1.0_f32, palette.card_border))
                                .min_size(Vec2::new(26.0, 24.0)),
                        ),
                        "Zoom Out",
                        "Reduce canvas magnification (or hold Ctrl + scroll down).",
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
                    if with_usage_tip(
                        ui.add(
                            egui::Button::new("+")
                                .stroke(Stroke::new(1.0_f32, palette.card_border))
                                .min_size(Vec2::new(26.0, 24.0)),
                        ),
                        "Zoom In",
                        "Magnify canvas up to 600% (or hold Ctrl + scroll up).",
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
                    ui.separator();
                    if with_usage_tip(
                        ui.add(egui::Button::new("Open...").min_size(Vec2::new(0.0, 26.0))),
                        "Open Image File into Editor",
                        "Browse any PNG, JPG, GIF, BMP, or WebP file (or drag-and-drop onto window).",
                    )
                    .clicked()
                    {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Images", &["png", "jpg", "jpeg", "gif", "bmp", "webp"])
                            .pick_file()
                        {
                            if let Ok(img) = image::open(&path) {
                                self.load_image(ctx, img.to_rgba8(), Some(path));
                            }
                        }
                    }
                    if with_usage_tip(
                        ui.add(egui::Button::new("Paste Overlay").min_size(Vec2::new(0.0, 26.0))),
                        "Paste Clipboard Image Layer",
                        "Inserts current clipboard image as a movable/resizable overlay (shortcut: Ctrl+V).",
                    )
                    .clicked()
                    {
                        if let Ok(img) = read_image_from_clipboard() {
                            self.insert_overlay_image(img);
                        }
                    }
                    let chev_icon = if self.show_canvas_ops {
                        SidebarIcon::ChevronUp
                    } else {
                        SidebarIcon::ChevronDown
                    };
                    if with_usage_tip(
                        icon_text_chevron_button(
                            ui,
                            palette,
                            SidebarIcon::CanvasOps,
                            "Canvas",
                            Some(chev_icon),
                            self.show_canvas_ops,
                            26.0,
                            6,
                        ),
                        "Canvas Transform & Effects Panel",
                        "Toggle controls for Rotate, Flip, Resize, Frame & Drop Shadow, and Watermark.",
                    )
                    .clicked()
                    {
                        self.show_canvas_ops = !self.show_canvas_ops;
                    }
                    let hist_label = format!("History ({})", self.document.undo_history_summary().len());
                    if with_usage_tip(
                        ui.selectable_label(self.show_history_panel, hist_label),
                        "Undo History Panel",
                        "Inspect recorded editor undo checkpoints and revert step by step.",
                    )
                    .clicked()
                    {
                        self.show_history_panel = !self.show_history_panel;
                    }
                });
            });

        if self.show_history_panel {
            ui.add_space(4.0);
            egui::Frame::new()
                .fill(palette.card_bg)
                .stroke(Stroke::new(1.0_f32, palette.card_border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Undo / Redo History:").strong().color(palette.text_primary));
                        if with_usage_tip(
                            ui.add_enabled(self.document.can_undo(), egui::Button::new("Undo")),
                            "Reverse the last editor change",
                            "Click after making a change to return to the previous state.",
                        ).clicked() && self.document.undo() {
                            self.refresh_texture(ctx);
                        }
                        if with_usage_tip(
                            ui.add_enabled(self.document.can_redo(), egui::Button::new("Redo")),
                            "Reapply the last undone change",
                            "Click after using Undo to restore that change.",
                        ).clicked() && self.document.redo() {
                            self.refresh_texture(ctx);
                        }
                        ui.label(
                            RichText::new(format!(
                                "{} undo · {} redo",
                                self.document.undo_history_summary().len(),
                                self.document.redo_count()
                            ))
                            .size(11.5)
                            .color(palette.text_secondary),
                        );
                    });
                    egui::ScrollArea::horizontal().max_height(28.0).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for item in self.document.undo_history_summary().iter().rev().take(8) {
                                ui.label(
                                    RichText::new(item)
                                        .size(11.5)
                                        .color(palette.text_secondary),
                                );
                                ui.separator();
                            }
                        });
                    });
                });
        }

        // Optional Canvas Transformations bar
        if self.show_canvas_ops {
            ui.add_space(4.0);
            egui::Frame::new()
                .fill(palette.card_bg)
                .stroke(Stroke::new(1.0_f32, palette.card_border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if with_usage_tip(
                            ui.button("Rot -90°"),
                            "Rotate Counter-Clockwise 90°",
                            "Rotates canvas and image 90 degrees left.",
                        )
                        .clicked()
                        {
                            self.document.rotate_90_ccw();
                            self.refresh_texture(ctx);
                        }
                        if with_usage_tip(
                            ui.button("Rot +90°"),
                            "Rotate Clockwise 90°",
                            "Rotates canvas and image 90 degrees right.",
                        )
                        .clicked()
                        {
                            self.document.rotate_90_cw();
                            self.refresh_texture(ctx);
                        }
                        if with_usage_tip(
                            ui.button("Flip H"),
                            "Mirror Horizontally",
                            "Flips image left-to-right.",
                        )
                        .clicked()
                        {
                            self.document.flip_horizontal();
                            self.refresh_texture(ctx);
                        }
                        if with_usage_tip(
                            ui.button("Flip V"),
                            "Mirror Vertically",
                            "Flips image top-to-bottom.",
                        )
                        .clicked()
                        {
                            self.document.flip_vertical();
                            self.refresh_texture(ctx);
                        }
                        ui.separator();
                        ui.label("Resize:");
                        with_usage_tip(
                            ui.add(
                                egui::TextEdit::singleline(&mut self.resize_w_buf).desired_width(48.0),
                            ),
                            "Target Width (px)",
                            "Enter new pixel width (8..8192), then click Apply.",
                        );
                        ui.label("×");
                        with_usage_tip(
                            ui.add(
                                egui::TextEdit::singleline(&mut self.resize_h_buf).desired_width(48.0),
                            ),
                            "Target Height (px)",
                            "Enter new pixel height (8..8192), then click Apply.",
                        );
                        if with_usage_tip(
                            ui.button("Apply"),
                            "Resize Canvas",
                            "Scales the canvas to the entered Width × Height dimensions.",
                        )
                        .clicked()
                        {
                            if let (Ok(nw), Ok(nh)) = (
                                self.resize_w_buf.trim().parse::<u32>(),
                                self.resize_h_buf.trim().parse::<u32>(),
                            ) {
                                self.document.resize_canvas(nw.clamp(8, 8192), nh.clamp(8, 8192));
                                self.refresh_texture(ctx);
                            }
                        }
                        ui.separator();
                        if with_usage_tip(
                            ui.button("Frame & Shadow"),
                            "Add Border, Padding & Drop Shadow",
                            "Wraps canvas in ShareX-style 20px frame, 2px accent border, and soft drop shadow.",
                        )
                        .clicked()
                        {
                            self.document.apply_border_and_shadow(
                                20,
                                2,
                                self.style.stroke_color,
                                12,
                                if palette.mode == ThemeMode::Dark {
                                    [24, 26, 34, 255]
                                } else {
                                    [238, 241, 246, 255]
                                },
                            );
                            self.refresh_texture(ctx);
                        }
                        ui.separator();
                        ui.label("Watermark:");
                        with_usage_tip(
                            ui.add(
                                egui::TextEdit::singleline(&mut self.watermark_text)
                                    .desired_width(110.0),
                            ),
                            "Watermark Label Text",
                            "Type branding or author text, then click Stamp to burn it at bottom-right.",
                        );
                        if with_usage_tip(
                            ui.button("Stamp"),
                            "Stamp Watermark onto Image",
                            "Places semi-transparent watermark text onto the bottom-right corner.",
                        )
                        .clicked()
                        {
                            let wm = self.watermark_text.clone();
                            self.document.apply_watermark(
                                &wm,
                                self.style.font_size.max(16.0),
                                self.style.stroke_color,
                            );
                            self.refresh_texture(ctx);
                        }
                        ui.separator();
                        if with_usage_tip(
                            ui.button("Auto-Crop"),
                            "Trim Uniform Outer Borders",
                            "Automatically crops uniform solid margins around the screenshot.",
                        )
                        .clicked()
                        {
                            self.document.auto_crop(12);
                            self.refresh_texture(ctx);
                        }
                        if with_usage_tip(
                            ui.button("Expand +24px"),
                            "Expand Canvas Non-Destructively",
                            "Adds 24px canvas padding on all sides while shifting annotations cleanly.",
                        )
                        .clicked()
                        {
                            self.document.expand_canvas(
                                24,
                                if palette.mode == ThemeMode::Dark {
                                    [24, 26, 34, 255]
                                } else {
                                    [244, 246, 250, 255]
                                },
                            );
                            self.refresh_texture(ctx);
                        }
                    });
                });
        }

        // Live Selected-Annotation Re-Edit bar (text, color, stroke width, blur/pixel/zoom)
        if let Some(sel_idx) = self.document.selected_index {
            if sel_idx < self.document.annotations.len() {
                ui.add_space(4.0);
                let arm_undo = self.selected_undo_armed;
                let mut mutated = false;
                egui::Frame::new()
                    .fill(palette.card_bg)
                    .stroke(Stroke::new(1.0_f32, palette.accent))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(RichText::new("Selected:").strong().color(palette.accent));
                            if with_usage_tip(
                                ui.small_button("Front"),
                                "Bring the annotation in front of the others",
                                "Select an annotation, then click to move it to the top.",
                            ).clicked() {
                                self.document.bring_selected_to_front();
                            }
                            if with_usage_tip(
                                ui.small_button("Back"),
                                "Send the annotation behind the others",
                                "Select an annotation, then click to move it to the bottom.",
                            ).clicked() {
                                self.document.send_selected_to_back();
                            }
                            let mut ann_clone = self.document.annotations[sel_idx].clone();
                            match &mut ann_clone {
                                Annotation::Text {
                                    text,
                                    color,
                                    font_size,
                                    ..
                                }
                                | Annotation::StyledText {
                                    text,
                                    color,
                                    font_size,
                                    ..
                                } => {
                                    ui.label("Text:");
                                    if with_usage_tip(
                                        ui.add(egui::TextEdit::singleline(text).desired_width(220.0)),
                                        "Edit Selected Text Label",
                                        "Type to update the placed text annotation live.",
                                    )
                                    .changed()
                                    {
                                        mutated = true;
                                    }
                                    if with_usage_tip(
                                        ui.color_edit_button_srgba_unmultiplied(color),
                                        "Change Text Color",
                                        "Pick a new foreground color for this selected label.",
                                    )
                                    .changed()
                                    {
                                        mutated = true;
                                    }
                                    if with_usage_tip(
                                        ui.add(
                                            egui::Slider::new(font_size, 10.0..=64.0)
                                                .text("Font")
                                                .max_decimals(0),
                                        ),
                                        "Resize Selected Text",
                                        "Drag slider to scale font height live.",
                                    )
                                    .changed()
                                    {
                                        mutated = true;
                                    }
                                }
                                Annotation::SpeechBalloon {
                                    text,
                                    stroke_color,
                                    stroke_width,
                                    font_size,
                                    ..
                                } => {
                                    ui.label("Balloon:");
                                    if with_usage_tip(
                                        ui.add(egui::TextEdit::singleline(text).desired_width(200.0)),
                                        "Edit Callout Balloon Text",
                                        "Update message text inside the selected speech balloon.",
                                    )
                                    .changed()
                                    {
                                        mutated = true;
                                    }
                                    if with_usage_tip(
                                        ui.color_edit_button_srgba_unmultiplied(stroke_color),
                                        "Change Balloon Outline Color",
                                        "Set border accent color for this balloon.",
                                    )
                                    .changed()
                                    {
                                        mutated = true;
                                    }
                                    if with_usage_tip(
                                        ui.add(
                                            egui::Slider::new(stroke_width, 1.0..=16.0)
                                                .text("Border")
                                                .max_decimals(0),
                                        ),
                                        "Balloon Border Width",
                                        "Adjust thickness of speech balloon outline.",
                                    )
                                    .changed()
                                    {
                                        mutated = true;
                                    }
                                    if with_usage_tip(
                                        ui.add(
                                            egui::Slider::new(font_size, 10.0..=56.0)
                                                .text("Font")
                                                .max_decimals(0),
                                        ),
                                        "Balloon Font Size",
                                        "Resize caption text inside this speech balloon.",
                                    )
                                    .changed()
                                    {
                                        mutated = true;
                                    }
                                }
                                Annotation::Rectangle {
                                    stroke_color,
                                    stroke_width,
                                    ..
                                }
                                | Annotation::Ellipse {
                                    stroke_color,
                                    stroke_width,
                                    ..
                                } => {
                                    if with_usage_tip(
                                        ui.color_edit_button_srgba_unmultiplied(stroke_color),
                                        "Shape Border Color",
                                        "Change stroke color of selected shape.",
                                    )
                                    .changed()
                                    {
                                        mutated = true;
                                    }
                                    if with_usage_tip(
                                        ui.add(
                                            egui::Slider::new(stroke_width, 1.0..=24.0)
                                                .text("Width")
                                                .max_decimals(0),
                                        ),
                                        "Shape Stroke Thickness",
                                        "Drag to adjust border pixel thickness.",
                                    )
                                    .changed()
                                    {
                                        mutated = true;
                                    }
                                }
                                Annotation::Line {
                                    color,
                                    stroke_width,
                                    ..
                                }
                                | Annotation::Arrow {
                                    color,
                                    stroke_width,
                                    ..
                                }
                                | Annotation::CurvedArrow {
                                    color,
                                    stroke_width,
                                    ..
                                }
                                | Annotation::Freehand {
                                    color,
                                    stroke_width,
                                    ..
                                }
                                | Annotation::Highlighter {
                                    color,
                                    stroke_width,
                                    ..
                                } => {
                                    if with_usage_tip(
                                        ui.color_edit_button_srgba_unmultiplied(color),
                                        "Stroke Color",
                                        "Change color of this selected line, arrow, or ink stroke.",
                                    )
                                    .changed()
                                    {
                                        mutated = true;
                                    }
                                    if with_usage_tip(
                                        ui.add(
                                            egui::Slider::new(stroke_width, 1.0..=28.0)
                                                .text("Width")
                                                .max_decimals(0),
                                        ),
                                        "Stroke Width",
                                        "Adjust thickness of selected line, arrow, or pen stroke.",
                                    )
                                    .changed()
                                    {
                                        mutated = true;
                                    }
                                }
                                Annotation::Blur { radius, .. } => {
                                    if with_usage_tip(
                                        ui.add(egui::Slider::new(radius, 2..=24).text("Blur Radius")),
                                        "Blur Strength",
                                        "Controls live Gaussian blur intensity across the selected region.",
                                    )
                                    .changed()
                                    {
                                        mutated = true;
                                    }
                                }
                                Annotation::Pixelate { block_size, .. } => {
                                    if with_usage_tip(
                                        ui.add(
                                            egui::Slider::new(block_size, 4..=36)
                                                .text("Pixel Size"),
                                        ),
                                        "Mosaic Block Size",
                                        "Adjusts live mosaic square dimensions for the selected pixelate box.",
                                    )
                                    .changed()
                                    {
                                        mutated = true;
                                    }
                                }
                                Annotation::Magnifier { radius, zoom, .. } => {
                                    if with_usage_tip(
                                        ui.add(
                                            egui::Slider::new(radius, 24.0..=220.0)
                                                .text("Radius")
                                                .max_decimals(0),
                                        ),
                                        "Magnifier Lens Radius",
                                        "Resize circular magnifying glass area.",
                                    )
                                    .changed()
                                    {
                                        mutated = true;
                                    }
                                    if with_usage_tip(
                                        ui.add(egui::Slider::new(zoom, 1.5..=5.0).text("Zoom")),
                                        "Magnifier Zoom Factor",
                                        "Set live optical magnification (1.5× to 5×).",
                                    )
                                    .changed()
                                    {
                                        mutated = true;
                                    }
                                }
                                Annotation::Spotlight { dim_alpha, .. } => {
                                    if with_usage_tip(
                                        ui.add(egui::Slider::new(dim_alpha, 40..=220).text("Dim")),
                                        "Spotlight Surround Dimming",
                                        "Darkens everything outside this spotlight box to focus viewer attention.",
                                    )
                                    .changed()
                                    {
                                        mutated = true;
                                    }
                                }
                                Annotation::StepBadge {
                                    fill_color,
                                    radius,
                                    number,
                                    ..
                                } => {
                                    if with_usage_tip(
                                        ui.color_edit_button_srgba_unmultiplied(fill_color),
                                        "Badge Fill Color",
                                        "Change background color of this numbered step badge.",
                                    )
                                    .changed()
                                    {
                                        mutated = true;
                                    }
                                    if with_usage_tip(
                                        ui.add(
                                            egui::Slider::new(radius, 10.0..=40.0)
                                                .text("Size")
                                                .max_decimals(0),
                                        ),
                                        "Step Badge Radius",
                                        "Resize the numbered callout badge circle.",
                                    )
                                    .changed()
                                    {
                                        mutated = true;
                                    }
                                    ui.label(format!("#{number}"));
                                }
                                Annotation::StepLabel {
                                    fill_color,
                                    radius,
                                    label,
                                    ..
                                } => {
                                    if ui.color_edit_button_srgba_unmultiplied(fill_color).changed() {
                                        mutated = true;
                                    }
                                    if ui
                                        .add(egui::Slider::new(radius, 10.0..=40.0).text("Size").max_decimals(0))
                                        .changed()
                                    {
                                        mutated = true;
                                    }
                                    ui.label(label.as_str());
                                }
                                Annotation::Sticker {
                                    size,
                                    color,
                                    kind,
                                    ..
                                } => {
                                    if ui.color_edit_button_srgba_unmultiplied(color).changed() {
                                        mutated = true;
                                    }
                                    if ui
                                        .add(egui::Slider::new(size, 20.0..=120.0).text("Size").max_decimals(0))
                                        .changed()
                                    {
                                        mutated = true;
                                    }
                                    ui.label(kind.label());
                                }
                                Annotation::SmartEraser { fill_color, .. } => {
                                    ui.label("Fill:");
                                    if with_usage_tip(
                                        ui.color_edit_button_srgba_unmultiplied(fill_color),
                                        "Smart Eraser Color",
                                        "Adjust matched patch color used to cleanly cover unwanted elements.",
                                    )
                                    .changed()
                                    {
                                        mutated = true;
                                    }
                                }
                                Annotation::ImageOverlay { .. } => {
                                    ui.label("Image Overlay (Drag box or corner handles)");
                                }
                            }
                            if mutated {
                                if arm_undo {
                                    self.document.checkpoint_undo();
                                    self.selected_undo_armed = false;
                                }
                                self.document.annotations[sel_idx] = ann_clone;
                            }
                        });
                    });
            }
        }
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
                        let resp = with_usage_tip(
                            ui.add(egui::TextEdit::singleline(&mut pending.text).desired_width(260.0)),
                            "Annotation Label Text",
                            "Enter label text, then press Enter or click Add.",
                        );
                        resp.request_focus();
                        if with_usage_tip(
                            ui.button("Add"),
                            "Place Annotation",
                            "Inserts this text onto the image (shortcut: Enter).",
                        )
                        .clicked()
                            || ctx.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            commit = true;
                        }
                        if with_usage_tip(
                            ui.button("Cancel"),
                            "Cancel Text Input",
                            "Discard pending label (shortcut: Esc).",
                        )
                        .clicked()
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
                    Annotation::StyledText {
                        x: pending.x,
                        y: pending.y,
                        text: pending.text,
                        color: self.style.effective_stroke_color(),
                        font_size: self.style.font_size,
                        background_color: self.style.fill_color,
                        font_family: self.style.font_family,
                        bold: self.style.bold,
                        italic: self.style.italic,
                        drop_shadow: self.style.drop_shadow,
                        custom_font_name: None,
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
                        paint_annotations_preview_with_effects(
                            &canvas_painter,
                            &to_screen,
                            zoom,
                            &self.document.annotations,
                            self.document.selected_index,
                            preview.as_ref(),
                            Some((&self.document.base_image, &mut self.effect_cache, ctx)),
                        );

                        if self.active_tool == AnnotationTool::CutOut {
                            if let (Some(s), Some(c)) = (self.drag_start, self.drag_current) {
                                let dx = (c[0] - s[0]).abs();
                                let dy = (c[1] - s[1]).abs();
                                let band = if dy >= dx {
                                    let p0 = to_screen(0.0, s[1].min(c[1]));
                                    let p1 = to_screen(img_w, s[1].max(c[1]));
                                    Rect::from_min_max(p0, p1)
                                } else {
                                    let p0 = to_screen(s[0].min(c[0]), 0.0);
                                    let p1 = to_screen(s[0].max(c[0]), img_h);
                                    Rect::from_min_max(p0, p1)
                                };
                                canvas_painter.rect_filled(
                                    band,
                                    CornerRadius::ZERO,
                                    Color32::from_rgba_unmultiplied(239, 68, 68, 95),
                                );
                                canvas_painter.rect_stroke(
                                    band,
                                    CornerRadius::ZERO,
                                    Stroke::new(1.5_f32, Color32::from_rgb(239, 68, 68)),
                                    StrokeKind::Inside,
                                );
                            }
                        }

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
                        let col = self.style.effective_stroke_color();
                        let rad = (self.style.stroke_width * 2.5).max(14.0);
                        match self.style.step_style {
                            StepStyle::Numbers => {
                                self.document.push_annotation(Annotation::StepBadge {
                                    x: p[0],
                                    y: p[1],
                                    number: num,
                                    radius: rad,
                                    fill_color: col,
                                    text_color: [255, 255, 255, 255],
                                });
                            }
                            _ => {
                                let label = format_step_value(num, self.style.step_style);
                                self.document.push_annotation(Annotation::StepLabel {
                                    x: p[0],
                                    y: p[1],
                                    label,
                                    radius: rad,
                                    fill_color: col,
                                    text_color: [255, 255, 255, 255],
                                });
                            }
                        }
                    }
                    AnnotationTool::Sticker => {
                        self.document.push_annotation(Annotation::Sticker {
                            x: p[0],
                            y: p[1],
                            size: (self.style.stroke_width * 4.5).clamp(28.0, 96.0),
                            kind: self.style.sticker_kind,
                            color: self.style.effective_stroke_color(),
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
                    AnnotationTool::Magnifier => {
                        self.document.push_annotation(Annotation::Magnifier {
                            x: p[0],
                            y: p[1],
                            radius: 72.0,
                            zoom: self.style.magnifier_zoom,
                        });
                    }
                    AnnotationTool::ImageOverlay => {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Images", &["png", "jpg", "jpeg", "gif", "bmp", "webp"])
                            .pick_file()
                        {
                            if let Ok(img) = image::open(&path) {
                                let rgba = img.to_rgba8();
                                let iw = rgba.width().max(1);
                                let ih = rgba.height().max(1);
                                let scale = (360.0 / iw as f32).min(280.0 / ih as f32).min(1.0);
                                let dw = (iw as f32 * scale).max(24.0);
                                let dh = (ih as f32 * scale).max(24.0);
                                self.document.push_annotation(Annotation::ImageOverlay {
                                    x: p[0] - dw * 0.5,
                                    y: p[1] - dh * 0.5,
                                    width: dw,
                                    height: dh,
                                    image_width: iw,
                                    image_height: ih,
                                    rgba_pixels: rgba.into_raw(),
                                });
                            }
                        }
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
            if self.active_tool == AnnotationTool::CutOut {
                if let (Some(s), Some(c)) = (self.drag_start, self.drag_current) {
                    let dx = (c[0] - s[0]).abs();
                    let dy = (c[1] - s[1]).abs();
                    if dx >= 6.0 || dy >= 6.0 {
                        let is_horizontal = dy >= dx;
                        let (start_v, end_v) = if is_horizontal {
                            (s[1].round() as i32, c[1].round() as i32)
                        } else {
                            (s[0].round() as i32, c[0].round() as i32)
                        };
                        self.document.apply_cutout_styled(
                            is_horizontal,
                            start_v,
                            end_v,
                            self.style.cutout_style,
                        );
                        self.refresh_texture(&resp.ctx);
                    }
                }
            } else if let Some(mut ann) = build_in_progress_annotation(
                self.active_tool,
                &self.style,
                self.drag_start,
                self.drag_current,
                &self.freehand_points,
            ) {
                if let Annotation::SmartEraser {
                    x,
                    y,
                    width,
                    height,
                    ref mut fill_color,
                } = ann
                {
                    *fill_color = self.document.sample_smart_eraser_color(
                        x.round() as i32,
                        y.round() as i32,
                        width.round().max(1.0) as u32,
                        height.round().max(1.0) as u32,
                    );
                }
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
        AnnotationHandle::Start | AnnotationHandle::ControlPoint | AnnotationHandle::End => {
            egui::CursorIcon::Crosshair
        }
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
    Pin,
    Ocr,
    Print,
    ImportSticker,
    InsertEmoji(&'static str),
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
            if with_usage_tip(
                ui.add(save_btn),
                "Save & Flatten Image",
                "Flattens annotations onto image, saves to file, updates History (Enter / Ctrl+S).",
            )
            .clicked()
            {
                cmd = ToolbarCommand::Save;
            }

            let copy_btn = egui::Button::new(RichText::new("Copy").color(Color32::WHITE))
                .fill(palette.accent)
                .stroke(Stroke::new(1.0_f32, palette.accent))
                .corner_radius(CornerRadius::same(6))
                .min_size(Vec2::new(56.0, 30.0));
            if with_usage_tip(
                ui.add(copy_btn),
                "Copy Annotated Image to Clipboard",
                "Copies flattened image with all effects/annotations (shortcut: Ctrl+C).",
            )
            .clicked()
            {
                cmd = ToolbarCommand::Copy;
            }

            let pin_btn = egui::Button::new("Pin")
                .stroke(Stroke::new(1.0_f32, palette.card_border))
                .corner_radius(CornerRadius::same(6))
                .min_size(Vec2::new(42.0, 30.0));
            if with_usage_tip(
                ui.add(pin_btn),
                "Pin Annotated Image to Screen",
                "Opens a floating always-on-top window (scroll to zoom, Ctrl+scroll opacity).",
            )
            .clicked()
            {
                cmd = ToolbarCommand::Pin;
            }

            if show_save_as {
                let save_as_btn = egui::Button::new("Save As...")
                    .stroke(Stroke::new(1.0_f32, palette.card_border))
                    .corner_radius(CornerRadius::same(6))
                    .min_size(Vec2::new(74.0, 30.0));
                if with_usage_tip(
                    ui.add(save_as_btn),
                    "Export As PNG or JPEG...",
                    "Choose a custom destination folder and filename to save flattened image.",
                )
                .clicked()
                {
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
                if with_usage_tip(
                    ui.add(crop_btn),
                    "Commit Crop Selection",
                    "Trims the image to the drawn crop rectangle (Undo preserves original).",
                )
                .clicked()
                {
                    cmd = ToolbarCommand::ApplyCrop;
                }
            }

            let ocr_btn = egui::Button::new("OCR")
                .stroke(Stroke::new(1.0_f32, palette.card_border))
                .corner_radius(CornerRadius::same(6))
                .min_size(Vec2::new(46.0, 30.0));
            if with_usage_tip(
                ui.add(ocr_btn),
                "Extract Text via Windows OCR",
                "Reads visible text from the current annotated canvas.",
            )
            .clicked()
            {
                cmd = ToolbarCommand::Ocr;
            }

            if show_save_as {
                let print_btn = egui::Button::new("Print")
                    .stroke(Stroke::new(1.0_f32, palette.card_border))
                    .corner_radius(CornerRadius::same(6))
                    .min_size(Vec2::new(48.0, 30.0));
                if with_usage_tip(
                    ui.add(print_btn),
                    "Print Annotated Image",
                    "Sends the flattened image to your Windows printer.",
                )
                .clicked()
                {
                    cmd = ToolbarCommand::Print;
                }
            }

            let cancel_btn = egui::Button::new("Cancel")
                .stroke(Stroke::new(1.0_f32, palette.card_border))
                .corner_radius(CornerRadius::same(6))
                .min_size(Vec2::new(58.0, 30.0));
            if with_usage_tip(
                ui.add(cancel_btn),
                "Discard & Close Editor",
                "Exit without saving unsaved changes (shortcut: Esc).",
            )
            .clicked()
            {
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
                let crop_group = [
                    AnnotationTool::Crop,
                    AnnotationTool::CutOut,
                    AnnotationTool::ImageOverlay,
                ];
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
                            ui.allocate_exact_size(Vec2::new(30.0, 28.0), Sense::click());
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
                        let (t_summary, t_usage) = tool_usage_tip(tool);
                        if with_usage_tip(resp, t_summary, t_usage).clicked() {
                            *active_tool = tool;
                        }
                    }
                }

                ui.separator();
                let undo_btn = egui::Button::new("Undo")
                    .stroke(Stroke::new(1.0_f32, palette.card_border))
                    .corner_radius(CornerRadius::same(6))
                    .min_size(Vec2::new(48.0, 30.0));
                if with_usage_tip(
                    ui.add_enabled(can_undo, undo_btn),
                    "Undo Last Action",
                    "Revert the most recent annotation, crop, or canvas edit (Ctrl+Z).",
                )
                .clicked()
                {
                    cmd = ToolbarCommand::Undo;
                }

                let redo_btn = egui::Button::new("Redo")
                    .stroke(Stroke::new(1.0_f32, palette.card_border))
                    .corner_radius(CornerRadius::same(6))
                    .min_size(Vec2::new(48.0, 30.0));
                if with_usage_tip(
                    ui.add_enabled(can_redo, redo_btn),
                    "Redo Reverted Action",
                    "Re-apply previously undone edit (Ctrl+Y).",
                )
                .clicked()
                {
                    cmd = ToolbarCommand::Redo;
                }

                let del_btn = egui::Button::new("Del")
                    .stroke(Stroke::new(1.0_f32, palette.card_border))
                    .corner_radius(CornerRadius::same(6))
                    .min_size(Vec2::new(40.0, 30.0));
                if with_usage_tip(
                    ui.add(del_btn),
                    "Delete Selected Annotation",
                    "Removes the active shape/text selection (shortcut: Del or Backspace).",
                )
                .clicked()
                {
                    cmd = ToolbarCommand::DeleteSelected;
                }

                let clear_btn = egui::Button::new("Clear")
                    .stroke(Stroke::new(1.0_f32, palette.card_border))
                    .corner_radius(CornerRadius::same(6))
                    .min_size(Vec2::new(46.0, 30.0));
                if with_usage_tip(
                    ui.add_enabled(can_undo, clear_btn),
                    "Clear All Annotations",
                    "Removes every annotation layer from the image (Undo restores them).",
                )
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
                    if with_usage_tip(
                        resp,
                        "Select Preset Stroke Color",
                        "Sets foreground color for new strokes, arrows, shapes, text & badges.",
                    )
                    .clicked()
                    {
                        style.stroke_color = swatch;
                    }
                }
                with_usage_tip(
                    ui.color_edit_button_srgba_unmultiplied(&mut style.stroke_color),
                    "Custom RGBA Color Picker",
                    "Click to choose any custom RGBA color and transparency.",
                );

                ui.separator();
                with_usage_tip(
                    ui.add(
                        egui::Slider::new(&mut style.stroke_width, 1.0..=20.0)
                            .text("Width")
                            .max_decimals(0),
                    ),
                    "Tool Stroke Width",
                    "Controls line thickness for Rectangle, Ellipse, Line, Arrow, Freehand & Highlighter.",
                );

                let mut fill_enabled = style.fill_color.is_some();
                if with_usage_tip(
                    styled_checkbox(ui, palette, &mut fill_enabled, "Fill"),
                    "Translucent Shape Fill",
                    "Fills Rectangles, Ellipses & Text boxes with a 27% tinted background.",
                )
                .changed()
                {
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
                    with_usage_tip(
                        ui.add(
                            egui::Slider::new(&mut style.font_size, 10.0..=56.0)
                                .text("Font")
                                .max_decimals(0),
                        ),
                        "Annotation Font Size",
                        "Sets default pixel font size for new Text and Speech Balloon labels.",
                    );
                    egui::ComboBox::from_id_salt("editor_font_family")
                        .selected_text(style.font_family.label())
                        .width(86.0)
                        .show_ui(ui, |ui| {
                            for &fam in FontFamilyChoice::all() {
                                ui.selectable_value(&mut style.font_family, fam, fam.label());
                            }
                        });
                    styled_checkbox(ui, palette, &mut style.bold, "B");
                    styled_checkbox(ui, palette, &mut style.italic, "I");
                    styled_checkbox(ui, palette, &mut style.drop_shadow, "Shadow");
                }
                if *active_tool == AnnotationTool::StepBadge {
                    ui.separator();
                    for st in [StepStyle::Numbers, StepStyle::UpperLetters, StepStyle::LowerLetters] {
                        ui.selectable_value(&mut style.step_style, st, st.label());
                    }
                }
                if *active_tool == AnnotationTool::Sticker {
                    ui.separator();
                    egui::ComboBox::from_id_salt("editor_sticker_kind")
                        .selected_text(style.sticker_kind.label())
                        .width(84.0)
                        .show_ui(ui, |ui| {
                            for &sk in StickerKind::all() {
                                ui.selectable_value(&mut style.sticker_kind, sk, sk.label());
                            }
                        });
                    if with_usage_tip(
                        ui.button("Import Sticker..."),
                        "Insert Custom PNG Sticker",
                        "Pick a local PNG/GIF/WebP sticker image and stamp it onto the canvas.",
                    )
                    .clicked()
                    {
                        cmd = ToolbarCommand::ImportSticker;
                    }
                    let emoji = ui.menu_button("Emoji", |ui| {
                        for (symbol, label) in [
                            ("😀", "Smile"), ("😂", "Laugh"), ("👍", "Thumbs up"),
                            ("👎", "Thumbs down"), ("❤", "Heart"), ("🔥", "Fire"),
                            ("⭐", "Star"), ("🎉", "Party"), ("⚠", "Warning"),
                        ] {
                            if with_usage_tip(
                                ui.button(format!("{symbol} {label}")),
                                "Add this emoji as a stamp",
                                "Select an emoji, then position the stamp on the image.",
                            ).clicked() {
                                cmd = ToolbarCommand::InsertEmoji(symbol);
                                ui.close_menu();
                            }
                        }
                    });
                    with_usage_tip(
                        emoji.response,
                        "Choose an emoji stamp",
                        "Open the menu and pick a stamp to place on the image.",
                    );
                }
                if *active_tool == AnnotationTool::CutOut {
                    ui.separator();
                    for cs in [CutoutStyle::Dashed, CutoutStyle::Zigzag, CutoutStyle::Wave] {
                        ui.selectable_value(&mut style.cutout_style, cs, cs.label());
                    }
                }
                ui.separator();
                ui.add(
                    egui::Slider::new(&mut style.opacity, 30..=255)
                        .text("Alpha")
                        .max_decimals(0),
                );
                if *active_tool == AnnotationTool::Blur {
                    ui.separator();
                    with_usage_tip(
                        ui.add(egui::Slider::new(&mut style.blur_radius, 2..=24).text("Blur Radius")),
                        "Live Blur Radius",
                        "Controls smoothness intensity when dragging new Blur redaction boxes.",
                    );
                }
                if *active_tool == AnnotationTool::Pixelate {
                    ui.separator();
                    with_usage_tip(
                        ui.add(
                            egui::Slider::new(&mut style.pixelate_block_size, 4..=36).text("Pixel Size"),
                        ),
                        "Live Pixelate Block Size",
                        "Sets mosaic cell pixel size when dragging new Pixelate redaction boxes.",
                    );
                }
                if *active_tool == AnnotationTool::Magnifier {
                    ui.separator();
                    with_usage_tip(
                        ui.add(
                            egui::Slider::new(&mut style.magnifier_zoom, 1.5..=5.0).text("Zoom"),
                        ),
                        "Magnifier Lens Factor",
                        "Sets magnification level inside new circular Magnifier lenses.",
                    );
                }
            });
        });
    });

    cmd
}

fn tool_usage_tip(tool: AnnotationTool) -> (&'static str, &'static str) {
    match tool {
        AnnotationTool::Select => (
            "Select / Move / Resize (V)",
            "Click an annotation to re-edit its style above, or drag body/handles to move/resize.",
        ),
        AnnotationTool::Rectangle => (
            "Rectangle Outline (R)",
            "Drag on canvas to frame a rectangular area. Enable Fill for tinted boxes.",
        ),
        AnnotationTool::Ellipse => (
            "Ellipse / Circle (E)",
            "Drag to draw an oval or circle around a UI element.",
        ),
        AnnotationTool::Line => (
            "Straight Line (L)",
            "Drag from start to end point to draw a crisp straight line.",
        ),
        AnnotationTool::Arrow => (
            "Directional Arrow (A)",
            "Drag from tail to head to point toward important screen details.",
        ),
        AnnotationTool::CurvedArrow => (
            "Curved Bezier Arrow (Q)",
            "Drag to place a curved callout arrow; drag the middle control handle to bend it.",
        ),
        AnnotationTool::Sticker => (
            "Vector Sticker Stamp (J)",
            "Click to stamp Check, Cross, Star, Warning, Info, Cursor, Heart, or Pin badges.",
        ),
        AnnotationTool::Freehand => (
            "Freehand Pen (P)",
            "Drag freely to sketch ink annotations directly on the screenshot.",
        ),
        AnnotationTool::Highlighter => (
            "Translucent Highlighter (H)",
            "Drag over text or regions to apply a semi-transparent marker highlight.",
        ),
        AnnotationTool::Text => (
            "Text Callout (T)",
            "Click on canvas, type label text, and press Enter or Add.",
        ),
        AnnotationTool::SpeechBalloon => (
            "Speech Balloon Callout (B)",
            "Click on canvas to place a comic speech bubble with draggable tail handle.",
        ),
        AnnotationTool::StepBadge => (
            "Auto-Numbered Step Badge (N)",
            "Click sequentially (1, 2, 3...) to label tutorial steps automatically.",
        ),
        AnnotationTool::Blur => (
            "Live Privacy Blur (U)",
            "Drag over passwords/names to blur them live in real time.",
        ),
        AnnotationTool::Pixelate => (
            "Live Mosaic Pixelate (X)",
            "Drag over sensitive regions to obfuscate pixels live.",
        ),
        AnnotationTool::Spotlight => (
            "Spotlight Focus Box (S)",
            "Drag around a highlight zone; dims surrounding area cleanly.",
        ),
        AnnotationTool::Magnifier => (
            "Magnifier Loupe Lens (M)",
            "Drag to place a circular zoomed-in lens over fine details.",
        ),
        AnnotationTool::SmartEraser => (
            "Smart Content Eraser (K)",
            "Drag over blemishes or labels; auto-samples edge color to blend cleanly.",
        ),
        AnnotationTool::CutOut => (
            "Cut-Out Slice Strip (Z)",
            "Drag vertically or horizontally across an unwanted band to splice it out cleanly.",
        ),
        AnnotationTool::ImageOverlay => (
            "Insert Sticker / Image Overlay (I)",
            "Drag or pick a file / Paste (Ctrl+V) to composite another image on top.",
        ),
        AnnotationTool::Crop => (
            "Crop Canvas (C)",
            "Drag rectangle and click Apply Crop to trim the image.",
        ),
    }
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
            color: style.effective_stroke_color(),
            stroke_width: style.stroke_width,
        }),
        AnnotationTool::CurvedArrow => {
            let mx = (s[0] + c[0]) * 0.5;
            let my = (s[1] + c[1]) * 0.5;
            let dx = c[0] - s[0];
            let dy = c[1] - s[1];
            let bend = (dx.hypot(dy) * 0.25).max(24.0);
            let len = dx.hypot(dy).max(1.0);
            let nx = -dy / len;
            let ny = dx / len;
            Some(Annotation::CurvedArrow {
                x1: s[0],
                y1: s[1],
                cx: mx + nx * bend,
                cy: my + ny * bend,
                x2: c[0],
                y2: c[1],
                color: style.effective_stroke_color(),
                stroke_width: style.stroke_width,
            })
        }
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
        AnnotationTool::Spotlight => Some(Annotation::Spotlight {
            x: rx,
            y: ry,
            width: rw,
            height: rh,
            dim_alpha: 145,
        }),
        AnnotationTool::Magnifier => {
            let r = (dx.hypot(dy)).max(32.0);
            Some(Annotation::Magnifier {
                x: s[0],
                y: s[1],
                radius: r,
                zoom: style.magnifier_zoom,
            })
        }
        AnnotationTool::SmartEraser => Some(Annotation::SmartEraser {
            x: rx,
            y: ry,
            width: rw,
            height: rh,
            fill_color: style.stroke_color,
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
    paint_annotations_preview_with_effects(
        painter,
        to_screen,
        zoom,
        annotations,
        selected_index,
        in_progress,
        None,
    );
}

/// Paints interactive GPU previews including live pixel Blur, Pixelate, Magnifier, Spotlight, and Overlay textures.
pub fn paint_annotations_preview_with_effects<F>(
    painter: &egui::Painter,
    to_screen: &F,
    zoom: f32,
    annotations: &[Annotation],
    selected_index: Option<usize>,
    in_progress: Option<&Annotation>,
    mut effect_ctx: Option<(&RgbaImage, &mut HashMap<String, TextureHandle>, &egui::Context)>,
) where
    F: Fn(f32, f32) -> Pos2,
{
    let mut used_effect_keys = HashSet::new();
    for (idx, ann) in annotations.iter().enumerate() {
        let fx_ref = effect_ctx
            .as_mut()
            .map(|(img, cache, ctx)| (*img, &mut **cache, *ctx, &mut used_effect_keys));
        paint_single_annotation(painter, to_screen, zoom, ann, idx, fx_ref);
        if selected_index == Some(idx) {
            let accent = Color32::from_rgb(56, 189, 248);
            match ann {
                Annotation::CurvedArrow {
                    x1, y1, cx, cy, x2, y2, ..
                } => {
                    for pt in [to_screen(*x1, *y1), to_screen(*cx, *cy), to_screen(*x2, *y2)] {
                        painter.circle_filled(pt, 4.5, Color32::WHITE);
                        painter.circle_stroke(pt, 4.5, Stroke::new(1.5_f32, accent));
                    }
                }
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
        let fx_ref = effect_ctx
            .as_mut()
            .map(|(img, cache, ctx)| (*img, &mut **cache, *ctx, &mut used_effect_keys));
        paint_single_annotation(painter, to_screen, zoom, ann, usize::MAX, fx_ref);
    }
    if let Some((_, cache, _)) = effect_ctx {
        if !cache.is_empty() {
            cache.retain(|k, _| used_effect_keys.contains(k));
        }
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
    ann_idx: usize,
    effect_ctx: Option<(
        &RgbaImage,
        &mut HashMap<String, TextureHandle>,
        &egui::Context,
        &mut HashSet<String>,
    )>,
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
            let head_len = (sw * 4.6).max(14.0).min(len * 0.55).max(1.0);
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
        Annotation::CurvedArrow {
            x1,
            y1,
            cx,
            cy,
            x2,
            y2,
            color,
            stroke_width,
        } => {
            let sw = (*stroke_width * zoom).max(1.5);
            let col = to_color32(*color);
            let mut pts = Vec::with_capacity(21);
            for i in 0..=20 {
                let t = i as f32 / 20.0;
                let inv = 1.0 - t;
                let ix = inv * inv * *x1 + 2.0 * inv * t * *cx + t * t * *x2;
                let iy = inv * inv * *y1 + 2.0 * inv * t * *cy + t * t * *y2;
                pts.push(to_screen(ix, iy));
            }
            painter.add(egui::Shape::line(pts, Stroke::new(sw, col)));
            let tip = to_screen(*x2, *y2);
            let ctrl = to_screen(*cx, *cy);
            let dx = tip.x - ctrl.x;
            let dy = tip.y - ctrl.y;
            let len = (dx * dx + dy * dy).sqrt().max(1.0);
            let ux = dx / len;
            let uy = dy / len;
            let hl = (sw * 4.2).max(12.0).min(len * 0.65);
            let hw = hl * 0.42;
            let base = Pos2::new(tip.x - ux * hl, tip.y - uy * hl);
            let px = -uy;
            let py = ux;
            painter.add(egui::Shape::convex_polygon(
                vec![
                    tip,
                    Pos2::new(base.x + px * hw, base.y + py * hw),
                    Pos2::new(base.x - px * hw, base.y - py * hw),
                ],
                col,
                Stroke::NONE,
            ));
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
        }
        | Annotation::StyledText {
            x,
            y,
            text,
            color,
            font_size,
            background_color,
            ..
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
        Annotation::StepLabel {
            x,
            y,
            label,
            radius,
            fill_color,
            text_color,
        } => {
            let center = to_screen(*x, *y);
            let r = (*radius * zoom).max(8.0);
            painter.circle_filled(center, r, to_color32(*fill_color));
            painter.circle_stroke(center, r, Stroke::new(2.0_f32, Color32::WHITE));
            painter.text(
                center,
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(r * 1.15),
                to_color32(*text_color),
            );
        }
        Annotation::Sticker {
            x,
            y,
            size,
            kind,
            color,
        } => {
            let center = to_screen(*x, *y);
            let r = (*size * 0.48 * zoom).max(8.0);
            painter.circle_filled(center, r, to_color32(*color));
            painter.circle_stroke(center, r, Stroke::new(2.0_f32, Color32::WHITE));
            let glyph = match kind {
                StickerKind::Check => "✓",
                StickerKind::Cross => "×",
                StickerKind::Star => "★",
                StickerKind::Warning => "!",
                StickerKind::Info => "i",
                StickerKind::Cursor => "➤",
                StickerKind::Heart => "♥",
                StickerKind::Pin => "P",
            };
            painter.text(
                center,
                Align2::CENTER_CENTER,
                glyph,
                FontId::proportional(r * 1.1),
                Color32::WHITE,
            );
        }
        Annotation::Blur {
            x,
            y,
            width,
            height,
            radius,
        } => {
            let r = Rect::from_min_max(to_screen(*x, *y), to_screen(x + width, y + height));
            let mut drew_live = false;
            if let Some((base, cache, ctx, used_keys)) = effect_ctx {
                let key = format!(
                    "blur_{ann_idx}_{:.0}_{:.0}_{:.0}_{:.0}_{}",
                    x, y, width, height, radius
                );
                used_keys.insert(key.clone());
                let tex = cache.entry(key.clone()).or_insert_with(|| {
                    let patch = blur_region_patch(base, *x, *y, *width, *height, *radius)
                        .unwrap_or_else(|| RgbaImage::new(1, 1));
                    let cimg = ColorImage::from_rgba_unmultiplied(
                        [patch.width() as usize, patch.height() as usize],
                        patch.as_raw(),
                    );
                    ctx.load_texture(key, cimg, TextureOptions::LINEAR)
                });
                painter.image(
                    tex.id(),
                    r,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                drew_live = true;
            }
            if !drew_live {
                painter.rect_filled(
                    r,
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(120, 140, 170, 110),
                );
            }
            painter.rect_stroke(
                r,
                CornerRadius::ZERO,
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(120, 180, 255, 180)),
                StrokeKind::Inside,
            );
        }
        Annotation::Pixelate {
            x,
            y,
            width,
            height,
            block_size,
        } => {
            let r = Rect::from_min_max(to_screen(*x, *y), to_screen(x + width, y + height));
            let mut drew_live = false;
            if let Some((base, cache, ctx, used_keys)) = effect_ctx {
                let key = format!(
                    "pix_{ann_idx}_{:.0}_{:.0}_{:.0}_{:.0}_{}",
                    x, y, width, height, block_size
                );
                used_keys.insert(key.clone());
                let tex = cache.entry(key.clone()).or_insert_with(|| {
                    let patch = pixelate_region_patch(base, *x, *y, *width, *height, *block_size)
                        .unwrap_or_else(|| RgbaImage::new(1, 1));
                    let cimg = ColorImage::from_rgba_unmultiplied(
                        [patch.width() as usize, patch.height() as usize],
                        patch.as_raw(),
                    );
                    ctx.load_texture(key, cimg, TextureOptions::NEAREST)
                });
                painter.image(
                    tex.id(),
                    r,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                drew_live = true;
            }
            if !drew_live {
                painter.rect_filled(
                    r,
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(90, 90, 105, 125),
                );
            }
            painter.rect_stroke(
                r,
                CornerRadius::ZERO,
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(250, 204, 21, 180)),
                StrokeKind::Inside,
            );
        }
        Annotation::Spotlight {
            x,
            y,
            width,
            height,
            dim_alpha,
        } => {
            let inner = Rect::from_min_max(to_screen(*x, *y), to_screen(x + width, y + height));
            let clip = painter.clip_rect();
            let dim = Color32::from_rgba_unmultiplied(0, 0, 0, *dim_alpha);
            if inner.min.y > clip.min.y {
                painter.rect_filled(
                    Rect::from_min_max(clip.min, Pos2::new(clip.max.x, inner.min.y)),
                    CornerRadius::ZERO,
                    dim,
                );
            }
            if inner.max.y < clip.max.y {
                painter.rect_filled(
                    Rect::from_min_max(Pos2::new(clip.min.x, inner.max.y), clip.max),
                    CornerRadius::ZERO,
                    dim,
                );
            }
            if inner.min.x > clip.min.x {
                painter.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(clip.min.x, inner.min.y),
                        Pos2::new(inner.min.x, inner.max.y),
                    ),
                    CornerRadius::ZERO,
                    dim,
                );
            }
            if inner.max.x < clip.max.x {
                painter.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(inner.max.x, inner.min.y),
                        Pos2::new(clip.max.x, inner.max.y),
                    ),
                    CornerRadius::ZERO,
                    dim,
                );
            }
            painter.rect_stroke(
                inner,
                CornerRadius::ZERO,
                Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 200)),
                StrokeKind::Outside,
            );
        }
        Annotation::Magnifier {
            x,
            y,
            radius,
            zoom: mag_zoom,
        } => {
            let r = Rect::from_min_max(
                to_screen(*x - *radius, *y - *radius),
                to_screen(*x + *radius, *y + *radius),
            );
            if let Some((base, cache, ctx, used_keys)) = effect_ctx {
                let key = format!(
                    "mag_{ann_idx}_{:.0}_{:.0}_{:.0}_{:.2}",
                    x, y, radius, mag_zoom
                );
                used_keys.insert(key.clone());
                let tex = cache.entry(key.clone()).or_insert_with(|| {
                    let patch = magnify_circle_patch(base, *x, *y, *radius, *mag_zoom);
                    let cimg = ColorImage::from_rgba_unmultiplied(
                        [patch.width() as usize, patch.height() as usize],
                        patch.as_raw(),
                    );
                    ctx.load_texture(key, cimg, TextureOptions::LINEAR)
                });
                painter.image(
                    tex.id(),
                    r,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                painter.circle_stroke(
                    r.center(),
                    *radius * zoom,
                    Stroke::new(2.0_f32, Color32::WHITE),
                );
            }
        }
        Annotation::SmartEraser {
            x,
            y,
            width,
            height,
            fill_color,
        } => {
            let r = Rect::from_min_max(to_screen(*x, *y), to_screen(x + width, y + height));
            painter.rect_filled(r, CornerRadius::ZERO, to_color32(*fill_color));
        }
        Annotation::ImageOverlay {
            x,
            y,
            width,
            height,
            image_width,
            image_height,
            rgba_pixels,
        } => {
            let r = Rect::from_min_max(to_screen(*x, *y), to_screen(x + width, y + height));
            if let Some((_, cache, ctx, used_keys)) = effect_ctx {
                let key = format!("ovl_{ann_idx}_{}_{}_{}", image_width, image_height, rgba_pixels.len());
                used_keys.insert(key.clone());
                let tex = cache.entry(key.clone()).or_insert_with(|| {
                    let cimg = ColorImage::from_rgba_unmultiplied(
                        [*image_width as usize, *image_height as usize],
                        rgba_pixels,
                    );
                    ctx.load_texture(key, cimg, TextureOptions::LINEAR)
                });
                painter.image(
                    tex.id(),
                    r,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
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