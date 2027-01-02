//! The audio output's thread (ADR-0089). It owns the open output: when the output settings
//! change, it closes the old output and opens the new one, and it lists the output devices
//! for the settings screen. By itself it opens an output again after one is lost, and moves
//! to the device the settings mean when the devices change (ADR-0319). Opening, closing and
//! listing block, so the update thread only trades requests and results with it through
//! rings.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::dropdown_views::DropdownViews;
use slam_audio::{AudioError, DeviceInfo, MusicSnapshot, PositionSnapshot};
use slam_ui::widgets::DropdownView;

use crate::settings::Audio as AudioSettings;

/// Requests and results in flight each way: the update thread keeps at most one open and
/// one list in flight, and retires one output per switch.
const RING: usize = 8;

/// How often the thread looks for requests.
const POLL: Duration = Duration::from_millis(10);

/// The wait before the first try for a lost output; each next one is twice as long, up to
/// [`RETRY_LONGEST`].
const RETRY_FIRST: Duration = Duration::from_secs(1);
const RETRY_LONGEST: Duration = Duration::from_secs(10);

/// How many tries for a lost output wait for the chosen device while the system names no
/// default one: some systems never do.
const PATIENCE: u8 = 3;

/// How long the devices must be quiet after a change: plugging one in makes several.
const SETTLE: Duration = Duration::from_millis(300);

/// Why there is no output, as the player is told (ADR-0318).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Another program holds the device.
    Busy,
    NotFound,
    /// Anything else: the log has the system's words.
    Other,
}

/// An output that did not open.
#[derive(Debug, PartialEq, Eq)]
pub struct OpenError {
    pub reason: Reason,
    /// For the log.
    pub detail: String,
    /// The chosen device is not there, and the system may still be starting: only a patient
    /// open fails so.
    pub not_ready: bool,
}

impl From<AudioError> for OpenError {
    fn from(error: AudioError) -> Self {
        OpenError {
            reason: match error {
                AudioError::Busy(_) => Reason::Busy,
                AudioError::NotFound(_) => Reason::NotFound,
                _ => Reason::Other,
            },
            detail: error.to_string(),
            not_ready: false,
        }
    }
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.detail)
    }
}

/// How an open output fits its settings (ADR-0319).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Fits,
    /// The settings mean another device now.
    OtherDevice,
    /// It was opened at the rate of a play, and its device has another.
    OtherRate,
}

/// Opens outputs and lists devices; generic for tests.
pub trait Opener: Send + 'static {
    /// The update thread's handles of an open output.
    type Audio: Send + 'static;
    /// What keeps the output open until it drops.
    type Stream: Send + 'static;

    /// Opens the output of `settings`, at `rate` if given, else at its device's own. A
    /// `patient` one fails rather than take another device while the system is starting.
    fn open(
        &mut self,
        settings: &AudioSettings,
        rate: Option<u32>,
        patient: bool,
    ) -> Result<(Self::Audio, Self::Stream), OpenError>;

    /// Whether `stream` stopped by itself. Called every few milliseconds.
    fn failed(&self, stream: &Self::Stream) -> bool;

    /// A number that grows when the devices of the backend of `settings` change. Called
    /// every few milliseconds.
    fn changes(&mut self, settings: &AudioSettings) -> u64;

    /// Whether `stream` is what `settings` would open now. Asks the system.
    fn fit(&mut self, settings: &AudioSettings, stream: &Self::Stream) -> Fit;

    /// The output devices of the backend `settings` pick.
    fn devices(&mut self, settings: &AudioSettings) -> Vec<DeviceInfo>;

    /// The settings screen's device dropdown over `devices` with `saved` the chosen device;
    /// `None` in tests.
    fn view(&mut self, devices: &[DeviceInfo], saved: Option<&str>) -> Option<DropdownView>;
}

/// What the update thread asks for.
pub enum Request<A> {
    /// Close the output and open one with these settings.
    Open(Box<AudioSettings>),
    /// List the devices of the backend these settings pick; the device they name is the
    /// chosen one.
    List(Box<AudioSettings>),
    /// Free an output's update-side handles.
    Retire(Box<A>),
    /// A play runs or is prepared, with sounds at this rate; `None`: no more. Under a play
    /// only a lost output is replaced, by one at its rate.
    Playing(Option<u32>),
    /// The output sent last does not fit: open one again.
    Again,
    /// The player chose these under a play without an output: what opens next. No answer.
    Want(Box<AudioSettings>),
}

