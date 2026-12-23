//! The pictures of the HUD layouts screen (ADR-0252): a stretch of a beatmap played by
//! Autoplay once and drawn by the gameplay renderer with any layout's HUD over it.
//!
//! Three ends: the update thread sends a [`Job`] when the beatmap, the skin or the layouts
//! change; the `slam-hud-preview` thread prepares the scene, records the stretch and makes a
//! HUD of every layout; the draw thread ([`Pictures`]) loops the stretch into the big
//! picture with the selected layout's HUD, and draws a still thumbnail of each.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use slam_play::PlaySnapshot;
use slam_play::hud::{DrawnElement, HudLabels, MAX_HUD_ELEMENTS};
use slam_render::Color;
use slam_render::{Device, Extent, RenderTargetDesc, TextureFormat};
use slam_ui::hud_layout::{Builtin, LayoutElement};

use crate::hud_layouts::LayoutId;
use crate::hud_layouts::migrate::{resolve, scale_hit_error_meters};
use crate::loader::{LoaderConfig, PlayOptions, apply_options};
use crate::miss_preview::{PreviewFrames, record};
use crate::offline::OfflinePlay;
use crate::play::scene::{HudMaker, HudPart, PlayScene, Prepared, SceneGpu, prepare_with_huds};

/// Milliseconds of the beatmap the picture loops.
const STRETCH_MS: f64 = 8_000.0;
/// How long before the end of a stretch the next is asked for as the picture follows the
/// music, and how much of it both have.
const LEAD_MS: f64 = 4_000.0;
const OVERLAP_MS: f64 = 1_000.0;
/// Further from the music than this the picture jumps to it; nearer it is drawn to it.
const JUMP_MS: f64 = 40.0;
/// The picture darkens before it goes elsewhere and comes back, milliseconds.
const DARKEN_MS: f64 = 420.0;
const LIGHTEN_MS: f64 = 520.0;
/// How long after its last object a beatmap is still shown.
/// The play is over a second later, and the recording with it.
pub const TAIL_MS: f64 = 1_000.0;
/// The music may be missing for this long, as it is being sought.
const GAP_NS: u64 = 400_000_000;
/// Behind the music by less than this the picture waits for it instead of going back.
const BACK_MS: f64 = 400.0;

/// The most layouts with a thumbnail; the rest show no picture.
pub const MAX_THUMBS: usize = 64;

/// The longest images and glyphs are waited for before a picture shows without them.
const MAX_WAIT_NS: u64 = 1_500_000_000;

/// How often the idle thread frees what the draw thread gave back.
const IDLE: Duration = Duration::from_millis(100);

/// Room for what goes to the draw thread and back.
const RING: usize = 4;

/// The layout a picture's HUD is made of.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    /// One of the store's.
    Stored(LayoutId),
    /// One being edited: its elements, and the folder of its own sprites.
    Edited(Arc<[LayoutElement]>, Option<PathBuf>),
}

/// What the pictures should show.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub map: PathBuf,
    /// Where the stretch starts, gameplay ms; negative picks a place in the beatmap.
    pub start_ms: f64,
    /// The picture goes with the music: the stretch may start before the first object.
    pub follows: bool,
    /// The play's settings; the skin is the one to show the layouts with.
    pub options: PlayOptions,
    pub sample_rate: u32,
    pub layouts: Vec<Shown>,
    /// The elements whose pictures the editor's list shows, in HUDs of their own; empty
    /// without the list.
    pub palette: Palette,
    /// Goes up when the layouts' files change.
    pub revision: u64,
}

/// The components of the editor's list, by HUD: their number in the list and the element.
pub type Palette = Arc<[Vec<(usize, LayoutElement)>]>;

impl Job {
    /// Whether the scene made for `self` serves `other` too: only the HUDs or the stretch
    /// differ.
    fn same_scene(&self, other: &Job) -> bool {
        self.map == other.map
            && self.options == other.options
            && self.sample_rate == other.sample_rate
    }
}

/// A stretch of a play and how long its beatmap is, gameplay ms.
#[derive(Clone)]
struct Stretch {
    frames: Arc<PreviewFrames>,
    length_ms: f64,
}

/// A scene with the recorded stretch.
struct Stage {
    scene: PlayScene,
    stretch: Stretch,
}

/// What plays a beatmap again for another stretch.
struct Recorder {
    beatmap: slam_osu::Beatmap,
    bytes: Vec<u8>,
    mods: slam_osu::ModSet,
    /// In use while a play is on.
    sounds: Option<slam_play::GameplaySounds>,
    /// The difficulty at every object, once it was needed; `Some(None)`: it has none.
    pp: Option<Option<Arc<slam_osu::stars::TimedPerformance>>>,
}

/// What the thread made last.
struct Made {
    job: Job,
    maker: HudMaker,
    recorder: Recorder,
}

/// What the thread hands the draw thread. `None` in `stage`: the held scene stays, with
/// another `stretch` if there is one.
struct Delivery {
    id: u64,
    stage: Option<Box<Stage>>,
    stretch: Option<Stretch>,
    /// `None`: only the stretch is another, the HUDs stay.
    huds: Option<Vec<HudPart>>,
    /// The HUDs of [`Job::palette`], when they are others than the held ones.
    palette: Option<Vec<PaletteHud>>,
}

/// A HUD of a part of the list's components.
struct PaletteHud {
    hud: HudPart,
    elements: Vec<(usize, LayoutElement)>,
}

/// What the draw thread gives back to be freed.
#[allow(dead_code)]
enum Waste {
    Stage(Box<Stage>),
    Huds(Vec<HudPart>),
    Stretch(Stretch),
}

/// Where the elements of the one layout shown were drawn, once its HUD is on the scene.
#[derive(Clone, Copy, Debug)]
pub struct Drawn {
    /// The job the HUD was made for.
    job: u64,
    count: usize,
    elements: [DrawnElement; MAX_HUD_ELEMENTS],
}

impl Drawn {
    pub fn elements(&self) -> &[DrawnElement] {
        &self.elements[..self.count]
    }
}

/// The places of the elements of the layout shown, moved since its HUD was made.
#[derive(Clone, Debug)]
pub struct Places {
    /// Goes up with every change.
    pub revision: u64,
    pub elements: Arc<[LayoutElement]>,
    pub game_scale: f32,
}

