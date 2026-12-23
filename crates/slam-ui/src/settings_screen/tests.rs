use super::*;

fn theme() -> Theme {
    Theme::default()
}

// The grid: cells of a section header, a group's head and tail, a field row and a toggle row.
const SH: usize = SECTION_HEAD_CELLS as usize;
const GH: usize = GROUP_HEAD_CELLS as usize;
const GT: usize = GROUP_TAIL_CELLS as usize;
const FC: usize = FIELD_CELLS as usize;
const SC: usize = SLIDER_CELLS as usize;
const TC: usize = TOGGLE_CELLS as usize;
const NC: usize = NOTE_CELLS as usize;

/// The cells of a section of `n` field rows in one group, header to tail.
fn block(n: usize) -> usize {
    SH + GH + n * SC + GT
}

/// A wheel input that scrolls `cells` cells.
fn wheel(cells: f32) -> SettingsInput {
    SettingsInput::Scroll {
        lines: cells / WHEEL_CELLS,
    }
}

pub(super) fn layout() -> SettingsLayout {
    SettingsLayout::new(1280.0, 720.0, &theme())
}

pub(super) fn slider(section: usize, value: f64) -> RowSpec {
    RowSpec {
        section,
        kind: RowKind::Slider {
            min: 0.0,
            max: 100.0,
            step: 1.0,
            value,
        },
        restart_required: false,
        group: 0,
    }
}

pub(super) fn toggle(section: usize, value: bool) -> RowSpec {
    RowSpec {
        section,
        kind: RowKind::Toggle { value },
        restart_required: false,
        group: 0,
    }
}

pub(super) fn dropdown(section: usize, options: usize, selected: usize) -> RowSpec {
    RowSpec {
        section,
        kind: RowKind::Dropdown { options, selected },
        restart_required: false,
        group: 0,
    }
}

/// Section 0: slider, toggle, dropdown. Section 1: slider.
fn screen() -> SettingsScreen {
    SettingsScreen::new(
        &[
            slider(0, 50.0),
            toggle(0, false),
            dropdown(0, 4, 1),
            slider(1, 10.0),
        ],
        2,
    )
}

pub(super) fn input(screen: &mut SettingsScreen, input: SettingsInput) -> Option<SettingsAction> {
    screen.input(input, &layout())
}

#[test]
fn starts_on_the_first_row_of_the_first_section() {
    let s = screen();
    assert_eq!((s.section(), s.focus(), s.sections()), (0, 0, 2));
    // The one list: header, group head, three rows, group tail; header, head, one row, tail.
    let second = SH + GH + SC + TC + FC + GT;
    assert_eq!((s.header(0), s.header(1)), (Some(0), Some(second)));
    assert_eq!(
        (s.slot(0), s.slot(1), s.slot(2), s.slot(3)),
        (SH + GH, SH + GH + SC, SH + GH + SC + TC, second + SH + GH)
    );
    assert_eq!(s.lines(), second + block(1));
}

#[test]
fn up_and_down_walk_the_one_list_across_sections() {
    let mut s = screen();
    assert_eq!(input(&mut s, SettingsInput::Up), None);
    assert_eq!(s.focus(), 0);
    input(&mut s, SettingsInput::Down);
    input(&mut s, SettingsInput::Down);
    assert_eq!(s.focus(), 2);
    // The second section's row follows the first's, past its header.
    input(&mut s, SettingsInput::Down);
    assert_eq!(s.focus(), 3);
    input(&mut s, SettingsInput::Down);
    assert_eq!(s.focus(), 3);
    input(&mut s, SettingsInput::Up);
    assert_eq!(s.focus(), 2);
    input(&mut s, SettingsInput::Up);
    assert_eq!(s.focus(), 1);
}

#[test]
fn sections_switch_and_wrap_and_focus_their_first_row() {
    let mut s = screen();
    input(&mut s, SettingsInput::NextSection);
    assert_eq!((s.section(), s.focus()), (1, 3));
    input(&mut s, SettingsInput::NextSection);
    assert_eq!((s.section(), s.focus()), (0, 0));
    input(&mut s, SettingsInput::PrevSection);
    assert_eq!((s.section(), s.focus()), (1, 3));
}

#[test]
fn keys_change_a_slider_and_a_toggle() {
    let mut s = screen();
    assert_eq!(
        input(&mut s, SettingsInput::Right),
        Some(SettingsAction::Changed {
            row: 0,
            value: RowValue::Slider(51.0)
        })
    );
    assert_eq!(
        input(&mut s, SettingsInput::Left),
        Some(SettingsAction::Changed {
            row: 0,
            value: RowValue::Slider(50.0)
        })
    );
    input(&mut s, SettingsInput::Down);
    assert_eq!(
        input(&mut s, SettingsInput::Activate),
        Some(SettingsAction::Changed {
            row: 1,
            value: RowValue::Toggle(true)
        })
    );
    // Arrows leave a toggle alone.
    assert_eq!(input(&mut s, SettingsInput::Left), None);
}

#[test]
fn a_closed_dropdown_steps_with_the_arrows_and_an_open_one_chooses() {
    let mut s = screen();
    input(&mut s, SettingsInput::Down);
    input(&mut s, SettingsInput::Down);
    assert_eq!(
        input(&mut s, SettingsInput::Right),
        Some(SettingsAction::Changed {
            row: 2,
            value: RowValue::Choice(2)
        })
    );
    assert_eq!(input(&mut s, SettingsInput::Activate), None);
    assert_eq!(s.snapshot().widgets[2], {
        let mut d = Dropdown::new(4, 2);
        d.input(
            DropdownInput::Activate,
            &DropdownLayout::new(Rect::default(), 4, 1.0),
        );
        RowWidget::Dropdown(d)
    });
    // Open: Up/Down move the highlight, not the focus; Enter chooses.
    assert_eq!(input(&mut s, SettingsInput::Up), None);
    assert_eq!(s.focus(), 2);
    assert_eq!(
        input(&mut s, SettingsInput::Activate),
        Some(SettingsAction::Changed {
            row: 2,
            value: RowValue::Choice(1)
        })
    );
    assert!(matches!(s.widget(2), Some(RowWidget::Dropdown(d)) if !d.is_open()));
}

#[test]
fn back_closes_an_open_dropdown_first_then_the_screen() {
    let mut s = screen();
    input(&mut s, SettingsInput::Down);
    input(&mut s, SettingsInput::Down);
    input(&mut s, SettingsInput::Activate);
    assert!(matches!(s.widget(2), Some(RowWidget::Dropdown(d)) if d.is_open()));
    assert_eq!(input(&mut s, SettingsInput::Back), None);
    assert!(matches!(s.widget(2), Some(RowWidget::Dropdown(d)) if !d.is_open()));
    assert_eq!(
        input(&mut s, SettingsInput::Back),
        Some(SettingsAction::Close)
    );
}

#[test]
fn switching_section_closes_an_open_dropdown() {
    let mut s = screen();
    input(&mut s, SettingsInput::Down);
    input(&mut s, SettingsInput::Down);
    input(&mut s, SettingsInput::Activate);
    input(&mut s, SettingsInput::NextSection);
    assert!(matches!(s.widget(2), Some(RowWidget::Dropdown(d)) if !d.is_open()));
}

fn centre(rect: Rect) -> (f32, f32) {
    let [x, y] = rect.centre();
    (x, y)
}

#[test]
fn pointer_press_on_a_tab_switches_the_section() {
    let mut s = screen();
    let (x, y) = centre(layout().tabs[1]);
    assert_eq!(input(&mut s, SettingsInput::PointerPress { x, y }), None);
    assert_eq!((s.section(), s.focus()), (1, 3));
}

#[test]
fn pointer_press_on_a_toggle_row_flips_it_and_focuses_it() {
    let mut s = screen();
    let (x, y) = centre(layout().row(s.slot(1)));
    assert_eq!(
        input(&mut s, SettingsInput::PointerPress { x, y }),
        Some(SettingsAction::Changed {
            row: 1,
            value: RowValue::Toggle(true)
        })
    );
    assert_eq!(s.focus(), 1);
}

#[test]
fn dragging_a_slider_follows_the_pointer_until_release() {
    let mut s = screen();
    let l = layout();
    let widget = SliderLayout::new(l.widget(s.slot(0)), &theme(), l.scale);
    let y = widget.hit.y + 2.0;
    let at = |fraction: f32| widget.track.x + widget.track.width * fraction;
    assert_eq!(
        input(&mut s, SettingsInput::PointerPress { x: at(0.25), y }),
        Some(SettingsAction::Changed {
            row: 0,
            value: RowValue::Slider(25.0)
        })
    );
    // The pointer may leave the row while dragging.
    assert_eq!(
        input(
            &mut s,
            SettingsInput::PointerMove {
                x: at(0.75),
                y: y + 300.0
            }
        ),
        Some(SettingsAction::Changed {
            row: 0,
            value: RowValue::Slider(75.0)
        })
    );
    input(&mut s, SettingsInput::PointerRelease);
    assert_eq!(
        input(&mut s, SettingsInput::PointerMove { x: at(0.1), y }),
        None
    );
}

#[test]
fn pointer_chooses_from_an_open_list_and_a_press_elsewhere_closes_it() {
    let mut s = screen();
    let l = layout();
    let slot = s.slot(2);
    let widget = l.widget(slot);
    let (x, y) = centre(widget);
    assert_eq!(input(&mut s, SettingsInput::PointerPress { x, y }), None);
    assert!(matches!(s.widget(2), Some(RowWidget::Dropdown(d)) if d.is_open()));
    let option = l.dropdown_at(slot, 4).option(3);
    let (ox, oy) = centre(option);
    assert_eq!(
        input(&mut s, SettingsInput::PointerPress { x: ox, y: oy }),
        Some(SettingsAction::Changed {
            row: 2,
            value: RowValue::Choice(3)
        })
    );
    input(&mut s, SettingsInput::PointerPress { x, y });
    assert_eq!(
        input(&mut s, SettingsInput::PointerPress { x: 1.0, y: 1.0 }),
        None
    );
    assert!(matches!(s.widget(2), Some(RowWidget::Dropdown(d)) if !d.is_open()));
}

#[test]
fn hover_focuses_the_row_under_the_pointer() {
    let mut s = screen();
    let (x, y) = centre(layout().row(s.slot(2)));
    input(&mut s, SettingsInput::PointerMove { x, y });
    assert_eq!(s.focus(), 2);
}

#[test]
fn an_empty_screen_only_closes() {
    let mut s = SettingsScreen::new(&[], 1);
    assert_eq!(input(&mut s, SettingsInput::Down), None);
    assert_eq!(input(&mut s, SettingsInput::Activate), None);
    assert_eq!(
        input(&mut s, SettingsInput::Back),
        Some(SettingsAction::Close)
    );
}

#[test]
fn rows_past_the_capacity_are_ignored() {
    let rows = vec![toggle(0, false); MAX_ROWS + 5];
    let s = SettingsScreen::new(&rows, MAX_SECTIONS + 3);
    assert_eq!(s.snapshot().len, MAX_ROWS);
    assert_eq!(s.sections(), MAX_SECTIONS);
}

#[test]
fn the_layout_keeps_rows_and_tabs_inside_the_window() {
    for (w, h) in [(1280.0, 720.0), (800.0, 600.0), (1920.0, 1080.0)] {
        let l = SettingsLayout::new(w, h, &theme());
        for slot in 0..8 {
            let row = l.row(slot);
            assert!(row.x >= 0.0 && row.x + row.width <= w, "{w}x{h}");
            assert!(row.y + row.height <= h, "{w}x{h} slot {slot}");
            let (label, widget) = (l.label(slot), l.widget(slot));
            // The name is above its control, both inside the row.
            assert!(label.y + label.height <= widget.y);
            assert!(label.x >= row.x && label.x + label.width <= row.x + row.width + 0.01);
            assert!(widget.x + widget.width <= row.x + row.width + 0.01);
        }
        for tab in &l.tabs {
            assert!(tab.x + tab.width <= l.row(0).x);
        }
        let moved = l.shifted(10.0);
        assert_eq!(moved.row(1).x, l.row(1).x + 10.0);
    }
}

fn key_row(section: usize, value: KeyValue) -> RowSpec {
    RowSpec {
        section,
        kind: RowKind::Key { value },
        restart_required: false,
        group: 0,
    }
}

fn button(section: usize) -> RowSpec {
    RowSpec {
        section,
        kind: RowKind::Button,
        restart_required: false,
        group: 0,
    }
}

const Z: KeyValue = KeyValue::Key(29);
const X: KeyValue = KeyValue::Key(27);

/// Section 0: toggle, two key rows, button.
fn keys_screen() -> SettingsScreen {
    SettingsScreen::new(
        &[
            toggle(0, false),
            key_row(0, Z),
            key_row(0, KeyValue::Empty),
            button(0),
        ],
        1,
    )
}

fn listening(s: &mut SettingsScreen, row: usize) {
    while s.focus() < row {
        input(s, SettingsInput::Down);
    }
    assert_eq!(input(s, SettingsInput::Activate), None);
    assert!(s.is_listening());
}

#[test]
fn activating_a_key_row_starts_listening() {
    let mut s = keys_screen();
    input(&mut s, SettingsInput::Down);
    assert!(!s.is_listening());
    assert_eq!(input(&mut s, SettingsInput::Activate), None);
    assert!(s.is_listening());
    assert!(s.snapshot().widgets[1] != s.snapshot().widgets[2]);
}

