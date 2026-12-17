use rustyshare::history::{HistoryEntry, HistoryStore, MediaKind};
use std::fs;
use uuid::Uuid;

#[test]
fn history_store_revision_increments_across_mutations() {
    let temp_dir = std::env::temp_dir().join(format!("rustyshare_rev_{}", Uuid::new_v4()));
    fs::create_dir_all(&temp_dir).expect("create temp dir");
    let store_path = temp_dir.join("history.json");
    let shot_path = temp_dir.join("RustyShare_2026-12-16_16-03-41.png");
    fs::write(&shot_path, b"pngdata").expect("write screenshot fixture");

    let mut store = HistoryStore::load_from_path(store_path).expect("load empty store");
    assert_eq!(store.revision(), 0);

    let entry = HistoryEntry::new(shot_path, None, MediaKind::Image, 1920, 1080, None);
    let entry_id = entry.id.clone();
    store.add_entry(entry).expect("add entry");
    assert_eq!(store.revision(), 1);

    assert!(store.toggle_favorite(&entry_id).expect("toggle favorite"));
    assert_eq!(store.revision(), 2);

    assert!(store
        .set_tags(&entry_id, vec!["ui".to_string(), "perf".to_string()])
        .expect("set tags"));
    assert_eq!(store.revision(), 3);

    assert!(store
        .set_uploaded_result(
            &entry_id,
            "https://cdn.example.invalid/RustyShare_2026-12-16_16-03-41.png".to_string(),
            None,
        )
        .expect("set uploaded url"));
    assert_eq!(store.revision(), 4);

    assert!(store.remove_entry(&entry_id, true).expect("remove entry"));
    assert_eq!(store.revision(), 5);

    let _ = fs::remove_dir_all(&temp_dir);
}