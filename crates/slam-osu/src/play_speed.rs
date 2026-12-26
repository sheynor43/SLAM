//! The speed of a play whose mods change it while it runs (ADR-0301): Wind Up and Wind Down
//! by the time, Adaptive Speed by the hits. The play's clock, track and rules follow
//! [`PlaySpeed::rate`]; the rate mods that keep one speed exclude these three, so the rate
//! is the play's whole gameplay rate.

use crate::adaptive_speed::AdaptiveSpeed;
use crate::beatmap::Beatmap;
use crate::judgement::Judgement;
use crate::mods::{Mod, ModSet, RateChange, TimeRamp};

/// The mod that changes the speed.
#[derive(Debug, Clone)]
enum Varying {
    Ramp(TimeRamp),
    Adaptive(Box<AdaptiveSpeed>),
}

/// The changing speed of a play. Built once per play (allocates for Adaptive Speed); its
/// methods do not allocate.
#[derive(Debug, Clone)]
pub struct PlaySpeed {
    varying: Varying,
    /// Whether the pitch moves with the speed.
    adjust_pitch: bool,
    /// The speed now.
    rate: f64,
}

impl PlaySpeed {
    /// The changing speed of `mods` over `beatmap`, `None` if no mod changes it.
    pub fn for_mods(beatmap: &Beatmap, mods: &ModSet) -> Option<PlaySpeed> {
        let (varying, adjust_pitch) = match mods.varying_speed()? {
            Mod::WindUp(r) | Mod::WindDown(r) => {
                (Varying::Ramp(TimeRamp::new(r, beatmap)), r.adjust_pitch)
            }
            Mod::AdaptiveSpeed(a) => (
                Varying::Adaptive(Box::new(AdaptiveSpeed::new(a, beatmap))),
                a.adjust_pitch,
            ),
            _ => return None,
        };
        let mut speed = PlaySpeed {
            varying,
            adjust_pitch,
            rate: 1.0,
        };
        speed.restart();
        Some(speed)
    }

    /// The speed now.
    pub fn rate(&self) -> f64 {
        self.rate
    }

    // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/RateAdjustModHelper.cs (ApplyToTrack)
    /// The track's change now: with the pitch, all of it a frequency change; without, a tempo
    /// change.
    pub fn change(&self) -> RateChange {
        RateChange {
            rate: self.rate,
            frequency: if self.adjust_pitch { self.rate } else { 1.0 },
        }
    }

    /// Back to the start of a play.
    pub fn restart(&mut self) {
        self.rate = match &mut self.varying {
            Varying::Ramp(ramp) => ramp.initial_rate,
            Varying::Adaptive(adaptive) => {
                adaptive.restart();
                adaptive.rate()
            }
        };
    }

    // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModTimeRamp.cs, ModAdaptiveSpeed.cs (Update)
    /// The speed at gameplay `time`, `elapsed` ms of gameplay time after the last update.
    pub fn update(&mut self, time: f64, elapsed: f64) -> f64 {
        self.rate = match &mut self.varying {
            Varying::Ramp(ramp) => ramp.rate_at(time),
            Varying::Adaptive(adaptive) => adaptive.update(elapsed),
        };
        self.rate
    }

    /// Takes a judgement of the play: Adaptive Speed's target moves with it.
    pub fn judged(&mut self, judgement: &Judgement) {
        if let Varying::Adaptive(adaptive) = &mut self.varying {
            adaptive.judged(judgement);
        }
    }
}
