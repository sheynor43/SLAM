//! The skin preview strip of the settings panel (ADR-0210): the selected skin's hit circles,
//! judgements and cursor drawn over the space the screen reserves above the skin row.
//!
//! Like the ranking screen's images (ADR-0158) there are three ends: the update thread's
//! [`PreviewLink`] asks for the images of the skin (and profile) while the panel is open; the
//! `slam-skin-preview` thread reads the skin chain and queues the images on its own texture
//! loader; the draw thread's [`PreviewView`] uploads them and draws them over the strip.
//!
//! The prepared sets crossfade when the selection changes. Images absent from both skins
//! are left out.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::Thread;
use std::time::Duration;

use slam_play::circles::CircleSkinConfig;
use slam_render::Blend;
use slam_render::hal::{Color, Device};
use slam_render::shape::ShapeBatch;
use slam_render::sprite::Sprite;
use slam_render::textures::Textures;
use slam_render::upload::{
    TextureHandle, TextureLoaderConfig, TextureRequests, TextureState, TextureUploads,
    texture_loader,
};
use slam_skin::{AnimationOptions, Skin, SkinChain, SkinSource};
use slam_ui::menu::Rect;
use slam_ui::settings_screen::StripPlacement;
use slam_ui::skin_osd::CirclePlace;

use crate::menu_cursor::{CursorShown, SkinImage, cursor_files, reached};
use crate::ranking_skin::read_image;
use crate::skin_profiles::ProfileChoice;

/// Images of the strip: a circle with its overlay, the approach circle, two numbers, four
/// judgements and the cursor with its middle and trail.
pub const IMAGES: usize = 13;
/// Textures of the loader: one set on screen and one on its way.
pub const MAX_PREVIEW_TEXTURES: u32 = 2 * IMAGES as u32;
/// Shapes one frame of the strip writes at most.
pub const MAX_PREVIEW_SHAPES: usize = 1 + 2 * 3 + 4 + TRAIL_PARTS + 2;
/// Both lists may be rendered in a page transition, each with a skin change in progress.
pub const MAX_PREVIEW_TRANSITION_SHAPES: usize = 4 * MAX_PREVIEW_SHAPES;

const RING: usize = 16;
const PARK: Duration = Duration::from_millis(100);

/// The height the strip's layout is drawn for, in the units below.
const REFERENCE_HEIGHT: f32 = 132.0;
/// Hit circle diameter, in strip units (a circle texture of 128 display units fits it).
const CIRCLE: f32 = 64.0;
/// The approach circle's size against the circle's.
const APPROACH: f32 = 1.44;
/// Where the circles' centres are from the strip's left edge, and their height.
const CIRCLE_X: [f32; 2] = [69.0, 159.0];
const CIRCLE_Y: f32 = 66.0;
/// The judgements' centres from the strip's left edge and top: 300, 100, 50, miss.
const JUDGEMENTS: [[f32; 2]; 4] = [[244.0, 47.0], [309.0, 47.0], [236.0, 88.0], [303.0, 85.0]];
/// The box a judgement is fitted in.
const JUDGEMENT_BOX: [f32; 2] = [54.0, 34.0];
/// The cursor's place from the strip's right edge and top, and where its trail starts.
const CURSOR: [f32; 2] = [47.0, 58.0];
const TRAIL_START: [f32; 2] = [102.0, 98.0];
const CURSOR_BOX: f32 = 26.0;
const TRAIL_BOX: f32 = 13.0;
/// Trail images, from the oldest, and how opaque each is.
const TRAIL_PARTS: usize = 5;
const TRAIL_ALPHA: [f32; TRAIL_PARTS] = [0.15, 0.3, 0.45, 0.6, 0.8];

/// What the loader reads: the skin folder and the profile chosen over it. Shared by the
/// link and the thread; a new `Arc` loads again (a reload, ADR-0200).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewWish {
    pub skin: Option<Arc<Path>>,
    /// The name of the profile in the settings, to tell a new choice from the same one.
    pub profile_name: Option<String>,
    pub profile: Option<ProfileChoice>,
}

