//! lazer's Argon panels (ADR-0307, ADR-0311): the rank in its graded rings, the beatmap,
//! the player, the total score and the statistics grid. Each draws in its own pixels, its
//! box's top-left corner at (0, 0), measured in lazer's pixels of a screen 768 high. They
//! are drawn as lazer draws them, in its colours, leans and outlines; only the font is
//! SLAM's (lazer's Torus is not ours to ship).
// Laid out after osu!lazer 2026.1223.1-lazer: osu.Game/Screens/RankingV2/Argon/
// {ArgonScoreRankDisplay,GradedCirclesV2,ArgonBeatmapInfoPanel,ArgonPlayerInfoPanel,
// ArgonTotalScorePanel,ArgonScoreStatisticsGrid}.cs

use std::fmt::Write as _;

use slam_render::Color;
use slam_render::shape::Gradient;

use super::{BoardLabels, BoardView, face, line, lines, set};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::results::argon::{ArgonPanel, CORNER_RADIUS, SHEAR};
use crate::results::board::{Entrance, ResultsDetail, ResultsHeader};
use crate::results::pen::{Pen, fill_template};
use crate::results::{MAX_MODS, Rank, ResultsData, StatKind, write_accuracy, write_grouped};
use crate::theme::{Theme, faded};

/// Mockup pixels per lazer pixel: 1080 / 768.
pub(super) const MOCKUP_PER_LAZER: f32 = 1080.0 / 768.0;

