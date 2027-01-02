//! PipeWire backend through the run-time loaded plugin `libslam_audio_pw.so` (ADR-0205).
//!
//! The plugin is the only part linking libpipewire, so the game starts without it and
//! runs silent. It is loaded once per process, never unloaded, and spoken to through the
//! C ABI of `slam-audio-abi`. The host keeps the callback, the playback position and the
//! counters: [`host_process`] runs on PipeWire's real-time thread for every buffer.

use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};

use slam_audio_abi::{
    ABI_VERSION, CallbackInfo as AbiInfo, DeviceSink, ErrorSink, HostStream, HostWatch,
    PLUGIN_FILE, PLUGIN_SYMBOL, PluginApi, PluginEntry, Status, Str, StreamConfig as AbiConfig,
};

use crate::hal::{
    AudioCallback, AudioError, CallbackInfo, DeviceInfo, StreamConfig, StreamCounters,
    StreamHandle, WatchHandle, WatchState,
};
use crate::position::{AudioPosition, PositionSnapshot};

/// Environment variable naming the plugin file, overriding the lookup next to the
/// executable.
const PLUGIN_ENV: &str = "SLAM_AUDIO_PW_PLUGIN";

/// A loaded plugin. `api` points into `_library`, which is never unloaded while the
/// plugin is reachable (it lives in [`PLUGIN`] for the whole process).
struct Plugin {
    api: &'static PluginApi,
    _library: libloading::Library,
}

static PLUGIN: OnceLock<Result<Plugin, String>> = OnceLock::new();

/// The plugin's function table; loads it on first use.
fn api() -> Result<&'static PluginApi, AudioError> {
    let plugin = PLUGIN.get_or_init(|| {
        let loaded = load(&candidates());
        match &loaded {
            Ok(_) => tracing::info!("PipeWire plugin loaded"),
            Err(err) => tracing::warn!(%err, "PipeWire plugin unavailable; no sound"),
        }
        loaded
    });
    match plugin {
        Ok(plugin) => Ok(plugin.api),
        Err(err) => Err(AudioError::Unavailable(format!("PipeWire plugin: {err}"))),
    }
}

/// Where to look for the plugin, in order: [`PLUGIN_ENV`] alone when set; else the
/// executable's directory and its parent (examples and test binaries live one level
/// below the plugin in `target/<profile>`).
fn candidates() -> Vec<PathBuf> {
    if let Some(path) = std::env::var_os(PLUGIN_ENV) {
        return vec![PathBuf::from(path)];
    }
    let Ok(exe) = std::env::current_exe() else {
        return Vec::new();
    };
    exe.ancestors()
        .skip(1)
        .take(2)
        .map(|dir| dir.join(PLUGIN_FILE))
        .collect()
}

/// Loads the first existing candidate and checks its ABI version.
fn load(candidates: &[PathBuf]) -> Result<Plugin, String> {
    let Some(path) = candidates.iter().find(|p| p.is_file()) else {
        let looked: Vec<_> = candidates.iter().map(|p| p.display().to_string()).collect();
        return Err(format!("{PLUGIN_FILE} not found (looked for {looked:?})"));
    };
    load_file(path)
}

fn load_file(path: &Path) -> Result<Plugin, String> {
    // SAFETY: loading runs the library's initialisers; the plugin is built from this
    // workspace and its only dependencies are libpipewire and the C runtime.
    let library = unsafe { libloading::Library::new(path) }
        .map_err(|err| format!("loading {}: {err}", path.display()))?;
    // SAFETY: the symbol has the `PluginEntry` signature (`slam-audio-abi`).
    let entry = unsafe { library.get::<PluginEntry>(PLUGIN_SYMBOL) }
        .map_err(|err| format!("{}: {err}", path.display()))?;
    // SAFETY: the entry takes no arguments and returns a pointer to a static table.
    let api = unsafe { entry() };
    if api.is_null() {
        return Err(format!("{}: no function table", path.display()));
    }
    // SAFETY: a non-null table from the entry starts with `abi_version` in every ABI
    // version; only that field is read before the version is known to match.
    check_version(unsafe { std::ptr::addr_of!((*api).abi_version).read() })?;
    // SAFETY: the table has this build's layout (checked above) and lives in the
    // library's statics, which `Plugin` keeps loaded for as long as it is reachable.
    let api: &'static PluginApi = unsafe { &*api };
    Ok(Plugin {
        api,
        _library: library,
    })
}

