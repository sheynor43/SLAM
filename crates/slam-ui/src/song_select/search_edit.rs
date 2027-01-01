//! Editing the song select's search like the settings' (ADR-0237): the keys of a text box,
//! the pointer placing the caret, selecting by dragging and by a double click, and the
//! clipboard, all through the settings' editing core ([`Selection`], [`EditKey`] and the
//! measured [`Stops`] of `widgets::edit_line`). The text is measured on the update thread
//! ([`SearchMeasure`]) so the pointer finds the character under it, and the draw side
//! measures the same way.

use std::sync::Arc;

use slam_text::FontRegistry;

use super::filter::SearchQuery;
use super::{SongSelect, SongSelectLayout};
use crate::menu::Rect;
use crate::menu::view::{Face, Line, Typesetter};
use crate::theme::Theme;
use crate::widgets::composition::Caret;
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

/// The search text as measured: where each character boundary lies.
#[derive(Clone, Debug, PartialEq, Default)]
pub(super) struct Measured {
    pub(super) stops: Stops,
    text: SearchQuery,
    scale: f32,
    /// The stops come from [`SearchMeasure`], not from the fallback.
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
            // The text changed: the stops are the fallback's until measured again.
            self.real = false;
        }
    }
}

/// What an edited search field keeps besides its text: the song search's and the mod
/// search's alike.
#[derive(Clone, Debug, Default)]
pub(super) struct FieldState {
    pub(super) sel: Selection,
    pub(super) m: Measured,
    /// How far the text is scrolled in its window, pixels.
    pub(super) scroll: f32,
    /// The last press that was not the second of a double click: when and where.
    last_press: Option<(u64, [f32; 2])>,
    /// The pointer went down in the field and selects as it moves.
    pub(super) drag: bool,
}

impl FieldState {
    /// The byte offset of the boundary of `text` nearest to pixel `x`, the text window
    /// starting at `left`.
    pub(super) fn offset_at(&self, text: &SearchQuery, left: f32, x: f32) -> usize {
        self.m
            .stops
            .offset_at(text.as_str(), x - left + self.scroll)
    }

    /// The key a press at `(x, y)` in the field is: a double click selects the word, a
    /// single one places the caret (extending with `shift`) and starts a drag.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn press(
        &mut self,
        text: &SearchQuery,
        x: f32,
        y: f32,
        left: f32,
        scale: f32,
        shift: bool,
        now_ns: u64,
    ) -> EditKey {
        let at = self.offset_at(text, left, x);
        let double = self.last_press.is_some_and(|(ns, p)| {
            now_ns.saturating_sub(ns) <= DOUBLE_CLICK_NS
                && (p[0] - x).abs() <= DOUBLE_CLICK_PX * scale
                && (p[1] - y).abs() <= DOUBLE_CLICK_PX * scale
        });
        self.last_press = if double { None } else { Some((now_ns, [x, y])) };
        if double {
            EditKey::SelectWord { at }
        } else {
            self.drag = true;
            EditKey::Place { at, extend: shift }
        }
    }

    /// Keeps the fallback measure and the scroll current for a window `width` pixels wide;
    /// does nothing while nothing changed.
    pub(super) fn sync(&mut self, text: &SearchQuery, width: f32, scale: f32) {
        self.m.set_fallback(text, scale);
        if !self.m.real || self.m.current(text, scale) {
            self.sel.clamp(text.as_str());
            self.scroll = follow(
                self.scroll,
                self.m.stops.x(self.sel.head()),
                self.m.stops.width(),
                width,
                CARET_MARGIN * scale,
            );
        }
    }
}

/// `text` as a clipboard text; `None` when there is nothing to copy.
pub(super) fn clip_of(text: &str) -> Option<SearchQuery> {
    let mut clip = SearchQuery::default();
    for c in text.chars() {
        if !clip.push(c) {
            break;
        }
    }
    (!text.is_empty()).then_some(clip)
}

impl SongSelect {
    /// Whether a caret is being edited where Home, End, Delete and the arrows move it: the
    /// search has the keys (typed in or clicked) and holds text. Else they walk the list.
    pub fn has_caret(&self) -> bool {
        // The open mod panel has the keys.
        if self.mods.is_open() {
            return self.mods.has_caret();
        }
        self.filters.is_editing() || (self.search_focus && !self.query.is_empty())
    }

