//! Slider judgement under the stable profile (ADR-0150) through the replay simulator: parts in
//! whole milliseconds, the follow radius with hysteresis, the head's key, the end check 36 ms
//! before the end (not before the middle) and the result by the fraction of parts hit.

use slam_formats::osu::{Vec2, decode_str};
use slam_osu::judgement::{HitResult, Judgement};
use slam_osu::objects::{NestedKind, OsuHitObjectKind};
use slam_osu::replay::{Actions, InputFrame, ReplayInput, Simulator};
use slam_osu::rules::OsuRules;
use slam_osu::{Beatmap, ModSet, RulesProfile};

use HitResult::{Great, IgnoreMiss, LargeTickHit, LargeTickMiss, Meh, Miss, Ok, SliderTailHit};

const NONE: Actions = Actions::NONE;
const LEFT: Actions = Actions::LEFT;
const RIGHT: Actions = Actions::RIGHT;

/// What a judgement is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Slider,
    Head,
    Tick,
    Repeat,
    Tail,
}

/// A beatmap of one slider from (100, 100) going right, with `difficulty` lines added. With a
/// slider multiplier of 1 and a beat of 1000 ms, it moves 0.1 px/ms.
fn beatmap(difficulty: &str, slider: &str) -> Beatmap {
    let text = format!(
        "osu file format v14\n\n[Difficulty]\nCircleSize:5\nOverallDifficulty:0\n\
         ApproachRate:5\nSliderMultiplier:1\n{difficulty}\n\n[TimingPoints]\n0,1000,4,2,0,100,1,0\n\n\
         [HitObjects]\n{slider}\n"
    );
    Beatmap::from_file(decode_str(&text).unwrap().beatmap).unwrap()
}

/// The slider from 1000 to 4000 over 300 px, with ticks at 2000 and 3000.
fn long_slider() -> Beatmap {
    beatmap("", "100,100,1000,2,0,L|400:100,1,300")
}

fn radius(map: &Beatmap) -> f32 {
    map.hit_objects[0].defaults.radius() as f32
}

/// The ball of the (straight, single-span) slider at `time`.
fn ball(map: &Beatmap, time: f64) -> Vec2 {
    let o = &map.hit_objects[0];
    let OsuHitObjectKind::Slider(s) = &o.kind else {
        panic!("not a slider");
    };
    let progress = ((time - o.start_time) / s.duration(o.start_time)).clamp(0.0, 1.0);
    o.stacked_position() + s.curve_position_at(progress)
}

/// Frames every 5 ms from `from` to `to` (and at `extra` times), at `offset` from the ball,
/// with the actions `actions` gives.
fn follow(
    map: &Beatmap,
    from: f64,
    to: f64,
    extra: &[f64],
    offset: impl Fn(f64) -> Vec2,
    actions: impl Fn(f64) -> Actions,
) -> Vec<InputFrame> {
    let mut times: Vec<f64> = (0..)
        .map(|k| from + 5.0 * f64::from(k))
        .take_while(|&t| t <= to)
        .chain(extra.iter().copied())
        .collect();
    times.sort_by(f64::total_cmp);
    times.dedup();
    times
        .into_iter()
        .map(|time| InputFrame {
            time,
            position: ball(map, time) + offset(time),
            actions: actions(time),
        })
        .collect()
}

fn on_ball(_: f64) -> Vec2 {
    Vec2::new(0.0, 0.0)
}

/// Plays `frames` under the stable profile: the judgements and the max combo.
fn play(map: &Beatmap, frames: Vec<InputFrame>) -> (Vec<Judgement>, u32) {
    let rules = OsuRules::for_profile(map, &ModSet::default(), RulesProfile::Stable);
    let mut sim = Simulator::new(map, ReplayInput::new(frames), rules);
    sim.run();
    assert!(sim.is_finished());
    let log = sim.log();
    (log.events().to_vec(), log.statistics().max_combo)
}

fn part(map: &Beatmap, j: &Judgement) -> Part {
    let OsuHitObjectKind::Slider(s) = &map.hit_objects[0].kind else {
        panic!("not a slider");
    };
    match j.object.nested {
        None => Part::Slider,
        Some(k) => match s.nested[k as usize].kind {
            NestedKind::Head => Part::Head,
            NestedKind::Tick { .. } => Part::Tick,
            NestedKind::Repeat { .. } => Part::Repeat,
            NestedKind::Tail { .. } => Part::Tail,
        },
    }
}

