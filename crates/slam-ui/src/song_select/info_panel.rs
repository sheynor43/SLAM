//! The info panel on the left of the song select: the selected difficulty's name, its
//! statistics as labelled bars and counts, and the beatmap's best local scores (ADR-0067,
//! ADR-0125). Texts are written into reserved buffers when the data changes, so drawing
//! does not allocate once warm.

use std::fmt::Write as _;

use slam_render::Color;

use super::mod_select::push_multiplier;
use super::view::{DetailLabels, TEXT_CAPACITY, fit};
use super::{
    BeatmapDetails, DetailStats, LocalScores, MAX_LOCAL_SCORES, ScoreRow, SongSelectLayout,
    SongSelectSnapshot,
};
use crate::anim::{Towards, ease_out_quint, progress};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::theme::{Theme, faded};
use crate::widgets::Look;

/// What the panel's values are made of; asked for up front.
const CHARSET: &str = "0123456789.:-()\u{b7} ,%x/ABCDEFGHIJKLMNOPQRSTUVWXYZ\u{2026}";

/// Separates the details of one line.
const SEPARATOR: &str = "  \u{b7}  ";

/// Difficulty values are drawn as bars out of this.
const BAR_MAXIMUM: f32 = 10.0;

/// A text that shows no number.
const NOT_SHOWN: i32 = i32::MIN;

/// A number in hundredths, as its text shows it.
fn hundredths(value: f32) -> i32 {
    (value * 100.0).round() as i32
}

/// Where the panel's parts are, inside [`SongSelectLayout::info`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InfoLayout {
    pub name: Rect,
    pub artist: Rect,
    /// The star pill, the difficulty's name and the mapper (ADR-0210).
    pub meta: Rect,
    /// CS, AR, OD, HP.
    pub bars: [BarLayout; 4],
    /// The first row of chips (length, BPM, counts).
    pub stats: Rect,
    /// The second row, used when the chips do not fit the first.
    pub counts: Rect,
    pub scores_title: Rect,
    /// The rows of the score list, from the first.
    pub rows: [Rect; MAX_LOCAL_SCORES],
    /// How many of `rows` end above the panel's bottom.
    pub row_count: usize,
    /// The "no local scores" line.
    pub empty: Rect,
}

/// The listed local score at `(x, y)`, if any.
pub fn score_row_at(
    layout: &SongSelectLayout,
    scores: &LocalScores,
    x: f32,
    y: f32,
) -> Option<usize> {
    let parts = &layout.info_parts;
    let shown = scores
        .rows
        .iter()
        .take_while(|r| r.is_some())
        .count()
        .min(parts.row_count);
    shown.checked_sub(1)?;
    parts.rows[..shown].iter().position(|r| r.contains(x, y))
}

/// One difficulty bar: its name, the track and the number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarLayout {
    pub label: Rect,
    pub track: Rect,
    pub value: Rect,
}

impl InfoLayout {
    pub fn new(info: &Rect, theme: &Theme, scale: f32) -> InfoLayout {
        let detail = theme.song_info_detail_size * scale;
        // The user's height multiplier stretches every row and gap (ADR-0168).
        let k = theme.song_info_height_mult.clamp(0.25, 3.0);
        let gap = theme.song_text_pad * scale / 2.0 * k;
        let y = std::cell::Cell::new(info.y);
        let next = |height: f32| {
            let height = height * k;
            let rect = Rect {
                x: info.x,
                y: y.get(),
                width: info.width,
                height,
            };
            y.set(y.get() + height);
            rect
        };
        let name = next(theme.song_info_title_size * scale * 1.4 * TITLE_GROW);
        let artist = next(theme.song_info_artist_size * scale * 1.5 * ARTIST_GROW);
        let meta = next(detail * 2.5);
        y.set(y.get() + gap);
        // The chips come before the bars, as the mockup has them (ADR-0210).
        let stats = next(detail * 1.8);
        let counts = next(detail * 1.8);
        y.set(y.get() + gap);
        let bar_height = detail * 1.8;
        let label_width = (detail * 2.8).min(info.width / 4.0);
        let value_width = (detail * 3.2).min(info.width / 4.0);
        let bars = std::array::from_fn(|_| {
            let row = next(bar_height);
            let track_height = (theme.song_bar_height * scale).min(row.height);
            BarLayout {
                label: Rect {
                    width: label_width,
                    ..row
                },
                track: Rect {
                    x: row.x + label_width + gap,
                    y: row.y + (row.height - track_height) / 2.0,
                    width: (row.width - label_width - value_width - 2.0 * gap).max(0.0),
                    height: track_height,
                },
                value: Rect {
                    x: row.x + row.width - value_width,
                    width: value_width,
                    ..row
                },
            }
        });
        // The scores sit on their own wedge (ADR-0136): both wedges reach `margin / 2` past
        // their content, so a margin more keeps them `gap` apart.
        y.set(y.get() + theme.song_margin * scale + gap);
        let scores_title = next(detail * 2.0);
        let pitch = theme.song_score_row_height * scale * k;
        let row_gap = theme.song_row_gap * scale;
        let top = y.get();
        let rows = std::array::from_fn(|i| Rect {
            x: info.x,
            y: top + i as f32 * pitch,
            width: info.width,
            height: pitch - row_gap,
        });
        let bottom = info.y + info.height;
        let row_count = (((bottom - top) / pitch).floor().max(0.0) as usize).min(MAX_LOCAL_SCORES);
        InfoLayout {
            name,
            artist,
            meta,
            bars,
            stats,
            counts,
            scores_title,
            rows,
            row_count,
            empty: Rect {
                height: detail * 1.8,
                ..rows[0]
            },
        }
    }
}

/// Sizes of a score row's parts at one scale.
struct ScoreSizes {
    score: f32,
    caption: f32,
    value: f32,
    /// Width of the rank badge's column, and the gap between neighbouring texts.
    rank: f32,
    gap: f32,
}

impl ScoreSizes {
    fn new(theme: &Theme, scale: f32) -> ScoreSizes {
        ScoreSizes {
            score: theme.song_score_size * scale,
            caption: theme.song_score_caption_size * scale,
            value: theme.song_score_value_size * scale,
            rank: theme.song_score_rank_width * scale,
            gap: theme.song_text_pad * scale / 2.0,
        }
    }
}

