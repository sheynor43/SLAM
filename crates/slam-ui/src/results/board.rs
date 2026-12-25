//! The results screen B (ADR-0248, `results-b.png`): what it shows besides
//! [`super::ResultsData`], where its panels go, how its entrance runs and the numbers its
//! charts are drawn from. The draw side is [`super::board_view`]; the miss browser's model
//! is [`super::misses`].
//!
//! The application builds a [`ResultsDetail`] off the update thread from a local score's
//! analysis (ADR-0247) and hands it over whole; until then the panels that need it show
//! their empty state.

use std::sync::Arc;

use slam_render::Color;

use super::Rank;
use super::misses::MissEntry;
use super::rank_drop::RankDrop;
use crate::anim::{ease_out_cubic, progress};
use crate::choreography::spring;
use crate::menu::Rect;
use crate::theme::Theme;

/// Judgement colours of the screen (ADR-0248): 300, 100, 50 and miss.
pub const GREAT: Color = Color::rgb(0x6c as f32 / 255.0, 0xc4 as f32 / 255.0, 1.0);
pub const OK: Color = Color::rgb(
    0x5f as f32 / 255.0,
    0xdc as f32 / 255.0,
    0x9a as f32 / 255.0,
);
pub const MEH: Color = Color::rgb(1.0, 0xc6 as f32 / 255.0, 0x5c as f32 / 255.0);
pub const MISS: Color = Color::rgb(1.0, 0x6b as f32 / 255.0, 0x81 as f32 / 255.0);
/// Slider breaks on the health graph.
pub const SLIDER_BREAK: Color = MEH;

/// Rank colours (ADR-0248): D, C, B, A, S.
const RANK_D: Color = MISS;
const RANK_C: Color = Color::rgb(0xc8 as f32 / 255.0, 0x6c as f32 / 255.0, 1.0);
const RANK_B: Color = GREAT;
const RANK_A: Color = Color::rgb(
    0x8b as f32 / 255.0,
    0xe0 as f32 / 255.0,
    0x7a as f32 / 255.0,
);
const RANK_S: Color = Color::rgb(1.0, 0xd3 as f32 / 255.0, 0x6b as f32 / 255.0);

/// Lazer's accuracy thresholds of C, B, A and S: the ticks on the ring.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Scoring/ScoreProcessor.cs (RankFromScore)
pub const RANK_TICKS: [f64; 4] = [0.70, 0.80, 0.90, 0.95];

/// How far either side of a threshold the ring's colour takes to pass to the next rank's.
const BLEND: f64 = 0.02;

/// The colour of `rank`'s letter.
pub fn rank_colour(rank: Rank, theme: &Theme) -> Color {
    match rank {
        Rank::F | Rank::D => RANK_D,
        Rank::C => RANK_C,
        Rank::B => RANK_B,
        Rank::A => RANK_A,
        Rank::S | Rank::X => RANK_S,
        Rank::SH | Rank::XH => theme.rank_silver,
    }
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

/// The ring's colour while it shows `accuracy` (0..=1) on its way to `rank`: the colours
/// of the ranks the fill passes, flowing into each other about the thresholds, ending in
/// the rank's own (in the stable profile the rank is not the accuracy's, ADR-0248).
pub fn ring_colour(accuracy: f64, filled: f32, rank: Rank, theme: &Theme) -> Color {
    let steps = [RANK_D, RANK_C, RANK_B, RANK_A, RANK_S];
    let mut colour = steps[0];
    for (tick, next) in RANK_TICKS.iter().zip(&steps[1..]) {
        let t = ((accuracy - (tick - BLEND)) / (2.0 * BLEND)) as f32;
        colour = mix(colour, *next, t);
    }
    // The last stretch of the fill settles on the rank's colour.
    let settle = ((filled - 0.85) / 0.15).clamp(0.0, 1.0);
    mix(colour, rank_colour(rank, theme), settle)
}

/// A judgement count with its share of the objects.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct JudgementShare {
    pub count: u32,
    /// 0..=1.
    pub share: f32,
}

/// The four judgements of the donut and their shares of their sum.
pub fn judgement_shares(counts: [u32; 4]) -> [JudgementShare; 4] {
    let total: u32 = counts.iter().sum();
    counts.map(|count| JudgementShare {
        count,
        share: if total > 0 {
            count as f32 / total as f32
        } else {
            0.0
        },
    })
}

