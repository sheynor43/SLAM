use super::*;
use crate::widgets::{Slider, Toggle};

const MS: u64 = 1_000_000;

fn rows() -> [QuickRow; 3] {
    [
        QuickRow {
            row: 40,
            group: QuickGroup::Visual,
            widget: RowWidget::Slider(Slider::new(0.0, 100.0, 1.0, 50.0)),
        },
        QuickRow {
            row: 41,
            group: QuickGroup::Visual,
            widget: RowWidget::Toggle(Toggle::new(true)),
        },
        QuickRow {
            row: 50,
            group: QuickGroup::Input,
            widget: RowWidget::Toggle(Toggle::new(false)),
        },
    ]
}

fn layout() -> LoaderLayout {
    LoaderLayout::new(1920.0, 1080.0, &Theme::default(), &rows(), [false; 4])
}

fn centre(rect: Rect) -> [f32; 2] {
    rect.centre()
}

fn open() -> PlayerLoader {
    PlayerLoader::new(&rows(), [false; 4], 0)
}

#[test]
fn the_column_is_at_the_top_right_with_groups_in_order_and_empty_ones_skipped() {
    let l = layout();
    let column = l.column();
    assert!(column.x > 1920.0 * 0.75, "{column:?}");
    assert!(column.x + column.width <= 1920.0);
    assert!(column.y < 1080.0 * 0.05, "at the top: {column:?}");
    // Visual above input, audio (empty) has no plate.
    assert!(l.groups[0].height > 0.0);
    assert_eq!(l.groups[1].height, 0.0);
    assert!(l.groups[3].y > l.groups[0].y + l.groups[0].height);
    // Rows inside their groups, one under another; a slider's row is taller.
    assert!(l.slots[1].y >= l.slots[0].y + l.slots[0].height);
    assert!(l.slots[0].height > l.slots[1].height);
    assert!(l.groups[3].contains(centre(l.slots[2])[0], centre(l.slots[2])[1]));
    // The card is centred across the window, the back button at the bottom left.
    let [cx, _] = l.card_centre();
    assert!((cx - 960.0).abs() < 1e-3);
    assert!(l.back().x < 100.0 && l.back().y > 950.0, "{:?}", l.back());
}

#[test]
fn a_slider_shows_its_value_beside_its_track_under_its_name() {
    let l = layout();
    let row = l.row(0);
    let slider = row.slider(0, crate::settings_screen::Grow::default());
    let name = row.label(0);
    assert!(
        slider.track.y > name.y + name.height - 1e-3,
        "the track is under the name"
    );
    // As in the settings list: the value's chip right of the track, on its line.
    assert!(
        slider.value.x > slider.track.x + slider.track.width,
        "{slider:?}"
    );
    let track_middle = slider.track.y + slider.track.height / 2.0;
    let value_middle = slider.value.y + slider.value.height / 2.0;
    assert!((track_middle - value_middle).abs() < 1e-3, "{slider:?}");
    assert!(slider.value.x + slider.value.width <= l.slots[0].x + l.slots[0].width + 1e-3);
    assert!(slider.track.width > l.slots[0].width * 0.5, "{slider:?}");
    // A toggle's row is a single line: name left, switch right.
    let toggle = l.row(1);
    assert!(toggle.label(0).width < l.slots[1].width);
}

#[test]
fn a_folded_group_is_its_header_alone() {
    let open = layout();
    let folded = LoaderLayout::new(
        1920.0,
        1080.0,
        &Theme::default(),
        &rows(),
        [true, false, false, false],
    );
    assert!(folded.groups[0].height < open.groups[0].height);
    assert_eq!(folded.slots[0].height, 0.0);
    assert_eq!(folded.slots[1].height, 0.0);
    // The input group moves up under it.
    assert!(folded.groups[3].y < open.groups[3].y);
    // Its header stays where it was.
    assert_eq!(
        folded.header(QuickGroup::Visual),
        open.header(QuickGroup::Visual)
    );
}

