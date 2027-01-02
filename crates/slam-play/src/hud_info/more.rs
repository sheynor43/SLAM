//! Lazer's Argon and Triangles counters, keys and health bars, the mods, the player and the
//! shapes. Their pictures and fonts are not distributed with SLAM: the sizes, places and
//! moves are lazer's, the shapes and the stand-in fonts are not.

mod board;

use slam_render::Blend;
use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::sprite::{Affine, SpriteBatch};
use slam_ui::hud_layout::{ComponentKind, LayoutElement};

use super::{
    BLUE_LIGHTER, BeatmapTexts, Face, InfoFrame, LAZER_BOLD, PROGRESS_STYLE_PROPERTY, REGULAR, Run,
    SHOWN_RESULTS, colour, flag, hex, integer, number, short_name, stored_size, string,
};
use crate::circles::{Easing, value_at};
use crate::hit_error::colour_for;
use crate::hud::{NumberText, Roll, format_accuracy, format_combo, format_score, number_text};
use crate::key_overlay::KEYS;
use crate::session::HudValues;

pub(crate) use board::MAX_BOARD_SHAPES;
pub use board::{BoardScore, MAX_BOARD_SCORES};
pub use board::{FIRST_PROPERTY, OTHERS_PROPERTY, OWN_PROPERTY, PLATE_PROPERTY};

/// A mod as the HUD shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct HudMod {
    pub acronym: String,
    /// The colour of its type.
    pub colour: Color,
    /// What it adds to its icon (`ExtendedIconInformation`), such as a speed.
    pub extended: String,
}

/// The most mods shown.
const MAX_MODS: usize = 10;

/// A key as the overlay last saw it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct KeyNow {
    pub label: &'static str,
    pub count: u32,
    pub held: bool,
}

/// Which value a counter shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum What {
    Score,
    Accuracy,
    Combo,
    Pp,
    UnstableRate,
}

impl What {
    fn label(self, labels: &super::InfoLabels) -> &str {
        match self {
            What::Score => &labels.score,
            What::Accuracy => &labels.accuracy,
            What::Combo => &labels.combo,
            What::Pp => "PP",
            What::UnstableRate => "UR",
        }
    }
}

#[derive(Debug, Clone)]
pub(super) enum More {
    /// Runs: the label, the wireframes, the digits; the accuracy's fraction and percent.
    Argon {
        what: What,
        label: bool,
        combo: Option<u32>,
        pop: Pop,
        roll: Option<Roll>,
    },
    /// Runs: a label, wireframes and digits per result.
    ArgonJudgements {
        shown: [bool; 4],
        vertical: bool,
        label: bool,
    },
    Triangles(What),
    Wedge {
        size: [f32; 2],
        colour: Color,
        shear: f32,
        /// The height the shear is about.
        pivot: f32,
    },
    BlackBox {
        alpha: f32,
        spin: bool,
        time: f64,
    },
    Avatar {
        size: [f32; 2],
        radius: f32,
    },
    Flag {
        size: [f32; 2],
    },
    /// Runs: the acronym and the extended text of each.
    Mods {
        colours: Vec<(Color, bool)>,
        vertical: bool,
        spacing: [f32; 2],
    },
    ArgonHealth(Box<ArgonBar>),
    TrianglesHealth(FlatBar),
    /// Runs: the name and the count of each key.
    Keys {
        argon: bool,
        count: usize,
        keys: [KeyLook; KEYS],
        time: f64,
    },
    /// A text alone: the player's name.
    Name,
    Board(Box<board::Board>),
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/ArgonCounterTextComponent.cs
/// The digits' cells and their font's: 240 pixel images at an eighth, 2 closer.
const CELL: f32 = 28.0;
const GLYPH: f32 = 30.0;
/// Where the digits' feet are in a cell, and how tall they are.
const DIGIT_BASE: f32 = 26.125;
const DIGIT_HEIGHT: f32 = 22.25;
/// Of the image of a point.
const DOT: f32 = 6.5;
const LABEL_LINE: f32 = 12.0;
const LABEL_X: f32 = 2.5;
/// The accuracy's fraction and its place under the top of the digits.
const FRACTION: f32 = 0.5;
const FRACTION_TOP: f32 = 4.0;
const JUDGEMENT_GAP: f32 = 16.0;
const ARGON_ROLL: f64 = 250.0;

const LABEL_COLOUR: Color = hex(0x99ddff);

/// Digits of an Argon counter at `scale` of their size.
fn argon_digits(scale: f32, colour: Color) -> Run {
    let [top, base] = Face::Venera.line();
    Run {
        fixed: true,
        cell: CELL * scale,
        ..Run::new(
            Face::Venera,
            LAZER_BOLD,
            DIGIT_HEIGHT / (base - top) * scale,
            colour,
        )
    }
}

/// The top of a run of [`argon_digits`] whose image starts at `y`.
fn digit_top(run: &Run, y: f32, scale: f32) -> f32 {
    y + DIGIT_BASE * scale - Face::Venera.line()[1] * run.size
}

/// The jump of a combo and its flash on a miss.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/ArgonComboCounter.cs (load)
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Pop {
    from: f32,
    start: f64,
    duration: f64,
    /// When a combo was last lost: it flashes red apart from the jump.
    missed: Option<f64>,
    scale: f32,
    /// How red it is.
    red: f32,
}

impl Pop {
    const FLASH: f64 = 2000.0;

    fn change(&mut self, old: u32, new: u32, time: f64) {
        let up = new > old;
        let miss = old > 1 && new == 0;
        if miss {
            self.missed = Some(time);
        }
        self.from = (self.at(time) * if up { 1.1 } else { 0.8 }).clamp(0.6, 1.4);
        self.duration = if miss { Self::FLASH } else { 500.0 };
        self.start = time;
    }

    fn eased(&self, time: f64, from: f32, to: f32) -> f32 {
        if self.duration <= 0.0 || time >= self.start + self.duration {
            return to;
        }
        let end = self.start + self.duration;
        value_at(
            time.max(self.start),
            from,
            to,
            self.start,
            end,
            Easing::OutQuint,
        )
    }

    fn at(&self, time: f64) -> f32 {
        self.eased(time, self.from, 1.0)
    }

    fn update(&mut self, time: f64) {
        self.scale = self.at(time);
        self.red = self.missed.map_or(0.0, |at| {
            let since = (time - at).clamp(0.0, Self::FLASH);
            value_at(since, 1.0, 0.0, 0.0, Self::FLASH, Easing::OutQuint)
        });
    }
}

/// How a key of Argon or Triangles is drawn.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct KeyLook {
    held: bool,
    since: f64,
    /// How pressed it was when that changed, and is now: 0..=1.
    from: f32,
    now: f32,
}

