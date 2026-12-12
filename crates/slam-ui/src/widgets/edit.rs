//! The editing model every text field of the panel shares: a selection (an anchor and a
//! caret, byte offsets on character boundaries) over a fixed buffer, with the keys of a
//! browser's text box: arrows, Home and End, words (Ctrl), selecting (Shift), replacing the
//! selection by typing or pasting, erasing. Pure and allocation-free; the views place the
//! caret by the pixel, the application moves text to and from the clipboard.

use crate::song_select::filter::SearchQuery;

/// A text the selection edits: a buffer of a fixed capacity.
pub trait EditBuffer {
    fn text(&self) -> &str;
    /// Replaces the bytes `from..to` with `with`. Returns whether it did: a text that does
    /// not fit, or that the buffer refuses, leaves the buffer as it was.
    fn replace(&mut self, from: usize, to: usize, with: &str) -> bool;
}

impl EditBuffer for SearchQuery {
    fn text(&self) -> &str {
        self.as_str()
    }

    fn replace(&mut self, from: usize, to: usize, with: &str) -> bool {
        self.replace_range(from, to, with)
    }
}

/// Where the caret goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    Home,
    End,
}

/// An editing key that is not typing: what a field does with it is the same everywhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EditKey {
    /// An arrow, Home or End (Ctrl: by words); `extend` is Shift.
    Move { by: Move, extend: bool },
    /// Delete, or Ctrl+Delete with `word`.
    Delete { word: bool },
    /// Ctrl+A.
    SelectAll,
    /// The caret goes to byte `at` (the pointer went down there, or dragged to it).
    Place { at: usize, extend: bool },
    /// A double click on byte `at`: selects the word.
    SelectWord { at: usize },
}

impl EditKey {
    /// Applies the key to `sel` over `buf`. Returns whether the text changed.
    pub fn apply(self, sel: &mut Selection, buf: &mut (impl EditBuffer + ?Sized)) -> bool {
        sel.clamp(buf.text());
        match self {
            EditKey::Move { by, extend } => sel.move_by(buf.text(), by, extend),
            EditKey::Delete { word } => return sel.erase(buf, false, word),
            EditKey::SelectAll => sel.select_all(buf.text()),
            EditKey::Place { at, extend } => sel.place(buf.text(), at, extend),
            EditKey::SelectWord { at } => sel.select_word(buf.text(), at),
        }
        false
    }
}

/// The caret (`head`) and the other end of the selection (`anchor`); equal when nothing is
/// selected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    anchor: u8,
    head: u8,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Space,
    Word,
    Other,
}

fn class(c: char) -> Class {
    if c.is_whitespace() {
        Class::Space
    } else if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else {
        Class::Other
    }
}

/// The start of the word before `at`: spaces, then a run of one class, skipped backwards.
fn word_before(text: &str, at: usize) -> usize {
    let words = text[..at].trim_end();
    let Some(last) = words.chars().next_back() else {
        return 0;
    };
    let kind = class(last);
    let mut start = words.len();
    for (i, c) in words.char_indices().rev() {
        if class(c) != kind {
            break;
        }
        start = i;
    }
    start
}

/// The start of the word after `at`: the run of one class, then the spaces after it.
fn word_after(text: &str, at: usize) -> usize {
    let mut rest = text[at..].char_indices().peekable();
    let Some(&(_, first)) = rest.peek() else {
        return at;
    };
    let kind = class(first);
    if kind != Class::Space {
        while rest.next_if(|(_, c)| class(*c) == kind).is_some() {}
    }
    while rest.next_if(|(_, c)| class(*c) == Class::Space).is_some() {}
    rest.peek().map_or(text.len(), |&(i, _)| at + i)
}

fn prev_boundary(text: &str, at: usize) -> usize {
    text[..at].char_indices().next_back().map_or(0, |(i, _)| i)
}

fn next_boundary(text: &str, at: usize) -> usize {
    text[at..]
        .chars()
        .next()
        .map_or(text.len(), |c| at + c.len_utf8())
}

