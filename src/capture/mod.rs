pub mod clipboard;
pub mod dxgi;
pub mod monitors;
pub mod screen;
pub mod scrolling;

pub use clipboard::{
    copy_image_to_clipboard, copy_text_to_clipboard, read_image_from_clipboard,
    read_text_from_clipboard,
};
pub use dxgi::{draw_cursor_onto_rgba, DxgiRegionCapturer, ScreenRegionCapturer};
pub use monitors::{
    enumerate_detailed_windows, enumerate_monitors, enumerate_visible_windows,
    get_active_window_rect, get_child_control_rect_at, get_cursor_screen_pos,
    get_foreground_window_meta, get_primary_monitor_rect, get_virtual_screen_rect, CaptureRect,
    DetailedWindowInfo, MonitorInfo, WindowInfo,
};
pub use screen::{
    capture_active_window, capture_monitor, capture_primary_monitor, capture_rect,
    capture_virtual_screen, generate_thumbnail, save_image_to_file, save_image_with_options,
    CapturedFrame, GdiRegionCapturer,
};
pub use scrolling::{
    capture_scrolling_region_async, capture_scrolling_region_with_options,
    stitch_horizontal_frames, stitch_vertical_frames, ScrollMethod, ScrollingCaptureUpdate,
    ScrollingOptions,
};