impl KeyLook {
    fn update(&mut self, held: bool, time: f64, [down, up]: [f64; 2]) {
        if held != self.held {
            *self = KeyLook {
                held,
                since: time,
                from: self.now,
                now: self.now,
            };
        }
        let (to, duration, easing) = if self.held {
            (1.0, down, Easing::OutQuint)
        } else {
            (0.0, up, Easing::OutQuart)
        };
        self.now = if time >= self.since + duration {
            to
        } else {
            let end = self.since + duration;
            value_at(time.max(self.since), self.from, to, self.since, end, easing)
        };
    }
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/ArgonKeyCounter.cs
const ARGON_KEY: [f32; 2] = [52.5, 45.0];
const ARGON_KEY_LINE: f32 = 4.5;
const ARGON_KEY_OFFSET: f32 = 4.0;
const ARGON_KEY_GAP: f32 = 2.0;
/// The size of lazer's picture of a key.
// From osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/DefaultKeyCounter.cs
const TRIANGLES_KEY: [f32; 2] = [79.0, 128.0];

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/UI/ModIcon.cs, osu.Game/Screens/Play/HUD/ModDisplay.cs
const MOD_ICON: f32 = 80.0;
const MOD_SCALE: f32 = 0.6;
/// The hexagon in the icon, and the plate of the extended text behind it.
const MOD_HEXAGON: [f32; 2] = [80.0 * 131.0 / 135.0, 80.0 * 92.0 / 135.0];
const MOD_EXTENDED_X: f32 = MOD_ICON - 22.0;
const MOD_EXTENDED: f32 = 116.0;
/// How far the hexagon's points are from its flat top.
const MOD_POINT: f32 = 15.0;

/// `n` with commas between thousands (`#,0`).
fn grouped(n: u64) -> NumberText {
    let part = |unit: u64| n / unit % 1000;
    let (b, m, t, rest) = (n / 1_000_000_000, part(1_000_000), part(1000), part(1));
    match n {
        0..1000 => number_text(format_args!("{rest}")),
        1000..1_000_000 => number_text(format_args!("{t},{rest:03}")),
        1_000_000..1_000_000_000 => number_text(format_args!("{m},{t:03},{rest:03}")),
        _ => number_text(format_args!("{b},{m:03},{t:03},{rest:03}")),
    }
}

/// `colour` times `amount` less light, as `Color4Extensions.Darken`.
fn darker(colour: Color, amount: f32) -> Color {
    let k = 1.0 + amount;
    Color {
        r: colour.r / k,
        g: colour.g / k,
        b: colour.b / k,
        a: colour.a,
    }
}

fn faded(colour: Color, alpha: f32) -> Color {
    Color {
        a: colour.a * alpha,
        ..colour
    }
}

impl More {
    pub(super) fn new(
        e: &LayoutElement,
        texts: &BeatmapTexts,
        runs: &mut Vec<Run>,
    ) -> Option<More> {
        let style = string(e, PROGRESS_STYLE_PROPERTY, "");
        let what = match &e.component {
            ComponentKind::Score => Some(What::Score),
            ComponentKind::Accuracy => Some(What::Accuracy),
            ComponentKind::Combo => Some(What::Combo),
            ComponentKind::PpCounter => Some(What::Pp),
            ComponentKind::UnstableRate => Some(What::UnstableRate),
            _ => None,
        };
        let wire = faded(
            Color::WHITE,
            number(e, "wireframe_opacity", 0.25).clamp(0.0, 1.0),
        );
        let label = flag(e, "show_label", true);
        let torus =
            |size, colour, text: String| Run::label(Face::Torus, LAZER_BOLD, size, colour, text);
        Some(
            match (&e.component, what, style, short_name(&e.component)) {
                (_, Some(what), "argon", _) => {
                    runs.push(torus(
                        LABEL_LINE,
                        LABEL_COLOUR,
                        what.label(&texts.info).into(),
                    ));
                    runs.push(argon_digits(1.0, wire));
                    runs.push(argon_digits(1.0, Color::WHITE));
                    if what == What::Accuracy {
                        let point = |colour| Run {
                            fixed: false,
                            fixed_text: Some(".".into()),
                            ..argon_digits(FRACTION, colour)
                        };
                        let percent = |text: &str, colour| Run {
                            fixed_text: Some(text.into()),
                            ..argon_digits(1.0, colour)
                        };
                        runs.push(argon_digits(FRACTION, wire));
                        runs.push(argon_digits(FRACTION, Color::WHITE));
                        runs.push(point(Color::WHITE));
                        runs.push(percent("8", wire));
                        runs.push(percent("%", Color::WHITE));
                    }
                    More::Argon {
                        what,
                        label,
                        combo: None,
                        pop: Pop {
                            scale: 1.0,
                            ..Pop::default()
                        },
                        roll: None,
                    }
                }
                // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/Default{Score,Accuracy,Combo}Counter.cs
                (_, Some(what @ (What::Score | What::Accuracy | What::Combo)), "triangles", _) => {
                    let size = if what == What::Score { 40.0 } else { 20.0 };
                    runs.push(Run {
                        fixed: what == What::Score,
                        ..Run::number(size, BLUE_LIGHTER)
                    });
                    More::Triangles(what)
                }
                // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/Components/ArgonJudgementCounterDisplay.cs
                (_, _, _, Some("ArgonJudgementCounterDisplay")) => {
                    let mut shown = match integer(e, "mode", 0) {
                        3 => [false, false, false, true],
                        _ => [true; 4],
                    };
                    shown[0] &= flag(e, "show_max_judgement", true);
                    for (result, name) in SHOWN_RESULTS.into_iter().zip(&texts.info.judgements) {
                        let own = colour_for(result);
                        let text = if label { Color::WHITE } else { own };
                        runs.push(torus(LABEL_LINE, own, name.into()));
                        runs.push(argon_digits(1.0, Color { a: wire.a, ..text }));
                        runs.push(argon_digits(1.0, text));
                    }
                    More::ArgonJudgements {
                        shown,
                        vertical: integer(e, "flow_direction", 0) == 1,
                        label,
                    }
                }
                // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/ArgonWedgePiece.cs
                (_, _, _, Some("ArgonWedgePiece")) => More::Wedge {
                    size: stored_size(e, [400.0, 100.0]),
                    colour: if e.properties.contains_key("accent_colour") {
                        colour(e, "accent_colour")
                    } else {
                        hex(0x66ccff)
                    },
                    shear: if flag(e, "invert_shear", false) {
                        -0.8
                    } else {
                        0.8
                    },
                    pivot: 0.0,
                },
                // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Skinning/Components/BigBlackBox.cs
                (_, _, _, Some("BigBlackBox")) => {
                    runs.push(Run::label(
                        Face::Torus,
                        REGULAR,
                        40.0,
                        Color::WHITE,
                        &texts.info.black_box,
                    ));
                    More::BlackBox {
                        // `box_alpha` before 2026.1215.0, renamed as layouts are read.
                        alpha: number(e, "opacity", 1.0).clamp(0.0, 1.0),
                        spin: flag(e, "text_spin", false),
                        time: 0.0,
                    }
                }
                (_, _, _, Some("PlayerName")) => {
                    let weight = integer(e, "text_weight", REGULAR.into()).clamp(100, 900) as u16;
                    runs.push(Run::label(
                        Face::from_typeface(integer(e, "font", 1)),
                        weight,
                        40.0,
                        colour(e, "text_colour"),
                        texts.player.clone(),
                    ));
                    More::Name
                }
                // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/PlayerAvatar.cs
                // Without an account there is no picture: the name's first letter.
                (_, _, _, Some("PlayerAvatar")) => {
                    let size = stored_size(e, [80.0, 80.0]);
                    let letter: String = texts.player.chars().take(1).collect();
                    let side = size[0].min(size[1]) * 0.5;
                    runs.push(torus(side, Color::WHITE, letter.to_uppercase()));
                    More::Avatar {
                        size,
                        radius: number(e, "corner_radius", 0.25).clamp(0.0, 0.5) * 80.0,
                    }
                }
                // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/PlayerFlag.cs
                // No account, no country: the flag of an unknown one.
                (_, _, _, Some("PlayerFlag")) => {
                    let size = stored_size(e, [40.0, 40.0 / 1.4]);
                    runs.push(torus(size[1] * 0.7, hex(0xaaaaaa), "?".into()));
                    More::Flag { size }
                }
                (ComponentKind::ModDisplay, ..) => {
                    let extended = flag(e, "show_extended_information", true);
                    let mut colours = Vec::new();
                    for m in texts.mods.iter().take(MAX_MODS) {
                        let ink = darker(m.colour, 9.0);
                        let long = extended && !m.extended.is_empty();
                        runs.push(Run::label(
                            Face::Venera,
                            LAZER_BOLD,
                            22.0 * MOD_SCALE,
                            ink,
                            m.acronym.clone(),
                        ));
                        let text = if long {
                            m.extended.clone()
                        } else {
                            String::new()
                        };
                        runs.push(torus(34.0 * MOD_SCALE, m.colour, text));
                        colours.push((m.colour, long));
                    }
                    More::Mods {
                        colours,
                        vertical: integer(e, "direction", 0) == 1,
                        // Nothing hovers it in a play: contracted unless it always expands.
                        spacing: match integer(e, "expansion_mode_setting", 0) {
                            1 => [5.0, -10.0],
                            _ => [-25.0, -25.0],
                        },
                    }
                }
                (_, _, _, Some("DrawableGameplayLeaderboard")) => {
                    More::Board(Box::new(board::Board::new(e, texts, runs)))
                }
                (ComponentKind::Health, _, "argon", _) => {
                    More::ArgonHealth(Box::new(ArgonBar::new(e)))
                }
                (ComponentKind::Health, _, "triangles", _) => {
                    More::TrianglesHealth(FlatBar::default())
                }
                (ComponentKind::KeyCounter, _, "argon" | "triangles", _) => {
                    let argon = style == "argon";
                    for _ in 0..KEYS {
                        if argon {
                            runs.push(torus(15.0, LABEL_COLOUR, String::new()));
                            runs.push(Run::new(Face::Torus, LAZER_BOLD, 21.0, Color::WHITE));
                        } else {
                            runs.push(Run::label(Face::Venera, LAZER_BOLD, 12.0, Color::WHITE, ""));
                            runs.push(Run::new(Face::Torus, REGULAR, 16.0, Color::WHITE));
                        }
                    }
                    for run in runs.iter_mut().step_by(2) {
                        // The names come with the first frame.
                        run.fixed_text = None;
                    }
                    More::Keys {
                        argon,
                        count: 0,
                        keys: Default::default(),
                        time: 0.0,
                    }
                }
                _ => return None,
            },
        )
    }