/// The texts of one score row.
struct ScoreLines {
    rank: Line,
    /// The player's name, at the top left of the row (ADR-0210).
    name: Line,
    /// The total score, big, at the row's right.
    score: Line,
    /// The date, a dim caption above the values.
    date: Line,
    /// The accuracy and max combo values; their labels are the panel's.
    accuracy: Line,
    combo: Line,
    /// Mods and the multiplier, one compact line.
    extra: Line,
}

impl ScoreLines {
    fn new() -> ScoreLines {
        let line = || {
            let mut line = Line::new("");
            line.text.reserve(TEXT_CAPACITY);
            line
        };
        ScoreLines {
            rank: line(),
            name: line(),
            score: line(),
            date: line(),
            accuracy: line(),
            combo: line(),
            extra: line(),
        }
    }

    fn lines(&self) -> [&Line; 7] {
        [
            &self.rank,
            &self.name,
            &self.score,
            &self.date,
            &self.accuracy,
            &self.combo,
            &self.extra,
        ]
    }
}

/// How much bigger than the token the set's title and artist are on the panel (ADR-0210).
const TITLE_GROW: f32 = 1.3;
const ARTIST_GROW: f32 = 1.12;

/// The chips of the beatmap's length, BPM and object counts.
const CHIPS: usize = 5;

/// With `song_select.info_auto_width` the panel narrows to its texts down to this part of
/// the room it has (the bars need it).
const MIN_WIDTH_PART: f32 = 0.6;

/// Width of a star-rating pill around `line`, and the gap before it (ADR-0131).
pub(super) fn pill_width(line: &Line, theme: &Theme, scale: f32) -> f32 {
    if line.text.is_empty() {
        return 0.0;
    }
    pill_rect(line, theme, scale, 0.0, 0.0).width + theme.star_pill_pad * scale
}

/// The star-rating pill around `line` with its left edge at `x`, centred on `centre_y`:
/// a star, a gap, the rating (ADR-0136, lazer's `StarRatingDisplay`).
fn pill_rect(line: &Line, theme: &Theme, scale: f32, x: f32, centre_y: f32) -> Rect {
    let pad = theme.star_pill_pad * scale;
    let height = line.layout.height() + pad * 0.8;
    Rect {
        x,
        y: centre_y - height / 2.0,
        width: line.layout.width()
            + 2.0 * pad
            + (theme.star_icon_size + theme.star_icon_gap) * scale,
        height,
    }
}

/// Draws the star-rating pill of `stars` around `line`, its left edge at `x`, centred on
/// `centre_y`: the pill in the rating's colour, a star and the rating in its text colour.
#[allow(clippy::too_many_arguments)]
pub(super) fn push_star_pill(
    rect: &mut impl FnMut(&Rect, Color, Look),
    left: &mut impl FnMut(&Line, f32, f32, Color),
    line: &Line,
    stars: f32,
    theme: &Theme,
    scale: f32,
    x: f32,
    centre_y: f32,
) {
    let pill = pill_rect(line, theme, scale, x, centre_y);
    rect(&pill, crate::star_colour::for_stars(stars), Look::Pill);
    let pad = theme.star_pill_pad * scale;
    let icon = theme.star_icon_size * scale;
    let ink = crate::star_colour::text_for_stars(stars);
    rect(
        &Rect {
            x: pill.x + pad,
            y: centre_y - icon / 2.0,
            width: icon,
            height: icon,
        },
        ink,
        Look::Star,
    );
    left(
        line,
        pill.x + pad + icon + theme.star_icon_gap * scale,
        centre_y,
        ink,
    );
}

/// Width of the pill [`push_star_pill`] draws around `line`.
pub(super) fn star_pill_width(line: &Line, theme: &Theme, scale: f32) -> f32 {
    pill_rect(line, theme, scale, 0.0, 0.0).width
}

/// The draw side of the info panel.
pub(super) struct InfoPanel {
    labels: DetailLabels,
    /// CS, AR, OD, HP.
    bar_labels: [Line; 4],
    scores_title: Line,
    no_scores: Line,
    /// The labels before a score row's accuracy and max combo.
    accuracy_label: Line,
    combo_label: Line,
    charset: Line,
    name: Line,
    /// The difficulty's star rating, drawn in a pill of its colour after the name.
    stars: Line,
    artist: Line,
    /// The difficulty's name and its mapper, after the star pill (ADR-0210).
    diff: Line,
    mapper: Line,
    mapped_by: Line,
    /// The chips' words and values: length, BPM, circles, sliders, spinners.
    chip_labels: [Line; CHIPS],
    chip_values: [Line; CHIPS],
    /// The scores card's tabs.
    tab_local: Line,
    tab_replays: Line,
    /// The selection and list generation the name and artist are written for.
    name_for: Option<(u64, Option<(usize, usize)>)>,
    values: [Line; 4],
    /// Hundredths of the star rating and of CS, AR, OD, HP the texts show, so a frame
    /// rewrites a text only when its shown number changed.
    rolled_stars: i32,
    rolled: [i32; 4],
    stats: Line,
    counts: Line,
    details_for: Option<Option<BeatmapDetails>>,
    scores: Vec<ScoreLines>,
    scores_for: Option<Option<LocalScores>>,
    /// Widths of the name, the artist, the length and BPM and the counts laid out whole:
    /// what the auto width follows (ADR-0168).
    natural: [f32; 4],
    /// The widths those texts are cut to with an ellipsis (ADR-0210); NaN while laid
    /// out whole.
    cut: [f32; 4],
    /// The bars and colour moving to the selection's, and its texts fading in (ADR-0156).
    motion: InfoMotion,
}