/// An output opened or not: the answer to [`Request::Open`], except [`Opened::Recovered`]
/// and [`Opened::Gone`].
pub enum Opened<A> {
    /// The output the settings asked for.
    Asked(Box<A>),
    /// It did not open, for this reason: the one before it again.
    Previous(Box<A>, Reason),
    /// Neither opened: no output until the next request. The reason of the one asked for.
    Lost(Reason),
    /// Nobody asked: a lost output is back, or the settings' device is. The output before it
    /// is closed.
    Recovered(Box<A>),
    /// Nobody asked: the output was closed to open at its device's rate, and did not. The
    /// thread goes on trying.
    Gone(Reason),
}

/// The answer to [`Request::List`].
pub struct DeviceList {
    pub devices: Vec<DeviceInfo>,
    /// The chosen device the list was made for: the dropdown has it as an option even when
    /// it is not listed.
    pub saved: Option<String>,
}

/// The update thread's end.
pub struct OutputLink<A> {
    requests: rtrb::Producer<Request<A>>,
    opened: rtrb::Consumer<Opened<A>>,
    lists: rtrb::Consumer<Box<DeviceList>>,
}

impl<A> OutputLink<A> {
    /// Queues `request`; gives it back when the ring is full.
    pub fn request(&mut self, request: Request<A>) -> Result<(), Request<A>> {
        self.requests.push(request).map_err(|e| match e {
            rtrb::PushError::Full(request) => request,
        })
    }

    /// The answer to an open, if it came. Does not allocate.
    pub fn opened(&mut self) -> Option<Opened<A>> {
        self.opened.pop().ok()
    }

    /// The newest device list, if one came; older ones are dropped. Does not allocate,
    /// frees only when lists overtook each other.
    pub fn list(&mut self) -> Option<Box<DeviceList>> {
        let mut latest = None;
        while let Ok(list) = self.lists.pop() {
            latest = Some(list);
        }
        latest
    }
}

/// The `slam-audio-output` thread; closes the output and joins on drop.
pub struct OutputThread {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for OutputThread {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The thread's state and its ends of the rings.
struct Worker<O: Opener> {
    opener: O,
    stream: Option<O::Stream>,
    /// The settings `stream` was opened with, or the start's if none opened yet.
    current: AudioSettings,
    /// The settings the player chose last: what the thread opens by itself.
    wanted: AudioSettings,
    /// The rate of the play on or on its way.
    playing: Option<u32>,
    /// The next try for a lost output, and the wait after it.
    retry: Option<(Instant, Duration)>,
    /// How many more tries may wait for a system that is starting.
    patience: u8,
    /// What [`Opener::changes`] last gave.
    changes: u64,
    /// The devices changed: they count as quiet from here on.
    settled_at: Option<Instant>,
    /// Compare the device that plays with the one the settings mean, from here on.
    check_at: Option<Instant>,
    requests: rtrb::Consumer<Request<O::Audio>>,
    opened: rtrb::Producer<Opened<O::Audio>>,
    lists: rtrb::Producer<Box<DeviceList>>,
    views: rtrb::Producer<DropdownView>,
    old_views: rtrb::Consumer<DropdownView>,
}

impl<O: Opener> Worker<O> {
    /// Serves the requests waiting; frees the dropdowns that came back.
    fn serve(&mut self) {
        while self.old_views.pop().is_ok() {}
        while let Ok(request) = self.requests.pop() {
            match request {
                Request::Open(settings) => {
                    let opened = self.reopen(*settings);
                    // One open is in flight, and the thread keeps to one of its own: there
                    // is room.
                    let _ = self.opened.push(opened);
                }
                Request::List(settings) => {
                    let devices = self.opener.devices(&settings);
                    let saved = settings.device;
                    if let Some(view) = self.opener.view(&devices, saved.as_deref()) {
                        let _ = self.views.push(view);
                    }
                    let _ = self.lists.push(Box::new(DeviceList { devices, saved }));
                }
                Request::Retire(audio) => drop(audio),
                Request::Playing(rate) => {
                    self.playing = rate;
                }
                Request::Want(settings) => {
                    self.wanted = *settings;
                    // For a lost output at once, else once the play is over.
                    self.retry = Some((Instant::now(), RETRY_FIRST));
                    self.check_at = Some(Instant::now());
                }
                Request::Again => {
                    drop(self.stream.take());
                    self.retry = Some((Instant::now(), RETRY_FIRST));
                }
            }
        }
    }