/// The skin's images as the draw thread gets them.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct PreviewSkin {
    /// Whether the thread answered: until then the images are on their way.
    pub loaded: bool,
    pub circle: Option<SkinImage>,
    pub overlay: Option<SkinImage>,
    pub approach: Option<SkinImage>,
    /// The numbers 1 and 2 of the hit circle font.
    pub digits: [Option<SkinImage>; 2],
    /// `hit300`, `hit100`, `hit50`, `hit0`.
    pub judgements: [Option<SkinImage>; 4],
    pub cursor: Option<SkinImage>,
    pub middle: Option<SkinImage>,
    pub trail: Option<SkinImage>,
    /// The first two combo colours, straight alpha.
    pub combo: [[f32; 4]; 2],
    /// `HitCircleOverlayAboveNumber`.
    pub overlay_above_number: bool,
    /// `CursorCentre`.
    pub cursor_centre: bool,
}

impl PreviewSkin {
    fn images(&self) -> impl Iterator<Item = SkinImage> + '_ {
        [
            self.circle,
            self.overlay,
            self.approach,
            self.digits[0],
            self.digits[1],
            self.judgements[0],
            self.judgements[1],
            self.judgements[2],
            self.judgements[3],
            self.cursor,
            self.middle,
            self.trail,
        ]
        .into_iter()
        .flatten()
    }

    fn handles(&self) -> impl Iterator<Item = TextureHandle> + '_ {
        self.images().map(|image| image.handle)
    }
}

/// `colours[index % len]` as straight-alpha floats; a zero alpha counts as opaque, as for
/// the combo colours of a play.
fn combo_colour(chain: &SkinChain, index: usize) -> [f32; 4] {
    let colours = chain.skin(SkinSource::User).combo_colours();
    let Some(c) = colours.get(index % colours.len().max(1)) else {
        return [1.0; 4];
    };
    let a = if c.a == 0 { 255 } else { c.a };
    [c.r, c.g, c.b, a].map(|v| f32::from(v) / 255.0)
}

/// Queues the strip's images of `chain` on `requests`; the handles come back at once.
pub(crate) fn load_chain(requests: &mut TextureRequests, chain: &SkinChain) -> PreviewSkin {
    let file = |name: &str| chain.texture(name).map(|t| (t.value.path, t.value.scale));
    let first_frame = |name: &str| {
        let options = AnimationOptions {
            animatable: true,
            ..AnimationOptions::default()
        };
        let animation = chain.animation(name, options)?;
        animation
            .value
            .frames
            .first()
            .map(|t| (t.path.clone(), t.scale))
    };
    let numbers = chain.element("combo-numbers");
    let prefix = numbers
        .config(|s| s.setting("HitCirclePrefix").map(str::to_owned))
        .map_or_else(|| "default".to_owned(), |f| f.value);
    let digit = |d: u8| {
        numbers
            .texture(&format!("{prefix}-{d}"))
            .map(|t| (t.value.path, t.value.scale))
    };
    let cursor = cursor_files(chain);
    let load = |requests: &mut TextureRequests, file: Option<(std::path::PathBuf, f32)>| {
        read_image(requests, &file)
    };
    PreviewSkin {
        loaded: true,
        circle: load(requests, file("hitcircle")),
        overlay: load(requests, first_frame("hitcircleoverlay")),
        approach: load(requests, file("approachcircle")),
        digits: [1, 2].map(|d| load(requests, digit(d))),
        judgements: ["hit300", "hit100", "hit50", "hit0"]
            .map(|name| load(requests, first_frame(name))),
        cursor: load(requests, cursor.cursor),
        middle: load(requests, cursor.middle),
        trail: load(requests, cursor.trail),
        combo: [combo_colour(chain, 0), combo_colour(chain, 1)],
        overlay_above_number: CircleSkinConfig::new(chain).overlay_above_number,
        cursor_centre: cursor.config.centre,
    }
}

