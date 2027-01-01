//! The headless replay simulator: step times (ADR-0028), input delivery and determinism.

mod common;

use common::{PressRules, beatmap, noisy_frames, replay};
use slam_formats::osr::GeneratedFrame;
use slam_formats::osu::Vec2;
use slam_osu::hit_events::HitEvents;
use slam_osu::judgement::{HitResult, JudgementLog};
use slam_osu::lead_in::gameplay_start_time;
use slam_osu::replay::{
    ActionEvent, Actions, InputFrame, NoRules, ReplayInput, Rules, Simulator, StepInput,
    UPDATE_INTERVAL,
};

/// An owned copy of one [`StepInput`].
#[derive(Debug, Clone, PartialEq)]
struct Step {
    time: f64,
    position: Vec2,
    held: Actions,
    events: Vec<ActionEvent>,
}

impl Step {
    /// The actions pressed (`true`) or released (`false`) at this step.
    fn changed(&self, pressed: bool) -> Actions {
        self.events
            .iter()
            .filter(|e| e.pressed == pressed)
            .fold(Actions::NONE, |a, e| a | e.action)
    }
}

/// Records every step and finishes once `end` is reached.
struct Recorder {
    steps: Vec<Step>,
    end: f64,
}

impl Rules for Recorder {
    fn max_judgements(&self) -> usize {
        0
    }

    fn update(&mut self, step: &StepInput<'_>, _log: &mut JudgementLog) {
        self.steps.push(Step {
            time: step.time,
            position: step.position,
            held: step.held,
            events: step.events.to_vec(),
        });
    }

    fn is_complete(&self) -> bool {
        self.steps.last().is_some_and(|s| s.time >= self.end)
    }
}

fn frame(time: f64, x: f32, actions: Actions) -> InputFrame {
    InputFrame {
        time,
        position: Vec2::new(x, 0.0),
        actions,
    }
}

fn record(input: ReplayInput, end: f64) -> Vec<Step> {
    let map = beatmap();
    let mut sim = Simulator::new(
        &map,
        input,
        Recorder {
            steps: Vec::new(),
            end,
        },
    );
    sim.run();
    assert!(sim.is_finished());
    assert!(!sim.step());
    let steps = sim.rules().steps.clone();
    for (step, e) in steps
        .iter()
        .flat_map(|s| s.events.iter().map(move |e| (s, e)))
    {
        assert_eq!(e.time, step.time);
        assert_eq!(e.position, step.position);
    }
    steps
}

#[test]
fn a_recorded_play_takes_input_as_the_live_play_did() {
    // Double Time: an update takes 1.5 ms of track time.
    let input = ReplayInput::new([
        frame(1000.0, 0.0, Actions::NONE),
        frame(1006.0, 36.0, Actions::LEFT),
        // Recorded in one update: the objects never see both keys up.
        frame(1012.0, 144.0, Actions::NONE),
        frame(1012.0, 145.0, Actions::RIGHT),
        frame(1018.0, 324.0, Actions::RIGHT),
    ]);
    let map = beatmap();
    let recorder = Recorder {
        steps: Vec::new(),
        end: 1018.0,
    };
    let mut sim = Simulator::new(&map, input, recorder).with_recorded_play(1.5, &[]);
    sim.run();
    let steps = &sim.rules().steps;
    let at = |time: f64| -> Vec<&Step> { steps.iter().filter(|s| s.time == time).collect() };

    // The press is judged at its recorded time, and held from the next update on.
    assert_eq!(
        (at(1006.0)[0].held, at(1006.0)[0].events.len()),
        (Actions::NONE, 0)
    );
    let press = at(1007.5)[0];
    assert_eq!(press.held, Actions::LEFT);
    assert_eq!(
        press.events,
        [ActionEvent {
            time: 1006.0,
            position: Vec2::new(36.0, 0.0),
            action: Actions::LEFT,
            pressed: true,
        }]
    );
    // Both frames at 1012 are one update.
    assert_eq!(at(1012.0).len(), 1);
    assert_eq!(at(1012.0)[0].held, Actions::LEFT);
    assert!(at(1012.0)[0].events.is_empty());
    let change = at(1013.5)[0];
    assert_eq!(change.held, Actions::RIGHT);
    assert_eq!(
        (change.changed(false), change.changed(true)),
        (Actions::LEFT, Actions::RIGHT)
    );
    // The cursor of a press or release is the one the next update sees.
    assert_eq!((press.position.x, change.position.x), (36.0, 145.0));
}

