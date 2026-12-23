use super::*;

const CLASSIC_V0: &str = include_str!("../../tests/data/lazer_hud/classic-layout-version-0.json");
const MODIFIED_CLASSIC_20220801: &str =
    include_str!("../../tests/data/lazer_hud/modified-classic-20220801.json");
const MODIFIED_CLASSIC_20260806: &str =
    include_str!("../../tests/data/lazer_hud/modified-classic-20260806.json");
const MODIFIED_ARGON_20250809: &str =
    include_str!("../../tests/data/lazer_hud/modified-argon-20250809.json");
const MODIFIED_DEFAULT_20241207: &str =
    include_str!("../../tests/data/lazer_hud/modified-default-20241207.json");
const ARGON_INVALID: &str = include_str!("../../tests/data/lazer_hud/argon-invalid-drawable.json");
const ARGON_V0: &str = include_str!("../../tests/data/lazer_hud/argon-layout-version-0.json");

fn parse_ok(text: &str) -> LazerHudLayout {
    match parse(text) {
        Ok(layout) => layout,
        Err(error) => panic!("parse failed: {error}"),
    }
}

fn short_names(layout: &LazerHudLayout) -> Vec<&str> {
    layout
        .drawables
        .iter()
        .map(LazerDrawable::short_name)
        .collect()
}

fn find<'a>(layout: &'a LazerHudLayout, short_name: &str) -> &'a LazerDrawable {
    layout
        .drawables
        .iter()
        .find(|drawable| drawable.short_name() == short_name)
        .unwrap_or_else(|| panic!("no \"{short_name}\" in {:?}", short_names(layout)))
}

#[test]
fn classic_layout_version_0() {
    let layout = parse_ok(CLASSIC_V0);
    assert_eq!(layout.version, 0);
    assert!(layout.warnings.is_empty(), "{:?}", layout.warnings);
    assert_eq!(layout.drawables.len(), 7);

    let first = &layout.drawables[0];
    assert_eq!(first.short_name(), "LegacyDefaultComboCounter");
    assert_eq!(
        first.type_name,
        "osu.Game.Skinning.LegacyDefaultComboCounter"
    );
    assert_eq!(first.position, [1.2921143, -143.42458]);
    assert_eq!(first.rotation, 0.0);
    assert_eq!(first.scale, [1.28, 1.28]);
    assert_eq!(first.width, None);
    assert_eq!(first.height, None);
    assert_eq!(first.anchor, LazerAnchor::BottomLeft);
    assert_eq!(first.origin, LazerAnchor::BottomLeft);
    assert!(!first.uses_fixed_anchor);
    assert!(first.settings.is_empty());

    let names = short_names(&layout);
    assert!(names.contains(&"LegacyScoreCounter"), "{names:?}");
    // `osu.Game.Skinning.LegacyComboCounter` is renamed before the drawable is returned.
    assert!(names.contains(&"LegacyDefaultComboCounter"), "{names:?}");
    assert!(!names.contains(&"LegacyComboCounter"), "{names:?}");
}

#[test]
fn modified_classic_20220801_bare_array() {
    let layout = parse_ok(MODIFIED_CLASSIC_20220801);
    assert_eq!(layout.version, 0);
    assert!(layout.warnings.is_empty(), "{:?}", layout.warnings);
    assert_eq!(layout.drawables.len(), 8);

    let names = short_names(&layout);
    for expected in [
        "TrianglesUnstableRateCounter",
        "ColourHitErrorMeter",
        "LegacySongProgress",
    ] {
        assert!(names.contains(&expected), "{expected} not in {names:?}");
    }
    assert_eq!(
        find(&layout, "TrianglesUnstableRateCounter").type_name,
        "osu.Game.Skinning.Triangles.TrianglesUnstableRateCounter"
    );
}

