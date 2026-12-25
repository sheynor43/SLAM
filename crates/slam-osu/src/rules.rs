//! The osu!standard object rules: hit circles and slider heads judged by position and time,
//! under a hit policy (note lock); slider ticks, repeats and tails judged by tracking; spinners
//! judged by the rotation of the cursor around them.
//!
//! Lazer judges objects through drawables. Here every top-level object keeps the little state
//! lazer's drawables and lifetime entries hold: its lifetime, whether it is judged, and the
//! data the hit area and the hit policies read. Sliders keep theirs in [`slider`], spinners in
//! [`spinner`].

mod input_block;
mod slider;
mod spinner;

use slam_formats::osu::Vec2;

use crate::beatmap::Beatmap;
use crate::hit_windows::{HitWindows, MISS_WINDOW};
use crate::judgement::{HitResult, Judgement, JudgementLog, ObjectRef};
use crate::mods::{Mod, ModSet};
use crate::objects::{OBJECT_RADIUS, OsuHitObjectKind};
use crate::profile::RulesProfile;
use crate::replay::{ActionEvent, Actions, Rules, StepInput};

pub use input_block::BlockKind;
use input_block::InputBlock;
use slider::SliderState;
use spinner::SpinnerState;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableHitCircle.cs (UpdateHitStateTransforms)
// Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Transforms/Transformable.cs (LatestTransformEndTime)
/// How long a hit circle stays alive after a hit: its alpha fades out 800 ms after the judgement,
/// and the lifetime ends 1 ms after the last transform. With lazer's hit animations setting off
/// a 60 ms fade-out replaces the delayed one there; here the setting changes only the picture
/// (ADR-0279), so that a play is judged the same with it on and off.
const HIT_LIFETIME: f64 = 800.0 + 1.0;
/// How long a circle stays alive after a miss: the 100 ms miss fade-out replaces the delayed one.
const MISS_LIFETIME: f64 = 100.0 + 1.0;

/// How long a hit circle or slider head stays alive after a judgement with `result`.
fn circle_lifetime(result: HitResult) -> f64 {
    if result.is_hit() {
        HIT_LIFETIME
    } else {
        MISS_LIFETIME
    }
}

/// Lazer's `ClickAction`: what a press on an object does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickAction {
    /// Nothing happens.
    Ignore,
    /// The object shakes and is not judged.
    Shake,
    /// The object is judged.
    Hit,
}

/// The most shakes one update of [`OsuRules`] records; more are dropped (counted in
/// [`OsuRules::dropped_shakes`]). One per press, so only a step with this many blocked presses
/// reaches it.
pub const MAX_SHAKES_PER_UPDATE: usize = 16;

/// A press that shook an object instead of judging it ([`ClickAction::Shake`]): lazer's
/// `DrawableOsuHitObject.Shake`. A slider shakes through its head, which shakes the whole
/// slider.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shake {
    /// Object index in the beatmap: a hit circle or a slider.
    pub index: u32,
    /// The time of the press.
    pub time: f64,
}

/// Which presses may judge an object while other objects are still pending (note lock).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HitPolicy {
    /// Lazer's default (`StartTimeOrderedHitPolicy`): an object cannot be hit before the start
    /// time of an earlier, unjudged circle or slider head; hitting one misses every earlier
    /// unjudged one.
    StartTimeOrdered,
    /// Classic's note lock (`LegacyHitPolicy`): an object cannot be hit while an earlier object
    /// that ends before it is unjudged, nor further than `hittable_range` from its start time.
    Legacy {
        /// The farthest a hit may be from the object's start time, exclusive.
        hittable_range: f64,
    },
    /// The stable profile (ADR-0150): stable's note lock (McOsu's `osu_notelock_type` 2), and
    /// with it stable's timing of circles and slider heads: whole-millisecond offsets,
    /// `trunc(time) - trunc(start_time)`, as stable's `long` times.
    ///
    /// The windows are lazer's ([`HitWindows::new`]), which the stable replay corpus confirms:
    /// a whole offset equal to a truncated window falls outside it, and the windows are mapped
    /// in `f64`. McOsu differs on both (`|delta| <= (long)window`, mapped in `f32`), and with
    /// its windows the corpus gets more 300s than stable recorded.
    ///
    /// An object is blocked while an earlier object is not finished (a slider until it is
    /// judged as a whole), except after a spinner, or a slider whose head is judged, when the
    /// object after it starts within its end plus [`STABLE_NOTE_LOCK_TOLERANCE`]. A blocked
    /// circle shakes, a blocked slider ignores the press, and the press goes on to later
    /// objects; so does a press too early for an object (beyond its miss window).
    ///
    /// Sliders follow stable's rules too: their parts are judged by holding them in whole
    /// milliseconds, their result is the fraction of parts hit, and the parts carry the combo
    /// (see `rules::slider`). Spinners count half spins of a smoothed rotation, score a tick
    /// per whole spin and a bonus past the required spins, and are judged by the fraction of
    /// the required half spins (see `rules::spinner`).
    Stable,
}

// Ported from McOsu db2add20: src/App/Osu/OsuBeatmap.cpp (osu_notelock_stable_tolerance2b)
/// How far past the end of a spinner, or a slider with its head judged, the next object may
/// start and still not be blocked by it, in milliseconds.
pub const STABLE_NOTE_LOCK_TOLERANCE: f64 = 3.0;

impl HitPolicy {
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModClassic.cs (ApplyToDrawableRuleset)
    /// The policy a set of mods selects: Classic's note lock if enabled, otherwise the default.
    pub fn for_mods(mods: &ModSet) -> HitPolicy {
        if !RulesOptions::classic(mods).is_some_and(|c| c.classic_note_lock) {
            return HitPolicy::StartTimeOrdered;
        }
        let autopilot = mods.get("AP").is_some();
        HitPolicy::Legacy {
            hittable_range: MISS_WINDOW - if autopilot { 200.0 } else { 0.0 },
        }
    }
}

/// The settings of the rules that mods change.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RulesOptions {
    /// The hit policy.
    pub policy: HitPolicy,
    /// Lazer's `Slider.ClassicSliderBehaviour` (Classic's `NoSliderHeadAccuracy`): heads give
    /// a large tick, tails a small tick, and the slider itself a result in proportion to the
    /// nested objects hit.
    pub classic_slider_behaviour: bool,
    /// Classic's note lock on slider heads: a head that has been hit keeps taking presses away
    /// from objects under it until its slider is judged.
    pub block_input_under_slider_heads: bool,
    /// The gameplay rate (lazer's `GetTrueGameplayRate`, see [`ModSet::true_gameplay_rate`]):
    /// spinner rotation is scaled by it.
    pub rate: f64,
    /// Strict Tracking: a slider that loses tracking after its start misses its tail, and a
    /// missed tail breaks the combo (a large tick miss).
    pub strict_tracking: bool,
    /// Alternate or Single Tap: which presses of the buttons reach the objects.
    pub input_block: Option<BlockKind>,
    /// Target Practice, Grow, Deflate or Spin In: the drawables of circles and sliders scale
    /// or spin over the preempt, and so does the area that takes their presses.
    pub object_tween: Option<crate::object_tween::ObjectTween>,
    /// Spun Out: spinners turn by themselves and take no input.
    pub spun_out: bool,
}

impl RulesOptions {
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModClassic.cs (ApplyToHitObject, ApplyToDrawableHitObject)
    /// The options a set of mods selects.
    pub fn for_mods(mods: &ModSet) -> RulesOptions {
        let classic = RulesOptions::classic(mods);
        RulesOptions {
            policy: HitPolicy::for_mods(mods),
            classic_slider_behaviour: classic.is_some_and(|c| c.no_slider_head_accuracy),
            block_input_under_slider_heads: classic.is_some_and(|c| c.classic_note_lock),
            rate: mods.true_gameplay_rate(),
            strict_tracking: mods.mods().iter().any(|m| matches!(m, Mod::StrictTracking)),
            input_block: mods.mods().iter().find_map(|m| match m {
                Mod::Alternate => Some(BlockKind::Alternate),
                Mod::SingleTap => Some(BlockKind::SingleTap),
                _ => None,
            }),
            object_tween: crate::object_tween::ObjectTween::for_mods(mods),
            spun_out: mods.mods().iter().any(|m| matches!(m, Mod::SpunOut)),
        }
    }

    /// The options of a play in `profile` with `mods`. The lazer profile follows the mods
    /// ([`RulesOptions::for_mods`]). The stable profile has stable's note lock, timing and
    /// sliders ([`HitPolicy::Stable`]); `classic_slider_behaviour` still follows the mods for
    /// health and scoring, which take it from them until stable's own land.
    pub fn for_profile(profile: RulesProfile, mods: &ModSet) -> RulesOptions {
        let options = RulesOptions::for_mods(mods);
        match profile {
            RulesProfile::Lazer => options,
            RulesProfile::Stable => RulesOptions {
                policy: HitPolicy::Stable,
                // Stable's note lock blocks objects under a slider by itself.
                block_input_under_slider_heads: false,
                // Stable's sliders have no lazer tail to miss (the mod panel offers Strict
                // Tracking in the lazer profile only).
                strict_tracking: false,
                // Stable turns its own spinners under Spun Out, which is not modelled (the
                // mod panel offers it in the lazer profile only).
                spun_out: false,
                ..options
            },
        }
    }