fn load_wish(requests: &mut TextureRequests, wish: &PreviewWish) -> PreviewSkin {
    let chain = crate::default_skin::dir()
        .and_then(|dir| Skin::load_default(&dir).map_err(|e| e.to_string()))
        .map(|default| {
            crate::skin_profiles::user_chain(wish.profile.as_ref(), wish.skin.as_deref(), default)
        });
    match chain {
        Ok(chain) => load_chain(requests, &chain),
        Err(e) => {
            tracing::warn!("skin preview: {e}");
            PreviewSkin {
                loaded: true,
                ..PreviewSkin::default()
            }
        }
    }
}

// ---- Loader thread ----

enum Command {
    Load {
        generation: u32,
        wish: Arc<PreviewWish>,
    },
    Release(TextureHandle),
}

struct Reply {
    generation: u32,
    skin: PreviewSkin,
}

fn run(
    mut requests: TextureRequests,
    mut commands: rtrb::Consumer<Command>,
    mut replies: rtrb::Producer<Reply>,
) {
    loop {
        let mut load = None;
        while let Ok(command) = commands.pop() {
            match command {
                Command::Release(handle) => {
                    // A full queue loses the release: the texture stays until the exit.
                    let _ = requests.release(handle);
                }
                Command::Load { generation, wish } => load = Some((generation, wish)),
            }
        }
        if let Some((generation, wish)) = load {
            let skin = load_wish(&mut requests, &wish);
            if let Err(rtrb::PushError::Full(reply)) = replies.push(Reply { generation, skin }) {
                for handle in reply.skin.handles() {
                    let _ = requests.release(handle);
                }
            }
        }
        if commands.is_abandoned() {
            return;
        }
        std::thread::park_timeout(PARK);
    }
}

/// A texture the loader may free once `after` (`None`: at once) has been drawn.
#[derive(Clone, Copy)]
struct Retiring {
    handle: TextureHandle,
    after: Option<u32>,
}

/// The update thread's end. Neither blocks nor allocates.
///
/// One visible set and one replacement may be resident (ADR-0224). The draw thread
/// acknowledges the replacement once it no longer samples the previous set.
pub struct PreviewLink {
    commands: rtrb::Producer<Command>,
    replies: rtrb::Consumer<Reply>,
    thread: Thread,
    shown: Arc<AtomicU32>,
    seq: u32,
    generation: u32,
    loading: bool,
    asked: Option<Arc<PreviewWish>>,
    published: Option<Arc<PreviewWish>>,
    current: PreviewSkin,
    retiring: [Option<Retiring>; MAX_PREVIEW_TEXTURES as usize],
}

/// Starts the loader thread `slam-skin-preview` and returns the update thread's end, the draw
/// thread's uploads and acknowledgement, and the thread's handle (it ends once the link is
/// dropped).
pub fn spawn(
    config: &TextureLoaderConfig,
) -> std::io::Result<(
    PreviewLink,
    TextureUploads,
    CursorShown,
    std::thread::JoinHandle<()>,
)> {
    let config = TextureLoaderConfig {
        max_textures: MAX_PREVIEW_TEXTURES,
        request_capacity: 4 * IMAGES,
        job_capacity: 2,
        ..*config
    };
    let (requests, uploads) = texture_loader(&config)?;
    let (commands, commands_rx) = rtrb::RingBuffer::new(RING);
    let (replies_tx, replies) = rtrb::RingBuffer::new(4);
    let thread = std::thread::Builder::new()
        .name("slam-skin-preview".into())
        .spawn(move || run(requests, commands_rx, replies_tx))?;
    let shown = CursorShown::default();
    Ok((
        PreviewLink {
            commands,
            replies,
            thread: thread.thread().clone(),
            shown: shown.share(),
            seq: 0,
            generation: 0,
            loading: false,
            asked: None,
            published: None,
            current: PreviewSkin::default(),
            retiring: [None; MAX_PREVIEW_TEXTURES as usize],
        },
        uploads,
        shown,
        thread,
    ))
}