#[test]
fn a_press_that_resumed_a_recorded_play_is_only_held() {
    let input = ReplayInput::new([
        frame(1000.0, 0.0, Actions::NONE),
        // Resumes the pause at 1006; the pause at 1009 was resumed without a press.
        frame(1006.0, 1.0, Actions::LEFT),
        frame(1006.0, 2.0, Actions::LEFT | Actions::RIGHT),
        frame(1012.0, 3.0, Actions::NONE),
        frame(1015.0, 4.0, Actions::LEFT),
        frame(1018.0, 5.0, Actions::LEFT),
    ]);
    let map = beatmap();
    let run = |pauses: &[i32]| {
        let recorder = Recorder {
            steps: Vec::new(),
            end: 1018.0,
        };
        let mut sim = Simulator::new(&map, input.clone(), recorder).with_recorded_play(1.0, pauses);
        sim.run();
        let steps = sim.rules().steps.iter();
        steps
            .filter(|s| !s.events.is_empty() || s.time == 1007.0)
            .map(|s| (s.time, s.held, s.changed(true), s.changed(false)))
            .collect::<Vec<_>>()
    };
    let both = Actions::LEFT | Actions::RIGHT;
    let later = [
        (1013.0, Actions::NONE, Actions::NONE, both),
        (1016.0, Actions::LEFT, Actions::LEFT, Actions::NONE),
    ];
    assert_eq!(
        run(&[1006, 1009]),
        [&[(1007.0, both, Actions::RIGHT, Actions::NONE)][..], &later].concat()
    );
    assert_eq!(
        run(&[]),
        [&[(1007.0, both, both, Actions::NONE)][..], &later].concat()
    );
}

#[test]
fn a_press_of_an_action_held_at_the_pause_reaches_the_objects() {
    // Paused with the left action held; its key was released during the pause and the play
    // resumed with another left key.
    let input = ReplayInput::new([
        frame(1000.0, 0.0, Actions::NONE),
        frame(1003.0, 0.0, Actions::LEFT),
        frame(1006.0, 1.0, Actions::NONE),
        frame(1006.0, 2.0, Actions::LEFT),
        frame(1018.0, 5.0, Actions::LEFT),
    ]);
    let map = beatmap();
    let recorder = Recorder {
        steps: Vec::new(),
        end: 1018.0,
    };
    let mut sim = Simulator::new(&map, input, recorder).with_recorded_play(1.0, &[1006]);
    sim.run();
    let step = sim.rules().steps.iter().find(|s| s.time == 1007.0).unwrap();
    assert_eq!(step.held, Actions::LEFT);
    assert_eq!(
        (step.changed(false), step.changed(true)),
        (Actions::LEFT, Actions::LEFT)
    );
}

#[test]
fn many_frames_of_one_time_lose_no_event() {
    // More presses and releases in one millisecond than can wait for the next update.
    const CHANGES: usize = 61;
    let changes = (0..CHANGES).map(|i| {
        let actions = if i % 2 == 0 {
            Actions::LEFT
        } else {
            Actions::NONE
        };
        frame(1006.0, i as f32, actions)
    });
    let input = ReplayInput::new(
        [frame(1000.0, 0.0, Actions::NONE)]
            .into_iter()
            .chain(changes)
            .chain([frame(1018.0, 5.0, Actions::LEFT)]),
    );
    let map = beatmap();
    let recorder = Recorder {
        steps: Vec::new(),
        end: 1018.0,
    };
    let mut sim = Simulator::new(&map, input, recorder).with_recorded_play(1.0, &[]);
    sim.run();
    let steps = &sim.rules().steps;
    let events: Vec<_> = steps.iter().flat_map(|s| &s.events).collect();
    assert_eq!(events.len(), CHANGES);
    for (i, event) in events.iter().enumerate() {
        assert_eq!((event.position.x, event.pressed), (i as f32, i % 2 == 0));
    }
    assert_eq!(steps.last().unwrap().held, Actions::LEFT);
}

