use std::path::Path;

use slam_osu::mods::GameplayMod as _;
use slam_osu::replay::Actions;
use slam_osu::{Mod, ModSet, RulesProfile};
use slam_ui::screen::TRANSITION_NS;

/// Longer than any screen transition, the storyboards' included (ADR-0210): the screens
/// are at rest after it.
pub(super) const SETTLE_NS: u64 = 1_000_000_000;

use super::*;

/// The rate of the test mixers and outputs.
pub(super) const SAMPLE_RATE: u32 = slam_audio::DEFAULT_SAMPLE_RATE;

/// A shell whose transitions last `SETTLE_NS`. Plays
/// start at once, without the screen before play (its tests turn it on).
pub(super) fn state() -> ShellState {
    let mut settings = crate::settings::Settings::default();
    settings.gameplay.player_loader = false;
    ShellState::new(Theme::default(), 1280.0, 720.0, 1.0).with_settings(settings)
}

pub(super) fn key(scancode: u16) -> InputEvent {
    InputEvent {
        time_ns: 0,
        kind: InputKind::Key {
            scancode,
            down: true,
        },
    }
}

fn mouse(kind: InputKind) -> InputEvent {
    InputEvent { time_ns: 0, kind }
}

fn layers(snapshot: &ShellSnapshot) -> usize {
    snapshot.layers.iter().flatten().count()
}

#[test]
fn enter_on_play_pushes_song_select_and_escape_returns() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    assert_eq!(s.tick(0, &[], &mut snap), Navigated::Stay);
    assert_eq!(layers(&snap), 1);

    assert_eq!(s.tick(10, &[key(KEY_ENTER)], &mut snap), Navigated::Stay);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    // Mid-transition: both screens, the new one on top.
    assert_eq!(layers(&snap), 2);
    assert!(matches!(
        snap.layers[0].as_ref().unwrap().view,
        ScreenView::Menu(_)
    ));
    assert!(matches!(
        snap.layers[1].as_ref().unwrap().view,
        ScreenView::SongSelect(_)
    ));
    // At rest: only the song select.
    s.tick(10 + SETTLE_NS, &[], &mut snap);
    assert_eq!(layers(&snap), 1);
    assert_eq!(snap.layers[0].as_ref().unwrap().pose, Pose::SHOWN);

    let now = 2 * SETTLE_NS;
    assert_eq!(s.tick(now, &[key(KEY_ESCAPE)], &mut snap), Navigated::Stay);
    assert!(matches!(s.stack().top(), AppScreen::Menu(_)));
    assert_eq!(layers(&snap), 2);
}

#[test]
fn intro_shows_over_the_menu_from_the_first_tick_to_its_end() {
    let mut s = state().with_intro(IntroKind::Rifts, Arc::new(AtomicBool::new(true)));
    let mut snap = ShellSnapshot::default();
    s.tick(1_000, &[], &mut snap);
    let intro = snap.intro.expect("intro shows");
    assert_eq!(intro.elapsed_ns, 0);
    assert!(intro.hides_menu_logo());
    assert!(matches!(
        snap.layers[0].as_ref().unwrap().view,
        ScreenView::Menu(_)
    ));
    assert_eq!(
        s.take_intro_events(),
        IntroEvents {
            started: true,
            skipped: false
        }
    );
    assert_eq!(s.take_intro_events(), IntroEvents::default());
    // The menu's music waits for the impact.
    assert!(s.intro_holds_music(1_000 + slam_ui::intro::IMPACT_NS - 1));
    assert!(!s.intro_holds_music(1_000 + slam_ui::intro::IMPACT_NS));
    s.tick(1_000 + slam_ui::intro::LENGTH_NS - 1, &[], &mut snap);
    assert!(snap.intro.is_some());
    s.tick(1_000 + slam_ui::intro::LENGTH_NS, &[], &mut snap);
    assert_eq!(snap.intro, None);
    assert!(!s.intro_holds_music(1_000 + slam_ui::intro::LENGTH_NS));
    // The menu takes keys again.
    s.tick(5_000_000_000, &[key(KEY_ENTER)], &mut snap);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
}

#[test]
fn intro_waits_for_the_first_shown_frame() {
    let gate = Arc::new(AtomicBool::new(false));
    let mut s = state().with_intro(IntroKind::Rifts, Arc::clone(&gate));
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    // Black meanwhile, the menu's title left to the intro, the music held.
    assert_eq!(snap.intro.unwrap().elapsed_ns, 0);
    assert!(snap.intro.unwrap().hides_menu_logo());
    assert_eq!(s.take_intro_events(), IntroEvents::default());
    assert!(s.intro_holds_music(10 * slam_ui::intro::LENGTH_NS));
    gate.store(true, Ordering::Release);
    s.tick(500, &[], &mut snap);
    assert!(s.take_intro_events().started);
    s.tick(1_500, &[], &mut snap);
    assert_eq!(snap.intro.unwrap().elapsed_ns, 1_000);
}

#[test]
fn the_intro_waits_for_the_menus_background_but_not_for_long() {
    let start = |known: bool| {
        let (producer, link) = crate::songs::link();
        let mut s = state()
            .with_songs(link)
            .with_intro(IntroKind::Rifts, Arc::new(AtomicBool::new(true)));
        let mut snap = ShellSnapshot::default();
        s.tick(1_000, &[], &mut snap);
        assert!(!s.wants_first_track(), "nothing to pick from yet");
        assert!(!s.take_intro_events().started);
        s.first_track_known = known;
        s.tick(2_000, &[], &mut snap);
        let started = s.take_intro_events().started;
        s.tick(1_000 + INTRO_MAX_WAIT_NS, &[], &mut snap);
        drop(producer);
        (started, s.take_intro_events().started)
    };
    // The track is picked and its background is there; or the library takes too long.
    assert_eq!(start(true), (true, false));
    assert_eq!(start(false), (false, true));
}

#[test]
fn the_first_track_is_picked_under_the_intro_and_then_plays() {
    let mut fixture = host("intro-track", false);
    let (mut producer, link) = crate::songs::link();
    let mut s = state()
        .with_songs(link)
        .with_intro(IntroKind::Rifts, Arc::new(AtomicBool::new(true)));
    let mut snap = ShellSnapshot::default();
    let mut sets = songs(&[("a", &["Easy"]), ("b", &["Hard"]), ("c", &["Insane"])]);
    for difficulty in sets.iter_mut().flat_map(|set| &mut set.difficulties) {
        difficulty.audio = "song.mp3".into();
    }
    let published = crate::songs::publish(&sets, SongSelectStatus::Ready, Arc::from(""));
    producer.push(published).unwrap();
    s.tick(0, &[], &mut snap);
    assert!(s.wants_first_track() && s.intro_holds_music(0));
    fixture.host.advance(1, &mut s);
    let shown = fixture.host.music_at;
    assert!(shown.is_some());
    assert_eq!(fixture.host.first_track.as_ref().map(|t| t.at), shown);
    assert!(!s.wants_first_track(), "once only");
    // The library goes on being read: the same beatmap has another number.
    let file = s.files[shown.unwrap().0][0].path.clone();
    sets.insert(0, songs(&[("new", &["Normal"])]).remove(0));
    let published = crate::songs::publish(&sets, SongSelectStatus::Ready, Arc::from(""));
    producer.push(published).unwrap();
    s.tick(2, &[], &mut snap);
    fixture.host.advance(2, &mut s);
    let shown = fixture.host.music_at;
    let (set, difficulty) = shown.expect("still there");
    assert_eq!(s.files[set][difficulty].path, file);
    s.tick(3 + slam_ui::intro::IMPACT_NS, &[], &mut snap);
    fixture.host.advance(3 + slam_ui::intro::IMPACT_NS, &mut s);
    assert_eq!(
        fixture.host.music_at, shown,
        "the track shown is the one played"
    );
    assert!(fixture.host.first_track.is_none());
}

#[test]
fn a_press_skips_the_intro_without_reaching_the_menu() {
    let mut s = state().with_intro(IntroKind::Rifts, Arc::new(AtomicBool::new(true)));
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    s.take_intro_events();
    // Moves and releases do not skip; Enter skips and does not open the song select.
    let release = InputEvent {
        time_ns: 0,
        kind: InputKind::Key {
            scancode: KEY_ENTER,
            down: false,
        },
    };
    s.tick(
        100,
        &[mouse(InputKind::MouseMove { x: 5.0, y: 6.0 }), release],
        &mut snap,
    );
    assert!(!snap.intro.unwrap().skipped);
    s.tick(200, &[key(KEY_ENTER)], &mut snap);
    let intro = snap.intro.unwrap();
    assert!(intro.skipped);
    assert!(!intro.hides_menu_logo());
    assert!(matches!(s.stack().top(), AppScreen::Menu(_)));
    assert_eq!(
        s.take_intro_events(),
        IntroEvents {
            started: false,
            skipped: true
        }
    );
    assert!(!s.intro_holds_music(200));
    // The pointer moved under the intro is known to the menu.
    assert_eq!(s.cursor, [5.0, 6.0]);
    // Fading out, the menu takes input again.
    s.tick(300, &[key(KEY_ENTER)], &mut snap);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    s.tick(200 + slam_ui::intro::SKIP_NS, &[], &mut snap);
    assert_eq!(snap.intro, None);
}

#[test]
fn a_click_skips_the_intro_and_without_it_the_menu_shows_at_once() {
    let mut s = state().with_intro(IntroKind::Rifts, Arc::new(AtomicBool::new(true)));
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    s.tick(
        10,
        &[mouse(InputKind::MouseButton {
            button: MouseButton::Left,
            down: true,
        })],
        &mut snap,
    );
    assert!(snap.intro.unwrap().skipped);
    let mut plain = state();
    plain.tick(0, &[], &mut snap);
    assert_eq!(snap.intro, None);
    assert_eq!(plain.take_intro_events(), IntroEvents::default());
    assert!(!plain.intro_holds_music(0));
}

#[test]
fn with_the_intro_off_the_menu_comes_out_of_black_and_takes_input_at_once() {
    let mut s = state().with_intro(IntroKind::FadeIn, Arc::new(AtomicBool::new(true)));
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    assert!(!snap.intro.unwrap().hides_menu_logo());
    assert_eq!(s.take_intro_events(), IntroEvents::default());
    assert!(!s.intro_holds_music(0));
    s.tick(100, &[key(KEY_ENTER)], &mut snap);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    s.tick(slam_ui::intro::FADE_IN_NS, &[], &mut snap);
    assert_eq!(snap.intro, None);
}

#[test]
fn escape_at_the_root_needs_a_full_hold() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    let hold = Theme::ns(s.theme().hold_confirm_ms);
    let esc = |time_ns, down| InputEvent {
        time_ns,
        kind: InputKind::Key {
            scancode: KEY_ESCAPE,
            down,
        },
    };
    assert_eq!(s.tick(0, &[esc(0, true)], &mut snap), Navigated::Stay);
    // The release happened before the threshold, but reached a late update tick.
    assert_eq!(
        s.tick(hold, &[esc(hold / 2, false)], &mut snap),
        Navigated::Stay
    );
    assert_eq!(
        s.tick(hold + 1, &[esc(hold + 1, true)], &mut snap),
        Navigated::Stay
    );
    assert_eq!(s.tick(2 * hold, &[], &mut snap), Navigated::Stay);
    assert_eq!(s.tick(2 * hold + 1, &[], &mut snap), Navigated::Exit);
}

#[test]
fn a_focus_loss_between_ticks_cancels_exit() {
    let pointer = slam_input::PointerWatch::default();
    pointer.record_keyboard_focus(true);
    let mut s = state().with_pointer(pointer.clone());
    let mut snap = ShellSnapshot::default();
    assert_eq!(s.tick(0, &[key(KEY_ESCAPE)], &mut snap), Navigated::Stay);
    pointer.record_keyboard_focus(false);
    pointer.record_keyboard_focus(true);
    assert_eq!(s.tick(2_000_000_000, &[], &mut snap), Navigated::Stay);
}

#[test]
fn down_enter_exits_and_other_keys_and_releases_do_nothing() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    let release = mouse(InputKind::Key {
        scancode: KEY_ESCAPE,
        down: false,
    });
    assert_eq!(s.tick(0, &[key(4), release], &mut snap), Navigated::Stay);
    assert_eq!(
        s.tick(
            0,
            &[
                key(KEY_DOWN),
                key(KEY_DOWN),
                key(KEY_DOWN),
                key(KEY_KEYPAD_ENTER)
            ],
            &mut snap
        ),
        Navigated::Exit
    );
}

#[test]
fn mouse_clicks_buttons_and_x1_goes_back() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    let click = |[x, y]: [f32; 2]| {
        [
            mouse(InputKind::MouseMove { x, y }),
            mouse(InputKind::MouseButton {
                button: MouseButton::Left,
                down: true,
            }),
        ]
    };
    // The logo opens the buttons (ADR-0186); then Play goes to the song select.
    let (logo, _) = s.layout.logo_alone();
    s.tick(0, &click(logo), &mut snap);
    let later = 2_000_000_000;
    let AppScreen::Menu(menu) = s.stack().top() else {
        panic!("still on the menu");
    };
    assert!(menu.is_open());
    let play = menu.snapshot(&s.layout, later).buttons[0].rect.centre();
    s.tick(later, &click(play), &mut snap);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    assert!(snap.logo_flight.is_some());
    let x1 = mouse(InputKind::MouseButton {
        button: MouseButton::X1,
        down: true,
    });
    s.tick(later + 1_000_000_000 + SETTLE_NS, &[x1], &mut snap);
    assert!(matches!(s.stack().top(), AppScreen::Menu(_)));
}

#[test]
fn pointer_points_are_scaled_to_pixels() {
    // A 2x display: the layout is in pixels, events in points.
    let mut s = ShellState::new(Theme::default(), 2560.0, 1440.0, 2.0);
    let mut snap = ShellSnapshot::default();
    let ([x, y], _) = s.layout.logo_alone();
    let events = [
        mouse(InputKind::MouseMove {
            x: x / 2.0,
            y: y / 2.0,
        }),
        mouse(InputKind::MouseButton {
            button: MouseButton::Left,
            down: true,
        }),
    ];
    s.tick(0, &events, &mut snap);
    assert!(matches!(s.stack().top(), AppScreen::Menu(menu) if menu.is_open()));
}

fn songs(sets: &[(&str, &[&str])]) -> Vec<slam_library::scan::BeatmapSetEntry> {
    sets.iter()
        .map(|(dir, versions)| slam_library::scan::BeatmapSetEntry {
            dir: PathBuf::from(dir),
            artist: (*dir).to_owned(),
            title: (*dir).to_owned(),
            creator: "mapper".to_owned(),
            artist_unicode: String::new(),
            title_unicode: String::new(),
            source: String::new(),
            tags: String::new(),
            difficulties: versions
                .iter()
                .map(|v| slam_library::scan::DifficultyEntry {
                    path: PathBuf::from(dir).join(format!("{v}.osu")),
                    version: (*v).to_owned(),
                    overall_difficulty: 5.0,
                    approach_rate: 5.0,
                    circle_size: 4.0,
                    hp: 5.0,
                    background: None,
                    audio: String::new(),
                    preview_time: -1,
                    md5: [0; 16],
                    metadata: Default::default(),
                })
                .collect(),
        })
        .collect()
}

fn song_view(snap: &ShellSnapshot) -> &SongSelectSnapshot {
    match &snap.layers[0].as_ref().unwrap().view {
        ScreenView::SongSelect(view) => view,
        _ => panic!("song select is not on top"),
    }
}

#[test]
fn without_a_folder_the_song_select_says_so() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[key(KEY_ENTER)], &mut snap);
    s.tick(SETTLE_NS, &[], &mut snap);
    assert_eq!(song_view(&snap).status, SongSelectStatus::NoFolder);
    assert!(song_view(&snap).list.sets.is_empty());
}

#[test]
fn published_lists_reach_the_song_select_and_keys_move_through_them() {
    let (mut producer, link) = crate::songs::link();
    let mut s = state().with_songs(link);
    let mut snap = ShellSnapshot::default();
    assert_eq!(
        s.song_select().status(),
        SongSelectStatus::Scanning { sets: 0 }
    );
    let sets = songs(&[("a", &["Easy", "Hard"]), ("b", &["Insane"])]);
    producer
        .push(crate::songs::publish(
            &sets[..1],
            SongSelectStatus::Scanning { sets: 1 },
            Arc::from(""),
        ))
        .unwrap();
    // Only the newest of several waiting lists is taken.
    producer
        .push(crate::songs::publish(
            &sets,
            SongSelectStatus::Ready,
            Arc::from(""),
        ))
        .unwrap();
    s.tick(0, &[key(KEY_ENTER)], &mut snap);
    s.tick(SETTLE_NS, &[], &mut snap);
    let view = song_view(&snap);
    assert_eq!(view.status, SongSelectStatus::Ready);
    assert_eq!(view.list.sets.len(), 2);

    let keys = [key(KEY_DOWN), key(KEY_DOWN)];
    s.tick(SETTLE_NS + 1, &keys, &mut snap);
    assert_eq!(s.song_select().selected(), Some((1, 0)));
    assert_eq!(s.file(1, 0), Some(&PathBuf::from("b").join("Insane.osu")));
    s.tick(SETTLE_NS + 2, &[key(KEY_LEFT)], &mut snap);
    assert_eq!(s.song_select().selected(), Some((0, 0)));
    s.tick(SETTLE_NS + 3, &[key(KEY_END)], &mut snap);
    assert_eq!(s.song_select().selected(), Some((1, 0)));
    // The wheel scrolls without moving the selection.
    let wheel = mouse(InputKind::MouseWheel { x: 0.0, y: -3.0 });
    s.tick(SETTLE_NS + 4, &[wheel], &mut snap);
    assert_eq!(s.song_select().selected(), Some((1, 0)));

    // Back to the menu and in again: the list and selection stay.
    s.tick(SETTLE_NS + 5, &[key(KEY_ESCAPE)], &mut snap);
    assert!(matches!(s.stack().top(), AppScreen::Menu(_)));
    s.tick(3 * SETTLE_NS, &[key(KEY_ENTER)], &mut snap);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    assert_eq!(s.song_select().selected(), Some((1, 0)));
}

#[test]
fn p_opens_the_menu_then_plays_as_in_lazer() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    const KEY_P: u16 = 19;
    s.tick(0, &[key(KEY_P)], &mut snap);
    assert!(matches!(s.stack().top(), AppScreen::Menu(menu) if menu.is_open()));
    s.tick(1_000_000, &[key(KEY_P)], &mut snap);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
}

#[test]
fn menu_ignores_song_select_keys() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    let keys = [key(KEY_LEFT), key(KEY_PAGE_DOWN), key(KEY_END)];
    assert_eq!(s.tick(0, &keys, &mut snap), Navigated::Stay);
    assert!(matches!(s.stack().top(), AppScreen::Menu(menu) if !menu.is_open()));
}

#[test]
fn songs_flag_and_files() {
    let parse = |args: &[&str]| parse_args(args.iter().map(|s| s.to_string()));
    assert_eq!(parse(&[]), Ok(GameArgs::default()));
    assert_eq!(
        parse(&["--songs", "S"]).map(|a| a.songs),
        Ok(Some(PathBuf::from("S")))
    );
    assert!(parse(&["--songs"]).is_err());
    assert!(parse(&["--what"]).is_err());
    assert!(parse(&["notes.txt"]).is_err());
    assert_eq!(
        parse(&["/x/a.SLAMHUD", "--songs", "S", "b.osz"]),
        Ok(GameArgs {
            songs: Some(PathBuf::from("S")),
            open: vec![PathBuf::from("/x/a.SLAMHUD"), PathBuf::from("b.osz")],
        })
    );
}

/// A shell in the song select at rest over two published sets.
pub(super) fn in_song_select() -> (
    ShellState,
    Box<ShellSnapshot>,
    rtrb::Producer<crate::songs::Published>,
) {
    let (mut producer, link) = crate::songs::link();
    let mut s = state().with_songs(link);
    let mut snap = Box::<ShellSnapshot>::default();
    let sets = songs(&[("a", &["Easy", "Hard"]), ("b", &["Insane"])]);
    producer
        .push(crate::songs::publish(
            &sets,
            SongSelectStatus::Scanning { sets: 2 },
            Arc::from(""),
        ))
        .unwrap();
    s.tick(0, &[key(KEY_ENTER)], &mut snap);
    s.tick(SETTLE_NS, &[], &mut snap);
    (s, snap, producer)
}

#[test]
fn play_opens_on_the_beatmap_the_menu_plays() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(SETTLE_NS + 1, &[key(KEY_ESCAPE)], &mut snap);
    s.set_menu_track(Some((1, 0)));
    s.tick(3 * SETTLE_NS, &[key(KEY_ENTER)], &mut snap);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    assert_eq!(s.song_select().selected(), Some((1, 0)));
    // Without music the selection stays.
    s.tick(4 * SETTLE_NS, &[key(KEY_ESCAPE)], &mut snap);
    s.set_menu_track(None);
    s.tick(6 * SETTLE_NS, &[key(KEY_ENTER)], &mut snap);
    assert_eq!(s.song_select().selected(), Some((1, 0)));
}

#[test]
fn enter_asks_for_the_selected_difficulty_once() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(SETTLE_NS + 1, &[key(KEY_DOWN)], &mut snap);
    assert_eq!(s.take_play_request(), None);
    s.tick(SETTLE_NS + 2, &[key(KEY_ENTER)], &mut snap);
    assert!(s.is_loading());
    assert_eq!(s.song_select().status(), SongSelectStatus::Loading);
    assert_eq!(s.take_play_request(), Some((0, 1)));
    assert_eq!(s.take_play_request(), None);
    assert_eq!(s.file(0, 1), Some(&PathBuf::from("a").join("Hard.osu")));
}

#[test]
fn a_load_shows_over_new_lists_and_back_cancels_it_in_place() {
    let (mut s, mut snap, mut producer) = in_song_select();
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    assert!(s.is_loading());
    let sets = songs(&[("a", &["Easy", "Hard"]), ("b", &["Insane"])]);
    producer
        .push(crate::songs::publish(
            &sets,
            SongSelectStatus::Ready,
            Arc::from(""),
        ))
        .unwrap();
    s.tick(SETTLE_NS + 2, &[], &mut snap);
    assert_eq!(s.song_select().status(), SongSelectStatus::Loading);

    s.tick(SETTLE_NS + 3, &[key(KEY_ESCAPE)], &mut snap);
    assert!(!s.is_loading());
    assert_eq!(s.take_play_request(), None);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    // The library's status is back.
    assert_eq!(s.song_select().status(), SongSelectStatus::Ready);
}

#[test]
fn a_failed_load_returns_to_the_list() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    s.finish_loading(SETTLE_NS + 2, None);
    assert!(!s.is_loading());
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    assert_eq!(
        s.song_select().status(),
        SongSelectStatus::Scanning { sets: 2 }
    );
}

#[test]
fn the_play_screen_comes_in_ignores_screen_input_and_leaves() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    let start = 2 * SETTLE_NS;
    s.finish_loading(start, Some(1));
    assert_eq!(*s.stack().top(), AppScreen::Play(1));
    s.tick(start + SETTLE_NS, &[], &mut snap);
    assert!(matches!(
        snap.layers[0].as_ref().unwrap().view,
        ScreenView::Play(1)
    ));
    // Escape belongs to the play (it pauses there), not to the stack.
    s.tick(start + SETTLE_NS + 1, &[key(KEY_ESCAPE)], &mut snap);
    assert_eq!(*s.stack().top(), AppScreen::Play(1));

    s.leave_play(start + 2 * SETTLE_NS, None);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    // The play left from its menu stays up for a moment, its last picture frozen and
    // darkening (ADR-0249).
    s.tick(start + 2 * SETTLE_NS + 1, &[], &mut snap);
    let views: Vec<_> = snap.layers.iter().flatten().map(|l| &l.view).collect();
    assert_eq!(views.len(), 2);
    // Under the song select, which comes in over its last picture.
    assert!(matches!(views[0], ScreenView::Play(1)));
    assert!(matches!(views[1], ScreenView::SongSelect(_)));
    assert!(snap.play_exit < 0.1);
    // Gone to black, it leaves the layers; the song select comes in alone.
    s.tick(start + 2 * SETTLE_NS + 3 * SETTLE_NS / 4, &[], &mut snap);
    let views: Vec<_> = snap.layers.iter().flatten().map(|l| &l.view).collect();
    assert_eq!(views.len(), 1);
    assert!(matches!(views[0], ScreenView::SongSelect(_)));
    // Leaving twice does not leave the song select.
    s.leave_play(start + 2 * SETTLE_NS, None);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    assert!(!s.is_loading());
}

#[test]
fn each_play_comes_in_with_its_own_id() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    s.finish_loading(SETTLE_NS + 2, Some(1));
    s.leave_play(SETTLE_NS + 3, None);
    // The next play comes in while the first would still be sliding out.
    s.tick(SETTLE_NS + 4, &[key(KEY_ENTER)], &mut snap);
    assert_eq!(s.take_play_request(), Some((0, 0)));
    s.finish_loading(SETTLE_NS + 5, Some(2));
    s.tick(SETTLE_NS + 6, &[], &mut snap);
    let plays: Vec<u64> = snap
        .layers
        .iter()
        .flatten()
        .filter_map(|l| match l.view {
            ScreenView::Play(id) => Some(id),
            _ => None,
        })
        .collect();
    assert_eq!(plays, [2]);
}

#[test]
fn the_pointer_is_followed_under_the_play() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    s.finish_loading(SETTLE_NS + 2, Some(1));
    s.follow_pointer(&[mouse(InputKind::MouseMove { x: 12.0, y: 34.0 })]);
    assert_eq!(s.cursor, [12.0, 34.0]);
}

pub(super) fn results_data(id: u64) -> ResultsData {
    ResultsData {
        id,
        title: "artist - title [Hard]".to_owned(),
        score: 1_234_567,
        accuracy: 0.97,
        rank: slam_ui::results::Rank::S,
        stats: [slam_ui::results::ResultsStat::default(); StatKind::COUNT],
        combo: 10,
        max_combo: 12,
        mods: ResultsMods::default(),
        average_hit_error: None,
        average_hit_error_text: None,
        unstable_rate: None,
        extra: slam_ui::results::ResultsExtra::default(),
        header: Default::default(),
    }
}