#[test]
fn a_press_on_a_header_folds_and_unfolds_its_group() {
    let mut s = open();
    let l = s.layout(1920.0, 1080.0, &Theme::default());
    let [x, y] = l.header(QuickGroup::Visual).centre();
    assert_eq!(
        s.press(x, y, &l),
        Some(LoaderEvent::Folded {
            collapsed: [true, false, false, false]
        })
    );
    assert_eq!(s.collapsed(), [true, false, false, false]);
    // Once folded its rows are gone from the layout.
    s.advance(1000 * MS, &Theme::default());
    let folded = s.layout(1920.0, 1080.0, &Theme::default());
    assert_eq!(folded.slots[1].height, 0.0);
    assert_eq!(
        s.press(x, y, &folded),
        Some(LoaderEvent::Folded {
            collapsed: [false; 4]
        })
    );
}

#[test]
fn input_is_folded_by_default() {
    assert_eq!(DEFAULT_COLLAPSED, [false, false, false, true]);
}

#[test]
fn play_waits_for_the_delay_and_the_preparation() {
    let theme = Theme::default();
    let delay = (theme.loader_push_delay_ms as u64) * MS;
    let mut s = open();
    assert!(!s.may_leave(delay, &theme), "not prepared");
    s.set_prepared(true, 0);
    assert!(!s.may_leave(delay - MS, &theme), "too soon");
    assert!(s.may_leave(delay, &theme));
    s.leave(delay);
    assert!(!s.may_leave(delay + MS, &theme), "already going");
    let out = (theme.loader_out_ms as u64) * MS;
    assert!(!s.gone(delay + out - MS, &theme));
    assert!(s.gone(delay + out, &theme));
}

#[test]
fn without_effects_the_screen_goes_at_once() {
    let theme = Theme {
        effects: false,
        ..Theme::default()
    };
    let mut s = open();
    s.leave(5);
    assert!(s.gone(5, &theme));
}

#[test]
fn the_pointer_on_the_quick_settings_holds_play_back() {
    let theme = Theme::default();
    let l = layout();
    let mut s = open();
    s.set_prepared(true, 0);
    let [x, y] = centre(l.slots[1]);
    s.pointer(x, y, &l);
    assert!(s.holds());
    assert!(!s.may_leave(10_000 * MS, &theme));
    assert!(s.frame().held);
    assert!(s.frame().over_column);
    s.pointer(100.0, 600.0, &l);
    assert!(!s.holds());
    assert!(s.may_leave(10_000 * MS, &theme));
    // Under the column, at the right edge, the pointer holds nothing.
    s.pointer(1919.0, 1000.0, &l);
    assert!(!s.holds());
}

#[test]
fn a_press_on_a_toggle_changes_its_settings_row() {
    let l = layout();
    let mut s = open();
    let toggle = l.row(1).widget(0);
    let [x, y] = toggle.centre();
    s.pointer(x, y, &l);
    let event = s.press(x, y, &l);
    assert_eq!(
        event,
        Some(LoaderEvent::Changed {
            row: 41,
            value: RowValue::Toggle(false),
        })
    );
    // Elsewhere a press is not the screen's.
    assert_eq!(s.press(600.0, 600.0, &l), None);
}

#[test]
fn dragging_a_slider_follows_its_track_under_the_name() {
    let l = layout();
    let mut s = open();
    let track = l
        .row(0)
        .slider(0, crate::settings_screen::Grow::default())
        .track;
    let y = track.y + track.height / 2.0;
    let event = s.press(track.x + track.width, y, &l);
    assert_eq!(
        event,
        Some(LoaderEvent::Changed {
            row: 40,
            value: RowValue::Slider(100.0),
        })
    );
}

#[test]
fn arrows_step_the_slider_under_the_pointer() {
    let l = layout();
    let mut s = open();
    assert_eq!(
        s.key(SettingsInput::Right, &l),
        None,
        "nothing under the pointer"
    );
    let [x, y] = centre(l.slots[0]);
    s.pointer(x, y, &l);
    assert_eq!(
        s.key(SettingsInput::Right, &l),
        Some(LoaderEvent::Changed {
            row: 40,
            value: RowValue::Slider(51.0),
        })
    );
    assert_eq!(
        s.key(SettingsInput::Left, &l),
        Some(LoaderEvent::Changed {
            row: 40,
            value: RowValue::Slider(50.0),
        })
    );
}

