use image::{Rgba, RgbaImage};
use rustyshare::tools::{
    apply_effect_preset, combine_images, create_thumbnail_image, split_image_grid,
    CombineDirection, ImageEffectPreset,
};

#[test]
fn image_combiner_splitter_thumbnailer_and_effects_work() {
    let a = RgbaImage::from_pixel(100, 60, Rgba([200, 40, 40, 255]));
    let b = RgbaImage::from_pixel(80, 40, Rgba([40, 180, 220, 255]));

    let vert = combine_images(&[a.clone(), b.clone()], CombineDirection::Vertical, 10, [0, 0, 0, 255])
        .expect("combine vertical");
    assert_eq!(vert.dimensions(), (100, 110));

    let horiz = combine_images(&[a.clone(), b], CombineDirection::Horizontal, 5, [0, 0, 0, 255])
        .expect("combine horizontal");
    assert_eq!(horiz.dimensions(), (185, 60));

    let tiles = split_image_grid(&a, 2, 2);
    assert_eq!(tiles.len(), 4);
    assert_eq!(tiles[0].dimensions(), (50, 30));

    let thumb = create_thumbnail_image(&a, 50, 50);
    assert!(thumb.width() <= 50 && thumb.height() <= 50);

    let preset = ImageEffectPreset {
        enabled: true,
        border_px: 2,
        border_color: [255, 255, 255, 255],
        padding_px: 12,
        shadow_px: 8,
        corner_radius_px: 6,
        max_width: 0,
    };
    let styled = apply_effect_preset(&a, &preset);
    assert_eq!(styled.dimensions(), (128, 88));
}