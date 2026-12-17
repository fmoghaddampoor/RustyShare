use chrono::{Duration as ChronoDuration, Utc};
use egui::{Pos2, RawInput, Rect, Vec2};
use rustyshare::config::ThemeMode;
use rustyshare::history::{HistoryEntry, HistoryStore, MediaKind};
use rustyshare::ui::history_view::{HistoryGridState, HistoryViewMode};
use rustyshare::ui::theme::apply_theme;
use std::fs;
use std::path::PathBuf;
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
    let ctx = egui::Context::default();
    let palette = apply_theme(&ctx, ThemeMode::Dark);
    let mut grid = HistoryGridState::new();
    let screen_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0));

    let count_visible_entries = |output: &egui::FullOutput| -> usize {
        output
            .shapes
            .iter()
            .filter(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => text.galley.text().starts_with("RustyShare_2026-12-16_"),
                _ => false,
            })
            .count()
    };

    for mode in [HistoryViewMode::Grid, HistoryViewMode::List] {
        grid.view_mode = mode;
        let mut last_output = None;
        for _ in 0..2 {
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(screen_rect),
                    ..RawInput::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let _ = grid.render(ui, ctx, &palette, &store);
                    });
                },
            );
            last_output = Some(output);
        }
        let rendered = count_visible_entries(&last_output.expect("render output"));
        assert!(
            rendered > 0 && rendered < 45,
            "expected virtualized rows in {mode:?} mode, got {rendered} of 305"
        );
    }

    let _ = fs::remove_dir_all(&temp_dir);
}