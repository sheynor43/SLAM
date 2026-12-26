//! Mods: lazer's model (acronym + settings), the built-in osu!standard mods and the
//! [`GameplayMod`] trait that built-in and scripted mods share.
//!
//! A [`ModSet`] is built from a lazer score block ([`ModSet::from_api`]), a stable bitmask
//! ([`ModSet::from_legacy`]) or a whole replay ([`ModSet::from_replay`]). Settings are read
//! the way lazer's `APIMod.ToMod` reads them: a value lazer cannot convert keeps the default,
//! numbers are clamped and rounded to the setting's precision.
//!
//! Mods that change the beatmap (HR, EZ, DA, Mirror) do so through the beatmap hooks of
//! [`GameplayMod`]; [`ModSet::playable_beatmap`] runs them in lazer's order.

mod customise;
mod fun;
mod hotkeys;
mod increase;
mod multiplier;
mod muted;
mod random;
mod select;
mod set;
mod setting;
mod target_practice;
mod time_ramp;

use slam_formats::osr::{ApiMod, OsrError, Replay, ScoreInfo, SettingValue};
use slam_formats::osu as osu_file;

use crate::beatmap::{Beatmap, BeatmapError, Difficulty};
use crate::dotnet;
use crate::judgement::{HitResult, Judgement, Target};
use crate::objects::{ObjectDefaults, OsuHitObject, OsuHitObjectKind};
use crate::scoring::ScoreRank;
use setting::DifficultyRange;

pub use customise::{DifficultyAttribute, SettingInfo, SettingKind, SettingState, SliderBounds};
pub use fun::{
    AnimationStyle, ApproachDifferentSettings, barrel_roll_rotation, barrel_roll_sin_cos,
};
pub use hotkeys::{APPROACH_RATE_STEP, SPEED_STEP, SpeedHotkeys, change_approach_rate};
pub use increase::{AccuracyChallengeSettings, AccuracyMode, FLASHLIGHT_SIZE, FlashlightSettings};
pub use multiplier::{MultiplierVersion, TOTAL_SCORE_VERSION_MULTIPLIER_REBALANCE};
pub use muted::{MUTED_START_VOLUME, MUTED_VOLUME_DURATION, MutedSettings};
pub use random::RandomSettings;
pub use select::{ModType, mods_for, second_page_mods_for};
pub use set::ModSet;
#[cfg(test)]
use set::legacy;
pub use target_practice::{TargetPracticeSettings, UNDIM_DURATION};
pub use time_ramp::{
    AdaptiveSpeedSettings, FINAL_RATE_PROGRESS, RampKind, TimeRamp, TimeRampSettings,
};

/// Lazer's `LegacyScoreEncoder.FIRST_LAZER_VERSION`: replays of older versions come from
/// stable and are played with Classic.
pub const FIRST_LAZER_VERSION: i32 = 30_000_000;

/// Why a set of mods cannot be built.
#[derive(Debug, thiserror::Error)]
pub enum ModError {
    /// The same acronym appears twice, in any letter case (lazer cannot score such a set
    /// either).
    #[error("mod {0} appears more than once")]
    Duplicate(String),
    /// Two mods lazer does not allow together (`ModUtils.CheckCompatibleSet`).
    #[error("mods {0} and {1} are incompatible")]
    Incompatible(String, String),
    /// The replay's score-info block cannot be read.
    #[error(transparent)]
    Replay(#[from] OsrError),
}

/// How a mod changes the playback speed.
///
/// The track runs `rate` times faster. `frequency` of that is applied as a frequency change
/// (pitch moves with it); the rest, `rate / frequency`, as a tempo change (pitch kept).
/// Samples always get a frequency change by the full `rate` (lazer's
/// `ModRateAdjust.ApplyToSample`), whatever the pitch setting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RateChange {
    /// Overall speed factor.
    pub rate: f64,
    /// Part of the speed applied as a frequency change.
    pub frequency: f64,
}

/// Context of a score multiplier.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MultiplierContext<'a> {
    /// Which table of multipliers applies.
    pub version: MultiplierVersion,
    /// The beatmap's difficulty before mods (Difficulty Adjust compares against it).
    pub difficulty_without_mods: &'a Difficulty,
}

/// The interface of every mod, built-in or scripted (ARCHITECTURE §14), in the scope M1
/// needs: the beatmap and difficulty hooks, the speed, failing and the score multiplier.
/// Hooks that need the drawing and input types (`on_object_spawn`, `on_frame`,
/// `transform_input`, `on_judgement`) are added together with those types.
///
/// Lazer applies the beatmap hooks in this order (`WorkingBeatmap.GetPlayableBeatmap`):
/// [`apply_to_difficulty`](Self::apply_to_difficulty), the objects' defaults,
/// [`apply_to_hit_object`](Self::apply_to_hit_object) (all objects for one mod, then the next
/// mod), stacking, [`apply_to_beatmap`](Self::apply_to_beatmap). Together the last two are
/// `on_beatmap_load` of ARCHITECTURE §14.
pub trait GameplayMod {
    /// The mod's acronym, e.g. `DT`.
    fn acronym(&self) -> &str;

    /// Changes the converted objects before the difficulty mods and the defaults
    /// (lazer's `IApplicableAfterBeatmapConversion`).
    fn apply_after_conversion(&self, _objects: &mut [OsuHitObject]) {}

    /// Changes the difficulty settings before the objects get their defaults
    /// (lazer's `IApplicableToDifficulty`).
    fn apply_to_difficulty(&self, _difficulty: &mut Difficulty) {}

    /// Changes one object after the defaults are applied and before stacking
    /// (lazer's `IApplicableToHitObject`).
    fn apply_to_hit_object(&self, _object: &mut OsuHitObject) {}

    /// Changes the whole beatmap after stacking (lazer's `IApplicableToBeatmap`).
    fn apply_to_beatmap(&mut self, _beatmap: &mut Beatmap) {}

    /// The speed change, if the mod has one (lazer's `IApplicableToRate`).
    fn rate(&self) -> Option<RateChange> {
        None
    }

    /// Called when the player would fail; `false` prevents the fail (lazer's
    /// `IApplicableFailOverride.PerformFail`). May change the mod's state and the current
    /// `health` (0..=1), e.g. use up a life and refill the health.
    fn perform_fail(&mut self, _health: &mut f64) -> bool {
        true
    }

    /// Whether `judgement` of a `target` fails the play, besides running out of health
    /// (lazer's `ModFailCondition.FailCondition`). Called for every judgement until the play
    /// fails; a met condition still goes through [`perform_fail`](Self::perform_fail).
    fn fail_condition(&self, _judgement: &Judgement, _target: Target) -> bool {
        false
    }

    /// Whether the beatmap restarts when the play fails (lazer's
    /// `IApplicableFailOverride.RestartOnFail`).
    fn restart_on_fail(&self) -> bool {
        false
    }

    /// The score multiplier when this mod is the only one of its combination.
    fn score_multiplier(&self, _context: &MultiplierContext<'_>) -> f64 {
        1.0
    }

    /// Adjusts the rank of a play that has not failed, given its `accuracy` (lazer's
    /// `IApplicableToScoreProcessor.AdjustRank`).
    fn adjust_rank(&self, rank: ScoreRank, _accuracy: f64) -> ScoreRank {
        rank
    }
}

/// Speed and pitch settings of Double Time and Half Time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RateAdjust {
    /// `speed_change`: the playback speed.
    pub speed_change: f64,
    /// `adjust_pitch`: whether the pitch changes with the speed.
    pub adjust_pitch: bool,
}

