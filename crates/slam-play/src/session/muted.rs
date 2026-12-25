//! Muted in the session (ADR-0300): the track's volume with the effects', the ruleset's
//! samples under the same adjustment, and Muted's metronome beat.

use super::*;

impl PlaySession {
    /// Gives the track the effects wanted, if it does not have them; a full queue retries on
    /// the next tick. Muted's volume at game `time` multiplies the effects' (lazer's volume
    /// adjustments aggregate); it is sent again as it moves.
    pub(super) fn sync_track(&mut self, track: &mut impl TrackControl, time: f64) {
        let new_effects = self.applied_effects != Some(self.track_effects);
        let gain = match &self.muted {
            Some(muted) => match muted.track_to_send(time, new_effects) {
                Some(gain) => gain,
                None => return,
            },
            None if new_effects => 1.0,
            None => return,
        };
        let mut adjustments = self.track_effects.adjustments(self.speed.frequency);
        let mut volume = 1.0;
        for adjustment in &mut adjustments {
            if let TrackAdjustment::Volume(v) = adjustment {
                *v *= gain;
                volume = *v;
            }
        }
        let sent = if new_effects {
            match track.adjust(&adjustments) {
                Ok(()) => {
                    self.applied_effects = Some(self.track_effects);
                    true
                }
                Err(_) => {
                    self.clock_errors += 1;
                    false
                }
            }
        } else {
            track.adjust(&[TrackAdjustment::Volume(volume)]).is_ok()
        };
        if sent && let Some(muted) = &mut self.muted {
            muted.track_sent(gain);
        }
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModMuted.cs (ApplyToDrawableRuleset)
    /// Plays the sounds of a step at game `time`: Muted turns the ruleset's samples down with
    /// the track, the ones that start and the slider loops that play.
    pub(super) fn update_sounds(&mut self, time: f64, sink: &mut impl VoiceSink) {
        let Some(muted) = &mut self.muted else {
            self.sounds.update(time, &self.log, &self.rules, sink);
            return;
        };
        let mut quiet = crate::muted::GainSink {
            sink: &mut *sink,
            gain: muted.hit_sound_gain(time),
        };
        self.sounds.update(time, &self.log, &self.rules, &mut quiet);
        if let Some(gain) = muted.loops_to_send(time) {
            self.sounds.adjust_looping(gain, sink);
            muted.loops_sent(gain);
        }
    }

    /// Muted's audio when its metronome beat is the play's only one (Target Practice's, at
    /// its own volume, takes the beat otherwise).
    pub(super) fn muted_metronome(&self) -> Option<&crate::muted::MutedAudio> {
        let target = self
            .initial
            .mods
            .mods()
            .iter()
            .any(|m| matches!(m, slam_osu::Mod::TargetPractice(t) if t.metronome));
        self.muted
            .as_ref()
            .filter(|m| m.settings().enable_metronome && !target)
    }
}

/// Muted's audio for `mods`, its volumes moving from the play's `start_time` (the score
/// processor's first combo, when it loads).
pub(super) fn muted_audio(mods: &ModSet, start_time: f64) -> Option<crate::muted::MutedAudio> {
    mods.mods().iter().find_map(|m| match m {
        slam_osu::Mod::Muted(settings) => {
            let mut muted = crate::muted::MutedAudio::new(*settings);
            muted.follow_combo(0, start_time);
            Some(muted)
        }
        _ => None,
    })
}
