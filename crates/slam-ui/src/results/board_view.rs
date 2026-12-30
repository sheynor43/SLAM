//! Draw side of the results screen B (ADR-0248, `results-b.png`). Texts are laid out when
//! the play, its detail or the window changes; while the numbers count up only the counted
//! lines are laid out again, into buffers reserved up front. A steady frame does not
//! allocate once the batches have room.

use std::fmt::Write as _;
use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use slam_render::sprite::Affine;

use super::board::{
    self, BarButton, BoardLayout, Card, Drift, Entrance, HISTOGRAM_BINS, LOCAL_ROWS, MISS_ROWS,
    Part, ResultsDetail, ResultsHeader, statistics_page,
};
use super::images::ImageFrames;
use super::misses::{MissReason, facts};
use super::pen::{Pen, fill_template};
use super::{ResultsData, StatKind, write_accuracy, write_grouped};
use crate::menu::view::{Face, Line, Typesetter};
use crate::theme::{Theme, faded};

/// Bytes reserved in every line.
const CAPACITY: usize = 96;

/// The screen's localised texts. Templates carry [`super::pen::ARG1`] and
/// [`super::pen::ARG2`] where numbers go.
#[derive(Clone, Debug, Default)]
pub struct BoardLabels {
    pub mapped_by: String,
    pub played_by: String,
    pub personal_best: String,
    pub accuracy: String,
    pub max_combo: String,
    pub performance: String,
    pub breakdown: String,
    pub if_fc: String,
    pub aim: String,
    pub speed: String,
    pub accuracy_pp: String,
    pub details: String,
    pub slider_breaks: String,
    pub slider_ends: String,
    pub combo_breaks: String,
    pub keys: String,
    pub aim_error: String,
    pub spinner_speed: String,
    pub judgements: String,
    pub objects: String,
    pub objects_word: String,
    pub miss: String,
    pub max_combo_row: String,
    pub timing: String,
    pub early_axis: String,
    pub late_axis: String,
    pub great_window: String,
    pub average: String,
    pub early_late: String,
    pub unstable_rate: String,
    pub hit_error: String,
    pub drift_late: String,
    pub drift_early: String,
    pub legend_early: String,
    pub legend_late: String,
    pub health: String,
    pub lowest: String,
    pub legend_health: String,
    pub legend_slider_break: String,
    pub misses: String,
    pub browse: String,
    pub local: String,
    pub local_place: String,
    pub back: String,
    pub retry: String,
    pub replay: String,
    pub export: String,
    pub replay_unavailable: String,
    pub no_detail: String,
    pub loading: String,
    /// "ms" after a time.
    pub ms: String,
    /// "r" after a distance in radii.
    pub radii: String,
    /// "rpm" after a spin speed.
    pub rpm: String,
    /// Names of the miss reasons, in [`MissReason::ALL`] order.
    pub reasons: [String; MissReason::COUNT],
    /// The judgements' names, in [`StatKind::ALL`] order: lazer's Argon grid (ADR-0307).
    pub stat_names: [String; StatKind::COUNT],
    /// The Argon grid's mods, the score's tags, and when the play was (ADR-0307).
    pub argon_mods: String,
    pub argon_best: String,
    pub argon_perfect: String,
    pub argon_achieved: String,
}

/// The accuracy, combo and performance tiles: their height in mockup pixels and the room
/// between a tile's label and value, in label sizes.
const TILE_HEIGHT: f32 = 66.0;
const TILE_GAP: f32 = 0.75;

fn line() -> Line {
    Line::with_capacity(CAPACITY, 2)
}

fn lines<const N: usize>() -> [Line; N] {
    std::array::from_fn(|_| line())
}

fn face(size: f32, weight: u16) -> Face {
    Face {
        size,
        weight,
        width: slam_text::NORMAL_WIDTH,
    }
}

fn set(line: &mut Line, text: &str) {
    line.text.clear();
    line.text.push_str(text);
}

/// What moves on the board at a frame (ADR-0249): the bar's hover and press, the miss
/// rows' hover and the late detail's fade.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoardMotion {
    pub bar_hover: [f32; BarButton::COUNT],
    pub bar_press: [f32; BarButton::COUNT],
    pub miss_hover: [f32; super::board::MISS_ROWS],
    pub detail_fade: f32,
    /// How far lazer's statistics page is scrolled in, 0 to 1 (ADR-0313).
    pub scroll: f32,
}

impl Default for BoardMotion {
    fn default() -> BoardMotion {
        BoardMotion {
            bar_hover: [0.0; BarButton::COUNT],
            bar_press: [0.0; BarButton::COUNT],
            miss_hover: [0.0; super::board::MISS_ROWS],
            detail_fade: 1.0,
            scroll: 0.0,
        }
    }
}

/// Texts of a two-part row: a label and a value.
struct Row {
    label: Line,
    value: Line,
}

impl Row {
    fn new() -> Row {
        Row {
            label: line(),
            value: line(),
        }
    }
}

