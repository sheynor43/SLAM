//! Skin screenshot tests (ADR-0111): plays of the test beatmaps drawn at fixed times on Mesa's
//! software renderer, compared with the references in `tests/data/screenshots/reference`.
//! Needs Mesa with llvmpipe:
//! `cargo test -p slam-app --test screenshots -- --ignored` (`just screenshots`).
//!
//! A mismatch writes the frame and a map of the differing pixels to
//! `target/tmp/screenshots`. `SLAM_UPDATE_SCREENSHOTS=1` writes the references instead
//! (`just screenshots-update`); look at every changed one before committing it.

use std::path::{Path, PathBuf};

use slam_app::play::scene::PlaySettings;
use slam_app::screenshot::check::{self, Checker};
use slam_app::screenshot::{DEFAULT_SIZE, Shots, render, render_intro};
use slam_ui::theme::ColourScheme;

/// One beatmap and skin, shot at several times.
struct Case {
    /// Prefix of the references' names: `<name>-<time>.png`.
    name: &'static str,
    /// Folder under `maps/` with one `.osu`.
    map: &'static str,
    /// Times in milliseconds of the beatmap.
    times: &'static [f64],
}

/// The scene beatmap on the default skin: approach circles and follow points (900), a
/// slider with its ball, follow circle and repeat arrow (1700), a spinner with the SPM
/// counter (3900), and judgements and the HUD after the last circle (6450).
const CASES: &[Case] = &[Case {
    name: "default",
    map: "scene",
    times: &[900.0, 1700.0, 3900.0, 6450.0],
}];

/// The startup intro over the menu (ADR-0256), in milliseconds since its start: before the
/// first cut, each of the four words, the rifts merging, the impact, the landed logo.
const INTRO_TIMES: &[u64] = &[200, 550, 1_050, 1_500, 2_100, 2_460, 2_640, 3_100];

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/screenshots")
}

fn beatmap(folder: &str) -> PathBuf {
    let dir = data().join("maps").join(folder);
    std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|ext| ext == "osu"))
        .unwrap_or_else(|| panic!("no .osu in {}", dir.display()))
}

// One test per binary: SDL is process-global.
#[test]
#[ignore = "needs Mesa with llvmpipe"]
fn skins_draw_as_the_references() {
    let mut checker = Checker::new(
        data().join("reference"),
        Path::new(env!("CARGO_TARGET_TMPDIR")).join("screenshots"),
        check::update_requested(),
    );
    for case in CASES {
        let shots = Shots {
            map: beatmap(case.map),
            // The defaults of the settings, with the background as the play shows it, and
            // the key overlay on to see it.
            settings: PlaySettings {
                key_overlay: Some(slam_play::key_overlay::KeyAnimation::Stable.into()),
                ..PlaySettings::default()
            },
            times: case.times.to_vec(),
            size: DEFAULT_SIZE,
            any_renderer: false,
            pause: None,
            fail: false,
            practice: false,
            metronome: false,
            language: "en".into(),
        };
        let frames = render(&shots).unwrap_or_else(|e| panic!("{}: {e}", case.name));
        for (frame, time) in frames.iter().zip(case.times) {
            checker.check(&format!("{}-{time}", case.name), frame);
        }
    }
    // Gamma (ADR-0246) lifts the whole picture, the dimmed background too: the frame
    // with gamma 2 is brighter than the reference frame at 1, which it does not replace.
    let gamma = |gamma: f64| {
        let shots = Shots {
            map: beatmap("scene"),
            settings: PlaySettings {
                gamma,
                ..PlaySettings::default()
            },
            times: vec![900.0],
            size: DEFAULT_SIZE,
            any_renderer: false,
            pause: None,
            fail: false,
            practice: false,
            metronome: false,
            language: "en".into(),
        };
        let frames = render(&shots).unwrap_or_else(|e| panic!("gamma {gamma}: {e}"));
        let frame = &frames[0];
        frame
            .pixels
            .chunks(4)
            .map(|p| f64::from(p[0]) + f64::from(p[1]) + f64::from(p[2]))
            .sum::<f64>()
            / (frame.pixels.len() / 4) as f64
    };
    let (plain, bright) = (gamma(1.0), gamma(2.0));
    assert!(bright > plain * 1.3, "gamma 2: {bright} against {plain}");
    let frames = render_intro(INTRO_TIMES, DEFAULT_SIZE, ColourScheme::default(), false)
        .unwrap_or_else(|e| panic!("intro: {e}"));
    for (frame, ms) in frames.iter().zip(INTRO_TIMES) {
        checker.check(&format!("intro-{ms}"), frame);
    }
    checker.assert_no_failures();
}