    /// The characters run `index` may show: it is laid out with them once.
    pub(super) fn warm(&self, index: usize) -> Option<[&'static str; 2]> {
        match self {
            More::Argon {
                what: What::Combo, ..
            } if index == 2 => Some(["0123456789x", "0123456789x"]),
            More::Triangles(What::Combo) => Some(["0123456789x", "0123456789x"]),
            More::Triangles(What::Accuracy) => Some(["0123456789.%", "0123456789.%"]),
            More::Keys { .. } if index.is_multiple_of(2) => Some(["K1M2B3", "K1M2B3"]),
            More::Keys { .. } => Some(["0123456789,", "0,123,456,789"]),
            More::Board(_) => match index % board::RUNS {
                0 => Some(["#0123456789-", "#01"]),
                3 => Some(["0123456789.%", "100.00%"]),
                4 => Some(["0123456789,", "0,123,456,789"]),
                _ => Some(["0123456789x", "0123456789x"]),
            },
            _ => None,
        }
    }

    /// Whether the player may give its texts other colours.
    pub(super) fn takes_colours(&self) -> bool {
        matches!(
            self,
            More::Argon { .. } | More::Triangles(_) | More::Name | More::ArgonJudgements { .. }
        )
    }

    /// Makes the texts fit that cannot make their element grow. Off the hot paths.
    pub(super) fn fit(
        &self,
        runs: &mut [Run],
        context: &mut slam_text::LayoutContext,
        registry: &slam_text::FontRegistry,
    ) {
        if let More::Board(board) = self {
            board.fit_names(runs, context, registry);
        }
    }

    pub(super) fn restart(&mut self) {
        match self {
            More::Argon {
                combo, pop, roll, ..
            } => {
                *combo = None;
                *roll = None;
                *pop = Pop {
                    scale: 1.0,
                    ..Pop::default()
                };
            }
            More::ArgonHealth(bar) => bar.restart(),
            More::Board(board) => board.restart(),
            More::TrianglesHealth(bar) => *bar = FlatBar::default(),
            _ => {}
        }
    }

