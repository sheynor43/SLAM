//! Glyph images on demand: a generator thread makes MSDF bitmaps, the texture loader
//! puts them in atlas pages, and the draw thread asks a [`GlyphCache`] what is ready.
//!
//! The draw thread never makes a system call here: it does not wake the generator.
//! The generator polls its request ring with `park_timeout`, 5 ms at first, doubling
//! to 100 ms while idle and back to 5 ms after any work. The first glyph after a
//! long idle therefore shows after at most about 100 ms plus its generation and
//! upload (the glyph is [`Glyph::Pending`] until then). When many glyphs wait, as after a
//! switch to Chinese, the generator makes them on several threads (ADR-0326).

use std::collections::VecDeque;
use std::io;
use std::sync::Arc;
use std::thread::Thread;
use std::time::Duration;

use slam_render::Device;
use slam_render::Limits;
use slam_render::atlas::AtlasRegion;
use slam_render::image::Image;
use slam_render::textures::{TextureId, Textures};
use slam_render::upload::{
    RejectReason, Rejected, TextureHandle, TextureKind, TextureLoaderConfig, TextureRequests,
    TextureState, TextureUploads, UploadStats, texture_loader,
};

use crate::{FontId, FontRegistry, GlyphKey, generate_glyph};

/// Poll interval of an idle generator at first, and while it waits for the loader.
const POLL_MIN: Duration = Duration::from_millis(5);
/// Longest poll interval of an idle generator.
const POLL_MAX: Duration = Duration::from_millis(100);

/// Waiting requests from which a batch is made on several threads (ADR-0326).
const PARALLEL_MIN: usize = 8;
/// Glyphs of a batch for each thread: the finished ones show as the work goes on.
const BATCH_PER_THREAD: usize = 4;
/// The most threads a batch is made on.
const MAX_THREADS: usize = 6;

#[derive(Clone, Copy, Debug)]
pub struct GlyphAtlasConfig {
    /// Loader of the glyph atlas pages. `glyph_atlas` raises `max_textures` to at
    /// least `max_glyphs`.
    pub loader: TextureLoaderConfig,
    /// Distinct glyphs the cache can hold; atlas space is never freed (ADR-0020), so
    /// glyphs past this count are not drawn.
    pub max_glyphs: u32,
    /// Glyphs requested and not yet answered (also the size of both rings).
    pub request_capacity: usize,
}

impl GlyphAtlasConfig {
    pub fn new(limits: Limits) -> Self {
        let max_glyphs = 16384;
        Self {
            loader: TextureLoaderConfig {
                max_textures: max_glyphs,
                ..TextureLoaderConfig::new(limits)
            },
            max_glyphs,
            request_capacity: 256,
        }
    }
}

/// What the draw thread sees of a glyph this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Glyph {
    /// Drawable now. `offset` is the bitmap's top-left corner relative to the pen
    /// on the baseline, in atlas pixels (see [`crate::GlyphBitmap::offset`]). Do not
    /// keep the region across frames (ADR-0034).
    Ready {
        region: AtlasRegion,
        offset: [f32; 2],
    },
    /// Nothing to draw: a blank glyph, or one that failed or does not fit the cache.
    Empty,
    /// Not generated or uploaded yet; ask again next frame.
    Pending,
}

/// What [`GlyphCache::process`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GlyphStats {
    /// Results taken from the generator.
    pub results: u32,
    /// Glyphs requested and not answered yet.
    pub outstanding: u32,
    /// Lookups since the last call that found the table full.
    pub table_full: u32,
    pub upload: UploadStats,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum GlyphResult {
    Ready {
        key: GlyphKey,
        handle: TextureHandle,
        offset: [f32; 2],
    },
    Empty(GlyphKey),
    Failed(GlyphKey),
}

/// Creates the draw-side cache and starts the generator thread `slam-glyph-gen` (and
/// the loader thread of the glyph pages). Both end once the cache is dropped.
pub fn glyph_atlas(
    registry: Arc<FontRegistry>,
    config: &GlyphAtlasConfig,
) -> io::Result<GlyphCache> {
    let (mut cache, generator) = parts(registry, config)?;
    let thread = std::thread::Builder::new()
        .name("slam-glyph-gen".into())
        .spawn(move || generator.run())?;
    cache.generator = Some(thread.thread().clone());
    Ok(cache)
}

