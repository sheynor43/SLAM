//! Editing text in the panel: the search box, the rename field and the value being typed
//! (ADR-0210): the keys of a browser's text box, the pointer placing the caret, selecting by
//! dragging and by a double click, and the clipboard. The text of a field is measured on the
//! update thread ([`EditMeasure`]) so the pointer can find the character under it.

use std::sync::Arc;

use slam_text::FontRegistry;

use super::*;
use crate::menu::view::{Face, Line, Typesetter};
use crate::widgets::edit_line::{self, Stops, follow};
use crate::widgets::{EditKey, Move, Selection};

/// How long a second press counts as a double click, nanoseconds.
const DOUBLE_CLICK_NS: u64 = 450_000_000;
/// How far the second press of a double click may be from the first, reference pixels.
const DOUBLE_CLICK_PX: f32 = 6.0;
/// The room kept between the caret and the edge of a scrolled field, reference pixels.
const CARET_MARGIN: f32 = 2.0;
/// Each character's width where nobody measured the text (tests).
const FALLBACK_ADVANCE: f32 = 10.0;

/// Where the keys of a text field go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EditTarget {
    Search,
    Rename,
    /// The value being typed into row `0`.
    Value(usize),
}

/// A field's text as measured: where each character boundary lies.
#[derive(Clone, Debug, PartialEq, Default)]
pub(super) struct Measured {
    pub(super) stops: Stops,
    text: SearchQuery,
    scale: f32,
    /// The stops come from [`EditMeasure`], not from the fallback.
    real: bool,
}

impl Measured {
    fn current(&self, text: &SearchQuery, scale: f32) -> bool {
        self.scale == scale && self.text == *text
    }

    fn set_fallback(&mut self, text: &SearchQuery, scale: f32) {
        if !self.current(text, scale) {
            self.stops = Stops::fixed(text.as_str(), FALLBACK_ADVANCE * scale);
            self.text = *text;
            self.scale = scale;
        }
    }
}

fn query_of(text: &str) -> SearchQuery {
    let mut query = SearchQuery::default();
    for c in text.chars() {
        if !query.push(c) {
            break;
        }
    }
    query
}

impl SettingsScreen {
    /// Where typed keys go now, `None` while something else listens.
    pub(super) fn edit_target(&self) -> Option<EditTarget> {
        if self.conflict.is_some() || self.listening_row().is_some() {
            return None;
        }
        if let Some(row) = self.editing_row() {
            return Some(EditTarget::Value(row));
        }
        if self.rename.is_some() {
            return Some(EditTarget::Rename);
        }
        if self.open_picker().is_some() {
            return None;
        }
        Some(EditTarget::Search)
    }

    /// Where the caret of the field that has the keys is, for an input method's
    /// composition (ADR-0315): the search's or the rename field's. `None` while a number is
    /// typed into a row, or something else listens.
    pub fn text_caret(
        &self,
        layout: &SettingsLayout,
    ) -> Option<crate::widgets::composition::Caret> {
        let target = self.edit_target()?;
        let field = self.edit_window(target, layout)?;
        let theme = &layout.theme;
        let (m, head, scroll, font_size, surface) = match target {
            EditTarget::Search => (
                &self.search_m,
                self.search_sel.head(),
                self.search_scroll,
                theme.settings_search_size * layout.scale,
                theme.button_fill,
            ),
            EditTarget::Rename => {
                let rename = self.rename.as_ref()?;
                (
                    &self.rename_m,
                    rename.field.selection().head(),
                    rename.field.scroll(),
                    theme.caption_face(layout.scale).size,
                    theme.bg[2],
                )
            }
            EditTarget::Value(_) => return None,
        };
        Some(crate::widgets::composition::Caret {
            field,
            x: field.x + m.stops.x(head) - scroll,
            font_size,
            surface: slam_render::Color { a: 1.0, ..surface },
        })
    }

    /// The caret and selection of the search box.
    pub fn search_selection(&self) -> &Selection {
        &self.search_sel
    }

