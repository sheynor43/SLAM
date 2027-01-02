//! The info panel on the left of the song select: the selected difficulty's name, its
//! statistics as labelled bars and counts, and the beatmap's best local scores (ADR-0067,
//! ADR-0125). Texts are written into reserved buffers when the data changes, so drawing
//! does not allocate once warm.

use std::fmt::Write as _;

use slam_render::Color;
use slam_render::shape::Shape;

use super::view::{DetailLabels, TEXT_CAPACITY};
use super::{
    BeatmapDetails, DetailStats, LocalScores, MAX_LOCAL_SCORES, ScoreExtra, ScoreRow,
    SongSelectLayout, SongSelectSnapshot,
};
use crate::anim::{Towards, ease_out_quint, progress};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::mod_sign::{self, ModSigns};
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
    /// The parts of the cards at `info`, the beatmap card's outer rectangle (ADR-0237): its
    /// rows are the mockup's, with a second row of chips when `chip_rows` is 2; the scores
    /// card stands a gap under the beatmap card's real height.
    pub fn new(info: &Rect, theme: &Theme, scale: f32, chip_rows: usize) -> InfoLayout {
        InfoLayout::with_rows(info, theme, scale, chip_rows.clamp(1, 2) as f32)
    }

    /// [`InfoLayout::new`] with the chips' rows as a fraction in `1.0 ..= 2.0`: while the
    /// card eases between one row and two, the parts below the chips are part way down.
    pub fn with_rows(info: &Rect, theme: &Theme, scale: f32, chip_rows: f32) -> InfoLayout {
        let m = &theme.song_mock;
        let k = theme.song_info_height_mult.clamp(0.25, 3.0);
        let (x, width) = (
            info.x + m.info_pad_x * scale,
            (info.width - 2.0 * m.info_pad_x * scale).max(0.0),
        );
        let y = std::cell::Cell::new(info.y + m.info_pad_top * scale);
        let next = |height: f32, gap: f32| {
            let rect = Rect {
                x,
                y: y.get() + gap * scale * k,
                width,
                height: height * scale * k,
            };
            y.set(rect.y + rect.height);
            rect
        };
        let name = next(m.info_title_font * TITLE_LINE, 0.0);
        let artist = next(m.info_artist_font * ARTIST_LINE, m.info_gap_artist);
        let meta = next(m.info_artist_font * 1.4, m.info_gap_meta);
        let stats = next(m.info_chip_height, m.info_gap_chips);
        let counts = next(m.info_chip_height, m.info_chip_gap);
        // The second row is in the flow only when the chips need it, by its part.
        let second = (chip_rows - 1.0).clamp(0.0, 1.0);
        let stats_bottom = stats.y + stats.height;
        y.set(stats_bottom + (y.get() - stats_bottom) * second);
        let label_width = m.info_label_width * scale;
        let value_width = m.info_value_width * scale;
        let bar_gap = m.info_bar_gap * scale;
        let first = y.get() + m.info_gap_bars * scale * k;
        let bars = std::array::from_fn(|i| {
            let row = Rect {
                x,
                y: first + i as f32 * m.info_bar_pitch * scale * k,
                width,
                height: m.info_bar_row * scale * k,
            };
            let track_height = (theme.song_bar_height * scale).min(row.height);
            BarLayout {
                label: Rect {
                    width: label_width,
                    ..row
                },
                track: Rect {
                    x: row.x + label_width + bar_gap,
                    y: row.y + (row.height - track_height) / 2.0,
                    width: (row.width - label_width - value_width - 2.0 * bar_gap).max(0.0),
                    height: track_height,
                },
                value: Rect {
                    x: row.x + row.width - value_width,
                    width: value_width,
                    ..row
                },
            }
        });
        // The scores card stands under the beatmap card, a gap below its last bar and padding.
        let bars_bottom = bars[3].label.y + bars[3].label.height;
        let card_top = bars_bottom + m.info_pad_bottom * scale + cards_gap(info, theme, scale);
        let scores_x = info.x + m.scores_pad_x * scale;
        let scores_width = (info.width - 2.0 * m.scores_pad_x * scale).max(0.0);
        let scores_title = Rect {
            x: scores_x,
            y: card_top + m.scores_pad_top * scale,
            width: scores_width,
            height: m.scores_tab_height * scale,
        };
        let pitch = (m.score_row + m.score_row_gap) * scale * k;
        let top = scores_title.y + scores_title.height + m.scores_list_gap * scale;
        let rows = std::array::from_fn(|i| Rect {
            x: scores_x,
            y: top + i as f32 * pitch,
            width: scores_width,
            height: m.score_row * scale * k,
        });
        // The plate of the selected mods stands under the list (ADR-0324), there or not: the
        // rows do not change with the mods.
        let bottom = info.y + info.height - m.plate_height * scale;
        let row_count = (((bottom - top + m.score_row_gap * scale) / pitch)
            .floor()
            .max(0.0) as usize)
            .min(MAX_LOCAL_SCORES);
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
                height: m.info_chip_height * scale,
                ..rows[0]
            },
        }
    }
}

/// The gap between the beatmap card and the scores card: the one between the toolbar and the
/// top of the beatmap card (the mockup's `content_top` less the toolbar), never narrower than
/// the gap between two set cards, in pixels. Falls back to the mockup's own gap when `info`
/// does not stand under a toolbar.
pub(super) fn cards_gap(info: &Rect, theme: &Theme, scale: f32) -> f32 {
    let under_toolbar = info.y - theme.toolbar_extent() * scale;
    if under_toolbar > 0.0 {
        under_toolbar.max(theme.song_mock.set_gap * scale)
    } else {
        theme.song_mock.scores_gap * scale
    }
}

