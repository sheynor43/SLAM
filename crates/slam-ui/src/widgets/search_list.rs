//! The searchable list of a dropdown (ADR-0210): while it is open a search field at its top
//! has the focus; typing narrows the options to those with the text in them (case does not
//! matter), the matched text lit, a counter says "3 of 48". The arrows move, Enter picks,
//! Escape closes.
//!
//! [`SearchList`] is the update-side state: the options, the query and what matches it, all
//! in buffers made when the options are given, so that typing and moving never allocate.
//! [`PickerFrame`] is what the draw side needs, `Copy`; [`PickerLayout`] places the popup for
//! hit testing and drawing; [`PickerView`] draws it.

use std::sync::Arc;

use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::button::ButtonIcon;
use super::text_field::{TextField, TextFieldLayout, TextFieldView};
use super::{Look, draw, push_left, push_right};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::settings_screen::icons::{Icon, push_icon};
use crate::settings_screen::view::{find_ci, push_marks};
use crate::song_select::filter::{QUERY_CAPACITY, SearchQuery};
use crate::theme::{Theme, faded};

/// The most options a list searches; the match buffer is made for them up front.
pub const MAX_OPTIONS: usize = 4096;

/// The most options the popup shows at once; more of them scroll.
pub const PICKER_ROWS: usize = 8;

/// The options a frame carries: the shown ones and one more on each side, for the scroll's
/// motion.
pub const PICKER_WINDOW: usize = PICKER_ROWS + 2;

/// How opaque the highlight behind the matched text is.
const MARK_OPACITY: f32 = 0.4;

/// What a searchable list keeps for the draw side; `Copy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickerFrame {
    pub query: SearchQuery,
    /// How many options match and how many there are.
    pub matched: u16,
    pub total: u16,
    /// The option chosen before the list opened (it gets a check mark).
    pub selected: u16,
    /// The options shown, from the first: `shown` of them are valid.
    pub shown: u8,
    /// The options of the window: `lead` before the first shown, `shown` of them, then
    /// `trail` after.
    pub options: [u16; PICKER_WINDOW],
    pub lead: u8,
    pub trail: u8,
    /// The slot (0 to `shown`) of the highlighted option, `u8::MAX` for none.
    pub highlight: u8,
    /// The position among the matches of the first option shown (for the scrollbar's thumb).
    pub first: u16,
    /// Whether the key hints at the bottom are shown (`general.show_hotkey_hints`).
    pub hints: bool,
}

impl Default for PickerFrame {
    fn default() -> PickerFrame {
        PickerFrame {
            query: SearchQuery::default(),
            matched: 0,
            total: 0,
            selected: 0,
            shown: 0,
            options: [0; PICKER_WINDOW],
            lead: 0,
            trail: 0,
            highlight: u8::MAX,
            first: 0,
            hints: true,
        }
    }
}

/// The labels of a list's options and their sources, shared with the draw side.
pub type PickerTexts = (Arc<[Box<str>]>, Arc<[Box<str>]>);

/// The state of a searchable list on the update thread.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchList {
    labels: Arc<[Box<str>]>,
    /// Per option, the small text at the right of its row; empty or missing for none.
    sources: Arc<[Box<str>]>,
    /// The options that match the query, in the order of `labels`.
    matches: Vec<u16>,
    query: SearchQuery,
    /// The query without the spaces at its ends, lowercased.
    needle: String,
    /// The position in `matches` of the highlighted option.
    highlight: usize,
    /// The position in `matches` of the first option shown.
    first: usize,
    selected: usize,
    open: bool,
    /// How many options the popup shows at once (at most [`PICKER_ROWS`]): what fits the
    /// popup's height cap.
    rows: usize,
}

impl Default for SearchList {
    fn default() -> SearchList {
        SearchList::new()
    }
}

impl SearchList {
    pub fn new() -> SearchList {
        SearchList {
            labels: Arc::from(Vec::new()),
            sources: Arc::from(Vec::new()),
            matches: Vec::with_capacity(MAX_OPTIONS),
            query: SearchQuery::default(),
            needle: String::with_capacity(QUERY_CAPACITY * 3),
            highlight: 0,
            first: 0,
            selected: 0,
            open: false,
            rows: PICKER_ROWS,
        }
    }