#[test]
fn modified_classic_20260806() {
    let layout = parse_ok(MODIFIED_CLASSIC_20260806);
    assert_eq!(layout.version, 1);
    assert!(layout.warnings.is_empty(), "{:?}", layout.warnings);
    // 5 of the "global" section, then 4 of the "osu" section.
    assert_eq!(layout.drawables.len(), 9);
    assert_eq!(
        layout
            .drawables
            .iter()
            .filter(|d| d.short_name() == "LegacyScoreCounter")
            .count(),
        1
    );

    let score = &layout.drawables[0];
    assert_eq!(score.short_name(), "LegacyScoreCounter");
    assert_eq!(score.scale, [0.96, 0.96]);
    assert_eq!(score.anchor, LazerAnchor::TopRight);
    assert_eq!(score.origin, LazerAnchor::TopRight);
    assert!(score.uses_fixed_anchor);

    let accuracy = find(&layout, "LegacyAccuracyCounter");
    assert_eq!(accuracy.position, [0.0, 44.159996]);
    assert_eq!(
        accuracy.settings.get("accuracy_display"),
        Some(&serde_json::Value::from(0))
    );
    assert_eq!(accuracy.settings.len(), 1);

    let hit_error = find(&layout, "LegacyBarHitErrorMeter");
    assert_eq!(hit_error.rotation, -90.0);
    assert_eq!(hit_error.height, Some(19.2));
    assert_eq!(hit_error.width, None);
    assert_eq!(hit_error.anchor, LazerAnchor::CentreLeft);
    assert_eq!(hit_error.origin, LazerAnchor::BottomCentre);
    assert!(hit_error.uses_fixed_anchor);

    // The "osu" section follows the "global" one.
    let names = short_names(&layout);
    assert_eq!(names[4], "LegacyHealthDisplay");
    assert_eq!(names[5], "LegacyDefaultComboCounter");
}

#[test]
fn modified_argon_20250809_ignores_other_rulesets() {
    let layout = parse_ok(MODIFIED_ARGON_20250809);
    assert_eq!(layout.version, 1);
    assert!(layout.warnings.is_empty(), "{:?}", layout.warnings);
    // 12 global drawables; the 3 of the "taiko" section are dropped.
    assert_eq!(layout.drawables.len(), 12);
    assert_eq!(short_names(&layout)[0], "ArgonWedgePiece");
    assert!(short_names(&layout).contains(&"ArgonScoreCounter"));
}

#[test]
fn modified_default_20241207_ignores_other_rulesets() {
    let layout = parse_ok(MODIFIED_DEFAULT_20241207);
    assert_eq!(layout.version, 1);
    assert!(layout.warnings.is_empty(), "{:?}", layout.warnings);
    // 12 global drawables; the "fruits" section is dropped.
    assert_eq!(layout.drawables.len(), 12);
}

#[test]
fn argon_invalid_drawable_is_kept_as_written() {
    // Unknown classes are not dropped here: resolving them is the skin loader's job.
    let layout = parse_ok(ARGON_INVALID);
    assert!(layout.warnings.is_empty(), "{:?}", layout.warnings);
    assert_eq!(layout.drawables.len(), 12);
    assert_eq!(
        layout.drawables[0].type_name,
        "osu.Game.Screens.Menu.StarFountain"
    );
}

#[test]
fn argon_layout_version_0() {
    let layout = parse_ok(ARGON_V0);
    assert_eq!(layout.version, 0);
    assert!(layout.warnings.is_empty(), "{:?}", layout.warnings);
    assert_eq!(layout.drawables.len(), 12);
}

#[test]
fn bom_is_accepted() {
    let text = format!("\u{feff}{MODIFIED_CLASSIC_20260806}");
    let layout = parse_ok(&text);
    assert_eq!(layout.version, 1);
    assert_eq!(layout.drawables.len(), 9);
}

