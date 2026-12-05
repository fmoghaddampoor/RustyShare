use rustyshare::uploader::http_client::send_http_request_with_progress;
use rustyshare::uploader::{
    matches_glob_patterns, UploadQueueManager, UploadTaskStatus, WatchFolderRule,
    WatchFolderTracker,
};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir_for_test(tag: &str) -> PathBuf {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("rustyshare_queue_test_{tag}_{ts}"));
    let _ = fs::create_dir_all(&dir);
    dir
}

#[test]
fn upload_queue_lifecycle_cancel_retry_and_clear() {
    let dir = temp_dir_for_test("lifecycle");
    let shot = dir.join("Dashboard_Preview_1240.png");
    fs::write(&shot, vec![0x89u8; 4096]).expect("write test screenshot");

    let mut queue = UploadQueueManager::new();
    let (qid, bytes_sent, cancel_flag) =
        queue.enqueue("entry-841".to_string(), shot.clone(), "S3 / R2", true);
    assert_eq!(queue.active_count(), 1);
    assert!(!cancel_flag.load(Ordering::Relaxed));

    bytes_sent.store(2048, Ordering::Relaxed);
    let task = &queue.entries()[0];
    assert!((task.progress_fraction() - 0.5).abs() < 0.02);
    assert!(task.speed_kbps() > 0.0);

    // Pre-cancelled HTTP request rejects immediately before connecting.
    assert!(queue.cancel(&qid));
    assert_eq!(queue.active_count(), 1);
    assert_eq!(queue.entries()[0].status, UploadTaskStatus::Cancelling);
    assert!(queue.retry_payload(&qid).is_none());

    let cancel_err = send_http_request_with_progress(
        "POST",
        "https://example.invalid/upload",
        &[],
        b"payload",
        1000,
        None,
        Some(&cancel_flag),
    );
    assert!(cancel_err.is_err());
    queue.mark_failed(&qid, "Upload cancelled by user".to_string());
    assert_eq!(queue.active_count(), 0);
    assert_eq!(queue.entries()[0].status, UploadTaskStatus::Cancelled);

    let retry = queue.retry_payload(&qid);
    assert_eq!(retry, Some(("entry-841".to_string(), shot.clone(), true)));

    let (qid2, _b2, _c2) =
        queue.enqueue("entry-841".to_string(), shot.clone(), "S3 / R2", false);
    queue.mark_completed(
        &qid2,
        "https://cdn.example.com/shots/Dashboard_Preview_1240.png".to_string(),
        Some("https://cdn.example.com/delete/xyz".to_string()),
    );
    assert_eq!(queue.active_count(), 0);
    queue.clear_finished();
    assert!(queue.entries().is_empty());

    // Pre-cancelled AtomicBool directly works cleanly as well.
    let manual_cancel = AtomicBool::new(true);
    let cancelled = send_http_request_with_progress(
        "GET",
        "http://127.0.0.1:9/never",
        &[],
        &[],
        500,
        None,
        Some(&manual_cancel),
    );
    assert!(cancelled.is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn watch_folder_glob_patterns_and_move_delete_flags() {
    assert!(matches_glob_patterns("ScreenClip_01.png", "*.png;*.jpg"));
    assert!(matches_glob_patterns("ScreenClip_01.PNG", "*.png"));
    assert!(matches_glob_patterns("invoice_a.jpg", "invoice_?.jpg"));
    assert!(!matches_glob_patterns("notes.txt", "*.png;*.jpg;*.webp"));
    assert!(matches_glob_patterns("anything.bin", ""));

    let dir = temp_dir_for_test("watch_glob");
    let drop_dir = dir.join("inbox");
    let archive_dir = dir.join("uploaded");
    fs::create_dir_all(&drop_dir).expect("create watch inbox");

    let mut tracker = WatchFolderTracker::new();
    let rules = vec![WatchFolderRule {
        folder_path: drop_dir.clone(),
        enabled: true,
        auto_upload: true,
        copy_url: true,
        apply_effects: false,
        filter_glob: "*.png;*.jpg".to_string(),
        move_to_folder: Some(archive_dir.clone()),
        delete_after_upload: false,
        ..WatchFolderRule::default()
    }];

    // Baseline existing file + add two new files (1 matching, 1 filtered out).
    let existing = drop_dir.join("seed_existing.png");
    fs::write(&existing, b"png").expect("seed");
    assert!(tracker.poll_new_files(&rules).is_empty());

    let ignored = drop_dir.join("notes.tmp");
    let matched = drop_dir.join("Capture_Frame_042.png");
    fs::write(&ignored, b"tmp").expect("write ignored");
    fs::write(&matched, b"pngdata").expect("write matched");

    // First post-seed poll records initial size; second poll emits once byte size stabilizes.
    assert!(tracker.poll_new_files(&rules).is_empty());
    let hits = tracker.poll_new_files(&rules);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].file_path, matched);
    assert_eq!(hits[0].move_to_folder, Some(archive_dir));
    assert!(!hits[0].delete_after_upload);

    let _ = fs::remove_dir_all(&dir);
}
