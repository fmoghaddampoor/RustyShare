use crate::config::hotkeys::HotkeySettings;
use crate::config::i18n::UiLanguage;
use crate::tools::{ImageEffectLayer, ImageEffectPreset, NamedEffectPreset};
use crate::uploader::{UploaderSettings, UrlShortenerSettings, WatchFolderRule};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static OUTPUT_FILENAME_COUNTER: AtomicU32 = AtomicU32::new(1);

/// Optional metadata passed when expanding ShareX-style filename tokens.
#[derive(Debug, Clone, Default)]
pub struct FilenameContext {
    pub window_title: Option<String>,
    pub process_name: Option<String>,
    pub width: u32,
    pub height: u32,
}

/// Visual theme mode for the RustyShare interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    Dark,
    Light,
}

impl Default for ThemeMode {
    fn default() -> Self {
        ThemeMode::Dark
    }
}

/// Named visual theme presets selectable from the titlebar picker and Settings -> General.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreset {
    /// Current dark baseline.
    #[default]
    Graphite,
    /// Deep navy with periwinkle accent.
    Abyss,
    /// Warm charcoal with orange accent.
    Ember,
    /// True black for OLED with teal glow.
    Void,
    /// Arctic blue-grey with frost accent.
    Fjord,
    /// Forest dark, low eye strain.
    Moss,
    /// Warm light with sepia ink.
    Paper,
    /// Cool light with crisp blue.
    Snow,
}

impl ThemePreset {
    /// All presets in picker order.
    pub const ALL: [ThemePreset; 8] = [
        ThemePreset::Graphite,
        ThemePreset::Abyss,
        ThemePreset::Ember,
        ThemePreset::Void,
        ThemePreset::Fjord,
        ThemePreset::Moss,
        ThemePreset::Paper,
        ThemePreset::Snow,
    ];

    /// Returns every preset in picker order.
    pub fn all() -> &'static [ThemePreset] {
        &Self::ALL
    }

    /// Human-readable preset name shown on picker cards.
    pub fn label(self) -> &'static str {
        match self {
            ThemePreset::Graphite => "Graphite",
            ThemePreset::Abyss => "Abyss",
            ThemePreset::Ember => "Ember",
            ThemePreset::Void => "Void",
            ThemePreset::Fjord => "Fjord",
            ThemePreset::Moss => "Moss",
            ThemePreset::Paper => "Paper",
            ThemePreset::Snow => "Snow",
        }
    }

    /// Short description shown beneath the preset name.
    pub fn tagline(self) -> &'static str {
        match self {
            ThemePreset::Graphite => "Current dark, baseline",
            ThemePreset::Abyss => "Deep navy, periwinkle accent",
            ThemePreset::Ember => "Warm charcoal, orange accent",
            ThemePreset::Void => "True black for OLED, teal glow",
            ThemePreset::Fjord => "Arctic blue-grey, frost accent",
            ThemePreset::Moss => "Forest dark, low eye strain",
            ThemePreset::Paper => "Warm light, sepia ink",
            ThemePreset::Snow => "Cool light, crisp blue",
        }
    }

    /// Dark/light mode used by legacy theme checks and custom color overrides.
    pub fn mode(self) -> ThemeMode {
        match self {
            ThemePreset::Graphite
            | ThemePreset::Abyss
            | ThemePreset::Ember
            | ThemePreset::Void
            | ThemePreset::Fjord
            | ThemePreset::Moss => ThemeMode::Dark,
            ThemePreset::Paper | ThemePreset::Snow => ThemeMode::Light,
        }
    }

    /// Whether the preset is a dark theme.
    pub fn is_dark(self) -> bool {
        self.mode() == ThemeMode::Dark
    }

    /// Derives the preset for legacy settings that only stored a `ThemeMode`.
    pub fn from_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => ThemePreset::Graphite,
            ThemeMode::Light => ThemePreset::Snow,
        }
    }
}

/// Output image file format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "format", rename_all = "snake_case")]
pub enum ImageFormatSetting {
    Png,
    Jpeg { quality: u8 },
    WebP,
    Bmp,
    Tiff,
    Gif,
}

impl Default for ImageFormatSetting {
    fn default() -> Self {
        ImageFormatSetting::Png
    }
}

impl ImageFormatSetting {
    /// Returns the file extension for this format.
    pub fn extension(self) -> &'static str {
        match self {
            ImageFormatSetting::Png => "png",
            ImageFormatSetting::Jpeg { .. } => "jpg",
            ImageFormatSetting::WebP => "webp",
            ImageFormatSetting::Bmp => "bmp",
            ImageFormatSetting::Tiff => "tiff",
            ImageFormatSetting::Gif => "gif",
        }
    }

    /// Human-readable display label.
    pub fn label(self) -> &'static str {
        match self {
            ImageFormatSetting::Png => "PNG (Lossless)",
            ImageFormatSetting::Jpeg { .. } => "JPEG",
            ImageFormatSetting::WebP => "WebP",
            ImageFormatSetting::Bmp => "BMP",
            ImageFormatSetting::Tiff => "TIFF",
            ImageFormatSetting::Gif => "GIF",
        }
    }
}

