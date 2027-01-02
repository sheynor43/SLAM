use slam_audio::PositionSnapshot;

use super::super::host::ready_to_open;
use super::super::tests::{
    HostFixture, SAMPLE_RATE, SETTLE_NS, advance_until, detached_audio, host, key, listing, state,
};
use super::*;
use output::{Opened, TestEnds};

/// Publishes a position of `audio`, as its first buffer does.
fn publish(audio: &Audio, frame: u64, timestamp_ns: u64) {
    audio.output.publish(PositionSnapshot {
        frame,
        timestamp_ns,
        latency_ns: 0,
        sample_rate: audio.sample_rate,
    });
}

/// A play that runs on an output, and the output thread's end.
struct Play {
    fixture: Box<HostFixture>,
    ends: TestEnds<Audio>,
    state: Box<ShellState>,
    snapshot: Box<PlaySnapshot>,
    now: u64,
}

impl Play {
    fn start(name: &str) -> Play {
        let mut fixture = Box::new(host(name, true));
        let (link, ends) = output::test_link();
        fixture.host.output = Some(link);
        let (mut state, mut snap) = listing(&fixture);
        let now = SETTLE_NS + 1;
        state.tick(now, &[key(KEY_ENTER)], &mut snap);
        let now = advance_until(&mut fixture, &mut state, now, |_, s| s.playing());
        let mut play = Play {
            fixture,
            ends,
            state: Box::new(state),
            snapshot: Box::default(),
            now,
        };
        publish(&play.fixture.host.audio, 0, now);
        play.tick();
        play.tick();
        assert!(matches!(
            play.ends.requests.pop(),
            Ok(Request::Playing(Some(SAMPLE_RATE)))
        ));
        assert!(play.ends.requests.pop().is_err());
        play
    }

    fn tick(&mut self) {
        self.now += 1_000_000;
        self.fixture.host.advance(self.now, &mut self.state);
        self.fixture
            .host
            .tick_game(self.now, &[], &mut self.snapshot);
    }

    fn lose(&mut self) {
        let counters = &self.fixture.host.audio.counters;
        counters.failed.store(true, Ordering::Relaxed);
        self.tick();
        assert!(self.fixture.host.no_output);
        assert_eq!(self.snapshot.state, PlayState::Paused);
    }

    fn open(&mut self, audio: Audio) {
        let sent = self.ends.opened.push(Opened::Recovered(Box::new(audio)));
        assert!(sent.is_ok());
    }
}

#[test]
fn a_play_goes_over_to_the_next_output_once_it_has_a_position() {
    let mut play = Play::start("recover-play");
    play.lose();
    let (new, _mixer) = detached_audio();
    let position = Arc::clone(&new.output);
    play.open(new);
    play.tick();
    // Nothing to go by yet.
    assert!(play.fixture.host.no_output);
    assert!(!Arc::ptr_eq(&play.fixture.host.audio.output, &position));
    position.publish(PositionSnapshot {
        frame: 0,
        timestamp_ns: play.now,
        latency_ns: 0,
        sample_rate: SAMPLE_RATE,
    });
    play.tick();
    let host = &play.fixture.host;
    assert!(!host.no_output);
    assert!(Arc::ptr_eq(&host.audio.output, &position));
    assert!(host.track.is_some());
    // The track is loaded, and sought to where the play was.
    assert!(host.audio.player.generation() >= 2);
    assert!(play.state.playing());
    assert_eq!(play.snapshot.state, PlayState::Paused);
    assert!(matches!(play.ends.requests.pop(), Ok(Request::Retire(_))));
    assert_eq!(play.fixture.host.told, None);
}

#[test]
fn an_output_at_another_rate_does_not_get_the_play() {
    let mut play = Play::start("recover-rate");
    // The thread moved by itself just as the play started: the old output is closed.
    let (mut new, _mixer) = detached_audio();
    new.sample_rate = 44_100;
    publish(&new, 0, play.now);
    play.open(new);
    play.tick();
    play.tick();
    assert!(play.fixture.host.no_output);
    assert_eq!(play.snapshot.state, PlayState::Paused);
    assert!(matches!(play.ends.requests.pop(), Ok(Request::Again)));
    play.tick();
    assert!(matches!(play.ends.requests.pop(), Ok(Request::Retire(_))));
    let (new, _mixer) = detached_audio();
    publish(&new, 0, play.now);
    play.open(new);
    play.tick();
    play.tick();
    assert!(!play.fixture.host.no_output);
    assert!(play.state.playing());
}

#[test]
fn an_output_that_opens_as_the_play_leaves_goes_to_the_menus() {
    let mut play = Play::start("recover-leave");
    play.lose();
    play.fixture.host.game.as_mut().unwrap().ending = Ending::Sounds;
    let (new, _mixer) = detached_audio();
    play.open(new);
    for _ in 0..4 {
        play.tick();
    }
    let host = &play.fixture.host;
    assert!(host.game.is_none() && !host.no_output && host.arriving.is_none());
    let sent = std::iter::from_fn(|| play.ends.requests.pop().ok()).collect::<Vec<_>>();
    assert!(sent.iter().any(|r| matches!(r, Request::Playing(None))));
    assert!(sent.iter().any(|r| matches!(r, Request::Retire(_))));
}

