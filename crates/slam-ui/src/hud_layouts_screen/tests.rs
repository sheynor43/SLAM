use super::*;

const T0: u64 = 1_000;

fn layout() -> LayoutsLayout {
    LayoutsLayout::new(1280.0, 720.0, &Theme::default())
}

fn rows() -> Arc<[LayoutRow]> {
    ["stable", "lazer", "SLAM", "Mine", "Other"]
        .iter()
        .enumerate()
        .map(|(i, n)| LayoutRow {
            name: (*n).to_owned(),
            builtin: i < 3,
        })
        .collect()
}

fn screen() -> LayoutsScreen {
    let mut s = LayoutsScreen::new();
    s.set_rows(rows(), Some(0), 0);
    s
}

fn key(s: &mut LayoutsScreen, input: SettingsInput) -> Option<LayoutsEvent> {
    s.input(input, &layout(), T0)
}

fn point(s: &mut LayoutsScreen, r: Rect, press: bool, now: u64) -> Option<LayoutsEvent> {
    let [x, y] = r.centre();
    s.input(SettingsInput::PointerMove { x, y }, &layout(), now);
    if press {
        s.input(SettingsInput::PointerPress { x, y }, &layout(), now)
    } else {
        None
    }
}

fn button_rect(b: Button) -> Rect {
    layout().buttons[Button::ALL.iter().position(|x| *x == b).unwrap()]
}

#[test]
fn builtins_only_activate_and_duplicate() {
    let mut s = screen();
    s.set_rows(rows(), Some(0), 1);
    assert!(s.enabled(Button::Activate));
    assert!(s.enabled(Button::Duplicate));
    assert!(!s.enabled(Button::Rename));
    assert!(!s.enabled(Button::Delete));
    assert!(point(&mut s, button_rect(Button::Rename), true, T0).is_none());
    assert!(!s.is_renaming());
    // The delete hold does not start on a built-in.
    point(&mut s, button_rect(Button::Delete), true, T0);
    assert_eq!(s.poll(T0 + 2_000_000_000), None);
}

#[test]
fn the_active_layout_cannot_be_made_active_again() {
    let mut s = screen();
    assert!(!s.enabled(Button::Activate));
    assert_eq!(key(&mut s, SettingsInput::Activate), None);
    key(&mut s, SettingsInput::Down);
    assert_eq!(
        key(&mut s, SettingsInput::Activate),
        Some(LayoutsEvent::Activate(1))
    );
}

#[test]
fn duplicate_and_back_by_pointer() {
    let mut s = screen();
    assert_eq!(
        point(&mut s, button_rect(Button::Duplicate), true, T0),
        Some(LayoutsEvent::Duplicate(0))
    );
    assert_eq!(
        point(&mut s, button_rect(Button::Back), true, T0),
        Some(LayoutsEvent::Back)
    );
    assert_eq!(key(&mut s, SettingsInput::Back), Some(LayoutsEvent::Back));
}

#[test]
fn clicking_a_row_selects_it() {
    let mut s = screen();
    let r = layout().row_rect(3, 0);
    point(&mut s, r, true, T0);
    assert_eq!(s.selected(), 3);
    assert!(s.enabled(Button::Delete));
}

#[test]
fn set_rows_selects_the_given_row_and_clamps() {
    let mut s = screen();
    s.set_rows(rows(), Some(0), 4);
    assert_eq!(s.selected(), 4);
    s.set_rows(rows(), Some(0), 99);
    assert_eq!(s.selected(), 4);
}

#[test]
fn up_and_down_wrap() {
    let mut s = screen();
    key(&mut s, SettingsInput::Up);
    assert_eq!(s.selected(), 4);
    key(&mut s, SettingsInput::Down);
    assert_eq!(s.selected(), 0);
}

#[test]
fn keyboard_focus_reaches_buttons_but_not_delete() {
    let mut s = screen();
    s.set_rows(rows(), Some(0), 3);
    key(&mut s, SettingsInput::Right);
    assert_eq!(s.focus(), Focus::Button(Button::Activate));
    key(&mut s, SettingsInput::Right);
    assert_eq!(s.focus(), Focus::Button(Button::Duplicate));
    assert_eq!(
        key(&mut s, SettingsInput::Activate),
        Some(LayoutsEvent::Duplicate(3))
    );
    key(&mut s, SettingsInput::Right);
    key(&mut s, SettingsInput::Right);
    assert_eq!(s.focus(), Focus::Button(Button::Export));
    key(&mut s, SettingsInput::Right);
    assert_eq!(s.focus(), Focus::Button(Button::Back));
    assert_eq!(
        key(&mut s, SettingsInput::Activate),
        Some(LayoutsEvent::Back)
    );
}

#[test]
fn rename_confirms_a_free_name() {
    let mut s = screen();
    s.set_rows(rows(), Some(0), 3);
    point(&mut s, button_rect(Button::Rename), true, T0);
    assert!(s.is_renaming());
    for _ in 0..4 {
        key(&mut s, SettingsInput::Erase);
    }
    for c in " New".chars() {
        key(&mut s, SettingsInput::Type(c));
    }
    assert_eq!(
        key(&mut s, SettingsInput::Activate),
        Some(LayoutsEvent::Rename(3, "New".into()))
    );
    // The field stays until the application answers.
    assert!(s.is_renaming());
    s.set_rows(rows(), Some(0), 3);
    assert!(!s.is_renaming());
}

