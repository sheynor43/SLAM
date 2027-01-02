//! The installer's screens (ADR-0284): which one is on, what the player's answers do, and what
//! the thread's do. [`pages`] words them.

use std::path::{Path, PathBuf};

use slam_input::FolderPick;
use slam_ui::i18n::Localizer;
use slam_ui::welcome::{Id, WelcomeEvent};

use super::data::Size;
use super::files::Refusal;
use super::work::{Action, Answer, Env, Job, Step, Trouble, size_of};
use super::{Installed, Links};
use crate::legal;

mod pages;

pub(crate) const RUSSIAN: Id = 1;
pub(crate) const ENGLISH: Id = 2;
pub(crate) const CHOOSE: Id = 3;
pub(crate) const USUAL: Id = 4;
pub(crate) const MENU: Id = 5;
pub(crate) const DESKTOP: Id = 6;
pub(crate) const COMMAND: Id = 7;
pub(crate) const GPU: Id = 8;
pub(crate) const SIMPLIFIED_CHINESE: Id = 9;
pub(crate) const KEEP: Id = 10;
pub(crate) const DELETE: Id = 11;
/// The first of the [`Choice`]s.
pub(crate) const CHOICES: Id = 20;

/// What to do with the installed copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    /// Another version than the installer's is there.
    Update,
    Reinstall,
    Move,
    Remove,
}

pub(crate) const ALL_CHOICES: [Choice; 4] = [
    Choice::Update,
    Choice::Reinstall,
    Choice::Move,
    Choice::Remove,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Screen {
    Language,
    Documents,
    Folder,
    Found,
    Move,
    Remove,
    Work,
    Done(Option<Trouble>),
    Failed(String),
}

/// What the window has to do for a step.
#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    /// Show the folder picker, from here.
    PickFolder(PathBuf),
    Close,
    /// Close, then start this.
    Start(PathBuf),
}

/// The installer on the update side.
pub struct Setup {
    pub(crate) screen: Screen,
    pub(crate) language: &'static str,
    pub(crate) document: usize,
    pub(crate) section: usize,
    pub(crate) usual_folder: PathBuf,
    pub(crate) folder: PathBuf,
    pub(crate) checked: Option<Result<u64, Refusal>>,
    pub(crate) links: Links,
    pub(crate) cards: usize,
    pub(crate) has_desktop: bool,
    pub(crate) needed: u64,
    pub(crate) installed: Option<Installed>,
    pub(crate) choice: Choice,
    pub(crate) delete_data: bool,
    pub(crate) data: Option<Size>,
    pub(crate) action: Option<Action>,
    pub(crate) busy: bool,
    pub(crate) at: (Step, f32),
    pub(crate) home: Option<PathBuf>,
    /// The game's data folder: picked, it means the usual place in it.
    data_folder: PathBuf,
    pub(crate) data_is_away: bool,
    jobs: Vec<Job>,
    cancel: bool,
    /// Something the page shows has changed.
    changed: bool,
}

/// The language of the player's system, of those the game speaks.
fn system_language() -> &'static str {
    if system_is_russian() { "ru" } else { "en" }
}

/// Whether the system speaks Russian: its locale variables.
#[cfg(not(windows))]
fn system_is_russian() -> bool {
    let set = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()));
    set.is_some_and(|value| legal::is_russian(&value))
}

/// Whether the system speaks Russian: the language of Windows' own interface, which `LANG`
/// does not tell there.
#[cfg(windows)]
fn system_is_russian() -> bool {
    // SAFETY: no arguments; reads the user's setting.
    let language = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    is_russian_language_id(language)
}

/// Whether a Windows language id is Russian, whatever the country (its low ten bits).
#[cfg(any(windows, test))]
pub(super) fn is_russian_language_id(id: u16) -> bool {
    const LANG_RUSSIAN: u16 = 0x19;
    id & 0x3ff == LANG_RUSSIAN
}

/// The game's folder within the one the player picked: itself when it is empty, has the game
/// or its name, else one of its own in it.
fn place_in(picked: &Path) -> PathBuf {
    let named = picked
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("slam"));
    let empty = std::fs::read_dir(picked).is_ok_and(|mut entries| entries.next().is_none());
    if named || empty || super::Record::read(picked).is_some() {
        picked.to_path_buf()
    } else {
        picked.join("SLAM")
    }
}