/// How high SLAM's text is set against lazer's size for it: Torus's capitals are 0.6 of
/// its size, SLAM's 0.72 (measured on lazer's results screen and SLAM's, ADR-0313).
const TORUS_CAPS: f32 = 0.84;
/// Where lazer's Torus puts its baseline in a text's box, in sizes from the top: measured
/// on lazer's results screen (ADR-0313).
const TORUS_BASELINE: f32 = 0.88;
/// How far apart lazer sets the score's digits and its commas.
const DIGIT_CELL: f32 = 60.0;
const COMMA_CELL: f32 = 16.0;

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
    /// "mapped by" around the mapper's name, before and after it, and the name.
    mapped: Line,
    mapped_after: Line,
    mapper: Line,
    player: Line,
    achieved: Line,
    initial: Line,
    score: Line,
    /// The score's digits and its comma, each drawn in a cell of its own width as lazer's
    /// fixed-width digits are (ADR-0313).
    digits: [Line; 11],
    best: Line,
    /// Whether this play is the beatmap's best.
    is_best: bool,
    perfect: Line,
    rank: Line,
    mods_caption: Line,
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
            mapped_after: line(),
            mapper: line(),
            player: line(),
            achieved: line(),
            initial: line(),
            score: line(),
            digits: std::array::from_fn(|i| {
                let mut l = line();
                l.text.push(if i < 10 {
                    char::from(b'0' + i as u8)
                } else {
                    ','
                });
                l
            }),
            best: line(),
            is_best: false,
            perfect: line(),
            rank: line(),
            mods_caption: line(),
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
            &self.mapped_after,
            &self.mapper,
            &self.player,
            &self.achieved,
            &self.initial,
            &self.best,
            &self.perfect,
            &self.rank,
            &self.mods_caption,
        ]
        .into_iter()
        .chain(self.top.iter().flat_map(Cell::lines))
        .chain(self.basic.iter().flat_map(Cell::lines))
        .chain(self.extra.iter().flat_map(Cell::lines))
        .chain(&self.mods)
        .chain(&self.digits)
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
        // The star is drawn, not written: SLAM's font has no star (ADR-0313).
        if let Some(stars) = header.stars {
            crate::song_select::push_stars(&mut self.stars.text, stars);
        }
        set(&mut self.version, &header.version);
        set(&mut self.mods_caption, &l.argon_mods.to_uppercase());
        // lazer sets the mapper's name bolder than the words around it.
        self.mapped.text.clear();
        self.mapped_after.text.clear();
        self.mapper.text.clear();
        if !header.mapper.is_empty() {
            let (before, after) = l
                .mapped_by
                .split_once(crate::results::pen::ARG1)
                .unwrap_or((l.mapped_by.as_str(), ""));
            self.mapped.text.push_str(before.trim_end());
            self.mapped_after.text.push_str(after.trim_start());
            self.mapper.text.push_str(&header.mapper);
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
            l.max_combo.to_uppercase(),
            l.performance.to_uppercase(),
        ];
        for (cell, caption) in self.top.iter_mut().zip(&captions) {
            set(&mut cell.caption, caption);
            cell.value.text.clear();
            cell.max.text.clear();
        }
        let _ = write_accuracy(&mut self.top[0].value.text, data.accuracy);
        let _ = write_grouped(&mut self.top[1].value.text, i64::from(data.combo));
        self.top[1].max.text.push_str("/ ");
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
                cell.max.text.push_str("/ ");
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

    /// Lays every line out at `s` window pixels per mockup pixel, at lazer's sizes.
    pub(super) fn lay_out(&mut self, ts: &mut Typesetter, s: f32, theme: &Theme) {
        let a = s * MOCKUP_PER_LAZER;
        let regular = theme.font_weight;
        // lazer's sizes, set smaller so that SLAM's taller capitals stand as high as
        // Torus's (ADR-0313).
        let f = |size: f32, weight: u16| face(size * TORUS_CAPS * a, weight);
        ts.lay_out_ellipsis(&mut self.title, f(36.0, 600), 520.0 * a, 1);
        ts.lay_out_ellipsis(&mut self.artist, f(24.0, 600), 520.0 * a, 1);
        // lazer's star rating pill is 1.2 times its own size: its rating 14 bold.
        ts.lay_out_face(&mut self.stars, f(14.0 * 1.2, 700));
        ts.lay_out_ellipsis(&mut self.version, f(22.0, 600), 250.0 * a, 1);
        ts.lay_out_face(&mut self.mapped, f(18.0, regular));
        ts.lay_out_face(&mut self.mapped_after, f(18.0, regular));
        ts.lay_out_ellipsis(&mut self.mapper, f(18.0, 600), 160.0 * a, 1);
        ts.lay_out_ellipsis(&mut self.player, f(24.0, 600), 330.0 * a, 1);
        ts.lay_out_ellipsis(&mut self.achieved, f(20.0, regular), 330.0 * a, 1);
        ts.lay_out_face(&mut self.initial, f(28.0, 800));
        ts.lay_out_face(&mut self.best, f(15.0, 800));
        ts.lay_out_face(&mut self.perfect, f(16.0, 800));
        // lazer's letter is an image two thirds of the rings' 460: its capital 280 high.
        ts.lay_out_face(&mut self.rank, face(390.0 * a, 800));
        ts.lay_out_face(&mut self.mods_caption, f(16.0, 700));
        // A cell's caption is 12 under its value's size (lazer's `StatisticsCell`).
        // The room a caption has in the narrowest cell of its row; a longer one is set
        // smaller to fit, as a long translation would otherwise run out of its cell.
        let sizes = [(36.0, 20.0, 160.0), (32.0, 20.0, 115.0), (28.0, 16.0, 95.0)];
        for (cells, (value, max, room)) in [&mut self.top[..], &mut self.basic, &mut self.extra]
            .into_iter()
            .zip(sizes)
        {
            for cell in cells {
                ts.lay_out_face(&mut cell.caption, f(value - 12.0, 700));
                let wide = cell.caption.layout.width();
                if wide > room * a {
                    let size = (value - 12.0) * room * a / wide;
                    ts.lay_out_face(&mut cell.caption, f(size, 700));
                }
                ts.lay_out_face(&mut cell.value, f(value, regular));
                ts.lay_out_face(&mut cell.max, f(max, regular));
            }
        }
        for line in &mut self.mods {
            ts.lay_out_face(line, f(18.0, 700));
        }
        // lazer's Torus Light at 120 has digits 60 apart; SLAM's light face at 90 has
        // lazer's cap height and fits that cell.
        for digit in &mut self.digits {
            ts.lay_out_face(digit, face(90.0 * a, 300));
        }
    }

    /// Writes the total score at `fill` of its final value; its digits are laid out once.
    pub(super) fn count(&mut self, _: &mut Typesetter, data: &ResultsData, fill: f32, _: f32) {
        self.score.text.clear();
        let _ = write_grouped(
            &mut self.score.text,
            (data.score as f64 * f64::from(fill)).round() as i64,
        );
    }
}