    /// Looks after the output by itself (ADR-0319): opens a lost one again, and moves to the
    /// device the settings mean once the devices changed and no play is on.
    fn look_after(&mut self, now: Instant) {
        let changes = self.opener.changes(&self.wanted);
        if changes != self.changes {
            self.changes = changes;
            self.settled_at = Some(now + SETTLE);
        }
        let changed = self.settled_at.take_if(|at| now >= *at).is_some();
        // The update thread has not taken the last one yet.
        if self.opened.slots() < RING {
            if changed {
                self.settled_at = Some(now);
            }
            return;
        }
        let lost = match &self.stream {
            Some(stream) => self.opener.failed(stream),
            None => true,
        };
        if lost {
            self.recover(now, changed);
            return;
        }
        self.retry = None;
        if changed {
            self.check_at = Some(now);
        }
        if self.playing.is_none() && self.check_at.take_if(|at| now >= *at).is_some() {
            self.follow_device(now);
        }
    }

    /// Tries for a lost output when it is time, or at once as the devices `changed`.
    fn recover(&mut self, now: Instant, changed: bool) {
        // A failed stream may still hold its device.
        drop(self.stream.take());
        let (at, wait) = match self.retry {
            _ if changed => (now, RETRY_FIRST),
            Some(retry) => retry,
            None => (now + RETRY_FIRST, RETRY_FIRST * 2),
        };
        self.retry = Some((at, wait));
        if now < at {
            return;
        }
        let patient = self.patience > 0;
        let chosen = self.opener.open(&self.wanted, self.playing, patient);
        if matches!(&chosen, Err(e) if e.not_ready) {
            self.patience -= 1;
        }
        let opened = match chosen {
            Ok(opened) => Ok((opened, self.wanted.clone())),
            // Another one played in its place.
            Err(e) if output_changed(&self.wanted, &self.current) => self
                .opener
                .open(&self.current, self.playing, patient)
                .map(|opened| (opened, self.current.clone()))
                .map_err(|_| e),
            Err(e) => Err(e),
        };
        match opened {
            Ok(((audio, stream), settings)) => {
                tracing::info!("audio: an output is open again");
                self.keep(audio, stream, settings, now);
            }
            Err(e) => {
                tracing::debug!("audio: still no output: {e}");
                self.retry = Some((now + wait, (wait * 2).min(RETRY_LONGEST)));
            }
        }
    }

    /// Moves to the device the settings mean, if another one plays: the old output closes
    /// once the new one is open.
    fn follow_device(&mut self, now: Instant) {
        let Some(stream) = &self.stream else { return };
        let fit = self.opener.fit(&self.wanted, stream);
        if fit == Fit::OtherRate {
            // The same device: an exclusive output opens only once this one is closed.
            drop(self.stream.take());
            match self.opener.open(&self.wanted, None, false) {
                Ok((audio, stream)) => self.keep(audio, stream, self.wanted.clone(), now),
                Err(e) => {
                    tracing::warn!("audio: the output did not open again: {e}");
                    let _ = self.opened.push(Opened::Gone(e.reason));
                }
            }
            return;
        }
        if fit == Fit::OtherDevice {
            match self.opener.open(&self.wanted, None, false) {
                Ok((audio, stream)) => {
                    tracing::info!("audio: moved to the device of the settings");
                    self.keep(audio, stream, self.wanted.clone(), now);
                    return;
                }
                Err(e) => tracing::debug!("audio: the device of the settings: {e}"),
            }
        }
        self.check_later(now);
    }

    /// Hands an output nobody asked for to the update thread; the one before it closes.
    fn keep(&mut self, audio: O::Audio, stream: O::Stream, settings: AudioSettings, now: Instant) {
        self.stream = Some(stream);
        self.current = settings;
        self.retry = None;
        self.patience = PATIENCE;
        // There is room: the ring was empty.
        let _ = self.opened.push(Opened::Recovered(Box::new(audio)));
        self.check_later(now);
        if self.playing.is_some() {
            // Its rate is the play's: looked at once the play is over.
            self.check_at = Some(now);
        }
    }

    /// While another output plays in place of the chosen one, which is taken, no event tells
    /// that it is free.
    fn check_later(&mut self, now: Instant) {
        let other = self.wanted.device != self.current.device
            || self.wanted.backend != self.current.backend;
        self.check_at = other.then_some(now + RETRY_LONGEST);
    }

    /// Closes the output, then opens one with `settings`, else the previous one again: an
    /// exclusive output holds its device until it closes. The same settings once more are
    /// tried once.
    fn reopen(&mut self, settings: AudioSettings) -> Opened<O::Audio> {
        self.wanted.clone_from(&settings);
        self.retry = None;
        let opened = self.reopen_or_previous(settings);
        self.check_later(Instant::now());
        opened
    }