fn check_version(version: u32) -> Result<(), String> {
    if version == ABI_VERSION {
        Ok(())
    } else {
        Err(format!(
            "ABI version {version}, expected {ABI_VERSION} (plugin from another build)"
        ))
    }
}

/// Collects the error text of a failed plugin call.
unsafe extern "C" fn write_error(ctx: *mut c_void, message: Str) {
    // SAFETY: `ctx` is the `Option<String>` of `ErrorText::sink`; `message` is live for
    // the call.
    let text = unsafe { message.as_str() }.unwrap_or("(not UTF-8)");
    // SAFETY: as above.
    unsafe { *ctx.cast::<Option<String>>() = Some(text.to_owned()) };
}

/// Error text of one plugin call.
#[derive(Default)]
struct ErrorText(Option<String>);

impl ErrorText {
    fn sink(&mut self) -> ErrorSink {
        ErrorSink {
            ctx: (&raw mut self.0).cast(),
            write: write_error,
        }
    }

    fn into_error(self, status: Status) -> AudioError {
        let message = self.0.unwrap_or_else(|| "no reason given".to_owned());
        match status {
            Status::UNAVAILABLE => AudioError::Unavailable(message),
            Status::INVALID_CONFIG => {
                // `InvalidConfig` carries a static text; keep the plugin's reason in the log.
                tracing::warn!(%message, "PipeWire plugin rejected the stream config");
                AudioError::InvalidConfig("PipeWire cannot represent the stream format")
            }
            _ => AudioError::Stream(message),
        }
    }
}

unsafe extern "C" fn add_device(ctx: *mut c_void, id: Str, name: Str) {
    // SAFETY: the strings are live for the call (`DeviceSink` contract).
    let (Some(id), Some(name)) = (unsafe { id.as_str() }, unsafe { name.as_str() }) else {
        return;
    };
    // SAFETY: `ctx` is the `Vec` of `devices`, alive for the call.
    unsafe { &mut *ctx.cast::<Vec<DeviceInfo>>() }.push(DeviceInfo {
        id: id.to_owned(),
        name: name.to_owned(),
    });
}

/// Lists `Audio/Sink` nodes.
pub(crate) fn devices() -> Result<Vec<DeviceInfo>, AudioError> {
    let api = api()?;
    let mut found = Vec::new();
    let sink = DeviceSink {
        ctx: (&raw mut found).cast(),
        add: add_device,
    };
    let mut error = ErrorText::default();
    // SAFETY: both sinks and their targets outlive the call.
    let status = unsafe { (api.devices)(&sink, &error.sink()) };
    if status == Status::OK {
        Ok(found)
    } else {
        Err(error.into_error(status))
    }
}

/// Node name of the default sink (ADR-0231); `None` when the server names none.
pub(crate) fn default_device() -> Result<Option<String>, AudioError> {
    let api = api()?;
    let mut found: Vec<DeviceInfo> = Vec::new();
    let sink = DeviceSink {
        ctx: (&raw mut found).cast(),
        add: add_device,
    };
    let mut error = ErrorText::default();
    // SAFETY: both sinks and their targets outlive the call.
    let status = unsafe { (api.default_device)(&sink, &error.sink()) };
    if status == Status::OK {
        debug_assert!(found.len() <= 1, "the plugin names one default sink");
        Ok(found.pop().map(|device| device.id))
    } else {
        Err(error.into_error(status))
    }
}

/// Rate of the PipeWire graph (ADR-0102).
pub(crate) fn device_rate() -> Result<Option<u32>, AudioError> {
    let api = api()?;
    let mut rate = 0;
    let mut error = ErrorText::default();
    // SAFETY: `rate` and the sink outlive the call.
    let status = unsafe { (api.device_rate)(&mut rate, &error.sink()) };
    if status == Status::OK {
        Ok((rate != 0).then_some(rate))
    } else {
        Err(error.into_error(status))
    }
}

