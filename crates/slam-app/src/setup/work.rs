//! What the installer does to the disk, and the thread that does it (ADR-0284): the window
//! never waits for a copy, a check or a measure.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use super::data::{self, Size};
use super::files::{self, Payload, Refusal};
use super::{APP_FOLDER, EXE, Installed, Links, Record, note};
use crate::settings::Dirs;
use crate::settings::dirs::read_pointer;

/// Where things are for this player.
#[derive(Clone, Debug)]
pub struct Env {
    /// The settings' folder and the data's usual one.
    pub usual: Dirs,
    pub payload: Payload,
    #[cfg(target_os = "linux")]
    pub places: super::links::linux::Places,
    #[cfg(windows)]
    pub places: super::links::windows::Places,
}

impl Env {
    pub fn detect() -> Option<Env> {
        Some(Env {
            usual: Dirs::installed()?,
            payload: Payload::of(crate::file_assoc::exe_path()?),
            #[cfg(target_os = "linux")]
            places: super::links::linux::Places::detect()?,
            #[cfg(windows)]
            places: super::links::windows::Places::detect()?,
        })
    }
}

impl Env {
    /// The folders now: the game may finish a move of its data while the installer is open.
    pub fn dirs(&self) -> Dirs {
        let mut dirs = self.usual.clone();
        if let Some(folder) = read_pointer(&self.usual).filter(|folder| folder.is_dir()) {
            dirs.data = folder;
        }
        dirs
    }

    /// Whether the data was moved to a disk that is not there: it cannot be deleted now, and
    /// what points at it must stay.
    pub fn data_is_away(&self) -> bool {
        read_pointer(&self.usual).is_some_and(|folder| !folder.is_dir())
    }

    /// Whether `folder` will do, for a game that moves from `from` or a new one.
    pub fn check(&self, folder: &Path, from: Option<&Path>, needed: u64) -> Result<u64, Refusal> {
        let own = self.usual.data.join(APP_FOLDER);
        let in_data = [&self.usual.data, &self.dirs().data]
            .into_iter()
            .any(|data| files::is_within(folder, data));
        if in_data && !files::is_within(folder, &own) {
            return Err(Refusal::Data);
        }
        match from {
            Some(from) => files::check_move(from, folder, needed),
            None => files::check(folder, needed),
        }
    }
}

/// What the player asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Install {
        folder: PathBuf,
        links: Links,
        language: String,
    },
    /// The files only: shortcuts stay as the player left them.
    Update(Installed),
    /// The files and the shortcuts anew.
    Reinstall(Installed),
    Move {
        from: Installed,
        to: PathBuf,
    },
    Remove {
        from: Installed,
        data: bool,
    },
}

/// Where the work stands, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    Files,
    Links,
    Finish,
}

/// What did not work, though the game is where it should be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    Links,
    /// The old copy, or some of the data, is still there.
    Leftovers,
    /// The answers did not reach the game: it asks them itself.
    Answers,
}

#[cfg(target_os = "linux")]
mod shortcuts {
    use super::*;
    use crate::file_assoc::xdg::System;
    use crate::setup::links::linux;

    pub fn apply(env: &Env, exe: &Path, links: Links) -> io::Result<()> {
        linux::apply(&env.places, exe, links, &mut System)
    }
    pub fn follow(env: &Env, from: &Path, to: &Path, links: Links) -> io::Result<()> {
        linux::follow(&env.places, from, to, links, &mut System)
    }
    pub fn forget(env: &Env, exe: &Path) -> io::Result<()> {
        linux::forget(&env.places, exe, &mut System)
    }
}

/// The Start menu, the desktop and Installed apps.
#[cfg(windows)]
mod shortcuts {
    use super::*;
    use crate::setup::Record;
    use crate::setup::links::windows::{self, Entry};

    /// What Installed apps shows of the game in `folder`.
    fn entry(folder: &Path) -> Entry {
        let record = Record::read(folder).unwrap_or_default();
        Entry {
            size: size_of(folder, &record),
            version: record.version,
            folder: folder.to_path_buf(),
        }
    }

    fn folder_of(exe: &Path) -> &Path {
        exe.parent().unwrap_or(exe)
    }

