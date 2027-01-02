//! A play session on a simulated output stream and track: the clock starts on the first
//! position report, ticks are deterministic, the play finishes, and nothing allocates.

mod common;

use std::cell::Cell;
use std::sync::Arc;

use common::skin::hitsounds;
use common::{beatmap, layout, play};
use slam_audio::{
    FilterKind, MusicAnchor, MusicSnapshot, PlayError, PositionSnapshot, Sample, TrackAdjustment,
    TrackControl, VoiceGroup, VoiceId, VoiceParams,
};
use slam_input::{InputEvent, InputKind, MouseButton, TextChunk};
use slam_osu::judgement::{HitResult, JudgementLog};
use slam_osu::replay::{Actions, Rules};
use slam_osu::rules::OsuRules;
use slam_osu::scoring::ScoreProcessor;
use slam_osu::{Beatmap, ModSet, RulesProfile, Vec2};
use slam_play::circles::{
    CircleMods, CircleSettings, CircleSkinConfig, CircleStyle, CircleVisuals, HitCircles,
    SkinSprite,
};
use slam_play::cursor::{
    CursorSkinConfig, CursorTextures, CursorView, ExpandTimes, MAX_CURSOR_SPRITES,
};
use slam_play::fps_view::MAX_FPS_SHAPES;
use slam_play::health_bar::{HealthTextures, MarkerTextures};
use slam_play::hud::{HudTextures, MAX_HUD_SHAPES, OFFSET_PLACEHOLDER, SkipTextures};
use slam_play::key_overlay::KeyOverlayTextures;
use slam_play::legacy_text::FontSprites;
use slam_play::menu_overlay::{
    GameplayMenu, MenuCues, MenuInfo, MenuKind, MenuLayout, MenuSnapshot, MenuStyle, MenuView,
    ReplaySave, song_progress,
};
use slam_play::offset::OffsetPanel;
use slam_play::session::{PAUSE_IMAGES, PauseTextures};
use slam_play::slider_body::Snaking;
use slam_play::sliders::{AnimationSprites, HitSliders, SliderBodies, SliderVisuals};
use slam_play::{
    AudioFigures, BackgroundSettings, BackgroundView, FpsCorner, FpsCounter, FpsLabels, FpsMode,
    FpsView, HudLabels, HudSetup, HudValues, HudView, InputFigures, MenuLabels, ThreadFigures,
};
use slam_play::{
    Bindings, FrameTextures, GameTime, GameplaySounds, LiveInput, Offsets, PlaySession,
    PlaySnapshot, PlayState, PlayView, PlayfieldLayout, SoundSettings, VoiceSink,
};
use slam_render::Extent;
use slam_render::Limits;
use slam_render::Origin;
use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_render::textures::TextureId;
use slam_skin::SIXTY_FRAME_TIME;
use slam_testkit::assert_no_alloc;
use slam_text::{FontRegistry, GlyphAtlasConfig, glyph_atlas};
use slam_ui::hud_layout::{Anchor, Builtin, ComponentKind, LayoutElement};
use slam_ui::theme::Theme;

slam_testkit::install_counting_allocator!();

const RATE: u32 = 48_000;
const MS: u64 = 1_000_000;
/// Engine time of the first position report.
const T0: u64 = 5_000 * MS;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Command {
    Play,
    PlayAt(u64),
    Pause,
    Seek(u64),
}

#[derive(Default)]
struct Track {
    commands: Vec<Command>,
    /// The stream frame each command was given at.
    issued: Vec<u64>,
    /// The stream frame of the last report.
    frame: Cell<u64>,
    generation: u32,
    /// Refuse the next `play_at` once.
    refuse_play_at: bool,
    /// Refuse one `seek` once this many commands are logged.
    refuse_seek_after: Option<usize>,
    /// Stream frames the callback takes a seek after it is given (as if behind the queue).
    seek_delay: u64,
    /// Every adjustment given, in order.
    adjustments: Vec<TrackAdjustment>,
    /// Refuse the next adjustment (queue full).
    refuse_adjust: bool,
    /// Frequency moves given: stream frame, target, frames.
    frequencies: Vec<(u64, f64, u64)>,
    /// Tempos given; the last one holds from the start (sessions set it before playing).
    rates: Vec<f64>,
    /// Refuse the next tempo once.
    refuse_rate: bool,
}

impl Track {
    /// Room for `n` commands, so that logging them does not allocate.
    fn reserve(&mut self, n: usize) {
        self.commands.reserve(n);
        self.issued.reserve(n);
        self.adjustments.reserve(n);
        self.frequencies.reserve(n);
        self.rates.reserve(n);
    }

    fn log(&mut self, command: Command) {
        self.commands.push(command);
        self.issued.push(self.frame.get());
    }

    /// Where the callback has the track at stream frame `frame`: the commands take effect
    /// on the frame they were given at (no latency), a `play_at` on its frame, a frequency
    /// move as the callback makes it (one anchor with an acceleration). `None` before the
    /// first command.
    fn music(&self, frame: u64) -> Option<MusicSnapshot> {
        #[derive(Clone, Copy)]
        struct Move {
            from: u64,
            start: f64,
            step: f64,
            end: u64,
            target: f64,
        }
        impl Move {
            fn at(&self, x: u64) -> (f64, f64) {
                if x >= self.end {
                    (self.target, 0.0)
                } else {
                    (self.start + self.step * (x - self.from) as f64, self.step)
                }
            }
        }
        #[derive(Clone, Copy)]
        enum Event {
            Command(Command),
            Frequency(f64, u64),
        }
        let mut anchors: Option<(MusicAnchor, MusicAnchor)> = None;
        let mut generation = 0;
        let mut scheduled = None;
        let mut playing = false;
        let mut frequency = Move {
            from: 0,
            start: 1.0,
            step: 0.0,
            end: 0,
            target: 1.0,
        };
        let mut move_end = None;
        let tempo = self.rates.last().copied().unwrap_or(1.0);
        let position = |anchors: &Option<(MusicAnchor, MusicAnchor)>, at: u64| {
            anchors.map_or(0.0, |(_, a)| a.at(at as f64))
        };
        let push = |anchors: &mut Option<(MusicAnchor, MusicAnchor)>,
                    at: u64,
                    track_frame: f64,
                    playing: bool,
                    frequency: &Move| {
            let (speed, accel) = if playing {
                let (speed, accel) = frequency.at(at);
                (speed * tempo, accel * tempo)
            } else {
                (0.0, 0.0)
            };
            let anchor = MusicAnchor {
                device_frame: at,
                track_frame,
                speed,
                accel,
            };
            *anchors = Some(match *anchors {
                Some((_, last)) => (last, anchor),
                None => (anchor, anchor),
            });
        };
        // Starts and move ends due by `upto`, in order.
        let fire = |anchors: &mut Option<(MusicAnchor, MusicAnchor)>,
                    scheduled: &mut Option<u64>,
                    move_end: &mut Option<u64>,
                    playing: &mut bool,
                    frequency: &Move,
                    upto: u64| {
            loop {
                let next = [*scheduled, *move_end]
                    .into_iter()
                    .flatten()
                    .filter(|&at| at <= upto)
                    .min();
                let Some(at) = next else { break };
                let track_frame = position(anchors, at);
                if *scheduled == Some(at) {
                    *scheduled = None;
                    *playing = true;
                } else {
                    *move_end = None;
                }
                push(anchors, at, track_frame, *playing, frequency);
            }
        };
        // Both logs are in the order given; commands of one frame come first.
        let command_at = |k: usize| match self.commands[k] {
            Command::Seek(_) => self.issued[k] + self.seek_delay,
            _ => self.issued[k],
        };
        let (mut c, mut f) = (0, 0);
        let events = std::iter::from_fn(|| {
            let next_command = (c < self.commands.len()).then(|| command_at(c));
            let next_frequency = self.frequencies.get(f).map(|&(at, ..)| at);
            match (next_command, next_frequency) {
                (Some(at), Some(fat)) if at <= fat => {
                    c += 1;
                    Some((at, Event::Command(self.commands[c - 1])))
                }
                (Some(at), None) => {
                    c += 1;
                    Some((at, Event::Command(self.commands[c - 1])))
                }
                (_, Some(at)) => {
                    let (_, target, frames) = self.frequencies[f];
                    f += 1;
                    Some((at, Event::Frequency(target, frames)))
                }
                (None, None) => None,
            }
        });
        for (at, event) in events {
            if at > frame {
                break;
            }
            fire(
                &mut anchors,
                &mut scheduled,
                &mut move_end,
                &mut playing,
                &frequency,
                at,
            );
            let track_frame = position(&anchors, at);
            match event {
                Event::Command(Command::PlayAt(device_frame)) => scheduled = Some(device_frame),
                Event::Command(command @ (Command::Play | Command::Pause)) => {
                    scheduled = None;
                    playing = command == Command::Play;
                    push(&mut anchors, at, track_frame, playing, &frequency);
                }
                Event::Command(Command::Seek(to)) => {
                    generation += 1;
                    push(&mut anchors, at, to as f64, playing, &frequency);
                }
                Event::Frequency(target, frames) => {
                    let (start, _) = frequency.at(at);
                    frequency = Move {
                        from: at,
                        start,
                        step: if frames == 0 {
                            0.0
                        } else {
                            (target - start) / frames as f64
                        },
                        end: at + frames,
                        target,
                    };
                    move_end = (frames > 0).then_some(at + frames);
                    push(&mut anchors, at, track_frame, playing, &frequency);
                }
            }
        }
        fire(
            &mut anchors,
            &mut scheduled,
            &mut move_end,
            &mut playing,
            &frequency,
            frame,
        );
        anchors.map(|(previous, anchor)| MusicSnapshot {
            anchor,
            previous,
            generation,
            ended: false,
        })
    }
}

impl TrackControl for Track {
    fn play(&mut self) -> Result<(), PlayError> {
        self.log(Command::Play);
        Ok(())
    }

    fn play_at(&mut self, device_frame: u64) -> Result<(), PlayError> {
        if std::mem::take(&mut self.refuse_play_at) {
            return Err(PlayError::QueueFull);
        }
        self.log(Command::PlayAt(device_frame));
        Ok(())
    }

    fn pause(&mut self) -> Result<(), PlayError> {
        self.log(Command::Pause);
        Ok(())
    }

    fn seek(&mut self, frame: u64) -> Result<(), PlayError> {
        if self
            .refuse_seek_after
            .is_some_and(|after| self.commands.len() >= after)
        {
            self.refuse_seek_after = None;
            return Err(PlayError::QueueFull);
        }
        self.log(Command::Seek(frame));
        self.generation += 1;
        Ok(())
    }

    fn set_rate(&mut self, rate: f64) -> Result<(), PlayError> {
        if std::mem::take(&mut self.refuse_rate) {
            return Err(PlayError::QueueFull);
        }
        self.rates.push(rate);
        Ok(())
    }

    fn adjust(&mut self, adjustments: &[TrackAdjustment]) -> Result<(), PlayError> {
        if std::mem::take(&mut self.refuse_adjust) {
            return Err(PlayError::QueueFull);
        }
        self.adjustments.extend_from_slice(adjustments);
        for adjustment in adjustments {
            if let TrackAdjustment::Frequency {
                frequency,
                duration_ms,
            } = *adjustment
            {
                let frames = (duration_ms * f64::from(RATE) / 1_000.0).round() as u64;
                self.frequencies.push((self.frame.get(), frequency, frames));
            }
        }
        Ok(())
    }

    fn generation(&self) -> u32 {
        self.generation
    }
}

/// Takes every command.
#[derive(Default)]
struct Sink {
    plays: u64,
    /// Voices started in the effects group, and the last of them.
    effects: u64,
    last_effect: Option<VoiceId>,
    /// The last voice stopped.
    last_stopped: Option<VoiceId>,
    /// Looping voices started and not stopped since.
    looping: Vec<VoiceId>,
    /// The gain of the last voice started outside the effects group.
    last_gain: f32,
}

impl VoiceSink for Sink {
    fn play_voice(&mut self, _: &Arc<Sample>, params: VoiceParams) -> Result<VoiceId, PlayError> {
        self.plays += 1;
        let voice = VoiceId::from_play(self.plays);
        if params.group == VoiceGroup::Effects {
            self.effects += 1;
            self.last_effect = Some(voice);
        } else {
            self.last_gain = params.gain;
        }
        if params.looping {
            self.looping.push(voice);
        }
        Ok(voice)
    }

