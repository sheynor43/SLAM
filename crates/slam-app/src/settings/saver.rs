//! Saving `slam.toml` off the update thread: the thread hands a copy of the settings to a
//! saver thread through a wait-free ring and wakes it; the file is written there.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{JoinHandle, Thread};
use std::time::Duration;

use super::file::{self, LoadStatus};
use super::model::Settings;

/// Requests that wait for the saver; a request that finds the ring full is handed back.
const RING: usize = 4;
/// How long the saver sleeps without a wake-up before looking at the ring again.
const POLL: Duration = Duration::from_millis(200);

/// Serialises the read-modify-write of the file between the saver and the library thread,
/// which saves the songs folder (ADR-0064).
static FILE_LOCK: Mutex<()> = Mutex::new(());

/// The update thread's end: sends settings to be saved. Never blocks or allocates.
pub struct SaveLink {
    requests: rtrb::Producer<Box<Settings>>,
    files: rtrb::Producer<(PathBuf, Vec<u8>)>,
    saver: Thread,
}

impl SaveLink {
    /// Queues `settings` to be written; hands them back if the saver is behind.
    pub fn request(&mut self, settings: Box<Settings>) -> Result<(), Box<Settings>> {
        match self.requests.push(settings) {
            Ok(()) => {
                self.saver.unpark();
                Ok(())
            }
            Err(rtrb::PushError::Full(settings)) => Err(settings),
        }
    }
    /// A profile data file such as the notification history, written independently of audio.
    pub fn request_file(&mut self, path: PathBuf, bytes: Vec<u8>) -> bool {
        if self.files.push((path, bytes)).is_ok() {
            self.saver.unpark();
            true
        } else {
            false
        }
    }
}

/// A link whose requests the caller reads, for tests of the sending side.
#[cfg(test)]
pub fn detached(capacity: usize) -> (SaveLink, rtrb::Consumer<Box<Settings>>) {
    let (requests, consumer) = rtrb::RingBuffer::new(capacity);
    let (files, _) = rtrb::RingBuffer::new(capacity);
    let link = SaveLink {
        requests,
        files,
        saver: std::thread::current(),
    };
    (link, consumer)
}

/// The saver thread; [`Saver::finish`] writes what is queued and joins it.
pub struct Saver {
    thread: JoinHandle<()>,
    stop: Arc<AtomicBool>,
}

impl Saver {
    /// Stops the thread after it has written every queued request.
    pub fn finish(self) {
        self.stop.store(true, Ordering::Release);
        self.thread.thread().unpark();
        let _ = self.thread.join();
    }
}

/// Starts a saver writing to `path`.
pub fn spawn(path: PathBuf) -> std::io::Result<(SaveLink, Saver)> {
    let (producer, mut consumer) = rtrb::RingBuffer::<Box<Settings>>::new(RING);
    let (files, mut file_requests) = rtrb::RingBuffer::<(PathBuf, Vec<u8>)>::new(RING);
    let stop = Arc::new(AtomicBool::new(false));
    let thread = {
        let stop = Arc::clone(&stop);
        std::thread::Builder::new()
            .name("slam-settings".into())
            .spawn(move || {
                loop {
                    // Read the flag first: what was queued before it was set is written.
                    let stopping = stop.load(Ordering::Acquire) || consumer.is_abandoned();
                    while let Ok(settings) = consumer.pop() {
                        if let Err(e) = write(&path, *settings) {
                            tracing::warn!("settings: {e}");
                        }
                    }
                    while let Ok((path, bytes)) = file_requests.pop() {
                        if let Err(e) = crate::atomic_file::write(&path, &bytes) {
                            tracing::warn!("{}: not saved: {e}", path.display());
                        }
                    }
                    // The link going away (an early return of the window) also ends it.
                    if stopping {
                        return;
                    }
                    std::thread::park_timeout(POLL);
                }
            })?
    };
    let link = SaveLink {
        requests: producer,
        files,
        saver: thread.thread().clone(),
    };
    Ok((link, Saver { thread, stop }))
}

/// Writes `settings` to `path`. The songs folder is the file's own: one given on the command
/// line is not saved. A file that is not TOML is left alone.
pub fn write(path: &Path, mut settings: Settings) -> Result<(), String> {
    let _file = FILE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let on_disk = file::load(path);
    if on_disk.status == LoadStatus::Broken {
        return Err(format!(
            "{} is not valid TOML, not overwriting it",
            path.display()
        ));
    }
    settings.paths = on_disk.settings.paths;
    file::save(path, &settings).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Sets the songs folder of the file at `path`, keeping everything else on disk. A file that
/// is not TOML is left alone.
pub fn write_songs(path: &Path, songs: &Path) -> Result<(), String> {
    let _file = FILE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let mut on_disk = file::load(path);
    if on_disk.status == LoadStatus::Broken {
        return Err(format!(
            "{} is not valid TOML, not overwriting it",
            path.display()
        ));
    }
    on_disk.settings.paths.songs = Some(songs.to_path_buf());
    file::save(path, &on_disk.settings).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Hands the game what was answered in the installer (ADR-0284): the language and the version
/// of the documents accepted, keeping everything else on disk.
pub fn write_setup_answers(path: &Path, language: &str, legal: u32) -> Result<(), String> {
    let _file = FILE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let mut on_disk = file::load(path);
    if on_disk.status == LoadStatus::Broken {
        return Err(format!(
            "{} is not valid TOML, not overwriting it",
            path.display()
        ));
    }
    let general = &mut on_disk.settings.general;
    general.language = Some(language.to_owned());
    general.legal_accepted = general.legal_accepted.max(legal);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)
            .map_err(|e| format!("cannot make {}: {e}", folder.display()))?;
    }
    file::save(path, &on_disk.settings).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

#[cfg(test)]
mod file_tests {
    use super::*;

    #[test]
    fn profile_file_requests_finish_in_order() {
        let root = std::env::temp_dir().join(format!("slam-profile-saver-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("notifications.json");
        let (mut link, saver) = spawn(root.join("slam.toml")).unwrap();
        assert!(link.request_file(path.clone(), b"first".to_vec()));
        assert!(link.request_file(path.clone(), b"second".to_vec()));
        saver.finish();
        assert_eq!(std::fs::read(path).unwrap(), b"second");
        std::fs::remove_dir_all(root).unwrap();
    }
}
