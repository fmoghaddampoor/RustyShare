/// Audio playback controls and waveform data.
pub mod audio_player;
mod noise_reduction;
/// Animated GIF loading, seeking, playback, and trim export.
pub mod gif_player;
/// Video decoding, playback, and waveform extraction.
pub mod video_player;

pub use audio_player::{load_audio_pcm_stereo, AudioPlayer};
pub use gif_player::{GifFrameData, GifPlayer};
pub use video_player::{
    decode_video_first_frame, extract_video_audio_waveform, VideoAudioWaveform, VideoPlayer,
};
