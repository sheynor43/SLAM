//! Backend-neutral audio HAL (ADR-0022): device listing, output streams, the callback
//! contract and the playback position.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::position::AudioPosition;

/// Audio API used to talk to the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Backend {
    /// PipeWire, Linux. The quantum is requested through `node.latency`. Lives in the
    /// plugin `libslam_audio_pw.so` (ADR-0205); without it the backend is unavailable.
    #[cfg(target_os = "linux")]
    PipeWire,
    /// WASAPI, Windows, in the given mode (ADR-0027). An unsupported mode falls back to
    /// the next less demanding one; [`OutputStream::backend`] reports the mode opened.
    #[cfg(windows)]
    Wasapi(WasapiMode),
}

impl Backend {
    /// Backends compiled into this build, preferred first.
    pub const fn available() -> &'static [Backend] {
        &[
            #[cfg(target_os = "linux")]
            Backend::PipeWire,
            #[cfg(windows)]
            Backend::Wasapi(WasapiMode::LowLatency),
            #[cfg(windows)]
            Backend::Wasapi(WasapiMode::Exclusive),
            #[cfg(windows)]
            Backend::Wasapi(WasapiMode::Shared),
        ]
    }

    /// Stable name for settings and command lines: `pipewire`, `wasapi-shared`,
    /// `wasapi-low-latency`, `wasapi-exclusive`.
    pub const fn name(self) -> &'static str {
        match self {
            #[cfg(target_os = "linux")]
            Backend::PipeWire => "pipewire",
            #[cfg(windows)]
            Backend::Wasapi(WasapiMode::Shared) => "wasapi-shared",
            #[cfg(windows)]
            Backend::Wasapi(WasapiMode::LowLatency) => "wasapi-low-latency",
            #[cfg(windows)]
            Backend::Wasapi(WasapiMode::Exclusive) => "wasapi-exclusive",
        }
    }

    /// The available backend called `name` (see [`Backend::name`]).
    pub fn from_name(name: &str) -> Option<Backend> {
        Self::available().iter().copied().find(|b| b.name() == name)
    }
}

/// WASAPI stream mode (ADR-0027), from most to least compatible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WasapiMode {
    /// Shared through the system mixer with the engine's default period (about 10 ms).
    /// [`StreamConfig::buffer_frames`] is ignored.
    Shared,
    /// Shared with the smallest engine period the driver allows near
    /// [`StreamConfig::buffer_frames`] (`IAudioClient3`). Needs the stream format to
    /// match the system mix format; otherwise falls back to [`WasapiMode::Shared`].
    LowLatency,
    /// Exclusive: bypasses the system mixer, other applications are silent on the
    /// device. Falls back to [`WasapiMode::LowLatency`] if the device or format is not
    /// available exclusively.
    Exclusive,
}

/// An output device as reported by the backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    /// Backend-specific stable identifier, passed back in [`StreamConfig::device`]
    /// (PipeWire: the node name; WASAPI: the endpoint id).
    pub id: String,
    /// Human-readable name for the settings screen.
    pub name: String,
}

/// Requested output stream parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamConfig {
    /// Target device id from [`DeviceInfo::id`]; `None` follows the system default.
    pub device: Option<String>,
    /// Frames per second.
    pub sample_rate: u32,
    /// Interleaved channels per frame.
    pub channels: u16,
    /// Desired frames per callback (PipeWire: the quantum; WASAPI: the period). The
    /// backend may deliver other sizes; the callback must handle any. The opened stream
    /// reports the period it got in [`OutputStream::config`] where the backend knows it.
    pub buffer_frames: u32,
    /// Stream name shown by the system mixer.
    pub name: String,
}

impl Default for StreamConfig {
    fn default() -> Self {
        Self {
            device: None,
            sample_rate: DEFAULT_SAMPLE_RATE,
            channels: 2,
            buffer_frames: 128,
            name: "SLAM".to_owned(),
        }
    }
}