#[test]
fn a_press_on_a_key_row_starts_listening() {
    let mut s = keys_screen();
    let l = layout();
    let r = l.widget(s.slot(2));
    let (x, y) = (r.x + 4.0, r.y + 4.0);
    assert_eq!(s.input(SettingsInput::PointerPress { x, y }, &l), None);
    assert!(s.is_listening());
    assert_eq!(s.focus(), 2);
    // The next press arrives as a capture, whatever button it is.
    assert_eq!(
        input(
            &mut s,
            SettingsInput::Captured(KeyValue::Mouse(MouseKey::Left))
        ),
        Some(SettingsAction::KeyCaptured {
            row: 2,
            key: KeyValue::Mouse(MouseKey::Left)
        })
    );
    assert!(!s.is_listening());
}

#[test]
fn a_captured_key_is_reported_and_listening_ends() {
    let mut s = keys_screen();
    listening(&mut s, 2);
    assert_eq!(
        input(&mut s, SettingsInput::Captured(X)),
        Some(SettingsAction::KeyCaptured { row: 2, key: X })
    );
    assert!(!s.is_listening());
    // The application decides the value.
    assert_eq!(
        s.widget(2),
        Some(&RowWidget::Key(KeyRow {
            bind: KeyBind::new(),
            value: KeyValue::Empty,
            compact: false,
            alt: false,
        }))
    );
    s.set_key(2, X);
    assert!(matches!(s.widget(2), Some(RowWidget::Key(k)) if k.value() == X));
}

#[test]
fn escape_stops_listening_without_closing() {
    let mut s = keys_screen();
    listening(&mut s, 1);
    assert_eq!(input(&mut s, SettingsInput::Back), None);
    assert!(!s.is_listening());
    assert_eq!(
        input(&mut s, SettingsInput::Back),
        Some(SettingsAction::Close)
    );
}

#[test]
fn delete_clears_the_listening_slot() {
    let mut s = keys_screen();
    listening(&mut s, 1);
    assert_eq!(
        input(&mut s, SettingsInput::Clear),
        Some(SettingsAction::KeyCleared { row: 1 })
    );
    assert!(!s.is_listening());
    // Not listening: nothing to clear.
    assert_eq!(input(&mut s, SettingsInput::Clear), None);
}

#[test]
fn an_empty_capture_and_other_input_while_listening_do_nothing() {
    let mut s = keys_screen();
    listening(&mut s, 1);
    for i in [
        SettingsInput::Captured(KeyValue::Empty),
        SettingsInput::Down,
        SettingsInput::NextSection,
        SettingsInput::Activate,
    ] {
        assert_eq!(input(&mut s, i), None);
        assert!(s.is_listening());
        assert_eq!(s.focus(), 1);
    }
}

#[test]
fn a_button_row_asks_for_its_action() {
    let mut s = keys_screen();
    while s.focus() < 3 {
        input(&mut s, SettingsInput::Down);
    }
    assert_eq!(
        input(&mut s, SettingsInput::Activate),
        Some(SettingsAction::Pressed { row: 3 })
    );
    let l = layout();
    let r = l.row(s.slot(3));
    assert_eq!(
        s.input(
            SettingsInput::PointerPress {
                x: r.x + 5.0,
                y: r.y + 5.0
            },
            &l
        ),
        Some(SettingsAction::Pressed { row: 3 })
    );
}

#[test]
fn navigation_passes_over_the_new_rows() {
    let mut s = keys_screen();
    for expected in [1, 2, 3, 3] {
        input(&mut s, SettingsInput::Down);
        assert_eq!(s.focus(), expected);
    }
    // Left and right do nothing on a key row or a button.
    assert_eq!(input(&mut s, SettingsInput::Left), None);
    input(&mut s, SettingsInput::Up);
    assert_eq!(input(&mut s, SettingsInput::Right), None);
}

fn asked() -> SettingsScreen {
    let mut s = keys_screen();
    listening(&mut s, 2);
    input(&mut s, SettingsInput::Captured(Z));
    s.ask_conflict(2, Z, Some(1));
    s
}

#[test]
fn the_conflict_is_in_the_snapshot_with_keep_chosen() {
    let s = asked();
    let c = s.snapshot().conflict.unwrap();
    assert_eq!((c.row, c.key, c.other, c.apply), (2, Z, Some(1), false));
}

#[test]
fn activating_the_conflict_keeps_by_default() {
    let mut s = asked();
    assert_eq!(
        input(&mut s, SettingsInput::Activate),
        Some(SettingsAction::ConflictResolved {
            row: 2,
            key: Z,
            apply: false
        })
    );
    assert!(s.conflict().is_none());
}

#[test]
fn right_chooses_apply_and_left_goes_back() {
    let mut s = asked();
    assert_eq!(input(&mut s, SettingsInput::Right), None);
    assert!(s.conflict().unwrap().apply);
    assert_eq!(input(&mut s, SettingsInput::Left), None);
    assert!(!s.conflict().unwrap().apply);
    input(&mut s, SettingsInput::Right);
    assert_eq!(
        input(&mut s, SettingsInput::Activate),
        Some(SettingsAction::ConflictResolved {
            row: 2,
            key: Z,
            apply: true
        })
    );
}

#[test]
fn vertical_arrows_choose_the_stacked_conflict_answers() {
    let mut s = asked();
    assert_eq!(input(&mut s, SettingsInput::Down), None);
    assert!(s.conflict().unwrap().apply);
    assert_eq!(input(&mut s, SettingsInput::Up), None);
    assert!(!s.conflict().unwrap().apply);
}

#[test]
fn conflict_dialog_fits_the_panel_at_all_scales() {
    for (width, height) in [(640.0, 480.0), (460.0, 720.0), (320.0, 540.0)] {
        for scale in [0.75, 1.0, 1.5] {
            let l = SettingsLayout::new(width, height, &Theme::new(Default::default(), scale));
            let frame = l.dialog();
            assert!(frame.x >= 0.0 && frame.y >= 0.0);
            assert!(frame.x + frame.width <= width && frame.y + frame.height <= height);
            for i in 0..6 {
                let row = l.dialog_row(i);
                assert!(row.x >= frame.x && row.y >= frame.y);
                assert!(row.x + row.width <= frame.x + frame.width + 0.01);
                assert!(row.y + row.height <= frame.y + frame.height + 0.01);
            }
        }
    }
}

#[test]
fn escape_keeps_the_old_binding_and_does_not_close() {
    let mut s = asked();
    input(&mut s, SettingsInput::Right);
    assert_eq!(
        input(&mut s, SettingsInput::Back),
        Some(SettingsAction::ConflictResolved {
            row: 2,
            key: Z,
            apply: false
        })
    );
    assert_eq!(
        input(&mut s, SettingsInput::Back),
        Some(SettingsAction::Close)
    );
}

#[test]
fn the_conflict_buttons_answer_to_the_pointer() {
    let l = layout();
    let [keep, apply] = l.conflict_buttons();
    assert_eq!((keep.x, keep.width), (apply.x, apply.width));
    assert!(keep.y + keep.height < apply.y);
    assert!(apply.y + apply.height <= l.dialog().y + l.dialog().height);
    let mut s = asked();
    s.input(
        SettingsInput::PointerMove {
            x: apply.x + 2.0,
            y: apply.y + 2.0,
        },
        &l,
    );
    assert!(s.conflict().unwrap().apply);
    // A press elsewhere does nothing, the screen stays modal.
    assert_eq!(
        s.input(SettingsInput::PointerPress { x: 0.0, y: 0.0 }, &l),
        None
    );
    assert!(s.conflict().is_some());
    assert_eq!(
        s.input(
            SettingsInput::PointerPress {
                x: keep.x + 2.0,
                y: keep.y + 2.0
            },
            &l
        ),
        Some(SettingsAction::ConflictResolved {
            row: 2,
            key: Z,
            apply: false
        })
    );
    let mut s = asked();
    assert_eq!(
        s.input(
            SettingsInput::PointerPress {
                x: apply.x + 2.0,
                y: apply.y + 2.0
            },
            &l
        ),
        Some(SettingsAction::ConflictResolved {
            row: 2,
            key: Z,
            apply: true
        })
    );
}

#[test]
fn the_conflict_blocks_navigation() {
    let mut s = asked();
    for i in [
        SettingsInput::Down,
        SettingsInput::NextSection,
        SettingsInput::Captured(X),
        SettingsInput::Clear,
    ] {
        assert_eq!(input(&mut s, i), None);
    }
    assert_eq!(s.focus(), 2);
    assert!(s.conflict().is_some());
}

#[test]
fn the_wheel_scrolls_an_open_long_dropdown_and_is_ignored_otherwise() {
    let mut s = SettingsScreen::new(&[slider(0, 1.0), dropdown(0, 30, 0)], 1);
    assert_eq!(input(&mut s, SettingsInput::Scroll { lines: 2.0 }), None);
    input(&mut s, SettingsInput::Down);
    input(&mut s, SettingsInput::Activate);
    let l = layout();
    let list = l.dropdown_at_g(s.slot(1), 30, s.grow(1)).list();
    input(
        &mut s,
        SettingsInput::PointerMove {
            x: list.x + 5.0,
            y: list.y + 5.0,
        },
    );
    input(&mut s, SettingsInput::Scroll { lines: 4.0 });
    let RowWidget::Dropdown(d) = s.snapshot().widgets[1] else {
        panic!("a dropdown");
    };
    assert_eq!(d.scroll(), 4);
    // Keys keep the highlight in view.
    for _ in 0..20 {
        input(&mut s, SettingsInput::Down);
    }
    let RowWidget::Dropdown(d) = s.snapshot().widgets[1] else {
        panic!("a dropdown");
    };
    assert_eq!(d.highlight(), 20);
    assert!(d.scroll() <= 20 && 20 < d.scroll() + crate::widgets::MAX_VISIBLE_OPTIONS);
}

#[test]
fn a_toggle_changed_from_outside_shows_without_an_action() {
    let mut s = screen();
    let row = (0..s.len)
        .find(|&r| matches!(s.widget(r), Some(RowWidget::Toggle(_))))
        .unwrap();
    let before = matches!(s.widget(row), Some(RowWidget::Toggle(t)) if t.value());
    s.set_toggle(row, !before);
    assert!(matches!(s.widget(row), Some(RowWidget::Toggle(t)) if t.value() == !before));
    // Other rows are left alone.
    let other = (0..s.len)
        .find(|&r| !matches!(s.widget(r), Some(RowWidget::Toggle(_))))
        .unwrap();
    let widget = *s.widget(other).unwrap();
    s.set_toggle(other, true);
    assert_eq!(*s.widget(other).unwrap(), widget);
}

#[test]
fn the_value_text_is_stored_and_snapshotted() {
    let mut s = SettingsScreen::new(&[button(0)], 1);
    assert_eq!(s.value_text(), "");
    let text: Arc<str> = Arc::from("/songs");
    s.set_value_text(Arc::clone(&text));
    assert_eq!(s.value_text(), "/songs");
    assert!(Arc::ptr_eq(&s.snapshot().value_text, &text));
}

#[test]
fn set_dropdown_changes_only_a_dropdown_row() {
    let mut s = screen();
    s.set_dropdown(2, 7, 5);
    let Some(RowWidget::Dropdown(d)) = s.widget(2) else {
        panic!("dropdown");
    };
    assert_eq!((d.count(), d.selected()), (7, 5));
    // A selection past the end is clamped; other rows are left alone.
    s.set_dropdown(2, 2, 9);
    let Some(RowWidget::Dropdown(d)) = s.widget(2) else {
        panic!("dropdown");
    };
    assert_eq!((d.count(), d.selected()), (2, 1));
    s.set_dropdown(1, 3, 0);
    assert!(matches!(s.widget(1), Some(RowWidget::Toggle(_))));
}

#[test]
fn swap_dropdown_swaps_only_a_dropdown_row_view() {
    use crate::widgets::DropdownView;
    use slam_text::FontRegistry;
    let registry = Arc::new(FontRegistry::with_builtin());
    let rows = [toggle(0, false), dropdown(0, 2, 0)];
    let labels = SettingsLabels {
        sections: vec!["A".to_owned()],
        rows: vec![
            RowLabels::default(),
            RowLabels {
                options: vec!["a".to_owned(), "b".to_owned()],
                ..RowLabels::default()
            },
        ],
        ..SettingsLabels::default()
    };
    let mut view = SettingsView::new(Arc::clone(&registry), theme(), &rows, &labels);
    let mut new = DropdownView::new(Arc::clone(&registry), theme(), &["x", "y", "z"]);
    assert!(view.swap_dropdown(1, &mut new));
    // `new` now holds the view built from the labels: two options.
    assert!(format!("{new:?}").contains("options: 2"));
    assert!(!view.swap_dropdown(0, &mut new));
    assert!(format!("{new:?}").contains("options: 2"));
}

