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
fn the_line_runs_from_full_to_empty() {
    assert_eq!(at(1_000.0).left, 1.0);
    let middle = (period().start + period().end) / 2.0;
    assert!((at(middle).left - 0.5).abs() < 1e-6);
    assert_eq!(at(period().end).left, 0.0);
}

#[test]
fn it_grows_stands_and_draws_together() {
    let first = at(1_000.0);
    assert_eq!(
        (first.alpha, first.grown, first.texts),
        (0.0, 0.0, [0.0; 2])
    );
    // The seconds come before the stats.
    let coming = at(1_400.0);
    assert!(coming.texts[0] > coming.texts[1]);
    assert!(coming.grown > 0.0 && coming.grown < 1.0);
    let standing = at(5_000.0);
    assert_eq!(
        (standing.alpha, standing.grown, standing.texts),
        (1.0, 1.0, [1.0; 2])
    );
    assert_eq!(standing.scale, 1.0);
    let last = at(10_999.9);
    assert!(last.alpha < 0.01 && last.scale < 0.75);
}

#[test]
fn every_second_beats_once() {
    // The break ends at 11 000: the number changes on whole seconds before it.
    assert_eq!((at(5_000.0).seconds, at(5_000.0).beat()), (6, 1.0));
    assert!(at(5_100.0).beat() < at(5_020.0).beat());
    assert_eq!(at(5_500.0).beat(), 0.0);
    assert_eq!(at(5_999.0).seconds, 6);
    assert_eq!((at(6_000.0).seconds, at(6_000.0).beat()), (5, 1.0));
    // Without motion nothing beats.
    assert_eq!(at(6_000.0).still().beat(), 0.0);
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

/// What the view draws at `time`: the shapes' left and right ends.
fn drawn(view: &mut BreakCountdownView, time: f64, misses: u32) -> (usize, f32, f32) {
    let state = ServiceState {
        break_period: Some(period()),
        break_display: BreakDisplay::Slam,
        ..ServiceState::default()
    };
    let stats = BreakStats {
        accuracy: 0.98,
        combo: 214,
        misses,
    };
    view.update(1920.0, 1080.0, &state, time, stats);
    let white = AtlasRegion {
        texture: slam_render::textures::TextureId(1),
        origin: slam_render::Origin { x: 0, y: 0 },
        size: slam_render::Extent {
            width: 4,
            height: 4,
        },
        uv: slam_render::atlas::UvRect::FULL,
    };
    let mut batch = ShapeBatch::with_capacity(MAX_BREAK_SHAPES);
    view.push_shapes(&mut batch, &state, time, white, Default::default(), true);
    let xs = || batch.vertices()[4..].iter().map(|v| v.position[0]);
    (
        batch.len(),
        xs().fold(f32::MAX, f32::min),
        xs().fold(f32::MIN, f32::max),
    )
}

#[test]
fn the_line_shortens_evenly_to_the_middle_and_the_misses_show_when_there_are_any() {
    let mut view = BreakCountdownView::new(Arc::new(FontRegistry::with_builtin()));
    let (_, left, right) = drawn(&mut view, 3_000.0, 0);
    assert!((left + right - 1920.0).abs() < 1.0, "{left} {right}");
    let (none, later_left, later_right) = drawn(&mut view, 9_000.0, 0);
    assert!(later_left > left + 200.0 && later_right < right - 200.0);
    let (some, ..) = drawn(&mut view, 9_000.0, 2);
    assert_eq!(some, none + 1, "a dot before the misses");
    assert!(some <= MAX_BREAK_SHAPES);
}
