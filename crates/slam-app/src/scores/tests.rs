use super::*;

const HASH: &str = "9e107d9d372bb6826d81d3542a419d6a";

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("slam-scores-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn record(total_score: i64) -> Record {
    Record {
        date: 1_794_681_000_000,
        total_score,
        accuracy: 0.9845,
        max_combo: 321,
        rank: "SH".into(),
        mods: vec!["HD".into(), "DT".into()],
        rates: Default::default(),
        statistics: BTreeMap::from([("great".to_owned(), 300), ("miss".to_owned(), 2)]),
        maximum_statistics: BTreeMap::from([
            ("great".to_owned(), 302),
            ("max_combo".to_owned(), 400),
        ]),
        player: "Guest".into(),
        replay: Some("map (1).osr".into()),
        rules: "lazer".into(),
        analysis: None,
    }
}

#[test]
fn records_round_trip_through_json() {
    let t = TempDir::new("round");
    append(&t.0, HASH, record(5)).unwrap();
    let text = std::fs::read_to_string(t.0.join(format!("{HASH}.json"))).unwrap();
    assert!(text.contains("\"version\":1"), "{text}");
    assert!(text.contains("\"great\":300"), "{text}");
    assert_eq!(load_top(&t.0, HASH, 10, RulesProfile::Lazer), [record(5)]);
    assert!(!t.0.join(format!("{HASH}.json.tmp")).exists());
}

#[test]
fn a_record_without_a_replay_keeps_null() {
    let t = TempDir::new("null");
    let mut r = record(5);
    r.replay = None;
    append(&t.0, HASH, r.clone()).unwrap();
    let text = std::fs::read_to_string(t.0.join(format!("{HASH}.json"))).unwrap();
    assert!(text.contains("\"replay\":null"), "{text}");
    assert_eq!(load_top(&t.0, HASH, 10, RulesProfile::Lazer), [r]);
}

#[test]
fn appending_keeps_the_old_records_and_the_top_is_best_first() {
    let t = TempDir::new("top");
    for score in [30, 10, 50, 20, 40] {
        append(&t.0, HASH, record(score)).unwrap();
    }
    let top: Vec<_> = load_top(&t.0, HASH, 3, RulesProfile::Lazer)
        .iter()
        .map(|r| r.total_score)
        .collect();
    assert_eq!(top, [50, 40, 30]);
    assert_eq!(load_top(&t.0, HASH, 10, RulesProfile::Lazer).len(), 5);
}

#[test]
fn a_missing_file_has_no_scores() {
    let t = TempDir::new("missing");
    assert!(load_top(&t.0, HASH, 10, RulesProfile::Lazer).is_empty());
}

#[test]
fn an_unreadable_file_is_kept_aside_and_a_new_one_started() {
    let t = TempDir::new("bad");
    std::fs::create_dir_all(&t.0).unwrap();
    let path = t.0.join(format!("{HASH}.json"));
    std::fs::write(&path, "{ not json").unwrap();
    assert!(load_top(&t.0, HASH, 10, RulesProfile::Lazer).is_empty());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
    append(&t.0, HASH, record(7)).unwrap();
    assert_eq!(
        std::fs::read_to_string(t.0.join(format!("{HASH}.json.bad"))).unwrap(),
        "{ not json"
    );
    assert_eq!(load_top(&t.0, HASH, 10, RulesProfile::Lazer), [record(7)]);
}

