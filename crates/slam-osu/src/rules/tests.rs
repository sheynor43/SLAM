use super::object::hit_area_contains;
use crate::objects::OBJECT_RADIUS;
use super::*;

use crate::mods::ClassicSettings;
use slam_formats::osu::decode_str;

fn stacked_circles() -> Beatmap {
    // Three circles stacked at (80, 80), 100 ms apart; OD 0, AR 5 (preempt 1200).
    let text = "osu file format v14\n\n[Difficulty]\nCircleSize:5\nOverallDifficulty:0\n\
                ApproachRate:5\n\n[TimingPoints]\n0,1000,4,2,0,100,1,0\n\n[HitObjects]\n\
                80,80,1000,1,0\n80,80,1100,1,0\n80,80,1200,1,0\n";
    Beatmap::from_file(decode_str(text).unwrap().beatmap).unwrap()
}

#[test]
fn policy_follows_classic_note_lock() {
    assert_eq!(
        HitPolicy::for_mods(&ModSet::default()),
        HitPolicy::StartTimeOrdered
    );
    let classic = ModSet::new(vec![Mod::Classic(ClassicSettings::default())]).unwrap();
    assert_eq!(
        HitPolicy::for_mods(&classic),
        HitPolicy::Legacy {
            hittable_range: 400.0
        }
    );
    let no_lock = ModSet::new(vec![Mod::Classic(ClassicSettings {
        classic_note_lock: false,
        ..ClassicSettings::default()
    })])
    .unwrap();
    assert_eq!(HitPolicy::for_mods(&no_lock), HitPolicy::StartTimeOrdered);
    let autopilot = ModSet::new(vec![
        Mod::Classic(ClassicSettings::default()),
        Mod::from_acronym("AP"),
    ])
    .unwrap();
    assert_eq!(
        HitPolicy::for_mods(&autopilot),
        HitPolicy::Legacy {
            hittable_range: 200.0
        }
    );
}

#[test]
fn legacy_ignores_presses_under_an_unjudged_stacked_object() {
    let map = stacked_circles();
    assert!(map.hit_objects[0].stack_height > 0);
    let mut rules = OsuRules::with_policy(
        &map,
        HitPolicy::Legacy {
            hittable_range: 400.0,
        },
    );
    let alive = 500.0;
    assert_eq!(
        rules.check_hittable(1, false, 1050.0, HitResult::Ok, alive),
        ClickAction::Ignore
    );
    // Ignore comes before the early-press check.
    assert_eq!(
        rules.check_hittable(1, false, 1050.0, HitResult::None, alive),
        ClickAction::Ignore
    );
    assert_eq!(
        rules.check_hittable(0, false, 600.0, HitResult::None, alive),
        ClickAction::Shake
    );
    assert_eq!(
        rules.check_hittable(0, false, 1000.0, HitResult::Great, alive),
        ClickAction::Hit
    );
    // Once judged, the stacked object no longer blocks.
    rules.objects[0].judged = true;
    assert_eq!(
        rules.check_hittable(1, false, 1050.0, HitResult::Ok, alive),
        ClickAction::Hit
    );
}

#[test]
fn start_time_ordered_blocks_before_the_last_earlier_circle() {
    let map = stacked_circles();
    let rules = OsuRules::with_policy(&map, HitPolicy::StartTimeOrdered);
    assert_eq!(
        rules.check_hittable(2, false, 1099.0, HitResult::Ok, 500.0),
        ClickAction::Shake
    );
    assert_eq!(
        rules.check_hittable(2, false, 1100.0, HitResult::Ok, 500.0),
        ClickAction::Hit
    );
    assert_eq!(
        rules.check_hittable(0, false, 1000.0, HitResult::None, 500.0),
        ClickAction::Shake
    );
}