    /// Where the caret of the field that has the keys is (ADR-0315): the song search's,
    /// or the mod panel's while it is open. `None` while a star number is typed, or the
    /// open mod panel takes the letters as its keys.
    pub fn text_caret(&self, layout: &SongSelectLayout, theme: &Theme) -> Option<Caret> {
        if self.mods.is_open() {
            return self.mods.text_caret(&layout.mods, theme);
        }
        if self.filters.is_editing() {
            return None;
        }
        let field = layout.search_text;
        let f = &self.search_field;
        Some(Caret {
            field,
            x: field.x + f.m.stops.x(f.sel.head()) - f.scroll,
            font_size: theme.song_select().song_mock.search_font * layout.scale,
            surface: slam_render::Color {
                a: 1.0,
                ..theme.bg[2]
            },
        })
    }

    /// The caret and selection of the search.
    pub fn search_selection(&self) -> &Selection {
        &self.search_field.sel
    }

    /// How far the search text is scrolled in its box, pixels.
    pub fn search_scroll(&self) -> f32 {
        self.search_field.scroll
    }

    /// Takes the text a copy or cut left for the clipboard.
    pub fn take_clip(&mut self) -> Option<SearchQuery> {
        self.clip_out.take().or_else(|| self.mods.take_clip())
    }

    /// Whether the player holds Shift: a press then extends the selection, and the arrows
    /// select. Set by the application with each modifier change.
    pub fn set_shift(&mut self, held: bool) {
        self.shift_held = held;
        self.mods.set_shift(held);
    }

    /// Puts `text` in place of the selection of the search (a paste). Does not allocate.
    pub fn paste(&mut self, text: &str, layout: &SongSelectLayout) {
        self.type_text(text, layout);
    }

    /// Applies an editing key to the search; whether the text changed.
    pub(super) fn search_edit(&mut self, key: EditKey) -> bool {
        self.search_focus = true;
        let did = key.apply(&mut self.search_field.sel, &mut self.query);
        if did {
            self.refilter();
        }
        did
    }

    /// The search's part of the input: the clipboard, the editing keys while the search has
    /// the keys, and the pointer in its box. `Some(action)` when it took the input.
    pub(super) fn search_input(
        &mut self,
        input: super::SongSelectInput,
        layout: &SongSelectLayout,
    ) -> Option<Option<super::SongSelectAction>> {
        use super::SongSelectInput as I;
        // A star number being typed has the keys: the same editing, on its own text.
        if self.filters.is_editing() {
            let move_key = |by, extend| EditKey::Move { by, extend };
            let key = match input {
                I::Edit(key) => Some(key),
                I::Left => Some(move_key(Move::Left, self.shift_held)),
                I::Right => Some(move_key(Move::Right, self.shift_held)),
                I::Home => Some(move_key(Move::Home, self.shift_held)),
                I::End => Some(move_key(Move::End, self.shift_held)),
                _ => None,
            };
            if let Some(key) = key {
                self.filters.edit_key(key);
                return Some(None);
            }
            if matches!(input, I::Copy | I::Cut) {
                if let Some(clip) = clip_of(self.filters.edit_selected()) {
                    self.clip_out = Some(clip);
                    if input == I::Cut {
                        self.filters.edit_key(EditKey::Delete { word: false });
                    }
                }
                return Some(None);
            }
        }
        match input {
            I::Copy | I::Cut => {
                let text = self.search_field.sel.selected(self.query.as_str());
                if let Some(clip) = clip_of(text) {
                    self.clip_out = Some(clip);
                    if input == I::Cut {
                        self.search_edit(EditKey::Delete { word: false });
                    }
                }
                Some(None)
            }
            I::Left | I::Right if self.has_caret() => {
                let by = if input == I::Left {
                    Move::Left
                } else {
                    Move::Right
                };
                self.search_edit(EditKey::Move {
                    by,
                    extend: self.shift_held,
                });
                Some(None)
            }
            I::Home | I::End if self.has_caret() => {
                let by = if input == I::Home {
                    Move::Home
                } else {
                    Move::End
                };
                self.search_edit(EditKey::Move {
                    by,
                    extend: self.shift_held,
                });
                Some(None)
            }
            I::Edit(key) => {
                // Selecting and moving act on text; an empty search has none.
                if !self.query.is_empty() {
                    self.search_edit(key);
                }
                Some(None)
            }
            I::PointerPress { x, y } => {
                if !layout.search.contains(x, y) || self.filters.covers(&layout.filters, x, y) {
                    // A press elsewhere hands the arrows back to the list.
                    self.search_focus = false;
                    return None;
                }
                self.search_focus = true;
                let key = self.search_field.press(
                    &self.query,
                    x,
                    y,
                    layout.search_text.x,
                    layout.scale,
                    self.shift_held,
                    self.shown_ns,
                );
                self.search_edit(key);
                Some(None)
            }
            I::PointerMove { x, .. } if self.search_field.drag => {
                let at = self
                    .search_field
                    .offset_at(&self.query, layout.search_text.x, x);
                self.search_edit(EditKey::Place { at, extend: true });
                Some(None)
            }
            I::PointerRelease if std::mem::take(&mut self.search_field.drag) => Some(None),
            _ => None,
        }
    }

