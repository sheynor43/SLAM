use slam_osu::replay::Actions;
use slam_ui::welcome::Hit;

use super::*;

const MS: u64 = 1_000_000;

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

fn state(language: &str) -> ShellState {
    let localizer = Localizer::builtin().unwrap();
    localizer.set_language(language).unwrap();
    let mut state = ShellState::new(Theme::default(), 1920.0, 1080.0, 1.0)
        .with_settings(Settings::default())
        .with_fonts(Arc::new(FontRegistry::with_builtin()));
    state.greet_once();
    state.set_localizer(Arc::new(localizer));
    state
}

/// The window open at `step`, with what is found of the other games set by the test.
fn at_step(step: usize) -> ShellState {
    let mut s = state("en");
    run(&mut s, 100, &[]);
    assert!(s.welcome_open());
    s.welcome.looking = None;
    s.welcome.games = Some(Games::default());
    s.turn_welcome(step);
    run(&mut s, 1000, &[]);
    s
}

fn run(s: &mut ShellState, ms: u64, kinds: &[InputKind]) -> ShellSnapshot {
    let events: Vec<InputEvent> = kinds
        .iter()
        .map(|kind| InputEvent {
            time_ns: ms * MS,
            kind: *kind,
        })
        .collect();
    let mut snapshot = ShellSnapshot::default();
    s.tick(ms * MS, &events, &mut snapshot);
    snapshot
}

fn key(scancode: u16) -> InputKind {
    InputKind::Key {
        scancode,
        down: true,
    }
}

fn click(s: &mut ShellState, ms: u64, hit: Hit) {
    let [x, y] = s
        .welcome
        .window
        .content()
        .unwrap()
        .place_of(hit)
        .unwrap_or_else(|| panic!("{hit:?} is not there"));
    let button = |down| InputKind::MouseButton {
        button: MouseButton::Left,
        down,
    };
    run(
        s,
        ms,
        &[InputKind::MouseMove { x, y }, button(true), button(false)],
    );
}

#[test]
fn it_opens_by_itself_once() {
    on_big_stack(|| {
        let mut s = state("en");
        assert!(run(&mut s, 100, &[]).welcome.is_some());
        run(&mut s, 1000, &[key(KEY_ESCAPE)]);
        assert!(!s.welcome_open());
        let saved = s.take_save_request().expect("the choice is saved");
        assert!(saved.general.welcome_seen);
        assert!(run(&mut s, 3000, &[]).welcome.is_none(), "it is gone");

        let started = |settings: &Settings| {
            let mut again = ShellState::new(Theme::default(), 1920.0, 1080.0, 1.0)
                .with_settings(settings.clone());
            again.greet_once();
            run(&mut again, 100, &[]);
            again.welcome_open().then_some(again.welcome.step)
        };
        // Seen, but the documents are not accepted: they are what it opens on.
        assert_eq!(started(&saved), Some(DOCUMENTS_STEP));
        let mut accepted = *saved;
        accepted.general.legal_accepted = legal::VERSION;
        assert_eq!(started(&accepted), None);
    });
}

#[test]
fn the_settings_button_opens_it_again() {
    on_big_stack(|| {
        let mut s = state("en");
        s.settings.general.welcome_seen = true;
        s.greet_once();
        run(&mut s, 100, &[]);
        s.open_settings(200 * MS);
        s.settings_action(
            Some(SettingsAction::Pressed {
                row: Row::QuickSetup as usize,
            }),
            300 * MS,
        );
        run(&mut s, 400, &[]);
        assert!(s.welcome_open() && !s.settings_open());
        assert_eq!(s.welcome.step, 0);
    });
}

#[test]
fn nothing_under_it_takes_the_input() {
    on_big_stack(|| {
        let mut s = at_step(0);
        run(&mut s, 1100, &[key(KEY_RETURN)]);
        assert_eq!(s.welcome.step, 1);
        run(&mut s, 1200, &[key(KEY_LEFT)]);
        assert_eq!(s.welcome.step, 0);
        assert!(matches!(s.stack.top(), AppScreen::Menu(menu) if !menu.is_open()));
    });
}

#[test]
fn the_language_changes_at_once_and_is_saved() {
    on_big_stack(|| {
        let mut s = at_step(0);
        click(&mut s, 1100, Hit::Control(pages::LANGUAGE + 1));
        assert_eq!(s.settings.general.language.as_deref(), Some("ru"));
        assert!(s.take_save_request().is_some());
        assert!(s.welcome_open(), "it stays");
    });
}