#[test]
fn shakes_beyond_the_capacity_of_an_update_are_dropped() {
    let mut rules = OsuRules::with_policy(&stacked_circles(), HitPolicy::StartTimeOrdered);
    for k in 0..MAX_SHAKES_PER_UPDATE + 2 {
        rules.shake(k % 3, k as f64);
    }
    assert_eq!(rules.shakes().len(), MAX_SHAKES_PER_UPDATE);
    assert_eq!(
        rules.shakes()[1],
        Shake {
            index: 1,
            time: 1.0
        }
    );
    assert_eq!(rules.dropped_shakes(), 2);
}

/// A beatmap with OD 0, AR 5 (preempt 1200), CS 5, one beat a second and these objects.
fn map(objects: &str) -> Beatmap {
    let text = format!(
        "osu file format v14\n\n[Difficulty]\nCircleSize:5\nOverallDifficulty:0\n\
         ApproachRate:5\nSliderMultiplier:1\n\n[TimingPoints]\n0,1000,4,2,0,100,1,0\n\n\
         [HitObjects]\n{objects}"
    );
    Beatmap::from_file(decode_str(&text).unwrap().beatmap).unwrap()
}

fn stable_rules(map: &Beatmap) -> OsuRules {
    OsuRules::for_profile(map, &ModSet::default(), RulesProfile::Stable)
}

/// One update at `time` with the cursor at object `at` of `map`, pressing and releasing
/// the left button there if `tap`.
fn update_at(
    rules: &mut OsuRules,
    log: &mut JudgementLog,
    map: &Beatmap,
    time: f64,
    at: usize,
    tap: bool,
) {
    let position = map.hit_objects[at].stacked_position();
    let event = |pressed| ActionEvent {
        time,
        position,
        action: Actions::LEFT,
        pressed,
    };
    let events = [event(true), event(false)];
    let step = StepInput {
        time,
        position,
        held: Actions::NONE,
        events: if tap { &events } else { &[] },
        frame: true,
    };
    rules.update(&step, log);
}

/// The top-level judgements of object `i`.
fn results(log: &JudgementLog, i: u32) -> Vec<(HitResult, f64)> {
    log.events()
        .iter()
        .filter(|j| j.object.index == i && j.object.nested.is_none())
        .map(|j| (j.result, j.time))
        .collect()
}

const TWO_CIRCLES: &str = "100,100,1000,1,0\n300,100,1100,1,0\n";

#[test]
fn the_press_nearest_to_a_circle_is_kept_until_it_is_hit() {
    for profile in [RulesProfile::Lazer, RulesProfile::Stable] {
        let map = map(TWO_CIRCLES);
        let mut rules = OsuRules::for_profile(&map, &ModSet::default(), profile);
        let mut log = JudgementLog::with_capacity(rules.max_judgements());
        update_at(&mut rules, &mut log, &map, 0.0, 0, false);
        let mut press = |time, x: f32| {
            let position = Vec2::new(x, 100.0);
            let events = [ActionEvent {
                time,
                position,
                action: Actions::LEFT,
                pressed: true,
            }];
            let step = StepInput {
                time,
                position,
                held: Actions::NONE,
                events: &events,
                frame: true,
            };
            rules.update(&step, &mut log);
            [0, 1].map(|i| rules.closest_press(i).map(|p| p.x))
        };
        // Beside both, then nearer to the second, then on the first: it takes the press.
        assert_eq!(
            press(960.0, 200.0),
            [Some(200.0), Some(200.0)],
            "{profile:?}"
        );
        assert_eq!(
            press(970.0, 240.0),
            [Some(200.0), Some(240.0)],
            "{profile:?}"
        );
        assert_eq!(
            press(1000.0, 104.0),
            [Some(104.0), Some(240.0)],
            "{profile:?}"
        );
        // Judged, it takes no more.
        assert_eq!(
            press(1001.0, 101.0),
            [Some(104.0), Some(240.0)],
            "{profile:?}"
        );
    }
}

