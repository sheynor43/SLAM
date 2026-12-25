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

#[test]
fn transform_turns_with_every_spinner_tick() {
    // A spinner from 1000 to 2000 ms, then a circle at 5000 ms on (300, 300).
    let text = "osu file format v14\n\n[Difficulty]\nCircleSize:5\nOverallDifficulty:0\n\
                ApproachRate:0\n\n[TimingPoints]\n0,500,4,2,0,100,1,0\n\n[HitObjects]\n\
                256,192,1000,12,0,2000\n300,300,5000,1,0\n";
    let map = Beatmap::from_file(decode_str(text).unwrap().beatmap).unwrap();
    let tr = mods(&["TR"]);
    let b = Vec2::new(300.0, 300.0);
    let circle_at =
        |theta: f32, time: f64| ObjectMotion::Transform.position(&timing(5000.0), theta, b, time);
    let play = |press: Vec2| {
        let mut frames = vec![frame(0.0, 256.0, -500.0, NONE); 2];
        // An eighth of a turn every 50 ms around the spinner's centre, held.
        const D: f32 = std::f32::consts::FRAC_1_SQRT_2;
        const EIGHTHS: [(f32, f32); 8] = [
            (1.0, 0.0),
            (D, D),
            (0.0, 1.0),
            (-D, D),
            (-1.0, 0.0),
            (-D, -D),
            (0.0, -1.0),
            (D, -D),
        ];
        for (k, time) in (1000..=2000).step_by(50).enumerate() {
            let (x, y) = EIGHTHS[k % 8];
            frames.push(frame(
                f64::from(time),
                256.0 + 60.0 * x,
                192.0 + 60.0 * y,
                LEFT,
            ));
        }
        frames.push(frame(2010.0, 256.0, 192.0, NONE));
        frames.push(frame(4850.0, press.x, press.y, LEFT));
        frames.push(frame(4851.0, press.x, press.y, NONE));
        let mut sim = Simulator::new(&map, ReplayInput::new(frames), OsuRules::new(&map, &tr));
        sim.run();
        let events = sim.log().events();
        let ticks = events.iter().filter(|j| j.object.nested.is_some()).count();
        let circle = events
            .iter()
            .find(|j| j.object.index == 1)
            .map(|j| j.result.is_hit());
        (ticks, circle)
    };
    let (ticks, _) = play(Vec2::ZERO);
    assert!(ticks > 0);
    // The spinner came alive, each tick turned the angle twice, the spinner was judged; the
    // circle then takes the angle as it comes alive.
    let mut theta = 0.4f32;
    for _ in 0..2 * ticks {
        theta += 0.4;
    }
    theta += 0.4;
    let (turned, short) = (circle_at(theta, 4849.0), circle_at(0.8, 4849.0));
    let press = turned + unit(turned - short) * 31.0;
    assert!((press - short).length() > RADIUS + 1.0, "{ticks} ticks");
    assert_eq!(play(press), (ticks, Some(true)));
}

#[test]
fn magnetised_draws_circles_to_a_resting_cursor() {
    // The cursor rests 100 osu!pixels right of the first circle from the start: Magnetised
    // at full strength halves the way every 40 ms, so the circle is under the cursor long
    // before it can be hit.
    let map = circles();
    let mut mg = Mod::from_acronym("MG");
    assert!(mg.set_setting(
        "attraction_strength",
        &slam_formats::osr::SettingValue::Float(1.0)
    ));
    let mg = ModSet::new(vec![mg]).unwrap();
    let cursor = Vec2::new(200.0, 100.0);
    let play = |mods: &ModSet| {
        let mut frames = vec![frame(0.0, cursor.x, cursor.y, NONE); 2];
        frames.push(frame(850.0, cursor.x, cursor.y, LEFT));
        frames.push(frame(851.0, cursor.x, cursor.y, NONE));
        let mut sim = Simulator::new(&map, ReplayInput::new(frames), OsuRules::new(&map, mods));
        sim.run();
        sim.log()
            .events()
            .iter()
            .find(|j| j.object.index == 0)
            .map(|j| j.result.is_hit())
    };
    assert_eq!(play(&mg), Some(true));
    assert_eq!(play(&ModSet::default()), Some(false));
}

