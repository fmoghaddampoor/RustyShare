use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Actions that can be bound to global system-wide hotkeys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyAction {
    CaptureRegion,
    RepeatLastRegion,
    CaptureFullscreen,
    CaptureMonitor,
    CaptureActiveWindow,
    OcrRegion,
    RecordVideoRegion,
    RecordVideoFullscreen,
    RecordGifRegion,
    RecordAudio,
    StopRecording,
    OpenLastInEditor,
}

impl HotkeyAction {
    /// Returns all hotkey actions in display order.
    pub fn all() -> &'static [HotkeyAction] {
        &[
            HotkeyAction::CaptureRegion,
            HotkeyAction::RepeatLastRegion,
            HotkeyAction::CaptureFullscreen,
            HotkeyAction::CaptureMonitor,
            HotkeyAction::CaptureActiveWindow,
            HotkeyAction::OcrRegion,
            HotkeyAction::RecordVideoRegion,
            HotkeyAction::RecordVideoFullscreen,
            HotkeyAction::RecordGifRegion,
            HotkeyAction::RecordAudio,
            HotkeyAction::StopRecording,
            HotkeyAction::OpenLastInEditor,
        ]
    }

    /// Human-readable label shown in Hotkey Settings, Home Card, and Tray Menu.
    pub fn label(self) -> &'static str {
        match self {
            HotkeyAction::CaptureRegion => "Capture Region (Live Annotate)",
            HotkeyAction::RepeatLastRegion => "Repeat Last Region",
            HotkeyAction::CaptureFullscreen => "Capture Fullscreen",
            HotkeyAction::CaptureMonitor => "Capture Target Monitor",
            HotkeyAction::CaptureActiveWindow => "Capture Active Window",
            HotkeyAction::OcrRegion => "OCR Text from Region",
            HotkeyAction::RecordVideoRegion => "Record Video (Region)",
            HotkeyAction::RecordVideoFullscreen => "Record Video (Fullscreen)",
            HotkeyAction::RecordGifRegion => "Record GIF (Region)",
            HotkeyAction::RecordAudio => "Record Audio Only (WAV/M4A)",
            HotkeyAction::StopRecording => "Stop Active Recording",
            HotkeyAction::OpenLastInEditor => "Open Last Capture in Editor",
        }
    }

    /// Short description of what the action does.
    pub fn description(self) -> &'static str {
        match self {
            HotkeyAction::CaptureRegion => "Select a screen region and annotate immediately",
            HotkeyAction::RepeatLastRegion => "Re-capture the exact last selected region immediately",
            HotkeyAction::CaptureFullscreen => "Capture the entire virtual desktop",
            HotkeyAction::CaptureMonitor => "Capture the configured target monitor",
            HotkeyAction::CaptureActiveWindow => "Capture the currently focused window",
            HotkeyAction::OcrRegion => "Select a screen region and extract text via Windows OCR",
            HotkeyAction::RecordVideoRegion => "Select a region and record MP4/WebM video with audio",
            HotkeyAction::RecordVideoFullscreen => "Record video with audio across the primary screen",
            HotkeyAction::RecordGifRegion => "Select a region and record an animated GIF",
            HotkeyAction::RecordAudio => "Record desktop loopback and microphone audio to WAV or M4A",
            HotkeyAction::StopRecording => "Stop any active video, GIF, or audio recording",
            HotkeyAction::OpenLastInEditor => "Open the most recent image capture in the editor",
        }
    }
}

impl fmt::Display for HotkeyAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Optional per-hotkey task overrides and external post-capture CLI action.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyTaskOverride {
    pub enabled: bool,
    pub copy_image_to_clipboard: Option<bool>,
    pub save_image_to_file: Option<bool>,
    pub open_in_editor: Option<bool>,
    pub auto_upload: Option<bool>,
    pub filename_template: Option<String>,
    pub apply_image_effect: Option<bool>,
    pub external_cli_command: Option<String>,
    pub output_directory: Option<std::path::PathBuf>,
    pub capture_cursor: Option<bool>,
    pub image_format: Option<crate::config::ImageFormatSetting>,
    pub upload_provider: Option<crate::uploader::UploaderProvider>,
    pub after_upload: Option<crate::config::AfterUploadTasks>,
    pub copy_uploaded_url: Option<bool>,
}

