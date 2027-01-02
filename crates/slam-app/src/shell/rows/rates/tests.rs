use slam_ui::settings_screen::{RowValue, RowWidget, SettingsScreen};

use super::*;

const LISTS: [(Row, Row); 3] = [
    (Row::DrawRate, Row::DrawHz),
    (Row::MenuDrawRate, Row::MenuDrawHz),
    (Row::UpdateRate, Row::UpdateHz),
];

fn rows() -> (Rows, Settings) {
    let settings = Settings::default();
    let mut rows = Rows::new(&settings);
    rows.set_refresh_hz(144.0);
    (rows, settings)
}

fn screen(rows: &Rows, settings: &Settings) -> SettingsScreen {
    let mut screen = SettingsScreen::new(&rows.specs(settings), SECTIONS);
    rows.refresh(&mut screen, settings);
    screen
}

fn selected(screen: &SettingsScreen, row: Row) -> usize {
    match screen.widget(row as usize) {
        Some(RowWidget::Dropdown(list)) => list.selected(),
        other => panic!("{row:?} is a list, not {other:?}"),
    }
}

fn field(screen: &SettingsScreen, row: Row) -> Option<f64> {
    if screen.snapshot().hidden[row as usize] {
        return None;
    }
    match screen.widget(row as usize) {
        Some(RowWidget::Numbers(field)) => Some(f64::from(field.values[0])),
        other => panic!("{row:?} is a number field, not {other:?}"),
    }
}

/// Applies `value` as the panel does.
fn apply(
    rows: &Rows,
    settings: &mut Settings,
    screen: &mut SettingsScreen,
    row: Row,
    value: RowValue,
) {
    rows.apply(settings, row as usize, value);
    rows.refresh(screen, settings);
}

#[test]
fn each_list_stands_over_its_field() {
    for (list, field) in LISTS {
        assert_eq!(list as usize + 1, field as usize);
    }
}

#[test]
fn every_item_writes_its_rate() {
    let (rows, mut s) = rows();
    let mut screen = screen(&rows, &s);
    let draw = [
        DrawRate::Refresh(2),
        DrawRate::Refresh(4),
        DrawRate::Refresh(8),
        DrawRate::Hz(1000.0),
        DrawRate::Unlimited,
        DrawRate::Vrr,
    ];
    for (i, rate) in draw.into_iter().enumerate() {
        for row in [Row::DrawRate, Row::MenuDrawRate] {
            apply(&rows, &mut s, &mut screen, row, RowValue::Choice(i));
            assert_eq!(selected(&screen, row), i);
        }
        assert_eq!((s.frame.draw, s.frame.menu_draw), (rate, rate));
        assert_eq!(field(&screen, Row::DrawHz), None);
        assert_eq!(field(&screen, Row::MenuDrawHz), None);
    }
    for (i, hz) in [1000.0, 2000.0, 4000.0, 8000.0].into_iter().enumerate() {
        apply(
            &rows,
            &mut s,
            &mut screen,
            Row::UpdateRate,
            RowValue::Choice(i),
        );
        assert_eq!(s.frame.update_hz, hz);
        assert_eq!(field(&screen, Row::UpdateHz), None);
    }
    let before = s.clone();
    apply(
        &rows,
        &mut s,
        &mut screen,
        Row::DrawRate,
        RowValue::Choice(99),
    );
    assert_eq!(s, before);
}

#[test]
fn a_number_the_list_does_not_have_opens_as_custom() {
    let (rows, mut s) = rows();
    s.frame.draw = DrawRate::Hz(750.0);
    s.frame.menu_draw = DrawRate::Hz(97.0);
    s.frame.update_hz = 1500.0;
    let screen = screen(&rows, &s);
    for ((list, row), (custom, value)) in
        LISTS.into_iter().zip([(6, 750.0), (6, 97.0), (4, 1500.0)])
    {
        assert_eq!(selected(&screen, list), custom);
        assert_eq!(field(&screen, row), Some(value));
    }
}

#[test]
fn custom_picked_on_a_listed_value_shows_the_field_and_stays_over_listed_values() {
    let (rows, mut s) = rows();
    let mut screen = screen(&rows, &s);
    let custom = RateList::Draw.custom();
    // A multiple becomes its number on this display; no limit becomes 1000.
    for (item, hz) in [
        (0, 288.0),
        (2, 1152.0),
        (3, 1000.0),
        (4, 1000.0),
        (5, 142.0),
    ] {
        apply(
            &rows,
            &mut s,
            &mut screen,
            Row::DrawRate,
            RowValue::Choice(item),
        );
        assert_eq!(field(&screen, Row::DrawHz), None);
        apply(
            &rows,
            &mut s,
            &mut screen,
            Row::DrawRate,
            RowValue::Choice(custom),
        );
        assert_eq!(s.frame.draw, DrawRate::Hz(hz));
        assert_eq!(selected(&screen, Row::DrawRate), custom);
        assert_eq!(field(&screen, Row::DrawHz), Some(hz));
    }
    // The field takes 1000 and numbers around it without hiding.
    for hz in [990.0, 1000.0, 1010.0, 1000.0] {
        apply(
            &rows,
            &mut s,
            &mut screen,
            Row::DrawHz,
            RowValue::Slider(hz),
        );
        assert_eq!(s.frame.draw, DrawRate::Hz(hz));
        assert_eq!(selected(&screen, Row::DrawRate), custom);
    }
    // The same for a number that opened as custom.
    s.frame.update_hz = 1500.0;
    rows.refresh(&mut screen, &s);
    apply(
        &rows,
        &mut s,
        &mut screen,
        Row::UpdateHz,
        RowValue::Slider(2000.0),
    );
    assert_eq!(
        selected(&screen, Row::UpdateRate),
        RateList::Update.custom()
    );
    assert_eq!(field(&screen, Row::UpdateHz), Some(2000.0));
    // A pick of the list ends it.
    apply(
        &rows,
        &mut s,
        &mut screen,
        Row::UpdateRate,
        RowValue::Choice(1),
    );
    assert_eq!(selected(&screen, Row::UpdateRate), 1);
    assert_eq!(field(&screen, Row::UpdateHz), None);
}