#[test]
fn rename_refuses_taken_and_empty_names() {
    let mut s = screen();
    s.set_rows(rows(), Some(0), 3);
    point(&mut s, button_rect(Button::Rename), true, T0);
    for _ in 0..4 {
        key(&mut s, SettingsInput::Erase);
    }
    assert_eq!(key(&mut s, SettingsInput::Activate), None);
    assert_eq!(s.message(), Some(Message::NameEmpty));
    for c in "other".chars() {
        key(&mut s, SettingsInput::Type(c));
    }
    assert_eq!(s.message(), None);
    assert_eq!(key(&mut s, SettingsInput::Activate), None);
    assert_eq!(s.message(), Some(Message::NameTaken));
    // A built-in's name is taken too.
    for _ in 0..5 {
        key(&mut s, SettingsInput::Erase);
    }
    for c in "Lazer".chars() {
        key(&mut s, SettingsInput::Type(c));
    }
    key(&mut s, SettingsInput::Activate);
    assert_eq!(s.message(), Some(Message::NameTaken));
    assert!(s.is_renaming());
    // Esc leaves the field, not the screen.
    assert_eq!(key(&mut s, SettingsInput::Back), None);
    assert!(!s.is_renaming());
}

#[test]
fn renaming_to_the_same_name_closes_the_field() {
    let mut s = screen();
    s.set_rows(rows(), Some(0), 3);
    point(&mut s, button_rect(Button::Rename), true, T0);
    assert_eq!(key(&mut s, SettingsInput::Activate), None);
    assert!(!s.is_renaming());
    assert_eq!(s.message(), None);
}

#[test]
fn delete_needs_the_whole_hold() {
    let mut s = screen();
    s.set_hold_ns(1_000);
    s.set_rows(rows(), Some(0), 3);
    point(&mut s, button_rect(Button::Delete), true, T0);
    assert_eq!(s.poll(T0 + 500), None);
    assert_eq!(s.poll(T0 + 1_000), Some(LayoutsEvent::Delete(3)));
    assert_eq!(s.poll(T0 + 5_000), None);
}

#[test]
fn letting_go_or_leaving_the_button_cancels_the_hold() {
    let mut s = screen();
    s.set_hold_ns(1_000);
    s.set_rows(rows(), Some(0), 3);
    point(&mut s, button_rect(Button::Delete), true, T0);
    key(&mut s, SettingsInput::PointerRelease);
    assert_eq!(s.poll(T0 + 2_000), None);
    point(&mut s, button_rect(Button::Delete), true, T0);
    point(&mut s, button_rect(Button::Back), false, T0 + 100);
    assert_eq!(s.poll(T0 + 2_000), None);
}

#[test]
fn the_delete_key_does_nothing() {
    let mut s = screen();
    s.set_rows(rows(), Some(0), 3);
    assert_eq!(key(&mut s, SettingsInput::Clear), None);
    assert_eq!(s.poll(T0 + 5_000_000_000), None);
}

#[test]
fn the_frame_reports_hold_progress_and_enabled_buttons() {
    let mut s = screen();
    s.set_hold_ns(1_000);
    s.set_rows(rows(), Some(0), 3);
    point(&mut s, button_rect(Button::Delete), true, T0);
    let f = s.frame();
    assert_eq!(f.hold_progress(T0 + 500), 0.5);
    assert_eq!(f.enabled, [true; 6]);
    assert_eq!(f.active, Some(0));
}

#[test]
fn the_list_scrolls_with_the_wheel_and_the_selection() {
    let many: Arc<[LayoutRow]> = (0..60)
        .map(|i| LayoutRow {
            name: format!("L{i}"),
            builtin: false,
        })
        .collect();
    let mut s = LayoutsScreen::new();
    s.set_rows(many, None, 0);
    key(&mut s, SettingsInput::Scroll { lines: 3.0 });
    assert_eq!(s.frame().scroll, 3);
    key(&mut s, SettingsInput::Up);
    assert_eq!(s.selected(), 59);
    assert!(s.frame().scroll > 3);
}

#[test]
fn any_layout_can_be_exported() {
    let mut s = screen();
    // A built-in one.
    assert!(s.enabled(Button::Export));
    assert_eq!(
        point(&mut s, button_rect(Button::Export), true, T0),
        Some(LayoutsEvent::Export(0))
    );
    // An own one, by the keyboard: the focus reaches the button after Rename.
    s.set_rows(rows(), Some(0), 3);
    let mut seen = None;
    for _ in 0..6 {
        key(&mut s, SettingsInput::Right);
        if s.focus() == Focus::Button(Button::Export) {
            seen = key(&mut s, SettingsInput::Activate);
            break;
        }
    }
    assert_eq!(seen, Some(LayoutsEvent::Export(3)));
}
