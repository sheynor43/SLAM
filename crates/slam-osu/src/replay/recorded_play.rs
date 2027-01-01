//! The input of a live lazer play, rebuilt from the replay lazer recorded of it (ADR-0316).
//!
//! A replay keeps the cursor at 60 Hz and the presses at the time of the update before the one
//! that the objects saw them in. Playing it back as it is, like lazer's own replays and ours,
//! gives a few other slider tails than the live play had.

use slam_formats::osu::Vec2;

use super::input::{ActionEvent, Actions, InputFrame};

/// The longest time between two cursor samples, in milliseconds, that a curve spans: a
/// recording pauses for longer than a few frames only when it was interrupted.
const MAX_GAP: f64 = 80.0;

/// The shortest time between two cursor samples, in milliseconds, that gives a direction: the
/// times are rounded to whole milliseconds, which distorts the speed over less.
const MIN_GAP: f64 = 4.0;

/// The most events waiting for the next update. Frames of one time hold a few at most; a
/// malformed replay with more gets them delivered early.
const MAX_PENDING: usize = 24;

/// Presses and releases on their way to the objects.
///
/// Lazer's input managers handle input before the gameplay clock advances: a press between the
/// updates at `a` and `b` is judged and recorded at `a`, and sliders see the key held from `b`
/// on. Every press and release between two updates arrives together.
// See osu-framework 2026.1222.0: osu.Framework/Input/PassThroughInputManager.cs (Handle)
// See osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/UI/FrameStabilityContainer.cs (UpdateSubTree), osu.Game/Rulesets/UI/ReplayRecorder.cs (RecordFrame)
#[derive(Debug, Clone)]
pub(super) struct PendingInput {
    events: [ActionEvent; MAX_PENDING],
    len: usize,
    /// Actions held after the events delivered so far.
    held: Actions,
}

impl PendingInput {
    pub(super) fn new() -> PendingInput {
        PendingInput {
            events: [ActionEvent {
                time: 0.0,
                position: Vec2::ZERO,
                action: Actions::NONE,
                pressed: false,
            }; MAX_PENDING],
            len: 0,
            held: Actions::NONE,
        }
    }

    /// How many of the waiting events the update at `time` delivers, with `incoming` more to
    /// come: all of them, or none while `time` is still the time they were recorded at.
    pub(super) fn due(&self, time: f64, incoming: usize) -> usize {
        let waits = self.len > 0
            && self.events[self.len - 1].time >= time
            && self.len + incoming <= MAX_PENDING;
        if waits { 0 } else { self.len }
    }

    /// The first `due` events and the actions held after them.
    pub(super) fn deliver(&mut self, due: usize) -> (&[ActionEvent], Actions) {
        let events = &self.events[..due];
        for event in events {
            self.held = if event.pressed {
                self.held | event.action
            } else {
                self.held.difference(event.action)
            };
        }
        (events, self.held)
    }

    /// Drops the waiting events if they were delivered (`due` of them) and adds `incoming`.
    pub(super) fn replace(&mut self, due: usize, incoming: &[ActionEvent]) {
        if due > 0 {
            self.len = 0;
        }
        for &event in incoming {
            self.events[self.len] = event;
            self.len += 1;
        }
    }
}

/// A cursor position the objects saw and the velocity there, per millisecond.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sample {
    time: f64,
    position: Vec2,
    velocity: (f64, f64),
}

/// The path of the cursor: a smooth curve through the positions of the replay's frames, a
/// cubic Hermite spline. A straight line cuts the corners of the path and hides short trips
/// out of a slider's follow circle.
#[derive(Debug, Clone)]
pub(super) struct CursorPath {
    /// Sorted by time, no two at one time.
    samples: Vec<Sample>,
    /// The last sample not after the time last asked for.
    index: usize,
}

impl CursorPath {
    /// The path of a replay whose updates are `update_interval` of track time apart. The
    /// frame of a press or release is recorded at the time of an update, but with the cursor
    /// the objects see at the next one.
    pub(super) fn new(frames: &[InputFrame], update_interval: f64) -> CursorPath {
        let mut samples: Vec<Sample> = Vec::with_capacity(frames.len());
        let mut held = Actions::NONE;
        for frame in frames {
            let delay = if frame.actions == held {
                0.0
            } else {
                update_interval
            };
            held = frame.actions;
            let time = frame.time + delay;
            while samples.last().is_some_and(|last| last.time >= time) {
                samples.pop();
            }
            samples.push(Sample {
                time,
                position: frame.position,
                velocity: (0.0, 0.0),
            });
        }
        for i in 0..samples.len() {
            samples[i].velocity = velocity(&samples, i);
        }
        CursorPath { samples, index: 0 }
    }

    /// The cursor at `time`, which must not go back between calls. `None` without frames.
    pub(super) fn position_at(&mut self, time: f64) -> Option<Vec2> {
        while self
            .samples
            .get(self.index + 1)
            .is_some_and(|next| next.time <= time)
        {
            self.index += 1;
        }
        let start = self.samples.get(self.index)?;
        let Some(end) = self.samples.get(self.index + 1) else {
            return Some(start.position);
        };
        if time <= start.time {
            return Some(start.position);
        }
        let duration = end.time - start.time;
        let t = (time - start.time) / duration;
        let (t2, t3) = (t * t, t * t * t);
        let along = |p0: f32, p1: f32, v0: f64, v1: f64| {
            let (p0, p1) = (f64::from(p0), f64::from(p1));
            if duration >= MAX_GAP {
                return (p0 + (p1 - p0) * t) as f32;
            }
            ((2.0 * t3 - 3.0 * t2 + 1.0) * p0
                + (t3 - 2.0 * t2 + t) * duration * v0
                + (3.0 * t2 - 2.0 * t3) * p1
                + (t3 - t2) * duration * v1) as f32
        };
        let (a, b) = (start, end);
        Some(Vec2::new(
            along(a.position.x, b.position.x, a.velocity.0, b.velocity.0),
            along(a.position.y, b.position.y, a.velocity.1, b.velocity.1),
        ))
    }
}

