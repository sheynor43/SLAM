//! Managing the skin folders from the settings (ADR-0051): renaming a skin, exporting it as
//! an `.osk` and moving it to the trash. The file work runs on its own thread
//! (`slam-skins`), never on the update thread; the shell sends a [`Task`] and polls the
//! [`Report`].
//!
//! Every skin lives in the one `Skins` folder next to the songs folder, so each can be
//! renamed, exported and trashed; only the bundled default skin (it has no folder there) is
//! export-only. Deleting moves the folder into the system's trash; where there is none (or it
//! cannot take the folder) it goes to `<data>/trash/skins` instead, and the toast says so.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use slam_skin::profile::{ElementSource, SkinProfile};
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

use slam_ui::i18n::Localizer;

use crate::import::skin_folder_name;

/// Why a name typed for a skin is not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameError {
    /// Nothing but spaces, or nothing.
    Empty,
    /// Reserved characters, a device name or dots at the ends: not a safe folder name.
    Invalid,
    /// Another skin has the name.
    Taken,
}

/// The name `typed` gives the skin `current` among the skins `existing`, or why it cannot.
/// Spaces at the ends are dropped. The case is not told apart in the comparison (Windows
/// and macOS folders do not); the skin's own name, in whatever case, is not taken.
pub fn check_name(typed: &str, current: &str, existing: &[String]) -> Result<String, NameError> {
    let name = typed.trim();
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    if skin_folder_name(name).as_deref() != Some(name) {
        return Err(NameError::Invalid);
    }
    let lower = name.to_lowercase();
    let taken = existing
        .iter()
        .any(|other| other != current && other.to_lowercase() == lower);
    if taken {
        return Err(NameError::Taken);
    }
    Ok(name.to_owned())
}

/// Renames the folder `old` of `root` to `new`; it fails when `new` is there already.
pub fn rename_folder(root: &Path, old: &str, new: &str) -> io::Result<()> {
    let target = root.join(new);
    // On a case-insensitive file system a change of case is the same folder: allowed.
    if target.exists() && !old.eq_ignore_ascii_case(new) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            crate::failure::Failure::known(
                "settings-skin-rename-taken",
                format!("a skin named {new} already exists"),
            )
            .with_argument("name", new),
        ));
    }
    std::fs::rename(root.join(old), target)
}

/// Points the skin profiles of `profiles_dir` that name the skin `old` at `new`. Returns how
/// many files changed; an unreadable file is left alone.
pub fn rename_in_profiles(profiles_dir: &Path, old: &str, new: &str) -> usize {
    let Ok(entries) = std::fs::read_dir(profiles_dir) else {
        return 0;
    };
    let mut changed = 0;
    for path in entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
    {
        let Ok((mut profile, _)) = SkinProfile::load(&path) else {
            continue;
        };
        let mut touched = false;
        if profile.base.as_deref() == Some(old) {
            profile.base = Some(new.to_owned());
            touched = true;
        }
        for source in profile.overrides.values_mut() {
            if let ElementSource::Skin(name) = source
                && name == old
            {
                *name = new.to_owned();
                touched = true;
            }
        }
        if touched && profile.save(&path).is_ok() {
            changed += 1;
        }
    }
    changed
}

/// `dir/name.ext`, or `dir/name (2).ext`, `name (3).ext`… for the first free one.
fn free_file(dir: &Path, name: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{name}.{ext}"));
    if !first.exists() {
        return first;
    }
    (2u32..)
        .map(|i| dir.join(format!("{name} ({i}).{ext}")))
        .find(|p| !p.exists())
        .expect("an unbounded range always has a free name")
}