#[test]
fn type_renames() {
    let types = [
        "osu.Game.Screens.Play.SongProgress",
        "osu.Game.Screens.Play.HUD.LegacyComboCounter",
        "osu.Game.Skinning.LegacyComboCounter",
        "osu.Game.Screens.Play.HUD.PerformancePointsCounter",
        "osu.Game.Screens.Play.HUD.UnstableRateCounter",
    ];
    let elements: Vec<String> = types
        .iter()
        .map(|ty| format!(r#"{{"Type": "{ty}, osu.Game, Version=0.0.0.0"}}"#))
        .collect();
    let text = format!("[{}]", elements.join(", "));

    let layout = parse_ok(&text);
    assert_eq!(
        short_names(&layout),
        [
            "DefaultSongProgress",
            "LegacyDefaultComboCounter",
            "LegacyDefaultComboCounter",
            "TrianglesPerformancePointsCounter",
            "TrianglesUnstableRateCounter",
        ]
    );
}

#[test]
fn newer_version_warns() {
    let layout = parse_ok(r#"{"Version": 7, "DrawableInfo": {}}"#);
    assert_eq!(layout.version, 7);
    assert_eq!(layout.warnings, [LazerHudWarning::NewerVersion(7)]);
    assert!(layout.drawables.is_empty());
}

#[test]
fn missing_version_is_zero() {
    let layout = parse_ok(r#"{"DrawableInfo": {"global": []}}"#);
    assert_eq!(layout.version, 0);
    assert!(layout.warnings.is_empty());
}

#[test]
fn not_a_layout() {
    for text in [
        r#"{"foo": 1}"#,
        "42",
        r#""text""#,
        "null",
        r#"{"DrawableInfo": []}"#,
    ] {
        assert!(
            matches!(parse(text), Err(LazerHudError::NotALayout)),
            "{text}"
        );
    }
    assert!(matches!(parse("{"), Err(LazerHudError::Json(_))));
}

#[test]
fn bad_element_is_skipped() {
    let layout = parse_ok(
        r#"{"DrawableInfo": {"global": [{"Anchor": 64}, 5],
            "osu": [{"Type": "osu.Game.Skinning.LegacyScoreCounter, osu.Game"}]}}"#,
    );
    assert_eq!(
        layout.warnings,
        [
            LazerHudWarning::BadElement {
                section: "global".to_owned(),
                index: 0
            },
            LazerHudWarning::BadElement {
                section: "global".to_owned(),
                index: 1
            },
        ]
    );
    assert_eq!(layout.drawables.len(), 1);
    assert_eq!(layout.drawables[0].short_name(), "LegacyScoreCounter");

    // A non-array section is ignored entirely.
    let layout = parse_ok(r#"{"DrawableInfo": {"global": {"a": 1}, "osu": []}}"#);
    assert!(layout.drawables.is_empty());
    assert!(layout.warnings.is_empty());
}

#[test]
fn invalid_anchor_warns() {
    let layout = parse_ok(
        r#"{"DrawableInfo": {"global": [
            {"Type": "osu.Game.Foo, osu.Game", "Anchor": 64, "Origin": 1}]}}"#,
    );
    assert_eq!(
        layout.warnings,
        [
            LazerHudWarning::InvalidAnchor {
                type_name: "osu.Game.Foo".to_owned(),
                value: "64".to_owned()
            },
            LazerHudWarning::InvalidAnchor {
                type_name: "osu.Game.Foo".to_owned(),
                value: "1".to_owned()
            },
        ]
    );
    assert_eq!(layout.drawables[0].anchor, LazerAnchor::TopLeft);
    assert_eq!(layout.drawables[0].origin, LazerAnchor::TopLeft);
}