    pub(super) fn update(
        &mut self,
        runs: &mut [Run],
        values: &HudValues,
        now: f64,
        frame: &InfoFrame,
    ) {
        let eights = |n: usize| number_text(format_args!("{:8<n$}", ""));
        let digits = |n: u64| n.checked_ilog10().unwrap_or(0) as usize + 1;
        match self {
            More::Argon {
                what,
                combo,
                pop,
                roll,
                ..
            } => {
                // Every Argon counter rolls as long (`RollingDuration`).
                let mut rolled = |value: f64| {
                    let whole = *what != What::Accuracy;
                    match roll {
                        Some(roll) => roll.set(value, frame.last, now, ARGON_ROLL, whole),
                        None => *roll = Some(Roll::at_rest(value)),
                    }
                    match roll {
                        Some(roll) if frame.animations => roll.at(now),
                        _ => value,
                    }
                };
                match what {
                    What::Score => {
                        let score = rolled(values.score.max(0) as f64).round_ties_even() as u64;
                        runs[1].set(eights(digits(score).max(6)));
                        runs[2].set(number_text(format_args!("{score}")));
                    }
                    What::Accuracy => {
                        let text = format_accuracy(rolled(values.accuracy));
                        let (whole, rest) = text.as_str().split_once('.').unwrap_or(("0", "00%"));
                        runs[1].set(eights(3));
                        runs[2].set(number_text(format_args!("{whole}")));
                        runs[3].set(eights(2));
                        let rest = rest.trim_end_matches('%');
                        runs[4].set(number_text(format_args!("{rest}")));
                    }
                    What::Combo => {
                        let new = values.combo;
                        match *combo {
                            Some(old) if old != new => pop.change(old, new, now),
                            _ => {}
                        }
                        *combo = Some(new);
                        pop.update(now);
                        let shown = rolled(new.into()).round_ties_even() as u32;
                        runs[1].set(eights(digits(shown.into()) + 1));
                        runs[2].set(format_combo(shown));
                    }
                    What::Pp | What::UnstableRate => {
                        let value = match what {
                            What::Pp => values.pp.map(u64::from),
                            _ => values
                                .unstable_rate
                                .map(|r| r.max(0.0).round_ties_even() as u64),
                        };
                        let n = rolled(value.unwrap_or(0) as f64).round_ties_even() as u64;
                        runs[1].set(eights(digits(n).max(3)));
                        runs[2].set(number_text(format_args!("{n}")));
                        super::dim(&mut runs[2..], value.is_none());
                    }
                }
            }
            More::ArgonJudgements {
                shown, vertical, ..
            } => {
                let length = |n: u32| digits(n.into()).max(2);
                let most = values
                    .counts
                    .iter()
                    .zip(&*shown)
                    .filter(|(_, shown)| **shown)
                    .map(|(n, _)| length(*n))
                    .max()
                    .unwrap_or(2);
                for (runs, &n) in runs.chunks_mut(3).zip(&values.counts) {
                    runs[1].set(eights(if *vertical { most } else { length(n) }));
                    runs[2].set(number_text(format_args!("{n}")));
                }
            }
            More::Triangles(what) => runs[0].set(match what {
                What::Score => format_score(frame.rolled.0.max(0)),
                What::Accuracy => format_accuracy(frame.rolled.1),
                _ => format_combo(values.combo),
            }),
            More::Wedge { size, pivot, .. } => *pivot = frame.pivot * size[1],
            More::BlackBox { time, .. } => *time = now,
            More::ArgonHealth(bar) => {
                let width = if bar.relative {
                    bar.width * frame.screen
                } else {
                    bar.width
                };
                bar.update(frame.health, values, now, width);
            }
            More::Board(board) => board.update(runs, values, now, frame),
            More::TrianglesHealth(bar) => bar.update(frame.health, values.hits, now, frame.screen),
            More::Keys {
                argon,
                count,
                keys,
                time,
            } => {
                *time = now;
                *count = frame.key_count;
                let times = if *argon { [60.0, 250.0] } else { [80.0, 640.0] };
                for (i, (key, look)) in frame.keys.iter().zip(keys).enumerate() {
                    look.update(key.held, now, times);
                    runs[2 * i].set(number_text(format_args!("{}", key.label)));
                    runs[2 * i + 1].set(grouped(key.count.into()));
                    let up = if *argon { LABEL_COLOUR } else { Color::WHITE };
                    let down = if *argon { Color::WHITE } else { hex(0xa9a9a9) };
                    runs[2 * i].colour = Color::mix(up, down, look.now);
                    if !*argon {
                        runs[2 * i + 1].colour = runs[2 * i].colour;
                    }
                }
            }
            More::Avatar { .. } | More::Flag { .. } | More::Mods { .. } | More::Name => {}
        }
    }

    /// Places the texts and takes the box around them.
    pub(super) fn arrange(&self, runs: &mut [Run]) -> [f32; 2] {
        let length = |run: &Run| run.text.as_str().len() as f32;
        let centre = |run: &mut Run, [x, y]: [f32; 2], size: [f32; 2]| {
            // The letters in the middle, not the line.
            let [top, base] = run.face.line();
            run.at = [
                x + (size[0] - run.width()) / 2.0,
                y + size[1] / 2.0 - (top + base) / 2.0 * run.size,
            ];
        };
        match self {
            More::Argon { what, label, .. } => {
                let top = if *label { LABEL_LINE } else { 0.0 };
                runs[0].at = [LABEL_X, 0.0];
                let cells = length(&runs[1]);
                runs[1].at = [0.0, digit_top(&runs[1], top, 1.0)];
                let left = (cells - length(&runs[2])) * CELL;
                runs[2].at = [left, digit_top(&runs[2], top, 1.0)];
                let mut width = cells * CELL + (GLYPH - CELL);
                if *what == What::Accuracy {
                    let y = FRACTION_TOP + 2.0 * top;
                    let dot = (DOT - (GLYPH - CELL)) * FRACTION;
                    runs[5].at = [width, digit_top(&runs[5], y, FRACTION)];
                    for run in &mut runs[3..5] {
                        run.at = [width + dot, digit_top(run, y, FRACTION)];
                    }
                    width += dot + (2.0 * CELL + (GLYPH - CELL)) * FRACTION;
                    for run in &mut runs[6..8] {
                        run.at = [width, digit_top(run, top, 1.0)];
                    }
                    width += GLYPH;
                }
                if *label {
                    width = width.max(LABEL_X + runs[0].width());
                }
                [width, top + GLYPH]
            }
            More::ArgonJudgements {
                shown,
                vertical,
                label,
            } => {
                let top = if *label { LABEL_LINE } else { 0.0 };
                let height = top + GLYPH;
                let (mut along, mut across) = (0.0f32, 0.0f32);
                for (runs, _) in runs.chunks_mut(3).zip(shown).filter(|(_, shown)| **shown) {
                    let [x, y] = if *vertical {
                        [0.0, along]
                    } else {
                        [along, 0.0]
                    };
                    let cells = length(&runs[1]);
                    runs[0].at = [x + LABEL_X, y];
                    runs[1].at = [x, digit_top(&runs[1], y + top, 1.0)];
                    let left = (cells - length(&runs[2])) * CELL;
                    runs[2].at = [x + left, digit_top(&runs[2], y + top, 1.0)];
                    let mut width = cells * CELL + (GLYPH - CELL);
                    if *label {
                        width = width.max(LABEL_X + runs[0].width());
                    }
                    along += JUDGEMENT_GAP + if *vertical { height } else { width };
                    across = across.max(if *vertical { width } else { height });
                }
                let along = (along - JUDGEMENT_GAP).max(0.0);
                if *vertical {
                    [across, along]
                } else {
                    [along, across]
                }
            }
            More::Triangles(_) | More::Name => [runs[0].width(), runs[0].size],
            More::Wedge { size, .. } => *size,
            More::BlackBox { .. } => {
                centre(&mut runs[0], [0.0; 2], [250.0; 2]);
                [250.0; 2]
            }
            More::Avatar { size, .. } | More::Flag { size } => {
                centre(&mut runs[0], [0.0; 2], *size);
                *size
            }
            More::Mods { colours, .. } => {
                let mut size = [MOD_ICON * MOD_SCALE; 2];
                for i in 0..colours.len() {
                    let [x, y] = self.mod_place(i);
                    let icon = MOD_ICON * MOD_SCALE;
                    centre(&mut runs[2 * i], [x, y], [icon; 2]);
                    let plate = [x + MOD_EXTENDED_X * MOD_SCALE + 6.0 * MOD_SCALE, y];
                    centre(
                        &mut runs[2 * i + 1],
                        plate,
                        [MOD_EXTENDED * MOD_SCALE, icon],
                    );
                    size = [
                        size[0].max(x + mod_width(colours[i].1)),
                        size[1].max(y + icon),
                    ];
                }
                size
            }
            More::ArgonHealth(bar) => bar.size,
            More::Board(board) => {
                board.arrange(runs);
                board.size()
            }
            More::TrianglesHealth(bar) => [bar.width, FlatBar::HEIGHT],
            More::Keys { argon, count, .. } => {
                let ([w, h], gap) = if *argon {
                    (ARGON_KEY, ARGON_KEY_GAP)
                } else {
                    (TRIANGLES_KEY, 0.0)
                };
                for i in 0..*count {
                    let x = i as f32 * (w + gap);
                    let pair = &mut runs[2 * i..2 * i + 2];
                    if *argon {
                        pair[0].at = [x, ARGON_KEY_LINE + ARGON_KEY_OFFSET];
                        pair[1].at = [x, h - pair[1].size];
                    } else {
                        centre(&mut pair[0], [x, -0.25 * h], [w, h]);
                        centre(&mut pair[1], [x, 0.25 * h], [w, h]);
                    }
                }
                let n = *count as f32;
                [(n * (w + gap) - gap).max(0.0), h]
            }
        }
    }

