use crate::history::HistoryEntry;
use crate::ui::theme::{with_usage_tip, AppPalette};
use egui::{
    Align2, Area, Color32, ColorImage, CornerRadius, Order, Pos2, Rect, RichText, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, UiBuilder, Vec2,
};
use image::RgbaImage;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Logical width of the standalone bottom-right screenshot notification window.
pub const NOTIFICATION_WINDOW_WIDTH: f32 = 476.0;

/// Logical height of the standalone bottom-right screenshot notification window.
pub const NOTIFICATION_WINDOW_HEIGHT: f32 = 136.0;

const TOAST_LIFETIME_SECS: f32 = 5.0;
const CLOSE_BUTTON_SIZE: Vec2 = Vec2::new(32.0, 24.0);

/// User action clicked inside the floating bottom-right capture preview notification.
#[derive(Debug, Clone)]
pub enum CaptureToastEvent {
    OpenApp(HistoryEntry),
    CopyImage(RgbaImage),
    CopyFile(PathBuf),
    CopyPath(PathBuf),
    OpenInEditor(HistoryEntry),
    PinImage(RgbaImage, String),
    RevealInExplorer(HistoryEntry),
}

struct ActiveToast {
    entry: HistoryEntry,
    saved_path: Option<PathBuf>,
    full_image: Arc<RgbaImage>,
    thumbnail: RgbaImage,
    texture: Option<TextureHandle>,
    shown_at: Instant,
    hovered: bool,
    seq: u64,
}

/// Renders a ShareX-style screenshot preview notification safely without secondary OpenGL viewports.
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

    /// Queues a 5-second screenshot notification preview for a newly captured image.
    pub fn show_capture(&mut self, entry: HistoryEntry, image: &RgbaImage) {
        self.seq += 1;
        let thumb = image::imageops::thumbnail(image, 240, 180);
        let saved_path = std::path::absolute(&entry.file_path)
            .ok()
            .filter(|path| path.is_file());
        log::info!(
            "CaptureToast queued (#{}): {} ({}x{})",
            self.seq,
            entry.file_name,
            image.width(),
            image.height()
        );
        self.active = Some(ActiveToast {
            entry,
            saved_path,
            full_image: Arc::new(image.clone()),
            thumbnail: thumb,
            texture: None,
            shown_at: Instant::now(),
            hovered: false,
            seq: self.seq,
        });
    }

    /// Dismisses any currently visible capture notification immediately.
    pub fn dismiss(&mut self) {
        self.active = None;
    }

    /// Returns true while a capture notification is currently active.
    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    /// Renders the notification as an in-app bottom-right corner overlay inside the main dashboard.
    pub fn render(&mut self, ctx: &egui::Context, palette: &AppPalette) -> Option<CaptureToastEvent> {
        let prepared = self.prepare_frame(ctx)?;
        let mut pending_event: Option<CaptureToastEvent> = None;
        let mut dismissed = false;
        let mut card_rect = Rect::NOTHING;

        let area_resp = Area::new(egui::Id::new("rustyshare_capture_toast_area"))
            .order(Order::Foreground)
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-16.0, -16.0))
            .show(ctx, |ui| {
                card_rect = render_toast_card(
                    ui,
                    palette,
                    &prepared,
                    false,
                    &mut pending_event,
                    &mut dismissed,
                );
            });

        let hovered = area_resp.response.hovered()
            || ctx.pointer_hover_pos().is_some_and(|p| card_rect.contains(p));
        self.finalize_frame(hovered, dismissed);
        pending_event
    }

    /// Renders the notification filling the standalone floating bottom-right notification window.
    pub fn render_window(
        &mut self,
        ctx: &egui::Context,
        palette: &AppPalette,
    ) -> Option<CaptureToastEvent> {
        let prepared = self.prepare_frame(ctx)?;
        let mut pending_event: Option<CaptureToastEvent> = None;
        let mut dismissed = false;
        let mut card_rect = Rect::NOTHING;

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                card_rect = render_toast_card(
                    ui,
                    palette,
                    &prepared,
                    true,
                    &mut pending_event,
                    &mut dismissed,
                );
            });

        let hovered = ctx.pointer_hover_pos().is_some_and(|p| card_rect.contains(p));
        self.finalize_frame(hovered, dismissed);
        pending_event
    }

    fn prepare_frame(&mut self, ctx: &egui::Context) -> Option<PreparedToast> {
        let toast = self.active.as_mut()?;
        if toast.hovered {
            toast.shown_at = Instant::now() - Duration::from_secs(1);
        }
        let elapsed = toast.shown_at.elapsed().as_secs_f32();
        if elapsed >= TOAST_LIFETIME_SECS {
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

        ctx.request_repaint_after(Duration::from_millis(80));

        Some(PreparedToast {
            entry: toast.entry.clone(),
            saved_path: toast.saved_path.clone(),
            full_image: Arc::clone(&toast.full_image),
            tex_id: toast.texture.as_ref().map(|t| t.id()),
            thumb_w: toast.thumbnail.width().max(1) as f32,
            thumb_h: toast.thumbnail.height().max(1) as f32,
            remaining_frac: (1.0 - elapsed / TOAST_LIFETIME_SECS).clamp(0.0, 1.0),
        })
    }

    fn finalize_frame(&mut self, hovered: bool, dismissed: bool) {
        if let Some(toast) = self.active.as_mut() {
            toast.hovered = hovered;
        }
        if dismissed {
            self.active = None;
        }
    }
}

