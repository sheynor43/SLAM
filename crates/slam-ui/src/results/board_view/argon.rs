//! lazer's Argon panels (ADR-0307, ADR-0310): the rank in its graded rings, the beatmap,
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
            player: line(),
            achieved: line(),
            initial: line(),
            score: line(),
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
            &self.player,
            &self.achieved,
            &self.initial,
            &self.score,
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
        set(&mut self.mods_caption, &l.argon_mods.to_uppercase());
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
        let f = |size: f32, weight: u16| face(size * a, weight);
        ts.lay_out_ellipsis(&mut self.title, f(36.0, 700), 520.0 * a, 1);
        ts.lay_out_ellipsis(&mut self.artist, f(24.0, 600), 520.0 * a, 1);
        ts.lay_out_face(&mut self.stars, f(15.0, 700));
        ts.lay_out_ellipsis(&mut self.version, f(22.0, 600), 250.0 * a, 1);
        ts.lay_out_ellipsis(&mut self.mapped, f(18.0, regular), 200.0 * a, 1);
        ts.lay_out_ellipsis(&mut self.player, f(24.0, 600), 300.0 * a, 1);
        ts.lay_out_ellipsis(&mut self.achieved, f(20.0, regular), 300.0 * a, 1);
        ts.lay_out_face(&mut self.initial, f(28.0, 800));
        ts.lay_out_face(&mut self.best, f(15.0, 800));
        ts.lay_out_face(&mut self.perfect, f(13.0, 800));
        ts.lay_out_face(&mut self.rank, f(330.0, 800));
        ts.lay_out_face(&mut self.mods_caption, f(13.0, 700));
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
        // lazer's Torus Light at 120.
        ts.lay_out_face(&mut self.score, face(120.0 * a, 300));
    }
}

/// lazer's colours of its results panels: `OverlayColourProvider`'s backgrounds and text,
/// the score's gradient and the tags'.
// Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Overlays/OverlayColourProvider.cs,
// osu.Game/Screens/RankingV2/Argon/ArgonTotalScorePanel.cs, osu.Game/Graphics/OsuColour.cs
pub(super) mod colours {
    use slam_render::Color;

    const fn hex(rgb: u32) -> Color {
        Color::rgb(
            ((rgb >> 16) & 0xff) as f32 / 255.0,
            ((rgb >> 8) & 0xff) as f32 / 255.0,
            (rgb & 0xff) as f32 / 255.0,
        )
    }

    pub const BACKGROUND3: Color = hex(0x394246);
    pub const BACKGROUND4: Color = hex(0x2e3538);
    pub const BACKGROUND5: Color = hex(0x22282a);
    pub const CONTENT1: Color = hex(0xebf3f7);
    pub const CONTENT2: Color = hex(0xdbe9f0);
    /// The score's and the values' gradient, white at the top to this at the bottom.
    pub const TEXT_BOTTOM: Color = hex(0xb2e5fe);
    pub const BEST_TOP: Color = hex(0xffe7a8);
    pub const BEST_BOTTOM: Color = hex(0xffb800);
    pub const PERFECT_LEFT: Color = hex(0x00ffaa);
    pub const PERFECT_RIGHT: Color = hex(0x7cf6ff);
    pub const GREAT: Color = hex(0x66ccff);
    pub const OK: Color = hex(0xb3d944);
    pub const MEH: Color = hex(0xffcc22);
    pub const MISS: Color = hex(0xff6666);
    pub const BACK: Color = hex(0xd8329a);
    pub const RETRY: Color = hex(0x2299bb);
    pub const REPLAY: Color = hex(0x88b300);

    /// The graded rings' colour of a rank (`OsuColour.ForRank`).
    pub fn ring(rank: crate::results::Rank) -> Color {
        use crate::results::Rank;
        match rank {
            Rank::X | Rank::XH => hex(0xde31ae),
            Rank::S | Rank::SH => hex(0x02b5c3),
            Rank::A => hex(0x88da20),
            Rank::B => hex(0xe3b130),
            Rank::C => hex(0xff8e5d),
            Rank::D | Rank::F => hex(0xff5a5a),
        }
    }

    /// The rank's own colour, of its letter and its card's glow (`OsuColour.ForRankClassic`).
    pub fn classic(rank: crate::results::Rank) -> Color {
        use crate::results::Rank;
        match rank {
            Rank::XH => hex(0xb6b6b6),
            Rank::X => hex(0xffac12),
            Rank::SH => hex(0x848484),
            Rank::S => hex(0xff7930),
            Rank::A => hex(0x66d80c),
            Rank::B => hex(0x0367ee),
            Rank::C => hex(0xff8e5d),
            Rank::D | Rank::F => hex(0xff5a5a),
        }
    }