/// The colours of the results panels in lazer's shapes: SLAM's colour scheme in the places
/// lazer's `OverlayColourProvider` has its own (ADR-0313). Backgrounds are the scheme's
/// steps, the score's gradient runs to its light shade, the judgements and the ranks are
/// screen B's.
pub(super) mod colours {
    use slam_render::Color;

    use crate::results::{Rank, board};
    use crate::theme::Theme;

    /// `a` moved `k` of the way to `b`.
    fn mix(a: Color, b: Color, k: f32) -> Color {
        Color {
            r: a.r + (b.r - a.r) * k,
            g: a.g + (b.g - a.g) * k,
            b: a.b + (b.b - a.b) * k,
            a: a.a + (b.a - a.a) * k,
        }
    }

    #[derive(Clone, Copy, Debug)]
    pub struct Ink {
        /// Screen B's colours of D, C, B, A, S and the silver ranks.
        ranks: [Color; 6],
        /// The lightest panel fill, lazer's `Background3`.
        pub background3: Color,
        pub background4: Color,
        /// The darkest, lazer's `Background5`.
        pub background5: Color,
        pub content1: Color,
        pub content2: Color,
        /// The score's and the values' gradient, white at the top to this at the bottom.
        pub text_bottom: Color,
        pub best_top: Color,
        pub best_bottom: Color,
        pub perfect_left: Color,
        pub perfect_right: Color,
        pub great: Color,
        pub ok: Color,
        pub meh: Color,
        pub miss: Color,
        pub back: Color,
        pub retry: Color,
        pub replay: Color,
        pub export: Color,
    }

    impl Ink {
        pub fn of(t: &Theme) -> Ink {
            let rank = |r| board::rank_colour(r, t);
            Ink {
                ranks: [
                    rank(Rank::D),
                    rank(Rank::C),
                    rank(Rank::B),
                    rank(Rank::A),
                    rank(Rank::S),
                    rank(Rank::SH),
                ],
                background3: t.bg[3],
                background4: t.bg[2],
                background5: t.bg[1],
                content1: t.text,
                content2: mix(t.text, t.bg[4], 0.22),
                text_bottom: t.primary_light,
                best_top: mix(t.warning, Color::WHITE, 0.45),
                best_bottom: t.warning,
                perfect_left: t.success,
                perfect_right: t.info,
                great: board::GREAT,
                ok: board::OK,
                meh: board::MEH,
                miss: board::MISS,
                back: t.bg[4],
                retry: t.primary,
                replay: t.success,
                export: t.bg[3],
            }
        }

        /// The graded rings' colour of a rank: screen B's.
        pub fn ring(&self, rank: Rank) -> Color {
            self.classic(rank)
        }

        /// The rank's own colour, of its letter and its card's glow: screen B's.
        pub fn classic(&self, rank: Rank) -> Color {
            self.ranks[match rank {
                Rank::F | Rank::D => 0,
                Rank::C => 1,
                Rank::B => 2,
                Rank::A => 3,
                Rank::S | Rank::X => 4,
                Rank::SH | Rank::XH => 5,
            }]
        }

        /// The values' gradient taken at its middle, for a text in one colour.
        pub fn text(&self) -> Color {
            mix(Color::WHITE, self.text_bottom, 0.5)
        }
    }
}

/// How far right a point `y` lazer pixels down a panel `height` high is pushed by the
/// lean, from its middle line.
fn lean(y: f32, height: f32) -> f32 {
    (height / 2.0 - y) * SHEAR
}

