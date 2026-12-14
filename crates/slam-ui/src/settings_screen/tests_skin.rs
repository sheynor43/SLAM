//! The skin row's searchable list, rename field and action buttons (ADR-0210).

use super::*;

fn spec(kind: RowKind) -> RowSpec {
    RowSpec {
        section: 0,
        kind,
        restart_required: false,
        group: 0,
    }
}

const NAMES: [&str; 5] = ["Default", "Alpha Monk", "Beta", "monkey", "Zed"];

fn screen() -> SettingsScreen {
    let mut s = SettingsScreen::new(
        &[
            spec(RowKind::Dropdown {
                options: NAMES.len(),
                selected: 2,
            }),
            spec(RowKind::SkinActions),
        ],
        1,
    );
    let labels: Arc<[Box<str>]> = NAMES.iter().map(|n| Box::from(*n)).collect();
    s.set_picker(0, labels, Arc::from(Vec::new()));
    s
}

fn layout() -> SettingsLayout {
    SettingsLayout::new(1280.0, 720.0, &Theme::default().settings())
}

fn type_str(s: &mut SettingsScreen, text: &str) {
    for c in text.chars() {
        s.input(SettingsInput::Type(c), &layout());
    }
}

#[test]
fn enter_opens_the_picker_and_typing_filters_it() {
    let mut s = screen();
    s.input(SettingsInput::Activate, &layout());
    let snap = s.snapshot();
    let (row, frame) = snap.picker.expect("open");
    assert_eq!((row, frame.matched, frame.total), (0, 5, 5));
    type_str(&mut s, "MONK");
    let (_, frame) = s.snapshot().picker.unwrap();
    assert_eq!((frame.matched, frame.shown), (2, 2));
    assert_eq!(&frame.options[..2], &[1, 3]);
    assert_eq!(frame.query.as_str(), "MONK");
    // Typing went to the picker, not to the settings search.
    assert!(!s.searching());
}

#[test]
fn arrows_enter_and_escape_work_in_the_picker() {
    let mut s = screen();
    let l = layout();
    s.input(SettingsInput::Activate, &l);
    type_str(&mut s, "monk");
    s.input(SettingsInput::Down, &l);
    assert_eq!(
        s.input(SettingsInput::Activate, &l),
        Some(SettingsAction::Changed {
            row: 0,
            value: RowValue::Choice(3)
        })
    );
    assert!(s.snapshot().picker.is_none());
    // Escape closes without a change, and does not close the screen.
    s.input(SettingsInput::Activate, &l);
    type_str(&mut s, "zed");
    assert_eq!(s.input(SettingsInput::Back, &l), None);
    assert!(s.snapshot().picker.is_none());
    match s.widget(0) {
        Some(RowWidget::Dropdown(d)) => assert_eq!(d.selected(), 3),
        _ => panic!(),
    }
    // Choosing the same option again is no change.
    s.input(SettingsInput::Activate, &l);
    type_str(&mut s, "monkey");
    assert_eq!(s.input(SettingsInput::Activate, &l), None);
}

#[test]
fn a_press_on_an_item_picks_it_and_one_outside_closes() {
    let mut s = screen();
    let l = layout();
    s.input(SettingsInput::Activate, &l);
    let bounds = l.dropdown_at(s.slot(0), 5).bounds;
    let popup = PickerLayout::new(bounds, 5, false, l.scale);
    let item = popup.item(4);
    let action = s.input(
        SettingsInput::PointerPress {
            x: item.x + 5.0,
            y: item.y + 2.0,
        },
        &l,
    );
    // Hints are off in this screen, as in the layout above.
    assert_eq!(
        action,
        Some(SettingsAction::Changed {
            row: 0,
            value: RowValue::Choice(4)
        })
    );
    s.input(SettingsInput::Activate, &l);
    s.input(SettingsInput::PointerPress { x: 5.0, y: 5.0 }, &l);
    assert!(s.snapshot().picker.is_none());
}

#[test]
fn rename_selects_the_name_replaces_it_and_asks_the_application() {
    let mut s = screen();
    let l = layout();
    s.begin_rename(0, "Beta");
    assert!(s.is_renaming());
    assert!(s.snapshot().rename.unwrap().field.is_selected());
    type_str(&mut s, "Gamma");
    assert_eq!(s.rename_text(), Some("Gamma"));
    assert_eq!(
        s.input(SettingsInput::Activate, &l),
        Some(SettingsAction::RenameSubmit { row: 0 })
    );
    // An error shows, and typing clears it.
    s.set_rename_error(Some(Arc::from("taken")));
    assert!(s.snapshot().rename_error.is_some());
    s.input(SettingsInput::Erase, &l);
    assert!(s.snapshot().rename_error.is_none());
    // The row is taller while renaming; Escape ends it.
    let renaming = s.cells(0);
    assert_eq!(s.input(SettingsInput::Back, &l), None);
    assert!(!s.is_renaming());
    assert_eq!(s.cells(0) + rename_cells(false), renaming);
}

