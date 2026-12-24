//! A shell tick without navigation does not allocate, through a transition and at rest.

use slam_app::shell::{ShellSnapshot, ShellState};
use slam_input::{InputEvent, InputKind};
use slam_testkit::assert_no_alloc;
use slam_ui::screen::TRANSITION_NS;
use slam_ui::theme::Theme;

slam_testkit::install_counting_allocator!();

/// Opening the settings asks the tablet daemon on a worker thread, and its answer is taken
/// on the update thread with a few allocations (the names, the summary, the rows), like a
/// navigation. This ticks, outside any measuring, until that answer has been taken (or the
/// worker has failed), so what follows is the steady state.
fn wait_for_the_tablet_answer(state: &mut ShellState, snapshot: &mut ShellSnapshot, now: u64) {
    if !state.settings_open() {
        return;
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !state.tablet_daemon_answered() {
        assert!(
            std::time::Instant::now() < deadline,
            "the tablet daemon never answered"
        );
        state.tick(now, &[], snapshot);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn ticks_without_navigation_do_not_allocate() {
    let mut state = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0);
    let mut snapshot = ShellSnapshot::default();
    let key = |scancode| InputEvent {
        time_ns: 0,
        kind: InputKind::Key {
            scancode,
            down: true,
        },
    };
    // The menu at rest: hover sweeps over every button, arrows move the selection.
    let sweep: Vec<InputEvent> = (0..72)
        .map(|i| InputEvent {
            time_ns: 0,
            kind: InputKind::MouseMove {
                x: 640.0,
                y: i as f32 * 10.0,
            },
        })
        .chain([key(81), key(81), key(82)])
        .collect();
    assert_no_alloc(|| {
        for now in 0..100 {
            state.tick(now, &sweep, &mut snapshot);
        }
    });
    let enter = InputEvent {
        time_ns: 0,
        kind: InputKind::Key {
            scancode: 40,
            down: true,
        },
    };
    // Navigation may allocate.
    state.tick(0, &[enter], &mut snapshot);
    wait_for_the_tablet_answer(&mut state, &mut snapshot, 1);
    let moves = [InputEvent {
        time_ns: 0,
        kind: InputKind::MouseMove { x: 5.0, y: 5.0 },
    }];
    assert_no_alloc(|| {
        for now in (1..TRANSITION_NS).step_by(1_000_000) {
            state.tick(now, &moves, &mut snapshot);
        }
        // Past the end of a push nothing is dropped.
        for now in (TRANSITION_NS..2 * TRANSITION_NS).step_by(1_000_000) {
            state.tick(now, &moves, &mut snapshot);
        }
    });
}

#[test]
fn song_select_ticks_and_new_lists_do_not_allocate() {
    use std::path::PathBuf;
    use std::sync::Arc;

    use slam_app::songs::{link, publish};
    use slam_library::scan::{BeatmapSetEntry, DifficultyEntry};
    use slam_ui::song_select::SongSelectStatus;

    let sets: Vec<BeatmapSetEntry> = (0..50)
        .map(|i| BeatmapSetEntry {
            dir: PathBuf::from(format!("set {i}")),
            artist: format!("artist {i}"),
            title: format!("title {i}"),
            creator: "mapper".to_owned(),
            artist_unicode: String::new(),
            title_unicode: String::new(),
            source: String::new(),
            tags: String::new(),
            difficulties: (0..4)
                .map(|d| DifficultyEntry {
                    path: PathBuf::from(format!("set {i}/{d}.osu")),
                    version: format!("diff {d}"),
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
        .collect();
    let (mut producer, songs) = link();
    let mut state = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0).with_songs(songs);
    let mut snapshot = ShellSnapshot::default();
    let event = |kind| InputEvent { time_ns: 0, kind };
    let key = |scancode| {
        event(InputKind::Key {
            scancode,
            down: true,
        })
    };
    // Into the song select: navigation may allocate.
    state.tick(0, &[key(40)], &mut snapshot);
    state.tick(TRANSITION_NS, &[], &mut snapshot);

    // As the library thread does, the test keeps every list it publishes: the update
    // thread only drops its references.
    let first = publish(
        &sets[..10],
        SongSelectStatus::Scanning { sets: 10 },
        Arc::from(""),
    );
    let second = publish(&sets, SongSelectStatus::Ready, Arc::from(""));
    let kept = [&first, &second].map(|p| {
        (
            Arc::clone(&p.list),
            Arc::clone(&p.files),
            Arc::clone(&p.scanning_text),
            Arc::clone(&p.folder),
        )
    });
    producer.push(first).unwrap();
    let input: Vec<InputEvent> = [81, 81, 79, 80, 78, 75, 77, 74, 82]
        .into_iter()
        .map(key)
        .chain([
            event(InputKind::MouseWheel { x: 0.0, y: -2.0 }),
            event(InputKind::MouseMove { x: 900.0, y: 300.0 }),
            event(InputKind::MouseWheel { x: 0.0, y: 1.0 }),
            // Sideways: the horizontal wheel, Shift + wheel (225 is left Shift), and a
            // diagonal one.
            event(InputKind::MouseWheel { x: 1.5, y: 0.0 }),
            event(InputKind::Key {
                scancode: 225,
                down: true,
            }),
            event(InputKind::MouseWheel { x: 0.0, y: -1.0 }),
            event(InputKind::Key {
                scancode: 225,
                down: false,
            }),
            event(InputKind::MouseWheel { x: -0.5, y: 1.0 }),
        ])
        .collect();
    assert_no_alloc(|| {
        let start = 2 * TRANSITION_NS;
        for now in start..start + 50 {
            state.tick(now, &input, &mut snapshot);
        }
    });
    producer.push(second).unwrap();
    assert_no_alloc(|| {
        let start = 3 * TRANSITION_NS;
        for now in start..start + 50 {
            state.tick(now, &input, &mut snapshot);
        }
    });
    // The volume overlay (ADR-0145): Alt + wheel shows it and changes levels, Alt+arrows
    // walk its meters and step, the wheel over a meter changes that one; sparks fill their
    // ring. It does not hide within the loop, so nothing is saved.
    let alt = |down| {
        event(InputKind::Key {
            scancode: 226,
            down,
        })
    };
    let volume: Vec<InputEvent> = [
        alt(true),
        event(InputKind::MouseWheel { x: 0.0, y: 1.0 }),
        event(InputKind::MouseWheel { x: 0.0, y: -1.0 }),
        key(79),
        key(81),
        event(InputKind::KeyRepeat { scancode: 82 }),
        alt(false),
        event(InputKind::MouseMove { x: 40.0, y: 360.0 }),
        event(InputKind::MouseWheel { x: 0.0, y: 0.5 }),
    ]
    .into();
    assert_no_alloc(|| {
        let start = 4 * TRANSITION_NS;
        for now in start..start + 50 {
            state.tick(now, &volume, &mut snapshot);
        }
    });
    assert!(snapshot.volume.visible);
    // The mod select: F1, toggles that drop conflicts, Backspace, the Control hotkeys, F1
    // again. The selection has
    // room reserved, so toggling allocates nothing.
    let [tile_x, tile_y] =
        slam_ui::song_select::SongSelectLayout::new(1280.0, 720.0, &Theme::default())
            .with_mod_columns(&slam_app::shell::mod_columns(
                slam_osu::RulesProfile::default(),
            ))
            .mods
            .tile_rect(1, 3, &slam_ui::song_select::Flow::default())
            .expect("the tile is shown")
            .centre();
    // The panel is as high as its content: higher up a press would be beside it and close it.
    let tile_y = tile_y.max(600.0);
    let click = [
        event(InputKind::MouseMove {
            x: tile_x,
            y: tile_y,
        }),
        event(InputKind::MouseButton {
            button: slam_input::MouseButton::Left,
            down: true,
        }),
    ];
    // Control with Up and Down changes the speed (back to 1: Double Time goes), F4 and F3 the
    // approach rate (Difficulty Adjust comes; Easy then drops it).
    let ctrl_up = event(InputKind::Key {
        scancode: 224,
        down: false,
    });
    let mods: Vec<InputEvent> = [
        58, 20, 4, 9, 20, 10, 26, 42, 224, 82, 82, 81, 81, 82, 61, 61, 60,
    ]
    .into_iter()
    .map(key)
    .chain([ctrl_up])
    .chain([20, 29].map(key))
    .chain(click)
    .chain([key(58)])
    .collect();
    state.tick(3 * TRANSITION_NS + 99, &mods, &mut snapshot);
    assert_no_alloc(|| {
        let start = 3 * TRANSITION_NS + 100;
        for now in start..start + 50 {
            state.tick(now, &mods, &mut snapshot);
        }
    });
    // The panel is closed again (a click on a tile toggles; F1 opens next round).
    state.tick(3 * TRANSITION_NS + 200, &[key(42)], &mut snapshot);
    // The settings panel: select Double Time and Difficulty Adjust's hotkey, Tab, edit the
    // rows with the keyboard, Delete, Escape twice, Backspace.
    let settings: Vec<InputEvent> = [58, 9, 43, 79, 79, 81, 44, 76, 82, 80, 43, 43, 41, 41, 42]
        .into_iter()
        .map(key)
        .chain([event(InputKind::MouseWheel { x: 0.0, y: 1.0 })])
        .collect();
    state.tick(3 * TRANSITION_NS + 300, &settings, &mut snapshot);
    assert_no_alloc(|| {
        let start = 3 * TRANSITION_NS + 400;
        for now in start..start + 50 {
            state.tick(now, &settings, &mut snapshot);
        }
    });
    // A load comes and the play screen goes on top: navigation may allocate, its ticks not.
    state.tick(4 * TRANSITION_NS, &[key(40)], &mut snapshot);
    assert_eq!(state.take_play_request(), Some((0, 0)));
    state.finish_loading(4 * TRANSITION_NS, Some(1));
    assert_no_alloc(|| {
        let start = 4 * TRANSITION_NS + 1;
        for now in (start..start + 3 * TRANSITION_NS).step_by(1_000_000) {
            state.tick(now, &input, &mut snapshot);
        }
    });
    drop(kept);
}

fn results_data(id: u64) -> slam_ui::results::ResultsData {
    use slam_ui::results::{Rank, ResultsData, ResultsMods, ResultsStat, StatKind};
    ResultsData {
        id,
        title: "artist - title [diff]".to_owned(),
        score: 1_000_000,
        accuracy: 0.97,
        rank: Rank::S,
        stats: [ResultsStat::default(); StatKind::COUNT],
        combo: 10,
        max_combo: 12,
        mods: ResultsMods::default(),
        average_hit_error: Some(-1.5),
        average_hit_error_text: Some("1.50 ms early".to_owned()),
        unstable_rate: Some(90.25),
        extra: slam_ui::results::ResultsExtra::default(),
        header: Default::default(),
    }
}

/// A shell on the results of a play of the first difficulty of a one-set list, at rest;
/// returns the time it is at.
fn on_results() -> (
    ShellState,
    ShellSnapshot,
    rtrb::Producer<slam_app::songs::Published>,
    u64,
) {
    use std::path::PathBuf;
    use std::sync::Arc;

    use slam_app::songs::{link, publish};
    use slam_library::scan::{BeatmapSetEntry, DifficultyEntry};
    use slam_ui::song_select::SongSelectStatus;

    let sets = [BeatmapSetEntry {
        dir: PathBuf::from("set"),
        artist: "artist".to_owned(),
        title: "title".to_owned(),
        creator: "mapper".to_owned(),
        artist_unicode: String::new(),
        title_unicode: String::new(),
        source: String::new(),
        tags: String::new(),
        difficulties: vec![DifficultyEntry {
            path: PathBuf::from("set/0.osu"),
            version: "diff".to_owned(),
            overall_difficulty: 5.0,
            approach_rate: 5.0,
            circle_size: 4.0,
            hp: 5.0,
            background: None,
            audio: String::new(),
            preview_time: -1,
            md5: [0; 16],
            metadata: Default::default(),
        }],
    }];
    let (mut producer, songs) = link();
    let mut state = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0).with_songs(songs);
    let mut snapshot = ShellSnapshot::default();
    let key = |scancode| InputEvent {
        time_ns: 0,
        kind: InputKind::Key {
            scancode,
            down: true,
        },
    };
    producer
        .push(publish(&sets, SongSelectStatus::Ready, Arc::from("")))
        .unwrap();
    state.tick(0, &[key(40)], &mut snapshot);
    state.tick(TRANSITION_NS, &[key(40)], &mut snapshot);
    assert_eq!(state.take_play_request(), Some((0, 0)));
    let t = 2 * TRANSITION_NS;
    state.finish_loading(t, Some(1));
    state.leave_play(t + 1, Some(results_data(1)));
    // The transition and the buffers settle.
    for now in (t + 2..t + 2 + 2 * TRANSITION_NS).step_by(1_000_000) {
        state.tick(now, &[], &mut snapshot);
    }
    // Past the screen B's entrance: a press during it only skips it (ADR-0248).
    let settled = t + 3 * TRANSITION_NS + 3_000_000_000;
    state.tick(settled - 1, &[], &mut snapshot);
    (state, snapshot, producer, settled)
}

#[test]
fn results_ticks_do_not_allocate() {
    let (mut state, mut snapshot, _producer, t) = on_results();
    let moves: Vec<InputEvent> = (0..72)
        .map(|i| InputEvent {
            time_ns: 0,
            kind: InputKind::MouseMove {
                x: 640.0,
                y: i as f32 * 10.0,
            },
        })
        .collect();
    assert_no_alloc(|| {
        for now in t..t + 100 {
            state.tick(now, &moves, &mut snapshot);
        }
    });
}

/// After leaving the results by `key`, the ticks that follow the transition free nothing.
fn leaving_results_frees_nothing_on_a_tick(scancode: u16) {
    let (mut state, mut snapshot, _producer, t) = on_results();
    let press = InputEvent {
        time_ns: 0,
        kind: InputKind::Key {
            scancode,
            down: true,
        },
    };
    // Navigation may allocate and free.
    state.tick(t, &[press], &mut snapshot);
    if scancode == 21 {
        assert!(state.take_retry_request());
        state.finish_loading(t, Some(2));
    }
    assert_no_alloc(|| {
        for now in (t + 1..t + 2 * TRANSITION_NS).step_by(1_000_000) {
            state.tick(now, &[], &mut snapshot);
        }
        for now in t + 2 * TRANSITION_NS..t + 2 * TRANSITION_NS + 5 {
            state.tick(now, &[], &mut snapshot);
        }
    });
}

#[test]
fn back_from_the_results_frees_nothing_on_a_tick() {
    leaving_results_frees_nothing_on_a_tick(41);
}

#[test]
fn retry_from_the_results_frees_nothing_on_a_tick() {
    leaving_results_frees_nothing_on_a_tick(21);
}

#[test]
fn a_folder_change_on_the_open_settings_screen_does_not_allocate() {
    use std::path::PathBuf;
    use std::sync::Arc;

    use slam_app::songs::{Command, FolderChange, link_with_commands, publish};
    use slam_ui::song_select::SongSelectStatus;

    let (mut producer, songs, mut commands) = link_with_commands();
    let mut state = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0).with_songs(songs);
    // A real localizer: the screen has the skin list's texts, which the change replaces.
    let localizer = Arc::new(slam_ui::i18n::Localizer::builtin().unwrap());
    state.set_localizer(Arc::clone(&localizer));
    let mut snapshot = ShellSnapshot::default();
    let key = |scancode| InputEvent {
        time_ns: 0,
        kind: InputKind::Key {
            scancode,
            down: true,
        },
    };
    // The settings screen from the menu (Down, Enter); navigation may allocate.
    state.tick(0, &[key(81), key(40)], &mut snapshot);
    state.tick(TRANSITION_NS, &[], &mut snapshot);
    let start = 2 * TRANSITION_NS;
    for now in start..start + 20 {
        state.tick(now, &[], &mut snapshot);
    }
    // The library thread's side, allocated before the measured section; it keeps the
    // list and texts the publication shares.
    let mut published = publish(&[], SongSelectStatus::Ready, Arc::from(""));
    let skins = vec!["one".to_owned(), "two".to_owned(), "three".to_owned()];
    let texts = slam_app::skin_manage::picker_texts(&localizer, &skins);
    published.change = Some(Box::new(FolderChange {
        songs: Some(PathBuf::from("/new/songs")),
        skins,
        texts: Some(texts),
    }));
    let kept = (
        Arc::clone(&published.list),
        Arc::clone(&published.files),
        Arc::clone(&published.scanning_text),
        Arc::clone(&published.folder),
    );
    producer.push(published).ok().unwrap();
    assert_no_alloc(|| {
        let start = 3 * TRANSITION_NS;
        for now in start..start + 20 {
            state.tick(now, &[], &mut snapshot);
        }
    });
    // The old values come back for the library thread to free.
    let Ok(Command::Retire(old)) = commands.pop() else {
        panic!("the change is retired");
    };
    assert_eq!(old.songs, None);
    assert!(old.skins.is_empty());
    // The screen's old texts came back for the library thread to free.
    assert!(old.texts.is_some());
    assert!(commands.pop().is_err());
    drop(kept);
}

#[test]
fn background_and_detail_changes_do_not_allocate_on_the_update_or_draw_thread() {
    use std::sync::Arc;

    use slam_app::backgrounds::link;
    use slam_app::songs::{link as songs_link, publish};
    use slam_library::scan::{BeatmapSetEntry, DifficultyEntry};
    use slam_render::hal::Limits;
    use slam_render::sprite::SpriteBatch;
    use slam_render::upload::{LoadError, TextureLoaderConfig, TextureState, texture_loader};
    use slam_ui::song_select::SongSelectStatus;

    let root = std::env::temp_dir().join(format!("slam-bg-no-alloc-{}", std::process::id()));
    let sets: Vec<BeatmapSetEntry> = (0..6)
        .map(|i| {
            let dir = root.join(format!("set {i}"));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("bg.jpg"), b"not an image").unwrap();
            BeatmapSetEntry {
                dir: dir.clone(),
                artist: format!("artist {i}"),
                title: format!("title {i}"),
                creator: "mapper".to_owned(),
                artist_unicode: String::new(),
                title_unicode: String::new(),
                source: String::new(),
                tags: String::new(),
                difficulties: vec![DifficultyEntry {
                    path: dir.join("map.osu"),
                    version: "diff".to_owned(),
                    overall_difficulty: 5.0,
                    approach_rate: 5.0,
                    circle_size: 4.0,
                    hp: 5.0,
                    // Every other set has none.
                    background: (i % 2 == 0).then(|| "bg.jpg".to_owned()),
                    audio: String::new(),
                    preview_time: -1,
                    md5: [0; 16],
                    metadata: Default::default(),
                }],
            }
        })
        .collect();
    let (requests, _uploads) = texture_loader(&TextureLoaderConfig::new(Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    }))
    .unwrap();
    let (picker, mut loader, mut fade) = link(requests);
    let (details, mut reader) = slam_app::details::link();
    let (mut producer, songs) = songs_link();
    let mut state = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0)
        .with_songs(songs)
        .with_backgrounds(picker)
        .with_details(details);
    let mut snapshot = ShellSnapshot::default();
    let key = |scancode| InputEvent {
        time_ns: 0,
        kind: InputKind::Key {
            scancode,
            down: true,
        },
    };
    state.tick(0, &[key(40)], &mut snapshot);
    state.tick(TRANSITION_NS, &[], &mut snapshot);
    let published = publish(&sets, SongSelectStatus::Ready, Arc::from(""));
    let kept = (Arc::clone(&published.list), Arc::clone(&published.files));
    producer.push(published).unwrap();
    state.tick(TRANSITION_NS + 1, &[], &mut snapshot);

    // The images do not decode: each background fades out to the theme, and the draw end
    // confirms it.
    let failed = |_| TextureState::Failed(LoadError::Decode);
    let mut batch = SpriteBatch::with_capacity(8);
    let mut generations = Vec::new();
    let start = 2 * TRANSITION_NS;
    let step = 5_000_000;
    for now in (start..start + 4_000_000_000).step_by(step as usize) {
        // Down a set every 400 ms: the selection settles in between.
        let input = if (now - start).is_multiple_of(400_000_000) {
            &[key(81)][..]
        } else {
            &[]
        };
        assert_no_alloc(|| {
            state.tick(now, input, &mut snapshot);
            fade.advance(snapshot.background, now, failed);
            batch.clear();
            fade.push(&mut batch, 1280.0, 720.0, now, 1.0, 1.02, |_| None);
        });
        loader.poll();
        reader.poll();
        if generations.last() != Some(&snapshot.background.generation) {
            generations.push(snapshot.background.generation);
        }
    }
    assert!(
        generations.len() >= 5,
        "backgrounds changed: {generations:?}"
    );
    drop(kept);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn searching_and_moving_in_the_open_settings_panel_does_not_allocate() {
    use std::sync::Arc;

    use slam_input::TextChunk;

    let mut state = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0);
    state.set_localizer(Arc::new(
        slam_ui::i18n::Localizer::builtin().expect("the built-in languages"),
    ));
    let mut snapshot = ShellSnapshot::default();
    let key = |scancode, down| InputEvent {
        time_ns: 0,
        kind: InputKind::Key { scancode, down },
    };
    let text = |s: &str| InputEvent {
        time_ns: 0,
        kind: InputKind::Text(TextChunk::new(s).unwrap()),
    };
    // Opening allocates (the copy of the settings and the texts); it happens before.
    state.tick(0, &[key(224, true)], &mut snapshot);
    state.tick(1, &[key(18, true), key(18, false)], &mut snapshot);
    assert!(state.settings_open());
    wait_for_the_tablet_answer(&mut state, &mut snapshot, 2);
    let start = TRANSITION_NS;
    for now in start..start + 20 {
        state.tick(now, &[], &mut snapshot);
    }
    let events = [
        text("v"),
        text("ol"),
        key(81, true),
        key(81, true),
        key(82, true),
        key(42, true),
        text("u"),
        key(42, true),
        key(42, true),
        key(42, true),
        key(81, true),
        key(80, true),
        key(79, true),
    ];
    assert_no_alloc(|| {
        for now in start + 100..start + 200 {
            state.tick(now, &events, &mut snapshot);
        }
    });
    // The events did reach the search: each round types four letters and erases them.
    state.tick(start + 300, &[text("vo")], &mut snapshot);
    assert_eq!(
        state
            .settings_screen()
            .map(|screen| screen.search().as_str()),
        Some("vo")
    );
    assert!(snapshot.panel.is_some());
}