/// lazer's corner radius in the pen's reference units.
const RADIUS: f32 = CORNER_RADIUS * MOCKUP_PER_LAZER;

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
        // lazer's texts have no shadow under them.
        let plain = Theme {
            text_shadow_alpha: 0.0,
            ..*pen.theme
        };
        let pen = &mut Pen {
            shapes: &mut *pen.shapes,
            text: &mut *pen.text,
            glyphs: &mut *pen.glyphs,
            white: pen.white,
            theme: &plain,
            s: pen.s,
            alpha: pen.alpha,
            clip: pen.clip,
        };
        match panel {
            ArgonPanel::Rank => self.push_argon_rank(pen, r, a, data, entrance),
            ArgonPanel::Beatmap => self.push_argon_beatmap(pen, r, a),
            ArgonPanel::Player => self.push_argon_player(pen, r, a),
            ArgonPanel::Score => self.push_argon_score(pen, r, a, data),
            ArgonPanel::Statistics => self.push_argon_statistics(pen, r, a, data),
        }
    }

    /// The rank letter in the graded rings, on a leaning card 1.2 times as wide that
    /// glows in the rank's colour towards its right.
    fn push_argon_rank(
        &self,
        pen: &mut Pen<'_>,
        r: &Rect,
        a: f32,
        data: &ResultsData,
        entrance: &Entrance,
    ) {
        let ink = colours::Ink::of(pen.theme);
        let g = &self.argon;
        let classic = ink.classic(data.rank);
        let back = Rect {
            width: r.width * 1.2,
            ..*r
        };
        let radius = RADIUS * 4.0;
        pen.slant(&back, faded(ink.background5, 0.96), radius, SHEAR, true);
        pen.slant_with(
            &back,
            faded(classic, 0.0),
            radius,
            SHEAR,
            0.0,
            Some(Gradient::Horizontal(faded(classic, 0.4))),
        );
        // The rings: 460 across inside a padding of 40, a tenth of their radius thick,
        // each band in its rank's colour, revealed as the accuracy counts up.
        let centre = r.centre();
        let outer = 230.0 * a;
        let stroke = 23.0 * a;
        let ring = outer - stroke / 2.0;
        let shown = (data.accuracy * f64::from(entrance.fill)).clamp(0.0, 1.0);
        for (from, to, rank) in BANDS {
            let end = shown.min(to);
            if end <= from {
                continue;
            }
            pen.arc(
                centre,
                ring,
                stroke,
                from as f32,
                end as f32,
                ink.ring(rank),
                true,
            );
        }
        pen.centred_cap(&g.rank, centre, classic);
    }

    /// The title and the artist over the strip with the stars, the difficulty and its
    /// mapper.
    fn push_argon_beatmap(&self, pen: &mut Pen<'_>, r: &Rect, a: f32) {
        let ink = colours::Ink::of(pen.theme);
        let g = &self.argon;
        let h = 150.0;
        // lazer shears this panel about its top-left corner, not its middle: its fill
        // leans left of the box by half its height's lean (ADR-0313). Its texts stand where
        // lazer's do.
        let back = |r: &Rect, height: f32| Rect {
            x: r.x - height * SHEAR / 2.0 * a,
            ..*r
        };
        pen.slant(
            &back(r, h),
            faded(ink.background3, 0.9),
            RADIUS,
            SHEAR,
            true,
        );
        let x = |lx: f32, ly: f32| r.x + (lx + lean(ly, h)) * a;
        let y = |ly: f32| r.y + ly * a;
        let pad = 15.0;
        // The title and the artist stand upright one over the other, from one point, on
        // the baselines lazer's flow puts them at (measured on its results screen).
        let tx = r.x + 15.4 * a;
        let on = |line: &Line, base: f32| [tx, y(base) - Pen::baseline(line)];
        pen.line(&g.title, on(&g.title, 72.0), Color::WHITE);
        pen.line(&g.artist, on(&g.artist, 97.5), Color::WHITE);
        // The strip along the bottom, 40 high, leaning with the panel.
        let strip = Rect {
            x: r.x + lean(130.0, h) * a,
            y: y(110.0),
            width: r.width,
            height: 40.0 * a,
        };
        pen.slant(&back(&strip, h), ink.background5, RADIUS, SHEAR, false);
        let mid = y(130.0);
        let mut cx = x(pad + 12.0, 130.0);
        // The ruleset's mark, the difficulty and its mapper are in the stars' own text
        // colour, as lazer colours them.
        let tint = g
            .star_value
            .map_or(ink.content2, crate::star_colour::for_stars);
        // The ruleset's mark: a ring in the stars' colour, 24 across.
        let icon = 12.0 * a;
        pen.ring([cx + icon, mid], icon - 1.5 * a, 3.0 * a, tint);
        cx += 2.0 * icon + 5.0 * a;
        if let Some(stars) = g.star_value {
            // lazer's `StarRatingDisplay` at 1.2: a pill with a star and the rating.
            let k = 1.2 * a;
            let star = 12.0 * k;
            let height = 20.0 * k;
            let pill = Rect {
                x: cx,
                y: mid - height / 2.0,
                width: 7.0 * k + star + 3.0 * k + g.stars.layout.width() + 8.0 * k,
                height,
            };
            pen.rect(&pill, crate::star_colour::for_stars(stars), 999.0);
            let ink = crate::star_colour::text_for_stars(stars);
            pen.star(
                &Rect {
                    x: pill.x + 7.0 * k,
                    y: mid - star / 2.0,
                    width: star,
                    height: star,
                },
                ink,
                None,
            );
            let text_x = pill.x + 7.0 * k + star + 3.0 * k;
            pen.centred_cap(&g.stars, [text_x + g.stars.layout.width() / 2.0, mid], ink);
            cx += pill.width + 5.0 * a;
        }
        let right = back(&strip, h).x + strip.width - pad * a;
        let text = |pen: &mut Pen<'_>, line: &Line, cx: &mut f32| {
            if line.text.is_empty() || *cx + line.layout.width() > right {
                return false;
            }
            pen.line(
                line,
                [
                    *cx,
                    mid + 0.36 * line.layout.font_size() - Pen::baseline(line),
                ],
                tint,
            );
            *cx += line.layout.width();
            true
        };
        let space = 5.0 * a;
        if text(pen, &g.version, &mut cx) {
            cx += space;
        }
        if text(pen, &g.mapped, &mut cx) {
            cx += space;
        }
        if text(pen, &g.mapper, &mut cx) {
            cx += space;
        }
        text(pen, &g.mapped_after, &mut cx);
    }

    /// The player's picture, their name and when they played. SLAM has no global rank or
    /// cover, so the rank's column stays empty and the cover is the panel's fill.
    fn push_argon_player(&self, pen: &mut Pen<'_>, r: &Rect, a: f32) {
        let ink = colours::Ink::of(pen.theme);
        let g = &self.argon;
        let h = 60.0;
        // Sheared about its top-left corner, as lazer's: the fill and the picture lean left of
        // the box by half the height's lean (ADR-0313).
        let lean_left = h * SHEAR / 2.0 * a;
        pen.slant(
            &Rect {
                x: r.x - lean_left,
                ..*r
            },
            ink.background4,
            RADIUS,
            SHEAR,
            true,
        );
        // The picture after the rank's column (150 wide at least): the name's first letter.
        let picture = Rect {
            x: r.x + 150.0 * a - lean_left,
            y: r.y,
            width: 60.0 * a,
            height: 60.0 * a,
        };
        pen.slant(&picture, ink.background3, RADIUS, SHEAR, false);
        pen.centred_cap(&g.initial, picture.centre(), ink.content2);
        // The name and the date upright from one point, on lazer's baselines.
        let tx = r.x + (216.0 + lean(30.0, h)) * a;
        let on = |line: &Line, base: f32| [tx, r.y + base * a - Pen::baseline(line)];
        pen.line(&g.player, on(&g.player, 27.75), Color::WHITE);
        pen.line(&g.achieved, on(&g.achieved, 48.75), ink.content2);
    }

    /// The total score at the right, the full combo's mark after it and the personal
    /// best's tag on the top edge.
    fn push_argon_score(&self, pen: &mut Pen<'_>, r: &Rect, a: f32, data: &ResultsData) {
        let ink = colours::Ink::of(pen.theme);
        let g = &self.argon;
        let h = 115.0;
        pen.slant(r, faded(ink.background5, 0.98), RADIUS, SHEAR, true);
        let x = |lx: f32, ly: f32| r.x + (lx + lean(ly, h)) * a;
        // The digits end 30 of padding, the mark's 65 and 20 between off the right edge, their
        // caps centred on the middle; a score of more than 7 digits is set smaller.
        let mid = r.y + h / 2.0 * a;
        let right = x(728.0 - 30.0 - 65.0 - 20.0, h / 2.0);
        let digits = g
            .score
            .text
            .bytes()
            .filter(u8::is_ascii_digit)
            .count()
            .max(7);
        let k = 7.0 / digits as f32;
        let cell = |b: u8| if b == b',' { COMMA_CELL } else { DIGIT_CELL } * k * a;
        let mut cx = right;
        for b in g.score.text.bytes().rev() {
            let w = cell(b);
            cx -= w;
            let index = if b == b',' {
                10
            } else {
                usize::from(b.wrapping_sub(b'0'))
            };
            if let Some(digit) = g.digits.get(index) {
                pen.centred_cap(digit, [cx + w / 2.0, mid], ink.text());
            }
        }
        if data.full_combo() {
            // lazer's perfect mark: a star in the perfect gradient behind its word, 75
            // across, in its 65 box (its own art is not SLAM's to ship).
            let centre = [x(728.0 - 30.0 - 32.5, h / 2.0), mid];
            let side = 75.0 * a;
            pen.star(
                &Rect {
                    x: centre[0] - side / 2.0,
                    y: centre[1] - side / 2.0,
                    width: side,
                    height: side,
                },
                faded(ink.perfect_left, 0.35),
                Some(Gradient::Horizontal(faded(ink.perfect_right, 0.35))),
            );
            pen.centred_cap(&g.perfect, centre, ink.perfect_left);
        }
        if g.is_best {
            let chip = Pen::chip_rect(&g.best, 0.0, 0.0, 12.0 * a);
            let at = Rect {
                x: x(0.95 * 728.0, 0.0) - chip.width / 2.0,
                y: r.y - chip.height / 2.0,
                ..chip
            };
            pen.slant_with(
                &at,
                ink.best_top,
                RADIUS,
                SHEAR,
                0.0,
                Some(Gradient::Vertical(ink.best_bottom)),
            );
            pen.centred_cap(&g.best, at.centre(), ink.background5);
        }
    }

    /// The statistics grid: accuracy, combo and pp; the judgements, outlined in their
    /// colours; the other results the play had; the mods. The cells lean, the rows step
    /// left as they go down.
    fn push_argon_statistics(&self, pen: &mut Pen<'_>, r: &Rect, a: f32, data: &ResultsData) {
        let ink = colours::Ink::of(pen.theme);
        let g = &self.argon;
        let width = 610.0;
        let gap = 5.0;
        // The grid leans about its own bottom, as high as its rows: accuracy, combo and pp
        // (70) and the judgements (62), each with 5 under it; the third row's margin of 10
        // even when it is empty, the row (54 and 5) when it is not; the mods (10 and 70).
        let h = 75.0
            + 67.0
            + 10.0
            + if g.extra_count > 0 { 59.0 } else { 0.0 }
            + if g.mod_count > 0 { 80.0 } else { 0.0 };
        let accents_top = [
            (data.accuracy >= 1.0).then_some(ink.perfect_left),
            data.full_combo().then_some(ink.perfect_left),
            None,
        ];
        let accents_basic = [ink.great, ink.ok, ink.meh, ink.miss].map(Some);
        // A row's cells are as high as lazer's: the value's size, the caption's (12 under
        // it) and 5 of padding over and under.
        let row =
            |pen: &mut Pen<'_>, cells: &[Cell], accents: &[Option<Color>], top: f32, size: f32| {
                let height = size + (size - 12.0) + 10.0;
                let count = cells.len().max(1) as f32;
                // The cells fill the row less the lean of the whole grid, 5 apart.
                let room = width - h * SHEAR;
                let w = room / count - gap;
                let shift = lean(top + height / 2.0, h) + h * SHEAR / 2.0;
                for (i, cell) in cells.iter().enumerate() {
                    let rect = Rect {
                        x: r.x + (i as f32 * (w + gap) + shift) * a,
                        y: r.y + top * a,
                        width: w * a,
                        height: height * a,
                    };
                    let accent = accents.get(i).copied().flatten();
                    pen.slant(&rect, ink.background5, RADIUS, SHEAR, true);
                    if let Some(accent) = accent {
                        pen.slant_with(&rect, accent, RADIUS, SHEAR, 2.0 * a, None);
                    }
                    let value_ink = accent.unwrap_or(ink.text());
                    // The texts stand upright, all from the cell's left edge where its top
                    // padding ends, 7 in: the caption's box under the top's 5, the value's
                    // box 3 into it (lazer's `StatisticsCell`), each at Torus's baseline.
                    let tx = rect.x + (7.0 + lean(5.0, height)) * a;
                    let caption_base = 5.0 + TORUS_BASELINE * (size - 12.0);
                    pen.line(
                        &cell.caption,
                        [tx, rect.y + caption_base * a - Pen::baseline(&cell.caption)],
                        accent.unwrap_or(ink.content1),
                    );
                    let value_top = 5.0 + (size - 12.0) - 3.0;
                    let value_base = rect.y + (value_top + TORUS_BASELINE * size) * a;
                    pen.line(
                        &cell.value,
                        [tx, value_base - Pen::baseline(&cell.value)],
                        value_ink,
                    );
                    if !cell.max.text.is_empty() {
                        // Its box's bottom 2 over the value's.
                        let max = cell.max.layout.font_size() / a;
                        let max_base =
                            rect.y + (value_top + size - 2.0 - (1.0 - TORUS_BASELINE) * max) * a;
                        pen.line(
                            &cell.max,
                            [
                                tx + cell.value.layout.width() + 3.0 * a,
                                max_base - Pen::baseline(&cell.max),
                            ],
                            value_ink,
                        );
                    }
                }
            };
        let mut y = 0.0;
        row(pen, &g.top, &accents_top, y, 36.0);
        y += 70.0 + gap;
        row(pen, &g.basic, &accents_basic, y, 32.0);
        y += 62.0 + gap;
        // The third row's margin stands even when it shows nothing, as lazer's does.
        y += 10.0;
        if g.extra_count > 0 {
            row(pen, &g.extra[..g.extra_count], &[], y, 28.0);
            y += 54.0 + gap;
        }
        if g.mod_count > 0 {
            y += 10.0;
            let height = 70.0;
            let shift = lean(y + height / 2.0, h) + h * SHEAR / 2.0;
            let pills: f32 = g.mods[..g.mod_count]
                .iter()
                .map(|l| l.layout.width() / a + 22.0 + 6.0)
                .sum();
            let inner = pills.max(g.mods_caption.layout.width() / a) + 2.0 * 7.0;
            let rect = Rect {
                x: r.x + shift * a,
                y: r.y + y * a,
                width: (inner + height * SHEAR) * a,
                height: height * a,
            };
            pen.slant(&rect, ink.background5, RADIUS, SHEAR, true);
            // The caption as a cell's, from the top padding's corner, 7 in; the mods' row
            // under it, lazer's 0.8 of their 40.
            let tx = rect.x + (7.0 + lean(5.0, height)) * a;
            let base = rect.y + (5.0 + TORUS_BASELINE * 16.0) * a;
            pen.line(
                &g.mods_caption,
                [tx, base - Pen::baseline(&g.mods_caption)],
                ink.content1,
            );
            let mid = rect.y + 44.0 * a;
            let mut cx = tx;
            for i in 0..g.mod_count {
                let line = &g.mods[i];
                let kind = usize::from(g.mod_kinds[i]);
                let w = line.layout.width() + 22.0 * a;
                let pill = Rect {
                    x: cx,
                    y: mid - 16.0 * a,
                    width: w,
                    height: 32.0 * a,
                };
                pen.slant(
                    &pill,
                    crate::mod_sign::plate(pen.theme, kind),
                    crate::mod_sign::radius(32.0),
                    SHEAR,
                    false,
                );
                pen.centred(line, pill.centre(), crate::mod_sign::ink(pen.theme, kind));
                cx += w + 6.0 * a;
            }
        }
    }
}
