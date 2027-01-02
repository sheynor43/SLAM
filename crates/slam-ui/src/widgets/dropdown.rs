//! A dropdown: a box showing the selected option and a list below it while open.
//!
//! Keyboard: while closed, Up/Down change the selection directly; while open they move the
//! highlight and Activate confirms it. Back closes without changing anything. Neither
//! wraps around.

use std::sync::Arc;

use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::dropdown_notes::{self as notes, LIVE_VALUES, NoteLines, Noted, OptionNotes};
use super::focus::push_focus_ring;
use super::search_list::{PickerFrame, PickerLabels, PickerView};
use super::{Look, draw, push_left};
use crate::anim::{Towards, ease_out_cubic, progress};
use crate::menu::Rect;
use crate::menu::view::{Face, Line, Typesetter};
use crate::settings_screen::icons::{Icon, push_icon};
use crate::theme::typography::pins;
use crate::theme::{Animations, Theme, faded};
use crate::toolbar::surfaces;
use slam_render::Color;

/// What a dropdown understands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DropdownInput {
    Up,
    Down,
    /// Opens the list; while open, confirms the highlighted option.
    Activate,
    /// Closes the list without a change.
    Back,
    /// Wheel: positive `lines` scroll the open list towards its end. The highlight stays.
    Scroll {
        lines: f32,
    },
    /// Pointer moved: while open, highlights the option under it.
    PointerMove {
        x: f32,
        y: f32,
    },
    /// Primary button pressed: opens or closes the list, or picks an option.
    PointerPress {
        x: f32,
        y: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropdownAction {
    /// The selection changed to this option.
    Selected(usize),
}

/// The most options an open list shows at once; longer lists scroll.
pub const MAX_VISIBLE_OPTIONS: usize = 10;

/// Where a dropdown and its open list are. The list's options are stacked right below the
/// box, each as high as the box, at most [`MAX_VISIBLE_OPTIONS`] of them. The list never
/// leaves the window: if it does not fit below the box it opens above it when there is more
/// room there, and shows fewer options when neither side has room for all of them; with
/// [`DropdownLayout::below`] it always opens below and its owner makes room. The first
/// option shown is the scroll offset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropdownLayout {
    pub bounds: Rect,
    pub count: usize,
    pub scale: f32,
    /// The window's height: the list stays above it. Unbounded by default.
    window_height: f32,
    scroll: usize,
    /// The list always opens below the box, whatever room there is.
    down: bool,
    /// The most the open list's height may be, pixels: longer lists scroll inside it.
    max_height: f32,
    list_width: f32,
    compact: bool,
    padded: Option<PaddedList>,
    /// The lines of options with notes, each of its own height ([`DropdownLayout::noted`]).
    noted: Option<NoteLines>,
}

/// A list of its own: its left edge, row height, gap under the field and the padding round
/// the rows, pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PaddedList {
    x: f32,
    pitch: f32,
    gap: f32,
    pad: f32,
}

impl DropdownLayout {
    pub fn new(bounds: Rect, count: usize, scale: f32) -> DropdownLayout {
        DropdownLayout {
            bounds,
            count,
            scale,
            window_height: f32::INFINITY,
            scroll: 0,
            down: false,
            max_height: f32::INFINITY,
            list_width: bounds.width,
            compact: false,
            padded: None,
            noted: None,
        }
    }

    /// The open list of options with notes under their names, `lines` of text each: a card
    /// as wide as the box, every option as high as its texts, all of them shown where the
    /// window holds them.
    pub(crate) fn noted(mut self, lines: NoteLines) -> Self {
        let tallest = lines.iter().copied().take(self.count).fold(0.0, |most, l| {
            f32::max(most, notes::item_height(l, self.scale))
        });
        self.noted = Some(lines);
        self.list_width = self.bounds.width;
        self.max_height = f32::INFINITY;
        self.padded = Some(PaddedList {
            x: self.bounds.x,
            pitch: tallest,
            gap: notes::LIST_GAP * self.scale,
            pad: notes::LIST_PAD * self.scale,
        });
        self
    }

    /// Whether the options have notes.
    pub fn is_noted(&self) -> bool {
        self.noted.is_some()
    }

    /// The height of option `index`.
    fn height_of(&self, index: usize) -> f32 {
        match &self.noted {
            Some(lines) => notes::item_height(lines.get(index).copied().unwrap_or(0), self.scale),
            None => self.option_pitch(),
        }
    }

    /// How far the top of option `index` is below that of the first one shown.
    fn offset_of(&self, index: usize) -> f32 {
        let first = self.first();
        match self.noted {
            Some(_) => {
                let to = |end: usize| (0..end).map(|i| self.height_of(i)).sum::<f32>();
                to(index) - to(first)
            }
            None => self.option_pitch() * (index as f32 - first as f32),
        }
    }

