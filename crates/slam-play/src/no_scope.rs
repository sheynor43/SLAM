//! No Scope (ADR-0300): the cursor, its trail and the smoke fade out as the combo grows, and
//! come back in breaks and around spinners.

use slam_osu::{Beatmap, Mod, ModSet};

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModNoScope.cs (MIN_ALPHA, TRANSITION_DURATION)
/// Slightly above the alpha below which a drawable is not present.
const MIN_ALPHA: f32 = 0.0002;
/// How long a change of the cursor's alpha takes, in ms of game time.
const TRANSITION_DURATION: f32 = 100.0;

/// No Scope's state over a play.
#[derive(Debug, Clone)]
pub struct NoScope {
    hidden_combo_count: i32,
    /// The spinners from [`TRANSITION_DURATION`] before their start to their end, in order:
    /// lazer sorts them by start, and the decoder keeps the objects sorted.
    spinners: Vec<(f64, f64)>,
    /// `PeriodTracker`'s `nearestIndex`.
    nearest: usize,
    /// The cursor's alpha after the last update.
    alpha: f32,
    /// The game time of the last update.
    time: Option<f64>,
    /// The attempt the state belongs to.
    restarts: u32,
}

impl NoScope {
    /// No Scope of `mods` on `beatmap`, if they have it. Allocates the spinner periods.
    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModNoScope.cs (ApplyToBeatmap)
    pub fn new(beatmap: &Beatmap, mods: &ModSet) -> Option<NoScope> {
        let hidden_combo_count = mods.mods().iter().find_map(|m| match m {
            Mod::NoScope { hidden_combo_count } => Some(*hidden_combo_count),
            _ => None,
        })?;
        let spinners = beatmap
            .hit_objects
            .iter()
            .filter(|o| o.is_spinner())
            .map(|o| (o.start_time - f64::from(TRANSITION_DURATION), o.end_time()))
            .collect();
        Some(NoScope {
            hidden_combo_count,
            spinners,
            nearest: 0,
            alpha: 1.0,
            time: None,
            restarts: 0,
        })
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModNoScope.cs (ApplyToScoreProcessor)
    /// `ComboBasedAlpha`: how visible the cursor is at `combo`. Without a combo to hide at it
    /// keeps its initial 0: the cursor is always hidden.
    fn combo_alpha(&self, combo: u32) -> f32 {
        if self.hidden_combo_count == 0 {
            return 0.0;
        }
        MIN_ALPHA.max(1.0 - combo as f32 / self.hidden_combo_count as f32)
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Utils/PeriodTracker.cs (IsInAny)
    fn in_spinner(&mut self, time: f64) -> bool {
        let Some(last) = self.spinners.len().checked_sub(1) else {
            return false;
        };
        if time > self.spinners[self.nearest].1 {
            while time > self.spinners[self.nearest].1 && self.nearest < last {
                self.nearest += 1;
            }
        } else {
            while time < self.spinners[self.nearest].0 && self.nearest > 0 {
                self.nearest -= 1;
            }
        }
        let (start, end) = self.spinners[self.nearest];
        time >= start && time <= end
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModNoScope.cs (Update)
    /// The cursor's alpha at game `time` with `combo`: it moves towards its target over
    /// [`TRANSITION_DURATION`] of game time. A new attempt (`restarts`) starts visible.
    /// Does not allocate.
    pub fn update(&mut self, time: f64, combo: u32, is_break_time: bool, restarts: u32) -> f32 {
        self.follow_restarts(restarts);
        let elapsed = self.time.map_or(0.0, |last| time - last);
        self.time = Some(time);
        let always = is_break_time || self.in_spinner(time);
        let target = if always { 1.0 } else { self.combo_alpha(combo) };
        // `Interpolation.Lerp` of doubles, with `Math.Clamp(double, 0, 1)`.
        let amount = (elapsed / f64::from(TRANSITION_DURATION)).clamp(0.0, 1.0);
        let start = f64::from(self.alpha);
        self.alpha = (start + (f64::from(target) - start) * amount) as f32;
        self.alpha
    }

    /// The alpha of the last update.
    pub fn alpha(&self) -> f32 {
        self.alpha
    }

    /// Starts a new attempt visible before its first update, as lazer's new player does.
    pub fn follow_restarts(&mut self, restarts: u32) {
        if restarts != self.restarts {
            self.restarts = restarts;
            self.nearest = 0;
            self.alpha = 1.0;
            self.time = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map() -> Beatmap {
        let text = "osu file format v14\n\n[TimingPoints]\n0,500,4,2,0,100,1,0\n\n[HitObjects]\n\
                    100,100,1000,1,0\n256,192,3000,12,0,5000\n";
        Beatmap::decode(text.as_bytes()).unwrap()
    }

    fn no_scope(hidden: i32) -> NoScope {
        let m = Mod::NoScope {
            hidden_combo_count: hidden,
        };
        NoScope::new(&map(), &ModSet::new(vec![m]).unwrap()).unwrap()
    }

    #[test]
    fn the_cursor_fades_with_the_combo_over_a_tenth_of_a_second() {
        let mut ns = no_scope(10);
        assert_eq!(ns.update(1000.0, 5, false, 0), 1.0);
        // Half the transition: halfway to 0.5.
        assert!((ns.update(1050.0, 5, false, 0) - 0.75).abs() < 1e-6);
        assert!((ns.update(1200.0, 5, false, 0) - 0.5).abs() < 1e-6);
        // At the hidden combo it is all but gone.
        assert_eq!(ns.update(1400.0, 10, false, 0), MIN_ALPHA);
    }

    #[test]
    fn breaks_and_spinners_show_the_cursor() {
        let mut ns = no_scope(10);
        ns.update(1000.0, 20, false, 0);
        ns.update(1500.0, 20, false, 0);
        assert_eq!(ns.alpha(), MIN_ALPHA);
        // From 100 ms before the spinner.
        assert_eq!(ns.update(2950.0, 20, false, 0), 1.0);
        assert_eq!(ns.update(5000.0, 20, false, 0), 1.0);
        assert_eq!(ns.update(5200.0, 20, false, 0), MIN_ALPHA);
        assert_eq!(ns.update(5400.0, 20, true, 0), 1.0);
    }

    #[test]
    fn zero_always_hides_and_a_restart_shows_again() {
        let mut ns = no_scope(0);
        ns.update(1000.0, 0, false, 0);
        assert_eq!(ns.update(1200.0, 0, false, 0), 0.0);
        assert_eq!(ns.update(0.0, 0, false, 1), 1.0);
    }
}
