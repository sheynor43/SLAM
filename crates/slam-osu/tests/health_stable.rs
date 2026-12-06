//! Stable's health (the stable profile, ADR-0150): the gains on a scale of 200, the combo-end
//! bonus, the drain periods and the quarter drain during spinners, failing only on a
//! judgement, Easy's lives, and the life bar graph.

use slam_formats::osu::decode_str;
use slam_osu::health::{
    HealthKind, HealthOptions, HealthProcessor, LIFE_GRAPH_INTERVAL, LifeGraph,
};
use slam_osu::judgement::{HitResult, Judgement, ObjectRef};
use slam_osu::{Beatmap, Mod, ModSet, RulesProfile};

use HitResult::{Great, LargeBonus, LargeTickHit, LargeTickMiss, Miss, Ok, SmallBonus};

/// A beatmap of `objects` at HP `hp`, OD 5.
fn beatmap(hp: f32, objects: &str) -> Beatmap {
    let text = format!(
        "osu file format v14\n\n[Difficulty]\nHPDrainRate:{hp}\nCircleSize:5\nOverallDifficulty:5\n\
         ApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n\
         0,1000,4,2,0,100,1,0\n\n[HitObjects]\n{objects}"
    );
    Beatmap::from_file(decode_str(&text).unwrap().beatmap).unwrap()
}

fn stable(map: &Beatmap) -> HealthProcessor {
    HealthProcessor::for_profile(map, &ModSet::default(), RulesProfile::Stable)
}

fn judgement(index: u32, nested: Option<u32>, result: HitResult, max: HitResult) -> Judgement {
    Judgement {
        object: ObjectRef { index, nested },
        time: 0.0,
        result,
        max_result: max,
        keeps_combo: false,
    }
}

/// Three circles a second apart; the third starts a new combo.
const CIRCLES: &str = "100,100,1000,5,0\n200,100,2000,1,0\n300,100,3000,5,0\n";

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn the_stable_profile_selects_stable_health() {
    let map = beatmap(5.0, CIRCLES);
    let options = HealthOptions::for_profile(&map, &ModSet::default(), RulesProfile::Stable);
    assert_eq!(options.kind, HealthKind::Stable { half_time: false });
    let ht = ModSet::new(vec![Mod::from_acronym("HT")]).unwrap();
    let options = HealthOptions::for_profile(&map, &ht, RulesProfile::Stable);
    assert_eq!(options.kind, HealthKind::Stable { half_time: true });
    let lazer = HealthOptions::for_profile(&map, &ModSet::default(), RulesProfile::Lazer);
    assert_eq!(lazer, HealthOptions::for_play(&map, &ModSet::default()));
}

#[test]
fn gains_are_on_a_scale_of_200() {
    let map = beatmap(5.0, CIRCLES);
    let mut mods = ModSet::default();
    let mut hp = stable(&map);
    let m = hp.hp_multiplier_normal();
    hp.set_health(0.5);
    // A 100 in the middle of a combo: 2.2 at HP 5.
    hp.apply(&judgement(0, None, Ok, Great), &mut mods);
    assert!(close(hp.health(), 0.5 + m * 2.2 / 200.0), "{}", hp.health());
    // A miss: -25 at HP 5, not multiplied.
    hp.apply(&judgement(0, None, Miss, Great), &mut mods);
    assert!(close(hp.health(), 0.5 + (m * 2.2 - 25.0) / 200.0));
}

#[test]
fn the_end_of_a_combo_adds_geki_katu_or_mu() {
    let map = beatmap(5.0, CIRCLES);
    let mut mods = ModSet::default();
    let mut gain = |results: &[HitResult]| {
        let mut hp = stable(&map);
        hp.set_health(0.2);
        let before = hp.health();
        for (i, &r) in results.iter().enumerate() {
            hp.apply(&judgement(i as u32, None, r, Great), &mut mods);
        }
        (hp.health() - before) * 200.0 / hp.hp_multiplier_normal()
    };
    // Objects 0 and 1 are a combo. The bonus has its own multiplier: compare the bonuses.
    let m = stable(&map).hp_multiplier_normal();
    let geki = gain(&[Great, Great]) * m - 12.0 * m;
    let katu = gain(&[Ok, Great]) * m - (2.2 + 6.0) * m;
    let mu = gain(&[Miss, Great]) * m - (-25.0 + 6.0 * m);
    assert!(geki >= 14.0, "{geki}");
    assert!(close(katu, geki * 10.0 / 14.0), "{katu} {geki}");
    assert!(close(mu, geki * 6.0 / 14.0), "{mu} {geki}");
}

