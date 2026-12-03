//! Lookup behaviour of `Skin` and `SkinChain` on skins built in a temporary directory.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use slam_formats::skin_ini::{Rgba, SkinVersion};
use slam_skin::registry::FontPrefixes;
use slam_skin::{AnimationOptions, ImageCheck, Skin, SkinChain, SkinSource, registry};

/// A temporary skin folder, removed on drop.
struct TempSkin(PathBuf);

impl TempSkin {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "slam-skin-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn with(self, files: &[&str]) -> Self {
        for f in files {
            self.write(f, b"x");
        }
        self
    }

    fn write(&self, rel: &str, bytes: &[u8]) {
        let path = self.0.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn ini(self, text: &str) -> Self {
        self.write("skin.ini", text.as_bytes());
        self
    }

    fn load(&self) -> Skin {
        Skin::load(&self.0).unwrap()
    }
}

impl Drop for TempSkin {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn file_name(p: &Path) -> String {
    p.file_name().unwrap().to_string_lossy().into_owned()
}

fn anim_opts(sep: &str) -> AnimationOptions<'_> {
    AnimationOptions {
        animatable: true,
        looping: true,
        apply_config_frame_rate: false,
        separator: sep,
    }
}

#[test]
fn not_a_directory() {
    let dir = TempSkin::new().with(&["a.png"]);
    assert!(Skin::load(dir.0.join("a.png")).is_err());
    assert!(Skin::load(dir.0.join("missing")).is_err());
}

#[test]
fn missing_ini_means_latest() {
    let dir = TempSkin::new().with(&["hitcircle.png"]);
    let skin = dir.load();
    assert!(!skin.has_ini());
    assert_eq!(skin.version(), SkinVersion::LATEST);
    assert!(skin.is_latest_version());
}

#[test]
fn ini_is_found_case_insensitively() {
    let dir = TempSkin::new().ini("[General]\nVersion: 1.5\nName: x\n");
    fs::rename(dir.0.join("skin.ini"), dir.0.join("Skin.INI")).unwrap();
    let skin = dir.load();
    assert!(skin.has_ini());
    assert_eq!(skin.version(), SkinVersion::new(15, 1));
    assert!(!skin.is_latest_version());
}

#[test]
fn ini_without_version_is_v1_and_warnings_are_kept() {
    let dir = TempSkin::new().ini("[Colours]\nCombo1: 1,2\n");
    let skin = dir.load();
    assert_eq!(skin.version(), SkinVersion::V1);
    assert_eq!(skin.warnings().len(), 1);
}

#[test]
fn prefers_2x_and_reports_scale() {
    let dir = TempSkin::new().with(&["hitcircle.png", "hitcircle@2x.png", "cursor.png"]);
    let skin = dir.load();
    let hc = skin.texture("hitcircle").unwrap();
    assert_eq!(
        (file_name(&hc.path).as_str(), hc.scale),
        ("hitcircle@2x.png", 2.0)
    );
    let cursor = skin.texture("cursor").unwrap();
    assert_eq!(
        (file_name(&cursor.path).as_str(), cursor.scale),
        ("cursor.png", 1.0)
    );
    assert!(skin.texture("nothing").is_none());
    assert!(skin.texture("").is_none());
}

#[test]
fn texture_2x_wins_over_1x_even_with_other_extension() {
    let dir = TempSkin::new().with(&["a.png", "a@2x.jpg"]);
    let t = dir.load().texture("a").unwrap();
    assert_eq!((file_name(&t.path).as_str(), t.scale), ("a@2x.jpg", 2.0));
}

#[test]
fn png_before_jpg_and_jpg_fallback() {
    let dir = TempSkin::new().with(&["both.png", "both.jpg", "only.jpg"]);
    let skin = dir.load();
    assert_eq!(file_name(&skin.texture("both").unwrap().path), "both.png");
    assert_eq!(file_name(&skin.texture("only").unwrap().path), "only.jpg");
}

#[test]
fn name_with_extension_and_2x_in_name() {
    let dir = TempSkin::new().with(&["a.png", "a@2x.png"]);
    let skin = dir.load();
    // An explicit extension is kept, and `@2x` inside the name is stripped like stable does.
    assert_eq!(skin.texture("a.png").unwrap().scale, 2.0);
    assert_eq!(skin.texture("a@2x").unwrap().scale, 2.0);
    assert_eq!(skin.texture("a@2x.png").unwrap().scale, 2.0);
}

#[test]
fn case_insensitive_names_and_subfolders() {
    let dir = TempSkin::new().with(&["HitCircle.PNG", "Fonts/Default-0@2x.png"]);
    let skin = dir.load();
    assert!(skin.texture("hitcircle").is_some());
    assert!(skin.texture("HITCIRCLE").is_some());
    // Backslash prefixes from skin.ini resolve to subfolders.
    let t = skin.texture("fonts\\default-0").unwrap();
    assert_eq!(t.scale, 2.0);
    assert!(skin.texture("fonts/default-0").is_some());
    assert!(skin.file("FONTS\\DEFAULT-0@2X.PNG").is_some());
}

#[test]
fn font_prefix_with_folder() {
    let dir = TempSkin::new()
        .ini("[Fonts]\nHitCirclePrefix: fonts\\default\n")
        .with(&["fonts/default-1.png"]);
    let skin = dir.load();
    assert_eq!(skin.hit_circle_prefix(), "fonts\\default");
    let name = format!("{}-1", skin.hit_circle_prefix());
    assert!(skin.texture(&name).is_some());
    // Pattern files of the prefix folder are not reported as unknown.
    assert!(
        skin.unknown_files().is_empty(),
        "{:?}",
        skin.unknown_files()
    );
}