/// Settings of Classic. All default to `true`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClassicSettings {
    /// `no_slider_head_accuracy`: sliders are scored by the number of ticks hit.
    pub no_slider_head_accuracy: bool,
    /// `classic_note_lock`: note lock applies to the full hit window.
    pub classic_note_lock: bool,
    /// `always_play_tail_sample`: a slider's tail sample plays even when missed.
    pub always_play_tail_sample: bool,
    /// `fade_hit_circle_early`: hit circles fade out into a miss, rather than after it.
    pub fade_hit_circle_early: bool,
    /// `classic_health`: stable's HP drain.
    pub classic_health: bool,
}

impl Default for ClassicSettings {
    fn default() -> Self {
        ClassicSettings {
            no_slider_head_accuracy: true,
            classic_note_lock: true,
            always_play_tail_sample: true,
            fade_hit_circle_early: true,
            classic_health: true,
        }
    }
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModDoubleTime.cs
/// `SpeedChange` of Double Time and Nightcore: default, minimum, maximum.
const SPEED_UP: (f64, f64, f64) = (1.5, 1.01, 2.0);
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModHalfTime.cs
/// `SpeedChange` of Half Time and Daycore: default, minimum, maximum.
const SPEED_DOWN: (f64, f64, f64) = (0.75, 0.5, 0.99);
/// `Precision = 0.01` of every `SpeedChange`, as decimal places.
const SPEED_DECIMALS: u32 = 2;

/// Hidden's fade-in, as a fraction of the preempt (`OsuModHidden.FADE_IN_DURATION_MULTIPLIER`).
pub const HIDDEN_FADE_IN_MULTIPLIER: f64 = 0.4;

/// Hidden's fade-out, as a fraction of the preempt (`OsuModHidden.FADE_OUT_DURATION_MULTIPLIER`).
pub const HIDDEN_FADE_OUT_MULTIPLIER: f64 = 0.3;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModHidden.cs (applyFadeInAdjustment)
fn hidden_fade_in(defaults: &mut ObjectDefaults) {
    defaults.time_fade_in = defaults.time_preempt * HIDDEN_FADE_IN_MULTIPLIER;
}

// Ported from osu-framework 2026.921.1: osu.Framework/Bindables/BindableNumber.cs (IsDefault)
/// `IsDefault` of a speed setting: within half the precision of the default.
fn is_default_speed(value: f64, default: f64) -> bool {
    (value - default).abs() <= 0.01 / 2.0
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModEasyWithExtraLives.cs
/// `Retries` of Easy: default, minimum, maximum.
const EASY_RETRIES: (i32, i32, i32) = (2, 0, 10);

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModHardRock.cs
/// `ADJUST_RATIO` of Hard Rock (Circle Size uses 1.3).
const HARD_ROCK_RATIO: f32 = 1.4;
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModEasy.cs
/// `ADJUST_RATIO` of Easy.
const EASY_RATIO: f32 = 0.5;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModDifficultyAdjust.cs
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModDifficultyAdjust.cs
/// Bounds of Circle Size, Drain Rate and Overall Difficulty in Difficulty Adjust.
const DA_RANGE: DifficultyRange = DifficultyRange {
    min: 0.0,
    max: 10.0,
    extended_min: None,
    extended_max: Some(11.0),
};
/// Bounds of Approach Rate in Difficulty Adjust.
const DA_AR_RANGE: DifficultyRange = DifficultyRange {
    min: 0.0,
    max: 10.0,
    extended_min: Some(-10.0),
    extended_max: Some(11.0),
};

/// Settings of Difficulty Adjust. A set value replaces the beatmap's; `None` keeps it.
///
/// Values are clamped to 0..=10 (Approach Rate -10..=11, the others 0..=11 with the extended
/// limits) when read, whatever `extended_limits` says, as lazer's `DifficultyBindable` does.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DifficultyAdjustSettings {
    /// `circle_size`.
    pub circle_size: Option<f32>,
    /// `approach_rate`.
    pub approach_rate: Option<f32>,
    /// `drain_rate`: HP drain.
    pub drain_rate: Option<f32>,
    /// `overall_difficulty`: accuracy.
    pub overall_difficulty: Option<f32>,
    /// `extended_limits`: whether the settings UI offers values beyond 10.
    pub extended_limits: bool,
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModMirror.cs (MirrorType)
/// The axes Mirror flips the objects along (lazer's `MirrorType`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MirrorType {
    /// Flip left and right.
    #[default]
    Horizontal,
    /// Flip up and down.
    Vertical,
    /// Flip both.
    Both,
    /// A value without a name, which a score block can carry; it flips nothing.
    Undefined(i32),
}

/// The members of `MirrorType` as `Enum.Parse` sees them.
const MIRROR_TYPE_NAMES: [(&str, i32); 3] = [("Horizontal", 0), ("Vertical", 1), ("Both", 2)];

impl MirrorType {
    /// The enum of a raw value.
    pub fn from_raw(value: i32) -> MirrorType {
        match value {
            0 => MirrorType::Horizontal,
            1 => MirrorType::Vertical,
            2 => MirrorType::Both,
            v => MirrorType::Undefined(v),
        }
    }

