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
fn it_opens_stands_and_closes_on_the_next_object() {
    assert_eq!(at(1_000.0).alpha, 0.0);
    let standing = at(5_000.0);
    assert_eq!(
        (
            standing.alpha,
            standing.text,
            standing.radius,
            standing.closing
        ),
        (1.0, 1.0, 1.0, 0.0)
    );
    // The texts are gone while the ring is still on its way.
    let closing = at(10_650.0);
    assert!(closing.closing > 0.3 && closing.closing < 1.0);
    assert!(closing.text < closing.alpha && closing.radius < 1.0);
    let last = at(10_999.9);
    assert!(last.closing > 0.99 && last.alpha < 0.01);
    assert!((last.radius - CLOSED).abs() < 0.01);
}

#[test]
fn the_shortest_break_opens_and_closes() {
    // A 650 ms break: its period is as long as the fade.
    let p = Period {
        start: 0.0,
        end: BREAK_FADE_DURATION,
    };
    let mut last = 0.0;
    for ms in 0..650 {
        let pose = BreakPose::of(p, f64::from(ms)).unwrap();
        assert!((0.0..=1.0).contains(&pose.alpha) && pose.radius > 0.0);
        assert!(pose.closing >= last);
        last = pose.closing;
    }
    assert!(last > 0.95);
}