#[test]
fn thumbnails_are_asked_for_and_handed_over_without_allocating_on_the_update_thread() {
    use std::sync::Arc;

    use slam_app::backgrounds::link;
    use slam_app::songs::{link as songs_link, publish};
    use slam_library::scan::{BeatmapSetEntry, DifficultyEntry};
    use slam_render::hal::Limits;
    use slam_render::image::ImageLimits;
    use slam_render::upload::{TextureLoaderConfig, texture_loader};
    use slam_ui::song_select::SongSelectStatus;

    let root = std::env::temp_dir().join(format!("slam-thumbs-no-alloc-{}", std::process::id()));
    let mut png_bytes = Vec::new();
    {
        let mut e = png::Encoder::new(&mut png_bytes, 4, 4);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut w = e.write_header().unwrap();
        w.write_image_data(&[200; 4 * 4 * 4]).unwrap();
    }
    let sets: Vec<BeatmapSetEntry> = (0..20)
        .map(|i| {
            let dir = root.join(format!("set {i}"));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("bg.png"), &png_bytes).unwrap();
            BeatmapSetEntry {
                dir: dir.clone(),
                artist: format!("artist {i}"),
                title: format!("title {i}"),
                creator: "mapper".to_owned(),
                artist_unicode: String::new(),
                title_unicode: String::new(),
                source: String::new(),
                tags: String::new(),
                difficulties: vec![DifficultyEntry {
                    path: dir.join("map.osu"),
                    version: "diff".to_owned(),
                    overall_difficulty: 5.0,
                    approach_rate: 5.0,
                    circle_size: 4.0,
                    hp: 5.0,
                    background: Some("bg.png".to_owned()),
                    audio: String::new(),
                    preview_time: -1,
                    md5: [0; 16],
                    metadata: Default::default(),
                }],
            }
        })
        .collect();
    let config = TextureLoaderConfig {
        max_textures: slam_app::thumbnails::MAX_HANDLES + 16,
        request_capacity: 128,
        ..TextureLoaderConfig::new(Limits {
            max_texture_size: 4096,
            max_uniform_block_size: 16384,
            max_uniform_buffer_slots: 12,
            max_texture_slots: 16,
        })
    };
    let (requests, _uploads) = texture_loader(&config).unwrap();
    let (picker, loader, _fade) = link(requests);
    let (thumbnails, bridge, _worker, _shown) =
        slam_app::thumbnails::link(None, 1.6, 7.0, ImageLimits::default()).unwrap();
    let mut loader = loader.with_thumbnails(bridge);
    let (mut producer, songs) = songs_link();
    let mut state = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0)
        .with_songs(songs)
        .with_backgrounds(picker)
        .with_thumbnails(thumbnails);
    let mut snapshot = ShellSnapshot::default();
    let key = |scancode| InputEvent {
        time_ns: 0,
        kind: InputKind::Key {
            scancode,
            down: true,
        },
    };
    state.tick(0, &[key(40)], &mut snapshot);
    state.tick(TRANSITION_NS, &[], &mut snapshot);
    let published = publish(&sets, SongSelectStatus::Ready, Arc::from(""));
    let kept = (Arc::clone(&published.list), Arc::clone(&published.files));
    producer.push(published).unwrap();
    state.tick(TRANSITION_NS + 1, &[], &mut snapshot);

    let start = 2 * TRANSITION_NS;
    let mut loaded = 0;
    for step in 0..400_u64 {
        let now = start + step * 5_000_000;
        // Down a set now and then, so that new rows come into view.
        let input = if step % 40 == 39 { &[key(81)][..] } else { &[] };
        assert_no_alloc(|| state.tick(now, input, &mut snapshot));
        loader.poll();
        std::thread::sleep(std::time::Duration::from_millis(2));
        loaded = loaded.max(snapshot.thumbnails.handles.iter().flatten().count());
    }
    assert!(snapshot.thumbnails.enabled);
    assert!(loaded >= 4, "thumbnails reached the snapshot: {loaded}");
    drop(kept);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_menu_cursor_link_does_not_allocate_while_the_style_and_skin_change() {
    use std::path::Path;
    use std::sync::Arc;
    use std::time::Duration;

    use slam_app::menu_cursor::spawn;
    use slam_app::settings::Settings;
    use slam_render::hal::Limits;
    use slam_render::upload::TextureLoaderConfig;
    use slam_ui::cursor::CursorStyle;

    let limits = Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let (link, _uploads, _shown, thread) = spawn(&TextureLoaderConfig::new(limits)).unwrap();

    // Through the shell: the skin style asks the loader on the first tick.
    let mut settings = Settings::default();
    settings.general.menu_cursor = CursorStyle::Skin;
    let mut state = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0)
        .with_settings(settings)
        .with_skin_cursor(link);
    let mut snapshot = ShellSnapshot::default();
    state.tick(0, &[], &mut snapshot);
    assert_no_alloc(|| {
        for now in 1..200 {
            state.tick(now, &[], &mut snapshot);
        }
    });
    drop(state);
    thread.join().unwrap();

    // The link on its own, through changes of the wish with the loader answering between.
    let (mut link, _uploads, shown, thread) = spawn(&TextureLoaderConfig::new(limits)).unwrap();
    let skin: Arc<Path> = Arc::from(Path::new("/nonexistent/slam-skin"));
    let wishes = [Some(None), Some(Some(&skin)), None, Some(None), None];
    for (i, wish) in wishes.iter().enumerate() {
        assert_no_alloc(|| {
            for _ in 0..5 {
                link.tick(*wish);
            }
        });
        std::thread::sleep(Duration::from_millis(50));
        shown.set(link.seq().wrapping_add(i as u32));
    }
    drop(link);
    thread.join().unwrap();
}