    /// The raw value, as lazer writes it into a score block.
    pub fn raw(self) -> i32 {
        match self {
            MirrorType::Horizontal => 0,
            MirrorType::Vertical => 1,
            MirrorType::Both => 2,
            MirrorType::Undefined(v) => v,
        }
    }
}

/// A mod with its settings.
#[derive(Debug, Clone, PartialEq)]
pub enum Mod {
    /// `NF`.
    NoFail,
    /// `EZ`, with `retries` extra lives (0..=10).
    Easy {
        /// `retries`: extra lives.
        retries: i32,
        /// Extra lives used up in this play: state of the play, not a setting, so it stays out
        /// of the settings and the score multiplier (lazer's private `retries` counter).
        lives_used: i32,
    },
    /// `HT`, speed 0.5..=0.99.
    HalfTime(RateAdjust),
    /// `DC`, speed 0.5..=0.99; the pitch drops as at the default speed.
    Daycore {
        /// `speed_change`: the playback speed.
        speed_change: f64,
    },
    /// `HR`.
    HardRock,
    /// `DT`, speed 1.01..=2.
    DoubleTime(RateAdjust),
    /// `NC`, speed 1.01..=2; the pitch rises as at the default speed.
    Nightcore {
        /// `speed_change`: the playback speed.
        speed_change: f64,
    },
    /// `HD`.
    Hidden {
        /// `only_fade_approach_circles`: the object bodies do not fade.
        only_fade_approach_circles: bool,
    },
    /// `TC`.
    Traceable,
    /// `CL`.
    Classic(ClassicSettings),
    /// `DA`.
    DifficultyAdjust(DifficultyAdjustSettings),
    /// `MR`.
    Mirror {
        /// `reflection`: the flipped axes.
        reflection: MirrorType,
    },
    /// `SD`: a combo break fails the play.
    SuddenDeath {
        /// `restart`: restart the beatmap on failing.
        restart: bool,
        /// `fail_on_slider_tail`: missing a slider's tail fails the play too.
        fail_on_slider_tail: bool,
    },
    /// `PF`: any result short of the best fails the play.
    Perfect {
        /// `restart`: restart the beatmap on failing (on by default).
        restart: bool,
    },
    /// `AT`: the game plays the beatmap, from frames of [`crate::auto`] (ADR-0153).
    Autoplay,
    /// `CN`: Autoplay with the playfield and the HUD hidden, over the undimmed background.
    Cinema,
    /// `RX`: the game presses the buttons (ADR-0153).
    Relax,
    /// `AP`: the game moves the cursor (ADR-0153).
    Autopilot,
    /// `FL`: only the area around the cursor is visible.
    Flashlight(FlashlightSettings),
    /// `BL`: blinds close in from the sides as the health rises and open in breaks.
    Blinds,
    /// `ST`: once a slider is started, losing it misses its tail.
    StrictTracking,
    /// `AC`: the play fails when its accuracy drops too low.
    AccuracyChallenge(AccuracyChallengeSettings),
    /// `TP`: the beatmap becomes circles on its beats, placed at random.
    TargetPractice(TargetPracticeSettings),
    /// `MU`: the music fades as the combo builds, with a metronome in its place.
    Muted(MutedSettings),
    /// `BU`: judgements leave bubbles that swell with the combo; the judgements are hidden.
    Bubbles,
    /// `BM`: the cursor grows with the combo.
    Bloom {
        /// `max_size_combo_count`: the combo at which the cursor is largest.
        max_size_combo_count: i32,
        /// `max_cursor_size`: how many times larger it grows.
        max_cursor_size: f32,
    },
    /// `DP`: circles and sliders come from far away.
    Depth {
        /// `max_depth`: how far away objects appear.
        max_depth: f32,
        /// `show_approach_circles`: whether circles keep their approach circles.
        show_approach_circles: bool,
    },
    /// `RD`: the objects move to random positions, keeping their spacing.
    Random(RandomSettings),
    /// `AL`: the buttons must be pressed in turn.
    Alternate,
    /// `SG`: only one button may be pressed.
    SingleTap,
    /// `SO`: spinners turn by themselves.
    SpunOut,
    /// `TD`: the play was made on a touchscreen; only the rating changes.
    TouchDevice,
    /// `SV2`: a stable score set with stable's ScoreV2 scoring, which is not modelled.
    ScoreV2,
    /// `AD`: approach circles start at another size and shrink with another easing.
    ApproachDifferent(ApproachDifferentSettings),
    /// `NS`: the cursor fades out as the combo grows.
    NoScope {
        /// `hidden_combo_count`: the combo at which the cursor is gone; 0: always gone.
        hidden_combo_count: i32,
    },
    /// `SY`: objects take the colour of their beat division.
    Synesthesia,
    /// `TR`: objects come in from an offset that turns from one object to the next.
    Transform,
    /// `WG`: objects jump about their positions until they start, sliders and spinners
    /// until they end.
    Wiggle {
        /// `strength`: how far they jump, a multiple of 7 osu!pixels.
        strength: f64,
    },
    /// `MG`: circles and sliders are drawn to the cursor.
    Magnetised {
        /// `attraction_strength`: how strong the pull is.
        attraction_strength: f32,
    },
    /// `RP`: circles and sliders run from the cursor.
    Repel {
        /// `repulsion_strength`: how strong the push is.
        repulsion_strength: f32,
    },
    /// `FR`: every object of a combo appears with its first, approach circles at the usual
    /// speed.
    FreezeFrame,
    /// `BR`: the playfield turns on a wheel.
    BarrelRoll {
        /// `spin_speed`: turns a minute.
        spin_speed: f64,
        /// `direction`: lazer's `RotationDirection`, 1 for counterclockwise, as read.
        direction: i32,
    },
    /// `SI`: circles spin in and sliders grow in, without approach circles.
    SpinIn,
    /// `GR`: objects grow to their size over the preempt, without approach circles.
    Grow {
        /// `start_scale`: the size they start at.
        start_scale: f32,
    },
    /// `DF`: objects shrink to their size over the preempt, without approach circles.
    Deflate {
        /// `start_scale`: the size they start at.
        start_scale: f32,
    },
    /// `WU`: the speed rises over the play.
    WindUp(TimeRampSettings),
    /// `WD`: the speed falls over the play.
    WindDown(TimeRampSettings),
    /// `AS`: the speed follows how early or late the objects are hit.
    AdaptiveSpeed(AdaptiveSpeedSettings),
    /// Any other acronym: kept with its raw settings, has no effect. A set with such a mod
    /// is not [`supported`](ModSet::is_supported).
    Other {
        /// The acronym as read.
        acronym: String,
        /// The settings as read.
        settings: Vec<(String, SettingValue)>,
    },
}

impl Mod {
    /// The built-in mod with default settings, or [`Mod::Other`] without settings.
    ///
    /// Acronyms are matched ignoring the letter case, as lazer's `CreateModFromAcronym` does;
    /// [`Mod::Other`] keeps the acronym as given.
    pub fn from_acronym(acronym: &str) -> Mod {
        match acronym.to_ascii_uppercase().as_str() {
            "NF" => Mod::NoFail,
            "EZ" => Mod::Easy {
                retries: EASY_RETRIES.0,
                lives_used: 0,
            },
            "HT" => Mod::HalfTime(RateAdjust {
                speed_change: SPEED_DOWN.0,
                adjust_pitch: false,
            }),
            "DC" => Mod::Daycore {
                speed_change: SPEED_DOWN.0,
            },
            "HR" => Mod::HardRock,
            "DT" => Mod::DoubleTime(RateAdjust {
                speed_change: SPEED_UP.0,
                adjust_pitch: false,
            }),
            "NC" => Mod::Nightcore {
                speed_change: SPEED_UP.0,
            },
            "HD" => Mod::Hidden {
                only_fade_approach_circles: false,
            },
            "TC" => Mod::Traceable,
            "CL" => Mod::Classic(ClassicSettings::default()),
            "DA" => Mod::DifficultyAdjust(DifficultyAdjustSettings::default()),
            "MR" => Mod::Mirror {
                reflection: MirrorType::default(),
            },
            "SD" => Mod::SuddenDeath {
                restart: false,
                fail_on_slider_tail: false,
            },
            "PF" => Mod::Perfect { restart: true },
            "AT" => Mod::Autoplay,
            "CN" => Mod::Cinema,
            "RX" => Mod::Relax,
            "AP" => Mod::Autopilot,
            "FL" => Mod::Flashlight(FlashlightSettings::default()),
            "BL" => Mod::Blinds,
            "ST" => Mod::StrictTracking,
            "AC" => Mod::AccuracyChallenge(AccuracyChallengeSettings::default()),
            "TP" => Mod::TargetPractice(TargetPracticeSettings::default()),
            "MU" => Mod::Muted(MutedSettings::default()),
            "BU" => Mod::Bubbles,
            "BM" => Mod::Bloom {
                max_size_combo_count: fun::BLOOM_COMBO.0,
                max_cursor_size: fun::BLOOM_SIZE.0,
            },
            "DP" => Mod::Depth {
                max_depth: fun::MAX_DEPTH.0,
                show_approach_circles: true,
            },
            "RD" => Mod::Random(RandomSettings::default()),
            "AL" => Mod::Alternate,
            "SG" => Mod::SingleTap,
            "SO" => Mod::SpunOut,
            "TD" => Mod::TouchDevice,
            "SV2" => Mod::ScoreV2,
            "AD" => Mod::ApproachDifferent(ApproachDifferentSettings::default()),
            "NS" => Mod::NoScope {
                hidden_combo_count: fun::HIDDEN_COMBO_COUNT.0,
            },
            "SY" => Mod::Synesthesia,
            "TR" => Mod::Transform,
            "WG" => Mod::Wiggle {
                strength: fun::WIGGLE_STRENGTH_INITIAL,
            },
            "MG" => Mod::Magnetised {
                attraction_strength: fun::PULL_STRENGTH.0,
            },
            "RP" => Mod::Repel {
                repulsion_strength: fun::PULL_STRENGTH.0,
            },
            "FR" => Mod::FreezeFrame,
            "BR" => Mod::BarrelRoll {
                spin_speed: fun::ROLL_SPEED.0,
                direction: 0,
            },
            "SI" => Mod::SpinIn,
            "GR" => Mod::Grow {
                start_scale: fun::GROW_SCALE.0,
            },
            "DF" => Mod::Deflate {
                start_scale: fun::DEFLATE_SCALE.0,
            },
            "WU" => Mod::WindUp(TimeRampSettings::new(RampKind::Up)),
            "WD" => Mod::WindDown(TimeRampSettings::new(RampKind::Down)),
            "AS" => Mod::AdaptiveSpeed(AdaptiveSpeedSettings::default()),
            _ => Mod::Other {
                acronym: acronym.to_owned(),
                settings: Vec::new(),
            },
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Online/API/APIMod.cs (ToMod)
    /// The mod of a lazer `APIMod`. Settings are looked up by their snake_case names; a value
    /// lazer cannot convert keeps the default. Settings are applied in order, so of duplicate
    /// keys the last convertible value wins (a JSON block has no duplicates: its reader keeps
    /// the last one).
    pub fn from_api(api: &ApiMod) -> Mod {
        let mut m = Mod::from_acronym(&api.acronym);
        if let Mod::Other { settings, .. } = &mut m {
            settings.clone_from(&api.settings);
            return m;
        }
        for (key, value) in &api.settings {
            m.set_setting(key, value);
        }
        m
    }

    /// Sets one setting the way lazer's bindable would: unknown keys and values lazer cannot
    /// convert are ignored, numbers are clamped and rounded to the setting's precision.
    /// Returns whether the value was accepted.
    ///
    /// Each setting is meant to be set once, as from a score block: a NaN Difficulty Adjust
    /// value is kept, but lazer would stop clamping later values of that setting (see
    /// `set_difficulty_bindable`).
    // Ported from osu-framework 2026.921.1: osu.Framework/Bindables/Bindable.cs (Parse)
    // Ported from osu-framework 2026.921.1: osu.Framework/Bindables/BindableBool.cs (Parse)
    pub fn set_setting(&mut self, key: &str, value: &SettingValue) -> bool {
        use setting::{
            set_bindable_double, set_bindable_int, set_difficulty_bindable, to_bool, to_enum,
            to_f64, to_i32, to_nullable_f32,
        };

        let speed = |range: (f64, f64, f64)| {
            to_f64(value).and_then(|v| set_bindable_double(v, range.1, range.2, SPEED_DECIMALS))
        };
        // `BindableBool` accepts "1" and "0"; Classic's last two settings are plain `Bindable<bool>`.
        let bindable_bool = || to_bool(value, true);
        let plain_bool = || to_bool(value, false);
        let difficulty = |range| to_nullable_f32(value).map(|v| set_difficulty_bindable(v, range));

        fn store<T>(slot: &mut T, new: Option<T>) -> bool {
            match new {
                Some(v) => {
                    *slot = v;
                    true
                }
                None => false,
            }
        }

        match (self, key) {
            (Mod::Easy { retries, .. }, "retries") => store(
                retries,
                to_i32(value).map(|v| set_bindable_int(v, EASY_RETRIES.1, EASY_RETRIES.2)),
            ),
            (Mod::HalfTime(r), "speed_change") => store(&mut r.speed_change, speed(SPEED_DOWN)),
            (Mod::DoubleTime(r), "speed_change") => store(&mut r.speed_change, speed(SPEED_UP)),
            (Mod::HalfTime(r) | Mod::DoubleTime(r), "adjust_pitch") => {
                store(&mut r.adjust_pitch, bindable_bool())
            }
            (Mod::Daycore { speed_change }, "speed_change") => {
                store(speed_change, speed(SPEED_DOWN))
            }
            (Mod::Nightcore { speed_change }, "speed_change") => {
                store(speed_change, speed(SPEED_UP))
            }
            (
                Mod::Hidden {
                    only_fade_approach_circles,
                },
                "only_fade_approach_circles",
            ) => store(only_fade_approach_circles, bindable_bool()),
            (Mod::Classic(c), "no_slider_head_accuracy") => {
                store(&mut c.no_slider_head_accuracy, bindable_bool())
            }
            (Mod::Classic(c), "classic_note_lock") => {
                store(&mut c.classic_note_lock, bindable_bool())
            }
            (Mod::Classic(c), "always_play_tail_sample") => {
                store(&mut c.always_play_tail_sample, bindable_bool())
            }
            (Mod::Classic(c), "fade_hit_circle_early") => {
                store(&mut c.fade_hit_circle_early, plain_bool())
            }
            (Mod::Classic(c), "classic_health") => store(&mut c.classic_health, plain_bool()),
            (Mod::DifficultyAdjust(d), "circle_size") => {
                store(&mut d.circle_size, difficulty(DA_RANGE))
            }
            (Mod::DifficultyAdjust(d), "approach_rate") => {
                store(&mut d.approach_rate, difficulty(DA_AR_RANGE))
            }
            (Mod::DifficultyAdjust(d), "drain_rate") => {
                store(&mut d.drain_rate, difficulty(DA_RANGE))
            }
            (Mod::DifficultyAdjust(d), "overall_difficulty") => {
                store(&mut d.overall_difficulty, difficulty(DA_RANGE))
            }
            (Mod::DifficultyAdjust(d), "extended_limits") => {
                store(&mut d.extended_limits, bindable_bool())
            }
            (Mod::Mirror { reflection }, "reflection") => store(
                reflection,
                to_enum(value, &MIRROR_TYPE_NAMES).map(MirrorType::from_raw),
            ),
            (Mod::SuddenDeath { restart, .. } | Mod::Perfect { restart }, "restart") => {
                store(restart, bindable_bool())
            }
            (
                Mod::SuddenDeath {
                    fail_on_slider_tail,
                    ..
                },
                "fail_on_slider_tail",
            ) => store(fail_on_slider_tail, bindable_bool()),
            (Mod::Flashlight(f), key) => f.set(key, value),
            (Mod::Random(r), key) => r.set(key, value),
            (Mod::TargetPractice(t), key) => t.set(key, value),
            (Mod::Muted(m), key) => m.set(key, value),
            (Mod::WindUp(r) | Mod::WindDown(r), key) => r.set(key, value),
            (Mod::AdaptiveSpeed(a), key) => a.set(key, value),
            (
                Mod::Bloom {
                    max_size_combo_count,
                    ..
                },
                "max_size_combo_count",
            ) => fun::set_bloom_combo(max_size_combo_count, value),
            (
                Mod::Bloom {
                    max_cursor_size, ..
                },
                "max_cursor_size",
            ) => fun::set_bloom_size(max_cursor_size, value),
            (Mod::Depth { max_depth, .. }, "max_depth") => fun::set_max_depth(max_depth, value),
            (
                Mod::Depth {
                    show_approach_circles,
                    ..
                },
                "show_approach_circles",
            ) => setting::to_bool(value, true)
                .map(|v| *show_approach_circles = v)
                .is_some(),
            (Mod::AccuracyChallenge(a), key) => a.set(key, value),
            (Mod::ApproachDifferent(a), key) => a.set(key, value),
            (Mod::NoScope { hidden_combo_count }, "hidden_combo_count") => {
                fun::set_hidden_combo_count(hidden_combo_count, value)
            }
            (Mod::Wiggle { strength }, "strength") => fun::set_wiggle_strength(strength, value),
            (Mod::BarrelRoll { spin_speed, .. }, "spin_speed") => {
                fun::set_roll_speed(spin_speed, value)
            }
            (Mod::BarrelRoll { direction, .. }, "direction") => {
                fun::set_roll_direction(direction, value)
            }
            (
                Mod::Magnetised {
                    attraction_strength: strength,
                },
                "attraction_strength",
            )
            | (
                Mod::Repel {
                    repulsion_strength: strength,
                },
                "repulsion_strength",
            ) => fun::set_pull_strength(strength, value),
            (Mod::Grow { start_scale }, "start_scale") => fun::set_start_scale(
                start_scale,
                value,
                fun::GROW_SCALE,
                fun::GROW_SCALE_DECIMALS,
            ),
            (Mod::Deflate { start_scale }, "start_scale") => fun::set_start_scale(
                start_scale,
                value,
                fun::DEFLATE_SCALE,
                fun::DEFLATE_SCALE_DECIMALS,
            ),
            _ => false,
        }
    }

    /// The settings that differ from their defaults, in lazer's order and with lazer's names
    /// (what lazer's `APIMod(Mod)` writes).
    pub fn settings(&self) -> Vec<(String, SettingValue)> {
        let mut out = Vec::new();
        let mut push = |name: &str, v: SettingValue| out.push((name.to_owned(), v));
        match self {
            Mod::Easy { retries, .. } => {
                if *retries != EASY_RETRIES.0 {
                    push("retries", SettingValue::Int(i64::from(*retries)));
                }
            }
            Mod::HalfTime(r) | Mod::DoubleTime(r) => {
                let default = if matches!(self, Mod::HalfTime(_)) {
                    SPEED_DOWN.0
                } else {
                    SPEED_UP.0
                };
                if !is_default_speed(r.speed_change, default) {
                    push("speed_change", SettingValue::Float(r.speed_change));
                }
                if r.adjust_pitch {
                    push("adjust_pitch", SettingValue::Bool(true));
                }
            }
            Mod::Daycore { speed_change } if !is_default_speed(*speed_change, SPEED_DOWN.0) => {
                push("speed_change", SettingValue::Float(*speed_change));
            }
            Mod::Nightcore { speed_change } if !is_default_speed(*speed_change, SPEED_UP.0) => {
                push("speed_change", SettingValue::Float(*speed_change));
            }
            Mod::Hidden {
                only_fade_approach_circles: true,
            } => {
                push("only_fade_approach_circles", SettingValue::Bool(true));
            }
            Mod::Classic(c) => {
                let fields = [
                    ("no_slider_head_accuracy", c.no_slider_head_accuracy),
                    ("classic_note_lock", c.classic_note_lock),
                    ("always_play_tail_sample", c.always_play_tail_sample),
                    ("fade_hit_circle_early", c.fade_hit_circle_early),
                    ("classic_health", c.classic_health),
                ];
                for (name, value) in fields {
                    if !value {
                        push(name, SettingValue::Bool(false));
                    }
                }
            }
            Mod::DifficultyAdjust(d) => {
                // Lazer's reflection order: the osu! class's settings, then the base class's.
                let fields = [
                    ("circle_size", d.circle_size),
                    ("approach_rate", d.approach_rate),
                    ("drain_rate", d.drain_rate),
                    ("overall_difficulty", d.overall_difficulty),
                ];
                for (name, value) in fields {
                    if let Some(v) = value {
                        push(name, SettingValue::Float(float_setting(v)));
                    }
                }
                if d.extended_limits {
                    push("extended_limits", SettingValue::Bool(true));
                }
            }
            Mod::Mirror { reflection } if *reflection != MirrorType::default() => {
                push("reflection", SettingValue::Int(i64::from(reflection.raw())));
            }
            Mod::SuddenDeath {
                restart,
                fail_on_slider_tail,
            } => {
                // Lazer's reflection order: the osu! class's settings, then the base class's.
                if *fail_on_slider_tail {
                    push("fail_on_slider_tail", SettingValue::Bool(true));
                }
                if *restart {
                    push("restart", SettingValue::Bool(true));
                }
            }
            Mod::Perfect { restart: false } => push("restart", SettingValue::Bool(false)),
            Mod::Flashlight(f) => f.push_settings(&mut push),
            Mod::Random(r) => r.push_settings(&mut push),
            Mod::TargetPractice(t) => t.push_settings(&mut push),
            Mod::Muted(m) => m.push_settings(&mut push),
            Mod::WindUp(r) | Mod::WindDown(r) => r.push_settings(&mut push),
            Mod::AdaptiveSpeed(a) => a.push_settings(&mut push),
            Mod::Bloom {
                max_size_combo_count,
                max_cursor_size,
            } => {
                if *max_size_combo_count != fun::BLOOM_COMBO.0 {
                    push(
                        "max_size_combo_count",
                        SettingValue::Int(i64::from(*max_size_combo_count)),
                    );
                }
                if *max_cursor_size != fun::BLOOM_SIZE.0 {
                    push(
                        "max_cursor_size",
                        SettingValue::Float(float_setting(*max_cursor_size)),
                    );
                }
            }
            Mod::Depth {
                max_depth,
                show_approach_circles,
            } => {
                if *max_depth != fun::MAX_DEPTH.0 {
                    push("max_depth", SettingValue::Float(float_setting(*max_depth)));
                }
                if !show_approach_circles {
                    push("show_approach_circles", SettingValue::Bool(false));
                }
            }
            Mod::AccuracyChallenge(a) => a.push_settings(&mut push),
            Mod::ApproachDifferent(a) => a.push_settings(&mut push),
            Mod::NoScope { hidden_combo_count }
                if *hidden_combo_count != fun::HIDDEN_COMBO_COUNT.0 =>
            {
                push(
                    "hidden_combo_count",
                    SettingValue::Int(i64::from(*hidden_combo_count)),
                );
            }
            Mod::Wiggle { strength } if fun::wiggle_strength_changed(*strength) => {
                push("strength", SettingValue::Float(*strength));
            }
            Mod::BarrelRoll {
                spin_speed,
                direction,
            } => {
                if fun::roll_speed_changed(*spin_speed) {
                    push("spin_speed", SettingValue::Float(*spin_speed));
                }
                if *direction != 0 {
                    push("direction", SettingValue::Int(i64::from(*direction)));
                }
            }
            Mod::Magnetised {
                attraction_strength,
            } if fun::pull_strength_changed(*attraction_strength) => {
                push(
                    "attraction_strength",
                    SettingValue::Float(float_setting(*attraction_strength)),
                );
            }
            Mod::Repel { repulsion_strength }
                if fun::pull_strength_changed(*repulsion_strength) =>
            {
                push(
                    "repulsion_strength",
                    SettingValue::Float(float_setting(*repulsion_strength)),
                );
            }
            Mod::Grow { start_scale }
                if fun::start_scale_changed(
                    *start_scale,
                    fun::GROW_SCALE,
                    fun::GROW_SCALE_DECIMALS,
                ) =>
            {
                push(
                    "start_scale",
                    SettingValue::Float(float_setting(*start_scale)),
                );
            }
            Mod::Deflate { start_scale }
                if fun::start_scale_changed(
                    *start_scale,
                    fun::DEFLATE_SCALE,
                    fun::DEFLATE_SCALE_DECIMALS,
                ) =>
            {
                push(
                    "start_scale",
                    SettingValue::Float(float_setting(*start_scale)),
                );
            }
            Mod::Other { settings, .. } => out.clone_from(settings),
            _ => {}
        }
        out
    }

    /// The lazer `APIMod` of this mod.
    pub fn to_api(&self) -> ApiMod {
        ApiMod {
            acronym: self.acronym().to_owned(),
            settings: self.settings(),
            extra: Vec::new(),
        }
    }

    /// Whether every setting has its default value (lazer's `UsesDefaultConfiguration`).
    pub fn uses_default_configuration(&self) -> bool {
        self.settings().is_empty()
    }

    /// Whether SLAM implements this mod.
    pub fn is_supported(&self) -> bool {
        // Stable's ScoreV2 scores and judges differently, which SLAM does not model.
        !matches!(self, Mod::Other { .. } | Mod::ScoreV2)
    }

    /// Whether this mod and `other` cannot be selected together: the same mod, or one lists
    /// the other as incompatible (`ModUtils.CheckCompatibleSet` for a pair).
    pub fn conflicts_with(&self, other: &Mod) -> bool {
        self.acronym().eq_ignore_ascii_case(other.acronym())
            || self.lists_incompatible(other)
            || other.lists_incompatible(self)
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Mods/*.cs, osu.Game/Rulesets/Mods/*.cs (IncompatibleMods)
    // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModFlashlight.cs, OsuModBlinds.cs, OsuModStrictTracking.cs, OsuModClassic.cs (IncompatibleMods)
    // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModAccuracyChallenge.cs, ModPerfect.cs, ModEasyWithExtraLives.cs, ModNoFail.cs (IncompatibleMods)
    /// Whether `other` is of a type in this mod's `IncompatibleMods`. Types lazer lists that
    /// have no variant here (Touch Device, Bloom, ...) are left out;
    /// [`Mod::Other`] lists nothing and is listed by nothing.
    fn lists_incompatible(&self, other: &Mod) -> bool {
        use Mod::*;
        let rate_adjust = |m: &Mod| {
            matches!(
                m,
                HalfTime(_) | Daycore { .. } | DoubleTime(_) | Nightcore { .. }
            )
        };
        match self {
            // `ModFailCondition`, Accuracy Challenge among them.
            // Cinema lists `ModNoFail` and `ModFailCondition`.
            NoFail => matches!(
                other,
                SuddenDeath { .. } | Perfect { .. } | AccuracyChallenge(_) | Cinema
            ),
            SuddenDeath { .. } => {
                matches!(other, NoFail | Perfect { .. } | TargetPractice(_) | Cinema)
            }
            Perfect { .. } => matches!(
                other,
                NoFail | SuddenDeath { .. } | AccuracyChallenge(_) | Cinema
            ),
            AccuracyChallenge(_) => {
                matches!(other, NoFail | Easy { .. } | Perfect { .. } | Cinema)
            }
            Easy { .. } => matches!(other, HardRock | DifficultyAdjust(_) | AccuracyChallenge(_)),
            HardRock => matches!(other, Easy { .. } | DifficultyAdjust(_) | Mirror { .. }),
            DifficultyAdjust(_) => matches!(other, Easy { .. } | HardRock | TargetPractice(_)),
            Mirror { .. } => matches!(other, HardRock),
            // `IRequiresApproachCircles` (Traceable) and `IHidesApproachCircles` (Hidden).
            // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModHidden.cs, OsuModApproachDifferent.cs (IncompatibleMods)
            // `IRequiresApproachCircles` is Traceable and Approach Different.
            Hidden { .. } => {
                matches!(
                    other,
                    Traceable | ApproachDifferent(_) | SpinIn | FreezeFrame
                )
            }
            // `IHidesApproachCircles` is Hidden, Spin In, Grow and Deflate.
            ApproachDifferent(_) => matches!(
                other,
                Hidden { .. } | SpinIn | Grow { .. } | Deflate { .. } | FreezeFrame
            ),
            // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModFreezeFrame.cs (IncompatibleMods)
            // It also lists Depth, whose own list holds it.
            FreezeFrame => matches!(other, ApproachDifferent(_) | Transform | Hidden { .. }),
            // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModSpinIn.cs, OsuModObjectScaleTween.cs (IncompatibleMods)
            // Both also list Depth, whose own list holds them.
            SpinIn => matches!(
                other,
                Traceable | ApproachDifferent(_) | Grow { .. } | Deflate { .. } | Hidden { .. }
            ),
            Grow { .. } | Deflate { .. } => matches!(
                other,
                Traceable | ApproachDifferent(_) | SpinIn | Grow { .. } | Deflate { .. }
            ),
            Traceable => matches!(
                other,
                Hidden { .. } | TargetPractice(_) | SpinIn | Grow { .. } | Deflate { .. }
            ),
            // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModTransform.cs, OsuModWiggle.cs (IncompatibleMods)
            // Both also list Depth, whose own list holds them.
            // Wiggle lists `OsuModAutoplay`, which Cinema is not.
            Transform => matches!(
                other,
                Wiggle { .. } | Magnetised { .. } | Repel { .. } | FreezeFrame
            ),
            Wiggle { .. } => matches!(
                other,
                Autoplay | Transform | Magnetised { .. } | Repel { .. }
            ),
            // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModMagnetised.cs, OsuModRepel.cs (IncompatibleMods)
            // Both list `ModAutoplay`, Cinema among them, and Depth, whose own list holds them.
            Magnetised { .. } => matches!(
                other,
                Autopilot
                    | Wiggle { .. }
                    | Transform
                    | Autoplay
                    | Cinema
                    | Relax
                    | Repel { .. }
                    | Bubbles
            ),
            Repel { .. } => matches!(
                other,
                Autopilot
                    | Wiggle { .. }
                    | Transform
                    | Autoplay
                    | Cinema
                    | Magnetised { .. }
                    | Bubbles
            ),
            // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModDepth.cs (IncompatibleMods)
            // `OsuModAutoplay` (not Cinema), Magnetised, Repel, Freeze Frame, and every
            // `ModWithVisibilityAdjustment`: Hidden, Traceable, Target Practice, Spin In, Grow,
            // Deflate, Transform, Wiggle and Depth itself.
            Depth { .. } => matches!(
                other,
                Autoplay
                    | Magnetised { .. }
                    | Repel { .. }
                    | FreezeFrame
                    | Hidden { .. }
                    | Traceable
                    | TargetPractice(_)
                    | SpinIn
                    | Grow { .. }
                    | Deflate { .. }
                    | Transform
                    | Wiggle { .. }
                    | Depth { .. }
            ),
            // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModBubbles.cs, OsuModBarrelRoll.cs (IncompatibleMods)
            Bubbles => matches!(other, BarrelRoll { .. } | Magnetised { .. } | Repel { .. }),
            BarrelRoll { .. } => matches!(other, Bubbles),
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModAutoplay.cs, OsuModRelax.cs, OsuModAutopilot.cs (IncompatibleMods)
            // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModAutoplay.cs, OsuModRelax.cs, InputBlockingMod.cs, OsuModAlternate.cs, OsuModSingleTap.cs (IncompatibleMods)
            // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModSpunOut.cs (IncompatibleMods)
            Autoplay => matches!(
                other,
                Relax
                    | Autopilot
                    | Alternate
                    | SingleTap
                    | SpunOut
                    | Wiggle { .. }
                    | Magnetised { .. }
                    | Repel { .. }
                    | Cinema
                    | TouchDevice
            ),
            // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModTouchDevice.cs, osu.Game.Rulesets.Osu/Mods/OsuModTouchDevice.cs (IncompatibleMods)
            // `ICreateReplayData` is Autoplay and Cinema; Bloom has no variant yet.
            TouchDevice => matches!(other, Autoplay | Cinema | Autopilot),
            // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModCinema.cs, osu.Game.Rulesets.Osu/Mods/OsuModCinema.cs (IncompatibleMods)
            // Cinema is an Autoplay: what lists `ModAutoplay` excludes it too.
            Cinema => matches!(
                other,
                Autoplay
                    | Relax
                    | NoFail
                    | SuddenDeath { .. }
                    | Perfect { .. }
                    | AccuracyChallenge(_)
                    | Autopilot
                    | SpunOut
                    | Alternate
                    | SingleTap
                    | TouchDevice
            ),
            Relax => matches!(
                other,
                Autoplay | Cinema | Autopilot | Magnetised { .. } | Alternate | SingleTap
            ),
            Random(_) => matches!(other, TargetPractice(_)),
            // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModTargetPractice.cs (IncompatibleMods)
            // `IRequiresApproachCircles` is Traceable; Depth's own list holds it.
            TargetPractice(_) => matches!(
                other,
                Traceable
                    | ApproachDifferent(_)
                    | Random(_)
                    | StrictTracking
                    | SuddenDeath { .. }
                    | DifficultyAdjust(_)
                    | SpunOut
            ),
            SpunOut => matches!(other, Autoplay | Cinema | Autopilot | TargetPractice(_)),
            Alternate => matches!(other, Autoplay | Cinema | Relax | SingleTap),
            SingleTap => matches!(other, Autoplay | Cinema | Relax | Alternate),
            Autopilot => matches!(
                other,
                Autoplay
                    | Cinema
                    | Relax
                    | SpunOut
                    | Magnetised { .. }
                    | Repel { .. }
                    | TouchDevice
            ),
            // `ModRateAdjust` lists itself.
            // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModRateAdjust.cs (IncompatibleMods)
            HalfTime(_) | Daycore { .. } | DoubleTime(_) | Nightcore { .. } => {
                rate_adjust(other) || matches!(other, WindUp(_) | WindDown(_) | AdaptiveSpeed(_))
            }
            // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModTimeRamp.cs, ModWindUp.cs, ModWindDown.cs (IncompatibleMods)
            WindUp(_) | WindDown(_) => {
                rate_adjust(other) || matches!(other, WindUp(_) | WindDown(_) | AdaptiveSpeed(_))
            }
            // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModAdaptiveSpeed.cs (IncompatibleMods)
            // `ModAutoplay` is Autoplay and Cinema.
            AdaptiveSpeed(_) => {
                rate_adjust(other) || matches!(other, WindUp(_) | WindDown(_) | Autoplay | Cinema)
            }
            Flashlight(_) => matches!(other, Blinds),
            Blinds => matches!(other, Flashlight(_)),
            StrictTracking => matches!(other, Classic(_) | TargetPractice(_)),
            Classic(_) => matches!(other, StrictTracking),
            // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModBloom.cs, OsuModNoScope.cs (IncompatibleMods)
            Bloom { .. } => matches!(other, Flashlight(_) | NoScope { .. } | TouchDevice),
            NoScope { .. } => matches!(other, Bloom { .. }),
            // Synesthesia and Muted list nothing.
            Synesthesia | Muted(_) | ScoreV2 | Other { .. } => false,
        }
    }
}

/// A `float` setting as the `double` that Newtonsoft's text of it (the shortest round-trip
/// form) reads back as, so a written block shows `8.3`, not `8.300000190734863`.
pub(super) fn float_setting(v: f32) -> f64 {
    if v.is_finite() {
        v.to_string().parse().unwrap_or(f64::from(v))
    } else {
        f64::from(v)
    }
}

impl GameplayMod for Mod {
    fn acronym(&self) -> &str {
        match self {
            Mod::NoFail => "NF",
            Mod::Easy { .. } => "EZ",
            Mod::HalfTime(_) => "HT",
            Mod::Daycore { .. } => "DC",
            Mod::HardRock => "HR",
            Mod::DoubleTime(_) => "DT",
            Mod::Nightcore { .. } => "NC",
            Mod::Hidden { .. } => "HD",
            Mod::Traceable => "TC",
            Mod::Classic(_) => "CL",
            Mod::DifficultyAdjust(_) => "DA",
            Mod::Mirror { .. } => "MR",
            Mod::SuddenDeath { .. } => "SD",
            Mod::Perfect { .. } => "PF",
            Mod::Autoplay => "AT",
            Mod::Cinema => "CN",
            Mod::Relax => "RX",
            Mod::Autopilot => "AP",
            Mod::Flashlight(_) => "FL",
            Mod::Blinds => "BL",
            Mod::StrictTracking => "ST",
            Mod::AccuracyChallenge(_) => "AC",
            Mod::TargetPractice(_) => "TP",
            Mod::Muted(_) => "MU",
            Mod::Bubbles => "BU",
            Mod::Bloom { .. } => "BM",
            Mod::Depth { .. } => "DP",
            Mod::Random(_) => "RD",
            Mod::Alternate => "AL",
            Mod::SingleTap => "SG",
            Mod::SpunOut => "SO",
            Mod::TouchDevice => "TD",
            Mod::ScoreV2 => "SV2",
            Mod::ApproachDifferent(_) => "AD",
            Mod::NoScope { .. } => "NS",
            Mod::Synesthesia => "SY",
            Mod::Transform => "TR",
            Mod::Wiggle { .. } => "WG",
            Mod::Magnetised { .. } => "MG",
            Mod::Repel { .. } => "RP",
            Mod::FreezeFrame => "FR",
            Mod::BarrelRoll { .. } => "BR",
            Mod::SpinIn => "SI",
            Mod::Grow { .. } => "GR",
            Mod::Deflate { .. } => "DF",
            Mod::WindUp(_) => "WU",
            Mod::WindDown(_) => "WD",
            Mod::AdaptiveSpeed(_) => "AS",
            Mod::Other { acronym, .. } => acronym,
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModHardRock.cs (ApplyToDifficulty)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModHardRock.cs (ApplyToDifficulty)
    // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModStrictTracking.cs (ApplyToBeatmap, StrictTrackingSlider)
    fn apply_after_conversion(&self, objects: &mut [OsuHitObject]) {
        if let Mod::StrictTracking = self {
            // Lazer swaps each slider for a copy that does not copy `GenerateTicks`, so the
            // copies make ticks even where the beat length turned them off.
            for object in objects {
                if let OsuHitObjectKind::Slider(slider) = &mut object.kind {
                    slider.generate_ticks = true;
                }
            }
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModEasy.cs (ApplyToDifficulty)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModEasy.cs (ApplyToDifficulty)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModDifficultyAdjust.cs (ApplySettings)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModDifficultyAdjust.cs (ApplySettings)
    fn apply_to_difficulty(&self, difficulty: &mut Difficulty) {
        match self {
            Mod::HardRock => {
                difficulty.drain_rate =
                    dotnet::min_f32(difficulty.drain_rate * HARD_ROCK_RATIO, 10.0);
                difficulty.overall_difficulty =
                    dotnet::min_f32(difficulty.overall_difficulty * HARD_ROCK_RATIO, 10.0);
                // CS uses a custom 1.3 ratio.
                difficulty.circle_size = dotnet::min_f32(difficulty.circle_size * 1.3, 10.0);
                difficulty.approach_rate =
                    dotnet::min_f32(difficulty.approach_rate * HARD_ROCK_RATIO, 10.0);
            }
            Mod::Easy { .. } => {
                difficulty.circle_size *= EASY_RATIO;
                difficulty.approach_rate *= EASY_RATIO;
                difficulty.drain_rate *= EASY_RATIO;
                difficulty.overall_difficulty *= EASY_RATIO;
            }
            Mod::DifficultyAdjust(d) => {
                if let Some(v) = d.drain_rate {
                    difficulty.drain_rate = v;
                }
                if let Some(v) = d.overall_difficulty {
                    difficulty.overall_difficulty = v;
                }
                if let Some(v) = d.circle_size {
                    difficulty.circle_size = v;
                }
                if let Some(v) = d.approach_rate {
                    difficulty.approach_rate = v;
                }
            }
            // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModTargetPractice.cs (ApplyToDifficulty)
            // A longer preempt.
            Mod::TargetPractice(_) => difficulty.approach_rate *= 0.5,
            _ => {}
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModHardRock.cs (ApplyToHitObject)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModMirror.cs (ApplyToHitObject)
    fn apply_to_hit_object(&self, object: &mut OsuHitObject) {
        match self {
            Mod::HardRock => object.reflect_vertically(),
            Mod::Mirror { reflection } => match reflection {
                MirrorType::Horizontal => object.reflect_horizontally(),
                MirrorType::Vertical => object.reflect_vertically(),
                MirrorType::Both => {
                    object.reflect_horizontally();
                    object.reflect_vertically();
                }
                MirrorType::Undefined(_) => {}
            },
            _ => {}
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModHidden.cs (ApplyToBeatmap)
    fn apply_to_beatmap(&mut self, beatmap: &mut Beatmap) {
        if let Mod::Random(random) = self {
            random.apply(beatmap);
        }
        if let Mod::TargetPractice(practice) = self {
            practice.apply(beatmap);
        }
        if let Mod::FreezeFrame = self {
            fun::freeze_frame(beatmap);
        }
        if let Mod::Hidden { .. } = self {
            for object in &mut beatmap.hit_objects {
                // Sliders keep their default fade-in to match stable; their nested objects do not.
                match &mut object.kind {
                    OsuHitObjectKind::Slider(slider) => {
                        for nested in &mut slider.nested {
                            hidden_fade_in(&mut nested.defaults);
                        }
                    }
                    _ => hidden_fade_in(&mut object.defaults),
                }
            }
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModRateAdjust.cs (ApplyToRate)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/RateAdjustModHelper.cs
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModNightcore.cs
    fn rate(&self) -> Option<RateChange> {
        match *self {
            Mod::HalfTime(r) | Mod::DoubleTime(r) => Some(RateChange {
                rate: r.speed_change,
                frequency: if r.adjust_pitch { r.speed_change } else { 1.0 },
            }),
            // The frequency is fixed at the default speed, the tempo makes up the rest.
            Mod::Daycore { speed_change } => Some(RateChange {
                rate: speed_change,
                frequency: SPEED_DOWN.0,
            }),
            Mod::Nightcore { speed_change } => Some(RateChange {
                rate: speed_change,
                frequency: SPEED_UP.0,
            }),
            // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModTimeRamp.cs, ModAdaptiveSpeed.cs (ApplyToRate)
            // The speed at the start: before the first object a ramp is at its initial rate,
            // and Adaptive Speed's `ApplyToRate` is its initial rate. The speed during the play
            // is the session's ([`TimeRamp`], [`crate::adaptive_speed`]).
            Mod::WindUp(r) | Mod::WindDown(r) => Some(r.change_at(r.initial_rate)),
            Mod::AdaptiveSpeed(a) => Some(a.change_at(a.initial_rate)),
            _ => None,
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModNoFail.cs (PerformFail)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModEasyWithExtraLives.cs (PerformFail)
    fn perform_fail(&mut self, health: &mut f64) -> bool {
        match self {
            // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModCinema.cs (PerformFail)
            Mod::NoFail | Mod::Cinema => false,
            Mod::Easy {
                retries,
                lives_used,
            } => {
                // Lazer counts a copy of `retries` down to 0; `retries` is never negative.
                if *lives_used >= *retries {
                    return true;
                }

                *health = 1.0;
                *lives_used += 1;
                false
            }
            _ => true,
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModSuddenDeath.cs (FailCondition)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModSuddenDeath.cs (FailCondition)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModPerfect.cs (FailCondition)
    fn fail_condition(&self, judgement: &Judgement, target: Target) -> bool {
        let result = judgement.result;
        match *self {
            Mod::SuddenDeath {
                fail_on_slider_tail,
                ..
            } => {
                if result.affects_combo() && !result.is_hit() {
                    return true;
                }
                fail_on_slider_tail && target == Target::SliderTail && !result.is_hit()
            }
            // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModTargetPractice.cs (ApplyToHealthProcessor)
            Mod::TargetPractice(_) => result.affects_combo() && !result.is_hit(),
            Mod::Perfect { .. } => {
                let relevant = |r: HitResult| r.affects_accuracy() || r.affects_combo();
                let max = judgement.max_result;
                (relevant(max.min_result()) || relevant(max) || relevant(result)) && result != max
            }
            _ => false,
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModFailCondition.cs (RestartOnFail)
    fn restart_on_fail(&self) -> bool {
        match *self {
            Mod::SuddenDeath { restart, .. } | Mod::Perfect { restart } => restart,
            Mod::AccuracyChallenge(a) => a.restart,
            _ => false,
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModHidden.cs (AdjustRank)
    // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModFlashlight.cs (AdjustRank)
    fn adjust_rank(&self, rank: ScoreRank, _accuracy: f64) -> ScoreRank {
        match (self, rank) {
            (Mod::Hidden { .. } | Mod::Flashlight(_), ScoreRank::X) => ScoreRank::XH,
            (Mod::Hidden { .. } | Mod::Flashlight(_), ScoreRank::S) => ScoreRank::SH,
            _ => rank,
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Scoring/OsuScoreMultiplierCalculatorV1.cs
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Scoring/OsuScoreMultiplierCalculatorV2.cs
    fn score_multiplier(&self, context: &MultiplierContext<'_>) -> f64 {
        use multiplier::*;
        match context.version {
            MultiplierVersion::V1 => match self {
                Mod::Easy { .. } | Mod::NoFail => 0.5,
                Mod::HalfTime(RateAdjust { speed_change, .. })
                | Mod::DoubleTime(RateAdjust { speed_change, .. })
                | Mod::Daycore { speed_change }
                | Mod::Nightcore { speed_change } => rate_adjust_v1(*speed_change),
                // Hard Rock has no settings, so it always uses the default configuration.
                Mod::HardRock => 1.06,
                Mod::Hidden { .. } if self.uses_default_configuration() => 1.06,
                Mod::Classic(_) => 0.96,
                Mod::DifficultyAdjust(_) => 0.5,
                Mod::Relax | Mod::Autopilot => 0.1,
                Mod::Flashlight(_) if self.uses_default_configuration() => 1.12,
                Mod::Blinds => 1.12,
                Mod::TargetPractice(_) => 0.1,
                Mod::SpunOut => 0.9,
                Mod::Synesthesia => 0.8,
                Mod::Magnetised { .. } => 0.5,
                // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Scoring/OsuScoreMultiplierCalculatorV1.cs (Fun)
                Mod::WindUp(_) | Mod::WindDown(_) | Mod::AdaptiveSpeed(_) => 0.5,
                _ => 1.0,
            },
            MultiplierVersion::V2 => match self {
                Mod::Easy { retries, .. } => easy_v2(*retries, EASY_RETRIES.0),
                Mod::NoFail => 0.5,
                Mod::HalfTime(RateAdjust { speed_change, .. }) | Mod::Daycore { speed_change } => {
                    half_time_v2(*speed_change)
                }
                Mod::HardRock => 1.09,
                Mod::DoubleTime(RateAdjust { speed_change, .. })
                | Mod::Nightcore { speed_change } => double_time_v2(*speed_change),
                // The combinations with Hidden or Traceable are in `ModSet::score_multiplier`.
                Mod::Hidden {
                    only_fade_approach_circles,
                } => hidden_v2(*only_fade_approach_circles, false),
                Mod::Traceable => 1.02,
                Mod::Flashlight(f) => f.multiplier_v2(),
                Mod::Blinds => BLINDS_V2,
                Mod::DifficultyAdjust(d) => {
                    difficulty_adjust_v2(d, context.difficulty_without_mods)
                }
                Mod::Classic(c) => {
                    if c.classic_note_lock {
                        0.985
                    } else {
                        0.96
                    }
                }
                Mod::Relax | Mod::Autopilot => 0.1,
                Mod::Random(_) => 0.7,
                Mod::TargetPractice(_) => 0.01,
                Mod::SpunOut => 0.95,
                Mod::ApproachDifferent(_) => 0.7,
                Mod::Synesthesia => 0.99,
                // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Scoring/OsuScoreMultiplierCalculatorV2.cs (Magnetised)
                Mod::Magnetised {
                    attraction_strength,
                } => 0.7 - f64::from(*attraction_strength) * 0.6,
                Mod::Deflate { start_scale } => fun::deflate_multiplier(*start_scale),
                // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Scoring/OsuScoreMultiplierCalculatorV2.cs (Fun, timeRampMultiplier)
                Mod::WindUp(r) | Mod::WindDown(r) => time_ramp_v2(r.initial_rate, r.final_rate),
                Mod::AdaptiveSpeed(_) => 0.1,
                _ => 1.0,
            },
        }
    }
}

// Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Scoring/OsuScoreMultiplierCalculatorV2.cs
/// `blinds_multiplier` of the V2 table: Blinds alone and with Hidden or Traceable.
const BLINDS_V2: f64 = 1.24;

#[cfg(test)]
mod tests;
