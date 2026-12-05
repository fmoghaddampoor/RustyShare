/// Windows audio endpoint enumeration and default-device selection.
pub mod devices;
/// PCM mixing, gain adjustment, and audio level measurement.
pub mod mixer;
/// Audio output for the media viewers.
pub mod playback;
/// Built-in and user-supplied capture and upload sounds.
pub mod sounds;
/// Desktop loopback and microphone capture through WASAPI.
pub mod wasapi_capture;

pub use devices::{
    ensure_com_initialized, list_desktop_output_devices, list_microphone_devices, AudioDeviceInfo,
    AudioDeviceKind,
};
pub use mixer::{
    compute_peak_level, mix_pcm_buffers, AudioCaptureMixer, AudioControlCmd, CHUNK_SAMPLES_20MS,
};
pub use playback::WasapiPlaybackStream;
pub use sounds::{
    build_record_start_wav, build_record_stop_wav, build_shutter_wav, play_capture_shutter,
    play_record_start, play_record_stop,
};
pub use wasapi_capture::{
    get_distinct_communications_render_device_id, WasapiCaptureStream, AUDIO_BITS_PER_SAMPLE,
    AUDIO_CHANNELS, AUDIO_SAMPLE_RATE,
};
