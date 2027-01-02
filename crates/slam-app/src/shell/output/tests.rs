use std::sync::Mutex;

use slam_audio::MusicAnchor;

use super::*;
use crate::settings::Settings;

type Log = Arc<Mutex<Vec<String>>>;

/// Opens what `fails` does not name; records every open and close.
struct Fake {
    fails: Vec<Option<String>>,
    log: Arc<Mutex<Vec<String>>>,
    changes: u64,
    /// The chosen device is not there: the default opens in its place.
    missing: bool,
    /// The system names no default device.
    starting: bool,
    /// The rate the device runs at.
    rate: u32,
}

/// Logs its close.
struct FakeStream {
    device: Option<String>,
    failed: bool,
    rate: u32,
    log: Arc<Mutex<Vec<String>>>,
}

impl Drop for FakeStream {
    fn drop(&mut self) {
        self.log
            .lock()
            .unwrap()
            .push(format!("close {:?}", self.device));
    }
}

impl Opener for Fake {
    type Audio = Option<String>;
    type Stream = FakeStream;

    fn open(
        &mut self,
        settings: &AudioSettings,
        rate: Option<u32>,
        patient: bool,
    ) -> Result<(Self::Audio, FakeStream), OpenError> {
        if patient && self.missing && self.starting {
            return Err(OpenError {
                not_ready: true,
                ..AudioError::NotFound("not yet".to_owned()).into()
            });
        }
        let device = settings.device.clone().filter(|_| !self.missing);
        self.log.lock().unwrap().push(format!("open {device:?}"));
        if self.fails.contains(&device) {
            return Err(AudioError::Busy("taken".to_owned()).into());
        }
        Ok((
            device.clone(),
            FakeStream {
                device,
                failed: false,
                rate: rate.unwrap_or(self.rate),
                log: Arc::clone(&self.log),
            },
        ))
    }

    fn failed(&self, stream: &FakeStream) -> bool {
        stream.failed
    }

    fn changes(&mut self, _: &AudioSettings) -> u64 {
        self.changes
    }

    fn fit(&mut self, settings: &AudioSettings, stream: &FakeStream) -> Fit {
        if settings.device.clone().filter(|_| !self.missing) != stream.device {
            Fit::OtherDevice
        } else if stream.rate != self.rate {
            Fit::OtherRate
        } else {
            Fit::Fits
        }
    }

    fn devices(&mut self, _: &AudioSettings) -> Vec<DeviceInfo> {
        vec![DeviceInfo {
            id: "hdmi".to_owned(),
            name: "HDMI".to_owned(),
        }]
    }

    fn view(&mut self, _: &[DeviceInfo], _: Option<&str>) -> Option<DropdownView> {
        None
    }
}

fn audio(device: Option<&str>) -> AudioSettings {
    AudioSettings {
        device: device.map(str::to_owned),
        ..Settings::default().audio
    }
}

/// A worker with the output of `device` open, and the update thread's end.
fn worker(
    device: Option<&str>,
    fails: &[Option<&str>],
) -> (Worker<Fake>, OutputLink<Option<String>>, Log) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let (requests_tx, requests) = rtrb::RingBuffer::new(RING);
    let (opened, opened_rx) = rtrb::RingBuffer::new(RING);
    let (lists, lists_rx) = rtrb::RingBuffer::new(RING);
    let (views, _views_rx) = rtrb::RingBuffer::new(RING);
    let (_old_views_tx, old_views) = rtrb::RingBuffer::new(RING);
    let worker = Worker {
        opener: Fake {
            fails: fails.iter().map(|d| d.map(str::to_owned)).collect(),
            log: Arc::clone(&log),
            changes: 0,
            missing: false,
            starting: false,
            rate: 48_000,
        },
        stream: Some(FakeStream {
            device: device.map(str::to_owned),
            failed: false,
            rate: 48_000,
            log: Arc::clone(&log),
        }),
        current: audio(device),
        wanted: audio(device),
        playing: None,
        retry: None,
        patience: PATIENCE,
        changes: 0,
        settled_at: None,
        check_at: None,
        requests,
        opened,
        lists,
        views,
        old_views,
    };
    let link = OutputLink {
        requests: requests_tx,
        opened: opened_rx,
        lists: lists_rx,
    };
    (worker, link, log)
}

fn open(link: &mut OutputLink<Option<String>>, device: Option<&str>) {
    assert!(link.request(Request::Open(Box::new(audio(device)))).is_ok());
}