    /// How far the search text is scrolled in its box, pixels.
    pub fn search_scroll(&self) -> f32 {
        self.search_scroll
    }

    /// Whether a caret is being edited where Delete should erase a character: a field with
    /// the keys that is not the empty or unfocused search box.
    pub fn has_caret(&self) -> bool {
        match self.edit_target() {
            Some(EditTarget::Search) => self.search_focus && !self.search.is_empty(),
            Some(_) => true,
            None => false,
        }
    }

    /// Takes the text a copy or cut left for the clipboard.
    pub fn take_clip(&mut self) -> Option<SearchQuery> {
        self.clip_out.take()
    }

    /// Puts `text` in place of the selection of the field that has the keys (a paste).
    /// Does not allocate.
    pub fn paste(&mut self, text: &str) {
        match self.edit_target() {
            Some(EditTarget::Search) => {
                self.search_focus = true;
                self.search_insert(text);
            }
            Some(EditTarget::Rename) => {
                if let Some(rename) = &mut self.rename
                    && rename.field.paste(text).is_some()
                    && self.rename_error.take().is_some()
                {
                    rename.field.set_error(false);
                    self.recompute_slots();
                }
            }
            Some(EditTarget::Value(row)) => match &mut self.widgets[row] {
                RowWidget::Slider(s) => {
                    s.paste_edit(text);
                }
                RowWidget::Numbers(n) => {
                    n.paste(text);
                }
                _ => {}
            },
            None => {}
        }
    }

    /// Types `text` into the search in place of the selection.
    pub(super) fn search_insert(&mut self, text: &str) {
        let began = self.search.is_empty();
        let text = if began { text.trim_start() } else { text };
        if self.search_sel.insert(&mut self.search, text) {
            if began {
                self.before_search = self.scroll;
            }
            self.refilter();
        }
    }

    /// Sets the search to `query` with the caret after it.
    pub(super) fn set_search(&mut self, query: SearchQuery) {
        self.search = query;
        self.search_sel.to_end(query.as_str());
        self.search_scroll = 0.0;
    }

    /// The selected text of the field that has the keys.
    fn selected_text(&self) -> Option<&str> {
        match self.edit_target()? {
            EditTarget::Search => Some(self.search_sel.selected(self.search.as_str())),
            EditTarget::Rename => self.rename.as_ref().map(|r| r.field.selected_text()),
            EditTarget::Value(row) => match &self.widgets[row] {
                RowWidget::Slider(s) => s.edit().map(|e| e.selected_text()),
                RowWidget::Numbers(n) => n.edit().map(|e| e.selected_text()),
                _ => None,
            },
        }
    }

    /// The whole of what an edit input does; `None` when it is not an editing input here.
    pub(super) fn edit_input(
        &mut self,
        input: SettingsInput,
        layout: &SettingsLayout,
    ) -> Option<Option<SettingsAction>> {
        let target = self.edit_target();
        match input {
            SettingsInput::Copy | SettingsInput::Cut => {
                if let Some(text) = self.selected_text().filter(|t| !t.is_empty()) {
                    self.clip_out = Some(query_of(text));
                    if input == SettingsInput::Cut {
                        return Some(self.edit_key(EditKey::Delete { word: false }, layout));
                    }
                }
                Some(None)
            }
            // The arrows move the caret where it is being edited; in the search box only
            // while it has the keys, else they walk the rows as ever.
            SettingsInput::Left
            | SettingsInput::Right
            | SettingsInput::FineLeft
            | SettingsInput::FineRight => {
                let caret = match target? {
                    EditTarget::Search => self.search_focus && !self.search.is_empty(),
                    _ => true,
                };
                if !caret {
                    return None;
                }
                let extend = matches!(input, SettingsInput::FineLeft | SettingsInput::FineRight);
                let by = if matches!(input, SettingsInput::Left | SettingsInput::FineLeft) {
                    Move::Left
                } else {
                    Move::Right
                };
                Some(self.edit_key(EditKey::Move { by, extend }, layout))
            }
            SettingsInput::Edit(key) => {
                if target == Some(EditTarget::Search) && self.search.is_empty() {
                    return Some(None);
                }
                Some(self.edit_key(key, layout))
            }
            SettingsInput::PointerPress { x, y } => self.edit_press(x, y, layout),
            SettingsInput::PointerMove { x, .. } if self.edit_drag.is_some() => {
                self.edit_drag_to(x, layout);
                Some(None)
            }
            SettingsInput::PointerRelease if self.edit_drag.take().is_some() => Some(None),
            _ => None,
        }
    }

