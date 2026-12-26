//! Which results layout the screen shows (ADR-0301): its id in the settings and what the
//! screen draws for it.

/// A built-in results layout, or the old setting's choice that the first skin decides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResultsChoice {
    /// "Like stable": stable's results from the skin's images.
    Stable,
    /// "Like lazer": the skin's own `Results.json`, its base's defaults without one.
    Skin,
    /// "SLAM": screen B made of parts, the same with every skin.
    #[default]
    Slam,
    /// The old `general.results_style = "skin"` (ADR-0163): stable's look when the skin
    /// has a `ranking-panel`, SLAM's otherwise, until the first skin that is loaded turns
    /// it into [`ResultsChoice::Stable`] or [`ResultsChoice::Slam`].
    FromStyle,
}

impl ResultsChoice {
    /// The choices offered to the player, in the order shown.
    pub const OFFERED: [ResultsChoice; 3] = [
        ResultsChoice::Stable,
        ResultsChoice::Skin,
        ResultsChoice::Slam,
    ];

    /// The id in the settings file.
    pub fn id(self) -> &'static str {
        match self {
            ResultsChoice::Stable => "builtin:stable",
            ResultsChoice::Skin => "builtin:skin",
            ResultsChoice::Slam => "builtin:slam",
            ResultsChoice::FromStyle => "builtin:from-style",
        }
    }

    /// The choice of `id`, if it names one.
    pub fn from_id(id: &str) -> Option<ResultsChoice> {
        [
            ResultsChoice::Stable,
            ResultsChoice::Skin,
            ResultsChoice::Slam,
            ResultsChoice::FromStyle,
        ]
        .into_iter()
        .find(|c| c.id() == id)
    }

    /// The offered choice shown for it: the old setting's reads as "Like lazer", which
    /// draws the same until the skin's own components are drawn.
    pub fn shown(self) -> ResultsChoice {
        match self {
            ResultsChoice::FromStyle => ResultsChoice::Skin,
            other => other,
        }
    }

    /// Whether the screen takes stable's look from the skin: a skin with a `ranking-panel`
    /// for every choice but SLAM. Until lazer's components are drawn (ADR-0301), "Like
    /// lazer" shows stable's look for such a skin and SLAM's for any other.
    pub fn stable_look(self, has_ranking_panel: bool) -> bool {
        has_ranking_panel && self != ResultsChoice::Slam
    }

    /// What the old setting's choice becomes once a skin is loaded: what it showed.
    pub fn settled(self, has_ranking_panel: bool) -> ResultsChoice {
        match self {
            ResultsChoice::FromStyle if has_ranking_panel => ResultsChoice::Stable,
            ResultsChoice::FromStyle => ResultsChoice::Slam,
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_read_back_and_the_old_style_settles_on_what_it_showed() {
        for c in [
            ResultsChoice::Stable,
            ResultsChoice::Skin,
            ResultsChoice::Slam,
            ResultsChoice::FromStyle,
        ] {
            assert_eq!(ResultsChoice::from_id(c.id()), Some(c));
        }
        assert_eq!(ResultsChoice::from_id("builtin:lazer"), None);
        assert_eq!(ResultsChoice::default(), ResultsChoice::Slam);
        let old = ResultsChoice::FromStyle;
        assert!(old.stable_look(true) && !old.stable_look(false));
        assert_eq!(old.settled(true), ResultsChoice::Stable);
        assert_eq!(old.settled(false), ResultsChoice::Slam);
        assert_eq!(old.shown(), ResultsChoice::Skin);
        assert!(!ResultsChoice::Slam.stable_look(true));
        assert!(ResultsChoice::Stable.stable_look(true));
        assert!(!ResultsChoice::Stable.stable_look(false));
        assert_eq!(ResultsChoice::Skin.settled(false), ResultsChoice::Skin);
    }
}
