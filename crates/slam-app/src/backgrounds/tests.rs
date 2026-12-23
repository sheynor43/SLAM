use std::path::PathBuf;

use slam_render::atlas::UvRect;
use slam_render::hal::{Extent, Limits, Origin};
use slam_render::textures::TextureId;
use slam_render::upload::{TextureLoaderConfig, texture_loader};

use super::*;
use crate::songs::SongFile;

const MS: u64 = 1_000_000;
const SECOND: u64 = 1_000 * MS;

const LIMITS: Limits = Limits {
    max_texture_size: 4096,
    max_uniform_block_size: 16384,
    max_uniform_buffer_slots: 12,
    max_texture_slots: 16,
};

fn requests() -> TextureRequests {
    texture_loader(&TextureLoaderConfig {
        max_textures: 32,
        ..TextureLoaderConfig::new(LIMITS)
    })
    .unwrap()
    .0
}

/// Distinct handles: the loader hands them out at once, whatever the bytes.
fn handles(requests: &mut TextureRequests, n: usize) -> Vec<TextureHandle> {
    (0..n)
        .map(|_| requests.load(Vec::new(), TextureKind::Standalone).unwrap())
        .collect()
}

fn file(dir: &str, background: Option<&str>) -> SongFile {
    SongFile {
        path: PathBuf::from(dir).join("map.osu"),
        approach_rate: 9.0,
        circle_size: 4.0,
        drain_rate: 5.0,
        overall_difficulty: 8.0,
        background: background.map(str::to_owned),
        audio: None,
        preview_ms: -1,
    }
}

/// Set 0: two difficulties sharing `a.jpg` and one with `b.jpg`. Set 1: no background.
fn files() -> Arc<SongFiles> {
    Arc::from(vec![
        vec![
            file("/s0", Some("a.jpg")),
            file("/s0", Some("a.jpg")),
            file("/s0", Some("b.jpg")),
        ]
        .into_boxed_slice(),
        vec![file("/s1", None)].into_boxed_slice(),
    ])
}

struct Rig {
    picker: BackgroundPicker,
    commands: rtrb::Consumer<BackgroundCommand>,
    replies: rtrb::Producer<BackgroundReply>,
    shown: Arc<AtomicU32>,
    files: Arc<SongFiles>,
}

impl Rig {
    fn new() -> Self {
        let (commands_tx, commands) = rtrb::RingBuffer::new(RING);
        let (replies, replies_rx) = rtrb::RingBuffer::new(RING);
        let shown = Arc::new(AtomicU32::new(0));
        Self {
            picker: BackgroundPicker::new(commands_tx, replies_rx, Arc::clone(&shown)),
            commands,
            replies,
            shown,
            files: files(),
        }
    }

    fn tick(&mut self, now_ns: u64, selected: Option<(usize, usize)>) -> BackgroundTarget {
        self.picker.tick(now_ns, &self.files, selected)
    }

    /// The loads asked for, as `(generation, set, difficulty)`, and the releases.
    fn sent(&mut self) -> (Vec<(u32, usize, usize)>, Vec<TextureHandle>) {
        let (mut loads, mut releases) = (Vec::new(), Vec::new());
        while let Ok(command) = self.commands.pop() {
            match command {
                BackgroundCommand::Load {
                    generation,
                    set,
                    difficulty,
                    ..
                } => loads.push((generation, set, difficulty)),
                BackgroundCommand::Release(handle) => releases.push(handle),
                BackgroundCommand::LoadSkin { generation, .. } => {
                    loads.push((generation, usize::MAX, usize::MAX));
                }
            }
        }
        (loads, releases)
    }

    fn reply(&mut self, generation: u32, handle: Option<TextureHandle>) {
        self.replies
            .push(BackgroundReply {
                generation,
                handle,
                busy: false,
            })
            .unwrap();
    }
}

#[test]
fn asks_once_the_selection_settles() {
    let mut rig = Rig::new();
    rig.tick(0, Some((0, 2)));
    rig.tick(100 * MS, Some((0, 0)));
    // The selection moved at 100 ms: it settles at 250 ms.
    rig.tick(249 * MS, Some((0, 0)));
    assert_eq!(rig.sent().0, []);
    rig.tick(250 * MS, Some((0, 0)));
    assert_eq!(rig.sent().0, [(1, 0, 0)]);
    rig.tick(500 * MS, Some((0, 0)));
    assert_eq!(rig.sent().0, [], "asked once");
}