#[test]
fn slider_parts_gain_and_missing_one_costs() {
    let map = beatmap(5.0, "100,100,1000,2,0,L|400:100,1,300\n");
    let mut mods = ModSet::default();
    let mut hp = stable(&map);
    let m = hp.hp_multiplier_normal();
    hp.set_health(0.5);
    // Nested 0 is the head: 4.
    hp.apply(
        &judgement(0, Some(0), LargeTickHit, LargeTickHit),
        &mut mods,
    );
    assert!(close(hp.health(), 0.5 + m * 4.0 / 200.0));
    // A missed part: -15 at HP 5.
    hp.apply(
        &judgement(0, Some(0), LargeTickMiss, LargeTickHit),
        &mut mods,
    );
    assert!(close(hp.health(), 0.5 + (m * 4.0 - 15.0) / 200.0));
}

#[test]
fn spinner_ticks_carry_the_half_spins_before_them() {
    // 3 s at OD 5: 15 half spins; ticks at even half spins from 2, bonus from 19.
    let map = beatmap(5.0, "256,192,1000,12,0,4000\n");
    let mut mods = ModSet::default();
    let mut hp = stable(&map);
    let m = hp.hp_multiplier_normal();
    hp.set_health(0.2);
    // The first tick is half spin 2: half spin 1 gives nothing, 2 gives 1.7.
    hp.apply(&judgement(0, Some(0), SmallBonus, SmallBonus), &mut mods);
    assert!(close(hp.health(), 0.2 + m * 1.7 / 200.0));
    // The second is half spin 4: 3 and 4 give 1.7 each.
    hp.apply(&judgement(0, Some(1), SmallBonus, SmallBonus), &mut mods);
    assert!(close(hp.health(), 0.2 + m * 5.1 / 200.0));
    // A tick the spinner had no time for gives nothing.
    hp.apply(
        &judgement(0, Some(2), HitResult::IgnoreMiss, LargeBonus),
        &mut mods,
    );
    assert!(close(hp.health(), 0.2 + m * 5.1 / 200.0));
}

#[test]
fn health_drains_from_the_first_object_and_slower_in_spinners() {
    let map = beatmap(
        5.0,
        "100,100,1000,5,0\n256,192,2000,12,0,6000\n100,100,7000,5,0\n",
    );
    let mut hp = stable(&map);
    let rate = hp.drain_rate();
    assert!(rate > 0.0);
    hp.update(0.0);
    hp.update(999.0);
    // Nothing before the first object.
    assert_eq!(hp.health(), 1.0);
    // Stable drains the millisecond before each update within a period, the start included.
    hp.update(1000.0);
    assert!(close(hp.health(), 1.0 - rate));
    // The pause before the spinner drains from 720 ms before it, 0.6 of the 1200 ms preempt
    // at AR 5.
    hp.update(1279.0);
    assert!(close(hp.health(), 1.0 - rate));
    hp.update(1500.0);
    assert!(close(hp.health(), 1.0 - 222.0 * rate));
    // A quarter while the spinner is on (stable updates every millisecond).
    hp.update(1999.0);
    hp.update(2999.0);
    assert!(close(
        hp.health(),
        1.0 - 721.0 * rate - 1000.0 * rate * 0.25
    ));
}

#[test]
fn a_sparse_update_drains_only_within_the_periods() {
    // A break between 2000 and 6000: the drain stops at the object before it and starts at
    // the object after it. The pauses a second long drain from 720 ms before the next object
    // (0.6 of the preempt at AR 5).
    let text = "osu file format v14\n\n[Difficulty]\nHPDrainRate:5\nOverallDifficulty:5\n\n\
                [Events]\n2,2500,5500\n\n[HitObjects]\n100,100,1000,5,0\n100,100,2000,1,0\n\
                100,100,6000,5,0\n100,100,7000,1,0\n";
    let map = Beatmap::from_file(decode_str(text).unwrap().beatmap).unwrap();
    let mut hp = stable(&map);
    let rate = hp.drain_rate();
    hp.update(999.0);
    // One update over the whole play: 1000, 1280..=2000, 6000 and 6280..=7000 drain.
    hp.update(8000.0);
    assert!(close(hp.health(), 1.0 - 1444.0 * rate), "{}", hp.health());
}

