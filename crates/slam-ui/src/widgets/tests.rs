use super::*;

const BOUNDS: Rect = Rect {
    x: 100.0,
    y: 100.0,
    width: 400.0,
    height: 40.0,
};

fn theme() -> Theme {
    Theme::default()
}

use crate::theme::Theme;

mod toggle_tests {
    use super::*;

    fn layout() -> ToggleLayout {
        ToggleLayout::new(BOUNDS, &theme(), 1.0)
    }

    #[test]
    fn activate_and_press_flip_the_value() {
        let mut t = Toggle::new(false);
        assert_eq!(
            t.input(ToggleInput::Activate, &layout()),
            Some(ToggleAction::Changed(true))
        );
        let press = ToggleInput::PointerPress { x: 120.0, y: 110.0 };
        assert_eq!(
            t.input(press, &layout()),
            Some(ToggleAction::Changed(false))
        );
        assert!(!t.value());
    }

    #[test]
    fn press_outside_does_nothing() {
        let mut t = Toggle::new(true);
        let press = ToggleInput::PointerPress { x: 1.0, y: 1.0 };
        assert_eq!(t.input(press, &layout()), None);
        assert!(t.value());
    }

    #[test]
    fn track_sits_inside_bounds() {
        let l = layout();
        assert!(l.track.x >= BOUNDS.x && l.track.x + l.track.width <= BOUNDS.x + BOUNDS.width);
        assert!(l.track.y >= BOUNDS.y && l.track.y + l.track.height <= BOUNDS.y + BOUNDS.height);
    }
}

mod slider_tests {
    use super::*;

    fn layout() -> SliderLayout {
        SliderLayout::new(BOUNDS, &theme(), 1.0)
    }

    #[test]
    fn a_drag_maps_the_pointer_with_the_track_it_began_on() {
        let l = layout();
        let mut s = Slider::new(0.0, 100.0, 1.0, 0.0);
        let (x, y) = at(0.5);
        s.input(SliderInput::PointerPress { x, y }, &l);
        assert_eq!(s.value(), 50.0);
        // The row grows under a still pointer (the panel follows the interface scale): the
        // track is wider and further right, the value stays where the pointer put it.
        let bigger = SliderLayout::new(
            Rect {
                x: BOUNDS.x + 40.0,
                width: BOUNDS.width * 1.5,
                ..BOUNDS
            },
            &theme(),
            1.5,
        );
        assert_ne!(bigger.track.width, l.track.width);
        assert_eq!(s.input(SliderInput::PointerMove { x, y }, &bigger), None);
        assert_eq!(s.value(), 50.0);
        assert!(s.is_dragging());
        // A new press takes the new track.
        s.input(SliderInput::PointerRelease, &bigger);
        s.input(
            SliderInput::PointerPress {
                x: bigger.track.x,
                y,
            },
            &bigger,
        );
        assert_eq!(s.value(), 0.0);
    }

    fn at(fraction: f32) -> (f32, f32) {
        let l = layout();
        (l.track.x + l.track.width * fraction, l.bounds.y + 5.0)
    }

    #[test]
    fn new_clamps_and_snaps() {
        assert_eq!(Slider::new(0.0, 10.0, 1.0, 99.0).value(), 10.0);
        assert_eq!(Slider::new(0.0, 10.0, 1.0, -5.0).value(), 0.0);
        assert_eq!(Slider::new(0.0, 10.0, 2.0, 5.2).value(), 6.0);
        assert_eq!(Slider::new(1.0, 10.0, 3.0, 3.0).value(), 4.0);
    }

    #[test]
    fn invalid_arguments_are_sanitised() {
        let s = Slider::new(5.0, 1.0, 1.0, 3.0);
        assert_eq!((s.min(), s.max(), s.value()), (5.0, 5.0, 5.0));
        assert_eq!(Slider::new(0.0, 4.0, 0.0, 0.0).step(), 4.0);
        assert_eq!(Slider::new(0.0, 4.0, f64::NAN, 0.0).step(), 4.0);
    }

    #[test]
    fn steps_stop_at_the_edges_without_actions() {
        let mut s = Slider::new(0.0, 2.0, 1.0, 1.0);
        let l = layout();
        assert_eq!(
            s.input(SliderInput::Increase, &l),
            Some(SliderAction::Changed(2.0))
        );
        assert_eq!(s.input(SliderInput::Increase, &l), None);
        s.input(SliderInput::Decrease, &l);
        s.input(SliderInput::Decrease, &l);
        assert_eq!(s.input(SliderInput::Decrease, &l), None);
        assert_eq!(s.value(), 0.0);
    }

    #[test]
    fn coarse_steps_move_ten_steps() {
        let mut s = Slider::new(0.0, 100.0, 1.0, 50.0);
        let l = layout();
        assert_eq!(
            s.input(SliderInput::IncreaseCoarse, &l),
            Some(SliderAction::Changed(60.0))
        );
        s.input(SliderInput::DecreaseCoarse, &l);
        s.input(SliderInput::DecreaseCoarse, &l);
        assert_eq!(s.value(), 40.0);
    }

    #[test]
    fn float_steps_do_not_drift() {
        let mut s = Slider::new(0.0, 1.0, 0.1, 0.0);
        let l = layout();
        for i in 1..=10 {
            s.input(SliderInput::Increase, &l);
            assert!(
                (s.value() - f64::from(i) * 0.1).abs() < 1e-12,
                "{i}: {}",
                s.value()
            );
        }
        assert_eq!(s.value(), 1.0);
        for _ in 0..10 {
            s.input(SliderInput::Decrease, &l);
        }
        assert!(s.value().abs() < 1e-12);
        for _ in 0..1000 {
            s.input(SliderInput::Increase, &l);
            s.input(SliderInput::Decrease, &l);
        }
        assert!(s.value().abs() < 1e-12);
    }

    #[test]
    fn pressing_the_track_jumps_and_drags() {
        let mut s = Slider::new(0.0, 100.0, 1.0, 0.0);
        let l = layout();
        let (x, y) = at(0.5);
        assert_eq!(
            s.input(SliderInput::PointerPress { x, y }, &l),
            Some(SliderAction::Changed(50.0))
        );
        assert!(s.is_dragging());
        let (x, y) = at(0.25);
        assert_eq!(
            s.input(SliderInput::PointerMove { x, y }, &l),
            Some(SliderAction::Changed(25.0))
        );
        // Dragging past either end clamps.
        assert_eq!(
            s.input(SliderInput::PointerMove { x: 5000.0, y }, &l),
            Some(SliderAction::Changed(100.0))
        );
        assert_eq!(
            s.input(SliderInput::PointerMove { x: -50.0, y }, &l),
            Some(SliderAction::Changed(0.0))
        );
        s.input(SliderInput::PointerRelease, &l);
        assert!(!s.is_dragging());
        let (x, y) = at(0.5);
        assert_eq!(s.input(SliderInput::PointerMove { x, y }, &l), None);
        assert_eq!(s.value(), 0.0);
    }

    #[test]
    fn no_action_when_the_snapped_value_is_unchanged() {
        let mut s = Slider::new(0.0, 10.0, 1.0, 5.0);
        let l = layout();
        let (x, y) = at(0.5);
        assert_eq!(s.input(SliderInput::PointerPress { x, y }, &l), None);
        assert!(s.is_dragging());
        // A tiny move stays in the same step.
        assert_eq!(
            s.input(SliderInput::PointerMove { x: x + 1.0, y }, &l),
            None
        );
    }

    #[test]
    fn press_off_the_track_does_not_drag() {
        let mut s = Slider::new(0.0, 10.0, 1.0, 5.0);
        let l = layout();
        let x = l.value.x + 1.0;
        assert_eq!(s.input(SliderInput::PointerPress { x, y: 110.0 }, &l), None);
        assert!(!s.is_dragging());
        assert_eq!(
            s.input(SliderInput::PointerPress { x: 1.0, y: 1.0 }, &l),
            None
        );
    }

    #[test]
    fn layout_keeps_parts_inside_bounds() {
        let l = layout();
        assert!(l.track.x + l.track.width <= l.value.x);
        assert!(l.value.x + l.value.width <= BOUNDS.x + BOUNDS.width);
        assert_eq!(s_fraction(), 0.5);
    }

