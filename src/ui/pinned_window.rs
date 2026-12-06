use crate::capture::{copy_image_to_clipboard, save_image_to_file};
use crate::config::{ImageFormatSetting, ThemeMode};
use crate::ui::theme::{with_usage_tip, AppPalette};
use egui::{
    Color32, ColorImage, CornerRadius, Pos2, Rect, RichText, Stroke, StrokeKind, TextureHandle,
    TextureOptions, UiBuilder, Vec2, ViewportBuilder, ViewportCommand, ViewportId,
};
use image::RgbaImage;
use std::sync::{Arc, Mutex};

/// Event bubbled back to `RustyShareApp` from a floating pinned snip window.
pub enum PinnedManagerEvent {
    OpenInEditor(RgbaImage),
    Status(String),
}

enum PinnedAction {
    Copy,
    SaveAs,
    OpenInEditor,
}

struct PinnedSnipState {
    image: RgbaImage,
    texture: Option<TextureHandle>,
    title: String,
    zoom: f32,
    opacity: f32,
    show_border: bool,
    closed: bool,
    pending_action: Option<PinnedAction>,
}

struct PinnedSnipEntry {
    id: ViewportId,
    state: Arc<Mutex<PinnedSnipState>>,
}

/// Manages ShareX-style always-on-top borderless floating pinned screenshots.
pub struct PinnedSnipManager {
    entries: Vec<PinnedSnipEntry>,
    next_seq: u64,
}

