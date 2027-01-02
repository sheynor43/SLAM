//! C ABI between `slam-audio` and its PipeWire plugin `slam-audio-pw` (ADR-0205).
//!
//! The plugin is a `cdylib` loaded at run time so that the game starts on systems without
//! libpipewire. Only `#[repr(C)]` data, raw pointers and `extern "C"` function pointers
//! cross the boundary: the two sides may carry different copies of `std`.
//!
//! The plugin exports [`PLUGIN_SYMBOL`], a [`PluginEntry`] returning its [`PluginApi`].
//! Any change to a type here bumps [`ABI_VERSION`].

#![no_std]

use core::ffi::c_void;

/// Version of this ABI. The host refuses a plugin reporting another one.
pub const ABI_VERSION: u32 = 3;

/// Name of the exported [`PluginEntry`], NUL-terminated for `dlsym`.
pub const PLUGIN_SYMBOL: &[u8] = b"slam_audio_pw_plugin\0";

/// File name of the plugin, looked up next to the executable.
pub const PLUGIN_FILE: &str = "libslam_audio_pw.so";

/// The exported entry point: returns the plugin's function table, valid while the
/// library stays loaded.
pub type PluginEntry = unsafe extern "C" fn() -> *const PluginApi;

/// A borrowed UTF-8 string: pointer and length in bytes. `ptr` may be null only when
/// `len` is zero. Valid for the duration of the call it is passed to.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Str {
    pub ptr: *const u8,
    pub len: usize,
}

impl Str {
    /// The empty string (null pointer).
    pub const EMPTY: Str = Str {
        ptr: core::ptr::null(),
        len: 0,
    };

    /// Borrows `s`; the result must not outlive it.
    pub const fn new(s: &str) -> Str {
        Str {
            ptr: s.as_ptr(),
            len: s.len(),
        }
    }

    /// The string, or `None` if it is not valid UTF-8.
    ///
    /// # Safety
    /// `ptr` must point to `len` readable bytes (or be null with `len == 0`) that stay
    /// unchanged for `'a`.
    pub unsafe fn as_str<'a>(self) -> Option<&'a str> {
        if self.len == 0 {
            return Some("");
        }
        // SAFETY: the caller guarantees `len` readable bytes at a non-null `ptr`.
        let bytes = unsafe { core::slice::from_raw_parts(self.ptr, self.len) };
        core::str::from_utf8(bytes).ok()
    }
}

/// Result of a plugin call. Plain integer: an unknown value from another build must not
/// be undefined behaviour; the host treats unknown codes as [`Status::STREAM`].
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status(pub u32);

impl Status {
    pub const OK: Status = Status(0);
    /// The audio server cannot be reached (`AudioError::Unavailable`).
    pub const UNAVAILABLE: Status = Status(1);
    /// The server cannot represent the requested format (`AudioError::InvalidConfig`).
    pub const INVALID_CONFIG: Status = Status(2);
    /// The stream failed to open (`AudioError::Stream`).
    pub const STREAM: Status = Status(3);
}

/// Receives the error text of a failed call. `write` may be called at most once, before
/// the call returns.
#[repr(C)]
pub struct ErrorSink {
    pub ctx: *mut c_void,
    pub write: unsafe extern "C" fn(ctx: *mut c_void, message: Str),
}

/// Receives the devices listed by [`PluginApi::devices`], one call per device, before
/// the call returns.
#[repr(C)]
pub struct DeviceSink {
    pub ctx: *mut c_void,
    pub add: unsafe extern "C" fn(ctx: *mut c_void, id: Str, name: Str),
}

/// Requested stream parameters, already validated by the host.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct StreamConfig {
    /// Target node name; empty follows the system default.
    pub device: Str,
    /// Stream name shown by the system mixer.
    pub name: Str,
    pub sample_rate: u32,
    pub buffer_frames: u32,
    pub channels: u16,
}

/// Timing of a buffer, as `slam_audio::CallbackInfo` (ADR-0022).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallbackInfo {
    pub frame: u64,
    /// Zero when the server has no timing yet; `latency_ns` is then meaningless.
    pub timestamp_ns: u64,
    /// Includes the ALSA driver delay (ADR-0026).
    pub latency_ns: u64,
    pub sample_rate: u32,
    pub channels: u16,
}

