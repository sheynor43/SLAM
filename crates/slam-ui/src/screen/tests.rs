use super::*;
use crate::theme::Animations;

const MS: u64 = 1_000_000;

fn names(stack: &ScreenStack<&'static str>, now_ns: u64) -> Vec<(&'static str, Pose)> {
    stack
        .layers(now_ns)
        .into_iter()
        .flatten()
        .map(|(s, pose)| (*s, pose))
        .collect()
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn root_is_shown_at_rest() {
    let stack = ScreenStack::new("menu");
    assert_eq!(*stack.top(), "menu");
    assert_eq!(stack.depth(), 1);
    assert_eq!(names(&stack, 0), [("menu", Pose::SHOWN)]);
}

#[test]
fn push_covers_the_screen_below() {
    let mut stack = ScreenStack::new("menu");
    assert_eq!(
        stack.navigate(Nav::Push("select"), 1000 * MS),
        Navigated::Stay
    );
    assert_eq!(*stack.top(), "select");
    assert_eq!(stack.depth(), 2);

    let start = names(&stack, 1000 * MS);
    assert_eq!(start[0].0, "menu");
    assert_eq!(start[0].1, Pose::SHOWN);
    assert_eq!(start[1].0, "select");
    assert_eq!(start[1].1.opacity, 0.0);
    assert!(close(start[1].1.offset, SLIDE));

    let mid = names(&stack, 1100 * MS);
    let p = ease_out_cubic(0.5);
    assert!(close(mid[0].1.opacity, 1.0 - p));
    assert!(close(mid[0].1.offset, -SLIDE * p));
    assert!(close(mid[1].1.opacity, p));
    assert!(close(mid[1].1.offset, SLIDE * (1.0 - p)));

    assert!(stack.in_transition(1199 * MS));
    assert!(!stack.in_transition(1200 * MS));
    stack.tick(1200 * MS);
    assert_eq!(names(&stack, 1200 * MS), [("select", Pose::SHOWN)]);
    // The covered screen stays in the stack.
    assert_eq!(stack.depth(), 2);
}

#[test]
fn pop_returns_to_the_screen_below() {
    let mut stack = ScreenStack::new("menu");
    stack.navigate(Nav::Push("select"), 0);
    stack.tick(TRANSITION_NS);
    assert_eq!(stack.navigate(Nav::Pop, 1000 * MS), Navigated::Stay);
    assert_eq!(*stack.top(), "menu");
    assert_eq!(stack.depth(), 1);

    let start = names(&stack, 1000 * MS);
    assert_eq!(start[0].0, "menu");
    assert_eq!(start[0].1.opacity, 0.0);
    assert!(close(start[0].1.offset, -SLIDE));
    assert_eq!(start[1].0, "select");
    assert_eq!(start[1].1, Pose::SHOWN);

    let end = names(&stack, 1000 * MS + TRANSITION_NS);
    assert_eq!(end[0].1, Pose::SHOWN);
    assert_eq!(end[1].1.opacity, 0.0);
    assert!(close(end[1].1.offset, SLIDE));

    // The leaving screen is drawn until the tick after the transition, then dropped.
    stack.tick(1000 * MS + TRANSITION_NS - 1);
    assert_eq!(names(&stack, 1000 * MS + TRANSITION_NS - 1).len(), 2);
    stack.tick(1000 * MS + TRANSITION_NS);
    assert_eq!(
        names(&stack, 1000 * MS + TRANSITION_NS),
        [("menu", Pose::SHOWN)]
    );
}

#[test]
fn replace_swaps_the_top_screen() {
    let mut stack = ScreenStack::new("menu");
    stack.navigate(Nav::Push("select"), 0);
    stack.tick(TRANSITION_NS);
    stack.navigate(Nav::Replace("play"), 1000 * MS);
    assert_eq!(*stack.top(), "play");
    assert_eq!(stack.depth(), 2);
    let layers = names(&stack, 1000 * MS);
    assert_eq!(layers[0].0, "select");
    assert_eq!(layers[1].0, "play");
    stack.tick(1000 * MS + TRANSITION_NS);
    assert_eq!(
        names(&stack, 1000 * MS + TRANSITION_NS),
        [("play", Pose::SHOWN)]
    );
    // Back goes past the replaced screen.
    stack.navigate(Nav::Pop, 2000 * MS);
    assert_eq!(*stack.top(), "menu");
}

#[test]
fn pop_at_the_root_and_exit_quit() {
    let mut stack = ScreenStack::new("menu");
    assert_eq!(stack.navigate(Nav::Pop, 0), Navigated::Exit);
    assert_eq!(stack.navigate(Nav::Exit, 0), Navigated::Exit);
    assert_eq!(*stack.top(), "menu");
    assert!(!stack.in_transition(0));
    stack.navigate(Nav::Push("select"), 0);
    assert_eq!(stack.navigate(Nav::Exit, 0), Navigated::Exit);
    assert_eq!(*stack.top(), "select");
}

#[test]
fn navigation_mid_transition_restarts_it() {
    let mut stack = ScreenStack::new("menu");
    stack.navigate(Nav::Push("select"), 0);
    // Back halfway through: the pushed screen leaves, the menu returns from rest.
    stack.navigate(Nav::Pop, 100 * MS);
    let layers = names(&stack, 100 * MS);
    assert_eq!(layers[0].0, "menu");
    assert_eq!(layers[0].1.opacity, 0.0);
    assert_eq!(layers[1].0, "select");
    assert_eq!(layers[1].1, Pose::SHOWN);
    assert!(stack.in_transition(100 * MS + TRANSITION_NS - 1));

    // A push during a pop drops the leaving screen at once.
    stack.navigate(Nav::Push("settings"), 150 * MS);
    let layers = names(&stack, 150 * MS);
    assert_eq!(layers[0].0, "menu");
    assert_eq!(layers[1].0, "settings");
    stack.tick(150 * MS + TRANSITION_NS);
    assert_eq!(stack.depth(), 2);
    assert_eq!(
        names(&stack, 150 * MS + TRANSITION_NS),
        [("settings", Pose::SHOWN)]
    );
}

#[test]
fn input_goes_to_the_top_screen_only() {
    let mut stack = ScreenStack::new(0_u32);
    stack.navigate(Nav::Push(10), 0);
    // During the transition the incoming screen already takes input.
    *stack.top_mut() += 1;
    stack.navigate(Nav::Pop, 50 * MS);
    // The leaving screen gets nothing more; the returning one does.
    *stack.top_mut() += 1;
    let layers: Vec<u32> = stack
        .layers(50 * MS)
        .into_iter()
        .flatten()
        .map(|(s, _)| *s)
        .collect();
    assert_eq!(layers, [1, 11]);
}

#[test]
fn push_past_the_maximum_depth_is_ignored() {
    let mut stack = ScreenStack::new(0_usize);
    for i in 1..MAX_DEPTH {
        stack.navigate(Nav::Push(i), 0);
    }
    assert_eq!(stack.depth(), MAX_DEPTH);
    assert_eq!(stack.navigate(Nav::Push(99), 0), Navigated::Full);
    assert_eq!(stack.depth(), MAX_DEPTH);
    assert_eq!(*stack.top(), MAX_DEPTH - 1);
}

#[test]
fn replace_at_the_root_shows_the_replaced_screen_below() {
    let mut stack = ScreenStack::new("menu");
    stack.navigate(Nav::Replace("intro"), 0);
    assert_eq!(stack.depth(), 1);
    let layers = names(&stack, 0);
    assert_eq!(layers[0].0, "menu");
    assert_eq!(layers[1].0, "intro");
}

#[test]
fn replace_mid_transition_drops_the_previous_leaving_screen() {
    let mut stack = ScreenStack::new("menu");
    stack.navigate(Nav::Replace("a"), 0);
    stack.navigate(Nav::Replace("b"), 50 * MS);
    assert_eq!(stack.depth(), 1);
    let layers = names(&stack, 50 * MS);
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[0].0, "a");
    assert_eq!(layers[1].0, "b");
}