#[test]
fn repel_pushes_circles_away_from_the_cursor() {
    // The cursor rests on the first circle's edge: Repel pushes it off before the press.
    let map = circles();
    let rp = mods(&["RP"]);
    let cursor = Vec2::new(125.0, 100.0);
    let mut frames = vec![frame(0.0, cursor.x, cursor.y, NONE); 2];
    frames.push(frame(990.0, cursor.x, cursor.y, LEFT));
    frames.push(frame(991.0, cursor.x, cursor.y, NONE));
    let run = |mods: &ModSet| {
        let mut sim = Simulator::new(
            &map,
            ReplayInput::new(frames.clone()),
            OsuRules::new(&map, mods),
        );
        sim.run();
        sim.log()
            .events()
            .iter()
            .find(|j| j.object.index == 0)
            .map(|j| j.result.is_hit())
    };
    assert_eq!(run(&ModSet::default()), Some(true));
    assert_eq!(run(&rp), Some(false));
}

#[test]
fn freeze_frame_brings_a_combo_in_at_once_and_spinners_keep_their_preempt() {
    // A combo of two circles, a spinner without a new combo, then a circle, which a spinner
    // always starts a new combo for.
    let text = "osu file format v14\n\n[Difficulty]\nCircleSize:5\nOverallDifficulty:0\n\
                ApproachRate:9\n\n[TimingPoints]\n0,500,4,2,0,100,1,0\n\n[HitObjects]\n\
                100,100,1000,5,0\n200,100,1500,1,0\n256,192,2000,8,0,2500\n300,300,3000,1,0\n";
    let file = decode_str(text).unwrap().beatmap;
    let mut fr = vec![Mod::from_acronym("FR")];
    let map = Beatmap::from_file_with_mods(file, &mut fr).unwrap();
    let preempts: Vec<f64> = map
        .hit_objects
        .iter()
        .map(|o| o.defaults.time_preempt)
        .collect();
    // AR 9: 600 ms, plus the time since the combo's start for all but the spinner.
    assert_eq!(preempts, [600.0, 1100.0, 600.0, 600.0]);
    // Every circle is hit on time, the one after the spinner too.
    let mut frames = vec![frame(0.0, 256.0, -500.0, NONE); 2];
    for (time, x, y) in [
        (1000.0, 100.0, 100.0),
        (1500.0, 200.0, 100.0),
        (3000.0, 300.0, 300.0),
    ] {
        frames.push(frame(time, x, y, LEFT));
        frames.push(frame(time + 1.0, x, y, NONE));
    }
    let mods = ModSet::new(fr).unwrap();
    let mut sim = Simulator::new(&map, ReplayInput::new(frames), OsuRules::new(&map, &mods));
    sim.run();
    let hits: Vec<(u32, bool)> = sim
        .log()
        .events()
        .iter()
        .filter(|j| j.object.nested.is_none() && j.object.index != 2)
        .map(|j| (j.object.index, j.result.is_hit()))
        .collect();
    assert_eq!(hits, [(0, true), (1, true), (3, true)]);
}

