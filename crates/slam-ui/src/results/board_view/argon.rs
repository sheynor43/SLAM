//! lazer's Argon panels in SLAM's look (ADR-0306): the rank in its graded rings, the
//! beatmap, the player, the total score and the statistics grid. Each draws in its own
//! pixels, its box's top-left corner at (0, 0), measured in lazer's pixels of a screen 768
//! high. The panels lean as lazer's do, in the theme's fills and colours.
// Laid out after osu!lazer 2026.1223.1-lazer: osu.Game/Screens/RankingV2/Argon/
// {ArgonScoreRankDisplay,GradedCirclesV2,ArgonBeatmapInfoPanel,ArgonPlayerInfoPanel,
// ArgonTotalScorePanel,ArgonScoreStatisticsGrid}.cs

use std::fmt::Write as _;

use slam_render::Color;

use super::{BoardLabels, BoardView, face, line, lines, set};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::results::argon::{ArgonPanel, CORNER_RADIUS, SHEAR};
use crate::results::board::{self, Entrance, ResultsDetail, ResultsHeader};
use crate::results::pen::{Pen, fill_template};
use crate::results::{MAX_MODS, Rank, ResultsData, StatKind, write_accuracy, write_grouped};
use crate::theme::{Theme, faded};

/// Mockup pixels per lazer pixel: 1080 / 768.
pub(super) const MOCKUP_PER_LAZER: f32 = 1080.0 / 768.0;

/// The kinds the grid's third row may show, after the four basic judgements.
const EXTRA: [StatKind; 5] = [
    StatKind::SliderTick,
    StatKind::SliderEnd,
    StatKind::SliderTail,
    StatKind::SpinnerBonus,
    StatKind::SpinnerSpin,
];

/// The judgements of the grid's second row.
const BASIC: [StatKind; 4] = [StatKind::Great, StatKind::Ok, StatKind::Meh, StatKind::Miss];

/// The accuracy bands of the graded rings, from the top clockwise, and their ranks.
// Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Screens/RankingV2/Argon/GradedCirclesV2.cs
const BANDS: [(f64, f64, Rank); 6] = [
    (0.0, 0.70, Rank::D),
    (0.70, 0.80, Rank::C),
    (0.80, 0.90, Rank::B),
    (0.90, 0.95, Rank::A),
    (0.95, 0.99, Rank::S),
    (0.99, 1.0, Rank::X),
];

/// A cell of the statistics grid: its caption, its value and what it is out of.
struct Cell {
    caption: Line,
    value: Line,
    max: Line,
}

impl Cell {
    fn new() -> Cell {
        Cell {
            caption: line(),
            value: line(),
            max: line(),
        }
    }

    fn lines(&self) -> [&Line; 3] {
        [&self.caption, &self.value, &self.max]
    }
}

/// The texts of the Argon panels.
pub(super) struct ArgonLines {
    title: Line,
    artist: Line,
    stars: Line,
    star_value: Option<f32>,
    version: Line,
    mapped: Line,
    player: Line,
    achieved: Line,
    initial: Line,
    score: Line,
    best: Line,
    /// Whether this play is the beatmap's best.
    is_best: bool,
    perfect: Line,
    rank: Line,
    top: [Cell; 3],
    basic: [Cell; 4],
    extra: [Cell; 5],
    extra_count: usize,
    mods: [Line; MAX_MODS],
    mod_kinds: [u8; MAX_MODS],
    mod_count: usize,
}

impl ArgonLines {
    pub(super) fn new() -> ArgonLines {
        ArgonLines {
            title: line(),
            artist: line(),
            stars: line(),
            star_value: None,
            version: line(),
            mapped: line(),
            player: line(),
            achieved: line(),
            initial: line(),
            score: line(),
            best: line(),
            is_best: false,
            perfect: line(),
            rank: line(),
            top: std::array::from_fn(|_| Cell::new()),
            basic: std::array::from_fn(|_| Cell::new()),
            extra: std::array::from_fn(|_| Cell::new()),
            extra_count: 0,
            mods: lines(),
            mod_kinds: [u8::MAX; MAX_MODS],
            mod_count: 0,
        }
    }

