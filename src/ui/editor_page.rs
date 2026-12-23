//! GPUI interactive screenshot annotation editor page.

use crate::app::DashboardPage;
use crate::capture::{copy_image_to_clipboard, save_image_to_file, CaptureRect};
use crate::config::ImageFormatSetting;
use crate::editor::{
    format_step_value, Annotation, AnnotationStyle, AnnotationTool, EditorDocument, StepStyle,
    StickerKind,
};
use crate::history::MediaFilter;
use crate::ui::annotation_icons::{icon_chip, icon_label, AnnotationIcon};
use crate::ui::dashboard::{page_header, DashboardView};
use crate::ui::gpui_image::rgba_to_render_image;
use crate::ui::theme::{rgb_u8, rgba_u8, AppPalette};
use crate::ui::widgets::{
    accent_button, muted, status_badge, stepper, text_tooltip, styled_button,
};
use gpui::{
    canvas, div, fill, point, prelude::*, px, size, AnyElement, Bounds, Context, Corners, Hsla,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Window,
};
use image::RgbaImage;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// Cached rasterized preview of the editor document.
pub struct EditorPreview {
    pub render: Arc<gpui::RenderImage>,
    pub rev: u64,
}

/// Active drag gesture inside the editor canvas.
#[derive(Clone)]
pub struct EditorDrag {
    pub start: (f32, f32),
    pub current: (f32, f32),
    pub points: Vec<[f32; 2]>,
    pub moving: bool,
}

/// Screen-space mapping of the displayed editor image.
#[derive(Clone, Copy)]
pub struct EditorViewTransform {
    pub left: f32,
    pub top: f32,
    pub scale: f32,
}

/// All tools shown in the editor tool palette, in display order.
pub const EDITOR_TOOLS: &[AnnotationTool] = &[
    AnnotationTool::Select,
    AnnotationTool::Rectangle,
    AnnotationTool::Ellipse,
    AnnotationTool::Line,
    AnnotationTool::Arrow,
    AnnotationTool::CurvedArrow,
    AnnotationTool::Freehand,
    AnnotationTool::Highlighter,
    AnnotationTool::Text,
    AnnotationTool::SpeechBalloon,
    AnnotationTool::StepBadge,
    AnnotationTool::Sticker,
    AnnotationTool::Blur,
    AnnotationTool::Pixelate,
    AnnotationTool::Spotlight,
    AnnotationTool::Magnifier,
    AnnotationTool::SmartEraser,
    AnnotationTool::CutOut,
    AnnotationTool::Crop,
    AnnotationTool::ImageOverlay,
];

/// Preset stroke colors offered in the editor toolbar.
pub const EDITOR_COLORS: &[[u8; 4]] = &[
    [235, 64, 52, 255],
    [249, 115, 22, 255],
    [250, 204, 21, 255],
    [48, 164, 108, 255],
    [47, 124, 246, 255],
    [168, 85, 247, 255],
    [255, 255, 255, 255],
    [17, 24, 39, 255],
];

/// Tooltip names of [`EDITOR_COLORS`], in the same order.
pub const EDITOR_COLOR_NAMES: [&str; EDITOR_COLORS.len()] =
    ["Red", "Orange", "Yellow", "Green", "Blue", "Purple", "White", "Black"];

/// Editor session stored in [`RustyShareCore`] while the Editor page is open.
pub struct EditorSession {
    pub doc: EditorDocument,
    pub path: Option<PathBuf>,
    pub tool: AnnotationTool,
    pub style: AnnotationStyle,
    pub zoom: f32,
    pub rev: u64,
    pub color_index: usize,
    pub pending_text_pos: Option<(f32, f32)>,
    pub pending_overlay: Option<RgbaImage>,
    pub status: Option<String>,
}

impl EditorSession {
    /// Creates a new editing session around a captured or loaded image.
    pub fn new(image: RgbaImage, path: Option<PathBuf>) -> Self {
        Self {
            doc: EditorDocument::new(image),
            path,
            tool: AnnotationTool::Rectangle,
            style: AnnotationStyle::default(),
            zoom: 1.0,
            rev: 1,
            color_index: 0,
            pending_text_pos: None,
            pending_overlay: None,
            status: None,
        }
    }

    /// Marks the flattened preview as dirty.
    pub fn bump(&mut self) {
        self.rev = self.rev.wrapping_add(1);
    }

    /// Places the next numbered step badge at an image position.
    pub fn place_step_badge(&mut self, image_x: f32, image_y: f32) {
        self.doc.push_annotation(Annotation::StepLabel {
            x: image_x,
            y: image_y,
            label: format_step_value(self.doc.next_step_number, self.style.step_style),
            radius: 16.0,
            fill_color: self.style.effective_stroke_color(),
            text_color: [255, 255, 255, 255],
        });
        self.bump();
    }

    /// Commits text typed into the shared inline editor for the Text and Balloon tools.
    pub fn commit_text(&mut self, text: String) {
        let text = text.trim_end().to_string();
        if text.is_empty() {
            self.pending_text_pos = None;
            return;
        }
        let (px, py) = self.pending_text_pos.take().unwrap_or_else(|| {
            (self.doc.base_image.width() as f32 * 0.3, self.doc.base_image.height() as f32 * 0.3)
        });
        let color = self.style.effective_stroke_color();
        let font_size = self.style.font_size;
        let annotation = match self.tool {
            AnnotationTool::SpeechBalloon => {
                let w = (text.chars().count() as f32 * font_size * 0.62 + 36.0).max(160.0);
                let h = (font_size * 2.0 + 24.0).max(56.0);
                Annotation::SpeechBalloon {
                    x: px,
                    y: py,
                    width: w,
                    height: h,
                    tail_x: px + 24.0,
                    tail_y: py + h + 18.0,
                    text,
                    stroke_color: color,
                    fill_color: [255, 255, 255, 240],
                    text_color: [17, 24, 39, 255],
                    stroke_width: 2.0,
                    font_size,
                }
            }
            _ => Annotation::StyledText {
                x: px,
                y: py,
                text,
                color,
                font_size,
                background_color: None,
                font_family: self.style.font_family,
                bold: self.style.bold,
                italic: self.style.italic,
                drop_shadow: self.style.drop_shadow,
                custom_font_name: None,
            },
        };
        self.doc.push_annotation(annotation);
        self.bump();
    }
}