/// What the update thread reads of the draw thread's progress.
#[derive(Debug, Default)]
struct Progress {
    /// The job the newest delivery answers; 0 before any.
    delivered: AtomicU64,
    /// The big picture shows that job.
    ready: AtomicBool,
    /// The thumbnails drawn, a bit per layout.
    thumbs: AtomicU64,
    /// The gameplay ms the big picture shows and the beatmap's length, as `f64` bits.
    at_ms: AtomicU64,
    length_ms: AtomicU64,
    /// Where the stretch held starts and ends.
    from_ms: AtomicU64,
    to_ms: AtomicU64,
    /// The newest job that failed.
    failed: AtomicU64,
    /// The components of the list with a picture, a bit each.
    components: AtomicU64,
    /// The update thread wants no pictures: the draw thread lets the scene go.
    closed: AtomicBool,
}

/// A job with its id and the number of the scene it needs. No job: the draw thread lets
/// the scene go.
struct Message {
    id: u64,
    scene: u64,
    job: Option<Job>,
}

/// The update thread's end.
pub struct PreviewLink {
    jobs: Option<Sender<Message>>,
    /// The scene the last job needs: making another one stops.
    wanted: Arc<AtomicU64>,
    progress: Arc<Progress>,
    asked: Option<Job>,
    id: u64,
    /// Goes up with every job that needs another scene or stretch; `wanted` names the last.
    scene: u64,
    /// The last job with other HUDs than the one before.
    huds: u64,
    drawn: Option<rtrb::Consumer<Drawn>>,
}

/// How far the pictures of the last job are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stand {
    /// Nothing was asked for, or it could not be made.
    Nothing,
    Working,
    /// The big picture shows; the thumbnails drawn, a bit per layout.
    Ready(u64),
}

impl Default for PreviewLink {
    fn default() -> PreviewLink {
        PreviewLink::none()
    }
}

impl PreviewLink {
    /// A link without a thread: there are no pictures.
    pub fn none() -> PreviewLink {
        PreviewLink {
            jobs: None,
            wanted: Arc::default(),
            progress: Arc::default(),
            asked: None,
            id: 0,
            scene: 0,
            huds: 0,
            drawn: None,
        }
    }

    /// A link whose recorded stretch is `span`, with no thread: it keeps the last job.
    #[cfg(test)]
    pub(crate) fn recorded(span: [f64; 2]) -> PreviewLink {
        let link = PreviewLink {
            jobs: Some(std::sync::mpsc::channel().0),
            ..PreviewLink::none()
        };
        for (at, ms) in [&link.progress.from_ms, &link.progress.to_ms]
            .into_iter()
            .zip(span)
        {
            at.store(ms.to_bits(), Ordering::Relaxed);
        }
        link
    }

    /// Asks for `job` unless it is the last one asked for.
    pub fn show(&mut self, job: Job) {
        let Some(jobs) = &self.jobs else { return };
        if self.asked.as_ref() == Some(&job) {
            return;
        }
        self.id += 1;
        if !self.asked.as_ref().is_some_and(|old| {
            old.same_scene(&job) && old.layouts == job.layouts && old.revision == job.revision
        }) {
            self.huds = self.id;
        }
        // Another stretch too: the one being recorded is not wanted any more.
        if !self
            .asked
            .as_ref()
            .is_some_and(|old| old.same_scene(&job) && old.start_ms == job.start_ms)
        {
            self.scene += 1;
            self.wanted.store(self.scene, Ordering::Relaxed);
        }
        self.progress.closed.store(false, Ordering::Release);
        let _ = jobs.send(Message {
            id: self.id,
            scene: self.scene,
            job: Some(job.clone()),
        });
        self.asked = Some(job);
    }

    /// Keeps the stretch around `ms`, where the music is, once the picture shows: the next
    /// one is asked for before this one ends, and one there at once after a jump. Allocates
    /// only as it asks.
    pub fn follow(&mut self, ms: f64) {
        let Some(asked) = &self.asked else { return };
        let answered = self.progress.delivered.load(Ordering::Acquire) == self.id;
        if !answered || !matches!(self.stand(), Stand::Ready(_)) {
            return;
        }
        let start = asked.start_ms;
        let near = |from: f64, to: f64| (from..to).contains(&ms);
        let [from, to] = self.span();
        let held = near(from, to);
        // The next one waits for the music to get to it.
        if held && start > ms && start < to {
            return;
        }
        // The last stretch is as far as it goes.
        let last = (self.time().1 + TAIL_MS - STRETCH_MS).max(0.0);
        if near(from, to - LEAD_MS) || ms >= from && from >= last - 1.0 {
            return;
        }
        // Just delivered, it may not be drawn yet.
        if asked.follows && start < last && near(start, start + STRETCH_MS - LEAD_MS) {
            return;
        }
        let next = if near(from, to - OVERLAP_MS) {
            to - OVERLAP_MS
        } else {
            ms.max(0.0)
        };
        let job = Job {
            start_ms: next.min(last),
            follows: true,
            ..asked.clone()
        };
        self.show(job);
    }

    /// The job asked for last.
    pub fn asked(&self) -> Option<&Job> {
        self.asked.as_ref()
    }

    /// Nothing is shown any more: a job under way stops, the next [`PreviewLink::show`]
    /// starts afresh.
    pub fn clear(&mut self) {
        if self.asked.take().is_some() {
            self.id += 1;
            self.scene += 1;
            self.wanted.store(self.scene, Ordering::Relaxed);
            self.progress.closed.store(true, Ordering::Release);
            if let Some(jobs) = &self.jobs {
                let _ = jobs.send(Message {
                    id: self.id,
                    scene: self.scene,
                    job: None,
                });
            }
        }
    }

    /// The gameplay ms the big picture shows and the beatmap's length.
    pub fn time(&self) -> (f64, f64) {
        let read = |v: &AtomicU64| f64::from_bits(v.load(Ordering::Relaxed));
        (read(&self.progress.at_ms), read(&self.progress.length_ms))
    }

    /// Where the last object of the beatmap asked for ends, once its scene is there.
    pub fn length(&self) -> Option<f64> {
        let there = self.progress.delivered.load(Ordering::Acquire) >= self.huds;
        (there && matches!(self.stand(), Stand::Ready(_))).then(|| self.time().1)
    }

    /// The gameplay ms the picture can show without another job.
    pub fn span(&self) -> [f64; 2] {
        [&self.progress.from_ms, &self.progress.to_ms]
            .map(|v| f64::from_bits(v.load(Ordering::Relaxed)))
    }