#[test]
fn back_and_the_back_button_leave_and_only_they_are_taken_once_it_goes() {
    let l = layout();
    let mut s = open();
    assert_eq!(s.key(SettingsInput::Back, &l), Some(LoaderEvent::Back));
    let [bx, by] = l.back().centre();
    s.pointer(bx, by, &l);
    assert!(s.frame().back_hover);
    assert_eq!(s.press(bx, by, &l), Some(LoaderEvent::Back));
    s.leave(1);
    let [x, y] = centre(l.slots[1]);
    assert_eq!(s.press(x, y, &l), None);
    assert_eq!(s.key(SettingsInput::Right, &l), None);
    // Until the play is there, it can still be called off.
    assert_eq!(s.key(SettingsInput::Back, &l), Some(LoaderEvent::Back));
    assert_eq!(s.press(bx, by, &l), Some(LoaderEvent::Back));
}

#[test]
fn rows_past_the_limit_are_dropped() {
    let many = [rows()[1]; MAX_QUICK_ROWS + 3];
    let s = PlayerLoader::new(&many, [false; 4], 0);
    assert_eq!(s.rows().count(), MAX_QUICK_ROWS);
    assert_eq!(s.frame().count, MAX_QUICK_ROWS);
}

#[test]
fn the_logo_stands_over_the_card_and_small_in_the_middle_without_it() {
    let theme = Theme::default();
    let l = layout();
    let logo = l.logo_place();
    assert!((logo.centre[0] - 960.0).abs() < 1e-3);
    assert!(
        logo.centre[1] < 540.0 - logo.size / 2.0,
        "above the middle: {logo:?}"
    );
    assert!(l.card_top() > logo.centre[1] + logo.size / 2.0);
    let direct = PlayerLoader::direct(0.5, 0).layout(1920.0, 1080.0, &theme);
    let small = direct.logo_place();
    assert_eq!(small.centre, [960.0, 540.0]);
    assert!(small.size < logo.size);
    assert_eq!(direct.column().width, 0.0, "no quick settings");
}

#[test]
fn without_the_screen_play_starts_as_soon_as_it_is_prepared() {
    let theme = Theme::default();
    let mut s = PlayerLoader::direct(0.4, 0);
    assert!(s.is_direct());
    assert!(!s.may_leave(5 * MS, &theme));
    s.set_prepared(true, 5 * MS);
    assert!(s.may_leave(5 * MS, &theme), "no 1.8 s wait");
    // Its pointer and presses do nothing but Back.
    let l = s.layout(1920.0, 1080.0, &theme);
    s.pointer(1900.0, 20.0, &l);
    assert!(!s.holds());
    assert_eq!(s.key(SettingsInput::Back, &l), Some(LoaderEvent::Back));
    assert_eq!(s.frame().dim, 0.4);
}

#[test]
fn the_arc_turns_while_loading_and_fades_once_prepared() {
    let theme = Theme::default();
    let fade = (theme.loader_arc_fade_ms as u64) * MS;
    let mut s = open();
    assert_eq!(s.frame().arc(0, &theme), 0.0, "it fades in");
    assert_eq!(s.frame().arc(fade, &theme), 1.0);
    let turn = (theme.loader_arc_turn_ms as u64) * MS;
    assert!((s.frame().arc_turns(turn / 4, &theme) - 0.25).abs() < 1e-3);
    assert!(s.frame().arc_turns(turn, &theme) < 1e-3, "a whole turn");
    s.set_prepared(true, 1000 * MS);
    // Prepared again later: the fade keeps its start.
    s.set_prepared(true, 1100 * MS);
    let frame = s.frame();
    assert_eq!(frame.arc(1000 * MS, &theme), 1.0);
    assert_eq!(frame.arc(1000 * MS + fade, &theme), 0.0);
    // Prepared again after a change of the quick settings: it turns again.
    s.set_prepared(false, 2000 * MS);
    assert_eq!(s.frame().arc(2000 * MS, &theme), 1.0);
}