#[test]
fn animation_collects_frames_until_first_gap() {
    let dir = TempSkin::new().with(&[
        "hit300-0.png",
        "hit300-1@2x.png",
        "hit300-2.png",
        "hit300-4.png",
        "hit300.png",
    ]);
    let anim = dir.load().animation("hit300", anim_opts("-")).unwrap();
    assert_eq!(anim.frames.len(), 3);
    assert_eq!(file_name(&anim.frames[1].path), "hit300-1@2x.png");
    assert!(anim.looping);
    assert!(!anim.is_static());
}

#[test]
fn animation_falls_back_to_static() {
    let dir = TempSkin::new().with(&["hit300.png", "other-1.png"]);
    let skin = dir.load();
    let a = skin.animation("hit300", anim_opts("-")).unwrap();
    assert!(a.is_static());
    // Frames must start at index 0.
    assert!(skin.animation("other", anim_opts("-")).is_none());
    // Not animatable: frames are ignored.
    let dir = TempSkin::new().with(&["x-0.png", "x-1.png", "x.png"]);
    let a = dir
        .load()
        .animation("x", AnimationOptions::default())
        .unwrap();
    assert_eq!(file_name(&a.frames[0].path), "x.png");
    assert!(a.is_static());
    let dir = TempSkin::new().with(&["x-0.png"]);
    assert!(
        dir.load()
            .animation("x", AnimationOptions::default())
            .is_none()
    );
}

#[test]
fn slider_ball_has_no_separator() {
    let dir = TempSkin::new().with(&[
        "sliderb0.png",
        "sliderb1.png",
        "sliderb2@2x.png",
        "sliderb-nd.png",
    ]);
    let skin = dir.load();
    assert_eq!(
        skin.animation("sliderb", anim_opts(""))
            .unwrap()
            .frames
            .len(),
        3
    );
    // With the default separator there are no frames and no static `sliderb`.
    assert!(skin.animation("sliderb", anim_opts("-")).is_none());
}

#[test]
fn frame_length_rules() {
    let dir = TempSkin::new()
        .with(&["a-0.png", "a-1.png", "a-2.png", "a-3.png"])
        .ini("[General]\nAnimationFramerate: 24\n");
    let skin = dir.load();
    let sixty = 1000.0 / 60.0;
    // Not applying the config rate: always 60 fps.
    assert_eq!(
        skin.animation("a", anim_opts("-")).unwrap().frame_length_ms,
        sixty
    );
    let apply = AnimationOptions {
        apply_config_frame_rate: true,
        ..anim_opts("-")
    };
    // `1000f / 24` in single precision.
    assert_eq!(
        skin.animation("a", apply).unwrap().frame_length_ms,
        f64::from(1000f32 / 24.0)
    );
    // No framerate, or one that is not positive: spread over the frame count.
    for ini in [
        "",
        "[General]\nAnimationFramerate: 0\n",
        "[General]\nAnimationFramerate: -5\n",
    ] {
        let dir = TempSkin::new()
            .with(&["a-0.png", "a-1.png", "a-2.png", "a-3.png"])
            .ini(ini);
        assert_eq!(
            dir.load().animation("a", apply).unwrap().frame_length_ms,
            f64::from(1000f32 / 4.0),
            "{ini:?}"
        );
    }
}

#[test]
fn sample_extension_order_and_fallback_names() {
    let dir = TempSkin::new().with(&[
        "a.ogg",
        "a.mp3",
        "b.mp3",
        "b.ogg",
        "c.ogg",
        "d.wav",
        "d.mp3",
        "exact.WAV",
        "Gameplay/e.wav",
        "f.wav",
    ]);
    let skin = dir.load();
    assert_eq!(file_name(&skin.sample("a").unwrap()), "a.mp3");
    assert_eq!(file_name(&skin.sample("b").unwrap()), "b.mp3");
    assert_eq!(file_name(&skin.sample("c").unwrap()), "c.ogg");
    assert_eq!(file_name(&skin.sample("d").unwrap()), "d.wav");
    assert_eq!(file_name(&skin.sample("EXACT").unwrap()), "exact.WAV");
    assert_eq!(file_name(&skin.sample("d.mp3").unwrap()), "d.mp3");
    assert!(skin.sample("zzz").is_none());
    // The full name wins, the last segment is the fallback.
    assert!(skin.sample("Gameplay/e").is_some());
    assert_eq!(file_name(&skin.sample("Gameplay/f").unwrap()), "f.wav");
    assert_eq!(file_name(&skin.sample("Gameplay/e").unwrap()), "e.wav");
}

