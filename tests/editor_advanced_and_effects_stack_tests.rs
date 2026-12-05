use image::{Rgba, RgbaImage};
use rustyshare::editor::{
    format_step_value, rasterize_annotations, Annotation, CutoutStyle, EditorDocument,
    FontFamilyChoice, StepStyle, StickerKind,
};
use rustyshare::tools::{
    apply_effect_stack, ImageEffectLayer, ImageEffectPreset, NamedEffectPreset, WatermarkCorner,
};

#[test]
fn new_annotation_variants_and_step_styles_render_pixels() {
    assert_eq!(format_step_value(1, StepStyle::Numbers), "1");
    assert_eq!(format_step_value(1, StepStyle::UpperLetters), "A");
    assert_eq!(format_step_value(2, StepStyle::LowerLetters), "b");

    let base = RgbaImage::from_pixel(240, 180, Rgba([24, 28, 36, 255]));
    let anns = vec![
        Annotation::CurvedArrow {
            x1: 20.0,
            y1: 140.0,
            cx: 110.0,
            cy: 20.0,
            x2: 200.0,
            y2: 140.0,
            color: [255, 80, 40, 255],
            stroke_width: 4.0,
        },
        Annotation::Sticker {
            x: 60.0,
            y: 60.0,
            size: 28.0,
            kind: StickerKind::Star,
            color: [250, 204, 21, 255],
        },
        Annotation::StyledText {
            x: 40.0,
            y: 120.0,
            text: "Hi".to_string(),
            color: [255, 255, 255, 255],
            font_size: 20.0,
            background_color: Some([0, 0, 0, 180]),
            font_family: FontFamilyChoice::RobotoMono,
            bold: true,
            italic: true,
            drop_shadow: true,
            custom_font_name: None,
        },
        Annotation::StepLabel {
            x: 190.0,
            y: 50.0,
            label: format_step_value(1, StepStyle::UpperLetters),
            radius: 14.0,
            fill_color: [56, 189, 248, 255],
            text_color: [255, 255, 255, 255],
        },
    ];
    let rendered = rasterize_annotations(&base, &anns);
    let diff = rendered
        .pixels()
        .zip(base.pixels())
        .filter(|(a, b)| a.0 != b.0)
        .count();
    assert!(diff > 100);
}

#[test]
fn z_order_cutout_auto_crop_and_expand_canvas_work() {
    let mut base = RgbaImage::from_pixel(100, 100, Rgba([10, 20, 30, 255]));
    for y in 25..75 {
        for x in 25..75 {
            base.put_pixel(x, y, Rgba([220, 40, 40, 255]));
        }
    }
    let mut doc = EditorDocument::new(base);
    doc.push_annotation(Annotation::Rectangle {
        x: 10.0,
        y: 10.0,
        width: 30.0,
        height: 30.0,
        stroke_color: [255, 0, 0, 255],
        fill_color: None,
        stroke_width: 2.0,
    });
    doc.push_annotation(Annotation::StepLabel {
        x: 50.0,
        y: 50.0,
        label: "A".to_string(),
        radius: 12.0,
        fill_color: [0, 128, 255, 255],
        text_color: [255, 255, 255, 255],
    });
    assert_eq!(doc.selected_index, Some(1));
    assert!(doc.send_selected_to_back());
    assert!(matches!(doc.annotations[0], Annotation::StepLabel { .. }));
    assert!(doc.bring_selected_to_front());
    assert!(matches!(doc.annotations[1], Annotation::StepLabel { .. }));
    assert!(doc.move_selected_down());
    assert!(matches!(doc.annotations[0], Annotation::StepLabel { .. }));
    assert!(doc.move_selected_up());
    assert!(matches!(doc.annotations[1], Annotation::StepLabel { .. }));

    doc.expand_canvas(10, [0, 0, 0, 255]);
    assert_eq!(doc.base_image.width(), 120);
    assert_eq!(doc.base_image.height(), 120);
    if let Annotation::StepLabel { x, y, .. } = &doc.annotations[1] {
        assert_eq!((*x, *y), (60.0, 60.0));
    } else {
        panic!("expected StepLabel shifted cleanly");
    }

    doc.apply_cutout_styled(true, 40, 60, CutoutStyle::Zigzag);
    assert!(doc.base_image.height() < 120);

    let flat_base = {
        let mut img = RgbaImage::from_pixel(60, 60, Rgba([0, 0, 0, 255]));
        for y in 20..40 {
            for x in 20..40 {
                img.put_pixel(x, y, Rgba([255, 255, 255, 255]));
            }
        }
        img
    };
    let mut crop_doc = EditorDocument::new(flat_base);
    crop_doc.auto_crop(4);
    assert_eq!(crop_doc.base_image.width(), 20);
    assert_eq!(crop_doc.base_image.height(), 20);
}

#[test]
fn effect_stack_and_named_preset_json_roundtrip() {
    let img = RgbaImage::from_pixel(64, 48, Rgba([100, 150, 200, 255]));
    let layers = vec![
        ImageEffectLayer::BrightnessContrast {
            brightness: 20,
            contrast: 10.0,
        },
        ImageEffectLayer::TextWatermark {
            text: "ShareX".to_string(),
            font_size: 16.0,
            color: [255, 255, 255, 220],
            corner: WatermarkCorner::BottomRight,
            margin: 6,
        },
        ImageEffectLayer::GradientBackground {
            padding_px: 12,
            top_color: [30, 40, 80, 255],
            bottom_color: [10, 20, 40, 255],
        },
    ];
    let preset = NamedEffectPreset {
        name: "Blue Card".to_string(),
        base: ImageEffectPreset {
            enabled: false,
            border_px: 0,
            border_color: [0, 0, 0, 255],
            padding_px: 0,
            shadow_px: 0,
            corner_radius_px: 0,
            max_width: 0,
        },
        layers: layers.clone(),
    };

    let json = serde_json::to_string_pretty(&preset).expect("serialize preset");
    let decoded: NamedEffectPreset = serde_json::from_str(&json).expect("deserialize preset");
    assert_eq!(decoded.name, "Blue Card");
    assert_eq!(decoded.layers.len(), 3);

    let out = apply_effect_stack(&img, &decoded.base, &decoded.layers);
    assert_eq!(out.width(), 64 + 24);
    assert_eq!(out.height(), 48 + 24);
}
