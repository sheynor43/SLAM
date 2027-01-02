//! Draw side of the song select. Allocation-free once warm: row texts live in a fixed
//! pool of slots (sized for the visible rows when the window size changes), each slot
//! reuses its strings and layouts. A row that scrolls into view is written into the slot
//! `index % pool size` with `clear` and `push_str`, so a steady scroll allocates only when
//! a text is longer than any before it in that slot (buffers grow) and never frees on the
//! draw thread. A new list generation only marks the slots stale. Row texts are cut to the
//! row's width with an ellipsis, which bounds the glyphs per row.

use crate::anim::{ease_out_quint, progress};
use std::fmt::Write as _;
use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::atlas::UvRect;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::{Affine, SpriteBatch};
use slam_render::upload::TextureHandle;
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::info_panel::InfoPanel;
use super::mod_select::{MAX_COLUMNS, TileDetail, TileDetails, push_multiplier};
use super::score_card::{CardPainter, ScoreOverlay};
use super::{
    FooterButton, FooterState, MAX_VISIBLE_ROWS, ModColumns, ModSelectSnapshot, Row, SearchQuery,
    SongList, SongSelectLayout, SongSelectSnapshot, SongSelectStatus, Thumbs, can_choose_folder,
};
use crate::menu::Rect;
use crate::menu::view::{Face, Frame, Line, Typesetter};
use crate::screen::Pose;
use crate::settings_screen::icons::Icon;
use crate::theme::{SongMock, Theme, faded};
use crate::widgets::Look;

pub(super) const ELLIPSIS: char = '\u{2026}';
/// Bytes reserved up front in every text buffer.
pub(super) const TEXT_CAPACITY: usize = 256;
/// Thumbnails whose fade-in start is remembered: the memory cache's size (ADR-0127).
pub(crate) const FADES: usize = 64;

/// The most rows of a closing set drawn while they fade out.
const GHOST_SLOTS: usize = 16;

/// A set that is closing, whose difficulty rows fade out under it.
#[derive(Clone, Copy, Debug)]
struct Ghost {
    set: usize,
    count: usize,
    next: usize,
    /// The set's flat index, y and plate height as drawn.
    flat: usize,
    y: f32,
    height: f32,
    /// How open the set still is: the rows' opacity.
    alpha: f32,
    /// How far they still stand out from the set (1: all the way).
    slide: f32,
}

impl Ghost {
    /// Where row `d` stands: under the set, the rows' pitch times how far they are out.
    fn row_y(&self, d: usize, layout: &SongSelectLayout) -> f32 {
        let p = &layout.pitches;
        let scale = layout.scale;
        self.y
            + (self.height + p.open_gap * scale) * self.slide.clamp(0.0, 1.0)
            + d as f32 * p.difficulty * scale * self.slide
    }

    fn row_height(&self, layout: &SongSelectLayout) -> f32 {
        (layout.pitches.difficulty - layout.pitches.difficulty_gap) * layout.scale
    }
}
/// How much of the accent a thumbnail's placeholder shows.
const PLACEHOLDER_ALPHA: f32 = 0.25;

/// Where a frame's quads divide into layers drawn one over the other: each is the count of
/// shapes and of glyph quads so far (ADR-0152, ADR-0177).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Splits {
    /// Under it the list's texts; over it the corner logo (ADR-0186).
    pub logo: Option<(u32, u32)>,
    /// Under it the list and the footer; over it the mod select panel.
    pub panel: Option<(u32, u32)>,
    /// Under it the mod select panel; over it a preset's menu (ADR-0242).
    pub popup: Option<(u32, u32)>,
}

/// The screen's localised texts, already formatted.
#[derive(Clone)]
pub struct SongSelectLabels {
    pub no_folder: String,
    pub failed: String,
    pub loading: String,
    pub empty: String,
    /// The button shown when there is nothing to play.
    pub choose_folder: String,
    /// Shown above the footer after a play was refused for want of an audio output.
    pub no_audio: String,
    /// The footer's buttons (ADR-0175): back, the pin of the current mods, reset.
    pub footer_back: String,
    pub footer_pin: String,
    pub footer_reset: String,
    /// The footer's buttons beside Back and Mods (ADR-0210): a random set, the options.
    pub footer_random: String,
    pub footer_options: String,
    /// The keys of Mods, Random and Options as the player bound them, for the chips beside
    /// them; empty for an unbound one, which shows no chip.
    pub key_hints: [String; 3],
    /// Follows a difficulty's SS performance: "pp" in "412pp" (ADR-0151).
    pub pp_suffix: String,
    /// Shown in the search line while the query is empty.
    pub search_placeholder: String,
    /// Shown instead of the rows when the query matches nothing.
    pub search_no_matches: String,
    /// The mod select panel's title; also prefixes the selected mods shown under the list.
    pub mods_title: String,
    pub mods_hint: String,
    /// The label before the selection's score multiplier.
    pub mods_multiplier: String,
    /// The header of the settings panel.
    pub mods_customise: String,
    /// The texts of the settings panel by Fluent key: section headers (mod names), setting
    /// labels and the names of choice values. A key a row uses and this lacks draws nothing.
    pub setting_texts: Vec<(&'static str, String)>,
    /// By [`super::mod_select::column_kind`].
    pub mod_column_titles: [String; super::mod_select::COLUMN_KINDS],
    /// Each tile's texts, by column, in the order of `mod_columns` (ADR-0152); a tile
    /// without them shows its acronym only.
    pub mod_texts: [Vec<super::ModTexts>; MAX_COLUMNS],
    /// The acronyms of the panel's columns: the same as [`super::ModSelect::new`] gets.
    pub mod_columns: ModColumns,
    /// The mod select panel's own texts (ADR-0242).
    pub mod_panel: super::ModPanelLabels,
    /// The names before the selected difficulty's details.
    pub details: DetailLabels,
    /// The filter row under the search line.
    pub filters: super::filter_view::FilterLabels,
}

/// The names of the selected difficulty's details (ADR-0067).
#[derive(Clone, Debug, Default)]
pub struct DetailLabels {
    pub guest: String,
    /// The words before a mapper's name: "mapped by" (on the set cards and the panel).
    pub mapped_by: String,
    /// The tabs of the scores card (ADR-0210).
    pub tab_local: String,
    pub tab_replays: String,
    pub length: String,
    pub bpm: String,
    pub circles: String,
    pub sliders: String,
    pub spinners: String,
    pub circle_size: String,
    pub approach_rate: String,
    pub overall_difficulty: String,
    pub drain_rate: String,
    /// The title of the local scores list, and the line shown when there are none.
    pub scores: String,
    pub no_scores: String,
    /// The labels before a score's accuracy and max combo, its unstable rate, misses and
    /// speed.
    pub accuracy: String,
    pub combo: String,
    pub unstable_rate: String,
    pub misses: String,
    pub speed: String,
    /// The items of a score's menu.
    pub use_mods: String,
    pub show_file: String,
    /// Follows a score's performance: "pp" in "312pp".
    pub pp_suffix: String,
    /// The months' names as a date writes them, short ("Dec") and in a full date
    /// ("December"), January first, and the year now: a score of another year shows it.
    pub months: [String; 12],
    pub months_long: [String; 12],
    pub current_year: i64,
}

impl std::fmt::Debug for SongSelectLabels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SongSelectLabels")
            .field("no_audio", &self.no_audio)
            .finish_non_exhaustive()
    }
}

/// Texts of one row: a set has both lines, a difficulty only the first.
struct RowSlot {
    /// Generation and row the texts are for; `None` when stale.
    holds: Option<(u64, Row)>,
    primary: Line,
    /// A set's artist; a difficulty's star rating.
    secondary: Line,
    /// A set's mapper, after the "mapped by" words.
    mapper: Line,
    /// A difficulty's SS performance, "412pp" (ADR-0151).
    pp: Line,
    /// Hundredths of the stars and whole pp the texts show (`i32::MIN` for none), so a
    /// frame lays a text out again only when the number it rolls to changed.
    rolled_stars: i32,
    rolled_pp: i32,
    /// Room of the texts cut with an ellipsis (the title and the mapper of a set, the name
    /// of a difficulty), as filled.
    avail: f32,
    /// How many lines the set's title may take: 2 while the set is selected (ADR-0210).
    title_lines: u32,
    /// Whether the texts' glyphs were asked of the cache since they were laid out, so a
    /// row about to scroll in has them ready.
    requested: bool,
}

impl RowSlot {
    fn new() -> RowSlot {
        let line = || {
            let mut line = Line::new("");
            line.text.reserve(TEXT_CAPACITY);
            line
        };
        RowSlot {
            holds: None,
            primary: line(),
            secondary: line(),
            mapper: line(),
            pp: line(),
            rolled_stars: i32::MIN,
            rolled_pp: i32::MIN,
            avail: 0.0,
            title_lines: 1,
            requested: false,
        }
    }
}

/// Width of `count` difficulty dots at the right end of a set row, with the gap before them
/// (ADR-0131); 0 for none.
fn dots_width(count: usize, theme: &Theme, scale: f32) -> f32 {
    let m = &theme.song_mock;
    let count = count.min(MAX_DOTS);
    if count == 0 {
        return 0.0;
    }
    (count as f32 * m.dot_width + (count - 1) as f32 * m.dot_gap + CARD_ITEM_GAP) * scale
}

/// The gap between the items of a set card's meta line, and the dots' extra margin, in
/// mockup pixels as tokens.
const CARD_ITEM_GAP: f32 = crate::theme::typography::units(14.0);

/// The most difficulty dots a set row shows.
const MAX_DOTS: usize = 12;

/// How much of the text colour a set card's artist shows (ADR-0210).
const ARTIST_ALPHA: f32 = 0.82;

/// The alpha of a rank badge's fill.
const RANK_FILL_ALPHA: f32 = 0.18;

/// The rank badges on set cards (ADR-0210): the letters shown, the names a score's rank has
/// ([`super::ScoreRow::rank`]) and the badge's colour as `[r, g, b]`.
const RANKS: [RankStyle; 6] = [
    RankStyle::new("SS", &[b"X\0", b"XH"], [0.90, 0.93, 1.0]),
    RankStyle::new("S", &[b"S\0", b"SH"], [1.0, 0.83, 0.42]),
    RankStyle::new("A", &[b"A\0"], [0.55, 0.88, 0.48]),
    RankStyle::new("B", &[b"B\0"], [0.49, 0.78, 1.0]),
    RankStyle::new("C", &[b"C\0"], [1.0, 0.60, 0.36]),
    RankStyle::new("D", &[b"D\0"], [1.0, 0.42, 0.51]),
];

/// One rank's badge: the letters, the names a score gives the rank and the colour.
struct RankStyle {
    letters: &'static str,
    names: &'static [&'static [u8; 2]],
    ink: [f32; 3],
}

impl RankStyle {
    const fn new(
        letters: &'static str,
        names: &'static [&'static [u8; 2]],
        ink: [f32; 3],
    ) -> RankStyle {
        RankStyle {
            letters,
            names,
            ink,
        }
    }
}

/// Width of a rank badge on a set card with the gap after it.
fn rank_badge_width(theme: &Theme, scale: f32) -> f32 {
    (theme.song_mock.badge_font * 0.8 + 2.0 * RANK_PAD + RANK_GAP) * scale
}

/// A rank badge's side padding and the gap after it (mockup pixels as tokens).
/// The ink of the Mods count badge on the highlight (`#1c0f08`).
const BADGE_INK: Color = Color::rgb(0.11, 0.06, 0.03);

const RANK_PAD: f32 = crate::theme::typography::units(7.0);
const RANK_GAP: f32 = crate::theme::typography::units(10.0);

/// The index into [`RANKS`] of a score's rank, `None` for an unplayed set.
fn rank_index(rank: [u8; 2]) -> Option<usize> {
    RANKS.iter().position(|style| style.names.contains(&&rank))
}

/// The draw side of [`super::SongSelect`].
pub struct SongSelectView {
    theme: Theme,
    type_setter: Typesetter,
    frame: Frame,
    layout: SongSelectLayout,
    no_folder: Line,
    scanning: Line,
    /// The scanning text last copied into `scanning`.
    scanning_seen: Arc<str>,
    /// The first `scanning_seen`, kept so that replacing it frees nothing in a frame.
    _scanning_initial: Arc<str>,
    failed: Line,
    loading: Line,
    empty: Line,
    choose_folder: Line,
    no_audio: Line,
    /// The footer's labels, and the pinned presets' (ADR-0175).
    footer_back: Line,
    footer_pin: Line,
    footer_reset: Line,
    footer_random: Line,
    footer_options: Line,
    /// The key hints of the Mods, Random and Options buttons: F1, F2, F3.
    key_hints: [Line; 3],
    /// Where the selected mods' signs end on the footer, 0 without any: written as they are
    /// drawn, for what goes after them.
    signs_end: std::cell::Cell<f32>,
    /// How many mods are selected, for the badge on the Mods button.
    mods_count: Line,
    mods_count_for: Option<u32>,
    /// "mapped by" before a set's mapper.
    mapped_by: Line,
    /// The letters of the rank badges, by [`RANKS`].
    rank_lines: [Line; RANKS.len()],
    /// The "+N" chips after a full row of stars, by N - 1.
    plus_lines: [Line; super::card::MAX_PLUS],
    presets: Vec<Line>,
    /// How many of `presets` hold a label.
    preset_count: usize,
    /// The footer's way in and out of the window.
    footer_slide: super::footer_anim::FooterSlide,
    /// The footer buttons' hover, press, flash and slide state (ADR-0175).
    footer_anim: super::FooterAnim,
    /// [`SongSelectLabels::pp_suffix`].
    pp_suffix: String,
    /// The query, for the query it was laid out for.
    search: Line,
    search_for: Option<SearchQuery>,
    /// The typing feedback of the search text (ADR-0167).
    search_type: crate::typing::TypeFeedback,
    search_placeholder: Line,
    search_no_matches: Line,
    /// The footer's Mods label: the size of the other buttons' (ADR-0210).
    footer_mods: Line,
    /// The mod select panel's texts (ADR-0242).
    mod_panel: super::mod_view::ModPanelView,
    /// "Mods: HD DT" under the list, for the flags it was written for.
    mods_selected: Line,
    /// The settings the footer's pills show after their acronym ("1.20x", "AR9.4"), for
    /// the first [`PILL_DETAILS`] active tiles that have one, with the tile each is for.
    pill_details: [Line; PILL_DETAILS],
    pill_detail_of: [(usize, usize); PILL_DETAILS],
    pill_detail_count: usize,
    mods_selected_for: Option<([u32; MAX_COLUMNS], TileDetails, u64)>,
    mod_columns: ModColumns,
    slots: Vec<RowSlot>,
    /// Widths of the ellipsis at the title and detail sizes and in the caption and note
    /// faces.
    ellipsis: [f32; 4],
    /// The statistics and local scores on the left.
    info: InfoPanel,
    score_overlay: ScoreOverlay,
    /// When each thumbnail seen was first drawn; replaced round-robin.
    fades: [Option<(TextureHandle, u64)>; FADES],
    fade_next: usize,
    /// The set whose difficulties are opening, and the one closing (ADR-0136).
    expansion: Expansion,
    /// Where each row shown is drawn, easing to its place (ADR-0172).
    row_motion: RowMotion,
    /// The plates' heights ease to the heights the geometry gives them, as their places do.
    height_motion: RowMotion,
    /// How present each row is, 0 to 1: a row new to the view (scrolled in, filtered in)
    /// fades in instead of popping.
    presence_motion: RowMotion,
    /// The rows' rating colours, easing to new ratings.
    star_motion: StarMotion,
    /// How far each difficulty row is the selected one, easing as the selection moves.
    lit_motion: StarMotion,
    /// The performance each difficulty row shows, rolling as its rating does.
    pp_motion: StarMotion,
    /// The mod select panel's slide in and out (ADR-0152).
    mods_slide: PanelSlide,
    shift: Shift,
    /// The filter row's texts.
    filters: super::filter_view::FilterView,
    /// The thumbnails were on at the last frame: the row texts are cut for it.
    thumbs_on: bool,
    /// The list scrollbar's fades (ADR-0174).
    bar_look: crate::scrollbar::ScrollbarLook,
    /// The filter list last opened, how far open it is (0 to 1, linear in time), the clock it
    /// moved by and where its highlight is (a position among the options).
    list_open: Option<(super::filter_bar::Menu, usize, usize)>,
    list_level: f32,
    list_clock: u64,
    list_hl: f32,
    /// The typed search with its selection and caret (the settings' edited line).
    search_edit: crate::widgets::edit_line::EditLineView,
}

impl SongSelectView {
    /// Goes on with the motion of `old`, the view this one takes the place of (a new colour
    /// scheme, card height or toolbar): without it every step of a slider that changes the
    /// interface would play the cards' and texts' entrance again (ADR-0230). Does not
    /// allocate.
    pub fn carry_motion(&mut self, old: &mut SongSelectView) {
        self.footer_slide = old.footer_slide;
        self.footer_anim = old.footer_anim;
        self.fades = old.fades;
        self.fade_next = old.fade_next;
        self.expansion = old.expansion;
        std::mem::swap(&mut self.row_motion, &mut old.row_motion);
        std::mem::swap(&mut self.height_motion, &mut old.height_motion);
        std::mem::swap(&mut self.presence_motion, &mut old.presence_motion);
        std::mem::swap(&mut self.star_motion, &mut old.star_motion);
        std::mem::swap(&mut self.lit_motion, &mut old.lit_motion);
        std::mem::swap(&mut self.pp_motion, &mut old.pp_motion);
        std::mem::swap(&mut self.shift, &mut old.shift);
        self.mods_slide = old.mods_slide;
        self.mod_panel.carry_motion(&old.mod_panel);
        self.thumbs_on = old.thumbs_on;
        self.bar_look = old.bar_look;
        self.list_open = old.list_open;
        self.list_level = old.list_level;
        self.list_clock = old.list_clock;
        self.list_hl = old.list_hl;
        self.info.carry_motion(&old.info);
    }
}

impl std::fmt::Debug for SongSelectView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SongSelectView")
            .field("slots", &self.slots.len())
            .finish_non_exhaustive()
    }
}

/// Where a set row's thumbnail goes, relative to the row (ADR-0127).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ThumbGeometry {
    /// Gap between the row's edge and the thumbnail.
    pub inset: f32,
    pub width: f32,
    pub height: f32,
    /// How far the row's texts move right to make room.
    pub text_shift: f32,
}

