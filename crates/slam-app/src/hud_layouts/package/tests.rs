use std::io::Cursor;
use std::sync::atomic::{AtomicU32, Ordering};

use slam_ui::hud_layout::Builtin;

use super::*;
use crate::import::tests::raw_zip;

fn temp_store(tag: &str) -> (LayoutStore, PathBuf) {
    static N: AtomicU32 = AtomicU32::new(0);
    let root = std::env::temp_dir().join(format!(
        "slam-slamhud-{tag}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    (LayoutStore::new(root.join("hud-layouts")), root)
}

fn id(s: &str) -> LayoutId {
    LayoutId::parse(s).unwrap()
}

/// Test images "decode" when they start with `IMG`.
fn image_ok(bytes: &[u8]) -> bool {
    bytes.starts_with(b"IMG")
}

fn import(store: &LayoutStore, bytes: Vec<u8>) -> Result<LayoutId> {
    store.import_from(Cursor::new(bytes), &image_ok, "Layout")
}

/// The folders in the store root, sorted.
fn folders(store: &LayoutStore) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(&store.root)
        .map(|read| {
            read.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

fn layout_json(version: u32, name: &str) -> Vec<u8> {
    format!(r#"{{"version":{version},"name":"{name}","gameplay":[]}}"#).into_bytes()
}

#[test]
fn export_then_import_keeps_the_layout_and_its_sprites() {
    let (store, root) = temp_store("roundtrip");
    let mine = store.duplicate(&id("builtin:skin"), "Mine").unwrap();
    let sprites = store.sprites_dir(&mine).unwrap();
    fs::create_dir_all(sprites.join("score/fonts")).unwrap();
    fs::write(sprites.join("score/score-0@2x.png"), b"IMG zero").unwrap();
    fs::write(sprites.join("score/fonts/score-1.jpg"), b"IMG one").unwrap();
    fs::write(
        sprites.join("score/skin.ini"),
        b"[Fonts]\nScorePrefix: fonts/score\n",
    )
    .unwrap();

    let bytes = store.package(&mine).unwrap();
    // Equal content packs to equal bytes.
    assert_eq!(store.package(&mine).unwrap(), bytes);
    let copy = import(&store, bytes).unwrap();

    assert_eq!(copy.as_str(), "mine-2");
    let (mut a, mut b) = (store.load(&mine).unwrap(), store.load(&copy).unwrap());
    assert_eq!(b.name, "Mine (2)");
    a.name.clear();
    b.name.clear();
    assert_eq!(a, b);
    let copied = store.sprites_dir(&copy).unwrap();
    for file in [
        "score/score-0@2x.png",
        "score/fonts/score-1.jpg",
        "score/skin.ini",
    ] {
        assert_eq!(
            fs::read(copied.join(file)).unwrap(),
            fs::read(sprites.join(file)).unwrap(),
            "{file}"
        );
    }
    assert!(!folders(&store).iter().any(|f| f.starts_with('.')));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_builtin_exports_without_sprites_and_imports_as_an_own_layout() {
    let (store, root) = temp_store("builtin");
    let bytes = store.package(&id("builtin:skin")).unwrap();
    let new = import(&store, bytes).unwrap();
    assert!(!new.is_builtin());
    let mut layout = store.load(&new).unwrap();
    let mut original = Builtin::Skin.layout();
    // The built-in has the name already.
    assert_eq!(layout.name, format!("{} (2)", original.name));
    layout.name.clear();
    original.name.clear();
    assert_eq!(layout, original);
    assert!(store.sprites_dir(&new).unwrap().is_dir());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn export_writes_a_numbered_file_when_the_name_is_taken() {
    let (store, root) = temp_store("export");
    let exports = store.exports_dir();
    assert_eq!(exports, root.join("exports"));
    let a = store
        .export(&id("builtin:stable"), "My: HUD?", &exports)
        .unwrap();
    let b = store
        .export(&id("builtin:stable"), "My: HUD?", &exports)
        .unwrap();
    assert_eq!(a, exports.join("My_ HUD_.slamhud"));
    assert_eq!(b, exports.join("My_ HUD_ (2).slamhud"));
    assert_eq!(fs::read(&a).unwrap(), fs::read(&b).unwrap());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn file_stems_are_safe_everywhere() {
    assert_eq!(file_stem("a/b\\c"), "a_b_c");
    assert_eq!(file_stem("  name.. "), "name");
    assert_eq!(file_stem("..."), "layout");
    assert_eq!(file_stem(""), "layout");
    assert_eq!(file_stem("CON"), "CON_");
    assert_eq!(file_stem("com1.x"), "com1.x_");
    assert_eq!(file_stem("COMPACT"), "COMPACT");
    assert_eq!(file_stem("Раскладка"), "Раскладка");
}

#[test]
fn a_broken_archive_leaves_nothing_behind() {
    let (store, root) = temp_store("broken");
    let err = import(&store, b"not a zip at all".to_vec()).unwrap_err();
    assert!(matches!(err, PackageError::Archive(_)), "{err}");
    // Cut short: the central directory is gone.
    let mut bytes = store.package(&id("builtin:stable")).unwrap();
    bytes.truncate(bytes.len() / 2);
    assert!(import(&store, bytes).is_err());
    assert!(folders(&store).is_empty());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn names_leaving_the_folder_are_not_written() {
    let (store, root) = temp_store("slip");
    let layout = layout_json(LAYOUT_VERSION, "Slip");
    let bytes = raw_zip(&[
        ("layout.json", &layout),
        ("../evil.png", b"IMG"),
        ("sprites/../../evil2.png", b"IMG"),
        ("/abs.png", b"IMG"),
        ("sprites/ok.png", b"IMG"),
    ]);
    let new = import(&store, bytes).unwrap();
    let sprites = store.sprites_dir(&new).unwrap();
    assert!(sprites.join("ok.png").is_file());
    assert!(!root.join("evil.png").exists());
    assert!(!root.join("hud-layouts/evil.png").exists());
    assert!(!root.join("evil2.png").exists());
    assert!(!root.join("abs.png").exists());
    assert_eq!(folders(&store), ["slip"]);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn only_images_that_decode_and_skin_ini_are_taken() {
    let (store, root) = temp_store("filter");
    let layout = layout_json(LAYOUT_VERSION, "Filter");
    let bytes = raw_zip(&[
        ("layout.json", &layout),
        ("sprites/a/good.png", b"IMG"),
        ("sprites/a/broken.png", b"garbage"),
        ("sprites/a/SKIN.INI", b"[General]"),
        ("sprites/a/run.exe", b"MZ"),
        ("readme.txt", b"hi"),
    ]);
    let new = import(&store, bytes).unwrap();
    let dir = store.sprites_dir(&new).unwrap().join("a");
    assert!(dir.join("good.png").is_file());
    assert!(dir.join("SKIN.INI").is_file());
    assert!(!dir.join("broken.png").exists());
    assert!(!dir.join("run.exe").exists());
    assert!(!store.dir(&new).join("readme.txt").exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_newer_or_missing_layout_is_refused() {
    let (store, root) = temp_store("version");
    let newer = layout_json(LAYOUT_VERSION + 1, "Future");
    let err = import(&store, raw_zip(&[("layout.json", &newer)])).unwrap_err();
    assert!(
        matches!(
            err,
            PackageError::Layout(LayoutError::UnsupportedVersion(_))
        ),
        "{err}"
    );
    let err = import(&store, raw_zip(&[("sprites/a.png", b"IMG")])).unwrap_err();
    assert!(matches!(err, PackageError::NoLayout), "{err}");
    let err = import(&store, raw_zip(&[("layout.json", b"{ nope")])).unwrap_err();
    assert!(matches!(err, PackageError::Layout(_)), "{err}");
    assert!(folders(&store).is_empty());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn too_many_files_are_refused() {
    let (store, root) = temp_store("many");
    let mut writer = ArchiveWriter::new(Cursor::new(Vec::new()));
    writer
        .add_file("layout.json", &layout_json(LAYOUT_VERSION, "Many"))
        .unwrap();
    for i in 0..MAX_FILES {
        writer
            .add_file(&format!("sprites/{i}.png"), b"IMG")
            .unwrap();
    }
    let bytes = writer.finish().unwrap().into_inner();
    let err = import(&store, bytes).unwrap_err();
    assert!(matches!(err, PackageError::TooManyFiles), "{err}");
    assert!(folders(&store).is_empty());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_file_over_the_size_limit_is_refused_unread() {
    let (store, root) = temp_store("size");
    fs::create_dir_all(&root).unwrap();
    let path = root.join("big.slamhud");
    let file = File::create(&path).unwrap();
    file.set_len(MAX_PACKAGE_BYTES + 1).unwrap();
    let err = store.import(&path, &image_ok, "Layout").unwrap_err();
    assert!(matches!(err, PackageError::TooLarge), "{err}");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn unnamed_layouts_use_the_drop_language_and_keep_unique_names() {
    let (store, root) = temp_store("unnamed");
    let loc = slam_ui::i18n::Localizer::builtin().unwrap();
    loc.set_language("zh-CN").unwrap();
    let targets = crate::import::Targets {
        hud_layouts: Some(store.root.clone()),
        unnamed_layout: Some(loc.format("import-unnamed-layout", None).into_owned()),
        ..Default::default()
    };
    fs::create_dir_all(&root).unwrap();
    let path = root.join("unnamed.slamhud");
    for name in ["  ", "", "My HUD"] {
        let layout = layout_json(LAYOUT_VERSION, name);
        fs::write(&path, raw_zip(&[("layout.json", &layout)])).unwrap();
        crate::import::import(&path, &targets).unwrap();
    }
    let names: Vec<_> = store.list().into_iter().map(|e| e.name).collect();
    for expected in ["未命名布局", "未命名布局 (2)", "My HUD"] {
        assert!(names.iter().any(|name| name == expected), "{names:?}");
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn dropping_a_slamhud_imports_it_and_keeps_the_file() {
    let (store, root) = temp_store("drop");
    let path = root.join("shared.slamhud");
    fs::create_dir_all(&root).unwrap();
    let layout = layout_json(LAYOUT_VERSION, "Shared");
    fs::write(&path, raw_zip(&[("layout.json", &layout)])).unwrap();
    let targets = crate::import::Targets {
        hud_layouts: Some(store.root.clone()),
        ..Default::default()
    };
    let kind = crate::import::import(&path, &targets).unwrap();
    assert_eq!(kind, crate::import::Kind::HudLayout);
    assert!(path.exists());
    let names: Vec<String> = store.list().into_iter().map(|e| e.name).collect();
    assert!(names.contains(&"Shared".to_owned()), "{names:?}");
    // Without the folder it is not imported.
    assert!(matches!(
        crate::import::import(&path, &crate::import::Targets::default()),
        Err(crate::import::ImportError::NoFolder)
    ));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_results_layout_goes_to_a_slamresults_and_comes_back_with_its_gif() {
    let (hud, root) = temp_store("results");
    let store = LayoutStore::results(root.join("results-layouts"));
    let mine = store.duplicate(&id("builtin:stable"), "My stable").unwrap();
    let sprites = store.sprites_dir(&mine).unwrap();
    fs::create_dir_all(sprites.join("image")).unwrap();
    fs::write(sprites.join("image/cat.gif"), b"IMG cat").unwrap();
    let exports = root.join("exports");
    let path = store.export(&mine, "My stable", &exports).unwrap();
    assert_eq!(
        path.extension().and_then(|e| e.to_str()),
        Some("slamresults")
    );
    let bytes = fs::read(&path).unwrap();
    let back = import(&store, bytes.clone()).unwrap();
    let layout = store.load(&back).unwrap();
    assert_eq!(layout.name, "My stable (2)");
    assert!(slam_ui::results::legacy::is_stable_section(&layout.results));
    assert!(
        store
            .sprites_dir(&back)
            .unwrap()
            .join("image/cat.gif")
            .is_file()
    );
    // A HUD's store takes no results layout, a results store no HUD's.
    let hud_file = layout_json(LAYOUT_VERSION, "Hud");
    assert!(matches!(
        import(&store, raw_zip(&[("layout.json", &hud_file)])),
        Err(PackageError::NoLayout)
    ));
    assert!(matches!(import(&hud, bytes), Err(PackageError::NoLayout)));
    // Dropped, it goes to the results layouts.
    let targets = crate::import::Targets {
        results_layouts: Some(store.root.clone()),
        ..Default::default()
    };
    assert_eq!(
        crate::import::import(&path, &targets).unwrap(),
        crate::import::Kind::ResultsLayout
    );
    let _ = fs::remove_dir_all(&root);
}
