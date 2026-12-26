//! The player's own images of the results layouts (ADR-0302): which files the shown
//! layouts draw, how they reach the draw thread, and the draw thread's end that turns them
//! into frames.
//!
//! As the skin's results images (ADR-0158), three ends: the update thread's
//! [`ResultsImagesLink`] asks for the files the shown layouts name; the
//! `slam-results-images` thread decodes them (a GIF's frames laid out in one texture) and
//! queues them on its own texture loader; the draw thread's [`ResultsImagesView`] uploads
//! them and picks the frame of each image at the frame's time.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::Thread;
use std::time::Duration;

use slam_render::animation::{Animation, AnimationLimits, decode_animation};
use slam_render::atlas::UvRect;
use slam_render::hal::Device;
use slam_render::textures::Textures;
use slam_render::upload::{
    TextureHandle, TextureKind, TextureLoaderConfig, TextureRequests, TextureState, TextureUploads,
    texture_loader,
};
use slam_ui::hud_layout::LayoutElement;
use slam_ui::results::images::{ImageFrame, ImageFrames, MAX_IMAGES};

use crate::menu_cursor::{CursorShown, reached};

/// Textures the loader holds at most: the images of three layouts shown at once (the
/// results screen's, the editor's and the layouts screen's).
pub const MAX_RESULTS_IMAGE_TEXTURES: u32 = 3 * MAX_IMAGES as u32;

const RING: usize = 64;
const PARK: Duration = Duration::from_millis(100);

/// An image as the draw thread gets it: the texture of its frames and how to read it.
#[derive(Clone, Debug, PartialEq)]
pub struct ResultsImage {
    pub handle: TextureHandle,
    /// A frame's cell in the texture, pixels, `columns` to a row.
    pub cell: [u32; 2],
    pub columns: u32,
    /// How long each frame shows, ms.
    pub delays: Arc<[u16]>,
    /// Its size in its own pixels: the file's, less its density.
    pub size: [f32; 2],
}

/// The images of a section, by the index of their element.
pub type SectionImages = Arc<[(usize, ResultsImage)]>;

/// The file element `element` of a layout whose sprites are in `sprites` shows: the
/// double-density one first, as the HUD looks it up; with its density.
pub fn image_file(sprites: &Path, element: &LayoutElement) -> Option<(Arc<Path>, f32)> {
    // stable's title image is the skin's (ADR-0303).
    if !slam_ui::results::images::is_image(element) || slam_ui::results::legacy::is_title(element) {
        return None;
    }
    let folder = sprites.join(element.sprite.as_deref()?);
    let name = element
        .properties
        .get(slam_play::hud::SPRITE_NAME)
        .and_then(serde_json::Value::as_str)?;
    // A name with a path in it is not one of the folder's files.
    if Path::new(name).file_name() != Some(name.as_ref()) {
        return None;
    }
    let (stem, end) = name.rsplit_once('.').unwrap_or((name, "png"));
    let double = folder.join(format!("{stem}@2x.{end}"));
    if double.is_file() {
        return Some((double.into(), 2.0));
    }
    Some((folder.join(name).into(), 1.0))
}

enum Command {
    Load { path: Arc<Path>, density: f32 },
    Release(TextureHandle),
}

struct Reply {
    path: Arc<Path>,
    image: Option<ResultsImage>,
}

fn load(requests: &mut TextureRequests, path: &Path, density: f32) -> Option<ResultsImage> {
    let bytes = std::fs::read(path)
        .inspect_err(|e| tracing::warn!("results image {}: {e}", path.display()))
        .ok()?;
    let limits = AnimationLimits::default();
    if bytes.len() > limits.max_bytes {
        tracing::warn!("results image {}: the file is too big", path.display());
        return None;
    }
    let Animation {
        texture,
        cell,
        columns,
        delays_ms,
        size,
    } = decode_animation(&bytes, limits)
        .inspect_err(|e| tracing::warn!("results image {}: {e}", path.display()))
        .ok()?;
    let handle = requests
        .load_pixels(texture, TextureKind::Standalone)
        .inspect_err(|e| tracing::warn!("results image {}: {}", path.display(), e.reason))
        .ok()?;
    Some(ResultsImage {
        handle,
        cell: [cell.width, cell.height],
        columns,
        delays: delays_ms.into(),
        size: [size.width as f32 / density, size.height as f32 / density],
    })
}