/// What a play's beatmap and player are, for the header.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResultsHeader {
    pub title: String,
    pub artist: String,
    pub version: String,
    /// Empty when not known.
    pub mapper: String,
    pub player: String,
    /// The date as the song select shows it.
    pub date: String,
    /// The star rating with the mods.
    pub stars: Option<f32>,
    /// The mods' columns (colours) in the mod select, per mod of
    /// [`super::ResultsData::mods`]; `u8::MAX` for none.
    pub mod_kinds: [u8; super::MAX_MODS],
}

/// The pp of a play (ADR-0247).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Performance {
    pub total: f64,
    pub aim: f64,
    pub speed: f64,
    pub accuracy: f64,
    /// With the misses as 300s (ADR-0247).
    pub full_combo: f64,
}

/// One saved score of the beatmap in the local scores' card.
#[derive(Clone, Debug, PartialEq)]
pub struct LocalScore {
    pub rank: Rank,
    pub score: i64,
    /// 0..=1.
    pub accuracy: f64,
    /// The mods' acronyms, space separated.
    pub mods: String,
    /// This screen's play.
    pub current: bool,
}

/// The time span the hit error drifted most, for the card's corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drift {
    pub from_ms: f64,
    pub to_ms: f64,
    /// Later than the play's average, else earlier.
    pub late: bool,
}

/// What the screen shows beyond the counts, built off the update thread from a local
/// score's analysis (ADR-0247, ADR-0248).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResultsDetail {
    /// The record has no analysis (saved before ADR-0247): the charts say so.
    pub missing: bool,
    /// Great, ok and meh half-windows in gameplay ms.
    pub hit_windows: [f64; 3],
    /// Judgement time and hit offset of each timed hit (gameplay ms).
    pub timings: Vec<[f64; 2]>,
    /// The playable span, gameplay ms.
    pub playable: [f64; 2],
    pub average_error: Option<f64>,
    pub unstable_rate: Option<f64>,
    /// Health over the playable span, 0..=1, evenly spaced.
    pub health: Vec<f32>,
    /// Percent of the playable span of each miss and slider break.
    pub miss_progress: Vec<u8>,
    pub slider_break_progress: Vec<u8>,
    pub combo_breaks: u32,
    pub slider_breaks: u32,
    pub slider_ends_missed: u32,
    /// Presses of the first and second key (keyboard and mouse together).
    pub keys: [u32; 2],
    /// Average distance of the hits from their circles, radii.
    pub aim_error: Option<f32>,
    /// Average spin speed of the spinners, rotations per minute.
    pub spinner_rpm: Option<f32>,
    pub performance: Option<Performance>,
    /// The detailed misses (ADR-0247), in time order.
    pub misses: Vec<MissEntry>,
    /// All the play's misses, the detailed ones and those past their cap.
    pub miss_count: u32,
    /// The beatmap's local scores, best first, with this play among them once saved.
    pub local: Vec<LocalScore>,
    /// The best other score and this one's difference to it.
    pub personal_best: Option<(i64, Rank)>,
    /// The replay can be shown in the file manager.
    pub replay_saved: bool,
}

impl ResultsDetail {
    /// The share of hits earlier and later than 0, in percent.
    pub fn early_late(&self) -> Option<(u32, u32)> {
        if self.timings.is_empty() {
            return None;
        }
        let early = self.timings.iter().filter(|t| t[1] < 0.0).count();
        let early = (early as f64 * 100.0 / self.timings.len() as f64).round() as u32;
        Some((early, 100 - early))
    }

    /// The lowest health and where.
    pub fn lowest_health(&self) -> Option<f32> {
        self.health.iter().copied().reduce(f32::min)
    }

    /// This play's place among the local scores and how many there are.
    pub fn local_place(&self) -> Option<(usize, usize)> {
        let at = self.local.iter().position(|s| s.current)?;
        Some((at + 1, self.local.len()))
    }
}

/// Bars of the timing distribution.
pub const HISTOGRAM_BINS: usize = 21;

/// The timing distribution: hits per bar across ±`range` ms (the 100's window), the ones
/// past either edge in the edge bars.
pub fn histogram(timings: &[[f64; 2]], range: f64) -> [u32; HISTOGRAM_BINS] {
    let mut bins = [0; HISTOGRAM_BINS];
    if range <= 0.0 {
        return bins;
    }
    for t in timings {
        let at = ((t[1] + range) / (2.0 * range) * HISTOGRAM_BINS as f64).floor();
        let at = at.clamp(0.0, (HISTOGRAM_BINS - 1) as f64) as usize;
        bins[at] += 1;
    }
    bins
}