#[test]
fn a_slider_is_in_force_while_held_and_saved_let_go() {
    on_big_stack(|| {
        let mut s = at_step(pages::OWN_STEP);
        s.take_save_request();
        let slide = |s: &mut ShellState, to, done| s.slide_welcome(12, to, done);
        slide(&mut s, 0.3, false);
        assert!((s.live_settings().audio.music_volume - 0.3).abs() < 1e-9);
        assert!(s.take_save_request().is_none());
        slide(&mut s, 0.4, true);
        assert!((s.settings.audio.music_volume - 0.4).abs() < 1e-9);
        assert!(s.take_save_request().is_some());
        assert!(s.editing.is_none());
    });
}

#[test]
fn settings_come_over_only_by_the_button_and_once() {
    on_big_stack(|| {
        let mut s = at_step(pages::IMPORT_STEP);
        s.welcome.games = Some(Games {
            found: import::Found {
                stable: Some("/games/osu!".into()),
                lazer: None,
            },
            stable: Some(Import {
                music_volume: Some(0.25),
                skin: Some(Some("not among SLAM's".into())),
                ..Import::default()
            }),
            lazer: None,
        });
        s.welcome.dirty = true;
        run(&mut s, 1100, &[]);
        let before = s.settings.clone();
        // Nothing is chosen in settings the player has changed; an arrow brings nothing over.
        click(&mut s, 1200, Hit::Control(pages::STABLE));
        run(&mut s, 1300, &[key(KEY_RIGHT)]);
        assert_eq!(s.settings, before);
        run(&mut s, 1400, &[key(KEY_LEFT)]);
        run(&mut s, 1450, &[]);
        click(&mut s, 1460, Hit::Step(pages::SCREEN_STEP as u8));
        assert_eq!(
            (&s.settings, s.welcome.step),
            (&before, pages::SCREEN_STEP),
            "nor a step"
        );
        s.turn_welcome(pages::IMPORT_STEP);
        run(&mut s, 1500, &[]);
        click(&mut s, 1600, Hit::Next);
        assert_eq!(
            (s.welcome.step, s.settings.audio.music_volume),
            (pages::SCREEN_STEP, 0.25)
        );
        assert_eq!(s.settings.skin.name, before.skin.name, "an unknown skin");
        assert_eq!(s.welcome.imported, Some(Source::Stable));
        // Changed since: going through the step again does not undo it.
        s.settings.audio.music_volume = 0.7;
        s.turn_welcome(pages::IMPORT_STEP);
        s.welcome_event(WelcomeEvent::Next, 1700 * MS);
        assert_eq!(s.settings.audio.music_volume, 0.7);
    });
}

#[test]
fn a_found_game_is_offered_only_to_untouched_settings() {
    on_big_stack(|| {
        for (touched, offered) in [(false, Some(Source::Stable)), (true, None)] {
            let mut s = state("en");
            if touched {
                s.settings.audio.music_volume = 0.123;
            }
            run(&mut s, 100, &[]);
            let (tell, hear) = mpsc::channel();
            tell.send(Games {
                stable: Some(Import::default()),
                ..Games::default()
            })
            .unwrap();
            s.welcome.looking = Some(hear);
            run(&mut s, 200, &[]);
            assert_eq!(s.welcome.source, offered);
        }
    });
}

#[test]
fn a_hit_key_is_exchanged_and_a_hotkeys_refused() {
    on_big_stack(|| {
        let left = KeySlot::Play(Actions::LEFT, 0);
        let right = KeySlot::Play(Actions::RIGHT, 0);
        let mut s = at_step(pages::OWN_STEP);
        let (l, r) = (s.settings.key(left), s.settings.key(right));
        let Some(Combo {
            input: Input::Key(code),
            ..
        }) = r
        else {
            panic!("{r:?}");
        };
        click(&mut s, 1100, Hit::Control(pages::LEFT_KEY));
        assert_eq!(s.welcome.waiting, Some(left));
        run(&mut s, 1200, &[key(code)]);
        assert_eq!((s.settings.key(left), s.settings.key(right)), (r, l));
        assert_eq!(s.welcome.waiting, None);

        // Escape only stops the wait.
        click(&mut s, 1300, Hit::Control(pages::LEFT_KEY));
        run(&mut s, 1400, &[key(KEY_ESCAPE)]);
        assert!(s.welcome_open() && s.welcome.waiting.is_none());

        let taken = Combo::plain(Input::Key(63));
        s.settings.hotkeys.toggle_fps = Some(taken);
        click(&mut s, 1500, Hit::Control(pages::LEFT_KEY));
        run(&mut s, 1600, &[key(63)]);
        assert_eq!(s.settings.key(left), r);
        assert_eq!(s.welcome.refused, Some(KeySlot::ToggleFps));
    });
}

