//! PipeWire audio backend as a run-time loaded plugin (ADR-0205).
//!
//! Built as `libslam_audio_pw.so`, the only part of SLAM that links libpipewire.
//! `slam-audio` loads it with `dlopen`; when it or libpipewire is missing the game runs
//! without sound instead of failing to start. The interface is the C ABI of
//! `slam-audio-abi`; this file adapts it to the backend in [`backend`]. Empty on other
//! systems.
#![cfg(target_os = "linux")]

mod alsa_delay;
mod backend;
mod watch;

use std::ffi::c_void;

use slam_audio_abi::{
    ABI_VERSION, DeviceSink, ErrorSink, HostStream, HostWatch, PluginApi, Status, Str,
    StreamConfig as AbiConfig,
};

/// Backend errors, mapped to a [`Status`] and a message at the boundary.
#[derive(Debug)]
pub(crate) enum AudioError {
    Unavailable(String),
    InvalidConfig(&'static str),
    Stream(String),
}

/// An output sink: node name and description.
#[derive(Debug)]
pub(crate) struct DeviceInfo {
    pub id: String,
    pub name: String,
}

/// Owned copy of the requested stream parameters.
#[derive(Debug, Clone)]
pub(crate) struct StreamConfig {
    pub device: Option<String>,
    pub name: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub buffer_frames: u32,
}

static API: PluginApi = PluginApi {
    abi_version: ABI_VERSION,
    devices,
    device_rate,
    open,
    close,
    default_device,
    watch: start_watch,
    unwatch,
};

/// The plugin entry point (`slam_audio_abi::PLUGIN_SYMBOL`).
#[unsafe(no_mangle)]
pub extern "C" fn slam_audio_pw_plugin() -> *const PluginApi {
    &API
}

/// Reports `err` through `sink` and returns its status.
///
/// # Safety
/// `sink` points to a live [`ErrorSink`].
unsafe fn fail(sink: *const ErrorSink, err: AudioError) -> Status {
    let (status, message) = match &err {
        AudioError::Unavailable(m) => (Status::UNAVAILABLE, m.as_str()),
        AudioError::InvalidConfig(m) => (Status::INVALID_CONFIG, *m),
        AudioError::Stream(m) => (Status::STREAM, m.as_str()),
    };
    // SAFETY: the caller guarantees a live sink; `message` outlives the call.
    unsafe { ((*sink).write)((*sink).ctx, Str::new(message)) };
    status
}

unsafe extern "C" fn devices(sink: *const DeviceSink, error: *const ErrorSink) -> Status {
    match backend::devices() {
        Ok(list) => {
            for device in &list {
                // SAFETY: the host passes a live sink; the strings outlive the call.
                unsafe {
                    ((*sink).add)((*sink).ctx, Str::new(&device.id), Str::new(&device.name));
                }
            }
            Status::OK
        }
        // SAFETY: the host passes a live error sink.
        Err(err) => unsafe { fail(error, err) },
    }
}

unsafe extern "C" fn default_device(sink: *const DeviceSink, error: *const ErrorSink) -> Status {
    match backend::default_device() {
        Ok(found) => {
            if let Some(id) = &found {
                // SAFETY: the host passes a live sink; the string outlives the call.
                unsafe { ((*sink).add)((*sink).ctx, Str::new(id), Str::new(id)) };
            }
            Status::OK
        }
        // SAFETY: the host passes a live error sink.
        Err(err) => unsafe { fail(error, err) },
    }
}

unsafe extern "C" fn device_rate(rate: *mut u32, error: *const ErrorSink) -> Status {
    match backend::device_rate() {
        Ok(found) => {
            // SAFETY: the host passes a writable `u32`.
            unsafe { *rate = found.unwrap_or(0) };
            Status::OK
        }
        // SAFETY: the host passes a live error sink.
        Err(err) => unsafe { fail(error, err) },
    }
}

unsafe extern "C" fn open(
    config: *const AbiConfig,
    host: HostStream,
    stream: *mut *mut c_void,
    error: *const ErrorSink,
) -> Status {
    // SAFETY: the host passes a live config whose strings outlive the call.
    let config = unsafe { &*config };
    // SAFETY: as above.
    let (device, name) = unsafe { (config.device.as_str(), config.name.as_str()) };
    let (Some(device), Some(name)) = (device, name) else {
        // SAFETY: the host passes a live error sink.
        return unsafe {
            fail(
                error,
                AudioError::InvalidConfig("stream strings are not UTF-8"),
            )
        };
    };
    let config = StreamConfig {
        device: (!device.is_empty()).then(|| device.to_owned()),
        name: name.to_owned(),
        sample_rate: config.sample_rate,
        channels: config.channels,
        buffer_frames: config.buffer_frames,
    };
    match backend::open_output(&config, host) {
        Ok(opened) => {
            // SAFETY: the host passes a writable pointer slot.
            unsafe { *stream = Box::into_raw(Box::new(opened)).cast() };
            Status::OK
        }
        // SAFETY: the host passes a live error sink.
        Err(err) => unsafe { fail(error, err) },
    }
}

unsafe extern "C" fn close(stream: *mut c_void) {
    // SAFETY: `stream` came from `open` and is closed once (host contract). Dropping joins
    // the loop thread, which disconnects the stream and drops the process state.
    drop(unsafe { Box::from_raw(stream.cast::<backend::PwStream>()) });
}

unsafe extern "C" fn start_watch(
    host: HostWatch,
    watch: *mut *mut c_void,
    error: *const ErrorSink,
) -> Status {
    match watch::start(host) {
        Ok(started) => {
            // SAFETY: the host passes a writable pointer slot.
            unsafe { *watch = Box::into_raw(Box::new(started)).cast() };
            Status::OK
        }
        // SAFETY: the host passes a live error sink.
        Err(err) => unsafe { fail(error, err) },
    }
}

unsafe extern "C" fn unwatch(watch: *mut c_void) {
    // SAFETY: `watch` came from `start_watch` and ends once (host contract). Dropping joins
    // the watch's thread.
    drop(unsafe { Box::from_raw(watch.cast::<watch::PwWatch>()) });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_reports_the_abi_version() {
        // SAFETY: the entry returns a pointer to a static.
        let api = unsafe { &*slam_audio_pw_plugin() };
        assert_eq!(api.abi_version, ABI_VERSION);
    }

    #[test]
    fn errors_map_to_statuses_and_messages() {
        unsafe extern "C" fn write(ctx: *mut c_void, message: Str) {
            // SAFETY: `ctx` is the test's `String`; `message` is live for the call.
            unsafe { *ctx.cast::<String>() = message.as_str().unwrap().to_owned() };
        }
        let cases = [
            (
                AudioError::Unavailable("no server".into()),
                Status::UNAVAILABLE,
                "no server",
            ),
            (
                AudioError::InvalidConfig("bad format"),
                Status::INVALID_CONFIG,
                "bad format",
            ),
            (
                AudioError::Stream("dropped".into()),
                Status::STREAM,
                "dropped",
            ),
        ];
        for (err, status, message) in cases {
            let mut text = String::new();
            let sink = ErrorSink {
                ctx: (&raw mut text).cast(),
                write,
            };
            // SAFETY: `sink` and `text` outlive the call.
            assert_eq!(unsafe { fail(&sink, err) }, status);
            assert_eq!(text, message);
        }
    }
}
