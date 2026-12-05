//! Screenshots on a hotkey (ADR-0206). The hotkey sets a request flag; the draw thread
//! takes it before it presents the next frame, reads the frame back and hands the pixels
//! to the saver thread, which writes the PNG. The shell polls the outcome for its toast.
//! (Not [`crate::screenshot`]: that is the developer command drawing on a software
//! renderer.)

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::thread::JoinHandle;

use slam_render::Extent;

use crate::backend::Backend;
use crate::screenshot::Frame;
use crate::settings::{DEFAULT_SCREENSHOT_QUALITY, ScreenshotFormat};

/// Frames waiting for the saver; one more press while it is full is dropped.
const QUEUE: usize = 2;
/// Names tried for one second's stamp before giving up.
const MAX_SUFFIX: u32 = 10_000;

/// How a screenshot is written: the settings at the moment it was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Encoding {
    pub format: ScreenshotFormat,
    /// JPEG quality, 1..=100.
    pub quality: u8,
}

impl Default for Encoding {
    fn default() -> Self {
        Encoding {
            format: ScreenshotFormat::default(),
            quality: DEFAULT_SCREENSHOT_QUALITY,
        }
    }
}

impl Encoding {
    /// The settings' format and quality in one word, for an atomic: the quality in the low
    /// byte, the format's index above it.
    pub fn pack(self) -> u32 {
        let format = ScreenshotFormat::ALL
            .iter()
            .position(|f| *f == self.format)
            .unwrap_or(0) as u32;
        format << 8 | u32::from(self.quality)
    }

    /// The inverse of [`Encoding::pack`].
    pub fn unpack(word: u32) -> Encoding {
        Encoding {
            format: ScreenshotFormat::ALL
                .get((word >> 8) as usize)
                .copied()
                .unwrap_or_default(),
            quality: ((word & 0xff) as u8).clamp(1, 100),
        }
    }
}

/// A frame and how to write it.
struct Job {
    frame: Frame,
    encoding: Encoding,
}

/// What became of a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Written; the file's name in the screenshots folder.
    Saved(String),
    /// Not written: the encoder, the disk or a full queue.
    Failed,
    /// The renderer cannot read its frame back.
    Unsupported,
}

/// The update side: raises the request and polls the outcomes.
pub struct Link {
    request: Arc<AtomicBool>,
    encoding: Arc<AtomicU32>,
    outcomes: Receiver<Outcome>,
}

impl Link {
    /// The flag the draw thread takes; the shell holds its own handle to it.
    pub fn request(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.request)
    }

    /// The packed [`Encoding`] the shell sets before it raises the request.
    pub fn encoding(&self) -> Arc<AtomicU32> {
        Arc::clone(&self.encoding)
    }

    /// The next finished outcome, without waiting.
    pub fn poll(&self) -> Option<Outcome> {
        self.outcomes.try_recv().ok()
    }
}

/// The draw side.
pub struct Grabber {
    request: Arc<AtomicBool>,
    encoding: Arc<AtomicU32>,
    frames: SyncSender<Job>,
    outcomes: Sender<Outcome>,
}

impl Grabber {
    /// Whether a screenshot was asked for since the last frame, and takes the request.
    /// One atomic load in a frame without one.
    #[inline]
    pub fn requested(&self) -> bool {
        self.request.load(Ordering::Relaxed) && self.request.swap(false, Ordering::AcqRel)
    }

    /// Reads the frame drawn so far, before it is presented, and hands it on. Stalls the
    /// GPU and allocates: only after a request.
    pub fn grab<B: Backend>(&self, device: &mut B::Device, size: Extent) {
        let Some(pixels) = B::read_frame(device, size) else {
            self.submit(None);
            return;
        };
        // A buffer of another size than the frame's (a resize in between) is not this
        // frame: report a failure rather than write a garbled image.
        if pixels.len() != size.width as usize * size.height as usize * 4 {
            let _ = self.outcomes.send(Outcome::Failed);
            return;
        }
        self.submit(Some(Frame {
            width: size.width,
            height: size.height,
            pixels,
        }));
    }

    /// Hands `frame` to the saver, or reports that there is none to read. Never waits: a
    /// full queue drops the frame.
    pub fn submit(&self, frame: Option<Frame>) {
        let outcome = match frame {
            None => Some(Outcome::Unsupported),
            Some(frame) => {
                // Read once per request: the settings may have changed since the last.
                let encoding = Encoding::unpack(self.encoding.load(Ordering::Acquire));
                self.frames
                    .try_send(Job { frame, encoding })
                    .err()
                    .map(|_| Outcome::Failed)
            }
        };
        if let Some(outcome) = outcome {
            let _ = self.outcomes.send(outcome);
        }
    }
}

