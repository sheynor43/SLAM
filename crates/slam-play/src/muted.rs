//! Muted's audio: the track and the hit sounds fade as the combo builds, a metronome beat
//! rises in their place (lazer's `ModMuted`).

use std::sync::Arc;

use slam_audio::{PlayError, Sample, VoiceId, VoiceParams};
use slam_osu::mods::{MUTED_START_VOLUME, MUTED_VOLUME_DURATION, MutedSettings};

use crate::gameplay_sounds::VoiceSink;

// Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Transforms/DefaultEasingFunction.cs (OutQuint)
fn out_quint(t: f64) -> f64 {
    let t = t - 1.0;
    t * t * t * t * t + 1.0
}

/// A `BindableDouble` that `TransformBindableTo` moves along OutQuint over
/// [`MUTED_VOLUME_DURATION`]: a new transform starts from where the last one is.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Volume {
    from: f64,
    to: f64,
    start: f64,
}

impl Volume {
    fn new() -> Volume {
        Volume {
            from: MUTED_START_VOLUME,
            to: MUTED_START_VOLUME,
            start: f64::NEG_INFINITY,
        }
    }

    fn at(&self, time: f64) -> f64 {
        if time <= self.start {
            return self.from;
        }
        let t = ((time - self.start) / MUTED_VOLUME_DURATION).min(1.0);
        self.from + (self.to - self.from) * out_quint(t)
    }

    fn move_to(&mut self, to: f64, time: f64) {
        *self = Volume {
            from: self.at(time),
            to,
            start: time,
        };
    }
}

/// Muted's two volume adjustments, following the combo at gameplay time.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MutedAudio {
    settings: MutedSettings,
    main: Volume,
    metronome: Volume,
    combo: Option<u32>,
}

impl MutedAudio {
    /// Muted's audio for `settings`, both adjustments at their start volume until the first
    /// combo.
    pub(crate) fn new(settings: MutedSettings) -> MutedAudio {
        MutedAudio {
            settings,
            main: Volume::new(),
            metronome: Volume::new(),
            combo: None,
        }
    }

    /// The settings it plays with.
    pub(crate) fn settings(&self) -> MutedSettings {
        self.settings
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModMuted.cs (ApplyToScoreProcessor)
    /// Follows the score processor's combo at gameplay `time`: a change moves both
    /// volumes to their levels for it (the first call too, as `BindValueChanged(…, true)`).
    pub(crate) fn follow_combo(&mut self, combo: u32, time: f64) {
        if self.combo == Some(combo) {
            return;
        }
        self.combo = Some(combo);
        let (main, metronome) = self.settings.volumes(combo);
        self.metronome.move_to(metronome, time);
        self.main.move_to(main, time);
    }

    /// The track's volume adjustment at gameplay `time`, clamped as the audio clamps it.
    pub(crate) fn track_gain(&self, time: f64) -> f32 {
        self.main.at(time).clamp(0.0, 1.0) as f32
    }

    /// The hit sounds' volume adjustment at `time`: the track's when they fade with it.
    pub(crate) fn hit_sound_gain(&self, time: f64) -> f32 {
        if self.settings.affects_hit_sounds {
            self.track_gain(time)
        } else {
            1.0
        }
    }

    /// The metronome's volume adjustment at `time`, clamped.
    pub(crate) fn metronome_gain(&self, time: f64) -> f32 {
        self.metronome.at(time).clamp(0.0, 1.0) as f32
    }
}

/// A sink that plays its voices `gain` times as loud: the ruleset's audio container that
/// Muted adjusts.
pub(crate) struct GainSink<'a, S> {
    pub sink: &'a mut S,
    pub gain: f32,
}

impl<S: VoiceSink> VoiceSink for GainSink<'_, S> {
    fn play_voice(
        &mut self,
        sample: &Arc<Sample>,
        params: VoiceParams,
    ) -> Result<VoiceId, PlayError> {
        let params = VoiceParams {
            gain: params.gain * self.gain,
            ..params
        };
        self.sink.play_voice(sample, params)
    }

    fn stop_voice(&mut self, voice: VoiceId) -> Result<(), PlayError> {
        self.sink.stop_voice(voice)
    }

    fn set_voice_balance(&mut self, voice: VoiceId, balance: f32) -> Result<(), PlayError> {
        self.sink.set_voice_balance(voice, balance)
    }

    fn set_voice_gain(&mut self, voice: VoiceId, gain: f32, ramp_ms: f64) -> Result<(), PlayError> {
        self.sink.set_voice_gain(voice, gain * self.gain, ramp_ms)
    }

    fn set_voice_rate(&mut self, voice: VoiceId, rate: f64) -> Result<(), PlayError> {
        self.sink.set_voice_rate(voice, rate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volumes_ease_to_the_combo_from_where_they_are() {
        let mut muted = MutedAudio::new(MutedSettings::default());
        assert_eq!(muted.track_gain(0.0), 0.5);
        // Combo 0: the track goes up to full volume, the metronome to silence.
        muted.follow_combo(0, 0.0);
        assert_eq!(muted.track_gain(500.0), 1.0);
        assert_eq!(muted.metronome_gain(500.0), 0.0);
        let half = muted.track_gain(250.0);
        // OutQuint: past 0.5 + 0.5 × 31/32 at half time.
        assert!((f64::from(half) - (0.5 + 0.5 * (1.0 - 0.5f64.powi(5)))).abs() < 1e-6);
        // Combo 50 of 100 halves both, from where the track is at 100 ms.
        muted.follow_combo(50, 100.0);
        let from = muted.track_gain(100.0);
        assert!(from > 0.5 && from < 1.0);
        assert_eq!(muted.track_gain(600.0), 0.5);
        assert_eq!(muted.metronome_gain(600.0), 0.5);
        // The same combo again changes nothing.
        muted.follow_combo(50, 700.0);
        assert_eq!(muted.track_gain(700.0), 0.5);
    }

    #[test]
    fn hit_sounds_fade_only_when_set_to() {
        let mut settings = MutedSettings {
            mute_combo_count: 0,
            ..MutedSettings::default()
        };
        let mut muted = MutedAudio::new(settings);
        muted.follow_combo(0, 0.0);
        assert_eq!(muted.hit_sound_gain(1000.0), 0.0);
        settings.affects_hit_sounds = false;
        let mut muted = MutedAudio::new(settings);
        muted.follow_combo(0, 0.0);
        assert_eq!(muted.hit_sound_gain(1000.0), 1.0);
        assert_eq!(muted.track_gain(1000.0), 0.0);
    }
}