/// Serializable keybinding definition for a global hotkey.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyBinding {
    pub enabled: bool,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub super_key: bool,
    pub key: String,
    #[serde(default)]
    pub task_override: Option<HotkeyTaskOverride>,
}

impl HotkeyBinding {
    /// Creates a new enabled hotkey binding.
    pub fn new(ctrl: bool, shift: bool, alt: bool, super_key: bool, key: &str) -> Self {
        Self {
            enabled: true,
            ctrl,
            shift,
            alt,
            super_key,
            key: key.to_string(),
            task_override: None,
        }
    }

    /// Creates a disabled empty binding.
    pub fn disabled() -> Self {
        Self {
            enabled: false,
            ctrl: false,
            shift: false,
            alt: false,
            super_key: false,
            key: String::new(),
            task_override: None,
        }
    }

    /// Formats the binding cleanly for UI display (e.g. "Ctrl + Shift + S").
    pub fn display_string(&self) -> String {
        if self.key.trim().is_empty() {
            return "None".to_string();
        }
        let mut parts: Vec<&str> = Vec::new();
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        if self.super_key {
            parts.push("Win");
        }
        parts.push(self.key.trim());
        parts.join(" + ")
    }

    /// Converts this binding into a `global_hotkey::hotkey::HotKey` when enabled and valid.
    pub fn to_global_hotkey(&self) -> Result<Option<HotKey>, String> {
        if !self.enabled || self.key.trim().is_empty() {
            return Ok(None);
        }
        let code = parse_key_code(self.key.trim())?;
        let mut modifiers = Modifiers::empty();
        if self.ctrl {
            modifiers |= Modifiers::CONTROL;
        }
        if self.shift {
            modifiers |= Modifiers::SHIFT;
        }
        if self.alt {
            modifiers |= Modifiers::ALT;
        }
        if self.super_key {
            modifiers |= Modifiers::SUPER;
        }
        let mods_opt = if modifiers.is_empty() {
            None
        } else {
            Some(modifiers)
        };
        Ok(Some(HotKey::new(mods_opt, code)))
    }
}

/// Actions available to unlimited user-created `CustomWorkflow` profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowActionKind {
    #[default]
    CaptureRegion,
    CaptureRegionLight,
    RepeatLastRegion,
    CaptureFullscreen,
    CaptureMonitor,
    CaptureActiveWindow,
    /// Capture a rectangle configured in the workflow.
    CaptureCustomRegion,
    ScrollingCapture,
    ScreenRuler,
    ScanQrRegion,
    OcrRegion,
    ColorPicker,
    PinRegion,
    RecordVideoRegion,
    RecordVideoFullscreen,
    /// Start video recording at the visible bounds of the foreground window.
    RecordVideoActiveWindow,
    /// Start video recording at the previous selection or prompt for a region.
    RecordVideoLastRegion,
    /// Record video from a rectangle configured in the workflow.
    RecordVideoCustomRegion,
    RecordGifRegion,
    /// Start GIF recording at the visible bounds of the foreground window.
    RecordGifActiveWindow,
    /// Start GIF recording at the previous selection or prompt for a region.
    RecordGifLastRegion,
    /// Record GIF frames from a rectangle configured in the workflow.
    RecordGifCustomRegion,
    RecordAudio,
    StopRecording,
    TogglePauseRecording,
    ToggleAutoCapture,
    UploadClipboard,
    UploadFile,
    /// Open the new text upload dialog.
    UploadText,
    /// Open the dialog for downloading and uploading a URL.
    UploadFromUrl,
    /// Show transfer progress, results, and cancellation controls.
    OpenUploadQueue,
    /// Cancel active uploads and clear pending confirmations.
    StopUploads,
    /// Shorten the HTTP(S) link in the clipboard and copy the result.
    ShortenClipboardUrl,
    /// Open the capture history.
    OpenHistory,
    /// Open the layered photo editor.
    OpenPhotoEditor,
    /// Open the background removal tool.
    OpenBackgroundRemover,
    OpenLastInEditor,
}

