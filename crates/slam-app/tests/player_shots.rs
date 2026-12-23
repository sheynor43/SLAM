//! The toolbar's player (chip, card, pill and its popup) at 1920x1080 in English and Russian,
//! written to `target/tmp/player-shots` to be looked at next to the design mockups
//! (`just player-shots`). Nothing is compared. Its own test binary: SDL allows one window
//! per process. Needs Mesa with llvmpipe.
//! Set `SLAM_PLAYER_SHOT_FILTER` to comma-separated view names for a targeted capture.

use std::path::Path;

use slam_app::screenshot::render_player;

#[test]
#[ignore = "needs Mesa with llvmpipe"]
fn player_frames() {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("player-shots");
    std::fs::create_dir_all(&out).unwrap();
    let frames = render_player((1920, 1080)).unwrap_or_else(|e| panic!("player: {e}"));
    if std::env::var_os("SLAM_PLAYER_SHOT_FILTER").is_some() {
        assert!(!frames.is_empty());
    } else {
        assert!(frames.len() >= 9);
    }
    for (name, frame) in &frames {
        frame.write_png(&out.join(format!("{name}.png"))).unwrap();
    }
}
