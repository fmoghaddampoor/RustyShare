use rustyshare::history::{HistoryEntry, HistoryStore, MediaFilter, MediaKind};
use std::fs;
use std::path::PathBuf;
use uuid::Uuid;

#[test]
fn history_store_add_filter_search_reload_and_delete() {
    let temp_dir = std::env::temp_dir().join(format!("rustyshare_hist_{}", Uuid::new_v4()));
    fs::create_dir_all(&temp_dir).unwrap();
    let store_path = temp_dir.join("history.json");

    let img_path = temp_dir.join("shot_alpha.png");
    let gif_path = temp_dir.join("anim_beta.gif");
    let vid_path = temp_dir.join("clip_gamma.mp4");
    fs::write(&img_path, b"img").unwrap();
    fs::write(&gif_path, b"gif").unwrap();
    fs::write(&vid_path, b"mp4").unwrap();

    let mut store = HistoryStore::load_from_path(store_path.clone()).unwrap();
    let e1 = store
        .add_entry(HistoryEntry::new(img_path.clone(), None, MediaKind::Image, 800, 600, None))
        .unwrap();
    let _e2 = store
        .add_entry(HistoryEntry::new(
            gif_path.clone(),
            None,
            MediaKind::Gif,
            640,
            360,
            Some(3.5),
        ))
        .unwrap();
    let e3 = store
        .add_entry(HistoryEntry::new(
            vid_path.clone(),
            None,
            MediaKind::Video,
            1920,
            1080,
            Some(12.0),
        ))
        .unwrap();

    // Newest first ordering
    assert_eq!(store.entries().len(), 3);
    assert_eq!(store.entries()[0].id, e3.id);

    assert_eq!(store.filter(MediaFilter::Images, "").len(), 1);
    assert_eq!(store.filter(MediaFilter::Gifs, "").len(), 1);
    assert_eq!(store.filter(MediaFilter::Videos, "").len(), 1);
    assert_eq!(store.filter(MediaFilter::All, "BETA").len(), 1);

    // Reload from disk in separate instance
    let reloaded = HistoryStore::load_from_path(store_path).unwrap();
    assert_eq!(reloaded.entries().len(), 3);
    assert_eq!(reloaded.latest_image().map(|e| e.id.clone()), Some(e1.id.clone()));

    // Remove entry and delete file on disk
    assert!(store.remove_entry(&e1.id, true).unwrap());
    assert!(!PathBuf::from(&img_path).exists());
    assert_eq!(store.entries().len(), 2);

    let _ = fs::remove_dir_all(&temp_dir);
}