/// The info panel's animation state, kept by the draw side with the frame's time.
#[derive(Clone, Copy, Debug, Default)]
struct InfoMotion {
    /// The difficulty the texts are for, by its key in the list; `None` before the first.
    shown: Option<u64>,
    /// When the texts of the shown difficulty started to fade in.
    texts_since: u64,
    /// CS, AR, OD, HP as parts of the bars.
    bars: [Towards; 4],
    /// The panel's colour, by channel.
    colour: [Towards; 4],
    /// The star rating the pill and the outline are coloured by, easing to a new rating as
    /// lazer's `StarRatingDisplay` does (ADR-0167).
    stars: Towards,
    /// Whether `stars` had a rating to start from.
    stars_started: bool,
    /// Whether the bars and colour had a value to start from.
    started: bool,
    /// The panel's width, following its texts (ADR-0167).
    width: Towards,
    /// Whether the width had a value to start from.
    sized: bool,
    /// The local scores board's height, easing between the heights its rows give it
    /// (ADR-0177), and whether it had one to start from.
    board: Towards,
    board_sized: bool,
    /// The difficulty the score rows came in for, and how many rows they had then: a
    /// refreshed list of the same difficulty animates only the rows it gained.
    scores_key: Option<u64>,
    scores_rows: Option<usize>,
    /// When each row's entrance starts; in the future while it waits its turn.
    row_since: [u64; MAX_LOCAL_SCORES],
}

impl InfoPanel {
    /// Whether the chips need their second row: they do not fit the first.
    fn chips_overflow(&self, parts: &InfoLayout, scale: f32) -> bool {
        let pad = 7.0 * scale;
        let gap = 6.0 * scale;
        let mut x = 0.0;
        for (label, value) in self.chip_labels.iter().zip(&self.chip_values) {
            if value.text.is_empty() {
                continue;
            }
            let width = label.layout.width() + 5.0 * scale + value.layout.width() + 2.0 * pad;
            if x + width > parts.stats.width && x > 0.0 {
                return true;
            }
            x += width + gap;
        }
        false
    }

    pub(super) fn new(labels: &DetailLabels) -> InfoPanel {
        let line = || {
            let mut line = Line::new("");
            line.text.reserve(TEXT_CAPACITY);
            line
        };
        InfoPanel {
            labels: labels.clone(),
            bar_labels: [
                Line::new(&labels.circle_size),
                Line::new(&labels.approach_rate),
                Line::new(&labels.overall_difficulty),
                Line::new(&labels.drain_rate),
            ],
            scores_title: Line::new(&labels.scores),
            no_scores: Line::new(&labels.no_scores),
            accuracy_label: Line::new(&labels.accuracy),
            combo_label: Line::new(&labels.combo),
            charset: Line::new(CHARSET),
            name: line(),
            stars: line(),
            artist: line(),
            diff: line(),
            mapper: line(),
            mapped_by: Line::new(&labels.mapped_by),
            chip_labels: [
                Line::new(&labels.length),
                Line::new(&labels.bpm),
                Line::new(&labels.circles),
                Line::new(&labels.sliders),
                Line::new(&labels.spinners),
            ],
            chip_values: std::array::from_fn(|_| line()),
            tab_local: Line::new(&labels.tab_local),
            tab_replays: Line::new(&labels.tab_replays),
            name_for: None,
            values: std::array::from_fn(|_| line()),
            rolled_stars: NOT_SHOWN,
            rolled: [NOT_SHOWN; 4],
            stats: line(),
            counts: line(),
            details_for: None,
            scores: (0..MAX_LOCAL_SCORES).map(|_| ScoreLines::new()).collect(),
            scores_for: None,
            natural: [0.0; 4],
            cut: [f32::NAN; 4],
            motion: InfoMotion::default(),
        }
    }

    /// Lays the static texts out for `scale` and forgets what the others showed.
    pub(super) fn lay_out(&mut self, type_setter: &mut Typesetter, theme: &Theme, scale: f32) {
        let detail = theme.song_info_detail_size * scale;
        for line in self.bar_labels.iter_mut() {
            // The wedge's statistic captions are SemiBold (ADR-0174).
            type_setter.lay_out_face(line, theme.semibold_face(detail));
        }
        for line in [
            &mut self.scores_title,
            &mut self.no_scores,
            &mut self.charset,
        ] {
            type_setter.lay_out(line, detail);
        }
        for line in self.chip_labels.iter_mut().chain([&mut self.mapped_by]) {
            type_setter.lay_out(line, detail);
        }
        for line in [&mut self.tab_local, &mut self.tab_replays] {
            type_setter.lay_out_face(line, theme.semibold_face(detail));
        }
        for line in [&mut self.accuracy_label, &mut self.combo_label] {
            type_setter.lay_out_face(
                line,
                theme.semibold_face(theme.song_score_caption_size * scale),
            );
        }
        self.name_for = None;
        self.details_for = None;
        self.scores_for = None;
    }

    /// Every line, for asking the glyph cache.
    pub(super) fn lines(&self) -> impl Iterator<Item = &Line> {
        self.bar_labels
            .iter()
            .chain(&self.values)
            .chain([
                &self.scores_title,
                &self.no_scores,
                &self.accuracy_label,
                &self.combo_label,
                &self.charset,
                &self.name,
                &self.stars,
                &self.artist,
                &self.diff,
                &self.mapper,
                &self.mapped_by,
                &self.tab_local,
                &self.tab_replays,
                &self.stats,
                &self.counts,
            ])
            .chain(&self.chip_labels)
            .chain(&self.chip_values)
            .chain(self.scores.iter().flat_map(ScoreLines::lines))
    }

