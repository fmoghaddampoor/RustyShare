use rustyshare::config::{tr, UiLanguage};
use rustyshare::history::{HistoryEntry, HistoryStore, MediaKind};
use rustyshare::tools::DnsPreset;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn history_stats_csv_html_json_export_and_import_dedup() {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("rustyshare_hist_export_{ts}"));
    fs::create_dir_all(&dir).expect("create temp history dir");

    let f_png = dir.join("Architecture_Diagram.png");
    let f_mp4 = dir.join("Demo_Recording.mp4");
    fs::write(&f_png, vec![1u8; 1024]).expect("write png");
    fs::write(&f_mp4, vec![2u8; 4096]).expect("write mp4");

    let mut store = HistoryStore::load_from_path(dir.join("history.json")).expect("load empty");
    let mut e1 = HistoryEntry::new(f_png.clone(), None, MediaKind::Image, 1920, 1080, None);
    e1.favorite = true;
    e1.uploaded_url = Some("https://cdn.example.com/Architecture_Diagram.png".to_string());
    let e2 = HistoryEntry::new(f_mp4.clone(), None, MediaKind::Video, 1280, 720, Some(12.5));

    store.add_entry(e1).expect("add e1");
    store.add_entry(e2).expect("add e2");

    let stats = store.compute_stats();
    assert_eq!(stats.total_items, 2);
    assert_eq!(stats.images, 1);
    assert_eq!(stats.videos, 1);
    assert_eq!(stats.favorites, 1);
    assert_eq!(stats.uploaded, 1);
    assert_eq!(stats.total_bytes, 5120);

    let csv_path = dir.join("export.csv");
    let html_path = dir.join("export.html");
    let json_path = dir.join("export.json");
    store.export_csv(&csv_path).expect("export csv");
    store.export_html(&html_path).expect("export html");
    store.export_json(&json_path).expect("export json");

    let csv = fs::read_to_string(&csv_path).expect("read csv");
    assert!(csv.contains("Architecture_Diagram.png"));
    assert!(csv.contains("Demo_Recording.mp4"));

    let html = fs::read_to_string(&html_path).expect("read html");
    assert!(html.contains("<table"));
    assert!(html.contains("https://cdn.example.com/Architecture_Diagram.png"));

    // Import into a second store and confirm dedup on second import call.
    let mut store2 = HistoryStore::load_from_path(dir.join("history2.json")).expect("load store2");
    let first_added = store2.import_json(&json_path).expect("first import");
    let second_added = store2.import_json(&json_path).expect("second import dedup");
    assert_eq!(first_added, 2);
    assert_eq!(second_added, 0);
    assert_eq!(store2.entries().len(), 2);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn ui_languages_translate_all_sidebar_keys_and_dns_presets_defined() {
    assert_eq!(UiLanguage::all().len(), 6);
    let keys = [
        "section.capture",
        "section.upload",
        "section.library",
        "section.after_capture",
        "section.config",
        "nav.tools",
        "nav.settings",
        "capture.region",
        "upload.file",
        "upload.clipboard",
        "upload.text",
        "upload.url",
        "upload.queue",
    ];
    for &lang in UiLanguage::all() {
        assert!(!lang.label().is_empty());
        for key in &keys {
            let txt = tr(lang, key);
            assert!(!txt.is_empty(), "Missing translation for {:?} -> {}", lang, key);
        }
    }

    assert_eq!(DnsPreset::all().len(), 4);
    assert_eq!(DnsPreset::Dhcp.servers(), None);
    assert_eq!(DnsPreset::Cloudflare.servers(), Some(("1.1.1.1", "1.0.0.1")));
    assert_eq!(DnsPreset::Google.servers(), Some(("8.8.8.8", "8.8.4.4")));
    assert_eq!(DnsPreset::Quad9.servers(), Some(("9.9.9.9", "149.112.112.112")));
}