#[test]
fn config_defaults_and_values() {
    let skin = TempSkin::new().load();
    assert_eq!(skin.hit_circle_prefix(), "default");
    assert_eq!(skin.hit_circle_overlap(), -2.0);
    assert_eq!(skin.score_prefix(), "score");
    assert_eq!(skin.combo_prefix(), "score");
    assert_eq!(skin.score_overlap(), 0.0);
    assert_eq!(skin.animation_framerate(), None);
    assert!(skin.cursor_rotate() && skin.cursor_centre() && skin.cursor_expand());
    assert!(skin.cursor_trail_rotate() && skin.hit_circle_overlay_above_number());
    assert!(skin.spinner_frequency_modulate() && skin.layered_hit_sounds());
    assert!(!skin.allow_slider_ball_tint() && !skin.spinner_no_blink());
    assert_eq!(skin.slider_ball_flip(), None);
    assert_eq!(skin.slider_border(), None);
    assert_eq!(skin.slider_track_override(), None);
    assert_eq!(skin.slider_ball_colour(), Rgba::rgb(255, 255, 255));
    assert_eq!(skin.combo_colours().len(), 4);

    let skin = TempSkin::new()
        .ini(
            "[General]\nCursorRotate: 0\nCursorExpand: false\nCursorCentre: 2\nLayeredHitSounds: 0\n\
             AllowSliderBallTint: TRUE\nSliderBallFlip: 1\nSpinnerNoBlink: 1\nCursorTrailRotate: abc\n\
             HitCircleOverlayAboveNumer: 0\nAnimationFramerate: 30\n\
             [Fonts]\nHitCircleOverlap: 4.5\nScorePrefix: sc\n\
             [Colours]\nSliderBorder: 1,2,3\nSliderTrackOverride: 4,5,6\nCombo1: 9,9,9\n",
        )
        .load();
    assert!(!skin.cursor_rotate());
    assert!(!skin.cursor_expand());
    assert!(skin.cursor_centre());
    assert!(!skin.layered_hit_sounds());
    assert!(skin.allow_slider_ball_tint());
    assert_eq!(skin.slider_ball_flip(), Some(true));
    assert!(skin.spinner_no_blink());
    // Unparsable booleans fall back to the default.
    assert!(skin.cursor_trail_rotate());
    // The typo'd key is honoured when the correct one is absent.
    assert!(!skin.hit_circle_overlay_above_number());
    assert_eq!(skin.animation_framerate(), Some(30));
    assert_eq!(skin.hit_circle_overlap(), 4.5);
    assert_eq!(skin.score_prefix(), "sc");
    assert_eq!(skin.slider_border(), Some(Rgba::rgb(1, 2, 3)));
    assert_eq!(skin.slider_track_override(), Some(Rgba::rgb(4, 5, 6)));
    assert_eq!(skin.combo_colours(), [Rgba::rgb(9, 9, 9)]);
}

#[test]
fn bool_conversion_matches_lazer() {
    let skin = TempSkin::new()
        .ini("[General]\nA: True\nB: false\nC: 2\nD: -1\nE: 0\nF: yes\nG: 1.0\nH:\n")
        .load();
    assert_eq!(skin.setting_bool("A"), Some(true));
    assert_eq!(skin.setting_bool("B"), Some(false));
    assert_eq!(skin.setting_bool("C"), Some(true));
    assert_eq!(skin.setting_bool("D"), Some(true));
    assert_eq!(skin.setting_bool("E"), Some(false));
    assert_eq!(skin.setting_bool("F"), None);
    assert_eq!(skin.setting_bool("G"), None);
    assert_eq!(skin.setting_bool("H"), None);
    assert_eq!(skin.setting_bool("missing"), None);
}

#[test]
fn unknown_files_listing() {
    let dir = TempSkin::new().ini("[General]\n").with(&[
        "hitcircle@2x.png",
        "default-3.png",
        "hit300-2.png",
        "sliderb4.jpg",
        "normal-hitnormal.wav",
        "normal-hitnormal2.wav",
        "spinnerspin.ogg",
        "menu-background.jpg",
        "ranking-S.png",
        "readme.txt",
        "sub/extra.png",
    ]);
    let skin = dir.load();
    assert_eq!(skin.unknown_files(), ["sub/extra.png"]);
}

#[test]
fn chain_falls_back_per_texture_and_sample() {
    let user = TempSkin::new().with(&["hitcircle.png", "normal-hitnormal.wav"]);
    let default = TempSkin::new().with(&[
        "hitcircle@2x.png",
        "hitcircleoverlay@2x.png",
        "normal-hitnormal.wav",
        "normal-hitwhistle.wav",
    ]);
    let chain = SkinChain::new(Some(user.load()), default.load());

    let hc = chain.texture("hitcircle").unwrap();
    assert_eq!(hc.source, SkinSource::User);
    assert_eq!(hc.value.scale, 1.0);
    let overlay = chain.texture("hitcircleoverlay").unwrap();
    assert_eq!(overlay.source, SkinSource::Default);
    assert!(chain.texture("zzz").is_none());

    assert_eq!(
        chain.sample("normal-hitnormal").unwrap().source,
        SkinSource::User
    );
    assert_eq!(
        chain.sample("normal-hitwhistle").unwrap().source,
        SkinSource::Default
    );

    let no_user = SkinChain::new(None, default.load());
    assert_eq!(
        no_user.texture("hitcircle").unwrap().source,
        SkinSource::Default
    );
    assert_eq!(no_user.skin(SkinSource::User).root(), default.0);
}

#[test]
fn chain_animation_comes_from_one_provider() {
    // The user skin has frame 0 only; the default has three frames. All frames come from the user.
    let user = TempSkin::new().with(&["hit300-0.png"]);
    let default = TempSkin::new().with(&["hit300-0.png", "hit300-1.png", "hit300-2.png"]);
    let chain = SkinChain::new(Some(user.load()), default.load());
    let a = chain.animation("hit300", anim_opts("-")).unwrap();
    assert_eq!(a.source, SkinSource::User);
    assert_eq!(a.value.frames.len(), 1);

    // A user skin with only the static texture also wins over a default animation.
    let user = TempSkin::new().with(&["hit300.png"]);
    let chain = SkinChain::new(Some(user.load()), default.load());
    let a = chain.animation("hit300", anim_opts("-")).unwrap();
    assert_eq!(a.source, SkinSource::User);
    assert!(a.value.is_static());

    // Nothing in the user skin: the default is used.
    let user = TempSkin::new().with(&["unrelated.png"]);
    let chain = SkinChain::new(Some(user.load()), default.load());
    let a = chain.animation("hit300", anim_opts("-")).unwrap();
    assert_eq!(a.source, SkinSource::Default);
    assert_eq!(a.value.frames.len(), 3);
    assert!(chain.animation("nope", anim_opts("-")).is_none());
}