    /// Keeps the fallback measure and the scroll of the searches current. Called after
    /// every input and tick; does nothing while nothing changed.
    pub(super) fn sync_search(&mut self, layout: &SongSelectLayout) {
        self.search_field
            .sync(&self.query, layout.search_text.width, layout.scale);
        self.mods.sync_search(&layout.mods);
    }
}

/// The window the search text shows in, from the search box.
pub(super) fn text_window(search: &Rect, theme: &Theme, scale: f32, count_room: f32) -> Rect {
    let m = &theme.song_mock;
    let lead = (m.search_pad + m.search_icon + m.search_gap) * scale;
    Rect {
        x: search.x + lead,
        y: search.y,
        width: (search.width - lead - (m.search_pad * scale + count_room)).max(0.0),
        height: search.height,
    }
}

/// Measures the search text in its font, for the pointer and the scrolling
/// ([`SearchMeasure::sync`]). Lives on the update thread, next to the screen.
pub struct SearchMeasure {
    type_setter: Typesetter,
    probe: Line,
}

impl SearchMeasure {
    pub fn new(registry: Arc<FontRegistry>, theme: &Theme) -> SearchMeasure {
        let mut probe = Line::new("");
        probe.text.reserve(super::filter::QUERY_CAPACITY + 1);
        SearchMeasure {
            type_setter: Typesetter::new(registry, theme.font_weight),
            probe,
        }
    }

    /// Measures the text if it or the size changed since it was measured, and lets the
    /// screen scroll it to the caret. Cheap when nothing changed.
    pub fn sync(&mut self, screen: &mut SongSelect, layout: &SongSelectLayout, theme: &Theme) {
        let theme = theme.song_select();
        screen.sync_search(layout);
        let weight = self.type_setter.weight();
        let face = |size: f32| Face {
            size,
            weight,
            width: slam_text::NORMAL_WIDTH,
        };
        let query = screen.query;
        self.measure(
            &mut screen.search_field.m,
            &query,
            face(theme.song_mock.search_font * layout.scale),
            layout.scale,
        );
        if screen.mods.is_open() {
            let query = *screen.mods.search();
            let scale = layout.mods.scale;
            self.measure(
                screen.mods.search_measured(),
                &query,
                face(theme.mod_mock.bar_font * scale),
                scale,
            );
        }
        screen.sync_search(layout);
    }

    fn measure(&mut self, m: &mut Measured, query: &SearchQuery, face: Face, scale: f32) {
        if m.real && m.current(query, scale) {
            return;
        }
        edit_line::measure(
            &mut self.type_setter,
            &mut self.probe,
            face,
            query.as_str(),
            &mut m.stops,
        );
        m.text = *query;
        m.scale = scale;
        m.real = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(text: &str) -> SearchQuery {
        let mut q = SearchQuery::default();
        for c in text.chars() {
            assert!(q.push(c));
        }
        q
    }

    #[test]
    fn a_changed_text_drops_the_real_measure_so_it_is_measured_again() {
        let mut m = Measured::default();
        m.set_fallback(&query("ab"), 1.0);
        // Measured for this text.
        m.real = true;
        m.set_fallback(&query("ab"), 1.0);
        assert!(m.real, "an unchanged text keeps its measure");
        // Another text: the stops are the fallback's until the view measures again.
        m.set_fallback(&query("abc"), 1.0);
        assert!(!m.real);
        assert!(m.current(&query("abc"), 1.0));
        // So does another scale.
        m.real = true;
        m.set_fallback(&query("abc"), 2.0);
        assert!(!m.real);
    }
}