    fn stop_voice(&mut self, voice: VoiceId) -> Result<(), PlayError> {
        self.last_stopped = Some(voice);
        self.looping.retain(|&v| v != voice);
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

/// A stream whose reports are exact (no latency, no jitter) from `T0` on, and the track as
/// its commands left it.
fn reports(now_ns: u64, track: &Track) -> (Option<PositionSnapshot>, Option<MusicSnapshot>) {
    reports_from(T0, now_ns, track)
}

/// [`reports`] of a stream that started at `start_ns`.
fn reports_from(
    start_ns: u64,
    now_ns: u64,
    track: &Track,
) -> (Option<PositionSnapshot>, Option<MusicSnapshot>) {
    if now_ns < start_ns {
        return (None, None);
    }
    let output = PositionSnapshot {
        frame: (now_ns - start_ns) * u64::from(RATE) / 1_000_000_000,
        timestamp_ns: start_ns
            + (now_ns - start_ns) / (1_000_000_000 / u64::from(RATE))
                * (1_000_000_000 / u64::from(RATE)),
        latency_ns: 0,
        sample_rate: RATE,
    };
    track.frame.set(output.frame);
    (Some(output), track.music(output.frame))
}

fn session(map: &Beatmap, track: &Track) -> PlaySession {
    session_with(map, track, Offsets::default())
}

/// A session with No Fail: the scripted player would run out of health.
fn session_with(map: &Beatmap, track: &Track, offsets: Offsets) -> PlaySession {
    session_with_mods(map, track, offsets, mods(vec![slam_osu::mods::Mod::NoFail]))
}

fn session_with_mods(map: &Beatmap, track: &Track, offsets: Offsets, mods: ModSet) -> PlaySession {
    session_with_profile(map, track, offsets, mods, RulesProfile::Lazer)
}

fn session_with_profile(
    map: &Beatmap,
    track: &Track,
    offsets: Offsets,
    mods: ModSet,
    profile: RulesProfile,
) -> PlaySession {
    let (sounds, _) = hitsounds(map, &["normal-hitnormal.wav", "soft-hitnormal.wav"]);
    PlaySession::new(
        map,
        &mods,
        profile,
        track,
        LiveInput::new(Bindings::default(), layout()),
        GameplaySounds::new(map, sounds, SoundSettings::for_mods(&mods)),
        offsets,
    )
}

#[test]
fn key_repeats_and_text_do_not_change_the_play() {
    let map = beatmap();
    let track = Track::default();
    let start_time = session(&map, &track).start_time();
    let end = end_ns(&map, start_time);
    let (plain, _, _) = run(&map, MS, end, |_| {});

    // Each event followed by an OS repeat of a bound key and the text it would type
    // (ADR-0065).
    let z = Bindings::default()
        .as_slice()
        .iter()
        .find_map(|b| match b.input {
            slam_play::input::Input::Key(scancode) => Some(scancode),
            slam_play::input::Input::Mouse(_) => None,
        })
        .unwrap();
    let mut noisy = Vec::new();
    for event in events(&map, start_time, T0) {
        noisy.push(event);
        let time_ns = event.time_ns;
        noisy.push(InputEvent {
            time_ns,
            kind: InputKind::KeyRepeat { scancode: z },
        });
        noisy.push(InputEvent {
            time_ns,
            kind: InputKind::Text(TextChunk::new("z").unwrap()),
        });
    }
    assert!(noisy.len() > events(&map, start_time, T0).len());
    let (with_noise, _, _) = run_events(
        &noisy,
        session(&map, &track),
        Track::default(),
        MS,
        end,
        |_| {},
    );
    assert_eq!(with_noise.log().events(), plain.log().events());
}

/// The scripted play's events in engine time, for a clock started at `start_ns`.
fn events(map: &Beatmap, start_time: f64, start_ns: u64) -> Vec<InputEvent> {
    shifted(play(map, 3), start_time, start_ns)
}

/// `play`'s events in engine time, for a clock started at `start_ns`.
fn shifted(play: common::Play, start_time: f64, start_ns: u64) -> Vec<InputEvent> {
    play.events
        .into_iter()
        .map(|mut e| {
            let game_ms = e.time_ns as f64 / MS as f64;
            e.time_ns = start_ns + ((game_ms - start_time) * MS as f64) as u64;
            e
        })
        .collect()
}

/// Runs a play ticking every `step_ns` until `end_ns`, recording the snapshot of every
/// tick with `record`.
fn run(
    map: &Beatmap,
    step_ns: u64,
    end_ns: u64,
    record: impl FnMut(&PlaySnapshot),
) -> (PlaySession, Track, Sink) {
    let track = Track::default();
    let session = session(map, &track);
    run_with(map, session, track, step_ns, end_ns, record)
}

fn run_with(
    map: &Beatmap,
    session: PlaySession,
    track: Track,
    step_ns: u64,
    end_ns: u64,
    record: impl FnMut(&PlaySnapshot),
) -> (PlaySession, Track, Sink) {
    // The clock starts on the first tick with a report, at `T0`.
    let events = events(map, session.start_time(), T0);
    run_events(&events, session, track, step_ns, end_ns, record)
}

fn run_events(
    events: &[InputEvent],
    mut session: PlaySession,
    mut track: Track,
    step_ns: u64,
    end_ns: u64,
    mut record: impl FnMut(&PlaySnapshot),
) -> (PlaySession, Track, Sink) {
    let mut sink = Sink::default();
    let mut snapshot = PlaySnapshot::default();
    let mut next = 0;
    let mut now = T0 - 10 * MS;
    while now <= end_ns {
        let start = next;
        while next < events.len() && events[next].time_ns <= now {
            next += 1;
        }
        let (output, music) = reports(now, &track);
        session.tick(
            now,
            &events[start..next],
            output,
            music,
            &mut track,
            &mut sink,
            &mut snapshot,
        );
        record(&snapshot);
        now += step_ns;
    }
    (session, track, sink)
}

/// Game time of a clock started at `T0` from `start_time`, exactly.
struct Started {
    start_time: f64,
}

impl GameTime for Started {
    fn game_time(&self, time_ns: u64) -> f64 {
        self.start_time + (time_ns as f64 - T0 as f64) / MS as f64
    }
}

fn end_ns(map: &Beatmap, start_time: f64) -> u64 {
    let end = map.hit_objects.last().unwrap().end_time();
    T0 + ((end + 1000.0 - start_time) * MS as f64) as u64
}

#[test]
fn waiting_writes_the_break_state_of_the_start() {
    let map = beatmap();
    let mut track = Track::default();
    let mut session = session(&map, &track);
    let mut sink = Sink::default();
    // A slot of the snapshot buffer left in a break by a play before (ADR-0191). This map's
    // gameplay starts with its clock (no intro), which lazer does not count as a break.
    let mut snapshot = PlaySnapshot {
        is_break_time: true,
        ..PlaySnapshot::default()
    };
    let now = T0 - 10 * MS;
    let (output, music) = reports(now, &track);
    session.tick(
        now,
        &[],
        output,
        music,
        &mut track,
        &mut sink,
        &mut snapshot,
    );
    assert_eq!(snapshot.state, PlayState::Waiting);
    assert!(!snapshot.is_break_time);
}

#[test]
fn waiting_on_a_lead_in_is_a_break() {
    // The lead-in starts the clock long before gameplay: the intro is a break, also while
    // waiting, whatever the snapshot's slot held before (ADR-0191).
    let map = long_lead_in();
    let mut track = Track::default();
    let mut session = session(&map, &track);
    let mut sink = Sink::default();
    let mut snapshot = PlaySnapshot {
        is_break_time: false,
        ..PlaySnapshot::default()
    };
    let now = T0 - 10 * MS;
    let (output, music) = reports(now, &track);
    session.tick(
        now,
        &[],
        output,
        music,
        &mut track,
        &mut sink,
        &mut snapshot,
    );
    assert_eq!(snapshot.state, PlayState::Waiting);
    assert!(snapshot.is_break_time);
}

#[test]
fn the_clock_starts_on_the_first_report_before_the_first_object() {
    let map = beatmap();
    let track = Track::default();
    let start_time = session(&map, &track).start_time();
    // First object at 1000 ms with a 600 ms preempt: gameplay starts two seconds before it.
    assert_eq!(start_time, -1000.0);

    let mut states = Vec::new();
    let (_, track, _) = run(&map, MS, T0 + 1000 * MS, |s| {
        states.push((s.state, s.time));
    });
    // Waiting before the first report and on the tick that starts the clock.
    assert!(
        states[..11]
            .iter()
            .all(|&(state, time)| state == PlayState::Waiting && time == start_time)
    );
    assert_eq!(states[11].0, PlayState::Playing);
    // The track starts at frame 0 when time reaches 0: a second after the start.
    assert_eq!(
        track.commands,
        [Command::Pause, Command::Seek(0), Command::PlayAt(1000 * 48)]
    );
    // Then time runs with the output stream.
    let (_, time) = states[11 + 500];
    assert!((time - (start_time + 501.0)).abs() < 0.1, "{time}");
    assert!(states.windows(2).all(|w| w[0].1 <= w[1].1));
}

#[test]
fn ticks_are_deterministic_and_the_play_finishes() {
    let map = beatmap();
    let track = Track::default();
    let end = end_ns(&map, session(&map, &track).start_time());
    let snapshots = || {
        let mut out = Vec::new();
        let (session, _, sink) = run(&map, MS, end, |s| {
            out.push((s.state, s.time, s.cursor, s.circles.as_slice().to_vec()));
        });
        (out, session.log().events().to_vec(), sink.plays)
    };
    let (a, log, plays) = snapshots();
    // A second after the last object: passed, the results wait.
    assert_eq!(a.last().unwrap().0, PlayState::Passed);
    assert!(a.iter().any(|s| !s.3.is_empty()), "no circle was alive");
    assert!(!log.is_empty());
    assert!(plays > 0, "no hitsound was played");
    assert_eq!(snapshots(), (a, log, plays));
}

#[test]
fn the_snapshot_carries_every_judgement_that_shows_a_popup() {
    let map = beatmap();
    let track = Track::default();
    let end = end_ns(&map, session(&map, &track).start_time());
    let mut seen = 0;
    let mut shown = Vec::new();
    let (session, _, _) = run(&map, MS, end, |s| {
        shown.extend(s.judgements.since(seen).copied());
        seen = s.judgements.written();
    });
    let targets = slam_play::judgements::PopupTargets::new(&map, &ModSet::default());
    let expected: Vec<_> = session
        .log()
        .events()
        .iter()
        .filter_map(|j| targets.shown(j))
        .collect();
    assert!(!expected.is_empty());
    assert!(
        expected.len() < session.log().events().len(),
        "ticks show none"
    );
    assert_eq!(shown, expected);
}

#[test]
fn ticks_and_frames_do_not_allocate() {
    let map = beatmap();
    let mut track = Track::default();
    // The fake's own log must not allocate inside the check.
    track.reserve(16);
    let mut sink = Sink::default();
    let mut session = session(&map, &track);
    let mut events = events(&map, session.start_time(), T0);
    // The smoke key held through most of the play (ADR-0159).
    let (first, last) = (events[0].time_ns, events[events.len() - 1].time_ns);
    events.push(smoke_key(first + 1, true));
    events.push(smoke_key(first + (last - first) * 3 / 4, false));
    events.sort_by_key(|e| e.time_ns);
    // On to the results.
    let end = end_ns(&map, session.start_time()) + 1_100 * MS;
    let mut snapshot = PlaySnapshot::default();
    let mut view = view(&map);
    let mut textures = FrameTextures::default();
    // A continuous trail: the most parts.
    let piece = Some(SkinSprite::new(WHITE, 1.0, f32::MAX));
    textures.cursor = CursorTextures {
        cursor: piece,
        middle: piece,
        trail: piece,
        smoke: piece,
        ripple: piece,
        star: piece,
        config: CursorSkinConfig {
            disjoint: false,
            ..CursorSkinConfig::default()
        },
    };
    textures.follow_points = AnimationSprites::new(piece, SIXTY_FRAME_TIME);
    textures.meter = Some(slam_play::hit_error::MeterTextures {
        white: WHITE,
        disc: WHITE,
        gradient: WHITE,
        triangle: WHITE,
        outline: WHITE,
    });
    textures.disc = Some(WHITE);
    let mut batch = SpriteBatch::with_capacity(
        4096 + MAX_CURSOR_SPRITES
            + slam_play::resume::MAX_TARGET_SPRITES
            + slam_play::hit_error::MAX_HIT_ERROR_SPRITES
            + slam_play::smoke::MAX_SMOKE_POINTS
            + slam_play::ripple::MAX_RIPPLE_SPRITES,
    );
    view.ripples = true;
    let mut bodies = SliderBodies::new();
    let mut drawn = 0;
    let mut bodies_drawn = 0;
    let mut follow_points_drawn = 0;
    let mut smoke_points = 0;
    // The HUD's glyphs are only requested here: without a device they stay pending.
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let lazer = slam_ui::hud_layout::argon_defaults();
    let mut hud = hud_view(registry, &map, &lazer.gameplay);
    hud.request_glyphs(&mut glyphs);
    let mut text = SpriteBatch::with_capacity(256);
    let mut pending = 0;
    let white = WHITE;
    let mut background = BackgroundView::new(BackgroundSettings::default());

    assert_no_alloc(|| {
        let mut next = 0;
        let mut now = T0 - 10 * MS;
        while now <= end {
            let start = next;
            while next < events.len() && events[next].time_ns <= now {
                next += 1;
            }
            let (output, music) = reports(now, &track);
            session.tick(
                now,
                &events[start..next],
                output,
                music,
                &mut track,
                &mut sink,
                &mut snapshot,
            );
            batch.clear();
            text.clear();
            background.push(
                &mut batch,
                [640.0, 480.0],
                &snapshot,
                now,
                Some(white),
                false,
            );
            view.push(
                &mut batch,
                &mut bodies,
                &layout(),
                &snapshot,
                now + MS / 2,
                &textures,
            );
            bodies_drawn += bodies.as_slice().len();
            hud.update(
                1280.0,
                720.0,
                &snapshot.hud,
                snapshot.offset_panel.offset_ms,
            );
            hud.animate(&snapshot, now + MS / 2);
            hud.push_shapes(
                &mut batch,
                &snapshot,
                now + MS / 2,
                Some(white),
                textures.meter.as_ref(),
                &textures.hud,
            );
            pending += hud
                .push_text(&mut text, &snapshot, now, &mut glyphs, &textures.hud)
                .pending;
            view.push_cursor(
                &mut batch,
                &layout(),
                &snapshot,
                now + MS / 2,
                None,
                &textures,
            );
            smoke_points = smoke_points.max(view.smoke.point_count());
            drawn += snapshot.circles.as_slice().len();
            follow_points_drawn += view
                .follow_points
                .alive(snapshot.time_at(now + MS / 2))
                .count();
            now += 4 * MS;
        }
    });
    assert_eq!(snapshot.state, PlayState::Results);
    assert!(drawn > 0);
    assert!(bodies_drawn > 0);
    assert!(follow_points_drawn > 0);
    assert!(smoke_points > 0, "no smoke");
    assert!(snapshot.ripples.written() > 0, "no ripples");
    assert!(pending > 0);
    assert!(snapshot.hud.score > 0);
    assert_eq!(hud.texts()[0], format!("{:06}", snapshot.hud.score));
}

/// The HUD's long Russian texts and Chinese counter labels exercise the fallback fonts.
fn labels() -> HudLabels {
    HudLabels {
        info: slam_play::hud_info::InfoLabels {
            judgements: ["优", "良", "可", "失误"].map(String::from),
            score: "得分".into(),
            accuracy: "准确率".into(),
            combo: "连击".into(),
            clicks: ["次", "/秒"].map(String::from),
            longest_combo: ["最长", "连击"].map(String::from),
            black_box: "大黑框".into(),
        },
        guest: "游客".into(),
        practice: Default::default(),
        skip: "Пропустить".to_owned(),
        skip_hint: "Пробел".to_owned(),
        offset_zero: format!("{OFFSET_PLACEHOLDER} мс"),
        offset_earlier: format!("{OFFSET_PLACEHOLDER} мс (объекты появляются раньше)"),
        offset_later: format!("{OFFSET_PLACEHOLDER} мс (объекты появляются позже)"),
        attributes: Default::default(),
        menu: MenuLabels {
            paused: "пауза".to_owned(),
            failed: "провал".to_owned(),
            continue_button: "Продолжить".to_owned(),
            retry_button: "Заново".to_owned(),
            quit_button: "Выйти".to_owned(),
            save_replay: "Сохранить реплей".to_owned(),
            replay_saved: "Реплей сохранён".to_owned(),
            replay_unavailable: "Реплей недоступен".to_owned(),
            retry_count: format!("Перезапусков: {OFFSET_PLACEHOLDER}"),
            accuracy: format!("Точность: {OFFSET_PLACEHOLDER}"),
            practice_button: "Смотреть реплей".into(),
            practice_hint: "Просмотр пока недоступен".into(),
            combo: format!("Комбо: {OFFSET_PLACEHOLDER}"),
            max_combo: format!("Макс. комбо: {OFFSET_PLACEHOLDER}"),
            misses: format!("Промахи: {OFFSET_PLACEHOLDER}"),
            fail_progress: format!("{OFFSET_PLACEHOLDER} карты"),
            pause_keys: vec![("Esc".into(), "продолжить".into())],
            fail_keys: vec![("Esc".into(), "выйти".into())],
        },
        fps: FpsLabels {
            frame_time: format!("{OFFSET_PLACEHOLDER} мс"),
            fps: format!("{OFFSET_PLACEHOLDER} fps"),
            ..FpsLabels::english()
        },
    }
}

const LIMITS: Limits = Limits {
    max_texture_size: 4096,
    max_uniform_block_size: 16384,
    max_uniform_buffer_slots: 8,
    max_texture_slots: 8,
};

const WHITE: AtlasRegion = AtlasRegion {
    texture: TextureId(0),
    origin: Origin { x: 0, y: 0 },
    size: Extent {
        width: 4,
        height: 4,
    },
    uv: UvRect::FULL,
};

/// A score processor of the sessions' No Fail play that took `log`'s judgements, as
/// lazer's HUD binds it.
fn scored(map: &Beatmap, log: &[slam_osu::judgement::Judgement]) -> HudValues {
    let mut score = ScoreProcessor::for_play(map, &mods(vec![slam_osu::mods::Mod::NoFail]));
    for judgement in log {
        score.apply(judgement, false);
    }
    HudValues::of(&score)
}

#[test]
fn the_hud_shows_the_score_of_the_play() {
    let map = beatmap();
    let track = Track::default();
    let end = end_ns(&map, session(&map, &track).start_time());
    let mut first_judged = None;
    let mut seen = 0;
    let (session, _, _) = run(&map, MS, end, |s| {
        seen += 1;
        if first_judged.is_none() && s.hud.counts != [0; 4] {
            first_judged = Some(s.hud);
        }
    });
    assert!(seen > 0);
    let events = session.log().events();
    assert!(!events.is_empty());
    let first = first_judged.expect("the play scores");
    // The session adds what the score alone does not know.
    assert!(first.bpm > 0.0);
    let of_the_score = |hud: HudValues| HudValues {
        score: hud.score,
        accuracy: hud.accuracy,
        combo: hud.combo,
        hits: hud.hits,
        counts: hud.counts,
        ..HudValues::default()
    };
    assert_eq!(of_the_score(first), scored(&map, &events[..1]));
    let last = HudValues::of(session.score());
    assert_eq!(last, scored(&map, events));
    assert!(last.score > 0);
    assert_eq!(last.combo, session.log().statistics().combo);
}

/// A HUD of `layout` for a play of `map`.
fn hud_view(registry: Arc<FontRegistry>, map: &Beatmap, layout: &[LayoutElement]) -> HudView {
    let windows = slam_osu::hit_windows::HitWindows::new(map.difficulty.overall_difficulty);
    let labels = labels();
    HudView::new(
        registry,
        &labels,
        HudSetup {
            layout,
            windows: &windows,
            meter_hiding: &slam_play::hit_error::SpinnerHiding::new(map),
            song_progress: slam_play::song_progress::SongProgress::new(map),
            key_overlay: Some(slam_play::key_overlay::KeyAnimation::Stable.into()),
            beatmap: &slam_play::hud_info::BeatmapTexts {
                info: labels.info.clone(),
                mods: vec![slam_play::hud_info::HudMod {
                    acronym: "DT".into(),
                    colour: slam_render::Color::WHITE,
                    extended: "1.30x".into(),
                }],
                player: labels.guest.clone(),
                scores: (0..15)
                    .map(|i| slam_play::hud_info::BoardScore {
                        player: format!("Player {i}"),
                        score: i64::from(400 - 25 * i) * 1234,
                        accuracy: 0.95,
                        max_combo: 300,
                    })
                    .collect(),
                ..Default::default()
            },
            interface_scale: 1.0,
            animations: true,
        },
    )
}

fn view(map: &Beatmap) -> PlayView {
    let dir = common::skin::SampleDir::new(&[]);
    let chain = slam_skin::SkinChain::new(None, slam_skin::Skin::load(&dir.0).unwrap());
    let mods = CircleMods::new(&ModSet::default());
    let windows = slam_osu::hit_windows::HitWindows::new(map.difficulty.overall_difficulty);
    PlayView {
        circles: HitCircles {
            visuals: CircleVisuals::new(map, mods, CircleSettings::default(), None, &chain),
            style: CircleStyle::new(mods, &windows, &chain),
            config: CircleSkinConfig::new(&chain),
            kiai: slam_play::kiai::KiaiFlash::new(&map.control_points),
        },
        sliders: HitSliders {
            visuals: SliderVisuals::new(map, mods, CircleSettings::default(), None, &chain),
            snaking: Snaking::default(),
            arrows: slam_play::sliders::ArrowStyle::new(&chain),
            ball: slam_play::sliders::BallStyle::new(&chain),
        },
        spinners: slam_play::spinners::HitSpinners {
            visuals: slam_play::spinners::SpinnerVisuals::new(map),
            style: slam_play::spinners::SpinnerStyle::new(mods, &chain),
        },
        follow_points: slam_play::follow_points::FollowPoints::new(map),
        judgements: slam_play::judgements::JudgementView::new(
            map,
            mods,
            CircleSettings::default(),
            None,
            &chain,
            true,
        ),
        cursor: CursorView::default(),
        resume: slam_play::resume::ResumeView::default(),
        smoke: slam_play::smoke::SmokeView::new(),
        ripples: false,
        particles: slam_play::particles::CursorParticles::default(),
        cover: slam_play::mod_cover::ModCover::None,
        no_scope: None,
        bubbles: None,
        bloom: None,
    }
}

#[test]
fn a_frame_is_placed_between_ticks_by_the_clock() {
    let map = beatmap();
    let mut last = None;
    run(&map, 10 * MS, T0 + 500 * MS, |s| last = Some(s.clone()));
    let s = last.unwrap();
    assert_eq!(s.state, PlayState::Playing);
    // 4 ms after the tick, time is 4 ms later; never before the tick.
    let tick_ns = T0 + 500 * MS;
    assert!((s.time_at(tick_ns + 4 * MS) - (s.time + 4.0)).abs() < 0.01);
    assert_eq!(s.time_at(tick_ns - 4 * MS), s.time);
}

#[test]
fn the_play_judges_like_its_input_on_the_clock() {
    let map = beatmap();
    let track = Track::default();
    let start_time = session(&map, &track).start_time();
    let end = end_ns(&map, start_time);
    let (session, _, _) = run(&map, MS, end, |_| {});

    // The same input stepped on the same ticks, on the time the clock should give.
    let events = events(&map, start_time, T0);
    let mut live = LiveInput::new(Bindings::default(), layout());
    let mut rules = OsuRules::new(&map, &ModSet::default());
    let mut log = JudgementLog::with_capacity(rules.max_judgements());
    let mut next = 0;
    // The tick at `T0` starts the clock; the play steps from the next one.
    let mut now = T0 + MS;
    while now <= end {
        let start = next;
        while next < events.len() && events[next].time_ns <= now {
            next += 1;
        }
        let step = live.step(&events[start..next], now, &Started { start_time });
        rules.update(&step, &mut log);
        now += MS;
    }
    assert!(rules.is_complete());
    assert!(log.events().len() > 5);
    // The simulated reports truncate the nanoseconds per frame: the clock runs 16 ppm off
    // the exact time.
    let (got, expected) = (session.log().events(), log.events());
    assert_eq!(got.len(), expected.len());
    for (g, e) in got.iter().zip(expected) {
        assert_eq!((g.object, g.result), (e.object, e.result));
        assert!((g.time - e.time).abs() < 0.05, "{g:?} vs {e:?}");
    }
}

#[test]
fn a_refused_start_is_tried_again_on_the_next_tick() {
    let map = beatmap();
    let track = Track {
        refuse_play_at: true,
        ..Track::default()
    };
    let session = session(&map, &track);
    let mut states = Vec::new();
    let (session, track, _) = run_with(&map, session, track, MS, T0 + 100 * MS, |s| {
        states.push((s.state, s.time));
    });
    assert_eq!(session.clock_errors(), 1);
    // Waiting through the refused tick at `T0` and the retry 1 ms later.
    assert!(
        states[..12]
            .iter()
            .all(|&(state, _)| state == PlayState::Waiting)
    );
    assert_eq!(states[12].0, PlayState::Playing);
    assert!(
        (states[12].1 - (-1000.0 + 1.0)).abs() < 0.1,
        "{}",
        states[12].1
    );
    assert_eq!(
        track.commands,
        [
            Command::Pause,
            Command::Seek(0),
            Command::Pause,
            Command::Seek(0),
            Command::PlayAt(1001 * 48),
        ]
    );
}

#[test]
fn the_play_starts_at_its_start_time_with_offsets() {
    let map = beatmap();
    for offsets in [
        Offsets {
            global_ms: 25.0,
            beatmap_ms: 0.0,
        },
        Offsets {
            global_ms: 0.0,
            beatmap_ms: -40.0,
        },
    ] {
        let track = Track::default();
        let session = session_with(&map, &track, offsets);
        let mut states = Vec::new();
        let (_, track, _) = run_with(&map, session, track, MS, T0 + 100 * MS, |s| {
            states.push((s.state, s.time));
        });
        assert_eq!(states[11].0, PlayState::Playing);
        assert!(
            (states[11].1 - (-1000.0 + 1.0)).abs() < 0.1,
            "{offsets:?}: {}",
            states[11].1
        );
        // Game time is the track time plus the offsets: the track starts when game time
        // reaches the offsets.
        let total = offsets.global_ms + offsets.beatmap_ms;
        let frame = ((1000.0 + total) * 48.0).round() as u64;
        assert_eq!(
            track.commands.last(),
            Some(&Command::PlayAt(frame)),
            "{offsets:?}"
        );
    }
}

/// The test beatmap with its objects `delay` ms later, decoded anew so that nested objects
/// and spinner ends move too.
fn delayed(delay: f64) -> Beatmap {
    let (head, objects) = common::MAP.split_once("[HitObjects]\n").unwrap();
    let mut text = format!("{head}[HitObjects]\n");
    for line in objects.lines() {
        let mut fields: Vec<String> = line.split(',').map(str::to_owned).collect();
        let shift = |field: &str| (field.parse::<f64>().unwrap() + delay).to_string();
        fields[2] = shift(&fields[2]);
        // A spinner's end time.
        if fields[3].parse::<u32>().unwrap() & 8 != 0 {
            fields[5] = shift(&fields[5]);
        }
        text.push_str(&fields.join(","));
        text.push('\n');
    }
    Beatmap::decode(text.as_bytes()).unwrap()
}

fn press(time_ns: u64, kind: InputKind) -> InputEvent {
    InputEvent { time_ns, kind }
}

fn space(time_ns: u64) -> InputEvent {
    press(
        time_ns,
        InputKind::Key {
            scancode: 44,
            down: true,
        },
    )
}

/// Ticks a play of `map` every millisecond until `end_ns` with `presses` and no other
/// input, recording the time and skip availability of every playing tick.
fn run_presses(map: &Beatmap, presses: &[InputEvent], end_ns: u64) -> (Vec<(f64, bool)>, Track) {
    let track = Track::default();
    let session = session(map, &track);
    let (ticks, track, _) = run_presses_with(session, track, presses, end_ns);
    (ticks, track)
}

fn run_presses_with(
    mut session: PlaySession,
    mut track: Track,
    presses: &[InputEvent],
    end_ns: u64,
) -> (Vec<(f64, bool)>, Track, PlaySession) {
    let mut sink = Sink::default();
    let mut snapshot = PlaySnapshot::default();
    let mut ticks = Vec::new();
    let mut next = 0;
    let mut now = T0 - 10 * MS;
    while now <= end_ns {
        let start = next;
        while next < presses.len() && presses[next].time_ns <= now {
            next += 1;
        }
        let (output, music) = reports(now, &track);
        session.tick(
            now,
            &presses[start..next],
            output,
            music,
            &mut track,
            &mut sink,
            &mut snapshot,
        );
        if snapshot.state != PlayState::Waiting {
            ticks.push((snapshot.time, snapshot.skip_available));
        }
        now += MS;
    }
    (ticks, track, session)
}

#[test]
fn a_long_lead_in_is_skipped_to_a_second_before_gameplay_starts() {
    let mut map = beatmap();
    map.audio_lead_in = 10000.0;
    let track = Track::default();
    // The first object at 1000 ms: gameplay starts at −1000, the skip goes to −2000.
    assert_eq!(session(&map, &track).start_time(), -9000.0);

    let (ticks, track) = run_presses(&map, &[space(T0 + 100 * MS)], T0 + 300 * MS);
    // Playing ticks start at `T0` + 1 ms; the press is on the 100th.
    assert!(ticks[..99].iter().all(|&(_, available)| available));
    // The picture and music dip for 100 ms on the old clock (ADR-0160); the tick after
    // the seek runs from the target.
    assert!(ticks[99..200].iter().all(|&(_, available)| !available));
    let (time, _) = ticks[199];
    assert!(time < -8000.0, "{time}");
    let (time, available) = ticks[200];
    assert!((time - (-2000.0 + 1.0)).abs() < 0.1, "{time}");
    assert!(!available);
    // Track frame 0 plays when time reaches 0: 2 s after the skip.
    assert_eq!(
        track.commands,
        [
            Command::Pause,
            Command::Seek(0),
            Command::PlayAt(9000 * 48),
            Command::Pause,
            Command::Seek(0),
            Command::PlayAt(2200 * 48),
        ]
    );
}

/// The player's skip dips the music out, seeks, and brings it back (ADR-0160); the
/// snapshot tells the draw side when the dip began.
#[test]
fn a_skip_dips_the_music_around_its_seek() {
    let map = long_lead_in();
    let track = Track::default();
    let mut session = session(&map, &track);
    let mut track = track;
    let mut sink = Sink::default();
    let mut snapshot = PlaySnapshot::default();
    let mut dips = Vec::new();
    let mut now = T0 - 10 * MS;
    while now <= T0 + 500 * MS {
        let presses: &[InputEvent] = if now == T0 + 100 * MS {
            &[space(T0 + 100 * MS)]
        } else {
            &[]
        };
        let (output, music) = reports(now, &track);
        session.tick(
            now,
            presses,
            output,
            music,
            &mut track,
            &mut sink,
            &mut snapshot,
        );
        dips.push((now, snapshot.skip_dip_ns));
        now += MS;
    }
    let fades: Vec<f32> = track
        .adjustments
        .iter()
        .filter_map(|a| match a {
            TrackAdjustment::Fade { volume, .. } => Some(*volume),
            _ => None,
        })
        .collect();
    assert_eq!(fades, [0.0, 1.0]);
    let dipping: Vec<_> = dips.iter().filter(|(_, d)| d.is_some()).collect();
    assert!(dipping.iter().all(|(_, d)| *d == Some(T0 + 100 * MS)));
    // From the press to the end of the fade in.
    assert_eq!(dipping.len(), 350);
}

#[test]
fn a_late_first_object_is_skipped_on_the_track() {
    let map = delayed(29000.0);
    let track = Track::default();
    assert_eq!(session(&map, &track).start_time(), 0.0);

    let (ticks, track) = run_presses(&map, &[space(T0 + 100 * MS)], T0 + 200 * MS);
    // Playing ticks start at `T0` + 1 ms; the press is on the 100th.
    assert!(ticks[..99].iter().all(|&(_, available)| available));
    // Gameplay starts at 28 s: the track seeks to 27 s.
    assert_eq!(track.commands.last(), Some(&Command::Seek(27000 * 48)));
}

#[test]
fn the_second_extra_mouse_button_skips_too() {
    let map = delayed(29000.0);
    let x2 = press(
        T0 + 100 * MS,
        InputKind::MouseButton {
            button: MouseButton::X2,
            down: true,
        },
    );
    let (_, track) = run_presses(&map, &[x2], T0 + 200 * MS);
    assert_eq!(track.commands.last(), Some(&Command::Seek(27000 * 48)));
}

#[test]
fn nothing_is_skipped_without_time_to_skip() {
    // Gameplay starts at −1000, where the play starts: no skip.
    let map = beatmap();
    let (ticks, track) = run_presses(&map, &[space(T0 + 100 * MS)], T0 + 200 * MS);
    assert!(ticks.iter().all(|&(_, available)| !available));
    assert_eq!(
        track.commands,
        [Command::Pause, Command::Seek(0), Command::PlayAt(1000 * 48)]
    );

    // Released keys and other keys do not skip.
    let map = delayed(29000.0);
    let presses = [
        press(
            T0 + 100 * MS,
            InputKind::Key {
                scancode: 44,
                down: false,
            },
        ),
        press(
            T0 + 110 * MS,
            InputKind::Key {
                scancode: 29,
                down: true,
            },
        ),
    ];
    let (_, track) = run_presses(&map, &presses, T0 + 200 * MS);
    assert!(!track.commands.contains(&Command::Seek(27000 * 48)));
}

#[test]
fn a_skip_does_not_allocate() {
    let map = delayed(29000.0);
    let mut track = Track::default();
    track.reserve(16);
    let mut sink = Sink::default();
    let mut session = session(&map, &track);
    let mut snapshot = PlaySnapshot::default();
    let presses = [space(T0 + 100 * MS)];

    assert_no_alloc(|| {
        let mut now = T0 - 10 * MS;
        while now <= T0 + 200 * MS {
            let events: &[InputEvent] = if now == T0 + 100 * MS { &presses } else { &[] };
            let (output, music) = reports(now, &track);
            session.tick(
                now,
                events,
                output,
                music,
                &mut track,
                &mut sink,
                &mut snapshot,
            );
            now += MS;
        }
    });
    assert_eq!(track.commands.last(), Some(&Command::Seek(27000 * 48)));
}

/// The lead-in map of `a_long_lead_in_is_skipped_to_a_second_before_gameplay_starts`: the
/// play starts at −9000, the skip period ends at −2000.
fn long_lead_in() -> Beatmap {
    let mut map = beatmap();
    map.audio_lead_in = 10000.0;
    map
}

#[test]
fn the_skip_period_ends_a_second_before_gameplay_starts() {
    let map = long_lead_in();
    // Tick time −2001: too near the target for the dip (ADR-0160), skipped to −2000 at
    // once, the track plays 2 s later.
    let (_, track) = run_presses(&map, &[space(T0 + 6999 * MS)], T0 + 7100 * MS);
    assert_eq!(track.commands.last(), Some(&Command::PlayAt(8999 * 48)));
    // Tick time −2000: no skip.
    let (ticks, track) = run_presses(&map, &[space(T0 + 7000 * MS)], T0 + 7100 * MS);
    assert_eq!(track.commands.len(), 3);
    // Ticks start at `T0` + 1 ms, at −8999.
    assert!(ticks[6998].1);
    assert!(!ticks[6999].1 && !ticks[7000].1);
}

#[test]
fn a_press_before_the_clock_starts_does_not_skip() {
    let map = long_lead_in();
    let (ticks, track) = run_presses(&map, &[space(T0 - 5 * MS)], T0 + 100 * MS);
    assert_eq!(track.commands.len(), 3);
    assert!(ticks.iter().all(|&(_, available)| available));
}

#[test]
fn a_skip_lands_on_its_target_with_offsets() {
    let map = delayed(29000.0);
    let offsets = Offsets {
        global_ms: 25.0,
        beatmap_ms: -40.0,
    };
    let track = Track::default();
    let session = session_with(&map, &track, offsets);
    let (ticks, track, _) =
        run_presses_with(session, track, &[space(T0 + 100 * MS)], T0 + 300 * MS);
    // Game time 27000 is track time 27015.
    assert_eq!(track.commands.last(), Some(&Command::Seek(27015 * 48)));
    assert!(!ticks[99].1);
}

#[test]
fn a_refused_skip_is_tried_again_on_the_next_tick() {
    let map = long_lead_in();
    // Start: pause, seek, play_at; the skip's seek back to track frame 0 is refused.
    let track = Track {
        refuse_seek_after: Some(3),
        ..Track::default()
    };
    let session = session(&map, &track);
    let (ticks, track, session) =
        run_presses_with(session, track, &[space(T0 + 100 * MS)], T0 + 300 * MS);
    assert_eq!(session.clock_errors(), 1);
    assert!(!ticks[199].1 && !ticks[200].1);
    // Retried 1 ms later: the clock runs again from −2000.
    assert_eq!(track.commands.last(), Some(&Command::PlayAt(2201 * 48)));
    let (time, _) = ticks[250];
    assert!((time - (-2000.0 + 50.0)).abs() < 0.1, "{time}");
}

// ---- Pausing, failing, restarting and quitting ----

const ESCAPE: u16 = 41;
const GRAVE: u16 = 53;
const LCTRL: u16 = 224;
const Z: u16 = 29;
const F10: u16 = 67;
const MINUS: u16 = 45;
const EQUALS: u16 = 46;
const ENTER: u16 = 40;
const SPACE: u16 = 44;
const DOWN: u16 = 81;
const UP: u16 = 82;
const F1: u16 = 58;

/// A play ticked every millisecond by hand, with the events of each tick given.
struct Driver {
    session: PlaySession,
    track: Track,
    sink: Sink,
    snapshot: PlaySnapshot,
    now: u64,
    /// The menu's sounds asked for since [`Driver::take_cues`].
    cues: MenuCues,
    /// When the output's stream started.
    stream_ns: u64,
    /// The last reports of an output that is lost.
    lost: Option<(Option<PositionSnapshot>, Option<MusicSnapshot>)>,
}

/// The sizes of a skin's pause buttons.
const PAUSE_BUTTONS: [[f32; 2]; 3] = [[300.0, 90.0]; 3];

/// Where the menu `kind` has its parts in the driver's style on a window that large.
fn menu_layout(width: f32, height: f32, kind: MenuKind) -> MenuLayout {
    let menu = MenuSnapshot {
        kind,
        style: MenuStyle::Stable,
        stable_sizes: PAUSE_BUTTONS,
        ..MenuSnapshot::default()
    };
    MenuLayout::of(width, height, &menu)
}

impl Driver {
    /// A play of `map` with `mods`, ticked until the clock started.
    fn new(map: &Beatmap, mods: ModSet) -> Driver {
        Driver::with_profile(map, mods, RulesProfile::Lazer)
    }

    /// [`Driver::new`] with the rules of `profile`.
    fn with_profile(map: &Beatmap, mods: ModSet, profile: RulesProfile) -> Driver {
        Driver::with_offsets(map, mods, profile, Offsets::default())
    }

    fn with_offsets(
        map: &Beatmap,
        mods: ModSet,
        profile: RulesProfile,
        offsets: Offsets,
    ) -> Driver {
        let mut track = Track::default();
        track.reserve(256);
        let (sounds, _) = hitsounds(map, &["normal-hitnormal.wav", "soft-hitnormal.wav"]);
        let mut session = PlaySession::new(
            map,
            &mods,
            profile,
            &track,
            LiveInput::new(Bindings::default(), layout()),
            GameplaySounds::new(map, sounds, SoundSettings::for_mods(&mods))
                .with_fail_sound(Some(Arc::new(
                    Sample::from_interleaved(vec![0.1; 2 * 10], RATE, 2).unwrap(),
                )))
                .with_combo_break_sound(Some(Arc::new(
                    Sample::from_interleaved(vec![0.2; 2 * 10], RATE, 2).unwrap(),
                )))
                .with_pause_loop(Some(Arc::new(
                    Sample::from_interleaved(vec![0.3; 2 * 10], RATE, 2).unwrap(),
                ))),
            offsets,
        );
        // Menus that open with nothing selected, as stable's do.
        let scheme = slam_ui::theme::ColourScheme::default();
        session.set_menu_style(MenuStyle::Stable, scheme, PAUSE_BUTTONS);
        let mut driver = Driver {
            session,
            track,
            // Room for the looping voices, so recording them does not allocate in the
            // allocation checks.
            sink: Sink {
                looping: Vec::with_capacity(64),
                ..Sink::default()
            },
            snapshot: PlaySnapshot::default(),
            now: T0,
            cues: MenuCues::default(),
            stream_ns: T0,
            lost: None,
        };
        driver.tick(&[]);
        driver.tick(&[]);
        assert_eq!(driver.state(), PlayState::Playing);
        driver
    }

    fn tick(&mut self, events: &[InputEvent]) {
        let (output, music) = self
            .lost
            .unwrap_or_else(|| reports_from(self.stream_ns, self.now, &self.track));
        if self.lost.is_some() {
            self.session.hold_without_output(self.now, &mut self.sink);
        }
        self.session.tick(
            self.now,
            events,
            output,
            music,
            &mut self.track,
            &mut self.sink,
            &mut self.snapshot,
        );
        let cues = self.snapshot.menu_cues;
        self.cues.hover |= cues.hover;
        self.cues.confirm |= cues.confirm;
        self.cues.click |= cues.click;
        self.now += MS;
    }

    /// The output fails: its reports stop here.
    fn lose_output(&mut self) {
        self.lost = Some(reports_from(self.stream_ns, self.now, &self.track));
    }

    /// Another output opens in place of the lost one, with a player and a mixer of its own.
    fn find_output(&mut self) {
        self.lost = None;
        self.stream_ns = self.now;
        self.track = Track::default();
        self.track.reserve(256);
        self.sink = Sink {
            looping: Vec::with_capacity(64),
            ..Sink::default()
        };
        self.session.change_output(&self.track, 0.0);
    }

    fn take_cues(&mut self) -> MenuCues {
        std::mem::take(&mut self.cues)
    }

    /// Ticks for `ms` milliseconds without input.
    fn run(&mut self, ms: u64) {
        for _ in 0..ms {
            self.tick(&[]);
        }
    }

    /// Ticks without input until the game time reaches `time`.
    fn run_to(&mut self, time: f64) {
        while self.snapshot.time < time {
            self.tick(&[]);
        }
    }

    /// Ticks without input until `done` holds, at most `ms` milliseconds.
    fn run_until(&mut self, ms: u64, done: impl Fn(&PlaySnapshot) -> bool) {
        for _ in 0..ms {
            if done(&self.snapshot) {
                return;
            }
            self.tick(&[]);
        }
        assert!(done(&self.snapshot), "not reached in {ms} ms");
    }

    fn state(&self) -> PlayState {
        self.snapshot.state
    }

    fn key(&self, scancode: u16, down: bool) -> InputEvent {
        press(self.now, InputKind::Key { scancode, down })
    }

    /// Moves the cursor to osu!pixel `at`.
    fn mouse(&self, at: Vec2) -> InputEvent {
        let window = layout().to_window(at);
        press(
            self.now,
            InputKind::MouseMove {
                x: window.x,
                y: window.y,
            },
        )
    }

    /// Moves the mouse to the middle of button `index` of menu `kind`.
    fn menu_mouse(&self, kind: MenuKind, index: usize) -> InputEvent {
        let [width, height] = layout().window_size();
        let ([x, y], [w, h]) = menu_layout(width, height, kind).button(index);
        press(
            self.now,
            InputKind::MouseMove {
                x: x + w / 2.0,
                y: y + h / 2.0,
            },
        )
    }

    /// Presses and releases `scancode` on one tick.
    fn tap(&mut self, scancode: u16) {
        let events = [self.key(scancode, true), self.key(scancode, false)];
        self.tick(&events);
    }

    /// Holds `scancode` (with `modifier` if any) for `ms` milliseconds, then releases.
    fn hold(&mut self, modifier: Option<u16>, scancode: u16, ms: u64) {
        let mut down = Vec::new();
        down.extend(modifier.map(|m| self.key(m, true)));
        down.push(self.key(scancode, true));
        self.tick(&down);
        self.run(ms);
        let mut up = vec![self.key(scancode, false)];
        up.extend(modifier.map(|m| self.key(m, false)));
        self.tick(&up);
    }
}

fn mods(list: Vec<slam_osu::mods::Mod>) -> ModSet {
    ModSet::new(list).unwrap()
}

#[test]
fn a_pause_stops_the_clock_and_a_click_on_the_cursor_resumes_it_where_it_was() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    let at = Vec2::new(300.0, 300.0);
    let moved = d.mouse(at);
    d.tick(&[moved]);
    d.run_to(1500.0);

    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
    assert_eq!(d.track.commands.last(), Some(&Command::Pause));
    let paused = d.snapshot.time;
    d.run(500);
    assert_eq!(d.state(), PlayState::Paused);
    assert_eq!(d.snapshot.time, paused);
    assert!((d.snapshot.time_at(d.now) - paused).abs() < 1.0);

    // Continue: the cursor where gameplay paused has to be clicked.
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Resuming);
    assert_eq!(d.snapshot.resume_target, at);
    // Clicking 14 osu!pixels off misses the cursor (its right edge is outside).
    let off = d.mouse(Vec2::new(at.x + 14.0, at.y));
    d.tick(&[off]);
    d.tap(Z);
    assert_eq!(d.state(), PlayState::Resuming);
    // Smoke does not resume.
    let on = d.mouse(Vec2::new(at.x - 14.0, at.y + 13.0));
    d.tick(&[on]);
    d.tap(6);
    assert_eq!(d.state(), PlayState::Resuming);
    d.run(300);
    assert_eq!(d.snapshot.time, paused);