    /// Every line, for the glyphs to ask for.
    pub(super) fn all(&self) -> impl Iterator<Item = &Line> {
        [
            &self.title,
            &self.artist,
            &self.stars,
            &self.version,
            &self.mapped,
            &self.player,
            &self.achieved,
            &self.initial,
            &self.score,
            &self.best,
            &self.perfect,
            &self.rank,
        ]
        .into_iter()
        .chain(self.top.iter().flat_map(Cell::lines))
        .chain(self.basic.iter().flat_map(Cell::lines))
        .chain(self.extra.iter().flat_map(Cell::lines))
        .chain(&self.mods)
    }

    pub(super) fn fill(
        &mut self,
        l: &BoardLabels,
        data: &ResultsData,
        header: &ResultsHeader,
        detail: Option<&ResultsDetail>,
    ) {
        set(&mut self.title, &header.title);
        set(&mut self.artist, &header.artist);
        self.stars.text.clear();
        self.star_value = header.stars;
        if let Some(stars) = header.stars {
            self.stars.text.push('\u{2605}');
            self.stars.text.push(' ');
            crate::song_select::push_stars(&mut self.stars.text, stars);
        }
        set(&mut self.version, &header.version);
        if header.mapper.is_empty() {
            self.mapped.text.clear();
        } else {
            fill_template(&mut self.mapped.text, &l.mapped_by, &header.mapper, "");
        }
        set(&mut self.player, &header.player);
        fill_template(&mut self.achieved.text, &l.argon_achieved, &header.date, "");
        self.initial.text.clear();
        if let Some(c) = header.player.chars().next() {
            self.initial.text.extend(c.to_uppercase());
        }
        set(&mut self.best, &l.argon_best.to_uppercase());
        self.is_best = detail
            .and_then(|d| d.personal_best)
            .is_some_and(|(best, _)| data.score >= best);
        set(&mut self.perfect, &l.argon_perfect.to_uppercase());
        set(&mut self.rank, data.rank.letters());
        // Accuracy, combo and pp.
        let captions = [
            l.accuracy.to_uppercase(),
            l.argon_combo.to_uppercase(),
            "PP".to_owned(),
        ];
        for (cell, caption) in self.top.iter_mut().zip(&captions) {
            set(&mut cell.caption, caption);
            cell.value.text.clear();
            cell.max.text.clear();
        }
        let _ = write_accuracy(&mut self.top[0].value.text, data.accuracy);
        let _ = write_grouped(&mut self.top[1].value.text, i64::from(data.combo));
        let _ = write_grouped(&mut self.top[1].max.text, i64::from(data.max_combo));
        self.top[1].max.text.push('x');
        match detail.and_then(|d| d.performance) {
            Some(pp) => {
                let _ = write!(self.top[2].value.text, "{:.0}pp", pp.total);
            }
            None => self.top[2].value.text.push('-'),
        }
        // The judgements.
        for (cell, kind) in self.basic.iter_mut().zip(BASIC) {
            set(
                &mut cell.caption,
                &l.stat_names[kind.index()].to_uppercase(),
            );
            cell.value.text.clear();
            let _ = write_grouped(
                &mut cell.value.text,
                i64::from(data.stats[kind.index()].value),
            );
            cell.max.text.clear();
        }
        self.extra_count = 0;
        for kind in EXTRA {
            let stat = data.stats[kind.index()];
            if !stat.shown(kind) {
                continue;
            }
            let cell = &mut self.extra[self.extra_count];
            set(
                &mut cell.caption,
                &l.stat_names[kind.index()].to_uppercase(),
            );
            cell.value.text.clear();
            let _ = write_grouped(&mut cell.value.text, i64::from(stat.value));
            cell.max.text.clear();
            if stat.maximum > 0 {
                cell.max.text.push('/');
                let _ = write_grouped(&mut cell.max.text, i64::from(stat.maximum));
            }
            self.extra_count += 1;
        }
        self.mod_count = 0;
        for (line, acronym) in self.mods.iter_mut().zip(data.mods.iter()) {
            set(line, acronym.as_str());
            self.mod_count += 1;
        }
        self.mod_kinds = header.mod_kinds;
    }

