use image::{Rgba, RgbaImage};
use rustyshare::editor::{
    blur_region_patch, magnify_circle_patch, pixelate_region_patch, Annotation, EditorDocument,
};

#[test]
fn editor_new_tools_and_canvas_operations_preserve_validity() {
    let mut base = RgbaImage::from_pixel(120, 80, Rgba([32, 64, 96, 255]));
    for y in 20..60 {
        for x in 30..90 {
            base.put_pixel(x, y, Rgba([220, 180, 40, 255]));
        }
    }

    let blur_patch = blur_region_patch(&base, 25.0, 15.0, 40.0, 30.0, 6).expect("blur patch");
    assert_eq!(blur_patch.dimensions(), (40, 30));

    let pix_patch = pixelate_region_patch(&base, 25.0, 15.0, 40.0, 30.0, 8).expect("pixel patch");
    assert_eq!(pix_patch.dimensions(), (40, 30));

    let mag_patch = magnify_circle_patch(&base, 60.0, 40.0, 20.0, 2.0);
    assert_eq!(mag_patch.dimensions(), (41, 41));

    let mut doc = EditorDocument::new(base);
    let erased_color = doc.sample_smart_eraser_color(45, 35, 10, 10);
    doc.push_annotation(Annotation::Spotlight {
        x: 20.0,
        y: 10.0,
        width: 50.0,
        height: 40.0,
        dim_alpha: 160,
    });
    doc.push_annotation(Annotation::Magnifier {
        x: 60.0,
        y: 40.0,
        radius: 18.0,
        zoom: 2.0,
    });
    doc.push_annotation(Annotation::SmartEraser {
        x: 45.0,
        y: 35.0,
        width: 10.0,
        height: 10.0,
        fill_color: erased_color,
    });

    let flat = doc.render_flattened();
    assert_eq!(flat.dimensions(), (120, 80));

    doc.rotate_90_cw();
    assert_eq!(doc.base_image.dimensions(), (80, 120));
    assert!(doc.undo());
    assert_eq!(doc.base_image.dimensions(), (120, 80));

    doc.apply_cutout(true, 30, 45);
    assert_eq!(doc.base_image.height(), 65);

    doc.apply_border_and_shadow(10, 2, [255, 255, 255, 255], 6, [20, 20, 24, 255]);
    assert_eq!(doc.base_image.dimensions(), (144, 89));

    doc.apply_watermark("RustyShare", 14.0, [255, 255, 255, 220]);
    assert_eq!(doc.base_image.dimensions(), (144, 89));
}