#[test]
fn the_old_output_closes_before_the_new_one_opens() {
    let (mut worker, mut link, log) = worker(Some("speakers"), &[]);
    open(&mut link, Some("hdmi"));
    worker.serve();
    assert!(matches!(link.opened(), Some(Opened::Asked(a)) if a.as_deref() == Some("hdmi")));
    assert_eq!(
        *log.lock().unwrap(),
        ["close Some(\"speakers\")", "open Some(\"hdmi\")"]
    );
    assert_eq!(worker.current.device.as_deref(), Some("hdmi"));
}

#[test]
fn an_output_that_does_not_open_gives_the_previous_one_again() {
    let (mut worker, mut link, log) = worker(Some("speakers"), &[Some("hdmi")]);
    open(&mut link, Some("hdmi"));
    worker.serve();
    assert!(
        matches!(link.opened(), Some(Opened::Previous(a, Reason::Busy)) if a.as_deref() == Some("speakers"))
    );
    assert_eq!(
        log.lock().unwrap().last().unwrap(),
        "open Some(\"speakers\")"
    );
    assert_eq!(worker.current.device.as_deref(), Some("speakers"));
    assert!(worker.stream.is_some());
}

#[test]
fn without_either_output_there_is_none() {
    let (mut worker, mut link, _) = worker(Some("speakers"), &[Some("hdmi"), Some("speakers")]);
    open(&mut link, Some("hdmi"));
    worker.serve();
    assert!(matches!(link.opened(), Some(Opened::Lost(Reason::Busy))));
    assert!(worker.stream.is_none());
    // The next change opens from nothing.
    open(&mut link, None);
    worker.serve();
    assert!(matches!(link.opened(), Some(Opened::Asked(a)) if a.is_none()));
}

#[test]
fn a_list_carries_the_device_it_was_made_for() {
    let (mut worker, mut link, _) = worker(None, &[]);
    assert!(
        link.request(Request::List(Box::new(audio(Some("gone")))))
            .is_ok()
    );
    worker.serve();
    let list = link.list().expect("a list");
    assert_eq!(list.devices[0].id, "hdmi");
    assert_eq!(list.saved.as_deref(), Some("gone"));
    assert!(link.list().is_none());
}

#[test]
fn retired_handles_are_freed_on_the_thread() {
    let (mut worker, mut link, _) = worker(None, &[]);
    assert!(
        link.request(Request::Retire(Box::new(Some("old".to_owned()))))
            .is_ok()
    );
    worker.serve();
    assert!(link.opened().is_none());
}

#[test]
fn the_thread_closes_the_output_when_it_stops() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let stream = FakeStream {
        device: None,
        failed: false,
        rate: 48_000,
        log: Arc::clone(&log),
    };
    let opener = Fake {
        fails: Vec::new(),
        log: Arc::clone(&log),
        changes: 0,
        missing: false,
        starting: false,
        rate: 48_000,
    };
    let (_link, _views, thread) = spawn(opener, Some(stream), audio(None)).expect("thread");
    drop(thread);
    assert_eq!(*log.lock().unwrap(), ["close None"]);
}

#[test]
fn without_an_output_at_the_start_the_next_one_asked_for_opens() {
    let (mut worker, mut link, log) = worker(Some("hdmi"), &[Some("hdmi")]);
    worker.stream = None;
    log.lock().unwrap().clear();
    // The same settings once more: tried once, not again as the previous ones.
    open(&mut link, Some("hdmi"));
    worker.serve();
    assert!(matches!(link.opened(), Some(Opened::Lost(Reason::Busy))));
    assert_eq!(*log.lock().unwrap(), ["open Some(\"hdmi\")"]);
    open(&mut link, Some("usb"));
    worker.serve();
    assert!(matches!(link.opened(), Some(Opened::Asked(a)) if a.as_deref() == Some("usb")));
}

#[test]
fn the_reason_comes_from_the_audio_error() {
    let reason = |e: AudioError| OpenError::from(e).reason;
    assert_eq!(reason(AudioError::Busy("x".into())), Reason::Busy);
    assert_eq!(reason(AudioError::NotFound("x".into())), Reason::NotFound);
    assert_eq!(reason(AudioError::Stream("x".into())), Reason::Other);
    let text = OpenError::from(AudioError::Busy("x".into())).to_string();
    assert_eq!(text, "audio device in use: x");
}