    let log = d.session.log().events().len();
    let click = d.key(Z, true);
    d.tick(&[click]);
    assert_eq!(d.state(), PlayState::Playing);
    assert_eq!(d.track.commands.last(), Some(&Command::Play));
    // The press that resumed holds the left button without pressing it.
    d.run(1);
    assert!(d.session.input().held().contains(Actions::LEFT));
    assert_eq!(d.session.log().events().len(), log);
    d.run(99);
    let time = d.snapshot.time;
    assert!(
        (time - (paused + 100.0)).abs() < 2.0,
        "{time} after {paused}"
    );
}

#[test]
fn with_the_os_cursor_only_the_resume_target_is_drawn() {
    const CURSOR: TextureId = TextureId(1);
    const DISC: TextureId = TextureId(2);
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    let mut view = view(&map);
    let mut textures = FrameTextures::default();
    textures.cursor.cursor = Some(SkinSprite::new(
        AtlasRegion {
            texture: CURSOR,
            ..WHITE
        },
        1.0,
        f32::MAX,
    ));
    textures.disc = Some(AtlasRegion {
        texture: DISC,
        ..WHITE
    });
    let mut batch = SpriteBatch::new();
    let moved = d.mouse(Vec2::new(300.0, 300.0));
    d.tick(&[moved]);
    d.run_to(1500.0);
    // Playing with the OS cursor: the scene calls `push_resume` alone, which draws nothing,
    // while `push_cursor` would draw the skin's cursor.
    view.push_resume(&mut batch, &layout(), &d.snapshot, d.now, &textures);
    assert_eq!(batch.len(), 0);
    view.push_cursor(&mut batch, &layout(), &d.snapshot, d.now, None, &textures);
    assert!(batch.batches().iter().any(|b| b.texture == CURSOR));
    batch.clear();
    d.tap(ESCAPE);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Resuming);
    view.push_resume(&mut batch, &layout(), &d.snapshot, d.now, &textures);
    let drawn: Vec<TextureId> = batch.batches().iter().map(|b| b.texture).collect();
    assert_eq!(drawn.first(), Some(&DISC), "the target is drawn: {drawn:?}");
}

#[test]
fn while_resuming_the_overlay_cursor_follows_the_window_and_gameplay_cursor_hides() {
    const CURSOR: TextureId = TextureId(1);
    const DISC: TextureId = TextureId(2);
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    let mut view = view(&map);
    let mut textures = FrameTextures::default();
    let cursor = AtlasRegion {
        texture: CURSOR,
        ..WHITE
    };
    textures.cursor.cursor = Some(SkinSprite::new(cursor, 1.0, f32::MAX));
    textures.disc = Some(AtlasRegion {
        texture: DISC,
        ..WHITE
    });
    let mut batch = SpriteBatch::new();
    // The textures of a frame's sprites, in order.
    fn drawn(
        view: &mut PlayView,
        textures: &FrameTextures,
        d: &Driver,
        batch: &mut SpriteBatch,
    ) -> Vec<TextureId> {
        batch.clear();
        view.push_cursor(batch, &layout(), &d.snapshot, d.now, None, textures);
        batch.batches().iter().map(|b| b.texture).collect()
    }

    let at = Vec2::new(300.0, 300.0);
    let moved = d.mouse(at);
    d.tick(&[moved]);
    d.run_to(1500.0);
    assert_eq!(drawn(&mut view, &textures, &d, &mut batch), [CURSOR]);
    d.tap(ESCAPE);
    // Paused: gameplay's cursor stays where it was.
    let away = d.mouse(Vec2::new(100.0, 100.0));
    d.tick(&[away]);
    assert_eq!(drawn(&mut view, &textures, &d, &mut batch), [CURSOR]);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Resuming);
    // The target under the overlay's cursor, which is where the window's is.
    assert_eq!(drawn(&mut view, &textures, &d, &mut batch), [DISC, CURSOR]);
    assert_eq!(d.snapshot.resume_cursor, Vec2::new(100.0, 100.0));
    let window = layout().to_window(Vec2::new(100.0, 100.0));
    let cursor_quad = &batch.vertices()[batch.len() * 4 - 4..];
    let centre_x = cursor_quad.iter().map(|v| v.position[0]).sum::<f32>() / 4.0;
    assert!(
        (centre_x - window.x).abs() < 1e-3,
        "{centre_x} {}",
        window.x
    );

    // The overlay's cursor and trail draw without allocating, gameplay's hidden.
    let mut frames =
        SpriteBatch::with_capacity(MAX_CURSOR_SPRITES + slam_play::resume::MAX_TARGET_SPRITES);
    for step in 0..8 {
        let moved = d.mouse(Vec2::new(100.0 + 20.0 * step as f32, 100.0));
        d.tick(&[moved]);
        let (snapshot, now) = (&d.snapshot, d.now);
        assert_no_alloc(|| {
            frames.clear();
            view.push_cursor(&mut frames, &layout(), snapshot, now, None, &textures);
        });
    }
    assert_eq!(d.state(), PlayState::Resuming);

    let on = d.mouse(at);
    d.tick(&[on]);
    let click = d.key(Z, true);
    d.tick(&[click]);
    assert_eq!(d.state(), PlayState::Playing);
    d.run(1);
    assert_eq!(drawn(&mut view, &textures, &d, &mut batch), [CURSOR]);
}

#[test]
fn releases_while_paused_reach_gameplay_on_resume() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_to(1500.0);
    let down = d.key(Z, true);
    d.tick(&[down]);
    d.run(5);
    assert!(d.session.input().held().contains(Actions::LEFT));
    d.tap(ESCAPE);
    let up = d.key(Z, false);
    d.tick(&[up]);
    // A press while paused is not delivered.
    let x = d.key(27, true);
    d.tick(&[x]);
    // The cursor never moved: it is hidden, and gameplay resumes at once.
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Playing);
    d.run(2);
    assert_eq!(d.session.input().held(), Actions::NONE);
}

#[test]
fn a_second_pause_waits_for_the_cooldown() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.run_to(1500.0);
    d.tap(ESCAPE);
    let paused = d.snapshot.time;
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Playing);
    d.run_to(paused + 990.0);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Playing);
    d.run_to(paused + 1000.0);
    // The middle mouse button pauses too.
    let middle = press(
        d.now,
        InputKind::MouseButton {
            button: MouseButton::Middle,
            down: true,
        },
    );
    d.tick(&[middle]);
    assert_eq!(d.state(), PlayState::Paused);
}

#[test]
fn the_intro_is_a_break_without_cooldown_or_resume_cursor() {
    let map = delayed(5000.0);
    let mut d = Driver::new(&map, ModSet::default());
    let moved = d.mouse(Vec2::new(100.0, 100.0));
    d.tick(&[moved]);
    d.run_to(500.0);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Playing);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
}

#[test]
fn escape_while_waiting_for_the_click_pauses_again() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    let moved = d.mouse(Vec2::new(200.0, 200.0));
    d.tick(&[moved]);
    d.run_to(1500.0);
    d.tap(ESCAPE);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Resuming);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
}

#[test]
fn running_out_of_health_fails_and_stops_after_the_fail_animation() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_until(10_000, |s| s.state == PlayState::Failing);
    assert_eq!(d.snapshot.health, 0.0);
    assert!(d.session.health().has_failed());
    let failed_at = d.session.counted_judgements();
    // Gameplay runs on for 2.5 s, without counting judgements or pausing.
    d.tap(ESCAPE);
    d.run(2_490);
    assert_eq!(d.state(), PlayState::Failed);
    let mut d = Driver::new(&map, ModSet::default());
    d.run_until(10_000, |s| s.state == PlayState::Failing);
    let time = d.snapshot.time;
    let hud = d.snapshot.hud;
    // The judgement that fails scores; the score is failed.
    let score = d.session.score();
    assert!(score.has_failed());
    let scored: u32 = HitResult::ALL
        .iter()
        .map(|&r| score.statistics().count(r))
        .sum();
    assert_eq!(scored as usize, failed_at);
    d.run(2_490);
    assert_eq!(d.state(), PlayState::Failing);
    // Judgements after the fail do not score: the misses leave the accuracy.
    assert_eq!(d.snapshot.hud, hud);
    assert!(d.session.log().events().len() > failed_at);
    // The track slows down to a stop: t − t²/5000 ms of gameplay in t ms.
    let slowed = 2_490.0 - 2_490.0 * 2_490.0 / 5_000.0;
    assert!(
        (d.snapshot.time - time - slowed).abs() < 5.0,
        "{} after {time}",
        d.snapshot.time
    );
    assert_eq!(d.session.counted_judgements(), failed_at);
    d.run(20);
    assert_eq!(d.state(), PlayState::Failed);
    assert_eq!(d.track.commands.last(), Some(&Command::Pause));
    let stopped = d.snapshot.time;
    d.run(100);
    assert_eq!(d.snapshot.time, stopped);
    // Back now quits.
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Exited);
    assert!(d.session.has_exited());
}

#[test]
fn no_fail_plays_to_the_end() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.run_until(12_000, |s| s.state == PlayState::Passed);
    assert!(!d.session.health().has_failed());
    assert_eq!(d.snapshot.health, 0.0);
}

#[test]
fn accuracy_challenge_fails_when_the_accuracy_drops() {
    use slam_osu::mods::{AccuracyChallengeSettings, AccuracyMode, Mod};
    let map = beatmap();
    let challenge = |mode| {
        mods(vec![Mod::AccuracyChallenge(AccuracyChallengeSettings {
            accuracy_judge_mode: mode,
            ..AccuracyChallengeSettings::default()
        })])
    };
    // The accuracy so far is 0 after the first miss.
    let mut d = Driver::new(&map, challenge(AccuracyMode::Standard));
    d.run_until(10_000, |s| s.state == PlayState::Failing);
    assert_eq!(d.session.counted_judgements(), 1);
    assert!(d.snapshot.health > 0.0);
    // The default watches the best accuracy still possible: on this short map one miss
    // already takes it below 90 %.
    let mut d = Driver::new(&map, challenge(AccuracyMode::MaximumAchievable));
    d.run_until(10_000, |s| s.state == PlayState::Failing);
    assert_eq!(d.session.counted_judgements(), 1);
    assert!(d.session.score().maximum_accuracy() < 0.9);
    assert!(d.snapshot.health > 0.0);
}

// ---- Passing and the results ----

/// A play with No Fail ticked until it passed: every object missed.
fn passed(map: &Beatmap) -> Driver {
    let mut d = Driver::new(map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.run_until(12_000, |s| s.state == PlayState::Passed);
    d
}

#[test]
fn passing_shows_the_results_a_second_later() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    let mut last = None;
    for _ in 0..12_000 {
        d.tick(&[]);
        if d.state() == PlayState::Passed {
            break;
        }
        assert!(d.session.results().is_none());
        last = d.session.log().events().last().map(|j| j.time);
    }
    assert_eq!(d.state(), PlayState::Passed);
    // Every judgement is in, the last one on the previous step: passed on the next step.
    let last = last.unwrap();
    assert_eq!(
        d.session.counted_judgements(),
        d.session.log().events().len()
    );
    assert!(
        d.snapshot.time > last && d.snapshot.time - last < 1.5,
        "{last}"
    );
    let results = d.session.results().unwrap();
    assert_eq!(results.statistics, *d.session.log().statistics());
    assert_eq!(
        results.maximum_statistics,
        *d.session.score().maximum_statistics()
    );
    assert!(results.maximum_statistics.max_combo > 0);
    assert_eq!(results.score, d.snapshot.hud.score);
    assert_eq!(results.rank, slam_osu::scoring::ScoreRank::D);

    let time = d.snapshot.time;
    let commands = d.track.commands.len();
    assert_no_alloc(|| {
        // Gameplay runs on for a second of real time.
        d.run(999);
        assert_eq!(d.state(), PlayState::Passed);
        assert!(d.snapshot.time > time + 990.0);
        assert!(d.snapshot.clock.is_some());
        d.run(1);
        assert_eq!(d.state(), PlayState::Results);
        d.run(100);
    });
    assert_eq!(d.state(), PlayState::Results);
    assert_eq!(d.session.results(), Some(results));
    // Gameplay stopped, the track plays on.
    assert!(d.snapshot.clock.is_none());
    assert!(d.snapshot.time < time + 1_001.0);
    assert_eq!(d.track.commands.len(), commands);
    // Back leaves the results, which stay.
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Exited);
    assert!(d.session.has_exited());
    assert_eq!(d.session.results(), Some(results));
}

#[test]
fn pausing_after_passing_shows_the_results_at_once() {
    let map = beatmap();
    let mut d = passed(&map);
    d.run(100);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Results);
    assert!(d.session.results().is_some());
    assert_ne!(d.track.commands.last(), Some(&Command::Pause));
    // Quick exit leaves the results.
    d.hold(Some(LCTRL), GRAVE, 200);
    assert_eq!(d.state(), PlayState::Exited);
}

#[test]
fn the_snapshot_carries_every_judgement_the_hit_error_meter_shows() {
    let map = beatmap();
    let track = Track::default();
    let end = end_ns(&map, session(&map, &track).start_time());
    let mut seen = 0;
    let mut shown = Vec::new();
    let (session, _, _) = run(&map, MS, end, |s| {
        shown.extend(s.hit_errors.since(seen).copied());
        seen = s.hit_errors.written();
    });
    let targets = slam_play::hit_error::HitErrorTargets::new(&map);
    let expected: Vec<_> = session
        .log()
        .events()
        .iter()
        .filter_map(|j| targets.error(j))
        .collect();
    assert_eq!(shown, expected);
}

#[test]
fn hits_reach_the_meter_and_a_quick_retry_starts_it_over() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    let circle = &map.hit_objects[0];
    let at = d.mouse(circle.stacked_position());
    d.tick(&[at]);
    d.run_to(circle.start_time - 10.0);
    d.tap(Z);
    let errors: Vec<_> = d.snapshot.hit_errors.since(0).copied().collect();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].result, HitResult::Great);
    // Pressed on the middle.
    let aims: Vec<_> = d.snapshot.aim_errors.since(0).copied().collect();
    assert_eq!(aims.len(), 1, "{aims:?}");
    assert_eq!(aims[0].time, errors[0].time);
    assert!(aims[0].absolute.iter().all(|v| v.abs() < 0.02), "{aims:?}");
    assert!((errors[0].offset - (errors[0].time - circle.start_time)).abs() < 1e-9);
    // About 10 ms early: pressed between two ticks.
    assert!((-12.0..=-8.0).contains(&errors[0].offset), "{errors:?}");
    // A slider's head shows too, its tick and tail do not.
    let slider = &map.hit_objects[1];
    let at = d.mouse(slider.stacked_position());
    d.tick(&[at]);
    d.run_to(slider.start_time + 20.0);
    d.hold(None, Z, 1);
    d.run_to(slider.end_time() + 100.0);
    let errors: Vec<_> = d.snapshot.hit_errors.since(0).copied().collect();
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!((18.0..=22.0).contains(&errors[1].offset), "{errors:?}");

    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.restarts, 1);
    assert_eq!(d.snapshot.hit_errors.since(0).count(), 0);
    assert_eq!(d.snapshot.aim_errors.since(0).count(), 0);
}

#[test]
fn a_press_far_too_early_shakes_the_circle_until_a_quick_retry() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    let circle = &map.hit_objects[0];
    let at = d.mouse(circle.stacked_position());
    d.tick(&[at]);
    // Outside the 400 ms miss window, but alive (the preempt is at least 450 ms).
    d.run_to(circle.start_time - 420.0);
    assert_eq!(d.snapshot.shakes.offset(0, d.snapshot.time + 10.0), 0.0);
    d.tap(Z);
    let time = d.snapshot.time;
    assert!(d.snapshot.shakes.offset(0, time + 10.0) > 0.0);
    assert_eq!(d.snapshot.shakes.offset(1, time + 10.0), 0.0);
    assert_eq!(d.snapshot.hit_errors.since(0).count(), 0);

    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.restarts, 1);
    assert_eq!(d.snapshot.shakes.offset(0, time + 10.0), 0.0);
}

#[test]
fn hit_error_statistics_count_the_attempt_and_reach_the_results() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    let circle = &map.hit_objects[0];
    let at = d.mouse(circle.stacked_position());
    d.tick(&[at]);
    d.run_to(circle.start_time - 10.0);
    d.tap(Z);
    let summary = d.session.hit_error_summary();
    assert_eq!(summary.hits, 1);
    let offset = d.snapshot.hit_errors.since(0).next().unwrap().offset;
    assert_eq!(summary.average, Some(offset));
    assert_eq!(summary.median, Some(offset));
    assert_eq!(summary.unstable_rate, Some(0.0));

    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.restarts, 1);
    assert_eq!(
        d.session.hit_error_summary(),
        slam_osu::hit_events::HitErrorSummary::default()
    );

    // The retry hits the circle again and misses the rest.
    let at = d.mouse(circle.stacked_position());
    d.tick(&[at]);
    d.run_to(circle.start_time + 20.0);
    d.tap(Z);
    d.run_until(12_000, |s| s.state == PlayState::Passed);
    let results = d.session.results().unwrap();
    assert_eq!(results.hit_errors.hits, 1);
    assert_eq!(results.hit_errors, d.session.hit_error_summary());
    let attempt = d.session.take_finished_attempt().unwrap();
    assert_eq!(attempt.timed_hits().len(), 1);
    assert_eq!(
        Some(attempt.timed_hits()[0].offset),
        results.hit_errors.average
    );
    assert!(
        attempt.timed_hits()[0].offset > 0.0,
        "only the retry's hit was kept"
    );
    assert_eq!(
        attempt.misses().len(),
        results.statistics.count(HitResult::Miss) as usize
    );
    assert_eq!(attempt.health_graph().curve(), d.session.health_curve());
}

#[test]
fn hit_error_statistics_take_the_gameplay_rate() {
    let map = beatmap();
    let double_time = slam_osu::mods::Mod::from_acronym("DT");
    let set = mods(vec![slam_osu::mods::Mod::NoFail, double_time]);
    let rate = set.true_gameplay_rate();
    assert_eq!(rate, 1.5);
    let mut d = Driver::new(&map, set);
    // Early on the circle, late on the slider's head.
    let circle = &map.hit_objects[0];
    let at = d.mouse(circle.stacked_position());
    d.tick(&[at]);
    d.run_to(circle.start_time - 10.0);
    d.tap(Z);
    let slider = &map.hit_objects[1];
    let at = d.mouse(slider.stacked_position());
    d.tick(&[at]);
    d.run_to(slider.start_time + 20.0);
    d.tap(Z);
    let offsets: Vec<f64> = d.snapshot.hit_errors.since(0).map(|e| e.offset).collect();
    assert_eq!(offsets.len(), 2, "{offsets:?}");
    let summary = d.session.hit_error_summary();
    assert_eq!(summary.hits, 2);
    // The average is in gameplay time, the unstable rate in real time.
    assert_eq!(summary.average, Some((offsets[0] + offsets[1]) / 2.0));
    let ur = summary.unstable_rate.unwrap();
    let expected = 10.0 * (offsets[1] - offsets[0]).abs() / 2.0 / rate;
    assert!((ur - expected).abs() < 1e-9, "{ur} {expected}");
}

#[test]
fn hits_after_failing_make_no_hit_errors() {
    let map = beatmap();
    let sudden_death = slam_osu::mods::Mod::SuddenDeath {
        restart: false,
        fail_on_slider_tail: false,
    };
    let mut d = Driver::new(&map, mods(vec![sudden_death]));
    // Missing the first circle fails the play; the slider's head is hit while failing.
    let slider = &map.hit_objects[1];
    let at = d.mouse(slider.stacked_position());
    d.tick(&[at]);
    d.run_until(5_000, |s| s.state == PlayState::Failing);
    // The failing play slows down but goes on.
    let head = slider.start_time;
    d.run_until(3_000, |s| s.time >= head);
    d.tap(Z);
    let judged = d
        .session
        .log()
        .events()
        .iter()
        .any(|j| j.object.index == 1 && j.object.nested.is_some() && j.result.is_hit());
    assert!(judged, "{:?}", d.session.log().events());
    assert_eq!(d.session.hit_error_summary().hits, 0);
}

#[test]
fn quick_exit_after_passing_shows_the_results() {
    let map = beatmap();
    let mut d = passed(&map);
    d.hold(Some(LCTRL), GRAVE, 200);
    assert_eq!(d.state(), PlayState::Results);
    d.run(2_000);
    assert_eq!(d.state(), PlayState::Results);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Exited);
}

#[test]
fn quick_retry_restarts_after_passing_and_from_the_results() {
    let map = beatmap();
    let mut d = passed(&map);
    let maxima = d.session.results().unwrap().maximum_statistics;
    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.restarts, 1);
    assert_eq!(d.state(), PlayState::Playing);
    assert!(d.session.results().is_none());

    d.run_until(12_000, |s| s.state == PlayState::Results);
    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.restarts, 2);
    assert_eq!(d.state(), PlayState::Playing);
    assert!(d.session.log().events().is_empty());
    // The next play passes again, against the same maxima.
    d.run_until(12_000, |s| s.state == PlayState::Passed);
    assert_eq!(d.session.results().unwrap().maximum_statistics, maxima);
}

#[test]
fn back_in_the_tick_that_passes_shows_the_results() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    // Find the tick that passes, then play it again with Back after its step.
    let mut probe = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    probe.run_until(12_000, |s| s.state == PlayState::Passed);
    let ticks = (probe.now - d.now) / MS - 1;
    d.run(ticks);
    assert_eq!(d.state(), PlayState::Playing);
    // The step before Back passes; Back then shows the results instead of pausing.
    let back = d.key(ESCAPE, true);
    d.tick(&[back]);
    assert_eq!(d.state(), PlayState::Results);
    assert!(d.session.results().is_some());
}

#[test]
fn sudden_death_with_restart_restarts_on_failing_on_the_last_judgement() {
    let mut map = beatmap();
    map.hit_objects.truncate(1);
    let mut d = Driver::new(
        &map,
        mods(vec![slam_osu::mods::Mod::SuddenDeath {
            restart: true,
            fail_on_slider_tail: false,
        }]),
    );
    d.run_until(5_000, |s| s.restarts == 1);
    assert_eq!(d.state(), PlayState::Playing);
    assert!(d.session.results().is_none());
}

#[test]
fn failing_on_the_last_judgement_shows_no_results() {
    let mut map = beatmap();
    map.hit_objects.truncate(1);
    // Missing the only circle with No Fail passes.
    let mut d = passed(&map);
    d.run(1_100);
    assert_eq!(d.state(), PlayState::Results);

    // With Sudden Death, the same miss fails first.
    let sudden_death = slam_osu::mods::Mod::SuddenDeath {
        restart: false,
        fail_on_slider_tail: false,
    };
    let mut d = Driver::new(&map, mods(vec![sudden_death]));
    d.run_until(5_000, |s| s.state == PlayState::Failing);
    assert_eq!(d.session.log().events().len(), 1);
    d.run(3_000);
    assert_eq!(d.state(), PlayState::Failed);
    assert!(d.session.results().is_none());
}

#[test]
fn sudden_death_with_restart_restarts_on_the_first_miss() {
    let map = beatmap();
    let mut d = Driver::new(
        &map,
        mods(vec![slam_osu::mods::Mod::SuddenDeath {
            restart: true,
            fail_on_slider_tail: false,
        }]),
    );
    d.run_until(3_000, |s| s.restarts == 1);
    assert_eq!(d.state(), PlayState::Playing);
    assert!(d.session.log().events().is_empty());
    assert_eq!(d.snapshot.health, 1.0);
    // Back at the start: the first circle (1000 ms) is missed again a second later.
    d.run(10);
    assert!(d.snapshot.time < 0.0, "{}", d.snapshot.time);
    d.run_until(3_000, |s| s.restarts == 2);
}

#[test]
fn holding_quick_retry_restarts_from_the_start() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.run_to(2500.0);
    assert!(!d.session.log().events().is_empty());
    // Released before 200 ms: nothing.
    d.hold(None, GRAVE, 150);
    assert_eq!(d.snapshot.restarts, 0);
    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.retry_progress, 0.0);
    assert_eq!(d.snapshot.restarts, 1);
    assert!(d.session.log().events().is_empty());
    let fresh = HudValues {
        bpm: d.snapshot.hud.bpm,
        ..HudValues::default()
    };
    assert_eq!(d.snapshot.hud, fresh);
    let seek = d
        .track
        .commands
        .iter()
        .rposition(|c| *c == Command::Seek(0));
    assert!(seek.is_some());
    d.run(5);
    let since_start = d.snapshot.time - d.session.start_time();
    assert!((0.0..10.0).contains(&since_start), "{since_start}");
    // The second play judges like a fresh one: the first circle is missed at its time.
    d.run_to(1_200.0);
    assert_eq!(d.session.log().events().len(), 1);
}