    /// How many options the popup shows at once.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Sets how many options the popup shows at once (1 to [`PICKER_ROWS`]); the first one
    /// shown moves the least that keeps the highlight in view.
    pub fn set_rows(&mut self, rows: usize) {
        let rows = rows.clamp(1, PICKER_ROWS);
        if rows != self.rows {
            self.rows = rows;
            self.reveal();
        }
    }

    /// Gives the options' labels and the chosen one. Allocates the buffers: call it when
    /// the options change, not per frame. Closes the list.
    pub fn set_options(
        &mut self,
        labels: Arc<[Box<str>]>,
        sources: Arc<[Box<str>]>,
        selected: usize,
    ) {
        self.labels = labels;
        self.sources = sources;
        self.selected = selected;
        self.close();
    }

    /// Exchanges the options' texts with `texts` and closes the list: the update tick's way
    /// to take a prepared list, the old one going back to be freed elsewhere. Does not
    /// allocate.
    pub fn swap_options(&mut self, texts: &mut PickerTexts, selected: usize) {
        std::mem::swap(&mut self.labels, &mut texts.0);
        std::mem::swap(&mut self.sources, &mut texts.1);
        self.selected = selected;
        self.close();
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The labels and the sources the options were given with.
    pub fn texts(&self) -> PickerTexts {
        (Arc::clone(&self.labels), Arc::clone(&self.sources))
    }

    /// Updates the selected mark while keeping the open list's query and scroll.
    pub fn set_selected(&mut self, selected: usize) {
        self.selected = selected;
    }

    /// Opens the list on an empty query with the chosen option highlighted.
    pub fn open(&mut self, selected: usize) {
        self.selected = selected;
        self.query.clear();
        self.open = true;
        self.refilter();
        self.highlight = self
            .matches
            .iter()
            .position(|m| usize::from(*m) == selected)
            .unwrap_or(0);
        self.first = 0;
        self.reveal();
    }

    pub fn close(&mut self) {
        self.open = false;
        self.query.clear();
        self.matches.clear();
        self.highlight = 0;
        self.first = 0;
    }

    pub fn query(&self) -> &str {
        self.query.as_str()
    }

    /// How many options match the query.
    pub fn matched(&self) -> usize {
        self.matches.len()
    }

    /// How many options there are.
    pub fn total(&self) -> usize {
        self.labels.len()
    }

    /// How many options the popup shows now.
    pub fn shown(&self) -> usize {
        self.matches.len().min(self.rows)
    }

    /// The matching options in order, as indices into the options given.
    pub fn matches(&self) -> impl Iterator<Item = usize> + '_ {
        self.matches.iter().map(|m| usize::from(*m))
    }

    /// The option highlighted, as an index into the options given.
    pub fn highlighted(&self) -> Option<usize> {
        self.matches.get(self.highlight).map(|m| usize::from(*m))
    }

    /// Where the lowercased query is in the label `text`, as byte ranges: the matched text.
    pub fn mark(&self, text: &str) -> Option<(u16, u16)> {
        find_ci(text, &self.needle)
    }

    /// The option at slot `slot` of the popup (0 is the first shown), if there is one.
    pub fn option_at(&self, slot: usize) -> Option<usize> {
        if slot >= self.rows {
            return None;
        }
        self.matches.get(self.first + slot).map(|m| usize::from(*m))
    }

    fn refilter(&mut self) {
        self.needle.clear();
        for c in self.query.as_str().trim().chars() {
            self.needle.extend(c.to_lowercase());
        }
        self.matches.clear();
        for (i, label) in self.labels.iter().enumerate() {
            if self.matches.len() == MAX_OPTIONS {
                break;
            }
            if self.needle.is_empty() || find_ci(label, &self.needle).is_some() {
                self.matches.push(i.min(usize::from(u16::MAX)) as u16);
            }
        }
        self.highlight = 0;
        self.first = 0;
    }