    /// Lays every line out at `s` window pixels per mockup pixel.
    pub(super) fn lay_out(&mut self, ts: &mut Typesetter, s: f32, theme: &Theme) {
        let a = s * MOCKUP_PER_LAZER;
        let regular = theme.font_weight;
        let f = |size: f32, weight: u16| face(size * a, weight);
        ts.lay_out_ellipsis(&mut self.title, f(30.0, 700), 500.0 * a, 1);
        ts.lay_out_ellipsis(&mut self.artist, f(20.0, 600), 500.0 * a, 1);
        ts.lay_out_face(&mut self.stars, f(15.0, 800));
        ts.lay_out_ellipsis(&mut self.version, f(15.0, 600), 220.0 * a, 1);
        ts.lay_out_ellipsis(&mut self.mapped, f(14.0, regular), 200.0 * a, 1);
        ts.lay_out_ellipsis(&mut self.player, f(22.0, 600), 380.0 * a, 1);
        ts.lay_out_ellipsis(&mut self.achieved, f(15.0, regular), 380.0 * a, 1);
        ts.lay_out_face(&mut self.initial, f(26.0, 800));
        ts.lay_out_face(&mut self.best, f(13.0, 800));
        ts.lay_out_face(&mut self.perfect, f(13.0, 800));
        ts.lay_out_face(&mut self.rank, f(200.0, 800));
        // A cell's caption is 12 under its value's size (lazer's `StatisticsCell`).
        let sizes = [(36.0, 20.0), (32.0, 20.0), (28.0, 16.0)];
        for (cells, (value, max)) in [&mut self.top[..], &mut self.basic, &mut self.extra]
            .into_iter()
            .zip(sizes)
        {
            for cell in cells {
                ts.lay_out_face(&mut cell.caption, f(value - 12.0, 700));
                ts.lay_out_face(&mut cell.value, f(value, 500));
                ts.lay_out_face(&mut cell.max, f(max, regular));
            }
        }
        for line in &mut self.mods {
            ts.lay_out_face(line, f(14.0, 700));
        }
    }

    /// Lays the total score out at `fill` of its final value.
    pub(super) fn count(&mut self, ts: &mut Typesetter, data: &ResultsData, fill: f32, s: f32) {
        self.score.text.clear();
        let _ = write_grouped(
            &mut self.score.text,
            (data.score as f64 * f64::from(fill)).round() as i64,
        );
        let a = s * MOCKUP_PER_LAZER;
        ts.lay_out_face(&mut self.score, face(84.0 * a, 300));
    }
}

/// `a` passed `k` of the way to `b`.
fn mix(a: Color, b: Color, k: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * k,
        g: a.g + (b.g - a.g) * k,
        b: a.b + (b.b - a.b) * k,
        a: a.a + (b.a - a.a) * k,
    }
}

/// How far right a point `y` lazer pixels down a panel `height` high is pushed by the
/// lean, from its middle line.
fn lean(y: f32, height: f32) -> f32 {
    (height / 2.0 - y) * SHEAR
}