impl Setup {
    /// Looks at what is installed and starts where that leads.
    pub fn new(env: &Env, usual_folder: PathBuf) -> Setup {
        let saved = crate::settings::load(&env.usual.config.join(crate::settings::FILE_NAME))
            .settings
            .general
            .language;
        let language = match saved {
            Some(saved) if legal::is_russian(&saved) => "ru",
            Some(saved) if saved == "zh-CN" => "zh-CN",
            Some(_) => "en",
            None => system_language(),
        };
        let installed = super::installed(&env.usual.config).into_iter().next();
        #[cfg(target_os = "linux")]
        let (cards, has_desktop) = (
            super::links::linux::graphics_cards(),
            env.places.desktop.is_some(),
        );
        #[cfg(not(target_os = "linux"))]
        let (cards, has_desktop) = (1, true);
        let choice = match &installed {
            Some(copy) if copy.record.version == env.payload.version => Choice::Reinstall,
            _ => Choice::Update,
        };
        Setup {
            screen: if installed.is_some() {
                Screen::Found
            } else {
                Screen::Language
            },
            language,
            document: 0,
            section: 0,
            folder: usual_folder.clone(),
            usual_folder,
            checked: None,
            links: Links {
                menu: true,
                desktop: cfg!(windows) && has_desktop,
                command: false,
                discrete_gpu: cards > 1,
            },
            cards,
            has_desktop,
            needed: env.payload.size().unwrap_or(0),
            installed,
            choice,
            delete_data: false,
            data: None,
            action: None,
            busy: false,
            at: (Step::Files, 0.0),
            home: std::env::var_os("HOME").map(PathBuf::from),
            data_folder: env.usual.data.clone(),
            data_is_away: env.data_is_away(),
            jobs: Vec::new(),
            cancel: false,
            changed: true,
        }
    }

    /// The jobs for the thread since the last call.
    pub fn take_jobs(&mut self) -> Vec<Job> {
        std::mem::take(&mut self.jobs)
    }

    /// Whether the page is another one since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Whether the player cancelled the work since the last call.
    pub fn take_cancel(&mut self) -> bool {
        std::mem::take(&mut self.cancel)
    }

    /// Whether the window may be closed by its cross.
    pub(crate) fn closable(&self) -> bool {
        self.screen != Screen::Work
    }

    fn check(&mut self) {
        self.checked = None;
        let moving = self
            .installed
            .as_ref()
            .filter(|_| self.screen == Screen::Move);
        let needed = moving.map_or(self.needed, |copy| size_of(&copy.folder, &copy.record));
        self.jobs.push(Job::Check {
            folder: self.folder.clone(),
            from: moving.map(|copy| copy.folder.clone()),
            needed,
        });
    }

    /// The player answered the folder picker.
    pub fn picked(&mut self, pick: FolderPick) {
        // The picker may stay open behind the window while the player goes on.
        if !matches!(self.screen, Screen::Folder | Screen::Move) {
            return;
        }
        self.changed = true;
        match pick {
            FolderPick::Chosen(folder) => {
                self.folder = if folder == self.data_folder {
                    folder.join(super::APP_FOLDER)
                } else {
                    place_in(&folder)
                };
                self.check();
            }
            FolderPick::Cancelled => {}
            FolderPick::Failed(e) => tracing::warn!("install: no folder picker: {e}"),
        }
    }

    fn run(&mut self, action: Action) {
        self.at = (Step::Files, 0.0);
        self.busy = false;
        self.jobs.push(Job::Run(action.clone()));
        self.action = Some(action);
        self.screen = Screen::Work;
    }

    /// Where the work began, to go back to.
    fn before_work(&self) -> Screen {
        match &self.action {
            Some(Action::Move { .. }) => Screen::Move,
            Some(Action::Remove { .. }) => Screen::Remove,
            Some(Action::Update(_) | Action::Reinstall(_)) => Screen::Found,
            Some(Action::Install { .. }) | None => Screen::Folder,
        }
    }

    /// The thread's `answer`.
    pub fn answered(&mut self, answer: Answer) {
        self.changed = true;
        match answer {
            Answer::Checked(folder, checked) => {
                // Not of a folder left behind meanwhile.
                if folder == self.folder {
                    self.checked = Some(checked);
                }
            }
            Answer::Measured(size) => self.data = Some(size),
            Answer::Busy(busy) => self.busy = busy,
            Answer::At(step, done) => self.at = (step, done),
            Answer::Done(None) => {
                self.busy = false;
                self.screen = self.before_work();
            }
            Answer::Done(Some(Ok(trouble))) => self.screen = Screen::Done(trouble),
            Answer::Done(Some(Err(e))) => self.screen = Screen::Failed(e),
        }
    }

    /// Whether the game is there once the work is done.
    pub(crate) fn installed_exe(&self) -> Option<PathBuf> {
        let folder = match self.action.as_ref()? {
            Action::Install { folder, .. } => folder,
            Action::Update(copy) | Action::Reinstall(copy) => &copy.folder,
            Action::Move { to, .. } => to,
            Action::Remove { .. } => return None,
        };
        Some(folder.join(super::EXE))
    }

