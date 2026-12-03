//! The JSON profile format and the skins a profile selects.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use slam_skin::profile::{ElementSource, ProfileError, SkinProfile};
use slam_skin::{Skin, SkinSource};

/// A temporary folder, removed on drop.
struct TempSkin(PathBuf);

impl TempSkin {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "slam-skin-profile-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn with(self, files: &[&str]) -> Self {
        for f in files {
            self.write(f, b"x");
        }
        self
    }

    fn write(&self, rel: &str, bytes: &[u8]) {
        let path = self.0.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn load(&self) -> Skin {
        Skin::load(&self.0).unwrap()
    }
}

impl Drop for TempSkin {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A profile with one override of every kind.
fn sample_profile() -> SkinProfile {
    let mut overrides = BTreeMap::new();
    overrides.insert("cursor".into(), ElementSource::Skin("WhiteCat".into()));
    overrides.insert("hitcircle".into(), ElementSource::Files);
    overrides.insert("health-bar".into(), ElementSource::Default);
    SkinProfile {
        base: Some("Rafis".into()),
        overrides,
    }
}

#[test]
fn json_round_trip() {
    let profile = sample_profile();
    let text = profile.to_json();
    let (parsed, warnings) = SkinProfile::from_json(&text).unwrap();
    assert_eq!(parsed, profile);
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    // Writing the parsed profile again gives the same text.
    assert_eq!(parsed.to_json(), text);
    // The format is always written.
    assert!(text.contains("\"format\": 1"), "{text}");
    // A profile without a base skin leaves the key out.
    let bare = SkinProfile::default().to_json();
    assert!(!bare.contains("base"), "{bare}");
}

#[test]
fn file_round_trip() {
    let dir = TempSkin::new();
    let path = dir.path().join("skin-profiles/rafis.json");
    let profile = sample_profile();
    profile.save(&path).unwrap();
    assert!(path.is_file());
    assert!(!dir.path().join("skin-profiles/rafis.json.tmp").exists());
    let (loaded, warnings) = SkinProfile::load(&path).unwrap();
    assert_eq!(loaded, profile);
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
}

#[test]
fn unknown_element_and_malformed_source_warn() {
    let text = concat!(
        r#"{"format": 1, "overrides": {"#,
        r#""not-an-element": {"default": true},"#,
        r#""cursor": {"skin": 5},"#,
        r#""hitcircle": {"files": true}"#,
        r#"}}"#
    );
    let (profile, warnings) = SkinProfile::from_json(text).unwrap();
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings.iter().any(|w| w.contains("not-an-element")));
    assert!(warnings.iter().any(|w| w.contains("\"cursor\"")));
    assert_eq!(
        profile.overrides,
        [("hitcircle".to_owned(), ElementSource::Files)]
            .into_iter()
            .collect()
    );
    assert_eq!(profile.base, None);
}

#[test]
fn missing_format_is_a_json_error() {
    assert!(matches!(
        SkinProfile::from_json(r#"{"base": "Rafis"}"#).unwrap_err(),
        ProfileError::Json(_)
    ));
}

#[test]
fn newer_format_is_unsupported() {
    assert!(matches!(
        SkinProfile::from_json(r#"{"format": 2}"#).unwrap_err(),
        ProfileError::UnsupportedFormat(2)
    ));
}

#[test]
fn missing_base_folder_loads_without_base() {
    let skins = TempSkin::new();
    let files = TempSkin::new();
    let profile = SkinProfile {
        base: Some("NoSuchSkin".into()),
        ..SkinProfile::default()
    };
    let loaded = profile.load_skins(skins.path(), files.path());
    assert!(loaded.base.is_none());
    let chain = loaded.into_chain(TempSkin::new().load());
    assert_eq!(
        chain.base().skin(SkinSource::User).root(),
        chain.skin(SkinSource::Default).root()
    );
}

#[test]
fn overrides_pick_skins_per_element() {
    let skins = TempSkin::new().with(&[
        "Rafis/cursor.png",
        "Rafis/hitcircle.png",
        "WhiteCat/cursor.png",
    ]);
    let files = TempSkin::new().with(&["hitcircle.png"]);
    let default = TempSkin::new().with(&["cursor.png"]);

    let mut profile = sample_profile();
    // A source that cannot be loaded: the element must fall back to the base skin.
    profile
        .overrides
        .insert("slider-body".into(), ElementSource::Skin("Gone".into()));

    let loaded = profile.load_skins(skins.path(), files.path());
    let base = loaded
        .base
        .as_ref()
        .expect("the base skin folder exists")
        .root()
        .to_path_buf();
    assert_eq!(base, skins.path().join("Rafis"));

    let chain = loaded.into_chain(default.load());

    // `cursor` comes from the other skin folder, while the base skin's own lookup is used by
    // everything the profile does not take over.
    let cursor = chain.element("cursor").texture("cursor").unwrap();
    assert_eq!(cursor.value.path, skins.path().join("WhiteCat/cursor.png"));
    assert!(cursor.value.path.starts_with(skins.path().join("WhiteCat")));
    let base_cursor = chain.base().texture("cursor").unwrap();
    assert_eq!(
        base_cursor.value.path,
        skins.path().join("Rafis/cursor.png")
    );
    assert!(base_cursor.value.path.starts_with(&base));
    // The chain's own texture lookup follows the element that owns the texture.
    assert_eq!(
        chain.texture("cursor").unwrap().value.path,
        cursor.value.path
    );

    // `hitcircle` comes from the files folder.
    let hitcircle = chain.element("hitcircle").texture("hitcircle").unwrap();
    assert_eq!(hitcircle.value.path, files.path().join("hitcircle.png"));
    assert!(hitcircle.value.path.starts_with(files.path()));

    // `health-bar` is the bundled default skin.
    let overridden: Vec<&str> = chain.overridden().collect();
    assert!(overridden.contains(&"cursor"), "{overridden:?}");
    assert!(overridden.contains(&"hitcircle"), "{overridden:?}");
    assert!(overridden.contains(&"health-bar"), "{overridden:?}");
    assert_eq!(
        chain.element("health-bar").skin(SkinSource::User).root(),
        chain.skin(SkinSource::Default).root()
    );

    // The failed source is not part of the chain, so the element uses the base skin.
    assert!(!overridden.contains(&"slider-body"), "{overridden:?}");
    assert_eq!(
        chain.element("slider-body").skin(SkinSource::User).root(),
        base,
    );
}

#[test]
fn skin_names_must_be_folder_names() {
    let json = r#"{ "format": 1, "base": "../Outside",
        "overrides": { "cursor": { "skin": "/abs" }, "hitcircle": { "skin": "a/b" },
                       "approach-circle": { "skin": "Fine" } } }"#;
    let (profile, warnings) = SkinProfile::from_json(json).unwrap();
    assert_eq!(profile.base, None);
    assert_eq!(warnings.len(), 3);
    assert_eq!(
        profile.overrides.get("approach-circle"),
        Some(&ElementSource::Skin("Fine".into()))
    );
    assert_eq!(profile.overrides.len(), 1);
}