#[test]
fn only_the_backend_device_and_buffer_change_the_output() {
    let base = audio(None);
    let louder = AudioSettings {
        master_volume: 0.1,
        ..base.clone()
    };
    assert!(!output_changed(&louder, &base));
    assert!(output_changed(&audio(Some("hdmi")), &base));
    let buffer = AudioSettings {
        buffer_frames: base.buffer_frames * 2,
        ..base.clone()
    };
    assert!(output_changed(&buffer, &base));
    let backend = AudioSettings {
        backend: Some("pipewire".to_owned()),
        ..base.clone()
    };
    assert!(output_changed(&backend, &base));
}

fn snapshots(anchor: MusicAnchor, ended: bool) -> (PositionSnapshot, MusicSnapshot) {
    (
        PositionSnapshot {
            frame: 48_000,
            timestamp_ns: 1,
            latency_ns: 0,
            sample_rate: 48_000,
        },
        MusicSnapshot {
            anchor,
            previous: anchor,
            generation: 1,
            ended,
        },
    )
}

#[test]
fn a_moving_track_resumes_where_the_old_output_left_it() {
    let (output, music) = snapshots(
        MusicAnchor {
            device_frame: 24_000,
            track_frame: 1_000.0,
            speed: 1.5,
            accel: 0.0,
        },
        false,
    );
    assert_eq!(
        resume_point(Some(output), Some(music), 48_000),
        Some((1_000 + 36_000, true))
    );
}

#[test]
fn the_resume_frame_is_moved_to_the_new_outputs_rate() {
    let (output, music) = snapshots(
        MusicAnchor {
            device_frame: 24_000,
            track_frame: 96_000.0,
            speed: 0.0,
            accel: 0.0,
        },
        false,
    );
    // Two seconds at 48 kHz are two seconds at 44.1 kHz.
    assert_eq!(
        resume_point(Some(output), Some(music), 44_100),
        Some((88_200, false))
    );
}

#[test]
fn a_paused_track_stays_paused_at_its_frame() {
    let (output, music) = snapshots(
        MusicAnchor {
            device_frame: 24_000,
            track_frame: 5_000.0,
            speed: 0.0,
            accel: 0.0,
        },
        false,
    );
    assert_eq!(
        resume_point(Some(output), Some(music), 48_000),
        Some((5_000, false))
    );
}

#[test]
fn an_ended_or_missing_track_does_not_resume() {
    let (output, music) = snapshots(MusicAnchor::default(), true);
    assert_eq!(resume_point(Some(output), Some(music), 48_000), None);
    assert_eq!(resume_point(None, Some(music), 48_000), None);
    assert_eq!(resume_point(Some(output), None, 48_000), None);
}

// ---- The thread by itself (ADR-0319) ----

fn secs(s: f64) -> Duration {
    Duration::from_secs_f64(s)
}

/// Looks after the output every 10 ms for `span` seconds from `from`; when each open came.
fn watch_opens(worker: &mut Worker<Fake>, log: &Log, from: Instant, span: f64) -> Vec<f64> {
    let mut opens = Vec::new();
    for k in 0..(span * 100.0) as u32 {
        let before = log.lock().unwrap().len();
        worker.look_after(from + Duration::from_millis(10) * k);
        let log = log.lock().unwrap();
        opens.extend(
            log[before..]
                .iter()
                .filter(|line| line.starts_with("open"))
                .map(|_| f64::from(k) / 100.0),
        );
    }
    opens
}

fn recovered(link: &mut OutputLink<Option<String>>) -> Option<Option<String>> {
    match link.opened() {
        Some(Opened::Recovered(audio)) => Some(*audio),
        None => None,
        Some(_) => panic!("an answer nobody asked for"),
    }
}

#[test]
fn a_lost_output_is_tried_for_more_and_more_rarely_until_it_opens() {
    let (mut worker, mut link, log) = worker(Some("usb"), &[Some("usb")]);
    worker.stream.as_mut().unwrap().failed = true;
    let start = Instant::now();
    let opens = watch_opens(&mut worker, &log, start, 46.0);
    assert_eq!(opens, [1.0, 3.0, 7.0, 15.0, 25.0, 35.0, 45.0]);
    // The dead stream went first: it may hold the device.
    assert_eq!(log.lock().unwrap()[0], "close Some(\"usb\")");
    assert!(link.opened().is_none(), "the player knows already");
    worker.opener.fails.clear();
    let opens = watch_opens(&mut worker, &log, start + secs(46.0), 30.0);
    assert_eq!(opens.len(), 1);
    assert_eq!(recovered(&mut link), Some(Some("usb".to_owned())));
    assert!(worker.stream.is_some());
}

