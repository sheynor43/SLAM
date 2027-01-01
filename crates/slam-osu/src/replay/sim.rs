//! Headless replay simulation: steps time like lazer's `FrameStabilityContainer` playing a
//! replay while catching up with its clock (ADR-0028), at the update rate of lazer's live play
//! between frames (ADR-0029), feeds the input to the rules and
//! records their judgements.

use crate::beatmap::Beatmap;
use crate::health::HealthProcessor;
use crate::hit_events::HitEvents;
use crate::judgement::{Judgement, JudgementLog};
use crate::lead_in::gameplay_start_time;
use crate::mods::ModSet;
use crate::play_speed::PlaySpeed;
use crate::scoring::ScoreProcessor;

use slam_formats::osu::Vec2;

use super::input::{ActionEvent, Actions, MAX_STEP_EVENTS, ReplayCursor, ReplayInput};
use super::recorded_play::{CursorPath, PendingInput};

/// The longest step: one update of lazer's live play at its highest update rate, 1000 Hz
/// (ADR-0029). Lazer's 1 ms is real time; this one is track time at any rate, a deliberate
/// simplification, except for a recorded play (see [`Simulator::with_recorded_play`]).
// Ported from osu-framework 2026.921.1: osu.Framework/Threading/GameThread.cs (DEFAULT_ACTIVE_HZ)
pub const UPDATE_INTERVAL: f64 = 1.0;

/// The input of one update of the rules.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StepInput<'a> {
    /// Gameplay time of the update, in milliseconds.
    pub time: f64,
    /// Cursor position at `time`.
    pub position: Vec2,
    /// Actions held at `time`, after all events. In a recorded play this may include the
    /// action that resumed it from a pause, which no event presses (ADR-0317).
    pub held: Actions,
    /// Presses and releases since the previous update, in order, with times not after `time`.
    /// A replay step delivers them all at the step's time; live input carries each event's
    /// own timestamp.
    pub events: &'a [ActionEvent],
    /// Whether the step takes a new input frame: on replay playback, the step at a replay
    /// frame (each frame gets one); live, a sample of the input at stable's frame rate (see
    /// [`LIVE_FRAME_INTERVAL_NS`]). Only stable's spinners read it: they count rotation on
    /// input frames, as stable does with its replay frames (ADR-0150).
    pub frame: bool,
}

/// The real time between two live input frames: stable's 60 Hz frame time, in nanoseconds.
/// A press or release is a frame too.
pub const LIVE_FRAME_INTERVAL_NS: u64 = 1_000_000_000 / 60;

/// The object rules, driven by the simulator (and later by the engine's update loop).
///
/// [`Rules::update`] is called once per update. The rules first handle `events` one by one,
/// each seeing the objects as the previous one left them (lazer triggers every action
/// separately), then update their objects to `time`, as lazer processes input before updating
/// the playfield.
pub trait Rules {
    /// The most judgements the rules can produce for the whole play; the log is allocated with
    /// this capacity.
    fn max_judgements(&self) -> usize;

    /// Processes one update. Must not allocate, and must not record more judgements than
    /// [`Rules::max_judgements`] over the play.
    fn update(&mut self, step: &StepInput<'_>, log: &mut JudgementLog);

    /// Whether every object is judged.
    fn is_complete(&self) -> bool;

    /// Sets the gameplay rate from the next update on, for mods that change it during the
    /// play (Wind Up, Wind Down, Adaptive Speed): spinners scale their rotation by it.
    fn set_rate(&mut self, _rate: f64) {}
}

/// Rules without object rules: judge nothing and finish once the last object has ended.
#[derive(Debug, Clone, PartialEq)]
pub struct NoRules {
    end_time: f64,
    time: f64,
}

impl NoRules {
    /// Rules for this beatmap.
    pub fn new(beatmap: &Beatmap) -> NoRules {
        let end_time = beatmap
            .hit_objects
            .iter()
            .map(|o| o.end_time())
            .fold(f64::NEG_INFINITY, f64::max);
        NoRules {
            end_time,
            time: f64::NEG_INFINITY,
        }
    }
}

impl Rules for NoRules {
    fn max_judgements(&self) -> usize {
        0
    }

    fn update(&mut self, step: &StepInput<'_>, _log: &mut JudgementLog) {
        self.time = step.time;
    }

