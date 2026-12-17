use crate::audio::devices::AudioDeviceKind;
use crate::audio::wasapi_capture::{
    get_distinct_communications_render_device_id, WasapiCaptureStream, AUDIO_CHANNELS,
    AUDIO_SAMPLE_RATE,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Number of stereo `i16` samples in a 20ms audio chunk at 48kHz (`960 * 2`).
pub const CHUNK_SAMPLES_20MS: usize = ((AUDIO_SAMPLE_RATE as usize) / 50) * (AUDIO_CHANNELS as usize);

/// Runtime commands sent mid-recording to enable, mute, or switch audio devices.
#[derive(Debug, Clone)]
pub enum AudioControlCmd {
    SetDesktopMuted(bool),
    SetMicMuted(bool),
    SwitchDesktopDevice(Option<String>),
    SwitchMicDevice(Option<String>),
    RetryDevices,
}

/// Mixes desktop and microphone PCM buffers with independent gains and clamps to `i16`.
pub fn mix_pcm_buffers(
    desktop: &[i16],
    desktop_vol: f32,
    mic: &[i16],
    mic_vol: f32,
    out: &mut [i16],
) {
    let d_gain = desktop_vol.clamp(0.0, 2.0);
    let m_gain = mic_vol.clamp(0.0, 2.0);
    for (idx, slot) in out.iter_mut().enumerate() {
        let d_sample = desktop.get(idx).copied().unwrap_or(0) as f32 * d_gain;
        let m_sample = mic.get(idx).copied().unwrap_or(0) as f32 * m_gain;
        let mixed = (d_sample + m_sample).round().clamp(-32768.0, 32767.0);
        *slot = mixed as i16;
    }
}

/// Computes normalized peak level in `0.0..=1.0` for an interleaved PCM buffer.
pub fn compute_peak_level(samples: &[i16]) -> f32 {
    let max_abs = samples
        .iter()
        .map(|&s| (s as i32).abs())
        .max()
        .unwrap_or(0);
    (max_abs as f32 / 32768.0).clamp(0.0, 1.0)
}

/// Manages simultaneous desktop loopback (+ Teams communications) and microphone streams.
pub struct AudioCaptureMixer {
    desktop: Option<WasapiCaptureStream>,
    desktop_comm: Option<WasapiCaptureStream>,
    mic: Option<WasapiCaptureStream>,
    desktop_device_id: Option<String>,
    mic_device_id: Option<String>,
    desktop_volume: f32,
    mic_volume: f32,
    desktop_muted: Arc<AtomicBool>,
    mic_muted: Arc<AtomicBool>,
    desktop_scratch: Vec<i16>,
    desktop_comm_scratch: Vec<i16>,
    mic_scratch: Vec<i16>,
}

impl AudioCaptureMixer {
    /// Starts requested WASAPI streams; falls back gracefully if any endpoint is absent.
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        record_desktop: bool,
        desktop_device: Option<&str>,
        desktop_volume: f32,
        record_mic: bool,
        mic_device: Option<&str>,
        mic_volume: f32,
        desktop_muted: Arc<AtomicBool>,
        mic_muted: Arc<AtomicBool>,
    ) -> Self {
        let desktop = if record_desktop {
            WasapiCaptureStream::start(AudioDeviceKind::DesktopOutput, desktop_device).ok()
        } else {
            None
        };
        let desktop_comm = if record_desktop && desktop_device.is_none() {
            get_distinct_communications_render_device_id()
                .and_then(|id| WasapiCaptureStream::start(AudioDeviceKind::DesktopOutput, Some(&id)).ok())
        } else {
            None
        };
        let mic = if record_mic {
            match WasapiCaptureStream::start(AudioDeviceKind::MicrophoneInput, mic_device) {
                Ok(stream) => Some(stream),
                Err(err) => {
                    log::warn!("Microphone capture unavailable: {err}");
                    None
                }
            }
        } else {
            None
        };

        Self {
            desktop,
            desktop_comm,
            mic,
            desktop_device_id: desktop_device.map(|s| s.to_string()),
            mic_device_id: mic_device.map(|s| s.to_string()),
            desktop_volume,
            mic_volume,
            desktop_muted,
            mic_muted,
            desktop_scratch: vec![0i16; CHUNK_SAMPLES_20MS],
            desktop_comm_scratch: vec![0i16; CHUNK_SAMPLES_20MS],
            mic_scratch: vec![0i16; CHUNK_SAMPLES_20MS],
        }
    }

    /// Starts BOTH desktop (console + distinct Teams communications) and microphone streams for
    /// live monitoring & voice detection even when muted, so mid-recording unmute works instantaneously.
    #[allow(clippy::too_many_arguments)]
    pub fn start_monitored(
        desktop_device: Option<&str>,
        desktop_volume: f32,
        mic_device: Option<&str>,
        mic_volume: f32,
        desktop_muted: Arc<AtomicBool>,
        mic_muted: Arc<AtomicBool>,
    ) -> Self {
        let mut mixer = Self::start(
            true,
            desktop_device,
            desktop_volume,
            true,
            mic_device,
            mic_volume,
            desktop_muted,
            mic_muted,
        );
        mixer.desktop_device_id = desktop_device.map(|s| s.to_string());
        mixer.mic_device_id = mic_device.map(|s| s.to_string());
        mixer
    }

    /// Applies a live audio control command mid-recording (mute, device switch, or device retry).
    pub fn apply_command(&mut self, cmd: AudioControlCmd) {
        match cmd {
            AudioControlCmd::SetDesktopMuted(m) => {
                self.desktop_muted.store(m, Ordering::Relaxed);
                if !m && self.desktop.is_none() {
                    self.reopen_desktop();
                }
            }
            AudioControlCmd::SetMicMuted(m) => {
                self.mic_muted.store(m, Ordering::Relaxed);
                if !m && self.mic.is_none() {
                    self.reopen_mic();
                }
            }
            AudioControlCmd::SwitchDesktopDevice(dev_id) => {
                self.desktop_device_id = dev_id;
                self.reopen_desktop();
            }
            AudioControlCmd::SwitchMicDevice(dev_id) => {
                self.mic_device_id = dev_id;
                self.reopen_mic();
            }
            AudioControlCmd::RetryDevices => {
                if self.desktop.is_none() {
                    self.reopen_desktop();
                }
                if self.mic.is_none() {
                    self.reopen_mic();
                }
            }
        }
    }

    fn reopen_desktop(&mut self) {
        if let Some(old) = self.desktop.take() {
            old.stop();
        }
        if let Some(old) = self.desktop_comm.take() {
            old.stop();
        }
        self.desktop = WasapiCaptureStream::start(
            AudioDeviceKind::DesktopOutput,
            self.desktop_device_id.as_deref(),
        )
        .ok();
        if self.desktop_device_id.is_none() {
            self.desktop_comm = get_distinct_communications_render_device_id().and_then(|id| {
                WasapiCaptureStream::start(AudioDeviceKind::DesktopOutput, Some(&id)).ok()
            });
        }
    }

    fn reopen_mic(&mut self) {
        if let Some(old) = self.mic.take() {
            old.stop();
        }
        self.mic = match WasapiCaptureStream::start(
            AudioDeviceKind::MicrophoneInput,
            self.mic_device_id.as_deref(),
        ) {
            Ok(stream) => Some(stream),
            Err(err) => {
                log::warn!("Microphone reopen failed: {err}");
                None
            }
        };
    }

    /// Returns true if at least one WASAPI audio stream is active.
    pub fn has_any_stream(&self) -> bool {
        self.desktop.is_some() || self.desktop_comm.is_some() || self.mic.is_some()
    }

    /// Returns true if desktop loopback capture is active.
    pub fn has_desktop(&self) -> bool {
        self.desktop.is_some() || self.desktop_comm.is_some()
    }

    /// Returns true if microphone capture is active.
    pub fn has_microphone(&self) -> bool {
        self.mic.is_some()
    }

    /// Reads and mixes the next `out.len()` samples from active streams.
    pub fn read_mixed_chunk(&mut self, out: &mut [i16]) {
        self.read_recording_chunk(out, None);
    }

    pub(crate) fn discard_buffered_audio(&self) {
        for stream in [&self.desktop, &self.desktop_comm, &self.mic].into_iter().flatten() {
            stream.discard_buffered_samples();
        }
    }

    pub(crate) fn read_recording_chunk(
        &mut self,
        out: &mut [i16],
        sources: Option<(&mut [i16], &mut [i16])>,
    ) {
        if self.desktop_scratch.len() != out.len() {
            self.desktop_scratch.resize(out.len(), 0);
        }
        if self.desktop_comm_scratch.len() != out.len() {
            self.desktop_comm_scratch.resize(out.len(), 0);
        }
        if self.mic_scratch.len() != out.len() {
            self.mic_scratch.resize(out.len(), 0);
        }

        if let Some(ref stream) = self.desktop {
            stream.pop_samples(&mut self.desktop_scratch);
        } else {
            self.desktop_scratch.fill(0);
        }
        if let Some(ref comm) = self.desktop_comm {
            comm.pop_samples(&mut self.desktop_comm_scratch);
            for (d, c) in self
                .desktop_scratch
                .iter_mut()
                .zip(self.desktop_comm_scratch.iter())
            {
                *d = ((*d as i32) + (*c as i32)).clamp(-32768, 32767) as i16;
            }
        }
        if self.desktop_muted.load(Ordering::Relaxed) {
            self.desktop_scratch.fill(0);
        }

        if let Some(ref stream) = self.mic {
            stream.pop_samples(&mut self.mic_scratch);
            if self.mic_muted.load(Ordering::Relaxed) {
                self.mic_scratch.fill(0);
            }
        } else {
            self.mic_scratch.fill(0);
        }

        mix_pcm_buffers(
            &self.desktop_scratch,
            self.desktop_volume,
            &self.mic_scratch,
            self.mic_volume,
            out,
        );
        if let Some((desktop, mic)) = sources {
            mix_pcm_buffers(&self.desktop_scratch, self.desktop_volume, &[], 0.0, desktop);
            mix_pcm_buffers(&[], 0.0, &self.mic_scratch, self.mic_volume, mic);
        }
    }

    /// Unmuted raw desktop peak level (`0.0..=1.0`) for voice/sound notifications.
    pub fn desktop_raw_peak(&self) -> f32 {
        let p0 = self.desktop.as_ref().map(|s| s.peak_level()).unwrap_or(0.0);
        let p1 = self
            .desktop_comm
            .as_ref()
            .map(|s| s.peak_level())
            .unwrap_or(0.0);
        p0.max(p1)
    }

    /// Unmuted raw microphone peak level (`0.0..=1.0`) for speech detection notifications.
    pub fn mic_raw_peak(&self) -> f32 {
        self.mic.as_ref().map(|s| s.peak_level()).unwrap_or(0.0)
    }

    /// Recorded desktop audio peak level (`0.0` when muted).
    pub fn desktop_peak(&self) -> f32 {
        if self.desktop_muted.load(Ordering::Relaxed) {
            0.0
        } else {
            self.desktop_raw_peak()
        }
    }

    /// Recorded microphone peak level (`0.0` when muted).
    pub fn mic_peak(&self) -> f32 {
        if self.mic_muted.load(Ordering::Relaxed) {
            0.0
        } else {
            self.mic_raw_peak()
        }
    }

    /// Returns 16-bar live waveform for desktop audio.
    pub fn desktop_waveform(&self) -> [f32; 16] {
        let w0 = self
            .desktop
            .as_ref()
            .map(|s| s.waveform())
            .unwrap_or([0.0; 16]);
        let w1 = self
            .desktop_comm
            .as_ref()
            .map(|s| s.waveform())
            .unwrap_or([0.0; 16]);
        let mut out = [0.0f32; 16];
        for i in 0..16 {
            out[i] = w0[i].max(w1[i]);
        }
        out
    }

    /// Returns 16-bar live waveform for microphone audio.
    pub fn mic_waveform(&self) -> [f32; 16] {
        self.mic.as_ref().map(|s| s.waveform()).unwrap_or([0.0; 16])
    }

    /// Stops and tears down underlying WASAPI capture threads cleanly.
    pub fn stop(&mut self) {
        if let Some(s) = self.desktop.take() {
            s.stop();
        }
        if let Some(s) = self.desktop_comm.take() {
            s.stop();
        }
        if let Some(s) = self.mic.take() {
            s.stop();
        }
    }
}