#[test]
fn the_guides_key_is_tried_without_doing_its_work() {
    on_big_stack(|| {
        let mut s = at_step(pages::GUIDE_STEP);
        click(&mut s, 1100, Hit::Tab(1));
        run(&mut s, 1200, &[]);
        click(&mut s, 1300, Hit::Place(3));
        run(&mut s, 1400, &[key(58)]);
        assert!(s.welcome.tried);
        assert!(!s.song_select.mods().is_open());
        // Another place waits for its own key.
        run(&mut s, 1500, &[]);
        click(&mut s, 1600, Hit::Place(0));
        assert!(!s.welcome.tried);
    });
}

#[test]
fn the_buttons_walk_the_guide_place_by_place() {
    on_big_stack(|| {
        let mut s = at_step(pages::GUIDE_STEP);
        let places: usize = GUIDE.iter().map(|tab| tab.places.len()).sum();
        for i in 1..places {
            s.welcome_event(WelcomeEvent::Next, (1100 + i as u64) * MS);
            assert_eq!(s.welcome.step, pages::GUIDE_STEP, "{i}");
        }
        let last = (GUIDE.len() - 1, GUIDE[GUIDE.len() - 1].places.len() - 1);
        assert_eq!((s.welcome.tab, s.welcome.place), last);
        s.welcome_event(WelcomeEvent::Next, 1200 * MS);
        assert_eq!(s.welcome.step, pages::GUIDE_STEP + 1);
        s.welcome_event(WelcomeEvent::Back, 1300 * MS);
        assert_eq!(
            (s.welcome.tab, s.welcome.place),
            last,
            "back where it was left"
        );
        for _ in 0..places {
            s.welcome_event(WelcomeEvent::Back, 1400 * MS);
        }
        assert_eq!(s.welcome.step, pages::GUIDE_STEP - 1);
    });
}

#[test]
fn every_page_has_its_texts_in_all_languages() {
    on_big_stack(|| {
        for source in slam_ui::i18n::BUILTIN_LANGUAGES {
            let language = source.langid;
            let mut s = state(language);
            run(&mut s, 100, &[]);
            let localizer = Arc::clone(s.localizer.as_ref().unwrap());
            let games = Games {
                found: import::Found {
                    stable: Some("/a".into()),
                    lazer: Some("/b".into()),
                },
                stable: Some(Import::default()),
                lazer: Some(Import::default()),
            };
            s.welcome.games = Some(games);
            let check = |s: &ShellState| {
                let page = format!("{:?}", s.welcome_page(&localizer));
                for bad in ["\"welcome-", "\"settings-"] {
                    assert!(!page.contains(bad), "{language}: {page}");
                }
            };
            for step in 0..STEPS {
                s.welcome.step = step;
                for source in [None, Some(Source::Stable), Some(Source::Lazer)] {
                    s.welcome.source = source;
                    check(&s);
                }
            }
            s.welcome.step = pages::GUIDE_STEP;
            for (tab, places) in GUIDE.iter().enumerate() {
                assert_eq!(places.places.len(), places.scene.places().len());
                for place in 0..places.places.len() {
                    (s.welcome.tab, s.welcome.place) = (tab, place);
                    check(&s);
                }
            }
        }
    });
}

#[test]
fn another_songs_folder_is_looked_beside_again() {
    on_big_stack(|| {
        let mut s = at_step(0);
        assert!(s.welcome.looking.is_none());
        s.settings.paths.songs = Some("/nowhere/osu!/Songs".into());
        s.welcome.games = None;
        run(&mut s, 1100, &[]);
        assert_eq!(s.welcome.looked_beside, s.settings.paths.songs);
        assert!(s.welcome.looking.is_some() || s.welcome.games.is_some());
    });
}

#[test]
fn a_volume_key_is_heard_as_a_key_while_one_is_awaited() {
    on_big_stack(|| {
        let mut s = at_step(pages::OWN_STEP);
        s.settings.hotkeys.volume_up = Some(Combo::plain(Input::Key(63)));
        let before = s.settings.audio.master_volume;
        click(&mut s, 1100, Hit::Control(pages::LEFT_KEY));
        run(&mut s, 1200, &[key(63)]);
        assert_eq!(s.welcome.refused, Some(KeySlot::VolumeUp));
        assert_eq!(s.settings.audio.master_volume, before);
    });
}

