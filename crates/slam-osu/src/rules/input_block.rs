//! Alternate and Single Tap: presses of the wrong button do not reach the objects.

use crate::Beatmap;
use crate::hit_windows::HitWindows;
use crate::judgement::HitResult;
use crate::objects::OsuHitObjectKind;
use crate::replay::Actions;

/// Which presses an input blocking mod lets through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    /// Alternate: never the button accepted last.
    Alternate,
    /// Single Tap: only the button accepted first.
    SingleTap,
}

// Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/InputBlockingMod.cs
/// The state of an input blocking mod over a play. Out of gameplay (before the first object
/// can be hit, and from a break's start until the next object can be hit) every press goes
/// through and the accepted button is forgotten.
#[derive(Debug, Clone, PartialEq)]
pub struct InputBlock {
    kind: BlockKind,
    /// The periods out of gameplay, both ends inclusive, in start order.
    periods: Vec<(f64, f64)>,
    /// The button accepted last (`LastAcceptedAction`).
    last: Option<Actions>,
    /// The time of the last press blocked, for the cursor's red flash.
    blocked_at: Option<f64>,
}

impl InputBlock {
    /// The state for `beatmap` before its play. Allocates.
    pub fn new(kind: BlockKind, beatmap: &Beatmap) -> InputBlock {
        let windows = HitWindows::new(beatmap.difficulty.overall_difficulty);
        // Lazer gives sliders and spinners empty hit windows, whose windows are zero.
        let valid_judgement_time = |o: &crate::objects::OsuHitObject| {
            let window = match o.kind {
                OsuHitObjectKind::Circle => windows.window_for(HitResult::Meh),
                _ => 0.0,
            };
            o.start_time - window
        };
        let objects = &beatmap.hit_objects;
        let mut periods = Vec::new();
        if let Some(first) = objects.first() {
            periods.push((f64::from(i32::MIN), valid_judgement_time(first) - 1.0));
            for b in &beatmap.breaks {
                // Lazer throws on a break with no object after it; such a break is left out.
                if let Some(next) = objects.iter().find(|o| o.start_time >= b.end) {
                    periods.push((b.start, valid_judgement_time(next) - 1.0));
                }
            }
        }
        periods.sort_by(|a, b| a.0.total_cmp(&b.0));
        InputBlock {
            kind,
            periods,
            last: None,
            blocked_at: None,
        }
    }

    /// Whether `time` is out of gameplay (`PeriodTracker.IsInAny`).
    fn out_of_gameplay(&self, time: f64) -> bool {
        let next = self.periods.partition_point(|p| p.0 <= time);
        self.periods[..next].iter().any(|p| time <= p.1)
    }

    /// Whether a press of `action` at `time` reaches the objects (`checkCorrectAction`).
    pub fn accepts(&mut self, action: Actions, time: f64) -> bool {
        if self.out_of_gameplay(time) {
            return true;
        }
        if action != Actions::LEFT && action != Actions::RIGHT {
            return true;
        }
        let valid = match self.kind {
            BlockKind::Alternate => self.last != Some(action),
            BlockKind::SingleTap => self.last.is_none_or(|last| last == action),
        };
        if valid {
            self.last = Some(action);
        } else {
            self.blocked_at = Some(time);
        }
        valid
    }

    /// Forgets the accepted button out of gameplay, after the update to `time` (`Update`).
    pub fn update(&mut self, time: f64) {
        if self.last.is_some() && self.out_of_gameplay(time) {
            self.last = None;
        }
    }

    /// The time of the last press blocked.
    pub fn blocked_at(&self) -> Option<f64> {
        self.blocked_at
    }
}
