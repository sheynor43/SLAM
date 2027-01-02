use slam_ui::settings_screen::{RowValue, RowWidget, SettingsScreen};

use super::*;
use crate::displays::{DisplayLists, SizeLists};

const LISTS: [(Row, Row); 3] = [
    (Row::DrawRate, Row::DrawHz),
    (Row::MenuDrawRate, Row::MenuDrawHz),
    (Row::UpdateRate, Row::UpdateHz),
];

fn lists(refresh_mhz: u32) -> Box<DisplayLists> {
    Box::new(DisplayLists {
        displays: vec![SizeLists {
            fullscreen: vec![None],
            windowed: vec![[1280, 720]],
            custom_windowed: false,
            bounds: [0, 0, 1920, 1080],
            usable: [0, 0, 1920, 1080],
            refresh_mhz,
        }],
        generation: 1,
        ..DisplayLists::default()
    })
}

fn rows() -> (Rows, Settings) {
    let settings = Settings::default();
    let mut rows = Rows::new(&settings);
    rows.swap_displays(&mut lists(144_000));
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

fn slider(screen: &SettingsScreen, row: Row) -> Option<f64> {
    if screen.snapshot().hidden[row as usize] {
        return None;
    }
    match screen.widget(row as usize) {
        Some(RowWidget::Slider(slider)) => Some(slider.value()),
        other => panic!("{row:?} is a slider, not {other:?}"),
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
fn each_list_stands_over_its_slider() {
    for (list, slider) in LISTS {
        assert_eq!(list as usize + 1, slider as usize);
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
    ];
    for (i, rate) in draw.into_iter().enumerate() {
        for row in [Row::DrawRate, Row::MenuDrawRate] {
            apply(&rows, &mut s, &mut screen, row, RowValue::Choice(i));
            assert_eq!(selected(&screen, row), i);
        }
        assert_eq!((s.frame.draw, s.frame.menu_draw), (rate, rate));
        assert_eq!(slider(&screen, Row::DrawHz), None);
        assert_eq!(slider(&screen, Row::MenuDrawHz), None);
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
        assert_eq!(slider(&screen, Row::UpdateHz), None);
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
        LISTS.into_iter().zip([(5, 750.0), (5, 97.0), (4, 1500.0)])
    {
        assert_eq!(selected(&screen, list), custom);
        assert_eq!(slider(&screen, row), Some(value));
    }
}

#[test]
fn custom_picked_on_a_listed_value_shows_the_slider_and_stays_over_listed_values() {
    let (rows, mut s) = rows();
    let mut screen = screen(&rows, &s);
    let custom = RateList::Draw.custom();
    // A multiple becomes its number on this display; no limit becomes 1000.
    for (item, hz) in [(0, 288.0), (2, 1152.0), (3, 1000.0), (4, 1000.0)] {
        apply(
            &rows,
            &mut s,
            &mut screen,
            Row::DrawRate,
            RowValue::Choice(item),
        );
        assert_eq!(slider(&screen, Row::DrawHz), None);
        apply(
            &rows,
            &mut s,
            &mut screen,
            Row::DrawRate,
            RowValue::Choice(custom),
        );
        assert_eq!(s.frame.draw, DrawRate::Hz(hz));
        assert_eq!(selected(&screen, Row::DrawRate), custom);
        assert_eq!(slider(&screen, Row::DrawHz), Some(hz));
    }
    // The slider goes across 1000 and onto it without hiding.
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
    assert_eq!(slider(&screen, Row::UpdateHz), Some(2000.0));
    // A pick of the list ends it.
    apply(
        &rows,
        &mut s,
        &mut screen,
        Row::UpdateRate,
        RowValue::Choice(1),
    );
    assert_eq!(selected(&screen, Row::UpdateRate), 1);
    assert_eq!(slider(&screen, Row::UpdateHz), None);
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
        assert!(slider(&screen, row).is_some());
        assert!(!rows.is_changed(row as usize, &s), "the list resets it");
        rows.reset(&mut s, i).unwrap();
        rows.refresh(&mut screen, &s);
        assert!(!rows.is_changed(i, &s));
        assert_eq!(slider(&screen, row), None);
    }
    assert_eq!(s.frame, Settings::default().frame);
    // "Reset all" forgets the picks with the values.
    apply(
        &rows,
        &mut s,
        &mut screen,
        Row::DrawRate,
        RowValue::Choice(5),
    );
    rows.forget_custom_rates();
    rows.refresh(&mut screen, &s);
    assert_eq!(slider(&screen, Row::DrawHz), None);
}

#[test]
fn the_numbers_of_the_multiples_follow_the_display() {
    let (mut rows, mut s) = rows();
    s.frame.draw = DrawRate::Refresh(8);
    let mut screen = screen(&rows, &s);
    assert_eq!(screen.snapshot().live[..4], [288, 576, 1152, 0]);
    rows.swap_displays(&mut lists(60_000));
    rows.refresh(&mut screen, &s);
    assert_eq!(screen.snapshot().live[..4], [120, 240, 480, 0]);
    assert_eq!(selected(&screen, Row::DrawRate), 2);
}

#[test]
fn the_lists_have_their_texts_and_their_sliders_are_found_with_them() {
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
            "Custom…"
        ]
    );
    assert_eq!(draw.notes.items.len(), draw.options.len());
    assert_eq!(draw.notes.unit, " FPS");
    assert_eq!(draw.notes.items[5].note, "Any number from 30 to 8000");
    assert_eq!(draw.notes.items[5].closed, "Custom");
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
