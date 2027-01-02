//! Draw loop: paces frames with the limiter and draws the latest snapshot.

use crate::limiter::{FrameLimiter, FrameWait, InvalidRate, LimiterMode, Timer};
use crate::snapshot::SnapshotReader;

/// Rendering run by the draw thread.
pub trait Draw<S>: Send + 'static {
    /// Runs on the draw thread before the first frame: take over thread-bound
    /// resources here, such as making a GL context current (ADR-0018).
    fn start(&mut self) {}

    /// Shows frames with vertical sync from now on, or without it, as at the start. Runs on
    /// the draw thread between frames, only when it changes.
    fn set_vertical_sync(&mut self, _on: bool) {}

    /// Draws one frame. Must not allocate, lock or do I/O.
    fn frame(&mut self, info: &FrameInfo, snapshot: &S);

    /// Runs on the draw thread after the last frame, before the state is handed back
    /// to the thread that stops the engine: release thread-bound resources here.
    fn stop(&mut self) {}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameInfo {
    /// Limiter result for this frame.
    pub wait: FrameWait,
    /// The snapshot was published after the one drawn in the previous frame.
    pub fresh: bool,
}

/// The draw thread's state. [`DrawLoop::step`] is one frame.
pub struct DrawLoop<S, D, T: Timer> {
    draw: D,
    reader: SnapshotReader<S>,
    limiter: FrameLimiter<T>,
    frames: u64,
}

impl<S, D: Draw<S>, T: Timer> DrawLoop<S, D, T> {
    pub fn new(draw: D, reader: SnapshotReader<S>, limiter: FrameLimiter<T>) -> Self {
        Self {
            draw,
            reader,
            limiter,
            frames: 0,
        }
    }

    /// Calls [`Draw::start`]. Run on the draw thread before the first [`DrawLoop::step`].
    pub fn start(&mut self) {
        self.draw.start();
        if self.mode().is_synced() {
            self.draw.set_vertical_sync(true);
        }
    }

    /// Calls [`Draw::stop`]. Run on the draw thread after the last [`DrawLoop::step`].
    pub fn stop(&mut self) {
        // Who takes the device over gets it as a new one.
        if self.mode().is_synced() {
            self.draw.set_vertical_sync(false);
        }
        self.draw.stop();
    }

    /// Waits for the frame deadline, takes the latest snapshot and draws it. Never
    /// waits for the update thread. Allocation-free.
    pub fn step(&mut self) {
        let wait = self.limiter.wait();
        crate::zone!("draw frame");
        crate::plot!("draw lateness (us)", wait.lateness_ns() as f64 / 1e3);
        let (snapshot, fresh) = self.reader.read();
        self.draw.frame(&FrameInfo { wait, fresh }, snapshot);
        self.frames += 1;
        crate::profiling::frame_mark();
    }

    /// Changes the frame rate. The limiter schedule restarts on the next frame.
    pub fn set_mode(&mut self, mode: LimiterMode) -> Result<(), InvalidRate> {
        let synced = self.mode().is_synced();
        self.limiter.set_mode(mode)?;
        if mode.is_synced() != synced {
            self.draw.set_vertical_sync(mode.is_synced());
        }
        Ok(())
    }

    pub fn mode(&self) -> LimiterMode {
        self.limiter.mode()
    }

    pub fn state(&self) -> &D {
        &self.draw
    }

    /// Frames drawn since start.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    pub fn into_state(self) -> D {
        self.draw
    }
}