#[test]
fn the_rename_row_grows_and_pushes_the_buttons_below_clear_of_its_lines() {
    let mut s = screen();
    let l = layout();
    let before = s.slot(1);
    s.begin_rename(0, "Beta");
    let hint_only = s.slot(1);
    assert_eq!(hint_only, before + usize::from(rename_cells(false)));
    // The key hints end above the buttons' row.
    let clear = |s: &SettingsScreen, line: usize| {
        let lines = l.rename_lines(s.slot(0), s.grow(0));
        let buttons = l.skin_buttons(s.slot(1));
        assert!(
            lines[line].y + lines[line].height <= buttons[0].y,
            "line {line}: {:?} over {:?}",
            lines[line],
            buttons[0]
        );
    };
    clear(&s, 0);
    // An error adds its line, and the buttons move down by it; clearing it moves them back.
    s.set_rename_error(Some(Arc::from("taken")));
    assert_eq!(s.slot(1), hint_only + usize::from(RENAME_ERROR_CELLS));
    clear(&s, 1);
    s.input(SettingsInput::Erase, &l);
    assert_eq!(s.slot(1), hint_only);
    s.input(SettingsInput::Back, &l);
    assert_eq!(s.slot(1), before);
}

#[test]
fn disabled_actions_are_inert_and_the_rest_work() {
    let mut s = screen();
    let l = layout();
    s.set_skin_actions(1, [false, true, false]);
    s.input(SettingsInput::Down, &l);
    assert_eq!(s.focus(), 1);
    // Left stops at the disabled Rename.
    s.input(SettingsInput::Left, &l);
    s.input(SettingsInput::Right, &l);
    assert_eq!(
        s.input(SettingsInput::Activate, &l),
        Some(SettingsAction::Skin {
            row: 1,
            action: SkinAction::Export
        })
    );
    // A press on the disabled Delete does nothing.
    let rects = l.skin_buttons(s.slot(1));
    let (x, y) = (rects[2].x + 3.0, rects[2].y + 3.0);
    s.input(SettingsInput::PointerPress { x, y }, &l);
    assert_eq!(s.input(SettingsInput::PointerRelease, &l), None);
    // Enabled again, Rename answers a click.
    s.set_skin_actions(1, [true, true, true]);
    let (x, y) = (rects[0].x + 3.0, rects[0].y + 3.0);
    s.input(SettingsInput::PointerMove { x, y }, &l);
    s.input(SettingsInput::PointerPress { x, y }, &l);
    assert_eq!(
        s.input(SettingsInput::PointerRelease, &l),
        Some(SettingsAction::Skin {
            row: 1,
            action: SkinAction::Rename
        })
    );
}

#[test]
fn the_extra_height_for_wrapped_skin_actions_is_clickable() {
    let mut s = screen();
    let l = layout();
    let base = l.skin_buttons(s.slot(1))[1];
    s.set_grow(
        1,
        Grow {
            value: 4,
            ..Grow::default()
        },
    );
    let grown = l.skin_buttons_g(s.slot(1), s.grow(1))[1];
    let x = grown.centre()[0];
    let y = grown.y + grown.height - 1.0;
    assert!(y > base.y + base.height);
    s.input(SettingsInput::PointerMove { x, y }, &l);
    s.input(SettingsInput::PointerPress { x, y }, &l);
    assert_eq!(
        s.input(SettingsInput::PointerRelease, &l),
        Some(SettingsAction::Skin {
            row: 1,
            action: SkinAction::Export
        })
    );
}

#[test]
fn delete_confirms_only_when_held_to_the_end() {
    let mut s = screen();
    let l = layout();
    s.tick(1_000_000, &l);
    s.input(SettingsInput::Down, &l);
    s.input(SettingsInput::Right, &l);
    assert_eq!(s.input(SettingsInput::Activate, &l), None);
    assert_eq!(s.tick(100_000_000, &l), None);
    assert_eq!(
        s.tick(5_000_000_000, &l),
        Some(SettingsAction::Skin {
            row: 1,
            action: SkinAction::Delete
        })
    );
    // Released early: nothing.
    let mut s = screen();
    s.tick(1_000_000, &l);
    s.input(SettingsInput::Down, &l);
    s.input(SettingsInput::Right, &l);
    s.input(SettingsInput::Activate, &l);
    s.tick(100_000_000, &l);
    s.input(SettingsInput::ActivateRelease, &l);
    assert_eq!(s.tick(5_000_000_000, &l), None);
}

