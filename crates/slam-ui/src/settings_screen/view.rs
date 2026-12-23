//! Draw side of the settings screen. Texts are laid out again only when the window size
//! changes; once warm, `push` does not allocate.

use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Gradient, Shape, ShapeBatch};
use slam_render::sprite::{Affine, SpriteBatch};
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::skin_actions::SkinActionsView;
use super::tablet::{
    AREA_CELLS, CHIP_CELLS, DEVICE_CELLS, FILTER_CELLS, HERO_CELLS, MINI_CELLS, STEPS_CELLS,
    UNSAVED_CELLS,
};
use super::tablet_view::{Paint, TabletKind, TabletView};
use super::{
    AreaPreview, BUTTON_CELLS, Conflict, EDGE_FIRST, EDGE_LAST, FIELD_CELLS, FIELD_HINT_CELLS,
    Grow, KeyValue, LINE_CELLS, MAX_ROWS, MAX_SECTIONS, MouseKey, NAV_CELLS, NOTE_CELLS,
    PREVIEW_LINES, RowKind, RowSpec, RowWidget, SECTION_HEAD_CELLS, STRIP_CELLS, SettingsLayout,
    SettingsScreen, SettingsSnapshot, TILE_CELLS, TOGGLE_CELLS, TOGGLE_HINT_CELLS,
    TOGGLE_SHORT_HINT_CELLS, UNBIND_CELLS, icons,
};
use super::{DIALOG_CARD_GAP, DIALOG_CARD_PAD, DIALOG_GAP, SKIN_ACTIONS_CELLS, rename_cells};
use crate::anim::{
    Towards, ease_in_out_cubic, ease_out_back, ease_out_cubic, ease_swift, linear, progress,
};

/// Quintic ease-out: fast at first, long and soft at the end (the reset pill's slide).
fn ease_out_quint(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(5)
}
use crate::menu::Rect;
use crate::menu::view::{Face, Frame, Line, Typesetter};
use crate::screen::Pose;
use crate::scrollbar::{Scrollbar, ScrollbarLook};
use crate::song_select::SearchQuery;
use crate::theme::typography::pins;
use crate::theme::{
    Animations, SETTINGS_CARD_RADIUS, SETTINGS_CONTROL_RADIUS, SETTINGS_ICON_RADIUS,
    SETTINGS_PLATE_RADIUS, SETTINGS_SCALE, SETTINGS_TILE_RADIUS, Theme, faded,
};
use crate::widgets::edit_line::EditLineView;
use crate::widgets::{
    BadgeKind, BadgeView, Button, ButtonIcon, ButtonInput, ButtonKind, ButtonLayout, ButtonView,
    DropdownView, LinkTile, LinkTileView, Look, PickerLabels, SegmentedView, SliderLayout,
    SliderView, TextFieldLayout, TextFieldView, ToggleLayout, ToggleView, TooltipLayout,
    TooltipView, draw, push_changed_dot, push_left,
};

/// The texts of one row, already localised.
#[derive(Clone, Debug, Default)]
pub struct RowLabels {
    pub label: String,
    /// The unit shown after a slider's value, with its leading space if any.
    pub unit: String,
    /// The texts of a dropdown's options.
    pub options: Vec<String>,
    /// The text on a button row's button.
    pub button: String,
    /// The button row shows the screen's value text ([`SettingsScreen::set_value_text`])
    /// instead of `button`, which then is the placeholder for an empty value. At most one
    /// row of a screen does.
    pub shows_value: bool,
    /// A slider shows its value without trailing zeros (`0.##`).
    pub trim_zeros: bool,
    /// A slider shows this instead of its value at zero; empty shows the number.
    pub zero_text: String,
    /// A rate slider's lines: the unlimited mark, the hint while typing, the range error and
    /// the note at the unlimited end.
    pub rate: crate::widgets::RateTexts,
    /// A note on the row, shown while [`SettingsScreen::set_hint`] says so: in the room of
    /// a slider (which is then not drawn), beside a toggle. Lines are split by `\n`, at
    /// most [`MAX_HINT_LINES`]; each must fit the widget column on one line.
    pub hint: String,
    /// The row's name can be replaced at runtime ([`SettingsScreen::set_dynamic_labels`]);
    /// the view reserves room for it up front.
    pub dynamic_label: bool,
    /// The icon of a button or tile row.
    pub icon: Option<ButtonIcon>,
    /// The icons of the buttons of a row of buttons ([`RowKind::MiniButtons`]), by button.
    pub icons: Vec<Option<ButtonIcon>>,
    /// A button row's content is centred (its external mark after the text) instead of at
    /// the left.
    pub centred: bool,
    /// A button that opens something outside the game: it ends in an arrow.
    pub external: bool,
    /// The short line under a tile's title.
    pub subtitle: String,
    /// A dropdown row whose list is a searchable popup ([`SettingsScreen::set_picker`]):
    /// the texts of the popup around the options.
    pub picker: Option<PickerLabels>,
}

/// Most words of a search marked in one text.
const MAX_MARKS: usize = 4;
/// Bytes reserved for the results counter's text.
const RESULTS_CAPACITY: usize = 64;
/// The largest number a strip icon's badge shows; more shows as "99+".
const MAX_COUNT: usize = 99;
/// How opaque the highlight behind a matched word is.
const MARK_OPACITY: f32 = 0.4;

/// Where the words of a search are in a row's texts: byte ranges, `(0, 0)` for none.
#[derive(Clone, Copy, Debug, Default)]
struct RowMarks {
    label: [(u16, u16); MAX_MARKS],
    hints: [[(u16, u16); MAX_MARKS]; MAX_HINT_LINES],
}

/// Draws a highlight behind each of the byte ranges `marks` of `line`, which is drawn left in
/// `rect`. A range the laid out text does not reach (it was cut) is left out. Does not
/// allocate.
/// The part of the byte range `mark` of `line`'s text that is shown: a line cut with an
/// ellipsis shows its text up to the end of its last line only.
pub(crate) fn visible_mark(line: &Line, (from, to): (u16, u16)) -> Option<(u16, u16)> {
    let shown = line
        .layout
        .lines()
        .last()
        .map_or(line.text.len(), |l| l.text.end)
        .min(usize::from(u16::MAX)) as u16;
    let to = to.min(shown);
    (from < to).then_some((from, to))
}

pub(crate) fn push_marks(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    line: &Line,
    rect: &Rect,
    marks: &[(u16, u16)],
    colour: Color,
    scale: f32,
) {
    let layout = &line.layout;
    let lines = layout.lines();
    if lines.is_empty() {
        return;
    }
    // Every line of a layout is as tall as the next; the text is centred in `rect`.
    let line_height = layout.height() / lines.len() as f32;
    let top = rect.y + (rect.height - layout.height()) / 2.0;
    let pad = 1.5 * scale;
    for &mark in marks {
        // What was cut away for an ellipsis is not lit, nor is the ellipsis.
        let Some((from, to)) = visible_mark(line, mark) else {
            continue;
        };
        let (from, to) = (usize::from(from), usize::from(to));
        // One band per line of the layout the mark reaches, from the first glyph of the range
        // on that line to the first glyph after it (or the line's end).
        for (n, l) in lines.iter().enumerate() {
            let (a, b) = (from.max(l.text.start), to.min(l.text.end));
            if a >= b {
                continue;
            }
            let glyphs = &layout.glyphs()[l.glyphs.clone()];
            let Some(start) = glyphs.iter().find(|g| g.cluster as usize >= a) else {
                continue;
            };
            let end = glyphs
                .iter()
                .find(|g| g.cluster as usize >= b)
                .map_or(l.width, |g| g.x);
            if end <= start.x {
                continue;
            }
            shapes.push_shape(&Shape {
                radius: (crate::theme::SETTINGS_PLATE_RADIUS * scale).min(line_height * 0.4),
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [rect.x + start.x - pad, top + n as f32 * line_height],
                    [end - start.x + 2.0 * pad, line_height],
                    colour,
                )
            });
        }
    }
}

/// The byte range of the first place `needle` (lowercase) is in `hay`, ignoring case.
/// Does not allocate.
pub(crate) fn find_ci(hay: &str, needle: &str) -> Option<(u16, u16)> {
    if needle.is_empty() {
        return None;
    }
    for (start, _) in hay.char_indices() {
        let mut rest = hay[start..].chars();
        let mut end = start;
        let mut matched = true;
        for want in needle.chars() {
            let Some(c) = rest.next() else {
                matched = false;
                break;
            };
            end += c.len_utf8();
            let mut lower = c.to_lowercase();
            if lower.next() != Some(want) || lower.next().is_some() {
                matched = false;
                break;
            }
        }
        if matched {
            return Some((
                start.min(usize::from(u16::MAX)) as u16,
                end.min(usize::from(u16::MAX)) as u16,
            ));
        }
    }
    None
}

/// Fills `out` with where each word of `terms` (as typed, or as read on the other layout) is
/// in `text`; a word that is not there is left out.
pub(crate) fn find_marks(out: &mut [(u16, u16); MAX_MARKS], text: &str, terms: &[(&str, &str)]) {
    *out = [(0, 0); MAX_MARKS];
    let mut n = 0;
    for &(term, alt) in terms {
        if n == MAX_MARKS {
            break;
        }
        if let Some(range) = find_ci(text, term).or_else(|| find_ci(text, alt)) {
            out[n] = range;
            n += 1;
        }
    }
}

/// Bytes reserved up front for a row's runtime name; longer ones are cut with an ellipsis.
pub const DYNAMIC_LABEL_CAPACITY: usize = 64;

/// Most lines of a hint; more are dropped.
pub const MAX_HINT_LINES: usize = 2;
/// How much a disabled row is faded.
const DISABLED_OPACITY: f32 = 0.5;

/// The texts of key bindings and of the question about a taken key. The application
/// formats them all when the screen opens, so that nothing is formatted later.
#[derive(Clone, Debug, Default)]
pub struct KeyLabels {
    /// An empty slot.
    pub empty: String,
    /// Shown by a key row that waits for a key.
    pub prompt: String,
    /// The name of each keyboard key, indexed by scancode. A scancode past the end shows
    /// as an empty slot.
    pub keys: Vec<String>,
    /// The name of each mouse button, in the order of [`MouseKey::ALL`].
    pub mouse: [String; 5],
    /// The prefixes of the modifiers of a hotkey: "Ctrl+", "Shift+", "Alt+".
    pub mods: [String; 3],
    /// "This input is already bound:".
    pub conflict_title: String,
    /// Captions of the current and prospective binding, respectively.
    pub conflict_current: String,
    pub conflict_new: String,
    /// The answer that keeps the old binding.
    pub conflict_keep: String,
    /// The answer that takes the new one.
    pub conflict_apply: String,
    /// The column headers of the key bindings page.
    pub primary: String,
    pub alternative: String,
    /// The button of a conflicting row that takes the key there ("Unbind there").
    pub unbind: String,
    /// The line under a listening row: the key names `esc` and `del` with what they do.
    pub esc: String,
    pub cancel: String,
    pub del: String,
    pub clear: String,
    /// The page's title ("Key bindings"), the path over it ("Settings › Input") and the
    /// search box's placeholder.
    pub page_title: String,
    pub page_path: String,
    pub page_placeholder: String,
    /// The same three texts of the tablet page.
    pub tablet_title: String,
    pub tablet_path: String,
    pub tablet_placeholder: String,
    /// The same three texts of the Design page.
    pub design_title: String,
    pub design_subtitle: String,
    pub design_placeholder: String,
    /// The same three texts of the sounds page.
    pub sounds_title: String,
    pub sounds_subtitle: String,
    pub sounds_search_placeholder: String,
}

/// The screen's localised texts, already formatted.
#[derive(Clone, Debug, Default)]
pub struct SettingsLabels {
    pub toolbar_icon_hint: String,
    pub toolbar_pin_names: Vec<(usize, String)>,
    /// The screen's title, and the line under it.
    pub title: String,
    pub subtitle: String,
    /// The group names, indexed by [`RowSpec::group`]; the view shows them in capitals.
    pub groups: Vec<String>,
    /// The character on a help mark ("?").
    pub help_mark: String,
    /// Shown in the empty search box (ADR-0095).
    pub search_placeholder: String,
    /// Shown instead of rows when nothing matches the search.
    pub no_results: String,
    /// Section names, in section order.
    pub sections: Vec<String>,
    /// One entry per row, in row order.
    pub rows: Vec<RowLabels>,
    /// The badge of a row that needs a restart.
    pub restart: String,
    /// The results counter of a search, by the number of results (index 0 to
    /// [`MAX_ROWS`]; a count past the end shows the last): "6 results", in the right plural.
    pub results: Vec<String>,
    /// The key hints under the search box while a query is typed: a key and what it does,
    /// three times over ("↑↓", "move", "Enter", "edit", "Esc", "clear").
    pub search_hints: Vec<String>,
    /// The key hints under a rename field: a key and what it does, twice over ("Enter",
    /// "save", "Esc", "cancel").
    pub rename_hints: Vec<String>,
    pub keys: KeyLabels,
}

/// The rows below `rows` in the order they stand in the list.
fn in_order(snapshot: &SettingsSnapshot, rows: usize) -> impl Iterator<Item = usize> + '_ {
    snapshot.order[..snapshot.len.min(MAX_ROWS)]
        .iter()
        .map(|row| usize::from(*row))
        .filter(move |row| *row < rows)
}

/// The tint under the open sound's header at `slot` and the `below` cells of its settings,
/// with the accent line beside the settings.
fn push_sound_plate(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    theme: &Theme,
    layout: &SettingsLayout,
    slot: usize,
    below: f32,
    opacity: f32,
) {
    let scale = layout.scale;
    let row = layout.row_cells(slot, FILTER_CELLS);
    let inset = layout.card_pad() / 2.0;
    let head = Rect {
        x: row.x + inset,
        width: (row.width - 2.0 * inset).max(0.0),
        ..row
    };
    let plate = Rect {
        height: head.height + below * layout.cell(),
        ..head
    };
    let mut fill = |rect: &Rect, alpha: f32, radius: f32| {
        draw(
            shapes,
            white,
            rect,
            faded(theme.accent, alpha * opacity),
            Look::Radius(radius),
            theme,
            scale,
        );
    };
    fill(&plate, 0.08, SETTINGS_TILE_RADIUS);
    fill(&head, 0.08, SETTINGS_TILE_RADIUS);
    let bar = Rect {
        x: plate.x,
        y: head.y + head.height,
        width: ROW_BAR * scale,
        height: (plate.height - head.height - layout.cell()).max(0.0),
    };
    fill(&bar, 1.0, ROW_BAR / 2.0);
}

/// The boxes of the parts of one row (see [`SettingsView::row_boxes`]).
#[derive(Clone, Copy, Debug)]
pub(crate) struct RowBoxes {
    /// The row's inside, without the card's padding at its sides.
    pub inner: Rect,
    /// The name's text, as wide as it is laid out.
    pub label: Rect,
    /// The restart badge, after the name.
    pub badge: Option<Rect>,
    /// The help mark, after the name (and the badge).
    pub help: Option<Rect>,
    pub hints: [Rect; MAX_HINT_LINES],
    /// Where the line of name, badge and help mark ends: the changed dot goes after it.
    pub tail: f32,
    /// The vertical centre of that line: the name's last one when it wraps.
    pub line_cy: f32,
}

/// The mark of the row under the focus or the pointer: when the focus moves, it slides and
/// resizes from where it was to the new row. Kept in the list's own space, so that scrolling
/// does not restart it.
#[derive(Clone, Copy, Debug, Default)]
struct Indicator {
    from: Rect,
    target: Rect,
    since_ns: u64,
    /// Whether a mark was drawn on the frame before; a mark that comes back does not slide
    /// from where it was long ago.
    live: bool,
}

impl Indicator {
    fn at(&self, now_ns: u64, duration_ns: u64) -> Rect {
        let t = ease_out_cubic(progress(self.since_ns, now_ns, duration_ns));
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Rect {
            x: mix(self.from.x, self.target.x),
            y: mix(self.from.y, self.target.y),
            width: mix(self.from.width, self.target.width),
            height: mix(self.from.height, self.target.height),
        }
    }

    /// The mark's rect at `now_ns` for the row now at `target` (list space).
    fn follow(&mut self, target: Rect, now_ns: u64, duration_ns: u64) -> Rect {
        if !self.live {
            *self = Indicator {
                from: target,
                target,
                since_ns: now_ns,
                live: true,
            };
        } else if self.target != target {
            self.from = self.at(now_ns, duration_ns);
            self.target = target;
            self.since_ns = now_ns;
        }
        self.at(now_ns, duration_ns)
    }
}

/// How much of white a hovered row is washed with: the mockups' `.row.hover`.
const ROW_HOVER_ALPHA: f32 = 0.035;
/// The accent's share in the wash of a row under the keys' focus.
const ROW_FOCUS_ALPHA: f32 = 0.12;
/// The magnifier's em in the search field, as a share of the field's height: its drawing
/// fills about three quarters of it, which makes the mockup's 18 reference pixels.
pub(super) const SEARCH_ICON: f32 = 0.62;
/// The part of the em the magnifier's drawing spans, and the gap after it (reference px).
pub(super) const SEARCH_ICON_INK: f32 = 0.725;
pub(super) const SEARCH_GAP: f32 = 10.0;
/// The room kept at the search box's right end, before the clear button, for the results
/// counter (reference pixels): text never runs under it.
pub(super) const SEARCH_COUNTER_ROOM: f32 = 86.0;
/// Lines a toggle's hint wraps to before it is cut.
const TOGGLE_HINT_LINES: u32 = 3;
/// Lines a slider's description wraps to below its track.
const SLIDER_HINT_LINES: u32 = 2;
/// How long without a frame makes the next one an opening panel's (the list rises again).
const WAVE_GAP_NS: u64 = 250_000_000;
/// Groups that rise one after another; the later ones rise with the last of them.
pub(crate) const WAVE_GROUPS: usize = 7;
/// How far a list slides while the page changes, as a share of its width.
const PAGE_SHIFT: f32 = 0.3;
/// Lines a name or a dropdown's value wraps to before it is cut with an ellipsis.
const MAX_WRAP_LINES: u32 = 2;
/// How much of a row must lie in the list for the band under the focused row to show.
const WHOLE_ROW: f32 = 0.999;
/// The size of a key's name on its plate against the labels'.
/// How long the caret of a field that waits for a key is on, and then off.
const CARET_BLINK_NS: u64 = 530_000_000;

/// How much smaller a key combination that does not fit its field is drawn.
const KEY_SHRINK: f32 = crate::theme::typography::MIN_FIT;
/// How far the darker edge under a key plate shows, in reference px.
const KEY_EDGE: f32 = 2.0;
/// Width of the accent bar at the left edge of a row under the keys' focus, in reference px.
const ROW_BAR: f32 = 3.0;

/// The band of the row under the pointer (a faint white wash) or under the keys' focus (the
/// accent's wash and a bar at its left edge) over `fill`, which is the row's whole width: flush
/// with the card's edges, flat (a card's rounded corners lie beyond the rows' cells). `keys`
/// is how much (0 to 1) of the focus look shows against the pointer's, `fade` how much of the
/// band shows at all; `cell` is the layout's cell, the bar keeps half of it off the row's top
/// and bottom.
#[allow(clippy::too_many_arguments)]
pub(super) fn push_row_state(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    theme: &Theme,
    fill: &Rect,
    keys: f32,
    fade: f32,
    cell: f32,
    opacity: f32,
    scale: f32,
) {
    let alpha = ROW_HOVER_ALPHA + (ROW_FOCUS_ALPHA - ROW_HOVER_ALPHA) * keys;
    let wash = Color {
        r: Color::WHITE.r + (theme.accent.r - Color::WHITE.r) * keys,
        g: Color::WHITE.g + (theme.accent.g - Color::WHITE.g) * keys,
        b: Color::WHITE.b + (theme.accent.b - Color::WHITE.b) * keys,
        a: alpha,
    };
    draw(
        shapes,
        white,
        fill,
        faded(wash, opacity * fade),
        Look::Plain,
        theme,
        scale,
    );
    if keys > 0.0 {
        let bar = Rect {
            x: fill.x,
            y: fill.y + cell / 2.0,
            width: ROW_BAR * scale,
            height: (fill.height - cell).max(0.0),
        };
        draw(
            shapes,
            white,
            &bar,
            faded(theme.accent, opacity * fade * keys),
            Look::Radius(ROW_BAR / 2.0),
            theme,
            scale,
        );
    }
}

/// The room between a toggle's name and the hint under it, in cells.
const HINT_GAP: f32 = 0.35;

/// The pinned row's give (ADR-0233): everything the row drew since `first` (its shapes and
/// its texts: the focus band, the label, the control) moves as one about the row's centre.
fn apply_pin_feedback(
    shapes: &mut ShapeBatch,
    text: &mut SpriteBatch,
    feedback: Option<((usize, usize), Affine)>,
) {
    if let Some((first, transform)) = feedback {
        shapes.transform_from(first.0, &transform, [1.0; 4]);
        text.transform_from(first.1, &transform, [1.0; 4]);
    }
}

/// How [`SettingsView::push`] splits what it wrote, for the layers the application draws
/// (ADR-0211): `[0, list)` is the panel itself, `[list, over)` the list's rows and cards, to be
/// drawn clipped to `clip`, `[over, end)` what lies over the list. Each is a point in
/// `(shapes, text)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelLayers {
    /// Where the clipped list starts.
    pub list: (u32, u32),
    /// Where the layer over the list starts.
    pub over: (u32, u32),
    /// The list's viewport, pixels: the content area, below the pinned head.
    pub clip: Rect,
}

/// What [`SettingsView::push_list`] leaves for the layer over the rows.
struct ListLayers {
    open_row: Option<usize>,
    help_tip: Option<(usize, Rect, f32)>,
}

/// How the band under the focused row is drawn in a frame.
#[derive(Clone, Copy)]
struct RowBand {
    /// The focused row has a band now.
    show: bool,
    keys: f32,
    fade: f32,
}

/// The lines of [`KeyLabels`], laid out.
struct KeyLines {
    empty: Line,
    prompt: Line,
    keys: Vec<Line>,
    mouse: Vec<Line>,
    mods: Vec<Line>,
    title: Line,
    current: Line,
    new: Line,
    keep: Line,
    apply: Line,
    primary: Line,
    alternative: Line,
    unbind: Line,
    esc: Line,
    cancel: Line,
    del: Line,
    clear: Line,
    /// Each page's title, subtitle and search placeholder, in page-index order.
    pages: [[Line; 3]; super::PAGE_COUNT],
    /// The back button's mark.
    back: Line,
}

impl KeyLines {
    fn new(labels: &KeyLabels) -> KeyLines {
        let dialog_line = |source: &str| {
            let mut line = Line::with_capacity(source.len(), source.len().max(1));
            line.text.push_str(source);
            line
        };
        KeyLines {
            empty: Line::new(&labels.empty),
            prompt: Line::new(&labels.prompt),
            keys: labels.keys.iter().map(|k| Line::new(k)).collect(),
            mouse: labels.mouse.iter().map(|k| Line::new(k)).collect(),
            mods: labels.mods.iter().map(|k| Line::new(k)).collect(),
            title: dialog_line(&labels.conflict_title),
            current: dialog_line(&labels.conflict_current),
            new: dialog_line(&labels.conflict_new),
            keep: dialog_line(&labels.conflict_keep),
            apply: dialog_line(&labels.conflict_apply),
            primary: Line::new(&labels.primary.to_uppercase()),
            alternative: Line::new(&labels.alternative.to_uppercase()),
            unbind: Line::new(&labels.unbind),
            esc: Line::new(&labels.esc),
            cancel: Line::new(&labels.cancel),
            del: Line::new(&labels.del),
            clear: Line::new(&labels.clear),
            pages: [
                [
                    &labels.page_title,
                    &labels.page_path,
                    &labels.page_placeholder,
                ]
                .map(|text| Line::new(text)),
                [
                    &labels.tablet_title,
                    &labels.tablet_path,
                    &labels.tablet_placeholder,
                ]
                .map(|text| Line::new(text)),
                [
                    &labels.design_title,
                    &labels.design_subtitle,
                    &labels.design_placeholder,
                ]
                .map(|text| Line::new(text)),
                [
                    &labels.sounds_title,
                    &labels.sounds_subtitle,
                    &labels.sounds_search_placeholder,
                ]
                .map(|text| Line::new(text)),
            ],
            back: Line::new("\u{2039}"),
        }
    }

