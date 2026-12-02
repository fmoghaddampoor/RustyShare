pub mod clipboard;
pub mod monitors;
pub mod screen;
pub mod scrolling;

pub use clipboard::{copy_image_to_clipboard, copy_text_to_clipboard, read_image_from_clipboard};
pub use monitors::{
    enumerate_monitors, enumerate_visible_windows, get_active_window_rect, get_cursor_screen_pos,
    get_foreground_window_meta, get_primary_monitor_rect, get_virtual_screen_rect, CaptureRect,
    MonitorInfo, WindowInfo,
};
pub use screen::{
    capture_active_window, capture_monitor, capture_primary_monitor, capture_rect,
    capture_virtual_screen, generate_thumbnail, save_image_to_file, CapturedFrame,
    GdiRegionCapturer,
};
pub use scrolling::{
    capture_scrolling_region_async, stitch_vertical_frames, ScrollingCaptureUpdate,
};