    /// The layout whose open list is at most `height` pixels high (but always one option):
    /// a longer list scrolls inside it.
    pub fn capped(mut self, height: f32) -> DropdownLayout {
        self.max_height = height;
        self
    }

    /// Toolbar lists use a separate line height, an inset per entry, and a gap after the field.
    pub(crate) fn compact_list(mut self, width: f32) -> Self {
        self.list_width = width.max(self.bounds.width);
        self.compact = true;
        self
    }

    /// The open list as a card of its own: `width` wide from `x`, rows `pitch` high inside
    /// `pad` of padding, `gap` under the field.
    pub(crate) fn padded_list(
        mut self,
        x: f32,
        width: f32,
        pitch: f32,
        gap: f32,
        pad: f32,
    ) -> Self {
        self.list_width = width;
        self.padded = Some(PaddedList { x, pitch, gap, pad });
        self
    }

    fn padding(&self) -> f32 {
        self.padded.map_or(0.0, |p| p.pad)
    }

    fn option_pitch(&self) -> f32 {
        if let Some(padded) = self.padded {
            padded.pitch
        } else if self.compact {
            28.0 * self.scale
        } else {
            self.bounds.height
        }
    }

    fn field_gap(&self) -> f32 {
        if let Some(padded) = self.padded {
            padded.gap
        } else if self.compact {
            5.0 * self.scale
        } else {
            0.0
        }
    }

    /// The layout whose list always opens below the box, as long as the window `height`
    /// holds it: the owner scrolls to show it, nothing flips it above.
    pub fn below(mut self, height: f32) -> DropdownLayout {
        self.window_height = height;
        self.down = true;
        self
    }

    /// The layout keeping the open list within a window `height` high.
    pub fn within(mut self, height: f32) -> DropdownLayout {
        self.window_height = height;
        self
    }

    /// The layout with the list scrolled to start at option `scroll`.
    pub fn scrolled(mut self, scroll: usize) -> DropdownLayout {
        self.scroll = scroll;
        self
    }

    /// How many options the open list shows, and whether it opens above the box.
    fn fit(&self) -> (usize, bool) {
        let mut wanted = self.count.min(MAX_VISIBLE_OPTIONS);
        let height = self.option_pitch();
        if wanted == 0 || height <= 0.0 {
            return (wanted, false);
        }
        if self.max_height.is_finite() {
            wanted = wanted.min(((self.max_height / height).floor() as usize).max(1));
        }
        let rows = |space: f32| (space.max(0.0) / height).floor() as usize;
        if self.down {
            // Fewer options only where the window itself cannot hold them.
            let room = rows(self.window_height).saturating_sub(2).max(1);
            return (wanted.min(room), false);
        }
        let below =
            rows(self.window_height - (self.bounds.y + self.bounds.height + self.field_gap()));
        if below >= wanted {
            return (wanted, false);
        }
        let above = rows(self.bounds.y - self.field_gap());
        if above > below {
            (above.max(1).min(wanted), true)
        } else {
            (below.max(1).min(wanted), false)
        }
    }

    /// The number of options the open list shows.
    pub fn visible(&self) -> usize {
        self.fit().0
    }

    /// The index of the first option shown: the scroll offset kept within the list.
    pub fn first(&self) -> usize {
        self.scroll.min(self.count - self.visible())
    }

    /// The rectangle of option `index` in the open list; meaningful for the shown ones.
    pub fn option(&self, index: usize) -> Rect {
        let list = self.list();
        let pitch = self.option_pitch();
        let inset = if self.compact {
            (2.5 * self.scale).min(list.width / 2.0)
        } else {
            0.0
        };
        let pad = self.padding();
        Rect {
            x: list.x + inset + pad,
            y: list.y + pad + self.offset_of(index) + inset,
            width: list.width - 2.0 * (inset + pad),
            height: if self.noted.is_some() {
                self.height_of(index)
            } else {
                (pitch - 2.0 * inset).max(0.0)
            },
        }
    }

    /// The whole open list.
    pub fn list(&self) -> Rect {
        let (visible, above) = self.fit();
        let options = match self.noted {
            Some(_) => {
                let first = self.scroll.min(self.count - visible);
                (first..first + visible).map(|i| self.height_of(i)).sum()
            }
            None => self.option_pitch() * visible as f32,
        };
        let height = options + 2.0 * self.padding();
        Rect {
            x: self
                .padded
                .map_or(self.bounds.x + self.bounds.width - self.list_width, |p| p.x),
            y: if above {
                self.bounds.y - height - self.field_gap()
            } else {
                self.bounds.y + self.bounds.height + self.field_gap()
            },
            width: self.list_width,
            height,
        }
    }

