/// Audio-only recording and WAV or M4A export.
pub mod audio_only;
/// Screen capture and encoding for animated GIF recordings.
pub mod gif_recorder;
/// Input, webcam, and live drawing overlays for recordings.
pub mod overlays;
/// Video trimming, conversion, and contact-sheet export.
pub mod postprocess;
/// Video capture and Media Foundation or FFmpeg encoding.
pub mod video_mp4;
/// Windows camera enumeration and frame capture.
pub mod webcam;

use crate::audio::AudioControlCmd;
use crate::capture::CaptureRect;
use crate::config::AppSettings;
use crate::recording::audio_only::{build_audio_thread_state, run_audio_only_recording_thread};
use crate::recording::gif_recorder::run_gif_recording_thread;
pub use crate::recording::overlays::{
    paint_webcam_pip_on_bgra_bottom_up, InputOverlayTracker, LiveDrawingStroke,
};
pub use crate::recording::postprocess::{
    convert_mp4_to_gif, convert_video_file, edit_video_advanced, generate_video_contact_sheet,
    trim_mp4_clip, PostProcessResult,
};
pub use crate::recording::video_mp4::{
    build_ffmpeg_record_args, build_video_thread_state, resolve_ffmpeg_exe,
    run_video_recording_thread,
};
pub use crate::recording::webcam::{list_webcam_devices, WebcamCapturer, WebcamDeviceInfo};
use crossbeam_channel::{Receiver, Sender};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// Active or completed recording media type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordingMode {
    Video,
    Gif,
    Audio,
}

/// Summary of a finalized video or GIF recording.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletedRecording {
    pub mode: RecordingMode,
    pub file_path: PathBuf,
    pub thumbnail_path: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    pub duration_secs: f64,
}

/// Thread-safe status counters shared with the Recording HUD.
pub struct RecordingState {
    pub mode: RecordingMode,
    pub rect: CaptureRect,
    pub stop_flag: Arc<AtomicBool>,
    pub paused_flag: Arc<AtomicBool>,
    pub elapsed_ms: Arc<AtomicU64>,
    pub desktop_peak_bits: Arc<AtomicU32>,
    pub mic_peak_bits: Arc<AtomicU32>,
    pub desktop_raw_peak_bits: Arc<AtomicU32>,
    pub mic_raw_peak_bits: Arc<AtomicU32>,
    pub desktop_muted: Arc<AtomicBool>,
    pub mic_muted: Arc<AtomicBool>,
    pub desktop_available: Arc<AtomicBool>,
    pub mic_available: Arc<AtomicBool>,
    pub desktop_wave: Arc<Mutex<[f32; 16]>>,
    pub mic_wave: Arc<Mutex<[f32; 16]>>,
    pub live_strokes: Arc<Mutex<Vec<LiveDrawingStroke>>>,
    pub drawing_enabled: Arc<AtomicBool>,
    pub draw_color_rgba: Arc<Mutex<[u8; 4]>>,
    pub highlight_clicks: Arc<AtomicBool>,
    pub show_keystrokes: Arc<AtomicBool>,
    audio_cmd_tx: Option<Sender<AudioControlCmd>>,
}

impl RecordingState {
    fn new(mode: RecordingMode, rect: CaptureRect, audio_cmd_tx: Option<Sender<AudioControlCmd>>) -> Self {
        Self {
            mode,
            rect,
            stop_flag: Arc::new(AtomicBool::new(false)),
            paused_flag: Arc::new(AtomicBool::new(false)),
            elapsed_ms: Arc::new(AtomicU64::new(0)),
            desktop_peak_bits: Arc::new(AtomicU32::new(0.0f32.to_bits())),
            mic_peak_bits: Arc::new(AtomicU32::new(0.0f32.to_bits())),
            desktop_raw_peak_bits: Arc::new(AtomicU32::new(0.0f32.to_bits())),
            mic_raw_peak_bits: Arc::new(AtomicU32::new(0.0f32.to_bits())),
            desktop_muted: Arc::new(AtomicBool::new(false)),
            mic_muted: Arc::new(AtomicBool::new(false)),
            desktop_available: Arc::new(AtomicBool::new(false)),
            mic_available: Arc::new(AtomicBool::new(false)),
            desktop_wave: Arc::new(Mutex::new([0.0f32; 16])),
            mic_wave: Arc::new(Mutex::new([0.0f32; 16])),
            live_strokes: Arc::new(Mutex::new(Vec::new())),
            drawing_enabled: Arc::new(AtomicBool::new(false)),
            draw_color_rgba: Arc::new(Mutex::new([239, 68, 68, 255])),
            highlight_clicks: Arc::new(AtomicBool::new(true)),
            show_keystrokes: Arc::new(AtomicBool::new(false)),
            audio_cmd_tx,
        }
    }