    fn mod_place(&self, index: usize) -> [f32; 2] {
        let More::Mods {
            colours,
            vertical,
            spacing,
        } = self
        else {
            return [0.0; 2];
        };
        if *vertical {
            return [0.0, index as f32 * (MOD_ICON * MOD_SCALE + spacing[1])];
        }
        let before = colours[..index].iter();
        [
            before.map(|(_, long)| mod_width(*long) + spacing[0]).sum(),
            0.0,
        ]
    }

    /// Whether run `index` shows, with its map in window pixels and how red it flashes.
    pub(super) fn look(&self, index: usize, scale: f32) -> Option<(Affine, f32)> {
        let still = Some((Affine::IDENTITY, 0.0));
        match self {
            More::Argon { label, pop, .. } => match index {
                0 => label.then_some((Affine::IDENTITY, pop.red)),
                _ if pop.scale != 1.0 => {
                    let top = if *label { LABEL_LINE } else { 0.0 };
                    let map = Affine::about([0.0, top * scale], pop.scale, 0.0, [0.0; 2]);
                    Some((map, pop.red))
                }
                _ => Some((Affine::IDENTITY, pop.red)),
            },
            More::ArgonJudgements { shown, label, .. } => (shown[index / 3]
                && (*label || !index.is_multiple_of(3)))
            .then_some((Affine::IDENTITY, 0.0)),
            More::Keys { count, .. } => (index / 2 < *count).then_some((Affine::IDENTITY, 0.0)),
            More::BlackBox {
                spin: true, time, ..
            } => {
                let turn = (time / 1000.0).fract() as f32 * std::f32::consts::TAU;
                let middle = [125.0 * scale; 2];
                Some((Affine::about(middle, 1.0, turn, [0.0; 2]), 0.0))
            }
            _ => still,
        }
    }

    /// Writes the shapes behind the texts with the box's top left at (0, 0).
    pub(super) fn push_shapes(
        &self,
        batch: &mut SpriteBatch,
        scale: f32,
        white: AtlasRegion,
        outline: Option<(f32, Color)>,
    ) {
        let mut strip = Strip {
            batch,
            white,
            scale,
        };
        let plate = |strip: &mut Strip<'_>, [x, y]: [f32; 2], size: [f32; 2], r: f32, colour| {
            let points = rounded(size, r).map(|[px, py]| [x + px, y + py]);
            strip.fill(&points, |_| colour);
        };
        match self {
            More::Wedge {
                size,
                colour,
                shear,
                pivot,
            } => {
                let slant = |y: f32| (pivot - y) * shear;
                strip.wedge(*size, 10.0, slant, *colour);
                if let Some((width, edge)) = outline {
                    let points = rounded(*size, 10.0).map(|[x, y]| [x + slant(y), y]);
                    strip.outline(&points, width, |_| edge);
                }
            }
            More::BlackBox { alpha, .. } => {
                let black = Color {
                    a: *alpha,
                    ..Color::BLACK
                };
                plate(&mut strip, [0.0; 2], [250.0; 2], 20.0, black);
            }
            More::Avatar { size, radius } => {
                plate(&mut strip, [0.0; 2], *size, *radius, hex(0x3d3950));
                if let Some((width, edge)) = outline {
                    strip.outline(&rounded(*size, *radius), width, |_| edge);
                }
            }
            More::Flag { size } => plate(&mut strip, [0.0; 2], *size, 3.0, hex(0x333333)),
            More::Mods { colours, .. } => {
                // The first is on top.
                for (i, (colour, long)) in colours.iter().enumerate().rev() {
                    let [x, y] = self.mod_place(i);
                    let [w, h] = MOD_HEXAGON.map(|v| v * MOD_SCALE);
                    let point = MOD_POINT * MOD_SCALE;
                    let side = MOD_ICON * MOD_SCALE;
                    let top = y + (side - h) / 2.0;
                    if *long {
                        let left = x + MOD_EXTENDED_X * MOD_SCALE;
                        let width = MOD_EXTENDED * MOD_SCALE;
                        strip.hexagon([left, top], [width, h], point, darker(*colour, 2.8));
                    }
                    strip.hexagon([x + (side - w) / 2.0, top], [w, h], point, *colour);
                }
            }
            More::ArgonHealth(bar) => bar.push(&mut strip),
            More::Board(board) => board.push(&mut strip),
            More::TrianglesHealth(bar) => bar.push(&mut strip),
            More::Keys {
                argon, count, keys, ..
            } => {
                for (i, key) in keys.iter().enumerate().take(*count) {
                    if *argon {
                        let [w, _] = ARGON_KEY;
                        let at = [i as f32 * (w + ARGON_KEY_GAP), ARGON_KEY_OFFSET * key.now];
                        let line = faded(Color::WHITE, 0.5 + 0.5 * key.now);
                        plate(&mut strip, at, [w, ARGON_KEY_LINE], 9.0, line);
                    } else {
                        let [w, h] = TRIANGLES_KEY;
                        let x = i as f32 * w + 6.0;
                        let look = Color::mix(hex(0x2b2b33), hex(0x88ddff), key.now);
                        let size = [w - 12.0, h - 40.0];
                        plate(&mut strip, [x, 20.0], size, 8.0, look);
                    }
                }
            }
            More::Argon { .. } | More::ArgonJudgements { .. } | More::Triangles(_) | More::Name => {
            }
        }
    }
}

fn mod_width(long: bool) -> f32 {
    let width = if long {
        MOD_EXTENDED_X + MOD_EXTENDED
    } else {
        MOD_ICON
    };
    width * MOD_SCALE
}

/// Draws polygons of the white image, in lazer's pixels.
struct Strip<'a> {
    batch: &'a mut SpriteBatch,
    white: AtlasRegion,
    scale: f32,
}