/// Format used when copying uploaded URLs to the clipboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UrlCopyFormat {
    #[default]
    RawUrl,
    Markdown,
    Html,
    BbCode,
}

impl UrlCopyFormat {
    /// Returns all URL copy formats.
    pub fn all() -> &'static [UrlCopyFormat] {
        &[
            UrlCopyFormat::RawUrl,
            UrlCopyFormat::Markdown,
            UrlCopyFormat::Html,
            UrlCopyFormat::BbCode,
        ]
    }

    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            UrlCopyFormat::RawUrl => "Raw URL",
            UrlCopyFormat::Markdown => "Markdown (![alt](url))",
            UrlCopyFormat::Html => "HTML (<img src=\"url\">)",
            UrlCopyFormat::BbCode => "BBCode ([img]url[/img])",
        }
    }
}

/// Actions automatically executed after completing an upload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AfterUploadTasks {
    /// Display the uploaded link with copy and open actions.
    pub show_result: bool,
    pub copy_url_format: UrlCopyFormat,
    pub open_url_in_browser: bool,
    pub show_qr_after_upload: bool,
    pub delete_local_after_upload: bool,
}

/// Configurable actions for system tray mouse clicks (Left, Middle, Double-Click).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TrayClickAction {
    #[default]
    OpenDashboard,
    CaptureRegion,
    CaptureRegionLight,
    CaptureFullscreen,
    CaptureActiveWindow,
    ScrollingCapture,
    OcrRegion,
    ColorPicker,
    RecordVideoRegion,
    RecordGifRegion,
    UploadClipboard,
    UploadFile,
    None,
}

impl TrayClickAction {
    /// Returns all configurable tray click actions.
    pub fn all() -> &'static [TrayClickAction] {
        &[
            TrayClickAction::OpenDashboard,
            TrayClickAction::CaptureRegion,
            TrayClickAction::CaptureRegionLight,
            TrayClickAction::CaptureFullscreen,
            TrayClickAction::CaptureActiveWindow,
            TrayClickAction::ScrollingCapture,
            TrayClickAction::OcrRegion,
            TrayClickAction::ColorPicker,
            TrayClickAction::RecordVideoRegion,
            TrayClickAction::RecordGifRegion,
            TrayClickAction::UploadClipboard,
            TrayClickAction::UploadFile,
            TrayClickAction::None,
        ]
    }

    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            TrayClickAction::OpenDashboard => "Open Dashboard",
            TrayClickAction::CaptureRegion => "Capture Region (Annotate)",
            TrayClickAction::CaptureRegionLight => "Capture Region (Light)",
            TrayClickAction::CaptureFullscreen => "Capture Fullscreen",
            TrayClickAction::CaptureActiveWindow => "Capture Active Window",
            TrayClickAction::ScrollingCapture => "Scrolling Capture",
            TrayClickAction::OcrRegion => "OCR Text (Region)",
            TrayClickAction::ColorPicker => "Screen Color Picker",
            TrayClickAction::RecordVideoRegion => "Record Video (Region)",
            TrayClickAction::RecordGifRegion => "Record GIF (Region)",
            TrayClickAction::UploadClipboard => "Upload Clipboard",
            TrayClickAction::UploadFile => "Upload File...",
            TrayClickAction::None => "Do Nothing",
        }
    }
}

/// Actions automatically executed after completing a snapshot capture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AfterCaptureTasks {
    pub copy_image_to_clipboard: bool,
    pub save_image_to_file: bool,
    pub open_in_editor: bool,
    pub open_in_photo_editor: bool,
    pub copy_file_to_clipboard: bool,
    pub copy_file_path_to_clipboard: bool,
    /// Copy the directory that contains the saved screenshot.
    pub copy_folder_path_to_clipboard: bool,
    /// Reveal the saved screenshot in Windows Explorer.
    pub reveal_in_explorer: bool,
    /// Pin the captured image above other windows.
    pub pin_to_screen: bool,
    /// Scan the captured image for QR codes and show the result in Tools.
    pub scan_qr: bool,
    #[serde(default)]
    pub auto_upload: bool,
    #[serde(default = "default_true")]
    pub auto_copy_uploaded_url: bool,
    #[serde(default)]
    pub show_action_menu: bool,
    #[serde(default)]
    pub perform_ocr: bool,
    #[serde(default)]
    pub print_image: bool,
    #[serde(default)]
    pub save_thumbnail: bool,
    #[serde(default)]
    pub apply_watermark: bool,
    #[serde(default = "default_watermark_text")]
    pub watermark_text: String,
    #[serde(default)]
    pub global_external_cli: String,
}

