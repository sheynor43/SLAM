//! The HUD layouts' pictures (ADR-0252) do not touch the allocator once they are in: the
//! stretch loops with the selected layout's HUD.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use slam_app::hud_layouts::LayoutId;
use slam_app::hud_preview::{Job, Pictures, Shown, Stand, Wanted, spawn};
use slam_app::loader::LoaderConfig;
use slam_app::play::scene::PlaySettings;
use slam_app::shell::play_options;
use slam_render::Extent;
use slam_render::fake_device::{Fake, LIMITS};
use slam_testkit::count_allocs;
use slam_text::FontRegistry;
use slam_ui::i18n::Localizer;

slam_testkit::install_counting_allocator!();

#[test]
fn a_frame_of_the_loop_does_not_allocate() {
    let (mut link, pictures) = spawn(LoaderConfig {
        settings: PlaySettings::default(),
        limits: LIMITS,
        registry: Arc::new(FontRegistry::with_builtin()),
        localizer: Arc::new(Localizer::builtin().unwrap()),
        replays: None,
        scores: None,
        hud_layouts: None,
        details: None,
        previews: None,
    })
    .unwrap();
    link.show(Job {
        map: Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../slam-osu/tests/data/slider-samples.osu"),
        start_ms: -1.0,
        options: play_options(&slam_app::settings::Settings::default()),
        sample_rate: 48_000,
        layouts: vec![Shown::Stored(LayoutId::parse("builtin:stable").unwrap())],
        revision: 0,
    });
    let wanted = Some(Wanted {
        selected: 0,
        instead: 0,
        picture: Extent::new(640, 360),
        thumb: Extent::new(64, 36),
        at_ms: None,
        places: None,
    });
    let mut device = Fake::default();
    device.log.reserve(1 << 16);
    // A texture may still come in late on a busy machine.
    device.live_textures.reserve(1 << 12);
    let mut pictures = Pictures::new(pictures);
    let start = Instant::now();
    let mut now_ns = 0;
    let mut frame = |device: &mut Fake, now_ns: &mut u64| {
        *now_ns += 16_666_667;
        device.log.clear();
        pictures.frame(device, wanted, *now_ns);
    };
    while link.stand() != Stand::Ready(1) {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "{:?}",
            link.stand()
        );
        frame(&mut device, &mut now_ns);
        std::thread::sleep(Duration::from_millis(1));
    }
    // Two times around the stretch grow the batches to their most; the glyphs come in.
    for _ in 0..1_200 {
        frame(&mut device, &mut now_ns);
    }
    std::thread::sleep(Duration::from_millis(200));
    for _ in 0..600 {
        frame(&mut device, &mut now_ns);
    }
    let ((), allocs) = count_allocs(|| {
        for _ in 0..600 {
            frame(&mut device, &mut now_ns);
        }
    });
    assert_eq!(allocs.total(), 0, "{allocs}");
}
