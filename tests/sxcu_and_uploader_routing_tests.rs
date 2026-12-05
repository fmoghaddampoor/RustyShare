use rustyshare::config::UrlCopyFormat;
use rustyshare::uploader::http_client::HttpResponse;
use rustyshare::uploader::{
    evaluate_sxcu_expression, format_uploaded_url, parse_sxcu_json, resolve_provider_for_kind,
    serialize_sxcu_json, upload_file_for_kind, UploadContentKind, UploaderProvider,
    UploaderSettings, UrlShortenerSettings,
};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

#[test]
fn sxcu_parse_serialize_and_expression_evaluation_work() {
    let raw = r#"{
        "Version": "16.0.0",
        "Name": "MockHost",
        "DestinationType": "ImageUploader, TextUploader",
        "RequestMethod": "POST",
        "RequestURL": "https://example.test/upload",
        "Body": "MultipartFormData",
        "FileFormName": "file",
        "URL": "https://cdn.example/$json:data.id$.png",
        "ThumbnailURL": "$header:X-Thumb-Url$",
        "DeletionURL": "$regex:\"del\":\"([^\"]+)\"|1$"
    }"#;
    let parsed = parse_sxcu_json(raw).expect("parse sxcu");
    assert_eq!(parsed.name, "MockHost");
    assert_eq!(parsed.file_form_name, "file");

    let serialized = serialize_sxcu_json(&parsed).expect("serialize sxcu");
    let reparsed = parse_sxcu_json(&serialized).expect("reparse");
    assert_eq!(reparsed, parsed);

    let resp = HttpResponse {
        status: 200,
        headers: vec![("X-Thumb-Url".to_string(), "https://cdn.example/t.png".to_string())],
        body: br#"{"data":{"id":"abc123"},"del":"https://cdn.example/del/abc123"}"#.to_vec(),
    };
    assert_eq!(
        evaluate_sxcu_expression(&parsed.url, &resp, "shot.png"),
        "https://cdn.example/abc123.png"
    );
    assert_eq!(
        evaluate_sxcu_expression(&parsed.thumbnail_url, &resp, "shot.png"),
        "https://cdn.example/t.png"
    );
    assert_eq!(
        evaluate_sxcu_expression(&parsed.deletion_url, &resp, "shot.png"),
        "https://cdn.example/del/abc123"
    );
    assert_eq!(evaluate_sxcu_expression("$filename$", &resp, "shot.png"), "shot.png");
    assert!(evaluate_sxcu_expression("$response$", &resp, "shot.png").contains("abc123"));
}

#[test]
fn uploader_routing_formatting_and_mock_http_sxcu_and_discord() {
    assert_eq!(
        format_uploaded_url("https://img.test/a.png", "a.png", UrlCopyFormat::RawUrl),
        "https://img.test/a.png"
    );
    assert_eq!(
        format_uploaded_url("https://img.test/a.png", "a.png", UrlCopyFormat::Markdown),
        "![a.png](https://img.test/a.png)"
    );
    assert_eq!(
        format_uploaded_url("https://img.test/a.png", "a.png", UrlCopyFormat::Html),
        "<img src=\"https://img.test/a.png\" alt=\"a.png\" />"
    );
    assert_eq!(
        format_uploaded_url("https://img.test/a.png", "a.png", UrlCopyFormat::BbCode),
        "[img]https://img.test/a.png[/img]"
    );

    let mut cfg = UploaderSettings::default();
    cfg.provider = UploaderProvider::Imgur;
    cfg.text_provider = Some(UploaderProvider::GitHubGist);
    cfg.file_provider = Some(UploaderProvider::S3Compatible);
    assert_eq!(resolve_provider_for_kind(&cfg, UploadContentKind::Image), UploaderProvider::Imgur);
    assert_eq!(resolve_provider_for_kind(&cfg, UploadContentKind::Text), UploaderProvider::GitHubGist);
    assert_eq!(resolve_provider_for_kind(&cfg, UploadContentKind::File), UploaderProvider::S3Compatible);

    // Local mock HTTP server testing real SxcuCustom and DiscordWebhook HTTP requests
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
    let addr = listener.local_addr().expect("addr");
    let handle = thread::spawn(move || {
        for i in 0..2 {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let body = if i == 0 {
                r#"{"url":"https://mock.cdn/sxcu_shot.png","del":"https://mock.cdn/del/1"}"#
            } else {
                r#"{"attachments":[{"url":"https://cdn.discordapp.com/attachments/1/2/shot.png"}]}"#
            };
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });

    let tmp = std::env::temp_dir().join(format!("rustyshare_up_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp).expect("mkdir");
    let sample_file = tmp.join("test.png");
    fs::write(&sample_file, b"PNGDATA").expect("write");

    let mut sxcu = parse_sxcu_json(&format!(
        r#"{{"Name":"LocalTest","RequestURL":"http://{addr}/up","URL":"$json:url$","DeletionURL":"$json:del$"}}"#
    ))
    .expect("sxcu");
    sxcu.file_form_name = "file".to_string();

    let mut up_cfg = UploaderSettings::default();
    up_cfg.provider = UploaderProvider::SxcuCustom;
    up_cfg.sxcu_profiles.push(sxcu);
    up_cfg.active_sxcu_name = "LocalTest".to_string();

    let outcome1 = upload_file_for_kind(
        &sample_file,
        UploadContentKind::Image,
        &up_cfg,
        &UrlShortenerSettings::default(),
    )
    .expect("sxcu upload");
    assert_eq!(outcome1.final_url, "https://mock.cdn/sxcu_shot.png");
    assert_eq!(outcome1.deletion_url.as_deref(), Some("https://mock.cdn/del/1"));

    up_cfg.provider = UploaderProvider::DiscordWebhook;
    up_cfg.discord_webhook_url = format!("http://{addr}/webhook");
    let outcome2 = upload_file_for_kind(
        &sample_file,
        UploadContentKind::Image,
        &up_cfg,
        &UrlShortenerSettings::default(),
    )
    .expect("discord upload");
    assert_eq!(
        outcome2.final_url,
        "https://cdn.discordapp.com/attachments/1/2/shot.png"
    );

    let _ = handle.join();
    let _ = fs::remove_dir_all(&tmp);
}