    #[test]
    fn the_value_text_keeps_off_the_right_edge() {
        let l = layout();
        assert!(l.value_pad >= theme().widget_pad);
        assert_eq!(l.value.x + l.value.width, BOUNDS.x + BOUNDS.width);
    }

    fn s_fraction() -> f32 {
        Slider::new(0.0, 10.0, 1.0, 5.0).fraction()
    }

    fn type_text(s: &mut Slider, text: &str) {
        for c in text.chars() {
            s.input(SliderInput::Type(c), &layout());
        }
    }

    fn value_at() -> (f32, f32) {
        let l = layout();
        (l.value.x + 5.0, l.value.y + 5.0)
    }

    #[test]
    fn a_press_on_the_value_text_starts_typing_with_the_value_shown() {
        let mut s = Slider::new(0.0, 100.0, 0.5, 12.5);
        let (x, y) = value_at();
        assert_eq!(s.input(SliderInput::PointerPress { x, y }, &layout()), None);
        assert!(s.is_editing());
        assert_eq!(s.edit_text(), Some("12.5"));
        assert!(!s.is_dragging());
    }

    #[test]
    fn enter_starts_typing_and_commits_the_number_clamped_and_snapped() {
        let mut s = Slider::new(0.0, 100.0, 0.5, 10.0);
        assert_eq!(s.input(SliderInput::Activate, &layout()), None);
        type_text(&mut s, "33,3");
        assert_eq!(s.edit_text(), Some("33.3"));
        // 33.3 snaps to the step 0.5.
        assert_eq!(
            s.input(SliderInput::Activate, &layout()),
            Some(SliderAction::Changed(33.5))
        );
        assert!(!s.is_editing());
        assert_eq!(s.value(), 33.5);
        // Past the range it is clamped.
        s.input(SliderInput::Activate, &layout());
        type_text(&mut s, "250");
        assert_eq!(
            s.input(SliderInput::Activate, &layout()),
            Some(SliderAction::Changed(100.0))
        );
        s.input(SliderInput::Activate, &layout());
        type_text(&mut s, "-7");
        s.input(SliderInput::Activate, &layout());
        assert_eq!(s.value(), 0.0);
    }

    #[test]
    fn committing_the_same_or_no_number_changes_nothing() {
        let mut s = Slider::new(0.0, 100.0, 1.0, 40.0);
        s.input(SliderInput::Activate, &layout());
        assert_eq!(s.input(SliderInput::Activate, &layout()), None);
        assert_eq!(s.value(), 40.0);
        s.input(SliderInput::Activate, &layout());
        s.input(SliderInput::Erase, &layout());
        // Empty text is no number.
        assert_eq!(s.edit_text(), Some(""));
        assert_eq!(s.input(SliderInput::Activate, &layout()), None);
        assert_eq!(s.value(), 40.0);
        assert!(!s.is_editing());
    }

    #[test]
    fn escape_cancels_and_backspace_edits() {
        let mut s = Slider::new(0.0, 100.0, 1.0, 40.0);
        s.input(SliderInput::Activate, &layout());
        type_text(&mut s, "789");
        s.input(SliderInput::Erase, &layout());
        assert_eq!(s.edit_text(), Some("78"));
        s.input(SliderInput::EraseWord, &layout());
        assert_eq!(s.edit_text(), Some(""));
        type_text(&mut s, "99");
        assert_eq!(s.input(SliderInput::Back, &layout()), None);
        assert!(!s.is_editing());
        assert_eq!(s.value(), 40.0);
    }

    #[test]
    fn the_keys_of_a_slider_that_is_not_typed_into_do_nothing() {
        let mut s = Slider::new(0.0, 100.0, 1.0, 40.0);
        for input in [
            SliderInput::Type('5'),
            SliderInput::Erase,
            SliderInput::EraseWord,
            SliderInput::Back,
        ] {
            assert_eq!(s.input(input, &layout()), None);
        }
        assert!(!s.is_editing());
        assert_eq!(s.value(), 40.0);
    }

    #[test]
    fn arrows_wait_while_typing_and_a_press_elsewhere_commits_then_acts() {
        let mut s = Slider::new(0.0, 100.0, 1.0, 40.0);
        s.input(SliderInput::Activate, &layout());
        type_text(&mut s, "20");
        assert_eq!(s.input(SliderInput::Increase, &layout()), None);
        assert_eq!(s.edit_text(), Some("20"));
        // A press on the value text keeps typing.
        let (x, y) = value_at();
        assert_eq!(s.input(SliderInput::PointerPress { x, y }, &layout()), None);
        assert!(s.is_editing());
        // A press on the track commits and then jumps there: the jump's value is reported.
        let (x, y) = at(0.75);
        assert_eq!(
            s.input(SliderInput::PointerPress { x, y }, &layout()),
            Some(SliderAction::Changed(75.0))
        );
        assert!(!s.is_editing() && s.is_dragging());
        // A press elsewhere that hits nothing still reports the commit.
        let mut s = Slider::new(0.0, 100.0, 1.0, 40.0);
        s.input(SliderInput::Activate, &layout());
        type_text(&mut s, "20");
        let outside = SliderInput::PointerPress { x: 5.0, y: 5.0 };
        assert_eq!(
            s.input(outside, &layout()),
            Some(SliderAction::Changed(20.0))
        );
    }

    #[test]
    fn the_step_decides_the_decimals_shown_when_typing_starts() {
        let mut s = Slider::new(0.0, 5.0, 0.25, 1.5);
        s.input(SliderInput::Activate, &layout());
        assert_eq!(s.edit_text(), Some("1.5"));
        let mut s = Slider::new(0.0, 5.0, 1.0, 3.0);
        s.input(SliderInput::Activate, &layout());
        assert_eq!(s.edit_text(), Some("3"));
    }

    #[test]
    fn a_free_slider_keeps_typed_values_exact_and_beyond_the_range() {
        let mut s = Slider::new(0.0, 100.0, 10.0, 20.0).with_free(true);
        for (typed, want) in [("18", 18.0), ("1000", 1000.0), ("2.125", 2.125)] {
            s.input(SliderInput::Activate, &layout());
            for c in typed.chars() {
                s.input(SliderInput::Type(c), &layout());
            }
            assert_eq!(
                s.input(SliderInput::Activate, &layout()),
                Some(SliderAction::Changed(want))
            );
            assert_eq!(s.value(), want);
            assert!(s.fraction() <= 1.0);
        }
        // Without the flag the same typing snaps and clamps.
        let mut s = Slider::new(0.0, 100.0, 10.0, 20.0);
        s.input(SliderInput::Activate, &layout());
        for c in "18".chars() {
            s.input(SliderInput::Type(c), &layout());
        }
        s.input(SliderInput::Activate, &layout());
        assert_eq!(s.value(), 20.0);
    }
}

mod dropdown_tests {
    use super::*;

    fn layout() -> DropdownLayout {
        DropdownLayout::new(BOUNDS, 3, 1.0)
    }

    fn centre(i: usize) -> (f32, f32) {
        let [x, y] = layout().option(i).centre();
        (x, y)
    }

    #[test]
    fn activate_opens_then_confirms_the_highlight() {
        let mut d = Dropdown::new(3, 0);
        let l = layout();
        assert_eq!(d.input(DropdownInput::Activate, &l), None);
        assert!(d.is_open());
        assert_eq!(d.input(DropdownInput::Down, &l), None);
        assert_eq!(d.input(DropdownInput::Down, &l), None);
        assert_eq!(d.input(DropdownInput::Down, &l), None);
        assert_eq!(d.highlight(), 2);
        assert_eq!(
            d.input(DropdownInput::Activate, &l),
            Some(DropdownAction::Selected(2))
        );
        assert!(!d.is_open());
        assert_eq!(d.selected(), 2);
    }

    #[test]
    fn confirming_the_same_option_is_not_an_action() {
        let mut d = Dropdown::new(3, 1);
        let l = layout();
        d.input(DropdownInput::Activate, &l);
        assert_eq!(d.input(DropdownInput::Activate, &l), None);
        assert!(!d.is_open());
    }

