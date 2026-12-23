//! GPUI Capture History page: searchable grid/list, selection, and item actions.

use crate::app::{DashboardPage, HistorySortOrder, HistoryViewMode, RustyShareCore};
use crate::capture::copy_text_to_clipboard;
use crate::history::{HistoryEntry, MediaFilter, MediaKind};
use crate::tools::{combine_images, decode_qr_from_image, CombineDirection};
use crate::ui::dashboard::{page_header, DashboardView};
use crate::ui::gpui_image::rgba_to_render_image;
use crate::ui::theme::{rgb_u8, rgba_u8, AppPalette};
use crate::ui::widgets::{
    accent_button, chip_button, danger_button, help_tooltip, mini_icon_button, muted,
    status_badge, styled_button, tab_button,
};
use gpui::{div, img, prelude::*, px, AnyElement, Context, FontWeight, ObjectFit, Stateful};
use std::sync::Arc;

impl DashboardView {
    /// Returns the thumbnail for `entry` when cached, otherwise decodes it in the background.
    pub(crate) fn entry_thumbnail(
        &mut self,
        entry: &HistoryEntry,
        cx: &mut Context<Self>,
    ) -> Option<Arc<gpui::RenderImage>> {
        if let Some(img) = self.thumb_cache.get(&entry.id) {
            return Some(img);
        }
        if entry.media_kind != MediaKind::Image && entry.thumbnail_path.is_none() {
            return None;
        }

        // Requested ids stay in the set, so a file that cannot be decoded is not retried on
        // every render.
        if !self.requested_thumbnails.insert(entry.id.clone()) {
            return None;
        }
        let entry_id = entry.id.clone();
        let thumbnail_path = entry.thumbnail_path.clone();
        let file_path = entry.file_path.clone();
        cx.spawn(async move |this, cx| {
            let decoded = cx
                .background_spawn(async move {
                    let path = thumbnail_path.filter(|path| path.exists()).unwrap_or(file_path);
                    let decoded = image::open(&path).ok()?;
                    Some(rgba_to_render_image(&decoded.thumbnail(480, 300).to_rgba8()))
                })
                .await;
            let Some(render) = decoded else { return };
            let _ = this.update(cx, |this, cx| {
                this.requested_thumbnails.remove(&entry_id);
                this.thumb_cache.insert(entry_id, render);
                cx.notify();
            });
        })
        .detach();
        None
    }