impl PreviewLink {
    /// The `seq` the frame of the last [`tick`](Self::tick) must carry.
    pub fn seq(&self) -> u32 {
        self.seq
    }

    /// Follows the wish: `Some(wish)` loads the images of that skin, `None` lets go of them.
    /// Returns what the draw thread shows: nothing until the images are in.
    pub fn tick(&mut self, wanted: Option<&Arc<PreviewWish>>) -> PreviewSkin {
        self.seq = self.seq.wrapping_add(1);
        while let Ok(reply) = self.replies.pop() {
            if reply.generation != self.generation {
                self.retire(reply.skin, None);
                continue;
            }
            self.loading = false;
            let asked = self.asked.take();
            if asked
                .as_ref()
                .zip(wanted)
                .is_some_and(|(asked, wanted)| Arc::ptr_eq(asked, wanted))
            {
                let old = std::mem::replace(&mut self.current, reply.skin);
                self.retire(old, Some(self.seq));
                self.published = asked;
            } else {
                self.retire(reply.skin, None);
            }
        }
        let Some(wish) = wanted else {
            if self.published.take().is_some() {
                let old = std::mem::take(&mut self.current);
                self.retire(old, Some(self.seq));
            }
            self.flush();
            return self.current;
        };
        self.flush();
        let same = self
            .published
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old, wish));
        if !same && !self.loading && self.retiring.iter().all(Option::is_none) {
            let generation = self.generation.wrapping_add(1);
            let command = Command::Load {
                generation,
                wish: Arc::clone(wish),
            };
            if self.commands.push(command).is_ok() {
                self.generation = generation;
                self.loading = true;
                self.asked = Some(Arc::clone(wish));
                self.thread.unpark();
            }
        }
        self.current
    }

    fn flush(&mut self) {
        let shown = self.shown.load(Ordering::Acquire);
        for slot in &mut self.retiring {
            if let Some(Retiring { handle, after }) = *slot
                && after.is_none_or(|seq| reached(shown, seq))
                && self.commands.push(Command::Release(handle)).is_ok()
            {
                *slot = None;
            }
        }
        self.thread.unpark();
    }

    fn retire(&mut self, skin: PreviewSkin, after: Option<u32>) {
        for handle in skin.handles() {
            if let Some(slot) = self.retiring.iter_mut().find(|s| s.is_none()) {
                *slot = Some(Retiring { handle, after });
            }
        }
    }

    /// Images waiting for the draw thread to let go of them.
    pub fn retiring(&self) -> usize {
        self.retiring.iter().flatten().count()
    }
}

// ---- Layout ----

/// The strip's unit in pixels: the layout is drawn for [`REFERENCE_HEIGHT`].
fn unit(strip: &Rect) -> f32 {
    strip.height / REFERENCE_HEIGHT
}

/// The centre of the hit circle `n` (0 or 1) of `strip`.
pub fn circle_centre(strip: &Rect, n: usize) -> [f32; 2] {
    let u = unit(strip);
    [strip.x + CIRCLE_X[n] * u, strip.y + CIRCLE_Y * u]
}

/// The centre of the judgement `n` (300, 100, 50, miss) of `strip`.
pub fn judgement_centre(strip: &Rect, n: usize) -> [f32; 2] {
    let u = unit(strip);
    [
        strip.x + JUDGEMENTS[n][0] * u,
        strip.y + JUDGEMENTS[n][1] * u,
    ]
}

/// The cursor's point in `strip`.
pub fn cursor_centre(strip: &Rect) -> [f32; 2] {
    let u = unit(strip);
    [
        strip.x + strip.width - CURSOR[0] * u,
        strip.y + CURSOR[1] * u,
    ]
}