    fn is_complete(&self) -> bool {
        self.time >= self.end_time
    }
}

/// The health of a simulated play and the mods that may prevent failing.
#[derive(Debug, Clone)]
struct Health {
    processor: HealthProcessor,
    mods: ModSet,
}

/// Runs a replay through the rules.
///
/// Everything is allocated by [`Simulator::new`]; [`Simulator::step`] does not allocate as long
/// as the rules do not.
#[derive(Debug, Clone)]
pub struct Simulator<R> {
    input: ReplayInput,
    cursor: ReplayCursor,
    gameplay_start_time: f64,
    rules: R,
    log: JudgementLog,
    health: Option<Health>,
    score: Option<ScoreProcessor>,
    hit_events: Option<HitEvents>,
    /// Wind Up's, Wind Down's or Adaptive Speed's speed, which the rules and the hit events
    /// follow, and the time of the last step it was updated at.
    speed: Option<(PlaySpeed, f64)>,
    /// Judgements of the log already given to the health and score processors.
    applied: usize,
    /// Judgements of the log made before the player failed (all while not failed).
    counted: usize,
    events: [ActionEvent; MAX_STEP_EVENTS],
    /// Set when the input is rebuilt as the recorded live play had it (ADR-0316).
    recorded_play: Option<(CursorPath, PendingInput)>,
    /// Track time between updates while no frame comes.
    update_interval: f64,
    started: bool,
    finished: bool,
    steps: u64,
}

impl<R: Rules> Simulator<R> {
    /// A simulator before its first step.
    pub fn new(beatmap: &Beatmap, input: ReplayInput, rules: R) -> Simulator<R> {
        Simulator {
            gameplay_start_time: gameplay_start_time(beatmap),
            log: JudgementLog::with_capacity(rules.max_judgements()),
            input,
            cursor: ReplayCursor::new(),
            rules,
            health: None,
            score: None,
            hit_events: None,
            speed: None,
            applied: 0,
            counted: 0,
            events: [ActionEvent {
                time: 0.0,
                position: Vec2::ZERO,
                action: Actions::NONE,
                pressed: false,
            }; MAX_STEP_EVENTS],
            recorded_play: None,
            update_interval: UPDATE_INTERVAL,
            started: false,
            finished: false,
            steps: 0,
        }
    }

    /// Rebuilds the input of the live lazer play the replay was recorded from, to compare with
    /// its result (ADR-0316): the cursor moves on a smooth curve between frames, and the
    /// objects see a press or release one update after the time it is recorded and judged at.
    /// `rate` is the play's speed, its initial one if it changes: an update takes
    /// [`UPDATE_INTERVAL`] of real time, not of track time. `pauses` are the times the play was
    /// paused at (the score info's): a press that resumed it does not reach the objects
    /// (ADR-0317). Without this the cursor moves straight and the objects see every press at
    /// its own time, as when lazer plays the replay back.
    pub fn with_recorded_play(mut self, rate: f64, pauses: &[i32]) -> Simulator<R> {
        debug_assert_eq!(self.steps, 0, "input rebuilt from the first step");
        debug_assert!(rate > 0.0, "a play moves forward");
        self.update_interval = UPDATE_INTERVAL * rate;
        let path = CursorPath::new(self.input.frames(), self.update_interval);
        self.recorded_play = Some((path, PendingInput::new(pauses)));
        self
    }

    /// Tracks health with `processor` from the first step on; `mods` decide whether the player
    /// fails, starting with no Easy lives used ([`ModSet::reset_play_state`]).
    ///
    /// The play is simulated as lazer's `Player` plays it, not as its `ReplayPlayer` replays
    /// it: replaying, lazer does not let a play fail before its last frame. A failed play
    /// finishes at the failing step; lazer concludes it a scheduled frame later, which depends
    /// on real frames.
    pub fn with_health(mut self, processor: HealthProcessor, mut mods: ModSet) -> Simulator<R> {
        debug_assert_eq!(self.steps, 0, "health tracked from the first step");
        mods.reset_play_state();
        self.health = Some(Health { processor, mods });
        self
    }

    /// Scores the play with `processor` from the first step on. With health tracked, the
    /// health processor takes each judgement first, and judgements after a fail score
    /// nothing; a failed play is marked failed (rank F).
    pub fn with_scoring(mut self, processor: ScoreProcessor) -> Simulator<R> {
        debug_assert_eq!(self.steps, 0, "score tracked from the first step");
        self.score = Some(processor);
        self
    }

    /// Collects the hit errors of the judgements the play counts with `events` from the first
    /// step on (lazer's `ScoreProcessor.HitEvents`: none after the player failed).
    pub fn with_hit_events(mut self, events: HitEvents) -> Simulator<R> {
        debug_assert_eq!(self.steps, 0, "hit events tracked from the first step");
        self.hit_events = Some(events);
        self
    }

    /// Plays at `speed` from the first step on: the rules scale spinners and the hit events
    /// the unstable rate by its rate at each step, and its judgements move Adaptive Speed's.
    /// Adaptive Speed eases per step of the replay, not per frame as lazer's does, so its
    /// speed only follows lazer's closely.
    pub fn with_speed(mut self, mut speed: PlaySpeed) -> Simulator<R> {
        debug_assert_eq!(self.steps, 0, "speed tracked from the first step");
        speed.restart();
        self.rules.set_rate(speed.rate());
        if let Some(events) = &mut self.hit_events {
            events.set_rate(speed.rate());
        }
        self.speed = Some((speed, f64::NAN));
        self
    }