/// A shell on the results of play 1, over the song select, with the song select's
/// difficulty `Hard` as the last play.
fn in_results() -> (
    ShellState,
    Box<ShellSnapshot>,
    rtrb::Producer<crate::songs::Published>,
    u64,
) {
    let (mut s, mut snap, producer) = in_song_select();
    s.tick(SETTLE_NS + 1, &[key(KEY_DOWN)], &mut snap);
    s.tick(SETTLE_NS + 2, &[key(KEY_ENTER)], &mut snap);
    assert_eq!(s.take_play_request(), Some((0, 1)));
    let start = 2 * SETTLE_NS;
    s.finish_loading(start, Some(1));
    let end = start + 2 * SETTLE_NS;
    s.leave_play(end, Some(results_data(1)));
    // Past the screen B's entrance: a press during it only skips it (ADR-0248).
    let settled = end + SETTLE_NS + 3_000_000_000;
    s.tick(settled, &[], &mut snap);
    (s, snap, producer, settled)
}

#[test]
fn a_passed_play_goes_to_the_results_and_a_failed_one_pops() {
    assert!(matches!(
        after_play(Some(results_data(1))),
        Nav::Replace(AppScreen::Results(_))
    ));
    assert!(matches!(after_play(None), Nav::Pop));
}

#[test]
fn results_replace_the_play_and_back_returns_to_the_song_select() {
    let (mut s, mut snap, _producer, now) = in_results();
    assert!(matches!(s.stack().top(), AppScreen::Results(_)));
    // Menu, song select, results: the play was replaced, not kept below.
    assert_eq!(s.stack().depth(), 3);
    let views: Vec<_> = snap.layers.iter().flatten().map(|l| &l.view).collect();
    assert_eq!(views.len(), 1);
    assert!(matches!(views[0], ScreenView::Results(r) if r.data.id == 1));
    assert_eq!(s.last_title(), "a - a [Hard]");

    // The track plays on under the results and stops on the way back.
    assert!(!s.take_track_stop());
    s.tick(now + 1, &[key(KEY_ESCAPE)], &mut snap);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    assert!(!s.is_loading());
    assert!(!s.take_retry_request());
    assert!(s.take_track_stop());
    assert!(!s.take_track_stop());
}

#[test]
fn retry_plays_the_same_beatmap_in_place_of_the_results() {
    let (mut s, mut snap, _producer, now) = in_results();
    s.tick(now + 1, &[key(KEY_R)], &mut snap);
    assert!(s.is_loading());
    assert!(s.take_retry_request());
    assert!(!s.take_retry_request());
    assert_eq!(s.last_file(), Some(&PathBuf::from("a").join("Hard.osu")));
    // Keys while loading do not ask again.
    s.tick(now + 2, &[key(KEY_R)], &mut snap);
    assert!(!s.take_retry_request());

    s.finish_loading(now + 3, Some(2));
    assert_eq!(*s.stack().top(), AppScreen::Play(2));
    assert_eq!(s.stack().depth(), 3);
    // Quitting that play lands on the song select, not on the old results.
    s.leave_play(now + 4, None);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    assert_eq!(s.stack().depth(), 2);
}

#[test]
fn back_while_the_retry_loads_cancels_it_and_stays_on_the_results() {
    let (mut s, mut snap, _producer, now) = in_results();
    s.tick(now + 1, &[key(KEY_R)], &mut snap);
    s.tick(now + 2, &[key(KEY_ESCAPE)], &mut snap);
    assert!(!s.is_loading());
    assert!(!s.take_retry_request());
    assert!(matches!(s.stack().top(), AppScreen::Results(_)));
    // Still on the results: the track plays on.
    assert!(!s.take_track_stop());
    // A failed load returns to the results as well.
    s.tick(now + 3, &[key(KEY_R)], &mut snap);
    s.finish_loading(now + 4, None);
    assert!(!s.is_loading());
    assert!(matches!(s.stack().top(), AppScreen::Results(_)));
}

#[test]
fn the_miss_browser_asks_for_a_preview_and_shows_it() {
    use slam_ui::results::misses::{MissEntry, MissKind};
    use slam_ui::results::preview::PreviewSource;
    let (mut s, mut snap, _producer, now) = in_results();
    let miss = MissEntry {
        kind: MissKind::Circle,
        object: 4,
        target_ms: 5_000.0,
        judgement_ms: 5_137.0,
        position: [256.0, 192.0],
        radius: 32.0,
        offset: Some(137.0),
        trajectory: vec![
            slam_ui::results::misses::CursorPoint {
                time: 4_600.0,
                position: [200.0, 192.0],
                held: false,
                pressed: false,
            },
            slam_ui::results::misses::CursorPoint {
                time: 5_400.0,
                position: [300.0, 192.0],
                held: false,
                pressed: false,
            },
        ],
        neighbours: Vec::new(),
    };
    let detail = Arc::new(slam_ui::results::board::ResultsDetail {
        misses: vec![miss.clone(), miss],
        miss_count: 2,
        replay_saved: true,
        ..Default::default()
    });
    s.details_tx
        .send(crate::results_detail::DetailMessage {
            id: 1,
            detail,
            replay: Some(PathBuf::from("play.osr")),
            practice: None,
        })
        .unwrap();
    s.take_results_details(now + 1);
    // Opens the browser from the misses card.
    let board = s.results_layout.board.expect("the screen B");
    let misses = board
        .find(slam_ui::results::board::Part::Card(
            slam_ui::results::board::Card::Misses,
        ))
        .unwrap();
    let browse = slam_ui::results::parts::misses_geometry(misses.size, board.scale).1;
    let [x, y] = misses.map.apply(browse.centre());
    let click = mouse(InputKind::MouseButton {
        button: MouseButton::Left,
        down: true,
    });
    s.tick(
        now + 1,
        &[mouse(InputKind::MouseMove { x, y }), click],
        &mut snap,
    );
    s.want_preview(now + 2);
    let request = s
        .take_preview_request()
        .expect("a preview of the first miss");
    assert_eq!(request.map, PathBuf::from("a").join("Hard.osu"));
    assert_eq!(request.replay, Some(PathBuf::from("play.osr")));
    assert_eq!(request.miss_ms, 5_000.0);
    // Asked once for the shown miss.
    s.want_preview(now + 3);
    assert!(s.take_preview_request().is_none());
    let source = |s: &ShellState| match s.stack().top() {
        AppScreen::Results(r) => r.browser().map(|b| b.source),
        _ => None,
    };
    assert_eq!(source(&s), Some(PreviewSource::Loading));
    // A stale answer changes nothing; the wanted one shows.
    s.preview_ready(request.id + 7, [-2000.0, 2000.0], now + 4);
    assert_eq!(source(&s), Some(PreviewSource::Loading));
    s.preview_ready(request.id, [-2000.0, 1500.0], now + 4);
    assert_eq!(
        source(&s),
        Some(PreviewSource::Ready {
            id: request.id,
            span: [-2000.0, 1500.0]
        })
    );
    // The next miss asks again, and a failure lets its saved cursor play.
    s.tick(now + 5, &[key(KEY_DOWN)], &mut snap);
    s.want_preview(now + 6);
    let next = s
        .take_preview_request()
        .expect("a preview of the second miss");
    assert_ne!(next.id, request.id);
    s.preview_failed(next.id, now + 7);
    assert_eq!(
        source(&s),
        Some(PreviewSource::Cursor {
            span: [-400.0, 400.0]
        })
    );
}

#[test]
fn the_results_buttons_are_clickable() {
    let (mut s, mut snap, _producer, now) = in_results();
    let click = mouse(InputKind::MouseButton {
        button: MouseButton::Left,
        down: true,
    });
    let board = s.results_layout.board.expect("the screen B");
    let retry = slam_ui::results::board::BarButton::Retry;
    let [x, y] = board.button(retry).unwrap().centre();
    s.tick(now + 1, &[mouse(InputKind::MouseMove { x, y })], &mut snap);
    let hovered = snap.layers.iter().flatten().find_map(|l| match &l.view {
        ScreenView::Results(r) => Some(r.bar_hover(u64::MAX)[retry as usize]),
        _ => None,
    });
    assert_eq!(hovered, Some(1.0));
    s.tick(now + 2, &[click], &mut snap);
    assert!(s.is_loading());
    assert!(s.take_retry_request());
    s.tick(now + 3, &[key(KEY_ESCAPE)], &mut snap);

    let [x, y] = board
        .button(slam_ui::results::board::BarButton::Back)
        .unwrap()
        .centre();
    s.tick(
        now + 4,
        &[mouse(InputKind::MouseMove { x, y }), click],
        &mut snap,
    );
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
}

/// A play host without a window or output: the mixer and decoder run unheard.
pub(super) struct HostFixture {
    pub(super) host: PlayHost,
    pub(super) scenes: rtrb::Consumer<(u64, PlayScene)>,
    _scene_trash: crate::loader::SceneTrash,
    _mixer: slam_audio::Mixer,
    _loader: crate::loader::LoaderThread,
    dir: PathBuf,
    /// Last: removes the folder once the loader thread is gone.
    _cleanup: RemoveDir,
}

/// Removes a folder when dropped, so that a fixture's host can move out of it.
struct RemoveDir(PathBuf);

impl Drop for RemoveDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An output's update-side handles and its mixer, without a device: tests run the
/// callback themselves.
pub(super) fn detached_audio() -> (Audio, slam_audio::Mixer) {
    let (mut mixer, mixer_handle) = slam_audio::mixer(&MixerConfig {
        sample_rate: SAMPLE_RATE,
        channels: CHANNELS,
        ..MixerConfig::default()
    })
    .unwrap();
    let (music, player) = slam_audio::music(&MusicConfig {
        sample_rate: SAMPLE_RATE,
        channels: CHANNELS,
        ..MusicConfig::default()
    })
    .unwrap();
    mixer.set_music(music).unwrap();
    let previews = [0, 1].map(|_| {
        let (music, preview) = slam_audio::music(&MusicConfig {
            sample_rate: SAMPLE_RATE,
            channels: CHANNELS,
            ..MusicConfig::default()
        })
        .unwrap();
        mixer.add_music(music).unwrap();
        preview
    });
    let audio = Audio {
        output: Arc::new(AudioPosition::new()),
        music: Arc::clone(player.position()),
        player,
        previews,
        mixer: mixer_handle,
        volumes: AppliedVolumes::new(Volumes::of(&Settings::default().audio)),
        sample_rate: SAMPLE_RATE,
        counters: Arc::default(),
        buffer_frames: 256,
        device: rows::OutputDevice::default(),
        substitute: false,
    };
    (audio, mixer)
}

/// A set whose map plays `count.wav` of the default skin when `with_track`.
pub(super) fn host(name: &str, with_track: bool) -> HostFixture {
    let dir = std::env::temp_dir().join(format!("slam-shell-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let data = Path::new(env!("CARGO_MANIFEST_DIR"));
    let map =
        std::fs::read_to_string(data.join("../slam-osu/tests/data/slider-samples.osu")).unwrap();
    let map = if with_track {
        std::fs::copy(
            data.join("../../assets/default-skin/count.wav"),
            dir.join("audio.wav"),
        )
        .unwrap();
        // Any line ending: the data may be checked out with CRLF.
        let map = map.replacen("[General]", "[General]\nAudioFilename: audio.wav", 1);
        assert!(map.contains("AudioFilename: audio.wav"));
        map
    } else {
        map
    };
    std::fs::write(dir.join("map.osu"), map).unwrap();
    let (loader, scene_trash, thread) = crate::loader::spawn(LoaderConfig {
        settings: PlaySettings::default(),
        limits: slam_render::Limits {
            max_texture_size: 4096,
            max_uniform_block_size: 16384,
            max_uniform_buffer_slots: 12,
            max_texture_slots: 16,
        },
        registry: Arc::new(FontRegistry::with_builtin()),
        localizer: Arc::new(Localizer::builtin().unwrap()),
        replays: Some(dir.join("replays")),
        scores: Some(dir.join("scores")),
        hud_layouts: None,
        details: None,
        previews: None,
    })
    .unwrap();
    let (audio, mixer) = detached_audio();
    let (scene_tx, scenes) = rtrb::RingBuffer::new(2);
    let (preview_tx, _previews) = rtrb::RingBuffer::new(2);
    let host = PlayHost {
        last_play: Box::default(),
        last_until_ns: 0,
        audio_feed: AudioFeed::new(Arc::default()),
        audio,
        output: None,
        requested: Settings::default().audio,
        switching: false,
        no_output: false,
        retry_output: false,
        told: None,
        retired: None,
        arriving: None,
        playing_rate: None,
        music_left: None,
        track: None,
        menu_music: MenuMusic::default(),
        play_on_menu: false,
        selection: (None, 0),
        music_at: None,
        music_files: Arc::default(),
        player_ms: 0.0,
        preview_speed: None,
        ui_sounds: ui_sounds::UiSoundPlayer::new(SAMPLE_RATE, None),
        loader,
        scenes: scene_tx,
        previews: preview_tx,
        win_key: WinKeyBlock::default(),
        menu_shown: false,
        restarts: 0,
        practising: false,
        pending: Pending::Idle,
        game: None,
        retiring: None,
        track_reset: false,
        next_request: 0,
        play_requested: None,
        reskin: Reskin::Idle,
        points: [1280.0, 720.0],
        play_origin: [0.0; 2],
        input: PlayInput::new(&Settings::default()),
        localizer: Arc::new(Localizer::builtin().unwrap()),
        intro_sounds: [None, None],
        intro_voices: [VoiceId::NONE; 2],
        first_track: None,
        goodbye: None,
        pause_menu: (
            crate::settings::PauseMenuStyle::Slam,
            1.0,
            slam_ui::theme::ColourScheme::Pink,
        ),
        effects: true,
        hold_ns: slam_play::hotkeys::HOLD_NS,
        practice: true,
        metronome: Default::default(),
        restart_animation: true,
        // The reskin tests wait for the menu (ADR-0096); a play that takes it at once sets
        // this (ADR-0202).
        reskin_now: false,
    };
    HostFixture {
        host,
        scenes,
        _scene_trash: scene_trash,
        _mixer: mixer,
        _loader: thread,
        _cleanup: RemoveDir(dir.clone()),
        dir,
    }
}

/// A shell in the song select listing the fixture's one map.
pub(super) fn listing(fixture: &HostFixture) -> (ShellState, ShellSnapshot) {
    let (mut producer, link) = crate::songs::link();
    let mut s = state().with_songs(link);
    let mut snap = ShellSnapshot::default();
    let mut sets = songs(&[("set", &["Normal"])]);
    sets[0].difficulties[0].path = fixture.dir.join("map.osu");
    producer
        .push(crate::songs::publish(
            &sets,
            SongSelectStatus::Ready,
            Arc::from(""),
        ))
        .unwrap();
    s.tick(0, &[key(KEY_ENTER)], &mut snap);
    s.tick(SETTLE_NS, &[], &mut snap);
    (s, snap)
}

/// Advances `host` until `done` or 20 s pass.
pub(super) fn advance_until(
    fixture: &mut HostFixture,
    s: &mut ShellState,
    mut now: u64,
    done: impl Fn(&PlayHost, &ShellState) -> bool,
) -> u64 {
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while !done(&fixture.host, s) {
        assert!(
            std::time::Instant::now() < deadline,
            "the host did not get there"
        );
        now += 1_000_000;
        fixture.host.advance(now, s);
        std::thread::sleep(Duration::from_millis(1));
    }
    now
}

#[test]
fn a_play_starts_with_its_scene_and_ends_back_in_the_list() {
    let mut fixture = host("start", true);
    let (mut s, mut snap) = listing(&fixture);
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    assert!(s.is_loading());
    let now = advance_until(&mut fixture, &mut s, SETTLE_NS + 1, |_, s| s.playing());
    assert_eq!(*s.stack().top(), AppScreen::Play(1));
    assert!(!s.is_loading());
    let (id, _scene) = fixture.scenes.pop().unwrap();
    assert_eq!(id, 1);
    assert!(fixture.host.game.is_some());

    // The player quits: sounds stop and the screen goes at once.
    fixture.host.game.as_mut().unwrap().ending = Ending::Sounds;
    fixture.host.advance(now + 1, &mut s);
    assert!(fixture.host.game.is_none());
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    // The session waits for the mixer to be idle long enough, then goes to the loader.
    assert!(fixture.host.retiring.is_some());
    fixture.host.advance(now + 2, &mut s);
    assert!(fixture.host.retiring.is_some());
    fixture.host.advance(now + 2 + VOICES_IDLE_NS, &mut s);
    assert!(fixture.host.retiring.is_none());
    assert!(matches!(fixture.host.pending, Pending::Idle));
}

#[test]
fn a_play_that_ends_resets_the_track_once_its_queue_takes_it() {
    let mut fixture = host("track-reset", true);
    let (mut s, mut snap) = listing(&fixture);
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    let now = advance_until(&mut fixture, &mut s, SETTLE_NS + 1, |_, s| s.playing());
    // While a play owns the track, its session gives it its sound.
    fixture.host.track_reset = true;
    fixture.host.advance(now + 1, &mut s);
    assert!(fixture.host.track_reset);
    fixture.host.track_reset = false;

    // No callback runs: fill the music queue, then quit.
    while fixture.host.audio.player.pause().is_ok() {}
    fixture.host.game.as_mut().unwrap().ending = Ending::Sounds;
    fixture.host.advance(now + 2, &mut s);
    assert!(fixture.host.game.is_none());
    assert!(
        fixture.host.track_reset,
        "the queue is full: tried again later"
    );
    fixture.host.advance(now + 3, &mut s);
    assert!(fixture.host.track_reset);
    // The callback takes the queued commands; the next tick resets the track.
    let mut out = vec![0.0f32; usize::from(CHANNELS) * 64];
    let info = slam_audio::CallbackInfo {
        frame: 0,
        timestamp_ns: 0,
        latency_ns: 0,
        sample_rate: SAMPLE_RATE,
        channels: CHANNELS,
    };
    slam_audio::AudioCallback::process(&mut fixture._mixer, &mut out, &info);
    fixture.host.advance(now + 4, &mut s);
    assert!(!fixture.host.track_reset);
}

#[test]
fn a_play_takes_its_beatmap_offset_and_keeps_it_when_it_ends() {
    let mut fixture = host("beatmap-offset", true);
    let map = fixture.dir.join("map.osu");
    let (mut s, mut snap) = listing(&fixture);
    s.beatmap_offsets.insert(map.clone(), -7.0);
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    let now = advance_until(&mut fixture, &mut s, SETTLE_NS + 1, |_, s| s.playing());
    let game = fixture.host.game.as_mut().unwrap();
    assert_eq!(game.session.beatmap_offset(), -7.0);

    // The play's offset goes back when it ends.
    s.beatmap_offsets.clear();
    fixture.host.game.as_mut().unwrap().ending = Ending::Sounds;
    fixture.host.advance(now + 1, &mut s);
    assert!(fixture.host.game.is_none());
    assert_eq!(s.beatmap_offsets.get(&map), Some(&-7.0));
    // Too short a play to match the offset to.
    assert!(s.last_plays.is_empty());
}

#[test]
fn a_track_that_does_not_open_returns_to_the_list() {
    let mut fixture = host("no-track", false);
    let (mut s, mut snap) = listing(&fixture);
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    advance_until(&mut fixture, &mut s, SETTLE_NS + 1, |_, s| !s.is_loading());
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    assert!(fixture.host.game.is_none());
    assert!(matches!(fixture.host.pending, Pending::Idle));
    assert!(fixture.scenes.pop().is_err());
}

#[test]
fn back_while_preparing_drops_the_play() {
    let mut fixture = host("cancel", true);
    let (mut s, mut snap) = listing(&fixture);
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    fixture.host.advance(SETTLE_NS + 2, &mut s);
    assert!(matches!(fixture.host.pending, Pending::Preparing(1)));
    s.tick(SETTLE_NS + 3, &[key(KEY_ESCAPE)], &mut snap);
    assert!(!s.is_loading());
    // The preparation comes back and is freed; nothing starts.
    advance_until(&mut fixture, &mut s, SETTLE_NS + 3, |h, _| {
        matches!(h.pending, Pending::Idle)
    });
    for t in 0..50 {
        fixture.host.advance(SETTLE_NS + 100_000_000 + t, &mut s);
    }
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    assert!(fixture.host.game.is_none());
    assert!(fixture.scenes.pop().is_err());
}

#[test]
fn the_play_goes_when_the_results_show_or_the_player_quits() {
    for state in [PlayState::Results, PlayState::Exited] {
        assert!(play_over(state), "{state:?}");
    }
    for state in [
        PlayState::Waiting,
        PlayState::Playing,
        PlayState::Paused,
        PlayState::Resuming,
        PlayState::Failing,
        PlayState::Failed,
        PlayState::Passed,
    ] {
        assert!(!play_over(state), "{state:?}");
    }
}

#[test]
fn the_windows_key_is_blocked_only_while_playing() {
    // As lazer's `LocalUserPlayingState.Playing`: not paused, resuming, in a break, failed
    // or passed.
    for state in [PlayState::Waiting, PlayState::Playing] {
        assert!(blocks_win_key(state, false), "{state:?}");
        assert!(!blocks_win_key(state, true), "{state:?} in a break");
    }
    for state in [
        PlayState::Paused,
        PlayState::Resuming,
        PlayState::Failing,
        PlayState::Failed,
        PlayState::Passed,
        PlayState::Results,
        PlayState::Exited,
    ] {
        assert!(!blocks_win_key(state, false), "{state:?}");
    }
}

#[test]
fn the_host_plays_the_intro_sound_when_the_intro_starts() {
    let mut fixture = host("intro", false);
    fixture.host.intro_sounds = crate::menu_sounds::load_intro(true, SAMPLE_RATE)
        .map(|sample| sample.expect("decodes").map(Arc::new));
    assert!(fixture.host.intro_sounds.iter().all(Option::is_some));
    let mut s = state().with_intro(IntroKind::Rifts, Arc::new(AtomicBool::new(true)));
    let mut snap = ShellSnapshot::default();
    let plays = fixture.host.audio.mixer.queued_plays();
    s.tick(0, &[], &mut snap);
    fixture.host.advance(1, &mut s);
    // The effects and the speech.
    assert_eq!(fixture.host.audio.mixer.queued_plays(), plays + 2);
    assert!(!fixture.host.intro_voices.contains(&VoiceId::NONE));
    // Once only.
    fixture.host.advance(2, &mut s);
    assert_eq!(fixture.host.audio.mixer.queued_plays(), plays + 2);
}

#[test]
fn without_its_sound_the_intro_plays_nothing() {
    let mut fixture = host("intro-silent", false);
    let mut s = state().with_intro(IntroKind::Rifts, Arc::new(AtomicBool::new(true)));
    let mut snap = ShellSnapshot::default();
    let plays = fixture.host.audio.mixer.queued_plays();
    s.tick(0, &[], &mut snap);
    fixture.host.advance(1, &mut s);
    assert_eq!(fixture.host.audio.mixer.queued_plays(), plays);
    s.tick(2, &[key(KEY_ENTER)], &mut snap);
    fixture.host.advance(3, &mut s);
    // The press that skips it is heard, as any other (ADR-0254).
    assert_eq!(fixture.host.audio.mixer.queued_plays(), plays + 1);
    assert_eq!(fixture.host.intro_voices, [VoiceId::NONE; 2]);
}

#[test]
fn the_host_blocks_the_windows_key_while_playing() {
    let mut fixture = host("win-key", false);
    let block = WinKeyBlock::default();
    fixture.host.win_key = block.clone();
    let mut snapshot = PlaySnapshot {
        state: PlayState::Playing,
        is_break_time: false,
        ..PlaySnapshot::default()
    };
    fixture.host.follow_play(&snapshot);
    assert!(block.is_blocked());
    snapshot.state = PlayState::Paused;
    fixture.host.follow_play(&snapshot);
    assert!(!block.is_blocked());
    // Switched off in the pause: playing on does not block.
    let mut settings = Settings::default();
    settings.gameplay.disable_win_key = false;
    fixture.host.apply_settings(&settings, false, 1.0);
    snapshot.state = PlayState::Playing;
    fixture.host.follow_play(&snapshot);
    assert!(!block.is_blocked());
    settings.gameplay.disable_win_key = true;
    fixture.host.apply_settings(&settings, false, 1.0);
    fixture.host.follow_play(&snapshot);
    assert!(block.is_blocked());
}

#[test]
fn the_windows_key_setting_applies_at_once() {
    let mut settings = Settings::default();
    assert!(PlayInput::new(&settings).disable_win_key);
    settings.gameplay.disable_win_key = false;
    assert!(!PlayInput::new(&settings).disable_win_key);
}

#[test]
fn changed_settings_reskin_the_running_play_in_its_menu() {
    let mut fixture = host("reskin", true);
    let (mut s, mut snap) = listing(&fixture);
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    let now = advance_until(&mut fixture, &mut s, SETTLE_NS + 1, |_, s| s.playing());
    let (id, _) = fixture.scenes.pop().expect("the play's scene");
    let loaded_with = fixture.host.game.as_ref().unwrap().options.clone().unwrap();
    // Closed with no change: nothing is asked.
    s.settings_changed = true;
    fixture.host.advance(now + 1, &mut s);
    assert!(matches!(fixture.host.reskin, Reskin::Idle));
    // A look changed: the play is prepared again, and waits for its menu.
    s.settings.gameplay.hit_lighting = !s.settings.gameplay.hit_lighting;
    s.settings_changed = true;
    let now = advance_until(&mut fixture, &mut s, now + 2, |h, _| {
        matches!(h.reskin, Reskin::Ready(..))
    });
    for t in 1..20 {
        fixture.host.advance(now + t, &mut s);
    }
    assert!(matches!(fixture.host.reskin, Reskin::Ready(..)));
    assert!(fixture.scenes.pop().is_err());
    // In the pause menu it takes the new scene, under the same id, and the new options.
    fixture.host.menu_shown = true;
    fixture.host.advance(now + 30, &mut s);
    assert!(matches!(fixture.host.reskin, Reskin::Idle));
    let (again, _) = fixture.scenes.pop().expect("the new scene");
    assert_eq!(again, id);
    let game = fixture.host.game.as_ref().unwrap();
    let options = game.options.as_ref().unwrap();
    assert_ne!(options.hit_lighting, loaded_with.hit_lighting);
    assert_eq!(options.mods, loaded_with.mods);
    // The attempt goes on: the same session.
    assert_eq!(game.id, id);
}

#[test]
fn a_skin_changed_on_disk_reskins_the_running_play_in_its_menu() {
    use crate::skin_watch::{Changes, SkinWatch};
    let mut fixture = host("reskin-disk", true);
    let (s, mut snap) = listing(&fixture);
    let mut s = s.with_skin_watch(SkinWatch::detached());
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    let now = advance_until(&mut fixture, &mut s, SETTLE_NS + 1, |_, s| s.playing());
    let (id, _) = fixture.scenes.pop().expect("the play's scene");
    let loaded_with = fixture.host.game.as_ref().unwrap().options.clone().unwrap();
    // Nothing changed on disk: nothing is asked.
    s.follow_skins();
    fixture.host.advance(now + 1, &mut s);
    assert!(matches!(fixture.host.reskin, Reskin::Idle));
    // A file of the skin changed, nothing in the settings: prepared again all the same.
    s.skin_watch.as_ref().unwrap().bump(Changes {
        list: false,
        skin: true,
    });
    s.follow_skins();
    let now = advance_until(&mut fixture, &mut s, now + 2, |h, _| {
        matches!(h.reskin, Reskin::Ready(..))
    });
    assert!(fixture.scenes.pop().is_err(), "waits for the menu");
    fixture.host.menu_shown = true;
    fixture.host.advance(now + 1, &mut s);
    assert!(matches!(fixture.host.reskin, Reskin::Idle));
    let (again, _) = fixture.scenes.pop().expect("the new scene");
    assert_eq!(again, id);
    let options = fixture.host.game.as_ref().unwrap().options.clone().unwrap();
    assert_eq!(options.skin_generation, loaded_with.skin_generation + 1);
    assert_eq!(
        options,
        PlayOptions {
            skin_generation: options.skin_generation,
            ..loaded_with
        }
    );
    // Taken: the panel closing with nothing changed asks for nothing more.
    s.settings_changed = true;
    fixture.host.advance(now + 2, &mut s);
    assert!(matches!(fixture.host.reskin, Reskin::Idle));
}

#[test]
fn a_skin_changed_while_the_play_loads_reskins_it_once_on() {
    use crate::skin_watch::{Changes, SkinWatch};
    let mut fixture = host("reskin-loading", true);
    let (s, mut snap) = listing(&fixture);
    let mut s = s.with_skin_watch(SkinWatch::detached());
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    // The play is asked for with the skin as it was...
    fixture.host.advance(SETTLE_NS + 1, &mut s);
    let asked = fixture.host.play_requested.clone();
    assert_eq!(asked.map(|(_, o, _)| o.skin_generation), Some(0));
    // ...and the skin changes before it is on.
    s.skin_watch.as_ref().unwrap().bump(Changes {
        list: false,
        skin: true,
    });
    s.follow_skins();
    let now = advance_until(&mut fixture, &mut s, SETTLE_NS + 2, |_, s| s.playing());
    let _ = fixture.scenes.pop();
    advance_until(
        &mut fixture,
        &mut s,
        now + 1,
        |h, _| matches!(h.reskin, Reskin::Ready(_, ref o, _) if o.skin_generation == 1),
    );
}

#[test]
fn a_skin_changed_on_disk_is_a_new_menu_skin() {
    use crate::skin_watch::{Changes, SkinWatch, Target};
    let mut s = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0)
        .with_skin_watch(SkinWatch::detached());
    s.settings.paths.songs = Some(PathBuf::from("/osu/Songs"));
    s.settings.skin.name = Some("Mine".to_owned());
    s.follow_skins();
    assert_eq!(
        s.skin_watch.as_ref().unwrap().target(),
        &Target {
            root: Some(PathBuf::from("/osu/Skins")),
            skin: Some("Mine".to_owned()),
            profile: None,
        }
    );
    let first = s.menu_skin().cloned().unwrap();
    s.follow_skins();
    let same = s.menu_skin().cloned().unwrap();
    assert!(
        Arc::ptr_eq(&first, &same),
        "nothing changed: the same folder"
    );
    // A new list alone does not reload the skin.
    s.skin_watch.as_ref().unwrap().bump(Changes {
        list: true,
        skin: false,
    });
    s.follow_skins();
    assert!(Arc::ptr_eq(&first, s.menu_skin().unwrap()));
    assert!(!s.settings_changed);
    s.skin_watch.as_ref().unwrap().bump(Changes {
        list: false,
        skin: true,
    });
    s.follow_skins();
    let reloaded = s.menu_skin().cloned().unwrap();
    assert!(!Arc::ptr_eq(&first, &reloaded), "reloaded: a new folder");
    assert_eq!(first, reloaded);
    assert!(s.take_settings_changed());
    // Another skin is watched instead.
    s.settings.skin.name = Some("Other".to_owned());
    s.follow_skins();
    assert_eq!(
        s.skin_watch.as_ref().unwrap().target().skin.as_deref(),
        Some("Other")
    );
}

#[test]
fn a_new_look_goes_into_the_running_play_at_once_when_asked() {
    let mut fixture = host("reskin-now", true);
    fixture.host.reskin_now = true;
    let (mut s, mut snap) = listing(&fixture);
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    let now = advance_until(&mut fixture, &mut s, SETTLE_NS + 1, |_, s| s.playing());
    let (id, _) = fixture.scenes.pop().expect("the play's scene");
    s.settings.gameplay.hit_lighting = !s.settings.gameplay.hit_lighting;
    s.settings_changed = true;
    // No menu shown: the play takes the new scene as soon as it is prepared (ADR-0202).
    assert!(!fixture.host.menu_shown);
    let wanted = s.settings.gameplay.hit_lighting;
    let now = advance_until(&mut fixture, &mut s, now + 1, |h, _| {
        matches!(h.reskin, Reskin::Idle)
            && h.game
                .as_ref()
                .and_then(|g| g.options.as_ref())
                .is_some_and(|o| o.hit_lighting == wanted)
    });
    let (again, _) = fixture
        .scenes
        .pop()
        .expect("the new scene, in the middle of the play");
    assert_eq!(again, id);
    let game = fixture.host.game.as_ref().unwrap();
    assert_eq!(game.id, id);
    assert_eq!(game.ending, Ending::Playing);
    // With the menu timing it waits again.
    fixture.host.reskin_now = false;
    s.settings.gameplay.hit_lighting = !s.settings.gameplay.hit_lighting;
    s.settings_changed = true;
    let now = advance_until(&mut fixture, &mut s, now + 1, |h, _| {
        matches!(h.reskin, Reskin::Ready(..))
    });
    fixture.host.advance(now + 1, &mut s);
    assert!(matches!(fixture.host.reskin, Reskin::Ready(..)));
    assert!(fixture.scenes.pop().is_err());
}

/// A play on its way to a reskin that is ready: returns the time and the play's id.
fn ready_reskin(fixture: &mut HostFixture, s: &mut ShellState, snap: &mut ShellSnapshot) -> u64 {
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], snap);
    let now = advance_until(fixture, s, SETTLE_NS + 1, |_, s| s.playing());
    let _ = fixture.scenes.pop();
    s.settings.gameplay.hit_lighting = !s.settings.gameplay.hit_lighting;
    s.settings_changed = true;
    advance_until(fixture, s, now + 1, |h, _| {
        matches!(h.reskin, Reskin::Ready(..))
    })
}