    /// Sends a live audio control command to the recording thread (mute, unmute, switch device).
    pub fn send_audio_cmd(&self, cmd: AudioControlCmd) {
        match &cmd {
            AudioControlCmd::SetDesktopMuted(m) => self.desktop_muted.store(*m, Ordering::Relaxed),
            AudioControlCmd::SetMicMuted(m) => self.mic_muted.store(*m, Ordering::Relaxed),
            _ => {}
        }
        if let Some(ref tx) = self.audio_cmd_tx {
            let _ = tx.send(cmd);
        }
    }

    /// Returns active elapsed seconds.
    pub fn elapsed_secs(&self) -> f64 {
        self.elapsed_ms.load(Ordering::Relaxed) as f64 / 1000.0
    }

    /// Returns whether the recording is currently paused.
    pub fn is_paused(&self) -> bool {
        self.paused_flag.load(Ordering::Relaxed)
    }

    /// Returns whether the recording has been asked to stop and save.
    pub fn is_stopping(&self) -> bool {
        self.stop_flag.load(Ordering::Relaxed)
    }

    /// Returns whether desktop audio is muted during recording.
    pub fn is_desktop_muted(&self) -> bool {
        self.desktop_muted.load(Ordering::Relaxed)
    }

    /// Returns whether microphone audio is muted during recording.
    pub fn is_mic_muted(&self) -> bool {
        self.mic_muted.load(Ordering::Relaxed)
    }

    /// Returns true when a desktop loopback device is active.
    pub fn is_desktop_available(&self) -> bool {
        self.desktop_available.load(Ordering::Relaxed)
    }

    /// Returns true when a microphone input device is active.
    pub fn is_mic_available(&self) -> bool {
        self.mic_available.load(Ordering::Relaxed)
    }

    /// Toggles desktop audio mute state and notifies the recording mixer.
    pub fn toggle_desktop_mute(&self) -> bool {
        let next = !self.is_desktop_muted();
        self.send_audio_cmd(AudioControlCmd::SetDesktopMuted(next));
        next
    }

    /// Toggles microphone audio mute state and notifies the recording mixer.
    pub fn toggle_mic_mute(&self) -> bool {
        let next = !self.is_mic_muted();
        self.send_audio_cmd(AudioControlCmd::SetMicMuted(next));
        next
    }

    /// Returns current recorded desktop audio peak (`0.0..=1.0`).
    pub fn desktop_peak(&self) -> f32 {
        f32::from_bits(self.desktop_peak_bits.load(Ordering::Relaxed))
    }

    /// Returns current recorded microphone audio peak (`0.0..=1.0`).
    pub fn mic_peak(&self) -> f32 {
        f32::from_bits(self.mic_peak_bits.load(Ordering::Relaxed))
    }

    /// Returns raw unmuted desktop audio peak (`0.0..=1.0`) for sound-detection alerts.
    pub fn desktop_raw_peak(&self) -> f32 {
        f32::from_bits(self.desktop_raw_peak_bits.load(Ordering::Relaxed))
    }

    /// Returns raw unmuted microphone peak (`0.0..=1.0`) for voice-detection alerts.
    pub fn mic_raw_peak(&self) -> f32 {
        f32::from_bits(self.mic_raw_peak_bits.load(Ordering::Relaxed))
    }

    /// Returns the 16-bar live desktop audio waveform (`0.0..=1.0`).
    pub fn desktop_waveform(&self) -> [f32; 16] {
        self.desktop_wave.lock().map(|g| *g).unwrap_or([0.0; 16])
    }

    /// Returns the 16-bar live microphone waveform (`0.0..=1.0`).
    pub fn mic_waveform(&self) -> [f32; 16] {
        self.mic_wave.lock().map(|g| *g).unwrap_or([0.0; 16])
    }
}

struct ActiveSession {
    state: Arc<RecordingState>,
    handle: JoinHandle<Result<CompletedRecording, String>>,
}

/// Coordinates at most one active video or GIF recording session.
pub struct RecordingManager {
    active: Option<ActiveSession>,
}

impl Default for RecordingManager {
    fn default() -> Self {
        Self::new()
    }
}

impl RecordingManager {
    /// Creates an idle `RecordingManager`.
    pub fn new() -> Self {
        Self { active: None }
    }

    /// Returns true if a recording is currently running (even if paused).
    pub fn is_recording(&self) -> bool {
        self.active.is_some()
    }

    /// Returns shared state of the active recording if any.
    pub fn state(&self) -> Option<&Arc<RecordingState>> {
        self.active.as_ref().map(|s| &s.state)
    }