    /// Scrolls the least that shows the highlighted option.
    fn reveal(&mut self) {
        if self.highlight < self.first {
            self.first = self.highlight;
        } else if self.highlight >= self.first + self.rows {
            self.first = self.highlight + 1 - self.rows;
        }
        self.first = self.first.min(self.matches.len().saturating_sub(self.rows));
    }

    /// Types `c` into the query; control characters are ignored.
    pub fn type_char(&mut self, c: char) {
        if !self.open || c.is_control() {
            return;
        }
        if self.query.push(c) {
            self.refilter();
        }
    }

    /// Backspace.
    pub fn erase(&mut self) {
        if self.open && self.query.pop() {
            self.refilter();
        }
    }

    /// Ctrl+Backspace.
    pub fn erase_word(&mut self) {
        if self.open && self.query.pop_word() {
            self.refilter();
        }
    }

    /// Moves the highlight up; it does not wrap.
    pub fn up(&mut self) {
        self.highlight = self.highlight.saturating_sub(1);
        self.reveal();
    }

    /// Moves the highlight down; it does not wrap.
    pub fn down(&mut self) {
        self.highlight = (self.highlight + 1).min(self.matches.len().saturating_sub(1));
        self.reveal();
    }

    /// Highlights the option at slot `slot` of the popup.
    pub fn highlight_slot(&mut self, slot: usize) {
        if slot < self.rows && self.first + slot < self.matches.len() {
            self.highlight = self.first + slot;
        }
    }

    /// The position among the matches of the first option shown.
    pub fn first(&self) -> usize {
        self.first
    }

    /// Scrolls to put option `first` of the matches at the top, held to the last page. The
    /// highlight stays.
    pub fn set_first(&mut self, first: usize) {
        self.first = first.min(self.matches.len().saturating_sub(self.rows));
    }

    /// Wheel: positive `lines` scroll towards the end. The highlight stays.
    pub fn scroll_by(&mut self, lines: f32) {
        if lines == 0.0 || lines.is_nan() {
            return;
        }
        let steps = (lines.round() as isize).abs().max(1) * lines.signum() as isize;
        let last = self.matches.len().saturating_sub(self.rows);
        self.first = self.first.saturating_add_signed(steps).min(last);
    }

    /// What the draw side needs; `hints` shows the key hints.
    pub fn frame(&self, hints: bool) -> PickerFrame {
        let mut frame = PickerFrame {
            query: self.query,
            matched: self.matches.len().min(usize::from(u16::MAX)) as u16,
            total: self.labels.len().min(usize::from(u16::MAX)) as u16,
            selected: self.selected.min(usize::from(u16::MAX)) as u16,
            shown: self.shown() as u8,
            first: self.first.min(usize::from(u16::MAX)) as u16,
            hints,
            ..PickerFrame::default()
        };
        frame.lead = u8::from(self.first > 0);
        frame.trail = u8::from(self.first + self.shown() < self.matches.len());
        let from = self.first - usize::from(frame.lead);
        let count = usize::from(frame.lead) + self.shown() + usize::from(frame.trail);
        for slot in 0..count {
            frame.options[slot] = self.matches[from + slot];
        }
        if self.highlight >= self.first && self.highlight < self.first + self.rows {
            frame.highlight = (self.highlight - self.first) as u8;
        }
        frame
    }
}

/// Where the popup and its parts are: right below the dropdown's box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PickerLayout {
    pub panel: Rect,
    /// The search field at the top.
    pub field: Rect,
    first_item: Rect,
    shown: usize,
    /// The row of key hints at the bottom (empty height without them).
    pub hints: Rect,
    pub scale: f32,
}

impl PickerLayout {
    /// The popup of `shown` options under `bounds`, the dropdown's box.
    pub fn new(bounds: Rect, shown: usize, hints: bool, scale: f32) -> PickerLayout {
        PickerLayout::with_unit(bounds, bounds.height, shown, hints, scale)
    }

