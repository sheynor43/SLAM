//! The components the game's HUD draws, their names, and the settings each one reads.
// Setting names, ranges and defaults from osu!lazer 2026.1005.0-lazer:
// osu.Game/Skinning/Components/{TextElement,BeatmapAttributeText,BoxElement}.cs,
// osu.Game/Skinning/FontAdjustableSkinComponent.cs, osu.Game/Graphics/OsuFont.cs,
// osu.Game/Screens/Play/HUD/{ArgonSongProgress,JudgementCounter/JudgementCounterDisplay,
// HitErrorMeters/BarHitErrorMeter}.cs

use serde_json::Value;

use crate::hud_layout::{Anchor, ComponentKind, LayoutElement};

/// The property with a style: a meter's, a progress bar's, the pp counter's.
const STYLE: &str = "style";
/// The property with the chosen font's family.
/// Lazer's width of an element, as the layouts keep it.
const WIDTH: &str = "lazer_width";
pub const FONT_PROPERTY: &str = "font_family";

/// The group of the component list a component is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Counters,
    Scales,
    Shapes,
    Player,
    /// The parts of SLAM's results screen (ADR-0301).
    Results,
    /// lazer's Argon panels of the results screen, in SLAM's look (ADR-0307).
    Argon,
    /// lazer's Legacy components of stable's results screen (ADR-0303, ADR-0308).
    Stable,
}

impl Group {
    /// The HUD's groups.
    pub const ALL: [Group; 4] = [Group::Counters, Group::Scales, Group::Shapes, Group::Player];
    /// Every group.
    pub const EVERY: [Group; 7] = [
        Group::Counters,
        Group::Scales,
        Group::Shapes,
        Group::Player,
        Group::Results,
        Group::Argon,
        Group::Stable,
    ];

    /// Whether its components are SLAM's results screen's.
    pub fn on_results(self) -> bool {
        matches!(self, Group::Results | Group::Argon)
    }

    /// Whether its components are only a results screen's, SLAM's or stable's.
    pub fn results_only(self) -> bool {
        self.on_results() || self == Group::Stable
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Group::Counters => "hud-editor-group-counters",
            Group::Scales => "hud-editor-group-scales",
            Group::Shapes => "hud-editor-group-shapes",
            Group::Player => "hud-editor-group-player",
            Group::Results => "hud-editor-group-results",
            Group::Argon => "hud-editor-group-argon",
            Group::Stable => "hud-editor-group-stable",
        }
    }
}