#[test]
fn a_file_of_another_version_is_kept_aside() {
    let t = TempDir::new("version");
    std::fs::create_dir_all(&t.0).unwrap();
    let path = t.0.join(format!("{HASH}.json"));
    std::fs::write(&path, r#"{"version": 2, "scores": []}"#).unwrap();
    assert!(load_top(&t.0, HASH, 10, RulesProfile::Lazer).is_empty());
    append(&t.0, HASH, record(7)).unwrap();
    assert!(t.0.join(format!("{HASH}.json.bad")).exists());
    assert_eq!(load_top(&t.0, HASH, 10, RulesProfile::Lazer).len(), 1);
}

#[test]
fn only_a_lowercase_md5_names_a_file() {
    assert!(valid_hash(HASH));
    for bad in [
        "",
        "../../etc/passwd",
        "9E107D9D372BB6826D81D3542A419D6A",
        "9e107d9d372bb6826d81d3542a419d6",
        "9e107d9d372bb6826d81d3542a419d6ab",
        "9e107d9d372bb6826d81d3542a419d6/",
    ] {
        assert!(!valid_hash(bad), "{bad}");
    }
    let t = TempDir::new("hash");
    assert!(append(&t.0, "../escape", record(1)).is_err());
    assert!(!t.0.exists() || std::fs::read_dir(&t.0).unwrap().next().is_none());
    assert!(load_top(&t.0, "../escape", 10, RulesProfile::Lazer).is_empty());
}

#[test]
fn rows_carry_the_top_scores_into_the_screens_type() {
    let records = [record(900), record(800)];
    let scores = rows_of(&records);
    let first = scores.rows[0].unwrap();
    assert_eq!(first.total_score, 900);
    assert_eq!(first.rank, *b"SH");
    assert_eq!(first.max_combo, 321);
    assert_eq!(first.mods.iter().collect::<Vec<_>>(), ["HD", "DT"]);
    assert!(scores.rows[2].is_none());
    let mut single = record(1);
    single.rank = "A".into();
    assert_eq!(rows_of(&[single]).rows[0].unwrap().rank, [b'A', 0]);
}

#[test]
fn only_passed_ranks_are_kept() {
    for rank in [
        ScoreRank::XH,
        ScoreRank::X,
        ScoreRank::SH,
        ScoreRank::S,
        ScoreRank::A,
        ScoreRank::B,
        ScoreRank::C,
        ScoreRank::D,
    ] {
        assert!(is_kept(rank), "{rank:?}");
    }
    assert!(!is_kept(ScoreRank::F));
}

#[test]
fn autoplay_plays_are_not_kept_but_relax_and_autopilot_ones_are() {
    use slam_osu::{Mod, ModSet};
    let set = |acronyms: &[&str]| {
        ModSet::new(acronyms.iter().map(|a| Mod::from_acronym(a)).collect()).unwrap()
    };
    assert!(is_kept_play(&set(&[])));
    assert!(!is_kept_play(&set(&["AT"])));
    assert!(!is_kept_play(&set(&["HD", "AT"])));
    assert!(is_kept_play(&set(&["RX"])));
    assert!(is_kept_play(&set(&["AP"])));
}

#[test]
fn rows_carry_what_the_results_of_a_score_show() {
    let rows = rows_of(&[record(5)]);
    let row = rows.rows[0].unwrap();
    assert_eq!(row.hits[StatKind::Great.index()], 300);
    assert_eq!(row.hits[StatKind::Miss.index()], 2);
    assert_eq!(row.maximums[StatKind::Great.index()], 302);
    assert_eq!(row.maximum_combo, 400);
    assert_eq!(row.player.as_str(), "Guest");
    assert_eq!(row.player.display("游客"), "游客");
    assert_eq!(row.player.display("Гость"), "Гость");
    // A player named Guest outside the local record reader keeps their name.
    assert_eq!(ScorePlayer::new("Guest").display("游客"), "Guest");
}

#[test]
fn rows_carry_the_multiplier_of_the_mods() {
    let hd_dt = rows_of(&[record(5)]).rows[0].unwrap();
    let expected = crate::multipliers::acronyms_multiplier(["HD", "DT"]);
    assert!(hd_dt.multiplier > 1.0);
    assert_eq!(hd_dt.multiplier, expected);
    let plain = Record {
        mods: Vec::new(),
        ..record(5)
    };
    assert_eq!(rows_of(&[plain]).rows[0].unwrap().multiplier, 1.0);
}

#[test]
fn a_record_saved_without_the_perfect_counts_still_reads() {
    let json = r#"{"date":1,"total_score":5,"accuracy":0.5,"max_combo":3,"rank":"A",
        "mods":[],"statistics":{"great":3},"player":"Guest","replay":null}"#;
    let record: Record = serde_json::from_str(json).unwrap();
    assert!(record.maximum_statistics.is_empty());
    assert!(record.analysis.is_none());
    let row = rows_of(&[record]).rows[0].unwrap();
    assert_eq!((row.maximum_combo, row.maximums), (0, [0; StatKind::COUNT]));
}

