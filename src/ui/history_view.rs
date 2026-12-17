use crate::config::ThemeMode;
use crate::history::{HistoryEntry, HistoryStats, HistoryStore, MediaFilter, MediaKind};
use crate::playback::audio_player::audio_waveform_summary;
use crate::tools::ReverseSearchEngine;
use crate::ui::icons::{icon_square_button, icon_text_chevron_button, SidebarIcon};
use crate::ui::theme::{styled_checkbox, with_usage_tip, AppPalette};
use chrono::{Duration as ChronoDuration, Utc};
use egui::{
    Color32, ColorImage, CornerRadius, Margin, RichText, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Ui, Vec2,
};
use crossbeam_channel::{Receiver, Sender};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

/// Maximum number of thumbnails decoded concurrently on background threads.
const MAX_THUMBNAIL_WORKERS: usize = 4;

/// Maximum number of decoded thumbnail textures/waveforms retained in LRU memory.
const MAX_CACHED_THUMBNAILS: usize = 96;

#[derive(Clone)]
enum Thumbnail<T> {
    Image(T),
    Waveform(Arc<[f32]>),
}

type ThumbnailMessage = (String, Option<Thumbnail<ColorImage>>);

/// Events raised by user interactions on the ShareX-style History thumbnail grid.
#[derive(Debug, Clone)]
pub enum HistoryGridEvent {
    OpenViewer(String),
    OpenEditor(String),
    PinImage(String),
    DecodeQr(String),
    OcrItem(String),
    CopyImage(String),
    CopyFile(String),
    CopyPath(String),
    RevealInExplorer(String),
    ToggleFavorite(String),
    UpdateTags { id: String, tags: Vec<String> },
    DragOutFile(PathBuf),
    UploadEntry(String),
    CopyUploadedUrl(String),
    CopyFormattedUrl { id: String, format: crate::config::UrlCopyFormat },
    OpenUploadedUrl(String),
    DeleteRemoteUrl(String),
    ReverseImageSearch {
        id: String,
        engine: ReverseSearchEngine,
    },
    ExportHistoryCsv,
    ExportHistoryHtml,
    ExportHistoryJson,
    ImportHistoryJson,
    DeleteItem { id: String, delete_file: bool },
    BatchDelete(Vec<String>),
    BatchCombine { ids: Vec<String>, vertical: bool },
}

/// View mode for History browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryViewMode {
    Grid,
    List,
}

/// Date range filter for History browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateRangeFilter {
    AllTime,
    Today,
    Last7Days,
    Last30Days,
}

/// Sort order for the History thumbnail grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistorySortOrder {
    Newest,
    Oldest,
    Largest,
}