/// A quick retry held past its fire keeps the new play at its start, under the black,
/// until the key is released: nothing can be missed meanwhile (ADR-0246).
#[test]
fn a_retry_held_past_its_fire_waits_for_the_release() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.run_to(2500.0);
    let press = d.key(GRAVE, true);
    d.tick(&[press]);
    d.run(200);
    assert_eq!(d.snapshot.restarts, 1);
    let held_at = d.snapshot.time;
    // Long past the first circle's time: still at the start, black, nothing judged.
    d.run(3000);
    assert_eq!(d.snapshot.restarts, 1);
    assert!(
        (d.snapshot.time - held_at).abs() < 1.0,
        "{} {held_at}",
        d.snapshot.time
    );
    assert!(d.session.log().events().is_empty());
    assert_eq!(d.snapshot.retry_progress, 1.0);
    assert_eq!(slam_play::restart::cover_alpha(&d.snapshot, d.now), 1.0);
    let release = d.key(GRAVE, false);
    let released = d.now;
    d.tick(&[release]);
    assert_eq!(d.snapshot.restart_ns, Some(released));
    d.run(500);
    assert!(d.snapshot.time > held_at + 400.0, "{}", d.snapshot.time);
}

/// The results' health line (ADR-0161): misses pull it down; a restart starts it over.
#[test]
fn the_health_curve_follows_the_play_and_restarts() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    // No presses: every circle is missed.
    d.run_to(2500.0);
    let curve = d.session.health_curve();
    assert_eq!(curve.len(), slam_play::health_graph::HEALTH_SAMPLES);
    assert!(curve.iter().any(|&h| h < 1.0), "{curve:?}");
    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.restarts, 1);
    assert!(d.session.health_curve().iter().all(|&h| h == 1.0));
}

#[test]
fn the_saved_health_curve_is_the_one_shown_after_the_results_delay() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    let last = map.hit_objects.last().unwrap();
    d.run_to(last.start_time - 45.0);
    let at = d.mouse(last.stacked_position());
    d.tick(&[at]);
    d.tap(Z);
    d.run_until(1000, |s| s.state == PlayState::Passed);
    assert!(
        d.snapshot.time < last.start_time,
        "the last circle was hit early"
    );
    let attempt = d.session.take_finished_attempt().unwrap();
    assert!(attempt.key_counts()[0] > 0);
    d.run_until(2000, |s| s.state == PlayState::Results);
    assert_eq!(attempt.health_graph().curve(), d.session.health_curve());
}

/// With no hold-to-confirm delay, quick retry restarts in the tick of the press, and once
/// per press however long it is held.
#[test]
fn a_zero_hold_restarts_at_the_press_once() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.session.set_hold_ns(0);
    d.run_to(2500.0);
    let press = d.key(GRAVE, true);
    d.tick(&[press]);
    assert_eq!(d.snapshot.restarts, 1);
    d.run(500);
    assert_eq!(d.snapshot.restarts, 1);
    let release = d.key(GRAVE, false);
    d.tick(&[release]);
    let press = d.key(GRAVE, true);
    d.tick(&[press]);
    assert_eq!(d.snapshot.restarts, 2);
}

#[test]
fn a_quick_restart_skips_the_intro() {
    let map = delayed(29000.0);
    let mut d = Driver::new(&map, ModSet::default());
    d.run(100);
    d.hold(Some(LCTRL), 21, 200);
    assert_eq!(d.snapshot.restarts, 1);
    d.run(5);
    // Gameplay starts at 28 000 ms: the skip goes to a second before.
    assert!(d.track.commands.contains(&Command::Seek(27000 * 48)));
    assert!(d.snapshot.time >= 27_000.0, "{}", d.snapshot.time);
}

#[test]
fn quick_exit_and_back_after_failing_quit() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_to(500.0);
    d.hold(Some(LCTRL), GRAVE, 200);
    assert_eq!(d.state(), PlayState::Exited);
    assert_eq!(d.track.commands.last(), Some(&Command::Pause));
    d.run(10);
    assert_eq!(d.state(), PlayState::Exited);

    // Back during the fail animation cuts it short; again, it quits.
    let mut d = Driver::new(&map, ModSet::default());
    d.run_until(10_000, |s| s.state == PlayState::Failing);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Failed);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Exited);
}

fn filter(kind: FilterKind, cutoff_hz: f32, duration_ms: f64) -> TrackAdjustment {
    TrackAdjustment::Filter {
        kind,
        cutoff_hz,
        duration_ms,
    }
}

fn frequency(frequency: f64, duration_ms: f64) -> TrackAdjustment {
    TrackAdjustment::Frequency {
        frequency,
        duration_ms,
    }
}

/// What the track is given when the fail animation ends.
const FAILED: [TrackAdjustment; 4] = [
    TrackAdjustment::Frequency {
        frequency: 0.0,
        duration_ms: 0.0,
    },
    TrackAdjustment::Volume(1.0),
    TrackAdjustment::Filter {
        kind: FilterKind::LowPass,
        cutoff_hz: 22_049.0,
        duration_ms: 0.0,
    },
    TrackAdjustment::Filter {
        kind: FilterKind::HighPass,
        cutoff_hz: 1.0,
        duration_ms: 0.0,
    },
];

#[test]
fn breaking_the_first_combo_plays_the_combo_break_sound() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.run_to(990.0);
    let aim = d.mouse(Vec2::new(100.0, 100.0));
    d.tick(&[aim]);
    d.run_to(1000.0);
    d.tap(Z);
    assert_eq!(d.session.score().statistics().combo, 1);
    assert_eq!(d.sink.effects, 0);
    // The slider's head is missed: the combo of 1 breaks, the first break of the play.
    d.run_until(1_000, |s| s.hud.combo == 0);
    assert_eq!(d.sink.effects, 1);
    // Later misses at no combo are silent.
    d.run_to(3500.0);
    assert_eq!(d.sink.effects, 1);
    // A restart makes the next break the first again.
    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.restarts, 1);
    d.run_to(990.0);
    let aim = d.mouse(Vec2::new(100.0, 100.0));
    d.tick(&[aim]);
    d.run_to(1000.0);
    d.tap(Z);
    d.run_until(1_000, |s| s.hud.combo == 0);
    assert_eq!(d.sink.effects, 2);
}

#[test]
fn failing_slows_the_track_to_a_stop_with_the_fail_sound_and_filters() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    // A new play makes the track sound as it is: the last one may have failed.
    assert_eq!(d.track.adjustments, slam_play::fail::neutral_track());
    d.run_until(10_000, |s| s.state == PlayState::Failing);
    let fail = d.snapshot.fail.expect("failing");
    // The driver moves on a millisecond after each tick.
    assert_eq!(
        (fail.time, fail.at_ns, fail.cut),
        (d.snapshot.time, d.now - MS, false)
    );
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/FailAnimationContainer.cs (Start)
    assert_eq!(
        d.track.adjustments[4..],
        [
            frequency(0.0, 2_500.0),
            TrackAdjustment::Volume(0.5),
            filter(FilterKind::LowPass, 300.0, 2_500.0),
            filter(FilterKind::HighPass, 300.0, 0.0),
        ]
    );
    assert_eq!(d.sink.effects, 1);
    let fail_voice = d.sink.last_effect;
    // The track only ever slows down (lazer's `TestSceneFailAnimation`).
    let mut speed = f64::INFINITY;
    while d.state() == PlayState::Failing {
        let frame = d.track.frame.get();
        let now = d.track.music(frame).unwrap().anchor.speed_at(frame as f64);
        assert!(now <= speed, "{now} after {speed}");
        speed = now;
        d.run(1);
    }
    assert!(speed < 0.01, "{speed}");
    assert_eq!(d.state(), PlayState::Failed);
    assert_eq!(d.track.adjustments[8..], FAILED);
    assert_eq!(d.snapshot.fail, Some(fail));
    // The fail sound plays on under the menu; a restart stops it and the track sounds as it
    // is again.
    assert_ne!(d.sink.last_stopped, fail_voice);
    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.restarts, 1);
    assert_eq!(d.sink.last_stopped, fail_voice);
    assert_eq!(d.track.adjustments[12..], slam_play::fail::neutral_track());
    assert_eq!(d.snapshot.fail, None);
    d.run(100);
    assert_eq!(d.track.adjustments.len(), 16);
}

#[test]
fn back_cuts_the_fail_animation_short_and_stops_the_track_at_once() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_until(10_000, |s| s.state == PlayState::Failing);
    let fail_voice = d.sink.last_effect;
    d.run(500);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Failed);
    assert!(d.snapshot.fail.unwrap().cut);
    assert_eq!(d.track.adjustments[8..], FAILED);
    // Quitting stops the fail sound and resets the track.
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Exited);
    assert_eq!(d.sink.last_stopped, fail_voice);
    assert_eq!(d.track.adjustments[12..], slam_play::fail::neutral_track());
}

#[test]
fn a_refused_track_adjustment_is_sent_again() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_until(10_000, |s| s.state == PlayState::Failing);
    d.track.refuse_adjust = true;
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Failed);
    assert_eq!(d.track.adjustments.len(), 8);
    let errors = d.session.clock_errors();
    d.run(1);
    assert_eq!(d.track.adjustments[8..], FAILED);
    assert_eq!(d.session.clock_errors(), errors);
}

#[test]
fn failed_objects_fall_and_fade_out() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    let mut view = view(&map);
    let mut textures = FrameTextures::default();
    let piece = Some(SkinSprite::new(WHITE, 1.0, f32::MAX));
    textures.circles.circle = piece;
    textures.circles.approach = piece;
    let mut bodies = SliderBodies::new();
    // The frame drawn with the snapshot's fail, and without it.
    let mut draw = |d: &Driver| {
        let mut frame = |snapshot: &PlaySnapshot| {
            let mut batch = SpriteBatch::new();
            view.push(
                &mut batch,
                &mut bodies,
                &layout(),
                snapshot,
                d.now,
                &textures,
            );
            batch.vertices().to_vec()
        };
        let failing = frame(&d.snapshot);
        let mut plain = d.snapshot.clone();
        plain.fail = None;
        (failing, frame(&plain))
    };
    let mean_y = |v: &[slam_render::sprite::SpriteVertex]| {
        v.iter().map(|v| v.position[1]).sum::<f32>() / v.len() as f32
    };
    d.run_until(10_000, |s| s.state == PlayState::Failing);
    let (failing, plain) = draw(&d);
    assert!(!plain.is_empty());
    // A millisecond on: the fall starts from where the objects are.
    for (f, p) in failing.iter().zip(&plain) {
        assert!((f.position[0] - p.position[0]).abs() < 0.5);
        assert!((f.position[1] - p.position[1]).abs() < 0.5);
        assert!((f.colour[3] - p.colour[3]).abs() < 0.01);
    }
    // Every frame with objects later on: they are lower and fainter.
    let mut checked = 0;
    for _ in 0..40 {
        d.run(50);
        let (failing, plain) = draw(&d);
        assert_eq!(failing.len(), plain.len());
        if plain.is_empty() {
            continue;
        }
        checked += 1;
        assert!(mean_y(&failing) > mean_y(&plain));
        for (f, p) in failing.iter().zip(&plain) {
            assert!(f.colour[3] < p.colour[3] || p.colour[3] == 0.0);
            assert_eq!(f.colour[..3], p.colour[..3]);
        }
    }
    assert!(checked > 0);
    // Back: the animation is at its end, the objects are gone.
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Failed);
    let (failing, _) = draw(&d);
    assert!(failing.iter().all(|v| v.colour[3] == 0.0));
}

#[test]
fn pausing_failing_and_ticks_after_a_restart_do_not_allocate() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    let moved = d.mouse(Vec2::new(300.0, 300.0));
    let ticks = |d: &mut Driver| {
        d.run_to(1500.0);
        d.tap(MINUS);
        d.tap(EQUALS);
        d.tap(ESCAPE);
        d.run(50);
        d.tap(DOWN);
        d.tap(UP);
        let over = d.menu_mouse(MenuKind::Pause, 1);
        let away = d.mouse(Vec2::new(300.0, 300.0));
        d.tick(&[over, away]);
        d.tap(ESCAPE);
        let click = d.key(Z, true);
        d.tick(&[click]);
        d.run_until(10_000, |s| s.state == PlayState::Failed);
        d.run(10);
    };
    d.tick(&[moved]);
    assert_no_alloc(|| ticks(&mut d));
    // The restart builds the play anew; what follows does not allocate.
    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.restarts, 1);
    assert_no_alloc(|| {
        d.run(10);
        ticks(&mut d)
    });
}

#[test]
fn a_restart_waits_for_its_seek_in_the_track_to_be_heard() {
    // Starts at 0, in the track: the restart seeks back inside it.
    let map = delayed(5000.0);
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    assert_eq!(d.session.start_time(), 0.0);
    d.run_to(7_000.0);
    assert!(!d.session.log().events().is_empty());
    // The seek is heard 20 ms after it is sent.
    d.track.seek_delay = 20 * 48;
    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.restarts, 1);
    for _ in 0..30 {
        d.tick(&[]);
        // Fresh rules never see the old time: nothing is judged, frames do not move.
        assert!(d.session.log().events().is_empty());
        assert!(d.snapshot.time < 100.0, "{}", d.snapshot.time);
    }
    d.run_to(1_000.0);
    assert!(d.session.log().events().is_empty());
}

#[test]
fn failing_comes_before_a_pause_in_the_same_tick() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    // Find the tick that fails, then replay up to it with Escape on that tick.
    let mut probe = Driver::new(&map, ModSet::default());
    let mut ticks = 0;
    while probe.state() != PlayState::Failing {
        probe.tick(&[]);
        ticks += 1;
    }
    d.run(ticks - 1);
    // The step before Escape fails; Back then cuts the fail animation short instead of
    // pausing.
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Failed);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Exited);
}

/// A skin's HUD textures: a score font with every character, a health bar with two fill
/// frames and the old-style ki.
fn skinned_hud() -> HudTextures {
    let sprite = |id: u32, w: f32, h: f32| {
        Some(SkinSprite {
            texture: TextureId(id),
            uv: UvRect::FULL,
            size: Vec2::new(w, h),
        })
    };
    let font = FontSprites {
        digits: std::array::from_fn(|d| sprite(100 + d as u32, 20.0, 40.0)),
        symbols: std::array::from_fn(|i| sprite(110 + i as u32, 10.0, 40.0)),
        overlap: 1.0,
        loaded: true,
    };
    let mut health = HealthTextures {
        background: sprite(1, 600.0, 40.0),
        fill_frames: 2,
        frame_length: 50.0,
        marker: MarkerTextures::Old([
            sprite(3, 50.0, 50.0),
            sprite(4, 50.0, 50.0),
            sprite(5, 50.0, 50.0),
        ]),
        ..HealthTextures::default()
    };
    health.fill[0] = sprite(2, 500.0, 10.0);
    health.fill[1] = sprite(6, 500.0, 10.0);
    HudTextures {
        score: font,
        accuracy: font,
        combo: font,
        circle: font,
        health,
        disc: Some(WHITE),
        ring: Some(WHITE),
        keys: KeyOverlayTextures {
            background: sprite(7, 193.0, 55.0),
            key: sprite(8, 43.0, 46.0),
        },
        key_text: None,
        skip: {
            let mut skip = SkipTextures::default();
            skip.frames[0] = sprite(9, 193.0, 147.0);
            skip.frames[1] = sprite(10, 193.0, 147.0);
            skip.count = 2;
            skip
        },
        ranks: std::array::from_fn(|i| sprite(40 + i as u32, 34.0, 40.0)),
        sprites: std::array::from_fn(|i| sprite(20 + i as u32, 64.0, 32.0)),
    }
}

/// A layout of `kinds` in a corner, each with its look.
fn of_kinds(kinds: &[(ComponentKind, &str)]) -> Vec<LayoutElement> {
    kinds
        .iter()
        .map(|(kind, style)| {
            let mut e = LayoutElement::new(kind.clone(), Anchor::TopLeft, [0.0, 0.0]);
            if !style.is_empty() {
                e.properties.insert("style".into(), (*style).into());
            }
            e
        })
        .collect()
}

#[test]
fn a_skinned_hud_animates_and_draws_without_allocating() {
    use ComponentKind as K;
    let class = |name: &str| (K::Unknown(format!("osu.Game.{name}")), "");
    let mut stable = Builtin::Stable.layout().gameplay;
    // Lazer's text elements beside them (ADR-0252).
    stable.extend(of_kinds(&[
        class("TextElement"),
        class("BeatmapAttributeText"),
        class("JudgementCounterDisplay"),
        class("DefaultRankDisplay"),
        class("BPMCounter"),
        class("ClicksPerSecondCounter"),
        class("BoxElement"),
        class("LongestComboCounter"),
        class("AimErrorMeter"),
        class("SkinnableSprite"),
        class("LegacyRankDisplay"),
        (K::UnstableRate, ""),
        (K::PpCounter, ""),
        (K::SongProgress, "argon"),
    ]));
    draws_without_allocating(&stable);
    draws_without_allocating(&of_kinds(&[
        (K::Score, "argon"),
        (K::Accuracy, "argon"),
        (K::Combo, "argon"),
        (K::PpCounter, "argon"),
        (K::UnstableRate, "argon"),
        (K::Health, "argon"),
        (K::KeyCounter, "argon"),
        class("ArgonJudgementCounterDisplay"),
        class("ArgonWedgePiece"),
        (K::ModDisplay, ""),
        class("PlayerName"),
        class("DrawableGameplayLeaderboard"),
    ]));
    draws_without_allocating(&of_kinds(&[
        (K::Score, "triangles"),
        (K::Accuracy, "triangles"),
        (K::Combo, "triangles"),
        (K::Health, "triangles"),
        (K::KeyCounter, "triangles"),
        (K::SongProgress, "triangles"),
        (K::PpCounter, "text"),
        (K::HitErrorMeter, "colour"),
        class("BigBlackBox"),
        class("PlayerAvatar"),
        class("PlayerFlag"),
    ]));
}

fn draws_without_allocating(layout: &[LayoutElement]) {
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let mut hud = hud_view(registry, &beatmap(), layout);
    hud.request_glyphs(&mut glyphs);
    let meter = slam_play::hit_error::MeterTextures {
        white: WHITE,
        disc: WHITE,
        gradient: WHITE,
        triangle: WHITE,
        outline: WHITE,
    };
    let textures = skinned_hud();
    // Every one of them is drawn, not left out by a limit.
    assert_eq!(hud.drawn(&textures).count(), layout.len());
    let mut batch = SpriteBatch::with_capacity(MAX_HUD_SHAPES);
    let mut text = SpriteBatch::with_capacity(hud.max_glyphs());
    let mut snapshot = PlaySnapshot::default();
    // Rising combos and hits with a break, health draining and recovering, a restart.
    let mut most = 0;
    assert_no_alloc(|| {
        for frame in 0..400u32 {
            let now = u64::from(frame) * 8 * MS;
            let combo = if (150..170).contains(&frame) {
                0
            } else {
                frame / 3
            };
            snapshot.hud = HudValues {
                score: i64::from(frame) * 1234,
                accuracy: 1.0 - f64::from(frame) / 1000.0,
                combo,
                max_combo: frame,
                hits: frame / 3,
                counts: [frame, frame / 2, frame / 50, frame / 90],
                rank: {
                    use slam_osu::scoring::ScoreRank::{A, D, X};
                    [X, A, D][frame as usize / 150]
                },
                unstable_rate: (frame > 20).then(|| f64::from(frame) * 0.7),
                bpm: 120.0 + f64::from(frame / 40),
                clicks_per_second: frame % 13,
                completed: frame > 390,
                pp: (frame > 10).then_some(frame * 3),
            };
            snapshot.health = (f64::from(frame % 100) / 100.0).max(0.1);
            snapshot.keys.presses[frame as usize % 4] += u32::from(frame % 3 == 0);
            snapshot.keys.counts = snapshot.keys.presses;
            snapshot.keys.held = [
                frame % 2 == 0,
                frame % 5 == 0,
                false,
                frame % 7 == 0,
                false,
                false,
                false,
            ];
            snapshot.skip_available = frame < 50;
            snapshot.is_break_time = (100..200).contains(&frame);
            snapshot.state = PlayState::Playing;
            if frame == 300 {
                snapshot.restarts += 1;
            }
            snapshot.time = f64::from(frame) * 8.0;
            snapshot.aim_errors.push(slam_play::aim_error::AimError {
                time: snapshot.time,
                absolute: [0.1, 0.2],
                normalised: [0.2, 0.1],
            });
            snapshot.judged.push(slam_play::colour_hit_error::Judged {
                time: snapshot.time,
                result: HitResult::Great,
            });
            hud.update(1280.0, 720.0, &snapshot.hud, 0.0);
            hud.animate(&snapshot, now);
            batch.clear();
            hud.push_shapes(
                &mut batch,
                &snapshot,
                now,
                Some(WHITE),
                Some(&meter),
                &textures,
            );
            most = most.max(batch.len());
            text.clear();
            hud.push_text(&mut text, &snapshot, now, &mut glyphs, &textures);
        }
    });
    assert!(most > 0 && most <= MAX_HUD_SHAPES, "{most}");
}

#[test]
fn accuracy_draws_in_its_own_font() {
    // A layout sprite folder may give the accuracy a font of its own (ADR-0196).
    let registry = Arc::new(FontRegistry::with_builtin());
    let stable = Builtin::Stable.layout();
    let mut hud = hud_view(registry, &beatmap(), &stable.gameplay);
    let mut textures = skinned_hud();
    let mut accuracy = textures.score;
    for (index, digit) in accuracy.digits.iter_mut().enumerate() {
        if let Some(sprite) = digit {
            sprite.texture = TextureId(200 + index as u32);
        }
    }
    textures.accuracy = accuracy;
    let snapshot = PlaySnapshot {
        hud: HudValues {
            score: 0,
            accuracy: 0.5,
            combo: 0,
            hits: 1,
            ..HudValues::default()
        },
        ..PlaySnapshot::default()
    };
    hud.update(1280.0, 720.0, &snapshot.hud, 0.0);
    hud.animate(&snapshot, 10_000 * MS);
    let mut batch = SpriteBatch::with_capacity(MAX_HUD_SHAPES);
    hud.push_shapes(
        &mut batch,
        &snapshot,
        10_000 * MS,
        Some(WHITE),
        None,
        &textures,
    );
    let ids: Vec<u32> = batch.batches().iter().map(|b| b.texture.0).collect();
    // The score's zeros in the score font, the accuracy's `50.00` in its own.
    assert!(ids.contains(&100), "{ids:?}");
    assert!(ids.contains(&205), "{ids:?}");
    assert!(!ids.contains(&105), "{ids:?}");
}

#[test]
fn hud_updates_and_frames_do_not_allocate() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let stable = Builtin::Stable.layout();
    let mut hud = hud_view(registry, &beatmap(), &stable.gameplay);
    hud.request_glyphs(&mut glyphs);
    let mut text = SpriteBatch::with_capacity(256);
    let mut batch = SpriteBatch::with_capacity(256);
    let mut shapes =
        slam_render::shape::ShapeBatch::with_capacity(2 * slam_play::skip::MAX_SKIP_SHAPES);
    let mut snapshot = PlaySnapshot {
        skip_available: true,
        skip_progress: 0.65,
        skip_hover: true,
        skip_dip_ns: Some(50 * MS),
        state: PlayState::Resuming,
        ..PlaySnapshot::default()
    };
    hud.animate(&snapshot, 0);
    hud.animate(&snapshot, 300 * MS);
    let values = [
        HudValues::default(),
        HudValues {
            score: 1_234_567,
            accuracy: 0.987_65,
            combo: 1234,
            hits: 5,
            ..HudValues::default()
        },
        HudValues {
            score: i64::MAX,
            accuracy: f64::NAN,
            combo: u32::MAX,
            hits: 2,
            ..HudValues::default()
        },
        HudValues {
            score: -1,
            accuracy: 0.0,
            combo: 0,
            hits: 0,
            ..HudValues::default()
        },
    ];
    let offsets = [0.0, -1.0, 12.5, 50.0, -50.0];
    assert_no_alloc(|| {
        for (index, values) in values.iter().cycle().take(16).enumerate() {
            let height = [720.0, 1080.0, 1.0, 0.0][index % 4];
            let offset = offsets[index % offsets.len()];
            hud.update(1280.0, height, values, offset);
            snapshot.hud = *values;
            snapshot.offset_panel = OffsetPanel::new(0.0);
            snapshot.offset_panel.changed(offset, 0);
            batch.clear();
            text.clear();
            shapes.clear();
            // Both shaped styles of the skip button (ADR-0160).
            hud.animate(&snapshot, (400 + index as u64) * MS);
            for style in [
                slam_play::skip::SkipStyle::Lazer,
                slam_play::skip::SkipStyle::Slam,
            ] {
                hud.set_skip_style(style);
                hud.push_skip_shapes(&mut shapes, &snapshot, Some(WHITE));
            }
            hud.push_shapes(
                &mut batch,
                &snapshot,
                100 * MS,
                Some(WHITE),
                None,
                &HudTextures::default(),
            );
            hud.push_text(
                &mut text,
                &snapshot,
                100 * MS,
                &mut glyphs,
                &HudTextures::default(),
            );
        }
    });
    // Health bar (two) and offset panel; the skip button is a shape (ADR-0160), the resume
    // target goes with the cursor.
    assert_eq!(batch.len(), 3);
    hud.update(1280.0, 720.0, &HudValues::default(), -0.0001);
    assert_eq!(hud.offset_text(), "0 мс");
    hud.update(1280.0, 720.0, &HudValues::default(), 12.5);
    assert_eq!(hud.offset_text(), "12.5 мс (объекты появляются раньше)");
    hud.update(1280.0, 720.0, &HudValues::default(), -3.0);
    assert_eq!(hud.offset_text(), "-3 мс (объекты появляются позже)");
}

#[test]
fn fps_counter_frames_do_not_allocate() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let mut view = FpsView::new(registry, &labels().fps);
    assert!(view.request_glyphs(&mut glyphs) > 0);
    let mut counter = FpsCounter::new();
    let mut text = SpriteBatch::with_capacity(256);
    let mut batch = ShapeBatch::with_capacity(MAX_FPS_SHAPES);
    let theme = Theme::default();
    assert_no_alloc(|| {
        let mut now = 0;
        for frame in 0..4000_u64 {
            // Steady, then spikes and a rate change, at several window sizes.
            let step = if frame % 700 == 699 { 40 * MS } else { MS };
            now += step;
            let aim = if frame < 2000 { 1000.0 } else { 144.0 };
            // Update stalls too: two-digit and grouped frame times, and a suspension.
            let update = match frame % 900 {
                300 => 30 * MS,
                600 => 1234 * MS,
                899 => 15_000 * MS,
                _ => 1000 * 1000 + frame * 1000,
            };
            counter.frame(now, update, aim, 1000.0);
            if frame % 250 == 0 {
                counter.set_figures(ThreadFigures {
                    update_hz: 1000.0 + frame as f64,
                    audio: (frame % 500 == 0).then_some(AudioFigures {
                        callbacks_hz: 375.0,
                        buffer_ms: 2.7,
                        xruns: frame,
                    }),
                    input: Some(InputFigures {
                        polls_hz: 1000.0,
                        events_hz: 125.0,
                    }),
                });
            }
            let height = [720.0, 1080.0, 1.0, 0.0][(frame / 500) as usize % 4];
            view.set_corner(FpsCorner::ALL[(frame / 300) as usize % 4]);
            view.set_mode(FpsMode::ALL[(frame / 100) as usize % 4]);
            view.update(1280.0, height, &counter);
            batch.clear();
            text.clear();
            view.push_shapes(&mut batch, &theme, WHITE);
            view.push_text(&mut text, &mut glyphs);
        }
    });
    assert!(batch.len() <= MAX_FPS_SHAPES);
}

