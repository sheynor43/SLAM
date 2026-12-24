use std::collections::HashMap;

use slam_input::MouseButton;

use super::*;
use crate::settings::stable::tests::FakeFs;

const STABLE_CFG: &str = "\u{feff}# comment\r\n\
    VolumeUniversal = 100\r\n\
    VolumeMusic = 30\r\n\
    volumeeffect = 40\r\n\
    Offset = -38\r\n\
    keyOsuLeft = S\r\n\
    KEYOSURIGHT = D\r\n\
    keyOsuSmoke = LeftShift\r\n\
    MouseDisableButtons = 1\r\n\
    MouseSpeed = 1.25\r\n\
    DimLevel = 85\r\n\
    CursorSize = 0.8\r\n\
    AutomaticCursorSizing = True\r\n\
    Skin = My Skin\r\n\
    IgnoreBeatmapSkins = true\r\n\
    IgnoreBeatmapSamples = 0\r\n\
    SnakingSliders = 0\r\n\
    HitLighting = False\r\n\
    KeyOverlay = 1\r\n";

const GAME_INI: &str = "\u{feff}hitsoundvolume = 0.6\r\n\
    AudioOffset = 25.0\r\n\
    Skin = db89ce0e-c1ba-4bf5-ad12-0009ab60f50e\r\n\
    GameplayCursorSize = 1.3\r\n\
    AutoCursorSize = True\r\n\
    MouseDisableButtons = true\r\n\
    DimLevel = 0.7\r\n\
    BeatmapSkins = False\r\n\
    BeatmapColours = False\r\n\
    BeatmapHitsounds = True\r\n\
    HitLighting = True\r\n\
    KeyOverlay = False\r\n";

const FRAMEWORK_INI: &str = "VolumeUniversal = 0.9\r\n\
    VolumeMusic = 0.3\r\n\
    VolumeEffect = 0.5\r\n\
    cursorsensitivity = 2.0\r\n";

fn stable_of(cfg: &str) -> Import {
    let fs = FakeFs::default()
        .file("/o/osu!.me.cfg", cfg)
        .dir("/o/Skins/My Skin");
    read(Source::Stable, Path::new("/o"), &fs, None).unwrap()
}

/// `path` made absolute on this OS.
fn abs(path: &str) -> String {
    if cfg!(windows) {
        format!("C:{path}")
    } else {
        path.to_owned()
    }
}

fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> + use<> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    move |name| map.get(name).map(OsString::from)
}

fn key(name: &str) -> Input {
    Input::Key(key_from_name(name).unwrap())
}

#[test]
fn stable_is_read_and_applied_whole() {
    let import = stable_of(STABLE_CFG);
    let mut settings = Settings::default();
    import.apply(&mut settings);
    let audio = &settings.audio;
    assert_eq!(
        [
            audio.master_volume,
            audio.music_volume,
            audio.hitsound_volume,
            audio.effects_volume
        ],
        [1.0, 0.3, 0.4, 0.4]
    );
    let g = &settings.gameplay;
    assert!(!g.mouse_buttons);
    assert_eq!(settings.input.sensitivity, 1.25);
    assert_eq!(
        (g.dim, g.cursor_size, g.auto_cursor_size),
        (0.85, 0.8, true)
    );
    assert_eq!(settings.skin.name.as_deref(), Some("My Skin"));
    assert!(!g.beatmap_skins && g.beatmap_hitsounds);
    assert!(!g.snaking_in && !g.snaking_out && !g.hit_lighting && g.key_overlay);
    assert_eq!(settings.input.slot(Actions::LEFT, 0), Some(key("S")));
    assert_eq!(settings.input.slot(Actions::RIGHT, 0), Some(key("D")));
    assert_eq!(settings.input.slot(Actions::SMOKE, 0), Some(key("LShift")));
    assert_eq!(
        settings.input.slot(Actions::LEFT, 1),
        Some(Input::Mouse(MouseButton::Left))
    );
    assert_eq!(settings.input.bindings.as_slice().len(), 5);
}