/// Starts the saver thread writing into `dir`. It ends when the [`Grabber`] is dropped.
pub fn start(dir: PathBuf) -> io::Result<(Link, Grabber, JoinHandle<()>)> {
    let request = Arc::new(AtomicBool::new(false));
    let encoding = Arc::new(AtomicU32::new(Encoding::default().pack()));
    let (frames, frames_rx) = sync_channel::<Job>(QUEUE);
    let (outcomes_tx, outcomes) = channel();
    let saver = outcomes_tx.clone();
    let thread = std::thread::Builder::new()
        .name("slam-screenshots".into())
        .spawn(move || {
            for job in frames_rx {
                let stamp = crate::local_time::file_stamp_now();
                let outcome = match save(&dir, &job.frame, &stamp, job.encoding) {
                    Ok(name) => {
                        tracing::info!("screenshot saved: {}", dir.join(&name).display());
                        Outcome::Saved(name)
                    }
                    Err(e) => {
                        tracing::warn!("screenshot not saved: {e}");
                        Outcome::Failed
                    }
                };
                if saver.send(outcome).is_err() {
                    break;
                }
            }
        })?;
    Ok((
        Link {
            request: Arc::clone(&request),
            encoding: Arc::clone(&encoding),
            outcomes,
        },
        Grabber {
            request,
            encoding,
            frames,
            outcomes: outcomes_tx,
        },
        thread,
    ))
}

/// Writes `frame` into `dir` as `slam-<stamp>.jpg` or `.png`, the first free of that name
/// and `slam-<stamp>-2`, `-3`, ...; the file's name. The alpha channel is dropped for JPEG
/// and forced opaque for PNG.
pub fn save(dir: &Path, frame: &Frame, stamp: &str, encoding: Encoding) -> Result<String, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let extension = encoding.format.extension();
    let name = free_name(dir, stamp, extension)
        .ok_or_else(|| format!("{}: no free file name for {stamp}", dir.display()))?;
    let path = dir.join(&name);
    match encoding.format {
        ScreenshotFormat::Png => {
            // The back buffer's alpha is not meaningful: a screenshot is opaque.
            let mut opaque = frame.clone();
            for pixel in opaque.pixels.as_chunks_mut::<4>().0 {
                pixel[3] = 255;
            }
            opaque.write_png(&path)?;
        }
        ScreenshotFormat::Jpeg => write_jpeg(frame, &path, encoding.quality)?,
    }
    Ok(name)
}

