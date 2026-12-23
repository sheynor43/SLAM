use super::*;

/// The period of a break from 1000 to 11 000: its end 325 ms early.
fn period() -> Period {
    Period {
        start: 1_000.0,
        end: 11_000.0 - BREAK_FADE_DURATION,
    }
}

fn at(time: f64) -> BreakPose {
    BreakPose::of(period(), time).unwrap()
}

#[test]
fn nothing_shows_outside_the_break() {
    assert_eq!(BreakPose::of(period(), 999.0), None);
    assert_eq!(BreakPose::of(period(), 11_000.0), None);
}

#[test]
fn the_seconds_count_down_to_the_break_end() {
    for (time, seconds) in [
        (1_000.0, 10),
        (2_000.0, 9),
        (2_001.0, 9),
        (9_999.0, 2),
        (10_999.0, 1),
    ] {
        assert_eq!(at(time).seconds, seconds, "{time}");
    }
}

#[test]
fn the_ring_runs_from_full_to_empty() {
    assert_eq!(at(1_000.0).left, 1.0);
    let middle = (period().start + period().end) / 2.0;
    assert!((at(middle).left - 0.5).abs() < 1e-6);
    assert_eq!(at(period().end).left, 0.0);
}

#[test]
fn it_draws_itself_stands_and_goes_where_it_is() {
    let first = at(1_000.0);
    assert_eq!(
        (first.alpha, first.sweep, first.plates),
        (0.0, 0.0, [0.0; 3])
    );
    // The plates come one after another.
    let coming = at(1_400.0);
    assert!(coming.plates[0] > coming.plates[1] && coming.plates[1] > coming.plates[2]);
    assert!(coming.sweep > 0.0 && coming.sweep < 1.0);
    let standing = at(5_000.0);
    assert_eq!(
        (standing.alpha, standing.sweep, standing.plates),
        (1.0, 1.0, [1.0; 3])
    );
    assert!((standing.scale - 1.0).abs() < 1e-6);
    let last = at(10_999.9);
    assert!(last.alpha < 0.01 && last.scale > 1.0 && last.scale < 1.1);
}

#[test]
fn every_second_beats_once() {
    // The break ends at 11 000: the number changes on whole seconds before it.
    assert_eq!((at(5_000.0).seconds, at(5_000.0).pop()), (6, 1.0));
    assert!(at(5_100.0).pop() < at(5_020.0).pop());
    assert_eq!(at(5_400.0).pop(), 0.0);
    assert_eq!(at(5_999.0).seconds, 6);
    assert_eq!((at(6_000.0).seconds, at(6_000.0).pop()), (5, 1.0));
    // Without motion nothing beats.
    assert_eq!(at(6_000.0).still().pop(), 0.0);
}

#[test]
fn the_shortest_break_opens_and_goes() {
    // A 650 ms break: its period is as long as the fade.
    let p = Period {
        start: 0.0,
        end: BREAK_FADE_DURATION,
    };
    let mut most = 0.0_f32;
    for ms in 0..650 {
        let pose = BreakPose::of(p, f64::from(ms)).unwrap();
        assert!((0.0..=1.0).contains(&pose.alpha) && pose.scale > 0.0);
        most = most.max(pose.alpha);
    }
    assert_eq!(most, 1.0);
    assert!(BreakPose::of(p, 649.0).unwrap().alpha < 0.05);
}