impl BoardView {
    /// Draws `panel` in its box `r` (own pixels).
    pub(super) fn push_argon(
        &self,
        pen: &mut Pen<'_>,
        panel: ArgonPanel,
        r: &Rect,
        data: &ResultsData,
        entrance: &Entrance,
    ) {
        let a = pen.s * MOCKUP_PER_LAZER;
        match panel {
            ArgonPanel::Rank => self.push_argon_rank(pen, r, a, data, entrance),
            ArgonPanel::Beatmap => self.push_argon_beatmap(pen, r, a),
            ArgonPanel::Player => self.push_argon_player(pen, r, a),
            ArgonPanel::Score => self.push_argon_score(pen, r, a, data),
            ArgonPanel::Statistics => self.push_argon_statistics(pen, r, a, data),
        }
    }

    /// The rank letter in the graded rings, on a leaning card glowing in its colour.
    fn push_argon_rank(
        &self,
        pen: &mut Pen<'_>,
        r: &Rect,
        a: f32,
        data: &ResultsData,
        entrance: &Entrance,
    ) {
        let t = *pen.theme;
        let g = &self.argon;
        let colour = board::rank_colour(data.rank, &t);
        let centre = r.centre();
        // The card is wider than the box by its lean, as lazer's 648 × 540.
        let back = Rect {
            x: r.x - 54.0 * a,
            y: r.y,
            width: r.width + 108.0 * a,
            height: r.height,
        };
        pen.slant(
            &back,
            faded(t.bg[0], 0.85),
            CORNER_RADIUS * MOCKUP_PER_LAZER,
            SHEAR,
            true,
        );
        pen.glow(centre, 230.0 * a, 60.0 * a, faded(colour, 0.25));
        let radius = 230.0 * a;
        let stroke = 23.0 * a;
        let ring = radius - stroke / 2.0;
        pen.ring(centre, radius, stroke, faded(t.bg[3], 0.6));
        let gap = 0.004;
        for (from, to, rank) in BANDS {
            // Opaque, so that the arc's overlapping steps do not show.
            let tint = mix(t.bg[0], board::rank_colour(rank, &t), 0.38);
            pen.arc(
                centre,
                ring,
                stroke,
                from as f32 + gap,
                to as f32 - gap,
                tint,
                false,
            );
        }
        // The accuracy fills the rings as it counts up.
        let shown = (data.accuracy * f64::from(entrance.fill)).clamp(0.0, 1.0) as f32;
        if shown > 0.0 {
            let ink = board::ring_colour(f64::from(shown), entrance.fill, data.rank, &t);
            pen.arc(centre, ring - 30.0 * a, 12.0 * a, 0.0, shown, ink, true);
        }
        pen.centred_cap(&g.rank, centre, colour);
    }

    /// The title and the artist over a strip with the stars, the difficulty and its mapper.
    fn push_argon_beatmap(&self, pen: &mut Pen<'_>, r: &Rect, a: f32) {
        let t = *pen.theme;
        let g = &self.argon;
        let h = 150.0;
        let radius = CORNER_RADIUS * MOCKUP_PER_LAZER;
        pen.slant(r, faded(t.bg[2], 0.9), radius, SHEAR, true);
        let x = |lx: f32, ly: f32| r.x + (lx + lean(ly, h)) * a;
        let y = |ly: f32| r.y + ly * a;
        pen.left(&g.title, x(36.0, 36.0), y(36.0), t.text);
        pen.left(&g.artist, x(36.0, 74.0), y(74.0), faded(t.text, 0.7));
        // The strip, leaning with the panel about its middle line.
        let strip = Rect {
            x: x(18.0, 127.0),
            y: y(108.0),
            width: 524.0 * a,
            height: 38.0 * a,
        };
        pen.slant(&strip, t.bg[0], radius, SHEAR, false);
        let mid = y(127.0);
        let mut cx = strip.x + 14.0 * a;
        if let Some(stars) = g.star_value {
            let chip = Pen::chip_rect(&g.stars, cx, mid, 9.0 * a);
            pen.rect(&chip, crate::star_colour::for_stars(stars), 999.0);
            pen.centred_cap(
                &g.stars,
                chip.centre(),
                crate::star_colour::text_for_stars(stars),
            );
            cx += chip.width + 10.0 * a;
        }
        pen.left(&g.version, cx, mid, t.text);
        if !g.version.text.is_empty() {
            cx += g.version.layout.width() + 10.0 * a;
        }
        let right = strip.x + strip.width - 14.0 * a;
        if !g.mapped.text.is_empty() && right - cx > g.mapped.layout.width() {
            pen.right(&g.mapped, right, mid, faded(t.text, 0.7));
        }
    }