#[test]
fn only_custom_has_a_field_for_the_caret() {
    let (rows, _) = rows();
    for (list, field) in LISTS {
        let custom = RateList::of_list(list).unwrap().custom();
        let chosen = |i| rows.custom_field(list as usize, RowValue::Choice(i));
        assert_eq!(chosen(custom), Some(field as usize));
        assert_eq!(chosen(0), None);
    }
    assert_eq!(
        rows.custom_field(Row::DrawHz as usize, RowValue::Choice(6)),
        None
    );
}

#[test]
fn reset_goes_back_to_the_1000_item() {
    let (rows, mut s) = rows();
    let mut screen = screen(&rows, &s);
    for (list, row) in LISTS {
        let i = list as usize;
        assert!(!rows.is_changed(i, &s));
        let custom = RateList::of_list(list).unwrap().custom();
        // Picked on the default value: the value is the same, the row is changed.
        apply(&rows, &mut s, &mut screen, list, RowValue::Choice(custom));
        assert!(rows.is_changed(i, &s));
        assert!(field(&screen, row).is_some());
        assert!(!rows.is_changed(row as usize, &s), "the list resets it");
        rows.reset(&mut s, i).unwrap();
        rows.refresh(&mut screen, &s);
        assert!(!rows.is_changed(i, &s));
        assert_eq!(field(&screen, row), None);
    }
    assert_eq!(s.frame, Settings::default().frame);
    // "Reset all" forgets the picks with the values.
    apply(
        &rows,
        &mut s,
        &mut screen,
        Row::DrawRate,
        RowValue::Choice(RateList::Draw.custom()),
    );
    rows.forget_custom_rates();
    rows.refresh(&mut screen, &s);
    assert_eq!(field(&screen, Row::DrawHz), None);
}

#[test]
fn the_numbers_of_the_multiples_follow_the_display() {
    let (mut rows, mut s) = rows();
    s.frame.draw = DrawRate::Refresh(8);
    let mut screen = screen(&rows, &s);
    assert_eq!(screen.snapshot().live[..6], [288, 576, 1152, 0, 0, 142]);
    assert!(rows.set_refresh_hz(60.0));
    assert!(!rows.set_refresh_hz(60.0));
    rows.refresh(&mut screen, &s);
    assert_eq!(screen.snapshot().live[..6], [120, 240, 480, 0, 0, 58]);
    assert_eq!(selected(&screen, Row::DrawRate), 2);
}

#[test]
fn the_lists_have_their_texts_and_their_fields_are_found_with_them() {
    let (rows, _) = rows();
    let localizer = Localizer::builtin().unwrap();
    localizer.set_language("en").unwrap();
    let labels = rows.labels(&localizer);
    let draw = &labels.rows[Row::DrawRate as usize];
    assert_eq!(
        draw.options,
        [
            "2× refresh rate",
            "4× refresh rate",
            "8× refresh rate",
            "1000 FPS",
            "Unlimited",
            "VSync (VRR)",
            "Custom…"
        ]
    );
    assert_eq!(draw.notes.items.len(), draw.options.len());
    assert_eq!(draw.notes.unit, " FPS");
    assert_eq!(draw.notes.items[6].note, "Any number from 30 to 8000");
    assert_eq!(draw.notes.items[6].closed, "Custom");
    let update = &labels.rows[Row::UpdateRate as usize];
    assert_eq!(
        update.options,
        ["1000 Hz", "2000 Hz", "4000 Hz", "8000 Hz", "Custom…"]
    );
    assert_eq!(update.notes.items[4].note, "Any number from 250 to 8000");
    for language in ["ru", "zh-CN"] {
        localizer.set_language(language).unwrap();
        let labels = rows.labels(&localizer);
        for (list, _) in LISTS {
            let row = &labels.rows[list as usize];
            assert_eq!(row.notes.items.len(), row.options.len());
            let texts = row.notes.items.iter().map(|i| &i.note).chain(&row.options);
            for text in texts {
                assert!(!text.starts_with("settings-"), "{language}: {text}");
            }
        }
    }
    let texts = Rows::search_texts(&localizer);
    for (list, slider) in LISTS {
        assert_eq!(texts[list as usize], texts[slider as usize]);
    }
}
