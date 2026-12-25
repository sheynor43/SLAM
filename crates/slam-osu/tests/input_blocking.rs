//! Alternate and Single Tap: lazer's `TestSceneOsuModAlternate` and
//! `TestSceneOsuModSingleTap`, on circles through the replay simulator.

use slam_formats::osu::{Vec2, decode_str};
use slam_osu::Beatmap;
use slam_osu::judgement::HitResult;
use slam_osu::replay::{Actions, InputFrame, ReplayInput, Simulator};
use slam_osu::rules::OsuRules;
use slam_osu::{Mod, ModSet};

const NONE: Actions = Actions::NONE;
const LEFT: Actions = Actions::LEFT;
const RIGHT: Actions = Actions::RIGHT;

/// Circles `(time, x, y)` at lazer's default difficulty, with `breaks` as `(start, end)`.
fn circles(objects: &[(f64, i32, i32)], breaks: &[(i32, i32)]) -> Beatmap {
    let mut text = String::from(
        "osu file format v14\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:5\nOverallDifficulty:5\n\
         ApproachRate:5\n\n[Events]\n",
    );
    for (start, end) in breaks {
        text.push_str(&format!("2,{start},{end}\n"));
    }
    text.push_str("\n[TimingPoints]\n0,500,4,2,0,100,1,0\n\n[HitObjects]\n");
    for (time, x, y) in objects {
        text.push_str(&format!("{x},{y},{time},1,0\n"));
    }
    Beatmap::from_file(decode_str(&text).unwrap().beatmap).unwrap()
}

fn frame(time: f64, x: f32, y: f32, actions: Actions) -> InputFrame {
    InputFrame {
        time,
        position: Vec2::new(x, y),
        actions,
    }
}

/// Whether each object was hit, in object order.
fn hits(map: &Beatmap, acronym: &str, frames: &[InputFrame]) -> Vec<bool> {
    let mods = ModSet::new(vec![Mod::from_acronym(acronym)]).unwrap();
    // Lazer's tests start the replay with frames far above the playfield.
    let mut all = vec![frame(0.0, 256.0, -500.0, NONE); 2];
    all.extend_from_slice(frames);
    let mut sim = Simulator::new(map, ReplayInput::new(all), OsuRules::new(map, &mods));
    sim.run();
    let mut judged: Vec<(u32, HitResult)> = sim
        .log()
        .events()
        .iter()
        .map(|j| (j.object.index, j.result))
        .collect();
    judged.sort_by_key(|j| j.0);
    judged.into_iter().map(|j| j.1.is_hit()).collect()
}

/// A press at `time` on `(x, y)` and its release a millisecond later.
fn tap(time: f64, x: f32, y: f32, button: Actions) -> [InputFrame; 2] {
    [frame(time, x, y, button), frame(time + 1.0, x, y, NONE)]
}

#[test]
fn alternating_hits_every_circle() {
    let map = circles(
        &[
            (500.0, 100, 100),
            (1000.0, 200, 100),
            (1500.0, 300, 100),
            (2000.0, 400, 100),
        ],
        &[],
    );
    let frames: Vec<InputFrame> = [
        tap(500.0, 100.0, 100.0, LEFT),
        tap(1000.0, 200.0, 100.0, RIGHT),
        tap(1500.0, 300.0, 100.0, LEFT),
        tap(2000.0, 400.0, 100.0, RIGHT),
    ]
    .concat();
    assert_eq!(hits(&map, "AL", &frames), [true; 4]);
    // Single Tap blocks the second button.
    assert_eq!(hits(&map, "SG", &frames), [true, false, true, false]);
}

#[test]
fn the_same_button_twice_misses_under_alternate() {
    let map = circles(&[(500.0, 100, 100), (1000.0, 200, 100)], &[]);
    let frames = [
        tap(500.0, 100.0, 100.0, LEFT).to_vec(),
        vec![frame(1000.0, 200.0, 100.0, LEFT)],
    ]
    .concat();
    assert_eq!(hits(&map, "AL", &frames), [true, false]);
    assert_eq!(hits(&map, "SG", &frames), [true, true]);
}