impl ThumbGeometry {
    pub(crate) fn new(theme: &Theme, layout: &SongSelectLayout) -> ThumbGeometry {
        let inset = theme.song_thumbnail_inset * layout.scale;
        // Only set rows carry a thumbnail.
        let row = theme.song_mock.set_height * theme.song_set_factor() * layout.scale;
        let height = (row - 2.0 * inset).max(0.0);
        let width = height * theme.song_thumbnail_aspect;
        ThumbGeometry {
            inset,
            width,
            height,
            text_shift: inset + width,
        }
    }

    /// The thumbnail's top and bottom for a row at `area`, cut to the list's edges; `None`
    /// when nothing of it is inside.
    #[cfg(test)]
    pub(crate) fn span(&self, area: &Rect, top_edge: f32, bottom_edge: f32) -> Option<(f32, f32)> {
        let top = area.y + self.inset;
        let (top, bottom) = (top.max(top_edge), (top + self.height).min(bottom_edge));
        (bottom > top).then_some((top, bottom))
    }
}

/// The part of an image a full-plate thumbnail shows (ADR-0174): the image covers the
/// shape (`width` by `full_height`) as `cover` does,
/// centred, and the shape shows the rows `top` to `bottom` (fractions of `full_height`,
/// for a plate scrolled part-way out of the list). `uv` is the image's place in its
/// texture and `image` its size in pixels. The scale stays the same whatever is cut off.
pub(crate) fn plate_uv(
    uv: UvRect,
    image: [f32; 2],
    width: f32,
    full_height: f32,
    (top, bottom): (f32, f32),
) -> UvRect {
    let target = width.max(f32::EPSILON) / full_height.max(f32::EPSILON);
    let aspect = image[0] / image[1].max(1.0);
    let (keep_u, keep_v) = if aspect >= target {
        (target / aspect.max(f32::EPSILON), 1.0)
    } else {
        (1.0, aspect / target.max(f32::EPSILON))
    };
    let du = (uv.u1 - uv.u0) * keep_u;
    let dv = (uv.v1 - uv.v0) * keep_v;
    let (cu, cv) = ((uv.u0 + uv.u1) / 2.0, (uv.v0 + uv.v1) / 2.0);
    let v_top = cv - dv / 2.0;
    UvRect {
        u0: cu - du / 2.0,
        u1: cu + du / 2.0,
        v0: v_top + top * dv,
        v1: v_top + bottom * dv,
    }
}

/// How opaque a thumbnail is `fade_ms` after it was first drawn; remembers the first draw
/// of up to [`FADES`] thumbnails, replacing the oldest. Allocation-free.
pub(crate) fn fade_alpha(
    fades: &mut [Option<(TextureHandle, u64)>; FADES],
    next: &mut usize,
    handle: TextureHandle,
    now_ns: u64,
    fade_ms: f32,
) -> f32 {
    let start = match fades.iter().flatten().find(|(h, _)| *h == handle) {
        Some((_, start)) => *start,
        None => {
            fades[*next] = Some((handle, now_ns));
            *next = (*next + 1) % FADES;
            now_ns
        }
    };
    let elapsed_ms = now_ns.saturating_sub(start) as f32 / 1.0e6;
    if fade_ms <= 0.0 {
        1.0
    } else {
        (elapsed_ms / fade_ms).clamp(0.0, 1.0)
    }
}

/// Lays `line` out at `size`, cutting its text with an ellipsis if it is wider than
/// `avail`. Reuses the line's buffers.
#[cfg(test)]
pub(crate) fn fit(
    type_setter: &mut Typesetter,
    line: &mut Line,
    size: f32,
    avail: f32,
    ellipsis: f32,
) {
    let face = Face {
        size,
        weight: type_setter.weight(),
        width: slam_text::NORMAL_WIDTH,
    };
    fit_face(type_setter, line, face, avail, ellipsis);
}

/// How far the search line's text starts from its left edge: the padding and the magnifier.
fn search_lead(theme: &Theme, scale: f32, _pad: f32) -> f32 {
    let m = &theme.song_mock;
    (m.search_pad + m.search_icon + m.search_gap) * scale
}

/// [`fit`] in `face`; `ellipsis` is measured in the same face.
pub(crate) fn fit_face(
    type_setter: &mut Typesetter,
    line: &mut Line,
    face: Face,
    avail: f32,
    ellipsis: f32,
) {
    type_setter.lay_out_face(line, face);
    let total = line.layout.width();
    if total <= avail {
        return;
    }
    let limit = avail - ellipsis;
    let glyphs = line.layout.glyphs();
    let cut = glyphs
        .iter()
        .enumerate()
        .find(|(i, _)| glyphs.get(i + 1).map_or(total, |next| next.x) > limit)
        .map_or(line.text.len(), |(_, g)| g.cluster as usize);
    let mut cut = cut.min(line.text.len());
    while !line.text.is_char_boundary(cut) {
        cut -= 1;
    }
    line.text.truncate(cut);
    line.text.push(ELLIPSIS);
    type_setter.lay_out_face(line, face);
}

/// Like [`fit`], but keeps the end of the text and cuts its start: the search line shows
/// the letters just typed.
fn fit_tail(type_setter: &mut Typesetter, line: &mut Line, size: f32, avail: f32, ellipsis: f32) {
    type_setter.lay_out(line, size);
    let total = line.layout.width();
    if total <= avail {
        return;
    }
    let limit = avail - ellipsis;
    let cut = line
        .layout
        .glyphs()
        .iter()
        .find(|g| total - g.x <= limit)
        .map_or(line.text.len(), |g| g.cluster as usize);
    let mut cut = cut.min(line.text.len());
    while !line.text.is_char_boundary(cut) {
        cut += 1;
    }
    // In place: a query of at most `QUERY_CAPACITY` bytes and the ellipsis fit the line's
    // `TEXT_CAPACITY`.
    let mut buf = [0; 4];
    line.text
        .replace_range(..cut, ELLIPSIS.encode_utf8(&mut buf));
    type_setter.lay_out(line, size);
}

impl SongSelectView {
    /// A view with the fonts of `registry`. Lays the static texts out once: call it off
    /// the hot paths.
    pub fn new(
        registry: Arc<FontRegistry>,
        theme: Theme,
        labels: &SongSelectLabels,
    ) -> SongSelectView {
        // The screen's own scale (ADR-0237).
        let theme = theme.song_select();
        let (width, height) = (1280.0, theme.reference_height);
        let initial: Arc<str> = Arc::from("");
        let mut view = SongSelectView {
            type_setter: Typesetter::new(registry, theme.font_weight),
            frame: Frame { width, height },
            layout: SongSelectLayout::new(width, height, &theme)
                .with_mod_columns(&labels.mod_columns),
            no_folder: Line::new(&labels.no_folder),
            scanning: Line::new(""),
            scanning_seen: Arc::clone(&initial),
            _scanning_initial: initial,
            failed: Line::new(&labels.failed),
            loading: Line::new(&labels.loading),
            empty: Line::new(&labels.empty),
            choose_folder: Line::new(&labels.choose_folder),
            no_audio: Line::new(&labels.no_audio),
            footer_back: Line::new(&labels.footer_back),
            footer_pin: Line::new(&labels.footer_pin),
            footer_reset: Line::new(&labels.footer_reset),
            footer_random: Line::new(&labels.footer_random),
            footer_options: Line::new(&labels.footer_options),
            key_hints: [0, 1, 2].map(|i| Line::new(&labels.key_hints[i])),
            signs_end: std::cell::Cell::new(0.0),
            mods_count: Line::new(""),
            mods_count_for: None,
            mapped_by: Line::new(&labels.details.mapped_by),
            rank_lines: RANKS.each_ref().map(|style| Line::new(style.letters)),
            plus_lines: std::array::from_fn(|n| Line::new(&format!("+{}", n + 1))),
            presets: (0..super::footer::MAX_PRESETS)
                .map(|_| {
                    let mut line = Line::new("");
                    line.text.reserve(TEXT_CAPACITY);
                    line
                })
                .collect(),
            preset_count: 0,
            footer_slide: super::footer_anim::FooterSlide::default(),
            footer_anim: super::FooterAnim::default(),
            pp_suffix: labels.pp_suffix.clone(),
            search: Line::new(""),
            search_for: None,
            search_type: crate::typing::TypeFeedback::new(),
            search_placeholder: Line::new(&labels.search_placeholder),
            search_no_matches: Line::new(&labels.search_no_matches),
            footer_mods: Line::new(&labels.mods_title),
            mod_panel: super::mod_view::ModPanelView::new(labels),
            mods_selected: Line::new(""),
            pill_details: std::array::from_fn(|_| Line::new("")),
            pill_detail_of: [(0, 0); PILL_DETAILS],
            pill_detail_count: 0,
            mods_selected_for: None,
            mod_columns: labels.mod_columns,
            slots: Vec::new(),
            ellipsis: [0.0; 4],
            info: InfoPanel::new(&labels.details),
            score_overlay: ScoreOverlay::new(&labels.details),
            fades: [None; FADES],
            expansion: Expansion::default(),
            row_motion: RowMotion::default(),
            height_motion: RowMotion::default(),
            presence_motion: RowMotion::default(),
            star_motion: StarMotion::default(),
            lit_motion: StarMotion::default(),
            pp_motion: StarMotion::default(),
            mods_slide: PanelSlide::default(),
            shift: Shift::default(),
            fade_next: 0,
            thumbs_on: false,
            filters: super::filter_view::FilterView::new(&labels.filters),
            bar_look: crate::scrollbar::ScrollbarLook::new(),
            search_edit: crate::widgets::edit_line::EditLineView::new(),
            list_open: None,
            list_level: 0.0,
            list_clock: 0,
            list_hl: 0.0,
            theme,
        };
        view.scanning.text.reserve(TEXT_CAPACITY);
        view.search.text.reserve(TEXT_CAPACITY);
        view.mods_selected.text.reserve(TEXT_CAPACITY);
        for line in &mut view.pill_details {
            line.text.reserve(16);
        }
        view.mods_count.text.reserve(8);
        view.lay_out();
        view
    }

    /// Lays the texts out for a `width` × `height` window ahead of the first `push`, so that
    /// a view made off the draw thread does not lay them out there (ADR-0091). Allocates:
    /// call it off the hot paths.
    pub fn lay_out_for(&mut self, width: f32, height: f32) {
        let frame = Frame { width, height };
        if frame != self.frame {
            self.frame = frame;
            self.lay_out();
        }
    }

    /// Takes another interface scale (ADR-0230); the next `push` lays the texts out again,
    /// as after a resize. Nothing when it is the one in force.
    pub fn set_ui_scale(&mut self, ui_scale: f32) {
        if self.theme.set_ui_scale(ui_scale) {
            self.frame = Frame::STALE;
        }
    }

    fn lay_out(&mut self) {
        let Frame { width, height } = self.frame;
        self.layout =
            SongSelectLayout::new(width, height, &self.theme).with_mod_columns(&self.mod_columns);
        // The chips' rows, counted as the update thread counts them (the texts laid out so
        // far; `push` follows a new selection).
        let rows = self.info.chip_rows(&self.theme, &self.layout);
        self.layout = self.layout.with_chip_rows(rows, &self.theme);
        let scale = self.layout.scale;
        let status = self.theme.song_status_size * scale;
        for line in [
            &mut self.no_folder,
            &mut self.scanning,
            &mut self.failed,
            &mut self.loading,
            &mut self.empty,
        ] {
            self.type_setter.lay_out(line, status);
        }
        // The button's label is Bold (ADR-0174).
        self.type_setter
            .lay_out_face(&mut self.choose_folder, self.theme.heading_face(status));
        for line in [
            &mut self.no_audio,
            &mut self.footer_back,
            &mut self.footer_pin,
            &mut self.footer_reset,
            &mut self.footer_random,
            &mut self.footer_options,
        ] {
            self.type_setter
                .lay_out(line, self.theme.song_detail_size * scale);
        }
        // The footer's labels are one step up from the pills and the key hints (ADR-0210).
        for line in [
            &mut self.footer_back,
            &mut self.footer_random,
            &mut self.footer_options,
        ] {
            self.type_setter.lay_out_face(
                line,
                self.theme
                    .semibold_face(self.theme.song_mock.button_font * scale),
            );
        }
        for line in &mut self.key_hints {
            self.type_setter.lay_out_face(
                line,
                self.theme
                    .semibold_face(self.theme.song_mock.key_font * scale),
            );
        }
        self.mods_count_for = None;
        // A set card's meta line: the mapper's words and the rank badges' letters.
        self.type_setter.lay_out_face(
            &mut self.mapped_by,
            self.theme
                .regular_face(self.theme.song_mock.meta_font * scale),
        );
        for line in self.plus_lines.iter_mut().chain(&mut self.rank_lines) {
            self.type_setter.lay_out_face(
                line,
                self.theme
                    .heading_face(self.theme.song_mock.badge_font * scale),
            );
        }
        for line in &mut self.presets {
            line.text.clear();
        }
        self.preset_count = 0;
        self.info.lay_out(&mut self.type_setter, &self.theme, scale);
        for line in [&mut self.search_placeholder, &mut self.search_no_matches] {
            self.type_setter
                .lay_out(line, self.theme.song_mock.search_font * scale);
        }
        self.search_for = None;
        self.filters
            .lay_out(&mut self.type_setter, &self.theme, &self.layout.filters);
        self.type_setter.lay_out_face(
            &mut self.footer_mods,
            self.theme
                .semibold_face(self.theme.song_mock.button_font * scale),
        );
        let measure = self
            .mod_panel
            .lay_out(&mut self.type_setter, &self.theme, &self.layout.mods);
        self.layout.mods.fit(&measure);
        self.mods_selected_for = None;
        // The ellipsis widths and the row slots depend on the scale and the window.
        let mut probe = Line::new(&ELLIPSIS.to_string());
        for (width, size) in self
            .ellipsis
            .iter_mut()
            .zip([self.theme.song_title_size, self.theme.song_detail_size])
        {
            self.type_setter.lay_out(&mut probe, size * scale);
            *width = probe.layout.width();
        }
        self.type_setter
            .lay_out_face(&mut probe, self.theme.caption_face(scale));
        self.ellipsis[2] = probe.layout.width();
        self.type_setter
            .lay_out_face(&mut probe, self.theme.note_face(scale));
        self.ellipsis[3] = probe.layout.width();
        let count = self.layout.viewport_rows().ceil() as usize + 2 + 2 * PREFILL_ROWS;
        self.slots.clear();
        self.slots.resize_with(count + GHOST_SLOTS, RowSlot::new);
    }

    /// Where the sort, group and collection boxes are as drawn (ADR-0237).
    pub fn filter_boxes(&self) -> [Rect; 3] {
        let f = &self.layout.filters;
        [f.sort, f.group, f.collection]
    }

    /// How many rows have their texts laid out: the rows in view and a few past its ends
    /// (ADR-0172).
    pub fn laid_out_rows(&self) -> usize {
        self.slots.iter().filter(|s| s.holds.is_some()).count()
    }