/// `(part, result)` of each judgement, in order.
fn parts(map: &Beatmap, judgements: &[Judgement]) -> Vec<(Part, HitResult)> {
    judgements
        .iter()
        .map(|j| (part(map, j), j.result))
        .collect()
}

/// Holding the left button on the ball from the head to `release`.
fn hold_until(release: f64) -> impl Fn(f64) -> Actions {
    move |t| {
        if (1000.0..release).contains(&t) {
            LEFT
        } else {
            NONE
        }
    }
}

#[test]
fn held_to_the_end_hits_every_part_and_the_result_keeps_the_combo() {
    let map = long_slider();
    let (judgements, max_combo) = play(
        &map,
        follow(&map, 900.0, 4100.0, &[], on_ball, hold_until(4100.0)),
    );
    assert_eq!(
        parts(&map, &judgements),
        [
            (Part::Head, LargeTickHit),
            (Part::Tick, LargeTickHit),
            (Part::Tick, LargeTickHit),
            (Part::Tail, SliderTailHit),
            (Part::Slider, Great),
        ]
    );
    // Head, two ticks and the end: the result itself adds nothing.
    assert_eq!(max_combo, 4);
    let slider = judgements.last().unwrap();
    assert!(slider.keeps_combo);
    assert_eq!(slider.max_result, Great);
    assert_eq!(slider.time, 4000.0);
    // Ticks are judged at their whole millisecond.
    assert_eq!(judgements[1].time, 2000.0);
}

#[test]
fn the_end_is_checked_36_ms_before_the_end() {
    let map = long_slider();
    // 3964 is 36 ms before the end at 4000.
    for (release, end, result, max_combo) in [
        (3965.0, SliderTailHit, Great, 4),
        (3964.0, IgnoreMiss, Ok, 3),
    ] {
        // Frames at the check and at the release, so that no intermediate update decides.
        let (judgements, combo) = play(
            &map,
            follow(
                &map,
                900.0,
                4100.0,
                &[3964.0, release],
                on_ball,
                hold_until(release),
            ),
        );
        let parts = parts(&map, &judgements);
        assert_eq!(parts[3], (Part::Tail, end), "release at {release}");
        assert_eq!(parts[4], (Part::Slider, result), "release at {release}");
        // A missed end does not break the combo.
        assert_eq!(combo, max_combo, "release at {release}");
        // The end is judged when it is checked, hit or missed (its health comes then); the
        // slider's own result at its end.
        assert_eq!(judgements[3].time, 3964.0, "release at {release}");
        assert_eq!(judgements[4].time, 4000.0, "release at {release}");
    }
}

#[test]
fn the_end_is_not_checked_before_the_middle() {
    // 50 ms long: 36 ms before the end would be before the middle at 1025.
    let map = beatmap("", "100,100,1000,2,0,L|105:100,1,5");
    for (release, end) in [(1025.0, IgnoreMiss), (1026.0, SliderTailHit)] {
        let (judgements, _) = play(
            &map,
            follow(
                &map,
                900.0,
                1100.0,
                &[1025.0, release],
                on_ball,
                hold_until(release),
            ),
        );
        let parts = parts(&map, &judgements);
        assert_eq!(parts[1], (Part::Tail, end), "release at {release}");
        assert_eq!(judgements[1].time, 1025.0, "release at {release}");
    }
}

#[test]
fn the_end_waits_for_repeats_due_after_its_check() {
    // Three 20 ms spans: the check at 1030 (the middle), repeats at 1020 and 1040. The end is
    // the last point and comes with the second repeat.
    let map = beatmap("", "100,100,1000,2,0,L|102:100,3,2");
    let (judgements, _) = play(
        &map,
        follow(&map, 900.0, 1100.0, &[1030.0], on_ball, hold_until(1100.0)),
    );
    assert_eq!(
        parts(&map, &judgements),
        [
            (Part::Head, LargeTickHit),
            (Part::Repeat, LargeTickHit),
            (Part::Repeat, LargeTickHit),
            (Part::Tail, SliderTailHit),
            (Part::Slider, Great),
        ]
    );
    assert_eq!(judgements[2].time, 1040.0);
    assert_eq!(judgements[3].time, 1040.0);
}