fn default_watermark_text() -> String {
    "RustyShare".to_string()
}

impl Default for AfterCaptureTasks {
    fn default() -> Self {
        Self {
            copy_image_to_clipboard: true,
            save_image_to_file: true,
            open_in_editor: false,
            open_in_photo_editor: false,
            copy_file_to_clipboard: false,
            copy_file_path_to_clipboard: false,
            copy_folder_path_to_clipboard: false,
            reveal_in_explorer: false,
            pin_to_screen: false,
            scan_qr: false,
            auto_upload: false,
            auto_copy_uploaded_url: true,
            show_action_menu: false,
            perform_ocr: false,
            print_image: false,
            save_thumbnail: false,
            apply_watermark: false,
            watermark_text: default_watermark_text(),
            global_external_cli: String::new(),
        }
    }
}

/// Video output container format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VideoContainer {
    #[default]
    Mp4,
    Webm,
    Mkv,
}

impl VideoContainer {
    /// File extension for this container.
    pub fn extension(self) -> &'static str {
        match self {
            VideoContainer::Mp4 => "mp4",
            VideoContainer::Webm => "webm",
            VideoContainer::Mkv => "mkv",
        }
    }

    /// Display name.
    pub fn label(self) -> &'static str {
        match self {
            VideoContainer::Mp4 => "MP4",
            VideoContainer::Webm => "WebM",
            VideoContainer::Mkv => "MKV",
        }
    }
}

/// FFmpeg video encoder backend when recording via FFmpeg CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FfmpegVideoCodec {
    #[default]
    Libx264,
    Libx265,
    NvencH264,
    AmfH264,
    QsvH264,
    Vp9,
    Av1,
}

impl FfmpegVideoCodec {
    /// Returns all supported FFmpeg codecs.
    pub fn all() -> &'static [FfmpegVideoCodec] {
        &[
            FfmpegVideoCodec::Libx264,
            FfmpegVideoCodec::Libx265,
            FfmpegVideoCodec::NvencH264,
            FfmpegVideoCodec::AmfH264,
            FfmpegVideoCodec::QsvH264,
            FfmpegVideoCodec::Vp9,
            FfmpegVideoCodec::Av1,
        ]
    }

    /// FFmpeg `-c:v` encoder name.
    pub fn ffmpeg_name(self) -> &'static str {
        match self {
            FfmpegVideoCodec::Libx264 => "libx264",
            FfmpegVideoCodec::Libx265 => "libx265",
            FfmpegVideoCodec::NvencH264 => "h264_nvenc",
            FfmpegVideoCodec::AmfH264 => "h264_amf",
            FfmpegVideoCodec::QsvH264 => "h264_qsv",
            FfmpegVideoCodec::Vp9 => "libvpx-vp9",
            FfmpegVideoCodec::Av1 => "libaom-av1",
        }
    }

    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            FfmpegVideoCodec::Libx264 => "FFmpeg x264 (CPU)",
            FfmpegVideoCodec::Libx265 => "FFmpeg x265 (HEVC)",
            FfmpegVideoCodec::NvencH264 => "NVIDIA NVENC H.264",
            FfmpegVideoCodec::AmfH264 => "AMD AMF H.264",
            FfmpegVideoCodec::QsvH264 => "Intel QuickSync H.264",
            FfmpegVideoCodec::Vp9 => "VP9 (WebM/MKV)",
            FfmpegVideoCodec::Av1 => "AV1 (libaom)",
        }
    }
}

/// Serializable scrolling capture method preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ScrollMethodSetting {
    #[default]
    MouseWheel,
    PageDown,
    DownArrow,
}

impl ScrollMethodSetting {
    /// All scrolling capture methods.
    pub fn all() -> &'static [ScrollMethodSetting] {
        &[
            ScrollMethodSetting::MouseWheel,
            ScrollMethodSetting::PageDown,
            ScrollMethodSetting::DownArrow,
        ]
    }

    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            ScrollMethodSetting::MouseWheel => "Mouse Wheel",
            ScrollMethodSetting::PageDown => "Page Down Key",
            ScrollMethodSetting::DownArrow => "Down Arrow Keys",
        }
    }

    /// Converts to `crate::capture::ScrollMethod`.
    pub fn to_scroll_method(self) -> crate::capture::ScrollMethod {
        match self {
            ScrollMethodSetting::MouseWheel => crate::capture::ScrollMethod::MouseWheel,
            ScrollMethodSetting::PageDown => crate::capture::ScrollMethod::PageDown,
            ScrollMethodSetting::DownArrow => crate::capture::ScrollMethod::DownArrow,
        }
    }
}

/// Customizable ShareX-style color palette overrides.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomThemeColors {
    pub enabled: bool,
    pub window_bg: [u8; 3],
    pub header_bg: [u8; 3],
    pub sidebar_bg: [u8; 3],
    pub card_bg: [u8; 3],
    pub accent: [u8; 3],
    pub text_primary: [u8; 3],
    pub text_secondary: [u8; 3],
}

