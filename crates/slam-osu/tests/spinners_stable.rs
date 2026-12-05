//! Spinner judgement under the stable profile (ADR-0150) through the replay simulator: half
//! spins, stable's spin and bonus ticks, the counted rotation and the result thresholds.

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

/// Stable's frame time: its replays have a frame about every 16.67 ms.
const FRAME: f64 = 1000.0 / 60.0;

/// The half spins a play scored: its spin and bonus ticks, and the half spins between them
/// that score nothing are not counted.
fn scored(judgements: &[Judgement]) -> (usize, usize) {
    (count(judgements, SmallBonus), count(judgements, LargeBonus))
}

#[test]
fn spinning_fast_clears_the_spinner_with_bonus() {
    let map = spinner_map();
    // 300 rpm for 3 s: 15 spins, 30 half spins, less the speeding up at the start.
    let judgements = play(&map, spin(300.0, FRAME));
    let last = judgements.last().unwrap();
    assert_eq!(last.object.nested, None);
    assert_eq!(last.result, Great);
    // Half spins 2..=18 score 9 spins; the bonus takes every other one from 19.
    let (spins, bonus) = scored(&judgements);
    assert_eq!(spins, 9, "{judgements:?}");
    assert!((5..=6).contains(&bonus), "{judgements:?}");
}

#[test]
fn the_counted_speed_is_capped_at_477_rpm() {
    let map = spinner_map();
    // Far beyond the cap, below half a turn a frame (a faster cursor would seem to turn back).
    let judgements = play(&map, spin(1500.0, FRAME));
    let (spins, bonus) = scored(&judgements);
    // 0.05 rad/ms for at most 3 s: 47.7 half spins, of which the bonus takes 15 from 19.
    assert_eq!(spins, 9);
    assert!((13..=15).contains(&bonus), "{bonus}");
}

#[test]
fn updates_between_frames_count_nothing() {
    let map = spinner_map();
    // Frames every 50 ms: the simulator updates every millisecond between them, but only the
    // frames count; slower than 60 Hz, a frame's angle change is over its own time.
    let slow = scored(&play(&map, spin(240.0, 50.0)));
    let fast = scored(&play(&map, spin(240.0, FRAME)));
    // 240 rpm for 3 s: 24 half spins less the speeding up; the slow frames speed up as fast.
    assert_eq!(slow.0, fast.0);
    assert!(slow.1.abs_diff(fast.1) <= 1, "{slow:?} {fast:?}");
}

#[test]
fn frames_faster_than_60_hz_count_as_60_hz_frames() {
    let map = spinner_map();
    // Stable takes the angle change of a frame over its frame time while frames come at
    // 60 Hz or faster: at 200 Hz the cursor seems to spin 3.3 times slower.
    let (spins, bonus) = scored(&play(&map, spin(300.0, 5.0)));
    assert!((3..=5).contains(&spins), "{spins}");
    assert_eq!(bonus, 0);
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
fn a_play_starting_inside_the_spinner_ends() {
    let map = spinner_map();
    // The first frame is past the start: it takes a frame time since the frame before.
    let frames: Vec<_> = spin(300.0, FRAME)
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

#[test]
fn autoplay_clears_a_stable_spinner_with_bonus() {
    let map = spinner_map();
    let frames = slam_osu::auto::generate(&map, &ModSet::default());
    let judgements = play(&map, frames);
    assert_eq!(judgements.last().unwrap().result, Great);
    let (spins, bonus) = scored(&judgements);
    assert_eq!(spins, 9);
    assert!(bonus > 0, "{judgements:?}");
}

#[test]
fn a_recorded_live_play_counts_its_spinner_as_played() {
    use slam_osu::judgement::JudgementLog;
    use slam_osu::replay::{ReplayRecorder, StepInput};

    let map = spinner_map();
    let centre = Vec2::new(256.0, 192.0);
    let mut rules = OsuRules::for_profile(&map, &ModSet::default(), RulesProfile::Stable);
    let mut log = JudgementLog::with_capacity(rules.max_judgements());
    let mut recorder = ReplayRecorder::new(5000.0, 1.0, rules.max_judgements()).input_frames_only();
    // Live play: an update every millisecond, an input frame every 17 (stable's 60 Hz), the
    // cursor circling at 400 rpm, the button held from 1000 to 3500.
    let mut held = Actions::NONE;
    for t in 900..=4200 {
        let time = f64::from(t);
        let angle = ((time - 900.0) / 60_000.0 * 400.0 * std::f64::consts::TAU) as f32;
        let position = centre + Vec2::new(60.0 * pxfm::f_cosf(angle), 60.0 * pxfm::f_sinf(angle));
        let now = if (1000..3500).contains(&t) {
            Actions::LEFT
        } else {
            Actions::NONE
        };
        let changed = now != held;
        held = now;
        let step = StepInput {
            time,
            position,
            held,
            events: &[],
            frame: changed || (t - 900) % 17 == 0,
        };
        rules.update(&step, &mut log);
        recorder.record_step(&step, false);
    }
    let live: Vec<_> = log.events().to_vec();
    let replayed = play(&map, recorder.frames().to_vec());
    let spinner = |j: &[Judgement]| -> Vec<(Option<u32>, HitResult)> {
        j.iter().map(|j| (j.object.nested, j.result)).collect()
    };
    assert!(scored(&live).0 > 0);
    assert_eq!(spinner(&replayed), spinner(&live));
}