#[test]
fn a_reskin_waits_for_room_for_its_scene() {
    let mut fixture = host("reskin-full", true);
    let (mut s, mut snap) = listing(&fixture);
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    let now = advance_until(&mut fixture, &mut s, SETTLE_NS + 1, |_, s| s.playing());
    // The draw thread takes no scene in this test: the play's own and a first reskin's
    // fill the ring of two.
    fixture.host.menu_shown = true;
    s.settings.gameplay.hit_lighting = !s.settings.gameplay.hit_lighting;
    s.settings_changed = true;
    let now = advance_until(&mut fixture, &mut s, now + 1, |h, _| {
        matches!(h.reskin, Reskin::Idle) && h.scenes.slots() == 0
    });
    let options = fixture.host.game.as_ref().unwrap().options.clone();
    s.settings.gameplay.cursor_trail = !s.settings.gameplay.cursor_trail;
    s.settings_changed = true;
    let now = advance_until(&mut fixture, &mut s, now + 1, |h, _| {
        matches!(h.reskin, Reskin::Ready(..))
    });
    // No room: neither the samples nor the scene change.
    for t in 1..10 {
        fixture.host.advance(now + t, &mut s);
    }
    assert!(matches!(fixture.host.reskin, Reskin::Ready(..)));
    assert_eq!(fixture.host.game.as_ref().unwrap().options, options);
    // Taken: it goes through.
    while fixture.scenes.pop().is_ok() {}
    fixture.host.advance(now + 20, &mut s);
    assert!(matches!(fixture.host.reskin, Reskin::Idle));
    assert!(fixture.scenes.pop().is_ok());
    assert_ne!(fixture.host.game.as_ref().unwrap().options, options);
}

#[test]
fn settings_back_to_the_plays_own_cancel_the_reskin() {
    let mut fixture = host("reskin-back", true);
    let (mut s, mut snap) = listing(&fixture);
    let now = ready_reskin(&mut fixture, &mut s, &mut snap);
    s.settings.gameplay.hit_lighting = !s.settings.gameplay.hit_lighting;
    s.settings_changed = true;
    fixture.host.advance(now + 1, &mut s);
    assert!(matches!(fixture.host.reskin, Reskin::Idle));
    fixture.host.menu_shown = true;
    fixture.host.advance(now + 2, &mut s);
    assert!(fixture.scenes.pop().is_err());
}

#[test]
fn a_reskin_of_another_beatmap_file_is_dropped() {
    let mut fixture = host("reskin-hash", true);
    let (mut s, mut snap) = listing(&fixture);
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    let now = advance_until(&mut fixture, &mut s, SETTLE_NS + 1, |_, s| s.playing());
    let _ = fixture.scenes.pop();
    // As if the file changed on disk after the play started.
    let game = fixture.host.game.as_mut().unwrap();
    let mut beatmap = (*game.beatmap).clone();
    beatmap.hash = "changed".into();
    game.beatmap = Arc::new(beatmap);
    s.settings.gameplay.hit_lighting = !s.settings.gameplay.hit_lighting;
    s.settings_changed = true;
    fixture.host.advance(now + 1, &mut s);
    assert!(matches!(fixture.host.reskin, Reskin::Preparing(..)));
    let now = advance_until(&mut fixture, &mut s, now + 2, |h, _| {
        matches!(h.reskin, Reskin::Idle)
    });
    fixture.host.menu_shown = true;
    for t in 1..50 {
        fixture.host.advance(now + t, &mut s);
    }
    assert!(matches!(fixture.host.reskin, Reskin::Idle));
    assert!(fixture.scenes.pop().is_err());
}

#[test]
fn a_reskin_for_an_ended_play_is_dropped() {
    let mut fixture = host("reskin-ended", true);
    let (mut s, mut snap) = listing(&fixture);
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    let now = advance_until(&mut fixture, &mut s, SETTLE_NS + 1, |_, s| s.playing());
    let _ = fixture.scenes.pop();
    s.settings.gameplay.hit_lighting = !s.settings.gameplay.hit_lighting;
    s.settings_changed = true;
    let now = advance_until(&mut fixture, &mut s, now + 1, |h, _| {
        matches!(h.reskin, Reskin::Ready(..))
    });
    // The play goes before its menu shows: the preparation is freed, never applied.
    fixture.host.game = None;
    fixture.host.advance(now + 1, &mut s);
    assert!(matches!(fixture.host.reskin, Reskin::Idle));
    assert!(fixture.scenes.pop().is_err());
}

#[test]
fn a_play_takes_its_input_from_the_settings() {
    let mut fixture = host("settings-input", true);
    let mut settings = Settings::default();
    settings.gameplay.mouse_buttons = false;
    fixture.host.input = PlayInput::new(&settings);
    let (mut s, mut snap) = listing(&fixture);
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    advance_until(&mut fixture, &mut s, SETTLE_NS + 1, |_, s| s.playing());
    let game = fixture.host.game.as_ref().unwrap();
    assert!(game.session.input().mouse_buttons_disabled());
}

#[test]
fn play_input_follows_the_settings() {
    let defaults = PlayInput::new(&Settings::default());
    assert_eq!(defaults.bindings, Bindings::default());
    assert!(defaults.mouse_buttons);
    assert_eq!(defaults.offsets, Offsets::default());

    let mut settings = Settings::default();
    settings.timing.global_offset_ms = -25.0;
    settings.input.bindings = Bindings::new(&Bindings::default().as_slice()[..1]);
    settings.gameplay.mouse_buttons = false;
    let input = PlayInput::new(&settings);
    assert_eq!(input.offsets.global_ms, -25.0);
    assert_eq!(input.offsets.beatmap_ms, 0.0);
    assert_eq!(
        input.bindings.as_slice(),
        &Bindings::default().as_slice()[..1]
    );
    assert!(!input.mouse_buttons);
}

#[test]
fn the_songs_flag_overrides_the_file() {
    let mut settings = Settings::default();
    settings.paths.songs = Some("/from/file".into());
    let kept = with_songs(settings.clone(), None);
    assert_eq!(kept.paths.songs.as_deref(), Some(Path::new("/from/file")));
    let flag = with_songs(settings, Some("/from/flag".into()));
    assert_eq!(flag.paths.songs.as_deref(), Some(Path::new("/from/flag")));
}

#[test]
fn changed_settings_reach_the_audio_and_the_next_play() {
    let mut fixture = host("live", false);
    let mut settings = Settings::default();
    settings.audio.master_volume = 0.5;
    settings.audio.hitsound_volume = 0.25;
    settings.audio.hitsound_delay = crate::settings::HitsoundDelay::Stable;
    settings.timing.global_offset_ms = -12.0;
    settings.gameplay.mouse_buttons = !settings.gameplay.mouse_buttons;
    settings.input.clear(Actions::SMOKE, 0);
    fixture.host.apply_settings(&settings, false, 1.0);
    let host = &fixture.host;
    assert_eq!(
        host.audio.volumes,
        AppliedVolumes::new(Volumes::of(&settings.audio))
    );
    assert_eq!(host.input.offsets.global_ms, -12.0);
    assert_eq!(host.input.mouse_buttons, settings.gameplay.mouse_buttons);
    assert_eq!(host.input.bindings, settings.input.bindings);
    assert_ne!(host.input.bindings, Bindings::default());
}

#[test]
fn a_changed_output_is_asked_of_the_output_thread_once() {
    let mut fixture = host("output-ask", false);
    let (link, mut ends) = output::test_link();
    fixture.host.output = Some(link);
    let mut settings = Settings::default();
    // Volumes alone keep the output.
    settings.audio.master_volume = 0.5;
    fixture.host.apply_settings(&settings, false, 1.0);
    assert!(ends.requests.pop().is_err());
    settings.audio.device = Some("hdmi".into());
    fixture.host.apply_settings(&settings, false, 1.0);
    assert!(fixture.host.switching);
    assert!(matches!(
        ends.requests.pop(),
        Ok(Request::Open(a)) if a.device.as_deref() == Some("hdmi")
    ));
    // Asked once, however long it takes.
    fixture.host.apply_settings(&settings, false, 1.0);
    assert!(ends.requests.pop().is_err());
    // An output that did not open is not asked for again until the settings change.
    assert!(
        ends.opened
            .push(output::Opened::Lost(output::Reason::Busy))
            .is_ok()
    );
    let mut s = state();
    fixture.host.advance(1, &mut s);
    assert!(!fixture.host.switching);
    fixture.host.apply_settings(&settings, false, 1.0);
    assert!(ends.requests.pop().is_err());
    settings.audio.buffer_frames *= 2;
    fixture.host.apply_settings(&settings, false, 1.0);
    assert!(matches!(ends.requests.pop(), Ok(Request::Open(_))));
}

/// Runs `mixer`'s callback for `buffers` buffers of 64 frames from stream frame `frame`;
/// the frame after them.
fn run_callback(mixer: &mut slam_audio::Mixer, mut frame: u64, buffers: usize) -> u64 {
    let mut out = vec![0.0f32; usize::from(CHANNELS) * 64];
    for _ in 0..buffers {
        let info = slam_audio::CallbackInfo {
            frame,
            timestamp_ns: 0,
            latency_ns: 0,
            sample_rate: SAMPLE_RATE,
            channels: CHANNELS,
        };
        slam_audio::AudioCallback::process(mixer, &mut out, &info);
        frame += 64;
        std::thread::sleep(Duration::from_millis(1));
    }
    frame
}

#[test]
fn a_new_output_plays_the_track_on_from_where_the_old_one_left_it() {
    let mut fixture = host("output-switch", true);
    let track = fixture.dir.join("audio.wav");
    let player = &mut fixture.host.audio.player;
    player.set_rate(1.5).unwrap();
    let generation = player.load(TrackSource::File(track.clone())).unwrap();
    fixture.host.track = Some(track);
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let mut frame = 0;
    loop {
        assert!(
            std::time::Instant::now() < deadline,
            "the track did not load"
        );
        frame = run_callback(&mut fixture._mixer, frame, 1);
        match fixture.host.audio.player.poll_event() {
            Some(MusicEvent::Loaded { generation: g, .. }) if g == generation => break,
            Some(MusicEvent::Failed { .. }) => panic!("the track did not load"),
            _ => {}
        }
    }
    fixture.host.audio.player.play().unwrap();
    // The decoder thread fills the track's buffer at its own pace: on a slow machine the
    // first buffers after `play` may still find it empty (an underrun stops the anchor).
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let left = loop {
        assert!(
            std::time::Instant::now() < deadline,
            "the track did not start"
        );
        frame = run_callback(&mut fixture._mixer, frame, 1);
        fixture
            .host
            .audio
            .output
            .publish(slam_audio::PositionSnapshot {
                frame,
                timestamp_ns: 1,
                latency_ns: 0,
                sample_rate: SAMPLE_RATE,
            });
        if let Some((left, true)) = output::resume_point(
            fixture.host.audio.output.read(),
            fixture.host.audio.music.read(),
            SAMPLE_RATE,
        ) && left > 0
        {
            break left;
        }
    };

    let (link, mut ends) = output::test_link();
    fixture.host.output = Some(link);
    fixture.host.switching = true;
    let (new, mut new_mixer) = detached_audio();
    assert!(
        ends.opened
            .push(output::Opened::Asked(Box::new(new)))
            .is_ok()
    );
    let mut s = state();
    fixture.host.advance(1, &mut s);
    assert!(!fixture.host.switching);
    assert!(matches!(ends.requests.pop(), Ok(Request::Retire(_))));
    let player = &fixture.host.audio.player;
    assert_eq!(player.rate(), 1.5);

    // The new output plays the same track on from there.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let mut frame = 0;
    loop {
        assert!(
            std::time::Instant::now() < deadline,
            "the track did not go on"
        );
        frame = run_callback(&mut new_mixer, frame, 1);
        let _ = fixture.host.audio.player.poll_event();
        if let Some(music) = fixture.host.audio.music.read()
            && music.generation == fixture.host.audio.player.generation()
            && music.anchor.moves()
        {
            assert!(music.anchor.track_frame >= left as f64, "{music:?}");
            assert!(
                music.anchor.track_frame < left as f64 + 48_000.0,
                "{music:?}"
            );
            break;
        }
    }
}

#[test]
fn the_output_switches_only_after_a_play_in_preparation() {
    let mut fixture = host("output-prepare", true);
    let (link, mut ends) = output::test_link();
    fixture.host.output = Some(link);
    fixture.host.switching = true;
    // Its samples are being prepared at the old output's rate (ADR-0102).
    fixture.host.pending = Pending::Preparing(1);
    let (mut new, _new_mixer) = detached_audio();
    new.sample_rate = 44_100;
    assert!(
        ends.opened
            .push(output::Opened::Asked(Box::new(new)))
            .is_ok()
    );
    let mut s = state();
    fixture.host.switch_output(1, &mut state());
    assert!(fixture.host.switching);
    assert_eq!(fixture.host.audio.sample_rate, SAMPLE_RATE);
    // The preparation failed or was dropped: the switch goes ahead.
    fixture.host.pending = Pending::Idle;
    fixture.host.advance(1, &mut s);
    assert!(!fixture.host.switching);
    assert_eq!(fixture.host.audio.sample_rate, 44_100);
    // The output thread heard of the play and of its end.
    assert!(matches!(
        ends.requests.pop(),
        Ok(Request::Playing(Some(SAMPLE_RATE)))
    ));
    assert!(matches!(ends.requests.pop(), Ok(Request::Playing(None))));
    assert!(matches!(ends.requests.pop(), Ok(Request::Retire(_))));
}

#[test]
fn no_play_starts_while_the_output_switches() {
    let mut fixture = host("output-wait", true);
    let (link, _ends) = output::test_link();
    fixture.host.output = Some(link);
    fixture.host.switching = true;
    let (mut s, mut snap) = listing(&fixture);
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    fixture.host.advance(SETTLE_NS + 2, &mut s);
    assert!(!s.is_loading());
    assert!(matches!(fixture.host.pending, Pending::Idle));
}

#[test]
fn no_play_starts_without_an_output_until_one_opens() {
    let mut fixture = host("output-lost", true);
    let (link, mut ends) = output::test_link();
    fixture.host.output = Some(link);
    fixture.host.switching = true;
    assert!(
        ends.opened
            .push(output::Opened::Lost(output::Reason::Busy))
            .is_ok()
    );
    let (mut s, mut snap) = listing(&fixture);
    fixture.host.advance(SETTLE_NS + 1, &mut s);
    assert!(fixture.host.no_output && !fixture.host.switching);
    assert!(!song_view(&snap).no_audio);
    s.tick(SETTLE_NS + 2, &[key(KEY_ENTER)], &mut snap);
    fixture.host.advance(SETTLE_NS + 3, &mut s);
    assert!(!s.is_loading());
    // The song select says why nothing started (#317).
    s.tick(SETTLE_NS + 3, &[], &mut snap);
    assert!(song_view(&snap).no_audio);
    // The previous output, opened again, brings the plays back.
    fixture.host.switching = true;
    let (audio, _mixer) = detached_audio();
    assert!(
        ends.opened
            .push(output::Opened::Previous(
                Box::new(audio),
                output::Reason::Busy
            ))
            .is_ok()
    );
    fixture.host.advance(SETTLE_NS + 4, &mut s);
    assert!(!fixture.host.no_output && !fixture.host.switching);
    assert!(matches!(ends.requests.pop(), Ok(Request::Retire(_))));
    s.tick(SETTLE_NS + 4, &[], &mut snap);
    assert!(!song_view(&snap).no_audio);
}

fn last_notice(s: &ShellState) -> Option<(u8, String)> {
    let record = s.notifications.history.records().first()?;
    Some((record.variant, record.detail.clone().unwrap_or_default()))
}

/// The output fails while open: told once, the plays stop, and closing the settings asks
/// for an output again though nothing changed (ADR-0318).
#[test]
fn a_failed_output_is_told_once_and_asked_for_again_as_the_settings_close() {
    use crate::import::{TOAST_AUDIO_FAILED, TOAST_AUDIO_LOST};
    let mut fixture = host("output-failed", false);
    let (link, mut ends) = output::test_link();
    fixture.host.output = Some(link);
    let settings = Settings::default();
    let mut s = state();
    s.set_localizer(Arc::new(Localizer::builtin().unwrap()));
    let mut snap = ShellSnapshot::default();
    let counters = Arc::clone(&fixture.host.audio.counters);
    counters.failed.store(true, Ordering::Relaxed);
    for now in 1..4 {
        fixture.host.advance(now, &mut s);
        s.tick(now, &[], &mut snap);
        fixture.host.apply_settings(&settings, false, 1.0);
    }
    assert!(fixture.host.no_output);
    assert_eq!(s.notifications.history.records().len(), 1);
    let (variant, text) = last_notice(&s).unwrap();
    assert_eq!(variant, TOAST_AUDIO_LOST);
    assert!(text.contains("disconnected"), "{text}");
    assert!(
        ends.requests.pop().is_err(),
        "nothing is asked for by itself"
    );

    // A press on the notice opens the settings at the device.
    s.answer_notice(s.notifications.toast_id, true, 5);
    assert!(s.settings_open());
    assert_eq!(s.settings_screen().unwrap().focus(), rows::device_row());
    fixture.host.advance(6, &mut s);
    while ends.requests.pop().is_ok() {}
    s.close_settings(7);
    fixture.host.advance(8, &mut s);
    fixture.host.apply_settings(&settings, false, 1.0);
    assert!(matches!(ends.requests.pop(), Ok(Request::Open(_))));
    // It still does not open: another thing to tell, and told once however often it fails.
    for now in 9..12 {
        fixture.host.switching = true;
        let lost = output::Opened::Lost(output::Reason::Busy);
        assert!(ends.opened.push(lost).is_ok());
        fixture.host.advance(now, &mut s);
        s.tick(now, &[], &mut snap);
    }
    assert_eq!(s.notifications.history.records().len(), 2);
    let (variant, text) = last_notice(&s).unwrap();
    assert_eq!(variant, TOAST_AUDIO_FAILED);
    assert!(text.contains("another program"), "{text}");

    // An output opens: the next failure is news again.
    fixture.host.switching = true;
    let (audio, _mixer) = detached_audio();
    let counters = Arc::clone(&audio.counters);
    assert!(
        ends.opened
            .push(output::Opened::Asked(Box::new(audio)))
            .is_ok()
    );
    fixture.host.advance(13, &mut s);
    assert!(!fixture.host.no_output);
    assert_eq!(fixture.host.told, None);
    counters.failed.store(true, Ordering::Relaxed);
    fixture.host.advance(14, &mut s);
    s.tick(14, &[], &mut snap);
    assert_eq!(s.notifications.history.records().len(), 3);
}

#[test]
fn an_output_in_place_of_the_chosen_one_is_told() {
    use crate::import::{TOAST_AUDIO_PREVIOUS, TOAST_AUDIO_SUBSTITUTE};
    let mut fixture = host("output-other", false);
    let (link, mut ends) = output::test_link();
    fixture.host.output = Some(link);
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    let (audio, _mixer) = detached_audio();
    fixture.host.switching = true;
    let previous = output::Opened::Previous(Box::new(audio), output::Reason::Busy);
    assert!(ends.opened.push(previous).is_ok());
    fixture.host.advance(1, &mut s);
    s.tick(1, &[], &mut snap);
    assert_eq!(last_notice(&s).unwrap().0, TOAST_AUDIO_PREVIOUS);
    assert!(!fixture.host.no_output);
    while ends.requests.pop().is_ok() {}
    let (mut audio, _mixer) = detached_audio();
    audio.substitute = true;
    fixture.host.switching = true;
    assert!(
        ends.opened
            .push(output::Opened::Asked(Box::new(audio)))
            .is_ok()
    );
    fixture.host.advance(2, &mut s);
    s.tick(2, &[], &mut snap);
    assert_eq!(last_notice(&s).unwrap().0, TOAST_AUDIO_SUBSTITUTE);
}

