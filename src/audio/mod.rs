pub mod devices;
pub mod mixer;
pub mod playback;
pub mod wasapi_capture;

pub use devices::{
    ensure_com_initialized, list_desktop_output_devices, list_microphone_devices, AudioDeviceInfo,
    AudioDeviceKind,
};
pub use mixer::{
    compute_peak_level, mix_pcm_buffers, AudioCaptureMixer, AudioControlCmd, CHUNK_SAMPLES_20MS,
};
pub use playback::WasapiPlaybackStream;
pub use wasapi_capture::{
    get_distinct_communications_render_device_id, WasapiCaptureStream, AUDIO_BITS_PER_SAMPLE,
    AUDIO_CHANNELS, AUDIO_SAMPLE_RATE,
};