#[test]
fn the_follow_radius_grows_only_while_tracking() {
    let map = long_slider();
    let r = radius(&map);
    // Tracking from the head, the cursor may drift to 1.5 radii and keep the ticks.
    let drift = |t: f64| Vec2::new(0.0, if t >= 1500.0 { 1.5 * r } else { 0.0 });
    let (judgements, _) = play(
        &map,
        follow(&map, 900.0, 4100.0, &[], drift, hold_until(4100.0)),
    );
    assert_eq!(parts(&map, &judgements)[1], (Part::Tick, LargeTickHit));

    // Once the cursor has left (3 radii away), 1.5 radii is outside again.
    let left = |t: f64| {
        let dy = match t {
            t if t < 1500.0 => 0.0,
            t if t < 1600.0 => 3.0 * r,
            _ => 1.5 * r,
        };
        Vec2::new(0.0, dy)
    };
    let (judgements, _) = play(
        &map,
        follow(&map, 900.0, 4100.0, &[], left, hold_until(4100.0)),
    );
    assert_eq!(parts(&map, &judgements)[1], (Part::Tick, LargeTickMiss));
}

#[test]
fn only_the_heads_key_tracks_until_the_other_key_is_released() {
    let map = long_slider();
    // Right held from before the slider (pressed far from it), left presses the head and is
    // released at 1500: right never was up, so it does not track.
    let right_held = |t: f64| {
        let mut a = if t >= 500.0 { RIGHT } else { NONE };
        if (1000.0..1500.0).contains(&t) {
            a = a | LEFT;
        }
        a
    };
    let far = |t: f64| {
        if t < 900.0 {
            Vec2::new(300.0, 200.0)
        } else {
            Vec2::new(0.0, 0.0)
        }
    };
    let (judgements, _) = play(&map, follow(&map, 400.0, 4100.0, &[], far, right_held));
    let first = parts(&map, &judgements);
    assert_eq!(first[0], (Part::Head, LargeTickHit));
    assert_eq!(first[1], (Part::Tick, LargeTickMiss));

    // With right released once after the head, any key tracks from then on.
    let right_again = |t: f64| {
        let mut a = if t >= 500.0 && !(1200.0..1300.0).contains(&t) {
            RIGHT
        } else {
            NONE
        };
        if (1000.0..1500.0).contains(&t) {
            a = a | LEFT;
        }
        a
    };
    let (judgements, _) = play(&map, follow(&map, 400.0, 4100.0, &[], far, right_again));
    assert_eq!(parts(&map, &judgements)[1], (Part::Tick, LargeTickHit));
}

#[test]
fn ticks_do_not_wait_for_the_head() {
    // Eight ticks a beat: the first at 1125, before the head's 50 window ends at 1200.
    let map = beatmap("SliderTickRate:8", "100,100,1000,2,0,L|400:100,1,300");
    // Left is pressed away from the head, then the cursor follows the ball.
    let away = |t: f64| {
        if t < 1100.0 {
            Vec2::new(0.0, 200.0)
        } else {
            Vec2::new(0.0, 0.0)
        }
    };
    let held = |t: f64| if t >= 990.0 { LEFT } else { NONE };
    let (judgements, _) = play(&map, follow(&map, 900.0, 4100.0, &[], away, held));
    let parts = parts(&map, &judgements);
    assert_eq!(parts[0], (Part::Tick, LargeTickHit));
    assert_eq!(judgements[0].time, 1125.0);
    assert_eq!(parts[1], (Part::Head, LargeTickMiss));
}

#[test]
fn the_result_is_the_fraction_of_parts_hit() {
    let map = long_slider();
    // Releasing after the head: 1 of 4 parts.
    let (judgements, _) = play(
        &map,
        follow(&map, 900.0, 4100.0, &[], on_ball, hold_until(1500.0)),
    );
    assert_eq!(parts(&map, &judgements).last(), Some(&(Part::Slider, Meh)));

    // Releasing after the first tick: 2 of 4.
    let (judgements, _) = play(
        &map,
        follow(&map, 900.0, 4100.0, &[], on_ball, hold_until(2500.0)),
    );
    assert_eq!(parts(&map, &judgements).last(), Some(&(Part::Slider, Ok)));

    // No input at all: the head is missed by time and nothing is hit.
    let (judgements, max_combo) = play(&map, follow(&map, 900.0, 4100.0, &[], on_ball, |_| NONE));
    assert_eq!(parts(&map, &judgements).last(), Some(&(Part::Slider, Miss)));
    assert_eq!(max_combo, 0);
}