#[test]
fn menu_frames_do_not_allocate() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let mut view = MenuView::new(registry, &labels().menu);
    view.set_song_details(
        "Очень длинное название карты · Сложность для экспертного уровня · HD HR",
    );
    assert!(view.request_glyphs(&mut glyphs) > 0);
    let mut text = SpriteBatch::with_capacity(1024);
    let mut batch = ShapeBatch::with_capacity(160);
    let image = Some(SkinSprite::new(WHITE, 1.0, f32::MAX));
    let pause = PauseTextures {
        images: [image; PAUSE_IMAGES.len()],
    };
    let mut menus = Vec::new();
    for style in [MenuStyle::Slam, MenuStyle::Stable] {
        for (kind, retries, progress, accuracy) in [
            (MenuKind::Pause, 0, 0, 1.0),
            (MenuKind::Fail, 12_345, 100, 0.987_65),
            (MenuKind::Pause, u32::MAX, 57, f64::NAN),
        ] {
            let mut menu = GameplayMenu::default();
            menu.set_style(
                style,
                slam_ui::theme::ColourScheme::Blue,
                [[100.0, 40.0]; 3],
            );
            let info = MenuInfo {
                retries,
                progress,
                accuracy,
            };
            menu.show(kind, info, 0, [1280.0, 720.0]);
            menus.push(menu.snapshot());
        }
    }
    // The same menus with every part moved and scaled by a layout (ADR-0199).
    let moved = slam_ui::hud_layout::SlotPlacement {
        position: [12.0, -8.0],
        scale: [1.5, 0.75],
        ..Default::default()
    };
    let placement = slam_play::menu_overlay::MenuPlacement {
        title: moved,
        buttons: moved,
        info: moved,
        save: moved,
        ..Default::default()
    };
    let placed: Vec<MenuSnapshot> = menus
        .iter()
        .map(|menu| MenuSnapshot { placement, ..*menu })
        .collect();
    assert_no_alloc(|| {
        for height in [720.0, 1080.0, 720.0] {
            for menu in &placed {
                view.update(1280.0, height, menu);
                batch.clear();
                text.clear();
                view.push_shapes(&mut batch, menu, 100 * MS, WHITE, &pause);
                view.push_text(&mut text, menu, 100 * MS, &mut glyphs);
            }
        }
    });
    assert_no_alloc(|| {
        for height in [720.0, 1080.0, 1.0, 0.0, 720.0] {
            for menu in &menus {
                view.update(1280.0, height, menu);
                batch.clear();
                text.clear();
                view.push_shapes(&mut batch, menu, 100 * MS, WHITE, &pause);
                view.push_text(&mut text, menu, 100 * MS, &mut glyphs);
            }
        }
    });
    let shapes = |view: &mut MenuView, batch: &mut ShapeBatch, menu: &MenuSnapshot| {
        view.update(1280.0, 720.0, menu);
        batch.clear();
        view.push_shapes(batch, menu, 300 * MS, WHITE, &pause);
        batch.len()
    };
    // SLAM: full overlay, stat chips, three cards with bands, and a progress bar.
    let count = shapes(&mut view, &mut batch, &menus[0]);
    assert!((16..=slam_play::menu_overlay::MAX_MENU_SHAPES).contains(&count));
    // Stable: the dim, the overlay and the three buttons.
    assert_eq!(shapes(&mut view, &mut batch, &menus[3]), 5);
    // Stable's fail menu: no continue button and no save footer (ADR-0310).
    assert_eq!(shapes(&mut view, &mut batch, &menus[4]), 4);
}

#[test]
fn the_snapshot_tells_breaks_the_intro_and_the_end() {
    let mut map = delayed(3000.0);
    // Effective from 4500 to 5300 - 325 ms of fade.
    map.breaks.push(slam_osu::breaks::Break {
        start: 4500.0,
        end: 5300.0,
    });
    // No Fail: nobody plays and the play has to finish.
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    // Gameplay starts at 4000 - max(2000, preempt).
    assert!(d.snapshot.is_break_time);
    d.run_to(1999.0);
    assert!(d.snapshot.is_break_time);
    d.run_to(2000.0);
    assert!(!d.snapshot.is_break_time);
    d.run_to(4500.0);
    assert!(d.snapshot.is_break_time);
    d.run_to(4974.0);
    assert!(d.snapshot.is_break_time);
    // Ticks fall between whole milliseconds, so 4975 itself is not hit (the unit tests of
    // `BreakTracker` check the inclusive end).
    d.run_until(1_000, |s| s.time > 4975.0);
    assert!(!d.snapshot.is_break_time);
    d.run_until(20_000, |s| s.state == PlayState::Passed);
    assert!(d.snapshot.is_break_time);
}

/// `delayed(3000)` with a break effective from 4500 to 4975.
fn with_break() -> Beatmap {
    let mut map = delayed(3000.0);
    map.breaks.push(slam_osu::breaks::Break {
        start: 4500.0,
        end: 5300.0,
    });
    map
}

/// The skip goes by the objects, not by where the file puts the break: none is jumped over,
/// and the one before the break is judged first.
#[test]
fn a_break_over_objects_is_not_skipped_past_them() {
    let mut map = beatmap();
    let first = map.hit_objects[0].clone();
    let at = |ms: f64| {
        let mut object = first.clone();
        object.start_time = ms;
        object
    };
    map.hit_objects.extend([at(15_000.0), at(30_000.0)]);
    map.breaks.push(slam_osu::breaks::Break {
        start: 8_000.0,
        end: 29_000.0,
    });
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.session
        .set_service_options(slam_play::service::ServiceOptions {
            skip_breaks: true,
            ..Default::default()
        });
    d.run_to(9_000.0);
    assert!(d.snapshot.skip_available);
    d.tap(44);
    for _ in 0..150 {
        d.tick(&[]);
    }
    assert!(d.snapshot.time < 15_000.0, "{}", d.snapshot.time);
}

/// The menu the player leaves by stays in the snapshot: the draw side has it fly apart.
#[test]
fn the_menu_stays_in_the_last_snapshot_after_quitting_from_it() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.run_to(2_000.0);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
    for _ in 0..400 {
        d.tick(&[]);
    }
    // Up from Continue wraps round to Quit.
    d.tap(82);
    d.tap(40);
    assert_eq!(d.state(), PlayState::Exited);
    assert!(d.snapshot.menu.visible);
    assert!(d.snapshot.menu.alpha.value_at(d.now + 5_000 * MS) > 0.9);
}

/// Quit from the pause of a practice, the menu goes out as a practice's: the bar shuts outside
/// the play, but the menu does not take on the progress and key hints of a play without it.
#[test]
fn the_menu_quit_from_a_practice_stays_the_practices() {
    let map = beatmap();
    let mut d = practising(&map, 2_000.0);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
    d.run(400);
    assert!(d.snapshot.menu.practising);
    // Up from Continue wraps round to Quit.
    d.tap(82);
    d.tap(40);
    assert_eq!(d.state(), PlayState::Exited);
    for _ in 0..50 {
        d.tick(&[]);
        assert!(
            d.snapshot.menu.practising,
            "the menu keeps its look on its way out"
        );
    }
}

/// A practice of `map` from `at`, its seek done.
fn practising(map: &Beatmap, at: f64) -> Driver {
    practising_with(map, at, RulesProfile::Lazer)
}

fn practising_with(map: &Beatmap, at: f64, profile: RulesProfile) -> Driver {
    let mut d = Driver::with_profile(map, ModSet::default(), profile);
    d.session.set_practice_allowed(true);
    d.run_to(at);
    let now = d.now;
    d.session.hold_practice(true, now);
    d.session.seek_practice(at);
    d.run(50);
    assert!(d.snapshot.practice.used && d.snapshot.practice.open);
    d
}

/// Seeks judge nothing they pass, back or ahead, and nobody fails however much is missed.
#[test]
fn practice_seeks_without_judging_and_does_not_fail() {
    let map = delayed(20_000.0);
    let mut d = practising(&map, 2_000.0);
    // Ahead by five seconds, over whatever is there.
    for _ in 0..5 {
        d.tap(79);
        d.run(50);
    }
    assert!(d.snapshot.time > 25_000.0, "{}", d.snapshot.time);
    assert_eq!(d.snapshot.hud.counts, [0; 4]);
    assert_eq!(d.state(), PlayState::Playing);
    // Back again: the objects are there to be played anew.
    for _ in 0..3 {
        d.tap(80);
        d.run(50);
    }
    let from = d.snapshot.time;
    assert!(from < 16_000.0, "{from}");
    d.run_until(30_000, |s| s.time > from + 12_000.0);
    assert!(d.snapshot.hud.counts[3] > 0);
    assert_eq!((d.state(), d.snapshot.health), (PlayState::Playing, 1.0));
    assert!(d.session.take_finished_attempt().is_none());
}

/// Played to the end of the beatmap, practice shows the results of what was played; the
/// attempt is marked, so that nothing of it is saved.
#[test]
fn practice_shows_the_results_at_the_end_of_the_beatmap() {
    let map = beatmap();
    let mut d = practising(&map, 2_000.0);
    d.run_until(20_000, |s| s.state == PlayState::Results);
    assert!(!d.snapshot.practice.open);
    let results = d.session.results().expect("the results show");
    assert!(d.session.practised() && results.accuracy < 1.0);
    assert!(d.session.take_finished_attempt().unwrap().practised());
    // An attempt after it is a normal one again.
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.run_until(20_000, |s| s.state == PlayState::Results);
    assert!(!d.session.take_finished_attempt().unwrap().practised());
}

/// A part repeated at the very end goes round, and the end of practice is a new attempt.
#[test]
fn a_repeated_part_at_the_end_goes_round_and_practice_ends_with_a_new_attempt() {
    let map = beatmap();
    let mut d = practising(&map, 2_000.0);
    d.session.seek_practice(5_000.0);
    d.run(20);
    // A part from here to the end.
    d.tap(47);
    assert!(d.snapshot.practice.looping);
    let mut last = d.snapshot.time;
    let mut rounds = 0;
    for _ in 0..12_000 {
        d.tick(&[]);
        assert_eq!(d.state(), PlayState::Playing);
        rounds += u32::from(d.snapshot.time < last - 500.0);
        last = d.snapshot.time;
    }
    assert!(rounds >= 2, "{rounds}");
    let from = d.snapshot.time;
    d.session.end_practice();
    d.run(50);
    assert!(!d.snapshot.practice.used && !d.snapshot.practice.open);
    assert!(d.snapshot.time < 0.0 || d.snapshot.time < from);
}

/// At half speed twice as much time passes for the same part.
#[test]
fn practice_changes_the_speed_live() {
    let map = delayed(20_000.0);
    let mut d = practising(&map, 2_000.0);
    for _ in 0..10 {
        d.tap(78);
    }
    d.run(100);
    assert!((d.snapshot.practice.speed - 0.5).abs() < 1e-9);
    let from = d.snapshot.time;
    d.run(1_000);
    let passed = d.snapshot.time - from;
    assert!((passed - 500.0).abs() < 60.0, "{passed}");
}

/// The practised attempt stays practice until the play has started over: its key pressed as
/// the last object ends saves nothing (ADR-0262).
#[test]
fn practice_ended_at_the_end_of_the_beatmap_saves_nothing() {
    let map = beatmap();
    let end = map
        .hit_objects
        .iter()
        .map(|o| o.end_time())
        .fold(0.0, f64::max);
    let mut d = practising(&map, -500.0);
    d.run_to(end + 200.0);
    d.session.end_practice();
    for _ in 0..50 {
        d.tick(&[]);
        assert_ne!(d.state(), PlayState::Passed);
    }
    assert!(!d.snapshot.practice.used);
    assert!(d.snapshot.time < 0.0, "{}", d.snapshot.time);
    assert!(d.session.take_finished_attempt().is_none());
}

/// The metronome's panel opens from the bar and holds it open; turned on there, the attempt is
/// practice and clicks go on in the next one, but never in a play that counts.
#[test]
fn the_metronome_turned_on_makes_practice_and_sounds_in_nothing_else() {
    use slam_play::metronome::{MetronomeConfig, PanelLayout};
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.session.set_practice_allowed(true);
    d.run_to(500.0);
    d.session.hold_practice(true, d.now);
    d.run(5);
    let bar = slam_play::practice::BarLayout::new(640.0, 480.0);
    let click = |d: &mut Driver, [x, y, w, h]: [f32; 4]| {
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        let button = |down| InputKind::MouseButton {
            button: MouseButton::Left,
            down,
        };
        let now = d.now;
        d.tick(&[
            press(now, InputKind::MouseMove { x, y }),
            press(now, button(true)),
            press(now, button(false)),
        ]);
    };
    click(&mut d, bar.buttons[3]);
    d.session.hold_practice(false, d.now);
    d.run(50);
    assert!(d.snapshot.practice.metronome.open);
    assert!(
        d.snapshot.practice.metronome.bpm > 0.0,
        "quiet, it says the tempo"
    );
    assert!(d.snapshot.practice.open, "the panel keeps the bar");
    assert!(!d.session.is_practising());
    click(&mut d, PanelLayout::new(640.0, 480.0).toggle);
    assert!(d.session.is_practising());
    let config = d.session.take_metronome_changed().unwrap();
    assert!(config.on);
    assert!(d.session.take_metronome_changed().is_none());
    let before = d.sink.effects;
    let from = d.snapshot.time;
    d.run_to(from + 2_100.0);
    assert!(d.sink.effects > before, "it clicks");
    // A press beside the panel closes it, and the bar goes with nothing holding it.
    click(&mut d, [0.0, 0.0, 4.0, 4.0]);
    d.run(5);
    assert!(!d.snapshot.practice.metronome.open);

    // The next play, the metronome still on: quiet until it is practice.
    let effects = |config: MetronomeConfig, practise: bool| {
        let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
        d.session.set_practice_allowed(true);
        d.session.set_metronome(config);
        d.run_to(500.0);
        if practise {
            d.session.hold_practice(true, d.now);
            d.session.seek_practice(500.0);
        }
        d.run_to(4_000.0);
        d.sink.effects
    };
    let off = MetronomeConfig::default();
    assert_eq!(effects(config, false), effects(off, false));
    assert!(effects(config, true) > effects(off, true));

    // Left on from before, its panel can be opened and touched in an attempt that counts:
    // only turning it on makes that practice.
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.session.set_practice_allowed(true);
    d.session.set_metronome(config);
    d.run_to(500.0);
    d.session.hold_practice(true, d.now);
    d.run(5);
    click(&mut d, bar.buttons[3]);
    d.run(5);
    let panel = PanelLayout::new(640.0, 480.0);
    click(&mut d, [panel.plate[0], panel.plate[1], 4.0, 4.0]);
    click(&mut d, PanelLayout::segment(panel.sounds, 1, 3));
    assert!(d.session.take_metronome_changed().is_some());
    assert!(!d.session.is_practising());
}

/// The clicks go with the music: the global offset, which moves the play against a device's
/// delay, moves them by as much of the play's time, at the rate of the mods; a beatmap's own
/// offset does not.
#[test]
fn the_metronome_follows_the_music_under_the_offsets() {
    let map = beatmap();
    let clicks = |global_ms: f64, beatmap_ms: f64| {
        let offsets = Offsets {
            global_ms,
            beatmap_ms,
        };
        let mods = rate_mod("DT");
        let mut d = Driver::with_offsets(&map, mods, RulesProfile::Lazer, offsets);
        d.session.set_practice_allowed(true);
        d.session
            .set_metronome(slam_play::metronome::MetronomeConfig {
                on: true,
                ..Default::default()
            });
        d.run_to(300.0);
        d.session.hold_practice(true, d.now);
        d.session.seek_practice(300.0);
        d.run(50);
        let mut found = Vec::new();
        while found.len() < 3 {
            let before = d.sink.effects;
            d.tick(&[]);
            if d.sink.effects > before {
                found.push(d.snapshot.time);
            }
            assert!(d.snapshot.time < 20_000.0, "{found:?}");
        }
        found
    };
    let plain = clicks(0.0, 0.0);
    for (offsets, moved) in [
        ((40.0, 0.0), 60.0),
        ((-20.0, 0.0), -30.0),
        ((0.0, 25.0), 0.0),
    ] {
        for (a, b) in plain.iter().zip(clicks(offsets.0, offsets.1)) {
            assert!((b - a - moved).abs() < 4.0, "{offsets:?}: {a} -> {b}");
        }
    }
}

/// The application gives the play its settings with every tick: a volume being dragged
/// outlives them and is handed over once, at its last place. Covered by the settings panel
/// the drag ends there.
#[test]
fn the_metronomes_volume_dragged_over_several_ticks_is_kept() {
    use slam_play::metronome::PanelLayout;
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.session.set_practice_allowed(true);
    d.run_to(500.0);
    d.session.hold_practice(true, d.now);
    d.session.open_metronome(d.now);
    d.run(5);
    let [x, y, w, h] = PanelLayout::new(640.0, 480.0).track;
    let to = |share: f32| InputKind::MouseMove {
        x: x + w * share,
        y: y + h / 2.0,
    };
    let button = |down| InputKind::MouseButton {
        button: MouseButton::Left,
        down,
    };
    let mut settings = d.session.take_metronome_changed().unwrap_or_default();
    let mut handed = 0;
    let mut tick = |d: &mut Driver, kinds: &[InputKind]| {
        let now = d.now;
        let events: Vec<InputEvent> = kinds.iter().map(|&kind| press(now, kind)).collect();
        d.tick(&events);
        if let Some(changed) = d.session.take_metronome_changed() {
            settings = changed;
            handed += 1;
        }
        d.session.set_metronome(settings);
        (settings.volume, handed)
    };
    tick(&mut d, &[to(0.2), button(true)]);
    tick(&mut d, &[]);
    tick(&mut d, &[to(0.35)]);
    assert_eq!(tick(&mut d, &[]).1, 0, "not while it is held");
    tick(&mut d, &[button(false)]);
    let (volume, handed) = tick(&mut d, &[]);
    assert!((volume - 0.35).abs() < 0.02, "{volume}");
    assert_eq!(handed, 1);

    tick(&mut d, &[to(0.5), button(true)]);
    d.session.follow_covered(&[]);
    tick(&mut d, &[]);
    let (volume, handed) = tick(&mut d, &[to(0.9)]);
    assert!((volume - 0.5).abs() < 0.02, "{volume}");
    assert_eq!(handed, 2);
}

/// The bar brought out and put away changes nothing: the attempt passes and is kept. A press
/// on it goes there, and from then on the attempt is practice.
#[test]
fn the_bar_alone_does_not_make_the_attempt_practice() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.session.set_practice_allowed(true);
    d.run_to(500.0);
    d.session.hold_practice(true, d.now);
    d.tick(&[]);
    d.tick(&[]);
    assert!(d.snapshot.practice.open && !d.snapshot.practice.used);
    assert!(!d.session.is_practising());
    d.run_to(6_000.0);
    assert!(d.snapshot.practice.open, "as long as the key is held");
    d.session.hold_practice(false, d.now);
    d.run(2);
    assert!(!d.snapshot.practice.open);
    d.session.hold_practice(true, d.now);
    d.run_until(20_000, |s| s.state == PlayState::Passed);
    assert!(!d.snapshot.practice.open, "not over the results");
    assert!(d.session.take_finished_attempt().is_some());

    let mut d = Driver::new(&map, ModSet::default());
    d.session.set_practice_allowed(true);
    d.run_to(500.0);
    d.session.hold_practice(true, d.now);
    d.run(5);
    let bar = slam_play::practice::BarLayout::new(640.0, 480.0);
    let [x, y, w, h] = bar.strip;
    let press_at = [
        press(
            d.now,
            InputKind::MouseMove {
                x: x + w * 0.5,
                y: y + h * 0.5,
            },
        ),
        press(
            d.now,
            InputKind::MouseButton {
                button: MouseButton::Left,
                down: true,
            },
        ),
    ];
    d.tick(&press_at);
    d.run(20);
    assert!(d.snapshot.practice.used && d.session.is_practising());
    let (first, last) = d.snapshot.practice.range;
    let middle = (first + last) / 2.0;
    assert!(
        (d.snapshot.time - middle).abs() < 100.0,
        "{}",
        d.snapshot.time
    );
}

/// Escape before the clock has a position calls the start off: nothing has played yet.
#[test]
fn escape_while_the_play_waits_for_its_clock_leaves() {
    let map = beatmap();
    let mut track = Track::default();
    let mut session = session(&map, &track);
    let mut sink = Sink::default();
    let mut snapshot = PlaySnapshot::default();
    let mut tick = |now: u64, events: &[InputEvent]| {
        session.tick(
            now,
            events,
            None,
            None,
            &mut track,
            &mut sink,
            &mut snapshot,
        );
        snapshot.state
    };
    assert_eq!(tick(T0, &[]), PlayState::Waiting);
    let escape = press(
        T0 + MS,
        InputKind::Key {
            scancode: ESCAPE,
            down: true,
        },
    );
    assert_eq!(tick(T0 + MS, &[escape]), PlayState::Exited);
    assert_eq!(tick(T0 + 2 * MS, &[]), PlayState::Exited);
}

/// Shift held for the bar leaves the play's keys as they are; let go, it is a modifier again.
#[test]
fn the_plays_keys_work_while_the_bar_is_held_out() {
    const SHIFT: u16 = 225;
    let map = delayed(20_000.0);
    let mut d = Driver::new(&map, ModSet::default());
    d.session.set_practice_allowed(true);
    d.run_to(2_000.0);
    let down = [d.key(SHIFT, true)];
    d.tick(&down);
    d.session.hold_practice(true, d.now);
    d.run(5);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
    let up = [d.key(SHIFT, false)];
    d.tick(&up);
    d.session.hold_practice(false, d.now);
    d.tick(&[]);
    // Without the bar Shift+Escape is another combination.
    let down = [d.key(SHIFT, true)];
    d.tick(&down);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
}

/// Autoplay goes on from where practice seeks to, without playing what is before.
#[test]
fn autoplay_seeks_in_practice_without_playing_the_way() {
    use slam_osu::judgement::HitResult;
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::Autoplay]));
    d.session.set_practice_allowed(true);
    d.run_to(100.0);
    d.session.hold_practice(true, d.now);
    d.run(20);
    // Into the slider at 5000, and right on its start: its press is still played.
    for (to, first) in [(5_120.0, 6_400.0), (5_000.0, 5_000.0)] {
        d.session.seek_practice(to);
        d.run(20);
        d.run_to(6_500.0);
        let log = d.session.log().events();
        assert!(log[0].time >= first - 1.0, "{to}: {}", log[0].time);
        assert!(log.iter().all(|j| j.result == j.max_result), "{to}");
        assert!(log.iter().all(|j| j.result != HitResult::Miss));
    }
}

/// Without `gameplay.practice` the key starts nothing and the menu does not offer it.
#[test]
fn practice_not_allowed_does_not_start() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_to(500.0);
    d.session.hold_practice(true, d.now);
    d.run(20);
    assert!(!d.snapshot.practice.on && !d.snapshot.menu.practice_allowed);
}

/// Wherever a seek lands, in a slider or just after a circle, what started before is gone and
/// counts for nothing.
#[test]
fn a_seek_into_an_object_does_not_miss_it() {
    let map = beatmap();
    for (object, profile) in map
        .hit_objects
        .iter()
        .flat_map(|o| RulesProfile::ALL.map(|profile| (o, profile)))
    {
        for at in [object.start_time + 20.0, object.end_time() - 5.0] {
            if at <= object.start_time {
                continue;
            }
            let mut d = practising_with(&map, -500.0, profile);
            let next = map
                .hit_objects
                .iter()
                .map(|o| o.start_time)
                .find(|t| *t >= at);
            d.session.seek_practice(at);
            d.run(2);
            // Up to when the next object could be missed.
            d.run_to(next.map_or(at + 300.0, |t| t.min(at + 300.0)));
            assert_eq!(d.snapshot.hud.counts, [0; 4], "{at}");
            assert!(d.session.log().events().is_empty(), "{at}");
        }
    }
}

/// Ahead near the end stops at the last object, and the end goes back to before the last notes.
#[test]
fn practice_at_the_end_does_not_go_round_nothing() {
    let map = delayed(20_000.0);
    let last = map.hit_objects.last().unwrap().end_time();
    let mut d = practising(&map, 2_000.0);
    for _ in 0..12 {
        d.tap(79);
        d.run(5);
    }
    assert!(d.snapshot.time < last + 100.0, "{}", d.snapshot.time);
    d.run(1_100);
    assert!(d.snapshot.time < last - 3_000.0, "{}", d.snapshot.time);
}

/// A seek during the skip's dip drops the dip and brings the music back.
#[test]
fn a_seek_during_the_skips_dip_brings_the_music_back() {
    let map = delayed(29_000.0);
    let mut d = practising(&map, 100.0);
    d.tap(SPACE);
    d.run(50);
    assert!(d.snapshot.skip_dip_ns.is_some());
    d.tap(79);
    d.run(300);
    assert_eq!(d.snapshot.skip_dip_ns, None);
    assert!(d.snapshot.time < 10_000.0, "{}", d.snapshot.time);
    let last_fade = d.track.adjustments.iter().rev().find_map(|a| match a {
        TrackAdjustment::Fade { volume, .. } => Some(*volume),
        _ => None,
    });
    assert_eq!(last_fade, Some(1.0));
}

/// A retry held in practice waits for its release, as in a play, and is no retry in the menu.
#[test]
fn a_held_retry_waits_in_practice() {
    let map = delayed(20_000.0);
    let mut d = practising(&map, 2_000.0);
    d.run(1_000);
    let down = [d.key(GRAVE, true)];
    d.tick(&down);
    d.run(400);
    let held = d.snapshot.time;
    d.run(200);
    assert_eq!(d.snapshot.time, held);
    assert!((held - 2_000.0).abs() < 60.0, "{held}");
    let up = [d.key(GRAVE, false)];
    d.tick(&up);
    d.run(200);
    assert!(d.snapshot.time > held + 100.0);
    assert!(d.snapshot.practice.on);
    // A seek with the key held waits for it too, and so does the end of practice.
    let down = [d.key(GRAVE, true)];
    d.tick(&down);
    d.run(400);
    d.tap(79);
    d.run(50);
    let held = d.snapshot.time;
    d.run(200);
    assert_eq!(d.snapshot.time, held);
    let up = [d.key(GRAVE, false)];
    d.tick(&up);
    d.run(200);
    assert!(d.snapshot.time > held + 100.0);
    d.tap(ESCAPE);
    assert_eq!(d.snapshot.menu.info.retries, 0);
    d.tap(ESCAPE);
    let down = [d.key(GRAVE, true)];
    d.tick(&down);
    d.run(400);
    d.session.end_practice();
    d.run(50);
    let held = d.snapshot.time;
    d.run(200);
    assert_eq!((d.snapshot.time, d.snapshot.practice.used), (held, false));
}

/// A long attempt is what the offset is matched to after a retry and after practice, not the
/// few hits since.
#[test]
fn the_timing_of_a_long_attempt_outlives_a_retry_and_practice() {
    let (head, _) = common::MAP.split_once("[HitObjects]\n").unwrap();
    let mut text = format!("{head}[HitObjects]\n");
    for i in 0..100 {
        text.push_str(&format!("{},192,{},1,0\n", 100 + i, 1_000 + 100 * i));
    }
    let map = Beatmap::decode(text.as_bytes()).unwrap();
    let autoplay = || mods(vec![slam_osu::mods::Mod::Autoplay]);
    let mut d = Driver::new(&map, autoplay());
    d.run_to(3_000.0);
    assert!(d.session.timing().is_none(), "too few hits");
    d.run_to(8_000.0);
    let hits = d.session.timing().unwrap().0.hits;
    assert!(hits >= 65, "{hits}");
    d.hold(None, GRAVE, 200);
    d.run(100);
    assert!(d.session.timing().unwrap().0.hits >= hits);
    // Practice counts for nothing, what was played before it does.
    let mut d = Driver::new(&map, autoplay());
    d.session.set_practice_allowed(true);
    d.run_to(8_000.0);
    d.session.hold_practice(true, d.now);
    let kept = d.session.timing().unwrap().0.hits;
    assert!(kept >= 65);
    d.session.seek_practice(1_000.0);
    d.run(8_500);
    assert_eq!(d.session.timing().unwrap().0.hits, kept);
}