    /// Where the elements of the last job's layout were drawn, when that changed: `None`
    /// until its HUD is on the scene. Does not allocate.
    pub fn drawn(&mut self) -> Option<Drawn> {
        let mut newest = None;
        while let Ok(drawn) = self.drawn.as_mut()?.pop() {
            newest = Some(drawn);
        }
        newest.filter(|drawn: &Drawn| drawn.job >= self.huds)
    }

    /// The components of the editor's list that have a picture, a bit each.
    pub fn components(&self) -> u64 {
        self.progress.components.load(Ordering::Acquire)
    }

    pub fn stand(&self) -> Stand {
        if self.asked.is_none() || self.progress.failed.load(Ordering::Acquire) == self.id {
            return Stand::Nothing;
        }
        // The last job's picture stays on show while only its HUDs are made again.
        if !self.progress.ready.load(Ordering::Acquire) {
            return Stand::Working;
        }
        // Another stretch leaves the HUDs and their pictures.
        let current = self.progress.delivered.load(Ordering::Acquire) >= self.huds;
        Stand::Ready(if current {
            self.progress.thumbs.load(Ordering::Acquire)
        } else {
            0
        })
    }
}

/// Starts the `slam-hud-preview` thread, which prepares scenes as the loader of `config`
/// does; it ends once the link is dropped.
pub fn spawn(config: LoaderConfig) -> std::io::Result<(PreviewLink, PicturesLink)> {
    let (jobs, inbox) = channel();
    let (out, deliveries) = rtrb::RingBuffer::new(RING);
    let (waste, waste_rx) = rtrb::RingBuffer::new(4 * RING);
    let (drawn_tx, drawn) = rtrb::RingBuffer::new(RING);
    let wanted = Arc::new(AtomicU64::new(0));
    let progress = Arc::new(Progress::default());
    let worker = Worker {
        config,
        inbox,
        out,
        waste: waste_rx,
        wanted: Arc::clone(&wanted),
        progress: Arc::clone(&progress),
        made: None,
        recorded: None,
    };
    std::thread::Builder::new()
        .name("slam-hud-preview".to_owned())
        .spawn(move || worker.run())?;
    Ok((
        PreviewLink {
            jobs: Some(jobs),
            wanted,
            progress: Arc::clone(&progress),
            asked: None,
            id: 0,
            scene: 0,
            huds: 0,
            drawn: Some(drawn),
        },
        PicturesLink {
            deliveries,
            waste,
            drawn: drawn_tx,
            progress,
        },
    ))
}

struct Worker {
    config: LoaderConfig,
    inbox: Receiver<Message>,
    out: rtrb::Producer<Delivery>,
    waste: rtrb::Consumer<Waste>,
    wanted: Arc<AtomicU64>,
    progress: Arc<Progress>,
    /// The job whose scene the draw thread has, with the maker of its HUDs.
    made: Option<Made>,
    /// The stretch last recorded, and what it was recorded of.
    recorded: Option<(PathBuf, f64, slam_osu::RulesProfile, Stretch)>,
}

impl Worker {
    fn run(mut self) {
        loop {
            while self.waste.pop().is_ok() {}
            let mut message = match self.inbox.recv_timeout(IDLE) {
                Ok(message) => message,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            loop {
                if message.job.is_none() {
                    self.made = None;
                    self.recorded = None;
                }
                match self.inbox.try_recv() {
                    Ok(newer) => message = newer,
                    Err(_) => break,
                }
            }
            let Message { id, scene, job } = message;
            let Some(job) = job else { continue };
            // A bad map or skin must not take the pictures down for good.
            let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.deliver(id, scene, job)
            }))
            .unwrap_or_else(|_| Err("panicked".to_owned()));
            if let Err(e) = made {
                tracing::warn!("hud preview: {e}");
                self.made = None;
                self.progress.failed.store(id, Ordering::Release);
            }
        }
    }

    fn deliver(&mut self, id: u64, scene: u64, job: Job) -> Result<(), String> {
        let labels = crate::play::scene::hud_labels(&self.config.localizer);
        let (mut stage, mut stretch) = (None, None);
        if self
            .made
            .as_ref()
            .is_none_or(|made| !made.job.same_scene(&job))
        {
            self.made = None;
            let Some((made, first)) = self.stage(scene, &job, &labels)? else {
                return Ok(());
            };
            stage = Some(Box::new(first));
            self.made = Some(made);
        } else if let Some(made) = &mut self.made
            && made.job.start_ms != job.start_ms
        {
            let stale = || self.wanted.load(Ordering::Relaxed) != scene;
            let known = &mut self.recorded;
            let Some(played) = recorded(known, &job, &mut made.recorder, &stale)? else {
                return Ok(());
            };
            stretch = Some(played);
        }
        let Some(Made {
            maker, job: made, ..
        }) = &mut self.made
        else {
            return Err("no scene".to_owned());
        };
        let same_huds = stage.is_none()
            && stretch.is_some()
            && made.layouts == job.layouts
            && made.revision == job.revision;
        let huds = (!same_huds).then(|| {
            job.layouts
                .iter()
                .map(|shown| {
                    let (elements, sprites) = elements(&self.config, &job.options, shown);
                    maker.part(&elements, sprites.as_deref(), &labels)
                })
                .collect()
        });
        let palette = (stage.is_some() || made.palette != job.palette).then(|| {
            job.palette
                .iter()
                .map(|elements| {
                    let only: Vec<_> = elements.iter().map(|(_, e)| e.clone()).collect();
                    PaletteHud {
                        hud: maker.part(&only, None, &labels),
                        elements: elements.clone(),
                    }
                })
                .collect()
        });
        *made = job;
        let mut delivery = Delivery {
            id,
            stage,
            stretch,
            huds,
            palette,
        };
        while let Err(rtrb::PushError::Full(back)) = self.out.push(delivery) {
            if self.out.is_abandoned() {
                return Ok(());
            }
            delivery = back;
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }

    /// The scene of `job` with its recorded stretch; `None` once another job is wanted.
    fn stage(
        &mut self,
        number: u64,
        job: &Job,
        labels: &HudLabels,
    ) -> Result<Option<(Made, Stage)>, String> {
        apply_options(&mut self.config, job.options.clone(), job.sample_rate);
        self.config.settings.mods = crate::miss_preview::mods_of(None, &["AT".to_owned()])?;
        let (prepared, maker) = prepare_with_huds(
            &job.map,
            &self.config.settings,
            self.config.limits,
            Arc::clone(&self.config.registry),
            labels,
            true,
        )?;
        let Prepared {
            beatmap,
            mods,
            sounds,
            mut scene,
            beatmap_bytes,
            ..
        } = prepared;
        scene.hold_background();
        let mut recorder = Recorder {
            beatmap,
            bytes: beatmap_bytes,
            mods,
            sounds: Some(sounds),
            pp: None,
        };
        let stale = || self.wanted.load(Ordering::Relaxed) != number;
        let stretch = recorded(&mut self.recorded, job, &mut recorder, &stale)?;
        let made = Made {
            job: job.clone(),
            maker,
            recorder,
        };
        Ok(stretch.map(|stretch| (made, Stage { scene, stretch })))
    }
}

