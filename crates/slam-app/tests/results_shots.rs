//! The results screen B and its miss browser at 1920x1080 and 1280x720, written to
//! `target/tmp/results-shots` to be looked at next to `docs/design/mockups/results-b.png`
//! and `results-misses.png` (ADR-0248). Nothing is compared. Its own test binary: SDL allows
//! one window per process. Needs Mesa with llvmpipe.

use std::path::Path;

use slam_app::screenshot::render_results;

#[test]
#[ignore = "needs Mesa with llvmpipe"]
fn results_frames() {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("results-shots");
    std::fs::create_dir_all(&out).unwrap();
    for (width, height) in [(1920, 1080), (1280, 720)] {
        let frames =
            render_results((width, height), false).unwrap_or_else(|e| panic!("results: {e}"));
        // `SLAM_SHOTS=rank,misses` draws only the frames whose names start so.
        let some = std::env::var("SLAM_SHOTS").is_ok_and(|v| !v.is_empty());
        assert!(some || frames.len() == 15);
        for (name, frame) in &frames {
            frame
                .write_png(&out.join(format!("{name}-{width}x{height}.png")))
                .unwrap();
        }
    }
}