/// A seek from the pause goes there and plays: no second action to go on.
#[test]
fn a_seek_on_the_pause_plays_from_there() {
    let map = delayed(20_000.0);
    let mut d = practising(&map, 2_000.0);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
    d.tap(79);
    d.run(50);
    assert_eq!(d.state(), PlayState::Playing);
    assert!(d.snapshot.time > 6_900.0 && !d.snapshot.menu.visible);
}

/// The practice's speed is times the mods'.
#[test]
fn the_practice_speed_is_on_top_of_the_mods() {
    let map = delayed(20_000.0);
    let mut d = Driver::new(&map, rate_mod("DT"));
    d.session.set_practice_allowed(true);
    d.run_to(2_000.0);
    d.session.hold_practice(true, d.now);
    // The test's track takes a new tempo from its last seek on.
    d.session.seek_practice(2_000.0);
    d.run(50);
    for _ in 0..10 {
        d.tap(78);
    }
    d.run(100);
    let from = d.snapshot.time;
    d.run(1_000);
    let passed = d.snapshot.time - from;
    assert!((passed - 750.0).abs() < 60.0, "{passed}");
}

/// With `gameplay.skip_breaks` the skip works in a break as in the intro, to a second before
/// the next object shows; without it Space does nothing there.
#[test]
fn a_break_is_skipped_only_when_the_setting_is_on() {
    let mut map = beatmap();
    let mut late = map.hit_objects[0].clone();
    late.start_time = 30_000.0;
    let shows = late.start_time - late.defaults.time_preempt;
    map.hit_objects.push(late);
    map.breaks.push(slam_osu::breaks::Break {
        start: 8_000.0,
        end: 29_000.0,
    });
    for on in [false, true] {
        let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
        d.session
            .set_service_options(slam_play::service::ServiceOptions {
                skip_breaks: on,
                ..Default::default()
            });
        d.run_to(7_900.0);
        assert!(!d.snapshot.skip_available, "before the break");
        d.run_to(10_000.0);
        assert_eq!(d.snapshot.skip_available, on);
        d.tap(44);
        // The dip before the seek takes 100 ms.
        for _ in 0..150 {
            d.tick(&[]);
        }
        if on {
            let time = d.snapshot.time;
            let past = time - (shows - 1_000.0);
            assert!((0.0..100.0).contains(&past), "{time} for {shows}");
            assert!(!d.snapshot.skip_available);
        } else {
            assert!(d.snapshot.time < 10_300.0);
        }
    }
}

#[test]
fn a_break_mid_play_pauses_without_cooldown_and_resumes_at_once() {
    let map = with_break();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    let moved = d.mouse(Vec2::new(100.0, 100.0));
    d.tick(&[moved]);
    d.run_to(4600.0);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Playing);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Playing);
    // Out of the break and the cooldown, the resume cursor is back.
    d.run_to(5700.0);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Resuming);
}

#[test]
fn after_a_restart_the_intro_and_the_breaks_count_again() {
    let map = with_break();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.run_to(6000.0);
    assert!(!d.snapshot.is_break_time);
    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.restarts, 1);
    d.run(5);
    assert!(d.snapshot.time < 2000.0, "{}", d.snapshot.time);
    assert!(d.snapshot.is_break_time);
    d.run_to(3000.0);
    assert!(!d.snapshot.is_break_time);
    d.run_to(4600.0);
    assert!(d.snapshot.is_break_time);
}

#[test]
fn f10_toggles_the_mouse_buttons_for_gameplay_only() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.run_to(1500.0);
    let button = |d: &Driver, button, down| press(d.now, InputKind::MouseButton { button, down });

    // In one tick: the press before F10 reaches gameplay, the one after does not.
    let events = [
        button(&d, MouseButton::Left, true),
        d.key(F10, true),
        d.key(F10, false),
        button(&d, MouseButton::Right, true),
    ];
    d.tick(&events);
    assert!(d.session.input().mouse_buttons_disabled());
    d.run(1);
    let held = d.session.input().held();
    assert!(
        held.contains(Actions::LEFT) && !held.contains(Actions::RIGHT),
        "{held:?}"
    );
    // The button pressed before still releases.
    let release = [button(&d, MouseButton::Left, false)];
    d.tick(&release);
    d.run(1);
    assert_eq!(d.session.input().held(), Actions::NONE);

    // Kept over a restart, as a setting.
    d.hold(None, GRAVE, 250);
    assert!(d.session.input().mouse_buttons_disabled());

    // Global bindings still see the buttons: the middle one pauses.
    d.run_until(5000, |s| s.state == PlayState::Playing && s.time >= 1500.0);
    let click = [
        button(&d, MouseButton::Middle, true),
        button(&d, MouseButton::Middle, false),
    ];
    d.tick(&click);
    assert_eq!(d.state(), PlayState::Paused);
    // F10 works while paused too.
    d.tap(F10);
    assert!(!d.session.input().mouse_buttons_disabled());
}

#[test]
fn the_snapshot_carries_the_cursor_path_and_its_expansion() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.run_to(1500.0);
    assert_eq!(d.snapshot.cursor_path.written(), 0);
    let moves = [
        d.mouse(Vec2::new(10.0, 20.0)),
        d.mouse(Vec2::new(30.0, 40.0)),
    ];
    d.tick(&moves);
    let path: Vec<Vec2> = d.snapshot.cursor_path.since(0).collect();
    assert_eq!(path.len(), 2);
    assert!((path[1].x - 30.0).abs() < 1e-3 && (path[1].y - 40.0).abs() < 1e-3);

    let down = d.key(Z, true);
    d.tick(&[down]);
    let pressed_at = d.snapshot.cursor_expand.expanded_at;
    assert!(pressed_at.is_finite());
    assert_eq!(d.snapshot.cursor_expand.contracted_at, f64::NEG_INFINITY);
    d.run(5);
    let up = d.key(Z, false);
    d.tick(&[up]);
    assert!(d.snapshot.cursor_expand.contracted_at > pressed_at);

    // A new play has a new cursor: never expanded.
    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.restarts, 1);
    assert_eq!(d.snapshot.cursor_expand, ExpandTimes::default());
}

#[test]
fn a_button_released_while_paused_contracts_the_cursor_where_gameplay_stopped() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_to(1500.0);
    let down = d.key(Z, true);
    d.tick(&[down]);
    d.run(5);
    d.tap(ESCAPE);
    let paused_at = d.snapshot.time;
    let up = d.key(Z, false);
    d.tick(&[up]);
    assert_eq!(d.snapshot.cursor_expand.contracted_at, f64::NEG_INFINITY);
    // The cursor never moved: gameplay resumes at once and syncs the release.
    d.tap(ESCAPE);
    d.run(2);
    assert_eq!(d.snapshot.cursor_expand.contracted_at, paused_at);
}

#[test]
fn the_os_cursor_hides_while_the_gameplay_cursor_is_the_one_to_follow() {
    for state in [
        PlayState::Waiting,
        PlayState::Playing,
        PlayState::Resuming,
        PlayState::Failing,
        PlayState::Passed,
    ] {
        assert!(state.hides_os_cursor(), "{state:?}");
    }
    for state in [
        PlayState::Paused,
        PlayState::Failed,
        PlayState::Results,
        PlayState::Exited,
    ] {
        assert!(!state.hides_os_cursor(), "{state:?}");
    }
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_to(1500.0);
    assert!(d.state().hides_os_cursor());
    d.tap(ESCAPE);
    assert!(!d.state().hides_os_cursor());
}

#[test]
fn offset_hotkeys_change_the_beatmap_offset_and_time_at_once() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_to(1500.0);
    assert_eq!(d.snapshot.offset_panel.alpha(d.now), 0.0);
    let before = d.snapshot.time;
    d.run(1);
    let step = d.snapshot.time - before;
    let before = d.snapshot.time;
    d.tap(MINUS);
    assert_eq!(d.session.beatmap_offset(), -1.0);
    assert_eq!(d.snapshot.offset_panel.offset_ms, -1.0);
    // Time never goes back: it stands for the millisecond the offset took.
    d.run(1);
    let moved = d.snapshot.time - before;
    assert!(
        (moved - (2.0 * step - 1.0)).abs() < 0.1,
        "{moved} after steps of {step}"
    );
    d.tap(EQUALS);
    d.tap(EQUALS);
    assert_eq!(d.session.beatmap_offset(), 1.0);
    // The panel shows, then goes 500 ms after the last change.
    d.run(250);
    assert!(d.snapshot.offset_panel.alpha(d.now) > 0.9);
    d.run(1000);
    assert_eq!(d.snapshot.offset_panel.alpha(d.now), 0.0);
}

#[test]
fn a_held_offset_key_repeats_its_step() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_to(1500.0);
    let down = d.key(EQUALS, true);
    d.tick(&[down]);
    let repeat = press(d.now, InputKind::KeyRepeat { scancode: EQUALS });
    d.tick(&[repeat, repeat]);
    assert_eq!(d.session.beatmap_offset(), 3.0);
}

/// SLAM's menu opens on its first button: Enter goes on at once.
#[test]
fn slams_pause_menu_opens_on_continue() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    let scheme = slam_ui::theme::ColourScheme::default();
    d.session
        .set_menu_style(MenuStyle::Slam, scheme, PAUSE_BUTTONS);
    d.run_to(1500.0);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
    d.run(500);
    d.tap(ENTER);
    d.run(500);
    assert_eq!(d.state(), PlayState::Playing);
}

#[test]
fn held_arrows_walk_the_pause_menu() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_to(1500.0);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
    // Continue, then two repeats past retry to quit.
    let down = d.key(DOWN, true);
    d.tick(&[down]);
    let repeat = press(d.now, InputKind::KeyRepeat { scancode: DOWN });
    d.tick(&[repeat, repeat]);
    // A repeated Enter presses nothing.
    let enter = press(d.now, InputKind::KeyRepeat { scancode: ENTER });
    d.tick(&[enter]);
    assert_eq!(d.state(), PlayState::Paused);
    d.tap(ENTER);
    assert_eq!(d.state(), PlayState::Exited);
}

#[test]
fn the_offset_stays_within_fifty_ms() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    for _ in 0..55 {
        d.tap(EQUALS);
    }
    assert_eq!(d.session.beatmap_offset(), 50.0);
    for _ in 0..105 {
        d.tap(MINUS);
    }
    assert_eq!(d.session.beatmap_offset(), -50.0);
    assert_eq!(d.snapshot.offset_panel.offset_ms, -50.0);
}

#[test]
fn the_offset_is_fixed_while_paused_resuming_or_turned_off() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    let moved = d.mouse(Vec2::new(300.0, 300.0));
    d.tick(&[moved]);
    d.run_to(1500.0);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
    d.tap(MINUS);
    assert_eq!(d.session.beatmap_offset(), 0.0);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Resuming);
    d.tap(MINUS);
    assert_eq!(d.session.beatmap_offset(), 0.0);
    assert_eq!(d.snapshot.offset_panel.alpha(d.now), 0.0);

    let mut d = Driver::new(&map, ModSet::default());
    d.session.set_offset_adjustable(false);
    d.tap(MINUS);
    assert_eq!(d.session.beatmap_offset(), 0.0);
}

/// The test map with a circle at 20 s and a break before it, effective from 7 s to
/// 18.675 s.
fn long_break() -> Beatmap {
    let mut map =
        Beatmap::decode(format!("{}256,192,20000,1,0\n", common::MAP).as_bytes()).unwrap();
    map.breaks.push(slam_osu::breaks::Break {
        start: 7000.0,
        end: 19000.0,
    });
    map
}

#[test]
fn the_offset_changes_only_in_the_first_ten_seconds_or_in_breaks() {
    let map = long_break();
    let start = slam_osu::lead_in::gameplay_start_time(&map);
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.run_to(start + 10_000.0);
    d.tap(MINUS);
    assert_eq!(d.session.beatmap_offset(), -1.0);
    // Past ten seconds, in the break.
    d.run_to(start + 10_100.0);
    assert!(d.snapshot.is_break_time);
    d.tap(MINUS);
    assert_eq!(d.session.beatmap_offset(), -2.0);
    // After the break.
    d.run_to(19_000.0);
    assert!(!d.snapshot.is_break_time);
    d.tap(MINUS);
    assert_eq!(d.session.beatmap_offset(), -2.0);
}

#[test]
fn the_offset_outlives_a_quick_retry_and_its_panel_does_not() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_to(1500.0);
    d.tap(MINUS);
    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.restarts, 1);
    assert_eq!(d.session.beatmap_offset(), -1.0);
    assert_eq!(d.snapshot.offset_panel.offset_ms, -1.0);
    assert_eq!(d.snapshot.offset_panel.alpha(d.now), 0.0);
}

#[test]
fn offset_presses_in_one_tick_apply_in_order_and_time_never_goes_back() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_to(1500.0);
    let presses = [
        d.key(Z, true),
        d.key(MINUS, true),
        d.key(MINUS, true),
        d.key(EQUALS, true),
        d.key(Z, false),
    ];
    let mut last = d.snapshot.time;
    d.tick(&presses);
    assert_eq!(d.session.beatmap_offset(), -1.0);
    for _ in 0..5 {
        assert!(d.snapshot.time >= last);
        last = d.snapshot.time;
        d.run(1);
    }
    // Z went to gameplay around the presses: pressed, then released.
    assert!(!d.session.input().held().contains(Actions::LEFT));
}

#[test]
fn the_pause_menu_shows_what_the_play_is_at_and_continues() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    assert!(!d.snapshot.menu.visible);
    d.run_to(1500.0);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
    let menu = d.snapshot.menu;
    assert!(menu.visible);
    assert_eq!(menu.kind, MenuKind::Pause);
    assert_eq!(menu.info.retries, 0);
    let first = map.hit_objects[0].start_time;
    let last = map
        .hit_objects
        .iter()
        .map(|o| o.end_time())
        .fold(f64::NEG_INFINITY, f64::max);
    assert_eq!(
        menu.info.progress,
        song_progress(d.snapshot.time, first, last)
    );
    assert!(menu.info.progress > 0);
    assert_eq!(menu.info.accuracy, d.snapshot.hud.accuracy);

    // Enter with nothing selected does nothing; down selects continue.
    d.tap(ENTER);
    assert_eq!(d.state(), PlayState::Paused);
    d.tap(DOWN);
    d.tap(ENTER);
    // The cursor never moved: gameplay goes on at once.
    assert_eq!(d.state(), PlayState::Playing);
    assert!(!d.snapshot.menu.visible);

    // The middle mouse button continues too (after the pause cooldown).
    d.run(1_000);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
    let middle = press(
        d.now,
        InputKind::MouseButton {
            button: MouseButton::Middle,
            down: true,
        },
    );
    d.tick(&[middle]);
    assert_eq!(d.state(), PlayState::Playing);
}

#[test]
fn the_pause_menu_retries_without_skipping_and_quits() {
    let map = delayed(29000.0);
    let mut d = Driver::new(&map, ModSet::default());
    d.run(100);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
    // Up starts from the bottom: quit, then retry.
    d.tap(UP);
    d.tap(UP);
    let commands = d.track.commands.len();
    d.tap(SPACE);
    assert_eq!(d.state(), PlayState::Playing);
    assert_eq!(d.snapshot.restarts, 1);
    assert!(!d.snapshot.menu.visible);
    d.run(10);
    // Unlike a quick retry, the menu's retry does not skip the intro.
    assert!(!d.track.commands[commands..].contains(&Command::Seek(27000 * 48)));
    assert!(d.snapshot.time < 1_000.0, "{}", d.snapshot.time);

    d.tap(ESCAPE);
    assert_eq!(d.snapshot.menu.info.retries, 1);
    d.tap(UP);
    d.tap(ENTER);
    assert_eq!(d.state(), PlayState::Exited);
}

#[test]
fn the_menu_loop_plays_while_a_menu_shows_and_the_buttons_ask_for_their_sounds() {
    let map = delayed(29000.0);
    let mut d = Driver::new(&map, ModSet::default());
    d.run(100);
    assert!(d.sink.looping.is_empty());
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
    assert_eq!(d.sink.looping.len(), 1);
    let pause_loop = d.sink.looping[0];
    // Showing selects nothing: no sound.
    assert_eq!(d.take_cues(), MenuCues::default());
    // The loop plays on through the pause: the gameplay sounds' stops leave it alone.
    d.run(500);
    assert_eq!(d.sink.looping, [pause_loop]);

    // Down selects continue; Enter presses it.
    d.tap(DOWN);
    assert_eq!(
        d.take_cues(),
        MenuCues {
            hover: true,
            ..MenuCues::default()
        }
    );
    d.tap(ENTER);
    assert_eq!(d.state(), PlayState::Playing);
    assert_eq!(
        d.take_cues(),
        MenuCues {
            confirm: true,
            ..MenuCues::default()
        }
    );
    // It fades out over 200 ms, then stops.
    d.run(150);
    assert_eq!(d.sink.looping, [pause_loop]);
    d.run(100);
    assert!(d.sink.looping.is_empty());

    // Retry stops the loop at once, and its sound survives the restart.
    d.run(1_000);
    d.tap(ESCAPE);
    assert_eq!(d.sink.looping.len(), 1);
    d.tap(UP);
    d.tap(UP);
    let _ = d.take_cues();
    d.tap(ENTER);
    assert_eq!(d.snapshot.restarts, 1);
    assert!(d.sink.looping.is_empty());
    assert!(d.take_cues().confirm);

    // Quit stops it too, with the button's click (leaving sounds `menuback`).
    d.run(100);
    d.tap(ESCAPE);
    assert_eq!(d.sink.looping.len(), 1);
    d.tap(UP);
    let _ = d.take_cues();
    d.tap(ENTER);
    assert_eq!(d.state(), PlayState::Exited);
    assert!(d.sink.looping.is_empty());
    assert_eq!(
        d.take_cues(),
        MenuCues {
            click: true,
            ..MenuCues::default()
        }
    );
}

#[test]
fn the_fail_menu_plays_the_loop_and_its_save_button_clicks() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_until(60_000, |s| s.state == PlayState::Failing);
    assert!(d.sink.looping.is_empty());
    d.run_until(10_000, |s| s.state == PlayState::Failed);
    assert_eq!(d.sink.looping.len(), 1);
    assert_eq!(d.snapshot.menu.kind, MenuKind::Fail);
    let _ = d.take_cues();
    d.tap(F1);
    assert!(d.take_cues().click);
    // The menu stays: so does the loop.
    d.run(500);
    assert_eq!(d.sink.looping.len(), 1);
}

#[test]
fn space_in_the_pause_menu_does_not_skip_the_intro() {
    let map = delayed(29000.0);
    let mut d = Driver::new(&map, ModSet::default());
    d.run(100);
    assert!(d.snapshot.skip_available);
    d.tap(ESCAPE);
    d.tap(DOWN);
    let commands = d.track.commands.len();
    d.tap(SPACE);
    assert_eq!(d.state(), PlayState::Playing);
    d.run(10);
    assert!(!d.track.commands[commands..].contains(&Command::Seek(27000 * 48)));
    // Space while playing still skips, after the dip.
    d.tap(SPACE);
    d.run(105);
    assert!(d.track.commands.contains(&Command::Seek(27000 * 48)));
}

/// A quick retry in the middle of the skip's dip brings the music back at once and drops
/// the dip (ADR-0160).
#[test]
fn a_retry_during_the_skips_dip_brings_the_music_back() {
    let map = delayed(29000.0);
    let mut d = Driver::new(&map, ModSet::default());
    d.run(100);
    d.tap(SPACE);
    d.run(50);
    assert!(d.snapshot.skip_dip_ns.is_some());
    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.restarts, 1);
    assert_eq!(d.snapshot.skip_dip_ns, None);
    let last_fade = d.track.adjustments.iter().rev().find_map(|a| match a {
        TrackAdjustment::Fade {
            volume,
            duration_ms,
            ..
        } => Some((*volume, *duration_ms)),
        _ => None,
    });
    assert_eq!(last_fade, Some((1.0, 0.0)));
}

/// A fade that does not queue is tried again: the music must not stay silent (ADR-0160).
#[test]
fn a_refused_fade_is_tried_again() {
    let map = delayed(29000.0);
    let mut d = Driver::new(&map, ModSet::default());
    d.run(100);
    d.track.refuse_adjust = true;
    d.tap(SPACE);
    d.run(400);
    let fades: Vec<f32> = d
        .track
        .adjustments
        .iter()
        .filter_map(|a| match a {
            TrackAdjustment::Fade { volume, .. } => Some(*volume),
            _ => None,
        })
        .collect();
    assert_eq!(fades, [0.0, 1.0]);
    assert!(d.track.commands.contains(&Command::Seek(27000 * 48)));
}

#[test]
fn the_fail_menu_retries_or_quits_with_the_mouse() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_until(10_000, |s| s.state == PlayState::Failing);
    assert!(!d.snapshot.menu.visible, "not during the fail animation");
    d.run_until(3_000, |s| s.state == PlayState::Failed);
    assert!(d.snapshot.menu.visible);
    assert_eq!(d.snapshot.menu.kind, MenuKind::Fail);

    // A click on retry: down and up over the button.
    let over = d.menu_mouse(MenuKind::Fail, 0);
    d.tick(&[over]);
    let left = |d: &Driver, down| {
        press(
            d.now,
            InputKind::MouseButton {
                button: MouseButton::Left,
                down,
            },
        )
    };
    let down = left(&d, true);
    d.tick(&[down]);
    assert_eq!(d.state(), PlayState::Failed);
    let up = left(&d, false);
    d.tick(&[up]);
    assert_eq!(d.state(), PlayState::Playing);
    assert_eq!(d.snapshot.restarts, 1);
    assert!(!d.snapshot.menu.visible);

    // Failed again: a click on quit.
    d.run_until(10_000, |s| s.state == PlayState::Failed);
    assert_eq!(d.snapshot.menu.info.retries, 1);
    let over = d.menu_mouse(MenuKind::Fail, 1);
    let (down, up) = (left(&d, true), left(&d, false));
    d.tick(&[over, down, up]);
    assert_eq!(d.state(), PlayState::Exited);
}

#[test]
fn continue_and_the_resume_click_in_one_tick_go_on_playing() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    // The cursor stands on continue's place when gameplay pauses.
    let over = d.menu_mouse(MenuKind::Pause, 0);
    d.tick(&[over]);
    d.run_to(1500.0);
    d.tap(ESCAPE);
    d.tap(ENTER);
    assert_eq!(
        d.state(),
        PlayState::Paused,
        "hovering alone selects nothing"
    );
    let mut nudge = d.menu_mouse(MenuKind::Pause, 0);
    if let InputKind::MouseMove { x, .. } = &mut nudge.kind {
        *x += 1.0;
    }
    let left = |d: &Driver, down| {
        press(
            d.now,
            InputKind::MouseButton {
                button: MouseButton::Left,
                down,
            },
        )
    };
    let (down, up) = (left(&d, true), left(&d, false));
    // Continue, then the resume target (where gameplay's cursor stopped) is clicked.
    let click = d.key(Z, true);
    d.tick(&[nudge, down, up, click]);
    assert_eq!(d.state(), PlayState::Playing);
}

#[test]
fn quick_retry_takes_the_menu_away_and_quick_exit_leaves_with_it() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_to(500.0);
    d.tap(ESCAPE);
    assert!(d.snapshot.menu.visible);
    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.restarts, 1);
    assert!(!d.snapshot.menu.visible);

    d.run(10);
    d.tap(ESCAPE);
    assert!(d.snapshot.menu.visible);
    d.hold(Some(LCTRL), GRAVE, 200);
    assert_eq!(d.state(), PlayState::Exited);
    // It goes with the play's last picture (ADR-0260).
    assert!(d.snapshot.menu.visible);
    // Keys after quitting press nothing.
    d.tap(DOWN);
    d.tap(ENTER);
    assert_eq!(d.state(), PlayState::Exited);
}

#[test]
fn the_middle_button_quits_the_fail_menu() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_until(10_000, |s| s.state == PlayState::Failed);
    let middle = press(
        d.now,
        InputKind::MouseButton {
            button: MouseButton::Middle,
            down: true,
        },
    );
    d.tick(&[middle]);
    assert_eq!(d.state(), PlayState::Exited);
}

#[test]
fn the_menu_is_hit_in_the_units_of_the_input() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    // Input in points on a window twice the default size.
    d.session.set_layout(PlayfieldLayout::new(1280.0, 960.0));
    d.run_until(10_000, |s| s.state == PlayState::Failed);
    let ([x, y], [w, h]) = menu_layout(1280.0, 960.0, MenuKind::Fail).button(1);
    let over = press(
        d.now,
        InputKind::MouseMove {
            x: x + w / 2.0,
            y: y + h / 2.0,
        },
    );
    let left = |down| {
        press(
            d.now,
            InputKind::MouseButton {
                button: MouseButton::Left,
                down,
            },
        )
    };
    let (down, up) = (left(true), left(false));
    d.tick(&[over, down, up]);
    assert_eq!(d.state(), PlayState::Exited);
}

fn rate_mod(acronym: &str) -> ModSet {
    mods(vec![slam_osu::mods::Mod::from_acronym(acronym)])
}

/// Ticks until the track plays, then checks that game time runs `rate` times as fast as the
/// output from the start time on.
fn assert_runs_at(d: &mut Driver, rate: f64) {
    d.run(2_000);
    let real_ms = (d.now - MS - T0) as f64 / MS as f64;
    let expected = d.session.start_time() + rate * real_ms;
    assert!(
        (d.snapshot.time - expected).abs() < 0.5,
        "{} for {expected}",
        d.snapshot.time
    );
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModRateAdjust.cs (ApplyToTrack)
#[test]
fn rate_mods_set_the_track_tempo_or_frequency_and_the_clock_rate() {
    let map = beatmap();
    // Mod, tempo, frequency, rate: Double Time and Half Time keep the pitch, Nightcore and
    // Daycore take their speed as frequency.
    for (acronym, tempo, freq, rate) in [
        ("DT", 1.5, 1.0, 1.5_f64),
        ("HT", 0.75, 1.0, 0.75),
        ("NC", 1.0, 1.5, 1.5),
        ("DC", 1.0, 0.75, 0.75),
    ] {
        let mut d = Driver::new(&map, rate_mod(acronym));
        assert_eq!(d.track.rates, [tempo], "{acronym}");
        assert_eq!(d.track.adjustments[0], frequency(freq, 0.0), "{acronym}");
        // The lead-in runs at the clock's rate: the track starts when game time reaches 0.
        let frame = (1000.0 / rate * 48.0).round() as u64;
        assert_eq!(
            d.track.commands,
            [Command::Pause, Command::Seek(0), Command::PlayAt(frame)],
            "{acronym}"
        );
        assert_runs_at(&mut d, rate);
    }
}

#[test]
fn a_restart_keeps_the_rate() {
    let map = beatmap();
    let mut d = Driver::new(&map, rate_mod("DT"));
    d.run_to(1_500.0);
    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.restarts, 1);
    d.run(5);
    // The tempo stays with the track; the clock keeps its rate.
    assert_eq!(d.track.rates, [1.5]);
    let since_start = d.snapshot.time - d.session.start_time();
    assert!((0.0..10.0).contains(&since_start), "{since_start}");
    let time = d.snapshot.time;
    d.run(100);
    assert!(
        (d.snapshot.time - time - 150.0).abs() < 0.5,
        "{}",
        d.snapshot.time
    );
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/FailAnimationContainer.cs (Start)
#[test]
fn failing_with_nightcore_slows_its_frequency_to_a_stop_and_a_restart_brings_it_back() {
    let map = beatmap();
    let mut d = Driver::new(&map, rate_mod("NC"));
    d.run_until(10_000, |s| s.state == PlayState::Failing);
    // The fall from the mods' frequency: lazer multiplies 1 → 0 by it.
    assert_eq!(d.track.adjustments[4], frequency(0.0, 2_500.0));
    let frame = d.track.frame.get();
    let speed = d.track.music(frame).unwrap().anchor.speed_at(frame as f64);
    assert!(speed > 1.4 && speed <= 1.5, "{speed}");
    d.run_until(10_000, |s| s.state == PlayState::Failed);
    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.restarts, 1);
    assert_eq!(d.track.adjustments[12], frequency(1.5, 0.0));
    assert_eq!(d.track.rates, [1.0]);
}