#[test]
fn chain_config_and_provider() {
    let user = TempSkin::new()
        .ini("[Fonts]\nHitCirclePrefix: u\n")
        .with(&["hitcircle.png"]);
    let default = TempSkin::new().ini("[Fonts]\nScorePrefix: d\nHitCirclePrefix: x\n");
    let chain = SkinChain::new(Some(user.load()), default.load());
    assert_eq!(
        chain.find_provider(|s| s.texture("hitcircle").is_some()),
        Some(SkinSource::User)
    );
    let f = chain
        .config(|s| s.setting("ScorePrefix").map(str::to_owned))
        .unwrap();
    assert_eq!((f.source, f.value.as_str()), (SkinSource::Default, "d"));
    let f = chain
        .config(|s| s.setting("HitCirclePrefix").map(str::to_owned))
        .unwrap();
    assert_eq!((f.source, f.value.as_str()), (SkinSource::User, "u"));
}

/// A beatmap folder with `files` whose `.osu` configuration is `osu`.
fn beatmap_skin(dir: &TempSkin, osu: &str) -> Skin {
    Skin::load_beatmap(&dir.0, osu.as_bytes()).unwrap()
}

#[test]
fn beatmap_layer_comes_first_without_high_resolution_sprites() {
    let beatmap = TempSkin::new().with(&["hitcircle.png", "hitcircleoverlay@2x.png", "a@2x.png"]);
    let user = TempSkin::new().with(&["hitcircle@2x.png", "hitcircleoverlay.png"]);
    let default = TempSkin::new().with(&["approachcircle.png"]);
    let chain = SkinChain::new(Some(user.load()), default.load())
        .with_beatmap(Some(beatmap_skin(&beatmap, "osu file format v14\n")));

    let hc = chain.texture("hitcircle").unwrap();
    assert_eq!((hc.source, hc.value.scale), (SkinSource::Beatmap, 1.0));
    // The beatmap's `@2x` file is not a sprite of `hitcircleoverlay`: the user's 1x wins.
    let overlay = chain.texture("hitcircleoverlay").unwrap();
    assert_eq!(overlay.source, SkinSource::User);
    // `@2x` in a requested name is kept, as `LegacyBeatmapSkin` does not strip it.
    let named = chain.texture("a@2x").unwrap();
    assert_eq!(
        (named.source, named.value.scale),
        (SkinSource::Beatmap, 1.0)
    );
    assert_eq!(
        chain.texture("approachcircle").unwrap().source,
        SkinSource::Default
    );
    assert_eq!(
        chain.find_provider(|s| s.texture("hitcircle").is_some()),
        Some(SkinSource::Beatmap)
    );
    assert_eq!(chain.skin(SkinSource::Beatmap).root(), beatmap.0);
}

#[test]
fn without_the_beatmap_layer_the_user_skin_draws() {
    let beatmap = TempSkin::new().with(&["hitcircle.png"]);
    let user = TempSkin::new().with(&["hitcircle.png"]);
    let default = TempSkin::new();
    let skin = beatmap_skin(&beatmap, "");
    let chain = SkinChain::new(Some(user.load()), default.load()).with_beatmap(None);
    assert_eq!(chain.texture("hitcircle").unwrap().source, SkinSource::User);
    assert_eq!(chain.skin(SkinSource::Beatmap).root(), user.0);
    let no_user = SkinChain::new(None, default.load()).with_beatmap(Some(skin));
    assert_eq!(
        no_user.texture("hitcircle").unwrap().source,
        SkinSource::Beatmap
    );
}

#[test]
fn beatmap_configuration_has_no_version_and_its_samples_stay_out() {
    let beatmap = TempSkin::new().with(&["normal-hitnormal.wav"]);
    let user = TempSkin::new()
        .ini("[General]\nVersion: 2.3\n")
        .with(&["normal-hitnormal.wav"]);
    let default = TempSkin::new();
    let osu = "osu file format v14\n\n[General]\nVersion: 1.7\n\n[Colours]\nSliderBorder: 1,2,3\n";
    let chain = SkinChain::new(Some(user.load()), default.load())
        .with_beatmap(Some(beatmap_skin(&beatmap, osu)));

    let beatmap = chain.skin(SkinSource::Beatmap);
    assert!(beatmap.is_beatmap());
    assert_eq!(beatmap.config_version(), None);
    // `TestSetBeatmapVersionFallsBackToUserSkin`.
    let version = chain.config(Skin::config_version).unwrap();
    assert_eq!(
        (version.source, version.value),
        (SkinSource::User, SkinVersion::new(23, 1))
    );
    let border = chain.config(Skin::slider_border).unwrap();
    assert_eq!(
        (border.source, border.value),
        (SkinSource::Beatmap, Rgba::rgb(1, 2, 3))
    );
    assert_eq!(
        chain.sample("normal-hitnormal").unwrap().source,
        SkinSource::User
    );
    assert_eq!(
        chain.skin_sources().map(|(s, _)| s).collect::<Vec<_>>(),
        [SkinSource::User, SkinSource::Default]
    );
}