    /// Asks `glyphs` for every glyph of the static texts and of the rows laid out so far.
    /// Returns how many are not ready yet; repeat with [`GlyphCache::process`] in between.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        let statics = [
            &self.no_folder,
            &self.scanning,
            &self.failed,
            &self.loading,
            &self.empty,
            &self.choose_folder,
            &self.no_audio,
            &self.footer_back,
            &self.footer_pin,
            &self.footer_reset,
            &self.footer_random,
            &self.footer_options,
            &self.mods_count,
            &self.mapped_by,
            &self.search,
            &self.search_edit.line,
            &self.search_placeholder,
            &self.search_no_matches,
            &self.footer_mods,
            &self.mods_selected,
        ];
        let mods = self
            .mod_panel
            .lines()
            .chain(&self.key_hints)
            .chain(&self.pill_details[..self.pill_detail_count])
            .chain(&self.rank_lines)
            .chain(&self.plus_lines)
            .chain(&self.presets)
            .chain(self.info.lines())
            .chain(self.score_overlay.lines());
        let rows = self
            .slots
            .iter()
            .flat_map(|slot| [&slot.primary, &slot.secondary, &slot.mapper, &slot.pp]);
        statics
            .into_iter()
            .chain(mods)
            .chain(rows)
            .flat_map(|line| line.layout.glyphs())
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
            .count()
            + self.filters.request_glyphs(glyphs)
    }

    /// Makes a difficulty row's pill and performance show the eased numbers, as lazer's
    /// `StarRatingDisplay` rolls its number: a text is laid out again only when its shown
    /// number changed. A row new to the tables shows its numbers at once. Does not
    /// allocate once the texts have their room.
    fn roll(
        slot: &mut RowSlot,
        type_setter: &mut Typesetter,
        (star_motion, pp_motion): (&mut StarMotion, &mut StarMotion),
        theme: &Theme,
        layout: &SongSelectLayout,
        pp_suffix: &str,
        d: &crate::song_select::DifficultyRow,
    ) {
        let key = d.key & !SET_KEY_BIT;
        let info = theme.song_difficulty_info;
        if info.stars()
            && let Some(to) = d.stars
            && slot.rolled_stars != i32::MIN
        {
            let shown = star_motion.track(key, to);
            let q = (shown * 100.0).round() as i32;
            if q != slot.rolled_stars {
                slot.rolled_stars = q;
                slot.secondary.text.clear();
                super::push_stars(&mut slot.secondary.text, shown);
                type_setter.lay_out_face(
                    &mut slot.secondary,
                    theme.heading_face(theme.song_mock.pill_font * layout.scale),
                );
                slot.requested = false;
            }
        }
        if info.pp()
            && let Some(to) = d.pp
            && slot.rolled_pp != i32::MIN
        {
            let shown = pp_motion.track(key, to);
            let q = shown.max(0.0).round() as i32;
            if q != slot.rolled_pp {
                slot.rolled_pp = q;
                slot.pp.text.clear();
                super::push_pp(&mut slot.pp.text, shown, pp_suffix);
                type_setter.lay_out_face(
                    &mut slot.pp,
                    theme.semibold_face(theme.song_mock.pp_font * layout.scale),
                );
                slot.requested = false;
            }
        }
    }

    /// Lays a set's title out in `slot.avail` pixels over `slot.title_lines` lines, the
    /// last one ending with an ellipsis if text is left out. A title that takes two lines
    /// uses a tighter line height so that both fit the row beside the mapper (ADR-0210).
    fn lay_out_title(slot: &mut RowSlot, type_setter: &mut Typesetter, theme: &Theme, scale: f32) {
        // Every set's title is one line, the selected one's too (ADR-0237).
        let face = theme.heading_face(theme.song_mock.title_font * scale);
        type_setter.lay_out_ellipsis(&mut slot.primary, face, slot.avail, 1);
    }

    /// Writes `row`'s texts into `slot` unless it already holds them.
    #[allow(clippy::too_many_arguments)]
    fn fill(
        slot: &mut RowSlot,
        type_setter: &mut Typesetter,
        theme: &Theme,
        layout: &SongSelectLayout,
        pp_suffix: &str,
        generation: u64,
        list: &SongList,
        row: Row,
        text_shift: f32,
        by_width: f32,
    ) -> bool {
        if slot.holds == Some((generation, row)) {
            return true;
        }
        let mock = &theme.song_mock;
        let set = match row {
            Row::Set(set) | Row::Difficulty { set, .. } => set,
        };
        let Some(set_row) = list.sets.get(set) else {
            return false;
        };
        // The text's room on a card of the mockup's width (ADR-0237).
        let mut avail = match row {
            Row::Set(_) => layout.card_width - (mock.text_left + mock.text_right) * layout.scale,
            Row::Difficulty { .. } => {
                layout.card_width - (mock.difficulty_left + mock.difficulty_reserve) * layout.scale
            }
        };
        // The texts stay inside the window whichever way the arc leans the card.
        let arc = layout
            .arc_x(layout.list.y)
            .max(layout.arc_x(layout.list.y + layout.list.height));
        let in_window = layout.window_right
            - (layout.list.x + arc + mock.text_left * layout.scale)
            - mock.text_margin * layout.scale;
        avail = (avail.min(in_window) - text_shift).max(0.0);
        let mut mapper_avail = 0.0;
        slot.holds = None;
        slot.primary.text.clear();
        slot.secondary.text.clear();
        slot.mapper.text.clear();
        slot.pp.text.clear();
        slot.rolled_stars = i32::MIN;
        slot.rolled_pp = i32::MIN;
        match row {
            Row::Set(_) => {
                // A card of three lines (ADR-0210): the title, the artist, and the mapper
                // with the rank badge and the difficulties' dots.
                slot.primary.text.push_str(&set_row.title);
                slot.secondary.text.push_str(&set_row.artist);
                slot.mapper.text.push_str(&set_row.creator);
                let badge = if rank_index(set_row.best_rank).is_some() {
                    rank_badge_width(theme, layout.scale)
                } else {
                    0.0
                };
                mapper_avail = (avail
                    - by_width
                    - badge
                    - dots_width(set_row.difficulties.len(), theme, layout.scale))
                .max(0.0);
            }
            Row::Difficulty { difficulty, .. } => {
                let Some(d) = set_row.difficulties.get(difficulty) else {
                    return false;
                };
                slot.primary.text.push_str(&d.version);
                let info = theme.song_difficulty_info;
                // The star pill keeps the right end; its text is the second line.
                if info.stars()
                    && let Some(stars) = d.stars
                {
                    super::push_stars(&mut slot.secondary.text, stars);
                    slot.rolled_stars = (stars * 100.0).round() as i32;
                    // The star pill is Bold in lazer (ADR-0174).
                    type_setter.lay_out_face(
                        &mut slot.secondary,
                        theme.heading_face(mock.pill_font * layout.scale),
                    );
                }
                // The SS performance, left of the pill (ADR-0151).
                if info.pp()
                    && let Some(pp) = d.pp
                {
                    super::push_pp(&mut slot.pp.text, pp, pp_suffix);
                    slot.rolled_pp = pp.max(0.0).round() as i32;
                    type_setter.lay_out_face(
                        &mut slot.pp,
                        theme.semibold_face(mock.pp_font * layout.scale),
                    );
                }
            }
        }
        let scale = layout.scale;
        if matches!(row, Row::Set(_)) {
            // The set's title is Bold (lazer's Heading1, ADR-0174); a selected set's
            // wraps to two lines (see `lay_out_title`).
            slot.avail = avail;
            slot.title_lines = 1;
            Self::lay_out_title(slot, type_setter, theme, scale);
            // The artist is a caption, the mapper a SemiBold note; too long, they are cut.
            type_setter.lay_out_ellipsis(
                &mut slot.secondary,
                theme.regular_face(mock.artist_font * scale),
                avail,
                1,
            );
            type_setter.lay_out_ellipsis(
                &mut slot.mapper,
                theme.semibold_face(mock.meta_font * scale),
                mapper_avail,
                1,
            );
        } else {
            // The difficulty's name is SemiBold (ADR-0174).
            type_setter.lay_out_ellipsis(
                &mut slot.primary,
                theme.semibold_face(mock.difficulty_font * scale),
                avail,
                1,
            );
        }
        slot.avail = avail;
        slot.requested = false;
        slot.holds = Some((generation, row));
        true
    }

    /// Writes the screen at `pose` on a `width` x `height` window: row rectangles into
    /// `shapes` (tinting `white`, an opaque white image) and texts into `text` (drawn with
    /// the MSDF shader). Allocation-free while the same rows are in view; see the module
    /// docs.
    ///
    /// Returns where the mod select panel starts in `shapes` and `text` when it is drawn:
    /// the caller draws from there as a layer of its own, so the list stays seen under the
    /// panel and its texts do not cover the columns (ADR-0152).
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        width: f32,
        height: f32,
        snapshot: &SongSelectSnapshot,
        pose: Pose,
        white: AtlasRegion,
        thumbs: Thumbs<'_>,
    ) -> Splits {
        let frame = Frame { width, height };
        if frame != self.frame {
            self.frame = frame;
            self.lay_out();
        }
        // Only the small thumbnails take room from the texts (ADR-0174).
        let reserves = thumbs.enabled && !thumbs.full;
        if reserves != self.thumbs_on {
            // The texts of the set rows are cut to another width.
            self.thumbs_on = reserves;
            for slot in &mut self.slots {
                slot.holds = None;
            }
        }
        if matches!(snapshot.status, SongSelectStatus::Scanning { .. })
            && !Arc::ptr_eq(&self.scanning_seen, &snapshot.scanning_text)
        {
            self.scanning_seen = Arc::clone(&snapshot.scanning_text);
            self.scanning.text.clear();
            self.scanning.text.push_str(&self.scanning_seen);
            let size = self.theme.song_status_size * self.layout.scale;
            self.type_setter.lay_out(&mut self.scanning, size);
        }

        self.refresh_selected(&snapshot.mods, thumbs.now_ns);
        self.refresh_presets(&snapshot.presets, &snapshot.footer);
        self.mod_panel.refresh(
            &mut self.type_setter,
            &snapshot.mods,
            &snapshot.presets,
            snapshot.skin_in_use.as_ref(),
            &self.layout.mods,
            &self.theme,
            thumbs.now_ns,
        );
        if self.filters.refresh(
            &mut self.type_setter,
            &self.theme,
            &self.layout.filters,
            &snapshot.filters,
        ) {
            // The count takes room from the typed text.
            self.search_for = None;
        }
        // The boxes are as wide as their texts (ADR-0237).
        let fitted = self
            .filters
            .fitted(&self.theme, self.layout.scale, &snapshot.filters);
        let lists = self
            .filters
            .list_widths(&self.theme, self.layout.scale, &snapshot.filters);
        self.layout.filters.fit(super::filter_bar::FilterWidths {
            boxes: fitted,
            lists,
        });
        self.refresh_search(&snapshot.query, thumbs.now_ns);
        // The mod select panel's slide (ADR-0152): the backdrop without delay, the last
        // shown column with the most.
        let now = thumbs.now_ns;
        self.mods_slide.follow(snapshot.mods.open, now, &self.theme);
        // The panel comes up whole, as the settings panel comes in (ADR-0242).
        let panel_back = self.mods_slide.visibility(now, 0.0, &self.theme);
        let panel_columns = panel_back > 0.0;
        self.info
            .refresh(&mut self.type_setter, &self.theme, &self.layout, snapshot);
        // The chips of the selection take one row or two, counted as the update thread
        // counts them, so both sides place the scores card alike.
        let rows = self.info.chip_rows(&self.theme, &self.layout);
        if rows != self.layout.chip_rows {
            self.layout = self.layout.with_chip_rows(rows, &self.theme);
        }
        // The footer slides in with the screen (ADR-0175) and out of it to the menu, from
        // where it is.
        let to_menu = matches!(pose.stage, crate::screen::Stage::Leave { back: true, .. });
        let footer_down = self.footer_slide.step(to_menu, now, &self.theme);
        let target = self.layout.footer.buttons(snapshot.footer);
        self.footer_anim.update(
            now,
            &target,
            snapshot.footer_hover,
            snapshot.footer_pressed,
            &self.theme,
        );
        let shift = pose.offset * width;
        let opacity = pose.opacity;
        let theme = &self.theme;
        let layout = &self.layout;
        let pad = theme.song_text_pad * layout.scale;
        let list = &*snapshot.list;

        let scale = layout.scale;
        // Rows emerging as their set expands fade in on top of the layer (ADR-0136).
        let row_alpha = std::cell::Cell::new(1.0f32);
        // The list under the sliding mod select panel, or the panel (ADR-0152).
        let layer = std::cell::Cell::new(1.0f32);
        // Shared by `rect` and the thumbnails, which go straight in.
        let shape_target = std::cell::RefCell::new(&mut *shapes);
        let mut rect = |rect: &Rect, colour: Color, look: Look| {
            let moved = Rect {
                x: rect.x + shift,
                ..*rect
            };
            let colour = faded(colour, opacity * row_alpha.get() * layer.get());
            let shapes = &mut **shape_target.borrow_mut();
            crate::widgets::draw(shapes, white, &moved, colour, look, theme, scale);
        };
        let now_ns = thumbs.now_ns;
        let target = std::cell::RefCell::new((&mut *text, &mut *glyphs));
        let mut left = |line: &Line, x: f32, centre_y: f32, colour: Color| {
            let position = [x + shift, centre_y - line.layout.height() / 2.0];
            let colour = faded(colour, opacity * row_alpha.get() * layer.get());
            let (text, glyphs) = &mut *target.borrow_mut();
            crate::text::push_text(text, &line.layout, position, colour, glyphs, theme);
        };
        let mut icon = |area: &Rect, colour: Color, glyph: Icon| {
            let area = Rect {
                x: area.x + shift,
                ..*area
            };
            let colour = faded(colour, opacity * row_alpha.get() * layer.get());
            let (text, glyphs) = &mut *target.borrow_mut();
            crate::settings_screen::icons::push_icon(
                text, glyphs, &area, 0.85, colour, glyph, theme,
            );
        };
        // A card's shape, placed with the screen and faded with the row and the layer.
        let mut skewed = |shape: &Shape| {
            let k = opacity * row_alpha.get() * layer.get();
            let mut shape = *shape;
            shape.position[0] += shift;
            shape.colour = faded(shape.colour, k);
            shape.gradient = shape.gradient.map(|g| match g {
                slam_render::shape::Gradient::Horizontal(c) => {
                    slam_render::shape::Gradient::Horizontal(faded(c, k))
                }
                slam_render::shape::Gradient::Vertical(c) => {
                    slam_render::shape::Gradient::Vertical(faded(c, k))
                }
            });
            shape_target.borrow_mut().push_shape(&shape);
        };
        // The storyboards to and from the screen (ADR-0236): each part moves on its own,
        // placed after it is pushed.
        let frame_parts = crate::choreography::song_select_frame(pose.stage);
        let mark = || (shape_target.borrow().len(), target.borrow().0.len());
        let place = |from: (usize, usize), part: crate::choreography::PartPose| {
            if part.is_rest() {
                return;
            }
            let map = Affine::about([0.0, 0.0], 1.0, 0.0, [part.dx * width, part.dy * height]);
            let tint = [1.0, 1.0, 1.0, part.opacity.clamp(0.0, 1.0)];
            shape_target.borrow_mut().transform_from(from.0, &map, tint);
            target.borrow_mut().0.transform_from(from.1, &map, tint);
        };
        // The list stays under the mod select panel, dimmed by its backdrop (ADR-0152).
        {
            layer.set(1.0);
            let status_line = match snapshot.status {
                SongSelectStatus::NoFolder => Some(&self.no_folder),
                SongSelectStatus::Scanning { .. } => Some(&self.scanning),
                SongSelectStatus::Failed => Some(&self.failed),
                SongSelectStatus::Loading => Some(&self.loading),
                SongSelectStatus::Ready => None,
            };
            // The selected difficulty's statistics and local scores, on the left; they give
            // way to the mod panel, whose multiplier stands over them (ADR-0152).
            // They stay seen above the mod panel, dimmed by its backdrop.
            layer.set(1.0);
            let panel_from = mark();
            self.info.push_shapes(
                &mut self.type_setter,
                layout,
                theme,
                snapshot,
                now_ns,
                &mut rect,
                &mut left,
                &mut |shape: &Shape, band: Option<(f32, f32)>| {
                    let from = shape_target.borrow().len();
                    skewed(shape);
                    if let Some((top, bottom)) = band {
                        shape_target.borrow_mut().clip_y_from(from, top, bottom);
                    }
                },
                white,
            );
            place(panel_from, frame_parts[0]);
            layer.set(1.0);
            // The search line.
            let search_from = mark();
            let search = layout.search;
            let mock = &theme.song_mock;
            let mut panel =
                |area: &Rect, radius: f32, fill: Color, shadows: &[crate::theme::Shadow]| {
                    super::card::push_panel(&mut skewed, white, area, radius, fill, shadows, scale);
                };
            // The box runs on past the window's right edge, as the cards do; the count keeps
            // its place inside.
            panel(
                &Rect {
                    width: (layout.window_right - search.x + 2.0 * mock.search_radius * scale)
                        .max(search.width),
                    ..search
                },
                mock.search_radius * scale,
                Color {
                    a: 0.96,
                    ..theme.bg[2]
                },
                &mock.shadow_search,
            );
            // The magnifier, and the number of sets at the right end.
            let lead = search_lead(theme, scale, pad);
            let dimmer = Color {
                a: 0.42,
                ..theme.text
            };
            let glyph = Rect {
                x: search.x + mock.search_pad * scale,
                y: search.y,
                width: mock.search_icon * scale,
                height: search.height,
            };
            icon(&glyph, dimmer, Icon::Search);
            let count = &self.filters.count;
            left(
                count,
                search.x + search.width - mock.search_pad * scale - count.layout.width(),
                search.y + search.height / 2.0,
                super::filter_view::dim(theme),
            );
            if snapshot.query.is_empty() {
                // The status line takes the placeholder's place (ADR-0177).
                let (line, colour) = match status_line {
                    Some(line) => (line, theme.text),
                    None => (&self.search_placeholder, dimmer),
                };
                left(
                    line,
                    search.x + lead,
                    search.y + search.height / 2.0,
                    colour,
                );
            } else {
                // The typed text with its selection and caret, as the settings' search draws
                // them (the caret blinks); it scrolls to keep the caret in view.
                let caret = self.search_type.caret_alpha(now_ns, theme, true);
                let window = Rect {
                    x: layout.search_text.x + shift,
                    ..layout.search_text
                };
                let y =
                    search.y + search.height / 2.0 - self.search_edit.line.layout.height() / 2.0;
                let (text, glyphs) = &mut *target.borrow_mut();
                self.search_edit.push(
                    &mut shape_target.borrow_mut(),
                    text,
                    glyphs,
                    white,
                    theme,
                    &window,
                    y,
                    snapshot.search_scroll,
                    &snapshot.search_sel,
                    theme.text,
                    Some(caret),
                    opacity * row_alpha.get() * layer.get(),
                    scale,
                );
            }
            if snapshot.query.is_empty() {
                // The caret at the start of the placeholder.
                let caret_alpha = self.search_type.caret_alpha(now_ns, theme, false);
                if caret_alpha > 0.0 {
                    let caret = crate::typing::caret_rect(
                        search.x + lead,
                        search.y + search.height / 2.0,
                        self.search.layout.height(),
                        theme,
                        scale,
                    );
                    let colour = Color {
                        a: theme.caret.a * caret_alpha,
                        ..theme.caret
                    };
                    rect(&caret, colour, Look::Pill);
                }
            }
            let mut chevrons = [None; 3];
            self.filters.push_row(
                &layout.filters,
                theme,
                &snapshot.filters,
                &mut panel,
                &mut rect,
                &mut left,
                &mut icon,
                &mut |menu: super::filter_bar::Menu, area: &Rect, colour: Color| {
                    chevrons[menu as usize] = Some((menu, *area, colour));
                },
            );
            // A box's arrow turns over as its list opens.
            for (menu, area, colour) in chevrons.into_iter().flatten() {
                let from = mark();
                icon(&area, colour, Icon::Chevron);
                let open = self
                    .list_open
                    .filter(|&(open, ..)| open == menu)
                    .map_or(0.0, |_| crate::anim::ease_in_out_cubic(self.list_level));
                if open > 0.0 {
                    let [cx, cy] = area.centre();
                    let map = Affine::about(
                        [cx + shift, cy],
                        1.0,
                        std::f32::consts::PI * open,
                        [0.0, 0.0],
                    );
                    target.borrow_mut().0.transform_from(from.1, &map, [1.0; 4]);
                }
            }
            place(search_from, frame_parts[1]);
            if list.sets.is_empty() {
                // In place of the list, they come and go as its first card does.
                let empty_from = mark();
                if snapshot.status == SongSelectStatus::Ready {
                    let y = layout.list.y + theme.song_set_height * scale / 2.0;
                    left(&self.empty, layout.list.x, y, theme.disabled_text);
                }
                if can_choose_folder(list, snapshot.status) {
                    let button = &layout.choose_folder;
                    let fill = if snapshot.folder_hovered {
                        theme.button_hover_fill
                    } else {
                        theme.button_fill
                    };
                    rect(
                        button,
                        fill,
                        Look::Button {
                            highlighted: snapshot.folder_hovered,
                            seed: 0.0,
                            fade: opacity,
                        },
                    );
                    left(
                        &self.choose_folder,
                        button.x + pad,
                        button.y + button.height / 2.0,
                        theme.text,
                    );
                }
                place(
                    empty_from,
                    crate::choreography::song_select_card(pose.stage, 0),
                );
            } else {
                if snapshot.row_count == 0 {
                    let y = layout.list.y + theme.song_set_height * scale / 2.0;
                    left(
                        &self.search_no_matches,
                        layout.list.x,
                        y,
                        theme.disabled_text,
                    );
                }
                let thumb = ThumbGeometry::new(theme, layout);
                let expansion = self
                    .expansion
                    .track(list, snapshot.selected, thumbs.now_ns, theme);
                // Rows pulled in from past the window's ends while the list moves.
                let geometry = &snapshot.geometry;
                let slide = self
                    .shift
                    .track(list, snapshot.selected, thumbs.now_ns, theme);
                let visible = layout.visible_rows(geometry, snapshot.shown_scroll);
                let reach = expansion.reach();
                // A few rows past the view are laid out and their glyphs asked for, so
                // their texts are ready when they scroll in (and while eased rows are
                // drawn inside the view whose places are outside it).
                let reach = reach + PREFILL_ROWS;
                let rows_to_draw = visible.start.saturating_sub(reach)
                    ..(visible.end + reach).min(snapshot.row_count);
                // Rows ease to their places, each on its own, as lazer's panels do: a quick
                // change of selection moves them, never leaves holes (ADR-0172).
                let ease = self.row_motion.begin(thumbs.now_ns, theme.song_row_ease_ms);
                let ease_height = self
                    .height_motion
                    .begin(thumbs.now_ns, theme.song_row_ease_ms);
                let ease_presence = self
                    .presence_motion
                    .begin(thumbs.now_ns, theme.song_row_ease_ms * 2.0);
                let roll_ns = (theme.star_colour_ease_ms.max(0.0) as f64 * 1e6) as u64;
                self.star_motion.begin(thumbs.now_ns, roll_ns);
                self.pp_motion.begin(thumbs.now_ns, roll_ns);
                self.lit_motion
                    .begin(thumbs.now_ns, Theme::ns(theme.song_mock.marker_ms));
                let mut set_top: Option<(usize, f32)> = None;
                // Each card's storyboard part, by its distance from the middle of the view.
                let middle = (visible.start + visible.end) / 2;
                // The card in progress: where its quads start. Its thumbnails go in with
                // the row, so they are in its range.
                let mut card: Option<((usize, usize), crate::choreography::PartPose)> = None;
                // The list is cut to the band under the filter row and above the footer, so
                // nothing of it ever shows over them (ADR-0237); the cut is made before the
                // storyboard moves the card.
                let clip = |from: (usize, usize)| {
                    let [top, bottom] = layout.clip;
                    shape_target.borrow_mut().clip_y_from(from.0, top, bottom);
                    target.borrow_mut().0.clip_y_from(from.1, top, bottom);
                };
                let place_card = |card: &mut Option<_>| {
                    if let Some((from, part)) = card.take() {
                        clip(from);
                        place(from, part);
                    }
                };
                // Rows of a set that is closing stay for a moment: they fade out and ease back
                // under their set, drawn after it from the ghost slots (ADR-0237).
                let live_slots = self.slots.len().saturating_sub(GHOST_SLOTS).max(1);
                let mut live = rows_to_draw;
                let mut ghost: Option<Ghost> = None;
                loop {
                    let (index, ghost_row) = match ghost.as_mut() {
                        Some(g) if g.next < g.count => {
                            g.next += 1;
                            (g.flat, Some((g.set, g.next - 1, *g)))
                        }
                        _ => {
                            ghost = None;
                            match live.next() {
                                Some(index) => (index, None),
                                None => break,
                            }
                        }
                    };
                    place_card(&mut card);
                    card = Some((
                        mark(),
                        crate::choreography::song_select_card(pose.stage, index.abs_diff(middle)),
                    ));
                    let row = match ghost_row {
                        Some((set, difficulty, _)) => Row::Difficulty { set, difficulty },
                        None => {
                            let Some(row) = snapshot.row_at(index) else {
                                continue;
                            };
                            row
                        }
                    };
                    let slot_ix = match ghost_row {
                        Some((_, d, _)) => live_slots + d,
                        None => index % live_slots,
                    };
                    let slot = &mut self.slots[slot_ix];
                    let text_shift = if reserves && matches!(row, Row::Set(_)) {
                        thumb.text_shift
                    } else {
                        0.0
                    };
                    let by_width = self.mapped_by.layout.width() + 4.0 * scale;
                    if !Self::fill(
                        slot,
                        &mut self.type_setter,
                        theme,
                        layout,
                        &self.pp_suffix,
                        snapshot.generation,
                        list,
                        row,
                        text_shift,
                        by_width,
                    ) {
                        continue;
                    }
                    if let Row::Difficulty { set, difficulty } = row
                        && let Some(d) = list
                            .sets
                            .get(set)
                            .and_then(|s| s.difficulties.get(difficulty))
                    {
                        Self::roll(
                            slot,
                            &mut self.type_setter,
                            (&mut self.star_motion, &mut self.pp_motion),
                            theme,
                            layout,
                            &self.pp_suffix,
                            d,
                        );
                    }
                    if !slot.requested {
                        slot.requested = true;
                        let cache = &mut *target.borrow_mut().1;
                        for line in [&slot.primary, &slot.secondary, &slot.mapper, &slot.pp] {
                            for g in line.layout.glyphs() {
                                let _ = cache.glyph(GlyphKey::of(g));
                            }
                        }
                    }
                    let (primary_line, secondary_line, pp_line) =
                        (&slot.primary, &slot.secondary, &slot.pp);
                    // The opening set's difficulties fade in (ADR-0136); where rows are is
                    // the easing's.
                    let (_, alpha) = match ghost_row {
                        Some((_, _, g)) => (0.0, g.alpha),
                        None => expansion.offset(row),
                    };
                    row_alpha.set(alpha);
                    let target = geometry.top(index);
                    let (key, start) = match row {
                        Row::Set(set) => {
                            (list.sets.get(set).map_or(0, |s| s.key) | SET_KEY_BIT, None)
                        }
                        // A difficulty new to the list slides out from under its set.
                        Row::Difficulty { set, difficulty } => (
                            list.sets
                                .get(set)
                                .and_then(|s| s.difficulties.get(difficulty))
                                .map_or(0, |d| d.key)
                                & !SET_KEY_BIT,
                            set_top.filter(|&(s, _)| s == set).map(|(_, top)| top),
                        ),
                    };
                    let (y, height) = if let Some((_, d, g)) = ghost_row {
                        // A ghost row stands where it would if its set were still open,
                        // drawn in as far as the set has closed.
                        (g.row_y(d, layout), g.row_height(layout))
                    } else {
                        let top = self.row_motion.track(key, target, start, ease);
                        if let Row::Set(set) = row {
                            set_top = Some((set, top));
                        }
                        let y = layout.list.y + (top - snapshot.shown_scroll) * scale;
                        let height = self.height_motion.track(
                            key,
                            layout.plate_height(geometry, index),
                            None,
                            ease_height,
                        );
                        // A set that is closing leaves its difficulties behind to fade.
                        if let Row::Set(set) = row
                            && let Some(&(_, count, open)) = expansion
                                .closed
                                .iter()
                                .flatten()
                                .find(|(closed, ..)| *closed == set)
                            && open > 0.0
                        {
                            ghost = Some(Ghost {
                                set,
                                count: count.min(GHOST_SLOTS),
                                next: 0,
                                flat: index,
                                y,
                                height,
                                alpha: open,
                                slide: if theme.animations == crate::theme::Animations::Full {
                                    open
                                } else {
                                    1.0
                                },
                            });
                        }
                        (y, height)
                    };
                    let alpha = if ghost_row.is_some() {
                        alpha
                    } else {
                        alpha
                            * self
                                .presence_motion
                                .track(key, 1.0, Some(0.0), ease_presence)
                    };
                    let centre_y = y + height / 2.0;
                    // Nothing of the list shows over the search line and the filter row, nor
                    // under the footer: cards fade out at the ends (the mockup's mask).
                    let edge = layout.edge_alpha(y, height);
                    if edge <= 0.0 {
                        continue;
                    }
                    row_alpha.set(alpha * edge);
                    // The rows sit on the arc, the open set and the difficulties a little
                    // left of it; the others ease to their places (ADR-0149, ADR-0237).
                    let lift = match row {
                        Row::Set(_) => layout.open_lift,
                        Row::Difficulty { .. } => layout.difficulty_lift,
                    };
                    let moved = slide.of(row) * scale;
                    let area = Rect {
                        x: layout.list.x + layout.arc_x(centre_y) - lift + moved,
                        y,
                        width: layout.card_width,
                        height,
                    };
                    let plate = super::card::Plate {
                        rect: area,
                        skew: layout.skew,
                    };
                    // The texts stay upright on the skewed card, so they lean with it.
                    let lean_at = |cy: f32| (centre_y - cy) * layout.skew.tan();
                    // The selected set's row is lit as the selected difficulty's (ADR-0149).
                    let selected = match row {
                        Row::Difficulty { set, difficulty } => {
                            snapshot.selected == Some((set, difficulty))
                        }
                        Row::Set(set) => snapshot.selected.is_some_and(|(s, _)| s == set),
                    };
                    let (set_index, raw_stars) = match row {
                        Row::Set(set) => (set, None),
                        Row::Difficulty { set, difficulty } => (
                            set,
                            list.sets
                                .get(set)
                                .and_then(|s| s.difficulties.get(difficulty))
                                .and_then(|d| d.stars),
                        ),
                    };
                    // The rating's colour eases to a new rating, as the info panel's does.
                    let eased = raw_stars.map(|to| self.star_motion.track(key, to));
                    let stars = match row {
                        Row::Set(_) => None,
                        Row::Difficulty { .. } => eased,
                    };
                    let seed = index as f32 * 0.29;
                    let tint = stars.map_or(theme.accent, crate::star_colour::for_stars);
                    let beat = snapshot.beat.unwrap_or(0.0);
                    let strength = theme.pattern();
                    let pattern = (snapshot.beat.is_some() && strength > 0.0)
                        .then(|| (strength, crate::widgets::pattern_seed(seed)));
                    // The set's art over the whole card, fading in (ADR-0174).
                    let image = (thumbs.enabled && matches!(row, Row::Set(_)))
                        .then(|| {
                            index
                                .checked_sub(snapshot.first_row)
                                .and_then(|i| thumbs.rows.get(i))
                                .copied()
                                .flatten()
                        })
                        .flatten();
                    let art = match image {
                        Some(image) if thumbs.full => {
                            let fade = fade_alpha(
                                &mut self.fades,
                                &mut self.fade_next,
                                image.handle,
                                thumbs.now_ns,
                                theme.song_plate_fade_ms,
                            );
                            Some(super::card::Art {
                                region: image.region,
                                alpha: ease_out_quint(fade),
                            })
                        }
                        _ => None,
                    };
                    // How far the row is the selected one: the marker slides out from under its
                    // card as it becomes selected, back in as it leaves (ADR-0237).
                    let lit = self.lit_motion.track(key, f32::from(u8::from(selected)));
                    let kind = match row {
                        Row::Set(_) => super::card::Kind::Set { open: selected },
                        Row::Difficulty { .. } => {
                            super::card::Kind::Difficulty { lit, colour: tint }
                        }
                    };
                    // The marker is drawn under its card: the card's edge hides the part not out
                    // yet. It follows the card as it eases and is cut by the list's mask and
                    // band as the card is.
                    if lit > 0.003 {
                        let small = matches!(row, Row::Difficulty { .. });
                        let (bar, shown) = super::card::marker_slide(
                            &area,
                            small,
                            lit,
                            theme.animations != crate::theme::Animations::Reduced,
                            theme,
                            scale,
                        );
                        let mask = alpha * edge.min(layout.edge_alpha(bar.y, bar.height));
                        row_alpha.set(mask * shown);
                        super::card::push_marker(
                            &mut skewed,
                            white,
                            &bar,
                            layout.skew,
                            small,
                            snapshot.beat.unwrap_or(0.0),
                            theme.animations == crate::theme::Animations::Full
                                && snapshot.beat.is_some(),
                            theme,
                            scale,
                        );
                        row_alpha.set(alpha * edge);
                    }
                    super::card::push_card(
                        &mut skewed,
                        white,
                        &plate,
                        kind,
                        art,
                        beat,
                        pattern,
                        theme,
                        scale,
                    );
                    // A small thumbnail left of the texts (ADR-0127).
                    if thumbs.enabled && !thumbs.full && matches!(row, Row::Set(_)) {
                        let size = [thumb.width, thumb.height];
                        let base = Shape {
                            radius: theme.song_mock.card_radius * scale * 0.7,
                            skew: layout.skew,
                            ..Shape::new(
                                white.texture,
                                white.uv,
                                [
                                    area.x + thumb.inset + theme.song_mock.thumb_nudge * scale,
                                    area.y + thumb.inset,
                                ],
                                size,
                                faded(theme.accent, PLACEHOLDER_ALPHA),
                            )
                        };
                        skewed(&base);
                        if let Some(image) = image {
                            let alpha = fade_alpha(
                                &mut self.fades,
                                &mut self.fade_next,
                                image.handle,
                                thumbs.now_ns,
                                theme.song_thumbnail_fade_ms,
                            );
                            skewed(&Shape {
                                colour: faded(Color::WHITE, alpha),
                                texture: image.region.texture,
                                uv: plate_uv(
                                    image.region.uv,
                                    [
                                        image.region.size.width as f32,
                                        image.region.size.height as f32,
                                    ],
                                    size[0],
                                    size[1],
                                    (0.0, 1.0),
                                ),
                                upright: true,
                                ..base
                            });
                        }
                    }
                    let x = area.x + theme.song_mock.text_left * scale + text_shift;
                    if matches!(row, Row::Set(_)) {
                        let set_row = list.sets.get(set_index);
                        let mapper_line = &slot.mapper;
                        let (title_h, artist_h) =
                            (primary_line.layout.height(), secondary_line.layout.height());
                        let meta_h = mapper_line
                            .layout
                            .height()
                            .max(self.mapped_by.layout.height())
                            .max(theme.song_mock.dot_height * scale);
                        let (gap_artist, gap_meta) = (
                            theme.song_mock.card_gap_artist * scale,
                            theme.song_mock.card_gap_meta * scale,
                        );
                        let total = title_h + gap_artist + artist_h + gap_meta + meta_h;
                        let start = centre_y - total / 2.0;
                        let title_y = start + title_h / 2.0;
                        let artist_y = start + title_h + gap_artist + artist_h / 2.0;
                        let meta_y = start + total - meta_h / 2.0;
                        left(primary_line, x + lean_at(title_y), title_y, theme.text);
                        left(
                            secondary_line,
                            x + lean_at(artist_y),
                            artist_y,
                            faded(theme.text, ARTIST_ALPHA),
                        );
                        let mut meta_x = x + lean_at(meta_y);
                        // The best local rank, if the set was played (`.status`).
                        if let Some(rank) = set_row.and_then(|s| rank_index(s.best_rank)) {
                            let [r, g, b] = RANKS[rank].ink;
                            let letters = &self.rank_lines[rank];
                            let pad = RANK_PAD * scale;
                            let width = letters.layout.width() + 2.0 * pad;
                            let badge_h =
                                letters.layout.height() + 2.0 * theme.song_mock.badge_pad_y * scale;
                            let badge = Rect {
                                x: meta_x,
                                y: meta_y - badge_h / 2.0,
                                width,
                                height: badge_h,
                            };
                            let ink = Color { r, g, b, a: 1.0 };
                            rect(
                                &badge,
                                faded(ink, RANK_FILL_ALPHA),
                                Look::Radius(theme.song_mock.badge_radius),
                            );
                            skewed(&Shape {
                                radius: theme.song_mock.badge_radius * scale,
                                outline: theme.song_mock.outline * scale / 2.0,
                                ..Shape::new(
                                    white.texture,
                                    white.uv,
                                    [badge.x, badge.y],
                                    [badge.width, badge.height],
                                    ink,
                                )
                            });
                            left(letters, meta_x + pad, meta_y, ink);
                            meta_x += width + RANK_GAP * scale;
                        }
                        left(&self.mapped_by, meta_x, meta_y, theme.song_hint_text);
                        meta_x +=
                            self.mapped_by.layout.width() + theme.song_mock.card_gap_by * scale;
                        left(mapper_line, meta_x, meta_y, theme.text);
                        meta_x += mapper_line.layout.width() + CARD_ITEM_GAP * scale;
                        // One strip per difficulty, in its colour, by stars.
                        let dots = set_row.map_or(&[][..], |s| s.difficulties.as_slice());
                        let (dot_w, dot_h) = (
                            theme.song_mock.dot_width * scale,
                            theme.song_mock.dot_height * scale,
                        );
                        let dot_gap = theme.song_mock.dot_gap * scale;
                        for (n, d) in dots.iter().take(MAX_DOTS).enumerate() {
                            rect(
                                &Rect {
                                    x: meta_x + n as f32 * (dot_w + dot_gap),
                                    y: meta_y - dot_h / 2.0,
                                    width: dot_w,
                                    height: dot_h,
                                },
                                d.stars.map_or(theme.accent, |s| {
                                    crate::star_colour::accent_for(crate::star_colour::for_stars(s))
                                }),
                                Look::Radius(theme.song_mock.dot_radius),
                            );
                        }
                    } else {
                        // The name at the top left, the ten small stars under it.
                        let m = &theme.song_mock;
                        let name_y = y
                            + (m.difficulty_name_top + DIFFICULTY_NAME_DROP) * scale
                            + primary_line.layout.height() / 2.0;
                        let name_x = area.x + m.difficulty_left * scale;
                        left(primary_line, name_x + lean_at(name_y), name_y, theme.text);
                        if let Some(stars) = stars
                            && theme.song_difficulty_info.stars()
                        {
                            let star = m.difficulty_star * scale;
                            let star_y =
                                y + (m.difficulty_stars_top + DIFFICULTY_STARS_DROP) * scale;
                            let lit = super::card::filled_stars(stars);
                            let accent = crate::star_colour::accent_for(tint);
                            let star_x = area.x
                                + m.difficulty_stars_left * scale
                                + lean_at(star_y + star / 2.0);
                            for n in 0..STAR_COUNT {
                                let colour = if n < lit {
                                    accent
                                } else {
                                    faded(Color::WHITE, 0.18)
                                };
                                rect(
                                    &Rect {
                                        x: star_x
                                            + n as f32 * (star + m.difficulty_star_gap * scale),
                                        y: star_y,
                                        width: star,
                                        height: star,
                                    },
                                    colour,
                                    Look::Star,
                                );
                            }
                            // Past a full row, the whole stars beyond ten in a small chip.
                            if let Some(beyond) = super::card::stars_beyond_the_row(stars) {
                                let line = &self.plus_lines[beyond - 1];
                                let (pad_x, pad_y) = (RANK_PAD * scale, m.badge_pad_y * scale);
                                let chip = Rect {
                                    x: star_x
                                        + STAR_COUNT as f32
                                            * (star + m.difficulty_star_gap * scale)
                                        + star * 0.25,
                                    y: star_y + star / 2.0 - line.layout.height() / 2.0 - pad_y,
                                    width: line.layout.width() + 2.0 * pad_x,
                                    height: line.layout.height() + 2.0 * pad_y,
                                };
                                rect(&chip, faded(accent, 0.22), Look::Radius(m.badge_radius));
                                left(line, chip.x + pad_x, star_y + star / 2.0, accent);
                            }
                        }
                        // The performance, then the pill, at the card's right.
                        // The card runs on past the window's edge; its texts keep to the
                        // overhang of the mockup's own layout, so they stay on screen when
                        // the list is held off the left (a big interface scale).
                        let overhang = (m.card_width - m.arc_reach).max(0.0) * scale;
                        let right = (area.x + area.width).min(layout.window_right + overhang);
                        if !pp_line.text.is_empty() {
                            // On the pill's line: the same size, so the same baseline.
                            let pp_y = difficulty_line_y(y, m, scale, pp_line.layout.height());
                            left(
                                pp_line,
                                right - m.difficulty_pp_right * scale - pp_line.layout.width()
                                    + lean_at(pp_y),
                                pp_y,
                                theme.song_hint_text,
                            );
                        }
                        if let Some(stars) = stars
                            && !secondary_line.text.is_empty()
                        {
                            let line = secondary_line;
                            let icon_size = line.layout.height() * 0.8;
                            let width = line.layout.width()
                                + 2.0 * m.pill_pad_x * scale
                                + icon_size
                                + m.pill_icon_gap * scale;
                            let pill_h = line.layout.height() + 2.0 * m.pill_pad_y * scale;
                            let pill_y = difficulty_line_y(y, m, scale, line.layout.height());
                            let pill_x =
                                right - m.difficulty_pill_right * scale - width + lean_at(pill_y);
                            rect(
                                &Rect {
                                    x: pill_x,
                                    y: pill_y - pill_h / 2.0,
                                    width,
                                    height: pill_h,
                                },
                                tint,
                                Look::Radius(m.pill_radius),
                            );
                            // A pill in a colour as dark as the card keeps its colour and
                            // gets a light 1 px outline inside its edge.
                            if crate::star_colour::is_dark(tint) {
                                skewed(&Shape {
                                    radius: m.pill_radius * scale,
                                    outline: scale.max(1.0),
                                    ..Shape::new(
                                        white.texture,
                                        white.uv,
                                        [pill_x, pill_y - pill_h / 2.0],
                                        [width, pill_h],
                                        faded(crate::star_colour::accent_for(tint), 0.9),
                                    )
                                });
                            }
                            let ink = crate::star_colour::text_for_stars(stars);
                            rect(
                                &Rect {
                                    x: pill_x + m.pill_pad_x * scale,
                                    y: pill_y - icon_size / 2.0,
                                    width: icon_size,
                                    height: icon_size,
                                },
                                ink,
                                Look::Star,
                            );
                            left(
                                line,
                                pill_x + m.pill_pad_x * scale + icon_size + m.pill_icon_gap * scale,
                                pill_y,
                                ink,
                            );
                        }
                    }
                }
                place_card(&mut card);
                row_alpha.set(1.0);
                // The scrollbar over the plates, which run past the window's edge
                // (ADR-0174); it follows the rows in the mod panel's fade.
                // The scrollbar comes and goes with the middle card.
                let bar_from = mark();
                let mut bar = super::scrollbar_of(geometry, layout);
                if bar.is_scrollable() {
                    // The faint track behind the thumb.
                    skewed(&Shape {
                        radius: bar.track.width / 2.0,
                        ..Shape::new(
                            white.texture,
                            white.uv,
                            [bar.track.x, bar.track.y],
                            [bar.track.width, bar.track.height],
                            faded(Color::WHITE, 0.06),
                        )
                    });
                }
                bar.track.x += shift;
                self.bar_look.push_carousel(
                    &mut shape_target.borrow_mut(),
                    white,
                    &bar,
                    snapshot.shown_scroll,
                    snapshot.pointer,
                    snapshot.scrollbar_held,
                    opacity * layer.get(),
                    theme,
                    scale,
                    now_ns,
                );
                clip(bar_from);
                place(
                    bar_from,
                    crate::choreography::song_select_card(pose.stage, 0),
                );
            }
            layer.set(1.0);
            // The refused play's reason, above the footer, on a backing of its own.
            if snapshot.no_audio {
                // It comes and goes with the footer it stands on.
                let hint_from = mark();
                let hint = layout.hint;
                rect(&hint, theme.song_search_fill, Look::Round);
                let line = &self.no_audio;
                left(line, hint.x + pad, hint.y + hint.height / 2.0, theme.text);
                place(hint_from, frame_parts[2]);
            }
            // The footer bar slides up from below with the screen (ADR-0175); the open mod
            // panel covers it, so it fades as the panel comes (ADR-0242).
            layer.set(1.0 - panel_back);
            let footer_from = mark();
            let bar = layout.footer.bar;
            let up = footer_down * bar.height;
            super::card::push_panel(
                &mut skewed,
                white,
                &Rect {
                    y: bar.y + up,
                    ..bar
                },
                0.0,
                Color {
                    a: 1.0,
                    ..theme.bg[0]
                },
                &[theme.song_mock.shadow_footer],
                scale,
            );
            let anim = &self.footer_anim;
            let buttons = layout.footer.animated(anim.presence());
            let presence = anim.presence();
            let flash = anim.mods_flash(now, theme);
            let mix = |a: Color, b: Color, t: f32| Color {
                r: a.r + (b.r - a.r) * t,
                g: a.g + (b.g - a.g) * t,
                b: a.b + (b.b - a.b) * t,
                a: a.a + (b.a - a.a) * t,
            };
            // `open` is how far the button's place is open (its fade); `selected` keeps a
            // preset lit while the current mods are it.
            let draw_button = |rect: &mut dyn FnMut(&Rect, Color, Look),
                               rect_of: Rect,
                               button: FooterButton,
                               seed: f32,
                               open: f32,
                               lit: bool,
                               flat: Option<f32>| {
                let hot = anim.hover(button);
                let press = anim.press(button);
                let mut fill = mix(theme.bg[3], theme.bg[4], hot.max(press));
                if button == FooterButton::Mods {
                    fill = mix(fill, theme.accent, flash * theme.footer_flash_mix);
                }
                // Pressed in, the button pops a little larger, as lazer's does.
                let grow = press * theme.footer_pop;
                let area = Rect {
                    x: rect_of.x - rect_of.width * grow / 2.0,
                    y: rect_of.y + up - rect_of.height * grow / 2.0,
                    width: rect_of.width * (1.0 + grow),
                    height: rect_of.height * (1.0 + grow),
                };
                let on = lit || press > 0.5 || (button == FooterButton::Mods && snapshot.mods.open);
                if let Some(idle) = flat {
                    // A flat button (ADR-0210): `idle` of its fill at rest, all of it under the
                    // pointer; lit while the mod panel is open.
                    fill.a *= idle + (1.0 - idle) * hot.max(press);
                    if on {
                        fill = mix(fill, theme.accent, 0.3);
                    }
                    rect(&area, fill, Look::Radius(theme.song_mock.button_radius));
                    return;
                }
                rect(
                    &area,
                    fill,
                    Look::Button {
                        highlighted: on,
                        seed,
                        fade: opacity * open,
                    },
                );
            };
            let centred_label = |line: &Line, area: &Rect| {
                (
                    area.x + (area.width - line.layout.width()) / 2.0,
                    area.y + area.height / 2.0 + up,
                )
            };
            // The buttons of the bar (ADR-0210): Back is a chevron and its word, with a fill
            // only under the pointer; Mods, Random and Options are flat buttons with their
            // key hints when those are on.
            let hint_chip = |line: &Line| line.layout.width() + 10.0 * scale;
            let hints = theme.hotkey_hints;
            let mid = |area: &Rect| area.y + area.height / 2.0 + up;
            draw_button(
                &mut rect,
                buttons.back,
                FooterButton::Back,
                0.0,
                1.0,
                false,
                Some(0.0),
            );
            {
                let area = buttons.back;
                let side = area.height * 0.42;
                let line = &self.footer_back;
                let total = side + 4.0 * scale + line.layout.width();
                let x = area.x + (area.width - total) / 2.0;
                let colour = faded(theme.text, 0.65 + 0.35 * anim.hover(FooterButton::Back));
                let mut target = target.borrow_mut();
                let (text, glyphs) = &mut *target;
                let icon_colour = faded(colour, opacity * layer.get());
                crate::text::push_icon(
                    text,
                    glyphs,
                    slam_text::Icon::ChevronLeft,
                    [x + shift, mid(&area) - side / 2.0],
                    side,
                    icon_colour,
                    theme,
                );
                drop(target);
                left(line, x + side + 4.0 * scale, mid(&area), colour);
            }
            draw_button(
                &mut rect,
                buttons.mods,
                FooterButton::Mods,
                0.0,
                1.0,
                false,
                Some(1.0),
            );
            {
                let area = buttons.mods;
                let title = &self.footer_mods;
                let count = &self.mods_count;
                let chip = &self.key_hints[0];
                let badge = if count.text.is_empty() {
                    0.0
                } else {
                    count.layout.width().max(count.layout.height()) + 8.0 * scale
                };
                let hints = hints && !chip.text.is_empty();
                let hint = if hints { hint_chip(chip) } else { 0.0 };
                let gaps = [badge > 0.0, hints].map(|on| if on { 7.0 * scale } else { 0.0 });
                let total = title.layout.width() + badge + hint + gaps[0] + gaps[1];
                let mut x = area.x + (area.width - total) / 2.0;
                left(title, x, mid(&area), theme.text);
                x += title.layout.width() + gaps[0];
                if badge > 0.0 {
                    let height = count.layout.height() + 3.0 * scale;
                    rect(
                        &Rect {
                            x,
                            y: mid(&area) - height / 2.0,
                            width: badge,
                            height,
                        },
                        theme.highlight,
                        Look::Radius(theme.song_mock.count_radius),
                    );
                    left(
                        count,
                        x + (badge - count.layout.width()) / 2.0,
                        mid(&area),
                        BADGE_INK,
                    );
                    x += badge;
                }
                x += gaps[1];
                if hints {
                    let height = chip.layout.height() + 4.0 * scale;
                    skewed(&Shape {
                        radius: theme.song_mock.chip_radius * scale,
                        outline: theme.song_mock.outline * scale / 2.0,
                        ..Shape::new(
                            white.texture,
                            white.uv,
                            [x, mid(&area) - height / 2.0],
                            [hint, height],
                            theme.bg[4],
                        )
                    });
                    left(
                        chip,
                        x + 5.0 * scale,
                        mid(&area),
                        Color {
                            a: 0.42,
                            ..theme.text
                        },
                    );
                }
            }
            for (button, area, label, chip) in [
                (
                    FooterButton::Random,
                    buttons.random,
                    &self.footer_random,
                    &self.key_hints[1],
                ),
                (
                    FooterButton::Options,
                    buttons.options,
                    &self.footer_options,
                    &self.key_hints[2],
                ),
            ] {
                draw_button(&mut rect, area, button, 0.0, 1.0, false, Some(1.0));
                let hints = hints && !chip.text.is_empty();
                let hint = if hints { hint_chip(chip) } else { 0.0 };
                let gap = if hints { 8.0 * scale } else { 0.0 };
                let total = label.layout.width() + gap + hint;
                let x = area.x + (area.width - total) / 2.0;
                left(label, x, mid(&area), theme.text);
                if hints {
                    let height = chip.layout.height() + 4.0 * scale;
                    let x = x + label.layout.width() + gap;
                    skewed(&Shape {
                        radius: theme.song_mock.chip_radius * scale,
                        outline: theme.song_mock.outline * scale / 2.0,
                        ..Shape::new(
                            white.texture,
                            white.uv,
                            [x, mid(&area) - height / 2.0],
                            [hint, height],
                            theme.bg[4],
                        )
                    });
                    left(
                        chip,
                        x + 5.0 * scale,
                        mid(&area),
                        Color {
                            a: 0.42,
                            ..theme.text
                        },
                    );
                }
            }
            for i in 0..buttons.preset_count.min(self.presets.len()) {
                let open = presence.presets[i];
                let lit = snapshot.current_preset == Some(i);
                draw_button(
                    &mut rect,
                    buttons.presets[i],
                    FooterButton::Preset(i),
                    0.3 + i as f32 * 0.07,
                    open,
                    lit,
                    Some(1.0),
                );
                let (x, y) = centred_label(&self.presets[i], &buttons.presets[i]);
                left(&self.presets[i], x, y, faded(theme.text, open));
            }
            if let Some(area) = buttons.pin {
                draw_button(
                    &mut rect,
                    area,
                    FooterButton::Pin,
                    0.7,
                    presence.pin,
                    false,
                    Some(presence.pin.min(1.0)),
                );
                let (x, y) = centred_label(&self.footer_pin, &area);
                left(&self.footer_pin, x, y, faded(theme.text, presence.pin));
            }
            if let Some(area) = buttons.reset {
                draw_button(
                    &mut rect,
                    area,
                    FooterButton::Reset,
                    0.8,
                    presence.reset,
                    false,
                    Some(presence.reset.min(1.0)),
                );
                let (x, y) = centred_label(&self.footer_reset, &area);
                left(&self.footer_reset, x, y, faded(theme.text, presence.reset));
            }
            // The selected mods as pills after the last button, each in its column's colour,
            // as far as the corner logo leaves room (ADR-0210).
            {
                let mut end = buttons.options.x + buttons.options.width;
                for area in buttons.presets[..buttons.preset_count]
                    .iter()
                    .chain(buttons.pin.iter())
                    .chain(buttons.reset.iter())
                {
                    end = end.max(area.x + area.width);
                }
                let mut x = end + 14.0 * scale;
                self.signs_end.set(0.0);
                let limit = layout.logo_centre[0] - layout.logo_size * 0.5;
                let height = buttons.back.height * 0.62;
                let centre = buttons.back.y + buttons.back.height / 2.0 + up;
                'pills: for (column, tiles) in self.mod_panel.acronyms().iter().enumerate() {
                    for (index, line) in tiles.iter().enumerate() {
                        if snapshot.mods.active[column] >> index & 1 == 0 {
                            continue;
                        }
                        let detail = self.pill_details[..self.pill_detail_count]
                            .iter()
                            .zip(&self.pill_detail_of)
                            .find(|(_, of)| **of == (column, index))
                            .map(|(detail, _)| detail);
                        let gap = 5.0 * scale;
                        let width = line.layout.width()
                            + 16.0 * scale
                            + detail.map_or(0.0, |d| gap + d.layout.width());
                        if x + width > limit {
                            break 'pills;
                        }
                        let ink = crate::mod_sign::ink(theme, column);
                        rect(
                            &Rect {
                                x,
                                y: centre - height / 2.0,
                                width,
                                height,
                            },
                            crate::mod_sign::plate(theme, column),
                            Look::Radius(crate::mod_sign::radius(height) / scale),
                        );
                        left(line, x + 8.0 * scale, centre, ink);
                        if let Some(detail) = detail {
                            left(
                                detail,
                                x + 8.0 * scale + line.layout.width() + gap,
                                centre,
                                faded(ink, 0.8),
                            );
                        }
                        self.signs_end.set(x + width);
                        x += width + 6.0 * scale;
                    }
                }
            }
            // Its way to the menu is its own; the storyboard has the others.
            let footer_part = if to_menu {
                crate::choreography::PartPose::REST
            } else {
                frame_parts[2]
            };
            place(footer_from, footer_part);
            layer.set(1.0);
        }
        // The beating logo in the corner, over the list's texts and under the mod select
        // panel (ADR-0186).
        let logo_split = thumbs.logo.map(|_| {
            (
                shape_target.borrow().len() as u32,
                target.borrow().0.len() as u32,
            )
        });
        if let Some(art) = thumbs.logo {
            let layout = &self.layout;
            // The main menu's logo with its visualiser, as it flies between the screens
            // (ADR-0246).
            crate::menu::view::push_logo(
                &mut shape_target.borrow_mut(),
                art,
                white,
                theme,
                &snapshot.logo,
                [
                    layout.logo_centre[0] + pose.offset * width,
                    layout.logo_centre[1],
                ],
                layout.logo_size,
                pose.opacity,
                None,
            );
        }
        let panel = panel_back > 0.0 || panel_columns;
        // An open filter list is drawn over the rows, in the layer of the mod select panel.
        // The open list opens and closes with the toolbar popups' motion (ADR-0233).
        let list_wanted = snapshot.filters.open.is_some() && !panel;
        if let Some(open) = snapshot.filters.open {
            if self.list_open.is_none_or(|(menu, ..)| menu != open.0) {
                // Another box's list opens from the start.
                self.list_hl = open.2 as f32;
                self.list_level = 0.0;
            }
            self.list_open = Some(open);
        }
        let dt = now.saturating_sub(self.list_clock);
        self.list_clock = now;
        self.list_level = crate::popup_motion::step(self.list_level, list_wanted, dt, &self.theme);
        if let Some((_, _, target)) = self.list_open {
            // The highlight eases to the row under the pointer or the keys.
            let tau = f64::from(self.theme.control_slide_ms.max(0.0)) * 1e6 / 3.0;
            let keep = if tau <= 0.0 || self.theme.animations == crate::theme::Animations::Off {
                0.0
            } else {
                (-(dt.min(100_000_000) as f64) / tau).exp() as f32
            };
            self.list_hl = target as f32 + (self.list_hl - target as f32) * keep;
        }
        let list_open = self.list_level > 0.0 && !panel;
        let mut popup_split = None;
        let split = (panel || list_open).then(|| {
            (
                shape_target.borrow().len() as u32,
                target.borrow().0.len() as u32,
            )
        });
        if panel {
            // The panel over the screen (ADR-0242): the backdrop dims the screen as the
            // panel rises from below, as the settings panel comes in from the left.
            let mut painter = super::mod_view::Painter {
                rect: &mut rect,
                text: &mut left,
                icon: &mut icon,
                edit: &mut |field: &crate::widgets::edit_line::EditLineView,
                            window: &Rect,
                            y: f32,
                            scroll: f32,
                            selection: &crate::widgets::Selection,
                            ink: Color,
                            caret: Option<f32>| {
                    let window = Rect {
                        x: window.x + shift,
                        ..*window
                    };
                    let (text, glyphs) = &mut *target.borrow_mut();
                    field.push(
                        &mut shape_target.borrow_mut(),
                        text,
                        glyphs,
                        white,
                        theme,
                        &window,
                        y,
                        scroll,
                        selection,
                        ink,
                        caret,
                        opacity * row_alpha.get() * layer.get(),
                        scale,
                    );
                },
                mark: &|| (shape_target.borrow().len(), target.borrow().0.len()),
                clip: &mut |from: (usize, usize), top: f32, bottom: f32| {
                    shape_target.borrow_mut().clip_y_from(from.0, top, bottom);
                    target.borrow_mut().0.clip_y_from(from.1, top, bottom);
                },
                layer: &layer,
                transform: &mut |from: (usize, usize),
                                 map: &slam_render::sprite::Affine,
                                 alpha: f32| {
                    let tint = [1.0, 1.0, 1.0, alpha];
                    shape_target.borrow_mut().transform_from(from.0, map, tint);
                    target.borrow_mut().0.transform_from(from.1, map, tint);
                },
            };
            self.mod_panel.draw(
                &mut painter,
                &snapshot.mods,
                &snapshot.presets,
                &layout.mods,
                theme,
                panel_back,
                now_ns,
            );
            // A mod's settings, a tile's tooltip or a preset's menu over the panel, in a layer
            // of their own (ADR-0242, ADR-0323).
            if snapshot.mods.menu.is_some()
                || self.mod_panel.has_tooltip(now_ns, theme)
                || self.mod_panel.has_settings(now_ns, theme)
            {
                let (shapes, texts) = (painter.mark)();
                popup_split = Some((shapes as u32, texts as u32));
                self.mod_panel.draw_settings_layer(
                    &mut painter,
                    &snapshot.mods,
                    &layout.mods,
                    theme,
                    panel_back,
                    now_ns,
                );
                self.mod_panel.draw_tooltip(
                    &mut painter,
                    &snapshot.mods,
                    &layout.mods,
                    theme,
                    panel_back,
                    now_ns,
                );
                self.mod_panel.draw_menu_layer(
                    &mut painter,
                    &snapshot.mods,
                    &layout.mods,
                    theme,
                    panel_back,
                );
            }
        }
        if !panel {
            self.mod_panel.rest();
        }
        if list_open && let Some((menu, scroll, _)) = self.list_open {
            layer.set(1.0);
            let level = super::filter_view::ListLevel::new(
                self.list_level,
                theme.animations != crate::theme::Animations::Full,
            );
            let rows = std::cell::Cell::new((0, 0));
            let (top, bottom) = self.filters.push_list(
                &layout.filters,
                theme,
                &snapshot.filters,
                (menu, scroll, self.list_hl),
                level,
                &mut |area: &Rect, radius: f32, fill: Color, shadows: &[crate::theme::Shadow]| {
                    super::card::push_panel(&mut skewed, white, area, radius, fill, shadows, scale);
                },
                &mut rect,
                &mut left,
                &mut icon,
                &layer,
                &mut || rows.set(mark()),
            );
            // The rows keep inside the card while it grows.
            let from = rows.get();
            shape_target.borrow_mut().clip_y_from(from.0, top, bottom);
            target.borrow_mut().0.clip_y_from(from.1, top, bottom);
        }
        // A listed score's card and menu, over everything but the panel and the lists
        // (ADR-0237).
        let scores = snapshot.details.and_then(|d| d.scores);
        let free = !panel && !list_open;
        if self.score_overlay.update(
            &mut self.type_setter,
            theme,
            &self.layout,
            snapshot.score_hovered.filter(|_| free),
            snapshot.score_menu.filter(|_| free),
            scores.as_ref(),
            now_ns,
        ) && free
        {
            layer.set(1.0);
            popup_split = Some((
                shape_target.borrow().len() as u32,
                target.borrow().0.len() as u32,
            ));
            let mut painter = CardPainter {
                panel: |area: &Rect, radius: f32, fill: Color, shadows: &[crate::theme::Shadow]| {
                    super::card::push_panel(&mut skewed, white, area, radius, fill, shadows, scale);
                },
                rect: &mut rect,
                text: &mut left,
                icon: &mut icon,
                layer: &layer,
            };
            self.score_overlay.push(&mut painter, layout, theme, now_ns);
        }
        Splits {
            logo: logo_split,
            panel: split,
            popup: popup_split,
        }
    }

    /// Lays the query out unless it already shows it.
    fn refresh_search(&mut self, query: &SearchQuery, now_ns: u64) {
        if self.search_for == Some(*query) {
            return;
        }
        self.search_for = Some(*query);
        self.search_type.observe(query.as_str(), now_ns);
        let face = self
            .theme
            .regular_face(self.theme.song_mock.search_font * self.layout.scale);
        self.search_edit
            .sync(&mut self.type_setter, face, query.as_str());
        let scale = self.layout.scale;
        let pad = self.theme.song_text_pad * scale;
        self.search.text.clear();
        self.search.text.push_str(query.as_str());
        fit_tail(
            &mut self.type_setter,
            &mut self.search,
            self.theme.song_title_size * scale,
            (self.layout.search.width
                - 2.0 * pad
                - (search_lead(&self.theme, scale, pad) - pad)
                - self.filters.count.layout.width()
                - pad)
                .max(0.0),
            self.ellipsis[0],
        );
    }

    /// `room`, the footer's free part, without what the selected mods' signs took of it in
    /// the frame drawn last.
    /// Whether any of the mod select panel still shows at `now_ns`, as the last frame drew
    /// it: while it leaves, the key hints wait for it to be gone.
    pub fn mods_panel_shown(&self, now_ns: u64) -> bool {
        self.mods_slide.visibility(now_ns, 0.0, &self.theme) > 0.0
    }

    pub fn after_signs(&self, room: Rect) -> Rect {
        let end = self.signs_end.get();
        let taken = if end > 0.0 {
            (end + room.height / 2.0 - room.x).max(0.0)
        } else {
            0.0
        };
        Rect {
            x: room.x + taken,
            width: (room.width - taken).max(0.0),
            ..room
        }
    }

    /// Writes "HD DT1.05x  1.12x" for the active tiles, their details and the multiplier of
    /// the selection (the footer's Mods button) unless it already shows them.
    fn refresh_selected(&mut self, mods: &ModSelectSnapshot, now_ns: u64) {
        let key = (mods.active, mods.details, mods.total_multiplier.to_bits());
        if self.mods_selected_for == Some(key) {
            return;
        }
        // The Mods button flashes when the selection changes, not when it first shows.
        if self.mods_selected_for.is_some() {
            self.footer_anim.flash_mods(now_ns, &self.theme);
        }
        self.mods_selected_for = Some(key);
        // The count on the Mods button's badge.
        let count: u32 = mods.active.iter().map(|flags| flags.count_ones()).sum();
        if self.mods_count_for != Some(count) {
            self.mods_count_for = Some(count);
            self.mods_count.text.clear();
            if count > 0 {
                let _ = write!(self.mods_count.text, "{count}");
            }
            self.type_setter.lay_out_face(
                &mut self.mods_count,
                self.theme
                    .semibold_face(self.theme.note_size * self.layout.scale),
            );
        }
        // The pills' settings: a DT at 1.2 reads "DT 1.20x", not a bare DT.
        self.pill_detail_count = 0;
        for (column, acronyms) in self.mod_columns.iter().enumerate() {
            for index in 0..acronyms.len() {
                let detail = mods.details[column][index];
                if mods.active[column] >> index & 1 == 0
                    || detail == TileDetail::None
                    || self.pill_detail_count == PILL_DETAILS
                {
                    continue;
                }
                let line = &mut self.pill_details[self.pill_detail_count];
                line.text.clear();
                push_detail(&mut line.text, detail);
                // `push_detail` leads with the space that follows an acronym.
                if line.text.starts_with(' ') {
                    line.text.remove(0);
                }
                self.type_setter.lay_out_face(
                    line,
                    self.theme
                        .semibold_face(self.theme.song_mock.key_font * self.layout.scale),
                );
                self.pill_detail_of[self.pill_detail_count] = (column, index);
                self.pill_detail_count += 1;
            }
        }
        let line = &mut self.mods_selected;
        line.text.clear();
        for (column, acronyms) in self.mod_columns.iter().enumerate() {
            for (index, acronym) in acronyms.iter().enumerate() {
                if mods.active[column] >> index & 1 != 0 {
                    if !line.text.is_empty() {
                        line.text.push(' ');
                    }
                    line.text.push_str(acronym);
                    push_detail(&mut line.text, mods.details[column][index]);
                }
            }
        }
        if !line.text.is_empty() {
            line.text.push_str("  ");
            push_multiplier(&mut line.text, mods.total_multiplier);
        }
        let size = self.theme.song_detail_size * self.layout.scale;
        let room = self.layout.footer.buttons(Default::default()).mods.width
            - 2.0 * self.theme.widget_pad * self.layout.scale
            - self.layout.footer.bar.height * 0.3;
        fit_tail(
            &mut self.type_setter,
            line,
            size,
            room.max(0.0),
            self.ellipsis[1],
        );
    }

    /// Lays the pinned presets' labels out for the footer's buttons unless they show them.
    fn refresh_presets(&mut self, presets: &[super::PresetEntry], footer: &FooterState) {
        let count = footer.presets.min(presets.len()).min(self.presets.len());
        let same = count == self.preset_count
            && self.presets[..count]
                .iter()
                .zip(presets)
                .all(|(line, label)| line.text == label.mods);
        if same {
            return;
        }
        self.preset_count = count;
        let size = self.theme.song_detail_size * self.layout.scale;
        let room = self.theme.footer_preset_width * self.layout.scale
            - 2.0 * self.theme.widget_pad * self.layout.scale;
        for (line, label) in self.presets.iter_mut().zip(presets).take(count) {
            line.text.clear();
            line.text.push_str(&label.mods);
            fit_tail(
                &mut self.type_setter,
                line,
                size,
                room.max(0.0),
                self.ellipsis[1],
            );
        }
    }
}