#[test]
fn a_refused_rate_is_set_again_before_the_start() {
    let map = beatmap();
    let track = Track {
        refuse_rate: true,
        ..Track::default()
    };
    let session = session_with_mods(&map, &track, Offsets::default(), rate_mod("DT"));
    let mut states = Vec::new();
    let (session, track, _) = run_with(&map, session, track, MS, T0 + 100 * MS, |s| {
        states.push(s.state);
    });
    assert_eq!(session.clock_errors(), 1);
    assert_eq!(states[11], PlayState::Waiting);
    assert_eq!(states[12], PlayState::Playing);
    // Nothing went to the track on the refused tick: the retry 1 ms later seeks and starts
    // at the new rate.
    assert_eq!(track.rates, [1.5]);
    assert_eq!(
        track.commands,
        [
            Command::Pause,
            Command::Seek(0),
            Command::PlayAt(48 + 32_000)
        ]
    );
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Beatmaps/FramedBeatmapClock.cs (TotalAppliedOffset)
#[test]
fn the_global_offset_scales_with_the_rate() {
    let map = beatmap();
    let offsets = Offsets {
        global_ms: 20.0,
        beatmap_ms: 0.0,
    };
    let track = Track::default();
    let session = session_with_mods(&map, &track, offsets, rate_mod("DT"));
    let mut states = Vec::new();
    let (_, track, _) = run_with(&map, session, track, MS, T0 + 100 * MS, |s| {
        states.push((s.state, s.time));
    });
    assert_eq!(states[11].0, PlayState::Playing);
    // Track time is game time less 20 × 1.5 ms: the track starts 1030 ms of track time
    // after the start, 686.7 ms of real time.
    let frame = (1030.0 / 1.5 * 48.0_f64).round() as u64;
    assert_eq!(track.commands.last(), Some(&Command::PlayAt(frame)));
    assert!(
        (states[11].1 - (-1000.0 + 1.5)).abs() < 0.1,
        "{}",
        states[11].1
    );
}

#[test]
fn the_hit_error_meter_hides_during_a_spinner_and_keeps_its_lines() {
    // The shared map's spinner runs from 3200 to 4700.
    let map = beatmap();
    let layout = [LayoutElement::new(
        ComponentKind::HitErrorMeter,
        Anchor::BottomCentre,
        [0.0, 0.0],
    )];
    let mut hud = hud_view(Arc::new(FontRegistry::with_builtin()), &map, &layout);
    hud.update(1280.0, 720.0, &HudValues::default(), 0.0);
    let textures = FrameTextures {
        meter: Some(slam_play::hit_error::MeterTextures {
            white: WHITE,
            disc: WHITE,
            gradient: WHITE,
            triangle: WHITE,
            outline: WHITE,
        }),
        ..FrameTextures::default()
    };
    let mut snapshot = PlaySnapshot::default();
    snapshot.hit_errors.push(slam_play::hit_error::HitError {
        time: 3000.0,
        offset: 10.0,
        result: HitResult::Great,
    });
    let mut batch = SpriteBatch::with_capacity(slam_play::hit_error::MAX_HIT_ERROR_SPRITES);
    let mut draw = |time: f64| {
        snapshot.time = time;
        batch.clear();
        hud.animate(&snapshot, 0);
        hud.push_shapes(
            &mut batch,
            &snapshot,
            0,
            None,
            textures.meter.as_ref(),
            &textures.hud,
        );
        let alpha = batch
            .vertices()
            .iter()
            .map(|v| v.colour[3])
            .fold(0.0_f32, f32::max);
        (batch.len(), alpha)
    };
    let (before, before_alpha) = draw(3100.0);
    assert!(before > 0);
    assert_eq!(draw(3500.0).0, 0, "hidden during the spinner");
    let (fading, fading_alpha) = draw(4700.0 + 100.0);
    assert_eq!(fading, before, "the same sprites, the line included");
    assert!((fading_alpha - before_alpha / 2.0).abs() < 1e-3);
    assert_eq!(draw(5000.0), (before, before_alpha));
}

#[test]
fn a_layout_with_two_meters_draws_without_allocating() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let map = beatmap();
    let lazer = slam_ui::hud_layout::argon_defaults();
    let mut hud = hud_view(registry, &map, &lazer.gameplay);
    assert_eq!(hud.meters().len(), 2);
    hud.request_glyphs(&mut glyphs);
    let meter = slam_play::hit_error::MeterTextures {
        white: WHITE,
        disc: WHITE,
        gradient: WHITE,
        triangle: WHITE,
        outline: WHITE,
    };
    let mut snapshot = PlaySnapshot {
        skip_available: true,
        ..PlaySnapshot::default()
    };
    let mut shapes = SpriteBatch::with_capacity(slam_play::hud::MAX_HUD_SHAPES);
    let mut text = SpriteBatch::with_capacity(256);
    assert_no_alloc(|| {
        for (i, height) in [720.0, 1080.0, 1.0, 0.0]
            .into_iter()
            .cycle()
            .take(8)
            .enumerate()
        {
            snapshot.hit_errors.push(slam_play::hit_error::HitError {
                time: i as f64 * 10.0,
                offset: 5.0,
                result: HitResult::Great,
            });
            hud.update(1920.0, height, &snapshot.hud, 0.0);
            hud.animate(&snapshot, 0);
            shapes.clear();
            text.clear();
            hud.push_shapes(
                &mut shapes,
                &snapshot,
                0,
                Some(WHITE),
                Some(&meter),
                &HudTextures::default(),
            );
            hud.push_text(
                &mut text,
                &snapshot,
                0,
                &mut glyphs,
                &HudTextures::default(),
            );
        }
    });
    assert!(shapes.len() <= slam_play::hud::MAX_HUD_SHAPES);
}

// ---- Replay recording ----

#[test]
fn the_profile_is_kept_by_the_play_and_its_attempt() {
    let map = beatmap();
    for profile in RulesProfile::ALL {
        let track = Track::default();
        let session = session_with_profile(
            &map,
            &track,
            Offsets::default(),
            mods(vec![slam_osu::mods::Mod::NoFail]),
            profile,
        );
        assert_eq!(session.profile(), profile);
        let end = end_ns(&map, session.start_time());
        let events = shifted(
            common::play_with_jitter(&map, 3, 0),
            session.start_time(),
            T0,
        );
        let (mut session, _, _) = run_events(&events, session, track, MS, end, |_| {});
        assert!(session.results().is_some(), "the play passed");
        let attempt = session.take_finished_attempt().expect("the play passed");
        assert_eq!(attempt.profile(), profile);
    }
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "mods the profile does not offer")]
fn the_stable_profile_refuses_classic() {
    let map = beatmap();
    let track = Track::default();
    let classic = slam_osu::mods::Mod::from_acronym("CL");
    session_with_profile(
        &map,
        &track,
        Offsets::default(),
        mods(vec![classic]),
        RulesProfile::Stable,
    );
}

#[test]
fn the_play_judges_by_the_rules_of_its_profile() {
    use slam_osu::rules::{HitPolicy, RulesOptions};

    let map = beatmap();
    let track = Track::default();
    let stable = session_with_profile(
        &map,
        &track,
        Offsets::default(),
        ModSet::default(),
        RulesProfile::Stable,
    );
    assert_eq!(stable.rules_options().policy, HitPolicy::Stable);
    let lazer = session(&map, &track);
    assert_eq!(
        lazer.rules_options(),
        RulesOptions::for_mods(&ModSet::default())
    );
}

#[test]
fn a_passed_play_replays_to_the_same_score() {
    use slam_osu::replay::{PlayScore, ReplayInfo, ReplayInput, Simulator, replay_of_play};

    let map = beatmap();
    let track = Track::default();
    let session = session(&map, &track);
    let end = end_ns(&map, session.start_time());
    // A smooth cursor: between the frames recorded at 60 Hz, a replay moves the cursor in a
    // straight line, so a jittery one would follow sliders differently (a recording artifact,
    // as in lazer; ADR-0029).
    let events = shifted(
        common::play_with_jitter(&map, 3, 0),
        session.start_time(),
        T0,
    );
    let (mut session, _, _) = run_events(&events, session, track, MS, end, |_| {});
    let results = session.results().expect("the play passed");
    let attempt = session.take_finished_attempt().expect("the play passed");
    let frames = attempt.frames().expect("the play recorded");
    assert!(results.statistics.count(HitResult::Great) > 0);
    assert!(!frames.is_empty());
    assert!(frames.windows(2).all(|w| w[0].time <= w[1].time));
    assert_eq!(attempt.score(), results.score);
    assert_eq!(attempt.score_without_mods(), results.score_without_mods);
    assert_eq!(attempt.rank(), results.rank);
    assert_eq!(*attempt.statistics(), results.statistics);
    assert_eq!(*attempt.maximum_statistics(), results.maximum_statistics);

    let mods = attempt.mods().clone();
    let replay = replay_of_play(
        frames,
        &PlayScore {
            mods: &mods,
            statistics: attempt.statistics(),
            maximum_statistics: attempt.maximum_statistics(),
            total_score: attempt.score(),
            total_score_without_mods: attempt.score_without_mods(),
            rank: attempt.rank(),
            life_bar: None,
        },
        &ReplayInfo {
            beatmap_hash: String::new(),
            beatmap_format_version: map.format_version,
            player_name: String::new(),
            date_ticks: 0,
            client_version: String::new(),
        },
    );
    let input = ReplayInput::from_replay(&replay, map.format_version);
    let mut sim = Simulator::new(&map, input, OsuRules::new(&map, &mods))
        .with_health(
            slam_osu::HealthProcessor::for_play(&map, &mods),
            mods.clone(),
        )
        .with_scoring(ScoreProcessor::for_play(&map, &mods));
    sim.run();

    let judged = |log: &[slam_osu::judgement::Judgement]| -> Vec<(u32, HitResult)> {
        log.iter().map(|j| (j.object.index, j.result)).collect()
    };
    assert_eq!(judged(sim.log().events()), judged(session.log().events()));
    let score = sim.score().unwrap();
    assert_eq!(*score.statistics(), results.statistics);
    assert_eq!(score.total_score(), results.score);
}

#[test]
fn the_fail_menu_saves_the_failed_replay_once() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_until(10_000, |s| s.state == PlayState::Failed);
    assert!(
        d.session.take_finished_attempt().is_none(),
        "a fail is saved only by the button"
    );
    assert_eq!(d.snapshot.menu.replay_save, ReplaySave::Available);
    d.tap(F1);
    assert_eq!(d.snapshot.menu.replay_save, ReplaySave::Saved);
    assert_eq!(d.state(), PlayState::Failed);
    assert!(d.snapshot.menu.visible, "the menu stays");
    let attempt = d.session.take_finished_attempt().expect("saved");
    assert_eq!(attempt.rank(), slam_osu::scoring::ScoreRank::F);
    assert!(!attempt.frames().expect("the play recorded").is_empty());
    d.tap(F1);
    assert!(d.session.take_finished_attempt().is_none(), "saved once");

    // A retry starts over: its fail can be saved again.
    d.tap(DOWN);
    d.tap(ENTER);
    assert_eq!(d.state(), PlayState::Playing);
    assert!(d.session.take_finished_attempt().is_none());
    d.run_until(10_000, |s| s.state == PlayState::Failed);
    assert_eq!(d.snapshot.menu.replay_save, ReplaySave::Available);
    d.tap(F1);
    assert!(d.session.take_finished_attempt().is_some());
}

/// Stable's fail menu has no save button (ADR-0310): a click where lazer's footer was
/// saves nothing, F1 still saves.
#[test]
fn stables_fail_menu_saves_only_with_f1() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_until(10_000, |s| s.state == PlayState::Failed);
    let [width, height] = layout().window_size();
    let over = press(
        d.now,
        InputKind::MouseMove {
            x: width / 2.0,
            y: height - 10.0,
        },
    );
    d.tick(&[over]);
    let left = |d: &Driver, down| {
        press(
            d.now,
            InputKind::MouseButton {
                button: MouseButton::Left,
                down,
            },
        )
    };
    let (down, up) = (left(&d, true), left(&d, false));
    d.tick(&[down, up]);
    assert_eq!(d.state(), PlayState::Failed);
    assert_eq!(d.snapshot.menu.replay_save, ReplaySave::Available);
    assert!(d.session.take_finished_attempt().is_none());
    d.tap(F1);
    assert_eq!(d.snapshot.menu.replay_save, ReplaySave::Saved);
    assert!(d.session.take_finished_attempt().is_some());
}

#[test]
fn the_failed_replay_records_through_the_fail_animation() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_until(10_000, |s| s.state == PlayState::Failing);
    let failed_at = d.snapshot.time;
    d.run_until(3_000, |s| s.state == PlayState::Failed);
    d.tap(F1);
    let attempt = d.session.take_finished_attempt().expect("saved");
    let last = attempt.frames().unwrap().last().unwrap().time;
    assert!(last > failed_at, "{last} after the fail at {failed_at}");
    assert!(last <= d.snapshot.time);
}

#[test]
fn a_fail_cut_short_by_back_can_be_saved() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_until(10_000, |s| s.state == PlayState::Failing);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Failed);
    d.tap(F1);
    assert_eq!(d.snapshot.menu.replay_save, ReplaySave::Saved);
    assert!(d.session.take_finished_attempt().is_some());
}

#[test]
fn quitting_or_pausing_saves_no_failed_replay() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.run_to(500.0);
    d.tap(ESCAPE);
    d.tap(F1);
    assert_eq!(
        d.state(),
        PlayState::Paused,
        "the pause menu has no save button"
    );
    assert!(d.snapshot.menu.visible);
    assert!(d.session.take_finished_attempt().is_none());

    let mut d = Driver::new(&map, ModSet::default());
    d.run_until(10_000, |s| s.state == PlayState::Failed);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Exited);
    d.tap(F1);
    assert!(d.session.take_finished_attempt().is_none());
}

#[test]
fn saving_the_failed_replay_does_not_allocate() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_until(10_000, |s| s.state == PlayState::Failed);
    let attempt = assert_no_alloc(|| {
        d.tap(F1);
        d.session.take_finished_attempt()
    });
    assert!(attempt.is_some());
}

#[test]
fn a_failed_play_replays_to_the_same_fail() {
    use slam_osu::replay::{PlayScore, ReplayInfo, ReplayInput, Simulator, replay_of_play};

    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_until(10_000, |s| s.state == PlayState::Failed);
    d.tap(F1);
    let attempt = d.session.take_finished_attempt().expect("saved");
    let frames = attempt.frames().expect("the play recorded");
    let mods = attempt.mods().clone();
    let replay = replay_of_play(
        frames,
        &PlayScore {
            mods: &mods,
            statistics: attempt.statistics(),
            maximum_statistics: attempt.maximum_statistics(),
            total_score: attempt.score(),
            total_score_without_mods: attempt.score_without_mods(),
            rank: attempt.rank(),
            life_bar: None,
        },
        &ReplayInfo {
            beatmap_hash: String::new(),
            beatmap_format_version: map.format_version,
            player_name: String::new(),
            date_ticks: 0,
            client_version: String::new(),
        },
    );
    let input = ReplayInput::from_replay(&replay, map.format_version);
    let mut sim = Simulator::new(&map, input, OsuRules::new(&map, &mods))
        .with_health(
            slam_osu::HealthProcessor::for_play(&map, &mods),
            mods.clone(),
        )
        .with_scoring(ScoreProcessor::for_play(&map, &mods));
    sim.run();

    // The simulation stops at the fail; the play judged on through the fail animation.
    let judged = |log: &[slam_osu::judgement::Judgement]| -> Vec<(u32, HitResult)> {
        log.iter().map(|j| (j.object.index, j.result)).collect()
    };
    let played = judged(d.session.log().events());
    let replayed = judged(sim.log().events());
    assert!(sim.health().unwrap().has_failed());
    assert!(!replayed.is_empty());
    assert_eq!(played[..replayed.len()], replayed[..]);
}

#[test]
fn the_passed_attempt_is_taken_once() {
    let map = beatmap();
    let mut d = passed(&map);
    assert!(d.session.take_finished_attempt().is_some());
    assert!(d.session.take_finished_attempt().is_none());
    d.run_until(2_000, |s| s.state == PlayState::Results);
    assert!(d.session.take_finished_attempt().is_none());
}

#[test]
fn passing_and_taking_the_attempt_do_not_allocate() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    let attempt = assert_no_alloc(|| {
        d.run_until(12_000, |s| s.state == PlayState::Passed);
        d.session.take_finished_attempt()
    });
    assert!(attempt.is_some());

    // Attempts nobody takes: passing again keeps the older one as its spare, freeing nothing.
    d.hold(None, GRAVE, 200);
    d.run_until(12_000, |s| s.state == PlayState::Passed);
    d.hold(None, GRAVE, 200);
    assert_eq!(d.state(), PlayState::Playing);
    assert_no_alloc(|| d.run_until(12_000, |s| s.state == PlayState::Passed));
    let attempt = d.session.take_finished_attempt().unwrap();
    assert!(!attempt.frames().unwrap().is_empty());
}

#[test]
fn a_long_miss_list_keeps_only_the_first_hundred_details_without_allocating() {
    use std::fmt::Write as _;
    let mut text = String::from("osu file format v14\n[General]\nMode: 0\n[HitObjects]\n");
    for i in 0..110 {
        writeln!(text, "256,192,{},1,0", 1000 + i * 20).unwrap();
    }
    let map = Beatmap::decode(text.as_bytes()).unwrap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    let attempt = assert_no_alloc(|| {
        d.run_until(12_000, |s| s.state == PlayState::Passed);
        d.session.take_finished_attempt().unwrap()
    });
    assert_eq!(attempt.statistics().count(HitResult::Miss), 110);
    assert_eq!(attempt.misses().len(), slam_play::MAX_MISSES);
    assert_eq!(attempt.misses().last().unwrap().object.index, 99);
    // The final misses still appear on the graph after the detailed list is full.
    assert_ne!(attempt.miss_progress()[1] & (1 << (100 - 64)), 0);
}

#[test]
fn quitting_after_passing_keeps_the_attempt() {
    let map = beatmap();
    let mut d = passed(&map);
    d.tap(ESCAPE);
    assert!(d.session.take_finished_attempt().is_some());
}

#[test]
fn a_play_that_did_not_pass_has_no_attempt() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_until(12_000, |s| s.state == PlayState::Failed);
    assert!(d.session.take_finished_attempt().is_none());
    d.hold(None, GRAVE, 200);
    assert_eq!(d.state(), PlayState::Playing);
    assert!(d.session.take_finished_attempt().is_none());
}

#[test]
fn a_quick_retry_before_the_results_keeps_the_passed_attempt() {
    let map = beatmap();
    let mut d = passed(&map);
    let results = d.session.results().unwrap();
    d.hold(None, GRAVE, 200);
    assert_eq!(d.state(), PlayState::Playing);
    let attempt = d
        .session
        .take_finished_attempt()
        .expect("kept through the restart");
    assert!(!attempt.frames().unwrap().is_empty());
    assert_eq!(*attempt.statistics(), results.statistics);
    assert!(d.session.take_finished_attempt().is_none());
}

#[test]
fn a_restart_records_anew() {
    let map = beatmap();
    let mut d = passed(&map);
    let first = d.session.take_finished_attempt().unwrap();
    let first = first.frames().unwrap();
    assert!(!first.is_empty());
    d.hold(None, GRAVE, 200);
    assert_eq!(d.state(), PlayState::Playing);
    assert!(d.session.take_finished_attempt().is_none());
    // The same play without input records the same frames, from the start again.
    d.run_until(12_000, |s| s.state == PlayState::Passed);
    let second = d.session.take_finished_attempt().unwrap();
    let second = second.frames().unwrap();
    assert!(
        (second[0].time - first[0].time).abs() < 2.0,
        "{}",
        second[0].time
    );
    assert!(second.len().abs_diff(first.len()) <= 2);
}

#[test]
fn a_modifier_released_over_the_settings_panel_is_not_held_after() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_to(1500.0);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
    // Ctrl+O: Ctrl reaches the play, then the panel opens and takes the rest (#324).
    let ctrl = d.key(LCTRL, true);
    d.tick(&[ctrl]);
    let released = d.key(LCTRL, false);
    d.session.follow_covered(&[released]);
    d.run(1);
    // The panel closed: Escape continues, as no modifier is held (the cursor never moved,
    // so no click is waited for).
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Playing);
}

#[test]
fn input_followed_under_the_settings_panel_resumes_nothing() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    let moved = d.mouse(Vec2::new(200.0, 200.0));
    d.tick(&[moved]);
    d.run_to(1500.0);
    d.tap(ESCAPE);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Resuming);
    let at = d.snapshot.resume_target;
    let on = d.mouse(at);
    let (down, up) = (d.key(Z, true), d.key(Z, false));
    d.session.follow_covered(&[on, down, up]);
    d.run(1);
    assert_eq!(d.state(), PlayState::Resuming);
}

#[test]
fn a_tap_key_released_over_the_settings_panel_is_released_after() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_to(1500.0);
    let z = d.key(Z, true);
    d.tick(&[z]);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
    let released = d.key(Z, false);
    d.session.follow_covered(&[released]);
    d.run(1);
    // The cursor never moved: Escape continues at once, without Z.
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Playing);
    d.run(1);
    assert!(!d.session.input().held().contains(Actions::LEFT));
}

#[test]
fn the_pause_menu_clicks_where_the_pointer_went_over_the_settings_panel() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_to(1500.0);
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Paused);
    // Over quit when the panel opens, over continue when it closes.
    let quit = d.menu_mouse(MenuKind::Pause, 2);
    d.tick(&[quit]);
    let continue_ = d.menu_mouse(MenuKind::Pause, 0);
    d.session.follow_covered(&[continue_]);
    d.run(1);
    let click = [
        press(
            d.now,
            InputKind::MouseButton {
                button: MouseButton::Left,
                down: true,
            },
        ),
        press(
            d.now,
            InputKind::MouseButton {
                button: MouseButton::Left,
                down: false,
            },
        ),
    ];
    d.tick(&click);
    // Continue, not quit; gameplay's cursor never moved, so no resume click is waited for.
    assert_eq!(d.state(), PlayState::Playing);
}

#[test]
fn overlay_keys_count_while_playing_and_start_over_on_a_retry() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.tap(Z);
    // K1 and lazer's B1.
    assert_eq!(d.snapshot.keys.presses, [1, 0, 0, 0, 1, 0, 0]);
    assert_eq!(d.snapshot.keys.counts, [1, 0, 0, 0, 1, 0, 0]);
    let pressed = d.key(Z, true);
    d.tick(&[pressed]);
    assert_eq!(
        d.snapshot.keys.held,
        [true, false, false, false, true, false, false]
    );
    let released = d.key(Z, false);
    d.tick(&[released]);
    assert_eq!(d.snapshot.keys.counts, [2, 0, 0, 0, 2, 0, 0]);
    // Each press is one click, although the overlay counts it by key and by action.
    assert_eq!(d.snapshot.hud.clicks_per_second, 2);
    d.hold(None, GRAVE, 300);
    assert_eq!(d.snapshot.restarts, 1);
    assert_eq!(d.snapshot.hud.clicks_per_second, 0);
    assert_eq!(
        d.snapshot.keys,
        slam_play::key_overlay::KeyValues::default()
    );
}

#[test]
fn the_countdown_shows_and_sounds_each_step_once() {
    let mut map = beatmap();
    map.countdown = 1;
    // Room for the countdown before the first object.
    map.audio_lead_in = 10_000.0;
    let track = Track::default();
    let mods = mods(vec![slam_osu::mods::Mod::NoFail]);
    let (hitsounds, _) = hitsounds(&map, &[]);
    let sample = || {
        Some(Arc::new(
            Sample::from_interleaved(vec![0.1; 2 * 10], RATE, 2).unwrap(),
        ))
    };
    let service = slam_play::gameplay_sounds::ServiceSamples {
        countdown: std::array::from_fn(|_| sample()),
        section_pass: None,
        section_fail: None,
    };
    let session = PlaySession::new(
        &map,
        &mods,
        RulesProfile::Lazer,
        &track,
        LiveInput::new(Bindings::default(), layout()),
        GameplaySounds::new(&map, hitsounds, SoundSettings::for_mods(&mods))
            .with_service_sounds(service),
        Offsets::default(),
    );
    let first = map.hit_objects[0].start_time;
    let end = end_ns(&map, session.start_time());
    let mut steps_seen = [false; slam_play::service::COUNTDOWN_STEPS];
    let (_, _, sink) = run_with(&map, session, track, MS, end, |snapshot| {
        if let Some(countdown) = snapshot.service.countdown
            && let Some((step, _)) = countdown.step_at(snapshot.time)
        {
            steps_seen[step] = true;
            assert!(snapshot.time < first);
        }
    });
    assert_eq!(steps_seen, [true; slam_play::service::COUNTDOWN_STEPS]);
    // The beatmap has no break: the effects are the five steps.
    assert_eq!(sink.effects, 5);
}

/// A session of `map` with the stable layout's skip button and no `play-skip`: at 640×480 a
/// plain button of 112.5×30 in the bottom right corner (ADR-0141).
fn skip_button_session(map: &Beatmap, track: &Track) -> PlaySession {
    let layout = slam_ui::hud_layout::Builtin::Stable.layout().gameplay;
    let element = layout
        .iter()
        .find(|e| e.component == slam_ui::hud_layout::ComponentKind::SkipButton);
    let mut session = session(map, track);
    session.set_skip_button(element, None);
    session
}

fn pointer_at(time_ns: u64, x: f32, y: f32) -> InputEvent {
    press(time_ns, InputKind::MouseMove { x, y })
}

/// Whether `press` after moving the pointer to (`x`, `y`) skips the intro of a late map.
fn skips_with(x: f32, y: f32, press_kind: InputKind) -> bool {
    let map = delayed(29000.0);
    let track = Track::default();
    let session = skip_button_session(&map, &track);
    let events = [
        pointer_at(T0 + 90 * MS, x, y),
        press(T0 + 100 * MS, press_kind),
    ];
    let (_, track, _) = run_presses_with(session, track, &events, T0 + 200 * MS);
    track.commands.last() == Some(&Command::Seek(27000 * 48))
}

fn mouse(button: MouseButton) -> InputKind {
    InputKind::MouseButton { button, down: true }
}

fn key(scancode: u16) -> InputKind {
    InputKind::Key {
        scancode,
        down: true,
    }
}

#[test]
fn a_click_on_the_skip_button_skips() {
    assert!(skips_with(600.0, 470.0, mouse(MouseButton::Left)));
    assert!(skips_with(528.0, 451.0, mouse(MouseButton::Right)));
    // Beside the button nothing happens.
    assert!(!skips_with(520.0, 470.0, mouse(MouseButton::Left)));
    assert!(!skips_with(600.0, 440.0, mouse(MouseButton::Left)));
}

