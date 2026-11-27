pub mod about_dialog;
pub mod capture_overlay;
pub mod editor_canvas;
pub mod history_view;
pub mod home_view;
pub mod hotkeys_view;
pub mod icons;
pub mod media_viewer;
pub mod ocr_dialog;
pub mod recording_border;
pub mod recording_hud;
pub mod settings_view;
pub mod sidebar;
pub mod theme;
pub mod win32_window;

pub use theme::{apply_theme, configure_fonts, styled_checkbox, AppPalette};