/// Line heights of the title and artist as parts of their size (the mockup's).
const TITLE_LINE: f32 = 1.1;
const ARTIST_LINE: f32 = 1.3;

/// Sizes of a score card's parts at one scale.
struct ScoreSizes {
    score: f32,
    caption: f32,
    value: f32,
    place: f32,
    letter: f32,
    /// Width of the rank badge's column, and the gap between neighbouring texts.
    rank: f32,
    gap: f32,
}

impl ScoreSizes {
    fn new(theme: &Theme, scale: f32) -> ScoreSizes {
        let m = &theme.song_mock;
        ScoreSizes {
            score: m.score_points_font * scale,
            caption: m.score_sub_font * scale,
            value: m.score_name_font * scale,
            place: m.score_place_font * scale,
            letter: m.score_rank_font * scale,
            rank: m.score_rank * scale,
            gap: m.score_gap * scale,
        }
    }
}

/// The texts of one score card.
struct ScoreLines {
    /// Its place in the list.
    place: Line,
    rank: Line,
    /// The player's name, at the top left of the card (ADR-0210).
    name: Line,
    /// The total score at the card's right, and the performance under it.
    score: Line,
    pp: Line,
    /// "Accuracy · combo · date" under the name, and the width it is laid out in.
    sub: Line,
    sub_room: f32,
    /// The mods, a badge after the name.
    extra: ModSigns,
    /// The room the mods have beside the name.
    extra_room: f32,
}

impl ScoreLines {
    fn new() -> ScoreLines {
        let line = || {
            let mut line = Line::new("");
            line.text.reserve(TEXT_CAPACITY);
            line
        };
        ScoreLines {
            place: line(),
            rank: line(),
            name: line(),
            score: line(),
            pp: line(),
            sub: line(),
            sub_room: f32::INFINITY,
            extra: ModSigns::new(),
            extra_room: 0.0,
        }
    }

    fn lines(&self) -> [&Line; 6] {
        [
            &self.place,
            &self.rank,
            &self.name,
            &self.score,
            &self.pp,
            &self.sub,
        ]
    }
}

/// The middle of a score card's two lines, as parts of its height.
const SCORE_TOP_LINE: f32 = 0.34;
const SCORE_BOTTOM_LINE: f32 = 0.69;
/// The name's middle and the middle of the figures' two lines where they wrap.
const SCORE_TOP_LINE_WRAPPED: f32 = 0.22;
const SCORE_BOTTOM_LINE_WRAPPED: f32 = 0.65;

/// Between the figures of a score's second line.
const DOT: &str = " \u{b7} ";