impl WorkflowActionKind {
    /// Returns all workflow actions in UI order.
    pub fn all() -> &'static [WorkflowActionKind] {
        &[
            WorkflowActionKind::CaptureRegion,
            WorkflowActionKind::CaptureRegionLight,
            WorkflowActionKind::RepeatLastRegion,
            WorkflowActionKind::CaptureFullscreen,
            WorkflowActionKind::CaptureMonitor,
            WorkflowActionKind::CaptureActiveWindow,
            WorkflowActionKind::CaptureCustomRegion,
            WorkflowActionKind::ScrollingCapture,
            WorkflowActionKind::ScreenRuler,
            WorkflowActionKind::ScanQrRegion,
            WorkflowActionKind::OcrRegion,
            WorkflowActionKind::ColorPicker,
            WorkflowActionKind::PinRegion,
            WorkflowActionKind::RecordVideoRegion,
            WorkflowActionKind::RecordVideoFullscreen,
            WorkflowActionKind::RecordVideoActiveWindow,
            WorkflowActionKind::RecordVideoLastRegion,
            WorkflowActionKind::RecordVideoCustomRegion,
            WorkflowActionKind::RecordGifRegion,
            WorkflowActionKind::RecordGifActiveWindow,
            WorkflowActionKind::RecordGifLastRegion,
            WorkflowActionKind::RecordGifCustomRegion,
            WorkflowActionKind::RecordAudio,
            WorkflowActionKind::StopRecording,
            WorkflowActionKind::TogglePauseRecording,
            WorkflowActionKind::ToggleAutoCapture,
            WorkflowActionKind::UploadClipboard,
            WorkflowActionKind::UploadFile,
            WorkflowActionKind::UploadText,
            WorkflowActionKind::UploadFromUrl,
            WorkflowActionKind::OpenUploadQueue,
            WorkflowActionKind::StopUploads,
            WorkflowActionKind::ShortenClipboardUrl,
            WorkflowActionKind::OpenHistory,
            WorkflowActionKind::OpenPhotoEditor,
            WorkflowActionKind::OpenBackgroundRemover,
            WorkflowActionKind::OpenLastInEditor,
        ]
    }

    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            WorkflowActionKind::CaptureRegion => "Capture Region (Annotate)",
            WorkflowActionKind::CaptureRegionLight => "Capture Region (Light / Instant)",
            WorkflowActionKind::RepeatLastRegion => "Repeat Last Region",
            WorkflowActionKind::CaptureFullscreen => "Capture Fullscreen",
            WorkflowActionKind::CaptureMonitor => "Capture Target Monitor",
            WorkflowActionKind::CaptureActiveWindow => "Capture Active Window",
            WorkflowActionKind::CaptureCustomRegion => "Capture Custom Region",
            WorkflowActionKind::ScrollingCapture => "Scrolling Capture",
            WorkflowActionKind::ScreenRuler => "Screen Ruler",
            WorkflowActionKind::ScanQrRegion => "Scan QR Code (Region)",
            WorkflowActionKind::OcrRegion => "OCR Text (Region)",
            WorkflowActionKind::ColorPicker => "Screen Color Picker",
            WorkflowActionKind::PinRegion => "Pin Region to Screen",
            WorkflowActionKind::RecordVideoRegion => "Record Video (Region)",
            WorkflowActionKind::RecordVideoFullscreen => "Record Video (Fullscreen)",
            WorkflowActionKind::RecordVideoActiveWindow => "Record Video (Active Window)",
            WorkflowActionKind::RecordVideoLastRegion => "Record Video (Last Region)",
            WorkflowActionKind::RecordVideoCustomRegion => "Record Video (Custom Region)",
            WorkflowActionKind::RecordGifRegion => "Record GIF (Region)",
            WorkflowActionKind::RecordGifActiveWindow => "Record GIF (Active Window)",
            WorkflowActionKind::RecordGifLastRegion => "Record GIF (Last Region)",
            WorkflowActionKind::RecordGifCustomRegion => "Record GIF (Custom Region)",
            WorkflowActionKind::RecordAudio => "Record Audio Only",
            WorkflowActionKind::StopRecording => "Stop Active Recording",
            WorkflowActionKind::TogglePauseRecording => "Pause / Resume Recording",
            WorkflowActionKind::ToggleAutoCapture => "Toggle Auto Capture",
            WorkflowActionKind::UploadClipboard => "Upload Clipboard",
            WorkflowActionKind::UploadFile => "Upload File...",
            WorkflowActionKind::UploadText => "Upload Text...",
            WorkflowActionKind::UploadFromUrl => "Upload From URL...",
            WorkflowActionKind::OpenUploadQueue => "Open Upload Queue",
            WorkflowActionKind::StopUploads => "Stop Uploads",
            WorkflowActionKind::ShortenClipboardUrl => "Shorten Clipboard URL",
            WorkflowActionKind::OpenHistory => "Open History",
            WorkflowActionKind::OpenPhotoEditor => "Open Photo Editor",
            WorkflowActionKind::OpenBackgroundRemover => "Open Background Remover",
            WorkflowActionKind::OpenLastInEditor => "Open Last Capture in Editor",
        }
    }
}