#[test]
fn registry_basics() {
    assert!(registry::element("hitcircle").is_some());
    assert!(registry::element("nope").is_none());
    let mut ids: Vec<_> = registry::ELEMENTS.iter().map(|e| e.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), registry::ELEMENTS.len(), "ids are unique");
    let numbers = registry::element("combo-numbers").unwrap().textures[0];
    assert_eq!(
        numbers.expand(&FontPrefixes::new("fonts\\hc", "score", "score"))[3],
        "fonts/hc-3"
    );
}

#[test]
fn registry_dependencies_resolve() {
    for e in registry::ELEMENTS {
        for dep in e.depends_on {
            assert_ne!(*dep, e.id, "{} depends on itself", e.id);
            assert!(registry::element(dep).is_some(), "{}: unknown {dep}", e.id);
        }
    }
}

#[test]
fn known_files_follow_font_prefixes() {
    let custom = FontPrefixes::new("fonts\\hc", "fonts\\sc", "fonts\\cc");
    let known = |k: &str| registry::is_known_file(k, &custom);
    assert!(known("fonts/sc-percent@2x.png"));
    assert!(known("fonts/cc-7.png"));
    assert!(known("fonts/hc-3.png"));
    // The default prefixes stay known as fallbacks.
    assert!(known("score-pp.png"));
    assert!(known("default-1@2x.png"));
    assert!(!known("fonts/sc-nope.png"));
    let default = FontPrefixes::default();
    assert!(!registry::is_known_file("fonts/sc-percent.png", &default));
}

#[test]
fn known_and_unknown_menu_files() {
    let p = FontPrefixes::default();
    for k in [
        "scoreentry-x.png",
        "selection-mod-easy@2x.png",
        "selection-mod-easy-0.png",
        "pause-overlay.jpg",
        "scorebar-colour-3.png",
        "ranking-s-small-1.png",
        "menuhit.wav",
        "count3s.ogg",
    ] {
        assert!(registry::is_known_file(k, &p), "{k}");
    }
    assert!(!registry::is_known_file("random-thing.png", &p));
}

#[test]
fn unknown_files_skip_readmes() {
    let dir = TempSkin::new().with(&[
        "readme.txt",
        "LICENCE.md",
        "random-thing.png",
        "hitcircle.png",
    ]);
    let skin = dir.load();
    assert_eq!(skin.unknown_files(), ["random-thing.png"]);
}

#[test]
fn mixed_density_frames_keep_per_frame_scale() {
    let dir = TempSkin::new().with(&["a-0@2x.png", "a-1.png", "a-2@2x.png"]);
    let a = dir.load().animation("a", anim_opts("-")).unwrap();
    let scales: Vec<f32> = a.frames.iter().map(|f| f.scale).collect();
    assert_eq!(scales, [2.0, 1.0, 2.0]);
}

#[test]
fn zero_length_files_are_skipped() {
    let dir = TempSkin::new().with(&["hitcircle.png", "normal-hitnormal.mp3"]);
    dir.write("hitcircle@2x.png", b"");
    dir.write("normal-hitnormal.wav", b"");
    dir.write("only-empty.png", b"");
    let skin = dir.load();
    // The empty 2x file is ignored, so lookup continues with the 1x file.
    let t = skin.texture("hitcircle").unwrap();
    assert_eq!(
        (file_name(&t.path).as_str(), t.scale),
        ("hitcircle.png", 1.0)
    );
    assert_eq!(
        file_name(&skin.sample("normal-hitnormal").unwrap()),
        "normal-hitnormal.mp3"
    );
    assert!(skin.texture("only-empty").is_none());
    // Zero-length files fall through to the default skin in a chain.
    let default = TempSkin::new().with(&["only-empty.png"]);
    let chain = SkinChain::new(Some(skin), default.load());
    assert_eq!(
        chain.texture("only-empty").unwrap().source,
        SkinSource::Default
    );
}

/// Contents the test image check rejects, standing in for an image that does not decode.
const BROKEN: &[u8] = b"broken";

/// An image check that fails files containing [`BROKEN`] and counts its calls.
fn broken_check() -> (ImageCheck, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let check = ImageCheck::new(move |path| {
        counter.fetch_add(1, Ordering::Relaxed);
        fs::read(path).is_ok_and(|bytes| bytes != BROKEN)
    });
    (check, calls)
}

#[test]
fn broken_2x_falls_back_to_1x_once() {
    let dir = TempSkin::new().with(&["hitcircle.png"]);
    dir.write("hitcircle@2x.png", BROKEN);
    let (check, calls) = broken_check();
    let skin = dir.load().with_image_check(check);
    for _ in 0..3 {
        let t = skin.texture("hitcircle").unwrap();
        assert_eq!(
            (file_name(&t.path).as_str(), t.scale),
            ("hitcircle.png", 1.0)
        );
    }
    // Each file is checked once, however many lookups ask.
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    // A clone keeps what is already known.
    assert!(skin.clone().texture("hitcircle").is_some());
    assert_eq!(calls.load(Ordering::Relaxed), 2);
}

#[test]
fn without_check_broken_files_are_found() {
    let dir = TempSkin::new();
    dir.write("hitcircle@2x.png", BROKEN);
    assert_eq!(dir.load().texture("hitcircle").unwrap().scale, 2.0);
}

#[test]
fn broken_file_hides_other_extensions_of_its_name() {
    // `TextureLoaderStore` decodes the first stream found and does not try `.jpg` after it.
    let dir = TempSkin::new().with(&["hitcircle.jpg", "approachcircle.png"]);
    dir.write("hitcircle.png", BROKEN);
    dir.write("approachcircle@2x.png", BROKEN);
    dir.write("approachcircle@2x.jpg", b"x");
    let (check, _) = broken_check();
    let skin = dir.load().with_image_check(check);
    assert!(skin.texture("hitcircle").is_none());
    let t = skin.texture("approachcircle").unwrap();
    assert_eq!(
        (file_name(&t.path).as_str(), t.scale),
        ("approachcircle.png", 1.0)
    );
}

