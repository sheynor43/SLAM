use std::sync::atomic::{AtomicU32, Ordering};

use super::*;

const CLASSIC: &str =
    include_str!("../../../../slam-formats/tests/data/lazer_hud/modified-classic-20260806.json");
const ARGON: &str =
    include_str!("../../../../slam-formats/tests/data/lazer_hud/modified-argon-20250809.json");

fn temp_dir(tag: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let root = std::env::temp_dir().join(format!(
        "slam-lazer-hud-{tag}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

fn converted(text: &str) -> HudLayout {
    convert(&lazer_hud::parse(text).unwrap(), "Skin")
}

fn first(layout: &HudLayout, kind: &ComponentKind) -> LayoutElement {
    layout
        .gameplay
        .iter()
        .find(|e| &e.component == kind)
        .cloned()
        .unwrap_or_else(|| panic!("no {kind:?}"))
}

fn close(a: [f32; 2], b: [f32; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
}

#[test]
fn legacy_components_map_to_kinds_at_their_own_scale() {
    let layout = converted(CLASSIC);
    assert_eq!(layout.name, "Skin");
    assert_eq!(layout.version, LAYOUT_VERSION);

    let score = first(&layout, &ComponentKind::Score);
    assert_eq!(
        (score.anchor, score.origin),
        (Anchor::TopRight, Anchor::TopRight)
    );
    assert!(close(score.scale, [1.0, 1.0]), "{:?}", score.scale);
    assert!(close(score.position, [0.0, 0.0]));

    let accuracy = first(&layout, &ComponentKind::Accuracy);
    assert!(close(accuracy.scale, [1.0, 1.0]), "{:?}", accuracy.scale);
    assert!(close(accuracy.position, [0.0, 44.159996 * 0.625]));
    assert_eq!(accuracy.properties.get("accuracy_display"), Some(&0.into()));

    let meter = first(&layout, &ComponentKind::HitErrorMeter);
    assert_eq!(meter.properties.get(STYLE), Some(&"legacy".into()));
    assert_eq!(meter.rotation, -90.0);
    assert_eq!(
        (meter.anchor, meter.origin),
        (Anchor::CentreLeft, Anchor::BottomCentre)
    );
    let height = meter.properties[LAZER_HEIGHT].as_f64().unwrap();
    assert!((height - 19.2).abs() < 1e-3, "{height}");
    assert!(!meter.properties.contains_key(LAZER_WIDTH));

    let combo = first(&layout, &ComponentKind::Combo);
    assert!(close(combo.scale, [1.0, 1.0]), "{:?}", combo.scale);
}

#[test]
fn the_skip_button_is_added_once() {
    let layout = converted(CLASSIC);
    let skips = layout
        .gameplay
        .iter()
        .filter(|e| e.component == ComponentKind::SkipButton)
        .count();
    assert_eq!(skips, 1);
    let lazer_skip = Builtin::Lazer
        .layout()
        .gameplay
        .into_iter()
        .find(|e| e.component == ComponentKind::SkipButton)
        .unwrap();
    assert_eq!(layout.gameplay.last(), Some(&lazer_skip));
}

#[test]
fn unknown_components_are_kept_with_their_type_name() {
    let layout = converted(ARGON);
    // 12 global drawables (taiko's section is skipped) and the skip button.
    assert_eq!(layout.gameplay.len(), 13);
    assert!(layout.gameplay.iter().any(|e| e.component
        == ComponentKind::Unknown("osu.Game.Screens.Play.HUD.ArgonWedgePiece".into())));
    let score = first(&layout, &ComponentKind::Score);
    // Argon's components keep lazer's scale, as in the lazer preset.
    let lazer = lazer_hud::parse(ARGON).unwrap();
    let source = lazer
        .drawables
        .iter()
        .find(|d| d.short_name() == "ArgonScoreCounter")
        .unwrap();
    assert_eq!(score.scale, source.scale);
    // The layout round-trips through its own format.
    let text = hud_layout::to_json(&layout);
    assert_eq!(hud_layout::from_json(&text).unwrap(), layout);
}

#[test]
fn import_finds_the_file_without_case_and_numbers_taken_names() {
    let root = temp_dir("import");
    let skin = root.join("Skins/Cool");
    fs::create_dir_all(&skin).unwrap();
    fs::write(skin.join("mainhudcomponents.json"), CLASSIC).unwrap();
    let store = LayoutStore::new(root.join("hud-layouts"));

    let a = store.import_lazer(&skin, "Cool").unwrap();
    let b = store.import_lazer(&skin, "Cool").unwrap();
    assert_ne!(a, b);
    assert_eq!(store.load(&a).unwrap(), converted_named(CLASSIC, "Cool"));
    assert_eq!(store.load(&b).unwrap().name, "Cool (2)");
    assert!(store.sprites_dir(&a).unwrap().is_dir());
    let _ = fs::remove_dir_all(&root);
}

fn converted_named(text: &str, name: &str) -> HudLayout {
    convert(&lazer_hud::parse(text).unwrap(), name)
}

#[test]
fn a_skin_without_a_layout_or_with_a_broken_one_leaves_nothing() {
    let root = temp_dir("fail");
    let skin = root.join("Skins/Plain");
    fs::create_dir_all(&skin).unwrap();
    let store = LayoutStore::new(root.join("hud-layouts"));
    assert!(find_file(&skin).is_none());
    assert!(store.import_lazer(&skin, "Plain").is_err());

    fs::write(skin.join(lazer_hud::FILE_NAME), "{ not json").unwrap();
    assert!(find_file(&skin).is_some());
    assert!(store.import_lazer(&skin, "Plain").is_err());
    let left: Vec<_> = fs::read_dir(root.join("hud-layouts"))
        .map(|r| r.flatten().collect())
        .unwrap_or_default();
    assert!(left.is_empty(), "{left:?}");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_relative_width_is_kept_as_written() {
    const ARGON_V0: &str =
        include_str!("../../../../slam-formats/tests/data/lazer_hud/argon-layout-version-0.json");
    let layout = converted(ARGON_V0);
    let progress = first(&layout, &ComponentKind::SongProgress);
    assert_eq!(progress.properties[LAZER_WIDTH].as_f64(), Some(1.0));
}