/// The small drawing on a component's card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Sample {
    /// A text sample; not localised (numbers and symbols).
    Text(&'static str),
    Label(&'static str),
    Bar,
    Pie,
    Meter,
    /// A disc with a cross.
    Aim,
    /// A picture with a hill.
    Image,
    Box,
}

/// How a component is told from the others.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Is {
    Kind(&'static str),
    /// Kind and `style` property.
    Styled(&'static str, &'static str),
    /// A lazer class kept under its name.
    Class(&'static str),
}

/// One component of the list.
#[derive(Clone, Copy, Debug)]
pub struct Component {
    is: Is,
    pub group: Group,
    pub name_key: &'static str,
    pub detail_key: &'static str,
    pub(crate) sample: Sample,
}

macro_rules! component {
    ($is:expr, $group:ident, $name:literal, $detail:literal, $sample:expr) => {
        Component {
            is: $is,
            group: Group::$group,
            name_key: concat!("hud-editor-component-", $name),
            detail_key: concat!("hud-editor-detail-", $detail),
            sample: $sample,
        }
    };
}

/// Every component that can be added, in the list's order. A kind with styles has its plain
/// one before the styled.
pub const CATALOGUE: [Component; 69] = [
    component!(
        Is::Kind("score"),
        Counters,
        "score",
        "skin-digits",
        Sample::Text("00861958")
    ),
    component!(
        Is::Kind("accuracy"),
        Counters,
        "accuracy",
        "skin-digits",
        Sample::Text("95.14%")
    ),
    component!(
        Is::Kind("combo"),
        Counters,
        "combo",
        "skin-digits",
        Sample::Text("432x")
    ),
    component!(
        Is::Class("osu.Game.Screens.Play.HUD.LongestComboCounter"),
        Counters,
        "longest-combo",
        "text",
        Sample::Text("987x")
    ),
    component!(
        Is::Kind("pp_counter"),
        Counters,
        "pp",
        "skin-digits",
        Sample::Text("312")
    ),
    component!(
        Is::Styled("pp_counter", "text"),
        Counters,
        "pp",
        "text",
        Sample::Text("312pp")
    ),
    component!(
        Is::Kind("unstable_rate"),
        Counters,
        "unstable-rate",
        "text",
        Sample::Text("112.4 UR")
    ),
    component!(
        Is::Kind("key_counter"),
        Counters,
        "keys",
        "skin",
        Sample::Text("K1 K2")
    ),
    component!(
        Is::Class("osu.Game.Screens.Play.HUD.BPMCounter"),
        Counters,
        "bpm",
        "text",
        Sample::Text("180 BPM")
    ),
    component!(
        Is::Class("osu.Game.Screens.Play.HUD.ClicksPerSecond.ClicksPerSecondCounter"),
        Counters,
        "clicks",
        "text",
        Sample::Label("hud-editor-sample-clicks")
    ),
    component!(
        Is::Class("osu.Game.Screens.Play.HUD.JudgementCounter.JudgementCounterDisplay"),
        Counters,
        "judgements",
        "text",
        Sample::Text("300 100 50")
    ),
    component!(
        Is::Class("osu.Game.Screens.Play.HUD.DefaultRankDisplay"),
        Counters,
        "rank",
        "text",
        Sample::Text("SS")
    ),
    component!(
        Is::Styled("score", "argon"),
        Counters,
        "score",
        "argon",
        Sample::Text("861958")
    ),
    component!(
        Is::Styled("accuracy", "argon"),
        Counters,
        "accuracy",
        "argon",
        Sample::Text("95.14%")
    ),
    component!(
        Is::Styled("combo", "argon"),
        Counters,
        "combo",
        "argon",
        Sample::Text("432x")
    ),
    component!(
        Is::Styled("score", "triangles"),
        Counters,
        "score",
        "triangles",
        Sample::Text("861958")
    ),
    component!(
        Is::Styled("accuracy", "triangles"),
        Counters,
        "accuracy",
        "triangles",
        Sample::Text("95.14%")
    ),
    component!(
        Is::Styled("combo", "triangles"),
        Counters,
        "combo",
        "triangles",
        Sample::Text("432x")
    ),
    component!(
        Is::Styled("pp_counter", "argon"),
        Counters,
        "pp",
        "argon",
        Sample::Text("312")
    ),
    component!(
        Is::Styled("unstable_rate", "argon"),
        Counters,
        "unstable-rate",
        "argon",
        Sample::Text("112")
    ),
    component!(
        Is::Styled("key_counter", "argon"),
        Counters,
        "keys",
        "argon",
        Sample::Text("K1 K2")
    ),
    component!(
        Is::Styled("key_counter", "triangles"),
        Counters,
        "keys",
        "triangles",
        Sample::Text("K1 K2")
    ),
    component!(
        Is::Class("osu.Game.Skinning.Components.ArgonJudgementCounterDisplay"),
        Counters,
        "judgements",
        "argon",
        Sample::Text("300 100 50")
    ),
    component!(
        Is::Class("osu.Game.Skinning.LegacyRankDisplay"),
        Counters,
        "rank",
        "skin",
        Sample::Text("S")
    ),
    component!(
        Is::Kind("mod_display"),
        Counters,
        "mods",
        "icons",
        Sample::Text("HD DT")
    ),
    component!(
        Is::Class("osu.Game.Screens.Play.HUD.DrawableGameplayLeaderboard"),
        Player,
        "leaderboard",
        "local-scores",
        Sample::Text("#1")
    ),
    component!(Is::Kind("health"), Scales, "health", "skin", Sample::Bar),
    component!(
        Is::Kind("song_progress"),
        Scales,
        "progress",
        "pie",
        Sample::Pie
    ),
    component!(
        Is::Styled("song_progress", "argon"),
        Scales,
        "progress",
        "bar",
        Sample::Bar
    ),
    component!(
        Is::Styled("health", "argon"),
        Scales,
        "health",
        "argon",
        Sample::Bar
    ),
    component!(
        Is::Styled("health", "triangles"),
        Scales,
        "health",
        "triangles",
        Sample::Bar
    ),
    component!(
        Is::Styled("song_progress", "triangles"),
        Scales,
        "progress",
        "triangles",
        Sample::Bar
    ),
    component!(
        Is::Kind("hit_error_meter"),
        Scales,
        "hit-error",
        "skin",
        Sample::Meter
    ),
    component!(
        Is::Class("osu.Game.Rulesets.Osu.HUD.AimErrorMeter"),
        Scales,
        "aim-error",
        "disc",
        Sample::Aim
    ),
    component!(
        Is::Class("osu.Game.Skinning.Components.TextElement"),
        Shapes,
        "text",
        "own-line",
        Sample::Text("Aa")
    ),
    component!(
        Is::Class("osu.Game.Skinning.Components.BeatmapAttributeText"),
        Shapes,
        "attribute",
        "template",
        Sample::Text("★ 6.42")
    ),
    component!(
        Is::Class("osu.Game.Skinning.Components.BoxElement"),
        Shapes,
        "box",
        "colour",
        Sample::Box
    ),
    component!(
        Is::Class("osu.Game.Skinning.SkinnableSprite"),
        Shapes,
        "sprite",
        "file",
        Sample::Image
    ),
    component!(
        Is::Kind("skip_button"),
        Shapes,
        "skip",
        "skin",
        Sample::Text(">>")
    ),
    component!(
        Is::Class("osu.Game.Screens.Play.HUD.ArgonWedgePiece"),
        Shapes,
        "wedge",
        "colour",
        Sample::Box
    ),
    component!(
        Is::Class("osu.Game.Skinning.Components.BigBlackBox"),
        Shapes,
        "black-box",
        "test",
        Sample::Box
    ),
    component!(
        Is::Class("osu.Game.Skinning.Components.PlayerName"),
        Player,
        "player-name",
        "text",
        Sample::Label("player-guest")
    ),
    component!(
        Is::Class("osu.Game.Screens.Play.HUD.PlayerAvatar"),
        Player,
        "avatar",
        "no-account",
        Sample::Box
    ),
    component!(
        Is::Class("osu.Game.Screens.Play.HUD.PlayerFlag"),
        Player,
        "flag",
        "no-account",
        Sample::Text("?")
    ),
    component!(
        Is::Kind("results_card"),
        Results,
        "results-card",
        "results-card",
        Sample::Box
    ),
    component!(
        Is::Kind("results_beatmap"),
        Results,
        "results-beatmap",
        "results-beatmap",
        Sample::Text("Cat Loving")
    ),
    component!(
        Is::Kind("results_accuracy"),
        Results,
        "results-accuracy",
        "results-accuracy",
        Sample::Pie
    ),
    component!(
        Is::Kind("results_tiles"),
        Results,
        "results-tiles",
        "results-tiles",
        Sample::Text("92.32%")
    ),
    component!(
        Is::Kind("results_pp"),
        Results,
        "results-pp",
        "results-pp",
        Sample::Bar
    ),
    component!(
        Is::Kind("results_details"),
        Results,
        "results-details",
        "results-details",
        Sample::Text("0.21 r")
    ),
    component!(
        Is::Kind("results_judgements"),
        Results,
        "results-judgements",
        "results-judgements",
        Sample::Pie
    ),
    component!(
        Is::Kind("results_timing"),
        Results,
        "results-timing",
        "results-timing",
        Sample::Bar
    ),
    component!(
        Is::Kind("results_hit_error"),
        Results,
        "results-hit-error",
        "results-hit-error",
        Sample::Meter
    ),
    component!(
        Is::Kind("results_health"),
        Results,
        "results-health",
        "results-health",
        Sample::Bar
    ),
    component!(
        Is::Kind("results_misses"),
        Results,
        "results-misses",
        "results-misses",
        Sample::Text("0:12.408")
    ),
    component!(
        Is::Kind("results_local"),
        Results,
        "results-local",
        "results-local",
        Sample::Label("hud-editor-sample-place")
    ),
    component!(
        Is::Kind("results_footer"),
        Results,
        "results-footer",
        "results-footer",
        Sample::Box
    ),
    component!(
        Is::Class("osu.Game.Screens.RankingV2.Argon.ArgonScoreRankDisplay"),
        Argon,
        "argon-rank",
        "argon-rank",
        Sample::Text("S")
    ),
    component!(
        Is::Class("osu.Game.Screens.RankingV2.Argon.ArgonBeatmapInfoPanel"),
        Argon,
        "argon-beatmap",
        "argon-beatmap",
        Sample::Text("Cat Loving")
    ),
    component!(
        Is::Class("osu.Game.Screens.RankingV2.Argon.ArgonPlayerInfoPanel"),
        Argon,
        "argon-player",
        "argon-player",
        Sample::Text("peppy")
    ),
    component!(
        Is::Class("osu.Game.Screens.RankingV2.Argon.ArgonTotalScorePanel"),
        Argon,
        "argon-score",
        "argon-score",
        Sample::Text("861,958")
    ),
    component!(
        Is::Class("osu.Game.Screens.RankingV2.Argon.ArgonScoreStatisticsGrid"),
        Argon,
        "argon-statistics",
        "argon-statistics",
        Sample::Text("95.14%")
    ),
    component!(
        Is::Class("osu.Game.Screens.RankingV2.Argon.ArgonResultsFooter"),
        Argon,
        "argon-footer",
        "argon-footer",
        Sample::Box
    ),
    component!(
        Is::Class("osu.Game.Screens.RankingV2.Legacy.LegacyRankingPanel"),
        Stable,
        "stable-panel",
        "stable-panel",
        Sample::Text("861958")
    ),
    component!(
        Is::Class("osu.Game.Screens.RankingV2.Legacy.LegacyRankingGrade"),
        Stable,
        "stable-grade",
        "stable-grade",
        Sample::Text("S")
    ),
    component!(
        Is::Class("osu.Game.Screens.RankingV2.Legacy.LegacyRankingHealthGraph"),
        Stable,
        "stable-graph",
        "stable-graph",
        Sample::Bar
    ),
    component!(
        Is::Class("osu.Game.Screens.RankingV2.Legacy.LegacyRankingPerfectIndicator"),
        Stable,
        "stable-perfect",
        "stable-perfect",
        Sample::Label("results-b-argon-perfect")
    ),
    component!(
        Is::Class("osu.Game.Screens.RankingV2.Legacy.LegacyRankingRetryButton"),
        Stable,
        "stable-retry",
        "stable-retry",
        Sample::Box
    ),
    component!(
        Is::Class("osu.Game.Screens.RankingV2.Legacy.LegacyRankingBackgroundOverlay"),
        Stable,
        "stable-overlay",
        "stable-overlay",
        Sample::Pie
    ),
];

fn style(e: &LayoutElement) -> &str {
    e.properties
        .get(STYLE)
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// The last part of a lazer class's name.
fn short(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// The catalogue's entry for `element`; `None` for one the HUD does not draw.
pub fn component_of(element: &LayoutElement) -> Option<&'static Component> {
    let kind = element.component.as_str();
    let styled = CATALOGUE.iter().find(|c| match c.is {
        Is::Styled(k, s) => k == kind && s == style(element),
        _ => false,
    });
    styled.or_else(|| {
        CATALOGUE.iter().find(|c| match c.is {
            Is::Kind(k) => k == kind,
            Is::Class(class) => {
                matches!(element.component, ComponentKind::Unknown(_))
                    && short(kind) == short(class)
            }
            Is::Styled(..) => false,
        })
    })
}

/// The Fluent key of `element`'s name.
pub fn component_name_key(element: &LayoutElement) -> &'static str {
    component_of(element).map_or_else(|| undrawn_name_key(element), |c| c.name_key)
}

/// The names of lazer's components the HUD does not draw yet.
fn undrawn_name_key(element: &LayoutElement) -> &'static str {
    match short(element.component.as_str()) {
        "SpectatorList" => "hud-editor-component-spectators",
        "PlayerTeamFlag" => "hud-editor-component-team-flag",
        // stable's replay button lazer hides while the replay cannot be watched, and its
        // online ranking, which SLAM has none of (ADR-0313).
        "LegacyRankingWatchReplayButton" => "hud-editor-component-stable-replay",
        "LegacyOnlineRankingButton" => "hud-editor-component-stable-online",
        _ => "hud-editor-component-unknown",
    }
}

impl Component {
    /// A new element of this component.
    pub fn element(&self) -> LayoutElement {
        let (kind, style) = match self.is {
            Is::Kind(k) => (kind_of(k), None),
            Is::Styled(k, s) => (kind_of(k), Some(s)),
            Is::Class(c) => (ComponentKind::Unknown(c.to_owned()), None),
        };
        let mut element = LayoutElement::new(kind, Anchor::TopCentre, [0.0, 0.0]);
        // A part of the results screen says its own size, so the editor shows it; lazer's
        // Argon components keep their type and lazer's sizes (ADR-0307).
        if let Some(part) = crate::results::parts::Part::of(&element.component) {
            let lazer = matches!(element.component, ComponentKind::Unknown(_));
            let kind = element.component.clone();
            element = crate::results::parts::new_element(part);
            if lazer {
                element.component = kind;
                element.properties.clear();
            }
        }
        // A component of stable's look comes in where stable has it (ADR-0308).
        if let Is::Class(class) = self.is
            && let Some(placed) = crate::results::legacy::builtin_stable_section(false)
                .into_iter()
                .find(|e| e.component.as_str() == class)
        {
            element = placed;
        }
        if let Some(style) = style {
            element.properties.insert(STYLE.to_owned(), style.into());
        }
        element
    }

    /// Whether it is offered on the results screen besides its parts (ADR-0301).
    pub fn on_results(&self) -> bool {
        // The player's own images (ADR-0302).
        self.sample == Sample::Image
    }

    /// The lazer class or kind, as shown under the element's name.
    pub(crate) fn id_name(&self) -> &'static str {
        match self.is {
            Is::Kind(k) | Is::Styled(k, _) => k,
            Is::Class(c) => c.rsplit('.').next().unwrap_or(c),
        }
    }
}