    /// The option of the open list under the point.
    pub fn option_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.list().contains(x, y) || self.option_pitch() <= 0.0 {
            return None;
        }
        let top = self.list().y + self.padding();
        if y < top {
            return None;
        }
        let slot = match self.noted {
            Some(_) => (self.first()..self.count)
                .take_while(|i| top + self.offset_of(*i) + self.height_of(*i) <= y)
                .count(),
            None => ((y - top) / self.option_pitch()) as usize,
        };
        let index = self.first() + slot;
        (slot < self.visible() && index < self.count).then_some(index)
    }
}

/// A dropdown's state on the update thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dropdown {
    count: usize,
    selected: usize,
    highlight: usize,
    /// The first option an open list shows.
    scroll: usize,
    open: bool,
    focused: bool,
}

impl Dropdown {
    /// A dropdown over `count` options with `selected` chosen (clamped).
    pub fn new(count: usize, selected: usize) -> Dropdown {
        let selected = selected.min(count.saturating_sub(1));
        Dropdown {
            count,
            selected,
            highlight: selected,
            scroll: 0,
            open: false,
            focused: false,
        }
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Whether the dropdown has keyboard focus (draws the focus ring).
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// The number of options.
    pub fn count(&self) -> usize {
        self.count
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The option an open list highlights.
    pub fn highlight(&self) -> usize {
        self.highlight
    }

    /// The first option an open list shows (before clamping to the layout).
    pub fn scroll(&self) -> usize {
        self.scroll
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Selects `index` (clamped) without reporting an action.
    pub fn set(&mut self, index: usize) {
        self.selected = index.min(self.count.saturating_sub(1));
        self.highlight = self.selected;
    }

    /// Reconciles an external change without dropping the open list or keyboard focus.
    pub fn reconcile(&mut self, count: usize, selected: usize) {
        let last = count.saturating_sub(1);
        let selected = selected.min(last);
        if self.highlight == self.selected {
            self.highlight = selected;
        } else {
            self.highlight = self.highlight.min(last);
        }
        self.count = count;
        self.selected = selected;
        self.scroll = self.scroll.min(last);
        if count == 0 {
            self.close();
        }
    }

    fn close(&mut self) {
        self.open = false;
        self.highlight = self.selected;
    }

    fn open(&mut self, layout: &DropdownLayout) {
        if self.count > 0 {
            self.open = true;
            self.highlight = self.selected;
            self.reveal(self.selected, layout);
        }
    }

    /// Scrolls the least that shows option `index`.
    fn reveal(&mut self, index: usize, layout: &DropdownLayout) {
        let visible = layout.visible().max(1);
        if index < self.scroll {
            self.scroll = index;
        } else if index >= self.scroll + visible {
            self.scroll = index + 1 - visible;
        }
        self.scroll = self.scroll.min(self.count.saturating_sub(visible));
    }

    fn scroll_by(&mut self, lines: f32, layout: &DropdownLayout) {
        if !self.open || lines == 0.0 || lines.is_nan() {
            return;
        }
        // At least one option per wheel event, however small the delta.
        let steps = (lines.round() as isize).abs().max(1) * lines.signum() as isize;
        let last = self.count.saturating_sub(layout.visible());
        self.scroll = self.scroll.saturating_add_signed(steps).min(last);
    }

    fn choose(&mut self, index: usize) -> Option<DropdownAction> {
        let changed = index != self.selected && index < self.count;
        if changed {
            self.selected = index;
        }
        self.close();
        changed.then_some(DropdownAction::Selected(index))
    }

    fn step(&mut self, forward: bool, layout: &DropdownLayout) -> Option<DropdownAction> {
        let from = if self.open {
            self.highlight
        } else {
            self.selected
        };
        let to = if forward {
            (from + 1).min(self.count.saturating_sub(1))
        } else {
            from.saturating_sub(1)
        };
        if self.open {
            self.highlight = to;
            self.reveal(to, layout);
            None
        } else if to != self.selected && self.count > 0 {
            self.selected = to;
            self.highlight = to;
            Some(DropdownAction::Selected(to))
        } else {
            None
        }
    }

    /// Applies `input`; `layout` places the box and list for pointer input. Does not
    /// allocate.
    pub fn input(
        &mut self,
        input: DropdownInput,
        layout: &DropdownLayout,
    ) -> Option<DropdownAction> {
        let layout = &layout.scrolled(self.scroll);
        match input {
            DropdownInput::Up => self.step(false, layout),
            DropdownInput::Down => self.step(true, layout),
            DropdownInput::Scroll { lines } => {
                self.scroll_by(lines, layout);
                None
            }
            DropdownInput::Activate => {
                if self.open {
                    self.choose(self.highlight)
                } else {
                    self.open(layout);
                    None
                }
            }
            DropdownInput::Back => {
                self.close();
                None
            }
            DropdownInput::PointerMove { x, y } => {
                if self.open
                    && let Some(index) = layout.option_at(x, y)
                {
                    self.highlight = index;
                }
                None
            }
            DropdownInput::PointerPress { x, y } => {
                if self.open {
                    match layout.option_at(x, y) {
                        Some(index) => self.choose(index),
                        None => {
                            self.close();
                            None
                        }
                    }
                } else {
                    if layout.bounds.contains(x, y) {
                        self.open(layout);
                    }
                    None
                }
            }
        }
    }
}

/// The draw side of [`Dropdown`]. The option texts are laid out when the view is made and
/// when the scale changes.
pub struct DropdownView {
    theme: Theme,
    type_setter: Typesetter,
    scale: f32,
    options: Vec<Line>,
    /// Full-width list labels for a searchable row used in a toolbar card.
    pin_options: Vec<Line>,
    pin_layout: Option<(f32, f32)>,
    chip_line: Line,
    chip_layout: Option<(usize, Face, f32)>,
    /// The width the options are cut to with an ellipsis (ADR-0210), pixels; infinite
    /// until the first draw.
    width: f32,
    list: ListMotion,
    pin_list: ListMotion,
    compact: bool,
    /// Lines an option wraps to before it is cut with an ellipsis.
    lines: u32,
    /// The searchable popup that replaces the plain list ([`DropdownView::with_picker`]),
    /// and what it shows: the last frame given, kept while the popup fades out.
    picker: Option<PickerView>,
    frame: PickerFrame,
    selection: Option<SelectionMotion>,
    /// The texts of options with notes, drawn where the layout has them.
    noted: Option<Box<Noted>>,
}

#[derive(Default)]
struct ListMotion {
    open: Towards,
    shown: f32,
    seen: bool,
    scroll: super::ListScroll,
}

#[derive(Clone, Copy)]
struct SelectionMotion {
    from: usize,
    to: usize,
    since: u64,
}

/// How far the list slides while it opens, in reference units.
const LIST_SLIDE: f32 = 8.0;

impl std::fmt::Debug for DropdownView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DropdownView")
            .field("options", &self.options.len())
            .finish_non_exhaustive()
    }
}

impl DropdownView {
    /// `options` are the localised option labels. Lays them out once: call it off the hot
    /// paths.
    pub fn new<S: AsRef<str>>(
        registry: Arc<FontRegistry>,
        theme: Theme,
        options: &[S],
    ) -> DropdownView {
        let mut view = DropdownView {
            type_setter: Typesetter::new(registry, theme.font_weight),
            scale: 1.0,
            options: options.iter().map(|o| Line::new(o.as_ref())).collect(),
            width: f32::INFINITY,
            pin_options: options.iter().map(|o| Line::new(o.as_ref())).collect(),
            pin_layout: None,
            chip_line: Line::new(""),
            chip_layout: None,
            list: ListMotion::default(),
            pin_list: ListMotion::default(),
            compact: false,
            lines: 1,
            picker: None,
            frame: PickerFrame::default(),
            selection: None,
            noted: None,
            theme,
        };
        view.lay_out();
        view.prepare_chip_line();
        view
    }