#[test]
fn presses_in_the_intro_do_not_count() {
    let map = circles(&[(1000.0, 100, 100)], &[]);
    let frames = [
        tap(500.0, 200.0, 200.0, LEFT).to_vec(),
        vec![frame(1000.0, 100.0, 100.0, LEFT)],
    ]
    .concat();
    assert_eq!(hits(&map, "AL", &frames), [true]);
    let frames = [
        tap(500.0, 200.0, 200.0, RIGHT).to_vec(),
        vec![frame(1000.0, 100.0, 100.0, LEFT)],
    ]
    .concat();
    assert_eq!(hits(&map, "SG", &frames), [true]);
}

#[test]
fn a_break_starts_the_buttons_over() {
    let map = circles(
        &[(500.0, 100, 100), (2500.0, 500, 100), (3000.0, 500, 100)],
        &[(500, 2000)],
    );
    for press_before_second in [false, true] {
        let mut frames = tap(450.0, 100.0, 100.0, LEFT).to_vec();
        if press_before_second {
            frames.extend(tap(2250.0, 300.0, 100.0, LEFT));
        }
        frames.extend(tap(2450.0, 500.0, 100.0, LEFT));
        frames.extend(tap(2950.0, 500.0, 100.0, LEFT));
        assert_eq!(
            hits(&map, "AL", &frames),
            [true, true, false],
            "{press_before_second}"
        );
    }
}

#[test]
fn single_tap_takes_another_button_after_a_break() {
    let map = circles(
        &[(500.0, 100, 100), (2500.0, 500, 100), (3000.0, 500, 100)],
        &[(500, 2000)],
    );
    let mut frames = tap(450.0, 100.0, 100.0, LEFT).to_vec();
    frames.extend(tap(2450.0, 500.0, 100.0, RIGHT));
    frames.extend(tap(2950.0, 500.0, 100.0, LEFT));
    assert_eq!(hits(&map, "SG", &frames), [true, true, false]);
}

/// Circles at OD 0 (a 199.5 ms meh window) and AR 0 (a 1800 ms preempt), CS 5 (a 32
/// osu!pixel hit radius).
fn wide_circles(objects: &[(f64, i32, i32)]) -> Beatmap {
    let mut text = String::from(
        "osu file format v14\n\n[Difficulty]\nCircleSize:5\nOverallDifficulty:0\nApproachRate:0\n\n\
         [TimingPoints]\n0,500,4,2,0,100,1,0\n\n[HitObjects]\n",
    );
    for (time, x, y) in objects {
        text.push_str(&format!("{x},{y},{time},1,0\n"));
    }
    Beatmap::from_file(decode_str(&text).unwrap().beatmap).unwrap()
}

#[test]
fn target_practice_circles_take_presses_only_as_far_as_they_have_grown() {
    use slam_osu::rules::RulesOptions;
    let map = wide_circles(&[(1000.0, 100, 100), (3000.0, 300, 300)]);
    let play = |target_practice: bool, offset: f32| {
        let options = RulesOptions {
            object_tween: target_practice
                .then_some(slam_osu::object_tween::ObjectTween::TargetPractice),
            object_motion: None,
            object_pull: None,
            ..RulesOptions::for_mods(&ModSet::default())
        };
        let mut all = vec![frame(0.0, 256.0, -500.0, NONE); 2];
        // 150 ms early, when a growing circle is at 0.5 + 0.5 × 1650 / 1800 of its size.
        all.extend(tap(850.0, 100.0 + offset, 100.0, LEFT));
        all.extend(tap(2850.0, 300.0 + offset, 300.0, LEFT));
        let mut sim = Simulator::new(
            &map,
            ReplayInput::new(all),
            OsuRules::with_options(&map, options),
        );
        sim.run();
        let mut judged: Vec<(u32, bool)> = sim
            .log()
            .events()
            .iter()
            .map(|j| (j.object.index, j.result.is_hit()))
            .collect();
        judged.sort_by_key(|j| j.0);
        judged.into_iter().map(|j| j.1).collect::<Vec<_>>()
    };
    assert_eq!(play(false, 31.0), [true, true]);
    // The first object keeps its full size; the second has grown to 30.7 osu!pixels.
    assert_eq!(play(true, 31.0), [true, false]);
    assert_eq!(play(true, 30.0), [true, true]);
}