#[test]
fn gameplay_starts_two_seconds_before_first_object() {
    // Preempt at AR 9 is 600 ms, less than 2000.
    assert_eq!(gameplay_start_time(&beatmap()), 1000.0);
}

#[test]
fn steps_visit_every_frame_and_cap_at_the_live_update_rate() {
    let s = UPDATE_INTERVAL;
    let input = ReplayInput::new([
        frame(0.0, 0.0, Actions::NONE),
        frame(500.0, 1.0, Actions::NONE),
        frame(1002.0, 2.0, Actions::NONE),
        frame(1003.5, 3.0, Actions::NONE),
        frame(1003.5, 4.0, Actions::NONE),
        frame(1005.0, 5.0, Actions::NONE),
    ]);
    let steps = record(input, 1007.0);
    let times: Vec<f64> = steps.iter().map(|s| s.time).collect();
    assert_eq!(
        times,
        [
            // First step: the first frame.
            0.0,
            // Before gameplay start the clock jumps to it, stopping at each frame on the way.
            500.0,
            1000.0,
            // From gameplay start on, at most one live update per step, never past a frame.
            1000.0 + s,
            // Two updates land exactly on the frame: it is that step, not one more.
            1002.0,
            1002.0 + s,
            1003.5,
            // Equal frame times still get their own step.
            1003.5,
            1003.5 + s,
            1005.0,
            // After the last frame time keeps going until the rules are done.
            1005.0 + s,
            1005.0 + s + s,
        ]
    );
    // The second frame with time 1003.5 is the current one at its step.
    assert_eq!(steps[7].position, Vec2::new(4.0, 0.0));
}

#[test]
fn input_is_interpolated_and_presses_are_reported_once() {
    let l = Actions::LEFT;
    let r = Actions::RIGHT;
    let input = ReplayInput::new([
        frame(1000.0, 0.0, Actions::NONE),
        frame(1002.5, 100.0, l),
        frame(1003.0, 100.0, l | r),
        frame(1004.0, 100.0, r),
        frame(1005.0, 100.0, Actions::NONE),
    ]);
    let steps = record(input, 1005.0);
    let got: Vec<_> = steps
        .iter()
        .map(|s| (s.time, s.position.x, s.changed(true), s.changed(false)))
        .collect();
    let s = UPDATE_INTERVAL;
    let n = Actions::NONE;
    let x = |t: f64| ((t - 1000.0) as f32 / 2.5) * 100.0;
    assert_eq!(
        got,
        [
            (1000.0, 0.0, n, n),
            (1000.0 + s, x(1000.0 + s), n, n),
            (1000.0 + s + s, x(1000.0 + s + s), n, n),
            (1002.5, 100.0, l, n),
            (1003.0, 100.0, r, n),
            (1004.0, 100.0, n, l),
            (1005.0, 100.0, n, r),
        ]
    );
}

#[test]
fn replay_frames_are_shifted_for_old_beatmaps() {
    let frames = [
        GeneratedFrame {
            time: 0.0,
            x: 1.0,
            y: 2.0,
            buttons: 0,
        },
        GeneratedFrame {
            time: 100.0,
            x: 3.0,
            y: 4.0,
            buttons: 5,
        },
    ];
    let v14 = ReplayInput::from_replay(&replay(&frames, 14), 14);
    assert_eq!(
        v14.frames(),
        [
            InputFrame {
                time: 0.0,
                position: Vec2::new(1.0, 2.0),
                actions: Actions::NONE,
            },
            InputFrame {
                time: 100.0,
                position: Vec2::new(3.0, 4.0),
                actions: Actions::LEFT,
            },
        ]
    );
    // Lazer adds 24 ms on decode for format versions below 5; the encoder removed it.
    let v4 = ReplayInput::from_replay(&replay(&frames, 4), 4);
    assert_eq!(v4.frames()[1].time, 100.0);
    let v4_on_v14 = ReplayInput::from_replay(&replay(&frames, 4), 14);
    assert_eq!(v4_on_v14.frames()[1].time, 76.0);
}