    /// The view whose options have `notes` under their names and numbers at the right: the
    /// box and the open list of a [`DropdownLayout`] made for notes show them. Call it off
    /// the hot paths.
    pub fn with_notes(mut self, registry: Arc<FontRegistry>, notes: &OptionNotes) -> DropdownView {
        if !notes.is_empty() {
            let names: Vec<&str> = self.options.iter().map(|l| l.text.as_str()).collect();
            let noted = Noted::new(registry, &self.theme, &names, notes);
            self.noted = Some(Box::new(noted));
        }
        self
    }

    /// The numbers of the options that follow something outside the list.
    pub fn set_live(&mut self, live: [u32; LIVE_VALUES]) {
        if let Some(noted) = &mut self.noted {
            noted.set_live(&self.theme, live);
        }
    }

    /// The number option `index` shows at its right.
    #[cfg(test)]
    pub(crate) fn number(&self, index: usize) -> &str {
        self.noted.as_ref().map_or("", |n| n.number(index))
    }

    /// The view with options that wrap to `lines` lines before they are cut: the box and
    /// the list's rows must be tall enough for them.
    pub fn with_lines(mut self, lines: u32) -> DropdownView {
        self.lines = lines.max(1);
        self.lay_out();
        self
    }

    /// The view whose open list is the searchable popup of `labels` ([`SearchList`]) instead
    /// of the plain list. Lays the popup's texts out once: call it off the hot paths.
    ///
    /// [`SearchList`]: super::search_list::SearchList
    pub fn with_picker(
        mut self,
        registry: Arc<FontRegistry>,
        labels: &PickerLabels,
    ) -> DropdownView {
        self.picker = Some(PickerView::new(registry, self.theme, labels));
        self.pin_options = self
            .options
            .iter()
            .map(|line| Line::new(&line.text))
            .collect();
        self
    }

