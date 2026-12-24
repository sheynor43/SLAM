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

use super::board::{
    self, BarButton, BoardLayout, Card, Drift, Entrance, HISTOGRAM_BINS, LOCAL_ROWS, MISS_ROWS,
    ResultsDetail, ResultsHeader,
};
use super::misses::{MissReason, facts};
use super::pen::{Pen, fill_template};
use super::{ResultsData, StatKind, write_accuracy, write_grouped};
use crate::menu::Rect;
use crate::menu::view::{Face, Line, Typesetter};
use crate::settings_screen::icons::Icon;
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
}

impl Default for BoardMotion {
    fn default() -> BoardMotion {
        BoardMotion {
            bar_hover: [0.0; BarButton::COUNT],
            bar_press: [0.0; BarButton::COUNT],
            miss_hover: [0.0; super::board::MISS_ROWS],
            detail_fade: 1.0,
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
    /// What the lines hold: the play's id, whether its detail had come, the scale.
    holds: Option<(u64, usize, u32)>,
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
    ) {
        let key = (
            data.id,
            detail.map_or(0, |d| d as *const _ as usize),
            scale.to_bits(),
        );
        if self.holds == Some(key) {
            return;
        }
        self.holds = Some(key);
        self.fill(data, header, detail);
        self.lay_out(scale, header, data);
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

    fn lay_out(&mut self, s: f32, _header: &ResultsHeader, _data: &ResultsData) {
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
        let left_w = 556.0 * s;
        let title_face = face(super::board::text(28.0) * s, bold);
        self.ts
            .lay_out_ellipsis(&mut self.title, title_face, left_w, 2);
        let artist_face = face(super::board::text(17.0) * s, regular);
        self.ts
            .lay_out_ellipsis(&mut self.artist, artist_face, left_w, 1);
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
        let footer = self.theme.song_mock.button_font * 1080.0 / 768.0;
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

    /// Writes the screen. `detail` is `None` until the application has built it.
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
    ) {
        use crate::choreography::{ResultsPart, results_part};
        let s = layout.scale;
        self.prepare(data, header, detail, s);
        self.count(data, detail, entrance.fill, s);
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
        // The window, for the storyboards' shifts.
        let window = [layout.bar.width, layout.bar.y + layout.bar.height];
        let shift = |pen: &mut Pen<'_>, first: (usize, usize), dx: f32, dy: f32| {
            if dx != 0.0 || dy != 0.0 {
                let map = slam_render::sprite::Affine::about([0.0, 0.0], 1.0, 0.0, [dx, dy]);
                pen.shapes.transform_from(first.0, &map, [1.0; 4]);
                pen.text.transform_from(first.1, &map, [1.0; 4]);
            }
        };
        // The left column slides in and out on its own (ADR-0249).
        let left = results_part(stage, ResultsPart::Left, Card::COUNT);
        if left.opacity > 0.0 {
            let first = (pen.shapes.len(), pen.text.len());
            pen.alpha = opacity * left.opacity;
            pen.panel(&layout.left, pane, 18.0);
            self.push_left(&mut pen, layout, data, detail, entrance);
            shift(&mut pen, first, left.dx * window[0], left.dy * window[1]);
        }
        // The cards rise one after another, and leave the other way round.
        for (i, card) in Card::ALL.into_iter().enumerate() {
            let (below, shown) = entrance.card(card);
            let away = results_part(stage, ResultsPart::Card(i), Card::COUNT);
            if shown <= 0.0 || away.opacity <= 0.0 {
                continue;
            }
            let r = layout.card(card);
            let lift = below * 0.25 * r.height;
            let first = (pen.shapes.len(), pen.text.len());
            pen.alpha = opacity * shown * away.opacity;
            pen.panel(&r, pane, 18.0);
            self.push_card(&mut pen, card, &r, data, detail, motion, layout);
            shift(
                &mut pen,
                first,
                away.dx * window[0],
                lift + away.dy * window[1],
            );
        }
        let bar = results_part(stage, ResultsPart::Bar, Card::COUNT);
        if bar.opacity > 0.0 {
            let first = (pen.shapes.len(), pen.text.len());
            pen.alpha = opacity * bar.opacity;
            self.push_bar(&mut pen, layout, detail, motion, notice);
            shift(&mut pen, first, bar.dx * window[0], bar.dy * window[1]);
        }
    }

    fn push_left(
        &self,
        pen: &mut Pen<'_>,
        layout: &BoardLayout,
        data: &ResultsData,
        detail: Option<&ResultsDetail>,
        entrance: &Entrance,
    ) {
        let s = pen.s;
        let t = *pen.theme;
        let r = layout.left;
        let x0 = r.x + 22.0 * s;
        let x1 = r.x + r.width - 22.0 * s;
        let dim = faded(t.text, 0.68);
        let dimmer = faded(t.text, 0.48);
        let mut y = r.y + 18.0 * s;
        pen.line(&self.title, [x0, y], t.text);
        y += self.title.layout.height();
        pen.line(&self.artist, [x0, y], dim);
        y += self.artist.layout.height() + 10.0 * s;
        // Stars, difficulty, mods; the mapper at the right.
        let row_h = 28.0 * s;
        let mid = y + row_h / 2.0;
        let mut x = x0;
        if let Some(stars) = self.star_value {
            // The song select's pill, in the theme's reference units.
            let ps = s * 1080.0 / t.reference_height.max(1.0);
            let shapes = std::cell::RefCell::new(&mut *pen.shapes);
            let texts = std::cell::RefCell::new((&mut *pen.text, &mut *pen.glyphs));
            let alpha = pen.alpha;
            crate::song_select::info_panel::push_star_pill(
                &mut |rect: &Rect, colour, look| {
                    crate::widgets::draw(
                        &mut shapes.borrow_mut(),
                        pen.white,
                        rect,
                        faded(colour, alpha),
                        look,
                        &t,
                        ps,
                    );
                },
                &mut |line: &Line, lx: f32, cy: f32, colour| {
                    let (text, glyphs) = &mut *texts.borrow_mut();
                    crate::text::push_text(
                        text,
                        &line.layout,
                        [lx, cy - line.layout.height() / 2.0],
                        faded(colour, alpha),
                        glyphs,
                        &t,
                    );
                },
                &self.stars,
                stars,
                &t,
                ps,
                x,
                mid,
            );
            x += crate::song_select::info_panel::star_pill_width(&self.stars, &t, ps) + 10.0 * s;
        }
        pen.left(&self.version, x, mid, t.text);
        // Without a name the chips start at the column's edge, as the ring under them.
        if !self.version.text.is_empty() {
            x += self.version.layout.width() + 10.0 * s;
        }
        for i in 0..self.mod_count {
            let line = &self.mods[i];
            let w = line.layout.width() + 22.0 * s;
            let kind = usize::from(self.mod_kinds[i]);
            let tint = crate::mod_sign::ink(&t, kind);
            let pill = Rect {
                x,
                y: mid - 15.0 * s,
                width: w,
                height: 30.0 * s,
            };
            pen.rect(
                &pill,
                crate::mod_sign::plate(&t, kind),
                crate::mod_sign::radius(30.0),
            );
            pen.centred(line, pill.centre(), tint);
            x += w + 8.0 * s;
        }
        if !self.mapped.text.is_empty() && x1 - x > self.mapped.layout.width() + 8.0 * s {
            pen.right(&self.mapped, x1, mid, dim);
        }
        y += row_h + 18.0 * s;
        // The ring with the rank, the score at its right.
        let ring = 210.0 * s;
        let centre = [x0 + ring / 2.0, y + ring / 2.0];
        let stroke = 14.0 * s;
        let radius = ring / 2.0 - stroke / 2.0;
        pen.ring(centre, ring / 2.0, stroke, faded(t.bg[3], 0.9));
        for tick in board::RANK_TICKS {
            let turn = tick as f32;
            let angle = std::f32::consts::TAU * turn;
            let (sin, cos) = angle.sin_cos();
            let inner = radius + stroke * 0.7;
            let outer = radius + stroke * 1.15;
            pen.segment(
                [centre[0] + inner * sin, centre[1] - inner * cos],
                [centre[0] + outer * sin, centre[1] - outer * cos],
                2.0 * s,
                faded(t.text, 0.45),
            );
        }
        let shown = data.accuracy * f64::from(entrance.fill);
        let colour = board::ring_colour(shown, entrance.fill, data.rank, &t);
        if shown > 0.0 {
            pen.glow(
                centre,
                radius,
                14.0 * s,
                faded(colour, 0.25 * entrance.fill),
            );
            pen.arc(centre, radius, stroke, 0.0, shown as f32, colour, true);
        }
        if entrance.rank > 0.0 {
            let drop = 1.0 + 0.6 * (1.0 - crate::anim::ease_out_back(entrance.rank));
            let letter = board::rank_colour(data.rank, &t);
            let alpha = pen.alpha;
            pen.alpha = alpha * entrance.rank.min(1.0);
            let first = (pen.shapes.len(), pen.text.len());
            pen.centred(&self.rank, centre, letter);
            if drop != 1.0 {
                let map = slam_render::sprite::Affine::about(centre, drop, 0.0, [0.0, 0.0]);
                pen.shapes.transform_from(first.0, &map, [1.0; 4]);
                pen.text.transform_from(first.1, &map, [1.0; 4]);
            }
            pen.alpha = alpha;
            if entrance.flash > 0.0 {
                pen.glow(
                    centre,
                    radius,
                    40.0 * s * entrance.flash,
                    faded(letter, 0.5 * entrance.flash),
                );
            }
        }
        let sx = x0 + ring + 24.0 * s;
        let mut sy = centre[1] - 50.0 * s;
        pen.line(&self.score, [sx, sy], t.text);
        sy += self.score.layout.height() + 8.0 * s;
        pen.line(&self.played, [sx, sy], dim);
        sy += self.played.layout.height() + 8.0 * s;
        if !self.best.text.is_empty() {
            pen.line(&self.best, [sx, sy], dim);
            let diff = if data.score >= detail.and_then(|d| d.personal_best).map_or(0, |b| b.0) {
                board::OK
            } else {
                board::MISS
            };
            pen.line(
                &self.best_diff,
                [sx + self.best.layout.width() + 8.0 * s, sy],
                diff,
            );
        }
        y += ring + 18.0 * s;
        // Tiles.
        let gap = 10.0 * s;
        let tile_w = (x1 - x0 - 2.0 * gap) / 3.0;
        let tile_h = TILE_HEIGHT * s;
        for (i, row) in self.tiles.iter().enumerate() {
            let tile = Rect {
                x: x0 + i as f32 * (tile_w + gap),
                y,
                width: tile_w,
                height: tile_h,
            };
            pen.rect(&tile, t.bg[2], 12.0);
            let base = pen.pair_spaced(
                &tile,
                tile.x + 12.0 * s,
                (&row.label, dim),
                (&row.value, t.text),
                TILE_GAP,
            );
            if i == 1 {
                let vx = tile.x + 12.0 * s + row.value.layout.width() + 5.0 * s;
                pen.line(
                    &self.combo_of,
                    [vx, base - Pen::baseline(&self.combo_of)],
                    dim,
                );
            }
        }
        y += tile_h + 22.0 * s;
        // The performance breakdown.
        pen.left(&self.breakdown, x0, y + 8.0 * s, dim);
        pen.right(&self.if_fc, x1, y + 8.0 * s, t.text);
        y += 30.0 * s;
        // The bars start after the widest label.
        let label_w = self
            .pp_rows
            .iter()
            .map(|r| r.label.layout.width())
            .fold(0.0, f32::max)
            + 16.0 * s;
        let value_w = 54.0 * s;
        for (row, share) in self.pp_rows.iter().zip(self.pp_share) {
            let cy = y + 9.0 * s;
            pen.left(&row.label, x0, cy, dim);
            let track = Rect {
                x: x0 + label_w,
                y: cy - 4.0 * s,
                width: x1 - x0 - label_w - value_w - 12.0 * s,
                height: 8.0 * s,
            };
            pen.rect(&track, t.bg[3], 4.0);
            let filled = share * entrance.fill;
            pen.rect(
                &Rect {
                    width: track.width * filled,
                    ..track
                },
                t.primary,
                4.0,
            );
            pen.right(&row.value, x1, cy, t.text);
            y += 27.0 * s;
        }
        y += 14.0 * s;
        pen.left(&self.details, x0, y + 8.0 * s, dim);
        y += 30.0 * s;
        let half = (x1 - x0 - 14.0 * s) / 2.0;
        for (i, row) in self.detail_rows.iter().enumerate() {
            let col = i % 2;
            let cy = y + (i / 2) as f32 * 25.0 * s + 8.0 * s;
            let lx = x0 + col as f32 * (half + 14.0 * s);
            pen.left(&row.label, lx, cy, dim);
            pen.right(&row.value, lx + half, cy, t.text);
        }
        let _ = dimmer;
    }

    #[allow(clippy::too_many_arguments)]
    fn push_card(
        &self,
        pen: &mut Pen<'_>,
        card: Card,
        r: &Rect,
        data: &ResultsData,
        detail: Option<&ResultsDetail>,
        motion: &BoardMotion,
        layout: &BoardLayout,
    ) {
        let s = pen.s;
        let t = *pen.theme;
        let dim = faded(t.text, 0.68);
        let x0 = r.x + 22.0 * s;
        let x1 = r.x + r.width - 22.0 * s;
        let head_y = r.y + 26.0 * s;
        pen.left(&self.heads[card as usize], x0, head_y, dim);
        pen.right(&self.corners[card as usize], x1, head_y, t.text);
        let body = Rect {
            x: x0,
            y: r.y + 44.0 * s,
            width: x1 - x0,
            height: r.height - 62.0 * s,
        };
        if card == Card::Judgements {
            self.push_judgements(pen, &body, data);
            return;
        }
        let d = match detail {
            None => {
                pen.centred(&self.loading, body.centre(), dim);
                return;
            }
            Some(d) if d.missing && card != Card::Local => {
                pen.centred(&self.empty, body.centre(), dim);
                return;
            }
            Some(d) => d,
        };
        // A detail that came after the screen fades in (ADR-0249).
        let alpha = pen.alpha;
        pen.alpha = alpha * motion.detail_fade;
        match card {
            Card::Judgements => {}
            Card::Timing => self.push_timing(pen, &body, d),
            Card::HitError => self.push_hit_error(pen, &body, d),
            Card::Health => self.push_health(pen, &body, d),
            Card::Misses => self.push_misses(pen, &body, d, &motion.miss_hover, layout),
            Card::Local => self.push_local(pen, &body),
        }
        pen.alpha = alpha;
    }

    fn push_judgements(&self, pen: &mut Pen<'_>, body: &Rect, data: &ResultsData) {
        let s = pen.s;
        let t = *pen.theme;
        let dim = faded(t.text, 0.68);
        let size = (180.0 * s).min(body.height - 8.0 * s);
        let centre = [body.x + 8.0 * s + size / 2.0, body.y + body.height / 2.0];
        let stroke = 22.0 * s;
        let radius = size / 2.0 - stroke / 2.0;
        let counts = [StatKind::Great, StatKind::Ok, StatKind::Meh, StatKind::Miss]
            .map(|k| data.stats[k.index()].value);
        let shares = board::judgement_shares(counts);
        let colours = [board::GREAT, board::OK, board::MEH, board::MISS];
        pen.ring(centre, size / 2.0, stroke, faded(t.bg[3], 0.6));
        let gap = 0.004;
        let mut from = 0.0;
        for (share, colour) in shares.iter().zip(colours) {
            if share.share <= 0.0 {
                continue;
            }
            let to = from + share.share;
            let pad = if share.share > 2.0 * gap { gap } else { 0.0 };
            pen.arc(centre, radius, stroke, from + pad, to - pad, colour, false);
            from = to;
        }
        pen.centred(&self.donut_count, [centre[0], centre[1] - 8.0 * s], t.text);
        pen.centred(&self.donut_word, [centre[0], centre[1] + 20.0 * s], dim);
        // The legend.
        let lx = centre[0] + size / 2.0 + 24.0 * s;
        let rx = body.x + body.width;
        let widest = self
            .judgement_rows
            .iter()
            .map(|r| r.label.layout.width())
            .fold(0.0, f32::max);
        let share_x = lx + 22.0 * s + (64.0 * s).max(widest + 12.0 * s);
        let mut y = body.y + 12.0 * s;
        for (i, row) in self.judgement_rows.iter().enumerate() {
            let cy = y + 10.0 * s;
            pen.rect(
                &Rect {
                    x: lx,
                    y: cy - 6.0 * s,
                    width: 12.0 * s,
                    height: 12.0 * s,
                },
                colours[i],
                3.0,
            );
            pen.left(&row.label, lx + 22.0 * s, cy, colours[i]);
            pen.left(&self.judgement_shares[i], share_x, cy, dim);
            pen.right(&row.value, rx, cy, t.text);
            y += 29.0 * s;
        }
        pen.rect(
            &Rect {
                x: lx,
                y: y + 4.0 * s,
                width: rx - lx,
                height: s.max(1.0),
            },
            t.bg[3],
            0.0,
        );
        let cy = y + 26.0 * s;
        pen.left(&self.combo_row.label, lx + 22.0 * s, cy, dim);
        pen.right(&self.combo_row.value, rx, cy, t.text);
    }

    fn push_timing(&self, pen: &mut Pen<'_>, body: &Rect, d: &ResultsDetail) {
        let s = pen.s;
        let t = *pen.theme;
        let dimmer = faded(t.text, 0.48);
        let hist = Rect {
            height: 118.0 * s,
            ..*body
        };
        let most = self.histogram.iter().copied().max().unwrap_or(0).max(1);
        let gap = 3.0 * s;
        let bar_w = (hist.width - gap * (HISTOGRAM_BINS - 1) as f32) / HISTOGRAM_BINS as f32;
        for (i, count) in self.histogram.iter().enumerate() {
            let h = hist.height * *count as f32 / most as f32;
            if h <= 0.0 {
                continue;
            }
            let bar = Rect {
                x: hist.x + i as f32 * (bar_w + gap),
                y: hist.y + hist.height - h,
                width: bar_w,
                height: h,
            };
            pen.rect(&bar, t.primary, 3.0);
        }
        let [great, ok, _] = d.hit_windows;
        if ok > 0.0 {
            for w in [-great, great] {
                let x = hist.x + ((w + ok) / (2.0 * ok)) as f32 * hist.width;
                pen.dashed(
                    x,
                    hist.y - 4.0 * s,
                    hist.y + hist.height + 4.0 * s,
                    faded(t.text, 0.3),
                );
            }
            let zero = hist.x + hist.width / 2.0;
            pen.rect(
                &Rect {
                    x: zero - s,
                    y: hist.y - 6.0 * s,
                    width: 2.0 * s,
                    height: hist.height + 12.0 * s,
                },
                faded(t.text, 0.55),
                0.0,
            );
        }
        let ay = hist.y + hist.height + 12.0 * s;
        pen.left(&self.axis[0], hist.x, ay, dimmer);
        pen.centred(&self.axis[1], [hist.x + hist.width / 2.0, ay], dimmer);
        pen.right(&self.axis[2], hist.x + hist.width, ay, dimmer);
        let gap = 10.0 * s;
        let tile_w = (body.width - 2.0 * gap) / 3.0;
        let ty = ay + 16.0 * s;
        for (i, row) in self.timing_tiles.iter().enumerate() {
            let tile = Rect {
                x: body.x + i as f32 * (tile_w + gap),
                y: ty,
                width: tile_w,
                height: 52.0 * s,
            };
            pen.rect(&tile, t.bg[2], 10.0);
            pen.pair(
                &tile,
                tile.x + 11.0 * s,
                (&row.label, faded(t.text, 0.68)),
                (&row.value, t.text),
            );
        }
    }

    fn push_hit_error(&self, pen: &mut Pen<'_>, body: &Rect, d: &ResultsDetail) {
        let s = pen.s;
        let t = *pen.theme;
        let plot = Rect {
            height: 140.0 * s,
            ..*body
        };
        let [great, ok, meh] = d.hit_windows;
        let span = d.playable[1] - d.playable[0];
        let x_of = |ms: f64| {
            if span <= 0.0 {
                plot.x
            } else {
                plot.x + (((ms - d.playable[0]) / span).clamp(0.0, 1.0) as f32) * plot.width
            }
        };
        let mid = plot.y + plot.height / 2.0;
        let range = meh.max(1.0);
        let y_of = |o: f64| mid + ((o / range).clamp(-1.0, 1.0) as f32) * plot.height / 2.0;
        // The 300's band.
        pen.rect(
            &Rect {
                x: plot.x,
                y: y_of(-great),
                width: plot.width,
                height: y_of(great) - y_of(-great),
            },
            faded(board::GREAT, 0.08),
            4.0,
        );
        pen.rect(
            &Rect {
                x: plot.x,
                y: mid - 0.5 * s,
                width: plot.width,
                height: s.max(1.0),
            },
            faded(t.text, 0.15),
            0.0,
        );
        if let Some(drift) = self.drift {
            let from = x_of(drift.from_ms);
            pen.rect(
                &Rect {
                    x: from,
                    y: plot.y,
                    width: x_of(drift.to_ms) - from,
                    height: plot.height,
                },
                faded(t.primary, 0.08),
                4.0,
            );
        }
        for p in &d.miss_progress {
            let x = plot.x + f32::from(*p) / 100.0 * plot.width;
            pen.rect(
                &Rect {
                    x: x - 0.75 * s,
                    y: plot.y - 4.0 * s,
                    width: 1.5 * s,
                    height: plot.height + 8.0 * s,
                },
                faded(board::MISS, 0.75),
                0.0,
            );
        }
        let dot = 2.2 * s;
        for [time, offset] in &d.timings {
            let colour = if offset.abs() <= great {
                board::GREAT
            } else if offset.abs() <= ok {
                board::OK
            } else {
                board::MEH
            };
            pen.dot([x_of(*time), y_of(*offset)], dot, faded(colour, 0.85));
        }
        let ly = plot.y + plot.height + 14.0 * s;
        let dim = faded(t.text, 0.68);
        let mut x = plot.x;
        pen.left(&self.legend[0], x, ly, dim);
        x += self.legend[0].layout.width() + 16.0 * s;
        pen.left(&self.legend[1], x, ly, dim);
        x += self.legend[1].layout.width() + 16.0 * s;
        pen.rect(
            &Rect {
                x,
                y: ly - 5.0 * s,
                width: 10.0 * s,
                height: 10.0 * s,
            },
            board::MISS,
            2.0,
        );
        pen.left(&self.legend[2], x + 15.0 * s, ly, dim);
    }

    fn push_health(&self, pen: &mut Pen<'_>, body: &Rect, d: &ResultsDetail) {
        let s = pen.s;
        let t = *pen.theme;
        let plot = Rect {
            height: 130.0 * s,
            ..*body
        };
        let n = d.health.len();
        if n >= 2 {
            let step = plot.width / (n - 1) as f32;
            let y_of = |h: f32| plot.y + (1.0 - h.clamp(0.0, 1.0)) * plot.height;
            let fill_top = faded(t.primary, 0.38);
            let fill_bottom = faded(t.primary, 0.0);
            // Columns on whole pixels, so that their edges meet without seams.
            let edge = |i: usize| {
                (plot.x + (i as f32 - 0.5) * step)
                    .clamp(plot.x, plot.x + plot.width)
                    .round()
            };
            for (i, h) in d.health.iter().enumerate() {
                let (left, right) = (edge(i), edge(i + 1));
                let y = y_of(*h);
                pen.gradient(
                    &Rect {
                        x: left,
                        y,
                        width: right - left,
                        height: plot.y + plot.height - y,
                    },
                    fill_top,
                    fill_bottom,
                );
            }
            for i in 1..n {
                let a = [plot.x + (i - 1) as f32 * step, y_of(d.health[i - 1])];
                let b = [plot.x + i as f32 * step, y_of(d.health[i])];
                pen.segment(a, b, 2.0 * s, t.primary_light);
            }
        }
        for p in &d.miss_progress {
            let x = plot.x + f32::from(*p) / 100.0 * plot.width;
            pen.rect(
                &Rect {
                    x: x - 0.75 * s,
                    y: plot.y,
                    width: 1.5 * s,
                    height: plot.height,
                },
                faded(board::MISS, 0.85),
                0.0,
            );
        }
        for p in &d.slider_break_progress {
            let x = plot.x + f32::from(*p) / 100.0 * plot.width;
            pen.dot(
                [x, plot.y + plot.height - 6.0 * s],
                3.0 * s,
                board::SLIDER_BREAK,
            );
        }
        let ly = plot.y + plot.height + 16.0 * s;
        let dim = faded(t.text, 0.68);
        let mut x = plot.x;
        for (line, colour) in
            self.health_legend
                .iter()
                .zip([t.primary, board::MISS, board::SLIDER_BREAK])
        {
            pen.rect(
                &Rect {
                    x,
                    y: ly - 5.0 * s,
                    width: 10.0 * s,
                    height: 10.0 * s,
                },
                colour,
                if colour == board::SLIDER_BREAK {
                    5.0
                } else {
                    2.0
                },
            );
            pen.left(line, x + 15.0 * s, ly, dim);
            x += 15.0 * s + line.layout.width() + 16.0 * s;
        }
    }

    fn push_misses(
        &self,
        pen: &mut Pen<'_>,
        _body: &Rect,
        d: &ResultsDetail,
        hover: &[f32; super::board::MISS_ROWS],
        layout: &BoardLayout,
    ) {
        let s = pen.s;
        let t = *pen.theme;
        let dim = faded(t.text, 0.68);
        let dimmer = faded(t.text, 0.48);
        for (i, row) in self.miss_rows.iter().take(self.miss_shown).enumerate() {
            let r = layout.miss_rows[i];
            if i % 2 == 0 {
                pen.rect(&r, faded(t.text, 0.03), 10.0);
            }
            // The pointer's highlight fades in and out.
            if hover[i] > 0.0 {
                pen.rect(&r, faded(t.primary, 0.16 * hover[i]), 10.0);
            }
            let cy = r.y + r.height / 2.0;
            pen.left(&row[0], r.x + 8.0 * s, cy, dimmer);
            pen.left(&row[1], r.x + 44.0 * s, cy, dim);
            pen.left(&row[2], r.x + 140.0 * s, cy, t.text);
            pen.right(&row[3], r.x + r.width - 8.0 * s, cy, dim);
        }
        if d.misses.is_empty() {
            return;
        }
        let b = layout.browse;
        pen.rect(&b, t.primary, 11.0);
        let total = 18.0 * s + 8.0 * s + self.browse.layout.width();
        let x = b.x + (b.width - total) / 2.0;
        let ink = t.bg[0];
        pen.icon(
            Icon::Search,
            [x + 9.0 * s, b.y + b.height / 2.0],
            18.0 * s,
            ink,
        );
        pen.left(&self.browse, x + 26.0 * s, b.y + b.height / 2.0, ink);
    }

    fn push_local(&self, pen: &mut Pen<'_>, body: &Rect) {
        let s = pen.s;
        let t = *pen.theme;
        let dim = faded(t.text, 0.68);
        let dimmer = faded(t.text, 0.48);
        let _ = dim;
        let mut y = body.y;
        for (i, row) in self.local_rows.iter().take(self.local_shown).enumerate() {
            let r = Rect {
                x: body.x - 8.0 * s,
                y,
                width: body.width + 16.0 * s,
                height: 36.0 * s,
            };
            if self.local_current == Some(i) {
                pen.rect(&r, faded(t.primary, 0.16), 10.0);
                pen.rect(
                    &Rect {
                        width: 3.0 * s,
                        ..r
                    },
                    t.primary,
                    1.5,
                );
            }
            let cy = r.y + r.height / 2.0;
            pen.left(&row[0], r.x + 8.0 * s, cy, dimmer);
            let rank = &self.local_ranks[i];
            let colour = self.local_colours[i];
            pen.left(rank, r.x + 40.0 * s, cy, colour);
            pen.left(&row[1], r.x + 80.0 * s, cy, t.text);
            pen.right(&row[2], r.x + r.width - 8.0 * s, cy, faded(t.text, 0.68));
            y += 40.0 * s;
        }
    }

    fn push_bar(
        &self,
        pen: &mut Pen<'_>,
        layout: &BoardLayout,
        detail: Option<&ResultsDetail>,
        motion: &BoardMotion,
        notice: f32,
    ) {
        let s = pen.s;
        let t = *pen.theme;
        let hover = &motion.bar_hover;
        // The song select's footer (ADR-0175, ADR-0249): the bar in the screen's darkest
        // fill with its shadow above; Back a chevron and its word with a fill only under the
        // pointer, the others flat buttons with their key hint where they have one.
        pen.panel(&layout.bar, t.bg[0], 0.0);
        let exportable = detail.is_some_and(|d| d.replay_saved);
        let mix = |a: Color, b: Color, k: f32| Color {
            r: a.r + (b.r - a.r) * k,
            g: a.g + (b.g - a.g) * k,
            b: a.b + (b.b - a.b) * k,
            a: a.a + (b.a - a.a) * k,
        };
        for button in BarButton::ALL {
            let i = button as usize;
            let r = layout.buttons[i];
            let enabled = match button {
                BarButton::Replay => false,
                BarButton::Export => exportable,
                _ => true,
            };
            let press = if enabled { motion.bar_press[i] } else { 0.0 };
            let hot = if enabled { hover[i].max(press) } else { 0.0 };
            let first = (pen.shapes.len(), pen.text.len());
            let mut fill = mix(t.bg[3], t.bg[4], hot);
            if button == BarButton::Back {
                fill.a *= hot;
            }
            pen.rect(&r, fill, super::board::FOOTER_RADIUS);
            let ink = if !enabled {
                faded(t.text, 0.42)
            } else if button == BarButton::Back {
                faded(t.text, 0.65 + 0.35 * hover[i])
            } else {
                t.text
            };
            let cy = r.y + r.height / 2.0;
            let label = &self.buttons[i];
            if button == BarButton::Back {
                let side = r.height * 0.42;
                let total = side + 4.0 * s + label.layout.width();
                let x = r.x + (r.width - total) / 2.0;
                pen.icon(Icon::ChevronLeft, [x + side / 2.0, cy], side, ink);
                pen.left(label, x + side + 4.0 * s, cy, ink);
            } else {
                let hinted = button == BarButton::Retry && t.hotkey_hints;
                let chip_w = self.retry_key.layout.width() + 10.0 * s;
                let (hint, gap) = if hinted {
                    (chip_w, 8.0 * s)
                } else {
                    (0.0, 0.0)
                };
                let total = label.layout.width() + gap + hint;
                let x = r.x + (r.width - total) / 2.0;
                pen.left(label, x, cy, ink);
                if hinted {
                    let h = self.retry_key.layout.height() + 4.0 * s;
                    let key = Rect {
                        x: x + label.layout.width() + gap,
                        y: cy - h / 2.0,
                        width: chip_w,
                        height: h,
                    };
                    pen.rect(&key, t.bg[4], 4.0);
                    pen.left(&self.retry_key, key.x + 5.0 * s, cy, faded(t.text, 0.42));
                }
            }
            // A press pops the button a little larger, as the song select's footer does.
            if press > 0.0 {
                let map = slam_render::sprite::Affine::about(
                    r.centre(),
                    1.0 + t.footer_pop * press,
                    0.0,
                    [0.0, 0.0],
                );
                pen.shapes.transform_from(first.0, &map, [1.0; 4]);
                pen.text.transform_from(first.1, &map, [1.0; 4]);
            }
        }
        if notice > 0.0 {
            let anchor = layout.buttons[BarButton::Replay as usize];
            let w = self.notice.layout.width() + 24.0 * s;
            let h = 34.0 * s;
            let r = Rect {
                x: anchor.x,
                y: anchor.y - h - 10.0 * s,
                width: w,
                height: h,
            };
            let alpha = pen.alpha;
            pen.alpha = alpha * notice;
            pen.panel(&r, t.widget_popup_fill, 8.0);
            pen.left(&self.notice, r.x + 12.0 * s, r.y + h / 2.0, t.text);
            pen.alpha = alpha;
        }
    }
}

#[cfg(test)]
mod tile_tests {
    use super::*;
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