    /// [`PickerLayout::new`] with the field and the options sized by `unit`, a single line's
    /// height, where the box itself (`bounds`) may be taller: a skin name on two lines.
    pub fn with_unit(
        bounds: Rect,
        unit: f32,
        shown: usize,
        hints: bool,
        scale: f32,
    ) -> PickerLayout {
        let unit = unit.min(bounds.height);
        let (pad, gap) = (unit * 0.2, unit * 0.15);
        let item = picker_item_height(unit);
        let top = bounds.y + bounds.height + gap;
        let field = Rect {
            x: bounds.x + pad,
            y: top + pad,
            width: (bounds.width - 2.0 * pad).max(0.0),
            height: unit,
        };
        let first_item = Rect {
            y: field.y + field.height + pad * 0.5,
            height: item,
            ..field
        };
        let hint_rows = if field.width >= 300.0 * scale {
            1.0
        } else if field.width >= 192.0 * scale {
            2.0
        } else {
            3.0
        };
        let hint_height = if hints { item * hint_rows } else { 0.0 };
        let items_bottom = first_item.y + item * shown as f32;
        let hints_rect = Rect {
            y: items_bottom + if hints { pad * 0.5 } else { 0.0 },
            height: hint_height,
            ..field
        };
        let bottom = hints_rect.y + hint_height + pad;
        PickerLayout {
            panel: Rect {
                x: bounds.x,
                y: top,
                width: bounds.width,
                height: bottom - top,
            },
            field,
            first_item,
            shown,
            hints: hints_rect,
            scale,
        }
    }

    /// The scrollbar of a popup of `matched` options with `first` at the top: its track is
    /// the strip right of the options, as tall as the thumb's way ([`super::push_list_thumb`]),
    /// its offsets are positions among the options.
    pub fn scrollbar(&self, matched: usize) -> crate::scrollbar::Scrollbar {
        let items = self.items();
        let edge = self.panel.x + self.panel.width;
        let width = ((edge - (items.x + items.width)).max(0.0)).max(10.0 * self.scale);
        let margin = 4.0 * self.scale;
        crate::scrollbar::Scrollbar::new(
            Rect {
                x: edge - width,
                y: items.y + margin,
                width,
                height: (items.height - 2.0 * margin).max(0.0),
            },
            matched as f32,
            self.shown as f32,
            14.0 * self.scale,
        )
    }

    /// The strip the scrollbar answers in.
    pub fn scrollbar_track(&self) -> Rect {
        self.scrollbar(1).track
    }

    /// The rectangle the shown options are in.
    pub fn items(&self) -> Rect {
        Rect {
            height: self.first_item.height * self.shown as f32,
            ..self.first_item
        }
    }

    /// The rectangle of the option at slot `slot`.
    pub fn item(&self, slot: usize) -> Rect {
        Rect {
            y: self.first_item.y + self.first_item.height * slot as f32,
            ..self.first_item
        }
    }

    /// The slot of the option under the point.
    pub fn item_at(&self, x: f32, y: f32) -> Option<usize> {
        if self.first_item.height <= 0.0
            || x < self.first_item.x
            || x >= self.first_item.x + self.first_item.width
            || y < self.first_item.y
        {
            return None;
        }
        let slot = ((y - self.first_item.y) / self.first_item.height) as usize;
        (slot < self.shown).then_some(slot)
    }
}

/// How high an option of the popup is, under a dropdown box `box_height` high.
pub fn picker_item_height(box_height: f32) -> f32 {
    box_height * 0.9
}

/// The texts of a popup that do not change with the options, already localised.
#[derive(Clone, Debug, Default)]
pub struct PickerLabels {
    /// Shown in the empty search field.
    pub placeholder: String,
    /// The counter, with `{matched}` and `{total}` where the numbers go: "{matched} of
    /// {total}".
    pub counter: String,
    /// The key hints: a key and what it does, three times over ("↑↓", "move", ...).
    pub hints: Vec<String>,
}

