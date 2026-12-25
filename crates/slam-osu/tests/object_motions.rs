//! Transform and Wiggle move the drawables of objects about their positions, and the areas
//! that take presses and follow sliders with them.

use slam_formats::osu::{Vec2, decode_str};
use slam_osu::Beatmap;
use slam_osu::object_motion::{MotionTiming, ObjectMotion};
use slam_osu::replay::{Actions, InputFrame, ReplayInput, Simulator};
use slam_osu::rules::OsuRules;
use slam_osu::{Mod, ModSet};

const NONE: Actions = Actions::NONE;
const LEFT: Actions = Actions::LEFT;

/// The 32 osu!pixel hit radius of CS 5.
const RADIUS: f32 = 32.0;

/// Circles at OD 0 (a 199.5 ms meh window) and AR 0 (an 1800 ms preempt, a 400 ms fade-in),
/// CS 5: one at 1000 ms on (100, 100), one at 3000 ms on (300, 300).
fn circles() -> Beatmap {
    let text = "osu file format v14\n\n[Difficulty]\nCircleSize:5\nOverallDifficulty:0\n\
                ApproachRate:0\n\n[TimingPoints]\n0,500,4,2,0,100,1,0\n\n[HitObjects]\n\
                100,100,1000,1,0\n300,300,3000,1,0\n";
    Beatmap::from_file(decode_str(text).unwrap().beatmap).unwrap()
}

fn frame(time: f64, x: f32, y: f32, actions: Actions) -> InputFrame {
    InputFrame {
        time,
        position: Vec2::new(x, y),
        actions,
    }
}

fn mods(acronyms: &[&str]) -> ModSet {
    ModSet::new(acronyms.iter().map(|a| Mod::from_acronym(a)).collect()).unwrap()
}

/// Whether each object is hit by taps at `(time, position)`, in object order.
fn hits(map: &Beatmap, mods: &ModSet, taps: &[(f64, Vec2)]) -> Vec<bool> {
    let mut frames = vec![frame(0.0, 256.0, -500.0, NONE); 2];
    for &(time, p) in taps {
        frames.push(frame(time, p.x, p.y, LEFT));
        frames.push(frame(time + 1.0, p.x, p.y, NONE));
    }
    let mut sim = Simulator::new(map, ReplayInput::new(frames), OsuRules::new(map, mods));
    sim.run();
    let mut judged: Vec<(u32, bool)> = sim
        .log()
        .events()
        .iter()
        .filter(|j| j.object.nested.is_none())
        .map(|j| (j.object.index, j.result.is_hit()))
        .collect();
    judged.sort_by_key(|j| j.0);
    judged.into_iter().map(|j| j.1).collect()
}

fn timing(start_time: f64) -> MotionTiming {
    MotionTiming {
        start_time,
        time_preempt: 1800.0,
        time_fade_in: 400.0,
        duration: None,
    }
}

fn unit(v: Vec2) -> Vec2 {
    v / v.length()
}

#[test]
fn transform_brings_circles_in_from_an_angle_that_turns_with_each_state_update() {
    let map = circles();
    let tr = mods(&["TR"]);
    let (a, b) = (Vec2::new(100.0, 100.0), Vec2::new(300.0, 300.0));
    let at = |theta: f32, origin: Vec2, time: f64| {
        let start = if origin == a { 1000.0 } else { 3000.0 };
        ObjectMotion::Transform.position(&timing(start), theta, origin, time)
    };
    // 150 ms early, the press tests the drawable as it stood an update (1 ms) before: still
    // about 12 osu!pixels out. The first circle comes in at angle 0, along +x.
    let first = at(0.0, a, 849.0);
    assert!(first.x - a.x > 10.0 && (first.y - a.y).abs() < 1e-3);
    // The second takes the angle after three turns of 0.4: the first circle came alive and
    // was judged, and it comes alive itself. Pressed where only that angle reaches.
    let (turned, short) = (at(0.8, b, 2849.0), at(0.4, b, 2849.0));
    let press = turned + unit(turned - short) * 31.0;
    assert!((press - short).length() > RADIUS + 2.0);
    assert!((press - b).length() > RADIUS + 2.0);
    let taps = [(850.0, first + Vec2::new(31.0, 0.0)), (2850.0, press)];
    assert_eq!(hits(&map, &tr, &taps), [true, true]);
    assert_eq!(hits(&map, &ModSet::default(), &taps), [false, false]);
    // Back on their positions by their start times.
    assert_eq!(at(0.0, a, 1000.0), a);
}

/// Wiggle at strength 2 (jumps of up to 14 osu!pixels), and its motion.
fn wiggle() -> (ModSet, ObjectMotion) {
    let mut wg = Mod::from_acronym("WG");
    assert!(wg.set_setting("strength", &slam_formats::osr::SettingValue::Float(2.0)));
    let Mod::Wiggle { strength } = wg else {
        unreachable!()
    };
    assert!((strength - 2.0).abs() < 1e-6);
    (
        ModSet::new(vec![wg]).unwrap(),
        ObjectMotion::Wiggle { strength },
    )
}

#[test]
fn wiggle_moves_the_hit_area_of_a_circle() {
    let map = circles();
    let (wg, wiggle) = wiggle();
    let a = Vec2::new(100.0, 100.0);
    // A press when the circle stands well off its position, just inside its moved area.
    let time = (850..990)
        .map(f64::from)
        .find(|&t| (wiggle.position(&timing(1000.0), 0.0, a, t - 1.0) - a).length() > 5.0)
        .expect("the circle wiggles");
    let moved = wiggle.position(&timing(1000.0), 0.0, a, time - 1.0);
    let press = moved + unit(moved - a) * 30.0;
    let taps = [(time, press)];
    assert!(hits(&map, &wg, &taps)[0]);
    assert!(!hits(&map, &ModSet::default(), &taps)[0]);
}

/// A slider at 1000 ms from (100, 100) 200 osu!pixels right over 1000 ms, then a circle, at
/// AR 0 and CS 5.
fn slider() -> Beatmap {
    let text = "osu file format v14\n\n[Difficulty]\nCircleSize:5\nOverallDifficulty:0\n\
                ApproachRate:0\nSliderMultiplier:1\n\n[TimingPoints]\n0,500,4,2,0,100,1,0\n\n\
                [HitObjects]\n100,100,1000,2,0,L|300:100,1,200\n300,300,4000,1,0\n";
    Beatmap::from_file(decode_str(text).unwrap().beatmap).unwrap()
}

#[test]
fn wiggle_moves_a_slider_head_twice_inside_its_slider() {
    let map = slider();
    let (wg, wiggle) = wiggle();
    let a = Vec2::new(100.0, 100.0);
    let slider_timing = MotionTiming {
        duration: Some(1000.0),
        ..timing(1000.0)
    };
    // The head jumps with the slider and, seeded alike, by as much again inside it.
    let head = |t: f64| {
        wiggle.position(&slider_timing, 0.0, a, t) + wiggle.nested_offset(1000.0, 1800.0, t)
    };
    let time = (850..990)
        .map(f64::from)
        .find(|&t| (head(t - 1.0) - a).length() > 8.0)
        .expect("the head wiggles");
    let moved = head(time - 1.0);
    let once = wiggle.position(&slider_timing, 0.0, a, time - 1.0);
    let press = moved + unit(moved - once) * 30.0;
    assert!((press - once).length() > RADIUS + 2.0);
    let taps = [(time, press)];
    assert!(hits(&map, &wg, &taps)[0]);
    assert!(!hits(&map, &ModSet::default(), &taps)[0]);
}