/// Where trail part `n` (0 the oldest) of `strip` is: on the way from its start to the cursor.
pub fn trail_centre(strip: &Rect, n: usize) -> [f32; 2] {
    let u = unit(strip);
    let start = [
        strip.x + strip.width - TRAIL_START[0] * u,
        strip.y + TRAIL_START[1] * u,
    ];
    let end = cursor_centre(strip);
    let t = n as f32 / TRAIL_PARTS as f32;
    [
        start[0] + (end[0] - start[0]) * t,
        start[1] + (end[1] - start[1]) * t,
    ]
}

/// `size` (display units) scaled to fit `fit` × `fit` pixels, keeping its proportions.
fn fitted(size: [f32; 2], fit: [f32; 2]) -> [f32; 2] {
    if !(size[0] > 0.0 && size[1] > 0.0) {
        return [0.0; 2];
    }
    let k = (fit[0] / size[0]).min(fit[1] / size[1]);
    [size[0] * k, size[1] * k]
}

/// The strip's pixels per display unit of the hit circle textures: a 128-unit circle fills
/// the circle's diameter.
fn circle_scale(strip: &Rect) -> f32 {
    CIRCLE * unit(strip) / 128.0
}

// ---- Draw thread ----

/// The draw thread's end: the skin's uploaded textures.
pub struct PreviewView {
    uploads: Option<TextureUploads>,
    shown: Option<CursorShown>,
    motion: PreviewMotion,
}

#[derive(Default)]
struct PreviewMotion {
    active: PreviewSkin,
    incoming: Option<(PreviewSkin, u64)>,
    mix: f32,
}

impl PreviewMotion {
    fn advance(&mut self, now: u64, skin: PreviewSkin, ready: bool, duration: u64) -> bool {
        if !skin.loaded {
            *self = Self::default();
            return true;
        }
        if self.active == skin {
            self.incoming = None;
            self.mix = 0.0;
            return true;
        }
        if !ready {
            return false;
        }
        let (next, since) = *self.incoming.get_or_insert((skin, now));
        if next != skin {
            self.incoming = Some((skin, now));
            self.mix = 0.0;
            return false;
        }
        let t = if duration == 0 {
            1.0
        } else {
            (now.saturating_sub(since) as f32 / duration as f32).min(1.0)
        };
        if t >= 1.0 {
            self.active = skin;
            self.incoming = None;
            self.mix = 0.0;
            return true;
        }
        self.mix = t * t * (3.0 - 2.0 * t);
        false
    }
}

/// An uploaded image ready to place: its texture and size in display units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ready {
    pub texture: slam_render::textures::TextureId,
    pub uv: slam_render::atlas::UvRect,
    /// Display units: pixels over the density.
    pub size: [f32; 2],
}

/// The strip's images as uploaded, in the order of [`PreviewSkin`].
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Resolved {
    pub circle: Option<Ready>,
    pub overlay: Option<Ready>,
    pub approach: Option<Ready>,
    pub digits: [Option<Ready>; 2],
    pub judgements: [Option<Ready>; 4],
    pub cursor: Option<Ready>,
    pub middle: Option<Ready>,
    pub trail: Option<Ready>,
}

impl PreviewView {
    /// `uploads` of [`spawn`]; without them the strip shows its plate only.
    pub fn new(uploads: Option<TextureUploads>, shown: Option<CursorShown>) -> Self {
        PreviewView {
            uploads,
            shown,
            motion: PreviewMotion::default(),
        }
    }

    /// Uploads the images that came in; once per frame before drawing.
    pub fn process<D: Device>(&mut self, device: &mut D, textures: &mut Textures<D::Texture>) {
        if let Some(uploads) = &mut self.uploads {
            uploads.process(device, textures);
        }
    }

    /// Keep a snapshot unacknowledged until its incoming textures are ready and have
    /// taken the old set's place. This also settles transitions when the strip is offscreen.
    pub fn advance(
        &mut self,
        now: u64,
        seq: u32,
        skin: PreviewSkin,
        theme: &slam_ui::theme::Theme,
    ) {
        use slam_ui::theme::{Animations, Theme};
        let ready = self.uploads_ready(&skin);
        let duration = if theme.animations == Animations::Off {
            0
        } else {
            Theme::ns(theme.control_slide_ms * 1.65)
        };
        if self.motion.advance(now, skin, ready, duration)
            && let Some(shown) = &self.shown
        {
            shown.set(seq);
        }
    }