struct PreparedToast {
    entry: HistoryEntry,
    saved_path: Option<PathBuf>,
    full_image: Arc<RgbaImage>,
    tex_id: Option<egui::TextureId>,
    thumb_w: f32,
    thumb_h: f32,
    remaining_frac: f32,
}

fn render_toast_card(
    ui: &mut Ui,
    palette: &AppPalette,
    prepared: &PreparedToast,
    standalone: bool,
    pending_event: &mut Option<CaptureToastEvent>,
    dismissed: &mut bool,
) -> Rect {
    let corner = if standalone { 6 } else { 8 };
    let frame = egui::Frame::new()
        .fill(palette.toolbar_bg)
        .stroke(Stroke::new(1.5_f32, palette.accent))
        .corner_radius(CornerRadius::same(corner))
        .inner_margin(egui::Margin::same(10));
    let max_content_width = NOTIFICATION_WINDOW_WIDTH - frame.total_margin().sum().x;

    let resp = frame.show(ui, |ui| {
        ui.set_width(ui.available_width().min(max_content_width));
        if standalone {
            ui.set_min_height(ui.available_height());
        }
        // Extend into the frame padding while leaving room for the close button's glow.
        let close_rect = Rect::from_min_size(
            ui.max_rect().right_top() + Vec2::new(3.0 - CLOSE_BUTTON_SIZE.x, -3.0),
            CLOSE_BUTTON_SIZE,
        );

        let thumb_size = if standalone {
            Vec2::new(132.0, 80.0)
        } else {
            Vec2::new(112.0, 76.0)
        };

        ui.horizontal_top(|ui| {
            let (t_rect, t_resp) = ui.allocate_exact_size(thumb_size, egui::Sense::click());
            ui.painter()
                .rect_filled(t_rect, CornerRadius::same(4), palette.card_bg);
            if let Some(id) = prepared.tex_id {
                let img_rect = fit_rect_preserving_aspect(
                    t_rect.shrink(2.0),
                    prepared.thumb_w,
                    prepared.thumb_h,
                );
                ui.painter().image(
                    id,
                    img_rect,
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
                "Captured Screenshot Preview",
                "Click to open RustyShare. Hover keeps this notification visible.",
            )
            .clicked()
            {
                *pending_event = Some(CaptureToastEvent::OpenApp(prepared.entry.clone()));
                *dismissed = true;
            }

            ui.add_space(8.0);
            ui.vertical(|ui| {
                let title_width = (close_rect.left() - ui.cursor().left() - ui.spacing().item_spacing.x)
                    .max(0.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(title_width, CLOSE_BUTTON_SIZE.y),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        let title = egui::Label::new(
                            RichText::new("Screenshot Captured")
                                .size(13.0)
                                .strong()
                                .color(palette.text_primary),
                        )
                        .truncate()
                        .sense(egui::Sense::click());
                        if ui.add(title).clicked() {
                            *pending_event = Some(CaptureToastEvent::OpenApp(prepared.entry.clone()));
                            *dismissed = true;
                        }
                    },
                );

                let meta_text = format!(
                    "{} ({}×{})",
                    prepared.entry.file_name, prepared.entry.width, prepared.entry.height
                );
                let meta_resp = ui.add(
                    egui::Label::new(
                        RichText::new(meta_text)
                            .size(11.0)
                            .color(palette.text_secondary),
                    )
                    .truncate()
                    .sense(egui::Sense::click()),
                );
                if meta_resp.clicked() {
                    *pending_event = Some(CaptureToastEvent::OpenApp(prepared.entry.clone()));
                    *dismissed = true;
                }

                ui.add_space(2.0);
                let hint_resp = ui.add(
                    egui::Label::new(
                        RichText::new("Click to open RustyShare")
                            .size(11.0)
                            .color(palette.accent),
                    )
                    .sense(egui::Sense::click()),
                );
                if hint_resp.clicked() {
                    *pending_event = Some(CaptureToastEvent::OpenApp(prepared.entry.clone()));
                    *dismissed = true;
                }
            });
        });

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if with_usage_tip(
                toast_button(ui, "Edit", palette.accent, false),
                "Open in Image Editor",
                "Annotate, blur, crop, or highlight this screenshot.",
            )
            .clicked()
            {
                *pending_event = Some(CaptureToastEvent::OpenInEditor(prepared.entry.clone()));
                *dismissed = true;
            }
            if with_usage_tip(
                toast_button(ui, "Copy Image", palette.accent, false),
                "Copy Image to Clipboard",
                "Re-copy this screenshot image for pasting anywhere.",
            )
            .clicked()
            {
                *pending_event = Some(CaptureToastEvent::CopyImage((*prepared.full_image).clone()));
                *dismissed = true;
            }
            if let Some(path) = &prepared.saved_path {
                if with_usage_tip(
                    toast_button(ui, "Copy File", palette.accent, false),
                    "Copy File to Clipboard",
                    "Copy this saved screenshot file for pasting into Explorer, Teams, or Slack.",
                )
                .clicked()
                {
                    *pending_event = Some(CaptureToastEvent::CopyFile(path.clone()));
                    *dismissed = true;
                }
                if with_usage_tip(
                    toast_button(ui, "Copy Path", palette.accent, false),
                    "Copy File Path",
                    "Copy the full path of this saved screenshot as text.",
                )
                .clicked()
                {
                    *pending_event = Some(CaptureToastEvent::CopyPath(path.clone()));
                    *dismissed = true;
                }
            }
            if with_usage_tip(
                toast_button(ui, "Folder", palette.accent, false),
                "Show in File Explorer",
                "Open the folder containing this saved capture.",
            )
            .clicked()
            {
                *pending_event = Some(CaptureToastEvent::RevealInExplorer(prepared.entry.clone()));
                *dismissed = true;
            }
            if with_usage_tip(
                toast_button(ui, "Pin", palette.accent, false),
                "Pin to Screen",
                "Keep this screenshot floating above all windows.",
            )
            .clicked()
            {
                *pending_event = Some(CaptureToastEvent::PinImage(
                    (*prepared.full_image).clone(),
                    prepared.entry.file_name.clone(),
                ));
                *dismissed = true;
            }
        });

        let mut close_ui = ui.new_child(UiBuilder::new().id_salt("toast_dismiss").max_rect(close_rect));
        if with_usage_tip(
            toast_button(&mut close_ui, "×", palette.danger, true),
            "Dismiss Notification",
            "Close this capture preview popup.",
        )
        .clicked()
        {
            *dismissed = true;
        }
    });

    // Paint subtle auto-dismiss countdown progress strip along the bottom edge.
    let card_rect = resp.response.rect;
    let bar_inset = 3.0;
    let bar_w = ((card_rect.width() - bar_inset * 2.0) * prepared.remaining_frac).max(0.0);
    if bar_w > 1.0 {
        let bar_rect = Rect::from_min_max(
            Pos2::new(card_rect.min.x + bar_inset, card_rect.max.y - 3.5),
            Pos2::new(card_rect.min.x + bar_inset + bar_w, card_rect.max.y - 1.5),
        );
        ui.painter()
            .rect_filled(bar_rect, CornerRadius::same(1), palette.accent);
    }
    card_rect
}