#[test]
fn lazer_is_read_and_applied_whole() {
    let fs = FakeFs::default()
        .file("/l/game.ini", GAME_INI)
        .file("/l/framework.ini", FRAMEWORK_INI);
    let import = read(Source::Lazer, Path::new("/l"), &fs, None).unwrap();
    for item in [Item::Keys, Item::Skin, Item::Snaking] {
        assert!(!import.has(item), "{item:?}");
    }
    let mut settings = Settings::default();
    settings.skin.name = Some("Mine".into());
    import.apply(&mut settings);
    let audio = &settings.audio;
    assert_eq!(
        [
            audio.master_volume,
            audio.music_volume,
            audio.hitsound_volume,
            audio.effects_volume
        ],
        [0.9, 0.3, 0.6, 0.5]
    );
    let g = &settings.gameplay;
    assert_eq!(settings.input.sensitivity, 2.0);
    assert_eq!((g.dim, g.cursor_size, g.auto_cursor_size), (0.7, 1.3, true));
    assert!(!g.mouse_buttons && !g.beatmap_skins && !g.beatmap_colours);
    assert!(g.beatmap_hitsounds && g.hit_lighting && !g.key_overlay);
    assert_eq!(settings.skin.name.as_deref(), Some("Mine"));
    assert_eq!(settings.input.bindings, Bindings::default());
}

#[test]
fn the_offset_never_comes_over() {
    let fs = FakeFs::default().file("/l/game.ini", GAME_INI);
    let lazer = read(Source::Lazer, Path::new("/l"), &fs, None).unwrap();
    for import in [stable_of(STABLE_CFG), lazer] {
        let mut settings = Settings::default();
        let before = settings.timing.clone();
        import.apply(&mut settings);
        assert_eq!(settings.timing, before);
    }
}

#[test]
fn junk_and_missing_values_are_skipped() {
    let import = stable_of(
        "VolumeUniversal = loud\nVolumeMusic = NaN\nVolumeEffect =\nMouseSpeed = inf\n\
         DimLevel = x\nCursorSize = \nkeyOsuLeft = Pedal\nkeyOsuRight = 5\n\
         HitLighting = maybe\nSkin = ../Skins\nnot a line\n",
    );
    assert_eq!(import, Import::default());
    for item in Item::ALL {
        assert!(!import.has(item) && import.text(item).is_none(), "{item:?}");
    }
    let mut settings = Settings::default();
    import.apply(&mut settings);
    assert_eq!(settings, Settings::default());
}

#[test]
fn values_are_clamped() {
    let import = stable_of(
        "VolumeUniversal = 300\nVolumeMusic = -5\nMouseSpeed = 40\nDimLevel = 120\n\
         CursorSize = 9\n",
    );
    assert_eq!(import.master_volume, Some(1.0));
    assert_eq!(import.music_volume, Some(0.0));
    assert_eq!(import.sensitivity, Some(10.0));
    assert_eq!(import.dim, Some(1.0));
    assert_eq!(import.cursor_size, Some(2.0));
}

#[test]
fn apply_changes_only_what_there_is() {
    let import = stable_of("DimLevel = 10\n");
    let mut settings = Settings::default();
    import.apply(&mut settings);
    let mut expected = Settings::default();
    expected.gameplay.dim = 0.1;
    assert_eq!(settings, expected);
}

#[test]
fn a_new_key_takes_its_input_from_the_old_binding() {
    // Smoke is on C by default; X is the right button's.
    let import = stable_of("keyOsuLeft = C\nkeyOsuRight = Z\n");
    let mut settings = Settings::default();
    import.apply(&mut settings);
    let input = &settings.input;
    assert_eq!(input.slot(Actions::LEFT, 0), Some(key("C")));
    assert_eq!(input.slot(Actions::RIGHT, 0), Some(key("Z")));
    assert_eq!(input.slot(Actions::SMOKE, 0), None);
    assert_eq!(input.bindings.as_slice().len(), 4);
}

