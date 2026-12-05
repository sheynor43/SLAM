//! Watches the `Skins` folder (ADR-0200): a skin folder added or removed changes the list, a
//! file changed in a skin the player uses reloads that skin.
//!
//! The thread `slam-skin-watch` merges the file system's events and counts what changed in
//! two atomic generations; the update thread compares them each tick, without locks or
//! allocations.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use notify::event::{EventKind, ModifyKind};
use notify::{RecursiveMode, Watcher};

/// How long the folder stays quiet before what changed is told.
pub const QUIET: Duration = Duration::from_millis(300);
/// The longest a run of events holds back what changed.
pub const MAX_WAIT: Duration = Duration::from_secs(2);

/// What changed in the `Skins` folder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// A skin folder appeared, went away or was renamed.
    pub list: bool,
    /// A file of a skin the player uses changed.
    pub skin: bool,
}

impl Changes {
    fn any(self) -> bool {
        self.list || self.skin
    }

    fn merge(&mut self, other: Changes) {
        self.list |= other.list;
        self.skin |= other.skin;
    }
}

/// What the thread watches: the `Skins` folder and the skins in it the player uses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    /// The `Skins` folder; `None` watches nothing.
    pub root: Option<PathBuf>,
    /// The chosen skin's folder name.
    pub skin: Option<String>,
    /// The chosen skin profile's file (ADR-0192): its base and source skins are used too.
    pub profile: Option<PathBuf>,
}