impl Default for CustomThemeColors {
    fn default() -> Self {
        Self {
            enabled: false,
            window_bg: [24, 25, 29],
            header_bg: [28, 30, 36],
            sidebar_bg: [30, 31, 36],
            card_bg: [37, 38, 44],
            accent: [47, 124, 246],
            text_primary: [235, 237, 243],
            text_secondary: [160, 166, 180],
        }
    }
}

/// Video encoder codec selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VideoCodec {
    #[default]
    H264,
    Hevc,
    Vp9,
}

impl VideoCodec {
    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            VideoCodec::H264 => "H.264 (AVC)",
            VideoCodec::Hevc => "H.265 (HEVC)",
            VideoCodec::Vp9 => "VP9",
        }
    }
}

/// Audio-only recording container format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AudioOnlyFormat {
    #[default]
    Wav,
    M4a,
}

impl AudioOnlyFormat {
    /// File extension.
    pub fn extension(self) -> &'static str {
        match self {
            AudioOnlyFormat::Wav => "wav",
            AudioOnlyFormat::M4a => "m4a",
        }
    }

    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            AudioOnlyFormat::Wav => "WAV (Lossless PCM)",
            AudioOnlyFormat::M4a => "M4A (AAC)",
        }
    }
}

/// Screen corner where the Picture-in-Picture webcam feed is composited during recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WebcamCorner {
    #[default]
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
}

impl WebcamCorner {
    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            WebcamCorner::BottomRight => "Bottom Right",
            WebcamCorner::BottomLeft => "Bottom Left",
            WebcamCorner::TopRight => "Top Right",
            WebcamCorner::TopLeft => "Top Left",
        }
    }
}

fn default_webcam_width() -> u32 {
    220
}

/// Video recording, overlay, webcam PiP, and WASAPI audio mixing preferences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoSettings {
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub countdown_secs: u32,
    pub show_cursor: bool,
    #[serde(default)]
    pub container: VideoContainer,
    #[serde(default)]
    pub codec: VideoCodec,
    #[serde(default)]
    pub audio_only_format: AudioOnlyFormat,
    #[serde(default = "default_true")]
    pub highlight_mouse_clicks: bool,
    #[serde(default)]
    pub show_keystrokes_overlay: bool,
    #[serde(default)]
    pub webcam_pip_enabled: bool,
    #[serde(default)]
    pub webcam_device_index: usize,
    #[serde(default)]
    pub webcam_corner: WebcamCorner,
    #[serde(default = "default_webcam_width")]
    pub webcam_width_px: u32,
    pub record_desktop_audio: bool,
    pub desktop_audio_device: Option<String>,
    pub desktop_volume: f32,
    pub record_microphone: bool,
    pub microphone_device: Option<String>,
    pub microphone_volume: f32,
    #[serde(default = "default_true")]
    pub use_hardware_encoder: bool,
    #[serde(default)]
    pub ffmpeg_use_for_recording: bool,
    #[serde(default)]
    pub ffmpeg_separate_audio_tracks: bool,
    #[serde(default)]
    pub ffmpeg_codec: FfmpegVideoCodec,
    #[serde(default = "default_ffmpeg_crf")]
    pub ffmpeg_crf: u32,
    #[serde(default = "default_ffmpeg_preset")]
    pub ffmpeg_preset: String,
    #[serde(default)]
    pub ffmpeg_custom_path: String,
    #[serde(default)]
    pub ffmpeg_custom_args: String,
}

fn default_ffmpeg_crf() -> u32 {
    23
}

fn default_ffmpeg_preset() -> String {
    "veryfast".to_string()
}

impl Default for VideoSettings {
    fn default() -> Self {
        Self {
            fps: 30,
            bitrate_kbps: 6000,
            countdown_secs: 3,
            show_cursor: true,
            container: VideoContainer::Mp4,
            codec: VideoCodec::H264,
            audio_only_format: AudioOnlyFormat::Wav,
            highlight_mouse_clicks: true,
            show_keystrokes_overlay: false,
            webcam_pip_enabled: false,
            webcam_device_index: 0,
            webcam_corner: WebcamCorner::BottomRight,
            webcam_width_px: 220,
            record_desktop_audio: true,
            desktop_audio_device: None,
            desktop_volume: 1.0,
            record_microphone: true,
            microphone_device: None,
            microphone_volume: 1.0,
            use_hardware_encoder: true,
            ffmpeg_use_for_recording: false,
            ffmpeg_separate_audio_tracks: false,
            ffmpeg_codec: FfmpegVideoCodec::Libx264,
            ffmpeg_crf: 23,
            ffmpeg_preset: "veryfast".to_string(),
            ffmpeg_custom_path: String::new(),
            ffmpeg_custom_args: String::new(),
        }
    }
}