/// The span of at least 15 s where the hit error strays furthest from the play's average,
/// when that is more than 4 ms: windows of 20 s stepping 10 s with at least 8 hits.
pub fn drift(timings: &[[f64; 2]], playable: [f64; 2]) -> Option<Drift> {
    const WINDOW: f64 = 20_000.0;
    const STEP: f64 = 10_000.0;
    const MIN_HITS: usize = 8;
    const THRESHOLD: f64 = 4.0;
    if timings.len() < MIN_HITS {
        return None;
    }
    let overall = timings.iter().map(|t| t[1]).sum::<f64>() / timings.len() as f64;
    let mut best: Option<(f64, Drift)> = None;
    let mut from = playable[0];
    while from < playable[1] {
        let to = (from + WINDOW).min(playable[1]);
        let (sum, n) = timings
            .iter()
            .filter(|t| t[0] >= from && t[0] < to)
            .fold((0.0, 0usize), |(s, n), t| (s + t[1], n + 1));
        if n >= MIN_HITS && to - from >= WINDOW * 0.75 {
            let away = sum / n as f64 - overall;
            if away.abs() > THRESHOLD && best.is_none_or(|(b, _)| away.abs() > b) {
                best = Some((
                    away.abs(),
                    Drift {
                        from_ms: from,
                        to_ms: to,
                        late: away > 0.0,
                    },
                ));
            }
        }
        from += STEP;
    }
    best.map(|(_, d)| d)
}

/// Writes gameplay `ms` as `m:ss` (or `m:ss.mmm` with `millis`).
pub fn write_clock(out: &mut impl std::fmt::Write, ms: f64, millis: bool) -> std::fmt::Result {
    let ms = ms.max(0.0).round() as u64;
    let (minutes, seconds, rest) = (ms / 60_000, ms / 1000 % 60, ms % 1000);
    if millis {
        write!(out, "{minutes}:{seconds:02}.{rest:03}")
    } else {
        write!(out, "{minutes}:{seconds:02}")
    }
}

/// The bottom bar's sizes, the song select footer's in 1080p pixels (ADR-0175, ADR-0249):
/// height, button height, margin, gap, and the widths of Back, Retry, Watch replay and
/// Export (room for the Russian labels at the footer's text size).
pub const FOOTER_HEIGHT: f32 = 64.0;
pub const FOOTER_BUTTON: f32 = 42.0;
pub const FOOTER_PAD: f32 = 22.0;
pub const FOOTER_GAP: f32 = 10.0;
pub const FOOTER_WIDTHS: [f32; BarButton::COUNT] = [86.0, 130.0, 170.0, 130.0];
/// The footer's corner radius, 1080p pixels.
pub const FOOTER_RADIUS: f32 = 10.0;

/// How much quicker the cards rise on a saved score opened from the list (ADR-0249).
const VIEWED_PACE: f32 = 0.6;

/// Where the entrance is (ADR-0248): every part 0..=1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entrance {
    /// The right cards' rises, in [`Card::ALL`] order.
    pub cards: [f32; Card::COUNT],
    /// The ring's fill and the numbers' count.
    pub fill: f32,
    /// The rank letter's fall and its landing (ADR-0297).
    pub rank: RankDrop,
}

impl Entrance {
    /// Everything in place.
    pub const DONE: Entrance = Entrance {
        cards: [1.0; Card::COUNT],
        fill: 1.0,
        rank: RankDrop::DONE,
    };