#[test]
fn anchor_as_name() {
    let layout = parse_ok(
        r#"[{"Type": "osu.Game.Foo, osu.Game", "Anchor": "BottomRight", "Origin": "Centre"}]"#,
    );
    assert!(layout.warnings.is_empty(), "{:?}", layout.warnings);
    assert_eq!(layout.drawables[0].anchor, LazerAnchor::BottomRight);
    assert_eq!(layout.drawables[0].origin, LazerAnchor::Centre);

    // A misspelt name is invalid, like a bad flag value.
    let layout = parse_ok(r#"[{"Type": "osu.Game.Foo, osu.Game", "Anchor": "bottomright"}]"#);
    assert_eq!(
        layout.warnings,
        [LazerHudWarning::InvalidAnchor {
            type_name: "osu.Game.Foo".to_owned(),
            value: "bottomright".to_owned()
        }]
    );
    assert_eq!(layout.drawables[0].anchor, LazerAnchor::TopLeft);
}

#[test]
fn children_are_skipped() {
    let layout = parse_ok(
        r#"[{"Type": "osu.Game.Foo, osu.Game", "Children": [{"Type": "osu.Game.Bar, osu.Game"}]}]"#,
    );
    assert_eq!(
        layout.warnings,
        [LazerHudWarning::SkippedChildren {
            type_name: "osu.Game.Foo".to_owned(),
            count: 1
        }]
    );
    assert_eq!(layout.drawables.len(), 1);

    let layout = parse_ok(r#"[{"Type": "osu.Game.Foo, osu.Game", "Children": []}]"#);
    assert!(layout.warnings.is_empty());
}

#[test]
fn defaults_of_a_minimal_drawable() {
    let layout = parse_ok(r#"[{"Type": " osu.Game.Foo, osu.Game "}]"#);
    let drawable = &layout.drawables[0];
    assert_eq!(drawable.type_name, "osu.Game.Foo");
    assert_eq!(drawable.position, [0.0, 0.0]);
    assert_eq!(drawable.rotation, 0.0);
    assert_eq!(drawable.scale, [1.0, 1.0]);
    assert_eq!(drawable.width, None);
    assert_eq!(drawable.height, None);
    assert_eq!(drawable.anchor, LazerAnchor::TopLeft);
    assert_eq!(drawable.origin, LazerAnchor::TopLeft);
    assert!(!drawable.uses_fixed_anchor);
    assert!(drawable.settings.is_empty());
    assert_eq!(drawable.short_name(), "Foo");
}

#[test]
fn integers_are_accepted_as_floats() {
    let layout = parse_ok(
        r#"[{"Type": "osu.Game.Foo, osu.Game", "Position": {"x": 3, "y": -4},
            "Rotation": 45, "Scale": {"x": 2}, "Width": 10, "Height": 0}]"#,
    );
    let drawable = &layout.drawables[0];
    assert_eq!(drawable.position, [3.0, -4.0]);
    assert_eq!(drawable.rotation, 45.0);
    assert_eq!(drawable.scale, [2.0, 1.0]);
    assert_eq!(drawable.width, Some(10.0));
    assert_eq!(drawable.height, Some(0.0));
}

#[test]
fn short_name_of_unqualified_type() {
    let layout = parse_ok(r#"[{"Type": "Foo"}]"#);
    assert_eq!(layout.drawables[0].type_name, "Foo");
    assert_eq!(layout.drawables[0].short_name(), "Foo");
}

#[test]
fn anchor_from_flags() {
    let all = [
        (9, LazerAnchor::TopLeft),
        (17, LazerAnchor::TopCentre),
        (33, LazerAnchor::TopRight),
        (10, LazerAnchor::CentreLeft),
        (18, LazerAnchor::Centre),
        (34, LazerAnchor::CentreRight),
        (12, LazerAnchor::BottomLeft),
        (20, LazerAnchor::BottomCentre),
        (36, LazerAnchor::BottomRight),
    ];
    for (flags, anchor) in all {
        assert_eq!(LazerAnchor::from_flags(flags), Some(anchor), "{flags}");
        assert_eq!(LazerAnchor::from_name(anchor_name(anchor)), Some(anchor));
    }
    for flags in [0, 1, 8, 64, 11, 100, u64::MAX] {
        assert_eq!(LazerAnchor::from_flags(flags), None, "{flags}");
    }
    assert_eq!(LazerAnchor::from_name("topLeft"), None);
    assert_eq!(LazerAnchor::from_name("Custom"), None);
    assert_eq!(LazerAnchor::from_name(""), None);
}

fn anchor_name(anchor: LazerAnchor) -> &'static str {
    match anchor {
        LazerAnchor::TopLeft => "TopLeft",
        LazerAnchor::TopCentre => "TopCentre",
        LazerAnchor::TopRight => "TopRight",
        LazerAnchor::CentreLeft => "CentreLeft",
        LazerAnchor::Centre => "Centre",
        LazerAnchor::CentreRight => "CentreRight",
        LazerAnchor::BottomLeft => "BottomLeft",
        LazerAnchor::BottomCentre => "BottomCentre",
        LazerAnchor::BottomRight => "BottomRight",
    }
}

#[test]
fn constants_and_warning_text() {
    assert_eq!(FILE_NAME, "MainHUDComponents.json");
    assert_eq!(LATEST_VERSION, 1);
    for warning in [
        LazerHudWarning::NewerVersion(3),
        LazerHudWarning::BadElement {
            section: "osu".to_owned(),
            index: 2,
        },
        LazerHudWarning::InvalidAnchor {
            type_name: "osu.Game.Foo".to_owned(),
            value: "64".to_owned(),
        },
        LazerHudWarning::SkippedChildren {
            type_name: "osu.Game.Foo".to_owned(),
            count: 2,
        },
    ] {
        assert!(!warning.to_string().is_empty(), "{warning:?}");
    }
    assert_eq!(
        LazerHudError::NotALayout.to_string(),
        "not a lazer HUD layout"
    );
}

#[test]
fn numbers_out_of_f32_range_take_the_default() {
    let layout = parse_ok(
        r#"[{"Type": "osu.Game.Foo, osu.Game", "Position": {"x": 1e300, "y": 2},
            "Rotation": -1e300, "Scale": {"x": 1e39, "y": 3}, "Width": 1e300}]"#,
    );
    let drawable = &layout.drawables[0];
    assert_eq!(drawable.position, [0.0, 2.0]);
    assert_eq!(drawable.rotation, 0.0);
    assert_eq!(drawable.scale, [1.0, 3.0]);
    assert_eq!(drawable.width, None);
}