/// The cache and the generator; the generator is not running yet.
pub(crate) fn parts(
    registry: Arc<FontRegistry>,
    config: &GlyphAtlasConfig,
) -> io::Result<(GlyphCache, Generator<TextureRequests>)> {
    let loader_config = TextureLoaderConfig {
        max_textures: config.loader.max_textures.max(config.max_glyphs),
        ..config.loader
    };
    let (sink, uploads) = texture_loader(&loader_config)?;
    let capacity = config.request_capacity.max(1);
    let (request_tx, request_rx) = rtrb::RingBuffer::new(capacity);
    // Holds one result per outstanding request, and the cache keeps outstanding at
    // or below `capacity`, so the generator's pushes cannot fail.
    let (result_tx, result_rx) = rtrb::RingBuffer::new(capacity);
    let slots = (config.max_glyphs as usize * 2).next_power_of_two().max(2);
    let cache = GlyphCache {
        requests: request_tx,
        results: result_rx,
        uploads,
        table: vec![Slot::VACANT; slots],
        shift: 64 - slots.trailing_zeros(),
        len: 0,
        max_glyphs: config.max_glyphs as usize,
        outstanding: 0,
        capacity,
        table_full: 0,
        generator: None,
    };
    Ok((cache, Generator::new(registry, sink, request_rx, result_tx)))
}

/// Where the generator puts finished bitmaps.
pub(crate) trait PixelSink {
    fn load(&mut self, image: Image) -> Result<TextureHandle, Rejected<Image>>;
}

