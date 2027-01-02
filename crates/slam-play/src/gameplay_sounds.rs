//! Gameplay sounds: hit samples queued on the mixer in the update tick that judges them, and
//! the looping samples of tracked sliders.
//!
//! Follows lazer's drawables:
//! - a judgement plays its object's samples only on the transition to a hit
//!   (`DrawableHitObject.UpdateState`), so a miss is silent;
//! - a slider judged a hit plays its tail samples, and only if its tail was hit too unless
//!   Classic's `AlwaysPlayTailSample` is on (`DrawableSlider.PlaySamples`);
//! - a slider plays `sliderslide`/`sliderwhistle` while it is tracked from its start time on,
//!   panned with its ball, and stops them when tracking is lost or the slider expires
//!   (`DrawableSlider.Update`, `OnKilled`).
//!
//! Gameplay rate mods do not change hit samples: lazer applies `IApplicableToSample` to
//! storyboard samples only.
//!
//! Samples are panned by the horizontal position of the drawable that plays them, as a
//! fraction of the playfield width (`CalculateSamplePlaybackBalance`). Positions are taken in
//! playfield space rather than through lazer's screen space round trip, which can move a
//! balance by 0.01 where it rounds at a midpoint.
//!
//! A spinner plays its bonus ticks through their judgements, and
//! (`DrawableSpinner.updateSpinningSample`, `Update`, `updateBonusScore`,
//! `UpdateHitStateTransforms`):
//! - `spinnerspin` in a loop from when it is first spun, fading in over 300 ms whenever the
//!   rotation tracker reports it spinning and out over 240 ms when it stops, until 240 ms after
//!   its judgement; its frequency follows the progress of the previous update;
//! - `spinnerbonus-max` for each whole spin after its last tick, restarting the sample rather
//!   than layering it.
//!
//! Neither is panned: lazer pans only a drawable's own samples. Fades are in gameplay time,
//! queued in real time (divided by the gameplay rate).

use std::sync::Arc;

use slam_audio::{MixerHandle, PlayError, Sample, VoiceGroup, VoiceId, VoiceParams};
use slam_osu::judgement::{Judgement, JudgementLog};
use slam_osu::objects::{OsuHitObject, OsuHitObjectKind, Slider, curve_position_at};
use slam_osu::rules::OsuRules;
use slam_osu::{Beatmap, Mod, ModSet, SliderPath, Vec2};

use crate::combo_burst::{ComboBurstSamples, ComboBursts};
use crate::hitsounds::{Hitsounds, Sound};
use crate::pause_loop::PauseLoop;
use crate::service::{COUNTDOWN_STEPS, ServiceSound};

/// Width of the playfield in osu!pixels.
const PLAYFIELD_WIDTH: f32 = 512.0;

/// Lazer's default `PositionalHitsoundsLevel`.
pub const DEFAULT_POSITIONAL_LEVEL: f32 = 0.2;

/// Most looping samples of one slider: `sliderslide` and `sliderwhistle`.
const MAX_SLIDING_SAMPLES: usize = 2;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableSpinner.cs (spinning_sample_*, fade_out_duration, updateSpinningSample)
/// Frequency of `spinnerspin` at no progress, relative to the sample's.
const SPINNING_BASE_FREQUENCY: f32 = 20_000.0 / 44_100.0;
/// Frequency `spinnerspin` gains per required spins done.
const SPINNING_MODULATION_RATIO: f32 = 40_000.0 / 44_100.0;
/// Highest frequency of `spinnerspin`.
const SPINNING_MAX_FREQUENCY: f32 = 100_000.0 / 44_100.0;
/// Fade-in of `spinnerspin` when spinning starts, in gameplay ms.
const SPINNING_FADE_IN: f64 = 300.0;
/// Fade-out of `spinnerspin` when spinning stops, and of the judged spinner, in gameplay ms.
const SPINNER_FADE_OUT: f64 = 240.0;

/// Start of every voice here: gameplay samples sound under the hitsound volume
/// (ADR-0046).
const HITSOUND: VoiceParams = VoiceParams {
    gain: 1.0,
    balance: 0.0,
    rate: 1.0,
    looping: false,
    group: VoiceGroup::Hitsounds,
};

/// Combo above which a break always sounds (lazer's `ComboEffects`).
const COMBO_BREAK_MIN_COMBO: u32 = 20;

/// Start of the fail sound: lazer's `FailAnimationContainer` plays it outside the
/// ruleset's samples, under the effects volume.
const EFFECT: VoiceParams = VoiceParams {
    group: VoiceGroup::Effects,
    ..HITSOUND
};

/// Where gameplay sounds go: the mixer, or a recorder in tests.
pub trait VoiceSink {
    /// Starts a voice (see [`MixerHandle::play_voice`]).
    fn play_voice(
        &mut self,
        sample: &Arc<Sample>,
        params: VoiceParams,
    ) -> Result<VoiceId, PlayError>;
    /// Stops a voice (see [`MixerHandle::stop_voice`]).
    fn stop_voice(&mut self, voice: VoiceId) -> Result<(), PlayError>;
    /// Sets the balance of a voice (see [`MixerHandle::set_voice_balance`]).
    fn set_voice_balance(&mut self, voice: VoiceId, balance: f32) -> Result<(), PlayError>;
    /// Moves the gain of a voice over `ramp_ms` of real time (see
    /// [`MixerHandle::set_voice_gain`]).
    fn set_voice_gain(&mut self, voice: VoiceId, gain: f32, ramp_ms: f64) -> Result<(), PlayError>;
    /// Sets the rate of a voice (see [`MixerHandle::set_voice_rate`]).
    fn set_voice_rate(&mut self, voice: VoiceId, rate: f64) -> Result<(), PlayError>;
}