/// Animated GIF recording preferences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GifSettings {
    pub fps: u32,
    pub scale: f32,
    pub quantization_speed: i32,
}

impl Default for GifSettings {
    fn default() -> Self {
        Self {
            fps: 15,
            scale: 1.0,
            quantization_speed: 10,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_auto_interval() -> u64 {
    5
}

fn default_subfolder_template() -> String {
    "%Y-%m-%d".to_string()
}

fn default_one_u32() -> u32 {
    1
}

fn default_tray_middle_click() -> TrayClickAction {
    TrayClickAction::CaptureRegion
}

fn default_scroll_frames() -> usize {
    25
}

fn default_scroll_delay() -> u64 {
    280
}

fn default_scroll_start_delay_ms() -> u64 { 300 }

fn default_scroll_preview() -> bool { true }

/// Saved placement of the dashboard and movable in-app dialogs.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowLayout {
    pub dashboard: Option<DashboardPlacement>,
    pub dialogs: std::collections::BTreeMap<String, DialogPlacement>,
}

/// Dashboard placement in physical virtual-desktop pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DashboardPlacement {
    pub bounds: crate::capture::CaptureRect,
    pub restored_bounds: Option<crate::capture::CaptureRect>,
    pub maximized: bool,
}

/// Dialog placement relative to the dashboard, in egui points.
///
/// When `relative_to_center` is set, `position` is the offset of the dialog's top-left corner
/// from the dashboard window center so dialogs stay centered across maximize/restore. Legacy
/// placements stored absolute window coordinates and are re-centered once on load.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DialogPlacement {
    pub position: [f32; 2],
    pub content_size: [f32; 2],
    #[serde(default)]
    pub relative_to_center: bool,
}

