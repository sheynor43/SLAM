//! Frame limiter with absolute deadlines.
//!
//! Deadlines are computed from the frame index (`epoch + n * period`), so rounding
//! never accumulates and the schedule does not drift. Waiting is a coarse
//! high-resolution sleep followed by a busy-wait for the last `spin_threshold`.
//! A deadline missed by a whole period or more restarts the schedule from the
//! current time instead of bursting frames to catch up.

mod sys;

pub use sys::SystemTimer;

/// Highest supported frame rate.
pub const MAX_HZ: f64 = 8000.0;

/// Lowest supported rate. Lower rates make deadlines overflow and a running loop
/// unresponsive to rate changes for too long.
pub const MIN_HZ: f64 = 1.0;

/// Whether `hz` is a valid frame or update rate: finite, in `[MIN_HZ, MAX_HZ]`.
pub fn is_valid_hz(hz: f64) -> bool {
    hz.is_finite() && (MIN_HZ..=MAX_HZ).contains(&hz)
}

/// Default length of the busy-wait before each deadline.
pub const DEFAULT_SPIN_THRESHOLD_NS: u64 = 200_000;

/// What an adaptive busy-wait adds to the latest wake-ups it has seen.
pub const ADAPTIVE_SPIN_MARGIN_NS: u64 = 50_000;

/// Longest adaptive busy-wait: a timer later than this is spun through, not followed.
pub const ADAPTIVE_SPIN_MAX_NS: u64 = 2_000_000;

/// Time constant of the adaptive busy-wait's fading: the latest late wake-ups count for
/// about this long (half of it gone in 0.7 of it), whatever the rate and whether the
/// limiter slept.
pub const ADAPTIVE_SPIN_FADE_NS: u64 = 2_000_000_000;

/// How long before each deadline the limiter stops sleeping and busy-waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spin {
    /// Always this many nanoseconds.
    Fixed(u64),
    /// Follows how late the sleep wakes on this machine (ADR-0292): the latest wake-ups
    /// (shorter than a frame: longer ones are the thread being put aside, not the timer),
    /// fading over [`ADAPTIVE_SPIN_FADE_NS`], plus [`ADAPTIVE_SPIN_MARGIN_NS`], between
    /// [`DEFAULT_SPIN_THRESHOLD_NS`] and [`ADAPTIVE_SPIN_MAX_NS`]. A frame shorter than
    /// that is spun whole.
    Adaptive,
}

impl Spin {
    /// Adaptive on Windows, whose high-resolution timer wakes up to a few hundred
    /// microseconds late; fixed where the sleep keeps time (`clock_nanosleep`).
    pub const fn platform_default() -> Spin {
        if cfg!(windows) {
            Spin::Adaptive
        } else {
            Spin::Fixed(DEFAULT_SPIN_THRESHOLD_NS)
        }
    }
}

const NS_PER_SEC: f64 = 1_000_000_000.0;

/// Monotonic time source with a coarse sleep. Both use the same time base.
pub trait Timer {
    /// Current monotonic time in nanoseconds.
    fn now_ns(&self) -> u64;

    /// Sleeps until roughly `deadline_ns`. May wake early or late.
    fn sleep_until(&mut self, deadline_ns: u64);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LimiterMode {
    /// `wait` returns immediately.
    Unlimited,
    /// Fixed rate in frames per second, `MIN_HZ <= hz <= MAX_HZ`.
    Hz(f64),
    /// The same, each frame shown with vertical sync (ADR-0322). For a rate a little under a
    /// variable refresh rate display's own: the display follows the limiter, nothing tears
    /// and no frame waits in the queue.
    Synced(f64),
}

impl LimiterMode {
    /// The rate, `None` for unlimited.
    pub fn hz(self) -> Option<f64> {
        match self {
            LimiterMode::Unlimited => None,
            LimiterMode::Hz(hz) | LimiterMode::Synced(hz) => Some(hz),
        }
    }

    /// Whether frames are shown with vertical sync.
    pub fn is_synced(self) -> bool {
        matches!(self, LimiterMode::Synced(_))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("frame rate must be finite and in [{MIN_HZ}, {MAX_HZ}]")]
pub struct InvalidRate;

/// Result of a single [`FrameLimiter::wait`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameWait {
    /// Deadline of this frame. Equals `woke_ns` in unlimited mode.
    pub deadline_ns: u64,
    /// Time at which `wait` returned.
    pub woke_ns: u64,
    /// The deadline was missed by at least one period and the schedule restarted.
    pub resynced: bool,
}

impl FrameWait {
    /// How late `wait` returned relative to the deadline.
    pub fn lateness_ns(&self) -> u64 {
        self.woke_ns.saturating_sub(self.deadline_ns)
    }
}

pub struct FrameLimiter<T: Timer = SystemTimer> {
    timer: T,
    mode: LimiterMode,
    /// Zero in unlimited mode.
    period_ns: f64,
    spin: Spin,
    /// How late the sleep woke lately (`Spin::Adaptive`), fading with time.
    oversleep_ns: u64,
    /// When `oversleep_ns` last faded.
    faded_at_ns: u64,
    epoch_ns: u64,
    frame: u64,
    started: bool,
}

impl FrameLimiter<SystemTimer> {
    pub fn new(mode: LimiterMode) -> Result<Self, InvalidRate> {
        Self::with_timer(SystemTimer::new(), mode)
    }
}

impl<T: Timer> FrameLimiter<T> {
    pub fn with_timer(timer: T, mode: LimiterMode) -> Result<Self, InvalidRate> {
        let mut limiter = Self {
            timer,
            mode: LimiterMode::Unlimited,
            period_ns: 0.0,
            spin: Spin::platform_default(),
            oversleep_ns: 0,
            faded_at_ns: 0,
            epoch_ns: 0,
            frame: 0,
            started: false,
        };
        limiter.set_mode(mode)?;
        Ok(limiter)
    }