/// Timing of the buffer handed to [`AudioCallback::process`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallbackInfo {
    /// Stream frame index of the first frame in the buffer (frames written before it).
    pub frame: u64,
    /// When the backend took the timing report, engine clock base, nanoseconds. Zero
    /// when the backend has no timing yet (the first buffers of a stream); `latency_ns`
    /// is then zero too and meaningless.
    pub timestamp_ns: u64,
    /// Time from `timestamp_ns` until the first frame of the buffer leaves the device.
    /// Valid only when `timestamp_ns` is non-zero.
    pub latency_ns: u64,
    /// Frames per second.
    pub sample_rate: u32,
    /// Interleaved channels per frame.
    pub channels: u16,
}

/// Fills output buffers. Runs on the backend's real-time thread.
///
/// `process` must not allocate, lock, log, do I/O or make system calls. A panic aborts
/// the process (it crosses the C callback boundary).
pub trait AudioCallback: Send + 'static {
    /// Fills `out` completely with interleaved `f32` samples: `out.len()` is a whole
    /// number of frames, possibly different on every call.
    fn process(&mut self, out: &mut [f32], info: &CallbackInfo);
}

/// Audio HAL errors. Never produced on the audio thread.
#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    #[error("audio backend unavailable: {0}")]
    Unavailable(String),
    /// Another program holds the device (WASAPI; PipeWire does not tell, ADR-0318).
    #[error("audio device in use: {0}")]
    Busy(String),
    /// The device is not there, or there is none at all.
    #[error("audio device not found: {0}")]
    NotFound(String),
    #[error("invalid stream config: {0}")]
    InvalidConfig(&'static str),
    #[error("audio stream failed: {0}")]
    Stream(String),
}

/// Health counters of an open stream, written by the audio thread (relaxed), read by
/// anyone. The audio thread cannot log; this is how it reports trouble.
#[derive(Debug, Default)]
pub struct StreamCounters {
    /// Callbacks invoked by the backend.
    pub callbacks: AtomicU64,
    /// Callbacks that could not deliver audio (no buffer available, unmapped or
    /// misaligned memory) or found the device already past everything written (it ran
    /// dry before the callback came; detected by WASAPI only). Each is an audible gap.
    pub missed_buffers: AtomicU64,
    /// The backend dropped or failed the stream after it opened; callbacks have stopped
    /// and the position is stale. Reopen the stream.
    pub failed: AtomicBool,
}

/// Backend side of an open stream; dropping it closes the stream.
pub(crate) trait StreamHandle: Send {}

/// An open output stream. Closes on drop (joins the backend thread; the callback is
/// dropped there).
pub struct OutputStream {
    backend: Backend,
    position: Arc<AudioPosition>,
    counters: Arc<StreamCounters>,
    config: StreamConfig,
    // Dropped after `position` is no longer written: the handle owns the writer.
    _handle: Box<dyn StreamHandle>,
}

impl OutputStream {
    /// Backend the stream was opened with; for WASAPI, the mode actually used after
    /// fallback.
    pub fn backend(&self) -> Backend {
        self.backend
    }

    /// Playback position for the update thread; clone the `Arc` to keep it.
    pub fn position(&self) -> &Arc<AudioPosition> {
        &self.position
    }

    /// Health counters of the stream.
    pub fn counters(&self) -> &Arc<StreamCounters> {
        &self.counters
    }

    /// Format the stream was opened with; `buffer_frames` is the period the backend
    /// granted where it knows it (WASAPI).
    pub fn config(&self) -> &StreamConfig {
        &self.config
    }
}

impl std::fmt::Debug for OutputStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutputStream")
            .field("backend", &self.backend)
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

/// Rate a stream runs at when the device's is unknown or unusable.
pub const DEFAULT_SAMPLE_RATE: u32 = 48_000;

/// Stream rates [`open_output`] accepts.
const SAMPLE_RATES: std::ops::RangeInclusive<u32> = 8_000..=384_000;

/// Rate to open the mixer, the music and the stream at, given what [`device_rate`]
/// reported (ADR-0102): the device's when a stream can run at it, else
/// [`DEFAULT_SAMPLE_RATE`].
pub fn stream_rate(device: Result<Option<u32>, AudioError>) -> u32 {
    match device {
        Ok(Some(rate)) if SAMPLE_RATES.contains(&rate) => rate,
        Ok(Some(rate)) => {
            tracing::warn!(rate, "device rate out of range; using the default");
            DEFAULT_SAMPLE_RATE
        }
        Ok(None) => DEFAULT_SAMPLE_RATE,
        Err(err) => {
            tracing::warn!(%err, "device rate unknown; using the default");
            DEFAULT_SAMPLE_RATE
        }
    }
}