/// The player leaves a play whose output failed: nobody takes the mixer's commands, and the
/// screen goes all the same.
#[test]
fn a_play_ends_without_an_output() {
    let mut fixture = host("output-end", true);
    let (mut s, mut snap) = listing(&fixture);
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    let now = advance_until(&mut fixture, &mut s, SETTLE_NS + 1, |_, s| s.playing());
    while fixture.host.audio.mixer.stop_all().is_ok() {}
    fixture.host.game.as_mut().unwrap().ending = Ending::Sounds;
    fixture.host.advance(now + 1, &mut s);
    assert!(fixture.host.game.is_some(), "a full queue is tried again");
    fixture
        .host
        .audio
        .counters
        .failed
        .store(true, Ordering::Relaxed);
    fixture.host.advance(now + 2, &mut s);
    fixture.host.advance(now + 3, &mut s);
    assert!(fixture.host.game.is_none());
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    // The pause never reached the dead output: the next one must not play the map's track on.
    assert!(fixture.host.track.is_none());
}

/// The settings close while the output picked in them is still opening: once it opens, it is
/// not closed and opened again.
#[test]
fn closing_the_settings_while_an_output_opens_does_not_ask_twice() {
    let mut fixture = host("output-twice", false);
    let (link, mut ends) = output::test_link();
    fixture.host.output = Some(link);
    fixture.host.no_output = true;
    let mut settings = Settings::default();
    settings.audio.device = Some("hdmi".into());
    let mut s = state();
    s.open_settings(1);
    fixture.host.advance(1, &mut s);
    while ends.requests.pop().is_ok() {}
    fixture.host.apply_settings(&settings, false, 1.0);
    assert!(matches!(ends.requests.pop(), Ok(Request::Open(_))));
    s.close_settings(2);
    fixture.host.advance(2, &mut s);
    let (audio, _mixer) = detached_audio();
    assert!(
        ends.opened
            .push(output::Opened::Asked(Box::new(audio)))
            .is_ok()
    );
    fixture.host.advance(3, &mut s);
    fixture.host.apply_settings(&settings, false, 1.0);
    assert!(!fixture.host.switching && !fixture.host.no_output);
    assert!(matches!(ends.requests.pop(), Ok(Request::Retire(_))));
    assert!(ends.requests.pop().is_err());
}

/// The output fails while a play is prepared: the play does not start on a dead clock.
#[test]
fn a_play_on_its_way_stops_with_the_output() {
    let mut fixture = host("output-pending", true);
    let (mut s, mut snap) = listing(&fixture);
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    fixture.host.advance(SETTLE_NS + 2, &mut s);
    assert!(s.is_loading() && !matches!(fixture.host.pending, Pending::Idle));
    fixture
        .host
        .audio
        .counters
        .failed
        .store(true, Ordering::Relaxed);
    fixture.host.advance(SETTLE_NS + 3, &mut s);
    assert!(!s.is_loading());
    assert!(matches!(fixture.host.pending, Pending::Idle));
}

/// The handles of no output take commands without a device (ADR-0318).
#[test]
fn the_silent_audio_has_the_volumes_and_no_position() {
    let settings = Settings::default();
    let audio = silent_audio(&settings.audio, output::Reason::Other).unwrap();
    assert_eq!(
        audio.volumes,
        AppliedVolumes::new(Volumes::of(&settings.audio))
    );
    assert!(audio.output.read().is_none());
}

#[test]
fn without_an_audio_output_the_song_select_says_why_nothing_plays() {
    let fixture = host("no-audio", true);
    let (link, _taken) = crate::settings::saver::detached(1);
    let mut shell = super::settings_tests::shell_with(link);
    let (s, mut snap) = listing(&fixture);
    shell.state = s;
    assert!(!song_view(&snap).no_audio);
    let tick = |shell: &mut Shell, now_ns, events: &[InputEvent], snap: &mut ShellSnapshot| {
        let info = TickInfo {
            now_ns,
            deadline_ns: now_ns,
            by_input: false,
        };
        shell.tick(&info, events, snap);
    };
    tick(&mut shell, SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    assert!(!shell.state.is_loading());
    tick(&mut shell, SETTLE_NS + 2, &[], &mut snap);
    // Still the song select, now with the reason in place of the hints.
    assert!(song_view(&snap).no_audio);
    assert!(!shell.state.playing());
}

#[test]
fn old_handles_wait_for_room_in_the_ring() {
    let mut fixture = host("output-later", false);
    let (link, mut ends) = output::test_link();
    fixture.host.output = Some(link);
    fixture.host.switching = true;
    let (audio, _mixer) = detached_audio();
    assert!(
        ends.opened
            .push(output::Opened::Asked(Box::new(audio)))
            .is_ok()
    );
    // A full ring keeps the old handles on the host until it has room.
    let link = fixture.host.output.as_mut().unwrap();
    while link
        .request(Request::List(Box::new(Settings::default().audio)))
        .is_ok()
    {}
    fixture.host.switch_output(1, &mut state());
    assert!(!fixture.host.switching);
    assert!(fixture.host.retired.is_some());
    while ends.requests.pop().is_ok() {}
    fixture.host.switch_output(1, &mut state());
    assert!(fixture.host.retired.is_none());
    assert!(matches!(ends.requests.pop(), Ok(Request::Retire(_))));
}

#[test]
fn a_full_ring_asks_for_the_output_again() {
    let mut fixture = host("output-again", false);
    let (link, mut ends) = output::test_link();
    fixture.host.output = Some(link);
    let link = fixture.host.output.as_mut().unwrap();
    while link
        .request(Request::List(Box::new(Settings::default().audio)))
        .is_ok()
    {}
    let mut settings = Settings::default();
    settings.audio.device = Some("hdmi".into());
    fixture.host.apply_settings(&settings, false, 1.0);
    assert!(!fixture.host.switching);
    while ends.requests.pop().is_ok() {}
    fixture.host.apply_settings(&settings, false, 1.0);
    assert!(fixture.host.switching);
    assert!(matches!(ends.requests.pop(), Ok(Request::Open(_))));
}

#[test]
fn opening_the_settings_lists_the_devices_again() {
    let mut fixture = host("output-list", false);
    let (link, mut ends) = output::test_link();
    fixture.host.output = Some(link);
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    // The menu's settings entry.
    s.tick(0, &[key(KEY_DOWN), key(KEY_ENTER)], &mut snap);
    assert!(s.settings_open());
    fixture.host.advance(1, &mut s);
    assert!(matches!(ends.requests.pop(), Ok(Request::List(_))));
    fixture.host.advance(2, &mut s);
    assert!(ends.requests.pop().is_err(), "once per opening");
    let devices = vec![
        slam_audio::DeviceInfo {
            id: "usb".into(),
            name: "USB".into(),
        },
        slam_audio::DeviceInfo {
            id: "hdmi".into(),
            name: "HDMI".into(),
        },
    ];
    assert!(
        ends.lists
            .push(Box::new(output::DeviceList {
                devices,
                saved: None
            }))
            .is_ok()
    );
    fixture.host.advance(3, &mut s);
    let snapshot = s.settings_screen().expect("the settings panel").snapshot();
    let Some(RowWidget::Dropdown(device)) = snapshot.widgets.get(rows::device_row()) else {
        panic!("the device row");
    };
    assert_eq!((device.count(), device.selected()), (3, 0));
}

#[test]
fn the_song_select_previews_the_settled_selection_unless_turned_off() {
    let mut fixture = host("preview", true);
    let (mut producer, link) = crate::songs::link();
    let mut s = state().with_songs(link);
    let mut snap = ShellSnapshot::default();
    let mut sets = songs(&[("set", &["Normal"])]);
    sets[0].difficulties[0].path = fixture.dir.join("map.osu");
    sets[0].difficulties[0].audio = "audio.wav".into();
    producer
        .push(crate::songs::publish(
            &sets,
            SongSelectStatus::Ready,
            Arc::from(""),
        ))
        .unwrap();
    s.tick(0, &[key(KEY_ENTER)], &mut snap);
    s.tick(SETTLE_NS, &[], &mut snap);
    assert!(s.selected().is_some());
    // Not before the selection settles.
    fixture.host.advance(SETTLE_NS, &mut s);
    fixture.host.advance(SETTLE_NS + 1, &mut s);
    let loads = |h: &PlayHost| {
        h.audio
            .previews
            .iter()
            .map(MusicPlayer::generation)
            .sum::<u32>()
    };
    assert_eq!(loads(&fixture.host), 0);
    fixture
        .host
        .advance(SETTLE_NS + SELECTION_DEBOUNCE_NS + 1, &mut s);
    assert_eq!(loads(&fixture.host), 1, "the preview loads");
    // Turned off in the settings, nothing new loads.
    let mut off = s.settings().clone();
    off.audio.menu_music = false;
    let mut quiet = state().with_settings(off);
    fixture.host.menu_music = MenuMusic::default();
    for audio in &mut fixture.host.audio.previews {
        while audio.poll_event().is_some() {}
    }
    let before = loads(&fixture.host);
    fixture
        .host
        .advance(SETTLE_NS + 2 * SELECTION_DEBOUNCE_NS, &mut quiet);
    assert_eq!(loads(&fixture.host), before);
}

#[test]
fn the_menu_picks_only_difficulties_with_an_audio_file() {
    let file = |audio: Option<&str>| crate::songs::SongFile {
        path: PathBuf::from("set/map.osu"),
        approach_rate: 5.0,
        circle_size: 4.0,
        drain_rate: 5.0,
        overall_difficulty: 5.0,
        background: None,
        audio: audio.map(PathBuf::from),
        preview_ms: 1_000,
    };
    let mut rng = 1;
    assert!(random_track(&mut rng, &[]).is_none());
    let files: Vec<Box<[crate::songs::SongFile]>> = vec![
        vec![file(None)].into(),
        vec![file(None), file(Some("set/b.mp3"))].into(),
    ];
    for _ in 0..20 {
        if let Some(picked) = random_track(&mut rng, &files) {
            assert_eq!(picked.path, Path::new("set/b.mp3"));
            assert_eq!(picked.preview_ms, 1_000);
        }
    }
    let none: Vec<Box<[crate::songs::SongFile]>> = vec![vec![file(None)].into()];
    assert!(random_track(&mut rng, &none).is_none());
}

#[test]
fn an_unknown_backend_falls_back_to_the_first_available() {
    let available = Backend::available();
    let first = available.first().copied();
    assert_eq!(pick_backend(None, available), first);
    assert_eq!(pick_backend(Some("no-such-backend"), available), first);
    for &backend in available {
        assert_eq!(pick_backend(Some(backend.name()), available), Some(backend));
    }
    assert_eq!(pick_backend(Some("pipewire"), &[]), None);
}

#[test]
fn a_vanished_saved_device_falls_back_to_the_default() {
    let device = |id: &str| slam_audio::DeviceInfo {
        id: id.to_owned(),
        name: id.to_owned(),
    };
    let listed = [device("{a}"), device("{b}")];
    // Still there: kept.
    assert_eq!(
        pick_device(Some("{b}"), Some(&listed)),
        Some("{b}".to_owned())
    );
    // Recreated with a new id or unplugged: the default.
    assert_eq!(pick_device(Some("{old}"), Some(&listed)), None);
    assert_eq!(pick_device(Some("{old}"), Some(&[])), None);
    // The backend cannot list: try the saved one anyway.
    assert_eq!(pick_device(Some("{old}"), None), Some("{old}".to_owned()));
    // Nothing saved: the default.
    assert_eq!(pick_device(None, Some(&listed)), None);
}

// Mod hotkeys: the top letter row is the first column, the home row the second.
const KEY_Q: u16 = 20; // EZ
const KEY_W: u16 = 26; // NF
const KEY_E: u16 = 8; // HT
const KEY_R_HOTKEY: u16 = 21; // DC
const KEY_A: u16 = 4; // HR
const KEY_F: u16 = 9; // DT
const KEY_G: u16 = 10; // NC
const KEY_L: u16 = 15; // past the column
const KEY_Z: u16 = 29;

/// The selected acronyms, sorted.
fn acronyms(s: &ShellState) -> Vec<&str> {
    let mut list: Vec<_> = s
        .selected_mods()
        .mods()
        .iter()
        .map(|m| m.acronym())
        .collect();
    list.sort_unstable();
    list
}

/// A tick `n` after the song select came in.
pub(super) fn at(n: u64) -> u64 {
    SETTLE_NS + n
}

#[test]
fn f1_opens_the_mod_panel_and_escape_closes_it_without_leaving() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(at(1), &[key(KEY_F1)], &mut snap);
    assert!(song_view(&snap).mods.open);
    // The panel takes the arrows: the carousel stays.
    s.tick(at(2), &[key(KEY_DOWN), key(KEY_END)], &mut snap);
    assert_eq!(s.song_select().selected(), Some((0, 0)));
    s.tick(at(3), &[key(KEY_ESCAPE)], &mut snap);
    assert!(!song_view(&snap).mods.open);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    // Enter closes it instead of playing; F1 closes it too.
    s.tick(at(4), &[key(KEY_F1), key(KEY_ENTER)], &mut snap);
    assert!(!song_view(&snap).mods.open);
    assert_eq!(s.take_play_request(), None);
    s.tick(at(5), &[key(KEY_F1), key(KEY_F1)], &mut snap);
    assert!(!song_view(&snap).mods.open);
    // Closed, Escape leaves.
    s.tick(at(6), &[key(KEY_ESCAPE)], &mut snap);
    assert!(matches!(s.stack().top(), AppScreen::Menu(_)));
}

#[test]
fn hotkeys_toggle_mods_by_key_row_and_sync_the_tiles() {
    let (mut s, mut snap, _producer) = in_song_select();
    // Closed, letters do nothing.
    s.tick(at(1), &[key(KEY_Q)], &mut snap);
    assert!(acronyms(&s).is_empty());
    s.tick(at(2), &[key(KEY_F1)], &mut snap);
    // Easy, then Hard Rock, which it conflicts with: the added one wins.
    s.tick(at(3), &[key(KEY_Q), key(KEY_A)], &mut snap);
    assert_eq!(acronyms(&s), ["HR"]);
    assert_eq!(
        song_view(&snap).mods.active,
        [0, 0b1, 0, 0, 0, 0, 0, 0, 0, 0]
    );
    s.tick(at(4), &[key(KEY_W), key(KEY_G)], &mut snap);
    assert_eq!(acronyms(&s), ["HR", "NC", "NF"]);
    assert_eq!(
        song_view(&snap).mods.active,
        [0b10, 0b10001, 0, 0, 0, 0, 0, 0, 0, 0]
    );
    // A selected mod's key deselects it.
    s.tick(at(5), &[key(KEY_W)], &mut snap);
    assert_eq!(acronyms(&s), ["HR", "NC"]);
    // Keys past the column's last mod do nothing.
    s.tick(at(6), &[key(KEY_L)], &mut snap);
    assert_eq!(acronyms(&s), ["HR", "NC"]);
    // Z is the automation column's first mod, Autoplay (ADR-0152, ADR-0153); again, off.
    s.tick(at(6), &[key(KEY_Z)], &mut snap);
    assert_eq!(acronyms(&s), ["AT", "HR", "NC"]);
    s.tick(at(6), &[key(KEY_Z)], &mut snap);
    assert_eq!(acronyms(&s), ["HR", "NC"]);
    // R is a hotkey here, not Retry; Daycore and Nightcore conflict.
    s.tick(at(7), &[key(KEY_R_HOTKEY)], &mut snap);
    assert_eq!(acronyms(&s), ["DC", "HR"]);
    assert_eq!(
        song_view(&snap).mods.active,
        [0b1000, 0b1, 0, 0, 0, 0, 0, 0, 0, 0]
    );
    assert!(!s.is_loading());
}

#[test]
fn a_conflicting_mod_replaces_the_selected_one() {
    let (mut s, mut snap, _producer) = in_song_select();
    // DT, then HT: only HT is left.
    s.tick(at(1), &[key(KEY_F1), key(KEY_F)], &mut snap);
    assert_eq!(acronyms(&s), ["DT"]);
    s.tick(at(2), &[key(KEY_E)], &mut snap);
    assert_eq!(acronyms(&s), ["HT"]);
    assert_eq!(
        song_view(&snap).mods.active,
        [0b100, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    );
}

#[test]
fn backspace_deselects_all_with_the_panel_open_or_closed() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(at(1), &[key(KEY_F1), key(KEY_Q), key(KEY_F)], &mut snap);
    assert_eq!(acronyms(&s), ["DT", "EZ"]);
    s.tick(at(2), &[key(KEY_BACKSPACE)], &mut snap);
    assert!(acronyms(&s).is_empty());
    assert_eq!(song_view(&snap).mods.active, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert!(song_view(&snap).mods.open);
    s.tick(at(3), &[key(KEY_Q), key(KEY_ESCAPE)], &mut snap);
    assert_eq!(acronyms(&s), ["EZ"]);
    s.tick(at(4), &[key(KEY_BACKSPACE)], &mut snap);
    assert!(acronyms(&s).is_empty());
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
}

#[test]
fn a_click_on_a_tile_toggles_it() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(at(1), &[key(KEY_F1)], &mut snap);
    // The conversion column has no hotkeys but takes the mouse.
    let [x, y] = tile_centre(&s, 3, 0);
    let click = [
        mouse(InputKind::MouseMove { x, y }),
        mouse(InputKind::MouseButton {
            button: MouseButton::Left,
            down: true,
        }),
    ];
    s.tick(at(2), &click, &mut snap);
    assert_eq!(acronyms(&s), ["DA"]);
    assert_eq!(
        song_view(&snap).mods.hover,
        slam_ui::song_select::ModHover::Tile(3, 0)
    );
}

#[test]
fn the_mods_outlast_a_visit_and_the_menu_ignores_the_panel_keys() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(
        at(1),
        &[key(KEY_F1), key(KEY_Q), key(KEY_ESCAPE)],
        &mut snap,
    );
    s.tick(at(2), &[key(KEY_ESCAPE)], &mut snap);
    assert!(matches!(s.stack().top(), AppScreen::Menu(_)));
    assert_eq!(acronyms(&s), ["EZ"]);
    s.tick(
        at(3),
        &[key(KEY_F1), key(KEY_BACKSPACE), key(KEY_A)],
        &mut snap,
    );
    assert_eq!(acronyms(&s), ["EZ"]);
}

fn key_up(scancode: u16) -> InputEvent {
    InputEvent {
        time_ns: 0,
        kind: InputKind::Key {
            scancode,
            down: false,
        },
    }
}

/// The mods line's detail of the tile `index` of `column`.
fn detail(snap: &ShellSnapshot, column: usize, index: usize) -> TileDetail {
    song_view(snap).mods.details[column][index]
}

#[test]
fn the_multipliers_show_before_a_mod_is_picked() {
    let s = state();
    let mods = s.song_select().mods().snapshot();
    let (ez, dt) = (tile_of(&s, "EZ"), tile_of(&s, "DT"));
    assert!(mods.multipliers[ez.0][ez.1] < 1.0);
    assert!(mods.multipliers[dt.0][dt.1] > 1.0);
    assert_eq!(mods.total_multiplier, 1.0);
}

#[test]
fn ctrl_up_and_down_change_the_mod_speed() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(at(1), &[key(KEY_LEFT_CTRL), key(KEY_UP)], &mut snap);
    assert_eq!(acronyms(&s), ["DT"]);
    // Double Time is the fourth tile of the second column.
    assert_eq!(
        song_view(&snap).mods.active,
        [0, 0b1000, 0, 0, 0, 0, 0, 0, 0, 0]
    );
    assert_eq!(detail(&snap, 1, 3), TileDetail::Speed(105));
    // The carousel stays while Control is held.
    assert_eq!(s.song_select().selected(), Some((0, 0)));
    s.tick(at(2), &[key(KEY_DOWN), key(KEY_DOWN)], &mut snap);
    assert_eq!(acronyms(&s), ["HT"]);
    assert_eq!(detail(&snap, 0, 2), TileDetail::Speed(95));
    // The tile and the selection show the multiplier of Half Time at 0.95x.
    let mods = song_view(&snap).mods;
    assert!((mods.multipliers[0][2] - 0.83).abs() < 1e-9);
    assert_eq!(mods.total_multiplier, mods.multipliers[0][2]);
    // A tile off shows its mod's default multiplier.
    assert!(mods.multipliers[1][3] > 1.0);
    // Released, Down moves through the list again.
    s.tick(at(3), &[key_up(KEY_LEFT_CTRL), key(KEY_DOWN)], &mut snap);
    assert_eq!(s.song_select().selected(), Some((0, 1)));
    assert_eq!(acronyms(&s), ["HT"]);
    // The right Control works too, with the panel open; Nightcore stays Nightcore.
    s.tick(
        at(4),
        &[key(KEY_BACKSPACE), key(KEY_F1), key(KEY_G)],
        &mut snap,
    );
    assert_eq!(acronyms(&s), ["NC"]);
    assert_eq!(detail(&snap, 1, 4), TileDetail::None);
    s.tick(at(5), &[key(KEY_RIGHT_CTRL), key(KEY_UP)], &mut snap);
    assert_eq!(acronyms(&s), ["NC"]);
    assert_eq!(detail(&snap, 1, 4), TileDetail::Speed(155));
}

#[test]
fn held_keys_repeat_the_walks_and_the_mod_steps_only() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(
        at(1),
        &[key(KEY_DOWN), repeat(KEY_UP), repeat(KEY_DOWN)],
        &mut snap,
    );
    assert_eq!(s.song_select().selected(), Some((0, 1)));
    s.tick(
        at(2),
        &[
            key(KEY_LEFT_CTRL),
            key(KEY_UP),
            repeat(KEY_UP),
            repeat(KEY_F4),
        ],
        &mut snap,
    );
    assert_eq!(detail(&snap, 1, 3), TileDetail::Speed(110));
    assert_eq!(detail(&snap, 3, 0), TileDetail::ApproachRate(51));
    // The carousel stays while Control is held.
    assert_eq!(s.song_select().selected(), Some((0, 1)));
    // A held letter or F1 acts once.
    s.tick(
        at(3),
        &[
            key_up(KEY_LEFT_CTRL),
            key(KEY_F1),
            repeat(KEY_F1),
            repeat(KEY_Q),
        ],
        &mut snap,
    );
    assert!(song_view(&snap).mods.open);
    assert_eq!(acronyms(&s), ["DA", "DT"]);
}

#[test]
fn a_held_backspace_erases_a_word_per_repeat_with_control() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(at(1), &[text("ab cd")], &mut snap);
    s.tick(
        at(2),
        &[
            key(KEY_LEFT_CTRL),
            repeat(KEY_BACKSPACE),
            repeat(KEY_BACKSPACE),
        ],
        &mut snap,
    );
    assert_eq!(s.song_select().query().as_str(), "");
}

#[test]
fn ctrl_f3_and_f4_change_the_approach_rate() {
    let (mut s, mut snap, _producer) = in_song_select();
    // The test difficulties have an approach rate of 5.
    s.tick(
        at(1),
        &[key(KEY_LEFT_CTRL), key(KEY_F4), key(KEY_F4)],
        &mut snap,
    );
    assert_eq!(acronyms(&s), ["DA"]);
    assert_eq!(
        song_view(&snap).mods.active,
        [0, 0, 0, 0b1, 0, 0, 0, 0, 0, 0]
    );
    assert_eq!(detail(&snap, 3, 0), TileDetail::ApproachRate(52));
    s.tick(at(2), &[key(KEY_F3), key(KEY_F3)], &mut snap);
    assert!(acronyms(&s).is_empty());
    s.tick(at(3), &[key(KEY_F3)], &mut snap);
    assert_eq!(detail(&snap, 3, 0), TileDetail::ApproachRate(49));
    // Hard Rock and Difficulty Adjust do not go together: the hotkey does nothing.
    s.tick(
        at(4),
        &[key(KEY_BACKSPACE), key(KEY_F1), key(KEY_A), key(KEY_F4)],
        &mut snap,
    );
    assert_eq!(acronyms(&s), ["HR"]);
    // Without Control, F3 and F4 do nothing.
    s.tick(
        at(5),
        &[key_up(KEY_LEFT_CTRL), key(KEY_ESCAPE), key(KEY_F4)],
        &mut snap,
    );
    assert_eq!(acronyms(&s), ["HR"]);
}

#[test]
fn the_control_hotkeys_wait_while_a_play_loads() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(at(1), &[key(KEY_ENTER)], &mut snap);
    assert!(s.is_loading());
    s.tick(
        at(2),
        &[key(KEY_LEFT_CTRL), key(KEY_UP), key(KEY_F4)],
        &mut snap,
    );
    assert!(acronyms(&s).is_empty());
}

#[test]
fn control_released_during_a_play_is_released_after_it() {
    let (mut s, _snap, _producer) = in_song_select();
    s.follow_pointer(&[key(KEY_LEFT_CTRL), key_up(KEY_LEFT_CTRL)]);
    assert_eq!(s.modifiers, 0);
    s.follow_pointer(&[key(KEY_RIGHT_CTRL)]);
    assert_eq!(s.modifiers, 2);
}

#[test]
fn a_play_takes_the_selected_mods() {
    let mut fixture = host("mods", true);
    let (mut s, mut snap) = listing(&fixture);
    s.tick(
        at(1),
        &[key(KEY_F1), key(KEY_F), key(KEY_ESCAPE)],
        &mut snap,
    );
    s.tick(at(2), &[key(KEY_ENTER)], &mut snap);
    let now = advance_until(&mut fixture, &mut s, at(2), |_, s| s.playing());
    let game = fixture.host.game.as_mut().unwrap();
    assert_eq!(
        game.mods.iter().map(|a| a.as_str()).collect::<Vec<_>>(),
        ["DT"]
    );
    game.ending = Ending::Sounds;
    fixture.host.advance(now + 1, &mut s);
    // They stay for the next play.
    assert_eq!(acronyms(&s), ["DT"]);
}

