use image::{ImageBuffer, Rgba};
use rustyshare::capture::CaptureRect;
use rustyshare::config::WebcamCorner;
use rustyshare::playback::AudioPlayer;
use rustyshare::recording::audio_only::{write_pcm_i16_m4a, write_pcm_i16_wav};
use rustyshare::recording::{
    paint_webcam_pip_on_bgra_bottom_up, InputOverlayTracker, LiveDrawingStroke,
};

#[test]
fn audio_only_wav_m4a_and_video_overlays_work_cleanly() {
    let tmp_dir = std::env::temp_dir().join("rustyshare_test_audio_overlays");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    // Generate 0.25s sine wave at 48kHz stereo
    let mut pcm = Vec::with_capacity(48_000 / 2);
    for i in 0..12_000 {
        let val = ((i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 12000.0) as i16;
        pcm.push(val);
        pcm.push(val);
    }

    let wav_path = tmp_dir.join("test_audio.wav");
    write_pcm_i16_wav(&wav_path, &pcm, 48_000, 2).unwrap();
    let wav_bytes = std::fs::read(&wav_path).unwrap();
    assert_eq!(&wav_bytes[0..4], b"RIFF");
    assert_eq!(&wav_bytes[8..12], b"WAVE");

    let m4a_path = tmp_dir.join("test_audio.m4a");
    write_pcm_i16_m4a(&m4a_path, &pcm).unwrap();
    assert!(std::fs::metadata(&m4a_path).unwrap().len() > 256);

    let player = AudioPlayer::open(&wav_path).unwrap();
    assert!(player.duration_secs() >= 0.2);
    assert_eq!(player.waveform_peaks().len(), 64);
    drop(player);

    // Verify click ripple, keystroke HUD pill, live ink stroke, and webcam PiP compositing
    let rect = CaptureRect {
        x: 100,
        y: 100,
        width: 320,
        height: 240,
    };
    let mut bgra = vec![20u8; (rect.width * rect.height * 4) as usize];
    let mut tracker = InputOverlayTracker::new();
    tracker.push_click(180, 160, [250, 204, 21, 235]);
    tracker.set_key_label("CTRL+S");
    let strokes = vec![LiveDrawingStroke {
        points: vec![(120, 120), (220, 180)],
        color_rgba: [239, 68, 68, 255],
        thickness: 4.0,
    }];
    tracker.paint_on_bgra_bottom_up(&mut bgra, rect, true, true, &strokes);

    let cam_img = ImageBuffer::from_pixel(64, 48, Rgba([40, 180, 99, 255]));
    paint_webcam_pip_on_bgra_bottom_up(&mut bgra, rect, &cam_img, WebcamCorner::BottomRight, 96);

    assert!(bgra.iter().any(|&b| b != 20));
    let _ = std::fs::remove_dir_all(&tmp_dir);
}