    /// Starts a video+audio recording for `rect` using the configured container/codec and overlays.
    pub fn start_video(
        &mut self,
        rect: CaptureRect,
        settings: &AppSettings,
        max_duration_secs: Option<f64>,
    ) -> Result<PathBuf, String> {
        if self.active.is_some() {
            return Err("A recording is already in progress".to_string());
        }
        let ext = settings.video.container.extension();
        let output_path = settings.generate_output_path(ext)?;
        let thumb_name = format!(
            "{}_thumb.png",
            output_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("video")
        );
        let thumbnail_path = AppSettings::thumbnails_directory().join(thumb_name);
        let (audio_cmd_tx, audio_cmd_rx): (Sender<AudioControlCmd>, Receiver<AudioControlCmd>) =
            crossbeam_channel::unbounded();
        let state = Arc::new(RecordingState::new(
            RecordingMode::Video,
            rect,
            Some(audio_cmd_tx),
        ));
        state
            .desktop_muted
            .store(!settings.video.record_desktop_audio, Ordering::Relaxed);
        state
            .mic_muted
            .store(!settings.video.record_microphone, Ordering::Relaxed);
        state
            .highlight_clicks
            .store(settings.video.highlight_mouse_clicks, Ordering::Relaxed);
        state
            .show_keystrokes
            .store(settings.video.show_keystrokes_overlay, Ordering::Relaxed);
        let thread_state = build_video_thread_state(&state, audio_cmd_rx);
        let handle = run_video_recording_thread(
            rect,
            output_path.clone(),
            thumbnail_path,
            settings.video.clone(),
            settings.use_dxgi_capture,
            max_duration_secs,
            thread_state,
        );
        self.active = Some(ActiveSession { state, handle });
        Ok(output_path)
    }

    /// Starts an audio-only (`.wav` or `.m4a`) recording of desktop + microphone audio.
    pub fn start_audio_only(
        &mut self,
        settings: &AppSettings,
        max_duration_secs: Option<f64>,
    ) -> Result<PathBuf, String> {
        if self.active.is_some() {
            return Err("A recording is already in progress".to_string());
        }
        let ext = settings.video.audio_only_format.extension();
        let output_path = settings.generate_output_path(ext)?;
        let (audio_cmd_tx, audio_cmd_rx): (Sender<AudioControlCmd>, Receiver<AudioControlCmd>) =
            crossbeam_channel::unbounded();
        let rect = CaptureRect {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        };
        let state = Arc::new(RecordingState::new(
            RecordingMode::Audio,
            rect,
            Some(audio_cmd_tx),
        ));
        state
            .desktop_muted
            .store(!settings.video.record_desktop_audio, Ordering::Relaxed);
        state
            .mic_muted
            .store(!settings.video.record_microphone, Ordering::Relaxed);
        let thread_state = build_audio_thread_state(&state, audio_cmd_rx);
        let handle = run_audio_only_recording_thread(
            output_path.clone(),
            settings.video.clone(),
            max_duration_secs,
            thread_state,
        );
        self.active = Some(ActiveSession { state, handle });
        Ok(output_path)
    }

    /// Starts an animated GIF recording for `rect`.
    pub fn start_gif(
        &mut self,
        rect: CaptureRect,
        settings: &AppSettings,
        max_duration_secs: Option<f64>,
    ) -> Result<PathBuf, String> {
        if self.active.is_some() {
            return Err("A recording is already in progress".to_string());
        }
        let output_path = settings.generate_output_path("gif")?;
        let thumb_name = format!(
            "{}_thumb.png",
            output_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("gif")
        );
        let thumbnail_path = AppSettings::thumbnails_directory().join(thumb_name);
        let state = Arc::new(RecordingState::new(RecordingMode::Gif, rect, None));
        let handle = run_gif_recording_thread(
            rect,
            output_path.clone(),
            thumbnail_path,
            settings.gif.clone(),
            max_duration_secs,
            Arc::clone(&state),
        );
        self.active = Some(ActiveSession { state, handle });
        Ok(output_path)
    }

    /// Toggles pause/resume on the active recording.
    pub fn toggle_pause(&self) -> Option<bool> {
        let session = self.active.as_ref()?;
        let next = !session.state.paused_flag.load(Ordering::Relaxed);
        session.state.paused_flag.store(next, Ordering::Relaxed);
        Some(next)
    }

    /// Requests a stop while leaving finalization on the recording thread.
    pub fn request_stop(&self) -> bool {
        let Some(session) = self.active.as_ref() else {
            return false;
        };
        session.state.stop_flag.store(true, Ordering::Relaxed);
        true
    }

    /// Checks whether a background recording has finished and its result is available.
    pub fn poll_finished(&mut self) -> Option<Result<CompletedRecording, String>> {
        let finished = self
            .active
            .as_ref()
            .is_some_and(|s| s.handle.is_finished());
        if !finished {
            return None;
        }
        let session = self.active.take()?;
        match session.handle.join() {
            Ok(res) => Some(res),
            Err(_) => Some(Err("Recording thread panicked".to_string())),
        }
    }

    /// Stops the active recording, waits for finalization, and returns the completed media info.
    pub fn stop(&mut self) -> Result<CompletedRecording, String> {
        let session = self
            .active
            .take()
            .ok_or_else(|| "No active recording to stop".to_string())?;
        session.state.stop_flag.store(true, Ordering::Relaxed);
        match session.handle.join() {
            Ok(res) => res,
            Err(_) => Err("Recording thread panicked".to_string()),
        }
    }
}