impl Strip<'_> {
    fn quad(&mut self, corners: [[f32; 2]; 4], colours: [Color; 4], blend: Blend) {
        let uv = self.white.uv;
        let middle = [(uv.u0 + uv.u1) / 2.0, (uv.v0 + uv.v1) / 2.0];
        let corners = corners.map(|p| p.map(|v| v * self.scale));
        self.batch
            .push_quad_colours(self.white.texture, blend, corners, [middle; 4], colours);
    }

    fn hexagon(&mut self, [x, y]: [f32; 2], [w, h]: [f32; 2], point: f32, colour: Color) {
        let (l, r, b, m) = (x + point, x + w - point, y + h, y + h / 2.0);
        let points = [[r, y], [x + w, m], [r, b], [l, b], [x, m], [l, y]];
        self.fill(&points, |_| colour);
    }

    /// Argon's wedge: a rounded box slanted by `slant`, from clear at the top to a quarter
    /// of `colour` at the bottom.
    fn wedge(&mut self, [w, h]: [f32; 2], r: f32, slant: impl Fn(f32) -> f32, colour: Color) {
        let points = rounded([w, h], r).map(|[x, y]| [x + slant(y), y]);
        self.fill(&points, |[_, y]| faded(colour, 0.25 * y / h));
    }

    /// Fills the convex shape with the corners `points`, told clockwise from the top right
    /// so that the n-th and the n-th last are at one height. Its edge is a pixel soft.
    fn fill(&mut self, points: &[[f32; 2]], colour: impl Fn([f32; 2]) -> Color) {
        let half = 0.5 / self.scale.max(1e-3);
        let count = points.len();
        let inner = |i: usize| moved(points, i, half);
        for i in 1..count / 2 {
            let corners = [count - i, i - 1, i, count - 1 - i];
            let colours = corners.map(|i| colour(points[i]));
            self.quad(corners.map(inner), colours, Blend::Alpha);
        }
        self.ring(points, [-half, half], |p| {
            (faded(colour(p), 0.0), colour(p))
        });
    }

    /// A line `width` wide along the inside of the shape's edge, soft on both sides.
    fn outline(&mut self, points: &[[f32; 2]], width: f32, colour: impl Fn([f32; 2]) -> Color) {
        let half = 0.5 / self.scale.max(1e-3);
        let (near, far) = (half.min(width / 2.0), (width - half).max(width / 2.0));
        self.ring(points, [-half, near], |p| {
            (faded(colour(p), 0.0), colour(p))
        });
        self.ring(points, [near, far], |p| (colour(p), colour(p)));
        let end = width + half;
        self.ring(points, [far, end], |p| (colour(p), faded(colour(p), 0.0)));
    }

    /// The band between `from` and `to` inside the shape's edge, in the colours of its two
    /// sides.
    fn ring(
        &mut self,
        points: &[[f32; 2]],
        [from, to]: [f32; 2],
        colours: impl Fn([f32; 2]) -> (Color, Color),
    ) {
        for i in 0..points.len() {
            let j = (i + 1) % points.len();
            let corners = [
                moved(points, i, from),
                moved(points, j, from),
                moved(points, j, to),
                moved(points, i, to),
            ];
            let ((a, d), (b, c)) = (colours(points[i]), colours(points[j]));
            self.quad(corners, [a, b, c, d], Blend::Alpha);
        }
    }
}

/// Pieces of a rounded corner.
const PIECES: usize = 6;
/// Corners of a [`rounded`] box.
const ROUNDED: usize = 4 * (PIECES + 1);
/// Quads of a [`Strip::fill`] of `points` corners.
const fn fill_quads(points: usize) -> usize {
    points / 2 - 1 + points
}

/// Outlines a box with its radius, in lazer's pixels.
pub(super) fn outline_box(
    batch: &mut SpriteBatch,
    white: AtlasRegion,
    scale: f32,
    (size, radius): ([f32; 2], f32),
    (width, edge): (f32, Color),
) {
    let mut strip = Strip {
        batch,
        white,
        scale,
    };
    strip.outline(&rounded(size, radius), width, |_| edge);
}

/// The most quads of an element of these: ten extended mods, or the plates of the keys.
pub(super) const MAX_SHAPES: usize = {
    let mods = MAX_MODS * 2 * fill_quads(6);
    let keys = KEYS * fill_quads(ROUNDED);
    if mods > keys { mods } else { keys }
};

/// The corners of a box with the radius `r`, as [`Strip::fill`] wants them.
fn rounded([w, h]: [f32; 2], r: f32) -> [[f32; 2]; ROUNDED] {
    let r = r.min(w / 2.0).min(h / 2.0).max(1e-3);
    let centres = [[w - r, r], [w - r, h - r], [r, h - r], [r, r]];
    std::array::from_fn(|i| {
        let (corner, k) = (i / (PIECES + 1), (i % (PIECES + 1)) as f32 / PIECES as f32);
        let angle = std::f32::consts::FRAC_PI_2 * (corner as f32 + k - 1.0);
        let (sin, cos) = angle.sin_cos();
        [centres[corner][0] + r * cos, centres[corner][1] + r * sin]
    })
}

/// Corner `i` of the clockwise shape `points` moved `by` into it, so that both its edges
/// move as far.
fn moved(points: &[[f32; 2]], i: usize, by: f32) -> [f32; 2] {
    let count = points.len();
    let p = points[i];
    // Which way is in from the edge with the next corner that is elsewhere.
    let inward = |step: usize, sign: f32| {
        (1..count)
            .map(|n| points[(i + n * step) % count])
            .map(|q| [q[0] - p[0], q[1] - p[1]])
            .find(|[x, y]| x.hypot(*y) > 1e-4)
            .map_or([0.0; 2], |[x, y]| {
                let k = sign / x.hypot(y);
                [-y * k, x * k]
            })
    };
    let (a, b) = (inward(1, 1.0), inward(count - 1, -1.0));
    let (x, y) = (a[0] + b[0], a[1] + b[1]);
    let k = 2.0 / (x * x + y * y).max(0.5) * by;
    [p[0] + x * k, p[1] + y * k]
}

/// Lazer's `DefaultHealthDisplay`: a thin bar along the top with a glow.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/DefaultHealthDisplay.cs
#[derive(Debug, Clone, Copy)]
pub(super) struct FlatBar {
    width: f32,
    fill: f32,
    hits: Option<u32>,
    glow: f32,
    hit_at: f64,
    last: Option<f64>,
}

impl Default for FlatBar {
    fn default() -> Self {
        FlatBar {
            width: 0.0,
            fill: 0.0,
            hits: None,
            glow: FlatBar::GLOW,
            hit_at: f64::NEG_INFINITY,
            last: None,
        }
    }
}

impl FlatBar {
    const PADDING: f32 = 20.0;
    const BAR: f32 = 5.0;
    const HEIGHT: f32 = FlatBar::BAR + 2.0 * FlatBar::PADDING;
    const GLOW: f32 = 0.6;
    const RADIUS: f32 = 8.0;

    fn update(&mut self, health: f64, hits: u32, time: f64, screen: f32) {
        self.width = screen;
        let elapsed = self
            .last
            .map_or(0.0, |last| (time - last).clamp(0.0, 200.0));
        self.last = Some(time);
        self.fill = value_at(
            elapsed,
            self.fill,
            health.clamp(0.0, 1.0) as f32,
            0.0,
            200.0,
            Easing::OutQuint,
        );
        if self.hits.is_some_and(|old| hits > old) {
            self.glow = (self.glow_at(time) + (1.0 - FlatBar::GLOW) / 8.0).min(1.0);
            self.hit_at = time;
        }
        self.hits = Some(hits);
    }

