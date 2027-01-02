//! Starts and stops the update and draw threads.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;

use slam_input::EventSource;

use crate::draw::{Draw, DrawLoop};
use crate::limiter::{
    DEFAULT_SPIN_THRESHOLD_NS, FrameLimiter, InvalidRate, LimiterMode, Spin, SystemTimer,
    is_valid_hz,
};
use crate::snapshot::triple_buffer;
use crate::stats::EngineCounters;
use crate::update::{InvalidUpdateConfig, Update, UpdateLoop, UpdateStats, validate_hz};
use crate::wake::{Waker, wake_pair};

/// Stack of the update and draw threads: 8 MiB (the Linux main thread's size) rather than
/// Rust's 2 MiB default, as the shell's frames grow large in debug builds. Only reserved
/// address space; the pages a thread never touches cost nothing.
const THREAD_STACK: usize = 8 << 20;

/// Update and draw rates offered to the player, in Hz. Any rate between
/// [`MIN_HZ`](crate::limiter::MIN_HZ) and [`MAX_HZ`](crate::limiter::MAX_HZ) is accepted as well.
pub const RATE_PRESETS: [f64; 4] = [1000.0, 2000.0, 4000.0, 8000.0];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EngineConfig {
    /// Update rate in Hz, `MIN_HZ <= hz <= MAX_UPDATE_HZ`. Input wakes update in between.
    pub update_hz: f64,
    pub draw: LimiterMode,
    /// Most input events passed to one tick.
    pub event_batch: usize,
    /// Busy-wait before update deadlines.
    pub spin_threshold_ns: u64,
    /// Busy-wait before draw deadlines (ADR-0292).
    pub draw_spin: Spin,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            update_hz: 1000.0,
            draw: LimiterMode::Hz(1000.0),
            event_batch: 1024,
            spin_threshold_ns: DEFAULT_SPIN_THRESHOLD_NS,
            draw_spin: Spin::platform_default(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error(transparent)]
    Update(#[from] InvalidUpdateConfig),
    #[error(transparent)]
    DrawRate(#[from] InvalidRate),
    #[error("failed to spawn a thread: {0}")]
    Spawn(#[from] std::io::Error),
}

type UpdateHandle<U> = JoinHandle<UpdateLoop<U>>;
type DrawHandle<U, D> = JoinHandle<DrawLoop<<U as Update>::Snapshot, D, SystemTimer>>;

/// Running update and draw threads. Dropping it stops and joins them.
pub struct Engine<U: Update, D: Draw<U::Snapshot>> {
    stop: Arc<AtomicBool>,
    /// Set by whichever thread ends first, normally or by a panic.
    ended: Arc<AtomicBool>,
    update_rate: UpdateRateControl,
    draw_rate: DrawRateControl,
    counters: Arc<EngineCounters>,
    waker: Waker,
    update: Option<UpdateHandle<U>>,
    draw: Option<DrawHandle<U, D>>,
}

/// State of the threads after [`Engine::shutdown`].
pub struct Stopped<U, D> {
    pub update: U,
    pub draw: D,
    pub update_stats: UpdateStats,
    pub frames: u64,
}

impl<U: Update, D: Draw<U::Snapshot>> Engine<U, D> {
    /// Spawns the update thread (drains `source`, ticks `update`) and the draw thread
    /// (draws snapshots with `draw`). Every snapshot slot starts as `initial`.
    pub fn spawn(
        config: EngineConfig,
        update: U,
        draw: D,
        initial: U::Snapshot,
        source: EventSource,
    ) -> Result<Self, EngineError>
    where
        U::Snapshot: Clone,
    {
        Self::spawn_with_counters(config, update, draw, initial, source, Arc::default())
    }

    /// [`Engine::spawn`] publishing progress into `counters`, which `draw` may hold
    /// already (the frame-time overlay reads them).
    pub fn spawn_with_counters(
        config: EngineConfig,
        update: U,
        draw: D,
        initial: U::Snapshot,
        source: EventSource,
        counters: Arc<EngineCounters>,
    ) -> Result<Self, EngineError>
    where
        U::Snapshot: Clone,
    {
        let shared = EngineShared {
            counters,
            update_rate: UpdateRateControl::new(),
            draw_rate: DrawRateControl::new(),
        };
        Self::spawn_shared(config, update, draw, initial, source, shared)
    }

    /// [`Engine::spawn`] with handles created before the threads, which `update` and
    /// `draw` may hold already. The rates start as `config.update_hz` and `config.draw`.
    pub fn spawn_shared(
        config: EngineConfig,
        update: U,
        draw: D,
        initial: U::Snapshot,
        source: EventSource,
        shared: EngineShared,
    ) -> Result<Self, EngineError>
    where
        U::Snapshot: Clone,
    {
        let EngineShared {
            counters,
            update_rate,
            draw_rate,
        } = shared;
        let (writer, reader) = triple_buffer(initial);
        let (waker, parker) = wake_pair();
        let mut update_loop = UpdateLoop::new(
            update,
            source,
            parker,
            writer,
            config.update_hz,
            config.event_batch,
            config.spin_threshold_ns,
        )?;
        let mut limiter = FrameLimiter::new(config.draw)?;
        limiter.set_spin(config.draw_spin);
        let mut draw_loop = DrawLoop::new(draw, reader, limiter);

        let stop = Arc::new(AtomicBool::new(false));
        let ended = Arc::new(AtomicBool::new(false));
        // The loops start with these rates; each thread compares the shared ones
        // against them, so a change made before the thread first runs is not lost.
        let (initial_update, initial_draw) = (config.update_hz.to_bits(), encode_mode(config.draw));
        update_rate.hz.store(initial_update, Ordering::Relaxed);
        draw_rate.mode.store(initial_draw, Ordering::Relaxed);
        let mut engine = Self {
            stop: Arc::clone(&stop),
            ended: Arc::clone(&ended),
            update_rate: update_rate.clone(),
            draw_rate: draw_rate.clone(),
            counters: Arc::clone(&counters),
            waker,
            update: None,
            draw: None,
        };
        engine.update = Some({
            let (stop, counters) = (Arc::clone(&stop), Arc::clone(&counters));
            let ended = EndedOnDrop(Arc::clone(&ended));
            std::thread::Builder::new()
                .name("slam-update".into())
                .stack_size(THREAD_STACK)
                .spawn(move || {
                    let _ended = ended;
                    let mut applied = initial_update;
                    let mut scheduled_ticks = 0;
                    while !stop.load(Ordering::Acquire) {
                        let wanted = update_rate.hz.load(Ordering::Relaxed);
                        if wanted != applied {
                            // Validated by `UpdateRateControl::set_hz`.
                            let _ = update_loop.set_hz(f64::from_bits(wanted));
                            applied = wanted;
                        }
                        if update_loop.step() {
                            let stats = update_loop.stats();
                            counters.set_update_ticks(stats.ticks);
                            // Only a step on schedule has a new interval.
                            if stats.ticks - stats.input_ticks != scheduled_ticks {
                                scheduled_ticks = stats.ticks - stats.input_ticks;
                                counters.raise_update_interval_ns(stats.scheduled_interval_ns);
                            }
                        }
                    }
                    update_loop
                })?
        });
        // On failure `engine` is dropped, which stops the update thread.
        let ended = EndedOnDrop(ended);
        engine.draw = Some(
            std::thread::Builder::new()
                .name("slam-draw".into())
                .stack_size(THREAD_STACK)
                .spawn(move || {
                    let _ended = ended;
                    let mut applied = initial_draw;
                    draw_loop.start();
                    while !stop.load(Ordering::Acquire) {
                        let wanted = draw_rate.mode.load(Ordering::Relaxed);
                        if wanted != applied {
                            // Validated by `DrawRateControl::set_mode`.
                            let _ = draw_loop.set_mode(decode_mode(wanted));
                            applied = wanted;
                        }
                        draw_loop.step();
                        counters.set_draw_frames(draw_loop.frames());
                    }
                    draw_loop.stop();
                    draw_loop
                })?,
        );
        Ok(engine)
    }

    /// Wakes update when the input thread queues an event; pass to
    /// [`slam_input::EventSink::set_notify`].
    pub fn waker(&self) -> &Waker {
        &self.waker
    }

    /// Progress of the update and draw threads.
    pub fn counters(&self) -> &Arc<EngineCounters> {
        &self.counters
    }

    /// Changes the update rate while running. Takes effect at once: a sleeping update
    /// thread is woken and restarts its schedule.
    pub fn set_update_hz(&self, hz: f64) -> Result<(), InvalidUpdateConfig> {
        self.update_rate.set_hz(hz)?;
        self.waker.notify();
        Ok(())
    }

    pub fn update_hz(&self) -> f64 {
        self.update_rate.hz()
    }

    /// A handle that changes the update rate from any thread.
    pub fn update_rate(&self) -> &UpdateRateControl {
        &self.update_rate
    }

    /// Changes the draw frame rate while running. Takes effect after the frame being
    /// waited for (at most `1 / MIN_HZ`).
    pub fn set_draw_mode(&self, mode: LimiterMode) -> Result<(), InvalidRate> {
        self.draw_rate.set_mode(mode)
    }

    pub fn draw_mode(&self) -> LimiterMode {
        self.draw_rate.mode()
    }

    /// A handle that changes the draw rate from any thread.
    pub fn draw_rate(&self) -> &DrawRateControl {
        &self.draw_rate
    }

    /// Becomes true once the update or the draw thread has ended, normally (after a stop)
    /// or by a panic: a running engine whose flag is set has lost a thread, and
    /// [`Engine::shutdown`] resumes its panic. Polled off the hot paths, e.g. by a
    /// watcher that closes the window.
    pub fn ended(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.ended)
    }

    /// Stops both threads and returns their state. A panic in either thread is
    /// resumed here. Draw stops after the frame it is waiting for (at most
    /// `1 / MIN_HZ`).
    pub fn shutdown(mut self) -> Stopped<U, D> {
        self.request_stop();
        let update = join(self.update.take());
        let draw = join(self.draw.take());
        let update_stats = update.stats();
        let frames = draw.frames();
        Stopped {
            update: update.into_state(),
            draw: draw.into_state(),
            update_stats,
            frames,
        }
    }

    fn request_stop(&self) {
        self.stop.store(true, Ordering::Release);
        // Update may be asleep until a distant deadline.
        self.waker.notify();
    }
}

/// Handles shared with the threads, created before [`Engine::spawn_shared`].
pub struct EngineShared {
    pub counters: Arc<EngineCounters>,
    pub update_rate: UpdateRateControl,
    pub draw_rate: DrawRateControl,
}

/// Changes the update rate of a running engine; clones share one rate. The update
/// thread polls it after every step and restarts its schedule on a change.
///
/// It does not wake update: called from a tick, the change applies right after that
/// tick; from another thread, at update's next wakeup (an input event or a deadline at
/// the old rate). [`Engine::set_update_hz`] also wakes it.
#[derive(Clone, Debug)]
pub struct UpdateRateControl {
    /// `f64` bits of the rate.
    hz: Arc<AtomicU64>,
}

impl UpdateRateControl {
    /// A control for an engine not spawned yet; [`Engine::spawn_shared`] sets its
    /// starting rate.
    pub fn new() -> UpdateRateControl {
        UpdateRateControl {
            hz: Arc::new(AtomicU64::new(EngineConfig::default().update_hz.to_bits())),
        }
    }

    /// Requests a new update rate. Does not allocate or block.
    pub fn set_hz(&self, hz: f64) -> Result<(), InvalidUpdateConfig> {
        validate_hz(hz)?;
        self.hz.store(hz.to_bits(), Ordering::Relaxed);
        Ok(())
    }

    /// The last requested rate.
    pub fn hz(&self) -> f64 {
        f64::from_bits(self.hz.load(Ordering::Relaxed))
    }
}

impl Default for UpdateRateControl {
    fn default() -> UpdateRateControl {
        UpdateRateControl::new()
    }
}

/// Changes the draw rate of a running engine from any thread; clones share one rate.
/// The draw thread polls it once per frame and applies a change after the frame
/// being waited for (at most `1 / MIN_HZ`).
#[derive(Clone, Debug)]
pub struct DrawRateControl {
    /// See [`encode_mode`].
    mode: Arc<AtomicU64>,
}

impl DrawRateControl {
    /// A control for an engine not spawned yet; [`Engine::spawn_shared`] sets its
    /// starting rate.
    pub fn new() -> DrawRateControl {
        DrawRateControl {
            mode: Arc::new(AtomicU64::new(encode_mode(EngineConfig::default().draw))),
        }
    }

    /// Requests a new draw rate. Does not allocate or block.
    pub fn set_mode(&self, mode: LimiterMode) -> Result<(), InvalidRate> {
        if let Some(hz) = mode.hz()
            && !is_valid_hz(hz)
        {
            return Err(InvalidRate);
        }
        self.mode.store(encode_mode(mode), Ordering::Relaxed);
        Ok(())
    }

    /// The last requested rate.
    pub fn mode(&self) -> LimiterMode {
        decode_mode(self.mode.load(Ordering::Relaxed))
    }
}

impl Default for DrawRateControl {
    fn default() -> DrawRateControl {
        DrawRateControl::new()
    }
}

/// `Unlimited` is 0; a rate is its `f64` bits, never 0 since the rate is positive, with the
/// sign set when it is synced.
fn encode_mode(mode: LimiterMode) -> u64 {
    match mode {
        LimiterMode::Unlimited => 0,
        LimiterMode::Hz(hz) => hz.to_bits(),
        LimiterMode::Synced(hz) => (-hz).to_bits(),
    }
}

fn decode_mode(bits: u64) -> LimiterMode {
    let hz = f64::from_bits(bits);
    if bits == 0 {
        LimiterMode::Unlimited
    } else if hz < 0.0 {
        LimiterMode::Synced(-hz)
    } else {
        LimiterMode::Hz(hz)
    }
}

/// Sets the flag when dropped: at the end of a thread, also while it unwinds.
struct EndedOnDrop(Arc<AtomicBool>);

impl Drop for EndedOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

fn join<T>(handle: Option<JoinHandle<T>>) -> T {
    // Both handles are set by `spawn` and taken only once, by `shutdown`.
    let handle = handle.expect("thread already joined");
    handle
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

impl<U: Update, D: Draw<U::Snapshot>> Drop for Engine<U, D> {
    fn drop(&mut self) {
        self.request_stop();
        // Panics are dropped here: resuming them in drop could abort.
        if let Some(handle) = self.update.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.draw.take() {
            let _ = handle.join();
        }
    }
}