#[test]
fn a_hurried_picker_asks_at_once_and_is_settled_when_the_picture_shows() {
    let mut rig = Rig::new();
    let handle = handles(&mut requests(), 1)[0];
    assert!(!rig.picker.is_settled(), "nothing was looked at yet");
    rig.picker.set_hurried(true);
    rig.tick(0, None);
    assert!(rig.picker.is_settled(), "no beatmap: the default shows");
    rig.tick(1, Some((0, 0)));
    assert_eq!(rig.sent().0, [(1, 0, 0)]);
    assert!(!rig.picker.is_settled(), "being loaded");
    rig.reply(1, Some(handle));
    rig.tick(2, Some((0, 0)));
    assert!(!rig.picker.is_settled(), "not on screen yet");
    rig.shown.store(1, Ordering::Release);
    assert!(rig.picker.is_settled());
}

#[test]
fn difficulties_sharing_a_background_do_not_reload_it() {
    let mut rig = Rig::new();
    rig.tick(0, Some((0, 0)));
    rig.tick(200 * MS, Some((0, 0)));
    assert_eq!(rig.sent().0, [(1, 0, 0)]);
    rig.tick(300 * MS, Some((0, 1)));
    rig.tick(600 * MS, Some((0, 1)));
    assert_eq!(rig.sent().0, []);
    rig.tick(700 * MS, Some((0, 2)));
    rig.tick(900 * MS, Some((0, 2)));
    assert_eq!(rig.sent().0, [(2, 0, 2)]);
}

#[test]
fn nothing_is_asked_without_a_background_at_first() {
    let mut rig = Rig::new();
    rig.tick(0, None);
    assert_eq!(rig.tick(500 * MS, None), BackgroundTarget::default());
    rig.tick(600 * MS, Some((1, 0)));
    assert_eq!(
        rig.tick(900 * MS, Some((1, 0))),
        BackgroundTarget::default()
    );
    assert_eq!(rig.sent(), (vec![], vec![]));
}

#[test]
fn the_old_background_is_released_after_the_draw_thread_shows_the_new_one() {
    let mut requests = requests();
    let h = handles(&mut requests, 2);
    let mut rig = Rig::new();
    rig.tick(0, Some((0, 0)));
    rig.tick(200 * MS, Some((0, 0)));
    assert_eq!(rig.sent().0, [(1, 0, 0)]);
    rig.reply(1, Some(h[0]));
    let target = rig.tick(210 * MS, Some((0, 2)));
    assert_eq!(
        target,
        BackgroundTarget {
            generation: 1,
            handle: Some(h[0])
        }
    );
    rig.shown.store(1, Ordering::Relaxed);
    rig.tick(400 * MS, Some((0, 2)));
    assert_eq!(rig.sent().0, [(2, 0, 2)]);
    rig.reply(2, Some(h[1]));
    let target = rig.tick(410 * MS, Some((0, 2)));
    assert_eq!(
        target,
        BackgroundTarget {
            generation: 2,
            handle: Some(h[1])
        }
    );
    // The draw thread still fades from the first one.
    assert_eq!(rig.sent().1, []);
    rig.shown.store(2, Ordering::Relaxed);
    rig.tick(420 * MS, Some((0, 2)));
    assert_eq!(rig.sent().1, [h[0]]);
}

#[test]
fn an_answer_to_an_older_request_is_released_unseen() {
    let mut requests = requests();
    let h = handles(&mut requests, 2);
    let mut rig = Rig::new();
    rig.tick(0, Some((0, 0)));
    rig.tick(200 * MS, Some((0, 0)));
    rig.tick(210 * MS, Some((0, 2)));
    rig.tick(400 * MS, Some((0, 2)));
    assert_eq!(rig.sent().0, [(1, 0, 0), (2, 0, 2)]);
    rig.reply(1, Some(h[0]));
    let target = rig.tick(410 * MS, Some((0, 2)));
    assert_eq!(target, BackgroundTarget::default());
    assert_eq!(rig.sent().1, [h[0]]);
    rig.reply(2, Some(h[1]));
    assert_eq!(
        rig.tick(420 * MS, Some((0, 2))),
        BackgroundTarget {
            generation: 2,
            handle: Some(h[1])
        }
    );
}