/// The files under `dir` as paths relative to it, `/` between the folders, sorted.
fn files_under(dir: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    let mut out = Vec::new();
    let mut stack = vec![(String::new(), dir.to_path_buf())];
    while let Some((prefix, folder)) = stack.pop() {
        for entry in std::fs::read_dir(&folder)? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let rel = format!("{prefix}{name}");
            let path = entry.path();
            if path.is_dir() {
                stack.push((format!("{rel}/"), path));
            } else {
                out.push((rel, path));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Zips the folder `skin` into `exports/<name>.osk` (`name (2)`… when taken), creating
/// `exports`; the files stand at the archive's root as the games' own skins do. Returns the
/// archive. The file appears whole or not at all.
pub fn export_osk(skin: &Path, exports: &Path, name: &str) -> io::Result<PathBuf> {
    let name = skin_folder_name(name).unwrap_or_else(|| "skin".to_owned());
    std::fs::create_dir_all(exports)?;
    let target = free_file(exports, &name, "osk");
    let partial = target.with_extension("osk.part");
    let written = write_zip(skin, &partial).and_then(|()| std::fs::rename(&partial, &target));
    if written.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    written.map(|()| target)
}

fn write_zip(skin: &Path, to: &Path) -> io::Result<()> {
    let files = files_under(skin)?;
    let mut zip = zip::ZipWriter::new(File::create(to)?);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (rel, path) in files {
        zip.start_file(rel, options).map_err(io::Error::other)?;
        io::copy(&mut File::open(path)?, &mut zip)?;
    }
    zip.finish().map_err(io::Error::other)?.flush()
}

/// Where a trashed skin went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trashed {
    /// The system's trash.
    System,
    /// SLAM's own trash folder: the system's was not available.
    Folder,
}

/// Moves the skin folder `skin` to the system's trash, else (`system` failed) into `trash`.
pub fn trash_skin(
    skin: &Path,
    trash: &Path,
    system: impl FnOnce(&Path) -> Result<(), String>,
) -> io::Result<Trashed> {
    match system(skin) {
        Ok(()) => Ok(Trashed::System),
        Err(e) => {
            tracing::warn!(
                "skins: the system trash did not take {}: {e}",
                skin.display()
            );
            move_to_trash(skin, trash).map(|_| Trashed::Folder)
        }
    }
}

/// Moves `path` to the system's trash.
fn system_trash(path: &Path) -> Result<(), String> {
    // Unit tests must not put their folders into the tester's trash.
    if cfg!(test) {
        return Err("the system trash is off in tests".to_owned());
    }
    trash::delete(path).map_err(|e| e.to_string())
}

/// Moves the skin folder `skin` into `trash` under its own name (`name (2)`… when taken),
/// creating `trash`. Returns where it went.
pub fn move_to_trash(skin: &Path, trash: &Path) -> io::Result<PathBuf> {
    let name = skin.file_name().and_then(|n| n.to_str()).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            crate::failure::Failure::known("skin-error-name", "the skin has no name"),
        )
    })?;
    std::fs::create_dir_all(trash)?;
    let target = (1u32..)
        .map(|i| {
            if i == 1 {
                trash.join(name)
            } else {
                trash.join(format!("{name} ({i})"))
            }
        })
        .find(|p| !p.exists())
        .expect("an unbounded range always has a free name");
    if std::fs::rename(skin, &target).is_err() {
        // Another volume: copy, then remove.
        copy_dir(skin, &target)?;
        std::fs::remove_dir_all(skin)?;
    }
    Ok(target)
}

/// Copies the folder `from` with everything in it into `to`.
pub(crate) fn copy_dir(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// The texts of the skin row's searchable list: the options' labels (the default skin, then
/// the folders) and, per option, where the skin comes from. Every skin is a folder in
/// `Skins`, the default one is built in and says nothing.
pub fn picker_texts(localizer: &Localizer, skins: &[String]) -> slam_ui::widgets::PickerTexts {
    let labels = crate::shell::rows::skin_options(localizer, skins)
        .into_iter()
        .map(String::into_boxed_str)
        .collect();
    let folder: Box<str> = localizer
        .format("settings-skin-source-folder", None)
        .into_owned()
        .into_boxed_str();
    let sources = std::iter::once(Box::from(""))
        .chain(skins.iter().map(|_| folder.clone()))
        .collect();
    (labels, sources)
}

/// A piece of file work for the skins thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Task {
    Rename {
        root: PathBuf,
        old: String,
        new: String,
        /// `<data>/skin-profiles`, whose files naming `old` follow the rename.
        profiles: Option<PathBuf>,
    },
    Export {
        /// The skin's folder; `None` is the built-in default skin.
        skin: Option<PathBuf>,
        exports: PathBuf,
        name: String,
    },
    Trash {
        skin: PathBuf,
        trash: PathBuf,
        name: String,
    },
}

/// What a finished task did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    Renamed { old: String, new: String },
    Exported { file: PathBuf },
    Trashed { name: String, to: Trashed },
}

/// The outcome of one task: what it did, or the error's text.
pub type Report = Result<Done, crate::failure::Failure>;