#[test]
fn pop_mid_replace_shows_the_screen_below() {
    let mut stack = ScreenStack::new("menu");
    stack.navigate(Nav::Push("select"), 0);
    stack.tick(TRANSITION_NS);
    stack.navigate(Nav::Replace("play"), 1000 * MS);
    stack.navigate(Nav::Pop, 1050 * MS);
    assert_eq!(stack.depth(), 1);
    let layers = names(&stack, 1050 * MS);
    assert_eq!(layers[0].0, "menu");
    assert_eq!(layers[1].0, "play");
}

#[test]
fn push_mid_push_covers_the_previous_top() {
    let mut stack = ScreenStack::new("menu");
    stack.navigate(Nav::Push("select"), 0);
    stack.navigate(Nav::Push("settings"), 50 * MS);
    assert_eq!(stack.depth(), 3);
    let layers = names(&stack, 50 * MS);
    assert_eq!(layers[0].0, "select");
    assert_eq!(layers[0].1, Pose::SHOWN);
    assert_eq!(layers[1].0, "settings");
}

fn with(animations: Animations, length_ns: u64) -> ScreenStack<&'static str> {
    let mut stack = ScreenStack::new("menu");
    stack.set_animations(animations, length_ns);
    stack
}

#[test]
fn full_slides_and_never_scales() {
    let mut stack = with(Animations::Full, TRANSITION_NS);
    stack.navigate(Nav::Push("select"), 0);
    let start = names(&stack, 0);
    assert!(start[1].1.offset > 0.0);
    for t in [0, 50, 100, 150, 200] {
        for (_, pose) in names(&stack, t * MS) {
            assert_eq!(pose.scale, 1.0);
        }
    }
}