#[test]
fn broken_user_file_falls_back_to_default() {
    let user = TempSkin::new().with(&["hitcircleoverlay.png"]);
    user.write("hitcircle.png", BROKEN);
    user.write("cursor@2x.png", BROKEN);
    user.write("cursor.png", BROKEN);
    let beatmap = TempSkin::new();
    beatmap.write("hitcircleoverlay.png", BROKEN);
    let default = TempSkin::new().with(&["hitcircle.png", "cursor.png", "hitcircleoverlay.png"]);
    let mut chain = SkinChain::new(Some(user.load()), default.load()).with_beatmap(Some(
        Skin::load_beatmap(&beatmap.0, b"osu file format v14\n").unwrap(),
    ));
    let (check, _) = broken_check();
    chain.set_image_check(check.clone());
    assert_eq!(
        chain.texture("hitcircle").unwrap().source,
        SkinSource::Default
    );
    // The beatmap's broken file passes the lookup on to the user skin.
    assert_eq!(
        chain.texture("hitcircleoverlay").unwrap().source,
        SkinSource::User
    );
    // Providers are picked the same way.
    assert_eq!(
        chain.find_provider(|s| s.texture("cursor").is_some()),
        Some(SkinSource::Default)
    );
}

#[test]
fn chain_check_reaches_skins_added_later() {
    let user = TempSkin::new();
    user.write("hitcircle.png", BROKEN);
    let default = TempSkin::new().with(&["hitcircle.png"]);
    let (check, calls) = broken_check();
    let mut chain = SkinChain::new(None, default.load());
    chain.set_image_check(check);
    chain.set_user(Some(user.load()));
    assert_eq!(
        chain.texture("hitcircle").unwrap().source,
        SkinSource::Default
    );
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    // A new check starts over.
    let (check, calls) = broken_check();
    chain.set_image_check(check);
    assert!(chain.texture("hitcircle").is_some());
    assert_eq!(calls.load(Ordering::Relaxed), 2);
}

#[test]
fn broken_animation_frame_ends_the_animation() {
    let user = TempSkin::new().with(&["hit300-0.png", "hit300-2.png"]);
    user.write("hit300-1.png", BROKEN);
    let default = TempSkin::new().with(&["hit300-0.png", "hit300-1.png", "hit300-2.png"]);
    let (check, _) = broken_check();
    let mut chain = SkinChain::new(Some(user.load()), default.load());
    chain.set_image_check(check.clone());
    let a = chain.animation("hit300", anim_opts("-")).unwrap();
    assert_eq!(a.source, SkinSource::User);
    assert_eq!(a.value.frames.len(), 1);

    // A broken first frame falls back to the static texture of the same skin...
    let user = TempSkin::new().with(&["hit300.png", "hit300-1.png"]);
    user.write("hit300-0.png", BROKEN);
    let mut chain = SkinChain::new(Some(user.load()), default.load());
    chain.set_image_check(check.clone());
    let a = chain.animation("hit300", anim_opts("-")).unwrap();
    assert_eq!(a.source, SkinSource::User);
    assert!(a.value.is_static());

    // ...and with nothing else, the provider is the next skin.
    let user = TempSkin::new();
    user.write("hit300-0.png", BROKEN);
    let mut chain = SkinChain::new(Some(user.load()), default.load());
    chain.set_image_check(check.clone());
    let a = chain.animation("hit300", anim_opts("-")).unwrap();
    assert_eq!(a.source, SkinSource::Default);
    assert_eq!(a.value.frames.len(), 3);
}

#[cfg(unix)]
#[test]
fn unreadable_entries_are_treated_as_absent() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempSkin::new().with(&["a.png", "locked/b.png"]);
    dir.write("skin.ini", b"[General]\nVersion: 1.5\n");
    let set = |p: &str, mode| {
        fs::set_permissions(dir.0.join(p), fs::Permissions::from_mode(mode)).unwrap()
    };
    set("locked", 0o000);
    set("skin.ini", 0o000);
    let readable =
        fs::read_dir(dir.0.join("locked")).is_ok() || fs::read(dir.0.join("skin.ini")).is_ok();
    let loaded = Skin::load(&dir.0);
    set("locked", 0o755);
    set("skin.ini", 0o644);
    if readable {
        return; // running as a user that ignores permissions
    }
    let skin = loaded.unwrap();
    assert!(skin.texture("a").is_some());
    assert!(skin.texture("b").is_none());
    assert!(!skin.has_ini());
    assert_eq!(skin.version(), SkinVersion::LATEST);
}

#[test]
fn extensionless_exact_names_are_known() {
    let dir = TempSkin::new().with(&["hitcircle", "normal-hitnormal", "readme"]);
    assert_eq!(dir.load().unknown_files(), ["readme"]);
}

#[test]
fn texture_name_that_is_only_2x_is_empty() {
    let dir = TempSkin::new().with(&[".png"]);
    assert!(dir.load().texture("@2x").is_none());
}

#[test]
fn beatmap_skin_reads_configuration_from_the_osu_file() {
    let dir = TempSkin::new()
        .with(&["normal-hitnormal2.wav", "sub/Hit.OGG"])
        .ini("[General]\nLayeredHitSounds: 1\n");
    let osu = b"osu file format v14\n\n[General]\nAudioFilename: a.mp3\nLayeredHitSounds: 0\n";
    let skin = Skin::load_beatmap(&dir.0, osu).unwrap();
    assert!(!skin.layered_hit_sounds());
    assert!(skin.sample("Gameplay/normal-hitnormal2").is_some());
    assert!(skin.sample("sub/hit").is_some());

    let plain = Skin::load_beatmap(&dir.0, b"osu file format v14\n").unwrap();
    assert!(plain.layered_hit_sounds());
}