#[test]
fn a_circle_missed_by_a_hit_on_the_next_has_no_press() {
    let map = map(TWO_CIRCLES);
    let mut rules = OsuRules::for_profile(&map, &ModSet::default(), RulesProfile::Lazer);
    let mut log = JudgementLog::with_capacity(rules.max_judgements());
    update_at(&mut rules, &mut log, &map, 0.0, 0, false);
    for (time, x) in [(1000.0, 150.0), (1050.0, 300.0)] {
        let position = Vec2::new(x, 100.0);
        let step = StepInput {
            time,
            position,
            held: Actions::NONE,
            events: &[ActionEvent {
                time,
                position,
                action: Actions::LEFT,
                pressed: true,
            }],
            frame: true,
        };
        rules.update(&step, &mut log);
    }
    assert_eq!(results(&log, 0), [(HitResult::Miss, 1050.0)]);
    assert_eq!(rules.closest_press(0), None);
    assert_eq!(rules.closest_press(1), Some(Vec2::new(300.0, 100.0)));
}

#[test]
fn stable_profile_options() {
    let options = RulesOptions::for_profile(RulesProfile::Stable, &ModSet::default());
    assert_eq!(options.policy, HitPolicy::Stable);
    assert!(!options.classic_slider_behaviour);
    assert!(!options.block_input_under_slider_heads);
    let classic = ModSet::new(vec![Mod::Classic(ClassicSettings::default())]).unwrap();
    // A stable replay carries Classic: its sliders keep Classic's behaviour, its note lock
    // is stable's.
    let replay = RulesOptions::for_profile(RulesProfile::Stable, &classic);
    assert_eq!(replay.policy, HitPolicy::Stable);
    assert!(replay.classic_slider_behaviour);
    assert!(!replay.block_input_under_slider_heads);
    assert_eq!(
        RulesOptions::for_profile(RulesProfile::Lazer, &classic),
        RulesOptions::for_mods(&classic)
    );
}

#[test]
fn stable_note_lock_blocks_until_the_earlier_circle_is_judged() {
    let map = map(TWO_CIRCLES);
    let mut rules = stable_rules(&map);
    let mut log = JudgementLog::with_capacity(rules.max_judgements());
    update_at(&mut rules, &mut log, &map, 0.0, 0, false);
    // The first circle is still within its windows: the second shakes, unjudged (lazer's
    // default policy would judge it and miss the first).
    update_at(&mut rules, &mut log, &map, 1050.0, 1, true);
    assert_eq!(
        rules.shakes(),
        &[Shake {
            index: 1,
            time: 1050.0
        }]
    );
    assert!(log.events().is_empty());
    update_at(&mut rules, &mut log, &map, 1060.0, 0, true);
    assert_eq!(results(&log, 0), [(HitResult::Great, 1060.0)]);
    update_at(&mut rules, &mut log, &map, 1070.0, 1, true);
    assert!(rules.shakes().is_empty());
    assert_eq!(results(&log, 1), [(HitResult::Great, 1070.0)]);
}

#[test]
fn stable_early_press_within_the_miss_window_misses() {
    let map = map(TWO_CIRCLES);
    let mut rules = stable_rules(&map);
    let mut log = JudgementLog::with_capacity(rules.max_judgements());
    update_at(&mut rules, &mut log, &map, 0.0, 0, false);
    // 401 ms early: nothing happens.
    update_at(&mut rules, &mut log, &map, 599.0, 0, true);
    assert!(log.events().is_empty());
    assert!(rules.shakes().is_empty());
    update_at(&mut rules, &mut log, &map, 600.0, 0, true);
    assert_eq!(results(&log, 0), [(HitResult::Miss, 600.0)]);
}

#[test]
fn stable_press_after_the_50_window_misses_the_circle_and_goes_on() {
    let map = map(TWO_CIRCLES);
    let mut rules = stable_rules(&map);
    let mut log = JudgementLog::with_capacity(rules.max_judgements());
    update_at(&mut rules, &mut log, &map, 0.0, 0, false);
    // At 1200 the first circle's 50 window (below 200 ms at OD 0) has passed: it is
    // missed, and the press hits the second circle, 100 ms late.
    update_at(&mut rules, &mut log, &map, 1200.0, 1, true);
    assert_eq!(results(&log, 0), [(HitResult::Miss, 1200.0)]);
    assert_eq!(results(&log, 1), [(HitResult::Ok, 1200.0)]);
}

