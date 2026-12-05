use rustyshare::audio::AUDIO_SAMPLE_RATE;
use rustyshare::playback::{extract_video_audio_waveform, VideoPlayer};
use rustyshare::recording::video_mp4::Mp4SinkWriter;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};
use uuid::Uuid;

fn write_test_mp4(path: &Path, include_audio: bool, tone_first_half_only: bool) {
    let width = 128u32;
    let height = 96u32;
    let fps = 30u32;
    let writer = Mp4SinkWriter::create(path, width, height, fps, 1200, include_audio).unwrap();
    let frame_bgra = vec![96u8; (width * height * 4) as usize];
    let frame_dur_hns = 10_000_000i64 / (fps as i64);
    for idx in 0..60i64 {
        writer
            .write_video_frame(&frame_bgra, idx * frame_dur_hns, frame_dur_hns)
            .unwrap();
    }

    if include_audio {
        let chunk_frames = (AUDIO_SAMPLE_RATE / 50) as usize;
        let mut pcm = vec![0i16; chunk_frames * 2];
        for chunk_idx in 0..100i64 {
            let silent = tone_first_half_only && chunk_idx >= 50;
            for i in 0..chunk_frames {
                let s = if silent {
                    0
                } else {
                    let t = ((chunk_idx as usize * chunk_frames + i) as f32)
                        / (AUDIO_SAMPLE_RATE as f32);
                    ((t * 440.0 * std::f32::consts::TAU).sin() * 14_000.0) as i16
                };
                pcm[i * 2] = s;
                pcm[i * 2 + 1] = s;
            }
            writer
                .write_audio_pcm(&pcm, chunk_idx * 200_000, 200_000)
                .unwrap();
        }
    }

    writer.finalize().unwrap();
}

#[test]
fn extract_video_waveform_distinguishes_audible_segment_from_silence() {
    let temp_dir = std::env::temp_dir().join(format!("rustyshare_wf_{}", Uuid::new_v4()));
    fs::create_dir_all(&temp_dir).unwrap();
    let mp4_path = temp_dir.join("half_tone.mp4");
    write_test_mp4(&mp4_path, true, true);

    let wf = extract_video_audio_waveform(&mp4_path, 64).unwrap();
    assert!(wf.has_audio_stream);
    assert!(wf.has_audible_sound);
    assert_eq!(wf.peaks.len(), 64);
    assert!(wf.peak_level > 0.15, "peak_level was {}", wf.peak_level);

    let first_half_max = wf.peaks[4..24].iter().copied().fold(0.0f32, f32::max);
    let silent_tail_max = wf.peaks[42..60].iter().copied().fold(0.0f32, f32::max);
    assert!(
        first_half_max > 0.15,
        "Expected audible tone in first half, got {first_half_max}"
    );
    assert!(
        silent_tail_max < 0.03,
        "Expected near-silence in second half, got {silent_tail_max}"
    );

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn video_player_reports_waveform_for_audio_and_no_audio_streams() {
    let temp_dir = std::env::temp_dir().join(format!("rustyshare_wf_player_{}", Uuid::new_v4()));
    fs::create_dir_all(&temp_dir).unwrap();

    let with_audio_path = temp_dir.join("with_audio.mp4");
    write_test_mp4(&with_audio_path, true, false);
    let player = VideoPlayer::open(&with_audio_path).unwrap();
    assert!(player.has_audio());
    player.set_muted(true);

    let deadline = Instant::now() + Duration::from_secs(4);
    let mut snapshot = None;
    while Instant::now() < deadline {
        if let Some(wf) = player.waveform_snapshot() {
            snapshot = Some(wf);
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let wf = snapshot.expect("waveform scan did not finish in time");
    assert!(wf.has_audio_stream);
    assert!(wf.has_audible_sound);
    assert!(player.live_audio_level() >= 0.0);
    drop(player);

    let silent_video_path = temp_dir.join("no_audio.mp4");
    write_test_mp4(&silent_video_path, false, false);
    let silent_player = VideoPlayer::open(&silent_video_path).unwrap();
    assert!(!silent_player.has_audio());
    let no_audio_wf = silent_player
        .waveform_snapshot()
        .expect("video without audio should populate empty waveform immediately");
    assert!(!no_audio_wf.has_audio_stream);
    assert!(!no_audio_wf.has_audible_sound);
    drop(silent_player);

    let _ = fs::remove_dir_all(&temp_dir);
}