#[test]
fn a_disabled_slider_or_toggle_ignores_input() {
    let mut s = screen();
    // Row 0 is the slider, row 1 the toggle.
    s.set_disabled(0, true);
    assert!(s.is_disabled(0));
    assert_eq!(input(&mut s, SettingsInput::Right), None);
    let l = layout();
    let slot = s.slot(0);
    let (x, y) = (
        l.widget(slot).x + 5.0,
        l.widget(slot).y + l.widget(slot).height / 2.0,
    );
    assert_eq!(input(&mut s, SettingsInput::PointerPress { x, y }), None);
    assert_eq!(input(&mut s, SettingsInput::PointerRelease), None);
    assert!(
        matches!(s.widget(0), Some(RowWidget::Slider(w)) if w.value() == 50.0 && !w.is_dragging())
    );
    // The focus still moves over it, and it works again once enabled.
    input(&mut s, SettingsInput::Down);
    s.set_disabled(1, true);
    assert_eq!(input(&mut s, SettingsInput::Activate), None);
    s.set_disabled(1, false);
    assert!(matches!(
        input(&mut s, SettingsInput::Activate),
        Some(SettingsAction::Changed {
            row: 1,
            value: RowValue::Toggle(true)
        })
    ));
    s.set_disabled(0, false);
    input(&mut s, SettingsInput::Up);
    assert!(matches!(
        input(&mut s, SettingsInput::Right),
        Some(SettingsAction::Changed { row: 0, .. })
    ));
}

#[test]
fn disabled_and_hint_flags_reach_the_snapshot_and_ignore_unknown_rows() {
    let mut s = screen();
    s.set_disabled(2, true);
    s.set_hint(2, true);
    s.set_disabled(99, true);
    s.set_hint(99, true);
    let snapshot = s.snapshot();
    assert!(snapshot.disabled[2] && snapshot.hinted[2]);
    assert!(!snapshot.disabled[0] && !snapshot.hinted[0]);
    assert!(!s.is_disabled(99) && !s.is_hinted(99));
    assert!(s.is_hinted(2));
    s.set_hint(2, false);
    assert!(!s.snapshot().hinted[2]);
}

#[test]
fn a_hidden_row_is_not_hit_and_the_rows_below_move_up() {
    let mut s = screen();
    let l = layout();
    let old_toggle = centre(l.row_cells(s.slot(1), TOGGLE_CELLS));
    s.set_hidden(0, true);
    assert!(s.is_hidden(0) && !s.is_hidden(1));
    assert_eq!(s.slot(1), SH + GH);
    assert_eq!(s.slot(2), SH + GH + TC);
    // The toggle now sits where the slider was; the old place holds the dropdown row.
    let first = centre(l.row_cells(SH + GH, TOGGLE_CELLS));
    assert!(matches!(
        input(
            &mut s,
            SettingsInput::PointerPress {
                x: first.0,
                y: first.1
            }
        ),
        Some(SettingsAction::Changed {
            row: 1,
            value: RowValue::Toggle(true)
        })
    ));
    assert_eq!(s.focus(), 1);
    input(
        &mut s,
        SettingsInput::PointerPress {
            x: old_toggle.0,
            y: old_toggle.1,
        },
    );
    assert_eq!(s.focus(), 2);
    // The line below the section's last row is the next header, which takes no press.
    let past = centre(l.section_header(s.header(1).unwrap()));
    input(
        &mut s,
        SettingsInput::PointerPress {
            x: past.0,
            y: past.1,
        },
    );
    assert_eq!(s.focus(), 2);
    let snapshot = s.snapshot();
    assert!(snapshot.hidden[0] && !snapshot.hidden[1]);
    assert_eq!(usize::from(snapshot.slots[1]), SH + GH);
}

#[test]
fn navigation_skips_hidden_rows() {
    let mut s = screen();
    s.set_hidden(1, true);
    input(&mut s, SettingsInput::Down);
    assert_eq!(s.focus(), 2);
    input(&mut s, SettingsInput::Up);
    assert_eq!(s.focus(), 0);
    // Out of range rows are ignored.
    s.set_hidden(99, true);
    assert!(!s.is_hidden(99));
}

#[test]
fn the_focus_leaves_a_row_that_becomes_hidden() {
    let mut s = screen();
    input(&mut s, SettingsInput::Down);
    s.set_hidden(1, true);
    assert_eq!(s.focus(), 2);
    // Nothing below in the section: the next row of the list is the second section's.
    s.set_hidden(2, true);
    assert_eq!(s.focus(), 3);
    s.set_hidden(3, true);
    assert_eq!(s.focus(), 0);
}

#[test]
fn hiding_an_open_dropdown_closes_it_without_an_action() {
    let mut s = screen();
    input(&mut s, SettingsInput::Down);
    input(&mut s, SettingsInput::Down);
    input(&mut s, SettingsInput::Activate);
    assert!(matches!(s.widget(2), Some(RowWidget::Dropdown(d)) if d.is_open()));
    input(&mut s, SettingsInput::Down);
    s.set_hidden(2, true);
    assert!(
        matches!(s.widget(2), Some(RowWidget::Dropdown(d)) if !d.is_open() && d.selected() == 1)
    );
    assert_eq!(s.focus(), 3);
    // Back now closes the screen, not a dropdown.
    assert_eq!(
        input(&mut s, SettingsInput::Back),
        Some(SettingsAction::Close)
    );
}

#[test]
fn hiding_a_listening_key_row_stops_listening() {
    let mut s = keys_screen();
    listening(&mut s, 1);
    assert!(s.is_listening());
    s.set_hidden(1, true);
    assert!(!s.is_listening());
}

#[test]
fn showing_a_row_again_restores_its_state() {
    let mut s = screen();
    input(&mut s, SettingsInput::Right);
    s.set_disabled(0, true);
    s.set_hint(0, true);
    s.set_hidden(0, true);
    assert_eq!(input(&mut s, SettingsInput::Right), None);
    s.set_hidden(0, false);
    assert!(s.is_disabled(0) && s.is_hinted(0) && !s.is_hidden(0));
    assert_eq!(s.slot(0), SH + GH);
    // The row is taller with its hint.
    assert_eq!(s.slot(1), SH + GH + usize::from(SLIDER_HINT_CELLS));
    assert!(matches!(s.widget(0), Some(RowWidget::Slider(w)) if w.value() > 50.0));
}

#[test]
fn hidden_rows_shrink_the_section() {
    let mut s = screen();
    s.set_hidden(0, true);
    s.set_hidden(1, true);
    // One visible row in section 0 is left, under its header; section 1 follows it.
    assert_eq!(s.slot(2), SH + GH);
    assert_eq!(s.header(1), Some(SH + GH + FC + GT));
    assert_eq!(s.slot(3), SH + GH + FC + GT + SH + GH);
    let visible = s.snapshot().hidden[..3].iter().filter(|h| !**h).count();
    assert_eq!(visible, 1);
}

fn note(section: usize) -> RowSpec {
    RowSpec {
        section,
        kind: RowKind::Note,
        restart_required: false,
        group: 0,
    }
}

/// Section 0: toggle, note, toggle. Section 1: note only. Section 2: toggle.
fn notes_screen() -> SettingsScreen {
    SettingsScreen::new(
        &[
            toggle(0, false),
            note(0),
            toggle(0, false),
            note(1),
            toggle(2, false),
        ],
        3,
    )
}

#[test]
fn a_note_row_is_skipped_by_navigation_and_never_focused() {
    let mut s = notes_screen();
    input(&mut s, SettingsInput::Down);
    assert_eq!(s.focus(), 2);
    input(&mut s, SettingsInput::Up);
    assert_eq!(s.focus(), 0);
    // A section of notes only leaves the focus where it was; nothing is emitted.
    input(&mut s, SettingsInput::NextSection);
    assert_eq!(s.section(), 1);
    assert_eq!(s.focus(), 0);
}

#[test]
fn a_note_row_is_not_hit_and_gives_no_action() {
    let mut s = notes_screen();
    let l = layout();
    let (x, y) = centre(l.row_cells(s.slot(1), NOTE_CELLS));
    assert_eq!(input(&mut s, SettingsInput::PointerPress { x, y }), None);
    assert_eq!(s.focus(), 0);
    input(&mut s, SettingsInput::PointerMove { x, y });
    assert_eq!(s.focus(), 0);
    assert!(matches!(s.widget(1), Some(RowWidget::Note)));
    let mut s = notes_screen();
    s.focus = 1;
    for i in [
        SettingsInput::Activate,
        SettingsInput::Left,
        SettingsInput::Right,
    ] {
        assert_eq!(input(&mut s, i), None);
    }
}

#[test]
fn hiding_the_focused_row_never_moves_the_focus_to_a_note() {
    let mut s = notes_screen();
    input(&mut s, SettingsInput::Down);
    assert_eq!(s.focus(), 2);
    // Nothing below in the section: the focus goes on to the next row of the list, passing
    // the note of section 1.
    s.set_hidden(2, true);
    assert_eq!(s.focus(), 4);
}

#[test]
fn a_note_row_can_be_hidden_and_shown() {
    let mut s = notes_screen();
    s.set_hidden(1, true);
    assert!(s.is_hidden(1));
    assert_eq!(s.slot(2), SH + GH + TC);
    s.set_hidden(1, false);
    assert!(!s.is_hidden(1));
    assert_eq!(s.slot(2), SH + GH + TC + NC);
}

#[test]
fn hiding_a_slider_while_dragging_ends_the_drag() {
    let mut s = screen();
    let l = layout();
    let widget = SliderLayout::new(l.widget(s.slot(0)), &theme(), l.scale);
    let y = widget.hit.y + 2.0;
    let at = |fraction: f32| widget.track.x + widget.track.width * fraction;
    input(&mut s, SettingsInput::PointerPress { x: at(0.25), y });
    let Some(RowWidget::Slider(sl)) = s.widget(0) else {
        panic!()
    };
    assert!(sl.is_dragging());
    s.set_hidden(0, true);
    let Some(RowWidget::Slider(sl)) = s.widget(0) else {
        panic!()
    };
    assert!(!sl.is_dragging());
    assert_eq!(
        input(&mut s, SettingsInput::PointerMove { x: at(0.75), y }),
        None
    );
    assert_eq!(input(&mut s, SettingsInput::PointerRelease), None);
    s.set_hidden(0, false);
    let Some(RowWidget::Slider(sl)) = s.widget(0) else {
        panic!()
    };
    assert_eq!(sl.value(), 25.0);
}

#[test]
fn a_section_without_rows_has_no_header_and_is_skipped() {
    let mut s = screen();
    // Hide the only row of section 1.
    s.set_hidden(3, true);
    assert_eq!((s.header(0), s.header(1)), (Some(0), None));
    assert_eq!(s.lines(), SH + GH + SC + TC + FC + GT);
    input(&mut s, SettingsInput::NextSection);
    assert_eq!(s.section(), 0);
    assert_eq!(s.focus(), 0);
    // Clicking its tab does nothing either.
    let (x, y) = centre(layout().tabs[1]);
    assert_eq!(input(&mut s, SettingsInput::PointerPress { x, y }), None);
    assert_eq!(s.section(), 0);
    // Back still closes.
    assert_eq!(
        input(&mut s, SettingsInput::Back),
        Some(SettingsAction::Close)
    );
}

#[test]
fn an_open_list_always_opens_below_its_row_and_covers_the_rows_there() {
    let l = layout();
    let count = 6;
    let cells = FIELD_CELLS;
    let step = usize::from(cells);
    // Whatever the room, the list opens below its row: the panel scrolls to show it.
    for slot in (0..200).step_by(step) {
        assert!(
            l.dropdown_at(slot, count).list().y > l.row(slot).y,
            "slot {slot}"
        );
    }
    let low = 180;
    assert!(l.covered_by_list(0, count, step, cells));
    assert!(!l.covered_by_list(0, count, 0, cells), "not its own row");
    assert!(l.covered_by_list(low, count, low + step, cells));
    assert!(!l.covered_by_list(low, count, low - step, cells));
    assert!(!l.covered_by_list(low, count, low, cells));
    // Rows past the list stay drawn.
    assert!(!l.covered_by_list(0, count, 100, cells));
}

pub(super) fn texts(list: &[&str]) -> Arc<[Box<str>]> {
    list.iter().map(|t| Box::<str>::from(*t)).collect()
}

pub(super) fn type_str(s: &mut SettingsScreen, text: &str) {
    for c in text.chars() {
        input(s, SettingsInput::Type(c));
    }
}

/// Section 0: master volume, music volume, hit lighting. Section 1: effect volume, skin.
pub(super) fn searchable() -> SettingsScreen {
    let mut s = SettingsScreen::new(
        &[
            slider(0, 50.0),
            slider(0, 60.0),
            toggle(0, false),
            slider(1, 70.0),
            slider(1, 80.0),
        ],
        2,
    );
    s.set_search_texts(texts(&[
        "master volume audio",
        "music volume audio",
        "hit lighting gameplay",
        "effect volume sound",
        "skin sound",
    ]));
    s
}