    fn extras(&self) -> [&Line; 8] {
        [
            &self.primary,
            &self.alternative,
            &self.unbind,
            &self.esc,
            &self.cancel,
            &self.del,
            &self.clear,
            &self.back,
        ]
    }

    /// The width of `value`'s text: its modifiers and its key.
    fn width(&self, value: KeyValue) -> f32 {
        self.prefixes(value)
            .map(|line| line.layout.width())
            .sum::<f32>()
            + self.line(value).layout.width()
    }

    fn all(&self) -> impl Iterator<Item = &Line> {
        [
            &self.empty,
            &self.prompt,
            &self.title,
            &self.current,
            &self.new,
            &self.keep,
            &self.apply,
        ]
        .into_iter()
        .chain(&self.keys)
        .chain(&self.mouse)
        .chain(&self.mods)
        .chain(self.extras())
        .chain(self.pages.iter().flatten())
    }

    fn all_mut(&mut self) -> impl Iterator<Item = &mut Line> {
        [
            &mut self.empty,
            &mut self.prompt,
            &mut self.title,
            &mut self.current,
            &mut self.new,
            &mut self.keep,
            &mut self.apply,
        ]
        .into_iter()
        .chain(&mut self.keys)
        .chain(&mut self.mouse)
        .chain(&mut self.mods)
    }

    /// The label of `value`'s key; [`KeyLines::prefixes`] has its modifiers.
    fn line(&self, value: KeyValue) -> &Line {
        match value {
            KeyValue::Empty => &self.empty,
            KeyValue::Key(code) | KeyValue::Chord { key: code, .. } => {
                self.keys.get(usize::from(code)).unwrap_or(&self.empty)
            }
            KeyValue::Mouse(button) => self
                .mouse
                .get(MouseKey::index(button))
                .unwrap_or(&self.empty),
        }
    }
}

impl KeyLines {
    /// The modifier prefixes of `value`, in order.
    fn prefixes(&self, value: KeyValue) -> impl Iterator<Item = &Line> {
        let mods = match value {
            KeyValue::Chord { mods, .. } => mods,
            _ => 0,
        };
        [KeyValue::CTRL, KeyValue::SHIFT, KeyValue::ALT]
            .into_iter()
            .zip(&self.mods)
            .filter(move |(bit, _)| mods & bit != 0)
            .map(|(_, line)| line)
    }

    /// Draws `value`, its modifiers first, left in `rect`.
    #[allow(clippy::too_many_arguments)]
    fn push(
        &self,
        text: &mut SpriteBatch,
        value: KeyValue,
        rect: &Rect,
        pad: f32,
        colour: Color,
        glyphs: &mut GlyphCache,
        theme: &Theme,
    ) {
        let mut x = pad;
        for prefix in self.prefixes(value) {
            push_left(text, prefix, rect, x, colour, glyphs, theme);
            x += prefix.layout.width();
        }
        push_left(text, self.line(value), rect, x, colour, glyphs, theme);
    }
}

/// The button row that shows a runtime text, such as a folder path.
struct ValueButton {
    row: usize,
    /// The text of the button when the value is empty ("Not selected").
    fallback: String,
    /// The value shown, to tell when it changes; buffer reserved up front.
    seen: String,
}

/// Bytes reserved up front for the value text; longer ones are cut from the left first.
const VALUE_CAPACITY: usize = 512;
const ELLIPSIS: char = '\u{2026}';

/// The badge of a status row. A new status takes the old one's place: the old badge leaves
/// upwards, the new one comes from below, each fading.
struct StatusView {
    badges: Vec<BadgeView>,
    /// The status shown and the one before it, and since when.
    shown: Option<usize>,
    before: Option<usize>,
    since_ns: u64,
}

/// How far a badge moves as it comes or goes, in its heights.
const STATUS_SHIFT: f32 = 0.55;

impl StatusView {
    fn new(badges: Vec<BadgeView>) -> StatusView {
        StatusView {
            badges,
            shown: None,
            before: None,
            since_ns: 0,
        }
    }

    /// Draws the badge of status `shown` at the right end of `row`.
    #[allow(clippy::too_many_arguments)]
    fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        row: &Rect,
        shown: usize,
        theme: &Theme,
        scale: f32,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        if self.shown != Some(shown) {
            // The first one shown is there at once.
            self.before = self.shown;
            self.shown = Some(shown);
            self.since_ns = now_ns;
        }
        let t = if self.before.is_none() {
            1.0
        } else {
            ease_in_out_cubic(progress(
                self.since_ns,
                now_ns,
                Theme::ns(theme.status_change_ms),
            ))
        };
        if t >= 1.0 {
            self.before = None;
        }
        let shift = if theme.animations == Animations::Full {
            STATUS_SHIFT
        } else {
            0.0
        };
        for (at, alpha, dy) in [(self.before, 1.0 - t, -t), (self.shown, t, 1.0 - t)] {
            let Some(badge) = at.and_then(|at| self.badges.get_mut(at)) else {
                continue;
            };
            let [width, height] = badge.size(scale);
            badge.push(
                shapes,
                text,
                glyphs,
                row.x + row.width - width,
                row.y + (row.height - height) / 2.0 + dy * shift * height,
                scale,
                opacity * alpha,
                white,
            );
        }
    }
}

// The views are built once and live in a `Vec`; boxing them would only add a hop per frame.
#[allow(clippy::large_enum_variant)]
enum RowView {
    Key,
    Note,
    Preview,
    Strip,
    /// A row of the key bindings page.
    Bind,
    /// The button that opens the page: its title, and the part of its summary that is in
    /// the danger colour.
    Nav(NavLines),
    /// The badges of a status row, one per option.
    Status(StatusView),
    Toggle(ToggleView),
    Slider(SliderView),
    Dropdown(DropdownView),
    Segmented(SegmentedView),
    /// A big button with its text inside.
    Action(ButtonView),
    /// The skin's rename, export and delete buttons side by side.
    SkinActions(SkinActionsView),
    Tile(LinkTileView),
    /// A row of the tablet page.
    Tablet(TabletView),
}

/// The lines of a nav row beside its summary (the row's label line).
struct NavLines {
    /// The icon on the button's square instead of its section's.
    icon: Option<icons::Icon>,
    title: Line,
    /// The part of the summary after the line break: in the danger colour.
    danger: Line,
}

/// The cells a rate slider's row takes below its track (0 for the other rows).
fn rate_extra(snapshot: &SettingsSnapshot, row: usize) -> u16 {
    match &snapshot.widgets[row] {
        RowWidget::Slider(slider) => slider.rate_extra_cells(),
        _ => 0,
    }
}

/// Where a binding row's name goes, `room` wide: flush with its group's title, as every
/// row's name.
pub(super) fn bind_name(layout: &SettingsLayout, slot: usize, room: f32) -> Rect {
    let inner = layout.inner(slot, TOGGLE_CELLS);
    Rect {
        width: room,
        height: layout.row_cells(slot, TOGGLE_CELLS).height,
        ..inner
    }
}

/// The cells a row of `view` takes with its hint `hinted` (as [`super::row_cells`]).
fn view_cells(view: &RowView, hinted: bool, short: bool) -> u16 {
    match view {
        RowView::Note | RowView::Preview => NOTE_CELLS,
        RowView::Strip => STRIP_CELLS,
        RowView::Nav(_) => NAV_CELLS,
        RowView::Bind if hinted => TOGGLE_HINT_CELLS,
        RowView::Bind => TOGGLE_CELLS,
        RowView::Status(_) => NOTE_CELLS,
        RowView::Action(_) => BUTTON_CELLS,
        RowView::SkinActions(_) => SKIN_ACTIONS_CELLS,
        RowView::Tile(_) => TILE_CELLS,
        RowView::Tablet(t) => t.cells,
        RowView::Segmented(v) if v.is_bare() => super::SEGMENT_BARE_CELLS,
        RowView::Slider(_) if !hinted => super::SLIDER_CELLS,
        RowView::Slider(_) => super::SLIDER_HINT_CELLS,
        RowView::Toggle(_) if hinted && short => TOGGLE_SHORT_HINT_CELLS,
        RowView::Toggle(_) if hinted => TOGGLE_HINT_CELLS,
        RowView::Toggle(_) => TOGGLE_CELLS,
        _ if hinted => FIELD_HINT_CELLS,
        _ => FIELD_CELLS,
    }
}

/// Where the sprite strip ([`RowKind::Strip`]) is on screen, as of the last
/// [`SettingsView::push`]: the application draws its sprites over it.
///
/// The application draws the sprites in the list's clipped layer (ADR-0211), so a strip
/// scrolled partly under the header or off the bottom shows cut at `content`'s edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StripPlacement {
    /// The settings row that reserved the strip.
    pub row: usize,
    /// The strip's plate, pixels.
    pub rect: Rect,
    /// The list's visible area, pixels.
    pub content: Rect,
    /// The screen's opacity (its transition).
    pub opacity: f32,
    /// The pointer is over the visible part of the plate.
    pub hovered: bool,
}

/// The depth of the pinned head's shadow and the scroll at which it reaches full opacity,
/// both in list cells.
const SHADOW_DEPTH_CELLS: f32 = 2.5;
const SHADOW_SCROLL_CELLS: f32 = 3.0;

/// How much of its brightness the icon of a section without results keeps.
const EMPTY_TAB_ALPHA: f32 = 0.35;
/// How opaque the strip of section icons is, over the panel.
const STRIP_OPACITY: f32 = 0.6;
/// The share of the accent square a section header's icon fills.
const ICON_SHARE: f32 = 0.6;

/// How much (0 to 1) of the preview that starts at `slot` shows: the share of its height
/// inside the content area; above 0 when any of it does (the layer's clip cuts the rest).
pub(crate) fn preview_share(layout: &SettingsLayout, slot: usize) -> f32 {
    let first = layout.inner(slot, NOTE_CELLS);
    let last = layout.inner(
        slot + (PREVIEW_LINES - 1) * usize::from(NOTE_CELLS),
        NOTE_CELLS,
    );
    let height = last.y + last.height - first.y;
    if height <= 0.0 {
        return 0.0;
    }
    let content = layout.content();
    let top = first.y.max(content.y);
    let bottom = (last.y + last.height).min(content.y + content.height);
    ((bottom - top) / height).clamp(0.0, 1.0).sqrt()
}

/// Draws the tablet-area preview in `rect`: the surface fitted to it, the area turned about
/// its centre. Does not allocate; nothing is drawn for a surface without area.
fn push_preview(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    rect: &Rect,
    preview: &AreaPreview,
    theme: &Theme,
    scale: f32,
    opacity: f32,
) {
    let [sw, sh] = preview.surface;
    if !(sw > 0.0 && sh > 0.0 && rect.width > 0.0 && rect.height > 0.0 && opacity > 0.0) {
        return;
    }
    let pad = theme.widget_pad * scale;
    let room = [
        (rect.width - 2.0 * pad).max(0.0),
        (rect.height - 2.0 * pad).max(0.0),
    ];
    let fit = (room[0] / sw).min(room[1] / sh);
    if !(fit > 0.0 && fit.is_finite()) {
        return;
    }
    let size = [sw * fit, sh * fit];
    let origin = [
        rect.x + (rect.width - size[0]) / 2.0,
        rect.y + (rect.height - size[1]) / 2.0,
    ];
    let outline = (theme.widget_track_height * scale / 3.0).max(1.0);
    let radius = theme.widget_pad * scale;
    let plate =
        |position: [f32; 2], size: [f32; 2], colour: Color, outline: f32, radius: f32| Shape {
            radius: radius.min(size[0].min(size[1]) / 2.0),
            outline,
            ..Shape::new(white.texture, white.uv, position, size, colour)
        };
    shapes.push_shape(&plate(
        origin,
        size,
        faded(theme.button_fill, opacity),
        0.0,
        radius,
    ));
    shapes.push_shape(&plate(
        origin,
        size,
        faded(theme.row_hover_fill, opacity),
        outline,
        radius,
    ));
    let area = [preview.size[0] * fit, preview.size[1] * fit];
    let centre = [
        origin[0] + preview.centre[0] * fit,
        origin[1] + preview.centre[1] * fit,
    ];
    let corner = [centre[0] - area[0] / 2.0, centre[1] - area[1] / 2.0];
    let first = shapes.len();
    shapes.push_shape(&plate(
        corner,
        area,
        faded(theme.widget_accent_fill, opacity * AREA_FILL_OPACITY),
        0.0,
        0.0,
    ));
    shapes.push_shape(&plate(
        corner,
        area,
        faded(theme.accent, opacity),
        outline,
        0.0,
    ));
    let turn = Affine::about(centre, 1.0, preview.rotation_deg.to_radians(), [0.0; 2]);
    shapes.transform_from(first, &turn, [1.0; 4]);
    let dot = (2.0 * outline).max(3.0 * scale);
    shapes.push_shape(&plate(
        [centre[0] - dot / 2.0, centre[1] - dot / 2.0],
        [dot, dot],
        faded(theme.accent, opacity),
        0.0,
        dot / 2.0,
    ));
}

/// How opaque the area's fill is, against its outline.
const AREA_FILL_OPACITY: f32 = 0.35;

/// The draw side of [`SettingsScreen`].
pub struct SettingsView {
    theme: Theme,
    type_setter: Typesetter,
    frame: Frame,
    layout: SettingsLayout,
    title: Line,
    subtitle: Line,
    /// The group names in capitals, indexed by [`RowSpec::group`].
    group_lines: Vec<Line>,
    placeholder: Line,
    no_results: Line,
    /// The search as typed, laid out when it changes; its buffers are reserved up front.
    search: EditLineView,
    search_seen: SearchQuery,
    /// The results counter's text and the number it shows; the clear button's mark.
    counter: Line,
    counter_seen: u16,
    results_texts: Vec<String>,
    clear_mark: Line,
    /// The key hints under the search box: three keys and three texts.
    hint_keys: Vec<Line>,
    hint_texts: Vec<Line>,
    /// The rename field that takes a dropdown box's place, and its key hints.
    rename_field: TextFieldView,
    rename_keys: Vec<Line>,
    rename_texts: Vec<Line>,
    /// The error text the field's line was made from.
    rename_error: Option<Arc<str>>,
    /// The numbers on the strip's icons: 1 to 99, then "99+".
    count_lines: Vec<Line>,
    /// Per group: "Section › Group", the title of its card in a search's results.
    path_lines: Vec<Line>,
    /// Per row: where the search's words are in the name and the hint lines (byte ranges).
    marks: Vec<RowMarks>,
    marks_seen: SearchQuery,
    /// Where the sprite strip was drawn by the last [`Self::push`].
    strip: Option<StripPlacement>,
    toolbar_editor: crate::toolbar::EditorView,
    /// Per row of the key bindings page: the text of its conflict, laid out; and the texts
    /// of the snapshot they were made from.
    conflict_lines: Vec<Line>,
    /// Complete binding names in the confirmation card, independent of the narrow rows.
    dialog_targets: Vec<Line>,
    dialog_key: Line,
    dialog_key_seen: Option<(KeyValue, u32, u32)>,
    conflicts_seen: Arc<[Box<str>]>,
    /// Per row: the whole text of its hint lines.
    hint_full: Vec<Vec<String>>,
    /// The typing feedback of the search text (ADR-0167).
    search_type: crate::typing::TypeFeedback,
    /// The scrollbar's fades.
    bar_look: ScrollbarLook,
    /// Per tab: how lit its icon is, and how much of its accent bar shows (ADR-0173).
    tab_lit: [Towards; MAX_SECTIONS],
    tab_bar: [Towards; MAX_SECTIONS],
    /// Per section: how much of its result count shows (pop in, fade out), the count last
    /// shown (kept while it fades out) and when it last changed.
    badge_show: [Towards; MAX_SECTIONS],
    badge_count: [u16; MAX_SECTIONS],
    badge_bump_ns: [u64; MAX_SECTIONS],
    tabs_ready: bool,
    indicator: Indicator,
    /// How much of the focused or pointed row's band shows, and how much of it has the
    /// keys' look rather than the pointer's.
    band_fade: Towards,
    band_keys: Towards,
    /// Whether a frame has drawn the indicator yet.
    indicator_drawn: bool,
    /// When the panel was last drawn, and when its list last began to rise into place.
    last_push_ns: Option<u64>,
    wave_start_ns: u64,
    /// Per row: whether it was hidden the frame before, and when it last came into a
    /// search's results (`u64::MAX`: not lately), for the fade-in of new results.
    seen_hidden: [bool; MAX_ROWS],
    row_in_ns: [u64; MAX_ROWS],
    seen_searching: bool,
    /// The list rises into place as the panel opens (off for tests of the rest).
    wave_on: bool,
    /// Per row: how much of its "changed" dot shows.
    dots: Vec<Towards>,
    /// How much of the reset button shows, and the row it was last shown on.
    reset_fade: Towards,
    /// The help popup's fade, and the row it was last shown for (it fades out there).
    help_fade: Towards,
    help_last: Option<(usize, Rect, f32)>,
    reset_last: Option<usize>,
    /// Per row: the value it showed (`u64::MAX` before it is first drawn) and when a restart
    /// badge's flash began (`u64::MAX`: none).
    flash: Vec<(u64, u64)>,
    /// The strip's accent marker, in the strip's own space, sliding to the section's icon.
    tab_marker: Indicator,
    /// The snapshot of the frame before and the one a page transition fades out.
    prev: Box<SettingsSnapshot>,
    ghost: Option<Box<SettingsSnapshot>>,
    last_page: bool,
    /// The start of a page transition and its direction: 1 to the page, -1 back.
    page_move: Option<(u64, f32)>,
    tabs: Vec<Line>,
    /// The section names as headers of the list, larger than the tabs'.
    headers: Vec<Line>,
    labels: Vec<Line>,
    /// The rows' whole names: `labels` holds them as fitted to the label column.
    label_texts: Vec<String>,
    /// The restart badge, and its size at the scale laid out for.
    badge: BadgeView,
    badge_size: [f32; 2],
    /// Per row: the help mark and popup of a row with a hint that is not shown in place.
    help: Vec<Option<TooltipView>>,
    /// The rows' names cut to the label column of a single row (the toolbar's popup).
    popup_labels: Vec<Line>,
    pin_headings: Vec<Line>,
    pin_rows: Vec<(Line, Option<(f32, f32)>)>,
    pin_names: Vec<(usize, Line)>,
    pin_values: Vec<(Line, Option<(f32, f32)>)>,
    /// Per row: its section, its position in it and whether it needs a restart.
    meta: Vec<(usize, usize, bool)>,
    /// How many plates a page row's line holds, counted at its name's row: 2 for the first
    /// of a primary and alternative pair, 1 otherwise.
    plate_count: Vec<u8>,
    views: Vec<RowView>,
    /// Per row: the lines of its hint, empty without one.
    hints: Vec<Vec<Line>>,
    /// The width each row's name is cut to with an ellipsis (ADR-0210), pixels.
    label_room: Vec<f32>,
    value: Option<ValueButton>,
    keys: KeyLines,
    /// [`Self::keys`] at [`KEY_SHRINK`] of the size.
    keys_small: KeyLines,
    /// The rows whose names can change, with their static labels.
    dynamic: Vec<(usize, Box<str>)>,
    /// The generation of the dynamic labels laid out.
    dynamic_seen: u64,
    /// Per row: how far an accordion's or the unsaved bar's animation holds it off its
    /// place, pixels.
    shift: Vec<f32>,
}

impl std::fmt::Debug for SettingsView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsView")
            .field("placeholder", &self.placeholder.text)
            .finish_non_exhaustive()
    }
}

/// For each of `hints` (the hint texts of toggle rows, `\n` between lines) whether it is a
/// single line as the panel lays it out under `layout` (the panel's, made with the theme
/// from [`Theme::settings`]): a toggle's row is then shorter ([`SettingsScreen::set_short_hint`]).
/// Allocates: call it when the panel opens, not per frame.
pub fn short_hints(
    registry: Arc<FontRegistry>,
    layout: &SettingsLayout,
    hints: &[&str],
) -> Vec<bool> {
    let theme = layout.theme;
    let mut type_setter = Typesetter::new(registry, theme.font_weight);
    let room = (layout.inner(0, TOGGLE_HINT_CELLS).width
        - (theme.widget_toggle_width + theme.widget_pad) * layout.scale)
        .max(0.0);
    let note = theme.note_face(layout.scale);
    hints
        .iter()
        .map(|hint| {
            let mut count = 0;
            for text in hint.lines().take(MAX_HINT_LINES) {
                let mut line = Line::new(text);
                type_setter.lay_out_ellipsis(&mut line, note, room, TOGGLE_HINT_LINES);
                count += line.layout.lines().len();
            }
            count == 1
        })
        .collect()
}

/// What a row's widget holds, as one number: it differs after the row's value changed.
fn value_key(widget: &RowWidget) -> u64 {
    match widget {
        RowWidget::Toggle(toggle) => u64::from(toggle.value()),
        RowWidget::Slider(slider) => slider.value().to_bits(),
        RowWidget::Dropdown(dropdown) => dropdown.selected() as u64,
        RowWidget::Segmented(segmented) => segmented.selected() as u64,
        _ => 0,
    }
}

/// Whether a row's name wraps to a second line (ADR-0210): the rows with a name over or
/// beside a control. The others cut theirs.
fn wraps(view: &RowView) -> bool {
    matches!(
        view,
        RowView::Toggle(_)
            | RowView::Slider(_)
            | RowView::Dropdown(_)
            | RowView::Segmented(_)
            | RowView::Key
    )
}

/// The width in cells of a preset chip showing `text` in the panel as laid out under `layout`
/// (the panel's, made with the theme from [`Theme::settings`]), with room for the add
/// chip's icon when `with_icon`: what [`SettingsScreen::set_chip_width`] takes. Allocates:
/// call it when the chips' names change.
pub fn measure_chip(
    registry: Arc<FontRegistry>,
    layout: &SettingsLayout,
    text: &str,
    with_icon: bool,
) -> f32 {
    let theme = layout.theme;
    let mut type_setter = Typesetter::new(registry, theme.font_weight);
    let mut line = Line::new(text);
    let cell = layout.cell();
    // As the mockup's preset chip: 14 px text, 14 px at each side, 36 px high.
    let face = theme.value_face(layout.scale);
    type_setter.lay_out_face(&mut line, face);
    line.layout.width() / cell + if with_icon { 4.5 } else { 3.0 }
}

