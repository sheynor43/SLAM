//! The rules profile: which game's rules a play follows (ADR-0150).
//!
//! The profile is a setting for the whole game, not a mod: it is chosen before a play and
//! does not change during it. The stable profile has stable's note lock and timing of circles
//! and slider heads, and stable's slider and spinner judgement
//! ([`crate::rules::HitPolicy::Stable`]); stable's score is [`crate::score_v1::ScoreV1`]. Its
//! health follows lazer's rules until stable's lands.

use crate::mods::{GameplayMod, ModSet};

/// Whose rules a play follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RulesProfile {
    /// osu!lazer's rules (the default); Classic is offered.
    #[default]
    Lazer,
    /// osu!stable's rules; Classic, Strict Tracking and Accuracy Challenge are not offered.
    Stable,
}

impl RulesProfile {
    /// Every profile, in the order a settings list shows them.
    pub const ALL: [RulesProfile; 2] = [RulesProfile::Lazer, RulesProfile::Stable];

    /// The name in settings and score files.
    pub fn name(self) -> &'static str {
        match self {
            RulesProfile::Lazer => "lazer",
            RulesProfile::Stable => "stable",
        }
    }

    /// The profile `name` names, if any.
    pub fn from_name(name: &str) -> Option<RulesProfile> {
        RulesProfile::ALL.into_iter().find(|p| p.name() == name)
    }

    /// Whether the mod with `acronym` (any letter case) can be selected in this profile.
    /// Stable's rules have no use for the mods that change lazer's judgement: Classic, and
    /// Strict Tracking and Accuracy Challenge; Spun Out's stable spinners are not modelled,
    /// and stable's sliders and spinners do not follow the drawables that Transform,
    /// Wiggle, Magnetised, Repel and Depth move (ADR-0300).
    pub fn offers_mod(self, acronym: &str) -> bool {
        const LAZER_ONLY: [&str; 9] = ["CL", "ST", "AC", "SO", "TR", "WG", "MG", "RP", "DP"];
        match self {
            RulesProfile::Lazer => true,
            RulesProfile::Stable => !LAZER_ONLY.iter().any(|a| a.eq_ignore_ascii_case(acronym)),
        }
    }

    /// `mods` without the mods this profile does not offer, in the same order. Allocates: call
    /// it off the hot paths.
    pub fn offered_mods(self, mods: &ModSet) -> ModSet {
        if mods.mods().iter().all(|m| self.offers_mod(m.acronym())) {
            return mods.clone();
        }
        let kept = mods
            .mods()
            .iter()
            .filter(|m| self.offers_mod(m.acronym()))
            .cloned()
            .collect();
        ModSet::new(kept).expect("a subset of a valid set has no duplicates")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::Mod;

    fn set(acronyms: &[&str]) -> ModSet {
        ModSet::new(acronyms.iter().map(|a| Mod::from_acronym(a)).collect()).unwrap()
    }

    fn acronyms(mods: &ModSet) -> Vec<&str> {
        mods.mods().iter().map(|m| m.acronym()).collect()
    }

    #[test]
    fn names_round_trip() {
        for profile in RulesProfile::ALL {
            assert_eq!(RulesProfile::from_name(profile.name()), Some(profile));
        }
        assert_eq!(RulesProfile::from_name("Stable"), None);
        assert_eq!(RulesProfile::default(), RulesProfile::Lazer);
    }

    #[test]
    fn stable_drops_classic_and_lazer_judgement_mods() {
        let mods = set(&["HD", "CL", "DT"]);
        assert_eq!(
            acronyms(&RulesProfile::Stable.offered_mods(&mods)),
            ["HD", "DT"]
        );
        assert_eq!(
            acronyms(&RulesProfile::Lazer.offered_mods(&mods)),
            ["HD", "CL", "DT"]
        );
        assert!(!RulesProfile::Stable.offers_mod("cl"));
        assert!(!RulesProfile::Stable.offers_mod("ST"));
        assert!(!RulesProfile::Stable.offers_mod("ac"));
        assert!(RulesProfile::Stable.offers_mod("HR"));
        assert!(RulesProfile::Stable.offers_mod("FL"));
    }
}