/// Host state of a stream, behind `HostStream::user`.
struct HostState {
    /// Touched only by [`host_process`], which the plugin never runs concurrently.
    callback: UnsafeCell<Box<dyn AudioCallback>>,
    position: Arc<AudioPosition>,
    counters: Arc<StreamCounters>,
}

/// Real-time trampoline for one server callback: counts it, fills the buffer through
/// the callback and publishes the position, as the in-process backend did (ADR-0022).
/// No allocations, locks or system calls; a panic in the callback aborts.
///
/// # Safety
/// `user` is a live [`HostState`]; `out` holds `samples` writable `f32` and `info` is
/// readable, or both are null; never called concurrently for one `user`.
unsafe extern "C" fn host_process(
    user: *mut c_void,
    out: *mut f32,
    samples: usize,
    info: *const AbiInfo,
) {
    // SAFETY: the caller guarantees a live state.
    let state = unsafe { &*user.cast::<HostState>() };
    state.counters.callbacks.fetch_add(1, Ordering::Relaxed);
    if out.is_null() || info.is_null() || samples == 0 {
        state
            .counters
            .missed_buffers
            .fetch_add(1, Ordering::Relaxed);
        return;
    }
    // SAFETY: non-null `info` is readable (caller contract).
    let info = unsafe { *info };
    // SAFETY: non-null `out` holds `samples` writable values, exclusive for the call.
    let out = unsafe { std::slice::from_raw_parts_mut(out, samples) };
    // SAFETY: only this function touches the callback, never concurrently.
    let callback = unsafe { &mut *state.callback.get() };
    let info = CallbackInfo {
        frame: info.frame,
        timestamp_ns: info.timestamp_ns,
        latency_ns: info.latency_ns,
        sample_rate: info.sample_rate,
        channels: info.channels,
    };
    // Unwinding must not cross the C frames of PipeWire below.
    if catch_unwind(AssertUnwindSafe(|| callback.process(out, &info))).is_err() {
        std::process::abort();
    }
    if info.timestamp_ns != 0 {
        state.position.publish(PositionSnapshot {
            frame: info.frame,
            timestamp_ns: info.timestamp_ns,
            latency_ns: info.latency_ns,
            sample_rate: info.sample_rate,
        });
    }
}

/// The stream failed after it opened (plugin loop thread).
///
/// # Safety
/// `user` is a live [`HostState`]; `message` is live for the call.
unsafe extern "C" fn host_failed(user: *mut c_void, message: Str) {
    // SAFETY: the caller guarantees a live state; only its atomics are touched.
    let state = unsafe { &*user.cast::<HostState>() };
    state.counters.failed.store(true, Ordering::Relaxed);
    // SAFETY: the caller guarantees a live message.
    match unsafe { message.as_str() } {
        Some("") => {}
        Some(message) => tracing::error!(%message, "PipeWire stream failed"),
        None => tracing::error!("PipeWire stream failed"),
    }
}

/// An open plugin stream; closing joins the plugin's loop thread, then frees the host
/// state.
pub(crate) struct PwStream {
    api: &'static PluginApi,
    stream: NonNull<c_void>,
    state: NonNull<HostState>,
}

// SAFETY: the plugin's `close` may run on any thread; the host state holds a `Send`
// callback and `Arc`s of `Sync` values.
unsafe impl Send for PwStream {}

impl StreamHandle for PwStream {}

impl Drop for PwStream {
    fn drop(&mut self) {
        // SAFETY: `stream` came from `open` and is closed once; after `close` returns the
        // plugin no longer touches the state, so it can be freed.
        unsafe {
            (self.api.close)(self.stream.as_ptr());
            drop(Box::from_raw(self.state.as_ptr()));
        }
    }
}

