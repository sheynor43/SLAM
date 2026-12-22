//! The HUD's text elements of lazer's layouts beside the counters: a text of the player's, the
//! beatmap's data, judgement counts, the rank, the unstable rate, the BPM, the clicks per
//! second, a box and Argon's song progress (ADR-0252).
//!
//! Draw side. An element lays its texts out in its own box in lazer's HUD pixels, so that it
//! takes the room it has in lazer. Lazer's fonts cannot be shipped: a text stands in for one of
//! theirs at the same letter height and baseline ([`Face`]), numbers in cells of their width.
//! Allocation-free once warm ([`InfoElement::new`]).

use std::fmt::Write as _;

use slam_osu::judgement::HitResult;
use slam_osu::scoring::ScoreRank;
use slam_render::Color;
use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::sprite::{Affine, Sprite, SpriteBatch};
use slam_text::{FontRegistry, Layout, LayoutContext, TextStyle};
use slam_ui::hud_layout::{ComponentKind, LayoutElement};

use crate::hit_error::colour_for;
use crate::hud::{NumberText, number_text};
use crate::session::HudValues;

/// The property a song progress element has its look in: `"argon"` is lazer's bar, anything
/// else the pie of a legacy skin.
pub const PROGRESS_STYLE_PROPERTY: &str = "style";
/// The properties lazer's `Width` and `Height` are kept in (ADR-0198).
pub const LAZER_WIDTH: &str = "lazer_width";
pub const LAZER_HEIGHT: &str = "lazer_height";

/// The number of [`BeatmapTexts`] attributes, in the order of lazer's `BeatmapAttribute`.
pub const ATTRIBUTES: usize = 14;
/// The names of lazer's `BeatmapAttribute`, which templates use.
// From osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/Components/BeatmapAttributeText.cs
pub const ATTRIBUTE_NAMES: [&str; ATTRIBUTES] = [
    "CircleSize",
    "HPDrain",
    "Accuracy",
    "ApproachRate",
    "StarRating",
    "Title",
    "Artist",
    "DifficultyName",
    "Creator",
    "Length",
    "RankedStatus",
    "BPM",
    "Source",
    "MaxPP",
];
const STAR_RATING: usize = 4;
const MAX_PP: usize = 13;

/// What a beatmap text shows: the localised label and the value of each attribute.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BeatmapTexts {
    pub labels: [String; ATTRIBUTES],
    pub values: [String; ATTRIBUTES],
}

/// Whether an element of `layout` shows the star rating or the most pp, which take a
/// difficulty calculation.
pub fn needs_rating(layout: &[LayoutElement]) -> bool {
    layout.iter().any(|e| {
        short_name(&e.component) == Some("BeatmapAttributeText") && {
            let attribute = integer(e, "attribute", STAR_RATING);
            let template = string(e, "template", DEFAULT_TEMPLATE);
            [STAR_RATING, MAX_PP].iter().any(|&i| {
                attribute == i && template.contains("{Value}")
                    || template.contains(&format!("{{{}}}", ATTRIBUTE_NAMES[i]))
            })
        }
    })
}

/// The most characters of a player's text shown.
const MAX_TEXT: usize = 256;
const DEFAULT_TEMPLATE: &str = "{Label}: {Value}";