/// How many cells each of the `rows` grows by in the panel as laid out under `layout` (the
/// panel's, made with the theme from [`Theme::settings`]), because its name wraps to a second
/// line, its dropdown's longest option does, or its toggle's hint takes more than two lines
/// ([`SettingsScreen::set_grow`]). The application measures it as the panel opens, as
/// [`short_hints`]; the room of each text is as [`SettingsView`] cuts them to. Allocates:
/// call it when the panel opens, not per frame.
pub fn measure_rows(
    registry: Arc<FontRegistry>,
    layout: &SettingsLayout,
    rows: &[RowSpec],
    labels: &SettingsLabels,
) -> Vec<Grow> {
    let theme = layout.theme;
    let scale = layout.scale;
    let mut type_setter = Typesetter::new(Arc::clone(&registry), theme.font_weight);
    let (caption, note) = (theme.caption_face(scale), theme.note_face(scale));
    let pad = theme.widget_pad * scale;
    let gap = pad / 2.0;
    let inner = layout.inner(0, FIELD_CELLS).width;
    let toggle_room = (theme.widget_toggle_width + theme.widget_pad) * scale;
    let badge = BadgeView::new(
        Arc::clone(&registry),
        theme,
        BadgeKind::Restart,
        &labels.restart,
    )
    .size(scale)[0];
    let lines_of = |type_setter: &mut Typesetter, text: &str, face, room: f32, max: u32| {
        let mut line = Line::new(text);
        type_setter.lay_out_ellipsis(&mut line, face, room.max(0.0), max);
        line.layout.lines().len()
    };
    rows.iter()
        .zip(&labels.rows)
        .map(|(spec, row)| {
            if matches!(spec.kind, RowKind::SkinActions) {
                return SkinActionsView::measure(Arc::clone(&registry), layout, row);
            }
            if matches!(spec.kind, RowKind::Hold) {
                let text = if row.button.is_empty() {
                    &row.label
                } else {
                    &row.button
                };
                let button = ButtonView::new(Arc::clone(&registry), theme, text, row.icon);
                let mut button = if row.centred {
                    button.centred(row.external)
                } else {
                    button.left_aligned(row.external)
                }
                .with_wrap();
                let bounds = layout.button(0);
                button.fit(&ButtonLayout::new(bounds, scale));
                let extra = (button.label_height() + 2.0 * scale - bounds.height).max(0.0);
                return Grow {
                    value: (extra / layout.cell().max(f32::EPSILON)).ceil() as u8,
                    ..Grow::default()
                };
            }
            if matches!(spec.kind, RowKind::Note) {
                let mut line = Line::new(&row.label);
                type_setter.lay_out_wrapped(&mut line, caption, inner);
                let extra = (line.layout.height() - f32::from(NOTE_CELLS) * layout.cell()).max(0.0);
                return Grow {
                    label: (extra / layout.cell().max(f32::EPSILON)).ceil() as u8,
                    ..Grow::default()
                };
            }
            let toggle = matches!(spec.kind, RowKind::Toggle { .. });
            let field = matches!(
                spec.kind,
                RowKind::Toggle { .. }
                    | RowKind::Slider { .. }
                    | RowKind::Dropdown { .. }
                    | RowKind::Segmented { .. }
                    | RowKind::Key { .. }
            );
            if !field || row.dynamic_label {
                return Grow::default();
            }
            let mut room = if toggle { inner - toggle_room } else { inner };
            if spec.restart_required {
                room -= badge + gap;
            }
            if !toggle && !row.hint.is_empty() {
                room -= theme.tooltip_mark_size * scale + gap;
            }
            room -= theme.changed_dot_size * scale + gap;
            room -= layout.reset_reserve(toggle);
            let label = lines_of(&mut type_setter, &row.label, caption, room, MAX_WRAP_LINES);
            let mut grow = Grow {
                label: (label.saturating_sub(1) as u8) * LINE_CELLS,
                ..Grow::default()
            };
            if matches!(spec.kind, RowKind::Slider { .. }) {
                let lines = lines_of(&mut type_setter, &row.hint, note, inner, SLIDER_HINT_LINES);
                grow.hint = (lines.saturating_sub(1) as u8) * LINE_CELLS;
                if !row.zero_text.is_empty() && layout.cell() > 0.0 {
                    let mut value = Line::new(&row.zero_text);
                    type_setter.lay_out_face(&mut value, theme.value_face(scale));
                    let width = value.layout.width() + 2.0 * pad;
                    let extra = (width - theme.widget_value_width * scale).max(0.0);
                    grow.value_width = (extra / layout.cell()).ceil() as u8;
                }
            }
            if toggle {
                let room = inner - toggle_room;
                let total: usize = row
                    .hint
                    .lines()
                    .take(MAX_HINT_LINES)
                    .map(|text| lines_of(&mut type_setter, text, note, room, TOGGLE_HINT_LINES))
                    .sum();
                grow.hint = (total.saturating_sub(2) as u8) * LINE_CELLS;
            }
            grow
        })
        .collect()
}

/// Per row: the cells a dropdown's box grows by when each of its options is the one shown
/// ([`SettingsScreen::set_option_grows`]); an option that fits one line adds none, so
/// dropdowns with short values are all as tall as each other whatever their longest option.
/// Rows that are not dropdowns have an empty list. Allocates: call it as the panel opens.
pub fn measure_options(
    registry: Arc<FontRegistry>,
    layout: &SettingsLayout,
    rows: &[RowSpec],
    labels: &SettingsLabels,
) -> Vec<Arc<[u8]>> {
    let theme = layout.theme;
    let scale = layout.scale;
    let mut type_setter = Typesetter::new(registry, theme.font_weight);
    let caption = theme.caption_face(scale);
    let pad = theme.widget_pad * scale;
    let inner = layout.inner(0, FIELD_CELLS).width;
    let room = (inner - 2.0 * pad - theme.caption_size * scale * 1.3).max(0.0);
    rows.iter()
        .zip(&labels.rows)
        .map(|(spec, row)| {
            if !matches!(spec.kind, RowKind::Dropdown { .. }) {
                return Arc::from([]);
            }
            row.options
                .iter()
                .map(|option| {
                    let mut line = Line::new(option);
                    type_setter.lay_out_ellipsis(&mut line, caption, room, MAX_WRAP_LINES);
                    (line.layout.lines().len().max(1) as u8 - 1) * LINE_CELLS
                })
                .collect()
        })
        .collect()
}

/// The text a row's name line starts with: a nav row's is its summary.
fn row_text<'a>(rows: &[RowSpec], labels: &'a SettingsLabels, i: usize) -> &'a str {
    let Some(row) = labels.rows.get(i) else {
        return "";
    };
    if rows.get(i).is_some_and(|r| is_nav(r.kind)) {
        &row.subtitle
    } else {
        &row.label
    }
}

/// Whether row `i`'s name line takes runtime texts: the rows that ask for it, and the nav
/// row's summary.
fn is_dynamic(rows: &[RowSpec], labels: &SettingsLabels, i: usize) -> bool {
    labels.rows.get(i).is_some_and(|r| r.dynamic_label)
        || rows.get(i).is_some_and(|r| is_nav(r.kind))
}

/// Whether `kind` opens a page.
fn is_nav(kind: RowKind) -> bool {
    matches!(kind, RowKind::Nav | RowKind::NavTo { .. })
}

/// Decimals a slider with this `step` shows.
fn decimals(step: f64) -> usize {
    let mut decimals = 0;
    let mut scaled = step;
    while decimals < 6 && (scaled - scaled.round()).abs() > 1e-9 {
        scaled *= 10.0;
        decimals += 1;
    }
    decimals
}

impl SettingsView {
    /// A view of `rows` (as given to [`SettingsScreen::new`]) with the fonts of `registry`.
    /// Lays the texts out once, so that later layouts do not allocate: call it off the hot
    /// paths.
    pub fn new(
        registry: Arc<FontRegistry>,
        theme: Theme,
        rows: &[RowSpec],
        labels: &SettingsLabels,
    ) -> SettingsView {
        let theme = theme.settings();
        let rows = &rows[..rows.len().min(MAX_ROWS)];
        // The same placement as the screen's, which owns the rule.
        let screen = SettingsScreen::new(rows, labels.sections.len());
        let meta = rows
            .iter()
            .enumerate()
            .map(|(i, spec)| (screen.section_of(i), screen.slot(i), spec.restart_required))
            .collect();
        let plate_count = rows
            .iter()
            .enumerate()
            .map(|(i, spec)| {
                let pair = matches!(spec.kind, RowKind::Bind { alt: false, .. })
                    && matches!(
                        rows.get(i + 1).map(|next| &next.kind),
                        Some(RowKind::Bind { alt: true, .. })
                    );
                if pair { 2 } else { 1 }
            })
            .collect();
        let views: Vec<RowView> = rows
            .iter()
            .enumerate()
            .map(|(i, spec)| {
                let row = labels.rows.get(i).cloned().unwrap_or_default();
                match spec.kind {
                    RowKind::Key { .. } => RowView::Key,
                    RowKind::Button | RowKind::Primary | RowKind::Hold => {
                        let text = if row.button.is_empty() {
                            &row.label
                        } else {
                            &row.button
                        };
                        let view = ButtonView::new(Arc::clone(&registry), theme, text, row.icon);
                        let view = if row.centred {
                            view.centred(row.external)
                        } else {
                            view.left_aligned(row.external)
                        };
                        // A button that shows a value, such as a folder path.
                        RowView::Action(if row.shows_value {
                            view.with_tail_cut(VALUE_CAPACITY)
                        } else if matches!(spec.kind, RowKind::Hold) {
                            view.with_wrap()
                        } else {
                            view
                        })
                    }
                    RowKind::SkinActions => RowView::SkinActions(SkinActionsView::new(
                        Arc::clone(&registry),
                        theme,
                        &row,
                    )),
                    RowKind::Tile => RowView::Tile(LinkTileView::new(
                        Arc::clone(&registry),
                        theme,
                        row.icon.unwrap_or(ButtonIcon::Char('\u{2022}')),
                        &row.label,
                        &row.subtitle,
                    )),
                    RowKind::Note => RowView::Note,
                    RowKind::Device { buttons } => RowView::Tablet(TabletView::new(
                        TabletKind::Device,
                        DEVICE_CELLS,
                        buttons,
                        theme,
                        &row,
                    )),
                    RowKind::Unsaved => RowView::Tablet(TabletView::new(
                        TabletKind::Unsaved,
                        UNSAVED_CELLS,
                        2,
                        theme,
                        &row,
                    )),
                    RowKind::MiniButtons { count, .. } => RowView::Tablet(TabletView::new(
                        TabletKind::Mini,
                        MINI_CELLS,
                        count.clamp(1, 2),
                        theme,
                        &row,
                    )),
                    RowKind::Area => RowView::Tablet(TabletView::new(
                        TabletKind::Area,
                        AREA_CELLS,
                        0,
                        theme,
                        &row,
                    )),
                    RowKind::Numbers { count, .. } => {
                        let count = count.clamp(1, 6);
                        RowView::Tablet(TabletView::new(
                            TabletKind::Numbers,
                            super::tablet::number_cells(count),
                            count,
                            theme,
                            &row,
                        ))
                    }
                    RowKind::Filter { .. } | RowKind::Sound { .. } => {
                        let mut view =
                            TabletView::new(TabletKind::Filter, FILTER_CELLS, 0, theme, &row);
                        view.play = matches!(spec.kind, RowKind::Sound { .. });
                        RowView::Tablet(view)
                    }
                    RowKind::Chip { .. } => RowView::Tablet(TabletView::new(
                        TabletKind::Chip,
                        CHIP_CELLS,
                        0,
                        theme,
                        &row,
                    )),
                    RowKind::ChipAdd => RowView::Tablet(TabletView::new(
                        TabletKind::ChipAdd,
                        CHIP_CELLS,
                        0,
                        theme,
                        &row,
                    )),
                    RowKind::Steps => RowView::Tablet(TabletView::new(
                        TabletKind::Steps,
                        STEPS_CELLS,
                        0,
                        theme,
                        &row,
                    )),
                    RowKind::Hero => RowView::Tablet(TabletView::new(
                        TabletKind::Hero,
                        HERO_CELLS,
                        0,
                        theme,
                        &row,
                    )),
                    RowKind::NavTo { .. } => RowView::Nav(NavLines {
                        icon: match row.icon {
                            Some(ButtonIcon::Msdf(i)) => Some(i),
                            _ => None,
                        },
                        title: Line::new(&row.label),
                        danger: {
                            let mut line = Line::new("");
                            line.text.reserve(DYNAMIC_LABEL_CAPACITY);
                            line
                        },
                    }),
                    RowKind::Preview => RowView::Preview,
                    RowKind::Strip => RowView::Strip,
                    RowKind::Bind { .. } => RowView::Bind,
                    RowKind::Nav => RowView::Nav(NavLines {
                        icon: match row.icon {
                            Some(ButtonIcon::Msdf(i)) => Some(i),
                            _ => None,
                        },
                        title: Line::new(&row.label),
                        danger: {
                            let mut line = Line::new("");
                            line.text.reserve(DYNAMIC_LABEL_CAPACITY);
                            line
                        },
                    }),
                    RowKind::Status { tones, .. } => RowView::Status(StatusView::new(
                        tones
                            .iter()
                            .zip(&row.options)
                            .map(|(kind, text)| {
                                BadgeView::new(Arc::clone(&registry), theme, *kind, text)
                            })
                            .collect(),
                    )),
                    RowKind::Toggle { .. } => RowView::Toggle(ToggleView::new(theme)),
                    RowKind::Rate { scale, .. } => {
                        let view =
                            SliderView::new(Arc::clone(&registry), theme, 0, &row.unit).trimmed();
                        let view = if row.zero_text.is_empty() {
                            view
                        } else {
                            view.with_zero_text(&row.zero_text)
                        };
                        RowView::Slider(view.with_rate(&scale, &row.rate))
                    }
                    RowKind::Slider { step, .. } => {
                        let view = SliderView::new(
                            Arc::clone(&registry),
                            theme,
                            decimals(step),
                            &row.unit,
                        );
                        let view = if row.trim_zeros { view.trimmed() } else { view };
                        RowView::Slider(if row.zero_text.is_empty() {
                            view
                        } else {
                            view.with_zero_text(&row.zero_text)
                        })
                    }
                    // A value that does not fit wraps to a second line (ADR-0210).
                    RowKind::Dropdown { .. } => RowView::Dropdown({
                        let view = DropdownView::new(Arc::clone(&registry), theme, &row.options)
                            .with_lines(MAX_WRAP_LINES);
                        match &row.picker {
                            Some(picker) => view.with_picker(Arc::clone(&registry), picker),
                            None => view,
                        }
                    }),
                    RowKind::Segmented { .. } => RowView::Segmented(SegmentedView::new(
                        Arc::clone(&registry),
                        theme,
                        &row.options,
                    )),
                    RowKind::SegmentedBare { .. } => RowView::Segmented(
                        SegmentedView::new(Arc::clone(&registry), theme, &row.options).bare(),
                    ),
                }
            })
            .collect();
        let value = rows
            .iter()
            .enumerate()
            .zip(&labels.rows)
            .find(|(_, row)| row.shows_value)
            .map(|((row, _), _)| ValueButton {
                row,
                fallback: labels.rows[row].button.clone(),
                seen: String::with_capacity(VALUE_CAPACITY + ELLIPSIS.len_utf8()),
            });
        let help = rows
            .iter()
            .enumerate()
            .map(|(i, spec)| {
                let hint = labels.rows.get(i).map_or("", |r| r.hint.as_str());
                let inline = matches!(
                    spec.kind,
                    RowKind::Toggle { .. }
                        | RowKind::Bind { .. }
                        | RowKind::Nav
                        | RowKind::NavTo { .. }
                        | RowKind::SkinActions
                        | RowKind::Note
                        | RowKind::Preview
                        | RowKind::Strip
                        | RowKind::Status { .. }
                );
                (!inline && !hint.is_empty()).then(|| {
                    TooltipView::new(Arc::clone(&registry), theme, &labels.help_mark, hint)
                })
            })
            .collect();
        let badge = BadgeView::new(
            Arc::clone(&registry),
            theme,
            BadgeKind::Restart,
            &labels.restart,
        );
        let (width, height) = (1280.0, theme.reference_height);
        let mut view = SettingsView {
            help,
            badge,
            badge_size: [0.0; 2],
            title: Line::new(&labels.title),
            subtitle: Line::new(&labels.subtitle),
            group_lines: labels
                .groups
                .iter()
                .map(|g| Line::new(&g.to_uppercase()))
                .collect(),
            pin_rows: (0..rows.len())
                .map(|i| {
                    (
                        Line::new(labels.rows.get(i).map_or("", |row| &row.label)),
                        None,
                    )
                })
                .collect(),
            pin_headings: (0..rows.len())
                .map(|i| Line::new(labels.rows.get(i).map_or("", |row| &row.label)))
                .collect(),
            pin_values: (0..rows.len())
                .map(|i| {
                    let mut line = Line::new("");
                    if let Some(row) = labels.rows.get(i) {
                        line.text
                            .reserve(row.options.iter().map(String::len).max().unwrap_or(32));
                    }
                    (line, None)
                })
                .collect(),
            pin_names: labels
                .toolbar_pin_names
                .iter()
                .map(|(row, text)| (*row, Line::new(text)))
                .collect(),
            popup_labels: (0..rows.len())
                .map(|i| Line::new(labels.rows.get(i).map_or("", |r| &r.label)))
                .collect(),
            value,
            type_setter: Typesetter::new(Arc::clone(&registry), theme.font_weight),
            frame: Frame { width, height },
            layout: SettingsLayout::new(width, height, &theme),
            placeholder: Line::new(&labels.search_placeholder),
            no_results: Line::new(&labels.no_results),
            search: EditLineView::new(),
            search_seen: SearchQuery::default(),
            counter: {
                let mut line = Line::new("");
                line.text.reserve(RESULTS_CAPACITY);
                line
            },
            counter_seen: u16::MAX,
            results_texts: labels.results.clone(),
            clear_mark: Line::new("\u{d7}"),
            rename_field: TextFieldView::new(Arc::clone(&registry), theme, "", None),
            rename_keys: labels
                .rename_hints
                .iter()
                .step_by(2)
                .map(|t| Line::new(t))
                .collect(),
            rename_texts: labels
                .rename_hints
                .iter()
                .skip(1)
                .step_by(2)
                .map(|t| Line::new(t))
                .collect(),
            rename_error: None,
            hint_keys: labels
                .search_hints
                .iter()
                .step_by(2)
                .map(|t| Line::new(t))
                .collect(),
            hint_texts: labels
                .search_hints
                .iter()
                .skip(1)
                .step_by(2)
                .map(|t| Line::new(t))
                .collect(),
            count_lines: (1..=MAX_COUNT)
                .map(|n| {
                    if n < MAX_COUNT {
                        Line::new(&n.to_string())
                    } else {
                        Line::new("99+")
                    }
                })
                .collect(),
            path_lines: (0..labels.groups.len())
                .map(|group| {
                    let section = rows
                        .iter()
                        .find(|spec| usize::from(spec.group) == group)
                        .and_then(|spec| labels.sections.get(spec.section));
                    let name = &labels.groups[group];
                    Line::new(&match section {
                        Some(section) => format!("{section} \u{203a} {name}"),
                        None => name.clone(),
                    })
                })
                .collect(),
            marks: vec![RowMarks::default(); rows.len()],
            marks_seen: SearchQuery::default(),
            strip: None,
            toolbar_editor: crate::toolbar::EditorView::new(&labels.toolbar_icon_hint),
            conflict_lines: Vec::new(),
            dialog_targets: rows
                .iter()
                .enumerate()
                .map(|(i, _)| {
                    if matches!(views.get(i), Some(RowView::Bind | RowView::Key)) {
                        let source = row_text(rows, labels, i);
                        let mut line = Line::with_capacity(source.len(), source.len().max(1));
                        line.text.push_str(source);
                        line
                    } else {
                        Line::new("")
                    }
                })
                .collect(),
            dialog_key: Line::with_capacity(
                labels
                    .keys
                    .keys
                    .iter()
                    .chain(&labels.keys.mouse)
                    .map(String::len)
                    .max()
                    .unwrap_or(0)
                    .max(labels.keys.empty.len())
                    + labels.keys.mods.iter().map(String::len).sum::<usize>(),
                8,
            ),
            dialog_key_seen: None,
            conflicts_seen: Arc::from([]),
            hint_full: (0..rows.len())
                .map(|i| {
                    labels
                        .rows
                        .get(i)
                        .map_or("", |r| r.hint.as_str())
                        .lines()
                        .take(MAX_HINT_LINES)
                        .map(str::to_owned)
                        .collect()
                })
                .collect(),
            search_type: crate::typing::TypeFeedback::new(),
            bar_look: ScrollbarLook::on_left(),
            tab_lit: [Towards::default(); MAX_SECTIONS],
            tab_bar: [Towards::default(); MAX_SECTIONS],
            badge_show: [Towards::default(); MAX_SECTIONS],
            badge_count: [0; MAX_SECTIONS],
            badge_bump_ns: [u64::MAX; MAX_SECTIONS],
            tabs_ready: false,
            indicator: Indicator::default(),
            band_fade: Towards::default(),
            last_push_ns: None,
            wave_start_ns: 0,
            seen_hidden: [true; MAX_ROWS],
            row_in_ns: [u64::MAX; MAX_ROWS],
            seen_searching: false,
            wave_on: true,
            dots: vec![Towards::default(); rows.len()],
            reset_fade: Towards::default(),
            help_fade: Towards::default(),
            help_last: None,
            reset_last: None,
            flash: vec![(u64::MAX, u64::MAX); rows.len()],
            tab_marker: Indicator::default(),
            prev: Box::new(screen.snapshot()),
            ghost: Some(Box::new(screen.snapshot())),
            last_page: false,
            page_move: None,
            band_keys: Towards::default(),
            indicator_drawn: false,
            tabs: labels.sections.iter().map(|s| Line::new(s)).collect(),
            headers: labels.sections.iter().map(|s| Line::new(s)).collect(),
            labels: (0..rows.len())
                .map(|i| {
                    let mut line = Line::new(row_text(rows, labels, i));
                    // Room for the ellipsis a cut name ends with.
                    line.text.reserve(ELLIPSIS.len_utf8());
                    if is_dynamic(rows, labels, i) {
                        line.text.reserve(DYNAMIC_LABEL_CAPACITY);
                    }
                    line
                })
                .collect(),
            label_texts: (0..rows.len())
                .map(|i| {
                    let mut text = String::new();
                    if is_dynamic(rows, labels, i) {
                        text.reserve(DYNAMIC_LABEL_CAPACITY);
                    }
                    text.push_str(row_text(rows, labels, i));
                    text
                })
                .collect(),
            dynamic: (0..rows.len())
                .filter(|i| is_dynamic(rows, labels, *i))
                .map(|i| (i, row_text(rows, labels, i).into()))
                .collect(),
            dynamic_seen: 0,
            keys: KeyLines::new(&labels.keys),
            keys_small: KeyLines::new(&labels.keys),
            meta,
            plate_count,
            views,
            hints: (0..rows.len())
                .map(|i| {
                    labels
                        .rows
                        .get(i)
                        .map_or("", |r| r.hint.as_str())
                        .lines()
                        .take(MAX_HINT_LINES)
                        .map(Line::new)
                        .collect()
                })
                .collect(),
            label_room: vec![f32::INFINITY; rows.len()],
            shift: vec![0.0; rows.len()],
            theme,
        };
        view.conflict_lines = (0..rows.len())
            .map(|i| {
                let mut line = Line::new("");
                if matches!(view.views[i], RowView::Bind) {
                    line.text.reserve(DYNAMIC_LABEL_CAPACITY);
                }
                line
            })
            .collect();
        view.lay_out();
        view.warm_dialog_key();
        view.warm_dynamic();
        view.warm_conflicts();
        view
    }