#[test]
fn the_sections_a_file_sets_are_known() {
    let sections = |text: &str| {
        let layout = parse(text).unwrap();
        (layout.has_global, layout.has_osu)
    };
    assert_eq!(
        sections(r#"{"Version":1,"DrawableInfo":{}}"#),
        (false, false)
    );
    assert_eq!(
        sections(r#"{"Version":1,"DrawableInfo":{"global":[],"taiko":[]}}"#),
        (true, false)
    );
    assert_eq!(
        sections(r#"{"Version":1,"DrawableInfo":{"osu":[]}}"#),
        (false, true)
    );
    // The migration of version 0 makes the rulesets' sections from the global one.
    assert_eq!(sections("[]"), (true, true));
    assert_eq!(sections(r#"{"DrawableInfo":{"global":[]}}"#), (true, true));
    assert_eq!(sections(r#"{"DrawableInfo":{}}"#), (false, false));
    assert_eq!(sections(r#"{"DrawableInfo":{"osu":[]}}"#), (false, true));
}

#[test]
fn a_file_written_back_unchanged_says_the_same() {
    for text in [
        CLASSIC_V0,
        ARGON_V0,
        MODIFIED_CLASSIC_20220801,
        MODIFIED_CLASSIC_20260806,
        MODIFIED_ARGON_20250809,
        MODIFIED_DEFAULT_20241207,
    ] {
        let layout = parse_ok(text);
        let again = parse_ok(&write(Some(text), &layout.drawables).unwrap());
        let plain = |l: &LazerHudLayout| -> Vec<LazerDrawable> {
            let mut drawables: Vec<LazerDrawable> = l
                .drawables
                .iter()
                .map(|d| LazerDrawable {
                    index: None,
                    // Of version 0, the combo counters go to osu! as lazer moves them.
                    section: match is_combo(d.short_name()) {
                        true => LazerSection::Osu,
                        false => d.section,
                    },
                    ..d.clone()
                })
                .collect();
            // The sections one after the other, each in its order.
            drawables.sort_by_key(|d| d.section == LazerSection::Osu);
            drawables
        };
        assert_eq!(plain(&again), plain(&layout));
        assert_eq!(again.version, LATEST_VERSION);
        assert!(again.has_global && again.has_osu);
    }
    // To the letter when nothing was left out: every number and unknown field.
    let old: Value = serde_json::from_str(MODIFIED_CLASSIC_20260806).unwrap();
    let layout = parse_ok(MODIFIED_CLASSIC_20260806);
    let new: Value =
        serde_json::from_str(&write(Some(MODIFIED_CLASSIC_20260806), &layout.drawables).unwrap())
            .unwrap();
    assert_eq!(new["DrawableInfo"]["global"], old["DrawableInfo"]["global"]);
}

#[test]
fn writing_keeps_what_is_not_ours_and_makes_new_entries() {
    let text = r#"{"Version": 1, "Other": 5, "DrawableInfo": {
        "taiko": [{"Type": "T"}],
        "global": [
            {"Type": "osu.Game.Skinning.LegacyScoreCounter, osu.Game, Version=2.0", "Children": [1], "New": true},
            {"Type": "osu.Game.Skinning.LegacyAccuracyCounter, osu.Game"}
        ]}}"#;
    let mut drawables = parse_ok(text).drawables;
    drawables.reverse();
    drawables[1].position = [1.1, -2.0];
    drawables[1].anchor = LazerAnchor::BottomRight;
    drawables.push(LazerDrawable {
        section: LazerSection::Osu,
        index: Some(0),
        type_name: "osu.Game.Skinning.LegacyDefaultComboCounter".into(),
        ..drawables[0].clone()
    });
    let value: Value = serde_json::from_str(&write(Some(text), &drawables).unwrap()).unwrap();
    assert_eq!(value["Other"], 5);
    let info = &value["DrawableInfo"];
    assert_eq!(info["taiko"][0]["Type"], "T");
    let score = &info["global"][1];
    assert_eq!(score["New"], true);
    assert_eq!(score["Children"][0], 1);
    assert!(score["Type"].as_str().unwrap().ends_with("Version=2.0"));
    assert_eq!(score["Position"]["x"], 1.1);
    assert_eq!(score["Anchor"], 36);
    let combo = &info["osu"][0];
    assert_eq!(
        combo["Type"],
        "osu.Game.Skinning.LegacyDefaultComboCounter, osu.Game"
    );
    // Without a file there is one after.
    assert_eq!(
        parse_ok(&write(None, &drawables).unwrap()).drawables.len(),
        3
    );
    assert!(write(Some("5"), &drawables).is_err());
}

#[test]
fn a_version_0_file_gets_its_combos_moved_as_lazer_does() {
    let text = r#"{"DrawableInfo": {"global": [
        {"Type": "osu.Game.Skinning.LegacyDefaultComboCounter, osu.Game"},
        {"Type": "osu.Game.Skinning.LegacyScoreCounter, osu.Game"}
    ]}}"#;
    let layout = parse_ok(text);
    assert_eq!(layout.version, 0);
    let new = write(Some(text), &layout.drawables).unwrap();
    let json: Value = serde_json::from_str(&new).unwrap();
    let count = |section: &str| json["DrawableInfo"][section].as_array().map_or(0, Vec::len);
    assert_eq!(json["Version"], LATEST_VERSION);
    assert_eq!((count("global"), count("osu")), (1, 1));
    assert_eq!([count("taiko"), count("fruits"), count("mania")], [1, 1, 1]);
    // Every element is where it is said to be.
    let places = written_places(Some(text), &layout.drawables).unwrap();
    let again = parse_ok(&new);
    for (d, place) in layout.drawables.iter().zip(places) {
        assert!(again.drawables.iter().any(
            |a| a.type_name == d.type_name && (a.section, a.index) == (place.0, Some(place.1))
        ));
    }
}

#[test]
fn only_a_version_0_file_with_a_global_section_is_moved_and_a_newer_one_stays_newer() {
    let combo = r#"[{"Type": "osu.Game.Skinning.LegacyDefaultComboCounter, osu.Game"}]"#;
    let written = |text: &str| -> Value {
        let layout = parse_ok(text);
        serde_json::from_str(&write(Some(text), &layout.drawables).unwrap()).unwrap()
    };
    let new = written(&format!(r#"{{"DrawableInfo": {{"osu": {combo}}}}}"#));
    assert_eq!(new["DrawableInfo"]["osu"].as_array().unwrap().len(), 1);
    // An empty section would take lazer's own combo away from the other modes.
    assert!(new["DrawableInfo"].get("mania").is_none());
    let new = written(&format!(
        r#"{{"Version": 2, "DrawableInfo": {{"global": [], "osu": {combo}}}}}"#
    ));
    assert_eq!(new["Version"], 2);
}