/// Stars of [`push_star_counter`], as lazer's `StarCounter` default.
const STAR_COUNT: usize = 10;

/// The mod select panel's slide, followed on the draw side by the frame's time as the
/// snapshot opens and closes the panel (ADR-0152). A turn half way goes on from where the
/// panel is.
#[derive(Clone, Copy, Debug, Default)]
struct PanelSlide {
    /// Whether a snapshot was followed yet: the first one shows the panel as it is, so a
    /// view made while it is open (another language or scale) does not slide it in again.
    seen: bool,
    open: bool,
    start_ns: u64,
    /// The visibility when the slide started.
    from: f32,
}

impl PanelSlide {
    /// Starts sliding the other way when `open` changes.
    fn follow(&mut self, open: bool, now_ns: u64, theme: &Theme) {
        if !self.seen {
            self.seen = true;
            *self = PanelSlide {
                seen: true,
                open,
                start_ns: now_ns,
                from: if open { 1.0 } else { 0.0 },
            };
            return;
        }
        if open != self.open {
            // Where the panel is now, so that a turn does not jump.
            self.from = self.visibility(now_ns, 0.0, theme);
            self.open = open;
            self.start_ns = now_ns;
        }
    }

    /// How far a part `delay_ms` behind the first is in: 0 hidden, 1 in place.
    fn visibility(&self, now_ns: u64, delay_ms: f32, theme: &Theme) -> f32 {
        let elapsed = now_ns.saturating_sub(self.start_ns) as f32 / 1.0e6 - delay_ms;
        let part = |duration: f32| {
            if duration <= 0.0 {
                1.0
            } else {
                (elapsed / duration).clamp(0.0, 1.0)
            }
        };
        // Slow, fast, slow, the rest of the way taking its share of the time; leaving is
        // quicker than coming. Without full animations both take the short time.
        let full = theme.animations == crate::theme::Animations::Full;
        let (open_ms, close_ms) = if full {
            (
                theme.mod_panel_in_ms,
                theme.mod_panel_in_ms * PANEL_CLOSE_PART,
            )
        } else {
            (theme.mod_panel_out_ms, theme.mod_panel_out_ms)
        };
        if self.open {
            let t = crate::anim::ease_swift(part(open_ms * (1.0 - self.from)));
            self.from + (1.0 - self.from) * t
        } else {
            self.from * (1.0 - crate::anim::ease_swift(part(close_ms * self.from)))
        }
    }
}