#[test]
fn the_same_skin_coming_over_keeps_its_profile() {
    on_big_stack(|| {
        let mut s = at_step(pages::IMPORT_STEP);
        s.settings.skin.profile = Some("mine".into());
        s.welcome.source = Some(Source::Stable);
        s.welcome.games = Some(Games {
            stable: Some(Import {
                skin: Some(None),
                ..Import::default()
            }),
            ..Games::default()
        });
        s.welcome_event(WelcomeEvent::Next, 1100 * MS);
        assert_eq!(s.welcome.imported, Some(Source::Stable));
        assert_eq!(s.settings.skin.profile.as_deref(), Some("mine"));
    });
}

#[test]
fn the_performance_mode_turns_the_motion_off_and_the_standard_one_back_on() {
    on_big_stack(|| {
        let mut s = at_step(pages::LOOK_STEP);
        s.settings.gameplay.dim = 0.31;
        let before = s.settings.clone();
        click(&mut s, 1100, Hit::Control(pages::PERFORMANCE));
        let general = &s.settings.general;
        assert_eq!(general.animations, slam_ui::theme::Animations::Off);
        assert!(!general.effects && !general.blur && !general.shadows && !general.parallax_enabled);
        assert!(!s.settings.gameplay.hud_animations);
        run(&mut s, 1200, &[]);
        click(&mut s, 1300, Hit::Control(pages::STANDARD));
        assert_eq!(s.settings, before, "nothing else is touched");
    });
}

#[test]
fn a_colour_scheme_is_in_force_at_once() {
    on_big_stack(|| {
        let mut s = at_step(pages::LOOK_STEP);
        let all = slam_ui::theme::ColourScheme::ALL;
        for (i, scheme) in all.into_iter().enumerate() {
            s.press_welcome(pages::SCHEME + i as Id);
            assert_eq!(s.settings.general.colour_scheme, scheme);
        }
    });
}

#[test]
fn the_frame_limits_go_by_their_stops_to_no_limit() {
    on_big_stack(|| {
        use crate::settings::DrawRate;
        let mut s = at_step(pages::LOOK_STEP);
        s.slide_welcome(14, 0.0, true);
        assert_eq!(s.settings.frame.draw, DrawRate::Hz(60.0));
        s.slide_welcome(14, 4.0 / 11.0, true);
        assert_eq!(s.settings.frame.draw, DrawRate::Hz(240.0));
        s.slide_welcome(15, 1.0, true);
        assert_eq!(s.settings.frame.menu_draw, DrawRate::Unlimited);
        assert_eq!(s.settings.frame.draw, DrawRate::Hz(240.0));
    });
}

#[test]
fn the_two_profiles_of_the_play_set_what_players_usually_turn() {
    on_big_stack(|| {
        let mut s = at_step(pages::GAME_STEP);
        s.settings.gameplay.cursor_size = 0.7;
        let before = s.settings.clone();
        click(&mut s, 1100, Hit::Control(pages::SPORT));
        let play = &s.settings.gameplay;
        assert_eq!((play.dim, play.cursor_size), (1.0, 0.7));
        for on in [
            play.mouse_buttons,
            play.beatmap_skins,
            play.beatmap_colours,
            play.beatmap_hitsounds,
            play.hit_lighting,
            play.hit_animations,
            play.cursor_trail,
            play.countdown,
            play.combo_bursts,
        ] {
            assert!(!on);
        }
        run(&mut s, 1200, &[]);
        click(&mut s, 1300, Hit::Control(pages::USUAL));
        assert_eq!(s.settings, before, "nothing else is touched");
    });
}

#[test]
fn the_sensitivity_is_offered_with_the_precise_mouse_only() {
    on_big_stack(|| {
        let mut s = at_step(pages::GAME_STEP);
        s.settings.input.high_precision_mouse = false;
        let places = |s: &mut ShellState, at: u64| {
            s.welcome.dirty = true;
            run(s, at, &[]);
            let content = Arc::clone(s.welcome.window.content().unwrap());
            content.place_of(Hit::Slider(19)).is_some()
        };
        assert!(!places(&mut s, 1100));
        s.settings.input.high_precision_mouse = true;
        assert!(places(&mut s, 1200));
    });
}