    /// Gives a view with a searchable popup the options' `labels` and their `sources` to
    /// show, from the update side: its own options and the popup's lines are made again when
    /// they are not the ones laid out (allocates then, once per new list). Without a popup
    /// it does nothing.
    pub fn set_picker_texts(&mut self, labels: &Arc<[Box<str>]>, sources: &Arc<[Box<str>]>) {
        let Some(picker) = &mut self.picker else {
            return;
        };
        if picker.sync(labels, sources) {
            self.options = labels.iter().map(|t| Line::new(t)).collect();
            self.pin_options = labels.iter().map(|t| Line::new(t)).collect();
            self.pin_layout = None;
            self.lay_out();
            self.prepare_chip_line();
        }
    }

    /// [`DropdownView::set_picker_texts`] for a view being built.
    pub fn with_picker_texts(
        mut self,
        labels: &Arc<[Box<str>]>,
        sources: &Arc<[Box<str>]>,
    ) -> DropdownView {
        self.set_picker_texts(labels, sources);
        self
    }

    /// Whether the open list is a searchable popup.
    pub fn has_picker(&self) -> bool {
        self.picker.is_some()
    }

    /// What the searchable popup shows from now on; `None` keeps the last one (the popup
    /// fades out showing it).
    pub fn set_picker_frame(&mut self, frame: Option<PickerFrame>) {
        if let Some(frame) = frame {
            self.frame = frame;
        }
    }

    /// The height of the searchable popup's field and the base of its rows.
    pub fn set_picker_unit(&mut self, unit: f32) {
        if let Some(picker) = &mut self.picker {
            picker.set_unit(unit);
        }
    }

    /// The lines of option `index` as laid out (at the width of the last draw, or
    /// unbounded before the first).
    pub fn option_lines(&self, index: usize) -> usize {
        self.options
            .get(index)
            .map_or(0, |line| line.layout.lines().len())
    }

    /// How many options it shows.
    pub fn options(&self) -> usize {
        self.options.len()
    }

    /// Warms the reusable chip layout when the options are built, including fonts and
    /// scripts that only occur in user-supplied names.
    fn prepare_chip_line(&mut self) {
        let face = self.theme.semibold_face(pins::CHIP);
        self.chip_line.text.clear();
        self.chip_line.text.push('…');
        self.type_setter.lay_out_face(&mut self.chip_line, face);
        for option in &self.options {
            self.chip_line.text.clone_from(&option.text);
            self.type_setter.lay_out_face(&mut self.chip_line, face);
        }
        self.chip_layout = None;
    }

    pub(crate) fn chip_line(&mut self, index: usize, face: Face, width: f32) -> Option<&Line> {
        let option = self.options.get(index)?;
        let key = (index, face, width);
        if self.chip_layout != Some(key) {
            self.chip_line.text.clone_from(&option.text);
            self.type_setter
                .lay_out_ellipsis(&mut self.chip_line, face, width, 1);
            self.chip_layout = Some(key);
        }
        Some(&self.chip_line)
    }

    /// Whether the list is still showing, opening or closing: the screen draws it over the
    /// rows then, as it does an open one.
    pub fn is_showing(&self) -> bool {
        self.list.shown > 0.0
    }

    pub(crate) fn is_pin_list_showing(&self) -> bool {
        self.pin_list.shown > 0.0
    }

    pub(crate) fn clear_pin_list(&mut self) {
        self.pin_list = ListMotion::default();
    }

    /// Draws with `theme`'s colours from now on: the settings screen's, which follows the
    /// colour scheme, whichever thread made this view.
    pub fn set_theme(&mut self, theme: &Theme) {
        self.theme = *theme;
        if let Some(picker) = &mut self.picker {
            picker.set_theme(theme);
        }
    }

    /// Lays the options out, one wider than the box cut with an ellipsis (ADR-0210).
    /// Lays the options out again when the box of `layout` needs another width or scale.
    fn fit(&mut self, layout: &DropdownLayout) {
        // The chevron at the right keeps its room, and a pad of its own.
        let width = layout.bounds.width
            - 2.0 * self.theme.widget_pad * layout.scale
            - self.theme.caption_size * layout.scale * 1.3;
        if layout.scale != self.scale || width != self.width || layout.compact != self.compact {
            self.compact = layout.compact;
            self.scale = layout.scale;
            self.width = width;
            self.lay_out();
        }
    }

    /// Option `index` as the box of `layout` shows it, laid out as its next draw would: the
    /// stable interface's settings panel writes it on a strip of its own (ADR-0320).
    pub(crate) fn shown_line(&mut self, index: usize, layout: &DropdownLayout) -> Option<&Line> {
        self.fit(layout);
        self.options.get(index)
    }

    fn lay_out(&mut self) {
        let face = self.theme.caption_face(self.scale);
        let lines = if self.compact { 1 } else { self.lines };
        for option in &mut self.options {
            self.type_setter
                .lay_out_ellipsis(option, face, self.width, lines);
        }
    }

