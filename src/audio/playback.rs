use crate::audio::devices::ensure_com_initialized;
use crate::audio::wasapi_capture::{AUDIO_BITS_PER_SAMPLE, AUDIO_CHANNELS, AUDIO_SAMPLE_RATE};
use std::thread;
use std::time::Duration;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, WAVEFORMATEX, WAVE_FORMAT_PCM,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

/// Simple WASAPI shared-mode PCM playback output at 48kHz stereo 16-bit.
pub struct WasapiPlaybackStream {
    audio_client: IAudioClient,
    render_client: IAudioRenderClient,
    buffer_frames: u32,
}

impl WasapiPlaybackStream {
    /// Opens the default Windows audio output endpoint for PCM playback.
    pub fn open_default() -> Result<Self, String> {
        ensure_com_initialized()?;
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|err| format!("MMDeviceEnumerator failed: {err}"))?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .map_err(|err| format!("No default audio render device: {err}"))?;
            let audio_client: IAudioClient = device
                .Activate(CLSCTX_ALL, None)
                .map_err(|err| format!("Activate(IAudioClient) failed: {err}"))?;

            let block_align = AUDIO_CHANNELS * (AUDIO_BITS_PER_SAMPLE / 8);
            let wfex = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: AUDIO_CHANNELS,
                nSamplesPerSec: AUDIO_SAMPLE_RATE,
                nAvgBytesPerSec: AUDIO_SAMPLE_RATE * (block_align as u32),
                nBlockAlign: block_align,
                wBitsPerSample: AUDIO_BITS_PER_SAMPLE,
                cbSize: 0,
            };

            let flags =
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            // 150ms playback buffer
            audio_client
                .Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 1_500_000, 0, &wfex, None)
                .map_err(|err| format!("Playback IAudioClient::Initialize failed: {err}"))?;

            let buffer_frames = audio_client
                .GetBufferSize()
                .map_err(|err| format!("GetBufferSize failed: {err}"))?;
            let render_client: IAudioRenderClient = audio_client
                .GetService()
                .map_err(|err| format!("GetService(IAudioRenderClient) failed: {err}"))?;
            audio_client
                .Start()
                .map_err(|err| format!("Playback Start failed: {err}"))?;

            Ok(Self {
                audio_client,
                render_client,
                buffer_frames,
            })
        }
    }

    /// Writes interleaved stereo `i16` samples scaled by `volume` (`0.0..=1.0`), blocking briefly if buffer is full.
    pub fn write_pcm(&self, samples: &[i16], volume: f32) -> Result<(), String> {
        let channels = AUDIO_CHANNELS as usize;
        let total_frames = samples.len() / channels;
        if total_frames == 0 {
            return Ok(());
        }
        let gain = volume.clamp(0.0, 2.0);
        let mut frame_offset = 0usize;

        while frame_offset < total_frames {
            unsafe {
                let padding = self.audio_client.GetCurrentPadding().unwrap_or(0);
                let available = self.buffer_frames.saturating_sub(padding) as usize;
                if available == 0 {
                    thread::sleep(Duration::from_millis(4));
                    continue;
                }
                let to_write = (total_frames - frame_offset).min(available);
                let dst_ptr = self
                    .render_client
                    .GetBuffer(to_write as u32)
                    .map_err(|err| format!("IAudioRenderClient::GetBuffer failed: {err}"))?;
                let dst_slice =
                    std::slice::from_raw_parts_mut(dst_ptr as *mut i16, to_write * channels);
                let src_start = frame_offset * channels;
                let src_slice = &samples[src_start..src_start + to_write * channels];
                for (dst, &src) in dst_slice.iter_mut().zip(src_slice.iter()) {
                    *dst = ((src as f32) * gain).round().clamp(-32768.0, 32767.0) as i16;
                }
                self.render_client
                    .ReleaseBuffer(to_write as u32, 0)
                    .map_err(|err| format!("IAudioRenderClient::ReleaseBuffer failed: {err}"))?;
                frame_offset += to_write;
            }
        }
        Ok(())
    }

    /// Flushes queued audio samples (used on seek or pause).
    pub fn flush(&self) {
        unsafe {
            let _ = self.audio_client.Stop();
            let _ = self.audio_client.Reset();
            let _ = self.audio_client.Start();
        }
    }

    /// Returns the frames queued by WASAPI that have yet to play.
    pub(crate) fn queued_frames(&self) -> u32 {
        unsafe { self.audio_client.GetCurrentPadding().unwrap_or(0) }
    }
}

impl Drop for WasapiPlaybackStream {
    fn drop(&mut self) {
        unsafe {
            let _ = self.audio_client.Stop();
        }
    }
}