#[test]
fn the_toolbar_and_its_popup_do_not_allocate_while_dragged() {
    use slam_app::settings::Settings;
    use slam_input::MouseButton;
    use slam_ui::toolbar::{PinnedStyle, ToolbarLayout};

    let mut settings = Settings::default();
    settings.general.pinned_settings =
        vec!["audio-master-volume".into(), "audio-menu-music".into()];
    settings.general.pinned_style = PinnedStyle::Icons;
    let theme = Theme {
        pinned_style: settings.general.pinned_style,
        ..Theme::default()
    };
    let mut state = ShellState::new(theme, 1280.0, 720.0, 1.0).with_settings(settings);
    let mut snapshot = ShellSnapshot::default();
    let layout = ToolbarLayout::new(1280.0, 720.0, &theme, 2);
    let event = |kind| InputEvent { time_ns: 0, kind };
    let click = |down| {
        event(InputKind::MouseButton {
            button: MouseButton::Left,
            down,
        })
    };
    state.tick(0, &[], &mut snapshot);
    // Opening the popup allocates (it edits a copy of the settings).
    let [x, y] = layout.pins()[0].centre();
    state.tick(
        1,
        &[
            event(InputKind::MouseMove { x, y }),
            click(true),
            click(false),
        ],
        &mut snapshot,
    );
    assert!(snapshot.toolbar.popup.is_some());
    let widget = layout.row(0, 0.0).widget(0);
    let y = widget.y + widget.height / 2.0;
    let drag: Vec<InputEvent> = (0..40)
        .map(|i| {
            event(InputKind::MouseMove {
                x: widget.x + widget.width * i as f32 / 40.0,
                y,
            })
        })
        .collect();
    state.tick(
        2,
        &[
            event(InputKind::MouseMove {
                x: widget.x + 2.0,
                y,
            }),
            click(true),
        ],
        &mut snapshot,
    );
    assert_no_alloc(|| {
        for now in 3..60 {
            state.tick(now, &drag, &mut snapshot);
        }
        state.tick(60, &[click(false)], &mut snapshot);
        for now in 61..120 {
            state.tick(now, &drag, &mut snapshot);
        }
    });
    assert!(snapshot.toolbar.popup.is_some());
}

