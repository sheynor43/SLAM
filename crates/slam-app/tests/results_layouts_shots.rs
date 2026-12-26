//! The results layouts (ADR-0301) at 1920x1080 and 1280x720: the layouts screen, the editor
//! and the results screen in a layout of the player's own, written to
//! `target/tmp/results-layouts-shots` to be looked at. Nothing is compared. Its own test
//! binary: SDL allows one window per process. Needs Mesa with llvmpipe.

use std::path::Path;

use slam_app::screenshot::render_results_layouts;

#[test]
#[ignore = "needs Mesa with llvmpipe"]
fn results_layouts_frames() {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("results-layouts-shots");
    std::fs::create_dir_all(&out).unwrap();
    for (width, height) in [(1920, 1080), (1280, 720)] {
        let frames = render_results_layouts((width, height), false)
            .unwrap_or_else(|e| panic!("results layouts: {e}"));
        let some = std::env::var("SLAM_SHOTS").is_ok_and(|v| !v.is_empty());
        assert!(some || frames.len() == 10);
        for (name, frame) in &frames {
            frame
                .write_png(&out.join(format!("{name}-{width}x{height}.png")))
                .unwrap();
        }
    }
}
