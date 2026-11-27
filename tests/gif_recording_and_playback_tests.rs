use image::{Rgba, RgbaImage};
use rustyshare::playback::GifPlayer;
use rustyshare::recording::gif_recorder::encode_rgba_frames_to_gif;
use std::fs;
use uuid::Uuid;

#[test]
fn gif_encode_and_replay_preserves_frames_and_seek() {
    let temp_dir = std::env::temp_dir().join(format!("rustyshare_gif_{}", Uuid::new_v4()));
    fs::create_dir_all(&temp_dir).unwrap();
    let gif_path = temp_dir.join("test_anim.gif");

    let f0 = RgbaImage::from_pixel(64, 48, Rgba([220, 40, 40, 255]));
    let f1 = RgbaImage::from_pixel(64, 48, Rgba([40, 200, 60, 255]));
    let f2 = RgbaImage::from_pixel(64, 48, Rgba([40, 90, 230, 255]));
    encode_rgba_frames_to_gif(&gif_path, &[(f0, 10), (f1, 10), (f2, 10)], 10).unwrap();

    let mut player = GifPlayer::load(&gif_path).unwrap();
    assert_eq!(player.frame_count(), 3);
    assert_eq!(player.dimensions(), (64, 48));
    assert_eq!(player.current_frame_index(), 0);
    assert!(player.current_frame().get_pixel(10, 10).0[0] > 180);

    assert!(player.tick(0.11));
    assert_eq!(player.current_frame_index(), 1);
    assert!(player.current_frame().get_pixel(10, 10).0[1] > 160);

    player.seek_frame(2);
    assert_eq!(player.current_frame_index(), 2);
    assert!(player.current_frame().get_pixel(10, 10).0[2] > 180);

    let _ = fs::remove_dir_all(&temp_dir);
}