    pub(crate) fn uploads_ready(&self, skin: &PreviewSkin) -> bool {
        self.uploads.as_ref().is_none_or(|uploads| {
            skin.handles()
                .all(|handle| !matches!(uploads.get(handle), TextureState::Pending))
        })
    }

    fn ready(&self, image: Option<SkinImage>) -> Option<Ready> {
        let image = image?;
        match self.uploads.as_ref()?.get(image.handle) {
            TextureState::Ready(region) => Some(Ready {
                texture: region.texture,
                uv: region.uv,
                size: [
                    region.size.width as f32 / image.scale,
                    region.size.height as f32 / image.scale,
                ],
            }),
            TextureState::Pending | TextureState::Failed(_) => None,
        }
    }

    /// The images of `skin` that are uploaded. Allocation-free.
    pub fn resolve(&self, skin: &PreviewSkin) -> Resolved {
        Resolved {
            circle: self.ready(skin.circle),
            overlay: self.ready(skin.overlay),
            approach: self.ready(skin.approach),
            digits: skin.digits.map(|d| self.ready(d)),
            judgements: skin.judgements.map(|j| self.ready(j)),
            cursor: self.ready(skin.cursor),
            middle: self.ready(skin.middle),
            trail: self.ready(skin.trail),
        }
    }

    /// Writes the first hit circle alone, with its number and approach circle, at `at`:
    /// the window of a skin change. A change of the skin crossfades. Does not allocate
    /// once the batch has room.
    pub fn push_circle(&self, shapes: &mut ShapeBatch, at: &CirclePlace) {
        let active = self.motion.active;
        let mix = self.motion.mix;
        if active.loaded && mix < 1.0 {
            let images = self.resolve(&active);
            draw_circle(shapes, at, &active, &images, at.opacity * (1.0 - mix));
        }
        if let Some((incoming, _)) = self.motion.incoming.filter(|_| mix > 0.0) {
            let images = self.resolve(&incoming);
            draw_circle(shapes, at, &incoming, &images, at.opacity * mix);
        }
    }

    /// Writes both sets in the list's clip. Does not allocate once the batch has room.
    pub fn push(&self, shapes: &mut ShapeBatch, strip: &StripPlacement) {
        let active = self.motion.active;
        let mix = self.motion.mix;
        if active.loaded && mix < 1.0 {
            let placement = StripPlacement {
                opacity: strip.opacity * (1.0 - mix),
                ..*strip
            };
            draw(shapes, &placement, &active, &self.resolve(&active));
        }
        if let Some((incoming, _)) = self.motion.incoming.filter(|_| mix > 0.0) {
            let placement = StripPlacement {
                opacity: strip.opacity * mix,
                ..*strip
            };
            draw(shapes, &placement, &incoming, &self.resolve(&incoming));
        }
    }
}

/// The sprites of [`PreviewView::push_circle`].
fn draw_circle(
    shapes: &mut ShapeBatch,
    at: &CirclePlace,
    skin: &PreviewSkin,
    images: &Resolved,
    opacity: f32,
) {
    // A 128-unit circle texture fills the diameter.
    let k = at.diameter / 128.0;
    let mut piece = |image: &Option<Ready>, size: f32, colour: [f32; 4], alpha: f32| {
        let Some(image) = image else { return };
        let size = image.size.map(|s| s * k * size);
        shapes.push(&Sprite {
            position: at.centre,
            size,
            origin: [size[0] / 2.0, size[1] / 2.0],
            rotation: 0.0,
            colour: Color {
                r: colour[0],
                g: colour[1],
                b: colour[2],
                a: colour[3] * alpha * opacity,
            },
            texture: image.texture,
            uv: image.uv,
            blend: Blend::Alpha,
        });
    };
    let white = [1.0; 4];
    piece(&images.circle, 1.0, skin.combo[0], 1.0);
    if !skin.overlay_above_number {
        piece(&images.overlay, 1.0, white, 1.0);
    }
    piece(&images.digits[0], 1.0, white, 1.0);
    if skin.overlay_above_number {
        piece(&images.overlay, 1.0, white, 1.0);
    }
    piece(
        &images.approach,
        at.approach,
        skin.combo[0],
        at.approach_alpha,
    );
}