#[test]
fn the_stable_panel_has_no_classic_and_the_lazer_panel_is_unchanged() {
    let lazer = mod_columns(RulesProfile::Lazer);
    let stable = mod_columns(RulesProfile::Stable);
    assert_eq!(lazer[3], mods_for(ModType::Conversion));
    assert!(lazer[3].contains(&"CL"));
    assert!(!stable.iter().flat_map(|c| c.iter()).any(|a| *a == "CL"));
    let without: Vec<_> = mods_for(ModType::Conversion)
        .iter()
        .copied()
        .filter(|a| *a != "CL")
        .collect();
    assert_eq!(stable[3], without);
    for column in [0, 1, 2, 4] {
        assert_eq!(stable[column], lazer[column]);
    }
    // The second page keeps only what the stable profile offers (ADR-0300).
    let offered: Vec<_> = second_page_mods_for(ModType::DifficultyIncrease)
        .iter()
        .copied()
        .filter(|a| RulesProfile::Stable.offers_mod(a))
        .collect();
    assert_eq!(stable[5], offered);
    let offered: Vec<_> = second_page_mods_for(ModType::Automation)
        .iter()
        .copied()
        .filter(|a| RulesProfile::Stable.offers_mod(a))
        .collect();
    assert_eq!(stable[6], offered);
    for (column, acronyms) in stable.iter().enumerate() {
        for acronym in acronyms.iter() {
            assert!(
                RulesProfile::Stable.offers_mod(acronym),
                "{column} {acronym}"
            );
        }
    }
}

#[test]
fn the_second_page_has_the_new_mods_and_stable_keys_reach_them() {
    let columns = mod_columns(RulesProfile::Lazer);
    assert_eq!(columns[1].last(), Some(&"FL"));
    assert_eq!(columns[5], ["BL", "ST", "AC"]);
    assert_eq!(columns[6], ["CN", "SO"]);
    assert_eq!(columns[7], ["TP", "RD", "AL", "SG"]);
    // The stable profile shows only the mods it offers.
    let stable = mod_columns(RulesProfile::Stable);
    assert_eq!(stable[7], ["TP", "RD", "AL", "SG"]);
    for acronym in stable.iter().flat_map(|c| c.iter()) {
        assert!(RulesProfile::Stable.offers_mod(acronym), "{acronym}");
    }
    let s = state();
    // G: Flashlight on the first page, then Blinds on the second.
    let mut settings = s.settings().clone();
    settings.song_select.mod_hotkeys = crate::settings::model::ModHotkeyStyle::Classic;
    let s = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0).with_settings(settings);
    assert_eq!(
        s.classic_mod_hotkey(10),
        Some(SongSelectInput::ModHotkey {
            column: 1,
            index: 7
        })
    );
}

#[test]
fn switching_to_stable_drops_classic_and_keeps_the_other_mods() {
    let mut s = state();
    assert_eq!(s.rules(), RulesProfile::Lazer);
    s.selected_mods
        .apply_selection(&[Mod::from_acronym("CL"), Mod::from_acronym("HD")]);
    s.sync_mod_flags();
    assert_eq!(acronyms(&s), ["CL", "HD"]);
    let mut settings = s.settings().clone();
    settings.gameplay.rules = RulesProfile::Stable;
    s.editing = Some(settings);
    s.sync_rules();
    assert_eq!(s.rules(), RulesProfile::Stable);
    assert_eq!(acronyms(&s), ["HD"]);
    assert!(
        s.song_select
            .mods()
            .iter()
            .all(|(_, _, acronym, _)| acronym != "CL")
    );
    // Back to lazer: the tile is there again, unselected.
    s.editing = None;
    s.sync_rules();
    assert_eq!(s.rules(), RulesProfile::Lazer);
    assert_eq!(acronyms(&s), ["HD"]);
    assert!(
        s.song_select
            .mods()
            .iter()
            .any(|(_, _, acronym, active)| acronym == "CL" && !active)
    );
}

#[test]
fn a_shell_started_in_stable_offers_no_classic_to_a_play() {
    let mut settings = crate::settings::Settings::default();
    settings.gameplay.rules = RulesProfile::Stable;
    let s = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0).with_settings(settings);
    let asked = ModSet::new(vec![Mod::from_acronym("CL"), Mod::from_acronym("DT")]).unwrap();
    let offered = s.rules().offered_mods(&asked);
    let names: Vec<_> = offered.mods().iter().map(|m| m.acronym()).collect();
    assert_eq!(names, ["DT"]);
}

#[test]
fn the_panel_shows_every_difficulty_increase_mod() {
    let columns = mod_columns(RulesProfile::Lazer);
    assert_eq!(columns[1], mods_for(ModType::DifficultyIncrease));
    assert!(columns[1].contains(&"TC"));
}

#[test]
fn the_panel_columns_follow_lazer_and_the_third_hotkey_row_is_automation() {
    let columns = mod_columns(RulesProfile::Lazer);
    let types = [
        ModType::DifficultyReduction,
        ModType::DifficultyIncrease,
        ModType::Automation,
        ModType::Conversion,
        ModType::Fun,
    ];
    for (column, ty) in types.into_iter().enumerate() {
        assert_eq!(columns[column], mods_for(ty));
    }
    // Z: the automation column's first mod; Q and A as before.
    assert_eq!(
        super::mod_hotkey(29),
        Some(SongSelectInput::ModHotkey {
            column: 2,
            index: 0
        })
    );
    assert_eq!(
        super::mod_hotkey(4),
        Some(SongSelectInput::ModHotkey {
            column: 1,
            index: 0
        })
    );
    // An empty column is not shown.
    let layout = &SongSelectLayout::new(1280.0, 720.0, &Theme::default())
        .with_mod_columns(&columns)
        .mods;
    for (column, mods) in columns.iter().enumerate() {
        assert_eq!(layout.is_shown(column), !mods.is_empty());
    }
}

fn customise(snap: &ShellSnapshot) -> slam_ui::song_select::CustomisationSnapshot {
    song_view(snap).mods.customise
}

fn state_of(s: &ShellState, acronym: &str, key: &str) -> Option<slam_osu::mods::SettingState> {
    s.selected_mods().get(acronym)?.setting_state(key)
}

#[test]
fn the_settings_panel_lists_the_selected_mods_and_edits_them() {
    use slam_osu::mods::SettingState;
    use slam_ui::song_select::{CustomisationState, SettingRowKind};
    let (mut s, mut snap, _producer) = in_song_select();
    // Nothing selected: nothing to customise, Tab does nothing.
    s.tick(at(1), &[key(KEY_F1), key(KEY_TAB)], &mut snap);
    assert!(!customise(&snap).is_enabled());
    assert_eq!(customise(&snap).state, CustomisationState::Collapsed);
    // Double Time needs no configuring: its settings stay closed as it comes on.
    s.tick(at(2), &[key(KEY_F)], &mut snap);
    assert_eq!(customise(&snap).state, CustomisationState::Collapsed);
    // Tab opens them under its tile: a section header, the speed and the pitch; the
    // arrows now act on the settings, the carousel stays.
    s.tick(at(3), &[key(KEY_TAB)], &mut snap);
    let c = customise(&snap);
    assert_eq!(c.state, CustomisationState::Expanded);
    assert_eq!(c.tile, tile_of(&s, "DT"));
    assert_eq!(c.len, 3);
    assert_eq!(c.rows[0].kind, SettingRowKind::Header);
    assert_eq!(c.rows[1].label, "song-select-mods-setting-speed-increase");
    assert_eq!(c.rows[1].suffix, "x");
    s.tick(at(3), &[key(KEY_RIGHT), key(KEY_RIGHT)], &mut snap);
    assert_eq!(
        state_of(&s, "DT", "speed_change"),
        Some(SettingState::Number(Some(1.52)))
    );
    assert_eq!(detail(&snap, 1, 3), TileDetail::Speed(152));
    assert_eq!(s.song_select().selected(), Some((0, 0)));
    // The letters still toggle mods, and the open settings stay under their tile.
    s.tick(at(4), &[key(KEY_A)], &mut snap);
    assert_eq!(acronyms(&s), ["DT", "HR"]);
    assert_eq!(customise(&snap).state, CustomisationState::Expanded);
    s.tick(at(4), &[key(KEY_A)], &mut snap);
    assert_eq!(acronyms(&s), ["DT"]);
    // Space flips the pitch toggle, Delete resets it.
    s.tick(at(5), &[key(KEY_DOWN), key(KEY_SPACE)], &mut snap);
    assert_eq!(
        state_of(&s, "DT", "adjust_pitch"),
        Some(SettingState::Toggle(true))
    );
    s.tick(at(6), &[key(KEY_DELETE)], &mut snap);
    assert_eq!(
        state_of(&s, "DT", "adjust_pitch"),
        Some(SettingState::Toggle(false))
    );
    // Edits from the panel keep it open; Esc collapses it, a second Esc closes the select.
    assert!(customise(&snap).state != CustomisationState::Collapsed);
    s.tick(at(7), &[key(KEY_ESCAPE)], &mut snap);
    assert_eq!(customise(&snap).state, CustomisationState::Collapsed);
    assert!(song_view(&snap).mods.open);
    s.tick(at(8), &[key(KEY_ESCAPE)], &mut snap);
    assert!(!song_view(&snap).mods.open);
}

#[test]
fn changing_the_selection_collapses_the_panel() {
    use slam_ui::song_select::CustomisationState;
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(at(1), &[key(KEY_F1), key(KEY_F), key(KEY_TAB)], &mut snap);
    assert_eq!(customise(&snap).state, CustomisationState::Expanded);
    // The speed hotkey changes the speed only: the panel stays.
    s.tick(at(2), &[key(KEY_LEFT_CTRL), key(KEY_UP)], &mut snap);
    assert_eq!(customise(&snap).state, CustomisationState::Expanded);
    s.tick(
        at(3),
        &[key_up(KEY_LEFT_CTRL), key(KEY_TAB), key(KEY_G)],
        &mut snap,
    );
    assert_eq!(acronyms(&s), ["NC"]);
    assert_eq!(customise(&snap).state, CustomisationState::Collapsed);
}

#[test]
fn difficulty_adjust_expands_the_panel_and_shows_the_beatmap_values() {
    use slam_osu::mods::SettingState;
    use slam_ui::song_select::{CustomisationState, SettingRowKind};
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(
        at(1),
        &[key(KEY_F1), key(KEY_LEFT_CTRL), key(KEY_F4)],
        &mut snap,
    );
    assert_eq!(acronyms(&s), ["DA"]);
    let c = customise(&snap);
    assert_eq!(c.state, CustomisationState::Expanded);
    // Header, CS, HP, OD, AR and Extended Limits.
    assert_eq!(c.len, 6);
    // The test difficulties have CS 4, HP 5, OD 5; the hotkey set the approach rate only.
    let number = |row: usize| match c.rows[row].kind {
        SettingRowKind::Number { value, unset, .. } => (value, unset),
        other => panic!("{other:?}"),
    };
    assert_eq!(number(1), (4.0, true));
    assert_eq!(number(2), (5.0, true));
    assert_eq!(number(3), (5.0, true));
    assert!(!number(4).1);
    // Stepping an unset value sets it from the beatmap's; Delete unsets it again.
    s.tick(at(2), &[key_up(KEY_LEFT_CTRL), key(KEY_RIGHT)], &mut snap);
    // Stored as an f32, as lazer does.
    assert!(matches!(
        state_of(&s, "DA", "circle_size"),
        Some(SettingState::Number(Some(v))) if (v - 4.1).abs() < 1e-6
    ));
    s.tick(at(3), &[key(KEY_DELETE)], &mut snap);
    assert_eq!(
        state_of(&s, "DA", "circle_size"),
        Some(SettingState::Number(None))
    );
    // Another difficulty brings its own values.
    s.tick(
        at(4),
        &[key(KEY_ESCAPE), key(KEY_ESCAPE), key(KEY_DOWN)],
        &mut snap,
    );
    assert_eq!(s.song_select().selected(), Some((0, 1)));
}

fn text(text: &str) -> InputEvent {
    InputEvent {
        time_ns: 0,
        kind: InputKind::Text(slam_input::TextChunk::new(text).unwrap()),
    }
}

fn repeat(scancode: u16) -> InputEvent {
    InputEvent {
        time_ns: 0,
        kind: InputKind::KeyRepeat { scancode },
    }
}

#[test]
fn typing_on_the_song_select_searches_and_backspace_and_escape_edit_first() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(at(1), &[text("b"), text("ins")], &mut snap);
    assert_eq!(s.song_select().query().as_str(), "bins");
    s.tick(
        at(2),
        &[key(KEY_BACKSPACE), repeat(KEY_BACKSPACE)],
        &mut snap,
    );
    assert_eq!(s.song_select().query().as_str(), "bi");
    s.tick(at(3), &[text(" "), text("Ins")], &mut snap);
    assert_eq!(song_view(&snap).query.as_str(), "bi Ins");
    // Only set "b" has "Ins" (its difficulty Insane); "bi" is in no field.
    assert_eq!(song_view(&snap).row_count, 0);
    s.tick(at(4), &[key(KEY_BACKSPACE); 4], &mut snap);
    assert_eq!(s.song_select().query().as_str(), "bi");
    s.tick(
        at(5),
        &[key(KEY_BACKSPACE), key(KEY_BACKSPACE), text("Ins")],
        &mut snap,
    );
    assert_eq!(s.song_select().query().as_str(), "Ins");
    assert_eq!(s.song_select().selected(), Some((1, 0)));

    // Escape clears the query and stays; the next leaves.
    s.tick(at(6), &[key(KEY_ESCAPE)], &mut snap);
    assert_eq!(s.song_select().query().as_str(), "");
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    s.tick(at(7), &[key(KEY_ESCAPE)], &mut snap);
    assert!(matches!(s.stack().top(), AppScreen::Menu(_)));
    // The menu takes no text.
    s.tick(at(8), &[text("a")], &mut snap);
    assert_eq!(s.song_select().query().as_str(), "");
}

fn composing(text: &str, cursor: u16) -> Vec<InputEvent> {
    let kind = |kind| InputEvent { time_ns: 0, kind };
    let pieces: Vec<_> = slam_input::TextChunk::split(text).collect();
    if pieces.is_empty() {
        return vec![kind(InputKind::Composition(slam_input::CompositionPiece {
            text: slam_input::TextChunk::EMPTY,
            first: true,
            last: true,
            cursor: 0,
        }))];
    }
    let n = pieces.len();
    pieces
        .into_iter()
        .enumerate()
        .map(|(i, text)| {
            kind(InputKind::Composition(slam_input::CompositionPiece {
                text,
                first: i == 0,
                last: i + 1 == n,
                cursor,
            }))
        })
        .collect()
}

#[test]
fn an_input_methods_composition_shows_at_the_search_caret_and_its_keys_are_its_own() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(at(1), &[text("b")], &mut snap);
    // Pinyin being typed (ADR-0315): shown at the search's caret, not typed yet.
    s.tick(at(2), &composing("ce'shi'sou'suo", 14), &mut snap);
    assert_eq!(snap.composition.composition.text(), "ce'shi'sou'suo");
    assert_eq!(snap.composition.composition.cursor(), 14);
    let caret = snap.composition.caret.expect("a caret");
    let layout = s.song_layout;
    assert_eq!(caret.field, layout.search_text);
    assert!(caret.x >= layout.search_text.x);
    assert_eq!(s.song_select().query().as_str(), "b");
    // Backspace and Escape are the input method's while it composes.
    s.tick(at(3), &[key(KEY_BACKSPACE), key(KEY_ESCAPE)], &mut snap);
    assert_eq!(s.song_select().query().as_str(), "b");
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    // The chosen words are typed, and the composition ends.
    let mut typed = composing("", 0);
    typed.push(text("测试搜索"));
    s.tick(at(4), &typed, &mut snap);
    assert_eq!(s.song_select().query().as_str(), "b测试搜索");
    assert!(!snap.composition.composition.is_active());
    // The keys are the screen's again.
    s.tick(at(5), &[key(KEY_BACKSPACE)], &mut snap);
    assert_eq!(s.song_select().query().as_str(), "b测试搜");
}

#[test]
fn backspace_repeats_only_erase_and_the_open_panel_takes_no_text() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(at(1), &[key(KEY_F1), key(KEY_Q)], &mut snap);
    assert_eq!(acronyms(&s), ["EZ"]);
    // With the panel open the letters are hotkeys: their text is not typed.
    s.tick(at(2), &[text("q")], &mut snap);
    assert_eq!(s.song_select().query().as_str(), "");
    s.tick(at(3), &[key(KEY_ESCAPE), text("a")], &mut snap);
    assert_eq!(s.song_select().query().as_str(), "a");
    // A held Backspace erases the query and then stops; it never drops the mods.
    s.tick(
        at(4),
        &[key(KEY_BACKSPACE), repeat(KEY_BACKSPACE)],
        &mut snap,
    );
    assert_eq!(s.song_select().query().as_str(), "");
    assert_eq!(acronyms(&s), ["EZ"]);
    // A fresh press on the empty query deselects them, as before.
    s.tick(at(5), &[key(KEY_BACKSPACE)], &mut snap);
    assert!(acronyms(&s).is_empty());
}

#[test]
fn a_passed_play_saves_its_replay_before_the_results() {
    let mut fixture = host("replay", true);
    // The slider early on: the play passes soon after the track starts.
    let path = fixture.dir.join("map.osu");
    let map = std::fs::read_to_string(&path).unwrap();
    let map = map.replacen("168,256,30579,", "168,256,500,", 1);
    assert!(map.contains("168,256,500,"));
    let original_map = map.as_bytes().to_vec();
    std::fs::write(&path, map).unwrap();
    let (mut s, mut snap) = listing(&fixture);
    // No Fail: the play passes without input.
    s.tick(
        at(1),
        &[key(KEY_F1), key(KEY_W), key(KEY_ESCAPE)],
        &mut snap,
    );
    s.tick(at(2), &[key(KEY_ENTER)], &mut snap);
    let mut now = advance_until(&mut fixture, &mut s, at(2), |_, s| s.playing());
    // Analysis must use the exact map that was loaded, even if it is replaced on disk.
    std::fs::write(&path, "changed after loading").unwrap();
    // The output plays in steps of 16 ms, as its callback would report them.
    const STEP_FRAMES: u64 = SAMPLE_RATE as u64 * 16 / 1000;
    let mut out = vec![0.0f32; usize::from(CHANNELS) * STEP_FRAMES as usize];
    let mut frame = 0;
    let mut play = PlaySnapshot::default();
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while !fixture.host.game.as_ref().unwrap().session.passed() {
        assert!(
            std::time::Instant::now() < deadline,
            "the play did not pass"
        );
        let info = slam_audio::CallbackInfo {
            frame,
            timestamp_ns: now,
            latency_ns: 0,
            sample_rate: SAMPLE_RATE,
            channels: CHANNELS,
        };
        slam_audio::AudioCallback::process(&mut fixture._mixer, &mut out, &info);
        fixture
            .host
            .audio
            .output
            .publish(slam_audio::PositionSnapshot {
                frame,
                timestamp_ns: now,
                latency_ns: 0,
                sample_rate: SAMPLE_RATE,
            });
        frame += STEP_FRAMES;
        now += 16_000_000;
        fixture.host.tick_game(now, &[], &mut play);
        fixture.host.advance(now, &mut s);
        // The decoder keeps ahead of the callback.
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(*s.stack().top(), AppScreen::Play(1));
    // The loader saves it while the results wait to show.
    let replays = fixture.dir.join("replays");
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    let file = loop {
        // Only a finished `.osr`: the replay is written into a temporary file first.
        let file = std::fs::read_dir(&replays).ok().and_then(|entries| {
            entries
                .map(|entry| entry.unwrap().path())
                .find(|path| path.extension().is_some_and(|e| e == "osr"))
        });
        if let Some(file) = file {
            break file;
        }
        assert!(std::time::Instant::now() < deadline, "no replay saved");
        std::thread::sleep(Duration::from_millis(1));
    };
    let name = file.file_name().unwrap().to_string_lossy().into_owned();
    assert!(
        name.starts_with("map (") && name.ends_with(").osr"),
        "{name}"
    );
    let replay = slam_formats::osr::decode(&std::fs::read(&file).unwrap())
        .unwrap()
        .replay;
    assert_eq!(
        replay.player_name.as_deref(),
        Some(crate::replays::PLAYER_NAME)
    );
    let map = original_map;
    assert_eq!(
        replay.beatmap_hash.as_deref(),
        Some(crate::replays::md5_hex(&map).as_str())
    );
    // The passed attempt's score follows its replay into the beatmap's file (ADR-0125).
    let scores = fixture
        .dir
        .join("scores")
        .join(format!("{}.json", crate::replays::md5_hex(&map)));
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while !scores.exists() {
        assert!(std::time::Instant::now() < deadline, "no score saved");
        std::thread::sleep(Duration::from_millis(1));
    }
    let top = crate::scores::load_top(
        &fixture.dir.join("scores"),
        &crate::replays::md5_hex(&map),
        10,
        RulesProfile::Lazer,
    );
    assert_eq!(top.len(), 1);
    assert_eq!(top[0].replay.as_deref(), Some(name.as_str()));
    assert_eq!(top[0].player, crate::replays::PLAYER_NAME);
    assert_ne!(top[0].rank, "F");
    let analysis = top[0]
        .analysis
        .as_ref()
        .expect("the saved attempt's analysis");
    assert_eq!(analysis.rate, 1.0);
    assert_eq!(
        analysis.health.len(),
        slam_play::health_graph::HEALTH_SAMPLES
    );
    assert!(analysis.timings.is_empty());
    assert_eq!(analysis.unstable_rate, None);
    assert_eq!(analysis.misses.len(), top[0].statistics["miss"] as usize);
    assert!(!analysis.misses.is_empty());
    assert!(!analysis.miss_progress.is_empty());
    assert!(analysis.misses.iter().all(|m| {
        m.trajectory
            .as_ref()
            .is_some_and(|samples| !samples.is_empty())
    }));
    let pp = analysis.pp.as_ref().expect("performance of the played map");
    assert_eq!(pp.calculator, slam_osu::stars::CALCULATOR_VERSION);
    assert!(pp.full_combo >= pp.total);
}

#[test]
fn the_interface_starts_in_the_settings_language() {
    let mut settings = Settings::default();
    let menu = |settings: &Settings| {
        interface_localizer(settings)
            .unwrap()
            .format("settings-layout-language", None)
            .into_owned()
    };
    assert_eq!(menu(&settings), "Language");
    settings.general.language = Some("ru".to_owned());
    assert_eq!(menu(&settings), "Язык");
    // Not from the file reader: an unknown tag stays English.
    settings.general.language = Some("de".to_owned());
    assert_eq!(menu(&settings), "Language");
}

#[test]
fn another_theme_lays_the_screens_out_again_at_the_same_size() {
    let mut s = state();
    let before = s.layout.logo_alone().1;
    s.set_theme(Theme::new(slam_ui::theme::ColourScheme::Green, 1.25));
    let after = s.layout.logo_alone().1;
    assert!((after - before * 1.25).abs() < 1e-3);
    assert_eq!(s.theme().scheme, slam_ui::theme::ColourScheme::Green);
    // The window size is kept.
    assert_eq!(s.size, [1280.0, 720.0]);
    assert!(s.song_layout != SongSelectLayout::new(1280.0, 720.0, &Theme::default()));
}

#[test]
fn the_menu_background_follows_the_music_or_the_skin() {
    let files: Arc<SongFiles> = Arc::from(Vec::new());
    let skin: Arc<Path> = Arc::from(Path::new("/skins/a"));
    let beatmap = |source: BackgroundSource<'_>| match source {
        BackgroundSource::Beatmap { selected, .. } => Some(selected),
        BackgroundSource::Skin(_) => None,
    };
    let (track, selected) = (Some((3, 1)), Some((7, 0)));
    let on_menu = |setting| background_source(true, setting, &files, track, selected, Some(&skin));
    assert_eq!(beatmap(on_menu(MenuBackground::Beatmap)), Some(track));
    assert!(matches!(
        on_menu(MenuBackground::Skin),
        BackgroundSource::Skin(Some(s)) if Arc::ptr_eq(s, &skin)
    ));
    // Off the menu, the song select's selection whatever the setting.
    for setting in [
        MenuBackground::Beatmap,
        MenuBackground::Skin,
        MenuBackground::None,
    ] {
        let source = background_source(false, setting, &files, track, selected, Some(&skin));
        assert_eq!(beatmap(source), Some(selected));
    }
}

#[test]
fn going_in_and_out_of_screens_and_moving_the_selection_make_sounds() {
    use crate::menu_sounds::MenuSound;
    let at_ms = super::tests::at;
    let at = |sound| {
        MenuSound::ALL
            .iter()
            .position(|s| *s == sound)
            .expect("listed")
    };
    let (mut s, mut snap, _producer) = in_song_select();
    // Coming in from the menu was noted on the way.
    assert_eq!(s.ui_seen.depth, 2);
    let _ = s.take_ui_sounds();
    let t = at_ms(1);
    s.tick(t, &[key(KEY_ESCAPE)], &mut snap);
    let noted = s.take_ui_sounds();
    assert!(noted[at(MenuSound::Back)], "{noted:?}");
    s.tick(t + SETTLE_NS, &[], &mut snap);
    assert_eq!(s.take_ui_sounds(), [false; MenuSound::ALL.len()]);
}

#[test]
fn the_hotkey_hints_setting_reaches_the_theme() {
    let mut live = Settings::default();
    assert!(interface_theme(&live, live.general.menu_scale).hotkey_hints);
    live.general.show_hotkey_hints = false;
    assert!(!interface_theme(&live, Settings::default().general.menu_scale).hotkey_hints);
}

#[test]
fn the_song_row_heights_reach_the_theme() {
    let mut live = Settings::default();
    live.song_select.set_height = 90.0;
    live.song_select.difficulty_height = 40.0;
    let theme = interface_theme(&live, Settings::default().general.menu_scale);
    assert_eq!(theme.song_set_height, 90.0);
    assert_eq!(theme.song_difficulty_height, 40.0);
    // The defaults are the theme's own, lazer's 72 and 45 (ADR-0149).
    let defaults = Settings::default();
    let theme = interface_theme(&defaults, defaults.general.menu_scale);
    assert_eq!(theme.song_set_height, Theme::default().song_set_height);
    assert_eq!(
        theme.song_difficulty_height,
        Theme::default().song_difficulty_height
    );
}

#[test]
fn the_menu_scale_is_the_one_asked_for_and_the_scheme_comes_from_the_live_settings() {
    let mut live = Settings::default();
    live.general.colour_scheme = slam_ui::theme::ColourScheme::Orange;
    let theme = interface_theme(&live, 1.0);
    assert_eq!(theme.scheme, slam_ui::theme::ColourScheme::Orange);
    assert_eq!(theme.ui_scale, 1.0);
    assert_eq!(interface_theme(&live, 1.4).ui_scale, 1.4);
}