#[test]
fn an_unassigned_key_empties_the_action() {
    let import = stable_of("keyOsuSmoke = None\n");
    let mut settings = Settings::default();
    import.apply(&mut settings);
    assert_eq!(settings.input.slot(Actions::SMOKE, 0), None);
    assert_eq!(settings.input.bindings.as_slice().len(), 4);
}

#[test]
fn xna_key_names() {
    let code = |name| stable_key(name).flatten();
    for (xna, ours) in [
        ("A", "A"),
        ("D", "D"),
        ("D0", "0"),
        ("D9", "9"),
        ("F12", "F12"),
        ("OemComma", ","),
        ("OemPeriod", "."),
        ("Space", "Space"),
        ("Left", "Left"),
        ("RightShift", "RShift"),
    ] {
        assert_eq!(code(xna), key_from_name(ours), "{xna}");
    }
    assert_eq!(code("NumPad1"), Some(89));
    assert_eq!(code("NumPad0"), Some(98));
    assert_eq!(stable_key("None"), Some(None));
    for unknown in ["", "NumPad10", "F13", "1", "LShift", "Scancode4"] {
        assert_eq!(stable_key(unknown), None, "{unknown}");
    }
}

#[test]
fn a_missing_skin_folder_is_not_taken() {
    assert!(!stable_of("Skin = Gone\n").has(Item::Skin));
    assert_eq!(stable_of("Skin = Default\n").skin, Some(None));
    assert_eq!(stable_of("Skin =\n").skin, Some(None));
}

#[test]
fn the_users_own_configuration_wins() {
    let fs = FakeFs::default()
        .file("/o/osu!.alice.cfg", "DimLevel = 10\n")
        .file("/o/osu!.bob.cfg", "DimLevel = 20\n")
        .file("/o/osu!.cfg", "DimLevel = 30\n");
    let dim = |user| {
        read(Source::Stable, Path::new("/o"), &fs, user)
            .unwrap()
            .dim
    };
    assert_eq!(dim(Some("Bob")), Some(0.2));
    assert_eq!(dim(Some("carol")), Some(0.1));
    assert_eq!(dim(None), Some(0.1));
    assert_eq!(
        user_name(&env_of(&[("USERNAME", "bob")])).as_deref(),
        Some("bob")
    );
}

#[test]
fn no_settings_file_is_none() {
    let fs = FakeFs::default().file("/o/osu!.cfg", "DimLevel = 30\n");
    assert_eq!(read(Source::Stable, Path::new("/o"), &fs, None), None);
    assert_eq!(read(Source::Lazer, Path::new("/o"), &fs, None), None);
}

#[test]
fn text_of_every_item() {
    let import = stable_of(STABLE_CFG);
    let texts = Item::ALL.map(|item| import.text(item));
    let expected = [
        Some("100 / 30 / 40%"),
        Some("S · D"),
        None,
        Some("1.25×"),
        Some("85%"),
        Some("0.80×"),
        Some("My Skin"),
        None,
        None,
        None,
        None,
    ];
    assert_eq!(texts, expected.map(|t| t.map(str::to_string)));
    assert!(Item::ALL.into_iter().all(|item| import.has(item)));
}

#[test]
fn folders_on_unix() {
    let (home, data) = (abs("/h"), abs("/h/.local/share"));
    let fs = FakeFs::default()
        .dir(&abs("/h/.local/share/osu-wine/osu!/Songs"))
        .file(&format!("{data}/osu/game.ini"), "");
    let env = env_of(&[("HOME", &home)]);
    let found = find(&env, &fs, Os::Unix, None);
    assert_eq!(
        found.stable,
        Some(PathBuf::from(abs("/h/.local/share/osu-wine/osu!")))
    );
    assert_eq!(found.lazer, Some(PathBuf::from(format!("{data}/osu"))));
    assert_eq!(
        find(&env, &FakeFs::default(), Os::Unix, None),
        Found::default()
    );
}