/// Complete persisted settings for RustyShare.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub theme: ThemeMode,
    /// Selected named theme preset. `None` derives Graphite (dark) or Snow (light) from `theme`.
    #[serde(default)]
    pub theme_preset: Option<ThemePreset>,
    pub window_layout: WindowLayout,
    #[serde(default)]
    pub custom_theme: CustomThemeColors,
    #[serde(default)]
    pub ui_language: UiLanguage,
    pub always_on_top: bool,
    pub start_with_windows: bool,
    pub output_directory: PathBuf,
    #[serde(default = "default_subfolder_template")]
    pub subfolder_template: String,
    pub filename_template: String,
    #[serde(default = "default_one_u32")]
    pub filename_counter: u32,
    pub image_format: ImageFormatSetting,
    #[serde(default)]
    pub optimize_png: bool,
    #[serde(default)]
    pub auto_jpeg_threshold_kb: u32,
    pub start_minimized_to_tray: bool,
    pub close_to_tray: bool,
    #[serde(default)]
    pub capture_rustyshare_window: bool,
    #[serde(default = "default_true")]
    pub use_dxgi_capture: bool,
    #[serde(default)]
    pub capture_cursor_in_screenshots: bool,
    #[serde(default)]
    pub scroll_method: ScrollMethodSetting,
    #[serde(default = "default_scroll_frames")]
    pub scroll_max_frames: usize,
    #[serde(default = "default_scroll_delay")]
    pub scroll_delay_ms: u64,
    #[serde(default)]
    pub scroll_horizontal: bool,
    #[serde(default)]
    pub scroll_top_trim_px: u32,
    #[serde(default)]
    pub scroll_bottom_trim_px: u32,
    #[serde(default)]
    pub scroll_right_trim_px: u32,
    #[serde(default)]
    pub scroll_overlap_px: u32,
    #[serde(default = "default_scroll_start_delay_ms")]
    pub scroll_start_delay_ms: u64,
    #[serde(default)]
    pub scroll_to_start: bool,
    #[serde(default)]
    pub scroll_auto_ignore_bottom: bool,
    #[serde(default = "default_scroll_preview")]
    pub scroll_preview: bool,
    #[serde(default)]
    pub ocr_service_url: String,
    #[serde(default)]
    pub browser_extension_id: String,
    #[serde(default = "default_true")]
    pub show_capture_toast: bool,
    #[serde(default)]
    pub show_main_window_after_capture: bool,
    #[serde(default = "default_true")]
    pub play_capture_sound: bool,
    #[serde(default)]
    pub custom_capture_sound_wav: Option<PathBuf>,
    #[serde(default)]
    pub custom_upload_sound_wav: Option<PathBuf>,
    #[serde(default)]
    pub custom_error_sound_wav: Option<PathBuf>,
    #[serde(default)]
    pub capture_monitor_index: usize,
    #[serde(default = "default_auto_interval")]
    pub auto_capture_interval_secs: u64,
    #[serde(default)]
    pub image_effect_preset: ImageEffectPreset,
    #[serde(default)]
    pub effect_layers: Vec<ImageEffectLayer>,
    #[serde(default)]
    pub saved_effect_presets: Vec<NamedEffectPreset>,
    pub ocr_language: Option<String>,
    pub ocr_auto_copy: bool,
    pub after_capture: AfterCaptureTasks,
    #[serde(default)]
    pub after_upload: AfterUploadTasks,
    /// Ask for confirmation before queueing an upload to the configured destination.
    #[serde(default)]
    pub confirm_before_upload: bool,
    #[serde(default)]
    pub tray_left_click: TrayClickAction,
    #[serde(default = "default_tray_middle_click")]
    pub tray_middle_click: TrayClickAction,
    #[serde(default)]
    pub tray_double_click: TrayClickAction,
    #[serde(default)]
    pub explorer_context_menu: bool,
    #[serde(default)]
    pub send_to_menu_enabled: bool,
    #[serde(default)]
    pub check_updates_on_startup: bool,
    pub video: VideoSettings,
    /// Last volume used by the audio recording player, from 0 to 1.
    pub audio_playback_volume: f32,
    pub gif: GifSettings,
    pub hotkeys: HotkeySettings,
    #[serde(default)]
    pub uploader: UploaderSettings,
    #[serde(default)]
    pub url_shortener: UrlShortenerSettings,
    #[serde(default)]
    pub shortener_api_key: String,
    #[serde(default)]
    pub shortener_endpoint_url: String,
    #[serde(default)]
    pub watch_folders: Vec<WatchFolderRule>,
    pub mcp_ipc_port: u16,
    pub mcp_ipc_enabled: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            window_layout: WindowLayout::default(),
            theme: ThemeMode::Dark,
            theme_preset: None,
            custom_theme: CustomThemeColors::default(),
            ui_language: UiLanguage::English,
            always_on_top: false,
            start_with_windows: false,
            output_directory: default_output_directory(),
            subfolder_template: default_subfolder_template(),
            filename_template: "RustyShare_%Y-%m-%d_%H-%M-%S".to_string(),
            filename_counter: 1,
            image_format: ImageFormatSetting::Png,
            optimize_png: false,
            auto_jpeg_threshold_kb: 0,
            start_minimized_to_tray: false,
            close_to_tray: true,
            capture_rustyshare_window: false,
            use_dxgi_capture: true,
            capture_cursor_in_screenshots: false,
            scroll_method: ScrollMethodSetting::MouseWheel,
            scroll_max_frames: 25,
            scroll_delay_ms: 280,
            scroll_horizontal: false,
            scroll_top_trim_px: 0,
            scroll_bottom_trim_px: 0,
            scroll_right_trim_px: 0,
            scroll_overlap_px: 0,
            scroll_start_delay_ms: default_scroll_start_delay_ms(),
            scroll_to_start: false,
            scroll_auto_ignore_bottom: false,
            scroll_preview: default_scroll_preview(),
            ocr_service_url: String::new(),
            browser_extension_id: String::new(),
            show_capture_toast: true,
            show_main_window_after_capture: false,
            play_capture_sound: true,
            custom_capture_sound_wav: None,
            custom_upload_sound_wav: None,
            custom_error_sound_wav: None,
            capture_monitor_index: 0,
            auto_capture_interval_secs: 5,
            image_effect_preset: ImageEffectPreset::default(),
            effect_layers: Vec::new(),
            saved_effect_presets: Vec::new(),
            ocr_language: None,
            ocr_auto_copy: false,
            after_capture: AfterCaptureTasks::default(),
            after_upload: AfterUploadTasks::default(),
            confirm_before_upload: false,
            tray_left_click: TrayClickAction::OpenDashboard,
            tray_middle_click: TrayClickAction::CaptureRegion,
            tray_double_click: TrayClickAction::OpenDashboard,
            explorer_context_menu: false,
            send_to_menu_enabled: false,
            check_updates_on_startup: false,
            video: VideoSettings::default(),
            audio_playback_volume: 1.0,
            gif: GifSettings::default(),
            hotkeys: HotkeySettings::default(),
            uploader: UploaderSettings::default(),
            url_shortener: UrlShortenerSettings::default(),
            shortener_api_key: String::new(),
            shortener_endpoint_url: String::new(),
            watch_folders: Vec::new(),
            mcp_ipc_port: 47891,
            mcp_ipc_enabled: true,
        }
    }
}

impl AppSettings {
    /// Returns the active theme preset, deriving Graphite/Snow from `theme` when none was saved.
    pub fn active_theme_preset(&self) -> ThemePreset {
        self.theme_preset
            .unwrap_or_else(|| ThemePreset::from_mode(self.theme))
    }

    /// Selects a theme preset and keeps the legacy `theme` mode in sync with it.
    pub fn set_theme_preset(&mut self, preset: ThemePreset) {
        self.theme_preset = Some(preset);
        self.theme = preset.mode();
    }

    /// Keeps `theme` consistent with an explicitly saved preset after loading.
    pub fn normalize_theme_preset(&mut self) {
        if let Some(preset) = self.theme_preset {
            self.theme = preset.mode();
        }
    }