#[test]
fn slam_skip_pill_and_wings_take_clicks_without_a_layout_element() {
    let [left, top, right, bottom] = slam_play::skip::slam_area(640.0, 480.0);
    let y = (top + bottom) * 0.5;
    for (x, y, expected) in [
        ((left + right) * 0.5, y, true),
        (left + 1.0, y, true),
        (right - 1.0, y, true),
        (left - 1.0, y, false),
        ((left + right) * 0.5, top - 1.0, false),
        (600.0, 470.0, false),
    ] {
        let map = delayed(29000.0);
        let track = Track::default();
        let mut session = skip_button_session(&map, &track);
        session.set_skip_button(None, None);
        session.set_skip_style(slam_play::skip::SkipStyle::Slam);
        let events = [
            pointer_at(T0 + 90 * MS, x, y),
            press(T0 + 100 * MS, mouse(MouseButton::Left)),
        ];
        let (_, track, _) = run_presses_with(session, track, &events, T0 + 200 * MS);
        assert_eq!(
            track.commands.last() == Some(&Command::Seek(27000 * 48)),
            expected,
            "{x}, {y}"
        );
    }
}

#[test]
fn gameplay_keys_press_the_skip_button() {
    // Z and X are the gameplay buttons by default; C (smoke) and A are not.
    assert!(skips_with(600.0, 470.0, key(29)));
    assert!(skips_with(600.0, 470.0, key(27)));
    assert!(!skips_with(600.0, 470.0, key(6)));
    assert!(!skips_with(600.0, 470.0, key(4)));
    // Off the button a gameplay key does not skip.
    assert!(!skips_with(100.0, 100.0, key(29)));
}

#[test]
fn without_the_button_only_the_skip_keys_skip() {
    let map = delayed(29000.0);
    let events = [
        pointer_at(T0 + 90 * MS, 600.0, 470.0),
        press(T0 + 100 * MS, mouse(MouseButton::Left)),
    ];
    let (_, track) = run_presses(&map, &events, T0 + 200 * MS);
    assert_ne!(track.commands.last(), Some(&Command::Seek(27000 * 48)));
}

#[test]
fn the_skip_button_takes_the_pointer_from_before_the_play() {
    let map = delayed(29000.0);
    let track = Track::default();
    let mut session = skip_button_session(&map, &track);
    session.set_pointer(Vec2::new(600.0, 470.0));
    let events = [press(T0 + 100 * MS, mouse(MouseButton::Left))];
    let (_, track, _) = run_presses_with(session, track, &events, T0 + 200 * MS);
    assert_eq!(track.commands.last(), Some(&Command::Seek(27000 * 48)));
}

#[test]
fn the_skip_button_clicks_with_gameplay_mouse_buttons_off() {
    let map = delayed(29000.0);
    let track = Track::default();
    let layout = slam_ui::hud_layout::Builtin::Stable.layout().gameplay;
    let element = layout
        .iter()
        .find(|e| e.component == slam_ui::hud_layout::ComponentKind::SkipButton);
    let mut input = LiveInput::new(Bindings::default(), common::layout());
    input.set_mouse_buttons_disabled(true);
    let mods = mods(vec![slam_osu::mods::Mod::NoFail]);
    let (sounds, _) = hitsounds(&map, &[]);
    let mut session = PlaySession::new(
        &map,
        &mods,
        RulesProfile::Lazer,
        &track,
        input,
        GameplaySounds::new(&map, sounds, SoundSettings::for_mods(&mods)),
        Offsets::default(),
    );
    session.set_skip_button(element, None);
    let events = [
        pointer_at(T0 + 90 * MS, 600.0, 470.0),
        press(T0 + 100 * MS, mouse(MouseButton::Left)),
    ];
    let (_, track, _) = run_presses_with(session, track, &events, T0 + 200 * MS);
    assert_eq!(track.commands.last(), Some(&Command::Seek(27000 * 48)));
}

#[test]
fn a_hidden_skip_button_does_not_click() {
    let map = delayed(29000.0);
    let track = Track::default();
    let layout = slam_ui::hud_layout::Builtin::Stable.layout().gameplay;
    let mut element = layout
        .into_iter()
        .find(|e| e.component == slam_ui::hud_layout::ComponentKind::SkipButton)
        .unwrap();
    element.visible = false;
    let mut session = session(&map, &track);
    session.set_skip_button(Some(&element), None);
    let events = [
        pointer_at(T0 + 90 * MS, 600.0, 470.0),
        press(T0 + 100 * MS, mouse(MouseButton::Left)),
    ];
    let (_, track, _) = run_presses_with(session, track, &events, T0 + 200 * MS);
    assert_ne!(track.commands.last(), Some(&Command::Seek(27000 * 48)));
}

#[test]
fn the_skip_button_does_not_click_after_the_skip_period() {
    // Gameplay starts at 28 s: the skip period ends at 27 s, 27 s after `T0`.
    let map = delayed(29000.0);
    let track = Track::default();
    let session = skip_button_session(&map, &track);
    let at = T0 + 27_500 * MS;
    let events = [
        pointer_at(at - 10 * MS, 600.0, 470.0),
        press(at, mouse(MouseButton::Left)),
    ];
    let (ticks, track, _) = run_presses_with(session, track, &events, at + 100 * MS);
    assert!(ticks.iter().all(|&(time, _)| time < 27_700.0));
    assert!(
        !track
            .commands
            .iter()
            .any(|c| matches!(c, Command::Seek(f) if *f > 0))
    );
}

/// Autoplay plays without the player: the frames press every object perfectly, with ticks
/// slower than the frames too (ADR-0153).
#[test]
fn autoplay_plays_the_map_perfectly_without_input() {
    use slam_osu::judgement::HitResult;
    let map = beatmap();
    for step_ns in [MS, 7 * MS, 20 * MS] {
        let track = Track::default();
        let session = session_with_mods(
            &map,
            &track,
            Offsets::default(),
            mods(vec![slam_osu::mods::Mod::Autoplay]),
        );
        let end = end_ns(&map, session.start_time());
        let mut cursors = Vec::new();
        let (mut held, mut keys) = (false, Default::default());
        let (session, _, _) = run_events(&[], session, track, step_ns, end, |s| {
            cursors.push(s.cursor);
            held |= s.keys.held[0];
            keys = s.keys;
        });
        // The key overlay shows its presses, as lazer's.
        assert!(held);
        assert!(keys.counts[0] > 0 && keys.counts[0] == keys.counts[4]);
        let log = session.log().events();
        assert!(!log.is_empty());
        let short: Vec<_> = log
            .iter()
            .filter(|j| !j.max_result.is_bonus() && j.result != j.max_result)
            .map(|j| (j.time, j.result))
            .collect();
        assert_eq!(short, [], "{step_ns} ns ticks");
        assert!(log.iter().all(|j| j.result != HitResult::Miss));
        // The game moved the cursor.
        assert!(cursors.windows(2).any(|w| w[0] != w[1]));
    }
}

#[test]
fn a_perfect_play_in_the_stable_profile_gets_full_accuracy_and_score() {
    // Scoring knows the profile's sliders and spinners, as the rules do: a perfect play on a
    // map with sliders and a spinner reaches the maximum.
    let map = beatmap();
    let autoplay = mods(vec![slam_osu::mods::Mod::Autoplay]);
    let mut scores = Vec::new();
    for profile in RulesProfile::ALL {
        let track = Track::default();
        let session =
            session_with_profile(&map, &track, Offsets::default(), autoplay.clone(), profile);
        let end = end_ns(&map, session.start_time());
        let (session, _, _) = run_events(&[], session, track, MS, end, |_| {});
        let score = session.score();
        assert_eq!(score.accuracy(), 1.0, "{profile:?}");
        assert_eq!(score.rank(&autoplay), slam_osu::scoring::ScoreRank::X);
        scores.push(score.total_score_without_mods());
    }
    // Full score in both profiles, plus the spinner's bonus, which differs: the stable
    // profile's spinner has stable's ticks.
    assert!(scores.iter().all(|&s| s > 1_000_000), "{scores:?}");
}

/// The default binding of the smoke key, pressed or released at `time_ns`.
fn smoke_key(time_ns: u64, down: bool) -> InputEvent {
    let scancode = Bindings::default()
        .as_slice()
        .iter()
        .find_map(|b| match b.input {
            slam_play::input::Input::Key(scancode) if b.action == Actions::SMOKE => Some(scancode),
            _ => None,
        })
        .unwrap();
    InputEvent {
        time_ns,
        kind: InputKind::Key { scancode, down },
    }
}

/// Smoke under Autopilot follows the cursor Autopilot moves: each press and release is
/// placed on the path the snapshot carries, where it had got to by the event's tick
/// (ADR-0159).
#[test]
fn smoke_events_are_placed_on_the_path_the_snapshot_carries() {
    let map = beatmap();
    let track = Track::default();
    let session = session_with_mods(
        &map,
        &track,
        Offsets::default(),
        mods(vec![
            slam_osu::mods::Mod::Autopilot,
            slam_osu::mods::Mod::NoFail,
        ]),
    );
    let end = end_ns(&map, session.start_time());
    let span = end - T0;
    let keys = [
        smoke_key(T0 + span / 4, true),
        smoke_key(T0 + span / 2, false),
        smoke_key(T0 + span * 5 / 8, true),
        smoke_key(T0 + span * 3 / 4, false),
    ];
    let mut seen = 0;
    let mut placed = 0;
    let mut ripples = 0;
    run_events(&keys, session, track, MS, end, |s| {
        for event in s.smoke.since(seen) {
            assert_eq!(event.path_end, s.cursor_path.written());
            placed += 1;
        }
        seen = s.smoke.written();
        ripples = s.ripples.written();
    });
    assert_eq!(placed, 4);
    // Smoke presses ripple too.
    assert_eq!(ripples, 2);
}

/// Autopilot moves the cursor; without presses nothing is hit.
#[test]
fn autopilot_moves_the_cursor_but_leaves_the_presses_to_the_player() {
    let map = beatmap();
    let track = Track::default();
    let session = session_with_mods(
        &map,
        &track,
        Offsets::default(),
        mods(vec![
            slam_osu::mods::Mod::Autopilot,
            slam_osu::mods::Mod::NoFail,
        ]),
    );
    let end = end_ns(&map, session.start_time());
    let first = map.hit_objects[0].stacked_position();
    let mut near_first = false;
    let mut live = false;
    let (session, _, _) = run_events(&[], session, track, MS, end, |s| {
        near_first |= s.cursor.distance(first) < 1.0;
        live |= s.cursor_live;
    });
    assert!(near_first, "the cursor never reached the first object");
    // The mod moves it: frames draw it where the tick put it, not at the pointer.
    assert!(!live);
    assert!(session.log().events().iter().all(|j| !j.result.is_hit()));
}

/// Relax presses for the player, who only moves the cursor over the objects; the player's
/// own presses do not count (ADR-0153).
#[test]
fn relax_presses_while_the_player_moves() {
    let map = beatmap();
    let track = Track::default();
    let session = session_with_mods(
        &map,
        &track,
        Offsets::default(),
        mods(vec![slam_osu::mods::Mod::Relax]),
    );
    let start_time = session.start_time();
    let end = end_ns(&map, start_time);
    // A player who moves along the objects (the Autoplay frames' cursor), never pressing.
    let layout = common::layout();
    let moves: Vec<InputEvent> = slam_osu::auto::generate(&map, &ModSet::default())
        .into_iter()
        .filter(|f| f.time >= start_time)
        .map(|f| {
            let window = layout.to_window(f.position);
            InputEvent {
                time_ns: T0 + ((f.time - start_time) * MS as f64) as u64,
                kind: InputKind::MouseMove {
                    x: window.x,
                    y: window.y,
                },
            }
        })
        .collect();
    // The player moves the cursor: frames draw it at the pointer while playing (ADR-0162).
    let mut live_while_playing = true;
    let (session, _, _) = run_events(&moves, session, track, MS, end, |s| {
        if s.state == PlayState::Playing {
            live_while_playing &= s.cursor_live;
        }
    });
    assert!(live_while_playing);
    let log = session.log().events();
    assert!(!log.is_empty());
    let missed: Vec<_> = log
        .iter()
        .filter(|j| !j.max_result.is_bonus() && j.result.is_miss())
        .map(|j| (j.time, j.result))
        .collect();
    assert_eq!(missed, []);
    // Without the cursor on the objects, Relax presses nothing that hits.
    let track = Track::default();
    let session = session_with_mods(
        &map,
        &track,
        Offsets::default(),
        mods(vec![
            slam_osu::mods::Mod::Relax,
            slam_osu::mods::Mod::NoFail,
        ]),
    );
    let (session, _, _) = run_events(&[], session, track, MS, end, |_| {});
    assert!(session.log().events().iter().all(|j| !j.result.is_hit()));
}

/// A restart is marked for its black cover while the animation is on, and not when it is off
/// (ADR-0164).
#[test]
fn a_restart_marks_its_cover_only_with_the_animation_on() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.run_to(2500.0);
    assert_eq!(d.snapshot.restart_ns, None);
    assert!(d.snapshot.restart_animation);
    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.restarts, 1);
    let at = d.snapshot.restart_ns.expect("the restart is marked");
    // Right after the restart the play is covered in black.
    assert_eq!(slam_play::restart::cover_alpha(&d.snapshot, at), 1.0);

    d.session.set_restart_animation(false);
    d.run(1);
    assert_eq!(d.snapshot.restart_ns, None);
    assert!(!d.snapshot.restart_animation);
    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.restarts, 2);
    assert_eq!(d.snapshot.restart_ns, None);
    assert_eq!(slam_play::restart::cover_alpha(&d.snapshot, at), 0.0);
}

/// A calculator that keeps what it is told.
#[derive(Debug, Default, Clone)]
struct Told(std::sync::Arc<std::sync::Mutex<Vec<(u32, u32, u32)>>>);

impl slam_play::LivePp for Told {
    fn judged(&mut self, attempt: u32, object: u32, statistics: &slam_osu::judgement::Statistics) {
        let judged = statistics.count(HitResult::Great) + statistics.count(HitResult::Miss);
        self.0.lock().unwrap().push((attempt, object, judged));
    }

    fn shown(&self, attempt: u32) -> Option<u32> {
        (attempt == 0).then_some(77)
    }
}

#[test]
fn the_pp_calculator_hears_every_judgement_and_the_hud_shows_its_answer() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    let told = Told::default();
    d.session.set_live_pp(Some(Box::new(told.clone())));
    assert!(d.session.has_live_pp());
    d.run_to(2500.0);
    assert_eq!(d.snapshot.hud.pp, Some(77));
    let heard = told.0.lock().unwrap().clone();
    assert!(!heard.is_empty());
    // Forward through the beatmap, all of the first attempt.
    assert!(
        heard
            .windows(2)
            .all(|w| w[0].1 <= w[1].1 && w[0].2 <= w[1].2)
    );
    assert!(heard.iter().all(|h| h.0 == 0));
    // One that comes later starts from what is judged already.
    let late = Told::default();
    d.session.set_live_pp(Some(Box::new(late.clone())));
    assert_eq!(late.0.lock().unwrap().last(), heard.last());
    // A new attempt has no answer yet.
    d.hold(None, GRAVE, 300);
    assert_eq!(d.snapshot.restarts, 1);
    assert_eq!(d.snapshot.hud.pp, None);
}

/// The last volume the track was given.
fn last_volume(track: &Track) -> Option<f32> {
    track.adjustments.iter().rev().find_map(|a| match a {
        TrackAdjustment::Volume(v) => Some(*v),
        _ => None,
    })
}

#[test]
fn muted_fades_the_track_and_hit_sounds_as_the_combo_builds() {
    let map = beatmap();
    let muted = slam_osu::mods::Mod::Muted(slam_osu::mods::MutedSettings {
        mute_combo_count: 1,
        ..Default::default()
    });
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail, muted]));
    // Before any combo the track rises from half volume to full.
    d.run_to(900.0);
    assert_eq!(last_volume(&d.track), Some(1.0));
    let aim = d.mouse(Vec2::new(100.0, 100.0));
    d.tick(&[aim]);
    d.run_to(1000.0);
    d.tap(Z);
    assert_eq!(d.session.score().statistics().combo, 1);
    // The circle's hit sound plays at the volume of the moment.
    assert!(d.sink.last_gain > 0.5, "{}", d.sink.last_gain);
    // A combo of 1 is the final volume: the track fades out along OutQuint in 500 ms, past
    // 0.97 of the way in half of it.
    d.run_to(1250.0);
    let volume = last_volume(&d.track).unwrap();
    assert!(volume < 0.05, "{volume}");
    // Hit sounds fade with it.
    d.run_to(1300.0);
    let aim = d.mouse(Vec2::new(120.0, 120.0));
    d.tick(&[aim]);
    d.tap(Z);
    assert!(d.sink.last_gain < 0.05, "{}", d.sink.last_gain);
    d.run_to(1500.0);
    assert_eq!(last_volume(&d.track), Some(0.0));
}

#[test]
fn bubbles_hide_the_popups_and_leave_a_bubble_for_each_judgement() {
    let map = beatmap();
    let mut d = Driver::new(
        &map,
        mods(vec![
            slam_osu::mods::Mod::NoFail,
            slam_osu::mods::Mod::Bubbles,
        ]),
    );
    d.run_to(990.0);
    let aim = d.mouse(Vec2::new(100.0, 100.0));
    d.tick(&[aim]);
    d.run_to(1000.0);
    d.tap(Z);
    d.run_to(2000.0);
    assert_eq!(d.snapshot.judgements.written(), 0);
    let bubbles: Vec<_> = d.snapshot.bubbles.since(0).copied().collect();
    // The circle's hit first, where it stands; the slider's parts after it.
    let first = bubbles.first().expect("a bubble");
    assert_eq!((first.object, first.hit, first.max_size), (0, true, 1.25));
    assert_eq!(first.position, Vec2::new(100.0, 100.0));
    assert!(bubbles.len() > 1);
}

// Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModTimeRamp.cs (ApplyToRate, Update)
#[test]
fn wind_up_raises_the_tempo_in_steps_to_its_final_rate_at_three_quarters() {
    let map = beatmap();
    let wind_up = slam_osu::mods::Mod::WindUp(slam_osu::mods::TimeRampSettings {
        adjust_pitch: false,
        ..slam_osu::mods::TimeRampSettings::new(slam_osu::mods::RampKind::Up)
    });
    let mods = mods(vec![slam_osu::mods::Mod::NoFail, wind_up]);
    let ramp = match mods.varying_speed() {
        Some(slam_osu::mods::Mod::WindUp(r)) => slam_osu::mods::TimeRamp::new(r, &map),
        _ => unreachable!(),
    };
    let mut d = Driver::new(&map, mods);
    // Before the first object the speed is the initial one.
    d.run_to(900.0);
    assert_eq!(d.track.rates, [1.0]);
    d.run_to(ramp.final_rate_time + 100.0);
    let rates = &d.track.rates;
    assert_eq!(rates.last(), Some(&1.5), "{rates:?}");
    // In steps of 0.01 (or more between two updates), always up.
    for pair in rates.windows(2) {
        let step = pair[1] - pair[0];
        assert!(step > 0.0099, "{rates:?}");
    }
    assert!(rates.len() > 25, "{rates:?}");
    // The clock follows: game time runs half as fast again as the output at the end.
    let (time, now) = (d.snapshot.time, d.now);
    d.run(100);
    let game_ms = d.snapshot.time - time;
    let real_ms = (d.now - now) as f64 / MS as f64;
    assert!(
        (game_ms / real_ms - 1.5).abs() < 0.02,
        "{game_ms} in {real_ms}"
    );
}

#[test]
fn wind_down_with_its_pitch_slows_the_track_frequency_and_a_restart_brings_it_back() {
    let map = beatmap();
    let mods = mods(vec![
        slam_osu::mods::Mod::NoFail,
        slam_osu::mods::Mod::from_acronym("WD"),
    ]);
    let mut d = Driver::new(&map, mods);
    d.run_to(6_500.0);
    // The tempo stays; the frequency falls to the final rate.
    assert!(
        d.track.rates.iter().all(|&r| r == 1.0),
        "{:?}",
        d.track.rates
    );
    let last_frequency = d.track.adjustments.iter().rev().find_map(|a| match a {
        TrackAdjustment::Frequency { frequency, .. } => Some(*frequency),
        _ => None,
    });
    assert_eq!(last_frequency, Some(0.75));
    d.hold(None, GRAVE, 200);
    assert_eq!(d.snapshot.restarts, 1);
    d.run(5);
    let last_frequency = d.track.adjustments.iter().rev().find_map(|a| match a {
        TrackAdjustment::Frequency { frequency, .. } => Some(*frequency),
        _ => None,
    });
    assert_eq!(last_frequency, Some(1.0));
}

// Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModAdaptiveSpeed.cs (rate_change_on_miss)
#[test]
fn adaptive_speed_slows_down_as_objects_are_missed() {
    let map = beatmap();
    let mods = mods(vec![
        slam_osu::mods::Mod::NoFail,
        slam_osu::mods::Mod::from_acronym("AS"),
    ]);
    let mut d = Driver::new(&map, mods);
    d.run_to(6_600.0);
    let frequencies: Vec<f64> = d
        .track
        .adjustments
        .iter()
        .filter_map(|a| match a {
            TrackAdjustment::Frequency { frequency, .. } => Some(*frequency),
            _ => None,
        })
        .collect();
    // Five objects are missed after the first: each eases the target further down, the more
    // so the more misses in a row.
    let lowest = frequencies.iter().copied().fold(f64::INFINITY, f64::min);
    assert!(lowest < 0.98, "{frequencies:?}");
    // Every miss slows it by the same step, so the speed only falls.
    for pair in frequencies.windows(2).skip(1) {
        assert!(pair[1] <= pair[0] + 1e-9, "{frequencies:?}");
    }
}

// ---- An output lost and found (ADR-0319) ----

#[test]
fn a_lost_output_pauses_the_play_and_another_goes_on_from_there() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.run_to(1500.0);
    d.lose_output();
    d.tick(&[]);
    assert_eq!(d.state(), PlayState::Paused);
    assert!(d.snapshot.menu.visible);
    let lost = d.snapshot.time;
    // The player cannot go on without a clock.
    d.run(400);
    d.tap(ESCAPE);
    d.run(5);
    assert_eq!(d.state(), PlayState::Paused);
    assert_eq!(d.snapshot.time, lost);

    d.find_output();
    d.run(200);
    assert_eq!(
        d.state(),
        PlayState::Paused,
        "the player goes on, not the play"
    );
    assert_eq!(d.snapshot.time, lost);
    // On the new player: the speed, the place, and the menu's loop on the new mixer.
    assert_eq!(d.track.rates, [1.0]);
    let place = (lost * f64::from(RATE) / 1000.0).round() as u64;
    assert_eq!(d.track.commands, [Command::Seek(place)]);
    assert!(!d.track.adjustments.is_empty());
    assert_eq!(d.sink.looping.len(), 1);

    let mut times = vec![lost];
    d.tap(ESCAPE);
    assert_eq!(d.state(), PlayState::Playing);
    for _ in 0..100 {
        d.tick(&[]);
        times.push(d.snapshot.time);
    }
    assert!(times.is_sorted(), "{times:?}");
    assert!((d.snapshot.time - (lost + 100.0)).abs() < 2.0);
    // Judged as a play that never stopped.
    let mut whole = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    whole.run_to(d.snapshot.time);
    let judged = d.session.log().events();
    assert!(!judged.is_empty());
    assert_eq!(judged.len(), whole.session.log().events().len());
    assert_eq!(d.session.clock_errors(), 0);
}

#[test]
fn a_second_loss_pauses_within_the_cooldown() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.run_to(1500.0);
    for _ in 0..2 {
        d.lose_output();
        d.tick(&[]);
        assert_eq!(d.state(), PlayState::Paused);
        d.find_output();
        d.run(10);
        d.tap(ESCAPE);
        d.run(20);
        assert_eq!(d.state(), PlayState::Playing);
    }
}

#[test]
fn an_output_lost_in_the_lead_in_leaves_the_track_waiting_for_its_start() {
    let map = long_lead_in();
    let mut d = Driver::new(&map, ModSet::default());
    d.run(100);
    let before = d.snapshot.time;
    assert!(before < 0.0);
    d.lose_output();
    d.run(10);
    d.find_output();
    d.run(10);
    d.tap(ESCAPE);
    d.run(50);
    assert_eq!(d.state(), PlayState::Playing);
    assert!((d.snapshot.time - (before + 50.0)).abs() < 5.0);
    let start = d.track.commands.last().copied();
    assert!(matches!(start, Some(Command::PlayAt(_))), "{start:?}");
}

#[test]
fn a_seek_the_lost_output_never_played_is_sent_again() {
    let map = delayed(20_000.0);
    let mut d = practising(&map, 1_500.0);
    d.track.seek_delay = 1 << 40;
    d.session.seek_practice(3000.0);
    d.run(3);
    d.lose_output();
    d.run(5);
    d.find_output();
    d.run(5);
    assert!(
        (d.snapshot.time - 3000.0).abs() < 1.0,
        "{}",
        d.snapshot.time
    );
    let place = 3000 * u64::from(RATE) / 1000;
    assert_eq!(d.track.commands.first(), Some(&Command::Seek(place)));
}

#[test]
fn an_output_lost_while_failing_ends_in_the_fail_menu() {
    let map = beatmap();
    let mut d = Driver::new(&map, ModSet::default());
    d.run_until(60_000, |s| s.state == PlayState::Failing);
    d.lose_output();
    d.tick(&[]);
    assert_eq!(d.state(), PlayState::Failed);
    d.find_output();
    d.run(10);
    assert_eq!(d.state(), PlayState::Failed);
    // The fallen track stays down on the new player.
    assert!(d.track.adjustments.contains(&frequency(0.0, 0.0)));
    assert!(!d.track.commands.contains(&Command::Play));
}

#[test]
fn losing_and_finding_an_output_does_not_allocate() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.run_to(1500.0);
    d.lose_output();
    assert_no_alloc(|| d.run(20));
    let mut track = Track::default();
    track.reserve(256);
    assert_no_alloc(|| d.session.change_output(&track, 0.0));
    d.track = track;
    d.lost = None;
    d.stream_ns = d.now;
    assert_no_alloc(|| d.run(20));
    assert_eq!(d.state(), PlayState::Paused);
}

#[test]
fn another_outputs_offset_moves_the_track_and_not_the_play() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.run_to(1500.0);
    d.lose_output();
    d.tick(&[]);
    let lost = d.snapshot.time;
    d.find_output();
    d.session.change_output(&d.track, 100.0);
    d.tick(&[]);
    d.tap(ESCAPE);
    d.run(50);
    assert!((d.snapshot.time - (lost + 50.0)).abs() < 3.0);
    let Some(Command::Seek(place)) = d.track.commands.first() else {
        panic!("{:?}", d.track.commands);
    };
    let moved = *place as f64 * 1000.0 / f64::from(RATE) - lost;
    assert!((moved.abs() - 100.0).abs() < 0.1, "{moved}");
}

#[test]
fn a_retry_without_an_output_waits_paused_at_its_start() {
    let map = beatmap();
    let mut d = Driver::new(&map, mods(vec![slam_osu::mods::Mod::NoFail]));
    d.run_to(1500.0);
    d.lose_output();
    d.tick(&[]);
    d.hold(None, GRAVE, 400);
    d.run(5);
    assert_eq!((d.state(), d.session.restarts()), (PlayState::Paused, 1));
    d.find_output();
    d.run(5);
    d.tap(ESCAPE);
    d.run(50);
    assert_eq!(d.state(), PlayState::Playing);
    let start = d.session.start_time();
    assert!((d.snapshot.time - (start + 50.0)).abs() < 5.0);
}
