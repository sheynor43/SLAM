use std::sync::atomic::{AtomicU32, Ordering};

use slam_ui::hud_layout;

use super::super::{LayoutId, LayoutStore};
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
    converted_on(SkinBase::Legacy, text)
}

fn converted_on(base: SkinBase, text: &str) -> HudLayout {
    convert(&lazer_hud::parse(text).unwrap(), base, "Skin")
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
    // Lazer's margins: 10 beside the score, 17 and 9 around the accuracy.
    assert!(close(score.position, [-6.0, 0.0]), "{:?}", score.position);

    let accuracy = first(&layout, &ComponentKind::Accuracy);
    assert!(close(accuracy.scale, [1.0, 1.0]), "{:?}", accuracy.scale);
    let at = [-17.0 * 0.576 * 0.625, (44.159996 + 9.0 * 0.576) * 0.625];
    assert!(close(accuracy.position, at), "{:?}", accuracy.position);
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
    let source = lazer_hud::parse(CLASSIC).unwrap();
    let source = source
        .drawables
        .iter()
        .find(|d| d.short_name() == "LegacyDefaultComboCounter")
        .unwrap();
    // Bottom left: the margin of 10 at the combo's scale moves it right and up.
    let at = [
        (source.position[0] + 12.8) * 0.625,
        (source.position[1] - 12.8) * 0.625,
    ];
    assert_eq!(combo.origin, Anchor::BottomLeft);
    assert!(close(combo.position, at), "{:?}", combo.position);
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
    let lazer_skip = argon_defaults()
        .gameplay
        .into_iter()
        .find(|e| e.component == ComponentKind::SkipButton)
        .unwrap();
    assert_eq!(layout.gameplay.last(), Some(&lazer_skip));
}

#[test]
fn unknown_components_are_kept_with_their_type_name() {
    let layout = converted_on(SkinBase::Argon, ARGON);
    // 12 global drawables (taiko's section is skipped) and the skip button; the file has no
    // `osu` section, so Argon's leaderboard, combo, spectators and two meters come with it, as in lazer
    // beside the two meters of its own.
    assert_eq!(layout.gameplay.len(), 18);
    let meters = layout
        .gameplay
        .iter()
        .filter(|e| e.component == ComponentKind::HitErrorMeter)
        .count();
    assert_eq!(meters, 4);
    assert!(layout.gameplay.iter().any(|e| e.component
        == ComponentKind::Unknown("osu.Game.Screens.Play.HUD.ArgonWedgePiece".into())));
    let score = first(&layout, &ComponentKind::Score);
    // Argon's components keep lazer's scale, as in its defaults.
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

fn drawable(json: &str) -> LayoutElement {
    let text = format!(r#"{{"Version":1,"DrawableInfo":{{"global":[{json}],"osu":[]}}}}"#);
    let layout = converted(&text);
    // The element and the skip button.
    assert_eq!(layout.gameplay.len(), 2);
    layout.gameplay[0].clone()
}

#[test]
fn the_margin_follows_the_origin_scale_and_rotation() {
    let score = |origin: u32, scale: f32, rotation: f32| {
        drawable(&format!(
            r#"{{"Type":"osu.Game.Skinning.LegacyScoreCounter, osu.Game","Position":{{"x":16,"y":8}},
            "Rotation":{rotation},"Scale":{{"x":{scale},"y":{scale}}},"Anchor":9,"Origin":{origin}}}"#
        ))
        .position
    };
    // Top left: the box starts after the margin; centre: it is symmetric.
    assert!(close(score(9, 1.0, 0.0), [26.0 * 0.625, 5.0]));
    assert!(close(score(18, 1.0, 0.0), [10.0, 5.0]));
    assert!(close(score(33, 2.0, 0.0), [-4.0 * 0.625, 5.0]));
    // Mirrored about its right edge, the box starts after the margin.
    assert!(close(score(33, -1.0, 0.0), [26.0 * 0.625, 5.0]));
    // A quarter turn clockwise: the margin beside the text is above or below it.
    assert!(close(score(33, 1.0, 90.0), [10.0, -2.0 * 0.625]));
}