    /// Writes the texts that differ from the ones shown. `ellipsis` is the width of the
    /// ellipsis at the title and detail sizes; the score rows' mods line is cut with it,
    /// the other texts ride when they do not fit (ADR-0168).
    pub(super) fn refresh(
        &mut self,
        type_setter: &mut Typesetter,
        theme: &Theme,
        layout: &SongSelectLayout,
        ellipsis: [f32; 2],
        snapshot: &SongSelectSnapshot,
    ) {
        let scale = layout.scale;
        let (title, artist_size, detail) = (
            theme.song_info_title_size * scale,
            theme.song_info_artist_size * scale,
            theme.song_info_detail_size * scale,
        );
        // The ellipsis width is measured at the rows' size.
        let ellipsis = ellipsis[1] * theme.song_score_value_size / theme.song_detail_size;
        let key = (snapshot.generation, snapshot.selected);
        if self.name_for != Some(key) {
            self.name_for = Some(key);
            self.name.text.clear();
            self.stars.text.clear();
            self.artist.text.clear();
            self.diff.text.clear();
            self.mapper.text.clear();
            let set = snapshot
                .selected
                .and_then(|(s, d)| Some((snapshot.list.sets.get(s)?, d)));
            if let Some((set, difficulty)) = set {
                if let Some(d) = set.difficulties.get(difficulty) {
                    self.diff.text.push_str(&d.version);
                    self.rolled_stars = NOT_SHOWN;
                    if let Some(stars) = d.stars {
                        super::push_stars(&mut self.stars.text, stars);
                        self.rolled_stars = hundredths(stars);
                    }
                }
                self.name.text.push_str(&set.title);
                self.artist.text.push_str(&set.artist);
                self.mapper.text.push_str(&set.creator);
            }
            // Lazer's wedge: the pill Bold, the title Regular, the artist SemiBold
            // (ADR-0174).
            type_setter.lay_out_face(&mut self.stars, theme.heading_face(detail));
            type_setter.lay_out_face(&mut self.name, theme.semibold_face(title * TITLE_GROW));
            type_setter.lay_out_face(
                &mut self.artist,
                theme.regular_face(artist_size * ARTIST_GROW),
            );
            type_setter.lay_out_face(&mut self.diff, theme.semibold_face(artist_size));
            type_setter.lay_out_face(&mut self.mapper, theme.semibold_face(detail));
            self.natural[0] = self.name.layout.width();
            self.natural[1] = self.artist.layout.width();
            self.cut[..2].fill(f32::NAN);
        }
        if self.details_for != Some(snapshot.details) {
            self.details_for = Some(snapshot.details);
            self.write_details(snapshot.details.as_ref());
            for line in [&mut self.stats, &mut self.counts] {
                type_setter.lay_out(line, detail);
            }
            for line in &mut self.values {
                type_setter.lay_out(line, detail);
            }
            for line in &mut self.chip_values {
                type_setter.lay_out_face(line, theme.heading_face(detail));
            }
            self.natural[2] = self.stats.layout.width();
            self.natural[3] = self.counts.layout.width();
            self.cut[2..].fill(f32::NAN);
        }
        let scores = snapshot.details.and_then(|d| d.scores);
        if self.scores_for != Some(scores) {
            self.scores_for = Some(scores);
            let rows = scores.map(|s| s.rows).unwrap_or_default();
            let parts = InfoLayout::new(&layout.info, theme, scale);
            let sizes = ScoreSizes::new(theme, scale);
            let gap = sizes.gap;
            for (lines, row) in self.scores.iter_mut().zip(rows) {
                write_score(lines, row.as_ref());
                type_setter.lay_out_face(&mut lines.rank, theme.heading_face(artist_size));
                type_setter.lay_out_face(&mut lines.name, theme.semibold_face(sizes.value));
                type_setter.lay_out(&mut lines.score, sizes.score);
                type_setter.lay_out(&mut lines.date, sizes.caption);
                type_setter.lay_out(&mut lines.accuracy, sizes.value);
                type_setter.lay_out(&mut lines.combo, sizes.value);
                let column =
                    (parts.rows[0].width - sizes.rank - lines.score.layout.width() - 2.0 * gap)
                        .max(0.0);
                // The mods follow the date on the top line.
                let used = lines.name.layout.width() + 2.0 * gap;
                fit(
                    type_setter,
                    &mut lines.extra,
                    sizes.value,
                    (column - used).max(0.0),
                    ellipsis,
                );
            }
        }
    }

    fn write_details(&mut self, details: Option<&BeatmapDetails>) {
        self.stats.text.clear();
        self.counts.text.clear();
        for line in &mut self.values {
            line.text.clear();
        }
        for line in &mut self.chip_values {
            line.text.clear();
        }
        let Some(d) = details else { return };
        if let Some(s) = d.stats {
            write_length_bpm(&mut self.stats.text, &self.labels, &s);
            write_counts(&mut self.counts.text, &self.labels, &s);
            let [length, bpm, circles, sliders, spinners] = &mut self.chip_values;
            push_duration(&mut length.text, s.length_ms);
            let _ = if s.bpm_minimum == s.bpm_maximum {
                write!(bpm.text, "{}", s.bpm_minimum)
            } else {
                write!(bpm.text, "{}-{}", s.bpm_minimum, s.bpm_maximum)
            };
            let _ = write!(circles.text, "{}", s.circles);
            let _ = write!(sliders.text, "{}", s.sliders);
            let _ = write!(spinners.text, "{}", s.spinners);
        }
        let values = [
            d.circle_size,
            d.approach_rate,
            d.overall_difficulty,
            d.drain_rate,
        ];
        for ((line, value), rolled) in self.values.iter_mut().zip(values).zip(&mut self.rolled) {
            push_difficulty(&mut line.text, value);
            *rolled = hundredths(value);
        }
    }

    /// Makes the texts show the eased numbers: the star rating as its colour eases and
    /// CS, AR, OD, HP as their bars do, as lazer's `StarRatingDisplay` rolls its number.
    /// A text is laid out again only when its shown hundredths changed. Does not allocate
    /// once the texts have their room.
    fn roll(
        &mut self,
        type_setter: &mut Typesetter,
        theme: &Theme,
        scale: f32,
        stars: Option<f32>,
        values: Option<([f32; 4], [f32; 4], [f32; 4])>,
    ) {
        let detail = theme.song_info_detail_size * scale;
        // A text not showing a number (no rating yet) stays empty.
        if let Some(shown) = stars
            && self.rolled_stars != NOT_SHOWN
        {
            let q = hundredths(shown);
            if q != self.rolled_stars {
                self.rolled_stars = q;
                self.stars.text.clear();
                super::push_stars(&mut self.stars.text, shown);
                type_setter.lay_out_face(&mut self.stars, theme.heading_face(detail));
            }
        }
        // `shown` and `target` are the bars' fractions, `raw` the true values.
        if let Some((raw, shown, target)) = values {
            for i in 0..4 {
                if self.rolled[i] == NOT_SHOWN {
                    continue;
                }
                // At rest the text is the true value, whatever the bar clamps.
                let value = if shown[i] == target[i] {
                    raw[i]
                } else {
                    shown[i] * BAR_MAXIMUM
                };
                let q = hundredths(value);
                if q != self.rolled[i] {
                    self.rolled[i] = q;
                    self.values[i].text.clear();
                    push_difficulty(&mut self.values[i].text, value);
                    type_setter.lay_out(&mut self.values[i], detail);
                }
            }
        }
    }

