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
pub const FONT_PROPERTY: &str = "font_family";

/// The group of the component list a component is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Counters,
    Scales,
    Shapes,
}

impl Group {
    pub const ALL: [Group; 3] = [Group::Counters, Group::Scales, Group::Shapes];

    pub(crate) fn key(self) -> &'static str {
        match self {
            Group::Counters => "hud-editor-group-counters",
            Group::Scales => "hud-editor-group-scales",
            Group::Shapes => "hud-editor-group-shapes",
        }
    }
}

/// The small drawing on a component's card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Sample {
    /// A text sample; not localised (numbers and symbols).
    Text(&'static str),
    Bar,
    Pie,
    Meter,
    /// A disc with a cross.
    Aim,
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
pub const CATALOGUE: [Component; 21] = [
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
        Sample::Text("8 /s")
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
        Is::Kind("skip_button"),
        Shapes,
        "skip",
        "skin",
        Sample::Text(">>")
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
        "DrawableGameplayLeaderboard" => "hud-editor-component-leaderboard",
        "SpectatorList" => "hud-editor-component-spectators",
        "mod_display" => "hud-editor-component-mods",
        "SkinnableSprite" => "hud-editor-component-sprite",
        "ArgonWedgePiece" => "hud-editor-component-wedge",
        "LegacyRankDisplay" => "hud-editor-component-legacy-rank",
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
        if let Some(style) = style {
            element.properties.insert(STYLE.to_owned(), style.into());
        }
        element
    }

    /// The lazer class or kind, as shown under the element's name.
    pub(crate) fn id_name(&self) -> &'static str {
        match self.is {
            Is::Kind(k) | Is::Styled(k, _) => k,
            Is::Class(c) => c.rsplit('.').next().unwrap_or(c),
        }
    }
}

fn kind_of(name: &str) -> ComponentKind {
    use ComponentKind as K;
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
        _ => K::Unknown(name.to_owned()),
    }
}

/// Whether `element` draws with sprites of the skin, which a layout can carry itself.
pub fn has_skin_sprites(element: &LayoutElement) -> bool {
    use ComponentKind as K;
    match element.component {
        K::Score | K::Accuracy | K::Combo | K::Health | K::KeyCounter | K::SkipButton => true,
        K::PpCounter => style(element) != "text",
        _ => false,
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
    Text(&'static str),
    Colour,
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
const METER_STYLES: [Choice; 2] = [
    (Key("hud-editor-meter-legacy"), Str("legacy")),
    (Key("hud-editor-meter-bar"), Str("bar")),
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
    Control::Colour,
);
const ACCENT: Setting = setting(
    "accent_colour",
    "hud-editor-setting-colour",
    Control::Colour,
);

const TEXT: [Setting; 5] = [
    setting("text", "hud-editor-setting-text", Control::Text("Circles!")),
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
        Control::Text("{Label}: {Value}"),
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
const FONT_ONLY: [Setting; 1] = [FONT];

/// The settings the game reads of `element`.
pub(crate) fn settings_of(element: &LayoutElement) -> &'static [Setting] {
    let Some(component) = component_of(element) else {
        return &[];
    };
    match (component.is, short(component.id_name())) {
        (_, "TextElement") => &TEXT,
        (_, "BeatmapAttributeText") => &ATTRIBUTE,
        (_, "JudgementCounterDisplay") => &JUDGEMENTS,
        (_, "BoxElement") => &BOX,
        (_, "AimErrorMeter") => &AIM_METER,
        (_, "hit_error_meter") if style(element) == "bar" => &BAR_METER,
        (_, "hit_error_meter") => &METER,
        (Is::Styled("song_progress", "argon"), _) => &PROGRESS,
        (Is::Styled("pp_counter", "text"), _)
        | (
            _,
            "unstable_rate"
            | "LongestComboCounter"
            | "BPMCounter"
            | "ClicksPerSecondCounter"
            | "DefaultRankDisplay",
        ) => &FONT_ONLY,
        _ => &[],
    }
}

/// The colours offered beside the field.
pub(crate) const SWATCHES: [&str; 6] = [
    "#FFFFFF", "#000000", "#66CCFF", "#88DA20", "#FFD054", "#FF5A5A",
];