    #[test]
    fn back_closes_without_change() {
        let mut d = Dropdown::new(3, 0);
        let l = layout();
        d.input(DropdownInput::Activate, &l);
        d.input(DropdownInput::Down, &l);
        assert_eq!(d.input(DropdownInput::Back, &l), None);
        assert!(!d.is_open());
        assert_eq!((d.selected(), d.highlight()), (0, 0));
    }

    #[test]
    fn arrows_change_the_selection_directly_while_closed() {
        let mut d = Dropdown::new(3, 0);
        let l = layout();
        assert_eq!(d.input(DropdownInput::Up, &l), None);
        assert_eq!(
            d.input(DropdownInput::Down, &l),
            Some(DropdownAction::Selected(1))
        );
        d.input(DropdownInput::Down, &l);
        assert_eq!(d.input(DropdownInput::Down, &l), None);
        assert_eq!(d.selected(), 2);
    }

    #[test]
    fn pointer_opens_hovers_and_picks() {
        let mut d = Dropdown::new(3, 0);
        let l = layout();
        let (bx, by) = (BOUNDS.x + 5.0, BOUNDS.y + 5.0);
        assert_eq!(
            d.input(DropdownInput::PointerPress { x: bx, y: by }, &l),
            None
        );
        assert!(d.is_open());
        let (x, y) = centre(1);
        d.input(DropdownInput::PointerMove { x, y }, &l);
        assert_eq!(d.highlight(), 1);
        assert_eq!(
            d.input(DropdownInput::PointerPress { x, y }, &l),
            Some(DropdownAction::Selected(1))
        );
        assert!(!d.is_open());
    }

    #[test]
    fn press_outside_closes_without_change() {
        let mut d = Dropdown::new(3, 0);
        let l = layout();
        d.input(DropdownInput::Activate, &l);
        assert_eq!(
            d.input(DropdownInput::PointerPress { x: 1.0, y: 1.0 }, &l),
            None
        );
        assert!(!d.is_open());
        assert_eq!(d.selected(), 0);
        // Closed: a press outside does not open it, hover does nothing.
        d.input(DropdownInput::PointerPress { x: 1.0, y: 1.0 }, &l);
        let (x, y) = centre(2);
        d.input(DropdownInput::PointerMove { x, y }, &l);
        assert!(!d.is_open());
        assert_eq!(d.highlight(), 0);
    }

    #[test]
    fn press_on_the_box_while_open_closes() {
        let mut d = Dropdown::new(3, 0);
        let l = layout();
        d.input(DropdownInput::Activate, &l);
        let press = DropdownInput::PointerPress {
            x: BOUNDS.x + 5.0,
            y: BOUNDS.y + 5.0,
        };
        assert_eq!(d.input(press, &l), None);
        assert!(!d.is_open());
    }

    #[test]
    fn empty_dropdown_never_opens() {
        let mut d = Dropdown::new(0, 5);
        let l = DropdownLayout::new(BOUNDS, 0, 1.0);
        assert_eq!(d.input(DropdownInput::Activate, &l), None);
        assert!(!d.is_open());
        assert_eq!(d.input(DropdownInput::Down, &l), None);
    }

    #[test]
    fn layout_hit_testing_matches_option_rects() {
        let l = layout();
        for i in 0..3 {
            let (x, y) = centre(i);
            assert_eq!(l.option_at(x, y), Some(i));
        }
        assert_eq!(l.option_at(BOUNDS.x + 5.0, BOUNDS.y + 5.0), None);
        let below = l.option(2);
        assert_eq!(
            l.option_at(below.x + 1.0, below.y + below.height + 1.0),
            None
        );
    }
}

mod keybind_tests {
    use super::*;

    fn layout() -> KeyBindLayout {
        KeyBindLayout::new(BOUNDS, 1.0)
    }

    type Input = KeyBindInput<u32>;

    #[test]
    fn activate_listens_and_capture_binds() {
        let mut k = KeyBind::new();
        let l = layout();
        assert_eq!(
            k.input(Input::Activate, &l),
            Some(KeyBindAction::StartedListening)
        );
        assert!(k.is_listening());
        assert_eq!(k.input(Input::Activate, &l), None);
        assert_eq!(
            k.input(Input::Captured(7), &l),
            Some(KeyBindAction::Bound(7))
        );
        assert!(!k.is_listening());
    }

    #[test]
    fn back_cancels_only_while_listening() {
        let mut k = KeyBind::new();
        let l = layout();
        assert_eq!(k.input(Input::Back, &l), None);
        k.input(Input::Activate, &l);
        assert_eq!(k.input(Input::Back, &l), Some(KeyBindAction::Cancelled));
        assert!(!k.is_listening());
    }

    #[test]
    fn capture_while_idle_is_ignored() {
        let mut k = KeyBind::new();
        assert_eq!(k.input(Input::Captured(1), &layout()), None);
    }

    #[test]
    fn pointer_starts_inside_and_cancels_outside() {
        let mut k = KeyBind::new();
        let l = layout();
        let outside = Input::PointerPress { x: 1.0, y: 1.0 };
        assert_eq!(k.input(outside, &l), None);
        let inside = Input::PointerPress { x: 120.0, y: 110.0 };
        assert_eq!(k.input(inside, &l), Some(KeyBindAction::StartedListening));
        assert_eq!(k.input(inside, &l), None);
        assert!(k.is_listening());
        assert_eq!(k.input(outside, &l), Some(KeyBindAction::Cancelled));
        assert!(!k.is_listening());
    }

    const LONG: usize = 25;

    fn long() -> DropdownLayout {
        DropdownLayout::new(BOUNDS, LONG, 1.0).within(1000.0)
    }

    #[test]
    fn a_long_list_shows_a_capped_window() {
        let l = long();
        assert_eq!(l.visible(), MAX_VISIBLE_OPTIONS);
        assert_eq!(l.list().height, 40.0 * MAX_VISIBLE_OPTIONS as f32);
        let short = DropdownLayout::new(BOUNDS, 3, 1.0).within(1000.0);
        assert_eq!(short.visible(), 3);
    }

    #[test]
    fn the_list_opens_above_when_there_is_no_room_below() {
        // The box is at y 100..140; a 300 high window has room for 4 below and 2 above.
        let l = DropdownLayout::new(BOUNDS, LONG, 1.0).within(300.0);
        assert_eq!((l.visible(), l.list().y), (4, 140.0));
        // A box near the bottom: more room above.
        let low = Rect { y: 600.0, ..BOUNDS };
        let l = DropdownLayout::new(low, LONG, 1.0).within(700.0);
        assert_eq!(l.visible(), 10);
        assert_eq!(l.list().y, 200.0);
        assert!(l.list().y + l.list().height <= low.y);
        // Neither side fits everything: the larger side, shortened, inside the window.
        let l = DropdownLayout::new(low, LONG, 1.0).within(650.0);
        assert_eq!(l.visible(), 10);
        let l = DropdownLayout::new(Rect { y: 200.0, ..BOUNDS }, LONG, 1.0).within(400.0);
        assert!(l.list().y >= 0.0 && l.list().y + l.list().height <= 400.0);
    }

    #[test]
    fn opening_scrolls_the_selection_into_view() {
        let l = long();
        let mut d = Dropdown::new(LONG, 20);
        d.input(DropdownInput::Activate, &l);
        assert_eq!(d.scroll(), 20 + 1 - MAX_VISIBLE_OPTIONS);
        let mut d = Dropdown::new(LONG, 3);
        d.input(DropdownInput::Activate, &l);
        assert_eq!(d.scroll(), 0);
    }

    #[test]
    fn arrows_scroll_to_keep_the_highlight_visible() {
        let l = long();
        let mut d = Dropdown::new(LONG, 0);
        d.input(DropdownInput::Activate, &l);
        for _ in 0..12 {
            d.input(DropdownInput::Down, &l);
        }
        assert_eq!(d.highlight(), 12);
        assert_eq!(d.scroll(), 3);
        for _ in 0..12 {
            d.input(DropdownInput::Up, &l);
        }
        assert_eq!((d.highlight(), d.scroll()), (0, 0));
    }