#[test]
fn a_change_of_the_devices_is_tried_as_soon_as_they_are_quiet() {
    let (mut worker, mut link, log) = worker(None, &[None]);
    worker.stream = None;
    let start = Instant::now();
    watch_opens(&mut worker, &log, start, 20.0);
    worker.opener.fails.clear();
    // Three events 100 ms apart are one change.
    for k in 0..3 {
        worker.opener.changes += 1;
        let opens = watch_opens(
            &mut worker,
            &log,
            start + secs(20.0 + 0.1 * f64::from(k)),
            0.1,
        );
        assert!(opens.is_empty());
    }
    let opens = watch_opens(&mut worker, &log, start + secs(20.3), 1.0);
    assert_eq!(opens.len(), 1);
    assert!(opens[0] <= 0.3, "{opens:?}");
    assert!(recovered(&mut link).is_some());
}

#[test]
fn the_chosen_device_comes_back_in_place_of_the_systems() {
    let (mut worker, mut link, log) = worker(None, &[]);
    worker.wanted = audio(Some("usb"));
    worker.current = audio(Some("usb"));
    worker.opener.missing = true;
    let start = Instant::now();
    worker.opener.changes += 1;
    assert!(watch_opens(&mut worker, &log, start, 30.0).is_empty());
    worker.opener.missing = false;
    worker.opener.changes += 1;
    assert_eq!(
        watch_opens(&mut worker, &log, start + secs(30.0), 1.0).len(),
        1
    );
    assert_eq!(recovered(&mut link), Some(Some("usb".to_owned())));
    // The old one plays until the new one is open.
    assert_eq!(*log.lock().unwrap(), ["open Some(\"usb\")", "close None"]);
}

#[test]
fn a_taken_device_is_looked_at_again_while_the_previous_one_plays() {
    let (mut worker, mut link, log) = worker(Some("speakers"), &[Some("hdmi")]);
    open(&mut link, Some("hdmi"));
    worker.serve();
    assert!(matches!(link.opened(), Some(Opened::Previous(..))));
    let start = Instant::now();
    log.lock().unwrap().clear();
    let opens = watch_opens(&mut worker, &log, start, 25.0);
    assert_eq!(opens.len(), 2, "{opens:?}");
    assert!(link.opened().is_none());
    assert!(!log.lock().unwrap().iter().any(|l| l.starts_with("close")));
    worker.opener.fails.clear();
    watch_opens(&mut worker, &log, start + secs(25.0), 11.0);
    assert_eq!(recovered(&mut link), Some(Some("hdmi".to_owned())));
    assert_eq!(worker.current.device.as_deref(), Some("hdmi"));
    // Nothing is left to look at.
    assert!(watch_opens(&mut worker, &log, start + secs(40.0), 30.0).is_empty());
}

#[test]
fn a_lost_previous_output_opens_while_the_chosen_one_is_still_taken() {
    let (mut worker, mut link, log) = worker(Some("speakers"), &[Some("hdmi")]);
    open(&mut link, Some("hdmi"));
    worker.serve();
    assert!(matches!(link.opened(), Some(Opened::Previous(..))));
    worker.stream.as_mut().unwrap().failed = true;
    watch_opens(&mut worker, &log, Instant::now(), 1.1);
    assert_eq!(recovered(&mut link), Some(Some("speakers".to_owned())));
    assert_eq!(worker.wanted.device.as_deref(), Some("hdmi"));
}

#[test]
fn under_a_play_only_a_lost_output_is_replaced_and_at_its_rate() {
    let (mut worker, mut link, log) = worker(None, &[]);
    worker.wanted = audio(Some("usb"));
    worker.current = audio(Some("usb"));
    let start = Instant::now();
    assert!(link.request(Request::Playing(Some(44_100))).is_ok());
    worker.serve();
    // The chosen device is back: not now.
    worker.opener.changes += 1;
    assert!(watch_opens(&mut worker, &log, start, 30.0).is_empty());
    worker.stream.as_mut().unwrap().failed = true;
    assert_eq!(
        watch_opens(&mut worker, &log, start + secs(30.0), 2.0),
        [1.0]
    );
    assert!(recovered(&mut link).is_some());
    assert_eq!(worker.stream.as_ref().unwrap().rate, 44_100);
    assert!(watch_opens(&mut worker, &log, start + secs(32.0), 30.0).is_empty());
    // The play is over: the device's own rate again, the old stream closed first.
    log.lock().unwrap().clear();
    assert!(link.request(Request::Playing(None)).is_ok());
    worker.serve();
    watch_opens(&mut worker, &log, start + secs(62.0), 1.0);
    assert!(recovered(&mut link).is_some());
    assert_eq!(worker.stream.as_ref().unwrap().rate, 48_000);
    assert_eq!(
        *log.lock().unwrap(),
        ["close Some(\"usb\")", "open Some(\"usb\")"]
    );
}