#[test]
fn the_settings_panel_takes_the_interfaces_style() {
    let mut live = Settings::default();
    assert!(!interface_theme(&live, 1.0).ui_stable);
    live.general.ui_style = crate::settings::UiStyle::Stable;
    let theme = interface_theme(&live, 1.0);
    assert!(theme.ui_stable);
    // The panel is laid out as stable's (ADR-0320).
    assert!(panel_layout(1920.0, 1080.0, &theme).is_stable());
    assert_eq!(panel_width(1920.0, 1080.0, &theme), 705.0);
}

#[test]
fn the_animations_apply_live_like_the_scheme() {
    use slam_ui::theme::Animations;
    let committed = Settings::default();
    let mut live = committed.clone();
    live.general.animations = Animations::Reduced;
    live.general.animation_speed = 2.0;
    let theme = interface_theme(&live, committed.general.menu_scale);
    assert_eq!(theme.animations, Animations::Reduced);
    assert_eq!(theme.transition_ns(400), 200);
    live.general.animations = Animations::Off;
    assert_eq!(
        interface_theme(&live, committed.general.menu_scale).transition_ns(400),
        0
    );
}

#[test]
fn stable_pause_menu_without_the_skins_buttons_is_slams() {
    use crate::settings::PauseMenuStyle;
    use slam_play::menu_overlay::MenuStyle;
    for (setting, stable, shown) in [
        (PauseMenuStyle::Stable, true, MenuStyle::Stable),
        (PauseMenuStyle::Stable, false, MenuStyle::Slam),
        (PauseMenuStyle::Slam, true, MenuStyle::Slam),
    ] {
        assert_eq!(menu_style(setting, stable), shown);
    }
}

#[test]
fn a_reordering_republish_under_the_selection_makes_no_hover_sound() {
    use crate::menu_sounds::MenuSound;
    let hover = MenuSound::ALL
        .iter()
        .position(|s| *s == MenuSound::Hover)
        .expect("listed");
    let (mut s, mut snap, mut producer) = in_song_select();
    let t = SETTLE_NS;
    // The player moves to the second difficulty of the first set.
    s.tick(t + 1, &[key(KEY_DOWN)], &mut snap);
    assert_eq!(s.song_select().selected(), Some((0, 1)));
    let _ = s.take_ui_sounds();
    // Ratings put the difficulties in the other order: the selection is the same one.
    let mut sets = songs(&[("a", &["Easy", "Hard"]), ("b", &["Insane"])]);
    sets[0].difficulties.reverse();
    let mut published = crate::songs::publish(&sets, SongSelectStatus::Ready, Arc::from(""));
    published.refresh = true;
    producer.push(published).unwrap_or_else(|_| panic!("ring"));
    s.tick(t + 2, &[], &mut snap);
    assert_eq!(s.song_select().selected(), Some((0, 0)));
    assert!(!s.take_ui_sounds()[hover]);
}

/// Closes the settings panel and ticks until it is gone.
fn close_settings_fully(s: &mut ShellState, snap: &mut ShellSnapshot, now: u64) {
    s.close_settings(now);
    s.tick(now + 60 * SETTLE_NS, &[], snap);
    assert!(!s.settings_open());
}

#[test]
fn the_settings_list_comes_back_where_it_was_left() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.open_settings(0);
    let screen = s.settings_screen().expect("panel");
    assert_eq!(screen.position(), (0.0, None));
    assert!(screen.lines() > 10);
    s.panel
        .as_mut()
        .unwrap()
        .screen
        .restore_position(6.0, Some(2));
    close_settings_fully(&mut s, &mut snap, 1);
    s.open_settings(2);
    let screen = s.settings_screen().expect("panel");
    assert_eq!(screen.scroll(), 6.0);
    assert_eq!(screen.shown_scroll(), 6.0);
    assert_eq!(screen.pinned_section(), Some(2));
}

#[test]
fn a_remembered_settings_position_is_held_to_the_list() {
    let mut s = state();
    s.settings_position = (1.0e6, None);
    s.open_settings(0);
    let screen = s.settings_screen().expect("panel");
    assert_eq!(screen.scroll(), (screen.lines() - 1) as f32);
}

#[test]
fn the_blur_shadow_and_cursor_settings_reach_the_theme_whatever_the_effects() {
    let defaults = Settings::default();
    let base = interface_theme(&defaults, defaults.general.menu_scale);
    assert!(base.background_blur > 0.0);
    assert_eq!(base.shadow, 1.0);
    let mut live = defaults.clone();
    live.general.effects = false;
    let theme = interface_theme(&live, defaults.general.menu_scale);
    assert!(!theme.effects);
    assert_eq!(theme.background_blur, base.background_blur);
    live.general.blur_strength = 2.0;
    assert_eq!(
        interface_theme(&live, defaults.general.menu_scale).background_blur,
        base.background_blur * 2.0
    );
    live.general.blur = false;
    assert_eq!(
        interface_theme(&live, defaults.general.menu_scale).background_blur,
        0.0
    );
    live.general.shadow_strength = 1.5;
    assert_eq!(
        interface_theme(&live, defaults.general.menu_scale).shadow,
        1.5
    );
    live.general.shadows = false;
    assert_eq!(
        interface_theme(&live, defaults.general.menu_scale).shadow,
        0.0
    );
    live.general.cursor_spin = false;
    live.general.cursor_ripple = false;
    let fx = interface_theme(&live, defaults.general.menu_scale).cursor_fx;
    assert_eq!(
        (fx.rotate, fx.spin, fx.trail, fx.ripple),
        (true, false, true, false)
    );
}

#[test]
fn the_parallax_follows_its_own_switch_not_the_effects() {
    let mut settings = Settings::default();
    settings.general.effects = false;
    settings.general.parallax = 1.5;
    let mut s =
        ShellState::new(Theme::default(), 1280.0, 720.0, 1.0).with_settings(settings.clone());
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    assert_eq!(snap.parallax, 1.5);
    settings.general.parallax_enabled = false;
    let mut s = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0).with_settings(settings);
    s.tick(0, &[], &mut snap);
    assert_eq!(snap.parallax, 0.0);
}

fn wheel(y: f32) -> InputEvent {
    mouse(InputKind::MouseWheel { x: 0.0, y })
}

const MS: u64 = 1_000_000;

#[test]
fn alt_wheel_shows_the_volume_overlay_then_changes_the_master_volume() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    assert!(!snap.volume.visible);
    // The first notch only shows it, on the master meter.
    s.tick(MS, &[key(KEY_LEFT_ALT), wheel(1.0)], &mut snap);
    assert!(snap.volume.visible);
    assert_eq!(snap.volume.selected, slam_ui::volume::Meter::Master);
    assert_eq!(s.settings().audio.master_volume, 1.0);
    s.tick(300 * MS, &[wheel(-1.0)], &mut snap);
    assert!((s.settings().audio.master_volume - 0.99).abs() < 1e-9);
    assert!((snap.volume.levels[2] - 0.99).abs() < 1e-6);
    // Nothing is saved while it shows; once it hides, once.
    assert!(s.take_save_request().is_none());
    s.tick(800 * MS, &[key_up(KEY_LEFT_ALT)], &mut snap);
    assert!(s.take_save_request().is_none());
    s.tick(1400 * MS, &[], &mut snap);
    assert!(!snap.volume.visible);
    let saved = s.take_save_request().expect("saved on hiding");
    assert!((saved.audio.master_volume - 0.99).abs() < 1e-9);
    assert!(s.take_save_request().is_none());
}

#[test]
fn the_wheel_without_alt_changes_volume_on_the_main_menu() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.tick(MS, &[wheel(-1.0)], &mut snap);
    assert!(snap.volume.visible);
    assert_eq!(s.settings().audio.master_volume, 0.99);
}

#[test]
fn volume_hotkeys_change_and_cycle_the_meters_and_repeat() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    let alt = key(KEY_LEFT_ALT);
    s.tick(MS, &[alt, key(KEY_DOWN)], &mut snap);
    assert!(snap.volume.visible);
    // Alt+Right walks to the music meter; Alt+Down lowers it, held it repeats.
    s.tick(300 * MS, &[key(KEY_RIGHT)], &mut snap);
    assert_eq!(snap.volume.selected, slam_ui::volume::Meter::Music);
    s.tick(600 * MS, &[key(KEY_DOWN)], &mut snap);
    let repeat = mouse(InputKind::KeyRepeat { scancode: KEY_DOWN });
    s.tick(900 * MS, &[repeat], &mut snap);
    assert!((s.settings().audio.music_volume - 0.98).abs() < 1e-9);
    assert_eq!(s.settings().audio.master_volume, 1.0);
    // The menu did not take the arrows meanwhile.
    assert!(matches!(s.stack().top(), AppScreen::Menu(_)));
}

#[test]
fn ctrl_m_mutes_without_changing_the_level() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.tick(MS, &[key(KEY_LEFT_CTRL), key(16)], &mut snap);
    assert!(s.volume_muted());
    assert!(snap.volume.muted && snap.volume.visible);
    assert_eq!(s.settings().audio.master_volume, 1.0);
    s.tick(2 * MS, &[key(16)], &mut snap);
    assert!(!s.volume_muted());
}

#[test]
fn the_volume_overlay_works_while_a_play_has_the_input() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.watch_volume(&[key(KEY_LEFT_ALT), wheel(1.0)], MS);
    s.watch_volume(&[wheel(-2.0)], 300 * MS);
    assert!((s.settings().audio.master_volume - 0.98).abs() < 1e-9);
    s.tick(400 * MS, &[], &mut snap);
    assert!(snap.volume.visible);
}

#[test]
fn the_wheel_over_a_shown_meter_changes_it() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.tick(
        MS,
        &[key(KEY_LEFT_ALT), wheel(1.0), key_up(KEY_LEFT_ALT)],
        &mut snap,
    );
    let layout = s.volume_layout(300 * MS);
    let [x, y] = layout.meters[slam_ui::volume::Meter::Effects.index()]
        .card
        .centre();
    s.tick(
        300 * MS,
        &[mouse(InputKind::MouseMove { x, y }), wheel(-1.0)],
        &mut snap,
    );
    assert_eq!(snap.volume.selected, slam_ui::volume::Meter::Effects);
    assert!((s.settings().audio.effects_volume - 0.99).abs() < 1e-9);
    // The pointer over it keeps it up.
    s.tick(5000 * MS, &[], &mut snap);
    assert!(snap.volume.visible);
}

#[test]
fn the_volume_overlay_uses_the_rings_layout_by_default() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.tick(MS, &[], &mut snap);
    assert_eq!(snap.volume.edge, slam_ui::volume::Edge::Left);
    assert_eq!(snap.volume.style, slam_ui::volume::MeterStyle::Rings);
}

fn wheel_xy(x: f32, y: f32) -> InputEvent {
    mouse(InputKind::MouseWheel { x, y })
}

/// A shell on a song select with a list long enough to scroll.
fn scrolling_song_select() -> (ShellState, ShellSnapshot) {
    let (mut producer, link) = crate::songs::link();
    let mut s = state().with_songs(link);
    let mut snap = ShellSnapshot::default();
    let names: Vec<String> = (0..40).map(|i| format!("set{i}")).collect();
    let sets = songs(
        &names
            .iter()
            .map(|n| (n.as_str(), &["Easy"][..]))
            .collect::<Vec<_>>(),
    );
    producer
        .push(crate::songs::publish(
            &sets,
            SongSelectStatus::Ready,
            Arc::from(""),
        ))
        .unwrap();
    s.tick(0, &[key(KEY_ENTER)], &mut snap);
    s.tick(SETTLE_NS, &[], &mut snap);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    (s, snap)
}

#[test]
fn alt_wheel_is_still_the_volume_with_a_sideways_wheel_about() {
    let (mut s, mut snap) = scrolling_song_select();
    s.tick(
        2 * SETTLE_NS,
        &[key(KEY_LEFT_ALT), wheel_xy(0.0, 1.0)],
        &mut snap,
    );
    assert!(snap.volume.visible);
    assert_eq!(s.song_select().snapshot().scroll, 0.0);
    // A purely horizontal event does not touch the volume.
    let before = s.settings().audio.master_volume;
    s.tick(2 * SETTLE_NS + 400 * MS, &[wheel_xy(1.0, 0.0)], &mut snap);
    assert_eq!(s.settings().audio.master_volume, before);
}

/// Stable's mod keys (ADR-0155): one letter per mod, two mods on a letter stepped through,
/// Shift backwards.
#[test]
fn classic_mod_hotkeys_follow_stable() {
    const KEY_D: u16 = 7;
    const KEY_S: u16 = 22;
    let (s, mut snap, _producer) = in_song_select();
    let mut settings = s.settings().clone();
    settings.song_select.mod_hotkeys = crate::settings::model::ModHotkeyStyle::Classic;
    let mut s = s.with_settings(settings);
    s.tick(at(1), &[key(KEY_F1)], &mut snap);
    // Q is Easy, A Hard Rock (they conflict: the newer wins), F Hidden.
    s.tick(at(2), &[key(KEY_Q)], &mut snap);
    assert_eq!(acronyms(&s), ["EZ"]);
    s.tick(at(3), &[key(KEY_A), key(KEY_F)], &mut snap);
    assert_eq!(acronyms(&s), ["HD", "HR"]);
    // D: Double Time, then Nightcore, then neither.
    s.tick(at(4), &[key(KEY_D)], &mut snap);
    assert_eq!(acronyms(&s), ["DT", "HD", "HR"]);
    s.tick(at(5), &[key(KEY_D)], &mut snap);
    assert_eq!(acronyms(&s), ["HD", "HR", "NC"]);
    s.tick(at(6), &[key(KEY_D)], &mut snap);
    assert_eq!(acronyms(&s), ["HD", "HR"]);
    // Shift + S from neither: the last of the two, Perfect; again, Sudden Death.
    let shift = key(225);
    s.tick(at(7), &[shift, key(KEY_S)], &mut snap);
    assert_eq!(acronyms(&s), ["HD", "HR", "PF"]);
    s.tick(at(8), &[key(KEY_S)], &mut snap);
    assert_eq!(acronyms(&s), ["HD", "HR", "SD"]);
    s.tick(at(9), &[key_up(225)], &mut snap);
    // F again: Hidden off for Traceable, as they exclude each other.
    s.tick(at(10), &[key(KEY_F)], &mut snap);
    assert_eq!(acronyms(&s), ["HR", "SD", "TC"]);
    // W is No Fail, which drops Sudden Death; a letter without a mod does nothing.
    s.tick(at(11), &[key(KEY_W), key(KEY_L)], &mut snap);
    assert_eq!(acronyms(&s), ["HR", "NF", "TC"]);
    // V: Autoplay, then Cinema on the second page (which drops No Fail), then neither.
    const KEY_V: u16 = 25;
    s.tick(at(12), &[key(KEY_V)], &mut snap);
    assert_eq!(acronyms(&s), ["AT", "HR", "NF", "TC"]);
    s.tick(at(13), &[key(KEY_V)], &mut snap);
    assert_eq!(acronyms(&s), ["CN", "HR", "TC"]);
    s.tick(at(14), &[key(KEY_V)], &mut snap);
    assert_eq!(acronyms(&s), ["HR", "TC"]);
}

/// A saved replay shows the toast; a click on it is the toast's, not the screen's under it
/// (ADR-0154).
#[test]
fn a_saved_replay_shows_a_toast_that_takes_its_click() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    assert!(!snap.toast.visible);
    assert_eq!(s.replay_saved(PathBuf::from("/r/a.osr"), 1), None);
    s.tick(2, &[], &mut snap);
    assert!(snap.toast.visible);
    // A second replay replaces the first, which goes back to be freed.
    assert_eq!(
        s.replay_saved(PathBuf::from("/r/b.osr"), 3),
        Some(PathBuf::from("/r/a.osr"))
    );
    let [x, y] = slam_ui::toast::ToastLayout::new(1280.0, 720.0, &Theme::default())
        .rect
        .centre();
    let click = [
        mouse(InputKind::MouseMove { x, y }),
        mouse(InputKind::MouseButton {
            button: MouseButton::Left,
            down: true,
        }),
        mouse(InputKind::MouseButton {
            button: MouseButton::Left,
            down: false,
        }),
    ];
    s.tick(500 * MS, &click, &mut snap);
    assert!(!snap.toast.visible);
    // The main menu under it did not take the click.
    assert!(matches!(s.stack().top(), AppScreen::Menu(_)));
    // It goes by itself after its time.
    s.replay_saved(PathBuf::from("/r/c.osr"), 600 * MS);
    let show = (Theme::default().toast_show_ms as u64 + 1) * 1_000_000;
    s.tick(
        600 * MS + 1,
        &[mouse(InputKind::MouseMove { x: 0.0, y: 0.0 })],
        &mut snap,
    );
    s.tick(600 * MS + show, &[], &mut snap);
    assert!(!snap.toast.visible);
    assert!(
        s.notifications
            .history
            .get(s.notifications.toast_id)
            .is_some()
    );
}

#[test]
fn the_skin_export_notice_explains_the_exports_folder_in_chinese() {
    let mut s = state();
    let loc = Arc::new(slam_ui::i18n::Localizer::builtin().unwrap());
    loc.set_language("zh-CN").unwrap();
    s.set_localizer(loc);
    s.skin_exported(PathBuf::from("exports/我的皮肤.osk"), 1);
    let notice = s
        .notifications
        .history
        .get(s.notifications.toast_id)
        .unwrap();
    assert_eq!(
        notice.detail.as_deref(),
        Some("已将 我的皮肤.osk 保存到 exports 文件夹")
    );
}

/// The export toast has a "Show in folder" button: a click on it hides the toast and does not
/// reach the screen under it.
#[test]
fn the_skin_export_toast_has_a_button_that_takes_its_click() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    s.skin_exported(PathBuf::from("/e/monkvax 2026.osk"), 1);
    s.tick(2, &[], &mut snap);
    assert!(snap.toast.visible && snap.toast.action);
    let layout = s.toast_layout();
    let [x, y] = layout.action.expect("the button").centre();
    s.tick(500 * MS, &[mouse(InputKind::MouseMove { x, y })], &mut snap);
    assert!(snap.toast.action_hover);
    let press = mouse(InputKind::MouseButton {
        button: MouseButton::Left,
        down: true,
    });
    s.tick(501 * MS, &[press], &mut snap);
    assert!(snap.toast.visible);
    s.tick(
        502 * MS,
        &[mouse(InputKind::MouseButton {
            button: MouseButton::Left,
            down: false,
        })],
        &mut snap,
    );
    assert!(!snap.toast.visible);
    assert!(matches!(s.stack().top(), AppScreen::Menu(_)));
}

#[test]
fn the_play_menu_cues_become_menu_sounds() {
    use crate::menu_sounds::MenuSound;
    use slam_play::menu_overlay::MenuCues;
    let at = |sound| {
        MenuSound::ALL
            .iter()
            .position(|s| *s == sound)
            .expect("listed")
    };
    let mut s = state();
    let _ = s.take_ui_sounds();
    s.note_menu_cues(MenuCues::default());
    assert_eq!(s.take_ui_sounds(), [false; MenuSound::ALL.len()]);
    s.note_menu_cues(MenuCues {
        hover: true,
        confirm: true,
        click: true,
    });
    // One action, one sound (ADR-0254).
    let noted = s.take_ui_sounds();
    assert_eq!(noted.iter().filter(|n| **n).count(), 1);
    assert!(noted[at(MenuSound::Enter)]);
    // Leaving the play sounds `menuback` itself: the menu never asks for it.
    assert!(!noted[at(MenuSound::Back)]);
    s.note_menu_cues(MenuCues {
        click: true,
        ..MenuCues::default()
    });
    let noted = s.take_ui_sounds();
    assert_eq!(noted.iter().filter(|n| **n).count(), 1);
    assert!(noted[at(MenuSound::Click)]);
}

#[test]
fn a_listed_score_opens_its_results_and_back_returns_to_the_song_select() {
    use slam_ui::results::Rank;
    use slam_ui::song_select::{ScoreMods, ScorePlayer, ScoreRow};
    let (mut s, mut snap, _producer) = in_song_select();
    s.set_localizer(Arc::new(
        interface_localizer(&crate::settings::Settings::default()).unwrap(),
    ));
    let mut hits = [0; StatKind::COUNT];
    hits[StatKind::Great.index()] = 40;
    hits[StatKind::Miss.index()] = 1;
    let mut maximums = [0; StatKind::COUNT];
    maximums[StatKind::SliderTick.index()] = 9;
    let row = ScoreRow {
        total_score: 765_432,
        accuracy: 0.9876,
        max_combo: 33,
        rank: *b"SH",
        mods: ScoreMods::from_acronyms(["HD", "DT"]),
        multiplier: 1.18,
        date_ms: 1_794_681_000_000,
        hits,
        maximums,
        maximum_combo: 41,
        player: ScorePlayer::new("Guest"),
    };
    s.tick(SETTLE_NS + 1, &[key(KEY_DOWN)], &mut snap);
    let nav = s.open_score(&row, 0);
    assert!(matches!(nav, Some(Nav::Push(AppScreen::Results(_)))));
    let Some(Nav::Push(AppScreen::Results(results))) = nav else {
        unreachable!()
    };
    let data = results.data();
    assert_eq!(
        (data.score, data.rank, data.combo, data.max_combo),
        (765_432, Rank::SH, 33, 41)
    );
    assert_eq!(data.stats[StatKind::Great.index()].value, 40);
    assert_eq!(data.stats[StatKind::Miss.index()].value, 1);
    assert!(data.rows().any(|(kind, _)| kind == StatKind::SliderTick));
    assert!(data.title.ends_with("[Hard]"), "{}", data.title);
    let mods: Vec<&str> = data.mods.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["HD", "DT"]);
    assert!(data.extra.played_by.contains("Guest"));
    assert!(data.extra.health.is_empty());
    assert_eq!(data.average_hit_error, None);
    // The beatmap is the one Retry plays.
    assert_eq!(s.last_title(), "a - a [Hard]");
}

#[test]
fn an_opened_score_goes_back_and_retries_like_the_results_of_a_play() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.set_localizer(Arc::new(
        interface_localizer(&crate::settings::Settings::default()).unwrap(),
    ));
    s.tick(SETTLE_NS + 1, &[key(KEY_DOWN)], &mut snap);
    let row = slam_ui::song_select::ScoreRow::default();
    let nav = s.open_score(&row, 0).unwrap();
    s.stack.navigate(nav, SETTLE_NS + 2);
    let now = 3 * SETTLE_NS;
    s.tick(now, &[], &mut snap);
    assert!(matches!(s.stack().top(), AppScreen::Results(_)));
    assert_eq!(s.stack().depth(), 3);
    // Retry plays the selected difficulty.
    s.tick(now + 1, &[key(KEY_R)], &mut snap);
    assert!(s.is_loading());
    assert!(s.take_retry_request());
    assert_eq!(s.last_title(), "a - a [Hard]");
    // Back (cancelling the load first) returns to the song select.
    s.tick(now + 2, &[key(KEY_ESCAPE)], &mut snap);
    s.tick(now + 3, &[key(KEY_ESCAPE)], &mut snap);
    s.tick(now + 3 + SETTLE_NS, &[], &mut snap);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
}

fn held(scancode: u16, down: bool) -> InputEvent {
    InputEvent {
        time_ns: 0,
        kind: InputKind::Key { scancode, down },
    }
}

#[test]
fn ctrl_backspace_erases_a_word_on_press_and_on_repeat() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(at(1), &[text("one two three")], &mut snap);
    s.tick(at(2), &[held(KEY_LEFT_CTRL, true)], &mut snap);
    s.tick(at(3), &[key(KEY_BACKSPACE)], &mut snap);
    assert_eq!(s.song_select().query().as_str(), "one two ");
    s.tick(at(4), &[repeat(KEY_BACKSPACE)], &mut snap);
    assert_eq!(s.song_select().query().as_str(), "one ");
    s.tick(at(5), &[held(KEY_LEFT_CTRL, false)], &mut snap);
    s.tick(at(6), &[key(KEY_BACKSPACE)], &mut snap);
    assert_eq!(s.song_select().query().as_str(), "one");
}

#[test]
fn typing_and_erasing_make_key_sounds() {
    use crate::menu_sounds::MenuSound;
    let at_sound = |sound| MenuSound::ALL.iter().position(|s| *s == sound).unwrap();
    let (mut s, mut snap, _producer) = in_song_select();
    let _ = s.take_ui_sounds();
    s.tick(at(1), &[text("a")], &mut snap);
    let noted = s.take_ui_sounds();
    assert!(noted[at_sound(MenuSound::Type)] && !noted[at_sound(MenuSound::Erase)]);
    s.tick(at(2), &[key(KEY_BACKSPACE)], &mut snap);
    let noted = s.take_ui_sounds();
    assert!(noted[at_sound(MenuSound::Erase)] && !noted[at_sound(MenuSound::Type)]);
}

#[test]
fn the_side_button_filter_keeps_other_events() {
    let x1 = |down| {
        mouse(InputKind::MouseButton {
            button: MouseButton::X1,
            down,
        })
    };
    let left = mouse(InputKind::MouseButton {
        button: MouseButton::Left,
        down: true,
    });
    let mut scratch = Vec::new();
    let events = [x1(true), left, key(KEY_ESCAPE), x1(false)];
    let kept = without_side_buttons(&events, &mut scratch);
    assert_eq!(kept, [left, key(KEY_ESCAPE)]);
    let plain = [left];
    assert_eq!(without_side_buttons(&plain, &mut Vec::new()), plain);
}

#[test]
fn the_mod_select_overlay_pops_in_and_out_with_sounds() {
    use crate::menu_sounds::MenuSound;
    let at = |sound| {
        MenuSound::ALL
            .iter()
            .position(|s| *s == sound)
            .expect("listed")
    };
    let (mut s, mut snap, _producer) = in_song_select();
    let _ = s.take_ui_sounds();
    let t = SETTLE_NS;
    s.song_select.mods_mut().open();
    s.tick(t + 1, &[], &mut snap);
    let noted = s.take_ui_sounds();
    assert!(noted[at(MenuSound::ModsOpen)] && noted[at(MenuSound::ModColumn)]);
    assert!(!noted[at(MenuSound::ModsClose)]);
    s.tick(t + 2, &[], &mut snap);
    assert!(!s.take_ui_sounds()[at(MenuSound::ModsOpen)]);
    s.song_select.mods_mut().close();
    s.tick(t + 3, &[], &mut snap);
    let noted = s.take_ui_sounds();
    assert!(noted[at(MenuSound::ModsClose)] && !noted[at(MenuSound::ModColumn)]);
}