impl VoiceSink for MixerHandle {
    fn play_voice(
        &mut self,
        sample: &Arc<Sample>,
        params: VoiceParams,
    ) -> Result<VoiceId, PlayError> {
        MixerHandle::play_voice(self, sample, params)
    }

    fn stop_voice(&mut self, voice: VoiceId) -> Result<(), PlayError> {
        MixerHandle::stop_voice(self, voice)
    }

    fn set_voice_balance(&mut self, voice: VoiceId, balance: f32) -> Result<(), PlayError> {
        MixerHandle::set_voice_balance(self, voice, balance)
    }

    fn set_voice_gain(&mut self, voice: VoiceId, gain: f32, ramp_ms: f64) -> Result<(), PlayError> {
        MixerHandle::set_voice_gain(self, voice, gain, ramp_ms)
    }

    fn set_voice_rate(&mut self, voice: VoiceId, rate: f64) -> Result<(), PlayError> {
        MixerHandle::set_voice_rate(self, voice, rate)
    }
}

/// Settings of gameplay sounds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoundSettings {
    /// Lazer's `PositionalHitsoundsLevel`, 0..=1: how far samples are panned by position.
    pub positional_level: f32,
    /// Classic's `AlwaysPlayTailSample`: a hit slider plays its tail samples even if its tail
    /// was missed.
    pub always_play_tail_sample: bool,
    /// The gameplay rate (lazer's `GetTrueGameplayRate`), above 0: fades are in gameplay
    /// time, the mixer's in real time.
    pub rate: f64,
    /// The skin's `SpinnerFrequencyModulate`: whether `spinnerspin` rises in pitch with the
    /// spinner's progress.
    pub spinner_frequency_modulate: bool,
    /// Lazer's `AlwaysPlayFirstComboBreak`: the first combo break of a play sounds whatever
    /// the combo was.
    pub always_play_first_combo_break: bool,
}

