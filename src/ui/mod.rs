//! GPUI desktop interface modules, theme tokens, and Windows integration for RustyShare.

/// Framework-agnostic 2D geometry primitives shared across layout and retouching modules.
pub mod geom;
/// RGBA-to-BGRA `RenderImage` conversion and bounded thumbnail caching for GPUI.
pub mod gpui_image;
/// Icons and vector brand emblem shared by dashboard controls.
pub mod icons;
mod mouse_highlighter;
mod photo_retouch;
/// On-screen bounds for an active recording.
pub mod recording_border;
mod subject_mask;
/// Theme palettes and font registration.
pub mod theme;
/// Reusable GPUI buttons, toggles, sliders, tooltips, and text input controls.
pub mod widgets;
/// Windows shell file drops into the dashboard.
pub mod win32_dragdrop;
/// Windows window placement, styles, and system integration.
pub mod win32_window;
pub(crate) mod window_layout;

pub use theme::{apply_theme, apply_theme_with_custom, configure_fonts, rgb_u8, rgba_u8, AppPalette};