    /// Where a second copy goes: not into the data's folder, where the first one is.
    fn another_folder(&self) -> PathBuf {
        let home = self.home.clone();
        let home = home.or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from));
        home.map_or(self.usual_folder.clone(), |home| home.join("SLAM"))
    }

    fn next(&mut self) -> Option<Request> {
        match &self.screen {
            Screen::Language => self.screen = Screen::Documents,
            Screen::Documents => {
                self.screen = Screen::Folder;
                self.check();
            }
            Screen::Folder => {
                if matches!(self.checked, Some(Ok(_))) {
                    self.run(Action::Install {
                        folder: self.folder.clone(),
                        links: self.links,
                        language: self.language.to_owned(),
                    });
                }
            }
            Screen::Found => {
                let copy = self.installed.clone()?;
                match self.choice {
                    Choice::Update => self.run(Action::Update(copy)),
                    Choice::Reinstall => self.run(Action::Reinstall(copy)),
                    Choice::Move => {
                        self.screen = Screen::Move;
                        // Nothing chosen yet: the installed one will not do.
                        self.folder = copy.folder;
                        self.checked = None;
                    }
                    Choice::Remove => {
                        self.delete_data = false;
                        self.screen = Screen::Remove;
                        self.jobs.push(Job::Measure);
                    }
                }
            }
            Screen::Move => {
                if matches!(self.checked, Some(Ok(_))) {
                    let from = self.installed.clone()?;
                    let to = self.folder.clone();
                    self.run(Action::Move { from, to });
                }
            }
            Screen::Remove => {
                let from = self.installed.clone()?;
                let data = self.delete_data;
                self.run(Action::Remove { from, data });
            }
            Screen::Work => {}
            Screen::Done(_) => {
                return Some(self.installed_exe().map_or(Request::Close, Request::Start));
            }
            Screen::Failed(_) => self.screen = self.before_work(),
        }
        None
    }

    fn back(&mut self) -> Option<Request> {
        match &self.screen {
            Screen::Documents => self.screen = Screen::Language,
            Screen::Folder => self.screen = Screen::Documents,
            Screen::Move | Screen::Remove => self.screen = Screen::Found,
            Screen::Work => self.cancel = true,
            Screen::Done(_) => return Some(Request::Close),
            Screen::Language | Screen::Found | Screen::Failed(_) => {}
        }
        None
    }

    fn pressed(&mut self, id: Id) -> Option<Request> {
        match id {
            RUSSIAN => self.language = "ru",
            ENGLISH => self.language = "en",
            SIMPLIFIED_CHINESE => self.language = "zh-CN",
            CHOOSE => {
                let start = self.folder.ancestors().find(|path| path.is_dir());
                return Some(Request::PickFolder(
                    start.unwrap_or(Path::new("/")).to_path_buf(),
                ));
            }
            USUAL => {
                self.folder = self.usual_folder.clone();
                self.check();
            }
            MENU => self.links.menu = !self.links.menu,
            DESKTOP => self.links.desktop = !self.links.desktop,
            COMMAND => self.links.command = !self.links.command,
            GPU => self.links.discrete_gpu = !self.links.discrete_gpu,
            KEEP => self.delete_data = false,
            DELETE => self.delete_data = !self.data_is_away,
            _ => {
                if let Some(choice) = id
                    .checked_sub(CHOICES)
                    .and_then(|i| ALL_CHOICES.get(usize::from(i)))
                {
                    self.choice = *choice;
                }
            }
        }
        None
    }

    /// What the player did in the window.
    pub fn event(&mut self, event: WelcomeEvent) -> Option<Request> {
        self.changed = true;
        match event {
            WelcomeEvent::Close if self.closable() => return Some(Request::Close),
            WelcomeEvent::Next => return self.next(),
            WelcomeEvent::Back => return self.back(),
            // Another copy: the same steps as the first.
            WelcomeEvent::Aside if self.screen == Screen::Found => {
                self.screen = Screen::Language;
                self.usual_folder = self.another_folder();
                self.folder = self.usual_folder.clone();
            }
            WelcomeEvent::Control(id) => return self.pressed(id),
            WelcomeEvent::Tab(tab) if tab < legal::Document::ALL.len() => {
                self.document = tab;
                self.section = 0;
            }
            WelcomeEvent::Place(section) => self.section = section,
            _ => {}
        }
        None
    }

    /// The page of the screen that is on. Allocates.
    pub fn page(&self, localizer: &Localizer) -> slam_ui::welcome::Page {
        pages::page(self, localizer)
    }
}

#[cfg(test)]
mod tests;