#[test]
fn going_to_play_the_logo_fades_and_shrinks_with_the_card() {
    let theme = Theme::default();
    let mut s = open();
    assert_eq!(s.frame().logo_fade(0, &theme), (1.0, 1.0));
    s.leave(100 * MS);
    let out = (theme.loader_out_ms as u64) * MS;
    let (alpha, size) = s.frame().logo_fade(100 * MS + out, &theme);
    assert_eq!(alpha, 0.0);
    assert!(size < 1.0 && size > 0.5);
}

fn fold_visual(s: &mut PlayerLoader, theme: &Theme) {
    let l = s.layout(1920.0, 1080.0, theme);
    let [x, y] = l.header(QuickGroup::Visual).centre();
    s.pointer(x, y, &l);
    s.press(x, y, &l);
}

fn plate_height(s: &mut PlayerLoader, now_ns: u64, theme: &Theme) -> f32 {
    s.advance(now_ns, theme);
    s.layout(1920.0, 1080.0, theme).groups[0].height
}

#[test]
fn a_card_folds_over_time_with_the_cards_below_moving_along_and_turns_back_mid_way() {
    let theme = Theme::default();
    let fold = (theme.loader_fold_ms as u64) * MS;
    let mut s = open();
    let full = plate_height(&mut s, 0, &theme);
    let below = s.layout(1920.0, 1080.0, &theme).groups[3].y;
    fold_visual(&mut s, &theme);
    assert_eq!(plate_height(&mut s, 0, &theme), full, "no jump");
    let early = plate_height(&mut s, fold / 4, &theme);
    let half = plate_height(&mut s, fold / 2, &theme);
    let moved = below - s.layout(1920.0, 1080.0, &theme).groups[3].y;
    let done = plate_height(&mut s, fold, &theme);
    assert!(full > early && early > half && half > done);
    assert!(
        (moved - (full - half)).abs() < 1e-3,
        "the card below follows"
    );
    // Slow, fast, slow.
    assert!(full - early < early - half);
    // Back mid-way: from the height shown then, and back to the full one.
    let mut s = open();
    fold_visual(&mut s, &theme);
    let shown = plate_height(&mut s, fold / 2, &theme);
    fold_visual(&mut s, &theme);
    assert_eq!(s.collapsed(), [false; 4]);
    assert!((plate_height(&mut s, fold / 2, &theme) - shown).abs() < 1e-3);
    assert_eq!(plate_height(&mut s, fold / 2 + fold, &theme), full);
}

#[test]
fn a_folding_card_takes_no_input_on_its_rows() {
    let theme = Theme::default();
    let mut s = open();
    let l = s.layout(1920.0, 1080.0, &theme);
    let [x, y] = centre(l.slots[0]);
    fold_visual(&mut s, &theme);
    s.advance((theme.loader_fold_ms as u64) * MS / 4, &theme);
    let l = s.layout(1920.0, 1080.0, &theme);
    assert!(l.slots[0].height > 0.0, "still drawn");
    assert_eq!(s.press(x, y, &l), None);
}

#[test]
fn rows_fade_in_one_after_another() {
    let stagger = Theme::default().loader_fold_stagger;
    assert_eq!(row_alpha(0.0, 0, 5, stagger), 0.0);
    assert!(row_alpha(0.5, 0, 5, stagger) > row_alpha(0.5, 4, 5, stagger));
    for row in 0..5 {
        assert_eq!(row_alpha(1.0, row, 5, stagger), 1.0);
    }
    assert_eq!(row_alpha(0.5, 0, 1, stagger), 0.5);
}

#[test]
fn reduced_animations_only_fade_and_off_is_instant() {
    let reduced = Theme::default().with_animations(Animations::Reduced, 1.0);
    let fold = Theme::ns(reduced.loader_fold_ms);
    let mut s = open();
    let full = plate_height(&mut s, 0, &reduced);
    fold_visual(&mut s, &reduced);
    assert_eq!(plate_height(&mut s, fold / 2, &reduced), full, "no motion");
    assert!(plate_height(&mut s, fold, &reduced) < full);
    fold_visual(&mut s, &reduced);
    assert_eq!(plate_height(&mut s, fold + MS, &reduced), full, "at once");

    let off = Theme::default().with_animations(Animations::Off, 1.0);
    let mut s = open();
    let full = plate_height(&mut s, 0, &off);
    fold_visual(&mut s, &off);
    assert!(plate_height(&mut s, MS, &off) < full);

    let slow = Theme::default().with_animations(Animations::Full, 0.5);
    assert_eq!(slow.loader_fold_ms, 2.0 * Theme::default().loader_fold_ms);
}