/// User-defined ShareX-style custom hotkey workflow profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomWorkflow {
    pub id: String,
    pub name: String,
    pub action: WorkflowActionKind,
    pub binding: HotkeyBinding,
    pub task_override: HotkeyTaskOverride,
    /// Preset rectangle in virtual desktop pixels, including negative monitor origins.
    pub region: crate::capture::CaptureRect,
}

impl Default for CustomWorkflow {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: "Custom Workflow".to_string(),
            action: WorkflowActionKind::CaptureRegion,
            binding: HotkeyBinding::disabled(),
            task_override: HotkeyTaskOverride::default(),
            region: crate::capture::CaptureRect::new(0, 0, 1280, 720),
        }
    }
}

/// Complete set of configurable hotkey bindings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeySettings {
    pub capture_region: HotkeyBinding,
    #[serde(default = "default_repeat_last_region")]
    pub repeat_last_region: HotkeyBinding,
    pub capture_fullscreen: HotkeyBinding,
    #[serde(default = "default_capture_monitor")]
    pub capture_monitor: HotkeyBinding,
    pub capture_active_window: HotkeyBinding,
    pub ocr_region: HotkeyBinding,
    pub record_video_region: HotkeyBinding,
    pub record_video_fullscreen: HotkeyBinding,
    pub record_gif_region: HotkeyBinding,
    #[serde(default = "default_record_audio")]
    pub record_audio: HotkeyBinding,
    pub stop_recording: HotkeyBinding,
    pub open_last_in_editor: HotkeyBinding,
    #[serde(default)]
    pub custom_workflows: Vec<CustomWorkflow>,
}

fn default_repeat_last_region() -> HotkeyBinding {
    HotkeyBinding::new(true, true, false, false, "L")
}

fn default_capture_monitor() -> HotkeyBinding {
    HotkeyBinding::new(true, false, true, false, "M")
}

fn default_record_audio() -> HotkeyBinding {
    HotkeyBinding::new(true, true, false, false, "U")
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self {
            capture_region: HotkeyBinding::new(true, true, false, false, "S"),
            repeat_last_region: default_repeat_last_region(),
            capture_fullscreen: HotkeyBinding::new(true, true, false, false, "F"),
            capture_monitor: default_capture_monitor(),
            capture_active_window: HotkeyBinding::new(true, true, false, false, "W"),
            ocr_region: HotkeyBinding::new(true, true, false, false, "O"),
            record_video_region: HotkeyBinding::new(true, true, false, false, "R"),
            record_video_fullscreen: HotkeyBinding::new(true, false, true, false, "R"),
            record_gif_region: HotkeyBinding::new(true, true, false, false, "G"),
            record_audio: default_record_audio(),
            stop_recording: HotkeyBinding::new(true, true, false, false, "X"),
            open_last_in_editor: HotkeyBinding::new(true, true, false, false, "E"),
            custom_workflows: Vec::new(),
        }
    }
}

impl HotkeySettings {
    /// Returns a reference to the binding for the specified action.
    pub fn get(&self, action: HotkeyAction) -> &HotkeyBinding {
        match action {
            HotkeyAction::CaptureRegion => &self.capture_region,
            HotkeyAction::RepeatLastRegion => &self.repeat_last_region,
            HotkeyAction::CaptureFullscreen => &self.capture_fullscreen,
            HotkeyAction::CaptureMonitor => &self.capture_monitor,
            HotkeyAction::CaptureActiveWindow => &self.capture_active_window,
            HotkeyAction::OcrRegion => &self.ocr_region,
            HotkeyAction::RecordVideoRegion => &self.record_video_region,
            HotkeyAction::RecordVideoFullscreen => &self.record_video_fullscreen,
            HotkeyAction::RecordGifRegion => &self.record_gif_region,
            HotkeyAction::RecordAudio => &self.record_audio,
            HotkeyAction::StopRecording => &self.stop_recording,
            HotkeyAction::OpenLastInEditor => &self.open_last_in_editor,
        }
    }