#[test]
fn a_list_stepped_through_takes_effect_once_at_the_end() {
    on_big_stack(|| {
        use slam_input::WindowMode;
        let mut s = at_step(pages::SCREEN_STEP);
        let mode = |s: &ShellState| {
            let mode = s.live_settings().window.mode;
            WindowMode::ALL.iter().position(|m| *m == mode).unwrap()
        };
        let (before, count) = (mode(&s), WindowMode::ALL.len());
        for i in 0..2 {
            s.welcome_event(WelcomeEvent::Arrow(60, 1), (1100 + i * 100) * MS);
            run(&mut s, 1150 + i * 100, &[]);
            assert_eq!(mode(&s), before, "not on the way");
            // The resolution beside it is the picked mode's already.
            let picked = WindowMode::ALL[(before + 1 + i as usize) % count];
            assert_eq!(s.picked_mode(), picked);
        }
        run(&mut s, 2100, &[]);
        assert_eq!(mode(&s), (before + 2) % count);
        assert_eq!(s.welcome.pick, None);
        // Leaving the step does not lose the choice.
        s.welcome_event(WelcomeEvent::Arrow(60, -1), 2200 * MS);
        s.welcome_event(WelcomeEvent::Next, 2250 * MS);
        assert_eq!(mode(&s), (before + 1) % count);
    });
}

#[test]
fn the_documents_are_accepted_by_the_button_alone_and_asked_for_until_then() {
    on_big_stack(|| {
        let mut s = at_step(DOCUMENTS_STEP);
        // Reading them and going on with an arrow accepts nothing.
        click(&mut s, 1100, Hit::Tab(1));
        run(&mut s, 1150, &[]);
        click(&mut s, 1200, Hit::Place(2));
        assert_eq!((s.welcome.document, s.welcome.section), (1, 2));
        run(&mut s, 1250, &[key(KEY_RIGHT)]);
        assert_eq!(s.welcome.step, pages::IMPORT_STEP);
        assert_eq!(s.settings.general.legal_accepted, 0);
        s.close_welcome(1300 * MS);
        s.greet_once();
        assert!(s.welcome.due, "seen, and still to be accepted");
        s.open_welcome(0, 1350 * MS);
        run(&mut s, 1400, &[]);
        // Turned to and pressed at once: nobody saw the page.
        run(&mut s, 1500, &[key(KEY_RIGHT), key(KEY_RETURN)]);
        assert_eq!(s.welcome.step, DOCUMENTS_STEP);
        assert_eq!(s.settings.general.legal_accepted, 0);
        run(&mut s, 1600, &[key(KEY_RETURN)]);
        assert_eq!(s.settings.general.legal_accepted, legal::VERSION);
        s.greet_once();
        assert!(!s.welcome.due);
    });
}

#[test]
fn the_chinese_documents_show_the_translation_and_offer_the_english_original() {
    on_big_stack(|| {
        let mut s = state("zh-CN");
        s.welcome.step = DOCUMENTS_STEP;
        for (tab, heading) in ["概要", "关于本协议"].into_iter().enumerate() {
            s.show_section(tab, 0);
            let page = s.welcome_page(s.localizer.as_deref().unwrap());
            let slam_ui::welcome::Block::Document {
                sections,
                open,
                text,
                ..
            } = &page.blocks[0]
            else {
                panic!("document")
            };
            assert_eq!(sections[0], heading);
            assert!(text[0].1.contains("SLAM"));
            assert!(open.1.contains("英文原文"));
            s.press_welcome(open.0);
            assert_eq!(
                s.feedback_request.take(),
                Some(crate::feedback::Kind::Document(
                    Document::ALL[tab],
                    legal::Language::SimplifiedChinese
                ))
            );
            assert_eq!(s.settings.general.legal_accepted, 0);
        }
    });
}

/// Every section is read whole: there is no scrolling.
#[test]
fn every_section_of_the_documents_fits_the_window() {
    on_big_stack(|| {
        for source in slam_ui::i18n::BUILTIN_LANGUAGES {
            let language = source.langid;
            let mut s = state(language);
            run(&mut s, 100, &[]);
            s.settings.general.language = Some(language.into());
            s.welcome.step = DOCUMENTS_STEP;
            for (i, document) in Document::ALL.into_iter().enumerate() {
                for section in 0..legal::sections(document.text(language)).len() {
                    (s.welcome.document, s.welcome.section) = (i, section);
                    for size in [[1920.0, 1080.0], [640.0, 480.0]] {
                        s.size = size;
                        let content = s.lay_out_welcome().unwrap();
                        let end = content.place_of(Hit::Next).unwrap()[1];
                        let room = end - content.text_bottom();
                        assert!(
                            room > 20.0 * size[1] / 1080.0,
                            "{language} {document:?} {section} {size:?}: {room}"
                        );
                    }
                }
            }
        }
    });
}
