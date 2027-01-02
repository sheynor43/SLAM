//! The number field alone in its row (ADR-0321).

use std::sync::Arc;

use super::*;
use crate::theme::Theme;
use crate::widgets::{EditKey, Selection};

const FIELD: usize = 0;

fn row(kind: RowKind) -> RowSpec {
    RowSpec {
        section: 0,
        kind,
        restart_required: false,
        group: 0,
    }
}

fn layout() -> SettingsLayout {
    SettingsLayout::new(1280.0, 720.0, &Theme::default().settings())
}

/// A field from 30 to 8000 showing `value`, over a toggle.
fn screen(value: u16) -> SettingsScreen {
    let rows = [
        row(RowKind::Field {
            min: 30,
            max: 8000,
            value,
        }),
        row(RowKind::Toggle { value: false }),
    ];
    let mut screen = SettingsScreen::new(&rows, 1);
    screen.set_search_texts(Arc::from([Box::from("rate"), Box::from("toggle")]));
    screen.set_hotkey_hints(true);
    screen
}

fn grid(s: &SettingsScreen) -> NumberGrid {
    match s.widget(FIELD) {
        Some(RowWidget::Numbers(n)) => *n,
        other => panic!("a field, not {other:?}"),
    }
}

fn typed(s: &mut SettingsScreen, text: &str) -> Option<SettingsAction> {
    let l = layout();
    text.chars()
        .fold(None, |a, c| a.or(s.input(SettingsInput::Type(c), &l)))
}

fn changed(value: f64) -> Option<SettingsAction> {
    Some(SettingsAction::Changed {
        row: FIELD,
        value: RowValue::Slider(value),
    })
}

fn centre(rect: crate::menu::Rect) -> (f32, f32) {
    (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}

fn selected(s: &SettingsScreen) -> String {
    let field = grid(s);
    let edit = field.edit().expect("typed into");
    edit.selected_text().to_owned()
}

#[test]
fn a_field_opens_showing_its_number_and_a_click_selects_it() {
    for value in [97, 750] {
        let s = screen(value);
        assert_eq!(grid(&s).values[0], f32::from(value));
        assert!(grid(&s).edit().is_none());
    }
    let (mut s, l) = (screen(750), layout());
    let (x, y) = centre(l.entry_field(s.slot(FIELD)));
    assert_eq!(s.input(SettingsInput::PointerPress { x, y }, &l), None);
    assert_eq!(selected(&s), "750");
}

#[test]
fn the_caret_put_into_the_field_has_the_number_selected() {
    let mut s = screen(750);
    s.begin_field(1);
    assert!(s.editing_row().is_none(), "a toggle has no caret");
    s.begin_field(FIELD);
    assert_eq!(s.editing_row(), Some(FIELD));
    assert_eq!(s.focus(), FIELD);
    assert_eq!(selected(&s), "750");
}

#[test]
fn a_typed_number_applies_on_enter() {
    let (mut s, l) = (screen(1000), layout());
    s.begin_field(FIELD);
    assert_eq!(typed(&mut s, "750"), None);
    assert_eq!(s.input(SettingsInput::Activate, &l), changed(750.0));
    assert!(s.editing_row().is_none());
    assert_eq!(grid(&s).values[0], 750.0);
}

#[test]
fn a_number_out_of_range_is_refused_with_a_line_for_it() {
    for bad in ["9000", "10", ""] {
        let (mut s, l) = (screen(750), layout());
        let closed = s.cells(FIELD);
        s.begin_field(FIELD);
        if bad.is_empty() {
            s.input(SettingsInput::Erase, &l);
        } else {
            typed(&mut s, bad);
        }
        assert_eq!(s.input(SettingsInput::Activate, &l), None);
        assert!(grid(&s).is_invalid(), "{bad:?}");
        assert_eq!(grid(&s).values[0], 750.0);
        assert_eq!(s.cells(FIELD), closed + FIELD_LINE_CELLS);
        // A change of the text takes the complaint back.
        s.input(SettingsInput::Edit(EditKey::SelectAll), &l);
        typed(&mut s, "5");
        assert!(!grid(&s).is_invalid());
    }
}

#[test]
fn only_four_digits_are_taken() {
    let (mut s, l) = (screen(750), layout());
    s.begin_field(FIELD);
    typed(&mut s, "1a.-2345");
    assert_eq!(grid(&s).editing().map(|(_, t)| t), Some("1234"));
    let mut all = Selection::default();
    all.select_all("1234");
    s.input(SettingsInput::Edit(EditKey::SelectAll), &l);
    s.paste("12345");
    assert_eq!(grid(&s).editing().map(|(_, t)| t), Some("1234"));
    s.paste("60.5");
    assert_eq!(grid(&s).editing().map(|(_, t)| t), Some("1234"));
    s.paste("144");
    assert_eq!(grid(&s).editing().map(|(_, t)| t), Some("144"));
}

#[test]
fn escape_brings_the_old_number_back_and_keeps_the_screen() {
    let (mut s, l) = (screen(750), layout());
    s.begin_field(FIELD);
    typed(&mut s, "9000");
    s.input(SettingsInput::Activate, &l);
    assert_eq!(s.input(SettingsInput::Back, &l), None);
    assert!(s.editing_row().is_none() && !grid(&s).is_invalid());
    assert_eq!(grid(&s).values[0], 750.0);
}

#[test]
fn leaving_the_field_applies_and_drops_a_number_out_of_range() {
    for (number, action, stays) in [("500", changed(500.0), 500.0), ("10", None, 750.0)] {
        // By the keys.
        let (mut s, l) = (screen(750), layout());
        s.begin_field(FIELD);
        typed(&mut s, number);
        assert_eq!(s.input(SettingsInput::Down, &l), action);
        assert!(s.editing_row().is_none());
        assert_eq!(s.focus(), 1, "the focus moved on");
        assert_eq!(grid(&s).values[0], stays);
        // By a press elsewhere.
        let (mut s, l) = (screen(750), layout());
        s.begin_field(FIELD);
        typed(&mut s, number);
        let (x, y) = centre(l.row_cells(s.slot(1), s.cells(1)));
        s.input(SettingsInput::PointerMove { x, y }, &l);
        let pressed = s.input(SettingsInput::PointerPress { x, y }, &l);
        assert!(s.editing_row().is_none());
        assert_eq!(grid(&s).values[0], stays);
        if action.is_some() {
            assert_eq!(pressed, action);
        }
    }
}

#[test]
fn the_arrows_change_nothing_outside_typing() {
    let (mut s, l) = (screen(750), layout());
    for input in [
        SettingsInput::Left,
        SettingsInput::Right,
        SettingsInput::FineLeft,
        SettingsInput::FineRight,
        SettingsInput::Scroll { lines: -1.0 },
    ] {
        assert_eq!(s.input(input, &l), None);
        assert_eq!(grid(&s).values[0], 750.0);
    }
}

#[test]
fn a_value_from_outside_waits_for_the_typing_to_end_and_hiding_ends_it() {
    let mut s = screen(750);
    s.begin_field(FIELD);
    s.set_value(FIELD, RowValue::Slider(144.0));
    assert_eq!(grid(&s).values[0], 750.0);
    s.set_hidden(FIELD, true);
    assert!(s.editing_row().is_none());
    s.set_value(FIELD, RowValue::Slider(144.0));
    assert_eq!(grid(&s).values[0], 144.0);
}
