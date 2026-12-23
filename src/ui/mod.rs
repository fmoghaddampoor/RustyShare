//! GPUI desktop interface modules, theme tokens, and Windows integration for RustyShare.

/// Framework-agnostic capture region shapes and masking.
pub mod capture_shapes;
/// GPUI capture overlay window.
pub mod capture_overlay_gpui;
/// Vector icons for the capture overlay's annotation toolbar.
pub mod annotation_icons;
/// Incremental annotation preview shared by the overlay and the editor.
pub mod annotation_preview;
/// Root dashboard window, titlebar, sidebar, and shared helpers.
pub mod dashboard;
/// GPUI annotation editor page.
pub mod editor_page;
/// Framework-agnostic 2D geometry primitives shared across layout and retouching modules.
pub mod geom;
/// RGBA-to-BGRA `RenderImage` conversion and bounded thumbnail caching for GPUI.
pub mod file_dialog;
pub mod gpui_image;
/// GPUI Home dashboard page.
pub mod home_page;
/// GPUI Capture History page.
pub mod history_page;
/// GPUI Hotkeys page.
pub mod hotkeys_page;
/// GPUI recording HUD and countdown window.
pub mod hud_window_gpui;
/// Icons and vector brand emblem shared by dashboard controls.
pub mod icons;
/// Modal dialogs rendered over the dashboard.
pub mod modals;
mod mouse_highlighter;
mod photo_retouch;
/// GPUI pinned screenshot windows.
pub mod pinned_window_gpui;
/// On-screen bounds for an active recording.
pub mod recording_border;
/// ShareX-style GPUI sidebar with capture, recording, upload, and library sections.
pub mod sidebar_gpui;
/// GPUI Settings page.
pub mod settings_page;
mod subject_mask;
/// Tooltip texts that tell what each button does.
pub mod button_help;
/// Theme palettes (eight presets) and font registration.
pub mod theme;
/// Theme preset picker cards and gallery grid.
pub mod theme_picker;
/// GPUI capture notification toast window.
pub mod toast_window_gpui;
/// GPUI Tools & Utilities workspace.
pub mod tools_page;
/// GPUI media viewer page.
pub mod viewer_page;
/// Reusable GPUI buttons, toggles, sliders, tooltips, and text input controls.
pub mod widgets;
/// Windows shell file drops into the dashboard.
pub mod win32_dragdrop;
/// Windows window placement, styles, and system integration.
pub mod win32_window;
pub(crate) mod window_layout;

pub use theme::{
    apply_theme, apply_theme_preset_with_custom, apply_theme_with_custom, configure_fonts,
    rgb_u8, rgba_u8, AppPalette,
};