pub(crate) fn open_output(
    config: &StreamConfig,
    callback: Box<dyn AudioCallback>,
    position: Arc<AudioPosition>,
    counters: Arc<StreamCounters>,
) -> Result<PwStream, AudioError> {
    let api = api()?;
    let state = NonNull::from(Box::leak(Box::new(HostState {
        callback: UnsafeCell::new(callback),
        position,
        counters,
    })));
    let abi_config = AbiConfig {
        device: Str::new(config.device.as_deref().unwrap_or("")),
        name: Str::new(&config.name),
        sample_rate: config.sample_rate,
        buffer_frames: config.buffer_frames,
        channels: config.channels,
    };
    let host = HostStream {
        user: state.as_ptr().cast(),
        process: host_process,
        failed: host_failed,
    };
    let mut stream = std::ptr::null_mut();
    let mut error = ErrorText::default();
    // SAFETY: the config, its strings, the slot and the sink outlive the call; the state
    // stays alive until `close` (or is freed below once a failed `open` returned).
    let status = unsafe { (api.open)(&abi_config, host, &mut stream, &error.sink()) };
    match (status, NonNull::new(stream)) {
        (Status::OK, Some(stream)) => Ok(PwStream { api, stream, state }),
        (Status::OK, None) => {
            // A plugin bug: the stream may be running with no handle to close it, so the
            // state is leaked rather than freed under it.
            Err(AudioError::Stream(
                "PipeWire plugin returned no stream".to_owned(),
            ))
        }
        (status, _) => {
            // SAFETY: a failed `open` no longer uses the state (`PluginApi::open`).
            drop(unsafe { Box::from_raw(state.as_ptr()) });
            Err(error.into_error(status))
        }
    }
}

/// # Safety
/// `user` is a live [`WatchState`].
unsafe extern "C" fn watch_changed(user: *mut c_void) {
    // SAFETY: the caller guarantees a live state; only its atomics are touched.
    unsafe { &*user.cast::<WatchState>() }.change();
}

/// # Safety
/// `user` is a live [`WatchState`].
unsafe extern "C" fn watch_ended(user: *mut c_void) {
    // SAFETY: as above.
    unsafe { &*user.cast::<WatchState>() }.end();
}

/// A device watch of the plugin; ending it joins the plugin's thread.
pub(crate) struct PwWatch {
    api: &'static PluginApi,
    watch: NonNull<c_void>,
    /// What the plugin's thread writes: kept until it is joined.
    _state: Arc<WatchState>,
}

// SAFETY: the plugin's `unwatch` may run on any thread.
unsafe impl Send for PwWatch {}

impl WatchHandle for PwWatch {}

impl Drop for PwWatch {
    fn drop(&mut self) {
        // SAFETY: `watch` came from the plugin and ends once; the state outlives the call.
        unsafe { (self.api.unwatch)(self.watch.as_ptr()) };
    }
}