/// Writes `template` into `out` with the numbers in place of `{matched}` and `{total}`.
/// Does not allocate once `out` has room.
fn fill_counter(out: &mut String, template: &str, matched: usize, total: usize) {
    use std::fmt::Write as _;
    out.clear();
    let mut rest = template;
    while let Some(c) = rest.chars().next() {
        if let Some(r) = rest.strip_prefix("{matched}") {
            let _ = write!(out, "{matched}");
            rest = r;
        } else if let Some(r) = rest.strip_prefix("{total}") {
            let _ = write!(out, "{total}");
            rest = r;
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
}

/// The draw side of a [`SearchList`]'s popup.
pub struct PickerView {
    theme: Theme,
    type_setter: Typesetter,
    scale: f32,
    /// The width the option texts are cut to, pixels.
    width: f32,
    items: Vec<Line>,
    sources: Vec<Line>,
    /// The texts the lines were made from.
    seen_texts: Option<PickerTexts>,
    counter_template: String,
    counter: Line,
    /// The numbers the counter shows (`u16::MAX`: none yet).
    counter_seen: (u16, u16),
    hint_keys: Vec<Line>,
    hint_texts: Vec<Line>,
    field: TextFieldView,
    /// The lowercased query of the frame last drawn, to find the matched text with.
    needle: String,
    seen: SearchQuery,
    /// The height of the field and the base of the option rows; the box's own when larger.
    unit: f32,
    /// The eased scroll of the options, and the query it was last for.
    scroll: super::ListScroll,
    scrolled_query: SearchQuery,
}

impl std::fmt::Debug for PickerView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PickerView")
            .field("items", &self.items.len())
            .finish_non_exhaustive()
    }
}

impl PickerView {
    /// Lays the texts out once: call it off the hot paths.
    pub fn new(registry: Arc<FontRegistry>, theme: Theme, labels: &PickerLabels) -> PickerView {
        let mut counter = Line::new("");
        counter.text.reserve(64);
        let mut view = PickerView {
            type_setter: Typesetter::new(Arc::clone(&registry), theme.font_weight),
            scale: 1.0,
            width: f32::INFINITY,
            items: Vec::new(),
            sources: Vec::new(),
            seen_texts: None,
            counter_template: labels.counter.clone(),
            counter,
            counter_seen: (u16::MAX, u16::MAX),
            hint_keys: labels
                .hints
                .iter()
                .step_by(2)
                .map(|t| Line::new(t))
                .collect(),
            hint_texts: labels
                .hints
                .iter()
                .skip(1)
                .step_by(2)
                .map(|t| Line::new(t))
                .collect(),
            field: TextFieldView::new(
                registry,
                theme,
                &labels.placeholder,
                Some(ButtonIcon::Msdf(Icon::Search)),
            ),
            needle: String::with_capacity(QUERY_CAPACITY * 3),
            seen: SearchQuery::default(),
            unit: f32::INFINITY,
            scroll: super::ListScroll::default(),
            scrolled_query: SearchQuery::default(),
            theme,
        };
        view.lay_out();
        view
    }

    pub fn set_theme(&mut self, theme: &Theme) {
        self.theme = *theme;
        self.field.set_theme(theme);
    }

    /// The next open starts its scroll where it is.
    pub fn reset_scroll(&mut self) {
        self.scroll.reset();
    }

    /// The height of the field and the base of the option rows (a single line's box).
    pub fn set_unit(&mut self, unit: f32) {
        self.unit = unit;
    }

    /// Makes the lines of the options and their sources from `labels` and `sources` when
    /// they are not the ones laid out. Allocates then, once per new list. Returns whether
    /// it did.
    pub fn sync(&mut self, labels: &Arc<[Box<str>]>, sources: &Arc<[Box<str>]>) -> bool {
        let same = self
            .seen_texts
            .as_ref()
            .is_some_and(|(l, s)| Arc::ptr_eq(l, labels) && Arc::ptr_eq(s, sources));
        if same {
            return false;
        }
        self.seen_texts = Some((Arc::clone(labels), Arc::clone(sources)));
        self.items = labels.iter().map(|t| Line::new(t)).collect();
        self.sources = sources.iter().map(|t| Line::new(t)).collect();
        self.lay_out();
        true
    }