    fn history_actions(&self, entry: &HistoryEntry, palette: &AppPalette, compact: bool) -> Stateful<gpui::Div> {
        let id = entry.id.clone();
        let path = entry.file_path.clone();
        let name = entry.file_name.clone();
        let kind = entry.media_kind;
        let uploaded = entry.uploaded_url.clone();
        let deletion = entry.deletion_url.clone();
        let is_image = kind == MediaKind::Image;
        let is_visual = matches!(kind, MediaKind::Image | MediaKind::Gif);
        let has_url = uploaded.is_some();

        let open_core = self.core.clone();
        let open_id = id.clone();
        let edit_core = self.core.clone();
        let edit_path = path.clone();
        let copy_core = self.core.clone();
        let copy_path = path.clone();
        let copy_id = id.clone();
        let upload_core = self.core.clone();
        let upload_id = id.clone();
        let upload_path = path.clone();
        let fav_core = self.core.clone();
        let fav_id = id.clone();
        let pin_core = self.core.clone();
        let pin_path = path.clone();
        let pin_name = name.clone();
        let del_core = self.core.clone();
        let del_id = id.clone();
        let url_core = self.core.clone();
        let url_id = id.clone();
        let open_url_core = self.core.clone();
        let url_value = uploaded.clone();
        let remote_core = self.core.clone();
        let remote_id = id.clone();
        let reveal_core = self.core.clone();
        let reveal_path = path.clone();
        let tags_core = self.core.clone();
        let tags_id = id.clone();
        let tags_initial = entry.tags.join(", ");
        let qr_core = self.core.clone();
        let qr_path = path.clone();
        let ocr_core = self.core.clone();
        let ocr_path = path.clone();
        let ocr_name = name.clone();

        let mut row = div().id(gpui::SharedString::from(format!("hist-actions-{id}"))).flex().items_center().flex_wrap().gap(px(4.0));
        row = row
            .child(
                mini_icon_button(
                    gpui::SharedString::from(format!("hist-open-{id}")),
                    "Open",
                    palette,
                )
                .on_click(move |_, _, cx| {
                    open_core.update(cx, |core, cx| {
                        core.open_viewer_for_id(&open_id);
                        cx.notify();
                    });
                }),
            )
            .child(
                mini_icon_button(
                    gpui::SharedString::from(format!("hist-fav-{id}")),
                    if entry.favorite { "★" } else { "☆" },
                    palette,
                )
                .on_click(move |_, _, cx| {
                    fav_core.update(cx, |core, cx| {
                        if let Ok(fav) = core.history.toggle_favorite(&fav_id) {
                            core.set_status(if fav {
                                "Added to Favorites ★"
                            } else {
                                "Removed from Favorites"
                            });
                        }
                        cx.notify();
                    });
                }),
            )
            .child(
                mini_icon_button(
                    gpui::SharedString::from(format!("hist-copy-{id}")),
                    "Copy",
                    palette,
                )
                .on_click(move |_, _, cx| {
                    let _ = copy_text_to_clipboard(&copy_path.to_string_lossy());
                    copy_core.update(cx, |core, cx| {
                        core.set_status("Copied file path to clipboard");
                        cx.notify();
                    });
                }),
            )
            .child(
                mini_icon_button(
                    gpui::SharedString::from(format!("hist-upload-{id}")),
                    "Upload",
                    palette,
                )
                .on_click(move |_, _, cx| {
                    upload_core.update(cx, |core, cx| {
                        core.spawn_upload_job(
                            upload_id.clone(),
                            upload_path.clone(),
                            core.settings.after_capture.auto_copy_uploaded_url,
                        );
                        cx.notify();
                    });
                }),
            )
            .child(
                mini_icon_button(
                    gpui::SharedString::from(format!("hist-reveal-{id}")),
                    "Reveal",
                    palette,
                )
                .on_click(move |_, _, cx| {
                    let _ = reveal_core;
                    crate::ui::win32_window::reveal_file_in_explorer(&reveal_path);
                    cx.refresh_windows();
                }),
            )
            .child(
                mini_icon_button(
                    gpui::SharedString::from(format!("hist-tags-{id}")),
                    "Tags",
                    palette,
                )
                .on_click(move |_, window, cx| {
                    tags_core.update(cx, |core, cx| {
                        core.history_tag_edit = Some((tags_id.clone(), tags_initial.clone()));
                        core.begin_edit(
                            &format!("history.tags.{tags_id}"),
                            &tags_initial,
                            "Comma-separated tags",
                            false,
                        );
                        cx.notify();
                    });
                    let _ = window;
                }),
            );
        if is_visual {
            row = row.child(
                mini_icon_button(
                    gpui::SharedString::from(format!("hist-edit-{id}")),
                    "Edit",
                    palette,
                )
                .on_click(move |_, _, cx| {
                    edit_core.update(cx, |core, cx| {
                        core.open_image_file_in_editor(&edit_path);
                        cx.notify();
                    });
                }),
            );
        }
        if is_image {
            row = row
                .child(
                    mini_icon_button(
                        gpui::SharedString::from(format!("hist-pin-{id}")),
                        "Pin",
                        palette,
                    )
                    .on_click(move |_, _, cx| {
                        if let Ok(img) = image::open(&pin_path) {
                            pin_core.update(cx, |core, cx| {
                                core.pin_image(img.to_rgba8(), pin_name.clone());
                                core.set_status("Pinned image to screen");
                                cx.notify();
                            });
                        }
                    }),
                )
                .child(
                    mini_icon_button(
                        gpui::SharedString::from(format!("hist-qr-{id}")),
                        "QR",
                        palette,
                    )
                    .on_click(move |_, _, cx| {
                        if let Ok(img) = image::open(&qr_path) {
                            let res = decode_qr_from_image(&img.to_rgba8());
                            if let Ok(list) = &res {
                                if let Some(first) = list.first() {
                                    let _ = copy_text_to_clipboard(first);
                                }
                            }
                            qr_core.update(cx, |core, cx| {
                                let ok = res.is_ok();
                                core.tools_qr_decode = Some(res);
                                core.tools_tab = crate::app::ToolsTab::QrCode;
                                core.set_status(if ok {
                                    "Decoded QR code (copied to clipboard)"
                                } else {
                                    "No QR code found in image"
                                });
                                core.dashboard_page = DashboardPage::Tools;
                                cx.notify();
                            });
                        }
                    }),
                )
                .child(
                    mini_icon_button(
                        gpui::SharedString::from(format!("hist-ocr-{id}")),
                        "OCR",
                        palette,
                    )
                    .on_click(move |_, _, cx| {
                        if let Ok(img) = image::open(&ocr_path) {
                            let rgba = img.to_rgba8();
                            ocr_core.update(cx, |core, cx| {
                                core.run_ocr_on_image(ocr_name.clone(), rgba);
                                cx.notify();
                            });
                        }
                    }),
                );
        }
        if has_url {
            row = row
                .child(
                    mini_icon_button(
                        gpui::SharedString::from(format!("hist-copyurl-{id}")),
                        "Copy URL",
                        palette,
                    )
                    .on_click(move |_, _, cx| {
                        if let Some(url) = url_core.read(cx).history.find_by_id(&url_id).and_then(|e| e.uploaded_url.clone()) {
                            let _ = copy_text_to_clipboard(&url);
                            url_core.update(cx, |core, cx| {
                                core.set_status("Copied uploaded URL to clipboard");
                                cx.notify();
                            });
                        }
                    }),
                )
                .child(
                    mini_icon_button(
                        gpui::SharedString::from(format!("hist-openurl-{id}")),
                        "Open URL",
                        palette,
                    )
                    .on_click(move |_, _, cx| {
                        if let Some(url) = url_value.clone() {
                            crate::ui::win32_window::open_url_in_browser(&url);
                        }
                        let _ = &open_url_core;
                        cx.refresh_windows();
                    }),
                );
        }
        if deletion.is_some() {
            row = row.child(
                mini_icon_button(
                    gpui::SharedString::from(format!("hist-remote-{id}")),
                    "Delete Remote",
                    palette,
                )
                .on_click(move |_, _, cx| {
                    remote_core.update(cx, |core, cx| {
                        core.delete_remote_entry(&remote_id);
                        cx.notify();
                    });
                }),
            );
        }
        row = row.child(
            mini_icon_button(
                gpui::SharedString::from(format!("hist-del-{id}")),
                "Delete",
                palette,
            )
            .on_click(move |_, _, cx| {
                del_core.update(cx, |core, cx| {
                    let _ = core.history.remove_entry(&del_id, true);
                    core.history_selected.remove(&del_id);
                    core.set_status("Removed item from history");
                    cx.notify();
                });
            }),
        );
        let _ = (compact, copy_id);
        row
    }

