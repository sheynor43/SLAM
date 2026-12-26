//! The results screen's layout file (ADR-0301).

use serde_json::Value;

use super::*;

const ARGON: &str = include_str!("../../tests/data/lazer_results/modified-argon-20261109.json");
const CLASSIC: &str = include_str!("../../tests/data/lazer_results/modified-classic-20261028.json");

fn parse_results(text: &str) -> LazerHudLayout {
    let layout = parse_target(text, LazerTarget::Results).unwrap();
    assert!(layout.warnings.is_empty(), "{:?}", layout.warnings);
    layout
}

fn short_names(layout: &LazerHudLayout) -> Vec<&str> {
    layout.drawables.iter().map(|d| d.short_name()).collect()
}

#[test]
fn targets_name_their_files_and_sections() {
    assert_eq!(LazerTarget::MainHud.file_name(), "MainHUDComponents.json");
    assert_eq!(LazerTarget::Results.file_name(), "Results.json");
    assert_eq!(LazerTarget::default(), LazerTarget::MainHud);
    assert_eq!(LazerTarget::Results.sections(), &[LazerSection::Global]);
    assert_eq!(
        LazerTarget::MainHud.sections(),
        &[LazerSection::Global, LazerSection::Osu]
    );
}

#[test]
fn modified_argon_20261109() {
    let layout = parse_results(ARGON);
    assert_eq!(layout.version, 1);
    assert!(layout.has_global && !layout.has_osu);
    assert_eq!(
        short_names(&layout),
        [
            "ArgonScoreRankDisplay",
            "ArgonBeatmapInfoPanel",
            "ArgonPlayerInfoPanel",
            "ArgonTotalScorePanel",
            "ArgonScoreStatisticsGrid",
            "ArgonResultsFooter",
        ]
    );
    let rank = &layout.drawables[0];
    assert_eq!(
        rank.type_name,
        "osu.Game.Screens.RankingV2.Argon.ArgonScoreRankDisplay"
    );
    assert_eq!(rank.position, [0.0, -25.0]);
    assert_eq!(rank.anchor, LazerAnchor::CentreRight);
    assert_eq!(rank.origin, LazerAnchor::CentreRight);
    assert_eq!((rank.width, rank.height), (Some(640.0), Some(640.0)));
    assert!(rank.uses_fixed_anchor);
    assert_eq!(rank.settings["group_number"], 2);
    let grid = &layout.drawables[4];
    assert_eq!(grid.anchor, LazerAnchor::BottomLeft);
    assert_eq!((grid.width, grid.height), (Some(600.0), None));
    // The footer's width is a share of the screen (relative size), kept as written.
    let footer = &layout.drawables[5];
    assert_eq!((footer.width, footer.height), (Some(1.0), Some(75.0)));
    assert!(footer.settings.is_empty());
}

#[test]
fn modified_classic_20261028() {
    let layout = parse_results(CLASSIC);
    assert_eq!(
        short_names(&layout),
        [
            "LegacyRankingBackgroundOverlay",
            "BoxElement",
            "BeatmapAttributeText",
            "BeatmapAttributeText",
            "ScoreAttributeText",
            "SkinnableSprite",
            "LegacyRankingPanel",
            "LegacyRankingHealthGraph",
            "LegacyRankingPerfectIndicator",
            "LegacyRankingGrade",
            "SkinnableModDisplay",
            "LegacyRankingRetryButton",
            "LegacyRankingWatchReplayButton",
            "LegacyOnlineRankingButton",
        ]
    );
    let played_by = &layout.drawables[4];
    assert_eq!(played_by.settings["attribute"], 0);
    assert_eq!(
        played_by.settings["template"],
        "Played by {Username} on {Date}"
    );
    assert_eq!(played_by.position, [1.6, 54.4]);
    assert_eq!(played_by.scale, [0.64, 0.64]);
    let title = &layout.drawables[5];
    assert_eq!(title.settings["sprite_name"], "ranking-title");
    assert_eq!(title.settings["opacity"], 1.0);
    assert_eq!(title.anchor, LazerAnchor::TopRight);
    let grade = &layout.drawables[9];
    assert_eq!(grade.anchor, LazerAnchor::TopRight);
    assert_eq!(grade.origin, LazerAnchor::Centre);
    assert_eq!(grade.position, [-192.0, 320.0]);
    assert_eq!(grade.settings["group_number"], 1);
}

#[test]
fn the_results_target_reads_only_the_global_section() {
    let text = r#"{"Version": 1, "DrawableInfo": {
        "global": [{"Type": "osu.Game.Skinning.Components.BoxElement, osu.Game"}],
        "osu": [{"Type": "osu.Game.Skinning.LegacyScoreCounter, osu.Game"}]
    }}"#;
    let results = parse_results(text);
    assert_eq!(short_names(&results), ["BoxElement"]);
    assert!(results.has_global && !results.has_osu);
    // The HUD reads both.
    assert_eq!(parse(text).unwrap().drawables.len(), 2);
    // A bare array is the global section; nothing is said to be in `osu`.
    let bare = parse_results(r#"[{"Type": "osu.Game.Skinning.LegacyComboCounter"}]"#);
    assert_eq!(bare.version, 0);
    assert!(bare.has_global && !bare.has_osu);
    // The renames apply as to the HUD.
    assert_eq!(bare.drawables[0].short_name(), "LegacyDefaultComboCounter");
}

#[test]
fn a_results_file_written_back_says_the_same_and_keeps_the_rest() {
    for text in [ARGON, CLASSIC] {
        let layout = parse_results(text);
        let written = write_target(Some(text), &layout.drawables, LazerTarget::Results).unwrap();
        let again = parse_results(&written);
        let plain = |l: &LazerHudLayout| -> Vec<LazerDrawable> {
            l.drawables
                .iter()
                .map(|d| LazerDrawable {
                    index: None,
                    ..d.clone()
                })
                .collect()
        };
        assert_eq!(plain(&again), plain(&layout));
        let old: Value = serde_json::from_str(text).unwrap();
        let new: Value = serde_json::from_str(&written).unwrap();
        assert_eq!(new["DrawableInfo"]["global"], old["DrawableInfo"]["global"]);
        assert!(new["DrawableInfo"].get("osu").is_none());
    }
    // A version 0 results file keeps its combo counter in `global`: only the HUD migrates.
    let v0 = r#"[{"Type": "osu.Game.Skinning.LegacyComboCounter, osu.Game"}]"#;
    let layout = parse_results(v0);
    let written = write_target(Some(v0), &layout.drawables, LazerTarget::Results).unwrap();
    let new: Value = serde_json::from_str(&written).unwrap();
    assert_eq!(new["Version"], LATEST_VERSION);
    assert_eq!(new["DrawableInfo"]["global"].as_array().unwrap().len(), 1);
    assert_eq!(new["DrawableInfo"].as_object().unwrap().len(), 1);
    assert_eq!(
        written_places_target(Some(v0), &layout.drawables, LazerTarget::Results).unwrap(),
        [(LazerSection::Global, 0)]
    );
    // Other sections of the file stay as they were.
    let text = r#"{"Version": 1, "DrawableInfo": {"global": [], "osu": [{"Type": "X"}]}}"#;
    let written = write_target(Some(text), &[], LazerTarget::Results).unwrap();
    let new: Value = serde_json::from_str(&written).unwrap();
    assert_eq!(new["DrawableInfo"]["osu"][0]["Type"], "X");
}
