use image::{Rgba, RgbaImage};
use rustyshare::audio::sounds::{build_error_wav, build_upload_done_wav};
use rustyshare::capture::{
    stitch_horizontal_frames, CaptureRect, ScrollMethod, ScrollingOptions,
};
use rustyshare::config::{FfmpegVideoCodec, ScrollMethodSetting, VideoContainer, VideoSettings};
use rustyshare::recording::build_ffmpeg_record_args;
use std::path::Path;

#[test]
fn ffmpeg_record_args_codecs_mkv_and_wav_cues() {
    let rect = CaptureRect::new(15, 25, 1281, 721);
    for &codec in FfmpegVideoCodec::all() {
        let mut cfg = VideoSettings {
            fps: 60,
            ffmpeg_use_for_recording: true,
            ffmpeg_codec: codec,
            ffmpeg_crf: 21,
            ffmpeg_preset: "faster".to_string(),
            container: VideoContainer::Mkv,
            ..VideoSettings::default()
        };
        if codec == FfmpegVideoCodec::Vp9 {
            cfg.container = VideoContainer::Webm;
        }
        let args = build_ffmpeg_record_args(rect, Path::new("C:\\Temp\\clip.mkv"), &cfg);
        assert!(args.iter().any(|a| a == codec.ffmpeg_name()));
        assert!(args.iter().any(|a| a == "1280x720"));
        assert!(args.iter().any(|a| a == "gdigrab"));
    }

    assert_eq!(VideoContainer::Mkv.extension(), "mkv");
    assert_eq!(VideoContainer::Mkv.label(), "MKV");

    for wav in [build_upload_done_wav(), build_error_wav()] {
        assert!(wav.len() > 44);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
    }
}

#[test]
fn horizontal_scrolling_stitch_and_options_conversion() {
    let mut left = RgbaImage::new(60, 40);
    let mut right = RgbaImage::new(60, 40);
    // Distinct striped pattern on columns 0..80 so the 40..60 region matches 0..20 in `right`.
    for y in 0..40u32 {
        for x in 0..60u32 {
            let v1 = ((x * 7 + y * 3) % 251) as u8;
            left.put_pixel(x, y, Rgba([v1, (x * 4) as u8, 120, 255]));
            let gx = x + 40;
            let v2 = ((gx * 7 + y * 3) % 251) as u8;
            right.put_pixel(x, y, Rgba([v2, ((gx % 64) * 4) as u8, 120, 255]));
        }
    }
    let stitched = stitch_horizontal_frames(&[left, right]);
    assert!(stitched.width() > 60 && stitched.width() <= 120);
    assert_eq!(stitched.height(), 40);

    let opts = ScrollingOptions {
        method: ScrollMethodSetting::PageDown.to_scroll_method(),
        max_frames: 40,
        delay_ms: 200,
        horizontal: true,
        top_trim_px: 32,
        bottom_trim_px: 24,
        ..ScrollingOptions::default()
    };
    assert_eq!(opts.method, ScrollMethod::PageDown);
    assert!(opts.horizontal);
    assert_eq!(opts.top_trim_px, 32);
}