/// The time the mod panel takes to leave, as a part of the time it takes to come.
const PANEL_CLOSE_PART: f32 = 0.7;

/// The centre line of a difficulty card's performance and star pill, for a card at `y` and
/// a text `line_height` tall.
fn difficulty_line_y(y: f32, mock: &SongMock, scale: f32, line_height: f32) -> f32 {
    y + (mock.difficulty_pill_top + mock.pill_pad_y) * scale + line_height / 2.0
}

/// How far a difficulty card's name and star row sit lower than the mockup's, in its
/// pixels: the name comes closer to the stars and the pair stays centred in the 56 px card.
pub(super) const DIFFICULTY_NAME_DROP: f32 = 4.0 * (768.0 / 1080.0);
pub(super) const DIFFICULTY_STARS_DROP: f32 = 2.0 * (768.0 / 1080.0);

/// Rows past the view's ends that are laid out ahead (ADR-0172).
const PREFILL_ROWS: usize = 3;

/// Marks a set row's key in [`RowMotion`], apart from its difficulties'.
const SET_KEY_BIT: u64 = 1 << 63;
/// Rows [`RowMotion`] follows at once.
const MOTION_ROWS: usize = 4 * MAX_VISIBLE_ROWS;

/// Where the rows shown are drawn, by key, in the list's reference pixels: each eases to its
/// place (lazer's `DampContinuously` of a panel's `DrawYPosition`, ADR-0172). Rows not drawn
/// for a frame are forgotten. Allocation-free.
#[derive(Clone, Debug)]
struct RowMotion {
    keys: [u64; MOTION_ROWS],
    tops: [f32; MOTION_ROWS],
    /// The frame each row was last drawn in; 0: free.
    seen: [u32; MOTION_ROWS],
    frame: u32,
    last_ns: u64,
}