#[test]
fn rules_judgements_build_statistics() {
    let map = beatmap();
    let l = Actions::LEFT;
    let input = ReplayInput::new([
        InputFrame {
            time: 0.0,
            position: Vec2::new(0.0, 0.0),
            actions: Actions::NONE,
        },
        // Hits the first object in its centre.
        InputFrame {
            time: 3010.0,
            position: Vec2::new(100.0, 100.0),
            actions: l,
        },
        InputFrame {
            time: 3020.0,
            position: Vec2::new(100.0, 100.0),
            actions: Actions::NONE,
        },
        // Hits the second one far from it.
        InputFrame {
            time: 3290.0,
            position: Vec2::new(500.0, 380.0),
            actions: Actions::RIGHT,
        },
        // Nothing for the third one.
        InputFrame {
            time: 3800.0,
            position: Vec2::new(0.0, 0.0),
            actions: Actions::NONE,
        },
    ]);
    let mut sim = Simulator::new(&map, input, PressRules::new(&map));
    sim.run();
    let log = sim.log();
    let results: Vec<(u32, f64, HitResult)> = log
        .events()
        .iter()
        .map(|j| (j.object.index, j.time, j.result))
        .collect();
    assert_eq!(results[0], (0, 3010.0, HitResult::Great));
    assert_eq!(results[1], (1, 3290.0, HitResult::Meh));
    assert_eq!(results[2].0, 2);
    assert_eq!(results[2].2, HitResult::Miss);
    assert!(results[2].1 > 3700.0 && results[2].1 <= 3700.0 + UPDATE_INTERVAL);
    let stats = log.statistics();
    assert_eq!(stats.count(HitResult::Great), 1);
    assert_eq!(stats.count(HitResult::Meh), 1);
    assert_eq!(stats.count(HitResult::Miss), 1);
    assert_eq!(stats.max_combo, 2);
    assert_eq!(stats.combo, 0);
}

#[test]
fn hit_events_count_hits_of_circles() {
    let map = beatmap();
    let input = ReplayInput::new([
        InputFrame {
            time: 0.0,
            position: Vec2::new(0.0, 0.0),
            actions: Actions::NONE,
        },
        // 10 ms late on the first object, 10 ms early on the second, nothing for the third.
        InputFrame {
            time: 3010.0,
            position: Vec2::new(100.0, 100.0),
            actions: Actions::LEFT,
        },
        InputFrame {
            time: 3290.0,
            position: Vec2::new(200.0, 150.0),
            actions: Actions::RIGHT,
        },
        InputFrame {
            time: 3800.0,
            position: Vec2::new(0.0, 0.0),
            actions: Actions::NONE,
        },
    ]);
    let mut sim = Simulator::new(&map, input, PressRules::new(&map))
        .with_hit_events(HitEvents::new(&map, 1.5));
    sim.run();
    let events = sim.hit_events().unwrap();
    // The miss of the third object does not count.
    assert_eq!(events.offsets(), &[10.0, -10.0]);
    // The unstable rate is in real time: offsets over the rate. The average is not.
    let ur = events.unstable_rate().unwrap();
    assert!((ur - 100.0 / 1.5).abs() < 1e-9, "{ur}");
    assert_eq!(events.average(), Some(0.0));
    assert_eq!(events.median(), Some(0.0));
    assert_eq!(events.summary().hits, 2);
}

#[test]
fn no_rules_finish_after_last_object() {
    let map = beatmap();
    let input = ReplayInput::new([frame(0.0, 0.0, Actions::NONE)]);
    let mut sim = Simulator::new(&map, input, NoRules::new(&map));
    sim.run();
    assert!(sim.time() >= 3600.0 && sim.time() < 3600.0 + UPDATE_INTERVAL);
    assert!(sim.log().events().is_empty());
}