    #[test]
    fn the_wheel_scrolls_within_bounds_and_only_while_open() {
        let l = long();
        let mut d = Dropdown::new(LONG, 0);
        d.input(DropdownInput::Scroll { lines: 3.0 }, &l);
        assert_eq!(d.scroll(), 0);
        d.input(DropdownInput::Activate, &l);
        d.input(DropdownInput::Scroll { lines: 3.0 }, &l);
        assert_eq!(d.scroll(), 3);
        d.input(DropdownInput::Scroll { lines: 0.1 }, &l);
        assert_eq!(d.scroll(), 4);
        d.input(DropdownInput::Scroll { lines: 100.0 }, &l);
        assert_eq!(d.scroll(), LONG - MAX_VISIBLE_OPTIONS);
        d.input(DropdownInput::Scroll { lines: -100.0 }, &l);
        assert_eq!(d.scroll(), 0);
        // The highlight and selection did not move.
        assert_eq!((d.highlight(), d.selected()), (0, 0));
    }

    #[test]
    fn hit_testing_accounts_for_the_scroll_offset() {
        let l = long().scrolled(5);
        let first = l.option(5);
        assert_eq!(first.y, BOUNDS.y + BOUNDS.height);
        let [x, y] = first.centre();
        assert_eq!(l.option_at(x, y), Some(5));
        let [x, y] = l.option(14).centre();
        assert_eq!(l.option_at(x, y), Some(14));
        // Pressing picks the option under the pointer, not the slot.
        let mut d = Dropdown::new(LONG, 0);
        d.input(DropdownInput::Activate, &long());
        d.input(DropdownInput::Scroll { lines: 5.0 }, &long());
        let [x, y] = long().scrolled(5).option(7).centre();
        assert_eq!(
            d.input(DropdownInput::PointerPress { x, y }, &long()),
            Some(DropdownAction::Selected(7))
        );
    }
}

mod control_tests {
    use super::*;
    use crate::theme::Animations;

    const MS: u64 = 1_000_000;

    fn press(x: f32, y: f32) -> ButtonInput {
        ButtonInput::PointerPress { x, y }
    }

    fn release(x: f32, y: f32) -> ButtonInput {
        ButtonInput::PointerRelease { x, y }
    }

    fn button_layout() -> ButtonLayout {
        ButtonLayout::new(BOUNDS, 1.0)
    }

    #[test]
    fn a_button_acts_on_release_inside_only() {
        let mut b = Button::new(ButtonKind::Normal);
        let l = button_layout();
        assert_eq!(b.input(press(120.0, 110.0), &l, 0), None);
        assert!(b.is_pressed());
        assert_eq!(
            b.input(release(120.0, 110.0), &l, 0),
            Some(ButtonAction::Pressed)
        );
        assert!(!b.is_pressed());
        // Pressed inside, released outside: nothing.
        b.input(press(120.0, 110.0), &l, 0);
        assert_eq!(b.input(release(1.0, 1.0), &l, 0), None);
        // A release without a press inside: nothing.
        assert_eq!(b.input(release(120.0, 110.0), &l, 0), None);
        // A press outside does not arm it.
        b.input(press(1.0, 1.0), &l, 0);
        assert_eq!(b.input(release(120.0, 110.0), &l, 0), None);
    }

    #[test]
    fn a_button_hovers_and_activates_by_key() {
        let mut b = Button::new(ButtonKind::Primary);
        let l = button_layout();
        b.input(ButtonInput::PointerMove { x: 120.0, y: 110.0 }, &l, 0);
        assert!(b.is_hovered());
        b.input(ButtonInput::PointerMove { x: 0.0, y: 0.0 }, &l, 0);
        assert!(!b.is_hovered());
        assert_eq!(
            b.input(ButtonInput::Activate, &l, 0),
            Some(ButtonAction::Pressed)
        );
        assert_eq!(b.input(ButtonInput::ActivateRelease, &l, 0), None);
    }

    #[test]
    fn a_disabled_button_ignores_input() {
        let mut b = Button::new(ButtonKind::Danger);
        let l = button_layout();
        b.input(ButtonInput::PointerMove { x: 120.0, y: 110.0 }, &l, 0);
        b.set_enabled(false, 0);
        assert!(!b.is_hovered());
        assert_eq!(b.input(ButtonInput::Activate, &l, 0), None);
        b.input(press(120.0, 110.0), &l, 0);
        assert_eq!(b.input(release(120.0, 110.0), &l, 0), None);
        assert!(!b.is_pressed());
    }

    #[test]
    fn button_sizes_follow_the_kind() {
        let theme = theme();
        let at = |b: &Button| ButtonLayout::sized(b, 10.0, 20.0, 80.0, 300.0, &theme, 1.0);
        let normal = at(&Button::new(ButtonKind::Normal));
        assert_eq!(normal.bounds.width, 80.0 + 2.0 * theme.widget_pad);
        assert_eq!(normal.bounds.height, theme.widget_height);
        let full = at(&Button::new(ButtonKind::Primary).full_width());
        assert_eq!(full.bounds.width, 300.0);
        let icon = at(&Button::new(ButtonKind::Icon));
        assert_eq!(icon.bounds.width, icon.bounds.height);
        let link = at(&Button::new(ButtonKind::Link));
        assert_eq!(link.bounds.width, 80.0);
        assert_eq!((normal.bounds.x, normal.bounds.y), (10.0, 20.0));
    }

    #[test]
    fn a_link_tile_behaves_as_a_button() {
        let theme = theme();
        let l = LinkTile::layout(0.0, 0.0, 200.0, &theme, 1.0);
        assert_eq!(l.bounds.height, theme.link_tile_height);
        let mut tile = LinkTile::new();
        tile.input(press(10.0, 10.0), &l, 0);
        assert_eq!(
            tile.input(release(10.0, 10.0), &l, 0),
            Some(ButtonAction::Pressed)
        );
    }

    fn hold_layout() -> HoldLayout {
        HoldLayout {
            bounds: BOUNDS,
            scale: 1.0,
        }
    }

    fn pointer_down() -> HoldInput {
        HoldInput::PointerPress { x: 120.0, y: 110.0 }
    }

    #[test]
    fn a_hold_fills_with_time_and_confirms_once() {
        let theme = theme();
        let l = hold_layout();
        let mut h = HoldConfirm::new(&theme);
        assert_eq!(h.input(pointer_down(), &l, 0), None);
        assert!((h.progress(500 * MS) - 0.5).abs() < 1e-3);
        assert_eq!(h.update(999 * MS), None);
        assert_eq!(h.update(1000 * MS), Some(HoldAction::Confirmed));
        assert_eq!(h.update(1100 * MS), None);
        assert_eq!(h.progress(5000 * MS), 1.0);
        assert_eq!(h.input(HoldInput::PointerRelease, &l, 1200 * MS), None);
    }

    #[test]
    fn a_release_after_the_time_still_confirms() {
        let l = hold_layout();
        let mut h = HoldConfirm::new(&theme());
        h.input(pointer_down(), &l, 0);
        assert_eq!(
            h.input(HoldInput::PointerRelease, &l, 1500 * MS),
            Some(HoldAction::Confirmed)
        );
    }

    #[test]
    fn an_early_release_drains_and_does_not_confirm() {
        let l = hold_layout();
        let theme = theme();
        let mut h = HoldConfirm::new(&theme);
        h.input(pointer_down(), &l, 0);
        assert_eq!(h.input(HoldInput::PointerRelease, &l, 400 * MS), None);
        let at_release = h.progress(400 * MS);
        assert!((at_release - 0.4).abs() < 1e-3);
        let mid = h.progress(400 * MS + Theme::ns(theme.hold_cancel_ms) / 2);
        assert!((mid - 0.2).abs() < 1e-3, "{mid}");
        assert_eq!(h.progress(2000 * MS), 0.0);
        assert_eq!(h.update(5000 * MS), None);
        // A new hold starts from empty and confirms again.
        h.input(pointer_down(), &l, 3000 * MS);
        assert_eq!(h.update(4000 * MS), Some(HoldAction::Confirmed));
    }