    /// Advances by one step. Returns `false`, doing nothing, once the simulation is finished:
    /// every object is judged (lazer's `ScoreProcessor.HasCompleted`), whether or not frames
    /// remain, or the player has failed.
    pub fn step(&mut self) -> bool {
        if self.finished {
            return false;
        }

        let current = self.cursor.current_time();

        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/UI/FrameStabilityContainer.cs (applyFrameStability)
        // The reference clock is infinitely far ahead (ADR-0028), so outside the first step and
        // the pre-gameplay jump the proposed time is always one live update ahead (ADR-0029).
        let proposed = if !self.started {
            self.started = true;
            if self.input.frames().is_empty() {
                // Lazer's clock would follow the reference clock; with no input there is
                // nothing to seek to, so start at the gameplay start.
                self.gameplay_start_time
            } else {
                f64::INFINITY
            }
        } else if current < self.gameplay_start_time {
            self.gameplay_start_time
        } else {
            current + self.update_interval
        };

        let frame_before = self.cursor.frame_index();
        let time = self.cursor.set_frame_from_time(&self.input, proposed);
        let state = self.cursor.collect(&self.input);
        let recorded = state.events(time, &mut self.events);
        // Frames of one time are taken as one update of the live play, whose clock moves
        // forward between updates: the objects are not updated again at the same time.
        if let Some((_, pending)) = &mut self.recorded_play
            && time == current
            && pending.has_room(recorded.len())
        {
            pending.replace(false, recorded);
            self.steps += 1;
            return true;
        }
        let mut step = StepInput {
            time,
            position: state.position,
            held: state.held,
            events: recorded,
            frame: self.cursor.frame_index() != frame_before,
        };
        let mut due = false;
        if let Some((path, pending)) = &mut self.recorded_play {
            step.position = path.position_at(time).unwrap_or(state.position);
            due = pending.due(time, recorded.len());
            (step.events, step.held) = pending.deliver(due);
        }
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (LoadComponents)
        // The health processor is a frame-stable component ahead of the playfield: it drains
        // first, then takes the step's judgements as they come. In a recorded play a press is
        // judged before the drain of its step; this drains first there too, which only matters
        // at full health.
        if let Some(health) = &mut self.health {
            health.processor.update(time);
        }
        if let Some((speed, last)) = &mut self.speed {
            let elapsed = if last.is_nan() { 0.0 } else { time - *last };
            *last = time;
            let rate = speed.update(time, elapsed);
            self.rules.set_rate(rate);
            if let Some(events) = &mut self.hit_events {
                events.set_rate(rate);
            }
        }
        self.rules.update(&step, &mut self.log);
        if let Some((_, pending)) = &mut self.recorded_play {
            pending.replace(due, recorded);
        }
        self.steps += 1;

        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (LoadComponents)
        // Each judgement goes to the health processor, then to the score processor.
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Scoring/HealthProcessor.cs (ApplyResultInternal)
        // A judgement is `FailedAtJudgement` if the player failed before it.
        for judgement in self.log.events_since(self.applied) {
            if let Some((speed, _)) = &mut self.speed {
                speed.judged(judgement);
            }
            let mut failed_before = false;
            if let Some(health) = &mut self.health {
                failed_before = health.processor.has_failed();
                health.processor.apply(judgement, &mut health.mods);
            }
            if let Some(score) = &mut self.score {
                score.apply(judgement, failed_before);
            }
            if !failed_before {
                self.counted += 1;
                if let Some(events) = &mut self.hit_events {
                    let _ = events.apply(judgement);
                }
            }
        }
        self.applied = self.log.events().len();
        let failed = self
            .health
            .as_ref()
            .is_some_and(|h| h.processor.has_failed());
        if failed && let Some(score) = &mut self.score {
            score.fail();
        }

        self.finished = failed || self.rules.is_complete();
        true
    }

    /// Steps until the simulation is finished.
    pub fn run(&mut self) {
        while self.step() {}
    }

    /// Whether the simulation is finished.
    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// The time of the last step, `-inf` before the first.
    pub fn time(&self) -> f64 {
        self.cursor.current_time()
    }

    /// The number of steps taken.
    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// The judgements and statistics so far.
    pub fn log(&self) -> &JudgementLog {
        &self.log
    }

    /// The judgements the play counts, in order: lazer's judgements that are not
    /// `FailedAtJudgement`. All of the log unless the player failed; then those up to and
    /// including the failing one, as the rules keep judging within the failing step.
    pub fn counted_judgements(&self) -> &[Judgement] {
        &self.log.events()[..self.counted]
    }

    /// The health, if tracked (see [`Simulator::with_health`]).
    pub fn health(&self) -> Option<&HealthProcessor> {
        self.health.as_ref().map(|h| &h.processor)
    }

    /// The score, if tracked (see [`Simulator::with_scoring`]).
    pub fn score(&self) -> Option<&ScoreProcessor> {
        self.score.as_ref()
    }

    /// The hit errors, if tracked (see [`Simulator::with_hit_events`]).
    pub fn hit_events(&self) -> Option<&HitEvents> {
        self.hit_events.as_ref()
    }

    /// The rules.
    pub fn rules(&self) -> &R {
        &self.rules
    }

    /// The replay input.
    pub fn input(&self) -> &ReplayInput {
        &self.input
    }
}