#[test]
fn a_card_lights_up_only_while_pointed_at_or_used() {
    let theme = Theme::default();
    let fade = (theme.loader_card_fade_ms as u64) * MS;
    let lit =
        |s: &PlayerLoader, now: u64| s.frame().lit.map(|l| l.at(now, fade, ease_in_out_cubic));
    let mut s = open();
    let l = s.layout(1920.0, 1080.0, &theme);
    assert_eq!(lit(&s, 0), [0.0; 4]);
    let [x, y] = centre(l.slots[1]);
    s.pointer(x, y, &l);
    let part = lit(&s, fade / 2)[0];
    assert!(part > 0.0 && part < 1.0, "{part}");
    assert_eq!(lit(&s, fade), [1.0, 0.0, 0.0, 0.0]);
    s.advance(fade, &theme);
    let l = s.layout(1920.0, 1080.0, &theme);
    s.pointer(100.0, 600.0, &l);
    assert_eq!(lit(&s, 2 * fade), [0.0; 4]);
    // A slider dragged away from its card keeps it lit.
    let mut s = open();
    let l = s.layout(1920.0, 1080.0, &theme);
    let track = l
        .row(0)
        .slider(0, crate::settings_screen::Grow::default())
        .track;
    let [x, y] = track.centre();
    s.pointer(x, y, &l);
    s.press(x, y, &l);
    s.pointer(100.0, 600.0, &l);
    assert!(s.holds());
    assert_eq!(lit(&s, fade)[0], 1.0);
}

#[test]
fn the_paused_line_fades_and_play_resumes_a_moment_after_the_cards_are_left() {
    let theme = Theme::default();
    let fade = (theme.loader_held_fade_ms as u64) * MS;
    let resume = (theme.loader_resume_ms as u64) * MS;
    let shown = |s: &PlayerLoader, now: u64| s.frame().held_fade.at(now, fade, ease_in_out_cubic);
    let mut s = open();
    let l = s.layout(1920.0, 1080.0, &theme);
    let [x, y] = centre(l.slots[1]);
    // Before the play is prepared too.
    s.pointer(x, y, &l);
    assert!(s.frame().held);
    let part = shown(&s, fade / 2);
    assert!(part > 0.0 && part < 1.0, "{part}");
    assert_eq!(shown(&s, fade), 1.0);
    s.set_prepared(true, 0);
    let left = 10_000 * MS;
    s.advance(left, &theme);
    let l = s.layout(1920.0, 1080.0, &theme);
    s.pointer(100.0, 600.0, &l);
    assert!(!s.frame().held);
    assert_eq!(shown(&s, left + fade), 0.0);
    assert!(!s.may_leave(left + resume - MS, &theme));
    assert!(s.may_leave(left + resume, &theme));
}

#[test]
fn the_value_is_a_step_under_the_rows_name() {
    let theme = Theme::default();
    let l = layout();
    let scale = theme.scale(1080.0);
    // In pixels: the settings theme's scale is the menu's times its own share.
    let value = l.row_theme().value_text_size * scale * SETTINGS_SCALE;
    assert!((value - theme.value_text_size * scale).abs() < 1e-3);
    assert!(value < theme.caption_size * scale);
}

fn offset_rows() -> [QuickRow; 2] {
    [
        QuickRow {
            row: BEATMAP_OFFSET_ROW,
            group: QuickGroup::Offset,
            widget: RowWidget::Slider(Slider::new(-50.0, 50.0, 1.0, 0.0)),
        },
        QuickRow {
            row: 40,
            group: QuickGroup::Offset,
            widget: RowWidget::Slider(Slider::new(-500.0, 500.0, 1.0, 0.0)),
        },
    ]
}