    pub fn apply(env: &Env, exe: &Path, links: Links) -> io::Result<()> {
        let folder = folder_of(exe);
        windows::install(&env.places, folder, links, &entry(folder))
    }
    pub fn follow(env: &Env, from: &Path, to: &Path, links: Links) -> io::Result<()> {
        let to_folder = folder_of(to);
        windows::follow(
            &env.places,
            folder_of(from),
            to_folder,
            links,
            &entry(to_folder),
        )
    }
    pub fn forget(env: &Env, exe: &Path) -> io::Result<()> {
        windows::forget(&env.places, folder_of(exe))
    }
}

/// Not made yet on this system (#510).
#[cfg(not(any(target_os = "linux", windows)))]
mod shortcuts {
    use super::*;

    fn unsupported() -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub fn apply(_: &Env, _: &Path, _: Links) -> io::Result<()> {
        unsupported()
    }
    pub fn follow(_: &Env, _: &Path, _: &Path, _: Links) -> io::Result<()> {
        unsupported()
    }
    pub fn forget(_: &Env, _: &Path) -> io::Result<()> {
        unsupported()
    }
}

/// A folder that will not do after all, as an error.
fn refused(refusal: Refusal) -> io::Error {
    io::Error::other(format!("the folder will not do: {refusal:?}"))
}

/// Does `action`. An error means the game is as it was before; a trouble, that it is in place
/// and something beside it is not. `cancel` stops it until the first thing has changed.
pub fn perform(
    env: &Env,
    action: &Action,
    cancel: &AtomicBool,
    tell: &dyn Fn(Step, f32),
) -> io::Result<Option<Trouble>> {
    if cancel.load(Ordering::Relaxed) {
        return Err(files::cancelled());
    }
    let mut trouble = None;
    let mut minor = |result: io::Result<()>, what: Trouble| {
        if let Err(e) = result {
            tracing::warn!("install: {what:?}: {e}");
            trouble.get_or_insert(what);
        }
    };
    let config = &env.usual.config;
    let copied = |done: f32| tell(Step::Files, done);
    match action {
        Action::Install {
            folder,
            links,
            language,
        } => {
            // Again: the folder may have changed since it was looked at.
            env.check(folder, None, 0).map_err(refused)?;
            files::install(&env.payload, folder, *links, cancel, &copied)?;
            tell(Step::Links, 1.0);
            minor(note(config, Some(folder), None), Trouble::Links);
            minor(
                shortcuts::apply(env, &folder.join(EXE), *links),
                Trouble::Links,
            );
            tell(Step::Finish, 1.0);
            let answers = crate::settings::saver::write_setup_answers(
                &config.join(crate::settings::FILE_NAME),
                language,
                crate::legal::VERSION,
            );
            minor(answers.map_err(io::Error::other), Trouble::Answers);
        }
        Action::Update(installed) | Action::Reinstall(installed) => {
            let links = installed.record.links;
            files::install(&env.payload, &installed.folder, links, cancel, &copied)?;
            tell(Step::Links, 1.0);
            minor(note(config, Some(&installed.folder), None), Trouble::Links);
            if matches!(action, Action::Reinstall(_)) {
                minor(
                    shortcuts::apply(env, &installed.exe(), links),
                    Trouble::Links,
                );
            } else {
                // Installed apps shows the version just put in place.
                #[cfg(windows)]
                minor(
                    super::links::windows::refresh_entry(
                        &env.places,
                        &installed.folder,
                        &env.payload.version,
                    ),
                    Trouble::Links,
                );
            }
            tell(Step::Finish, 1.0);
        }
        Action::Move { from, to } => {
            // The installed version goes, not the installer's own.
            let payload = Payload {
                version: from.record.version.clone(),
                files: from
                    .record
                    .files
                    .iter()
                    .map(|name| (name.clone(), from.folder.join(name)))
                    .collect(),
            };
            let links = from.record.links;
            env.check(to, Some(&from.folder), 0).map_err(refused)?;
            files::can_remove(&from.folder)?;
            files::install(&payload, to, links, cancel, &copied)?;
            tell(Step::Links, 1.0);
            // Without this the new copy is unknown: the old one stays, and only it.
            if let Err(e) = note(config, Some(to), Some(&from.folder)) {
                if let Err(e) = files::remove(to) {
                    tracing::warn!("install: {} stays: {e}", to.display());
                }
                return Err(e);
            }
            minor(
                shortcuts::follow(env, &from.exe(), &to.join(EXE), links),
                Trouble::Links,
            );
            tell(Step::Finish, 1.0);
            minor(files::remove(&from.folder).map(drop), Trouble::Leftovers);
        }
        Action::Remove { from, data } => {
            // Before the shortcuts go: a game that cannot be removed keeps them.
            files::can_remove(&from.folder)?;
            tell(Step::Links, 1.0);
            // First: a shortcut to nothing is worse than none.
            minor(shortcuts::forget(env, &from.exe()), Trouble::Links);
            tell(Step::Files, 1.0);
            files::remove(&from.folder)?;
            tell(Step::Finish, 1.0);
            minor(note(config, None, Some(&from.folder)), Trouble::Leftovers);
            if *data && !env.data_is_away() {
                minor(data::delete(&env.dirs(), &env.usual), Trouble::Leftovers);
            }
        }
    }
    Ok(trouble)
}

