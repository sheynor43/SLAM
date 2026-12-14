//! The changed dot and the reset button of a row (ADR-0210, #449): a row that differs from
//! its default shows a dot, and the focused one a button that resets it by a hold.

use super::*;

const LONG_NS: u64 = 5_000_000_000;

fn spec(kind: RowKind) -> RowSpec {
    RowSpec {
        section: 0,
        kind,
        restart_required: false,
        group: 0,
    }
}

fn screen() -> SettingsScreen {
    SettingsScreen::new(
        &[
            spec(RowKind::Slider {
                min: 0.0,
                max: 100.0,
                step: 1.0,
                value: 30.0,
            }),
            spec(RowKind::Toggle { value: true }),
            spec(RowKind::Dropdown {
                options: 3,
                selected: 1,
            }),
            spec(RowKind::Button),
        ],
        1,
    )
}

fn layout() -> SettingsLayout {
    SettingsLayout::new(1280.0, 720.0, &Theme::default().settings())
}

fn tick(s: &mut SettingsScreen, now_ns: u64) -> Option<SettingsAction> {
    s.tick(now_ns, &layout())
}

#[test]
fn a_changed_row_is_flagged_and_gets_the_reset_button_when_focused() {
    let mut s = screen();
    assert_eq!(s.snapshot().reset_row, None);
    s.set_changed(1, true);
    assert!(s.is_changed(1) && !s.is_changed(0));
    assert!(s.snapshot().changed[1]);
    // The focus is on row 0, which is not changed.
    assert_eq!(s.reset_target(), None);
    s.input(SettingsInput::Down, &layout());
    assert_eq!(s.snapshot().reset_row, Some(1));
    // Rows of kinds that hold no value never get one, and unknown rows are ignored.
    s.set_changed(3, true);
    s.set_changed(99, true);
    s.input(SettingsInput::Down, &layout());
    s.input(SettingsInput::Down, &layout());
    assert_eq!(s.focus(), 3);
    assert_eq!(s.reset_target(), Some(3));
}

#[test]
fn holding_the_reset_key_resets_the_row_once() {
    let mut s = screen();
    s.set_changed(0, true);
    let l = layout();
    tick(&mut s, 1_000_000);
    assert_eq!(s.input(SettingsInput::ResetRow, &l), None);
    assert!(s.snapshot().reset.hold().is_some_and(|h| h.is_held()));
    // Not yet at half the time.
    assert_eq!(tick(&mut s, 400_000_000), None);
    // Held to the end: once.
    assert_eq!(
        tick(&mut s, 1_200_000_000),
        Some(SettingsAction::Reset { row: 0 })
    );
    assert_eq!(tick(&mut s, 1_300_000_000), None);
    s.input(SettingsInput::ResetRowRelease, &l);
}

#[test]
fn a_changed_design_row_can_be_reset_by_holding_its_button() {
    let mut s = SettingsScreen::new(
        &[super::tests::slider(DESIGN_SECTION, 42.0)],
        DESIGN_SECTION + 1,
    );
    let l = layout();
    s.tick(1_000_000, &l);
    s.open_page_at(DESIGN_SECTION);
    s.set_changed(0, true);
    let [x, y] = l.row_cells(s.slot(0), s.cells(0)).centre();
    s.input(SettingsInput::PointerMove { x, y }, &l);
    assert_eq!(s.reset_target(), Some(0));
    assert!(s.snapshot().reset_open);

    let [x, y] = l.reset_pill(s.slot(0), s.cells(0)).centre();
    s.input(SettingsInput::PointerMove { x, y }, &l);
    assert_eq!(s.input(SettingsInput::PointerPress { x, y }, &l), None);
    assert!(s.snapshot().reset.hold().unwrap().is_held());
    assert_eq!(
        s.tick(2_000_000_000, &l),
        Some(SettingsAction::Reset { row: 0 })
    );
}

#[test]
fn an_early_release_resets_nothing() {
    let mut s = screen();
    s.set_changed(0, true);
    let l = layout();
    tick(&mut s, 1_000_000);
    s.input(SettingsInput::ResetRow, &l);
    tick(&mut s, 300_000_000);
    assert_eq!(s.input(SettingsInput::ResetRowRelease, &l), None);
    assert_eq!(tick(&mut s, LONG_NS), None);
}

#[test]
fn a_hold_is_dropped_when_the_row_stops_being_changed() {
    let mut s = screen();
    s.set_changed(0, true);
    let l = layout();
    tick(&mut s, 1_000_000);
    s.input(SettingsInput::ResetRow, &l);
    tick(&mut s, 300_000_000);
    // The application put the value back by other means.
    s.set_changed(0, false);
    assert_eq!(tick(&mut s, LONG_NS), None);
    assert_eq!(s.reset_target(), None);
}