/// The stretch `job` asks for, played by `recorder` unless `known` is it; `None` once
/// `stale`.
fn recorded(
    known: &mut Option<(PathBuf, f64, slam_osu::RulesProfile, Stretch)>,
    job: &Job,
    recorder: &mut Recorder,
    stale: &dyn Fn() -> bool,
) -> Result<Option<Stretch>, String> {
    let profile = job.options.rules;
    if let Some((map, start, of, stretch)) = known
        && *map == job.map
        && *start == job.start_ms
        && *of == profile
    {
        return Ok(Some(stretch.clone()));
    }
    let Recorder {
        beatmap,
        bytes,
        mods,
        sounds,
        pp,
    } = recorder;
    let mut span = stretch(beatmap, job.start_ms);
    if job.follows && job.start_ms < span[0] {
        span = [job.start_ms, job.start_ms + STRETCH_MS];
    }
    let layout = slam_play::PlayfieldLayout::new(1024.0, 768.0);
    let own = sounds.take().ok_or("no sounds")?;
    let mut play = OfflinePlay::replay(beatmap, mods, profile, own, layout, None);
    if pp.is_none() {
        *pp = Some(crate::play::live_pp::timed(bytes, mods));
    }
    let timed = pp.iter().flatten().next();
    play.set_live_pp(timed.map(|t| crate::play::live_pp::with(Arc::clone(t))));
    let frames = record(&mut play, span, span[0], mods.true_gameplay_rate(), stale);
    *sounds = Some(play.into_sounds());
    if stale() {
        return Ok(None);
    }
    if frames.is_empty() {
        return Err("the play did not reach the stretch".to_owned());
    }
    let stretch = Stretch {
        frames: Arc::new(frames),
        length_ms: last_end(beatmap),
    };
    *known = Some((job.map.clone(), job.start_ms, profile, stretch.clone()));
    Ok(Some(stretch))
}

/// The elements of `shown` for a play of `options`, and the folder of its own sprites.
fn elements(
    config: &LoaderConfig,
    options: &PlayOptions,
    shown: &Shown,
) -> (Vec<LayoutElement>, Option<PathBuf>) {
    match shown {
        Shown::Edited(elements, sprites) => (elements.to_vec(), sprites.clone()),
        Shown::Stored(id) => {
            let store = config
                .hud_layouts
                .as_ref()
                .map(|store| store.with_skin(options.skin.clone()));
            let mut layout = resolve(store.as_ref(), id.as_str());
            // The meter's size is the stable layout's alone, whichever is active.
            if id.as_str() == Builtin::Stable.id() {
                scale_hit_error_meters(&mut layout, f64::from(options.meter_scale));
            }
            let sprites = store.and_then(|store| store.sprites_dir(id));
            (layout.gameplay, sprites)
        }
    }
}

/// When the last object to end does.
fn last_end(beatmap: &slam_osu::Beatmap) -> f64 {
    let ends = beatmap.hit_objects.iter().map(|o| o.end_time());
    ends.reduce(f64::max).unwrap_or(0.0)
}

/// The part of `beatmap` to play, from `start_ms` or, when negative, from two fifths of the
/// way; moved back when the beatmap ends in it.
fn stretch(beatmap: &slam_osu::Beatmap, start_ms: f64) -> [f64; 2] {
    let first = beatmap.hit_objects.first().map_or(0.0, |o| o.start_time);
    let last = last_end(beatmap);
    let wish = if start_ms < 0.0 {
        first + 0.4 * (last - first)
    } else {
        start_ms
    };
    let from = wish.min(last + TAIL_MS - STRETCH_MS).max(first);
    [from, from + STRETCH_MS]
}

/// The draw thread's end of the channel.
pub struct PicturesLink {
    deliveries: rtrb::Consumer<Delivery>,
    waste: rtrb::Producer<Waste>,
    drawn: rtrb::Producer<Drawn>,
    progress: Arc<Progress>,
}

/// The scene on the draw thread.
struct Held<D: Device> {
    stage: Box<Stage>,
    gpu: SceneGpu<D>,
    /// A HUD per layout; the scene's own stands in the place of the one it shows.
    huds: Vec<HudPart>,
    on_scene: Option<usize>,
    snapshot: Box<PlaySnapshot>,
    /// When the loop started, and where it was last drawn (ms of the stretch).
    started_ns: Option<u64>,
    last_at: f64,
    /// The stretch the music goes to next: it takes over once the music is in it.
    coming: Option<Stretch>,
    /// The gameplay ms last drawn with the music, and when.
    clock: Option<(f64, u64)>,
    /// When the music was last heard.
    heard_ns: u64,
    /// How lit the picture is, and when it was drawn last.
    light: f32,
    lit_ns: u64,
    /// The music is elsewhere: the picture goes there once it is dark.
    leaving: bool,
    /// Each time around counts as a restart: the cursor's trail starts over.
    rewinds: u32,
    /// The images and glyphs of the HUD on the scene are waited for since then.
    waiting_ns: u64,
    loaded: bool,
    /// Layouts with a thumbnail, a bit each.
    thumbs_done: u64,
    /// The HUDs of the list's components, and how many have their picture.
    palette: Vec<PaletteHud>,
    palette_done: usize,
    palette_ns: u64,
    /// HUDs on their way in place of `huds`: they load behind them, so the picture never
    /// shows a HUD without its images.
    next: Option<Next>,
    /// The job `huds` are of.
    job: u64,
    /// The [`Places::revision`] on the scene.
    placed: Option<u64>,
    /// The layout the big picture was last seen whole with: the thumbnails wait for it.
    whole: Option<usize>,
    /// What was reported last.
    reported: Option<Drawn>,
}

