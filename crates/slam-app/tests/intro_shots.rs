//! The exit, and the startup intro on screens of different shapes and in another colour scheme, written to
//! `target/tmp/intro-shots` to be looked at (`just intro-shots`). Nothing is compared. Its own
//! test binary: SDL allows one window per process. Needs Mesa with llvmpipe.

use std::path::Path;

use slam_app::screenshot::{render_intro, render_outro};
use slam_ui::theme::ColourScheme;

#[test]
#[ignore = "needs Mesa with llvmpipe"]
fn intro_frames() {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("intro-shots");
    std::fs::create_dir_all(&out).unwrap();
    let times = [420, 560, 1_040, 1_540, 2_020, 2_460, 2_640, 3_100];
    let slam = ColourScheme::default();
    let leaving = [0, 60, 130, 250, 400, 800, 1_150, 1_400];
    let frames = render_outro(&leaving, (1280, 720)).unwrap_or_else(|e| panic!("exit: {e}"));
    for (frame, ms) in frames.iter().zip(leaving) {
        frame
            .write_png(&out.join(format!("exit-{ms:04}.png")))
            .unwrap();
    }
    for (name, size, scheme) in [
        ("16x9", (1280, 720), slam),
        ("16x9-green", (1280, 720), ColourScheme::Green),
        ("32x9", (1920, 540), slam),
        ("4x3", (800, 600), slam),
        ("9x16", (540, 960), slam),
    ] {
        let frames =
            render_intro(&times, size, scheme, false).unwrap_or_else(|e| panic!("{name}: {e}"));
        for (frame, ms) in frames.iter().zip(times) {
            frame
                .write_png(&out.join(format!("{name}-{ms:04}.png")))
                .unwrap();
        }
    }
}
