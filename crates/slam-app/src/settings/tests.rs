use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use slam_audio::StreamConfig;
use slam_engine::EngineConfig;
use slam_engine::limiter::LimiterMode;
use slam_input::{MouseButton, VideoDriver, WindowMode};
use slam_osu::replay::Actions;
use slam_play::input::{Binding, Bindings, Input, MAX_BINDINGS};
use slam_play::{BackgroundSettings, FpsCorner};
use slam_ui::cursor::CursorStyle;
use slam_ui::theme::{Animations, ColourScheme};
use slam_ui::toolbar::{PinnedStyle, ToolbarStyle};
use slam_ui::volume::OverlayStyle;

use super::dirs::{Os, resolve};
use super::file::{self, LoadStatus};
use super::keys;
use super::model::{
    BreakDisplay, Combo, DrawRate, FpsScreens, Frame, HitsoundDelay, Hotkeys, InputSettings,
    KeyOverlayAnimation, KeySlot, MenuBackground, MenuSounds, Mods, PauseMenuStyle, RendererChoice,
    Settings, SkinHotkeyScope, SkinSettings, Window,
};

fn temp_dir(tag: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "slam-settings-{tag}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn defaults_match_hardcoded_values() {
    let s = Settings::default();
    assert_eq!(s.bindings(), Bindings::default());
    assert_eq!(s.frame.draw.to_limiter(144.0), EngineConfig::default().draw);
    assert_eq!(s.frame.update_hz, 1000.0);
    assert_eq!(s.audio.buffer_frames, StreamConfig::default().buffer_frames);
    assert_eq!(s.gameplay.dim, BackgroundSettings::default().dim_level);
    assert_eq!(s.hud.layout, "builtin:stable");
    assert_eq!(s.skin.name, None);
    assert_eq!(s.audio.master_volume, 1.0);
    assert_eq!(s.audio.hitsound_volume, 1.0);
    assert_eq!(s.audio.effects_volume, 1.0);
    assert!(s.audio.menu_music);
    assert_eq!(s.audio.menu_music_volume, 1.0);
}

#[test]
fn round_trip_non_default() {
    let dir = temp_dir("rt");
    let path = dir.join("sub").join("slam.toml");
    let mut s = Settings::default();
    s.paths.songs = Some(PathBuf::from("/games/osu/Songs"));
    s.skin.name = Some("My Skin".into());
    s.audio.backend = Some("pipewire".into());
    s.audio.device = Some("dev".into());
    s.audio.buffer_frames = 256;
    s.audio.master_volume = 0.5;
    s.audio.music_volume = 0.25;
    s.audio.hitsound_volume = 0.75;
    s.audio.effects_volume = 0.125;
    s.audio.menu_music = false;
    s.audio.menu_music_volume = 0.375;
    s.audio.hitsound_delay = HitsoundDelay::Stable;
    s.audio.positional_hitsounds_level = 0.65;
    s.timing.global_offset_ms = -12.5;
    s.metronome = slam_play::metronome::MetronomeConfig {
        on: true,
        volume: 0.35,
        division: 3,
        sound: slam_play::metronome::MetronomeSound::Wood,
        accent: false,
    };
    s.frame.update_hz = 2000.0;
    s.frame.draw = DrawRate::Hz(240.0);
    s.frame.menu_draw = DrawRate::Hz(60.0);
    s.frame.show_fps = true;
    s.frame.fps_corner = FpsCorner::TopLeft;
    s.frame.fps_screens = FpsScreens::Gameplay;
    s.frame.fps_mode = slam_play::FpsMode::Full;
    s.hotkeys.toggle_fps = Some(plain("F9"));
    s.gameplay.dim = 0.3;
    s.gameplay.beatmap_skins = false;
    s.gameplay.beatmap_colours = false;
    s.gameplay.beatmap_hitsounds = false;
    s.gameplay.always_play_first_combo_break = false;
    s.gameplay.disable_win_key = false;
    s.window.video_driver = VideoDriver::Wayland;
    s.window.renderer = RendererChoice::D3d11;
    s.gameplay.mouse_buttons = false;
    s.gameplay.snaking_in = true;
    s.gameplay.snaking_out = true;
    s.gameplay.hit_lighting = false;
    s.gameplay.hit_animations = false;
    s.gameplay.combo_bursts = false;
    s.gameplay.key_overlay = true;
    s.gameplay.key_overlay_animation = KeyOverlayAnimation::Lazer;
    s.gameplay.hud_animations = false;
    s.gameplay.cursor_trail = false;
    s.gameplay.cursor_ripple = true;
    s.gameplay.hold_to_confirm_ms = 0.0;
    s.gameplay.cursor_size = 0.65;
    s.gameplay.auto_cursor_size = true;
    s.general.colour_scheme = ColourScheme::Mono;
    s.general.menu_scale = 1.05;
    s.general.game_scale = 0.8;
    s.general.animations = Animations::Reduced;
    s.general.animation_speed = 1.25;
    s.general.show_hotkey_hints = false;
    s.general.menu_background = MenuBackground::Skin;
    s.gameplay.pause_menu_style = PauseMenuStyle::Stable;
    s.gameplay.rules = slam_osu::RulesProfile::Stable;
    s.gameplay.pause_menu_scale = 1.25;
    s.general.menu_cursor = CursorStyle::System;
    s.gameplay.cursor_style = CursorStyle::Slam;
    s.audio.menu_sounds = MenuSounds::Off;
    s.hud.layout = "my-hud".into();
    s.input.bindings = Bindings::new(&[
        Binding {
            input: keys::input_from_name("F").unwrap(),
            action: Actions::LEFT,
        },
        Binding {
            input: Input::Mouse(MouseButton::X1),
            action: Actions::SMOKE,
        },
    ]);
    file::save(&path, &s).unwrap();
    assert!(!dir.join("sub").join("slam.toml.tmp").exists());
    let loaded = file::load(&path);
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings, s);

    s.frame.draw = DrawRate::Unlimited;
    file::save(&path, &s).unwrap();
    assert_eq!(file::load(&path).settings.frame.draw, DrawRate::Unlimited);
}

#[test]
fn defaults_round_trip() {
    let dir = temp_dir("defaults");
    let path = dir.join("slam.toml");
    file::save(&path, &Settings::default()).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("version = 3"), "{text}");
    let loaded = file::load(&path);
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings, Settings::default());
}

#[test]
fn missing_and_empty() {
    let dir = temp_dir("empty");
    let path = dir.join("slam.toml");
    let loaded = file::load(&path);
    assert_eq!(loaded.status, LoadStatus::Missing);
    assert_eq!(loaded.settings, Settings::default());
    std::fs::write(&path, "").unwrap();
    let loaded = file::load(&path);
    assert_eq!(loaded.status, LoadStatus::Ok);
    assert_eq!(loaded.settings, Settings::default());
}

#[test]
fn load_or_create_writes_defaults_only_when_missing() {
    let dir = temp_dir("create");
    let path = dir.join("cfg").join("slam.toml");
    let loaded = file::load_or_create(&path);
    assert_eq!(loaded.status, LoadStatus::Missing);
    assert!(path.exists());
    let saved = file::load(&path);
    assert_eq!(saved.status, LoadStatus::Ok);
    let system = crate::i18n::system_language();
    assert_eq!(saved.settings.general.language.as_deref(), Some(system));
    let chosen = if system == "ru" { "zh-CN" } else { "ru" };
    let mut settings = saved.settings;
    settings.general.language = Some(chosen.to_owned());
    file::save(&path, &settings).unwrap();
    assert_eq!(
        file::load_or_create(&path)
            .settings
            .general
            .language
            .as_deref(),
        Some(chosen)
    );
}

#[test]
fn partially_broken_keeps_good_fields() {
    let loaded = file::from_toml_str(
        r#"
version = 1
[audio]
master_volume = 3.0
music_volume = 0.4
hitsound_volume = 0.6
effects_volume = 2.0
buffer_frames = "big"
[timing]
global_offset_ms = 12
[frame]
draw = "fast"
update_hz = 500
[gameplay]
dim = 0.1
"#,
    );
    assert_eq!(loaded.status, LoadStatus::Recovered);
    let s = loaded.settings;
    assert_eq!(s.audio.master_volume, 1.0);
    assert_eq!(s.audio.music_volume, 0.4);
    assert_eq!(s.audio.hitsound_volume, 0.6);
    assert_eq!(s.audio.effects_volume, 1.0);
    assert_eq!(s.audio.buffer_frames, StreamConfig::default().buffer_frames);
    assert_eq!(s.timing.global_offset_ms, 12.0);
    assert_eq!(s.frame.draw, Settings::default().frame.draw);
    assert_eq!(s.frame.update_hz, 500.0);
    assert_eq!(s.gameplay.dim, 0.1);
    for field in [
        "audio.master_volume",
        "audio.effects_volume",
        "audio.buffer_frames",
        "frame.draw",
    ] {
        assert!(
            loaded.warnings.iter().any(|w| w.starts_with(field)),
            "{field}: {:?}",
            loaded.warnings
        );
    }
}

#[test]
fn beatmap_skins_defaults_to_true_and_reads_false() {
    let missing = file::from_toml_str("[gameplay]\ndim = 0.2\n");
    assert_eq!(missing.status, LoadStatus::Ok, "{:?}", missing.warnings);
    assert!(missing.settings.gameplay.beatmap_skins);
    let off = file::from_toml_str("[gameplay]\nbeatmap_skins = false\n");
    assert_eq!(off.status, LoadStatus::Ok, "{:?}", off.warnings);
    assert!(!off.settings.gameplay.beatmap_skins);
}

#[test]
fn view_settings_default_to_no_snaking_with_lighting_and_trail() {
    let s = Settings::default();
    assert!(!s.gameplay.snaking_in);
    assert!(!s.gameplay.snaking_out);
    assert!(s.gameplay.hit_lighting);
    assert!(s.gameplay.combo_bursts);
    assert!(s.gameplay.cursor_trail);
    assert!(!s.gameplay.cursor_ripple);
    let missing = file::from_toml_str("[gameplay]\ndim = 0.2\n");
    assert_eq!(missing.status, LoadStatus::Ok, "{:?}", missing.warnings);
    assert!(!missing.settings.gameplay.snaking_in);
    assert!(!missing.settings.gameplay.snaking_out);
    assert!(missing.settings.gameplay.hit_lighting);
    assert!(missing.settings.gameplay.combo_bursts);
    assert!(missing.settings.gameplay.cursor_trail);
    assert!(!missing.settings.gameplay.cursor_ripple);
    assert!(!s.gameplay.key_overlay);
    assert!(s.gameplay.hud_animations);
    assert!(missing.settings.gameplay.hud_animations);
    assert_eq!(
        s.gameplay.key_overlay_animation,
        KeyOverlayAnimation::Stable
    );
    assert!(!missing.settings.gameplay.key_overlay);
    assert_eq!(
        missing.settings.gameplay.key_overlay_animation,
        KeyOverlayAnimation::Stable
    );
}

#[test]
fn the_key_overlay_animation_is_read_by_name() {
    let loaded = file::from_toml_str("[gameplay]\nkey_overlay_animation = \"lazer\"\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(
        loaded.settings.gameplay.key_overlay_animation,
        KeyOverlayAnimation::Lazer
    );
    let loaded = file::from_toml_str("[gameplay]\nkey_overlay_animation = \"bass\"\n");
    assert_ne!(loaded.status, LoadStatus::Ok);
    assert_eq!(
        loaded.settings.gameplay.key_overlay_animation,
        KeyOverlayAnimation::Stable
    );
}

#[test]
fn hud_layout_defaults_to_stable_and_round_trips() {
    let missing = file::from_toml_str("[gameplay]\ndim = 0.2\n");
    assert_eq!(missing.status, LoadStatus::Ok, "{:?}", missing.warnings);
    assert_eq!(missing.settings.hud.layout, "builtin:stable");
    let mut s = Settings::default();
    s.hud.layout = "my-hud".into();
    s.hud.stable_meter_scale = 1.35;
    let text = file::to_toml_string(&s).unwrap();
    assert!(text.contains("[hud]\nlayout = \"my-hud\""), "{text}");
    let loaded = file::from_toml_str(&text);
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings, s);
    let builtin = file::from_toml_str("[hud]\nlayout = \"builtin:skin\"\n");
    assert_eq!(builtin.settings.hud.layout, "builtin:skin");
    // Presets that are gone read as what plays instead (ADR-0252).
    for (old, now) in [
        ("builtin:lazer", "builtin:skin"),
        ("builtin:slam", "builtin:stable"),
    ] {
        let loaded = file::from_toml_str(&format!("[hud]\nlayout = \"{old}\"\n"));
        assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
        assert_eq!(loaded.settings.hud.layout, now);
    }
}

#[test]
fn an_invalid_hud_layout_id_falls_back_with_a_warning() {
    for bad in ["\"../x\"", "\"Has Space\"", "\"\"", "\"builtin:nope\"", "5"] {
        let loaded = file::from_toml_str(&format!("[hud]\nlayout = {bad}\n"));
        assert_eq!(loaded.status, LoadStatus::Recovered, "{bad}");
        assert_eq!(loaded.settings.hud.layout, "builtin:stable", "{bad}");
        assert!(
            loaded.warnings.iter().any(|w| w.starts_with("hud.layout")),
            "{bad}"
        );
    }
}

#[test]
fn the_old_hit_error_scale_is_read_for_migration_and_never_written() {
    let none = file::from_toml_str("[gameplay]\ndim = 0.2\n");
    assert_eq!(none.legacy_hit_error_scale, None);
    let int = file::from_toml_str("[gameplay]\nhit_error_scale = 2\n");
    assert_eq!(int.status, LoadStatus::Ok, "{:?}", int.warnings);
    assert_eq!(int.legacy_hit_error_scale, Some(2.0));
    let rounded = file::from_toml_str("[gameplay]\nhit_error_scale = 1.044\n");
    assert_eq!(rounded.legacy_hit_error_scale, Some(1.04));
    for bad in ["0.1", "5.0", "\"big\""] {
        let loaded = file::from_toml_str(&format!("[gameplay]\nhit_error_scale = {bad}\n"));
        assert_eq!(loaded.status, LoadStatus::Recovered, "{bad}");
        assert_eq!(loaded.legacy_hit_error_scale, None, "{bad}");
        assert!(
            loaded
                .warnings
                .iter()
                .any(|w| w.starts_with("gameplay.hit_error_scale")),
            "{bad}"
        );
    }
    let text = file::to_toml_string(&int.settings).unwrap();
    assert!(!text.contains("hit_error_scale"), "{text}");
}

#[test]
fn cursor_size_defaults_to_lazers_rounds_and_falls_back_out_of_range() {
    let missing = file::from_toml_str("[gameplay]\ndim = 0.2\n");
    assert_eq!(missing.status, LoadStatus::Ok, "{:?}", missing.warnings);
    assert_eq!(missing.settings.gameplay.cursor_size, 1.0);
    assert!(!missing.settings.gameplay.auto_cursor_size);
    let read = file::from_toml_str("[gameplay]\ncursor_size = 0.104\nauto_cursor_size = true\n");
    assert_eq!(read.status, LoadStatus::Ok, "{:?}", read.warnings);
    assert_eq!(read.settings.gameplay.cursor_size, 0.1);
    assert!(read.settings.gameplay.auto_cursor_size);
    assert_eq!(
        file::from_toml_str("[gameplay]\ncursor_size = 2\n")
            .settings
            .gameplay
            .cursor_size,
        2.0
    );
    for bad in ["0.05", "2.5", "\"big\""] {
        let loaded = file::from_toml_str(&format!("[gameplay]\ncursor_size = {bad}\n"));
        assert_eq!(loaded.status, LoadStatus::Recovered, "{bad}");
        assert_eq!(loaded.settings.gameplay.cursor_size, 1.0, "{bad}");
        assert!(
            loaded
                .warnings
                .iter()
                .any(|w| w.starts_with("gameplay.cursor_size")),
            "{bad}"
        );
    }
}

#[test]
fn positional_hitsounds_level_defaults_to_lazers_rounds_and_falls_back_out_of_range() {
    let missing = file::from_toml_str("[audio]\nmaster_volume = 1.0\n");
    assert_eq!(missing.status, LoadStatus::Ok, "{:?}", missing.warnings);
    assert_eq!(missing.settings.audio.positional_hitsounds_level, 0.2);
    let read = file::from_toml_str("[audio]\npositional_hitsounds_level = 0.504\n");
    assert_eq!(read.status, LoadStatus::Ok, "{:?}", read.warnings);
    assert_eq!(read.settings.audio.positional_hitsounds_level, 0.5);
    for (ok, want) in [("0", 0.0), ("1", 1.0)] {
        let loaded = file::from_toml_str(&format!("[audio]\npositional_hitsounds_level = {ok}\n"));
        assert_eq!(loaded.settings.audio.positional_hitsounds_level, want);
    }
    for bad in ["-0.1", "1.5", "\"loud\""] {
        let loaded = file::from_toml_str(&format!("[audio]\npositional_hitsounds_level = {bad}\n"));
        assert_eq!(loaded.status, LoadStatus::Recovered, "{bad}");
        assert_eq!(
            loaded.settings.audio.positional_hitsounds_level, 0.2,
            "{bad}"
        );
        assert!(
            loaded
                .warnings
                .iter()
                .any(|w| w.starts_with("audio.positional_hitsounds_level")),
            "{bad}"
        );
    }
}

