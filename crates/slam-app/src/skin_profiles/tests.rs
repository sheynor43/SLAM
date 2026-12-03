use std::sync::atomic::{AtomicU32, Ordering};

use slam_skin::SkinSource;

use super::*;

fn temp_dir() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "slam-skin-profiles-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn skin(dir: &Path, files: &[&str]) {
    std::fs::create_dir_all(dir).unwrap();
    for f in files {
        std::fs::write(dir.join(f), b"x").unwrap();
    }
}

#[test]
fn a_profile_replaces_the_skin_and_puts_the_beatmap_after_it() {
    let root = temp_dir();
    let skins = root.join("Skins");
    skin(&skins.join("Base"), &["hitcircle.png", "cursor.png"]);
    skin(&skins.join("Other"), &["cursor.png"]);
    skin(&root.join("default"), &["hitcircle.png"]);
    let file = profile_file(&root.join("skin-profiles"), "mine");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(
        &file,
        r#"{ "format": 1, "base": "Base", "overrides": { "cursor": { "skin": "Other" } } }"#,
    )
    .unwrap();
    let choice = ProfileChoice {
        file,
        skins_root: skins.clone(),
        beatmap_first: false,
    };
    let default = Skin::load(root.join("default")).unwrap();
    let chain = user_chain(Some(&choice), Some(&skins.join("Other")), default);
    let cursor = chain.texture("cursor").unwrap();
    assert!(cursor.value.path.starts_with(skins.join("Other")));
    let circle = chain.texture("hitcircle").unwrap();
    assert!(circle.value.path.starts_with(skins.join("Base")));
    assert_eq!(
        chain.sources().next().map(|(s, _)| s),
        Some(SkinSource::User)
    );
    assert!(!chain.base().beatmap_first());
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn an_unreadable_profile_falls_back_to_the_skin() {
    let root = temp_dir();
    skin(&root.join("Plain"), &["hitcircle.png"]);
    skin(&root.join("default"), &["hitcircle.png"]);
    let choice = ProfileChoice {
        file: root.join("missing.json"),
        skins_root: root.clone(),
        beatmap_first: false,
    };
    let default = Skin::load(root.join("default")).unwrap();
    let chain = user_chain(Some(&choice), Some(&root.join("Plain")), default);
    let circle = chain.texture("hitcircle").unwrap();
    assert!(circle.value.path.starts_with(root.join("Plain")));
    // Without a profile, the beatmap's skin stays first.
    assert!(chain.base().beatmap_first());
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn list_create_rename_and_delete_profiles() {
    let dir = temp_dir().join("skin-profiles");
    assert!(list(&dir).is_empty());
    let a = create(&dir, "Profile", Some("Rafis")).unwrap();
    let b = create(&dir, "Profile", None).unwrap();
    assert_eq!((a.as_str(), b.as_str()), ("Profile 1", "Profile 2"));
    assert_eq!(list(&dir), ["Profile 1", "Profile 2"]);
    let (loaded, _) = SkinProfile::load(&profile_file(&dir, &a)).unwrap();
    assert_eq!(loaded.base.as_deref(), Some("Rafis"));

    std::fs::create_dir_all(dir.join("Profile 1")).unwrap();
    std::fs::write(dir.join("Profile 1").join("cursor.png"), b"x").unwrap();
    assert!(
        rename(&dir, "Profile 1", "Profile 2").is_err(),
        "name taken"
    );
    assert!(rename(&dir, "Profile 1", "a/b").is_err(), "not a name");
    rename(&dir, "Profile 1", "Mine").unwrap();
    assert_eq!(list(&dir), ["Mine", "Profile 2"]);
    assert!(dir.join("Mine").join("cursor.png").is_file());
    assert!(!dir.join("Profile 1").exists());

    delete(&dir, "Mine").unwrap();
    assert_eq!(list(&dir), ["Profile 2"]);
    assert!(!dir.join("Mine").exists());
    delete(&dir, "Gone").unwrap();
}

#[test]
fn profile_names() {
    assert!(is_profile_name("My skin 2"));
    for bad in [
        "", " a", "a ", ".", "..", "a.", "a/b", "a\\b", "c:", "a?", "a|b",
    ] {
        assert!(!is_profile_name(bad), "{bad:?}");
    }
}

#[test]
fn a_dropped_file_becomes_the_element_s_own_file() {
    let root = temp_dir();
    let dir = root.join("skin-profiles");
    let name = create(&dir, "Profile", None).unwrap();
    let cursor = slam_skin::registry::element("cursor").unwrap();
    assert!(!has_own_files(&dir, &name, cursor));
    let dropped = root.join("art@2x.png");
    std::fs::write(&dropped, b"png").unwrap();
    let copy = add_own_file(&dir, &name, cursor, &dropped).unwrap();
    assert_eq!(copy.as_deref(), Some("cursor@2x.png"));
    assert!(has_own_files(&dir, &name, cursor));
    let (profile, _) = SkinProfile::load(&profile_file(&dir, &name)).unwrap();
    assert_eq!(
        profile.source("cursor"),
        Some(&slam_skin::profile::ElementSource::Files)
    );
    let text = root.join("readme.txt");
    std::fs::write(&text, b"t").unwrap();
    assert_eq!(add_own_file(&dir, &name, cursor, &text).unwrap(), None);
}

#[test]
fn presets_are_listed_under_their_skin() {
    let dir = temp_dir().join("skin-profiles");
    create(&dir, "A", Some("Rafis")).unwrap();
    create(&dir, "B", None).unwrap();
    create(&dir, "C", Some("Rafis")).unwrap();
    std::fs::write(dir.join("broken.json"), "{").unwrap();
    assert_eq!(list_for(&dir, Some("Rafis")), ["A 1", "C 1"]);
    assert_eq!(list_for(&dir, None), ["B 1"]);
    assert!(list_for(&dir, Some("Other")).is_empty());
}