    fn lay_out(&mut self) {
        let face = self.theme.caption_face(self.scale);
        let small = self.theme.note_face(self.scale);
        for source in &mut self.sources {
            self.type_setter.lay_out_face(source, small);
        }
        let room = self
            .sources
            .iter()
            .map(|l| l.layout.width())
            .fold(0.0_f32, f32::max);
        let width = (self.width - room - 8.0 * self.theme.widget_pad * self.scale).max(0.0);
        for item in &mut self.items {
            self.type_setter.lay_out_ellipsis(item, face, width, 1);
        }
        self.counter_seen = (u16::MAX, u16::MAX);
        for line in self.hint_keys.iter_mut().chain(&mut self.hint_texts) {
            self.type_setter.lay_out_face(line, small);
        }
    }

    /// Where the query is in the option's name as shown (cut with an ellipsis to its room),
    /// as byte ranges: a match past the cut is not there to be lit.
    pub fn mark_of(&self, option: usize) -> Option<(u16, u16)> {
        let line = self.items.get(option)?;
        crate::settings_screen::view::visible_mark(line, find_ci(&line.text, &self.needle)?)
    }

    /// Asks `glyphs` for every glyph of every text. Returns how many are not ready yet.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        let own = self
            .items
            .iter()
            .chain(&self.sources)
            .chain(std::iter::once(&self.counter))
            .chain(&self.hint_keys)
            .chain(&self.hint_texts)
            .flat_map(|line| line.layout.glyphs())
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
            .count();
        own + self.field.request_glyphs(glyphs)
    }

    /// Draws the popup of `frame` under the dropdown box `bounds`. `opacity` fades it, `dy`
    /// shifts it (the list slides in). Allocation-free once warm.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        frame: &PickerFrame,
        bounds: &Rect,
        scale: f32,
        opacity: f32,
        dy: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        let width = bounds.width;
        if scale != self.scale || width != self.width {
            self.scale = scale;
            self.width = width;
            self.lay_out();
        }
        if self.seen != frame.query {
            self.seen = frame.query;
            self.needle.clear();
            for c in frame.query.as_str().trim().chars() {
                self.needle.extend(c.to_lowercase());
            }
        }
        let theme = self.theme;
        let layout = PickerLayout::with_unit(
            *bounds,
            self.unit,
            usize::from(frame.shown),
            frame.hints,
            scale,
        );
        let moved = |rect: Rect| Rect {
            y: rect.y + dy,
            ..rect
        };
        let pad = theme.widget_pad * scale;
        // Opaque: what lies under the popup must not show through.
        let popup = faded(
            slam_render::Color {
                a: 1.0,
                ..theme.widget_popup_fill
            },
            opacity,
        );
        draw(
            shapes,
            white,
            &moved(layout.panel),
            popup,
            Look::Panel,
            &theme,
            scale,
        );
        // The search field: focused, the counter at its right end.
        if self.counter_seen != (frame.matched, frame.total) {
            self.counter_seen = (frame.matched, frame.total);
            fill_counter(
                &mut self.counter.text,
                &self.counter_template,
                usize::from(frame.matched),
                usize::from(frame.total),
            );
            let small = theme.note_face(scale);
            self.type_setter.lay_out_face(&mut self.counter, small);
        }
        let counter = Some(&self.counter).filter(|c| !c.text.is_empty());
        let counter_room = counter.map_or(0.0, |c| c.layout.width() + pad);
        let mut field = TextFieldLayout::new(moved(layout.field), true, &theme, scale);
        field.text.width = (field.text.width - counter_room).max(0.0);
        let mut state = TextField::new().with_text(frame.query.as_str());
        state.set_focused(true);
        self.field
            .push(shapes, text, glyphs, &state, &field, opacity, white, now_ns);
        if let Some(counter) = counter {
            let at = moved(layout.field);
            push_right(
                text,
                counter,
                &at,
                pad,
                faded(theme.disabled_text, opacity),
                glyphs,
                &theme,
            );
        }
        // The options slide to where the keys or the wheel put them, a row at most behind
        // (the theme's slide time); a new search starts from where it is.
        if self.scrolled_query != frame.query {
            self.scrolled_query = frame.query;
            self.scroll.reset();
        }
        let lag = self.scroll.lag(
            usize::from(frame.first),
            now_ns,
            Theme::ns(theme.control_slide_ms),
        );
        let area = moved(layout.items());
        let item_h = picker_item_height(self.unit.min(bounds.height));
        let check_side = theme.caption_size * scale * 1.3;
        // The check mark stands a pad in from the card's edge and the names after it, so
        // that they align whether or not they have one.
        let name_at = pad + check_side + pad / 2.0;
        let lead = i32::from(frame.lead);
        let count = usize::from(frame.lead) + usize::from(frame.shown) + usize::from(frame.trail);
        for i in 0..count {
            let slot = i as i32 - lead;
            let option = usize::from(frame.options[i]);
            let mut rect = moved(layout.item(0));
            rect.y += (slot as f32 - lag) * item_h;
            let fade = super::row_fade(area.y, area.y + area.height, rect.y, rect.height);
            if fade <= 0.0 {
                continue;
            }
            let opacity = opacity * fade;
            let source_colour = faded(theme.disabled_text, opacity);
            if i32::from(frame.highlight) == slot && frame.highlight != u8::MAX {
                draw(
                    shapes,
                    white,
                    &rect,
                    faded(theme.button_hover_fill, opacity),
                    Look::Round,
                    &theme,
                    scale,
                );
            }
            if option == usize::from(frame.selected) {
                let tick = Rect {
                    x: rect.x + pad,
                    width: check_side,
                    ..rect
                };
                push_icon(
                    text,
                    glyphs,
                    &tick,
                    1.0,
                    faded(theme.accent, opacity),
                    Icon::Check,
                    &theme,
                );
            }
            let Some(line) = self.items.get(option) else {
                continue;
            };
            let inner = Rect {
                x: rect.x + name_at - pad,
                width: (rect.width - name_at + pad).max(0.0),
                ..rect
            };
            if let Some(mark) = find_ci(&line.text, &self.needle) {
                push_marks(
                    shapes,
                    white,
                    line,
                    &Rect {
                        x: inner.x + pad,
                        ..inner
                    },
                    &[mark],
                    faded(theme.highlight, opacity * MARK_OPACITY),
                    scale,
                );
            }
            push_left(
                text,
                line,
                &inner,
                pad,
                faded(theme.text, opacity),
                glyphs,
                &theme,
            );
            if let Some(source) = self.sources.get(option)
                && !source.text.is_empty()
            {
                push_right(text, source, &inner, pad, source_colour, glyphs, &theme);
            }
        }
        // The thin thumb in the gutter right of the options, when the list scrolls.
        let items = moved(layout.items());
        let edge = layout.panel.x + layout.panel.width;
        let gutter = (edge - (items.x + items.width)).max(0.0);
        super::push_list_thumb(
            shapes,
            white,
            &Rect {
                width: edge - items.x,
                ..items
            },
            frame.first as f32 + lag,
            usize::from(frame.shown),
            usize::from(frame.matched),
            gutter / 2.0,
            faded(
                theme.disabled_text,
                opacity * super::dropdown::THUMB_OPACITY,
            ),
            scale,
        );
        if frame.hints && layout.hints.height > 0.0 {
            let row = moved(layout.hints);
            let small = pad / 2.0;
            let item = layout.first_item.height;
            let right = row.x + row.width;
            let mut x = row.x;
            let mut y = row.y;
            for (key, what) in self.hint_keys.iter().zip(&self.hint_texts) {
                let width = key.layout.width() + 3.0 * small + what.layout.width();
                if x > row.x && x + width > right {
                    x = row.x;
                    y += item;
                }
                let plate = Rect {
                    x,
                    y: y + (item - key.layout.height() - small) / 2.0,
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
    }
}

#[cfg(test)]
mod tests;