    #[test]
    fn leaving_the_control_drops_a_pointer_hold_but_not_a_key_hold() {
        let l = hold_layout();
        let mut h = HoldConfirm::new(&theme());
        h.input(pointer_down(), &l, 0);
        h.input(HoldInput::PointerMove { x: 0.0, y: 0.0 }, &l, 100 * MS);
        assert!(!h.is_held());
        h.input(HoldInput::KeyDown, &l, 200 * MS);
        h.input(HoldInput::PointerMove { x: 0.0, y: 0.0 }, &l, 300 * MS);
        assert!(h.is_held());
        // A key release does not end a pointer hold and vice versa.
        h.input(HoldInput::PointerRelease, &l, 400 * MS);
        assert!(h.is_held());
        h.input(HoldInput::KeyUp, &l, 500 * MS);
        assert!(!h.is_held());
        // A press outside does not start it.
        h.input(HoldInput::PointerPress { x: 0.0, y: 0.0 }, &l, 600 * MS);
        assert!(!h.is_held());
    }

    #[test]
    fn a_hold_keeps_its_time_with_the_animations_off_and_drains_at_once() {
        let off = theme().with_animations(Animations::Off, 1.0);
        let fast = theme().with_animations(Animations::Full, 2.0);
        assert_eq!(off.hold_confirm_ms, theme().hold_confirm_ms);
        assert_eq!(fast.hold_confirm_ms, theme().hold_confirm_ms);
        let l = hold_layout();
        let mut h = HoldConfirm::new(&off);
        h.input(pointer_down(), &l, 0);
        assert!((h.progress(500 * MS) - 0.5).abs() < 1e-3);
        h.input(HoldInput::PointerRelease, &l, 500 * MS);
        assert_eq!(h.progress(501 * MS), 0.0);
        h.input(pointer_down(), &l, 600 * MS);
        assert_eq!(h.update(1600 * MS), Some(HoldAction::Confirmed));
    }

    #[test]
    fn a_hold_button_confirms_by_pointer_and_by_key() {
        let theme = theme();
        let l = button_layout();
        let mut b = Button::new(ButtonKind::Danger).with_hold(&theme);
        b.input(press(120.0, 110.0), &l, 0);
        // Releasing early is no press.
        assert_eq!(b.input(release(120.0, 110.0), &l, 300 * MS), None);
        b.input(press(120.0, 110.0), &l, MS * 1000);
        assert_eq!(b.update(2000 * MS), Some(ButtonAction::Confirmed));
        assert_eq!(b.update(2100 * MS), None);
        b.input(release(120.0, 110.0), &l, 2200 * MS);
        assert_eq!(b.input(ButtonInput::Activate, &l, 3000 * MS), None);
        assert_eq!(
            b.input(ButtonInput::ActivateRelease, &l, 4500 * MS),
            Some(ButtonAction::Confirmed)
        );
    }

    #[test]
    fn disabling_a_hold_button_drops_the_hold() {
        let theme = theme();
        let l = button_layout();
        let mut b = Button::new(ButtonKind::Danger).with_hold(&theme);
        b.input(press(120.0, 110.0), &l, 0);
        b.set_enabled(false, 100 * MS);
        assert!(!b.hold().unwrap().is_held());
        assert_eq!(b.update(5000 * MS), None);
    }

    fn seg_layout(count: usize) -> SegmentedLayout {
        SegmentedLayout::new(BOUNDS, count, &theme(), 1.0)
    }

    #[test]
    fn segments_tile_the_track_and_hit_test() {
        let l = seg_layout(3);
        let (a, b, c) = (l.segment(0), l.segment(1), l.segment(2));
        assert!((a.width - b.width).abs() < 1e-4);
        assert!((a.x + a.width - b.x).abs() < 1e-4);
        assert!((b.x + b.width - c.x).abs() < 1e-4);
        assert!(c.x + c.width <= BOUNDS.x + BOUNDS.width);
        assert_eq!(l.segment_at(b.x + 1.0, b.y + 1.0), Some(1));
        assert_eq!(l.segment_at(c.x + c.width - 0.5, c.y + 1.0), Some(2));
        assert_eq!(l.segment_at(BOUNDS.x + 0.5, BOUNDS.y + 0.5), Some(0));
        assert_eq!(l.segment_at(1.0, 1.0), None);
    }

    #[test]
    fn segment_keys_clamp_at_the_ends_and_activate_wraps() {
        let l = seg_layout(3);
        let mut s = Segmented::new(3, 0);
        assert_eq!(s.input(SegmentedInput::Left, &l), None);
        assert_eq!(
            s.input(SegmentedInput::Right, &l),
            Some(SegmentedAction::Changed(1))
        );
        s.input(SegmentedInput::Right, &l);
        assert_eq!(s.input(SegmentedInput::Right, &l), None);
        assert_eq!(s.selected(), 2);
        assert_eq!(
            s.input(SegmentedInput::Activate, &l),
            Some(SegmentedAction::Changed(0))
        );
    }

    #[test]
    fn a_press_selects_the_segment_under_it() {
        let l = seg_layout(2);
        let mut s = Segmented::new(2, 0);
        let second = l.segment(1);
        let hit = SegmentedInput::PointerPress {
            x: second.x + 5.0,
            y: second.y + 5.0,
        };
        assert_eq!(s.input(hit, &l), Some(SegmentedAction::Changed(1)));
        // The same segment again, and outside: nothing.
        assert_eq!(s.input(hit, &l), None);
        let miss = SegmentedInput::PointerPress { x: 1.0, y: 1.0 };
        assert_eq!(s.input(miss, &l), None);
    }

    #[test]
    fn a_segmented_control_keeps_two_to_four_segments() {
        assert_eq!(Segmented::new(0, 5).count(), 2);
        assert_eq!(Segmented::new(9, 9).count(), MAX_SEGMENTS);
        assert_eq!(Segmented::new(9, 9).selected(), MAX_SEGMENTS - 1);
        assert_eq!(seg_layout(9).count, MAX_SEGMENTS);
    }

    #[test]
    fn the_plate_slides_to_the_new_segment() {
        let l = seg_layout(3);
        let slide = 200 * MS;
        let mut s = Segmented::new(3, 0);
        s.input_at(SegmentedInput::Right, &l, 1000 * MS, slide);
        assert_eq!(s.plate_at(1000 * MS, slide), 0.0);
        let mid = s.plate_at(1100 * MS, slide);
        assert!(mid > 0.0 && mid < 1.0, "{mid}");
        assert_eq!(s.plate_at(1200 * MS, slide), 1.0);
        // An untimed change shows at once.
        s.set(2);
        assert_eq!(s.plate_at(1000 * MS, slide), 2.0);
    }

    #[test]
    fn animations_off_make_the_slides_instant() {
        let off = theme().with_animations(Animations::Off, 1.0);
        let slide = Theme::ns(off.control_slide_ms);
        let l = seg_layout(2);
        let mut s = Segmented::new(2, 0);
        s.input_at(SegmentedInput::Right, &l, 1000 * MS, slide);
        assert_eq!(s.plate_at(1000 * MS + 10_000, slide), 1.0);
        let mut t = Toggle::new(false);
        t.input_at(
            ToggleInput::Activate,
            &ToggleLayout::new(BOUNDS, &off, 1.0),
            1000 * MS,
            slide,
        );
        assert_eq!(t.knob_at(1000 * MS + 10_000, slide), 1.0);
        let mut sl = Slider::new(0.0, 10.0, 1.0, 0.0);
        sl.input_at(
            SliderInput::Increase,
            &SliderLayout::new(BOUNDS, &off, 1.0),
            1000 * MS,
            slide,
        );
        assert_eq!(sl.fill_at(1000 * MS + 10_000, slide), 0.1);
    }