    /// Asks `glyphs` for every glyph of every option. Returns how many are not ready yet.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        let own = self
            .options
            .iter()
            .chain(&self.pin_options)
            .flat_map(|line| line.layout.glyphs())
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
            .count();
        own + self.picker.as_ref().map_or(0, |p| p.request_glyphs(glyphs))
            + self.noted.as_ref().map_or(0, |n| n.request_glyphs(glyphs))
    }

    /// Writes the dropdown into `shapes` and its texts into `text`; the list only while
    /// open. Allocation-free once warm and once the batches have room.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        state: &Dropdown,
        layout: &DropdownLayout,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        self.push_with_list(
            shapes, text, glyphs, state, layout, opacity, white, now_ns, true,
        );
    }

    /// Draws a plain list even if this row uses a searchable picker in the settings panel.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push_plain(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        state: &Dropdown,
        layout: &DropdownLayout,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        self.push_with_list(
            shapes, text, glyphs, state, layout, opacity, white, now_ns, false,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn push_with_list(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        state: &Dropdown,
        layout: &DropdownLayout,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
        searchable: bool,
    ) {
        self.fit(layout);
        let layout = &layout.scrolled(state.scroll);
        if layout.is_noted()
            && let Some(noted) = &mut self.noted
        {
            noted.lay_out(&self.theme, layout.bounds.width, layout.scale);
        }
        let noted = self.noted.as_deref().filter(|_| layout.is_noted());
        let theme = &self.theme;
        let pad = theme.widget_pad * layout.scale;
        let box_fill = if state.open {
            theme.button_hover_fill
        } else {
            theme.button_fill
        };
        let s = layout.scale;
        let boxed = faded(box_fill, opacity);
        if layout.compact {
            surfaces::button(shapes, white, &layout.bounds, boxed, theme, s);
        } else {
            draw(shapes, white, &layout.bounds, boxed, Look::Round, theme, s);
        }
        if state.focused {
            push_focus_ring(shapes, white, &layout.bounds, theme, s, opacity);
        }
        let slide = Theme::ns(theme.control_slide_ms);
        let selection = self.selection.get_or_insert(SelectionMotion {
            from: state.selected,
            to: state.selected,
            since: now_ns,
        });
        if selection.to != state.selected {
            *selection = SelectionMotion {
                from: selection.to,
                to: state.selected,
                since: now_ns,
            };
        }
        let mix = if selection.from == selection.to {
            1.0
        } else {
            ease_out_cubic(progress(selection.since, now_ns, slide))
        };
        let side = theme.caption_size * s * 1.3;
        let chevron_x = layout.bounds.x + layout.bounds.width - pad - side * 0.85;
        let draw_value =
            |text: &mut SpriteBatch, glyphs: &mut GlyphCache, index: usize, alpha, rise| {
                if let Some(noted) = noted {
                    let travel = if theme.animations == Animations::Full {
                        3.0 * s
                    } else {
                        0.0
                    };
                    let rect = Rect {
                        y: layout.bounds.y + rise * travel,
                        ..layout.bounds
                    };
                    let opacity = opacity * alpha;
                    noted.push_box(text, glyphs, theme, index, &rect, chevron_x, s, opacity);
                } else if let Some(line) = self.options.get(index) {
                    let room = (layout.bounds.height - line.layout.height()).max(0.0) / 2.0;
                    let travel = if theme.animations == Animations::Full {
                        (3.0 * s).min(room)
                    } else {
                        0.0
                    };
                    let rect = Rect {
                        y: layout.bounds.y + rise * travel,
                        ..layout.bounds
                    };
                    push_left(
                        text,
                        line,
                        &rect,
                        pad,
                        faded(theme.text, opacity * alpha),
                        glyphs,
                        theme,
                    );
                }
            };
        if mix < 1.0 {
            draw_value(text, glyphs, selection.from, 1.0 - mix, -mix);
        }
        draw_value(text, glyphs, selection.to, mix, 1.0 - mix);
        // The chevron points down while closed and up while open.
        let chevron = Rect {
            x: chevron_x,
            width: side,
            ..layout.bounds
        };
        let icon = if state.open {
            Icon::ChevronUp
        } else {
            Icon::Chevron
        };
        push_icon(
            text,
            glyphs,
            &chevron,
            1.0,
            faded(theme.disabled_text, opacity),
            icon,
            theme,
        );
        let motion = if layout.compact {
            &mut self.pin_list
        } else {
            &mut self.list
        };
        let duration = if theme.animations == Animations::Off {
            0
        } else if layout.compact {
            // The toolbar's one popup motion (ADR-0233).
            Theme::ns(crate::popup_motion::duration_ms(theme, state.open))
        } else {
            slide
        };
        let easing = if layout.compact {
            crate::popup_motion::shown
        } else {
            ease_out_cubic
        };
        if !motion.seen {
            motion.seen = true;
            if !layout.compact {
                motion.open = Towards::rest(f32::from(state.open), now_ns);
            }
        }
        motion
            .open
            .aim(f32::from(state.open), now_ns, duration, easing);
        let open = motion.open.at(now_ns, duration, easing);
        motion.shown = open;
        if open <= 0.0 {
            motion.scroll.reset();
            if searchable && let Some(picker) = &mut self.picker {
                picker.reset_scroll();
            }
            return;
        }
        let opacity = opacity
            * if layout.compact {
                // Ahead of the movement, as every popup's (ADR-0283).
                crate::popup_motion::Pose::at(theme, open, s).alpha
            } else {
                open
            };
        if searchable && let Some(picker) = &mut self.picker {
            // The popup starts a little nearer the box and settles away from it, too.
            let dy = (open - 1.0) * LIST_SLIDE * s;
            let frame = self.frame;
            picker.push(
                shapes,
                text,
                glyphs,
                &frame,
                &layout.bounds,
                s,
                opacity,
                dy,
                white,
                now_ns,
            );
            return;
        }
        // The list starts a little nearer the box and settles away from it.
        let list = layout.list();
        let below = list.y >= layout.bounds.y;
        let mark = (shapes.len(), text.len());
        let rise = if !layout.compact {
            (open - 1.0) * LIST_SLIDE * s
        } else {
            (open - 1.0) * theme.toolbar_popup_slide * s
        };
        let dy = rise * if below { 1.0 } else { -1.0 };
        let moved = |rect: Rect| Rect {
            y: rect.y + dy,
            ..rect
        };
        // Toolbar lists use the panel material with a dense fill under their text.
        let popup = faded(
            Color {
                a: 1.0,
                ..theme.widget_popup_fill
            },
            opacity,
        );
        if layout.compact {
            let rect = moved(list);
            let plate = slam_render::shape::Shape {
                radius: theme.panel_radius * s,
                ..slam_render::shape::Shape::new(
                    white.texture,
                    white.uv,
                    [rect.x, rect.y],
                    [rect.width, rect.height],
                    popup,
                )
            };
            surfaces::fill(shapes, &plate, surfaces::Surface::Popup, theme);
            surfaces::rim(shapes, &plate, theme, s);
        } else {
            draw(shapes, white, &moved(list), popup, Look::Panel, theme, s);
        }
        let options = if layout.compact && !self.pin_options.is_empty() {
            let width = (layout.option(0).width - 4.5 * pad).max(0.0);
            if self.pin_layout != Some((s, width)) {
                self.pin_layout = Some((s, width));
                let face = theme.caption_face(s);
                for option in &mut self.pin_options {
                    self.type_setter.lay_out_ellipsis(option, face, width, 1);
                }
            }
            &self.pin_options
        } else {
            &self.options
        };
        let first = layout.first();
        let lag = motion
            .scroll
            .lag(first, now_ns, Theme::ns(theme.control_slide_ms));
        let area = moved(list);
        // One option more on each side while the list slides.
        let from = first.saturating_sub(1);
        let to = (first + layout.visible() + 1).min(layout.count);
        for i in from..to {
            let Some(line) = options.get(i) else {
                break;
            };
            let mut rect = moved(layout.option(i));
            rect.y -= lag * layout.option_pitch();
            let fade = super::row_fade(area.y, area.y + area.height, rect.y, rect.height);
            if fade <= 0.0 {
                continue;
            }
            let opacity = opacity * fade;
            if let Some(noted) = noted {
                noted.push_item(
                    shapes,
                    text,
                    glyphs,
                    theme,
                    i,
                    &rect,
                    i == state.highlight,
                    i == state.selected,
                    s,
                    opacity,
                    white,
                );
                continue;
            }
            let selected = layout.compact && i == state.selected;
            if i == state.highlight || selected {
                let fill = faded(theme.button_hover_fill, opacity);
                if layout.compact {
                    surfaces::button(shapes, white, &rect, fill, theme, s);
                } else {
                    draw(shapes, white, &rect, fill, Look::Round, theme, s);
                }
            }
            if selected {
                let mark = Rect {
                    x: rect.x + pad,
                    width: 1.5 * pad,
                    ..rect
                };
                push_icon(
                    text,
                    glyphs,
                    &mark,
                    1.0,
                    faded(theme.control_accent, opacity),
                    Icon::Check,
                    theme,
                );
            }
            push_left(
                text,
                line,
                &rect,
                if layout.compact { 3.0 * pad } else { pad },
                faded(theme.text, opacity),
                glyphs,
                theme,
            );
        }
        super::push_list_thumb(
            shapes,
            white,
            &area,
            first as f32 + lag,
            layout.visible(),
            layout.count,
            pad * 0.5,
            faded(theme.disabled_text, opacity * THUMB_OPACITY),
            s,
        );
        if layout.compact {
            // A toolbar list also grows from the box, as every toolbar popup does
            // (ADR-0233).
            let bounds = layout.bounds;
            let pivot = [
                bounds.x + bounds.width / 2.0,
                if below {
                    bounds.y + bounds.height
                } else {
                    bounds.y
                },
            ];
            crate::popup_motion::Pose::at(theme, open, s)
                .size_only()
                .apply(shapes, text, mark, pivot);
        }
    }
}