#[test]
fn stable_judges_whole_milliseconds() {
    let map = map(TWO_CIRCLES);
    for (time, result) in [(1079.9, HitResult::Great), (1080.2, HitResult::Ok)] {
        let mut rules = stable_rules(&map);
        let mut log = JudgementLog::with_capacity(rules.max_judgements());
        update_at(&mut rules, &mut log, &map, 0.0, 0, false);
        update_at(&mut rules, &mut log, &map, time, 0, true);
        assert_eq!(results(&log, 0), [(result, time)], "press at {time}");
    }
    // Lazer's rules take the fraction: 79.9 ms is outside the great window.
    let mut rules = OsuRules::new(&map, &ModSet::default());
    let mut log = JudgementLog::with_capacity(rules.max_judgements());
    update_at(&mut rules, &mut log, &map, 0.0, 0, false);
    update_at(&mut rules, &mut log, &map, 1079.9, 0, true);
    assert_eq!(results(&log, 0), [(HitResult::Ok, 1079.9)]);
}

#[test]
fn stable_spinner_releases_an_object_starting_by_its_end_plus_3_ms() {
    for (circle_time, judged) in [(2003, true), (2004, false)] {
        let map = map(&format!(
            "256,192,1000,12,0,2000\n100,100,{circle_time},1,0\n"
        ));
        let mut rules = stable_rules(&map);
        let mut log = JudgementLog::with_capacity(rules.max_judgements());
        update_at(&mut rules, &mut log, &map, 0.0, 1, false);
        update_at(&mut rules, &mut log, &map, 1980.0, 1, false);
        update_at(&mut rules, &mut log, &map, 1990.0, 1, true);
        assert_eq!(
            !results(&log, 1).is_empty(),
            judged,
            "circle at {circle_time}"
        );
        assert_eq!(rules.shakes().is_empty(), judged, "circle at {circle_time}");
    }
}

#[test]
fn stable_slider_blocks_until_its_head_is_judged_and_then_by_its_end() {
    // The slider runs from 1000 to 2000.
    for (circle_time, judged) in [(2003, true), (2004, false)] {
        let map = map(&format!(
            "100,100,1000,2,0,L|200:100,1,100\n400,300,{circle_time},1,0\n"
        ));
        assert_eq!(map.hit_objects[0].end_time(), 2000.0);
        let mut rules = stable_rules(&map);
        let mut log = JudgementLog::with_capacity(rules.max_judgements());
        // The circle comes alive at 803.
        update_at(&mut rules, &mut log, &map, 1000.0, 0, false);
        // Before the head is judged, the circle is blocked: it shakes even this early.
        update_at(&mut rules, &mut log, &map, 1100.0, 1, true);
        assert_eq!(rules.shakes().len(), 1);
        update_at(&mut rules, &mut log, &map, 1105.0, 0, true);
        assert!(rules.live_sliders().next().unwrap().head.is_some());
        update_at(&mut rules, &mut log, &map, 1990.0, 1, true);
        assert_eq!(
            !results(&log, 1).is_empty(),
            judged,
            "circle at {circle_time}"
        );
    }
}

#[test]
fn corner_radius_is_the_object_radius() {
    assert_eq!(
        OBJECT_RADIUS * 0.8 * 2.0 / 2.0 + 0.2 * OBJECT_RADIUS,
        OBJECT_RADIUS
    );
}

#[test]
fn hit_area_is_a_circle_of_the_scaled_radius() {
    let c = Vec2::new(100.0, 100.0);
    assert!(hit_area_contains(c, 0.5, Vec2::new(132.0, 100.0)));
    assert!(!hit_area_contains(c, 0.5, Vec2::new(132.01, 100.0)));
    assert!(hit_area_contains(c, 0.5, Vec2::new(122.0, 122.0)));
    assert!(!hit_area_contains(c, 0.5, Vec2::new(123.0, 123.0)));
    assert!(hit_area_contains(c, 1.0, Vec2::new(100.0, 36.0)));
}
