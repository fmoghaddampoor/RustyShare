//! RustyShare's Windows capture, recording, editing, and sharing components.
//!
//! [`app::RustyShareCore`] coordinates the GPUI desktop UI and system tray. Capture and
//! recording write files to the configured output folder, and [`history`] stores
//! their metadata for playback, editing, and sharing. The MCP server uses [`ipc`]
//! for commands that require the desktop process.

/// Desktop application state, workflows, and background job dispatch.
pub mod app;
mod app_actions;
/// Audio endpoints, WASAPI capture, mixing, playback, and notification sounds.
pub mod audio;
/// Native browser messaging and browser extension integration.
pub mod browser;
/// Screen and window capture, scrolling capture, clipboard, and image export.
pub mod capture;
/// Persistent settings, capture and upload tasks, and global hotkey definitions.
pub mod config;
/// Annotation models, text rasterization, and image compositing.
pub mod editor;
/// Persistent capture history and media metadata.
pub mod history;
/// Windows global hotkey registration and dispatch.
pub mod hotkeys;
/// Local request and response transport for the desktop process.
pub mod ipc;
/// Session logs and crash diagnostics.
pub mod logging;
/// Model Context Protocol server, commands, and tool schemas.
pub mod mcp;
/// Windows text recognition for captured images.
pub mod ocr;
/// GIF, video, and audio decoding and playback.
pub mod playback;
/// Video, GIF, and audio recording with overlays and file export.
pub mod recording;
/// Image utilities, QR codes, ShareX presets, and dependency and app updates.
pub mod tools;
/// System tray icon, menus, and actions.
pub mod tray;
/// Dashboard, capture overlays, dialogs, and media viewers.
pub mod ui;
/// Upload routing, service integrations, URL shortening, and watch folders.
pub mod uploader;
