use chrono::{Local, TimeZone};
use rustyshare::config::{expand_filename_template, AppSettings, FilenameContext};

#[test]
fn filename_template_expands_sharex_tokens_and_sanitizes_chars() {
    let dt = Local.with_ymd_and_hms(2026, 11, 28, 9, 15, 30).unwrap();
    let ctx = FilenameContext {
        window_title: Some("Release Notes: v0.1.5 / Docs*".to_string()),
        process_name: Some("chrome".to_string()),
        width: 1920,
        height: 1080,
    };
    let expanded = expand_filename_template("RS_%Y-%m-%d_%pn_%t_%widthx%height_%i", dt, &ctx, 7);
    assert!(expanded.contains("2026-11-28"));
    assert!(expanded.contains("chrome"));
    assert!(expanded.contains("1920x1080"));
    assert!(expanded.contains("0007"));
    assert!(!expanded.contains(':'));
    assert!(!expanded.contains('*'));
    assert!(!expanded.contains('/'));
}

#[test]
fn filename_metadata_is_literal_and_invalid_date_formats_are_handled() {
    let dt = Local.with_ymd_and_hms(2026, 11, 28, 9, 15, 30).unwrap();
    let ctx = FilenameContext {
        window_title: Some("100% done %i %Y".into()),
        ..Default::default()
    };
    assert_eq!(
        expand_filename_template("%t_%%pn_%i", dt, &ctx, 7),
        "100% done %i %Y_%pn_0007"
    );
    assert_eq!(
        expand_filename_template("partial_%Q", dt, &ctx, 7),
        "RustyShare_2026-11-28_09-15-30_0007"
    );
    let settings = AppSettings {
        subfolder_template: "%Q".into(),
        ..Default::default()
    };
    assert!(settings
        .generate_output_path("png")
        .unwrap_err()
        .contains("subfolder template"));
}