#[test]
fn holding_the_button_with_the_pointer_resets_and_does_not_flip_the_toggle() {
    let mut s = screen();
    s.set_changed(1, true);
    let l = layout();
    tick(&mut s, 1_000_000);
    s.input(SettingsInput::Down, &l);
    let scrolled = l.scrolled(s.shown_scroll());
    let button = scrolled.reset_pill(s.slot(1), s.cells(1));
    let (x, y) = (
        button.x + button.width / 2.0,
        button.y + button.height / 2.0,
    );
    s.input(SettingsInput::PointerMove { x, y }, &l);
    assert_eq!(s.input(SettingsInput::PointerPress { x, y }, &l), None);
    // The press was the button's: the toggle still shows its value.
    assert!(matches!(s.widget(1), Some(RowWidget::Toggle(t)) if t.value()));
    assert_eq!(tick(&mut s, 500_000_000), None);
    assert_eq!(
        tick(&mut s, 1_500_000_000),
        Some(SettingsAction::Reset { row: 1 })
    );
    s.input(SettingsInput::PointerRelease, &l);
}

#[test]
fn the_reset_pill_is_as_high_as_the_row_flush_to_the_card_and_in_the_gutter() {
    let l = layout();
    let specs = [
        spec(RowKind::Slider {
            min: 0.0,
            max: 1.0,
            step: 0.1,
            value: 0.0,
        }),
        spec(RowKind::Toggle { value: false }),
        spec(RowKind::Dropdown {
            options: 2,
            selected: 0,
        }),
    ];
    let card_edge = l.content().x + l.content().width;
    for (kind, hinted) in [(0, false), (1, false), (1, true), (2, false)] {
        let cells = row_cells_short(&widget_of(specs[kind].kind), hinted, false);
        let pill = l.reset_pill(3, cells);
        let band = l.row_cells(3, cells);
        assert_eq!((pill.y, pill.height), (band.y, band.height), "{kind}");
        assert_eq!(pill.x, card_edge, "flush against the card");
        assert!(pill.width > 0.0 && pill.width <= 2.5 * l.cell() + 0.01);
        assert!(
            pill.x + pill.width <= l.width() + 0.01,
            "inside the panel's gutter"
        );
    }
    // The name keeps the whole line: nothing is reserved for the pill.
    assert_eq!(l.reset_reserve(false), 0.0);
    assert_eq!(l.reset_reserve(true), 0.0);
}

#[test]
fn the_pill_slides_out_with_the_pointer_on_the_row_and_back_when_it_leaves() {
    let mut s = screen();
    s.set_changed(1, true);
    let l = layout();
    tick(&mut s, 1_000_000);
    s.input(SettingsInput::Down, &l);
    let scrolled = l.scrolled(s.shown_scroll());
    // The keys have the focus: out.
    assert!(s.snapshot().reset_open);
    let band = scrolled.row_cells(s.slot(1), s.cells(1));
    // The pointer on the row: out; away: back (the keyboard's claim is let go).
    s.input(
        SettingsInput::PointerMove {
            x: band.x + 40.0,
            y: band.y + band.height / 2.0,
        },
        &l,
    );
    assert!(s.snapshot().reset_open && s.snapshot().reset_row == Some(1));
    let pill = scrolled.reset_pill(s.slot(1), s.cells(1));
    s.input(
        SettingsInput::PointerMove {
            x: pill.x + pill.width / 2.0,
            y: pill.y + 2.0,
        },
        &l,
    );
    assert!(s.snapshot().reset_open, "on the pill itself it stays out");
    s.input(
        SettingsInput::PointerMove {
            x: pill.x + pill.width / 2.0,
            y: pill.y - 400.0,
        },
        &l,
    );
    assert!(
        !s.snapshot().reset_open,
        "off the row and the pill it goes back"
    );
}

#[test]
fn a_toggle_with_a_one_line_hint_is_shorter() {
    let mut s = SettingsScreen::new(&[spec(RowKind::Toggle { value: false })], 1);
    s.set_hint(0, true);
    assert_eq!(s.cells(0), TOGGLE_HINT_CELLS);
    s.set_short_hint(0, true);
    assert!(s.is_short_hint(0));
    assert_eq!(s.cells(0), TOGGLE_SHORT_HINT_CELLS);
    assert!(s.snapshot().short_hint[0]);
    // Without the hint it is the plain row.
    s.set_hint(0, false);
    assert_eq!(s.cells(0), TOGGLE_CELLS);
    // The short flag does not change the other rows.
    let mut d = SettingsScreen::new(
        &[spec(RowKind::Dropdown {
            options: 2,
            selected: 0,
        })],
        1,
    );
    d.set_hint(0, true);
    d.set_short_hint(0, true);
    assert_eq!(d.cells(0), FIELD_HINT_CELLS);
}

#[test]
fn set_value_shows_the_value_in_the_widget() {
    let mut s = screen();
    s.set_value(0, RowValue::Slider(80.0));
    s.set_value(1, RowValue::Toggle(false));
    s.set_value(2, RowValue::Choice(2));
    assert!(matches!(s.widget(0), Some(RowWidget::Slider(sl)) if sl.value() == 80.0));
    assert!(matches!(s.widget(1), Some(RowWidget::Toggle(t)) if !t.value()));
    assert!(
        matches!(s.widget(2), Some(RowWidget::Dropdown(d)) if d.selected() == 2 && d.count() == 3)
    );
}
