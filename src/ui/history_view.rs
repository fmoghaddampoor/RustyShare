use crate::config::ThemeMode;
use crate::history::{HistoryEntry, HistoryStore, MediaFilter, MediaKind};
use crate::ui::theme::AppPalette;
use egui::{
    Color32, ColorImage, CornerRadius, Margin, RichText, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Ui, Vec2,
};
use crossbeam_channel::{Receiver, Sender};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::thread;

/// Maximum number of thumbnails decoded concurrently on background threads.
const MAX_THUMBNAIL_WORKERS: usize = 4;

/// Decoded thumbnail result sent from a background worker: `(entry id, decoded image)`.
type ThumbnailMessage = (String, Option<ColorImage>);

/// Events raised by user interactions on the ShareX-style History thumbnail grid.
#[derive(Debug, Clone)]
pub enum HistoryGridEvent {
    OpenViewer(String),
    OpenEditor(String),
    OcrItem(String),
    CopyImage(String),
    CopyPath(String),
    RevealInExplorer(String),
    DeleteItem { id: String, delete_file: bool },
}

/// Sort order for the History thumbnail grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistorySortOrder {
    Newest,
    Oldest,
    Largest,
}

/// Caches thumbnail GPU textures and renders the ShareX 22.4-style card grid.
pub struct HistoryGridState {
    pub search_query: String,
    pub active_filter: MediaFilter,
    pub sort_order: HistorySortOrder,
    textures: HashMap<String, Option<TextureHandle>>,
    pending_thumbnails: HashSet<String>,
    thumbnail_tx: Sender<ThumbnailMessage>,
    thumbnail_rx: Receiver<ThumbnailMessage>,
}

impl Default for HistoryGridState {
    fn default() -> Self {
        Self::new()
    }
}

impl HistoryGridState {
    /// Creates an empty `HistoryGridState`.
    pub fn new() -> Self {
        let (thumbnail_tx, thumbnail_rx) = crossbeam_channel::unbounded::<ThumbnailMessage>();
        Self {
            search_query: String::new(),
            active_filter: MediaFilter::All,
            sort_order: HistorySortOrder::Newest,
            textures: HashMap::new(),
            pending_thumbnails: HashSet::new(),
            thumbnail_tx,
            thumbnail_rx,
        }
    }

    /// Invalidates cached thumbnail for `id` (e.g. after editing an image).
    pub fn invalidate_texture(&mut self, id: &str) {
        self.textures.remove(id);
    }

    /// Renders the filter bar and responsive visual thumbnail grid.
    pub fn render(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        palette: &AppPalette,
        history: &HistoryStore,
    ) -> Option<HistoryGridEvent> {
        let mut event: Option<HistoryGridEvent> = None;

        self.poll_thumbnails(ctx);
        if !self.pending_thumbnails.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }

