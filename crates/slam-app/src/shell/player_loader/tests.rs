//! The screen before play in the shell (ADR-0190, ADR-0246).

use slam_ui::screen::TRANSITION_NS;

use super::super::tests::in_song_select;
use slam_osu::hit_events::HitErrorSummary;

use super::*;

const MS: u64 = 1_000_000;

fn key(scancode: u16) -> InputEvent {
    InputEvent {
        time_ns: 0,
        kind: InputKind::Key {
            scancode,
            down: true,
        },
    }
}

fn at(x: f32, y: f32) -> InputEvent {
    InputEvent {
        time_ns: 0,
        kind: InputKind::MouseMove { x, y },
    }
}

/// A press and release of the primary button at `[x, y]`.
fn click([x, y]: [f32; 2]) -> [InputEvent; 3] {
    let button = |down| InputEvent {
        time_ns: 0,
        kind: InputKind::MouseButton {
            button: MouseButton::Left,
            down,
        },
    };
    [at(x, y), button(true), button(false)]
}

fn delay() -> u64 {
    Theme::default().loader_push_delay_ms as u64 * MS
}

fn out() -> u64 {
    Theme::default().loader_out_ms as u64 * MS
}

/// Runs a test on a thread with a large stack: the shell and its snapshot take a few
/// hundred kilobytes each, and a debug build's copies of them overflow the test thread's
/// stack on Windows.
fn on_big_stack(test: fn()) {
    let thread = std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(test)
        .expect("test thread");
    if let Err(panic) = thread.join() {
        std::panic::resume_unwind(panic);
    }
}

/// The song select with the screen before play on, Enter pressed at `TRANSITION_NS`.
fn entered() -> (ShellState, Box<ShellSnapshot>, u64) {
    let (mut s, mut snap, producer) = in_song_select();
    // The published list must outlive the shell's first look at it.
    std::mem::forget(producer);
    s.settings.gameplay.player_loader = true;
    let now = TRANSITION_NS + 1;
    s.tick(now, &[key(KEY_ENTER)], &mut snap);
    (s, snap, now)
}

#[test]
fn the_screen_comes_in_with_the_card_and_the_play_is_asked_for() {
    on_big_stack(the_screen_comes_in_with_the_card_and_the_play_is_asked_for_body);
}

fn the_screen_comes_in_with_the_card_and_the_play_is_asked_for_body() {
    let (mut s, mut snap, now) = entered();
    assert!(matches!(s.stack().top(), AppScreen::Loader(_)));
    assert!(s.is_loading());
    assert_eq!(s.take_play_request(), Some((0, 0)));
    s.tick(now + 1, &[], &mut snap);
    assert_eq!(
        &*snap.loader_card.title,
        &*s.song_select().list().sets[0].title
    );
    assert_eq!(&*snap.loader_card.version, "Easy");
    // The toolbar and the settings stay away.
    assert!(!s.settings_allowed());
    let top = snap.layers.iter().flatten().last().unwrap();
    assert!(matches!(top.view, ScreenView::Loader(_)));
}

#[test]
fn the_play_starts_after_the_delay_once_prepared_through_black() {
    on_big_stack(the_play_starts_after_the_delay_once_prepared_through_black_body);
}

fn the_play_starts_after_the_delay_once_prepared_through_black_body() {
    let (mut s, mut snap, now) = entered();
    let depth = s.stack().depth();
    s.take_play_request();
    assert!(!s.play_may_start(now + 1));
    s.set_play_prepared(0, false);
    // Not before the delay.
    s.tick(now + delay() - MS, &[], &mut snap);
    assert!(!s.play_may_start(now + delay() - MS));
    // Then the screen goes out, and the play may start once it is gone.
    let leave = now + delay();
    s.tick(leave, &[], &mut snap);
    assert!(!s.play_may_start(leave + out() - 1));
    assert!(s.play_may_start(leave + out()));
    s.finish_loading(leave + out(), Some(1));
    assert_eq!(*s.stack().top(), AppScreen::Play(1));
    assert_eq!(s.stack().depth(), depth, "in the screen's place");
    // It fades in without sliding.
    let layers = s.stack().layers(leave + out() + 1);
    assert!(layers.iter().flatten().all(|(_, pose)| pose.offset == 0.0));
    assert!(s.stack().in_transition(leave + out() + 1));
}

#[test]
fn the_pointer_on_the_quick_settings_holds_the_play() {
    on_big_stack(the_pointer_on_the_quick_settings_holds_the_play_body);
}