impl Default for PinnedSnipManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PinnedSnipManager {
    /// Creates an empty `PinnedSnipManager`.
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            next_seq: 1,
        }
    }

    /// Returns the count of currently open pinned windows.
    pub fn count(&self) -> usize {
        self.entries.len()
    }

    /// Opens a new always-on-top floating pin window around `image`.
    pub fn pin_image(&mut self, image: RgbaImage, title: impl Into<String>) {
        let seq = self.next_seq;
        self.next_seq += 1;
        let title_str = title.into();
        log::info!(
            "Opening pinned snip #{seq}: {title_str} ({}x{})",
            image.width(),
            image.height()
        );
        let id = ViewportId::from_hash_of(format!("rustyshare_pin_{seq}"));
        let initial_zoom = compute_initial_zoom(image.width(), image.height());
        let state = Arc::new(Mutex::new(PinnedSnipState {
            image,
            texture: None,
            title: title_str,
            zoom: initial_zoom,
            opacity: 1.0,
            show_border: true,
            closed: false,
            pending_action: None,
        }));
        self.entries.push(PinnedSnipEntry { id, state });
    }

    /// Renders all open pinned windows and returns any queued parent actions.
    pub fn render_all(&mut self, ctx: &egui::Context, palette: &AppPalette) -> Vec<PinnedManagerEvent> {
        let mut events = Vec::new();
        for entry in &self.entries {
            let Ok((title, img_w, img_h, zoom, closed)) = entry.state.lock().map(|guard| {
                (
                    guard.title.clone(),
                    guard.image.width().max(1) as f32,
                    guard.image.height().max(1) as f32,
                    guard.zoom,
                    guard.closed,
                )
            }) else {
                continue;
            };
            if closed {
                continue;
            }

            let init_w = (img_w * zoom).clamp(140.0, 1280.0);
            let init_h = (img_h * zoom).clamp(90.0, 900.0);
            let builder = ViewportBuilder::default()
                .with_title(format!("Pin — {title}"))
                .with_decorations(false)
                .with_always_on_top()
                .with_taskbar(false)
                .with_resizable(false)
                .with_inner_size([init_w, init_h]);

            let state_arc = Arc::clone(&entry.state);
            let pal = palette.clone();
            ctx.show_viewport_deferred(entry.id, builder, move |ctx, _class| {
                if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape))
                {
                    if let Ok(mut g) = state_arc.lock() {
                        g.closed = true;
                    }
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    return;
                }

                let Ok(mut guard) = state_arc.lock() else {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    return;
                };
                if guard.closed {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    return;
                }
                if guard.texture.is_none() {
                    let color_img = ColorImage::from_rgba_unmultiplied(
                        [guard.image.width() as usize, guard.image.height() as usize],
                        guard.image.as_raw(),
                    );
                    guard.texture = Some(ctx.load_texture(
                        format!("pinned_tex_{}", guard.title),
                        color_img,
                        TextureOptions::LINEAR,
                    ));
                }

                // Scroll to zoom; Ctrl+Scroll to adjust window opacity
                let (scroll_y, ctrl_held) = ctx.input(|i| (i.raw_scroll_delta.y, i.modifiers.ctrl));
                if scroll_y.abs() > 0.1 {
                    if ctrl_held {
                        let delta = if scroll_y > 0.0 { 0.08 } else { -0.08 };
                        guard.opacity = (guard.opacity + delta).clamp(0.25, 1.0);
                    } else {
                        let factor = if scroll_y > 0.0 { 1.1 } else { 0.9 };
                        guard.zoom = (guard.zoom * factor).clamp(0.2, 4.0);
                        let new_w = (guard.image.width().max(1) as f32 * guard.zoom)
                            .clamp(120.0, 1600.0);
                        let new_h = (guard.image.height().max(1) as f32 * guard.zoom)
                            .clamp(80.0, 1000.0);
                        ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(new_w, new_h)));
                    }
                }

                let alpha = (guard.opacity * 255.0).round().clamp(40.0, 255.0) as u8;
                let tint = Color32::from_rgba_unmultiplied(255, 255, 255, alpha);
                let show_border = guard.show_border;
                let tex_id = guard.texture.as_ref().map(|t| t.id());
                let is_dark = pal.mode == ThemeMode::Dark;
                let zoom_pct = (guard.zoom * 100.0).round() as u32;
                let op_pct = (guard.opacity * 100.0).round() as u32;

                egui::CentralPanel::default()
                    .frame(egui::Frame::new().fill(if is_dark {
                        Color32::from_rgb(18, 20, 26)
                    } else {
                        Color32::from_rgb(240, 243, 248)
                    }))
                    .show(ctx, |ui| {
                        let full = ui.max_rect();
                        let resp = with_usage_tip(
                            ui.interact(
                                full,
                                egui::Id::new("pinned_surface"),
                                egui::Sense::click_and_drag(),
                            ),
                            "Pinned Always-on-Top Snip",
                            "Drag to move · Scroll to zoom · Ctrl+Scroll for opacity · Right-click for actions · Double-click or Esc closes.",
                        );
                        if resp.drag_started() {
                            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                        }
                        if resp.double_clicked() {
                            guard.closed = true;
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }

                        if let Some(id) = tex_id {
                            ui.painter().image(
                                id,
                                full,
                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                tint,
                            );
                        }
                        if show_border {
                            ui.painter().rect_stroke(
                                full,
                                CornerRadius::ZERO,
                                Stroke::new(2.0_f32, pal.accent),
                                StrokeKind::Inside,
                            );
                        }

                        if ui.rect_contains_pointer(full) {
                            let pill_rect = Rect::from_min_size(
                                Pos2::new(full.max.x - 118.0, full.min.y + 6.0),
                                Vec2::new(112.0, 24.0),
                            );
                            ui.painter().rect_filled(
                                pill_rect,
                                CornerRadius::same(12),
                                Color32::from_rgba_unmultiplied(15, 18, 26, 215),
                            );
                            ui.allocate_new_ui(
                                UiBuilder::new().max_rect(pill_rect.shrink2(Vec2::new(8.0, 2.0))),
                                |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(format!("{zoom_pct}% · {op_pct}%"))
                                                .size(10.5)
                                                .color(Color32::WHITE),
                                        );
                                        if with_usage_tip(
                                            ui.small_button(RichText::new("×").color(Color32::WHITE)),
                                            "Close Pinned Window",
                                            "Click or press Esc / double-click image to close.",
                                        )
                                        .clicked()
                                        {
                                            guard.closed = true;
                                            ctx.send_viewport_cmd(ViewportCommand::Close);
                                        }
                                    });
                                },
                            );
                        }

                        resp.context_menu(|ui| {
                            ui.set_min_width(175.0);
                            if with_usage_tip(
                                ui.button("Copy Image"),
                                "Copy Pinned Image",
                                "Place this pinned image onto the clipboard.",
                            )
                            .clicked()
                            {
                                guard.pending_action = Some(PinnedAction::Copy);
                                ui.close_menu();
                            }
                            if with_usage_tip(
                                ui.button("Save As..."),
                                "Save Pinned Image",
                                "Export this pinned screenshot to a PNG or JPEG file.",
                            )
                            .clicked()
                            {
                                guard.pending_action = Some(PinnedAction::SaveAs);
                                ui.close_menu();
                            }
                            if with_usage_tip(
                                ui.button("Open in Editor"),
                                "Edit Pinned Image",
                                "Open this pinned screenshot inside RustyShare's editor.",
                            )
                            .clicked()
                            {
                                guard.pending_action = Some(PinnedAction::OpenInEditor);
                                ui.close_menu();
                            }
                            ui.separator();
                            if with_usage_tip(
                                ui.button("Reset Zoom (100%)"),
                                "Reset Size to 100%",
                                "Restore native pixel dimensions (or scroll wheel to zoom).",
                            )
                            .clicked()
                            {
                                guard.zoom = 1.0;
                                let w = (guard.image.width().max(1) as f32).clamp(120.0, 1600.0);
                                let h = (guard.image.height().max(1) as f32).clamp(80.0, 1000.0);
                                ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(w, h)));
                                ui.close_menu();
                            }
                            if with_usage_tip(
                                ui.button("Toggle Border"),
                                "Show or Hide Pin Frame Border",
                                "Toggle the 2px accent border around the floating window.",
                            )
                            .clicked()
                            {
                                guard.show_border = !guard.show_border;
                                ui.close_menu();
                            }
                            let opacity = ui.menu_button("Opacity", |ui| {
                                for (label, val) in
                                    [("100%", 1.0_f32), ("85%", 0.85), ("70%", 0.70), ("50%", 0.50)]
                                {
                                    if with_usage_tip(
                                        ui.button(label),
                                        "Set Window Opacity",
                                        "Tip: Hold Ctrl and scroll mouse wheel to fine-tune opacity.",
                                    )
                                    .clicked()
                                    {
                                        guard.opacity = val;
                                        ui.close_menu();
                                    }
                                }
                            });
                            with_usage_tip(
                                opacity.response,
                                "Adjust the transparency of the pinned image",
                                "Open the menu and choose an opacity level.",
                            );
                            ui.separator();
                            if with_usage_tip(
                                ui.button("Close Pin (Esc)"),
                                "Close Pinned Window",
                                "Dismiss this floating reference screenshot.",
                            )
                            .clicked()
                            {
                                guard.closed = true;
                                ctx.send_viewport_cmd(ViewportCommand::Close);
                                ui.close_menu();
                            }
                        });
                    });
            });

            // Process any menu actions queued inside the deferred pin viewport
            let action = entry
                .state
                .lock()
                .ok()
                .and_then(|mut g| g.pending_action.take());
            if let Some(act) = action {
                let img_opt = entry.state.lock().ok().map(|g| g.image.clone());
                if let Some(img) = img_opt {
                    match act {
                        PinnedAction::Copy => {
                            if copy_image_to_clipboard(&img).is_ok() {
                                events.push(PinnedManagerEvent::Status(
                                    "Copied pinned image to clipboard".to_string(),
                                ));
                            }
                        }
                        PinnedAction::SaveAs => {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("PNG Image", &["png"])
                                .add_filter("JPEG Image", &["jpg", "jpeg"])
                                .save_file()
                            {
                                let fmt = if path
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .is_some_and(|e| {
                                        e.eq_ignore_ascii_case("jpg")
                                            || e.eq_ignore_ascii_case("jpeg")
                                    }) {
                                    ImageFormatSetting::Jpeg { quality: 92 }
                                } else {
                                    ImageFormatSetting::Png
                                };
                                if save_image_to_file(&img, &path, fmt).is_ok() {
                                    events.push(PinnedManagerEvent::Status(format!(
                                        "Saved pinned image to {}",
                                        path.display()
                                    )));
                                }
                            }
                        }
                        PinnedAction::OpenInEditor => {
                            events.push(PinnedManagerEvent::OpenInEditor(img));
                        }
                    }
                }
            }
        }

        self.entries
            .retain(|e| !e.state.lock().map(|g| g.closed).unwrap_or(true));
        events
    }
}

fn compute_initial_zoom(w: u32, h: u32) -> f32 {
    let wf = w.max(1) as f32;
    let hf = h.max(1) as f32;
    (900.0 / wf).min(680.0 / hf).min(1.0).max(0.25)
}
