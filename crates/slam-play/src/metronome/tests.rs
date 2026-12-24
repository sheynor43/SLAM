use super::*;
use slam_audio::{PlayError, VoiceId};

/// Records the gain and the length of each click.
#[derive(Default)]
struct Sink(Vec<(f32, Arc<Sample>)>);

impl VoiceSink for Sink {
    fn play_voice(
        &mut self,
        sample: &Arc<Sample>,
        params: VoiceParams,
    ) -> Result<VoiceId, PlayError> {
        assert_eq!(params.group, VoiceGroup::Effects);
        self.0.push((params.gain, Arc::clone(sample)));
        Ok(VoiceId::NONE)
    }
    fn stop_voice(&mut self, _: VoiceId) -> Result<(), PlayError> {
        Ok(())
    }
    fn set_voice_balance(&mut self, _: VoiceId, _: f32) -> Result<(), PlayError> {
        Ok(())
    }
    fn set_voice_gain(&mut self, _: VoiceId, _: f32, _: f64) -> Result<(), PlayError> {
        Ok(())
    }
    fn set_voice_rate(&mut self, _: VoiceId, _: f64) -> Result<(), PlayError> {
        Ok(())
    }
}

const SIZE: [f32; 2] = [1920.0, 1080.0];

/// 120 BPM in four from 1000 ms, then 240 BPM in three from 5000 ms.
fn points() -> [TimingPoint; 2] {
    [
        TimingPoint::new(1000.0, 500.0, 4, false),
        TimingPoint::new(5000.0, 250.0, 3, false),
    ]
}

fn metronome(division: u8) -> Metronome {
    let mut m = Metronome::new();
    m.set_config(MetronomeConfig {
        on: true,
        division,
        ..MetronomeConfig::default()
    });
    m
}

/// Plays from `from` to `to` in ticks of `step` ms; the times it clicked at and which of its
/// sound's clicks each was.
fn clicked(m: &mut Metronome, from: f64, to: f64, step: f64, lead: f64) -> Vec<(f64, usize)> {
    let mut found = Vec::new();
    let mut time = from;
    while time <= to {
        let mut sink = Sink::default();
        m.play(&points(), time, lead, 0, &mut sink);
        assert!(sink.0.len() <= 1);
        for (_, sample) in sink.0 {
            let sounds = &m.samples[m.config().sound.index()];
            let which = sounds.iter().position(|s| Arc::ptr_eq(s, &sample));
            found.push((time, which.unwrap()));
        }
        time += step;
    }
    found
}

#[test]
fn it_clicks_every_beat_and_stresses_the_first_of_a_bar() {
    let found = clicked(&mut metronome(1), 900.0, 3600.0, 1.0, 0.0);
    let expected = [
        (1000.0, 0),
        (1500.0, 1),
        (2000.0, 1),
        (2500.0, 1),
        (3000.0, 0),
        (3500.0, 1),
    ];
    assert_eq!(found, expected);
    // Without the stress every beat is alike.
    let mut m = metronome(1);
    m.state.config.accent = false;
    let found = clicked(&mut m, 900.0, 3600.0, 1.0, 0.0);
    assert!(found.iter().all(|(_, which)| *which == 1));
}

#[test]
fn parts_of_a_beat_are_softer_and_a_new_timing_point_starts_its_bar() {
    let found = clicked(&mut metronome(2), 1990.0, 3010.0, 1.0, 0.0);
    let expected = [
        (2000.0, 1),
        (2250.0, 2),
        (2500.0, 1),
        (2750.0, 2),
        (3000.0, 0),
    ];
    assert_eq!(found, expected);
    let found = clicked(&mut metronome(1), 4900.0, 5800.0, 1.0, 0.0);
    assert_eq!(found, [(5000.0, 0), (5250.0, 1), (5500.0, 1), (5750.0, 0)]);
}

#[test]
fn a_click_is_sent_ahead_by_the_time_it_takes_to_be_heard() {
    let found = clicked(&mut metronome(1), 1400.0, 2100.0, 1.0, 12.0);
    assert_eq!(found, [(1488.0, 1), (1988.0, 1)]);
}