/// The draw side of the screen B.
pub struct BoardView {
    theme: Theme,
    ts: Typesetter,
    labels: BoardLabels,
    /// What the lines hold: the play's id, whether its detail had come, the scale and the
    /// width of the beatmap's texts.
    holds: Option<(u64, usize, u32, [u32; 2])>,
    // Left column.
    title: Line,
    artist: Line,
    version: Line,
    stars: Line,
    star_value: Option<f32>,
    mods: [Line; super::MAX_MODS],
    mod_kinds: [u8; super::MAX_MODS],
    mod_count: usize,
    mapped: Line,
    rank: Line,
    score: Line,
    played: Line,
    best: Line,
    best_diff: Line,
    tiles: [Row; 3],
    combo_of: Line,
    breakdown: Line,
    if_fc: Line,
    pp_rows: [Row; 3],
    pp_share: [f32; 3],
    details: Line,
    detail_rows: [Row; 6],
    // Cards.
    heads: [Line; Card::COUNT],
    corners: [Line; Card::COUNT],
    empty: Line,
    loading: Line,
    donut_count: Line,
    donut_word: Line,
    judgement_rows: [Row; 4],
    judgement_shares: [Line; 4],
    combo_row: Row,
    axis: [Line; 3],
    timing_tiles: [Row; 3],
    legend: [Line; 3],
    health_legend: [Line; 3],
    miss_rows: [[Line; 4]; MISS_ROWS],
    miss_shown: usize,
    browse: Line,
    local_rows: [[Line; 3]; LOCAL_ROWS],
    local_ranks: [Line; LOCAL_ROWS],
    local_shown: usize,
    /// The local row of this play.
    local_current: Option<usize>,
    local_colours: [Color; LOCAL_ROWS],
    buttons: [Line; BarButton::COUNT],
    retry_key: Line,
    notice: Line,
    histogram: [u32; HISTOGRAM_BINS],
    drift: Option<Drift>,
    /// lazer's Argon panels (ADR-0307).
    argon: Box<argon::ArgonLines>,
}

impl std::fmt::Debug for BoardView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BoardView").finish_non_exhaustive()
    }
}