fn run(
    mut requests: TextureRequests,
    mut commands: rtrb::Consumer<Command>,
    mut replies: rtrb::Producer<Reply>,
) {
    loop {
        while let Ok(command) = commands.pop() {
            match command {
                Command::Release(handle) => {
                    // A full queue loses the release: the texture stays until the exit.
                    let _ = requests.release(handle);
                }
                Command::Load { path, density } => {
                    let image = load(&mut requests, &path, density);
                    if let Err(rtrb::PushError::Full(reply)) = replies.push(Reply { path, image })
                        && let Some(image) = reply.image
                    {
                        let _ = requests.release(image.handle);
                    }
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

/// What is known of a file.
enum Known {
    Loading,
    Loaded(ResultsImage),
    Failed,
}

/// The update thread's end. Allocates only when the files wanted change.
pub struct ResultsImagesLink {
    commands: rtrb::Producer<Command>,
    replies: rtrb::Consumer<Reply>,
    thread: Thread,
    shown: Arc<AtomicU32>,
    seq: u32,
    known: Vec<(Arc<Path>, Known)>,
    retiring: Vec<Retiring>,
    /// Goes up when an image comes in or goes.
    revision: u64,
}

/// Starts the loader thread `slam-results-images` and returns the update thread's end, the
/// draw thread's uploads and acknowledgement, and the thread's handle (it ends once the
/// link is dropped).
pub fn spawn(
    config: &TextureLoaderConfig,
) -> std::io::Result<(
    ResultsImagesLink,
    TextureUploads,
    CursorShown,
    std::thread::JoinHandle<()>,
)> {
    let config = TextureLoaderConfig {
        max_textures: MAX_RESULTS_IMAGE_TEXTURES,
        request_capacity: RING,
        job_capacity: 2,
        ..*config
    };
    let (requests, uploads) = texture_loader(&config)?;
    let (commands, commands_rx) = rtrb::RingBuffer::new(RING);
    let (replies_tx, replies) = rtrb::RingBuffer::new(RING);
    let thread = std::thread::Builder::new()
        .name("slam-results-images".into())
        .spawn(move || run(requests, commands_rx, replies_tx))?;
    let shown = CursorShown::default();
    Ok((
        ResultsImagesLink {
            commands,
            replies,
            thread: thread.thread().clone(),
            shown: shown.share(),
            seq: 0,
            known: Vec::new(),
            retiring: Vec::new(),
            revision: 0,
        },
        uploads,
        shown,
        thread,
    ))
}

impl ResultsImagesLink {
    /// The `seq` the frame of the last [`tick`](Self::tick) must carry.
    pub fn seq(&self) -> u32 {
        self.seq
    }

    /// Goes up when an image comes in or goes.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Follows the files `wanted` (with their density): asks for those not known yet, lets
    /// go of those no longer wanted once the draw thread has shown a frame without them.
    pub fn tick(&mut self, wanted: &[(Arc<Path>, f32)]) {
        self.seq = self.seq.wrapping_add(1);
        while let Ok(reply) = self.replies.pop() {
            let slot = self.known.iter_mut().find(|(p, _)| *p == reply.path);
            match (slot, reply.image) {
                (Some((_, known)), Some(image)) => {
                    *known = Known::Loaded(image);
                    self.revision += 1;
                }
                (Some((_, known)), None) => *known = Known::Failed,
                // No longer wanted: never shown.
                (None, Some(image)) => self.retiring.push(Retiring {
                    handle: image.handle,
                    after: None,
                }),
                (None, None) => {}
            }
        }
        let seq = self.seq;
        let mut gone = false;
        let retiring = &mut self.retiring;
        self.known.retain(|(path, known)| {
            let keep = wanted.iter().any(|(w, _)| w == path);
            if !keep {
                if let Known::Loaded(image) = known {
                    retiring.push(Retiring {
                        handle: image.handle,
                        after: Some(seq),
                    });
                }
                gone = true;
            }
            keep
        });
        if gone {
            self.revision += 1;
        }
        for (path, density) in wanted {
            if self.known.iter().any(|(p, _)| p == path) {
                continue;
            }
            let command = Command::Load {
                path: Arc::clone(path),
                density: *density,
            };
            if self.commands.push(command).is_ok() {
                self.known.push((Arc::clone(path), Known::Loading));
            }
        }
        self.flush();
    }

    fn flush(&mut self) {
        let shown = self.shown.load(Ordering::Acquire);
        let commands = &mut self.commands;
        self.retiring.retain(|r| {
            let due = r.after.is_none_or(|seq| reached(shown, seq));
            !(due && commands.push(Command::Release(r.handle)).is_ok())
        });
        self.thread.unpark();
    }

    /// The image of `path`, once it is in.
    pub fn get(&self, path: &Path) -> Option<&ResultsImage> {
        self.known.iter().find_map(|(p, known)| match known {
            Known::Loaded(image) if **p == *path => Some(image),
            _ => None,
        })
    }

    /// Images waiting for the draw thread to let go of them.
    pub fn retiring(&self) -> usize {
        self.retiring.len()
    }
}

// ---- Draw thread ----

/// The draw thread's end: the images' uploaded textures.
pub struct ResultsImagesView {
    uploads: Option<TextureUploads>,
    shown: Option<CursorShown>,
}

impl ResultsImagesView {
    pub fn new(uploads: Option<TextureUploads>, shown: Option<CursorShown>) -> Self {
        ResultsImagesView { uploads, shown }
    }

    /// Uploads the images that came in; once per frame before drawing.
    pub fn process<D: Device>(&mut self, device: &mut D, textures: &mut Textures<D::Texture>) {
        if let Some(uploads) = &mut self.uploads {
            uploads.process(device, textures);
        }
    }

    /// Acknowledges the snapshot `seq`.
    pub fn acknowledge(&self, seq: u32) {
        if let Some(shown) = &self.shown {
            shown.set(seq);
        }
    }

    /// The frame `image` shows `ms` into its loop, once uploaded.
    pub fn frame(&self, image: &ResultsImage, ms: u64) -> Option<ImageFrame> {
        let TextureState::Ready(region) = self.uploads.as_ref()?.get(image.handle) else {
            return None;
        };
        let i = Animation::frame_at(&image.delays, ms) as u32;
        let columns = image.columns.max(1);
        let (col, row) = (i % columns, i / columns);
        let (w, h) = (
            region.size.width.max(1) as f32,
            region.size.height.max(1) as f32,
        );
        let uv = region.uv;
        let (du, dv) = (uv.u1 - uv.u0, uv.v1 - uv.v0);
        let [cw, ch] = image.cell.map(|c| c as f32);
        let x0 = col as f32 * cw / w;
        let y0 = row as f32 * ch / h;
        Some(ImageFrame {
            texture: region.texture,
            uv: UvRect {
                u0: uv.u0 + du * x0,
                v0: uv.v0 + dv * y0,
                u1: uv.u0 + du * (x0 + cw / w),
                v1: uv.v0 + dv * (y0 + ch / h),
            },
            size: image.size,
        })
    }

    /// The frames of `images` `ms` into their loops.
    pub fn frames(&self, images: Option<&SectionImages>, ms: u64, into: &mut ImageFrames) {
        into.clear();
        for (element, image) in images.iter().flat_map(|i| i.iter()) {
            if let Some(frame) = self.frame(image, ms) {
                into.push(*element, frame);
            }
        }
    }
}

#[cfg(test)]
mod tests;