#[test]
fn it_is_quiet_off_after_a_seek_and_before_the_play_moves() {
    let mut off = metronome(1);
    off.state.config.on = false;
    assert!(clicked(&mut off, 900.0, 3600.0, 1.0, 0.0).is_empty());
    // Its beats still show.
    assert_eq!((off.state().beat, off.state().beats), (1, 4));
    assert!((off.state().bpm - 120.0).abs() < 1e-3);

    let mut m = metronome(1);
    let mut sink = Sink::default();
    // The first tick, a leap ahead and one back: none of them plays what is between.
    for time in [1000.0, 2600.0, 1200.0] {
        m.play(&points(), time, 0.0, 0, &mut sink);
    }
    assert!(sink.0.is_empty());
    m.rest();
    m.play(&points(), 1500.0, 0.0, 0, &mut sink);
    assert!(sink.0.is_empty(), "nothing after a rest either");
    m.play(&points(), 2010.0, 0.0, 0, &mut sink);
    assert!(sink.0.is_empty(), "a leap of 510 ms over a beat");
    // Playing on from there it clicks again.
    m.play(&points(), 2499.0 - LEAP_MS, 0.0, 0, &mut sink);
    m.play(&points(), 2498.5, 0.0, 0, &mut sink);
    m.play(&points(), 2500.5, 0.0, 0, &mut sink);
    assert_eq!(sink.0.len(), 1);
}

#[test]
fn turning_the_division_makes_no_click_of_its_own() {
    let mut m = metronome(1);
    let mut sink = Sink::default();
    m.play(&points(), 1700.0, 0.0, 0, &mut sink);
    m.state.config.division = 4;
    m.play(&points(), 1701.0, 0.0, 0, &mut sink);
    assert!(sink.0.is_empty());
}

#[test]
fn the_sounds_are_short_clean_and_the_same_each_time() {
    for (a, b) in samples().iter().zip(MetronomeSound::ALL.map(clicks).iter()) {
        for (a, b) in a.iter().zip(b) {
            assert_eq!(a.data(), b.data());
            let ms = a.frames() as f64 * 1000.0 / f64::from(SAMPLE_RATE);
            assert!(ms < 80.0);
            let peak = a.data().iter().fold(0.0_f32, |p, v| p.max(v.abs()));
            assert!(peak > 0.1 && peak <= 1.0, "{peak}");
            // No step at either end.
            assert!(a.data()[0].abs() < 0.01);
            assert!(a.data()[a.data().len() - 1].abs() < 0.05);
        }
    }
}

fn press(at: Vec2, down: bool) -> (InputEvent, Option<Vec2>) {
    let kind = InputKind::MouseButton {
        button: MouseButton::Left,
        down,
    };
    (InputEvent { time_ns: 5, kind }, Some(at))
}

fn centre([x, y, w, h]: [f32; 4]) -> Vec2 {
    Vec2::new(x + w / 2.0, y + h / 2.0)
}

#[test]
fn the_panel_sets_it_and_reports_a_drag_once() {
    let mut m = Metronome::new();
    let l = PanelLayout::new(SIZE[0], SIZE[1]);
    let click = |m: &mut Metronome, area: [f32; 4]| {
        let (event, at) = press(centre(area), true);
        m.on_event(&event, at, SIZE)
    };
    assert!(!click(&mut m, l.toggle), "closed it takes nothing");
    m.press_button(1);
    assert!(click(&mut m, l.toggle));
    assert!(m.take_changed().is_some_and(|c| c.on));
    assert!(m.take_changed().is_none());
    assert!(click(&mut m, PanelLayout::segment(l.divisions, 3, 5)));
    assert!(click(&mut m, PanelLayout::segment(l.sounds, 1, 3)));
    assert!(click(&mut m, l.accent));
    let config = m.take_changed().unwrap();
    assert_eq!((config.division, config.sound), (4, MetronomeSound::Wood));
    assert!(!config.accent);

    // The volume follows the pointer, also outside of the panel, and is one change.
    assert!(click(&mut m, l.track));
    assert!((m.config().volume - 0.5).abs() < 0.02);
    let moved = InputEvent {
        time_ns: 6,
        kind: InputKind::MouseMove { x: 5000.0, y: 0.0 },
    };
    assert!(!m.on_event(&moved, Some(Vec2::new(5000.0, 0.0)), SIZE));
    assert_eq!(m.config().volume, 1.0);
    assert!(m.take_changed().is_none(), "still dragging");
    let (up, at) = press(Vec2::new(5000.0, 0.0), false);
    assert!(m.on_event(&up, at, SIZE));
    assert_eq!(m.take_changed().map(|c| c.volume), Some(1.0));

    // A press beside it closes it and is not its own; its button closes it by itself.
    let (away, at) = press(Vec2::new(10.0, 10.0), true);
    assert!(!m.on_event(&away, at, SIZE));
    assert!(!m.is_open());
}