#[test]
fn reduced_only_fades() {
    let mut stack = with(Animations::Reduced, TRANSITION_NS);
    stack.navigate(Nav::Push("select"), 0);
    assert!(stack.in_transition(TRANSITION_NS - 1));
    for t in [0, 50, 100, 150] {
        for (_, pose) in names(&stack, t * MS) {
            assert_eq!(pose.offset, 0.0);
        }
    }
    let mid = names(&stack, 100 * MS);
    assert!(mid[1].1.opacity > 0.0 && mid[1].1.opacity < 1.0);
}

#[test]
fn off_is_instant_without_a_leaving_layer() {
    let mut stack = with(Animations::Off, TRANSITION_NS);
    stack.navigate(Nav::Push("select"), 0);
    assert!(!stack.in_transition(0));
    assert_eq!(names(&stack, 0), [("select", Pose::SHOWN)]);
    stack.navigate(Nav::Replace("play"), 10);
    assert_eq!(names(&stack, 10), [("play", Pose::SHOWN)]);
    stack.navigate(Nav::Pop, 20);
    assert_eq!(names(&stack, 20), [("menu", Pose::SHOWN)]);
}

#[test]
fn a_zero_length_is_instant_too() {
    let mut stack = with(Animations::Full, 0);
    stack.navigate(Nav::Push("select"), 0);
    assert_eq!(names(&stack, 0), [("select", Pose::SHOWN)]);
}

#[test]
fn a_transition_keeps_the_length_it_started_with() {
    let mut stack = with(Animations::Full, 2 * TRANSITION_NS);
    stack.navigate(Nav::Push("select"), 0);
    stack.set_animations(Animations::Full, TRANSITION_NS / 2);
    assert!(stack.in_transition(2 * TRANSITION_NS - 1));
    assert!(!stack.in_transition(2 * TRANSITION_NS));
    stack.tick(2 * TRANSITION_NS);
    stack.navigate(Nav::Pop, 10 * TRANSITION_NS);
    assert!(!stack.in_transition(10 * TRANSITION_NS + TRANSITION_NS / 2));
}

#[test]
fn a_choreographed_push_gives_stages_and_keeps_poses_at_rest() {
    let mut stack = ScreenStack::new("menu");
    stack.set_animations(Animations::Full, 200 * MS);
    stack.navigate_choreographed(Nav::Push("select"), 1000 * MS, 750 * MS);
    let mid = names(&stack, 1375 * MS);
    assert_eq!(mid[0].0, "menu");
    assert_eq!(mid[1].0, "select");
    for (_, pose) in &mid {
        assert_eq!((pose.opacity, pose.offset, pose.scale), (1.0, 0.0, 1.0));
    }
    assert_eq!(
        mid[0].1.stage,
        Stage::Leave {
            t: 0.5,
            back: false
        }
    );
    assert_eq!(
        mid[1].1.stage,
        Stage::Enter {
            t: 0.5,
            back: false
        }
    );
    // The storyboard's length, not the plain transition's, decides when it ends.
    assert!(stack.in_transition(1700 * MS));
    stack.tick(1750 * MS);
    assert_eq!(names(&stack, 1750 * MS), [("select", Pose::SHOWN)]);
}