/// Applies a toast-local hover highlight and paints a halo outside the button's hit area.
fn toast_button(ui: &mut Ui, label: &str, color: Color32, dismiss: bool) -> egui::Response {
    let previous = ui.visuals().widgets.hovered;
    let previous_active = ui.visuals().widgets.active;
    let visuals = ui.visuals_mut();
    visuals.widgets.hovered.weak_bg_fill = color.gamma_multiply(if dismiss { 0.42 } else { 0.26 });
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, color);
    visuals.widgets.hovered.expansion = 0.0;
    visuals.widgets.active.weak_bg_fill = color.gamma_multiply(if dismiss { 0.58 } else { 0.40 });
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, color);
    visuals.widgets.active.expansion = 0.0;

    let mut button = egui::Button::new(label).small();
    if dismiss {
        button = egui::Button::new(RichText::new(label).size(17.0).strong())
            .small()
            .min_size(CLOSE_BUTTON_SIZE);
    }
    let response = ui.add(button).on_hover_cursor(egui::CursorIcon::PointingHand);
    let visuals = ui.visuals_mut();
    visuals.widgets.hovered = previous;
    visuals.widgets.active = previous_active;

    if response.hovered() || response.is_pointer_button_down_on() {
        let spread = if dismiss { 2.0 } else { 1.0 };
        for (offset, opacity) in [(0.0, 0.55), (1.0, 0.26), (2.0, 0.12)] {
            ui.painter().rect_stroke(
                response.rect.expand(offset * spread),
                CornerRadius::same(4 + (offset * spread) as u8),
                Stroke::new(spread, color.gamma_multiply(opacity)),
                StrokeKind::Outside,
            );
        }
    }
    response
}

fn fit_rect_preserving_aspect(container: Rect, img_w: f32, img_h: f32) -> Rect {
    let cw = container.width().max(1.0);
    let ch = container.height().max(1.0);
    let iw = img_w.max(1.0);
    let ih = img_h.max(1.0);
    let scale = (cw / iw).min(ch / ih);
    let w = (iw * scale).max(1.0);
    let h = (ih * scale).max(1.0);
    Rect::from_center_size(container.center(), Vec2::new(w, h))
}