fn the_pointer_on_the_quick_settings_holds_the_play_body() {
    let (mut s, mut snap, now) = entered();
    s.take_play_request();
    s.set_play_prepared(0, false);
    let layout = s.loader_layout().unwrap();
    // The column is shown from the start: the pointer on it holds the play.
    let [x, y] = layout.column().centre();
    s.tick(now + 1, &[at(x, y)], &mut snap);
    let AppScreen::Loader(loader) = s.stack().top() else {
        unreachable!()
    };
    assert!(loader.holds());
    s.tick(now + 10 * delay(), &[], &mut snap);
    assert!(!s.play_may_start(now + 10 * delay() + out()));
    // Away from it, the screen goes.
    let later = now + 11 * delay();
    s.tick(later, &[at(10.0, 10.0)], &mut snap);
    assert!(s.play_may_start(later + out()));
}

#[test]
fn escape_goes_back_and_drops_the_play() {
    on_big_stack(escape_goes_back_and_drops_the_play_body);
}

fn escape_goes_back_and_drops_the_play_body() {
    let (mut s, mut snap, now) = entered();
    s.tick(now + 1, &[key(KEY_ESCAPE)], &mut snap);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    assert!(!s.is_loading());
    assert_eq!(s.take_play_request(), None);
}

#[test]
fn a_failed_load_goes_back_to_the_song_select() {
    on_big_stack(a_failed_load_goes_back_to_the_song_select_body);
}

fn a_failed_load_goes_back_to_the_song_select_body() {
    let (mut s, _snap, now) = entered();
    s.take_play_request();
    s.finish_loading(now + 1, None);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
}

#[test]
fn a_quick_setting_applies_and_the_play_is_prepared_again_with_it() {
    on_big_stack(a_quick_setting_applies_and_the_play_is_prepared_again_with_it_body);
}

fn a_quick_setting_applies_and_the_play_is_prepared_again_with_it_body() {
    let (mut s, mut snap, now) = entered();
    assert_eq!(s.take_play_request(), Some((0, 0)));
    s.set_play_prepared(0, false);
    // The input group is folded: a press on its header opens it.
    let header = s
        .loader_layout()
        .unwrap()
        .header(QuickGroup::Input)
        .centre();
    s.tick(now, &click(header), &mut snap);
    let AppScreen::Loader(loader) = s.stack().top() else {
        unreachable!()
    };
    assert_eq!(loader.collapsed(), [false; 4]);
    // The card has unfolded.
    let fold = Theme::ns(Theme::default().loader_fold_ms);
    s.tick(now + fold, &[], &mut snap);
    // The input toggle (mouse buttons) is the last row.
    let layout = s.loader_layout().unwrap();
    let AppScreen::Loader(loader) = s.stack().top() else {
        unreachable!()
    };
    let last = loader.rows().count() - 1;
    let toggle = layout.row(last).widget(0);
    let [x, y] = toggle.centre();
    let before = s.live_settings().gameplay.mouse_buttons;
    s.tick(
        now + fold + 1,
        &[
            at(x, y),
            InputEvent {
                time_ns: 0,
                kind: InputKind::MouseButton {
                    button: MouseButton::Left,
                    down: true,
                },
            },
            InputEvent {
                time_ns: 0,
                kind: InputKind::MouseButton {
                    button: MouseButton::Left,
                    down: false,
                },
            },
            at(10.0, 10.0),
        ],
        &mut snap,
    );
    assert_eq!(s.live_settings().gameplay.mouse_buttons, !before);
    // When the screen could go, the play is asked for again and the screen waits.
    s.tick(now + delay(), &[], &mut snap);
    assert_eq!(s.settings().gameplay.mouse_buttons, !before, "committed");
    assert_eq!(s.take_play_request(), Some((0, 0)));
    assert!(!s.play_may_start(now + delay() + out()));
    s.set_play_prepared(0, false);
    s.tick(now + delay() + 1, &[], &mut snap);
    assert!(s.play_may_start(now + delay() + 1 + out()));
}

#[test]
fn off_a_dark_scene_with_the_logo_stands_in_until_the_play_is_prepared() {
    on_big_stack(off_a_dark_scene_with_the_logo_stands_in_until_the_play_is_prepared_body);
}