impl Default for RowMotion {
    fn default() -> Self {
        RowMotion {
            keys: [0; MOTION_ROWS],
            tops: [0.0; MOTION_ROWS],
            seen: [0; MOTION_ROWS],
            frame: 0,
            last_ns: 0,
        }
    }
}

impl RowMotion {
    /// Starts a frame at `now_ns`; the part of the way left each row goes this frame, with
    /// `half_ms` the time it takes to halve it.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/Carousel/Carousel.cs (Update: DampContinuously)
    fn begin(&mut self, now_ns: u64, half_ms: f32) -> f32 {
        let elapsed_ms = now_ns.saturating_sub(self.last_ns) as f64 / 1e6;
        let first = self.last_ns == 0;
        self.last_ns = now_ns;
        self.frame = self.frame.wrapping_add(1).max(2);
        if first || half_ms <= 0.0 {
            return 1.0;
        }
        (1.0 - 0.5f64.powf(elapsed_ms / f64::from(half_ms))) as f32
    }

    /// Where row `key` is drawn this frame, going to `target`; a row not drawn last frame
    /// starts at `start` (or at its place).
    fn track(&mut self, key: u64, target: f32, start: Option<f32>, ease: f32) -> f32 {
        let last = self.frame.wrapping_sub(1);
        if let Some(i) = (0..MOTION_ROWS)
            .find(|&i| self.keys[i] == key && (self.seen[i] == last || self.seen[i] == self.frame))
        {
            if self.seen[i] != self.frame {
                self.tops[i] += (target - self.tops[i]) * ease;
                self.seen[i] = self.frame;
            }
            return self.tops[i];
        }
        let top = start.unwrap_or(target);
        // A slot no row of this frame or the last holds.
        if let Some(i) =
            (0..MOTION_ROWS).find(|&i| self.seen[i] != last && self.seen[i] != self.frame)
        {
            self.keys[i] = key;
            self.tops[i] = top;
            self.seen[i] = self.frame;
        }
        top
    }
}

/// The rating each row's colour shows, by key: it eases to a new rating over a set time (the
/// info panel's 750 ms OutQuint) instead of jumping when mods or new values change it. A row
/// seen for the first time shows its rating at once. Allocation-free.
#[derive(Clone, Debug)]
struct StarMotion {
    keys: [u64; MOTION_ROWS],
    from: [f32; MOTION_ROWS],
    to: [f32; MOTION_ROWS],
    since_ns: [u64; MOTION_ROWS],
    seen: [u32; MOTION_ROWS],
    frame: u32,
    now_ns: u64,
    duration_ns: u64,
}

impl Default for StarMotion {
    fn default() -> Self {
        StarMotion {
            keys: [0; MOTION_ROWS],
            from: [0.0; MOTION_ROWS],
            to: [0.0; MOTION_ROWS],
            since_ns: [0; MOTION_ROWS],
            seen: [0; MOTION_ROWS],
            frame: 0,
            now_ns: 0,
            duration_ns: 0,
        }
    }
}

impl StarMotion {
    /// Starts a frame at `now_ns`; ratings ease over `duration_ns`.
    fn begin(&mut self, now_ns: u64, duration_ns: u64) {
        self.frame = self.frame.wrapping_add(1).max(2);
        self.now_ns = now_ns;
        self.duration_ns = duration_ns;
    }

    fn value(&self, i: usize) -> f32 {
        let t = if self.duration_ns == 0 {
            1.0
        } else {
            (self.now_ns.saturating_sub(self.since_ns[i]) as f64 / self.duration_ns as f64)
                .clamp(0.0, 1.0) as f32
        };
        self.from[i] + (self.to[i] - self.from[i]) * ease_out_quint(t)
    }

    /// The rating row `key` shows this frame, going to `to`.
    fn track(&mut self, key: u64, to: f32) -> f32 {
        let last = self.frame.wrapping_sub(1);
        if let Some(i) = (0..MOTION_ROWS)
            .find(|&i| self.keys[i] == key && (self.seen[i] == last || self.seen[i] == self.frame))
        {
            if (self.to[i] - to).abs() > f32::EPSILON {
                self.from[i] = self.value(i);
                self.to[i] = to;
                self.since_ns[i] = self.now_ns;
            }
            self.seen[i] = self.frame;
            return self.value(i);
        }
        if let Some(i) =
            (0..MOTION_ROWS).find(|&i| self.seen[i] != last && self.seen[i] != self.frame)
        {
            self.keys[i] = key;
            self.from[i] = to;
            self.to[i] = to;
            self.since_ns[i] = self.now_ns;
            self.seen[i] = self.frame;
        }
        to
    }
}