impl SoundSettings {
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModClassic.cs (ApplyToDrawableHitObject)
    /// The settings for a play with `mods`, at lazer's default positional level, with the
    /// skin's default spinner frequency modulation (on).
    pub fn for_mods(mods: &ModSet) -> SoundSettings {
        SoundSettings {
            positional_level: DEFAULT_POSITIONAL_LEVEL,
            always_play_tail_sample: mods.mods().iter().any(|m| match m {
                Mod::Classic(c) => c.always_play_tail_sample,
                _ => false,
            }),
            rate: mods.true_gameplay_rate(),
            spinner_frequency_modulate: true,
            always_play_first_combo_break: true,
        }
    }
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Objects/Drawables/DrawableHitObject.cs (CalculateSamplePlaybackBalance)
/// The balance of a sample played at `position` (0 at the left edge of the playfield, 1 at the
/// right) with positional level `level`, rounded to hundredths.
pub fn sample_balance(level: f32, position: f32) -> f32 {
    let balance_adjust_amount = level * 2.0;
    let returned_value = f64::from(balance_adjust_amount) * (f64::from(position) - 0.5);
    // `Math.Round(value, 2)`: scaled, rounded half to even, scaled back.
    ((returned_value * 100.0).round_ties_even() / 100.0) as f32
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableOsuHitObject.cs (CalculateDrawableRelativePosition)
/// The playback position of a drawable centred at `x` in the playfield.
fn playback_position(x: f32) -> f32 {
    x / PLAYFIELD_WIDTH
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableSlider.cs (UpdateAfterChildren)
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/SnakingSliderBody.cs (Refresh)
/// The x centre of a slider's drawable: its size is the bounding box of the whole path
/// (widened evenly by the path radius) and its origin the first vertex. The framework's
/// bounds also take in the path origin, which the first vertex of a decoded slider path
/// always is, so they are those of the vertices.
fn slider_centre_x(object: &OsuHitObject, slider: &Slider) -> f32 {
    let path = slider.path.calculated_path();
    let Some(first) = path.first() else {
        return object.stacked_position().x;
    };
    let (min, max) = path
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(min, max), v| {
            (min.min(v.x), max.max(v.x))
        });
    object.stacked_position().x - first.x + (min + max) / 2.0
}

/// A slider's ball, for panning its sliding samples.
#[derive(Debug, Clone)]
struct Ball {
    start_time: f64,
    duration: f64,
    span_count: i32,
    /// Stacked position of the slider.
    position: Vec2,
    path: SliderPath,
}

impl Ball {
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableSlider.cs (UpdateAfterChildren)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableSliderBall.cs (UpdateProgress)
    /// The ball's x position in the playfield after an update at `time`.
    fn x_at(&self, time: f64) -> f32 {
        let completion_progress = ((time - self.start_time) / self.duration).clamp(0.0, 1.0);
        self.position.x + curve_position_at(&self.path, self.span_count, completion_progress).x
    }
}

/// Where an object's samples play from.
#[derive(Debug, Clone, Copy)]
struct ObjectInfo {
    /// Playback position of the object's own samples.
    hit: f32,
    /// Range of `GameplaySounds::nested`: playback positions of a slider's nested objects.
    nested_start: u32,
    nested_len: u32,
    /// Index into `GameplaySounds::balls` of a slider.
    ball: Option<u32>,
    /// Index into `GameplaySounds::spinners` of a spinner.
    spinner: Option<u32>,
}

/// The sliding samples of a slider that plays them.
#[derive(Debug, Clone, Copy)]
struct Sliding {
    index: u32,
    voices: [VoiceId; MAX_SLIDING_SAMPLES],
    /// The gains `voices` started with, before a mod's volume adjustment.
    gains: [f32; MAX_SLIDING_SAMPLES],
    /// Bit `k` set: starting `voices[k]` failed; it is tried again in the next update.
    failed_starts: u8,
    balance: f32,
    /// Whether the slider was found alive in the current update.
    alive: bool,
}

/// The sound state of a spinner.
#[derive(Debug, Clone, Copy)]
struct SpinnerSounds {
    /// `progressUnclamped` as of the previous update, which sets the frequency of this one.
    progress: f32,
    /// `IsSpinning` as last seen.
    spinning: bool,
    /// Lazer's `RequestedPlaying` of `spinnerspin`: started (or to be started), not stopped.
    requested: bool,
    /// The `spinnerspin` voice; none until it starts, or again after `stop_all`.
    voice: VoiceId,
    /// The rate last set on `voice`; NaN when none was.
    rate: f64,
    /// The fade of `voice` is still to be queued.
    fade_pending: bool,
    /// The spinner's end time.
    end_time: f64,
    /// When `spinnerspin` stops: 240 ms after the judgement, as lazer times it.
    stop_at: f64,
    /// Bonus-max spins played so far.
    bonus_max: u32,
    /// The last `spinnerbonus-max` voice, stopped before the next starts.
    bonus_voice: VoiceId,
    /// Whether the spinner was found alive in the current update.
    alive: bool,
}

impl SpinnerSounds {
    const NEW: SpinnerSounds = SpinnerSounds {
        progress: 0.0,
        spinning: false,
        requested: false,
        voice: VoiceId::NONE,
        rate: f64::NAN,
        fade_pending: false,
        end_time: f64::INFINITY,
        stop_at: f64::INFINITY,
        bonus_max: 0,
        bonus_voice: VoiceId::NONE,
        alive: false,
    };
}

/// The sounds of a play: call [`GameplaySounds::update`] once per update tick, after the
/// rules, and [`GameplaySounds::stop_all`] when gameplay pauses or ends.
///
/// Not `Clone`: it owns the looping voices it started.
#[derive(Debug)]
pub struct GameplaySounds {
    hitsounds: Hitsounds,
    settings: SoundSettings,
    objects: Vec<ObjectInfo>,
    nested: Vec<f32>,
    balls: Vec<Ball>,
    /// Sliders playing their sliding samples; never more than the beatmap's sliders.
    sliding: Vec<Sliding>,
    /// The sound state of every spinner, in beatmap order.
    spinners: Vec<SpinnerSounds>,
    /// Indices into `spinners` whose `spinnerspin` is requested.
    spinning: Vec<u32>,
    /// Looping voices whose stop failed, tried again every update and in `stop_all`; a
    /// looping voice left playing would never end. Holds two per slider and one per spinner of
    /// the beatmap, enough unless tracking keeps being lost and regained while the queue stays
    /// full; voices beyond that are left playing (counted in `failed`).
    pending_stops: Vec<VoiceId>,
    /// Judgements of the log already played.
    seen: usize,
    /// Time of the previous update: lazer's slider reads its ball as placed after the
    /// previous frame.
    previous_time: f64,
    /// Mixer commands that failed (queue full or a sample in the wrong format).
    failed: u64,
    /// The skin's `failsound`, if it has one.
    fail: Option<Arc<Sample>>,
    /// The fail sound playing, or [`VoiceId::NONE`].
    fail_voice: VoiceId,
    /// The restart sound (ADR-0164).
    restart: Option<Arc<Sample>>,
    /// The skin's `combobreak`, if it has one.
    combo_break: Option<Arc<Sample>>,
    combo_burst_samples: ComboBurstSamples,
    combo_bursts: ComboBursts,
    /// The skin's countdown and section sounds (ADR-0140).
    service: ServiceSamples,
    /// Gameplay time of the first combo break that sounded or would have (lazer's
    /// `firstBreakTime`).
    first_break_time: Option<f64>,
    /// The pause and fail menus' `pause-loop` (ADR-0157); [`GameplaySounds::stop_all`]
    /// leaves it alone.
    pause: PauseLoop,
}

/// The skin's sounds of the service elements (ADR-0140).
#[derive(Debug, Clone, Default)]
pub struct ServiceSamples {
    /// `readys`, `count3s`, `count2s`, `count1s`, `gos`.
    pub countdown: [Option<Arc<Sample>>; COUNTDOWN_STEPS],
    pub section_pass: Option<Arc<Sample>>,
    pub section_fail: Option<Arc<Sample>>,
}

impl GameplaySounds {
    /// The sounds of `beatmap` (with its mods applied) from its resolved `hitsounds`. Call it
    /// off the hot paths.
    pub fn new(beatmap: &Beatmap, hitsounds: Hitsounds, settings: SoundSettings) -> Self {
        let mut objects = Vec::with_capacity(beatmap.hit_objects.len());
        let mut nested = Vec::new();
        let mut balls = Vec::new();
        let mut spinners = 0;
        for object in &beatmap.hit_objects {
            let info = match &object.kind {
                OsuHitObjectKind::Slider(slider) => {
                    let nested_start = nested.len();
                    nested.extend(
                        slider
                            .nested
                            .iter()
                            .map(|n| playback_position(n.stacked_position().x)),
                    );
                    balls.push(Ball {
                        start_time: object.start_time,
                        duration: slider.duration(object.start_time),
                        span_count: slider.span_count(),
                        position: object.stacked_position(),
                        path: slider.path.clone(),
                    });
                    // Object and sample counts of a beatmap fit in `u32`, as
                    // `ObjectRef` assumes.
                    ObjectInfo {
                        hit: playback_position(slider_centre_x(object, slider)),
                        nested_start: nested_start as u32,
                        nested_len: (nested.len() - nested_start) as u32,
                        ball: Some((balls.len() - 1) as u32),
                        spinner: None,
                    }
                }
                OsuHitObjectKind::Circle => ObjectInfo {
                    hit: playback_position(object.stacked_position().x),
                    nested_start: 0,
                    nested_len: 0,
                    ball: None,
                    spinner: None,
                },
                // A spinner and its ticks are centred on its position.
                OsuHitObjectKind::Spinner(_) => {
                    spinners += 1;
                    ObjectInfo {
                        hit: playback_position(object.stacked_position().x),
                        nested_start: 0,
                        nested_len: 0,
                        ball: None,
                        spinner: Some(spinners - 1),
                    }
                }
            };
            objects.push(info);
        }
        GameplaySounds {
            hitsounds,
            settings,
            objects,
            nested,
            sliding: Vec::with_capacity(balls.len()),
            spinners: beatmap
                .hit_objects
                .iter()
                .filter_map(|o| match &o.kind {
                    OsuHitObjectKind::Spinner(spinner) => Some(SpinnerSounds {
                        end_time: spinner.end_time,
                        ..SpinnerSounds::NEW
                    }),
                    _ => None,
                })
                .collect(),
            spinning: Vec::with_capacity(spinners as usize),
            // And the fail sound: one at a time; a second one whose stop never queued (a
            // full queue over restarts) is left to the shell's `stop_all`.
            pending_stops: Vec::with_capacity(
                balls.len() * MAX_SLIDING_SAMPLES + spinners as usize + 1,
            ),
            balls,
            seen: 0,
            previous_time: f64::NEG_INFINITY,
            failed: 0,
            fail: None,
            fail_voice: VoiceId::NONE,
            restart: None,
            combo_break: None,
            combo_burst_samples: ComboBurstSamples::default(),
            combo_bursts: ComboBursts::default(),
            service: ServiceSamples::default(),
            first_break_time: None,
            pause: PauseLoop::new(None),
        }
    }

    /// Sets the gameplay rate the fades are timed by from now on: Wind Up, Wind Down and
    /// Adaptive Speed change it during the play.
    pub fn set_rate(&mut self, rate: f64) {
        self.settings.rate = rate;
    }

    /// Plays `sample` on failing ([`hitsounds::effect`](crate::hitsounds::effect) of
    /// `failsound`); no sound without one.
    pub fn with_fail_sound(mut self, sample: Option<Arc<Sample>>) -> Self {
        self.fail = sample;
        self
    }

    /// Plays `sample` on each restart (ADR-0164); no sound without one.
    pub fn with_restart_sound(mut self, sample: Option<Arc<Sample>>) -> Self {
        self.restart = sample;
        self
    }

    /// Plays `sample` when the combo breaks ([`hitsounds::effect`](crate::hitsounds::effect)
    /// of `Gameplay/combobreak`); no sound without one.
    pub fn with_combo_break_sound(mut self, sample: Option<Arc<Sample>>) -> Self {
        self.combo_break = sample;
        self
    }

    pub fn with_combo_burst_samples(mut self, samples: ComboBurstSamples) -> Self {
        self.combo_burst_samples = samples;
        self
    }

    pub(crate) fn combo_bursts(&self) -> ComboBursts {
        self.combo_bursts
    }

    /// Plays `samples` for the countdown and the section pass or fail (ADR-0140); missing
    /// ones are silent.
    pub fn with_service_sounds(mut self, samples: ServiceSamples) -> Self {
        self.service = samples;
        self
    }

    /// Loops `sample` while the pause or fail menu shows
    /// ([`hitsounds::effect`](crate::hitsounds::effect) of `Gameplay/pause-loop`, ADR-0157);
    /// no sound without one.
    pub fn with_pause_loop(mut self, sample: Option<Arc<Sample>>) -> Self {
        self.pause = PauseLoop::new(sample);
        self
    }

    /// The pause or fail menu shows at `now_ns`: its loop starts and fades in.
    pub fn show_pause_loop(&mut self, now_ns: u64, sink: &mut impl VoiceSink) {
        self.pause.show(now_ns, sink);
    }

    /// The menu hides at `now_ns`: its loop fades out and stops.
    pub fn hide_pause_loop(&mut self, now_ns: u64) {
        self.pause.hide(now_ns);
    }

    /// Moves the menu loop's fades on to `now_ns`; call it every update tick.
    pub fn update_pause_loop(&mut self, now_ns: u64, sink: &mut impl VoiceSink) {
        self.pause.update(now_ns, sink);
    }

    /// Stops the menu loop at once, as the player screen goes. Returns whether the stop
    /// queued; call again until it does.
    pub fn stop_pause_loop(&mut self, sink: &mut impl VoiceSink) -> bool {
        self.pause.stop(sink)
    }

    /// Plays a sound of the service elements under the effects volume; it plays out.
    pub fn play_service(&mut self, sound: ServiceSound, sink: &mut impl VoiceSink) {
        let sample = match sound {
            ServiceSound::Countdown(step) => {
                self.service.countdown.get(step).and_then(Option::as_ref)
            }
            ServiceSound::SectionPass => self.service.section_pass.as_ref(),
            ServiceSound::SectionFail => self.service.section_fail.as_ref(),
        };
        if let Some(sample) = sample
            && sink.play_voice(sample, EFFECT).is_err()
        {
            self.failed += 1;
        }
    }

    /// Takes the samples and settings of `other`, sounds made for the same beatmap and mods
    /// with another skin or other settings (ADR-0096), and gives it these to free off the
    /// update thread. The looping voices stop first (the menu loop starts again with the
    /// next update while its menu shows); the state of the attempt stays: what has
    /// sounded, the first combo break, the spinners. Returns whether every stop was
    /// queued, as [`GameplaySounds::stop_all`]. Does not allocate.
    pub fn replace_samples(
        &mut self,
        other: &mut GameplaySounds,
        sink: &mut impl VoiceSink,
    ) -> bool {
        let stopped = self.stop_all(sink);
        let pause_stopped = self.pause.replace_sample(&mut other.pause, sink);
        std::mem::swap(&mut self.hitsounds, &mut other.hitsounds);
        std::mem::swap(&mut self.settings, &mut other.settings);
        std::mem::swap(&mut self.fail, &mut other.fail);
        std::mem::swap(&mut self.combo_break, &mut other.combo_break);
        std::mem::swap(
            &mut self.combo_burst_samples,
            &mut other.combo_burst_samples,
        );
        if !self.combo_burst_samples.enabled() {
            self.combo_bursts.clear_visible();
        }
        std::mem::swap(&mut self.service, &mut other.service);
        stopped && pause_stopped
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/ComboEffects.cs (onComboChange)
    /// Takes a change of the score's combo from `old` to `new` at gameplay time `time`: a
    /// break from above 20, or the first break of the play (if
    /// [`SoundSettings::always_play_first_combo_break`]), plays the combo break sound under the
    /// effects volume. Gameplay never rewinds, so lazer's rewind checks have nothing to do
    /// here, and it takes no judgements while seeking or paused. Lazer's catching up after a
    /// long frame (`IsCatchingUp`, samples disabled) is not modelled, as for the hitsounds: a
    /// break in one long step sounds.
    pub fn combo_changed(&mut self, old: u32, new: u32, time: f64, sink: &mut impl VoiceSink) {
        // A bindable notifies only when its value changes: a miss at no combo is silent,
        // even as the first break.
        if old == new {
            return;
        }
        if new > old && self.combo_burst_samples.enabled() {
            let sequence = self.combo_bursts.changed(old, new, time);
            if let Some(sample) = self.combo_burst_samples.sample(new, sequence)
                && sink.play_voice(sample, EFFECT).is_err()
            {
                self.failed += 1;
            }
        }
        if new == 0
            && (old > COMBO_BREAK_MIN_COMBO
                || (self.settings.always_play_first_combo_break && self.first_break_time.is_none()))
        {
            self.first_break_time = Some(time);
            // Not a looping or pausable sound: it plays out, as the fail sound.
            if let Some(sample) = &self.combo_break
                && sink.play_voice(sample, EFFECT).is_err()
            {
                self.failed += 1;
            }
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/FailAnimationContainer.cs (Start)
    /// Plays the fail sound, as the fail animation starts.
    pub fn play_fail(&mut self, sink: &mut impl VoiceSink) {
        let Some(sample) = &self.fail else { return };
        match sink.play_voice(sample, EFFECT) {
            Ok(voice) => self.fail_voice = voice,
            Err(_) => self.failed += 1,
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/PlayerLoader.cs (OnResuming)
    /// Plays the restart sound, as a restart starts the play again; it plays out.
    pub fn play_restart(&mut self, sink: &mut impl VoiceSink) {
        let Some(sample) = &self.restart else { return };
        if sink.play_voice(sample, EFFECT).is_err() {
            self.failed += 1;
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/FailAnimationContainer.cs (Stop)
    /// Stops the fail sound, as the player screen goes; it plays on under the fail menu.
    /// A stop that does not queue is retried with the looping samples' stops.
    pub fn stop_fail(&mut self, sink: &mut impl VoiceSink) {
        let voice = std::mem::replace(&mut self.fail_voice, VoiceId::NONE);
        self.stop_looping(voice, sink);
    }

    /// The settings in use.
    pub fn settings(&self) -> SoundSettings {
        self.settings
    }

    /// Mixer commands that failed so far. Hit samples and balance changes are dropped;
    /// starting and stopping looping samples is tried again in later updates.
    pub fn failed_commands(&self) -> u64 {
        self.failed + self.pause.failed_commands()
    }

    /// Plays the sounds of an update at `time`: the judgements `rules` added to `log` since the
    /// previous update, then the sliding samples of the sliders `rules` has alive, then the
    /// spinning and bonus-max samples of its alive spinners.
    pub fn update(
        &mut self,
        time: f64,
        log: &JudgementLog,
        rules: &OsuRules,
        sink: &mut impl VoiceSink,
    ) {
        self.retry_stops(sink);
        for judgement in log.events_since(self.seen) {
            self.play_judgement(judgement, rules, sink);
        }
        self.seen = log.events().len();
        self.update_sliding(time, rules, sink);
        self.update_spinners(time, rules, sink);
        self.previous_time = time;
    }

    // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModMuted.cs (ApplyToDrawableRuleset)
    /// Sets the sliding samples already playing to `adjust` times their gain: Muted's volume
    /// adjustment reaches the ruleset's samples while they play. The spinning sample takes it
    /// at its next fade.
    pub fn adjust_looping(&mut self, adjust: f32, sink: &mut impl VoiceSink) {
        for sliding in &self.sliding {
            for (k, &voice) in sliding.voices.iter().enumerate() {
                if voice != VoiceId::NONE
                    && sink
                        .set_voice_gain(voice, sliding.gains[k] * adjust, 0.0)
                        .is_err()
                {
                    self.failed += 1;
                }
            }
        }
    }

    /// Stops every looping sample, as when gameplay pauses or ends; the next update starts
    /// the sliding samples of tracked sliders again, and the spinning samples of spinners
    /// that still play them (from silence, fading in again if spinning). Returns whether every
    /// stop went through; if not, call it again (or keep updating) until it does.
    pub fn stop_all(&mut self, sink: &mut impl VoiceSink) -> bool {
        self.retry_stops(sink);
        for k in 0..self.sliding.len() {
            let sliding = self.sliding[k];
            self.stop(&sliding, sink);
        }
        self.sliding.clear();
        for k in 0..self.spinning.len() {
            let s = self.spinning[k] as usize;
            let voice = self.spinners[s].voice;
            self.stop_looping(voice, sink);
            let spinner = &mut self.spinners[s];
            spinner.voice = VoiceId::NONE;
            spinner.rate = f64::NAN;
            spinner.fade_pending = true;
        }
        self.pending_stops.is_empty()
    }

    /// The voices are gone with their mixer, whose ids another one counts anew (ADR-0319):
    /// forgets them without a stop. The next update starts the looping samples still due, as
    /// after [`stop_all`](Self::stop_all). Does not allocate.
    pub fn forget_voices(&mut self) {
        self.pending_stops.clear();
        self.sliding.clear();
        for spinner in &mut self.spinners {
            spinner.voice = VoiceId::NONE;
            spinner.bonus_voice = VoiceId::NONE;
            spinner.rate = f64::NAN;
            spinner.fade_pending |= spinner.requested;
        }
        self.fail_voice = VoiceId::NONE;
        self.pause.forget_voices();
    }

    /// Starts over for a play that restarts: stops every looping sample (as
    /// [`stop_all`](Self::stop_all), with the same return value) and forgets the judgements
    /// played and the spinners' state, so the next update takes a fresh log.
    pub fn reset(&mut self, sink: &mut impl VoiceSink) -> bool {
        let stopped = self.stop_all(sink);
        self.spinning.clear();
        for spinner in &mut self.spinners {
            *spinner = SpinnerSounds {
                end_time: spinner.end_time,
                ..SpinnerSounds::NEW
            };
        }
        self.seen = 0;
        self.previous_time = f64::NEG_INFINITY;
        // Lazer's restart makes a new `ComboEffects`.
        self.first_break_time = None;
        self.combo_bursts = ComboBursts::default();
        stopped
    }

    /// Tries the stops that failed before again.
    fn retry_stops(&mut self, sink: &mut impl VoiceSink) {
        self.pending_stops
            .retain(|&voice| sink.stop_voice(voice).is_err());
    }

    /// Stops the voices of `sliding`; a failed stop is kept to be tried again.
    fn stop(&mut self, sliding: &Sliding, sink: &mut impl VoiceSink) {
        for &voice in &sliding.voices {
            self.stop_looping(voice, sink);
        }
    }

    /// Stops a looping voice, if any; a failed stop is kept to be tried again.
    fn stop_looping(&mut self, voice: VoiceId, sink: &mut impl VoiceSink) {
        if voice != VoiceId::NONE && sink.stop_voice(voice).is_err() {
            self.failed += 1;
            if self.pending_stops.len() < self.pending_stops.capacity() {
                self.pending_stops.push(voice);
            }
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Objects/Drawables/DrawableHitObject.cs (UpdateState, PlaySamples)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableSlider.cs (PlaySamples)
    fn play_judgement(
        &mut self,
        judgement: &Judgement,
        rules: &OsuRules,
        sink: &mut impl VoiceSink,
    ) {
        let object = judgement.object;
        let Some(info) = self.objects.get(object.index as usize) else {
            return;
        };
        if let (Some(s), None) = (info.spinner, object.nested) {
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableSpinner.cs (UpdateHitStateTransforms)
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Judgements/JudgementResult.cs (TimeAbsolute)
            // The judged spinner fades out and stops `spinnerspin` once it has; its spinning
            // state is triggered again, which restarts the fade-out. Both run from the hit
            // state time: the judgement's, but at most the end time (a spinner's judgement has
            // no offset).
            let spinner = &mut self.spinners[s as usize];
            spinner.stop_at = judgement.time.min(spinner.end_time) + SPINNER_FADE_OUT;
            spinner.fade_pending = true;
        }
        let sounds = self.hitsounds.for_judgement(judgement);
        if sounds.is_empty() {
            return;
        }
        let position = match object.nested {
            Some(k) if k < info.nested_len => self.nested[(info.nested_start + k) as usize],
            // A spinner's ticks.
            Some(_) => info.hit,
            None => {
                if info.ball.is_some()
                    && !self.settings.always_play_tail_sample
                    && !rules.slider_tail_hit(object.index)
                {
                    return;
                }
                info.hit
            }
        };
        let balance = sample_balance(self.settings.positional_level, position);
        for sound in sounds {
            let params = VoiceParams {
                gain: sound.gain,
                balance,
                ..HITSOUND
            };
            if sink.play_voice(&sound.sample, params).is_err() {
                self.failed += 1;
            }
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableSlider.cs (Update, StopAllSamples)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Objects/Drawables/DrawableHitObject.cs (OnKilled)
    fn update_sliding(&mut self, time: f64, rules: &OsuRules, sink: &mut impl VoiceSink) {
        for sliding in &mut self.sliding {
            sliding.alive = false;
        }
        for live in rules.live_sliders() {
            let Some(ball) = self
                .objects
                .get(live.index as usize)
                .and_then(|info| info.ball)
                .map(|b| &self.balls[b as usize])
            else {
                continue;
            };
            let playing = self.sliding.iter().position(|s| s.index == live.index);
            if live.tracking && time >= ball.start_time {
                let balance = sample_balance(
                    self.settings.positional_level,
                    playback_position(ball.x_at(self.previous_time)),
                );
                let sounds = self.hitsounds.get(live.index, Sound::Sliding);
                debug_assert!(sounds.len() <= MAX_SLIDING_SAMPLES);
                let p = match playing {
                    Some(p) => p,
                    None => {
                        self.sliding.push(Sliding {
                            index: live.index,
                            voices: [VoiceId::NONE; MAX_SLIDING_SAMPLES],
                            gains: [1.0; MAX_SLIDING_SAMPLES],
                            failed_starts: (1 << sounds.len().min(MAX_SLIDING_SAMPLES)) - 1,
                            balance,
                            alive: true,
                        });
                        self.sliding.len() - 1
                    }
                };
                let sliding = &mut self.sliding[p];
                sliding.alive = true;
                // Lazer's bindable compares with `double.Equals`: NaN (a slider without
                // duration) equals NaN, and −0 equals 0.
                if !(sliding.balance == balance || sliding.balance.is_nan() && balance.is_nan()) {
                    sliding.balance = balance;
                    for &voice in &sliding.voices {
                        if voice != VoiceId::NONE && sink.set_voice_balance(voice, balance).is_err()
                        {
                            self.failed += 1;
                        }
                    }
                }
                for (k, sound) in sounds.iter().enumerate() {
                    if sliding.failed_starts & (1 << k) == 0 {
                        continue;
                    }
                    let params = VoiceParams {
                        gain: sound.gain,
                        balance,
                        looping: true,
                        ..HITSOUND
                    };
                    match sink.play_voice(&sound.sample, params) {
                        Ok(voice) => {
                            sliding.voices[k] = voice;
                            sliding.gains[k] = sound.gain;
                            sliding.failed_starts &= !(1 << k);
                        }
                        Err(_) => self.failed += 1,
                    }
                }
            } else if let Some(p) = playing {
                let sliding = self.sliding.swap_remove(p);
                self.stop(&sliding, sink);
            }
        }
        // Sliders that expired since the previous update.
        let mut k = 0;
        while k < self.sliding.len() {
            if self.sliding[k].alive {
                k += 1;
            } else {
                let sliding = self.sliding.swap_remove(k);
                self.stop(&sliding, sink);
            }
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableSpinner.cs (Update, updateSpinningSample, updateBonusScore, StopAllSamples)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/PausableSkinnableSound.cs (Play, Stop)
    /// The spinning and bonus-max samples of the alive spinners, in the drawable's order:
    /// the frequency from the previous update's progress, then the tracker's spinning state,
    /// then the bonus spins. Spinners that expired or faded out after their judgement stop
    /// `spinnerspin`.
    fn update_spinners(&mut self, time: f64, rules: &OsuRules, sink: &mut impl VoiceSink) {
        for &s in &self.spinning {
            self.spinners[s as usize].alive = false;
        }
        for live in rules.live_spinners() {
            let Some(s) = self
                .objects
                .get(live.index as usize)
                .and_then(|info| info.spinner)
            else {
                continue;
            };
            let spinner = &mut self.spinners[s as usize];
            spinner.alive = true;

            let rate = spinning_rate(spinner.progress, self.settings.spinner_frequency_modulate);
            spinner.progress = live.progress_unclamped;

            if live.is_spinning != spinner.spinning {
                spinner.spinning = live.is_spinning;
                spinner.fade_pending = true;
                if live.is_spinning && !spinner.requested && time < spinner.stop_at {
                    spinner.requested = true;
                    self.spinning.push(s);
                }
            }

            let faded_out = time >= spinner.stop_at;
            if spinner.requested && !faded_out {
                let sounds = self.hitsounds.get(live.index, Sound::Spinning);
                // A spinner has one spinning sample, or none without samples of its own.
                debug_assert!(sounds.len() <= 1);
                if let Some(sound) = sounds.first() {
                    if spinner.voice == VoiceId::NONE {
                        // `spinningSample` starts silent: its volume transform is the fade.
                        let params = VoiceParams {
                            gain: 0.0,
                            rate,
                            looping: true,
                            ..HITSOUND
                        };
                        match sink.play_voice(&sound.sample, params) {
                            Ok(voice) => {
                                spinner.voice = voice;
                                spinner.rate = rate;
                            }
                            Err(_) => self.failed += 1,
                        }
                    }
                    if spinner.voice != VoiceId::NONE {
                        if spinner.rate != rate {
                            match sink.set_voice_rate(spinner.voice, rate) {
                                Ok(()) => spinner.rate = rate,
                                Err(_) => self.failed += 1,
                            }
                        }
                        if spinner.fade_pending {
                            let (gain, fade) = if spinner.spinning {
                                (sound.gain, SPINNING_FADE_IN)
                            } else if spinner.stop_at.is_finite() {
                                // The judged spinner's fade-out ends when it stops. Lazer starts
                                // it in the past from the current volume, so it jumps to where
                                // it would be by now; here it fades from the current volume.
                                (0.0, spinner.stop_at - time)
                            } else {
                                (0.0, SPINNER_FADE_OUT)
                            };
                            match sink.set_voice_gain(
                                spinner.voice,
                                gain,
                                fade / self.settings.rate,
                            ) {
                                Ok(()) => spinner.fade_pending = false,
                                Err(_) => self.failed += 1,
                            }
                        }
                    }
                }
            }

            if live.bonus_max_spins > spinner.bonus_max {
                spinner.bonus_max = live.bonus_max_spins;
                // Played again within one update, the sample restarts each time: only the
                // last one is heard.
                if spinner.bonus_voice != VoiceId::NONE
                    && sink.stop_voice(spinner.bonus_voice).is_err()
                {
                    self.failed += 1;
                }
                spinner.bonus_voice = VoiceId::NONE;
                for sound in self.hitsounds.get(live.index, Sound::SpinnerBonusMax) {
                    let params = VoiceParams {
                        gain: sound.gain,
                        ..HITSOUND
                    };
                    match sink.play_voice(&sound.sample, params) {
                        Ok(voice) => spinner.bonus_voice = voice,
                        Err(_) => self.failed += 1,
                    }
                }
            }

            if faded_out {
                spinner.alive = false;
            }
        }
        // Spinners that expired, or faded out after their judgement.
        let mut k = 0;
        while k < self.spinning.len() {
            let s = self.spinning[k] as usize;
            if self.spinners[s].alive {
                k += 1;
            } else {
                self.spinning.swap_remove(k);
                let voice = self.spinners[s].voice;
                self.stop_looping(voice, sink);
                let spinner = &mut self.spinners[s];
                spinner.voice = VoiceId::NONE;
                spinner.requested = false;
            }
        }
    }
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableSpinner.cs (Update)
// Ported from osu-framework 2026.921.1: osu.Framework/Audio/BassRelativeFrequencyHandler.cs (setFrequency)
/// The rate of `spinnerspin` at `progress` (`progressUnclamped`), relative to the sample's.
///
/// The framework floors the channel frequency at 100 Hz, which this never reaches: the rate
/// is at least 20000/44100 and samples run at 1000 Hz at least. Its truncation to whole hertz
/// of the file's own rate is not reproduced, as samples are converted to the device's rate
/// on load: the pitch differs by less than 1 Hz.
fn spinning_rate(progress: f32, modulate: bool) -> f64 {
    if modulate {
        // `Math.Min(float, float)`; the frequency bindable widens it to double.
        f64::from(
            SPINNING_MAX_FREQUENCY
                .min(SPINNING_BASE_FREQUENCY + progress * SPINNING_MODULATION_RATIO),
        )
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn balance_is_centred_and_scaled_by_the_level() {
        assert_eq!(sample_balance(0.2, 0.5), 0.0);
        assert_eq!(sample_balance(0.2, 0.0), -0.2);
        assert_eq!(sample_balance(0.2, 1.0), 0.2);
        assert_eq!(sample_balance(1.0, 1.0), 1.0);
        assert_eq!(sample_balance(0.0, 1.0), 0.0);
        // 0.4 × (64 / 512 − 0.5) = −0.15.
        assert_eq!(sample_balance(0.2, playback_position(64.0)), -0.15);
    }

    #[test]
    fn balance_rounds_half_to_even() {
        // 2 × (0.5625 − 0.5) = 0.125 exactly: 12.5 hundredths round down to 0.12.
        assert_eq!(sample_balance(1.0, 0.5625), 0.12);
        // 2 × (0.6875 − 0.5) = 0.375 exactly: 37.5 hundredths round up to 0.38.
        assert_eq!(sample_balance(1.0, 0.6875), 0.38);
    }
}