/// Destroys the textures of `huds`' own sprites and hands them back to be freed.
fn free_huds<D: Device>(
    huds: Vec<HudPart>,
    gpu: &mut SceneGpu<D>,
    device: &mut D,
    waste: &mut rtrb::Producer<Waste>,
) {
    for part in &huds {
        part.release(gpu, device);
    }
    let _ = waste.push(Waste::Huds(huds));
}

/// HUDs loading behind those shown.
struct Next {
    job: u64,
    huds: Vec<HudPart>,
    since_ns: u64,
}

type Target<D> = (<D as Device>::RenderTarget, Extent);

/// The draw thread's side: the held scene and the pictures drawn from it.
pub struct Pictures<D: Device> {
    link: PicturesLink,
    held: Option<Held<D>>,
    picture: Option<Target<D>>,
    /// The size `picture` was last made for, even when making it failed.
    picture_size: Option<Extent>,
    /// How many pixels of the picture go into one of the screen, a side.
    sharp: u32,
    /// The grid of the components' pictures and the size of one of them.
    components: Option<(Target<D>, Extent)>,
    /// The size last asked for: a grid that cannot be made is not tried every frame.
    components_of: Option<Extent>,
    thumbs: Vec<Option<Target<D>>>,
}

/// The one layout of a job, once its HUD is in: what was shown before stays until then.
pub const ONLY: usize = usize::MAX;

/// What the screen wants drawn.
#[derive(Clone, Copy, Debug)]
pub struct Wanted<'a> {
    /// The layout of the big picture; [`ONLY`] for the one being edited.
    pub selected: usize,
    /// The layout shown while that one is not in and nothing else was.
    pub instead: usize,
    pub picture: Extent,
    pub thumb: Extent,
    /// The gameplay ms to hold the big picture at, in the stretch; `None` plays it round.
    pub at_ms: Option<f64>,
    /// The size of a component's picture in the editor's list and what is behind it.
    pub component: Option<(Extent, Color)>,
    /// Where in the beatmap the music is, for the picture to go with; `None` lets it go
    /// round its stretch.
    pub music: Option<f64>,
    /// Where the selected layout's elements are now, when it is being edited.
    pub places: Option<&'a Places>,
}

/// How many times a picture `size` large on the screen is drawn larger, a side: small texts
/// come out sharp and lines smooth. The largest are as they are.
fn sharpness(size: Extent) -> u32 {
    if size.width <= 1600 { 2 } else { 1 }
}

fn times(size: Extent, by: u32) -> Extent {
    Extent::new(size.width * by, size.height * by)
}

fn target<D: Device>(device: &mut D, size: Extent) -> Option<Target<D>> {
    if size.is_empty() {
        return None;
    }
    let desc = RenderTargetDesc {
        size,
        format: TextureFormat::Rgba8,
    };
    let made = device.create_render_target(&desc).ok()?;
    Some((made, size))
}

fn set_bit(bits: u64, index: usize) -> u64 {
    if index < 64 { bits | 1 << index } else { bits }
}

fn has_bit(bits: u64, index: usize) -> bool {
    index < 64 && bits & (1 << index) != 0
}

impl<D: Device> Held<D> {
    /// Puts the HUD of layout `index` on the scene. Navigation.
    fn show(&mut self, index: usize, now_ns: u64) {
        if self.on_scene == Some(index) || index >= self.huds.len() {
            return;
        }
        self.take_back();
        self.stage.scene.swap_hud(&mut self.huds[index]);
        self.on_scene = Some(index);
        self.loaded = false;
        self.waiting_ns = now_ns;
    }

    /// Puts the HUDs on their way in place of the ones held, once that of `selected` has its
    /// images and glyphs.
    fn take_next(
        &mut self,
        device: &mut D,
        link: &mut PicturesLink,
        selected: usize,
        instead: usize,
        now_ns: u64,
    ) {
        let Some(next) = &mut self.next else { return };
        let selected = match selected {
            ONLY if next.huds.len() == 1 => 0,
            ONLY => instead,
            selected => selected,
        };
        let warm = match next.huds.get_mut(selected) {
            Some(part) => self.stage.scene.warm_hud(part, &mut self.gpu, device),
            None => true,
        };
        if !warm && now_ns.saturating_sub(next.since_ns) < MAX_WAIT_NS {
            return;
        }
        let Some(next) = self.next.take() else { return };
        self.take_back();
        let old = std::mem::replace(&mut self.huds, next.huds);
        free_huds(old, &mut self.gpu, device, &mut link.waste);
        self.job = next.job;
        self.placed = None;
        self.thumbs_done = 0;
        self.whole = None;
        link.progress.thumbs.store(0, Ordering::Release);
        link.progress.delivered.store(next.job, Ordering::Release);
    }

