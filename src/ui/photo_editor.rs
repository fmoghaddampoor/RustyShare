//! Layered photo editing, project persistence, and flattened PNG export.

use super::photo_retouch::{PhotoTool, Selection, SelectionDetail, Stroke};
use super::photo_styles::{Adjustment, LayerExtras, LayerGroup};
use crate::ui::theme::with_usage_tip;
use egui::{ColorImage, Pos2, Rect, TextureHandle, TextureOptions, Ui};
use image::{imageops, ExtendedColorType, ImageEncoder, ImageFormat, RgbaImage};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;

const PROJECT_VERSION: u8 = 2;

/// Persisted layer controls and image payloads. Images and masks use PNG encoding.
#[derive(Serialize, Deserialize)]
struct ProjectLayer {
    controls: LayerControls,
    image: Vec<u8>,
    mask: Option<Vec<u8>>,
}

/// A portable project contains the original layer pixels, masks, and canvas dimensions.
#[derive(Serialize, Deserialize)]
struct ProjectFile {
    version: u8,
    width: u32,
    height: u32,
    layers: Vec<ProjectLayer>,
    #[serde(default)]
    groups: Vec<LayerGroup>,
}

#[derive(Serialize, Deserialize)]
struct LayerControls {
    name: String,
    visible: bool,
    opacity: u8,
    x: i32,
    y: i32,
    brightness: i16,
    #[serde(default)]
    extras: LayerExtras,
}

struct Layer {
    controls: LayerControls,
    image: RgbaImage,
    mask: Option<image::GrayImage>,
}

/// Canvas dimensions and ordered layers, from back to front.
#[derive(Default)]
pub(crate) struct PhotoEditor {
    size: (u32, u32),
    layers: Vec<Layer>,
    groups: Vec<LayerGroup>,
    selected: usize,
    preview: Option<TextureHandle>,
    status: String,
    tool: PhotoTool,
    selection: Option<Selection>,
    selection_preview: Option<TextureHandle>,
    lasso: Vec<Pos2>,
    wand_tolerance: Option<u8>,
    drag_origin: Option<Pos2>,
    clone_source: Option<Pos2>,
    last_brush_point: Option<Pos2>,
    brush_radius: f32,
    undo_pixels: Option<RgbaImage>,
}

impl PhotoEditor {
    pub(crate) fn open_capture(&mut self, image: RgbaImage, name: String) {
        let (width, height) = image.dimensions();
        self.size = (self.size.0.max(width), self.size.1.max(height));
        self.layers.push(Layer {
            controls: LayerControls {
                name,
                visible: true,
                opacity: 255,
                x: 0,
                y: 0,
                brightness: 0,
                extras: LayerExtras::default(),
            },
            image,
            mask: None,
        });
        self.selected = self.layers.len() - 1;
        self.reset_brush();
        self.selection = None;
        self.selection_preview = None;
        self.preview = None;
    }

