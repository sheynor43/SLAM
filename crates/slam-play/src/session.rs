//! A play from start to end: the update side runs the game clock, live input, rules, health
//! and sounds and writes a [`PlaySnapshot`]; the draw side turns the snapshot into sprites.
//!
//! The update side is lazer's `Player` for one play: pausing and resuming, failing, passing
//! to the results, restarting and quitting, driven by the global actions of
//! [`crate::hotkeys`]. No breaks overlay or results screen yet ([`PlaySession::results`]),
//! only [`PlaySnapshot::is_break_time`] for the background dim; the HUD's numbers go out in
//! [`HudValues`].

use slam_audio::{
    ClockError, GameClock, MusicSnapshot, PositionSnapshot, TrackAdjustment, TrackControl,
};
use slam_input::{InputEvent, InputKind, MouseButton};
use slam_osu::breaks::BreakTracker;
use slam_osu::control_points::{TimingPoint, active_point};
use slam_osu::hit_events::{HitErrorSummary, HitEvents};
use slam_osu::hit_windows::HitWindows;
use slam_osu::judgement::{HitResult, Judgement, JudgementLog, Statistics};
use slam_osu::lead_in::{IntroSkip, earliest_start_time, gameplay_start_time};
use slam_osu::replay::{
    ActionEvent, Actions, InputFrame, ReplayInput, ReplayRecorder, Rules, StepInput,
};
use slam_osu::rules::{OsuRules, RulesOptions};
use slam_osu::scoring::{ScoreProcessor, ScoreRank};
use slam_osu::{Beatmap, HealthProcessor, ModSet, RulesProfile, Vec2};
use slam_render::atlas::AtlasRegion;
use slam_render::image::{Image, ImageLimits, decode_image};
use slam_render::sprite::SpriteBatch;
use slam_render::upload::{
    TextureHandle, TextureKind, TextureRequests, TextureState, TextureUploads,
};
use slam_render::{Color, Extent};
use slam_skin::{
    AnimationOptions, ImageCheck, SIXTY_FRAME_TIME, Skin, SkinChain, SkinView, TextureFile,
};
use slam_ui::hud_layout::{ComponentKind, LayoutElement};

use crate::aim_error::{AimErrorRing, AimErrorTargets, outline_image};
use crate::attempt_trace::{AttemptTrace, TimedHit};
use crate::auto::{AutoInput, AutoMode};
use crate::circles::{
    CircleTextures, HitCircles, LiveCircles, OBJECT_SIZE, PieceTextures, SkinSprite,
};
use crate::colour_hit_error::{Judged, JudgedRing};
use crate::combo_burst::{ComboBurstTextures, ComboBursts};
use crate::cursor::{
    CursorFrame, CursorPath, CursorSkinConfig, CursorSources, CursorTextures, CursorView,
    ExpandTimes, ExpandTracker,
};
use crate::fail::{FailFrame, FailView, TrackEffects};
use crate::follow_points::{FollowPoints, MAX_FOLLOW_POINT_SIZE};
use crate::gameplay_sounds::{GameplaySounds, VoiceSink};
use crate::health_bar::{HealthTextures, MAX_FILL_FRAMES, MarkerTextures};
use crate::hit_error::{HitErrorRing, HitErrorTargets, MeterTextures, disc_image, gradient_image};
use crate::hotkeys::{GlobalAction, Hotkeys};
use crate::hud::{
    HudTextures, MAX_HUD_SPRITES, MAX_SKIP_FRAMES, RANK_NAMES, RANKS, SkipTextures, is_sprite,
};
use crate::input::{ClockTime, GameTime, Input, LiveInput, MAX_LIVE_STEP_EVENTS};
use crate::judgements::{
    JudgementRing, JudgementTextures, JudgementView, MAX_JUDGEMENT_FRAMES, PIECE_SLOTS, PieceKind,
    PieceSprites, PopupTargets, piece_sources,
};
use crate::key_overlay::{AutoKeys, KeyOverlayTextures, KeyValues, SLOTS};
use crate::legacy_hit_error::triangle_image;
use crate::legacy_text::{self, FontSprites};
use crate::menu_overlay::{
    GameplayMenu, MenuButton, MenuCues, MenuInfo, MenuKind, MenuSnapshot, ReplaySave, SlamMenuInfo,
    song_progress,
};
use crate::offset::{self, OffsetPanel};
use crate::playfield::PlayfieldLayout;
use crate::practice::{Practice, PracticeAction, PracticeState};
use crate::resume::ResumeView;
use crate::ripple::RippleRing;
use crate::service::{
    COUNTDOWN_IMAGES, COUNTDOWN_STEPS, ServiceState, ServiceTextures, ServiceTracker,
};
use crate::shake::ObjectShakes;
use crate::skip::Dip;
use crate::sliders::{
    AnimationSprites, BallStyle, HitSliders, LiveSliders, MAX_ANIMATION_FRAMES,
    MAX_FOLLOW_CIRCLE_AREA_SIZE, ObjectTextures, SliderBodies, SliderTextures, push_approaches,
    push_objects,
};
use crate::smoke::{SmokeEvents, SmokeFrame, SmokeTracker, SmokeView};
use crate::song_progress::ring_image;
use crate::spinners::{HitSpinners, LiveSpinners, SpinnerSpm, SpinnerTextures};
use crate::time::Offsets;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (PauseCooldownDuration)
/// Gameplay time after a pause before the next one is allowed, in milliseconds.
pub const PAUSE_COOLDOWN: f64 = 1000.0;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/FailAnimationContainer.cs (duration)
/// How long gameplay runs on after failing, in nanoseconds of real time, while the track
/// slows down to a stop ([`crate::fail`]).
pub const FAIL_ANIMATION_NS: u64 = crate::fail::FAIL_DURATION_NS;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (RESULTS_DISPLAY_DELAY)
/// How long gameplay runs on after passing before the results show, in nanoseconds of real
/// time (lazer schedules them on the player's clock, not the gameplay clock).
pub const RESULTS_DISPLAY_DELAY_NS: u64 = 1_000_000_000;

/// Gameplay time past the end of the last object the replay buffer has room for: the play
/// passes after the last object's hit window, and important frames can pile up there.
const RECORD_TAIL_MS: f64 = 30_000.0;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/UI/Cursor/OsuCursor.cs (SIZE)
/// Size of the click-to-resume cursor's hit area, in osu!pixels.
pub(crate) const RESUME_CURSOR_SIZE: f32 = 28.0;

/// Where a play is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayState {
    /// Waiting for the first output position report to start the clock.
    Waiting,
    Playing,
    /// Paused: the clock and gameplay stand still.
    Paused,
    /// Waiting for a click on the cursor where gameplay paused (lazer's `OsuResumeOverlay`).
    Resuming,
    /// Failed: gameplay runs on for the fail animation.
    Failing,
    /// Failed, and the clock stopped.
    Failed,
    /// Every judgement is in without failing (lazer's `HasPassed`): gameplay runs on until the
    /// results show, pausing is over.
    Passed,
    /// The results show: gameplay stopped, the track plays on.
    Results,
    /// The player quit: the play is over.
    Exited,
}

impl PlayState {
    /// Whether the player's cursor is drawn at the pointer (ADR-0162): gameplay takes its
    /// moves, or (waiting) will take them once the play starts.
    pub fn cursor_follows_pointer(self) -> bool {
        matches!(
            self,
            PlayState::Waiting | PlayState::Playing | PlayState::Failing | PlayState::Passed
        )
    }

    /// Whether the OS cursor should be hidden: while lazer shows the gameplay cursor (the
    /// player's, or the resume overlay's to aim at the resume target). Paused, failed and on
    /// the results the OS cursor shows where lazer shows its menu cursor (there is no menu
    /// cursor of our own yet).
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/UI/OsuResumeOverlay.cs (ProvidingUserCursor)
    pub fn hides_os_cursor(self) -> bool {
        matches!(
            self,
            PlayState::Waiting
                | PlayState::Playing
                | PlayState::Resuming
                | PlayState::Failing
                | PlayState::Passed
        )
    }
}

/// The numbers of the HUD: lazer's score processor as the HUD counters bind it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudValues {
    /// Total score with the mods' multiplier (`TotalScore`).
    pub score: i64,
    /// Accuracy, 0..=1 (`Accuracy`).
    pub accuracy: f64,
    /// Current combo (`Combo`).
    pub combo: u32,
    /// The highest combo so far (`HighestCombo`).
    pub max_combo: u32,
    /// Judgements that are hits, ignored hits aside: each flashes the health bar's marker
    /// (`HealthDisplay.onNewJudgement`).
    pub hits: u32,
    /// Judgements that are Great, Ok, Meh and Miss.
    pub counts: [u32; 4],
    /// The rank so far.
    pub rank: ScoreRank,
    /// The unstable rate; `None` before the first hit.
    pub unstable_rate: Option<f64>,
    /// The beats per minute now, at the play's rate.
    pub bpm: f64,
    /// Presses of the last second.
    pub clicks_per_second: u32,
    /// Whether every object is judged (`HasCompleted`).
    pub completed: bool,
    /// The pp so far; `None` until it is known.
    pub pp: Option<u32>,
}

/// Where the pp of a play is calculated: off the update thread ([`PlaySession::set_live_pp`]).
/// Neither call may block or allocate.
pub trait LivePp: Send + std::fmt::Debug {
    /// Something was judged in the attempt `attempt`, with `statistics` after it; `object` is
    /// the last object that has ended by then.
    fn judged(&mut self, attempt: u32, object: u32, statistics: &Statistics);
    /// Called every step: what could not be sent before goes now.
    fn retry(&mut self) {}
    /// The last pp known of the attempt `attempt`.
    fn shown(&self, attempt: u32) -> Option<u32>;
}

impl Default for HudValues {
    fn default() -> Self {
        HudValues {
            score: 0,
            accuracy: 1.0,
            combo: 0,
            max_combo: 0,
            hits: 0,
            counts: [0; 4],
            rank: ScoreRank::X,
            unstable_rate: None,
            bpm: 0.0,
            clicks_per_second: 0,
            completed: false,
            pp: None,
        }
    }
}

impl HudValues {
    /// The values of `score` now; the rest are the session's.
    pub fn of(score: &ScoreProcessor) -> HudValues {
        HudValues {
            score: score.total_score(),
            accuracy: score.accuracy(),
            combo: score.statistics().combo,
            max_combo: score.statistics().max_combo,
            hits: hits(score.statistics()),
            counts: [
                HitResult::Great,
                HitResult::Ok,
                HitResult::Meh,
                HitResult::Miss,
            ]
            .map(|r| score.statistics().count(r)),
            ..HudValues::default()
        }
    }
}

/// The object whose difficulty counts once `judgement` is made: the last one that ends no
/// later than what was judged; `ends` are the objects' end times. A part of a slider counts by
/// when it was judged.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/PerformancePointsCounter.cs (getAttributeAtTime)
fn ended_object(judgement: &Judgement, ends: &[f64]) -> u32 {
    let object = judgement.object;
    let own = ends.get(object.index as usize).copied();
    let end = match object.nested {
        Some(_) => judgement.time,
        None => own.unwrap_or(judgement.time),
    };
    // .NET's `List.BinarySearch`, step for step: objects that overlap are not in the order of
    // their ends.
    let (mut low, mut high) = (0i64, ends.len() as i64 - 1);
    while low <= high {
        let middle = low + ((high - low) >> 1);
        match ends[middle as usize].partial_cmp(&end) {
            Some(std::cmp::Ordering::Less) => low = middle + 1,
            Some(std::cmp::Ordering::Equal) => return middle as u32,
            _ => high = middle - 1,
        }
    }
    (low - 1).max(0) as u32
}

/// The most presses the clicks per second counts.
const CLICK_TIMES: usize = 64;

/// The gameplay times of the last presses.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/ClicksPerSecond/ClicksPerSecondController.cs
#[derive(Debug, Clone, Copy)]
struct ClickTimes {
    times: [f64; CLICK_TIMES],
    next: usize,
}

impl Default for ClickTimes {
    fn default() -> Self {
        ClickTimes {
            times: [f64::NEG_INFINITY; CLICK_TIMES],
            next: 0,
        }
    }
}

impl ClickTimes {
    fn push(&mut self, time: f64) {
        self.times[self.next] = time;
        self.next = (self.next + 1) % CLICK_TIMES;
    }

    /// The presses of the second of real time before `now` at gameplay `rate`.
    fn count(&self, now: f64, rate: f64) -> u32 {
        let earliest = now - 1000.0 * rate;
        let valid = |t: &&f64| **t >= earliest && **t <= now;
        self.times.iter().filter(valid).count() as u32
    }
}

/// The judgements of `statistics` that are hits, ignored hits aside.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/HealthDisplay.cs (onNewJudgement)
fn hits(statistics: &Statistics) -> u32 {
    HitResult::ALL
        .iter()
        .filter(|r| r.is_hit() && **r != HitResult::IgnoreHit)
        .map(|r| statistics.count(*r))
        .sum()
}

/// What a finished attempt's replay is made of: its input frames and final score. A passed
/// attempt is taken out of the session as it passes (lazer imports the score on
/// completion), a failed one when the fail menu's button saves it (ADR-0084).
#[derive(Debug)]
pub struct FinishedAttempt {
    recorder: ReplayRecorder,
    mods: ModSet,
    profile: RulesProfile,
    score: i64,
    score_without_mods: i64,
    accuracy: f64,
    rank: ScoreRank,
    statistics: Statistics,
    maximum_statistics: Statistics,
    trace: AttemptTrace,
    health_graph: crate::health_graph::HealthGraph,
    miss_progress: [u64; 2],
    hit_windows: HitWindows,
    key_counts: [u32; SLOTS],
    practised: bool,
}

impl FinishedAttempt {
    /// An attempt slot recording into `recorder`, filled when an attempt passes or its fail
    /// is saved.
    fn spare(
        recorder: ReplayRecorder,
        mods: ModSet,
        profile: RulesProfile,
        trace: AttemptTrace,
        health_graph: crate::health_graph::HealthGraph,
        hit_windows: HitWindows,
    ) -> FinishedAttempt {
        FinishedAttempt {
            recorder,
            mods,
            profile,
            score: 0,
            score_without_mods: 0,
            accuracy: 1.0,
            rank: ScoreRank::F,
            statistics: Statistics::default(),
            maximum_statistics: Statistics::default(),
            trace,
            health_graph,
            miss_progress: [0; 2],
            hit_windows,
            key_counts: [0; SLOTS],
            practised: false,
        }
    }

    /// Whether it was practice: for the results only, nothing of it is saved.
    pub fn practised(&self) -> bool {
        self.practised
    }

    /// The attempt's input as replay frames; `None` if the recording overflowed its buffer.
    pub fn frames(&self) -> Option<&[InputFrame]> {
        (!self.recorder.overflowed()).then(|| self.recorder.frames())
    }

    /// The mods played with (their settings; state such as Easy's lives used is not kept).
    pub fn mods(&self) -> &ModSet {
        &self.mods
    }

    /// The rules profile played by.
    pub fn profile(&self) -> RulesProfile {
        self.profile
    }

    /// Total score with the mods' multiplier.
    pub fn score(&self) -> i64 {
        self.score
    }

    /// Total score without the mods' multiplier.
    pub fn score_without_mods(&self) -> i64 {
        self.score_without_mods
    }

    /// Accuracy, 0..=1.
    pub fn accuracy(&self) -> f64 {
        self.accuracy
    }

    pub fn rank(&self) -> ScoreRank {
        self.rank
    }

    /// Counts per result and the highest combo.
    pub fn statistics(&self) -> &Statistics {
        &self.statistics
    }

    /// The counts and combo of a perfect play.
    pub fn maximum_statistics(&self) -> &Statistics {
        &self.maximum_statistics
    }

    /// Hits contributing to the timing statistics, in judgement order.
    pub fn timed_hits(&self) -> &[TimedHit] {
        &self.trace.hits
    }

    /// The first counted misses, up to [`crate::MAX_MISSES`].
    pub fn misses(&self) -> &[Judgement] {
        &self.trace.misses
    }

    /// The completed attempt's health graph.
    pub fn health_graph(&self) -> &crate::health_graph::HealthGraph {
        &self.health_graph
    }

    /// All counted misses, in percent bins of playable time (0..=100).
    pub fn miss_progress(&self) -> [u64; 2] {
        self.miss_progress
    }

    /// The actual hit windows used by the rules.
    pub fn hit_windows(&self) -> HitWindows {
        self.hit_windows
    }

    /// Presses counted by the gameplay key overlay (stable's four, then lazer's three).
    pub fn key_counts(&self) -> [u32; SLOTS] {
        self.key_counts
    }

    /// Combo resets from a nonzero combo.
    pub fn combo_breaks(&self) -> u32 {
        self.trace.combo_breaks
    }

    /// Missed slider tails.
    pub fn slider_ends_missed(&self) -> u32 {
        self.trace.slider_ends_missed
    }

    /// Percent bins of missed combo-bearing slider parts (large ticks).
    pub fn slider_break_progress(&self) -> [u64; 2] {
        self.trace.slider_break_progress
    }
}

/// The final score of a passed play, for the results.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayResults {
    /// Total score with the mods' multiplier.
    pub score: i64,
    /// Total score without the mods' multiplier.
    pub score_without_mods: i64,
    /// Accuracy, 0..=1.
    pub accuracy: f64,
    pub rank: ScoreRank,
    /// Counts per result and the highest combo.
    pub statistics: Statistics,
    /// The counts and combo of a perfect play, to show only the results the beatmap has.
    pub maximum_statistics: Statistics,
    /// Unstable rate and average and median hit error (ADR-0074).
    pub hit_errors: HitErrorSummary,
}

/// What the draw side needs of one update tick. Fixed size, copied into a buffer slot with
/// `clone_from` without allocations.
#[derive(Debug, Clone)]
pub struct PlaySnapshot {
    pub state: PlayState,
    /// Game time of the tick, in milliseconds.
    pub time: f64,
    /// The tick's clock, to place a frame between ticks. `None` while waiting.
    pub clock: Option<ClockTime>,
    /// Cursor position in osu!pixels.
    pub cursor: Vec2,
    /// Whether the player moves the cursor now, so a frame may draw it at the pointer's
    /// freshest position instead of [`cursor`](Self::cursor) (ADR-0162): no mod moves it,
    /// input is not suspended, and the play waits, runs, fails or has passed.
    pub cursor_live: bool,
    /// The cursor positions gameplay took, for the trail (ADR-0042).
    pub cursor_path: CursorPath,
    /// When the cursor last expanded and contracted.
    pub cursor_expand: ExpandTimes,
    /// The smoke key's presses and releases (ADR-0159).
    pub smoke: SmokeEvents,
    /// The presses that leave ripples (ADR-0159).
    pub ripples: RippleRing,
    /// Recent combo milestones and their attempt-wide sequence (ADR-0251).
    pub combo_bursts: ComboBursts,
    /// The judgements that show popups (ADR-0043).
    pub judgements: JudgementRing,
    /// The judgements the hit error meter shows.
    pub hit_errors: HitErrorRing,
    /// Where the circles were hit, for the aim meter.
    pub aim_errors: AimErrorRing,
    /// The scored judgements, for the colour meter.
    pub judged: JudgedRing,
    /// The practice and its bar (ADR-0262).
    pub practice: PracticeState,
    /// Whether the intro can be skipped now.
    pub skip_available: bool,
    /// Engine time the player's skip was pressed while its dip runs (ADR-0160).
    pub skip_dip_ns: Option<u64>,
    /// How much of the skip period is left, 1 to 0 (lazer's bar).
    pub skip_progress: f32,
    /// Whether the pointer is over the skip button.
    pub skip_hover: bool,
    /// Whether gameplay is in a break (lazer's `IsBreakTime`): the background dims less.
    pub is_break_time: bool,
    /// Kiai, with a kiai slider or spinner tracked: the kiai particles spew.
    pub kiai_tracking: bool,
    /// The left and right buttons held: where the break particles go.
    pub buttons: [bool; 2],
    /// Health, 0..=1.
    pub health: f64,
    pub hud: HudValues,
    /// The key overlay's keys (ADR-0113).
    pub keys: KeyValues,
    /// Where to click to resume, in osu!pixels ([`PlayState::Resuming`]).
    pub resume_target: Vec2,
    /// The cursor the window has while gameplay's stands still, in osu!pixels: the resume
    /// overlay's own cursor ([`PlayState::Resuming`]).
    pub resume_cursor: Vec2,
    /// The positions of `resume_cursor`, for its trail.
    pub resume_cursor_path: CursorPath,
    /// Times the play went into [`PlayState::Resuming`]: each has a new cursor.
    pub resumes: u32,
    /// How far quick retry is held, 0..=1.
    pub retry_progress: f32,
    /// Engine time of the last restart while the restart animation is on (ADR-0164): the
    /// new play shows from under black.
    pub restart_ns: Option<u64>,
    /// Whether the restart animation is on: the hold of quick retry darkens the screen.
    pub restart_animation: bool,
    /// How far quick exit is held, 0..=1.
    pub exit_progress: f32,
    /// Times the play was restarted.
    pub restarts: u32,
    /// The countdown, warning arrows and section pass or fail (ADR-0140).
    pub service: ServiceState,
    /// The pause or fail menu.
    pub menu: MenuSnapshot,
    /// The interface sounds the menu asked for this tick (ADR-0157).
    pub menu_cues: MenuCues,
    /// When the play failed: the fail animation runs from then on.
    pub fail: Option<FailView>,
    /// The beatmap offset and its panel.
    pub offset_panel: OffsetPanel,
    pub circles: LiveCircles,
    pub sliders: LiveSliders,
    pub spinners: LiveSpinners,
    /// The circles and sliders shaking after blocked presses.
    pub shakes: ObjectShakes,
}

