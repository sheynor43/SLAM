use super::*;
use std::sync::mpsc;

fn en() -> Localizer {
    let localizer = Localizer::builtin().unwrap();
    localizer.set_language("en").unwrap();
    localizer
}

fn run(id: u64, restarts: u32) -> Run {
    Run {
        id,
        restarts,
        how: How::Play,
    }
}

fn play() -> Play {
    Play {
        title: "Artist - Title [Insane]".to_owned(),
        mods: "HD,DT".to_owned(),
    }
}

#[test]
fn the_menu_and_the_song_select_have_one_line() {
    let l = en();
    let menu = presence(Scene::Menu, &Play::default(), None, 0, &l);
    assert_eq!(
        activity_json(&menu),
        json!({ "details": "In the main menu" })
    );
    let select = presence(Scene::SongSelect, &Play::default(), None, 0, &l);
    assert_eq!(
        activity_json(&select),
        json!({ "details": "Choosing a beatmap" })
    );
    let results = presence(Scene::Results, &Play::default(), None, 0, &l);
    assert_eq!(
        activity_json(&results),
        json!({ "details": "Looking at the results" })
    );
}

#[test]
fn a_play_shows_the_beatmap_the_mods_and_the_start() {
    let p = presence(
        Scene::Playing(run(1, 0)),
        &play(),
        Some(1_700_000_000),
        1,
        &en(),
    );
    assert_eq!(
        activity_json(&p),
        json!({
            "details": "Artist - Title [Insane]",
            "state": "Playing with HD,DT",
            "timestamps": { "start": 1_700_000_000u64 },
        })
    );
    let plain = Play {
        mods: String::new(),
        ..play()
    };
    let p = presence(Scene::Playing(run(1, 0)), &plain, Some(5), 1, &en());
    assert_eq!(p.state.as_deref(), Some("Playing"));
}

#[test]
fn a_pause_shows_the_beatmap_without_a_clock() {
    let p = presence(Scene::Paused(run(1, 0)), &play(), Some(5), 1, &en());
    assert_eq!(
        activity_json(&p),
        json!({
            "details": "Artist - Title [Insane]",
            "state": "Paused with HD,DT",
        })
    );
}

#[test]
fn the_russian_texts_exist() {
    let l = Localizer::builtin().unwrap();
    l.set_language("ru").unwrap();
    for scene in [
        Scene::Menu,
        Scene::SongSelect,
        Scene::Results,
        Scene::Welcome,
        Scene::Settings,
        Scene::SkinChoice,
        Scene::SkinBuilder,
        Scene::Hud,
    ] {
        let p = presence(scene, &Play::default(), None, 0, &l);
        assert!(!p.details.starts_with("discord-"), "{scene:?}");
    }
    let p = presence(Scene::Playing(run(1, 0)), &play(), Some(1), 1, &l);
    assert!(!p.state.unwrap().starts_with("discord-"));
}

#[test]
fn the_commands_carry_the_pid_and_a_nonce() {
    let p = line("x".to_owned());
    assert_eq!(
        set_activity_payload(42, Some(&p), 3),
        json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": 42, "activity": { "details": "x" } },
            "nonce": "3",
        })
    );
    assert!(set_activity_payload(42, None, 4)["args"]["activity"].is_null());
    assert_eq!(
        handshake_payload("99"),
        json!({ "v": 1, "client_id": "99" })
    );
}

#[test]
fn follow_sends_on_a_change_only() {
    let (tx, rx) = mpsc::channel();
    let mut discord = Discord::with_sender(Some(tx));
    let l = en();
    let none = || Play::default();
    discord.follow(true, Scene::Menu, none, &l);
    discord.follow(true, Scene::Menu, none, &l);
    assert!(matches!(rx.try_recv(), Ok(Msg::Set(Some(_)))));
    assert!(rx.try_recv().is_err());
    // The beatmap is asked for only when a play is shown.
    discord.follow(true, Scene::SongSelect, || unreachable!(), &l);
    assert!(matches!(rx.try_recv(), Ok(Msg::Set(Some(_)))));
    discord.follow(true, Scene::Playing(run(7, 0)), play, &l);
    let Ok(Msg::Set(Some(playing))) = rx.try_recv() else {
        panic!("no status");
    };
    discord.follow(true, Scene::Paused(run(7, 0)), play, &l);
    let Ok(Msg::Set(Some(paused))) = rx.try_recv() else {
        panic!("no status");
    };
    assert!(playing.start.is_some() && paused.start.is_none());
    // Resuming keeps the start of the play.
    discord.follow(true, Scene::Playing(run(7, 0)), play, &l);
    let Ok(Msg::Set(Some(resumed))) = rx.try_recv() else {
        panic!("no status");
    };
    assert_eq!(resumed.start, playing.start);
    // Turning it off clears, once.
    discord.follow(false, Scene::Playing(run(7, 0)), play, &l);
    discord.follow(false, Scene::Menu, play, &l);
    assert!(matches!(rx.try_recv(), Ok(Msg::Set(None))));
    assert!(rx.try_recv().is_err());
    drop(discord);
    assert!(matches!(rx.try_recv(), Ok(Msg::Stop)));
}

#[test]
fn tries_and_time_go_on_while_the_beatmap_is_the_same() {
    let mut discord = Discord::with_sender(None);
    assert_eq!(discord.on_beatmap("a", run(1, 0), 100), (100, 1));
    // A pause and going on are the same try, a restart and a new play others.
    assert_eq!(discord.on_beatmap("a", run(1, 0), 110), (100, 1));
    assert_eq!(discord.on_beatmap("a", run(1, 1), 120), (100, 2));
    assert_eq!(discord.on_beatmap("a", run(2, 0), 300), (100, 3));
    let practice = Run {
        how: How::Practice,
        ..run(2, 5)
    };
    assert_eq!(discord.on_beatmap("a", practice, 310), (100, 3));
    assert_eq!(discord.on_beatmap("b", run(3, 0), 320), (320, 1));
    assert_eq!(
        discord.on_beatmap("b", run(4, 0), 2_000),
        (2_000, 1),
        "much later"
    );
}

#[test]
fn a_later_try_a_practice_and_a_watched_play_say_so() {
    let l = en();
    let state = |how, tries| {
        let run = Run { how, ..run(1, 0) };
        presence(Scene::Playing(run), &play(), Some(1), tries, &l).state
    };
    assert_eq!(
        state(How::Play, 5).as_deref(),
        Some("Playing with HD,DT \u{b7} try 5")
    );
    assert_eq!(state(How::Practice, 5).as_deref(), Some("Practising"));
    assert_eq!(state(How::Watch, 1).as_deref(), Some("Watching Autoplay"));
}

#[test]
fn without_an_application_id_nothing_runs() {
    let mut discord = Discord::with_sender(None);
    discord.follow(true, Scene::Menu, Play::default, &en());
    assert_eq!(discord.sent, None);
}