    /// Returns a mutable reference to the binding for the specified action.
    pub fn get_mut(&mut self, action: HotkeyAction) -> &mut HotkeyBinding {
        match action {
            HotkeyAction::CaptureRegion => &mut self.capture_region,
            HotkeyAction::RepeatLastRegion => &mut self.repeat_last_region,
            HotkeyAction::CaptureFullscreen => &mut self.capture_fullscreen,
            HotkeyAction::CaptureMonitor => &mut self.capture_monitor,
            HotkeyAction::CaptureActiveWindow => &mut self.capture_active_window,
            HotkeyAction::OcrRegion => &mut self.ocr_region,
            HotkeyAction::RecordVideoRegion => &mut self.record_video_region,
            HotkeyAction::RecordVideoFullscreen => &mut self.record_video_fullscreen,
            HotkeyAction::RecordGifRegion => &mut self.record_gif_region,
            HotkeyAction::RecordAudio => &mut self.record_audio,
            HotkeyAction::StopRecording => &mut self.stop_recording,
            HotkeyAction::OpenLastInEditor => &mut self.open_last_in_editor,
        }
    }
}

/// Converts an `egui::Key` pressed during hotkey capture into a canonical binding name.
pub fn egui_key_to_binding_name(key: egui::Key) -> Option<String> {
    let name = match key {
        egui::Key::A => "A",
        egui::Key::B => "B",
        egui::Key::C => "C",
        egui::Key::D => "D",
        egui::Key::E => "E",
        egui::Key::F => "F",
        egui::Key::G => "G",
        egui::Key::H => "H",
        egui::Key::I => "I",
        egui::Key::J => "J",
        egui::Key::K => "K",
        egui::Key::L => "L",
        egui::Key::M => "M",
        egui::Key::N => "N",
        egui::Key::O => "O",
        egui::Key::P => "P",
        egui::Key::Q => "Q",
        egui::Key::R => "R",
        egui::Key::S => "S",
        egui::Key::T => "T",
        egui::Key::U => "U",
        egui::Key::V => "V",
        egui::Key::W => "W",
        egui::Key::X => "X",
        egui::Key::Y => "Y",
        egui::Key::Z => "Z",
        egui::Key::Num0 => "0",
        egui::Key::Num1 => "1",
        egui::Key::Num2 => "2",
        egui::Key::Num3 => "3",
        egui::Key::Num4 => "4",
        egui::Key::Num5 => "5",
        egui::Key::Num6 => "6",
        egui::Key::Num7 => "7",
        egui::Key::Num8 => "8",
        egui::Key::Num9 => "9",
        egui::Key::F1 => "F1",
        egui::Key::F2 => "F2",
        egui::Key::F3 => "F3",
        egui::Key::F4 => "F4",
        egui::Key::F5 => "F5",
        egui::Key::F6 => "F6",
        egui::Key::F7 => "F7",
        egui::Key::F8 => "F8",
        egui::Key::F9 => "F9",
        egui::Key::F10 => "F10",
        egui::Key::F11 => "F11",
        egui::Key::F12 => "F12",
        egui::Key::Space => "Space",
        egui::Key::Tab => "Tab",
        egui::Key::Insert => "Insert",
        egui::Key::Delete => "Delete",
        egui::Key::Home => "Home",
        egui::Key::End => "End",
        egui::Key::PageUp => "PageUp",
        egui::Key::PageDown => "PageDown",
        egui::Key::ArrowUp => "Up",
        egui::Key::ArrowDown => "Down",
        egui::Key::ArrowLeft => "Left",
        egui::Key::ArrowRight => "Right",
        egui::Key::Minus => "Minus",
        egui::Key::Plus | egui::Key::Equals => "Equal",
        egui::Key::OpenBracket => "BracketLeft",
        egui::Key::CloseBracket => "BracketRight",
        egui::Key::Backslash => "Backslash",
        egui::Key::Semicolon => "Semicolon",
        egui::Key::Quote => "Quote",
        egui::Key::Comma => "Comma",
        egui::Key::Period => "Period",
        egui::Key::Slash => "Slash",
        egui::Key::Backtick => "Backquote",
        _ => return None,
    };
    Some(name.to_string())
}