fn build_drag_annotation(
    tool: AnnotationTool,
    style: &AnnotationStyle,
    drag: &EditorDrag,
    doc: &EditorDocument,
) -> Option<Annotation> {
    build_annotation_from_drag(tool, style, drag.start, drag.current, &drag.points, doc)
}

/// Builds a new annotation from drag geometry in image pixel coordinates.
/// Shared by the Image Editor page and the capture overlay's live annotation tools.
pub(crate) fn build_annotation_from_drag(
    tool: AnnotationTool,
    style: &AnnotationStyle,
    start: (f32, f32),
    current: (f32, f32),
    points: &[[f32; 2]],
    doc: &EditorDocument,
) -> Option<Annotation> {
    let (sx, sy) = start;
    let (ex, ey) = current;
    let x = sx.min(ex);
    let y = sy.min(ey);
    let w = (ex - sx).abs();
    let h = (ey - sy).abs();
    let color = style.effective_stroke_color();
    let sw = style.stroke_width;
    match tool {
        AnnotationTool::Rectangle => Some(Annotation::Rectangle {
            x, y, width: w, height: h, stroke_color: color, fill_color: style.fill_color, stroke_width: sw,
        }),
        AnnotationTool::Ellipse => Some(Annotation::Ellipse {
            x, y, width: w, height: h, stroke_color: color, fill_color: style.fill_color, stroke_width: sw,
        }),
        AnnotationTool::Line => Some(Annotation::Line { x1: sx, y1: sy, x2: ex, y2: ey, color, stroke_width: sw }),
        AnnotationTool::Arrow => Some(Annotation::Arrow { x1: sx, y1: sy, x2: ex, y2: ey, color, stroke_width: sw }),
        AnnotationTool::CurvedArrow => {
            let mx = (sx + ex) * 0.5;
            let my = (sy + ey) * 0.5;
            let dx = ex - sx;
            let dy = ey - sy;
            Some(Annotation::CurvedArrow {
                x1: sx, y1: sy, cx: mx - dy * 0.25, cy: my + dx * 0.25, x2: ex, y2: ey, color, stroke_width: sw,
            })
        }
        AnnotationTool::Freehand => Some(Annotation::Freehand {
            points: points.to_vec(),
            color,
            stroke_width: sw,
        }),
        AnnotationTool::Highlighter => Some(Annotation::Highlighter {
            points: points.to_vec(),
            color: [255, 235, 59, 120],
            stroke_width: 18.0,
        }),
        AnnotationTool::Sticker => Some(Annotation::Sticker {
            x: ex,
            y: ey,
            size: 48.0,
            kind: style.sticker_kind,
            color,
        }),
        AnnotationTool::Blur => Some(Annotation::Blur { x, y, width: w, height: h, radius: style.blur_radius }),
        AnnotationTool::Pixelate => Some(Annotation::Pixelate {
            x, y, width: w, height: h, block_size: style.pixelate_block_size,
        }),
        AnnotationTool::Spotlight => Some(Annotation::Spotlight { x, y, width: w, height: h, dim_alpha: 150 }),
        AnnotationTool::Magnifier => {
            let radius = ((ex - sx).hypot(ey - sy)).max(24.0);
            Some(Annotation::Magnifier { x: sx, y: sy, radius, zoom: style.magnifier_zoom })
        }
        AnnotationTool::SmartEraser => {
            let fill_color = doc.sample_smart_eraser_color(x as i32, y as i32, w.max(1.0) as u32, h.max(1.0) as u32);
            Some(Annotation::SmartEraser { x, y, width: w, height: h, fill_color })
        }
        _ => None,
    }
}

fn save_editor_to_path(path: &Path, image: &RgbaImage) -> Result<(), String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("png").to_ascii_lowercase();
    let format = match ext.as_str() {
        "jpg" | "jpeg" => ImageFormatSetting::Jpeg { quality: 92 },
        "webp" => ImageFormatSetting::WebP,
        "bmp" => ImageFormatSetting::Bmp,
        "tiff" | "tif" => ImageFormatSetting::Tiff,
        "gif" => ImageFormatSetting::Gif,
        _ => ImageFormatSetting::Png,
    };
    save_image_to_file(image, path, format).map(|_| ())
}

impl DashboardView {
    fn editor_img_coords(&self, pos: Point<Pixels>) -> Option<(f32, f32)> {
        let t = self.editor_view.get()?;
        if t.scale <= 0.0001 {
            return None;
        }
        Some((
            (pos.x.as_f32() - t.left) / t.scale,
            (pos.y.as_f32() - t.top) / t.scale,
        ))
    }