    /// Options with `policy`, lazer's default slider behaviour and no rate change.
    pub fn with_policy(policy: HitPolicy) -> RulesOptions {
        RulesOptions {
            policy,
            classic_slider_behaviour: false,
            block_input_under_slider_heads: false,
            rate: 1.0,
            strict_tracking: false,
            input_block: None,
            object_tween: None,
            spun_out: false,
        }
    }

    fn classic(mods: &ModSet) -> Option<&crate::mods::ClassicSettings> {
        mods.mods().iter().find_map(|m| match m {
            Mod::Classic(c) => Some(c),
            _ => None,
        })
    }
}

/// Whether a press at `position` lands on a hit circle drawn at `centre` with `scale`.
///
/// Lazer's `HitReceptor` is a 128×128 box with a corner radius of 64 inside the circle's scale
/// container, so the test is a distance check in its unscaled local space. The playfield to
/// screen space round trip is not reproduced (ADR-0028).
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableHitCircle.cs (HitReceptor)
// Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Containers/CompositeDrawable.cs (Contains, effectiveCornerRadius)
fn hit_area_contains(centre: Vec2, scale: f32, position: Vec2) -> bool {
    const CORNER_EXPONENT: f32 = 2.0;
    let corner_radius = OBJECT_RADIUS * 0.8 * CORNER_EXPONENT / 2.0 + 0.2 * OBJECT_RADIUS;

    // The box shrunk by the corner radius is the single point at its centre.
    let local = (position - centre) / scale;
    // `MathF.Pow(d, 2)` is the correctly rounded square, so a product, not the platform's powf.
    let (dx, dy) = (local.x.abs(), local.y.abs());
    let distance = dx * dx + dy * dy;
    f64::from(distance) <= f64::from(corner_radius) * f64::from(corner_radius)
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModRelax.cs (RELAX_LENIENCY)
/// How early before an object Relax starts looking at it, in milliseconds.
pub const RELAX_LENIENCY: f64 = 12.0;

/// What Relax wants at an update: see [`OsuRules::relax_wants`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RelaxWants {
    /// Release and press again: a circle or slider head can be hit.
    pub hit: bool,
    /// Keep a button down: a slider is followed or a spinner spun.
    pub hold: bool,
}

/// The type of a top-level object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Circle,
    /// A slider, with its index into `OsuRules::sliders`.
    Slider(usize),
    /// A spinner, with its index into `OsuRules::spinners`.
    Spinner(usize),
}

/// The state of one top-level object.
#[derive(Debug, Clone, PartialEq)]
struct ObjectState {
    start_time: f64,
    end_time: f64,
    /// Lifetime start: the start time minus the preempt.
    lifetime_start: f64,
    /// Stacked position: where the object is drawn.
    position: Vec2,
    scale: f32,
    stack_height: i32,
    kind: Kind,
    /// Whether the object itself is judged; a slider or spinner is judged after all its nested
    /// objects.
    judged: bool,
    /// Lazer's `HitStateUpdateTime` once judged: the judgement time, clamped to the end of the
    /// object's windows.
    hit_state_time: f64,
    /// The object's own result once judged.
    result: Option<HitResult>,
    /// Lifetime end. Lazer's lifetime entry starts with the end of the miss window, so an
    /// object skipped over never comes alive; once alive and idle, its drawable keeps it alive
    /// indefinitely; a judgement sets the end of the judged transforms.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/UI/OsuPlayfield.cs (OsuHitObjectLifetimeEntry)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Objects/Drawables/DrawableHitObject.cs (UpdateState)
    lifetime_end: f64,
    /// The press nearest to the centre while the circle or slider head could be hit.
    closest_press: Option<Vec2>,
    /// The tween of this circle's or slider's drawable, which moves its hit area with it.
    tween: Option<crate::object_tween::ObjectTween>,
}

impl ObjectState {
    /// Whether `position` is in the area that takes this circle's or slider head's presses,
    /// as the drawable stood after the update to `time`: lazer tests presses against the hit
    /// receptor's quad from the last frame's transforms, which a mod's tween of the drawable
    /// (the slider's about its head) scales and turns.
    fn hit_area_contains(&self, time: f64, position: Vec2) -> bool {
        use crate::object_tween::TweenTarget;
        let Some(tween) = self.tween else {
            return hit_area_contains(self.position, self.scale, position);
        };
        let appear = self.lifetime_start;
        let preempt = self.start_time - appear;
        let transform = match self.kind {
            Kind::Slider(_) => tween.head_transform(appear, preempt, time),
            _ => tween.transform(TweenTarget::Circle, appear, preempt, time),
        };
        let offset = position - self.position;
        match transform.to_local([offset.x, offset.y]) {
            Some([x, y]) => hit_area_contains(Vec2::ZERO, self.scale, Vec2::new(x, y)),
            None => false,
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableHitCircle.cs (HitReceptor.OnPressed, ClosestPressPosition)
    fn take_press(&mut self, press: Vec2) {
        let distance = |p: Vec2| {
            let (dx, dy) = (p.x - self.position.x, p.y - self.position.y);
            dx * dx + dy * dy
        };
        if self
            .closest_press
            .is_none_or(|old| distance(press) < distance(old))
        {
            self.closest_press = Some(press);
        }
    }

    /// Whether the object is alive at `time`, as osu-framework's lifetime manager decides.
    fn is_alive(&self, time: f64) -> bool {
        self.lifetime_start <= time && time < self.lifetime_end
    }
}

/// A slider alive at the last update of [`OsuRules`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiveSlider {
    /// Object index in the beatmap.
    pub index: u32,
    /// Whether the slider is tracked, as lazer's `DrawableSlider.Update` sees
    /// `SliderInputManager.Tracking`: as of the previous update, changed only by presses since
    /// (a parent updates before its children).
    pub tracking: bool,
    /// The time of the update where [`tracking`](Self::tracking) last turned on while the
    /// slider was unjudged: the follow circle plays its press animation then (from the start
    /// time at the earliest). Kept after tracking turns off.
    pub press_time: Option<f64>,
    /// The head's judgement, once judged.
    pub head: Option<CircleJudgement>,
    /// The tail's judgement, once judged.
    pub tail: Option<CircleJudgement>,
    /// The slider's own judgement, once judged (after its tail, at its end time or later).
    pub judgement: Option<CircleJudgement>,
}

/// A hit circle alive at the last update of [`OsuRules`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiveCircle {
    /// Object index in the beatmap.
    pub index: u32,
    /// The circle's judgement, once judged.
    pub judgement: Option<CircleJudgement>,
}

/// How a hit circle (or a slider, or one of its nested objects) was judged, as its drawable
/// sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CircleJudgement {
    /// Lazer's `HitStateUpdateTime`: when the judged transforms start. The judgement time,
    /// clamped to the end of the miss window.
    pub time: f64,
    /// The result.
    pub result: HitResult,
}

/// A spinner alive at the last update of [`OsuRules`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiveSpinner {
    /// Object index in the beatmap.
    pub index: u32,
    /// Lazer's `SpinnerRotationTracker.IsSpinning`: whether the spinner is being spun fast
    /// enough to play its spinning sample. False once its end time has passed.
    pub is_spinning: bool,
    /// Lazer's `SpinnerRotationTracker.Tracking`: a button is held in the spinner's time.
    pub tracking: bool,
    /// Lazer's `progressUnclamped`: the fraction of the required spins done, past 1 once spun
    /// beyond them. The spinning sample's frequency follows it.
    pub progress_unclamped: f32,
    /// Whole spins completed after the spinner's last tick was judged, each of which plays
    /// `spinnerbonus-max`; 0 for a spinner without ticks.
    pub bonus_max_spins: u32,
    /// Lazer's `Progress`: [`progress_unclamped`](Self::progress_unclamped) clamped to 0..=1.
    pub progress: f32,
    /// The drawn rotation in degrees, clockwise: lazer's `SpinnerRotationTracker.Rotation`,
    /// which follows the spun rotation with damping.
    pub rotation: f32,
    /// The tracker's `currentRotation`: the rotation spun, signed, which the drawn rotation
    /// follows.
    pub spun_rotation: f32,
    /// Lazer's `Result.TotalRotation`: the scoring rotation in degrees, which the spins per
    /// minute are counted from.
    pub total_rotation: f32,
    /// Lazer's `CompletedFullSpins`: the whole spins turned into ticks so far; always 0 for a
    /// spinner without ticks. The bonus counter animates each time it grows.
    pub completed_full_spins: i32,
    /// When [`completed_full_spins`](Self::completed_full_spins) last changed.
    pub full_spins_changed: Option<f64>,
    /// Lazer's `CurrentBonusScore`: the score of the bonus ticks hit so far.
    pub bonus_score: f64,
    /// Lazer's `MaximumBonusScore`: the score of all bonus ticks.
    pub maximum_bonus_score: f64,
    /// Lazer's `Result.TimeCompleted`: when the required spins were done, if they were.
    pub time_completed: Option<f64>,
    /// When the last bonus tick judged as a hit was judged.
    pub last_bonus_hit: Option<f64>,
    /// The spinner's own judgement, once judged (at its end time or later).
    pub judgement: Option<CircleJudgement>,
}