fn write_jpeg(frame: &Frame, path: &Path, quality: u8) -> Result<(), String> {
    let rgb: Vec<u8> = frame
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    let (width, height) = match (u16::try_from(frame.width), u16::try_from(frame.height)) {
        (Ok(w), Ok(h)) => (w, h),
        _ => {
            return Err(format!(
                "{}: the frame is too large for JPEG",
                path.display()
            ));
        }
    };
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    jpeg_encoder::Encoder::new(std::io::BufWriter::new(file), quality.clamp(1, 100))
        .encode(&rgb, width, height, jpeg_encoder::ColorType::Rgb)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// The first name for `stamp` with `extension` that is not taken in `dir`.
pub fn free_name(dir: &Path, stamp: &str, extension: &str) -> Option<String> {
    (1..=MAX_SUFFIX)
        .map(|n| match n {
            1 => format!("slam-{stamp}.{extension}"),
            n => format!("slam-{stamp}-{n}.{extension}"),
        })
        .find(|name| !dir.join(name).exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let dir = std::env::temp_dir()
                .join(format!("slam-shots-{name}-{}-{nanos}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const PNG: Encoding = Encoding {
        format: ScreenshotFormat::Png,
        quality: 90,
    };

    fn jpeg(quality: u8) -> Encoding {
        Encoding {
            format: ScreenshotFormat::Jpeg,
            quality,
        }
    }

    /// A noisy image, from a fixed xorshift sequence.
    fn noisy(width: u32, height: u32) -> Frame {
        let mut x = 0x2545_f491_u32;
        let pixels = (0..width * height * 4)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x >> 8) as u8
            })
            .collect();
        Frame {
            width,
            height,
            pixels,
        }
    }

    fn frame() -> Frame {
        Frame {
            width: 2,
            height: 1,
            pixels: vec![255, 0, 0, 255, 0, 255, 0, 255],
        }
    }

    #[test]
    fn a_taken_name_gets_a_counting_suffix() {
        let dir = TempDir::new("names");
        let stamp = "2026-12-05_10-20-30";
        assert_eq!(
            free_name(&dir.0, stamp, "png").as_deref(),
            Some("slam-2026-12-05_10-20-30.png")
        );
        for expected in [
            "slam-2026-12-05_10-20-30.png",
            "slam-2026-12-05_10-20-30-2.png",
            "slam-2026-12-05_10-20-30-3.png",
        ] {
            assert_eq!(save(&dir.0, &frame(), stamp, PNG).as_deref(), Ok(expected));
            assert!(dir.0.join(expected).is_file());
        }
        let saved = Frame::read_png(&dir.0.join("slam-2026-12-05_10-20-30-2.png")).unwrap();
        assert_eq!(saved, frame());
    }

    #[test]
    fn a_transparent_pixel_is_saved_opaque() {
        let dir = TempDir::new("alpha");
        let frame = Frame {
            width: 1,
            height: 1,
            pixels: vec![10, 20, 30, 0],
        };
        let name = save(&dir.0, &frame, "a", PNG).unwrap();
        let saved = Frame::read_png(&dir.0.join(name)).unwrap();
        assert_eq!(saved.pixels, vec![10, 20, 30, 255]);
    }

    #[test]
    fn a_jpeg_is_valid_and_a_lower_quality_is_smaller() {
        let dir = TempDir::new("jpeg");
        let image = noisy(64, 48);
        let mut sizes = Vec::new();
        for quality in [95, 20] {
            let name = save(&dir.0, &image, &format!("q{quality}"), jpeg(quality)).unwrap();
            assert_eq!(name, format!("slam-q{quality}.jpg"));
            let bytes = std::fs::read(dir.0.join(&name)).unwrap();
            assert_eq!(bytes[..2], [0xff, 0xd8], "SOI marker");
            sizes.push(bytes.len());
            let mut decoder =
                zune_jpeg::JpegDecoder::new(zune_jpeg::zune_core::bytestream::ZCursor::new(&bytes));
            let pixels = decoder.decode().unwrap();
            let info = decoder.info().unwrap();
            assert_eq!((u32::from(info.width), u32::from(info.height)), (64, 48));
            assert_eq!(pixels.len(), 64 * 48 * 3);
        }
        assert!(sizes[1] < sizes[0], "{sizes:?}");
    }

    #[test]
    fn free_name_uses_the_extension() {
        let dir = TempDir::new("ext");
        assert_eq!(free_name(&dir.0, "s", "jpg").as_deref(), Some("slam-s.jpg"));
        save(&dir.0, &frame(), "s", jpeg(90)).unwrap();
        assert_eq!(
            free_name(&dir.0, "s", "jpg").as_deref(),
            Some("slam-s-2.jpg")
        );
        // The other format's file does not take the name.
        assert_eq!(free_name(&dir.0, "s", "png").as_deref(), Some("slam-s.png"));
    }

    #[test]
    fn the_encoding_packs_into_a_word() {
        for format in ScreenshotFormat::ALL {
            for quality in [1, 90, 100] {
                let encoding = Encoding { format, quality };
                assert_eq!(Encoding::unpack(encoding.pack()), encoding);
            }
        }
        assert_eq!(Encoding::unpack(0), Encoding::unpack(1));
    }

    #[test]
    fn the_encoding_at_the_request_is_the_one_written() {
        let dir = TempDir::new("config");
        let (link, grabber, thread) = start(dir.0.clone()).unwrap();
        link.encoding().store(PNG.pack(), Ordering::Release);
        grabber.submit(Some(frame()));
        let Outcome::Saved(name) = wait(&link) else {
            panic!("saved");
        };
        assert!(name.ends_with(".png"), "{name}");
        link.encoding().store(jpeg(50).pack(), Ordering::Release);
        grabber.submit(Some(frame()));
        let Outcome::Saved(name) = wait(&link) else {
            panic!("saved");
        };
        assert!(name.ends_with(".jpg"), "{name}");
        drop(grabber);
        thread.join().unwrap();
    }

    #[test]
    fn saving_creates_the_folder() {
        let dir = TempDir::new("create");
        let inner = dir.0.join("screenshots");
        assert!(save(&inner, &frame(), "x", PNG).is_ok());
        assert!(inner.join("slam-x.png").is_file());
    }

    fn wait(link: &Link) -> Outcome {
        for _ in 0..1000 {
            if let Some(outcome) = link.poll() {
                return outcome;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("no outcome");
    }

    #[test]
    fn the_saver_thread_writes_and_reports() {
        let dir = TempDir::new("thread");
        let (link, grabber, thread) = start(dir.0.join("shots")).unwrap();
        assert!(!grabber.requested());
        link.request().store(true, Ordering::Relaxed);
        assert!(grabber.requested());
        assert!(!grabber.requested(), "the request is taken");
        grabber.submit(Some(frame()));
        let Outcome::Saved(name) = wait(&link) else {
            panic!("saved");
        };
        assert!(dir.0.join("shots").join(&name).is_file());
        grabber.submit(None);
        assert_eq!(wait(&link), Outcome::Unsupported);
        drop(grabber);
        thread.join().unwrap();
    }
}