    pub(crate) fn render_history_page(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let (
            filter,
            mode,
            sort,
            show_fav,
            selected_count,
            stats,
            search_text,
            scrolling,
        ) = {
            let c = self.core.read(cx);
            (
                c.history_filter,
                c.history_view_mode,
                c.history_sort,
                c.history_show_favorites,
                c.history_selected.len(),
                c.history.compute_stats(),
                c.history_search.clone(),
                c.scrolling_preview.is_some(),
            )
        };
        let _ = search_text;

        let entries: Vec<HistoryEntry> = {
            let c = self.core.read(cx);
            let query = c.history_search.trim().to_lowercase();
            let mut list: Vec<HistoryEntry> = c
                .history
                .entries()
                .iter()
                .filter(|e| c.history_filter.matches(e.media_kind))
                .filter(|e| !c.history_show_favorites || e.favorite)
                .filter(|e| {
                    query.is_empty()
                        || e.file_name.to_lowercase().contains(&query)
                        || e.tags.iter().any(|t| t.to_lowercase().contains(&query))
                        || e.uploaded_url
                            .as_deref()
                            .is_some_and(|u| u.to_lowercase().contains(&query))
                })
                .cloned()
                .collect();
            match c.history_sort {
                HistorySortOrder::Newest => list.sort_by(|a, b| b.created_at.cmp(&a.created_at)),
                HistorySortOrder::Oldest => list.sort_by(|a, b| a.created_at.cmp(&b.created_at)),
                HistorySortOrder::Largest => list.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes)),
                HistorySortOrder::Name => list.sort_by(|a, b| a.file_name.to_lowercase().cmp(&b.file_name.to_lowercase())),
            }
            list
        };

        // Toolbar.
        let core_filter_all = self.core.clone();
        let core_filter_img = self.core.clone();
        let core_filter_gif = self.core.clone();
        let core_filter_vid = self.core.clone();
        let core_filter_aud = self.core.clone();
        let core_fav_toggle = self.core.clone();
        let core_mode = self.core.clone();
        let core_sort = self.core.clone();
        let core_refresh = self.core.clone();
        let core_clear_sel = self.core.clone();
        let core_select_all = self.core.clone();

        let toolbar = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(6.0))
            .child(div().flex_1().min_w(px(220.0)).child(self.search_input.clone()))
            .child(
                tab_button("hist-f-all", format!("All ({})", stats.total_items), filter == MediaFilter::All, palette)
                    .on_click(move |_, _, cx| {
                        core_filter_all.update(cx, |core, cx| {
                            core.history_filter = MediaFilter::All;
                            cx.notify();
                        });
                    }),
            )
            .child(
                tab_button("hist-f-img", format!("Images ({})", stats.images), filter == MediaFilter::Images, palette)
                    .on_click(move |_, _, cx| {
                        core_filter_img.update(cx, |core, cx| {
                            core.history_filter = MediaFilter::Images;
                            cx.notify();
                        });
                    }),
            )
            .child(
                tab_button("hist-f-gif", format!("GIFs ({})", stats.gifs), filter == MediaFilter::Gifs, palette)
                    .on_click(move |_, _, cx| {
                        core_filter_gif.update(cx, |core, cx| {
                            core.history_filter = MediaFilter::Gifs;
                            cx.notify();
                        });
                    }),
            )
            .child(
                tab_button("hist-f-vid", format!("Videos ({})", stats.videos), filter == MediaFilter::Videos, palette)
                    .on_click(move |_, _, cx| {
                        core_filter_vid.update(cx, |core, cx| {
                            core.history_filter = MediaFilter::Videos;
                            cx.notify();
                        });
                    }),
            )
            .child(
                tab_button("hist-f-aud", format!("Audio ({})", stats.audio), filter == MediaFilter::Audio, palette)
                    .on_click(move |_, _, cx| {
                        core_filter_aud.update(cx, |core, cx| {
                            core.history_filter = MediaFilter::Audio;
                            cx.notify();
                        });
                    }),
            )
            .child(
                chip_button("hist-f-fav", format!("★ Favorites ({})", stats.favorites), palette, show_fav)
                    .on_click(move |_, _, cx| {
                        core_fav_toggle.update(cx, |core, cx| {
                            core.history_show_favorites = !core.history_show_favorites;
                            cx.notify();
                        });
                    }),
            )
            .child(
                chip_button(
                    "hist-view-mode",
                    if mode == HistoryViewMode::Grid { "View: Grid" } else { "View: List" },
                    palette,
                    false,
                )
                .on_click(move |_, _, cx| {
                    core_mode.update(cx, |core, cx| {
                        core.history_view_mode = match core.history_view_mode {
                            HistoryViewMode::Grid => HistoryViewMode::List,
                            HistoryViewMode::List => HistoryViewMode::Grid,
                        };
                        cx.notify();
                    });
                }),
            )
            .child(
                chip_button("hist-sort", format!("Sort: {}", sort.label()), palette, false).on_click(
                    move |_, _, cx| {
                        core_sort.update(cx, |core, cx| {
                            let all = HistorySortOrder::all();
                            let idx = all.iter().position(|s| *s == core.history_sort).unwrap_or(0);
                            core.history_sort = all[(idx + 1) % all.len()];
                            cx.notify();
                        });
                    },
                ),
            )
            .child(
                chip_button("hist-refresh", "Refresh", palette, false).on_click(move |_, _, cx| {
                    core_refresh.update(cx, |core, cx| {
                        if core.history.reload_if_modified() {
                            core.set_status("History reloaded from disk");
                        } else {
                            core.set_status("History is already up to date");
                        }
                        cx.notify();
                    });
                }),
            );

        // Export / import row.
        let core_exp_csv = self.core.clone();
        let core_exp_html = self.core.clone();
        let core_exp_json = self.core.clone();
        let core_imp_json = self.core.clone();
        let io_row = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(6.0))
            .child(
                styled_button("hist-exp-csv", "Export CSV", palette).on_click(move |_, _, cx| {
                    let core_exp_csv = core_exp_csv.clone();
                    let dialog = rfd::FileDialog::new()
                        .add_filter("CSV", &["csv"])
                        .set_file_name("rustyshare_history.csv");
                    crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.save_file(), move |dest, cx| {
                        core_exp_csv.update(cx, |core, cx| {
                            match core.history.export_csv(&dest) {
                                Ok(()) => core.set_status(format!("Exported CSV -> {}", dest.display())),
                                Err(err) => core.set_status(err),
                            }
                            cx.notify();
                        });
                    });
                }),
            )
            .child(
                styled_button("hist-exp-html", "Export HTML", palette).on_click(move |_, _, cx| {
                    let core_exp_html = core_exp_html.clone();
                    let dialog = rfd::FileDialog::new()
                        .add_filter("HTML", &["html"])
                        .set_file_name("rustyshare_history.html");
                    crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.save_file(), move |dest, cx| {
                        core_exp_html.update(cx, |core, cx| {
                            match core.history.export_html(&dest) {
                                Ok(()) => core.set_status(format!("Exported HTML -> {}", dest.display())),
                                Err(err) => core.set_status(err),
                            }
                            cx.notify();
                        });
                    });
                }),
            )
            .child(
                styled_button("hist-exp-json", "Export JSON", palette).on_click(move |_, _, cx| {
                    let core_exp_json = core_exp_json.clone();
                    let dialog = rfd::FileDialog::new()
                        .add_filter("JSON", &["json"])
                        .set_file_name("rustyshare_history.json");
                    crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.save_file(), move |dest, cx| {
                        core_exp_json.update(cx, |core, cx| {
                            match core.history.export_json(&dest) {
                                Ok(()) => core.set_status(format!("Exported JSON -> {}", dest.display())),
                                Err(err) => core.set_status(err),
                            }
                            cx.notify();
                        });
                    });
                }),
            )
            .child(
                styled_button("hist-imp-json", "Import JSON", palette).on_click(move |_, _, cx| {
                    let core_imp_json = core_imp_json.clone();
                    let dialog = rfd::FileDialog::new().add_filter("JSON", &["json"]);
                    crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.pick_file(), move |src, cx| {
                        core_imp_json.update(cx, |core, cx| {
                            match core.history.import_json(&src) {
                                Ok(cnt) => core.set_status(format!("Imported {cnt} history entry(s)")),
                                Err(err) => core.set_status(err),
                            }
                            cx.notify();
                        });
                    });
                }),
            )
            .child(muted(
                format!(
                    "{} items · {} favorites · {} uploaded · {} total",
                    stats.total_items,
                    stats.favorites,
                    stats.uploaded,
                    HistoryEntry::format_bytes(stats.total_bytes)
                ),
                palette,
            ));

        // Selection bar.
        let selected_ids: Vec<String> = {
            let c = self.core.read(cx);
            entries
                .iter()
                .filter(|e| c.history_selected.contains(&e.id))
                .map(|e| e.id.clone())
                .collect()
        };
        let mut selection_bar = div().flex().items_center().flex_wrap().gap(px(6.0));
        if selected_count > 0 {
            let core_del = self.core.clone();
            let core_comb_h = self.core.clone();
            let core_comb_v = self.core.clone();
            let core_up = self.core.clone();
            let ids_del = selected_ids.clone();
            let ids_h = selected_ids.clone();
            let ids_v = selected_ids.clone();
            let ids_up = selected_ids.clone();
            selection_bar = selection_bar
                .child(status_badge(
                    format!("{selected_count} selected"),
                    palette.accent_soft(),
                    palette.accent,
                ))
                .child(
                    accent_button("hist-sel-upload", "Upload Selected", palette).on_click(move |_, _, cx| {
                        let ids = ids_up.clone();
                        core_up.update(cx, |core, cx| {
                            for id in &ids {
                                if let Some(entry) = core.history.find_by_id(id).cloned() {
                                    core.spawn_upload_job(
                                        entry.id,
                                        entry.file_path,
                                        core.settings.after_capture.auto_copy_uploaded_url,
                                    );
                                }
                            }
                            cx.notify();
                        });
                    }),
                )
                .child(
                    styled_button("hist-sel-comb-h", "Combine Horizontally", palette).on_click(move |_, _, cx| {
                        let ids = ids_h.clone();
                        core_comb_h.update(cx, |core, cx| {
                            core.combine_history_entries(&ids, false);
                            cx.notify();
                        });
                    }),
                )
                .child(
                    styled_button("hist-sel-comb-v", "Combine Vertically", palette).on_click(move |_, _, cx| {
                        let ids = ids_v.clone();
                        core_comb_v.update(cx, |core, cx| {
                            core.combine_history_entries(&ids, true);
                            cx.notify();
                        });
                    }),
                )
                .child(
                    danger_button("hist-sel-delete", "Delete Selected", palette).on_click(move |_, _, cx| {
                        let ids = ids_del.clone();
                        core_del.update(cx, |core, cx| {
                            match core.history.remove_entries(&ids, true) {
                                Ok(count) => core.set_status(format!("Deleted {count} item(s)")),
                                Err(err) => core.set_status(format!("Delete failed: {err}")),
                            }
                            core.history_selected.clear();
                            cx.notify();
                        });
                    }),
                )
                .child(
                    styled_button("hist-sel-clear", "Clear Selection", palette).on_click(move |_, _, cx| {
                        core_clear_sel.update(cx, |core, cx| {
                            core.history_selected.clear();
                            cx.notify();
                        });
                    }),
                );
        } else if !entries.is_empty() {
            let all_ids: Vec<String> = entries.iter().map(|e| e.id.clone()).collect();
            selection_bar = selection_bar.child(
                styled_button("hist-sel-all", "Select All Visible", palette).on_click(move |_, _, cx| {
                    let ids = all_ids.clone();
                    core_select_all.update(cx, |core, cx| {
                        core.history_selected = ids.iter().cloned().collect();
                        cx.notify();
                    });
                }),
            );
        }

        // Entries list.
        let total_filtered = entries.len();
        let has_entries = !entries.is_empty();
        let history_limit = self.core.read(cx).history_limit;

        // A cache smaller than the page would decode every thumbnail again on each render.
        self.thumb_cache.ensure_capacity(history_limit + 24);
        let shown = entries.into_iter().take(history_limit);
        let mut list_container = div().flex().flex_col().gap(px(8.0));
        let mut grid = div().flex().flex_wrap().gap(px(10.0));

        for entry in shown {
            let thumb = self.entry_thumbnail(&entry, cx);
            let selected = self.core.read(cx).history_selected.contains(&entry.id);
            let core_sel = self.core.clone();
            let sel_id = entry.id.clone();
            let core_open = self.core.clone();
            let open_id = entry.id.clone();
            let kind = entry.media_kind;
            let time_label = entry
                .created_at
                .with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string();
            let duration = entry.formatted_duration();
            let uploaded = entry.uploaded_url.is_some();

            match mode {
                HistoryViewMode::Grid => {
                    let mut preview = div()
                        .relative()
                        .w_full()
                        .h(px(118.0))
                        .rounded_md()
                        .overflow_hidden()
                        .bg(palette.input_bg)
                        .border_1()
                        .border_color(palette.card_border);
                    if let Some(render) = thumb {
                        preview = preview.child(img(render).size_full().object_fit(ObjectFit::Cover));
                    } else {
                        preview = preview.child(
                            div()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.text_secondary)
                                .child(kind.label()),
                        );
                    }
                    preview = preview
                        .child(
                            div()
                                .absolute()
                                .top(px(5.0))
                                .left(px(5.0))
                                .child(
                                    div()
                                        .id(gpui::SharedString::from(format!("hist-check-{}", entry.id)))
                                        .tooltip(help_tooltip(palette, "hist-check-"))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .size(px(18.0))
                                        .rounded_sm()
                                        .bg(if selected { palette.accent } else { rgba_u8(0, 0, 0, 140) })
                                        .border_1()
                                        .border_color(if selected { palette.accent } else { palette.card_border })
                                        .text_size(px(11.0))
                                        .text_color(rgb_u8(255, 255, 255))
                                        .cursor_pointer()
                                        .when(selected, |d| d.child("✓"))
                                        .on_click(move |_, _, cx| {
                                            // The card behind the checkbox opens the viewer.
                                            cx.stop_propagation();
                                            core_sel.update(cx, |core, cx| {
                                                if !core.history_selected.remove(&sel_id) {
                                                    core.history_selected.insert(sel_id.clone());
                                                }
                                                cx.notify();
                                            });
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .absolute()
                                .top(px(5.0))
                                .right(px(5.0))
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .when(entry.favorite, |d| {
                                    d.child(status_badge("★", rgba_u8(0, 0, 0, 150), palette.warning))
                                })
                                .when(uploaded, |d| {
                                    d.child(status_badge("URL", rgba_u8(0, 0, 0, 150), palette.success))
                                }),
                        )
                        .when_some(duration, |d, dur| {
                            d.child(
                                div()
                                    .absolute()
                                    .bottom(px(5.0))
                                    .right(px(5.0))
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded_sm()
                                    .bg(rgba_u8(0, 0, 0, 170))
                                    .text_size(px(10.0))
                                    .text_color(rgb_u8(255, 255, 255))
                                    .child(dur),
                            )
                        });

                    grid = grid.child(
                        div()
                            .id(gpui::SharedString::from(format!("hist-card-{}", entry.id)))
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .p(px(7.0))
                            .w(px(222.0))
                            .rounded_lg()
                            .bg(if selected { palette.accent_soft() } else { palette.card_bg })
                            .border_1()
                            .border_color(if selected { palette.accent } else { palette.card_border })
                            .child(
                                div()
                                    .id(gpui::SharedString::from(format!("hist-open-{}", entry.id)))
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| {
                                        core_open.update(cx, |core, cx| {
                                            core.open_viewer_for_id(&open_id);
                                            cx.notify();
                                        });
                                    })
                                    .child(preview),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(palette.text_primary)
                                    .truncate()
                                    .child(entry.file_name.clone()),
                            )
                            .child(muted(
                                format!(
                                    "{} · {}×{} · {} · {}",
                                    kind.label(),
                                    entry.width,
                                    entry.height,
                                    entry.formatted_size(),
                                    time_label
                                ),
                                palette,
                            ))
                            .when(!entry.tags.is_empty(), |d| {
                                d.child(muted(format!("Tags: {}", entry.tags.join(", ")), palette))
                            })
                            .child(self.history_actions(&entry, palette, true)),
                    );
                }
                HistoryViewMode::List => {
                    let mut row = div()
                        .id(gpui::SharedString::from(format!("hist-row-{}", entry.id)))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .p(px(7.0))
                        .rounded_lg()
                        .bg(if selected { palette.accent_soft() } else { palette.card_bg })
                        .border_1()
                        .border_color(if selected { palette.accent } else { palette.card_border });
                    row = row.child(
                        div()
                            .id(gpui::SharedString::from(format!("hist-lcheck-{}", entry.id)))
                            .tooltip(help_tooltip(palette, "hist-lcheck-"))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(18.0))
                            .rounded_sm()
                            .bg(if selected { palette.accent } else { palette.input_bg })
                            .border_1()
                            .border_color(if selected { palette.accent } else { palette.button_border() })
                            .text_size(px(11.0))
                            .text_color(rgb_u8(255, 255, 255))
                            .cursor_pointer()
                            .when(selected, |d| d.child("✓"))
                            .on_click({
                                let core_sel = self.core.clone();
                                let sel_id = entry.id.clone();
                                move |_, _, cx| {
                                    core_sel.update(cx, |core, cx| {
                                        if !core.history_selected.remove(&sel_id) {
                                            core.history_selected.insert(sel_id.clone());
                                        }
                                        cx.notify();
                                    });
                                }
                            }),
                    );
                    if let Some(render) = thumb {
                        row = row.child(
                            div()
                                .id(gpui::SharedString::from(format!("hist-thumb-{}", entry.id)))
                                .w(px(76.0))
                                .h(px(48.0))
                                .rounded_md()
                                .overflow_hidden()
                                .bg(palette.input_bg)
                                .border_1()
                                .border_color(palette.card_border)
                                .cursor_pointer()
                                .on_click({
                                    let core_open = self.core.clone();
                                    let open_id = entry.id.clone();
                                    move |_, _, cx| {
                                        core_open.update(cx, |core, cx| {
                                            core.open_viewer_for_id(&open_id);
                                            cx.notify();
                                        });
                                    }
                                })
                                .child(img(render).size_full().object_fit(ObjectFit::Cover)),
                        );
                    }
                    row = row
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w(px(0.0))
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(palette.text_primary)
                                        .truncate()
                                        .child(entry.file_name.clone()),
                                )
                                .child(muted(
                                    format!(
                                        "{} · {}×{} · {} · {}{}",
                                        kind.label(),
                                        entry.width,
                                        entry.height,
                                        entry.formatted_size(),
                                        time_label,
                                        duration.map(|d| format!(" · {d}")).unwrap_or_default()
                                    ),
                                    palette,
                                ))
                                .when_some(entry.uploaded_url.clone(), |d, url| {
                                    d.child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(palette.success)
                                            .truncate()
                                            .child(url),
                                    )
                                }),
                        )
                        .child(self.history_actions(&entry, palette, false));
                    list_container = list_container.child(row);
                }
            }
        }

        if total_filtered == 0 {
            list_container = list_container.child(
                crate::ui::dashboard::empty_state(
                    "No captures match the current filters.",
                    palette,
                ),
            );
        }

        let entries_view: AnyElement = match mode {
            HistoryViewMode::Grid => div().flex().flex_col().gap(px(8.0)).child(grid).into_any_element(),
            HistoryViewMode::List => list_container.into_any_element(),
        };

        let mut content = div()
            .id("history-scroll")
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(16.0))
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .child(page_header(
                "Capture History",
                "Browse, search, upload, and edit every capture stored on disk.",
                palette,
                div().flex().items_center().gap(px(6.0)).when(scrolling, |d| {
                    d.child(status_badge("Scrolling preview open", palette.accent_soft(), palette.accent))
                }),
            ))
            .child(toolbar)
            .child(io_row)
            .when(selected_count > 0 || has_entries, |d| d.child(selection_bar))
            .child(entries_view);

        if total_filtered > history_limit {
            let core_more = self.core.clone();
            content = content.child(
                div().flex().justify_center().child(
                    styled_button(
                        "hist-load-more",
                        format!("Show more ({history_limit} of {total_filtered})"),
                        palette,
                    )
                    .on_click(move |_, _, cx| {
                        core_more.update(cx, |core, cx| {
                            core.history_limit += 120;
                            cx.notify();
                        });
                    }),
                ),
            );
        }
        content.into_any_element()
    }
}