#[test]
fn folders_on_windows() {
    let (local, roaming) = (abs("/local"), abs("/roaming"));
    let fs = FakeFs::default()
        .dir(&format!("{local}/osu!/Songs"))
        .file(&format!("{roaming}/osu/game.ini"), "");
    let env = env_of(&[("LOCALAPPDATA", &local), ("APPDATA", &roaming)]);
    let found = find(&env, &fs, Os::Windows, None);
    assert_eq!(found.stable, Some(PathBuf::from(local).join("osu!")));
    assert_eq!(found.lazer, Some(PathBuf::from(roaming).join("osu")));
}

#[test]
fn the_songs_folder_names_its_installation() {
    let fs = FakeFs::default()
        .dir(&abs("/local/osu!/Songs"))
        .file(&abs("/games/osu/osu!.exe"), "")
        .dir(&abs("/games/osu/Songs"))
        .dir(&abs("/maps"));
    let local = abs("/local");
    let env = env_of(&[("LOCALAPPDATA", &local)]);
    let stable = |songs: &str| find(&env, &fs, Os::Windows, Some(Path::new(songs))).stable;
    assert_eq!(
        stable(&abs("/games/osu/Songs")),
        Some(PathBuf::from(abs("/games/osu")))
    );
    assert_eq!(
        stable(&abs("/maps")),
        Some(PathBuf::from(local.clone()).join("osu!"))
    );
}

#[test]
fn lazer_storage_ini_moves_the_data() {
    let (home, custom) = (abs("/h"), abs("/big/osu"));
    let folder = abs("/h/.local/share/osu");
    let fs = FakeFs::default()
        .file(
            &format!("{folder}/storage.ini"),
            &format!("\u{feff}FullPath = {custom}\r\n"),
        )
        .file(&format!("{folder}/framework.ini"), FRAMEWORK_INI)
        .file(&format!("{custom}/game.ini"), GAME_INI);
    let found = find(&env_of(&[("HOME", &home)]), &fs, Os::Unix, None).lazer;
    assert_eq!(found, Some(PathBuf::from(&folder)));
    let import = read(Source::Lazer, Path::new(&folder), &fs, None).unwrap();
    assert_eq!(import.master_volume, Some(0.9));
    assert_eq!(import.dim, Some(0.7));

    // A custom folder without the game's file is passed over.
    let fs = FakeFs::default()
        .file(
            &format!("{folder}/storage.ini"),
            &format!("FullPath = {custom}\n"),
        )
        .file(&format!("{folder}/game.ini"), "DimLevel = 0.2\n");
    let import = read(Source::Lazer, Path::new(&folder), &fs, None).unwrap();
    assert_eq!(import.dim, Some(0.2));
}

#[test]
fn a_key_that_comes_over_leaves_its_hotkey_and_a_reserved_one_stays() {
    let mut settings = Settings::default();
    settings.hotkeys.practice = Some(Combo::plain(Input::Key(225)));
    let import = Import {
        keys: [Some(Some(225)), None, None],
        ..Import::default()
    };
    import.apply(&mut settings);
    assert_eq!(settings.hotkeys.practice, None);
    let left = KeySlot::Play(Actions::LEFT, 0);
    assert_eq!(settings.key(left), Some(Combo::plain(Input::Key(225))));

    let fs = FakeFs::default().file("/osu!/osu!.a.cfg", "keyOsuLeft = F11\nkeyOsuRight = D");
    let read = read(Source::Stable, Path::new("/osu!"), &fs, None).unwrap();
    assert_eq!(read.keys, [None, Some(Some(7)), None]);
}

#[test]
fn lazers_hitsounds_are_at_the_effects_volume() {
    let fs = FakeFs::default()
        .file("/lazer/game.ini", "DimLevel = 0.5")
        .file("/lazer/framework.ini", "VolumeEffect = 0.2");
    let read = read(Source::Lazer, Path::new("/lazer"), &fs, None).unwrap();
    assert_eq!(
        (read.hitsound_volume, read.effects_volume),
        (Some(0.2), Some(0.2))
    );
}
