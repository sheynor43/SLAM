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
        if (rate - self.rate).abs() >= SEND_STEP - 1e-9 {
            self.refresh_speed(false);
        }
    }

    /// The speed of the mods (the changing one's now) times the practice's, for the clock and
    /// the track (on the next sync), within what the track can play. The rules, the hit
    /// events, the sounds and the recorder take the mods' speed alone, as they did before
    /// the practice could change the speed. `force` gives it to them even if it did not
    /// change, as after a restart, which takes fresh rules.
    pub(super) fn refresh_speed(&mut self, force: bool) {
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
        let range = slam_audio::MIN_MUSIC_RATE..=slam_audio::MAX_MUSIC_RATE;
        let practice = self.practice_speed;
        let tempo = (own.tempo * practice).clamp(*range.start(), *range.end());
        let speed = Speed {
            rate: tempo * own.frequency,
            tempo,
            ..own
        };
        if speed != self.speed {
            // The track's frequency goes with its other adjustments; a fail's fall keeps the
            // frequency it started from.
            if speed.frequency != self.speed.frequency
                && self.track_effects == TrackEffects::Neutral
            {
                self.applied_effects = None;
            }
            self.speed = speed;
            self.speed_set = false;
        }
        if own.rate != self.rate || force {
            self.rate = own.rate;
            self.rules.set_rate(own.rate);
            self.hit_events.set_rate(own.rate);
            self.sounds.set_rate(own.rate);
            self.recorder.set_rate(own.rate);
        }
    }
}
