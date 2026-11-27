pub mod hotkeys;
pub mod settings;

pub use hotkeys::{
    egui_key_to_binding_name, parse_key_code, HotkeyAction, HotkeyBinding, HotkeySettings,
};
pub use settings::{
    default_output_directory, AfterCaptureTasks, AppSettings, GifSettings, ImageFormatSetting,
    ThemeMode, VideoSettings,
};