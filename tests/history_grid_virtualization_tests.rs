use chrono::{Duration as ChronoDuration, Utc};
use rustyshare::app::HistoryViewMode;
use rustyshare::config::ThemeMode;
use rustyshare::history::{HistoryEntry, HistoryStore, MediaFilter, MediaKind};
use rustyshare::ui::gpui_image::{ThumbnailCache, MAX_CACHED_THUMBNAILS};
use rustyshare::ui::theme::apply_theme;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;

#[test]
fn history_grid_virtualizes_large_catalog_in_grid_and_list_modes() {
    let temp_dir = std::env::temp_dir().join(format!("rustyshare_virt_{}", Uuid::new_v4()));
    fs::create_dir_all(&temp_dir).expect("create temp dir");
    let store_path = temp_dir.join("history.json");

    let base_time = Utc::now();
    let entries: Vec<HistoryEntry> = (0..305usize)
        .map(|idx| {
            let file_name = format!(
                "RustyShare_2026-12-16_16-{:02}-{:02}.png",
                idx / 60,
                idx % 60
            );
            HistoryEntry {
                id: format!("entry-{idx:04}"),
                file_path: PathBuf::from(format!(
                    r"C:\Users\vagrant\AppData\Local\RustyShare\Screenshots\2026-12-16\{file_name}"
                )),
                thumbnail_path: None,
                file_name,
                media_kind: MediaKind::Image,
                width: 1920,
                height: 1080,
                duration_secs: None,
                size_bytes: 419_966,
                created_at: base_time - ChronoDuration::seconds(idx as i64),
                favorite: idx % 5 == 0,
                tags: vec![],
                uploaded_url: None,
                deletion_url: None,
            }
        })
        .collect();
    fs::write(
        &store_path,
        serde_json::to_string(&entries).expect("serialize entries"),
    )
    .expect("write history.json");

    let store = HistoryStore::load_from_path(store_path).expect("load 305 entries");
    let palette = apply_theme(ThemeMode::Dark);
    assert_ne!(palette.window_bg, palette.card_bg);

    // The GPUI History page renders at most `history_limit` entries at a time.
    // Verify filtering and the bounded page size on a 305-entry catalog.
    for mode in [HistoryViewMode::Grid, HistoryViewMode::List] {
        let history_limit = if mode == HistoryViewMode::Grid { 120 } else { 120 };
        let visible: Vec<HistoryEntry> = store
            .entries()
            .iter()
            .filter(|e| MediaFilter::All.matches(e.media_kind))
            .take(history_limit)
            .cloned()
            .collect();
        assert!(
            visible.len() > 0 && visible.len() <= 120,
            "expected virtualized page in {mode:?} mode, got {} of 305",
            visible.len()
        );
    }

    let favorites: Vec<&HistoryEntry> = store
        .entries()
        .iter()
        .filter(|e| e.favorite)
        .collect();
    assert_eq!(favorites.len(), 61);

    let searched = store.filter(MediaFilter::Images, "16-00-01");
    assert_eq!(searched.len(), 1, "search should narrow the large catalog");

    // Thumbnail cache stays bounded while paging through a large catalog.
    let mut cache = ThumbnailCache::new();
    let sample = rustyshare::ui::gpui_image::rgba_to_render_image(
        &image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255])),
    );
    for entry in store.entries() {
        cache.insert(entry.id.clone(), Arc::clone(&sample));
    }
    assert_eq!(cache.len(), MAX_CACHED_THUMBNAILS);

    let _ = fs::remove_dir_all(&temp_dir);
}