        // Filter & search bar
        ui.horizontal(|ui| {
            filter_chip(ui, palette, &mut self.active_filter, MediaFilter::All, "All");
            filter_chip(ui, palette, &mut self.active_filter, MediaFilter::Images, "Images");
            filter_chip(ui, palette, &mut self.active_filter, MediaFilter::Gifs, "GIFs");
            filter_chip(ui, palette, &mut self.active_filter, MediaFilter::Videos, "Videos");
            ui.add_space(12.0);
            ui.label(RichText::new("Search:").color(palette.text_secondary));
            ui.add(
                egui::TextEdit::singleline(&mut self.search_query)
                    .hint_text("Filter by filename...")
                    .desired_width(220.0),
            );
            if !self.search_query.is_empty() && ui.button("Clear").clicked() {
                self.search_query.clear();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let sort_label = match self.sort_order {
                    HistorySortOrder::Newest => "Newest first",
                    HistorySortOrder::Oldest => "Oldest first",
                    HistorySortOrder::Largest => "Largest file",
                };
                egui::ComboBox::from_id_salt("history_sort_combo")
                    .selected_text(sort_label)
                    .width(120.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.sort_order,
                            HistorySortOrder::Newest,
                            "Newest first",
                        );
                        ui.selectable_value(
                            &mut self.sort_order,
                            HistorySortOrder::Oldest,
                            "Oldest first",
                        );
                        ui.selectable_value(
                            &mut self.sort_order,
                            HistorySortOrder::Largest,
                            "Largest file",
                        );
                    });
                ui.label(RichText::new("Sort:").color(palette.text_secondary));
            });
        });
        ui.add_space(8.0);

        let mut filtered: Vec<HistoryEntry> = history
            .filter(self.active_filter, &self.search_query)
            .into_iter()
            .cloned()
            .collect();
        match self.sort_order {
            HistorySortOrder::Newest => {}
            HistorySortOrder::Oldest => filtered.reverse(),
            HistorySortOrder::Largest => {
                filtered.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));
            }
        }

        if filtered.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(40.0);
                    ui.label(
                        RichText::new("No captures yet")
                            .size(18.0)
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Use the left sidebar or global hotkeys (Ctrl+Shift+S / R / G) to capture screenshots, videos, or GIFs.")
                            .color(palette.text_secondary),
                    );
                });
            });
            return None;
        }

        let avail_w = ui.available_width().max(260.0);
        let spacing = 10.0;
        let card_min_w = 260.0;
        let cols = ((avail_w + spacing) / (card_min_w + spacing)).floor().max(1.0) as usize;
        let card_w = ((avail_w - spacing * (cols as f32 - 1.0)) / cols as f32)
            .floor()
            .min(340.0);
        let thumb_h = (card_w * 0.62).clamp(150.0, 210.0);

        let show_type_badge = self.active_filter == MediaFilter::All;

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for row in filtered.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(spacing, spacing);
                        for entry in row {
                            let (tex, is_loading) = self.ensure_thumbnail_texture(ctx, entry);
                            if let Some(ev) = render_card(
                                ui,
                                palette,
                                entry,
                                tex.as_ref(),
                                is_loading,
                                card_w,
                                thumb_h,
                                show_type_badge,
                            ) {
                                event = Some(ev);
                            }
                        }
                    });
                    ui.add_space(spacing);
                }
            });

        event
    }

    /// Returns `(texture, is_loading)`; decoding runs on background threads so the UI never stutters.
    fn ensure_thumbnail_texture(
        &mut self,
        ctx: &egui::Context,
        entry: &HistoryEntry,
    ) -> (Option<TextureHandle>, bool) {
        if let Some(cached) = self.textures.get(&entry.id) {
            return (cached.clone(), false);
        }
        if self.pending_thumbnails.contains(&entry.id) {
            return (None, true);
        }
        let thumb_source = entry
            .thumbnail_path
            .as_ref()
            .filter(|p| p.exists())
            .or_else(|| {
                if entry.media_kind != MediaKind::Video && entry.file_path.exists() {
                    Some(&entry.file_path)
                } else {
                    None
                }
            })
            .cloned();

        let Some(source_path) = thumb_source else {
            self.textures.insert(entry.id.clone(), None);
            return (None, false);
        };
        if self.pending_thumbnails.len() >= MAX_THUMBNAIL_WORKERS {
            return (None, true);
        }

        self.pending_thumbnails.insert(entry.id.clone());
        let entry_id = entry.id.clone();
        let sender = self.thumbnail_tx.clone();
        let repaint_ctx = ctx.clone();
        thread::spawn(move || {
            let decoded = decode_thumbnail_image(&source_path);
            let _ = sender.send((entry_id, decoded));
            repaint_ctx.request_repaint();
        });
        (None, true)
    }

    /// Uploads finished background thumbnails to GPU textures.
    fn poll_thumbnails(&mut self, ctx: &egui::Context) {
        while let Ok((id, decoded)) = self.thumbnail_rx.try_recv() {
            self.pending_thumbnails.remove(&id);
            let texture = decoded
                .map(|color_img| ctx.load_texture(format!("thumb_{id}"), color_img, TextureOptions::LINEAR));
            self.textures.insert(id, texture);
        }
    }
}

fn decode_thumbnail_image(path: &Path) -> Option<ColorImage> {
    let img = image::open(path).ok()?.thumbnail(480, 300).to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

fn filter_chip(
    ui: &mut Ui,
    palette: &AppPalette,
    current: &mut MediaFilter,
    target: MediaFilter,
    label: &str,
) {
    let active = *current == target;
    let fill = if active {
        palette.accent
    } else {
        palette.card_bg
    };
    let fg = if active {
        Color32::WHITE
    } else {
        palette.text_primary
    };
    let btn = egui::Button::new(RichText::new(label).color(fg).size(12.5))
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, if active { palette.accent } else { palette.card_border }))
        .corner_radius(CornerRadius::same(12));
    if ui.add(btn).clicked() {
        *current = target;
    }
}