/// The osu!standard rules of a play.
///
/// Within an update, presses are handled first against the objects alive at the previous
/// update, as lazer handles input before its playfield updates object lifetimes; then objects
/// alive at the new time are updated (missed once their window has passed, sliders tracked),
/// latest first, as lazer's playfield draws earlier objects on top and updates its children back
/// to front.
#[derive(Debug, Clone, PartialEq)]
pub struct OsuRules {
    objects: Vec<ObjectState>,
    sliders: Vec<SliderState>,
    spinners: Vec<SpinnerState>,
    hit_windows: HitWindows,
    options: RulesOptions,
    /// Time of the last update.
    time: f64,
    /// Actions held after the last update.
    held: Actions,
    /// The last action pressed (stable's `isLastKeyDownKey1`).
    last_pressed: Option<Actions>,
    /// The cursor position after the last update; none before the first.
    position: Option<Vec2>,
    /// Time of the last input frame (`StepInput::frame`); none before the first.
    last_frame_time: Option<f64>,
    /// Objects before this index are dead for good: judged and expired, or never judged.
    head: usize,
    /// Objects not judged yet.
    remaining: usize,
    /// Objects stepped over before they came alive, never to be judged.
    skipped: usize,
    /// The shakes of the last update, the first `shake_count` of them.
    shakes: [Shake; MAX_SHAKES_PER_UPDATE],
    shake_count: usize,
    /// Shakes dropped over the play for exceeding [`MAX_SHAKES_PER_UPDATE`].
    dropped_shakes: usize,
    /// Alternate's or Single Tap's state.
    input_block: Option<InputBlock>,
}

impl OsuRules {
    /// Rules for a beatmap played with `mods` (the beatmap must already have them applied).
    /// Panics like [`OsuRules::with_options`].
    pub fn new(beatmap: &Beatmap, mods: &ModSet) -> OsuRules {
        OsuRules::with_options(beatmap, RulesOptions::for_mods(mods))
    }

    /// Rules for a beatmap played with `mods` in `profile` ([`RulesOptions::for_profile`]).
    /// Panics like [`OsuRules::with_options`].
    pub fn for_profile(beatmap: &Beatmap, mods: &ModSet, profile: RulesProfile) -> OsuRules {
        OsuRules::with_options(beatmap, RulesOptions::for_profile(profile, mods))
    }

    /// Rules with an explicit hit policy and lazer's default slider behaviour.
    pub fn with_policy(beatmap: &Beatmap, policy: HitPolicy) -> OsuRules {
        OsuRules::with_options(beatmap, RulesOptions::with_policy(policy))
    }

    /// Rules with explicit options.
    ///
    /// # Panics
    ///
    /// If a slider has no nested head or tail: the beatmap's objects must have their defaults
    /// applied ([`crate::objects::OsuHitObject::apply_defaults`]), as [`Beatmap::from_file`]
    /// does.
    pub fn with_options(beatmap: &Beatmap, options: RulesOptions) -> OsuRules {
        let mut sliders = Vec::new();
        let mut spinners = Vec::new();
        let objects: Vec<ObjectState> = beatmap
            .hit_objects
            .iter()
            .map(|o| {
                let kind = match &o.kind {
                    OsuHitObjectKind::Circle => Kind::Circle,
                    OsuHitObjectKind::Slider(s) => {
                        sliders.push(SliderState::new(
                            o,
                            s,
                            options.classic_slider_behaviour,
                            options.policy == HitPolicy::Stable,
                            options.strict_tracking,
                        ));
                        Kind::Slider(sliders.len() - 1)
                    }
                    OsuHitObjectKind::Spinner(s) => {
                        spinners.push(SpinnerState::new(
                            o,
                            s,
                            options.rate,
                            options.policy == HitPolicy::Stable,
                            options.spun_out,
                        ));
                        Kind::Spinner(spinners.len() - 1)
                    }
                };
                // Sliders and spinners have empty hit windows: their miss window is zero.
                let miss_window = if kind == Kind::Circle {
                    MISS_WINDOW
                } else {
                    0.0
                };
                ObjectState {
                    start_time: o.start_time,
                    end_time: o.end_time(),
                    lifetime_start: o.start_time - o.defaults.time_preempt,
                    position: o.stacked_position(),
                    scale: o.defaults.scale,
                    stack_height: o.stack_height,
                    kind,
                    judged: false,
                    hit_state_time: f64::NAN,
                    result: None,
                    lifetime_end: o.end_time() + miss_window,
                    closest_press: None,
                    // Lazer spares the first object when `IncreaseFirstObjectVisibility` is
                    // on, its default, which SLAM keeps.
                    // Target Practice has only circles; the others tween sliders too.
                    tween: options
                        .object_tween
                        .filter(|t| {
                            kind == Kind::Circle
                                || matches!(kind, Kind::Slider(_))
                                    && *t != crate::object_tween::ObjectTween::TargetPractice
                        })
                        .filter(|_| !std::ptr::eq(o, &beatmap.hit_objects[0])),
                }
            })
            .collect();
        // Every object has the same preempt, so lifetimes start in start time order, which
        // `live_range` relies on. Mods that change the preempt per object (Freeze Frame) are not
        // supported.
        debug_assert!(
            objects
                .windows(2)
                .all(|w| w[0].lifetime_start <= w[1].lifetime_start)
        );
        OsuRules {
            remaining: objects.len(),
            objects,
            sliders,
            spinners,
            hit_windows: HitWindows::new(beatmap.difficulty.overall_difficulty),
            options,
            time: f64::NEG_INFINITY,
            held: Actions::NONE,
            last_pressed: None,
            position: None,
            last_frame_time: None,
            head: 0,
            skipped: 0,
            shakes: [Shake {
                index: 0,
                time: 0.0,
            }; MAX_SHAKES_PER_UPDATE],
            shake_count: 0,
            dropped_shakes: 0,
            input_block: options
                .input_block
                .map(|kind| InputBlock::new(kind, beatmap)),
        }
    }

    /// The hit policy in use.
    pub fn policy(&self) -> HitPolicy {
        self.options.policy
    }

    /// The options in use.
    pub fn options(&self) -> RulesOptions {
        self.options
    }

    /// The number of objects the play stepped over before they came alive (a replay starting
    /// after them). Lazer never judges these and never completes the play; here they count as
    /// done, without a judgement, so that the simulation ends.
    pub fn skipped_objects(&self) -> usize {
        self.skipped
    }

    /// Has rules that have not been updated yet begin at `time`: the objects that started before
    /// it never come alive and count as skipped ([`OsuRules::skipped_objects`]), a slider or a
    /// spinner on its way included. For practice, which starts anywhere. Does not allocate.
    pub fn start_at(&mut self, time: f64) {
        while let Some(o) = self.objects.get_mut(self.head)
            && o.start_time < time
        {
            if !o.judged {
                self.skipped += 1;
                self.remaining -= 1;
            }
            o.lifetime_end = f64::NEG_INFINITY;
            self.head += 1;
        }
        // As if updated just then: a press on the first update finds the objects alive.
        self.time = time;
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModRelax.cs (Update)
    /// What Relax does at `time` with the cursor at `position` (ADR-0153), by the objects
    /// alive after the last update: press anew for a hittable circle or slider head under the
    /// cursor, hold in a slider's follow area or on a spinner that needs spins. Does not
    /// allocate.
    pub fn relax_wants(&self, time: f64, position: Vec2) -> RelaxWants {
        let mut wants = RelaxWants::default();
        let alive_time = self.time;
        let hittable_under = |i: usize, o: &ObjectState| {
            o.hit_area_contains(alive_time, position)
                && self.hit_windows.can_be_hit(self.time_offset(i, time))
        };
        for i in self.live_range(alive_time) {
            let o = &self.objects[i];
            if !o.is_alive(alive_time) {
                continue;
            }
            // Not yet close enough to the object.
            if time < o.start_time - RELAX_LENIENCY {
                break;
            }
            // Already hit, or beyond the hittable end time.
            let is_hit = o.judged && o.result.is_some_and(HitResult::is_hit);
            let has_duration = !matches!(o.kind, Kind::Circle);
            if is_hit || (has_duration && time > o.end_time) {
                continue;
            }
            match o.kind {
                Kind::Circle => wants.hit |= hittable_under(i, o),
                Kind::Slider(s) => {
                    let slider = &self.sliders[s];
                    let head_hit = slider
                        .head_judgement()
                        .is_some_and(|(_, result)| result.is_hit());
                    if !head_hit {
                        wants.hit |= hittable_under(i, o);
                    }
                    wants.hold |= slider.follow_area_contains(position, time);
                }
                Kind::Spinner(s) => wants.hold |= self.spinners[s].spins_required() > 0,
            }
        }
        wants
    }

    /// The press nearest to the centre of circle or slider head `index` while it could be hit
    /// (lazer's `CursorPositionAtHit` once it is judged), in osu!pixels.
    pub fn closest_press(&self, index: u32) -> Option<Vec2> {
        self.objects.get(index as usize)?.closest_press
    }

    /// The time of the last press Alternate or Single Tap blocked.
    pub fn blocked_press_time(&self) -> Option<f64> {
        self.input_block.as_ref().and_then(InputBlock::blocked_at)
    }

    /// The objects shaken by presses in the last update, in press order.
    pub fn shakes(&self) -> &[Shake] {
        &self.shakes[..self.shake_count]
    }

    /// Shakes dropped over the play because an update had more than
    /// [`MAX_SHAKES_PER_UPDATE`].
    pub fn dropped_shakes(&self) -> usize {
        self.dropped_shakes
    }

    /// Records a shake of object `i` by a press at `time`.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableHitCircle.cs (CheckForResult)
    fn shake(&mut self, i: usize, time: f64) {
        if self.shake_count == MAX_SHAKES_PER_UPDATE {
            self.dropped_shakes += 1;
            return;
        }
        self.shakes[self.shake_count] = Shake {
            index: i as u32,
            time,
        };
        self.shake_count += 1;
    }

    /// The hit windows of circles and slider heads. Under [`HitPolicy::Stable`] they judge
    /// whole-millisecond offsets.
    pub fn hit_windows(&self) -> &HitWindows {
        &self.hit_windows
    }

    // Ported from McOsu db2add20: src/App/Osu/OsuCircle.cpp (onClickEvent, update)
    /// How long after the start of object `i` `time` is, as the hit windows judge it: under
    /// [`HitPolicy::Stable`] in whole milliseconds, as stable's `long` times
    /// (`(long)musicPos - (long)m_iTime`).
    fn time_offset(&self, i: usize, time: f64) -> f64 {
        let start_time = self.objects[i].start_time;
        if self.options.policy == HitPolicy::Stable {
            time.trunc() - start_time.trunc()
        } else {
            time - start_time
        }
    }

    /// The sliders alive at the last update, in start time order, with their tracking state
    /// and judgements: what lazer's `DrawableSlider` reads to play its sliding samples and
    /// draws. Sliders not alive (not yet in their lifetime, or expired after their judgement)
    /// are left out.
    pub fn live_sliders(&self) -> impl Iterator<Item = LiveSlider> + '_ {
        let time = self.time;
        self.live_range(time).filter_map(move |i| {
            let o = &self.objects[i];
            match o.kind {
                Kind::Slider(s) if o.is_alive(time) => {
                    let slider = &self.sliders[s];
                    let judgement =
                        |(time, result): (f64, HitResult)| CircleJudgement { time, result };
                    Some(LiveSlider {
                        // Beatmap object counts fit in `u32`, as `ObjectRef::index` assumes.
                        index: i as u32,
                        tracking: slider.drawable_tracking(),
                        press_time: slider.press_time(),
                        head: slider.head_judgement().map(judgement),
                        tail: slider.tail_judgement().map(judgement),
                        judgement: o.result.map(|result| CircleJudgement {
                            time: o.hit_state_time,
                            result,
                        }),
                    })
                }
                _ => None,
            }
        })
    }

