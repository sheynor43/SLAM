//! What the update side shows the draw side of a play and how it is filled: the HUD's values,
//! live pp and the objects in kiai.

use super::*;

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
pub(super) fn ended_object(judgement: &Judgement, ends: &[f64]) -> u32 {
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
pub(super) const CLICK_TIMES: usize = 64;

/// The gameplay times of the last presses.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/ClicksPerSecond/ClicksPerSecondController.cs
#[derive(Debug, Clone, Copy)]
pub(super) struct ClickTimes {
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
    pub(super) fn push(&mut self, time: f64) {
        self.times[self.next] = time;
        self.next = (self.next + 1) % CLICK_TIMES;
    }

    /// The presses of the second of real time before `now` at gameplay `rate`.
    pub(super) fn count(&self, now: f64, rate: f64) -> u32 {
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

/// What the draw side needs of one update tick. Fixed size, copied into a buffer slot with
/// `clone_from` without allocations: [`Clone`] is written out so that the boxed
/// [`bubbles`](Self::bubbles) are copied into the slot's own box instead of a new one.
#[derive(Debug)]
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
    /// Bubbles' bubbles (ADR-0300), boxed: the snapshot is copied about on the stack.
    pub bubbles: Box<crate::bubbles::BubbleRing>,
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
    /// When Alternate or Single Tap last blocked a press, in game time: the cursor flashes
    /// red.
    pub blocked_press: Option<f64>,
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

impl Clone for PlaySnapshot {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
            time: self.time.clone(),
            clock: self.clock.clone(),
            cursor: self.cursor.clone(),
            cursor_live: self.cursor_live.clone(),
            cursor_path: self.cursor_path.clone(),
            cursor_expand: self.cursor_expand.clone(),
            smoke: self.smoke.clone(),
            ripples: self.ripples.clone(),
            bubbles: self.bubbles.clone(),
            combo_bursts: self.combo_bursts.clone(),
            judgements: self.judgements.clone(),
            hit_errors: self.hit_errors.clone(),
            aim_errors: self.aim_errors.clone(),
            judged: self.judged.clone(),
            practice: self.practice.clone(),
            skip_available: self.skip_available.clone(),
            skip_dip_ns: self.skip_dip_ns.clone(),
            skip_progress: self.skip_progress.clone(),
            skip_hover: self.skip_hover.clone(),
            is_break_time: self.is_break_time.clone(),
            kiai_tracking: self.kiai_tracking.clone(),
            blocked_press: self.blocked_press.clone(),
            buttons: self.buttons.clone(),
            health: self.health.clone(),
            hud: self.hud.clone(),
            keys: self.keys.clone(),
            resume_target: self.resume_target.clone(),
            resume_cursor: self.resume_cursor.clone(),
            resume_cursor_path: self.resume_cursor_path.clone(),
            resumes: self.resumes.clone(),
            retry_progress: self.retry_progress.clone(),
            restart_ns: self.restart_ns.clone(),
            restart_animation: self.restart_animation.clone(),
            exit_progress: self.exit_progress.clone(),
            restarts: self.restarts.clone(),
            service: self.service.clone(),
            menu: self.menu.clone(),
            menu_cues: self.menu_cues.clone(),
            fail: self.fail.clone(),
            offset_panel: self.offset_panel.clone(),
            circles: self.circles.clone(),
            sliders: self.sliders.clone(),
            spinners: self.spinners.clone(),
            shakes: self.shakes.clone(),
        }
    }

    fn clone_from(&mut self, source: &Self) {
        self.state.clone_from(&source.state);
        self.time.clone_from(&source.time);
        self.clock.clone_from(&source.clock);
        self.cursor.clone_from(&source.cursor);
        self.cursor_live.clone_from(&source.cursor_live);
        self.cursor_path.clone_from(&source.cursor_path);
        self.cursor_expand.clone_from(&source.cursor_expand);
        self.smoke.clone_from(&source.smoke);
        self.ripples.clone_from(&source.ripples);
        self.bubbles.clone_from(&source.bubbles);
        self.combo_bursts.clone_from(&source.combo_bursts);
        self.judgements.clone_from(&source.judgements);
        self.hit_errors.clone_from(&source.hit_errors);
        self.aim_errors.clone_from(&source.aim_errors);
        self.judged.clone_from(&source.judged);
        self.practice.clone_from(&source.practice);
        self.skip_available.clone_from(&source.skip_available);
        self.skip_dip_ns.clone_from(&source.skip_dip_ns);
        self.skip_progress.clone_from(&source.skip_progress);
        self.skip_hover.clone_from(&source.skip_hover);
        self.is_break_time.clone_from(&source.is_break_time);
        self.kiai_tracking.clone_from(&source.kiai_tracking);
        self.blocked_press.clone_from(&source.blocked_press);
        self.buttons.clone_from(&source.buttons);
        self.health.clone_from(&source.health);
        self.hud.clone_from(&source.hud);
        self.keys.clone_from(&source.keys);
        self.resume_target.clone_from(&source.resume_target);
        self.resume_cursor.clone_from(&source.resume_cursor);
        self.resume_cursor_path
            .clone_from(&source.resume_cursor_path);
        self.resumes.clone_from(&source.resumes);
        self.retry_progress.clone_from(&source.retry_progress);
        self.restart_ns.clone_from(&source.restart_ns);
        self.restart_animation.clone_from(&source.restart_animation);
        self.exit_progress.clone_from(&source.exit_progress);
        self.restarts.clone_from(&source.restarts);
        self.service.clone_from(&source.service);
        self.menu.clone_from(&source.menu);
        self.menu_cues.clone_from(&source.menu_cues);
        self.fail.clone_from(&source.fail);
        self.offset_panel.clone_from(&source.offset_panel);
        self.circles.clone_from(&source.circles);
        self.sliders.clone_from(&source.sliders);
        self.spinners.clone_from(&source.spinners);
        self.shakes.clone_from(&source.shakes);
    }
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
            bubbles: Box::default(),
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
            blocked_press: None,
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

impl PlaySession {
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
    pub(super) fn keys(&self) -> ([u32; SLOTS], [bool; SLOTS]) {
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
    pub(super) fn hud_values(&self) -> HudValues {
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
    pub(super) fn fill(&self, snapshot: &mut PlaySnapshot, now_ns: u64) {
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
        snapshot.bubbles.clone_from(&self.bubbles);
        snapshot.combo_bursts = self.sounds.combo_bursts();
        snapshot.hit_errors.clone_from(&self.hit_errors);
        snapshot.aim_errors.clone_from(&self.aim_errors);
        snapshot.judged.clone_from(&self.judged);
        snapshot.circles.capture(&self.rules);
        snapshot.sliders.capture(&self.rules);
        snapshot.spinners.capture(&self.rules, &self.spm);
        snapshot.shakes = self.shakes;
        snapshot.kiai_tracking = self.kiai.tracking(self.last_time, snapshot);
        snapshot.blocked_press = self.rules.blocked_press_time();
        snapshot.buttons = self.expand.buttons();
    }
}

/// Lazer's `HitObject.Kiai` of every object and the beatmap's effect points: whether a kiai
/// object is tracked for the cursor particles (`LegacyCursorParticles.Update`).
#[derive(Debug, Clone)]
pub(super) struct KiaiObjects {
    pub(super) objects: Vec<bool>,
    points: slam_osu::control_points::ControlPoints,
}

/// Lazer's `HitObject.control_point_leniency`.
const KIAI_LENIENCY: f64 = 1.0;

impl KiaiObjects {
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Objects/HitObject.cs (ApplyDefaultsToSelf)
    pub(super) fn new(beatmap: &Beatmap) -> Self {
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
    pub(super) fn tracking(&self, time: f64, snapshot: &PlaySnapshot) -> bool {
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
