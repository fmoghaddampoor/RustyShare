use image::{Rgba, RgbaImage};
use rustyshare::capture::{
    enumerate_detailed_windows, get_primary_monitor_rect, CaptureRect, ScreenRegionCapturer,
    ScrollMethod, ScrollingOptions,
};
use rustyshare::ui::capture_overlay::{bounding_rect_from_points, mask_image_to_shape, RegionShape};

#[test]
fn screen_capturer_gdi_fallback_captures_non_empty_frame() {
    assert!(ScreenRegionCapturer::new(CaptureRect::new(0, 0, 0, 0), false).is_err());

    let mon = get_primary_monitor_rect();
    let rect = CaptureRect::new(mon.x, mon.y, 64, 48);
    let mut cap = ScreenRegionCapturer::new(rect, false).expect("GDI capturer");
    assert!(!cap.is_dxgi());
    match cap.capture_bgra_bottom_up() {
        Ok(bgra) => assert_eq!(bgra.len(), 64 * 48 * 4),
        Err(err) => assert!(
            err.contains("BitBlt"),
            "unexpected capture error outside BitBlt headless restriction: {err}"
        ),
    }

    assert!(ScreenRegionCapturer::new(rect, true).is_ok());
}

#[test]
fn non_rectangular_masks_and_bounding_box_work() {
    let poly = vec![[10.0, 10.0], [50.0, 10.0], [30.0, 50.0]];
    let bbox = bounding_rect_from_points(&poly, 100, 200).expect("bbox");
    assert_eq!(bbox.x, 110);
    assert_eq!(bbox.y, 210);
    assert_eq!(bbox.width, 40);
    assert_eq!(bbox.height, 40);

    let mut ellipse_img = RgbaImage::from_pixel(40, 40, Rgba([255, 0, 0, 255]));
    mask_image_to_shape(&mut ellipse_img, RegionShape::Ellipse, &[]);
    // Corner pixel is outside ellipse -> alpha 0; center pixel stays opaque
    assert_eq!(ellipse_img.get_pixel(0, 0).0[3], 0);
    assert_eq!(ellipse_img.get_pixel(20, 20).0[3], 255);

    let mut poly_img = RgbaImage::from_pixel(40, 40, Rgba([0, 255, 0, 255]));
    let triangle_local = vec![[20.0, 2.0], [38.0, 38.0], [2.0, 38.0]];
    mask_image_to_shape(&mut poly_img, RegionShape::Polygon, &triangle_local);
    assert_eq!(poly_img.get_pixel(1, 1).0[3], 0);
    assert_eq!(poly_img.get_pixel(20, 25).0[3], 255);
}

#[test]
fn scrolling_options_and_detailed_window_enum_work() {
    let opts = ScrollingOptions::default();
    assert_eq!(opts.method, ScrollMethod::MouseWheel);
    assert!(opts.max_frames >= 10);

    let windows = enumerate_detailed_windows(None);
    for w in &windows {
        assert!(w.rect.width > 0);
        assert!(w.rect.height > 0);
    }
}