#[test]
fn search_lists_matches_of_all_sections_with_global_slots() {
    let mut s = searchable();
    assert!(!s.searching());
    type_str(&mut s, "volume");
    assert!(s.searching());
    assert_eq!(s.search().as_str(), "volume");
    let snap = s.snapshot();
    assert_eq!(snap.hidden[..5], [false, false, true, false, true]);
    // The results take no section headers: each group is under its path instead.
    let second = GH + 2 * SC + GT;
    assert_eq!(
        (s.slot(0), s.slot(1), s.slot(3)),
        (GH, GH + SC, second + GH)
    );
    assert_eq!(snap.headers[..2], [Some(0), Some(second as u16)]);
    assert!(snap.search.as_str() == "volume");
    // The focus is on the first result and moves over the results of both sections.
    assert_eq!(s.focus(), 0);
    input(&mut s, SettingsInput::Down);
    input(&mut s, SettingsInput::Down);
    assert_eq!(s.focus(), 3);
    input(&mut s, SettingsInput::Down);
    assert_eq!(s.focus(), 3);
    // A second word narrows it: every word must match.
    type_str(&mut s, " music");
    let snap = s.snapshot();
    assert_eq!(snap.hidden[..5], [true, false, true, true, true]);
    assert_eq!(s.focus(), 1);
    // Erasing widens it again.
    for _ in 0..6 {
        input(&mut s, SettingsInput::Erase);
    }
    assert_eq!(s.search().as_str(), "volume");
    assert_eq!(s.snapshot().hidden[..5], [false, false, true, false, true]);
}

#[test]
fn search_is_by_substring_and_a_leading_space_is_ignored() {
    let mut s = searchable();
    input(&mut s, SettingsInput::Type(' '));
    assert!(!s.searching());
    type_str(&mut s, "ght");
    assert_eq!(s.snapshot().hidden[..5], [true, true, false, true, true]);
    type_str(&mut s, "zzz");
    assert_eq!(s.snapshot().hidden[..5], [true; 5]);
}

#[test]
fn back_clears_the_search_before_it_closes() {
    let mut s = searchable();
    type_str(&mut s, "sk");
    assert_eq!(input(&mut s, SettingsInput::Back), None);
    assert!(!s.searching());
    assert!(s.snapshot().hidden[..5].iter().all(|h| !h));
    assert_eq!(
        input(&mut s, SettingsInput::Back),
        Some(SettingsAction::Close)
    );
}

#[test]
fn switching_section_clears_the_search() {
    let mut s = searchable();
    type_str(&mut s, "volume");
    input(&mut s, SettingsInput::NextSection);
    assert!(!s.searching());
    assert_eq!(s.search().as_str(), "");
    assert_eq!(s.section(), 1);
}

/// 30 sliders in one section, in a window that fits only some of them.
fn long_screen() -> (SettingsScreen, SettingsLayout) {
    let rows: Vec<RowSpec> = (0..30).map(|i| slider(0, f64::from(i))).collect();
    let layout = SettingsLayout::new(1280.0, 500.0, &theme());
    assert!(
        layout.visible_rows() >= 3.0 * SC as f32 && layout.visible_rows() < 20.0 * SC as f32,
        "{}",
        layout.visible_rows()
    );
    (SettingsScreen::new(&rows, 1), layout)
}

#[test]
fn moving_the_focus_past_the_bottom_scrolls_to_keep_it_visible() {
    let (mut s, l) = long_screen();
    assert_eq!(s.scroll(), 0.0);
    // The header and the group's head come first: the rows under them fit until the
    // first one whose end is below the content.
    let fits = (0..30)
        .take_while(|row| (s.slot(*row) + SC) as f32 <= l.visible_rows())
        .count();
    for _ in 0..fits - 1 {
        s.input(SettingsInput::Down, &l);
    }
    assert_eq!(s.scroll(), 0.0);
    s.input(SettingsInput::Down, &l);
    assert_eq!(s.focus(), fits);
    // The least scroll that shows the row whole.
    assert_eq!(s.scroll(), (s.slot(fits) + SC) as f32 - l.visible_rows());
    settle(&mut s, &l);
    assert!(
        l.scrolled(s.shown_scroll())
            .shows_cells(s.slot(s.focus()), SLIDER_CELLS)
    );
    for _ in 0..30 {
        s.input(SettingsInput::Down, &l);
    }
    assert_eq!(s.focus(), 29);
    settle(&mut s, &l);
    assert!(
        l.scrolled(s.shown_scroll())
            .shows_cells(s.slot(29), SLIDER_CELLS)
    );
    // And back up, to the header.
    for _ in 0..30 {
        s.input(SettingsInput::Up, &l);
    }
    assert_eq!((s.focus(), s.scroll()), (0, 0.0));
}

#[test]
fn the_wheel_scrolls_the_rows_and_is_clamped() {
    let (mut s, l) = long_screen();
    s.input(SettingsInput::Scroll { lines: 3.0 }, &l);
    assert_eq!(s.scroll(), 3.0 * WHEEL_CELLS);
    s.input(SettingsInput::Scroll { lines: -10.0 }, &l);
    assert_eq!(s.scroll(), 0.0);
    s.input(SettingsInput::Scroll { lines: 1000.0 }, &l);
    // 30 rows, the header, the group's head and tail.
    let max = block(30) as f32 - l.visible_rows();
    assert_eq!(s.scroll(), max);
    // The last row is shown whole at the end.
    assert!(l.scrolled(s.scroll()).shows_cells(s.slot(29), SLIDER_CELLS));
    // A short list does not scroll.
    let mut short = screen();
    short.input(SettingsInput::Scroll { lines: 5.0 }, &layout());
    assert_eq!(short.scroll(), 0.0);
}

#[test]
fn the_wheel_scrolls_an_open_dropdown_not_the_rows() {
    let rows: Vec<RowSpec> = std::iter::once(dropdown(0, 40, 0))
        .chain((0..19).map(|i| slider(0, f64::from(i))))
        .collect();
    let l = SettingsLayout::new(1280.0, 500.0, &theme());
    let mut s = SettingsScreen::new(&rows, 1);
    s.input(SettingsInput::Activate, &l);
    let list = l.dropdown_at_g(s.slot(0), 40, s.grow(0)).list();
    let [x, y] = [list.x + 5.0, list.y + 5.0];
    s.input(SettingsInput::PointerMove { x, y }, &l);
    s.input(SettingsInput::Scroll { lines: 4.0 }, &l);
    assert_eq!(s.scroll(), 0.0);
}

#[test]
fn pointing_respects_the_scroll() {
    let (mut s, l) = long_screen();
    // Scrolled by exactly five rows' worth of cells.
    s.input(wheel((SH + GH + 5 * SC) as f32), &l);
    s.tick(1_000_000_000, &l);
    let scrolled = l.scrolled(s.shown_scroll());
    // Row 1 is above the content now: not found, wherever it lies.
    assert_eq!(s.row_at(&scrolled, 0.0, 0.0), None);
    let (x, y) = centre(scrolled.row(s.slot(1)));
    assert_eq!(s.row_at(&scrolled, x, y), None);
    let (x, y) = centre(scrolled.row(s.slot(5)));
    assert_eq!(s.row_at(&scrolled, x, y), Some(5));
    let (x, y) = centre(scrolled.row(s.slot(6)));
    assert_eq!(s.row_at(&scrolled, x, y), Some(6));
    // A row past the content area is not pointed at either.
    let below = (6..30)
        .find(|row| {
            let (x, y) = centre(scrolled.row(s.slot(*row)));
            !scrolled.in_content(x, y)
        })
        .unwrap();
    let (x, y) = centre(scrolled.row(s.slot(below)));
    assert_eq!(s.row_at(&scrolled, x, y), None);
    // A press at the unscrolled first row's place focuses the row there now, not row 0.
    let (x, y) = centre(l.row(s.slot(0)));
    s.input(SettingsInput::PointerPress { x, y }, &l);
    assert_eq!(s.focus(), 6);
}

/// Three sections of 20 sliders each in a window that fits only some of them.
fn sectioned_screen() -> (SettingsScreen, SettingsLayout) {
    let rows: Vec<RowSpec> = (0..60_u32)
        .map(|i| slider((i / 20) as usize, f64::from(i)))
        .collect();
    let layout = SettingsLayout::new(1280.0, 500.0, &theme());
    let mut s = SettingsScreen::new(&rows, 3);
    s.tick(0, &layout);
    s.set_search_texts(texts(
        &(0..60)
            .map(|i| if i == 45 { "needle" } else { "hay" })
            .collect::<Vec<_>>(),
    ));
    (s, layout)
}

/// Lets the eased scroll settle.
fn settle(s: &mut SettingsScreen, l: &SettingsLayout) {
    for step in 1..=400_u64 {
        s.tick(step * 16_000_000, l);
    }
}

#[test]
fn all_sections_are_one_list_with_a_header_each() {
    let (s, _) = sectioned_screen();
    let b = block(20);
    assert_eq!(s.lines(), 3 * b);
    assert_eq!(
        (s.header(0), s.header(1), s.header(2)),
        (Some(0), Some(b), Some(2 * b))
    );
    assert_eq!(s.slot(0), SH + GH);
    assert_eq!(s.slot(20), b + SH + GH);
    assert_eq!(s.slot(59), 2 * b + SH + GH + 19 * SC);
    let snap = s.snapshot();
    assert_eq!(
        snap.headers[..3],
        [Some(0), Some(b as u16), Some(2 * b as u16)]
    );
}

#[test]
fn a_click_on_a_category_scrolls_to_its_header_and_the_sidebar_follows() {
    let (mut s, l) = sectioned_screen();
    let b = block(20) as f32;
    let (x, y) = centre(l.tabs[1]);
    assert_eq!(s.input(SettingsInput::PointerPress { x, y }, &l), None);
    // The target is the header; nothing has moved yet.
    assert_eq!(s.scroll(), b);
    assert_eq!(s.shown_scroll(), 0.0);
    assert_eq!(s.section(), 1);
    assert_eq!(s.focus(), 20);
    settle(&mut s, &l);
    assert_eq!(s.shown_scroll(), b);
    assert_eq!(s.section(), 1);
    // The last section cannot reach the top of a short window: it is the one highlighted.
    let (x, y) = centre(l.tabs[2]);
    s.input(SettingsInput::PointerPress { x, y }, &l);
    assert_eq!(s.section(), 2);
    assert!(s.scroll() <= 2.0 * b);
    settle(&mut s, &l);
    assert_eq!(s.section(), 2);
}

#[test]
fn the_sidebar_highlights_the_section_at_the_top_of_a_scrolled_list() {
    let (mut s, l) = sectioned_screen();
    let b = block(20) as f32;
    assert_eq!(s.section(), 0);
    s.input(wheel(b + 5.0), &l);
    settle(&mut s, &l);
    assert_eq!(s.section(), 1);
    s.input(wheel(b), &l);
    settle(&mut s, &l);
    assert_eq!(s.section(), 2);
    s.input(SettingsInput::Scroll { lines: -1000.0 }, &l);
    settle(&mut s, &l);
    assert_eq!(s.section(), 0);
    // Halfway through the eased scroll the highlight is where the list is.
    s.input(wheel(1.5 * b), &l);
    assert_eq!(s.section(), 0);
    settle(&mut s, &l);
    assert_eq!(s.section(), 1);
}

#[test]
fn a_picked_section_stays_highlighted_until_the_list_is_scrolled() {
    let (mut s, l) = sectioned_screen();
    let (x, y) = centre(l.tabs[2]);
    s.input(SettingsInput::PointerPress { x, y }, &l);
    settle(&mut s, &l);
    s.input(wheel(-(block(20) as f32) * 0.75), &l);
    settle(&mut s, &l);
    assert_eq!(s.section(), 1);
}

#[test]
fn the_scroll_eases_to_its_target_and_lands() {
    let (mut s, l) = sectioned_screen();
    s.input(wheel(100.0), &l);
    assert_eq!((s.scroll(), s.shown_scroll()), (100.0, 0.0));
    // One frame moves it part of the way, never past the target.
    s.tick(16_000_000, &l);
    assert!(s.shown_scroll() > 0.0 && s.shown_scroll() < 100.0);
    let mut last = s.shown_scroll();
    for step in 2..=400_u64 {
        s.tick(step * 16_000_000, &l);
        assert!(s.shown_scroll() >= last && s.shown_scroll() <= 100.0);
        last = s.shown_scroll();
    }
    assert_eq!(s.shown_scroll(), 100.0);
    // The snapshot draws the eased scroll.
    assert_eq!(s.snapshot().scroll, 100.0);
}

#[test]
fn the_keyboard_scrolls_the_list_and_shows_a_sections_header_with_its_first_row() {
    let (mut s, l) = sectioned_screen();
    let b = block(20) as f32;
    // Down to the last row of section 0, then the first of section 1.
    for _ in 0..20 {
        s.input(SettingsInput::Down, &l);
    }
    assert_eq!(s.focus(), 20);
    // Its header and group head are above the first row: they scroll in with it.
    let bottom = (s.slot(20) + SC) as f32;
    assert!(s.scroll() <= b && s.scroll() + l.visible_rows() >= bottom);
    // Page down goes to the header of the section after the one at the top of the list.
    s.input(SettingsInput::NextSection, &l);
    assert_eq!((s.scroll(), s.section()), (b, 1));
    s.input(SettingsInput::NextSection, &l);
    assert_eq!(s.scroll(), (2.0 * b).min(s.max_scroll()));
    assert_eq!(s.section(), 2);
}

