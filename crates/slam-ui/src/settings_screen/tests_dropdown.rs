//! The open lists' height cap in lazer units, the inner scroll that keeps the focus in view,
//! the panel's scroll that shows the capped list and no more, and the rate sliders' wheel
//! (ADR-0210).

use super::*;

fn spec(kind: RowKind) -> RowSpec {
    RowSpec {
        section: 0,
        kind,
        restart_required: false,
        group: 0,
    }
}

fn dropdown(options: usize) -> RowSpec {
    spec(RowKind::Dropdown {
        options,
        selected: 0,
    })
}

fn slider() -> RowSpec {
    spec(RowKind::Slider {
        min: 0.0,
        max: 100.0,
        step: 1.0,
        value: 5.0,
    })
}

fn layout_of(width: f32, height: f32) -> SettingsLayout {
    panel::panel_layout(width, height, &Theme::default())
}

#[test]
fn a_dropdown_list_is_at_most_200_lazer_units_high() {
    // Lazer's 1024x768 space: the panel is 460 units wide and a unit is a pixel.
    let l = layout_of(1024.0, 768.0);
    assert!((l.lazer_unit() - 1.0).abs() < 0.02, "{}", l.lazer_unit());
    assert!((l.dropdown_max_height() - 200.0).abs() < 4.0);
    for (w, h) in [(1024.0, 768.0), (1920.0, 1080.0), (1280.0, 720.0)] {
        let l = layout_of(w, h);
        let list = l.dropdown_at(0, 60).list();
        let cap = 200.0 * l.lazer_unit();
        assert!(
            list.height <= cap + 0.01,
            "{} over {cap} at {w}x{h}",
            list.height
        );
        // As many whole options as fit: one more would not.
        let option = l.dropdown_at(0, 60).bounds.height;
        assert!(
            list.height + option > cap,
            "{} +{option} fits {cap}",
            list.height
        );
        // A short list is not stretched.
        assert_eq!(
            l.dropdown_at(0, 2).list().height,
            2.0 * option,
            "two options take two rows"
        );
    }
}

#[test]
fn the_searchable_popups_options_fit_the_cap_and_its_field_and_hints_come_on_top() {
    let l = layout_of(1920.0, 1080.0);
    let bounds = l.dropdown_at(0, 60).bounds;
    let rows = l.picker_rows();
    assert!((1..=PICKER_ROWS).contains(&rows));
    let popup = PickerLayout::with_unit(bounds, l.picker_unit(), rows, true, l.scale);
    assert!(popup.items().height <= l.dropdown_max_height() + 0.01);
    assert!(popup.field.y + popup.field.height <= popup.items().y);
    assert!(popup.hints.y >= popup.items().y + popup.items().height);
    assert!(popup.panel.y + popup.panel.height >= popup.hints.y + popup.hints.height);
}

fn open_dropdown_screen(options: usize) -> (SettingsScreen, SettingsLayout) {
    let rows: Vec<RowSpec> = std::iter::once(dropdown(options))
        .chain((0..30).map(|_| slider()))
        .collect();
    (SettingsScreen::new(&rows, 1), layout_of(1280.0, 720.0))
}

#[test]
fn the_inner_scroll_keeps_the_highlighted_option_in_view() {
    let (mut s, l) = open_dropdown_screen(60);
    s.input(SettingsInput::Activate, &l);
    let visible = l.dropdown_at(0, 60).visible();
    assert!(visible < 60);
    for step in 0..59 {
        s.input(SettingsInput::Down, &l);
        let RowWidget::Dropdown(d) = s.widget(0).unwrap() else {
            panic!()
        };
        assert!(
            d.highlight() >= d.scroll() && d.highlight() < d.scroll() + visible,
            "step {step}: highlight {} outside {}..{}",
            d.highlight(),
            d.scroll(),
            d.scroll() + visible
        );
    }
    for _ in 0..59 {
        s.input(SettingsInput::Up, &l);
    }
    let RowWidget::Dropdown(d) = s.widget(0).unwrap() else {
        panic!()
    };
    assert_eq!((d.highlight(), d.scroll()), (0, 0));
}