impl RustyShareCore {
    /// Combines several history image entries into one saved capture.
    pub fn combine_history_entries(&mut self, ids: &[String], vertical: bool) {
        let mut imgs = Vec::new();
        for id in ids {
            if let Some(entry) = self.history.find_by_id(id) {
                if let Ok(img) = image::open(&entry.file_path) {
                    imgs.push(img.to_rgba8());
                }
            }
        }
        if imgs.is_empty() {
            self.set_status("Select at least one image to combine");
            return;
        }
        let dir = if vertical {
            CombineDirection::Vertical
        } else {
            CombineDirection::Horizontal
        };
        match combine_images(&imgs, dir, 8, [24, 26, 32, 255]) {
            Ok(combined) => match self.save_snapshot_image(&combined, true, true) {
                Ok(entry) => {
                    self.set_status(format!("Combined {} images → {}", imgs.len(), entry.file_name));
                }
                Err(err) => self.set_status(format!("Combine save failed: {err}")),
            },
            Err(err) => self.set_status(err),
        }
    }
}

impl HistoryEntry {
    /// Formats an arbitrary byte count using the same units as history cards.
    pub fn format_bytes(bytes: u64) -> String {
        if bytes < 1024 {
            format!("{bytes} B")
        } else if bytes < 1024 * 1024 {
            format!("{:.1} KB", bytes as f64 / 1024.0)
        } else {
            format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
        }
    }
}