/// The host side of a stream, handed to [`PluginApi::open`].
///
/// `user` is the host's state, valid from `open` until [`PluginApi::close`] returns (or
/// until a failed `open` returns); the plugin never touches it afterwards.
#[repr(C)]
pub struct HostStream {
    pub user: *mut c_void,
    /// Called on the real-time thread exactly once per server callback, never
    /// concurrently with itself. `out` holds `samples` interleaved `f32` (a whole number
    /// of frames) to fill, and `info` its timing; `out` and `info` are null when the
    /// callback could not deliver audio (a missed buffer). Must not block or allocate.
    pub process: unsafe extern "C" fn(
        user: *mut c_void,
        out: *mut f32,
        samples: usize,
        info: *const CallbackInfo,
    ),
    /// Called on the plugin's loop thread, possibly while `process` runs, when the stream
    /// failed after it opened: callbacks have stopped. `message` may be empty.
    pub failed: unsafe extern "C" fn(user: *mut c_void, message: Str),
}

// SAFETY: `user` is only dereferenced by the host's functions, which uphold the threading
// contract documented above.
unsafe impl Send for HostStream {}

/// The host side of a device watch, handed to [`PluginApi::watch`].
///
/// `user` is valid from `watch` until [`PluginApi::unwatch`] returns (or until a failed
/// `watch` returns); the plugin never touches it afterwards.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HostWatch {
    pub user: *mut c_void,
    /// Called on the watch's thread when an output sink came or went or the default one
    /// changed; also for what is there as the watch starts.
    pub changed: unsafe extern "C" fn(user: *mut c_void),
    /// Called on the watch's thread when the server dropped it: nothing more is reported.
    pub ended: unsafe extern "C" fn(user: *mut c_void),
}

// SAFETY: as for [`HostStream`].
unsafe impl Send for HostWatch {}

/// The plugin's function table. Every pointer is non-null.
#[repr(C)]
pub struct PluginApi {
    /// [`ABI_VERSION`] the plugin was built with; read before any other field.
    pub abi_version: u32,
    /// Lists output sinks into `sink`. On failure writes the reason to `error`.
    pub devices: unsafe extern "C" fn(sink: *const DeviceSink, error: *const ErrorSink) -> Status,
    /// Writes the graph rate to `rate`, 0 when the server does not say.
    pub device_rate: unsafe extern "C" fn(rate: *mut u32, error: *const ErrorSink) -> Status,
    /// Opens a stream and writes its handle to `stream`. Returns once connected. On
    /// failure no thread of the stream is left running and the plugin no longer uses
    /// `host.user`.
    pub open: unsafe extern "C" fn(
        config: *const StreamConfig,
        host: HostStream,
        stream: *mut *mut c_void,
        error: *const ErrorSink,
    ) -> Status,
    /// Closes a stream from `open`; after it returns no host function is called for it.
    pub close: unsafe extern "C" fn(stream: *mut c_void),
    /// Adds the sink the server plays to by default to `sink` (id and name both its node
    /// name), or nothing when the server names none. On failure writes the reason to
    /// `error`. Added in ABI 2 (the host requires the exact version).
    pub default_device:
        unsafe extern "C" fn(sink: *const DeviceSink, error: *const ErrorSink) -> Status,
    /// Watches the output sinks and the default one (ADR-0319) and writes the watch's handle
    /// to `watch`. On failure no thread is left running and the plugin no longer uses
    /// `host.user`. Added in ABI 3.
    pub watch: unsafe extern "C" fn(
        host: HostWatch,
        watch: *mut *mut c_void,
        error: *const ErrorSink,
    ) -> Status,
    /// Ends a watch from `watch`; after it returns no host function is called for it.
    pub unwatch: unsafe extern "C" fn(watch: *mut c_void),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn str_round_trips() {
        let s = "Built-in Audio";
        // SAFETY: `s` outlives the borrow.
        assert_eq!(unsafe { Str::new(s).as_str() }, Some(s));
        // SAFETY: the empty string is never read.
        assert_eq!(unsafe { Str::EMPTY.as_str() }, Some(""));
    }

    #[test]
    fn str_rejects_invalid_utf8() {
        let bytes = [0xff_u8, 0xfe];
        let s = Str {
            ptr: bytes.as_ptr(),
            len: bytes.len(),
        };
        // SAFETY: `bytes` outlives the borrow.
        assert_eq!(unsafe { s.as_str() }, None);
    }

    #[test]
    fn symbol_is_nul_terminated() {
        assert_eq!(PLUGIN_SYMBOL.last(), Some(&0));
        assert!(!PLUGIN_SYMBOL[..PLUGIN_SYMBOL.len() - 1].contains(&0));
    }
}
