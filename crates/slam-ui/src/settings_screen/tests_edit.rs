//! Editing text in the panel: the caret, selecting with the keys and the pointer, the
//! clipboard, and the text scrolled to its caret.

use super::tests::{dropdown, input, layout, searchable, slider, type_str};
use super::*;
use crate::widgets::Move;

fn left(extend: bool) -> SettingsInput {
    SettingsInput::Edit(EditKey::Move {
        by: Move::Left,
        extend,
    })
}

fn word_left(extend: bool) -> SettingsInput {
    SettingsInput::Edit(EditKey::Move {
        by: Move::WordLeft,
        extend,
    })
}

fn search_with(text: &str) -> SettingsScreen {
    let mut s = searchable();
    type_str(&mut s, text);
    s
}

/// The pointer's x for byte `offset` of the search text, with the fallback measure.
fn x_of(s: &SettingsScreen, offset: usize) -> f32 {
    let l = layout();
    l.search_text().x + s.search_m.stops.x(offset) - s.search_scroll()
}

fn y_mid() -> f32 {
    let b = layout().search();
    b.y + b.height / 2.0
}

#[test]
fn typing_goes_at_the_caret_and_arrows_move_it() {
    let mut s = search_with("volme");
    for _ in 0..2 {
        input(&mut s, SettingsInput::Left);
    }
    assert_eq!(s.search_selection().head(), 3);
    input(&mut s, SettingsInput::Type('u'));
    assert_eq!(s.search().as_str(), "volume");
    assert_eq!(s.search_selection().head(), 4);
    // Home and End.
    input(
        &mut s,
        SettingsInput::Edit(EditKey::Move {
            by: Move::Home,
            extend: false,
        }),
    );
    assert_eq!(s.search_selection().head(), 0);
    input(&mut s, SettingsInput::Edit(EditKey::Delete { word: false }));
    assert_eq!(s.search().as_str(), "olume");
}

#[test]
fn the_arrows_walk_the_rows_until_the_search_has_the_keys() {
    let mut s = search_with("volume");
    // Down hands the arrows back to the list: Left on a slider steps it.
    input(&mut s, SettingsInput::Down);
    let before = s.search_selection().head();
    input(&mut s, SettingsInput::Left);
    assert_eq!(s.search_selection().head(), before, "the caret stayed");
    // Typing gives the keys back to the search box.
    input(&mut s, SettingsInput::Type('s'));
    input(&mut s, SettingsInput::Left);
    assert_eq!(s.search_selection().head(), 6);
}

#[test]
fn shift_arrows_and_ctrl_arrows_select_by_character_and_by_word() {
    let mut s = search_with("master volume");
    input(&mut s, SettingsInput::FineLeft);
    input(&mut s, SettingsInput::FineLeft);
    assert_eq!(s.search_selection().selected(s.search().as_str()), "me");
    input(&mut s, word_left(true));
    assert_eq!(s.search_selection().selected(s.search().as_str()), "volume");
    input(&mut s, word_left(true));
    assert_eq!(
        s.search_selection().selected(s.search().as_str()),
        "master volume"
    );
    // Typing replaces the selection and the results follow.
    input(&mut s, SettingsInput::Type('s'));
    assert_eq!(s.search().as_str(), "s");
    assert!(s.searching());
}

#[test]
fn ctrl_a_selects_all_and_backspace_erases_the_selection() {
    let mut s = search_with("effect");
    input(&mut s, SettingsInput::Edit(EditKey::SelectAll));
    assert_eq!(s.search_selection().selected("effect"), "effect");
    input(&mut s, SettingsInput::Erase);
    assert_eq!(s.search().as_str(), "");
    assert!(!s.searching());
}

#[test]
fn copy_and_cut_leave_the_selection_for_the_clipboard_and_paste_replaces_it() {
    let mut s = search_with("master volume");
    // Nothing selected: nothing to copy.
    input(&mut s, SettingsInput::Copy);
    assert!(s.take_clip().is_none());
    input(&mut s, word_left(true));
    input(&mut s, SettingsInput::Copy);
    assert_eq!(s.take_clip().unwrap().as_str(), "volume");
    assert_eq!(s.search().as_str(), "master volume");
    input(&mut s, SettingsInput::Cut);
    assert_eq!(s.take_clip().unwrap().as_str(), "volume");
    assert_eq!(s.search().as_str(), "master ");
    s.paste("music\n volume");
    assert_eq!(s.search().as_str(), "master music  volume");
    assert!(s.take_clip().is_none());
}

#[test]
fn a_press_places_the_caret_and_a_drag_selects() {
    let mut s = search_with("master volume");
    let (a, b) = (x_of(&s, 2), x_of(&s, 9));
    input(&mut s, SettingsInput::PointerPress { x: a, y: y_mid() });
    assert!(s.search_selection().is_empty());
    assert_eq!(s.search_selection().head(), 2);
    input(&mut s, SettingsInput::PointerMove { x: b, y: y_mid() });
    assert_eq!(
        s.search_selection().selected(s.search().as_str()),
        "ster vo"
    );
    // Past the box's right end the selection runs to the end of the text.
    input(
        &mut s,
        SettingsInput::PointerMove {
            x: 5000.0,
            y: y_mid(),
        },
    );
    assert_eq!(s.search_selection().head(), 13);
    input(&mut s, SettingsInput::PointerRelease);
    // Moves after the release do not select.
    input(&mut s, SettingsInput::PointerMove { x: a, y: y_mid() });
    assert_eq!(s.search_selection().head(), 13);
}

