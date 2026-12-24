//! Screenshots of the local corpus of third-party stable skins (outside the repository,
//! ADR-0111): the scene beatmap drawn with each skin of `SLAM_SKIN_CORPUS` (default
//! `../slam-skins`) and compared with the references in its `reference` folder. Needs Mesa
//! with llvmpipe: `just skin-corpus [FILTER]`.
//!
//! `SLAM_SKIN_CORPUS_FILTER` keeps the skins whose name contains it. A mismatch writes the
//! frame and a map of the differing pixels to `target/tmp/skin-corpus`.
//! `SLAM_UPDATE_SCREENSHOTS=1` writes the references instead (`just skin-corpus-update`).
//!
//! The corpus also draws a skin profile (ADR-0192) made of two of its skins of different
//! versions: [`PROFILE`].

use std::path::{Path, PathBuf};

use slam_app::play::scene::PlaySettings;
use slam_app::screenshot::check::{self, Checker, Outcome};
use slam_app::screenshot::corpus::{self, Entry};
use slam_app::screenshot::{DEFAULT_SIZE, Shots, render};
use slam_app::skin_profiles::ProfileChoice;
use slam_skin::Skin;

/// The profile case: its name in the references, the skins it needs and the profile: Rafis
/// (`Version: 2.2`) with the circles, numbers, cursor and spinner of Retro (no `skin.ini`,
/// version 1.0).
const PROFILE: (&str, [&str; 2], &str) = (
    "profile-rafis-retro",
    ["rafis-prawilosc", "retro"],
    r#"{
  "format": 1,
  "base": "rafis-prawilosc",
  "overrides": {
    "hitcircle": { "skin": "retro" },
    "combo-numbers": { "skin": "retro" },
    "cursor": { "skin": "retro" },
    "cursor-trail": { "skin": "retro" },
    "spinner-old-style": { "skin": "retro" },
    "spinner-new-style": { "skin": "retro" },
    "spinner-common": { "skin": "retro" }
  }
}"#,
);

/// Times in milliseconds of the scene beatmap, as in the default skin's screenshots.
const TIMES: &[f64] = &[900.0, 1700.0, 3900.0, 6450.0];

fn scene_map() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/screenshots/maps/scene");
    std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|ext| ext == "osu"))
        .unwrap_or_else(|| panic!("no .osu in {}", dir.display()))
}

/// Draws the skin and checks it; the skin's failures are recorded, not raised. Returns the
/// summary of the skin.
fn shoot(entry: &Entry, root: &Path, map: &Path, checker: &mut Checker) -> &'static str {
    let dir = entry.dir(root);
    if !dir.is_dir() {
        checker.record(&entry.name, &format!("no folder {}", dir.display()));
        return "error";
    }
    match Skin::load(&dir) {
        Ok(skin) => {
            if let Err(e) = entry.check_version(skin.version(), skin.is_latest_version()) {
                checker.record(&entry.name, &e);
                return "error";
            }
        }
        Err(e) => {
            checker.record(&entry.name, &format!("loading the skin: {e}"));
            return "error";
        }
    }
    let settings = PlaySettings {
        skin: Some(dir),
        ..play_settings()
    };
    check_frames(&entry.name, settings, map, checker)
}

/// The settings of every corpus shot but the skin.
fn play_settings() -> PlaySettings {
    PlaySettings {
        // The skin under test is the one shown, not the scene beatmap's own.
        beatmap_skins: false,
        key_overlay: Some(slam_play::key_overlay::KeyAnimation::Stable.into()),
        ..PlaySettings::default()
    }
}

/// Draws the profile case and checks it, like [`shoot`].
fn shoot_profile(root: &Path, map: &Path, checker: &mut Checker) -> &'static str {
    let (name, skins, json) = PROFILE;
    let skins_root = root.join("skins");
    if let Some(missing) = skins.iter().find(|s| !skins_root.join(s).is_dir()) {
        checker.record(name, &format!("no skin {missing} in the corpus"));
        return "error";
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("skin-profiles");
    let file = dir.join(format!("{name}.json"));
    if let Err(e) = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&file, json)) {
        checker.record(name, &format!("writing the profile: {e}"));
        return "error";
    }
    let settings = PlaySettings {
        skin_profile: Some(ProfileChoice {
            file,
            skins_root,
            beatmap_first: false,
        }),
        ..play_settings()
    };
    check_frames(name, settings, map, checker)
}

/// Renders the scene beatmap with `settings` and checks the frames under `name`.
fn check_frames(
    name: &str,
    settings: PlaySettings,
    map: &Path,
    checker: &mut Checker,
) -> &'static str {
    let shots = Shots {
        map: map.to_path_buf(),
        settings,
        times: TIMES.to_vec(),
        size: DEFAULT_SIZE,
        any_renderer: false,
        pause: None,
        fail: false,
        practice: false,
        metronome: false,
        language: "en".into(),
    };
    let frames = match render(&shots) {
        Ok(frames) => frames,
        Err(e) => {
            checker.record(name, &format!("rendering: {e}"));
            return "error";
        }
    };
    let mut summary = "ok";
    for (frame, time) in frames.iter().zip(TIMES) {
        match checker.check(&format!("{name}-{time}"), frame) {
            Outcome::Failed(_) => summary = "mismatch",
            Outcome::Ok | Outcome::Updated => {}
        }
    }
    if check::update_requested() {
        "updated"
    } else {
        summary
    }
}

// One test per binary: SDL is process-global.
#[test]
#[ignore = "needs Mesa with llvmpipe and the local skin corpus"]
fn corpus_skins_draw_as_the_references() {
    let root = corpus::corpus_root().unwrap_or_else(|| {
        panic!(
            "skin corpus not found: set {} or create ../slam-skins",
            corpus::ROOT_VAR
        )
    });
    let manifest = root.join("manifest.toml");
    let text = std::fs::read_to_string(&manifest)
        .unwrap_or_else(|e| panic!("{}: {e}", manifest.display()));
    let entries =
        corpus::parse_manifest(&text).unwrap_or_else(|e| panic!("{}: {e}", manifest.display()));
    let filter = std::env::var("SLAM_SKIN_CORPUS_FILTER").unwrap_or_default();
    let entries: Vec<_> = entries
        .iter()
        .filter(|entry| entry.name.contains(&filter))
        .collect();
    let profile = PROFILE.0.contains(&filter);
    assert!(
        !entries.is_empty() || profile,
        "no skins in the corpus match `{filter}`"
    );

    let mut checker = Checker::new(
        root.join("reference"),
        Path::new(env!("CARGO_TARGET_TMPDIR")).join("skin-corpus"),
        check::update_requested(),
    );
    let map = scene_map();
    for entry in entries {
        let summary = shoot(entry, &root, &map, &mut checker);
        println!("{:<10} {}", summary, entry.name);
    }
    if profile {
        let summary = shoot_profile(&root, &map, &mut checker);
        println!("{:<10} {}", summary, PROFILE.0);
    }
    checker.assert_no_failures();
}