/// The velocity at sample `i`, from the nearest samples far enough on each side: the slope of
/// the parabola through the three, or of the line through two at a pause or an end.
fn velocity(samples: &[Sample], i: usize) -> (f64, f64) {
    let here = samples[i];
    let before = samples[..i]
        .iter()
        .rev()
        .find(|s| here.time - s.time >= MIN_GAP)
        .filter(|s| here.time - s.time < MAX_GAP);
    let after = samples[i + 1..]
        .iter()
        .find(|s| s.time - here.time >= MIN_GAP)
        .filter(|s| s.time - here.time < MAX_GAP);
    let slope = |a: &Sample, b: &Sample| {
        let time = b.time - a.time;
        (
            (f64::from(b.position.x) - f64::from(a.position.x)) / time,
            (f64::from(b.position.y) - f64::from(a.position.y)) / time,
        )
    };
    match (before, after) {
        (Some(a), Some(b)) => {
            let (to, from) = (slope(a, &here), slope(&here, b));
            let (gap_to, gap_from) = (here.time - a.time, b.time - here.time);
            let mix = |to: f64, from: f64| (to * gap_from + from * gap_to) / (gap_to + gap_from);
            (mix(to.0, from.0), mix(to.1, from.1))
        }
        (Some(a), None) => slope(a, &here),
        (None, Some(b)) => slope(&here, b),
        (None, None) => (0.0, 0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(time: f64, x: f32, actions: Actions) -> InputFrame {
        InputFrame {
            time,
            position: Vec2::new(x, 100.0),
            actions,
        }
    }

    fn x_at(frames: &[InputFrame], time: f64) -> f32 {
        let position = CursorPath::new(frames, 1.0).position_at(time).unwrap();
        assert_eq!(position.y, 100.0);
        position.x
    }

    #[test]
    fn path_passes_through_the_frames_and_keeps_straight_lines() {
        let frames = [0.0, 17.0, 33.0, 50.0].map(|t| frame(t, t as f32 * 2.0, Actions::NONE));
        for f in &frames {
            assert_eq!(x_at(&frames, f.time), f.position.x);
        }
        assert!((x_at(&frames, 25.0) - 50.0).abs() < 1e-4);
        assert_eq!(x_at(&frames, -5.0), 0.0);
        assert_eq!(x_at(&frames, 99.0), 100.0);
    }

    #[test]
    fn path_follows_an_arc_outside_its_chord() {
        // x = t^2 comes out exactly; the chord is 64 off.
        let frames = [0.0, 16.0, 32.0, 48.0].map(|t: f64| frame(t, (t * t) as f32, Actions::NONE));
        assert!((x_at(&frames, 24.0) - 576.0).abs() < 1e-3);
    }

    #[test]
    fn a_press_next_to_a_frame_does_not_bend_the_path() {
        // Steady 2 px/ms; the press at 101 has the cursor of 102.
        let frames = [
            frame(66.0, 132.0, Actions::NONE),
            frame(83.0, 166.0, Actions::NONE),
            frame(100.0, 200.0, Actions::NONE),
            frame(101.0, 204.0, Actions::LEFT),
            frame(117.0, 234.0, Actions::LEFT),
            frame(134.0, 268.0, Actions::LEFT),
        ];
        for t in 66..=134 {
            let x = x_at(&frames, f64::from(t));
            assert!((x - t as f32 * 2.0).abs() < 1e-3, "{t}: {x}");
        }
    }

    #[test]
    fn path_is_straight_over_a_pause_and_takes_the_last_of_equal_times() {
        let frames = [
            frame(0.0, 500.0, Actions::NONE),
            frame(1000.0, 0.0, Actions::NONE),
            frame(1000.0, 10.0, Actions::NONE),
            frame(1016.0, 26.0, Actions::NONE),
            frame(2016.0, 526.0, Actions::NONE),
        ];
        assert_eq!(x_at(&frames, 500.0), 255.0);
        assert_eq!(x_at(&frames, 1008.0), 18.0);
        assert_eq!(x_at(&frames, 1516.0), 276.0);
        assert_eq!(CursorPath::new(&[], 1.0).position_at(0.0), None);
    }

    #[test]
    fn a_full_buffer_is_delivered_early() {
        let press = ActionEvent {
            time: 5.0,
            position: Vec2::ZERO,
            action: Actions::LEFT,
            pressed: true,
        };
        let mut pending = PendingInput::new();
        pending.replace(0, &[press; MAX_PENDING]);
        assert_eq!(pending.due(5.0, 0), 0);
        assert_eq!(pending.due(5.0, 1), MAX_PENDING);
        assert_eq!(pending.due(5.5, 0), MAX_PENDING);
        assert_eq!(pending.deliver(MAX_PENDING).1, Actions::LEFT);
        pending.replace(MAX_PENDING, &[press]);
        assert_eq!(pending.due(6.0, 0), 1);
    }
}