    /// Draws the next HUD of the list's components into `into`, a grid of `cell`s; whether
    /// one was drawn. Allocates: once per HUD.
    fn draw_components(
        &mut self,
        device: &mut D,
        into: &Target<D>,
        (cell, behind): (Extent, Color),
        progress: &Progress,
        now_ns: u64,
    ) -> bool {
        use slam_ui::hud_editor::COMPONENT_COLUMNS;
        let index = self.palette_done;
        let Some(part) = self.palette.get_mut(index) else {
            return false;
        };
        let scene = &mut self.stage.scene;
        let warm = scene.warm_hud(&mut part.hud, &mut self.gpu, device);
        if !warm && now_ns.saturating_sub(self.palette_ns) < MAX_WAIT_NS {
            return false;
        }
        self.palette_done += 1;
        self.palette_ns = now_ns;
        self.take_back();
        let part = &mut self.palette[index];
        let scene = &mut self.stage.scene;
        scene.swap_hud(&mut part.hud);
        let (target, size) = into;
        let mut elements: Vec<_> = part.elements.iter().map(|(_, e)| e.clone()).collect();
        // Twice, so that what comes in or rolls is there; the first time also tells how
        // large each is.
        self.snapshot.skip_available = true;
        scene.lay_out_hud(
            &mut self.gpu,
            device,
            *size,
            now_ns.saturating_sub(2_000_000_000),
            &self.snapshot,
        );
        let mut sizes = vec![None; elements.len()];
        for drawn in scene.drawn_hud().filter(|drawn| drawn.shows) {
            sizes[drawn.index] = Some(drawn.size);
        }
        let unit = slam_ui::hud_layout::unit_scale(size.width as f32, size.height as f32);
        let [w, h] = [cell.width as f32, cell.height as f32];
        let mut done = 0;
        for ((element, size), (number, _)) in elements.iter_mut().zip(&sizes).zip(&part.elements) {
            let Some([width, height]) = size else {
                element.visible = false;
                continue;
            };
            let at = [number % COMPONENT_COLUMNS, number / COMPONENT_COLUMNS];
            element.position = [
                (at[0] as f32 + 0.5) * w / unit,
                (at[1] as f32 + 0.5) * h / unit,
            ];
            let scale = (w * 0.92 / width)
                .min(h * 0.66 / height)
                .min(2.4 * w / 100.0);
            // A long bar would be thinner than a pixel.
            use slam_ui::hud_layout::ComponentKind as Kind;
            let bar = matches!(element.component, Kind::Health | Kind::HitErrorMeter);
            let thicker = if bar && *width > 6.0 * height {
                4.0
            } else {
                1.0
            };
            element.scale = [scale, (scale * thicker).min(h * 0.66 / height)];
            done = set_bit(done, *number);
        }
        scene.place_hud(&elements, 1.0);
        let first = (index == 0).then_some(behind);
        scene.draw_hud_alone(
            &mut self.gpu,
            device,
            target,
            first,
            *size,
            now_ns,
            &self.snapshot,
        );
        scene.swap_hud(&mut part.hud);
        progress.components.fetch_or(done, Ordering::AcqRel);
        true
    }

    /// Tells the update thread where the elements were drawn, when that changed. Does not
    /// allocate.
    fn report(&mut self, sharp: u32, to: &mut rtrb::Producer<Drawn>) {
        let mut drawn = Drawn {
            job: self.job,
            count: 0,
            elements: [DrawnElement::default(); MAX_HUD_ELEMENTS],
        };
        for (slot, element) in drawn.elements.iter_mut().zip(self.stage.scene.drawn_hud()) {
            // In the pixels of the screen, not of the sharper picture.
            let k = 1.0 / sharp as f32;
            *slot = DrawnElement {
                size: element.size.map(|v| v * k),
                origin: element.origin.map(|v| v * k),
                ..element
            };
            drawn.count += 1;
        }
        let same = self
            .reported
            .as_ref()
            .is_some_and(|old| old.job == drawn.job && old.elements() == drawn.elements());
        if !same && to.push(drawn).is_ok() {
            self.reported = Some(drawn);
        }
    }

    /// Puts the scene's own HUD back.
    fn take_back(&mut self) {
        if let Some(on) = self.on_scene.take()
            && let Some(part) = self.huds.get_mut(on)
        {
            self.stage.scene.swap_hud(part);
        }
    }

    fn draw(&mut self, device: &mut D, into: (&D::RenderTarget, Extent), at: f64) {
        // Another stretch counts from elsewhere.
        let shown_ms = self.stage.stretch.frames.origin() + at;
        if shown_ms < self.last_at {
            self.rewinds = self.rewinds.wrapping_add(1);
            self.stage.scene.settle_hud();
        }
        self.last_at = shown_ms;
        let Some(now_ns) = self.stage.stretch.frames.write(at, &mut self.snapshot) else {
            return;
        };
        self.snapshot.restarts = self.snapshot.restarts.wrapping_add(self.rewinds);
        self.stage.scene.draw_into(
            &mut self.gpu,
            device,
            into.0,
            into.1,
            now_ns,
            &self.snapshot,
        );
    }

    /// The gameplay ms to draw at `now_ns` for the music heard at `music`: told once a tick
    /// of the update thread, it would make the picture shake.
    fn music_clock(&mut self, music: Option<f64>, now_ns: u64) -> Option<f64> {
        self.leaving = false;
        let since = self.clock.map(|(ms, at_ns)| {
            let gone = now_ns.saturating_sub(at_ns) as f64 / 1e6;
            (ms, gone)
        });
        let ms = match (music, since) {
            (Some(music), None) => music,
            (Some(music), Some((ms, gone))) => {
                let behind = music - (ms + gone);
                if (-JUMP_MS..JUMP_MS).contains(&behind) {
                    ms + (gone + behind * 0.05).max(0.0)
                } else if (-BACK_MS..0.0).contains(&behind) {
                    // The music stopped: a step back would start the HUD over.
                    ms
                } else if (0.0..BACK_MS).contains(&behind) {
                    // Told late: it catches up.
                    ms + gone + behind.min(gone)
                } else if self.light <= 0.0 {
                    music
                } else {
                    // It goes on where it is until it is dark.
                    self.leaving = true;
                    ms + gone
                }
            }
            // On its way elsewhere, it is not heard for a moment.
            (None, Some((ms, gone))) if now_ns.saturating_sub(self.heard_ns) < GAP_NS => ms + gone,
            (None, _) => {
                self.clock = None;
                return None;
            }
        };
        if music.is_some() {
            self.heard_ns = now_ns;
        }
        self.clock = Some((ms, now_ns));
        Some(ms)
    }

    /// Moves the light towards dark or full, at once when the picture is held.
    fn follow_light(&mut self, dark: bool, whole: bool, now_ns: u64) {
        // After a wait it still comes in slowly.
        let gone = (now_ns.saturating_sub(self.lit_ns) as f64 / 1e6).min(50.0);
        self.lit_ns = now_ns;
        let step = if dark {
            -gone / DARKEN_MS
        } else {
            gone / LIGHTEN_MS
        };
        self.light = match whole {
            true => 1.0,
            false => (self.light + step as f32).clamp(0.0, 1.0),
        };
        let eased = self.light * self.light * (3.0 - 2.0 * self.light);
        self.stage.scene.set_reveal(eased, 1.0);
    }

    /// Puts the coming stretch in place of the one held when `music`, the place to show (if
    /// not just any), is in it, or is not in the one held.
    fn take_coming(&mut self, music: Option<f64>, link: &mut PicturesLink) {
        let covers = |stretch: &Stretch, ms: f64| {
            let [from, to] = stretch.frames.span().map(|at| stretch.frames.origin() + at);
            (from..=to).contains(&ms)
        };
        let due = |coming: &Stretch| {
            music.is_none_or(|ms| covers(coming, ms) || !covers(&self.stage.stretch, ms))
        };
        if let Some(coming) = self.coming.take_if(|coming| due(coming)) {
            let old = std::mem::replace(&mut self.stage.stretch, coming);
            self.started_ns = None;
            let _ = link.waste.push(Waste::Stretch(old));
        }
    }