#[test]
fn free_toolbar_places_the_ease_and_a_ctrl_drag_with_the_grid_do_not_allocate() {
    use slam_app::settings::Settings;
    use slam_app::settings::model::ToolbarSlot;
    use slam_input::MouseButton;
    use slam_ui::toolbar::{PinnedStyle, ToolbarLayout};

    let mut settings = Settings::default();
    settings.general.pinned_style = PinnedStyle::Icons;
    settings.general.toolbar_layout.insert(
        "clock".into(),
        ToolbarSlot {
            anchor: "centre".into(),
            offset: 96.0,
        },
    );
    let theme = Theme {
        pinned_style: PinnedStyle::Icons,
        ..Theme::default()
    };
    let mut state = ShellState::new(theme, 1280.0, 720.0, 1.0).with_settings(settings);
    let mut snapshot = ShellSnapshot::default();
    let layout = ToolbarLayout::new(1280.0, 720.0, &theme, 0);
    let event = |kind| InputEvent { time_ns: 0, kind };
    let click = |down| {
        event(InputKind::MouseButton {
            button: MouseButton::Left,
            down,
        })
    };
    let ctrl = event(InputKind::Key {
        scancode: 224,
        down: true,
    });
    state.tick(0, &[], &mut snapshot);
    let [x, y] = layout.home.centre();
    state.tick(
        1,
        &[
            ctrl,
            event(InputKind::MouseMove { x, y }),
            click(true),
            event(InputKind::MouseMove { x: x + 40.0, y }),
        ],
        &mut snapshot,
    );
    assert!(snapshot.toolbar.drag.is_some());
    assert!(snapshot.toolbar.grid.is_some());
    let moves: Vec<InputEvent> = (0..30)
        .map(|i| {
            event(InputKind::MouseMove {
                x: x + 40.0 + i as f32 * 7.0,
                y,
            })
        })
        .collect();
    assert_no_alloc(|| {
        for now in 2..120 {
            state.tick(now, &moves, &mut snapshot);
        }
    });
    assert!(snapshot.toolbar.drag.is_some());
    assert!(!snapshot.toolbar.positions.is_empty());
}

#[test]
fn idle_ticks_and_frames_with_screenshots_connected_do_not_allocate() {
    let dir = std::env::temp_dir().join(format!("slam-noalloc-shots-{}", std::process::id()));
    let (link, grabber, thread) = slam_app::screenshots::start(dir).unwrap();
    let mut state = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0).with_screenshots(link);
    let mut snapshot = ShellSnapshot::default();
    let moves = [InputEvent {
        time_ns: 0,
        kind: InputKind::MouseMove { x: 5.0, y: 5.0 },
    }];
    // The first tick takes the settings and may allocate.
    state.tick(0, &[], &mut snapshot);
    assert_no_alloc(|| {
        for now in 1..200 {
            // The update side polls for outcomes; the draw side checks for a request.
            state.tick(now, &moves, &mut snapshot);
            assert!(!grabber.requested());
        }
    });
    drop(grabber);
    thread.join().unwrap();
}