#[test]
fn the_panel_stands_over_the_bar_inside_the_window() {
    for [w, h] in [SIZE, [1280.0, 720.0], [1024.0, 768.0], [2560.0, 1080.0]] {
        let l = PanelLayout::new(w, h);
        let bar = BarLayout::new(w, h);
        let [x, y, pw, ph] = l.plate;
        assert!(x >= 0.0 && y >= 0.0 && x + pw <= w, "{w}x{h}");
        assert!(y + ph <= bar.plate[1]);
        for area in [
            l.toggle,
            l.beats,
            l.track,
            l.value,
            l.divisions,
            l.sounds,
            l.accent,
        ] {
            assert!(area[0] >= x && area[0] + area[2] <= x + pw + 0.01);
            assert!(area[1] >= y && area[1] + area[3] <= y + ph);
        }
    }
}

#[test]
fn a_delay_that_comes_down_does_not_sound_a_beat_twice() {
    let mut m = metronome(1);
    let mut sink = Sink::default();
    for (time, lead) in [
        (1498.0, 1.0),
        (1498.5, 1.6),
        (1499.0, 0.1),
        (1499.5, 0.2),
        (1500.0, 0.1),
        (1500.5, 2.0),
        (1501.0, 0.0),
    ] {
        m.play(&points(), time, lead, 0, &mut sink);
    }
    assert_eq!(sink.0.len(), 1);
}

#[test]
fn a_part_of_a_beat_gives_way_to_a_new_bar_right_after_it() {
    // A beat of 500 ms ends 5 ms before the next timing point.
    let points = [
        TimingPoint::new(0.0, 500.0, 4, false),
        TimingPoint::new(505.0, 500.0, 4, false),
    ];
    let mut m = metronome(1);
    let mut sink = Sink::default();
    for time in 480..530 {
        m.play(&points, f64::from(time), 0.0, 0, &mut sink);
    }
    assert_eq!(sink.0.len(), 2, "the first of a bar always sounds");
    assert!(Arc::ptr_eq(&sink.0[1].1, &m.samples[0][0]));
    // Parts nearer than the ear tells apart leave the beats.
    let fast = [TimingPoint::new(0.0, 100.0, 4, false)];
    let mut m = metronome(6);
    let mut sink = Sink::default();
    for time in -5..395 {
        m.play(&fast, f64::from(time), 0.0, 0, &mut sink);
    }
    let bars = |sink: &Sink| {
        let bar = &m.samples[0][0];
        sink.0.iter().filter(|(_, s)| Arc::ptr_eq(s, bar)).count()
    };
    assert_eq!(bars(&sink), 1);
    assert!(sink.0.len() >= 4);
}

#[test]
fn the_settings_do_not_take_back_what_is_being_dragged() {
    let mut m = Metronome::new();
    let l = PanelLayout::new(SIZE[0], SIZE[1]);
    m.press_button(1);
    let kept = m.config();
    let (down, at) = press(centre(l.track), true);
    assert!(m.on_event(&down, at, SIZE));
    // The application gives its settings with every tick.
    m.set_config(kept);
    assert!((m.config().volume - 0.5).abs() < 0.02);
    // The release does not come here: the drag ends where it is, and is kept.
    m.let_go();
    m.set_config(kept);
    let changed = m.take_changed().unwrap();
    assert!((changed.volume - 0.5).abs() < 0.02);
    let moved = InputEvent {
        time_ns: 6,
        kind: InputKind::MouseMove { x: 5000.0, y: 0.0 },
    };
    m.on_event(&moved, Some(Vec2::new(5000.0, 0.0)), SIZE);
    assert!((m.config().volume - 0.5).abs() < 0.02, "no longer held");
    m.set_config(kept);
    assert_eq!(m.config(), kept);
}

#[test]
fn the_tempo_shows_without_a_sound() {
    let mut m = metronome(1);
    m.show(&points(), 0.0);
    assert_eq!((m.state().bpm, m.state().beats), (120.0, 4));
    m.show(&points(), 6000.0);
    assert_eq!((m.state().bpm, m.state().beats), (240.0, 3));
}
