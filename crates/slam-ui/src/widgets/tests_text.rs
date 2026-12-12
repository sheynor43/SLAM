//! The text field's editing: the caret, the selection, the clipboard and the scroll.

use super::*;
use crate::menu::Rect;
use crate::theme::Theme;

fn layout() -> TextFieldLayout {
    TextFieldLayout::new(
        Rect {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 40.0,
        },
        false,
        &Theme::default(),
        1.0,
    )
}

fn focused(text: &str) -> TextField {
    let mut f = TextField::new().with_text(text);
    f.set_focused(true);
    f
}

fn key(f: &mut TextField, key: EditKey) -> Option<TextFieldAction> {
    f.input(TextFieldInput::Edit(key), &layout())
}

#[test]
fn the_caret_starts_at_the_end_and_typing_goes_in_at_it() {
    let mut f = focused("held");
    assert_eq!(f.selection().head(), 4);
    key(
        &mut f,
        EditKey::Move {
            by: Move::Left,
            extend: false,
        },
    );
    key(
        &mut f,
        EditKey::Move {
            by: Move::Left,
            extend: false,
        },
    );
    f.input(TextFieldInput::Type('l'), &layout());
    assert_eq!(f.text(), "helld");
    assert_eq!(f.selection().head(), 3);
}

#[test]
fn shift_selects_and_typing_or_erasing_replaces_the_selection() {
    let mut f = focused("one two");
    key(
        &mut f,
        EditKey::Move {
            by: Move::WordLeft,
            extend: true,
        },
    );
    assert_eq!(f.selected_text(), "two");
    assert!(f.is_selected());
    assert_eq!(
        f.input(TextFieldInput::Type('x'), &layout()),
        Some(TextFieldAction::Changed)
    );
    assert_eq!(f.text(), "one x");
    key(&mut f, EditKey::SelectAll);
    assert_eq!(f.selected_text(), "one x");
    assert_eq!(
        f.input(TextFieldInput::Erase, &layout()),
        Some(TextFieldAction::Changed)
    );
    assert!(f.is_empty());
}

#[test]
fn delete_ctrl_delete_and_select_all_work() {
    let mut f = focused("alpha beta");
    key(
        &mut f,
        EditKey::Move {
            by: Move::Home,
            extend: false,
        },
    );
    assert_eq!(
        key(&mut f, EditKey::Delete { word: true }),
        Some(TextFieldAction::Changed)
    );
    assert_eq!(f.text(), "beta");
    assert_eq!(
        key(&mut f, EditKey::Delete { word: false }),
        Some(TextFieldAction::Changed)
    );
    assert_eq!(f.text(), "eta");
}

#[test]
fn a_double_click_and_a_drag_place_the_selection() {
    let mut f = focused("one two three");
    key(&mut f, EditKey::SelectWord { at: 5 });
    assert_eq!(f.selected_text(), "two");
    key(
        &mut f,
        EditKey::Place {
            at: 2,
            extend: false,
        },
    );
    assert!(!f.is_selected());
    key(
        &mut f,
        EditKey::Place {
            at: 9,
            extend: true,
        },
    );
    assert_eq!(f.selected_text(), "e two t");
}

#[test]
fn a_paste_replaces_the_selection_and_only_a_focused_field_takes_it() {
    let mut f = focused("hello world");
    key(&mut f, EditKey::SelectWord { at: 7 });
    assert_eq!(f.paste("there"), Some(TextFieldAction::Changed));
    assert_eq!(f.text(), "hello there");
    let mut idle = TextField::new().with_text("x");
    assert_eq!(idle.paste("y"), None);
    assert_eq!(idle.text(), "x");
}

#[test]
fn the_scroll_follows_the_caret_when_the_owner_keeps_it() {
    let mut f = focused(&"w".repeat(40));
    let stops = Stops::fixed(f.text(), 10.0);
    assert!(!f.is_managed());
    f.manage_scroll();
    f.follow_caret(&stops, 100.0, 2.0);
    assert!(f.is_managed());
    // The caret is at the end, 400 px in: the text is moved to show it.
    assert_eq!(f.scroll(), 302.0);
    key(
        &mut f,
        EditKey::Move {
            by: Move::Home,
            extend: false,
        },
    );
    f.follow_caret(&stops, 100.0, 2.0);
    assert_eq!(f.scroll(), 0.0);
}
