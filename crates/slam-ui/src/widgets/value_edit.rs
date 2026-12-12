//! The text of a number being typed into a slider's value field (ADR-0173): a fixed buffer
//! (the update tick never allocates) that accepts what a number is made of, and parses to
//! the value to commit.

use std::fmt;

use super::edit::{EditBuffer, EditKey, Selection};

/// The most characters of an edit.
pub const EDIT_CAPACITY: usize = 24;

/// A number being typed. Starts with all of the shown text selected: the first key replaces
/// it, as in a browser's text box; the arrows, Home and End, Shift and the clipboard work as
/// everywhere ([`Selection`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ValueEdit {
    buf: [u8; EDIT_CAPACITY],
    len: u8,
    sel: Selection,
    /// How far the text is scrolled in its chip, pixels: the view keeps it.
    scroll: f32,
}

/// Whether `text` is made of what a number is: digits, one point, a minus first.
fn acceptable(text: &[u8]) -> bool {
    let mut points = 0;
    text.iter().enumerate().all(|(i, b)| match b {
        b'0'..=b'9' => true,
        b'.' => {
            points += 1;
            points == 1
        }
        b'-' => i == 0,
        _ => false,
    })
}

impl ValueEdit {
    /// An edit that shows `text` (cut to the capacity), all selected.
    pub fn new(text: &str) -> ValueEdit {
        let mut edit = ValueEdit {
            buf: [0; EDIT_CAPACITY],
            len: 0,
            sel: Selection::default(),
            scroll: 0.0,
        };
        for c in text.chars() {
            if !edit.push(c) {
                break;
            }
        }
        edit.select_all();
        edit
    }

    /// An edit of the number `value` with `decimals` digits after the point, trailing zeros
    /// dropped. Does not allocate.
    pub fn of_value(value: f64, decimals: usize) -> ValueEdit {
        let mut edit = ValueEdit::new("");
        let _ = fmt::write(&mut edit, format_args!("{value:.decimals$}"));
        if edit.as_str().contains('.') {
            while edit.last() == Some(b'0') {
                edit.len -= 1;
            }
            if edit.last() == Some(b'.') {
                edit.len -= 1;
            }
        }
        edit.select_all();
        edit
    }

    fn select_all(&mut self) {
        let mut sel = Selection::default();
        sel.select_all(self.as_str());
        self.sel = sel;
    }

    fn last(&self) -> Option<u8> {
        self.len.checked_sub(1).map(|i| self.buf[usize::from(i)])
    }

    /// The text as typed (ASCII).
    pub fn as_str(&self) -> &str {
        // Only ASCII is ever pushed, so the bytes are valid UTF-8.
        std::str::from_utf8(&self.buf[..usize::from(self.len)]).unwrap_or("")
    }

    /// All the text is selected: the next key replaces it.
    pub fn is_fresh(&self) -> bool {
        self.len > 0 && self.sel.range() == (0, usize::from(self.len))
    }

    pub fn selection(&self) -> &Selection {
        &self.sel
    }

    /// The selected text (what Ctrl+C copies).
    pub fn selected_text(&self) -> &str {
        self.sel.selected(self.as_str())
    }

    /// The scroll the view keeps (pixels).
    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    pub fn set_scroll(&mut self, scroll: f32) {
        self.scroll = scroll;
    }

    fn push(&mut self, c: char) -> bool {
        if usize::from(self.len) >= EDIT_CAPACITY || !c.is_ascii() {
            return false;
        }
        self.buf[usize::from(self.len)] = c as u8;
        self.len += 1;
        true
    }

    /// Types `c`: a digit; `.` or `,` (one, as a point); `-` (only first). Anything else is
    /// refused. Replaces the selection. Returns whether the text changed.
    pub fn type_char(&mut self, c: char) -> bool {
        let c = if c == ',' { '.' } else { c };
        let mut sel = self.sel;
        let mut utf8 = [0u8; 4];
        let done = sel.insert(self, c.encode_utf8(&mut utf8));
        if done {
            self.sel = sel;
        }
        done
    }

    /// Pastes `text`: what is not part of a number is left out (`,` is a point). Returns
    /// whether the text changed.
    pub fn paste(&mut self, text: &str) -> bool {
        let mut changed = false;
        for c in text.chars() {
            changed |= self.type_char(c);
        }
        changed
    }

    /// Backspace: erases the selection, else the character before the caret. Returns
    /// whether the text changed.
    pub fn erase(&mut self) -> bool {
        let mut sel = self.sel;
        let done = sel.erase(self, true, false);
        self.sel = sel;
        done
    }

    /// Ctrl+Backspace: a number is one word, so it all goes.
    pub fn erase_all(&mut self) -> bool {
        let changed = self.len != 0;
        self.len = 0;
        self.sel = Selection::default();
        changed
    }

    /// An editing key that is not typing. Returns whether the text changed.
    pub fn edit(&mut self, key: EditKey) -> bool {
        let mut sel = self.sel;
        let done = key.apply(&mut sel, self);
        self.sel = sel;
        done
    }