/// Parses a canonical key name string into a `global_hotkey::hotkey::Code`.
pub fn parse_key_code(name: &str) -> Result<Code, String> {
    let normalized = name.trim().to_ascii_uppercase();
    let code = match normalized.as_str() {
        "A" => Code::KeyA,
        "B" => Code::KeyB,
        "C" => Code::KeyC,
        "D" => Code::KeyD,
        "E" => Code::KeyE,
        "F" => Code::KeyF,
        "G" => Code::KeyG,
        "H" => Code::KeyH,
        "I" => Code::KeyI,
        "J" => Code::KeyJ,
        "K" => Code::KeyK,
        "L" => Code::KeyL,
        "M" => Code::KeyM,
        "N" => Code::KeyN,
        "O" => Code::KeyO,
        "P" => Code::KeyP,
        "Q" => Code::KeyQ,
        "R" => Code::KeyR,
        "S" => Code::KeyS,
        "T" => Code::KeyT,
        "U" => Code::KeyU,
        "V" => Code::KeyV,
        "W" => Code::KeyW,
        "X" => Code::KeyX,
        "Y" => Code::KeyY,
        "Z" => Code::KeyZ,
        "0" | "DIGIT0" => Code::Digit0,
        "1" | "DIGIT1" => Code::Digit1,
        "2" | "DIGIT2" => Code::Digit2,
        "3" | "DIGIT3" => Code::Digit3,
        "4" | "DIGIT4" => Code::Digit4,
        "5" | "DIGIT5" => Code::Digit5,
        "6" | "DIGIT6" => Code::Digit6,
        "7" | "DIGIT7" => Code::Digit7,
        "8" | "DIGIT8" => Code::Digit8,
        "9" | "DIGIT9" => Code::Digit9,
        "F1" => Code::F1,
        "F2" => Code::F2,
        "F3" => Code::F3,
        "F4" => Code::F4,
        "F5" => Code::F5,
        "F6" => Code::F6,
        "F7" => Code::F7,
        "F8" => Code::F8,
        "F9" => Code::F9,
        "F10" => Code::F10,
        "F11" => Code::F11,
        "F12" => Code::F12,
        "PRINTSCREEN" | "PRTSC" | "SNAPSHOT" => Code::PrintScreen,
        "SPACE" => Code::Space,
        "TAB" => Code::Tab,
        "INSERT" => Code::Insert,
        "DELETE" => Code::Delete,
        "HOME" => Code::Home,
        "END" => Code::End,
        "PAGEUP" => Code::PageUp,
        "PAGEDOWN" => Code::PageDown,
        "UP" | "ARROWUP" => Code::ArrowUp,
        "DOWN" | "ARROWDOWN" => Code::ArrowDown,
        "LEFT" | "ARROWLEFT" => Code::ArrowLeft,
        "RIGHT" | "ARROWRIGHT" => Code::ArrowRight,
        "MINUS" => Code::Minus,
        "EQUAL" | "EQUALS" | "PLUS" => Code::Equal,
        "BRACKETLEFT" => Code::BracketLeft,
        "BRACKETRIGHT" => Code::BracketRight,
        "BACKSLASH" => Code::Backslash,
        "SEMICOLON" => Code::Semicolon,
        "QUOTE" => Code::Quote,
        "COMMA" => Code::Comma,
        "PERIOD" => Code::Period,
        "SLASH" => Code::Slash,
        "BACKQUOTE" | "BACKTICK" => Code::Backquote,
        "PAUSE" => Code::Pause,
        "SCROLLLOCK" => Code::ScrollLock,
        "NUMPAD0" => Code::Numpad0,
        "NUMPAD1" => Code::Numpad1,
        "NUMPAD2" => Code::Numpad2,
        "NUMPAD3" => Code::Numpad3,
        "NUMPAD4" => Code::Numpad4,
        "NUMPAD5" => Code::Numpad5,
        "NUMPAD6" => Code::Numpad6,
        "NUMPAD7" => Code::Numpad7,
        "NUMPAD8" => Code::Numpad8,
        "NUMPAD9" => Code::Numpad9,
        _ => return Err(format!("Unsupported hotkey key name: '{name}'")),
    };
    Ok(code)
}