#[test]
fn the_button_sits_between_the_offsets_and_matches_once() {
    let theme = Theme::default();
    let mut s = PlayerLoader::new(&offset_rows(), [false; 4], 0);
    let bare = s.layout(1920.0, 1080.0, &theme);
    assert_eq!(bare.matcher().width, 0.0, "nothing to match");
    s.set_suggestion(Some(-4.0));
    let l = s.layout(1920.0, 1080.0, &theme);
    let button = l.matcher();
    assert!(button.y >= l.slots[0].y + l.slots[0].height);
    assert!(l.slots[1].y >= button.y + button.height);
    let [x, y] = button.centre();
    assert_eq!(
        s.press(x, y, &l),
        Some(LoaderEvent::Changed {
            row: usize::from(BEATMAP_OFFSET_ROW),
            value: RowValue::Slider(-4.0),
        })
    );
    assert_eq!(s.frame().matching, Some(true));
    assert_eq!(s.press(x, y, &l), Some(LoaderEvent::Absorbed), "matched");
}

#[test]
fn a_column_that_does_not_fit_scrolls_under_the_wheel() {
    let theme = Theme::default().with_ui_scale(1.5);
    let many: Vec<QuickRow> = (0..10).map(|_| rows()[0]).collect();
    let mut s = PlayerLoader::new(&many, [false; 4], 0);
    let l = s.layout(1024.0, 768.0, &theme);
    let [x, y] = [l.column().centre()[0], 300.0];
    let top = l.column().y;
    s.pointer(x, y, &l);
    assert_eq!(
        s.key(SettingsInput::Scroll { lines: 2.0 }, &l),
        Some(LoaderEvent::Absorbed)
    );
    s.advance(10_000 * MS, &theme);
    assert!(s.layout(1024.0, 768.0, &theme).column().y < top);
    s.key(SettingsInput::Scroll { lines: -100.0 }, &l);
    s.advance(20_000 * MS, &theme);
    assert_eq!(s.layout(1024.0, 768.0, &theme).column().y, top);
    // One that fits does not.
    let mut s = open();
    let l = layout();
    let [x, y] = centre(l.slots[0]);
    s.pointer(x, y, &l);
    assert_eq!(s.key(SettingsInput::Scroll { lines: 2.0 }, &l), None);
}

fn stable() -> PlayerLoader {
    PlayerLoader::stable(&rows(), 0.3, 0)
}

/// The stable screen as it stands at `now_ns`.
fn stable_at(s: &mut PlayerLoader, now_ns: u64, theme: &Theme) -> LoaderLayout {
    s.advance(now_ns, theme);
    s.layout(1920.0, 1080.0, theme)
}

#[test]
fn stables_bar_rises_open_and_holds_a_moment_then_shows_only_its_top() {
    let theme = Theme::default();
    let mut s = stable();
    assert!(s.is_stable());
    // Out of sight as the screen comes, open once it has risen.
    let start = stable_at(&mut s, 0, &theme);
    assert!(start.bar().y >= 1080.0 - 1e-3, "{:?}", start.bar());
    let open = stable_at(&mut s, 450 * MS, &theme);
    assert!((open.bar().y + open.bar().height - 1080.0).abs() < 1e-3);
    // Sliders at the left, the other rows at the right, all on the bar, where stable has
    // them at 1080 lines.
    assert!(open.slots[0].x < open.slots[1].x);
    let m = theme.loader_stable;
    assert!((open.slots[1].x - m.toggles_x * theme.ui_scale).abs() < 1e-3);
    let track = open.stable_slider(0).track;
    assert!((track.x - m.slider_x * theme.ui_scale).abs() < 1e-3);
    assert!(
        (track.y + track.height / 2.0 - (open.bar().y + m.slider_y * theme.ui_scale)).abs() < 1e-3
    );
    for i in 0..3 {
        assert!(
            open.bar()
                .contains(centre(open.slots[i])[0], centre(open.slots[i])[1])
        );
    }
    // After the hold, with the pointer away, it falls back to its top.
    let _ = stable_at(&mut s, 600 * MS, &theme);
    let shut = stable_at(&mut s, 1400 * MS, &theme);
    let top = theme.loader_stable.peek * theme.ui_scale;
    assert!(
        (shut.bar().y - (1080.0 - top)).abs() < 1e-2,
        "{:?}",
        shut.bar()
    );
}