    fn reopen_or_previous(&mut self, settings: AudioSettings) -> Opened<O::Audio> {
        drop(self.stream.take());
        let reason = match self.opener.open(&settings, None, false) {
            Ok((audio, stream)) => {
                self.stream = Some(stream);
                self.current = settings;
                return Opened::Asked(Box::new(audio));
            }
            Err(e) => {
                tracing::warn!("audio: cannot open the chosen output: {e}");
                e.reason
            }
        };
        if !output_changed(&settings, &self.current) {
            return Opened::Lost(reason);
        }
        match self.opener.open(&self.current, None, false) {
            Ok((audio, stream)) => {
                self.stream = Some(stream);
                Opened::Previous(Box::new(audio), reason)
            }
            Err(e) => {
                tracing::warn!("audio: cannot open the previous output again: {e}");
                Opened::Lost(reason)
            }
        }
    }
}

/// Starts the `slam-audio-output` thread with `stream`, opened with `current`; `None` when
/// it did not open: the thread opens the next one asked for (ADR-0318).
pub fn spawn<O: Opener>(
    opener: O,
    stream: Option<O::Stream>,
    current: AudioSettings,
) -> std::io::Result<(OutputLink<O::Audio>, DropdownViews, OutputThread)> {
    let (requests_tx, requests) = rtrb::RingBuffer::new(RING);
    let (opened, opened_rx) = rtrb::RingBuffer::new(RING);
    let (lists, lists_rx) = rtrb::RingBuffer::new(RING);
    let (views, views_rx) = rtrb::RingBuffer::new(RING);
    let (old_views_tx, old_views) = rtrb::RingBuffer::new(RING);
    let mut worker = Worker {
        opener,
        stream,
        wanted: current.clone(),
        current,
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
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let thread = std::thread::Builder::new()
        .name("slam-audio-output".to_owned())
        .spawn(move || {
            while !flag.load(Ordering::Relaxed) {
                worker.serve();
                worker.look_after(Instant::now());
                std::thread::sleep(POLL);
            }
            // The output closes here, after the update thread stopped its sounds.
        })?;
    Ok((
        OutputLink {
            requests: requests_tx,
            opened: opened_rx,
            lists: lists_rx,
        },
        DropdownViews {
            views: views_rx,
            old: old_views_tx,
        },
        OutputThread {
            stop,
            thread: Some(thread),
        },
    ))
}

/// The thread's ends of an [`OutputLink`], for tests that play the thread.
#[cfg(test)]
pub struct TestEnds<A> {
    pub requests: rtrb::Consumer<Request<A>>,
    pub opened: rtrb::Producer<Opened<A>>,
    pub lists: rtrb::Producer<Box<DeviceList>>,
}

/// A link without a thread.
#[cfg(test)]
pub fn test_link<A>() -> (OutputLink<A>, TestEnds<A>) {
    let (requests_tx, requests) = rtrb::RingBuffer::new(RING);
    let (opened, opened_rx) = rtrb::RingBuffer::new(RING);
    let (lists, lists_rx) = rtrb::RingBuffer::new(RING);
    (
        OutputLink {
            requests: requests_tx,
            opened: opened_rx,
            lists: lists_rx,
        },
        TestEnds {
            requests,
            opened,
            lists,
        },
    )
}

/// Whether `settings` ask for another output than `requested`. Does not allocate.
pub fn output_changed(settings: &AudioSettings, requested: &AudioSettings) -> bool {
    settings.backend != requested.backend
        || settings.device != requested.device
        || settings.buffer_frames != requested.buffer_frames
}

/// Where a closed output left the track: the track frame last handed to the device, in
/// frames of a track at `rate` (the new output's mixer may run at another rate than the
/// old one, ADR-0102), and whether it was moving. `None` without a track or once it
/// ended.
pub fn resume_point(
    output: Option<PositionSnapshot>,
    music: Option<MusicSnapshot>,
    rate: u32,
) -> Option<(u64, bool)> {
    let (output, music) = (output?, music?);
    if music.ended {
        return None;
    }
    let mut frame = music.track_frame_at(output.frame as f64).max(0.0);
    // The old track's frames are at the old mixer's rate, the output's.
    if output.sample_rate != 0 && output.sample_rate != rate {
        frame = frame * f64::from(rate) / f64::from(output.sample_rate);
    }
    Some((frame as u64, music.anchor.moves()))
}

#[cfg(test)]
mod tests;