    /// Renders the editor and applies changes to the selected layer.
    pub(crate) fn render(&mut self, ui: &mut Ui) {
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            if with_usage_tip(
                ui.button("Add image layer"),
                "Add an image above the existing layers",
                "Choose an image file to insert it as a new layer.",
            )
            .clicked()
            {
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    match image::open(&path) {
                        Ok(image) => {
                            let image = image.into_rgba8();
                            if self.layers.is_empty() {
                                self.size = image.dimensions();
                            }
                            self.layers.push(Layer {
                                controls: LayerControls {
                                    name: path
                                        .file_stem()
                                        .unwrap_or_default()
                                        .to_string_lossy()
                                        .into_owned(),
                                    visible: true,
                                    opacity: 255,
                                    x: 0,
                                    y: 0,
                                    brightness: 0,
                                    extras: LayerExtras::default(),
                                },
                                image,
                                mask: None,
                            });
                            self.selected = self.layers.len() - 1;
                            self.reset_brush();
                            self.status.clear();
                            changed = true;
                        }
                        Err(err) => self.status = format!("Could not open layer: {err}"),
                    }
                }
            }
            if with_usage_tip(
                ui.button("Open project"),
                "Open a layered photo project",
                "Choose an .rsphoto file to restore its layers and settings.",
            )
            .clicked()
            {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("RustyShare photo", &["rsphoto"])
                    .pick_file()
                {
                    match Self::load(&path) {
                        Ok(project) => {
                            *self = project;
                            changed = true;
                        }
                        Err(err) => self.status = format!("Could not open project: {err}"),
                    }
                }
            }
            if !self.layers.is_empty() {
                if with_usage_tip(
                    ui.button("Save project"),
                    "Save layers and masks for later editing",
                    "Choose where to save the editable .rsphoto project.",
                )
                .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("RustyShare photo", &["rsphoto"])
                        .set_file_name("photo.rsphoto")
                        .save_file()
                    {
                        self.status = match self.save(&path) {
                            Ok(()) => format!("Saved {}", path.display()),
                            Err(err) => format!("Could not save project: {err}"),
                        };
                    }
                }
                if with_usage_tip(
                    ui.button("Export PNG"),
                    "Flatten the visible layers into a PNG",
                    "Choose an output file to save the current composition.",
                )
                .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("PNG image", &["png"])
                        .set_file_name("photo.png")
                        .save_file()
                    {
                        self.status =
                            match self.composite().save_with_format(&path, ImageFormat::Png) {
                                Ok(()) => format!("Exported {}", path.display()),
                                Err(err) => format!("Could not export PNG: {err}"),
                            };
                    }
                }
            }
        });
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
        if self.layers.is_empty() {
            return;
        }

        let previous_layer = self.selected;
        egui::ComboBox::from_id_salt("photo_layer")
            .selected_text(&self.layers[self.selected].controls.name)
            .show_ui(ui, |ui| {
                for (index, layer) in self.layers.iter().enumerate().rev() {
                    let group = layer
                        .controls
                        .extras
                        .group
                        .and_then(|id| self.groups.iter().find(|g| g.id == id));
                    let label = group.map_or_else(
                        || layer.controls.name.clone(),
                        |group| format!("{} / {}", group.name, layer.controls.name),
                    );
                    ui.selectable_value(&mut self.selected, index, label);
                }
            });
        if self.selected != previous_layer {
            self.reset_brush();
        }
        ui.horizontal_wrapped(|ui| {
            if with_usage_tip(ui.button("Add adjustment layer"), "Adjust the layers below non-destructively",
                "Add an editable brightness, contrast, and saturation adjustment at the current position.").clicked() {
                let parent_group = self.layers[self.selected].controls.extras.group;
                self.selected += 1;
                self.layers.insert(self.selected, Layer {
                    controls: LayerControls {
                        name: "Adjustment".into(), visible: true, opacity: 255, x: 0, y: 0, brightness: 0,
                        extras: LayerExtras { adjustment: Some(Adjustment::default()), group: parent_group, ..Default::default() },
                    },
                    image: RgbaImage::new(1, 1),
                    mask: None,
                });
                self.reset_brush();
                changed = true;
            }
            if with_usage_tip(
                ui.add_enabled(self.selected > 0, egui::Button::new("Move back")),
                "Move the selected layer behind its neighbor",
                "Select a layer and click to move it one step backward.",
            )
                .clicked()
            {
                self.layers.swap(self.selected, self.selected - 1);
                self.selected -= 1;
                self.reset_brush();
                changed = true;
            }
            if with_usage_tip(
                ui.add_enabled(
                    self.selected + 1 < self.layers.len(),
                    egui::Button::new("Move forward"),
                ),
                "Move the selected layer in front of its neighbor",
                "Select a layer and click to move it one step forward.",
            )
                .clicked()
            {
                self.layers.swap(self.selected, self.selected + 1);
                self.selected += 1;
                self.reset_brush();
                changed = true;
            }
            if with_usage_tip(
                ui.button("Remove layer"),
                "Remove the selected layer",
                "Select a layer in the list, then click to delete it from the project.",
            )
            .clicked() {
                self.layers.remove(self.selected);
                self.selected = self.selected.min(self.layers.len().saturating_sub(1));
                self.reset_brush();
                changed = true;
            }
        });
        changed |= self.render_groups(ui);
        if let Some(layer) = self.layers.get_mut(self.selected) {
            changed |= layer.render_controls(ui, &mut self.status);
        }
        changed |= self.render_retouch_controls(ui);
        if changed || (self.preview.is_none() && !self.layers.is_empty()) {
            self.update_preview(ui);
        }
        if let Some(texture) = &self.preview {
            let pixels = texture.size_vec2();
            let scale = (ui.available_width() / pixels.x)
                .min(440.0 / pixels.y)
                .min(1.0);
            let response = ui.add(
                egui::Image::new((texture.id(), pixels * scale))
                    .sense(egui::Sense::click_and_drag()),
            );
            if self.edit_preview(&response) {
                self.update_preview(ui);
                ui.ctx().request_repaint();
            }
            if let Some(selection) = &self.selection {
                let top_left = self.to_preview(response.rect, selection.bounds.min);
                let bottom_right = self.to_preview(response.rect, selection.bounds.max);
                let area = Rect::from_min_max(top_left, bottom_right);
                let stroke = egui::Stroke::new(1.5_f32, ui.visuals().selection.stroke.color);
                if let Some(SelectionDetail::Polygon(points)) = &selection.detail {
                    let points = points
                        .iter()
                        .map(|point| self.to_preview(response.rect, *point))
                        .collect();
                    ui.painter().add(egui::Shape::closed_line(points, stroke));
                } else if let Some(mask) = &self.selection_preview {
                    ui.painter().image(
                        mask.id(),
                        response.rect,
                        Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                } else if selection.ellipse {
                    ui.painter().add(egui::Shape::ellipse_stroke(
                        area.center(),
                        area.size() * 0.5,
                        stroke,
                    ));
                } else {
                    ui.painter()
                        .rect_stroke(area, 0.0, stroke, egui::StrokeKind::Inside);
                }
            }
            if let Some(source) = self.clone_source.filter(|_| self.tool == PhotoTool::Clone) {
                let marker = self.to_preview(response.rect, source);
                ui.painter().circle_stroke(
                    marker,
                    5.0,
                    egui::Stroke::new(2.0_f32, egui::Color32::WHITE),
                );
            }
        }
    }

    fn render_groups(&mut self, ui: &mut Ui) -> bool {
        let Some(selected) = self.layers.get(self.selected) else {
            return false;
        };
        let mut membership = selected.controls.extras.group;
        let mut changed = false;
        ui.collapsing("Layer groups", |ui| {
            if with_usage_tip(
                ui.button("New group"),
                "Group the selected layer",
                "Name the group and assign other layers from the group menu.",
            )
            .clicked()
            {
                let id = (1..)
                    .find(|&id| !self.groups.iter().any(|group| group.id == id))
                    .unwrap();
                self.groups.push(LayerGroup {
                    id,
                    name: format!("Group {id}"),
                    visible: true,
                });
                membership = Some(id);
                changed = true;
            }
            let label = self
                .groups
                .iter()
                .find(|group| Some(group.id) == membership)
                .map_or("Ungrouped", |group| &group.name);
            egui::ComboBox::from_label("Selected layer group")
                .selected_text(label)
                .show_ui(ui, |ui| {
                    changed |= ui
                        .selectable_value(&mut membership, None, "Ungrouped")
                        .changed();
                    for group in &self.groups {
                        changed |= ui
                            .selectable_value(&mut membership, Some(group.id), &group.name)
                            .changed();
                    }
                });
            let mut dissolve = None;
            for group in &mut self.groups {
                ui.horizontal_wrapped(|ui| {
                    changed |= ui.checkbox(&mut group.visible, "Show group").changed();
                    ui.text_edit_singleline(&mut group.name);
                    if with_usage_tip(
                        ui.small_button("Ungroup"),
                        "Remove the group without deleting its layers",
                        "Click to keep the layers in place and remove this group.",
                    )
                    .clicked()
                    {
                        dissolve = Some(group.id);
                    }
                });
            }
            if let Some(id) = dissolve {
                if membership == Some(id) {
                    membership = None;
                }
                self.groups.retain(|group| group.id != id);
                for layer in &mut self.layers {
                    if layer.controls.extras.group == Some(id) {
                        layer.controls.extras.group = None;
                    }
                }
                changed = true;
            }
        });
        self.layers[self.selected].controls.extras.group = membership;
        changed
    }

    fn render_retouch_controls(&mut self, ui: &mut Ui) -> bool {
        if self.layers.is_empty() {
            return false;
        }
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            for (tool, label, summary, usage) in [
                (
                    PhotoTool::Rectangle,
                    "Rectangle selection",
                    "Restrict retouching to a rectangle",
                    "Drag over the area you want to retouch.",
                ),
                (
                    PhotoTool::Ellipse,
                    "Ellipse selection",
                    "Restrict retouching to an ellipse",
                    "Drag over the area you want to retouch.",
                ),
                (
                    PhotoTool::Lasso,
                    "Lasso",
                    "Select a freehand area",
                    "Drag around the outline of the area you want to affect.",
                ),
                (
                    PhotoTool::Wand,
                    "Magic wand",
                    "Select connected pixels of a similar color",
                    "Set the tolerance, then click the color you want to select.",
                ),
                (
                    PhotoTool::Soften,
                    "Soften brush",
                    "Blend nearby pixels to soften details",
                    "Set the brush size, then drag across the area.",
                ),
                (
                    PhotoTool::Clone,
                    "Clone stamp",
                    "Paint with pixels sampled from the layer",
                    "Right-click to sample a source, then drag to paint.",
                ),
            ] {
                with_usage_tip(
                    ui.selectable_value(&mut self.tool, tool, label),
                    summary,
                    usage,
                );
            }
            if self.tool == PhotoTool::Wand {
                ui.add(
                    egui::Slider::new(self.wand_tolerance.get_or_insert(24), 0..=120)
                        .text("Tolerance"),
                );
            }
            if with_usage_tip(
                ui.add_enabled(
                    self.selection.is_some(),
                    egui::Button::new("Clear selection"),
                ),
                "Remove the current selection",
                "Click to let retouching apply anywhere on the selected layer.",
            )
            .clicked()
            {
                self.selection = None;
                self.selection_preview = None;
            }
            if !self.tool.is_selection() {
                if self.brush_radius == 0.0 {
                    self.brush_radius = 18.0;
                }
                ui.add(egui::Slider::new(&mut self.brush_radius, 2.0..=72.0).text("Brush radius"));
                if self.tool == PhotoTool::Clone {
                    ui.label("Right-click the canvas to set the clone source.");
                }
            }
            if with_usage_tip(
                ui.add_enabled(
                    self.undo_pixels.is_some(),
                    egui::Button::new("Undo brush stroke"),
                ),
                "Restore pixels from before the last stroke",
                "Click after a soften or clone stroke to undo it.",
            )
            .clicked()
            {
                if let Some(pixels) = self.undo_pixels.take() {
                    self.layers[self.selected].image = pixels;
                    self.last_brush_point = None;
                    changed = true;
                }
            }
        });
        changed
    }

    fn reset_brush(&mut self) {
        self.drag_origin = None;
        self.clone_source = None;
        self.last_brush_point = None;
        self.undo_pixels = None;
    }

    fn to_canvas(&self, rect: Rect, point: Pos2) -> Pos2 {
        let point = rect.clamp(point);
        egui::pos2(
            (point.x - rect.left()) / rect.width() * self.size.0 as f32,
            (point.y - rect.top()) / rect.height() * self.size.1 as f32,
        )
    }

    fn to_preview(&self, rect: Rect, point: Pos2) -> Pos2 {
        rect.min
            + egui::vec2(
                point.x / self.size.0 as f32 * rect.width(),
                point.y / self.size.1 as f32 * rect.height(),
            )
    }

    fn edit_preview(&mut self, response: &egui::Response) -> bool {
        let Some(pointer) = response.interact_pointer_pos() else {
            return false;
        };
        let position = self.to_canvas(response.rect, pointer);
        let primary = egui::PointerButton::Primary;
        if self.tool == PhotoTool::Wand {
            if response.clicked() {
                self.selection = Selection::wand(
                    &self.composite(),
                    position,
                    self.wand_tolerance.unwrap_or(24),
                );
                self.selection_preview =
                    self.selection
                        .as_ref()
                        .and_then(|selection| match &selection.detail {
                            Some(SelectionDetail::Pixels(mask)) => {
                                let longest = mask.width().max(mask.height());
                                let limit =
                                    response.ctx.input(|input| input.max_texture_side) as u32;
                                let scale = (limit as f32 / longest as f32).min(1.0);
                                let width = (mask.width() as f32 * scale).round().max(1.0) as u32;
                                let height = (mask.height() as f32 * scale).round().max(1.0) as u32;
                                let mask = imageops::resize(
                                    mask,
                                    width,
                                    height,
                                    imageops::FilterType::Nearest,
                                );
                                let pixels = mask
                                    .pixels()
                                    .map(|p| {
                                        if p[0] == 255 {
                                            egui::Color32::from_rgba_unmultiplied(48, 152, 255, 90)
                                        } else {
                                            egui::Color32::TRANSPARENT
                                        }
                                    })
                                    .collect();
                                Some(response.ctx.load_texture(
                                    "photo wand selection",
                                    ColorImage {
                                        size: [width as usize, height as usize],
                                        pixels,
                                    },
                                    TextureOptions::NEAREST,
                                ))
                            }
                            _ => None,
                        });
            }
            return false;
        }
        if self.tool == PhotoTool::Lasso {
            if response.drag_started_by(primary) {
                let origin = response
                    .ctx
                    .input(|input| input.pointer.press_origin())
                    .unwrap_or(pointer);
                self.lasso = vec![self.to_canvas(response.rect, origin)];
                self.selection = None;
                self.selection_preview = None;
            }
            if (response.dragged_by(primary) || response.drag_stopped_by(primary))
                && self
                    .lasso
                    .last()
                    .is_some_and(|last| last.distance(position) >= 2.0)
            {
                self.lasso.push(position);
                self.selection = Selection::lasso(&self.lasso);
            }
            return false;
        }
        if self.tool.is_selection() {
            if response.drag_started_by(primary) {
                let origin = response
                    .ctx
                    .input(|input| input.pointer.press_origin())
                    .unwrap_or(pointer);
                self.drag_origin = Some(self.to_canvas(response.rect, origin));
                self.selection_preview = None;
            }
            if let Some(start) = self
                .drag_origin
                .filter(|_| response.dragged_by(primary) || response.drag_stopped_by(primary))
            {
                let bounds = Rect::from_two_pos(start, position);
                self.selection = bounds.is_positive().then_some(Selection {
                    bounds,
                    ellipse: self.tool == PhotoTool::Ellipse,
                    detail: None,
                });
            }
            return false;
        }
        if self.layers[self.selected]
            .controls
            .extras
            .adjustment
            .is_some()
        {
            return false;
        }
        if self.tool == PhotoTool::Clone && response.secondary_clicked() {
            self.clone_source = Some(position);
            return false;
        }
        let source = if self.tool == PhotoTool::Clone {
            let Some(source) = self.clone_source else {
                return false;
            };
            Some(source)
        } else {
            None
        };
        let fresh = response.drag_started_by(primary) || response.clicked();
        if !(fresh || response.dragged_by(primary)) {
            return false;
        }
        if fresh {
            self.undo_pixels = Some(self.layers[self.selected].image.clone());
            self.drag_origin = Some(position);
            self.last_brush_point = None;
        }
        let (Some(original), Some(origin)) = (&self.undo_pixels, self.drag_origin) else {
            return false;
        };
        let layer = &mut self.layers[self.selected];
        let stroke = Stroke {
            original,
            layer_origin: egui::pos2(layer.controls.x as f32, layer.controls.y as f32),
            selection: self.selection.as_ref(),
            radius: self.brush_radius,
            clone_offset: source.map(|source| source - origin),
        };
        let previous = self.last_brush_point.unwrap_or(position);
        let steps =
            ((position.distance(previous) / (self.brush_radius * 0.5)).ceil() as u32).clamp(1, 128);
        for step in 1..=steps {
            stroke.dab(
                &mut layer.image,
                previous.lerp(position, step as f32 / steps as f32),
            );
        }
        self.last_brush_point = Some(position);
        true
    }

    /// Renders visible layers in order, applying position, brightness, opacity, and mask.
    fn composite(&self) -> RgbaImage {
        let mut canvas = RgbaImage::new(self.size.0, self.size.1);
        for layer in self.layers.iter().filter(|layer| layer.controls.visible) {
            let controls = &layer.controls;
            if controls.extras.group.is_some_and(|id| {
                self.groups
                    .iter()
                    .any(|group| group.id == id && !group.visible)
            }) {
                continue;
            }
            if let Some(adjustment) = controls.extras.adjustment {
                adjustment.apply(&mut canvas, controls.opacity);
                continue;
            }
            let mut pixels = layer.image.clone();
            for (x, y, pixel) in pixels.enumerate_pixels_mut() {
                for channel in &mut pixel.0[..3] {
                    *channel =
                        (i32::from(*channel) + i32::from(controls.brightness)).clamp(0, 255) as u8;
                }
                let mask = layer
                    .mask
                    .as_ref()
                    .map_or(255, |mask| mask.get_pixel(x, y).0[0]);
                pixel.0[3] =
                    ((u32::from(pixel.0[3]) * u32::from(controls.opacity) * u32::from(mask)
                        + 32_512)
                        / 65_025) as u8;
            }
            controls.extras.style.paint(
                &mut canvas,
                &mut pixels,
                i64::from(controls.x),
                i64::from(controls.y),
            );
            imageops::overlay(
                &mut canvas,
                &pixels,
                i64::from(controls.x),
                i64::from(controls.y),
            );
        }
        canvas
    }

    fn update_preview(&mut self, ui: &Ui) {
        if self.layers.is_empty() {
            self.preview = None;
            return;
        }
        let pixels = self.composite();
        let limit = ui.input(|input| input.max_texture_side) as u32;
        let display = if pixels.width().max(pixels.height()) > limit {
            crate::tools::create_thumbnail_image(&pixels, limit, limit)
        } else {
            pixels
        };
        let image = ColorImage::from_rgba_unmultiplied(
            [display.width() as usize, display.height() as usize],
            display.as_raw(),
        );
        self.preview = Some(
            ui.ctx()
                .load_texture("photo preview", image, TextureOptions::LINEAR),
        );
    }

    /// Opens a project only after validating its format and all masks.
    fn load(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let project: ProjectFile = serde_json::from_reader(BufReader::new(File::open(path)?))?;
        if !matches!(project.version, 1 | PROJECT_VERSION)
            || project.width == 0
            || project.height == 0
            || u64::from(project.width) * u64::from(project.height) > 128 * 1024 * 1024
            || project.layers.is_empty()
        {
            return Err("Unsupported project version or canvas size".into());
        }
        let mut layers = Vec::with_capacity(project.layers.len());
        for layer in project.layers {
            let image =
                image::load_from_memory_with_format(&layer.image, ImageFormat::Png)?.into_rgba8();
            let mask = layer
                .mask
                .map(|data| {
                    image::load_from_memory_with_format(&data, ImageFormat::Png)
                        .map(|image| image.into_luma8())
                })
                .transpose()?;
            if mask
                .as_ref()
                .is_some_and(|mask| mask.dimensions() != image.dimensions())
            {
                return Err("Layer mask size does not match its image".into());
            }
            layers.push(Layer {
                controls: layer.controls,
                image,
                mask,
            });
        }
        Ok(Self {
            size: (project.width, project.height),
            selected: layers.len() - 1,
            layers,
            groups: project.groups,
            ..Default::default()
        })
    }

    /// Writes the full editable project before replacing any previous file at the destination.
    fn save(&self, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
        fn png(
            pixels: &[u8],
            size: (u32, u32),
            color: ExtendedColorType,
        ) -> image::ImageResult<Vec<u8>> {
            let mut bytes = Vec::new();
            image::codecs::png::PngEncoder::new(&mut bytes)
                .write_image(pixels, size.0, size.1, color)?;
            Ok(bytes)
        }
        let layers = self
            .layers
            .iter()
            .map(|layer| {
                Ok(ProjectLayer {
                    controls: LayerControls {
                        name: layer.controls.name.clone(),
                        ..layer.controls
                    },
                    image: png(
                        layer.image.as_raw(),
                        layer.image.dimensions(),
                        ExtendedColorType::Rgba8,
                    )?,
                    mask: layer
                        .mask
                        .as_ref()
                        .map(|mask| png(mask.as_raw(), mask.dimensions(), ExtendedColorType::L8))
                        .transpose()?,
                })
            })
            .collect::<image::ImageResult<_>>()?;
        let project = ProjectFile {
            version: PROJECT_VERSION,
            width: self.size.0,
            height: self.size.1,
            layers,
            groups: self
                .groups
                .iter()
                .map(|group| LayerGroup {
                    id: group.id,
                    name: group.name.clone(),
                    visible: group.visible,
                })
                .collect(),
        };
        let temporary = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
        let result: Result<(), Box<dyn std::error::Error>> = (|| {
            let mut writer = BufWriter::new(
                File::options()
                    .write(true)
                    .create_new(true)
                    .open(&temporary)?,
            );
            serde_json::to_writer(&mut writer, &project)?;
            writer.flush()?;
            drop(writer);
            fs::rename(&temporary, path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result
    }
}

impl Layer {
    /// Returns whether a control changed the visible composition.
    fn render_controls(&mut self, ui: &mut Ui, status: &mut String) -> bool {
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("Name");
            ui.text_edit_singleline(&mut self.controls.name);
            changed |= ui.checkbox(&mut self.controls.visible, "Visible").changed();
            changed |= ui
                .add(egui::Slider::new(&mut self.controls.opacity, 0..=255).text("Opacity"))
                .changed();
            if self.controls.extras.adjustment.is_none() {
                changed |= ui
                    .add(
                        egui::Slider::new(&mut self.controls.brightness, -255..=255)
                            .text("Brightness"),
                    )
                    .changed();
            }
        });
        if let Some(adjustment) = &mut self.controls.extras.adjustment {
            return changed | adjustment.controls(ui);
        }
        changed |= self.controls.extras.style.controls(ui);
        ui.horizontal_wrapped(|ui| {
            changed |= ui
                .add(egui::DragValue::new(&mut self.controls.x).prefix("X "))
                .changed();
            changed |= ui
                .add(egui::DragValue::new(&mut self.controls.y).prefix("Y "))
                .changed();
            if with_usage_tip(
                ui.button("Import grayscale mask"),
                "Control layer visibility with a mask",
                "Choose a grayscale image the same size as the layer. White keeps pixels visible and black hides them.",
            )
            .clicked() {
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    match image::open(path) {
                        Ok(mask) if (mask.width(), mask.height()) == self.image.dimensions() => {
                            self.mask = Some(mask.into_luma8());
                            status.clear();
                            changed = true;
                        }
                        Ok(_) => *status = "The mask must match the layer dimensions".into(),
                        Err(err) => *status = format!("Could not open layer mask: {err}"),
                    }
                }
            }
            if self.mask.is_some() && with_usage_tip(
                ui.button("Remove mask"),
                "Show the layer without its mask",
                "Click to detach the mask from the selected layer.",
            )
            .clicked() {
                self.mask = None;
                changed = true;
            }
        });
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GrayImage, Luma, Rgba};

    #[test]
    fn project_round_trip_keeps_groups_adjustment_layers_and_styles() {
        let pixels = RgbaImage::from_pixel(3, 1, Rgba([10, 20, 30, 255]));
        let mut project = PhotoEditor::default();
        project.open_capture(pixels.clone(), "Capture".into());
        project.open_capture(RgbaImage::new(1, 1), "Adjustment".into());
        project.groups.push(LayerGroup {
            id: 1,
            name: "Edits".into(),
            visible: true,
        });
        project.layers[0].controls.extras.style = serde_json::from_value(
            serde_json::json!({"overlay": true, "color": [60, 20, 30], "overlay_strength": 255}),
        )
        .unwrap();
        project.layers[1].controls.extras.group = Some(1);
        project.layers[1].controls.extras.adjustment = Some(
            serde_json::from_value(
                serde_json::json!({"brightness": 10, "contrast": 0, "saturation": 0}),
            )
            .unwrap(),
        );
        let path = std::env::temp_dir().join(format!("{}.rsphoto", uuid::Uuid::new_v4()));
        project.save(&path).unwrap();
        let mut loaded = PhotoEditor::load(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(loaded.groups[0].name, "Edits");
        assert_eq!(loaded.composite(), project.composite());
        assert_eq!(loaded.composite().get_pixel(0, 0).0, [86, 46, 56, 255]);
        loaded.groups[0].visible = false;
        assert_eq!(loaded.composite().get_pixel(0, 0).0, [60, 20, 30, 255]);
        assert_eq!(loaded.layers[0].image, pixels);
    }

    #[test]
    fn project_round_trip_keeps_layer_order_masks_and_adjustments() {
        let layer = |name: &str, image, x, brightness, mask| Layer {
            controls: LayerControls {
                name: name.to_owned(),
                visible: true,
                opacity: 255,
                x,
                y: 0,
                brightness,
                extras: LayerExtras::default(),
            },
            image,
            mask,
        };
        let mut mask = GrayImage::from_pixel(2, 1, Luma([255]));
        mask.put_pixel(1, 0, Luma([0]));
        let project = PhotoEditor {
            size: (3, 1),
            layers: vec![
                layer(
                    "Backdrop",
                    RgbaImage::from_pixel(3, 1, Rgba([10, 10, 10, 255])),
                    0,
                    0,
                    None,
                ),
                layer(
                    "Foreground",
                    RgbaImage::from_pixel(2, 1, Rgba([100, 100, 100, 255])),
                    1,
                    40,
                    Some(mask),
                ),
            ],
            ..Default::default()
        };
        let path = std::env::temp_dir().join(format!("{}.rsphoto", uuid::Uuid::new_v4()));
        project.save(&path).unwrap();
        let loaded = PhotoEditor::load(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(loaded.layers[1].controls.name, "Foreground");
        assert_eq!(loaded.composite(), project.composite());
        assert_eq!(
            loaded.composite().as_raw(),
            &[10, 10, 10, 255, 140, 140, 140, 255, 10, 10, 10, 255]
        );
    }
}