#[test]
fn a_section_the_file_leaves_out_has_the_defaults() {
    use ComponentKind as K;
    let kinds = |json: &str| -> Vec<K> {
        converted(json)
            .gameplay
            .into_iter()
            .map(|e| e.component)
            .collect()
    };
    let global = [K::Health, K::Score, K::Accuracy, K::SongProgress];
    let osu = [K::Combo, K::HitErrorMeter, K::KeyCounter];
    let all = |parts: &[&[K]]| [parts.concat(), vec![K::SkipButton]].concat();
    assert_eq!(
        kinds(r#"{"Version":1,"DrawableInfo":{}}"#),
        all(&[&global, &osu])
    );
    assert_eq!(
        kinds(r#"{"Version":1,"DrawableInfo":{"global":[]}}"#),
        all(&[&osu])
    );
    assert_eq!(
        kinds(r#"{"Version":1,"DrawableInfo":{"osu":[]}}"#),
        all(&[&global])
    );
    // Lazer's migration of version 0 makes the ruleset's section from the global one.
    assert_eq!(kinds("[]"), all(&[]));

    // Triangles has the combo in the global section: its leaderboard and two meters are missing.
    let only_global = r#"{"Version":1,"DrawableInfo":{"global":[]}}"#;
    let layout = converted_on(SkinBase::Triangles, only_global);
    let found: Vec<_> = layout
        .gameplay
        .iter()
        .map(|e| e.component.clone())
        .collect();
    let board = K::Unknown("osu.Game.Screens.Play.HUD.DrawableGameplayLeaderboard".into());
    let spectators = K::Unknown("osu.Game.Screens.Play.HUD.SpectatorList".into());
    let wanted = [
        board,
        spectators,
        K::HitErrorMeter,
        K::HitErrorMeter,
        K::SkipButton,
    ];
    assert_eq!(found, wanted);
}

#[test]
fn the_defaults_of_argon_and_triangles_have_their_own_looks() {
    for (base, style) in [
        (SkinBase::Argon, "argon"),
        (SkinBase::Triangles, "triangles"),
    ] {
        let layout = converted_on(base, r#"{"Version":1,"DrawableInfo":{}}"#);
        for kind in [
            ComponentKind::Score,
            ComponentKind::Accuracy,
            ComponentKind::Combo,
            ComponentKind::Health,
            ComponentKind::KeyCounter,
            ComponentKind::SongProgress,
        ] {
            let e = first(&layout, &kind);
            assert_eq!(e.properties[STYLE], style, "{kind:?}");
            // Its class is what lazer would write, and no place in a file is claimed.
            let class = source_of(&e).unwrap();
            assert_eq!(class.2, None);
            assert_eq!(class_of(&e).unwrap().0, class.0);
        }
    }
}

#[test]
fn the_defaults_of_the_ruleset_draw_after_the_elements_of_the_file() {
    // An Argon component on a legacy skin changes nothing: the skin's base decides.
    let layout = converted(
        r#"{"Version":1,"DrawableInfo":{"global":[
            {"Type":"osu.Game.Screens.Play.HUD.ArgonUnstableRateCounter, osu.Game"}]}}"#,
    );
    let found: Vec<_> = layout
        .gameplay
        .iter()
        .map(|e| e.component.clone())
        .collect();
    use ComponentKind as K;
    let wanted = [
        K::UnstableRate,
        K::Combo,
        K::HitErrorMeter,
        K::KeyCounter,
        K::SkipButton,
    ];
    assert_eq!(found, wanted);
}

#[test]
fn the_base_comes_from_the_skin_info() {
    let of = |class: &str| {
        SkinBase::from_skin_info(&format!(
            r#"{{"Name":"a","InstantiationInfo":"osu.Game.Skinning.{class}, osu.Game"}}"#
        ))
    };
    assert_eq!(of("LegacySkin"), SkinBase::Legacy);
    assert_eq!(of("ArgonSkin"), SkinBase::Argon);
    assert_eq!(of("ArgonProSkin"), SkinBase::Argon);
    assert_eq!(of("TrianglesSkin"), SkinBase::Triangles);
    assert_eq!(SkinBase::from_skin_info("{}"), SkinBase::Legacy);
    assert_eq!(SkinBase::from_skin_info("not json"), SkinBase::Legacy);
}

#[test]
fn the_skin_layout_is_read_from_the_skin_and_falls_back_to_stable() {
    let root = temp_dir("skin");
    let skin = root.join("Skins/Cool");
    fs::create_dir_all(&skin).unwrap();
    let id = LayoutId::parse("builtin:skin").unwrap();
    let plain = LayoutStore::new(root.join("hud-layouts"));
    let store = plain.with_skin(Some(skin.clone()));
    let stable = Builtin::Stable.layout().gameplay;
    assert!(find_file(&skin).is_none());
    assert_eq!(store.load(&id).unwrap().gameplay, stable);

    fs::write(skin.join(lazer_hud::FILE_NAME), "{ not json").unwrap();
    assert_eq!(store.load(&id).unwrap().gameplay, stable);

    fs::remove_file(skin.join(lazer_hud::FILE_NAME)).unwrap();
    // Found without regard to case.
    fs::write(skin.join("mainhudcomponents.json"), CLASSIC).unwrap();
    assert_eq!(
        store.load(&id).unwrap().gameplay,
        converted(CLASSIC).gameplay
    );
    assert_eq!(plain.load(&id).unwrap().gameplay, stable);

    // A copy keeps the elements when the skin changes.
    let copy = store.duplicate(&id, "Mine").unwrap();
    let copied = plain.load(&copy).unwrap();
    assert_eq!(copied.name, "Mine");
    assert_eq!(copied.gameplay, converted(CLASSIC).gameplay);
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

/// The elements of `text`, and them again after a save to a skin that has it.
fn there_and_back(text: &str, edit: impl Fn(&mut Vec<LayoutElement>)) -> [Vec<LayoutElement>; 2] {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("slam-lazer-save-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(lazer_hud::FILE_NAME), text).unwrap();
    let mut elements = of_skin(&dir).unwrap().gameplay;
    edit(&mut elements);
    let written = save(&dir, &elements, true).unwrap();
    let again = of_skin(&dir).unwrap().gameplay;
    // The file that was there is kept.
    let kept = fs::read_to_string(dir.join(format!("{}.bak", lazer_hud::FILE_NAME))).unwrap();
    assert_eq!(kept, text);
    // Every element knows its place in the file: a second save finds its entry.
    for e in written
        .iter()
        .filter(|e| e.component != ComponentKind::SkipButton)
    {
        assert!(
            again
                .iter()
                .any(|a| a.extra == e.extra && a.component == e.component)
        );
    }
    let _ = fs::remove_dir_all(&dir);
    [elements, again]
}

fn same_place(a: &LayoutElement, b: &LayoutElement) {
    let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3;
    assert_eq!(
        (&a.component, a.anchor, a.origin),
        (&b.component, b.anchor, b.origin)
    );
    assert!(
        near(a.position, b.position),
        "{:?} {:?}",
        a.position,
        b.position
    );
    assert!(near(a.scale, b.scale), "{:?} {:?}", a.scale, b.scale);
    assert_eq!(a.rotation, b.rotation);
    // A meter without a style is the legacy one; read from a file it says so.
    let mut a = a.properties.clone();
    if b.component == ComponentKind::HitErrorMeter {
        a.entry(STYLE).or_insert("legacy".into());
    }
    assert_eq!(a, b.properties);
}

#[test]
fn a_skins_layout_saved_reads_back_the_same() {
    for text in [
        include_str!(
            "../../../../slam-formats/tests/data/lazer_hud/modified-classic-20260806.json"
        ),
        include_str!("../../../../slam-formats/tests/data/lazer_hud/modified-argon-20250809.json"),
        include_str!("../../../../slam-formats/tests/data/lazer_hud/classic-layout-version-0.json"),
    ] {
        // Turned and moved, so that the margins count.
        let [saved, read] = there_and_back(text, |elements| {
            for (i, e) in elements.iter_mut().enumerate() {
                e.position[0] += i as f32;
                e.rotation = 15.0 * i as f32;
            }
        });
        assert_eq!(saved.len(), read.len());
        // The skip button is not lazer's: the reading adds it anew.
        for a in saved
            .iter()
            .filter(|e| e.component != ComponentKind::SkipButton)
        {
            // The sections are written one after the other: the order between them may differ.
            let b = read
                .iter()
                .find(|b| b.rotation == a.rotation && b.component == a.component);
            same_place(a, b.unwrap_or_else(|| panic!("{:?} is lost", a.component)));
        }
    }
}

#[test]
fn an_element_changed_to_another_look_gets_its_class() {
    let text = include_str!(
        "../../../../slam-formats/tests/data/lazer_hud/modified-classic-20260806.json"
    );
    let [_, read] = there_and_back(text, |elements| {
        let meter = elements
            .iter_mut()
            .find(|e| e.component == ComponentKind::HitErrorMeter)
            .unwrap();
        meter.properties.insert(STYLE.into(), "bar".into());
        elements.push(LayoutElement::new(
            ComponentKind::Unknown("osu.Game.Skinning.Components.TextElement".into()),
            Anchor::Centre,
            [1.0, 2.0],
        ));
    });
    let find = |kind: ComponentKind| read.iter().find(|e| e.component == kind).unwrap();
    assert_eq!(find(ComponentKind::HitErrorMeter).properties[STYLE], "bar");
    let text = find(ComponentKind::Unknown(
        "osu.Game.Skinning.Components.TextElement".into(),
    ));
    assert_eq!(text.position, [1.0, 2.0]);
}

#[test]
fn the_stable_defaults_go_into_a_skin_without_a_layout() {
    let dir = std::env::temp_dir().join(format!("slam-lazer-new-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mut elements = Builtin::Stable.layout().gameplay;
    // An attached element is placed on its own before it is saved.
    for e in &mut elements {
        e.attach = None;
    }
    save(&dir, &elements, true).unwrap();
    let read = of_skin(&dir).unwrap().gameplay;
    for a in elements
        .iter()
        .filter(|e| e.component != ComponentKind::SkipButton)
    {
        let b = read.iter().find(|b| b.component == a.component).unwrap();
        assert_eq!(a.anchor, b.anchor);
        assert!((a.position[0] - b.position[0]).abs() < 1e-3);
        assert!((a.scale[0] - b.scale[0]).abs() < 1e-3);
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_aim_meter_goes_to_the_rulesets_section_of_a_file() {
    let class = "osu.Game.Rulesets.Osu.HUD.AimErrorMeter";
    let mut meter = LayoutElement::new(
        ComponentKind::Unknown(class.into()),
        Anchor::CentreRight,
        [-10.0, 0.0],
    );
    meter
        .properties
        .insert("position_display_style".into(), 1.into());
    let made = super::drawable(&meter).unwrap();
    assert_eq!(
        (made.type_name.as_str(), made.section),
        (class, LazerSection::Osu)
    );
    let text = lazer_hud::write(None, &[made]).unwrap();
    assert!(text.contains("AimErrorMeter, osu.Game.Rulesets.Osu\""));
    let read = lazer_hud::parse(&text).unwrap();
    assert_eq!(read.drawables[0].settings["position_display_style"], 1);
}

#[test]
fn lazers_opacity_of_images_and_boxes_is_the_elements_alpha() {
    let sprite = drawable(
        r#"{"Type": "osu.Game.Skinning.SkinnableSprite, osu.Game",
            "Settings": {"sprite_name": "ranking-title", "opacity": 0.25}}"#,
    );
    assert_eq!(sprite.alpha, 0.25);
    assert!(!sprite.properties.contains_key("opacity"));
    assert_eq!(sprite.properties["sprite_name"], "ranking-title");
    let boxed = drawable(
        r#"{"Type": "osu.Game.Skinning.Components.BoxElement, osu.Game",
            "Settings": {"opacity": 7}}"#,
    );
    assert_eq!(boxed.alpha, 1.0);
    // Without the setting, as lazer before 2026.1215.0 wrote it, the element is opaque.
    let old = drawable(r#"{"Type": "osu.Game.Skinning.Components.BoxElement, osu.Game"}"#);
    assert_eq!(old.alpha, 1.0);
    // The big black box fades only its box: a setting, under its new name.
    let big = drawable(
        r#"{"Type": "osu.Game.Skinning.Components.BigBlackBox, osu.Game",
            "Settings": {"box_alpha": 0.5}}"#,
    );
    assert_eq!(big.alpha, 1.0);
    assert_eq!(big.properties["opacity"], 0.5);
    assert!(!big.properties.contains_key("box_alpha"));
}

#[test]
fn an_images_alpha_is_saved_as_lazers_opacity() {
    let text = r#"{"Version": 1, "DrawableInfo": {"global": [
        {"Type": "osu.Game.Skinning.SkinnableSprite, osu.Game",
         "Settings": {"sprite_name": "x", "opacity": 1.0}},
        {"Type": "osu.Game.Skinning.Components.BoxElement, osu.Game", "Settings": {}}
    ], "osu": []}}"#;
    let [saved, read] = there_and_back(text, |elements| {
        for e in elements.iter_mut() {
            e.alpha = 0.8;
        }
    });
    for (a, b) in saved.iter().zip(&read).take(2) {
        assert_eq!(a.alpha, 0.8);
        assert_eq!(b.alpha, 0.8);
        assert!(!b.properties.contains_key("opacity"));
    }
}