#[test]
fn search_scrolls_to_the_first_match_hides_empty_headers_and_clearing_returns() {
    let (mut s, l) = sectioned_screen();
    let b = block(20);
    s.input(wheel(1.5 * b as f32), &l);
    settle(&mut s, &l);
    let at = s.scroll();
    type_str(&mut s, "needle");
    // One match, in section 2: only that section's header remains.
    let snap = s.snapshot();
    assert_eq!(snap.headers[..3], [None, None, Some(0)]);
    assert_eq!(s.lines(), block(1) - SH);
    assert_eq!(s.slot(45), GH);
    assert_eq!(s.focus(), 45);
    // The target is the top of the results; the list glides there.
    assert_eq!(s.scroll(), 0.0);
    assert!(s.shown_scroll() > 0.0);
    settle(&mut s, &l);
    assert_eq!(s.shown_scroll(), 0.0);
    assert_eq!(s.section(), 2);
    // Clearing goes back to where the list was.
    s.input(SettingsInput::Back, &l);
    assert!(!s.searching());
    assert_eq!(s.scroll(), at);
    assert_eq!(s.lines(), 3 * b);
    settle(&mut s, &l);
    assert_eq!(s.shown_scroll(), at);
    assert_eq!(s.section(), 1);
    // A match in a later section than the one at the top is reached from anywhere.
    s.input(SettingsInput::Scroll { lines: -1000.0 }, &l);
    type_str(&mut s, "hay");
    assert_eq!(s.scroll(), 0.0);
    // Searching, the headers take no room.
    let b = b - SH;
    assert_eq!(
        s.snapshot().headers[..3],
        [Some(0), Some(b as u16), Some(2 * b as u16)]
    );
}

#[test]
fn only_the_items_touching_the_content_are_laid_out() {
    let (mut s, l) = sectioned_screen();
    let cells = FIELD_CELLS;
    assert!(l.touches(0, cells));
    assert!(!l.touches(l.visible_rows().ceil() as usize + 1, cells));
    s.input(SettingsInput::Scroll { lines: 4.0 }, &l);
    settle(&mut s, &l);
    let top = s.shown_scroll();
    assert_eq!(top, 4.0 * WHEEL_CELLS);
    let scrolled = l.scrolled(top);
    let first = top as usize;
    assert!(scrolled.touches(first, cells));
    // An item that ends above the content is out; one that reaches into it is in.
    assert!(!scrolled.touches(first - usize::from(cells), cells));
    assert!(scrolled.touches(first - 1, cells));
    // An item partly out of the content shows in part; one far out, nothing.
    let half = scrolled.fraction(first - 4, cells);
    assert!(half > 0.0 && half < 1.0, "{half}");
    assert_eq!(scrolled.fraction(0, cells), 0.0);
    assert_eq!(scrolled.fraction(s.lines() - 1, cells), 0.0);
    assert!((scrolled.fraction(first + 8, cells) - 1.0).abs() < 1e-4);
}

#[test]
fn a_position_is_restored_held_to_the_list_and_without_easing() {
    let (mut s, l) = sectioned_screen();
    s.restore_position(7.0, Some(1));
    assert_eq!((s.scroll(), s.shown_scroll()), (7.0, 7.0));
    assert_eq!(s.pinned_section(), Some(1));
    assert_eq!(s.position(), (7.0, Some(1)));
    // A list that became shorter holds the scroll; a section without a header is dropped.
    s.restore_position(10_000.0, Some(MAX_SECTIONS + 5));
    assert_eq!(s.scroll(), (s.lines() - 1) as f32);
    assert_eq!(s.pinned_section(), None);
    s.restore_position(f32::NAN, None);
    assert_eq!(s.scroll(), 0.0);
    s.restore_position(-3.0, None);
    assert_eq!(s.scroll(), 0.0);
    settle(&mut s, &l);
}

fn searchable_ru() -> SettingsScreen {
    let mut s = searchable();
    s.set_search_texts(texts(&[
        "общая громкость",
        "громкость музыки музыка",
        "подсветка",
        "гамма",
        "скин жёсткость",
    ]));
    s
}

#[test]
fn search_reads_the_other_keyboard_layout() {
    let mut s = searchable_ru();
    type_str(&mut s, "ufvvf");
    assert_eq!(s.snapshot().hidden[..5], [true, true, true, false, true]);
    let mut s = searchable_ru();
    type_str(&mut s, "vepsrf");
    assert_eq!(s.snapshot().hidden[..5], [true, false, true, true, true]);
    // English labels found with the Russian layout; mixed with a plain word.
    let mut s = searchable();
    type_str(&mut s, "ьгышс");
    assert_eq!(s.snapshot().hidden[..5], [true, false, true, true, true]);
    type_str(&mut s, " vol");
    assert_eq!(s.snapshot().hidden[..5], [true, false, true, true, true]);
    // Shifted keys swap to capitals, which the lowercase texts still match.
    let mut s = searchable_ru();
    type_str(&mut s, ":~cnrjcnm");
    assert_eq!(s.snapshot().hidden[..5], [true, true, true, true, false]);
}

#[test]
fn a_long_hint_beside_a_toggle_stays_left_of_it() {
    use slam_text::FontRegistry;
    let registry = Arc::new(FontRegistry::with_builtin());
    let rows = [toggle(0, false)];
    let labels = SettingsLabels {
        sections: vec!["A".to_owned()],
        rows: vec![RowLabels {
            hint: "A hint long enough to run under the toggle at the end of the widget column"
                .to_owned(),
            ..RowLabels::default()
        }],
        ..SettingsLabels::default()
    };
    let theme = theme();
    let mut view = SettingsView::new(registry, theme, &rows, &labels);
    let (width, height) = (1280.0, theme.reference_height);
    view.lay_out_for(width, height);
    let layout = SettingsLayout::new(width, height, &theme);
    let widget = layout.widget(0);
    let toggle = ToggleLayout::new(layout.row(0), &theme, layout.scale);
    let pad = theme.widget_pad * layout.scale;
    let hint = view.hint_width(0, 0).expect("the row has a hint");
    // The hint starts a pad into the widget column.
    assert!(
        widget.x + pad + hint <= toggle.track.x,
        "{} + {hint} past {}",
        widget.x + pad,
        toggle.track.x
    );
}

#[test]
fn a_long_label_is_cut_with_an_ellipsis_to_its_column() {
    use slam_text::FontRegistry;
    let registry = Arc::new(FontRegistry::with_builtin());
    let long = "A setting name that is far too long for the label column of the panel at any size";
    let labels = SettingsLabels {
        sections: vec!["A".to_owned()],
        rows: vec![
            RowLabels {
                label: long.to_owned(),
                ..RowLabels::default()
            },
            RowLabels {
                label: "Short".to_owned(),
                ..RowLabels::default()
            },
        ],
        ..SettingsLabels::default()
    };
    let rows = [slider(0, 1.0), slider(0, 1.0)];
    let mut view = SettingsView::new(registry, theme(), &rows, &labels);
    view.lay_out_for_panel(1280.0, 720.0);
    let panel = super::panel::panel_width(1280.0, 720.0, &theme());
    let layout = SettingsLayout::new(panel, 720.0, &theme().settings());
    // The whole name is kept; the drawn one is cut to the column (ADR-0210).
    let (shown, width) = view.shown_label(0).unwrap();
    assert_eq!(shown, long);
    assert!(width <= layout.label(0).width, "{width}");
    assert!(width > layout.label(0).width * 0.5, "{width}");
    // A short one stands whole.
    let (_, short_width) = view.shown_label(1).unwrap();
    assert!(short_width < layout.label(0).width * 0.5);
}

#[test]
fn the_pointer_reaches_the_snapshot() {
    let mut s = screen();
    let l = layout();
    let label = l.label(s.slot(0));
    let (x, y) = (label.x + 20.0, label.y + label.height / 2.0);
    input(&mut s, SettingsInput::PointerPress { x, y });
    assert_eq!(s.snapshot().pointer, [x, y]);
    input(
        &mut s,
        SettingsInput::PointerMove {
            x: x + 30.0,
            y: y + 2.0,
        },
    );
    assert_eq!(s.snapshot().pointer, [x + 30.0, y + 2.0]);
}

#[test]
fn tabs_are_square_icon_buttons_in_a_narrow_column() {
    let theme = theme();
    let l = SettingsLayout::new(1920.0, 1080.0, &theme);
    for tab in &l.tabs {
        assert_eq!(tab.width, tab.height);
        assert_eq!(tab.width, theme.settings_tab_size * l.scale);
    }
    for pair in l.tabs.windows(2) {
        assert!(pair[1].y >= pair[0].y + pair[0].height);
    }
    // Narrower than the old 880-wide panel with its 170-wide tab plates.
    assert!(panel::panel_width(1920.0, 1080.0, &theme) < 880.0 * l.scale);
    let last = l.tabs[icons::ICONS - 1];
    assert!(last.y + last.height <= 1080.0);
}

#[test]
fn every_section_has_its_own_icon() {
    for section in 0..icons::ICONS {
        assert!(icons::icon(section).id() < 22, "section {section}");
    }
    for a in 0..icons::ICONS {
        for b in a + 1..icons::ICONS {
            assert_ne!(icons::icon(a), icons::icon(b));
        }
    }
}

#[test]
fn the_feedback_icon_is_the_last_one() {
    // The sections' order: general (0), ..., library (8), feedback (9).
    assert_eq!(icons::icon(0), icons::Icon::Gear);
    assert_eq!(icons::icon(9), icons::Icon::Feedback);
}

#[test]
fn ten_sections_have_ten_tabs_and_icons() {
    assert_eq!((MAX_SECTIONS, icons::ICONS), (14, 10));
    let rows: Vec<RowSpec> = (0..10).map(|i| toggle(i, false)).collect();
    let s = SettingsScreen::new(&rows, 10);
    assert_eq!(s.sections(), 10);
    let l = layout();
    for i in 0..10 {
        assert_eq!(l.tab_at(10, l.tabs[i].x + 1.0, l.tabs[i].y + 1.0), Some(i));
    }
    assert!(s.snapshot().headers[..10].iter().all(Option::is_some));
}

fn labels_arc(texts: &[&str]) -> Arc<[Box<str>]> {
    texts.iter().map(|t| Box::<str>::from(*t)).collect()
}

#[test]
fn dynamic_labels_bump_the_generation_and_reach_the_snapshot() {
    let mut s = screen();
    let before = s.snapshot();
    assert_eq!(
        (before.dynamic_generation, before.dynamic_labels.len()),
        (0, 0)
    );
    s.set_dynamic_labels(labels_arc(&["one", ""]));
    s.set_dynamic_labels(labels_arc(&["two", ""]));
    let snap = s.snapshot();
    assert_eq!(snap.dynamic_generation, 2);
    assert_eq!(&*snap.dynamic_labels[0], "two");
    assert!(snap.dynamic_labels[1].is_empty());
}

fn dynamic_view() -> SettingsView {
    let registry = Arc::new(slam_text::FontRegistry::with_builtin());
    let labels = SettingsLabels {
        sections: vec!["A".to_owned()],
        rows: vec![
            RowLabels {
                label: "Static".to_owned(),
                dynamic_label: true,
                ..RowLabels::default()
            },
            RowLabels {
                label: "Fixed".to_owned(),
                ..RowLabels::default()
            },
        ],
        ..SettingsLabels::default()
    };
    SettingsView::new(
        registry,
        theme(),
        &[toggle(0, false), toggle(0, false)],
        &labels,
    )
}

fn push_view(view: &mut SettingsView, snapshot: &SettingsSnapshot) -> usize {
    push_view_split(view, snapshot).0
}

/// Shapes drawn, texts drawn and the layers' split.
fn push_view_split(
    view: &mut SettingsView,
    snapshot: &SettingsSnapshot,
) -> (usize, usize, PanelLayers) {
    push_view_at(view, snapshot, 0)
}