    #[test]
    fn a_toggle_knob_slides_between_the_ends() {
        let theme = theme();
        let slide = Theme::ns(theme.control_slide_ms);
        let l = ToggleLayout::new(BOUNDS, &theme, 1.0);
        let mut t = Toggle::new(false);
        assert_eq!(t.knob_at(0, slide), 0.0);
        t.input_at(ToggleInput::Activate, &l, 1000 * MS, slide);
        let mid = t.knob_at(1000 * MS + slide / 2, slide);
        assert!(mid > 0.0 && mid < 1.0, "{mid}");
        assert_eq!(t.knob_at(1000 * MS + slide, slide), 1.0);
        // Flipped back half way: starts from where the knob is.
        t.input_at(ToggleInput::Activate, &l, 1000 * MS + slide / 2, slide);
        assert!((t.knob_at(1000 * MS + slide / 2, slide) - mid).abs() < 1e-4);
        assert_eq!(t.knob_at(5000 * MS, slide), 0.0);
        // Untimed input and set show settled.
        t.input(ToggleInput::Activate, &l);
        assert_eq!(t.knob_at(5000 * MS, slide), 1.0);
        t.set(false);
        assert_eq!(t.knob_at(5000 * MS, slide), 0.0);
    }

    #[test]
    fn a_slider_fill_eases_for_keys_and_follows_the_pointer() {
        let theme = theme();
        let slide = Theme::ns(theme.control_slide_ms);
        let l = SliderLayout::new(BOUNDS, &theme, 1.0);
        let mut s = Slider::new(0.0, 10.0, 1.0, 0.0);
        s.input_at(SliderInput::IncreaseCoarse, &l, 1000 * MS, slide);
        assert_eq!(s.fraction(), 1.0);
        let mid = s.fill_at(1000 * MS + slide / 2, slide);
        assert!(mid > 0.0 && mid < 1.0, "{mid}");
        assert_eq!(s.fill_at(1000 * MS + slide, slide), 1.0);
        // A press on the track jumps there.
        let x = l.track.x + l.track.width * 0.3;
        s.input_at(
            SliderInput::PointerPress { x, y: 110.0 },
            &l,
            2000 * MS,
            slide,
        );
        assert_eq!(s.fill_at(2000 * MS, slide), s.fraction());
        // `set` shows at once.
        s.set(5.0);
        assert_eq!(s.fill_at(2000 * MS, slide), 0.5);
    }

    fn white() -> slam_render::atlas::AtlasRegion {
        use slam_render::atlas::UvRect;
        slam_render::atlas::AtlasRegion {
            texture: slam_render::textures::TextureId(0),
            origin: slam_render::hal::Origin::new(0, 0),
            size: slam_render::Extent::new(1, 1),
            uv: UvRect::FULL,
        }
    }

    fn count(f: impl FnOnce(&mut slam_render::shape::ShapeBatch)) -> usize {
        let mut shapes = slam_render::shape::ShapeBatch::new();
        f(&mut shapes);
        shapes.vertices().len() / 4
    }

    #[test]
    fn the_dashed_outline_is_short_bars_round_the_rect_within_its_bound() {
        let mut shapes = slam_render::shape::ShapeBatch::new();
        push_dashed_outline(&mut shapes, white(), &BOUNDS, 9.0, 1.5, theme().error);
        let n = shapes.len();
        assert!(n > 20 && n <= DASHED_OUTLINE_MAX, "{n} bars");
        // No bar leaves the rect by more than a pixel, and none is longer than a dash plus
        // its slack.
        for quad in shapes.vertices().as_chunks::<4>().0 {
            for v in quad {
                assert!(
                    v.position[0] > BOUNDS.x - 4.0 && v.position[0] < BOUNDS.x + BOUNDS.width + 4.0
                );
                assert!(
                    v.position[1] > BOUNDS.y - 4.0
                        && v.position[1] < BOUNDS.y + BOUNDS.height + 4.0
                );
            }
        }
    }

    #[test]
    fn the_ring_is_a_smooth_arc_that_grows_with_the_hold() {
        let theme = theme();
        let l = hold_layout();
        let mut h = HoldConfirm::new(&theme);
        h.input(pointer_down(), &l, 0);
        let ring = HoldView::new(theme, HoldShape::Ring);
        let at = |now| count(|s| ring.push(s, &h, &BOUNDS, theme.error, 1.0, now, white(), 1.0));
        // Always the same number of bars: the lit ones just change their colour.
        assert_eq!(at(100 * MS), at(900 * MS));
        const { assert!(RING_SEGMENTS >= 90) };
        let colours = |now: u64| {
            let mut s = slam_render::shape::ShapeBatch::new();
            ring.push(&mut s, &h, &BOUNDS, theme.error, 1.0, now, white(), 1.0);
            s.vertices()
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|q| q[0].colour[3] > 0.9)
                .count()
        };
        assert!(colours(800 * MS) > colours(200 * MS));
    }

    #[test]
    fn the_focus_ring_and_dot_draw_in_the_accent() {
        let theme = theme();
        let mut shapes = slam_render::shape::ShapeBatch::new();
        push_focus_ring(&mut shapes, white(), &BOUNDS, &theme, 1.0, 1.0);
        push_changed_dot(&mut shapes, white(), [10.0, 10.0], &theme, 1.0, 1.0);
        let v = shapes.vertices();
        assert_eq!(v.len(), 8);
        let accent = [
            theme.control_accent.r,
            theme.control_accent.g,
            theme.control_accent.b,
        ];
        assert_eq!(v[0].colour[..3], accent);
        assert_eq!(v[4].colour[..3], accent);
        // The ring lies outside the control.
        assert!(v[0].position[0] < BOUNDS.x && v[0].position[1] < BOUNDS.y);
    }

    #[test]
    fn a_hold_draws_a_bar_and_a_ring() {
        let theme = theme();
        let l = hold_layout();
        let mut h = HoldConfirm::new(&theme);
        h.input(pointer_down(), &l, 0);
        let bar = HoldView::new(theme, HoldShape::Bar);
        let ring = HoldView::new(theme, HoldShape::Ring);
        let colour = theme.error;
        let bar_shapes = |now| count(|s| bar.push(s, &h, &BOUNDS, colour, 1.0, now, white(), 1.0));
        assert_eq!(bar_shapes(0), 0);
        assert_eq!(bar_shapes(500 * MS), 1);
        let ring_shapes = count(|s| ring.push(s, &h, &BOUNDS, colour, 1.0, 500 * MS, white(), 1.0));
        assert_eq!(ring_shapes, RING_SEGMENTS + 2);
        // At rest the ring is not drawn.
        let idle = HoldConfirm::new(&theme);
        assert_eq!(
            count(|s| ring.push(s, &idle, &BOUNDS, colour, 1.0, 0, white(), 1.0)),
            0
        );
    }
}

mod second_pass_tests {
    use super::*;
    use crate::theme::Animations;
    use std::sync::Arc;

    const MS: u64 = 1_000_000;

    fn field_layout() -> TextFieldLayout {
        TextFieldLayout::new(BOUNDS, true, &theme(), 1.0)
    }

    fn focused() -> TextField {
        let mut f = TextField::new();
        f.set_focused(true);
        f
    }

    #[test]
    fn typing_erasing_and_clearing_report_changes() {
        let l = field_layout();
        let mut f = focused();
        for c in "hit me".chars() {
            assert_eq!(
                f.input(TextFieldInput::Type(c), &l),
                Some(TextFieldAction::Changed)
            );
        }
        assert_eq!(f.text(), "hit me");
        assert_eq!(
            f.input(TextFieldInput::Erase, &l),
            Some(TextFieldAction::Changed)
        );
        assert_eq!(f.text(), "hit m");
        assert_eq!(
            f.input(TextFieldInput::EraseWord, &l),
            Some(TextFieldAction::Changed)
        );
        assert_eq!(f.text(), "hit ");
        f.input(TextFieldInput::EraseWord, &l);
        assert_eq!(f.text(), "");
        assert_eq!(f.input(TextFieldInput::Erase, &l), None);
        assert_eq!(f.input(TextFieldInput::Clear, &l), None);
        f.set_text("abc");
        assert_eq!(
            f.input(TextFieldInput::Clear, &l),
            Some(TextFieldAction::Changed)
        );
        assert!(f.is_empty());
    }

