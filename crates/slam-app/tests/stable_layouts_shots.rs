//! «Как в stable» from lazer's Legacy components (ADR-0303) at 1920x1080 and 1280x720: the
//! layouts screen, the editor and the results screen, and a skin without its images on
//! SLAM's own panel, written to
//! `target/tmp/stable-layouts-shots` to be looked at. Nothing is compared. Its own test
//! binary: SDL allows one window per process. Needs Mesa with llvmpipe.

use std::path::Path;

use slam_app::screenshot::render_stable_layouts;

#[test]
#[ignore = "needs Mesa with llvmpipe"]
fn stable_layouts_frames() {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("stable-layouts-shots");
    std::fs::create_dir_all(&out).unwrap();
    for (width, height) in [(1920, 1080), (1280, 720)] {
        let frames = render_stable_layouts((width, height), false)
            .unwrap_or_else(|e| panic!("stable layouts: {e}"));
        let some = std::env::var("SLAM_SHOTS").is_ok_and(|v| !v.is_empty());
        assert!(some || frames.len() == 12);
        for (name, frame) in &frames {
            frame
                .write_png(&out.join(format!("{name}-{width}x{height}.png")))
                .unwrap();
        }
    }
}