    /// The values' gradient taken at its middle, for a text in one colour.
    pub fn text() -> Color {
        Color {
            r: (1.0 + TEXT_BOTTOM.r) / 2.0,
            g: (1.0 + TEXT_BOTTOM.g) / 2.0,
            b: (1.0 + TEXT_BOTTOM.b) / 2.0,
            a: 1.0,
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
        let g = &self.argon;
        let classic = colours::classic(data.rank);
        let back = Rect {
            width: r.width * 1.2,
            ..*r
        };
        let radius = RADIUS * 4.0;
        pen.slant(
            &back,
            faded(colours::BACKGROUND5, 0.96),
            radius,
            SHEAR,
            true,
        );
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
                colours::ring(rank),
                true,
            );
        }
        pen.centred_cap(&g.rank, centre, classic);
    }

    /// The title and the artist over the strip with the stars, the difficulty and its
    /// mapper.
    fn push_argon_beatmap(&self, pen: &mut Pen<'_>, r: &Rect, a: f32) {
        let g = &self.argon;
        let h = 150.0;
        pen.slant(r, faded(colours::BACKGROUND3, 0.9), RADIUS, SHEAR, true);
        let x = |lx: f32, ly: f32| r.x + (lx + lean(ly, h)) * a;
        let y = |ly: f32| r.y + ly * a;
        // lazer's text padding: 8 and a corner's radius.
        let pad = 15.0;
        pen.left(&g.title, x(pad, 52.0), y(52.0), Color::WHITE);
        pen.left(&g.artist, x(pad, 88.0), y(88.0), Color::WHITE);
        // The strip along the bottom, 40 high, leaning with the panel.
        let strip = Rect {
            x: r.x + lean(130.0, h) * a,
            y: y(110.0),
            width: r.width,
            height: 40.0 * a,
        };
        pen.slant(&strip, colours::BACKGROUND5, RADIUS, SHEAR, false);
        let mid = y(130.0);
        let mut cx = x(pad + 12.0, 130.0);
        let tint = g
            .star_value
            .map_or(colours::CONTENT2, crate::star_colour::for_stars);
        // The ruleset's mark: a ring in the stars' colour.
        let icon = 10.0 * a;
        pen.ring([cx + icon, mid], icon, 2.5 * a, tint);
        cx += 2.0 * icon + 6.0 * a;
        if let Some(stars) = g.star_value {
            let chip = Pen::chip_rect(&g.stars, cx, mid, 8.0 * a);
            pen.rect(&chip, crate::star_colour::for_stars(stars), 999.0);
            pen.centred_cap(
                &g.stars,
                chip.centre(),
                crate::star_colour::text_for_stars(stars),
            );
            cx += chip.width + 6.0 * a;
        }
        pen.left(&g.version, cx, mid, tint);
        if !g.version.text.is_empty() {
            cx += g.version.layout.width() + 6.0 * a;
        }
        let right = strip.x + strip.width - pad * a;
        if !g.mapped.text.is_empty() && right - cx > g.mapped.layout.width() {
            pen.left(&g.mapped, cx, mid, colours::CONTENT2);
        }
    }

    /// The player's picture, their name and when they played. SLAM has no global rank or
    /// cover, so the rank's column stays empty and the cover is the panel's fill.
    fn push_argon_player(&self, pen: &mut Pen<'_>, r: &Rect, a: f32) {
        let g = &self.argon;
        let h = 60.0;
        pen.slant(r, colours::BACKGROUND4, RADIUS, SHEAR, true);
        // The picture after the rank's column (150 wide at least): the name's first letter.
        let picture = Rect {
            x: r.x + 150.0 * a,
            y: r.y,
            width: 60.0 * a,
            height: 60.0 * a,
        };
        pen.slant(&picture, colours::BACKGROUND3, RADIUS, SHEAR, false);
        pen.centred_cap(&g.initial, picture.centre(), colours::CONTENT2);
        let x = |lx: f32, ly: f32| r.x + (lx + lean(ly, h)) * a;
        pen.left(&g.player, x(222.0, 19.0), r.y + 19.0 * a, Color::WHITE);
        pen.left(
            &g.achieved,
            x(222.0, 42.0),
            r.y + 42.0 * a,
            colours::CONTENT2,
        );
    }

    /// The total score at the right, the full combo's mark after it and the personal
    /// best's tag on the top edge.
    fn push_argon_score(&self, pen: &mut Pen<'_>, r: &Rect, a: f32, data: &ResultsData) {
        let g = &self.argon;
        let h = 115.0;
        pen.slant(r, faded(colours::BACKGROUND5, 0.98), RADIUS, SHEAR, true);
        let x = |lx: f32, ly: f32| r.x + (lx + lean(ly, h)) * a;
        // The score's line stands 15 above the middle's padding (lazer's bottom margin).
        let mid = r.y + (h / 2.0 - 7.5) * a;
        // Right of it: 30 of padding, the mark's 65 and 20 between.
        let right = x(728.0 - 30.0 - 65.0 - 20.0, h / 2.0);
        pen.right(&g.score, right, mid, colours::text());
        if data.full_combo() {
            let chip = Pen::chip_rect(&g.perfect, 0.0, 0.0, 8.0 * a);
            let centre = [x(728.0 - 30.0 - 32.5, h / 2.0), r.y + h / 2.0 * a];
            let at = Rect {
                x: centre[0] - chip.width / 2.0,
                y: centre[1] - chip.height / 2.0,
                ..chip
            };
            pen.slant_with(
                &at,
                colours::PERFECT_LEFT,
                4.0,
                SHEAR,
                0.0,
                Some(Gradient::Horizontal(colours::PERFECT_RIGHT)),
            );
            pen.centred_cap(&g.perfect, at.centre(), colours::BACKGROUND5);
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
                colours::BEST_TOP,
                RADIUS,
                SHEAR,
                0.0,
                Some(Gradient::Vertical(colours::BEST_BOTTOM)),
            );
            pen.centred_cap(&g.best, at.centre(), colours::BACKGROUND5);
        }
    }

    /// The statistics grid: accuracy, combo and pp; the judgements, outlined in their
    /// colours; the other results the play had; the mods. The cells lean, the rows step
    /// left as they go down.
    fn push_argon_statistics(&self, pen: &mut Pen<'_>, r: &Rect, a: f32, data: &ResultsData) {
        let g = &self.argon;
        let h = 296.0;
        let width = 610.0;
        let gap = 5.0;
        let accents_top = [
            (data.accuracy >= 1.0).then_some(colours::PERFECT_LEFT),
            data.full_combo().then_some(colours::PERFECT_LEFT),
            None,
        ];
        let accents_basic = [colours::GREAT, colours::OK, colours::MEH, colours::MISS].map(Some);
        let row = |pen: &mut Pen<'_>,
                   cells: &[Cell],
                   accents: &[Option<Color>],
                   top: f32,
                   height: f32| {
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
                pen.slant(&rect, colours::BACKGROUND5, RADIUS, SHEAR, true);
                if let Some(accent) = accent {
                    pen.slant_with(&rect, accent, RADIUS, SHEAR, 2.0 * a, None);
                }
                let ink = accent.unwrap_or(colours::text());
                // The texts stand upright where the cell's left edge is at their
                // baselines: the caption's cap under the top padding, the value on the
                // bottom's.
                let edge = |ly: f32| rect.x + (14.0 + lean(ly, height)) * a;
                let caption_size = (cell.caption.layout.font_size() / a).max(1.0);
                let caption_base = 5.0 + 0.74 * caption_size;
                pen.line(
                    &cell.caption,
                    [
                        edge(caption_base),
                        rect.y + caption_base * a - Pen::baseline(&cell.caption),
                    ],
                    accent.unwrap_or(colours::CONTENT1),
                );
                let value_base = height - 8.0;
                let vx = edge(value_base);
                let base = rect.y + value_base * a;
                pen.line(&cell.value, [vx, base - Pen::baseline(&cell.value)], ink);
                if !cell.max.text.is_empty() {
                    pen.line(
                        &cell.max,
                        [
                            vx + cell.value.layout.width() + 3.0 * a,
                            base - 2.0 * a - Pen::baseline(&cell.max),
                        ],
                        ink,
                    );
                }
            }
        };
        let mut y = 0.0;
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
            let shift = lean(y + height / 2.0, h) + h * SHEAR / 2.0;
            let pills: f32 = g.mods[..g.mod_count]
                .iter()
                .map(|l| l.layout.width() / a + 22.0 + 6.0)
                .sum();
            let inner = pills.max(g.mods_caption.layout.width() / a) + 2.0 * 12.0;
            let rect = Rect {
                x: r.x + shift * a,
                y: r.y + y * a,
                width: (inner + height * SHEAR) * a,
                height: height * a,
            };
            pen.slant(&rect, colours::BACKGROUND5, RADIUS, SHEAR, true);
            let edge = |ly: f32| rect.x + (12.0 + height * SHEAR / 2.0 + lean(ly, height)) * a;
            pen.left(
                &g.mods_caption,
                edge(16.0),
                rect.y + 16.0 * a,
                colours::CONTENT1,
            );
            let mid = rect.y + 44.0 * a;
            let mut cx = edge(44.0);
            for i in 0..g.mod_count {
                let line = &g.mods[i];
                let kind = usize::from(g.mod_kinds[i]);
                let w = line.layout.width() + 22.0 * a;
                let pill = Rect {
                    x: cx,
                    y: mid - 13.0 * a,
                    width: w,
                    height: 26.0 * a,
                };
                pen.slant(
                    &pill,
                    crate::mod_sign::plate(pen.theme, kind),
                    crate::mod_sign::radius(26.0),
                    SHEAR,
                    false,
                );
                pen.centred(line, pill.centre(), crate::mod_sign::ink(pen.theme, kind));
                cx += w + 6.0 * a;
            }
        }
    }
}