fn button_press(button: MouseButton, down: bool) -> InputEvent {
    mouse(InputKind::MouseButton { button, down })
}

fn presets_of(s: &ShellState) -> Vec<&str> {
    s.settings
        .song_select
        .mod_presets
        .iter()
        .map(String::as_str)
        .collect()
}

/// The centre of the tile `index` of `column`, as the panel lays it out now.
fn tile_centre(s: &ShellState, column: usize, index: usize) -> [f32; 2] {
    s.song_layout
        .mods
        .arranged(s.song_select.mods().flow())
        .tile_rect(column, index, s.song_select.mods().flow())
        .expect("the tile is shown")
        .centre()
}

/// The tile of the mod `acronym`.
fn tile_of(s: &ShellState, acronym: &str) -> (usize, usize) {
    let (column, index, _, _) = s
        .song_select
        .mods()
        .iter()
        .find(|(_, _, a, _)| *a == acronym)
        .expect("the mod has a tile");
    (column, index)
}

/// Moves the pointer to the presets column's row `row` (the save row past the presets)
/// and clicks it with `button`.
fn preset_click(
    s: &mut ShellState,
    snap: &mut ShellSnapshot,
    n: u64,
    row: usize,
    button: MouseButton,
) {
    let [x, y] = s
        .song_layout
        .mods
        .arranged(s.song_select.mods().flow())
        .preset_rect(row, s.song_select.mods().flow())
        .expect("the row is shown")
        .centre();
    s.tick(
        at(n),
        &[
            mouse(InputKind::MouseMove { x, y }),
            button_press(button, true),
            button_press(button, false),
        ],
        snap,
    );
}

#[test]
fn the_panel_saves_applies_and_removes_mod_presets() {
    let (mut s, mut snap, _producer) = in_song_select();
    // Double Time selected through the panel, which stays open.
    s.tick(at(1), &[key(KEY_F1), key(KEY_F)], &mut snap);
    assert_eq!(acronyms(&s), ["DT"]);
    assert!(presets_of(&s).is_empty());
    // The save row opens the form; Enter keeps the selection: saved and shown, and it is
    // the current preset.
    preset_click(&mut s, &mut snap, 2, 0, MouseButton::Left);
    assert!(song_view(&snap).mods.save.is_some());
    // Without a name Enter keeps nothing; with one it keeps the preset.
    s.tick(at(2), &[key(KEY_ENTER)], &mut snap);
    assert!(presets_of(&s).is_empty());
    s.tick(at(2), &[text("Fast"), key(KEY_ENTER)], &mut snap);
    assert!(song_view(&snap).mods.save.is_none());
    assert_eq!(presets_of(&s), ["Fast | DT"]);
    assert!(s.take_save_request().is_some());
    assert_eq!(song_view(&snap).presets[0].mods, "DT");
    assert_eq!(song_view(&snap).presets[0].name, "Fast");
    assert_eq!(song_view(&snap).mods.current_preset, Some(0));
    // The same mods again are not kept twice.
    preset_click(&mut s, &mut snap, 3, 1, MouseButton::Left);
    s.tick(at(3), &[text("Again"), key(KEY_ENTER)], &mut snap);
    assert_eq!(presets_of(&s), ["Fast | DT"]);
    // Backspace deselects; applying the preset selects its mods again.
    s.tick(at(4), &[key(KEY_BACKSPACE)], &mut snap);
    assert!(acronyms(&s).is_empty());
    preset_click(&mut s, &mut snap, 5, 0, MouseButton::Left);
    assert_eq!(acronyms(&s), ["DT"]);
    // A changed setting is a different set.
    s.tick(at(6), &[key(KEY_LEFT_CTRL), key(KEY_UP)], &mut snap);
    s.tick(at(7), &[key_up(KEY_LEFT_CTRL)], &mut snap);
    preset_click(&mut s, &mut snap, 8, 1, MouseButton::Left);
    s.tick(at(8), &[text("Faster"), key(KEY_ENTER)], &mut snap);
    assert_eq!(presets_of(&s).len(), 2);
    assert!(presets_of(&s)[1].starts_with("Faster | DT(speed_change="));
    // A right click opens the preset's menu; Delete held to the end removes it.
    preset_click(&mut s, &mut snap, 9, 0, MouseButton::Right);
    assert_eq!(presets_of(&s).len(), 2);
    let menu = song_view(&snap).mods.menu.expect("the menu is open");
    let [x, y] = s
        .song_layout
        .mods
        .menu_row(menu.at, slam_ui::song_select::MenuItem::Delete)
        .centre();
    s.tick(
        at(10),
        &[
            mouse(InputKind::MouseMove { x, y }),
            button_press(MouseButton::Left, true),
        ],
        &mut snap,
    );
    s.tick(at(11), &[], &mut snap);
    assert_eq!(presets_of(&s).len(), 2, "not held long enough yet");
    s.tick(at(11) + 400_000_000, &[], &mut snap);
    assert_eq!(presets_of(&s).len(), 1);
    assert!(presets_of(&s)[0].starts_with("Faster | DT(speed_change="));
    assert_eq!(song_view(&snap).presets.len(), 1);
    assert!(song_view(&snap).mods.menu.is_none());
}

#[test]
fn the_preset_menu_edits_drops_the_skin_and_updates_the_mods() {
    use slam_ui::song_select::MenuItem;
    let (mut s, mut snap, _producer) = in_song_select();
    s.rows.swap_skins(&mut vec!["Rafis".to_owned()]);
    s.settings.song_select.mod_presets = vec!["Farm | HD DT | skin=Rafis".to_owned()];
    s.sync_presets();
    s.tick(at(1), &[key(KEY_F1), key(KEY_A)], &mut snap);
    let pick = |s: &mut ShellState, snap: &mut ShellSnapshot, n: u64, item: MenuItem| {
        preset_click(s, snap, n, 0, MouseButton::Right);
        let menu = song_view(snap).mods.menu.expect("the menu is open");
        let at_flow = s.song_layout.mods.arranged(s.song_select.mods().flow());
        let [x, y] = at_flow.menu_row(menu.at, item).centre();
        s.tick(
            at(n),
            &[
                mouse(InputKind::MouseMove { x, y }),
                button_press(MouseButton::Left, true),
                button_press(MouseButton::Left, false),
            ],
            snap,
        );
    };
    // Edit: the form opens with the name; a new name keeps the mods and the skin.
    pick(&mut s, &mut snap, 2, MenuItem::Edit);
    let form = song_view(&snap).mods.save.expect("the form is open");
    assert_eq!(form.name.as_str(), "Farm");
    assert_eq!(form.editing, Some(0));
    s.tick(
        at(3),
        &[key(KEY_BACKSPACE), text("ming"), key(KEY_ENTER)],
        &mut snap,
    );
    assert_eq!(presets_of(&s), ["Farming | HD DT | skin=Rafis"]);
    // Update with the selected mods (Hard Rock): the name and the skin stay.
    pick(&mut s, &mut snap, 4, MenuItem::Update);
    assert_eq!(presets_of(&s), ["Farming | HR | skin=Rafis"]);
    // Remove the skin.
    pick(&mut s, &mut snap, 5, MenuItem::RemoveSkin);
    assert_eq!(presets_of(&s), ["Farming | HR"]);
    assert!(song_view(&snap).mods.menu.is_none());
    // Esc closes an open menu without leaving the panel.
    preset_click(&mut s, &mut snap, 6, 0, MouseButton::Right);
    s.tick(at(7), &[key(KEY_ESCAPE)], &mut snap);
    assert!(song_view(&snap).mods.menu.is_none());
    assert!(song_view(&snap).mods.open);
}

#[test]
fn the_save_form_keeps_a_name_and_the_skin_in_use() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.rows.swap_skins(&mut vec!["Rafis".to_owned()]);
    s.select_skin(Some("Rafis".to_owned()));
    s.tick(at(1), &[key(KEY_F1), key(KEY_F)], &mut snap);
    assert_eq!(song_view(&snap).skin_in_use.as_deref(), Some("Rafis"));
    preset_click(&mut s, &mut snap, 2, 0, MouseButton::Left);
    // The letters type the name instead of toggling mods; Right picks the skin in use.
    s.tick(
        at(3),
        &[key(KEY_A), text("Farm"), key(KEY_RIGHT)],
        &mut snap,
    );
    assert_eq!(acronyms(&s), ["DT"]);
    let form = song_view(&snap).mods.save.expect("the form is open");
    assert_eq!(form.name.as_str(), "Farm");
    assert_eq!(form.skin, slam_ui::song_select::SaveSkin::Current);
    s.tick(at(4), &[key(KEY_ENTER)], &mut snap);
    assert_eq!(presets_of(&s), ["Farm | DT | skin=Rafis"]);
    assert_eq!(song_view(&snap).presets[0].name, "Farm");
    // Esc drops a form without keeping anything; a second Esc closes the panel.
    preset_click(&mut s, &mut snap, 5, 1, MouseButton::Left);
    s.tick(at(6), &[text("x"), key(KEY_ESCAPE)], &mut snap);
    assert!(song_view(&snap).mods.save.is_none());
    assert!(song_view(&snap).mods.open);
    assert_eq!(presets_of(&s).len(), 1);
}

#[test]
fn the_current_preset_follows_the_mods_and_the_skin() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.rows
        .swap_skins(&mut vec!["Rafis".to_owned(), "Other".to_owned()]);
    s.settings.song_select.mod_presets = vec![
        "Farm | HD DT | skin=Rafis".to_owned(),
        "Hard | HD HR".to_owned(),
    ];
    s.sync_presets();
    s.tick(at(1), &[key(KEY_F1)], &mut snap);
    // A preset with another skin switches to it and says so.
    preset_click(&mut s, &mut snap, 2, 0, MouseButton::Left);
    assert_eq!(s.settings.skin.name.as_deref(), Some("Rafis"));
    assert_eq!(&*snap.skin_osd.words.name, "Rafis");
    assert_eq!(song_view(&snap).mods.current_preset, Some(0));
    // Another mod: no preset is current.
    s.tick(at(3), &[key(KEY_A)], &mut snap);
    assert_eq!(song_view(&snap).mods.current_preset, None);
    s.tick(at(4), &[key(KEY_A)], &mut snap);
    assert_eq!(song_view(&snap).mods.current_preset, Some(0));
    // Another skin: the preset that keeps a skin is not current; one without a skin is.
    s.select_skin(Some("Other".to_owned()));
    s.tick(at(5), &[], &mut snap);
    assert_eq!(song_view(&snap).mods.current_preset, None);
    preset_click(&mut s, &mut snap, 6, 1, MouseButton::Left);
    assert_eq!(song_view(&snap).mods.current_preset, Some(1));
    assert_eq!(s.settings.skin.name.as_deref(), Some("Other"));
}

#[test]
fn a_preset_that_is_there_already_is_named_in_a_toast() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.settings.song_select.mod_presets = vec!["Fast | DT".to_owned()];
    s.sync_presets();
    s.tick(at(1), &[key(KEY_F1), key(KEY_F)], &mut snap);
    preset_click(&mut s, &mut snap, 2, 1, MouseButton::Left);
    s.tick(at(3), &[text("Again"), key(KEY_ENTER)], &mut snap);
    assert_eq!(presets_of(&s), ["Fast | DT"]);
    assert_eq!(snap.toast.variant, crate::import::TOAST_PRESET_EXISTS);
}

#[test]
fn at_most_twelve_presets_are_kept() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.settings.song_select.mod_presets = [
        "HD", "HR", "EZ", "HT", "SD", "PF", "NF", "DT", "NC", "DC", "HD HR", "EZ HD",
    ]
    .map(str::to_owned)
    .to_vec();
    s.sync_presets();
    s.tick(at(1), &[key(KEY_F1), key(KEY_F)], &mut snap);
    assert_eq!(song_view(&snap).presets.len(), 12);
    s.pin_preset(0);
    assert_eq!(presets_of(&s).len(), 12, "no room for a thirteenth");
    // Each applies its own mods.
    preset_click(&mut s, &mut snap, 2, 1, MouseButton::Left);
    assert_eq!(acronyms(&s), ["HR"]);
}

#[test]
fn a_preset_with_a_name_and_a_skin_shows_them_and_switches_the_skin() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.rows.swap_skins(&mut vec!["Rafis".to_owned()]);
    s.settings.song_select.mod_presets = vec![
        "Farm | HD DT | skin=Rafis".to_owned(),
        "Old | HR | skin=Gone".to_owned(),
    ];
    s.sync_presets();
    s.tick(at(1), &[key(KEY_F1)], &mut snap);
    let presets = &song_view(&snap).presets;
    assert_eq!(presets[0].name, "Farm");
    assert_eq!(presets[0].mods, "HD DT");
    assert_eq!(presets[0].skin.as_deref(), Some("Rafis"));
    assert!(!presets[0].skin_missing);
    assert!(presets[1].skin_missing);
    preset_click(&mut s, &mut snap, 2, 0, MouseButton::Left);
    assert_eq!(acronyms(&s), ["DT", "HD"]);
    assert_eq!(s.settings.skin.name.as_deref(), Some("Rafis"));
    // A skin that is gone: the mods go on, the skin stays and a toast says why.
    preset_click(&mut s, &mut snap, 3, 1, MouseButton::Left);
    assert_eq!(acronyms(&s), ["HR"]);
    assert_eq!(s.settings.skin.name.as_deref(), Some("Rafis"));
    assert_eq!(snap.toast.variant, crate::import::TOAST_PRESET_SKIN);
}

#[test]
fn a_preset_with_nothing_known_applies_nothing() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.settings.song_select.mod_presets = vec!["ZZ".to_owned()];
    s.sync_presets();
    s.apply_preset(0, 0);
    assert!(acronyms(&s).is_empty());
    s.tick(at(1), &[], &mut snap);
}

#[test]
fn a_preset_with_classic_applies_without_it_in_the_stable_profile() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.settings.song_select.mod_presets = vec!["CL HD".to_owned()];
    s.sync_presets();
    s.settings.gameplay.rules = RulesProfile::Stable;
    s.sync_rules();
    s.apply_preset(0, 0);
    assert_eq!(acronyms(&s), ["HD"]);
    s.tick(at(1), &[], &mut snap);
}

#[test]
fn right_clicking_a_mod_with_settings_opens_them_beside_its_tile() {
    use slam_ui::song_select::CustomisationState;
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(at(1), &[key(KEY_F1)], &mut snap);
    let dt = tile_of(&s, "DT");
    let [x, y] = tile_centre(&s, dt.0, dt.1);
    // Not selected yet: the right click selects it and opens its settings beside it,
    // with its rows only.
    s.tick(
        at(2),
        &[
            mouse(InputKind::MouseMove { x, y }),
            button_press(MouseButton::Right, true),
        ],
        &mut snap,
    );
    assert_eq!(acronyms(&s), ["DT"]);
    let c = customise(&snap);
    assert_eq!(c.state, CustomisationState::Expanded);
    assert_eq!(c.tile, dt);
    // Its own rows only: one header, then its settings.
    assert_eq!(c.rows().iter().filter(|r| r.is_header()).count(), 1);
    assert!(c.rows()[0].is_header() && c.rows().len() > 1);
    // Another right click closes them.
    s.tick(at(3), &[button_press(MouseButton::Right, true)], &mut snap);
    assert_eq!(customise(&snap).state, CustomisationState::Collapsed);
    assert!(song_view(&snap).mods.open);
    // A mod without settings does nothing on a right click.
    let hr = tile_of(&s, "HR");
    let [x, y] = tile_centre(&s, hr.0, hr.1);
    s.tick(
        at(4),
        &[
            mouse(InputKind::MouseMove { x, y }),
            button_press(MouseButton::Right, true),
        ],
        &mut snap,
    );
    assert_eq!(acronyms(&s), ["DT"]);
    assert_eq!(customise(&snap).state, CustomisationState::Collapsed);
}

#[test]
fn the_tiles_know_their_keys_settings_and_what_rules_them_out() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(at(1), &[key(KEY_F1), key(KEY_A)], &mut snap);
    assert_eq!(acronyms(&s), ["HR"]);
    let view = &song_view(&snap).mods;
    let (ez, hr, dt, hd) = (
        tile_of(&s, "EZ"),
        tile_of(&s, "HR"),
        tile_of(&s, "DT"),
        tile_of(&s, "HD"),
    );
    // Easy goes with no Hard Rock; Hidden does.
    let columns = s.song_select.mods().columns();
    let bit = slam_ui::song_select::mod_select::tile_bit(columns, hr.0, hr.1).unwrap();
    assert_eq!(view.blockers[ez.0][ez.1], 1 << bit);
    assert_eq!(view.blockers[hd.0][hd.1], 0);
    // The sequential keys: Q for the first of the first column, A for the second's.
    assert_eq!(view.hotkeys[ez.0][ez.1], b'Q');
    assert_eq!(view.hotkeys[hr.0][hr.1], b'A');
    assert_eq!(view.hotkeys[4].iter().filter(|&&k| k != 0).count(), 0);
    // Double Time has settings, Hard Rock none.
    assert!(view.configurable[dt.0] >> dt.1 & 1 != 0);
    assert!(view.configurable[hr.0] >> hr.1 & 1 == 0);
}

#[test]
fn ctrl_f_types_into_the_mod_search_instead_of_toggling() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(
        at(1),
        &[
            key(KEY_F1),
            key(KEY_LEFT_CTRL),
            key(KEY_F),
            key_up(KEY_LEFT_CTRL),
        ],
        &mut snap,
    );
    assert!(s.song_select.mods().is_searching());
    // The letter is typed as text: no mod toggles.
    s.tick(at(2), &[key(KEY_F), text("hd")], &mut snap);
    assert!(acronyms(&s).is_empty());
    assert_eq!(s.song_select.mods().search().as_str(), "hd");
    let hd = tile_of(&s, "HD");
    assert!(s.song_select.mods().visible()[hd.0] >> hd.1 & 1 != 0);
    let hr = tile_of(&s, "HR");
    assert!(s.song_select.mods().visible()[hr.0] >> hr.1 & 1 == 0);
    // Esc clears, then leaves the box; the letters toggle again.
    s.tick(at(3), &[key(KEY_ESCAPE), key(KEY_ESCAPE)], &mut snap);
    assert!(!s.song_select.mods().is_searching());
    s.tick(at(4), &[key(KEY_A)], &mut snap);
    assert_eq!(acronyms(&s), ["HR"]);
}

#[test]
fn random_mods_pick_one_to_three_that_go_together() {
    let (mut s, mut snap, _producer) = in_song_select();
    s.tick(at(1), &[key(KEY_F1)], &mut snap);
    let allowed: Vec<&str> = [0, 1, 3]
        .iter()
        .flat_map(|&c| s.song_select.mods().columns()[c].iter().copied())
        .collect();
    for n in 0..40 {
        s.random_mods();
        let picked = acronyms(&s);
        assert!((1..=3).contains(&picked.len()), "{picked:?}");
        assert!(picked.iter().all(|a| allowed.contains(a)), "{picked:?}");
        assert!(s.selected_mods().check_compatible().is_ok(), "{picked:?}");
        s.tick(at(2 + n), &[], &mut snap);
    }
    // Only among the tiles the search shows.
    s.tick(
        at(50),
        &[
            key(KEY_LEFT_CTRL),
            key(KEY_F),
            key_up(KEY_LEFT_CTRL),
            text("hd"),
        ],
        &mut snap,
    );
    s.random_mods();
    assert_eq!(acronyms(&s), ["HD"]);
}

#[test]
fn the_toolbar_stays_on_the_results_by_default() {
    let (mut s, mut snap, _producer, now) = in_results();
    let ms = (s.theme.toolbar_slide_ms * 1e6) as u64;
    s.tick(now + 1, &[], &mut snap);
    s.tick(now + 1 + ms, &[], &mut snap);
    assert!(snap.toolbar.visible);
}

#[test]
fn the_toolbar_is_hidden_on_the_results_and_slides_back_on_the_song_select() {
    let (mut s, mut snap, _producer, now) = in_results();
    // The setting hides it there (ADR-0249).
    s.settings.general.results_toolbar = crate::settings::ResultsToolbar::Hidden;
    // The slide out takes its time; after it nothing of the bar shows.
    let ms = (s.theme.toolbar_slide_ms * 1e6) as u64;
    s.tick(now + 1, &[], &mut snap);
    s.tick(now + 1 + ms, &[], &mut snap);
    assert!(!snap.toolbar.visible);
    assert_eq!(snap.toolbar.slide, 0.0);
    // Input on the bar's place goes to the results, not to the toolbar.
    assert!(!s.toolbar_input(
        InputKind::MouseButton {
            button: MouseButton::Left,
            down: true
        },
        now + 1 + ms
    ));
    s.tick(now + 2 + ms, &[key(KEY_ESCAPE)], &mut snap);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    // Back on the song select it comes in with the arriving screen (ADR-0126).
    let later = now + 2 + ms;
    assert!(snap.toolbar.visible);
    s.tick(later + TRANSITION_NS / 2, &[], &mut snap);
    assert!(snap.toolbar.slide > 0.0 && snap.toolbar.slide < 1.0);
    assert!(snap.toolbar.follows);
    // Then its own slide finishes from where the transition left it.
    s.tick(later + ms.max(SETTLE_NS), &[], &mut snap);
    s.tick(later + ms.max(SETTLE_NS) + ms + 1, &[], &mut snap);
    assert_eq!(snap.toolbar.slide, 1.0);
}

#[test]
fn the_results_start_at_the_top_without_the_toolbars_offset() {
    let s = state();
    assert_eq!(
        s.results_layout.title.y,
        s.theme.results_margin * s.theme.scale(720.0)
    );
}

#[test]
fn the_toolbar_is_there_as_the_menu_shows_after_the_intro() {
    use slam_ui::intro::{LENGTH_NS, REVEAL_NS};
    let mut s = state().with_intro(IntroKind::Rifts, Arc::new(AtomicBool::new(true)));
    let mut snap = ShellSnapshot::default();
    let t0 = 1_000;
    s.tick(t0, &[], &mut snap);
    // Behind the rifts nothing of the bar moves yet.
    s.tick(t0 + REVEAL_NS - 1, &[], &mut snap);
    assert_eq!(snap.toolbar.slide, 0.0);
    assert!(!snap.toolbar.visible);
    // From the impact on the bar starts sliding in with the menu.
    s.tick(t0 + REVEAL_NS, &[], &mut snap);
    assert!(snap.toolbar.visible);
    let ms = (s.theme.toolbar_slide_ms * 1e6) as u64;
    s.tick(t0 + REVEAL_NS + ms / 2, &[], &mut snap);
    assert!(snap.toolbar.slide > 0.0 && snap.toolbar.slide < 1.0);
    // It is in before the last sparks of the intro are gone, and stays.
    s.tick(t0 + REVEAL_NS + ms, &[], &mut snap);
    assert_eq!(snap.toolbar.slide, 1.0);
    s.tick(t0 + LENGTH_NS, &[], &mut snap);
    assert_eq!(snap.intro, None);
    assert_eq!(snap.toolbar.slide, 1.0);
}

#[test]
fn a_skipped_intro_brings_the_toolbar_with_the_menu() {
    let mut s = state().with_intro(IntroKind::Rifts, Arc::new(AtomicBool::new(true)));
    let mut snap = ShellSnapshot::default();
    s.tick(1_000, &[], &mut snap);
    s.tick(1_000_000, &[key(KEY_ENTER)], &mut snap);
    assert!(snap.intro.is_some_and(|i| i.skipped));
    s.tick(1_000_000 + 1, &[], &mut snap);
    assert!(snap.toolbar.visible, "the bar comes in with the skip");
    // The bar does not take the skipping click, nor any press while the intro shows.
    assert!(!s.toolbar_input(
        InputKind::MouseButton {
            button: MouseButton::Left,
            down: true
        },
        1_000_000 + 2
    ));
}

#[test]
fn ctrl_f5_rescans_the_library_and_f5_alone_does_not() {
    let (mut s, _snap, _producer) = in_song_select();
    let f5 = InputKind::Key {
        scancode: KEY_F5,
        down: true,
    };
    assert!(!matches!(s.screen_input(f5), Some(ScreenInput::Rescan)));
    s.track_modifiers(InputKind::Key {
        scancode: KEY_LEFT_CTRL,
        down: true,
    });
    assert!(matches!(s.screen_input(f5), Some(ScreenInput::Rescan)));
}