impl Default for PlaySnapshot {
    fn default() -> Self {
        PlaySnapshot {
            state: PlayState::Waiting,
            time: 0.0,
            clock: None,
            cursor: Vec2::ZERO,
            cursor_live: false,
            cursor_path: CursorPath::default(),
            cursor_expand: ExpandTimes::default(),
            smoke: SmokeEvents::default(),
            ripples: RippleRing::default(),
            combo_bursts: ComboBursts::default(),
            judgements: JudgementRing::default(),
            hit_errors: HitErrorRing::default(),
            aim_errors: AimErrorRing::default(),
            judged: JudgedRing::default(),
            practice: PracticeState::default(),
            skip_available: false,
            skip_dip_ns: None,
            skip_progress: 0.0,
            skip_hover: false,
            // Lazer's `BreakTracker` starts in a break.
            is_break_time: true,
            kiai_tracking: false,
            buttons: [false; 2],
            health: 1.0,
            service: ServiceState::default(),
            hud: HudValues::default(),
            keys: KeyValues::default(),
            resume_target: Vec2::ZERO,
            resume_cursor: Vec2::ZERO,
            resume_cursor_path: CursorPath::default(),
            resumes: 0,
            retry_progress: 0.0,
            restart_ns: None,
            restart_animation: true,
            exit_progress: 0.0,
            restarts: 0,
            menu: MenuSnapshot::default(),
            menu_cues: MenuCues::default(),
            fail: None,
            offset_panel: OffsetPanel::default(),
            circles: LiveCircles::new(),
            sliders: LiveSliders::new(),
            spinners: LiveSpinners::new(),
            shakes: ObjectShakes::default(),
        }
    }
}

impl PlaySnapshot {
    /// Game time at engine time `now_ns` (a frame): the clock's time, not before the tick's.
    pub fn time_at(&self, now_ns: u64) -> f64 {
        self.clock
            .map_or(self.time, |clock| clock.game_time(now_ns).max(self.time))
    }
}

/// Where the session is; [`PlayState`] without the derived states.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Playing,
    Paused,
    Resuming,
    Failing { until_ns: u64 },
    Failed,
    Passed { results_at_ns: u64 },
    Results,
    Exited,
}

/// The state a restart goes back to.
#[derive(Debug)]
struct Initial {
    rules: OsuRules,
    health: HealthProcessor,
    score: ScoreProcessor,
    mods: ModSet,
    skip: IntroSkip,
}

/// The timed hits an attempt needs for its offset to be matched, as lazer's
/// `BeatmapOffsetControl`.
pub const TIMED_HITS: usize = 50;
/// Practice from a fail starts this long before it, ms.
const PRACTICE_LEAD_MS: f64 = 2_500.0;

/// The skips of `beatmap`'s breaks: as the intro's, to a second before the next object
/// starts to show. One too short for that is not offered. A file may put a break anywhere,
/// over objects too: the skip goes by the objects, from where the last one before it can
/// no longer be judged, never past one that is still to come.
fn break_skips(beatmap: &Beatmap) -> Vec<(f64, f64, IntroSkip)> {
    let mut skips: Vec<_> = beatmap
        .breaks
        .iter()
        .filter(|b| b.end - b.start >= slam_osu::breaks::MIN_BREAK_DURATION)
        .filter_map(|b| {
            let objects = &beatmap.hit_objects;
            let next = objects.iter().find(|o| o.start_time > b.start)?;
            let judged = objects
                .iter()
                .filter(|o| o.start_time <= b.start)
                .map(|o| o.end_time() + slam_osu::hit_windows::MISS_WINDOW)
                .fold(b.start, f64::max);
            let shows = next.start_time - next.defaults.time_preempt;
            let skip = IntroSkip::new(shows, judged, judged);
            (next.start_time > judged).then_some((judged, next.start_time, skip))
        })
        .collect();
    skips.sort_by(|a, b| a.0.total_cmp(&b.0));
    skips
}

/// The update side of a play.
#[derive(Debug)]
pub struct PlaySession {
    /// The rules profile, fixed for the play (ADR-0150).
    profile: RulesProfile,
    clock: GameClock,
    offsets: Offsets,
    start_time: f64,
    /// Lazer's `GameplayStartTime`: the offset can change for a while after it.
    gameplay_start_time: f64,
    /// Health over the playable time, for the results (ADR-0161).
    health_graph: crate::health_graph::HealthGraph,
    /// Whether hotkeys may change the beatmap offset (not in a replay).
    offset_adjustable: bool,
    offset_panel: OffsetPanel,
    breaks: BreakTracker,
    /// The countdown, warning arrows and section pass or fail, and their state after the
    /// last step.
    service: ServiceTracker,
    service_state: ServiceState,
    skip: IntroSkip,
    /// Each break of the beatmap with its skip, in order, and whether they are offered.
    break_skips: Vec<(f64, f64, IntroSkip)>,
    skip_breaks: bool,
    /// The skip button's layout element and `play-skip` frame size (ADR-0141); `None`: only
    /// the skip keys skip.
    skip_button: Option<(LayoutElement, Option<[f32; 2]>)>,
    /// How the skip button looks: lazer's band takes clicks where the layout does not say
    /// (ADR-0160).
    skip_style: crate::skip::SkipStyle,
    /// The mouse's last position in window points, from the events.
    pointer: Option<Vec2>,
    /// Skip the intro as soon as it can be (a quick restart).
    auto_skip: bool,
    /// A seek the clock still has to take; retried every tick until it does.
    pending_seek: Option<f64>,
    /// The player's skip under way: the picture and music dip around its seek (ADR-0160).
    skip_dip: Option<Dip>,
    /// A fade of the track that did not queue, tried again each tick: the volume must not
    /// stay down (ADR-0160).
    pending_fade: Option<(f32, u64)>,
    /// Whether the clock should run; commands that fail are retried every tick.
    run: bool,
    started: bool,
    phase: Phase,
    input: LiveInput,
    /// The input of an automation mod, if one is on (ADR-0153).
    auto: Option<Box<AutoInput>>,
    hotkeys: Hotkeys,
    rules: OsuRules,
    /// The spins per minute of the alive spinners, counted after each step.
    spm: SpinnerSpm,
    /// The cursor's expansion by the left and right buttons.
    expand: ExpandTracker,
    /// The restart animation and sound are on (ADR-0164).
    restart_animation: bool,
    /// Engine time of the last restart with the animation on.
    restart_ns: Option<u64>,
    /// A quick retry restarted the play while its key is still held: the clock and input
    /// wait, under the black, until the key is released (ADR-0246).
    held_restart: bool,
    /// Which objects are kiai ones, and the kiai sections, for the cursor particles.
    kiai: KiaiObjects,
    smoke: SmokeTracker,
    ripples: RippleRing,
    log: JudgementLog,
    /// Which judgements show popups.
    popup_targets: PopupTargets,
    /// The judgements that showed popups, for the draw side; kept across restarts.
    popups: JudgementRing,
    /// The objects shaking after blocked presses.
    shakes: ObjectShakes,
    /// Judgements of the log looked at for popups.
    popups_seen: usize,
    /// Which judgements the hit error meter shows.
    hit_error_targets: HitErrorTargets,
    /// The judgements the meter showed, for the draw side; kept across restarts.
    hit_errors: HitErrorRing,
    aim_targets: AimErrorTargets,
    judged: JudgedRing,
    aim_errors: AimErrorRing,
    /// The hit errors the play counts, for the results (ADR-0074).
    hit_events: HitEvents,
    attempt_trace: AttemptTrace,
    health: HealthProcessor,
    score: ScoreProcessor,
    /// The mods' state for the health processor (lives of Easy).
    mods: ModSet,
    /// Judgements of the log the health and score processors took.
    applied: usize,
    /// Judgements made before failing: those that count.
    failed_at: Option<usize>,
    sounds: GameplaySounds,
    /// Gameplay time of the last pause.
    last_pause_time: Option<f64>,
    resume_target: Vec2,
    /// Times the play went into resuming.
    resumes: u32,
    /// Time of the last gameplay step: lazer's gameplay clock time, which stands still
    /// while paused and seeking.
    last_time: f64,
    /// A mod restarts the play on failing: at the end of the tick.
    restart_on_fail: bool,
    /// Every judgement is in without failing (lazer's `HasPassed`); stays after quitting.
    passed: bool,
    restarts: u32,
    /// The overlay keys' presses counted this attempt, and the presses of the input seen.
    key_counts: [u32; SLOTS],
    key_presses_seen: [u32; SLOTS],
    auto_keys: AutoKeys,
    /// When the objects end, for the live pp.
    ends: Vec<f64>,
    /// The last presses, for the clicks per second.
    clicks: ClickTimes,
    live_pp: Option<Box<dyn LivePp>>,
    /// The beatmap's timing points and the play's rate, for the BPM.
    timing: Box<[TimingPoint]>,
    rate: f64,
    /// The pause or fail menu.
    menu: GameplayMenu,
    /// Percent bins of counted misses, used by the pause progress bar.
    menu_miss_progress: [u64; 2],
    /// The menu's retry was pressed: the play restarts at the end of the tick.
    menu_restart: bool,
    /// Start of the first object and the latest end of an object, for the song progress.
    playable: (f64, f64),
    initial: Initial,
    /// Clock commands that failed (queue full); retried on the next tick.
    clock_errors: u64,
    /// What the track should sound like, and what it was last given (`None` before the
    /// first tick: the previous play may have left it failing).
    track_effects: TrackEffects,
    applied_effects: Option<TrackEffects>,
    /// The rate mods' speed (ADR-0055): the clock's rate, the track's tempo and its
    /// frequency, set once the clock takes commands.
    speed: Speed,
    speed_set: bool,
    /// Practice under way (ADR-0262), whether it may start at all, and where it is to go.
    practice: Option<Practice>,
    /// Practice was used since the last restart: the attempt's hit errors tell nothing.
    practised: bool,
    /// The hit errors of the last attempt long enough to judge the timing by that this play
    /// started over from, and its beatmap offset.
    timed: Option<(HitErrorSummary, f64)>,
    practice_allowed: bool,
    practice_seek: Option<f64>,
    /// Practice ends with this tick, as the play starts over: what is played until then is
    /// still practice.
    practice_ending: bool,
    /// How many of `restarts` were practice going somewhere, not tries.
    practice_seeks: u32,
    /// When the play failed.
    fail: Option<FailView>,
    /// The play's input as replay frames, until it passes or its fail is saved.
    recorder: ReplayRecorder,
    /// The slot a finished attempt's frames and score move to, made ahead with its own
    /// recorder to swap in; `None` once taken, until the next restart makes another.
    spare_attempt: Option<Box<FinishedAttempt>>,
    /// The attempt that passed or whose fail was saved, until
    /// [`PlaySession::take_finished_attempt`].
    finished_attempt: Option<Box<FinishedAttempt>>,
    /// The fail menu's button saved this attempt's replay.
    failed_replay_saved: bool,
}

/// How fast a play runs: lazer's track adjustments from the rate mods.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Speed {
    /// The gameplay clock's rate (lazer's `GetTrueGameplayRate`).
    rate: f64,
    /// The track's tempo, pitch kept.
    tempo: f64,
    /// The track's frequency, with the pitch.
    frequency: f64,
}

impl Speed {
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModRateAdjust.cs (ApplyToTrack)
    fn of(mods: &ModSet) -> Speed {
        let (tempo, frequency) = crate::fail::mod_track_speed(mods);
        Speed {
            rate: mods.true_gameplay_rate(),
            tempo,
            frequency,
        }
    }
}

/// A blank event, to fill copies of a step's events.
const NO_EVENT: ActionEvent = ActionEvent {
    time: 0.0,
    position: Vec2::ZERO,
    action: Actions::NONE,
    pressed: false,
};

impl PlaySession {
    /// A play of `beatmap` (with `mods` applied) by the rules of `profile` on the track
    /// `track` controls. `mods` must be ones `profile` offers
    /// ([`RulesProfile::offered_mods`]). Call it off the hot paths.
    ///
    /// The stable profile has stable's note lock, timing, sliders, spinners
    /// ([`OsuRules::for_profile`]) and health ([`HealthProcessor::for_profile`]); the score
    /// shown still follows lazer's rules until that part of the stable rules lands (ADR-0150).
    pub fn new(
        beatmap: &Beatmap,
        mods: &ModSet,
        profile: RulesProfile,
        track: &impl TrackControl,
        input: LiveInput,
        sounds: GameplaySounds,
        offsets: Offsets,
    ) -> PlaySession {
        debug_assert_eq!(
            profile.offered_mods(mods),
            *mods,
            "mods the profile does not offer"
        );
        let rules = OsuRules::for_profile(beatmap, mods, profile);
        let log = JudgementLog::with_capacity(rules.max_judgements());
        let health = HealthProcessor::for_profile(beatmap, mods, profile);
        let score = ScoreProcessor::for_profile(beatmap, mods, profile);
        // A play whose rules judge fewer times than the simulated perfect play never passes.
        debug_assert_eq!(
            score.max_hits(),
            rules.max_judgements(),
            "judgement counts differ"
        );
        // No storyboards yet.
        let start_time = earliest_start_time(beatmap, None);
        let gameplay_start_time = gameplay_start_time(beatmap);
        // The skip overlay appears with the clock at the start.
        let skip = IntroSkip::new(gameplay_start_time, start_time, start_time);
        let breaks = BreakTracker::new(&beatmap.breaks, gameplay_start_time);
        let break_skips = break_skips(beatmap);
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Beatmaps/IBeatmap.cs (CalculatePlayableBounds)
        let playable = match beatmap.hit_objects.first() {
            Some(first) => (
                first.start_time,
                beatmap
                    .hit_objects
                    .iter()
                    .map(|object| object.end_time())
                    .fold(f64::NEG_INFINITY, f64::max),
            ),
            None => (0.0, 0.0),
        };
        let speed = Speed::of(mods);
        // Room for frames from the start to past the last object, where the play passes.
        let recorder = ReplayRecorder::new(
            playable.1 - start_time + RECORD_TAIL_MS,
            speed.rate,
            rules.max_judgements(),
        );
        // Stable's spinners count rotation on input frames: the replay keeps exactly those.
        let recorder = match profile {
            RulesProfile::Lazer => recorder,
            RulesProfile::Stable => recorder.input_frames_only(),
        };
        let attempt_trace = AttemptTrace::new(beatmap.hit_objects.len());
        let health_graph = crate::health_graph::HealthGraph::new(playable.0, playable.1);
        let spare_attempt = FinishedAttempt::spare(
            recorder.spare(),
            mods.clone(),
            profile,
            attempt_trace.spare(),
            health_graph.clone(),
            *rules.hit_windows(),
        );
        PlaySession {
            profile,
            clock: GameClock::new(track),
            offsets,
            start_time,
            gameplay_start_time,
            health_graph,
            offset_adjustable: true,
            offset_panel: OffsetPanel::new(offsets.beatmap_ms),
            breaks,
            service: ServiceTracker::new(beatmap, start_time),
            service_state: ServiceState::default(),
            skip,
            break_skips,
            skip_breaks: false,
            practice: None,
            practised: false,
            timed: None,
            practice_allowed: false,
            practice_seek: None,
            practice_ending: false,
            practice_seeks: 0,
            skip_button: None,
            pointer: None,
            auto_skip: false,
            pending_seek: None,
            skip_dip: None,
            pending_fade: None,
            skip_style: crate::skip::SkipStyle::default(),
            run: false,
            started: false,
            phase: Phase::Playing,
            input,
            auto: AutoInput::for_play(beatmap, mods).map(Box::new),
            hotkeys: Hotkeys::default(),
            initial: Initial {
                rules: rules.clone(),
                health: health.clone(),
                score: score.clone(),
                mods: mods.clone(),
                skip,
            },
            rules,
            spm: SpinnerSpm::new(beatmap),
            expand: ExpandTracker::default(),
            restart_animation: true,
            restart_ns: None,
            held_restart: false,
            kiai: KiaiObjects::new(beatmap),
            smoke: SmokeTracker::default(),
            ripples: RippleRing::default(),
            log,
            popup_targets: PopupTargets::new(beatmap, mods),
            popups: JudgementRing::default(),
            shakes: ObjectShakes::default(),
            popups_seen: 0,
            hit_error_targets: HitErrorTargets::new(beatmap),
            aim_targets: AimErrorTargets::new(beatmap),
            hit_errors: HitErrorRing::default(),
            aim_errors: AimErrorRing::default(),
            judged: JudgedRing::default(),
            hit_events: HitEvents::new(beatmap, mods.true_gameplay_rate()),
            attempt_trace,
            health,
            score,
            mods: mods.clone(),
            applied: 0,
            failed_at: None,
            sounds,
            last_pause_time: None,
            resume_target: Vec2::ZERO,
            resumes: 0,
            last_time: start_time,
            restart_on_fail: false,
            passed: false,
            restarts: 0,
            key_counts: [0; SLOTS],
            key_presses_seen: [0; SLOTS],
            auto_keys: AutoKeys::default(),
            ends: beatmap.hit_objects.iter().map(|o| o.end_time()).collect(),
            clicks: ClickTimes::default(),
            live_pp: None,
            timing: beatmap.control_points.timing_points().into(),
            rate: mods.true_gameplay_rate(),
            menu: GameplayMenu::default(),
            menu_miss_progress: [0; 2],
            menu_restart: false,
            playable,
            clock_errors: 0,
            track_effects: TrackEffects::Neutral,
            applied_effects: None,
            speed,
            speed_set: false,
            fail: None,
            spare_attempt: Some(Box::new(spare_attempt)),
            finished_attempt: None,
            failed_replay_saved: false,
            recorder,
        }
    }

    /// The sounds the session was made with, for another one of the same beatmap.
    pub fn into_sounds(self) -> GameplaySounds {
        self.sounds
    }

    /// Plays `frames` back instead of the player's input: the session becomes a replay of
    /// the play they recorded, for the results screen's miss preview (ADR-0249). Call it
    /// before the first tick, off the hot paths.
    pub fn play_replay(&mut self, frames: ReplayInput) {
        self.auto = Some(Box::new(AutoInput::replay(frames)));
    }

    /// Lays the pause and fail menus out at the pause menu's scale (ADR-0122).
    pub fn set_menu_scale(&mut self, ui_scale: f32) {
        self.menu.set_ui_scale(ui_scale);
    }

    /// Draws the pause and fail menus in `style`, SLAM's in `scheme`'s colours, stable's
    /// with buttons of the display sizes `stable` (ADR-0122).
    pub fn set_menu_style(
        &mut self,
        style: crate::menu_overlay::MenuStyle,
        scheme: slam_ui::theme::ColourScheme,
        stable: [[f32; 2]; 3],
    ) {
        self.menu.set_style(style, scheme, stable);
    }

    /// Places the pause and fail menus' parts as the active HUD layout's `pause` section
    /// says (ADR-0199).
    pub fn set_menu_placement(&mut self, placement: crate::menu_overlay::MenuPlacement) {
        self.menu.set_placement(placement);
    }

    /// Applies animation and hotkey-hint preferences to the gameplay menus.
    pub fn set_menu_motion(&mut self, theme: &slam_ui::theme::Theme) {
        self.menu.set_motion(theme);
    }

    /// Turns the menus' glow and sheen on or off (ADR-0123).
    pub fn set_menu_effects(&mut self, effects: bool) {
        self.menu.set_effects(effects);
    }

    /// Turns the restart animation and sound on or off (`gameplay.restart_animation`,
    /// ADR-0164).
    pub fn set_restart_animation(&mut self, on: bool) {
        self.restart_animation = on;
        if !on {
            self.restart_ns = None;
        }
    }

    /// The rules profile of the play, fixed when it was made.
    pub fn profile(&self) -> RulesProfile {
        self.profile
    }

    /// The options the play's rules judge by: those of its profile and mods
    /// ([`RulesOptions::for_profile`]).
    pub fn rules_options(&self) -> RulesOptions {
        self.rules.options()
    }

    /// Game time the clock starts at: 0, or earlier for the first object's fade-in and the
    /// beatmap's lead-in ([`earliest_start_time`]).
    pub fn start_time(&self) -> f64 {
        self.start_time
    }

    pub fn log(&self) -> &JudgementLog {
        &self.log
    }

    /// The judgements that count: all of them, or those made before failing (lazer's score
    /// processor ignores judgements after a fail).
    pub fn counted_judgements(&self) -> usize {
        self.failed_at.unwrap_or(self.log.events().len())
    }

    pub fn health(&self) -> &HealthProcessor {
        &self.health
    }

    pub fn score(&self) -> &ScoreProcessor {
        &self.score
    }

    /// The mods the play started with.
    pub fn mods(&self) -> &ModSet {
        &self.initial.mods
    }