#[test]
fn a_pause_starts_after_the_latest_end_of_overlapping_objects() {
    // A slider from 1000 to 4000 with a circle inside it at 1500, then a circle at 5000: the
    // drain goes on to the slider's end and resumes 720 ms before the last circle.
    let map = beatmap(
        5.0,
        "100,100,1000,6,0,L|520:100,1,420\n300,300,1500,1,0\n100,100,5000,5,0\n",
    );
    let mut hp = stable(&map);
    let rate = hp.drain_rate();
    // The slider's end in whole milliseconds (just under 4000: 420 px at 1.4 × 100 px a beat).
    let slider_end = map.hit_objects[0].end_time().trunc();
    assert!((3999.0..=4000.0).contains(&slider_end));
    hp.update(999.0);
    hp.update(6000.0);
    // 1000..=slider end, then 4280..=5000.
    let drained = (slider_end - 999.0) + 721.0;
    assert!(
        close(hp.health(), 1.0 - drained * rate),
        "{}",
        (1.0 - hp.health()) / rate
    );
}

#[test]
fn an_old_beatmap_stops_draining_at_the_break_and_splits_pauses() {
    // Format version 7: the period before the break at 2500 ends at its start; the pauses a
    // second long drain from 720 ms before the next circle.
    let text = "osu file format v7\n\n[Difficulty]\nHPDrainRate:5\nOverallDifficulty:5\n\n\
                [Events]\n2,2500,5500\n\n[HitObjects]\n100,100,1000,5,0\n100,100,2000,1,0\n\
                100,100,6000,5,0\n100,100,7000,1,0\n";
    let map = Beatmap::from_file(decode_str(text).unwrap().beatmap).unwrap();
    let mut hp = stable(&map);
    let rate = hp.drain_rate();
    hp.update(999.0);
    // 1000, 1280..=2500, 6000 and 6280..=7000.
    hp.update(8000.0);
    assert!(close(hp.health(), 1.0 - 1944.0 * rate), "{}", hp.health());
}

#[test]
fn half_time_drains_slower() {
    let map = beatmap(5.0, CIRCLES);
    let ht = ModSet::new(vec![Mod::from_acronym("HT")]).unwrap();
    let mut hp = HealthProcessor::for_profile(&map, &ht, RulesProfile::Stable);
    let rate = hp.drain_rate();
    hp.update(1000.0);
    hp.update(2000.0);
    // The pause drains from 1280 (0.6 of the preempt before the next circle).
    assert!(close(hp.health(), 1.0 - 721.0 * rate * 0.75));
}

#[test]
fn a_pause_drains_only_shortly_before_the_next_object() {
    // Two circles 3 s apart: the pause drains from 0.6 of the second's preempt before it,
    // 720 ms at AR 5 (preempt 1200) and 360 ms at AR 9 (preempt 600).
    for (ar, lead) in [(5.0, 720.0), (9.0, 360.0)] {
        let text = format!(
            "osu file format v14\n\n[Difficulty]\nHPDrainRate:5\nOverallDifficulty:5\n\
             ApproachRate:{ar}\n\n[HitObjects]\n100,100,1000,5,0\n100,100,4000,1,0\n"
        );
        let map = Beatmap::from_file(decode_str(&text).unwrap().beatmap).unwrap();
        let mut hp = stable(&map);
        let rate = hp.drain_rate();
        hp.update(1000.0);
        hp.update(4000.0 - lead - 1.0);
        assert_eq!(hp.health(), 1.0, "AR {ar}");
        hp.update(4000.0);
        assert!(close(hp.health(), 1.0 - (lead + 1.0) * rate), "AR {ar}");
    }
}

#[test]
fn draining_to_zero_does_not_fail_but_a_judgement_without_health_does() {
    let map = beatmap(5.0, CIRCLES);
    let mut mods = ModSet::default();
    let mut hp = stable(&map);
    hp.set_health(0.0);
    hp.update(1000.0);
    hp.update(2500.0);
    assert!(!hp.has_failed());
    // A hit brings health back.
    hp.apply(&judgement(0, None, Great, Great), &mut mods);
    assert!(!hp.has_failed());
    hp.apply(&judgement(1, None, Miss, Great), &mut mods);
    assert!(hp.has_failed());
}