    /// Returns `true` when portable mode marker (`portable.txt` or `RustyShare_Data`) sits beside the exe.
    pub fn is_portable_mode() -> bool {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                if dir.join("portable.txt").exists() || dir.join("RustyShare_Data").is_dir() {
                    return true;
                }
            }
        }
        false
    }

    /// Creates or removes the portable mode marker (`portable.txt`) next to the executable.
    pub fn set_portable_mode(enable: bool) -> Result<PathBuf, String> {
        let exe = std::env::current_exe()
            .map_err(|err| format!("Failed to locate executable: {err}"))?;
        let dir = exe
            .parent()
            .ok_or_else(|| "Executable has no parent directory".to_string())?;
        let marker = dir.join("portable.txt");
        let data_dir = dir.join("RustyShare_Data");
        if enable {
            fs::create_dir_all(&data_dir)
                .map_err(|err| format!("Failed to create portable data dir: {err}"))?;
            fs::write(&marker, b"RustyShare Portable Mode\n")
                .map_err(|err| format!("Failed to create portable.txt: {err}"))?;
            Ok(data_dir)
        } else {
            if marker.exists() {
                let _ = fs::remove_file(&marker);
            }
            Ok(Self::config_directory())
        }
    }

    /// Returns the configuration directory (portable `RustyShare_Data` next to exe, or `%APPDATA%\RustyShare`).
    pub fn config_directory() -> PathBuf {
        if Self::is_portable_mode() {
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    let portable_dir = dir.join("RustyShare_Data");
                    let _ = fs::create_dir_all(&portable_dir);
                    return portable_dir;
                }
            }
        }
        let base = dirs::config_dir()
            .or_else(dirs::data_local_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("RustyShare")
    }

    /// Returns the default thumbnails cache directory.
    pub fn thumbnails_directory() -> PathBuf {
        Self::config_directory().join("thumbnails")
    }

    /// Returns the default path to `settings.json`.
    pub fn default_settings_path() -> PathBuf {
        Self::config_directory().join("settings.json")
    }

    /// Exports all settings as pretty JSON to `dest`.
    pub fn export_settings_bundle(&self, dest: &Path) -> Result<(), String> {
        self.save_to_path(dest)
    }

    /// Imports settings from a JSON backup file `src`.
    pub fn import_settings_bundle(src: &Path) -> Result<Self, String> {
        Self::load_from_path(src)
    }

    /// Loads settings from the default settings path, migrating legacy backed-up Pictures defaults.
    pub fn load() -> Self {
        let path = Self::default_settings_path();
        let mut settings = Self::load_from_path(&path).unwrap_or_default();
        OUTPUT_FILENAME_COUNTER.store(settings.filename_counter.max(1), Ordering::Relaxed);
        if let Some(legacy_dir) = legacy_pictures_output_directory() {
            if settings.output_directory == legacy_dir {
                settings.output_directory = default_output_directory();
                let _ = settings.save_to_path(&path);
            }
        }
        settings
    }

    /// Loads settings from an explicit file path.
    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let content = fs::read_to_string(path)
            .map_err(|err| format!("Failed to read settings from {}: {err}", path.display()))?;
        serde_json::from_str::<Self>(&content)
            .map(|mut settings| {
                settings.normalize_theme_preset();
                settings
            })
            .map_err(|err| format!("Failed to parse settings JSON {}: {err}", path.display()))
    }

    /// Saves settings atomically to the default settings path.
    pub fn save(&self) -> Result<(), String> {
        let path = Self::default_settings_path();
        self.save_to_path(&path)
    }

    /// Saves settings atomically to an explicit file path.
    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("Failed to create config dir {}: {err}", parent.display()))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|err| format!("Failed to serialize settings: {err}"))?;
        let tmp_path = path.with_extension("json.tmp");
        fs::write(&tmp_path, json.as_bytes())
            .map_err(|err| format!("Failed to write temp settings {}: {err}", tmp_path.display()))?;
        fs::rename(&tmp_path, path)
            .map_err(|err| format!("Failed to commit settings {}: {err}", path.display()))
    }

    /// Ensures today's `YYYY-MM-DD` date subfolder exists and returns a unique file path for `extension`.
    pub fn generate_output_path(&self, extension: &str) -> Result<PathBuf, String> {
        self.generate_output_path_with_context(extension, &FilenameContext::default())
    }

    /// Generates an output file path expanding `%t`, `%pn`, `%i`, `%width`, `%height`, `%ra`, `%rn`, `%ul`, and date/time tokens.
    pub fn generate_output_path_with_context(
        &self,
        extension: &str,
        ctx: &FilenameContext,
    ) -> Result<PathBuf, String> {
        let now = Local::now();
        let sub_raw = self.subfolder_template.trim();
        let target_dir = if sub_raw.is_empty() {
            self.output_directory.clone()
        } else {
            let mut expanded = String::new();
            write!(&mut expanded, "{}", now.format(sub_raw))
                .map_err(|_| "Invalid date format in the output subfolder template".to_string())?;
            let mut dir = self.output_directory.clone();
            for part in expanded.split(['/', '\\']) {
                let clean = sanitize_filename_token_allow_empty(part, 64);
                if !clean.is_empty() && clean != "." && clean != ".." {
                    dir = dir.join(clean);
                }
            }
            dir
        };
        fs::create_dir_all(&target_dir).map_err(|err| {
            format!(
                "Failed to create output directory {}: {err}",
                target_dir.display()
            )
        })?;
        let counter = OUTPUT_FILENAME_COUNTER.fetch_add(1, Ordering::Relaxed);
        let stem = expand_filename_template(&self.filename_template, now, ctx, counter);
        let sanitized_stem = if stem.trim().is_empty() {
            now.format("RustyShare_%Y-%m-%d_%H-%M-%S").to_string()
        } else {
            stem
        };
        let clean_ext = extension.trim_start_matches('.');
        let candidate = target_dir.join(format!("{sanitized_stem}.{clean_ext}"));
        if !candidate.exists() {
            return Ok(candidate);
        }
        for index in 1..=9999u32 {
            let indexed = target_dir.join(format!("{sanitized_stem}_{index:02}.{clean_ext}"));
            if !indexed.exists() {
                return Ok(indexed);
            }
        }
        Err("Unable to allocate a unique output filename".to_string())
    }

    /// Synchronizes the persistent `filename_counter` field with the atomic counter.
    pub fn sync_filename_counter(&mut self) {
        self.filename_counter = OUTPUT_FILENAME_COUNTER.load(Ordering::Relaxed).max(1);
    }
}