#[test]
fn font_overlaps_negative_and_invalid() {
    let skin = TempSkin::new()
        .ini("[Fonts]\nHitCircleOverlap: -5\nScoreOverlap: -1.5\nComboOverlap: abc\n")
        .load();
    assert_eq!(skin.hit_circle_overlap(), -5.0);
    assert_eq!(skin.score_overlap(), -1.5);
    // Unparsable values fall back to the default, like lazer's `genericLookup`.
    assert_eq!(skin.combo_overlap(), 0.0);
    assert_eq!(skin.combo_prefix(), "score");

    let skin = TempSkin::new().ini("[Fonts]\nHitCircleOverlap: x\n").load();
    assert_eq!(skin.hit_circle_overlap(), -2.0);
}

#[test]
fn font_keys_in_other_ruleset_sections_are_ignored() {
    // ADR-0108: [Mania] and [CatchTheBeat] are skipped, so their keys never reach the skin.
    let skin = TempSkin::new()
        .ini(
            "[Fonts]\nComboPrefix: cb\nComboOverlap: 3\n\
             [Mania]\nComboPrefix: mania\nComboOverlap: -7\n\
             [CatchTheBeat]\nHitCirclePrefix: catch\n",
        )
        .load();
    assert_eq!(skin.combo_prefix(), "cb");
    assert_eq!(skin.combo_overlap(), 3.0);
    assert_eq!(skin.hit_circle_prefix(), "default");
}

#[test]
fn element_view_takes_files_keys_and_version_from_its_source() {
    let base = TempSkin::new()
        .with(&["cursor.png", "hitcircle.png", "hitcircleoverlay.png"])
        .ini("[General]\nVersion: 1.0\nCursorExpand: 1\n");
    let other = TempSkin::new()
        .with(&["cursor.png"])
        .ini("[General]\nVersion: 2.5\nCursorExpand: 0\n");
    let default = TempSkin::new().with(&["cursor.png", "cursortrail.png", "hitcircle.png"]);
    let mut chain = SkinChain::new(Some(base.load()), default.load());
    assert!(chain.set_override("cursor", Some(other.load())));

    let cursor = chain.element("cursor");
    let found = cursor.texture("cursor").unwrap();
    assert_eq!(found.source, SkinSource::User);
    assert!(found.value.path.starts_with(&other.0));
    // Missing in the source: the default skin, not the base skin.
    assert_eq!(
        cursor.texture("cursortrail").unwrap().source,
        SkinSource::Default
    );
    assert!(
        !cursor
            .config(|s| s.setting_bool("CursorExpand"))
            .unwrap()
            .value
    );
    assert_eq!(
        cursor.skin(SkinSource::User).version(),
        SkinVersion::new(25, 1)
    );

    // Other elements and the base view stay on the base skin; the chain finds the element
    // that owns a texture name.
    let circle = chain.element("hitcircle").texture("hitcircle").unwrap();
    assert!(circle.value.path.starts_with(&base.0));
    assert!(
        chain
            .base()
            .texture("cursor")
            .unwrap()
            .value
            .path
            .starts_with(&base.0)
    );
    assert!(
        chain
            .texture("cursor")
            .unwrap()
            .value
            .path
            .starts_with(&other.0)
    );
    assert_eq!(chain.skin(SkinSource::User).version(), SkinVersion::V1);
    assert_eq!(chain.overridden().collect::<Vec<_>>(), ["cursor"]);
}

#[test]
fn element_from_the_default_skin_and_unknown_ids() {
    let base = TempSkin::new().with(&["hitcircle.png"]);
    let default = TempSkin::new().with(&["hitcircle.png"]);
    let mut chain = SkinChain::new(Some(base.load()), default.load());
    assert!(!chain.set_override("no-such-element", None));
    assert!(chain.set_override("hitcircle", None));
    let found = chain.element("hitcircle").texture("hitcircle").unwrap();
    assert_eq!(found.source, SkinSource::Default);
    assert!(found.value.path.starts_with(&default.0));
}

#[test]
fn beatmap_skin_order_with_a_profile() {
    let base = TempSkin::new().with(&["hitcircle.png"]);
    let beatmap = TempSkin::new().with(&["hitcircle.png"]);
    let default = TempSkin::new().with(&["hitcircle.png"]);
    let map_skin = || Some(Skin::load_beatmap(&beatmap.0, b"osu file format v14\n").unwrap());
    let first = SkinChain::new(Some(base.load()), default.load()).with_beatmap(map_skin());
    assert_eq!(
        first.texture("hitcircle").unwrap().source,
        SkinSource::Beatmap
    );
    let after = SkinChain::new(Some(base.load()), default.load())
        .with_beatmap(map_skin())
        .with_beatmap_first(false);
    assert_eq!(after.texture("hitcircle").unwrap().source, SkinSource::User);
    let order: Vec<_> = after.sources().map(|(s, _)| s).collect();
    assert_eq!(
        order,
        [SkinSource::User, SkinSource::Beatmap, SkinSource::Default]
    );
}