#[test]
fn easy_gives_back_80_percent_twice() {
    let map = beatmap(5.0, CIRCLES);
    let mut mods = ModSet::new(vec![Mod::from_acronym("EZ")]).unwrap();
    let mut hp = HealthProcessor::for_profile(&map, &mods, RulesProfile::Stable);
    for _ in 0..2 {
        hp.set_health(0.0);
        hp.apply(&judgement(0, None, Miss, Great), &mut mods);
        assert!(!hp.has_failed());
        assert!(close(hp.health(), 0.8));
    }
    hp.set_health(0.0);
    hp.apply(&judgement(0, None, Miss, Great), &mut mods);
    assert!(hp.has_failed());
}

#[test]
fn no_fail_keeps_a_stable_play_alive() {
    let map = beatmap(5.0, CIRCLES);
    let mut mods = ModSet::new(vec![Mod::from_acronym("NF")]).unwrap();
    let mut hp = HealthProcessor::for_profile(&map, &mods, RulesProfile::Stable);
    hp.set_health(0.0);
    hp.apply(&judgement(0, None, Miss, Great), &mut mods);
    assert!(!hp.has_failed());
}

#[test]
fn the_life_graph_takes_a_point_more_than_two_seconds_apart() {
    let mut graph = LifeGraph::new(10_000.0);
    // Judgements every 250 ms from 100 ms: a point at the first, then at the first more than
    // 2000 ms after the previous point (one exactly 2000 ms after is skipped).
    for k in 0..40 {
        let t = 100 + k * 250;
        graph.record(f64::from(t), if t < 4000 { 1.0 } else { 0.456 });
    }
    let times: Vec<i32> = graph.points().iter().map(|p| p.0).collect();
    assert_eq!(times, vec![100, 2350, 4600, 6850, 9100]);
    assert_eq!(
        graph.to_header_text(),
        "100|1,2350|1,4600|0.46,6850|0.46,9100|0.46,"
    );
}

#[test]
fn the_life_graph_follows_sparse_judgements() {
    let mut graph = LifeGraph::new(10_000.0);
    for t in [500.0, 2400.0, 2501.0, 2600.0, 7000.0, 9000.0, 9001.0] {
        graph.record(t, 1.0);
    }
    let times: Vec<i32> = graph.points().iter().map(|p| p.0).collect();
    assert_eq!(times, vec![500, 2501, 7000, 9001]);
}

#[test]
fn the_life_graph_writes_zero_and_tenths_like_stable() {
    let mut graph = LifeGraph::new(5000.0);
    graph.record(0.0, 0.0);
    graph.record(2001.0, 0.5);
    graph.record(4002.0, 0.999);
    assert_eq!(graph.to_header_text(), "0|0,2001|0.5,4002|1,");
}

#[test]
fn the_life_graph_stops_when_full() {
    let mut graph = LifeGraph::new(0.0);
    for k in 0..10 {
        graph.record(f64::from(k) * (LIFE_GRAPH_INTERVAL + 1.0), 1.0);
    }
    assert_eq!(graph.points().len(), 2);
}

#[test]
fn sudden_death_fails_past_easys_lives() {
    let map = beatmap(5.0, CIRCLES);
    let mut mods = ModSet::new(vec![Mod::from_acronym("EZ"), Mod::from_acronym("SD")]).unwrap();
    let mut hp = HealthProcessor::for_profile(&map, &mods, RulesProfile::Stable);
    hp.apply(&judgement(0, None, Miss, Great), &mut mods);
    assert!(hp.has_failed());
}

#[test]
fn relax_never_fails_a_stable_play() {
    let map = beatmap(5.0, CIRCLES);
    let mut mods = ModSet::new(vec![Mod::from_acronym("RX")]).unwrap();
    let mut hp = HealthProcessor::for_profile(&map, &mods, RulesProfile::Stable);
    hp.set_health(0.0);
    hp.apply(&judgement(0, None, Miss, Great), &mut mods);
    assert!(!hp.has_failed());
}