/// The expanded set and when it changed, so its difficulties slide out from under its row
/// and the rows below follow, while the set that closed slides shut (ADR-0136).
#[derive(Clone, Copy, Debug, Default)]
struct Expansion {
    /// Key of the expanded set.
    key: Option<u64>,
    /// When it last changed; 0 before any change.
    start_ns: u64,
    /// Sets still closing, newest first: a quick change closes a half-open set from where
    /// it is, and the ones closing before go on (ADR-0167).
    closing: [Option<Closing>; CLOSING],
}

/// Sets closing at once at most; an older one is shut at once.
const CLOSING: usize = 4;

/// A set closing: its key, difficulty count, how far open it was when it began to close
/// (0 to 1) and when that was.
#[derive(Clone, Copy, Debug)]
struct Closing {
    key: u64,
    count: usize,
    from: f32,
    start_ns: u64,
}

/// One frame of an [`Expansion`]: where the opening and the closing sets are in the list.
#[derive(Clone, Copy, Debug)]
struct ExpansionFrame {
    /// How far the change is, 0 to 1, eased.
    t: f32,
    /// The opening set's index and difficulty count.
    open: Option<(usize, usize)>,
    /// The closing sets' indices, difficulty counts and how open they still are, 0 to 1.
    closed: [Option<(usize, usize, f32)>; CLOSING],
}

impl Expansion {
    /// Follows the selection: a new expanded set starts the animation from `now_ns`. The
    /// same set in a republished list (another index, same key) does not.
    fn track(
        &mut self,
        list: &SongList,
        selected: Option<(usize, usize)>,
        now_ns: u64,
        theme: &Theme,
    ) -> ExpansionFrame {
        let open = selected.and_then(|(set, _)| Some((set, list.sets.get(set)?)));
        let key = open.map(|(_, s)| s.key);
        let duration = (theme.song_expand_ms.max(0.0) * 1e6) as u64;
        let eased = |start: u64| {
            if start == 0 {
                1.0
            } else {
                ease_out_quint(progress(start, now_ns, duration))
            }
        };
        if key != self.key {
            let closed = self.key.and_then(|old| {
                let count = list.sets.iter().find(|s| s.key == old)?.difficulties.len();
                Some(Closing {
                    key: old,
                    count,
                    from: eased(self.start_ns),
                    start_ns: now_ns.max(1),
                })
            });
            self.closing.rotate_right(1);
            self.closing[0] = closed;
            // The first selection opens at once.
            self.start_ns = if self.key.is_some() { now_ns.max(1) } else { 0 };
            self.key = key;
        }
        // Shut ones are forgotten.
        for slot in &mut self.closing {
            if slot.is_some_and(|c| eased(c.start_ns) >= 1.0) {
                *slot = None;
            }
        }
        let t = eased(self.start_ns);
        if t >= 1.0 && self.closing.iter().all(Option::is_none) {
            // Settled: nothing moves, and the list is not searched.
            return ExpansionFrame {
                t: 1.0,
                open: None,
                closed: [None; CLOSING],
            };
        }
        // No further than the snapshot carries rows past the window, so nothing slides in
        // from where there is no row to draw.
        let cap = |count: usize| count.min(super::ROW_PAD);
        let closed = self.closing.map(|slot| {
            let c = slot?;
            let index = list.sets.iter().position(|s| s.key == c.key)?;
            Some((index, cap(c.count), c.from * (1.0 - eased(c.start_ns))))
        });
        ExpansionFrame {
            t,
            open: open
                .filter(|_| t < 1.0)
                .map(|(index, s)| (index, cap(s.difficulties.len()))),
            closed,
        }
    }
}

/// How far right the rows that are not selected start, sliding when the selection changes
/// (ADR-0149, lazer's `Panel.updateXOffset`): the set and the difficulty selected before and
/// when it changed, by key and by index into their set.
#[derive(Debug, Default)]
struct Shift {
    set: Option<u64>,
    difficulty: Option<(u64, usize)>,
    old_set: Option<u64>,
    old_difficulty: Option<(u64, usize)>,
    /// When the set and the difficulty last changed; 0 before any change (no slide).
    set_start_ns: u64,
    difficulty_start_ns: u64,
    /// How far the old set and difficulty had slid in when they were left, 0 to 1.
    old_set_from: f32,
    old_difficulty_from: f32,
}

/// One frame of a [`Shift`]: the selection by index and the slides' progress.
#[derive(Clone, Copy, Debug)]
struct ShiftFrame {
    set: Option<usize>,
    difficulty: Option<(usize, usize)>,
    old_set: Option<usize>,
    old_difficulty: Option<(usize, usize)>,
    set_t: f32,
    difficulty_t: f32,
    old_set_from: f32,
    old_difficulty_from: f32,
    set_shift: f32,
    difficulty_shift: f32,
}

impl Shift {
    fn track(
        &mut self,
        list: &SongList,
        selected: Option<(usize, usize)>,
        now_ns: u64,
        theme: &Theme,
    ) -> ShiftFrame {
        let set_key = selected.and_then(|(set, _)| Some(list.sets.get(set)?.key));
        let difficulty = selected.zip(set_key).map(|((_, d), key)| (key, d));
        let duration = (theme.song_shift_ms.max(0.0) * 1e6) as u64;
        let t = |start: u64| {
            if start == 0 {
                1.0
            } else {
                ease_out_quint(progress(start, now_ns, duration))
            }
        };
        // The first selection is there at once. One left before its slide ended slides
        // back from where it got to (ADR-0167).
        if set_key != self.set {
            self.old_set = self.set;
            self.old_set_from = t(self.set_start_ns);
            self.set_start_ns = if self.set.is_some() { now_ns.max(1) } else { 0 };
            self.set = set_key;
        }
        if difficulty != self.difficulty {
            self.old_difficulty = self.difficulty;
            self.old_difficulty_from = t(self.difficulty_start_ns);
            self.difficulty_start_ns = if self.difficulty.is_some() {
                now_ns.max(1)
            } else {
                0
            };
            self.difficulty = difficulty;
        }
        let (set_t, difficulty_t) = (t(self.set_start_ns), t(self.difficulty_start_ns));
        let index = |key: u64| list.sets.iter().position(|s| s.key == key);
        // Only while a slide runs is the list searched for the old keys.
        let old_set = self.old_set.filter(|_| set_t < 1.0).and_then(index);
        let old_difficulty = self
            .old_difficulty
            .filter(|_| difficulty_t < 1.0)
            .and_then(|(key, d)| Some((index(key)?, d)));
        ShiftFrame {
            set: selected.map(|(set, _)| set),
            difficulty: selected,
            old_set,
            old_difficulty,
            set_t,
            difficulty_t,
            old_set_from: self.old_set_from,
            old_difficulty_from: self.old_difficulty_from,
            set_shift: theme.song_set_shift,
            difficulty_shift: theme.song_difficulty_shift,
        }
    }
}

impl ShiftFrame {
    /// How far right `row` starts, in reference pixels.
    fn of(&self, row: Row) -> f32 {
        match row {
            Row::Set(set) => {
                let full = self.set_shift;
                if self.set == Some(set) {
                    full * (1.0 - self.set_t)
                } else if self.old_set == Some(set) {
                    full * (1.0 - self.old_set_from * (1.0 - self.set_t))
                } else {
                    full
                }
            }
            Row::Difficulty { set, difficulty } => {
                let full = self.difficulty_shift;
                if self.difficulty == Some((set, difficulty)) {
                    full * (1.0 - self.difficulty_t)
                } else if self.old_difficulty == Some((set, difficulty)) {
                    full * (1.0 - self.old_difficulty_from * (1.0 - self.difficulty_t))
                } else {
                    full
                }
            }
        }
    }
}

impl ExpansionFrame {
    /// Rows the list may move by: drawn past the window's ends meanwhile.
    fn reach(&self) -> usize {
        self.open.map_or(0, |o| o.1) + self.closed.iter().flatten().map(|c| c.1).sum::<usize>()
    }

    /// Rows `row` is moved down by (negative: up), and its opacity.
    fn offset(&self, row: Row) -> (f32, f32) {
        let set = match row {
            Row::Set(set) | Row::Difficulty { set, .. } => set,
        };
        let mut rows = 0.0;
        let mut alpha = 1.0;
        let left = 1.0 - self.t;
        if let Some((open, count)) = self.open {
            match row {
                // Out from under the set's row, the later ones from further.
                Row::Difficulty { set, difficulty } if set == open => {
                    rows -= left * (difficulty as f32 + 1.0);
                    alpha = self.t;
                }
                _ if set > open => rows -= left * count as f32,
                _ => {}
            }
        }
        for &(closed, count, still_open) in self.closed.iter().flatten() {
            if set > closed {
                rows += still_open * count as f32;
            }
        }
        (rows, alpha)
    }
}

/// How many of the footer's pills show a setting after their acronym.
const PILL_DETAILS: usize = 8;