/// The components as elements for their pictures in the list, in groups a HUD takes: their
/// number in [`CATALOGUE`] and the element, placed by its middle.
pub fn palette() -> Vec<Vec<(usize, LayoutElement)>> {
    /// A HUD draws this many counters and skip buttons.
    const COUNTERS: usize = 8;
    /// Of the screen's width, for what is told so: the rest of it is as tall.
    const PART: f64 = 0.25;
    let mut groups: Vec<Vec<_>> = Vec::new();
    let mut counters = COUNTERS;
    for (i, component) in CATALOGUE.iter().enumerate() {
        use ComponentKind as K;
        if component.group.results_only() {
            continue;
        }
        let mut element = component.element();
        element.anchor = Anchor::TopLeft;
        element.origin = Anchor::Centre;
        if matches!(
            component.is,
            Is::Styled("health" | "song_progress", "argon" | "triangles")
        ) {
            element.properties.insert(WIDTH.to_owned(), PART.into());
        }
        let counts = matches!(
            element.component,
            K::Score | K::Accuracy | K::Combo | K::KeyCounter | K::SkipButton
        );
        if counters + usize::from(counts) > COUNTERS || groups.is_empty() {
            groups.push(Vec::new());
            counters = 0;
        }
        counters += usize::from(counts);
        if let Some(group) = groups.last_mut() {
            group.push((i, element));
        }
    }
    groups
}

