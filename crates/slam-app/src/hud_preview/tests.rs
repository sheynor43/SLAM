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
        follows: false,
        palette: Default::default(),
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
    let [from, to] = stage.stretch.frames.span();
    // The beatmap ends before the stretch does: what there is of it loops.
    assert!(
        (1_000.0..STRETCH_MS).contains(&(to - from)),
        "{from} to {to}"
    );
    assert_eq!(first.huds.unwrap().len(), 1);
    // The same job is not asked for twice; other layouts reuse the scene.
    link.show(job(&["builtin:stable"]));
    link.show(job(&["builtin:stable", "builtin:skin"]));
    let second = next(&mut pictures);
    assert!(second.stage.is_none());
    assert_eq!(second.huds.unwrap().len(), 2);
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
fn wanted(selected: usize) -> Option<Wanted<'static>> {
    Some(Wanted {
        selected,
        instead: 0,
        picture: Extent::new(640, 360),
        thumb: Extent::new(64, 36),
        at_ms: None,
        music: None,
        component: None,
        places: None,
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

/// The textures alive once the images of the HUD shown are in and none came or went for a second: on a busy
/// machine the pictures are shown before their last images are, and those may take longer than
/// that second.
fn steady_textures(pictures: &mut Pictures<Fake>, device: &mut Fake) -> usize {
    let start = Instant::now();
    let (mut count, mut since) = (device.live_textures.len(), Instant::now());
    let loaded = |pictures: &Pictures<Fake>| {
        let held = pictures.held.as_ref().expect("a scene");
        held.stage.scene.loaded()
    };
    while since.elapsed() < Duration::from_secs(1) || !loaded(pictures) {
        assert!(start.elapsed() < Duration::from_secs(60), "never steady");
        device.log.clear();
        // Far ahead of the frames of `settle`: nothing is waited for any more.
        let now_ns = 100_000_000_000 + start.elapsed().as_nanos() as u64;
        pictures.frame(device, wanted(0), now_ns);
        if device.live_textures.len() != count {
            (count, since) = (device.live_textures.len(), Instant::now());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    count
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
    let live = steady_textures(&mut pictures, &mut device);
    assert!(live > 0);
    // The layouts change twice: only their HUDs are made again.
    for revision in 1..3 {
        link.show(Job {
            revision,
            ..job(&layouts)
        });
        settle(&link, &mut pictures, &mut device, 2);
        assert_eq!(steady_textures(&mut pictures, &mut device), live);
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

#[test]
fn the_editor_moves_elements_reads_their_boxes_and_seeks() {
    let (mut link, pictures) = spawn(config()).unwrap();
    let mut device = Fake::default();
    let mut pictures = Pictures::new(pictures);
    let elements: Arc<[LayoutElement]> = Builtin::Stable.layout().gameplay.into();
    let edited = |start_ms, revision| Job {
        start_ms,
        revision,
        layouts: vec![Shown::Edited(Arc::clone(&elements), None)],
        ..job(&[])
    };
    link.show(edited(-1.0, 0));
    settle(&link, &mut pictures, &mut device, 1);
    let mut moved = elements.to_vec();
    moved[0].position[0] -= 100.0;
    let mut places = Places {
        revision: 1,
        elements: Arc::clone(&elements),
        game_scale: 1.0,
    };
    let mut frame = |link: &mut PreviewLink, places: &Places, at_ms, now_ns| {
        device.log.clear();
        let wanted = Wanted {
            at_ms,
            places: Some(places),
            ..wanted(0).unwrap()
        };
        pictures.frame(&mut device, Some(wanted), now_ns);
        link.drawn()
    };
    let mut before = frame(&mut link, &places, None, 0).expect("boxes");
    // Told once, not every frame the same: only a texture that comes late changes them.
    let mut same = 0;
    let start = Instant::now();
    while same < 20 {
        assert!(start.elapsed() < Duration::from_secs(60), "never the same");
        match frame(&mut link, &places, None, 0) {
            Some(drawn) => (before, same) = (drawn, 0),
            None => same += 1,
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    places = Places {
        revision: 2,
        elements: moved.into(),
        game_scale: 1.0,
    };
    let after = frame(&mut link, &places, None, 0).expect("boxes moved");
    let first = |drawn: &Drawn| drawn.elements()[0].origin[0];
    assert!((first(&before) - first(&after) - 100.0 * 360.0 / 480.0).abs() < 0.1);
    // Held at a time, it shows that one; the beatmap's length is known.
    let (_, length) = link.time();
    assert_eq!(length, 34_475.220_779_220_78);
    frame(&mut link, &places, Some(33_000.0), 0);
    assert_eq!(link.time().0, 33_000.0);
    // Another stretch keeps the scene: the picture stays ready all the way.
    link.show(edited(30_600.0, 0));
    let start = Instant::now();
    while link.stand() != Stand::Ready(1) {
        assert!(start.elapsed() < Duration::from_secs(60));
        assert_ne!(link.stand(), Stand::Working);
        frame(&mut link, &places, None, start.elapsed().as_nanos() as u64);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn the_picture_follows_the_music_from_stretch_to_stretch() {
    let (mut link, pictures) = spawn(config()).unwrap();
    let mut pictures = Pictures::new(pictures);
    let mut device = Fake::default();
    link.show(Job {
        start_ms: 2_000.0,
        follows: true,
        ..job(&["builtin:stable"])
    });
    let start = Instant::now();
    let mut frame = |music: f64| {
        assert!(start.elapsed() < Duration::from_secs(60), "at {music}");
        device.log.clear();
        let wanted = Wanted {
            music: (music >= 0.0).then_some(music),
            ..wanted(0).unwrap()
        };
        pictures.frame(&mut device, Some(wanted), start.elapsed().as_nanos() as u64);
        std::thread::sleep(Duration::from_millis(1));
    };
    while link.stand() != Stand::Ready(1) {
        frame(2_500.0);
    }
    // Near the end the next stretch is asked for, and takes over when the music is in it.
    link.follow(5_000.0);
    assert_eq!(link.asked().unwrap().start_ms, 2_000.0);
    link.follow(6_500.0);
    let start_ms = link.asked().unwrap().start_ms;
    assert!((9_000.0 - start_ms).abs() < 50.0, "{start_ms}");
    // The thumbnails stay while it is recorded.
    assert_eq!(link.stand(), Stand::Ready(1));
    while link.progress.delivered.load(Ordering::Acquire) != link.id {
        frame(6_500.0);
    }
    // It gets there in the dark: from 2.5 s it is a jump.
    while (link.time().0 - 6_500.0).abs() >= JUMP_MS {
        frame(6_500.0);
    }
    assert!(link.span()[0] < 2_100.0 && (link.time().0 - 6_500.0).abs() < JUMP_MS);
    // Asked for once: it waits for the music.
    link.follow(6_600.0);
    assert_eq!(link.asked().unwrap().start_ms, start_ms);
    // The music is elsewhere all at once, after a moment without any: the picture goes there
    // in the dark.
    frame(-1.0);
    frame(9_500.0);
    assert!((link.time().0 - 6_500.0).abs() < 200.0);
    while (link.time().0 - 9_500.0).abs() >= JUMP_MS {
        frame(9_500.0);
    }
    assert!(link.span()[0] > 8_900.0 && (link.time().0 - 9_500.0).abs() < JUMP_MS);
    // The music jumped: the stretch there.
    link.follow(20_000.0);
    assert_eq!(link.asked().unwrap().start_ms, 20_000.0);
}