#[test]
fn draw_rate_forms() {
    let hz = file::from_toml_str("[frame]\ndraw = 240.0\n");
    assert_eq!(hz.settings.frame.draw, DrawRate::Hz(240.0));
    assert_eq!(
        hz.settings.frame.draw.to_limiter(144.0),
        LimiterMode::Hz(240.0)
    );
    let int = file::from_toml_str("[frame]\ndraw = 144\n");
    assert_eq!(int.settings.frame.draw, DrawRate::Hz(144.0));
    let un = file::from_toml_str("[frame]\ndraw = \"Unlimited\"\n");
    assert_eq!(un.settings.frame.draw, DrawRate::Unlimited);
    assert_eq!(
        un.settings.frame.draw.to_limiter(144.0),
        LimiterMode::Unlimited
    );
    let bad = file::from_toml_str("[frame]\ndraw = 1e9\n");
    assert_eq!(bad.status, LoadStatus::Recovered);
    let times = file::from_toml_str("[frame]\ndraw = \"8x\"\n");
    assert_eq!(times.settings.frame.draw, DrawRate::Refresh(8));
    for odd in ["3x", "x", "-2x", "fast"] {
        let odd = file::from_toml_str(&format!("[frame]\ndraw = \"{odd}\"\n"));
        assert_eq!(odd.status, LoadStatus::Recovered);
        assert_eq!(odd.settings.frame.draw, Settings::default().frame.draw);
    }
}

#[test]
fn vrr_stays_a_little_under_the_refresh_rate() {
    for (refresh, hz) in [
        (74.973, 72.973),
        (180.0, 177.3),
        (360.0, 354.6),
        (30.0, 28.0),
        (0.0, 58.0),
    ] {
        let LimiterMode::Synced(vrr) = DrawRate::Vrr.to_limiter(refresh) else {
            panic!("frames are shown with vertical sync");
        };
        assert!((vrr - hz).abs() < 1e-6, "{refresh} Hz gives {vrr}");
    }
    for name in ["vrr", "VRR"] {
        let file = file::from_toml_str(&format!("[frame]\ndraw = \"{name}\"\n"));
        assert_eq!(file.settings.frame.draw, DrawRate::Vrr);
    }
}

#[test]
fn a_multiple_of_the_refresh_rate_persists() {
    let dir = temp_dir("refresh-rates");
    let path = dir.join("slam.toml");
    let mut s = Settings::default();
    s.frame.draw = DrawRate::Refresh(4);
    s.frame.menu_draw = DrawRate::Vrr;
    file::save(&path, &s).unwrap();
    let loaded = file::load(&path);
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.frame, s.frame);
}

#[test]
fn custom_rates_that_are_no_preset_persist() {
    let dir = temp_dir("custom-rates");
    let path = dir.join("slam.toml");
    let mut s = Settings::default();
    s.frame.update_hz = 1234.0;
    s.frame.draw = DrawRate::Hz(750.0);
    s.frame.menu_draw = DrawRate::Hz(97.0);
    file::save(&path, &s).unwrap();
    let loaded = file::load(&path);
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.frame.update_hz, 1234.0);
    assert_eq!(loaded.settings.frame.draw, DrawRate::Hz(750.0));
    assert_eq!(loaded.settings.frame.menu_draw, DrawRate::Hz(97.0));
    // The update rate has no unlimited, and out of range values are recovered.
    let bad = file::from_toml_str("[frame]\nupdate_hz = 9000.0\nmenu_draw = 0\n");
    assert_eq!(bad.status, LoadStatus::Recovered);
    assert_eq!(
        bad.settings.frame.update_hz,
        Settings::default().frame.update_hz
    );
    assert_eq!(
        bad.settings.frame.menu_draw,
        Settings::default().frame.menu_draw
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn menu_draw_missing_defaults_and_round_trips() {
    let missing = file::from_toml_str("[frame]\ndraw = 240.0\n");
    assert_eq!(missing.status, LoadStatus::Ok, "{:?}", missing.warnings);
    assert_eq!(missing.settings.frame.menu_draw, Frame::default().draw);
    let set = file::from_toml_str("[frame]\nmenu_draw = \"unlimited\"\n");
    assert_eq!(set.settings.frame.menu_draw, DrawRate::Unlimited);
    let mut s = Settings::default();
    s.frame.menu_draw = DrawRate::Hz(144.0);
    let text = file::to_toml_string(&s).unwrap();
    assert!(text.contains("menu_draw = 144.0"), "{text}");
    assert_eq!(file::from_toml_str(&text).settings, s);
}

#[test]
fn menu_draw_invalid_falls_back_with_a_warning() {
    let bad = file::from_toml_str("[frame]\nmenu_draw = 1e9\n");
    assert_eq!(bad.status, LoadStatus::Recovered);
    assert_eq!(bad.settings.frame.menu_draw, Frame::default().menu_draw);
    assert!(
        bad.warnings
            .iter()
            .any(|w| w.starts_with("frame.menu_draw"))
    );
}

#[test]
fn garbage_is_broken_and_untouched() {
    let dir = temp_dir("garbage");
    let path = dir.join("slam.toml");
    std::fs::write(&path, "this is = = not toml [[[").unwrap();
    let loaded = file::load_or_create(&path);
    assert_eq!(loaded.status, LoadStatus::Broken);
    assert_eq!(loaded.settings, Settings::default());
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "this is = = not toml [[["
    );
}

#[test]
fn recovered_file_is_not_overwritten() {
    let dir = temp_dir("recovered");
    let path = dir.join("slam.toml");
    let text = "[audio]\nmaster_volume = 9\n";
    std::fs::write(&path, text).unwrap();
    assert_eq!(file::load_or_create(&path).status, LoadStatus::Recovered);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
}

#[test]
fn gamma_reads_within_its_range() {
    assert_eq!(Settings::default().gameplay.gamma, 1.0);
    let loaded = file::from_toml_str("[gameplay]\ngamma = 1.5\n");
    assert_eq!(loaded.settings.gameplay.gamma, 1.5);
    // Past the usual range: only with the extended gamma on (ADR-0249).
    let loaded = file::from_toml_str("[gameplay]\ngamma = 7.0\n");
    assert_eq!(
        loaded.settings.gameplay.gamma, 2.0,
        "held to the usual range"
    );
    let loaded = file::from_toml_str("[gameplay]\ngamma = 7.0\nextended_gamma = true\n");
    assert_eq!(loaded.settings.gameplay.gamma, 7.0);
    assert!(loaded.settings.gameplay.extended_gamma);
    let loaded = file::from_toml_str("[gameplay]\ngamma = 12.0\nextended_gamma = true\n");
    assert_eq!(
        loaded.settings.gameplay.gamma, 1.0,
        "out of range: the default"
    );
    assert!(
        loaded
            .warnings
            .iter()
            .any(|w| w.starts_with("gameplay.gamma"))
    );
}

#[test]
fn future_version_and_unknown_keys() {
    let loaded = file::from_toml_str(
        "version = 99\n[gameplay]\ndim = 0.2\nbogus = 1\n[extra]\nx = 1\ntop = 2\n",
    );
    assert_eq!(loaded.status, LoadStatus::Recovered);
    assert_eq!(loaded.settings.gameplay.dim, 0.2);
    for needle in ["version", "gameplay.bogus", "extra"] {
        assert!(
            loaded.warnings.iter().any(|w| w.starts_with(needle)),
            "{needle}: {:?}",
            loaded.warnings
        );
    }
}

#[test]
fn an_empty_skin_name_is_the_default_skin() {
    let loaded = file::from_toml_str("[skin]\nname = \"\"\n");
    assert_eq!(loaded.status, LoadStatus::Ok);
    assert_eq!(loaded.settings.skin.name, None);
    let loaded = file::from_toml_str("[skin]\nname = \"Cool\"\n");
    assert_eq!(loaded.settings.skin.name.as_deref(), Some("Cool"));
}

#[test]
fn bad_skin_values_warn_and_unknown_skin_keys_are_reported() {
    let loaded = file::from_toml_str("[skin]\nname = 5\nbogus = 1\n");
    assert_eq!(loaded.status, LoadStatus::Recovered);
    assert_eq!(loaded.settings.skin.name, None);
    for needle in ["skin.name", "skin.bogus"] {
        assert!(
            loaded.warnings.iter().any(|w| w.starts_with(needle)),
            "{needle}: {:?}",
            loaded.warnings
        );
    }
}

#[test]
fn bad_bindings_are_skipped() {
    let loaded = file::from_toml_str(
        r#"
[[input.bindings]]
input = "Q"
action = "left"
[[input.bindings]]
input = "Nope"
action = "left"
[[input.bindings]]
input = "W"
action = "jump"
[[input.bindings]]
input = "mouseleft"
action = "RIGHT"
"#,
    );
    assert_eq!(loaded.status, LoadStatus::Recovered);
    let expected = Bindings::new(&[
        Binding {
            input: Input::Key(20),
            action: Actions::LEFT,
        },
        Binding {
            input: Input::Mouse(MouseButton::Left),
            action: Actions::RIGHT,
        },
    ]);
    assert_eq!(loaded.settings.bindings(), expected);
    assert_eq!(loaded.warnings.len(), 2);

    let all_bad = file::from_toml_str("[[input.bindings]]\ninput = \"Nope\"\naction = \"left\"\n");
    assert_eq!(all_bad.settings.bindings(), Bindings::default());
}

#[test]
fn too_many_bindings_are_dropped() {
    let text: String = (0..MAX_BINDINGS + 3)
        .map(|i| {
            format!(
                "[[input.bindings]]\ninput = \"Scancode{}\"\naction = \"left\"\n",
                100 + i
            )
        })
        .collect();
    let loaded = file::from_toml_str(&text);
    assert_eq!(loaded.status, LoadStatus::Recovered);
    assert_eq!(loaded.settings.bindings().as_slice().len(), MAX_BINDINGS);
    assert_eq!(
        loaded.settings.bindings().as_slice()[0].input,
        Input::Key(100)
    );
}

fn key(name: &str) -> Input {
    keys::input_from_name(name).unwrap()
}

fn plain(name: &str) -> Combo {
    Combo::plain(key(name))
}

#[test]
fn default_slots_follow_lazer() {
    let input = InputSettings::default();
    assert_eq!(input.slot(Actions::LEFT, 0), Some(key("Z")));
    assert_eq!(
        input.slot(Actions::LEFT, 1),
        Some(Input::Mouse(MouseButton::Left))
    );
    assert_eq!(input.slot(Actions::RIGHT, 0), Some(key("X")));
    assert_eq!(
        input.slot(Actions::RIGHT, 1),
        Some(Input::Mouse(MouseButton::Right))
    );
    assert_eq!(input.slot(Actions::SMOKE, 0), Some(key("C")));
    assert_eq!(input.slot(Actions::SMOKE, 1), None);
}

#[test]
fn binding_a_slot_replaces_its_input_or_appends() {
    let mut input = InputSettings::default();
    assert!(input.bind(Actions::LEFT, 0, key("A")));
    assert_eq!(input.slot(Actions::LEFT, 0), Some(key("A")));
    assert_eq!(
        input.slot(Actions::LEFT, 1),
        Some(Input::Mouse(MouseButton::Left))
    );

    assert!(input.bind(Actions::SMOKE, 1, key("V")));
    assert_eq!(input.slot(Actions::SMOKE, 1), Some(key("V")));
    assert_eq!(input.bindings.as_slice().len(), 6);
}

#[test]
fn conflicts_name_the_other_slot() {
    let input = InputSettings::default();
    assert_eq!(
        input.conflict(Actions::LEFT, 0, key("X")),
        Some((Actions::RIGHT, 0))
    );
    assert_eq!(
        input.conflict(Actions::SMOKE, 1, Input::Mouse(MouseButton::Left)),
        Some((Actions::LEFT, 1))
    );
    assert_eq!(input.conflict(Actions::LEFT, 0, key("Z")), None);
    assert_eq!(input.conflict(Actions::LEFT, 0, key("Q")), None);
}

#[test]
fn binding_a_taken_input_moves_it() {
    let mut input = InputSettings::default();
    assert!(input.bind(Actions::LEFT, 0, key("X")));
    assert_eq!(input.slot(Actions::LEFT, 0), Some(key("X")));
    assert_eq!(
        input.slot(Actions::RIGHT, 0),
        Some(Input::Mouse(MouseButton::Right))
    );
    assert_eq!(input.slot(Actions::RIGHT, 1), None);
    assert_eq!(input.bindings.actions_of(key("X")), Actions::LEFT);
}

#[test]
fn clearing_moves_later_bindings_up() {
    let mut input = InputSettings::default();
    input.clear(Actions::LEFT, 0);
    assert_eq!(
        input.slot(Actions::LEFT, 0),
        Some(Input::Mouse(MouseButton::Left))
    );
    assert_eq!(input.slot(Actions::LEFT, 1), None);
    input.clear(Actions::SMOKE, 1);
    assert_eq!(input.bindings.as_slice().len(), 4);

    input.reset();
    assert_eq!(input, InputSettings::default());
}

#[test]
fn a_full_list_takes_no_new_slot() {
    let mut input = InputSettings::default();
    for i in input.bindings.as_slice().len()..MAX_BINDINGS {
        assert!(input.bind(Actions::SMOKE, i, Input::Key(100 + i as u16)));
    }
    assert!(!input.bind(Actions::RIGHT, 2, key("Q")));
    assert!(input.bind(Actions::RIGHT, 0, key("Q")));
}

#[test]
fn key_names_round_trip() {
    let mut codes: Vec<u16> = (4..=69).collect();
    codes.extend([79, 80, 81, 82, 224, 225, 226, 228, 229, 230, 100, 500]);
    for code in codes {
        let name = keys::key_name(code);
        assert_eq!(keys::key_from_name(&name), Some(code), "{name}");
        assert_eq!(
            keys::key_from_name(&name.to_lowercase()),
            Some(code),
            "{name}"
        );
        assert_eq!(
            keys::key_from_name(&name.to_uppercase()),
            Some(code),
            "{name}"
        );
    }
    for button in [
        MouseButton::Left,
        MouseButton::Middle,
        MouseButton::Right,
        MouseButton::X1,
        MouseButton::X2,
    ] {
        let name = keys::input_name(Input::Mouse(button));
        assert_eq!(
            keys::input_from_name(&name.to_lowercase()),
            Some(Input::Mouse(button))
        );
    }
    assert_eq!(keys::key_name(29), "Z");
    assert_eq!(keys::key_name(39), "0");
    assert_eq!(keys::key_name(58), "F1");
    assert_eq!(keys::key_name(69), "F12");
    assert_eq!(keys::key_name(500), "Scancode500");
    assert_eq!(keys::key_from_name("F13"), None);
    assert_eq!(keys::key_from_name("F+1"), None);
    assert_eq!(keys::key_from_name(""), None);
}

fn env_of<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
    move |name| {
        pairs
            .iter()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| OsString::from(*v))
    }
}

/// `path` made absolute on this platform: Windows needs a drive.
fn abs(path: &str) -> String {
    if cfg!(windows) {
        format!("C:{path}")
    } else {
        path.to_owned()
    }
}

#[test]
fn dirs_linux() {
    let none = |_: &Path| false;
    let d = resolve(&env_of(&[("HOME", &abs("/home/u"))]), None, &none, Os::Unix).unwrap();
    assert_eq!(d.config, Path::new(&abs("/home/u/.config/slam")));
    assert_eq!(d.data, Path::new(&abs("/home/u/.local/share/slam")));
    assert!(!d.portable);

    let d = resolve(
        &env_of(&[
            ("HOME", &abs("/home/u")),
            ("XDG_CONFIG_HOME", &abs("/c")),
            ("XDG_DATA_HOME", &abs("/d")),
        ]),
        None,
        &none,
        Os::Unix,
    )
    .unwrap();
    assert_eq!(d.config, Path::new(&abs("/c/slam")));
    assert_eq!(d.data, Path::new(&abs("/d/slam")));
    assert_eq!(d.settings_file(), Path::new(&abs("/c/slam/slam.toml")));

    let d = resolve(
        &env_of(&[
            ("HOME", &abs("/home/u")),
            ("XDG_CONFIG_HOME", ""),
            ("XDG_DATA_HOME", "rel/path"),
        ]),
        None,
        &none,
        Os::Unix,
    )
    .unwrap();
    assert_eq!(d.config, Path::new(&abs("/home/u/.config/slam")));
    assert_eq!(d.data, Path::new(&abs("/home/u/.local/share/slam")));

    let d = resolve(
        &env_of(&[
            ("XDG_CONFIG_HOME", &abs("/c")),
            ("XDG_DATA_HOME", &abs("/d")),
        ]),
        None,
        &none,
        Os::Unix,
    )
    .unwrap();
    assert_eq!(d.config, Path::new(&abs("/c/slam")));
    assert!(resolve(&env_of(&[]), None, &none, Os::Unix).is_none());
    assert!(resolve(&env_of(&[("HOME", "relative")]), None, &none, Os::Unix).is_none());
}

#[test]
fn dirs_windows_and_portable() {
    let none = |_: &Path| false;
    let d = resolve(
        &env_of(&[("APPDATA", "C:\\Users\\u\\AppData\\Roaming")]),
        None,
        &none,
        Os::Windows,
    )
    .unwrap();
    assert_eq!(
        d.config,
        Path::new("C:\\Users\\u\\AppData\\Roaming").join("SLAM")
    );
    assert_eq!(d.config, d.data);
    assert!(resolve(&env_of(&[]), None, &none, Os::Windows).is_none());

    let exe = Path::new("/opt/slam");
    let marker = |p: &Path| p == Path::new("/opt/slam/portable");
    let d = resolve(
        &env_of(&[("HOME", "/home/u")]),
        Some(exe),
        &marker,
        Os::Unix,
    )
    .unwrap();
    assert!(d.portable);
    assert_eq!(d.config, exe);
    assert_eq!(d.data, exe);
    let d = resolve(&env_of(&[]), Some(exe), &marker, Os::Windows).unwrap();
    assert!(d.portable);
    let d = resolve(&env_of(&[("HOME", &abs("/h"))]), Some(exe), &none, Os::Unix).unwrap();
    assert!(!d.portable);
}