fn sanitize_filename_token_allow_empty(raw: &str, max_len: usize) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    cleaned
        .trim_matches(|c| c == '.' || c == ' ')
        .chars()
        .take(max_len)
        .collect()
}

/// Sanitizes an arbitrary string so it is safe inside a Windows filename.
pub fn sanitize_filename_token(raw: &str, max_len: usize) -> String {
    let capped = sanitize_filename_token_allow_empty(raw, max_len);
    if capped.is_empty() {
        "capture".to_string()
    } else {
        capped
    }
}

/// Expands ShareX-style and `chrono` tokens, using a timestamp if the date format is invalid.
pub fn expand_filename_template(
    template: &str,
    now: DateTime<Local>,
    ctx: &FilenameContext,
    counter: u32,
) -> String {
    static TOKENS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"%%|%width|%height|%pn|%t|%i|%ra|%rn|%ul").unwrap()
    });
    let title = sanitize_filename_token(ctx.window_title.as_deref().unwrap_or("Desktop"), 48)
        .replace('%', "%%");
    let proc_name = sanitize_filename_token(ctx.process_name.as_deref().unwrap_or("RustyShare"), 32)
        .replace('%', "%%");
    let width_s = ctx.width.to_string();
    let height_s = ctx.height.to_string();
    let idx_s = format!("{counter:04}");

    let (ra, rn, ul) = if ["%ra", "%rn", "%ul"].into_iter().any(|token| template.contains(token)) {
        let u = uuid::Uuid::new_v4();
        let hex = u.simple().to_string();
        let ul = &hex[..8];
        let mut n = u.as_u128();
        const ALNUM: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
        let mut ra = String::with_capacity(8);
        for _ in 0..8 {
            ra.push(ALNUM[(n % ALNUM.len() as u128) as usize] as char);
            n /= ALNUM.len() as u128;
        }
        let rn = format!("{:06}", (u.as_u128() % 1_000_000) as u32);
        (ra, rn, ul.to_owned())
    } else {
        Default::default()
    };

    let out = TOKENS.replace_all(template, |captures: &regex::Captures<'_>| match &captures[0] {
        "%width" => width_s.as_str(),
        "%height" => height_s.as_str(),
        "%pn" => proc_name.as_str(),
        "%t" => title.as_str(),
        "%i" => idx_s.as_str(),
        "%ra" => ra.as_str(),
        "%rn" => rn.as_str(),
        "%ul" => ul.as_str(),
        _ => "%%",
    });
    let mut formatted = String::new();
    if write!(&mut formatted, "{}", now.format(&out)).is_err() {
        formatted = format!("RustyShare_{}_{idx_s}", now.format("%Y-%m-%d_%H-%M-%S"));
    }
    sanitize_filename_token(&formatted, 120)
}

/// Computes the default screenshots/recordings directory inside Local AppData (never backed up).
pub fn default_output_directory() -> PathBuf {
    let base = dirs::data_local_dir()
        .or_else(dirs::config_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("RustyShare").join("Screenshots")
}

fn legacy_pictures_output_directory() -> Option<PathBuf> {
    dirs::picture_dir().map(|p| p.join("RustyShare"))
}
