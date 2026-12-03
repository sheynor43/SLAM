use std::sync::atomic::{AtomicU32, Ordering};

use super::*;

fn temp_dir() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "slam-skin-builder-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn files(dir: &Path, names: &[&str]) {
    std::fs::create_dir_all(dir).unwrap();
    for name in names {
        std::fs::write(dir.join(name), b"x").unwrap();
    }
}

fn requests() -> TextureRequests {
    let limits = slam_render::hal::Limits {
        max_texture_size: 1024,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let (requests, uploads) = texture_loader(&TextureLoaderConfig {
        max_textures: MAX_BUILDER_TEXTURES,
        request_capacity: 64,
        ..TextureLoaderConfig::new(limits)
    })
    .unwrap();
    // The uploads end is not needed: the requests only queue.
    std::mem::forget(uploads);
    requests
}

/// A songs folder with `Skins` next to it holding `Base` and `Other`.
fn library(root: &Path) -> PathBuf {
    let songs = root.join("Songs");
    std::fs::create_dir_all(&songs).unwrap();
    files(
        &root.join("Skins").join("Base"),
        &["cursor.png", "hitcircle.png"],
    );
    files(
        &root.join("Skins").join("Other"),
        &["cursor@2x.png", "sliderb0.png", "sliderb1.png"],
    );
    songs
}

fn state(reply: Option<Reply>) -> BuilderState {
    match reply {
        Some(Reply::State(state)) => *state,
        other => panic!("expected a state, got {other:?}"),
    }
}

fn open(worker: &mut Worker, requests: &mut TextureRequests, root: &Path) -> BuilderState {
    let songs = library(root);
    state(worker.handle(
        requests,
        Request::Open {
            profiles_dir: root.join("skin-profiles"),
            songs: Some(songs),
            skin: Some("Base".into()),
            selected: None,
        },
    ))
}

#[test]
fn preview_files_follow_the_element_s_source() {
    let root = temp_dir();
    files(&root.join("base"), &["cursor.png"]);
    files(&root.join("other"), &["cursor@2x.png", "sliderb0.png"]);
    files(
        &root.join("default"),
        &["cursor.png", "normal-hitnormal.wav"],
    );
    let default = Skin::load_default(root.join("default")).unwrap();
    let base = Skin::load(root.join("base")).unwrap();
    let other = Skin::load(root.join("other")).unwrap();
    let mut chain = SkinChain::new(Some(base), default);
    let cursor = registry::element("cursor").unwrap();
    assert_eq!(
        preview_file(&chain, cursor),
        Some(PreviewFile::Image(
            root.join("base").join("cursor.png"),
            1.0
        ))
    );
    chain.set_override("cursor", Some(other.clone()));
    assert_eq!(
        preview_file(&chain, cursor),
        Some(PreviewFile::Image(
            root.join("other").join("cursor@2x.png"),
            2.0
        ))
    );
    chain.set_override("slider-ball", Some(other));
    assert_eq!(
        preview_file(&chain, registry::element("slider-ball").unwrap()),
        Some(PreviewFile::Image(
            root.join("other").join("sliderb0.png"),
            1.0
        )),
        "an animation shows its first frame"
    );
    let sound = registry::ELEMENTS
        .iter()
        .find(|e| e.textures.is_empty() && e.samples.iter().any(|s| s.name == "normal-hitnormal"))
        .unwrap();
    assert_eq!(
        preview_file(&chain, sound),
        Some(PreviewFile::Sample(
            root.join("default").join("normal-hitnormal.wav")
        ))
    );
}

#[test]
fn profiles_are_created_edited_renamed_and_deleted() {
    let root = temp_dir();
    let mut requests = requests();
    let mut worker = Worker::new();
    let start = open(&mut worker, &mut requests, &root);
    assert!(start.profiles.is_empty());
    assert_eq!(&*start.skins, ["Base".to_owned(), "Other".to_owned()]);
    assert_eq!(start.open, None);

    let made = state(worker.handle(
        &mut requests,
        Request::New {
            stem: "Profile".into(),
            base: Some("Base".into()),
        },
    ));
    assert_eq!(&*made.profiles, ["Profile 1".to_owned()]);
    assert_eq!(made.selected(), Some(0));

    let set = state(worker.handle(
        &mut requests,
        Request::SetSource {
            element: "cursor",
            source: Some(ElementSource::Skin("Other".into())),
        },
    ));
    let (_, profile) = set.open.as_ref().unwrap();
    assert_eq!(
        profile.source("cursor"),
        Some(&ElementSource::Skin("Other".into()))
    );
    let file = skin_profiles::profile_file(&root.join("skin-profiles"), "Profile 1");
    let (saved, _) = SkinProfile::load(&file).unwrap();
    assert_eq!(&saved, profile, "every change is saved at once");

    let listed = worker.handle(
        &mut requests,
        Request::ListFor {
            profiles_dir: root.join("skin-profiles"),
            skin: Some("Other".into()),
        },
    );
    assert!(
        matches!(&listed, Some(Reply::Profiles(p)) if p.is_empty()),
        "another skin has no presets"
    );
    worker.handle(
        &mut requests,
        Request::ListFor {
            profiles_dir: root.join("skin-profiles"),
            skin: Some("Base".into()),
        },
    );

    assert!(matches!(
        worker.handle(&mut requests, Request::Rename("a/b".into())),
        Some(Reply::Failed(Failure::NameTaken))
    ));
    let renamed = state(worker.handle(&mut requests, Request::Rename("Mine".into())));
    assert_eq!(&*renamed.profiles, ["Mine".to_owned()]);
    assert_eq!(renamed.open.as_ref().map(|(n, _)| n.as_str()), Some("Mine"));

    let gone = state(worker.handle(&mut requests, Request::Delete));
    assert!(gone.profiles.is_empty());
    assert_eq!(gone.open, None);
}

#[test]
fn previews_and_own_files() {
    let root = temp_dir();
    let mut requests = requests();
    let mut worker = Worker::new();
    open(&mut worker, &mut requests, &root);
    worker.handle(
        &mut requests,
        Request::New {
            stem: "Profile".into(),
            base: Some("Base".into()),
        },
    );
    let Some(Reply::Now(Preview::Image(now))) =
        worker.handle(&mut requests, Request::Show("cursor"))
    else {
        panic!("the base skin's cursor shows");
    };
    assert_eq!(now.scale, 1.0);
    let Some(Reply::Candidate(Preview::Image(candidate))) = worker.handle(
        &mut requests,
        Request::Candidate {
            element: "cursor",
            source: Some(Some(ElementSource::Skin("Other".into()))),
        },
    ) else {
        panic!("the other skin's cursor shows");
    };
    assert_eq!(candidate.scale, 2.0);
    assert!(matches!(
        worker.handle(
            &mut requests,
            Request::Candidate {
                element: "cursor",
                source: None,
            },
        ),
        Some(Reply::Candidate(Preview::None))
    ));
    assert!(!worker.state.files_available);

    let dropped = root.join("art.png");
    std::fs::write(&dropped, b"x").unwrap();
    let added = state(worker.handle(
        &mut requests,
        Request::AddFile {
            element: "cursor",
            path: dropped,
        },
    ));
    assert!(added.files_available);
    assert_eq!(
        added.open.as_ref().unwrap().1.source("cursor"),
        Some(&ElementSource::Files)
    );
    assert!(
        worker
            .handle(
                &mut requests,
                Request::AddFile {
                    element: "cursor",
                    path: root.join("notes.txt"),
                },
            )
            .is_none(),
        "a file the element cannot use is ignored"
    );
}

#[test]
fn a_link_releases_previews_after_the_draw_thread_moved_on() {
    let (commands, mut commands_rx) = rtrb::RingBuffer::new(8);
    let (_replies_tx, replies) = rtrb::RingBuffer::new(8);
    let shown = CursorShown::default();
    let mut link = BuilderLink {
        commands: Some(commands),
        replies: Some(replies),
        thread: None,
        shown: shown.share(),
        seq: 0,
        retiring: Vec::with_capacity(4),
    };
    let mut requests = requests();
    let handle = requests.load(vec![0], TextureKind::Standalone).unwrap();
    let seq = link.tick();
    shown.set(seq);
    link.retire(&Preview::Image(SkinImage { handle, scale: 1.0 }));
    link.tick();
    assert!(
        commands_rx.pop().is_err(),
        "the draw thread may still show it"
    );
    shown.set(seq + 1);
    link.tick();
    assert!(matches!(commands_rx.pop(), Ok(Request::Release(h)) if h == handle));
}

#[test]
fn a_preset_is_saved_as_a_skin() {
    let root = temp_dir();
    let mut requests = requests();
    let mut worker = Worker::new();
    open(&mut worker, &mut requests, &root);
    worker.handle(
        &mut requests,
        Request::New {
            stem: "Profile".into(),
            base: Some("Base".into()),
        },
    );
    worker.handle(
        &mut requests,
        Request::SetSource {
            element: "cursor",
            source: Some(ElementSource::Skin("Other".into())),
        },
    );
    let Some(Reply::Saved(Some(folder))) = worker.handle(&mut requests, Request::SaveAsSkin) else {
        panic!("the preset is saved");
    };
    assert_eq!(folder, "Profile 1");
    let out = root.join("Skins").join("Profile 1");
    assert!(
        out.join("cursor@2x.png").is_file(),
        "the other skin's cursor"
    );
    assert!(!out.join("cursor.png").exists(), "the base's cursor goes");
    assert!(
        out.join("hitcircle.png").is_file(),
        "the rest is the base's"
    );
}