#[test]
fn samples_follow_the_element_that_owns_them() {
    assert_eq!(
        registry::sample_element("Gameplay/normal-hitclap2.wav").map(|e| e.id),
        Some("hitsounds-normal")
    );
    assert_eq!(
        registry::sample_element("SOFT-HITNORMAL").map(|e| e.id),
        Some("hitsounds-soft")
    );
    assert!(registry::sample_element("nothing-like-this").is_none());

    let base = TempSkin::new().with(&["normal-hitnormal.wav", "soft-hitnormal.wav"]);
    let other = TempSkin::new().with(&["normal-hitnormal.wav"]);
    let default = TempSkin::new().with(&["normal-hitnormal.wav"]);
    let mut chain = SkinChain::new(Some(base.load()), default.load());
    chain.set_override("hitsounds-normal", Some(other.load()));
    assert!(
        chain
            .sample("normal-hitnormal")
            .unwrap()
            .value
            .starts_with(&other.0)
    );
    assert!(
        chain
            .sample("soft-hitnormal")
            .unwrap()
            .value
            .starts_with(&base.0)
    );
}

#[test]
fn textures_follow_the_element_that_owns_them() {
    let owner = |name| registry::texture_element(name).map(|e| e.id);
    assert_eq!(owner("CURSOR@2x.png"), Some("cursor"));
    assert_eq!(owner("sliderb7"), Some("slider-ball"));
    assert_eq!(owner("followpoint-3"), Some("follow-point"));
    assert_eq!(owner("spinner-middle2"), Some("spinner-new-style"));
    assert_eq!(owner("default-1"), None);

    let base = TempSkin::new().with(&["sliderb0.png", "pause-overlay.png"]);
    let other = TempSkin::new().with(&["sliderb0.png", "sliderb1.png"]);
    let default = TempSkin::new().with(&["sliderb0.png"]);
    let mut chain = SkinChain::new(Some(base.load()), default.load());
    chain.set_override("slider-ball", Some(other.load()));
    let ball = chain.animation("sliderb", anim_opts("")).unwrap();
    assert_eq!(ball.value.frames.len(), 2);
    assert!(ball.value.frames[0].path.starts_with(&other.0));
    let pause = chain.texture("pause-overlay").unwrap();
    assert!(pause.value.path.starts_with(&base.0));
}

#[test]
fn layout_layer_comes_first_per_texture() {
    let layer = TempSkin::new().with(&["play-skip-0@2x.png", "play-skip-1@2x.png", "score-1.png"]);
    let user = TempSkin::new().with(&["play-skip-0.png", "score-1.png", "score-2.png"]);
    let default = TempSkin::new().with(&["score-3.png"]);
    let layer_skin = layer.load();
    let chain = SkinChain::new(Some(user.load()), default.load());
    let view = chain.base().with_layer(Some(&layer_skin));

    let one = view.texture("score-1").unwrap();
    assert_eq!(one.source, SkinSource::Layout);
    assert!(one.value.path.starts_with(&layer.0));
    // What the layer lacks falls back per texture.
    assert_eq!(view.texture("score-2").unwrap().source, SkinSource::User);
    assert_eq!(view.texture("score-3").unwrap().source, SkinSource::Default);

    // The whole animation comes from the layer, `@2x` as in a skin.
    let skip = view.animation("play-skip", anim_opts("-")).unwrap();
    assert_eq!(skip.source, SkinSource::Layout);
    assert_eq!(skip.value.frames.len(), 2);
    assert_eq!(skip.value.frames[0].scale, 2.0);
    assert!(std::ptr::eq(view.skin(SkinSource::Layout), &layer_skin));
    assert!(std::ptr::eq(
        view.layer(SkinSource::Layout).unwrap(),
        &layer_skin
    ));

    // Without a layer the view is the chain's.
    let plain = chain.base().with_layer(None);
    assert_eq!(plain.texture("score-1").unwrap().source, SkinSource::User);
    assert!(plain.layer(SkinSource::Layout).is_none());
    assert!(std::ptr::eq(
        plain.skin(SkinSource::Layout),
        plain.skin(SkinSource::User)
    ));
}

#[test]
fn layout_layer_config_comes_first_only_when_set() {
    let with_ini = TempSkin::new().ini("[Fonts]\nScorePrefix: pink\n");
    let without_ini = TempSkin::new().with(&["score-0.png"]);
    let user = TempSkin::new().ini("[Fonts]\nScorePrefix: fonts/score\n");
    let default = TempSkin::new();
    let (a, b) = (with_ini.load(), without_ini.load());
    let chain = SkinChain::new(Some(user.load()), default.load());
    let prefix = |layer: &Skin| {
        chain
            .base()
            .with_layer(Some(layer))
            .config(|s| s.setting("ScorePrefix").map(str::to_owned))
            .unwrap()
    };
    let found = prefix(&a);
    assert_eq!(
        (found.source, found.value.as_str()),
        (SkinSource::Layout, "pink")
    );
    let found = prefix(&b);
    assert_eq!(
        (found.source, found.value.as_str()),
        (SkinSource::User, "fonts/score")
    );
}

#[test]
fn broken_layout_file_falls_back_to_the_chain() {
    let layer = TempSkin::new().with(&["score-1.png"]);
    layer.write("score-2.png", BROKEN);
    let user = TempSkin::new().with(&["score-2.png"]);
    let default = TempSkin::new();
    let (check, _) = broken_check();
    let layer_skin = layer.load().with_image_check(check);
    let chain = SkinChain::new(Some(user.load()), default.load());
    let view = chain.base().with_layer(Some(&layer_skin));
    assert_eq!(view.texture("score-1").unwrap().source, SkinSource::Layout);
    let two = view.texture("score-2").unwrap();
    assert_eq!(two.source, SkinSource::User);
    assert!(two.value.path.starts_with(&user.0));
}