impl BoardView {
    pub fn new(registry: Arc<FontRegistry>, theme: Theme, labels: BoardLabels) -> BoardView {
        BoardView {
            ts: Typesetter::new(registry, theme.font_weight),
            theme,
            labels,
            holds: None,
            title: line(),
            artist: line(),
            version: line(),
            stars: line(),
            star_value: None,
            mods: lines(),
            mod_kinds: [u8::MAX; super::MAX_MODS],
            mod_count: 0,
            mapped: line(),
            rank: line(),
            score: line(),
            played: line(),
            best: line(),
            best_diff: line(),
            tiles: [Row::new(), Row::new(), Row::new()],
            combo_of: line(),
            breakdown: line(),
            if_fc: line(),
            pp_rows: [Row::new(), Row::new(), Row::new()],
            pp_share: [0.0; 3],
            details: line(),
            detail_rows: std::array::from_fn(|_| Row::new()),
            heads: lines(),
            corners: lines(),
            empty: line(),
            loading: line(),
            donut_count: line(),
            donut_word: line(),
            judgement_rows: std::array::from_fn(|_| Row::new()),
            judgement_shares: lines(),
            combo_row: Row::new(),
            axis: lines(),
            timing_tiles: [Row::new(), Row::new(), Row::new()],
            legend: lines(),
            health_legend: lines(),
            miss_rows: std::array::from_fn(|_| lines()),
            miss_shown: 0,
            browse: line(),
            local_rows: std::array::from_fn(|_| lines()),
            local_ranks: lines(),
            local_shown: 0,
            local_current: None,
            local_colours: [Color::WHITE; LOCAL_ROWS],
            buttons: lines(),
            retry_key: line(),
            notice: line(),
            histogram: [0; HISTOGRAM_BINS],
            drift: None,
            argon: Box::new(argon::ArgonLines::new()),
        }
    }

    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.holds = None;
    }

    pub fn set_labels(&mut self, labels: BoardLabels) {
        self.labels = labels;
        self.holds = None;
    }

    /// Asks `glyphs` for every glyph of the screen; how many are not ready yet.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        let rows = self
            .tiles
            .iter()
            .chain(&self.pp_rows)
            .chain(&self.detail_rows)
            .chain(&self.judgement_rows)
            .chain(&self.timing_tiles)
            .chain([&self.combo_row])
            .flat_map(|r| [&r.label, &r.value]);
        [
            &self.title,
            &self.artist,
            &self.version,
            &self.stars,
            &self.mapped,
            &self.rank,
            &self.score,
            &self.played,
            &self.best,
            &self.best_diff,
            &self.combo_of,
            &self.breakdown,
            &self.if_fc,
            &self.details,
            &self.empty,
            &self.loading,
            &self.donut_count,
            &self.donut_word,
            &self.browse,
            &self.retry_key,
            &self.notice,
        ]
        .into_iter()
        .chain(&self.mods)
        .chain(&self.heads)
        .chain(&self.corners)
        .chain(&self.judgement_shares)
        .chain(&self.axis)
        .chain(&self.legend)
        .chain(&self.health_legend)
        .chain(self.miss_rows.iter().flatten())
        .chain(self.local_rows.iter().flatten())
        .chain(&self.local_ranks)
        .chain(&self.buttons)
        .chain(self.argon.all())
        .chain(rows)
        .flat_map(|l| l.layout.glyphs())
        .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
        .count()
    }

    /// Lays out every text of `data`, `header` and `detail` at `scale`.
    pub fn prepare(
        &mut self,
        data: &ResultsData,
        header: &ResultsHeader,
        detail: Option<&ResultsDetail>,
        scale: f32,
        title_box: [f32; 2],
    ) {
        let key = (
            data.id,
            detail.map_or(0, |d| d as *const _ as usize),
            scale.to_bits(),
            title_box.map(f32::to_bits),
        );
        if self.holds == Some(key) {
            return;
        }
        self.holds = Some(key);
        self.fill(data, header, detail);
        self.argon.fill(&self.labels, data, header, detail);
        self.lay_out(scale, title_box, header, data);
        self.argon.lay_out(&mut self.ts, scale, &self.theme);
    }

    fn fill(&mut self, data: &ResultsData, header: &ResultsHeader, detail: Option<&ResultsDetail>) {
        let l = &self.labels;
        let mut buf = String::new();
        let mut num = String::new();
        set(&mut self.title, &header.title);
        set(&mut self.artist, &header.artist);
        set(&mut self.version, &header.version);
        self.stars.text.clear();
        self.star_value = header.stars;
        if let Some(stars) = header.stars {
            crate::song_select::push_stars(&mut self.stars.text, stars);
        }
        self.mod_count = 0;
        for (line, acronym) in self.mods.iter_mut().zip(data.mods.iter()) {
            set(line, acronym.as_str());
            self.mod_count += 1;
        }
        self.mod_kinds = header.mod_kinds;
        if header.mapper.is_empty() {
            self.mapped.text.clear();
        } else {
            fill_template(&mut self.mapped.text, &l.mapped_by, &header.mapper, "");
        }
        set(&mut self.rank, data.rank.letters());
        fill_template(
            &mut self.played.text,
            &l.played_by,
            &header.player,
            &header.date,
        );
        // Personal best.
        self.best.text.clear();
        self.best_diff.text.clear();
        if let Some((best, rank)) = detail.and_then(|d| d.personal_best) {
            num.clear();
            let _ = write_grouped(&mut num, best);
            fill_template(&mut self.best.text, &l.personal_best, &num, rank.letters());
            let diff = data.score - best;
            if diff >= 0 {
                self.best_diff.text.push('+');
            } else {
                self.best_diff.text.push('\u{2212}');
            }
            let _ = write_grouped(&mut self.best_diff.text, diff.abs());
        }
        // Tiles.
        set(&mut self.tiles[0].label, &l.accuracy.to_uppercase());
        set(&mut self.tiles[1].label, &l.max_combo.to_uppercase());
        set(&mut self.tiles[2].label, &l.performance.to_uppercase());
        self.combo_of.text.clear();
        let _ = write!(self.combo_of.text, "/ {}", data.max_combo);
        // The performance breakdown.
        set(&mut self.breakdown, &l.breakdown.to_uppercase());
        self.if_fc.text.clear();
        let pp = detail.and_then(|d| d.performance);
        if let Some(pp) = pp {
            num.clear();
            let _ = write!(num, "{:.0}", pp.full_combo);
            fill_template(&mut self.if_fc.text, &l.if_fc, &num, "");
        }
        let parts = pp.map_or([0.0; 3], |p| [p.aim, p.speed, p.accuracy]);
        let most = parts.iter().copied().fold(0.0, f64::max).max(1e-9);
        for (i, (row, label)) in self
            .pp_rows
            .iter_mut()
            .zip([&l.aim, &l.speed, &l.accuracy_pp])
            .enumerate()
        {
            set(&mut row.label, label);
            row.value.text.clear();
            if pp.is_some() {
                let _ = write!(row.value.text, "{:.1}", parts[i]);
            } else {
                row.value.text.push('\u{2013}');
            }
            self.pp_share[i] = (parts[i] / most) as f32;
        }
        // Details.
        set(&mut self.details, &l.details.to_uppercase());
        let dash = "\u{2013}";
        let names = [
            &l.slider_breaks,
            &l.slider_ends,
            &l.combo_breaks,
            &l.keys,
            &l.aim_error,
            &l.spinner_speed,
        ];
        for (i, (row, name)) in self.detail_rows.iter_mut().zip(names).enumerate() {
            set(&mut row.label, name);
            row.value.text.clear();
            let v = &mut row.value.text;
            match (detail.filter(|d| !d.missing), i) {
                (None, _) => v.push_str(dash),
                (Some(d), 0) => {
                    let _ = write!(v, "{}", d.slider_breaks);
                }
                (Some(d), 1) => {
                    let _ = write!(v, "{}", d.slider_ends_missed);
                }
                (Some(d), 2) => {
                    let _ = write!(v, "{}", d.combo_breaks);
                }
                (Some(d), 3) => {
                    let _ = write!(v, "{} / {}", d.keys[0], d.keys[1]);
                }
                (Some(d), 4) => match d.aim_error {
                    Some(a) => {
                        let _ = write!(v, "{a:.2} {}", l.radii);
                    }
                    None => v.push_str(dash),
                },
                (Some(d), _) => match d.spinner_rpm {
                    Some(r) => {
                        let _ = write!(v, "{r:.0} {}", l.rpm);
                    }
                    None => v.push_str(dash),
                },
            }
        }
        // Card headings and corners.
        let heads = [
            &l.judgements,
            &l.health,
            &l.timing,
            &l.misses,
            &l.hit_error,
            &l.local,
        ];
        for (line, head) in self.heads.iter_mut().zip(heads) {
            set(line, &head.to_uppercase());
        }
        for line in &mut self.corners {
            line.text.clear();
        }
        let judged = [StatKind::Great, StatKind::Ok, StatKind::Meh, StatKind::Miss]
            .map(|k| data.stats[k.index()].value);
        let total: u32 = judged.iter().sum();
        num.clear();
        let _ = write!(num, "{total}");
        fill_template(
            &mut self.corners[Card::Judgements as usize].text,
            &l.objects,
            &num,
            "",
        );
        set(&mut self.donut_count, &num);
        set(&mut self.donut_word, &l.objects_word);
        let shares = board::judgement_shares(judged);
        for (i, (row, share)) in self.judgement_rows.iter_mut().zip(shares).enumerate() {
            set(&mut row.label, ["300", "100", "50", l.miss.as_str()][i]);
            row.value.text.clear();
            let _ = write!(row.value.text, "{}", share.count);
            let pct = &mut self.judgement_shares[i].text;
            pct.clear();
            let _ = write!(pct, "{:.1}%", share.share * 100.0);
        }
        set(&mut self.combo_row.label, &l.max_combo_row);
        self.combo_row.value.text.clear();
        let _ = write!(
            self.combo_row.value.text,
            "{} / {}",
            data.combo, data.max_combo
        );
        set(&mut self.empty, &l.no_detail);
        set(&mut self.loading, &l.loading);
        set(&mut self.notice, &l.replay_unavailable);
        for (line, label) in self
            .buttons
            .iter_mut()
            .zip([&l.back, &l.retry, &l.replay, &l.export])
        {
            set(line, label);
        }
        set(&mut self.retry_key, "`");
        // What the detail adds.
        self.histogram = [0; HISTOGRAM_BINS];
        self.drift = None;
        self.miss_shown = 0;
        self.local_shown = 0;
        self.local_current = None;
        for line in self.axis.iter_mut().chain(&mut self.legend) {
            line.text.clear();
        }
        for row in &mut self.timing_tiles {
            row.label.text.clear();
            row.value.text.clear();
        }
        set(&mut self.browse, &l.browse);
        set(&mut self.health_legend[0], &l.legend_health);
        set(&mut self.health_legend[1], &l.miss.to_lowercase());
        set(&mut self.health_legend[2], &l.legend_slider_break);
        // Local scores.
        if let Some(d) = detail {
            if let Some((place, count)) = d.local_place() {
                fill_template(
                    &mut self.corners[Card::Local as usize].text,
                    &l.local_place,
                    &place.to_string(),
                    &count.to_string(),
                );
            }
            let first = d.local_place().map_or(0, |(place, _)| {
                place.saturating_sub(LOCAL_ROWS).min(place - 1)
            });
            for (i, score) in d.local.iter().skip(first).take(LOCAL_ROWS).enumerate() {
                let row = &mut self.local_rows[i];
                row[0].text.clear();
                let _ = write!(row[0].text, "{}", first + i + 1);
                row[1].text.clear();
                let _ = write_grouped(&mut row[1].text, score.score);
                row[2].text.clear();
                let _ = write_accuracy(&mut row[2].text, score.accuracy);
                if !score.mods.is_empty() {
                    let _ = write!(row[2].text, " \u{b7} {}", score.mods);
                }
                set(&mut self.local_ranks[i], score.rank.letters());
                if score.current {
                    self.local_current = Some(i);
                }
                self.local_colours[i] = board::rank_colour(score.rank, &self.theme);
                self.local_shown += 1;
            }
        }
        let Some(d) = detail.filter(|d| !d.missing) else {
            return;
        };
        let [great, ok, _] = d.hit_windows;
        self.histogram = board::histogram(&d.timings, ok);
        // The timing card.
        if let Some(ur) = d.unstable_rate {
            let _ = write!(self.corners[Card::Timing as usize].text, "UR {ur:.1}");
        }
        num.clear();
        let _ = write!(num, "{ok:.0}");
        fill_template(&mut self.axis[0].text, &l.early_axis, &num, "");
        fill_template(&mut self.axis[2].text, &l.late_axis, &num, "");
        num.clear();
        let _ = write!(num, "{great:.0}");
        fill_template(&mut self.axis[1].text, &l.great_window, &num, "");
        set(&mut self.timing_tiles[0].label, &l.average);
        set(&mut self.timing_tiles[1].label, &l.early_late);
        set(&mut self.timing_tiles[2].label, &l.unstable_rate);
        let dash = "\u{2013}";
        match d.average_error {
            Some(a) => {
                let _ = write!(self.timing_tiles[0].value.text, "{a:+.1} {}", l.ms);
            }
            None => self.timing_tiles[0].value.text.push_str(dash),
        }
        match d.early_late() {
            Some((e, late)) => {
                let _ = write!(self.timing_tiles[1].value.text, "{e} / {late}%");
            }
            None => self.timing_tiles[1].value.text.push_str(dash),
        }
        match d.unstable_rate {
            Some(ur) => {
                let _ = write!(self.timing_tiles[2].value.text, "{ur:.1}");
            }
            None => self.timing_tiles[2].value.text.push_str(dash),
        }
        // The hit error card.
        self.drift = board::drift(&d.timings, d.playable);
        if let Some(drift) = self.drift {
            buf.clear();
            let _ = board::write_clock(&mut buf, drift.from_ms - d.playable[0], false);
            let mut to = String::new();
            let _ = board::write_clock(&mut to, drift.to_ms - d.playable[0], false);
            let template = if drift.late {
                &l.drift_late
            } else {
                &l.drift_early
            };
            fill_template(
                &mut self.corners[Card::HitError as usize].text,
                template,
                &buf,
                &to,
            );
        }
        set(&mut self.legend[0], &l.legend_early);
        set(&mut self.legend[1], &l.legend_late);
        set(&mut self.legend[2], &l.miss.to_lowercase());
        // Health.
        if let Some(low) = d.lowest_health() {
            num.clear();
            let _ = write!(num, "{:.0}", low * 100.0);
            fill_template(
                &mut self.corners[Card::Health as usize].text,
                &l.lowest,
                &num,
                "",
            );
        }
        // Misses.
        let _ = write!(self.corners[Card::Misses as usize].text, "{}", d.miss_count);
        let meh = d.hit_windows[2];
        for (row, miss) in self.miss_rows.iter_mut().zip(&d.misses) {
            let f = facts(miss, meh);
            row[0].text.clear();
            let _ = write!(row[0].text, "{}", self.miss_shown + 1);
            row[1].text.clear();
            let _ = board::write_clock(&mut row[1].text, miss.target_ms, true);
            set(&mut row[2], &l.reasons[f.reason.index()]);
            let out = &mut row[3].text;
            out.clear();
            match f.press_offset {
                Some(o) => {
                    let _ = write!(out, "{:+.0} {}", o, l.ms);
                }
                None => out.push('\u{2013}'),
            }
            if let Some(dist) = f.distance {
                let _ = write!(out, " \u{b7} {dist:.1} {}", l.radii);
            }
            self.miss_shown += 1;
        }
    }

    fn lay_out(
        &mut self,
        s: f32,
        [left_w, left_h]: [f32; 2],
        _header: &ResultsHeader,
        _data: &ResultsData,
    ) {
        let t = self.theme;
        let heavy = 800;
        let bold = 700;
        let semi = 600;
        let regular = t.font_weight;
        macro_rules! face {
            ($line:expr, $size:expr, $weight:expr) => {{
                let f = face(super::board::text($size) * s, $weight);
                self.ts.lay_out_face(&mut $line, f);
            }};
        }
        let artist_face = face(super::board::text(17.0) * s, regular);
        self.ts
            .lay_out_ellipsis(&mut self.artist, artist_face, left_w, 1);
        // The title takes a second line only where the beatmap's part has room for it
        // (ADR-0301): screen B's own has room for one.
        let title_face = face(super::board::text(28.0) * s, bold);
        let room = left_h - left::BEATMAP_FRAME * s - self.artist.layout.height();
        self.ts
            .lay_out_ellipsis(&mut self.title, title_face, left_w, 2);
        if self.title.layout.height() > room + 0.5 {
            self.ts
                .lay_out_ellipsis(&mut self.title, title_face, left_w, 1);
        }
        face!(self.version, 15.0, semi);
        face!(self.stars, 14.0, heavy);
        for i in 0..self.mod_count {
            face!(self.mods[i], 13.0, heavy);
        }
        face!(self.mapped, 13.5, regular);
        face!(self.rank, 92.0, heavy);
        face!(self.score, 52.0, bold);
        face!(self.played, 14.0, regular);
        face!(self.best, 14.0, regular);
        face!(self.best_diff, 14.0, semi);
        for row in &mut self.tiles {
            // Caps labels keep the mockup's size, as the settings' badges.
            let f = face(12.0 * s, bold);
            self.ts.lay_out_face(&mut row.label, f);
            let f = face(super::board::text(22.0) * s, bold);
            self.ts.lay_out_face(&mut row.value, f);
        }
        face!(self.combo_of, 13.0, semi);
        face!(self.breakdown, 13.0, bold);
        face!(self.if_fc, 14.0, semi);
        face!(self.details, 13.0, bold);
        for row in self.pp_rows.iter_mut().chain(&mut self.detail_rows) {
            let f = face(super::board::text(14.0) * s, semi);
            self.ts.lay_out_face(&mut row.label, f);
            let f = face(super::board::text(14.0) * s, bold);
            self.ts.lay_out_face(&mut row.value, f);
        }
        for row in &mut self.detail_rows {
            let f = face(super::board::text(13.5) * s, regular);
            self.ts.lay_out_face(&mut row.label, f);
        }
        for line in &mut self.heads {
            let f = face(super::board::text(13.0) * s, bold);
            self.ts.lay_out_face(line, f);
        }
        for line in &mut self.corners {
            let f = face(super::board::text(14.0) * s, semi);
            self.ts.lay_out_face(line, f);
        }
        let empty_face = face(super::board::text(14.0) * s, regular);
        self.ts
            .lay_out_centred(&mut self.empty, empty_face, 420.0 * s, 3);
        face!(self.loading, 14.0, regular);
        face!(self.donut_count, 34.0, bold);
        face!(self.donut_word, 14.0, regular);
        for row in self.judgement_rows.iter_mut().chain([&mut self.combo_row]) {
            let f = face(super::board::text(15.0) * s, heavy);
            self.ts.lay_out_face(&mut row.label, f);
            let f = face(super::board::text(15.0) * s, bold);
            self.ts.lay_out_face(&mut row.value, f);
        }
        let f = face(super::board::text(15.0) * s, semi);
        self.ts.lay_out_face(&mut self.combo_row.label, f);
        for line in &mut self.judgement_shares {
            let f = face(super::board::text(13.0) * s, regular);
            self.ts.lay_out_face(line, f);
        }
        for line in self
            .axis
            .iter_mut()
            .chain(&mut self.legend)
            .chain(&mut self.health_legend)
        {
            let f = face(super::board::text(12.5) * s, regular);
            self.ts.lay_out_face(line, f);
        }
        for row in &mut self.timing_tiles {
            let f = face(super::board::text(12.0) * s, regular);
            self.ts.lay_out_face(&mut row.label, f);
            let f = face(super::board::text(17.0) * s, bold);
            self.ts.lay_out_face(&mut row.value, f);
        }
        for row in &mut self.miss_rows {
            for (i, line) in row.iter_mut().enumerate() {
                let (size, weight) = match i {
                    0 => (14.0, bold),
                    1 => (14.0, regular),
                    2 => (14.0, semi),
                    _ => (13.0, regular),
                };
                let f = face(super::board::text(size) * s, weight);
                self.ts.lay_out_face(line, f);
            }
        }
        face!(self.browse, 15.0, semi);
        for (row, rank) in self.local_rows.iter_mut().zip(&mut self.local_ranks) {
            for (i, line) in row.iter_mut().enumerate() {
                let (size, weight) = match i {
                    0 => (14.5, bold),
                    1 => (14.5, bold),
                    _ => (13.0, regular),
                };
                let f = face(super::board::text(size) * s, weight);
                self.ts.lay_out_face(line, f);
            }
            let f = face(super::board::text(17.0) * s, heavy);
            self.ts.lay_out_face(rank, f);
        }
        // The bar's labels are the song select footer's (ADR-0249).
        // The theme's footer size is in 768-high units: the board works in 1080p pixels.
        let footer =
            self.theme.song_mock.button_font * 1080.0 / 768.0 * crate::theme::SONG_SELECT_SCALE;
        for line in &mut self.buttons {
            let f = face(footer * s, semi);
            self.ts.lay_out_face(line, f);
        }
        let f = face(12.5 * s, regular);
        self.ts.lay_out_face(&mut self.retry_key, f);
        face!(self.notice, 13.5, semi);
    }

    /// Lays the counting numbers out at `fill` of their final values.
    fn count(&mut self, data: &ResultsData, detail: Option<&ResultsDetail>, fill: f32, s: f32) {
        let fill = f64::from(fill);
        self.score.text.clear();
        let _ = write_grouped(
            &mut self.score.text,
            (data.score as f64 * fill).round() as i64,
        );
        let f = face(super::board::text(52.0) * s, 700);
        self.ts.lay_out_face(&mut self.score, f);
        let values = &mut self.tiles;
        values[0].value.text.clear();
        let _ = write_accuracy(&mut values[0].value.text, data.accuracy * fill);
        values[1].value.text.clear();
        let _ = write!(
            values[1].value.text,
            "{}x",
            (f64::from(data.combo) * fill).round() as u32
        );
        values[2].value.text.clear();
        match detail.and_then(|d| d.performance) {
            Some(pp) => {
                let _ = write!(values[2].value.text, "{:.0}pp", pp.total * fill);
            }
            None => values[2].value.text.push('\u{2013}'),
        }
        for row in &mut self.tiles {
            let f = face(super::board::text(22.0) * s, 700);
            self.ts.lay_out_face(&mut row.value, f);
        }
    }

    /// Writes the screen. `detail` is `None` until the application has built it. Each part
    /// of `layout` draws in its own pixels and is then moved into place by its map, after
    /// its entrance's shift (ADR-0301).
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        white: AtlasRegion,
        layout: &BoardLayout,
        data: &ResultsData,
        header: &ResultsHeader,
        detail: Option<&ResultsDetail>,
        entrance: &Entrance,
        motion: &BoardMotion,
        notice: f32,
        opacity: f32,
        stage: crate::screen::Stage,
        images: &ImageFrames,
    ) {
        use crate::choreography::{ResultsPart, results_part};
        let s = layout.scale;
        let beatmap = layout.find(Part::Beatmap).map_or([0.0; 2], |p| p.size);
        self.prepare(data, header, detail, s, left::title_box(beatmap, s));
        self.count(data, detail, entrance.fill, s);
        self.argon.count(&mut self.ts, data, entrance.fill, s);
        let theme = self.theme;
        let mut pen = Pen {
            shapes,
            text,
            glyphs,
            white,
            theme: &theme,
            s,
            alpha: opacity,
            clip: None,
        };
        let pane = faded(theme.bg[0], 0.9);
        let window = layout.size;
        // The rank's blow nudges the panels; the bar at the window's edge stays (ADR-0297).
        let nudge = entrance
            .rank
            .shake(data.rank, theme.animations)
            .map(|d| d * s);
        let left = results_part(stage, ResultsPart::Left, Card::COUNT);
        let scrolled = layout.scrolled(motion.scroll);
        let push_images = |pen: &mut Pen<'_>, before: usize| {
            for image in layout.images().filter(|i| i.before == before) {
                let Some(frame) = images.get(image.element) else {
                    continue;
                };
                let alpha = opacity * image.alpha * left.opacity;
                if alpha <= 0.0 {
                    continue;
                }
                let (own, map) = layout.image_place(image, frame.size, theme.ui_scale);
                let first = (pen.shapes.len(), pen.text.len());
                pen.alpha = alpha;
                let rect = crate::menu::Rect {
                    x: 0.0,
                    y: 0.0,
                    width: own[0],
                    height: own[1],
                };
                pen.image(
                    &rect,
                    frame.texture,
                    frame.uv,
                    slam_render::Color::WHITE,
                    0.0,
                );
                let shift = Affine::about(
                    [0.0, 0.0],
                    1.0,
                    0.0,
                    [left.dx * window[0], left.dy * window[1] - scrolled],
                );
                let map = shift.then_after(&map);
                pen.shapes.grade_from(first.0, &image.grade);
                pen.text.grade_from(first.1, &image.grade);
                pen.shapes.transform_from(first.0, &map, [1.0; 4]);
                pen.text.transform_from(first.1, &map, [1.0; 4]);
            }
        };
        // lazer's statistics page under its results (ADR-0313): the screen scrolls up by
        // as much as the room between its toolbar and its footer, the page comes up after
        // it, and the footer stays.
        if layout.lazer && motion.scroll > 0.0 {
            let page_top = layout.page_top(motion.scroll);
            let left_in = results_part(stage, ResultsPart::Left, Card::COUNT);
            pen.alpha = opacity * left_in.opacity;
            let items = statistics_page(window[0], s);
            self.push_page(&mut pen, &items, [0.0, page_top], data, detail, entrance, motion);
        }
        for (index, placed) in layout.parts().iter().enumerate() {
            push_images(&mut pen, index);
            let own = placed.own();
            // How the part comes in and goes: the left column on its own, the cards one after
            // another rising, the bar (ADR-0248, ADR-0249).
            let (away, rise, shown, nudged) = match placed.part {
                Part::Card(card) => {
                    let (below, shown) = entrance.card(card);
                    let away = results_part(stage, ResultsPart::Card(card as usize), Card::COUNT);
                    (away, below * 0.25 * own.height, shown, true)
                }
                Part::Footer => (
                    results_part(stage, ResultsPart::Bar, Card::COUNT),
                    0.0,
                    1.0,
                    false,
                ),
                _ => (
                    results_part(stage, ResultsPart::Left, Card::COUNT),
                    0.0,
                    1.0,
                    true,
                ),
            };
            let alpha = opacity * placed.alpha * shown * away.opacity;
            if alpha <= 0.0 {
                continue;
            }
            let first = (pen.shapes.len(), pen.text.len());
            let noted = super::pen::audit::len();
            pen.alpha = alpha;
            if placed.card {
                pen.panel(&own, pane, 18.0);
            }
            match placed.part {
                Part::Panel => {}
                Part::Beatmap => self.push_beatmap(&mut pen, &own),
                Part::Accuracy => self.push_accuracy(&mut pen, &own, data, detail, entrance),
                Part::Tiles => self.push_tiles(&mut pen, &own),
                Part::Pp => self.push_pp(&mut pen, &own, entrance),
                Part::Details => self.push_details(&mut pen, &own),
                Part::Card(card) => self.push_card(&mut pen, card, &own, data, detail, motion),
                Part::Footer => {
                    self.push_bar(&mut pen, placed.size, detail, motion, notice, layout.lazer)
                }
                Part::Argon(panel) => self.push_argon(&mut pen, panel, &own, data, entrance),
            }
            let [nx, mut ny] = if nudged { nudge } else { [0.0, 0.0] };
            if placed.part != Part::Footer {
                ny -= scrolled;
            }
            let shift = Affine::about(
                [0.0, 0.0],
                1.0,
                0.0,
                [away.dx * window[0] + nx, away.dy * window[1] + ny],
            );
            let lift = Affine::about([0.0, 0.0], 1.0, 0.0, [0.0, rise]);
            let map = shift.then_after(&placed.map.then_after(&lift));
            // The element's own colours (ADR-0313).
            pen.shapes.grade_from(first.0, &placed.grade);
            pen.text.grade_from(first.1, &placed.grade);
            pen.shapes.transform_from(first.0, &map, [1.0; 4]);
            pen.text.transform_from(first.1, &map, [1.0; 4]);
            super::pen::audit::place_from(noted, &map);
        }
        push_images(&mut pen, layout.parts().len());
    }
}