    /// The entrance `now_ns`, the screen having come in at `since_ns`. `skipped` (any
    /// press) puts everything in place; `viewed` (a saved score opened from the list) puts
    /// the rank, the ring and the numbers in place and leaves the cards their rise.
    pub fn at(since_ns: u64, now_ns: u64, skipped: bool, viewed: bool, theme: &Theme) -> Entrance {
        let done = Entrance {
            rank: RankDrop::DONE.spinning(now_ns),
            ..Entrance::DONE
        };
        if skipped {
            return done;
        }
        let ns = |ms: f32| Theme::ns(ms);
        let after = |delay: f32| since_ns.saturating_add(ns(delay));
        let mut cards = [0.0; Card::COUNT];
        // A saved score opened from the list has only its cards to bring in: they come
        // quicker, so the screen is there as soon as it opened.
        let pace = if viewed { VIEWED_PACE } else { 1.0 };
        for (i, card) in cards.iter_mut().enumerate() {
            let delay = theme.results_card_delay_ms + theme.results_card_stagger_ms * i as f32;
            *card = progress(
                after(delay * pace),
                now_ns,
                ns(theme.results_card_ms * pace),
            );
        }
        if viewed {
            return Entrance { cards, ..done };
        }
        let fill = progress(
            after(theme.results_fill_delay_ms),
            now_ns,
            ns(theme.results_fill_ms),
        );
        let filled = theme.results_fill_delay_ms + theme.results_fill_ms;
        let fall = progress(after(filled), now_ns, ns(theme.results_rank_ms));
        let landing = progress(
            after(filled + theme.results_rank_ms),
            now_ns,
            ns(theme.results_landing_ms),
        );
        Entrance {
            cards,
            fill: ease_out_cubic(fill),
            rank: RankDrop {
                fall,
                after: landing,
                ..RankDrop::DONE
            }
            .spinning(now_ns),
        }
    }

    /// Whether everything is in place.
    pub fn done(&self) -> bool {
        self.fill >= 1.0 && self.rank.after >= 1.0 && self.cards.iter().all(|c| *c >= 1.0)
    }

    /// How far below its place a card is, of its height, and its opacity.
    pub fn card(&self, card: Card) -> (f32, f32) {
        let t = self.cards[card as usize];
        (1.0 - spring(t), (t * 2.5).min(1.0))
    }
}

/// The cards of the middle and right columns, in the order they rise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Card {
    Judgements = 0,
    Health = 1,
    Timing = 2,
    Misses = 3,
    HitError = 4,
    Local = 5,
}

impl Card {
    pub const COUNT: usize = 6;
    pub const ALL: [Card; Card::COUNT] = [
        Card::Judgements,
        Card::Health,
        Card::Timing,
        Card::Misses,
        Card::HitError,
        Card::Local,
    ];
}

/// The buttons of the bottom bar, left to right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarButton {
    Back = 0,
    Retry = 1,
    Replay = 2,
    Export = 3,
}

impl BarButton {
    pub const COUNT: usize = 4;
    pub const ALL: [BarButton; BarButton::COUNT] = [
        BarButton::Back,
        BarButton::Retry,
        BarButton::Replay,
        BarButton::Export,
    ];
}

/// Rows of misses on the card.
/// How much larger than the mockup's pixels the screen's texts are (ADR-0249): the
/// mockup's 15 px body text is the settings panel's body size, so the screen reads at the
/// size of the rest of the interface. Display figures (24 px and up) keep their size.
pub const TEXT_SCALE: f32 = 18.75 / 15.0;

/// The size of a text of `px` mockup pixels: [`TEXT_SCALE`] larger below 24 px.
pub fn text(px: f32) -> f32 {
    if px < 24.0 { px * TEXT_SCALE } else { px }
}

pub const MISS_ROWS: usize = 5;
/// Rows of the local scores' card.
pub const LOCAL_ROWS: usize = 3;

/// Where the screen's panels go, in pixels (ADR-0248): the mockup's 1920×1080 at
/// [`mockup_scale`]; the columns share the width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoardLayout {
    pub scale: f32,
    pub left: Rect,
    pub cards: [Rect; Card::COUNT],
    pub bar: Rect,
    pub buttons: [Rect; BarButton::COUNT],
    /// The misses' rows on their card and the button under them.
    pub miss_rows: [Rect; MISS_ROWS],
    pub browse: Rect,
}

/// Pixels per pixel of the 1920×1080 mockups in a `width`×`height` window at the interface
/// scale: the mockup fits both ways, so a narrower window (5:4, 4:3) gets a smaller screen
/// rather than columns too narrow for their texts.
pub fn mockup_scale(width: f32, height: f32, theme: &Theme) -> f32 {
    (height / 1080.0).min(width / 1920.0) * theme.ui_scale
}

/// The band the top bar takes over screen B when it stays there, in pixels (ADR-0249).
pub fn toolbar_band(height: f32, theme: &Theme) -> f32 {
    if theme.results_toolbar {
        theme.toolbar_extent() * theme.scale(height)
    } else {
        0.0
    }
}