mod saver_tests {
    use super::*;
    use crate::settings::saver;

    #[test]
    fn write_keeps_the_files_songs_folder() {
        let dir = temp_dir("saver-paths");
        let path = dir.join("slam.toml");
        let mut on_disk = Settings::default();
        on_disk.paths.songs = Some(PathBuf::from("/from/file"));
        file::save(&path, &on_disk).unwrap();

        let mut edited = Settings::default();
        edited.paths.songs = Some(PathBuf::from("/from/flag"));
        edited.audio.master_volume = 0.3;
        saver::write(&path, edited).unwrap();

        let loaded = file::load(&path).settings;
        assert_eq!(loaded.paths.songs, Some(PathBuf::from("/from/file")));
        assert_eq!(loaded.audio.master_volume, 0.3);
    }

    #[test]
    fn write_creates_a_missing_file_and_spares_a_broken_one() {
        let dir = temp_dir("saver-broken");
        let path = dir.join("slam.toml");
        saver::write(&path, Settings::default()).unwrap();
        assert_eq!(file::load(&path).status, LoadStatus::Ok);

        std::fs::write(&path, "= = broken [[[").unwrap();
        assert!(saver::write(&path, Settings::default()).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "= = broken [[[");
    }

    #[test]
    fn write_songs_changes_only_the_songs_folder() {
        let dir = temp_dir("saver-songs");
        let path = dir.join("slam.toml");
        let mut on_disk = Settings::default();
        on_disk.audio.master_volume = 0.4;
        file::save(&path, &on_disk).unwrap();

        saver::write_songs(&path, Path::new("/picked/Songs")).unwrap();
        let loaded = file::load(&path).settings;
        assert_eq!(loaded.paths.songs, Some(PathBuf::from("/picked/Songs")));
        assert_eq!(loaded.audio.master_volume, 0.4);

        // The saver keeps it afterwards.
        saver::write(&path, Settings::default()).unwrap();
        let loaded = file::load(&path).settings;
        assert_eq!(loaded.paths.songs, Some(PathBuf::from("/picked/Songs")));

        std::fs::write(&path, "= = broken [[[").unwrap();
        assert!(saver::write_songs(&path, Path::new("/x")).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "= = broken [[[");
    }

    #[test]
    fn the_thread_writes_what_was_queued_before_it_finished() {
        let dir = temp_dir("saver-thread");
        let path = dir.join("slam.toml");
        let (mut link, thread) = saver::spawn(path.clone()).unwrap();
        for volume in [0.1, 0.2, 0.7] {
            let mut s = Settings::default();
            s.audio.master_volume = volume;
            assert!(link.request(Box::new(s)).is_ok());
        }
        thread.finish();
        assert_eq!(file::load(&path).settings.audio.master_volume, 0.7);
    }
}

#[test]
fn the_fps_counter_defaults_follow_lazer() {
    let s = Settings::default();
    assert!(!s.frame.show_fps);
    assert_eq!(s.frame.fps_corner, FpsCorner::BottomRight);
    assert_eq!(s.frame.fps_screens, FpsScreens::Everywhere);
    assert_eq!(s.hotkeys.toggle_fps, None);
}

#[test]
fn the_fps_mode_defaults_to_lazers_counter_and_is_read_by_name() {
    use slam_play::FpsMode;
    assert_eq!(Settings::default().frame.fps_mode, FpsMode::Update);
    for mode in FpsMode::ALL {
        let loaded = file::from_toml_str(&format!("[frame]\nfps_mode = \"{}\"\n", mode.name()));
        assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
        assert_eq!(loaded.settings.frame.fps_mode, mode);
    }
    // An unknown name or a wrong type falls back to the default, with a warning.
    for bad in ["\"huge\"", "3"] {
        let loaded = file::from_toml_str(&format!("[frame]\nfps_mode = {bad}\n"));
        assert_eq!(loaded.status, LoadStatus::Recovered, "{bad}");
        assert_eq!(loaded.warnings.len(), 1, "{:?}", loaded.warnings);
        assert_eq!(loaded.settings.frame.fps_mode, FpsMode::Update);
    }
    // Written by name, and read back.
    let mut s = Settings::default();
    s.frame.fps_mode = FpsMode::Draw;
    let text = file::to_toml_string(&s).unwrap();
    assert!(text.contains("fps_mode = \"draw\""), "{text}");
}

#[test]
fn fps_counter_values_are_read_by_name() {
    let loaded = file::from_toml_str(
        "[frame]\nfps_corner = \"top_right\"\nfps_screens = \"menus\"\n\
         [hotkeys]\ntoggle_fps = \"f9\"\n",
    );
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.frame.fps_corner, FpsCorner::TopRight);
    assert_eq!(loaded.settings.frame.fps_screens, FpsScreens::Menus);
    assert_eq!(loaded.settings.hotkeys.toggle_fps, Some(plain("F9")));

    let loaded = file::from_toml_str(
        "[frame]\nfps_corner = \"middle\"\nfps_screens = 3\n[hotkeys]\ntoggle_fps = \"Nope\"\n",
    );
    assert_eq!(loaded.status, LoadStatus::Recovered);
    assert_eq!(loaded.warnings.len(), 3, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.frame, Frame::default());
    assert_eq!(loaded.settings.hotkeys.toggle_fps, None);
}