#[test]
fn appending_analysis_keeps_older_scores_and_the_detailed_data() {
    let t = TempDir::new("analysis");
    std::fs::create_dir_all(&t.0).unwrap();
    let old = r#"{"version":1,"scores":[{"date":1,"total_score":5,"accuracy":0.5,
        "max_combo":3,"rank":"A","mods":[],"statistics":{"great":3},"player":"Guest","replay":null}]}"#;
    std::fs::write(t.0.join(format!("{HASH}.json")), old).unwrap();
    let mut new = record(10);
    new.analysis = Some(
        serde_json::from_value(serde_json::json!({
            "rate": 1.5, "playable": [1000.0, 4000.0], "difficulty": [4.0, 9.0, 8.0, 6.0],
            "hit_windows": [49.5, 99.5, 149.5, 400.0], "timings": [[980.0, -20.0], [2010.0, 10.0]],
            "average_error": -5.0, "median_error": -5.0, "unstable_rate": 100.0,
        "health": [1.0, 0.75], "miss_progress": [90], "slider_break_progress": [50],
        "combo_breaks": 2, "slider_ends_missed": 1, "key_counts": [1,2,3,4,4,6,0], "misses": [{
                "object": 2, "nested": null, "kind": "circle", "judgement_time": 4010.0,
                "target_time": 4000.0, "position": [256.0, 192.0], "radius": 32.0, "offset": 10.0,
            "trajectory": [{"time": 3998.0, "position": [100.0, 200.0], "actions": 0, "pressed": 0},
                {"time": 4010.0, "position": [100.0, 200.0], "actions": 1, "pressed": 1}]
            }], "pp": {"calculator": "rosu-pp", "stars": 2.0, "total": 10.0, "aim": 4.0,
                "speed": 4.0, "accuracy": 3.0, "flashlight": 0.0, "full_combo": 15.0}
        }))
        .unwrap(),
    );
    append(&t.0, HASH, new.clone()).unwrap();
    let records = load_top(&t.0, HASH, 10, RulesProfile::Lazer);
    assert_eq!(records.len(), 2);
    assert_eq!(records[0], new);
    assert_eq!(records[1].total_score, 5);
    assert!(records[1].analysis.is_none());
}

#[test]
fn a_record_saved_without_a_rules_profile_reads_as_lazer() {
    let json = r#"{"date":1,"total_score":5,"accuracy":0.5,"max_combo":3,"rank":"A",
        "mods":[],"statistics":{"great":3},"player":"Guest","replay":null}"#;
    let record: Record = serde_json::from_str(json).unwrap();
    assert_eq!(record.rules, "lazer");
}

#[test]
fn the_top_scores_are_kept_apart_by_rules_profile() {
    let t = TempDir::new("profiles");
    let stable = |score| Record {
        rules: "stable".into(),
        ..record(score)
    };
    let unknown = Record {
        rules: "fancy".into(),
        ..record(99)
    };
    for r in [record(5), stable(7), record(3), stable(1), unknown] {
        append(&t.0, HASH, r).unwrap();
    }
    let lazer: Vec<_> = load_top(&t.0, HASH, 10, RulesProfile::Lazer)
        .iter()
        .map(|r| r.total_score)
        .collect();
    let stable: Vec<_> = load_top(&t.0, HASH, 10, RulesProfile::Stable)
        .iter()
        .map(|r| r.total_score)
        .collect();
    assert_eq!(lazer, [5, 3]);
    assert_eq!(stable, [7, 1]);
}

#[test]
fn a_rows_card_shows_only_what_its_record_has() {
    let extra = rows_of(&[record(5)]).extra[0];
    assert!(extra.pp.is_none() && extra.unstable_rate.is_none() && extra.rate.is_none());
    assert!(extra.replay);
    assert!(extra.local.is_some());
    let none = Record {
        replay: None,
        ..record(5)
    };
    assert!(!rows_of(&[none]).extra[0].replay);
}

#[test]
fn a_scores_replay_is_found_by_its_beatmap_date_and_total() {
    let t = TempDir::new("replay-of");
    std::fs::create_dir_all(&t.0).unwrap();
    let map = t.0.join("map.osu");
    std::fs::write(&map, b"map").unwrap();
    let hash = crate::replays::md5_hex(b"map");
    let scores = t.0.join("scores");
    append(&scores, &hash, record(5)).unwrap();
    let find = |total| replay_of(&scores, &map, RulesProfile::Lazer, record(5).date, total);
    assert_eq!(find(5).as_deref(), Some("map (1).osr"));
    assert_eq!(find(6), None);
}
