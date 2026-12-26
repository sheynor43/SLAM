//! Wind Up, Wind Down and Adaptive Speed in the session (ADR-0301): the clock, the track,
//! the rules, the hit events, the sounds and the replay recorder follow the speed as it
//! changes, with the practice's speed on top.

use super::*;

/// Adaptive Speed's speed moves a little every update; the clock and the track take it again
/// once it has moved this far, so as not to queue track commands every update. Wind Up's and
/// Wind Down's speed moves in steps of 0.01.
const SEND_STEP: f64 = 0.005;

impl PlaySession {
    /// Updates the mods' speed to gameplay `time`, before the rules take the step; the
    /// play follows it once it has moved.
    pub(super) fn follow_play_speed(&mut self, time: f64) {
        let Some((speed, last)) = &mut self.play_speed else {
            return;
        };
        let elapsed = if last.is_nan() {
            0.0
        } else {
            (time - *last).max(0.0)
        };
        *last = time;
        let rate = speed.update(time, elapsed);
        let sent = self.speed.rate / self.practice_speed;
        if (rate - sent).abs() >= SEND_STEP - 1e-9 {
            self.refresh_speed();
        }
    }

    /// The speed of the mods (the changing one's now) times the practice's, given to
    /// everything that follows it; the clock and the track get it on the next sync.
    pub(super) fn refresh_speed(&mut self) {
        let own = match &self.play_speed {
            Some((speed, _)) => {
                let change = speed.change();
                Speed {
                    rate: change.rate,
                    tempo: change.rate / change.frequency,
                    frequency: change.frequency,
                }
            }
            None => Speed::of(&self.initial.mods),
        };
        let speed = Speed {
            rate: own.rate * self.practice_speed,
            tempo: own.tempo * self.practice_speed,
            ..own
        };
        if speed == self.speed {
            return;
        }
        if speed.frequency != self.speed.frequency {
            // The track's frequency goes with its other adjustments.
            self.applied_effects = None;
        }
        self.speed = speed;
        self.speed_set = false;
        if self.play_speed.is_some() {
            self.rate = own.rate;
        }
        self.rules.set_rate(speed.rate);
        self.hit_events.set_rate(speed.rate);
        self.sounds.set_rate(speed.rate);
        self.recorder.set_rate(speed.rate);
    }
}
