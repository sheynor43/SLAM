//! Grow, Deflate and Spin In tween the circles' drawables over the preempt, and the area that
//! takes presses with them (`DrawableHitCircle.HitReceptor` is inside the scaled drawable).

use slam_formats::osu::{Vec2, decode_str};
use slam_osu::Beatmap;
use slam_osu::replay::{Actions, InputFrame, ReplayInput, Simulator};
use slam_osu::rules::OsuRules;
use slam_osu::{Mod, ModSet};

const NONE: Actions = Actions::NONE;
const LEFT: Actions = Actions::LEFT;

/// Circles at OD 0 (a 199.5 ms meh window) and AR 0 (an 1800 ms preempt), CS 5 (a 32
/// osu!pixel hit radius): one at 1000 ms on (100, 100), one at 3000 ms on (300, 300).
fn map() -> Beatmap {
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

/// Whether each circle is hit by a press 150 ms early, `offset` from its centre.
fn hits(mods: &[&str], offset: (f32, f32)) -> Vec<bool> {
    let map = map();
    let mods = ModSet::new(mods.iter().map(|a| Mod::from_acronym(a)).collect()).unwrap();
    let mut frames = vec![frame(0.0, 256.0, -500.0, NONE); 2];
    for (time, x, y) in [(1000.0, 100.0, 100.0), (3000.0, 300.0, 300.0)] {
        let (px, py) = (x + offset.0, y + offset.1);
        frames.push(frame(time - 150.0, px, py, LEFT));
        frames.push(frame(time - 149.0, px, py, NONE));
    }
    let mut sim = Simulator::new(&map, ReplayInput::new(frames), OsuRules::new(&map, &mods));
    sim.run();
    let mut judged: Vec<(u32, bool)> = sim
        .log()
        .events()
        .iter()
        .map(|j| (j.object.index, j.result.is_hit()))
        .collect();
    judged.sort_by_key(|j| j.0);
    judged.into_iter().map(|j| j.1).collect()
}

#[test]
fn grow_and_deflate_scale_the_hit_area_the_first_object_keeps_its_own() {
    // 150 ms early the drawable is at 0.5 + 0.5 × sin(1650/1800 × π/2) ≈ 0.996 of its size.
    assert_eq!(hits(&[], (31.9, 0.0)), [true, true]);
    assert_eq!(hits(&["GR"], (31.9, 0.0)), [true, false]);
    assert_eq!(hits(&["GR"], (31.5, 0.0)), [true, true]);
    // Deflate from 2: ≈ 1.009 of its size.
    assert_eq!(hits(&[], (32.2, 0.0)), [false, false]);
    assert_eq!(hits(&["DF"], (32.2, 0.0)), [false, true]);
}

#[test]
fn spin_in_stretches_the_hit_area_along_x_and_flattens_it_along_y() {
    // 150 ms early: about 1.017 wide and 0.983 high, turned about 6° back.
    assert_eq!(hits(&["SI"], (32.2, 0.0)), [false, true]);
    assert_eq!(hits(&["SI"], (0.0, 31.9)), [true, false]);
}