impl BoardView {
    /// Draws `items`, parts of SLAM's screen at their places in a page whose top left is
    /// `origin` in the window, each on its card: lazer's statistics page and stable's
    /// statistics under its details (ADR-0313). The performance's card holds the details
    /// under it, as on screen B's left.
    #[allow(clippy::too_many_arguments)]
    fn push_page(
        &self,
        pen: &mut Pen<'_>,
        items: &[(Part, crate::menu::Rect)],
        origin: [f32; 2],
        data: &ResultsData,
        detail: Option<&ResultsDetail>,
        entrance: &Entrance,
        motion: &BoardMotion,
    ) {
        let s = pen.s;
        let pane = faded(pen.theme.bg[0], 0.9);
        for &(part, own) in items {
            let first = (pen.shapes.len(), pen.text.len());
            let noted = super::pen::audit::len();
            let local = crate::menu::Rect {
                x: 0.0,
                y: 0.0,
                ..own
            };
            match part {
                Part::Pp => {
                    let inset = super::parts::PAGE_INSET * s;
                    let details = Part::Details.mockup_size()[1] * s;
                    let card = crate::menu::Rect {
                        y: -inset,
                        height: inset + local.height + details,
                        ..local
                    };
                    pen.panel(&card, pane, 18.0);
                }
                Part::Details => {}
                _ => pen.panel(&local, pane, 18.0),
            }
            match part {
                Part::Pp => self.push_pp(pen, &local, entrance),
                Part::Details => self.push_details(pen, &local),
                Part::Card(card) => self.push_card(pen, card, &local, data, detail, motion),
                _ => {}
            }
            let map = Affine::about(
                [0.0, 0.0],
                1.0,
                0.0,
                [origin[0] + own.x, origin[1] + own.y],
            );
            pen.shapes.transform_from(first.0, &map, [1.0; 4]);
            pen.text.transform_from(first.1, &map, [1.0; 4]);
            super::pen::audit::place_from(noted, &map);
        }
    }

