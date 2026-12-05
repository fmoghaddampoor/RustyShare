pub mod hotkeys;
pub mod i18n;
pub mod settings;

pub use hotkeys::{
    egui_key_to_binding_name, parse_key_code, CustomWorkflow, HotkeyAction, HotkeyBinding,
    HotkeySettings, HotkeyTaskOverride, WorkflowActionKind,
};
pub use i18n::{tr, UiLanguage};
pub use settings::{
    default_output_directory, expand_filename_template, AfterCaptureTasks, AfterUploadTasks,
    AppSettings, AudioOnlyFormat, CustomThemeColors, FfmpegVideoCodec, FilenameContext,
    GifSettings, ImageFormatSetting, ScrollMethodSetting, ThemeMode, TrayClickAction,
    UrlCopyFormat, VideoCodec, VideoContainer, VideoSettings, WebcamCorner,
};