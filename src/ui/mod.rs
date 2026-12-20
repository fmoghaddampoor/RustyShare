/// About and application information dialog.
pub mod about_dialog;
mod background_remover;
/// Interactive region selection and screen annotation.
pub mod capture_overlay;
/// Screenshot notification and quick actions.
pub mod capture_toast;
/// Interactive screenshot editor and annotation toolbar.
pub mod editor_canvas;
/// Capture history list, filtering, and actions.
pub mod history_view;
/// Dashboard shortcuts and recent captures.
pub mod home_view;
/// Global hotkey and custom workflow settings.
pub mod hotkeys_view;
/// Icons shared by dashboard controls.
pub mod icons;
/// Image, GIF, video, and audio playback and export controls.
pub mod media_viewer;
/// Text recognition results and actions.
pub mod ocr_dialog;
mod photo_editor;
mod photo_retouch;
/// Floating always-on-top screenshot windows.
pub mod pinned_window;
/// On-screen bounds for an active recording.
pub mod recording_border;
/// Recording transport, timing, and audio controls.
pub mod recording_hud;
mod s3_browser;
mod subject_mask;
/// Application settings panels.
pub mod settings_view;
/// Dashboard navigation and quick actions.
pub mod sidebar;
/// Theme palettes and reusable controls.
pub mod theme;
/// Theme preset picker cards, mini previews, and titlebar dropdown.
pub mod theme_picker;
/// Image, media, system, and sharing utilities.
pub mod tools_view;
mod system_tools;
/// Windows shell file drops into the dashboard.
pub mod win32_dragdrop;
/// Windows window placement, styles, and system integration.
pub mod win32_window;
pub(crate) mod window_layout;

pub use theme::{apply_theme, apply_theme_with_custom, configure_fonts, styled_checkbox, AppPalette};
mod media_extras;
mod mouse_highlighter;
mod photo_styles;
mod ftp_browser;
