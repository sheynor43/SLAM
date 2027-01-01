//! «Как в лазере» with lazer's Argon panels (ADR-0307): the results components lazer's
//! Argon and Triangles skins place on their `Results` target, drawn in SLAM's look as parts
//! of the screen. Their sizes and default places are lazer's, in its pixels of a screen
//! 768 high; the footer is SLAM's bar of buttons.
// Sizes and places from osu!lazer 2026.1223.1-lazer: osu.Game/Skinning/ArgonSkin.cs
// (GlobalSkinnableContainers.Results), osu.Game/Screens/RankingV2/Argon/*.cs

use crate::hud_layout::{Anchor, ComponentKind, LayoutElement};

/// lazer's type names of the Argon components, without the assembly.
pub const RANK_DISPLAY: &str = "osu.Game.Screens.RankingV2.Argon.ArgonScoreRankDisplay";
pub const BEATMAP_INFO: &str = "osu.Game.Screens.RankingV2.Argon.ArgonBeatmapInfoPanel";
pub const PLAYER_INFO: &str = "osu.Game.Screens.RankingV2.Argon.ArgonPlayerInfoPanel";
pub const TOTAL_SCORE: &str = "osu.Game.Screens.RankingV2.Argon.ArgonTotalScorePanel";
pub const STATISTICS_GRID: &str = "osu.Game.Screens.RankingV2.Argon.ArgonScoreStatisticsGrid";
pub const RESULTS_FOOTER: &str = "osu.Game.Screens.RankingV2.Argon.ArgonResultsFooter";

/// Screen units (of 640×480) per lazer pixel (of a screen 768 high).
pub const UNITS_PER_LAZER: f32 = 480.0 / 768.0;

/// lazer's shear of its panels: the top leans right by a fifth of the height.
pub const SHEAR: f32 = 0.2;

/// lazer's toolbar over its results screen, in its pixels (`Toolbar.HEIGHT`).
pub const TOOLBAR: f32 = 40.0;

/// lazer's screen footer under its results screen, in its pixels (`ScreenFooter.HEIGHT`):
/// the screen's content is laid out over it (ADR-0313).
pub const FOOTER: f32 = 50.0;

/// lazer's corner radius of its sheared panels (`ShearedButton.CORNER_RADIUS`).
pub const CORNER_RADIUS: f32 = 7.0;

/// An Argon panel. The footer is SLAM's bar ([`super::parts::Part::Footer`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ArgonPanel {
    /// The rank letter in its graded rings.
    Rank,
    /// The title, the artist, the stars, the difficulty and its mapper.
    Beatmap,
    /// Who played and when.
    Player,
    /// The total score.
    Score,
    /// Accuracy, combo and pp, the judgements and the mods.
    Statistics,
}

/// Number of [`ArgonPanel`]s.
pub const PANEL_COUNT: usize = 5;

impl ArgonPanel {
    pub const ALL: [ArgonPanel; PANEL_COUNT] = [
        ArgonPanel::Rank,
        ArgonPanel::Beatmap,
        ArgonPanel::Player,
        ArgonPanel::Score,
        ArgonPanel::Statistics,
    ];

    /// The element's type name.
    pub fn class(self) -> &'static str {
        match self {
            ArgonPanel::Rank => RANK_DISPLAY,
            ArgonPanel::Beatmap => BEATMAP_INFO,
            ArgonPanel::Player => PLAYER_INFO,
            ArgonPanel::Score => TOTAL_SCORE,
            ArgonPanel::Statistics => STATISTICS_GRID,
        }
    }

    /// The panel an element of type `class` (with or without its namespace) places.
    pub fn of_class(class: &str) -> Option<ArgonPanel> {
        let short = short(class);
        ArgonPanel::ALL
            .into_iter()
            .find(|p| short == self::short(p.class()))
    }

    /// Its size in lazer pixels. The statistics grow with their rows in lazer; SLAM keeps
    /// the box of all of them.
    pub fn lazer_size(self) -> [f32; 2] {
        match self {
            ArgonPanel::Rank => [540.0, 540.0],
            ArgonPanel::Beatmap => [560.0, 150.0],
            ArgonPanel::Player => [560.0, 60.0],
            ArgonPanel::Score => [728.0, 115.0],
            // Accuracy, combo and pp (70 + 5), the judgements (62 + 5), the others
            // (10 + 54 + 5) and the mods (10 + 70 + 5).
            ArgonPanel::Statistics => [610.0, 296.0],
        }
    }
}

/// The last part of a type's name.
fn short(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// Whether `kind` is lazer's Argon footer.
pub fn is_footer(kind: &ComponentKind) -> bool {
    matches!(kind, ComponentKind::Unknown(name) if short(name) == short(RESULTS_FOOTER))
}

/// The panel an element of `kind` places.
pub fn panel_of(kind: &ComponentKind) -> Option<ArgonPanel> {
    match kind {
        ComponentKind::Unknown(name) => ArgonPanel::of_class(name),
        _ => None,
    }
}

/// Whether `section` has any of Argon's components.
pub fn is_argon_section(section: &[LayoutElement]) -> bool {
    section
        .iter()
        .any(|e| panel_of(&e.component).is_some() || is_footer(&e.component))
}

/// The results screen of lazer's Argon (and Triangles) skin: its six components where it
/// puts them. Positions in screen units.
pub fn builtin_argon_section() -> Vec<LayoutElement> {
    let at = |class: &str, anchor: Anchor, origin: Anchor, [x, y]: [f32; 2]| {
        let mut e = LayoutElement::new(
            ComponentKind::Unknown(class.to_owned()),
            anchor,
            [x * UNITS_PER_LAZER, y * UNITS_PER_LAZER],
        );
        e.origin = origin;
        e
    };
    // The left wedges start a corner's radius off the screen and lean with the shear.
    let base = -CORNER_RADIUS;
    let wedge = |y: f32| [base - y * SHEAR, base + y];
    vec![
        at(
            RANK_DISPLAY,
            Anchor::CentreRight,
            Anchor::CentreRight,
            // Half the screen footer's height (`ScreenFooter.HEIGHT`) above the middle.
            [0.0, -25.0],
        ),
        at(BEATMAP_INFO, Anchor::TopLeft, Anchor::TopLeft, wedge(0.0)),
        at(PLAYER_INFO, Anchor::TopLeft, Anchor::TopLeft, wedge(161.0)),
        at(TOTAL_SCORE, Anchor::TopLeft, Anchor::TopLeft, wedge(233.0)),
        at(
            STATISTICS_GRID,
            Anchor::TopLeft,
            Anchor::TopLeft,
            [20.0, 354.0],
        ),
        at(
            RESULTS_FOOTER,
            Anchor::BottomCentre,
            Anchor::BottomCentre,
            [0.0, 0.0],
        ),
    ]
}

#[cfg(test)]
mod tests;