    /// Whether what was drawn last had all its images and glyphs, or waited long enough.
    fn settled(&mut self, now_ns: u64) -> bool {
        self.loaded = self.loaded
            || self.stage.scene.loaded()
            || now_ns.saturating_sub(self.waiting_ns) >= MAX_WAIT_NS;
        self.loaded
    }
}

impl<D: Device> Pictures<D> {
    pub fn new(link: PicturesLink) -> Pictures<D> {
        Pictures {
            link,
            held: None,
            picture: None,
            picture_size: None,
            sharp: 1,
            components: None,
            components_of: None,
            thumbs: Vec::new(),
        }
    }

    /// Draws what `wanted` asks for at `now_ns`, or lets everything go when nothing is.
    /// Allocates only as a scene or HUD comes or goes, or a size changes. Call it with no
    /// pass of the frame begun that must survive: it ends on the surface.
    pub fn frame(&mut self, device: &mut D, wanted: Option<Wanted<'_>>, now_ns: u64) {
        while let Ok(delivery) = self.link.deliveries.pop() {
            self.take(device, delivery, now_ns);
        }
        let Some(wanted) = wanted else {
            // On its way in, the screen may not be in the drawn snapshot yet.
            if self.link.progress.closed.load(Ordering::Acquire) {
                self.clear(device);
            }
            return;
        };
        if self.picture_size != Some(wanted.picture) {
            self.picture_size = Some(wanted.picture);
            if let Some((old, _)) = self.picture.take() {
                device.destroy_render_target(old);
            }
            self.sharp = sharpness(wanted.picture);
            self.picture = target(device, times(wanted.picture, self.sharp));
        }
        let Some(held) = &mut self.held else { return };
        // The editor has none, but the screen under it still shows its own as it goes.
        let thumbs = wanted.selected != ONLY;
        if thumbs
            && self
                .thumbs
                .iter()
                .flatten()
                .any(|(_, has)| *has != wanted.thumb)
        {
            for (old, _) in self.thumbs.drain(..).flatten() {
                device.destroy_render_target(old);
            }
            held.thumbs_done = 0;
            self.link.progress.thumbs.store(0, Ordering::Release);
        }
        held.take_next(
            device,
            &mut self.link,
            wanted.selected,
            wanted.instead,
            now_ns,
        );
        let edited = wanted.selected == ONLY;
        let selected = match edited {
            true if held.huds.len() == 1 => 0,
            true => held.on_scene.unwrap_or(wanted.instead),
            false => wanted.selected,
        };
        let ready = self.link.progress.ready.load(Ordering::Relaxed);
        let count = held.huds.len().min(MAX_THUMBS);
        // The big picture first, then the thumbnails, a layout at a time.
        let first = ready && held.whole == Some(selected) && !edited && held.light >= 1.0;
        let next = (0..count).find(|i| !has_bit(held.thumbs_done, *i));
        if let (true, Some(index)) = (first, next) {
            if self.thumbs.len() < count {
                self.thumbs.resize_with(count, || None);
            }
            if self.thumbs[index].is_none() {
                let sharp = sharpness(wanted.thumb);
                self.thumbs[index] = target(device, times(wanted.thumb, sharp))
                    .map(|(made, _)| (made, wanted.thumb));
            }
            held.show(index, now_ns);
            held.stage.scene.set_reveal(1.0, 1.0);
            let [from, to] = held.stage.stretch.frames.span();
            if let Some((into, size)) = &self.thumbs[index] {
                let size = times(*size, sharpness(*size));
                held.draw(device, (into, size), (from + to) / 2.0);
            }
            if held.settled(now_ns) {
                held.thumbs_done = set_bit(held.thumbs_done, index);
                self.link
                    .progress
                    .thumbs
                    .store(held.thumbs_done, Ordering::Release);
            }
            return;
        }
        held.show(selected, now_ns);
        if let Some(places) = wanted.places
            && held.huds.len() == 1
            && held.placed != Some(places.revision)
        {
            held.placed = Some(places.revision);
            let scene = &mut held.stage.scene;
            scene.place_hud(&places.elements, places.game_scale);
        }
        let music = wanted.music.filter(|_| wanted.at_ms.is_none());
        if wanted.at_ms.is_some() {
            held.clock = None;
        }
        let music = held.music_clock(music, now_ns);
        held.take_coming(wanted.at_ms.or(music), &mut self.link);
        let [from, to] = held.stage.stretch.frames.span();
        let length = (to - from).max(1.0);
        let at = match wanted.at_ms.or(music) {
            Some(at) => {
                let at = (at - held.stage.stretch.frames.origin()).clamp(from, to);
                // It plays on from here.
                held.started_ns = Some(now_ns.saturating_sub(((at - from) * 1e6) as u64));
                at
            }
            None => {
                let started = *held.started_ns.get_or_insert(now_ns);
                from + (now_ns.saturating_sub(started) as f64 / 1e6) % length
            }
        };
        let origin = held.stage.stretch.frames.origin();
        let shown_ms = origin + at;
        // Towards the end of what there is, and where nothing is recorded yet, it is dark.
        let left = match music {
            Some(ms) => origin + to - ms,
            None => to - at,
        };
        let early = music.is_some_and(|ms| ms < origin + from);
        let whole = wanted.at_ms.is_some();
        // A loop too short for it does not fade.
        let fades = music.is_some() || length > 2.0 * (DARKEN_MS + LIGHTEN_MS);
        let dark = !whole && (held.leaving || early || fades && left < DARKEN_MS);
        held.follow_light(dark, whole, now_ns);
        let progress = &self.link.progress;
        progress.at_ms.store(shown_ms.to_bits(), Ordering::Relaxed);
        for (slot, ms) in [(&progress.from_ms, from), (&progress.to_ms, to)] {
            slot.store((origin + ms).to_bits(), Ordering::Relaxed);
        }
        progress
            .length_ms
            .store(held.stage.stretch.length_ms.to_bits(), Ordering::Relaxed);
        if let Some(into) = &self.picture {
            held.draw(device, (&into.0, into.1), at);
        }
        if wanted.places.is_some() && held.huds.len() == 1 {
            held.report(self.sharp, &mut self.link.drawn);
        }
        // The scene loads unseen, as a play's.
        let settled = held.settled(now_ns);
        if let Some((cell, behind)) = wanted.component.filter(|(cell, _)| !cell.is_empty()) {
            if self.components_of != Some(cell) {
                self.components_of = Some(cell);
                if let Some(((old, _), _)) = self.components.take() {
                    device.destroy_render_target(old);
                }
                let rows = slam_ui::hud_editor::component_rows() as u32;
                let columns = slam_ui::hud_editor::COMPONENT_COLUMNS as u32;
                let cell_size = times(cell, sharpness(cell));
                let grid = Extent::new(cell_size.width * columns, cell_size.height * rows);
                self.components = target(device, grid).map(|made| (made, cell));
                self.link.progress.components.store(0, Ordering::Release);
                held.palette_done = 0;
            }
            // One a frame, after the picture.
            if settled
                && let Some((into, cell)) = &self.components
                && held.draw_components(
                    device,
                    into,
                    (times(*cell, sharpness(*cell)), behind),
                    &self.link.progress,
                    now_ns,
                )
            {
                // The picture's own HUD goes back on the scene.
                held.show(selected, now_ns);
                held.loaded = true;
            }
        }
        if settled {
            held.whole = Some(selected);
            if !ready {
                self.link.progress.ready.store(true, Ordering::Release);
            }
        }
    }