    /// The typed number, `None` for text that is no number yet (`""`, `"-"`, `"."`).
    pub fn parse(&self) -> Option<f64> {
        let value: f64 = self.as_str().parse().ok()?;
        value.is_finite().then_some(value)
    }
}

impl EditBuffer for ValueEdit {
    fn text(&self) -> &str {
        self.as_str()
    }

    fn replace(&mut self, from: usize, to: usize, with: &str) -> bool {
        let len = usize::from(self.len);
        if from > to || to > len || len - (to - from) + with.len() > EDIT_CAPACITY {
            return false;
        }
        let mut next = [0u8; EDIT_CAPACITY];
        let mut n = 0;
        for part in [&self.buf[..from], with.as_bytes(), &self.buf[to..len]] {
            next[n..n + part.len()].copy_from_slice(part);
            n += part.len();
        }
        if !acceptable(&next[..n]) {
            return false;
        }
        self.buf = next;
        self.len = n as u8;
        true
    }
}

impl fmt::Write for ValueEdit {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for c in s.chars() {
            if !self.push(c) {
                return Err(fmt::Error);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> ValueEdit {
        let mut edit = ValueEdit::new("");
        for c in text.chars() {
            edit.type_char(c);
        }
        edit
    }

    #[test]
    fn accepts_digits_one_point_and_a_leading_minus() {
        assert_eq!(typed("12.5").as_str(), "12.5");
        assert_eq!(typed("1,5").as_str(), "1.5");
        assert_eq!(typed("1.2.3").as_str(), "1.23");
        assert_eq!(typed("-4").as_str(), "-4");
        assert_eq!(typed("4-2").as_str(), "42");
        assert_eq!(typed("a1b").as_str(), "1");
    }

    #[test]
    fn the_first_key_replaces_the_shown_value() {
        let mut edit = ValueEdit::new("50");
        assert!(edit.is_fresh());
        edit.type_char('7');
        assert_eq!(edit.as_str(), "7");
        edit.type_char('5');
        assert_eq!(edit.as_str(), "75");
        // A refused key leaves a fresh text alone.
        let mut fresh = ValueEdit::new("50");
        assert!(!fresh.type_char('x'));
        assert_eq!(fresh.as_str(), "50");
    }

    #[test]
    fn erase_goes_back_one_char_and_a_fresh_text_goes_whole() {
        let mut edit = typed("123");
        assert!(edit.erase());
        assert_eq!(edit.as_str(), "12");
        assert!(edit.erase_all());
        assert_eq!(edit.as_str(), "");
        assert!(!edit.erase());
        let mut fresh = ValueEdit::new("50");
        assert!(fresh.erase());
        assert_eq!(fresh.as_str(), "");
    }

    #[test]
    fn parses_numbers_and_refuses_the_rest() {
        assert_eq!(typed("12.5").parse(), Some(12.5));
        assert_eq!(typed("-3").parse(), Some(-3.0));
        assert_eq!(typed(".5").parse(), Some(0.5));
        assert_eq!(typed("5.").parse(), Some(5.0));
        assert_eq!(typed("").parse(), None);
        assert_eq!(typed("-").parse(), None);
        assert_eq!(typed(".").parse(), None);
    }

    #[test]
    fn the_buffer_is_bounded() {
        let long = "1".repeat(100);
        assert_eq!(typed(&long).as_str().len(), EDIT_CAPACITY);
    }

    #[test]
    fn the_caret_edits_in_the_middle_and_a_selection_is_replaced() {
        use super::super::edit::Move;
        let mut edit = ValueEdit::new("1234");
        edit.edit(EditKey::Move {
            by: Move::Home,
            extend: false,
        });
        edit.edit(EditKey::Move {
            by: Move::Right,
            extend: true,
        });
        assert_eq!(edit.selected_text(), "1");
        assert!(edit.type_char('9'));
        assert_eq!(edit.as_str(), "9234");
        assert!(edit.edit(EditKey::Delete { word: false }));
        assert_eq!(edit.as_str(), "934");
        // A minus only goes first, a point only once.
        assert!(!edit.type_char('-'));
        assert!(edit.type_char('.'));
        assert!(!edit.type_char('.'));
        assert_eq!(edit.as_str(), "9.34");
    }

    #[test]
    fn a_paste_keeps_what_a_number_is_made_of() {
        let mut edit = ValueEdit::new("5");
        assert!(edit.paste(" -1,5 kg"));
        assert_eq!(edit.as_str(), "-1.5");
        assert_eq!(edit.parse(), Some(-1.5));
        assert!(!ValueEdit::new("").paste("abc"));
    }

    #[test]
    fn a_value_shows_without_trailing_zeros() {
        assert_eq!(ValueEdit::of_value(1.5, 2).as_str(), "1.5");
        assert_eq!(ValueEdit::of_value(2.0, 2).as_str(), "2");
        assert_eq!(ValueEdit::of_value(-0.25, 2).as_str(), "-0.25");
        assert_eq!(ValueEdit::of_value(100.0, 0).as_str(), "100");
    }
}
