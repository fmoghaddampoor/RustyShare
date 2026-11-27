use rustyshare::audio::AUDIO_SAMPLE_RATE;
use rustyshare::playback::decode_video_first_frame;
use rustyshare::recording::video_mp4::Mp4SinkWriter;
use std::fs;
use uuid::Uuid;

#[test]
fn mp4_sink_writer_and_source_reader_preserve_orientation_and_audio() {
    let temp_dir = std::env::temp_dir().join(format!("rustyshare_mp4_{}", Uuid::new_v4()));
    fs::create_dir_all(&temp_dir).unwrap();
    let mp4_path = temp_dir.join("test_video.mp4");

    let width = 128u32;
    let height = 96u32;
    let fps = 30u32;
    let writer = Mp4SinkWriter::create(&mp4_path, width, height, fps, 2000, true).unwrap();

    // Bottom-up BGRA buffer: bottom rows (0..48 in buffer = bottom of image) BLUE,
    // top rows (48..96 in buffer = top of image) RED.
    let stride = (width * 4) as usize;
    let mut bgra_bottom_up = vec![0u8; stride * (height as usize)];
    for buf_row in 0..(height as usize) {
        let is_top_half_of_image = buf_row >= (height as usize / 2);
        for x in 0..(width as usize) {
            let off = buf_row * stride + x * 4;
            if is_top_half_of_image {
                // Red in BGRA
                bgra_bottom_up[off] = 0;
                bgra_bottom_up[off + 1] = 0;
                bgra_bottom_up[off + 2] = 255;
                bgra_bottom_up[off + 3] = 255;
            } else {
                // Blue in BGRA
                bgra_bottom_up[off] = 255;
                bgra_bottom_up[off + 1] = 0;
                bgra_bottom_up[off + 2] = 0;
                bgra_bottom_up[off + 3] = 255;
            }
        }
    }

    // 10 frames (~0.33s) + 440Hz PCM stereo audio chunks
    let frame_dur_hns = 10_000_000i64 / (fps as i64);
    for idx in 0..10i64 {
        writer
            .write_video_frame(&bgra_bottom_up, idx * frame_dur_hns, frame_dur_hns)
            .unwrap();
    }

    let chunk_frames = (AUDIO_SAMPLE_RATE / 50) as usize;
    let mut pcm = vec![0i16; chunk_frames * 2];
    for chunk_idx in 0..16i64 {
        for i in 0..chunk_frames {
            let t = ((chunk_idx as usize * chunk_frames + i) as f32) / (AUDIO_SAMPLE_RATE as f32);
            let sample = ((t * 440.0 * std::f32::consts::TAU).sin() * 8000.0) as i16;
            pcm[i * 2] = sample;
            pcm[i * 2 + 1] = sample;
        }
        writer
            .write_audio_pcm(&pcm, chunk_idx * 200_000, 200_000)
            .unwrap();
    }

    writer.finalize().unwrap();

    let file_bytes = fs::read(&mp4_path).unwrap();
    assert!(file_bytes.len() > 1000);
    assert!(file_bytes.windows(4).any(|w| w == b"ftyp"));

    let (decoded, duration_secs) = decode_video_first_frame(&mp4_path).unwrap();
    assert_eq!(decoded.width(), width);
    assert_eq!(decoded.height(), height);
    assert!(duration_secs > 0.1);

    // Top pixel must be RED, bottom pixel must be BLUE (proving right-side-up orientation)
    let top_px = decoded.get_pixel(64, 16).0;
    let bottom_px = decoded.get_pixel(64, 80).0;
    assert!(
        top_px[0] > 180 && top_px[2] < 80,
        "Expected top pixel RED, got {:?}",
        top_px
    );
    assert!(
        bottom_px[2] > 180 && bottom_px[0] < 80,
        "Expected bottom pixel BLUE, got {:?}",
        bottom_px
    );

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn mp4_sink_writer_encodes_1080p_with_short_audio_flush() {
    let temp_dir = std::env::temp_dir().join(format!("rustyshare_mp4_1080p_{}", Uuid::new_v4()));
    fs::create_dir_all(&temp_dir).unwrap();
    let mp4_path = temp_dir.join("test_1080p.mp4");

    let width = 1920u32;
    let height = 1080u32;
    let fps = 30u32;
    let writer = Mp4SinkWriter::create(&mp4_path, width, height, fps, 6000, true).unwrap();

    let bgra = vec![40u8; (width * height * 4) as usize];
    let frame_dur_hns = 10_000_000i64 / (fps as i64);
    for idx in 0..3i64 {
        writer
            .write_video_frame(&bgra, idx * frame_dur_hns, frame_dur_hns)
            .unwrap();
    }

    let chunk_frames = (AUDIO_SAMPLE_RATE / 50) as usize;
    let pcm = vec![0i16; chunk_frames * 2];
    for chunk_idx in 0..4i64 {
        writer
            .write_audio_pcm(&pcm, chunk_idx * 200_000, 200_000)
            .unwrap();
    }

    writer.finalize().unwrap();
    let bytes = fs::read(&mp4_path).unwrap();
    assert!(bytes.len() > 1000);
    let (decoded, _dur) = decode_video_first_frame(&mp4_path).unwrap();
    assert_eq!(decoded.width(), width);
    assert_eq!(decoded.height(), height);

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn mp4_non_multiple_of_16_dimensions_decode_cleanly() {
    let temp_dir = std::env::temp_dir().join(format!("rustyshare_mp4_1326_{}", Uuid::new_v4()));
    fs::create_dir_all(&temp_dir).unwrap();
    let mp4_path = temp_dir.join("test_1326x670.mp4");

    let width = 1326u32;
    let height = 670u32;
    let fps = 30u32;
    let writer = Mp4SinkWriter::create(&mp4_path, width, height, fps, 6000, true).unwrap();

    let stride = (width * 4) as usize;
    let mut bgra_bottom_up = vec![0u8; stride * (height as usize)];
    for buf_row in 0..(height as usize) {
        let is_top_half_of_image = buf_row >= (height as usize / 2);
        for x in 0..(width as usize) {
            let off = buf_row * stride + x * 4;
            if is_top_half_of_image {
                bgra_bottom_up[off + 2] = 255; // RED
                bgra_bottom_up[off + 3] = 255;
            } else {
                bgra_bottom_up[off] = 255; // BLUE
                bgra_bottom_up[off + 3] = 255;
            }
        }
    }

    let frame_dur_hns = 10_000_000i64 / (fps as i64);
    for idx in 0..4i64 {
        writer
            .write_video_frame(&bgra_bottom_up, idx * frame_dur_hns, frame_dur_hns)
            .unwrap();
    }

    let chunk_frames = (AUDIO_SAMPLE_RATE / 50) as usize;
    let pcm = vec![0i16; chunk_frames * 2];
    for chunk_idx in 0..4i64 {
        writer
            .write_audio_pcm(&pcm, chunk_idx * 200_000, 200_000)
            .unwrap();
    }

    writer.finalize().unwrap();
    let (decoded, _dur) = decode_video_first_frame(&mp4_path).unwrap();
    assert_eq!(decoded.width(), width);
    assert_eq!(decoded.height(), height);

    let top_px = decoded.get_pixel(660, 80).0;
    let bottom_px = decoded.get_pixel(660, 580).0;
    assert!(
        top_px[0] > 180 && top_px[2] < 80,
        "Expected top pixel RED on non-16-aligned MP4, got {:?}",
        top_px
    );
    assert!(
        bottom_px[2] > 180 && bottom_px[0] < 80,
        "Expected bottom pixel BLUE on non-16-aligned MP4, got {:?}",
        bottom_px
    );

    let _ = fs::remove_dir_all(&temp_dir);
}