    /// The judgements of the nested objects of the slider with object index `index`, as their
    /// drawables see them, in the beatmap's order (`Slider::nested`): `None` for the ones not
    /// judged yet. Empty for an index that is not a slider's.
    pub fn nested_judgements(
        &self,
        index: u32,
    ) -> impl Iterator<Item = Option<CircleJudgement>> + '_ {
        let slider = match self.objects.get(index as usize).map(|o| o.kind) {
            Some(Kind::Slider(s)) => Some(&self.sliders[s]),
            _ => None,
        };
        slider.into_iter().flat_map(|s| {
            s.nested_judgements()
                .map(|j| j.map(|(time, result)| CircleJudgement { time, result }))
        })
    }

    /// When each tick of the spinner with object index `index` judged as a hit was judged, in
    /// order (ticks are hit in order). Empty for an index that is not a spinner's.
    pub fn spinner_tick_hits(&self, index: u32) -> &[f64] {
        match self.objects.get(index as usize).map(|o| o.kind) {
            Some(Kind::Spinner(s)) => self.spinners[s].tick_hits(),
            _ => &[],
        }
    }

    /// The hit circles alive at the last update, in start time order, with their judgements:
    /// what lazer's `DrawableHitCircle` shows. A judged circle stays alive while it fades out.
    pub fn live_circles(&self) -> impl Iterator<Item = LiveCircle> + '_ {
        let time = self.time;
        self.live_range(time).filter_map(move |i| {
            let o = &self.objects[i];
            match o.kind {
                Kind::Circle if o.is_alive(time) => Some(LiveCircle {
                    // Beatmap object counts fit in `u32`, as `ObjectRef::index` assumes.
                    index: i as u32,
                    judgement: o.result.map(|result| CircleJudgement {
                        time: o.hit_state_time,
                        result,
                    }),
                }),
                _ => None,
            }
        })
    }

    /// The spinners alive at the last update, in start time order: what lazer's
    /// `DrawableSpinner` reads to play its spinning and bonus-max samples and to draw the
    /// spinner. A judged spinner stays
    /// alive while it fades out, with the state it had when judged.
    pub fn live_spinners(&self) -> impl Iterator<Item = LiveSpinner> + '_ {
        let time = self.time;
        self.live_range(time).filter_map(move |i| {
            let o = &self.objects[i];
            match o.kind {
                Kind::Spinner(s) if o.is_alive(time) => {
                    let spinner = &self.spinners[s];
                    let (bonus_score, maximum_bonus_score) = spinner.bonus_score();
                    Some(LiveSpinner {
                        // Beatmap object counts fit in `u32`, as `ObjectRef::index` assumes.
                        index: i as u32,
                        is_spinning: spinner.is_spinning(),
                        tracking: spinner.tracking(),
                        progress_unclamped: spinner.progress_unclamped(),
                        bonus_max_spins: spinner.bonus_max_spins(),
                        progress: spinner.progress(),
                        rotation: spinner.rotation(),
                        spun_rotation: spinner.spun_rotation(),
                        total_rotation: spinner.total_rotation(),
                        completed_full_spins: spinner.completed_full_spins(),
                        full_spins_changed: spinner.full_spins_changed(),
                        bonus_score,
                        maximum_bonus_score,
                        time_completed: spinner.time_completed(),
                        last_bonus_hit: spinner.last_bonus_hit(),
                        judgement: o.result.map(|result| CircleJudgement {
                            time: o.hit_state_time,
                            result,
                        }),
                    })
                }
                _ => None,
            }
        })
    }

    /// Whether the tail of the slider with object index `index` is judged as a hit; false for
    /// other objects.
    pub fn slider_tail_hit(&self, index: u32) -> bool {
        match self.objects.get(index as usize).map(|o| o.kind) {
            Some(Kind::Slider(s)) => self.sliders[s].tail_hit(),
            _ => false,
        }
    }

    /// The live objects that may be alive at `time`, in start time order: lifetimes start in
    /// start time order, since every object has the same preempt.
    fn live_range(&self, time: f64) -> std::ops::Range<usize> {
        let end = self.head
            + self.objects[self.head..]
                .iter()
                .take_while(|o| o.lifetime_start <= time)
                .count();
        self.head..end
    }

    /// Whether object `i` blocks later hits under the default policy: a circle, or a slider
    /// through its head (lazer's `DrawableHitCircle`s).
    fn is_blocking(&self, i: usize) -> bool {
        matches!(self.objects[i].kind, Kind::Circle | Kind::Slider(_))
    }

    /// Whether the circle that object `i` blocks with is judged (see [`Self::is_blocking`]).
    fn blocking_judged(&self, i: usize) -> bool {
        match self.objects[i].kind {
            Kind::Slider(s) => self.sliders[s].head_judged(),
            _ => self.objects[i].judged,
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableHitCircle.cs (HitReceptor.OnPressed)
    /// Handles one press, with `held` the actions held after it. The earliest alive circle or
    /// slider head under the cursor that can still be hit takes it, whether it is then judged
    /// or not.
    fn press(&mut self, event: &ActionEvent, held: Actions, log: &mut JudgementLog) {
        if !(event.action == Actions::LEFT || event.action == Actions::RIGHT) {
            return;
        }
        if self.options.policy == HitPolicy::Stable {
            self.press_stable(event, held, log);
            return;
        }
        let alive_time = self.time;
        for i in self.live_range(alive_time) {
            let o = &self.objects[i];
            if !o.is_alive(alive_time) {
                continue;
            }
            let can_be_hit = match o.kind {
                Kind::Circle => !o.judged,
                Kind::Slider(s) => {
                    let slider = &self.sliders[s];
                    slider.head_alive(alive_time)
                        && if self.options.block_input_under_slider_heads {
                            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModClassic.cs (blockInputToObjectsUnderSliderHead)
                            !o.judged
                        } else {
                            !slider.head_judged()
                        }
                }
                Kind::Spinner(_) => false,
            };
            if !can_be_hit {
                continue;
            }
            if !self.blocking_judged(i) {
                self.objects[i].take_press(event.position);
            }
            let o = &self.objects[i];
            if !o.hit_area_contains(alive_time, event.position) {
                continue;
            }
            match o.kind {
                Kind::Slider(s) => self.press_head(i, s, event, held, alive_time, log),
                _ => self.try_hit(i, event.time, alive_time, log),
            }
            return;
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableHitCircle.cs (CheckForResult, userTriggered)
    /// A press on circle `i` at `time`: judged if the time is within its windows and the policy
    /// allows it.
    fn try_hit(&mut self, i: usize, time: f64, alive_time: f64, log: &mut JudgementLog) {
        let result = self.hit_windows.result_for(self.time_offset(i, time));
        let action = self.check_hittable(i, false, time, result, alive_time);
        if action == ClickAction::Shake {
            self.shake(i, time);
        }
        if result == HitResult::None || action != ClickAction::Hit {
            return;
        }
        self.judge(i, time, result, alive_time, log);
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableHitCircle.cs (CheckForResult, HitReceptor.OnPressed)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableSliderHead.cs (CheckForResult, ResultFor)
    /// A press on the head of slider `i` (state `s`): judged like a circle, then the slider
    /// catches up with the nested objects already passed. The press sets the head's action
    /// only after that, so the tracking update of a first press accepts either action.
    fn press_head(
        &mut self,
        i: usize,
        s: usize,
        event: &ActionEvent,
        held: Actions,
        alive_time: f64,
        log: &mut JudgementLog,
    ) {
        // The cursor moves before the press reaches the slider.
        self.sliders[s].set_mouse(event.position);
        if !self.sliders[s].head_judged() {
            let time = event.time;
            let result = self.sliders[s]
                .head_result_for(self.hit_windows.result_for(self.time_offset(i, time)));
            let action = self.check_hittable(i, true, time, result, alive_time);
            // `DrawableSliderHead.Shake` shakes the head and the slider.
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableSliderHead.cs (Shake)
            if action == ClickAction::Shake {
                self.shake(i, time);
            }
            if result != HitResult::None && action == ClickAction::Hit {
                self.judge_head(i, s, time, result, alive_time, log);
                if self.sliders[s].is_stable() {
                    self.sliders[s].stable_set_down_key(Some(event.action), held);
                } else {
                    self.sliders[s].post_process_head_judgement(i, time, held, log);
                }
            }
        }
        self.sliders[s].set_head_hit_action(event.action);
    }

    /// Judges circle `i`: the policy reacts first, then the judgement is recorded. Lazer's
    /// playfield subscribes to new results before the ruleset that forwards them to scoring, so
    /// the misses `HandleHit` forces reach the score before the result that forced them.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/UI/OsuPlayfield.cs (constructor, onNewResult)
    fn judge(
        &mut self,
        i: usize,
        time: f64,
        result: HitResult,
        alive_time: f64,
        log: &mut JudgementLog,
    ) {
        self.mark_judged(i, time, circle_lifetime(result));
        self.handle_hit(i, time, alive_time, log);
        self.record(i, time, result, HitResult::Great, log);
    }

    /// Judges the head of slider `i` (state `s`), like [`Self::judge`] for a circle.
    fn judge_head(
        &mut self,
        i: usize,
        s: usize,
        time: f64,
        result: HitResult,
        alive_time: f64,
        log: &mut JudgementLog,
    ) {
        // The policy only looks at objects before this one, so it may react before the head is
        // marked; its misses are recorded first, as for circles.
        self.handle_hit(i, time, alive_time, log);
        self.sliders[s].judge_head(i, time, result, circle_lifetime(result), log);
    }

    /// Marks object `i` judged at `time`; it stays alive `lifetime` after its hit state time.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Judgements/JudgementResult.cs (TimeAbsolute)
    fn mark_judged(&mut self, i: usize, time: f64, lifetime: f64) {
        let o = &mut self.objects[i];
        debug_assert!(!o.judged, "object judged twice");
        o.judged = true;
        // The judged transforms start at the judgement time, clamped to the end time plus the
        // object's miss window (none for sliders and spinners).
        let hit_state_time = match o.kind {
            Kind::Circle => time.min(o.end_time + MISS_WINDOW),
            Kind::Slider(_) | Kind::Spinner(_) => time.min(o.end_time),
        };
        o.hit_state_time = hit_state_time;
        o.lifetime_end = hit_state_time + lifetime;
        self.remaining -= 1;
    }

    fn record(
        &mut self,
        i: usize,
        time: f64,
        result: HitResult,
        max_result: HitResult,
        log: &mut JudgementLog,
    ) {
        self.objects[i].result = Some(result);
        log.apply(Judgement {
            object: ObjectRef {
                index: i as u32,
                nested: None,
            },
            time,
            result,
            max_result,
            keeps_combo: false,
        });
    }

    /// Lazer's `IHitPolicy.CheckHittable`: whether a press at `time` with `result` may judge
    /// object `i` (its head if `head`), against the objects alive at `alive_time`.
    fn check_hittable(
        &self,
        i: usize,
        head: bool,
        time: f64,
        result: HitResult,
        alive_time: f64,
    ) -> ClickAction {
        match self.options.policy {
            HitPolicy::StartTimeOrdered => {
                self.check_start_time_ordered(i, time, result, alive_time)
            }
            HitPolicy::Legacy { hittable_range } => {
                self.check_legacy(i, head, time, result, alive_time, hittable_range)
            }
            // `press_stable` has decided already: it only passes on presses that judge.
            HitPolicy::Stable => ClickAction::Hit,
        }
    }

    /// The alive objects starting before object `i`, in start time order (lazer's
    /// `enumerateHitObjectsUpTo`, which also yields the heads of these objects' sliders).
    fn alive_before(&self, i: usize, alive_time: f64) -> impl Iterator<Item = usize> + '_ {
        let target = self.objects[i].start_time;
        self.live_range(alive_time)
            .take_while(move |&j| self.objects[j].start_time < target)
            .filter(move |&j| self.objects[j].is_alive(alive_time))
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/UI/StartTimeOrderedHitPolicy.cs (CheckHittable)
    fn check_start_time_ordered(
        &self,
        i: usize,
        time: f64,
        result: HitResult,
        alive_time: f64,
    ) -> ClickAction {
        // Only circles and slider heads block later hits. A head blocks while its slider is
        // alive, whether the head itself still is or not.
        let blocking = self
            .alive_before(i, alive_time)
            .filter(|&j| self.is_blocking(j))
            .last();

        if let Some(b) = blocking {
            // Hits at exactly the blocking object's start time are allowed, for simultaneous
            // objects.
            if !self.blocking_judged(b) && time < self.objects[b].start_time {
                return ClickAction::Shake;
            }
        }

        if result == HitResult::None {
            return ClickAction::Shake;
        }

        ClickAction::Hit
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/UI/LegacyHitPolicy.cs (CheckHittable)
    /// A slider head (`head`) is not among the alive top-level objects, so it skips the stacking
    /// check and is tested against every alive object.
    fn check_legacy(
        &self,
        i: usize,
        head: bool,
        time: f64,
        result: HitResult,
        alive_time: f64,
        hittable_range: f64,
    ) -> ClickAction {
        let target = &self.objects[i];
        let alive = || {
            self.live_range(alive_time)
                .filter(move |&j| self.objects[j].is_alive(alive_time))
        };

        // An unjudged stacked object directly before swallows the press.
        if !head && let Some(previous) = alive().take_while(|&j| j != i).last() {
            let previous = &self.objects[previous];
            if previous.stack_height > 0 && !previous.judged {
                return ClickAction::Ignore;
            }
        }

        if result == HitResult::None {
            return ClickAction::Shake;
        }

        for j in alive() {
            let other = &self.objects[j];
            if other.judged {
                continue;
            }
            if !head && j == i {
                break;
            }
            // 3 ms of leniency for slightly unsnapped objects.
            if other.end_time + 3.0 < target.start_time {
                return ClickAction::Shake;
            }
        }

        if (target.start_time - time).abs() < hittable_range {
            ClickAction::Hit
        } else {
            ClickAction::Shake
        }
    }

    // Ported from McOsu db2add20: src/App/Osu/OsuBeatmap.cpp (update: notelock (1), (2.1), (2.2), click events)
    // Ported from McOsu db2add20: src/App/Osu/OsuCircle.cpp (onClickEvent)
    // Ported from McOsu db2add20: src/App/Osu/OsuSlider.cpp (onClickEvent)
    /// Handles one press under [`HitPolicy::Stable`]. Stable updates its objects in order
    /// before handing them the press, so circles whose 50 window has passed by the press are
    /// missed first. Then the press goes through the alive objects in order, each blocked or
    /// not by the ones before it, until one judges by it.
    ///
    /// Slider heads whose 50 window has passed are missed with the circles, so they take no
    /// press.
    fn press_stable(&mut self, event: &ActionEvent, held: Actions, log: &mut JudgementLog) {
        let alive_time = self.time;
        let time = event.time;
        self.miss_passed_circles(time, alive_time, held, log);

        let mut block = false;
        for i in self.live_range(alive_time) {
            let o = &self.objects[i];
            if !o.is_alive(alive_time) || o.judged {
                continue;
            }
            let blocked = block;
            block = !self.stable_unblocks_next(i);

            if self.is_blocking(i) && !self.blocking_judged(i) {
                self.objects[i].take_press(event.position);
            }
            let o = &self.objects[i];
            let under = o.hit_area_contains(alive_time, event.position);
            match self.objects[i].kind {
                Kind::Circle if under => {
                    if blocked {
                        self.shake(i, time);
                        continue;
                    }
                    let result = self.hit_windows.result_for(self.time_offset(i, time));
                    if result != HitResult::None {
                        self.judge(i, time, result, alive_time, log);
                        return;
                    }
                }
                Kind::Slider(s) if under && !blocked => {
                    let slider = &self.sliders[s];
                    if slider.head_alive(alive_time)
                        && !slider.head_judged()
                        && self.hit_windows.result_for(self.time_offset(i, time)) != HitResult::None
                    {
                        self.press_head(i, s, event, held, alive_time, log);
                        return;
                    }
                }
                _ => {}
            }
        }
    }

    // Ported from McOsu db2add20: src/App/Osu/OsuBeatmap.cpp (update: notelock (1))
    /// Whether unfinished object `i` lets the objects after it be hit under
    /// [`HitPolicy::Stable`]: only a spinner, or a slider whose head is judged, and only when
    /// the next object starts within its end plus [`STABLE_NOTE_LOCK_TOLERANCE`].
    fn stable_unblocks_next(&self, i: usize) -> bool {
        let o = &self.objects[i];
        let releases = match o.kind {
            Kind::Circle => false,
            Kind::Slider(s) => self.sliders[s].head_judged(),
            Kind::Spinner(_) => true,
        };
        // Stable's `getTime() + getDuration()`, in whole milliseconds.
        let end = o.start_time.trunc() + (o.end_time - o.start_time).trunc();
        releases
            && self
                .objects
                .get(i + 1)
                .is_some_and(|next| next.start_time.trunc() <= end + STABLE_NOTE_LOCK_TOLERANCE)
    }

    // Ported from McOsu db2add20: src/App/Osu/OsuCircle.cpp (update)
    // Ported from McOsu db2add20: src/App/Osu/OsuSlider.cpp (update: wait for a miss)
    /// Misses the alive circles and slider heads whose 50 window has passed at `time`, and the
    /// heads of sliders whose end has come, in object order, as stable's update does before
    /// its objects take a press.
    fn miss_passed_circles(
        &mut self,
        time: f64,
        alive_time: f64,
        held: Actions,
        log: &mut JudgementLog,
    ) {
        for i in self.live_range(alive_time) {
            let o = &self.objects[i];
            // A stable slider whose end has come misses its head as well: stable updates it
            // to its end before the press could reach the head.
            let ended = matches!(o.kind, Kind::Slider(s) if self.sliders[s].stable_ended(time));
            if !o.is_alive(alive_time)
                || o.judged
                || (self.hit_windows.can_be_hit(self.time_offset(i, time)) && !ended)
            {
                continue;
            }
            match o.kind {
                Kind::Circle => self.judge(i, time, HitResult::Miss, alive_time, log),
                Kind::Slider(s) => self.miss_stable_head(i, s, time, alive_time, held, log),
                Kind::Spinner(_) => {}
            }
        }
    }

    /// Misses the head of stable slider `i` (state `s`) at `time` if it is alive and not
    /// judged yet; the key `held` then, if it was the last pressed, becomes the head's key.
    fn miss_stable_head(
        &mut self,
        i: usize,
        s: usize,
        time: f64,
        alive_time: f64,
        held: Actions,
        log: &mut JudgementLog,
    ) {
        let slider = &self.sliders[s];
        if !slider.is_stable() || !slider.head_alive(alive_time) || slider.head_judged() {
            return;
        }
        let miss = slider.head_max_result().min_result();
        self.judge_head(i, s, time, miss, alive_time, log);
        self.sliders[s].stable_set_down_key(self.last_pressed, held);
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/UI/StartTimeOrderedHitPolicy.cs (HandleHit)
    /// Lazer's `IHitPolicy.HandleHit` after the circle or slider head of object `i` is judged.
    /// The default policy misses every earlier unjudged circle and head; their own `HandleHit`
    /// finds nothing left to miss.
    fn handle_hit(&mut self, i: usize, time: f64, alive_time: f64, log: &mut JudgementLog) {
        if self.options.policy != HitPolicy::StartTimeOrdered || !self.is_blocking(i) {
            return;
        }
        let target = self.objects[i].start_time;
        for j in self.live_range(alive_time) {
            let o = &self.objects[j];
            if o.start_time >= target {
                break;
            }
            if !o.is_alive(alive_time) || self.blocking_judged(j) {
                continue;
            }
            let kind = o.kind;
            // `MissForcefully` says no place, only a miss at the window's end does.
            self.objects[j].closest_press = None;
            match kind {
                Kind::Circle => {
                    self.mark_judged(j, time, MISS_LIFETIME);
                    self.record(j, time, HitResult::Miss, HitResult::Great, log);
                }
                Kind::Slider(s) => {
                    let slider = &mut self.sliders[s];
                    let miss = slider.head_max_result().min_result();
                    slider.judge_head(j, time, miss, MISS_LIFETIME, log);
                }
                Kind::Spinner(_) => {}
            }
        }
    }

    /// Updates the objects alive at `time` with `held` actions: circles and slider heads past
    /// their windows are missed, sliders track and judge their nested objects and then
    /// themselves, spinners accumulate rotation and are judged once their end time passes.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableHitCircle.cs (CheckForResult, not userTriggered)
    fn update_objects(
        &mut self,
        time: f64,
        elapsed: f64,
        held: Actions,
        frame: Option<spinner::SpinFrame>,
        log: &mut JudgementLog,
    ) {
        while let Some(o) = self.objects.get(self.head)
            && o.lifetime_end <= time
        {
            if !o.judged {
                // Stepped over before it came alive: lazer never judges it and never completes.
                // Count it out so that the simulation can end.
                self.skipped += 1;
                self.remaining -= 1;
            }
            self.head += 1;
        }

        for i in self.live_range(time).rev() {
            let o = &mut self.objects[i];
            if !o.is_alive(time) {
                continue;
            }
            if o.judged {
                if let Kind::Slider(s) = o.kind {
                    self.sliders[s].update_judged(time);
                }
                continue;
            }
            // An alive, idle drawable has no lifetime end.
            o.lifetime_end = f64::INFINITY;
            match o.kind {
                Kind::Circle => {
                    if !self.hit_windows.can_be_hit(self.time_offset(i, time)) {
                        self.judge(i, time, HitResult::Miss, time, log);
                    }
                }
                Kind::Slider(s) => self.update_slider(i, s, time, held, log),
                Kind::Spinner(s) => {
                    if let Some(result) =
                        self.spinners[s].update(i, time, elapsed, held, frame, log)
                    {
                        self.mark_judged(i, time, spinner::JUDGED_LIFETIME);
                        self.record(i, time, result, HitResult::Great, log);
                    }
                }
            }
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableSlider.cs (load, CheckForResult)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableSliderHead.cs (CheckForResult)
    /// Updates alive, unjudged slider `i` (state `s`) in its drawable order: the input manager
    /// and nested objects, then the head (missed once its window has passed), then the slider
    /// itself, judged once its tail is and its end time has passed.
    fn update_slider(
        &mut self,
        i: usize,
        s: usize,
        time: f64,
        held: Actions,
        log: &mut JudgementLog,
    ) {
        // Stable sliders keep the drawable's view of tracking too, for the follow circle.
        let lost_tracking = self.sliders[s].begin_update(time, false);
        if self.sliders[s].is_stable() {
            self.update_stable_slider(i, s, time, held, log);
            return;
        }
        if lost_tracking {
            self.sliders[s].strict_tracking_lost(i, time, log);
        }
        self.sliders[s].update_nested(i, time, held, false, log);

        let slider = &self.sliders[s];
        if slider.head_alive(time)
            && !slider.head_judged()
            && !self.hit_windows.can_be_hit(self.time_offset(i, time))
        {
            let miss = slider.head_max_result().min_result();
            self.judge_head(i, s, time, miss, time, log);
        }

        let slider = &self.sliders[s];
        if slider.tail_judged() && time >= slider.end_time() {
            let (result, max_result) = slider.result();
            self.mark_judged(i, time, slider::JUDGED_LIFETIME);
            self.record(i, time, result, max_result, log);
        }
    }
}

impl OsuRules {
    // Ported from McOsu db2add20: src/App/Osu/OsuSlider.cpp (update)
    /// Updates alive, unjudged stable slider `i` (state `s`) at `time` with `held` actions, in
    /// stable's order: the key and the cursor, the head (missed once its 50 window has
    /// passed), ticks and repeats, the end at its check (ADR-0208), then at the end the slider
    /// itself. A head not judged by the end is missed then.
    fn update_stable_slider(
        &mut self,
        i: usize,
        s: usize,
        time: f64,
        held: Actions,
        log: &mut JudgementLog,
    ) {
        self.sliders[s].stable_begin_update(time, held);
        if !self.hit_windows.can_be_hit(self.time_offset(i, time)) {
            self.miss_stable_head(i, s, time, time, held, log);
        }
        if !self.sliders[s].stable_update_nested(i, time, held, log) {
            return;
        }
        if !self.sliders[s].head_judged() {
            let miss = self.sliders[s].head_max_result().min_result();
            self.judge_head(i, s, time, miss, time, log);
        }
        let result = self.sliders[s].stable_finish(i, time, log);
        self.mark_judged(i, time, slider::JUDGED_LIFETIME);
        self.objects[i].result = Some(result);
        // The slider's parts carry its combo: the result only counts.
        log.apply(Judgement {
            object: ObjectRef {
                index: i as u32,
                nested: None,
            },
            time,
            result,
            max_result: HitResult::Great,
            keeps_combo: true,
        });
    }
}

impl Rules for OsuRules {
    fn max_judgements(&self) -> usize {
        let circles = self
            .objects
            .iter()
            .filter(|o| o.kind == Kind::Circle)
            .count();
        circles
            + self
                .sliders
                .iter()
                .map(SliderState::judgement_count)
                .sum::<usize>()
            + self
                .spinners
                .iter()
                .map(SpinnerState::judgement_count)
                .sum::<usize>()
    }

    fn update(&mut self, step: &StepInput<'_>, log: &mut JudgementLog) {
        self.shake_count = 0;
        let mut held = self.held;
        for event in step.events {
            // Lazer's key binding container updates the held actions before propagating.
            if event.pressed {
                held = held | event.action;
                if event.action == Actions::LEFT || event.action == Actions::RIGHT {
                    self.last_pressed = Some(event.action);
                }
                // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/InputBlockingMod.cs (InputInterceptor)
                // A blocked press still counts as held, as the key binding container's
                // pressed actions do, but no object receives it.
                let accepted = self
                    .input_block
                    .as_mut()
                    .is_none_or(|block| block.accepts(event.action, event.time));
                if accepted {
                    self.press(event, held, log);
                }
            } else {
                held = held.difference(event.action);
            }
        }
        self.held = step.held;

        // Objects alive at the previous update receive the cursor position. Sliders take it
        // every update, as osu-framework sends high-frequency mouse positions to their input
        // managers; spinner rotation trackers only receive mouse moves, when the position
        // changes (the first position always counts as a change).
        // Ported from osu-framework 2026.921.1: osu.Framework/Input/StateChanges/MousePositionAbsoluteInput.cs (Apply)
        let moved = self.position != Some(step.position);
        self.position = Some(step.position);
        let alive_time = self.time;
        for i in self.live_range(alive_time) {
            let o = &self.objects[i];
            if !o.is_alive(alive_time) {
                continue;
            }
            match o.kind {
                Kind::Slider(s) => self.sliders[s].set_mouse(step.position),
                Kind::Spinner(s) if moved => self.spinners[s].set_mouse(step.position),
                Kind::Spinner(_) | Kind::Circle => {}
            }
        }

        // Stable's spinners count rotation on input frames, over the time since the previous
        // frame (a frame time before the first).
        let frame = step.frame.then(|| {
            let elapsed = self
                .last_frame_time
                .map_or(spinner::STABLE_FRAME_TIME, |last| step.time - last);
            self.last_frame_time = Some(step.time);
            spinner::SpinFrame {
                elapsed,
                position: step.position,
            }
        });

        let elapsed = step.time - self.time;
        self.time = step.time;
        self.update_objects(step.time, elapsed, step.held, frame, log);
        // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/InputBlockingMod.cs (Update)
        if let Some(block) = &mut self.input_block {
            block.update(step.time);
        }
    }

    fn is_complete(&self) -> bool {
        self.remaining == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::mods::ClassicSettings;
    use slam_formats::osu::decode_str;

    fn stacked_circles() -> Beatmap {
        // Three circles stacked at (80, 80), 100 ms apart; OD 0, AR 5 (preempt 1200).
        let text = "osu file format v14\n\n[Difficulty]\nCircleSize:5\nOverallDifficulty:0\n\
                    ApproachRate:5\n\n[TimingPoints]\n0,1000,4,2,0,100,1,0\n\n[HitObjects]\n\
                    80,80,1000,1,0\n80,80,1100,1,0\n80,80,1200,1,0\n";
        Beatmap::from_file(decode_str(text).unwrap().beatmap).unwrap()
    }

    #[test]
    fn policy_follows_classic_note_lock() {
        assert_eq!(
            HitPolicy::for_mods(&ModSet::default()),
            HitPolicy::StartTimeOrdered
        );
        let classic = ModSet::new(vec![Mod::Classic(ClassicSettings::default())]).unwrap();
        assert_eq!(
            HitPolicy::for_mods(&classic),
            HitPolicy::Legacy {
                hittable_range: 400.0
            }
        );
        let no_lock = ModSet::new(vec![Mod::Classic(ClassicSettings {
            classic_note_lock: false,
            ..ClassicSettings::default()
        })])
        .unwrap();
        assert_eq!(HitPolicy::for_mods(&no_lock), HitPolicy::StartTimeOrdered);
        let autopilot = ModSet::new(vec![
            Mod::Classic(ClassicSettings::default()),
            Mod::from_acronym("AP"),
        ])
        .unwrap();
        assert_eq!(
            HitPolicy::for_mods(&autopilot),
            HitPolicy::Legacy {
                hittable_range: 200.0
            }
        );
    }

    #[test]
    fn legacy_ignores_presses_under_an_unjudged_stacked_object() {
        let map = stacked_circles();
        assert!(map.hit_objects[0].stack_height > 0);
        let mut rules = OsuRules::with_policy(
            &map,
            HitPolicy::Legacy {
                hittable_range: 400.0,
            },
        );
        let alive = 500.0;
        assert_eq!(
            rules.check_hittable(1, false, 1050.0, HitResult::Ok, alive),
            ClickAction::Ignore
        );
        // Ignore comes before the early-press check.
        assert_eq!(
            rules.check_hittable(1, false, 1050.0, HitResult::None, alive),
            ClickAction::Ignore
        );
        assert_eq!(
            rules.check_hittable(0, false, 600.0, HitResult::None, alive),
            ClickAction::Shake
        );
        assert_eq!(
            rules.check_hittable(0, false, 1000.0, HitResult::Great, alive),
            ClickAction::Hit
        );
        // Once judged, the stacked object no longer blocks.
        rules.objects[0].judged = true;
        assert_eq!(
            rules.check_hittable(1, false, 1050.0, HitResult::Ok, alive),
            ClickAction::Hit
        );
    }

    #[test]
    fn start_time_ordered_blocks_before_the_last_earlier_circle() {
        let map = stacked_circles();
        let rules = OsuRules::with_policy(&map, HitPolicy::StartTimeOrdered);
        assert_eq!(
            rules.check_hittable(2, false, 1099.0, HitResult::Ok, 500.0),
            ClickAction::Shake
        );
        assert_eq!(
            rules.check_hittable(2, false, 1100.0, HitResult::Ok, 500.0),
            ClickAction::Hit
        );
        assert_eq!(
            rules.check_hittable(0, false, 1000.0, HitResult::None, 500.0),
            ClickAction::Shake
        );
    }

    #[test]
    fn shakes_beyond_the_capacity_of_an_update_are_dropped() {
        let mut rules = OsuRules::with_policy(&stacked_circles(), HitPolicy::StartTimeOrdered);
        for k in 0..MAX_SHAKES_PER_UPDATE + 2 {
            rules.shake(k % 3, k as f64);
        }
        assert_eq!(rules.shakes().len(), MAX_SHAKES_PER_UPDATE);
        assert_eq!(
            rules.shakes()[1],
            Shake {
                index: 1,
                time: 1.0
            }
        );
        assert_eq!(rules.dropped_shakes(), 2);
    }

    /// A beatmap with OD 0, AR 5 (preempt 1200), CS 5, one beat a second and these objects.
    fn map(objects: &str) -> Beatmap {
        let text = format!(
            "osu file format v14\n\n[Difficulty]\nCircleSize:5\nOverallDifficulty:0\n\
             ApproachRate:5\nSliderMultiplier:1\n\n[TimingPoints]\n0,1000,4,2,0,100,1,0\n\n\
             [HitObjects]\n{objects}"
        );
        Beatmap::from_file(decode_str(&text).unwrap().beatmap).unwrap()
    }

    fn stable_rules(map: &Beatmap) -> OsuRules {
        OsuRules::for_profile(map, &ModSet::default(), RulesProfile::Stable)
    }

    /// One update at `time` with the cursor at object `at` of `map`, pressing and releasing
    /// the left button there if `tap`.
    fn update_at(
        rules: &mut OsuRules,
        log: &mut JudgementLog,
        map: &Beatmap,
        time: f64,
        at: usize,
        tap: bool,
    ) {
        let position = map.hit_objects[at].stacked_position();
        let event = |pressed| ActionEvent {
            time,
            position,
            action: Actions::LEFT,
            pressed,
        };
        let events = [event(true), event(false)];
        let step = StepInput {
            time,
            position,
            held: Actions::NONE,
            events: if tap { &events } else { &[] },
            frame: true,
        };
        rules.update(&step, log);
    }

    /// The top-level judgements of object `i`.
    fn results(log: &JudgementLog, i: u32) -> Vec<(HitResult, f64)> {
        log.events()
            .iter()
            .filter(|j| j.object.index == i && j.object.nested.is_none())
            .map(|j| (j.result, j.time))
            .collect()
    }

    const TWO_CIRCLES: &str = "100,100,1000,1,0\n300,100,1100,1,0\n";

    #[test]
    fn the_press_nearest_to_a_circle_is_kept_until_it_is_hit() {
        for profile in [RulesProfile::Lazer, RulesProfile::Stable] {
            let map = map(TWO_CIRCLES);
            let mut rules = OsuRules::for_profile(&map, &ModSet::default(), profile);
            let mut log = JudgementLog::with_capacity(rules.max_judgements());
            update_at(&mut rules, &mut log, &map, 0.0, 0, false);
            let mut press = |time, x: f32| {
                let position = Vec2::new(x, 100.0);
                let events = [ActionEvent {
                    time,
                    position,
                    action: Actions::LEFT,
                    pressed: true,
                }];
                let step = StepInput {
                    time,
                    position,
                    held: Actions::NONE,
                    events: &events,
                    frame: true,
                };
                rules.update(&step, &mut log);
                [0, 1].map(|i| rules.closest_press(i).map(|p| p.x))
            };
            // Beside both, then nearer to the second, then on the first: it takes the press.
            assert_eq!(
                press(960.0, 200.0),
                [Some(200.0), Some(200.0)],
                "{profile:?}"
            );
            assert_eq!(
                press(970.0, 240.0),
                [Some(200.0), Some(240.0)],
                "{profile:?}"
            );
            assert_eq!(
                press(1000.0, 104.0),
                [Some(104.0), Some(240.0)],
                "{profile:?}"
            );
            // Judged, it takes no more.
            assert_eq!(
                press(1001.0, 101.0),
                [Some(104.0), Some(240.0)],
                "{profile:?}"
            );
        }
    }

    #[test]
    fn a_circle_missed_by_a_hit_on_the_next_has_no_press() {
        let map = map(TWO_CIRCLES);
        let mut rules = OsuRules::for_profile(&map, &ModSet::default(), RulesProfile::Lazer);
        let mut log = JudgementLog::with_capacity(rules.max_judgements());
        update_at(&mut rules, &mut log, &map, 0.0, 0, false);
        for (time, x) in [(1000.0, 150.0), (1050.0, 300.0)] {
            let position = Vec2::new(x, 100.0);
            let step = StepInput {
                time,
                position,
                held: Actions::NONE,
                events: &[ActionEvent {
                    time,
                    position,
                    action: Actions::LEFT,
                    pressed: true,
                }],
                frame: true,
            };
            rules.update(&step, &mut log);
        }
        assert_eq!(results(&log, 0), [(HitResult::Miss, 1050.0)]);
        assert_eq!(rules.closest_press(0), None);
        assert_eq!(rules.closest_press(1), Some(Vec2::new(300.0, 100.0)));
    }

    #[test]
    fn stable_profile_options() {
        let options = RulesOptions::for_profile(RulesProfile::Stable, &ModSet::default());
        assert_eq!(options.policy, HitPolicy::Stable);
        assert!(!options.classic_slider_behaviour);
        assert!(!options.block_input_under_slider_heads);
        let classic = ModSet::new(vec![Mod::Classic(ClassicSettings::default())]).unwrap();
        // A stable replay carries Classic: its sliders keep Classic's behaviour, its note lock
        // is stable's.
        let replay = RulesOptions::for_profile(RulesProfile::Stable, &classic);
        assert_eq!(replay.policy, HitPolicy::Stable);
        assert!(replay.classic_slider_behaviour);
        assert!(!replay.block_input_under_slider_heads);
        assert_eq!(
            RulesOptions::for_profile(RulesProfile::Lazer, &classic),
            RulesOptions::for_mods(&classic)
        );
    }

    #[test]
    fn stable_note_lock_blocks_until_the_earlier_circle_is_judged() {
        let map = map(TWO_CIRCLES);
        let mut rules = stable_rules(&map);
        let mut log = JudgementLog::with_capacity(rules.max_judgements());
        update_at(&mut rules, &mut log, &map, 0.0, 0, false);
        // The first circle is still within its windows: the second shakes, unjudged (lazer's
        // default policy would judge it and miss the first).
        update_at(&mut rules, &mut log, &map, 1050.0, 1, true);
        assert_eq!(
            rules.shakes(),
            &[Shake {
                index: 1,
                time: 1050.0
            }]
        );
        assert!(log.events().is_empty());
        update_at(&mut rules, &mut log, &map, 1060.0, 0, true);
        assert_eq!(results(&log, 0), [(HitResult::Great, 1060.0)]);
        update_at(&mut rules, &mut log, &map, 1070.0, 1, true);
        assert!(rules.shakes().is_empty());
        assert_eq!(results(&log, 1), [(HitResult::Great, 1070.0)]);
    }

    #[test]
    fn stable_early_press_within_the_miss_window_misses() {
        let map = map(TWO_CIRCLES);
        let mut rules = stable_rules(&map);
        let mut log = JudgementLog::with_capacity(rules.max_judgements());
        update_at(&mut rules, &mut log, &map, 0.0, 0, false);
        // 401 ms early: nothing happens.
        update_at(&mut rules, &mut log, &map, 599.0, 0, true);
        assert!(log.events().is_empty());
        assert!(rules.shakes().is_empty());
        update_at(&mut rules, &mut log, &map, 600.0, 0, true);
        assert_eq!(results(&log, 0), [(HitResult::Miss, 600.0)]);
    }

    #[test]
    fn stable_press_after_the_50_window_misses_the_circle_and_goes_on() {
        let map = map(TWO_CIRCLES);
        let mut rules = stable_rules(&map);
        let mut log = JudgementLog::with_capacity(rules.max_judgements());
        update_at(&mut rules, &mut log, &map, 0.0, 0, false);
        // At 1200 the first circle's 50 window (below 200 ms at OD 0) has passed: it is
        // missed, and the press hits the second circle, 100 ms late.
        update_at(&mut rules, &mut log, &map, 1200.0, 1, true);
        assert_eq!(results(&log, 0), [(HitResult::Miss, 1200.0)]);
        assert_eq!(results(&log, 1), [(HitResult::Ok, 1200.0)]);
    }

    #[test]
    fn stable_judges_whole_milliseconds() {
        let map = map(TWO_CIRCLES);
        for (time, result) in [(1079.9, HitResult::Great), (1080.2, HitResult::Ok)] {
            let mut rules = stable_rules(&map);
            let mut log = JudgementLog::with_capacity(rules.max_judgements());
            update_at(&mut rules, &mut log, &map, 0.0, 0, false);
            update_at(&mut rules, &mut log, &map, time, 0, true);
            assert_eq!(results(&log, 0), [(result, time)], "press at {time}");
        }
        // Lazer's rules take the fraction: 79.9 ms is outside the great window.
        let mut rules = OsuRules::new(&map, &ModSet::default());
        let mut log = JudgementLog::with_capacity(rules.max_judgements());
        update_at(&mut rules, &mut log, &map, 0.0, 0, false);
        update_at(&mut rules, &mut log, &map, 1079.9, 0, true);
        assert_eq!(results(&log, 0), [(HitResult::Ok, 1079.9)]);
    }

    #[test]
    fn stable_spinner_releases_an_object_starting_by_its_end_plus_3_ms() {
        for (circle_time, judged) in [(2003, true), (2004, false)] {
            let map = map(&format!(
                "256,192,1000,12,0,2000\n100,100,{circle_time},1,0\n"
            ));
            let mut rules = stable_rules(&map);
            let mut log = JudgementLog::with_capacity(rules.max_judgements());
            update_at(&mut rules, &mut log, &map, 0.0, 1, false);
            update_at(&mut rules, &mut log, &map, 1980.0, 1, false);
            update_at(&mut rules, &mut log, &map, 1990.0, 1, true);
            assert_eq!(
                !results(&log, 1).is_empty(),
                judged,
                "circle at {circle_time}"
            );
            assert_eq!(rules.shakes().is_empty(), judged, "circle at {circle_time}");
        }
    }

    #[test]
    fn stable_slider_blocks_until_its_head_is_judged_and_then_by_its_end() {
        // The slider runs from 1000 to 2000.
        for (circle_time, judged) in [(2003, true), (2004, false)] {
            let map = map(&format!(
                "100,100,1000,2,0,L|200:100,1,100\n400,300,{circle_time},1,0\n"
            ));
            assert_eq!(map.hit_objects[0].end_time(), 2000.0);
            let mut rules = stable_rules(&map);
            let mut log = JudgementLog::with_capacity(rules.max_judgements());
            // The circle comes alive at 803.
            update_at(&mut rules, &mut log, &map, 1000.0, 0, false);
            // Before the head is judged, the circle is blocked: it shakes even this early.
            update_at(&mut rules, &mut log, &map, 1100.0, 1, true);
            assert_eq!(rules.shakes().len(), 1);
            update_at(&mut rules, &mut log, &map, 1105.0, 0, true);
            assert!(rules.live_sliders().next().unwrap().head.is_some());
            update_at(&mut rules, &mut log, &map, 1990.0, 1, true);
            assert_eq!(
                !results(&log, 1).is_empty(),
                judged,
                "circle at {circle_time}"
            );
        }
    }

    #[test]
    fn corner_radius_is_the_object_radius() {
        assert_eq!(
            OBJECT_RADIUS * 0.8 * 2.0 / 2.0 + 0.2 * OBJECT_RADIUS,
            OBJECT_RADIUS
        );
    }

    #[test]
    fn hit_area_is_a_circle_of_the_scaled_radius() {
        let c = Vec2::new(100.0, 100.0);
        assert!(hit_area_contains(c, 0.5, Vec2::new(132.0, 100.0)));
        assert!(!hit_area_contains(c, 0.5, Vec2::new(132.01, 100.0)));
        assert!(hit_area_contains(c, 0.5, Vec2::new(122.0, 122.0)));
        assert!(!hit_area_contains(c, 0.5, Vec2::new(123.0, 123.0)));
        assert!(hit_area_contains(c, 1.0, Vec2::new(100.0, 36.0)));
    }
}