/// Writes the sprites of `images` over `strip`; the drawing of [`PreviewView::push`].
pub fn draw(
    shapes: &mut ShapeBatch,
    strip: &StripPlacement,
    skin: &PreviewSkin,
    images: &Resolved,
) {
    if strip.opacity <= 0.0 {
        return;
    }
    let rect = strip.rect;
    let opacity = strip.opacity;
    let tint = |colour: [f32; 4], alpha: f32| Color {
        r: colour[0],
        g: colour[1],
        b: colour[2],
        a: colour[3] * alpha * opacity,
    };
    let mut piece = |image: &Ready, centre: [f32; 2], size: [f32; 2], colour: Color| {
        shapes.push(&Sprite {
            position: centre,
            size,
            origin: [size[0] / 2.0, size[1] / 2.0],
            rotation: 0.0,
            colour,
            texture: image.texture,
            uv: image.uv,
            blend: Blend::Alpha,
        });
    };
    let white = [1.0; 4];
    let k = circle_scale(&rect);
    // The approach circle round the first circle, under the circles.
    if let Some(approach) = &images.approach {
        let size = approach.size.map(|s| s * k * APPROACH);
        piece(
            approach,
            circle_centre(&rect, 0),
            size,
            tint(skin.combo[0], 1.0),
        );
    }
    // The second circle first, so that the first (the earlier) is on top.
    for n in [1, 0] {
        let centre = circle_centre(&rect, n);
        let scaled = |image: &Ready| image.size.map(|s| s * k);
        if let Some(image) = &images.circle {
            piece(image, centre, scaled(image), tint(skin.combo[n], 1.0));
        }
        if !skin.overlay_above_number
            && let Some(image) = &images.overlay
        {
            piece(image, centre, scaled(image), tint(white, 1.0));
        }
        if let Some(image) = &images.digits[n] {
            piece(image, centre, scaled(image), tint(white, 1.0));
        }
        if skin.overlay_above_number
            && let Some(image) = &images.overlay
        {
            piece(image, centre, scaled(image), tint(white, 1.0));
        }
    }
    let u = unit(&rect);
    for (n, image) in images.judgements.iter().enumerate() {
        if let Some(image) = image {
            let size = fitted(image.size, JUDGEMENT_BOX.map(|b| b * u));
            piece(image, judgement_centre(&rect, n), size, tint(white, 1.0));
        }
    }
    if let Some(trail) = &images.trail {
        let size = fitted(trail.size, [TRAIL_BOX * u; 2]);
        for (n, alpha) in TRAIL_ALPHA.iter().enumerate() {
            piece(trail, trail_centre(&rect, n), size, tint(white, *alpha));
        }
    }
    if let Some(cursor) = &images.cursor {
        let size = fitted(cursor.size, [CURSOR_BOX * u; 2]);
        let ck = if cursor.size[0] > 0.0 {
            size[0] / cursor.size[0]
        } else {
            0.0
        };
        let tip = cursor_centre(&rect);
        // A cursor not centred on its texture has its top left on the point.
        let at = if skin.cursor_centre {
            tip
        } else {
            [tip[0] + size[0] / 2.0, tip[1] + size[1] / 2.0]
        };
        piece(cursor, at, size, tint(white, 1.0));
        if let Some(middle) = &images.middle {
            // The middle keeps the cursor's scale, whatever its own size.
            let size = middle.size.map(|s| s * ck);
            piece(middle, at, size, tint(white, 1.0));
        }
    }
}

#[cfg(test)]
mod tests;