#[test]
fn freeze_frame_lengthens_a_slider_head_tail_and_first_three_repeats_but_not_ticks() {
    // A circle starts the combo at 1000 ms; a 100 osu!pixel slider at 1500 ms runs six spans
    // with a tick in each.
    let text = "osu file format v14\n\n[Difficulty]\nCircleSize:5\nOverallDifficulty:0\n\
                ApproachRate:9\nSliderTickRate:2\n\n[TimingPoints]\n0,500,4,2,0,100,1,0\n\n\
                [HitObjects]\n100,100,1000,5,0\n200,200,1500,2,0,L|300:200,6,100\n";
    let read = |fr: bool| {
        let file = decode_str(text).unwrap().beatmap;
        let mut mods = if fr {
            vec![Mod::from_acronym("FR")]
        } else {
            vec![]
        };
        let map = Beatmap::from_file_with_mods(file, &mut mods).unwrap();
        let slider = map.hit_objects[1].clone();
        let slam_osu::objects::OsuHitObjectKind::Slider(s) = &slider.kind else {
            panic!("not a slider");
        };
        let nested: Vec<_> = s
            .nested
            .iter()
            .map(|n| (n.kind, n.start_time, n.defaults.time_preempt))
            .collect();
        (slider.defaults.time_preempt, nested)
    };
    let (plain, plain_nested) = read(false);
    let (frozen, frozen_nested) = read(true);
    assert_eq!(frozen - plain, 500.0);
    let mut repeats = 0;
    let mut ticks = 0;
    for ((kind, start, before), (_, _, after)) in plain_nested.iter().zip(&frozen_nested) {
        let lengthened = match kind {
            slam_osu::objects::NestedKind::Tick { .. } => {
                ticks += 1;
                false
            }
            slam_osu::objects::NestedKind::Repeat { .. } => {
                repeats += 1;
                repeats <= 3
            }
            _ => true,
        };
        let expected = if lengthened { start - 1000.0 } else { 0.0 };
        assert!(
            (after - before - expected).abs() < 1e-9,
            "{kind:?} at {start}"
        );
    }
    assert_eq!((repeats, ticks), (5, 6));
}

#[test]
fn depth_moves_and_scales_the_hit_area_with_the_drawable() {
    // AR 0: at 900 ms the first circle is 5.6 units deep, 0.973 of its size and drawn
    // towards the playfield's centre, at about (104.2, 102.5).
    let map = circles();
    let dp = mods(&["DP"]);
    let left = Vec2::new(100.0 - 31.0, 100.0);
    // 31 osu!pixels left of its position: inside the circle, outside the far smaller one.
    assert!(hits(&map, &ModSet::default(), &[(900.0, left)])[0]);
    assert!(!hits(&map, &dp, &[(900.0, left)])[0]);
    let drawn = Vec2::new(104.2 + 25.0, 102.5);
    assert!(hits(&map, &dp, &[(900.0, drawn)])[0]);
}

#[test]
fn depth_scales_a_slider_follow_area_about_its_head() {
    // A slider in the top left, 300 osu!pixels long with three repeats: late in it Depth has
    // it at over 1.4 times its size about its head, which stands as much farther out.
    let text = "osu file format v14\n\n[Difficulty]\nCircleSize:5\nOverallDifficulty:0\n\
                ApproachRate:0\n\n[TimingPoints]\n0,500,4,2,0,100,1,0\n\n[HitObjects]\n\
                10,10,1000,2,0,L|310:10,4,300\n";
    let map = Beatmap::from_file(decode_str(text).unwrap().beatmap).unwrap();
    let dp = mods(&["DP"]);
    let depth = slam_osu::object_depth::ObjectDepth::for_mods(&dp).unwrap();
    let object = &map.hit_objects[0];
    let slam_osu::objects::OsuHitObjectKind::Slider(slider) = &object.kind else {
        panic!("not a slider");
    };
    let duration = object.end_time() - object.start_time;
    let start = object.stacked_position();
    // Where the ball is in the slider at `time`, at no depth.
    let ball = |time: f64| {
        let progress = ((time - object.start_time) / duration).clamp(0.0, 1.0);
        slider.curve_position_at(progress)
    };
    let play = |drawn: bool| {
        let mut frames = vec![frame(0.0, start.x, start.y, NONE)];
        let mut time = object.start_time;
        while time <= object.end_time() + 20.0 {
            let local = ball(time);
            let p = if drawn {
                let pose = depth.pose(
                    start,
                    object.start_time,
                    object.defaults.time_preempt,
                    Some(duration),
                    time,
                );
                pose.position + local * pose.scale
            } else {
                start + local
            };
            frames.push(frame(time, p.x, p.y, LEFT));
            time += 5.0;
        }
        let mut sim = Simulator::new(&map, ReplayInput::new(frames), OsuRules::new(&map, &dp));
        sim.run();
        sim.log()
            .events()
            .iter()
            .filter(|j| j.object.nested.is_some())
            .filter(|j| !j.result.is_hit())
            .count()
    };
    assert_eq!(play(true), 0);
    assert!(play(false) > 0);
}