impl BoardLayout {
    /// The free part of the bottom bar, right of its buttons: the key hints go there.
    pub fn bar_room(&self) -> Rect {
        let end = self
            .buttons
            .iter()
            .map(|r| r.x + r.width)
            .fold(0.0, f32::max);
        let gap = 24.0 * self.scale;
        Rect {
            x: end + gap,
            y: self.bar.y,
            width: (self.bar.x + self.bar.width - end - 2.0 * gap).max(0.0),
            height: self.bar.height,
        }
    }

    pub fn new(width: f32, height: f32, theme: &Theme) -> BoardLayout {
        let s = mockup_scale(width, height, theme);
        let margin = 40.0 * s;
        let gap = 18.0 * s;
        // The bar along the bottom is the song select's footer (ADR-0249): its height, the
        // buttons' height, margins and gaps, in the same 1080p pixels.
        let bar_h = FOOTER_HEIGHT * s;
        // A window taller than the mockup's shape keeps the cards in the middle; the top bar,
        // when it stays over the screen, keeps its band (ADR-0249).
        let top = margin + ((height - 1080.0 * s) / 2.0).max(0.0) + toolbar_band(height, theme);
        let left_w = (600.0 * s).min(width * 0.36);
        let side_w = ((width - 2.0 * margin - left_w - 2.0 * gap) / 2.0).max(0.0);
        let x1 = margin + left_w + gap;
        let x2 = x1 + side_w + gap;
        let left = Rect {
            x: margin,
            y: top,
            width: left_w,
            height: 702.0 * s,
        };
        // Heights of the mockup's cards.
        let column = |x: f32, heights: [f32; 3]| {
            let mut y = top;
            heights.map(|h| {
                let r = Rect {
                    x,
                    y,
                    width: side_w,
                    height: h * s,
                };
                y += h * s + gap;
                r
            })
        };
        let [judgements, timing, hit_error] = column(x1, [266.0, 273.0, 230.0]);
        let [health, misses, local] = column(x2, [222.0, 277.0, 174.0]);
        let mut cards = [Rect::default(); Card::COUNT];
        cards[Card::Judgements as usize] = judgements;
        cards[Card::Timing as usize] = timing;
        cards[Card::HitError as usize] = hit_error;
        cards[Card::Health as usize] = health;
        cards[Card::Misses as usize] = misses;
        cards[Card::Local as usize] = local;
        let bar = Rect {
            x: 0.0,
            y: height - bar_h,
            width,
            height: bar_h,
        };
        let button_h = FOOTER_BUTTON * s;
        let mut x = FOOTER_PAD * s;
        let buttons = FOOTER_WIDTHS.map(|w| {
            let r = Rect {
                x,
                y: bar.y + (bar_h - button_h) / 2.0,
                width: w * s,
                height: button_h,
            };
            x += (w + FOOTER_GAP) * s;
            r
        });
        let pad_x = 22.0 * s;
        let miss_rows = std::array::from_fn(|i| Rect {
            x: misses.x + pad_x - 8.0 * s,
            y: misses.y + 42.0 * s + i as f32 * 34.0 * s,
            width: misses.width - 2.0 * pad_x + 16.0 * s,
            height: 34.0 * s,
        });
        let browse = Rect {
            x: misses.x + pad_x,
            y: misses.y + misses.height - 18.0 * s - 44.0 * s,
            width: misses.width - 2.0 * pad_x,
            height: 44.0 * s,
        };
        BoardLayout {
            scale: s,
            left,
            cards,
            bar,
            buttons,
            miss_rows,
            browse,
        }
    }

    pub fn card(&self, card: Card) -> Rect {
        self.cards[card as usize]
    }

    pub fn button_at(&self, x: f32, y: f32) -> Option<BarButton> {
        BarButton::ALL
            .into_iter()
            .find(|b| self.buttons[*b as usize].contains(x, y))
    }

    /// The miss row under the pointer, if it shows a miss of `count`.
    pub fn miss_row_at(&self, x: f32, y: f32, count: usize) -> Option<usize> {
        self.miss_rows
            .iter()
            .take(count)
            .position(|r| r.contains(x, y))
    }
}

/// The detail a screen shows: none yet, or built.
pub type SharedDetail = Option<Arc<ResultsDetail>>;