    /// Lays the name, the artist, the length and BPM and the counts out cut with an
    /// ellipsis to `widths`, where the width they are cut to changed. Allocation-free
    /// once the lines have their room.
    fn cut_to(
        &mut self,
        type_setter: &mut Typesetter,
        theme: &Theme,
        scale: f32,
        widths: [f32; 4],
    ) {
        let (title, artist_size, detail) = (
            theme.song_info_title_size * scale,
            theme.song_info_artist_size * scale,
            theme.song_info_detail_size * scale,
        );
        let faces = [
            theme.semibold_face(title * TITLE_GROW),
            theme.regular_face(artist_size * ARTIST_GROW),
            theme.regular_face(detail),
            theme.regular_face(detail),
        ];
        let lines = [
            &mut self.name,
            &mut self.artist,
            &mut self.stats,
            &mut self.counts,
        ];
        for (i, line) in lines.into_iter().enumerate() {
            let width = widths[i].max(0.0);
            // A text that fits is left as laid out whole.
            let wanted = if self.natural[i] <= width {
                f32::INFINITY
            } else {
                width
            };
            if self.cut[i] != wanted {
                self.cut[i] = wanted;
                if wanted.is_infinite() {
                    type_setter.lay_out_face(line, faces[i]);
                } else {
                    type_setter.lay_out_ellipsis(line, faces[i], wanted, 1);
                }
            }
        }
    }

