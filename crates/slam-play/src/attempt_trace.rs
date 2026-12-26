//! Timing and miss samples handed to the loader with a finished attempt (ADR-0247).

use slam_osu::judgement::{HitResult, Judgement, ObjectRef};

/// The first counted misses whose input is kept for detailed analysis.
pub const MAX_MISSES: usize = 100;

/// One hit contributing to the hit error statistics, in judgement order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimedHit {
    /// Gameplay time of the judgement in milliseconds.
    pub time: f64,
    /// Hit error in gameplay milliseconds, negative when early.
    pub offset: f64,
    /// The gameplay rate at the judgement (lazer's `HitEvent.GameplayRate`), which Wind Up,
    /// Wind Down and Adaptive Speed change during the play. Not kept in the score.
    pub rate: f64,
    /// The circle or slider head that was hit (ADR-0248: the loader measures the cursor's
    /// distance from it).
    pub object: ObjectRef,
}

#[derive(Debug)]
pub(crate) struct AttemptTrace {
    pub hits: Vec<TimedHit>,
    pub misses: Vec<Judgement>,
    pub combo_breaks: u32,
    pub slider_ends_missed: u32,
    pub slider_break_progress: [u64; 2],
    /// The health after each counted judgement, as a replay keeps it (lazer's
    /// `ScoreInfo.HealthGraph`).
    pub life_bar: slam_osu::replay::LifeBar,
}

impl AttemptTrace {
    /// A trace for a play of `objects` objects spanning `span` ms of gameplay time.
    pub fn new(objects: usize, span: f64) -> Self {
        Self {
            life_bar: slam_osu::replay::LifeBar::with_capacity(span),
            hits: Vec::with_capacity(objects),
            misses: Vec::with_capacity(MAX_MISSES),
            combo_breaks: 0,
            slider_ends_missed: 0,
            slider_break_progress: [0; 2],
        }
    }

    pub fn spare(&self) -> Self {
        Self {
            life_bar: self.life_bar.spare(),
            ..Self::new(self.hits.capacity(), 0.0)
        }
    }

    pub fn apply(
        &mut self,
        judgement: &Judgement,
        offset: Option<f64>,
        rate: f64,
        health: f64,
        broke_combo: bool,
        playable: (f64, f64),
    ) {
        // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Scoring/HealthProcessor.cs (ApplyResultInternal)
        self.life_bar.push(judgement.time, health);
        if let Some(offset) = offset {
            // At most one hit event per circle or slider head, as in HitEvents.
            debug_assert!(self.hits.len() < self.hits.capacity());
            if self.hits.len() < self.hits.capacity() {
                self.hits.push(TimedHit {
                    time: judgement.time,
                    offset,
                    rate,
                    object: judgement.object,
                });
            }
        }
        if judgement.result == HitResult::Miss && self.misses.len() < MAX_MISSES {
            self.misses.push(*judgement);
        }
        self.combo_breaks += u32::from(broke_combo);
        if judgement.result.is_miss()
            && matches!(
                judgement.max_result,
                HitResult::SliderTailHit | HitResult::SmallTickHit
            )
        {
            self.slider_ends_missed += 1;
        }
        if judgement.result == HitResult::LargeTickMiss {
            let percent =
                crate::menu_overlay::song_progress(judgement.time, playable.0, playable.1) as usize;
            self.slider_break_progress[percent / 64] |= 1 << (percent % 64);
        }
    }

    pub fn clear(&mut self) {
        self.hits.clear();
        self.misses.clear();
        self.combo_breaks = 0;
        self.slider_ends_missed = 0;
        self.slider_break_progress = [0; 2];
        self.life_bar.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_keeps_the_first_misses_and_reuses_its_buffers() {
        let mut trace = AttemptTrace::new(1, 1000.0);
        let capacity = trace.misses.capacity();
        for index in 0..110 {
            trace.apply(
                &Judgement {
                    object: ObjectRef {
                        index,
                        nested: None,
                    },
                    time: f64::from(index),
                    result: HitResult::Miss,
                    max_result: HitResult::Great,
                    keeps_combo: false,
                },
                None,
                1.0,
                1.0,
                false,
                (0.0, 110.0),
            );
        }
        assert_eq!(trace.misses.len(), MAX_MISSES);
        assert_eq!(trace.misses.last().unwrap().object.index, 99);
        assert_eq!(trace.misses.capacity(), capacity);
        trace.clear();
        assert!(trace.misses.is_empty());
        assert!(trace.hits.is_empty());
        assert_eq!(trace.misses.capacity(), capacity);
    }

    #[test]
    fn trace_keeps_slider_breaks_missed_ends_and_actual_combo_resets() {
        let mut trace = AttemptTrace::new(0, 1000.0);
        let mut judgement = Judgement {
            object: ObjectRef {
                index: 0,
                nested: Some(1),
            },
            time: 50.0,
            result: HitResult::LargeTickMiss,
            max_result: HitResult::LargeTickHit,
            keeps_combo: false,
        };
        trace.apply(&judgement, None, 1.0, 1.0, true, (0.0, 100.0));
        // A timed hit remembers its object for the aim error (ADR-0248).
        let mut head = judgement;
        head.result = HitResult::Great;
        head.max_result = HitResult::Great;
        let mut trace_hits = AttemptTrace::new(1, 1000.0);
        trace_hits.apply(&head, Some(-3.0), 1.0, 1.0, false, (0.0, 100.0));
        assert_eq!(trace_hits.hits[0].object, head.object);
        assert_eq!(trace_hits.hits[0].offset, -3.0);
        judgement.result = HitResult::IgnoreMiss;
        judgement.max_result = HitResult::SliderTailHit;
        trace.apply(&judgement, None, 1.0, 1.0, false, (0.0, 100.0));
        assert_eq!(trace.combo_breaks, 1);
        assert_eq!(trace.slider_ends_missed, 1);
        assert_eq!(trace.slider_break_progress, [1 << 50, 0]);
        trace.clear();
        assert_eq!(trace.combo_breaks, 0);
        assert_eq!(trace.slider_ends_missed, 0);
        assert_eq!(trace.slider_break_progress, [0; 2]);
    }
}
