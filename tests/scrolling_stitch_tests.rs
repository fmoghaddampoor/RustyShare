use image::{Rgba, RgbaImage};
use rustyshare::capture::stitch_vertical_frames;

#[test]
fn stitch_vertical_frames_merges_overlapping_scroll_slices_cleanly() {
    let w = 80u32;
    let total_h = 180u32;
    let mut full = RgbaImage::new(w, total_h);
    for y in 0..total_h {
        for x in 0..w {
            let r = ((y * 3 + x) % 251) as u8;
            let g = ((y * 7 + x * 2) % 241) as u8;
            let b = ((y * 11) % 239) as u8;
            full.put_pixel(x, y, Rgba([r, g, b, 255]));
        }
    }

    // Frame 1: rows 0..100, Frame 2: rows 60..160 (40px overlap, well above bottom padding)
    let f1 = image::imageops::crop_imm(&full, 0, 0, w, 100).to_image();
    let f2 = image::imageops::crop_imm(&full, 0, 50, w, 100).to_image();
    let stitched = stitch_vertical_frames(&[f1, f2]);

    assert_eq!(stitched.width(), w);
    assert!(stitched.height() >= 135 && stitched.height() <= 165);
}