    fn edit_key(&mut self, key: EditKey, layout: &SettingsLayout) -> Option<SettingsAction> {
        match self.edit_target()? {
            EditTarget::Search => {
                self.search_focus = true;
                if key.apply(&mut self.search_sel, &mut self.search) {
                    self.refilter();
                }
                None
            }
            EditTarget::Rename => {
                let rename = self.rename.as_mut()?;
                let none = TextFieldLayout::new(Rect::default(), false, &Theme::default(), 1.0);
                if rename
                    .field
                    .input(TextFieldInput::Edit(key), &none)
                    .is_some()
                    && self.rename_error.take().is_some()
                {
                    rename.field.set_error(false);
                    self.recompute_slots();
                }
                None
            }
            EditTarget::Value(row) => self.route_widget(row, SettingsInput::Edit(key), layout),
        }
    }

    /// The window the text of `target` shows in, pixels.
    fn edit_window(&self, target: EditTarget, layout: &SettingsLayout) -> Option<Rect> {
        match target {
            EditTarget::Search => Some(layout.search_text()),
            EditTarget::Rename => {
                let row = self.rename.as_ref()?.row;
                let field = layout.widget_g(self.slot(row), self.grow[row]);
                Some(TextFieldLayout::new(field, false, &layout.theme, layout.scale).text)
            }
            EditTarget::Value(_) => None,
        }
    }

    /// The press at `x`, `y` in a field that has the keys places the caret (twice in a row,
    /// selects the word) and starts a drag.
    fn edit_press(
        &mut self,
        x: f32,
        y: f32,
        layout: &SettingsLayout,
    ) -> Option<Option<SettingsAction>> {
        if self.open_dropdown().is_some() {
            return None;
        }
        let target = self.edit_target()?;
        let (bounds, own) = match target {
            EditTarget::Search => {
                if self.searching() && layout.search_clear().contains(x, y) {
                    return None;
                }
                (layout.search(), true)
            }
            EditTarget::Rename => {
                let row = self.rename.as_ref()?.row;
                (layout.widget_g(self.slot(row), self.grow[row]), true)
            }
            EditTarget::Value(_) => return None,
        };
        if !own || !bounds.contains(x, y) {
            if target == EditTarget::Search {
                // A press on the rows hands the arrows back to them.
                self.search_focus = false;
            }
            return None;
        }
        let window = self.edit_window(target, layout)?;
        let at = self.offset_at(target, x, &window);
        let double = self.last_press.is_some_and(|(ns, p)| {
            self.now_ns.saturating_sub(ns) <= DOUBLE_CLICK_NS
                && (p[0] - x).abs() <= DOUBLE_CLICK_PX * layout.scale
                && (p[1] - y).abs() <= DOUBLE_CLICK_PX * layout.scale
        });
        self.last_press = if double {
            None
        } else {
            Some((self.now_ns, [x, y]))
        };
        if target == EditTarget::Search {
            self.search_focus = true;
        }
        let key = if double {
            EditKey::SelectWord { at }
        } else {
            self.edit_drag = Some(target);
            EditKey::Place {
                at,
                extend: self.shift_held,
            }
        };
        self.edit_key(key, layout);
        Some(None)
    }

    fn edit_drag_to(&mut self, x: f32, layout: &SettingsLayout) {
        let Some(target) = self.edit_drag else {
            return;
        };
        let Some(window) = self.edit_window(target, layout) else {
            return;
        };
        let at = self.offset_at(target, x, &window);
        self.edit_key(EditKey::Place { at, extend: true }, layout);
    }