    pub fn input(&self) -> &LiveInput {
        &self.input
    }

    /// Times the play was restarted.
    pub fn restarts(&self) -> u32 {
        self.restarts
    }

    /// Whether the play passed: its results wait to show, show, or were left.
    pub fn passed(&self) -> bool {
        self.passed
    }

    /// The final score once the play passed: while the results wait to show, show, and
    /// after quitting them.
    pub fn results(&self) -> Option<PlayResults> {
        self.passed.then(|| PlayResults {
            score: self.score.total_score(),
            score_without_mods: self.score.total_score_without_mods(),
            accuracy: self.score.accuracy(),
            rank: self.score.rank(&self.initial.mods),
            statistics: *self.score.statistics(),
            maximum_statistics: *self.score.maximum_statistics(),
            hit_errors: self.hit_events.summary(),
        })
    }

    /// The health over the playable time of the attempt, for the results' graph
    /// (ADR-0161). Allocates.
    pub fn health_curve(&self) -> Vec<f32> {
        self.health_graph.curve()
    }

    /// The hit offsets of the attempt in judgement order, ms, negative when early.
    pub fn hit_offsets(&self) -> &[f64] {
        self.hit_events.offsets()
    }

    /// Whether the attempt is practice.
    pub fn practised(&self) -> bool {
        self.practised
    }

    /// The hit errors the beatmap's offset can be matched to, with the offset they were made
    /// at: this attempt's, or with under [`TIMED_HITS`] hits those of the last one longer than
    /// that. Practice does not count. Allocates for the median.
    pub fn timing(&self) -> Option<(HitErrorSummary, f64)> {
        let now = (!self.practised)
            .then(|| self.hit_events.summary())
            .filter(|errors| errors.hits >= TIMED_HITS);
        now.map(|errors| (errors, self.offsets.beatmap_ms))
            .or(self.timed)
    }

    /// The hit error statistics of the attempt so far, passed or not. Allocates for the
    /// median.
    pub fn hit_error_summary(&self) -> HitErrorSummary {
        self.hit_events.summary()
    }

    /// The attempt that passed, or whose fail the fail menu saved, once: its replay is saved
    /// right away, so that quitting before the results or retrying loses nothing. Without
    /// allocating.
    pub fn take_finished_attempt(&mut self) -> Option<Box<FinishedAttempt>> {
        self.finished_attempt.take()
    }

    /// Whether the player quit.
    pub fn has_exited(&self) -> bool {
        self.phase == Phase::Exited
    }

    /// Clock commands that failed and were retried.
    pub fn clock_errors(&self) -> u64 {
        self.clock_errors
    }

    /// The beatmap offset, milliseconds: as the play started, or as hotkeys changed it.
    pub fn beatmap_offset(&self) -> f64 {
        self.offsets.beatmap_ms
    }

    /// Whether hotkeys may change the beatmap offset; they may unless turned off (a
    /// replay, which lazer plays without the offset control).
    pub fn set_offset_adjustable(&mut self, adjustable: bool) {
        self.offset_adjustable = adjustable;
    }

    /// Changes the playfield layout of the input (the window was resized).
    pub fn set_layout(&mut self, layout: PlayfieldLayout) {
        self.input.set_layout(layout);
    }