#[test]
fn a_double_click_selects_the_word_and_a_slow_second_click_does_not() {
    let mut s = search_with("master volume");
    let p = SettingsInput::PointerPress {
        x: x_of(&s, 9),
        y: y_mid(),
    };
    input(&mut s, p);
    input(&mut s, SettingsInput::PointerRelease);
    input(&mut s, p);
    assert_eq!(s.search_selection().selected(s.search().as_str()), "volume");
    // A third press starts over.
    input(&mut s, SettingsInput::PointerRelease);
    input(&mut s, p);
    assert!(s.search_selection().is_empty());
    // Too late for a double click.
    input(&mut s, SettingsInput::PointerRelease);
    s.tick(2_000_000_000, &layout());
    input(&mut s, p);
    assert!(s.search_selection().is_empty());
}

#[test]
fn shift_with_a_press_extends_the_selection() {
    let mut s = search_with("master volume");
    input(&mut s, left(false));
    s.set_shift(true);
    let x = x_of(&s, 3);
    input(&mut s, SettingsInput::PointerPress { x, y: y_mid() });
    assert_eq!(
        s.search_selection().selected(s.search().as_str()),
        "ter volum"
    );
}

#[test]
fn a_long_search_scrolls_to_keep_the_caret_in_its_box() {
    let mut s = search_with(&"a".repeat(120));
    let window = layout().search_text();
    assert!(
        s.search_m.stops.width() > window.width,
        "the text is wider than its box"
    );
    let scroll = s.search_scroll();
    assert!(scroll > 0.0);
    // The caret is at the box's right end, inside it.
    let caret = window.x + s.search_m.stops.x(120) - scroll;
    assert!(caret <= window.x + window.width + 0.01);
    // Home shows the start again.
    input(
        &mut s,
        SettingsInput::Edit(EditKey::Move {
            by: Move::Home,
            extend: false,
        }),
    );
    assert_eq!(s.search_scroll(), 0.0);
}

#[test]
fn the_search_text_stops_before_the_counter_and_the_clear_button() {
    let l = layout();
    let (text, clear) = (l.search_text(), l.search_clear());
    assert!(
        text.x + text.width < clear.x,
        "room is kept for the counter"
    );
    assert!(clear.x - (text.x + text.width) >= 80.0 * l.scale * 0.99);
}

#[test]
fn the_rename_field_edits_like_the_search() {
    let mut s = SettingsScreen::new(&[dropdown(0, 3, 0)], 1);
    s.begin_rename(0, "Beta Skin");
    // The name starts selected: a key replaces it.
    input(&mut s, SettingsInput::Type('X'));
    assert_eq!(s.rename_text(), Some("X"));
    type_str(&mut s, "yz w");
    input(&mut s, word_left(true));
    input(&mut s, SettingsInput::Copy);
    assert_eq!(s.take_clip().unwrap().as_str(), "w");
    input(&mut s, SettingsInput::Cut);
    assert_eq!(s.rename_text(), Some("Xyz "));
    s.paste("Q");
    assert_eq!(s.rename_text(), Some("Xyz Q"));
    input(&mut s, SettingsInput::Left);
    input(&mut s, SettingsInput::Edit(EditKey::Delete { word: false }));
    assert_eq!(s.rename_text(), Some("Xyz "));
    assert!(s.has_caret());
}

#[test]
fn a_value_being_typed_takes_the_caret_keys_and_a_number_paste() {
    let mut s = SettingsScreen::new(&[slider(0, 50.0)], 1);
    input(&mut s, SettingsInput::Activate);
    assert!(s.editing_row().is_some());
    // The shown value starts selected; typing replaces it.
    input(&mut s, SettingsInput::Type('7'));
    input(&mut s, SettingsInput::Type('5'));
    input(&mut s, SettingsInput::Left);
    input(&mut s, SettingsInput::Type('1'));
    let RowWidget::Slider(slider) = &s.widgets[0] else {
        panic!("a slider");
    };
    assert_eq!(slider.edit_text(), Some("715"));
    input(&mut s, SettingsInput::Edit(EditKey::SelectAll));
    input(&mut s, SettingsInput::Copy);
    assert_eq!(s.take_clip().unwrap().as_str(), "715");
    s.paste("9,5 kg");
    let RowWidget::Slider(slider) = &s.widgets[0] else {
        panic!("a slider");
    };
    assert_eq!(slider.edit_text(), Some("9.5"));
}

#[test]
fn edit_keys_without_a_caret_do_nothing() {
    let mut s = searchable();
    // An empty search has no text to select; the arrows walk the rows.
    assert!(!s.has_caret());
    input(&mut s, SettingsInput::Edit(EditKey::SelectAll));
    input(&mut s, SettingsInput::Copy);
    assert!(s.take_clip().is_none());
    s.paste("music");
    assert_eq!(
        s.search().as_str(),
        "music",
        "a paste into the search starts it"
    );
}
