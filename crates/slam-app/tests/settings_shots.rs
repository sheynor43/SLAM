//! The settings panel in its states at 1920x1080, written to `target/tmp/settings-shots` to
//! be looked at next to the design mockups (`just settings-shots`). Nothing is compared.
//! Its own test binary: SDL allows one window per process, and the skin screenshots run in
//! another. Needs Mesa with llvmpipe.

use std::path::Path;

use slam_app::screenshot::render_settings;

#[test]
#[ignore = "needs Mesa with llvmpipe"]
fn settings_frames() {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("settings-shots");
    std::fs::create_dir_all(&out).unwrap();
    let frames = render_settings((1920, 1080), false).unwrap_or_else(|e| panic!("settings: {e}"));
    // `SLAM_SHOTS=tablet,general` draws only the frames whose names start so.
    let some = std::env::var("SLAM_SHOTS").is_ok_and(|v| !v.is_empty());
    assert!(some || frames.len() >= 15);
    // The stable interface's panel (ADR-0320) is among them.
    for stable in [
        "stable-ru",
        "stable-en",
        "stable-ru-audio",
        "stable-ru-graphics",
        "stable-ru-input",
        "stable-ru-slam",
        "stable-ru-blue",
        "stable-ru-gruvbox",
    ] {
        assert!(
            some || frames.iter().any(|(name, _)| name == stable),
            "{stable}"
        );
    }
    for (name, frame) in &frames {
        frame.write_png(&out.join(format!("{name}.png"))).unwrap();
    }
}