    fn dialog_key_face(&self) -> Face {
        self.theme
            .regular_face(crate::theme::typography::LG * self.layout.dialog_scale())
    }

    fn warm_dialog_key(&mut self) {
        let longest = self
            .keys
            .keys
            .iter()
            .chain(&self.keys.mouse)
            .chain([&self.keys.empty])
            .max_by_key(|key| key.text.len());
        for prefix in &self.keys.mods {
            self.dialog_key.text.push_str(&prefix.text);
        }
        if let Some(key) = longest {
            self.dialog_key.text.push_str(&key.text);
        }
        let face = self.dialog_key_face();
        self.type_setter
            .lay_out_wrapped(&mut self.dialog_key, face, 1.0);
        self.dialog_key.text.clear();
    }

    fn prepare_dialog_key(&mut self, value: KeyValue) {
        let face = self.dialog_key_face();
        let width = self.layout.dialog_row(1).width - 18.0 * self.layout.dialog_scale();
        let key = (value, face.size.to_bits(), width.to_bits());
        if self.dialog_key_seen == Some(key) {
            return;
        }
        self.dialog_key_seen = Some(key);
        self.dialog_key.text.clear();
        for prefix in self.keys.prefixes(value) {
            self.dialog_key.text.push_str(&prefix.text);
        }
        self.dialog_key.text.push_str(&self.keys.line(value).text);
        self.type_setter
            .lay_out_wrapped(&mut self.dialog_key, face, width);
    }

    /// Lays every page row's conflict line out once with the longest text it holds, so that
    /// later texts do not grow its buffers on the draw thread; then empties them.
    fn warm_conflicts(&mut self) {
        for unit in ["W", "W "] {
            let long: Box<str> = unit.repeat(DYNAMIC_LABEL_CAPACITY / unit.len()).into();
            let texts: Arc<[Box<str>]> = vec![long; self.conflict_lines.len()].into();
            self.conflicts_seen = texts;
            self.refresh_conflicts();
        }
        self.conflicts_seen = Arc::from([]);
        self.refresh_conflicts();
    }

    /// The width a page row's conflict text is cut to.
    fn conflict_room(&self) -> f32 {
        (self.layout.inner(0, TOGGLE_HINT_CELLS).width
            - (UNBIND_CELLS as f32 + 2.0) * self.layout.cell())
        .max(0.0)
    }

    /// Takes the page rows' conflict texts from `conflicts_seen` into their lines. Does not
    /// allocate once [`Self::warm_conflicts`] has grown the buffers.
    fn refresh_conflicts(&mut self) {
        let note = self.theme.note_face(self.layout.scale);
        let room = self.conflict_room();
        for (i, line) in self.conflict_lines.iter_mut().enumerate() {
            if !matches!(self.views.get(i), Some(RowView::Bind)) {
                continue;
            }
            let source = self.conflicts_seen.get(i).map_or("", |t| &**t);
            if line.text == source {
                continue;
            }
            line.text.clear();
            let mut cut = source.len().min(DYNAMIC_LABEL_CAPACITY);
            while !source.is_char_boundary(cut) {
                cut -= 1;
            }
            line.text.push_str(&source[..cut]);
            self.type_setter.lay_out_ellipsis(line, note, room, 1);
        }
    }

    /// Lays every dynamic row out once with a name as long as [`DYNAMIC_LABEL_CAPACITY`]
    /// allows, so that their layouts' buffers hold any later name and
    /// [`SettingsView::refresh_dynamic`] does not grow them on the draw thread; then puts
    /// the static labels back. A name in a fallback font not seen before may still grow
    /// the font caches once. Allocates: called by [`SettingsView::new`].
    fn warm_dynamic(&mut self) {
        let Some(last) = self.dynamic.iter().map(|(row, _)| *row).max() else {
            return;
        };
        // The widest glyphs, then the most words (a line break after every space): the
        // most glyphs and break opportunities a name can bring.
        for unit in ["W", "W "] {
            let long: Box<str> = unit.repeat(DYNAMIC_LABEL_CAPACITY / unit.len()).into();
            let names = vec![long; last + 1];
            self.refresh_dynamic(&names);
        }
        self.refresh_dynamic(&[]);
    }

    /// Finds the words of `query` in every row's name and hint lines. Does not allocate.
    fn compute_marks(&mut self, query: &SearchQuery) {
        let (texts, hints) = (&self.label_texts, &self.hint_full);
        let marks = &mut self.marks;
        super::super::song_select::filter::with_term_pairs(query, |terms| {
            for (i, mark) in marks.iter_mut().enumerate() {
                *mark = RowMarks::default();
                if terms.is_empty() {
                    continue;
                }
                if let Some(text) = texts.get(i) {
                    find_marks(&mut mark.label, text, terms);
                }
                for (line, text) in hints[i].iter().enumerate().take(MAX_HINT_LINES) {
                    find_marks(&mut mark.hints[line], text, terms);
                }
            }
        });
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

    /// Lays the texts out for the settings panel on a `width` × `height` window
    /// ([`super::panel::panel_width`]), as [`SettingsView::lay_out_for`]. Allocates: call it
    /// off the hot paths.
    pub fn lay_out_for_panel(&mut self, width: f32, height: f32) {
        let panel = super::panel::width_in(width, height, &self.theme);
        self.lay_out_for(panel, height);
    }

    /// Keeps the active list and pointer animations when the worker replaces the layout.
    pub fn carry_motion(&mut self, old: &mut Self) {
        self.last_push_ns = old.last_push_ns;
        self.wave_start_ns = old.wave_start_ns;
        self.last_page = old.last_page;
        self.page_move = old.page_move;
        self.tabs_ready = old.tabs_ready;
        self.tab_lit = old.tab_lit;
        self.tab_bar = old.tab_bar;
        self.tab_marker = old.tab_marker;
        self.badge_show = old.badge_show;
        self.badge_count = old.badge_count;
        self.badge_bump_ns = old.badge_bump_ns;
        self.indicator = old.indicator;
        self.indicator_drawn = old.indicator_drawn;
        self.band_fade = old.band_fade;
        self.band_keys = old.band_keys;
        self.seen_hidden = old.seen_hidden;
        self.row_in_ns = old.row_in_ns;
        self.seen_searching = old.seen_searching;
        self.bar_look = old.bar_look;
        self.reset_fade = old.reset_fade;
        self.reset_last = old.reset_last;
        // The rows are the same ones: the views are made for the same screen.
        for (dot, old) in self.dots.iter_mut().zip(&old.dots) {
            *dot = *old;
        }
        for (flash, old) in self.flash.iter_mut().zip(&old.flash) {
            *flash = *old;
        }
        for (view, old) in self.views.iter_mut().zip(&old.views) {
            match (view, old) {
                (RowView::Action(view), RowView::Action(old)) => view.carry_motion(old),
                (RowView::Status(view), RowView::Status(old)) => {
                    view.shown = old.shown;
                    view.before = old.before;
                    view.since_ns = old.since_ns;
                }
                (RowView::Slider(view), RowView::Slider(old)) => view.carry_motion(old),
                _ => {}
            }
        }
        self.toolbar_editor.carry_motion(&old.toolbar_editor);
        std::mem::swap(&mut self.prev, &mut old.prev);
        std::mem::swap(&mut self.ghost, &mut old.ghost);
    }

    /// Draws the list at once, as it is after the panel's opening motion.
    pub fn disable_wave(&mut self) {
        self.wave_on = false;
    }

    /// Row `row`'s name as shown (cut to its column) and its width, if the row exists.
    pub fn shown_label(&self, row: usize) -> Option<(&str, f32)> {
        self.labels
            .get(row)
            .map(|line| (line.text.as_str(), line.layout.width()))
    }

    pub(crate) fn label_extent(&self, row: usize) -> Option<[f32; 2]> {
        let line = self.labels.get(row)?;
        Some([line.layout.width(), line.layout.height()])
    }

    /// The section row `row` is in, if the row exists.
    pub fn section_of(&self, row: usize) -> Option<usize> {
        self.meta.get(row).map(|(section, _, _)| *section)
    }

    /// Draws row `row` alone, as the toolbar's popup shows it (ADR-0168): its name and its
    /// widget in the state `widget`, laid out by `layout` ([`SettingsLayout::single`]) at
    /// slot 0. `panel_width` and `height` are the sizes the texts are laid out for, as
    /// [`SettingsView::push`] takes them. Buttons, keys and notes draw nothing but the
    /// name. Does not allocate once laid out.
    #[allow(clippy::too_many_arguments)]
    pub fn push_row(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &SettingsLayout,
        panel_width: f32,
        height: f32,
        row: usize,
        widget: &RowWidget,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        let frame = Frame {
            width: panel_width,
            height,
        };
        if frame != self.frame {
            self.frame = frame;
            self.lay_out();
        }
        let (theme, scale) = (layout.theme, layout.scale);
        let pad = theme.widget_pad * scale;
        let Some(view) = self.views.get_mut(row) else {
            return;
        };
        let caption = layout.label(0);
        if caption.width > 0.0 {
            let label = if layout.pin_row {
                let (line, metrics) = &mut self.pin_rows[row];
                let width = (caption.width - pad).max(0.0);
                if *metrics != Some((scale, width)) {
                    *metrics = Some((scale, width));
                    self.type_setter.lay_out_ellipsis(
                        line,
                        theme.semibold_face(pins::CARD_LABEL * scale),
                        width,
                        1,
                    );
                }
                line
            } else {
                &self.popup_labels[row]
            };
            push_left(
                text,
                label,
                &caption,
                pad,
                faded(theme.text, opacity),
                glyphs,
                &theme,
            );
        }
        if matches!(widget, RowWidget::Nav) {
            let arrow = Rect {
                x: layout.row(0).x + layout.row(0).width - 24.0 * scale,
                width: 24.0 * scale,
                ..layout.row(0)
            };
            icons::push_icon(
                text,
                glyphs,
                &arrow,
                0.72,
                faded(theme.text, opacity),
                icons::Icon::Link,
                &theme,
            );
            return;
        }
        match (view, widget) {
            (RowView::Toggle(_), RowWidget::Toggle(toggle)) => {
                let bounds = ToggleLayout::new(layout.row(0), &theme, scale);
                ToggleView::new(theme).push_at(shapes, toggle, &bounds, opacity, white, now_ns);
            }
            (RowView::Slider(view), RowWidget::Slider(slider)) => {
                let bounds = layout.slider(0, Grow::default());
                view.push_themed(
                    shapes, text, glyphs, slider, &bounds, opacity, white, now_ns, &theme, false,
                );
            }
            (RowView::Dropdown(view), RowWidget::Dropdown(dropdown)) => {
                let bounds = layout.dropdown_at(0, dropdown.count());
                view.set_theme(&theme);
                view.push_plain(
                    shapes, text, glyphs, dropdown, &bounds, opacity, white, now_ns,
                );
            }
            (RowView::Segmented(view), RowWidget::Segmented(segmented)) => {
                let bounds = layout.segmented_at(0, segmented.count());
                view.set_theme(&theme);
                view.push(
                    shapes, text, glyphs, segmented, &bounds, opacity, white, now_ns,
                );
            }
            _ => {}
        }
    }

    /// Where the parts of row `row` at `slot` go: the name, the restart badge and the help
    /// mark after it, and the hint lines (under the name of a toggle, under the control of
    /// the other rows). `hinted` is whether the hint shows. No two overlap (ADR-0180), and
    /// none leaves the row's inside.
    pub(crate) fn row_boxes(
        &self,
        layout: &SettingsLayout,
        row: usize,
        slot: usize,
        hinted: bool,
        short: bool,
        grow: Grow,
    ) -> RowBoxes {
        let scale = layout.scale;
        let pad = self.theme.widget_pad * scale;
        let cell = layout.cell();
        let view = self.views.get(row);
        let cells = view.map_or(FIELD_CELLS, |v| view_cells(v, hinted, short)) + grow.total();
        let inner = layout.inner(slot, cells);
        let toggle = matches!(view, Some(RowView::Toggle(_)));
        let area = if toggle {
            let track = (self.theme.widget_toggle_width + self.theme.widget_pad) * scale;
            // The name and the hint under it are one block in the middle of the row, as the
            // track is.
            let (y, height) = if hinted {
                let name = self.labels.get(row).map_or(0.0, |l| l.layout.height());
                let hint = self.hints.get(row).map_or(0.0, |lines| {
                    lines.iter().map(|l| l.layout.height()).sum::<f32>() + HINT_GAP * cell
                });
                (inner.y + (inner.height - name - hint) / 2.0, name)
            } else {
                (inner.y, inner.height)
            };
            Rect {
                y,
                height,
                width: (inner.width - track).max(0.0),
                ..inner
            }
        } else if matches!(
            view,
            Some(RowView::Note | RowView::Preview | RowView::Strip | RowView::Status(_))
        ) {
            inner
        } else {
            layout.label_g(slot, grow)
        };
        let gap = pad / 2.0;
        let text = self
            .labels
            .get(row)
            .map_or(0.0, |line| line.layout.width())
            .min(area.width);
        let label = Rect {
            width: text,
            ..area
        };
        // The badge, the help mark and the dot follow the name's last line, so that a name
        // that wraps keeps them off its text.
        let (last_width, line_cy) = self.labels.get(row).map_or((text, area.y), |line| {
            let lines = line.layout.lines();
            let count = lines.len().max(1) as f32;
            let height = line.layout.height();
            let top = area.y + (area.height - height) / 2.0;
            let last = lines.last().map_or(text, |l| l.width).min(area.width);
            let line_h = height / count;
            // Never below the name's own area, whatever the lines it was given.
            let bottom = area.y + area.height - line_h / 2.0;
            (last, (top + height - line_h / 2.0).min(bottom.max(area.y)))
        });
        let mut x = area.x + last_width + gap;
        let centred = |x: f32, width: f32, height: f32| Rect {
            x,
            y: (line_cy - height / 2.0).min(area.y + area.height - height),
            width,
            height,
        };
        let badge = self.meta.get(row).is_some_and(|m| m.2).then(|| {
            let [width, height] = self.badge_size;
            let rect = centred(x, width, height);
            x += width + gap;
            rect
        });
        let help = self.help.get(row).is_some_and(Option::is_some).then(|| {
            let side = self.theme.tooltip_mark_size * scale;
            let rect = centred(x, side, side);
            x += side + gap;
            rect
        });
        let mut hints = [Rect::default(); MAX_HINT_LINES];
        if let Some(lines) = self.hints.get(row) {
            if toggle {
                let mut y = area.y + area.height + HINT_GAP * cell;
                for (slot, line) in hints.iter_mut().zip(lines) {
                    let height = line.layout.height();
                    *slot = Rect {
                        y,
                        height,
                        width: area.width,
                        ..inner
                    };
                    y += height;
                }
            } else if let Some(line) = lines.first() {
                let widget = layout.widget_g(slot, grow);
                let below = widget.y + widget.height;
                let height = line.layout.height();
                hints[0] = Rect {
                    y: below
                        + if grow.tight {
                            0.25 * cell
                        } else {
                            (3.0 * cell - height) / 2.0
                        },
                    height,
                    ..inner
                };
            }
        }
        RowBoxes {
            inner,
            label,
            badge,
            help,
            hints,
            // `x` is a gap past the last part.
            tail: x - gap,
            line_cy,
        }
    }

    /// Draws row `row`'s name in `rect`, `pad` from its left edge.
    #[allow(clippy::too_many_arguments)]
    pub fn push_label(
        &self,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        row: usize,
        rect: &Rect,
        pad: f32,
        colour: Color,
        theme: &Theme,
    ) {
        if let Some(line) = self.labels.get(row) {
            push_left(text, line, rect, pad, colour, glyphs, theme);
        }
    }

    pub(crate) fn pin_heading(&self, row: usize) -> Option<&Line> {
        self.pin_headings.get(row)
    }

    pub(crate) fn pin_chip_lines(
        &mut self,
        row: usize,
        widget: &RowWidget,
        scale: f32,
        width: f32,
    ) -> (Option<&Line>, Option<&Line>) {
        let name = self
            .pin_names
            .iter()
            .find(|(index, _)| *index == row)
            .map(|(_, line)| line);
        let face = self.theme.semibold_face(pins::CHIP * scale);
        let source = match (self.views.get_mut(row), widget) {
            (Some(RowView::Slider(view)), RowWidget::Slider(slider)) => {
                Some(view.value_line(slider.value(), scale))
            }
            (Some(RowView::Dropdown(view)), RowWidget::Dropdown(choice)) => {
                return (name, view.chip_line(choice.selected(), face, width));
            }
            (Some(RowView::Segmented(view)), RowWidget::Segmented(choice)) => {
                view.option_line(choice.selected())
            }
            _ => None,
        };
        let value = source.map(|source| {
            let (line, metrics) = &mut self.pin_values[row];
            if line.text != source.text || *metrics != Some((scale, width)) {
                line.text.clone_from(&source.text);
                self.type_setter.lay_out_ellipsis(line, face, width, 1);
                *metrics = Some((scale, width));
            }
            &*line
        });
        (name, value)
    }

    pub(crate) fn pin_list_showing(&self, row: usize) -> bool {
        matches!(self.views.get(row), Some(RowView::Dropdown(view)) if view.is_pin_list_showing())
    }

    pub(crate) fn clear_pin_list(&mut self, row: usize) {
        if let Some(RowView::Dropdown(view)) = self.views.get_mut(row) {
            view.clear_pin_list();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push_pin_slider(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        row: usize,
        slider: &crate::widgets::Slider,
        layout: &SliderLayout,
        white: AtlasRegion,
        now_ns: u64,
        theme: &Theme,
    ) {
        if let Some(RowView::Slider(view)) = self.views.get_mut(row) {
            view.push_themed(
                shapes, text, glyphs, slider, layout, 1.0, white, now_ns, theme, false,
            );
        }
    }

    /// The heights of row `row`'s name as the panel and as the toolbar's popup lay it out.
    #[cfg(test)]
    pub(crate) fn label_heights(&self, row: usize) -> Option<(f32, f32)> {
        Some((
            self.labels.get(row)?.layout.height(),
            self.popup_labels.get(row)?.layout.height(),
        ))
    }

    #[cfg(test)]
    pub(crate) fn label_lines(&self, row: usize) -> impl Iterator<Item = &str> {
        let line = &self.labels[row];
        line.layout
            .lines()
            .iter()
            .map(|l| &line.text[l.text.clone()])
    }

    /// Where the help mark of row `row` (at `slot`, grown by `grow`) is under `layout`, for the
    /// screenshots; `None` for a row without one.
    pub fn help_mark(
        &self,
        layout: &SettingsLayout,
        row: usize,
        slot: usize,
        grow: Grow,
    ) -> Option<Rect> {
        self.row_boxes(layout, row, slot, false, false, grow).help
    }

    /// The width of line `line` of row `row`'s hint as laid out, if it exists.
    pub fn hint_width(&self, row: usize, line: usize) -> Option<f32> {
        self.hints
            .get(row)
            .and_then(|lines| lines.get(line))
            .map(|line| line.layout.width())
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
        self.layout = SettingsLayout::new(width, height, &self.theme);
        let scale = self.layout.scale;
        let editor_width = self.layout.inner(0, STRIP_CELLS).width;
        self.toolbar_editor
            .lay_out(&mut self.type_setter, &self.theme, scale, editor_width);

        let pin_scale = scale * crate::toolbar::PIN_DESIGN_UNIT / SETTINGS_SCALE;
        let bar_scale = pin_scale * crate::toolbar::bar_height_ratio(&self.theme);
        for (_, line) in &mut self.pin_names {
            self.type_setter.lay_out_ellipsis(
                line,
                self.theme.semibold_face(pins::CHIP * bar_scale),
                104.0 * bar_scale,
                1,
            );
        }
        for line in &mut self.pin_headings {
            self.type_setter.lay_out_ellipsis(
                line,
                self.theme.semibold_face(pins::CARD_TITLE * pin_scale),
                274.0 * pin_scale,
                1,
            );
        }

        let text = self.theme.caption_size * scale;
        // Every text class has one size: a name that does not fit its column is cut with
        // an ellipsis (ADR-0173, ADR-0210).
        let caption = self.theme.caption_face(scale);
        for (line, whole) in self.labels.iter_mut().zip(&self.label_texts) {
            line.text.clone_from(whole);
            self.type_setter.lay_out_face(line, caption);
        }
        for line in &mut self.tabs {
            self.type_setter.lay_out(line, text);
        }
        for line in &mut self.headers {
            let face = self
                .theme
                .heading_face(self.theme.section_text_size * scale);
            self.type_setter.lay_out_face(line, face);
        }
        let search_size = self.theme.settings_search_size * scale;
        self.type_setter.lay_out(&mut self.placeholder, search_size);
        self.type_setter.lay_out(&mut self.no_results, text);
        self.type_setter.lay_out_face(
            &mut self.title,
            self.theme
                .heading_face(self.theme.settings_title_size * scale),
        );
        let subtitle = self
            .theme
            .regular_face(self.theme.settings_subtitle_size * scale);
        self.type_setter.lay_out_face(&mut self.subtitle, subtitle);
        let group_face = crate::menu::view::Face {
            weight: crate::theme::typography::CAPS,
            ..self.theme.note_face(scale)
        };
        for line in &mut self.group_lines {
            self.type_setter.lay_out_face(line, group_face);
            line.layout
                .track_heading(&line.text, self.theme.group_tracking * scale);
        }
        let note = self.theme.note_face(scale);
        for line in self
            .path_lines
            .iter_mut()
            .chain(&mut self.hint_keys)
            .chain(&mut self.hint_texts)
            .chain(&mut self.rename_keys)
            .chain(&mut self.rename_texts)
            .chain(&mut self.count_lines)
            .chain([&mut self.counter])
        {
            self.type_setter.lay_out_face(line, note);
        }
        self.type_setter
            .lay_out_face(&mut self.clear_mark, self.theme.heading_face(text));
        self.badge_size = self.badge.size(scale);
        for line in self.keys.all_mut() {
            self.type_setter.lay_out(line, text);
        }
        // The keys' names in their fields: 14 px at 1080p, regular, like a slider's value; the
        // second set, a shade smaller, is for a combination too long for its field.
        for (keys, shrink) in [(&mut self.keys, 1.0), (&mut self.keys_small, KEY_SHRINK)] {
            let plate_face = self.theme.value_face(scale * shrink);
            for line in [&mut keys.empty, &mut keys.prompt]
                .into_iter()
                .chain(&mut keys.keys)
                .chain(&mut keys.mouse)
                .chain(&mut keys.mods)
            {
                self.type_setter.lay_out_face(line, plate_face);
            }
        }
        let note = self.theme.note_face(scale);
        let keys = &mut self.keys;
        for line in [
            &mut keys.primary,
            &mut keys.alternative,
            &mut keys.unbind,
            &mut keys.esc,
            &mut keys.cancel,
            &mut keys.del,
            &mut keys.clear,
        ] {
            self.type_setter.lay_out_face(line, note);
        }
        self.type_setter.lay_out_face(
            &mut keys.back,
            self.theme
                .heading_face(self.theme.section_text_size * scale),
        );
        let title = self
            .theme
            .heading_face(self.theme.settings_title_size * scale);
        for [head, path, placeholder] in &mut keys.pages {
            self.type_setter.lay_out_face(head, title);
            self.type_setter.lay_out_face(path, subtitle);
            self.type_setter.lay_out(placeholder, search_size);
        }
        for view in &mut self.views {
            if let RowView::Tablet(t) = view {
                t.lay_out(&mut self.type_setter, &self.theme, &self.layout);
            }
            if let RowView::SkinActions(actions) = view {
                actions.lay_out_for(&self.layout);
            }
        }
        for view in &mut self.views {
            if let RowView::Nav(nav) = view {
                self.type_setter.lay_out_face(
                    &mut nav.title,
                    self.theme.heading_face(self.theme.widget_text_size * scale),
                );
            }
        }
        let dialog_scale = self.layout.dialog_scale();
        // The cards speak as the rows do: the name as a row's, its caption as a hint.
        let dialog_body = self.theme.caption_face(dialog_scale);
        let dialog_caption = self.theme.note_face(dialog_scale);
        let dialog_heading = self
            .theme
            .semibold_face(crate::theme::typography::XL * dialog_scale);
        let dialog_button = self
            .theme
            .semibold_face(crate::theme::typography::BASE * dialog_scale);
        let room =
            self.layout.dialog_row(2).width - 2.0 * self.theme.settings_card_pad * dialog_scale;
        self.type_setter.lay_out_wrapped(
            &mut self.keys.title,
            dialog_heading,
            room - 44.0 * dialog_scale,
        );
        for line in [&mut self.keys.current, &mut self.keys.new] {
            self.type_setter.lay_out_wrapped(line, dialog_caption, room);
        }
        for line in [&mut self.keys.keep, &mut self.keys.apply] {
            self.type_setter.lay_out_wrapped(line, dialog_button, room);
        }
        for line in self
            .dialog_targets
            .iter_mut()
            .filter(|line| !line.text.is_empty())
        {
            self.type_setter.lay_out_wrapped(line, dialog_body, room);
        }
        // The conflict lines of the page keep their texts and fit the new width.
        let conflict_room = self.conflict_room();
        for line in &mut self.conflict_lines {
            self.type_setter
                .lay_out_ellipsis(line, note, conflict_room, 1);
        }
        let note = self.theme.note_face(scale);
        for lines in &mut self.hints {
            for line in lines {
                self.type_setter.lay_out_face(line, note);
            }
        }
        self.cut_rows();
    }

    /// Cuts every row's name and hint lines to their boxes with an ellipsis (ADR-0210):
    /// the boxes are the same for every slot, so this runs when the layout changes.
    fn cut_rows(&mut self) {
        let scale = self.layout.scale;
        let pad = self.theme.widget_pad * scale;
        let gap = pad / 2.0;
        let (caption, note) = (self.theme.caption_face(scale), self.theme.note_face(scale));
        let toggle_room = (self.theme.widget_toggle_width + self.theme.widget_pad) * scale;
        for i in 0..self.labels.len() {
            let Some(view) = self.views.get(i) else {
                continue;
            };
            let cells = view_cells(view, false, false);
            let inner = self.layout.inner(0, cells).width;
            // The name stands left of the first plate of its line, a gap short of it
            // (the plates are a pad apart).
            let count = f32::from(self.plate_count.get(i).copied().unwrap_or(1));
            let plates = count * super::PLATE_CELLS as f32 * self.layout.cell() + count * pad;
            let nav = (NAV_CELLS as f32 + 6.0) * self.layout.cell();
            let mut room = match view {
                RowView::Toggle(_) => inner - toggle_room,
                // The name of a page row stands left of its plates.
                RowView::Bind => inner - plates,
                RowView::Nav(_) => inner - nav,
                _ => inner,
            };
            if self.meta.get(i).is_some_and(|m| m.2) {
                room -= self.badge_size[0] + gap;
            }
            if self.help.get(i).is_some_and(Option::is_some) {
                room -= self.theme.tooltip_mark_size * scale + gap;
            }
            // Binding names have only the fields beside them, no changed dot.
            if !matches!(view, RowView::Bind) {
                room -= self.theme.changed_dot_size * scale + gap;
            }
            // The reset button at the end of the name's line.
            if wraps(view) {
                room -= self
                    .layout
                    .reset_reserve(matches!(view, RowView::Toggle(_)));
            }
            let room = room.max(0.0);
            self.label_room[i] = room;
            // A binding's fixed-height row already has room for two lines.
            let lines = if wraps(view) || matches!(view, RowView::Bind) {
                MAX_WRAP_LINES
            } else {
                1
            };
            if matches!(view, RowView::Note) {
                self.type_setter
                    .lay_out_wrapped(&mut self.labels[i], caption, inner);
            } else {
                self.type_setter
                    .lay_out_ellipsis(&mut self.labels[i], caption, room, lines);
            }
            let pin_scale = scale * crate::toolbar::PIN_DESIGN_UNIT / SETTINGS_SCALE;
            let popup_face = self.theme.semibold_face(pins::CARD_LABEL * pin_scale);
            self.popup_labels[i].text.clone_from(&self.label_texts[i]);
            self.type_setter.lay_out_wrapped(
                &mut self.popup_labels[i],
                popup_face,
                154.0 * pin_scale,
            );
            let hint_room = match view {
                RowView::Toggle(_) => inner - toggle_room,
                _ => inner,
            };
            let lines = match view {
                RowView::Toggle(_) => TOGGLE_HINT_LINES,
                RowView::Slider(_) => SLIDER_HINT_LINES,
                _ => 1,
            };
            for line in &mut self.hints[i] {
                self.type_setter
                    .lay_out_ellipsis(line, note, hint_room.max(0.0), lines);
            }
        }
    }

    /// Copies the runtime names of the dynamic rows from the snapshot into their reserved
    /// buffers (cut at a character boundary to [`DYNAMIC_LABEL_CAPACITY`], with an ellipsis)
    /// and lays them out again. Does not allocate once [`SettingsView::warm_dynamic`] has
    /// grown the buffers (but for font caches meeting a new fallback font).
    fn refresh_dynamic(&mut self, overrides: &[Box<str>]) {
        let scale = self.layout.scale;
        let caption = self.theme.caption_face(scale);
        for (row, fallback) in &self.dynamic {
            let (Some(whole), Some(line)) =
                (self.label_texts.get_mut(*row), self.labels.get_mut(*row))
            else {
                continue;
            };
            let source = overrides
                .get(*row)
                .map(|text| &**text)
                .filter(|text| !text.is_empty())
                .unwrap_or(fallback);
            if let Some(RowView::Tablet(t)) = self.views.get_mut(*row) {
                let overridden = overrides.get(*row).is_some_and(|text| !text.is_empty());
                t.set_dynamic(source, overridden);
                t.lay_out(&mut self.type_setter, &self.theme, &self.layout);
                continue;
            }
            whole.clear();
            if source.len() <= DYNAMIC_LABEL_CAPACITY {
                whole.push_str(source);
            } else {
                let mut cut = DYNAMIC_LABEL_CAPACITY - ELLIPSIS.len_utf8();
                while !source.is_char_boundary(cut) {
                    cut -= 1;
                }
                whole.push_str(&source[..cut]);
                whole.push(ELLIPSIS);
            }
            let room = self.label_room.get(*row).copied().unwrap_or(f32::INFINITY);
            // A nav row's summary: the text before a line break, then the danger part.
            if let Some(RowView::Nav(nav)) = self.views.get_mut(*row) {
                let (head, danger) = whole.split_once('\n').unwrap_or((whole, ""));
                line.text.clear();
                line.text.push_str(head);
                nav.danger.text.clear();
                nav.danger.text.push_str(danger);
                self.type_setter.lay_out_ellipsis(line, caption, room, 1);
                // An empty part is not drawn, so its layout is left as it was.
                if !danger.is_empty() {
                    self.type_setter
                        .lay_out_ellipsis(&mut nav.danger, caption, room, 1);
                }
                continue;
            }
            line.text.clone_from(whole);
            self.type_setter.lay_out_ellipsis(line, caption, room, 1);
            // A button's text is its status.
            if let Some(RowView::Action(button)) = self.views.get_mut(*row) {
                button.set_label(whole);
            }
        }
    }

    /// Exchanges `view` with the view of the dropdown row `row`; returns whether `row` is a
    /// dropdown (otherwise `view` is left as it is). The caller frees the old view off the
    /// hot paths. Does not allocate; the new view lays itself out again at the current
    /// scale when next drawn.
    pub fn swap_dropdown(&mut self, row: usize, view: &mut DropdownView) -> bool {
        match self.views.get_mut(row) {
            Some(RowView::Dropdown(own)) => {
                std::mem::swap(own, view);
                true
            }
            _ => false,
        }
    }

    /// The view of the dropdown row `row`, to move it to a screen that replaces this one
    /// (ADR-0091); `None` for other rows.
    pub fn dropdown_mut(&mut self, row: usize) -> Option<&mut DropdownView> {
        match self.views.get_mut(row) {
            Some(RowView::Dropdown(view)) => Some(view),
            _ => None,
        }
    }

    /// Asks `glyphs` for every glyph the screen shows. Returns how many are not ready yet;
    /// repeat with [`GlyphCache::process`] in between until none are.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        let own = [
            &self.placeholder,
            &self.no_results,
            &self.search.line,
            &self.title,
            &self.subtitle,
        ]
        .into_iter()
        .chain(&self.tabs)
        .chain(&self.headers)
        .chain(&self.group_lines)
        .chain(&self.labels)
        .chain(self.keys.all())
        .chain(&self.conflict_lines)
        .chain(&self.dialog_targets)
        .chain(self.hints.iter().flatten())
        .chain(&self.rename_keys)
        .chain(&self.rename_texts)
        .flat_map(|line| line.layout.glyphs())
        .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
        .count();
        own + self.badge.request_glyphs(glyphs)
            + self.rename_field.request_glyphs(glyphs)
            + self
                .help
                .iter()
                .flatten()
                .map(|tip| tip.request_glyphs(glyphs))
                .sum::<usize>()
            + self.toolbar_editor.pending(glyphs)
            + self
                .pin_headings
                .iter()
                .chain(self.pin_names.iter().map(|(_, line)| line))
                .chain(self.pin_rows.iter().map(|(line, _)| line))
                .flat_map(|line| line.layout.glyphs())
                .filter(|glyph| matches!(glyphs.glyph(GlyphKey::of(glyph)), Glyph::Pending))
                .count()
            + self
                .views
                .iter()
                .map(|view| match view {
                    RowView::Toggle(_)
                    | RowView::Key
                    | RowView::Bind
                    | RowView::Note
                    | RowView::Preview
                    | RowView::Strip => 0,
                    RowView::Nav(nav) => [&nav.title, &nav.danger]
                        .into_iter()
                        .flat_map(|line| line.layout.glyphs())
                        .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
                        .count(),
                    RowView::Status(status) => {
                        status.badges.iter().map(|b| b.request_glyphs(glyphs)).sum()
                    }
                    RowView::Segmented(v) => v.request_glyphs(glyphs),
                    RowView::Action(v) => v.request_glyphs(glyphs),
                    RowView::SkinActions(v) => v.request_glyphs(glyphs),
                    RowView::Tile(v) => v.request_glyphs(glyphs),
                    RowView::Tablet(v) => v.pending(glyphs),
                    RowView::Slider(v) => v.request_glyphs(glyphs),
                    RowView::Dropdown(v) => v.request_glyphs(glyphs),
                })
                .sum::<usize>()
    }

    /// Draws the sprite strip's plate at `slot` (the layer's clip cuts what is out of the
    /// content area) and records where it is for [`Self::strip`].
    fn push_strip(
        &mut self,
        shapes: &mut ShapeBatch,
        white: AtlasRegion,
        layout: &SettingsLayout,
        row: usize,
        snapshot: &SettingsSnapshot,
        opacity: f32,
    ) -> Option<StripPlacement> {
        let (theme, scale) = (self.theme, layout.scale);
        let rect = layout.inner(usize::from(snapshot.slots[row]), STRIP_CELLS);
        let content = layout.content();
        let top = rect.y.max(content.y);
        let bottom = (rect.y + rect.height).min(content.y + content.height);
        if bottom <= top || rect.height <= 0.0 {
            return None;
        }
        let clipped = rect;
        // A short fade at the viewport edge keeps the scroll reveal and its reverse soft.
        let opacity = opacity * ((bottom - top) / (rect.height * 0.28)).clamp(0.0, 1.0);
        let hovered = Rect {
            y: top,
            height: bottom - top,
            ..rect
        }
        .contains(snapshot.pointer[0], snapshot.pointer[1]);
        draw(
            shapes,
            white,
            &clipped,
            faded(theme.bg[0], opacity),
            Look::Round,
            &theme,
            scale,
        );
        if hovered {
            let width = theme.focus_ring_width * scale;
            shapes.push_shape(&Shape {
                radius: theme.button_radius * scale,
                outline: width,
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [clipped.x, clipped.y],
                    [clipped.width, clipped.height],
                    faded(theme.control_accent, opacity),
                )
            });
        }
        Some(StripPlacement {
            row,
            rect,
            content,
            opacity,
            hovered,
        })
    }

