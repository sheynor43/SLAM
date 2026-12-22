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
use slam_play::hud::HudLabels;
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
    /// The play's settings; the skin is the one to show the layouts with.
    pub options: PlayOptions,
    pub sample_rate: u32,
    pub layouts: Vec<Shown>,
    /// Goes up when the layouts' files change.
    pub revision: u64,
}

impl Job {
    /// Whether the scene made for `self` serves `other` too: only the HUDs differ.
    fn same_scene(&self, other: &Job) -> bool {
        self.map == other.map
            && self.start_ms == other.start_ms
            && self.options == other.options
            && self.sample_rate == other.sample_rate
    }
}

/// A scene with the recorded stretch.
struct Stage {
    scene: PlayScene,
    frames: Arc<PreviewFrames>,
}

/// What the thread hands the draw thread. `None` in `stage`: the held scene stays.
struct Delivery {
    id: u64,
    stage: Option<Box<Stage>>,
    huds: Vec<HudPart>,
}

/// What the draw thread gives back to be freed.
#[allow(dead_code)]
enum Waste {
    Stage(Box<Stage>),
    Huds(Vec<HudPart>),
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
    /// The newest job that failed.
    failed: AtomicU64,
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
    /// Goes up with every job that needs another scene; `wanted` names the last.
    scene: u64,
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
        }
    }

    /// Asks for `job` unless it is the last one asked for.
    pub fn show(&mut self, job: Job) {
        let Some(jobs) = &self.jobs else { return };
        if self.asked.as_ref() == Some(&job) {
            return;
        }
        self.id += 1;
        if !self.asked.as_ref().is_some_and(|old| old.same_scene(&job)) {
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

    pub fn stand(&self) -> Stand {
        if self.asked.is_none() || self.progress.failed.load(Ordering::Acquire) == self.id {
            return Stand::Nothing;
        }
        // The last job's picture stays on show while only its HUDs are made again.
        if !self.progress.ready.load(Ordering::Acquire) {
            return Stand::Working;
        }
        let current = self.progress.delivered.load(Ordering::Acquire) == self.id;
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
        },
        PicturesLink {
            deliveries,
            waste,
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
    /// The job whose scene the draw thread has, and the maker of its HUDs.
    made: Option<(Job, HudMaker)>,
    /// The stretch last recorded, and what it was recorded of.
    recorded: Option<(PathBuf, f64, slam_osu::RulesProfile, Arc<PreviewFrames>)>,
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
        let mut stage = None;
        if self
            .made
            .as_ref()
            .is_none_or(|(made, _)| !made.same_scene(&job))
        {
            self.made = None;
            let Some((made, maker)) = self.stage(scene, &job, &labels)? else {
                return Ok(());
            };
            stage = Some(Box::new(made));
            self.made = Some((job.clone(), maker));
        }
        let Some((made, maker)) = &mut self.made else {
            return Err("no scene".to_owned());
        };
        made.layouts.clone_from(&job.layouts);
        let huds = job
            .layouts
            .iter()
            .map(|shown| {
                let (elements, sprites) = elements(&self.config, &job.options, shown);
                maker.part(&elements, sprites.as_deref(), &labels)
            })
            .collect();
        let mut delivery = Delivery { id, stage, huds };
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
    ) -> Result<Option<(Stage, HudMaker)>, String> {
        let profile = job.options.rules;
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
        let known = self.recorded.as_ref().filter(|(map, start, of, _)| {
            *map == job.map && *start == job.start_ms && *of == profile
        });
        let frames = if let Some((.., frames)) = known {
            Arc::clone(frames)
        } else {
            let layout = slam_play::PlayfieldLayout::new(1024.0, 768.0);
            let mut play = OfflinePlay::replay(&beatmap, &mods, profile, sounds, layout, None);
            play.set_live_pp(crate::play::live_pp::at_once(&beatmap_bytes, &mods));
            let span = stretch(&beatmap, job.start_ms);
            let wanted = &self.wanted;
            let stale = || wanted.load(Ordering::Relaxed) != number;
            let frames = record(&mut play, span, span[0], mods.true_gameplay_rate(), &stale);
            if stale() {
                return Ok(None);
            }
            if frames.is_empty() {
                return Err("the play did not reach the stretch".to_owned());
            }
            let frames = Arc::new(frames);
            self.recorded = Some((job.map.clone(), job.start_ms, profile, Arc::clone(&frames)));
            frames
        };
        Ok(Some((Stage { scene, frames }, maker)))
    }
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

/// The part of `beatmap` to play, from `start_ms` or, when negative, from two fifths of the
/// way; moved back when the beatmap ends in it.
fn stretch(beatmap: &slam_osu::Beatmap, start_ms: f64) -> [f64; 2] {
    let first = beatmap.hit_objects.first().map_or(0.0, |o| o.start_time);
    let last = beatmap.hit_objects.last().map_or(0.0, |o| o.start_time);
    let wish = if start_ms < 0.0 {
        first + 0.4 * (last - first)
    } else {
        start_ms
    };
    let from = wish.min(last - STRETCH_MS).max(first);
    [from, from + STRETCH_MS]
}

/// The draw thread's end of the channel.
pub struct PicturesLink {
    deliveries: rtrb::Consumer<Delivery>,
    waste: rtrb::Producer<Waste>,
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
    /// Each time around counts as a restart: the cursor's trail starts over.
    rewinds: u32,
    /// The images and glyphs of the HUD on the scene are waited for since then.
    waiting_ns: u64,
    loaded: bool,
    /// Layouts with a thumbnail, a bit each.
    thumbs_done: u64,
    /// The layout the big picture was last seen whole with: the thumbnails wait for it.
    whole: Option<usize>,
}

type Target<D> = (<D as Device>::RenderTarget, Extent);

/// The draw thread's side: the held scene and the pictures drawn from it.
pub struct Pictures<D: Device> {
    link: PicturesLink,
    held: Option<Held<D>>,
    picture: Option<Target<D>>,
    /// The size `picture` was last made for, even when making it failed.
    picture_size: Option<Extent>,
    thumbs: Vec<Option<Target<D>>>,
}

/// What the screen wants drawn.
#[derive(Clone, Copy, Debug)]
pub struct Wanted {
    /// The layout of the big picture.
    pub selected: usize,
    pub picture: Extent,
    pub thumb: Extent,
    /// The place in the stretch to hold the big picture at, ms; `None` plays it round.
    pub at_ms: Option<f64>,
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

    /// Puts the scene's own HUD back.
    fn take_back(&mut self) {
        if let Some(on) = self.on_scene.take()
            && let Some(part) = self.huds.get_mut(on)
        {
            self.stage.scene.swap_hud(part);
        }
    }

    fn draw(&mut self, device: &mut D, into: &Target<D>, at: f64) {
        if at < self.last_at {
            self.rewinds = self.rewinds.wrapping_add(1);
            self.stage.scene.settle_hud();
        }
        self.last_at = at;
        let Some(now_ns) = self.stage.frames.write(at, &mut self.snapshot) else {
            return;
        };
        self.snapshot.restarts = self.snapshot.restarts.wrapping_add(self.rewinds);
        self.stage.scene.draw_into(
            &mut self.gpu,
            device,
            &into.0,
            into.1,
            now_ns,
            &self.snapshot,
        );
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
            thumbs: Vec::new(),
        }
    }

    /// Draws what `wanted` asks for at `now_ns`, or lets everything go when nothing is.
    /// Allocates only as a scene or HUD comes or goes, or a size changes. Call it with no
    /// pass of the frame begun that must survive: it ends on the surface.
    pub fn frame(&mut self, device: &mut D, wanted: Option<Wanted>, now_ns: u64) {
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
            self.picture = target(device, wanted.picture);
            self.link.progress.ready.store(false, Ordering::Release);
        }
        let Some(held) = &mut self.held else { return };
        if self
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
        let ready = self.link.progress.ready.load(Ordering::Relaxed);
        let count = held.huds.len().min(MAX_THUMBS);
        // The big picture first, then the thumbnails, a layout at a time.
        let first = ready && held.whole == Some(wanted.selected);
        let next = (0..count).find(|i| !has_bit(held.thumbs_done, *i));
        if let (true, Some(index)) = (first, next) {
            if self.thumbs.len() < count {
                self.thumbs.resize_with(count, || None);
            }
            if self.thumbs[index].is_none() {
                self.thumbs[index] = target(device, wanted.thumb);
            }
            held.show(index, now_ns);
            let [from, to] = held.stage.frames.span();
            if let Some(into) = &self.thumbs[index] {
                held.draw(device, into, (from + to) / 2.0);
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
        held.show(wanted.selected, now_ns);
        let started = *held.started_ns.get_or_insert(now_ns);
        let [from, to] = held.stage.frames.span();
        let length = (to - from).max(1.0);
        let at = match wanted.at_ms {
            Some(at) => from + at.clamp(0.0, length),
            None => from + (now_ns.saturating_sub(started) as f64 / 1e6) % length,
        };
        if let Some(into) = &self.picture {
            held.draw(device, into, at);
        }
        // The scene loads unseen, as a play's.
        if held.settled(now_ns) {
            held.whole = Some(wanted.selected);
            if !ready {
                self.link.progress.ready.store(true, Ordering::Release);
            }
        }
    }

    fn take(&mut self, device: &mut D, delivery: Delivery, now_ns: u64) {
        let Delivery { id, stage, huds } = delivery;
        if let Some(mut stage) = stage {
            self.retire(device);
            let gpu = stage.scene.start(device, Duration::ZERO, None);
            self.link.progress.ready.store(false, Ordering::Release);
            self.held = Some(Held {
                stage,
                gpu,
                huds,
                on_scene: None,
                snapshot: Box::default(),
                started_ns: None,
                last_at: f64::NEG_INFINITY,
                rewinds: 0,
                waiting_ns: now_ns,
                loaded: false,
                thumbs_done: 0,
                whole: None,
            });
        } else if let Some(held) = &mut self.held {
            held.take_back();
            let old = std::mem::replace(&mut held.huds, huds);
            for part in &old {
                part.release(&mut held.gpu, device);
            }
            held.thumbs_done = 0;
            held.whole = None;
            let _ = self.link.waste.push(Waste::Huds(old));
        } else {
            let _ = self.link.waste.push(Waste::Huds(huds));
        }
        self.link.progress.thumbs.store(0, Ordering::Release);
        self.link.progress.delivered.store(id, Ordering::Release);
    }

    fn retire(&mut self, device: &mut D) {
        if let Some(mut held) = self.held.take() {
            held.take_back();
            held.gpu.destroy(device);
            let _ = self.link.waste.push(Waste::Stage(held.stage));
            let _ = self.link.waste.push(Waste::Huds(held.huds));
        }
    }

    /// Frees the scene and the pictures.
    pub fn clear(&mut self, device: &mut D) {
        self.retire(device);
        self.picture_size = None;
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