/// Appends a tile's detail after its acronym: " 1.05x", " AR9.4", " AR10" (lazer's
/// `ToStandardFormattedString(1)` drops a zero decimal).
pub(crate) fn push_detail(text: &mut String, detail: TileDetail) {
    // Writing to a `String` cannot fail.
    let _ = match detail {
        TileDetail::None => Ok(()),
        TileDetail::Speed(hundredths) => write!(text, " {:.2}x", f64::from(hundredths) / 100.0),
        TileDetail::ApproachRate(tenths) if tenths % 10 == 0 => write!(text, " AR{}", tenths / 10),
        TileDetail::ApproachRate(tenths) => write!(text, " AR{:.1}", f64::from(tenths) / 10.0),
    };
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::song_select) fn thumb(width: u32, height: u32) -> AtlasRegion {
        use slam_render::{Extent, Origin};
        AtlasRegion {
            texture: slam_render::textures::TextureId(5),
            origin: Origin::new(0, 0),
            size: Extent::new(width, height),
            uv: UvRect::FULL,
        }
    }

    /// The width of `text` laid out in `face`.
    fn width_in(type_setter: &mut Typesetter, text: &str, face: Face) -> f32 {
        let mut line = Line::new(text);
        type_setter.lay_out_face(&mut line, face);
        line.layout.width()
    }

    #[test]
    fn a_long_title_is_cut_to_one_line() {
        use crate::song_select::{DifficultyRow, SearchSource, SetRow};
        let theme = Theme::default();
        let layout = SongSelectLayout::new(1280.0, 720.0, &theme);
        let mut type_setter =
            Typesetter::new(Arc::new(FontRegistry::with_builtin()), theme.font_weight);
        let long = "A song title that is long enough to wrap onto a second line and then some more \
                    words to run past it, and keep going so that even two lines cannot hold it";
        let list = SongList {
            sets: vec![SetRow {
                key: 1,
                artist: "Artist".to_owned(),
                title: long.to_owned(),
                creator: "mapper".to_owned(),
                artist_romanised: String::new(),
                title_romanised: String::new(),
                best_rank: [0; 2],
                difficulties: vec![DifficultyRow::new(SearchSource::default())],
            }],
        };
        let mut slot = RowSlot::new();
        assert!(SongSelectView::fill(
            &mut slot,
            &mut type_setter,
            &theme,
            &layout,
            "pp",
            1,
            &list,
            Row::Set(0),
            0.0,
            0.0,
        ));
        // The whole title is kept; one line is cut at the room.
        assert!(slot.primary.text.ends_with(long));
        assert_eq!(slot.primary.layout.lines().len(), 1);
        assert!(slot.primary.layout.width() <= slot.avail + 0.01);
    }

    #[test]
    fn ranks_are_matched_by_the_names_scores_give_them() {
        let letters = |rank: [u8; 2]| rank_index(rank).map(|i| RANKS[i].letters);
        assert_eq!(letters(*b"X\0"), Some("SS"));
        assert_eq!(letters(*b"XH"), Some("SS"));
        assert_eq!(letters(*b"S\0"), Some("S"));
        assert_eq!(letters(*b"SH"), Some("S"));
        assert_eq!(letters(*b"A\0"), Some("A"));
        assert_eq!(letters(*b"B\0"), Some("B"));
        assert_eq!(letters(*b"C\0"), Some("C"));
        assert_eq!(letters(*b"D\0"), Some("D"));
        // Not played: no badge.
        assert_eq!(letters([0; 2]), None);
        assert_eq!(letters(*b"?\0"), None);
    }

    #[test]
    fn a_set_card_has_a_line_each_for_the_title_the_artist_and_the_mapper() {
        use crate::song_select::{DifficultyRow, SearchSource, SetRow};
        let theme = Theme::default();
        let layout = SongSelectLayout::new(1280.0, 720.0, &theme);
        let mut type_setter =
            Typesetter::new(Arc::new(FontRegistry::with_builtin()), theme.font_weight);
        let list = SongList {
            sets: vec![SetRow {
                key: 1,
                artist: "Akina".to_owned(),
                title: "Cat Loving".to_owned(),
                creator: "Amia".to_owned(),
                artist_romanised: String::new(),
                title_romanised: String::new(),
                best_rank: *b"S\0",
                difficulties: vec![DifficultyRow::new(SearchSource::default())],
            }],
        };
        let mut slot = RowSlot::new();
        assert!(SongSelectView::fill(
            &mut slot,
            &mut type_setter,
            &theme,
            &layout,
            "pp",
            1,
            &list,
            Row::Set(0),
            0.0,
            40.0,
        ));
        assert_eq!(slot.primary.text, "Cat Loving");
        assert_eq!(slot.secondary.text, "Akina");
        assert_eq!(slot.mapper.text, "Amia");
        // The mapper is left the room that the words before it, the badge and the dots do
        // not take, and a long one is cut there.
        let reserved =
            40.0 + rank_badge_width(&theme, layout.scale) + dots_width(1, &theme, layout.scale);
        let mut long = list.clone();
        long.sets[0].creator = "a mapper with a very very very very long name ".repeat(8);
        let mut cut = RowSlot::new();
        assert!(SongSelectView::fill(
            &mut cut,
            &mut type_setter,
            &theme,
            &layout,
            "pp",
            1,
            &long,
            Row::Set(0),
            0.0,
            40.0,
        ));
        assert!(cut.mapper.layout.width() <= cut.avail - reserved + 0.01);
        // Without the badge the mapper has more room.
        long.sets[0].best_rank = [0; 2];
        let mut unplayed = RowSlot::new();
        assert!(SongSelectView::fill(
            &mut unplayed,
            &mut type_setter,
            &theme,
            &layout,
            "pp",
            1,
            &long,
            Row::Set(0),
            0.0,
            40.0,
        ));
        assert!(unplayed.mapper.layout.width() > cut.mapper.layout.width());
    }

    #[test]
    fn the_song_title_and_difficulty_name_emphasise_the_regular_mapper_note() {
        use crate::song_select::{DifficultyRow, SearchSource, SetRow};
        let theme = Theme::default();
        let layout = SongSelectLayout::new(1280.0, 720.0, &theme);
        let mut type_setter =
            Typesetter::new(Arc::new(FontRegistry::with_builtin()), theme.font_weight);
        let list = SongList {
            sets: vec![SetRow {
                key: 1,
                artist: "Artist".to_owned(),
                title: "Title of the song".to_owned(),
                creator: "mapper".to_owned(),
                artist_romanised: String::new(),
                title_romanised: String::new(),
                best_rank: [0; 2],
                difficulties: vec![DifficultyRow::new(SearchSource {
                    difficulty: "Insane difficulty",
                    ..SearchSource::default()
                })],
            }],
        };
        let mut fill = |row: Row| {
            let mut slot = RowSlot::new();
            assert!(SongSelectView::fill(
                &mut slot,
                &mut type_setter,
                &theme,
                &layout,
                "pp",
                1,
                &list,
                row,
                0.0,
                0.0,
            ));
            slot
        };
        let set = fill(Row::Set(0));
        let difficulty = fill(Row::Difficulty {
            set: 0,
            difficulty: 0,
        });
        let scale = layout.scale;
        // The set's title is bold: as wide as the heading face makes it, wider than regular.
        let title = set.primary.text.clone();
        let bold = width_in(
            &mut type_setter,
            &title,
            theme.heading_face(theme.song_mock.title_font * scale),
        );
        let regular = width_in(
            &mut type_setter,
            &title,
            theme.regular_face(theme.song_mock.title_font * scale),
        );
        assert!((set.primary.layout.width() - bold).abs() < 1e-3);
        assert!(bold > regular);
        // The artist is a caption and the mapper a SemiBold note; the difficulty's name is
        // emphasised.
        let semibold = |text: &str, face: Face, type_setter: &mut Typesetter| {
            width_in(
                type_setter,
                text,
                Face {
                    weight: theme.semibold_weight,
                    ..face
                },
            )
        };
        let artist = width_in(
            &mut type_setter,
            "Artist",
            theme.regular_face(theme.song_mock.artist_font * scale),
        );
        assert!((set.secondary.layout.width() - artist).abs() < 1e-3);
        let note = semibold(
            "mapper",
            theme.regular_face(theme.song_mock.meta_font * scale),
            &mut type_setter,
        );
        assert!((set.mapper.layout.width() - note).abs() < 1e-3);
        let name = semibold(
            "Insane difficulty",
            theme.regular_face(theme.song_mock.difficulty_font * scale),
            &mut type_setter,
        );
        assert!((difficulty.primary.layout.width() - name).abs() < 1e-3);
        assert!(
            name > width_in(
                &mut type_setter,
                "Insane difficulty",
                theme.regular_face(theme.song_mock.difficulty_font * scale)
            )
        );
    }

    #[test]
    fn a_full_plate_image_covers_the_plate_whatever_its_aspect() {
        let (w, h) = (500.0, 72.0);
        let box_aspect = w / h;
        for (iw, ih) in [(1000.0, 100.0), (100.0, 1000.0), (1920.0, 1080.0)] {
            let uv = plate_uv(UvRect::FULL, [iw, ih], w, h, (0.0, 1.0));
            let shown = ((uv.u1 - uv.u0) * iw) / ((uv.v1 - uv.v0) * ih);
            assert!((shown - box_aspect).abs() < 1e-3, "{iw}x{ih}: {shown}");
            assert!(uv.u0 >= -1e-6 && uv.u1 <= 1.0 + 1e-6, "{uv:?}");
            assert!(uv.v0 >= -1e-6 && uv.v1 <= 1.0 + 1e-6, "{uv:?}");
        }
        // A plate cut at the top shows the lower part of the same window, at the same scale.
        let whole = plate_uv(UvRect::FULL, [1920.0, 1080.0], w, h, (0.0, 1.0));
        let cut = plate_uv(UvRect::FULL, [1920.0, 1080.0], w, h, (0.5, 1.0));
        assert!((cut.v1 - whole.v1).abs() < 1e-6);
        assert!((cut.v0 - (whole.v0 + whole.v1) / 2.0).abs() < 1e-6);
    }

    fn sets(counts: &[usize]) -> SongList {
        use crate::song_select::{DifficultyRow, SearchSource, SetRow};
        SongList {
            sets: counts
                .iter()
                .enumerate()
                .map(|(i, &n)| SetRow {
                    key: 100 + i as u64,
                    artist: String::new(),
                    title: String::new(),
                    creator: String::new(),
                    artist_romanised: String::new(),
                    title_romanised: String::new(),
                    best_rank: [0; 2],
                    difficulties: (0..n)
                        .map(|_| DifficultyRow::new(SearchSource::default()))
                        .collect(),
                })
                .collect(),
        }
    }

    const MS: u64 = 1_000_000;

    #[test]
    fn rows_ease_to_new_places_and_new_ones_start_where_asked() {
        let mut m = RowMotion::default();
        let e = m.begin(1_000 * MS, 50.0);
        assert_eq!(e, 1.0, "the first frame is in place");
        assert_eq!(m.track(1, 100.0, None, e), 100.0);
        // The row's place moves 60 down: after one half time it is half way.
        let e = m.begin(1_050 * MS, 50.0);
        let y = m.track(1, 160.0, None, e);
        assert!((y - 130.0).abs() < 1e-3, "{y}");
        // A new row starts where it is told, then eases.
        assert_eq!(m.track(2, 200.0, Some(130.0), e), 130.0);
        let e = m.begin(1_100 * MS, 50.0);
        let y = m.track(2, 200.0, None, e);
        assert!((y - 165.0).abs() < 1e-3, "{y}");
        // A row not drawn for a frame is forgotten: back at its place at once.
        let e = m.begin(1_150 * MS, 50.0);
        let _ = m.begin(1_200 * MS, 50.0);
        assert_eq!(m.track(1, 300.0, None, e), 300.0);
    }

    /// A difficulty row rated `stars` and `pp`, and the text of a slot filled for it.
    fn rated(stars: f32, pp: f32) -> crate::song_select::DifficultyRow {
        let mut d = crate::song_select::DifficultyRow::new(crate::song_select::SearchSource {
            difficulty: "Insane",
            ..Default::default()
        });
        d.stars = Some(stars);
        d.pp = Some(pp);
        d
    }

    fn roll_rig() -> (Typesetter, Theme, SongSelectLayout, RowSlot) {
        let theme = Theme {
            song_difficulty_info: crate::song_select::DifficultyInfo::StarsAndPp,
            ..Theme::default()
        };
        let layout = SongSelectLayout::new(1280.0, 720.0, &theme);
        let type_setter = Typesetter::new(
            std::sync::Arc::new(slam_text::FontRegistry::with_builtin()),
            700,
        );
        (type_setter, theme, layout, RowSlot::new())
    }

    /// Fills `slot` with `d` as `fill` does for a difficulty row.
    fn fill_slot(slot: &mut RowSlot, d: &crate::song_select::DifficultyRow) {
        slot.secondary.text.clear();
        super::super::push_stars(&mut slot.secondary.text, d.stars.unwrap());
        slot.rolled_stars = (d.stars.unwrap() * 100.0).round() as i32;
        slot.pp.text.clear();
        super::super::push_pp(&mut slot.pp.text, d.pp.unwrap(), "pp");
        slot.rolled_pp = d.pp.unwrap().round() as i32;
    }

    #[test]
    fn a_difficulty_cards_performance_stands_on_the_baseline_of_its_star_pill() {
        let (mut ts, theme, layout, mut slot) = roll_rig();
        fill_slot(&mut slot, &rated(7.83, 667.0));
        let m = &theme.song_mock;
        ts.lay_out_face(
            &mut slot.secondary,
            theme.heading_face(m.pill_font * layout.scale),
        );
        ts.lay_out_face(&mut slot.pp, theme.semibold_face(m.pp_font * layout.scale));
        // One centre line and one baseline in it, so the digits stand on one line.
        let centre = |line: &Line| difficulty_line_y(100.0, m, layout.scale, line.layout.height());
        let baseline =
            |line: &Line| centre(line) - line.layout.height() / 2.0 + line.layout.glyphs()[0].y;
        assert!((baseline(&slot.pp) - baseline(&slot.secondary)).abs() < 0.01);
        assert!((centre(&slot.pp) - centre(&slot.secondary)).abs() < 0.01);
    }

    #[test]
    fn a_new_rating_rolls_the_rows_stars_and_pp_and_a_first_row_does_not() {
        let (mut ts, theme, layout, mut slot) = roll_rig();
        let (mut stars, mut pp) = (StarMotion::default(), StarMotion::default());
        let d = 750 * MS;
        let mut frame = |slot: &mut RowSlot, row: &crate::song_select::DifficultyRow, now: u64| {
            stars.begin(now, d);
            pp.begin(now, d);
            SongSelectView::roll(
                slot,
                &mut ts,
                (&mut stars, &mut pp),
                &theme,
                &layout,
                "pp",
                row,
            );
            (slot.secondary.text.clone(), slot.pp.text.clone())
        };
        // First appearance: the numbers are at once what they are.
        let low = rated(2.0, 100.0);
        fill_slot(&mut slot, &low);
        assert_eq!(
            frame(&mut slot, &low, 1_000 * MS),
            ("2.00".into(), "100pp".into())
        );
        assert_eq!(
            frame(&mut slot, &low, 1_016 * MS),
            ("2.00".into(), "100pp".into())
        );
        // A mod rates it higher; the republished row's text is the target at once, and the
        // roll takes it back to where it was.
        let high = rated(6.0, 500.0);
        fill_slot(&mut slot, &high);
        let (s, p) = frame(&mut slot, &high, 1_032 * MS);
        assert_eq!((s.as_str(), p.as_str()), ("2.00", "100pp"));
        let (s, p) = frame(&mut slot, &high, 1_032 * MS + 200 * MS);
        let (s, p): (f32, f32) = (
            s.parse().unwrap(),
            p.trim_end_matches("pp").parse().unwrap(),
        );
        assert!(s > 2.5 && s < 6.0 && p > 150.0 && p < 500.0, "{s} {p}");
        // The text is laid out again with it.
        assert!(slot.secondary.layout.width() > 0.0);
        let end = frame(&mut slot, &high, 1_032 * MS + 800 * MS);
        assert_eq!(end, ("6.00".into(), "500pp".into()));
    }

    #[test]
    fn a_new_rating_eases_the_rows_colour_and_a_new_row_shows_it_at_once() {
        let mut m = StarMotion::default();
        let d = 750 * MS;
        m.begin(1_000 * MS, d);
        // A row first seen shows its rating at once.
        assert_eq!(m.track(7, 3.0), 3.0);
        m.begin(1_016 * MS, d);
        assert_eq!(m.track(7, 3.0), 3.0);
        // A mod changes the rating: the shown value starts from the old one...
        m.begin(1_032 * MS, d);
        let first = m.track(7, 6.0);
        assert!((first - 3.0).abs() < 1e-3, "{first}");
        // ...is on its way part-way (OutQuint is past half at a third of the time)...
        m.begin(1_032 * MS + 250 * MS, d);
        let mid = m.track(7, 6.0);
        assert!(mid > 4.5 && mid < 6.0, "{mid}");
        // ...and rests on the new rating.
        m.begin(1_032 * MS + 800 * MS, d);
        assert_eq!(m.track(7, 6.0), 6.0);
        // A change mid-way starts from where the value is.
        m.begin(2_000 * MS, d);
        m.track(7, 2.0);
        m.begin(2_000 * MS + 100 * MS, d);
        let cut = m.track(7, 2.0);
        m.begin(2_000 * MS + 100 * MS + MS, d);
        let turned = m.track(7, 9.0);
        assert!((turned - cut).abs() < 0.2, "{turned} vs {cut}");
    }

    #[test]
    fn the_first_selection_opens_at_once() {
        let theme = Theme::default();
        let list = sets(&[3, 2]);
        let mut e = Expansion::default();
        let frame = e.track(&list, Some((0, 0)), 5 * MS, &theme);
        assert_eq!(frame.reach(), 0);
        assert_eq!(
            frame.offset(Row::Difficulty {
                set: 0,
                difficulty: 2
            }),
            (0.0, 1.0)
        );
    }

    #[test]
    fn a_new_set_slides_its_difficulties_out_and_the_old_one_shut() {
        let theme = Theme::default();
        let list = sets(&[3, 2, 4]);
        let mut e = Expansion::default();
        e.track(&list, Some((0, 0)), 0, &theme);
        // Set 2 opens at 1 s; set 0 (3 difficulties) closes.
        let start = e.track(&list, Some((2, 0)), 1_000 * MS, &theme);
        assert_eq!(start.t, 0.0);
        assert_eq!(start.reach(), 4 + 3);
        // Its difficulties start under its row (which is where it was: below the closing
        // set's rows), unseen.
        let (rows, alpha) = start.offset(Row::Difficulty {
            set: 2,
            difficulty: 1,
        });
        let (set_rows, _) = start.offset(Row::Set(2));
        assert_eq!(set_rows, 3.0);
        assert_eq!((rows - set_rows, alpha), (-2.0, 0.0));
        // Rows between the two sets stay where they were: below the closing set's rows.
        assert_eq!(start.offset(Row::Set(1)), (3.0, 1.0));
        assert_eq!(start.offset(Row::Set(0)), (0.0, 1.0));
        // Halfway they are on their way; after the duration everything is in place.
        let mid = e.track(&list, Some((2, 1)), 1_000 * MS + 60 * MS, &theme);
        let (rows, alpha) = mid.offset(Row::Difficulty {
            set: 2,
            difficulty: 1,
        });
        let (set_rows, _) = mid.offset(Row::Set(2));
        let under = rows - set_rows;
        assert!(under > -2.0 && under < 0.0 && alpha > 0.0 && alpha < 1.0);
        let done = e.track(&list, Some((2, 1)), 2_000 * MS, &theme);
        assert_eq!(done.reach(), 0);
        assert_eq!(done.offset(Row::Set(1)), (0.0, 1.0));
    }

    #[test]
    fn a_quick_change_closes_a_half_open_set_from_where_it_is() {
        let theme = Theme::default();
        let list = sets(&[3, 2, 4]);
        let mut e = Expansion::default();
        e.track(&list, Some((0, 0)), 0, &theme);
        // Set 1 opens at 1 s, and is left for set 2 a little later, half open.
        e.track(&list, Some((1, 0)), 1_000 * MS, &theme);
        let half = e.track(&list, Some((1, 0)), 1_000 * MS + 20 * MS, &theme);
        let open_part = half.t;
        assert!(open_part > 0.0 && open_part < 1.0);
        // Set 2 stays where it is drawn: its row moves up by set 1's two difficulties in
        // the list, and the offset makes up for them and for set 0 still closing.
        let before = half.offset(Row::Set(2)).0;
        let after = e
            .track(&list, Some((2, 0)), 1_000 * MS + 20 * MS, &theme)
            .offset(Row::Set(2))
            .0;
        assert!((before - (after - 2.0)).abs() < 1e-4, "{before} -> {after}");
    }

    #[test]
    fn a_selection_left_mid_slide_slides_back_from_there() {
        let theme = Theme::default();
        let list = sets(&[3, 2, 4]);
        let mut shift = Shift::default();
        shift.track(&list, Some((0, 0)), 0, &theme);
        shift.track(&list, Some((1, 0)), 1_000 * MS, &theme);
        let mid = shift.track(&list, Some((1, 0)), 1_000 * MS + 20 * MS, &theme);
        let before = mid.of(Row::Set(1));
        let after = shift
            .track(&list, Some((2, 0)), 1_000 * MS + 20 * MS, &theme)
            .of(Row::Set(1));
        assert!((before - after).abs() < 1e-4, "{before} -> {after}");
    }

    #[test]
    fn the_mod_panel_shows_while_it_leaves_and_then_is_gone() {
        let theme = Theme::default();
        let mut slide = PanelSlide::default();
        slide.follow(true, 0, &theme);
        assert!(slide.visibility(0, 0.0, &theme) > 0.0);
        slide.follow(false, 1_000 * MS, &theme);
        // Closed a moment ago: still on its way out, over the footer's key hints.
        assert!(slide.visibility(1_000 * MS + 10 * MS, 0.0, &theme) > 0.0);
        assert_eq!(slide.visibility(1_000 * MS + 5_000 * MS, 0.0, &theme), 0.0);
    }

    #[test]
    fn a_republished_list_with_the_same_set_does_not_animate() {
        let theme = Theme::default();
        let mut e = Expansion::default();
        e.track(&sets(&[3, 2]), Some((1, 0)), 0, &theme);
        // The set moved to index 0 (its key is 101), as a resort would do.
        let mut moved = sets(&[2, 3]);
        moved.sets.swap(0, 1);
        moved.sets[0].key = 101;
        moved.sets[1].key = 100;
        let frame = e.track(&moved, Some((0, 0)), 500 * MS, &theme);
        assert_eq!(frame.reach(), 0);
    }

    #[test]
    fn details_follow_the_acronym() {
        let mut text = String::from("DT");
        push_detail(&mut text, TileDetail::Speed(105));
        push_detail(&mut text, TileDetail::None);
        push_detail(&mut text, TileDetail::ApproachRate(-5));
        push_detail(&mut text, TileDetail::ApproachRate(94));
        push_detail(&mut text, TileDetail::ApproachRate(100));
        push_detail(&mut text, TileDetail::ApproachRate(-100));
        assert_eq!(text, "DT 1.05x AR-0.5 AR9.4 AR10 AR-10");
    }

    #[test]
    fn long_texts_are_cut_to_the_available_width() {
        let registry = Arc::new(FontRegistry::with_builtin());
        let mut type_setter = Typesetter::new(registry, 700);
        let mut probe = Line::new(&ELLIPSIS.to_string());
        type_setter.lay_out(&mut probe, 20.0);
        let ellipsis = probe.layout.width();
        let avail = 300.0;
        let mut line = Line::new(&"W".repeat(5000));
        fit(&mut type_setter, &mut line, 20.0, avail, ellipsis);
        assert!(line.text.ends_with(ELLIPSIS));
        assert!(line.layout.width() <= avail, "{}", line.layout.width());
        assert!(line.layout.width() > avail / 2.0);
        assert!(line.layout.glyphs().len() < 60);
        // Text that fits stays as it is.
        let mut short = Line::new("short");
        fit(&mut type_setter, &mut short, 20.0, avail, ellipsis);
        assert_eq!(short.text, "short");
        // Multi-byte text is cut at a character boundary.
        let mut wide = Line::new(&"\u{44b}".repeat(2000));
        fit(&mut type_setter, &mut wide, 20.0, avail, ellipsis);
        assert!(wide.text.ends_with(ELLIPSIS));
        assert!(wide.layout.width() <= avail);
    }

    #[test]
    fn long_queries_keep_their_end() {
        let registry = Arc::new(FontRegistry::with_builtin());
        let mut type_setter = Typesetter::new(registry, 700);
        let mut probe = Line::new(&ELLIPSIS.to_string());
        type_setter.lay_out(&mut probe, 20.0);
        let ellipsis = probe.layout.width();
        let avail = 300.0;
        let text = format!("{}end", "\u{44b}".repeat(60));
        let mut line = Line::new(&text);
        fit_tail(&mut type_setter, &mut line, 20.0, avail, ellipsis);
        assert!(line.text.starts_with(ELLIPSIS), "{}", line.text);
        assert!(line.text.ends_with("end"));
        assert!(line.layout.width() <= avail, "{}", line.layout.width());
        assert!(line.layout.width() > avail / 2.0);
        let mut short = Line::new("short");
        fit_tail(&mut type_setter, &mut short, 20.0, avail, ellipsis);
        assert_eq!(short.text, "short");
    }

    #[test]
    fn columns_rise_one_after_another() {
        let theme = Theme::default();
        assert_eq!(theme.mod_column_stagger_ms, 30.0);
        assert_eq!(theme.mod_panel_in_ms, 400.0);
        assert!(theme.mod_panel_out_ms <= 250.0);
    }

    #[test]
    fn the_mod_panel_slides_in_and_out_and_turns_where_it_is() {
        let theme = Theme::default();
        let ms = 1_000_000u64;
        let mut slide = PanelSlide::default();
        slide.follow(false, 0, &theme);
        assert_eq!(slide.visibility(0, 0.0, &theme), 0.0);
        slide.follow(true, 1000 * ms, &theme);
        let at = |slide: &PanelSlide, t: u64, delay: f32| slide.visibility(t * ms, delay, &theme);
        assert_eq!(at(&slide, 1000, 0.0), 0.0);
        // Slow at first, fast in the middle, slow at the end; a later column lags behind.
        let early = at(&slide, 1100, 0.0);
        let middle = at(&slide, 1200, 0.0);
        assert!(early > 0.1 && early < 0.3, "{early}");
        assert!(middle - early > early, "{early} {middle}");
        assert!(at(&slide, 1360, 0.0) > 0.98);
        assert!(at(&slide, 1100, 30.0) < early);
        assert_eq!(at(&slide, 1000 + theme.mod_panel_in_ms as u64, 0.0), 1.0);
        assert_eq!(
            at(&slide, 1000 + theme.mod_panel_in_ms as u64 + 30, 30.0),
            1.0
        );
        // Closing half way through opening goes on from where the panel is.
        let mut turn = slide;
        let now = at(&turn, 1050, 0.0);
        let close = (theme.mod_panel_in_ms * PANEL_CLOSE_PART) as u64;
        turn.follow(false, 1050 * ms, &theme);
        assert!((at(&turn, 1050, 0.0) - now).abs() < 1e-6);
        assert!(at(&turn, 1100, 0.0) < now);
        assert_eq!(at(&turn, 1050 + close, 0.0), 0.0);
        // With reduced animations both ways take the short time.
        let reduced = theme.with_animations(crate::theme::Animations::Reduced, 1.0);
        let mut short = PanelSlide::default();
        short.follow(false, 0, &reduced);
        short.follow(true, 1000 * ms, &reduced);
        let done = 1000 * ms + reduced.mod_panel_out_ms as u64 * ms;
        assert_eq!(short.visibility(done, 0.0, &reduced), 1.0);
        // Following the same state again changes nothing.
        let before = at(&slide, 1200, 0.0);
        slide.follow(true, 1200 * ms, &theme);
        assert_eq!(at(&slide, 1200, 0.0), before);
    }
}
