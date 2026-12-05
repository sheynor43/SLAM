//! The plugin's real-time path does not allocate (ADR-0205).
//!
//! Loaded as a `.so`, the plugin has its own allocator, which the host's live test
//! (`slam-audio/tests/pipewire.rs`) cannot see. Linked here as an rlib, it uses this
//! binary's counting allocator, so the check covers its whole per-buffer path: buffer
//! acquisition, timing, the host call, release. Needs a running PipeWire server and
//! plays silence for about a second, so it is ignored by default:
//! `cargo test -p slam-audio-pw --test process_no_alloc -- --ignored`.
#![cfg(target_os = "linux")]

use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use slam_audio_abi::{CallbackInfo, ErrorSink, HostStream, Status, Str, StreamConfig};
use slam_testkit::AllocStats;

slam_testkit::install_counting_allocator!();

/// Callbacks skipped before checking: the first ones run while the device settles.
const WARMUP: u64 = 16;
/// Checked callbacks.
const CHECKED: u64 = 500;

#[derive(Default)]
struct Checker {
    /// Allocator stats of the RT thread at the previous callback; touched only there.
    last: UnsafeCell<Option<AllocStats>>,
    callbacks: AtomicU64,
    /// Callback count whose preceding interval allocated (0 = none).
    alloc_at: AtomicU64,
    missed: AtomicU64,
    failed: AtomicU64,
}

/// Compares the RT thread's allocator stats between consecutive callbacks and writes
/// silence.
unsafe extern "C" fn process(
    user: *mut c_void,
    out: *mut f32,
    samples: usize,
    _info: *const CallbackInfo,
) {
    let now = AllocStats::current();
    // SAFETY: `user` is the test's `Checker`, alive until `close` returns.
    let checker = unsafe { &*user.cast::<Checker>() };
    let n = checker.callbacks.fetch_add(1, Ordering::Relaxed) + 1;
    // SAFETY: only this function touches `last`, never concurrently (ABI contract).
    let last = unsafe { &mut *checker.last.get() };
    if n > WARMUP + 1
        && let Some(last) = *last
        && now.total() != last.total()
    {
        let _ = checker
            .alloc_at
            .compare_exchange(0, n, Ordering::Relaxed, Ordering::Relaxed);
    }
    if out.is_null() {
        checker.missed.fetch_add(1, Ordering::Relaxed);
    } else {
        // SAFETY: non-null `out` holds `samples` writable values for the call.
        unsafe { std::slice::from_raw_parts_mut(out, samples) }.fill(0.0);
    }
    *last = Some(now);
}

unsafe extern "C" fn failed(user: *mut c_void, _message: Str) {
    // SAFETY: as in `process`; only an atomic is touched.
    let checker = unsafe { &*user.cast::<Checker>() };
    checker.failed.fetch_add(1, Ordering::Relaxed);
}

unsafe extern "C" fn write_error(ctx: *mut c_void, message: Str) {
    // SAFETY: `ctx` is the test's `String`; `message` is live for the call.
    unsafe { *ctx.cast::<String>() = message.as_str().unwrap_or("?").to_owned() };
}

#[test]
#[ignore = "needs a running PipeWire server"]
fn plugin_process_path_does_not_allocate() {
    // SAFETY: the entry returns a pointer to a static table.
    let api = unsafe { &*slam_audio_pw::slam_audio_pw_plugin() };
    let checker = Checker::default();
    let config = StreamConfig {
        device: Str::EMPTY,
        name: Str::new("SLAM plugin test"),
        sample_rate: 48_000,
        buffer_frames: 128,
        channels: 2,
    };
    let host = HostStream {
        user: (&raw const checker).cast_mut().cast(),
        process,
        failed,
    };
    let mut error = String::new();
    let sink = ErrorSink {
        ctx: (&raw mut error).cast(),
        write: write_error,
    };
    let mut stream = std::ptr::null_mut();
    // SAFETY: config, checker, slot and sink outlive the call; the checker outlives the
    // stream, closed below.
    let status = unsafe { (api.open)(&config, host, &mut stream, &sink) };
    assert_eq!(status, Status::OK, "opening the stream: {error}");

    let deadline = Instant::now() + Duration::from_secs(10);
    while checker.callbacks.load(Ordering::Relaxed) < WARMUP + CHECKED {
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // SAFETY: `stream` came from `open` and is closed once.
    unsafe { (api.close)(stream) };

    let callbacks = checker.callbacks.load(Ordering::Relaxed);
    assert!(
        callbacks >= WARMUP + CHECKED,
        "callbacks stalled at {callbacks}"
    );
    assert_eq!(
        checker.alloc_at.load(Ordering::Relaxed),
        0,
        "plugin process path allocated before that callback"
    );
    assert_eq!(checker.failed.load(Ordering::Relaxed), 0, "stream failed");
    eprintln!(
        "{callbacks} callbacks, {} missed",
        checker.missed.load(Ordering::Relaxed)
    );
}