fn kind_of(name: &str) -> ComponentKind {
    use ComponentKind as K;
    if name.starts_with("results_") {
        return K::named(name);
    }
    match name {
        "score" => K::Score,
        "accuracy" => K::Accuracy,
        "combo" => K::Combo,
        "health" => K::Health,
        "hit_error_meter" => K::HitErrorMeter,
        "skip_button" => K::SkipButton,
        "song_progress" => K::SongProgress,
        "unstable_rate" => K::UnstableRate,
        "key_counter" => K::KeyCounter,
        "pp_counter" => K::PpCounter,
        "mod_display" => K::ModDisplay,
        _ => K::Unknown(name.to_owned()),
    }
}

/// The property of lazer's `SkinnableSprite` with the name of its image.
pub const SPRITE_NAME: &str = "sprite_name";

/// Whether `element` is an image: lazer's `SkinnableSprite`.
pub fn is_image(element: &LayoutElement) -> bool {
    short(element.component.as_str()) == "SkinnableSprite"
}

/// Whether `element` draws with sprites of the skin, which a layout can carry itself.
pub fn has_skin_sprites(element: &LayoutElement) -> bool {
    use ComponentKind as K;
    match element.component {
        K::SkipButton => true,
        // Lazer's own looks take nothing of the skin.
        K::Score | K::Accuracy | K::Combo | K::Health | K::KeyCounter | K::PpCounter => {
            style(element).is_empty()
        }
        _ => is_image(element),
    }
}

