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

#[test]
fn the_wheel_over_a_rate_slider_steps_it_and_shift_steps_by_one_hertz() {
    use crate::widgets::RateScale;
    const SCALE: RateScale = RateScale {
        min: 1.0,
        max: 8000.0,
        floor: 1.0,
        notches: &[1000.0, 2000.0, 3000.0, 4000.0],
        labels: &[1000.0, 2000.0, 3000.0, 4000.0],
        unlimited: false,
    };
    let rows = [spec(RowKind::Rate {
        scale: SCALE,
        value: 1000.0,
    })];
    let l = layout_of(1280.0, 720.0);
    let mut s = SettingsScreen::new(&rows, 1);
    let at = l.slider(s.slot(0), Grow::default()).bounds.centre();
    s.input(SettingsInput::PointerMove { x: at[0], y: at[1] }, &l);
    let value = |s: &SettingsScreen| match s.widget(0) {
        Some(RowWidget::Slider(slider)) => slider.value(),
        _ => panic!(),
    };
    // Wheel up raises by a notch, down lowers.
    let up = s.input(SettingsInput::Scroll { lines: -1.0 }, &l);
    assert_eq!(
        up,
        Some(SettingsAction::Changed {
            row: 0,
            value: RowValue::Slider(2000.0)
        })
    );
    s.input(SettingsInput::Scroll { lines: 1.0 }, &l);
    assert_eq!(value(&s), 1000.0);
    // Shift: one hertz.
    s.input(SettingsInput::FineScroll { lines: -1.0 }, &l);
    assert_eq!(value(&s), 1001.0);
    s.input(SettingsInput::FineScroll { lines: 1.0 }, &l);
    assert_eq!(value(&s), 1000.0);
    // The list did not scroll.
    assert_eq!(s.scroll(), 0.0);
    // Off the slider the wheel scrolls the list as before (nothing to scroll here).
    s.input(SettingsInput::PointerMove { x: 1.0, y: 1.0 }, &l);
    assert_eq!(s.input(SettingsInput::Scroll { lines: -1.0 }, &l), None);
    assert_eq!(value(&s), 1000.0);
}