/// Whether two wishes for a skin folder are the same: the same `Arc`, not an equal path, so
/// that a reload (a new `Arc` for the same folder, ADR-0200) loads the skin again.
pub fn same_folder(a: Option<&Arc<Path>>, b: Option<&Arc<Path>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// Whether a file name is an editor's or downloader's scratch file.
fn is_scratch(name: &std::ffi::OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    name.starts_with('.')
        || name.ends_with('~')
        || [".tmp", ".swp", ".part", ".crdownload"]
            .iter()
            .any(|ext| lower.ends_with(ext))
}

/// Whether an event of `kind` can change what a skin folder holds. Reads (`Access`) and
/// metadata never do: loading a skin must not reload it.
fn changes_content(kind: &EventKind) -> bool {
    match kind {
        EventKind::Create(_) | EventKind::Remove(_) | EventKind::Any => true,
        EventKind::Modify(ModifyKind::Metadata(_)) => false,
        EventKind::Modify(_) => true,
        EventKind::Access(_) | EventKind::Other => false,
    }
}

/// What an event of `kind` at `path` changes, given the `Skins` folder `root` and the folder
/// names of the skins in use, `own`.
pub fn classify(root: &Path, own: &[OsString], kind: &EventKind, path: &Path) -> Changes {
    if !changes_content(kind) {
        return Changes::default();
    }
    let Ok(relative) = path.strip_prefix(root) else {
        return Changes::default();
    };
    let mut parts = relative.components().filter_map(|c| match c {
        Component::Normal(name) => Some(name),
        _ => None,
    });
    let Some(first) = parts.next() else {
        // The `Skins` folder itself came or went.
        return Changes {
            list: true,
            skin: !own.is_empty(),
        };
    };
    let used = own.iter().any(|name| name == first);
    match parts.next_back() {
        // Directly in `Skins`: a folder came, went or was renamed; a file there is listed
        // again for nothing, which is cheap. Other changes to the entry are not: Windows
        // reports a folder whose files were written as modified.
        None => {
            let entry = matches!(
                kind,
                EventKind::Create(_)
                    | EventKind::Remove(_)
                    | EventKind::Modify(ModifyKind::Name(_))
                    | EventKind::Any
            );
            Changes {
                list: entry && !is_scratch(first),
                skin: entry && used,
            }
        }
        Some(last) => Changes {
            list: false,
            skin: used && !is_scratch(last),
        },
    }
}

/// Merges a run of changes into one: told [`QUIET`] after the last, or [`MAX_WAIT`] after
/// the first if they keep coming.
#[derive(Debug, Default)]
pub struct Coalescer {
    pending: Changes,
    first: Option<Instant>,
    last: Option<Instant>,
}

impl Coalescer {
    /// Notes `changes` seen at `now`.
    pub fn note(&mut self, changes: Changes, now: Instant) {
        if !changes.any() {
            return;
        }
        self.pending.merge(changes);
        self.first.get_or_insert(now);
        self.last = Some(now);
    }

    /// When the pending changes are due; `None` with nothing pending.
    pub fn deadline(&self) -> Option<Instant> {
        Some((self.last? + QUIET).min(self.first? + MAX_WAIT))
    }

    /// The pending changes, if they are due at `now`.
    pub fn take_due(&mut self, now: Instant) -> Option<Changes> {
        if self.deadline()? > now {
            return None;
        }
        self.first = None;
        self.last = None;
        Some(std::mem::take(&mut self.pending))
    }
}

/// The generations the thread counts and the update thread reads.
#[derive(Debug, Default)]
struct Generations {
    list: AtomicU64,
    skin: AtomicU64,
}

enum Input {
    Target(Target),
    Event(notify::Result<notify::Event>),
    Stop,
}

/// The update thread's end of the watch thread.
pub struct SkinWatch {
    generations: Arc<Generations>,
    inputs: mpsc::Sender<Input>,
    thread: Option<JoinHandle<()>>,
    /// The generations seen last: list, skin.
    seen: (u64, u64),
    /// The target sent last, so that an unchanged one is not sent again.
    target: Target,
}

impl SkinWatch {
    /// Starts the thread, watching nothing until [`SkinWatch::set_target`].
    pub fn spawn() -> std::io::Result<Self> {
        let generations = Arc::new(Generations::default());
        let (inputs, rx) = mpsc::channel();
        let events = inputs.clone();
        let shared = Arc::clone(&generations);
        let thread = std::thread::Builder::new()
            .name("slam-skin-watch".to_owned())
            .spawn(move || run(&rx, events, &shared))?;
        Ok(Self {
            generations,
            inputs,
            thread: Some(thread),
            seen: (0, 0),
            target: Target::default(),
        })
    }

    /// A watch without a thread, whose changes a test makes with [`SkinWatch::bump`].
    #[cfg(test)]
    pub(crate) fn detached() -> Self {
        let (inputs, _) = mpsc::channel();
        Self {
            generations: Arc::new(Generations::default()),
            inputs,
            thread: None,
            seen: (0, 0),
            target: Target::default(),
        }
    }

    /// Counts `changes` as the thread would.
    #[cfg(test)]
    pub(crate) fn bump(&self, changes: Changes) {
        if changes.list {
            self.generations.list.fetch_add(1, Ordering::Release);
        }
        if changes.skin {
            self.generations.skin.fetch_add(1, Ordering::Release);
        }
    }

    /// Watches `target` from now on. Sends (and allocates) only when it differs from the
    /// last one.
    pub fn set_target(&mut self, target: Target) {
        if target == self.target {
            return;
        }
        self.target = target.clone();
        let _ = self.inputs.send(Input::Target(target));
    }

    /// The target sent last.
    pub fn target(&self) -> &Target {
        &self.target
    }

    /// What changed since the last call. Neither blocks nor allocates.
    pub fn poll(&mut self) -> Changes {
        let list = self.generations.list.load(Ordering::Acquire);
        let skin = self.generations.skin.load(Ordering::Acquire);
        let changes = Changes {
            list: list != self.seen.0,
            skin: skin != self.seen.1,
        };
        self.seen = (list, skin);
        changes
    }
}

impl Drop for SkinWatch {
    fn drop(&mut self) {
        let _ = self.inputs.send(Input::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The folder names of the skins `target` uses: the chosen skin, and the base and source
/// skins of its profile, read here.
fn own_skins(target: &Target) -> Vec<OsString> {
    let mut own: Vec<OsString> = target.skin.iter().map(OsString::from).collect();
    if let Some(file) = &target.profile {
        match slam_skin::profile::SkinProfile::load(file) {
            Ok((profile, _)) => {
                own.extend(profile.base.iter().map(OsString::from));
                own.extend(
                    profile
                        .overrides
                        .values()
                        .filter_map(|source| match source {
                            slam_skin::profile::ElementSource::Skin(name) => {
                                Some(OsString::from(name))
                            }
                            _ => None,
                        }),
                );
            }
            Err(e) => tracing::debug!(file = %file.display(), "skin watch: profile not read: {e}"),
        }
    }
    own.sort();
    own.dedup();
    own
}

fn run(inputs: &mpsc::Receiver<Input>, events: mpsc::Sender<Input>, generations: &Generations) {
    let watcher = notify::recommended_watcher(move |event| {
        let _ = events.send(Input::Event(event));
    });
    let mut watcher = match watcher {
        Ok(watcher) => Some(watcher),
        Err(e) => {
            tracing::warn!("skin watch: cannot watch the file system: {e}");
            None
        }
    };
    let mut root: Option<PathBuf> = None;
    let mut own: Vec<OsString> = Vec::new();
    let mut coalescer = Coalescer::default();
    loop {
        let input = match coalescer.deadline() {
            Some(deadline) => {
                match inputs.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                    Ok(input) => Some(input),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
            None => match inputs.recv() {
                Ok(input) => Some(input),
                Err(_) => return,
            },
        };
        match input {
            Some(Input::Stop) => return,
            Some(Input::Target(target)) => {
                own = own_skins(&target);
                if target.root != root {
                    if let (Some(watcher), Some(old)) = (&mut watcher, &root) {
                        let _ = watcher.unwatch(old);
                    }
                    root = target.root;
                    if let (Some(watcher), Some(new)) = (&mut watcher, &root) {
                        watch(watcher, new);
                    }
                }
            }
            Some(Input::Event(Ok(event))) => {
                if let Some(root) = &root {
                    for path in &event.paths {
                        coalescer.note(classify(root, &own, &event.kind, path), Instant::now());
                    }
                }
            }
            Some(Input::Event(Err(e))) => tracing::debug!("skin watch: {e}"),
            None => {}
        }
        if let Some(changes) = coalescer.take_due(Instant::now()) {
            if changes.list {
                generations.list.fetch_add(1, Ordering::Release);
            }
            if changes.skin {
                generations.skin.fetch_add(1, Ordering::Release);
            }
            tracing::debug!(
                list = changes.list,
                skin = changes.skin,
                "skin watch: changed"
            );
        }
    }
}

/// Watches `root` with its skin folders, else `root` alone (the list still follows).
fn watch(watcher: &mut notify::RecommendedWatcher, root: &Path) {
    match watcher.watch(root, RecursiveMode::Recursive) {
        Ok(()) => {}
        Err(e) => {
            let _ = watcher.unwatch(root);
            tracing::warn!(
                root = %root.display(),
                "skin watch: cannot watch the skin folders, only the list follows: {e}"
            );
            if let Err(e) = watcher.watch(root, RecursiveMode::NonRecursive) {
                tracing::debug!(root = %root.display(), "skin watch: not watched: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use notify::event::{AccessKind, CreateKind, DataChange, MetadataKind, RemoveKind, RenameMode};

    use super::*;

    fn own() -> Vec<OsString> {
        vec![OsString::from("Mine"), OsString::from("Source")]
    }

    fn at(path: &str) -> Changes {
        at_kind(
            EventKind::Modify(ModifyKind::Data(DataChange::Content)),
            path,
        )
    }

    fn at_kind(kind: EventKind, path: &str) -> Changes {
        classify(Path::new("/s/Skins"), &own(), &kind, Path::new(path))
    }

    const LIST: Changes = Changes {
        list: true,
        skin: false,
    };
    const SKIN: Changes = Changes {
        list: false,
        skin: true,
    };
    const NONE: Changes = Changes {
        list: false,
        skin: false,
    };

    #[test]
    fn files_of_skins_in_use_reload_them() {
        assert_eq!(at("/s/Skins/Mine/cursor.png"), SKIN);
        assert_eq!(at("/s/Skins/Source/sub/hitcircle@2x.png"), SKIN);
        let create = EventKind::Create(CreateKind::File);
        assert_eq!(at_kind(create, "/s/Skins/Mine/skin.ini"), SKIN);
        let remove = EventKind::Remove(RemoveKind::File);
        assert_eq!(at_kind(remove, "/s/Skins/Mine/skin.ini"), SKIN);
    }

    #[test]
    fn other_skins_and_scratch_files_change_nothing() {
        assert_eq!(at("/s/Skins/Other/cursor.png"), NONE);
        assert_eq!(at("/s/Skins/Mine/.cursor.png.swp"), NONE);
        assert_eq!(at("/s/Skins/Mine/skin.ini~"), NONE);
        assert_eq!(at("/s/Skins/Mine/cursor.png.TMP"), NONE);
        assert_eq!(at("/s/Skins/Mine/a.crdownload"), NONE);
        assert_eq!(at("/elsewhere/Mine/cursor.png"), NONE);
    }

    #[test]
    fn reads_and_metadata_change_nothing() {
        let read = EventKind::Access(AccessKind::Read);
        assert_eq!(at_kind(read, "/s/Skins/Mine/cursor.png"), NONE);
        let attrs = EventKind::Modify(ModifyKind::Metadata(MetadataKind::AccessTime));
        assert_eq!(at_kind(attrs, "/s/Skins/Mine/cursor.png"), NONE);
        assert_eq!(at_kind(EventKind::Other, "/s/Skins/New"), NONE);
    }

    #[test]
    fn folders_in_skins_change_the_list() {
        let create = EventKind::Create(CreateKind::Folder);
        assert_eq!(at_kind(create, "/s/Skins/New"), LIST);
        let remove = EventKind::Remove(RemoveKind::Folder);
        assert_eq!(at_kind(remove, "/s/Skins/Old"), LIST);
        let rename = EventKind::Modify(ModifyKind::Name(RenameMode::To));
        assert_eq!(at_kind(rename, "/s/Skins/Renamed"), LIST);
        assert_eq!(at_kind(EventKind::Any, "/s/Skins/Unknown"), LIST);
        // The folder of a skin in use going away reloads it too (onto the fallback).
        let remove = EventKind::Remove(RemoveKind::Folder);
        assert_eq!(
            at_kind(remove, "/s/Skins/Mine"),
            Changes {
                list: true,
                skin: true
            }
        );
        // Writing into a folder is not a change of the folder entry.
        assert_eq!(at("/s/Skins/New"), NONE);
        assert_eq!(
            at_kind(EventKind::Modify(ModifyKind::Any), "/s/Skins/Mine"),
            NONE
        );
        let create = EventKind::Create(CreateKind::Folder);
        assert_eq!(at_kind(create, "/s/Skins/.hidden"), NONE);
    }

    #[test]
    fn the_skins_folder_itself_changes_everything_used() {
        let remove = EventKind::Remove(RemoveKind::Folder);
        assert_eq!(
            at_kind(remove, "/s/Skins"),
            Changes {
                list: true,
                skin: true
            }
        );
        let remove = EventKind::Remove(RemoveKind::Folder);
        let none_used = classify(Path::new("/s/Skins"), &[], &remove, Path::new("/s/Skins"));
        assert_eq!(none_used, LIST);
    }

    #[test]
    fn a_run_of_changes_is_told_once_after_quiet() {
        let t0 = Instant::now();
        let mut c = Coalescer::default();
        assert_eq!(c.deadline(), None);
        assert_eq!(c.take_due(t0), None);
        c.note(NONE, t0);
        assert_eq!(c.deadline(), None, "nothing to tell is not pending");
        c.note(SKIN, t0);
        c.note(LIST, t0 + Duration::from_millis(200));
        assert_eq!(c.deadline(), Some(t0 + Duration::from_millis(500)));
        assert_eq!(c.take_due(t0 + Duration::from_millis(499)), None);
        assert_eq!(
            c.take_due(t0 + Duration::from_millis(500)),
            Some(Changes {
                list: true,
                skin: true
            })
        );
        assert_eq!(c.deadline(), None);
        assert_eq!(c.take_due(t0 + Duration::from_secs(10)), None);
    }

    #[test]
    fn changes_that_keep_coming_are_told_by_the_max_wait() {
        let t0 = Instant::now();
        let mut c = Coalescer::default();
        let mut now = t0;
        while now < t0 + Duration::from_millis(1900) {
            c.note(SKIN, now);
            assert_eq!(c.take_due(now), None);
            now += Duration::from_millis(100);
        }
        c.note(SKIN, now);
        assert_eq!(c.deadline(), Some(t0 + MAX_WAIT));
        assert_eq!(c.take_due(t0 + MAX_WAIT), Some(SKIN));
        // The next run starts its own wait.
        c.note(SKIN, t0 + MAX_WAIT + Duration::from_millis(10));
        assert_eq!(
            c.deadline(),
            Some(t0 + MAX_WAIT + Duration::from_millis(10) + QUIET)
        );
    }

    #[test]
    fn profile_skins_are_in_use() {
        let dir = std::env::temp_dir().join(format!("slam-skin-watch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("p.json");
        let mut profile = slam_skin::profile::SkinProfile {
            base: Some("Base".to_owned()),
            ..Default::default()
        };
        profile.set_source(
            "cursor",
            Some(slam_skin::profile::ElementSource::Skin("Src".to_owned())),
        );
        profile.set_source("hitcircle", Some(slam_skin::profile::ElementSource::Files));
        profile.save(&file).unwrap();
        let target = Target {
            root: None,
            skin: Some("Chosen".to_owned()),
            profile: Some(file),
        };
        let own = own_skins(&target);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(own, ["Base", "Chosen", "Src"].map(OsString::from));
    }

    /// The real thread on a real folder: a new skin folder changes the list, a file in the
    /// chosen skin reloads it.
    #[test]
    fn the_thread_tells_what_changed_on_disk() {
        let base = std::env::temp_dir().join(format!("slam-skin-watch-run-{}", std::process::id()));
        let root = base.join("Skins");
        std::fs::create_dir_all(root.join("Mine")).unwrap();
        let mut watch = SkinWatch::spawn().unwrap();
        watch.set_target(Target {
            root: Some(root.clone()),
            skin: Some("Mine".to_owned()),
            profile: None,
        });
        let wait_for = |watch: &mut SkinWatch, want: fn(Changes) -> bool| {
            let until = Instant::now() + Duration::from_secs(10);
            let mut seen = Changes::default();
            while Instant::now() < until {
                seen.merge(watch.poll());
                if want(seen) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            false
        };
        // Let the thread take the target before anything changes.
        std::thread::sleep(Duration::from_millis(200));
        std::fs::write(root.join("Mine").join("cursor.png"), b"x").unwrap();
        let reloaded = wait_for(&mut watch, |c| c.skin);
        std::fs::create_dir(root.join("New")).unwrap();
        let listed = wait_for(&mut watch, |c| c.list);
        drop(watch);
        let _ = std::fs::remove_dir_all(&base);
        assert!(reloaded, "a file of the chosen skin reloads it");
        assert!(listed, "a new skin folder changes the list");
    }
}