    /// Stable's statistics under its details (ADR-0313): `items` of screen B, at `s` pixels
    /// per mockup pixel, from `origin` in the window, at `opacity`. Allocation-free once the
    /// data's texts are laid out.
    #[allow(clippy::too_many_arguments)]
    pub fn push_statistics(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        white: AtlasRegion,
        data: &ResultsData,
        detail: Option<&ResultsDetail>,
        s: f32,
        origin: [f32; 2],
        items: &[(Part, crate::menu::Rect)],
        opacity: f32,
    ) {
        if opacity <= 0.0 {
            return;
        }
        self.prepare(data, &data.header, detail, s, left::title_box([0.0; 2], s));
        self.count(data, detail, 1.0, s);
        let theme = self.theme;
        let mut pen = Pen {
            shapes,
            text,
            glyphs,
            white,
            theme: &theme,
            s,
            alpha: opacity,
            clip: None,
        };
        let motion = BoardMotion::default();
        self.push_page(&mut pen, items, origin, data, detail, &Entrance::DONE, &motion);
    }
}

mod argon;
mod bar;
mod cards;
mod left;

#[cfg(test)]
mod tile_tests {
    use super::*;
    use crate::menu::Rect;
    use crate::results::pen::pair_baselines;

    #[test]
    fn a_tiles_label_stands_clear_of_its_value_with_equal_padding() {
        // 1080p: the label is 12 px, the value 22 mockup pixels at the screen's text scale.
        let (label, value) = (12.0, super::super::board::text(22.0));
        let tile = Rect {
            x: 0.0,
            y: 100.0,
            width: 180.0,
            height: TILE_HEIGHT,
        };
        let [top, bottom] = pair_baselines(&tile, label, value, TILE_GAP);
        let gap = bottom - 0.72 * value - top;
        assert!(gap >= 6.0, "{gap}");
        let above = top - 0.72 * label - tile.y;
        let below = tile.y + tile.height - bottom;
        assert!(
            (above - below).abs() < 0.01 && above >= 12.0,
            "{above} {below}"
        );
    }
}
