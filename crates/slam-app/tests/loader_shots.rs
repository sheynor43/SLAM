//! The screen before play in its variants at 1920x1080 and 1280x720, written to
//! `target/tmp/loader-shots` to be looked at next to `docs/design/mockups/loader.png`
//! (ADR-0246). Nothing is compared. Its own test binary: SDL allows one window per process.
//! Needs Mesa with llvmpipe.

use std::path::Path;

use slam_app::screenshot::render_loader;

#[test]
#[ignore = "needs Mesa with llvmpipe"]
fn loader_frames() {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("loader-shots");
    std::fs::create_dir_all(&out).unwrap();
    for (width, height) in [(1920, 1080), (1280, 720), (1024, 768)] {
        let frames =
            render_loader((width, height), false).unwrap_or_else(|e| panic!("loader: {e}"));
        assert_eq!(frames.len(), 11);
        for (name, frame) in &frames {
            frame
                .write_png(&out.join(format!("{name}-{width}x{height}.png")))
                .unwrap();
        }
    }
}
