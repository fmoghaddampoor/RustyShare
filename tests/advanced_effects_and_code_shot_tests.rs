use image::{Rgba, RgbaImage};
use rustyshare::config::{CustomThemeColors, ThemeMode};
use rustyshare::editor::{Annotation, EditorDocument, FontFamilyChoice};
use rustyshare::tools::{
    apply_effect_layer, render_code_snippet_image, ImageEffectLayer, WatermarkCorner,
};
use rustyshare::ui::{rgba_u8, AppPalette};

fn rgba_bytes(color: gpui::Rgba) -> [u8; 4] {
    [
        (color.r * 255.0).round() as u8,
        (color.g * 255.0).round() as u8,
        (color.b * 255.0).round() as u8,
        (color.a * 255.0).round() as u8,
    ]
}
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn all_11_new_sharex_effect_layers_render_valid_outputs() {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let logo_path = std::env::temp_dir().join(format!("rustyshare_logo_{ts}.png"));
    let logo = RgbaImage::from_pixel(16, 16, Rgba([255, 80, 40, 255]));
    logo.save(&logo_path).expect("save temp logo");

    let base = RgbaImage::from_fn(96, 64, |x, y| {
        Rgba([(x * 2) as u8, (y * 3) as u8, 160, 255])
    });

    let layers = vec![
        ImageEffectLayer::Colorize {
            color: [37, 99, 235, 255],
            strength: 0.45,
        },
        ImageEffectLayer::HueSaturation {
            hue_deg: 40.0,
            saturation_pct: 20.0,
            lightness_pct: 5.0,
        },
        ImageEffectLayer::Gamma { gamma: 1.4 },
        ImageEffectLayer::Pixelate { block_size: 8 },
        ImageEffectLayer::Outline {
            thickness: 3,
            color: [239, 68, 68, 255],
        },
        ImageEffectLayer::Skew {
            horiz_deg: 10.0,
            vert_deg: 2.0,
            bg: [0, 0, 0, 0],
        },
        ImageEffectLayer::Polaroid {
            caption: "Sprint Review".to_string(),
            border_px: 10,
            bottom_px: 30,
        },
        ImageEffectLayer::Slice {
            min_slice_px: 4,
            max_shift_px: 10,
        },
        ImageEffectLayer::Checkerboard {
            tile_px: 12,
            color_a: [240, 240, 240, 255],
            color_b: [195, 195, 195, 255],
        },
        ImageEffectLayer::CanvasResize {
            width: 140,
            height: 110,
            anchor: WatermarkCorner::BottomRight,
            bg: [18, 20, 28, 255],
        },
        ImageEffectLayer::ImageWatermark {
            image_path: logo_path.clone(),
            scale_pct: 20,
            opacity: 200,
            corner: WatermarkCorner::TopLeft,
            margin: 6,
        },
    ];

    for layer in &layers {
        let out = apply_effect_layer(&base, layer);
        assert!(out.width() >= 96, "unexpected width for {}", layer.label());
        assert!(out.height() >= 64, "unexpected height for {}", layer.label());
    }

    let resized = apply_effect_layer(&base, &layers[9]);
    assert_eq!(resized.dimensions(), (140, 110));

    let polaroid = apply_effect_layer(&base, &layers[6]);
    assert_eq!(polaroid.dimensions(), (116, 104));

    let _ = fs::remove_file(&logo_path);
}

#[test]
fn code_shot_custom_theme_fonts_and_undo_history() {
    let snippet = "pub fn greet(name: &str) -> String {\n    format!(\"Hello, {name}!\")\n}";
    let dark_img = render_code_snippet_image(snippet, "greet.rs", true);
    let light_img = render_code_snippet_image(snippet, "greet.rs", false);
    assert!(dark_img.width() > 200 && dark_img.height() > 100);
    assert_ne!(dark_img.get_pixel(4, 4), light_img.get_pixel(4, 4));

    let disabled_custom = CustomThemeColors {
        enabled: false,
        accent: [255, 0, 128],
        ..CustomThemeColors::default()
    };
    let default_pal = AppPalette::for_mode_with_custom(ThemeMode::Dark, Some(&disabled_custom));
    assert_ne!(rgba_bytes(default_pal.accent), [255, 0, 128, 255]);

    let enabled_custom = CustomThemeColors {
        enabled: true,
        accent: [220, 38, 38],
        window_bg: [12, 14, 18],
        ..CustomThemeColors::default()
    };
    let custom_pal = AppPalette::for_mode_with_custom(ThemeMode::Dark, Some(&enabled_custom));
    assert_eq!(rgba_bytes(custom_pal.accent), rgba_bytes(rgba_u8(220, 38, 38, 255)));
    assert_eq!(rgba_bytes(custom_pal.window_bg), rgba_bytes(rgba_u8(12, 14, 18, 255)));

    for (legacy, fallback) in [
        ("segoe_ui", FontFamilyChoice::Inter),
        ("arial", FontFamilyChoice::Inter),
        ("consolas", FontFamilyChoice::RobotoMono),
        ("georgia", FontFamilyChoice::SourceSerif4),
    ] {
        assert_eq!(
            serde_json::from_value::<FontFamilyChoice>(serde_json::json!(legacy)).unwrap(),
            fallback
        );
    }

    let base = RgbaImage::from_pixel(320, 200, Rgba([20, 25, 35, 255]));
    let mut doc = EditorDocument::new(base);
    doc.push_annotation(Annotation::StyledText {
        x: 32.0,
        y: 48.0,
        text: "API v0.3.0".to_string(),
        color: [255, 255, 255, 255],
        font_size: 20.0,
        background_color: None,
        font_family: FontFamilyChoice::default(),
        bold: false,
        italic: false,
        drop_shadow: true,
        custom_font_name: Some("Legacy Windows font".into()),
    });
    assert_eq!(doc.undo_history_summary().len(), 1);
    assert_eq!(doc.redo_count(), 0);
    assert!(doc.undo());
    assert_eq!(doc.redo_count(), 1);
}