/// `template` with its placeholders filled in for `attribute`.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/Components/BeatmapAttributeText.cs (updateText)
fn fill_template(template: &str, attribute: usize, texts: &BeatmapTexts) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        rest = &rest[open..];
        let value = rest.find('}').and_then(|close| {
            let value = match &rest[1..close] {
                "Label" => texts.labels.get(attribute),
                "Value" => texts.values.get(attribute),
                name => ATTRIBUTE_NAMES
                    .iter()
                    .position(|n| *n == name)
                    .map(|i| &texts.values[i]),
            };
            value.map(|v| (v, close))
        });
        match value {
            Some((value, close)) => {
                out.push_str(value);
                rest = &rest[close + 1..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A font of lazer's and what stands in for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Face {
    /// Torus and its alternate.
    Torus,
    Inter,
    /// The numbers' font.
    Venera,
}

impl Face {
    fn from_typeface(index: usize) -> Face {
        match index {
            0 => Face::Venera,
            3 => Face::Inter,
            _ => Face::Torus,
        }
    }

    fn family(self) -> &'static str {
        match self {
            Face::Torus => slam_text::FALLBACK_FAMILY,
            Face::Inter => slam_text::UI_FAMILY,
            Face::Venera => slam_text::HEADING_FAMILY,
        }
    }

    /// The top of the capitals and the baseline in lazer's line, as fractions of the text's
    /// size (the height of its line). Measured on lazer's own picture; Inter is taken as Torus.
    fn line(self) -> [f32; 2] {
        match self {
            Face::Torus | Face::Inter => [0.296, 0.837],
            Face::Venera => [0.043, 0.754],
        }
    }

    /// The height of the capitals of [`Face::family`] in ems (`OS/2.sCapHeight`).
    fn cap_height(self) -> f32 {
        match self {
            Face::Torus => 0.705,
            Face::Inter => 0.707,
            Face::Venera => 0.69,
        }
    }

    /// The font size at which the stand-in's capitals are as tall as lazer's.
    fn em(self, size: f32) -> f32 {
        let [top, baseline] = self.line();
        size * (baseline - top) / self.cap_height()
    }
}

/// The advance of a digit of Venera at a fixed width, as a fraction of the text's size.
/// Measured on lazer's own picture.
const DIGIT_CELL: f32 = 1.02;

/// One text of an element.
#[derive(Debug, Clone)]
struct Run {
    face: Face,
    weight: u16,
    /// The text's size in lazer's pixels: the height of its line.
    size: f32,
    colour: Color,
    /// Digits in cells of a fixed width, centred in them as a whole.
    fixed: bool,
    text: NumberText,
    /// A text that never changes, instead of `text`.
    fixed_text: Option<String>,
    layout: Layout,
    /// The scale the layout is at; 0 lays it out on the next update.
    scale: f32,
    /// Top left of the text's line in the element's box, in lazer's pixels.
    at: [f32; 2],
    /// Every glyph the text may show.
    warm: Layout,
}

/// The digits and signs the changing texts use.
const WARM_NUMBER: &str = "0123456789:-";

impl Run {
    fn new(face: Face, weight: u16, size: f32, colour: Color) -> Run {
        Run {
            face,
            weight,
            size,
            colour,
            fixed: false,
            text: NumberText::default(),
            fixed_text: None,
            layout: Layout::new(),
            scale: 0.0,
            at: [0.0, 0.0],
            warm: Layout::new(),
        }
    }

    fn number(size: f32, colour: Color) -> Run {
        Run {
            fixed: true,
            ..Run::new(Face::Venera, NUMERIC, size, colour)
        }
    }

    fn label(face: Face, weight: u16, size: f32, colour: Color, text: impl Into<String>) -> Run {
        Run {
            fixed_text: Some(text.into()),
            ..Run::new(face, weight, size, colour)
        }
    }

    fn set(&mut self, text: NumberText) {
        if self.text != text {
            self.text = text;
            self.scale = 0.0;
        }
    }

    fn style(&self, registry: &FontRegistry, scale: f32) -> TextStyle {
        let family = registry
            .family(self.face.family())
            .unwrap_or(slam_text::FamilyId(u32::MAX));
        TextStyle::new(family, self.weight, self.face.em(self.size) * scale)
    }

    fn lay_out(&mut self, context: &mut LayoutContext, registry: &FontRegistry, scale: f32) {
        if self.scale == scale {
            return;
        }
        let style = self.style(registry, scale);
        let text = self
            .fixed_text
            .as_deref()
            .unwrap_or_else(|| self.text.as_str());
        context.layout_into(registry, text, &style, &mut self.layout);
        self.scale = scale;
    }

    /// The width in lazer's pixels.
    fn width(&self) -> f32 {
        if self.fixed {
            self.text.as_str().len() as f32 * DIGIT_CELL * self.size
        } else if self.scale > 0.0 {
            self.layout.width() / self.scale
        } else {
            0.0
        }
    }

    /// Where the layout's top left goes, in window pixels from the element's.
    fn position(&self) -> [f32; 2] {
        let spare = (self.width() * self.scale - self.layout.width()) / 2.0;
        let baseline = self.layout.lines().first().map_or(0.0, |l| l.baseline);
        [
            self.at[0] * self.scale + spare,
            (self.at[1] + self.face.line()[1] * self.size) * self.scale - baseline,
        ]
    }
}

const REGULAR: u16 = 400;
const BOLD: u16 = 700;
/// Lazer's numbers are bold Venera, whose strokes are as thin as this of the stand-in.
const NUMERIC: u16 = 500;

const fn hex(rgb: u32) -> Color {
    Color::rgb(
        ((rgb >> 16) & 0xff) as f32 / 255.0,
        ((rgb >> 8) & 0xff) as f32 / 255.0,
        (rgb & 0xff) as f32 / 255.0,
    )
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/OsuColour.cs (BlueLighter)
const BLUE_LIGHTER: Color = hex(0xddffff);

/// Lazer's `ScoreRank` on its pill: the letters, the pill's colour and the letters'.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/OsuColour.cs (ForRank)
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Online/Leaderboards/DrawableRank.cs (GetRankLetter, GetRankLetterColour)
fn rank_look(rank: ScoreRank) -> (&'static str, Color, Color) {
    // The gradients of S and SS are one colour here: their middle.
    let gold = hex(0xffd054);
    let silver = hex(0xd7eff8);
    match rank {
        ScoreRank::XH => ("SS", hex(0xde31ae), silver),
        ScoreRank::X => ("SS", hex(0xde31ae), gold),
        ScoreRank::SH => ("S", hex(0x02b5c3), silver),
        ScoreRank::S => ("S", hex(0x02b5c3), gold),
        ScoreRank::A => ("A", hex(0x88da20), hex(0x275227)),
        ScoreRank::B => ("B", hex(0xe3b130), hex(0x553a2b)),
        ScoreRank::C => ("C", hex(0xff8e5d), hex(0x473625)),
        ScoreRank::D => ("D", hex(0xff5a5a), hex(0x512525)),
        ScoreRank::F => ("F", hex(0x3f3f3f), hex(0xcc3333)),
    }
}

/// How long a rank shows at least before another takes its place, in milliseconds.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/DefaultRankDisplay.cs
const TIME_BETWEEN_RANKS: f64 = 1500.0;
/// The pill's own size (`DrawableRank`'s `TargetDrawSize`), which the element scales.
const RANK_PILL: [f32; 2] = [64.0, 32.0];

/// The gap between a number and its unit, and between judgement counts.
const UNIT_GAP: f32 = 2.0;
const COUNT_GAP: f32 = 10.0;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/ArgonSongProgress.cs
const PROGRESS_BAR: f32 = 10.0;
const PROGRESS_RADIUS: f32 = 5.0;
const PROGRESS_TIME_SIZE: f32 = 18.0;

/// What an element shows.
#[derive(Debug, Clone)]
enum Kind {
    Text,
    /// The counts of Great, Ok, Meh and Miss that show, with the names below or beside.
    Judgements {
        shown: [bool; 4],
        vertical: bool,
        names: bool,
    },
    Rank {
        size: [f32; 2],
        shown: Option<ScoreRank>,
        since: f64,
    },
    UnstableRate,
    Bpm,
    Clicks,
    Box {
        size: [f32; 2],
        /// Of the shorter side.
        radius: f32,
        colour: Color,
    },
    Progress {
        /// Of the screen's width, or in lazer's pixels.
        width: f32,
        relative: bool,
        times: bool,
        colour: Color,
    },
}

/// The most sprites [`InfoElement::push_shapes`] writes.
pub const MAX_INFO_SHAPES: usize = 2 * ROUNDED_SPRITES;
const ROUNDED_SPRITES: usize = 7;

/// An element of the kinds above.
#[derive(Debug, Clone)]
pub(crate) struct InfoElement {
    kind: Kind,
    runs: Vec<Run>,
    /// The box, in lazer's pixels.
    size: [f32; 2],
    /// How full the song progress is.
    progress: f32,
}

/// The class of an element kept under its lazer name.
fn short_name(kind: &ComponentKind) -> Option<&str> {
    match kind {
        ComponentKind::Unknown(name) => name.rsplit('.').next(),
        _ => None,
    }
}

fn number(e: &LayoutElement, key: &str, default: f32) -> f32 {
    e.properties
        .get(key)
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite())
        // Far past any screen, near enough that the places computed from it stay finite.
        .map_or(default, |v| v.clamp(-1e5, 1e5) as f32)
}

fn integer(e: &LayoutElement, key: &str, default: usize) -> usize {
    e.properties
        .get(key)
        .and_then(|v| v.as_u64())
        .map_or(default, |v| v as usize)
}

fn flag(e: &LayoutElement, key: &str, default: bool) -> bool {
    e.properties
        .get(key)
        .and_then(|v| v.as_bool())
        .unwrap_or(default)
}

fn string<'a>(e: &'a LayoutElement, key: &str, default: &'a str) -> &'a str {
    e.properties
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or(default)
}

/// A `Colour4` as lazer writes it: `#RRGGBB` or `#RRGGBBAA`.
fn colour(e: &LayoutElement, key: &str) -> Color {
    let digits = string(e, key, "#FFFFFF").trim_start_matches('#');
    let channel = |i: usize| {
        digits
            .get(2 * i..2 * i + 2)
            .and_then(|d| u8::from_str_radix(d, 16).ok())
            .map(|v| f32::from(v) / 255.0)
    };
    match (channel(0), channel(1), channel(2)) {
        (Some(r), Some(g), Some(b)) => Color {
            r,
            g,
            b,
            a: channel(3).unwrap_or(1.0),
        },
        _ => Color::WHITE,
    }
}

/// The size lazer keeps for the element, or `default`: it ignores a zero.
fn stored_size(e: &LayoutElement, default: [f32; 2]) -> [f32; 2] {
    let side = |key, default| match number(e, key, default) {
        side if side > 0.0 => side,
        _ => default,
    };
    [
        side(LAZER_WIDTH, default[0]),
        side(LAZER_HEIGHT, default[1]),
    ]
}

impl InfoElement {
    /// The element `e` asks for, if it is one of this module's. Warms its texts: call it off
    /// the hot paths.
    pub fn new(
        e: &LayoutElement,
        texts: &BeatmapTexts,
        context: &mut LayoutContext,
        registry: &FontRegistry,
    ) -> Option<InfoElement> {
        let mut runs = Vec::new();
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/FontAdjustableSkinComponent.cs
        let text = |mut text: String| {
            if let Some((end, _)) = text.char_indices().nth(MAX_TEXT) {
                text.truncate(end);
            }
            Run::label(
                Face::from_typeface(integer(e, "font", 1)),
                integer(e, "text_weight", REGULAR.into()).clamp(100, 900) as u16,
                40.0,
                colour(e, "text_colour"),
                text,
            )
        };
        let unit =
            |size: f32, name: &str| Run::label(Face::Venera, NUMERIC, size, BLUE_LIGHTER, name);
        let kind = match (&e.component, short_name(&e.component)) {
            (_, Some("TextElement")) => {
                runs.push(text(string(e, "text", "Circles!").to_owned()));
                Kind::Text
            }
            (_, Some("BeatmapAttributeText")) => {
                runs.push(text(fill_template(
                    string(e, "template", DEFAULT_TEMPLATE),
                    integer(e, "attribute", STAR_RATING),
                    texts,
                )));
                Kind::Text
            }
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/JudgementCounter/JudgementCounterDisplay.cs
            (_, Some("JudgementCounterDisplay")) => {
                let names = flag(e, "show_judgement_names", true);
                let mut shown = match integer(e, "mode", 0) {
                    3 => [false, false, false, true],
                    _ => [true; 4],
                };
                shown[0] &= flag(e, "show_max_judgement", true);
                for (result, name) in SHOWN_RESULTS {
                    let colour = colour_for(result);
                    runs.push(Run::number(16.0, colour));
                    if names {
                        runs.push(Run::label(Face::Venera, NUMERIC, 8.0, colour, name));
                    }
                }
                Kind::Judgements {
                    shown,
                    vertical: integer(e, "flow_direction", 0) == 1,
                    names,
                }
            }
            (_, Some("DefaultRankDisplay")) => {
                runs.push(Run::new(Face::Venera, NUMERIC, 25.0, Color::WHITE));
                Kind::Rank {
                    size: stored_size(e, [70.0, 35.0]),
                    shown: None,
                    since: 0.0,
                }
            }
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/Triangles/TrianglesUnstableRateCounter.cs
            (ComponentKind::UnstableRate, _) => {
                runs.push(Run::number(16.0, BLUE_LIGHTER));
                runs.push(unit(8.0, "UR"));
                Kind::UnstableRate
            }
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/BPMCounter.cs
            (_, Some("BPMCounter")) => {
                runs.push(Run::number(16.0, BLUE_LIGHTER));
                runs.push(unit(8.0, "BPM"));
                Kind::Bpm
            }
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/ClicksPerSecond/ClicksPerSecondCounter.cs
            (_, Some("ClicksPerSecondCounter")) => {
                runs.push(Run::number(16.0, BLUE_LIGHTER));
                runs.push(unit(6.0, "clicks"));
                runs.push(unit(6.0, "/sec"));
                Kind::Clicks
            }
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/Components/BoxElement.cs
            (_, Some("BoxElement")) => Kind::Box {
                size: stored_size(e, [400.0, 80.0]),
                radius: number(e, "corner_radius", 0.25).clamp(0.0, 0.5),
                colour: colour(e, "accent_colour"),
            },
            (ComponentKind::SongProgress, _)
                if string(e, PROGRESS_STYLE_PROPERTY, "") == "argon" =>
            {
                let times = flag(e, "show_time", true);
                let colour = colour(e, "accent_colour");
                if times {
                    for _ in 0..2 {
                        runs.push(Run::new(Face::Torus, BOLD, PROGRESS_TIME_SIZE, colour));
                    }
                }
                let relative = flag(e, "use_relative_size", true);
                Kind::Progress {
                    width: number(e, LAZER_WIDTH, if relative { 1.0 } else { 0.0 }).max(0.0),
                    relative,
                    times,
                    colour,
                }
            }
            _ => return None,
        };
        for run in &mut runs {
            let style = run.style(registry, 1.0);
            let ranks = matches!(kind, Kind::Rank { .. });
            let warm = match &run.fixed_text {
                Some(text) => text.as_str(),
                None if ranks => "SSABCDF",
                None => WARM_NUMBER,
            };
            context.layout_into(registry, warm, &style, &mut run.warm);
            // The longest text once, so that later ones find room.
            let long = if run.fixed_text.is_some() || ranks {
                warm
            } else {
                "0123456789:-0123456789"
            };
            context.layout_into(registry, long, &style, &mut run.layout);
        }
        Some(InfoElement {
            kind,
            runs,
            size: [0.0, 0.0],
            progress: 0.0,
        })
    }

    /// Lays out what `values` changed. `time` is the HUD's clock in milliseconds, `scale`
    /// window pixels per lazer pixel, `screen` the screen's width in lazer's pixels and
    /// `progress` the song's (0 in the intro) with the seconds since its first object and to its
    /// last. Allocation-free once warm.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        context: &mut LayoutContext,
        registry: &FontRegistry,
        values: &HudValues,
        time: f64,
        scale: f32,
        screen: f32,
        progress: (f64, [f64; 2]),
    ) {
        if scale <= 0.0 {
            return;
        }
        let whole = |n: i64| number_text(format_args!("{n}"));
        match &mut self.kind {
            Kind::Text | Kind::Box { .. } => {}
            Kind::Judgements { names, .. } => {
                let step = if *names { 2 } else { 1 };
                for (i, count) in values.counts.iter().enumerate() {
                    self.runs[i * step].set(whole(i64::from(*count)));
                }
            }
            Kind::Rank { shown, since, .. } => {
                let due = time - *since >= TIME_BETWEEN_RANKS
                    || values.completed
                    || values.rank == ScoreRank::F;
                if shown.is_none() || *shown != Some(values.rank) && due {
                    *shown = Some(values.rank);
                    *since = time;
                    let (letters, _, colour) = rank_look(values.rank);
                    let mut text = NumberText::default();
                    let _ = text.write_str(letters);
                    self.runs[0].set(text);
                    self.runs[0].colour = colour;
                }
            }
            Kind::UnstableRate => {
                let rate = values.unstable_rate;
                self.runs[0].set(whole(rate.unwrap_or(0.0).round_ties_even() as i64));
                // Lazer fades it in over a second; dim until there is a rate.
                let alpha = if rate.is_some() { 1.0 } else { 0.3 };
                for run in &mut self.runs {
                    run.colour.a = alpha;
                }
            }
            Kind::Bpm => self.runs[0].set(whole(round_shown(values.bpm) as i64)),
            Kind::Clicks => self.runs[0].set(whole(i64::from(values.clicks_per_second))),
            Kind::Progress { times, .. } => {
                self.progress = progress.0.clamp(0.0, 1.0) as f32;
                if *times {
                    let [passed, left] = progress.1;
                    self.runs[0].set(clock_text(passed));
                    self.runs[1].set(clock_text(left));
                }
            }
        }
        for run in &mut self.runs {
            run.lay_out(context, registry, scale);
        }
        self.arrange(screen);
    }

    /// Places the texts and takes the box around them.
    fn arrange(&mut self, screen: f32) {
        let line = |runs: &mut [Run]| {
            // Bottom aligned, as the fill flows of a number and its unit.
            let height = runs.iter().fold(0.0f32, |h, r| h.max(r.size));
            let mut x = 0.0;
            for run in runs.iter_mut() {
                run.at = [x, height - run.size];
                x += run.width() + UNIT_GAP;
            }
            [(x - UNIT_GAP).max(0.0), height]
        };
        self.size = match &self.kind {
            Kind::Text => [self.runs[0].width(), self.runs[0].size],
            Kind::Judgements {
                shown,
                vertical,
                names,
            } => {
                let step = if *names { 2 } else { 1 };
                let (mut along, mut across) = (0.0f32, 0.0f32);
                for (runs, _) in self
                    .runs
                    .chunks_mut(step)
                    .zip(shown)
                    .filter(|(_, shown)| **shown)
                {
                    // The name follows the count in the direction of the flow.
                    let mut inner = 0.0;
                    let mut cross = 0.0f32;
                    for run in runs.iter_mut() {
                        let (w, h) = (run.width(), run.size);
                        run.at = if *vertical {
                            [0.0, along + inner]
                        } else {
                            [along + inner, 16.0 - h]
                        };
                        inner += if *vertical { h } else { w };
                        cross = cross.max(if *vertical { w } else { h });
                    }
                    along += inner + COUNT_GAP;
                    across = across.max(cross);
                }
                let along = (along - COUNT_GAP).max(0.0);
                if *vertical {
                    [across, along]
                } else {
                    [along, across]
                }
            }
            Kind::Rank { size, .. } => *size,
            Kind::UnstableRate => {
                let size = line(&mut self.runs);
                self.runs[1].at[1] -= 1.5;
                size
            }
            Kind::Bpm => {
                let size = line(&mut self.runs);
                self.runs[1].at[1] -= 2.0;
                size
            }
            Kind::Clicks => {
                let x = self.runs[0].width() + UNIT_GAP;
                self.runs[0].at = [0.0, 0.0];
                // Two lines ending 3 above the bottom.
                self.runs[1].at = [x, 16.0 - 3.0 - 12.0];
                self.runs[2].at = [x, 16.0 - 3.0 - 6.0];
                let units = self.runs[1].width().max(self.runs[2].width());
                [x + units, 16.0]
            }
            Kind::Box { size, .. } => *size,
            Kind::Progress {
                width,
                relative,
                times,
                ..
            } => {
                let width = if *relative { width * screen } else { *width };
                // Without the times lazer's box has no room for them: seen on its picture.
                let mut height = 2.0 * PROGRESS_BAR;
                if *times {
                    height += PROGRESS_TIME_SIZE;
                    self.runs[0].at = [0.0, 0.0];
                    self.runs[1].at = [width - self.runs[1].width(), 0.0];
                }
                [width, height]
            }
        };
    }

    /// A new attempt: the rank shows at once.
    pub fn restart(&mut self) {
        if let Kind::Rank { shown, .. } = &mut self.kind {
            *shown = None;
        }
    }

    /// The box in lazer's pixels.
    pub fn size(&self) -> [f32; 2] {
        self.size
    }

    /// The layouts whose glyphs the element may show.
    pub fn warm(&self) -> impl Iterator<Item = &Layout> {
        self.runs.iter().map(|r| &r.warm)
    }

    /// The most glyphs [`InfoElement::push_text`] writes.
    pub fn max_glyphs(&self) -> usize {
        self.runs
            .iter()
            .map(|r| r.warm.glyphs().len().max(crate::hud::NUMBER_TEXT_LEN))
            .sum()
    }

    /// Writes the element's shapes with its box's top left at (0, 0).
    pub fn push_shapes(
        &self,
        batch: &mut SpriteBatch,
        scale: f32,
        disc: AtlasRegion,
        white: AtlasRegion,
    ) {
        let mut rounded = |at: [f32; 2], size: [f32; 2], radius: f32, colour: Color| {
            push_rounded(
                batch,
                disc,
                white,
                at.map(|v| v * scale),
                size.map(|v| v * scale),
                radius * scale,
                colour,
            );
        };
        match &self.kind {
            Kind::Box { radius, colour, .. } => {
                let radius = radius * self.size[0].min(self.size[1]);
                rounded([0.0, 0.0], self.size, radius, *colour);
            }
            Kind::Rank {
                shown: Some(rank), ..
            } => {
                let (at, k) = self.pill();
                let size = RANK_PILL.map(|v| v * k);
                rounded(at, size, size[1] / 2.0, rank_look(*rank).1);
            }
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/ArgonSongProgressBar.cs
            Kind::Progress { colour, .. } => {
                let at = [0.0, self.size[1] - PROGRESS_BAR];
                let tint = |grey: f32, alpha: f32| Color {
                    r: colour.r * grey,
                    g: colour.g * grey,
                    b: colour.b * grey,
                    a: colour.a * alpha,
                };
                let bar = [self.size[0], PROGRESS_BAR];
                rounded(at, bar, PROGRESS_RADIUS, tint(0.2, 0.3));
                let full = [bar[0] * self.progress, bar[1]];
                rounded(at, full, PROGRESS_RADIUS.min(full[0] / 2.0), tint(0.9, 1.0));
            }
            _ => {}
        }
    }

    /// The rank's pill fitted into the box: its top left and scale.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Online/Leaderboards/DrawableRank.cs (load)
    fn pill(&self) -> ([f32; 2], f32) {
        let k = (self.size[0] / RANK_PILL[0]).min(self.size[1] / RANK_PILL[1]);
        let at = [0, 1].map(|i| (self.size[i] - RANK_PILL[i] * k) / 2.0);
        (at, k)
    }

    /// The texts to write with their place in window pixels, colour and scale.
    pub fn texts(&self) -> impl Iterator<Item = (&Layout, Affine, Color)> {
        let shown = |i: usize| match &self.kind {
            Kind::Judgements { shown, names, .. } => shown[if *names { i / 2 } else { i }],
            _ => true,
        };
        self.runs
            .iter()
            .enumerate()
            .filter(move |(i, _)| shown(*i))
            .map(|(_, run)| {
                let map = if let Kind::Rank { .. } = self.kind {
                    let ([x, y], k) = self.pill();
                    // Centred in the pill with 5 above the line (`Padding`).
                    let left = (RANK_PILL[0] * run.scale - run.layout.width()) / 2.0;
                    let top = (RANK_PILL[1] - run.size - 5.0) / 2.0 + 5.0;
                    let [_, line] = run.position();
                    let at = [
                        x * run.scale + left * k,
                        y * run.scale + (top * run.scale + line) * k,
                    ];
                    Affine::about([0.0, 0.0], k, 0.0, at)
                } else {
                    Affine::about([0.0, 0.0], 1.0, 0.0, run.position())
                };
                (&run.layout, map, run.colour)
            })
    }
}