    /// Where the sprite strip was drawn by the last [`Self::push`]; `None` when there is no
    /// strip row, it is out of view or hidden.
    pub fn strip(&self) -> Option<StripPlacement> {
        self.strip
    }

    /// Writes the screen at `pose` on a `width` × `height` window: rectangles into `shapes`
    /// (tinting `white`, an opaque white image) and texts into `text` (drawn with the MSDF
    /// shader). Allocation-free once warm and once the batches have room.
    ///
    /// Returns where the list's quads start and end in `shapes` and `text` ([`PanelLayers`]):
    /// the caller draws the list as a layer clipped to its viewport, and what lies over it
    /// (the scrollbar, an open list, the tooltips) as a layer of its own, over the rows' texts.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        width: f32,
        height: f32,
        snapshot: &SettingsSnapshot,
        pose: Pose,
        white: AtlasRegion,
        now_ns: u64,
    ) -> PanelLayers {
        self.push_with_strip(
            shapes,
            text,
            glyphs,
            width,
            height,
            snapshot,
            pose,
            white,
            now_ns,
            &mut |_, _| {},
        )
    }

    /// Draws app-owned artwork in the clipped list, including its outgoing page.
    #[allow(clippy::too_many_arguments)]
    pub fn push_with_strip(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        width: f32,
        height: f32,
        snapshot: &SettingsSnapshot,
        pose: Pose,
        white: AtlasRegion,
        now_ns: u64,
        artwork: &mut dyn FnMut(&mut ShapeBatch, &StripPlacement),
    ) -> PanelLayers {
        self.strip = None;
        let frame = Frame { width, height };
        if frame != self.frame {
            self.frame = frame;
            self.lay_out();
        }
        // The list rises into place when the panel opens: it was not drawn just before.
        let mut opened = false;
        if self
            .last_push_ns
            .is_none_or(|last| now_ns.saturating_sub(last) > WAVE_GAP_NS)
        {
            self.wave_start_ns = now_ns;
            self.last_page = snapshot.page;
            opened = true;
        }
        self.last_push_ns = Some(now_ns);
        // The key bindings page slides over the list, and back: the list as it was the frame
        // before fades out where it stands.
        if snapshot.page != self.last_page {
            self.last_page = snapshot.page;
            if let Some(ghost) = &mut self.ghost {
                ghost.clone_from(&self.prev);
            }
            // With the animations off the page is simply there.
            self.page_move = (self.theme.animations != Animations::Off)
                .then_some((now_ns, if snapshot.page { 1.0 } else { -1.0 }));
        }
        (*self.prev).clone_from(snapshot);
        if self.dynamic_seen != snapshot.dynamic_generation {
            self.dynamic_seen = snapshot.dynamic_generation;
            self.refresh_dynamic(&snapshot.dynamic_labels);
        }
        if let Some(value) = &mut self.value
            && value.seen != *snapshot.value_text
        {
            value.seen.clear();
            value.seen.push_str(&snapshot.value_text);
            let text = if value.seen.is_empty() {
                &value.fallback
            } else {
                &value.seen
            };
            if let Some(RowView::Action(button)) = self.views.get_mut(value.row) {
                button.set_label(text);
            }
        }
        if !Arc::ptr_eq(&self.conflicts_seen, &snapshot.key_conflicts) {
            self.conflicts_seen = Arc::clone(&snapshot.key_conflicts);
            self.refresh_conflicts();
        }
        self.note_results(snapshot, now_ns, opened);
        if self.marks_seen != snapshot.search {
            self.marks_seen = snapshot.search;
            self.compute_marks(&snapshot.search);
        }
        if snapshot.searching && self.counter_seen != snapshot.results {
            self.counter_seen = snapshot.results;
            if let Some(text) = self
                .results_texts
                .get(usize::from(snapshot.results))
                .or(self.results_texts.last())
            {
                self.counter.text.clear();
                self.counter.text.push_str(text);
                self.type_setter
                    .lay_out_face(&mut self.counter, self.theme.note_face(self.layout.scale));
            }
        }
        if self.search_seen != snapshot.search {
            self.search_seen = snapshot.search;
            self.search_type.observe(snapshot.search.as_str(), now_ns);
        }
        let search_face = Face {
            size: self.theme.settings_search_size * self.layout.scale,
            weight: self.type_setter.weight(),
            width: slam_text::NORMAL_WIDTH,
        };
        self.search
            .sync(&mut self.type_setter, search_face, snapshot.search.as_str());
        let mut layout = self
            .layout
            .shifted(pose.offset * width)
            .scrolled(snapshot.scroll);
        let (theme, opacity) = (self.theme, pose.opacity);
        // As the panel comes in its head and the section icons trail it, one after another.
        if self.wave_on && theme.settings_trail > 0.0 {
            let trail = |n: usize| {
                let start =
                    self.wave_start_ns + n as u64 * Theme::ns(theme.settings_trail_stagger_ms);
                let t = progress(start, now_ns, Theme::ns(theme.settings_panel_ms));
                (1.0 - ease_swift(t)) * theme.settings_trail * layout.scale
            };
            let head = [trail(1), trail(3), trail(5)];
            for (n, tab) in layout.tabs.iter_mut().enumerate() {
                tab.x -= trail(n);
            }
            layout.title.x -= head[0];
            layout.subtitle.x -= head[1];
            layout.search_box.x -= head[2];
        }
        let scale = layout.scale;
        let pad = theme.widget_pad * scale;

        // The strip of section icons, under the tabs.
        draw(
            shapes,
            white,
            &layout.strip,
            faded(theme.bg[0], opacity * STRIP_OPACITY),
            Look::Plain,
            &theme,
            scale,
        );
        // The pinned head: title, subtitle and the search box; on the key bindings page the
        // back button, the page's title and the path to it.
        let page = snapshot.page;
        // The head's texts follow the page (the title, its path, the search's hint); while a
        // page comes or goes the old ones fade out and slide away as the new ones come in.
        let lines_of = |page: bool, section: usize| -> [&Line; 3] {
            if page {
                let [title, subtitle, placeholder] = &self.keys.pages[super::page_index(section)];
                [title, subtitle, placeholder]
            } else {
                [&self.title, &self.subtitle, &self.placeholder]
            }
        };
        let new_lines = lines_of(page, snapshot.page_section);
        let old_lines = self
            .ghost
            .as_ref()
            .map(|g| lines_of(g.page, g.page_section));
        // How far the change is (0 to 1) and which way it goes.
        let head_move = self.page_move.map(|(start, direction)| {
            let t = progress(start, now_ns, Theme::ns(theme.settings_page_ms));
            (ease_out_cubic(t), direction)
        });
        let head_slide = 10.0 * scale;
        // Draws the texts `which` (0 title, 1 path, 2 the search's hint) of both sets.
        let push_head = |text: &mut SpriteBatch,
                         glyphs: &mut GlyphCache,
                         which: usize,
                         rect: &Rect,
                         dx: f32,
                         colour: Color| {
            let sets: [(Option<[&Line; 3]>, f32, f32); 2] = match head_move {
                Some((t, direction)) => [
                    (Some(new_lines), t, direction * (1.0 - t) * head_slide),
                    (old_lines, 1.0 - t, -direction * t * head_slide),
                ],
                None => [(Some(new_lines), 1.0, 0.0), (None, 0.0, 0.0)],
            };
            for (set, alpha, slide) in sets {
                let Some(set) = set else {
                    continue;
                };
                if alpha <= 0.0 {
                    continue;
                }
                let first = text.len();
                push_left(
                    text,
                    set[which],
                    rect,
                    dx,
                    faded(colour, opacity * alpha),
                    glyphs,
                    &theme,
                );
                if slide != 0.0 {
                    let by = Affine::about([0.0; 2], 1.0, 0.0, [slide, 0.0]);
                    text.transform_from(first, &by, [1.0; 4]);
                }
            }
        };
        let shift = if page {
            let back = layout.back_button();
            let hover = back.contains(snapshot.pointer[0], snapshot.pointer[1]);
            let look = Look::Round;
            let fill = if hover {
                theme.button_hover_fill
            } else {
                theme.button_fill
            };
            draw(
                shapes,
                white,
                &back,
                faded(fill, opacity),
                look,
                &theme,
                scale,
            );
            icons::push_icon(
                text,
                glyphs,
                &back,
                0.5,
                faded(theme.text, opacity),
                icons::Icon::ChevronLeft,
                &theme,
            );
            back.width + pad
        } else {
            0.0
        };
        let shifted = |rect: Rect| Rect {
            x: rect.x + shift,
            width: (rect.width - shift).max(0.0),
            ..rect
        };
        push_head(text, glyphs, 0, &shifted(layout.title), 0.0, theme.text);
        push_head(
            text,
            glyphs,
            1,
            &shifted(layout.subtitle),
            0.0,
            theme.disabled_text,
        );
        let search = layout.search();
        let field = faded(theme.button_fill, opacity);
        draw(
            shapes,
            white,
            &search,
            field,
            Look::Radius(SETTINGS_TILE_RADIUS),
            &theme,
            layout.scale,
        );
        // The magnifier at the field's left; the text starts after it.
        let em = search.height * SEARCH_ICON;
        // The drawing starts a seventh of the em in; its left edge sits one pad from the box.
        let glass = Rect {
            x: search.x + pad - em * 0.117 - (search.height - em) / 2.0,
            width: search.height,
            ..search
        };
        icons::push_icon(
            text,
            glyphs,
            &glass,
            SEARCH_ICON,
            faded(theme.disabled_text, opacity),
            icons::Icon::Search,
            &theme,
        );
        let text_pad = pad + em * SEARCH_ICON_INK + SEARCH_GAP * scale;
        if snapshot.search.is_empty() {
            push_head(text, glyphs, 2, &search, text_pad, theme.disabled_text);
        }
        // The text shows through a window that stops before the counter and the clear
        // button; it scrolls to the caret, and a selection is a band behind it. The newest
        // character slides in while the text fits (ADR-0167).
        let window = layout.search_text();
        let type_pose = self.search_type.pose(now_ns, &theme, layout.scale);
        let fits = self.search.stops().width() <= window.width;
        let caret_alpha = self
            .search_type
            .caret_alpha(now_ns, &theme, !snapshot.search.is_empty());
        let line_y = search.y + (search.height - self.search.line.layout.height()) / 2.0;
        if fits && !snapshot.search.is_empty() && type_pose != crate::typing::TypePose::SETTLED {
            // The selection band and the caret, then the text with its pose.
            self.search.push(
                shapes,
                text,
                glyphs,
                white,
                &theme,
                &window,
                line_y,
                snapshot.search_scroll,
                &snapshot.search_sel,
                Color::TRANSPARENT,
                Some(caret_alpha),
                opacity,
                layout.scale,
            );
            let line = &self.search.line;
            crate::text::push_text_styled(
                text,
                &line.layout,
                [window.x - snapshot.search_scroll, line_y],
                faded(theme.text, opacity),
                glyphs,
                &theme,
                crate::typing::styler(&line.layout, faded(theme.text, opacity), type_pose),
            );
        } else {
            self.search.push(
                shapes,
                text,
                glyphs,
                white,
                &theme,
                &window,
                line_y,
                snapshot.search_scroll,
                &snapshot.search_sel,
                faded(theme.text, opacity),
                Some(caret_alpha),
                opacity,
                layout.scale,
            );
        }
        let pointer = snapshot.pointer;
        if snapshot.searching {
            // The field takes an accent outline while a query is typed; the counter and the
            // clear button sit at its right end.
            let outline = theme.focus_ring_width * scale;
            shapes.push_shape(&slam_render::shape::Shape {
                radius: SETTINGS_TILE_RADIUS * scale,
                outline,
                ..slam_render::shape::Shape::new(
                    white.texture,
                    white.uv,
                    [search.x, search.y],
                    [search.width, search.height],
                    faded(theme.accent, opacity),
                )
            });
            let clear = layout.search_clear();
            let hover = clear.contains(pointer[0], pointer[1]);
            let ink = if hover {
                theme.text
            } else {
                theme.disabled_text
            };
            push_left(
                text,
                &self.clear_mark,
                &Rect {
                    x: clear.x + (clear.width - self.clear_mark.layout.width()) / 2.0 - pad,
                    ..clear
                },
                pad,
                faded(ink, opacity),
                glyphs,
                &theme,
            );
            let counter = Rect {
                x: clear.x - self.counter.layout.width() - pad,
                width: self.counter.layout.width(),
                ..search
            };
            push_left(
                text,
                &self.counter,
                &counter,
                0.0,
                faded(theme.disabled_text, opacity),
                glyphs,
                &theme,
            );
            // (The key hints that stood under the search box are gone: they lay over the
            // results.)
        }
        let mut hovered = None;
        let mut marker = None;
        let fade = (theme.settings_tab_fade_ms.max(0.0) * 1.0e6) as u64;
        for i in 0..self.tabs.len().min(MAX_SECTIONS) {
            // The icon alone, brightening when pointed at, a plate and a thin accent bar at
            // the strip's edge for the section at the top (ADR-0173, ADR-0210).
            let rect = layout.tabs[i];
            let hover = rect.contains(pointer[0], pointer[1]);
            if hover {
                hovered = Some(i);
            }
            let current = i == snapshot.section;
            let (lit, bar) = (
                f32::from(u8::from(hover || current)),
                f32::from(u8::from(current)),
            );
            if !self.tabs_ready {
                self.tab_lit[i] = Towards::rest(lit, now_ns);
                self.tab_bar[i] = Towards::rest(bar, now_ns);
            }
            self.tab_lit[i].aim(lit, now_ns, fade, ease_out_cubic);
            self.tab_bar[i].aim(bar, now_ns, fade, ease_out_cubic);
            let lit = self.tab_lit[i].at(now_ns, fade, ease_out_cubic);
            let bar = self.tab_bar[i].at(now_ns, fade, ease_out_cubic);
            if bar > 0.0 {
                draw(
                    shapes,
                    white,
                    &rect,
                    faded(theme.bg[3], opacity * bar),
                    Look::Round,
                    &theme,
                    scale,
                );
            }
            if current {
                // Where the accent marker goes, in the strip's own space.
                marker = Some(Rect {
                    x: 0.0,
                    y: rect.y + rect.height * 0.2,
                    width: theme.settings_tab_bar_width * scale,
                    height: rect.height * 0.6,
                });
            }
            let mut alpha =
                theme.settings_tab_idle_alpha + (1.0 - theme.settings_tab_idle_alpha) * lit;
            let count = snapshot.section_counts[i];
            if snapshot.searching && count == 0 {
                // No results here: dimmed, and a click does nothing.
                alpha *= EMPTY_TAB_ALPHA;
            }
            icons::push_icon(
                text,
                glyphs,
                &rect,
                theme.settings_tab_icon_share,
                faded(theme.text, opacity * alpha),
                icons::icon(i),
                &theme,
            );
            // The number of results of the section, on a small plate at the icon's corner:
            // it pops in, bumps when the number changes and fades out with the search.
            let wanted = f32::from(u8::from(snapshot.searching && count > 0));
            let pop_ns = Theme::ns(theme.settings_badge_ms);
            if !self.tabs_ready {
                self.badge_show[i] = Towards::rest(wanted, now_ns);
            }
            if wanted > 0.0 {
                if self.badge_count[i] != count && self.badge_count[i] != 0 && self.tabs_ready {
                    self.badge_bump_ns[i] = now_ns;
                }
                self.badge_count[i] = count;
            }
            self.badge_show[i].aim(wanted, now_ns, pop_ns, linear);
            let shown = self.badge_show[i].at(now_ns, pop_ns, linear);
            if shown > 0.0 && self.badge_count[i] > 0 {
                let line = &self.count_lines[usize::from(self.badge_count[i]).min(MAX_COUNT) - 1];
                let height = line.layout.height();
                let width = (line.layout.width() + 0.6 * height).max(height);
                let plate = Rect {
                    x: rect.x + rect.width - width * 0.8,
                    y: rect.y + rect.height * 0.08,
                    width,
                    height,
                };
                let bump = progress(self.badge_bump_ns[i], now_ns, pop_ns);
                let bumped = if self.badge_bump_ns[i] == u64::MAX || bump >= 1.0 {
                    1.0
                } else {
                    1.0 + theme.settings_badge_bump * (bump * std::f32::consts::PI).sin()
                };
                let from = theme.settings_badge_from;
                let size = (from + (1.0 - from) * ease_out_back(shown)) * bumped;
                let alpha = ease_out_cubic(shown);
                let first = (shapes.len(), text.len());
                draw(
                    shapes,
                    white,
                    &plate,
                    faded(theme.highlight, opacity * alpha),
                    Look::Pill,
                    &theme,
                    scale,
                );
                push_left(
                    text,
                    line,
                    &plate,
                    (width - line.layout.width()) / 2.0,
                    faded(theme.bg[0], opacity * alpha),
                    glyphs,
                    &theme,
                );
                if (size - 1.0).abs() > 1e-4 {
                    let map = Affine::about(plate.centre(), size, 0.0, [0.0; 2]);
                    shapes.transform_from(first.0, &map, [1.0; 4]);
                    text.transform_from(first.1, &map, [1.0; 4]);
                }
            }
        }
        self.tabs_ready = true;
        if let Some(target) = marker {
            // The marker slides from icon to icon (the tab fade's time); the first one stands.
            let at = self
                .tab_marker
                .follow(target, now_ns, Theme::ns(theme.settings_tab_fade_ms));
            let mark = Rect {
                x: layout.strip.x,
                ..at
            };
            draw(
                shapes,
                white,
                &mark,
                faded(theme.accent, opacity),
                Look::Pill,
                &theme,
                scale,
            );
        }
        // The name of the hovered section, in a plate beside its tab, and the popup of a
        // help mark are drawn last: the caller draws the rest first, then the shapes and
        // texts from the returned split on, so they cover the list's texts.
        let tip = hovered.filter(|_| snapshot.conflict.is_none()).map(|i| {
            let tab = layout.tabs[i];
            (
                i,
                Rect {
                    x: tab.x + tab.width + pad,
                    y: tab.y,
                    width: self.tabs[i].layout.width() + 2.0 * pad,
                    height: tab.height,
                },
            )
        });

        if let Some(conflict) = snapshot.conflict {
            self.prepare_dialog_key(conflict.key);
            self.push_conflict(shapes, text, glyphs, &layout, &conflict, opacity, white);
            // The dialog has no list: both layers are empty and sit at the end.
            let end = (shapes.len() as u32, text.len() as u32);
            return PanelLayers {
                list: end,
                over: end,
                clip: Rect::default(),
            };
        }
        let list_from = (shapes.len() as u32, text.len() as u32);

        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width,
            height,
        };
        let mut slide = 0.0;
        let mut fade_in = 1.0;
        if let Some((start, direction)) = self.page_move {
            let t = progress(start, now_ns, Theme::ns(theme.settings_page_ms));
            if t >= 1.0 {
                self.page_move = None;
            } else {
                // The list that was out slides away and fades; the new one comes from the other
                // side.
                let eased = ease_out_cubic(t);
                let distance = PAGE_SHIFT * layout.content().width;
                let (first_shape, first_text) = (shapes.len(), text.len());
                if let Some(ghost) = self.ghost.take() {
                    // The outgoing list stays where it was scrolled to, whatever the new one
                    // (the page, or the list again) starts at.
                    let held = layout.scrolled(ghost.scroll);
                    self.push_list(
                        shapes, text, glyphs, white, &held, &ghost, opacity, now_ns, true, &screen,
                        artwork,
                    );
                    self.ghost = Some(ghost);
                }
                let away = Affine::about([0.0; 2], 1.0, 0.0, [-direction * distance * eased, 0.0]);
                let fade = [1.0, 1.0, 1.0, 1.0 - eased];
                shapes.transform_from(first_shape, &away, fade);
                text.transform_from(first_text, &away, fade);
                slide = direction * distance * (1.0 - eased);
                fade_in = eased;
            }
        }
        let (first_shape, first_text) = (shapes.len(), text.len());
        let out = self.push_list(
            shapes, text, glyphs, white, &layout, snapshot, opacity, now_ns, false, &screen,
            artwork,
        );
        if fade_in < 1.0 {
            let coming = Affine::about([0.0; 2], 1.0, 0.0, [slide, 0.0]);
            shapes.transform_from(first_shape, &coming, [1.0, 1.0, 1.0, fade_in]);
            text.transform_from(first_text, &coming, [1.0, 1.0, 1.0, fade_in]);
        }
        let (open_row, help_tip) = (out.open_row, out.help_tip);
        // What follows is drawn unclipped, over the list.
        let over = (shapes.len() as u32, text.len() as u32);
        let content = layout.content();
        let clip = Rect {
            // Include the reset pills in the right gutter. The width is measured on the
            // panel at rest so its right edge slides with the list.
            width: (layout.width() - self.layout.content().x).max(content.width),
            ..content
        };
        // Start the fade at the search field and continue it across the gutter into the list.
        let search_bottom = layout.search().y + layout.search().height;
        let scrolled = (snapshot.scroll / SHADOW_SCROLL_CELLS).clamp(0.0, 1.0);
        let open = (1.0 + pose.offset).clamp(0.0, 1.0);
        let alpha = (theme.shadow_alpha * theme.shadow).min(0.95) * scrolled * opacity * open;
        if theme.effects && alpha > 0.0 {
            let depth = (SHADOW_DEPTH_CELLS * layout.cell()).min(clip.height)
                + (clip.y - search_bottom).max(0.0);
            shapes.push_shape(&Shape {
                gradient: Some(Gradient::Vertical(faded(theme.bg[0], 0.0))),
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [clip.x, search_bottom],
                    [clip.width, depth],
                    faded(theme.bg[0], alpha),
                )
            });
        }
        // The scrollbar over the rows, under an open list.
        let bar = Scrollbar::new(
            layout.scrollbar_track(),
            snapshot.scroll_lines,
            snapshot.scroll_view,
            theme.scrollbar_min_thumb * scale,
        );
        self.bar_look.push(
            shapes,
            white,
            &bar,
            snapshot.scroll,
            snapshot.pointer,
            snapshot.scrollbar_held,
            opacity,
            &theme,
            scale,
            now_ns,
        );
        if let Some(i) = open_row
            && let (RowView::Dropdown(view), RowWidget::Dropdown(dropdown)) =
                (&mut self.views[i], &snapshot.widgets[i])
        {
            let bounds = layout.dropdown_at_g(
                usize::from(snapshot.slots[i]),
                dropdown.count(),
                snapshot.grow[i],
            );
            view.set_theme(&self.theme);
            if let Some((row, (labels, sources))) = &snapshot.picker_texts
                && *row == i
            {
                view.set_picker_texts(labels, sources);
            }
            view.set_picker_unit(layout.picker_unit());
            view.set_picker_frame(
                snapshot
                    .picker
                    .filter(|(row, _)| *row == i)
                    .map(|(_, frame)| frame),
            );
            view.push(
                shapes, text, glyphs, dropdown, &bounds, opacity, white, now_ns,
            );
            // The skin preview's sprites are drawn later, over this layer: they give way.
            if let Some(strip) = &self.strip {
                let list = bounds.list();
                let r = strip.rect;
                if r.x < list.x + list.width
                    && list.x < r.x + r.width
                    && r.y < list.y + list.height
                    && list.y < r.y + r.height
                {
                    self.strip = None;
                }
            }
        }
        if let Some((i, rect)) = tip {
            draw(
                shapes,
                white,
                &rect,
                faded(theme.widget_popup_fill, opacity),
                Look::Round,
                &theme,
                scale,
            );
            push_left(
                text,
                &self.tabs[i],
                &rect,
                pad,
                faded(theme.text, opacity),
                glyphs,
                &theme,
            );
        }
        // The help popup fades and rises in, and fades out where it was (theme durations).
        let fade_ns = Theme::ns(theme.tooltip_fade_ms);
        if help_tip.is_some() {
            self.help_last = help_tip;
        }
        self.help_fade.aim(
            f32::from(u8::from(help_tip.is_some())),
            now_ns,
            fade_ns,
            ease_out_cubic,
        );
        let fade = self.help_fade.at(now_ns, fade_ns, ease_out_cubic);
        if fade > 0.0
            && let Some((i, mark, row_opacity)) = self.help_last
            && let Some(tip) = self.help[i].as_mut()
        {
            let size = tip.popup_size(scale);
            let mut at = TooltipLayout::new(mark.x, mark.y, size, &screen, &theme, scale);
            at.popup.y += (1.0 - fade) * 6.0 * scale;
            tip.push_popup(shapes, text, glyphs, &at, row_opacity * fade, white);
        }
        PanelLayers {
            list: list_from,
            over,
            clip,
        }
    }

    fn pin_press(snapshot: &SettingsSnapshot, now: u64, theme: &Theme) -> Option<(usize, f32)> {
        let (row, since) = snapshot.pin_feedback?;
        if theme.animations != Animations::Full {
            return None;
        }
        let t = progress(since, now, Theme::ns(theme.control_slide_ms * 1.5));
        if t >= 1.0 {
            return None;
        }
        let wave = if t < 0.34 {
            (t / 0.34).min(1.0)
        } else {
            1.0 - ease_out_back((t - 0.34) / 0.66)
        };
        Some((row, 1.0 - 0.07 * wave))
    }

    /// The list: section headers, cards and rows of `snapshot` as `layout` places them.
    /// `ghost`: the list that a page transition fades out, drawn as it was and without
    /// touching what the live list animates. Returns what is drawn over the rows' texts.
    #[allow(clippy::too_many_arguments)]
    fn push_list(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        white: AtlasRegion,
        layout: &SettingsLayout,
        snapshot: &SettingsSnapshot,
        opacity: f32,
        now_ns: u64,
        ghost: bool,
        screen: &Rect,
        artwork: &mut dyn FnMut(&mut ShapeBatch, &StripPlacement),
    ) -> ListLayers {
        let content = layout.content();
        let theme = self.theme;
        let scale = layout.scale;
        let pad = theme.widget_pad * scale;
        let pointer = snapshot.pointer;
        // The groups rise into place and fade in one after another as the panel opens
        // ([`Theme::settings_wave_ms`]); a live list only.
        // The panel brings the list in first: the wave starts once a good part of it shows.
        let wave_start = self.wave_start_ns + Theme::ns(theme.settings_panel_ms) / 4;
        let wave_on = self.wave_on && theme.animations != Animations::Off;
        let wave_ns = Theme::ns(theme.settings_wave_ms);
        let stagger = Theme::ns(theme.settings_wave_stagger_ms);
        let rise = theme.settings_wave_rise * scale;
        // Rows that came into a search's results fade in and rise, shortly.
        let row_in = self.row_in_ns;
        let results_ns = Theme::ns(theme.settings_results_ms);
        let results_rise = theme.settings_results_rise * scale;
        let arrive = |row: usize| -> (f32, f32) {
            if ghost || theme.animations == Animations::Off || row_in[row] == u64::MAX {
                return (0.0, 1.0);
            }
            let t = progress(row_in[row], now_ns, results_ns);
            ((1.0 - ease_out_cubic(t)) * results_rise, ease_out_cubic(t))
        };
        let wave = |n: usize| -> (f32, f32) {
            if ghost || !wave_on {
                return (0.0, 1.0);
            }
            let t = progress(
                wave_start + n.min(WAVE_GROUPS) as u64 * stagger,
                now_ns,
                wave_ns,
            );
            // A light spring overshoot of the rise in the full mode only.
            let dy = if rise > 0.0 {
                (1.0 - ease_out_back(t)) * rise
            } else {
                0.0
            };
            (dy, ease_out_cubic(t))
        };
        // The open list is drawn last, in a layer of its own over the rows' texts, so what it
        // lies over stays drawn and shows through its shadow.
        let mut open_row = None;
        let mut help_tip = None;
        let mut any = false;
        let cell = layout.cell();
        let dot_ns = Theme::ns(theme.changed_dot_ms);
        // The reset pill slides out of the card's edge on the row it comes to while the
        // pointer is on the row (or the keys have it), and back where it was.
        let slide_ns = Theme::ns(theme.control_slide_ms);
        let reset_alpha = if ghost {
            0.0
        } else {
            if snapshot.reset_row.is_some() && snapshot.reset_row != self.reset_last {
                self.reset_fade = Towards::rest(0.0, now_ns);
            }
            if snapshot.reset_row.is_some() {
                self.reset_last = snapshot.reset_row;
            }
            let out = snapshot.reset_row.is_some() && snapshot.reset_open;
            self.reset_fade
                .aim(f32::from(u8::from(out)), now_ns, slide_ns, ease_out_quint);
            self.reset_fade.at(now_ns, slide_ns, ease_out_quint)
        };
        // The rise starts with the first group in view and goes down the list: each group's
        // place in that order, 0 for those out of view.
        let ranks = self.wave_ranks(snapshot, layout);
        // Section headers: the accent square with the section's icon, then its name.
        for (section, header) in snapshot.headers.iter().enumerate().take(self.headers.len()) {
            let Some(slot) = header.map(usize::from) else {
                continue;
            };
            // The heading rises and fades in with the first card under it.
            let first_card = in_order(snapshot, self.meta.len())
                .filter(|i| !snapshot.hidden[*i] && snapshot.edges[*i] & EDGE_FIRST != 0)
                .enumerate()
                .filter(|(_, i)| usize::from(snapshot.slots[*i]) > slot)
                .min_by_key(|(_, i)| snapshot.slots[*i])
                .map_or(0, |(n, _)| n);
            let (dy, alpha) = wave(ranks[first_card.min(MAX_ROWS - 1)].into());
            let layout = &layout.lifted(dy);
            let opacity = opacity * alpha;
            if snapshot.searching || !layout.touches(slot, SECTION_HEAD_CELLS) {
                continue;
            }
            let rect = layout.section_header(slot);
            let side = theme.settings_section_icon * scale;
            let square = Rect {
                x: rect.x + layout.card_pad(),
                y: rect.y + (rect.height - side) / 2.0,
                width: side,
                height: side,
            };
            draw(
                shapes,
                white,
                &square,
                faded(theme.accent, opacity),
                Look::Round,
                &theme,
                scale,
            );
            icons::push_icon(
                text,
                glyphs,
                &square,
                ICON_SHARE,
                faded(theme.text, opacity),
                icons::icon(section),
                &theme,
            );
            let name = Rect {
                x: square.x + side + pad,
                ..rect
            };
            push_left(
                text,
                &self.headers[section],
                &name,
                0.0,
                faded(theme.text, opacity),
                glyphs,
                &theme,
            );
        }
        // The cards, under the rows: one per group of the rows shown, with its title. A card
        // partly out of the list is drawn whole and cut by the layer's clip.
        self.animate_folds(snapshot, layout.cell(), now_ns);
        let mut first = None;
        let mut first_row = 0;
        // The groups counted in the order they stand in the list.
        let mut card_n = 0_usize;
        // The rise starts with the first group in view and goes down the list: each group's
        // place in that order, 0 for those out of view.
        for i in in_order(snapshot, self.meta.len()) {
            any |= !snapshot.hidden[i];
            if snapshot.hidden[i] {
                continue;
            }
            let slot = usize::from(snapshot.slots[i]);
            let edges = snapshot.edges[i];
            if edges & EDGE_FIRST != 0 {
                first = Some(slot);
                first_row = i;
            }
            if edges & EDGE_LAST == 0 {
                continue;
            }
            let Some(first) = first.take() else {
                continue;
            };
            let cells = view_cells(
                &self.views[i],
                self.hint_shown(snapshot, i),
                snapshot.short_hint[i],
            ) + snapshot.grow[i].total()
                + rate_extra(snapshot, i);
            let (dy, alpha) = wave(ranks[card_n.min(MAX_ROWS - 1)].into());
            card_n += 1;
            // A card of results that are all new arrives with them.
            let (arrive_dy, arrive_alpha) = if arrive(first_row).1 < 1.0 && arrive(i).1 < 1.0 {
                arrive(first_row)
            } else {
                (0.0, 1.0)
            };
            let (shift_first, shift_last) = (self.shift[first_row], self.shift[i]);
            let layout = &layout.lifted(dy + arrive_dy + shift_first);
            let opacity = opacity * alpha * arrive_alpha;
            // A card wholly outside the list is left out.
            let mut card = layout.card_with(first, snapshot.heads[first_row], slot, cells);
            // An accordion opening or closing inside the card grows or shrinks it.
            card.height = (card.height + shift_last - shift_first).max(0.0);
            if card.y + card.height <= content.y || card.y >= content.y + content.height {
                continue;
            }
            // The unsaved bar is a card of its own look.
            if matches!(&self.views[first_row], RowView::Tablet(t) if t.kind == TabletKind::Unsaved)
            {
                continue;
            }
            draw(
                shapes,
                white,
                &card,
                faded(theme.bg[1], opacity),
                Look::Radius(SETTINGS_CARD_RADIUS),
                &theme,
                scale,
            );
            let title = layout.group_title(first);
            // A card of filters says how many are on, at its title's right end.
            if let RowView::Tablet(t) = &self.views[first_row]
                && t.kind == TabletKind::Filter
                && !snapshot.searching
            {
                let counter = &t.lines[2];
                push_left(
                    text,
                    counter,
                    &title,
                    title.width - counter.layout.width(),
                    faded(theme.disabled_text, opacity),
                    glyphs,
                    &theme,
                );
            }
            let titles = if snapshot.searching {
                &self.path_lines
            } else {
                &self.group_lines
            };
            if let Some(line) = titles.get(usize::from(snapshot.groups[i])) {
                push_left(
                    text,
                    line,
                    &title,
                    0.0,
                    faded(theme.disabled_text, opacity),
                    glyphs,
                    &theme,
                );
                // A group of actions with two plates names the columns on its title line.
                if snapshot.columns[first_row] == 2 {
                    for (column, name) in [(2, &self.keys.primary), (1, &self.keys.alternative)] {
                        let plate = layout.plate(first, column);
                        let over = Rect {
                            x: plate.x,
                            width: plate.width,
                            ..title
                        };
                        self.push_centred(
                            text,
                            glyphs,
                            name,
                            &over,
                            faded(theme.disabled_text, opacity),
                        );
                    }
                }
            }
        }
        self.indicator_drawn = false;
        let band = if ghost {
            RowBand {
                show: false,
                keys: 0.0,
                fade: 0.0,
            }
        } else {
            self.row_band(snapshot, layout, now_ns)
        };
        let mut row_card = 0_usize;
        let press = Self::pin_press(snapshot, now_ns, &theme).filter(|_| !ghost);
        let mut pressed_text = None;
        for i in in_order(snapshot, self.meta.len()) {
            apply_pin_feedback(shapes, text, pressed_text.take());
            let slot = usize::from(snapshot.slots[i]);
            if snapshot.hidden[i] {
                continue;
            }
            if snapshot.edges[i] & EDGE_FIRST != 0 {
                row_card += 1;
            }
            let (dy, alpha) = wave(ranks[row_card.saturating_sub(1).min(MAX_ROWS - 1)].into());
            let (arrive_dy, arrive_alpha) = arrive(i);
            let layout = &layout.lifted(dy + arrive_dy + self.shift[i]);
            let opacity = opacity * alpha * arrive_alpha;
            // The open sound's header and settings stand on one plate. Drawn before the
            // header is culled: its settings may still be in view.
            if let RowView::Tablet(t) = &self.views[i]
                && t.play
                && snapshot.subs[i] == 1
                && snapshot.fold[i] > 0
            {
                let open = t
                    .expand
                    .at(now_ns, Theme::ns(theme.row_fade_ms), ease_out_cubic);
                push_sound_plate(
                    shapes,
                    white,
                    &theme,
                    layout,
                    slot,
                    f32::from(snapshot.fold[i]) * open,
                    opacity * open,
                );
            }
            let (first_guest, guests) = snapshot.guests;
            let guest = (first_guest..first_guest + guests).contains(&(i as u16));
            let nested = guest.then(|| layout.nested());
            let layout = nested.as_ref().unwrap_or(layout);
            let hinted = self.hint_shown(snapshot, i);
            let grow = snapshot.grow[i];
            let renaming = snapshot.rename.is_some_and(|r| r.row == i);
            let cells = view_cells(&self.views[i], hinted, snapshot.short_hint[i])
                + grow.total()
                + rate_extra(snapshot, i)
                + if renaming {
                    rename_cells(snapshot.rename_error.is_some())
                } else {
                    0
                };
            if matches!(self.views[i], RowView::Preview) {
                // The preview spans several lines and shows as soon as any of them is in the
                // content area, not only when its first line is.
                if preview_share(layout, slot) > 0.0 {
                    let rect = Rect {
                        height: (PREVIEW_LINES as f32 * f32::from(NOTE_CELLS) * cell).max(0.0),
                        ..layout.inner(slot, NOTE_CELLS)
                    };
                    push_preview(
                        shapes,
                        white,
                        &rect,
                        &snapshot.preview,
                        &theme,
                        scale,
                        opacity,
                    );
                }
                continue;
            }
            if matches!(self.views[i], RowView::Strip) {
                if layout.touches(slot, cells) {
                    if let Some((_, editor)) = snapshot.toolbar_editor.filter(|(row, _)| *row == i)
                    {
                        let rect = layout.inner(slot, cells);
                        draw(
                            shapes,
                            white,
                            &rect,
                            faded(theme.bg[0], opacity),
                            Look::Round,
                            &theme,
                            scale,
                        );
                        let order = editor.order.unwrap_or_else(|| {
                            crate::toolbar::ToolbarOrder::new([], usize::from(editor.count))
                        });
                        let bounds = crate::toolbar::EditorLayout::new(
                            rect,
                            layout.content(),
                            screen.height,
                            &theme,
                            &order,
                            usize::from(editor.count),
                        )
                        .with_positions(editor.positions, editor.factor);
                        let label = editor
                            .selected
                            .and_then(|pin| self.labels.get(usize::from(editor.pins[pin])));
                        self.toolbar_editor.push(
                            shapes,
                            text,
                            glyphs,
                            &editor,
                            label,
                            &bounds,
                            &theme,
                            opacity,
                            (!ghost).then_some(snapshot.pointer),
                            white,
                            now_ns,
                        );
                    } else if let Some(strip) =
                        self.push_strip(shapes, white, layout, i, snapshot, opacity)
                    {
                        artwork(shapes, &strip);
                        if !ghost {
                            self.strip = Some(strip);
                        }
                    }
                }
                continue;
            }
            if !layout.touches(slot, cells) {
                continue;
            }
            if let Some((row, size)) = press
                && row == i
            {
                let centre = layout.inner(slot, cells).centre();
                pressed_text = Some((
                    (shapes.len(), text.len()),
                    Affine::about(centre, size, 0.0, [0.0; 2]),
                ));
            }
            // The settings of an open filter are rows like any: they fade in with it.
            let opacity = if snapshot.subs[i] == 2 {
                let open = self.filter_open(snapshot, i, now_ns);
                opacity * open
            } else {
                opacity
            };
            if let RowView::Tablet(view) = &mut self.views[i] {
                if view.play {
                    let changed = f32::from(u8::from(snapshot.changed[i]));
                    view.dot = if ghost {
                        changed
                    } else {
                        self.dots[i].aim(changed, now_ns, dot_ns, ease_out_cubic);
                        self.dots[i].at(now_ns, dot_ns, ease_out_cubic)
                    };
                }
                let opacity = if view.kind == TabletKind::Unsaved {
                    opacity
                        * view
                            .expand
                            .at(now_ns, Theme::ns(theme.row_fade_ms), ease_out_cubic)
                } else {
                    opacity
                };
                let mut paint = Paint {
                    shapes,
                    text,
                    glyphs,
                    white,
                    theme: &theme,
                    scale,
                    opacity,
                    pointer,
                    now_ns,
                    focused: i == snapshot.focus && snapshot.keyboard_focus,
                };
                view.push(
                    &mut paint,
                    &mut self.type_setter,
                    layout,
                    slot,
                    &snapshot.widgets[i],
                    snapshot.chip_box[i],
                );
                continue;
            }
            let boxes = self.row_boxes(layout, i, slot, hinted, snapshot.short_hint[i], grow);
            if matches!(self.views[i], RowView::Note) {
                // The whole line, left-aligned; there is no theme token for a warning.
                push_left(
                    text,
                    &self.labels[i],
                    &boxes.inner,
                    0.0,
                    faded(theme.disabled_text, opacity),
                    glyphs,
                    &theme,
                );
                continue;
            }
            if let RowView::Status(status) = &mut self.views[i] {
                // The line at the left, the badge at the right end, centred on the line.
                push_left(
                    text,
                    &self.labels[i],
                    &boxes.inner,
                    0.0,
                    faded(theme.text, opacity),
                    glyphs,
                    &theme,
                );
                let RowWidget::Status(shown) = snapshot.widgets[i] else {
                    continue;
                };
                status.push(
                    shapes,
                    text,
                    glyphs,
                    &boxes.inner,
                    shown,
                    &theme,
                    scale,
                    opacity,
                    white,
                    now_ns,
                );
                continue;
            }
            if matches!(self.views[i], RowView::Bind) {
                // The line holding the focus (its plates are one stop) takes the mark.
                let focus = snapshot.focus;
                let line_focus = focus < snapshot.len
                    && !snapshot.hidden[focus]
                    && snapshot.slots[focus] == snapshot.slots[i];
                let mark = (line_focus && snapshot.columns[i] != 1).then(|| {
                    let row = layout.row_cells(slot, TOGGLE_CELLS);
                    self.animated(row, snapshot.scroll * cell, now_ns)
                });
                self.push_bind(
                    shapes, text, glyphs, layout, snapshot, i, mark, opacity, white, now_ns,
                );
                continue;
            }
            if matches!(self.views[i], RowView::Nav(_)) {
                self.push_nav(shapes, text, glyphs, layout, snapshot, i, opacity, white);
                continue;
            }
            let focused = i == snapshot.focus && snapshot.keyboard_focus;
            let hover_at = ButtonInput::PointerMove {
                x: pointer[0],
                y: pointer[1],
            };
            match &mut self.views[i] {
                RowView::Action(view) => {
                    // A big button: no name above it, its own focus ring and hold bar.
                    let bounds = ButtonLayout::new(layout.button_g(slot, grow), scale);
                    let mut state = match &snapshot.widgets[i] {
                        RowWidget::Hold(held) => *held,
                        RowWidget::Primary => Button::new(ButtonKind::Primary),
                        _ => Button::new(ButtonKind::Normal),
                    };
                    if !matches!(snapshot.widgets[i], RowWidget::Hold(_)) {
                        state.input(hover_at, &bounds, now_ns);
                    }
                    state.set_focused(focused);
                    view.set_theme(&self.theme);
                    view.set_busy(snapshot.busy.contains(&Some(i as u16)), now_ns);
                    view.push(
                        shapes, text, glyphs, &state, &bounds, opacity, white, now_ns,
                    );
                    continue;
                }
                RowView::SkinActions(view) => {
                    if let RowWidget::SkinActions(state) = &snapshot.widgets[i] {
                        view.set_theme(&self.theme);
                        view.push(
                            shapes, text, glyphs, layout, slot, grow, state, focused, &theme,
                            opacity, white, now_ns,
                        );
                    }
                    continue;
                }
                RowView::Tile(view) => {
                    let bounds = ButtonLayout::new(layout.tile(slot), scale);
                    let mut tile = LinkTile::new();
                    tile.button.input(hover_at, &bounds, now_ns);
                    tile.button.set_focused(focused);
                    view.set_theme(&self.theme);
                    view.push(shapes, text, glyphs, &tile, &bounds, opacity, white, now_ns);
                    continue;
                }
                _ => {}
            }
            if i == snapshot.focus && band.show {
                let row = layout.row_cells(slot, cells);
                let fill = self.animated(row, snapshot.scroll * cell, now_ns);
                push_row_state(
                    shapes, white, &theme, &fill, band.keys, band.fade, cell, opacity, scale,
                );
            }
            let disabled = snapshot.disabled[i];
            let label_colour = if disabled {
                theme.disabled_text
            } else {
                theme.text
            };
            push_marks(
                shapes,
                white,
                &self.labels[i],
                &boxes.label,
                &self.marks[i].label,
                faded(theme.highlight, opacity * MARK_OPACITY),
                scale,
            );
            push_left(
                text,
                &self.labels[i],
                &boxes.label,
                0.0,
                faded(label_colour, opacity),
                glyphs,
                &theme,
            );
            let widget_opacity = if disabled {
                opacity * DISABLED_OPACITY
            } else {
                opacity
            };
            if let Some(badge) = boxes.badge {
                let flash = if ghost {
                    0.0
                } else {
                    self.restart_flash(i, value_key(&snapshot.widgets[i]), now_ns)
                };
                self.badge.push_flashing(
                    shapes, text, glyphs, badge.x, badge.y, scale, opacity, flash, white,
                );
            }
            if let (Some(mark), Some(tip)) = (boxes.help, self.help[i].as_mut()) {
                let at = TooltipLayout::new(mark.x, mark.y, [0.0; 2], screen, &theme, scale);
                let hover = mark.contains(pointer[0], pointer[1]);
                tip.push_mark(shapes, text, glyphs, hover, &at, opacity, white);
                if hover && !ghost {
                    help_tip = Some((i, mark, opacity));
                }
            }
            let changed = f32::from(u8::from(snapshot.changed[i]));
            let dot = if ghost {
                changed
            } else {
                self.dots[i].aim(changed, now_ns, dot_ns, ease_out_cubic);
                self.dots[i].at(now_ns, dot_ns, ease_out_cubic)
            };
            if dot > 0.0 {
                // The accent dot after the name, fading in and out with the change; the reset
                // button at the line's right end while the row holds the focus.
                let size = theme.changed_dot_size * scale;
                push_changed_dot(
                    shapes,
                    white,
                    [boxes.tail + pad / 2.0 + size / 2.0, boxes.line_cy],
                    &theme,
                    scale,
                    opacity * dot,
                );
            }
            let reset_here = snapshot.reset_row == Some(i)
                || (!ghost
                    && snapshot.reset_row.is_none()
                    && self.reset_last == Some(i)
                    && reset_alpha > 0.0);
            if reset_here && reset_alpha > 0.0 {
                self.push_reset_pill(
                    shapes,
                    text,
                    glyphs,
                    layout,
                    slot,
                    cells,
                    snapshot,
                    opacity,
                    reset_alpha,
                    white,
                    now_ns,
                );
            }
            let widget = layout.widget_g(slot, grow);
            match (&mut self.views[i], &snapshot.widgets[i]) {
                (RowView::Key, RowWidget::Key(key)) => {
                    let colour = if key.is_listening() {
                        theme.button_hover_fill
                    } else {
                        theme.button_fill
                    };
                    let colour = faded(colour, opacity);
                    let edge = Rect {
                        y: widget.y + KEY_EDGE * scale,
                        ..widget
                    };
                    draw(
                        shapes,
                        white,
                        &edge,
                        faded(theme.bg[0], opacity),
                        Look::Radius(SETTINGS_PLATE_RADIUS),
                        &theme,
                        scale,
                    );
                    draw(
                        shapes,
                        white,
                        &widget,
                        colour,
                        Look::Radius(SETTINGS_PLATE_RADIUS),
                        &theme,
                        scale,
                    );
                    let text_colour = faded(theme.text, opacity);
                    let shown = if key.is_listening() {
                        self.keys.prompt.layout.width()
                    } else {
                        self.keys.width(key.value())
                    };
                    let offset = ((widget.width - shown) / 2.0).max(0.0);
                    if key.is_listening() {
                        push_left(
                            text,
                            &self.keys.prompt,
                            &widget,
                            offset,
                            text_colour,
                            glyphs,
                            &theme,
                        );
                    } else {
                        self.keys.push(
                            text,
                            key.value(),
                            &widget,
                            offset,
                            text_colour,
                            glyphs,
                            &theme,
                        );
                    }
                }
                (RowView::Toggle(view), RowWidget::Toggle(toggle)) => {
                    let bounds = ToggleLayout::new(boxes.inner, &theme, scale);
                    view.push_at(shapes, toggle, &bounds, widget_opacity, white, now_ns);
                }
                (RowView::Slider(view), RowWidget::Slider(slider)) => {
                    let bounds = layout.slider(slot, grow);
                    // A disabled slider is dimmed, its knob stays opaque.
                    view.set_dim(if disabled { DISABLED_OPACITY } else { 1.0 });
                    view.push(
                        shapes, text, glyphs, slider, &bounds, opacity, white, now_ns,
                    );
                }
                (RowView::Dropdown(_), RowWidget::Dropdown(_))
                    if snapshot.rename.is_some_and(|r| r.row == i) =>
                {
                    let Some(rename) = snapshot.rename else {
                        continue;
                    };
                    if self.rename_error.as_ref().map(Arc::as_ptr)
                        != snapshot.rename_error.as_ref().map(Arc::as_ptr)
                    {
                        self.rename_error.clone_from(&snapshot.rename_error);
                        self.rename_field
                            .set_error_text(snapshot.rename_error.as_deref().unwrap_or(""));
                    }
                    let [keys, error] = layout.rename_lines(slot, grow);
                    let mut at = TextFieldLayout::new(widget, false, &theme, scale);
                    at.error = Rect {
                        x: error.x + pad,
                        ..error
                    };
                    self.rename_field.set_theme(&self.theme);
                    self.rename_field.push(
                        shapes,
                        text,
                        glyphs,
                        &rename.field,
                        &at,
                        widget_opacity,
                        white,
                        now_ns,
                    );
                    let small = pad / 2.0;
                    let mut x = keys.x + pad;
                    for (key, what) in self.rename_keys.iter().zip(&self.rename_texts) {
                        let plate = Rect {
                            x,
                            y: keys.y + (keys.height - key.layout.height() - small) / 2.0,
                            width: key.layout.width() + 2.0 * small,
                            height: key.layout.height() + small,
                        };
                        draw(
                            shapes,
                            white,
                            &plate,
                            faded(theme.bg[3], opacity),
                            Look::Round,
                            &theme,
                            scale,
                        );
                        push_left(
                            text,
                            key,
                            &plate,
                            small,
                            faded(theme.text, opacity),
                            glyphs,
                            &theme,
                        );
                        x += plate.width + small;
                        let label = Rect {
                            x,
                            width: what.layout.width(),
                            ..plate
                        };
                        push_left(
                            text,
                            what,
                            &label,
                            0.0,
                            faded(theme.disabled_text, opacity),
                            glyphs,
                            &theme,
                        );
                        x += label.width + pad;
                    }
                }
                (RowView::Dropdown(view), RowWidget::Dropdown(dropdown)) => {
                    if dropdown.is_open() || view.is_showing() {
                        // Drawn with its list in the layer over the rows.
                        open_row = Some(i);
                    } else {
                        let bounds = layout.dropdown_at_g(slot, dropdown.count(), grow);
                        view.set_theme(&self.theme);
                        if let Some((row, (labels, sources))) = &snapshot.picker_texts
                            && *row == i
                        {
                            view.set_picker_texts(labels, sources);
                        }
                        view.push(
                            shapes, text, glyphs, dropdown, &bounds, opacity, white, now_ns,
                        );
                    }
                }
                (RowView::Segmented(view), RowWidget::Segmented(segmented)) => {
                    let bounds = if segmented.is_bare() {
                        layout.segmented_bare(slot, segmented.count())
                    } else {
                        layout.segmented_at_g(slot, segmented.count(), grow)
                    };
                    view.set_theme(&self.theme);
                    view.push(
                        shapes, text, glyphs, segmented, &bounds, opacity, white, now_ns,
                    );
                }
                _ => {}
            }
            if hinted {
                for (n, (line, rect)) in self.hints[i].iter().zip(boxes.hints).enumerate() {
                    if rect.width > 0.0 {
                        push_marks(
                            shapes,
                            white,
                            line,
                            &rect,
                            &self.marks[i].hints[n],
                            faded(theme.highlight, opacity * MARK_OPACITY),
                            scale,
                        );
                        push_left(
                            text,
                            line,
                            &rect,
                            0.0,
                            faded(theme.disabled_text, opacity),
                            glyphs,
                            &theme,
                        );
                    }
                }
            }
        }
        apply_pin_feedback(shapes, text, pressed_text);
        if !ghost && !self.indicator_drawn {
            self.indicator.live = false;
            if band.fade > 0.0 {
                // The band fades out where it was.
                let at = self.indicator.at(now_ns, Theme::ns(theme.control_slide_ms));
                let scrolled = snapshot.scroll * cell;
                let fill = Rect {
                    y: at.y - scrolled,
                    ..at
                };
                push_row_state(
                    shapes, white, &theme, &fill, band.keys, band.fade, cell, opacity, scale,
                );
            }
        }
        if snapshot.searching && !any {
            push_left(
                text,
                &self.no_results,
                &Rect {
                    height: theme.widget_height * scale,
                    ..layout.content()
                },
                pad,
                faded(theme.disabled_text, opacity),
                glyphs,
                &theme,
            );
        }
        ListLayers { open_row, help_tip }
    }

    /// How much (0 to 1) of the glow of row `i`'s restart badge shows: it flashes when the
    /// value of the row changes. `key` is [`value_key`] of the row's widget.
    fn restart_flash(&mut self, i: usize, key: u64, now_ns: u64) -> f32 {
        let entry = &mut self.flash[i];
        if entry.0 == u64::MAX {
            // First sight of the row: nothing changed.
            entry.0 = key;
        } else if entry.0 != key {
            *entry = (key, now_ns);
        }
        if entry.1 == u64::MAX {
            return 0.0;
        }
        let t = progress(entry.1, now_ns, Theme::ns(self.theme.restart_flash_ms));
        if t >= 1.0 { 0.0 } else { 1.0 - t }
    }

    /// Notes which rows came into the results this frame: they fade in and rise
    /// ([`Theme::settings_results_ms`]). When a search starts or ends the whole list is new.
    /// Does not allocate.
    fn note_results(&mut self, snapshot: &SettingsSnapshot, now_ns: u64, opened: bool) {
        let len = snapshot.len.min(MAX_ROWS);
        let mode_change = self.seen_searching != snapshot.searching && !snapshot.page;
        let changed = self.marks_seen != snapshot.search;
        for row in 0..len {
            let shown = !snapshot.hidden[row];
            if opened {
                self.row_in_ns[row] = u64::MAX;
            } else if shown && (self.seen_hidden[row] || mode_change) && (changed || mode_change) {
                self.row_in_ns[row] = now_ns;
            }
            self.seen_hidden[row] = !shown;
        }
        self.seen_searching = snapshot.searching;
    }

    /// The place of each group in the opening wave, by group in list order: 0 for a group out
    /// of view and for the first one in view, 1 for the next one down the list, and so on.
    /// The groups stand in the list by section, not in the order of the rows, so they are
    /// ranked by where they are. Does not allocate.
    pub(crate) fn wave_ranks(
        &self,
        snapshot: &SettingsSnapshot,
        layout: &SettingsLayout,
    ) -> [u8; MAX_ROWS] {
        let content = layout.content();
        // The first slot of each group and whether it is in view.
        let mut groups = [(0_u16, false); MAX_ROWS];
        let (mut count, mut first) = (0_usize, 0_usize);
        for i in in_order(snapshot, self.meta.len()) {
            if snapshot.hidden[i] {
                continue;
            }
            let slot = usize::from(snapshot.slots[i]);
            if snapshot.edges[i] & EDGE_FIRST != 0 {
                first = slot;
            }
            if snapshot.edges[i] & EDGE_LAST == 0 {
                continue;
            }
            let cells = view_cells(
                &self.views[i],
                self.hint_shown(snapshot, i),
                snapshot.short_hint[i],
            ) + snapshot.grow[i].total()
                + rate_extra(snapshot, i);
            let card = layout.card(first, slot, cells);
            let seen = card.y + card.height > content.y && card.y < content.y + content.height;
            groups[count.min(MAX_ROWS - 1)] = (first as u16, seen);
            count += 1;
        }
        let count = count.min(MAX_ROWS);
        let mut ranks = [0_u8; MAX_ROWS];
        for g in 0..count {
            let (start, seen) = groups[g];
            if seen {
                let before = groups[..count]
                    .iter()
                    .filter(|(other, other_seen)| *other_seen && *other < start)
                    .count();
                ranks[g] = before.min(usize::from(u8::MAX)) as u8;
            }
        }
        ranks
    }

    /// The band of the focused row: with the keys' focus it shows always, with the pointer's
    /// while the pointer is over the row; it fades in and out ([`Theme::row_fade_ms`]).
    fn row_band(
        &mut self,
        snapshot: &SettingsSnapshot,
        layout: &SettingsLayout,
        now_ns: u64,
    ) -> RowBand {
        let focus = snapshot.focus;
        let own = |view: &RowView| {
            matches!(
                view,
                RowView::Action(_)
                    | RowView::Tile(_)
                    | RowView::Bind
                    | RowView::Nav(_)
                    | RowView::Tablet(_)
                    | RowView::Note
                    | RowView::Status(_)
                    | RowView::Preview
                    | RowView::Strip
            )
        };
        let mut show = false;
        if focus < snapshot.len.min(self.meta.len())
            && !snapshot.hidden[focus]
            && !own(&self.views[focus])
        {
            let slot = usize::from(snapshot.slots[focus]);
            let cells = view_cells(
                &self.views[focus],
                self.hint_shown(snapshot, focus),
                snapshot.short_hint[focus],
            ) + snapshot.grow[focus].total();
            let row = layout.row_cells(slot, cells);
            let [x, y] = snapshot.pointer;
            // The reset pill is part of its row: pointing at it keeps the row's band.
            let content = layout.content();
            let on_pill = snapshot.reset_row == Some(focus)
                && snapshot.reset_open
                && layout.reset_pill(slot, cells).contains(x, y)
                && y >= content.y
                && y < content.y + content.height;
            show = layout.fraction(slot, cells) >= WHOLE_ROW
                && (snapshot.keyboard_focus
                    || on_pill
                    || (row.contains(x, y) && layout.in_content(x, y)));
        }
        let fade_ns = Theme::ns(self.theme.row_fade_ms);
        self.band_fade
            .aim(f32::from(u8::from(show)), now_ns, fade_ns, ease_out_cubic);
        // The look follows the input last used, but not while the band is fading out.
        if show {
            self.band_keys.aim(
                f32::from(u8::from(snapshot.keyboard_focus)),
                now_ns,
                fade_ns,
                ease_out_cubic,
            );
        }
        RowBand {
            show,
            keys: self.band_keys.at(now_ns, fade_ns, ease_out_cubic),
            fade: self.band_fade.at(now_ns, fade_ns, ease_out_cubic),
        }
    }

    /// Where the focus mark of the row whose fill is `fill` is drawn at `now_ns`: sliding
    /// from the previous row's. `scrolled` is how far the list is scrolled, in pixels.
    fn animated(&mut self, fill: Rect, scrolled: f32, now_ns: u64) -> Rect {
        let duration = Theme::ns(self.theme.control_slide_ms);
        self.indicator_drawn = true;
        let at = self.indicator.follow(
            Rect {
                y: fill.y + scrolled,
                ..fill
            },
            now_ns,
            duration,
        );
        Rect {
            y: at.y - scrolled,
            ..at
        }
    }

    /// Sets, for every row, how far an opening or closing accordion (or the unsaved bar
    /// coming or going) has not yet moved it: the rows below one stand where the animation
    /// has them, while the layout is already the final one. Does not allocate.
    fn animate_folds(&mut self, snapshot: &SettingsSnapshot, cell: f32, now_ns: u64) {
        let ns = Theme::ns(self.theme.row_fade_ms);
        let mut acc = 0.0_f32;
        let mut child_acc = 0.0_f32;
        let rows = snapshot.len.min(self.views.len()).min(self.shift.len());
        for i in in_order(snapshot, rows) {
            let mut mine = acc;
            if let RowView::Tablet(t) = &mut self.views[i] {
                match t.kind {
                    TabletKind::Filter => {
                        // The layout keeps a closing filter's settings until they have faded.
                        let open = f32::from(u8::from(snapshot.subs[i] == 1));
                        let want =
                            matches!(&snapshot.widgets[i], RowWidget::Filter(f) if f.expanded);
                        t.expand
                            .aim(f32::from(u8::from(want)), now_ns, ns, ease_out_cubic);
                        let now = t.expand.at(now_ns, ns, ease_out_cubic);
                        child_acc = acc;
                        acc += (now - open) * f32::from(snapshot.fold[i]) * cell;
                    }
                    TabletKind::Unsaved => {
                        let shown = f32::from(u8::from(!snapshot.hidden[i]));
                        t.expand.aim(shown, now_ns, ns, ease_out_cubic);
                        let now = t.expand.at(now_ns, ns, ease_out_cubic);
                        let whole = f32::from(t.cells + super::GROUP_TAIL_CELLS) * cell;
                        acc += (now - shown) * whole;
                    }
                    _ => {}
                }
            }
            if snapshot.subs[i] == 2 {
                mine = child_acc;
            }
            self.shift[i] = mine;
        }
    }

    /// The reset pill of a row: `out` (0 to 1) of its width slid from under the card's edge, as
    /// high as the row's band; the bg2 fill, the dim icon, brighter under the pointer, and
    /// while it is held a pink fill rising from the bottom. Reduced motion fades it in place;
    /// no motion shows it at once. Does not allocate.
    #[allow(clippy::too_many_arguments)]
    fn push_reset_pill(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &SettingsLayout,
        slot: usize,
        cells: u16,
        snapshot: &SettingsSnapshot,
        opacity: f32,
        out: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        let theme = self.theme;
        let scale = layout.scale;
        let full = layout.reset_pill(slot, cells);
        if full.width <= 0.0 {
            return;
        }
        let reduced = theme.animations == Animations::Reduced;
        let shown = if reduced {
            full.width
        } else {
            full.width * out
        };
        let alpha = if reduced { out } else { 1.0 };
        let pill = Rect {
            width: shown,
            ..full
        };
        let radius = SETTINGS_TILE_RADIUS;
        let hover = full.contains(snapshot.pointer[0], snapshot.pointer[1]);
        let fill = if hover {
            theme.button_hover_fill
        } else {
            theme.button_fill
        };
        let opacity = opacity * alpha;
        // The left corners are square: a plain strip over the rounded ones.
        let squared = Rect {
            width: pill.width.min(radius * scale),
            ..pill
        };
        let held = snapshot
            .reset
            .hold()
            .map_or(0.0, |h| h.progress(now_ns).clamp(0.0, 1.0));
        let danger = faded(theme.error, opacity);
        for (rect, colour) in [
            (pill, faded(fill, opacity)),
            (squared, faded(fill, opacity)),
        ] {
            draw(
                shapes,
                white,
                &rect,
                colour,
                if rect.width == pill.width {
                    Look::Radius(radius)
                } else {
                    Look::Plain
                },
                &theme,
                scale,
            );
        }
        if held > 0.0 {
            let height = pill.height * held;
            let rise = Rect {
                y: pill.y + pill.height - height,
                height,
                ..pill
            };
            draw(
                shapes,
                white,
                &rise,
                danger,
                Look::Radius(radius.min(height / (2.0 * scale))),
                &theme,
                scale,
            );
            let flat = Rect {
                width: rise.width.min(radius * scale),
                ..rise
            };
            draw(shapes, white, &flat, danger, Look::Plain, &theme, scale);
        }
        // The icon slides with the pill and is white under the pointer or while held.
        let side = 1.75 * layout.cell();
        let icon = Rect {
            x: pill.x + pill.width - full.width / 2.0 - side / 2.0,
            y: full.y + (full.height - side) / 2.0,
            width: side,
            height: side,
        };
        let ink = if hover || held > 0.0 {
            Color::rgb(1.0, 1.0, 1.0)
        } else {
            theme.disabled_text
        };
        if out > 0.3 {
            icons::push_icon(
                text,
                glyphs,
                &icon,
                1.0,
                faded(ink, opacity * ((out - 0.3) / 0.7).clamp(0.0, 1.0)),
                icons::Icon::Reset,
                &theme,
            );
        }
    }

    /// How open the filter whose settings row `i` is shows: 0 to 1.
    fn filter_open(&self, snapshot: &SettingsSnapshot, i: usize, now_ns: u64) -> f32 {
        let ns = Theme::ns(self.theme.row_fade_ms);
        let mut header = None;
        for j in in_order(snapshot, self.views.len()).take_while(|j| *j != i) {
            if snapshot.subs[j] == 1 {
                header = Some(j);
            }
        }
        header
            .and_then(|j| match &self.views[j] {
                RowView::Tablet(t) => Some(t.expand.at(now_ns, ns, ease_out_cubic)),
                _ => None,
            })
            .unwrap_or(1.0)
    }

    /// Whether row `i` shows its hint line (the page's rows have no hint text: theirs is
    /// the listening line or the conflict).
    fn hint_shown(&self, snapshot: &SettingsSnapshot, i: usize) -> bool {
        snapshot.hinted[i] && (matches!(self.views[i], RowView::Bind) || !self.hints[i].is_empty())
    }

    /// Draws `line` centred in `rect`.
    #[allow(clippy::too_many_arguments)]
    fn push_centred(
        &self,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        line: &Line,
        rect: &Rect,
        colour: Color,
    ) {
        let offset = ((rect.width - line.layout.width()) / 2.0).max(0.0);
        push_left(text, line, rect, offset, colour, glyphs, &self.theme);
    }

    /// An outline of `colour` round `rect`.
    fn push_outline(
        &self,
        shapes: &mut ShapeBatch,
        white: AtlasRegion,
        rect: &Rect,
        colour: Color,
        scale: f32,
    ) {
        shapes.push_shape(&Shape {
            radius: SETTINGS_PLATE_RADIUS * scale,
            outline: (self.theme.focus_ring_width * scale).max(1.0),
            ..Shape::new(
                white.texture,
                white.uv,
                [rect.x, rect.y],
                [rect.width, rect.height],
                colour,
            )
        });
    }

    /// A row of the key bindings page: the name at the left, the binding's plate at the
    /// right (the primary's beside it in a line of two), and under the line the keys that
    /// end the listening, or the conflict with its button.
    #[allow(clippy::too_many_arguments)]
    fn push_bind(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &SettingsLayout,
        snapshot: &SettingsSnapshot,
        i: usize,
        mark: Option<Rect>,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        let RowWidget::Key(key) = &snapshot.widgets[i] else {
            return;
        };
        let theme = &self.theme;
        let (scale, cell) = (layout.scale, layout.cell());
        let slot = usize::from(snapshot.slots[i]);
        let column = snapshot.columns[i];
        let pad = theme.widget_pad * scale;
        let pointer = snapshot.pointer;
        if column != 1 {
            if let Some(fill) = mark {
                push_row_state(
                    shapes,
                    white,
                    theme,
                    &fill,
                    f32::from(u8::from(snapshot.keyboard_focus)),
                    1.0,
                    cell,
                    opacity,
                    scale,
                );
            }
            let name = bind_name(layout, slot, self.label_room[i]);
            push_marks(
                shapes,
                white,
                &self.labels[i],
                &name,
                &self.marks[i].label,
                faded(theme.highlight, opacity * MARK_OPACITY),
                scale,
            );
            push_left(
                text,
                &self.labels[i],
                &name,
                0.0,
                faded(theme.text, opacity),
                glyphs,
                theme,
            );
        }
        // The field, as a slider's value chip: left-aligned regular text, no edge.
        let plate = layout.plate(slot, if column == 2 { 2 } else { 1 });
        let listening = key.is_listening();
        let conflict = snapshot.key_conflicts.get(i).is_some_and(|t| !t.is_empty());
        let empty = key.value() == KeyValue::Empty;
        let hover = plate.contains(pointer[0], pointer[1]);
        let fill = if listening || hover {
            theme.button_hover_fill
        } else {
            theme.button_fill
        };
        draw(
            shapes,
            white,
            &plate,
            faded(fill, opacity),
            Look::Radius(SETTINGS_CONTROL_RADIUS),
            theme,
            scale,
        );
        if listening {
            self.push_outline(shapes, white, &plate, faded(theme.accent, opacity), scale);
        } else if conflict {
            self.push_outline(shapes, white, &plate, faded(theme.error, opacity), scale);
        }
        let inset = 1.5 * cell;
        let room = (plate.width - 2.0 * inset).max(0.0);
        if listening {
            let line = &self.keys.prompt;
            push_left(
                text,
                line,
                &plate,
                inset,
                faded(theme.text, opacity),
                glyphs,
                theme,
            );
            // The caret blinks after the text.
            let blink =
                theme.animations == Animations::Off || (now_ns / CARET_BLINK_NS).is_multiple_of(2);
            if blink {
                let caret = Rect {
                    x: plate.x + inset + line.layout.width() + 0.25 * cell,
                    y: plate.y + (plate.height - 2.5 * cell) / 2.0,
                    width: (scale * 1.5).max(1.0),
                    height: 2.5 * cell,
                };
                draw(
                    shapes,
                    white,
                    &caret,
                    faded(theme.text, opacity),
                    Look::Plain,
                    theme,
                    scale,
                );
            }
        } else if empty {
            push_left(
                text,
                &self.keys.empty,
                &plate,
                inset,
                faded(theme.disabled_text, opacity),
                glyphs,
                theme,
            );
        } else {
            // A combination too long for its field is drawn smaller.
            let keys = if self.keys.width(key.value()) > room {
                &self.keys_small
            } else {
                &self.keys
            };
            keys.push(
                text,
                key.value(),
                &plate,
                inset,
                faded(theme.text, opacity),
                glyphs,
                theme,
            );
        }
        // The line under the row, drawn with the line's first row.
        if column == 1 || !self.hint_shown(snapshot, i) {
            return;
        }
        let sibling = (column == 2).then_some(i + 1).filter(|j| {
            snapshot.columns.get(*j) == Some(&1) && snapshot.slots.get(*j) == snapshot.slots.get(i)
        });
        let rows = [Some(i), sibling];
        let listening_here = rows
            .iter()
            .flatten()
            .any(|r| matches!(&snapshot.widgets[*r], RowWidget::Key(k) if k.is_listening()));
        let line = layout.key_hint_line(slot);
        let indent = Rect {
            x: line.x + pad,
            width: (line.width - pad).max(0.0),
            ..line
        };
        let note_colour = faded(theme.disabled_text, opacity);
        if listening_here {
            // "Esc cancel · Del clear": each key on a small plate.
            let mut x = indent.x;
            for (key_line, what) in [
                (&self.keys.esc, &self.keys.cancel),
                (&self.keys.del, &self.keys.clear),
            ] {
                let width = key_line.layout.width() + pad;
                let height = key_line.layout.height() + pad / 2.0;
                let mini = Rect {
                    x,
                    y: line.y + (line.height - height) / 2.0,
                    width,
                    height,
                };
                draw(
                    shapes,
                    white,
                    &mini,
                    faded(theme.button_fill, opacity),
                    Look::Round,
                    theme,
                    scale,
                );
                push_left(
                    text,
                    key_line,
                    &mini,
                    pad / 2.0,
                    faded(theme.text, opacity),
                    glyphs,
                    theme,
                );
                x += width + pad / 2.0;
                let named = Rect { x, ..indent };
                push_left(text, what, &named, 0.0, note_colour, glyphs, theme);
                x += what.layout.width() + pad * 1.5;
            }
        } else if let Some(row) = rows.iter().flatten().copied().find(|r| {
            snapshot
                .key_conflicts
                .get(*r)
                .is_some_and(|t| !t.is_empty())
        }) {
            push_left(
                text,
                &self.conflict_lines[row],
                &indent,
                0.0,
                faded(theme.error, opacity),
                glyphs,
                theme,
            );
            let button = layout.unbind_button(slot);
            let hover = button.contains(pointer[0], pointer[1]);
            let look = Look::Radius(SETTINGS_PLATE_RADIUS);
            draw(
                shapes,
                white,
                &button,
                faded(
                    if hover {
                        theme.button_hover_fill
                    } else {
                        theme.button_fill
                    },
                    opacity,
                ),
                look,
                theme,
                scale,
            );
            self.push_centred(
                text,
                glyphs,
                &self.keys.unbind,
                &button,
                faded(theme.text, opacity),
            );
        }
    }

    /// The button that opens the key bindings page: icon, title, summary (the danger part
    /// in the error colour) and a chevron.
    #[allow(clippy::too_many_arguments)]
    fn push_nav(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &SettingsLayout,
        snapshot: &SettingsSnapshot,
        i: usize,
        opacity: f32,
        white: AtlasRegion,
    ) {
        let RowView::Nav(nav) = &self.views[i] else {
            return;
        };
        let theme = &self.theme;
        let (scale, cell) = (layout.scale, layout.cell());
        let pad = theme.widget_pad * scale;
        let slot = usize::from(snapshot.slots[i]);
        let inner = layout.inner(slot, NAV_CELLS);
        let height = (8.0 * cell).min(inner.height);
        let rect = Rect {
            y: inner.y + (inner.height - height) / 2.0,
            height,
            ..inner
        };
        let on = i == snapshot.focus || rect.contains(snapshot.pointer[0], snapshot.pointer[1]);
        draw(
            shapes,
            white,
            &rect,
            faded(theme.button_fill, opacity),
            Look::Radius(SETTINGS_TILE_RADIUS),
            theme,
            scale,
        );
        if on {
            // The accent's wash and outline: the button is the row's mark.
            draw(
                shapes,
                white,
                &rect,
                faded(
                    Color {
                        a: ROW_FOCUS_ALPHA,
                        ..theme.accent
                    },
                    opacity,
                ),
                Look::Radius(SETTINGS_TILE_RADIUS),
                theme,
                scale,
            );
            shapes.push_shape(&Shape {
                radius: SETTINGS_TILE_RADIUS * scale,
                outline: (theme.focus_ring_width * scale).max(1.0),
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [rect.x, rect.y],
                    [rect.width, rect.height],
                    faded(theme.accent, opacity),
                )
            });
        }
        let side = (rect.height - 2.0 * pad).max(0.0);
        let square = Rect {
            x: rect.x + pad,
            y: rect.y + (rect.height - side) / 2.0,
            width: side,
            height: side,
        };
        draw(
            shapes,
            white,
            &square,
            faded(theme.accent, opacity),
            Look::Radius(SETTINGS_ICON_RADIUS),
            theme,
            scale,
        );
        let section = self.meta.get(i).map_or(0, |m| m.0);
        icons::push_icon(
            text,
            glyphs,
            &square,
            ICON_SHARE,
            faded(theme.text, opacity),
            nav.icon.unwrap_or_else(|| icons::icon(section)),
            theme,
        );
        let summary = &self.labels[i];
        let x = square.x + side + pad;
        let summary_height = if nav.danger.text.is_empty() {
            summary.layout.height()
        } else {
            summary.layout.height().max(nav.danger.layout.height())
        };
        let total = nav.title.layout.height() + summary_height;
        let y = rect.y + (rect.height - total) / 2.0;
        let title = Rect {
            x,
            y,
            width: (rect.x + rect.width - x).max(0.0),
            height: nav.title.layout.height(),
        };
        push_left(
            text,
            &nav.title,
            &title,
            0.0,
            faded(theme.text, opacity),
            glyphs,
            theme,
        );
        let sub = Rect {
            y: y + title.height,
            height: summary_height,
            ..title
        };
        push_left(
            text,
            summary,
            &sub,
            0.0,
            faded(theme.disabled_text, opacity),
            glyphs,
            theme,
        );
        if !nav.danger.text.is_empty() {
            // The layout drops the trailing space: put its width back.
            let space = if summary.text.ends_with(' ') {
                0.26 * theme.caption_size * scale
            } else {
                0.0
            };
            push_left(
                text,
                &nav.danger,
                &sub,
                summary.layout.width() + space,
                faded(theme.error, opacity),
                glyphs,
                theme,
            );
        }
        let arrow_size = theme.caption_size * scale;
        let at = Rect {
            x: rect.x + rect.width - pad - arrow_size,
            width: arrow_size,
            ..rect
        };
        let first = text.len();
        icons::push_icon(
            text,
            glyphs,
            &at,
            0.85,
            faded(theme.disabled_text, opacity),
            icons::Icon::ChevronLeft,
            theme,
        );
        let turn = Affine::about(at.centre(), 1.0, std::f32::consts::PI, [0.0, 0.0]);
        text.transform_from(first, &turn, [1.0; 4]);
    }

    /// The question about a taken key, in place of the rows.
    #[allow(clippy::too_many_arguments)]
    fn push_conflict(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &SettingsLayout,
        conflict: &Conflict,
        opacity: f32,
        white: AtlasRegion,
    ) {
        let theme = &self.theme;
        let scale = layout.dialog_scale();
        let pad = DIALOG_GAP * scale;
        let colour = faded(theme.text, opacity);
        let muted = faded(theme.text, opacity * 0.70);
        // The panel remains visible under the darkened modal surface.
        draw(
            shapes,
            white,
            &Rect {
                x: 0.0,
                y: 0.0,
                width: layout.width(),
                height: layout.window_height,
            },
            faded(Color::BLACK, 0.55 * opacity),
            Look::Plain,
            theme,
            scale,
        );
        // The cards are as high as their text. What they differ by from the layout's
        // height moves the parts above them, so the buttons stay where input expects them.
        let cards = [
            (2, conflict.other, &self.keys.current),
            (3, Some(conflict.row), &self.keys.new),
        ]
        .map(|(index, target, caption)| {
            let name = target.and_then(|row| self.dialog_targets.get(row));
            let nominal = layout.dialog_row(index).height;
            let height = name.map_or(-DIALOG_GAP * scale, |name| {
                caption.layout.height()
                    + name.layout.height()
                    + (2.0 * DIALOG_CARD_PAD + DIALOG_CARD_GAP) * scale
            });
            (name, caption, height, height - nominal)
        });
        let cards_grown = cards[1].3;
        let grown = cards[0].3 + cards_grown;
        let lifted = |rect: Rect, by: f32| Rect {
            y: rect.y - by,
            ..rect
        };
        let frame = lifted(layout.dialog(), grown);
        draw(
            shapes,
            white,
            &Rect {
                height: frame.height + grown,
                ..frame
            },
            faded(theme.bg[0], opacity),
            Look::Panel,
            theme,
            scale,
        );
        let heading = lifted(layout.dialog_row(0), grown);
        let icon = Rect {
            x: heading.x,
            y: heading.y + (heading.height - 36.0 * scale) / 2.0,
            width: 36.0 * scale,
            height: 36.0 * scale,
        };
        draw(
            shapes,
            white,
            &icon,
            faded(theme.warning, 0.18 * opacity),
            Look::Round,
            theme,
            scale,
        );
        icons::push_icon(
            text,
            glyphs,
            &icon,
            0.55,
            faded(theme.warning, opacity),
            icons::Icon::Warning,
            theme,
        );
        push_left(
            text,
            &self.keys.title,
            &heading,
            icon.width + pad,
            colour,
            glyphs,
            theme,
        );
        let key = lifted(layout.dialog_row(1), grown);
        draw(
            shapes,
            white,
            &key,
            faded(theme.bg[2], opacity),
            Look::Panel,
            theme,
            scale,
        );
        push_left(
            text,
            &self.dialog_key,
            &key,
            (key.width - self.dialog_key.layout.width()) / 2.0,
            colour,
            glyphs,
            theme,
        );
        // The existing binding (if the conflicting action is exposed in the menu),
        // followed by the binding receiving this key. Names wrap at the card width.
        let inset = theme.settings_card_pad * scale;
        for (i, (name, caption, height, _)) in cards.into_iter().enumerate() {
            let Some(name) = name else {
                continue;
            };
            let up = if i == 0 { grown } else { cards_grown };
            let rect = Rect {
                height,
                ..lifted(layout.dialog_row(2 + i), up)
            };
            draw(
                shapes,
                white,
                &rect,
                faded(theme.bg[1], opacity),
                Look::Panel,
                theme,
                scale,
            );
            let title = Rect {
                y: rect.y + DIALOG_CARD_PAD * scale,
                height: caption.layout.height(),
                ..rect
            };
            push_left(text, caption, &title, inset, muted, glyphs, theme);
            let below = Rect {
                y: title.y + title.height + DIALOG_CARD_GAP * scale,
                height: name.layout.height(),
                ..rect
            };
            push_left(text, name, &below, inset, colour, glyphs, theme);
        }
        let [keep, apply] = layout.conflict_buttons();
        for (rect, line, chosen, primary) in [
            (keep, &self.keys.keep, !conflict.apply, false),
            (apply, &self.keys.apply, conflict.apply, true),
        ] {
            let fill = if primary { theme.accent } else { theme.bg[2] };
            draw(
                shapes,
                white,
                &rect,
                faded(fill, opacity),
                Look::Round,
                theme,
                scale,
            );
            if chosen {
                shapes.push_shape(&Shape {
                    radius: theme.button_radius * scale,
                    outline: 1.4 * scale,
                    ..Shape::new(
                        white.texture,
                        white.uv,
                        [rect.x, rect.y],
                        [rect.width, rect.height],
                        faded(theme.primary_light, opacity),
                    )
                });
            }
            push_left(
                text,
                line,
                &rect,
                (rect.width - line.layout.width()) / 2.0,
                colour,
                glyphs,
                theme,
            );
        }
    }
}