    /// The player's picture, their name and when they played.
    fn push_argon_player(&self, pen: &mut Pen<'_>, r: &Rect, a: f32) {
        let t = *pen.theme;
        let g = &self.argon;
        let h = 60.0;
        let radius = CORNER_RADIUS * MOCKUP_PER_LAZER;
        pen.slant(r, faded(t.bg[1], 0.95), radius, SHEAR, true);
        // The picture: the name's first letter on the scheme's colour.
        let picture = Rect {
            x: r.x + 52.0 * a,
            y: r.y,
            width: 60.0 * a,
            height: 60.0 * a,
        };
        pen.slant(&picture, t.primary, radius, SHEAR, false);
        pen.centred_cap(&g.initial, picture.centre(), t.bg[0]);
        let x = |lx: f32, ly: f32| r.x + (lx + lean(ly, h)) * a;
        pen.left(&g.player, x(128.0, 20.0), r.y + 20.0 * a, t.text);
        pen.left(
            &g.achieved,
            x(128.0, 44.0),
            r.y + 44.0 * a,
            faded(t.text, 0.7),
        );
    }

    /// The total score, with the personal best's tag and the full combo's.
    fn push_argon_score(&self, pen: &mut Pen<'_>, r: &Rect, a: f32, data: &ResultsData) {
        let t = *pen.theme;
        let g = &self.argon;
        let h = 115.0;
        let radius = CORNER_RADIUS * MOCKUP_PER_LAZER;
        pen.slant(r, faded(t.bg[0], 0.98), radius, SHEAR, true);
        let x = |lx: f32, ly: f32| r.x + (lx + lean(ly, h)) * a;
        let mid = r.y + h / 2.0 * a;
        pen.left(&g.score, x(70.0, h / 2.0), mid, t.text);
        if data.full_combo() {
            let chip = Pen::chip_rect(&g.perfect, 0.0, 0.0, 10.0 * a);
            let at = Rect {
                x: x(700.0, 94.0) - chip.width,
                y: r.y + 94.0 * a - chip.height / 2.0,
                ..chip
            };
            pen.slant(&at, t.success, 4.0, SHEAR, false);
            pen.centred_cap(&g.perfect, at.centre(), t.bg[0]);
        }
        if g.is_best {
            let chip = Pen::chip_rect(&g.best, 0.0, 0.0, 12.0 * a);
            let at = Rect {
                x: x(700.0, 0.0) - chip.width,
                y: r.y - chip.height / 2.0,
                ..chip
            };
            pen.slant(&at, t.warning, 4.0, SHEAR, true);
            pen.centred_cap(&g.best, at.centre(), t.bg[0]);
        }
    }