    /// One update tick at engine time `now_ns` with the tick's input `events` and the latest
    /// reads of the output and music positions. Overwrites all of `snapshot`.
    ///
    /// Allocation-free, except on a restart, which builds the play anew as lazer loads a new
    /// player.
    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        now_ns: u64,
        events: &[InputEvent],
        output: Option<PositionSnapshot>,
        music: Option<MusicSnapshot>,
        track: &mut impl TrackControl,
        sink: &mut impl VoiceSink,
        snapshot: &mut PlaySnapshot,
    ) {
        let clock = self.clock.update(now_ns, output, music);
        let clock = match clock {
            Some(clock) if self.started => clock,
            Some(_) => {
                // The first tick with a position: the clock can take commands. Input before
                // the play starts is dropped.
                self.pending_seek = Some(self.start_time);
                self.run = true;
                match self.sync_clock(now_ns, track) {
                    Ok(()) => self.started = true,
                    Err(_) => self.clock_errors += 1,
                }
                self.sync_track(track);
                return self.waiting(events, sink, snapshot);
            }
            None => return self.waiting(events, sink, snapshot),
        };

        let mut time = ClockTime {
            clock,
            offsets: self.offsets,
        };
        // A seek in the track is heard one output latency later; until then time is the old
        // position, which must not reach the rules (a restart would miss every object).
        let seeking = self.clock.is_seeking() || self.pending_seek.is_some();

        // Global actions take effect between the events around them: the events before go
        // to gameplay (or are followed while it is suspended), those after see the new state.
        let mut skip_requested = false;
        let mut from = 0;
        for (index, event) in events.iter().enumerate() {
            // Global bindings see mouse buttons even when gameplay ignores them: lazer's
            // prioritised `GlobalActionContainer` gets them before `RulesetInputManager`.
            let action = self.hotkeys.on_event(event);
            self.menu.follow_pointer(event);
            if let Some(practice) = &mut self.practice {
                practice.follow_modifiers(event);
            }
            if let InputKind::MouseMove { x, y } = event.kind {
                self.pointer = Some(Vec2::new(x, y));
            }
            if self.input.is_suspended() {
                let target = self.resume_target;
                let resuming = self.phase == Phase::Resuming;
                let resumed = self
                    .input
                    .follow_suspended(std::slice::from_ref(event), |actions, at| {
                        resuming
                            && (actions.contains(Actions::LEFT) || actions.contains(Actions::RIGHT))
                            && hovers(target, at)
                    })
                    .is_some();
                from = index + 1;
                if resumed {
                    self.complete_resume();
                    continue;
                }
            }
            // Practice's bar and keys, over the pause menu too.
            if self.takes_practice(event) {
                if self.in_gameplay() {
                    self.step(&events[from..index], now_ns, &time, seeking, sink);
                }
                from = index + 1;
                continue;
            }
            // The menu shows only while gameplay is suspended; what it takes reaches
            // nothing else (Space selects there rather than skipping).
            let key = self.hotkeys.menu_key(event);
            let size = self.input.layout().window_size();
            let (clicked, taken) = self.menu.on_event(event, key, size);
            if let Some(button) = clicked {
                self.press_menu(button, event.time_ns, sink);
            }
            if taken {
                continue;
            }
            // A press of the skip button keeps whatever global action its key also has.
            if self.presses_skip_button(event) {
                skip_requested = true;
            }
            match action {
                Some(GlobalAction::Back | GlobalAction::PauseGameplay) => {
                    if self.in_gameplay() {
                        self.step(&events[from..index], now_ns, &time, seeking, sink);
                        from = index + 1;
                    }
                    self.back(event.time_ns, sink);
                }
                Some(GlobalAction::SkipCutscene) => skip_requested = true,
                // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/OsuGame.cs (OnPressed)
                Some(GlobalAction::ToggleGameplayMouseButtons) => {
                    if self.in_gameplay() {
                        self.step(&events[from..index], now_ns, &time, seeking, sink);
                        from = index + 1;
                    }
                    let disabled = self.input.mouse_buttons_disabled();
                    self.input.set_mouse_buttons_disabled(!disabled);
                }
                // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/PlayerSettings/BeatmapOffsetControl.cs (OnPressed)
                Some(action @ (GlobalAction::IncreaseOffset | GlobalAction::DecreaseOffset)) => {
                    // Paused, resuming and after the play the gameplay clock is stopped. Without
                    // the control (a replay) the key is not taken, as lazer has nothing to
                    // take it; with it, the key is taken even when the offset cannot change.
                    if !self.offset_adjustable || !self.in_gameplay() {
                        continue;
                    }
                    // The events before play at the old offset, those after at the new.
                    self.step(&events[from..index], now_ns, &time, seeking, sink);
                    from = index + 1;
                    // Lazer checks the clock of the previous frame; this tick's time up to
                    // the press differs by less than a tick at the window's end.
                    let is_break_time = self.is_break_time(self.last_time);
                    if !offset::may_adjust(self.last_time, self.gameplay_start_time, is_break_time)
                    {
                        continue;
                    }
                    let delta = if action == GlobalAction::IncreaseOffset {
                        offset::STEP_MS
                    } else {
                        -offset::STEP_MS
                    };
                    let beatmap_ms = offset::adjusted(self.offsets.beatmap_ms, delta);
                    // A bindable notifies only when its value changes.
                    if beatmap_ms != self.offsets.beatmap_ms {
                        self.offsets.beatmap_ms = beatmap_ms;
                        time.offsets = self.offsets;
                        self.offset_panel.changed(beatmap_ms, event.time_ns);
                    }
                }
                _ => {}
            }
        }
        // Time moves with the offset at once (lazer's offset clock).
        let current = time.game_time(now_ns);
        if self.in_gameplay() {
            self.step(&events[from..], now_ns, &time, seeking, sink);
        }

        if let Phase::Failing { until_ns } = self.phase
            && now_ns >= until_ns
        {
            self.complete_fail(now_ns, sink, false);
        }
        if let Phase::Passed { results_at_ns } = self.phase
            && now_ns >= results_at_ns
        {
            self.show_results(sink);
        }

        let mut restart = std::mem::take(&mut self.restart_on_fail);
        let mut menu_restart = std::mem::take(&mut self.menu_restart);
        let practice_ended = std::mem::take(&mut self.practice_ending);
        if practice_ended {
            // Put away: the new attempt counts.
            self.practice = Some(Practice::new(self.playable, now_ns));
            self.practice_seek = None;
            self.set_practice_speed(1.0);
            menu_restart = true;
        }
        match self.hotkeys.fire(now_ns) {
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (HotkeyRetryOverlay, HotkeyExitOverlay)
            Some(GlobalAction::QuickRetry) => restart = true,
            // The results screen quits on quick exit too (`ResultsScreen.OnPressed`), on the
            // press there rather than after the hold.
            Some(GlobalAction::QuickExit) => self.perform_exit(sink),
            _ => {}
        }
        if !self.in_gameplay() {
            // Stops of looping samples that did not queue are retried while gameplay stands.
            self.sounds.stop_all(sink);
        }
        self.sounds.update_pause_loop(now_ns, sink);

        // In practice a retry goes back to where the player practises, and so does the end.
        if let Some(practice) = self.practice.as_ref().filter(|p| p.is_used())
            && self.phase != Phase::Exited
            && self.practice_seek.is_none()
        {
            let over = self.phase == Phase::Playing && !seeking && practice.is_over(current);
            let from = practice.from();
            if over && !practice.state().looping && !self.log.events().is_empty() {
                // Played to the beatmap's end: the results of what was played, and nothing
                // of it is saved. A repeated part goes round, as does an end sought to.
                self.phase = Phase::Passed {
                    results_at_ns: now_ns,
                };
                self.passed = true;
                self.keep_attempt();
            } else if restart || menu_restart || over {
                self.practice_seek = Some(from);
            }
        }
        if self.practising() {
            restart = false;
            menu_restart = false;
        }
        let mut sought = false;
        if let Some(target) = self.practice_seek.take()
            && self.phase != Phase::Exited
        {
            self.go_to(target, sink);
            sought = true;
            // Whatever the seek is from: the picture is black while the key is held.
            if self.hotkeys.retry_held() {
                // As a retry of a play does (ADR-0246).
                self.held_restart = true;
                self.run = false;
            }
        } else if (restart || menu_restart) && self.phase != Phase::Exited {
            // Lazer's quick restarts skip the intro (`AutomaticallySkipIntro`); the menu's
            // retry does not.
            self.restart(sink, restart);
            if self.restart_animation {
                // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/PlayerLoader.cs (OnResuming, contentIn)
                self.restart_ns = Some(now_ns);
                self.sounds.play_restart(sink);
            }
            if (restart || practice_ended) && self.hotkeys.retry_held() {
                // Still held: the new play waits under the black for the release, its
                // clock stopped at the start (ADR-0246).
                self.held_restart = true;
                self.run = false;
            }
        } else if self.held_restart {
            if self.hotkeys.retry_held() {
                self.run = false;
            } else {
                // Released: the play starts now, rising from black as a restart does.
                self.held_restart = false;
                if self.phase == Phase::Playing {
                    self.run = true;
                }
                if self.restart_animation {
                    self.restart_ns = Some(now_ns);
                }
            }
        } else if self.phase == Phase::Playing && !seeking {
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (PerformIntroSkip)
            // The skip period is checked at the tick's time; lazer checks the button enabled
            // by the previous frame, which differs only on the period's last millisecond.
            if (skip_requested || self.auto_skip)
                && self.skip_dip.is_none()
                && let Some(target) = self.skip_at(current).target(current, false)
            {
                if self.auto_skip || target - current < crate::skip::DIP_MIN_LEAD_MS {
                    // A quick restart's skip is at once: the restart is the transition. So
                    // is a skip too near its target for the dip to end before it: the
                    // seek must not go back in time.
                    // Lazer stops the samples by disabling their playback around the seek.
                    // Nothing loops before gameplay starts or in a break; a stop that did not
                    // queue is not retried.
                    self.sounds.stop_all(sink);
                    self.pending_seek = Some(target);
                } else {
                    // The player's skip seeks once the picture and music have dipped.
                    self.skip_dip = Some(Dip {
                        started_ns: now_ns,
                        target,
                        seeked: false,
                    });
                    self.fade(track, 0.0, crate::skip::DIP_OUT_NS);
                }
            }
            self.auto_skip = false;
        }
        if let Some((volume, duration_ns)) = self.pending_fade {
            self.fade(track, volume, duration_ns);
        }
        if let Some(mut dip) = self.skip_dip {
            let over = matches!(
                self.phase,
                Phase::Exited | Phase::Failing { .. } | Phase::Failed
            );
            if over || restart || menu_restart || sought {
                // Cut short: the music comes back at once. A miss from before a break can
                // still fail the play while the skip dips.
                self.skip_dip = None;
                self.fade(track, 1.0, 0);
            } else if dip.seek_due(now_ns) {
                dip.seeked = true;
                self.skip_dip = Some(dip);
                // Never back in time: past the target, the skip has nothing left to do.
                if current < dip.target {
                    self.sounds.stop_all(sink);
                    self.pending_seek = Some(dip.target);
                }
                self.fade(track, 1.0, crate::skip::DIP_IN_NS);
            } else if dip.is_over(now_ns) {
                self.skip_dip = None;
            }
        }

        // The clock moves on the next tick at the earliest: a seek sent now hides the skip.
        let seek_sent = self.pending_seek.is_some();
        if self.sync_clock(now_ns, track).is_err() {
            self.clock_errors += 1;
        }
        self.sync_track(track);

        snapshot.state = match self.phase {
            Phase::Playing => PlayState::Playing,
            Phase::Paused => PlayState::Paused,
            Phase::Resuming => PlayState::Resuming,
            Phase::Failing { .. } => PlayState::Failing,
            Phase::Failed => PlayState::Failed,
            Phase::Passed { .. } => PlayState::Passed,
            Phase::Results => PlayState::Results,
            Phase::Exited => PlayState::Exited,
        };
        snapshot.time = self.last_time;
        // While a seek is on its way the clock shows the old time: frames hold the tick's.
        // The results stop gameplay while the track plays on: frames hold the tick's time.
        let restart = restart || menu_restart;
        snapshot.clock =
            (!restart && !seek_sent && !self.clock.is_seeking() && self.phase != Phase::Results)
                .then_some(time);
        // The automation mods move the cursor (ADR-0153).
        match self.auto.as_deref().filter(|auto| auto.moves_cursor()) {
            Some(auto) => {
                snapshot.cursor = auto.position();
                snapshot.cursor_live = false;
                snapshot.cursor_path.clone_from(auto.path());
            }
            None => {
                snapshot.cursor = self.input.position();
                snapshot.cursor_live =
                    !self.input.is_suspended() && snapshot.state.cursor_follows_pointer();
                snapshot.cursor_path.clone_from(self.input.path());
            }
        }
        snapshot.cursor_expand = self.expand.times();
        if let Some(practice) = &mut self.practice {
            let size = self.input.layout().window_size();
            let standing = matches!(self.phase, Phase::Paused);
            let playing = matches!(self.phase, Phase::Playing | Phase::Paused | Phase::Resuming);
            practice.follow(self.pointer, size, playing, standing, now_ns);
        }
        let bar = self.practice.as_ref().is_some_and(|p| p.state().open);
        self.menu.set_practising(bar);
        snapshot.practice = self
            .practice
            .as_ref()
            .map(Practice::state)
            .unwrap_or_default();
        snapshot.skip_available = self.phase == Phase::Playing
            && !seek_sent
            && self.skip_dip.is_none()
            && !self.clock.is_seeking()
            && self.skip_at(current).is_available(current);
        snapshot.skip_progress = self.skip_at(current).progress(current) as f32;
        snapshot.skip_hover = snapshot.skip_available && self.pointer_on_skip_button();
        snapshot.is_break_time = self.is_break_time(self.last_time);
        snapshot.offset_panel = self.offset_panel;
        self.fill(snapshot, now_ns);
        snapshot.menu_cues = self.menu.take_cues();
    }

    /// Stops the looping sounds (the play is closing). Returns whether all stops were
    /// queued; call again until it does.
    pub fn stop_sounds(&mut self, sink: &mut impl VoiceSink) -> bool {
        let looping = self.sounds.stop_all(sink);
        self.sounds.stop_pause_loop(sink) && looping
    }

    /// Takes the samples of `sounds`, made for this play's beatmap and mods with another
    /// skin or other settings, and leaves it this play's old ones to free off the update
    /// thread (ADR-0096); see [`GameplaySounds::replace_samples`]. Does not allocate.
    pub fn replace_samples(
        &mut self,
        sounds: &mut GameplaySounds,
        sink: &mut impl VoiceSink,
    ) -> bool {
        self.sounds.replace_samples(sounds, sink)
    }

    /// Follows `events` another screen takes while it covers the pause or fail menu (the
    /// settings panel, ADR-0095), acting on none of them: the keys and buttons held and the
    /// pointer, as lazer's input state goes on tracking them under an overlay. Without it, a
    /// modifier or tap key released over the panel stays held once it closes (#324), and the
    /// menu's next click lands where the pointer was before the panel opened.
    /// Allocation-free.
    pub fn follow_covered(&mut self, events: &[InputEvent]) {
        let size = self.input.layout().window_size();
        if let Some(practice) = &mut self.practice {
            practice.let_go();
        }
        for event in events {
            self.hotkeys.follow(event);
            self.menu.follow_pointer(event);
            if let Some(practice) = &mut self.practice {
                practice.follow_modifiers(event);
            }
            // Hover follows the pointer, as osu-framework finds it again once the panel
            // is gone; nothing else reaches the menu.
            if matches!(event.kind, slam_input::InputKind::MouseMove { .. }) {
                let _ = self.menu.on_event(event, None, size);
            }
        }
        if self.input.is_suspended() {
            // Nothing resumes from under the panel.
            let _ = self.input.follow_suspended(events, |_, _| false);
        }
        // The panel makes its own sounds.
        let _ = self.menu.take_cues();
    }

    /// Places the skin's skip button for clicks (ADR-0141): the gameplay layout's
    /// `skip_button` element as drawn (with game scale), and `play-skip` frame size in
    /// display units. A hidden element or `None` leaves the skin style to skip keys.
    /// The fixed styles use their own screen box. Allocates; call it off the hot path.
    pub fn set_skip_button(
        &mut self,
        element: Option<&LayoutElement>,
        skin_size: Option<[f32; 2]>,
    ) {
        self.skip_button = element
            .filter(|e| e.visible && e.alpha > 0.0)
            .map(|e| (e.clone(), skin_size));
    }

    /// Sets how the skip button looks (ADR-0160), already resolved: [`SkipStyle::Skin`]
    /// only with the skin's `play-skip`. Lazer and SLAM use their fixed screen boxes.
    ///
    /// [`SkipStyle::Skin`]: crate::skip::SkipStyle::Skin
    pub fn set_skip_style(&mut self, style: crate::skip::SkipStyle) {
        self.skip_style = style;
    }

    /// The skip of the moment: that of the break `time` is in, when breaks can be skipped,
    /// else the intro's.
    fn skip_at(&self, time: f64) -> &IntroSkip {
        // Before the play starts the skip is the intro's, whatever breaks the file has there.
        if self.skip_breaks && time >= self.gameplay_start_time {
            let after = self
                .break_skips
                .partition_point(|(start, ..)| *start <= time);
            if let Some((_, end, skip)) = after.checked_sub(1).map(|i| &self.break_skips[i])
                && time < *end
            {
                return skip;
            }
        }
        &self.skip
    }

    /// Whether `event` presses the skip button: a press of the left or right mouse button,
    /// or of an input bound to a gameplay button, with the pointer over it, while the intro
    /// can be skipped (ADR-0141). Unlike McOsu, any press counts (not only the first of
    /// several held keys) and the mouse buttons count with gameplay's mouse buttons off.
    // Ported from McOsu db2add2: src/App/Osu/Osu.cpp (update: m_bSkipScheduled), src/App/Osu/OsuHUD.cpp (getSkipClickRect)
    fn presses_skip_button(&self, event: &InputEvent) -> bool {
        if self.phase != Phase::Playing
            || !self.skip_at(self.last_time).is_available(self.last_time)
        {
            return false;
        }
        let input = match event.kind {
            InputKind::MouseButton {
                button: MouseButton::Left | MouseButton::Right,
                down: true,
            } => return self.pointer_on_skip_button(),
            InputKind::MouseButton { button, down: true } => Input::Mouse(button),
            InputKind::Key {
                scancode,
                down: true,
            } => Input::Key(scancode),
            _ => return false,
        };
        self.binds_gameplay(input) && self.pointer_on_skip_button()
    }

    fn binds_gameplay(&self, input: Input) -> bool {
        let actions = self.input.bindings().actions_of(input);
        actions.contains(Actions::LEFT) || actions.contains(Actions::RIGHT)
    }

    fn pointer_on_skip_button(&self) -> bool {
        let Some(at) = self.pointer else {
            return false;
        };
        let [width, height] = self.input.layout().window_size();
        let [left, top, right, bottom] = match (self.skip_style, &self.skip_button) {
            (crate::skip::SkipStyle::Lazer, _) => {
                let unit = slam_ui::hud_layout::unit_scale(width, height)
                    / crate::hit_error::LAZER_PIXELS_PER_UNIT;
                crate::skip::lazer_area(width, height, unit)
            }
            (crate::skip::SkipStyle::Slam, _) => crate::skip::slam_area(width, height),
            (crate::skip::SkipStyle::Skin, Some((element, skin_size))) => {
                crate::hud::skip_button_area(element, width, height, *skin_size)
            }
            (_, None) => return false,
        };
        at.x >= left && at.x <= right && at.y >= top && at.y <= bottom
    }

    /// Sets how long quick retry and quick exit are held to fire, in nanoseconds (lazer's
    /// `UIHoldActivationDelay`); 0 fires them at the press.
    pub fn set_hold_ns(&mut self, hold_ns: u64) {
        self.hotkeys.set_hold_ns(hold_ns);
    }

    /// Turns the countdown, warning arrows, their sounds and the break display on and off
    /// (ADR-0142).
    pub fn set_service_options(&mut self, options: crate::service::ServiceOptions) {
        self.skip_breaks = options.skip_breaks;
        self.service.set_options(options);
    }

    /// Where the mouse is before the first motion this play sees, in window points: for
    /// the skip button (ADR-0141).
    pub fn set_pointer(&mut self, at: Vec2) {
        self.pointer = Some(at);
    }

    /// Fades the track to `volume` over `duration_ns`, again next tick if the command does
    /// not queue (ADR-0160).
    fn fade(&mut self, track: &mut impl TrackControl, volume: f32, duration_ns: u64) {
        self.pending_fade =
            (!fade_track(track, volume, duration_ns)).then_some((volume, duration_ns));
    }

    /// The cursor path gameplay follows: the automation mod's when it moves the cursor
    /// (ADR-0153), else the player's.
    fn cursor_path(&self) -> &CursorPath {
        match self.auto.as_deref().filter(|auto| auto.moves_cursor()) {
            Some(auto) => auto.path(),
            None => self.input.path(),
        }
    }

    /// Whether gameplay takes input and time: playing, failing or passed.
    fn in_gameplay(&self) -> bool {
        matches!(
            self.phase,
            Phase::Playing | Phase::Failing { .. } | Phase::Passed { .. }
        )
    }

    /// One update of the rules with `step`, and what follows it within the update: the
    /// cursor expansion, health drain, shakes, the replay recorder, spinner rate, sounds and
    /// popups. A step of an automation mod may make several (ADR-0153).
    fn rules_step(&mut self, step: &StepInput<'_>, sink: &mut impl VoiceSink) {
        self.expand.apply(step.events);
        self.smoke.apply(step.events);
        crate::ripple::record(&mut self.ripples, step.events);
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (LoadComponents)
        // The health processor is a frame-stable component ahead of the playfield: it drains
        // first, then takes the step's judgements as they come.
        // In practice health stands: nothing fails, and a seek is no time to drain over.
        let practising = self.practising();
        if !practising {
            self.health.update(step.time);
        }
        let judged_before = self.log.events().len();
        self.rules.update(step, &mut self.log);
        for shake in self.rules.shakes() {
            self.shakes.start(shake.index, shake.time);
        }
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/UI/DrawableRuleset.cs (SetRecordTarget)
        // Recording stops once the play completes (lazer's `SetRecordTarget(null)`); every
        // judgement records an important frame.
        if !self.passed {
            let judged = self.log.events().len() > judged_before;
            self.recorder.record_step(step, judged);
        }
        // Lazer's spinners count their rate after their children, in the playfield's update.
        self.spm.update(&self.rules, step.time);
        self.sounds.update(step.time, &self.log, &self.rules, sink);
        for judgement in self.log.events_since(self.popups_seen) {
            if let Some(shown) = self.popup_targets.shown(judgement) {
                self.popups.push(shown);
            }
            if let Some(error) = self.hit_error_targets.error(judgement) {
                self.hit_errors.push(error);
            }
            if let Some(judged) = Judged::of(judgement) {
                self.judged.push(judged);
            }
            let press = self.rules.closest_press(judgement.object.index);
            if let Some(error) = self
                .aim_targets
                .error(judgement, &self.hit_error_targets, press)
            {
                self.aim_errors.push(error);
            }
        }
        self.popups_seen = self.log.events().len();
        // Per step, as lazer's frame-stable processors: drain, then the step's judgements.
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (LoadComponents)
        // Each judgement goes to the health processor, then to the score processor.
        for (index, judgement) in self.log.events().iter().enumerate().skip(self.applied) {
            let failed_before = self.health.has_failed();
            if !practising {
                self.health.apply(judgement, &mut self.mods);
            }
            let old_combo = self.score.statistics().combo;
            self.score.apply(judgement, failed_before);
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (createGameplayComponents)
            // `ComboEffects` follows the score processor's combo, at the gameplay clock's time.
            let new_combo = self.score.statistics().combo;
            self.sounds
                .combo_changed(old_combo, new_combo, step.time, sink);
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Scoring/ScoreProcessor.cs (ApplyResultInternal)
            // Judgements after the fail make no hit events.
            if !failed_before {
                let offset = self.hit_events.apply(judgement);
                self.attempt_trace.apply(
                    judgement,
                    offset,
                    old_combo > 0 && new_combo == 0,
                    self.playable,
                );
                if judgement.result == HitResult::Miss {
                    let percent =
                        song_progress(judgement.time, self.playable.0, self.playable.1) as usize;
                    self.menu_miss_progress[percent / 64] |= 1 << (percent % 64);
                }
            }
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Scoring/HealthProcessor.cs (ApplyResultInternal)
            // The judgement that fails still counts; later ones are `FailedAtJudgement`.
            if self.failed_at.is_none() && self.health.has_failed() {
                self.failed_at = Some(index + 1);
            }
        }
        if let Some(pp) = &mut self.live_pp {
            match self.log.events().last() {
                Some(last) if self.applied < self.log.events().len() => {
                    let object = ended_object(last, &self.ends);
                    pp.judged(self.restarts, object, self.score.statistics());
                }
                _ => pp.retry(),
            }
        }
        self.applied = self.log.events().len();
        if self.health.has_failed() {
            self.score.fail();
        }
    }

    /// One gameplay step with `events`: input, health drain, rules, sounds, then the new
    /// judgements to the health processor. While the clock is seeking, the events wait.
    fn step(
        &mut self,
        events: &[InputEvent],
        now_ns: u64,
        time: &ClockTime,
        seeking: bool,
        sink: &mut impl VoiceSink,
    ) {
        if seeking {
            self.input.hold(events);
            return;
        }
        let live = self.input.step(events, now_ns, time);
        // A copy, so that the step does not hold the live input while the session takes it.
        let mut buffer = [NO_EVENT; MAX_LIVE_STEP_EVENTS];
        let count = live.events.len().min(MAX_LIVE_STEP_EVENTS);
        buffer[..count].copy_from_slice(&live.events[..count]);
        let live = StepInput {
            events: &buffer[..count],
            ..live
        };
        let step_time = live.time;
        // The automation mods drive the input instead (ADR-0153).
        match self.auto.take() {
            None => self.rules_step(&live, sink),
            Some(mut auto) => {
                match auto.mode() {
                    AutoMode::Autoplay => {
                        // Frame by frame up to the step's time, as lazer's frame-stable
                        // replay playback.
                        while let Some(step) = auto.next_step(step_time) {
                            self.auto_keys.take(&step);
                            self.rules_step(&step, sink);
                        }
                    }
                    AutoMode::Autopilot => {
                        let step = auto.pilot(&live);
                        self.rules_step(&step, sink);
                    }
                    AutoMode::Relax => {
                        let step = auto.relax(&live, &self.rules);
                        self.auto_keys.take(&step);
                        self.rules_step(&step, sink);
                    }
                }
                self.auto = Some(auto);
            }
        }
        // The smoke of the tick's steps begins and ends where the cursor path the snapshot
        // carries has got to (ADR-0159). Autoplay's substeps share it: its frames never
        // press smoke; if an automation ever does, settle after each substep.
        let path_end = self.cursor_path().written();
        self.smoke.end_tick(path_end);
        // Ported from McOsu db2add2: src/App/Osu/OsuBeatmap.cpp (keyPressed1, keyPressed2)
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (onBreakTimeChanged)
        // Presses count while playing, outside breaks (lazer's `IsBreakTime`, the intro
        // before the first object included) and the skippable intro (McOsu's
        // `m_bIsInSkippableSection`), to the tick: a step's presses go by the state at the
        // previous step's time, the one the break tracker was last asked about (ADR-0113).
        let (presses, _) = self.keys();
        let counting = self.phase == Phase::Playing
            && !self.skip.is_available(self.last_time)
            && !self.is_break_time(self.last_time);
        if counting {
            for ((count, &now), seen) in self
                .key_counts
                .iter_mut()
                .zip(&presses)
                .zip(&self.key_presses_seen)
            {
                *count = count.wrapping_add(now.wrapping_sub(*seen));
            }
        }
        if self.phase == Phase::Playing {
            // By action: the other slots count the same presses by key.
            let actions = crate::key_overlay::ACTION_SLOTS..;
            for (&now, seen) in presses[actions.clone()]
                .iter()
                .zip(&self.key_presses_seen[actions])
            {
                for _ in 0..now.wrapping_sub(*seen).min(CLICK_TIMES as u32) {
                    self.clicks.push(step_time);
                }
            }
        }
        self.key_presses_seen = presses;
        self.last_time = step_time;

        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (onFail, PerformFail)
        // Failing comes before anything the player does after this step (a pause).
        if self.phase == Phase::Playing && self.health.has_failed() {
            if self.mods.restart_on_fail() {
                self.restart_on_fail = true;
            } else {
                // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/FailAnimationContainer.cs (Start)
                self.phase = Phase::Failing {
                    until_ns: now_ns.saturating_add(FAIL_ANIMATION_NS),
                };
                self.track_effects = TrackEffects::Failing;
                self.sounds.play_fail(sink);
                self.fail = Some(FailView {
                    time: step_time,
                    at_ns: now_ns,
                    cut: false,
                });
            }
        }

        // The service elements go by the step's health, after its fail (ADR-0140).
        let period = self
            .breaks
            .update(step_time, self.score.has_completed(step_time))
            .period;
        // Results and the saved score share the graph at completion, even if the last
        // circle was hit early and the play keeps running through the results delay.
        if !self.passed {
            self.health_graph.record(step_time, self.health.health());
        }
        let (service, sounds) = self.service.update(
            step_time,
            self.health.health(),
            self.health.has_failed(),
            period,
        );
        self.service_state = service;
        for sound in sounds.into_iter().flatten() {
            self.sounds.play_service(sound, sink);
        }

        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (checkScoreCompleted, progressToResults)
        // The score processor completes on its update at the step's time; a fail in the same
        // step (on the last judgement) comes first and there are no results. Without
        // rewinding, completion is never cancelled; without storyboards, nothing waits for
        // one to end. Lazer's processor updates ahead of the playfield, on the next step;
        // checked here after the step's judgements, a last judgement by a press before the
        // step's time passes one step earlier.
        if self.phase == Phase::Playing
            && !self.restart_on_fail
            && !self.practising()
            && self.score.has_completed(step_time)
        {
            self.phase = Phase::Passed {
                results_at_ns: now_ns.saturating_add(RESULTS_DISPLAY_DELAY_NS),
            };
            self.passed = true;
            self.keep_attempt();
        }
    }

    /// Moves the attempt that just passed, or failed, into its slot; the session keeps the
    /// slot's empty buffer for the next attempt. Without allocating: the slot was made ahead.
    /// Whether there was a slot.
    fn keep_attempt(&mut self) -> bool {
        let Some(mut attempt) = self.spare_attempt.take() else {
            return false;
        };
        std::mem::swap(&mut attempt.recorder, &mut self.recorder);
        std::mem::swap(&mut attempt.trace, &mut self.attempt_trace);
        attempt.health_graph.clone_from(&self.health_graph);
        attempt.miss_progress = self.menu_miss_progress;
        attempt.key_counts = self.key_counts;
        attempt.practised = self.practised;
        attempt.score = self.score.total_score();
        attempt.score_without_mods = self.score.total_score_without_mods();
        attempt.accuracy = self.score.accuracy();
        attempt.rank = self.score.rank(&self.initial.mods);
        attempt.statistics = *self.score.statistics();
        attempt.maximum_statistics = *self.score.maximum_statistics();
        // An attempt nobody took becomes the next spare, without freeing it here.
        if let Some(mut old) = self.finished_attempt.replace(attempt) {
            old.recorder.clear();
            old.trace.clear();
            self.spare_attempt = Some(old);
        }
        true
    }

    /// What the fail menu's save button can do now (ADR-0084).
    fn replay_save(&self) -> ReplaySave {
        if self.failed_replay_saved {
            ReplaySave::Saved
        } else if self.spare_attempt.is_none() || self.recorder.overflowed() {
            ReplaySave::Unavailable
        } else {
            ReplaySave::Available
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/SaveFailedScoreButton.cs (load)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (prepareAndImportScoreAsync)
    /// The fail menu's save button: the failed attempt (rank F) moves to its slot, once.
    /// Recording ran through the fail animation and stopped with it (lazer's clock stops in
    /// `onFailComplete`).
    fn save_failed_replay(&mut self) {
        if self.phase != Phase::Failed || self.replay_save() != ReplaySave::Available {
            return;
        }
        if self.keep_attempt() {
            self.failed_replay_saved = true;
            self.menu.set_replay_save(ReplaySave::Saved);
        }
    }

    /// Back or pause-gameplay pressed: lazer's `PerformExitWithConfirmation` from the hold-for-
    /// menu button, or the pause overlay's first button (continue) while paused.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (PerformExitWithConfirmation)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/PauseOverlay.cs (BackAction, OnPressed)
    fn back(&mut self, now_ns: u64, sink: &mut impl VoiceSink) {
        match self.phase {
            // A restart on failing is on its way: nothing to pause.
            Phase::Playing if self.restart_on_fail => {}
            Phase::Playing | Phase::Resuming => self.pause(now_ns, sink),
            // The menu's back button: continue when paused, quit when failed.
            // Without a menu, a button of it was pressed this tick (retry): it goes on.
            Phase::Paused | Phase::Failed => {
                if let Some(kind) = self.menu.kind() {
                    self.press_menu(kind.back_button(), now_ns, sink);
                }
            }
            // The fail animation is cut short; the fail overlay shows.
            Phase::Failing { .. } => self.complete_fail(now_ns, sink, true),
            // Passed, pausing is over (`ValidForResume` is false): the exit goes on.
            Phase::Passed { .. } | Phase::Results => self.perform_exit(sink),
            Phase::Exited => {}
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/GameplayMenuOverlay.cs (AddButton)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (PauseOverlay, FailOverlay)
    /// A button of the menu pressed at `now_ns`: its action, then the menu hides.
    fn press_menu(&mut self, button: MenuButton, now_ns: u64, sink: &mut impl VoiceSink) {
        // The menu shows only while paused or failed; quitting hides it.
        if !matches!(self.phase, Phase::Paused | Phase::Failed) {
            return;
        }
        match button {
            // The save button is in the fail menu's footer: the menu stays.
            MenuButton::SaveReplay => {
                self.save_failed_replay();
                self.menu.note_press(button);
                return;
            }
            MenuButton::Practice => {
                let at = self.fail.map_or(self.last_time, |fail| fail.time);
                if !self.start_practice(at - PRACTICE_LEAD_MS, now_ns) {
                    return;
                }
            }
            MenuButton::Continue => self.resume(),
            MenuButton::Retry => self.menu_restart = true,
            // The menu shows: `PerformExitWithConfirmation` exits at once.
            MenuButton::Quit => self.perform_exit(sink),
        }
        self.menu.note_press(button);
        if self.phase != Phase::Exited {
            self.menu.hide(now_ns);
        }
        self.sounds.hide_pause_loop(now_ns);
    }

    /// The menu's information now: lazer updates it as the menu shows.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/GameplayMenuOverlay.cs (updateInfoText)
    fn menu_info(&self) -> MenuInfo {
        MenuInfo {
            // Going somewhere in practice is no retry.
            retries: self.restarts - self.practice_seeks,
            progress: song_progress(self.last_time, self.playable.0, self.playable.1),
            accuracy: self.score.accuracy(),
        }
    }

    fn show_menu(&mut self, kind: MenuKind, now_ns: u64, sink: &mut impl VoiceSink) {
        let mut info = self.menu_info();
        let time = self.fail.map_or(self.last_time, |fail| fail.time);
        if self.menu.snapshot().style == crate::menu_overlay::MenuStyle::Slam {
            info.progress = song_progress(time, self.playable.0, self.playable.1);
        }
        let stats = self.score.statistics();
        let seconds = |ms: f64| (ms.max(0.0) / 1000.0) as u32;
        self.menu.set_slam_info(SlamMenuInfo {
            elapsed_seconds: seconds(time),
            duration_seconds: seconds(self.playable.1),
            combo: stats.combo,
            max_combo: stats.max_combo,
            misses: stats.count(HitResult::Miss),
        });
        let size = self.input.layout().window_size();
        self.menu.show(kind, info, now_ns, size);
        self.sounds.show_pause_loop(now_ns, sink);
    }

    /// The player asks to quit: lazer's `PerformExit` (or the results screen's exit).
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (PerformExit)
    fn perform_exit(&mut self, sink: &mut impl VoiceSink) {
        match self.phase {
            // Matching stable, an exit while the results wait shows them instead.
            Phase::Passed { .. } => self.show_results(sink),
            _ => self.exit(sink),
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (progressToResults, OnSuspending)
    /// The results screen takes over: gameplay stops (the player screen no longer updates),
    /// the track plays on.
    fn show_results(&mut self, sink: &mut impl VoiceSink) {
        self.phase = Phase::Results;
        self.sounds.stop_all(sink);
        self.input.suspend();
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (Pause, PauseCooldownActive)
    fn pause(&mut self, now_ns: u64, sink: &mut impl VoiceSink) {
        let current = self.last_time;
        let resuming = self.phase == Phase::Resuming;
        // The cooldown counts while playing outside breaks.
        let cooldown = self.phase == Phase::Playing
            && !self.is_break_time(current)
            && self
                .last_pause_time
                .is_some_and(|last| current < last + PAUSE_COOLDOWN);
        if !resuming && cooldown {
            return;
        }
        self.phase = Phase::Paused;
        self.run = false;
        self.last_pause_time = Some(current);
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/PausableSkinnableSound.cs (SamplePlaybackDisabledChanged)
        // Looping samples stop; the others play out.
        self.sounds.stop_all(sink);
        self.input.suspend();
        self.show_menu(MenuKind::Pause, now_ns, sink);
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (Resume)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/UI/OsuResumeOverlay.cs (PopIn)
    fn resume(&mut self) {
        // Breaks resume at once, and so does a hidden cursor (never moved), and a cursor the
        // game moves (ADR-0153; lazer has no resume overlay with replay input).
        if self.is_break_time(self.last_time)
            || !self.input.cursor_moved()
            || self.auto.as_deref().is_some_and(AutoInput::moves_cursor)
        {
            self.complete_resume();
        } else {
            self.phase = Phase::Resuming;
            self.resumes = self.resumes.wrapping_add(1);
            // The gameplay cursor stood still while paused.
            self.resume_target = self.input.position();
        }
    }

    fn complete_resume(&mut self) {
        self.phase = Phase::Playing;
        self.run = true;
        self.input.resume();
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (onFailComplete, PerformExitWithConfirmation)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/FailAnimationContainer.cs (Start)
    /// The fail animation ends, or Back cut it short (`cut`): its transforms jump to their
    /// end.
    fn complete_fail(&mut self, now_ns: u64, sink: &mut impl VoiceSink, cut: bool) {
        self.phase = Phase::Failed;
        self.run = false;
        self.track_effects = TrackEffects::Failed;
        if let Some(fail) = &mut self.fail {
            fail.cut = cut;
        }
        self.sounds.stop_all(sink);
        self.input.suspend();
        self.show_menu(MenuKind::Fail, now_ns, sink);
        let save = self.replay_save();
        self.menu.set_replay_save(save);
    }

    fn exit(&mut self, sink: &mut impl VoiceSink) {
        if self.phase == Phase::Exited {
            return;
        }
        self.phase = Phase::Exited;
        self.run = false;
        self.sounds.stop_all(sink);
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (OnExiting)
        self.sounds.stop_pause_loop(sink);
        self.sounds.stop_fail(sink);
        self.track_effects = TrackEffects::Neutral;
        self.input.suspend();
        // The menu stays as it is: the draw side has it leave with the play's last picture.
    }

    /// Whether practice may start in this play (`gameplay.practice`; not in a replay).
    pub fn set_practice_allowed(&mut self, allowed: bool) {
        self.practice_allowed = allowed;
        self.menu.set_practice_allowed(allowed);
        if !allowed && !self.practising() {
            self.practice = None;
        }
    }

    /// Whether practice is under way, and not asked to end.
    pub fn is_practising(&self) -> bool {
        self.practising() && !self.practice_ending
    }

    /// Whether the attempt is practice: the bar was used.
    fn practising(&self) -> bool {
        self.practice.as_ref().is_some_and(Practice::is_used)
    }

    /// The practice key goes down or up (`down`): the bar shows while it is held. The attempt
    /// goes on as it is; it becomes practice when the bar is used.
    pub fn hold_practice(&mut self, down: bool, now_ns: u64) {
        let playing = matches!(self.phase, Phase::Playing | Phase::Paused | Phase::Resuming);
        if down && self.practice.is_none() && self.practice_allowed && playing {
            self.practice = Some(Practice::new(self.playable, now_ns));
        }
        if let Some(practice) = &mut self.practice {
            practice.hold(down);
        }
        // Holding Shift for the bar keeps Escape, Space and the retry as they are.
        self.hotkeys.set_shift_free(down && self.practice.is_some());
    }

    /// Puts the bar away; a practice ends with it, and the play starts over as an attempt
    /// that counts. The next tick does it.
    pub fn end_practice(&mut self) {
        self.practice_ending = self.practising();
        if let Some(practice) = &mut self.practice {
            practice.hold(false);
        }
    }

    /// Goes to `time` with the next tick, if the bar is there: from then on the attempt is
    /// practice.
    pub fn seek_practice(&mut self, time: f64) {
        self.begin_practice(time);
        if let Some(practice) = &mut self.practice {
            practice.went(time);
            self.practice_seek = Some(time);
        }
    }

    /// The attempt is practice from here on, if it was not: what was played before is kept
    /// for the offset only.
    fn begin_practice(&mut self, from: f64) {
        if let Some(practice) = &mut self.practice
            && !practice.is_used()
        {
            practice.begin(from);
            self.timed = self.timing();
            self.practised = true;
        }
    }

    /// Practises from `from`, the bar out for a moment. Whether it started.
    fn start_practice(&mut self, from: f64, now_ns: u64) -> bool {
        if !self.practice_allowed || self.practising() {
            return false;
        }
        let mut practice = Practice::new(self.playable, now_ns);
        practice.flash(now_ns);
        self.practice = Some(practice);
        self.seek_practice(from);
        true
    }

    /// Gives `event` to the practice, if on. Whether it took it.
    fn takes_practice(&mut self, event: &InputEvent) -> bool {
        if !matches!(self.phase, Phase::Playing | Phase::Paused | Phase::Resuming) {
            if let Some(practice) = &mut self.practice {
                practice.let_go();
            }
            return false;
        }
        // The keys that play stay the player's.
        if let InputKind::Key { scancode, .. } | InputKind::KeyRepeat { scancode } = event.kind
            && self.input.bindings().actions_of(Input::Key(scancode)) != Actions::NONE
        {
            return false;
        }
        let size = self.input.layout().window_size();
        // From where the seeks of this tick go already.
        let time = self.practice_seek.unwrap_or(self.last_time);
        let at = self.pointer;
        let Some(practice) = &mut self.practice else {
            return false;
        };
        let used = practice.is_used();
        let (taken, action) = practice.on_event(event, at, size, time);
        if !used && practice.is_used() {
            // A part to repeat was marked.
            practice.went(time);
            self.timed = self.timing();
            self.practised = true;
        }
        match action {
            Some(PracticeAction::Seek(to)) => self.seek_practice(to),
            Some(PracticeAction::Speed(speed)) => {
                self.begin_practice(time);
                self.set_practice_speed(speed);
            }
            Some(PracticeAction::End) => self.end_practice(),
            None => {}
        }
        taken
    }

    /// Plays at `speed` times the mods' rate, the pitch kept; the clock takes it on its next
    /// command.
    fn set_practice_speed(&mut self, speed: f64) {
        let own = Speed::of(&self.initial.mods);
        self.speed = Speed {
            rate: own.rate * speed,
            tempo: own.tempo * speed,
            ..own
        };
        self.speed_set = false;
    }

    /// Starts the attempt over at `wanted`, within the beatmap: the rules count the objects before it as gone,
    /// without a judgement. Allocates as [`PlaySession::restart`] does.
    fn go_to(&mut self, wanted: f64, sink: &mut impl VoiceSink) {
        let (_, last) = self.playable;
        let target = wanted.clamp(self.start_time, last.max(self.start_time));
        self.restart(sink, false);
        self.practice_seeks += 1;
        // Past the last object, that one is gone too.
        self.rules.start_at(wanted.max(target));
        if let Some(auto) = &mut self.auto {
            auto.seek(target);
        }
        self.pending_seek = Some(target);
        self.last_time = target;
    }

    /// Starts the play over from its start time. Allocates: the rules, health and mods are
    /// copied from their initial state.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (Restart, StartGameplay)
    fn restart(&mut self, sink: &mut impl VoiceSink, quick: bool) {
        self.timed = self.timing();
        self.rules = self.initial.rules.clone();
        self.spm.reset();
        self.expand.reset();
        self.smoke.restart();
        self.ripples.restart();
        self.health_graph.restart();
        self.health = self.initial.health.clone();
        self.score = self.initial.score.clone();
        self.mods = self.initial.mods.clone();
        self.log = JudgementLog::with_capacity(self.rules.max_judgements());
        self.skip = self.initial.skip;
        self.service.reset();
        self.service_state = ServiceState::default();
        // A stop that did not queue is retried by the sounds' next update.
        self.sounds.reset(sink);
        // The old player's menu loop and fail animation go with it (`OnExiting`).
        self.sounds.stop_pause_loop(sink);
        self.sounds.stop_fail(sink);
        self.track_effects = TrackEffects::Neutral;
        self.fail = None;
        self.recorder.clear();
        self.attempt_trace.clear();
        if self.spare_attempt.is_none() {
            self.spare_attempt = Some(Box::new(FinishedAttempt::spare(
                self.recorder.spare(),
                self.initial.mods.clone(),
                self.profile,
                self.attempt_trace.spare(),
                self.health_graph.clone(),
                *self.rules.hit_windows(),
            )));
        }
        self.input.reset();
        if let Some(auto) = &mut self.auto {
            auto.reset();
        }
        self.phase = Phase::Playing;
        self.pending_seek = Some(self.start_time);
        self.run = true;
        self.auto_skip = quick;
        self.applied = 0;
        self.popups_seen = 0;
        self.popups.restart();
        self.shakes.clear();
        self.hit_errors.restart();
        self.aim_errors.restart();
        self.judged.restart();
        self.aim_targets.restart();
        self.hit_events.restart();
        self.practised = self.practising();
        self.failed_at = None;
        self.last_pause_time = None;
        self.last_time = self.start_time;
        self.restart_on_fail = false;
        self.held_restart = false;
        self.passed = false;
        self.failed_replay_saved = false;
        self.menu_miss_progress = [0; 2];
        self.restarts += 1;
        self.key_counts = [0; SLOTS];
        self.key_presses_seen = [0; SLOTS];
        self.auto_keys = AutoKeys::default();
        self.clicks = ClickTimes::default();
        // A new player shows no panel and no menu.
        self.offset_panel.reset();
        self.menu.reset();
    }

    fn is_break_time(&mut self, time: f64) -> bool {
        self.breaks
            .update(time, self.score.has_completed(time))
            .is_break_time
    }

    /// Sends the pending seek, then starts or stops the clock as wanted. A failed seek may
    /// leave it stopped; the start is sent with the seek's retry.
    fn sync_clock(&mut self, now_ns: u64, track: &mut impl TrackControl) -> Result<(), ClockError> {
        if !self.speed_set {
            // Before the first seek: it converts game time at the clock's rate.
            self.clock
                .set_rate(now_ns, self.speed.rate, self.speed.tempo, track)?;
            self.speed_set = true;
        }
        if let Some(target) = self.pending_seek {
            // Game time includes the offsets; the clock runs in track time.
            let track_time = crate::time::track_time_for(target, self.speed.rate, &self.offsets);
            self.clock.seek(now_ns, track_time, track)?;
            self.pending_seek = None;
        }
        if self.run {
            self.clock.start(now_ns, track)
        } else {
            self.clock.stop(now_ns, track)
        }
    }

    /// Gives the track the effects wanted, if it does not have them; a full queue retries on
    /// the next tick.
    fn sync_track(&mut self, track: &mut impl TrackControl) {
        if self.applied_effects == Some(self.track_effects) {
            return;
        }
        match track.adjust(&self.track_effects.adjustments(self.speed.frequency)) {
            Ok(()) => self.applied_effects = Some(self.track_effects),
            Err(_) => self.clock_errors += 1,
        }
    }

    fn waiting(
        &mut self,
        events: &[InputEvent],
        sink: &mut impl VoiceSink,
        snapshot: &mut PlaySnapshot,
    ) {
        // The modifiers held count once the play starts. Nothing plays yet: Escape calls the
        // start off, the other actions do nothing.
        let mut back = false;
        for event in events {
            back |= self.hotkeys.on_event(event) == Some(GlobalAction::Back);
        }
        if back {
            self.exit(sink);
        }
        snapshot.state = if self.phase == Phase::Exited {
            PlayState::Exited
        } else {
            PlayState::Waiting
        };
        snapshot.practice = PracticeState::default();
        snapshot.time = self.start_time;
        snapshot.clock = None;
        // The automation mods move the cursor (ADR-0153).
        match self.auto.as_deref().filter(|auto| auto.moves_cursor()) {
            Some(auto) => {
                snapshot.cursor = auto.position();
                snapshot.cursor_live = false;
                snapshot.cursor_path.clone_from(auto.path());
            }
            None => {
                snapshot.cursor = self.input.position();
                snapshot.cursor_live =
                    !self.input.is_suspended() && snapshot.state.cursor_follows_pointer();
                snapshot.cursor_path.clone_from(self.input.path());
            }
        }
        snapshot.cursor_expand = self.expand.times();
        snapshot.skip_available = false;
        // The background's dim follows it from the first frame: the intro is a break, so a
        // background that starts at its dim (ADR-0191) must not start at the play's.
        snapshot.is_break_time = self.is_break_time(self.start_time);
        snapshot.health = self.health.health();
        snapshot.service = ServiceState::default();
        snapshot.hud = self.hud_values();
        let (presses, held) = self.keys();
        snapshot.keys = KeyValues {
            presses,
            counts: self.key_counts,
            held,
        };
        snapshot.resume_target = Vec2::ZERO;
        snapshot.resume_cursor = self.input.window_cursor();
        snapshot
            .resume_cursor_path
            .clone_from(self.input.window_path());
        snapshot.resumes = self.resumes;
        snapshot.skip_dip_ns = None;
        snapshot.retry_progress = 0.0;
        snapshot.restart_ns = self.restart_ns;
        snapshot.restart_animation = self.restart_animation;
        snapshot.exit_progress = 0.0;
        snapshot.restarts = self.restarts;
        snapshot.menu = self.menu.snapshot();
        snapshot.menu_cues = MenuCues::default();
        snapshot.fail = None;
        snapshot.offset_panel = self.offset_panel;
        snapshot.judgements.clone_from(&self.popups);
        snapshot.smoke.clone_from(self.smoke.events());
        snapshot.ripples.clone_from(&self.ripples);
        snapshot.combo_bursts = self.sounds.combo_bursts();
        snapshot.hit_errors.clone_from(&self.hit_errors);
        snapshot.aim_errors.clone_from(&self.aim_errors);
        snapshot.judged.clone_from(&self.judged);
        snapshot.circles.clear();
        snapshot.sliders.clear();
        snapshot.spinners.clear();
        snapshot.shakes = self.shakes;
        snapshot.kiai_tracking = false;
        snapshot.buttons = self.expand.buttons();
    }

    /// Has the pp of the HUD calculated by `pp`; without it the HUD shows none.
    pub fn set_live_pp(&mut self, mut pp: Option<Box<dyn LivePp>>) {
        // One that comes in the middle of a play starts from what is judged already.
        if let (Some(pp), Some(last)) = (&mut pp, self.log.events().last()) {
            pp.judged(
                self.restarts,
                ended_object(last, &self.ends),
                self.score.statistics(),
            );
        }
        self.live_pp = pp;
    }

    pub fn has_live_pp(&self) -> bool {
        self.live_pp.is_some()
    }

    /// The overlay keys' presses so far and whether each is held: the player's, or those of
    /// the automation that presses in their place.
    fn keys(&self) -> ([u32; SLOTS], [bool; SLOTS]) {
        match self.auto.as_deref().map(AutoInput::mode) {
            Some(AutoMode::Autoplay) => self.auto_keys.keys(),
            Some(AutoMode::Relax) => {
                // The smoke is still the player's (`AllowGameplayInputs` blocks the hits).
                let smoke = crate::key_overlay::ACTION_SLOTS + 2;
                let (mut presses, mut held) = self.auto_keys.keys();
                let (own_presses, own_held) = self.input.keys();
                (presses[smoke], held[smoke]) = (own_presses[smoke], own_held[smoke]);
                (presses, held)
            }
            Some(AutoMode::Autopilot) | None => self.input.keys(),
        }
    }

    /// The HUD's numbers now. Allocation-free.
    fn hud_values(&self) -> HudValues {
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/BPMCounter.cs (Update)
        let point = active_point(&self.timing, self.last_time).or(self.timing.first());
        let beat_length = point.map_or(TimingPoint::DEFAULT_BEAT_LENGTH, |p| p.beat_length);
        HudValues {
            rank: self.score.rank(&self.mods),
            unstable_rate: self.hit_events.unstable_rate(),
            bpm: 60_000.0 / beat_length * self.rate,
            clicks_per_second: self.clicks.count(self.last_time, self.rate),
            completed: self.score.has_completed(self.last_time),
            pp: self.live_pp.as_ref().and_then(|pp| pp.shown(self.restarts)),
            ..HudValues::of(&self.score)
        }
    }

    /// Fills the fields every gameplay tick writes alike.
    fn fill(&self, snapshot: &mut PlaySnapshot, now_ns: u64) {
        snapshot.health = self.health.health();
        snapshot.service = self.service_state;
        snapshot.hud = self.hud_values();
        let (presses, held) = self.keys();
        snapshot.keys = KeyValues {
            presses,
            counts: self.key_counts,
            held,
        };
        snapshot.resume_target = self.resume_target;
        snapshot.resume_cursor = self.input.window_cursor();
        snapshot
            .resume_cursor_path
            .clone_from(self.input.window_path());
        snapshot.resumes = self.resumes;
        snapshot.skip_dip_ns = self.skip_dip.map(|dip| dip.started_ns);
        snapshot.retry_progress = self.hotkeys.retry_progress(now_ns);
        snapshot.restart_ns = self.restart_ns;
        snapshot.restart_animation = self.restart_animation;
        snapshot.exit_progress = self.hotkeys.exit_progress(now_ns);
        snapshot.restarts = self.restarts;
        snapshot.menu = self.menu.snapshot();
        snapshot.fail = self.fail;
        snapshot.judgements.clone_from(&self.popups);
        snapshot.smoke.clone_from(self.smoke.events());
        snapshot.ripples.clone_from(&self.ripples);
        snapshot.combo_bursts = self.sounds.combo_bursts();
        snapshot.hit_errors.clone_from(&self.hit_errors);
        snapshot.aim_errors.clone_from(&self.aim_errors);
        snapshot.judged.clone_from(&self.judged);
        snapshot.circles.capture(&self.rules);
        snapshot.sliders.capture(&self.rules);
        snapshot.spinners.capture(&self.rules, &self.spm);
        snapshot.shakes = self.shakes;
        snapshot.kiai_tracking = self.kiai.tracking(self.last_time, snapshot);
        snapshot.buttons = self.expand.buttons();
    }
}

/// Lazer's `HitObject.Kiai` of every object and the beatmap's effect points: whether a kiai
/// object is tracked for the cursor particles (`LegacyCursorParticles.Update`).
#[derive(Debug, Clone)]
struct KiaiObjects {
    objects: Vec<bool>,
    points: slam_osu::control_points::ControlPoints,
}

/// Lazer's `HitObject.control_point_leniency`.
const KIAI_LENIENCY: f64 = 1.0;

impl KiaiObjects {
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Objects/HitObject.cs (ApplyDefaultsToSelf)
    fn new(beatmap: &Beatmap) -> Self {
        let points = beatmap.control_points.clone();
        let objects = beatmap
            .hit_objects
            .iter()
            .map(|o| points.effect_point_at(o.start_time + KIAI_LENIENCY).kiai)
            .collect();
        KiaiObjects { objects, points }
    }

    /// Whether at `time` it is kiai and a kiai slider or spinner of `snapshot` is tracked.
    /// Allocation-free.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacyCursorParticles.cs (Update, isTracking)
    fn tracking(&self, time: f64, snapshot: &PlaySnapshot) -> bool {
        if !self.points.effect_point_at(time).kiai {
            return false;
        }
        let kiai = |index: u32| self.objects.get(index as usize).copied().unwrap_or(false);
        snapshot
            .sliders
            .as_slice()
            .iter()
            .any(|s| s.tracking && kiai(s.index))
            || snapshot
                .spinners
                .as_slice()
                .iter()
                .any(|s| s.live.tracking && kiai(s.live.index))
    }
}

// Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Primitives/RectangleF.cs (Contains)
/// Whether the click-to-resume cursor at `target` is hovered by the cursor at `at`: its
/// square hit area, as the framework's rectangle (left and top edges inside).
pub(crate) fn hovers(target: Vec2, at: Vec2) -> bool {
    let half = RESUME_CURSOR_SIZE / 2.0;
    let (left, top) = (target.x - half, target.y - half);
    left <= at.x
        && at.x < left + RESUME_CURSOR_SIZE
        && top <= at.y
        && at.y < top + RESUME_CURSOR_SIZE
}

// ---- Draw side ----

/// Skin textures of a play, by element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Element {
    Circle,
    Overlay,
    Approach,
    /// `sliderstartcircle` and its overlay; requested only when the skin has it.
    HeadCircle,
    HeadOverlay,
    /// `sliderendcircle` and its overlay; requested only when the skin has it.
    TailCircle,
    TailOverlay,
    /// `sliderscorepoint`.
    ScorePoint,
    /// `reversearrow`.
    ReverseArrow,
    /// `sliderb-nd` and `sliderb-spec` of the skin that provides the ball.
    BallNd,
    BallSpec,
    /// `cursor`, `cursormiddle` of the skin with `cursor`, `cursortrail` of the skin with it.
    Cursor,
    CursorMiddle,
    CursorTrail,
    /// `cursor-smoke` and `cursor-ripple` of the first skin with them (ADR-0159).
    CursorSmoke,
    CursorRipple,
    /// `star2`, the first skin with it (`OsuLegacySkinTransformer`, `CursorParticles`).
    Star2,
    Digit(u8),
    /// A legacy spinner texture.
    Spinner(SpinnerPart),
}

/// The textures of legacy spinners.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpinnerPart {
    Background,
    Circle,
    Metre,
    Glow,
    Bottom,
    Top,
    Middle2,
    Middle,
    Approach,
    Spin,
    Clear,
    Rpm,
}

impl SpinnerPart {
    fn name(self) -> &'static str {
        match self {
            SpinnerPart::Background => "spinner-background",
            SpinnerPart::Circle => "spinner-circle",
            SpinnerPart::Metre => "spinner-metre",
            SpinnerPart::Glow => "spinner-glow",
            SpinnerPart::Bottom => "spinner-bottom",
            SpinnerPart::Top => "spinner-top",
            SpinnerPart::Middle2 => "spinner-middle2",
            SpinnerPart::Middle => "spinner-middle",
            SpinnerPart::Approach => "spinner-approachcircle",
            SpinnerPart::Spin => "spinner-spin",
            SpinnerPart::Clear => "spinner-clear",
            SpinnerPart::Rpm => "spinner-rpm",
        }
    }

    fn slot(self, textures: &mut SpinnerTextures) -> &mut Option<SkinSprite> {
        match self {
            SpinnerPart::Background => &mut textures.background,
            SpinnerPart::Circle => &mut textures.circle,
            SpinnerPart::Metre => &mut textures.metre,
            SpinnerPart::Glow => &mut textures.glow,
            SpinnerPart::Bottom => &mut textures.bottom,
            SpinnerPart::Top => &mut textures.top,
            SpinnerPart::Middle2 => &mut textures.middle2,
            SpinnerPart::Middle => &mut textures.middle,
            SpinnerPart::Approach => &mut textures.approach,
            SpinnerPart::Spin => &mut textures.spin,
            SpinnerPart::Clear => &mut textures.clear,
            SpinnerPart::Rpm => &mut textures.rpm,
        }
    }
}

const ELEMENTS: [Element; 39] = [
    Element::Circle,
    Element::Overlay,
    Element::Approach,
    Element::HeadCircle,
    Element::HeadOverlay,
    Element::TailCircle,
    Element::TailOverlay,
    Element::ScorePoint,
    Element::ReverseArrow,
    Element::BallNd,
    Element::BallSpec,
    Element::Cursor,
    Element::CursorMiddle,
    Element::CursorTrail,
    Element::CursorSmoke,
    Element::CursorRipple,
    Element::Star2,
    Element::Digit(0),
    Element::Digit(1),
    Element::Digit(2),
    Element::Digit(3),
    Element::Digit(4),
    Element::Digit(5),
    Element::Digit(6),
    Element::Digit(7),
    Element::Digit(8),
    Element::Digit(9),
    Element::Spinner(SpinnerPart::Background),
    Element::Spinner(SpinnerPart::Circle),
    Element::Spinner(SpinnerPart::Metre),
    Element::Spinner(SpinnerPart::Glow),
    Element::Spinner(SpinnerPart::Bottom),
    Element::Spinner(SpinnerPart::Top),
    Element::Spinner(SpinnerPart::Middle2),
    Element::Spinner(SpinnerPart::Middle),
    Element::Spinner(SpinnerPart::Approach),
    Element::Spinner(SpinnerPart::Spin),
    Element::Spinner(SpinnerPart::Clear),
    Element::Spinner(SpinnerPart::Rpm),
];

/// A requested skin texture with the pixel density of its file.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Requested {
    handle: TextureHandle,
    scale: f32,
}

/// Why skin textures could not be requested.
#[derive(Debug, thiserror::Error)]
pub enum RequestError {
    #[error("{path}: {source}")]
    Read {
        path: std::path::PathBuf,
        source: std::io::Error,
    },
    #[error("texture request rejected: {0}")]
    Rejected(#[from] slam_render::upload::Rejected),
    #[error("white texture request rejected: {0}")]
    PixelsRejected(#[from] slam_render::upload::Rejected<Image>),
}

/// The skin image check of a play (ADR-0110): an image decodes when it reads and decodes
/// within `limits`, the texture loader's ([`TextureLoaderConfig::image_limits`]). A file that
/// fails is logged here, once, and skin lookups then treat it as missing.
///
/// [`TextureLoaderConfig::image_limits`]: slam_render::upload::TextureLoaderConfig::image_limits
pub fn skin_image_check(limits: ImageLimits) -> ImageCheck {
    // Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Textures/TextureLoaderStore.cs
    ImageCheck::new(move |path| {
        let decoded = std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| decode_image(&bytes, limits).map_err(|e| e.to_string()));
        decoded
            .inspect_err(|e| {
                tracing::warn!(path = %path.display(), "skin image treated as missing: {e}");
            })
            .is_ok()
    })
}

/// The display size of the image `file` (pixels over its density), read off the disk;
/// `None` when it does not decode within the texture loader's `limits`.
fn image_size(file: &TextureFile, limits: ImageLimits) -> Option<[f32; 2]> {
    let bytes = std::fs::read(&file.path).ok()?;
    let image = decode_image(&bytes, limits).ok()?;
    Some([
        image.size.width as f32 / file.scale,
        image.size.height as f32 / file.scale,
    ])
}

/// Reads `file` and queues it for upload into the atlas.
fn request_file(
    requests: &mut TextureRequests,
    file: &TextureFile,
) -> Result<Requested, RequestError> {
    request_file_as(requests, file, TextureKind::Atlas)
}

/// Reads `file` and queues it for upload as `kind`.
fn request_file_as(
    requests: &mut TextureRequests,
    file: &TextureFile,
    kind: TextureKind,
) -> Result<Requested, RequestError> {
    let bytes = std::fs::read(&file.path).map_err(|source| RequestError::Read {
        path: file.path.clone(),
        source,
    })?;
    let handle = requests.load(bytes, kind)?;
    Ok(Requested {
        handle,
        scale: file.scale,
    })
}

/// Side of the white image the HUD's rectangles tint: the atlas border keeps its edge
/// texels white, a few pixels keep filtering inside.
const WHITE_SIDE: u32 = 4;

/// The skin textures of a play: requested once, looked up every frame.
#[derive(Debug, Clone)]
pub struct PlayTextures {
    requested: [Option<Requested>; ELEMENTS.len()],
    white: TextureHandle,
    /// The hit error meters' disc, gradient and triangle.
    disc: TextureHandle,
    gradient: TextureHandle,
    triangle: TextureHandle,
    outline: TextureHandle,
    /// Whether slider heads use `sliderstartcircle` rather than the hit circle's textures.
    head_prefix: bool,
    /// Whether slider tails use `sliderendcircle` rather than the hit circle's textures.
    tail_prefix: bool,
    /// The frames of the slider ball.
    ball: Vec<Requested>,
    /// The frames of the follow circle and their length.
    follow: Vec<Requested>,
    follow_frame_length: f64,
    /// The frames of the follow points and their length.
    follow_points: Vec<Requested>,
    follow_point_frame_length: f64,
    combo_bursts: Vec<Requested>,
    combo_burst_shuffle: bool,
    cursor: CursorSkinConfig,
    /// The judgement popups' frames and particles, by `judgements::slot`.
    judgements: [RequestedPiece; PIECE_SLOTS],
    lighting: Option<Requested>,
    /// The score and combo fonts and the health bar.
    hud: HudRequests,
    /// The song progress's ring.
    ring: TextureHandle,
    /// The stable pause and fail menus' images, in [`PAUSE_IMAGES`] order (ADR-0122).
    pause: [Option<Requested>; PAUSE_IMAGES.len()],
    /// The display sizes of stable's three pause buttons, read when requested: the update
    /// side lays them out without the uploads.
    pause_sizes: [Option<[f32; 2]>; 3],
    /// The service elements' images, in [`SERVICE_IMAGES`] order (ADR-0140).
    service: [Option<Requested>; SERVICE_IMAGES.len()],
}

/// The skin images of the service elements (ADR-0140): the countdown's steps, the warning
/// arrow, the section pass and fail.
pub const SERVICE_IMAGES: [&str; COUNTDOWN_STEPS + 3] = [
    COUNTDOWN_IMAGES[0],
    COUNTDOWN_IMAGES[1],
    COUNTDOWN_IMAGES[2],
    COUNTDOWN_IMAGES[3],
    COUNTDOWN_IMAGES[4],
    "play-warningarrow",
    "section-pass",
    "section-fail",
];

/// The skin images of stable's pause and fail menus (ADR-0122): the backgrounds, then the
/// buttons in the order the pause menu shows them.
// Ported from McOsu db2add2: src/App/Osu/OsuSkin.cpp (load)
pub const PAUSE_IMAGES: [&str; 5] = [
    "pause-overlay",
    "fail-background",
    "pause-continue",
    "pause-retry",
    "pause-back",
];

/// The requested textures of one result's popup.
#[derive(Debug, Clone, Default)]
struct RequestedPiece {
    kind: PieceKind,
    frames: Vec<Requested>,
    frame_length: f64,
    particle: Option<Requested>,
}

/// Whether a circle piece looked up with `prefix` (`sliderstartcircle`, `sliderendcircle`) uses
/// it: when the skin that provides `hitcircle` has it, otherwise the piece falls back to
/// `hitcircle`, overlay included.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacyMainCirclePiece.cs (load)
fn uses_prefix(skins: SkinView<'_>, prefix: &str) -> bool {
    match skins.find_provider(|s| s.texture("hitcircle").is_some()) {
        Some(provider) => skins.skin(provider).texture(prefix).is_some(),
        None => skins.texture(prefix).is_some(),
    }
}

impl PlayTextures {
    /// Reads the textures of hit circles, slider heads, tails, ticks, reverse arrows, balls and
    /// follow circles, follow points, legacy spinners and the cursor from `skins` and queues them for upload
    /// with a white image for the HUD. Missing ones are not drawn. Does file I/O: call it off the hot paths.
    /// `layers` are the HUD layout's own sprite folders (ADR-0196).
    pub fn request(
        skins: &SkinChain,
        layers: &HudLayers,
        requests: &mut TextureRequests,
        limits: ImageLimits,
    ) -> Result<PlayTextures, RequestError> {
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/LegacySkinExtensions.cs (GetFontPrefix)
        // Each element is looked up in its own view of the chain: a skin profile may take it
        // from another skin (ADR-0192).
        let numbers = skins.element("combo-numbers");
        let prefix = numbers
            .config(|s| s.setting("HitCirclePrefix").map(str::to_owned))
            .map_or_else(|| "default".to_owned(), |f| f.value);
        let heads = skins.element("slider-start-circle");
        let tails = skins.element("slider-end-circle");
        let head_prefix = uses_prefix(heads, "sliderstartcircle");
        let tail_prefix = uses_prefix(tails, "sliderendcircle");
        let ball_view = skins.element("slider-ball");
        let ball_skin = BallStyle::provider(skins).map(|p| ball_view.skin(p));
        let cursor_sources = CursorSources::new(skins);
        let cursor_view = skins.element("cursor");
        let trail_view = skins.element("cursor-trail");
        let mut requested = [None; ELEMENTS.len()];
        for (slot, element) in requested.iter_mut().zip(ELEMENTS) {
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacySliderBall.cs (load)
            let ball_layer = match element {
                Element::BallNd => Some("sliderb-nd"),
                Element::BallSpec => Some("sliderb-spec"),
                _ => None,
            };
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacyCursor.cs (load)
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacyCursorTrail.cs (load)
            let cursor_piece = match element {
                Element::Cursor => {
                    Some((cursor_sources.cursor.map(|s| cursor_view.skin(s)), "cursor"))
                }
                Element::CursorMiddle => Some((
                    cursor_sources.cursor.map(|s| cursor_view.skin(s)),
                    "cursormiddle",
                )),
                Element::CursorTrail => Some((
                    cursor_sources.trail.map(|s| trail_view.skin(s)),
                    "cursortrail",
                )),
                _ => None,
            };
            let layer = ball_layer.map(|name| (ball_skin, name)).or(cursor_piece);
            if let Some((skin, name)) = layer {
                if let Some(file) = skin.and_then(|skin| skin.texture(name)) {
                    *slot = Some(request_file(requests, &file)?);
                }
                continue;
            }
            let name = match element {
                Element::Circle => "hitcircle".to_owned(),
                Element::Overlay => "hitcircleoverlay".to_owned(),
                Element::Approach => "approachcircle".to_owned(),
                Element::HeadCircle if head_prefix => "sliderstartcircle".to_owned(),
                Element::HeadOverlay if head_prefix => "sliderstartcircleoverlay".to_owned(),
                Element::TailCircle if tail_prefix => "sliderendcircle".to_owned(),
                Element::TailOverlay if tail_prefix => "sliderendcircleoverlay".to_owned(),
                Element::HeadCircle
                | Element::HeadOverlay
                | Element::TailCircle
                | Element::TailOverlay => continue,
                Element::ScorePoint => "sliderscorepoint".to_owned(),
                // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/OsuLegacySkinTransformer.cs (CursorSmoke, CursorRipple)
                Element::CursorSmoke => "cursor-smoke".to_owned(),
                Element::CursorRipple => "cursor-ripple".to_owned(),
                Element::Star2 => "star2".to_owned(),
                Element::ReverseArrow => "reversearrow".to_owned(),
                Element::BallNd
                | Element::BallSpec
                | Element::Cursor
                | Element::CursorMiddle
                | Element::CursorTrail => continue,
                Element::Digit(d) => format!("{prefix}-{d}"),
                Element::Spinner(part) => part.name().to_owned(),
            };
            // Digits are looked up in their element's view; other names find their element in
            // the registry (`SkinChain::texture`).
            let found = match element {
                Element::Digit(_) => numbers.texture(&name),
                _ => skins.texture(&name),
            };
            let Some(found) = found else {
                continue;
            };
            *slot = Some(request_file(requests, &found.value)?);
        }
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacySliderBall.cs (load)
        let ball_options = AnimationOptions {
            animatable: true,
            looping: true,
            apply_config_frame_rate: false,
            separator: "",
        };
        let ball_frames = ball_skin
            .and_then(|skin| skin.animation("sliderb", ball_options))
            .map_or_else(Vec::new, |a| a.frames);
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/OsuLegacySkinTransformer.cs (SliderFollowCircle)
        let follow_options = AnimationOptions {
            animatable: true,
            looping: true,
            apply_config_frame_rate: true,
            separator: "-",
        };
        let follow_animation = skins.animation("sliderfollowcircle", follow_options);
        let follow_frame_length = follow_animation
            .as_ref()
            .map_or(SIXTY_FRAME_TIME, |a| a.value.frame_length_ms);
        let follow_frames = follow_animation.map_or_else(Vec::new, |a| a.value.frames);
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/OsuLegacySkinTransformer.cs (FollowPoint)
        let follow_point_animation = skins.animation("followpoint", follow_options);
        let follow_point_frame_length = follow_point_animation
            .as_ref()
            .map_or(SIXTY_FRAME_TIME, |a| a.value.frame_length_ms);
        let follow_point_frames = follow_point_animation.map_or_else(Vec::new, |a| a.value.frames);
        let request_frames = |requests: &mut TextureRequests, frames: &[TextureFile]| {
            frames
                .iter()
                .take(MAX_ANIMATION_FRAMES)
                .map(|f| request_file(requests, f))
                .collect::<Result<Vec<_>, _>>()
        };
        let ball = request_frames(requests, &ball_frames)?;
        let follow = request_frames(requests, &follow_frames)?;
        let follow_points = request_frames(requests, &follow_point_frames)?;
        let mut judgements: [RequestedPiece; PIECE_SLOTS] = Default::default();
        let mut frame_count = 0;
        for (slot, source) in judgements.iter_mut().zip(piece_sources(skins)) {
            // The pieces share the frame budget; one past it is not drawn.
            let frames = source.frames.len().min(MAX_ANIMATION_FRAMES);
            if frame_count + frames > MAX_JUDGEMENT_FRAMES {
                tracing::warn!(
                    frames,
                    "judgement animation over the frame budget, not drawn"
                );
                continue;
            }
            frame_count += frames;
            *slot = RequestedPiece {
                kind: source.kind,
                frames: request_frames(requests, &source.frames)?,
                frame_length: source.frame_length,
                particle: source
                    .particle
                    .map(|p| request_file(requests, &p))
                    .transpose()?,
            };
        }
        let lighting = skins
            .texture("lighting")
            .map(|f| request_file(requests, &f.value))
            .transpose()?;
        let side = WHITE_SIDE as usize;
        let white = requests.load_pixels(
            Image {
                size: Extent {
                    width: WHITE_SIDE,
                    height: WHITE_SIDE,
                },
                pixels: vec![u8::MAX; side * side * 4],
            },
            TextureKind::Atlas,
        )?;
        let disc = requests.load_pixels(disc_image(), TextureKind::Atlas)?;
        let gradient = requests.load_pixels(gradient_image(), TextureKind::Atlas)?;
        let triangle = requests.load_pixels(triangle_image(), TextureKind::Atlas)?;
        let outline = requests.load_pixels(outline_image(), TextureKind::Atlas)?;
        let ring = requests.load_pixels(ring_image(), TextureKind::Atlas)?;
        let hud = HudRequests::request(skins, layers, requests, limits)?;
        let mut pause = [None; PAUSE_IMAGES.len()];
        let mut pause_sizes = [None; 3];
        for (index, (slot, name)) in pause.iter_mut().zip(PAUSE_IMAGES).enumerate() {
            if let Some(found) = skins.texture(name) {
                if let Some(size) = index.checked_sub(2).and_then(|i| pause_sizes.get_mut(i)) {
                    *size = image_size(&found.value, limits);
                }
                // The backgrounds fill the screen: too large for the atlas.
                let kind = if name.ends_with("overlay") || name.ends_with("background") {
                    TextureKind::Standalone
                } else {
                    TextureKind::Atlas
                };
                *slot = Some(request_file_as(requests, &found.value, kind)?);
            }
        }
        let mut service = [None; SERVICE_IMAGES.len()];
        for (slot, name) in service.iter_mut().zip(SERVICE_IMAGES) {
            if let Some(found) = skins.texture(name) {
                // The countdown and the sections can be large: kept out of the atlas.
                let kind = if name == "play-warningarrow" {
                    TextureKind::Atlas
                } else {
                    TextureKind::Standalone
                };
                *slot = Some(request_file_as(requests, &found.value, kind)?);
            }
        }
        let burst_skin = skins.element("combo-burst");
        // The numbered images are alternatives: their animation framerate is irrelevant.
        let mut combo_bursts = Vec::new();
        if let Some(found) = burst_skin.animation(
            "comboburst",
            AnimationOptions {
                animatable: true,
                ..AnimationOptions::default()
            },
        ) {
            for file in found.value.frames.iter().take(MAX_ANIMATION_FRAMES) {
                combo_bursts.push(request_file_as(requests, file, TextureKind::Standalone)?);
            }
        }
        let combo_burst_shuffle = burst_skin
            .config(|skin| skin.setting_bool("ComboBurstRandom"))
            .is_some_and(|found| found.value);
        Ok(PlayTextures {
            requested,
            white,
            disc,
            gradient,
            triangle,
            outline,
            head_prefix,
            tail_prefix,
            ball,
            follow,
            follow_frame_length,
            follow_points,
            follow_point_frame_length,
            combo_bursts,
            combo_burst_shuffle,
            cursor: CursorSkinConfig::new(skins),
            judgements,
            lighting,
            hud,
            ring,
            pause,
            pause_sizes,
            service,
        })
    }

    /// The display size of a `play-skip` frame, if the skins have one (ADR-0141).
    pub fn skip_size(&self) -> Option<[f32; 2]> {
        self.hud.skip_size
    }

    /// The display sizes of stable's three pause buttons when the skins have them all:
    /// without them stable's pause menu shows SLAM's (ADR-0122).
    pub fn stable_pause_sizes(&self) -> Option<[[f32; 2]; 3]> {
        let [a, b, c] = self.pause_sizes;
        Some([a?, b?, c?])
    }

    /// The textures uploaded by this frame; pending and failed ones are `None`.
    pub fn resolve(&self, uploads: &TextureUploads) -> FrameTextures {
        let mut frame = FrameTextures::default();
        frame.cursor.config = self.cursor;
        if let TextureState::Ready(region) = uploads.get(self.white) {
            frame.white = Some(region);
        }
        if let TextureState::Ready(disc) = uploads.get(self.disc) {
            frame.disc = Some(disc);
        }
        if let (
            Some(white),
            TextureState::Ready(disc),
            TextureState::Ready(gradient),
            TextureState::Ready(triangle),
            TextureState::Ready(outline),
        ) = (
            frame.white,
            uploads.get(self.disc),
            uploads.get(self.gradient),
            uploads.get(self.triangle),
            uploads.get(self.outline),
        ) {
            frame.meter = Some(MeterTextures {
                white,
                disc,
                gradient,
                triangle,
                outline,
            });
        }
        for (requested, element) in self.requested.iter().zip(ELEMENTS) {
            let Some(r) = requested else { continue };
            let TextureState::Ready(region) = uploads.get(r.handle) else {
                continue;
            };
            match element {
                Element::Circle => frame.circles.circle = Some(SkinSprite::circle(region, r.scale)),
                Element::Overlay => {
                    frame.circles.overlay = Some(SkinSprite::circle(region, r.scale))
                }
                Element::Approach => {
                    let sprite = SkinSprite::circle(region, r.scale);
                    let clear = uploads.clear_radius(r.handle);
                    frame.circles.approach_hole = sprite.hole(clear, r.scale);
                    frame.circles.approach = Some(sprite);
                }
                Element::HeadCircle => {
                    frame.sliders.head.circle = Some(SkinSprite::circle(region, r.scale))
                }
                Element::HeadOverlay => {
                    frame.sliders.head.overlay = Some(SkinSprite::circle(region, r.scale))
                }
                Element::TailCircle => {
                    frame.sliders.tail.circle = Some(SkinSprite::circle(region, r.scale))
                }
                Element::TailOverlay => {
                    frame.sliders.tail.overlay = Some(SkinSprite::circle(region, r.scale))
                }
                // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/OsuLegacySkinTransformer.cs (SliderScorePoint)
                Element::ScorePoint => {
                    frame.sliders.tick = Some(SkinSprite::new(region, r.scale, OBJECT_SIZE))
                }
                // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacyReverseArrow.cs (load)
                Element::ReverseArrow => {
                    frame.sliders.arrow = Some(SkinSprite::new(region, r.scale, OBJECT_SIZE * 2.0))
                }
                Element::BallNd => {
                    frame.sliders.ball_nd = Some(SkinSprite::new(
                        region,
                        r.scale,
                        MAX_FOLLOW_CIRCLE_AREA_SIZE,
                    ))
                }
                Element::BallSpec => {
                    frame.sliders.ball_spec = Some(SkinSprite::new(
                        region,
                        r.scale,
                        MAX_FOLLOW_CIRCLE_AREA_SIZE,
                    ))
                }
                Element::Cursor => {
                    frame.cursor.cursor = Some(SkinSprite::new(region, r.scale, f32::MAX))
                }
                Element::CursorMiddle => {
                    frame.cursor.middle = Some(SkinSprite::new(region, r.scale, f32::MAX))
                }
                Element::CursorTrail => {
                    frame.cursor.trail = Some(SkinSprite::new(region, r.scale, f32::MAX))
                }
                Element::CursorSmoke => {
                    frame.cursor.smoke = Some(SkinSprite::new(region, r.scale, f32::MAX))
                }
                Element::CursorRipple => {
                    frame.cursor.ripple = Some(SkinSprite::new(region, r.scale, f32::MAX))
                }
                Element::Star2 => {
                    frame.cursor.star = Some(SkinSprite::new(region, r.scale, f32::MAX))
                }
                Element::Digit(d) => {
                    frame.circles.digits[usize::from(d)] = Some(SkinSprite::digit(region, r.scale))
                }
                // Legacy spinner sprites are not cropped.
                Element::Spinner(part) => {
                    *part.slot(&mut frame.spinners) =
                        Some(SkinSprite::new(region, r.scale, f32::MAX))
                }
            }
        }
        // An animation is drawn once all its frames are uploaded.
        let animation = |frames: &[Requested], frame_length, max_size| {
            let sprites = frames.iter().map(|r| match uploads.get(r.handle) {
                TextureState::Ready(region) => Some(SkinSprite::within(region, r.scale, max_size)),
                _ => None,
            });
            if sprites.clone().all(|s| s.is_some()) {
                AnimationSprites::new(sprites.flatten(), frame_length)
            } else {
                AnimationSprites::default()
            }
        };
        // The ball's frame length depends on the slider: see `BallPose::frame_length`.
        let follow_area = Vec2::new(MAX_FOLLOW_CIRCLE_AREA_SIZE, MAX_FOLLOW_CIRCLE_AREA_SIZE);
        frame.sliders.ball = animation(&self.ball, SIXTY_FRAME_TIME, follow_area);
        frame.sliders.follow = animation(&self.follow, self.follow_frame_length, follow_area);
        frame.follow_points = animation(
            &self.follow_points,
            self.follow_point_frame_length,
            MAX_FOLLOW_POINT_SIZE,
        );
        frame.combo_bursts = ComboBurstTextures::new(
            self.combo_bursts
                .iter()
                .map(|r| match uploads.get(r.handle) {
                    TextureState::Ready(region) => Some(SkinSprite::new(region, r.scale, f32::MAX)),
                    _ => None,
                }),
            self.combo_burst_shuffle,
        );
        if !self.head_prefix {
            frame.sliders.head = PieceTextures::from(&frame.circles);
        }
        if !self.tail_prefix {
            frame.sliders.tail = PieceTextures::from(&frame.circles);
        }
        self.resolve_judgements(uploads, &mut frame.judgements);
        frame.hud = self.hud.resolve(uploads);
        frame.hud.disc = frame.disc;
        if let TextureState::Ready(ring) = uploads.get(self.ring) {
            frame.hud.ring = Some(ring);
        }
        for (sprite, requested) in frame.pause.images.iter_mut().zip(&self.pause) {
            *sprite = requested.and_then(|r| match uploads.get(r.handle) {
                TextureState::Ready(region) => Some(SkinSprite::new(region, r.scale, f32::MAX)),
                _ => None,
            });
        }
        let service = self.service.map(|requested| {
            requested.and_then(|r| match uploads.get(r.handle) {
                TextureState::Ready(region) => Some(SkinSprite::new(region, r.scale, f32::MAX)),
                _ => None,
            })
        });
        let [ready, three, two, one, go, arrow, pass, fail] = service;
        frame.service = ServiceTextures {
            countdown: [ready, three, two, one, go],
            warning_arrow: arrow,
            section_pass: pass,
            section_fail: fail,
        };
        // The spinners' counters are in the score font too.
        frame.spinners.score_digits = frame.hud.score.digits;
        frame
    }

    /// The popup textures uploaded by this frame: a piece is drawn once all its textures are.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/LegacySkinExtensions.cs (GetAnimation)
    fn resolve_judgements(&self, uploads: &TextureUploads, textures: &mut JudgementTextures) {
        // Neither popups nor the lighting are cropped (no `maxSize`).
        let sprite = |r: &Requested| match uploads.get(r.handle) {
            TextureState::Ready(region) => Some(SkinSprite::new(region, r.scale, f32::MAX)),
            _ => None,
        };
        textures.lighting = self.lighting.as_ref().and_then(sprite);
        let mut next = 0;
        for (piece, out) in self.judgements.iter().zip(&mut textures.pieces) {
            let start = next;
            let mut ready = true;
            for r in &piece.frames {
                textures.frames[next] = sprite(r);
                ready &= textures.frames[next].is_some();
                next += 1;
            }
            let particle = piece.particle.as_ref().map(sprite);
            ready &= particle.is_none_or(|p| p.is_some());
            if ready && !piece.frames.is_empty() {
                *out = PieceSprites {
                    kind: piece.kind,
                    // The request kept the frames within `MAX_JUDGEMENT_FRAMES`.
                    frames: (start as u16, piece.frames.len() as u16),
                    frame_length: piece.frame_length,
                    particle: particle.flatten(),
                };
            }
        }
    }

    /// Requests whose file was found in the skins, animation frames included.
    pub fn found(&self) -> usize {
        let judgements: usize = self
            .judgements
            .iter()
            .map(|p| p.frames.len() + usize::from(p.particle.is_some()))
            .sum();
        self.requested.iter().flatten().count()
            + self.ball.len()
            + self.follow.len()
            + self.follow_points.len()
            + self.combo_bursts.len()
            + judgements
            + usize::from(self.lighting.is_some())
            + self.hud.found()
            + self.pause.iter().flatten().count()
            + self.service.iter().flatten().count()
    }
}

/// The requested textures of a legacy font and its overlap.
#[derive(Debug, Clone, Default)]
struct FontRequests {
    /// The digits, then the characters of [`legacy_text::SYMBOLS`].
    glyphs: [Option<Requested>; legacy_text::GLYPHS],
    overlap: f32,
}

impl FontRequests {
    /// The font with `prefix` (`{prefix}-0`, ...): each character is looked up through the
    /// whole chain (`LegacyGlyphStore`).
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/LegacySpriteText.cs (LegacyGlyphStore.Get)
    fn request(
        skins: SkinView<'_>,
        requests: &mut TextureRequests,
        prefix: &str,
        overlap: f32,
    ) -> Result<FontRequests, RequestError> {
        let mut glyphs = [None; legacy_text::GLYPHS];
        for (slot, name) in glyphs.iter_mut().zip(legacy_text::glyph_names(prefix)) {
            if let Some(found) = skins.texture(&name) {
                *slot = Some(request_file(requests, &found.value)?);
            }
        }
        Ok(FontRequests { glyphs, overlap })
    }

    fn resolve(&self, uploads: &TextureUploads) -> FontSprites {
        let mut loaded = true;
        let mut sprite = |r: &Option<Requested>| {
            let r = r.as_ref()?;
            glyph_sprite(uploads.get(r.handle), r.scale, &mut loaded)
        };
        let mut font = FontSprites {
            overlap: self.overlap,
            ..FontSprites::default()
        };
        for (out, r) in font.digits.iter_mut().zip(&self.glyphs[..10]) {
            *out = sprite(r);
        }
        for (out, r) in font.symbols.iter_mut().zip(&self.glyphs[10..]) {
            *out = sprite(r);
        }
        font.loaded = loaded;
        font
    }

    fn found(&self) -> usize {
        self.glyphs.iter().flatten().count()
    }
}

/// The sprite of a requested glyph in `state`: a failed one is missing, a pending one
/// clears `loaded` (the font is not drawn yet).
fn glyph_sprite(state: TextureState, scale: f32, loaded: &mut bool) -> Option<SkinSprite> {
    match state {
        TextureState::Ready(region) => Some(SkinSprite::new(region, scale, f32::MAX)),
        TextureState::Failed(_) => None,
        TextureState::Pending => {
            *loaded = false;
            None
        }
    }
}

/// A health bar texture in `state`: the sprite once ready. Anything else unsets `ready`
/// (the skin's bar is not drawn); one still uploading also sets `pending` (ADR-0191).
fn health_sprite(
    state: TextureState,
    scale: f32,
    ready: &mut bool,
    pending: &mut bool,
) -> Option<SkinSprite> {
    match state {
        TextureState::Ready(region) => Some(SkinSprite::new(region, scale, f32::MAX)),
        TextureState::Pending => {
            *ready = false;
            *pending = true;
            None
        }
        TextureState::Failed(_) => {
            *ready = false;
            None
        }
    }
}

/// The requested textures of the health bar, all from the first skin with `scorebar-bg`.
#[derive(Debug, Clone, Default)]
struct HealthRequests {
    background: Option<Requested>,
    fill: Vec<Requested>,
    frame_length: f64,
    /// `None` without a skin; the new style's marker, or the old style's three.
    marker: Option<HealthMarkerRequests>,
}

#[derive(Debug, Clone)]
enum HealthMarkerRequests {
    New(Option<Requested>),
    Old([Option<Requested>; 3]),
}

impl HealthRequests {
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/LegacyHealthDisplay.cs (load, LegacyFill, LegacyOldStyleMarker, LegacyNewStyleMarker)
    /// `skins` is the view of the `health-bar` element.
    fn request(
        skins: SkinView<'_>,
        requests: &mut TextureRequests,
    ) -> Result<HealthRequests, RequestError> {
        let Some(provider) = skins.find_provider(|s| s.texture("scorebar-bg").is_some()) else {
            return Ok(HealthRequests::default());
        };
        let skin = skins.skin(provider);
        let mut request = |name: &str| {
            skin.texture(name)
                .map(|f| request_file(requests, &f))
                .transpose()
        };
        let background = request("scorebar-bg")?;
        // The marker decides the style.
        let marker = if skin.texture("scorebar-marker").is_some() {
            HealthMarkerRequests::New(request("scorebar-marker")?)
        } else {
            HealthMarkerRequests::Old([
                request("scorebar-ki")?,
                request("scorebar-kidanger")?,
                request("scorebar-kidanger2")?,
            ])
        };
        let options = AnimationOptions {
            animatable: true,
            looping: true,
            apply_config_frame_rate: true,
            separator: "-",
        };
        let animation = skin.animation("scorebar-colour", options);
        let frame_length = animation
            .as_ref()
            .map_or(SIXTY_FRAME_TIME, |a| a.frame_length_ms);
        let fill = animation
            .map_or_else(Vec::new, |a| a.frames)
            .iter()
            .take(MAX_FILL_FRAMES)
            .map(|f| request_file(requests, f))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(HealthRequests {
            background,
            fill,
            frame_length,
            marker: Some(marker),
        })
    }

    /// The textures once all of them are uploaded; none before, marked pending while any
    /// is still on its way (the HUD then draws nothing rather than its plain bar).
    fn resolve(&self, uploads: &TextureUploads) -> HealthTextures {
        let mut ready = true;
        let mut pending = false;
        let mut sprite =
            |r: &Requested| health_sprite(uploads.get(r.handle), r.scale, &mut ready, &mut pending);
        let mut textures = HealthTextures {
            background: self.background.as_ref().and_then(&mut sprite),
            frame_length: self.frame_length,
            fill_frames: self.fill.len(),
            ..HealthTextures::default()
        };
        for (out, r) in textures.fill.iter_mut().zip(&self.fill) {
            *out = sprite(r);
        }
        textures.marker = match &self.marker {
            None => MarkerTextures::None,
            Some(HealthMarkerRequests::New(marker)) => {
                MarkerTextures::New(marker.as_ref().and_then(&mut sprite))
            }
            Some(HealthMarkerRequests::Old(ki)) => {
                MarkerTextures::Old(ki.each_ref().map(|r| r.as_ref().and_then(&mut sprite)))
            }
        };
        if ready {
            textures
        } else {
            HealthTextures {
                pending,
                ..HealthTextures::default()
            }
        }
    }

    fn found(&self) -> usize {
        let marker = match &self.marker {
            None => 0,
            Some(HealthMarkerRequests::New(m)) => usize::from(m.is_some()),
            Some(HealthMarkerRequests::Old(ki)) => ki.iter().flatten().count(),
        };
        usize::from(self.background.is_some()) + self.fill.len() + marker
    }
}

/// The requested textures of the HUD.
#[derive(Debug, Clone, Default)]
struct HudRequests {
    /// `inputoverlay-background`, `inputoverlay-key`, and `InputOverlayText`.
    key_background: Option<Requested>,
    key: Option<Requested>,
    key_text: Option<Color>,
    /// The frames of `play-skip` and their length.
    skip: Vec<Requested>,
    skip_frame_length: f64,
    /// The display size of the first frame, if it decodes.
    skip_size: Option<[f32; 2]>,
    score: FontRequests,
    /// `None` when the accuracy font is the score font.
    accuracy: Option<FontRequests>,
    /// `None` when the combo font is the score font.
    combo: Option<FontRequests>,
    combo_overlap: f32,
    /// The numbers of the hit circles, for the counters that take them.
    circle: Option<FontRequests>,
    health: HealthRequests,
    sprites: Vec<Option<Requested>>,
    /// `ranking-X-small` and the others, by [`ScoreRank`].
    ranks: [Option<Requested>; RANKS],
}

/// The `skin.ini` key of a layout's sprite folder that holds all its element had when it was
/// copied from a skin: what it lacks is not looked for in another skin (ADR-0252).
pub const WHOLE_KEY: &str = "SlamWhole";

/// The HUD's skin textures requested apart from a play's others: a layout with sprites of
/// its own takes them along when it replaces another on a scene (ADR-0252).
#[derive(Debug, Clone)]
pub struct HudSprites(HudRequests);

impl HudSprites {
    /// As [`PlayTextures::request`], for the HUD's textures only. Does file I/O.
    pub fn request(
        skins: &SkinChain,
        layers: &HudLayers,
        requests: &mut TextureRequests,
        limits: ImageLimits,
    ) -> Result<HudSprites, RequestError> {
        HudRequests::request(skins, layers, requests, limits).map(HudSprites)
    }

    /// Puts the textures uploaded so far in place of the HUD's in `frame`; the images every
    /// HUD shares stay.
    pub fn resolve_into(&self, uploads: &TextureUploads, frame: &mut FrameTextures) {
        frame.hud = HudTextures {
            disc: frame.hud.disc,
            ring: frame.hud.ring,
            ..self.0.resolve(uploads)
        };
        frame.spinners.score_digits = frame.hud.score.digits;
    }

    /// The display size of the first `play-skip` frame, if it decodes.
    pub fn skip_size(&self) -> Option<[f32; 2]> {
        self.0.skip_size
    }
}

/// The own sprite folders of a HUD layout's elements, loaded as skins (ADR-0196): each is
/// looked up before the skin chain for the textures and configuration of its kind of element.
#[derive(Debug, Clone, Default)]
pub struct HudLayers {
    score: Option<Skin>,
    accuracy: Option<Skin>,
    combo: Option<Skin>,
    health: Option<Skin>,
    keys: Option<Skin>,
    skip: Option<Skin>,
    /// Whether an element takes the numbers of the hit circles for its digits.
    pub circle_digits: bool,
    /// The names of the layout's images ([`is_sprite`]), each with its own folder, if any.
    sprites: Vec<(String, Option<Skin>)>,
}

impl HudLayers {
    /// Adds the next image of the layout: `name` in the folder `own`, or in the skin.
    pub fn add_sprite(&mut self, name: String, own: Option<Skin>) {
        self.sprites.push((name, own));
    }

    /// Whether elements of `kind` draw skin textures that a sprite folder can replace.
    pub fn takes(kind: &ComponentKind) -> bool {
        matches!(
            kind,
            ComponentKind::Score
                | ComponentKind::PpCounter
                | ComponentKind::Accuracy
                | ComponentKind::Combo
                | ComponentKind::Health
                | ComponentKind::KeyCounter
                | ComponentKind::SkipButton
        ) || is_sprite(kind)
    }

    /// Gives elements of `kind` the folder `skin` unless they already have one; returns
    /// whether it was taken ([`HudLayers::takes`] and the first for its kind).
    pub fn set(&mut self, kind: &ComponentKind, skin: Skin) -> bool {
        let slot = match kind {
            // The pp counter draws in the score font.
            ComponentKind::Score | ComponentKind::PpCounter => &mut self.score,
            ComponentKind::Accuracy => &mut self.accuracy,
            ComponentKind::Combo => &mut self.combo,
            ComponentKind::Health => &mut self.health,
            ComponentKind::KeyCounter => &mut self.keys,
            ComponentKind::SkipButton => &mut self.skip,
            _ => return false,
        };
        if slot.is_some() {
            return false;
        }
        *slot = Some(skin);
        true
    }

    /// Whether elements of `kind` have a folder.
    pub fn has(&self, kind: &ComponentKind) -> bool {
        self.get(kind).is_some()
    }

    fn get(&self, kind: &ComponentKind) -> Option<&Skin> {
        match kind {
            ComponentKind::Score | ComponentKind::PpCounter => self.score.as_ref(),
            ComponentKind::Accuracy => self.accuracy.as_ref(),
            ComponentKind::Combo => self.combo.as_ref(),
            ComponentKind::Health => self.health.as_ref(),
            ComponentKind::KeyCounter => self.keys.as_ref(),
            ComponentKind::SkipButton => self.skip.as_ref(),
            _ => None,
        }
    }
}

impl HudRequests {
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/LegacySkinExtensions.cs (GetFontPrefix, GetFontOverlap)
    fn request(
        skins: &SkinChain,
        layers: &HudLayers,
        requests: &mut TextureRequests,
        limits: ImageLimits,
    ) -> Result<HudRequests, RequestError> {
        // The score and combo fonts are separate elements of a skin profile (ADR-0192); each
        // HUD element may put its layout's sprite folder before them (ADR-0196).
        let layer = |kind: ComponentKind| layers.get(&kind);
        let score_view = skins
            .element("score-font")
            .with_layer(layer(ComponentKind::Score));
        let accuracy_view = skins
            .element("score-font")
            .with_layer(layer(ComponentKind::Accuracy));
        let combo_view = skins
            .element("combo-font")
            .with_layer(layer(ComponentKind::Combo));
        let setting = |view: SkinView<'_>, key: &str, default: &str| {
            view.config(|s| s.setting(key).map(str::to_owned))
                .map_or_else(|| default.to_owned(), |f| f.value)
        };
        let overlap = |view: SkinView<'_>, key: &str| {
            view.config(|s| s.setting_f32(key)).map_or(0.0, |f| f.value)
        };
        let score_prefix = setting(score_view, "ScorePrefix", "score");
        let combo_prefix = setting(combo_view, "ComboPrefix", "score");
        let score = FontRequests::request(
            score_view,
            requests,
            &score_prefix,
            overlap(score_view, "ScoreOverlap"),
        )?;
        let own_layers = layers.score.is_some() || layers.accuracy.is_some();
        let accuracy = if own_layers {
            let prefix = setting(accuracy_view, "ScorePrefix", "score");
            Some(FontRequests::request(
                accuracy_view,
                requests,
                &prefix,
                overlap(accuracy_view, "ScoreOverlap"),
            )?)
        } else {
            None
        };
        let combo_overlap = overlap(combo_view, "ComboOverlap");
        let own_fonts = skins
            .overridden()
            .any(|id| id == "score-font" || id == "combo-font")
            || layers.score.is_some()
            || layers.combo.is_some();
        let combo = if combo_prefix == score_prefix && !own_fonts {
            None
        } else {
            Some(FontRequests::request(
                combo_view,
                requests,
                &combo_prefix,
                combo_overlap,
            )?)
        };
        let numbers = skins.element("combo-numbers");
        let circle = layers
            .circle_digits
            .then(|| {
                let prefix = setting(numbers, "HitCirclePrefix", "default");
                let overlap = numbers
                    .config(|s| s.setting_f32("HitCircleOverlap"))
                    .map_or(-2.0, |f| f.value);
                FontRequests::request(numbers, requests, &prefix, overlap)
            })
            .transpose()?;
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/LegacyKeyCounterDisplay.cs (load)
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/LegacySkin.cs (InputOverlayText)
        let keys_layer = layer(ComponentKind::KeyCounter);
        let texture = |requests: &mut TextureRequests, name: &str| {
            skins
                .for_texture(name)
                .with_layer(keys_layer)
                .texture(name)
                .map(|f| request_file(requests, &f.value))
                .transpose()
        };
        let key_background = texture(requests, "inputoverlay-background")?;
        let key = texture(requests, "inputoverlay-key")?;
        let key_text = skins
            .element("key-overlay")
            .with_layer(keys_layer)
            .config(|s| s.custom_colour("InputOverlayText"))
            .map(|f| crate::spinners::rgba(f.value));
        // Ported from McOsu db2add2: src/App/Osu/OsuSkin.cpp (play-skip, animatable)
        let skip_options = AnimationOptions {
            animatable: true,
            looping: true,
            apply_config_frame_rate: true,
            separator: "-",
        };
        let skip_animation = skins
            .for_texture("play-skip")
            .with_layer(layer(ComponentKind::SkipButton))
            .animation("play-skip", skip_options)
            // A folder that says it is whole has no skip button of its own to show.
            .filter(|found| {
                found.source == slam_skin::SkinSource::Layout
                    || layer(ComponentKind::SkipButton)
                        .is_none_or(|own| own.setting_bool(WHOLE_KEY) != Some(true))
            });
        let skip_frame_length = skip_animation
            .as_ref()
            .map_or(SIXTY_FRAME_TIME, |a| a.value.frame_length_ms);
        let skip_frames = skip_animation.map_or_else(Vec::new, |a| a.value.frames);
        // The update side places the button for clicks by its first frame (ADR-0141).
        let skip_size = skip_frames.first().and_then(|f| image_size(f, limits));
        let skip = skip_frames
            .iter()
            .take(MAX_SKIP_FRAMES)
            .map(|f| request_file(requests, f))
            .collect::<Result<Vec<_>, _>>()?;
        let sprites = layers
            .sprites
            .iter()
            .take(MAX_HUD_SPRITES)
            .map(|(name, own)| {
                skins
                    .for_texture(name)
                    .with_layer(own.as_ref())
                    .texture(name)
                    .map(|found| request_file(requests, &found.value))
                    .transpose()
            })
            .collect::<Result<Vec<_>, _>>()?;
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/LegacyRankDisplay.cs (updateRank)
        let mut ranks = [None; RANKS];
        for (out, name) in ranks.iter_mut().zip(RANK_NAMES) {
            let name = format!("ranking-{name}-small");
            if let Some(found) = skins.texture(&name) {
                *out = Some(request_file(requests, &found.value)?);
            }
        }
        Ok(HudRequests {
            sprites,
            ranks,
            key_background,
            key,
            key_text,
            skip,
            skip_frame_length,
            skip_size,
            score,
            accuracy,
            combo,
            combo_overlap,
            circle,
            health: HealthRequests::request(
                skins
                    .element("health-bar")
                    .with_layer(layer(ComponentKind::Health)),
                requests,
            )?,
        })
    }

    fn resolve(&self, uploads: &TextureUploads) -> HudTextures {
        let score = self.score.resolve(uploads);
        let accuracy = self
            .accuracy
            .as_ref()
            .map_or(score, |accuracy| accuracy.resolve(uploads));
        let combo = match &self.combo {
            Some(combo) => combo.resolve(uploads),
            None => FontSprites {
                overlap: self.combo_overlap,
                ..score
            },
        };
        let circle = self.circle.as_ref();
        let circle = circle.map_or(score, |circle| circle.resolve(uploads));
        let sprite = |r: &Option<Requested>| {
            let r = r.as_ref()?;
            match uploads.get(r.handle) {
                TextureState::Ready(region) => Some(SkinSprite::new(region, r.scale, f32::MAX)),
                _ => None,
            }
        };
        let mut skip = SkipTextures {
            frame_length: self.skip_frame_length,
            ..SkipTextures::default()
        };
        // An animation is drawn once all its frames are uploaded.
        let mut ready = !self.skip.is_empty();
        for (out, r) in skip.frames.iter_mut().zip(&self.skip) {
            *out = sprite(&Some(*r));
            ready &= out.is_some();
        }
        skip.count = if ready { self.skip.len() } else { 0 };
        let mut sprites = [None; MAX_HUD_SPRITES];
        for (out, r) in sprites.iter_mut().zip(&self.sprites) {
            *out = sprite(r);
        }
        HudTextures {
            score,
            accuracy,
            combo,
            circle,
            health: self.health.resolve(uploads),
            keys: KeyOverlayTextures {
                background: sprite(&self.key_background),
                key: sprite(&self.key),
            },
            key_text: self.key_text,
            skip,
            sprites,
            ranks: self.ranks.map(|r| sprite(&r)),
            ..HudTextures::default()
        }
    }

    fn found(&self) -> usize {
        usize::from(self.key_background.is_some())
            + usize::from(self.key.is_some())
            + self.skip.len()
            + self.score.found()
            + self.accuracy.as_ref().map_or(0, FontRequests::found)
            + self.combo.as_ref().map_or(0, FontRequests::found)
            + self.circle.as_ref().map_or(0, FontRequests::found)
            + self.health.found()
    }
}

/// The textures of one frame.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FrameTextures {
    pub circles: CircleTextures,
    pub sliders: SliderTextures,
    pub spinners: SpinnerTextures,
    pub cursor: CursorTextures,
    pub judgements: JudgementTextures,
    /// The frames of `followpoint`.
    pub follow_points: AnimationSprites,
    pub combo_bursts: ComboBurstTextures,
    /// An opaque white image.
    pub white: Option<AtlasRegion>,
    /// The hit error meter's images.
    pub meter: Option<MeterTextures>,
    /// A white disc on transparent.
    pub disc: Option<AtlasRegion>,
    /// The HUD's skin textures.
    pub hud: HudTextures,
    /// Stable's pause and fail menus' images (ADR-0122).
    pub pause: PauseTextures,
    /// The countdown's, warning arrows' and sections' images (ADR-0140).
    pub service: ServiceTextures,
}

/// The images of stable's pause and fail menus, in [`PAUSE_IMAGES`] order; missing or not
/// uploaded ones are `None`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PauseTextures {
    pub images: [Option<SkinSprite>; PAUSE_IMAGES.len()],
}

/// The draw side of a play.
#[derive(Debug, Clone)]
pub struct PlayView {
    pub circles: HitCircles,
    pub sliders: HitSliders,
    pub spinners: HitSpinners,
    pub follow_points: FollowPoints,
    pub judgements: JudgementView,
    pub cursor: CursorView,
    pub resume: ResumeView,
    /// The smoke of the smoke key (ADR-0159).
    pub smoke: SmokeView,
    /// Whether presses leave ripples (lazer's `ShowCursorRipples`, ADR-0159).
    pub ripples: bool,
    /// The `star2` particles of legacy skins.
    pub particles: crate::particles::CursorParticles,
}

impl PlayView {
    /// Writes SLAM's cursor (ADR-0124) for the cursors that were set to draw as such: where
    /// the skin's textures would be, `cursor_gameplay_size` osu!pixels across at the
    /// cursor's size. Allocation-free once `shapes` has room for
    /// [`MAX_CURSOR_SHAPES`](slam_ui::cursor::MAX_CURSOR_SHAPES) twice.
    pub fn push_slam_cursors(
        &self,
        shapes: &mut slam_render::shape::ShapeBatch,
        theme: &slam_ui::theme::Theme,
        white: Option<AtlasRegion>,
    ) {
        let Some(white) = white else { return };
        for pose in [self.cursor.slam_pose(), self.resume.cursor().slam_pose()]
            .into_iter()
            .flatten()
        {
            slam_ui::cursor::push_gameplay_cursor(
                shapes,
                theme,
                white,
                pose.at,
                theme.cursor_gameplay_size * pose.scale,
                pose.expand,
            );
        }
    }

    /// Writes the ripples of `snapshot` drawn at engine time `now_ns` as lazer's default
    /// rings when they are on and the skin has no `cursor-ripple` (ADR-0159). Allocation-free
    /// once `shapes` has room for [`MAX_RIPPLE_SPRITES`](crate::ripple::MAX_RIPPLE_SPRITES).
    pub fn push_ripple_rings(
        &self,
        shapes: &mut slam_render::shape::ShapeBatch,
        layout: &PlayfieldLayout,
        snapshot: &PlaySnapshot,
        now_ns: u64,
        textures: &FrameTextures,
    ) {
        if !self.ripples || textures.cursor.ripple.is_some() || snapshot.state == PlayState::Waiting
        {
            return;
        }
        let Some(white) = textures.white else { return };
        crate::ripple::push_rings(
            shapes,
            layout,
            &snapshot.ripples,
            snapshot.time_at(now_ns),
            self.cursor.scale().scale,
            white,
        );
    }

    /// Writes the playfield's sprites of `snapshot` drawn at engine time `now_ns` on a
    /// surface laid out by `layout`, and the slider bodies to draw between them into `bodies`
    /// (cleared first); the cursor goes on top of the HUD with [`PlayView::push_cursor`].
    /// Allocation-free once `batch` has room.
    pub fn push(
        &mut self,
        batch: &mut SpriteBatch,
        bodies: &mut SliderBodies,
        layout: &PlayfieldLayout,
        snapshot: &PlaySnapshot,
        now_ns: u64,
        textures: &FrameTextures,
    ) {
        bodies.clear();
        if snapshot.state != PlayState::Waiting {
            let time = snapshot.time_at(now_ns);
            let [width, height] = layout.window_size();
            let fail = FailFrame::new(snapshot.fail, time, now_ns, width, height);
            let fail = fail.as_ref();
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/UI/OsuPlayfield.cs (OsuPlayfield)
            // The smoke is under the spinners and every other object.
            let smoke = textures.cursor.smoke.as_ref();
            self.smoke.update(
                &SmokeFrame {
                    events: &snapshot.smoke,
                    path: &snapshot.cursor_path,
                    time,
                    restarts: snapshot.restarts,
                },
                smoke,
            );
            if let Some(smoke) = smoke {
                self.smoke.push(batch, layout, time, smoke);
            }
            self.spinners.push(
                batch,
                layout,
                snapshot.spinners.as_slice(),
                time,
                &textures.spinners,
                fail,
            );
            self.follow_points
                .push(batch, layout, time, &textures.follow_points);
            let judgements = &mut self.judgements;
            judgements.update(&snapshot.judgements, snapshot.restarts, time);
            judgements.push_below(batch, layout, time, &textures.judgements);
            push_objects(
                &self.circles,
                &self.sliders,
                batch,
                bodies,
                layout,
                snapshot.circles.as_slice(),
                &snapshot.sliders,
                time,
                &snapshot.shakes,
                ObjectTextures {
                    circles: &textures.circles,
                    sliders: &textures.sliders,
                },
                fail,
            );
            judgements.push_above(batch, layout, time, &textures.judgements);
            push_approaches(
                &self.circles,
                &self.sliders,
                batch,
                layout,
                snapshot.circles.as_slice(),
                snapshot.sliders.as_slice(),
                time,
                &snapshot.shakes,
                &textures.circles,
                fail,
            );
            snapshot.combo_bursts.push(
                batch,
                [width, height],
                time,
                &textures.combo_bursts,
                textures.cursor.star,
            );
        }
    }

    /// Writes the cursor of `snapshot` drawn at engine time `now_ns` and its trail; call
    /// once a frame, the trail moves on. While resuming, gameplay's cursor and trail hide
    /// (lazer's `ActiveCursor.Hide`, the trail too here) and the resume overlay's target
    /// and cursor show instead. Allocation-free once `batch` has room for
    /// [`MAX_CURSOR_SPRITES`](crate::cursor::MAX_CURSOR_SPRITES) and
    /// [`MAX_TARGET_SPRITES`](crate::resume::MAX_TARGET_SPRITES).
    ///
    /// `pointer` is the pointer's freshest position in the window's pixels, if the caller
    /// knows it and it is inside the window: while the player moves the cursor
    /// ([`PlaySnapshot::cursor_live`]) the cursor is drawn there, not where the last tick
    /// left it (ADR-0162). The trail keeps to the tick's path.
    #[allow(clippy::too_many_arguments)]
    pub fn push_cursor(
        &mut self,
        batch: &mut SpriteBatch,
        layout: &PlayfieldLayout,
        snapshot: &PlaySnapshot,
        now_ns: u64,
        pointer: Option<Vec2>,
        textures: &FrameTextures,
    ) {
        let frame = CursorFrame {
            path: &snapshot.cursor_path,
            position: cursor_position(snapshot, layout, pointer),
            expand: snapshot.cursor_expand,
            time: snapshot.time_at(now_ns),
            restarts: snapshot.restarts,
            now_ns,
            visible: snapshot.state != PlayState::Resuming,
        };
        let ripples = self
            .ripples
            .then_some(())
            .and(textures.cursor.ripple.as_ref());
        let cursor_scale = self.cursor.scale().scale;
        self.particles.update(
            &crate::particles::ParticleFrame {
                time: frame.time,
                cursor: (frame.path.written() > 0).then_some(frame.position),
                break_time: snapshot.is_break_time,
                kiai_tracking: snapshot.kiai_tracking,
                left: snapshot.buttons[0],
                right: snapshot.buttons[1],
                restarts: snapshot.restarts,
            },
            layout,
        );
        let particles = &self.particles;
        let star = textures
            .cursor
            .star
            .as_ref()
            .filter(|_| frame.visible)
            .map(|s| crate::particles::Star::new(s, textures.cursor.config.star_colour));
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/UI/Cursor/OsuCursorContainer.cs (OsuCursorContainer)
        // The ripples, then the particles, are between the trail and the cursor.
        self.cursor
            .push_with(batch, layout, &frame, &textures.cursor, |batch| {
                if let Some(texture) = ripples {
                    crate::ripple::push_sprites(
                        batch,
                        layout,
                        &snapshot.ripples,
                        frame.time,
                        cursor_scale,
                        texture,
                    );
                }
                if let Some(star) = &star {
                    particles.push(batch, layout, frame.time, star);
                }
            });
        self.push_resume(batch, layout, snapshot, now_ns, textures);
    }

    /// Writes the resume overlay's target alone: with the OS cursor in place of ours
    /// (ADR-0124) the player still has to find the target to resume.
    pub fn push_resume(
        &mut self,
        batch: &mut SpriteBatch,
        layout: &PlayfieldLayout,
        snapshot: &PlaySnapshot,
        now_ns: u64,
        textures: &FrameTextures,
    ) {
        self.resume.push(
            batch,
            layout,
            snapshot,
            now_ns,
            textures.disc,
            &textures.cursor,
        );
    }
}

/// Moves the track's fade to `volume` over `duration_ns` (ADR-0160). Returns whether the
/// command queued.
fn fade_track(track: &mut impl TrackControl, volume: f32, duration_ns: u64) -> bool {
    track
        .adjust(&[TrackAdjustment::Fade {
            volume,
            delay_ms: 0.0,
            duration_ms: duration_ns as f64 / 1e6,
            easing: slam_audio::Easing::Out,
        }])
        .is_ok()
}

/// Where a frame draws the cursor of `snapshot`, in osu!pixels: at `pointer` (window pixels)
/// while the player moves it, else where the last tick left it (ADR-0162).
pub fn cursor_position(
    snapshot: &PlaySnapshot,
    layout: &PlayfieldLayout,
    pointer: Option<Vec2>,
) -> Vec2 {
    match pointer {
        Some(pointer) if snapshot.cursor_live => layout.to_playfield(pointer),
        _ => snapshot.cursor,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pp_counts_the_object_that_ended_last_not_the_one_judged() {
        let judged = |index, nested, time| Judgement {
            object: slam_osu::judgement::ObjectRef { index, nested },
            time,
            result: HitResult::Great,
            max_result: HitResult::Great,
            keeps_combo: false,
        };
        // A slider until 3000 over three circles.
        let ends = [500.0, 3000.0, 1500.0, 2000.0, 2500.0];
        assert_eq!(ended_object(&judged(0, None, 510.0), &ends), 0);
        assert_eq!(ended_object(&judged(4, None, 2490.0), &ends), 4);
        // The slider's own end does not go back to its place.
        assert_eq!(ended_object(&judged(1, None, 3000.0), &ends), 4);
        // Its head comes while only the first has ended.
        assert_eq!(
            ended_object(&judged(1, Some(0), 1000.0), &[500.0, 3000.0]),
            0
        );
        assert_eq!(ended_object(&judged(0, Some(0), 100.0), &ends), 0);
    }

    #[test]
    fn objects_are_kiai_by_the_effect_point_a_millisecond_after_their_start() {
        let map = Beatmap::decode(
            b"osu file format v14\n\n[TimingPoints]\n0,500,4,2,0,100,1,0\n999,-100,4,2,0,100,0,1\n2000,-100,4,2,0,100,0,0\n\n[HitObjects]\n100,100,997,1,0\n100,100,1500,1,0\n100,100,1999,1,0\n100,100,2500,1,0\n",
        )
        .unwrap();
        let kiai = KiaiObjects::new(&map);
        // 997 + 1 is still before kiai (from 999); 1999 + 1 is past it.
        assert_eq!(kiai.objects, [false, true, false, false]);
        // Out of kiai nothing is tracked, whatever the snapshot.
        assert!(!kiai.tracking(500.0, &PlaySnapshot::default()));
        // In kiai with nothing alive: nothing tracked.
        assert!(!kiai.tracking(1500.0, &PlaySnapshot::default()));
        let slider = |index: u32, tracking: bool| {
            let mut snapshot = PlaySnapshot::default();
            snapshot.sliders.push(
                slam_osu::rules::LiveSlider {
                    index,
                    tracking,
                    press_time: None,
                    head: None,
                    tail: None,
                    judgement: None,
                },
                [],
            );
            snapshot
        };
        // A tracked kiai object: tracked; untracked, or not a kiai object: not.
        assert!(kiai.tracking(1500.0, &slider(1, true)));
        assert!(!kiai.tracking(1500.0, &slider(1, false)));
        assert!(!kiai.tracking(1500.0, &slider(0, true)));
        // Out of kiai even a tracked kiai object spews nothing.
        assert!(!kiai.tracking(2500.0, &slider(1, true)));
        // A spun kiai spinner.
        let mut spun = PlaySnapshot::default();
        spun.spinners.push(crate::spinners::SpinnerEntry {
            live: slam_osu::rules::LiveSpinner {
                index: 1,
                tracking: true,
                ..crate::spinners::EMPTY_LIVE
            },
            tick_fade: None,
            spm: 0.0,
        });
        assert!(kiai.tracking(1500.0, &spun));
    }

    #[test]
    fn a_live_cursor_is_drawn_at_the_pointer() {
        let layout = PlayfieldLayout::new(1920.0, 1080.0);
        let pointer = Vec2::new(960.0, 540.0);
        let mut snapshot = PlaySnapshot {
            cursor: Vec2::new(10.0, 20.0),
            cursor_live: true,
            ..PlaySnapshot::default()
        };
        let at = cursor_position(&snapshot, &layout, Some(pointer));
        assert_eq!(at, layout.to_playfield(pointer));
        // Outside the window, or without a pointer: where the tick left it.
        assert_eq!(cursor_position(&snapshot, &layout, None), snapshot.cursor);
        // A mod or a pause moves it: the tick's position.
        snapshot.cursor_live = false;
        let at = cursor_position(&snapshot, &layout, Some(pointer));
        assert_eq!(at, snapshot.cursor);
    }

    #[test]
    fn the_cursor_follows_the_pointer_only_while_gameplay_takes_its_moves() {
        use PlayState::*;
        for state in [Waiting, Playing, Failing, Passed] {
            assert!(state.cursor_follows_pointer(), "{state:?}");
        }
        for state in [Paused, Resuming, Failed, Results, Exited] {
            assert!(!state.cursor_follows_pointer(), "{state:?}");
        }
    }
    use slam_render::upload::LoadError;

    #[test]
    fn the_health_bar_waits_only_for_textures_still_uploading() {
        let region = AtlasRegion {
            texture: slam_render::textures::TextureId(1),
            origin: slam_render::Origin { x: 0, y: 0 },
            size: Extent::new(20, 40),
            uv: slam_render::atlas::UvRect::FULL,
        };
        let states = |list: &[TextureState]| {
            let (mut ready, mut pending) = (true, false);
            for state in list {
                health_sprite(*state, 1.0, &mut ready, &mut pending);
            }
            (ready, pending)
        };
        let failed = TextureState::Failed(LoadError::Decode);
        let ready = TextureState::Ready(region);
        // All ready: the skin's bar.
        assert_eq!(states(&[ready, ready]), (true, false));
        // One on its way: nothing yet.
        assert_eq!(
            states(&[ready, TextureState::Pending, failed]),
            (false, true)
        );
        // Done, one failed: the plain bar.
        assert_eq!(states(&[ready, failed]), (false, false));
    }

    #[test]
    fn a_font_is_loaded_once_no_glyph_is_pending() {
        let region = AtlasRegion {
            texture: slam_render::textures::TextureId(1),
            origin: slam_render::Origin { x: 0, y: 0 },
            size: Extent::new(20, 40),
            uv: slam_render::atlas::UvRect::FULL,
        };
        let mut loaded = true;
        // Ready: a sprite at the file's density.
        let sprite = glyph_sprite(TextureState::Ready(region), 2.0, &mut loaded).unwrap();
        assert_eq!(sprite.size, Vec2::new(10.0, 20.0));
        // Failed: missing, but loaded.
        assert_eq!(
            glyph_sprite(TextureState::Failed(LoadError::Decode), 1.0, &mut loaded),
            None
        );
        assert!(loaded);
        // Pending: not loaded yet.
        assert_eq!(glyph_sprite(TextureState::Pending, 1.0, &mut loaded), None);
        assert!(!loaded);
        // A font none of whose glyphs the skins have is loaded and empty.
        let empty = FontRequests::default();
        let mut loaded = true;
        for r in &empty.glyphs {
            assert!(r.is_none());
            let _ = r.map(|r| glyph_sprite(TextureState::Pending, r.scale, &mut loaded));
        }
        assert!(loaded);
    }
}