pub(crate) fn watch_devices(state: Arc<WatchState>) -> Result<PwWatch, AudioError> {
    let api = api()?;
    let host = HostWatch {
        user: Arc::as_ptr(&state).cast_mut().cast(),
        changed: watch_changed,
        ended: watch_ended,
    };
    let mut watch = std::ptr::null_mut();
    let mut error = ErrorText::default();
    // SAFETY: the slot and the sink outlive the call; `state` outlives the watch, or the
    // failed call.
    let status = unsafe { (api.watch)(host, &mut watch, &error.sink()) };
    match (status, NonNull::new(watch)) {
        (Status::OK, Some(watch)) => Ok(PwWatch {
            api,
            watch,
            _state: state,
        }),
        (Status::OK, None) => {
            // A plugin bug: a thread may be running with no handle to end it.
            std::mem::forget(state);
            Err(AudioError::Stream(
                "PipeWire plugin returned no watch".to_owned(),
            ))
        }
        (status, _) => Err(error.into_error(status)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    slam_testkit::install_counting_allocator!();

    struct Fill(f32);

    impl AudioCallback for Fill {
        fn process(&mut self, out: &mut [f32], _info: &CallbackInfo) {
            out.fill(self.0);
        }
    }

    fn state() -> Box<HostState> {
        Box::new(HostState {
            callback: UnsafeCell::new(Box::new(Fill(0.25))),
            position: Arc::new(AudioPosition::new()),
            counters: Arc::new(StreamCounters::default()),
        })
    }

    fn info(frame: u64, timestamp_ns: u64) -> AbiInfo {
        AbiInfo {
            frame,
            timestamp_ns,
            latency_ns: 6_000_000,
            sample_rate: 48_000,
            channels: 2,
        }
    }

    fn user(state: &mut HostState) -> *mut c_void {
        (state as *mut HostState).cast()
    }

    #[test]
    fn process_fills_and_publishes_the_position() {
        let mut state = state();
        let mut out = [0.0_f32; 256];
        let timing = info(512, 1_000);
        // SAFETY: live state, buffer and info.
        unsafe { host_process(user(&mut state), out.as_mut_ptr(), out.len(), &timing) };
        assert!(out.iter().all(|&s| s == 0.25));
        assert_eq!(state.counters.callbacks.load(Ordering::Relaxed), 1);
        assert_eq!(state.counters.missed_buffers.load(Ordering::Relaxed), 0);
        let published = state.position.read().unwrap();
        assert_eq!(published.frame, 512);
        assert_eq!(published.timestamp_ns, 1_000);
        assert_eq!(published.latency_ns, 6_000_000);
        assert_eq!(published.sample_rate, 48_000);
    }

    #[test]
    fn process_without_timing_does_not_publish() {
        let mut state = state();
        let mut out = [0.0_f32; 4];
        // SAFETY: live state, buffer and info.
        unsafe { host_process(user(&mut state), out.as_mut_ptr(), out.len(), &info(0, 0)) };
        assert!(out.iter().all(|&s| s == 0.25));
        assert!(state.position.read().is_none());
    }

    #[test]
    fn null_buffer_counts_a_miss() {
        let mut state = state();
        // SAFETY: live state; null buffer and info mark a miss.
        unsafe { host_process(user(&mut state), std::ptr::null_mut(), 0, std::ptr::null()) };
        assert_eq!(state.counters.callbacks.load(Ordering::Relaxed), 1);
        assert_eq!(state.counters.missed_buffers.load(Ordering::Relaxed), 1);
        assert!(state.position.read().is_none());
    }

    #[test]
    fn process_does_not_allocate() {
        let mut state = state();
        let mut out = [0.0_f32; 256];
        let timing = info(0, 1_000);
        let user = user(&mut state);
        slam_testkit::assert_no_alloc(|| {
            for _ in 0..4 {
                // SAFETY: live state, buffer and info.
                unsafe { host_process(user, out.as_mut_ptr(), out.len(), &timing) };
            }
            // SAFETY: live state; a miss.
            unsafe { host_process(user, std::ptr::null_mut(), 0, std::ptr::null()) };
        });
    }

    #[test]
    fn failure_sets_the_flag() {
        let mut state = state();
        // SAFETY: live state and message.
        unsafe { host_failed(user(&mut state), Str::new("node removed")) };
        assert!(state.counters.failed.load(Ordering::Relaxed));
    }

    #[test]
    fn missing_plugin_is_reported() {
        let missing = PathBuf::from("/nonexistent/slam/libslam_audio_pw.so");
        let err = load(&[missing]).err().unwrap();
        assert!(err.contains("not found"), "{err}");
        assert!(load(&[]).is_err());
    }

    #[test]
    fn a_file_that_is_not_a_library_is_rejected() {
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let err = load(&[manifest]).err().unwrap();
        assert!(err.starts_with("loading "), "{err}");
    }

    #[test]
    fn other_abi_versions_are_rejected() {
        check_version(ABI_VERSION).unwrap();
        let err = check_version(ABI_VERSION + 1).unwrap_err();
        assert!(err.contains("another build"), "{err}");
    }

    #[test]
    fn plugin_errors_keep_their_kind() {
        let text = |s: &str| ErrorText(Some(s.to_owned()));
        assert!(matches!(
            text("PipeWire: no server").into_error(Status::UNAVAILABLE),
            AudioError::Unavailable(m) if m == "PipeWire: no server"
        ));
        assert!(matches!(
            text("x").into_error(Status::INVALID_CONFIG),
            AudioError::InvalidConfig(_)
        ));
        assert!(matches!(
            ErrorText::default().into_error(Status(99)),
            AudioError::Stream(m) if m == "no reason given"
        ));
    }

    #[test]
    fn candidates_sit_next_to_the_executable_and_above() {
        // The test binary lives in `target/<profile>/deps`.
        let found = candidates();
        if std::env::var_os(PLUGIN_ENV).is_none() {
            assert_eq!(found.len(), 2);
            assert!(found.iter().all(|p| p.ends_with(PLUGIN_FILE)));
        }
    }
}
