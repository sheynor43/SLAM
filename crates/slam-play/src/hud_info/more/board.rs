//! Lazer's `DrawableGameplayLeaderboard`: the beatmap's best scores with the play's own
//! rising among them.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/DrawableGameplayLeaderboard.cs
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/DrawableGameplayLeaderboardScore.cs
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Leaderboards/SoloGameplayLeaderboardProvider.cs

use slam_render::Color;
use slam_text::{FontRegistry, LayoutContext};
use slam_ui::hud_layout::LayoutElement;

use super::super::{BeatmapTexts, Face, InfoFrame, Run, flag, hex, stored_size};
use super::{Strip, damp, faded, grouped};
use crate::circles::{Easing, value_at};
use crate::hud::{format_accuracy, format_combo, number_text};
use crate::session::HudValues;

/// A saved score of the beatmap.
#[derive(Debug, Clone, PartialEq)]
pub struct BoardScore {
    pub player: String,
    pub score: i64,
    /// 0..=1.
    pub accuracy: f64,
    pub max_combo: u32,
}

/// The most saved scores shown beside the play's own.
pub const MAX_BOARD_SCORES: usize = 15;

const PANEL: f32 = 38.0;
const GAP: f32 = 2.5;
const PITCH: f32 = PANEL + GAP;
const SHEAR: f32 = 0.2;
const ELASTIC_ROOM: f32 = 10.0;
/// Where the panels start, so that their slant and their spring stay in the box.
const LEFT: f32 = PANEL * SHEAR + ELASTIC_ROOM;
const EXTENSION: f32 = 20.0;
const NARROW: f32 = PANEL * 1.5;
const WIDE: f32 = NARROW + EXTENSION;
const CORNER: f32 = 10.0;
const BORDER: f32 = 2.0;
const ACCURACY_CUTOFF: f32 = 150.0;
const NAME_CUTOFF: f32 = 50.0;
const PANEL_MS: f64 = 500.0;
const TEXT_MS: f64 = 200.0;
const ORDER_MS: f64 = 450.0;
/// How often the scores are put in order.
const SORT_MS: f64 = 1000.0;

/// Texts of a row: its place, the avatar's letter, the name, the accuracy, the score, the
/// combo.
pub(super) const RUNS: usize = 6;
/// Points of a panel's outline: its four corners'.
const ARC: usize = 4;
const OUTLINE: usize = 4 * (ARC + 1);
/// The most quads of a row: two halves and the avatar in [`SLICES`] strips, and the
/// outline.
const ROW_QUADS: usize = 3 * SLICES + OUTLINE;
const SLICES: usize = 2 * ARC + 1;
/// The most rows in the box at once: a tall one shows them all.
pub(crate) const MAX_BOARD_SHAPES: usize = ROW_QUADS * (MAX_BOARD_SCORES + 1);

/// A value on its way to another.
#[derive(Debug, Clone, Copy)]
struct Move {
    from: f32,
    to: f32,
    start: f64,
    duration: f64,
    easing: Easing,
}

impl Move {
    fn still(at: f32, duration: f64, easing: Easing) -> Move {
        Move {
            from: at,
            to: at,
            start: f64::NEG_INFINITY,
            duration,
            easing,
        }
    }

    fn at(&self, time: f64) -> f32 {
        let end = self.start + self.duration;
        if time >= end {
            return self.to;
        }
        let time = time.max(self.start);
        value_at(time, self.from, self.to, self.start, end, self.easing)
    }