#[test]
fn empty_replay_starts_at_gameplay_start() {
    let map = beatmap();
    let mut sim = Simulator::new(&map, ReplayInput::default(), NoRules::new(&map));
    assert!(sim.step());
    assert_eq!(sim.time(), 1000.0);
    assert!(sim.step());
    assert_eq!(sim.time(), 1000.0 + UPDATE_INTERVAL);
    sim.run();
    assert!(sim.is_finished());
}

#[test]
fn two_runs_are_identical() {
    let map = beatmap();
    for seed in [1, 2, 3, 42] {
        let osr = replay(&noisy_frames(seed), map.format_version);
        let run = || {
            let input = ReplayInput::from_replay(&osr, map.format_version);
            let mut sim = Simulator::new(&map, input, PressRules::new(&map));
            sim.run();
            let events: Vec<(u32, u64, HitResult)> = sim
                .log()
                .events()
                .iter()
                .map(|j| (j.object.index, j.time.to_bits(), j.result))
                .collect();
            (
                events,
                *sim.log().statistics(),
                sim.steps(),
                sim.time().to_bits(),
            )
        };
        let first = run();
        assert_eq!(first.0.len(), 3, "seed {seed}: every object is judged");
        assert_eq!(first, run(), "seed {seed}");
    }
}

#[test]
fn frame_on_gameplay_start_is_not_doubled() {
    let s = UPDATE_INTERVAL;
    let input = ReplayInput::new([
        frame(0.0, 0.0, Actions::NONE),
        frame(1000.0, 1.0, Actions::NONE),
        frame(1100.0, 2.0, Actions::NONE),
    ]);
    let times: Vec<f64> = record(input, 1000.0 + s + s)
        .iter()
        .map(|s| s.time)
        .collect();
    assert_eq!(times, [0.0, 1000.0, 1000.0 + s, 1000.0 + s + s]);
}

#[test]
fn simulation_ends_when_rules_finish_even_with_frames_left() {
    let input = ReplayInput::new([
        frame(0.0, 0.0, Actions::NONE),
        frame(1000.0, 0.0, Actions::NONE),
        // A corrupt replay can place a frame absurdly late; it must not be played out.
        frame(1e12, 0.0, Actions::NONE),
    ]);
    let steps = record(input, 1050.0);
    let last = steps.last().unwrap().time;
    assert!((1050.0..1050.0 + UPDATE_INTERVAL).contains(&last));
}

#[test]
fn empty_replay_on_empty_beatmap_finishes() {
    let map = slam_osu::Beatmap::from_file(
        slam_formats::osu::decode_str("osu file format v14\n\n[HitObjects]\n")
            .unwrap()
            .beatmap,
    )
    .unwrap();
    assert_eq!(gameplay_start_time(&map), 0.0);
    let mut sim = Simulator::new(&map, ReplayInput::default(), NoRules::new(&map));
    sim.run();
    assert!(sim.is_finished());
    assert_eq!(sim.steps(), 1);
    assert_eq!(sim.time(), 0.0);
}

#[test]
fn both_buttons_in_one_frame_are_separate_presses() {
    // Two objects 300 ms apart: with a 100 ms window only the first can be hit at 3000, so
    // the second press of the same step finds no object in range and is ignored.
    let map = beatmap();
    let both = Actions::LEFT | Actions::RIGHT;
    let input = ReplayInput::new([
        InputFrame {
            time: 0.0,
            position: Vec2::ZERO,
            actions: Actions::NONE,
        },
        InputFrame {
            time: 3000.0,
            position: Vec2::new(100.0, 100.0),
            actions: both,
        },
        InputFrame {
            time: 3010.0,
            position: Vec2::new(100.0, 100.0),
            actions: Actions::NONE,
        },
    ]);
    let mut sim = Simulator::new(&map, input, PressRules::new(&map));
    sim.run();
    let events = sim.log().events();
    assert_eq!(events[0].object.index, 0);
    assert_eq!(events[0].result, HitResult::Great);
    assert_eq!(events[1].result, HitResult::Miss);
    assert!(events[1].time > 3400.0);
}