/// How much bigger than the token the set's title and artist are on the panel (ADR-0210).
const TITLE_GROW: f32 = 1.0;
const ARTIST_GROW: f32 = 1.0;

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
pub(crate) fn push_star_pill(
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
    let colour = crate::star_colour::for_stars(stars);
    if crate::star_colour::is_dark(colour) {
        // As dark as the card: a light 1 px ring, the pill's own colour inside it.
        rect(&pill, crate::star_colour::accent_for(colour), Look::Pill);
        let ring = scale.max(1.0);
        rect(
            &Rect {
                x: pill.x + ring,
                y: pill.y + ring,
                width: (pill.width - 2.0 * ring).max(0.0),
                height: (pill.height - 2.0 * ring).max(0.0),
            },
            colour,
            Look::Pill,
        );
    } else {
        rect(&pill, colour, Look::Pill);
    }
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
pub(crate) fn star_pill_width(line: &Line, theme: &Theme, scale: f32) -> f32 {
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
    /// The values on their way to those, as drawn, and the numbers they are laid out for.
    chip_rolled: [Line; CHIPS],
    chip_numbers: Option<DetailStats>,
    /// The statistics the chips go to; those of the last selection until the next ones are
    /// read.
    chip_stats: Option<DetailStats>,
    /// The scores card's tabs.
    tab_local: Line,
    tab_replays: Line,
    /// The selection and list generation the name and artist are written for.
    name_for: Option<(u64, Option<(usize, usize)>)>,
    /// Whether the set's title, artist and mapper are laid out at the current size: they
    /// are laid out again only when their text changes or the size does.
    set_laid: bool,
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
    /// The difficulty's name laid out whole, and the width it is cut to (NaN: whole): it
    /// gives way to the mapper at the right end of its row.
    diff_natural: f32,
    diff_cut: f32,
    /// The bars and colour moving to the selection's, and its texts fading in (ADR-0156).
    motion: InfoMotion,
}

/// The numbers of the chips: the length in seconds, the BPM's least, most and most common,
/// the circles, sliders and spinners.
const CHIP_NUMBERS: usize = 7;
/// How long the last selection's chips stay while the next one's statistics are read.
const CHIPS_WAIT_NS: u64 = 400_000_000;

fn chip_numbers(s: &DetailStats) -> [f32; CHIP_NUMBERS] {
    [
        (s.length_ms / 1000) as f32,
        s.bpm_minimum as f32,
        s.bpm_maximum as f32,
        s.bpm_most_common as f32,
        s.circles as f32,
        s.sliders as f32,
        s.spinners as f32,
    ]
}

/// The info panel's animation state, kept by the draw side with the frame's time.
#[derive(Clone, Copy, Debug, Default)]
struct InfoMotion {
    /// The difficulty the texts are for, by its key in the list; `None` before the first.
    shown: Option<u64>,
    /// When the texts of the shown difficulty started to fade in.
    texts_since: u64,
    /// The set the title, artist and mapper are for, by its key; they fade in only when
    /// it changes, not with another difficulty of the same set.
    set_shown: Option<u64>,
    /// When the set's texts started to fade in.
    set_since: u64,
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
    /// The chips' numbers and widths on their way to the selection's, whether they had some
    /// to start from, how far the chips are in, and since when there is nothing to show.
    chips: [Towards; CHIP_NUMBERS],
    chip_widths: [Towards; CHIPS],
    chips_started: bool,
    chips_in: Towards,
    chips_unknown: Option<u64>,
    /// How many rows of chips the card makes room for, easing between one and two so the
    /// card (and the scores card under it) grows and shrinks smoothly; whether it had a
    /// value to start from.
    chip_rows: Towards,
    rows_sized: bool,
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
    /// How far each card is lit by the pointer.
    hover: [Towards; MAX_LOCAL_SCORES],
}

impl InfoPanel {
    /// Goes on with the motion of the panel this one takes the place of.
    pub(super) fn carry_motion(&mut self, old: &InfoPanel) {
        self.motion = old.motion;
    }

    /// How many rows the chips laid out now take in `layout`'s card, counted as
    /// [`measure_chip_rows`] counts them. Does not allocate.
    pub(super) fn chip_rows(&self, theme: &Theme, layout: &SongSelectLayout) -> usize {
        let shown = self
            .chip_labels
            .iter()
            .zip(&self.chip_values)
            .filter(|(_, value)| !value.text.is_empty())
            .map(|(label, value)| (label.layout.width(), value.layout.width()));
        if self.chip_values.iter().all(|v| v.text.is_empty()) {
            return 1;
        }
        rows_for(&theme.song_select(), layout, shown)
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
            chip_rolled: std::array::from_fn(|_| line()),
            chip_numbers: None,
            chip_stats: None,
            tab_local: Line::new(&labels.tab_local),
            tab_replays: Line::new(&labels.tab_replays),
            name_for: None,
            set_laid: false,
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
            diff_natural: 0.0,
            diff_cut: f32::NAN,
            motion: InfoMotion::default(),
        }
    }

    /// Lays the static texts out for `scale` and forgets what the others showed.
    pub(super) fn lay_out(&mut self, type_setter: &mut Typesetter, theme: &Theme, scale: f32) {
        let detail = theme.song_mock.info_detail_font * scale;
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
        for line in &mut self.chip_labels {
            type_setter.lay_out(line, detail);
        }
        type_setter.lay_out(
            &mut self.mapped_by,
            theme.song_mock.info_mapper_font * scale,
        );
        type_setter.lay_out_face(&mut self.tab_local, theme.semibold_face(detail));
        type_setter.lay_out(&mut self.tab_replays, detail);
        self.name_for = None;
        self.set_laid = false;
        self.details_for = None;
        self.chip_numbers = None;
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
            .chain(&self.chip_rolled)
            .chain(self.scores.iter().flat_map(ScoreLines::lines))
    }

    /// Writes the texts that differ from the ones shown; they ride
    /// when they do not fit (ADR-0168).
    pub(super) fn refresh(
        &mut self,
        type_setter: &mut Typesetter,
        theme: &Theme,
        layout: &SongSelectLayout,
        snapshot: &SongSelectSnapshot,
    ) {
        let scale = layout.scale;
        let (title, artist_size, detail) = (
            theme.song_mock.info_title_font * scale,
            theme.song_mock.info_artist_font * scale,
            theme.song_mock.info_detail_font * scale,
        );
        let key = (snapshot.generation, snapshot.selected);
        if self.name_for != Some(key) {
            self.name_for = Some(key);
            self.stars.text.clear();
            self.diff.text.clear();
            let set = snapshot
                .selected
                .and_then(|(s, d)| Some((snapshot.list.sets.get(s)?, d)));
            if let Some((set, difficulty)) = set
                && let Some(d) = set.difficulties.get(difficulty)
            {
                self.diff.text.push_str(&d.version);
                self.rolled_stars = NOT_SHOWN;
                if let Some(stars) = d.stars {
                    super::push_stars(&mut self.stars.text, stars);
                    self.rolled_stars = hundredths(stars);
                }
            }
            // The set's texts are laid out again only when they change: another difficulty
            // of the same set keeps its title, artist and mapper as they are drawn.
            let (title_text, artist_text, mapper_text) = set.map_or(("", "", ""), |(set, _)| {
                (
                    set.title.as_str(),
                    set.artist.as_str(),
                    set.creator.as_str(),
                )
            });
            // Lazer's wedge: the pill Bold, the title Regular, the artist SemiBold
            // (ADR-0174).
            type_setter.lay_out_face(&mut self.stars, theme.heading_face(detail));
            if !self.set_laid || self.name.text != title_text {
                self.name.text.clear();
                self.name.text.push_str(title_text);
                type_setter.lay_out_face(&mut self.name, theme.semibold_face(title * TITLE_GROW));
                self.natural[0] = self.name.layout.width();
                self.cut[0] = f32::NAN;
            }
            if !self.set_laid || self.artist.text != artist_text {
                self.artist.text.clear();
                self.artist.text.push_str(artist_text);
                type_setter.lay_out_face(
                    &mut self.artist,
                    theme.regular_face(artist_size * ARTIST_GROW),
                );
                self.natural[1] = self.artist.layout.width();
                self.cut[1] = f32::NAN;
            }
            type_setter.lay_out_face(
                &mut self.diff,
                theme.semibold_face(theme.song_mock.info_diff_font * scale),
            );
            if !self.set_laid || self.mapper.text != mapper_text {
                self.mapper.text.clear();
                self.mapper.text.push_str(mapper_text);
                type_setter.lay_out_face(
                    &mut self.mapper,
                    theme.semibold_face(theme.song_mock.info_mapper_font * scale),
                );
            }
            self.set_laid = true;
            self.diff_natural = self.diff.layout.width();
            self.diff_cut = f32::NAN;
        }
        if self.details_for != Some(snapshot.details) {
            self.details_for = Some(snapshot.details);
            self.write_details(snapshot.details.as_ref());
            for line in [&mut self.stats, &mut self.counts] {
                type_setter.lay_out(line, detail);
            }
            for line in &mut self.values {
                type_setter.lay_out_face(line, theme.semibold_face(detail));
            }
            for line in &mut self.chip_values {
                type_setter.lay_out_face(line, theme.semibold_face(detail));
            }
            self.natural[2] = self.stats.layout.width();
            self.natural[3] = self.counts.layout.width();
            self.cut[2..].fill(f32::NAN);
        }
        let scores = snapshot.details.and_then(|d| d.scores);
        if self.scores_for != Some(scores) {
            self.scores_for = Some(scores);
            let rows = scores.map(|s| s.rows).unwrap_or_default();
            let extras = scores.map(|s| s.extra).unwrap_or_default();
            let parts = InfoLayout::new(&layout.info, theme, scale, layout.chip_rows);
            let sizes = ScoreSizes::new(theme, scale);
            let gap = sizes.gap;
            let m = &theme.song_mock;
            for (i, (lines, row)) in self.scores.iter_mut().zip(rows).enumerate() {
                write_score(lines, i, row.as_ref(), &extras[i], &self.labels);
                type_setter.lay_out_face(&mut lines.place, theme.semibold_face(sizes.place));
                type_setter.lay_out_face(&mut lines.rank, theme.heading_face(sizes.letter));
                type_setter.lay_out_face(&mut lines.name, theme.semibold_face(sizes.value));
                type_setter.lay_out_face(&mut lines.score, theme.semibold_face(sizes.score));
                type_setter.lay_out(&mut lines.pp, sizes.caption);
                type_setter.lay_out(&mut lines.sub, sizes.caption);
                lines.sub_room = f32::INFINITY;
                // The mods take what the name leaves before the score.
                let lead = (m.score_pad_left + m.score_place + m.score_pad) * scale;
                let column = (parts.rows[0].width
                    - lead
                    - sizes.rank
                    - lines.score.layout.width()
                    - 3.0 * gap)
                    .max(0.0);
                let used = lines.name.layout.width() + m.score_badge_gap * scale;
                lines.extra_room = (column - used).max(0.0);
                let mods = row.as_ref().map(|row| row.mods).unwrap_or_default();
                let face = theme.heading_face(m.mod_badge_font * scale);
                lines.extra.set(type_setter, face, &mods);
            }
        }
    }

    fn write_details(&mut self, details: Option<&BeatmapDetails>) {
        self.stats.text.clear();
        self.counts.text.clear();
        for line in &mut self.values {
            line.text.clear();
        }
        let Some(d) = details else { return };
        if let Some(s) = d.stats {
            for line in &mut self.chip_values {
                line.text.clear();
            }
            self.chip_stats = Some(s);
            write_length_bpm(&mut self.stats.text, &self.labels, &s);
            write_counts(&mut self.counts.text, &self.labels, &s);
            let [length, bpm, circles, sliders, spinners] = &mut self.chip_values;
            write_chip_values(
                [
                    &mut length.text,
                    &mut bpm.text,
                    &mut circles.text,
                    &mut sliders.text,
                    &mut spinners.text,
                ],
                &s,
            );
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
        let detail = theme.song_mock.info_detail_font * scale;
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
                    type_setter.lay_out_face(&mut self.values[i], theme.semibold_face(detail));
                }
            }
        }
    }

    /// Moves the chips' numbers and widths to the selection's statistics `stats`, as the bars
    /// move, and lays out the values that changed. The last selection's stay for
    /// [`CHIPS_WAIT_NS`] while the next one's are read, then the chips fade. Returns each
    /// chip's width of its value, and how far the chips are in. Does not allocate once the
    /// texts have their room.
    fn roll_chips(
        &mut self,
        type_setter: &mut Typesetter,
        theme: &Theme,
        scale: f32,
        stats: Option<DetailStats>,
        now_ns: u64,
        (move_ns, fade_ns): (u64, u64),
    ) -> ([f32; CHIPS], f32) {
        let motion = &mut self.motion;
        let widths: [f32; CHIPS] = std::array::from_fn(|i| self.chip_values[i].layout.width());
        let shown = |motion: &InfoMotion| {
            motion
                .chips
                .map(|n| n.at(now_ns, move_ns, ease_out_quint).round().max(0.0))
        };
        if stats.is_some() {
            motion.chips_unknown = None;
        }
        let known = stats.is_some()
            || now_ns.saturating_sub(*motion.chips_unknown.get_or_insert(now_ns)) < CHIPS_WAIT_NS;
        let Some(target) = self.chip_stats else {
            return ([0.0; CHIPS], 0.0);
        };
        let numbers = chip_numbers(&target);
        if motion.chips_started {
            for (n, to) in motion.chips.iter_mut().zip(numbers) {
                n.aim(to, now_ns, move_ns, ease_out_quint);
            }
            for (w, to) in motion.chip_widths.iter_mut().zip(widths) {
                w.aim(to, now_ns, move_ns, ease_out_quint);
            }
            let to = f32::from(u8::from(known));
            motion.chips_in.aim(to, now_ns, fade_ns, ease_out_quint);
        } else {
            motion.chips = numbers.map(|n| Towards::rest(n, now_ns));
            motion.chip_widths = widths.map(|w| Towards::rest(w, now_ns));
            motion.chips_in = Towards::rest(1.0, now_ns);
            motion.chips_started = true;
        }
        let alpha = motion.chips_in.at(now_ns, fade_ns, ease_out_quint);
        if !known && alpha <= 0.0 {
            // Gone: the next ones start from themselves.
            motion.chips_started = false;
            self.chip_stats = None;
            self.chip_numbers = None;
            for line in self.chip_values.iter_mut().chain(&mut self.chip_rolled) {
                line.text.clear();
            }
            return ([0.0; CHIPS], 0.0);
        }
        let [seconds, least, most, common, circles, sliders, spinners] = shown(motion);
        let now = DetailStats {
            length_ms: seconds as u64 * 1000,
            bpm_minimum: least as i32,
            bpm_maximum: most as i32,
            bpm_most_common: common as i32,
            circles: circles as u32,
            sliders: sliders as u32,
            spinners: spinners as u32,
        };
        if self.chip_numbers != Some(now) {
            self.chip_numbers = Some(now);
            for line in &mut self.chip_rolled {
                line.text.clear();
            }
            write_chip_values(self.chip_rolled.each_mut().map(|line| &mut line.text), &now);
            let face = theme.semibold_face(theme.song_mock.info_detail_font * scale);
            for line in &mut self.chip_rolled {
                type_setter.lay_out_face(line, face);
            }
        }
        let widths = motion
            .chip_widths
            .map(|w| w.at(now_ns, move_ns, ease_out_quint));
        (widths, alpha)
    }

    /// Lays the difficulty's name out cut to `room` when it does not fit there (its row
    /// also holds the mapper), whole otherwise. Does not allocate once the line has room.
    fn fit_diff(&mut self, type_setter: &mut Typesetter, theme: &Theme, scale: f32, room: f32) {
        let wanted = if self.diff_natural <= room {
            f32::INFINITY
        } else {
            room
        };
        if self.diff_cut == wanted {
            return;
        }
        self.diff_cut = wanted;
        let face = theme.semibold_face(theme.song_mock.info_diff_font * scale);
        if wanted.is_infinite() {
            type_setter.lay_out_face(&mut self.diff, face);
        } else {
            type_setter.lay_out_ellipsis(&mut self.diff, face, wanted, 1);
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
            theme.song_mock.info_title_font * scale,
            theme.song_mock.info_artist_font * scale,
            theme.song_mock.info_detail_font * scale,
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

    /// [`InfoPanel::push_shapes`] without the card shapes (their plates, the band): for the
    /// tests, which look at the texts and the fills.
    #[cfg(test)]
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
        let white = slam_render::atlas::AtlasRegion {
            texture: slam_render::textures::TextureId(0),
            origin: slam_render::Origin::new(0, 0),
            size: slam_render::Extent::new(1, 1),
            uv: slam_render::atlas::UvRect::FULL,
        };
        // The cards' shapes come back as the fills the tests count: a panel is a
        // `Look::Panel`, a score card a `Look::Radius` of its radius, the band a
        // `Look::Plain`; shadows and glows are left out.
        let row_radius = theme.song_mock.score_radius;
        let row_pixels = row_radius * layout.scale;
        let rect = std::cell::RefCell::new(rect);
        let mut shapes = |s: &Shape, _band: Option<(f32, f32)>| {
            if s.shadow || s.glow > 0.0 {
                return;
            }
            let area = Rect {
                x: s.position[0],
                y: s.position[1],
                width: s.size[0],
                height: s.size[1],
            };
            let look = if s.gradient.is_some() {
                Look::Plain
            } else if (s.radius - row_pixels).abs() < 0.01 {
                Look::Radius(row_radius)
            } else {
                Look::Panel
            };
            (rect.borrow_mut())(&area, s.colour, look);
        };
        self.push_shapes(
            type_setter,
            layout,
            theme,
            snapshot,
            now_ns,
            &mut |r, c, l| (rect.borrow_mut())(r, c, l),
            left,
            &mut shapes,
            white,
        );
    }

    /// Draws the panel at the layer's `opacity`. `rect` fills (fading the colour by the
    /// opacity), `left` draws a line left-aligned at `(x, centre_y)`.
    /// Two wedges after lazer's (ADR-0136): the difficulty's, outlined in its star colour,
    /// and the local scores' below it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_shapes(
        &mut self,
        type_setter: &mut Typesetter,
        layout: &SongSelectLayout,
        theme: &Theme,
        snapshot: &SongSelectSnapshot,
        now_ns: u64,
        rect: &mut impl FnMut(&Rect, Color, Look),
        left: &mut impl FnMut(&Line, f32, f32, Color),
        shape: &mut impl FnMut(&Shape, Option<(f32, f32)>),
        white: slam_render::atlas::AtlasRegion,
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
        // The card's height follows its chips' rows by easing, not by a jump.
        let rows_to = layout.chip_rows.clamp(1, 2) as f32;
        let rows_ns = ms(theme.song_board_ms);
        if !self.motion.rows_sized {
            self.motion.chip_rows = Towards::rest(rows_to, now_ns);
            self.motion.rows_sized = true;
        }
        self.motion
            .chip_rows
            .aim(rows_to, now_ns, rows_ns, ease_out_quint);
        let rows_now = self
            .motion
            .chip_rows
            .at(now_ns, rows_ns, ease_out_quint)
            .clamp(1.0, 2.0);
        let parts = InfoLayout::with_rows(&info, theme, scale, rows_now);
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
            (Some(_), stars) => stars.map_or(theme.accent, |s| {
                crate::star_colour::accent_for(crate::star_colour::for_stars(s))
            }),
        };
        // Another difficulty: its texts fade in, the bars and colour move to it (ADR-0156).
        let key = snapshot.selected.and_then(|(set, difficulty)| {
            let row = snapshot.list.sets.get(set)?.difficulties.get(difficulty)?;
            Some(row.key)
        });
        let set_key = snapshot
            .selected
            .and_then(|(set, _)| Some(snapshot.list.sets.get(set)?.key));
        let motion = &mut self.motion;
        if set_key != motion.set_shown {
            motion.set_since = if motion.set_shown.is_some() {
                now_ns
            } else {
                0
            };
            motion.set_shown = set_key;
        }
        if key != motion.shown {
            // The first difficulty shows at once.
            motion.texts_since = if motion.shown.is_some() { now_ns } else { 0 };
            motion.shown = key;
            // The score rows come in again.
            motion.scores_key = key;
            motion.scores_rows = None;
        }
        let texts = ease_out_quint(progress(motion.texts_since, now_ns, fade_ns));
        let set_texts = ease_out_quint(progress(motion.set_since, now_ns, fade_ns));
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
        let (chip_widths, chips_in) = self.roll_chips(
            type_setter,
            theme,
            scale,
            snapshot.details.and_then(|d| d.stats),
            now_ns,
            (move_ns, fade_ns),
        );
        let ink = |colour: Color| faded(colour, texts);
        let set_ink = |colour: Color| faded(colour, set_texts);
        // `rect` fades the fill with the layer; the outline is the look's, faded here, so it
        // leaves with the screen.
        let m = &theme.song_mock;
        // The beatmap card (ADR-0237), down to the last bar and the padding; the bars rise into
        // the second row of chips when the chips fit one.
        let chips_shift = 0.0;
        let wedge = Rect {
            x: info.x,
            y: info.y,
            width: info.width,
            height: parts.bars[3].label.y + parts.bars[3].label.height - info.y
                + m.info_pad_bottom * scale
                + chips_shift,
        };
        // The scores card, down to the last row shown.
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
            y: parts.scores_title.y - m.scores_pad_top * scale,
            width: wedge.width,
            height: self.motion.board.at(now_ns, board_ns, ease_out_quint)
                + (m.scores_pad_top + m.scores_pad_bottom) * scale,
        };
        if !self.motion.sized {
            self.motion.width = Towards::rest(wanted, now_ns);
            self.motion.sized = true;
        }
        // Two flat cards (ADR-0237): the beatmap's, with a thin band of the difficulty's
        // colour fading out along its top, and the scores'.
        let panel_fill = |alpha: f32| Color {
            a: alpha,
            ..theme.bg[0]
        };
        super::card::push_panel(
            &mut |s| shape(s, None),
            white,
            &wedge,
            m.info_radius * scale,
            panel_fill(0.86),
            &[m.shadow_info],
            scale,
        );
        if snapshot.details.is_some() {
            super::card::push_panel(
                &mut |s| shape(s, None),
                white,
                &board,
                m.info_radius * scale,
                panel_fill(0.80),
                &[m.shadow_scores],
                scale,
            );
        }
        {
            // The band along the top: the card's own rounded shape in the difficulty's colour
            // fading to the right, cut to its top few pixels, so the corner rounds it.
            let band = Shape {
                gradient: Some(slam_render::shape::Gradient::Horizontal(Color {
                    a: 0.0,
                    ..outline
                })),
                radius: m.info_radius * scale,
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [wedge.x, wedge.y],
                    [wedge.width, wedge.height],
                    Color { a: 1.0, ..outline },
                )
            };
            shape(&band, Some((wedge.y, wedge.y + m.info_band * scale)));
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
            set_ink(theme.text),
        );
        left(
            &self.artist,
            parts.artist.x,
            centre(&parts.artist),
            set_ink(faded(theme.text, 0.75)),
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
        self.fit_diff(type_setter, theme, scale, room);
        left(&self.diff, x, meta_y, ink(theme.text));
        left(&self.mapper, mapper_x, meta_y, set_ink(theme.text));
        left(
            &self.mapped_by,
            mapper_x - by,
            meta_y,
            set_ink(theme.song_hint_text),
        );
        let Some(details) = snapshot.details else {
            return;
        };
        let dim = super::filter_view::dim(theme);
        // The bars: a dim name, a track with the primary colour's fill, the value.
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
            left(&self.bar_labels[i], bar.label.x, centre(&bar.label), dim);
            rect(&bar.track, theme.bg[3], Look::Pill);
            let fraction = shown_bars[i];
            rect(
                &Rect {
                    width: bar.track.width * fraction,
                    ..bar.track
                },
                theme.primary,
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
        // The chips of the length, BPM and counts flow over the two rows.
        {
            let pad = m.info_chip_pad * scale;
            let gap = m.info_chip_gap * scale;
            let rows = [&parts.stats, &parts.counts];
            let mut row = 0;
            let mut x = rows[0].x;
            for ((label, value), wide) in self
                .chip_labels
                .iter()
                .zip(&self.chip_rolled)
                .zip(chip_widths)
            {
                if value.text.is_empty() {
                    continue;
                }
                let width = label.layout.width() + m.chip_label_gap * scale + wide + 2.0 * pad;
                if layout.chip_rows >= 2
                    && x + width > rows[row].x + rows[row].width
                    && x > rows[row].x
                    && row == 0
                {
                    row = 1;
                    x = rows[1].x;
                }
                let area = rows[row];
                // The second row fades in as the card makes room for it.
                let row_alpha = if row == 1 {
                    (rows_now - 1.0).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let height =
                    label.layout.height().max(value.layout.height()) + m.chip_pad_y * scale;
                let y = centre(area);
                rect(
                    &Rect {
                        x,
                        y: y - height / 2.0,
                        width,
                        height,
                    },
                    faded(theme.bg[3], chips_in * row_alpha),
                    Look::Radius(m.info_chip_radius),
                );
                // The numbers move: the chips do not fade with another selection's texts.
                let chip_ink = |colour: Color| faded(colour, chips_in * row_alpha);
                left(label, x + pad, y, chip_ink(dim));
                left(
                    value,
                    x + pad + label.layout.width() + m.chip_label_gap * scale,
                    y,
                    chip_ink(theme.text),
                );
                x += width + gap;
            }
        }
        // The tabs of the scores card: the active one on its own pill; the replays have no
        // list yet.
        {
            let area = parts.scores_title;
            let pad = m.tab_pad * scale;
            let local = self.tab_local.layout.width() + 2.0 * pad;
            rect(
                &Rect {
                    width: local,
                    ..area
                },
                theme.bg[4],
                Look::Radius(m.tab_item_radius),
            );
            left(&self.tab_local, area.x + pad, centre(&area), theme.text);
            left(
                &self.tab_replays,
                area.x + local + m.tab_gap * scale + pad,
                centre(&area),
                dim,
            );
        }
        let Some(scores) = details.scores else { return };
        if scores.rows[0].is_none() {
            let empty = parts.empty;
            left(
                &self.no_scores,
                empty.x + m.score_pad * scale,
                centre(&empty),
                dim,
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
        // A card: its place, the rank tile, the name with its mods over the figures, the
        // score over the performance (ADR-0237); the hovered one is lighter and lifted.
        let row_pad = m.score_pad * scale;
        let hover_ns = ms(theme.footer_hover_ms);
        for (i, ((area, row), lines)) in parts
            .rows
            .iter()
            .zip(&scores.rows)
            .zip(&mut self.scores)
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
            let target = f32::from(u8::from(snapshot.score_hovered == Some(i)));
            self.motion.hover[i].aim(target, now_ns, hover_ns, ease_out_quint);
            let lit = self.motion.hover[i].at(now_ns, hover_ns, ease_out_quint);
            let shadow = crate::theme::Shadow {
                alpha: m.shadow_row.alpha * lit * t,
                ..m.shadow_row
            };
            super::card::push_panel(
                &mut |s| shape(s, None),
                white,
                &area,
                m.score_radius * scale,
                fade(mix(theme.bg[4], theme.bg[2], lit)),
                if lit > 0.0 {
                    std::slice::from_ref(&shadow)
                } else {
                    &[]
                },
                scale,
            );
            // The place, right-aligned in its column.
            let place_right = area.x + (m.score_pad_left + m.score_place) * scale;
            left(
                &lines.place,
                place_right - lines.place.layout.width(),
                centre(&area),
                fade(faded(theme.text, 0.4)),
            );
            // The rank on a tile in its colour.
            let side = sizes.rank;
            let [r, g, b] = rank_ink(row.map_or([0; 2], |r| r.rank));
            let ink_rank = Color { r, g, b, a: 1.0 };
            let tile_x = place_right + m.score_gap * scale;
            rect(
                &Rect {
                    x: tile_x,
                    y: centre(&area) - side / 2.0,
                    width: side,
                    height: side,
                },
                fade(faded(ink_rank, 0.2)),
                Look::Radius(m.score_tile_radius),
            );
            left(
                &lines.rank,
                tile_x + (side - lines.rank.layout.width()) / 2.0,
                centre(&area),
                fade(ink_rank),
            );
            // Two lines, evenly about the card's middle.
            let (top, bottom) = (
                area.y + area.height * SCORE_TOP_LINE,
                area.y + area.height * SCORE_BOTTOM_LINE,
            );
            let right = area.x + area.width - row_pad;
            let score_y = if lines.pp.text.is_empty() {
                centre(&area)
            } else {
                top
            };
            left(
                &lines.score,
                right - lines.score.layout.width(),
                score_y,
                fade(theme.text),
            );
            if !lines.pp.text.is_empty() {
                left(
                    &lines.pp,
                    right - lines.pp.layout.width(),
                    bottom,
                    fade(dim),
                );
            }
            let x = tile_x + side + m.score_gap * scale;
            // The date is never dropped: where the figures do not fit left of the
            // performance, they wrap to a second line and the name moves up.
            let taken = match lines.pp.text.is_empty() {
                true => 0.0,
                false => lines.pp.layout.width() + m.score_gap * scale,
            };
            let room = (right - taken - x).max(0.0);
            if (lines.sub_room - room).abs() > 0.5 {
                lines.sub_room = room;
                type_setter.lay_out_ellipsis(
                    &mut lines.sub,
                    theme.regular_face(sizes.caption),
                    room,
                    2,
                );
            }
            let (top, bottom) = if lines.sub.layout.lines().len() > 1 {
                (
                    area.y + area.height * SCORE_TOP_LINE_WRAPPED,
                    area.y + area.height * SCORE_BOTTOM_LINE_WRAPPED,
                )
            } else {
                (top, bottom)
            };
            left(&lines.name, x, top, fade(theme.text));
            left(&lines.sub, x, bottom, fade(dim));
            let from = x + lines.name.layout.width() + m.score_badge_gap * scale;
            let limit = from + lines.extra_room;
            lines.extra.place(from, top, limit, |line, area, column| {
                let radius = mod_sign::radius(area.height) / scale;
                rect(
                    &area,
                    fade(mod_sign::plate(theme, column)),
                    Look::Radius(radius),
                );
                let at = area.x + (area.width - line.layout.width()) / 2.0;
                left(line, at, top, fade(mod_sign::ink(theme, column)));
            });
        }
    }
}

/// `from` to `to` by `t`; `mix(a, b, 0.0)` is `b`.
fn mix(to: Color, from: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let step = |a: f32, b: f32| a + (b - a) * t;
    Color {
        r: step(from.r, to.r),
        g: step(from.g, to.g),
        b: step(from.b, to.b),
        a: step(from.a, to.a),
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

/// Writes one score card's texts; empty ones for `None`.
fn write_score(
    lines: &mut ScoreLines,
    index: usize,
    row: Option<&ScoreRow>,
    extra: &ScoreExtra,
    labels: &DetailLabels,
) {
    for line in [
        &mut lines.place,
        &mut lines.rank,
        &mut lines.name,
        &mut lines.score,
        &mut lines.pp,
        &mut lines.sub,
    ] {
        line.text.clear();
    }
    let Some(row) = row else { return };
    let _ = write!(lines.place.text, "{}", index + 1);
    for &b in row.rank.iter().take_while(|&&b| b != 0) {
        lines.rank.text.push(char::from(b));
    }
    lines.name.text.push_str(row.player.display(&labels.guest));
    push_grouped(&mut lines.score.text, row.total_score);
    if let Some(pp) = extra.pp {
        super::push_pp(&mut lines.pp.text, pp, &labels.pp_suffix);
    }
    push_accuracy(&mut lines.sub.text, row.accuracy);
    let _ = write!(lines.sub.text, "{DOT}{}x{DOT}", row.max_combo);
    push_date(&mut lines.sub.text, local_day(row, extra), labels);
}

/// The local day of a score; the day in UTC where the zone was not read.
pub(super) fn local_day(row: &ScoreRow, extra: &ScoreExtra) -> i64 {
    extra
        .local
        .map_or(row.date_ms.div_euclid(86_400_000), |(day, _)| day)
}

/// `1,234,567`.
pub(super) fn push_grouped(text: &mut String, value: u64) {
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
pub(super) fn push_accuracy(text: &mut String, accuracy: f64) {
    let hundredths = (accuracy.clamp(0.0, 1.0) * 10_000.0 + 1e-7).floor() as u32;
    let _ = write!(text, "{}.{:02}%", hundredths / 100, hundredths % 100);
}

/// The year, month (0 is January) and day of the month of the day `days` from 1970-01-01.
pub(super) fn civil(days: i64) -> (i64, usize, i64) {
    // Howard Hinnant's algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 2 } else { mp - 10 };
    let year = yoe + era * 400 + i64::from(month <= 1);
    (year, month as usize, day)
}

/// "22 Dec", with the year for a score of another year than the current one.
fn push_date(text: &mut String, days: i64, labels: &DetailLabels) {
    let (year, month, day) = civil(days);
    let _ = write!(text, "{day} {}", labels.months[month]);
    if year != labels.current_year {
        let _ = write!(text, " {year}");
    }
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
pub(crate) fn push_difficulty(text: &mut String, value: f32) {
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

/// How many rows the chips of the length, BPM and counts of `stats` (the selected
/// difficulty's) need in the beatmap card of `layout`: one when they fit its width. The card
/// counts its laid-out chips the same way, so the update thread's hit testing places the
/// scores card where it is drawn (ADR-0237). Allocates: call it when the selection, the
/// language or the scale change.
pub fn measure_chip_rows(
    registry: std::sync::Arc<slam_text::FontRegistry>,
    theme: &Theme,
    labels: &DetailLabels,
    layout: &SongSelectLayout,
    stats: Option<&DetailStats>,
) -> usize {
    let theme = theme.song_select();
    let mut type_setter = Typesetter::new(registry, theme.font_weight);
    chip_rows(&mut type_setter, &theme, labels, layout, stats)
}

/// [`measure_chip_rows`] with the caller's typesetter: the chips of `stats` as the card
/// writes them.
pub(super) fn chip_rows(
    type_setter: &mut Typesetter,
    theme: &Theme,
    labels: &DetailLabels,
    layout: &SongSelectLayout,
    stats: Option<&DetailStats>,
) -> usize {
    let Some(stats) = stats else {
        // No chips without the statistics.
        return 1;
    };
    let m = &theme.song_mock;
    let detail = m.info_detail_font * layout.scale;
    let mut values: [String; CHIPS] = Default::default();
    {
        let [length, bpm, circles, sliders, spinners] = &mut values;
        write_chip_values([length, bpm, circles, sliders, spinners], stats);
    }
    let names = [
        &labels.length,
        &labels.bpm,
        &labels.circles,
        &labels.sliders,
        &labels.spinners,
    ];
    let mut widths = [(0.0, 0.0); CHIPS];
    for ((width, name), value) in widths.iter_mut().zip(names).zip(&values) {
        let mut label = Line::new(name);
        type_setter.lay_out(&mut label, detail);
        let mut shown = Line::new(value);
        type_setter.lay_out_face(&mut shown, theme.semibold_face(detail));
        *width = (label.layout.width(), shown.layout.width());
    }
    rows_for(theme, layout, widths.into_iter())
}

/// How many rows chips of these (label, value) widths take in `layout`'s card: one when
/// they fit in a line, else two. The update thread and the card count alike.
pub(super) fn rows_for(
    theme: &Theme,
    layout: &SongSelectLayout,
    chips: impl Iterator<Item = (f32, f32)>,
) -> usize {
    let m = &theme.song_mock;
    let scale = layout.scale;
    let mut total = 0.0;
    let mut count: usize = 0;
    for (label, value) in chips {
        total += label + m.chip_label_gap * scale + value + 2.0 * m.info_chip_pad * scale;
        count += 1;
    }
    total += count.saturating_sub(1) as f32 * m.info_chip_gap * scale;
    let content = layout.info.width - 2.0 * m.info_pad_x * scale;
    if total > content { 2 } else { 1 }
}

/// The chips' values of `stats`, as the card shows them.
fn write_chip_values(
    [length, bpm, circles, sliders, spinners]: [&mut String; CHIPS],
    s: &DetailStats,
) {
    push_duration(length, s.length_ms);
    let _ = if s.bpm_minimum == s.bpm_maximum {
        write!(bpm, "{}", s.bpm_minimum)
    } else {
        write!(bpm, "{}-{}", s.bpm_minimum, s.bpm_maximum)
    };
    let _ = write!(circles, "{}", s.circles);
    let _ = write!(sliders, "{}", s.sliders);
    let _ = write!(spinners, "{}", s.spinners);
}
