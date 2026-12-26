use std::sync::atomic::{AtomicU32, Ordering};

use super::*;

fn temp_store(tag: &str) -> (LayoutStore, PathBuf) {
    static N: AtomicU32 = AtomicU32::new(0);
    let root = std::env::temp_dir().join(format!(
        "slam-hud-layouts-{tag}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    (LayoutStore::new(root.join("hud-layouts")), root)
}

fn id(s: &str) -> LayoutId {
    LayoutId::parse(s).unwrap()
}

#[test]
fn no_root_lists_only_builtins() {
    let (store, root) = temp_store("empty");
    let list = store.list();
    let ids: Vec<_> = list.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["builtin:stable", "builtin:skin"]);
    assert!(list.iter().all(|e| e.builtin));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn duplicating_a_builtin_makes_an_editable_copy() {
    let (store, root) = temp_store("dup");
    let new = store.duplicate(&id("builtin:skin"), "My HUD!").unwrap();
    assert_eq!(new.as_str(), "my-hud");
    assert!(store.sprites_dir(&new).unwrap().is_dir());
    let list = store.list();
    assert_eq!(list.len(), 3);
    assert_eq!(list[2].id, new);
    assert!(!list[2].builtin);
    let mut copy = store.load(&new).unwrap();
    assert_eq!(copy.name, "My HUD!");
    let mut original = Builtin::Skin.layout();
    copy.name.clear();
    original.name.clear();
    assert_eq!(copy, original);
    let _ = std::fs::remove_dir_all(&root);
}

fn results_store(tag: &str) -> (LayoutStore, PathBuf) {
    let (_, root) = temp_store(tag);
    (LayoutStore::results(root.join("results-layouts")), root)
}

#[test]
fn the_results_store_lists_its_own_builtins() {
    let (store, root) = results_store("results-list");
    let ids: Vec<_> = store
        .list()
        .iter()
        .map(|e| e.id.as_str().to_owned())
        .collect();
    assert_eq!(ids, ["builtin:stable", "builtin:skin", "builtin:slam"]);
    // SLAM's of its parts (ADR-0301), "Like stable" of lazer's Legacy components
    // (ADR-0303); without a skin folder "Like lazer" is what a Legacy skin without
    // `Results.json` places: stable's components.
    let slam = store.load(&id("builtin:slam")).unwrap();
    assert!(slam.gameplay.is_empty());
    assert_eq!(slam.results.len(), 13);
    assert_eq!(
        store.load(&id("builtin:skin")).unwrap().results,
        slam_ui::results::legacy::builtin_stable_section(false)
    );
    let stable = store.load(&id("builtin:stable")).unwrap();
    assert_eq!(
        stable.results,
        slam_ui::results::legacy::builtin_stable_section(false)
    );
    assert!(slam_ui::results::legacy::is_stable_section(&stable.results));
    assert!(store.save(&id("builtin:slam"), &slam).is_err());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_results_layout_is_copied_saved_and_listed_apart_from_the_huds() {
    let (store, root) = results_store("results-copy");
    let new = store.duplicate(&id("builtin:slam"), "My screen").unwrap();
    assert_eq!(new.as_str(), "my-screen");
    let mut layout = store.load(&new).unwrap();
    assert_eq!(layout.name, "My screen");
    layout.results.truncate(3);
    store.save(&new, &layout).unwrap();
    assert_eq!(store.load(&new).unwrap().results.len(), 3);
    let list = store.list();
    assert_eq!(list.len(), 4);
    assert!(!list[3].builtin);
    // The HUD's store keeps another folder.
    let hud = LayoutStore::new(root.join("hud-layouts"));
    assert!(hud.list().iter().all(|e| e.builtin));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_editor_saves_a_results_section_through_the_thread() {
    use super::worker::{Reply, Request, Save, Saved, handle};
    let (store, root) = results_store("results-save");
    let elements = results_builtin(ResultsChoice::Slam).results[..2].to_vec();
    let reply = handle(
        &store,
        Request::Save(Save::NewLayout {
            from: id("builtin:slam"),
            name: "Two".into(),
            elements: elements.clone(),
            skin: Default::default(),
            folders: Vec::new(),
        }),
    );
    let Reply::Saved(Saved::Layout {
        id: new,
        elements: saved,
        ..
    }) = reply
    else {
        panic!("{reply:?}");
    };
    assert_eq!(saved, elements);
    let layout = store.load(&new).unwrap();
    assert_eq!(layout.results, elements);
    assert!(layout.gameplay.is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn duplicating_twice_suffixes_the_id() {
    let (store, root) = temp_store("twice");
    let a = store.duplicate(&id("builtin:stable"), "x").unwrap();
    let b = store.duplicate(&id("builtin:stable"), "x").unwrap();
    assert_eq!((a.as_str(), b.as_str()), ("x", "x-2"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn duplicate_copies_sprite_folders_whole() {
    let (store, root) = temp_store("sprites");
    let a = store.duplicate(&id("builtin:stable"), "a").unwrap();
    let dir = store.sprites_dir(&a).unwrap();
    std::fs::write(dir.join("s.png"), b"png").unwrap();
    // An element's sprite folder (ADR-0196) and a folder inside it.
    std::fs::create_dir_all(dir.join("digits/fonts")).unwrap();
    std::fs::write(dir.join("digits/score-0.png"), b"zero").unwrap();
    std::fs::write(dir.join("digits/fonts/score-1.png"), b"one").unwrap();
    let b = store.duplicate(&a, "b").unwrap();
    let copy = store.sprites_dir(&b).unwrap();
    assert_eq!(std::fs::read(copy.join("s.png")).unwrap(), b"png");
    assert_eq!(
        std::fs::read(copy.join("digits/score-0.png")).unwrap(),
        b"zero"
    );
    assert_eq!(
        std::fs::read(copy.join("digits/fonts/score-1.png")).unwrap(),
        b"one"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn builtins_are_read_only() {
    let (store, root) = temp_store("ro");
    let b = id("builtin:stable");
    let layout = store.load(&b).unwrap();
    assert!(matches!(
        store.save(&b, &layout),
        Err(StoreError::ReadOnly(_))
    ));
    assert!(matches!(
        store.rename(&b, "x"),
        Err(StoreError::ReadOnly(_))
    ));
    assert!(matches!(store.delete(&b), Err(StoreError::ReadOnly(_))));
    assert!(store.sprites_dir(&b).is_none());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rename_keeps_the_id_and_delete_removes() {
    let (store, root) = temp_store("rename");
    let a = store.duplicate(&id("builtin:stable"), "old").unwrap();
    store.rename(&a, "New name").unwrap();
    let list = store.list();
    assert_eq!(list[2].id, a);
    assert_eq!(list[2].name, "New name");
    store.delete(&a).unwrap();
    assert_eq!(store.list().len(), 2);
    assert!(matches!(store.delete(&a), Err(StoreError::NotFound(_))));
    assert!(matches!(store.load(&a), Err(StoreError::NotFound(_))));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn save_then_load_round_trips() {
    let (store, root) = temp_store("save");
    let a = store.duplicate(&id("builtin:stable"), "a").unwrap();
    let mut layout = store.load(&a).unwrap();
    layout.gameplay[0].alpha = 0.5;
    layout.version = 0;
    store.save(&a, &layout).unwrap();
    layout.version = LAYOUT_VERSION;
    assert_eq!(store.load(&a).unwrap(), layout);
    assert!(matches!(
        store.save(&id("nope"), &layout),
        Err(StoreError::NotFound(_))
    ));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn list_skips_broken_and_badly_named_folders() {
    let (store, root) = temp_store("skip");
    let a = store.duplicate(&id("builtin:stable"), "good").unwrap();
    let bad = store.dir(&id("broken"));
    std::fs::create_dir_all(&bad).unwrap();
    std::fs::write(bad.join(LAYOUT_FILE), "{ not json").unwrap();
    std::fs::create_dir_all(store.root.join("Bad Id")).unwrap();
    std::fs::create_dir_all(store.root.join("empty")).unwrap();
    let list = store.list();
    assert_eq!(list.len(), 3);
    assert_eq!(list[2].id, a);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn user_layouts_sort_by_name_ignoring_case() {
    let (store, root) = temp_store("sort");
    store.duplicate(&id("builtin:stable"), "b").unwrap();
    store.duplicate(&id("builtin:stable"), "A").unwrap();
    let names: Vec<_> = store.list().into_iter().skip(2).map(|e| e.name).collect();
    assert_eq!(names, ["A", "b"]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn id_parsing() {
    for bad in [
        "../x",
        "a/b",
        "A",
        "",
        &"a".repeat(65),
        "builtin:other",
        "a:b",
    ] {
        assert!(LayoutId::parse(bad).is_none(), "{bad}");
    }
    assert!(LayoutId::parse("builtin:stable").unwrap().is_builtin());
    assert!(LayoutId::parse(&"a".repeat(64)).is_some());
    assert!(!LayoutId::parse("my_hud-2").unwrap().is_builtin());
}

#[test]
fn slug_rules() {
    assert_eq!(slug("My HUD!"), "my-hud");
    assert_eq!(slug("Привет"), "layout");
    assert_eq!(slug("--a   b--"), "a-b");
    assert_eq!(slug(&"a".repeat(80)).len(), 48);
}

#[test]
fn rename_refuses_a_taken_name_but_allows_a_case_change() {
    let (store, root) = temp_store("taken");
    let a = store.duplicate(&id("builtin:stable"), "Alpha").unwrap();
    let b = store.duplicate(&id("builtin:stable"), "Beta").unwrap();
    assert!(matches!(
        store.rename(&b, "alpha"),
        Err(StoreError::NameTaken)
    ));
    assert!(matches!(
        store.rename(&b, "Stable"),
        Err(StoreError::NameTaken)
    ));
    store.rename(&a, "ALPHA").unwrap();
    assert!(store.name_taken("beta", None));
    assert!(!store.name_taken("beta", Some(&b)));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_copy_name_is_numbered_only_when_taken() {
    let name = |n: Option<u32>| match n {
        None => "Mine (copy)".to_owned(),
        Some(n) => format!("Mine (copy {n})"),
    };
    assert_eq!(unique_copy_name(name, |_| false), "Mine (copy)");
    let taken = ["Mine (copy)", "Mine (copy 2)"];
    assert_eq!(
        unique_copy_name(name, |n| taken.contains(&n)),
        "Mine (copy 3)"
    );
}

#[test]
fn another_layouts_folders_replace_those_staged_before() {
    let root = std::env::temp_dir().join(format!("slam-stage-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let store = LayoutStore::new(root.clone());
    let names = ["score".to_owned()];
    for text in ["one", "two"] {
        let id = LayoutId::parse(text).unwrap();
        let own = store.sprites_dir(&id).unwrap().join("score");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("a.txt"), text).unwrap();
        store.stage(&id, &names).unwrap();
        let staged = store.staged_dir().join("score/a.txt");
        assert_eq!(std::fs::read_to_string(staged).unwrap(), text);
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn like_lazer_reads_the_skin_s_results_file_and_its_base_without_one() {
    let (store, root) = results_store("results-skin");
    let skin = root.join("skin");
    std::fs::create_dir_all(&skin).unwrap();
    let like_lazer = || {
        store
            .with_skin(Some(skin.clone()))
            .load(&id("builtin:skin"))
            .unwrap()
            .results
    };
    // A Legacy skin without the file: stable's components.
    assert!(slam_ui::results::legacy::is_stable_section(&like_lazer()));
    // An Argon skin without it: Argon's panels (ADR-0306).
    std::fs::write(
        skin.join("skininfo.json"),
        r#"{"InstantiationInfo": "osu.Game.Skinning.ArgonSkin, osu.Game"}"#,
    )
    .unwrap();
    assert_eq!(
        like_lazer(),
        slam_ui::results::argon::builtin_argon_section()
    );
    assert!(!slam_ui::results::legacy::is_stable_section(&like_lazer()));
    // The file's `global` section, at stable's units (lazer's less its 1.6), its name in
    // any case.
    std::fs::write(
        skin.join("results.json"),
        r#"{"Version": 1, "DrawableInfo": {"global": [
            {"Type": "osu.Game.Screens.RankingV2.Legacy.LegacyRankingGrade, osu.Game",
             "Anchor": 4, "Origin": 4, "Position": {"x": -160, "y": 320}}
        ]}}"#,
    )
    .unwrap();
    let read = like_lazer();
    assert_eq!(read.len(), 1);
    assert!(slam_ui::results::legacy::is_stable_section(&read));
    assert_eq!(read[0].position, [-100.0, 200.0]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn like_stable_written_into_a_skin_s_results_file_reads_back_in_place() {
    let (_, root) = results_store("results-write");
    let skin = root.join("skin");
    std::fs::create_dir_all(&skin).unwrap();
    let mut section = slam_ui::results::legacy::builtin_stable_section(false);
    section[3].position = [-150.0, 250.0];
    section[3].rotation = -12.0;
    let written = lazer::save_target(
        &skin,
        &section,
        false,
        slam_formats::lazer_hud::LazerTarget::Results,
    )
    .unwrap();
    assert_eq!(written.len(), section.len());
    assert!(skin.join("Results.json").is_file());
    assert!(!skin.join("MainHUDComponents.json").exists());
    let read = lazer::results_of_skin(&skin).unwrap();
    assert_eq!(read.len(), section.len());
    for (a, b) in read.iter().zip(&section) {
        assert_eq!(a.component, b.component);
        assert_eq!(a.anchor, b.anchor);
        assert_eq!(a.origin, b.origin);
        assert!((a.position[0] - b.position[0]).abs() < 1e-3, "{a:?}");
        assert!((a.position[1] - b.position[1]).abs() < 1e-3, "{a:?}");
        assert!((a.rotation - b.rotation).abs() < 1e-3);
        assert!((a.alpha - b.alpha).abs() < 1e-3, "{a:?}");
    }
    let _ = std::fs::remove_dir_all(&root);
}