/// An option's label: a key, or a proper name shown as it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum OptionLabel {
    Key(&'static str),
    Name(&'static str),
}

/// What an option writes; `Remove` takes the property away.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum OptionValue {
    Int(u64),
    Str(&'static str),
    Remove,
}

impl OptionValue {
    pub(crate) fn value(self) -> Option<Value> {
        match self {
            OptionValue::Int(n) => Some(n.into()),
            OptionValue::Str(s) => Some(s.into()),
            OptionValue::Remove => None,
        }
    }
}

pub(crate) type Choice = (OptionLabel, OptionValue);

/// How a property is edited.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Control {
    /// Up to three options are segments, more a dropdown.
    Choice {
        options: &'static [Choice],
        default: usize,
    },
    Number {
        min: f64,
        max: f64,
        step: f64,
        default: f64,
    },
    Flag(bool),
    Text(Option<&'static str>),
    /// The colour it has without the property; `None`: the element's own ones.
    Colour(Option<&'static str>),
    /// An image of the skin or a file of the player's.
    Image,
}

/// One setting of a component.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Setting {
    pub key: &'static str,
    pub label: &'static str,
    pub control: Control,
}

const fn setting(key: &'static str, label: &'static str, control: Control) -> Setting {
    Setting {
        key,
        label,
        control,
    }
}

const fn choice(options: &'static [Choice], default: usize) -> Control {
    Control::Choice { options, default }
}

use OptionLabel::{Key, Name};
use OptionValue::{Int, Remove, Str};

const FONTS: [Choice; 7] = [
    (Key("hud-editor-font-default"), Remove),
    (
        Name(slam_text::COMFORTAA_FAMILY),
        Str(slam_text::COMFORTAA_FAMILY),
    ),
    (
        Name(slam_text::NUNITO_FAMILY),
        Str(slam_text::NUNITO_FAMILY),
    ),
    (Name(slam_text::INTER_FAMILY), Str(slam_text::INTER_FAMILY)),
    (
        Name(slam_text::MICHROMA_FAMILY),
        Str(slam_text::MICHROMA_FAMILY),
    ),
    (Name(slam_text::UI_FAMILY), Str(slam_text::UI_FAMILY)),
    (
        Name(slam_text::HEADING_FAMILY),
        Str(slam_text::HEADING_FAMILY),
    ),
];
const TYPEFACES: [Choice; 4] = [
    (Name("Venera"), Int(0)),
    (Name("Torus"), Int(1)),
    (Key("hud-editor-typeface-torus-alternate"), Int(2)),
    (Name("Inter"), Int(3)),
];
const WEIGHTS: [Choice; 6] = [
    (Key("hud-editor-weight-light"), Int(300)),
    (Key("hud-editor-weight-regular"), Int(400)),
    (Key("hud-editor-weight-medium"), Int(500)),
    (Key("hud-editor-weight-semibold"), Int(600)),
    (Key("hud-editor-weight-bold"), Int(700)),
    (Key("hud-editor-weight-black"), Int(900)),
];
const ATTRIBUTES: [Choice; 14] = [
    (Key("hud-editor-attribute-circle-size"), Int(0)),
    (Key("hud-editor-attribute-drain"), Int(1)),
    (Key("hud-editor-attribute-accuracy"), Int(2)),
    (Key("hud-editor-attribute-approach"), Int(3)),
    (Key("hud-editor-attribute-stars"), Int(4)),
    (Key("hud-editor-attribute-title"), Int(5)),
    (Key("hud-editor-attribute-artist"), Int(6)),
    (Key("hud-editor-attribute-difficulty"), Int(7)),
    (Key("hud-editor-attribute-creator"), Int(8)),
    (Key("hud-editor-attribute-length"), Int(9)),
    (Key("hud-editor-attribute-status"), Int(10)),
    (Key("hud-editor-attribute-bpm"), Int(11)),
    (Key("hud-editor-attribute-source"), Int(12)),
    (Key("hud-editor-attribute-max-pp"), Int(13)),
];
const MODES: [Choice; 3] = [
    (Key("hud-editor-mode-simple"), Int(0)),
    (Key("hud-editor-mode-normal"), Int(1)),
    (Key("hud-editor-mode-all"), Int(2)),
];
const FLOWS: [Choice; 2] = [
    (Key("hud-editor-flow-horizontal"), Int(0)),
    (Key("hud-editor-flow-vertical"), Int(1)),
];
const METER_STYLES: [Choice; 3] = [
    (Key("hud-editor-meter-legacy"), Str("legacy")),
    (Key("hud-editor-meter-bar"), Str("bar")),
    (Key("hud-editor-meter-colour"), Str("colour")),
];
const MARKERS: [Choice; 3] = [
    (Key("hud-editor-marker-none"), Int(0)),
    (Key("hud-editor-marker-circle"), Int(1)),
    (Key("hud-editor-marker-line"), Int(2)),
];

const FONT: Setting = setting(FONT_PROPERTY, "hud-editor-setting-font", choice(&FONTS, 0));
const TYPEFACE: Setting = setting("font", "hud-editor-setting-typeface", choice(&TYPEFACES, 1));
const WEIGHT: Setting = setting(
    "text_weight",
    "hud-editor-setting-weight",
    choice(&WEIGHTS, 1),
);
const TEXT_COLOUR: Setting = setting(
    "text_colour",
    "hud-editor-setting-text-colour",
    Control::Colour(Some("#FFFFFF")),
);
const ACCENT: Setting = setting(
    "accent_colour",
    "hud-editor-setting-colour",
    Control::Colour(Some("#FFFFFF")),
);

/// The skin's digits a number is written in (ADR-0252).
const SKIN_DIGITS: [Choice; 4] = [
    (Key("hud-editor-digits-own"), Remove),
    (Key("hud-editor-digits-score"), Str("score")),
    (Key("hud-editor-digits-combo"), Str("combo")),
    (Key("hud-editor-digits-circle"), Str("circle")),
];
const DIGITS: Setting = setting(
    "digits",
    "hud-editor-setting-digits",
    choice(&SKIN_DIGITS, 0),
);
const TINT: Setting = setting(
    "tint_colour",
    "hud-editor-setting-colour",
    Control::Colour(None),
);
const UNIT_TINT: Setting = setting(
    "unit_colour",
    "hud-editor-setting-unit-colour",
    Control::Colour(None),
);
const GLOW_TINT: Setting = setting(
    "unit_colour",
    "hud-editor-setting-glow-colour",
    Control::Colour(None),
);
const OUTLINE: [Setting; 2] = [
    setting(
        "outline_width",
        "hud-editor-setting-outline-width",
        Control::Number {
            min: 0.0,
            max: 8.0,
            step: 0.1,
            default: 0.0,
        },
    ),
    setting(
        "outline_colour",
        "hud-editor-setting-outline-colour",
        Control::Colour(Some("#000000")),
    ),
];

/// `a`, then `b`.
const fn with<const A: usize, const B: usize, const N: usize>(
    a: [Setting; A],
    b: [Setting; B],
) -> [Setting; N] {
    assert!(A + B == N);
    let mut all = [DIGITS; N];
    let mut i = 0;
    while i < N {
        all[i] = if i < A { a[i] } else { b[i - A] };
        i += 1;
    }
    all
}

const TINT_ONLY: [Setting; 1] = [TINT];
/// Of the counters in the skin's own font.
const SKIN_NUMBER: [Setting; 2] = [DIGITS, TINT];
const COLOURS: [Setting; 4] = [TINT, UNIT_TINT, OUTLINE[0], OUTLINE[1]];
const LOOKS: [Setting; 5] = with([DIGITS], COLOURS);
const NUMBER: [Setting; 6] = with([FONT], LOOKS);

const TEXT: [Setting; 5] = [
    setting("text", "hud-editor-setting-text", Control::Text(None)),
    FONT,
    TYPEFACE,
    WEIGHT,
    TEXT_COLOUR,
];
const ATTRIBUTE: [Setting; 6] = [
    setting(
        "attribute",
        "hud-editor-setting-attribute",
        choice(&ATTRIBUTES, 4),
    ),
    setting(
        "template",
        "hud-editor-setting-template",
        Control::Text(Some("{Label}: {Value}")),
    ),
    FONT,
    TYPEFACE,
    WEIGHT,
    TEXT_COLOUR,
];
const JUDGEMENTS: [Setting; 5] = [
    setting("mode", "hud-editor-setting-mode", choice(&MODES, 0)),
    setting(
        "flow_direction",
        "hud-editor-setting-flow",
        choice(&FLOWS, 0),
    ),
    setting(
        "show_judgement_names",
        "hud-editor-setting-names",
        Control::Flag(true),
    ),
    setting(
        "show_max_judgement",
        "hud-editor-setting-max",
        Control::Flag(true),
    ),
    FONT,
];
const METER: [Setting; 1] = [setting(
    STYLE,
    "hud-editor-setting-style",
    choice(&METER_STYLES, 0),
)];
const BAR_METER: [Setting; 5] = [
    METER[0],
    setting(
        "judgement_line_thickness",
        "hud-editor-setting-line-thickness",
        Control::Number {
            min: 1.0,
            max: 8.0,
            step: 0.1,
            default: 4.0,
        },
    ),
    setting(
        "colour_bar_visibility",
        "hud-editor-setting-colour-bar",
        Control::Flag(true),
    ),
    setting(
        "show_moving_average",
        "hud-editor-setting-average",
        Control::Flag(true),
    ),
    setting(
        "centre_marker_style",
        "hud-editor-setting-marker",
        choice(&MARKERS, 1),
    ),
];
const CROSSES: [Choice; 2] = [
    (Key("hud-editor-cross-x"), Int(0)),
    (Key("hud-editor-cross-plus"), Int(1)),
];
const PLACES: [Choice; 2] = [
    (Key("hud-editor-place-absolute"), Int(0)),
    (Key("hud-editor-place-normalised"), Int(1)),
];
const AIM_METER: [Setting; 5] = [
    setting(
        "position_display_style",
        "hud-editor-setting-place",
        choice(&PLACES, 0),
    ),
    setting(
        "hit_marker_size",
        "hud-editor-setting-hit-size",
        Control::Number {
            min: 0.0,
            max: 12.0,
            step: 1.0,
            default: 7.0,
        },
    ),
    setting(
        "hit_marker_style",
        "hud-editor-setting-hit-style",
        choice(&CROSSES, 0),
    ),
    setting(
        "average_marker_size",
        "hud-editor-setting-average-size",
        Control::Number {
            min: 7.0,
            max: 25.0,
            step: 1.0,
            default: 12.0,
        },
    ),
    setting(
        "average_marker_style",
        "hud-editor-setting-average-style",
        choice(&CROSSES, 1),
    ),
];
const SHAPES: [Choice; 2] = [
    (Key("hud-editor-shape-circle"), Int(0)),
    (Key("hud-editor-shape-square"), Int(1)),
];
const COLOUR_METER: [Setting; 4] = [
    METER[0],
    setting(
        "judgement_count",
        "hud-editor-setting-count",
        Control::Number {
            min: 1.0,
            max: 50.0,
            step: 1.0,
            default: 20.0,
        },
    ),
    setting(
        "judgement_spacing",
        "hud-editor-setting-spacing",
        Control::Number {
            min: 0.0,
            max: 10.0,
            step: 0.1,
            default: 2.0,
        },
    ),
    setting(
        "judgement_shape",
        "hud-editor-setting-shape",
        choice(&SHAPES, 0),
    ),
];
const WIREFRAME: Setting = setting(
    "wireframe_opacity",
    "hud-editor-setting-wireframe",
    Control::Number {
        min: 0.0,
        max: 1.0,
        step: 0.01,
        default: 0.25,
    },
);
const SHOW_LABEL: Setting = setting(
    "show_label",
    "hud-editor-setting-label",
    Control::Flag(true),
);
const ARGON: [Setting; 2] = [SHOW_LABEL, WIREFRAME];
const ARGON_JUDGEMENTS: [Setting; 5] = [
    SHOW_LABEL,
    WIREFRAME,
    JUDGEMENTS[0],
    JUDGEMENTS[1],
    JUDGEMENTS[3],
];
const RELATIVE: Setting = setting(
    "use_relative_size",
    "hud-editor-setting-relative",
    Control::Flag(true),
);
const ARGON_HEALTH: [Setting; 2] = [
    setting(
        "bar_height",
        "hud-editor-setting-bend",
        Control::Number {
            min: 0.0,
            max: 64.0,
            step: 1.0,
            default: 20.0,
        },
    ),
    RELATIVE,
];
const EXPANSIONS: [Choice; 3] = [
    (Key("hud-editor-expand-hover"), Int(0)),
    (Key("hud-editor-expand-always"), Int(1)),
    (Key("hud-editor-expand-never"), Int(2)),
];
const MODS: [Setting; 3] = [
    setting(
        "show_extended_information",
        "hud-editor-setting-extended",
        Control::Flag(true),
    ),
    setting(
        "expansion_mode_setting",
        "hud-editor-setting-expansion",
        choice(&EXPANSIONS, 0),
    ),
    setting("direction", "hud-editor-setting-flow", choice(&FLOWS, 0)),
];
const BOARD: [Setting; 6] = [
    setting(
        "collapse_during_gameplay",
        "hud-editor-setting-collapse",
        Control::Flag(true),
    ),
    setting(
        "first_colour",
        "hud-editor-setting-first-colour",
        Control::Colour(Some("#99EB47")),
    ),
    setting(
        "own_colour",
        "hud-editor-setting-own-colour",
        Control::Colour(Some("#EBC247")),
    ),
    setting(
        "others_colour",
        "hud-editor-setting-others-colour",
        Control::Colour(Some("#2E576B")),
    ),
    setting(
        "tint_colour",
        "hud-editor-setting-text-colour",
        Control::Colour(Some("#FFFFFF")),
    ),
    setting(
        "plate_colour",
        "hud-editor-setting-plate-colour",
        Control::Colour(Some("#3D3950")),
    ),
];
const WEDGE: [Setting; 2] = [
    setting(
        "invert_shear",
        "hud-editor-setting-invert",
        Control::Flag(false),
    ),
    ACCENT,
];
const BLACK_BOX: [Setting; 2] = [
    setting("text_spin", "hud-editor-setting-spin", Control::Flag(false)),
    setting(
        "opacity",
        "hud-editor-opacity",
        Control::Number {
            min: 0.0,
            max: 1.0,
            step: 0.01,
            default: 1.0,
        },
    ),
];
const NAME: [Setting; 4] = [FONT, TYPEFACE, WEIGHT, TEXT_COLOUR];
const SPRITE: [Setting; 1] = [setting(
    SPRITE_NAME,
    "hud-editor-component-sprite",
    Control::Image,
)];
const PROGRESS: [Setting; 3] = [
    setting("show_time", "hud-editor-setting-time", Control::Flag(true)),
    ACCENT,
    FONT,
];
const BOX: [Setting; 2] = [
    setting(
        "corner_radius",
        "hud-editor-setting-corner",
        Control::Number {
            min: 0.0,
            max: 0.5,
            step: 0.01,
            default: 0.25,
        },
    ),
    ACCENT,
];
/// A part of the results screen (ADR-0301): its own card and its size in screen units.
const PART_CARD: Setting = setting(
    crate::results::parts::CARD_PROPERTY,
    "hud-editor-setting-card",
    Control::Flag(true),
);
const fn part_side(key: &'static str, label: &'static str) -> Setting {
    setting(
        key,
        label,
        Control::Number {
            min: 10.0,
            max: 640.0,
            step: 1.0,
            default: 200.0,
        },
    )
}
const PART_WIDTH: Setting = part_side(
    crate::results::parts::WIDTH_PROPERTY,
    "hud-editor-setting-width",
);
const PART_HEIGHT: Setting = part_side(
    crate::results::parts::HEIGHT_PROPERTY,
    "hud-editor-setting-height",
);
/// A results element's own colours (ADR-0313), under names lazer does not read.
const fn grade(
    key: &'static str,
    label: &'static str,
    min: f64,
    max: f64,
    default: f64,
    step: f64,
) -> Setting {
    setting(
        key,
        label,
        Control::Number {
            min,
            max,
            step,
            default,
        },
    )
}
const GRADE: [Setting; 5] = [
    grade(
        crate::results::grade::BRIGHTNESS,
        "hud-editor-setting-brightness",
        -1.0,
        1.0,
        0.0,
        0.01,
    ),
    grade(
        crate::results::grade::CONTRAST,
        "hud-editor-setting-contrast",
        0.0,
        2.0,
        1.0,
        0.01,
    ),
    grade(
        crate::results::grade::SATURATION,
        "hud-editor-setting-saturation",
        0.0,
        2.0,
        1.0,
        0.01,
    ),
    grade(
        crate::results::grade::HUE,
        "hud-editor-setting-hue",
        -180.0,
        180.0,
        0.0,
        1.0,
    ),
    setting(
        crate::results::grade::TINT,
        "hud-editor-setting-tint",
        Control::Colour(None),
    ),
];
const PART: [Setting; 8] = with([PART_CARD, PART_WIDTH, PART_HEIGHT], GRADE);
const PART_SIZE: [Setting; 7] = with([PART_WIDTH, PART_HEIGHT], GRADE);
/// The bar's height in screen units: the song select's footer, 64 mockup pixels at its
/// scale (ADR-0313).
const FOOTER: [Setting; 6] = with(
    [setting(
        crate::results::parts::HEIGHT_PROPERTY,
        "hud-editor-setting-height",
        Control::Number {
            min: 10.0,
            max: 120.0,
            step: 1.0,
            default: crate::results::board::FOOTER_HEIGHT as f64 / 2.25,
        },
    )],
    GRADE,
);
const FONT_ONLY: [Setting; 1] = [FONT];
const TEXT_ALL: [Setting; 7] = with(TEXT, OUTLINE);
const ATTRIBUTE_ALL: [Setting; 8] = with(ATTRIBUTE, OUTLINE);
const NAME_ALL: [Setting; 6] = with(NAME, OUTLINE);
const JUDGEMENTS_ALL: [Setting; 9] = with(JUDGEMENTS, COLOURS);
const ARGON_ALL: [Setting; 7] = with(ARGON, LOOKS);
const ARGON_JUDGEMENTS_ALL: [Setting; 9] = with(ARGON_JUDGEMENTS, COLOURS);
const ARGON_HEALTH_ALL: [Setting; 4] = with(ARGON_HEALTH, [TINT, GLOW_TINT]);
const BOX_ALL: [Setting; 4] = with(BOX, OUTLINE);
const AVATAR: [Setting; 3] = with([BOX[0]], OUTLINE);
const WEDGE_ALL: [Setting; 4] = with(WEDGE, OUTLINE);
const SPRITE_ALL: [Setting; 2] = with(SPRITE, TINT_ONLY);
const METER_ALL: [Setting; 2] = with(METER, TINT_ONLY);
const BAR_METER_ALL: [Setting; 6] = with(BAR_METER, TINT_ONLY);
const AIM_METER_ALL: [Setting; 6] = with(AIM_METER, TINT_ONLY);
const COLOUR_METER_ALL: [Setting; 5] = with(COLOUR_METER, TINT_ONLY);

/// The settings the game reads of `element`.
pub(crate) fn settings_of(element: &LayoutElement) -> &'static [Setting] {
    let Some(component) = component_of(element) else {
        return &[];
    };
    match (component.is, short(component.id_name())) {
        (_, "results_card") => &PART_SIZE,
        (_, "results_footer") => &FOOTER,
        (Is::Kind(k), _) if k.starts_with("results_") => &PART,
        // lazer's results panels and stable's components: their own colours only.
        _ if matches!(component.group, Group::Argon | Group::Stable) => &GRADE,
        (_, "TextElement") => &TEXT_ALL,
        (_, "BeatmapAttributeText") => &ATTRIBUTE_ALL,
        (_, "JudgementCounterDisplay") => &JUDGEMENTS_ALL,
        (_, "BoxElement") => &BOX_ALL,
        (_, "SkinnableSprite") => &SPRITE_ALL,
        (_, "AimErrorMeter") => &AIM_METER_ALL,
        (_, "hit_error_meter") if style(element) == "bar" => &BAR_METER_ALL,
        (_, "hit_error_meter") if style(element) == "colour" => &COLOUR_METER_ALL,
        (_, "ArgonJudgementCounterDisplay") => &ARGON_JUDGEMENTS_ALL,
        (_, "ArgonWedgePiece") => &WEDGE_ALL,
        (_, "DrawableGameplayLeaderboard") => &BOARD,
        (_, "BigBlackBox") => &BLACK_BOX,
        (_, "PlayerName") => &NAME_ALL,
        (_, "PlayerAvatar") => &AVATAR,
        (_, "mod_display") => &MODS,
        (Is::Styled("health", "argon"), _) => &ARGON_HEALTH_ALL,
        (
            Is::Styled("score" | "accuracy" | "combo" | "pp_counter" | "unstable_rate", "argon"),
            _,
        ) => &ARGON_ALL,
        (_, "hit_error_meter") => &METER_ALL,
        (Is::Styled("song_progress", _), _) => &PROGRESS,
        (Is::Styled("pp_counter", "text"), _)
        | (_, "unstable_rate" | "LongestComboCounter" | "BPMCounter" | "ClicksPerSecondCounter") => {
            &NUMBER
        }
        (_, "DefaultRankDisplay") => &FONT_ONLY,
        (Is::Styled("score" | "accuracy" | "combo", "triangles"), _) => &LOOKS,
        (Is::Kind("score" | "accuracy" | "combo" | "pp_counter"), _) => &SKIN_NUMBER,
        (Is::Kind("health" | "key_counter" | "song_progress" | "skip_button"), _)
        | (_, "LegacyRankDisplay") => &TINT_ONLY,
        _ => &[],
    }
}

/// The colours offered beside the field.
pub(crate) const SWATCHES: [&str; 6] = [
    "#FFFFFF", "#000000", "#66CCFF", "#88DA20", "#FFD054", "#FF5A5A",
];
