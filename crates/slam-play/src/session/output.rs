//! A play whose audio output is lost and comes back (ADR-0319).

use super::*;

impl PlaySession {
    /// Holds the play while there is no output; call it before every [`tick`](Self::tick)
    /// until [`change_output`](Self::change_output). Gameplay pauses, without the cooldown of
    /// the player's pauses, and cannot go on: the clock only runs out. A retry waits paused at
    /// its start.
    /// A fail animation, which goes with the track, is cut short. Does not allocate.
    pub fn hold_without_output(&mut self, now_ns: u64, sink: &mut impl VoiceSink) {
        // Not started: it waits for the first position as it is.
        if !self.started {
            return;
        }
        self.no_output = true;
        match self.phase {
            Phase::Playing | Phase::Resuming => self.pause_now(now_ns, sink),
            Phase::Failing { .. } => self.complete_fail(now_ns, sink, true),
            Phase::Paused
            | Phase::Failed
            | Phase::Passed { .. }
            | Phase::Results
            | Phase::Exited => {}
        }
    }

    /// Moves the play to another output at the same sample rate, whose player `track` has the
    /// play's track loaded and paused, and whose first position is known. The track goes to
    /// where the rules last were, under the new device's offset `global_ms`, and the looping
    /// sounds start anew with what plays. Does not allocate.
    pub fn change_output(&mut self, track: &impl TrackControl, global_ms: f64) {
        let at = match self.pending_seek {
            Some(target) => target,
            // Sent, but the old output never played it.
            None if self.clock.is_seeking() => self.last_seek,
            None => self.last_time,
        };
        self.no_output = false;
        // `at` is in game time: the seek below takes the new offset.
        self.offsets.global_ms = global_ms;
        self.clock.change_output(track);
        // The first tick seeks to the start by itself.
        if self.started {
            self.pending_seek = Some(at);
        }
        // The new player has none of these.
        self.speed_set = false;
        self.applied_effects = None;
        self.skip_dip = None;
        self.pending_fade = None;
        self.sounds.forget_voices();
    }
}