/// Caches thumbnail GPU textures and renders the ShareX 22.4-style card grid + list browser.
pub struct HistoryGridState {
    pub search_query: String,
    pub active_filter: MediaFilter,
    pub sort_order: HistorySortOrder,
    pub favorites_only: bool,
    pub date_filter: DateRangeFilter,
    pub view_mode: HistoryViewMode,
    pub selected_ids: HashSet<String>,
    editing_tags_for: Option<(String, String)>,
    thumbnails: HashMap<String, Option<Thumbnail<TextureHandle>>>,
    pending_thumbnails: HashSet<String>,
    thumbnail_tx: Sender<ThumbnailMessage>,
    thumbnail_rx: Receiver<ThumbnailMessage>,
    cached_stats_rev: Option<u64>,
    cached_stats: HistoryStats,
    cached_filter_key:
        Option<(u64, MediaFilter, String, bool, DateRangeFilter, HistorySortOrder)>,
    cached_filter_at: Option<Instant>,
    filtered_indices: Vec<usize>,
    thumb_access_tick: u64,
    thumb_last_used: HashMap<String, u64>,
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
            favorites_only: false,
            date_filter: DateRangeFilter::AllTime,
            view_mode: HistoryViewMode::Grid,
            selected_ids: HashSet::new(),
            editing_tags_for: None,
            thumbnails: HashMap::new(),
            pending_thumbnails: HashSet::new(),
            thumbnail_tx,
            thumbnail_rx,
            cached_stats_rev: None,
            cached_stats: HistoryStats::default(),
            cached_filter_key: None,
            cached_filter_at: None,
            filtered_indices: Vec::new(),
            thumb_access_tick: 0,
            thumb_last_used: HashMap::new(),
        }
    }

    /// Invalidates cached thumbnail for `id` (e.g. after editing an image).
    pub fn invalidate_texture(&mut self, id: &str) {
        self.thumbnails.remove(id);
        self.thumb_last_used.remove(id);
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

        // Filter & search bar (fixed 28px centered row so filter pills, search, combos, and List View align flush)
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), 28.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.spacing_mut().interact_size.y = 26.0;
                filter_chip(
                    ui,
                    palette,
                    &mut self.active_filter,
                    MediaFilter::All,
                    "All",
                    "Show all captures",
                    "Click to display Images, GIFs, Videos, and Audio clips together.",
                );
                filter_chip(
                    ui,
                    palette,
                    &mut self.active_filter,
                    MediaFilter::Images,
                    "Images",
                    "Filter to screenshots",
                    "Click to display only PNG/JPG image captures.",
                );
                filter_chip(
                    ui,
                    palette,
                    &mut self.active_filter,
                    MediaFilter::Gifs,
                    "GIFs",
                    "Filter to animated GIFs",
                    "Click to display only recorded animated GIF captures.",
                );
                filter_chip(
                    ui,
                    palette,
                    &mut self.active_filter,
                    MediaFilter::Videos,
                    "Videos",
                    "Filter to video recordings",
                    "Click to display only MP4/WebM screen recordings.",
                );
                filter_chip(
                    ui,
                    palette,
                    &mut self.active_filter,
                    MediaFilter::Audio,
                    "Audio",
                    "Filter to audio recordings",
                    "Click to display only audio-only WAV/M4A recordings.",
                );
                if with_usage_tip(
                    icon_text_chevron_button(
                        ui,
                        palette,
                        SidebarIcon::StarFilled,
                        "Favorites",
                        None,
                        self.favorites_only,
                        26.0,
                        12,
                    ),
                    "Toggle Favorites filter",
                    "Click to show only items starred as Favorites.",
                )
                .clicked()
                {
                    self.favorites_only = !self.favorites_only;
                }
                ui.add_space(6.0);
                ui.label(RichText::new("Search:").color(palette.text_secondary));
                let search_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.search_query)
                        .hint_text("Filter by filename or tag...")
                        .desired_width(185.0),
                );
                with_usage_tip(
                    search_resp,
                    "Search History by name or tag",
                    "Type any part of a filename or tag (e.g. 'bug' or '2026-11') to filter immediately.",
                );
                if !self.search_query.is_empty()
                    && with_usage_tip(
                        ui.add(egui::Button::new("Clear").min_size(Vec2::new(0.0, 26.0))),
                        "Clear search text",
                        "Click to reset the search filter box.",
                    )
                    .clicked()
                {
                    self.search_query.clear();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().interact_size.y = 26.0;
                    let grid_lbl = if self.view_mode == HistoryViewMode::Grid {
                        "List View"
                    } else {
                        "Grid View"
                    };
                    let view_btn = egui::Button::new(grid_lbl).min_size(Vec2::new(78.0, 26.0));
                    if with_usage_tip(
                        ui.add(view_btn),
                        "Switch between Grid and List views",
                        "Click to toggle thumbnail card grid vs compact details rows.",
                    )
                    .clicked()
                    {
                        self.view_mode = match self.view_mode {
                            HistoryViewMode::Grid => HistoryViewMode::List,
                            HistoryViewMode::List => HistoryViewMode::Grid,
                        };
                    }
                    let sort_label = match self.sort_order {
                        HistorySortOrder::Newest => "Newest",
                        HistorySortOrder::Oldest => "Oldest",
                        HistorySortOrder::Largest => "Largest",
                    };
                    let sort_resp = egui::ComboBox::from_id_salt("history_sort_combo")
                        .selected_text(sort_label)
                        .width(92.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.sort_order,
                                HistorySortOrder::Newest,
                                "Newest",
                            );
                            ui.selectable_value(
                                &mut self.sort_order,
                                HistorySortOrder::Oldest,
                                "Oldest",
                            );
                            ui.selectable_value(
                                &mut self.sort_order,
                                HistorySortOrder::Largest,
                                "Largest",
                            );
                        });
                    with_usage_tip(
                        sort_resp.response,
                        "Sort captures",
                        "Click to order History by Newest first, Oldest first, or Largest file size.",
                    );
                    let date_label = match self.date_filter {
                        DateRangeFilter::AllTime => "All Time",
                        DateRangeFilter::Today => "Today",
                        DateRangeFilter::Last7Days => "Last 7 Days",
                        DateRangeFilter::Last30Days => "Last 30 Days",
                    };
                    let date_resp = egui::ComboBox::from_id_salt("history_date_combo")
                        .selected_text(date_label)
                        .width(96.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.date_filter,
                                DateRangeFilter::AllTime,
                                "All Time",
                            );
                            ui.selectable_value(
                                &mut self.date_filter,
                                DateRangeFilter::Today,
                                "Today",
                            );
                            ui.selectable_value(
                                &mut self.date_filter,
                                DateRangeFilter::Last7Days,
                                "Last 7 Days",
                            );
                            ui.selectable_value(
                                &mut self.date_filter,
                                DateRangeFilter::Last30Days,
                                "Last 30 Days",
                            );
                        });
                    with_usage_tip(
                        date_resp.response,
                        "Filter by capture date",
                        "Click to narrow History to Today, Last 7 Days, Last 30 Days, or All Time.",
                    );
                });
            },
        );

        ui.add_space(4.0);
        let rev = history.revision();
        if self.cached_stats_rev != Some(rev) {
            self.cached_stats = history.compute_stats();
            self.cached_stats_rev = Some(rev);
        }
        let stats = &self.cached_stats;
        let total_mb = stats.total_bytes as f64 / (1024.0 * 1024.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(
                    "Stats: {} items ({} img, {} gif, {} vid, {} aud) · {} uploaded · {} fav · {:.1} MB",
                    stats.total_items,
                    stats.images,
                    stats.gifs,
                    stats.videos,
                    stats.audio,
                    stats.uploaded,
                    stats.favorites,
                    total_mb
                ))
                .size(11.5)
                .color(palette.text_secondary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if with_usage_tip(
                    ui.small_button("Import JSON"),
                    "Import history metadata",
                    "Choose a RustyShare history JSON file to bring its entries into History.",
                ).clicked() {
                    event = Some(HistoryGridEvent::ImportHistoryJson);
                }
                if with_usage_tip(
                    ui.small_button("Export JSON"),
                    "Export history metadata",
                    "Save a JSON backup that you can import into RustyShare later.",
                ).clicked() {
                    event = Some(HistoryGridEvent::ExportHistoryJson);
                }
                if with_usage_tip(
                    ui.small_button("Export HTML"),
                    "Export a browsable history report",
                    "Choose where to save the HTML file, then open it in a browser.",
                ).clicked() {
                    event = Some(HistoryGridEvent::ExportHistoryHtml);
                }
                if with_usage_tip(
                    ui.small_button("Export CSV"),
                    "Export history as a spreadsheet-ready file",
                    "Choose where to save the CSV, then open it in a spreadsheet app.",
                ).clicked() {
                    event = Some(HistoryGridEvent::ExportHistoryCsv);
                }
            });
        });

        // Batch actions & Tag editor strips
        if !self.selected_ids.is_empty() {
            ui.add_space(6.0);
            let sel_vec: Vec<String> = self.selected_ids.iter().cloned().collect();
            egui::Frame::new()
                .fill(palette.card_bg)
                .stroke(Stroke::new(1.0_f32, palette.accent))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{} selected", sel_vec.len()))
                                .strong()
                                .color(palette.accent),
                        );
                        if sel_vec.len() >= 2 {
                            if with_usage_tip(
                                ui.button("Combine Vertical"),
                                "Stitch selected images vertically",
                                "Click to stack all checked images top-to-bottom into one combined PNG.",
                            )
                            .clicked()
                            {
                                event = Some(HistoryGridEvent::BatchCombine {
                                    ids: sel_vec.clone(),
                                    vertical: true,
                                });
                            }
                            if with_usage_tip(
                                ui.button("Combine Horizontal"),
                                "Stitch selected images horizontally",
                                "Click to join all checked images side-by-side into one wide PNG.",
                            )
                            .clicked()
                            {
                                event = Some(HistoryGridEvent::BatchCombine {
                                    ids: sel_vec.clone(),
                                    vertical: false,
                                });
                            }
                        }
                        if with_usage_tip(
                            ui.button(RichText::new("Delete Selected").color(palette.danger)),
                            "Delete all selected captures",
                            "Click to permanently remove all checked items and delete their files from disk.",
                        )
                        .clicked()
                        {
                            event = Some(HistoryGridEvent::BatchDelete(sel_vec.clone()));
                            self.selected_ids.clear();
                        }
                        if with_usage_tip(
                            ui.button("Clear Selection"),
                            "Uncheck all selected items",
                            "Click to deselect every item without deleting anything.",
                        )
                        .clicked()
                        {
                            self.selected_ids.clear();
                        }
                    });
                });
        }

        if let Some((tag_id, mut tag_buf)) = self.editing_tags_for.take() {
            let mut keep_open = true;
            ui.add_space(4.0);
            egui::Frame::new()
                .fill(palette.card_bg)
                .stroke(Stroke::new(1.0_f32, palette.accent))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Tags (comma-separated):");
                        let tag_input = ui.add(egui::TextEdit::singleline(&mut tag_buf).desired_width(260.0));
                        with_usage_tip(
                            tag_input,
                            "Edit item tags",
                            "Type comma-separated labels (e.g. 'bug, billing, ui') to organize and search later.",
                        );
                        if with_usage_tip(
                            ui.button("Save Tags"),
                            "Apply tags to capture",
                            "Click to save these comma-separated tags into History.",
                        )
                        .clicked()
                        {
                            let parsed: Vec<String> = tag_buf
                                .split(',')
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .collect();
                            event = Some(HistoryGridEvent::UpdateTags {
                                id: tag_id.clone(),
                                tags: parsed,
                            });
                            keep_open = false;
                        }
                        if with_usage_tip(
                            ui.button("Cancel"),
                            "Cancel tag editing",
                            "Click to close the tag editor without saving changes.",
                        )
                        .clicked()
                        {
                            keep_open = false;
                        }
                    });
                });
            if keep_open {
                self.editing_tags_for = Some((tag_id, tag_buf));
            }
        }
        ui.add_space(8.0);

        let rev = history.revision();
        let filter_key = (
            rev,
            self.active_filter,
            self.search_query.clone(),
            self.favorites_only,
            self.date_filter,
            self.sort_order,
        );
        let date_stale = self.date_filter != DateRangeFilter::AllTime
            && self
                .cached_filter_at
                .is_none_or(|ts| ts.elapsed() >= Duration::from_secs(30));
        if self.cached_filter_key.as_ref() != Some(&filter_key) || date_stale {
            self.rebuild_filtered_indices(history);
            self.cached_filter_key = Some(filter_key);
            self.cached_filter_at = Some(Instant::now());
        }

        if self.filtered_indices.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(40.0);
                    ui.label(
                        RichText::new("No matching captures")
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
            return event;
        }

        let entries = history.entries();
        let total_items = self.filtered_indices.len();

        if self.view_mode == HistoryViewMode::List {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                egui::ScrollArea::vertical()
                    .id_salt("history_list_scroll")
                    .auto_shrink([false, false])
                    .show_rows(ui, 40.0, total_items, |ui, row_range| {
                        for row_idx in row_range {
                            let entry = &entries[self.filtered_indices[row_idx]];
                            ui.push_id(&entry.id, |ui| {
                                let mut selected = self.selected_ids.contains(&entry.id);
                                egui::Frame::new()
                                    .fill(palette.card_bg)
                                    .stroke(Stroke::new(1.0_f32, palette.card_border))
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::symmetric(12, 7))
                                    .show(ui, |ui| {
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(ui.available_width(), 26.0),
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.spacing_mut().item_spacing.x = 8.0;
                                                ui.spacing_mut().interact_size.y = 24.0;
                                                let chk_resp =
                                                    styled_checkbox(ui, palette, &mut selected, "");
                                                if with_usage_tip(
                                                    chk_resp,
                                                    "Select item for batch actions",
                                                    "Check two or more items to Combine Images or Delete Selected.",
                                                )
                                                .changed()
                                                {
                                                    if selected {
                                                        self.selected_ids.insert(entry.id.clone());
                                                    } else {
                                                        self.selected_ids.remove(&entry.id);
                                                    }
                                                }
                                                let (star_icon, star_tint) = if entry.favorite {
                                                    (SidebarIcon::StarFilled, Some(palette.warning))
                                                } else {
                                                    (SidebarIcon::StarOutline, Some(palette.text_secondary))
                                                };
                                                if with_usage_tip(
                                                    icon_square_button(
                                                        ui,
                                                        palette,
                                                        star_icon,
                                                        Vec2::new(24.0, 22.0),
                                                        egui::Sense::click(),
                                                        false,
                                                        star_tint,
                                                    ),
                                                    "Toggle Favorite star",
                                                    "Click to pin/unpin this item in the Favorites filter.",
                                                )
                                                .clicked()
                                                {
                                                    event = Some(HistoryGridEvent::ToggleFavorite(
                                                        entry.id.clone(),
                                                    ));
                                                }
                                                ui.label(
                                                    RichText::new(&entry.file_name)
                                                        .strong()
                                                        .color(palette.text_primary),
                                                );
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} · {}×{} · {}",
                                                        entry.media_kind.label(),
                                                        entry.width,
                                                        entry.height,
                                                        entry.formatted_size()
                                                    ))
                                                    .size(12.0)
                                                    .color(palette.text_secondary),
                                                );
                                                if !entry.tags.is_empty() {
                                                    ui.label(
                                                        RichText::new(format!("[{}]", entry.tags.join(", ")))
                                                            .size(11.5)
                                                            .color(palette.accent),
                                                    );
                                                }
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |ui| {
                                                        ui.spacing_mut().item_spacing.x = 6.0;
                                                        if with_usage_tip(
                                                            ui.add(
                                                                egui::Button::new("View")
                                                                    .min_size(Vec2::new(54.0, 24.0)),
                                                            ),
                                                            "Open in Media Viewer",
                                                            "Click to inspect image or replay GIF/video/audio.",
                                                        )
                                                        .clicked()
                                                        {
                                                            event = Some(HistoryGridEvent::OpenViewer(
                                                                entry.id.clone(),
                                                            ));
                                                        }
                                                        if entry.media_kind == MediaKind::Image
                                                            && with_usage_tip(
                                                                ui.add(
                                                                    egui::Button::new("Edit")
                                                                        .min_size(Vec2::new(54.0, 24.0)),
                                                                ),
                                                                "Open in Image Editor",
                                                                "Click to annotate, crop, blur, or add effects to this screenshot.",
                                                            )
                                                            .clicked()
                                                        {
                                                            event = Some(HistoryGridEvent::OpenEditor(
                                                                entry.id.clone(),
                                                            ));
                                                        }
                                                        if with_usage_tip(
                                                            ui.add(
                                                                egui::Button::new("Copy File")
                                                                    .min_size(Vec2::new(68.0, 24.0)),
                                                            ),
                                                            "Copy file to clipboard",
                                                            "Click to copy the saved file for pasting into Explorer, Teams, or Slack.",
                                                        )
                                                        .clicked()
                                                        {
                                                            event = Some(HistoryGridEvent::CopyFile(
                                                                entry.id.clone(),
                                                            ));
                                                        }
                                                        let drag_resp = with_usage_tip(
                                                            icon_square_button(
                                                                ui,
                                                                palette,
                                                                SidebarIcon::DragOut,
                                                                Vec2::new(26.0, 24.0),
                                                                egui::Sense::drag(),
                                                                false,
                                                                None,
                                                            ),
                                                            "Drag capture to another app",
                                                            "Click and drag onto Explorer, Teams, Slack, or a browser to drop this file.",
                                                        );
                                                        if drag_resp.drag_started() {
                                                            event = Some(HistoryGridEvent::DragOutFile(
                                                                entry.file_path.clone(),
                                                            ));
                                                        }
                                                    },
                                                );
                                            },
                                        );
                                    });
                            });
                        }
                    });
            });
            return event;
        }

        let avail_w = ui.available_width().max(260.0);
        let spacing = 10.0;
        let card_min_w = 260.0;
        let cols = ((avail_w + spacing) / (card_min_w + spacing)).floor().max(1.0) as usize;
        let card_w = ((avail_w - spacing * (cols as f32 - 1.0)) / cols as f32)
            .floor()
            .min(340.0);
        let thumb_h = (card_w * 0.62).clamp(150.0, 210.0);
        let card_h = 36.0 + thumb_h;

        let show_type_badge = self.active_filter == MediaFilter::All;
        let mut toggle_sel_id: Option<String> = None;
        let mut open_tag_editor: Option<(String, String)> = None;
        let total_rows = total_items.div_ceil(cols);

        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = spacing;
            egui::ScrollArea::vertical()
                .id_salt("history_grid_scroll")
                .auto_shrink([false, false])
                .show_rows(ui, card_h, total_rows, |ui, row_range| {
                    for row_idx in row_range {
                        let start = row_idx * cols;
                        let end = (start + cols).min(total_items);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(spacing, spacing);
                            for idx in start..end {
                                let entry = &entries[self.filtered_indices[idx]];
                                let (preview, is_loading) = self.ensure_thumbnail(ctx, entry);
                                let is_sel = self.selected_ids.contains(&entry.id);
                                ui.push_id(&entry.id, |ui| {
                                    if let Some(ev) = render_card(
                                        ui,
                                        palette,
                                        entry,
                                        preview.as_ref(),
                                        is_loading,
                                        card_w,
                                        thumb_h,
                                        show_type_badge,
                                        is_sel,
                                        &mut toggle_sel_id,
                                        &mut open_tag_editor,
                                    ) {
                                        event = Some(ev);
                                    }
                                });
                            }
                        });
                    }
                });
        });

        if let Some(id) = toggle_sel_id {
            if !self.selected_ids.remove(&id) {
                self.selected_ids.insert(id);
            }
        }
        if let Some(pair) = open_tag_editor {
            self.editing_tags_for = Some(pair);
        }

        event
    }

    fn rebuild_filtered_indices(&mut self, history: &HistoryStore) {
        let entries = history.entries();
        let query = self.search_query.trim().to_ascii_lowercase();
        let now = Utc::now();
        let mut indices: Vec<usize> = entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                if !self.active_filter.matches(entry.media_kind) {
                    return false;
                }
                if self.favorites_only && !entry.favorite {
                    return false;
                }
                let within_date = match self.date_filter {
                    DateRangeFilter::AllTime => true,
                    DateRangeFilter::Today => {
                        now.signed_duration_since(entry.created_at) <= ChronoDuration::hours(24)
                    }
                    DateRangeFilter::Last7Days => {
                        now.signed_duration_since(entry.created_at) <= ChronoDuration::days(7)
                    }
                    DateRangeFilter::Last30Days => {
                        now.signed_duration_since(entry.created_at) <= ChronoDuration::days(30)
                    }
                };
                if !within_date {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                entry.file_name.to_ascii_lowercase().contains(&query)
                    || entry
                        .file_path
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .contains(&query)
                    || entry
                        .tags
                        .iter()
                        .any(|t| t.to_ascii_lowercase().contains(&query))
            })
            .map(|(idx, _)| idx)
            .collect();
        match self.sort_order {
            HistorySortOrder::Newest => {}
            HistorySortOrder::Oldest => indices.reverse(),
            HistorySortOrder::Largest => {
                indices.sort_by(|&a, &b| entries[b].size_bytes.cmp(&entries[a].size_bytes));
            }
        }
        self.filtered_indices = indices;
    }

    /// Returns the cached preview or queues background decoding.
    fn ensure_thumbnail(
        &mut self,
        ctx: &egui::Context,
        entry: &HistoryEntry,
    ) -> (Option<Thumbnail<TextureHandle>>, bool) {
        if let Some(cached) = self.thumbnails.get(&entry.id) {
            self.thumb_access_tick = self.thumb_access_tick.wrapping_add(1);
            self.thumb_last_used
                .insert(entry.id.clone(), self.thumb_access_tick);
            return (cached.clone(), false);
        }
        if self.pending_thumbnails.contains(&entry.id) {
            return (None, true);
        }
        let media_kind = entry.media_kind;
        if media_kind == MediaKind::Video && entry.thumbnail_path.is_none() {
            self.thumbnails.insert(entry.id.clone(), None);
            self.thumb_access_tick = self.thumb_access_tick.wrapping_add(1);
            self.thumb_last_used
                .insert(entry.id.clone(), self.thumb_access_tick);
            self.evict_stale_thumbnails();
            return (None, false);
        }
        if self.pending_thumbnails.len() >= MAX_THUMBNAIL_WORKERS {
            return (None, true);
        }

        self.pending_thumbnails.insert(entry.id.clone());
        let entry_id = entry.id.clone();
        let thumbnail_path = entry.thumbnail_path.clone();
        let file_path = entry.file_path.clone();
        let sender = self.thumbnail_tx.clone();
        let repaint_ctx = ctx.clone();
        thread::spawn(move || {
            let decoded = if media_kind == MediaKind::Audio {
                file_path
                    .exists()
                    .then_some(file_path)
                    .and_then(|source_path| {
                        audio_waveform_summary(&source_path)
                            .ok()
                            .filter(|peaks| !peaks.is_empty())
                            .map(|peaks| Thumbnail::Waveform(peaks.into()))
                    })
            } else {
                let thumb_source = thumbnail_path.filter(|path| path.exists()).or_else(|| {
                    (media_kind != MediaKind::Video && file_path.exists()).then_some(file_path)
                });
                thumb_source
                    .and_then(|source_path| decode_thumbnail_image(&source_path))
                    .map(Thumbnail::Image)
            };
            let _ = sender.send((entry_id, decoded));
            repaint_ctx.request_repaint();
        });
        (None, true)
    }

    /// Uploads finished images and caches waveform data for themed drawing.
    fn poll_thumbnails(&mut self, ctx: &egui::Context) {
        while let Ok((id, decoded)) = self.thumbnail_rx.try_recv() {
            self.pending_thumbnails.remove(&id);
            let thumbnail = decoded.map(|decoded| match decoded {
                Thumbnail::Image(image) => Thumbnail::Image(ctx.load_texture(
                    format!("thumb_{id}"),
                    image,
                    TextureOptions::LINEAR,
                )),
                Thumbnail::Waveform(peaks) => Thumbnail::Waveform(peaks),
            });
            self.thumbnails.insert(id.clone(), thumbnail);
            self.thumb_access_tick = self.thumb_access_tick.wrapping_add(1);
            self.thumb_last_used.insert(id, self.thumb_access_tick);
        }
        self.evict_stale_thumbnails();
    }

    fn evict_stale_thumbnails(&mut self) {
        while self.thumbnails.len() > MAX_CACHED_THUMBNAILS {
            let Some(oldest_id) = self
                .thumb_last_used
                .iter()
                .min_by_key(|(_, tick)| *tick)
                .map(|(id, _)| id.clone())
            else {
                break;
            };
            self.thumbnails.remove(&oldest_id);
            self.thumb_last_used.remove(&oldest_id);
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
    tip_summary: &str,
    tip_usage: &str,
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
        .corner_radius(CornerRadius::same(12))
        .min_size(Vec2::new(0.0, 26.0));
    if with_usage_tip(ui.add(btn), tip_summary, tip_usage).clicked() {
        *current = target;
    }
}

fn render_card(
    ui: &mut Ui,
    palette: &AppPalette,
    entry: &HistoryEntry,
    preview: Option<&Thumbnail<TextureHandle>>,
    is_loading: bool,
    card_w: f32,
    thumb_h: f32,
    show_type_badge: bool,
    is_selected: bool,
    toggle_sel_id: &mut Option<String>,
    open_tag_editor: &mut Option<(String, String)>,
) -> Option<HistoryGridEvent> {
    let mut event: Option<HistoryGridEvent> = None;

    let frame = egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(Stroke::new(
            if is_selected { 1.8_f32 } else { 1.0_f32 },
            if is_selected {
                palette.accent
            } else {
                palette.card_border
            },
        ))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(0));

    let resp = frame.show(ui, |ui| {
        ui.vertical(|ui| {
            ui.set_width(card_w);
            ui.spacing_mut().item_spacing.y = 0.0;

            // Balanced card header with padded checkbox, truncated filename, star button, and Drag-Out icon button
            egui::Frame::new()
                .fill(palette.card_header_bg)
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    let inner_w = (card_w - 20.0).max(160.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(inner_w, 24.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.spacing_mut().interact_size.y = 22.0;
                            let mut chk = is_selected;
                            if with_usage_tip(
                                styled_checkbox(ui, palette, &mut chk, ""),
                                "Select item for batch actions",
                                "Check multiple captures to Combine Images or Delete Selected.",
                            )
                            .changed()
                            {
                                *toggle_sel_id = Some(entry.id.clone());
                            }
                            let label_w = (inner_w - 17.0 - 8.0 - 54.0 - 12.0).max(60.0);
                            ui.add_sized(
                                Vec2::new(label_w, 22.0),
                                egui::Label::new(
                                    RichText::new(&entry.file_name)
                                        .size(11.5)
                                        .strong()
                                        .color(palette.text_primary),
                                )
                                .truncate(),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let drag_btn = with_usage_tip(
                                    icon_square_button(
                                        ui,
                                        palette,
                                        SidebarIcon::DragOut,
                                        Vec2::new(24.0, 22.0),
                                        egui::Sense::drag(),
                                        false,
                                        None,
                                    ),
                                    "Drag capture out to another app",
                                    "Click and drag onto Explorer, Teams, Slack, or a browser to drop this file.",
                                );
                                if drag_btn.drag_started() {
                                    event = Some(HistoryGridEvent::DragOutFile(
                                        entry.file_path.clone(),
                                    ));
                                }
                                let (star_icon, star_tint) = if entry.favorite {
                                    (SidebarIcon::StarFilled, Some(palette.warning))
                                } else {
                                    (SidebarIcon::StarOutline, Some(palette.text_secondary))
                                };
                                if with_usage_tip(
                                    icon_square_button(
                                        ui,
                                        palette,
                                        star_icon,
                                        Vec2::new(24.0, 22.0),
                                        egui::Sense::click(),
                                        false,
                                        star_tint,
                                    ),
                                    "Toggle Favorite star",
                                    "Click to mark or unmark this capture as a Favorite.",
                                )
                                .clicked()
                                {
                                    event = Some(HistoryGridEvent::ToggleFavorite(
                                        entry.id.clone(),
                                    ));
                                }
                            });
                        },
                    );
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

                if let Some(Thumbnail::Image(tex)) = preview {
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
                } else if let Some(Thumbnail::Waveform(peaks)) = preview {
                    let area = thumb_rect.shrink2(Vec2::new(16.0, 34.0));
                    let step = area.width() / peaks.len() as f32;
                    for (index, peak) in peaks.iter().enumerate() {
                        let center = egui::pos2(area.left() + (index as f32 + 0.5) * step, area.center().y);
                        let size = Vec2::new(step * 0.65, (area.height() * peak).max(2.0));
                        painter.rect_filled(egui::Rect::from_center_size(center, size), CornerRadius::same(2), palette.accent);
                    }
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
                            MediaKind::Audio => palette.success,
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

            if preview.is_none() && is_loading {
                let center = thumb_rect.center();
                let spinner_rect = egui::Rect::from_center_size(
                    egui::pos2(center.x, center.y - 10.0),
                    Vec2::splat(28.0),
                );
                ui.put(
                    spinner_rect,
                    egui::Spinner::new().size(28.0).color(palette.accent),
                );
                ui.painter().text(
                    egui::pos2(center.x, center.y + 16.0),
                    egui::Align2::CENTER_CENTER,
                    "Loading...",
                    egui::FontId::proportional(11.5),
                    palette.text_secondary,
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

                                if with_usage_tip(
                                    ui.add(glass_btn("Del")),
                                    "Delete capture",
                                    "Click to remove from History and delete the file from disk.",
                                )
                                .clicked()
                                {
                                    event = Some(HistoryGridEvent::DeleteItem {
                                        id: entry.id.clone(),
                                        delete_file: true,
                                    });
                                }
                                if entry.media_kind == MediaKind::Image
                                    && with_usage_tip(
                                        ui.add(glass_btn("OCR")),
                                        "Recognize text (OCR)",
                                        "Click to extract readable text from this image using Windows OCR.",
                                    )
                                    .clicked()
                                {
                                    event = Some(HistoryGridEvent::OcrItem(entry.id.clone()));
                                }
                                if entry.media_kind == MediaKind::Image
                                    && with_usage_tip(
                                        ui.add(glass_btn("Copy")),
                                        "Copy image to clipboard",
                                        "Click to place this image on your clipboard for pasting.",
                                    )
                                    .clicked()
                                {
                                    event = Some(HistoryGridEvent::CopyImage(entry.id.clone()));
                                }
                                if entry.media_kind == MediaKind::Image
                                    && with_usage_tip(
                                        ui.add(glass_btn("Edit")),
                                        "Open in Image Editor",
                                        "Click to annotate, crop, blur, or add effects.",
                                    )
                                    .clicked()
                                {
                                    event = Some(HistoryGridEvent::OpenEditor(entry.id.clone()));
                                }
                                let view_label = if entry.media_kind == MediaKind::Image {
                                    "View"
                                } else {
                                    "Play"
                                };
                                if with_usage_tip(
                                    ui.add(glass_btn(view_label)),
                                    "Open in Media Viewer",
                                    "Click (or click anywhere on the thumbnail) to view or replay.",
                                )
                                .clicked()
                                {
                                    event = Some(HistoryGridEvent::OpenViewer(entry.id.clone()));
                                }
                            });
                        });
                    },
                );
            }

            let thumb_resp = with_usage_tip(
                thumb_resp,
                "Capture thumbnail",
                "Click to open/replay in Viewer; right-click for Pin, OCR, Tags, Upload, Copy, or Delete.",
            );
            if (thumb_resp.clicked() || thumb_resp.double_clicked()) && !pointer_in_overlay {
                event = Some(HistoryGridEvent::OpenViewer(entry.id.clone()));
            }

            thumb_resp.context_menu(|ui| {
                ui.set_min_width(190.0);
                if with_usage_tip(
                    ui.button("View / Replay"),
                    "Open in Media Viewer",
                    "Click to view full resolution or play GIF/video/audio.",
                )
                .clicked()
                {
                    event = Some(HistoryGridEvent::OpenViewer(entry.id.clone()));
                    ui.close_menu();
                }
                if entry.media_kind == MediaKind::Image
                    && with_usage_tip(
                        ui.button("Edit Image"),
                        "Open in Image Editor",
                        "Click to draw annotations, crop, blur, or add canvas effects.",
                    )
                    .clicked()
                {
                    event = Some(HistoryGridEvent::OpenEditor(entry.id.clone()));
                    ui.close_menu();
                }
                if entry.media_kind == MediaKind::Image
                    && with_usage_tip(
                        ui.button("Pin to Screen"),
                        "Pin floating reference window",
                        "Click to float this screenshot always-on-top over any app.",
                    )
                    .clicked()
                {
                    event = Some(HistoryGridEvent::PinImage(entry.id.clone()));
                    ui.close_menu();
                }
                if entry.media_kind == MediaKind::Image
                    && with_usage_tip(
                        ui.button("Decode QR Code"),
                        "Scan QR code in image",
                        "Click to extract URL or text from a QR code inside this image.",
                    )
                    .clicked()
                {
                    event = Some(HistoryGridEvent::DecodeQr(entry.id.clone()));
                    ui.close_menu();
                }
                if with_usage_tip(
                    ui.button(if entry.favorite {
                        "Remove Favorite ★"
                    } else {
                        "Add to Favorites ★"
                    }),
                    "Toggle Favorite status",
                    "Click to include or remove this item from ★ Favorites.",
                )
                .clicked()
                {
                    event = Some(HistoryGridEvent::ToggleFavorite(entry.id.clone()));
                    ui.close_menu();
                }
                if with_usage_tip(
                    ui.button("Edit Tags..."),
                    "Edit searchable tags",
                    "Click to add comma-separated tags for filtering this capture.",
                )
                .clicked()
                {
                    *open_tag_editor = Some((entry.id.clone(), entry.tags.join(", ")));
                    ui.close_menu();
                }
                if entry.media_kind == MediaKind::Image
                    && with_usage_tip(
                        ui.button("OCR Text"),
                        "Extract text via OCR",
                        "Click to recognize text in this image using Windows OCR.",
                    )
                    .clicked()
                {
                    event = Some(HistoryGridEvent::OcrItem(entry.id.clone()));
                    ui.close_menu();
                }
                if entry.media_kind == MediaKind::Image
                    && with_usage_tip(
                        ui.button("Copy Image"),
                        "Copy image to clipboard",
                        "Click to copy image pixels for pasting anywhere.",
                    )
                    .clicked()
                {
                    event = Some(HistoryGridEvent::CopyImage(entry.id.clone()));
                    ui.close_menu();
                }
                if with_usage_tip(
                    ui.button("Copy File"),
                    "Copy file to clipboard",
                    "Click to copy the saved file for pasting into Explorer, Teams, or Slack.",
                )
                .clicked()
                {
                    event = Some(HistoryGridEvent::CopyFile(entry.id.clone()));
                    ui.close_menu();
                }
                if with_usage_tip(
                    ui.button("Copy File Path"),
                    "Copy full file path",
                    "Click to copy the Windows path on disk to your clipboard.",
                )
                .clicked()
                {
                    event = Some(HistoryGridEvent::CopyPath(entry.id.clone()));
                    ui.close_menu();
                }
                if with_usage_tip(
                    ui.button("Upload to Cloud / Custom..."),
                    "Upload file now",
                    "Click to send this capture via your configured uploader in Settings.",
                )
                .clicked()
                {
                    event = Some(HistoryGridEvent::UploadEntry(entry.id.clone()));
                    ui.close_menu();
                }
                if entry.uploaded_url.is_some() {
                    if with_usage_tip(
                        ui.button("Copy Uploaded URL"),
                        "Copy public link",
                        "Click to copy the previously uploaded URL to your clipboard.",
                    )
                    .clicked()
                    {
                        event = Some(HistoryGridEvent::CopyUploadedUrl(entry.id.clone()));
                        ui.close_menu();
                    }
                    if with_usage_tip(
                        ui.button("Copy Markdown (![alt](url))"),
                        "Copy Markdown image link",
                        "Click to copy formatted Markdown embed link.",
                    )
                    .clicked()
                    {
                        event = Some(HistoryGridEvent::CopyFormattedUrl {
                            id: entry.id.clone(),
                            format: crate::config::UrlCopyFormat::Markdown,
                        });
                        ui.close_menu();
                    }
                    if with_usage_tip(
                        ui.button("Open URL in Browser"),
                        "Open uploaded URL",
                        "Click to open the hosted URL in your default browser.",
                    )
                    .clicked()
                    {
                        event = Some(HistoryGridEvent::OpenUploadedUrl(entry.id.clone()));
                        ui.close_menu();
                    }
                    if entry.deletion_url.is_some()
                        && with_usage_tip(
                            ui.button("Delete Remote Upload"),
                            "Delete from remote host",
                            "Requests remote deletion using the host's deletion URL.",
                        )
                        .clicked()
                    {
                        event = Some(HistoryGridEvent::DeleteRemoteUrl(entry.id.clone()));
                        ui.close_menu();
                    }
                }
                if entry.media_kind == MediaKind::Image {
                    let search = ui.menu_button("Reverse Image Search", |ui| {
                        for &eng in ReverseSearchEngine::all() {
                            if with_usage_tip(
                                ui.button(eng.label()),
                                "Search for matching or similar images",
                                "Choose a provider to open its search page for this capture.",
                            ).clicked() {
                                event = Some(HistoryGridEvent::ReverseImageSearch {
                                    id: entry.id.clone(),
                                    engine: eng,
                                });
                                ui.close_menu();
                            }
                        }
                    });
                    with_usage_tip(
                        search.response,
                        "Find matching or similar images online",
                        "Open the menu and choose a reverse image search provider.",
                    );
                }
                if with_usage_tip(
                    ui.button("Open Containing Folder"),
                    "Reveal in Windows Explorer",
                    "Click to open the folder containing this capture file.",
                )
                .clicked()
                {
                    event = Some(HistoryGridEvent::RevealInExplorer(entry.id.clone()));
                    ui.close_menu();
                }
                ui.separator();
                if with_usage_tip(
                    ui.button(RichText::new("Delete (Remove + Delete File)").color(palette.danger)),
                    "Delete capture permanently",
                    "Click to remove from History and delete the file from disk.",
                )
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