    #[test]
    fn control_characters_are_ignored_and_the_capacity_is_a_limit() {
        let l = field_layout();
        let mut f = focused();
        assert_eq!(f.input(TextFieldInput::Type('\n'), &l), None);
        assert_eq!(f.input(TextFieldInput::Type('\u{8}'), &l), None);
        assert!(f.is_empty());
        for _ in 0..crate::song_select::filter::QUERY_CAPACITY {
            f.input(TextFieldInput::Type('x'), &l);
        }
        assert_eq!(f.text().len(), crate::song_select::filter::QUERY_CAPACITY);
        assert_eq!(f.input(TextFieldInput::Type('y'), &l), None);
        // Multi-byte text is not split.
        let mut g = TextField::new().with_text(&"ж".repeat(200));
        assert!(g.text().chars().all(|c| c == 'ж'));
        g.set_focused(true);
        assert_eq!(g.input(TextFieldInput::Type('x'), &l), None);
    }

    #[test]
    fn the_pointer_focuses_and_blurs_and_keys_need_focus() {
        let l = field_layout();
        let mut f = TextField::new();
        assert_eq!(f.input(TextFieldInput::Type('a'), &l), None);
        assert!(f.is_empty());
        f.input(TextFieldInput::PointerPress { x: 150.0, y: 110.0 }, &l);
        assert!(f.is_focused());
        f.input(TextFieldInput::Type('a'), &l);
        f.input(TextFieldInput::PointerPress { x: 1.0, y: 1.0 }, &l);
        assert!(!f.is_focused());
        // Activate focuses an unfocused field, then submits.
        assert_eq!(f.input(TextFieldInput::Activate, &l), None);
        assert!(f.is_focused());
        assert_eq!(
            f.input(TextFieldInput::Activate, &l),
            Some(TextFieldAction::Submitted)
        );
        f.input(TextFieldInput::Back, &l);
        assert!(!f.is_focused());
    }

    #[test]
    fn the_layout_puts_the_error_under_the_field_and_the_text_after_the_icon() {
        let l = field_layout();
        assert!(l.error.y >= BOUNDS.y + BOUNDS.height);
        assert!(l.text.x >= l.icon.x + l.icon.width);
        let plain = TextFieldLayout::new(BOUNDS, false, &theme(), 1.0);
        assert!(plain.text.x < l.text.x);
        assert!(plain.text.x + plain.text.width <= BOUNDS.x + BOUNDS.width);
        let mut f = TextField::new();
        f.set_error(true);
        assert!(f.is_error());
    }

    fn tip_layout() -> TooltipLayout {
        TooltipLayout::new(
            200.0,
            100.0,
            [150.0, 60.0],
            &Rect {
                x: 0.0,
                y: 0.0,
                width: 800.0,
                height: 600.0,
            },
            &theme(),
            1.0,
        )
    }

    fn on_mark(l: &TooltipLayout) -> (f32, f32) {
        (l.mark.x + 2.0, l.mark.y + 2.0)
    }

    #[test]
    fn a_tooltip_opens_after_the_delay_and_closes_on_leave() {
        let theme = theme();
        let l = tip_layout();
        let mut t = Tooltip::new(&theme);
        let (x, y) = on_mark(&l);
        t.input(TooltipInput::PointerMove { x, y }, &l, 0);
        t.update(399 * MS);
        assert!(!t.is_open());
        t.update(400 * MS);
        assert!(t.is_open() && !t.is_pinned());
        t.input(TooltipInput::PointerMove { x: 0.0, y: 0.0 }, &l, 1000 * MS);
        assert!(!t.is_open());
        // The fade is in progress, then done.
        assert_eq!(t.fade_at(1000 * MS), 1.0);
        let mid = t.fade_at(1000 * MS + Theme::ns(theme.tooltip_fade_ms) / 2);
        assert!(mid > 0.0 && mid < 1.0, "{mid}");
        assert_eq!(t.fade_at(10_000 * MS), 0.0);
    }

    #[test]
    fn the_hover_delay_ignores_the_animation_setting() {
        let off = theme().with_animations(Animations::Off, 1.0);
        assert_eq!(off.tooltip_delay_ms, theme().tooltip_delay_ms);
        assert!(off.tooltip_fade_ms < 1.0);
    }

    #[test]
    fn a_press_toggles_the_popup_and_it_survives_leaving() {
        let l = tip_layout();
        let mut t = Tooltip::new(&theme());
        let (x, y) = on_mark(&l);
        t.input(TooltipInput::PointerPress { x, y }, &l, 0);
        assert!(t.is_open() && t.is_pinned());
        t.input(TooltipInput::PointerMove { x: 0.0, y: 0.0 }, &l, MS);
        assert!(t.is_open());
        // Moving back and pressing again closes it, and hovering does not reopen it.
        t.input(TooltipInput::PointerMove { x, y }, &l, 2 * MS);
        t.input(TooltipInput::PointerPress { x, y }, &l, 3 * MS);
        assert!(!t.is_open());
        t.update(5000 * MS);
        assert!(!t.is_open());
        // A press elsewhere closes a pinned one; Back too.
        t.input(TooltipInput::Activate, &l, 6000 * MS);
        assert!(t.is_open());
        t.input(
            TooltipInput::PointerPress { x: 700.0, y: 500.0 },
            &l,
            6001 * MS,
        );
        assert!(!t.is_open());
        t.input(TooltipInput::Activate, &l, 7000 * MS);
        t.input(TooltipInput::Back, &l, 7001 * MS);
        assert!(!t.is_open());
    }

    #[test]
    fn the_popup_flips_and_shifts_to_stay_on_screen() {
        let theme = theme();
        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        let size = [150.0, 60.0];
        let below = TooltipLayout::new(300.0, 100.0, size, &screen, &theme, 1.0);
        assert!(below.popup.y > below.mark.y);
        let flipped = TooltipLayout::new(300.0, 580.0, size, &screen, &theme, 1.0);
        assert!(flipped.popup.y + flipped.popup.height <= flipped.mark.y);
        let left = TooltipLayout::new(2.0, 100.0, size, &screen, &theme, 1.0);
        assert_eq!(left.popup.x, 0.0);
        let right = TooltipLayout::new(795.0, 100.0, size, &screen, &theme, 1.0);
        assert_eq!(right.popup.x + right.popup.width, 800.0);
        for l in [below, flipped, left, right] {
            assert!(l.popup.y >= 0.0 && l.popup.y + l.popup.height <= 600.0);
        }
    }

    fn view_parts() -> Arc<slam_text::FontRegistry> {
        Arc::new(slam_text::FontRegistry::with_builtin())
    }

    #[test]
    fn badges_are_uppercase_and_coloured_by_kind() {
        let theme = theme();
        let mut restart = BadgeView::new(view_parts(), theme, BadgeKind::Restart, "Restart");
        assert_eq!(restart.text(), "RESTART");
        let mut long = BadgeView::new(view_parts(), theme, BadgeKind::Experimental, "Experimental");
        let (a, b) = (restart.size(1.0), long.size(1.0));
        assert!(b[0] > a[0]);
        assert_eq!(a[1], b[1]);
        assert!(restart.size(2.0)[0] > a[0] * 1.5);
        assert_eq!(BadgeKind::Restart.colour(&theme), theme.warning);
        assert_eq!(BadgeKind::Experimental.colour(&theme), theme.info);
        assert_eq!(BadgeKind::Recommended.colour(&theme), theme.success);
        assert_eq!(BadgeKind::Unsupported.colour(&theme), theme.error);
        assert_eq!(BadgeKind::New.colour(&theme), theme.primary_light);
    }

    #[test]
    fn a_value_line_reformats_only_when_the_value_changes() {
        let mut v = ValueLineView::new(view_parts(), theme(), "\u{2248} ", " ms latency");
        assert!(v.set_value("12.3"));
        assert_eq!(v.text(), "\u{2248} 12.3 ms latency");
        assert!(!v.set_value("12.3"));
        assert!(v.set_value("8"));
        assert_eq!(v.text(), "\u{2248} 8 ms latency");
    }

