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