    fn take(&mut self, device: &mut D, delivery: Delivery, now_ns: u64) {
        let Delivery {
            id,
            stage,
            stretch,
            huds,
            palette,
        } = delivery;
        if palette.is_some() {
            self.link.progress.components.store(0, Ordering::Release);
        }
        if let Some(mut stage) = stage {
            // Before the job is told to be there.
            let length = stage.stretch.length_ms.to_bits();
            self.link
                .progress
                .length_ms
                .store(length, Ordering::Relaxed);
            self.retire(device);
            let gpu = stage.scene.start(device, Duration::ZERO, None);
            self.link.progress.ready.store(false, Ordering::Release);
            self.held = Some(Held {
                stage,
                gpu,
                huds: huds.unwrap_or_default(),
                on_scene: None,
                snapshot: Box::default(),
                started_ns: None,
                coming: None,
                clock: None,
                heard_ns: 0,
                light: 0.0,
                lit_ns: now_ns,
                leaving: false,
                last_at: f64::NEG_INFINITY,
                rewinds: 0,
                waiting_ns: now_ns,
                loaded: false,
                thumbs_done: 0,
                palette: palette.unwrap_or_default(),
                palette_done: 0,
                palette_ns: now_ns,
                next: None,
                job: id,
                placed: None,
                whole: None,
                reported: None,
            });
        } else if let Some(held) = &mut self.held {
            if let Some(stretch) = stretch
                && let Some(older) = held.coming.replace(stretch)
            {
                let _ = self.link.waste.push(Waste::Stretch(older));
            }
            if let Some(palette) = palette {
                let old = std::mem::replace(&mut held.palette, palette);
                (held.palette_done, held.palette_ns) = (0, now_ns);
                let old = old.into_iter().map(|part| part.hud).collect();
                free_huds(old, &mut held.gpu, device, &mut self.link.waste);
            }
            let Some(huds) = huds else {
                // The HUDs held, or on their way, are this job's too.
                match &mut held.next {
                    Some(next) => next.job = id,
                    None => {
                        held.job = id;
                        self.link.progress.delivered.store(id, Ordering::Release);
                    }
                }
                return;
            };
            let next = Next {
                job: id,
                huds,
                // One change after another still shows one of them in the end.
                since_ns: held.next.as_ref().map_or(now_ns, |next| next.since_ns),
            };
            if let Some(older) = held.next.replace(next) {
                free_huds(older.huds, &mut held.gpu, device, &mut self.link.waste);
            }
            return;
        } else {
            let palette = palette.into_iter().flatten().map(|part| part.hud);
            let huds = huds.into_iter().flatten().chain(palette).collect();
            let _ = self.link.waste.push(Waste::Huds(huds));
            if let Some(stretch) = stretch {
                let _ = self.link.waste.push(Waste::Stretch(stretch));
            }
        }
        self.link.progress.thumbs.store(0, Ordering::Release);
        self.link.progress.delivered.store(id, Ordering::Release);
    }

    fn retire(&mut self, device: &mut D) {
        if let Some(mut held) = self.held.take() {
            held.take_back();
            if let Some(next) = held.next.take() {
                let _ = self.link.waste.push(Waste::Huds(next.huds));
            }
            let palette = held.palette.drain(..).map(|part| part.hud).collect();
            let _ = self.link.waste.push(Waste::Huds(palette));
            held.gpu.destroy(device);
            if let Some(coming) = held.coming.take() {
                let _ = self.link.waste.push(Waste::Stretch(coming));
            }
            let _ = self.link.waste.push(Waste::Stage(held.stage));
            let _ = self.link.waste.push(Waste::Huds(held.huds));
        }
    }

    /// The grid of the components' pictures, if there is one.
    pub fn components<'a>(&'a self, device: &D) -> Option<&'a D::Texture> {
        let ((target, _), _) = self.components.as_ref()?;
        Some(device.render_target_texture(target))
    }

    /// Frees the scene and the pictures.
    pub fn clear(&mut self, device: &mut D) {
        self.retire(device);
        self.picture_size = None;
        self.components_of = None;
        self.link.progress.components.store(0, Ordering::Release);
        if let Some(((old, _), _)) = self.components.take() {
            device.destroy_render_target(old);
        }
        for (old, _) in self
            .picture
            .take()
            .into_iter()
            .chain(self.thumbs.drain(..).flatten())
        {
            device.destroy_render_target(old);
        }
        self.link.progress.ready.store(false, Ordering::Release);
    }

    /// The big picture's texture.
    pub fn picture<'a>(&'a self, device: &D) -> Option<&'a D::Texture> {
        self.picture
            .as_ref()
            .map(|(target, _)| device.render_target_texture(target))
    }

    /// The thumbnail of layout `index`.
    pub fn thumb<'a>(&'a self, device: &D, index: usize) -> Option<&'a D::Texture> {
        self.thumbs
            .get(index)?
            .as_ref()
            .map(|(target, _)| device.render_target_texture(target))
    }
}

#[cfg(test)]
mod tests;
