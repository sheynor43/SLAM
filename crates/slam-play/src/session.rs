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
use crate::metronome::{Metronome, MetronomeConfig};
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

mod attempt;
mod hud_textures;
mod menus;
mod practising;
mod skipping;
mod snapshot;
mod textures;
mod view;

pub use attempt::{FinishedAttempt, PlayResults, TIMED_HITS};
pub use hud_textures::{HudLayers, HudSprites, WHOLE_KEY};
pub use snapshot::{HudValues, LivePp, PlaySnapshot};
pub use textures::{
    FrameTextures, PAUSE_IMAGES, PauseTextures, PlayTextures, RequestError, SERVICE_IMAGES,
    skin_image_check,
};
pub use view::{PlayView, cursor_flash, cursor_position};

use hud_textures::HudRequests;
use practising::PRACTICE_LEAD_MS;
use skipping::break_skips;
use snapshot::{CLICK_TIMES, ClickTimes, KiaiObjects, ended_object};
use textures::{Requested, image_size, request_file};

#[cfg(test)]
use hud_textures::{FontRequests, glyph_sprite, health_sprite};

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
    /// Bubbles' bubbles, and where judgements leave them (ADR-0300).
    bubbles: Box<crate::bubbles::BubbleRing>,
    bubble_source: Option<Box<crate::bubbles::BubbleSource>>,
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
    /// Muted's audio, if it plays (ADR-0300).
    muted: Option<crate::muted::MutedAudio>,
    /// Muted's track volume the track has.
    applied_muted_gain: f32,
    /// The rate mods' speed (ADR-0055): the clock's rate, the track's tempo and its
    /// frequency, set once the clock takes commands.
    speed: Speed,
    speed_set: bool,
    /// Practice under way (ADR-0262), whether it may start at all, and where it is to go.
    practice: Option<Practice>,
    /// Sounds in the practice only (ADR-0268).
    metronome: Metronome,
    /// Target Practice's metronome beat, and the start of the first object (ADR-0300).
    target_beat: Option<(Metronome, f64)>,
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
            metronome: Metronome::new(),
            target_beat: practising::target_beat(beatmap, mods),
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
            bubbles: Box::default(),
            bubble_source: bubble_source(beatmap, mods),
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
            muted: muted_audio(mods, start_time),
            applied_muted_gain: 1.0,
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
                self.sync_track(track, self.start_time);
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
        self.sync_track(track, current);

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
            let busy = self.metronome.is_open();
            practice.follow(self.pointer, size, playing, standing, busy, now_ns);
        }
        // Once exited, the menu keeps the look it left with: the bar closes outside the play,
        // and the menu would show the progress and the key hints of a play without practice
        // for the frames of its way out. The metronome below still follows the bar.
        let bar = self.practice.as_ref().is_some_and(|p| p.state().open);
        if self.phase != Phase::Exited {
            self.menu.set_practising(bar);
        }
        let moving = self.phase == Phase::Playing && !seeking && !seek_sent;
        // A click sent now is heard one output latency later.
        let lead_ms = output.map_or(0.0, |o| o.latency_ns as f64 / 1e6) * self.speed.rate;
        self.follow_metronome(bar, moving.then_some(current), lead_ms, now_ns, sink);
        snapshot.practice = self
            .practice
            .as_ref()
            .map(|practice| PracticeState {
                metronome: self.metronome.state(),
                ..practice.state()
            })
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
        self.metronome.let_go();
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

    fn binds_gameplay(&self, input: Input) -> bool {
        let actions = self.input.bindings().actions_of(input);
        actions.contains(Actions::LEFT) || actions.contains(Actions::RIGHT)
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
        // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModMuted.cs (ApplyToDrawableRuleset)
        // Muted turns the ruleset's samples down with the track.
        match &self.muted {
            Some(muted) => {
                let mut quiet = crate::muted::GainSink {
                    sink: &mut *sink,
                    gain: muted.hit_sound_gain(step.time),
                };
                self.sounds
                    .update(step.time, &self.log, &self.rules, &mut quiet);
            }
            None => self.sounds.update(step.time, &self.log, &self.rules, sink),
        }
        // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModBubbles.cs (ApplyToDrawableRuleset)
        // Bubbles hides the judgements (`DisplayJudgements`).
        let shows_popups = self.bubble_source.is_none();
        for judgement in self.log.events_since(self.popups_seen) {
            if let Some(mut shown) = self.popup_targets.shown(judgement).filter(|_| shows_popups) {
                // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableOsuJudgement.cs (Apply)
                // The popup takes where the judged drawable stands, which a mod's motion moves.
                let index = judgement.object.index;
                shown.position = shown.position + self.rules.drawn_offset(index, judgement.time);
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
            // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModBubbles.cs (ApplyToDrawableHitObject)
            // The drawable's result comes to Bubbles before the score processor.
            if let Some(source) = &self.bubble_source
                && let Some(bubble) = source.bubble(judgement, old_combo, &self.rules)
            {
                self.bubbles.push(bubble);
            }
            self.score.apply(judgement, failed_before);
            // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModAccuracyChallenge.cs (ApplyToScoreProcessor)
            // Accuracy Challenge watches the score processor's accuracy.
            if !practising
                && !self.health.has_failed()
                && self
                    .mods
                    .fails_on_accuracy(self.score.accuracy(), self.score.maximum_accuracy())
            {
                self.health.fail_from_mod(&mut self.mods);
            }
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (createGameplayComponents)
            // `ComboEffects` follows the score processor's combo, at the gameplay clock's time.
            let new_combo = self.score.statistics().combo;
            self.sounds
                .combo_changed(old_combo, new_combo, step.time, sink);
            if let Some(muted) = &mut self.muted {
                muted.follow_combo(new_combo, step.time);
            }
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
        // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModBarrelRoll.cs (Update)
        // Barrel Roll turns the playfield under the cursor before the frame's input.
        let roll = self.mods.mods().iter().find_map(|m| match m {
            slam_osu::mods::Mod::BarrelRoll {
                spin_speed,
                direction,
            } => Some(slam_osu::mods::barrel_roll_rotation(
                *spin_speed,
                *direction,
                time.game_time(now_ns),
            )),
            _ => None,
        });
        self.input.set_roll(roll);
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
        self.bubbles.restart();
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
        self.muted = muted_audio(&self.initial.mods, self.start_time);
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
    /// Muted's volume at game `time` multiplies the effects' (lazer's volume adjustments
    /// aggregate); it is sent again once it has moved by [`MUTED_GAIN_STEP`].
    fn sync_track(&mut self, track: &mut impl TrackControl, time: f64) {
        let gain = self.muted.as_ref().map_or(1.0, |m| m.track_gain(time));
        let mut adjustments = self.track_effects.adjustments(self.speed.frequency);
        let mut volume = 1.0;
        for adjustment in &mut adjustments {
            if let TrackAdjustment::Volume(v) = adjustment {
                *v *= gain;
                volume = *v;
            }
        }
        if self.applied_effects != Some(self.track_effects) {
            match track.adjust(&adjustments) {
                Ok(()) => {
                    self.applied_effects = Some(self.track_effects);
                    self.applied_muted_gain = gain;
                }
                Err(_) => self.clock_errors += 1,
            }
            return;
        }
        let moved = (gain - self.applied_muted_gain).abs();
        let settled = gain != self.applied_muted_gain && (gain == 0.0 || gain == 1.0);
        if (moved >= MUTED_GAIN_STEP || settled)
            && track.adjust(&[TrackAdjustment::Volume(volume)]).is_ok()
        {
            self.applied_muted_gain = gain;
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
        snapshot.bubbles.clone_from(&self.bubbles);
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

impl PlaySession {
    /// Muted's audio when its metronome beat is the play's only one (Target Practice's, at
    /// its own volume, takes the beat otherwise).
    fn muted_metronome(&self) -> Option<&crate::muted::MutedAudio> {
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

/// Where Bubbles' judgements leave bubbles, with the mod; off the hot path.
fn bubble_source(beatmap: &Beatmap, mods: &ModSet) -> Option<Box<crate::bubbles::BubbleSource>> {
    mods.mods()
        .iter()
        .any(|m| matches!(m, slam_osu::Mod::Bubbles))
        .then(|| crate::bubbles::BubbleSource::new(beatmap).map(Box::new))
        .flatten()
}

/// How far Muted's track volume moves before the track is sent it again: about 64 commands
/// over a whole fade.
const MUTED_GAIN_STEP: f32 = 1.0 / 64.0;

/// Muted's audio for `mods`, its volumes moving from the play's `start_time` (the score
/// processor's first combo, when it loads).
fn muted_audio(mods: &ModSet, start_time: f64) -> Option<crate::muted::MutedAudio> {
    mods.mods().iter().find_map(|m| match m {
        slam_osu::Mod::Muted(settings) => {
            let mut muted = crate::muted::MutedAudio::new(*settings);
            muted.follow_combo(0, start_time);
            Some(muted)
        }
        _ => None,
    })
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

#[cfg(test)]
mod tests;