/// Does `task`; the work of the thread, a function of its own for tests.
pub fn run(task: Task) -> Report {
    match task {
        Task::Rename {
            root,
            old,
            new,
            profiles,
        } => {
            rename_folder(&root, &old, &new)?;
            if let Some(dir) = profiles {
                rename_in_profiles(&dir, &old, &new);
            }
            Ok(Done::Renamed { old, new })
        }
        Task::Export {
            skin,
            exports,
            name,
        } => {
            let folder = match skin {
                Some(folder) => folder,
                None => crate::default_skin::dir().map_err(|e| {
                    crate::failure::Failure::new("skin-error-default").with_detail(e)
                })?,
            };
            export_osk(&folder, &exports, &name)
                .map(|file| Done::Exported { file })
                .map_err(Into::into)
        }
        Task::Trash { skin, trash, name } => trash_skin(&skin, &trash, system_trash)
            .map(|to| Done::Trashed { name, to })
            .map_err(Into::into),
    }
}

/// The skins thread's handle: tasks in, reports out. The thread ends when this is dropped.
pub struct SkinWorker {
    tasks: Sender<Task>,
    reports: Receiver<Report>,
}

impl SkinWorker {
    /// Starts the thread, named `slam-skins`.
    pub fn spawn() -> io::Result<SkinWorker> {
        let (tasks, task_rx) = channel::<Task>();
        let (report_tx, reports) = channel();
        std::thread::Builder::new()
            .name("slam-skins".to_owned())
            .spawn(move || {
                while let Ok(task) = task_rx.recv() {
                    let report = run(task);
                    if let Err(e) = &report {
                        tracing::warn!("skins: {e}");
                    }
                    if report_tx.send(report).is_err() {
                        break;
                    }
                }
            })?;
        Ok(SkinWorker { tasks, reports })
    }

    /// Queues `task`; false when the thread is gone.
    pub fn submit(&self, task: Task) -> bool {
        self.tasks.send(task).is_ok()
    }