#[test]
fn a_selection_without_a_background_goes_to_the_theme_at_once() {
    let mut requests = requests();
    let h = handles(&mut requests, 1);
    let mut rig = Rig::new();
    rig.tick(0, Some((0, 0)));
    rig.tick(200 * MS, Some((0, 0)));
    rig.reply(1, Some(h[0]));
    rig.tick(210 * MS, Some((1, 0)));
    let target = rig.tick(400 * MS, Some((1, 0)));
    assert_eq!(
        target,
        BackgroundTarget {
            generation: 2,
            handle: None
        }
    );
    assert_eq!(rig.sent(), (vec![(1, 0, 0)], vec![]));
    rig.shown.store(2, Ordering::Relaxed);
    rig.tick(410 * MS, Some((1, 0)));
    assert_eq!(rig.sent().1, [h[0]]);
}

#[test]
fn no_new_request_while_the_older_backgrounds_are_held() {
    let mut requests = requests();
    let h = handles(&mut requests, OLDER + 1);
    let mut rig = Rig::new();
    let mut now = 0;
    // The draw thread never confirms: each answer pushes the target to the older ones.
    for (i, &handle) in h.iter().enumerate() {
        let selected = Some((0, if i % 2 == 0 { 0 } else { 2 }));
        rig.tick(now, selected);
        rig.tick(now + 200 * MS, selected);
        assert_eq!(rig.sent().0.len(), 1);
        rig.reply(rig.picker.generation, Some(handle));
        now += 210 * MS;
    }
    // The last answer was for `a.jpg`: ask for `b.jpg` again.
    rig.tick(now, Some((0, 2)));
    assert!(rig.picker.older.iter().all(Option::is_some));
    rig.tick(now + 200 * MS, Some((0, 2)));
    assert_eq!(rig.sent().0, [], "waits for the draw thread");
    rig.shown
        .store(rig.picker.target.generation, Ordering::Relaxed);
    rig.tick(now + 210 * MS, Some((0, 2)));
    let (loads, releases) = rig.sent();
    assert_eq!(releases.len(), OLDER);
    assert_eq!(loads.len(), 1);
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("slam-backgrounds-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn loader() -> (
    BackgroundLoader,
    rtrb::Producer<BackgroundCommand>,
    rtrb::Consumer<BackgroundReply>,
) {
    let (commands, commands_rx) = rtrb::RingBuffer::new(RING);
    let (replies_tx, replies) = rtrb::RingBuffer::new(RING);
    let loader = BackgroundLoader {
        requests: requests(),
        commands: commands_rx,
        replies: replies_tx,
        unsent: None,
        releases: Vec::new(),
        thumbnails: None,
    };
    (loader, commands, replies)
}

#[test]
fn the_loader_reads_only_the_newest_request_and_finds_the_file_without_case() {
    let t = TempDir::new("loader");
    std::fs::write(t.0.join("BG.JPG"), b"not decoded here").unwrap();
    let dir = t.0.to_str().unwrap();
    let files: Arc<SongFiles> = Arc::from(vec![
        vec![file(dir, Some("bg.jpg")), file(dir, Some("missing.png"))].into_boxed_slice(),
    ]);
    let (mut loader, mut commands, mut replies) = loader();
    for (generation, difficulty) in [(1, 1), (2, 0)] {
        let load = BackgroundCommand::Load {
            generation,
            files: Arc::clone(&files),
            set: 0,
            difficulty,
        };
        assert!(commands.push(load).is_ok());
    }
    loader.poll();
    let reply = replies.pop().unwrap();
    assert_eq!(reply.generation, 2);
    assert!(reply.handle.is_some());
    assert!(replies.pop().is_err(), "the older load is skipped");

    let load = BackgroundCommand::Load {
        generation: 3,
        files: Arc::clone(&files),
        set: 0,
        difficulty: 1,
    };
    assert!(commands.push(load).is_ok());
    loader.poll();
    assert_eq!(
        replies.pop().unwrap(),
        BackgroundReply {
            generation: 3,
            handle: None,
            busy: false,
        }
    );
    // Its `Arc` was the loader's to drop.
    assert_eq!(Arc::strong_count(&files), 1);
}

#[test]
fn a_background_the_loader_had_no_room_for_is_asked_again() {
    let mut rig = Rig::new();
    rig.tick(0, Some((0, 0)));
    rig.tick(200 * MS, Some((0, 0)));
    assert_eq!(rig.sent().0, [(1, 0, 0)]);
    rig.replies
        .push(BackgroundReply {
            generation: 1,
            handle: None,
            busy: true,
        })
        .unwrap();
    let before = rig.tick(210 * MS, Some((0, 0)));
    assert_eq!(rig.sent().0, [], "not at once");
    let after = rig.tick(400 * MS, Some((0, 0)));
    assert_eq!(rig.sent().0, [(2, 0, 0)]);
    assert_eq!(before, after, "what shows stays meanwhile");
}

#[test]
fn a_beatmap_without_a_background_shows_the_default_after_a_refusal() {
    let mut rig = Rig::new();
    let handle = handles(&mut requests(), 1)[0];
    rig.tick(0, Some((0, 0)));
    rig.tick(200 * MS, Some((0, 0)));
    rig.reply(1, Some(handle));
    rig.tick(300 * MS, Some((0, 2)));
    rig.tick(500 * MS, Some((0, 2)));
    assert_eq!(rig.sent().0.len(), 2);
    rig.replies
        .push(BackgroundReply {
            generation: 2,
            handle: None,
            busy: true,
        })
        .unwrap();
    // Nothing selected has no background either.
    rig.tick(510 * MS, None);
    let target = rig.tick(800 * MS, None);
    assert_eq!((target.generation, target.handle), (3, None));
}

#[test]
fn a_skin_source_is_asked_once_settled_and_a_new_skin_asks_again() {
    let mut rig = Rig::new();
    let skin: Arc<Path> = Arc::from(Path::new("/skins/a"));
    let source = BackgroundSource::Skin(Some(&skin));
    rig.picker.tick_source(0, source);
    assert!(rig.sent().0.is_empty(), "waits for the debounce");
    rig.picker.tick_source(SELECTION_DEBOUNCE_NS, source);
    assert_eq!(rig.sent().0, [(1, usize::MAX, usize::MAX)]);
    // The same skin, even through another `Arc`, is not asked again.
    let same: Arc<Path> = Arc::from(Path::new("/skins/a"));
    rig.picker.tick_source(
        2 * SELECTION_DEBOUNCE_NS,
        BackgroundSource::Skin(Some(&same)),
    );
    assert!(rig.sent().0.is_empty());
    // No file: the default background, without asking the loader.
    rig.picker
        .tick_source(3 * SELECTION_DEBOUNCE_NS, BackgroundSource::Skin(None));
    let target = rig
        .picker
        .tick_source(4 * SELECTION_DEBOUNCE_NS, BackgroundSource::Skin(None));
    assert!(rig.sent().0.is_empty());
    assert_eq!(target.handle, None);
    assert_eq!(target.generation, 2);
}

#[test]
fn the_loader_finds_the_skins_menu_background() {
    let t = TempDir::new("loader-skin");
    std::fs::write(t.0.join("Menu-Background@2x.JPG"), b"not decoded here").unwrap();
    let (mut loader, mut commands, mut replies) = loader();
    let load = BackgroundCommand::LoadSkin {
        generation: 4,
        skin: Arc::from(t.0.as_path()),
    };
    assert!(commands.push(load).is_ok());
    loader.poll();
    let reply = replies.pop().unwrap();
    assert_eq!(reply.generation, 4);
    assert!(reply.handle.is_some());
    // A skin without one: the default background.
    std::fs::remove_file(t.0.join("Menu-Background@2x.JPG")).unwrap();
    let missing = BackgroundCommand::LoadSkin {
        generation: 5,
        skin: Arc::from(t.0.as_path()),
    };
    assert!(commands.push(missing).is_ok());
    loader.poll();
    assert_eq!(replies.pop().unwrap().handle, None);
}

#[test]
fn the_loader_releases_handles() {
    let (mut loader, mut commands, _replies) = loader();
    let handle = loader
        .requests
        .load(Vec::new(), TextureKind::Standalone)
        .unwrap();
    assert!(commands.push(BackgroundCommand::Release(handle)).is_ok());
    loader.poll();
    assert!(loader.requests.release(handle).is_err(), "already released");
}

fn ready() -> TextureState {
    TextureState::Ready(AtlasRegion {
        texture: TextureId(0),
        origin: Origin { x: 0, y: 0 },
        size: Extent::new(16, 9),
        uv: UvRect {
            u0: 0.0,
            v0: 0.0,
            u1: 1.0,
            v1: 1.0,
        },
    })
}

#[test]
fn the_fade_waits_for_the_upload_then_fades_in_and_confirms() {
    let mut requests = requests();
    let h = handles(&mut requests, 1);
    let shown = Arc::new(AtomicU32::new(0));
    let mut fade = BackgroundFade::new(Arc::clone(&shown), None);
    let target = BackgroundTarget {
        generation: 1,
        handle: Some(h[0]),
    };
    fade.advance(target, 0, |_| TextureState::Pending);
    fade.advance(target, 100 * MS, |_| TextureState::Pending);
    assert_eq!(fade.layers(100 * MS), [None, None]);
    fade.advance(target, 200 * MS, |_| ready());
    let [under, over] = fade.layers(200 * MS);
    assert_eq!((under, over), (Some((h[0], 0.0)), None));
    fade.advance(target, 450 * MS, |_| ready());
    let alpha = fade.layers(450 * MS)[0].unwrap().1;
    assert!(alpha > 0.9 && alpha < 1.0, "OutQuint: {alpha}");
    assert_eq!(shown.load(Ordering::Relaxed), 0);
    fade.advance(target, 700 * MS, |_| ready());
    assert_eq!(shown.load(Ordering::Relaxed), 1);
    assert_eq!(fade.layers(700 * MS), [Some((h[0], 1.0)), None]);
}

#[test]
fn the_old_background_fades_out_over_the_new_one() {
    let mut requests = requests();
    let h = handles(&mut requests, 2);
    let shown = Arc::new(AtomicU32::new(0));
    let mut fade = BackgroundFade::new(Arc::clone(&shown), None);
    let first = BackgroundTarget {
        generation: 1,
        handle: Some(h[0]),
    };
    fade.advance(first, 0, |_| ready());
    fade.advance(first, 500 * MS, |_| ready());
    let second = BackgroundTarget {
        generation: 2,
        handle: Some(h[1]),
    };
    fade.advance(second, 600 * MS, |_| ready());
    let [under, over] = fade.layers(725 * MS);
    assert_eq!(under.unwrap().0, h[1]);
    assert_eq!(over, Some((h[0], 0.5)));
    fade.advance(second, 1100 * MS, |_| ready());
    assert_eq!(shown.load(Ordering::Relaxed), 2);
    assert_eq!(fade.layers(1100 * MS), [Some((h[1], 1.0)), None]);
}

#[test]
fn without_an_image_the_old_background_fades_to_the_theme() {
    let mut requests = requests();
    let h = handles(&mut requests, 2);
    let shown = Arc::new(AtomicU32::new(0));
    let mut fade = BackgroundFade::new(Arc::clone(&shown), None);
    let first = BackgroundTarget {
        generation: 1,
        handle: Some(h[0]),
    };
    fade.advance(first, 0, |_| ready());
    fade.advance(first, 500 * MS, |_| ready());
    // The new image failed to decode.
    let failed = BackgroundTarget {
        generation: 2,
        handle: Some(h[1]),
    };
    let state = |handle| {
        if handle == h[1] {
            TextureState::Failed(slam_render::upload::LoadError::Decode)
        } else {
            ready()
        }
    };
    fade.advance(failed, 600 * MS, state);
    assert_eq!(fade.layers(700 * MS)[1], Some((h[0], 0.6)));
    fade.advance(failed, 850 * MS, state);
    assert_eq!(shown.load(Ordering::Relaxed), 2);
    assert_eq!(fade.layers(850 * MS), [None, None]);
    // No image at all.
    fade.advance(first, 900 * MS, |_| ready());
    fade.advance(first, 1400 * MS, |_| ready());
    let none = BackgroundTarget {
        generation: 3,
        handle: None,
    };
    fade.advance(none, 1500 * MS, |_| ready());
    fade.advance(none, 1750 * MS, |_| ready());
    assert_eq!(shown.load(Ordering::Relaxed), 3);
    assert_eq!(fade.layers(1750 * MS), [None, None]);
}

#[test]
fn without_an_image_the_default_fades_in_under_the_old_background() {
    let mut requests = requests();
    let h = handles(&mut requests, 3);
    let default = h[2];
    let shown = Arc::new(AtomicU32::new(0));
    let mut fade = BackgroundFade::new(Arc::clone(&shown), Some(default));
    // Before any target: the default, whole.
    assert_eq!(fade.layers(0), [Some((default, 1.0)), None]);
    let first = BackgroundTarget {
        generation: 1,
        handle: Some(h[0]),
    };
    fade.advance(first, 0, |_| ready());
    fade.advance(first, 500 * MS, |_| ready());
    // The new image failed to decode: the default comes in as an image would.
    let failed = BackgroundTarget {
        generation: 2,
        handle: Some(h[1]),
    };
    let state = |handle| {
        if handle == h[1] {
            TextureState::Failed(slam_render::upload::LoadError::Decode)
        } else {
            ready()
        }
    };
    fade.advance(failed, 600 * MS, state);
    let [under, over] = fade.layers(725 * MS);
    assert_eq!(under.unwrap().0, default);
    assert_eq!(over, Some((h[0], 0.5)));
    fade.advance(failed, 1100 * MS, state);
    assert_eq!(shown.load(Ordering::Relaxed), 2);
    assert_eq!(fade.layers(1100 * MS), [Some((default, 1.0)), None]);
    // Another beatmap without an image: the default stays, without a fade over itself.
    let none = BackgroundTarget {
        generation: 3,
        handle: None,
    };
    fade.advance(none, 1200 * MS, |_| ready());
    assert_eq!(shown.load(Ordering::Relaxed), 3);
    assert_eq!(fade.layers(1200 * MS), [Some((default, 1.0)), None]);
}

#[test]
fn releases_the_full_ring_refused_go_out_on_a_later_tick() {
    let mut requests = requests();
    let h = handles(&mut requests, RING + 1);
    let mut rig = Rig::new();
    for &handle in &h {
        rig.picker.release(handle);
    }
    assert_eq!(rig.sent().1, h[..RING]);
    rig.tick(0, None);
    assert_eq!(rig.sent().1, [h[RING]]);
}

#[test]
fn grey_follows_the_dim() {
    assert_eq!(grey_for_dim(0.0), 1.0);
    assert!((grey_for_dim(0.7) - 0.3).abs() < 1e-6);
    assert_eq!(grey_for_dim(1.0), 0.0);
    assert_eq!(grey_for_dim(2.0), 0.0);
    assert_eq!(grey_for_dim(-1.0), 1.0);
}

#[test]
fn a_zoomed_background_grows_about_the_middle_and_shows_as_visible() {
    let mut requests = requests();
    let h = handles(&mut requests, 1);
    let shown = Arc::new(AtomicU32::new(0));
    let mut fade = BackgroundFade::new(Arc::clone(&shown), None);
    let target = BackgroundTarget {
        generation: 1,
        handle: Some(h[0]),
    };
    fade.advance(target, 0, |_| ready());
    fade.advance(target, SECOND, |_| ready());
    assert_eq!(fade.visible(SECOND), [Some(h[0]), None]);
    let TextureState::Ready(region) = ready() else {
        unreachable!("ready")
    };
    let mut batch = slam_render::sprite::SpriteBatch::new();
    fade.push(&mut batch, 800.0, 600.0, SECOND, 1.0, 1.25, |_| {
        Some(region)
    });
    let v = batch.vertices();
    let (left, right) = (v[0].position[0], v[1].position[0]);
    let (top, bottom) = (v[0].position[1], v[2].position[1]);
    // Centred on the window's middle, larger than it.
    assert!(((left + right) / 2.0 - 400.0).abs() < 1e-3);
    assert!(((top + bottom) / 2.0 - 300.0).abs() < 1e-3);
    assert!(right - left >= 800.0 * 1.25 - 1e-3 && bottom - top >= 600.0 * 1.25 - 1e-3);
}

#[test]
fn a_selection_that_keeps_changing_still_loads_now_and_then() {
    let mut rig = Rig::new();
    // A held arrow key: another background every 50 ms, never settling.
    rig.tick(SECOND, Some((0, 0)));
    rig.tick(SECOND + 200 * MS, Some((0, 0)));
    let _ = rig.sent();
    for step in 1..=20u64 {
        let at = if step % 2 == 0 { (0, 0) } else { (0, 2) };
        rig.tick(SECOND + 200 * MS + step * 50 * MS, Some(at));
    }
    let (loads, _) = rig.sent();
    // A second of changes: two or three loads, not none and not one per change.
    assert!((2..=3).contains(&loads.len()), "{loads:?}");
}

#[test]
fn one_change_after_a_long_rest_still_waits_the_debounce() {
    let mut rig = Rig::new();
    rig.tick(SECOND, Some((0, 0)));
    rig.tick(SECOND + 200 * MS, Some((0, 0)));
    let _ = rig.sent();
    // Ten seconds later, one change: nothing before 150 ms, the load after.
    let later = 11 * SECOND;
    rig.tick(later, Some((0, 2)));
    rig.tick(later + 100 * MS, Some((0, 2)));
    assert!(rig.sent().0.is_empty());
    rig.tick(later + 150 * MS, Some((0, 2)));
    assert_eq!(rig.sent().0.len(), 1);
}

#[test]
fn a_target_mid_fade_fades_from_what_is_on_screen_never_an_older_image() {
    let mut requests = requests();
    let h = handles(&mut requests, 4);
    let shown = Arc::new(AtomicU32::new(0));
    let mut fade = BackgroundFade::new(Arc::clone(&shown), None);
    let target = |generation: u32, i: usize| BackgroundTarget {
        generation,
        handle: Some(h[i]),
    };
    fade.advance(target(1, 0), 0, |_| ready());
    fade.advance(target(1, 0), 600 * MS, |_| ready());
    assert_eq!(shown.load(Ordering::Relaxed), 1);
    // Image 1 fades in over image 0; at 100 ms it is mostly on screen.
    fade.advance(target(2, 1), 700 * MS, |_| ready());
    fade.advance(target(2, 1), 800 * MS, |_| ready());
    let before = fade.layers(800 * MS);
    // A third target arrives while the second fades and is not uploaded yet: image 0
    // must not come back whole.
    fade.advance(target(3, 2), 800 * MS, |_| TextureState::Pending);
    let held: Vec<_> = fade.layers(850 * MS).into_iter().flatten().collect();
    assert_eq!(held.len(), 1, "one dominant image stays while pending");
    let (under, over) = (before[0].unwrap(), before[1].unwrap());
    let dominant = if over.1 >= under.1 { over } else { under };
    assert_eq!(held[0].0, dominant.0);
    assert!((held[0].1 - dominant.1).abs() < 1e-6, "no jump in opacity");
    // Fading in from there: image 0 never reappears.
    for t in [900, 950, 1000, 1200, 1400] {
        fade.advance(target(3, 2), t * MS, |_| ready());
        assert!(
            fade.visible(t * MS)
                .into_iter()
                .flatten()
                .all(|handle| handle != h[0] || dominant.0 == h[0]),
            "older image visible at {t}"
        );
    }
    fade.advance(target(3, 2), 1500 * MS, |_| ready());
    assert_eq!(shown.load(Ordering::Relaxed), 3);
    assert_eq!(fade.layers(1500 * MS), [Some((h[2], 1.0)), None]);
}
