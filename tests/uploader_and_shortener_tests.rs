use rustyshare::config::HotkeyTaskOverride;
use rustyshare::uploader::crypto::{sha256_hex, sign_s3_v4_put};
use rustyshare::uploader::{
    extract_json_path, upload_file_with_settings, CustomHttpBodyMode, UploaderProvider,
    UploaderSettings, UrlShortenerProvider, UrlShortenerSettings, WatchFolderRule,
    WatchFolderTracker,
};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

#[test]
fn uploader_crypto_mock_http_shortener_watch_and_hotkey_overrides_work() {
    // 1. Official FIPS 180-4 SHA-256 vector + SigV4 header format
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let (auth, xdate, xsha) = sign_s3_v4_put(
        "example.s3.amazonaws.com",
        "/bucket/test.png",
        "us-east-1",
        "AKIAIOSFODNN7EXAMPLE",
        "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
        b"payload",
        "20261128T120000Z",
    );
    assert!(auth.starts_with("AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20261128/us-east-1/s3/aws4_request"));
    assert_eq!(xdate, "20261128T120000Z");
    assert_eq!(xsha.len(), 64);

    // 2. JSON dot-path extraction
    let sample_json: serde_json::Value = serde_json::json!({
        "data": { "link": "https://cdn.example.com/a.png" },
        "items": [{ "url": "https://short.example/1" }]
    });
    assert_eq!(
        extract_json_path(&sample_json, "data.link").as_deref(),
        Some("https://cdn.example.com/a.png")
    );
    assert_eq!(
        extract_json_path(&sample_json, "items.0.url").as_deref(),
        Some("https://short.example/1")
    );

    // 3. Mock HTTP server handling both custom file upload and custom URL shortener
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv_handle = thread::spawn(move || {
        for _ in 0..2 {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 8192];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let body = if req.starts_with("POST /upload") {
                    r#"{"data":{"url":"https://files.example.local/shot.png"}}"#
                } else {
                    r#"{"short":"https://sh.local/xyz"}"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        }
    });

    let tmp_dir = std::env::temp_dir().join("rustyshare_test_uploader_watch");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let sample_file = tmp_dir.join("shot.png");
    std::fs::write(&sample_file, b"PNGDATA").unwrap();

    let up_cfg = UploaderSettings {
        provider: UploaderProvider::CustomHttp,
        custom_url: format!("http://127.0.0.1:{port}/upload"),
        custom_method: "POST".to_string(),
        custom_body_mode: CustomHttpBodyMode::MultipartForm,
        custom_form_field: "image".to_string(),
        custom_json_path: "data.url".to_string(),
        ..UploaderSettings::default()
    };
    let short_cfg = UrlShortenerSettings {
        provider: UrlShortenerProvider::Custom,
        custom_url_template: format!("http://127.0.0.1:{port}/shorten?u={{url}}"),
        custom_json_path: "short".to_string(),
    };
    let outcome = upload_file_with_settings(&sample_file, &up_cfg, &short_cfg).unwrap();
    assert_eq!(outcome.direct_url, "https://files.example.local/shot.png");
    assert_eq!(outcome.shortened_url.as_deref(), Some("https://sh.local/xyz"));
    assert_eq!(outcome.final_url, "https://sh.local/xyz");
    let _ = srv_handle.join();

    // 4. WatchFolderTracker ignores pre-existing files and emits new stabilized files on 2nd poll
    let watch_dir = tmp_dir.join("watch");
    std::fs::create_dir_all(&watch_dir).unwrap();
    std::fs::write(watch_dir.join("existing.png"), b"OLD").unwrap();
    let rules = vec![WatchFolderRule {
        folder_path: watch_dir.clone(),
        ..WatchFolderRule::default()
    }];
    let mut tracker = WatchFolderTracker::new();
    assert!(tracker.poll_new_files(&rules).is_empty());

    let new_img = watch_dir.join("dropped.png");
    std::fs::write(&new_img, b"NEWIMAGE").unwrap();
    assert!(tracker.poll_new_files(&rules).is_empty());
    let hits = tracker.poll_new_files(&rules);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].file_path, new_img);

    // 5. HotkeyTaskOverride JSON roundtrip
    let ov = HotkeyTaskOverride {
        enabled: true,
        auto_upload: Some(true),
        external_cli_command: Some("echo \"%file%\"".to_string()),
        ..HotkeyTaskOverride::default()
    };
    let serialized = serde_json::to_string(&ov).unwrap();
    let decoded: HotkeyTaskOverride = serde_json::from_str(&serialized).unwrap();
    assert_eq!(ov, decoded);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}