/// [`push_view_split`] at `now_ns`.
fn push_view_at(
    view: &mut SettingsView,
    snapshot: &SettingsSnapshot,
    now_ns: u64,
) -> (usize, usize, PanelLayers) {
    use slam_render::atlas::{AtlasRegion, UvRect};
    use slam_render::hal::Origin;
    use slam_render::shape::ShapeBatch;
    use slam_render::sprite::SpriteBatch;
    use slam_render::textures::TextureId;
    use slam_text::{GlyphAtlasConfig, glyph_atlas};
    let limits = slam_render::Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    view.disable_wave();
    let registry = Arc::new(slam_text::FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(registry, &GlyphAtlasConfig::new(limits)).unwrap();
    let white = AtlasRegion {
        texture: TextureId(0),
        origin: Origin::new(0, 0),
        size: slam_render::Extent::new(1, 1),
        uv: UvRect::FULL,
    };
    let mut shapes = ShapeBatch::with_capacity(4096);
    let mut text = SpriteBatch::with_capacity(4096);
    let split = view.push(
        &mut shapes,
        &mut text,
        &mut glyphs,
        1280.0,
        720.0,
        snapshot,
        crate::screen::Pose::SHOWN,
        white,
        now_ns,
    );
    (shapes.len(), text.len(), split)
}

#[test]
fn the_tab_tooltip_is_its_own_layer_and_hides_no_row_text() {
    let mut view = dynamic_view();
    let mut s = SettingsScreen::new(&[toggle(0, false), toggle(0, false)], 1);
    let (_, plain_text, plain) = push_view_split(&mut view, &s.snapshot());
    // Nothing but the scrollbar is over the list: no text there.
    assert_eq!(plain.over.1 as usize, plain_text);
    let (x, y) = centre(SettingsLayout::new(1280.0, 720.0, &theme().settings()).tabs[0]);
    input(&mut s, SettingsInput::PointerMove { x, y });
    let (shapes, text, split) = push_view_split(&mut view, &s.snapshot());
    let (shapes_at, text_at) = split.over;
    // Every text of the rows is drawn before the tooltip layer, which only adds its plate
    // and its own text.
    assert_eq!(text_at as usize, plain_text);
    assert!(text >= plain_text);
    assert!((shapes_at as usize) < shapes);
    assert!(split.list.0 <= split.over.0 && split.list.1 <= split.over.1);
}

#[test]
fn a_dynamic_row_changes_its_name_and_cuts_a_long_one_with_an_ellipsis() {
    use view::DYNAMIC_LABEL_CAPACITY;
    let mut view = dynamic_view();
    let mut s = SettingsScreen::new(&[toggle(0, false), toggle(0, false)], 1);
    push_view(&mut view, &s.snapshot());
    assert_eq!(view.shown_label(0).unwrap().0, "Static");
    s.set_dynamic_labels(labels_arc(&["Tablet 7", "ignored"]));
    push_view(&mut view, &s.snapshot());
    assert_eq!(view.shown_label(0).unwrap().0, "Tablet 7");
    // A row without the flag keeps its name.
    assert_eq!(view.shown_label(1).unwrap().0, "Fixed");
    // Empty falls back to the static label.
    s.set_dynamic_labels(labels_arc(&[""]));
    push_view(&mut view, &s.snapshot());
    assert_eq!(view.shown_label(0).unwrap().0, "Static");
    // Too long: cut at a character boundary, with an ellipsis, within the capacity.
    let long = "\u{0436}".repeat(100);
    s.set_dynamic_labels(labels_arc(&[long.as_str()]));
    push_view(&mut view, &s.snapshot());
    let shown = view.shown_label(0).unwrap().0;
    assert!(shown.ends_with('\u{2026}'), "{shown}");
    assert!(shown.len() <= DYNAMIC_LABEL_CAPACITY, "{}", shown.len());
    assert!(shown.starts_with('\u{0436}'));
}

#[test]
fn set_slider_range_keeps_the_value_clamped_and_ignores_other_rows() {
    let mut s = screen();
    s.set_slider_range(0, 0.0, 10.0, 0.5);
    let Some(RowWidget::Slider(slider)) = s.widget(0) else {
        panic!("row 0 is a slider")
    };
    assert_eq!(
        (slider.min(), slider.max(), slider.step(), slider.value()),
        (0.0, 10.0, 0.5, 10.0)
    );
    s.set_slider_range(0, 0.0, 200.0, 1.0);
    let Some(RowWidget::Slider(slider)) = s.widget(0) else {
        panic!()
    };
    // The value was clamped to the first range and stays.
    assert_eq!((slider.max(), slider.value()), (200.0, 10.0));
    let before = s.clone();
    s.set_slider_range(1, 0.0, 5.0, 1.0);
    s.set_slider_range(99, 0.0, 5.0, 1.0);
    assert_eq!(s, before);
}

fn preview_row(section: usize) -> RowSpec {
    RowSpec {
        section,
        kind: RowKind::Preview,
        restart_required: false,
        group: 0,
    }
}

/// Toggle, preview with its notes, toggle.
fn preview_screen() -> SettingsScreen {
    let mut rows = vec![toggle(0, false), preview_row(0)];
    rows.extend((1..PREVIEW_LINES).map(|_| note(0)));
    rows.push(toggle(0, false));
    SettingsScreen::new(&rows, 1)
}

#[test]
fn a_preview_row_takes_no_focus_pointer_or_action() {
    let mut s = preview_screen();
    let last = 1 + PREVIEW_LINES;
    input(&mut s, SettingsInput::Down);
    assert_eq!(s.focus(), last);
    input(&mut s, SettingsInput::Up);
    assert_eq!(s.focus(), 0);
    let l = layout();
    let (x, y) = centre(l.row(s.slot(1)));
    assert_eq!(input(&mut s, SettingsInput::PointerPress { x, y }), None);
    input(&mut s, SettingsInput::PointerMove { x, y });
    assert_eq!(s.focus(), 0);
    s.focus = 1;
    for i in [
        SettingsInput::Activate,
        SettingsInput::Left,
        SettingsInput::Right,
    ] {
        assert_eq!(input(&mut s, i), None);
    }
    // Hiding and showing works as for any row.
    s.set_hidden(1, true);
    assert!(s.snapshot().hidden[1]);
    s.set_hidden(1, false);
    assert!(!s.snapshot().hidden[1]);
}

#[test]
fn the_preview_reaches_the_snapshot_and_is_drawn_inside_its_rows() {
    let mut s = preview_screen();
    let preview = AreaPreview {
        surface: [200.0, 100.0],
        centre: [100.0, 50.0],
        size: [60.0, 40.0],
        rotation_deg: 30.0,
    };
    s.set_preview(preview);
    assert_eq!(s.snapshot().preview, preview);
    let registry = Arc::new(slam_text::FontRegistry::with_builtin());
    let mut rows = vec![toggle(0, false), preview_row(0)];
    rows.extend((1..PREVIEW_LINES).map(|_| note(0)));
    let labels = SettingsLabels {
        sections: vec!["A".to_owned()],
        ..SettingsLabels::default()
    };
    let mut view = SettingsView::new(registry, theme(), &rows, &labels);
    let drawn = push_view(&mut view, &s.snapshot());
    s.set_preview(AreaPreview::default());
    let empty = push_view(&mut view, &s.snapshot());
    // Plate, outline, area fill, area outline and the centre dot.
    assert_eq!(drawn - empty, 5);
}

#[test]
fn the_search_box_shows_a_blinking_caret() {
    let mut view = dynamic_view();
    let mut s = SettingsScreen::new(&[toggle(0, false), toggle(0, false)], 1);
    let ms = 1_000_000;
    let blink = (theme().caret_blink_ms * 1.0e6) as u64;
    let solid = (theme().caret_solid_ms * 1.0e6) as u64;
    // An empty search that nobody types in shows no caret (ADR-0177).
    let idle = push_view_at(&mut view, &s.snapshot(), ms).0;
    assert_eq!(push_view_at(&mut view, &s.snapshot(), 20_000 * ms).0, idle);
    type_str(&mut s, "a");
    let typed = s.snapshot();
    let t = 10 * ms;
    // A key makes it solid, then it blinks; the search holds text now.
    let on = push_view_at(&mut view, &typed, t).0;
    let off = push_view_at(&mut view, &typed, t + solid + blink + 5 * ms).0;
    let on_again = push_view_at(&mut view, &typed, t + solid + 2 * blink + 5 * ms).0;
    assert_eq!(on, off + 1);
    assert_eq!(on, on_again);
}

fn value_spot(s: &SettingsScreen, row: usize) -> (f32, f32) {
    let value = layout().slider(s.slot(row), Grow::default()).value;
    (value.x + 4.0, value.y + 4.0)
}

#[test]
fn a_click_on_the_value_types_it_and_enter_commits_clamped_and_snapped() {
    let mut s = screen();
    let (x, y) = value_spot(&s, 0);
    assert_eq!(input(&mut s, SettingsInput::PointerPress { x, y }), None);
    assert_eq!(s.editing_row(), Some(0));
    // The keys go to the value, not to the search.
    type_str(&mut s, "42.4");
    assert!(s.search().is_empty());
    assert_eq!(
        input(&mut s, SettingsInput::Activate),
        Some(SettingsAction::Changed {
            row: 0,
            value: RowValue::Slider(42.0)
        })
    );
    assert_eq!(s.editing_row(), None);
    // Enter on the focused slider starts it too; the range clamps.
    input(&mut s, SettingsInput::Activate);
    assert_eq!(s.editing_row(), Some(0));
    type_str(&mut s, "999");
    assert_eq!(
        input(&mut s, SettingsInput::Activate),
        Some(SettingsAction::Changed {
            row: 0,
            value: RowValue::Slider(100.0)
        })
    );
}

#[test]
fn escape_while_typing_a_value_drops_it_and_keeps_the_screen_open() {
    let mut s = screen();
    input(&mut s, SettingsInput::Activate);
    type_str(&mut s, "7");
    input(&mut s, SettingsInput::EraseWord);
    type_str(&mut s, "8");
    assert_eq!(input(&mut s, SettingsInput::Back), None);
    assert_eq!(s.editing_row(), None);
    assert!(matches!(s.widget(0), Some(RowWidget::Slider(w)) if w.value() == 50.0));
    // Now Escape closes as before.
    assert_eq!(
        input(&mut s, SettingsInput::Back),
        Some(SettingsAction::Close)
    );
}

#[test]
fn a_press_elsewhere_commits_the_typed_value_and_takes_the_press() {
    let mut s = screen();
    input(&mut s, SettingsInput::Activate);
    type_str(&mut s, "30");
    // On the toggle's row: the commit changed the value, so it is all this press does.
    let (x, y) = centre(layout().row(s.slot(1)));
    assert_eq!(
        input(&mut s, SettingsInput::PointerPress { x, y }),
        Some(SettingsAction::Changed {
            row: 0,
            value: RowValue::Slider(30.0)
        })
    );
    assert!(matches!(s.widget(1), Some(RowWidget::Toggle(t)) if !t.value()));
    // With nothing to commit the press goes on: it flips the toggle.
    input(&mut s, SettingsInput::Activate);
    assert_eq!(
        input(&mut s, SettingsInput::PointerPress { x, y }),
        Some(SettingsAction::Changed {
            row: 1,
            value: RowValue::Toggle(true)
        })
    );
    assert_eq!(s.editing_row(), None);
}

#[test]
fn a_disabled_slider_is_not_typed_into() {
    let mut s = screen();
    s.set_disabled(0, true);
    let (x, y) = value_spot(&s, 0);
    input(&mut s, SettingsInput::PointerPress { x, y });
    input(&mut s, SettingsInput::Activate);
    assert_eq!(s.editing_row(), None);
}

#[test]
fn tabs_are_flat_icons_with_an_accent_bar_that_fades_between_sections() {
    let registry = Arc::new(slam_text::FontRegistry::with_builtin());
    let rows = [toggle(0, false), toggle(1, false)];
    let labels = SettingsLabels {
        sections: vec!["A".to_owned(), "B".to_owned()],
        ..SettingsLabels::default()
    };
    let mut view = SettingsView::new(registry, theme(), &rows, &labels);
    let s = SettingsScreen::new(&rows, 2);
    let mut snap = s.snapshot();
    let ms = 1_000_000;
    // The first frame starts at rest: one bar, for the section at the top.
    let rest = push_view_at(&mut view, &snap, 0).0;
    snap.section = 1;
    // Mid-fade the old bar is still there and the new one grows: one more shape.
    push_view_at(&mut view, &snap, 20 * ms);
    let fading = push_view_at(&mut view, &snap, 60 * ms).0;
    // The marker slides: one accent mark whatever the time; the old plate fades with the
    // new one growing.
    assert_eq!(fading, rest + 1, "the old plate and the new one");
    // After the fade (ease-out, within the token's span) only the new bar is left.
    // (At a time the search caret is on again, as at the start.)
    let settled = push_view_at(&mut view, &snap, 1100 * ms).0;
    assert_eq!(settled, rest);
}

#[test]
fn a_tab_icon_brightens_on_hover_then_dims_again() {
    use crate::anim::ease_out_cubic;
    let t = theme();
    assert!(t.settings_tab_idle_alpha < 1.0);
    assert!((150.0..=250.0).contains(&t.settings_tab_fade_ms));
    // Ease-out: more than linear at the middle of the fade.
    assert!(ease_out_cubic(0.5) > 0.5);
}

fn tall_screen() -> SettingsScreen {
    let rows: Vec<RowSpec> = (0..40).map(|_| toggle(0, false)).collect();
    SettingsScreen::new(&rows, 1)
}

#[test]
fn the_scrollbar_jumps_on_a_track_press_and_follows_a_drag() {
    let mut s = tall_screen();
    let l = layout();
    s.tick(0, &l);
    let bar = s.scrollbar(&l);
    assert!(bar.is_scrollable());
    let x = bar.track.x + bar.track.width / 2.0;
    // A press low on the track jumps down and toggles nothing.
    let y = bar.track.y + bar.track.height * 0.9;
    assert_eq!(input(&mut s, SettingsInput::PointerPress { x, y }), None);
    assert!(s.snapshot().scrollbar_held);
    assert!(s.scroll() > 10.0);
    assert_eq!(s.shown_scroll(), s.scroll());
    // Dragging up moves the list back; the whole way up reaches the top.
    let before = s.scroll();
    input(&mut s, SettingsInput::PointerMove { x, y: y - 40.0 });
    assert!(s.scroll() < before);
    input(
        &mut s,
        SettingsInput::PointerMove {
            x: x - 300.0,
            y: -50.0,
        },
    );
    assert_eq!(s.scroll(), 0.0);
    input(&mut s, SettingsInput::PointerRelease);
    assert!(!s.snapshot().scrollbar_held);
    // After the release the moves do nothing to the scroll.
    input(&mut s, SettingsInput::PointerMove { x, y });
    assert_eq!(s.scroll(), 0.0);
    assert!(matches!(s.widget(0), Some(RowWidget::Toggle(t)) if !t.value()));
}

#[test]
fn a_list_that_fits_has_no_scrollbar_to_press() {
    let mut s = screen();
    let l = layout();
    s.tick(0, &l);
    let bar = s.scrollbar(&l);
    assert!(!bar.is_scrollable());
    // The press goes to the row under it (a toggle there flips).
    let (x, y) = (bar.track.x + 2.0, l.row(s.slot(1)).y + 5.0);
    input(&mut s, SettingsInput::PointerPress { x, y });
    assert!(!s.snapshot().scrollbar_held);
}

#[test]
fn the_scrollbar_is_drawn_for_a_long_list_only() {
    let registry = Arc::new(slam_text::FontRegistry::with_builtin());
    let rows: Vec<RowSpec> = (0..40).map(|_| toggle(0, false)).collect();
    let labels = SettingsLabels {
        sections: vec!["A".to_owned()],
        ..SettingsLabels::default()
    };
    let mut view = SettingsView::new(registry, theme(), &rows, &labels);
    let mut s = SettingsScreen::new(&rows, 1);
    s.tick(0, &layout());
    let long = push_view(&mut view, &s.snapshot());
    let mut snap = s.snapshot();
    snap.scroll_lines = 3.0;
    let short = push_view(&mut view, &snap);
    assert_eq!(long, short + 1);
}

#[test]
fn the_preview_shows_as_soon_as_any_of_its_lines_is_in_view() {
    let mut s = preview_screen();
    s.set_preview(AreaPreview {
        surface: [200.0, 100.0],
        centre: [100.0, 50.0],
        size: [60.0, 40.0],
        rotation_deg: 30.0,
    });
    let registry = Arc::new(slam_text::FontRegistry::with_builtin());
    let mut rows = vec![toggle(0, false), preview_row(0)];
    rows.extend((1..PREVIEW_LINES).map(|_| note(0)));
    let labels = SettingsLabels {
        sections: vec!["A".to_owned()],
        ..SettingsLabels::default()
    };
    let mut view = SettingsView::new(registry, theme(), &rows, &labels);
    let slot = s.slot(1) as f32;
    let span = (PREVIEW_LINES * NC) as f32;
    let drawn_at = |view: &mut SettingsView, s: &SettingsScreen, scroll: f32| {
        let mut snap = s.snapshot();
        snap.scroll = scroll;
        let with = push_view(view, &snap);
        snap.preview = AreaPreview::default();
        with - push_view(view, &snap)
    };
    // Whole in view.
    assert_eq!(drawn_at(&mut view, &s, 0.0), 5);
    // Only the preview's last line is half in view: its first line is above the content
    // area, yet the preview is drawn.
    assert_eq!(drawn_at(&mut view, &s, slot + span - 1.5 * NC as f32), 5);
    // Wholly above the content area: nothing.
    assert_eq!(drawn_at(&mut view, &s, slot + span), 0);
}

#[test]
fn the_scrollbar_sits_between_the_tab_column_and_the_rows() {
    let l = layout();
    let track = l.scrollbar_track();
    let tab = l.tabs[0];
    assert!(track.x >= tab.x + tab.width);
    assert_eq!(track.x + track.width, l.content.x);
    // A press on the row side of the old right edge no longer takes hold of the bar.
    let mut s = tall_screen();
    s.tick(0, &l);
    let (x, y) = (l.content.x + l.content.width - 3.0, l.content.y + 5.0);
    input(&mut s, SettingsInput::PointerPress { x, y });
    assert!(!s.snapshot().scrollbar_held);
}

fn spec_in(section: usize, group: u16, kind: RowKind) -> RowSpec {
    RowSpec {
        section,
        kind,
        restart_required: false,
        group,
    }
}

/// A group of three link tiles, then a primary button and a hold button in a group of their own.
fn buttons_screen() -> SettingsScreen {
    SettingsScreen::new(
        &[
            spec_in(0, 0, RowKind::Tile),
            spec_in(0, 0, RowKind::Tile),
            spec_in(0, 0, RowKind::Tile),
            spec_in(0, 1, RowKind::Primary),
            spec_in(0, 1, RowKind::Button),
            spec_in(0, 2, RowKind::Hold),
        ],
        1,
    )
}

fn centre_of(rect: Rect) -> (f32, f32) {
    (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}

#[test]
fn link_tiles_are_compact_separate_rows() {
    let mut s = buttons_screen();
    let snap = s.snapshot();
    let l = panel::panel_layout(1280.0, 720.0, &theme());
    for row in 0..2 {
        assert_eq!(s.slot(row + 1), s.slot(row) + usize::from(TILE_CELLS));
        let tile = l.tile(s.slot(row));
        assert!(tile.y + tile.height < l.tile(s.slot(row + 1)).y);
    }
    assert_eq!(snap.columns[..3], [0, 0, 0]);
    assert_eq!(snap.edges[0], EDGE_FIRST);
    assert_eq!(snap.edges[1], 0);
    assert_eq!(snap.edges[2], EDGE_LAST);
    input(&mut s, SettingsInput::Down);
    assert_eq!(s.focus(), 1);
    input(&mut s, SettingsInput::Up);
    assert_eq!(s.focus(), 0);
    let at = l.tile(s.slot(1));
    let (x, y) = centre_of(at);
    assert_eq!(
        s.input(SettingsInput::PointerPress { x, y }, &l),
        Some(SettingsAction::Pressed { row: 1 })
    );
    let y = (at.y + at.height + l.tile(s.slot(2)).y) / 2.0;
    assert_eq!(s.input(SettingsInput::PointerPress { x, y }, &l), None);
}

#[test]
fn a_primary_and_a_plain_button_press_at_once_and_take_their_own_cells() {
    let mut s = buttons_screen();
    let l = layout();
    assert_eq!(s.cells(3), usize::from(BUTTON_CELLS) as u16);
    for row in [3, 4] {
        let (x, y) = centre_of(l.button(s.slot(row)));
        assert_eq!(
            s.input(SettingsInput::PointerPress { x, y }, &l),
            Some(SettingsAction::Pressed { row }),
            "row {row}"
        );
    }
    s.input(SettingsInput::Up, &l);
    assert_eq!(s.focus(), 3);
    assert_eq!(
        s.input(SettingsInput::Activate, &l),
        Some(SettingsAction::Pressed { row: 3 })
    );
}

const HOLD: u64 = 1_000_000_000;

#[test]
fn a_hold_button_confirms_only_when_held_to_the_end_with_the_pointer() {
    let mut s = buttons_screen();
    let l = layout();
    s.tick(0, &l);
    // The test starts with the hold button in view, even with taller link tiles above it.
    s.scroll = s.max_scroll();
    s.shown = s.scroll;
    let (x, y) = centre_of(l.scrolled(s.shown_scroll()).button(s.slot(5)));
    assert!(l.content().contains(x, y));
    // A click is not enough.
    assert_eq!(s.input(SettingsInput::PointerPress { x, y }, &l), None);
    assert_eq!(s.tick(HOLD / 2, &l), None);
    assert_eq!(s.input(SettingsInput::PointerRelease, &l), None);
    assert_eq!(s.tick(HOLD * 2, &l), None);
    // Held for the time: one action, once.
    s.tick(3 * HOLD, &l);
    assert_eq!(s.input(SettingsInput::PointerPress { x, y }, &l), None);
    assert_eq!(s.tick(3 * HOLD + HOLD / 2, &l), None);
    assert_eq!(
        s.tick(3 * HOLD + HOLD + 1, &l),
        Some(SettingsAction::Pressed { row: 5 })
    );
    assert_eq!(s.tick(5 * HOLD, &l), None);
    s.input(SettingsInput::PointerRelease, &l);
}

#[test]
fn leaving_a_hold_button_with_the_pointer_drops_the_hold() {
    let mut s = buttons_screen();
    let l = layout();
    s.tick(0, &l);
    // The test starts with the hold button in view, even with taller link tiles above it.
    s.scroll = s.max_scroll();
    s.shown = s.scroll;
    let (x, y) = centre_of(l.scrolled(s.shown_scroll()).button(s.slot(5)));
    assert!(l.content().contains(x, y));
    s.input(SettingsInput::PointerPress { x, y }, &l);
    s.tick(HOLD / 2, &l);
    s.input(SettingsInput::PointerMove { x: 1.0, y: 1.0 }, &l);
    assert_eq!(s.tick(2 * HOLD, &l), None);
}

#[test]
fn a_held_enter_confirms_a_hold_button_and_an_early_release_does_not() {
    let mut s = buttons_screen();
    let l = layout();
    s.tick(0, &l);
    for _ in 0..5 {
        input(&mut s, SettingsInput::Down);
    }
    assert_eq!(s.focus(), 5);
    assert_eq!(s.input(SettingsInput::Activate, &l), None);
    s.tick(HOLD / 4, &l);
    assert_eq!(s.input(SettingsInput::ActivateRelease, &l), None);
    assert_eq!(s.tick(3 * HOLD, &l), None);
    s.input(SettingsInput::Activate, &l);
    assert_eq!(
        s.tick(3 * HOLD + 2 * HOLD, &l),
        Some(SettingsAction::Pressed { row: 5 })
    );
}

#[test]
fn a_hold_runs_on_the_clock_with_the_animations_off() {
    let mut theme = theme();
    theme.control_slide_ms = 0.0;
    theme.hold_cancel_ms = 0.0;
    let l = SettingsLayout::new(1280.0, 720.0, &theme);
    let mut s = buttons_screen();
    s.tick(0, &l);
    // The test starts with the hold button in view, even with taller link tiles above it.
    s.scroll = s.max_scroll();
    s.shown = s.scroll;
    let (x, y) = centre_of(l.scrolled(s.shown_scroll()).button(s.slot(5)));
    assert!(l.content().contains(x, y));
    s.input(SettingsInput::PointerPress { x, y }, &l);
    assert_eq!(s.tick(HOLD / 2, &l), None);
    assert_eq!(
        s.tick(HOLD + 1, &l),
        Some(SettingsAction::Pressed { row: 5 })
    );
}

/// Section 0: two rows named alike; section 1: one; section 2: none matching.
fn counted_screen() -> SettingsScreen {
    let mut s = SettingsScreen::new(
        &[
            slider(0, 1.0),
            slider(0, 2.0),
            slider(1, 3.0),
            slider(2, 4.0),
        ],
        3,
    );
    s.set_search_texts(texts(&["hit volume", "hit sound", "hit error", "other"]));
    s
}

#[test]
fn a_search_counts_its_results_per_section_and_keeps_the_empty_ones_dull() {
    let mut s = counted_screen();
    assert_eq!(s.snapshot().results, 0);
    type_str(&mut s, "hit");
    let snap = s.snapshot();
    assert_eq!(snap.results, 3);
    assert_eq!(snap.section_counts[..3], [2, 1, 0]);
    // The first result is focused and the arrows walk over the results only.
    assert_eq!(s.focus(), 0);
    input(&mut s, SettingsInput::Down);
    input(&mut s, SettingsInput::Down);
    input(&mut s, SettingsInput::Down);
    assert_eq!(s.focus(), 2);
    // A section without results does nothing when its icon is pressed, the search stays.
    let (x, y) = centre(layout().tabs[2]);
    assert_eq!(input(&mut s, SettingsInput::PointerPress { x, y }), None);
    assert!(s.searching());
    assert_eq!(s.focus(), 2);
    // One with results jumps to them without leaving the search.
    let (x, y) = centre(layout().tabs[0]);
    assert_eq!(input(&mut s, SettingsInput::PointerPress { x, y }), None);
    assert!(s.searching());
    assert_eq!(s.focus(), 0);
    assert_eq!(s.pinned_section(), Some(0));
    // Leaving the search drops the counts.
    input(&mut s, SettingsInput::Back);
    assert_eq!(s.snapshot().results, 0);
    assert_eq!(s.snapshot().section_counts[..3], [0, 0, 0]);
}

#[test]
fn the_clear_button_clears_the_search_like_escape_and_keeps_the_screen_open() {
    let mut s = counted_screen();
    let l = layout();
    // Nothing to clear without a query: the press goes elsewhere.
    let (x, y) = centre(l.search_clear());
    assert_eq!(input(&mut s, SettingsInput::PointerPress { x, y }), None);
    type_str(&mut s, "hit");
    assert!(s.searching());
    assert_eq!(input(&mut s, SettingsInput::PointerPress { x, y }), None);
    assert!(!s.searching());
    assert_eq!(s.search().as_str(), "");
    // Escape then closes the screen, as before.
    assert_eq!(
        input(&mut s, SettingsInput::Back),
        Some(SettingsAction::Close)
    );
}

#[test]
fn the_hint_row_flag_reaches_the_snapshot() {
    let mut s = counted_screen();
    assert!(!s.snapshot().hotkey_hints);
    s.set_hotkey_hints(true);
    assert!(s.snapshot().hotkey_hints);
}

#[test]
fn the_search_words_are_found_in_the_shown_text_whatever_the_case_or_layout() {
    use super::view::{find_ci, find_marks};
    assert_eq!(find_ci("Hit sounds", "hit"), Some((0, 3)));
    assert_eq!(find_ci("Left hit", "hit"), Some((5, 8)));
    assert_eq!(find_ci("Hit sounds", "xyz"), None);
    assert_eq!(find_ci("Hit", ""), None);
    // Cyrillic, with a multi-byte range.
    assert_eq!(find_ci("Громкость звука", "звук"), Some((19, 27)));
    let mut out = [(0, 0); 4];
    // A word read on the other layout: the shown text has the swapped form only.
    find_marks(&mut out, "Громкость", &[("ghjv", "гром")]);
    assert_eq!(out[0], (0, 8));
    // Not in the shown text in either form: no mark.
    find_marks(&mut out, "Volume", &[("гром", "uhjv")]);
    assert_eq!(out, [(0, 0); 4]);
    // Two words, each marked.
    find_marks(
        &mut out,
        "Hit sound delay",
        &[("sound", "scjed"), ("hit", "рше")],
    );
    assert_eq!(out[..2], [(4, 9), (0, 3)]);
}

fn strip_row(section: usize) -> RowSpec {
    RowSpec {
        section,
        kind: RowKind::Strip,
        restart_required: false,
        group: 0,
    }
}

fn strip_screen() -> (SettingsScreen, SettingsView) {
    let rows = [toggle(0, false), strip_row(0), toggle(0, false)];
    let labels = SettingsLabels {
        sections: vec!["A".to_owned()],
        ..SettingsLabels::default()
    };
    let view = SettingsView::new(
        Arc::new(slam_text::FontRegistry::with_builtin()),
        theme(),
        &rows,
        &labels,
    );
    (SettingsScreen::new(&rows, 1), view)
}

#[test]
fn a_strip_row_takes_no_focus_pointer_or_action() {
    let (mut s, _) = strip_screen();
    s.focus = 1;
    for i in [
        SettingsInput::Activate,
        SettingsInput::Left,
        SettingsInput::Right,
    ] {
        assert_eq!(input(&mut s, i), None);
    }
    let l = layout();
    let (x, y) = centre(l.row(s.slot(1)));
    assert_eq!(input(&mut s, SettingsInput::PointerPress { x, y }), None);
}

#[test]
fn the_strip_is_placed_inside_its_card_and_the_list() {
    let (s, mut view) = strip_screen();
    let plain = push_view(&mut view, &s.snapshot());
    let placed = view.strip().expect("the strip is in view");
    let l = SettingsLayout::new(1280.0, 720.0, &theme().settings());
    let slot = s.slot(1);
    assert_eq!(placed.rect, l.inner(slot, STRIP_CELLS));
    assert_eq!(placed.rect.height, f32::from(STRIP_CELLS) * l.cell());
    assert_eq!(placed.content, l.content());
    let card = l.card(s.slot(0), s.slot(2), TOGGLE_CELLS);
    assert!(placed.rect.x >= card.x && placed.rect.x + placed.rect.width <= card.x + card.width);
    assert!(placed.rect.y >= card.y && placed.rect.y + placed.rect.height <= card.y + card.height);
    assert!(placed.opacity > 0.99 && !placed.hovered);
    // The pointer over it: the outline is one more shape and `hovered` is set.
    let mut hover = s.snapshot();
    hover.pointer = [placed.rect.x + 5.0, placed.rect.y + 5.0];
    let hovered = push_view(&mut view, &hover);
    assert_eq!(hovered, plain + 1);
    assert!(view.strip().unwrap().hovered);
}

#[test]
fn the_strip_is_gone_when_hidden_or_scrolled_out() {
    let (mut s, mut view) = strip_screen();
    s.set_hidden(1, true);
    push_view(&mut view, &s.snapshot());
    assert_eq!(view.strip(), None);
    s.set_hidden(1, false);
    let mut far = s.snapshot();
    far.scroll = 1000.0;
    push_view(&mut view, &far);
    assert_eq!(view.strip(), None);
    // Half scrolled out: still there at full opacity; the layer's clip cuts it.
    let mut half = s.snapshot();
    half.scroll = s.slot(1) as f32 + f32::from(STRIP_CELLS) / 2.0 + 3.0;
    push_view(&mut view, &half);
    let placed = view.strip().expect("a half scrolled strip is placed");
    assert!(placed.opacity > 0.99);
    assert!(placed.rect.y < placed.content.y);
}

const TONES: &[BadgeKind] = &[BadgeKind::Recommended, BadgeKind::New];

fn status_row(selected: usize) -> RowSpec {
    RowSpec {
        section: 0,
        kind: RowKind::Status {
            tones: TONES,
            selected,
        },
        restart_required: false,
        group: 0,
    }
}

#[test]
fn a_status_row_is_inert_and_follows_set_status() {
    let rows = [toggle(0, false), status_row(0), toggle(0, false)];
    let mut s = SettingsScreen::new(&rows, 1);
    assert_eq!(s.snapshot().widgets[1], RowWidget::Status(0));
    s.focus = 1;
    for i in [
        SettingsInput::Activate,
        SettingsInput::Left,
        SettingsInput::Right,
    ] {
        assert_eq!(input(&mut s, i), None);
    }
    s.set_status(1, 1);
    assert_eq!(s.snapshot().widgets[1], RowWidget::Status(1));
    // Not a status row: nothing happens.
    s.set_status(0, 1);
    assert_eq!(
        s.snapshot().widgets[0],
        RowWidget::Toggle(Toggle::new(false))
    );
    // The row takes a note's height.
    assert_eq!(row_cells(&s.snapshot().widgets[1], false), NOTE_CELLS);
}

#[test]
fn a_status_row_draws_its_badge_and_a_different_option_draws_another() {
    let rows = [status_row(0)];
    let mut labels = SettingsLabels {
        sections: vec!["A".to_owned()],
        ..SettingsLabels::default()
    };
    labels.rows = vec![RowLabels {
        label: "Version 1".into(),
        options: vec!["UP TO DATE".into(), "NEW".into()],
        ..RowLabels::default()
    }];
    let mut view = SettingsView::new(
        Arc::new(slam_text::FontRegistry::with_builtin()),
        theme(),
        &rows,
        &labels,
    );
    let mut s = SettingsScreen::new(&rows, 1);
    let (shapes0, _, _) = push_view_split(&mut view, &s.snapshot());
    // Halfway through the change both badges are drawn, then the new one alone.
    s.set_status(0, 1);
    let change = Theme::ns(theme().status_change_ms);
    push_view_at(&mut view, &s.snapshot(), 1);
    let (both, _, _) = push_view_at(&mut view, &s.snapshot(), 1 + change / 2);
    assert_eq!(both, shapes0 + 1);
    let (shapes1, _, _) = push_view_at(&mut view, &s.snapshot(), 1 + change);
    assert_eq!(shapes0, shapes1);
    s.set_status(0, 7);
    push_view_at(&mut view, &s.snapshot(), 2 + change);
    let (shapes2, _, _) = push_view_at(&mut view, &s.snapshot(), 2 + 2 * change);
    assert_eq!(shapes2 + 1, shapes0);
}

#[test]
fn a_changed_row_shows_a_dot_and_the_focused_one_the_reset_button_too() {
    let mut view = dynamic_view();
    let mut s = SettingsScreen::new(&[toggle(0, false), toggle(0, false)], 1);
    let ms = 1_000_000;
    // The dots fade in: a frame later than the fade shows them whole.
    let shown = |view: &mut SettingsView, s: &SettingsScreen, at: u64| {
        push_view_at(view, &s.snapshot(), at * ms);
        push_view_at(view, &s.snapshot(), (at + 500) * ms).0
    };
    let plain = shown(&mut view, &s, 0);
    // Row 1 is changed, the focus is on row 0: one dot more.
    s.set_changed(1, true);
    assert_eq!(shown(&mut view, &s, 1000), plain + 1);
    // Row 0, the focused one, is changed as well: its dot; the reset button is a bare icon
    // (text, no plate), and its ring shows only while held.
    s.set_changed(0, true);
    let both = shown(&mut view, &s, 2000);
    assert_eq!(both, plain + 2, "{both} against {plain}");
    // The dot goes with the flag.
    s.set_changed(0, false);
    s.set_changed(1, false);
    assert_eq!(push_view(&mut view, &s.snapshot()), plain);
}

#[test]
fn hints_of_one_line_are_told_from_those_of_two() {
    let registry = Arc::new(slam_text::FontRegistry::with_builtin());
    let layout = panel::panel_layout(1280.0, 720.0, &theme());
    let long = "A long description of what the switch does, which cannot stand on one \
                line of the panel and so wraps";
    let short = view::short_hints(registry, &layout, &["Short", long, "Two\nlines", ""]);
    assert_eq!(short, [true, false, false, false]);
}

#[test]
fn the_toolbar_popup_uses_compact_label_size() {
    let mut view = dynamic_view();
    view.lay_out_for_panel(1920.0, 1080.0);
    let (panel, popup) = view.label_heights(1).unwrap();
    assert!(panel > 0.0);
    assert!(popup > 0.0 && popup < panel, "{popup} against {panel}");
}

#[test]
fn the_list_layer_is_clipped_to_the_content_area_and_the_layers_are_ordered() {
    let mut view = dynamic_view();
    let s = SettingsScreen::new(&[toggle(0, false), toggle(0, false)], 1);
    let (shapes, text, split) = push_view_split(&mut view, &s.snapshot());
    let l = SettingsLayout::new(1280.0, 720.0, &theme().settings());
    // The list's clip reaches over the gutter at the right, where the reset pills stand.
    assert_eq!(
        split.clip,
        Rect {
            width: l.width() - l.content().x,
            ..l.content()
        }
    );
    assert!(split.list.0 < split.over.0, "the list draws shapes");
    assert!(split.over.0 as usize <= shapes && split.over.1 as usize <= text);
    // The head (strip, title, search, tabs) is before the list.
    assert!(split.list.0 > 0);
}

#[test]
fn a_row_partly_scrolled_out_is_drawn_and_one_wholly_out_is_not() {
    let rows = [toggle(0, false), toggle(0, false), toggle(0, false)];
    let s = SettingsScreen::new(&rows, 1);
    let l = SettingsLayout::new(1280.0, 720.0, &theme().settings());
    let slot = s.slot(0);
    let shapes_at = |scroll: f32| {
        let mut view = dynamic_view();
        let mut snapshot = s.snapshot();
        snapshot.scroll = scroll;
        let (shapes, _, split) = push_view_split(&mut view, &snapshot);
        (shapes, split)
    };
    // Row 0's top half is above the content area.
    let cut = slot as f32 + 0.5 * f32::from(FIELD_CELLS);
    let top = l.scrolled(cut).row(slot);
    assert!(top.y < l.content().y && top.y + top.height > l.content().y);
    let (partly, _) = shapes_at(cut);
    // Row 0 wholly above it.
    let (gone, _) = shapes_at(slot as f32 + f32::from(FIELD_CELLS) + 0.1);
    assert!(
        partly > gone,
        "{partly} shapes with the row cut, {gone} without"
    );
}

#[test]
fn long_notes_wrap_and_reserve_room_for_every_line() {
    let registry = Arc::new(slam_text::FontRegistry::with_builtin());
    let theme = theme();
    let rows = [RowSpec {
        kind: RowKind::Note,
        ..toggle(0, false)
    }];
    let label = "Drag to reorder the toolbar. Click a pinned setting to choose a different icon. On the toolbar itself, hold Ctrl while dragging.";
    let labels = SettingsLabels {
        rows: vec![RowLabels {
            label: label.to_owned(),
            ..RowLabels::default()
        }],
        ..SettingsLabels::default()
    };
    let layout = panel::panel_layout(960.0, 720.0, &theme);
    let measured = measure_rows(Arc::clone(&registry), &layout, &rows, &labels);
    let mut view = SettingsView::new(registry, theme, &rows, &labels);
    view.lay_out_for_panel(960.0, 720.0);
    let lines: Vec<_> = view.label_lines(0).collect();
    assert!(lines.len() > 2, "{lines:?}");
    assert!(lines.last().unwrap().trim_end().ends_with("dragging."));
    assert!(measured[0].label > 0);
}

#[test]
fn an_untitled_group_leaves_no_room_for_a_title() {
    let rows = [toggle(0, false)];
    let mut s = SettingsScreen::new(&rows, 1);
    assert_eq!(s.snapshot().heads[0], GROUP_HEAD_CELLS);
    let slot = s.slot(0);
    s.set_untitled([0, u16::MAX, u16::MAX]);
    assert_eq!(s.snapshot().heads[0], 1);
    assert_eq!(s.slot(0) + usize::from(GROUP_HEAD_CELLS) - 1, slot);
}

#[test]
fn a_busy_row_shows_a_moment_after_a_quick_answer_and_then_not() {
    let rows = [toggle(0, false), toggle(0, false)];
    let theme = theme();
    let layout = SettingsLayout::new(500.0, 900.0, &theme);
    let mut s = SettingsScreen::new(&rows, 1);
    s.tick(1_000, &layout);
    s.set_busy(1, true);
    // Told twice: still one entry.
    s.set_busy(1, true);
    assert_eq!(s.snapshot().busy, [Some(1), None]);
    s.set_busy(1, false);
    s.set_busy(0, false);
    assert_eq!(s.snapshot().busy, [Some(1), None]);
    s.tick(1_000 + BUSY_SHOWN_NS, &layout);
    assert_eq!(s.snapshot().busy, [None, None]);
}