    /// The byte offset of the boundary nearest to pixel `x` in the field of `target`.
    fn offset_at(&self, target: EditTarget, x: f32, window: &Rect) -> usize {
        let (m, text, scroll) = match target {
            EditTarget::Search => (&self.search_m, self.search.as_str(), self.search_scroll),
            EditTarget::Rename => {
                let Some(rename) = &self.rename else {
                    return 0;
                };
                (&self.rename_m, rename.field.text(), rename.field.scroll())
            }
            EditTarget::Value(_) => return 0,
        };
        m.stops.offset_at(text, x - window.x + scroll)
    }

    /// Whether the player holds Shift: a press then extends the selection. Set by the
    /// application with each modifier change.
    pub fn set_shift(&mut self, held: bool) {
        self.shift_held = held;
    }

    /// Keeps the fallback measures and the scrolls of the fields current. Called after every
    /// input and tick; does nothing while nothing changed.
    pub(super) fn sync_edit(&mut self, layout: &SettingsLayout) {
        let scale = layout.scale;
        let margin = CARET_MARGIN * scale;
        let search = self.search;
        self.search_m.set_fallback(&search, scale);
        if !self.search_m.real || self.search_m.current(&search, scale) {
            let window = layout.search_text();
            self.search_scroll = follow(
                self.search_scroll,
                self.search_m.stops.x(self.search_sel.head()),
                self.search_m.stops.width(),
                window.width,
                margin,
            );
        }
        let Some(row) = self.rename.as_ref().map(|r| r.row) else {
            return;
        };
        let field = layout.widget_g(self.slot(row), self.grow[row]);
        let inner = TextFieldLayout::new(field, false, &layout.theme, scale)
            .text
            .width;
        let Some(rename) = &mut self.rename else {
            return;
        };
        rename.field.manage_scroll();
        let text = query_of(rename.field.text());
        self.rename_m.set_fallback(&text, scale);
        if !self.rename_m.real || self.rename_m.current(&text, scale) {
            rename
                .field
                .follow_caret(&self.rename_m.stops, inner, margin);
        }
    }
}

/// Measures the text of the panel's fields in the panel's fonts, for the pointer and the
/// scrolling ([`EditMeasure::sync`]). Lives on the update thread, next to the screen.
pub struct EditMeasure {
    type_setter: Typesetter,
    probe: Line,
}

impl EditMeasure {
    pub fn new(registry: Arc<FontRegistry>, theme: &Theme) -> EditMeasure {
        let mut probe = Line::new("");
        probe
            .text
            .reserve(crate::song_select::filter::QUERY_CAPACITY + 1);
        EditMeasure {
            type_setter: Typesetter::new(registry, theme.font_weight),
            probe,
        }
    }

    /// Measures the fields whose text or size changed since they were measured, and lets the
    /// screen scroll them to their carets. Cheap when nothing changed.
    pub fn sync(&mut self, screen: &mut SettingsScreen, layout: &SettingsLayout) {
        let theme = layout.theme;
        let scale = layout.scale;
        screen.sync_edit(layout);
        let search_face = Face {
            size: theme.settings_search_size * scale,
            weight: self.type_setter.weight(),
            width: slam_text::NORMAL_WIDTH,
        };
        let search = screen.search;
        if !screen.search_m.real || !screen.search_m.current(&search, scale) {
            edit_line::measure(
                &mut self.type_setter,
                &mut self.probe,
                search_face,
                search.as_str(),
                &mut screen.search_m.stops,
            );
            screen.search_m.text = search;
            screen.search_m.scale = scale;
            screen.search_m.real = true;
        }
        if let Some(rename) = &screen.rename {
            let text = query_of(rename.field.text());
            if !screen.rename_m.real || !screen.rename_m.current(&text, scale) {
                edit_line::measure(
                    &mut self.type_setter,
                    &mut self.probe,
                    theme.caption_face(scale),
                    text.as_str(),
                    &mut screen.rename_m.stops,
                );
                screen.rename_m.text = text;
                screen.rename_m.scale = scale;
                screen.rename_m.real = true;
            }
        }
        screen.sync_edit(layout);
    }
}
