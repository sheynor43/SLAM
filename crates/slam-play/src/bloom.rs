//! Bloom (ADR-0300): the cursor grows with the combo, back to its size in breaks.

use slam_osu::{Mod, ModSet};

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModBloom.cs (MIN_SIZE, TRANSITION_DURATION)
const MIN_SIZE: f32 = 1.0;
/// How long a change of the cursor's size takes, in ms of game time.
const TRANSITION_DURATION: f32 = 100.0;

/// Bloom's state over a play.
#[derive(Debug, Clone, PartialEq)]
pub struct Bloom {
    max_size_combo_count: i32,
    max_cursor_size: f32,
    /// `ModScaleAdjust` after the last update.
    scale: f32,
    /// The game time of the last update.
    time: Option<f64>,
    /// The attempt the state belongs to.
    restarts: u32,
}

impl Bloom {
    /// Bloom of `mods`, if they have it.
    pub fn new(mods: &ModSet) -> Option<Bloom> {
        mods.mods().iter().find_map(|m| match m {
            Mod::Bloom {
                max_size_combo_count,
                max_cursor_size,
            } => Some(Bloom {
                max_size_combo_count: *max_size_combo_count,
                max_cursor_size: *max_cursor_size,
                scale: 1.0,
                time: None,
                restarts: 0,
            }),
            _ => None,
        })
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModBloom.cs (ApplyToScoreProcessor)
    /// `currentSize`: the size the cursor grows to at `combo`.
    fn size_at(&self, combo: u32) -> f32 {
        let size = self.max_cursor_size * (combo as f32 / self.max_size_combo_count as f32);
        size.clamp(MIN_SIZE, self.max_cursor_size)
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModBloom.cs (Update)
    /// The cursor's `ModScaleAdjust` at game `time` with `combo`: 1 in a break, else it moves
    /// towards the combo's size by the frame's share of [`TRANSITION_DURATION`]. A new attempt
    /// (`restarts`) starts at 1. Does not allocate.
    pub fn update(&mut self, time: f64, combo: u32, is_break_time: bool, restarts: u32) -> f32 {
        if restarts != self.restarts {
            self.restarts = restarts;
            self.scale = 1.0;
            self.time = None;
        }
        let elapsed = self.time.map_or(0.0, |last| time - last);
        self.time = Some(time);
        if is_break_time {
            self.scale = 1.0;
        } else {
            // `Interpolation.Lerp` of doubles, with `Math.Clamp(double, 0, 1)`.
            let amount = (elapsed / f64::from(TRANSITION_DURATION)).clamp(0.0, 1.0);
            let start = f64::from(self.scale);
            self.scale = (start + (f64::from(self.size_at(combo)) - start) * amount) as f32;
        }
        self.scale
    }

    /// The scale of the last update.
    pub fn scale(&self) -> f32 {
        self.scale
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bloom() -> Bloom {
        Bloom::new(&ModSet::new(vec![Mod::from_acronym("BM")]).unwrap()).unwrap()
    }

    #[test]
    fn the_cursor_blooms_with_the_combo_and_shrinks_in_breaks() {
        let mut b = bloom();
        assert_eq!(b.update(1000.0, 0, false, 0), 1.0);
        // Combo 25 of 50: half of 10 times, reached by a tenth of a second.
        assert!((b.update(1050.0, 25, false, 0) - 3.0).abs() < 1e-6);
        assert_eq!(b.update(1200.0, 25, false, 0), 5.0);
        // At most 10 times.
        assert_eq!(b.update(1400.0, 400, false, 0), 10.0);
        // Back to 1 at once in a break, and on a new attempt.
        assert_eq!(b.update(1500.0, 400, true, 0), 1.0);
        b.update(1700.0, 400, false, 0);
        assert_eq!(b.update(0.0, 0, false, 1), 1.0);
    }
}