    fn editor_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some((ix, iy)) = self.editor_img_coords(event.position) else { return };
        let (tool, has_editor) = {
            let c = self.core.read(cx);
            (c.editor.as_ref().map(|e| e.tool), c.editor.is_some())
        };
        if !has_editor {
            return;
        }
        match tool.unwrap_or(AnnotationTool::Rectangle) {
            AnnotationTool::StepBadge => {
                self.core.update(cx, |core, cx| {
                    if let Some(ed) = core.editor.as_mut() {
                        ed.place_step_badge(ix, iy);
                    }
                    cx.notify();
                });
            }
            AnnotationTool::Text | AnnotationTool::SpeechBalloon => {
                self.core.update(cx, |core, cx| {
                    if let Some(ed) = core.editor.as_mut() {
                        ed.pending_text_pos = Some((ix, iy));
                    }
                    core.begin_edit("editor.text", "", "Type text, press Enter to place", false);
                    cx.notify();
                });
                window.focus(&self.edit_focus, cx);
            }
            AnnotationTool::Sticker => {
                self.core.update(cx, |core, cx| {
                    if let Some(ed) = core.editor.as_mut() {
                        let style = ed.style.clone();
                        ed.doc.push_annotation(Annotation::Sticker {
                            x: ix,
                            y: iy,
                            size: 48.0,
                            kind: style.sticker_kind,
                            color: style.effective_stroke_color(),
                        });
                        ed.bump();
                    }
                    cx.notify();
                });
            }
            AnnotationTool::ImageOverlay => {
                self.core.update(cx, |core, cx| {
                    if let Some(ed) = core.editor.as_mut() {
                        if let Some(overlay) = ed.pending_overlay.clone() {
                            let (ow, oh) = (overlay.width() as f32, overlay.height() as f32);
                            let scale = (320.0 / ow).min(1.0);
                            let (w, h) = (ow * scale, oh * scale);
                            ed.doc.push_annotation(Annotation::ImageOverlay {
                                x: ix,
                                y: iy,
                                width: w,
                                height: h,
                                image_width: overlay.width(),
                                image_height: overlay.height(),
                                rgba_pixels: overlay.into_raw(),
                            });
                            ed.bump();
                            core.set_status("Placed image overlay");
                        } else {
                            core.set_status("Choose an overlay image first (Overlay Image button)");
                        }
                    }
                    cx.notify();
                });
            }
            AnnotationTool::Select => {
                let mut moving = false;
                self.core.update(cx, |core, cx| {
                    if let Some(ed) = core.editor.as_mut() {
                        if let Some(idx) = ed.doc.hit_test(ix, iy) {
                            ed.doc.selected_index = Some(idx);
                            ed.doc.checkpoint_undo();
                            moving = true;
                        } else {
                            ed.doc.selected_index = None;
                        }
                    }
                    cx.notify();
                });
                self.editor_drag = Some(EditorDrag {
                    start: (ix, iy),
                    current: (ix, iy),
                    points: vec![[ix, iy]],
                    moving,
                });
            }
            _ => {
                self.editor_drag = Some(EditorDrag {
                    start: (ix, iy),
                    current: (ix, iy),
                    points: vec![[ix, iy]],
                    moving: false,
                });
                cx.notify();
            }
        }
    }

    fn editor_mouse_move(&mut self, event: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some((ix, iy)) = self.editor_img_coords(event.position) else { return };
        let Some(drag) = self.editor_drag.as_mut() else { return };
        let prev = drag.current;
        drag.current = (ix, iy);
        if drag.points.len() < 4096 {
            drag.points.push([ix, iy]);
        }
        let moving = drag.moving;
        let dx = ix - prev.0;
        let dy = iy - prev.1;
        if moving {
            self.core.update(cx, |core, cx| {
                if let Some(ed) = core.editor.as_mut() {
                    if let Some(idx) = ed.doc.selected_index {
                        if let Some(ann) = ed.doc.annotations.get_mut(idx) {
                            ann.translate(dx, dy);
                        }
                        ed.bump();
                    }
                }
                cx.notify();
            });
        }
        cx.notify();
    }

    fn editor_mouse_up(&mut self, event: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.editor_drag.take() else { return };
        let Some((ix, iy)) = self.editor_img_coords(event.position) else { return };
        let mut drag = drag;
        drag.current = (ix, iy);
        let tool = self.core.read(cx).editor.as_ref().map(|e| e.tool).unwrap_or(AnnotationTool::Rectangle);
        self.core.update(cx, |core, cx| {
            if let Some(ed) = core.editor.as_mut() {
                match tool {
                    AnnotationTool::Select => {
                        ed.bump();
                    }
                    AnnotationTool::Crop => {
                        let x = drag.start.0.min(ix);
                        let y = drag.start.1.min(iy);
                        let w = (ix - drag.start.0).abs();
                        let h = (iy - drag.start.1).abs();
                        if w >= 8.0 && h >= 8.0 {
                            ed.doc.apply_crop(CaptureRect {
                                x: x.round() as i32,
                                y: y.round() as i32,
                                width: w.round() as u32,
                                height: h.round() as u32,
                            });
                            ed.bump();
                            core.set_status("Cropped image");
                        }
                    }
                    AnnotationTool::CutOut => {
                        let horizontal = (ix - drag.start.0).abs() >= (iy - drag.start.1).abs();
                        let (start, end) = if horizontal {
                            (drag.start.0.min(ix).round() as i32, drag.start.0.max(ix).round() as i32)
                        } else {
                            (drag.start.1.min(iy).round() as i32, drag.start.1.max(iy).round() as i32)
                        };
                        if (end - start).abs() >= 4 {
                            // A sideways drag removes columns; `true` would remove rows.
                            ed.doc.apply_cutout_styled(!horizontal, start, end, ed.style.cutout_style);
                            ed.bump();
                            core.set_status("Applied cut-out band");
                        }
                    }
                    AnnotationTool::Text | AnnotationTool::SpeechBalloon | AnnotationTool::StepBadge => {}
                    _ => {
                        if let Some(ann) = build_drag_annotation(tool, &ed.style, &drag, &ed.doc) {
                            ed.doc.push_annotation(ann);
                            ed.bump();
                        }
                    }
                }
            }
            cx.notify();
        });
        cx.notify();
    }

    pub(crate) fn render_editor_page(
        &mut self,
        palette: &AppPalette,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Rebuild the rasterized preview when the document revision changed.
        let (rev, session_present) = {
            let c = self.core.read(cx);
            (c.editor.as_ref().map(|e| e.rev).unwrap_or(0), c.editor.is_some())
        };
        if !session_present {
            let core_open = self.core.clone();
            let core_hist = self.core.clone();
            return div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .p(px(16.0))
                .child(page_header(
                    "Image Editor",
                    "No image is open in the annotation editor.",
                    palette,
                    div(),
                ))
                .child(muted("Capture a region, open a history item, or pick an image file to start annotating.", palette))
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(accent_button("editor-open-file", "Open Image File...", palette).on_click(move |_, _, cx| {
                            let core_open = core_open.clone();
                            let dialog = rfd::FileDialog::new()
                                .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tiff"]);
                            crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.pick_file(), move |path, cx| {
                                core_open.update(cx, |core, cx| {
                                    core.open_image_file_in_editor(&path);
                                    cx.notify();
                                });
                            });
                        }))
                        .child(styled_button("editor-open-history", "Back to History", palette).on_click(move |_, _, cx| {
                            core_hist.update(cx, |core, cx| {
                                core.dashboard_page = DashboardPage::History(MediaFilter::All);
                                cx.notify();
                            });
                        })),
                )
                .into_any_element();
        }
        // Moving an annotation redraws only that annotation; the full image is flattened again
        // once the drag ends.
        let is_moving = self.editor_drag.as_ref().is_some_and(|drag| drag.moving);
        let mut move_preview = self.editor_move_preview.take().unwrap_or_default();
        let moving_layers = {
            let c = self.core.read(cx);
            c.editor.as_ref().filter(|_| is_moving).and_then(|ed| {
                let selected_index = ed.doc.selected_index?;
                let mut settled = ed.doc.annotations.clone();
                if selected_index >= settled.len() {
                    return None;
                }
                let moved_annotation = settled.remove(selected_index);
                move_preview.update(&ed.doc.base_image, settled, Some(moved_annotation));
                Some((move_preview.background_render(&ed.doc.base_image), move_preview.live_patch()))
            })
        };
        self.editor_move_preview = moving_layers.is_some().then_some(move_preview);
        if moving_layers.is_none()
            && self.editor_preview.as_ref().map(|p| p.rev) != Some(rev)
        {
            let flattened = {
                let c = self.core.read(cx);
                c.editor.as_ref().map(|e| e.doc.render_flattened())
            };
            if let Some(img) = flattened {
                self.editor_preview = Some(EditorPreview {
                    render: rgba_to_render_image(&img),
                    rev,
                });
            }
        }

        let (
            img_w,
            img_h,
            zoom,
            tool,
            style,
            can_undo,
            can_redo,
            has_annotations,
            ann_count,
            selected_index,
            path_name,
            color_index,
            status,
            base_dims,
            has_pending_overlay,
        ) = {
            let c = self.core.read(cx);
            let ed = c.editor.as_ref().unwrap();
            (
                ed.doc.base_image.width() as f32,
                ed.doc.base_image.height() as f32,
                ed.zoom,
                ed.tool,
                ed.style.clone(),
                ed.doc.can_undo(),
                ed.doc.can_redo(),
                ed.doc.has_annotations(),
                ed.doc.annotations.len(),
                ed.doc.selected_index,
                ed.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()),
                ed.color_index,
                ed.status.clone(),
                (ed.doc.base_image.width(), ed.doc.base_image.height()),
                ed.pending_overlay.is_some(),
            )
        };
        let _ = status;

        // ---- Save / Edit toolbar ----
        let core_undo = self.core.clone();
        let core_redo = self.core.clone();
        let core_clear = self.core.clone();
        let core_del_sel = self.core.clone();
        let core_rot_cw = self.core.clone();
        let core_rot_ccw = self.core.clone();
        let core_flip_h = self.core.clone();
        let core_flip_v = self.core.clone();
        let core_autocrop = self.core.clone();
        let core_zoom_in = self.core.clone();
        let core_zoom_out = self.core.clone();
        let core_zoom_fit = self.core.clone();
        let core_copy = self.core.clone();
        let core_save = self.core.clone();
        let core_save_as = self.core.clone();
        let core_history = self.core.clone();
        let core_overlay_pick = self.core.clone();

        let save_bar = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(5.0))
            .child(
                icon_chip("editor-save", AnnotationIcon::Save, "Save the edited image, replacing the original file", true, true, palette).on_click(move |_, _, cx| {
                    let mut need_dialog = false;
                    let mut saved_ok = false;
                    let mut err_msg: Option<String> = None;
                    core_save.update(cx, |core, cx| {
                        if let Some(ed) = core.editor.as_ref() {
                            if let Some(path) = ed.path.clone() {
                                let flat = ed.doc.render_flattened();
                                match save_editor_to_path(&path, &flat) {
                                    Ok(()) => saved_ok = true,
                                    Err(e) => err_msg = Some(e),
                                }
                            } else {
                                need_dialog = true;
                            }
                        }
                        if saved_ok {
                            core.set_status("Saved annotated image");
                        }
                        if let Some(e) = err_msg {
                            core.set_status(format!("Save failed: {e}"));
                        }
                        cx.notify();
                    });
                    if need_dialog {
                        let core_dlg = core_save.clone();
                        let core_dlg = core_dlg.clone();
                        let dialog = rfd::FileDialog::new()
                            .add_filter("PNG", &["png"])
                            .add_filter("JPEG", &["jpg", "jpeg"])
                            .set_file_name("annotated.png");
                        crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.save_file(), move |dest, cx| {
                            core_dlg.update(cx, |core, cx| {
                                if let Some(ed) = core.editor.as_mut() {
                                    let flat = ed.doc.render_flattened();
                                    match save_editor_to_path(&dest, &flat) {
                                        Ok(()) => {
                                            ed.path = Some(dest.clone());
                                            core.set_status(format!("Saved {}", dest.display()));
                                        }
                                        Err(e) => core.set_status(format!("Save failed: {e}")),
                                    }
                                }
                                cx.notify();
                            });
                        });
                    }
                }),
            )
            .child(
                icon_chip("editor-save-as", AnnotationIcon::SaveAs, "Save the edited image as a new file", false, true, palette).on_click(move |_, _, cx| {
                    let core_save_as = core_save_as.clone();
                    let dialog = rfd::FileDialog::new()
                        .add_filter("PNG", &["png"])
                        .add_filter("JPEG", &["jpg", "jpeg"])
                        .add_filter("WebP", &["webp"])
                        .set_file_name("annotated.png");
                    crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.save_file(), move |dest, cx| {
                        core_save_as.update(cx, |core, cx| {
                            if let Some(ed) = core.editor.as_mut() {
                                let flat = ed.doc.render_flattened();
                                match save_editor_to_path(&dest, &flat) {
                                    Ok(()) => {
                                        ed.path = Some(dest.clone());
                                        core.set_status(format!("Saved {}", dest.display()));
                                    }
                                    Err(e) => core.set_status(format!("Save failed: {e}")),
                                }
                            }
                            cx.notify();
                        });
                    });
                }),
            )
            .child(
                icon_chip("editor-copy", AnnotationIcon::Copy, "Copy the edited image to the clipboard", false, true, palette).on_click(move |_, _, cx| {
                    let mut ok = false;
                    core_copy.update(cx, |core, cx| {
                        if let Some(ed) = core.editor.as_ref() {
                            let flat = ed.doc.render_flattened();
                            if copy_image_to_clipboard(&flat).is_ok() {
                                ok = true;
                            }
                        }
                        if ok {
                            core.set_status("Copied annotated image to clipboard");
                        }
                        cx.notify();
                    });
                }),
            )
            .child(
                icon_chip("editor-to-history", AnnotationIcon::AddToHistory, "Save the edited image as a new item in History", false, true, palette).on_click(move |_, _, cx| {
                    let mut flat_opt = None;
                    core_history.update(cx, |core, cx| {
                        if let Some(ed) = core.editor.as_ref() {
                            flat_opt = Some(ed.doc.render_flattened());
                        }
                        if let Some(flat) = flat_opt.take() {
                            match core.save_tool_image(flat, true) {
                                Ok(entry) => core.set_status(format!("Saved {} to history", entry.file_name)),
                                Err(e) => core.set_status(format!("Save failed: {e}")),
                            }
                        }
                        cx.notify();
                    });
                }),
            )
            .child(
                icon_chip("editor-undo", AnnotationIcon::Undo, "Undo the last change", false, true, palette).on_click(move |_, _, cx| {
                    core_undo.update(cx, |core, cx| {
                        if let Some(ed) = core.editor.as_mut() {
                            if ed.doc.undo() {
                                ed.bump();
                            }
                        }
                        cx.notify();
                    });
                }),
            )
            .child(
                icon_chip("editor-redo", AnnotationIcon::Redo, "Repeat the change that was undone", false, true, palette).on_click(move |_, _, cx| {
                    core_redo.update(cx, |core, cx| {
                        if let Some(ed) = core.editor.as_mut() {
                            if ed.doc.redo() {
                                ed.bump();
                            }
                        }
                        cx.notify();
                    });
                }),
            )
            .child(
                icon_chip("editor-clear", AnnotationIcon::ClearAll, "Remove all annotations from the image", false, true, palette).on_click(move |_, _, cx| {
                    core_clear.update(cx, |core, cx| {
                        if let Some(ed) = core.editor.as_mut() {
                            ed.doc.clear_annotations();
                            ed.bump();
                        }
                        cx.notify();
                    });
                }),
            )
            .child(
                icon_chip("editor-del-selected", AnnotationIcon::Delete, "Delete the selected annotation", false, true, palette).on_click(move |_, _, cx| {
                    core_del_sel.update(cx, |core, cx| {
                        if let Some(ed) = core.editor.as_mut() {
                            if ed.doc.delete_selected() {
                                ed.bump();
                            }
                        }
                        cx.notify();
                    });
                }),
            )
            .child(
                icon_chip("editor-rot-cw", AnnotationIcon::RotateClockwise, "Turn the image 90° to the right", false, true, palette).on_click(move |_, _, cx| {
                    core_rot_cw.update(cx, |core, cx| {
                        if let Some(ed) = core.editor.as_mut() {
                            ed.doc.rotate_90_cw();
                            ed.bump();
                        }
                        cx.notify();
                    });
                }),
            )
            .child(
                icon_chip("editor-rot-ccw", AnnotationIcon::RotateCounterclockwise, "Turn the image 90° to the left", false, true, palette).on_click(move |_, _, cx| {
                    core_rot_ccw.update(cx, |core, cx| {
                        if let Some(ed) = core.editor.as_mut() {
                            ed.doc.rotate_90_ccw();
                            ed.bump();
                        }
                        cx.notify();
                    });
                }),
            )
            .child(
                icon_chip("editor-flip-h", AnnotationIcon::FlipHorizontal, "Mirror the image left to right", false, true, palette).on_click(move |_, _, cx| {
                    core_flip_h.update(cx, |core, cx| {
                        if let Some(ed) = core.editor.as_mut() {
                            ed.doc.flip_horizontal();
                            ed.bump();
                        }
                        cx.notify();
                    });
                }),
            )
            .child(
                icon_chip("editor-flip-v", AnnotationIcon::FlipVertical, "Mirror the image top to bottom", false, true, palette).on_click(move |_, _, cx| {
                    core_flip_v.update(cx, |core, cx| {
                        if let Some(ed) = core.editor.as_mut() {
                            ed.doc.flip_vertical();
                            ed.bump();
                        }
                        cx.notify();
                    });
                }),
            )
            .child(
                icon_chip("editor-autocrop", AnnotationIcon::AutoCrop, "Cut away the plain borders around the image", false, true, palette).on_click(move |_, _, cx| {
                    core_autocrop.update(cx, |core, cx| {
                        if let Some(ed) = core.editor.as_mut() {
                            ed.doc.auto_crop(18);
                            ed.bump();
                        }
                        cx.notify();
                    });
                }),
            )
            .child(icon_chip("editor-zoom-out", AnnotationIcon::ZoomOut, "Show the image smaller", false, true, palette).on_click(move |_, _, cx| {
                core_zoom_out.update(cx, |core, cx| {
                    if let Some(ed) = core.editor.as_mut() {
                        ed.zoom = (ed.zoom - 0.25).max(0.25);
                    }
                    cx.notify();
                });
            }))
            .child(muted(format!("{:.0}%", zoom * 100.0), palette))
            .child(icon_chip("editor-zoom-in", AnnotationIcon::ZoomIn, "Show the image larger", false, true, palette).on_click(move |_, _, cx| {
                core_zoom_in.update(cx, |core, cx| {
                    if let Some(ed) = core.editor.as_mut() {
                        ed.zoom = (ed.zoom + 0.25).min(4.0);
                    }
                    cx.notify();
                });
            }))
            .child(icon_chip("editor-zoom-fit", AnnotationIcon::ZoomFit, "Show the whole image in the window", zoom == 1.0, true, palette).on_click(move |_, _, cx| {
                core_zoom_fit.update(cx, |core, cx| {
                    if let Some(ed) = core.editor.as_mut() {
                        ed.zoom = 1.0;
                    }
                    cx.notify();
                });
            }));

        // ---- Tool palette ----
        let mut tool_row = div().flex().items_center().flex_wrap().gap(px(4.0));
        for t in EDITOR_TOOLS {
            let core_tool = self.core.clone();
            let target = *t;
            let active = tool == target;
            tool_row = tool_row.child(
                icon_chip(
                    format!("editor-tool-{:?}", target),
                    AnnotationIcon::Tool(target),
                    target.description(),
                    active,
                    true,
                    palette,
                )
                .on_click(move |_, _, cx| {
                    core_tool.update(cx, |core, cx| {
                        if let Some(ed) = core.editor.as_mut() {
                            ed.tool = target;
                            ed.pending_text_pos = None;
                            ed.status = Some(target.label().to_string());
                        }
                        cx.notify();
                    });
                }),
            );
        }

        // ---- Color & style controls ----
        let mut color_row = div().flex().items_center().gap(px(4.0));
        for (idx, rgba) in EDITOR_COLORS.iter().enumerate() {
            let core_col = self.core.clone();
            let col = *rgba;
            let active = color_index == idx;
            color_row = color_row.child(
                div()
                    .id(gpui::SharedString::from(format!("editor-color-{idx}")))
                    .tooltip(text_tooltip(palette, format!("Draw in {}", EDITOR_COLOR_NAMES[idx].to_lowercase())))
                    .size(px(20.0))
                    .rounded_sm()
                    .bg(rgb_u8(col[0], col[1], col[2]))
                    .border_2()
                    .border_color(if active { palette.text_primary } else { palette.card_border })
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        core_col.update(cx, |core, cx| {
                            if let Some(ed) = core.editor.as_mut() {
                                ed.color_index = idx;
                                ed.style.stroke_color = col;
                            }
                            cx.notify();
                        });
                    }),
            );
        }

        let core_sw_dec = self.core.clone();
        let core_sw_inc = self.core.clone();
        let core_fs_dec = self.core.clone();
        let core_fs_inc = self.core.clone();
        let core_sticker = self.core.clone();
        let core_step = self.core.clone();
        let core_cutout = self.core.clone();
        let core_bold = self.core.clone();
        let core_italic = self.core.clone();
        let core_shadow = self.core.clone();
        let style_row = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(8.0))
            .child(icon_label("editor-stroke-icon", AnnotationIcon::StrokeWidth, "Line width", palette))
            .child(stepper(
                "editor-sw",
                format!("{:.0}", style.stroke_width),
                palette,
                move |_, cx| {
                    core_sw_dec.update(cx, |core, cx| {
                        if let Some(ed) = core.editor.as_mut() {
                            ed.style.stroke_width = (ed.style.stroke_width - 1.0).clamp(1.0, 24.0);
                        }
                        cx.notify();
                    });
                },
                move |_, cx| {
                    core_sw_inc.update(cx, |core, cx| {
                        if let Some(ed) = core.editor.as_mut() {
                            ed.style.stroke_width = (ed.style.stroke_width + 1.0).clamp(1.0, 24.0);
                        }
                        cx.notify();
                    });
                },
            ))
            .child(icon_label("editor-font-icon", AnnotationIcon::Tool(AnnotationTool::Text), "Text size", palette))
            .child(stepper(
                "editor-fs",
                format!("{:.0}", style.font_size),
                palette,
                move |_, cx| {
                    core_fs_dec.update(cx, |core, cx| {
                        if let Some(ed) = core.editor.as_mut() {
                            ed.style.font_size = (ed.style.font_size - 2.0).clamp(10.0, 96.0);
                        }
                        cx.notify();
                    });
                },
                move |_, cx| {
                    core_fs_inc.update(cx, |core, cx| {
                        if let Some(ed) = core.editor.as_mut() {
                            ed.style.font_size = (ed.style.font_size + 2.0).clamp(10.0, 96.0);
                        }
                        cx.notify();
                    });
                },
            ))
            .child(icon_chip("editor-bold", AnnotationIcon::Bold, "Write new text in bold", style.bold, true, palette).on_click(move |_, _, cx| {
                core_bold.update(cx, |core, cx| {
                    if let Some(ed) = core.editor.as_mut() {
                        ed.style.bold = !ed.style.bold;
                    }
                    cx.notify();
                });
            }))
            .child(icon_chip("editor-italic", AnnotationIcon::Italic, "Write new text in italics", style.italic, true, palette).on_click(move |_, _, cx| {
                core_italic.update(cx, |core, cx| {
                    if let Some(ed) = core.editor.as_mut() {
                        ed.style.italic = !ed.style.italic;
                    }
                    cx.notify();
                });
            }))
            .child(icon_chip("editor-shadow", AnnotationIcon::Shadow, "Put a shadow behind new text", style.drop_shadow, true, palette).on_click(move |_, _, cx| {
                core_shadow.update(cx, |core, cx| {
                    if let Some(ed) = core.editor.as_mut() {
                        ed.style.drop_shadow = !ed.style.drop_shadow;
                    }
                    cx.notify();
                });
            }))
            .child(
                icon_chip("editor-sticker", AnnotationIcon::Sticker(style.sticker_kind), "Switch to the next sticker and place it with a click", false, true, palette)
                    .on_click(move |_, _, cx| {
                        core_sticker.update(cx, |core, cx| {
                            if let Some(ed) = core.editor.as_mut() {
                                let all = StickerKind::all();
                                let idx = all.iter().position(|k| *k == ed.style.sticker_kind).unwrap_or(0);
                                ed.style.sticker_kind = all[(idx + 1) % all.len()];
                                ed.tool = AnnotationTool::Sticker;
                            }
                            cx.notify();
                        });
                    }),
            )
            .child(
                icon_chip("editor-step-style", AnnotationIcon::Step(style.step_style), "Switch step badges between 1, 2, 3 and A, B, C and a, b, c", false, true, palette)
                    .on_click(move |_, _, cx| {
                        core_step.update(cx, |core, cx| {
                            if let Some(ed) = core.editor.as_mut() {
                                let all = [StepStyle::Numbers, StepStyle::UpperLetters, StepStyle::LowerLetters];
                                let idx = all.iter().position(|s| *s == ed.style.step_style).unwrap_or(0);
                                ed.style.step_style = all[(idx + 1) % all.len()];
                            }
                            cx.notify();
                        });
                    }),
            )
            .child(
                icon_chip("editor-cutout-style", AnnotationIcon::Cutout(style.cutout_style), "Switch the edge of a cut-out between dashed, zigzag and wave", false, true, palette)
                    .on_click(move |_, _, cx| {
                        core_cutout.update(cx, |core, cx| {
                            if let Some(ed) = core.editor.as_mut() {
                                use crate::editor::CutoutStyle;
                                let all = [CutoutStyle::Dashed, CutoutStyle::Zigzag, CutoutStyle::Wave];
                                let idx = all.iter().position(|s| *s == ed.style.cutout_style).unwrap_or(0);
                                ed.style.cutout_style = all[(idx + 1) % all.len()];
                            }
                            cx.notify();
                        });
                    }),
            )
            .child(
                icon_chip(
                    "editor-pick-overlay",
                    AnnotationIcon::Tool(AnnotationTool::ImageOverlay),
                    if has_pending_overlay { "Click in the picture to place the chosen image" } else { "Choose an image to place on this picture" },
                    has_pending_overlay,
                    true,
                    palette,
                )
                .on_click(move |_, _, cx| {
                    let core_overlay_pick = core_overlay_pick.clone();
                    let dialog = rfd::FileDialog::new()
                        .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp", "gif"]);
                    crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.pick_file(), move |path, cx| {
                        if let Ok(img) = image::open(&path) {
                            let rgba = img.to_rgba8();
                            core_overlay_pick.update(cx, |core, cx| {
                                if let Some(ed) = core.editor.as_mut() {
                                    ed.pending_overlay = Some(rgba);
                                    ed.tool = AnnotationTool::ImageOverlay;
                                }
                                core.set_status("Click on the image to place the overlay");
                                cx.notify();
                            });
                        }
                    });
                }),
            );

        // ---- Canvas ----
        let transform_cell = Rc::clone(&self.editor_view);
        let (render, moved_patch) = match moving_layers {
            Some((background, patch)) => (Some(background), patch),
            None => (self.editor_preview.as_ref().map(|p| Arc::clone(&p.render)), None),
        };
        let drag_overlay = self.editor_drag.clone();
        let selected_bounds: Option<(f32, f32, f32, f32)> = {
            let c = self.core.read(cx);
            c.editor.as_ref().and_then(|ed| {
                ed.doc
                    .selected_index
                    .and_then(|i| ed.doc.annotations.get(i))
                    .map(|a| a.bounding_box())
            })
        };
        let accent: Hsla = palette.accent.into();
        let dim: Hsla = rgba_u8(0, 0, 0, 70).into();
        let drag_tool = tool;
        let drag_style = style.clone();
        let canvas_bg = palette.input_bg;

        let editor_canvas = canvas(
            move |bounds, _window, _cx| {
                let avail_w = bounds.size.width.as_f32().max(1.0);
                let avail_h = bounds.size.height.as_f32().max(1.0);
                let fit = (avail_w / img_w).min(avail_h / img_h);
                let scale = (fit * zoom).max(0.01);
                let disp_w = img_w * scale;
                let disp_h = img_h * scale;
                let left = bounds.left().as_f32() + (avail_w - disp_w) * 0.5;
                let top = bounds.top().as_f32() + (avail_h - disp_h) * 0.5;
                let t = EditorViewTransform { left, top, scale };
                transform_cell.set(Some(t));
                t
            },
            move |bounds, t, window, _cx| {
                window.paint_quad(fill(bounds, canvas_bg));
                let disp = Bounds::new(
                    point(px(t.left), px(t.top)),
                    size(px(img_w * t.scale), px(img_h * t.scale)),
                );
                if let Some(render) = &render {
                    let _ = window.paint_image(disp, disp, Corners::default(), Arc::clone(render), 0, false);
                }
                if let Some(patch) = &moved_patch {
                    patch.paint(window, disp, (img_w, img_h));
                }
                window.paint_quad(gpui::quad(
                    disp,
                    px(0.0),
                    Hsla::transparent_black(),
                    px(1.0),
                    accent,
                    gpui::BorderStyle::Solid,
                ));
                if let Some((bx, by, bx2, by2)) = selected_bounds {
                    let r = Bounds::new(
                        point(px(t.left + bx * t.scale), px(t.top + by * t.scale)),
                        size(px(((bx2 - bx) * t.scale).max(2.0)), px(((by2 - by) * t.scale).max(2.0))),
                    );
                    window.paint_quad(gpui::quad(
                        r,
                        px(0.0),
                        Hsla::transparent_black(),
                        px(1.5),
                        accent,
                        gpui::BorderStyle::Dashed,
                    ));
                }
                if let Some(drag) = &drag_overlay {
                    let sx = t.left + drag.start.0 * t.scale;
                    let sy = t.top + drag.start.1 * t.scale;
                    let cx2 = t.left + drag.current.0 * t.scale;
                    let cy2 = t.top + drag.current.1 * t.scale;
                    if drag_tool == AnnotationTool::Freehand || drag_tool == AnnotationTool::Highlighter {
                        let dot = if drag_tool == AnnotationTool::Highlighter { 9.0 } else { (drag_style.stroke_width * t.scale * 0.5).max(2.0) };
                        let col: Hsla = if drag_tool == AnnotationTool::Highlighter {
                            rgba_u8(255, 235, 59, 140).into()
                        } else {
                            let c = drag_style.effective_stroke_color();
                            rgba_u8(c[0], c[1], c[2], c[3]).into()
                        };
                        for p in &drag.points {
                            let bx = t.left + p[0] * t.scale - dot * 0.5;
                            let by = t.top + p[1] * t.scale - dot * 0.5;
                            window.paint_quad(fill(Bounds::new(point(px(bx), px(by)), size(px(dot), px(dot))), col));
                        }
                    } else {
                        let r = Bounds::from_corners(point(px(sx.min(cx2)), px(sy.min(cy2))), point(px(sx.max(cx2)), px(sy.max(cy2))));
                        window.paint_quad(fill(r, dim));
                        window.paint_quad(gpui::quad(r, px(0.0), Hsla::transparent_black(), px(1.5), accent, gpui::BorderStyle::Solid));
                    }
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full();

        let mut canvas_wrap = div()
            .id("editor-canvas")
            .relative()
            .flex_1()
            .min_h(px(220.0))
            .w_full()
            .rounded_lg()
            .overflow_hidden()
            .border_1()
            .border_color(palette.card_border)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::editor_mouse_down))
            .on_mouse_move(cx.listener(Self::editor_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::editor_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::editor_mouse_up))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, _: &MouseDownEvent, _window, cx| {
                this.editor_drag = None;
                this.core.update(cx, |core, cx| {
                    if let Some(ed) = core.editor.as_mut() {
                        ed.pending_text_pos = None;
                        ed.doc.selected_index = None;
                    }
                    cx.notify();
                });
            }))
            .child(editor_canvas);

        // Text annotation input bar shown while typing text.
        let editing_text = self
            .core
            .read(cx)
            .inline_edit
            .as_ref()
            .is_some_and(|e| e.key == "editor.text");
        if editing_text {
            canvas_wrap = canvas_wrap.child(
                div()
                    .absolute()
                    .top(px(10.0))
                    .left(px(10.0))
                    .right(px(10.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .p(px(8.0))
                    .rounded_md()
                    .bg(palette.card_bg)
                    .border_1()
                    .border_color(palette.accent)
                    .child(div().flex_1().child(self.edit_input.clone()))
                    .child(
                        accent_button("editor-text-done", "Place", palette).on_click({
                            let core_done = self.core.clone();
                            move |_, _, cx| {
                                core_done.update(cx, |core, cx| {
                                    core.submit_inline_edit();
                                    cx.notify();
                                });
                            }
                        }),
                    )
                    .child(
                        styled_button("editor-text-cancel", "Cancel", palette).on_click({
                            let core_cancel = self.core.clone();
                            move |_, _, cx| {
                                core_cancel.update(cx, |core, cx| {
                                    core.cancel_edit();
                                    if let Some(ed) = core.editor.as_mut() {
                                        ed.pending_text_pos = None;
                                    }
                                    cx.notify();
                                });
                            }
                        }),
                    ),
            );
        }

        let info_line = format!(
            "{}×{} px · {} annotation(s){} · Tool: {} — {}",
            base_dims.0,
            base_dims.1,
            ann_count,
            selected_index.map(|i| format!(" · selected #{i}")).unwrap_or_default(),
            tool.label(),
            tool_hint(tool),
        );

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .gap(px(8.0))
            .p(px(14.0))
            .child(page_header(
                "Image Editor",
                path_name.unwrap_or_else(|| "Unsaved capture".to_string()),
                palette,
                div().flex().items_center().gap(px(6.0)).when(has_annotations, |d| {
                    d.child(status_badge(
                        format!("{ann_count} annotation(s)"),
                        palette.accent_soft(),
                        palette.accent,
                    ))
                }),
            ))
            .child(save_bar)
            .child(tool_row)
            .child(div().flex().items_center().flex_wrap().gap(px(10.0)).child(color_row).child(style_row))
            .child(muted(info_line, palette))
            .child(canvas_wrap)
            .when(!can_undo && !can_redo, |d| d)
            .into_any_element()
    }
}

fn tool_hint(tool: AnnotationTool) -> &'static str {
    match tool {
        AnnotationTool::Select => "click an annotation to select, drag to move it",
        AnnotationTool::Text | AnnotationTool::SpeechBalloon | AnnotationTool::StepBadge => {
            "click on the image, type text, press Enter to place"
        }
        AnnotationTool::Sticker => "click to stamp the selected sticker",
        AnnotationTool::ImageOverlay => "choose an image, then click to place it",
        AnnotationTool::Crop => "drag a rectangle to crop the image",
        AnnotationTool::CutOut => "drag horizontally or vertically to cut a band",
        AnnotationTool::Magnifier => "drag from the center outward to size the magnifier",
        _ => "drag on the image to draw",
    }
}
