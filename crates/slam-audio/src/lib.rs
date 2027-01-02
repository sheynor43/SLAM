//! Audio HAL and backends, mixer, decoding, resampling, time-stretch, audio clock.

mod fade;
mod filter;
mod game_clock;
mod hal;
mod mixer;
mod music;
mod position;
#[cfg(target_os = "linux")]
mod pw_plugin;
mod sample;
mod seqlock;
mod spectrum;
mod tone;
mod wasapi;

pub use fade::Easing;
pub use filter::{FilterKind, MAX_LOW_PASS_CUTOFF, MIN_HIGH_PASS_CUTOFF};
pub use game_clock::{ClockError, ClockSnapshot, GameClock, TrackControl};
pub use hal::{
    AudioCallback, AudioError, Backend, CallbackInfo, DEFAULT_SAMPLE_RATE, DeviceInfo, DeviceWatch,
    OutputStream, StreamConfig, StreamCounters, WasapiMode, default_device, device_rate, devices,
    open_output, stream_rate, watch_devices,
};
pub use mixer::{
    BUS_RAMP_MS, MAX_GROUP_DELAY_MS, MAX_MUSIC_SOURCES, MAX_VOICE_RATE, Mixer, MixerConfig,
    MixerHandle, MixerStats, PlayError, SAMPLE_CONCURRENCY, VoiceGroup, VoiceId, VoiceParams,
    VoiceStart, mixer,
};
pub use music::{
    MAX_MUSIC_FREQUENCY, MAX_MUSIC_RATE, MIN_MUSIC_RATE, MUSIC_FADE_MS, MusicAnchor, MusicConfig,
    MusicError, MusicEvent, MusicPlayer, MusicPosition, MusicSnapshot, MusicSource, MusicStats,
    TrackAdjustment, TrackSource, music,
};
pub use position::{AudioPosition, PositionSnapshot};
pub use sample::{MAX_CHANNELS, MAX_SAMPLE_VALUES, Sample, SampleError};
pub use spectrum::{FFT_SIZE, SPECTRUM_BINS, Spectrum};
pub use tone::SineTone;