#[test]
fn an_output_that_changes_by_itself_calls_a_play_on_its_way_off() {
    let mut fixture = host("recover-pending", true);
    let (link, mut ends) = output::test_link();
    fixture.host.output = Some(link);
    let (mut s, mut snap) = listing(&fixture);
    s.tick(SETTLE_NS + 1, &[key(KEY_ENTER)], &mut snap);
    fixture.host.advance(SETTLE_NS + 2, &mut s);
    assert!(s.is_loading());
    let (new, _mixer) = detached_audio();
    let output = Arc::clone(&new.output);
    assert!(ends.opened.push(Opened::Recovered(Box::new(new))).is_ok());
    fixture.host.advance(SETTLE_NS + 3, &mut s);
    assert!(!s.is_loading() && matches!(fixture.host.pending, Pending::Idle));
    assert!(Arc::ptr_eq(&fixture.host.audio.output, &output));
}

#[test]
fn an_output_the_settings_overtook_is_thrown_away() {
    let mut fixture = host("recover-overtaken", false);
    let (link, mut ends) = output::test_link();
    fixture.host.output = Some(link);
    fixture.host.switching = true;
    let (stale, _mixer) = detached_audio();
    let (asked, _other) = detached_audio();
    let output = Arc::clone(&asked.output);
    assert!(ends.opened.push(Opened::Recovered(Box::new(stale))).is_ok());
    assert!(ends.opened.push(Opened::Asked(Box::new(asked))).is_ok());
    let mut s = state();
    fixture.host.switch_output(1, &mut s);
    assert!(fixture.host.switching);
    fixture.host.switch_output(2, &mut s);
    assert!(!fixture.host.switching);
    assert!(Arc::ptr_eq(&fixture.host.audio.output, &output));
}

#[test]
fn the_menu_music_is_remembered_where_it_was_first_lost() {
    let mut fixture = host("recover-music", false);
    fixture.host.player_ms = 12_000.0;
    fixture.host.leave_music();
    fixture.host.player_ms = 0.0;
    fixture.host.leave_music();
    let id = fixture.host.menu_music.track_id();
    assert_eq!(fixture.host.music_left, Some((12_000.0, id)));
    let (new, _mixer) = detached_audio();
    fixture.host.take_output(Box::new(new));
    assert_eq!(fixture.host.music_left, None);
}

#[test]
fn an_output_that_dies_before_its_first_position_gives_way_to_the_next() {
    let mut play = Play::start("recover-twice");
    play.lose();
    let (dead, _mixer) = detached_audio();
    let counters = Arc::clone(&dead.counters);
    play.open(dead);
    play.tick();
    counters.failed.store(true, Ordering::Relaxed);
    let (new, _other) = detached_audio();
    publish(&new, 0, play.now);
    play.open(new);
    for _ in 0..4 {
        play.tick();
    }
    assert!(!play.fixture.host.no_output);
    assert!(play.state.playing());
}

#[test]
fn another_output_picked_over_a_play_without_one_is_asked_for_once() {
    let mut play = Play::start("recover-pick");
    let mut settings = Settings::default();
    settings.audio.device = Some("speakers".into());
    // With an output, the choice waits for the play to end.
    play.fixture.host.apply_settings(&settings, false, 1.0);
    assert!(play.ends.requests.pop().is_err());
    play.lose();
    for _ in 0..2 {
        play.fixture.host.apply_settings(&settings, false, 1.0);
    }
    assert!(matches!(play.ends.requests.pop(), Ok(Request::Want(s)) if *s == settings.audio));
    assert!(play.ends.requests.pop().is_err());
    assert!(!play.fixture.host.switching);
}

#[test]
fn an_output_gone_after_a_play_is_told_and_stops_the_next_play() {
    let mut fixture = host("recover-gone", false);
    let (link, mut ends) = output::test_link();
    fixture.host.output = Some(link);
    let mut s = state();
    assert!(ends.opened.push(Opened::Gone(output::Reason::Busy)).is_ok());
    fixture.host.switch_output(1, &mut s);
    assert!(fixture.host.no_output);
    assert_eq!(
        fixture.host.told,
        Some((AudioTrouble::NotOpened, output::Reason::Busy))
    );
}

#[test]
fn a_system_that_is_not_ready_is_waited_for() {
    let hdmi = [slam_audio::DeviceInfo {
        id: "hdmi".to_owned(),
        name: "HDMI".to_owned(),
    }];
    let reason = |listed, missing, default, patient| {
        ready_to_open(listed, missing, default, patient).map_err(|e| (e.reason, e.not_ready))
    };

    // No device at all.
    let none = Err((output::Reason::NotFound, false));
    assert_eq!(reason(Some(&[]), None, None, false), none);
    // The chosen one may be on its way, until patience runs out.
    let wait = Err((output::Reason::NotFound, true));
    assert_eq!(reason(Some(&hdmi), Some("usb"), None, true), wait);
    assert_eq!(reason(Some(&hdmi), Some("usb"), None, false), Ok(()));
    // It is unplugged: the system's one plays.
    assert_eq!(reason(Some(&hdmi), Some("usb"), Some("hdmi"), true), Ok(()));
    assert_eq!(reason(Some(&hdmi), None, None, true), Ok(()));
    // A backend that cannot list them is tried all the same.
    assert_eq!(reason(None, None, None, true), Ok(()));
}