    fn aim(&mut self, to: f32, time: f64) {
        if to != self.to {
            self.from = self.at(time);
            self.to = to;
            self.start = time;
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Row {
    score: i64,
    own: bool,
    /// Its place, from 0, as it glides there.
    place: Move,
    /// How far it reaches out to the left: the first and the play's own do.
    wide: Move,
}

#[derive(Debug, Clone)]
pub(in crate::hud_info) struct Board {
    size: [f32; 2],
    collapse: bool,
    /// Whether there are more saved scores than shown.
    partial: bool,
    /// The saved ones, best first, then the play's own.
    rows: Vec<Row>,
    open: Move,
    texts: Move,
    scroll: f64,
    sorted_at: Option<f64>,
    time: f64,
    last: Option<f64>,
}

impl Board {
    pub(super) fn new(e: &LayoutElement, texts: &BeatmapTexts, runs: &mut Vec<Run>) -> Board {
        let [w, h] = stored_size(e, [260.0 + LEFT, 300.0]);
        // `limit leaderboard dimensions to a sane minimum`.
        let size = [w.max(LEFT + WIDE + PANEL / 2.0 + 5.0), h.max(PANEL)];
        let mut rows = Vec::new();
        let mut add = |name: &str, score: i64, accuracy: f64, combo: u32, own: bool| {
            let torus = |size: f32, weight: u16| Run::new(Face::Torus, weight, size, Color::WHITE);
            let letter: String = name.chars().take(1).collect();
            runs.push(torus(14.0, 600));
            runs.push(Run {
                fixed_text: Some(letter.to_uppercase()),
                ..torus(18.0, 700)
            });
            runs.push(Run {
                fixed_text: Some(name.to_owned()),
                ..torus(14.0, 600)
            });
            for (size, weight, text) in [
                (12.0, 600, format_accuracy(accuracy)),
                (16.0, 400, grouped(score.max(0).cast_unsigned())),
                (12.0, 600, format_combo(combo)),
            ] {
                let mut run = torus(size, weight);
                run.set(text);
                runs.push(run);
            }
            let at = rows.len();
            rows.push(Row {
                score,
                own,
                place: Move::still(at as f32, ORDER_MS, Easing::OutQuint),
                wide: Move::still(
                    if at == 0 || own { 1.0 } else { 0.0 },
                    PANEL_MS,
                    Easing::OutElastic,
                ),
            });
        };
        for s in texts.scores.iter().take(MAX_BOARD_SCORES) {
            add(&s.player, s.score, s.accuracy, s.max_combo, false);
        }
        add(&texts.player, 0, 1.0, 0, true);
        Board {
            size,
            collapse: flag(e, "collapse_during_gameplay", true) && !texts.watched,
            partial: texts.scores.len() > MAX_BOARD_SCORES,
            rows,
            open: Move::still(0.0, PANEL_MS, Easing::OutQuint),
            texts: Move::still(0.0, PANEL_MS, Easing::OutQuint),
            scroll: 0.0,
            sorted_at: None,
            time: 0.0,
            last: None,
        }
    }

    /// Shortens the names that are longer than their room, once: a panel does not grow.
    pub(super) fn fit_names(
        &self,
        runs: &mut [Run],
        context: &mut LayoutContext,
        registry: &FontRegistry,
    ) {
        let room = self.right_width() - 23.0 - 20.0 - 52.0;
        for run in runs.iter_mut().skip(2).step_by(RUNS) {
            loop {
                run.scale = 0.0;
                run.lay_out(context, registry, 1.0);
                let Some(name) = run.fixed_text.as_mut() else {
                    break;
                };
                if run.layout.width() <= room.max(10.0) || name.pop().is_none() {
                    break;
                }
            }
            run.scale = 0.0;
        }
    }

    pub(super) fn restart(&mut self) {
        self.sorted_at = None;
        self.last = None;
    }

    pub(super) fn size(&self) -> [f32; 2] {
        self.size
    }

    /// The right half's width when it is open.
    fn right_width(&self) -> f32 {
        // `Flow.X` moves the panels without making them narrower.
        (self.size[0] - WIDE - PANEL / 2.0).max(0.0)
    }

    pub(super) fn update(
        &mut self,
        runs: &mut [Run],
        values: &HudValues,
        now: f64,
        frame: &InfoFrame,
    ) {
        self.time = now;
        let open = !self.collapse || !frame.playing;
        let to = if open { 1.0 } else { 0.0 };
        if self.sorted_at.is_none() {
            // `FinishTransforms` as it loads; a preview's clock may also have gone back.
            self.open = Move::still(to, PANEL_MS, Easing::OutQuint);
            self.texts = self.open;
        }
        self.open.aim(to, now);
        // Where they are is known by the duration they had.
        self.texts.aim(to, now);
        self.texts.duration = if open { PANEL_MS } else { TEXT_MS };
        let own = self.rows.len() - 1;
        self.rows[own].score = values.score;
        let first = self.sorted_at.is_none();
        if self.sorted_at.is_none_or(|at| now - at >= SORT_MS) {
            self.sorted_at = Some(now);
            // The saved ones keep their order; with a tie the play's own is under them.
            let above = self.rows[..own]
                .iter()
                .filter(|r| r.score >= values.score)
                .count();
            for i in 0..=own {
                let place = match i {
                    _ if i == own => above,
                    i if i < above => i,
                    i => i + 1,
                };
                let row = &mut self.rows[i];
                let wide = if place == 0 || row.own { 1.0 } else { 0.0 };
                row.place.aim(place as f32, now);
                row.wide.aim(wide, now);
                if first {
                    row.place = Move::still(place as f32, ORDER_MS, Easing::OutQuint);
                    row.wide = Move::still(wide, PANEL_MS, Easing::OutElastic);
                }
                // Its place among those that are not shown is not known.
                runs[i * RUNS].set(if row.own && self.partial && place == own {
                    number_text(format_args!("-"))
                } else {
                    number_text(format_args!("#{}", place + 1))
                });
            }
        }
        let texts = &mut runs[own * RUNS..];
        texts[3].set(format_accuracy(values.accuracy));
        texts[4].set(grouped(values.score.max(0).cast_unsigned()));
        texts[5].set(format_combo(values.max_combo));

        // The own row stays in the middle of a list longer than its box.
        let content = self.rows.len() as f32 * PITCH - GAP;
        let most = (content - self.size[1]).max(0.0);
        let middle = self.rows[own].place.at(now) * PITCH + PANEL / 2.0;
        let target = f64::from((middle - self.size[1] / 2.0).clamp(0.0, most));
        let elapsed = self
            .last
            .map_or(f64::INFINITY, |last| (now - last).max(0.0));
        self.last = Some(now);
        self.scroll = if elapsed.is_finite() {
            damp(self.scroll, target, 100.0 * std::f64::consts::LN_2, elapsed)
        } else {
            target
        };
    }

    /// Where row `i` is: its top, the left half's start and width, and how visible it is.
    fn row(&self, i: usize) -> ([f32; 3], f32) {
        let row = &self.rows[i];
        let y = row.place.at(self.time) * PITCH - self.scroll as f32;
        let wide = row.wide.at(self.time);
        let x = LEFT + EXTENSION * (1.0 - wide);
        let left = NARROW + (WIDE - NARROW) * wide;
        let content = self.rows.len() as f32 * PITCH - GAP;
        let (mut top, mut bottom) = (1.0f32, 1.0f32);
        if content > self.size[1] {
            // The panels fade towards an end that hides more of them.
            if self.scroll > 0.5 {
                top = ((y + PANEL / 2.0) / PANEL).clamp(0.0, 1.0);
            }
            if self.scroll < f64::from(content - self.size[1]) - 0.5 {
                bottom = ((self.size[1] - y - PANEL / 2.0) / PANEL).clamp(0.0, 1.0);
            }
        }
        let inside = y > -PANEL && y < self.size[1];
        let shown = if inside { top.min(bottom) } else { 0.0 };
        ([y, x, left], shown)
    }

    pub(super) fn arrange(&self, runs: &mut [Run]) {
        let right =
            PANEL / 2.0 + (self.right_width() - PANEL / 2.0).max(0.0) * self.open.at(self.time);
        for (i, runs) in runs.chunks_mut(RUNS).enumerate() {
            let ([y, x, left], shown) = self.row(i);
            let texts = shown * self.texts.at(self.time);
            let named = if right >= NAME_CUTOFF { texts } else { 0.0 };
            let counted = if right >= ACCURACY_CUTOFF { texts } else { 0.0 };
            let alphas = [shown, shown, named, counted, named, counted];
            for (run, alpha) in runs.iter_mut().zip(alphas) {
                run.colour.a = alpha;
            }
            let middle = |run: &Run, centre: [f32; 2]| {
                let [top, base] = run.face.line();
                [
                    centre[0] - run.width() / 2.0,
                    centre[1] - (top + base) / 2.0 * run.size,
                ]
            };
            // The middle of a panel is slanted half its height to the left.
            let slant = -SHEAR * PANEL / 2.0;
            let cy = y + PANEL / 2.0;
            let number = x + left - NARROW + (NARROW - (PANEL - PANEL * SHEAR) / 2.0) / 2.0;
            runs[0].at = middle(&runs[0], [number + slant, cy]);
            runs[1].at = middle(&runs[1], [x + left + slant, cy]);
            let from = x + left + PANEL / 2.0 + 4.0;
            let to = x + left + right - 20.0;
            let bottom = y + PANEL - 5.0;
            // On one line at its foot, the smaller beside the larger.
            runs[2].at = [from, y + 5.0];
            runs[3].at = [to - runs[3].width(), y + 5.0 + 14.0 - runs[3].size];
            runs[4].at = [from, bottom - runs[4].size];
            runs[5].at = [to - runs[5].width(), bottom - runs[5].size];
        }
    }

    pub(super) fn push(&self, strip: &mut Strip<'_>) {
        let right =
            PANEL / 2.0 + (self.right_width() - PANEL / 2.0).max(0.0) * self.open.at(self.time);
        for (i, row) in self.rows.iter().enumerate() {
            let ([y, x, left], shown) = self.row(i);
            if shown <= 0.0 {
                continue;
            }
            let base = if row.place.to == 0.0 {
                hex(0x99eb47)
            } else if row.own {
                hex(0xebc247)
            } else {
                hex(0x2e576b)
            };
            let base = faded(base, shown);
            let at = |dx: f32, dy: f32| [x + dx - SHEAR * dy, y + dy];
            let width = left + right;
            let mix = |from: f32, to: f32, dy: f32| faded(base, from + (to - from) * dy / PANEL);
            // Both halves, cut along the corners' curves.
            let slice = |i: usize| {
                let (centre, k, sign) = if i <= ARC {
                    (CORNER, 1.0 - i as f32 / ARC as f32, -1.0)
                } else {
                    (PANEL - CORNER, (i - ARC - 1) as f32 / ARC as f32, 1.0)
                };
                let (sin, cos) = (k * std::f32::consts::FRAC_PI_2).sin_cos();
                (centre + sign * CORNER * sin, CORNER * (1.0 - cos))
            };
            for i in 0..SLICES {
                let ((top, a), (low, b)) = (slice(i), slice(i + 1));
                for (from, to, half) in [
                    ([a, b], [left, left], [0.2, 0.5]),
                    ([left, left], [width - a, width - b], [0.1, 0.3]),
                ] {
                    let corners = [
                        at(from[0], top),
                        at(to[0], top),
                        at(to[1], low),
                        at(from[1], low),
                    ];
                    let [near, far] = [top, low].map(|dy| mix(half[0], half[1], dy));
                    strip.quad(corners, [near, near, far, far], slam_render::Blend::Alpha);
                }
            }
            // The outline, brighter towards the foot.
            let point = |i: usize, inset: f32| {
                let i = i % OUTLINE;
                let (corner, k) = (i / (ARC + 1), (i % (ARC + 1)) as f32 / ARC as f32);
                let r = CORNER - inset;
                let centre = [
                    [CORNER, CORNER],
                    [width - CORNER, CORNER],
                    [width - CORNER, PANEL - CORNER],
                    [CORNER, PANEL - CORNER],
                ][corner];
                let angle = std::f32::consts::FRAC_PI_2 * (corner as f32 + 2.0 + k);
                let (sin, cos) = angle.sin_cos();
                [centre[0] + r * cos, centre[1] + r * sin]
            };
            for i in 0..OUTLINE {
                let points = [
                    point(i, 0.0),
                    point(i + 1, 0.0),
                    point(i + 1, BORDER),
                    point(i, BORDER),
                ];
                let colours = points.map(|[_, dy]| mix(0.2, 1.0, dy));
                strip.quad(
                    points.map(|[dx, dy]| at(dx, dy)),
                    colours,
                    slam_render::Blend::Alpha,
                );
            }
            // The avatar's plate, cut as the panel is.
            let side = PANEL - 2.6;
            let inset = (PANEL - side) / 2.0;
            let plate = faded(hex(0x3d3950), shown);
            for i in 0..SLICES {
                let ((top, a), (low, b)) = (slice(i), slice(i + 1));
                let [near, far] = [top, low].map(|dy| inset + dy * side / PANEL);
                let (from, to) = (left - side / 2.0, left + side / 2.0);
                let corners = [
                    at(from + a, near),
                    at(to - a, near),
                    at(to - b, far),
                    at(from + b, far),
                ];
                strip.quad(corners, [plate; 4], slam_render::Blend::Alpha);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slam_render::atlas::AtlasRegion;

    fn scores(list: &[i64]) -> Vec<BoardScore> {
        list.iter()
            .map(|&score| BoardScore {
                player: "Someone".into(),
                score,
                accuracy: 0.98,
                max_combo: 100,
            })
            .collect()
    }

    fn board(list: &[i64], properties: serde_json::Value) -> (Board, Vec<Run>) {
        let kind = slam_ui::hud_layout::ComponentKind::Unknown("a.B".into());
        let mut e = LayoutElement::new(kind, slam_ui::hud_layout::Anchor::TopLeft, [0.0; 2]);
        e.properties = properties.as_object().unwrap().clone();
        let mut runs = Vec::new();
        let board = Board::new(
            &e,
            &BeatmapTexts {
                scores: scores(list),
                player: "Guest".into(),
                ..BeatmapTexts::default()
            },
            &mut runs,
        );
        (board, runs)
    }

    fn frame(playing: bool) -> InfoFrame {
        InfoFrame {
            scale: 1.0,
            own_scale: 1.0,
            screen: 1000.0,
            pivot: 0.0,
            health: 1.0,
            keys: Default::default(),
            key_count: 3,
            rolled: (0, 1.0),
            animations: true,
            last: 0.0,
            playing,
        }
    }

    fn values(score: i64) -> HudValues {
        HudValues {
            score,
            ..HudValues::default()
        }
    }

    fn places(board: &Board) -> Vec<f32> {
        board.rows.iter().map(|r| r.place.to).collect()
    }

    #[test]
    fn the_own_score_rises_once_a_second_and_loses_ties() {
        let (mut b, mut runs) = board(&[300, 200, 100], serde_json::json!({}));
        b.update(&mut runs, &values(0), 0.0, &frame(true));
        assert_eq!(places(&b), [0.0, 1.0, 2.0, 3.0]);
        assert_eq!(runs[3 * RUNS].text.as_str(), "#4");
        b.update(&mut runs, &values(200), 500.0, &frame(true));
        assert_eq!(places(&b), [0.0, 1.0, 2.0, 3.0]);
        b.update(&mut runs, &values(200), 1000.0, &frame(true));
        assert_eq!(places(&b), [0.0, 1.0, 3.0, 2.0]);
        b.update(&mut runs, &values(1_234_567), 2000.0, &frame(true));
        assert_eq!(places(&b), [1.0, 2.0, 3.0, 0.0]);
        assert_eq!(runs[3 * RUNS + 4].text.as_str(), "1,234,567");
        // The one that lost the first place draws back.
        assert_eq!((b.rows[0].wide.to, b.rows[3].wide.to), (0.0, 1.0));
        // Half way it is between the rows.
        let at = b.rows[3].place.at(2100.0);
        assert!(at > 0.0 && at < 2.0, "{at}");
    }

    #[test]
    fn panels_are_narrow_in_play_and_open_in_a_break() {
        let (mut b, mut runs) = board(&[300], serde_json::json!({}));
        b.update(&mut runs, &values(0), 0.0, &frame(true));
        b.arrange(&mut runs);
        assert_eq!([runs[0].colour.a, runs[2].colour.a], [1.0, 0.0]);
        b.update(&mut runs, &values(0), 100.0, &frame(false));
        b.update(&mut runs, &values(0), 700.0, &frame(false));
        b.arrange(&mut runs);
        assert_eq!([runs[2].colour.a, runs[3].colour.a], [1.0, 1.0]);
        let (mut b, mut runs) = board(
            &[300],
            serde_json::json!({"collapse_during_gameplay": false}),
        );
        b.update(&mut runs, &values(0), 0.0, &frame(true));
        b.update(&mut runs, &values(0), 700.0, &frame(true));
        b.arrange(&mut runs);
        assert_eq!(runs[2].colour.a, 1.0);
    }

    #[test]
    fn a_long_list_follows_the_own_score_and_fits_its_quads() {
        let many: Vec<i64> = (0..40).map(|i| 4000 - 100 * i).collect();
        let (mut b, mut runs) = board(&many, serde_json::json!({}));
        assert_eq!(b.rows.len(), MAX_BOARD_SCORES + 1);
        b.update(&mut runs, &values(0), 0.0, &frame(true));
        let content = b.rows.len() as f32 * PITCH - GAP;
        assert!((b.scroll as f32 - (content - 300.0)).abs() < 0.01);
        assert_eq!(b.row(0).1, 0.0);
        assert_eq!(b.row(MAX_BOARD_SCORES).1, 1.0);
        let region = |id| AtlasRegion {
            texture: slam_render::textures::TextureId(id),
            uv: slam_render::atlas::UvRect::FULL,
            origin: slam_render::Origin { x: 0, y: 0 },
            size: slam_render::Extent::new(8, 8),
        };
        b.size[1] = 10_000.0;
        b.restart();
        b.update(&mut runs, &values(0), 0.0, &frame(true));
        let mut batch = slam_render::sprite::SpriteBatch::new();
        let mut strip = Strip {
            batch: &mut batch,
            white: region(1),
            scale: 1.0,
        };
        b.push(&mut strip);
        assert_eq!(batch.len(), MAX_BOARD_SHAPES);
    }

    #[test]
    fn the_right_half_is_as_wide_as_lazers() {
        let (b, _) = board(&[], serde_json::json!({}));
        assert!((b.right_width() - 181.6).abs() < 0.01);
        // The texts go away with the room for them.
        let shown = |width: f32| {
            let (mut b, mut runs) = board(
                &[300],
                serde_json::json!({"collapse_during_gameplay": false}),
            );
            b.size[0] = width;
            b.update(&mut runs, &values(0), 0.0, &frame(true));
            b.arrange(&mut runs);
            [runs[2].colour.a, runs[3].colour.a]
        };
        assert_eq!(shown(250.0), [1.0, 1.0]);
        assert_eq!(shown(240.0), [1.0, 0.0]);
        assert_eq!(shown(140.0), [0.0, 0.0]);
    }

    #[test]
    fn it_starts_settled_also_after_its_clock_went_back() {
        let (mut b, mut runs) = board(&[300], serde_json::json!({}));
        b.update(&mut runs, &values(0), 0.0, &frame(false));
        assert_eq!((b.open.at(0.0), b.texts.at(0.0)), (1.0, 1.0));
        b.update(&mut runs, &values(0), 5000.0, &frame(true));
        b.restart();
        b.update(&mut runs, &values(0), 1000.0, &frame(true));
        assert_eq!((b.open.at(1000.0), b.texts.at(1000.0)), (0.0, 0.0));
    }

    #[test]
    fn a_turned_transition_goes_on_from_where_it_was() {
        let (mut b, mut runs) = board(&[300], serde_json::json!({}));
        b.update(&mut runs, &values(0), 0.0, &frame(false));
        b.update(&mut runs, &values(0), 1000.0, &frame(true));
        let before = b.texts.at(1100.0);
        b.update(&mut runs, &values(0), 1100.0, &frame(false));
        assert!((b.texts.at(1100.0) - before).abs() < 1e-6);
    }

    #[test]
    fn a_cut_list_does_not_tell_a_place_it_does_not_know() {
        let (mut b, mut runs) = board(&[10; MAX_BOARD_SCORES + 1], serde_json::json!({}));
        b.update(&mut runs, &values(0), 0.0, &frame(true));
        assert_eq!(runs[MAX_BOARD_SCORES * RUNS].text.as_str(), "-");
        b.update(&mut runs, &values(5_000_000_000), 1000.0, &frame(true));
        assert_eq!(runs[MAX_BOARD_SCORES * RUNS].text.as_str(), "#1");
        assert_eq!(
            runs[MAX_BOARD_SCORES * RUNS + 4].text.as_str(),
            "5,000,000,000"
        );
    }

    #[test]
    fn the_spring_goes_past_its_end_and_back() {
        let at = |t: f64| value_at(t, 0.0, 1.0, 0.0, 1.0, Easing::OutElastic);
        assert_eq!((at(0.0), at(1.0)), (0.0, 1.0));
        // osu-framework's own at a quarter: 1 + 2^-2.5 * sin((0.25 - 0.075) * 20.944).
        assert!((at(0.25) - 0.9115).abs() < 1e-3, "{}", at(0.25));
        assert!(at(0.15) > 1.3);
    }
}
