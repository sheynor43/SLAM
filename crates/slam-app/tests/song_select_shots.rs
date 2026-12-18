//! The song select in its variants at 1920x1080, written to `target/tmp/song-select-shots` to
//! be looked at next to `docs/design/mockups/songselect.png` (`just song-select-shots`).
//! Nothing is compared. Its own test binary: SDL allows one window per process. Needs Mesa
//! with llvmpipe.

use std::path::Path;

use slam_app::screenshot::render_song_select;

#[test]
#[ignore = "needs Mesa with llvmpipe"]
fn song_select_frames() {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("song-select-shots");
    std::fs::create_dir_all(&out).unwrap();
    let frames =
        render_song_select((1920, 1080), false).unwrap_or_else(|e| panic!("song select: {e}"));
    assert!(frames.len() >= 5);
    for (name, frame) in &frames {
        frame.write_png(&out.join(format!("{name}.png"))).unwrap();
    }
}
