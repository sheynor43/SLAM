//! The song select in its variants at 1920x1080, written to `target/tmp/song-select-shots` to
//! be looked at next to `docs/design/mockups/songselect.png` and `mods.png`
//! (`just song-select-shots`).
//! Nothing is compared. Its own test binary: SDL allows one window per process. Needs Mesa
//! with llvmpipe.

use std::path::Path;

use slam_app::screenshot::{render_song_select, render_song_select_variants};

#[test]
#[ignore = "needs Mesa with llvmpipe"]
fn song_select_frames() {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("song-select-shots");
    std::fs::create_dir_all(&out).unwrap();
    // `SLAM_SHOTS=mods-panel,mods-panel-ru`: these alone, at one size.
    if let Ok(names) = std::env::var("SLAM_SHOTS") {
        let names: Vec<&str> = names.split(',').collect();
        let frames = render_song_select_variants((1920, 1080), false, &names)
            .unwrap_or_else(|e| panic!("song select: {e}"));
        assert_eq!(frames.len(), names.len(), "an unknown name in SLAM_SHOTS");
        for (name, frame) in &frames {
            frame.write_png(&out.join(format!("{name}.png"))).unwrap();
        }
        return;
    }
    let frames =
        render_song_select((1920, 1080), false).unwrap_or_else(|e| panic!("song select: {e}"));
    assert!(frames.len() >= 5);
    for (name, frame) in &frames {
        frame.write_png(&out.join(format!("{name}.png"))).unwrap();
    }
    // The default and the Russian frames at other windows: small, large and 4:3.
    for (width, height) in [(1280, 720), (2560, 1440), (1440, 1080)] {
        let frames = render_song_select_variants(
            (width, height),
            false,
            &[
                "default",
                "ru",
                "ui-0.8",
                "ui-1.2",
                "mods-panel",
                "mods-panel-ru",
            ],
        )
        .unwrap_or_else(|e| panic!("song select {width}x{height}: {e}"));
        for (name, frame) in &frames {
            frame
                .write_png(&out.join(format!("{name}-{width}x{height}.png")))
                .unwrap();
        }
    }
}