fn long_screen() -> SettingsScreen {
    let names: Vec<String> = (0..48).map(|i| format!("Skin {i:02}")).collect();
    let mut s = SettingsScreen::new(
        &[
            spec(RowKind::Dropdown {
                options: names.len(),
                selected: 0,
            }),
            spec(RowKind::SkinActions),
        ],
        1,
    );
    let labels: Arc<[Box<str>]> = names.iter().map(|n| Box::from(n.as_str())).collect();
    s.set_picker(0, labels, Arc::from(Vec::new()));
    s
}

/// A point inside the open list's options.
fn over_list(s: &SettingsScreen, l: &SettingsLayout) -> (f32, f32) {
    let bounds = l.dropdown_at_g(s.slot(0), 48, s.grow(0)).bounds;
    let popup = PickerLayout::with_unit(bounds, l.picker_unit(), 6, false, l.scale);
    let item = popup.item(2);
    (item.x + 5.0, item.y + 2.0)
}

fn first_shown(s: &SettingsScreen) -> u16 {
    s.snapshot().picker.expect("open").1.first
}

#[test]
fn the_wheel_over_the_open_list_scrolls_the_list_not_the_panel() {
    let mut s = long_screen();
    let l = layout();
    s.input(SettingsInput::Activate, &l);
    let (x, y) = over_list(&s, &l);
    s.input(SettingsInput::PointerMove { x, y }, &l);
    let panel = s.scroll();
    s.input(SettingsInput::Scroll { lines: 2.0 }, &l);
    assert!(first_shown(&s) > 0, "the list moved");
    assert_eq!(s.scroll(), panel, "the panel stayed");
    let after = first_shown(&s);
    s.input(SettingsInput::Scroll { lines: -1.0 }, &l);
    assert!(first_shown(&s) < after);
    // Shift (a fine wheel) scrolls it too.
    s.input(SettingsInput::FineScroll { lines: 3.0 }, &l);
    assert!(first_shown(&s) > after);
}

#[test]
fn the_wheel_outside_the_open_list_scrolls_the_panel() {
    let mut s = long_screen();
    let l = layout();
    s.input(SettingsInput::Activate, &l);
    // Far to the right of the panel's column, off the list.
    s.input(
        SettingsInput::PointerMove {
            x: l.width() - 2.0,
            y: 5.0,
        },
        &l,
    );
    let before = first_shown(&s);
    s.input(SettingsInput::Scroll { lines: 2.0 }, &l);
    assert_eq!(first_shown(&s), before, "the list stayed");
}

#[test]
fn dragging_the_lists_scrollbar_moves_the_list() {
    let mut s = long_screen();
    let l = layout();
    s.input(SettingsInput::Activate, &l);
    let bounds = l.dropdown_at_g(s.slot(0), 48, s.grow(0)).bounds;
    let popup = PickerLayout::with_unit(bounds, l.picker_unit(), 6, false, l.scale);
    let track = popup.scrollbar_track();
    let (x, y0) = (track.x + track.width / 2.0, track.y + 2.0);
    s.input(SettingsInput::PointerMove { x, y: y0 }, &l);
    s.input(SettingsInput::PointerPress { x, y: y0 }, &l);
    assert!(
        s.snapshot().picker.is_some(),
        "a press on the bar keeps the list open"
    );
    s.input(
        SettingsInput::PointerMove {
            x,
            y: track.y + track.height * 0.5,
        },
        &l,
    );
    let middle = first_shown(&s);
    assert!(middle > 10, "dragged to the middle: {middle}");
    s.input(
        SettingsInput::PointerMove {
            x,
            y: track.y + track.height + 50.0,
        },
        &l,
    );
    assert_eq!(usize::from(first_shown(&s)), 48 - popup_rows(&s));
    s.input(SettingsInput::PointerRelease, &l);
    s.input(SettingsInput::PointerMove { x, y: track.y }, &l);
    assert!(first_shown(&s) > 10, "released: no more drag");
}

fn popup_rows(s: &SettingsScreen) -> usize {
    usize::from(s.snapshot().picker.unwrap().1.shown)
}