#[test]
fn the_hitsound_delay_is_read_by_name() {
    assert_eq!(
        Settings::default().audio.hitsound_delay,
        HitsoundDelay::None
    );
    let loaded = file::from_toml_str("[audio]\nhitsound_delay = \"stable\"\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.audio.hitsound_delay, HitsoundDelay::Stable);

    let loaded = file::from_toml_str("[audio]\nhitsound_delay = \"bass\"\n");
    assert_eq!(loaded.status, LoadStatus::Recovered);
    assert_eq!(loaded.warnings.len(), 1, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.audio.hitsound_delay, HitsoundDelay::None);
}

#[test]
fn a_hotkey_on_a_gameplay_key_is_dropped() {
    let loaded = file::from_toml_str("[hotkeys]\ntoggle_fps = \"Z\"\n");
    assert_eq!(loaded.status, LoadStatus::Recovered);
    assert_eq!(loaded.settings.hotkeys.toggle_fps, None);
}

#[test]
fn hotkeys_and_gameplay_keys_conflict_both_ways() {
    let mut s = Settings::default();
    let fps = KeySlot::ToggleFps;
    assert_eq!(
        s.key_conflict(fps, Combo::plain(Input::Mouse(MouseButton::Right))),
        Some(KeySlot::Play(Actions::RIGHT, 1))
    );
    assert_eq!(s.key_conflict(fps, plain("F9")), None);
    assert!(s.bind_key(fps, plain("F9")));
    assert_eq!(s.key(fps), Some(plain("F9")));
    assert_eq!(
        s.key_conflict(KeySlot::Play(Actions::SMOKE, 1), plain("F9")),
        Some(fps)
    );
    // Taking the hotkey's input for gameplay unbinds the hotkey, and the other way round.
    assert!(s.bind_key(KeySlot::Play(Actions::SMOKE, 1), plain("F9")));
    assert_eq!(s.key(fps), None);
    assert!(s.bind_key(fps, plain("Z")));
    assert_eq!(s.key(fps), Some(plain("Z")));
    assert_eq!(
        s.input.slot(Actions::LEFT, 0),
        Some(Input::Mouse(MouseButton::Left))
    );
    assert!(
        !s.input
            .bindings
            .as_slice()
            .iter()
            .any(|b| b.input == key("Z"))
    );

    s.clear_key(fps);
    assert_eq!(s.key(fps), None);
    s.bind_key(fps, plain("F9"));
    s.reset_keys();
    assert_eq!(s.key(fps), None);
    assert_eq!(s.bindings(), Bindings::default());
}

#[test]
fn a_hotkey_cannot_take_menu_or_gameplay_screen_keys() {
    let fps = KeySlot::ToggleFps;
    for name in [
        "Space", "Escape", "Enter", "Up", "Left", "Tab", "=", "-", "`", "F1", "F10",
    ] {
        assert!(!Settings::key_allowed(fps, plain(name)), "{name}");
    }
    for button in [
        MouseButton::Left,
        MouseButton::Right,
        MouseButton::Middle,
        MouseButton::X1,
        MouseButton::X2,
    ] {
        assert!(
            !Settings::key_allowed(fps, Combo::plain(Input::Mouse(button))),
            "{button:?}"
        );
    }
    assert!(Settings::key_allowed(fps, plain("F9")));
    assert!(Settings::key_allowed(fps, plain("Q")));
    // F11 cycles the window mode (ADR-0070): no slot takes it.
    assert!(!Settings::key_allowed(fps, plain("F11")));
    assert!(!Settings::key_allowed(
        KeySlot::Play(Actions::LEFT, 0),
        plain("F11")
    ));
    // Gameplay slots take anything else, as before.
    assert!(Settings::key_allowed(
        KeySlot::Play(Actions::LEFT, 0),
        Combo::plain(Input::Mouse(MouseButton::Left))
    ));

    let loaded = file::from_toml_str("[hotkeys]\ntoggle_fps = \"Space\"\n");
    assert_eq!(loaded.status, LoadStatus::Recovered);
    assert_eq!(loaded.settings.hotkeys.toggle_fps, None);
}

#[test]
fn mouse_defaults_follow_the_platform() {
    let input = InputSettings::default();
    assert_eq!(input.high_precision_mouse, cfg!(target_os = "windows"));
    assert_eq!(input.sensitivity, 1.0);
    let loaded = file::from_toml_str("[input]\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.input, input);
}

#[test]
fn mouse_settings_parse() {
    let loaded = file::from_toml_str("[input]\nhigh_precision_mouse = true\nsensitivity = 2.25\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert!(loaded.settings.input.high_precision_mouse);
    assert_eq!(loaded.settings.input.sensitivity, 2.25);
    let int = file::from_toml_str("[input]\nsensitivity = 3\n");
    assert_eq!(int.settings.input.sensitivity, 3.0);
}

#[test]
fn sensitivity_is_clamped_and_rounded_on_load() {
    let rounded = file::from_toml_str("[input]\nsensitivity = 1.234\n");
    assert_eq!(rounded.status, LoadStatus::Ok);
    assert_eq!(rounded.settings.input.sensitivity, 1.23);
    for (text, want) in [("0.0", 0.1), ("-4", 0.1), ("50", 10.0), ("10.004", 10.0)] {
        let loaded = file::from_toml_str(&format!("[input]\nsensitivity = {text}\n"));
        assert_eq!(loaded.settings.input.sensitivity, want, "{text}");
    }
    let clamped = file::from_toml_str("[input]\nsensitivity = 50\n");
    assert!(
        clamped
            .warnings
            .iter()
            .any(|w| w.starts_with("input.sensitivity")),
    );
}

#[test]
fn invalid_mouse_values_fall_back_with_a_warning() {
    let loaded =
        file::from_toml_str("[input]\nhigh_precision_mouse = \"yes\"\nsensitivity = \"fast\"\n");
    assert_eq!(loaded.status, LoadStatus::Recovered);
    assert_eq!(loaded.settings.input, InputSettings::default());
    assert_eq!(loaded.warnings.len(), 2, "{:?}", loaded.warnings);
}

#[test]
fn mouse_settings_round_trip_next_to_the_bindings() {
    let mut s = Settings::default();
    s.input.high_precision_mouse = !s.input.high_precision_mouse;
    s.input.sensitivity = 1.5;
    assert!(s.input.mouse_side_buttons, "on by default");
    s.input.mouse_side_buttons = false;
    let text = file::to_toml_string(&s).unwrap();
    assert!(text.contains("sensitivity = 1.5"), "{text}");
    assert!(text.contains("high_precision_mouse"), "{text}");
    assert!(text.contains("mouse_side_buttons = false"), "{text}");
    let loaded = file::from_toml_str(&text);
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings, s);
}

#[test]
fn window_defaults_are_lazer_first_start() {
    let window = Settings::default().window;
    let mode = if cfg!(target_os = "macos") {
        WindowMode::Borderless
    } else {
        WindowMode::Fullscreen
    };
    assert_eq!(window.mode, mode);
    assert_eq!(window.fullscreen_size, None);
    assert_eq!(window.windowed_size, [1366, 768]);
    assert_eq!(window.display, 0);
    assert_eq!(window.windowed_position, [0.5, 0.5]);
    assert!(window.minimise_on_focus_loss);
    assert_eq!(window.video_driver, VideoDriver::Auto);
    let renderer = if cfg!(windows) {
        RendererChoice::D3d11
    } else {
        RendererChoice::OpenGl
    };
    assert_eq!(window.renderer, renderer);
}

#[test]
fn a_saved_opengl_gives_way_to_the_new_default_once() {
    let table = |text: &str| text.parse::<toml::Table>().unwrap();
    let mut old = table("[window]\nrenderer = \"opengl\"\ndisplay = 1\n");
    file::forget_opengl(&mut old);
    assert_eq!(old, table("[window]\ndisplay = 1\n"));
    let chosen = table("[window]\nrenderer = \"d3d11\"\n");
    let mut kept = chosen.clone();
    file::forget_opengl(&mut kept);
    assert_eq!(kept, chosen);
    // Before version 3 on Windows only; what is chosen after that stays everywhere.
    let load = |version: u32| {
        let text = format!("version = {version}\n[window]\nrenderer = \"opengl\"\n");
        file::from_toml_str(&text).settings.window.renderer
    };
    assert_eq!(load(2), RendererChoice::default());
    assert_eq!(load(3), RendererChoice::OpenGl);
}

#[test]
fn video_driver_is_read_and_an_invalid_one_falls_back_to_auto() {
    for (name, driver) in [
        ("auto", VideoDriver::Auto),
        ("wayland", VideoDriver::Wayland),
        ("x11", VideoDriver::X11),
    ] {
        let loaded = file::from_toml_str(&format!("[window]\nvideo_driver = \"{name}\"\n"));
        assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
        assert_eq!(loaded.settings.window.video_driver, driver);
        let text = file::to_toml_string(&loaded.settings).unwrap();
        assert!(
            text.contains(&format!("video_driver = \"{name}\"")),
            "{text}"
        );
    }
    let loaded = file::from_toml_str("[window]\nvideo_driver = \"mir\"\n");
    assert_eq!(loaded.status, LoadStatus::Recovered);
    assert_eq!(loaded.settings.window.video_driver, VideoDriver::Auto);
    assert!(
        loaded
            .warnings
            .iter()
            .any(|w| w.contains("window.video_driver"))
    );
}

#[test]
fn renderer_is_read_and_an_invalid_one_falls_back_to_the_default() {
    for (name, renderer) in [
        ("opengl", RendererChoice::OpenGl),
        ("d3d11", RendererChoice::D3d11),
    ] {
        let loaded =
            file::from_toml_str(&format!("version = 3\n[window]\nrenderer = \"{name}\"\n"));
        assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
        assert_eq!(loaded.settings.window.renderer, renderer);
        let text = file::to_toml_string(&loaded.settings).unwrap();
        assert!(text.contains(&format!("renderer = \"{name}\"")), "{text}");
    }
    for name in ["vulkan", "auto"] {
        let loaded =
            file::from_toml_str(&format!("version = 3\n[window]\nrenderer = \"{name}\"\n"));
        assert_eq!(loaded.status, LoadStatus::Recovered);
        assert_eq!(loaded.settings.window.renderer, RendererChoice::default());
        assert!(
            loaded
                .warnings
                .iter()
                .any(|w| w.contains("window.renderer"))
        );
    }
}

#[test]
fn the_renderer_choice_maps_to_a_backend() {
    use crate::backend::Renderer;
    assert_eq!(RendererChoice::OpenGl.to_backend(), Renderer::PreferOpenGl);
    assert_eq!(RendererChoice::D3d11.to_backend(), Renderer::Auto);
}

#[test]
fn window_section_is_read_and_written() {
    let loaded = file::from_toml_str(
        "[window]\nmode = \"borderless\"\nfullscreen_size = \"1920x1080\"\n\
         windowed_size = \"1280x720\"\ndisplay = 1\nwindowed_position = [0.3, -0.5]\n\
         minimise_on_focus_loss = false\n",
    );
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    let window = loaded.settings.window;
    assert_eq!(
        window,
        Window {
            mode: WindowMode::Borderless,
            fullscreen_size: Some([1920, 1080]),
            windowed_size: [1280, 720],
            display: 1,
            windowed_position: [0.3, -0.5],
            minimise_on_focus_loss: false,
            video_driver: VideoDriver::Auto,
            renderer: RendererChoice::default(),
        }
    );
    let text = file::to_toml_string(&loaded.settings).unwrap();
    assert!(text.contains("[window]\nmode = \"borderless\"\nfullscreen_size = \"1920x1080\"\nwindowed_size = \"1280x720\"\ndisplay = 1\nwindowed_position = [0.3, -0.5]\nminimise_on_focus_loss = false\nvideo_driver = \"auto\"\n"), "{text}");
    assert_eq!(file::from_toml_str(&text).settings.window, window);

    let native = file::to_toml_string(&Settings::default()).unwrap();
    assert!(native.contains("fullscreen_size = \"native\""), "{native}");
    let back = file::from_toml_str(&native);
    assert_eq!(back.settings.window.fullscreen_size, None);
}

#[test]
fn invalid_window_values_fall_back_with_a_warning() {
    for (line, key) in [
        ("mode = \"maximised\"", "window.mode"),
        ("fullscreen_size = \"huge\"", "window.fullscreen_size"),
        ("fullscreen_size = \"300x200\"", "window.fullscreen_size"),
        ("fullscreen_size = \"20000x1080\"", "window.fullscreen_size"),
        ("windowed_size = \"639x480\"", "window.windowed_size"),
        ("windowed_size = \"1280\"", "window.windowed_size"),
        ("display = 64", "window.display"),
        ("display = -1", "window.display"),
        ("windowed_position = [0.5]", "window.windowed_position"),
        ("windowed_position = [0.5, 1.6]", "window.windowed_position"),
        ("windowed_position = \"centre\"", "window.windowed_position"),
        (
            "minimise_on_focus_loss = 1",
            "window.minimise_on_focus_loss",
        ),
        ("size = 3", "window.size"),
    ] {
        let loaded = file::from_toml_str(&format!("[window]\n{line}\n"));
        assert_eq!(loaded.status, LoadStatus::Recovered, "{line}");
        assert_eq!(loaded.settings.window, Window::default(), "{line}");
        assert!(
            loaded.warnings.iter().any(|w| w.starts_with(key)),
            "{line}: {:?}",
            loaded.warnings
        );
    }
    // The smallest sizes lazer allows are fine.
    let smallest = file::from_toml_str(
        "[window]\nfullscreen_size = \"320x240\"\nwindowed_size = \"640x480\"\n\
         windowed_position = [-0.5, 1]\n",
    );
    assert_eq!(smallest.status, LoadStatus::Ok, "{:?}", smallest.warnings);
}

#[test]
fn a_gameplay_binding_on_f11_is_skipped() {
    let loaded = file::from_toml_str(
        "[input]\nbindings = [{ input = \"F11\", action = \"left\" }, { input = \"X\", action = \"left\" }]\n",
    );
    assert_eq!(loaded.status, LoadStatus::Recovered);
    assert!(
        loaded
            .warnings
            .iter()
            .any(|w| w.starts_with("input.bindings[0]")),
        "{:?}",
        loaded.warnings
    );
    assert!(
        loaded
            .settings
            .input
            .bindings
            .as_slice()
            .iter()
            .all(|b| b.input != key("F11"))
    );
}

#[test]
fn language_reads_built_in_tags_and_falls_back_to_english() {
    let missing = file::from_toml_str("[audio]\nmaster_volume = 1.0\n");
    assert_eq!(missing.status, LoadStatus::Ok, "{:?}", missing.warnings);
    assert_eq!(missing.settings.general.language, None);
    for tag in ["en", "ru"] {
        let read = file::from_toml_str(&format!("[general]\nlanguage = \"{tag}\"\n"));
        assert_eq!(read.status, LoadStatus::Ok, "{:?}", read.warnings);
        assert_eq!(read.settings.general.language.as_deref(), Some(tag));
    }
    for bad in ["\"de\"", "\"\"", "1"] {
        let loaded = file::from_toml_str(&format!("[general]\nlanguage = {bad}\n"));
        assert_eq!(loaded.status, LoadStatus::Recovered, "{bad}");
        assert_eq!(loaded.settings.general.language, None, "{bad}");
        assert!(
            loaded
                .warnings
                .iter()
                .any(|w| w.starts_with("general.language")),
            "{bad}"
        );
    }
}

#[test]
fn intro_defaults_on_and_reads_a_bool() {
    assert!(Settings::default().general.intro && Settings::default().general.intro_voice);
    let missing = file::from_toml_str("[general]\nlanguage = \"en\"\n");
    assert_eq!(missing.status, LoadStatus::Ok, "{:?}", missing.warnings);
    assert!(missing.settings.general.intro);
    let off = file::from_toml_str("[general]\nintro = false\n");
    assert_eq!(off.status, LoadStatus::Ok, "{:?}", off.warnings);
    assert!(!off.settings.general.intro);
    let bad = file::from_toml_str("[general]\nintro = \"yes\"\n");
    assert_eq!(bad.status, LoadStatus::Recovered);
    assert!(bad.settings.general.intro);
    assert!(bad.warnings.iter().any(|w| w.starts_with("general.intro")));
    let mut settings = Settings::default();
    settings.general.intro = false;
    settings.general.intro_voice = false;
    let text = file::to_toml_string(&settings).unwrap();
    assert_eq!(file::from_toml_str(&text).settings, settings);
}

#[test]
fn effects_defaults_on_and_reads_a_bool() {
    assert!(Settings::default().general.effects);
    let missing = file::from_toml_str("[general]\nlanguage = \"en\"\n");
    assert_eq!(missing.status, LoadStatus::Ok, "{:?}", missing.warnings);
    assert!(missing.settings.general.effects);
    let off = file::from_toml_str("[general]\neffects = false\n");
    assert_eq!(off.status, LoadStatus::Ok, "{:?}", off.warnings);
    assert!(!off.settings.general.effects);
    let bad = file::from_toml_str("[general]\neffects = \"yes\"\n");
    assert_eq!(bad.status, LoadStatus::Recovered);
    assert!(bad.settings.general.effects);
    assert!(
        bad.warnings
            .iter()
            .any(|w| w.starts_with("general.effects"))
    );
    let mut settings = Settings::default();
    settings.general.effects = false;
    let text = file::to_toml_string(&settings).unwrap();
    assert_eq!(file::from_toml_str(&text).settings, settings);
}

#[test]
fn language_survives_a_write_and_read() {
    let mut settings = Settings::default();
    settings.general.language = Some("ru".to_owned());
    let text = file::to_toml_string(&settings).unwrap();
    assert!(text.contains("[general]\nlanguage = \"ru\""), "{text}");
    assert_eq!(file::from_toml_str(&text).settings, settings);
}

fn combo(mods: Mods, name: &str) -> Combo {
    Combo {
        mods,
        input: key(name),
    }
}

#[test]
fn combo_names_round_trip() {
    let ctrl_o = combo(Mods::CTRL, "O");
    assert_eq!(keys::combo_name(ctrl_o), "Ctrl+O");
    assert_eq!(keys::combo_from_name("Ctrl+O"), Some(ctrl_o));

    let chord = combo(Mods::CTRL.with(Mods::SHIFT), "F5");
    assert_eq!(keys::combo_name(chord), "Ctrl+Shift+F5");
    assert_eq!(keys::combo_from_name("Ctrl+Shift+F5"), Some(chord));

    // Prefixes in any order and any case; written back in the canonical order.
    let parsed = keys::combo_from_name("alt+ctrl+x").unwrap();
    assert_eq!(parsed, combo(Mods::CTRL.with(Mods::ALT), "X"));
    assert_eq!(keys::combo_name(parsed), "Ctrl+Alt+X");

    // No modifiers is the plain input's name.
    assert_eq!(keys::combo_name(plain("F12")), "F12");
    assert_eq!(keys::combo_from_name("f12"), Some(plain("F12")));

    assert_eq!(keys::combo_from_name(""), None);
    assert_eq!(keys::combo_from_name("Ctrl+"), None);
    assert_eq!(keys::combo_from_name("Nope"), None);
    assert_eq!(keys::combo_from_name("Ctrl+Nope"), None);
}

#[test]
fn toggle_settings_defaults_to_ctrl_o_and_is_written() {
    let s = Settings::default();
    assert_eq!(s.hotkeys.toggle_settings, Some(combo(Mods::CTRL, "O")));
    assert_eq!(s.key(KeySlot::ToggleSettings), Some(combo(Mods::CTRL, "O")));
    let text = file::to_toml_string(&s).unwrap();
    assert!(text.contains("toggle_settings = \"Ctrl+O\""), "{text}");
    // A file without the entry keeps the default.
    let loaded = file::from_toml_str("[audio]\nmaster_volume = 0.5\n");
    assert_eq!(
        loaded.settings.hotkeys.toggle_settings,
        s.hotkeys.toggle_settings
    );

    let mut s = s;
    s.clear_key(KeySlot::ToggleSettings);
    s.reset_keys();
    assert_eq!(s.hotkeys.toggle_settings, Some(combo(Mods::CTRL, "O")));
}

#[test]
fn an_unbound_toggle_settings_survives_a_save_and_load() {
    let dir = temp_dir("unbound-toggle");
    let path = dir.join("slam.toml");
    let mut s = Settings::default();
    s.clear_key(KeySlot::ToggleSettings);
    let text = file::to_toml_string(&s).unwrap();
    assert!(text.contains("toggle_settings = \"\""), "{text}");
    file::save(&path, &s).unwrap();
    let loaded = file::load(&path);
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.hotkeys.toggle_settings, None);

    let loaded = file::from_toml_str("[hotkeys]\ntoggle_settings = \"Ctrl+Shift+P\"\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(
        loaded.settings.hotkeys.toggle_settings,
        Some(combo(Mods::CTRL.with(Mods::SHIFT), "P"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_hotkey_with_modifiers_does_not_conflict_with_the_gameplay_key() {
    let mut s = Settings::default();
    let fps = KeySlot::ToggleFps;
    // Z is the left key.
    let ctrl_z = combo(Mods::CTRL, "Z");
    assert_eq!(s.key_conflict(fps, ctrl_z), None);
    assert!(s.bind_key(fps, ctrl_z));
    assert_eq!(s.key(fps), Some(ctrl_z));
    assert_eq!(s.input.slot(Actions::LEFT, 0), Some(key("Z")));
    // A plain one does, and taking it unbinds the gameplay slot.
    assert_eq!(
        s.key_conflict(fps, plain("Z")),
        Some(KeySlot::Play(Actions::LEFT, 0))
    );
    // The gameplay key meets a plain hotkey only.
    assert!(s.bind_key(fps, plain("F9")));
    assert_eq!(
        s.key_conflict(KeySlot::Play(Actions::SMOKE, 1), plain("F9")),
        Some(fps)
    );
}

#[test]
fn binding_a_combo_clears_the_other_hotkey_with_it() {
    let mut s = Settings::default();
    let ctrl_o = combo(Mods::CTRL, "O");
    assert!(s.bind_key(KeySlot::ToggleFps, ctrl_o));
    assert_eq!(s.key(KeySlot::ToggleFps), Some(ctrl_o));
    assert_eq!(s.key(KeySlot::ToggleSettings), None);
    assert_eq!(s.hotkey(ctrl_o), Some(KeySlot::ToggleFps));
    // Different modifiers are a different combo.
    assert!(s.bind_key(
        KeySlot::ToggleSettings,
        combo(Mods::CTRL.with(Mods::SHIFT), "O")
    ));
    assert_eq!(s.key(KeySlot::ToggleFps), Some(ctrl_o));
}

#[test]
fn modifiers_let_a_hotkey_take_menu_keys_but_not_gameplay_slots() {
    let fps = KeySlot::ToggleFps;
    assert!(!Settings::key_allowed(fps, plain("Tab")));
    assert!(Settings::key_allowed(fps, combo(Mods::CTRL, "Tab")));
    let left = KeySlot::Play(Actions::LEFT, 0);
    assert!(!Settings::key_allowed(left, combo(Mods::CTRL, "Q")));
    assert!(Settings::key_allowed(left, plain("Q")));
    // F11 belongs to the window, with or without modifiers.
    assert!(!Settings::key_allowed(fps, plain("F11")));
    assert!(!Settings::key_allowed(fps, combo(Mods::ALT, "F11")));
    assert!(!Settings::key_allowed(left, plain("F11")));
}

#[test]
fn parallax_defaults_full_and_round_trips() {
    assert_eq!(Settings::default().general.parallax, 1.0);
    let loaded = file::from_toml_str("[general]\nparallax = 0.35\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.general.parallax, 0.35);
    let missing = file::from_toml_str("[general]\neffects = true\n");
    assert_eq!(missing.settings.general.parallax, 1.0);
    for text in ["2.5", "-0.1", "nan"] {
        let bad = file::from_toml_str(&format!("[general]\nparallax = {text}\n"));
        assert_eq!(bad.status, LoadStatus::Recovered, "{text}");
        assert_eq!(bad.settings.general.parallax, 1.0, "{text}");
    }
    let mut settings = Settings::default();
    settings.general.parallax = 0.0;
    let again = file::from_toml_str(&file::to_toml_string(&settings).unwrap());
    assert_eq!(again.settings.general.parallax, 0.0);
}

#[test]
fn song_select_dim_defaults_and_round_trips() {
    assert_eq!(Settings::default().song_select.background_dim, 0.58);
    let loaded = file::from_toml_str("[song_select]\nbackground_dim = 0.25\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.song_select.background_dim, 0.25);
    let missing = file::from_toml_str("[gameplay]\ndim = 0.2\n");
    assert_eq!(missing.settings.song_select.background_dim, 0.58);
}

#[test]
fn song_select_dim_out_of_range_or_nan_falls_back() {
    for text in ["1.5", "-0.1", "nan"] {
        let loaded = file::from_toml_str(&format!("[song_select]\nbackground_dim = {text}\n"));
        assert_eq!(loaded.status, LoadStatus::Recovered, "{text}");
        assert_eq!(loaded.settings.song_select.background_dim, 0.58, "{text}");
        assert!(
            loaded
                .warnings
                .iter()
                .any(|w| w.starts_with("song_select.background_dim")),
            "{text}: {:?}",
            loaded.warnings
        );
    }
}

#[test]
fn song_select_row_heights_default_and_round_trip() {
    let defaults = Settings::default();
    assert_eq!(defaults.song_select.set_height, 72.0);
    assert_eq!(defaults.song_select.difficulty_height, 45.0);
    let loaded = file::from_toml_str("[song_select]\nset_height = 90\ndifficulty_height = 40\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.song_select.set_height, 90.0);
    assert_eq!(loaded.settings.song_select.difficulty_height, 40.0);
    let missing = file::from_toml_str("[gameplay]\ndim = 0.2\n");
    assert_eq!(missing.settings.song_select.set_height, 72.0);
    assert_eq!(missing.settings.song_select.difficulty_height, 45.0);
}

#[test]
fn song_select_row_heights_out_of_range_or_nan_fall_back() {
    for text in ["200", "10", "nan"] {
        let loaded = file::from_toml_str(&format!("[song_select]\nset_height = {text}\n"));
        assert_eq!(loaded.status, LoadStatus::Recovered, "{text}");
        assert_eq!(loaded.settings.song_select.set_height, 72.0, "{text}");
        assert!(
            loaded
                .warnings
                .iter()
                .any(|w| w.starts_with("song_select.set_height")),
            "{text}: {:?}",
            loaded.warnings
        );
    }
    for text in ["200", "10", "nan"] {
        let loaded = file::from_toml_str(&format!("[song_select]\ndifficulty_height = {text}\n"));
        assert_eq!(loaded.status, LoadStatus::Recovered, "{text}");
        assert_eq!(
            loaded.settings.song_select.difficulty_height, 45.0,
            "{text}"
        );
        assert!(
            loaded
                .warnings
                .iter()
                .any(|w| w.starts_with("song_select.difficulty_height")),
            "{text}: {:?}",
            loaded.warnings
        );
    }
}

#[test]
fn the_interface_settings_default_and_read_by_name() {
    let d = Settings::default();
    assert_eq!(d.general.colour_scheme, ColourScheme::Slam);
    assert_eq!((d.general.menu_scale, d.general.game_scale), (0.8, 1.0));
    assert_eq!(d.general.menu_background, MenuBackground::Beatmap);
    assert_eq!(d.audio.menu_sounds, MenuSounds::Slam);
    let loaded = file::from_toml_str(
        "[general]\ncolour_scheme = \"blue\"\nmenu_scale = 1.25\ngame_scale = 0.8\n\
         menu_background = \"none\"\n[audio]\nmenu_sounds = \"skin\"\n",
    );
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    let g = &loaded.settings.general;
    assert_eq!(g.colour_scheme, ColourScheme::Blue);
    assert_eq!((g.menu_scale, g.game_scale), (1.25, 0.8));
    assert_eq!(g.menu_background, MenuBackground::None);
    assert_eq!(loaded.settings.audio.menu_sounds, MenuSounds::Skin);
}

#[test]
fn volume_overlay_setting_migrates_legacy_values_and_round_trips() {
    assert_eq!(
        Settings::default().general.volume_overlay,
        OverlayStyle::Rings
    );
    let loaded = file::from_toml_str("[general]\nvolume_overlay = \"pill\"\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.general.volume_overlay, OverlayStyle::Pill);
    let text = file::to_toml_string(&loaded.settings).unwrap();
    assert!(text.contains("volume_overlay = \"pill\""), "{text}");
    assert!(!text.contains("volume_meter"), "{text}");
    assert_eq!(file::from_toml_str(&text).settings, loaded.settings);

    for edge in ["left", "right", "top", "bottom"] {
        let config = format!("[general]\nvolume_overlay = \"{edge}\"\nvolume_meter = \"column\"\n");
        let loaded = file::from_toml_str(&config);
        assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
        assert_eq!(loaded.settings.general.volume_overlay, OverlayStyle::Rings);
    }

    let loaded = file::from_toml_str("[general]\nvolume_overlay = \"middle\"\n");
    assert_eq!(loaded.status, LoadStatus::Recovered);
    assert_eq!(loaded.settings.general.volume_overlay, OverlayStyle::Rings);
}

#[test]
fn toolbar_settings_default_round_trip_and_recover_invalid_values() {
    let defaults = Settings::default();
    assert_eq!(defaults.general.toolbar_style, ToolbarStyle::Fade);
    assert_eq!(defaults.general.toolbar_fade_length, 1.5);
    assert_eq!(defaults.general.pinned_style, PinnedStyle::Menu);
    assert_eq!(defaults.general.toolbar_transparency, 0.35);
    assert_eq!(defaults.general.toolbar_blur, 0.50);

    let loaded = file::from_toml_str(
        "[general]\ntoolbar_style = \"glass\"\npinned_style = \"chips\"\n\
         toolbar_transparency = 0.65\ntoolbar_blur = 0.8\n",
    );
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.general.toolbar_style, ToolbarStyle::Glass);
    assert_eq!(loaded.settings.general.pinned_style, PinnedStyle::Chips);
    assert_eq!(loaded.settings.general.toolbar_transparency, 0.65);
    assert_eq!(loaded.settings.general.toolbar_blur, 0.8);
    let text = file::to_toml_string(&loaded.settings).unwrap();
    assert!(text.contains("toolbar_style = \"glass\""), "{text}");
    assert!(text.contains("pinned_style = \"chips\""), "{text}");
    assert_eq!(file::from_toml_str(&text).settings, loaded.settings);

    for (field, value) in [
        ("toolbar_style", "\"translucent\""),
        ("pinned_style", "\"cards\""),
        ("toolbar_transparency", "1.1"),
        ("toolbar_blur", "-0.1"),
    ] {
        let invalid = file::from_toml_str(&format!("[general]\n{field} = {value}\n"));
        assert_eq!(invalid.status, LoadStatus::Recovered, "{field}");
        assert!(
            invalid
                .warnings
                .iter()
                .any(|warning| warning.starts_with(&format!("general.{field}"))),
            "{field}: {:?}",
            invalid.warnings
        );
    }
}

fn assert_toolbar_float_setting(
    field: &str,
    default: f64,
    value: f64,
    min: f64,
    max: f64,
    get: impl Fn(&Settings) -> f64,
) {
    assert_eq!(get(&Settings::default()), default, "{field} default");
    let loaded = file::from_toml_str(&format!("[general]\n{field} = {value}\n"));
    assert_eq!(
        loaded.status,
        LoadStatus::Ok,
        "{field}: {:?}",
        loaded.warnings
    );
    assert_eq!(get(&loaded.settings), value, "{field} read");
    let text = file::to_toml_string(&loaded.settings).unwrap();
    let round_trip = file::from_toml_str(&text);
    assert_eq!(
        get(&round_trip.settings),
        value,
        "{field} round trip: {text}"
    );

    for invalid_value in [min - 1.0, max + 1.0] {
        let invalid = file::from_toml_str(&format!("[general]\n{field} = {invalid_value}\n"));
        assert_eq!(
            invalid.status,
            LoadStatus::Recovered,
            "{field} {invalid_value}"
        );
        assert_eq!(get(&invalid.settings), default, "{field} fallback");
        assert!(
            invalid
                .warnings
                .iter()
                .any(|warning| warning.starts_with(&format!("general.{field}"))),
            "{field}: {:?}",
            invalid.warnings
        );
    }
}

#[test]
fn player_settings_default_round_trip_and_recover_invalid_values() {
    use slam_ui::toolbar::{Repeat, ToolbarPlayer};
    let defaults = Settings::default().general;
    assert_eq!(defaults.toolbar_player, ToolbarPlayer::Pill);
    assert_eq!(ToolbarPlayer::ALL[0], ToolbarPlayer::Pill);
    assert_eq!(ToolbarPlayer::ALL[2], ToolbarPlayer::Off);
    // A file without the key (or any general table) gets the pill.
    assert_eq!(
        file::from_toml_str("[general]\n")
            .settings
            .general
            .toolbar_player,
        ToolbarPlayer::Pill
    );
    assert_eq!(
        file::from_toml_str("[general]\ntoolbar_player = \"off\"\n")
            .settings
            .general
            .toolbar_player,
        ToolbarPlayer::Off
    );
    assert_eq!(defaults.menu_music_source, None);
    assert!(!defaults.player_shuffle);
    assert_eq!(defaults.player_repeat, Repeat::Off);
    // The defaults write no source: the library.
    let text = file::to_toml_string(&Settings::default()).unwrap();
    assert!(!text.contains("menu_music_source"), "{text}");

    for player in ToolbarPlayer::ALL {
        for repeat in Repeat::ALL {
            let config = format!(
                "[general]\ntoolbar_player = \"{}\"\nmenu_music_source = \"Mix\"\n\
                 player_shuffle = true\nplayer_repeat = \"{}\"\n",
                player.name(),
                repeat.name()
            );
            let loaded = file::from_toml_str(&config);
            assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
            let general = &loaded.settings.general;
            assert_eq!(general.toolbar_player, player);
            assert_eq!(general.menu_music_source.as_deref(), Some("Mix"));
            assert!(general.player_shuffle);
            assert_eq!(general.player_repeat, repeat);
            let text = file::to_toml_string(&loaded.settings).unwrap();
            assert_eq!(file::from_toml_str(&text).settings, loaded.settings);
        }
    }

    for (field, value) in [
        ("toolbar_player", "\"dock\""),
        ("player_repeat", "\"twice\""),
        ("player_shuffle", "\"yes\""),
    ] {
        let invalid = file::from_toml_str(&format!("[general]\n{field} = {value}\n"));
        assert_eq!(invalid.status, LoadStatus::Recovered, "{field}");
        assert!(
            invalid
                .warnings
                .iter()
                .any(|warning| warning.starts_with(&format!("general.{field}"))),
            "{field}: {:?}",
            invalid.warnings
        );
        assert_eq!(invalid.settings.general.toolbar_player, ToolbarPlayer::Pill);
        assert_eq!(invalid.settings.general.player_repeat, Repeat::Off);
    }
    // An empty source name is the library.
    let empty = file::from_toml_str("[general]\nmenu_music_source = \"\"\n");
    assert_eq!(empty.settings.general.menu_music_source, None);
}

#[test]
fn toolbar_visibility_round_trips_and_defaults_to_always() {
    use slam_ui::toolbar::ToolbarVisibility;
    assert_eq!(
        Settings::default().general.toolbar_visibility,
        ToolbarVisibility::Always
    );
    for mode in ToolbarVisibility::ALL {
        let config = format!("[general]\ntoolbar_visibility = \"{}\"\n", mode.name());
        let loaded = file::from_toml_str(&config);
        assert_eq!(loaded.status, LoadStatus::Ok);
        assert_eq!(loaded.settings.general.toolbar_visibility, mode);
        let text = toml::to_string(&loaded.settings).unwrap();
        assert_eq!(
            file::from_toml_str(&text)
                .settings
                .general
                .toolbar_visibility,
            mode
        );
    }
    let unknown = file::from_toml_str("[general]\ntoolbar_visibility = \"invalid\"");
    assert_eq!(unknown.status, LoadStatus::Recovered);
    assert_eq!(
        unknown.settings.general.toolbar_visibility,
        ToolbarVisibility::Always
    );
}

#[test]
fn toolbar_height_setting_round_trips_and_validates() {
    assert_toolbar_float_setting("toolbar_height", 40.0, 57.0, 28.0, 80.0, |s| {
        s.general.toolbar_height
    });
}

#[test]
fn toolbar_icon_size_setting_round_trips_and_validates() {
    assert_toolbar_float_setting("toolbar_icon_size", 0.50, 0.64, 0.25, 0.85, |s| {
        s.general.toolbar_icon_size
    });
}

#[test]
fn toolbar_player_scale_round_trips_and_validates() {
    assert_toolbar_float_setting("toolbar_player_scale", 1.0, 1.25, 0.75, 1.5, |s| {
        s.general.toolbar_player_scale
    });
}

#[test]
fn toolbar_pin_size_settings_round_trip_and_validate() {
    assert_toolbar_float_setting("toolbar_chip_width", 1.0, 1.35, 0.60, 2.0, |s| {
        s.general.toolbar_chip_width
    });
    assert_toolbar_float_setting("toolbar_popup_width", 1.0, 1.25, 0.70, 1.60, |s| {
        s.general.toolbar_popup_width
    });
    assert_toolbar_float_setting("toolbar_popup_height", 1.0, 0.85, 0.75, 1.50, |s| {
        s.general.toolbar_popup_height
    });
}

#[test]
fn toolbar_top_margin_setting_round_trips_and_validates() {
    assert_toolbar_float_setting("toolbar_margin_top", 12.0, 31.0, 0.0, 96.0, |s| {
        s.general.toolbar_margin_top
    });
}

#[test]
fn toolbar_right_margin_setting_round_trips_and_validates() {
    assert_toolbar_float_setting("toolbar_margin_right", 12.0, 42.0, 0.0, 96.0, |s| {
        s.general.toolbar_margin_right
    });
}

#[test]
fn toolbar_bottom_margin_setting_round_trips_and_validates() {
    assert_toolbar_float_setting("toolbar_margin_bottom", 0.0, 17.0, 0.0, 96.0, |s| {
        s.general.toolbar_margin_bottom
    });
}

#[test]
fn toolbar_left_margin_setting_round_trips_and_validates() {
    assert_toolbar_float_setting("toolbar_margin_left", 12.0, 27.0, 0.0, 96.0, |s| {
        s.general.toolbar_margin_left
    });
}

#[test]
fn toolbar_shadow_strength_setting_round_trips_and_validates() {
    assert_toolbar_float_setting("toolbar_shadow_strength", 1.0, 1.45, 0.0, 2.0, |s| {
        s.general.toolbar_shadow_strength
    });
}

#[test]
fn toolbar_fade_length_setting_round_trips_and_validates() {
    assert_toolbar_float_setting("toolbar_fade_length", 1.5, 2.5, 0.0, 4.0, |s| {
        s.general.toolbar_fade_length
    });
}

#[test]
fn a_saved_toolbar_style_survives_the_new_default() {
    let loaded = file::from_toml_str("[general]\ntoolbar_style = \"solid\"\n");
    assert_eq!(loaded.settings.general.toolbar_style, ToolbarStyle::Solid);
    let text = file::to_toml_string(&Settings::default()).unwrap();
    assert!(text.contains("toolbar_style = \"fade\""), "{text}");
}

#[test]
fn bad_interface_settings_fall_back_with_a_warning() {
    let loaded = file::from_toml_str(
        "[general]\ncolour_scheme = \"teal\"\nmenu_scale = 3.0\ngame_scale = \"big\"\n\
         menu_background = \"video\"\n[audio]\nmenu_sounds = \"loud\"\n",
    );
    assert_eq!(loaded.status, LoadStatus::Recovered);
    assert_eq!(loaded.settings.general, Settings::default().general);
    assert_eq!(loaded.settings.audio.menu_sounds, MenuSounds::Slam);
    for key in [
        "general.colour_scheme",
        "general.menu_scale",
        "general.game_scale",
        "general.menu_background",
        "audio.menu_sounds",
    ] {
        assert!(
            loaded.warnings.iter().any(|w| w.starts_with(key)),
            "{key}: {:?}",
            loaded.warnings
        );
    }
}

#[test]
fn scales_snap_to_their_step_and_write_cleanly() {
    let loaded = file::from_toml_str("[general]\nmenu_scale = 1.07\n");
    assert_eq!(loaded.settings.general.menu_scale, 1.05);
    let mut settings = Settings::default();
    settings.general.colour_scheme = ColourScheme::Orange;
    settings.general.menu_scale = 1.05;
    settings.general.menu_background = MenuBackground::Skin;
    settings.audio.menu_sounds = MenuSounds::Off;
    let text = file::to_toml_string(&settings).unwrap();
    assert!(text.contains("colour_scheme = \"orange\""), "{text}");
    assert!(text.contains("menu_scale = 1.05\n"), "{text}");
    assert!(text.contains("menu_background = \"skin\""), "{text}");
    assert!(text.contains("menu_sounds = \"off\""), "{text}");
    assert_eq!(file::from_toml_str(&text).settings, settings);
}

#[test]
fn the_pause_menu_settings_default_and_read_by_name() {
    let d = Settings::default();
    assert_eq!(d.gameplay.pause_menu_style, PauseMenuStyle::Slam);
    assert_eq!(d.gameplay.pause_menu_scale, 1.0);
    let loaded =
        file::from_toml_str("[gameplay]\npause_menu_style = \"stable\"\npause_menu_scale = 1.07\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(
        loaded.settings.gameplay.pause_menu_style,
        PauseMenuStyle::Stable
    );
    assert_eq!(loaded.settings.gameplay.pause_menu_scale, 1.05);
    for style in PauseMenuStyle::ALL {
        assert_eq!(PauseMenuStyle::from_name(style.name()), Some(style));
    }
    // Lazer's look is gone (ADR-0283): an old file has SLAM's, without a warning.
    let old = file::from_toml_str("[gameplay]\npause_menu_style = \"lazer\"\n");
    assert_eq!(old.status, LoadStatus::Ok);
    assert_eq!(old.settings.gameplay.pause_menu_style, PauseMenuStyle::Slam);
    let mut settings = Settings::default();
    settings.gameplay.pause_menu_style = PauseMenuStyle::Stable;
    settings.gameplay.pause_menu_scale = 0.75;
    let text = file::to_toml_string(&settings).unwrap();
    assert!(text.contains("pause_menu_style = \"stable\""), "{text}");
    assert!(text.contains("pause_menu_scale = 0.75\n"), "{text}");
    assert_eq!(file::from_toml_str(&text).settings, settings);
}

#[test]
fn the_service_element_settings_default_and_round_trip() {
    let d = Settings::default();
    assert!(d.gameplay.warning_arrows && d.gameplay.countdown && d.gameplay.service_sounds);
    assert_eq!(d.gameplay.break_display, BreakDisplay::Section);
    let loaded = file::from_toml_str(
        "[gameplay]\nwarning_arrows = false\ncountdown = false\nservice_sounds = false\n\
         break_display = \"lazer\"\n",
    );
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    let g = &loaded.settings.gameplay;
    assert!(!g.warning_arrows && !g.countdown && !g.service_sounds);
    // Choices of older versions read as SLAM's.
    assert_eq!(g.break_display, BreakDisplay::Slam);
    assert_eq!(BreakDisplay::from_name("off"), Some(BreakDisplay::Slam));
    for display in BreakDisplay::ALL {
        assert_eq!(BreakDisplay::from_name(display.name()), Some(display));
    }
    let mut settings = Settings::default();
    settings.gameplay.break_display = BreakDisplay::Slam;
    settings.gameplay.countdown = false;
    assert!(!settings.gameplay.skip_breaks);
    settings.gameplay.skip_breaks = true;
    let text = file::to_toml_string(&settings).unwrap();
    assert!(text.contains("break_display = \"slam\""), "{text}");
    assert_eq!(file::from_toml_str(&text).settings, settings);
    let bad = file::from_toml_str("[gameplay]\nbreak_display = \"fancy\"\n");
    assert_eq!(bad.status, LoadStatus::Recovered);
    assert_eq!(bad.settings.gameplay.break_display, BreakDisplay::Section);
}

#[test]
fn bad_pause_menu_settings_fall_back_with_a_warning() {
    let loaded =
        file::from_toml_str("[gameplay]\npause_menu_style = \"fancy\"\npause_menu_scale = 9.0\n");
    assert_eq!(loaded.status, LoadStatus::Recovered);
    assert_eq!(loaded.settings.gameplay, Settings::default().gameplay);
    for key in ["gameplay.pause_menu_style", "gameplay.pause_menu_scale"] {
        assert!(
            loaded.warnings.iter().any(|w| w.starts_with(key)),
            "{key}: {:?}",
            loaded.warnings
        );
    }
}

#[test]
fn animations_default_to_full_and_read_by_name() {
    let g = Settings::default().general;
    assert_eq!(g.animations, Animations::Full);
    assert_eq!(g.animation_speed, 1.0);
    assert!(g.show_hotkey_hints);
    for mode in Animations::ALL {
        let loaded = file::from_toml_str(&format!("[general]\nanimations = \"{}\"\n", mode.name()));
        assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
        assert_eq!(loaded.settings.general.animations, mode);
    }
    let bad = file::from_toml_str("[general]\nanimations = \"wild\"\n");
    assert_eq!(bad.status, LoadStatus::Recovered);
    assert_eq!(bad.settings.general.animations, Animations::Full);
    assert!(
        bad.warnings
            .iter()
            .any(|w| w.starts_with("general.animations"))
    );
}

#[test]
fn transitions_none_migrates_to_animations_off() {
    let loaded = file::from_toml_str("[general]\ntransitions = \"none\"\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.general.animations, Animations::Off);
    // Nothing of the old key is written back.
    let text = file::to_toml_string(&loaded.settings).unwrap();
    assert!(!text.contains("transitions"), "{text}");
}

#[test]
fn other_transitions_are_ignored_without_a_warning() {
    for name in ["band", "fancy", "random", "simple", "fade", "wild"] {
        let loaded = file::from_toml_str(&format!("[general]\ntransitions = \"{name}\"\n"));
        assert_eq!(
            loaded.status,
            LoadStatus::Ok,
            "{name}: {:?}",
            loaded.warnings
        );
        assert_eq!(
            loaded.settings.general.animations,
            Animations::Full,
            "{name}"
        );
    }
}

#[test]
fn an_explicit_animations_key_wins_over_the_old_transitions() {
    let loaded =
        file::from_toml_str("[general]\ntransitions = \"none\"\nanimations = \"reduced\"\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.general.animations, Animations::Reduced);
}

#[test]
fn the_retired_skew_and_transition_length_are_ignored_silently() {
    let loaded = file::from_toml_str("[general]\nskew = 14.0\ntransition_length = 1.5\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert!(loaded.warnings.is_empty());
    assert_eq!(loaded.settings, Settings::default());
    let text = file::to_toml_string(&loaded.settings).unwrap();
    assert!(
        !text.contains("skew") && !text.contains("transition_length"),
        "{text}"
    );
}

#[test]
fn the_new_interface_keys_round_trip() {
    let mut settings = Settings::default();
    settings.general.animations = Animations::Reduced;
    settings.general.animation_speed = 1.5;
    settings.general.show_hotkey_hints = false;
    let text = file::to_toml_string(&settings).unwrap();
    assert!(text.contains("animations = \"reduced\""), "{text}");
    let again = file::from_toml_str(&text);
    assert_eq!(again.status, LoadStatus::Ok, "{:?}", again.warnings);
    assert_eq!(again.settings, settings);
}

#[test]
fn the_thumbnails_setting_defaults_to_128_and_round_trips() {
    use super::Thumbnails;
    assert_eq!(Settings::default().song_select.thumbnails, Thumbnails::H128);
    for (name, value, height) in [
        ("off", Thumbnails::Off, None),
        ("64", Thumbnails::H64, Some(64)),
        ("128", Thumbnails::H128, Some(128)),
        ("256", Thumbnails::H256, Some(256)),
    ] {
        let loaded = file::from_toml_str(&format!("[song_select]\nthumbnails = \"{name}\"\n"));
        assert_eq!(
            loaded.status,
            LoadStatus::Ok,
            "{name}: {:?}",
            loaded.warnings
        );
        assert_eq!(loaded.settings.song_select.thumbnails, value);
        assert_eq!(value.height(), height);
        let mut settings = Settings::default();
        settings.song_select.thumbnails = value;
        let text = file::to_toml_string(&settings).unwrap();
        assert!(text.contains(&format!("thumbnails = \"{name}\"")), "{text}");
        assert_eq!(file::from_toml_str(&text).settings, settings);
    }
}

#[test]
fn the_thumbnail_style_defaults_to_full_and_round_trips() {
    use super::ThumbnailStyle;
    assert_eq!(
        Settings::default().song_select.thumbnail_style,
        ThumbnailStyle::Full
    );
    for (name, value) in [
        ("left", ThumbnailStyle::Left),
        ("full", ThumbnailStyle::Full),
    ] {
        let loaded = file::from_toml_str(&format!("[song_select]\nthumbnail_style = \"{name}\"\n"));
        assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
        assert_eq!(loaded.settings.song_select.thumbnail_style, value);
        let mut settings = Settings::default();
        settings.song_select.thumbnail_style = value;
        let text = file::to_toml_string(&settings).unwrap();
        assert!(
            text.contains(&format!("thumbnail_style = \"{name}\"")),
            "{text}"
        );
        assert_eq!(file::from_toml_str(&text).settings, settings);
    }
    let bad = file::from_toml_str("[song_select]\nthumbnail_style = \"huge\"\n");
    assert_eq!(bad.status, LoadStatus::Recovered);
    assert!(
        bad.warnings
            .iter()
            .any(|w| w.starts_with("song_select.thumbnail_style"))
    );
}

#[test]
fn the_selected_pattern_defaults_on_and_round_trips() {
    assert!(Settings::default().song_select.selected_pattern);
    let loaded = file::from_toml_str("[song_select]\nselected_pattern = false\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert!(!loaded.settings.song_select.selected_pattern);
    let mut settings = Settings::default();
    settings.song_select.selected_pattern = false;
    let text = file::to_toml_string(&settings).unwrap();
    assert!(text.contains("selected_pattern = false"), "{text}");
    assert_eq!(file::from_toml_str(&text).settings, settings);
    let bad = file::from_toml_str("[song_select]\nselected_pattern = \"yes\"\n");
    assert_eq!(bad.status, LoadStatus::Recovered);
    assert!(bad.settings.song_select.selected_pattern);
    assert!(
        bad.warnings
            .iter()
            .any(|w| w.starts_with("song_select.selected_pattern")),
        "{:?}",
        bad.warnings
    );
}

#[test]
fn a_bad_thumbnails_value_falls_back_with_a_warning() {
    for text in ["\"huge\"", "128", "true"] {
        let loaded = file::from_toml_str(&format!("[song_select]\nthumbnails = {text}\n"));
        assert_eq!(loaded.status, LoadStatus::Recovered, "{text}");
        assert_eq!(
            loaded.settings.song_select.thumbnails,
            Settings::default().song_select.thumbnails
        );
        assert!(
            loaded
                .warnings
                .iter()
                .any(|w| w.starts_with("song_select.thumbnails")),
            "{text}: {:?}",
            loaded.warnings
        );
    }
}

#[test]
fn the_cursor_styles_default_read_by_name_and_round_trip() {
    let d = Settings::default();
    assert_eq!(d.general.menu_cursor, CursorStyle::Slam);
    assert_eq!(d.gameplay.cursor_style, CursorStyle::Skin);
    let loaded = file::from_toml_str(
        "[general]\nmenu_cursor = \"system\"\n[gameplay]\ncursor_style = \"slam\"\n",
    );
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.general.menu_cursor, CursorStyle::System);
    assert_eq!(loaded.settings.gameplay.cursor_style, CursorStyle::Slam);
    let text = file::to_toml_string(&loaded.settings).unwrap();
    assert!(text.contains("menu_cursor = \"system\""), "{text}");
    assert!(text.contains("cursor_style = \"slam\""), "{text}");
    let bad =
        file::from_toml_str("[general]\nmenu_cursor = \"big\"\n[gameplay]\ncursor_style = 3\n");
    assert_eq!(bad.settings.general.menu_cursor, CursorStyle::Slam);
    assert_eq!(bad.settings.gameplay.cursor_style, CursorStyle::Skin);
    assert!(
        bad.warnings
            .iter()
            .any(|w| w.starts_with("general.menu_cursor"))
    );
}

#[test]
fn the_look_settings_default_on_and_round_trip() {
    let g = Settings::default().general;
    assert!(g.parallax_enabled && g.blur && g.shadows);
    assert!(g.cursor_rotate && g.cursor_trail && g.cursor_ripple);
    // The idle spin is gone (ADR-0167).
    assert!(!g.cursor_spin);
    assert_eq!((g.blur_strength, g.shadow_strength), (1.0, 1.0));
    // An old file without the keys loads the defaults.
    let old = file::from_toml_str("[general]\neffects = false\n");
    assert!(old.warnings.is_empty(), "{:?}", old.warnings);
    assert_eq!(old.settings.general.blur_strength, 1.0);
    assert!(old.settings.general.shadows);
    let mut settings = Settings::default();
    settings.general.parallax_enabled = false;
    settings.general.parallax = 1.75;
    settings.general.blur = false;
    settings.general.blur_strength = 0.25;
    settings.general.shadows = false;
    settings.general.shadow_strength = 2.0;
    settings.general.cursor_rotate = false;
    settings.general.cursor_spin = false;
    settings.general.cursor_trail = false;
    settings.general.cursor_ripple = false;
    let text = file::to_toml_string(&settings).unwrap();
    assert_eq!(file::from_toml_str(&text).settings, settings);
}

#[test]
fn the_menu_cursor_size_defaults_to_80_percent_round_trips_and_is_held_to_its_range() {
    assert_eq!(Settings::default().general.menu_cursor_size, 0.8);
    // Gameplay keeps its own size.
    assert_eq!(Settings::default().gameplay.cursor_size, 1.0);
    let old = file::from_toml_str("[general]\neffects = false\n");
    assert_eq!(old.settings.general.menu_cursor_size, 0.8);
    let mut settings = Settings::default();
    settings.general.menu_cursor_size = 1.35;
    let text = file::to_toml_string(&settings).unwrap();
    assert_eq!(file::from_toml_str(&text).settings, settings);
    let loaded = file::from_toml_str("[general]\nmenu_cursor_size = 9.0\n");
    assert_eq!(loaded.settings.general.menu_cursor_size, 0.8);
    assert!(
        loaded
            .warnings
            .iter()
            .any(|w| w.starts_with("general.menu_cursor_size"))
    );
    let snapped = file::from_toml_str("[general]\nmenu_cursor_size = 1.07\n");
    assert_eq!(snapped.settings.general.menu_cursor_size, 1.05);
}

#[test]
fn the_look_strengths_are_held_to_zero_to_two_and_bad_types_default() {
    let loaded = file::from_toml_str(
        "[general]\nparallax = 3.5\nblur_strength = -1.0\nshadow_strength = 9.0\nblur = \"yes\"\n",
    );
    let g = &loaded.settings.general;
    assert!((0.0..=2.0).contains(&g.parallax));
    assert!((0.0..=2.0).contains(&g.blur_strength));
    assert!((0.0..=2.0).contains(&g.shadow_strength));
    assert!(g.blur);
    assert!(
        loaded
            .warnings
            .iter()
            .any(|w| w.starts_with("general.blur"))
    );
    let ok = file::from_toml_str("[general]\nparallax = 1.8\n");
    assert_eq!(ok.settings.general.parallax, 1.8);
}

#[test]
fn the_difficulty_info_setting_round_trips_and_falls_back() {
    use slam_ui::song_select::DifficultyInfo;
    assert_eq!(
        Settings::default().song_select.difficulty_info,
        DifficultyInfo::Stars
    );
    let loaded = file::from_toml_str("[song_select]\ndifficulty_info = \"stars_and_pp\"\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(
        loaded.settings.song_select.difficulty_info,
        DifficultyInfo::StarsAndPp
    );
    let text = file::to_toml_string(&loaded.settings).unwrap();
    assert!(
        text.contains("difficulty_info = \"stars_and_pp\""),
        "{text}"
    );
    assert_eq!(file::from_toml_str(&text).settings, loaded.settings);

    let loaded = file::from_toml_str("[song_select]\ndifficulty_info = \"bpm\"\n");
    assert_eq!(loaded.status, LoadStatus::Recovered);
    assert_eq!(
        loaded.settings.song_select.difficulty_info,
        DifficultyInfo::Stars
    );
    assert!(
        loaded
            .warnings
            .iter()
            .any(|w| w.starts_with("song_select.difficulty_info"))
    );
}

#[test]
fn the_mod_hotkeys_setting_round_trips_and_falls_back() {
    use crate::settings::model::ModHotkeyStyle;
    assert_eq!(
        Settings::default().song_select.mod_hotkeys,
        ModHotkeyStyle::Sequential
    );
    let loaded = file::from_toml_str("[song_select]\nmod_hotkeys = \"classic\"\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(
        loaded.settings.song_select.mod_hotkeys,
        ModHotkeyStyle::Classic
    );
    let text = file::to_toml_string(&loaded.settings).unwrap();
    assert!(text.contains("mod_hotkeys = \"classic\""), "{text}");
    assert_eq!(file::from_toml_str(&text).settings, loaded.settings);
    let loaded = file::from_toml_str("[song_select]\nmod_hotkeys = \"qwerty\"\n");
    assert_eq!(loaded.status, LoadStatus::Recovered);
    assert_eq!(
        loaded.settings.song_select.mod_hotkeys,
        ModHotkeyStyle::Sequential
    );
}

#[test]
fn mod_presets_round_trip_and_unknown_ones_are_dropped() {
    assert!(Settings::default().song_select.mod_presets.is_empty());
    let text = "[song_select]\nmod_presets = [\"HD DT(speed_change=1.3)\", \"ZZ\", \"EZ\", \"EZ\", \"\"]\n";
    let loaded = file::from_toml_str(text);
    assert_eq!(loaded.status, LoadStatus::Recovered);
    assert_eq!(
        loaded.settings.song_select.mod_presets,
        ["HD DT(speed_change=1.3)", "EZ"]
    );
    let written = file::to_toml_string(&loaded.settings).unwrap();
    assert!(written.contains("mod_presets"), "{written}");
    let again = file::from_toml_str(&written);
    assert_eq!(again.status, LoadStatus::Ok, "{:?}", again.warnings);
    assert_eq!(again.settings, loaded.settings);
    // No more than the presets column holds.
    let many: Vec<String> = [
        "HD", "HR", "EZ", "HT", "SD", "PF", "DT", "NC", "NF", "DC", "HD HR", "HD DT", "EZ HD",
        "HD NC",
    ]
    .into_iter()
    .map(|m| format!("\"{m}\""))
    .collect();
    let loaded = file::from_toml_str(&format!(
        "[song_select]\nmod_presets = [{}]\n",
        many.join(", ")
    ));
    assert_eq!(
        loaded.settings.song_select.mod_presets.len(),
        crate::mod_presets::MAX
    );
}

#[test]
fn hold_to_confirm_defaults_to_lazers_200_ms_and_stays_in_range() {
    assert_eq!(Settings::default().gameplay.hold_to_confirm_ms, 200.0);
    let missing = file::from_toml_str("[gameplay]\ndim = 0.2\n");
    assert_eq!(missing.settings.gameplay.hold_to_confirm_ms, 200.0);
    let instant = file::from_toml_str("[gameplay]\nhold_to_confirm_ms = 0.0\n");
    assert_eq!(instant.settings.gameplay.hold_to_confirm_ms, 0.0);
    let long = file::from_toml_str("[gameplay]\nhold_to_confirm_ms = 2000.0\n");
    // Out of range: the default stays.
    assert_eq!(long.settings.gameplay.hold_to_confirm_ms, 200.0);
}

#[test]
fn the_results_layout_defaults_reads_and_writes_by_id() {
    use slam_ui::results::choice::ResultsChoice;
    assert_eq!(Settings::default().results.layout, "builtin:slam");
    let loaded = file::from_toml_str("[results]\nlayout = \"builtin:stable\"\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.results.choice(), ResultsChoice::Stable);
    let mut settings = Settings::default();
    settings.results.layout = "builtin:skin".into();
    let text = file::to_toml_string(&settings).unwrap();
    assert!(
        text.contains("[results]\nlayout = \"builtin:skin\""),
        "{text}"
    );
    assert!(!text.contains("results_style"), "{text}");
    let back = file::from_toml_str(&text);
    assert_eq!(back.settings.results, settings.results);
}

#[test]
fn an_own_results_layout_reads_back_and_shows_as_slam() {
    use slam_ui::results::choice::ResultsChoice;
    let loaded = file::from_toml_str("[results]\nlayout = \"my-screen\"\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.results.layout, "my-screen");
    assert!(loaded.settings.results.is_own());
    // Made of SLAM's parts, it never takes the skin's look.
    assert_eq!(loaded.settings.results.choice(), ResultsChoice::Slam);
    assert!(!Settings::default().results.is_own());
}

#[test]
fn the_retired_results_style_says_which_layout_once() {
    let layout = |text: &str| file::from_toml_str(text).settings.results.layout;
    // SLAM's look stays SLAM's; the skin's look is settled by the first skin loaded.
    assert_eq!(
        layout("[general]\nresults_style = \"slam\"\n"),
        "builtin:slam"
    );
    assert_eq!(
        layout("[general]\nresults_style = \"skin\"\n"),
        "builtin:from-style"
    );
    // A layout written already wins over the old key.
    assert_eq!(
        layout("[general]\nresults_style = \"skin\"\n[results]\nlayout = \"builtin:slam\"\n"),
        "builtin:slam"
    );
    let loaded = file::from_toml_str("[general]\nresults_style = \"slam\"\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
}

#[test]
fn the_menu_style_setting_defaults_reads_and_writes_by_name() {
    assert_eq!(
        Settings::default().general.menu_style,
        crate::settings::MenuStyle::Slam
    );
    for name in ["slam", "lazer"] {
        let loaded = file::from_toml_str(&format!("[general]\nmenu_style = \"{name}\"\n"));
        assert_eq!(
            loaded.settings.general.menu_style,
            crate::settings::MenuStyle::Slam
        );
        assert!(loaded.warnings.is_empty());
        let text = file::to_toml_string(&loaded.settings).unwrap();
        assert!(text.contains("menu_style = \"slam\""));
    }
    let loaded = file::from_toml_str("[general]\nmenu_style = \"stable\"\n");
    assert_eq!(
        loaded.settings.general.menu_style,
        crate::settings::MenuStyle::Stable
    );
    let mut settings = Settings::default();
    settings.general.menu_style = crate::settings::MenuStyle::Stable;
    let text = file::to_toml_string(&settings).unwrap();
    assert!(text.contains("menu_style = \"stable\""), "{text}");
    let bad = file::from_toml_str("[general]\nmenu_style = \"cube\"\n");
    assert_eq!(
        bad.settings.general.menu_style,
        crate::settings::MenuStyle::Slam
    );
    assert!(
        bad.warnings
            .iter()
            .any(|w| w.starts_with("general.menu_style"))
    );
}

#[test]
fn new_settings_use_slam_skip_and_old_style_choices_still_load() {
    use crate::settings::SkipButtonStyle;
    assert_eq!(
        Settings::default().gameplay.skip_button,
        SkipButtonStyle::Slam
    );
    for style in SkipButtonStyle::ALL {
        let file = format!("[gameplay]\nskip_button = \"{}\"\n", style.name());
        let loaded = file::from_toml_str(&file);
        assert_eq!(loaded.settings.gameplay.skip_button, style);
        assert!(loaded.warnings.is_empty());
    }
}

#[test]
fn obsolete_last_played_key_is_ignored() {
    let loaded =
        file::from_toml_str("[song_select]\nlast_played = \"Songs/Artist - Title [Hard].osu\"\n");
    assert!(loaded.warnings.is_empty());
    let text = file::to_toml_string(&loaded.settings).unwrap();
    assert!(!text.contains("last_played"));
}

#[test]
fn a_bad_results_layout_or_style_falls_back_with_a_warning() {
    for (text, key) in [
        (
            "[general]\nresults_style = \"fancy\"\n",
            "general.results_style",
        ),
        ("[results]\nlayout = \"builtin:fancy\"\n", "results.layout"),
    ] {
        let loaded = file::from_toml_str(text);
        assert_eq!(loaded.status, LoadStatus::Recovered);
        assert_eq!(loaded.settings.results.layout, "builtin:slam");
        assert!(
            loaded.warnings.iter().any(|w| w.starts_with(key)),
            "{:?}",
            loaded.warnings
        );
    }
}

#[test]
fn the_discord_presence_setting_defaults_on_and_round_trips() {
    assert!(Settings::default().general.discord_presence);
    let loaded = file::from_toml_str("[general]\ndiscord_presence = false\n");
    assert!(!loaded.settings.general.discord_presence);
    let mut settings = Settings::default();
    settings.general.discord_presence = false;
    let text = file::to_toml_string(&settings).unwrap();
    assert!(text.contains("discord_presence = false"), "{text}");
}

#[test]
fn the_file_association_settings_default_off_and_round_trip() {
    let defaults = Settings::default();
    assert!(!defaults.general.file_associations);
    assert!(!defaults.general.file_associations_offered);
    let loaded = file::from_toml_str(
        "[general]\nfile_associations = true\nfile_associations_offered = true\n",
    );
    assert!(loaded.settings.general.file_associations);
    assert!(loaded.settings.general.file_associations_offered);
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let mut settings = Settings::default();
    settings.general.file_associations = true;
    let text = file::to_toml_string(&settings).unwrap();
    assert!(text.contains("file_associations = true"), "{text}");
    assert!(text.contains("file_associations_offered = false"), "{text}");
}

#[test]
fn pinned_settings_default_to_none_and_round_trip_in_order() {
    assert!(Settings::default().general.pinned_settings.is_empty());
    let mut settings = Settings::default();
    settings.general.pinned_settings =
        vec!["audio-menu-music".into(), "audio-master-volume".into()];
    let text = file::to_toml_string(&settings).unwrap();
    let loaded = file::from_toml_str(&text);
    assert_eq!(
        loaded.settings.general.pinned_settings,
        settings.general.pinned_settings
    );
    assert_eq!(loaded.status, file::LoadStatus::Ok, "{:?}", loaded.warnings);
}

#[test]
fn unknown_unpinnable_and_repeated_pins_are_dropped_on_read() {
    let loaded = file::from_toml_str(
        "[general]\npinned_settings = [\"audio-menu-music\", \"no-such-row\", \"audio-menu-music\", \"skin-preview\", \"audio-master-volume\"]\n",
    );
    assert_eq!(
        loaded.settings.general.pinned_settings,
        ["audio-menu-music", "audio-master-volume"]
    );
    assert_eq!(loaded.warnings.len(), 3, "{:?}", loaded.warnings);
    assert!(
        loaded
            .warnings
            .iter()
            .all(|w| w.contains("pinned_settings"))
    );
}

#[test]
fn at_most_eight_pins_are_read() {
    let names: Vec<String> = crate::shell::pinnable_setting_names().take(10).collect();
    assert_eq!(names.len(), 10);
    let list = names
        .iter()
        .map(|n| format!("\"{n}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let loaded = file::from_toml_str(&format!("[general]\npinned_settings = [{list}]\n"));
    assert_eq!(loaded.settings.general.pinned_settings, names[..8]);
    assert_eq!(loaded.warnings.len(), 2);
}

#[test]
fn a_pin_list_of_the_wrong_type_falls_back_to_none() {
    let loaded = file::from_toml_str("[general]\npinned_settings = 3\n");
    assert!(loaded.settings.general.pinned_settings.is_empty());
    assert_eq!(loaded.status, file::LoadStatus::Recovered);
}

#[test]
fn song_select_info_panel_settings_round_trip_and_are_validated() {
    let defaults = Settings::default();
    assert_eq!(defaults.song_select.info_width, 1.0);
    assert_eq!(defaults.song_select.info_height, 1.0);
    assert!(!defaults.song_select.info_auto_width);
    let loaded = file::from_toml_str(
        "[song_select]\ninfo_width = 1.25\ninfo_height = 0.75\ninfo_auto_width = true\n",
    );
    assert_eq!(loaded.settings.song_select.info_width, 1.25);
    assert_eq!(loaded.settings.song_select.info_height, 0.75);
    assert!(loaded.settings.song_select.info_auto_width);
    let bad = file::from_toml_str("[song_select]\ninfo_width = 3.0\n");
    assert_eq!(bad.settings.song_select.info_width, 1.0);
    assert!(
        bad.warnings
            .iter()
            .any(|w| w.starts_with("song_select.info_width"))
    );
}

#[test]
fn the_update_settings_default_read_and_write_by_name() {
    let defaults = Settings::default().updates;
    assert!(defaults.check);
    assert_eq!(defaults.channel, crate::update::Channel::Prerelease);
    let loaded = file::from_toml_str("[updates]\ncheck = false\nchannel = \"stable\"\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert!(!loaded.settings.updates.check);
    assert_eq!(
        loaded.settings.updates.channel,
        crate::update::Channel::Stable
    );
    let text = file::to_toml_string(&loaded.settings).unwrap();
    assert!(text.contains("channel = \"stable\""), "{text}");
    assert_eq!(
        file::from_toml_str(&text).settings.updates,
        loaded.settings.updates
    );
}

#[test]
fn a_bad_update_channel_falls_back_with_a_warning() {
    let loaded = file::from_toml_str("[updates]\nchannel = \"nightly\"\n");
    assert_eq!(loaded.status, LoadStatus::Recovered);
    assert_eq!(
        loaded.settings.updates.channel,
        crate::update::Channel::Prerelease
    );
    assert!(
        loaded
            .warnings
            .iter()
            .any(|w| w.starts_with("updates.channel"))
    );
}

#[test]
fn animation_speed_stays_within_its_range() {
    for text in ["0.5", "1.5", "2.0"] {
        let loaded = file::from_toml_str(&format!("[general]\nanimation_speed = {text}\n"));
        assert_eq!(loaded.status, LoadStatus::Ok, "{text}");
        assert_eq!(
            loaded.settings.general.animation_speed,
            text.parse::<f64>().unwrap()
        );
    }
    // Out of range or not a number: the default, with a warning.
    for text in ["2.5", "0.4", "nan"] {
        let bad = file::from_toml_str(&format!("[general]\nanimation_speed = {text}\n"));
        assert_eq!(bad.status, LoadStatus::Recovered, "{text}");
        assert_eq!(bad.settings.general.animation_speed, 1.0, "{text}");
    }
}

#[test]
fn player_loader_defaults_on_and_round_trips() {
    assert!(Settings::default().gameplay.player_loader);
    let loaded = file::from_toml_str("[gameplay]\nplayer_loader = false\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert!(!loaded.settings.gameplay.player_loader);
    let mut settings = Settings::default();
    settings.gameplay.player_loader = false;
    let again = file::from_toml_str(&file::to_toml_string(&settings).unwrap());
    assert!(!again.settings.gameplay.player_loader);
}

#[test]
fn the_skin_keys_default_to_ctrl_shift_arrows_and_r() {
    let h = Hotkeys::default();
    let ctrl_shift = |name: &str| Combo {
        mods: Mods::CTRL.with(Mods::SHIFT),
        input: key(name),
    };
    assert_eq!(h.previous_skin, Some(ctrl_shift("Left")));
    assert_eq!(h.next_skin, Some(ctrl_shift("Right")));
    assert_eq!(h.random_skin, Some(ctrl_shift("R")));
    let skin = SkinSettings::default();
    assert_eq!(skin.hotkeys_scope, SkinHotkeyScope::Everywhere);
    assert!(skin.hotkey_toast);
    // No two hotkeys share a combo, so each default is reachable.
    let s = Settings::default();
    for slot in KeySlot::HOTKEYS {
        let Some(combo) = s.key(slot) else { continue };
        assert_eq!(s.hotkey(combo), Some(slot), "{slot:?}");
        assert_eq!(s.key_conflict(slot, combo), None, "{slot:?}");
        assert!(Settings::key_allowed(slot, combo), "{slot:?}");
    }
}

#[test]
fn the_new_look_timing_defaults_to_now_and_round_trips() {
    use crate::settings::model::ReskinTiming;
    assert_eq!(SkinSettings::default().apply_in_play, ReskinTiming::Now);
    let mut s = Settings::default();
    s.skin.apply_in_play = ReskinTiming::Pause;
    let text = toml::to_string_pretty(&s).unwrap();
    assert!(text.contains("apply_in_play = \"pause\""), "{text}");
    let loaded = file::from_toml_str(&text);
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.skin.apply_in_play, ReskinTiming::Pause);
    let loaded = file::from_toml_str("[skin]\napply_in_play = \"later\"\n");
    assert_eq!(loaded.status, LoadStatus::Recovered);
    assert_eq!(loaded.settings.skin.apply_in_play, ReskinTiming::Now);
}

#[test]
fn the_skin_keys_and_settings_round_trip() {
    let mut s = Settings::default();
    s.hotkeys.next_skin = Some(plain("F9"));
    s.hotkeys.random_skin = None;
    s.skin.hotkeys_scope = SkinHotkeyScope::Menus;
    s.skin.hotkey_toast = false;
    let text = toml::to_string_pretty(&s).unwrap();
    assert!(text.contains("random_skin = \"\""), "{text}");
    assert!(text.contains("hotkeys_scope = \"menus\""), "{text}");
    assert!(text.contains("hotkey_toast = false"), "{text}");
    let loaded = file::from_toml_str(&text);
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.hotkeys.next_skin, Some(plain("F9")));
    assert_eq!(loaded.settings.hotkeys.random_skin, None);
    assert_eq!(
        loaded.settings.hotkeys.previous_skin,
        Hotkeys::default().previous_skin
    );
    assert_eq!(loaded.settings.skin.hotkeys_scope, SkinHotkeyScope::Menus);
    assert!(!loaded.settings.skin.hotkey_toast);

    let loaded = file::from_toml_str("[skin]\nhotkeys_scope = \"nowhere\"\n");
    assert_eq!(loaded.status, LoadStatus::Recovered);
    assert_eq!(
        loaded.settings.skin.hotkeys_scope,
        SkinHotkeyScope::Everywhere
    );
}

#[test]
fn the_rules_profile_loads_saves_and_defaults_to_lazer() {
    use slam_osu::RulesProfile;
    assert_eq!(Settings::default().gameplay.rules, RulesProfile::Lazer);
    let loaded = file::from_toml_str("[gameplay]\nrules = \"stable\"\n");
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.gameplay.rules, RulesProfile::Stable);
    let mut settings = Settings::default();
    settings.gameplay.rules = RulesProfile::Stable;
    let text = file::to_toml_string(&settings).unwrap();
    assert!(text.contains("rules = \"stable\""), "{text}");
    let again = file::from_toml_str(&text);
    assert_eq!(again.settings.gameplay.rules, RulesProfile::Stable);
}

#[test]
fn an_unknown_rules_profile_falls_back_to_lazer_with_a_warning() {
    use slam_osu::RulesProfile;
    let loaded = file::from_toml_str("[gameplay]\nrules = \"fancy\"\n");
    assert_eq!(loaded.settings.gameplay.rules, RulesProfile::Lazer);
    assert!(
        loaded.warnings.iter().any(|w| w.contains("gameplay.rules")),
        "{:?}",
        loaded.warnings
    );
}

#[test]
fn the_screenshot_key_defaults_to_f12_and_round_trips() {
    let mut s = Settings::default();
    assert_eq!(s.hotkeys.screenshot, Some(plain("F12")));
    let text = toml::to_string_pretty(&s).unwrap();
    assert!(text.contains("screenshot = \"F12\""), "{text}");
    s.hotkeys.screenshot = Some(plain("F8"));
    let loaded = file::from_toml_str(&toml::to_string_pretty(&s).unwrap());
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.hotkeys.screenshot, Some(plain("F8")));
    s.hotkeys.screenshot = None;
    let text = toml::to_string_pretty(&s).unwrap();
    assert!(text.contains("screenshot = \"\""), "{text}");
    let loaded = file::from_toml_str(&text);
    assert_eq!(loaded.settings.hotkeys.screenshot, None);
    // Absent from the file: the default.
    let loaded = file::from_toml_str("");
    assert_eq!(loaded.settings.hotkeys.screenshot, Some(plain("F12")));
}

#[test]
fn another_hotkey_on_f12_conflicts_with_the_screenshot_key() {
    let s = Settings::default();
    assert_eq!(
        s.key_conflict(KeySlot::ToggleMute, plain("F12")),
        Some(KeySlot::Screenshot)
    );
    // A file that sets both to F12 explicitly: the first in HOTKEY_NAMES order that finds
    // the conflict unbinds itself; toggle_fps comes first, so it is the one left unbound.
    let loaded = file::from_toml_str("[hotkeys]\ntoggle_fps = \"F12\"\nscreenshot = \"F12\"\n");
    assert_eq!(loaded.status, LoadStatus::Recovered);
    let h = loaded.settings.hotkeys;
    assert!(h.toggle_fps.is_none());
    assert_eq!(h.screenshot, Some(plain("F12")));
}

#[test]
fn a_file_without_the_screenshot_key_keeps_its_own_f12_hotkey() {
    let loaded = file::from_toml_str("[hotkeys]\ntoggle_fps = \"F12\"\n");
    assert_eq!(loaded.status, LoadStatus::Ok);
    let h = loaded.settings.hotkeys;
    assert_eq!(h.toggle_fps, Some(plain("F12")));
    assert!(h.screenshot.is_none());
}

#[test]
fn tab_shows_the_leaderboard_unless_the_player_has_it_elsewhere() {
    let slot = KeySlot::ToggleLeaderboard;
    let s = Settings::default();
    assert_eq!(s.key(slot), Some(plain("Tab")));
    assert!(Settings::key_allowed(slot, plain("Tab")));
    assert!(!Settings::key_allowed(KeySlot::ToggleFps, plain("Tab")));
    let loaded = file::from_toml_str("[hud]\nleaderboard = false\n");
    assert_eq!(loaded.status, LoadStatus::Ok);
    assert!(!loaded.settings.hud.leaderboard);
    assert_eq!(loaded.settings.key(slot), Some(plain("Tab")));
    // A file from before the key, with Tab in the bindings of a play.
    let old = "[input]\nbindings = [{ input = \"Tab\", action = \"left\" }]\n";
    let loaded = file::from_toml_str(old);
    assert_eq!(loaded.status, LoadStatus::Ok);
    assert_eq!(loaded.settings.key(slot), None);
}

#[test]
fn the_screenshot_format_and_quality_default_round_trip_and_clamp() {
    use crate::settings::ScreenshotFormat;

    let d = Settings::default();
    assert_eq!(d.general.screenshot_format, ScreenshotFormat::Jpeg);
    assert_eq!(d.general.screenshot_quality, 90);

    let mut s = Settings::default();
    s.general.screenshot_format = ScreenshotFormat::Png;
    s.general.screenshot_quality = 42;
    let text = file::to_toml_string(&s).unwrap();
    assert!(text.contains("screenshot_format = \"png\""), "{text}");
    let loaded = file::from_toml_str(&text);
    assert_eq!(loaded.status, LoadStatus::Ok);
    assert_eq!(
        loaded.settings.general.screenshot_format,
        ScreenshotFormat::Png
    );
    assert_eq!(loaded.settings.general.screenshot_quality, 42);

    for (written, expected) in [(0, 1), (500, 100), (-3, 1), (100, 100)] {
        let loaded = file::from_toml_str(&format!("[general]\nscreenshot_quality = {written}\n"));
        assert_eq!(
            loaded.settings.general.screenshot_quality, expected,
            "{written}"
        );
    }
    let bad = file::from_toml_str("[general]\nscreenshot_format = \"bmp\"\n");
    assert_eq!(bad.status, LoadStatus::Recovered);
    assert_eq!(
        bad.settings.general.screenshot_format,
        ScreenshotFormat::Jpeg
    );
}

#[test]
fn rates_below_the_minimums_are_clamped_up_when_read() {
    let low = file::from_toml_str("[frame]\nupdate_hz = 10\ndraw = 1.0\nmenu_draw = 1\n");
    assert_eq!(low.status, LoadStatus::Ok, "{:?}", low.warnings);
    assert_eq!(low.settings.frame.update_hz, 250.0);
    assert_eq!(low.settings.frame.draw, DrawRate::Hz(30.0));
    assert_eq!(low.settings.frame.menu_draw, DrawRate::Hz(30.0));
    // At and above the minimums nothing changes; unlimited stays.
    let ok =
        file::from_toml_str("[frame]\nupdate_hz = 250\ndraw = 30\nmenu_draw = \"unlimited\"\n");
    assert_eq!(ok.settings.frame.update_hz, 250.0);
    assert_eq!(ok.settings.frame.draw, DrawRate::Hz(30.0));
    assert_eq!(ok.settings.frame.menu_draw, DrawRate::Unlimited);
    // The setter's check refuses what the file would have raised.
    assert!(DrawRate::Hz(29.0).validate().is_err());
    assert!(DrawRate::Hz(30.0).validate().is_ok());
}

#[test]
fn toolbar_customization_round_trips_alongside_explicit_pin_style() {
    let source = r#"
[general]
pinned_style = "icons"
pinned_settings = ["audio-menu-music", "audio-master-volume"]
toolbar_order = ["clock", "split", "pin:audio-master-volume", "pin:audio-menu-music"]
[general.pinned_icons]
audio-menu-music = 3
"#;
    let loaded = file::from_toml_str(source);
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.general.pinned_style, PinnedStyle::Icons);
    assert_eq!(loaded.settings.general.pinned_icons["audio-menu-music"], 3);
    let saved = file::to_toml_string(&loaded.settings).unwrap();
    let reloaded = file::from_toml_str(&saved);
    assert_eq!(reloaded.status, LoadStatus::Ok, "{:?}", reloaded.warnings);
    assert_eq!(reloaded.settings.general, loaded.settings.general);
    assert_eq!(
        file::from_toml_str("[general]\npinned_settings = [\"audio-menu-music\"]")
            .settings
            .general
            .pinned_style,
        PinnedStyle::Menu
    );
}

#[test]
fn offset_per_device_defaults_on_and_the_table_round_trips() {
    let missing = file::from_toml_str("[timing]\nglobal_offset_ms = 3\n");
    assert_eq!(missing.status, LoadStatus::Ok, "{:?}", missing.warnings);
    assert!(missing.settings.timing.offset_per_device);
    assert!(missing.settings.timing.device_offsets.is_empty());

    let mut s = Settings::default();
    s.timing.offset_per_device = false;
    s.timing
        .device_offsets
        .insert("pipewire:alsa_output.usb-X.analog-stereo".into(), 20.0);
    s.timing
        .device_offsets
        .insert("wasapi-shared:{0.0.0}.{a-b}".into(), -7.0);
    let text = file::to_toml_string(&s).unwrap();
    assert!(text.contains("[timing.device_offsets]"), "{text}");
    assert!(
        text.contains("\"pipewire:alsa_output.usb-X.analog-stereo\" = 20.0"),
        "{text}"
    );
    let loaded = file::from_toml_str(&text);
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.timing, s.timing);
}

#[test]
fn bad_device_offsets_are_skipped_with_a_warning() {
    let loaded = file::from_toml_str(
        r#"
[timing]
offset_per_device = true
[timing.device_offsets]
"pipewire:a" = 12
"pipewire:b" = 900.0
"pipewire:c" = "loud"
"pipewire:d" = -5.5
"#,
    );
    let offsets = &loaded.settings.timing.device_offsets;
    assert_eq!(offsets.len(), 2, "{offsets:?}");
    assert_eq!(offsets["pipewire:a"], 12.0);
    assert_eq!(offsets["pipewire:d"], -5.5);
    for key in ["pipewire:b", "pipewire:c"] {
        assert!(
            loaded.warnings.iter().any(|w| w.contains(key)),
            "{key}: {:?}",
            loaded.warnings
        );
    }
    let not_a_table = file::from_toml_str("[timing]\ndevice_offsets = 3\n");
    assert!(not_a_table.settings.timing.device_offsets.is_empty());
    assert!(
        not_a_table
            .warnings
            .iter()
            .any(|w| w.starts_with("timing.device_offsets"))
    );
}

#[test]
fn the_effective_offset_follows_the_flag_and_the_entry() {
    let mut t = super::model::Timing {
        global_offset_ms: 5.0,
        ..Default::default()
    };
    t.device_offsets.insert("pipewire:a".into(), 20.0);
    // On and set: the entry; on and absent: the global one.
    assert_eq!(t.effective_offset("pipewire:a"), 20.0);
    assert_eq!(t.effective_offset("pipewire:b"), 5.0);
    assert_eq!(t.effective_offset(""), 5.0);
    // Off: always the global one.
    t.offset_per_device = false;
    assert_eq!(t.effective_offset("pipewire:a"), 5.0);
}

#[test]
fn toolbar_layout_and_grid_round_trip_and_validate() {
    let source = r#"
[general]
pinned_settings = ["audio-menu-music"]
toolbar_grid_snap = false
toolbar_grid_size = 32

[general.toolbar_layout]
clock = { anchor = "right", offset = -48.0 }
home = { anchor = "centre", offset = 12.5 }
"pin:audio-menu-music" = { anchor = "left", offset = 200.0 }
"#;
    let loaded = file::from_toml_str(source);
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    let general = &loaded.settings.general;
    assert!(!general.toolbar_grid_snap);
    assert_eq!(general.toolbar_grid_size, 32.0);
    assert_eq!(general.toolbar_layout.len(), 3);
    assert_eq!(general.toolbar_layout["clock"].anchor, "right");
    assert_eq!(general.toolbar_layout["clock"].offset, -48.0);
    let saved = file::to_toml_string(&loaded.settings).unwrap();
    let reloaded = file::from_toml_str(&saved);
    assert_eq!(
        reloaded.status,
        LoadStatus::Ok,
        "{saved}: {:?}",
        reloaded.warnings
    );
    assert_eq!(reloaded.settings.general, loaded.settings.general);
    // Defaults: snap on, 16 units, no entries (and none written).
    let defaults = Settings::default().general;
    assert!(defaults.toolbar_grid_snap);
    assert_eq!(defaults.toolbar_grid_size, 16.0);
    assert!(defaults.toolbar_layout.is_empty());
    assert!(
        !file::to_toml_string(&Settings::default())
            .unwrap()
            .contains("toolbar_layout")
    );
    assert_toolbar_float_setting("toolbar_grid_size", 16.0, 24.0, 4.0, 64.0, |s| {
        s.general.toolbar_grid_size
    });
}

#[test]
fn unknown_or_invalid_toolbar_layout_entries_are_ignored_with_a_warning() {
    let source = r#"
[general.toolbar_layout]
clock = { anchor = "right", offset = -10.0 }
volume-knob = { anchor = "left", offset = 1.0 }
home = { anchor = "middle", offset = 1.0 }
settings = { anchor = "left", offset = 1.0e9 }
"pin:not-pinned" = { anchor = "left", offset = 1.0 }
notifications = "left"
"#;
    let loaded = file::from_toml_str(source);
    assert_eq!(loaded.status, LoadStatus::Recovered);
    let layout = &loaded.settings.general.toolbar_layout;
    assert_eq!(layout.keys().collect::<Vec<_>>(), ["clock"]);
    for name in [
        "volume-knob",
        "home",
        "settings",
        "pin:not-pinned",
        "notifications",
    ] {
        assert!(
            loaded
                .warnings
                .iter()
                .any(|w| w.starts_with("general.toolbar_layout") && w.contains(name)),
            "{name}: {:?}",
            loaded.warnings
        );
    }
}

#[test]
fn the_old_pill_position_becomes_the_pills_entry_and_is_no_longer_written() {
    let loaded = file::from_toml_str("[general]\ntoolbar_player_position = 0.75\n");
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    let slot = &loaded.settings.general.toolbar_layout["player"];
    assert_eq!(slot.anchor, "centre");
    assert!((slot.offset - 160.0).abs() < 0.01, "{slot:?}");
    let saved = file::to_toml_string(&loaded.settings).unwrap();
    assert!(!saved.contains("toolbar_player_position"), "{saved}");
    // The middle is the default arrangement: no entry. An explicit entry wins.
    let middle = file::from_toml_str("[general]\ntoolbar_player_position = 0.5\n");
    assert!(middle.settings.general.toolbar_layout.is_empty());
    let both = file::from_toml_str(
        "[general]\ntoolbar_player_position = 0.1\n[general.toolbar_layout]\nplayer = { anchor = \"left\", offset = 5.0 }\n",
    );
    assert_eq!(
        both.settings.general.toolbar_layout["player"].anchor,
        "left"
    );
}

#[test]
fn the_filter_row_settings_default_to_everything_and_round_trip() {
    use slam_ui::song_select::{GroupMode, STAR_MAX, SortMode};
    let defaults = Settings::default().song_select;
    assert_eq!(defaults.sort, SortMode::Artist);
    assert_eq!(defaults.group, GroupMode::None);
    assert_eq!(defaults.collection, "");
    assert_eq!((defaults.star_min, defaults.star_max), (0.0, STAR_MAX));
    let mut settings = Settings::default();
    settings.song_select.sort = SortMode::Stars;
    settings.song_select.group = GroupMode::Artist;
    settings.song_select.collection = "Мои \"любимые\"".to_owned();
    settings.song_select.star_min = 2.5;
    settings.song_select.star_max = 6.0;
    let text = file::to_toml_string(&settings).unwrap();
    assert!(text.contains("sort = \"stars\""), "{text}");
    assert!(text.contains("group = \"artist\""), "{text}");
    let loaded = file::from_toml_str(&text);
    assert_eq!(loaded.status, LoadStatus::Ok, "{:?}", loaded.warnings);
    assert_eq!(loaded.settings, settings);
}

#[test]
fn bad_filter_row_settings_are_recovered() {
    use slam_ui::song_select::{GroupMode, SortMode};
    let bad = file::from_toml_str("[song_select]\nsort = \"size\"\ngroup = \"x\"\n");
    assert_eq!(bad.status, LoadStatus::Recovered);
    assert_eq!(bad.settings.song_select.sort, SortMode::Artist);
    assert_eq!(bad.settings.song_select.group, GroupMode::None);
    assert!(
        bad.warnings
            .iter()
            .any(|w| w.starts_with("song_select.sort"))
    );
    // Stars out of range are recovered; between steps they snap; low never above high.
    let bad = file::from_toml_str("[song_select]\nstar_min = 11.0\n");
    assert_eq!(bad.status, LoadStatus::Recovered);
    assert_eq!(bad.settings.song_select.star_min, 0.0);
    let snapped = file::from_toml_str("[song_select]\nstar_min = 4.2\nstar_max = 3.0\n");
    // The range is kept in hundredths of a star (the half stars it held before stay as they
    // were), and the top never goes under the bottom.
    assert_eq!(snapped.settings.song_select.star_min, 4.2);
    assert_eq!(snapped.settings.song_select.star_max, 4.2);
    let halves = file::from_toml_str("[song_select]\nstar_min = 1.5\nstar_max = 4.456\n");
    assert_eq!(halves.settings.song_select.star_min, 1.5);
    assert_eq!(halves.settings.song_select.star_max, 4.46);
    // An integer is a number of stars too.
    let whole = file::from_toml_str("[song_select]\nstar_min = 2\nstar_max = 5\n");
    assert_eq!(whole.status, LoadStatus::Ok, "{:?}", whole.warnings);
    assert_eq!(whole.settings.song_select.star_max, 5.0);
}

#[test]
fn the_star_range_runs_to_ten_and_an_old_seven_means_no_limit() {
    use slam_ui::song_select::STAR_MAX;
    assert_eq!(STAR_MAX, 10.0);
    // Written before version 2: 7 was the top of the slider, "no limit".
    let old = file::from_toml_str("version = 1\n[song_select]\nstar_min = 1.5\nstar_max = 7.0\n");
    assert_eq!(old.status, LoadStatus::Ok, "{:?}", old.warnings);
    assert_eq!(old.settings.song_select.star_min, 1.5);
    assert_eq!(old.settings.song_select.star_max, STAR_MAX);
    // A narrower old limit is kept, and so is a 7 chosen now.
    let kept = file::from_toml_str("version = 1\n[song_select]\nstar_max = 5.5\n");
    assert_eq!(kept.settings.song_select.star_max, 5.5);
    let new = file::from_toml_str("version = 2\n[song_select]\nstar_max = 7.0\n");
    assert_eq!(new.settings.song_select.star_max, 7.0);
    // Anywhere up to 10 is valid; past it is recovered to the default.
    let nine = file::from_toml_str("version = 2\n[song_select]\nstar_min = 9.0\nstar_max = 9.5\n");
    assert_eq!(nine.status, LoadStatus::Ok, "{:?}", nine.warnings);
    assert_eq!(nine.settings.song_select.star_max, 9.5);
    let over = file::from_toml_str("version = 2\n[song_select]\nstar_max = 12.0\n");
    assert_eq!(over.status, LoadStatus::Recovered);
    // A file with no version is version 1, and its default top reads as no limit.
    let none = file::from_toml_str("[song_select]\nstar_max = 7\n");
    assert_eq!(none.settings.song_select.star_max, STAR_MAX);
}

#[test]
fn a_sounds_settings_survive_the_file_and_untouched_ones_are_not_written() {
    use super::{SoundSettings, SoundSource};
    let mut s = Settings::default();
    let plain = file::to_toml_string(&s).unwrap();
    assert!(!plain.contains("audio.sounds"), "{plain}");
    s.audio.edit_sound("click", |c| {
        c.source = Some(SoundSource::File);
        c.file = Some("my click.wav".to_owned());
        c.volume = 1.5;
        c.pitch = -2.0;
        c.length = 0.5;
    });
    s.audio.edit_sound("hover", |h| h.on = false);
    s.audio.menu_sounds_volume = 0.8;
    // Back as it came: no entry is left.
    s.audio.edit_sound("rank", |r| r.pitch = 3.0);
    s.audio
        .edit_sound("rank", |r| *r = SoundSettings::default());
    assert_eq!(s.audio.sounds.len(), 2);
    let text = file::to_toml_string(&s).unwrap();
    let loaded = file::from_toml_str(&text);
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    assert_eq!(loaded.settings.audio, s.audio);
}

#[test]
fn bad_sound_settings_warn_and_take_the_default() {
    let loaded = file::from_toml_str(
        r#"
[audio.sounds]
harp = { on = false }
click = { source = "radio", volume = 9.0, file = "../../secret.wav" }
erase = { file = "C:drum.wav" }
hover = { on = false, colour = 3 }
back = 7
"#,
    );
    let audio = &loaded.settings.audio;
    assert_eq!(audio.sounds.keys().collect::<Vec<_>>(), ["hover"]);
    assert!(!audio.sound("hover").on);
    for part in [
        "harp",
        "click.source",
        "click.volume",
        "click.file",
        "erase.file",
        "colour",
        "back",
    ] {
        assert!(
            loaded.warnings.iter().any(|w| w.contains(part)),
            "{part}: {:?}",
            loaded.warnings
        );
    }
}

#[test]
fn practice_and_its_key_default_on_and_round_trip() {
    let s = Settings::default();
    assert!(s.gameplay.practice);
    assert_eq!(s.key(KeySlot::Practice), Some(plain("LShift")));
    let mut s = s;
    s.gameplay.practice = false;
    assert!(s.bind_key(KeySlot::Practice, plain("P")));
    let loaded = file::from_toml_str(&file::to_toml_string(&s).unwrap());
    assert_eq!(loaded.status, LoadStatus::Ok);
    assert!(!loaded.settings.gameplay.practice);
    assert_eq!(loaded.settings.key(KeySlot::Practice), Some(plain("P")));
    // Unbound stays unbound.
    s.clear_key(KeySlot::Practice);
    let loaded = file::from_toml_str(&file::to_toml_string(&s).unwrap());
    assert_eq!(loaded.settings.key(KeySlot::Practice), None);
    // A file from before the key, with Shift elsewhere, keeps its own.
    let loaded = file::from_toml_str("[hotkeys]\ntoggle_fps = \"LShift\"\n");
    assert_eq!(loaded.status, LoadStatus::Ok);
    assert_eq!(loaded.settings.hotkeys.toggle_fps, Some(plain("LShift")));
    assert_eq!(loaded.settings.key(KeySlot::Practice), None);
}

/// The song select's keys and the play's interface key: lazer's defaults, bindable, F1 too
/// (a key of the play's own), and kept or left out by an older file as the others are.
#[test]
fn the_song_select_and_interface_keys_default_to_lazers_and_round_trip() {
    let s = Settings::default();
    assert_eq!(s.key(KeySlot::ToggleMods), Some(plain("F1")));
    assert_eq!(s.key(KeySlot::RandomBeatmap), Some(plain("F2")));
    assert_eq!(s.key(KeySlot::BeatmapOptions), Some(plain("F3")));
    assert_eq!(
        s.key(KeySlot::ToggleHud),
        keys::combo_from_name("Shift+Tab")
    );
    assert!(Settings::key_allowed(KeySlot::ToggleMods, plain("F1")));
    assert!(!Settings::key_allowed(KeySlot::ToggleFps, plain("F1")));
    let mut s = s;
    assert!(s.bind_key(KeySlot::RandomBeatmap, plain("F6")));
    s.clear_key(KeySlot::ToggleHud);
    let loaded = file::from_toml_str(&file::to_toml_string(&s).unwrap());
    assert_eq!(loaded.status, LoadStatus::Ok);
    assert_eq!(
        loaded.settings.key(KeySlot::RandomBeatmap),
        Some(plain("F6"))
    );
    assert_eq!(loaded.settings.key(KeySlot::ToggleHud), None);
    // A file from before them, with F2 on another hotkey, keeps its own.
    let loaded = file::from_toml_str("[hotkeys]\ntoggle_fps = \"F2\"\n");
    assert_eq!(loaded.status, LoadStatus::Ok);
    assert_eq!(loaded.settings.hotkeys.toggle_fps, Some(plain("F2")));
    assert_eq!(loaded.settings.key(KeySlot::RandomBeatmap), None);
    assert_eq!(loaded.settings.key(KeySlot::ToggleMods), Some(plain("F1")));
}

/// The music goes quieter in an inactive window by default, to a quarter as in lazer.
#[test]
fn the_inactive_windows_music_defaults_on_and_round_trips() {
    let mut s = Settings::default();
    assert!(s.audio.quieter_unfocused);
    assert_eq!(s.audio.unfocused_volume, 0.25);
    s.audio.quieter_unfocused = false;
    s.audio.unfocused_volume = 0.5;
    let loaded = file::from_toml_str(&file::to_toml_string(&s).unwrap());
    assert_eq!(loaded.status, LoadStatus::Ok);
    assert!(!loaded.settings.audio.quieter_unfocused);
    assert_eq!(loaded.settings.audio.unfocused_volume, 0.5);
}

#[test]
fn stables_interface_is_read_back_and_takes_the_screens_with_it() {
    use super::model::{MenuStyle, SkipButtonStyle, UiStyle};
    use slam_ui::results::choice::ResultsChoice;
    let loaded = file::from_toml_str("[general]\nui_style = \"stable\"\n");
    assert_eq!(loaded.settings.general.ui_style, UiStyle::Stable);
    let mut settings = Settings::default();
    UiStyle::Stable.apply_to(&mut settings);
    assert_eq!(settings.general.ui_style, UiStyle::Stable);
    assert_eq!(settings.general.menu_style, MenuStyle::Stable);
    assert_eq!(settings.gameplay.pause_menu_style, PauseMenuStyle::Stable);
    assert_eq!(settings.gameplay.skip_button, SkipButtonStyle::Skin);
    assert_eq!(settings.results.choice(), ResultsChoice::Stable);
    let text = file::to_toml_string(&settings).unwrap();
    assert!(text.contains("ui_style = \"stable\""), "{text}");
    // And back to SLAM's.
    UiStyle::Slam.apply_to(&mut settings);
    assert_eq!(settings.general.menu_style, MenuStyle::Slam);
    assert_eq!(settings.gameplay.pause_menu_style, PauseMenuStyle::Slam);
    assert_eq!(settings.gameplay.skip_button, SkipButtonStyle::Slam);
    assert_eq!(settings.results.choice(), ResultsChoice::Slam);
}
