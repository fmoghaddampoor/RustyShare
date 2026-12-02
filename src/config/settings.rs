use crate::config::hotkeys::HotkeySettings;
use crate::tools::ImageEffectPreset;
use crate::uploader::{UploaderSettings, UrlShortenerSettings, WatchFolderRule};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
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

/// Output image file format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "format", rename_all = "snake_case")]
pub enum ImageFormatSetting {
    Png,
    Jpeg { quality: u8 },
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
    pub copy_file_path_to_clipboard: bool,
    #[serde(default)]
    pub auto_upload: bool,
    #[serde(default = "default_true")]
    pub auto_copy_uploaded_url: bool,
}

impl Default for AfterCaptureTasks {
    fn default() -> Self {
        Self {
            copy_image_to_clipboard: true,
            save_image_to_file: true,
            open_in_editor: false,
            copy_file_path_to_clipboard: false,
            auto_upload: false,
            auto_copy_uploaded_url: true,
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
}

impl VideoContainer {
    /// File extension for this container.
    pub fn extension(self) -> &'static str {
        match self {
            VideoContainer::Mp4 => "mp4",
            VideoContainer::Webm => "webm",
        }
    }

    /// Display name.
    pub fn label(self) -> &'static str {
        match self {
            VideoContainer::Mp4 => "MP4",
            VideoContainer::Webm => "WebM",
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

/// Complete persisted settings for RustyShare.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub theme: ThemeMode,
    pub always_on_top: bool,
    pub start_with_windows: bool,
    pub output_directory: PathBuf,
    pub filename_template: String,
    pub image_format: ImageFormatSetting,
    pub start_minimized_to_tray: bool,
    pub close_to_tray: bool,
    #[serde(default = "default_true")]
    pub show_capture_toast: bool,
    #[serde(default = "default_true")]
    pub play_capture_sound: bool,
    #[serde(default)]
    pub capture_monitor_index: usize,
    #[serde(default = "default_auto_interval")]
    pub auto_capture_interval_secs: u64,
    #[serde(default)]
    pub image_effect_preset: ImageEffectPreset,
    pub ocr_language: Option<String>,
    pub ocr_auto_copy: bool,
    pub after_capture: AfterCaptureTasks,
    pub video: VideoSettings,
    pub gif: GifSettings,
    pub hotkeys: HotkeySettings,
    #[serde(default)]
    pub uploader: UploaderSettings,
    #[serde(default)]
    pub url_shortener: UrlShortenerSettings,
    #[serde(default)]
    pub watch_folders: Vec<WatchFolderRule>,
    pub mcp_ipc_port: u16,
    pub mcp_ipc_enabled: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Dark,
            always_on_top: false,
            start_with_windows: false,
            output_directory: default_output_directory(),
            filename_template: "RustyShare_%Y-%m-%d_%H-%M-%S".to_string(),
            image_format: ImageFormatSetting::Png,
            start_minimized_to_tray: false,
            close_to_tray: true,
            show_capture_toast: true,
            play_capture_sound: true,
            capture_monitor_index: 0,
            auto_capture_interval_secs: 5,
            image_effect_preset: ImageEffectPreset::default(),
            ocr_language: None,
            ocr_auto_copy: false,
            after_capture: AfterCaptureTasks::default(),
            video: VideoSettings::default(),
            gif: GifSettings::default(),
            hotkeys: HotkeySettings::default(),
            uploader: UploaderSettings::default(),
            url_shortener: UrlShortenerSettings::default(),
            watch_folders: Vec::new(),
            mcp_ipc_port: 47891,
            mcp_ipc_enabled: true,
        }
    }
}

impl AppSettings {
    /// Returns the default configuration directory (`%APPDATA%\RustyShare`).
    pub fn config_directory() -> PathBuf {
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

    /// Loads settings from the default settings path, migrating legacy backed-up Pictures defaults.
    pub fn load() -> Self {
        let path = Self::default_settings_path();
        let mut settings = Self::load_from_path(&path).unwrap_or_default();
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

    /// Generates an output file path expanding `%t`, `%pn`, `%i`, `%width`, `%height`, and date/time tokens.
    pub fn generate_output_path_with_context(
        &self,
        extension: &str,
        ctx: &FilenameContext,
    ) -> Result<PathBuf, String> {
        let now = Local::now();
        let date_folder = now.format("%Y-%m-%d").to_string();
        let target_dir = self.output_directory.join(date_folder);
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
}

/// Sanitizes an arbitrary string so it is safe inside a Windows filename.
pub fn sanitize_filename_token(raw: &str, max_len: usize) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == '.' || c == ' ').to_string();
    let capped: String = trimmed.chars().take(max_len).collect();
    if capped.is_empty() {
        "capture".to_string()
    } else {
        capped
    }
}

/// Expands ShareX-style custom tokens (`%t`, `%pn`, `%i`, `%width`, `%height`) alongside `chrono` tokens.
pub fn expand_filename_template(
    template: &str,
    now: DateTime<Local>,
    ctx: &FilenameContext,
    counter: u32,
) -> String {
    let title = sanitize_filename_token(ctx.window_title.as_deref().unwrap_or("Desktop"), 48);
    let proc_name = sanitize_filename_token(ctx.process_name.as_deref().unwrap_or("RustyShare"), 32);
    let width_s = ctx.width.to_string();
    let height_s = ctx.height.to_string();
    let idx_s = format!("{counter:04}");

    let expanded_tokens = template
        .replace("%width", &width_s)
        .replace("%height", &height_s)
        .replace("%pn", &proc_name)
        .replace("%t", &title)
        .replace("%i", &idx_s);

    let formatted = now.format(&expanded_tokens).to_string();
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