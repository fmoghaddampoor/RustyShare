/// Serializable bindings, workflow actions, and key conversion.
pub mod hotkeys;
/// Localized app labels.
pub mod i18n;
/// Persistent settings, defaults, and output naming.
pub mod settings;

pub use hotkeys::{
    egui_key_to_binding_name, parse_key_code, CustomWorkflow, HotkeyAction, HotkeyBinding,
    HotkeySettings, HotkeyTaskOverride, WorkflowActionKind,
};
pub use i18n::{tr, UiLanguage};
pub use settings::{
    default_output_directory, expand_filename_template, AfterCaptureTasks, AfterUploadTasks,
    AppSettings, AudioOnlyFormat, CustomThemeColors, FfmpegVideoCodec, FilenameContext,
    GifSettings, ImageFormatSetting, ScrollMethodSetting, ThemeMode, ThemePreset, TrayClickAction,
    UrlCopyFormat, VideoCodec, VideoContainer, VideoSettings, WebcamCorner,
};