impl PixelSink for TextureRequests {
    fn load(&mut self, image: Image) -> Result<TextureHandle, Rejected<Image>> {
        self.load_pixels(image, TextureKind::Atlas)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// Did something; call again at once.
    Busy,
    /// Nothing requested.
    Idle,
    /// A bitmap waits for room in the loader's queue.
    Blocked,
    /// The cache is gone.
    Done,
}

struct Held {
    key: GlyphKey,
    offset: [f32; 2],
    image: Image,
}

/// A made glyph that is not answered yet.
enum Made {
    Bitmap(Held),
    Answer(GlyphResult),
}

/// Makes the glyph of `key`.
fn make(registry: &FontRegistry, key: GlyphKey) -> Made {
    match generate_glyph(registry, key) {
        Ok(Some(bitmap)) => Made::Bitmap(Held {
            key,
            offset: bitmap.offset,
            image: bitmap.image,
        }),
        Ok(None) => Made::Answer(GlyphResult::Empty(key)),
        Err(error) => {
            tracing::warn!(?key, %error, "glyph generation failed");
            Made::Answer(GlyphResult::Failed(key))
        }
    }
}

/// Makes the glyphs of `keys` on up to `threads` threads, this one included; the result is
/// in their order.
fn make_all(registry: &FontRegistry, keys: &[GlyphKey], threads: usize) -> Vec<Made> {
    let share = keys.len().div_ceil(threads.max(1)).max(1);
    let (own, others) = keys.split_at(share.min(keys.len()));
    let make_share =
        |keys: &[GlyphKey]| -> Vec<Made> { keys.iter().map(|key| make(registry, *key)).collect() };
    std::thread::scope(|scope| {
        let workers: Vec<_> = others
            .chunks(share)
            .map(|keys| scope.spawn(move || make_share(keys)))
            .collect();
        let mut made = make_share(own);
        for worker in workers {
            match worker.join() {
                Ok(share) => made.extend(share),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        made
    })
}

/// Turns requested keys into bitmaps and hands them to the loader; runs on its own
/// thread. Answers every request exactly once.
pub(crate) struct Generator<S> {
    registry: Arc<FontRegistry>,
    sink: S,
    requests: rtrb::Consumer<GlyphKey>,
    results: rtrb::Producer<GlyphResult>,
    /// Made and not handed on yet, in the order of the requests. The first is retried as
    /// is while the loader's queue has no room.
    made: VecDeque<Made>,
    /// Threads a large batch is made on, this one included.
    threads: usize,
}

impl<S: PixelSink> Generator<S> {
    pub(crate) fn new(
        registry: Arc<FontRegistry>,
        sink: S,
        requests: rtrb::Consumer<GlyphKey>,
        results: rtrb::Producer<GlyphResult>,
    ) -> Self {
        Self {
            registry,
            sink,
            requests,
            results,
            made: VecDeque::new(),
            threads: (std::thread::available_parallelism().map_or(1, usize::from) / 2)
                .clamp(1, MAX_THREADS),
        }
    }

    pub(crate) fn run(mut self) {
        let mut idle = POLL_MIN;
        loop {
            match self.step() {
                Step::Busy => idle = POLL_MIN,
                Step::Idle => {
                    std::thread::park_timeout(idle);
                    idle = (idle * 2).min(POLL_MAX);
                }
                Step::Blocked => std::thread::park_timeout(POLL_MIN),
                Step::Done => return,
            }
        }
    }

    /// Hands on one made glyph, or makes the next one; many at once when many wait.
    pub(crate) fn step(&mut self) -> Step {
        // The cache owns the loader's draw side too: once it is gone nothing would
        // ever make room for a held bitmap.
        if self.requests.is_abandoned() {
            return Step::Done;
        }
        if self.made.is_empty() && !self.make_next() {
            return Step::Idle;
        }
        match self.made.pop_front() {
            Some(Made::Bitmap(held)) => self.submit(held),
            Some(Made::Answer(result)) => {
                self.finish(result);
                Step::Busy
            }
            None => Step::Idle,
        }
    }

    /// Makes the next glyphs asked for; `false` when none are.
    fn make_next(&mut self) -> bool {
        let waiting = self.requests.slots();
        if self.threads > 1 && waiting >= PARALLEL_MIN {
            let count = waiting.min(self.threads * BATCH_PER_THREAD);
            let keys: Vec<GlyphKey> = (0..count).map_while(|_| self.requests.pop().ok()).collect();
            self.made
                .extend(make_all(&self.registry, &keys, self.threads));
            return true;
        }
        let Ok(key) = self.requests.pop() else {
            return false;
        };
        self.made.push_back(make(&self.registry, key));
        true
    }

    fn submit(&mut self, held: Held) -> Step {
        let Held { key, offset, image } = held;
        match self.sink.load(image) {
            Ok(handle) => self.finish(GlyphResult::Ready {
                key,
                handle,
                offset,
            }),
            Err(Rejected {
                reason: RejectReason::QueueFull,
                input,
            }) => {
                self.made.push_front(Made::Bitmap(Held {
                    key,
                    offset,
                    image: input,
                }));
                return Step::Blocked;
            }
            Err(Rejected {
                reason: RejectReason::NoFreeHandles,
                ..
            }) => self.finish(GlyphResult::Failed(key)),
        }
        Step::Busy
    }

    fn finish(&mut self, result: GlyphResult) {
        // The cache never has more requests outstanding than the ring holds.
        self.results
            .push(result)
            .expect("the results ring has room for every outstanding request");
    }
}

#[derive(Clone, Copy, Debug)]
enum Entry {
    Vacant,
    Requested,
    Ready {
        handle: TextureHandle,
        offset: [f32; 2],
    },
    Empty,
}

#[derive(Clone, Copy, Debug)]
struct Slot {
    key: GlyphKey,
    entry: Entry,
}

impl Slot {
    const VACANT: Self = Self {
        key: GlyphKey {
            font: FontId(0),
            weight: 0,
            width: 0,
            glyph_id: 0,
            hires: false,
        },
        entry: Entry::Vacant,
    };
}

/// Draw-thread side of the glyph atlas; see the module docs.
pub struct GlyphCache {
    requests: rtrb::Producer<GlyphKey>,
    results: rtrb::Consumer<GlyphResult>,
    uploads: TextureUploads,
    /// Open addressing with linear probing; never more than half full and never
    /// shrunk (atlas space is not freed).
    table: Vec<Slot>,
    shift: u32,
    len: usize,
    max_glyphs: usize,
    /// Requests pushed whose result is not drained yet.
    outstanding: usize,
    capacity: usize,
    table_full: u32,
    generator: Option<Thread>,
}

impl Drop for GlyphCache {
    fn drop(&mut self) {
        // Not a hot path: lets the generator notice at once instead of at its poll.
        if let Some(thread) = &self.generator {
            thread.unpark();
        }
    }
}

impl GlyphCache {
    /// Takes the generator's results, then uploads queued bitmaps. Call once per
    /// frame before recording text. Does not allocate if `textures` has spare
    /// capacity (see [`TextureUploads::process`]).
    pub fn process<D: Device>(
        &mut self,
        device: &mut D,
        textures: &mut Textures<D::Texture>,
    ) -> GlyphStats {
        let mut results = 0;
        while let Ok(result) = self.results.pop() {
            results += 1;
            self.outstanding -= 1;
            let (key, entry) = match result {
                GlyphResult::Ready {
                    key,
                    handle,
                    offset,
                } => (key, Entry::Ready { handle, offset }),
                GlyphResult::Empty(key) | GlyphResult::Failed(key) => (key, Entry::Empty),
            };
            let index = self.find(key);
            self.table[index].entry = entry;
        }
        let upload = self.uploads.process(device, textures);
        GlyphStats {
            results,
            outstanding: self.outstanding as u32,
            table_full: std::mem::take(&mut self.table_full),
            upload,
        }
    }

    /// The glyph's state this frame. A key seen for the first time is requested
    /// (if the request ring has room; otherwise it is asked for again by a later
    /// call).
    pub fn glyph(&mut self, key: GlyphKey) -> Glyph {
        let index = self.find(key);
        match self.table[index].entry {
            Entry::Requested => Glyph::Pending,
            Entry::Empty => Glyph::Empty,
            Entry::Ready { handle, offset } => match self.uploads.get(handle) {
                TextureState::Ready(region) => Glyph::Ready { region, offset },
                TextureState::Pending => Glyph::Pending,
                TextureState::Failed(_) => Glyph::Empty,
            },
            Entry::Vacant => {
                if self.len >= self.max_glyphs {
                    self.table_full = self.table_full.saturating_add(1);
                    return Glyph::Empty;
                }
                if self.outstanding >= self.capacity || self.requests.push(key).is_err() {
                    return Glyph::Pending;
                }
                self.table[index] = Slot {
                    key,
                    entry: Entry::Requested,
                };
                self.len += 1;
                self.outstanding += 1;
                Glyph::Pending
            }
        }
    }

    /// Whether every glyph looked up so far is answered and, if it has a bitmap, uploaded:
    /// text drawn now is complete. Glyphs refused because the table was full never show
    /// and are not waited for ([`GlyphStats::table_full`]). For screenshots, which wait for
    /// it; walks the table.
    pub fn all_ready(&self) -> bool {
        self.outstanding == 0
            && self.table.iter().all(|slot| match slot.entry {
                Entry::Requested => false,
                Entry::Ready { handle, .. } => {
                    !matches!(self.uploads.get(handle), TextureState::Pending)
                }
                Entry::Vacant | Entry::Empty => true,
            })
    }

    /// Ids of the glyph atlas pages; the caller destroys them with the rest of its
    /// textures.
    pub fn pages(&self) -> impl Iterator<Item = TextureId> + '_ {
        self.uploads.pages()
    }

    /// Slot of `key`, or the vacant slot where it would go.
    fn find(&self, key: GlyphKey) -> usize {
        let packed = ((u64::from(key.font.0) << 32)
            | (u64::from(key.weight) << 16)
            | u64::from(key.glyph_id))
            ^ (u64::from(key.width) << 48);
        let mask = self.table.len() - 1;
        let mut i = (packed.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> self.shift) as usize;
        loop {
            let slot = &self.table[i];
            if matches!(slot.entry, Entry::Vacant) || slot.key == key {
                return i;
            }
            i = (i + 1) & mask;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{LIMITS, Rig, key_in, key_of};
    use slam_testkit::count_allocs;

    #[test]
    fn same_key_is_requested_once() {
        let mut rig = Rig::new(16, 8);
        let a = key_of(&rig.registry, 400, 'A');
        assert_eq!(rig.cache.glyph(a), Glyph::Pending);
        assert_eq!(rig.cache.glyph(a), Glyph::Pending);
        rig.pump();
        let stats = rig.cache.process(&mut rig.device, &mut rig.textures);
        assert_eq!((stats.results, stats.outstanding), (1, 0));
        assert!(matches!(rig.settle(a), Glyph::Ready { .. }));
    }

    #[test]
    fn keys_differing_only_in_width_are_separate_glyphs() {
        let mut rig = Rig::new(16, 8);
        // The UI font (Onest) has no `wdth` axis; Nunito Sans has.
        let normal = key_in(&rig.registry, crate::FALLBACK_FAMILY, 400, 'W');
        let narrow = GlyphKey {
            width: 75,
            ..normal
        };
        assert_eq!(rig.cache.glyph(normal), Glyph::Pending);
        assert_eq!(rig.cache.glyph(narrow), Glyph::Pending);
        rig.pump();
        let stats = rig.cache.process(&mut rig.device, &mut rig.textures);
        assert_eq!(stats.results, 2);
        let (Glyph::Ready { region: a, .. }, Glyph::Ready { region: b, .. }) =
            (rig.settle(normal), rig.settle(narrow))
        else {
            panic!("both glyphs are drawn");
        };
        assert_ne!(a, b);
        assert!(b.size.width < a.size.width);
    }

    #[test]
    fn outstanding_requests_are_limited_and_retried_later() {
        let mut rig = Rig::new(16, 2);
        let [a, b, c] = ['A', 'B', 'C'].map(|ch| key_of(&rig.registry, 400, ch));
        assert_eq!(rig.cache.glyph(a), Glyph::Pending);
        assert_eq!(rig.cache.glyph(b), Glyph::Pending);
        assert_eq!(rig.cache.glyph(c), Glyph::Pending);
        let stats = rig.cache.process(&mut rig.device, &mut rig.textures);
        assert_eq!(stats.outstanding, 2);
        // The generator saw two requests, not three.
        rig.pump();
        let stats = rig.cache.process(&mut rig.device, &mut rig.textures);
        assert_eq!((stats.results, stats.outstanding), (2, 0));
        rig.pump();
        assert_eq!(
            rig.cache
                .process(&mut rig.device, &mut rig.textures)
                .results,
            0
        );
        // `c` is asked for now.
        assert!(matches!(rig.settle(c), Glyph::Ready { .. }));
    }

    #[test]
    fn all_ready_waits_for_answers_and_uploads() {
        let mut rig = Rig::new(16, 8);
        assert!(rig.cache.all_ready(), "nothing looked up");
        let [a, space] = ['A', ' '].map(|ch| key_of(&rig.registry, 400, ch));
        assert_eq!(rig.cache.glyph(a), Glyph::Pending);
        assert_eq!(rig.cache.glyph(space), Glyph::Pending);
        assert!(!rig.cache.all_ready());
        assert!(matches!(rig.settle(a), Glyph::Ready { .. }));
        assert_eq!(rig.settle(space), Glyph::Empty);
        assert!(rig.cache.all_ready());
    }

    #[test]
    fn blank_glyph_and_unknown_font_are_empty() {
        let mut rig = Rig::new(16, 8);
        let space = key_of(&rig.registry, 400, ' ');
        assert_eq!(rig.settle(space), Glyph::Empty);
        let missing = GlyphKey {
            font: FontId(9999),
            weight: 400,
            width: 100,
            glyph_id: 1,
            hires: false,
        };
        assert_eq!(rig.settle(missing), Glyph::Empty);
    }

    #[test]
    fn ready_glyph_has_region_and_offset() {
        let mut rig = Rig::new(16, 8);
        let key = key_of(&rig.registry, 400, 'O');
        let expected = generate_glyph(&rig.registry, key).unwrap().unwrap();
        let Glyph::Ready { region, offset } = rig.settle(key) else {
            panic!("not ready");
        };
        assert_eq!(offset, expected.offset);
        assert_eq!(region.size, expected.image.size);
        assert!(rig.cache.pages().any(|p| p == region.texture));
    }

    #[test]
    fn full_table_gives_empty_and_counts() {
        let mut rig = Rig::new(2, 8);
        let [a, b, c] = ['A', 'B', 'C'].map(|ch| key_of(&rig.registry, 400, ch));
        assert!(matches!(rig.settle(a), Glyph::Ready { .. }));
        assert!(matches!(rig.settle(b), Glyph::Ready { .. }));
        assert_eq!(rig.cache.glyph(c), Glyph::Empty);
        assert_eq!(rig.cache.glyph(c), Glyph::Empty);
        let stats = rig.cache.process(&mut rig.device, &mut rig.textures);
        assert_eq!(stats.table_full, 2);
        assert_eq!(
            rig.cache
                .process(&mut rig.device, &mut rig.textures)
                .table_full,
            0
        );
        // Known glyphs still work.
        assert!(matches!(rig.cache.glyph(a), Glyph::Ready { .. }));
    }

    /// Rejects the first `rejects` loads with `QueueFull`, then forwards.
    struct Flaky {
        real: TextureRequests,
        rejects: u32,
        seen: Vec<*const u8>,
    }

    impl PixelSink for Flaky {
        fn load(&mut self, image: Image) -> Result<TextureHandle, Rejected<Image>> {
            self.seen.push(image.pixels.as_ptr());
            if self.rejects > 0 {
                self.rejects -= 1;
                return Err(Rejected {
                    reason: RejectReason::QueueFull,
                    input: image,
                });
            }
            PixelSink::load(&mut self.real, image)
        }
    }

    struct Exhausted;

    impl PixelSink for Exhausted {
        fn load(&mut self, image: Image) -> Result<TextureHandle, Rejected<Image>> {
            Err(Rejected {
                reason: RejectReason::NoFreeHandles,
                input: image,
            })
        }
    }

    fn generator<S: PixelSink>(
        sink: S,
    ) -> (
        Generator<S>,
        rtrb::Producer<GlyphKey>,
        rtrb::Consumer<GlyphResult>,
        GlyphKey,
    ) {
        let registry = Arc::new(FontRegistry::with_builtin());
        let key = key_of(&registry, 400, 'A');
        let (request_tx, request_rx) = rtrb::RingBuffer::new(4);
        let (result_tx, result_rx) = rtrb::RingBuffer::new(4);
        (
            Generator::new(registry, sink, request_rx, result_tx),
            request_tx,
            result_rx,
            key,
        )
    }

    #[test]
    fn rejected_bitmap_is_kept_and_retried() {
        let (real, _uploads) = texture_loader(&TextureLoaderConfig::new(LIMITS)).unwrap();
        let sink = Flaky {
            real,
            rejects: 2,
            seen: Vec::new(),
        };
        let (mut generator, mut requests, mut results, key) = generator(sink);
        requests.push(key).unwrap();
        assert_eq!(generator.step(), Step::Blocked);
        assert_eq!(generator.step(), Step::Blocked);
        assert!(results.pop().is_err());
        assert_eq!(generator.step(), Step::Busy);
        // The same pixel buffer each time: nothing was regenerated.
        let seen = &generator.sink.seen;
        assert_eq!(seen.len(), 3);
        assert!(seen.iter().all(|p| *p == seen[0]));
        assert!(matches!(
            results.pop(),
            Ok(GlyphResult::Ready { key: k, .. }) if k == key
        ));
        assert_eq!(generator.step(), Step::Idle);
        assert!(results.pop().is_err());
    }

    #[test]
    fn a_large_batch_on_several_threads_answers_every_request_in_order() {
        let (real, _uploads) = texture_loader(&TextureLoaderConfig::new(LIMITS)).unwrap();
        let registry = Arc::new(FontRegistry::with_builtin());
        // A space among them: no bitmap, but its answer keeps its place.
        let keys: Vec<GlyphKey> = "ABCDEFG HIJKLMNOPQRSTU"
            .chars()
            .map(|c| key_of(&registry, 400, c))
            .collect();
        let (mut requests, request_rx) = rtrb::RingBuffer::new(keys.len());
        let (result_tx, mut results) = rtrb::RingBuffer::new(keys.len());
        let sink = Flaky {
            real,
            rejects: 1,
            seen: Vec::new(),
        };
        let mut generator = Generator::new(Arc::clone(&registry), sink, request_rx, result_tx);
        generator.threads = 3;
        for key in &keys {
            requests.push(*key).unwrap();
        }
        // The first bitmap waits for room, and nothing overtakes it.
        assert_eq!(generator.step(), Step::Blocked);
        assert!(results.pop().is_err());
        while generator.step() == Step::Busy {}
        let answered: Vec<(GlyphKey, bool)> = std::iter::from_fn(|| results.pop().ok())
            .map(|result| match result {
                GlyphResult::Ready { key, .. } => (key, true),
                GlyphResult::Empty(key) => (key, false),
                GlyphResult::Failed(key) => panic!("{key:?} failed"),
            })
            .collect();
        let expected: Vec<(GlyphKey, bool)> = keys
            .iter()
            .zip("ABCDEFG HIJKLMNOPQRSTU".chars())
            .map(|(key, c)| (*key, c != ' '))
            .collect();
        assert_eq!(answered, expected);
        // Each bitmap was made once: the first was offered twice, the others once.
        assert_eq!(generator.sink.seen.len(), keys.len());
    }

    #[test]
    fn the_threads_make_the_same_bitmaps_as_one() {
        let registry = FontRegistry::with_builtin();
        let keys: Vec<GlyphKey> = "ABCDEFGHIJK"
            .chars()
            .map(|c| key_of(&registry, 400, c))
            .collect();
        let pixels = |made: Vec<Made>| -> Vec<_> {
            made.into_iter()
                .map(|made| match made {
                    Made::Bitmap(held) => (held.key, held.offset, held.image.pixels),
                    Made::Answer(_) => panic!("a letter has a bitmap"),
                })
                .collect()
        };
        assert_eq!(
            pixels(make_all(&registry, &keys, 4)),
            pixels(make_all(&registry, &keys, 1))
        );
    }

    #[test]
    fn no_free_handles_fails_the_glyph() {
        let (mut generator, mut requests, mut results, key) = generator(Exhausted);
        requests.push(key).unwrap();
        assert_eq!(generator.step(), Step::Busy);
        assert!(matches!(results.pop(), Ok(GlyphResult::Failed(k)) if k == key));
    }

    #[test]
    fn generator_ends_when_the_cache_is_gone() {
        let (mut generator, requests, _results, _) = generator(Exhausted);
        assert_eq!(generator.step(), Step::Idle);
        drop(requests);
        assert_eq!(generator.step(), Step::Done);
    }

    #[test]
    fn lookups_and_frames_do_not_allocate() {
        let mut rig = Rig::new(16, 8);
        let [a, b, c] = ['A', 'B', 'C'].map(|ch| key_of(&rig.registry, 400, ch));
        rig.settle(a);
        rig.settle(b);
        let (stats, allocs) = count_allocs(|| {
            let mut ready = 0;
            for key in [a, b, c, a, b] {
                ready += u32::from(matches!(rig.cache.glyph(key), Glyph::Ready { .. }));
            }
            let stats = rig.cache.process(&mut rig.device, &mut rig.textures);
            (ready, stats)
        });
        assert_eq!(stats.0, 4);
        assert_eq!(allocs.total(), 0, "{allocs}");
        assert_eq!(stats.1.outstanding, 1);
    }

    #[test]
    fn threads_make_a_glyph_ready_and_end_with_the_cache() {
        let registry = Arc::new(FontRegistry::with_builtin());
        let key = key_of(&registry, 400, 'g');
        let mut cache = glyph_atlas(Arc::clone(&registry), &config_for_test()).unwrap();
        let mut device = crate::test_support::TestDevice::default();
        let mut textures = Textures::with_capacity(64);
        let mut ready = false;
        for _ in 0..1000 {
            cache.process(&mut device, &mut textures);
            if matches!(cache.glyph(key), Glyph::Ready { .. }) {
                ready = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(ready, "glyph not ready in 5 s");
        drop(cache);
        // The generator drops its registry handle when it ends.
        for _ in 0..1000 {
            if Arc::strong_count(&registry) == 1 {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("generator thread did not end");
    }

    fn config_for_test() -> GlyphAtlasConfig {
        crate::test_support::config(64, 16)
    }
}