    /// Draws the panel at the layer's `opacity`. `rect` fills (fading the colour by the
    /// opacity), `left` draws a line left-aligned at `(x, centre_y)`.
    /// Two wedges after lazer's (ADR-0136): the difficulty's, outlined in its star colour,
    /// and the local scores' below it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push(
        &mut self,
        type_setter: &mut Typesetter,
        layout: &SongSelectLayout,
        theme: &Theme,
        snapshot: &SongSelectSnapshot,
        _opacity: f32,
        now_ns: u64,
        rect: &mut impl FnMut(&Rect, Color, Look),
        left: &mut impl FnMut(&Line, f32, f32, Color),
    ) {
        let scale = layout.scale;
        let ms = |ms: f32| (ms.max(0.0) as f64 * 1e6) as u64;
        let (move_ns, fade_ns) = (
            ms(theme.song_info_transition_ms),
            ms(theme.song_info_text_fade_ms),
        );
        // Optionally (ADR-0168): as wide as the texts need, between the bars' minimum and
        // the room there is; the width moves there (ADR-0167).
        let room = layout.info.width;
        let wanted = if theme.song_info_auto_width {
            let content = [
                self.natural[0] + pill_width(&self.stars, theme, scale),
                self.natural[1],
                self.natural[2],
                self.natural[3],
            ]
            .into_iter()
            .fold(0.0_f32, f32::max);
            (content + theme.song_text_pad * scale).clamp(room * MIN_WIDTH_PART, room.max(0.0))
        } else {
            room
        };
        let info = Rect {
            width: if self.motion.sized && theme.song_info_auto_width {
                self.motion
                    .width
                    .aim(wanted, now_ns, move_ns, ease_out_quint);
                self.motion.width.at(now_ns, move_ns, ease_out_quint)
            } else {
                wanted
            },
            ..layout.info
        };
        let parts = InfoLayout::new(&info, theme, scale);
        let inset = theme.song_margin * scale / 2.0;
        // The rating's colour eases to a new rating (lazer: 750 ms OutQuint); its number
        // shows at once.
        let stars = snapshot.selected_stars();
        let star_ns = ms(theme.star_colour_ease_ms);
        let shown_stars = stars.map(|to| {
            let m = &mut self.motion;
            if m.stars_started {
                m.stars.aim(to, now_ns, star_ns, ease_out_quint);
            } else {
                m.stars = Towards::rest(to, now_ns);
                m.stars_started = true;
            }
            m.stars.at(now_ns, star_ns, ease_out_quint)
        });
        let outline = match (snapshot.selected, shown_stars) {
            (None, _) => Color {
                a: 0.0,
                ..theme.accent
            },
            (Some(_), stars) => crate::star_colour::glow_for(stars, theme.accent),
        };
        // Another difficulty: its texts fade in, the bars and colour move to it (ADR-0156).
        let key = snapshot.selected.and_then(|(set, difficulty)| {
            let row = snapshot.list.sets.get(set)?.difficulties.get(difficulty)?;
            Some(row.key)
        });
        let motion = &mut self.motion;
        if key != motion.shown {
            // The first difficulty shows at once.
            motion.texts_since = if motion.shown.is_some() { now_ns } else { 0 };
            motion.shown = key;
            // The score rows come in again.
            motion.scores_key = key;
            motion.scores_rows = None;
        }
        let texts = ease_out_quint(progress(motion.texts_since, now_ns, fade_ns));
        let channels = [outline.r, outline.g, outline.b, outline.a];
        let fractions = snapshot.details.map(|d| {
            [
                d.circle_size,
                d.approach_rate,
                d.overall_difficulty,
                d.drain_rate,
            ]
            .map(|v| (v / BAR_MAXIMUM).clamp(0.0, 1.0))
        });
        if motion.started {
            for (towards, to) in motion.colour.iter_mut().zip(channels) {
                towards.aim(to, now_ns, move_ns, ease_out_quint);
            }
            if let Some(fractions) = fractions {
                for (towards, to) in motion.bars.iter_mut().zip(fractions) {
                    towards.aim(to, now_ns, move_ns, ease_out_quint);
                }
            }
        } else {
            motion.colour = channels.map(|c| Towards::rest(c, now_ns));
            if let Some(fractions) = fractions {
                motion.bars = fractions.map(|f| Towards::rest(f, now_ns));
                motion.started = true;
            }
        }
        let [r, g, b, a] = motion
            .colour
            .map(|towards| towards.at(now_ns, move_ns, ease_out_quint));
        let outline = Color { r, g, b, a };
        let shown_bars = motion
            .bars
            .map(|towards| towards.at(now_ns, move_ns, ease_out_quint));
        let raw_values = snapshot.details.map(|d| {
            [
                d.circle_size,
                d.approach_rate,
                d.overall_difficulty,
                d.drain_rate,
            ]
        });
        self.roll(
            type_setter,
            theme,
            scale,
            shown_stars,
            raw_values
                .zip(fractions)
                .map(|(raw, target)| (raw, shown_bars, target)),
        );
        let ink = |colour: Color| faded(colour, texts);
        // `rect` fades the fill with the layer; the outline is the look's, faded here, so it
        // leaves with the screen.
        // The bars follow the chips: a second row of chips that is not needed gives its room
        // up.
        let chips_shift = if self.chips_overflow(&parts, scale) {
            0.0
        } else {
            -parts.counts.height
        };
        // The difficulty's wedge, down to the last bar.
        let wedge = Rect {
            x: info.x - inset,
            y: info.y - inset,
            width: info.width + 2.0 * inset,
            height: parts.bars[3].label.y + parts.bars[3].label.height - info.y
                + 2.0 * inset
                + chips_shift,
        };
        // The scores' wedge, down to the last row shown.
        let shown = snapshot
            .details
            .and_then(|d| d.scores)
            .map_or(0, |s| s.rows.iter().take_while(|r| r.is_some()).count())
            .min(parts.row_count);
        let bottom = if shown == 0 {
            parts.empty.y + parts.empty.height
        } else {
            let last = &parts.rows[shown - 1];
            last.y + last.height
        };
        // The board grows and shrinks to its rows' height before they fade in (ADR-0177).
        let board_height = bottom - parts.scores_title.y;
        let board_ns = ms(theme.song_board_ms);
        if self.motion.board_sized {
            self.motion
                .board
                .aim(board_height, now_ns, board_ns, ease_out_quint);
        } else {
            self.motion.board = Towards::rest(board_height, now_ns);
            self.motion.board_sized = true;
        }
        let board = Rect {
            x: wedge.x,
            y: parts.scores_title.y - inset,
            width: wedge.width,
            height: self.motion.board.at(now_ns, board_ns, ease_out_quint) + 2.0 * inset,
        };
        // The wedges' left edges run off the window (ADR-0167).
        if !self.motion.sized {
            self.motion.width = Towards::rest(wanted, now_ns);
            self.motion.sized = true;
        }
        // Two flat cards (ADR-0210): the beatmap's, with a thin line of the difficulty's colour
        // along its top, and the scores'.
        rect(&wedge, theme.song_panel_fill, Look::Panel);
        if snapshot.details.is_some() {
            rect(&board, theme.song_panel_fill, Look::Panel);
        }
        {
            let radius = theme.panel_radius * scale;
            rect(
                &Rect {
                    x: wedge.x + radius,
                    y: wedge.y,
                    width: (wedge.width - 2.0 * radius).max(0.0),
                    height: 2.5 * scale,
                },
                outline,
                Look::Plain,
            );
        }
        let centre = |r: &Rect| r.y + r.height / 2.0;
        self.cut_to(
            type_setter,
            theme,
            scale,
            [
                parts.name.width,
                parts.artist.width,
                parts.stats.width,
                parts.counts.width,
            ],
        );
        left(
            &self.name,
            parts.name.x,
            centre(&parts.name),
            ink(theme.text),
        );
        left(
            &self.artist,
            parts.artist.x,
            centre(&parts.artist),
            ink(faded(theme.text, 0.75)),
        );
        // The star pill, the difficulty's name and, at the right end, "mapped by" and the
        // mapper (ADR-0210).
        let meta_y = centre(&parts.meta);
        let mut x = parts.meta.x;
        if let Some(stars) = shown_stars {
            push_star_pill(rect, left, &self.stars, stars, theme, scale, x, meta_y);
            x += star_pill_width(&self.stars, theme, scale) + theme.star_pill_pad * scale;
        }
        let right = parts.meta.x + parts.meta.width;
        let by = self.mapped_by.layout.width() + 4.0 * scale;
        let mapper_x = right - self.mapper.layout.width();
        let room = (mapper_x - by - x - 8.0 * scale).max(0.0);
        left(&self.diff, x, meta_y, ink(theme.text));
        let _ = room;
        left(&self.mapper, mapper_x, meta_y, ink(theme.text));
        left(
            &self.mapped_by,
            mapper_x - by,
            meta_y,
            ink(theme.song_hint_text),
        );
        let Some(details) = snapshot.details else {
            return;
        };
        // The bars are drawn as the settings' sliders are, in the accent (ADR-0210).
        let bar_fill = theme.widget_accent_fill;
        for (i, bar) in parts.bars.iter().enumerate() {
            let lift = |r: &Rect| Rect {
                y: r.y + chips_shift,
                ..*r
            };
            let bar = &BarLayout {
                label: lift(&bar.label),
                track: lift(&bar.track),
                value: lift(&bar.value),
            };
            left(
                &self.bar_labels[i],
                bar.label.x,
                centre(&bar.label),
                theme.song_hint_text,
            );
            rect(&bar.track, theme.song_bar_track_fill, Look::Pill);
            let fraction = shown_bars[i];
            rect(
                &Rect {
                    width: bar.track.width * fraction,
                    ..bar.track
                },
                // In the difficulty's colour, as lazer's statistics (ADR-0136).
                bar_fill,
                Look::Pill,
            );
            let value = &self.values[i];
            left(
                value,
                bar.value.x + bar.value.width - value.layout.width(),
                centre(&bar.value),
                ink(theme.text),
            );
        }
        // The chips of the length, BPM and counts flow over the two rows (ADR-0210).
        {
            let pad = 7.0 * scale;
            let gap = 6.0 * scale;
            let rows = [&parts.stats, &parts.counts];
            let mut row = 0;
            let mut x = rows[0].x;
            for (label, value) in self.chip_labels.iter().zip(&self.chip_values) {
                if value.text.is_empty() {
                    continue;
                }
                let width = label.layout.width() + 5.0 * scale + value.layout.width() + 2.0 * pad;
                if x + width > rows[row].x + rows[row].width && x > rows[row].x && row == 0 {
                    row = 1;
                    x = rows[1].x;
                }
                let area = rows[row];
                let height = area.height * 0.86;
                let y = centre(area);
                rect(
                    &Rect {
                        x,
                        y: y - height / 2.0,
                        width,
                        height,
                    },
                    faded(theme.button_fill, texts),
                    Look::Radius(7.0),
                );
                left(label, x + pad, y, ink(theme.song_hint_text));
                left(
                    value,
                    x + pad + label.layout.width() + 5.0 * scale,
                    y,
                    ink(theme.text),
                );
                x += width + gap;
            }
        }
        // The tabs of the scores card (ADR-0210): the local scores are the list below; the
        // replays have no list yet and show dimmed.
        {
            let area = parts.scores_title;
            let (pad, inset) = (14.0 * scale, 3.0 * scale);
            let widths = [
                self.tab_local.layout.width() + 2.0 * pad,
                self.tab_replays.layout.width() + 2.0 * pad,
            ];
            let height = area.height.min(34.0 * scale);
            let top = centre(&area) - height / 2.0;
            rect(
                &Rect {
                    x: area.x,
                    y: top,
                    width: widths[0] + widths[1] + 2.0 * inset,
                    height,
                },
                theme.song_search_fill,
                Look::Radius(10.0),
            );
            rect(
                &Rect {
                    x: area.x + inset,
                    y: top + inset,
                    width: widths[0],
                    height: height - 2.0 * inset,
                },
                theme.button_hover_fill,
                Look::Radius(8.0),
            );
            left(
                &self.tab_local,
                area.x + inset + pad,
                centre(&area),
                theme.text,
            );
            left(
                &self.tab_replays,
                area.x + inset + widths[0] + pad,
                centre(&area),
                theme.disabled_text,
            );
        }
        let Some(scores) = details.scores else { return };
        if scores.rows[0].is_none() {
            left(
                &self.no_scores,
                parts.empty.x,
                centre(&parts.empty),
                theme.disabled_text,
            );
            return;
        }
        // Rows come in one after another when a difficulty's scores arrive (ADR-0168); a
        // refreshed list of the same difficulty animates only the rows it gained.
        let rows_now = shown;
        let stagger = ms(theme.song_score_enter_stagger_ms);
        let from = match self.motion.scores_rows {
            None => Some(0),
            Some(before) if rows_now > before => Some(before),
            _ => None,
        };
        if let Some(first) = from {
            let base = now_ns + ms(theme.song_score_enter_delay_ms);
            for i in first..MAX_LOCAL_SCORES {
                self.motion.row_since[i] = base + stagger * (i - first) as u64;
            }
        }
        self.motion.scores_rows = Some(rows_now);
        let enter_ns = ms(theme.song_score_enter_ms);
        let offset = theme.song_score_enter_offset * scale;
        let sizes = ScoreSizes::new(theme, scale);
        let (pad, gap) = (theme.song_text_pad * scale, sizes.gap);
        for (i, ((area, row), lines)) in parts
            .rows
            .iter()
            .zip(&scores.rows)
            .zip(&self.scores)
            .take(parts.row_count)
            .enumerate()
        {
            if row.is_none() {
                break;
            }
            let t = ease_out_quint(progress(self.motion.row_since[i], now_ns, enter_ns));
            let area = Rect {
                x: area.x - offset * (1.0 - t),
                ..*area
            };
            let fade = |colour: Color| faded(colour, t);
            let fill = if snapshot.score_hovered == Some(i) {
                theme.button_hover_fill
            } else {
                theme.song_search_fill
            };
            rect(&area, fade(fill), Look::Round);
            let (top, bottom) = (area.y + area.height * 0.3, area.y + area.height * 0.72);
            // The rank on a tile in its colour (ADR-0210).
            let side = area.height.min(sizes.rank) * 0.9;
            let [r, g, b] = rank_ink(row.map_or([0; 2], |r| r.rank));
            let ink_rank = Color { r, g, b, a: 1.0 };
            rect(
                &Rect {
                    x: area.x + pad / 2.0 + (sizes.rank - side) / 2.0,
                    y: centre(&area) - side / 2.0,
                    width: side,
                    height: side,
                },
                fade(faded(ink_rank, 0.16)),
                Look::Radius(8.0),
            );
            left(
                &lines.rank,
                area.x + pad / 2.0 + (sizes.rank - lines.rank.layout.width()) / 2.0,
                centre(&area),
                fade(ink_rank),
            );
            left(
                &lines.score,
                area.x + area.width - pad / 2.0 - lines.score.layout.width(),
                centre(&area),
                fade(theme.text),
            );
            let x = area.x + pad / 2.0 + sizes.rank;
            left(&lines.name, x, top, fade(theme.text));
            left(
                &lines.extra,
                x + lines.name.layout.width() + gap * 2.0,
                top,
                fade(theme.song_hint_text),
            );
            // Labelled values, as many as fit before the total score.
            let end = area.x + area.width - pad / 2.0 - lines.score.layout.width() - gap;
            let mut x = x;
            for (label, value) in [
                (&self.accuracy_label, &lines.accuracy),
                (&self.combo_label, &lines.combo),
            ] {
                let width = label.layout.width() + gap + value.layout.width();
                if x + width > end {
                    break;
                }
                left(label, x, bottom, fade(theme.song_hint_text));
                left(
                    value,
                    x + label.layout.width() + gap,
                    bottom,
                    fade(theme.text),
                );
                x += width + gap * 2.0;
            }
            if x + lines.date.layout.width() <= end {
                left(&lines.date, x, bottom, fade(theme.song_hint_text));
            }
        }
    }
}