    #[test]
    fn a_reset_eases_to_the_default_or_jumps_with_the_animations_off() {
        let full = theme();
        let off = theme().with_animations(Animations::Off, 1.0);
        let slide = Theme::ns(full.control_slide_ms);
        let mut s = Slider::new(0.0, 10.0, 1.0, 8.0);
        s.set_at(2.0, 1000 * MS, slide);
        assert_eq!(s.value(), 2.0);
        assert_eq!(s.fill_at(1000 * MS, slide), 0.8);
        let mid = s.fill_at(1000 * MS + slide / 2, slide);
        assert!(mid < 0.8 && mid > 0.2, "{mid}");
        assert!((s.fill_at(1000 * MS + slide, slide) - 0.2).abs() < 1e-6);
        let instant = Theme::ns(off.control_slide_ms);
        s.set_at(9.0, 2000 * MS, instant);
        assert!((s.fill_at(2000 * MS + 10_000, instant) - 0.9).abs() < 1e-6);
        let mut t = Toggle::new(true);
        t.set_at(false, 1000 * MS, slide);
        assert!(!t.value());
        assert_eq!(t.knob_at(1000 * MS, slide), 1.0);
        assert_eq!(t.knob_at(1000 * MS + slide, slide), 0.0);
        t.set_at(true, 3000 * MS, instant);
        assert_eq!(t.knob_at(3000 * MS + 10_000, instant), 1.0);
    }

    #[test]
    fn the_reset_button_holds_to_confirm() {
        let theme = theme();
        let b = Button::reset(&theme);
        assert_eq!(b.kind(), ButtonKind::Icon);
        assert!(b.hold().is_some());
    }

    fn white_region() -> slam_render::atlas::AtlasRegion {
        slam_render::atlas::AtlasRegion {
            texture: slam_render::textures::TextureId(0),
            origin: slam_render::hal::Origin::new(0, 0),
            size: slam_render::Extent::new(1, 1),
            uv: slam_render::atlas::UvRect::FULL,
        }
    }

    /// The widest quad of the batch's last `n` shapes.
    fn last_width(shapes: &slam_render::shape::ShapeBatch) -> f32 {
        let quad = shapes.vertices().as_chunks::<4>().0.last().unwrap();
        quad[2].position[0] - quad[0].position[0]
    }

    #[test]
    fn the_toggle_knob_stretches_on_its_way_and_is_whole_at_the_ends() {
        let theme = theme();
        let view = ToggleView::new(theme);
        let layout = ToggleLayout::new(
            Rect {
                x: 0.0,
                y: 0.0,
                width: 300.0,
                height: 40.0,
            },
            &theme,
            1.0,
        );
        let slide = Theme::ns(theme.toggle_ms);
        let mut t = Toggle::new(false);
        t.set_at(true, 1000 * MS, slide);
        let knob_at = |now| {
            let mut shapes = slam_render::shape::ShapeBatch::new();
            view.push_at(&mut shapes, &t, &layout, 1.0, white_region(), now);
            last_width(&shapes)
        };
        let (start, mid, end) = (
            knob_at(1000 * MS),
            knob_at(1000 * MS + slide / 2),
            knob_at(1000 * MS + slide),
        );
        assert!(mid > start * 1.1, "{start} {mid}");
        assert!((start - end).abs() < 0.01);
        // 150 ms by default, and reduced animations do not stretch.
        assert_eq!(theme.toggle_ms, 150.0);
        let reduced = theme.with_animations(Animations::Reduced, 1.0);
        assert_eq!(reduced.toggle_stretch, 0.0);
    }

    #[test]
    fn the_segmented_labels_cross_fade_with_the_plate() {
        use super::super::segmented::label_lit;
        // The plate on the first segment lights it alone.
        assert_eq!((label_lit(0.0, 0), label_lit(0.0, 1)), (1.0, 0.0));
        // Half-way each is half lit; the sum of the two stays whole.
        assert_eq!((label_lit(0.5, 0), label_lit(0.5, 1)), (0.5, 0.5));
        let (a, b) = (label_lit(0.25, 0), label_lit(0.25, 1));
        assert!(a > b && (a + b - 1.0).abs() < 1e-6);
        // Segments the plate is not near stay dim.
        assert_eq!(label_lit(0.0, 2), 0.0);
        // And the plate's slide takes the control token's time.
        let theme = theme();
        let slide = Theme::ns(theme.control_slide_ms);
        let layout = SegmentedLayout::new(
            Rect {
                x: 0.0,
                y: 0.0,
                width: 300.0,
                height: 40.0,
            },
            2,
            &theme,
            1.0,
        );
        let mut s = Segmented::new(2, 0);
        s.input_at(SegmentedInput::Right, &layout, 1000 * MS, slide);
        let mid = s.plate_at(1000 * MS + slide / 2, slide);
        assert!(mid > 0.0 && mid < 1.0);
        assert_eq!(s.plate_at(1000 * MS + slide, slide), 1.0);
        assert_eq!(theme.control_slide_ms, 180.0);
    }

    #[test]
    fn a_grabbed_slider_adds_only_a_ring_and_a_released_one_pops_its_chip() {
        let registry = Arc::new(slam_text::FontRegistry::with_builtin());
        let theme = theme();
        let mut view = SliderView::new(registry, theme, 0, "%");
        let layout = SliderLayout::new(
            Rect {
                x: 0.0,
                y: 0.0,
                width: 400.0,
                height: 40.0,
            },
            &theme,
            1.0,
        );
        let mut slider = Slider::new(0.0, 100.0, 1.0, 40.0);
        let shapes_at = |slider: &Slider, now: u64, view: &mut SliderView| {
            let mut shapes = slam_render::shape::ShapeBatch::new();
            let mut text = slam_render::sprite::SpriteBatch::new();
            let mut glyphs = slam_text::glyph_atlas(
                Arc::new(slam_text::FontRegistry::with_builtin()),
                &slam_text::GlyphAtlasConfig::new(slam_render::Limits {
                    max_texture_size: 4096,
                    max_uniform_block_size: 16384,
                    max_uniform_buffer_slots: 12,
                    max_texture_slots: 16,
                }),
            )
            .unwrap();
            view.push(
                &mut shapes,
                &mut text,
                &mut glyphs,
                slider,
                &layout,
                1.0,
                white_region(),
                now,
            );
            (shapes.len(), text.len())
        };
        let idle = shapes_at(&slider, 1000 * MS, &mut view);
        slider.input(SliderInput::PointerPress { x: 100.0, y: 20.0 }, &layout);
        assert!(slider.is_dragging());
        shapes_at(&slider, 1100 * MS, &mut view);
        let grabbed = shapes_at(&slider, 1400 * MS, &mut view);
        assert_eq!(grabbed.0, idle.0 + 1, "only the ring is added");
        slider.input(SliderInput::PointerRelease, &layout);
        shapes_at(&slider, 1500 * MS, &mut view);
        // On release, the ring fades away and the chip lights after its delay.
        let chip_before = view.chip_lit(1500 * MS + 40 * MS);
        let chip_lit = view.chip_lit(1500 * MS + 90 * MS);
        let chip_settled = view.chip_lit(1500 * MS + 600 * MS);
        assert_eq!(chip_before, 0.0, "after its delay only");
        assert!(chip_lit > 0.8, "{chip_lit}");
        assert_eq!(chip_settled, 0.0);
    }
}

#[test]
fn the_arrows_and_the_wheel_step_a_value_being_typed() {
    let mut s = Slider::new(0.0, 100.0, 5.0, 50.0);
    let layout = SliderLayout::new(BOUNDS, &theme(), 1.0);
    // Not while nothing is typed.
    assert_eq!(s.input(SliderInput::EditStep { up: true }, &layout), None);
    s.begin_edit();
    assert_eq!(
        s.input(SliderInput::EditStep { up: true }, &layout),
        Some(SliderAction::Changed(55.0))
    );
    assert_eq!(s.edit_text(), Some("55"));
    // It goes on from the number typed so far, and the next digit replaces the text.
    s.input(SliderInput::Type('2'), &layout);
    s.input(SliderInput::Type('0'), &layout);
    assert_eq!(
        s.input(SliderInput::EditStep { up: false }, &layout),
        Some(SliderAction::Changed(15.0))
    );
    assert!(s.is_editing());
    // At the end of the range there is nothing to change.
    s.input(SliderInput::Type('0'), &layout);
    s.input(SliderInput::EditStep { up: false }, &layout);
    assert_eq!(s.value(), 0.0);
    assert_eq!(s.input(SliderInput::EditStep { up: false }, &layout), None);
}