#[test]
fn a_choreographed_pop_keeps_the_closing_screen_on_top() {
    let mut stack = ScreenStack::new("menu");
    stack.set_animations(Animations::Off, 0);
    stack.navigate(Nav::Push("select"), 0);
    stack.set_animations(Animations::Full, 200 * MS);
    stack.navigate_choreographed(Nav::Pop, 1000 * MS, 400 * MS);
    let mid = names(&stack, 1100 * MS);
    assert_eq!(mid[0].0, "menu");
    assert_eq!(
        mid[0].1.stage,
        Stage::Enter {
            t: 0.25,
            back: true
        }
    );
    assert_eq!(mid[1].0, "select");
    assert_eq!(
        mid[1].1.stage,
        Stage::Leave {
            t: 0.25,
            back: true
        }
    );
}

#[test]
fn reduced_animations_turn_a_storyboard_into_the_plain_fade() {
    let mut stack = ScreenStack::new("menu");
    stack.set_animations(Animations::Reduced, 200 * MS);
    stack.navigate_choreographed(Nav::Push("select"), 0, 750 * MS);
    let mid = names(&stack, 100 * MS);
    assert!(mid.iter().all(|(_, pose)| pose.stage == Stage::Rest));
    assert!(mid[1].1.opacity > 0.0 && mid[1].1.opacity < 1.0);
    assert_eq!(mid[1].1.offset, 0.0, "reduced only fades");
    assert!(!stack.in_transition(200 * MS), "the plain length");
}

#[test]
fn animations_off_make_a_storyboard_instant() {
    let mut stack = ScreenStack::new("menu");
    stack.set_animations(Animations::Off, 200 * MS);
    stack.navigate_choreographed(Nav::Push("select"), 0, 750 * MS);
    assert!(!stack.in_transition(0));
    assert_eq!(names(&stack, 0), [("select", Pose::SHOWN)]);
}

#[test]
fn stage_fade_and_storyboard_time() {
    assert_eq!(Stage::Rest.fade(), 1.0);
    assert_eq!(
        Stage::Enter {
            t: 0.25,
            back: false
        }
        .fade(),
        0.25
    );
    assert_eq!(
        Stage::Leave {
            t: 0.25,
            back: true
        }
        .fade(),
        0.75
    );
    assert_eq!(Stage::Rest.storyboard_ms(750.0), None);
    assert_eq!(
        Stage::Enter {
            t: 0.5,
            back: false
        }
        .storyboard_ms(750.0),
        Some(375.0)
    );
}

#[test]
fn a_storyboard_turned_back_halfway_goes_back_from_where_it_was() {
    let mut stack = ScreenStack::new("menu");
    stack.set_animations(Animations::Full, 200 * MS);
    stack.navigate_choreographed(Nav::Push("select"), 1000 * MS, 800 * MS);
    // A quarter in, back out: the way back starts three quarters done.
    stack.navigate_choreographed(Nav::Pop, 1200 * MS, 400 * MS);
    let now = names(&stack, 1200 * MS);
    assert_eq!(now[0].0, "menu");
    let Stage::Enter { t, back: true } = now[0].1.stage else {
        panic!("{:?}", now[0].1.stage);
    };
    assert!((t - 0.75).abs() < 1e-3, "{t}");
    // So it ends a quarter of its length later.
    assert!(stack.in_transition(1299 * MS));
    assert!(!stack.in_transition(1301 * MS));
}

#[test]
fn a_new_storyboard_the_same_way_starts_from_its_beginning() {
    let mut stack = ScreenStack::new("menu");
    stack.set_animations(Animations::Full, 200 * MS);
    stack.navigate_choreographed(Nav::Push("select"), 0, 800 * MS);
    stack.navigate_choreographed(Nav::Push("loader"), 200 * MS, 400 * MS);
    let now = names(&stack, 200 * MS);
    assert_eq!(
        now[1].1.stage,
        Stage::Enter {
            t: 0.0,
            back: false
        }
    );
}