#[test]
fn stables_bar_opens_under_a_pointer_that_has_moved_and_holds_play_back() {
    let theme = Theme::default();
    let mut s = stable();
    s.set_prepared(true, 0);
    let _ = stable_at(&mut s, 600 * MS, &theme);
    let l = stable_at(&mut s, 1400 * MS, &theme);
    // The first look at the pointer is where it starts: no opening yet.
    let _ = s.pointer(960.0, 1075.0, &l);
    let l = stable_at(&mut s, 1500 * MS, &theme);
    assert!(
        l.bar().y > 1000.0,
        "not open before the pointer moves: {:?}",
        l.bar()
    );
    // Moved enough, down on the bar's top: it opens and play waits.
    let _ = s.pointer(700.0, 1075.0, &l);
    assert!(s.holds());
    assert!(!s.may_leave(1500 * MS, &theme));
    let l = stable_at(&mut s, 2000 * MS, &theme);
    assert!((l.bar().y + l.bar().height - 1080.0).abs() < 1e-3);
    // Away from it, it falls back and play may start.
    let _ = s.pointer(700.0, 300.0, &l);
    let _ = stable_at(&mut s, 2100 * MS, &theme);
    assert!(!s.holds());
    let resume = (theme.loader_resume_ms as u64) * MS;
    assert!(s.may_leave(2100 * MS + resume, &theme));
}

#[test]
fn stables_screen_has_no_logo_and_a_ring_only_when_the_play_takes_long() {
    let theme = Theme::default();
    let s = stable();
    let l = s.layout(1920.0, 1080.0, &theme);
    assert_eq!(l.logo_place().opacity, 0.0);
    assert_eq!(l.back(), Rect::default());
    // The ring pops in from half its size past its own and back.
    assert!((stable_spinner_pop(0) - 0.5).abs() < 1e-3);
    assert!((stable_spinner_pop(200 * MS) - 1.3).abs() < 1e-3);
    assert!((stable_spinner_pop(400 * MS) - 0.9).abs() < 1e-3);
    assert!((stable_spinner_pop(900 * MS) - 1.0).abs() < 1e-3);
}

#[test]
fn stables_bar_goes_out_of_sight_going_to_play() {
    let theme = Theme::default();
    let mut s = stable();
    s.set_prepared(true, 0);
    let _ = stable_at(&mut s, 700 * MS, &theme);
    assert!(s.may_leave(700 * MS, &theme));
    s.leave(700 * MS);
    let l = stable_at(&mut s, 700 * MS + 500 * MS, &theme);
    assert!(l.bar().y >= 1080.0 - 1e-3, "{:?}", l.bar());
}

#[test]
fn a_press_anywhere_on_a_stable_toggles_row_turns_it() {
    let theme = Theme::default();
    let mut s = stable();
    let l = stable_at(&mut s, 450 * MS, &theme);
    // Well right of the dot, on the name.
    let slot = l.slots[1];
    let event = s.press(slot.x + slot.width * 0.6, slot.y + slot.height / 2.0, &l);
    assert_eq!(
        event,
        Some(LoaderEvent::Changed {
            row: 41,
            value: RowValue::Toggle(false)
        })
    );
}

#[test]
fn stables_rows_with_nothing_behind_them_take_no_press() {
    let theme = Theme::default();
    let rows = [QuickRow {
        row: STABLE_VIDEO_ROW,
        group: QuickGroup::Visual,
        widget: RowWidget::Toggle(Toggle::new(true)),
    }];
    let mut s = PlayerLoader::stable(&rows, 0.0, 0);
    let l = stable_at(&mut s, 450 * MS, &theme);
    let [x, y] = centre(l.slots[0]);
    assert_eq!(s.press(x, y, &l), Some(LoaderEvent::Absorbed));
}