fn off_a_dark_scene_with_the_logo_stands_in_until_the_play_is_prepared_body() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.settings.gameplay.player_loader = false;
    let now = TRANSITION_NS + 1;
    s.tick(now, &[key(KEY_ENTER)], &mut snap);
    let AppScreen::Loader(loader) = s.stack().top() else {
        panic!("the scene stands in: {:?}", s.stack().top());
    };
    assert!(loader.is_direct());
    assert!(!s.play_may_start(now));
    // The logo flies to the middle and stays there, small, the arc turning round it.
    s.tick(now + 2 * delay(), &[], &mut snap);
    let place = snap.logo_flight.expect("the logo stays");
    assert!((place.centre[0] - s.size[0] / 2.0).abs() < 1.0, "{place:?}");
    assert!((place.centre[1] - s.size[1] / 2.0).abs() < 1.0, "{place:?}");
    assert!(snap.logo_arc.is_some());
    // Prepared: no wait; the logo goes, then the play may start.
    let ready = now + 2 * delay() + 1;
    s.set_play_prepared(ready, false);
    assert!(!s.play_may_start(ready));
    assert!(s.play_may_start(ready + out()));
}

#[test]
fn escape_calls_the_play_off_while_the_screen_goes_out() {
    on_big_stack(escape_calls_the_play_off_while_the_screen_goes_out_body);
}

fn escape_calls_the_play_off_while_the_screen_goes_out_body() {
    let (mut s, mut snap, now) = entered();
    s.set_play_prepared(0, false);
    let AppScreen::Loader(loader) = s.stack.top_mut() else {
        panic!("the screen before play");
    };
    loader.leave(now + 1);
    // Prepared and on its way out, the play is not there yet.
    assert!(!s.play_may_start(now + 2) && s.is_loading());
    s.tick(now + 2, &[key(KEY_ESCAPE)], &mut snap);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    assert!(!s.is_loading(), "the host frees what was prepared");
}

#[test]
fn folded_groups_are_kept_for_the_next_time() {
    on_big_stack(folded_groups_are_kept_for_the_next_time_body);
}

fn folded_groups_are_kept_for_the_next_time_body() {
    let (mut s, mut snap, now) = entered();
    let header = s
        .loader_layout()
        .unwrap()
        .header(QuickGroup::Visual)
        .centre();
    s.tick(now + 1, &click(header), &mut snap);
    s.tick(now + 2, &[key(KEY_ESCAPE)], &mut snap);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    let later = now + 10 * TRANSITION_NS;
    s.tick(later, &[], &mut snap);
    s.tick(later + 1, &[key(KEY_ENTER)], &mut snap);
    let AppScreen::Loader(loader) = s.stack().top() else {
        panic!("the screen again");
    };
    assert_eq!(loader.collapsed(), [true, false, false, true]);
}

#[test]
fn the_logo_flies_to_the_card_stays_with_the_arc_and_flies_home_on_escape() {
    on_big_stack(the_logo_flies_to_the_card_stays_with_the_arc_and_flies_home_on_escape_body);
}

fn the_logo_flies_to_the_card_stays_with_the_arc_and_flies_home_on_escape_body() {
    let (mut s, mut snap, now) = entered();
    let place = s.loader_layout().unwrap().logo_place();
    let landed = now + 2 * delay();
    s.tick(landed, &[], &mut snap);
    let held = snap.logo_flight.expect("held over the card");
    assert!((held.centre[1] - place.centre[1]).abs() < 1.0, "{held:?}");
    assert_eq!(held.opacity, 1.0);
    let (alpha, _) = snap.logo_arc.expect("the arc turns while the play loads");
    assert!(alpha > 0.9);
    // Back: it flies to the corner of the song select.
    s.tick(landed + 1, &[key(KEY_ESCAPE)], &mut snap);
    s.tick(landed + 100 * MS, &[], &mut snap);
    let flying = snap.logo_flight.expect("on its way home");
    assert!(flying.centre[1] > held.centre[1]);
    assert!(snap.logo_arc.is_none());
}

#[test]
fn a_card_folds_and_the_play_resumes_on_the_ticks_time() {
    on_big_stack(a_card_folds_and_the_play_resumes_on_the_ticks_time_body);
}

