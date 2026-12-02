use rustyshare::playback::{decode_video_first_frame, GifPlayer};
use rustyshare::recording::video_mp4::Mp4SinkWriter;
use rustyshare::recording::{convert_mp4_to_gif, trim_mp4_clip};

#[test]
fn trim_mp4_clip_and_convert_to_gif_produce_valid_outputs() {
    let tmp_dir = std::env::temp_dir().join("rustyshare_test_trim_gif");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    let src_mp4 = tmp_dir.join("source.mp4");
    let trimmed_mp4 = tmp_dir.join("trimmed.mp4");
    let exported_gif = tmp_dir.join("exported.gif");

    let width = 128u32;
    let height = 96u32;
    let fps = 10u32;
    let writer = Mp4SinkWriter::create(&src_mp4, width, height, fps, 1500, true).unwrap();

    let frame_dur_hns = 10_000_000i64 / fps as i64;
    let mut bgra = vec![0u8; (width * height * 4) as usize];
    for idx in 0..10 {
        for px in bgra.chunks_exact_mut(4) {
            px[0] = ((idx * 25) % 255) as u8;
            px[1] = 110;
            px[2] = 220u8.saturating_sub((idx * 20) as u8);
            px[3] = 255;
        }
        writer
            .write_video_frame(&bgra, (idx as i64) * frame_dur_hns, frame_dur_hns)
            .unwrap();
    }
    let pcm = vec![0i16; 1920];
    for a in 0..50 {
        writer.write_audio_pcm(&pcm, (a as i64) * 200_000, 200_000).unwrap();
    }
    writer.finalize().unwrap();
    assert!(src_mp4.exists());

    let trim_res = trim_mp4_clip(&src_mp4, &trimmed_mp4, 0.2, 0.8).unwrap();
    assert!(trimmed_mp4.exists());
    assert_eq!(trim_res.width, width);
    assert_eq!(trim_res.height, height);
    let (decoded_trim, _dur) = decode_video_first_frame(&trimmed_mp4).unwrap();
    assert_eq!(decoded_trim.width(), width);
    assert_eq!(decoded_trim.height(), height);

    let gif_res = convert_mp4_to_gif(&src_mp4, &exported_gif, 0.0, 0.6, 8, 0.5).unwrap();
    assert!(exported_gif.exists());
    assert_eq!(gif_res.width, 64);
    assert_eq!(gif_res.height, 48);
    let gif_player = GifPlayer::load(&exported_gif).unwrap();
    assert!(gif_player.frame_count() >= 2);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}