#[test]
fn an_output_that_does_not_fit_the_play_is_opened_again_at_once() {
    let (mut worker, mut link, log) = worker(None, &[]);
    assert!(link.request(Request::Playing(Some(44_100))).is_ok());
    assert!(link.request(Request::Again).is_ok());
    worker.serve();
    let now = Instant::now() + Duration::from_millis(1);
    assert_eq!(watch_opens(&mut worker, &log, now, 0.02).len(), 1);
    assert!(recovered(&mut link).is_some());
    assert_eq!(worker.stream.as_ref().unwrap().rate, 44_100);
}

#[test]
fn nothing_more_opens_until_the_last_output_is_taken() {
    let (mut worker, mut link, log) = worker(None, &[]);
    worker.stream = None;
    let start = Instant::now();
    watch_opens(&mut worker, &log, start, 2.0);
    worker.stream.as_mut().unwrap().failed = true;
    assert!(watch_opens(&mut worker, &log, start + secs(2.0), 20.0).is_empty());
    assert!(recovered(&mut link).is_some());
    assert_eq!(
        watch_opens(&mut worker, &log, start + secs(22.0), 2.0).len(),
        1
    );
}

#[test]
fn an_output_that_does_not_open_at_its_own_rate_again_is_told_as_gone() {
    let (mut worker, mut link, log) = worker(None, &[None]);
    worker.stream.as_mut().unwrap().rate = 44_100;
    let start = Instant::now();
    worker.check_at = Some(start);
    watch_opens(&mut worker, &log, start, 0.02);
    assert!(matches!(link.opened(), Some(Opened::Gone(Reason::Busy))));
    worker.opener.fails.clear();
    watch_opens(&mut worker, &log, start + secs(1.0), 2.0);
    assert!(recovered(&mut link).is_some());
}

#[test]
fn an_output_picked_under_a_play_is_what_opens_next() {
    let (mut worker, mut link, log) = worker(Some("usb"), &[Some("usb")]);
    worker.stream = None;
    assert!(link.request(Request::Playing(Some(44_100))).is_ok());
    let want = Request::Want(Box::new(audio(Some("speakers"))));
    assert!(link.request(want).is_ok());
    worker.serve();
    let now = Instant::now() + Duration::from_millis(1);
    watch_opens(&mut worker, &log, now, 0.02);
    assert_eq!(recovered(&mut link), Some(Some("speakers".to_owned())));
    assert_eq!(worker.stream.as_ref().unwrap().rate, 44_100);
}

#[test]
fn a_starting_system_is_waited_for_however_long_the_server_was_away() {
    let (mut worker, mut link, log) = worker(None, &[Some("usb")]);
    worker.stream = None;
    worker.wanted = audio(Some("usb"));
    worker.current = audio(Some("usb"));
    let start = Instant::now();
    // No server: these tries have nothing to do with the patience.
    assert!(watch_opens(&mut worker, &log, start, 40.0).len() > 4);
    // It starts: another device is there first, then the chosen one.
    worker.opener.fails.clear();
    worker.opener.missing = true;
    worker.opener.starting = true;
    worker.opener.changes += 1;
    assert!(watch_opens(&mut worker, &log, start + secs(40.0), 1.0).is_empty());
    worker.opener.missing = false;
    worker.opener.changes += 1;
    watch_opens(&mut worker, &log, start + secs(41.0), 1.0);
    assert_eq!(recovered(&mut link), Some(Some("usb".to_owned())));
}

#[test]
fn a_system_that_names_no_default_is_not_waited_for_forever() {
    let (mut worker, mut link, log) = worker(None, &[]);
    worker.stream = None;
    worker.wanted = audio(Some("usb"));
    worker.current = audio(Some("usb"));
    worker.opener.missing = true;
    worker.opener.starting = true;
    // The tries at 1, 3 and 7 seconds wait; the next one takes what there is.
    let opens = watch_opens(&mut worker, &log, Instant::now(), 16.0);
    assert_eq!(opens, [15.0]);
    assert_eq!(recovered(&mut link), Some(None));
}