#[test]
fn the_panel_scrolls_only_as_much_as_the_capped_list_needs() {
    // The dropdown is the last row of a long list: opening it scrolls the panel just far
    // enough to show the capped list whole, its bottom at the viewport's, not past it.
    let rows: Vec<RowSpec> = (0..12).map(|_| slider()).chain([dropdown(60)]).collect();
    let l = layout_of(1280.0, 720.0);
    let mut s = SettingsScreen::new(&rows, 1);
    for _ in 0..12 {
        s.input(SettingsInput::Down, &l);
    }
    assert_eq!(s.focus(), 12);
    s.input(SettingsInput::Activate, &l);
    s.tick(10_000_000_000, &l);
    let scrolled = l.scrolled(s.shown_scroll());
    let boxed = scrolled.dropdown_at(s.slot(12), 60);
    let list = boxed.list();
    let content = l.content();
    let bottom = list.y + list.height + l.card_pad();
    let edge = content.y + content.height;
    assert!(
        bottom <= edge + 0.5,
        "the list ends {bottom} past the viewport {edge}"
    );
    assert!(
        bottom >= edge - 0.5,
        "scrolled further than needed: {bottom} against {edge}"
    );
    // The uncapped list would have asked for far more.
    let uncapped = DropdownLayout::new(boxed.bounds, 60, l.scale).below(720.0);
    assert!(list.height < uncapped.list().height);
}

/// A list of sliders under a window that holds only some of them; the first is a rate.
fn sliders_screen() -> (SettingsScreen, SettingsLayout) {
    use crate::widgets::RateScale;
    const SCALE: RateScale = RateScale {
        min: 1.0,
        max: 8000.0,
        floor: 1.0,
        notches: &[1000.0, 2000.0, 3000.0, 4000.0],
        labels: &[1000.0, 2000.0, 3000.0, 4000.0],
        unlimited: false,
    };
    let mut rows = vec![spec(RowKind::Rate {
        scale: SCALE,
        value: 1000.0,
    })];
    rows.push(spec(RowKind::Slider {
        min: 0.0,
        max: 100.0,
        step: 5.0,
        value: 50.0,
    }));
    rows.push(spec(RowKind::Slider {
        min: 0.1,
        max: 2.0,
        step: 0.1,
        value: 1.0,
    }));
    rows.extend((0..30).map(|_| {
        spec(RowKind::Slider {
            min: 0.0,
            max: 10.0,
            step: 1.0,
            value: 5.0,
        })
    }));
    let l = layout_of(1280.0, 720.0);
    (SettingsScreen::new(&rows, 1), l)
}

fn value_of(s: &SettingsScreen, row: usize) -> f64 {
    match s.widget(row) {
        Some(RowWidget::Slider(slider)) => slider.value(),
        _ => panic!(),
    }
}

/// Clicks on slider `row`'s value chip... no: on its knob, then lets go.
fn click_slider(s: &mut SettingsScreen, l: &SettingsLayout, row: usize) {
    let at = l.slider(s.slot(row), s.grow(row));
    let RowWidget::Slider(slider) = s.widget(row).copied().unwrap() else {
        panic!()
    };
    let x = at.track.x + at.track.width * slider.fraction();
    let y = at.bounds.centre()[1];
    s.input(SettingsInput::PointerMove { x, y }, l);
    s.input(SettingsInput::PointerPress { x, y }, l);
    s.input(SettingsInput::PointerRelease, l);
}

#[test]
fn the_wheel_over_an_inactive_slider_scrolls_the_panel() {
    let (mut s, l) = sliders_screen();
    for row in 0..3 {
        let at = l.slider(s.slot(row), s.grow(row)).bounds.centre();
        s.input(SettingsInput::PointerMove { x: at[0], y: at[1] }, &l);
        let before = value_of(&s, row);
        let scroll = s.scroll();
        assert_eq!(s.input(SettingsInput::Scroll { lines: 1.0 }, &l), None);
        assert_eq!(value_of(&s, row), before, "row {row}");
        assert!(s.scroll() > scroll, "row {row} scrolled the list");
        s.input(SettingsInput::Scroll { lines: -1.0 }, &l);
    }
}

#[test]
fn a_clicked_slider_is_active_and_the_wheel_changes_it_by_one_unit() {
    let (mut s, l) = sliders_screen();
    // A rate: one hertz; with Shift a notch.
    click_slider(&mut s, &l, 0);
    assert_eq!(s.active_slider(), Some(0));
    let scroll = s.scroll();
    let up = s.input(SettingsInput::Scroll { lines: -1.0 }, &l);
    assert!(matches!(
        up,
        Some(SettingsAction::Changed { row: 0, value: RowValue::Slider(v) }) if v == 1001.0
    ));
    s.input(SettingsInput::Scroll { lines: 1.0 }, &l);
    s.input(SettingsInput::Scroll { lines: 1.0 }, &l);
    assert_eq!(value_of(&s, 0), 999.0);
    s.input(SettingsInput::FineScroll { lines: -1.0 }, &l);
    assert_eq!(value_of(&s, 0), 1000.0, "Shift: to the next notch");
    assert_eq!(s.scroll(), scroll, "the list did not scroll");
    // A slider whose step is 5 changes by 1; one whose values are fractions by 0.01.
    click_slider(&mut s, &l, 1);
    assert_eq!(s.active_slider(), Some(1));
    let before = value_of(&s, 1);
    s.input(SettingsInput::Scroll { lines: -1.0 }, &l);
    assert!((value_of(&s, 1) - before - 1.0).abs() < 1e-9);
    click_slider(&mut s, &l, 2);
    let before = value_of(&s, 2);
    s.input(SettingsInput::Scroll { lines: 1.0 }, &l);
    assert!((value_of(&s, 2) - before + 0.01).abs() < 1e-9);
    // The ring shows on the active one only.
    for row in 0..3 {
        let RowWidget::Slider(w) = s.widget(row).unwrap() else {
            panic!()
        };
        assert_eq!(w.is_focused(), row == 2, "row {row}");
    }
}