/// The judgements lazer counts as basic, with their names on the counter.
const SHOWN_RESULTS: [(HitResult, &str); 4] = [
    (HitResult::Great, "GREAT"),
    (HitResult::Ok, "OK"),
    (HitResult::Meh, "MEH"),
    (HitResult::Miss, "MISS"),
];

/// `v` as .NET rounds it to show a whole number: to 15 significant digits first, then halves
/// away from zero, so that 175.49999999999991 shows as 176. Allocation-free.
pub fn round_shown(v: f64) -> f64 {
    let digits = number_text(format_args!("{v:.14e}"));
    digits.as_str().parse().unwrap_or(v).round()
}

/// `m:ss` of milliseconds, whole seconds down (`Math.Floor`).
fn clock_text(ms: f64) -> NumberText {
    let seconds = (ms / 1000.0).floor() as i64;
    let sign = if seconds < 0 { "-" } else { "" };
    let seconds = seconds.unsigned_abs();
    number_text(format_args!("{sign}{}:{:02}", seconds / 60, seconds % 60))
}

/// A rectangle with corners of `radius`, in window pixels: quarters of `disc` and three
/// rectangles between them, none over another.
fn push_rounded(
    batch: &mut SpriteBatch,
    disc: AtlasRegion,
    white: AtlasRegion,
    at: [f32; 2],
    size: [f32; 2],
    radius: f32,
    colour: Color,
) {
    if size[0] <= 0.0 || size[1] <= 0.0 || colour.a <= 0.0 {
        return;
    }
    let r = radius.clamp(0.0, size[0].min(size[1]) / 2.0);
    let mut sprite = |region: &AtlasRegion, uv: UvRect, x: f32, y: f32, w: f32, h: f32| {
        if w > 0.0 && h > 0.0 {
            let mut sprite = Sprite::new(region.texture, uv, [at[0] + x, at[1] + y], [w, h]);
            sprite.colour = colour;
            batch.push(&sprite);
        }
    };
    let uv = disc.uv;
    let (u, v) = ((uv.u0 + uv.u1) / 2.0, (uv.v0 + uv.v1) / 2.0);
    let (right, bottom) = (size[0] - r, size[1] - r);
    sprite(&disc, UvRect { u1: u, v1: v, ..uv }, 0.0, 0.0, r, r);
    sprite(&disc, UvRect { u0: u, v1: v, ..uv }, right, 0.0, r, r);
    sprite(&disc, UvRect { u1: u, v0: v, ..uv }, 0.0, bottom, r, r);
    sprite(&disc, UvRect { u0: u, v0: v, ..uv }, right, bottom, r, r);
    sprite(&white, white.uv, r, 0.0, size[0] - 2.0 * r, r);
    sprite(&white, white.uv, 0.0, r, size[0], size[1] - 2.0 * r);
    sprite(&white, white.uv, r, bottom, size[0] - 2.0 * r, r);
}

#[cfg(test)]
mod tests;
