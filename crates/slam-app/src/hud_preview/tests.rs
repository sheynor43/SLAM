use std::path::Path;
use std::time::Instant;

use slam_render::Limits;
use slam_render::fake_device::Fake;
use slam_text::FontRegistry;
use slam_ui::i18n::Localizer;

use super::*;
use crate::hud_layouts::LayoutStore;
use crate::hud_layouts::sprites::SkinRef;
use crate::play::scene::PlaySettings;

fn config() -> LoaderConfig {
    LoaderConfig {
        settings: PlaySettings::default(),
        limits: Limits {
            max_texture_size: 4096,
            max_uniform_block_size: 16384,
            max_uniform_buffer_slots: 12,
            max_texture_slots: 16,
        },
        registry: Arc::new(FontRegistry::with_builtin()),
        localizer: Arc::new(Localizer::builtin().unwrap()),
        replays: None,
        scores: None,
        hud_layouts: None,
        details: None,
        previews: None,
    }
}

fn job(layouts: &[&str]) -> Job {
    Job {
        map: Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../slam-osu/tests/data/slider-samples.osu"),
        start_ms: -1.0,
        options: crate::shell::live::play_options(&crate::settings::Settings::default()),
        sample_rate: slam_audio::DEFAULT_SAMPLE_RATE,
        layouts: layouts
            .iter()
            .map(|id| Shown::Stored(LayoutId::parse(id).unwrap()))
            .collect(),
        revision: 0,
    }
}

fn next(pictures: &mut PicturesLink) -> Delivery {
    let start = Instant::now();
    loop {
        if let Ok(delivery) = pictures.deliveries.pop() {
            return delivery;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "no delivery");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn only_a_new_beatmap_or_skin_makes_a_new_scene() {
    let (mut link, mut pictures) = spawn(config()).unwrap();
    assert_eq!(link.stand(), Stand::Nothing);
    link.show(job(&["builtin:stable"]));
    assert_eq!(link.stand(), Stand::Working);
    let first = next(&mut pictures);
    let stage = first.stage.expect("a scene");
    let [from, to] = stage.frames.span();
    // The beatmap ends before the stretch does: what there is of it loops.
    assert!(
        (1_000.0..STRETCH_MS).contains(&(to - from)),
        "{from} to {to}"
    );
    assert_eq!(first.huds.len(), 1);
    // The same job is not asked for twice; other layouts reuse the scene.
    link.show(job(&["builtin:stable"]));
    link.show(job(&["builtin:stable", "builtin:skin"]));
    let second = next(&mut pictures);
    assert!(second.stage.is_none());
    assert_eq!(second.huds.len(), 2);
    assert!(pictures.deliveries.pop().is_err());
    // Closed, the scene goes: the next one is made afresh.
    link.clear();
    assert_eq!(link.stand(), Stand::Nothing);
    link.show(job(&["builtin:stable"]));
    assert!(next(&mut pictures).stage.is_some());
}

#[test]
fn a_beatmap_that_does_not_load_shows_nothing() {
    let (mut link, _pictures) = spawn(config()).unwrap();
    link.show(Job {
        map: "/nonexistent.osu".into(),
        ..job(&["builtin:stable"])
    });
    let start = Instant::now();
    while link.stand() == Stand::Working {
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(link.stand(), Stand::Nothing);
}

/// What the screen asks for with layout `selected`.
fn wanted(selected: usize) -> Option<Wanted> {
    Some(Wanted {
        selected,
        picture: Extent::new(640, 360),
        thumb: Extent::new(64, 36),
        at_ms: None,
    })
}

/// Draws frames until the pictures of the last job are all in.
fn settle(link: &PreviewLink, pictures: &mut Pictures<Fake>, device: &mut Fake, layouts: u32) {
    let start = Instant::now();
    while link.stand() != Stand::Ready((1 << layouts) - 1) {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "{:?}",
            link.stand()
        );
        device.log.clear();
        pictures.frame(device, wanted(0), start.elapsed().as_nanos() as u64);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn the_draw_side_keeps_no_textures_of_replaced_huds() {
    let root = std::env::temp_dir().join(format!("slam-hud-pictures-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let store = LayoutStore::new(root.clone());
    let stable = LayoutId::parse("builtin:stable").unwrap();
    let own = store
        .with_sprites_of(SkinRef::default())
        .duplicate(&stable, "Own")
        .unwrap();
    let (mut link, pictures) = spawn(LoaderConfig {
        hud_layouts: Some(store),
        ..config()
    })
    .unwrap();
    let mut device = Fake::default();
    let mut pictures = Pictures::new(pictures);
    let layouts = ["builtin:stable", own.as_str()];
    link.show(job(&layouts));
    settle(&link, &mut pictures, &mut device, 2);
    let live = device.live_textures.len();
    assert!(live > 0);
    // The layouts change twice: only their HUDs are made again.
    for revision in 1..3 {
        link.show(Job {
            revision,
            ..job(&layouts)
        });
        settle(&link, &mut pictures, &mut device, 2);
        assert_eq!(device.live_textures.len(), live);
    }
    // Closed, everything goes; open again, it comes back.
    link.clear();
    pictures.frame(&mut device, None, 0);
    assert!(device.live_textures.is_empty());
    assert!(pictures.picture(&device).is_none());
    link.show(job(&layouts));
    settle(&link, &mut pictures, &mut device, 2);
    assert!(pictures.picture(&device).is_some());
    drop(link);
    let _ = std::fs::remove_dir_all(&root);
}