#[test]
fn the_arrows_step_a_slider_by_one_unit_whatever_its_marks() {
    let (mut s, l) = sliders_screen();
    // Keyboard focus is enough.
    s.input(SettingsInput::Right, &l);
    assert_eq!(value_of(&s, 0), 1001.0, "a rate: one hertz");
    s.input(SettingsInput::Left, &l);
    s.input(SettingsInput::Left, &l);
    assert_eq!(value_of(&s, 0), 999.0);
    s.input(SettingsInput::FineRight, &l);
    assert_eq!(value_of(&s, 0), 1000.0, "Shift: the notch");
    s.input(SettingsInput::Down, &l);
    s.input(SettingsInput::Right, &l);
    assert_eq!(value_of(&s, 1), 51.0);
    s.input(SettingsInput::Down, &l);
    s.input(SettingsInput::Left, &l);
    assert!((value_of(&s, 2) - 0.99).abs() < 1e-9);
    s.input(SettingsInput::Right, &l);
    s.input(SettingsInput::Right, &l);
    assert!((value_of(&s, 2) - 1.01).abs() < 1e-9);
}

#[test]
fn a_slider_lets_go_on_a_press_elsewhere_escape_and_a_scroll_off_it() {
    let (mut s, l) = sliders_screen();
    click_slider(&mut s, &l, 1);
    assert_eq!(s.active_slider(), Some(1));
    // Escape: it lets go, the panel stays.
    assert_eq!(s.input(SettingsInput::Back, &l), None);
    assert_eq!(s.active_slider(), None);
    click_slider(&mut s, &l, 1);
    // A press on another row.
    click_slider(&mut s, &l, 2);
    assert_eq!(s.active_slider(), Some(2));
    let x = l.content().x + 2.0;
    let y = l.content().y + l.content().height - 2.0;
    s.input(SettingsInput::PointerMove { x, y }, &l);
    s.input(SettingsInput::PointerPress { x: 1.0, y: 1.0 }, &l);
    assert_eq!(s.active_slider(), None);
    // The wheel with the pointer off the active slider scrolls the list and lets it go.
    click_slider(&mut s, &l, 1);
    s.input(SettingsInput::PointerMove { x, y }, &l);
    let before = value_of(&s, 1);
    s.input(SettingsInput::Scroll { lines: 1.0 }, &l);
    assert_eq!(s.active_slider(), None);
    assert_eq!(value_of(&s, 1), before);
    assert!(s.scroll() > 0.0);
}

#[test]
fn a_dropdown_is_as_tall_as_the_option_it_shows_not_its_longest() {
    let mut s = SettingsScreen::new(&[dropdown(3), dropdown(3)], 1);
    // The second option of each wraps to two lines; the others fit one.
    s.set_option_grows(0, Arc::from([0, LINE_CELLS, 0]));
    s.set_option_grows(1, Arc::from([0, LINE_CELLS, 0]));
    let l = layout_of(1920.0, 1080.0);
    let height = |s: &SettingsScreen, row: usize| l.widget_g(s.slot(row), s.grow(row)).height;
    // Two one-line values side by side are the same height, whatever their lists hold.
    assert_eq!(height(&s, 0), height(&s, 1));
    assert_eq!(s.grow(0).value, 0);
    let one_line = height(&s, 0);
    // That is the plain box's height: nothing was added for the long option.
    assert_eq!(one_line, l.widget_g(s.slot(0), Grow::default()).height);
    // Only the row whose shown option wraps grows, by a line, and the row under it moves down.
    let below = s.slot(1);
    s.set_choice(0, 1);
    assert_eq!(s.grow(0).value, LINE_CELLS);
    assert!(height(&s, 0) > one_line);
    assert_eq!(s.grow(1).value, 0);
    assert!(s.slot(1) > below, "the rows below make room");
    s.set_choice(0, 2);
    assert_eq!(s.grow(0).value, 0);
    assert_eq!(s.slot(1), below, "and give it back");
}