#[test]
fn repeats_are_parts() {
    // Two spans: a repeat at 2000, the end at 3000.
    let map = beatmap("", "100,100,1000,2,0,L|200:100,2,100");
    let (judgements, _) = play(
        &map,
        follow(
            &map,
            900.0,
            3100.0,
            &[],
            |_| Vec2::new(0.0, 0.0),
            hold_until(3100.0),
        ),
    );
    let parts = parts(&map, &judgements);
    assert!(parts.contains(&(Part::Repeat, LargeTickHit)), "{parts:?}");
    assert_eq!(parts.last(), Some(&(Part::Slider, Great)));
}

#[test]
fn the_head_can_be_hit_with_the_right_key_while_left_is_held() {
    let map = long_slider();
    // Left held from before the slider; right presses the head and is released at 1500.
    // Left was never up, so only right tracks: the first tick misses.
    let keys = |t: f64| {
        let mut a = if t >= 500.0 { LEFT } else { NONE };
        if (1000.0..1500.0).contains(&t) {
            a = a | RIGHT;
        }
        a
    };
    let far = |t: f64| {
        if t < 900.0 {
            Vec2::new(300.0, 200.0)
        } else {
            Vec2::new(0.0, 0.0)
        }
    };
    let (judgements, _) = play(&map, follow(&map, 400.0, 4100.0, &[], far, keys));
    let parts = parts(&map, &judgements);
    assert_eq!(parts[0], (Part::Head, LargeTickHit));
    assert_eq!(parts[1], (Part::Tick, LargeTickMiss));
}

#[test]
fn a_head_missed_by_time_takes_the_key_held_then() {
    let map = long_slider();
    // Right pressed at 900 and left at 950, away from the head, both held; the cursor joins
    // the ball at 1100. The head is missed at 1201 with left, the last key pressed, held: left
    // becomes its key, and as right is held, only left tracks. Left is released at 1500.
    let away = |t: f64| {
        if t < 1100.0 {
            Vec2::new(0.0, 200.0)
        } else {
            Vec2::new(0.0, 0.0)
        }
    };
    let keys = |t: f64| {
        let mut a = if t >= 900.0 { RIGHT } else { NONE };
        if (950.0..1500.0).contains(&t) {
            a = a | LEFT;
        }
        a
    };
    let (judgements, _) = play(&map, follow(&map, 850.0, 4100.0, &[], away, keys));
    let first = parts(&map, &judgements);
    assert_eq!(first[0], (Part::Head, LargeTickMiss));
    assert_eq!(first[1], (Part::Tick, LargeTickMiss));

    // Right up for a moment after the miss: any key tracks from then on.
    let keys = |t: f64| {
        let mut a = if t >= 900.0 && !(1250.0..1260.0).contains(&t) {
            RIGHT
        } else {
            NONE
        };
        if (950.0..1500.0).contains(&t) {
            a = a | LEFT;
        }
        a
    };
    let (judgements, _) = play(&map, follow(&map, 850.0, 4100.0, &[], away, keys));
    assert_eq!(parts(&map, &judgements)[1], (Part::Tick, LargeTickHit));
}

#[test]
fn a_press_between_the_check_and_the_end_hits_the_head_after_the_end() {
    // 50 ms long: the end is checked (and missed, nothing held) at 1025; the head is still in
    // its window and is hit at 1030, before the slider's end at 1050.
    let map = beatmap("", "100,100,1000,2,0,L|105:100,1,5");
    let keys = |t: f64| if t >= 1030.0 { LEFT } else { NONE };
    let (judgements, max_combo) = play(&map, follow(&map, 900.0, 1100.0, &[1030.0], on_ball, keys));
    assert_eq!(
        parts(&map, &judgements),
        [
            (Part::Tail, IgnoreMiss),
            (Part::Head, LargeTickHit),
            (Part::Slider, Ok),
        ]
    );
    assert_eq!(judgements[0].time, 1025.0);
    assert_eq!(max_combo, 1);
}

#[test]
fn a_press_after_the_end_of_a_short_slider_misses_its_head() {
    // 50 ms long, shorter than the 50 window (200 ms at OD 0): a press at 1060 is within the
    // window but after the end, which stable reaches first. The end is judged at its check
    // (1025), before the head is missed at the end.
    let map = beatmap("", "100,100,1000,2,0,L|105:100,1,5");
    let keys = |t: f64| if t >= 1060.0 { LEFT } else { NONE };
    let (judgements, _) = play(&map, follow(&map, 900.0, 1100.0, &[1060.0], on_ball, keys));
    assert_eq!(
        parts(&map, &judgements),
        [
            (Part::Tail, IgnoreMiss),
            (Part::Head, LargeTickMiss),
            (Part::Slider, Miss),
        ]
    );
}