#[test]
fn an_imported_skin_becomes_the_skin_in_use() {
    let dir = std::env::temp_dir().join(format!("slam-shell-osk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let archive = dir.join("pack.osk");
    std::fs::write(
        &archive,
        crate::import::tests::raw_zip(&[("Dir/skin.ini", b"[General]\nName: Fresh\n")]),
    )
    .unwrap();
    let mut s = state();
    s.settings.paths.songs = Some(dir.join("osu").join("Songs"));
    s.settings.skin.name = Some("Old".to_owned());
    s.settings.skin.profile = Some("preset".to_owned());
    let (drops, mut callback) = crate::import::drop_queue();
    s = s.with_imports(crate::import::Imports {
        drops,
        importer: crate::import::Importer::spawn().unwrap(),
        replays: None,
        hud_layouts: None,
        results_layouts: None,
    });
    callback(archive);
    for n in 0..2000u64 {
        s.receive_imports(n);
        if s.settings.skin.name.as_deref() == Some("Fresh") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(s.settings.skin.name.as_deref(), Some("Fresh"));
    assert_eq!(s.settings.skin.profile, None);
    assert!(s.save_request.is_some());
    assert!(dir.join("osu/Skins/Fresh/skin.ini").exists());
    assert!(s.toast.frame().dynamic);
    assert_eq!(&*s.toast_text.text, "Fresh");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_playlist_played_on_the_song_select_waits_for_the_main_menu() {
    let mut fixture = host("playlist-waits", true);
    let (mut s, mut snap) = listing(&fixture);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    s.play_playlist("P");
    fixture.host.advance(SETTLE_NS + 10, &mut s);
    assert!(
        fixture.host.play_on_menu,
        "the song select owns the music: the first track waits"
    );
    assert_eq!(s.next_track.source(), Some("P"));
    // Back on the main menu it is asked for once.
    s.tick(SETTLE_NS + 20, &[key(KEY_ESCAPE)], &mut snap);
    s.tick(3 * SETTLE_NS, &[], &mut snap);
    assert!(matches!(s.stack().top(), AppScreen::Menu(_)));
    fixture.host.advance(3 * SETTLE_NS + 1, &mut s);
    assert!(!fixture.host.play_on_menu);
}

#[test]
fn the_player_commands_are_carried_out_without_a_host() {
    let (mut s, _snap, _producer) = in_song_select();
    s.player_command(next_track::PlayerCommand::PlaylistCreate {
        name: "Mine".into(),
    });
    assert!(!s.update_player(1));
    assert!(s.take_player_commands().is_empty());
    assert_eq!(s.next_track.playlists.list().len(), 1);
    assert_eq!(&*s.now_text.model.playlists[0].name, "Mine");
    // A playlist asked to play is reported; the host (when there is one) starts it.
    s.play_playlist("Mine");
    assert!(s.update_player(2));
    assert_eq!(s.next_track.source(), Some("Mine"));
}

#[test]
fn the_menu_music_follows_the_settings_screens_edit_at_once() {
    let mut fixture = host("live-menu-music", true);
    let (mut producer, link) = crate::songs::link();
    let mut s = state().with_songs(link);
    let mut snap = ShellSnapshot::default();
    let mut sets = songs(&[("set", &["Normal"])]);
    sets[0].difficulties[0].path = fixture.dir.join("map.osu");
    sets[0].difficulties[0].audio = "audio.wav".to_owned();
    producer
        .push(crate::songs::publish(
            &sets,
            SongSelectStatus::Ready,
            Arc::from(""),
        ))
        .unwrap();
    s.tick(0, &[key(KEY_ENTER)], &mut snap);
    s.tick(SETTLE_NS, &[], &mut snap);
    // The committed settings say no music; the open settings screen's edit says yes.
    let mut committed = s.settings().clone();
    committed.audio.menu_music = false;
    s = s.with_settings(committed.clone());
    let mut live = committed;
    live.audio.menu_music = true;
    s.editing = Some(live);
    let now = 10 * SELECTION_DEBOUNCE_NS;
    fixture.host.advance(now, &mut s);
    fixture.host.advance(now + SELECTION_DEBOUNCE_NS, &mut s);
    assert!(
        fixture.host.menu_music.has_track(),
        "the edit counts before it is committed"
    );
}

#[test]
fn the_menu_to_song_select_storyboard_flies_the_logo_and_stages_both_screens() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    s.tick(10, &[key(KEY_ENTER)], &mut snap);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    let ms = 1_000_000;
    s.tick(10 + 200 * ms, &[], &mut snap);
    let poses: Vec<Pose> = snap.layers.iter().flatten().map(|l| l.pose).collect();
    assert_eq!(poses.len(), 2);
    assert!(matches!(poses[0].stage, Stage::Leave { back: false, .. }));
    assert!(matches!(poses[1].stage, Stage::Enter { back: false, .. }));
    // Both draw themselves: no plain fade or slide on top of the storyboard.
    assert!(poses.iter().all(|p| p.opacity == 1.0 && p.offset == 0.0));
    let flying = snap.logo_flight.expect("the logo flies to the corner");
    assert!(flying.size > s.song_layout.logo_size, "still shrinking");
    // After landing at 360 ms, the logo remains above the stack through 600 ms.
    s.tick(10 + 400 * ms, &[], &mut snap);
    let landed = snap.logo_flight.expect("the source menu still has a layer");
    assert_eq!(landed.centre, s.song_layout.logo_centre);
    assert_eq!(landed.size, s.song_layout.logo_size);
    assert_eq!(layers(&snap), 2);
    s.tick(10 + 601 * ms, &[], &mut snap);
    assert_eq!(layers(&snap), 1);
    assert_eq!(snap.layers[0].as_ref().unwrap().pose, Pose::SHOWN);
    assert!(snap.logo_flight.is_none());

    let back = 10 + 650 * ms;
    s.tick(back, &[key(KEY_ESCAPE)], &mut snap);
    s.tick(back + 350 * ms, &[], &mut snap);
    assert_eq!(layers(&snap), 2);
    assert!(
        snap.logo_flight.is_some(),
        "the landed logo still owns the drawing"
    );
    s.tick(back + 401 * ms, &[], &mut snap);
    assert_eq!(layers(&snap), 1);
    assert!(snap.logo_flight.is_none());
}

/// Where and how large the draw side shows the logo: the flying one, else the menu's own.
fn logo_on_screen(snap: &ShellSnapshot, map: &Affine) -> ([f32; 2], f32) {
    let menu = snap.layers.iter().flatten().find_map(|l| match &l.view {
        ScreenView::Menu(menu) => Some(menu),
        _ => None,
    });
    let corner = snap.layers.iter().flatten().find_map(|l| match &l.view {
        ScreenView::SongSelect(select) => Some(&select.logo),
        _ => None,
    });
    let Some(place) = snap.logo_flight else {
        return shown_logo(menu.expect("the menu is shown"), map);
    };
    let menu = menu.map(|m| &m.logo);
    let share = snap.logo_menu_share;
    let beat = slam_ui::menu::LogoSnapshot::between(
        corner.or(menu).unwrap(),
        menu.or(corner).unwrap(),
        share,
    );
    (
        flying_logo_centre(&place, share, map),
        place.size * beat.scale,
    )
}

#[test]
fn the_logo_leaves_the_menu_and_lands_there_without_a_jump() {
    let ms = 1_000_000;
    // The pointer in the middle, and in a corner, where the menu is moved the most.
    for pointer in [[0.0, 0.0], [1.0, -1.0]] {
        let map = crate::parallax::layer_map(pointer, [1280.0, 720.0], 0.01, 2.0, false);
        let near = |a: ([f32; 2], f32), b: ([f32; 2], f32), limit: f32| {
            let far = (a.0[0] - b.0[0])
                .abs()
                .max((a.0[1] - b.0[1]).abs())
                .max((a.1 - b.1).abs());
            assert!(
                far <= limit,
                "{a:?} to {b:?} with the pointer at {pointer:?}"
            );
        };
        let mut s = state();
        let mut snap = ShellSnapshot::default();
        s.tick(0, &[], &mut snap);
        s.tick(10, &[key(KEY_ENTER)], &mut snap);
        assert!(snap.logo_flight.is_some());
        // As the menu would draw it at that moment, giving under the press.
        let own = snap.layers.iter().flatten().find_map(|l| match &l.view {
            ScreenView::Menu(menu) => Some(shown_logo(menu, &map)),
            _ => None,
        });
        near(logo_on_screen(&snap, &map), own.unwrap(), 0.01);
        s.tick(10 + 650 * ms, &[], &mut snap);
        assert!(snap.logo_flight.is_none());

        let back = 10 + 700 * ms;
        s.tick(back, &[key(KEY_ESCAPE)], &mut snap);
        // The last of the flight and the menu's own logo after it, a millisecond at a time.
        let mut last = None;
        let mut landed = false;
        for at in 300..=420 {
            s.tick(back + at * ms, &[], &mut snap);
            let shown = logo_on_screen(&snap, &map);
            if let Some(last) = last {
                near(shown, last, 0.5);
            }
            last = Some(shown);
            landed |= snap.logo_flight.is_none();
        }
        assert!(landed, "the menu draws its logo again");
    }
}

#[test]
fn a_logo_turned_back_goes_on_from_where_it_is() {
    let ms = 1_000_000;
    let map = crate::parallax::layer_map([1.0, 1.0], [1280.0, 720.0], 0.01, 2.0, false);
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    s.tick(10, &[key(KEY_ENTER)], &mut snap);
    s.tick(10 + 200 * ms, &[], &mut snap);
    let before = logo_on_screen(&snap, &map);
    assert!(snap.logo_menu_share > 0.0 && snap.logo_menu_share < 1.0);
    s.tick(10 + 200 * ms, &[key(KEY_ESCAPE)], &mut snap);
    let after = logo_on_screen(&snap, &map);
    assert!(
        (before.0[0] - after.0[0]).abs() < 0.01,
        "{before:?} {after:?}"
    );
    assert!(
        (before.0[1] - after.0[1]).abs() < 0.01,
        "{before:?} {after:?}"
    );
    assert!((before.1 - after.1).abs() < 0.01, "{before:?} {after:?}");
}

#[test]
fn reduced_animations_keep_the_plain_fade_and_no_logo_flight() {
    let mut settings = crate::settings::Settings::default();
    settings.gameplay.player_loader = false;
    settings.general.animations = slam_ui::theme::Animations::Reduced;
    let theme = Theme::default().with_animations(slam_ui::theme::Animations::Reduced, 1.0);
    let mut s = ShellState::new(theme, 1280.0, 720.0, 1.0).with_settings(settings);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    s.tick(10, &[key(KEY_ENTER)], &mut snap);
    s.tick(10 + TRANSITION_NS / 2, &[], &mut snap);
    assert!(snap.logo_flight.is_none());
    assert!(
        snap.layers
            .iter()
            .flatten()
            .all(|l| l.pose.stage == Stage::Rest)
    );
}

#[test]
fn screens_without_a_storyboard_part_fade_at_its_ends() {
    let board = 1000.0;
    let leave = |ms: f32| Stage::Leave {
        t: ms / board,
        back: false,
    };
    let enter = |ms: f32| Stage::Enter {
        t: ms / board,
        back: false,
    };
    assert_eq!(unchoreographed_fade(Stage::Rest, board), 1.0);
    assert_eq!(unchoreographed_fade(leave(0.0), board), 1.0);
    assert_eq!(unchoreographed_fade(leave(300.0), board), 0.0);
    assert_eq!(unchoreographed_fade(enter(600.0), board), 0.0);
    assert!((unchoreographed_fade(enter(850.0), board) - 0.5).abs() < 1e-4);
    assert_eq!(unchoreographed_fade(enter(1000.0), board), 1.0);
    assert_eq!(
        storyboard(ScreenKind::Menu, ScreenKind::SongSelect),
        Some(slam_ui::choreography::MENU_TO_SONG_SELECT_MS)
    );
    assert_eq!(storyboard(ScreenKind::Menu, ScreenKind::Other), None);
}

#[test]
fn the_filter_row_saves_its_choices_and_starts_from_the_settings() {
    use slam_ui::song_select::{CollectionSet, Menu, SortMode};
    let (mut s, mut snap, mut producer) = in_song_select();
    let sets = songs(&[("a", &["Easy", "Hard"]), ("b", &["Insane"])]);
    let mut published = crate::songs::publish(&sets, SongSelectStatus::Ready, Arc::from(""));
    published.collections = Arc::from(vec![CollectionSet {
        name: "Mine".into(),
        keys: vec![],
    }]);
    producer.push(published).unwrap();
    s.tick(at(1), &[], &mut snap);
    assert_eq!(song_view(&snap).filters.collections.len(), 1);
    // The sets are counted beside the search line.
    assert_eq!(song_view(&snap).filters.count, 2);
    // Open the sort list and pick the title.
    let fl = s.song_layout.filters;
    let centre = |r: slam_ui::menu::Rect| (r.x + r.width / 2.0, r.y + r.height / 2.0);
    let click = |s: &mut ShellState, snap: &mut ShellSnapshot, n: u64, (x, y): (f32, f32)| {
        s.tick(
            at(n),
            &[
                mouse(InputKind::MouseMove { x, y }),
                button_press(MouseButton::Left, true),
                button_press(MouseButton::Left, false),
            ],
            snap,
        );
    };
    click(&mut s, &mut snap, 2, centre(fl.sort));
    assert!(s.take_save_request().is_none());
    let list = fl.dropdown(Menu::Sort, SortMode::ALL.len(), 0);
    click(&mut s, &mut snap, 3, centre(list.option(1)));
    let saved = s.take_save_request().expect("saved on a choice");
    assert_eq!(saved.song_select.sort, SortMode::Title);
    assert_eq!(s.settings.song_select.sort, SortMode::Title);
    // A shell started with these settings shows them.
    let mut again = state();
    again = again.with_settings(*saved);
    assert_eq!(again.song_select().filter_choice().sort, SortMode::Title);
}

#[test]
fn the_menu_and_the_song_select_share_one_background_in_their_storyboard() {
    let enter = Stage::Enter {
        t: 0.25,
        back: false,
    };
    let leave_menu = Stage::Leave {
        t: 0.25,
        back: false,
    };
    assert_eq!(
        menu_song_progress([(true, false, leave_menu), (false, true, enter)].into_iter()),
        Some(0.25)
    );
    // Back to the menu: from the song select's side.
    let closing = Stage::Leave {
        t: 0.25,
        back: true,
    };
    let back = Stage::Enter {
        t: 0.25,
        back: true,
    };
    assert_eq!(
        menu_song_progress([(true, false, back), (false, true, closing)].into_iter()),
        Some(0.75)
    );
    // Without the menu, or at rest, there is nothing to share.
    assert_eq!(menu_song_progress([(false, true, enter)].into_iter()), None);
    assert_eq!(
        menu_song_progress([(true, false, Stage::Rest), (false, true, Stage::Rest)].into_iter()),
        None
    );
}

#[test]
fn a_new_play_stays_unseen_until_loaded_then_rises_with_its_hud_after() {
    let mut reveal = SceneReveal::arrived(1_000);
    assert_eq!(reveal.alphas(1_000), None);
    reveal.settle(false, 1_000 + SCENE_MAX_WAIT_NS / 2);
    assert_eq!(reveal.alphas(1_000 + SCENE_MAX_WAIT_NS / 2), None);
    let shown = 2_000_000;
    reveal.settle(true, shown);
    assert_eq!(reveal.alphas(shown), Some((0.0, 0.0)));
    let (scene, hud) = reveal.alphas(shown + SCENE_REVEAL_NS).unwrap();
    assert_eq!(scene, 1.0);
    assert!(hud > 0.0 && hud < 1.0);
    assert_eq!(reveal.alphas(shown + HUD_REVEAL_NS), Some((1.0, 1.0)));
    // Once shown, it stays shown.
    reveal.settle(false, shown + HUD_REVEAL_NS);
    assert_eq!(reveal.alphas(shown + HUD_REVEAL_NS), Some((1.0, 1.0)));
}

#[test]
fn a_new_play_that_loads_slowly_shows_after_the_longest_wait() {
    let mut reveal = SceneReveal::arrived(0);
    reveal.settle(false, SCENE_MAX_WAIT_NS - 1);
    assert_eq!(reveal.alphas(SCENE_MAX_WAIT_NS - 1), None);
    reveal.settle(false, SCENE_MAX_WAIT_NS);
    assert_eq!(reveal.alphas(SCENE_MAX_WAIT_NS), Some((0.0, 0.0)));
}

#[test]
fn the_left_button_coming_up_ends_a_drag_on_the_results() {
    assert_eq!(
        results_input(ScreenInput::Release),
        Some(ResultsInput::PointerRelease)
    );
}

#[test]
fn a_scores_mods_are_taken_with_the_speed_it_was_played_at() {
    use slam_ui::song_select::ScoreMods;
    let (mut s, mut snap, _producer) = in_song_select();
    s.use_score_mods(ScoreMods::from_acronyms(["HD", "DT"]), Some(1.25));
    s.tick(at(1), &[], &mut snap);
    let mods = s.selected_mods.to_api();
    let acronyms: Vec<_> = mods.iter().map(|m| m.acronym.as_str()).collect();
    assert_eq!(acronyms, ["HD", "DT"]);
    assert_eq!(
        mods.iter()
            .find(|m| m.acronym == "DT")
            .map(|m| m.settings.len()),
        Some(1)
    );
    // A score without mods clears the selection.
    s.use_score_mods(ScoreMods::default(), Some(1.0));
    assert!(s.selected_mods.to_api().is_empty());
}

#[test]
fn the_practice_key_and_setting_reach_the_running_play() {
    let mut fixture = host("practice", true);
    let (mut s, mut snap) = listing(&fixture);
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    let now = advance_until(&mut fixture, &mut s, SETTLE_NS + 1, |_, s| s.playing());
    let practising =
        |fixture: &HostFixture| fixture.host.game.as_ref().unwrap().session.is_practising();
    let at = |scancode, down, ms: u64| InputEvent {
        time_ns: now + ms * 1_000_000,
        kind: InputKind::Key { scancode, down },
    };
    let held = |s: &mut ShellState, events: &[InputEvent]| {
        for event in events {
            s.follow_pointer(std::slice::from_ref(event));
            s.watch_hotkeys(std::slice::from_ref(event), now);
        }
        s.practice_held()
    };

    // Held from the moment Shift goes down, the right one too, until it goes up.
    for shift in [KEY_LEFT_SHIFT, KEY_RIGHT_SHIFT] {
        assert!(held(&mut s, &[at(shift, true, 0)]));
        assert!(held(&mut s, &[at(29, true, 20), at(29, false, 90)]));
        assert!(!held(&mut s, &[at(shift, false, 900)]));
    }
    // The right one hits: it is no hotkey, the left one still is.
    let bindings = s.settings.input.bindings;
    let mut hits = bindings.as_slice().to_vec();
    hits[0].input = Input::Key(KEY_RIGHT_SHIFT);
    s.settings.input.bindings = slam_play::Bindings::new(&hits);
    let (ctrl, shift) = (KEY_LEFT_CTRL, KEY_LEFT_SHIFT);
    assert!(!held(&mut s, &[at(KEY_RIGHT_SHIFT, true, 0)]));
    assert!(!held(&mut s, &[at(KEY_RIGHT_SHIFT, false, 5)]));
    assert!(held(&mut s, &[at(shift, true, 0)]));
    assert!(!held(&mut s, &[at(shift, false, 5)]));
    s.settings.input.bindings = bindings;
    // Not in a combination.
    assert!(!held(&mut s, &[at(ctrl, true, 0), at(shift, true, 10)]));
    assert!(!held(&mut s, &[at(shift, false, 50), at(ctrl, false, 60)]));

    // The bar alone is no practice; going somewhere with it is.
    let seek = |fixture: &mut HostFixture| {
        let session = &mut fixture.host.game.as_mut().unwrap().session;
        session.seek_practice(0.0);
    };
    let mut settings = Settings::default();
    settings.gameplay.practice = false;
    fixture.host.apply_settings(&settings, false, 1.0);
    fixture.host.hold_practice(true, now);
    seek(&mut fixture);
    assert!(!practising(&fixture), "switched off in the settings");
    settings.gameplay.practice = true;
    fixture.host.apply_settings(&settings, false, 1.0);
    fixture.host.hold_practice(true, now);
    assert!(!practising(&fixture));
    seek(&mut fixture);
    assert!(practising(&fixture));
}

/// The play's last picture fills every slot while it leaves, also once the screen it uncovers
/// is on top and the play no longer ticks: an older slot would flash its earlier frame.
#[test]
fn the_last_play_fills_the_snapshot_until_it_is_gone() {
    let mut fixture = host("last-play", false);
    let mut last = PlaySnapshot {
        state: PlayState::Exited,
        ..PlaySnapshot::default()
    };
    last.menu.practising = true;
    *fixture.host.last_play = last;
    fixture.host.last_until_ns = 1_000;
    let mut slot = PlaySnapshot::default();
    fixture.host.keep_last_play(999, &mut slot);
    assert_eq!(slot.state, PlayState::Exited);
    assert!(slot.menu.practising);
    // Gone: the slot is left as it is.
    let mut slot = PlaySnapshot::default();
    fixture.host.keep_last_play(1_000, &mut slot);
    assert_ne!(slot.state, PlayState::Exited);
}

#[test]
fn flashlight_and_accuracy_challenge_settings_show_as_lazer_shows_them() {
    use slam_ui::song_select::SettingRowKind;
    let mods = ModSet::new(vec![Mod::from_acronym("FL"), Mod::from_acronym("AC")]).unwrap();
    let mut rows = super::mod_settings::SettingRows::default();
    rows.build(&mods, None, &slam_osu::mods::SliderBounds::default(), None);
    let row = |label: &str| {
        *rows
            .rows()
            .iter()
            .find(|r| r.label == label)
            .unwrap_or_else(|| panic!("no row {label}"))
    };
    // The follow delay steps by its precision, 120 ms.
    let delay = row("song-select-mods-setting-follow-delay");
    assert_eq!(
        delay.kind,
        SettingRowKind::Number {
            value: 120.0,
            min: 120.0,
            max: 1200.0,
            step: 120.0,
            decimals: 0,
            unset: false,
        }
    );
    // The minimum accuracy is a percentage, as lazer's slider shows it.
    let accuracy = row("song-select-mods-setting-minimum-accuracy");
    assert_eq!(accuracy.suffix, "%");
    let SettingRowKind::Number {
        value,
        min,
        max,
        decimals,
        ..
    } = accuracy.kind
    else {
        panic!("a number");
    };
    assert!((value - 90.0).abs() < 1e-9 && (min - 60.0).abs() < 1e-9);
    assert!((max - 99.9).abs() < 1e-9);
    assert_eq!(decimals, 1);
    assert!(matches!(
        row("song-select-mods-setting-accuracy-judge-mode").kind,
        SettingRowKind::Choice {
            index: Some(0),
            count: 2,
            ..
        }
    ));
}

#[test]
fn the_old_skin_style_settles_on_what_the_first_loaded_skin_showed() {
    use crate::ranking_skin::RankingSkin;
    use slam_ui::results::choice::ResultsChoice;
    for (present, settled) in [(true, ResultsChoice::Stable), (false, ResultsChoice::Slam)] {
        let (mut s, _snap, _producer, _now) = in_results();
        let _ = s.take_save_request();
        s.settings.results.layout = ResultsChoice::FromStyle.id().into();
        // Not loaded yet: nothing is decided.
        s.settle_results_choice(&RankingSkin::default());
        assert_eq!(s.settings.results.choice(), ResultsChoice::FromStyle);
        assert!(s.take_save_request().is_none());
        let loaded = RankingSkin {
            loaded: true,
            present,
            ..RankingSkin::default()
        };
        s.settle_results_choice(&loaded);
        assert_eq!(s.settings.results.choice(), settled);
        let saved = s.take_save_request().expect("saved once settled");
        assert_eq!(saved.results.choice(), settled);
        // Settled, it stays.
        s.settle_results_choice(&loaded);
        assert!(s.take_save_request().is_none());
    }
}

/// The song select's keys follow their bindings: Mods on F6 opens the panel there and F1
/// no longer does; the footer's chip shows F6.
#[test]
fn the_song_selects_keys_follow_their_bindings() {
    const KEY_F6: u16 = 63;
    let (mut s, mut snap, _producer) = in_song_select();
    assert!(
        s.settings
            .bind_key(KeySlot::ToggleMods, Combo::plain(Input::Key(KEY_F6)))
    );
    s.tick(at(1), &[key(KEY_F1)], &mut snap);
    assert!(!s.song_select.mods().is_open(), "F1 is free now");
    s.tick(at(2), &[key(KEY_F6)], &mut snap);
    assert!(s.song_select.mods().is_open());
    let localizer = slam_ui::i18n::Localizer::builtin().unwrap();
    let labels = super::language::song_select_labels(&localizer, &s.settings);
    assert_eq!(labels.key_hints, ["F6", "F2", "F3"]);
    // An unbound key shows no chip.
    s.settings.clear_key(KeySlot::RandomBeatmap);
    let labels = super::language::song_select_labels(&localizer, &s.settings);
    assert_eq!(labels.key_hints[1], "");
}

/// Shift+Tab over the play hides its interface, fading, and brings it back; Shift held for
/// it puts the practice bar away.
#[test]
fn shift_tab_fades_the_plays_interface_out_and_back() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    let shift_tab = [key(KEY_LEFT_SHIFT), key(KEY_TAB)];
    s.follow_pointer(&shift_tab[..1]);
    s.watch_hotkeys(&shift_tab[..1], MS);
    assert!(s.practice_held(), "Shift alone is the practice bar's key");
    s.follow_pointer(&shift_tab[1..]);
    s.watch_hotkeys(&shift_tab[1..], 2 * MS);
    assert!(!s.practice_held(), "the chord puts the bar away");
    s.tick(2 * MS + 50 * MS, &[], &mut snap);
    let midway = snap.hud_hidden;
    assert!(midway > 0.0 && midway < 1.0, "{midway}");
    s.tick(2 * MS + 400 * MS, &[], &mut snap);
    assert_eq!(snap.hud_hidden, 1.0);
    s.watch_hotkeys(&shift_tab[1..], 500 * MS);
    s.tick(500 * MS + 400 * MS, &[], &mut snap);
    assert_eq!(snap.hud_hidden, 0.0);
}

/// A press on the notice of an imported set opens the song select on it from the menu; a
/// set the list does not have yet is selected once a list brings it.
#[test]
fn a_press_on_an_imported_sets_notice_leads_to_the_set() {
    let (mut producer, link) = crate::songs::link();
    let mut s = state().with_songs(link);
    let mut snap = ShellSnapshot::default();
    let published = crate::songs::publish(
        &songs(&[("Songs/a", &["Easy"]), ("Songs/b", &["Hard"])]),
        SongSelectStatus::Ready,
        Arc::from(""),
    );
    producer.push(published).unwrap();
    s.tick(MS, &[], &mut snap);
    assert!(matches!(s.stack().top(), AppScreen::Menu(_)));
    let selected_title = |s: &ShellState| {
        let (set, _) = s.song_select.selected().unwrap();
        s.song_select.list().sets[set].title.clone()
    };
    // The notice of the set imported into `Songs/b`.
    let press = |s: &mut ShellState, dir: &str, now: u64| {
        s.show_notice(1, now);
        let id = s.notifications.toast_id;
        s.notifications.note_imported_map(id, PathBuf::from(dir));
        s.answer_notice(id, true, now);
    };
    press(&mut s, "Songs/b", 2 * MS);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    assert_eq!(selected_title(&s), "Songs/b");
    // A set still being read: selected when the next list has it.
    press(&mut s, "Songs/c", 3 * MS);
    assert_eq!(selected_title(&s), "Songs/b");
    let published = crate::songs::publish(
        &songs(&[
            ("Songs/a", &["Easy"]),
            ("Songs/b", &["Hard"]),
            ("Songs/c", &["Insane"]),
        ]),
        SongSelectStatus::Ready,
        Arc::from(""),
    );
    producer.push(published).unwrap();
    s.tick(4 * MS, &[], &mut snap);
    assert_eq!(selected_title(&s), "Songs/c");
    assert_eq!(s.notifications.wanted_set, None);
    // Another notice leads nowhere new.
    let other = s.notifications.toast_id;
    s.show_notice(3, 5 * MS);
    assert_ne!(s.notifications.toast_id, other);
    s.answer_notice(s.notifications.toast_id, true, 5 * MS);
    assert_eq!(selected_title(&s), "Songs/c");
}