fn validate(config: &StreamConfig) -> Result<(), AudioError> {
    if !SAMPLE_RATES.contains(&config.sample_rate) {
        return Err(AudioError::InvalidConfig(
            "sample rate out of 8000..=384000",
        ));
    }
    if !(1..=8).contains(&config.channels) {
        return Err(AudioError::InvalidConfig("channels out of 1..=8"));
    }
    if !(16..=8192).contains(&config.buffer_frames) {
        return Err(AudioError::InvalidConfig("buffer frames out of 16..=8192"));
    }
    Ok(())
}

/// Lists output devices of `backend`.
pub fn devices(backend: Backend) -> Result<Vec<DeviceInfo>, AudioError> {
    match backend {
        #[cfg(target_os = "linux")]
        Backend::PipeWire => crate::pw_plugin::devices(),
        #[cfg(windows)]
        Backend::Wasapi(_) => crate::wasapi::devices(),
    }
}

/// Id of the device `backend` plays to when the stream names none (ADR-0231), as
/// [`DeviceInfo::id`]; `None` when the backend does not say.
///
/// # Blocking
/// Waits for the server (PipeWire: up to the connect timeout and two round trips;
/// WASAPI: a COM thread). Call it where an output opens, never per tick or per frame.
// Without a backend for the target the match below is empty and diverges.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(unreachable_code))]
pub fn default_device(backend: Backend) -> Result<Option<String>, AudioError> {
    match backend {
        #[cfg(target_os = "linux")]
        Backend::PipeWire => crate::pw_plugin::default_device(),
        #[cfg(windows)]
        Backend::Wasapi(_) => crate::wasapi::default_device(),
    }
}

/// Rate the output `device` (`None`: the default) of `backend` runs at, without opening
/// a stream (ADR-0102): the WASAPI mix format, the PipeWire graph rate. `None` when the
/// backend does not say. Open the mixer, the music and the stream at it to spare the
/// system a resampler and let WASAPI LowLatency and Exclusive open.
// Without a backend for the target the match below is empty and diverges.
#[cfg_attr(
    not(any(target_os = "linux", windows)),
    allow(unreachable_code, unused_variables)
)]
pub fn device_rate(backend: Backend, device: Option<&str>) -> Result<Option<u32>, AudioError> {
    match backend {
        #[cfg(target_os = "linux")]
        Backend::PipeWire => {
            // The graph rate is global.
            let _ = device;
            crate::pw_plugin::device_rate()
        }
        #[cfg(windows)]
        Backend::Wasapi(_) => crate::wasapi::device_rate(device),
    }
}

/// What a device watch saw so far, written by the backend's thread.
#[derive(Debug, Default)]
pub(crate) struct WatchState {
    changes: AtomicU64,
    ended: AtomicBool,
}

impl WatchState {
    pub(crate) fn change(&self) {
        self.changes.fetch_add(1, Ordering::Relaxed);
    }

    /// The backend dropped the watch.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn end(&self) {
        self.ended.store(true, Ordering::Relaxed);
    }
}

/// Backend side of a device watch; dropping it ends the watch.
pub(crate) trait WatchHandle: Send {}

/// Counts the changes of a backend's output devices: one that came, went or became the
/// default (ADR-0319). Ends on drop (joins the backend's thread).
pub struct DeviceWatch {
    state: Arc<WatchState>,
    _handle: Box<dyn WatchHandle>,
}

impl DeviceWatch {
    /// Changes seen so far; one event of the system may count several times, and the devices
    /// there at the start may count too. A relaxed load.
    pub fn changes(&self) -> u64 {
        self.state.changes.load(Ordering::Relaxed)
    }

    /// The backend dropped the watch (the sound server went): no more changes are counted.
    /// Watch again.
    pub fn has_ended(&self) -> bool {
        self.state.ended.load(Ordering::Relaxed)
    }
}