/// What the thread is asked.
#[derive(Debug)]
pub enum Job {
    /// Whether the folder will do; from the installed copy when it is to move.
    Check {
        folder: PathBuf,
        from: Option<PathBuf>,
        needed: u64,
    },
    /// How much data there is.
    Measure,
    Run(Action),
}

/// What it answers.
#[derive(Debug)]
pub enum Answer {
    Checked(PathBuf, Result<u64, Refusal>),
    Measured(Size),
    /// The game runs: the work waits for it to close.
    Busy(bool),
    At(Step, f32),
    /// `None`: the player cancelled.
    Done(Option<Result<Option<Trouble>, String>>),
}

/// The window's end of the thread. Dropped, it cancels the work and waits until the disk is
/// as it was.
pub struct Work {
    jobs: Option<Sender<Job>>,
    answers: Receiver<Answer>,
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Work {
    pub fn spawn(env: Env) -> io::Result<Work> {
        let (jobs, job_rx) = channel::<Job>();
        let (tell, answers) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&cancel);
        let thread = std::thread::Builder::new()
            .name("slam-setup".to_owned())
            .spawn(move || {
                while let Ok(job) = job_rx.recv() {
                    let answer = answer(&env, job, &stop, &tell);
                    if tell.send(answer).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Work {
            jobs: Some(jobs),
            answers,
            cancel,
            thread: Some(thread),
        })
    }

    pub fn ask(&self, job: Job) {
        if matches!(job, Job::Run(_)) {
            self.cancel.store(false, Ordering::Relaxed);
        }
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(job);
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// The next answer: `Empty` when there is none yet, `Disconnected` when the thread is
    /// gone and none will come.
    pub fn poll(&self) -> Result<Answer, TryRecvError> {
        self.answers.try_recv()
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        self.cancel();
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn answer(env: &Env, job: Job, cancel: &AtomicBool, tell: &Sender<Answer>) -> Answer {
    match job {
        Job::Check {
            folder,
            from,
            needed,
        } => {
            let checked = env.check(&folder, from.as_deref(), needed);
            Answer::Checked(folder, checked)
        }
        Job::Measure => Answer::Measured(data::size(&env.dirs(), &env.usual)),
        Job::Run(action) => {
            let mut waited = false;
            while crate::instance::is_running(&env.dirs().data) {
                if !waited {
                    waited = true;
                    let _ = tell.send(Answer::Busy(true));
                }
                if cancel.load(Ordering::Relaxed) {
                    return Answer::Done(None);
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            if waited {
                let _ = tell.send(Answer::Busy(false));
            }
            let done = perform(env, &action, cancel, &|step, done| {
                let _ = tell.send(Answer::At(step, done));
            });
            match done {
                Err(e) if files::is_cancel(&e) => Answer::Done(None),
                Err(e) => {
                    tracing::error!("install: {e}");
                    Answer::Done(Some(Err(e.to_string())))
                }
                Ok(trouble) => Answer::Done(Some(Ok(trouble))),
            }
        }
    }
}

/// The size of what is installed at `installed`, for the room a move needs.
pub fn size_of(folder: &Path, record: &Record) -> u64 {
    record
        .files
        .iter()
        .filter_map(|name| std::fs::metadata(folder.join(name)).ok())
        .map(|meta| meta.len())
        .sum()
}