/// The colour of a rank's tile, as `[r, g, b]`: by the first letter of the rank's name.
pub(super) fn rank_ink(rank: [u8; 2]) -> [f32; 3] {
    match rank[0] {
        b'X' => [0.90, 0.93, 1.0],
        b'S' => [1.0, 0.83, 0.42],
        b'A' => [0.55, 0.88, 0.48],
        b'B' => [0.49, 0.78, 1.0],
        b'C' => [1.0, 0.60, 0.36],
        _ => [1.0, 0.42, 0.51],
    }
}

/// Writes one score row's texts; empty ones for `None`.
fn write_score(lines: &mut ScoreLines, row: Option<&ScoreRow>) {
    for line in [
        &mut lines.rank,
        &mut lines.name,
        &mut lines.score,
        &mut lines.date,
        &mut lines.accuracy,
        &mut lines.combo,
        &mut lines.extra,
    ] {
        line.text.clear();
    }
    let Some(row) = row else { return };
    for &b in row.rank.iter().take_while(|&&b| b != 0) {
        lines.rank.text.push(char::from(b));
    }
    lines.name.text.push_str(row.player.as_str());
    push_grouped(&mut lines.score.text, row.total_score);
    push_accuracy(&mut lines.accuracy.text, row.accuracy);
    let _ = write!(lines.combo.text, "{}x", row.max_combo);
    push_date(&mut lines.date.text, row.date_ms);
    let mut mods = row.mods.iter().peekable();
    if mods.peek().is_some() {
        for (i, acronym) in mods.enumerate() {
            if i > 0 {
                lines.extra.text.push(' ');
            }
            lines.extra.text.push_str(acronym);
        }
        lines.extra.text.push_str(SEPARATOR);
        push_multiplier(&mut lines.extra.text, row.multiplier);
    }
}