fn render_card(
    ui: &mut Ui,
    palette: &AppPalette,
    entry: &HistoryEntry,
    texture: Option<&TextureHandle>,
    is_loading: bool,
    card_w: f32,
    thumb_h: f32,
    show_type_badge: bool,
) -> Option<HistoryGridEvent> {
    let mut event: Option<HistoryGridEvent> = None;

    let frame = egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(Stroke::new(1.0_f32, palette.card_border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(0));

    let resp = frame.show(ui, |ui| {
        ui.vertical(|ui| {
            ui.set_width(card_w);
            ui.spacing_mut().item_spacing = Vec2::ZERO;

            // Compact header bar with filename
            egui::Frame::new()
                .fill(palette.card_header_bg)
                .inner_margin(Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    ui.set_width(card_w - 16.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(truncate_name(&entry.file_name, 30))
                                .size(12.0)
                                .strong()
                                .color(palette.text_primary),
                        );
                    });
                });

            // Thumbnail preview area
            let (thumb_rect, thumb_resp) =
                ui.allocate_exact_size(Vec2::new(card_w, thumb_h), egui::Sense::click());
            let is_hovered = ui.rect_contains_pointer(thumb_rect);
            let backdrop = if palette.mode == ThemeMode::Dark {
                Color32::from_rgb(16, 18, 24)
            } else {
                Color32::from_rgb(236, 240, 246)
            };

            {
                let painter = ui.painter_at(thumb_rect);
                painter.rect_filled(thumb_rect, CornerRadius::ZERO, backdrop);

                if let Some(tex) = texture {
                    let tex_size = tex.size_vec2();
                    let scale = (thumb_rect.width() / tex_size.x.max(1.0))
                        .min(thumb_rect.height() / tex_size.y.max(1.0));
                    let draw_size = tex_size * scale;
                    let draw_rect = egui::Rect::from_center_size(thumb_rect.center(), draw_size);
                    painter.image(
                        tex.id(),
                        draw_rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else if !is_loading {
                    painter.text(
                        thumb_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        entry.media_kind.label(),
                        egui::FontId::proportional(16.0),
                        palette.text_secondary,
                    );
                }

                // Media type badge and duration badge at bottom-right (hidden while hovering)
                if !is_hovered {
                    let mut right_edge = thumb_rect.max.x - 6.0;
                    if show_type_badge {
                        let type_w = 50.0;
                        let badge_color = match entry.media_kind {
                            MediaKind::Image => palette.accent,
                            MediaKind::Gif => palette.warning,
                            MediaKind::Video => palette.danger,
                        };
                        let badge_rect = egui::Rect::from_min_size(
                            egui::pos2(right_edge - type_w, thumb_rect.max.y - 24.0),
                            Vec2::new(type_w, 18.0),
                        );
                        painter.rect_filled(badge_rect, CornerRadius::same(4), badge_color);
                        painter.text(
                            badge_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            entry.media_kind.label(),
                            egui::FontId::proportional(10.5),
                            Color32::WHITE,
                        );
                        right_edge = badge_rect.min.x - 4.0;
                    }

                    if let Some(dur) = entry.formatted_duration() {
                        let dur_rect = egui::Rect::from_min_size(
                            egui::pos2(right_edge - 44.0, thumb_rect.max.y - 24.0),
                            Vec2::new(44.0, 18.0),
                        );
                        painter.rect_filled(
                            dur_rect,
                            CornerRadius::same(4),
                            Color32::from_rgba_unmultiplied(0, 0, 0, 185),
                        );
                        painter.text(
                            dur_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            dur,
                            egui::FontId::proportional(10.5),
                            Color32::WHITE,
                        );
                    }
                }
            }

            if texture.is_none() && is_loading {
                let spinner_rect = egui::Rect::from_center_size(thumb_rect.center(), Vec2::splat(28.0));
                ui.put(
                    spinner_rect,
                    egui::Spinner::new().size(28.0).color(palette.accent),
                );
            }

            // Hover-only translucent bottom overlay bar with metadata + quick action buttons
            let bar_h = 34.0;
            let overlay_rect = egui::Rect::from_min_max(
                egui::pos2(thumb_rect.min.x, thumb_rect.max.y - bar_h),
                thumb_rect.max,
            );
            let pointer_in_overlay = is_hovered && ui.rect_contains_pointer(overlay_rect);

            if is_hovered {
                let painter = ui.painter_at(thumb_rect);
                painter.rect_filled(
                    overlay_rect,
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(15, 18, 26, 224),
                );
                painter.line_segment(
                    [overlay_rect.left_top(), overlay_rect.right_top()],
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 36)),
                );

                ui.allocate_new_ui(
                    egui::UiBuilder::new().max_rect(overlay_rect.shrink2(Vec2::new(7.0, 4.0))),
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.label(
                                RichText::new(format!(
                                    "{}×{} · {}",
                                    entry.width,
                                    entry.height,
                                    entry.formatted_size()
                                ))
                                .size(10.5)
                                .color(Color32::from_rgb(220, 226, 236)),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let glass_btn = |label: &str| {
                                    egui::Button::new(
                                        RichText::new(label).size(11.0).color(Color32::WHITE),
                                    )
                                    .fill(Color32::from_rgba_unmultiplied(38, 44, 58, 240))
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        Color32::from_rgba_unmultiplied(255, 255, 255, 65),
                                    ))
                                    .corner_radius(CornerRadius::same(4))
                                    .min_size(Vec2::new(0.0, 22.0))
                                };

                                if ui.add(glass_btn("Del")).on_hover_text("Delete").clicked() {
                                    event = Some(HistoryGridEvent::DeleteItem {
                                        id: entry.id.clone(),
                                        delete_file: true,
                                    });
                                }
                                if entry.media_kind == MediaKind::Image
                                    && ui
                                        .add(glass_btn("OCR"))
                                        .on_hover_text("Extract text via OCR")
                                        .clicked()
                                {
                                    event = Some(HistoryGridEvent::OcrItem(entry.id.clone()));
                                }
                                if entry.media_kind == MediaKind::Image
                                    && ui
                                        .add(glass_btn("Copy"))
                                        .on_hover_text("Copy image to clipboard")
                                        .clicked()
                                {
                                    event = Some(HistoryGridEvent::CopyImage(entry.id.clone()));
                                }
                                if entry.media_kind == MediaKind::Image
                                    && ui
                                        .add(glass_btn("Edit"))
                                        .on_hover_text("Open in Image Editor")
                                        .clicked()
                                {
                                    event = Some(HistoryGridEvent::OpenEditor(entry.id.clone()));
                                }
                                let view_label = if entry.media_kind == MediaKind::Image {
                                    "View"
                                } else {
                                    "Play"
                                };
                                if ui.add(glass_btn(view_label)).clicked() {
                                    event = Some(HistoryGridEvent::OpenViewer(entry.id.clone()));
                                }
                            });
                        });
                    },
                );
            }

            if (thumb_resp.clicked() || thumb_resp.double_clicked()) && !pointer_in_overlay {
                event = Some(HistoryGridEvent::OpenViewer(entry.id.clone()));
            }

            thumb_resp.context_menu(|ui| {
                ui.set_min_width(190.0);
                if ui.button("View / Replay").clicked() {
                    event = Some(HistoryGridEvent::OpenViewer(entry.id.clone()));
                    ui.close_menu();
                }
                if entry.media_kind == MediaKind::Image && ui.button("Edit Image").clicked() {
                    event = Some(HistoryGridEvent::OpenEditor(entry.id.clone()));
                    ui.close_menu();
                }
                if entry.media_kind == MediaKind::Image && ui.button("OCR Text").clicked() {
                    event = Some(HistoryGridEvent::OcrItem(entry.id.clone()));
                    ui.close_menu();
                }
                if entry.media_kind == MediaKind::Image && ui.button("Copy Image").clicked() {
                    event = Some(HistoryGridEvent::CopyImage(entry.id.clone()));
                    ui.close_menu();
                }
                if ui.button("Copy File Path").clicked() {
                    event = Some(HistoryGridEvent::CopyPath(entry.id.clone()));
                    ui.close_menu();
                }
                if ui.button("Open Containing Folder").clicked() {
                    event = Some(HistoryGridEvent::RevealInExplorer(entry.id.clone()));
                    ui.close_menu();
                }
                ui.separator();
                if ui
                    .button(RichText::new("Delete (Remove + Delete File)").color(palette.danger))
                    .clicked()
                {
                    event = Some(HistoryGridEvent::DeleteItem {
                        id: entry.id.clone(),
                        delete_file: true,
                    });
                    ui.close_menu();
                }
            });
        });
    });

    if ui.rect_contains_pointer(resp.response.rect) {
        ui.painter().rect_stroke(
            resp.response.rect,
            CornerRadius::same(8),
            Stroke::new(1.5_f32, palette.accent),
            StrokeKind::Inside,
        );
    }

    event
}

fn truncate_name(name: &str, max_chars: usize) -> String {
    let count = name.chars().count();
    if count <= max_chars {
        name.to_string()
    } else {
        let mut s: String = name.chars().take(max_chars.saturating_sub(3)).collect();
        s.push_str("...");
        s
    }
}