fn a_card_folds_and_the_play_resumes_on_the_ticks_time_body() {
    let (mut s, mut snap, now) = entered();
    s.set_play_prepared(0, false);
    let later = now + 2 * delay();
    let column = s.loader_layout().unwrap().column();
    // Held from the start of the look on the cards.
    s.tick(now + 1, &[at(column.x + 5.0, column.y + 5.0)], &mut snap);
    s.tick(later, &[], &mut snap);
    let full = s.loader_layout().unwrap().column().height;
    let header = s
        .loader_layout()
        .unwrap()
        .header(QuickGroup::Visual)
        .centre();
    s.tick(later + 1, &click(header), &mut snap);
    let fold = Theme::ns(Theme::default().loader_fold_ms);
    s.tick(later + fold / 2, &[], &mut snap);
    let half = s.loader_layout().unwrap().column().height;
    assert!(half < full, "{half} {full}");
    s.tick(later + 2 * fold, &[], &mut snap);
    assert!(s.loader_layout().unwrap().column().height < half);
    // Left: play goes on a moment later.
    let left = later + 3 * fold;
    s.tick(left, &[at(10.0, 10.0)], &mut snap);
    assert!(!s.play_may_start(left + out()));
    let resume = Theme::default().loader_resume_ms as u64 * MS;
    s.tick(left + resume + MS, &[], &mut snap);
    assert!(s.play_may_start(left + resume + MS + out()));
}

#[test]
fn a_late_play_lowers_the_offset_to_whole_milliseconds_in_range() {
    let play = |offset, median, unstable_rate| LastPlay {
        offset,
        median,
        unstable_rate,
    };
    let suggested = |offset, median| play(offset, median, 80.0).suggested();
    // Late hits: objects have to come later, a smaller offset. Early ones: a larger.
    assert_eq!(suggested(0.0, 4.0), -4.0);
    assert_eq!(suggested(0.0, -4.0), 4.0);
    // Taken from the offset the play had.
    assert_eq!(suggested(10.0, -2.4), 12.0);
    assert_eq!(suggested(10.0, -2.6), 13.0);
    assert_eq!(suggested(-45.0, 20.0), -50.0);
    assert_eq!(suggested(48.0, -20.0), 50.0);
    // An unsteady play moves it less.
    assert_eq!(play(0.0, 20.0, 150.0).suggested(), -10.0);
}

#[test]
fn a_play_is_matched_only_for_its_own_beatmap() {
    on_big_stack(a_play_is_matched_only_for_its_own_beatmap_body);
}

fn a_play_is_matched_only_for_its_own_beatmap_body() {
    let (mut s, _snap, _now) = entered();
    let map = s.file(0, 0).cloned().unwrap();
    let other = s.file(0, 1).cloned().unwrap();
    let timing = |offset, median| {
        let errors = HitErrorSummary {
            hits: 200,
            median: Some(median),
            unstable_rate: Some(80.0),
            ..HitErrorSummary::default()
        };
        Some((errors, offset))
    };
    s.note_play_end(other.clone(), 3.0, timing(3.0, 7.0));
    assert_eq!(s.beatmap_offset(&other), 3.0);
    assert!(!s.last_plays.contains_key(&map), "another beatmap's play");
    // Matched to the offset it was played at, whatever it was left with.
    s.note_play_end(map.clone(), 4.0, timing(2.0, 9.0));
    let last = LastPlay {
        offset: 2.0,
        median: 9.0,
        unstable_rate: 80.0,
    };
    assert_eq!(s.last_plays.get(&map), Some(&last));
    // A play with nothing to match leaves it, but keeps its offset.
    s.note_play_end(map.clone(), 6.0, None);
    assert_eq!(s.last_plays.get(&map), Some(&last));
    assert_eq!(s.beatmap_offset(&map), 6.0);
}

#[test]
fn the_screen_matches_the_offset_and_the_play_reads_it() {
    on_big_stack(the_screen_matches_the_offset_body);
}

fn the_screen_matches_the_offset_body() {
    let (mut s, mut snap, now) = entered();
    let map = s.file(0, 0).cloned().unwrap();
    // Leave, and come back with a last play to match.
    s.tick(now + 1, &[key(KEY_ESCAPE)], &mut snap);
    s.note_play_end(
        map.clone(),
        0.0,
        Some((
            HitErrorSummary {
                hits: 100,
                median: Some(4.0),
                ..HitErrorSummary::default()
            },
            0.0,
        )),
    );
    let later = now + 10 * TRANSITION_NS;
    s.tick(later, &[], &mut snap);
    s.tick(later + 1, &[key(KEY_ENTER)], &mut snap);
    s.tick(later + 2, &[], &mut snap);
    let button = s.loader_layout().unwrap().matcher();
    assert!(button.width > 0.0);
    s.take_play_request();
    s.tick(later + 3, &click(button.centre()), &mut snap);
    assert_eq!(s.beatmap_offset(&map), -4.0, "what the play reads");
    // Nothing is prepared again for it.
    s.set_play_prepared(0, false);
    s.tick(later + 2 * delay(), &[at(10.0, 10.0)], &mut snap);
    assert_eq!(s.take_play_request(), None);
}