/// `1,234,567`.
fn push_grouped(text: &mut String, value: u64) {
    let mut digits = [0u8; 20];
    let mut n = 0;
    let mut rest = value;
    loop {
        digits[n] = b'0' + (rest % 10) as u8;
        n += 1;
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    for (i, &d) in digits[..n].iter().rev().enumerate() {
        if i > 0 && (n - i) % 3 == 0 {
            text.push(',');
        }
        text.push(char::from(d));
    }
}

/// `98.45%`: cut, not rounded, to two decimals, so that 99.996% does not read 100.00%.
fn push_accuracy(text: &mut String, accuracy: f64) {
    let hundredths = (accuracy.clamp(0.0, 1.0) * 10_000.0 + 1e-7).floor() as u32;
    let _ = write!(text, "{}.{:02}%", hundredths / 100, hundredths % 100);
}

/// `2026-11-14 18:30` in UTC (the local time zone needs the system's database).
fn push_date(text: &mut String, unix_ms: i64) {
    let seconds = unix_ms.div_euclid(1000);
    let days = seconds.div_euclid(86_400);
    let in_day = seconds.rem_euclid(86_400);
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let _ = write!(
        text,
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        in_day / 3600,
        in_day / 60 % 60
    );
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Select/BeatmapTitleWedge.cs (updateLengthAndBpmStatistics)
/// "Length 03:25  ·  BPM 150-200 (180)".
fn write_length_bpm(text: &mut String, labels: &DetailLabels, s: &DetailStats) {
    let _ = write!(text, "{} ", labels.length);
    push_duration(text, s.length_ms);
    let _ = write!(text, "{SEPARATOR}{} ", labels.bpm);
    let _ = if s.bpm_minimum == s.bpm_maximum {
        write!(text, "{}", s.bpm_minimum)
    } else {
        write!(
            text,
            "{}-{} ({})",
            s.bpm_minimum, s.bpm_maximum, s.bpm_most_common
        )
    };
}

/// "Circles 512  ·  Sliders 300  ·  Spinners 2".
fn write_counts(text: &mut String, labels: &DetailLabels, s: &DetailStats) {
    for (i, (label, count)) in [
        (&labels.circles, s.circles),
        (&labels.sliders, s.sliders),
        (&labels.spinners, s.spinners),
    ]
    .into_iter()
    .enumerate()
    {
        if i > 0 {
            text.push_str(SEPARATOR);
        }
        let _ = write!(text, "{label} {count}");
    }
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Extensions/TimeDisplayExtensions.cs (ToFormattedDuration)
/// `mm:ss`, `hh:mm:ss` from an hour, `dd:hh:mm:ss` from a day; seconds cut, as `TimeSpan`.
fn push_duration(text: &mut String, ms: u64) {
    let seconds = ms / 1000;
    let (days, hours, minutes, seconds) = (
        seconds / 86_400,
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60,
    );
    let _ = if days > 0 {
        write!(text, "{days:02}:{hours:02}:{minutes:02}:{seconds:02}")
    } else if hours > 0 {
        write!(text, "{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        write!(text, "{minutes:02}:{seconds:02}")
    };
}

/// Formats into a fixed buffer, so that reading a float's digits does not allocate.
struct StackText {
    bytes: [u8; 32],
    len: usize,
}

impl std::fmt::Write for StackText {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let end = self.len + s.len();
        let slot = self.bytes.get_mut(self.len..end).ok_or(std::fmt::Error)?;
        slot.copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}

/// A difficulty value as lazer's `float.ToString("0.##")`: .NET rounds the float to 7
/// significant digits first, then those digits to two decimals half away from zero, and
/// drops trailing zeros.
fn push_difficulty(text: &mut String, value: f32) {
    let mut digits = StackText {
        bytes: [0; 32],
        len: 0,
    };
    // "d.dddddde-N": seven significant digits, correctly rounded.
    if !value.is_finite() || write!(digits, "{:.6e}", value.abs()).is_err() {
        return;
    }
    let written = std::str::from_utf8(&digits.bytes[..digits.len]).unwrap_or("");
    let Some((mantissa, exponent)) = written.split_once('e') else {
        return;
    };
    let Ok(exponent) = exponent.parse::<i32>() else {
        return;
    };
    let significand = mantissa
        .bytes()
        .filter(u8::is_ascii_digit)
        .fold(0_i64, |n, d| n * 10 + i64::from(d - b'0'));
    // The value is `significand * 10^(exponent - 6)`; in hundredths, `10^(exponent - 4)`.
    let shift = exponent - 4;
    let hundredths = if shift >= 0 {
        significand.saturating_mul(10_i64.saturating_pow(shift as u32))
    } else if shift > -18 {
        let divisor = 10_i64.pow((-shift) as u32);
        let (q, r) = (significand / divisor, significand % divisor);
        q + i64::from(2 * r >= divisor)
    } else {
        0
    };
    if value < 0.0 && hundredths != 0 {
        text.push('-');
    }
    let (whole, part) = (hundredths / 100, hundredths % 100);
    let _ = write!(text, "{whole}");
    match part {
        0 => {}
        p if p % 10 == 0 => {
            let _ = write!(text, ".{}", p / 10);
        }
        p => {
            let _ = write!(text, ".{p:02}");
        }
    }
}

#[cfg(test)]
#[path = "info_panel_tests.rs"]
mod tests;
