//! Spinner judgement under the stable profile (ADR-0150) through the replay simulator: half
//! spins, stable's spin and bonus ticks, the smoothed rotation and the result thresholds.

use slam_formats::osu::{Vec2, decode_str};
use slam_osu::judgement::{HitResult, Judgement};
use slam_osu::objects::{OsuHitObjectKind, Spinner};
use slam_osu::replay::{Actions, InputFrame, ReplayInput, Rules, Simulator};
use slam_osu::rules::OsuRules;
use slam_osu::{Beatmap, ModSet, RulesProfile};

use HitResult::{Great, LargeBonus, Miss, SmallBonus};

/// A spinner at the playfield centre from 1000 to 4000 at OD 5.
fn spinner_map() -> Beatmap {
    let text = "osu file format v14\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:5\n\
                OverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n\
                [TimingPoints]\n0,1000,4,2,0,100,1,0\n\n[HitObjects]\n256,192,1000,12,0,4000\n";
    Beatmap::from_file(decode_str(text).unwrap().beatmap).unwrap()
}

fn spinner(map: &Beatmap) -> &Spinner {
    match &map.hit_objects[0].kind {
        OsuHitObjectKind::Spinner(s) => s,
        _ => panic!("not a spinner"),
    }
}

/// Frames every `interval` ms circling the centre at `rpm` while holding left from 1000.
fn spin(rpm: f64, interval: f64) -> Vec<InputFrame> {
    let centre = Vec2::new(256.0, 192.0);
    (0..)
        .map(|k| 900.0 + interval * f64::from(k))
        .take_while(|&t| t <= 4200.0)
        .map(|time| {
            let angle = ((time - 900.0) / 60_000.0 * rpm * std::f64::consts::TAU) as f32;
            InputFrame {
                time,
                position: centre
                    + Vec2::new(50.0 * pxfm::f_cosf(angle), 50.0 * pxfm::f_sinf(angle)),
                actions: if time >= 1000.0 {
                    Actions::LEFT
                } else {
                    Actions::NONE
                },
            }
        })
        .collect()
}

fn play(map: &Beatmap, frames: Vec<InputFrame>) -> Vec<Judgement> {
    let rules = OsuRules::for_profile(map, &ModSet::default(), RulesProfile::Stable);
    let capacity = rules.max_judgements();
    let mut sim = Simulator::new(map, ReplayInput::new(frames), rules);
    sim.run();
    assert!(sim.is_finished());
    let events = sim.log().events().to_vec();
    assert!(events.len() <= capacity);
    events
}

fn count(judgements: &[Judgement], result: HitResult) -> usize {
    judgements
        .iter()
        .filter(|j| j.object.nested.is_some() && j.result == result)
        .count()
}

#[test]
fn half_spins_required_follow_the_overall_difficulty() {
    let map = spinner_map();
    // 3 s at OD 5: 5 half spins a second.
    assert_eq!(spinner(&map).stable_half_spins_required, 15);
    // 477 rpm for 3 s.
    assert_eq!(spinner(&map).stable_max_half_spins, 47);
}

#[test]
fn spins_and_bonus_spins_score_by_half_spin() {
    let map = spinner_map();
    let s = spinner(&map);
    // Every whole spin scores; from 1.5 spins past the 15 half spins, a bonus comes every
    // whole spin instead, on the half spins the threshold puts it on.
    let ticks: Vec<_> = (1..=24).map(|i| s.stable_tick_at(i)).collect();
    let spin = Some(false);
    let bonus = Some(true);
    assert_eq!(
        ticks,
        [
            None, spin, None, spin, None, spin, None, spin, None, spin, None, spin, None, spin,
            None, spin, None, spin, None, bonus, None, bonus, None, bonus,
        ]
    );
}

#[test]
fn spinning_fast_clears_the_spinner_with_bonus() {
    let map = spinner_map();
    // 300 rpm for 3 s: 15 spins, 30 half spins, less what the smoothing keeps at the end.
    let judgements = play(&map, spin(300.0, 5.0));
    let last = judgements.last().unwrap();
    assert_eq!(last.object.nested, None);
    assert_eq!(last.result, Great);
    assert!(count(&judgements, LargeBonus) >= 4, "{judgements:?}");
    assert!(count(&judgements, SmallBonus) >= 9);
}

#[test]
fn not_spinning_misses() {
    let map = spinner_map();
    let judgements = play(&map, spin(0.0, 5.0));
    assert_eq!(judgements.last().unwrap().result, Miss);
    assert_eq!(
        count(&judgements, SmallBonus) + count(&judgements, LargeBonus),
        0
    );
}

#[test]
fn the_count_does_not_depend_on_the_frame_rate() {
    let map = spinner_map();
    let hits = |interval: f64| {
        let judgements = play(&map, spin(240.0, interval));
        (
            count(&judgements, SmallBonus),
            count(&judgements, LargeBonus),
            judgements.last().unwrap().result,
        )
    };
    assert_eq!(hits(2.0), hits(8.0));
}

#[test]
fn a_play_starting_inside_the_spinner_ends() {
    let map = spinner_map();
    // The first frame is past the start: the first update's elapsed time is infinite.
    let frames: Vec<_> = spin(300.0, 5.0)
        .into_iter()
        .filter(|f| f.time >= 1500.0)
        .collect();
    let judgements = play(&map, frames);
    assert!(judgements.last().unwrap().object.nested.is_none());
}

#[test]
fn an_even_requirement_alternates_spins_and_bonus_spins() {
    // 2.8 s at OD 5: 14 half spins; the bonus starts after 17.
    let text = "osu file format v14\n\n[Difficulty]\nOverallDifficulty:5\n\n\
                [HitObjects]\n256,192,1000,12,0,3800\n";
    let map = Beatmap::from_file(decode_str(text).unwrap().beatmap).unwrap();
    let s = spinner(&map);
    assert_eq!(s.stable_half_spins_required, 14);
    let ticks: Vec<_> = (17..=22).map(|i| s.stable_tick_at(i)).collect();
    assert_eq!(
        ticks,
        [
            None,
            Some(false),
            Some(true),
            Some(false),
            Some(true),
            Some(false)
        ]
    );
}