    /// Changes the mode. The schedule restarts on the next `wait`.
    pub fn set_mode(&mut self, mode: LimiterMode) -> Result<(), InvalidRate> {
        self.period_ns = match mode.hz() {
            None => 0.0,
            Some(hz) if is_valid_hz(hz) => NS_PER_SEC / hz,
            Some(_) => return Err(InvalidRate),
        };
        self.mode = mode;
        self.started = false;
        // Late wake-ups at another rate say nothing of this one's frames.
        self.oversleep_ns = 0;
        Ok(())
    }

    pub fn mode(&self) -> LimiterMode {
        self.mode
    }

    /// Sets how long before each deadline the limiter stops sleeping and busy-waits.
    /// Zero sleeps right up to the deadline; a threshold longer than the period
    /// never sleeps and spins for the whole frame.
    pub fn set_spin_threshold_ns(&mut self, ns: u64) {
        self.set_spin(Spin::Fixed(ns));
    }

    /// Sets how the busy-wait before each deadline is chosen.
    pub fn set_spin(&mut self, spin: Spin) {
        self.spin = spin;
        self.oversleep_ns = 0;
    }

    /// How the busy-wait before each deadline is chosen.
    pub fn spin(&self) -> Spin {
        self.spin
    }

    /// The busy-wait before the next deadline.
    pub fn spin_threshold_ns(&self) -> u64 {
        match self.spin {
            Spin::Fixed(ns) => ns,
            Spin::Adaptive => (self.oversleep_ns.saturating_add(ADAPTIVE_SPIN_MARGIN_NS))
                .clamp(DEFAULT_SPIN_THRESHOLD_NS, ADAPTIVE_SPIN_MAX_NS),
        }
    }

    pub fn timer(&self) -> &T {
        &self.timer
    }

    /// Lets the adaptive busy-wait's record of late wake-ups fade for the time since it
    /// last did: on every frame, so a busy-wait longer than the frame (which never
    /// sleeps, so never measures) still comes back down. Below `ADAPTIVE_SPIN_FADE_NS /
    /// elapsed` nanoseconds the step rounds to nothing, far under the shortest busy-wait.
    fn fade_oversleep(&mut self, now: u64) {
        let elapsed = now.saturating_sub(self.faded_at_ns);
        self.faded_at_ns = now;
        // Past the time constant all of it is gone; below it the product fits in a u64
        // (the record is at most 2 ms, so the product at most 2 ms × 2 s).
        let elapsed = elapsed.min(ADAPTIVE_SPIN_FADE_NS);
        let fade = self.oversleep_ns * elapsed / ADAPTIVE_SPIN_FADE_NS;
        self.oversleep_ns = self.oversleep_ns.saturating_sub(fade);
    }

    /// Records a sleep that woke `late_ns` after its target. One later than half a frame is
    /// the thread put aside, and one later than the longest busy-wait a coarse timer
    /// (`Sleep`): spinning saves neither, so they are left out.
    fn note_oversleep(&mut self, late_ns: u64) {
        if late_ns <= ADAPTIVE_SPIN_MAX_NS - ADAPTIVE_SPIN_MARGIN_NS
            && (late_ns as f64) < self.period_ns / 2.0
        {
            self.oversleep_ns = self.oversleep_ns.max(late_ns);
        }
    }

    /// Blocks until the next frame deadline. Allocation-free.
    pub fn wait(&mut self) -> FrameWait {
        if self.period_ns == 0.0 {
            let now = self.timer.now_ns();
            return FrameWait {
                deadline_ns: now,
                woke_ns: now,
                resynced: false,
            };
        }

        if !self.started {
            self.epoch_ns = self.timer.now_ns();
            self.frame = 0;
            self.started = true;
        }
        self.frame += 1;
        let deadline = self.epoch_ns + (self.frame as f64 * self.period_ns).round() as u64;

        let mut now = self.timer.now_ns();
        if self.spin == Spin::Adaptive {
            self.fade_oversleep(now);
        }
        if now >= deadline {
            let resynced = (now - deadline) as f64 >= self.period_ns;
            if resynced {
                self.epoch_ns = now;
                self.frame = 0;
            }
            return FrameWait {
                deadline_ns: deadline,
                woke_ns: now,
                resynced,
            };
        }

        let spin = self.spin_threshold_ns();
        if deadline - now > spin {
            let target = deadline - spin;
            self.timer.sleep_until(target);
            now = self.timer.now_ns();
            if self.spin == Spin::Adaptive {
                self.note_oversleep(now.saturating_sub(target));
            }
        }
        while now < deadline {
            std::hint::spin_loop();
            now = self.timer.now_ns();
        }

        FrameWait {
            deadline_ns: deadline,
            woke_ns: now,
            resynced: false,
        }
    }
}

// The limiter is created on one thread and moved to the draw thread.
const _: () = {
    const fn assert_send<T: Send>() {}
    assert_send::<FrameLimiter<SystemTimer>>();
};

#[cfg(test)]
mod tests;