    fn glow_at(&self, time: f64) -> f32 {
        let start = self.hit_at + 150.0;
        if time <= start {
            return self.glow;
        }
        let end = start + 500.0;
        if time >= end {
            return FlatBar::GLOW;
        }
        value_at(time, self.glow, FlatBar::GLOW, start, end, Easing::OutQuint)
    }

    fn push(&self, strip: &mut Strip<'_>) {
        let (top, bottom) = (FlatBar::PADDING, FlatBar::PADDING + FlatBar::BAR);
        let bar = |x: f32| [[0.0, top], [x, top], [x, bottom], [0.0, bottom]];
        strip.quad(bar(self.width), [Color::BLACK; 4], Blend::Alpha);
        let x = self.width * self.fill;
        if x <= 0.0 {
            return;
        }
        let glow = faded(hex(0x2299bb), self.glow_at(self.last.unwrap_or(0.0)));
        let clear = faded(glow, 0.0);
        let r = FlatBar::RADIUS;
        let up = [[0.0, top - r], [x, top - r], [x, top], [0.0, top]];
        strip.quad(up, [clear, clear, glow, glow], Blend::Additive);
        let down = [
            [0.0, bottom],
            [x, bottom],
            [x, bottom + r],
            [0.0, bottom + r],
        ];
        strip.quad(down, [glow, glow, clear, clear], Blend::Additive);
        let end = [[x, top], [x + r, top], [x + r, bottom], [x, bottom]];
        strip.quad(end, [glow, clear, clear, glow], Blend::Additive);
        strip.quad(bar(x), [BLUE_LIGHTER; 4], Blend::Alpha);
    }
}

/// Lazer's `ArgonHealthDisplay`: a tube with a bend near its end.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/ArgonHealthDisplay.cs
#[derive(Debug, Clone)]
pub(super) struct ArgonBar {
    width: f32,
    relative: bool,
    bar_height: f32,
    size: [f32; 2],
    /// The middle of the tube, and how far along each point is.
    path: [[f32; 2]; PATH],
    along: [f32; PATH],
    health: f64,
    glow: f64,
    last: Option<f64>,
    /// Misses seen, and when the last that took health was.
    misses: Option<u32>,
    before: f64,
    missed_at: Option<f64>,
    /// The last miss shown and when its red began to leave.
    calmed: Option<(f64, f64)>,
    hits: Option<u32>,
    flash_at: f64,
    /// The bar's colour and its glow's.
    core: Color,
    halo: Color,
}

/// Points of the tube: its ends and its two arcs.
const PATH: usize = 2 * ARC + 2;
const ARC: usize = 6;
const TUBE: f32 = 10.0;
/// Quads of a round end.
const CAP: usize = 6;
/// The most quads an Argon health bar takes: the background's 3 rings, the bar's 4 and the
/// glow's 4, on both sides of each piece and around both ends.
pub(crate) const MAX_ARGON_BAR: usize = (3 + 4 + 4) * (2 * (PATH + 1) + 2 * CAP);

const GLOW: Color = Color {
    a: 0.5,
    ..hex(0x7ed7fd)
};

/// `Interpolation.DampContinuously`.
fn damp(from: f64, to: f64, half_time: f64, elapsed: f64) -> f64 {
    to + (from - to) * 0.5f64.powf(elapsed / half_time)
}

impl ArgonBar {
    fn new(e: &LayoutElement) -> ArgonBar {
        let relative = flag(e, "use_relative_size", true);
        ArgonBar {
            width: number(e, super::LAZER_WIDTH, 0.98).max(0.0),
            relative,
            bar_height: number(e, "bar_height", 20.0).clamp(0.0, 64.0),
            size: [0.0; 2],
            path: [[0.0; 2]; PATH],
            along: [0.0; PATH],
            health: 0.0,
            glow: 0.0,
            last: None,
            misses: None,
            before: 1.0,
            missed_at: None,
            calmed: None,
            hits: None,
            flash_at: f64::NEG_INFINITY,
            core: super::tint(e).unwrap_or(Color::WHITE),
            halo: match e.properties.contains_key(super::UNIT_TINT_PROPERTY) {
                true => faded(super::colour(e, super::UNIT_TINT_PROPERTY), 0.5),
                false => GLOW,
            },
        }
    }

    fn restart(&mut self) {
        self.health = 0.0;
        self.glow = 0.0;
        self.last = None;
        self.misses = None;
        self.missed_at = None;
        self.calmed = None;
        self.hits = None;
    }

    fn update(&mut self, health: f64, values: &HudValues, time: f64, width: f32) {
        let size = [width.max(2.0 * TUBE), self.bar_height + 2.0 * TUBE];
        if size != self.size {
            self.size = size;
            self.shape();
        }
        let elapsed = self.last.map_or(0.0, |last| (time - last).max(0.0));
        self.last = Some(time);
        let misses = values.counts[3];
        if self.misses.is_some_and(|old| misses > old) && health < self.before {
            self.missed_at = Some(time);
        }
        self.misses = Some(misses);
        self.before = health;
        self.health = damp(self.health, health, 50.0, elapsed);
        // The health lost shows red for a while before it goes.
        if let Some(at) = self.missed_at
            && (time - at >= 500.0 || health >= self.glow)
        {
            self.calmed = Some((at, time));
            self.missed_at = None;
        }
        if self.missed_at.is_none() {
            self.glow = damp(self.glow, health, 50.0, elapsed);
        }
        if self.hits.is_some_and(|old| values.hits > old) && self.missed_at.is_none() {
            self.flash_at = time;
        }
        self.hits = Some(values.hits);
    }

    // Ported from osu-resources 2026.1001.0: osu.Game.Resources/Shaders/sh_ArgonBarPathUtils.h (getBarTexturePosition)
    fn shape(&mut self) {
        let [w, h] = self.size;
        let p1 = [TUBE.min(w / 2.0), TUBE.min(h / 2.0)];
        let p4 = [(w - TUBE).max(w / 2.0), (h - TUBE).max(h / 2.0)];
        let mut top = (w - TUBE - 70.0).max(p1[0]) - p1[0];
        let mut bottom = p4[0] - (w - TUBE - 40.0).max(p1[0]);
        if top < bottom {
            (top, bottom) = ((top + bottom) / 2.0, (top + bottom) / 2.0);
        }
        let p2 = [p1[0] + top, p1[1]];
        let p3 = [p4[0] - bottom, p4[1]];
        let slash = (p3[0] - p2[0]).hypot(p3[1] - p2[1]);
        let round = top.min(slash / 2.0).min(10.0);
        let k = if slash > 0.0 { round / slash } else { 0.0 };
        let along = |k: f32| [0, 1].map(|i| p2[i] + (p3[i] - p2[i]) * k);
        // The arcs touch both lines at the same distance from their corner: a curve of
        // three points is as near to them as a pixel shows.
        let bend = |from: [f32; 2], corner: [f32; 2], to: [f32; 2], t: f32| {
            [0, 1].map(|i| {
                let u = 1.0 - t;
                u * u * from[i] + 2.0 * u * t * corner[i] + t * t * to[i]
            })
        };
        self.path[0] = p1;
        self.path[PATH - 1] = p4;
        for i in 0..ARC {
            let t = i as f32 / (ARC - 1) as f32;
            self.path[1 + i] = bend([p2[0] - round, p2[1]], p2, along(k), t);
            self.path[1 + ARC + i] = bend(along(1.0 - k), p3, [p3[0] + round, p3[1]], t);
        }
        let mut length = 0.0;
        for i in 0..PATH {
            if i > 0 {
                let [a, b] = [self.path[i - 1], self.path[i]];
                length += (b[0] - a[0]).hypot(b[1] - a[1]);
            }
            self.along[i] = length;
        }
        for along in &mut self.along {
            *along /= length.max(1e-3);
        }
    }