/// How opaque the thin thumb of a list that scrolls is.
pub(super) const THUMB_OPACITY: f32 = 0.6;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_list_rows_have_space_between_them_and_keep_their_hit_regions() {
        let bounds = Rect {
            x: 210.0,
            y: 170.0,
            width: 134.0,
            height: 36.0,
        };
        let layout = DropdownLayout::new(bounds, 14, 1.0)
            .within(720.0)
            .compact_list(260.0)
            .scrolled(3);
        let first = layout.first();
        let top = layout.option(first);
        let next = layout.option(first + 1);
        assert!(top.height < bounds.height);
        assert!(next.y > top.y + top.height);
        assert!(top.x < bounds.x);
        assert_eq!(
            layout.list().x + layout.list().width,
            bounds.x + bounds.width
        );
        let [x, y] = next.centre();
        assert_eq!(layout.option_at(x, y), Some(first + 1));
    }
    use crate::theme::ColourScheme;

    #[test]
    fn options_wider_than_the_box_end_with_an_ellipsis() {
        let registry = Arc::new(FontRegistry::with_builtin());
        let long = "0: Xiaomi Corporation - Mi Monitor - DP-2 (1920x1080)";
        let mut view = DropdownView::new(registry, Theme::default(), &[long, "Default"]);
        view.scale = 1.0;
        view.width = 120.0;
        view.lay_out();
        assert_eq!(view.options[0].text, long);
        assert_eq!(view.options[1].text, "Default");
        let cut = &view.options[0].layout;
        assert!(cut.width() <= 120.0 + 0.01);
        assert!(cut.width() > 80.0);
        assert_eq!(cut.lines().len(), 1);
        // The short one is laid out whole.
        let mut whole = Line::new("Default");
        view.type_setter
            .lay_out_face(&mut whole, view.theme.caption_face(1.0));
        assert_eq!(
            view.options[1].layout.glyphs().len(),
            whole.layout.glyphs().len()
        );
    }

    #[test]
    fn options_use_the_caption_face() {
        let registry = Arc::new(FontRegistry::with_builtin());
        let text = "Ranked and approved maps only";
        let mut view = DropdownView::new(registry, Theme::default(), &[text]);
        view.scale = 1.0;
        view.lay_out();
        let caption = view.options[0].layout.width();
        let mut plain = Line::new(text);
        let size = view.theme.caption_size;
        view.type_setter.lay_out(&mut plain, size);
        // The caption face is never wider than the default one.
        assert!(caption <= plain.layout.width());
    }

    #[test]
    fn the_screen_gives_its_theme() {
        let registry = Arc::new(FontRegistry::with_builtin());
        let mut view = DropdownView::new(registry, Theme::default(), &["a"]);
        view.set_theme(&Theme::new(ColourScheme::Orange, 1.0));
        assert_eq!(view.theme.scheme, ColourScheme::Orange);
    }

    #[test]
    fn a_list_forced_below_never_flips_above_and_keeps_its_options() {
        let bounds = Rect {
            x: 10.0,
            y: 640.0,
            width: 200.0,
            height: 40.0,
        };
        let flipping = DropdownLayout::new(bounds, 8, 1.0).within(720.0);
        assert!(flipping.list().y < bounds.y, "the plain layout flips above");
        let below = DropdownLayout::new(bounds, 8, 1.0).below(720.0);
        assert_eq!(below.visible(), 8, "all the options, whatever the room");
        assert_eq!(below.list().y, bounds.y + bounds.height);
        assert!(
            below
                .option_at(20.0, bounds.y + bounds.height + 5.0)
                .is_some()
        );
        // Only a window that cannot hold the list makes it shorter.
        let tiny = DropdownLayout::new(bounds, 8, 1.0).below(160.0);
        assert!(tiny.visible() < 8 && tiny.visible() >= 1);
    }

    #[test]
    fn a_wrapping_view_shows_a_long_option_on_two_lines() {
        let registry = Arc::new(FontRegistry::with_builtin());
        let long = "1: A monitor with a very long name that cannot fit its box in one line";
        let mut view =
            DropdownView::new(registry, Theme::default(), &[long, "Short"]).with_lines(2);
        view.scale = 1.0;
        view.width = 180.0;
        view.lay_out();
        assert_eq!(view.option_lines(0), 2);
        assert_eq!(view.option_lines(1), 1);
        let mut one = DropdownView::new(
            Arc::new(FontRegistry::with_builtin()),
            Theme::default(),
            &[long],
        );
        one.scale = 1.0;
        one.width = 180.0;
        one.lay_out();
        assert_eq!(one.option_lines(0), 1, "cut with an ellipsis by default");
    }
}