impl Selection {
    /// A caret at `at` (clamped by [`Selection::clamp`] on use).
    pub fn caret_at(at: usize) -> Selection {
        let at = at.min(255) as u8;
        Selection {
            anchor: at,
            head: at,
        }
    }

    /// The caret's byte offset.
    pub fn head(&self) -> usize {
        usize::from(self.head)
    }

    /// The other end of the selection's byte offset.
    pub fn anchor(&self) -> usize {
        usize::from(self.anchor)
    }

    /// The selected bytes, `(from, to)` in order; empty when `from == to`.
    pub fn range(&self) -> (usize, usize) {
        let (a, h) = (self.anchor(), self.head());
        (a.min(h), a.max(h))
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// The selected text.
    pub fn selected<'a>(&self, text: &'a str) -> &'a str {
        let (from, to) = self.range();
        text.get(from..to).unwrap_or("")
    }

    /// Keeps both ends inside `text`, on character boundaries (after the text was set from
    /// outside).
    pub fn clamp(&mut self, text: &str) {
        for end in [&mut self.anchor, &mut self.head] {
            let mut at = usize::from(*end).min(text.len());
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            *end = at as u8;
        }
    }

    /// Selects everything, the caret at the end.
    pub fn select_all(&mut self, text: &str) {
        self.anchor = 0;
        self.head = text.len() as u8;
    }

    /// An empty selection at the end of `text`.
    pub fn to_end(&mut self, text: &str) {
        *self = Selection::caret_at(text.len());
    }

    /// Puts the caret at `at` (a character boundary): keeps the anchor when `extend`.
    pub fn place(&mut self, text: &str, at: usize, extend: bool) {
        let at = at.min(text.len());
        self.head = at as u8;
        if !extend {
            self.anchor = self.head;
        }
        self.clamp(text);
    }

    /// Selects the word (or the run of spaces) around `at`, as a double click does.
    pub fn select_word(&mut self, text: &str, at: usize) {
        let at = at.min(text.len());
        let before = text[..at].chars().next_back().map(class);
        let after = text[at..].chars().next().map(class);
        let Some(kind) = after.or(before) else {
            *self = Selection::default();
            return;
        };
        // On the edge of a word, the word counts, not the space.
        let kind = match (before, after) {
            (Some(b), Some(a)) if a == Class::Space && b != Class::Space => b,
            _ => kind,
        };
        let mut from = at;
        for (i, c) in text[..at].char_indices().rev() {
            if class(c) != kind {
                break;
            }
            from = i;
        }
        let mut to = at;
        for (i, c) in text[at..].char_indices() {
            if class(c) != kind {
                break;
            }
            to = at + i + c.len_utf8();
        }
        self.anchor = from as u8;
        self.head = to as u8;
    }

    /// Moves the caret; `extend` (Shift) keeps the anchor. Without it a selection ends
    /// first: Left and Right go to its edge, as in a browser.
    pub fn move_by(&mut self, text: &str, by: Move, extend: bool) {
        self.clamp(text);
        let (from, to) = self.range();
        let head = self.head();
        let target = match by {
            Move::Left if !extend && from != to => from,
            Move::Right if !extend && from != to => to,
            Move::Left => prev_boundary(text, head),
            Move::Right => next_boundary(text, head),
            Move::WordLeft => word_before(text, head),
            Move::WordRight => word_after(text, head),
            Move::Home => 0,
            Move::End => text.len(),
        };
        self.place(text, target, extend);
    }

    /// Replaces the selection with `with` (control characters dropped) and puts the caret
    /// after it. Returns whether the text changed. A text that does not fit is taken as far
    /// as it does.
    pub fn insert(&mut self, buf: &mut (impl EditBuffer + ?Sized), with: &str) -> bool {
        self.clamp(buf.text());
        let mut changed = false;
        let (mut from, mut to) = self.range();
        let mut utf8 = [0u8; 4];
        // A single line takes a line break or a tab as a space, as a browser's text box.
        let spaced = with.chars().map(|c| {
            if matches!(c, '\n' | '\r' | '\t') {
                ' '
            } else {
                c
            }
        });
        for c in spaced.filter(|c| !c.is_control()) {
            let piece = c.encode_utf8(&mut utf8);
            if !buf.replace(from, to, piece) {
                break;
            }
            from += piece.len();
            to = from;
            changed = true;
        }
        if changed {
            *self = Selection::caret_at(from);
        }
        changed
    }

    /// Erases the selection, or when none, one character (a word with `word`) before the
    /// caret (`back`: Backspace) or after it (Delete). Returns whether the text changed.
    pub fn erase(&mut self, buf: &mut (impl EditBuffer + ?Sized), back: bool, word: bool) -> bool {
        self.clamp(buf.text());
        if self.is_empty() {
            let text = buf.text();
            let head = self.head();
            let target = match (back, word) {
                (true, false) => prev_boundary(text, head),
                (true, true) => word_before(text, head),
                (false, false) => next_boundary(text, head),
                (false, true) => word_after(text, head),
            };
            self.place(text, target, true);
        }
        let (from, to) = self.range();
        if from == to {
            return false;
        }
        let done = buf.replace(from, to, "");
        if done {
            *self = Selection::caret_at(from);
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(text: &str) -> SearchQuery {
        let mut q = SearchQuery::default();
        for c in text.chars() {
            q.push(c);
        }
        q
    }

    #[test]
    fn arrows_move_one_character_and_end_a_selection_at_its_edge() {
        let q = query("aжb");
        let mut s = Selection::caret_at(4);
        s.move_by(q.as_str(), Move::Left, false);
        assert_eq!(s.head(), 3, "back over the one-byte b");
        s.move_by(q.as_str(), Move::Left, false);
        assert_eq!(s.head(), 1, "back over the two-byte ж");
        s.move_by(q.as_str(), Move::Right, true);
        assert_eq!((s.anchor(), s.head()), (1, 3));
        s.move_by(q.as_str(), Move::Left, false);
        assert_eq!(
            (s.anchor(), s.head()),
            (1, 1),
            "Left ends at the selection's start"
        );
        s.select_all(q.as_str());
        s.move_by(q.as_str(), Move::Right, false);
        assert_eq!((s.anchor(), s.head()), (4, 4), "Right ends at its end");
    }

    #[test]
    fn home_and_end_extend_with_shift() {
        let q = query("one two");
        let mut s = Selection::caret_at(4);
        s.move_by(q.as_str(), Move::End, true);
        assert_eq!(s.selected(q.as_str()), "two");
        s.move_by(q.as_str(), Move::Home, true);
        assert_eq!(s.selected(q.as_str()), "one ");
        assert_eq!(s.head(), 0);
    }

    #[test]
    fn words_move_by_runs() {
        let q = query("one  two,three");
        let t = q.as_str();
        let mut s = Selection::caret_at(0);
        s.move_by(t, Move::WordRight, false);
        assert_eq!(s.head(), 5, "past `one` and its spaces");
        s.move_by(t, Move::WordRight, false);
        assert_eq!(s.head(), 8, "past `two`");
        s.move_by(t, Move::WordRight, false);
        assert_eq!(s.head(), 9, "past the comma");
        s.move_by(t, Move::WordLeft, false);
        assert_eq!(s.head(), 8);
        s.move_by(t, Move::WordLeft, false);
        assert_eq!(s.head(), 5);
        s.move_by(t, Move::WordLeft, true);
        assert_eq!((s.anchor(), s.head()), (5, 0));
    }

    #[test]
    fn words_work_for_cyrillic() {
        let q = query("привет мир");
        let mut s = Selection::caret_at(q.as_str().len());
        s.move_by(q.as_str(), Move::WordLeft, false);
        assert_eq!(&q.as_str()[s.head()..], "мир");
        s.select_word(q.as_str(), 2);
        assert_eq!(s.selected(q.as_str()), "привет");
    }

    #[test]
    fn a_double_click_selects_the_word_under_the_pointer() {
        let q = query("one two");
        let mut s = Selection::default();
        s.select_word(q.as_str(), 5);
        assert_eq!(s.selected(q.as_str()), "two");
        s.select_word(q.as_str(), 3);
        assert_eq!(
            s.selected(q.as_str()),
            "one",
            "the word it touches, not the space"
        );
        s.select_word(q.as_str(), 7);
        assert_eq!(s.selected(q.as_str()), "two", "at the end, the last word");
        let mut e = Selection::default();
        e.select_word("", 0);
        assert!(e.is_empty());
    }

    #[test]
    fn typing_replaces_the_selection() {
        let mut q = query("hello world");
        let mut s = Selection::default();
        s.select_all(q.as_str());
        assert!(s.insert(&mut q, "x"));
        assert_eq!(q.as_str(), "x");
        assert_eq!(s.head(), 1);
        let mut q = query("hello world");
        let mut s = Selection::caret_at(5);
        s.move_by(q.as_str(), Move::WordLeft, true);
        assert_eq!(s.selected(q.as_str()), "hello");
        s.insert(&mut q, "bye");
        assert_eq!(q.as_str(), "bye world");
        assert_eq!(s.head(), 3);
    }

    #[test]
    fn a_paste_takes_line_breaks_as_spaces_drops_other_controls_and_stops_at_the_capacity() {
        let mut q = query("");
        let mut s = Selection::default();
        assert!(s.insert(&mut q, "a\nb\u{7}c\td"));
        assert_eq!(q.as_str(), "a bc d");
        q.clear();
        s = Selection::default();
        let long = "z".repeat(300);
        s.insert(&mut q, &long);
        assert_eq!(q.as_str().len(), crate::song_select::filter::QUERY_CAPACITY);
        assert!(!s.insert(&mut q, "more"));
    }

    #[test]
    fn backspace_and_delete_erase_the_selection_or_a_character_or_a_word() {
        let mut q = query("one two three");
        let mut s = Selection::caret_at(7);
        assert!(s.erase(&mut q, true, true));
        assert_eq!(q.as_str(), "one  three");
        assert_eq!(s.head(), 4);
        assert!(s.erase(&mut q, false, true));
        assert_eq!(q.as_str(), "one three");
        assert!(s.erase(&mut q, false, false));
        assert_eq!(q.as_str(), "one hree");
        assert!(s.erase(&mut q, true, false));
        assert_eq!(q.as_str(), "onehree");
        s.select_all(q.as_str());
        assert!(s.erase(&mut q, false, false));
        assert_eq!(q.as_str(), "");
        assert!(!s.erase(&mut q, true, false));
    }

    #[test]
    fn erasing_steps_over_whole_characters() {
        let mut q = query("жук");
        let mut s = Selection::caret_at(2);
        assert!(s.erase(&mut q, true, false));
        assert_eq!(q.as_str(), "ук");
        assert!(s.erase(&mut q, false, false));
        assert_eq!(q.as_str(), "к");
    }

    #[test]
    fn clamp_pulls_offsets_onto_boundaries() {
        let mut s = Selection::caret_at(200);
        s.clamp("жж");
        assert_eq!(s.head(), 4);
        let mut s = Selection::caret_at(1);
        s.clamp("жж");
        assert_eq!(s.head(), 0);
    }

    #[test]
    fn placing_the_caret_with_shift_selects_from_the_old_place() {
        let q = query("abcdef");
        let mut s = Selection::caret_at(1);
        s.place(q.as_str(), 4, true);
        assert_eq!(s.selected(q.as_str()), "bcd");
        s.place(q.as_str(), 2, false);
        assert!(s.is_empty());
        assert_eq!(s.head(), 2);
    }
}