    fn at(&self, progress: f32) -> [f32; 2] {
        let next = self
            .along
            .iter()
            .position(|&a| a >= progress)
            .unwrap_or(PATH - 1)
            .max(1);
        let (a, b) = (self.along[next - 1], self.along[next]);
        let k = if b > a { (progress - a) / (b - a) } else { 0.0 };
        let (from, to) = (self.path[next - 1], self.path[next]);
        [0, 1].map(|i| from[i] + (to[i] - from[i]) * k.clamp(0.0, 1.0))
    }

    /// Draws the tube between `range` of the way with `rings`: distances from its middle and
    /// the colours there.
    fn tube(&self, strip: &mut Strip<'_>, range: [f32; 2], rings: &[(f32, Color)], blend: Blend) {
        let mut points = [[0.0f32; 2]; PATH + 2];
        let mut count = 0;
        let mut add = |p: [f32; 2]| {
            let apart = |q: [f32; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) > 0.05;
            if count == 0 || apart(points[count - 1]) {
                points[count] = p;
                count += 1;
            }
        };
        add(self.at(range[0]));
        for (p, along) in self.path.iter().zip(self.along) {
            if along > range[0] && along < range[1] {
                add(*p);
            }
        }
        add(self.at(range[1]));
        let points = &points[..count];
        let side = |a: [f32; 2], b: [f32; 2]| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let length = dx.hypot(dy).max(1e-3);
            [dy / length, -dx / length]
        };
        // The way across at each point: halfway between its pieces'.
        let across = |i: usize| {
            if count < 2 {
                return [0.0, -1.0];
            }
            let a = side(points[i.max(1) - 1], points[i.max(1)]);
            let j = (i + 1).min(count - 1);
            let b = side(points[j - 1], points[j]);
            let (x, y) = (a[0] + b[0], a[1] + b[1]);
            let length = x.hypot(y).max(1e-3);
            // Longer at a bend, so that the tube stays as wide.
            let k = 2.0 / (length * length).max(1.0);
            [x * k, y * k]
        };
        let go = |p: [f32; 2], n: [f32; 2], d: f32| [p[0] + n[0] * d, p[1] + n[1] * d];
        for pair in rings.windows(2) {
            let ((inner, near), (outer, far)) = (pair[0], pair[1]);
            let colours = [near, near, far, far];
            for i in 1..count {
                let (p, q) = (points[i - 1], points[i]);
                let (m, n) = (across(i - 1), across(i));
                for s in [1.0, -1.0] {
                    let corners = [
                        go(p, m, s * inner),
                        go(q, n, s * inner),
                        go(q, n, s * outer),
                        go(p, m, s * outer),
                    ];
                    strip.quad(corners, colours, blend);
                }
            }
            for (i, turn) in [(0, -1.0f32), (count - 1, 1.0)] {
                let [nx, ny] = across(i);
                let around = |k: usize| {
                    let angle = turn * k as f32 / CAP as f32 * std::f32::consts::PI;
                    let (sin, cos) = angle.sin_cos();
                    [nx * cos - ny * sin, nx * sin + ny * cos]
                };
                for k in 0..CAP {
                    let (m, n) = (around(k), around(k + 1));
                    let p = points[i];
                    let corners = [
                        go(p, m, inner),
                        go(p, n, inner),
                        go(p, n, outer),
                        go(p, m, outer),
                    ];
                    strip.quad(corners, colours, blend);
                }
            }
        }
    }

    fn push(&self, strip: &mut Strip<'_>) {
        let time = self.last.unwrap_or(0.0);
        let shade = |r: f32| {
            let k = r / TUBE / 1.5;
            Color::mix(faded(Color::BLACK, 0.2), faded(Color::WHITE, 0.8), k)
        };
        let clear = |colour| faded(colour, 0.0);
        let white = Color::WHITE;
        let background = [
            (0.0, shade(0.0)),
            (TUBE - 2.0, shade(TUBE - 2.0)),
            (TUBE - 1.0, white),
            (TUBE, clear(white)),
        ];
        self.tube(strip, [0.0, 1.0], &background, Blend::Alpha);
        // The glow fades as the eighth power of the way out.
        let fading = |colour: Color, from: f32, to: f32, r: f32| {
            faded(colour, (1.0 - (r - from) / (to - from)).max(0.0).powi(8))
        };
        let health = self.health.clamp(0.0, 1.0) as f32;
        if health > 0.0 {
            let glow = |r| fading(self.halo, 4.0, TUBE, r);
            let bar = [
                (0.0, self.core),
                (3.0, self.core),
                (4.0, self.halo),
                (5.5, glow(5.5)),
                (8.0, clear(self.halo)),
            ];
            self.tube(strip, [0.0, health], &bar, Blend::Additive);
        }
        let end = (self.glow.clamp(0.0, 1.0) as f32).max(health);
        if end > 0.0 {
            let out_quint = |k: f64| 1.0 - (1.0 - k.clamp(0.0, 1.0) as f32).powi(5);
            // To a light red in 100 ms, then to a deep one in 800.
            let red = |since: f64| {
                let light = Color::mix(white, hex(0xff9393), out_quint(since / 100.0));
                let core = Color::mix(light, hex(0xff5d5d), out_quint((since - 100.0) / 800.0));
                (core, hex(0xfd0000))
            };
            let calm = {
                let k = out_quint((time - self.flash_at - 30.0) / 300.0);
                (self.core, Color::mix(self.core, self.halo, k))
            };
            let (core, glow) = match (self.missed_at, self.calmed) {
                (Some(at), _) => red(time - at),
                // Back in 300 ms, slowly at first.
                (None, Some((at, from))) if time - from < 300.0 => {
                    let (core, glow) = red(from - at);
                    let k = ((time - from) / 300.0).clamp(0.0, 1.0) as f32;
                    (
                        Color::mix(core, calm.0, k * k),
                        Color::mix(glow, calm.1, k * k),
                    )
                }
                _ => calm,
            };
            let out = |r| fading(glow, 4.0, 40.0, r);
            let rings = [
                (0.0, core),
                (3.0, core),
                (4.0, glow),
                (10.0, out(10.0)),
                (22.0, clear(glow)),
            ];
            self.tube(strip, [health, end], &rings, Blend::Additive);
        }
    }
}

#[cfg(test)]
mod tests;