    /// The statistics grid: accuracy, combo and pp; the judgements; the other results the
    /// play had; the mods. Each cell leans, the rows step left as they go down.
    fn push_argon_statistics(&self, pen: &mut Pen<'_>, r: &Rect, a: f32, data: &ResultsData) {
        let t = *pen.theme;
        let g = &self.argon;
        let h = 296.0;
        let width = 610.0;
        let gap = 5.0;
        let mut y = 0.0;
        let accents_top = [
            (data.accuracy >= 1.0).then_some(t.success),
            data.full_combo().then_some(t.success),
            None,
        ];
        let accents_basic = [board::GREAT, board::OK, board::MEH, board::MISS].map(Some);
        let row = |pen: &mut Pen<'_>,
                   cells: &[Cell],
                   accents: &[Option<Color>],
                   top: f32,
                   height: f32| {
            let count = cells.len().max(1) as f32;
            // The cells fill the row's width less the lean of its height.
            let room = width - height * SHEAR;
            let w = (room - gap * (count - 1.0)) / count;
            let shift = lean(top + height / 2.0, h);
            for (i, cell) in cells.iter().enumerate() {
                let lx = i as f32 * (w + gap) + shift + height * SHEAR / 2.0;
                let rect = Rect {
                    x: r.x + lx * a,
                    y: r.y + top * a,
                    width: w * a,
                    height: height * a,
                };
                pen.slant(
                    &rect,
                    faded(t.bg[0], 0.92),
                    CORNER_RADIUS * MOCKUP_PER_LAZER,
                    SHEAR,
                    true,
                );
                let accent = accents.get(i).copied().flatten();
                if let Some(accent) = accent {
                    // Along the cell's top edge, where the lean has pushed it.
                    let bar = Rect {
                        x: rect.x + lean(1.5, height) * a,
                        height: 3.0 * a,
                        ..rect
                    };
                    pen.slant(&bar, accent, 1.5, SHEAR, false);
                }
                // The texts stand upright where the cell's left edge is at their baselines:
                // the caption's cap under the top padding, the value on the bottom's.
                let edge = |ly: f32| rect.x + (7.0 + lean(ly, height)) * a;
                let caption_size = (cell.caption.layout.font_size() / a).max(1.0);
                let caption_base = 6.0 + 0.74 * caption_size;
                pen.line(
                    &cell.caption,
                    [
                        edge(caption_base),
                        rect.y + caption_base * a - Pen::baseline(&cell.caption),
                    ],
                    accent.unwrap_or(faded(t.text, 0.7)),
                );
                let value_base = height - 9.0;
                let vx = edge(value_base);
                let base = rect.y + value_base * a;
                pen.line(&cell.value, [vx, base - Pen::baseline(&cell.value)], t.text);
                if !cell.max.text.is_empty() {
                    pen.line(
                        &cell.max,
                        [
                            vx + cell.value.layout.width() + 4.0 * a,
                            base - Pen::baseline(&cell.max),
                        ],
                        faded(t.text, 0.55),
                    );
                }
            }
        };
        row(pen, &g.top, &accents_top, y, 70.0);
        y += 70.0 + gap;
        row(pen, &g.basic, &accents_basic, y, 62.0);
        y += 62.0 + gap;
        if g.extra_count > 0 {
            y += 10.0;
            row(pen, &g.extra[..g.extra_count], &[], y, 54.0);
            y += 54.0 + gap;
        }
        if g.mod_count > 0 {
            y += 10.0;
            let height = 70.0;
            let shift = lean(y + height / 2.0, h);
            let rect = Rect {
                x: r.x + (shift + height * SHEAR / 2.0) * a,
                y: r.y + y * a,
                width: (width - height * SHEAR) * a,
                height: height * a,
            };
            pen.slant(
                &rect,
                faded(t.bg[0], 0.92),
                CORNER_RADIUS * MOCKUP_PER_LAZER,
                SHEAR,
                true,
            );
            let mid = rect.y + rect.height / 2.0;
            let mut cx = rect.x + (18.0 + height * SHEAR / 2.0) * a;
            for i in 0..g.mod_count {
                let line = &g.mods[i];
                let kind = usize::from(g.mod_kinds[i]);
                let w = line.layout.width() + 22.0 * a;
                let pill = Rect {
                    x: cx,
                    y: mid - 15.0 * a,
                    width: w,
                    height: 30.0 * a,
                };
                pen.slant(
                    &pill,
                    crate::mod_sign::plate(&t, kind),
                    crate::mod_sign::radius(30.0),
                    SHEAR,
                    false,
                );
                pen.centred(line, pill.centre(), crate::mod_sign::ink(&t, kind));
                cx += w + 8.0 * a;
            }
        }
    }
}