    /// The next finished task, if any. Does not allocate when there is none.
    pub fn poll(&self) -> Option<Report> {
        self.reports.try_recv().ok()
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "slam-skin-manage-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn skin_in(root: &Path, name: &str) -> PathBuf {
        let dir = root.join(name);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("skin.ini"), "[General]\nName: x\n").unwrap();
        std::fs::write(dir.join("sub/a.png"), [1u8, 2, 3]).unwrap();
        dir
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|n| (*n).to_owned()).collect()
    }

    #[test]
    fn a_name_must_be_filled_safe_and_free() {
        let all = names(&["Alpha", "Beta"]);
        assert_eq!(check_name("  ", "Alpha", &all), Err(NameError::Empty));
        assert_eq!(check_name("", "Alpha", &all), Err(NameError::Empty));
        for bad in ["a/b", "a:b", "what?", "tab\there", "CON", "..", "x*"] {
            assert_eq!(
                check_name(bad, "Alpha", &all),
                Err(NameError::Invalid),
                "{bad}"
            );
        }
        assert_eq!(check_name("beta", "Alpha", &all), Err(NameError::Taken));
        assert_eq!(check_name("Beta", "Alpha", &all), Err(NameError::Taken));
        assert_eq!(
            check_name("  Gamma ", "Alpha", &all),
            Ok("Gamma".to_owned())
        );
        // The skin's own name, in any case, is free to keep.
        assert_eq!(check_name("ALPHA", "Alpha", &all), Ok("ALPHA".to_owned()));
        assert_eq!(check_name("Alpha", "Alpha", &all), Ok("Alpha".to_owned()));
    }

    #[test]
    fn renaming_moves_the_folder_and_refuses_a_taken_name() {
        let root = temp_dir("rename");
        skin_in(&root, "Old");
        skin_in(&root, "Other");
        let failure =
            crate::failure::Failure::from(rename_folder(&root, "Old", "Other").unwrap_err());
        let loc = slam_ui::i18n::Localizer::builtin().unwrap();
        loc.set_language("zh-CN").unwrap();
        assert_eq!(failure.render(&loc), "名为“Other”的皮肤已存在");
        assert!(root.join("Old/skin.ini").exists());
        rename_folder(&root, "Old", "New").unwrap();
        assert!(!root.join("Old").exists());
        assert!(root.join("New/sub/a.png").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn profiles_naming_the_skin_follow_the_rename() {
        let root = temp_dir("profiles");
        let mut profile = SkinProfile {
            base: Some("Old".to_owned()),
            ..SkinProfile::default()
        };
        profile
            .overrides
            .insert("cursor".to_owned(), ElementSource::Skin("Old".to_owned()));
        profile.overrides.insert(
            "hitcircle".to_owned(),
            ElementSource::Skin("Keep".to_owned()),
        );
        profile.save(&root.join("mine.json")).unwrap();
        let unrelated = SkinProfile {
            base: Some("Keep".to_owned()),
            ..SkinProfile::default()
        };
        unrelated.save(&root.join("other.json")).unwrap();
        std::fs::write(root.join("broken.json"), "not json").unwrap();
        assert_eq!(rename_in_profiles(&root, "Old", "New"), 1);
        let (read, _) = SkinProfile::load(&root.join("mine.json")).unwrap();
        assert_eq!(read.base.as_deref(), Some("New"));
        assert_eq!(
            read.overrides["cursor"],
            ElementSource::Skin("New".to_owned())
        );
        assert_eq!(
            read.overrides["hitcircle"],
            ElementSource::Skin("Keep".to_owned())
        );
        assert_eq!(rename_in_profiles(&root.join("missing"), "a", "b"), 0);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_export_is_a_zip_with_the_skin_files_and_never_overwrites() {
        let root = temp_dir("export");
        let skin = skin_in(&root, "Cool");
        let exports = root.join("exports");
        let first = export_osk(&skin, &exports, "Cool").unwrap();
        assert_eq!(first, exports.join("Cool.osk"));
        let second = export_osk(&skin, &exports, "Cool").unwrap();
        assert_eq!(second, exports.join("Cool (2).osk"));
        assert!(!exports.join("Cool.osk.part").exists());

        let mut zip = zip::ZipArchive::new(File::open(&first).unwrap()).unwrap();
        let mut found: Vec<String> = zip
            .file_names()
            .filter_map(|n| n.ok())
            .map(|n| n.into_owned())
            .collect();
        found.sort();
        assert_eq!(found, ["skin.ini", "sub/a.png"]);
        let mut bytes = Vec::new();
        zip.by_name("sub/a.png")
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes, [1, 2, 3]);
        let mut ini = String::new();
        zip.by_name("skin.ini")
            .unwrap()
            .read_to_string(&mut ini)
            .unwrap();
        assert!(ini.contains("Name: x"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_export_name_is_made_safe() {
        let root = temp_dir("export-safe");
        let skin = skin_in(&root, "S");
        let file = export_osk(&skin, &root.join("e"), "a/b:c").unwrap();
        assert_eq!(file.file_name().unwrap(), "a_b_c.osk");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_trashed_skin_leaves_its_folder_and_keeps_its_files() {
        let root = temp_dir("trash");
        let skins = root.join("Skins");
        let skin = skin_in(&skins, "Gone");
        let trash = root.join("trash/skins");
        let first = move_to_trash(&skin, &trash).unwrap();
        assert_eq!(first, trash.join("Gone"));
        assert!(!skin.exists());
        assert!(first.join("sub/a.png").exists());
        // The same name again does not overwrite.
        let again = skin_in(&skins, "Gone");
        assert_eq!(
            move_to_trash(&again, &trash).unwrap(),
            trash.join("Gone (2)")
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_system_trash_takes_the_skin_or_the_folder_does() {
        let root = temp_dir("trash-system");
        let skins = root.join("Skins");
        let trash = root.join("trash/skins");
        // The system takes it: nothing is moved here.
        let skin = skin_in(&skins, "Sys");
        let to = trash_skin(&skin, &trash, |_| Ok(())).unwrap();
        assert_eq!(to, Trashed::System);
        assert!(skin.exists() && !trash.exists());
        // The system fails: the folder goes to SLAM's own trash.
        let to = trash_skin(&skin, &trash, |_| Err("no trash".to_owned())).unwrap();
        assert_eq!(to, Trashed::Folder);
        assert!(!skin.exists());
        assert!(trash.join("Sys/sub/a.png").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_worker_does_each_task_and_reports_failures() {
        let root = temp_dir("worker");
        let skins = root.join("Skins");
        skin_in(&skins, "A");
        let worker = SkinWorker::spawn().unwrap();
        assert!(worker.submit(Task::Rename {
            root: skins.clone(),
            old: "A".to_owned(),
            new: "B".to_owned(),
            profiles: None,
        }));
        let wait = || loop {
            if let Some(report) = worker.poll() {
                return report;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(
            wait(),
            Ok(Done::Renamed {
                old: "A".to_owned(),
                new: "B".to_owned()
            })
        );
        // The old name is gone: the same rename now fails.
        worker.submit(Task::Rename {
            root: skins.clone(),
            old: "A".to_owned(),
            new: "C".to_owned(),
            profiles: None,
        });
        assert!(wait().is_err());
        worker.submit(Task::Trash {
            skin: skins.join("B"),
            trash: root.join("trash"),
            name: "B".to_owned(),
        });
        assert_eq!(
            wait(),
            Ok(Done::Trashed {
                name: "B".to_owned(),
                to: Trashed::Folder,
            })
        );
        assert!(root.join("trash/B/skin.ini").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
