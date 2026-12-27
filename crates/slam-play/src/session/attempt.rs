//! What an attempt leaves: the figures of the one played now, and what is kept of a finished
//! one for the results, the score and the replay.

use super::*;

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
    /// Where practice started it, `None` from the start: its replay begins there.
    practice_from: Option<f64>,
}

impl FinishedAttempt {
    /// An attempt slot recording into `recorder`, filled when an attempt passes or its fail
    /// is saved.
    pub(super) fn spare(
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
            practice_from: None,
        }
    }

    /// Whether it was practice: for the results only, nothing of it is saved.
    pub fn practised(&self) -> bool {
        self.practised
    }

    /// The game time practice started it at, where its replay begins; `None` for one played
    /// from the start.
    pub fn practice_from(&self) -> Option<f64> {
        self.practice_from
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

    /// The health graph a replay keeps of the attempt.
    pub fn life_bar(&self) -> &slam_osu::replay::LifeBar {
        &self.trace.life_bar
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

/// The timed hits an attempt needs for its offset to be matched, as lazer's
/// `BeatmapOffsetControl`.
pub const TIMED_HITS: usize = 50;

impl PlaySession {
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

    /// Moves the attempt that just passed, or failed, into its slot; the session keeps the
    /// slot's empty buffer for the next attempt. Without allocating: the slot was made ahead.
    /// Whether there was a slot.
    pub(super) fn keep_attempt(&mut self) -> bool {
        let Some(mut attempt) = self.spare_attempt.take() else {
            return false;
        };
        std::mem::swap(&mut attempt.recorder, &mut self.recorder);
        std::mem::swap(&mut attempt.trace, &mut self.attempt_trace);
        attempt.health_graph.clone_from(&self.health_graph);
        attempt.miss_progress = self.menu_miss_progress;
        attempt.key_counts = self.key_counts;
        attempt.practised = self.practised;
        attempt.practice_from = self.attempt_from;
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
    pub(super) fn replay_save(&self) -> ReplaySave {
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
    pub(super) fn save_failed_replay(&mut self) {
        if self.phase != Phase::Failed || self.replay_save() != ReplaySave::Available {
            return;
        }
        if self.keep_attempt() {
            self.failed_replay_saved = true;
            self.menu.set_replay_save(ReplaySave::Saved);
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (progressToResults, OnSuspending)
    /// The results screen takes over: gameplay stops (the player screen no longer updates),
    /// the track plays on.
    pub(super) fn show_results(&mut self, sink: &mut impl VoiceSink) {
        self.phase = Phase::Results;
        self.sounds.stop_all(sink);
        self.input.suspend();
    }
}