/// Watches the output devices of `backend`.
///
/// # Blocking
/// Waits for the backend's thread to subscribe (PipeWire: up to the connect timeout).
// Without a backend for the target the match below is empty and diverges.
#[cfg_attr(
    not(any(target_os = "linux", windows)),
    allow(unreachable_code, unused_variables)
)]
pub fn watch_devices(backend: Backend) -> Result<DeviceWatch, AudioError> {
    let state = Arc::new(WatchState::default());
    let handle: Box<dyn WatchHandle> = match backend {
        #[cfg(target_os = "linux")]
        Backend::PipeWire => Box::new(crate::pw_plugin::watch_devices(Arc::clone(&state))?),
        #[cfg(windows)]
        Backend::Wasapi(_) => Box::new(crate::wasapi::watch_devices(Arc::clone(&state))?),
    };
    Ok(DeviceWatch {
        state,
        _handle: handle,
    })
}

/// Opens an output stream on `backend` that pulls audio from `callback`.
///
/// Returns once the stream is connected; the first callbacks follow shortly after.
// Without a backend for the target the match below is empty and diverges.
#[cfg_attr(
    not(any(target_os = "linux", windows)),
    allow(unreachable_code, unused_variables)
)]
// Only WASAPI reports the granted period back into the config.
#[cfg_attr(not(windows), allow(unused_mut))]
pub fn open_output(
    backend: Backend,
    mut config: StreamConfig,
    callback: Box<dyn AudioCallback>,
) -> Result<OutputStream, AudioError> {
    validate(&config)?;
    let position = Arc::new(AudioPosition::new());
    let counters = Arc::new(StreamCounters::default());
    let (handle, backend): (Box<dyn StreamHandle>, Backend) = match backend {
        #[cfg(target_os = "linux")]
        Backend::PipeWire => (
            Box::new(crate::pw_plugin::open_output(
                &config,
                callback,
                Arc::clone(&position),
                Arc::clone(&counters),
            )?),
            backend,
        ),
        #[cfg(windows)]
        Backend::Wasapi(mode) => {
            let opened = crate::wasapi::open_output(
                mode,
                &config,
                callback,
                Arc::clone(&position),
                Arc::clone(&counters),
            )?;
            config.buffer_frames = opened.period_frames;
            let mode = opened.mode;
            (Box::new(opened.stream), Backend::Wasapi(mode))
        }
    };
    Ok(OutputStream {
        backend,
        position,
        counters,
        config,
        _handle: handle,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_names_round_trip() {
        for &backend in Backend::available() {
            assert_eq!(Backend::from_name(backend.name()), Some(backend));
        }
        assert_eq!(Backend::from_name("asio"), None);
    }

    #[test]
    fn stream_rate_takes_a_usable_device_rate() {
        assert_eq!(stream_rate(Ok(Some(44_100))), 44_100);
        assert_eq!(stream_rate(Ok(Some(384_000))), 384_000);
        assert_eq!(stream_rate(Ok(Some(768_000))), DEFAULT_SAMPLE_RATE);
        assert_eq!(stream_rate(Ok(Some(0))), DEFAULT_SAMPLE_RATE);
        assert_eq!(stream_rate(Ok(None)), DEFAULT_SAMPLE_RATE);
        assert_eq!(
            stream_rate(Err(AudioError::Unavailable("gone".to_owned()))),
            DEFAULT_SAMPLE_RATE
        );
    }

    #[test]
    fn default_config_is_valid() {
        validate(&StreamConfig::default()).unwrap();
    }

    #[test]
    fn accepts_range_bounds() {
        for (sample_rate, channels, buffer_frames) in [(8_000, 1, 16), (384_000, 8, 8192)] {
            validate(&StreamConfig {
                sample_rate,
                channels,
                buffer_frames,
                ..Default::default()
            })
            .unwrap();
        }
    }

    #[test]
    fn rejects_out_of_range_config() {
        let bad = [
            StreamConfig {
                sample_rate: 0,
                ..Default::default()
            },
            StreamConfig {
                channels: 0,
                ..Default::default()
            },
            StreamConfig {
                buffer_frames: 1 << 20,
                ..Default::default()
            },
            StreamConfig {
                sample_rate: 7_999,
                ..Default::default()
            },
            StreamConfig {
                channels: 9,
                ..Default::default()
            },
            StreamConfig {
                buffer_frames: 15,
                ..Default::default()
            },
        ];
        for config in bad {
            assert!(matches!(
                validate(&config),
                Err(AudioError::InvalidConfig(_))
            ));
        }
    }
}
