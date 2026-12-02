use crate::history::HistoryEntry;
use crate::ui::theme::{with_usage_tip, AppPalette};
use egui::{
    Align2, Area, Color32, ColorImage, CornerRadius, Order, Pos2, Rect, RichText, Stroke,
    StrokeKind, TextureHandle, TextureOptions, UiBuilder, Vec2,
};
use image::RgbaImage;
use std::time::{Duration, Instant};

/// User action clicked inside the floating bottom-right capture preview toast.
#[derive(Debug, Clone)]
pub enum CaptureToastEvent {
    CopyImage(RgbaImage),
    OpenInEditor(HistoryEntry),
    PinImage(RgbaImage, String),
    RevealInExplorer(HistoryEntry),
}

struct ActiveToast {
    entry: HistoryEntry,
    full_image: RgbaImage,
    thumbnail: RgbaImage,
    texture: Option<TextureHandle>,
    shown_at: Instant,
    hovered: bool,
    seq: u64,
}

/// Renders a ShareX-style floating corner toast safely in-app without secondary OpenGL viewports.
pub struct CaptureToastManager {
    active: Option<ActiveToast>,
    seq: u64,
}

impl Default for CaptureToastManager {
    fn default() -> Self {
        Self::new()
    }
}

impl CaptureToastManager {
    /// Creates an idle `CaptureToastManager`.
    pub fn new() -> Self {
        Self { active: None, seq: 1 }
    }

    /// Shows a 5-second toast preview for a newly captured image.
    pub fn show_capture(&mut self, entry: HistoryEntry, image: &RgbaImage) {
        self.seq += 1;
        let thumb = image::imageops::thumbnail(image, 112, 82);
        log::info!(
            "CaptureToast queued (#{}): {} ({}x{})",
            self.seq,
            entry.file_name,
            image.width(),
            image.height()
        );
        self.active = Some(ActiveToast {
            entry,
            full_image: image.clone(),
            thumbnail: thumb,
            texture: None,
            shown_at: Instant::now(),
            hovered: false,
            seq: self.seq,
        });
    }

    /// Returns true while a capture toast is currently visible.
    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    /// Renders the floating corner toast if active and returns any triggered quick action.
    pub fn render(&mut self, ctx: &egui::Context, palette: &AppPalette) -> Option<CaptureToastEvent> {
        let toast = self.active.as_mut()?;
        if toast.hovered {
            toast.shown_at = Instant::now() - Duration::from_secs(2);
        }
        if toast.shown_at.elapsed() >= Duration::from_secs(5) {
            self.active = None;
            return None;
        }

        if toast.texture.is_none() {
            let cimg = ColorImage::from_rgba_unmultiplied(
                [toast.thumbnail.width() as usize, toast.thumbnail.height() as usize],
                toast.thumbnail.as_raw(),
            );
            toast.texture = Some(ctx.load_texture(
                format!("capture_toast_thumb_{}", toast.seq),
                cimg,
                TextureOptions::LINEAR,
            ));
        }

        ctx.request_repaint_after(Duration::from_millis(120));

        let mut pending_event: Option<CaptureToastEvent> = None;
        let mut dismissed = false;
        let entry = toast.entry.clone();
        let full_img = toast.full_image.clone();
        let tex_id = toast.texture.as_ref().map(|t| t.id());
        let mut is_hovered = false;

        let area_resp = Area::new(egui::Id::new("rustyshare_capture_toast_area"))
            .order(Order::Foreground)
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-16.0, -16.0))
            .show(ctx, |ui| {
                let frame = egui::Frame::new()
                    .fill(palette.toolbar_bg)
                    .stroke(Stroke::new(1.5_f32, palette.accent))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(10));
                frame.show(ui, |ui| {
                    ui.set_width(334.0);
                    ui.set_height(94.0);
                    ui.horizontal(|ui| {
                        let (t_rect, t_resp) =
                            ui.allocate_exact_size(Vec2::new(104.0, 88.0), egui::Sense::click());
                        ui.painter()
                            .rect_filled(t_rect, CornerRadius::same(4), palette.card_bg);
                        if let Some(id) = tex_id {
                            ui.painter().image(
                                id,
                                t_rect,
                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        }
                        ui.painter().rect_stroke(
                            t_rect,
                            CornerRadius::same(4),
                            Stroke::new(1.0_f32, palette.card_border),
                            StrokeKind::Inside,
                        );
                        if with_usage_tip(
                            t_resp,
                            "Captured Image Preview",
                            "Hover keeps this toast open. Click to open in Image Editor.",
                        )
                        .clicked()
                        {
                            pending_event = Some(CaptureToastEvent::OpenInEditor(entry.clone()));
                            dismissed = true;
                        }

                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Captured")
                                        .size(12.5)
                                        .strong()
                                        .color(palette.text_primary),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if with_usage_tip(
                                            ui.small_button("×"),
                                            "Dismiss Notification",
                                            "Hide this capture preview popup.",
                                        )
                                        .clicked()
                                        {
                                            dismissed = true;
                                        }
                                    },
                                );
                            });
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "{} ({}×{})",
                                        entry.file_name, entry.width, entry.height
                                    ))
                                    .size(11.0)
                                    .color(palette.text_secondary),
                                )
                                .truncate(),
                            );
                            ui.add_space(6.0);
                            let btn_area = ui.available_rect_before_wrap();
                            ui.allocate_new_ui(UiBuilder::new().max_rect(btn_area), |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    if with_usage_tip(
                                        ui.small_button("Edit"),
                                        "Open in Image Editor",
                                        "Annotate, blur, crop, or highlight this capture.",
                                    )
                                    .clicked()
                                    {
                                        pending_event =
                                            Some(CaptureToastEvent::OpenInEditor(entry.clone()));
                                        dismissed = true;
                                    }
                                    if with_usage_tip(
                                        ui.small_button("Pin"),
                                        "Pin to Screen",
                                        "Keep this capture floating above all windows.",
                                    )
                                    .clicked()
                                    {
                                        pending_event = Some(CaptureToastEvent::PinImage(
                                            full_img.clone(),
                                            entry.file_name.clone(),
                                        ));
                                        dismissed = true;
                                    }
                                    if with_usage_tip(
                                        ui.small_button("Folder"),
                                        "Show in File Explorer",
                                        "Open the folder containing this saved capture.",
                                    )
                                    .clicked()
                                    {
                                        pending_event =
                                            Some(CaptureToastEvent::RevealInExplorer(entry.clone()));
                                        dismissed = true;
                                    }
                                    if with_usage_tip(
                                        ui.small_button("Copy"),
                                        "Copy Image to Clipboard",
                                        "Re-copy this capture image for pasting anywhere.",
                                    )
                                    .clicked()
                                    {
                                        pending_event =
                                            Some(CaptureToastEvent::CopyImage(full_img.clone()));
                                        dismissed = true;
                                    }
                                });
                            });
                        });
                    });
                });
            });

        if area_resp.response.hovered() {
            is_hovered = true;
        }
        if let Some(t) = self.active.as_mut() {
            t.hovered = is_hovered;
        }
        if dismissed {
            self.active = None;
        }
        pending_event
    }
}