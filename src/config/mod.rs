pub mod hotkeys;
pub mod settings;

pub use hotkeys::{
    egui_key_to_binding_name, parse_key_code, HotkeyAction, HotkeyBinding, HotkeySettings,
    HotkeyTaskOverride,
};
pub use settings::{
    default_output_directory, expand_filename_template, AfterCaptureTasks, AppSettings,
    AudioOnlyFormat, FilenameContext, GifSettings, ImageFormatSetting, ThemeMode, VideoCodec,
    VideoContainer, VideoSettings, WebcamCorner,
};