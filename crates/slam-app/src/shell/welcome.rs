//! The welcome window in the shell (ADR-0269): the quick setup over the screens. It opens by
//! itself once, at the first start with it, and from the settings after that; what the
//! player changes is in force and saved at once, the settings of another game come over only
//! when asked to. Closed at any moment, it keeps what was chosen.

use std::sync::mpsc;

use slam_play::input::Input;
use slam_ui::settings_screen::RowValue;
use slam_ui::welcome::{Id, STEPS, Welcome, WelcomeContent, WelcomeEvent, WelcomeFrame};

use super::*;
use crate::legal::{self, Document};
use crate::menu_sounds::MenuSound;
use crate::settings::import::{self, Import, Source};
use crate::settings::{Combo, KeySlot};

pub(super) use pages::DOCUMENTS_STEP;
mod pages;

use pages::GUIDE;

/// The least time between two layouts: a slider held or the scale on its way asks for one
/// every tick, more often than any screen shows them.
const LAYOUT_NS: u64 = 8_000_000;

const KEY_RETURN: u16 = 40;
const KEY_KEYPAD_ENTER: u16 = 88;

/// What the draw side shows of the window.
#[derive(Clone, Debug)]
pub struct WelcomeShown {
    pub content: Arc<WelcomeContent>,
    pub leaving: Option<Arc<WelcomeContent>>,
    /// The page with the option a stepper goes from, while it goes.
    pub swapped: Option<Arc<WelcomeContent>>,
    pub pictures: crate::guide_pictures::Handles,
    pub frame: WelcomeFrame,
}

/// What was found of the other games, read off the update thread.
#[derive(Clone, Debug, Default)]
pub(super) struct Games {
    pub(super) found: import::Found,
    pub(super) stable: Option<Import>,
    pub(super) lazer: Option<Import>,
}

impl Games {
    /// Looks for the games and reads their settings: file work.
    fn look(songs: Option<&Path>) -> Games {
        let found = import::detect(songs);
        let user = import::user_name(&|name| std::env::var_os(name));
        let read = |source, folder: &Option<PathBuf>| {
            let fs = crate::settings::stable::RealFs;
            import::read(source, folder.as_deref()?, &fs, user.as_deref())
        };
        Games {
            stable: read(Source::Stable, &found.stable),
            lazer: read(Source::Lazer, &found.lazer),
            found,
        }
    }

    pub(super) fn of(&self, source: Source) -> Option<&Import> {
        match source {
            Source::Stable => self.stable.as_ref(),
            Source::Lazer => self.lazer.as_ref(),
        }
    }
}

/// What a page was laid out for, besides what the window itself changes.
#[derive(Clone, PartialEq)]
struct LaidFor {
    language: u64,
    size: [f32; 2],
    theme: Theme,
    folder: Arc<str>,
    sets: usize,
    volumes: [f64; 3],
    /// The displays' and the output devices' lists, and the window as it is: the player may
    /// switch it with keys.
    lists: (u64, usize),
    window: slam_input::WindowState,
}

/// An option stepped to and not in force yet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pick {
    pub(super) id: Id,
    pub(super) option: usize,
    due_ns: u64,
}

/// A list stepped through takes effect this long after the last step: each resolution or
/// device on the way would blink or stop the music.
const PICK_NS: u64 = 800_000_000;

#[derive(Default)]
pub(super) struct WelcomeSide {
    /// The guide's pictures; `None` without their loader.
    pub(super) pictures: Option<crate::guide_pictures::PictureLink>,
    pub(super) window: Welcome,
    /// To open once the main menu is there.
    due: bool,
    /// The settings' button asked for it, at this step.
    pub(super) request: Option<usize>,
    pub(super) step: usize,
    pub(super) games: Option<Games>,
    looking: Option<mpsc::Receiver<Games>>,
    /// The songs folder the games were looked for beside.
    looked_beside: Option<PathBuf>,
    /// The game chosen to take the settings of; `chosen`: by the player.
    pub(super) source: Option<Source>,
    chosen: bool,
    /// The settings are as they come: the game found may be offered first.
    fresh: bool,
    pub(super) imported: Option<Source>,
    /// The key row that waits for a key, and what holds the key it could not take.
    pub(super) waiting: Option<KeySlot>,
    pub(super) refused: Option<KeySlot>,
    /// The document read and its section.
    pub(super) document: usize,
    pub(super) section: usize,
    pub(super) tab: usize,
    pub(super) place: usize,
    pub(super) tried: bool,
    pub(super) feature: usize,
    pub(super) pick: Option<Pick>,
    laid: Option<LaidFor>,
    /// The step of the page laid out last: what the player can have seen.
    laid_step: Option<usize>,
    dirty: bool,
    next_layout_ns: u64,
}

impl WelcomeSide {
    fn go(&mut self, step: usize) {
        self.step = step;
        self.waiting = None;
        self.refused = None;
        self.dirty = true;
    }
}

impl ShellState {
    /// Opens the window by itself, if this is the first start with it or the player has not
    /// accepted the documents of now (ADR-0281).
    pub fn greet_once(&mut self) {
        let general = &self.settings.general;
        self.welcome.due = !general.welcome_seen || general.legal_accepted < legal::VERSION;
    }

    pub fn welcome_open(&self) -> bool {
        self.welcome.window.is_open()
    }

    /// Opens the window on `step`. Allocates, and starts a thread that looks for
    /// the other games (navigation).
    pub(super) fn open_welcome(&mut self, step: usize, now_ns: u64) {
        self.close_popup();
        self.close_settings(now_ns);
        let toolbar = self.toolbar_layout();
        self.toolbar.pointer(-1.0, -1.0, &toolbar);
        let untouched = Settings {
            paths: self.settings.paths.clone(),
            ..Settings::default()
        };
        self.welcome = WelcomeSide {
            pictures: self.welcome.pictures.take(),
            window: std::mem::take(&mut self.welcome.window),
            fresh: self.settings == untouched,
            step,
            ..WelcomeSide::default()
        };
        self.look_for_games();
        self.device_list_request = true;
        if let Some(content) = self.lay_out_welcome() {
            self.welcome.window.open(content, now_ns, &self.theme);
            self.ui_sounds.push(MenuSound::Open);
        }
    }

    /// Looks for the other games beside the songs folder there is now, on a thread.
    fn look_for_games(&mut self) {
        let (tell, hear) = mpsc::channel();
        let songs = self.settings.paths.songs.clone();
        self.welcome.looked_beside.clone_from(&songs);
        let looking = std::thread::Builder::new()
            .name("slam-games".into())
            .spawn(move || {
                let _ = tell.send(Games::look(songs.as_deref()));
            });
        match looking {
            Ok(_) => self.welcome.looking = Some(hear),
            Err(e) => {
                tracing::warn!("welcome: cannot look for other games: {e}");
                self.welcome.games = Some(Games::default());
            }
        }
    }

    fn close_welcome(&mut self, now_ns: u64) {
        self.apply_pick();
        self.edit_from_welcome(true, |settings, _| settings.general.welcome_seen = true);
        self.welcome.waiting = None;
        self.welcome.window.close(now_ns, &self.theme);
        self.ui_sounds.push(MenuSound::Close);
    }

    /// Changes the settings: in force at once, saved when `done` (a slider let go).
    fn edit_from_welcome(&mut self, done: bool, change: impl FnOnce(&mut Settings, &Rows)) {
        let editing = self.editing.get_or_insert_with(|| self.settings.clone());
        change(editing, &self.rows);
        self.welcome.dirty = true;
        if done
            && panel::commit_settings(
                &mut self.settings,
                &mut self.editing,
                &mut self.save_request,
            )
        {
            self.settings_changed = true;
        }
    }

    fn lay_out_welcome(&mut self) -> Option<Arc<WelcomeContent>> {
        if self.localizer.is_none() {
            self.localizer = Localizer::builtin().ok().map(Arc::new);
        }
        let page = self.welcome_page(self.localizer.as_deref()?);
        let fonts = self
            .fonts
            .clone()
            .unwrap_or_else(|| Arc::new(FontRegistry::with_builtin()));
        self.welcome.laid = Some(self.welcome_laid_for());
        self.welcome.laid_step = Some(self.welcome.step);
        self.welcome.dirty = false;
        let [width, height] = self.size;
        Some(Arc::new(WelcomeContent::new(
            &page,
            fonts,
            &self.theme,
            width,
            height,
        )))
    }

    fn welcome_laid_for(&self) -> LaidFor {
        let audio = &self.live_settings().audio;
        LaidFor {
            language: self.localizer.as_ref().map_or(0, |l| l.generation()),
            size: self.size,
            theme: self.theme,
            folder: Arc::clone(&self.songs_folder),
            sets: self.song_select.list().sets.len(),
            volumes: [
                audio.master_volume,
                audio.music_volume,
                audio.hitsound_volume,
            ],
            lists: (
                self.rows.display_generation(),
                self.rows.device_choice(self.live_settings()).0,
            ),
            window: self.live_settings().window.state(),
        }
    }

    /// Input for the window: it takes everything while it is open.
    pub(super) fn welcome_input(&mut self, input: InputKind, now_ns: u64) -> bool {
        if !self.welcome.window.is_open() {
            return false;
        }
        if self.welcome.waiting.is_none() && self.hotkey(input) == Some(KeySlot::Screenshot) {
            self.request_screenshot();
            return true;
        }
        let event = match input {
            InputKind::Key {
                scancode,
                down: true,
            } => {
                self.welcome_key(scancode, now_ns);
                None
            }
            InputKind::MouseMove { .. } => {
                let before = self.welcome.window.hover();
                let event = self.welcome.window.pointer(self.cursor, now_ns);
                let hover = self.welcome.window.hover();
                if hover != before && hover.is_some() {
                    self.ui_sounds.push(MenuSound::Hover);
                }
                event
            }
            InputKind::MouseButton {
                button: MouseButton::Left,
                down: true,
            } => {
                if self.welcome.waiting.take().is_some() {
                    self.welcome.dirty = true;
                }
                self.welcome.window.press(self.cursor, now_ns)
            }
            InputKind::MouseButton {
                button: MouseButton::Left,
                down: false,
            } => self.welcome.window.release(self.cursor, now_ns),
            _ => None,
        };
        if let Some(event) = event {
            self.welcome_event(event, now_ns);
        }
        true
    }

    fn welcome_key(&mut self, scancode: u16, now_ns: u64) {
        if let Some(slot) = self.welcome.waiting {
            if scancode != KEY_ESCAPE {
                self.bind_from_welcome(slot, Input::Key(scancode));
            }
            self.welcome.waiting = None;
            self.welcome.dirty = true;
            return;
        }
        // The guide's key, tried.
        if self.welcome.step == pages::GUIDE_STEP && !self.welcome.tried {
            let place = GUIDE[self.welcome.tab].places[self.welcome.place];
            let pressed = Combo {
                // A modifier's own key is held by its own press.
                mods: if (224..=231).contains(&scancode) {
                    Mods::NONE
                } else {
                    self.mods()
                },
                input: Input::Key(scancode),
            };
            if place.key.and_then(|key| key.combo(&self.settings)) == Some(pressed) {
                self.welcome.tried = true;
                self.welcome.dirty = true;
                self.ui_sounds.push(MenuSound::ToggleOn);
                return;
            }
        }
        let step = self.welcome.step;
        match scancode {
            KEY_ESCAPE => self.close_welcome(now_ns),
            KEY_RETURN | KEY_KEYPAD_ENTER => {
                self.welcome_event(WelcomeEvent::Next, now_ns);
            }
            KEY_LEFT => self.welcome_event(WelcomeEvent::Back, now_ns),
            // Without what the button does on the way: an arrow brings nothing over.
            KEY_RIGHT if !self.walk_guide(true) && step + 1 < STEPS => {
                self.turn_welcome(step + 1);
            }
            _ => {}
        }
    }

    fn turn_welcome(&mut self, step: usize) {
        if step != self.welcome.step {
            self.apply_pick();
            self.welcome.go(step);
            self.show_place(0, 0);
            self.ui_sounds.push(MenuSound::Click);
        }
    }

    /// Puts the option stepped to in force.
    fn apply_pick(&mut self) {
        let Some(pick) = self.welcome.pick.take() else {
            return;
        };
        let Some(row) = pages::list_row(pick.id) else {
            return;
        };
        self.edit_from_welcome(true, |settings, rows| {
            rows.apply(settings, row as usize, RowValue::Choice(pick.option));
        });
    }

    fn show_section(&mut self, document: usize, section: usize) {
        if (document, section) != (self.welcome.document, self.welcome.section) {
            (self.welcome.document, self.welcome.section) = (document, section);
            self.welcome.dirty = true;
            self.ui_sounds.push(MenuSound::ClickSoft);
        }
    }

    fn show_place(&mut self, tab: usize, place: usize) {
        self.welcome.tab = tab;
        self.welcome.place = place;
        self.welcome.tried = false;
        self.welcome.dirty = true;
    }

    /// Goes to the guide's next place, or the one before; `false` when there is none that
    /// way, or on another step.
    fn walk_guide(&mut self, forward: bool) -> bool {
        if self.welcome.step != pages::GUIDE_STEP {
            return false;
        }
        let (tab, place) = (self.welcome.tab, self.welcome.place);
        let to = if forward {
            if place + 1 < GUIDE[tab].places.len() {
                (tab, place + 1)
            } else if tab + 1 < GUIDE.len() {
                (tab + 1, 0)
            } else {
                return false;
            }
        } else if place > 0 {
            (tab, place - 1)
        } else if tab > 0 {
            (tab - 1, GUIDE[tab - 1].places.len() - 1)
        } else {
            return false;
        };
        self.show_place(to.0, to.1);
        self.ui_sounds.push(MenuSound::Click);
        true
    }

    /// Binds `input` to `slot`; the other hit's key is exchanged for it, a hotkey's refused.
    fn bind_from_welcome(&mut self, slot: KeySlot, input: Input) {
        let combo = Combo::plain(input);
        if !Settings::key_allowed(slot, combo) {
            self.ui_sounds.push(MenuSound::Denied);
            return;
        }
        self.welcome.refused = None;
        let conflict = self.live_settings().key_conflict(slot, combo);
        if let Some(other) = conflict.filter(|other| other.is_hotkey()) {
            self.welcome.refused = Some(other);
            self.ui_sounds.push(MenuSound::Denied);
            return;
        }
        self.ui_sounds.push(MenuSound::ToggleOn);
        self.edit_from_welcome(true, |settings, _| {
            let old = settings.key(slot);
            if let Some(other) = conflict {
                settings.clear_key(other);
            }
            settings.bind_key(slot, combo);
            if let (Some(other), Some(old)) = (conflict, old.filter(|old| *old != combo)) {
                settings.bind_key(other, old);
            }
        });
    }

    fn welcome_event(&mut self, event: WelcomeEvent, now_ns: u64) {
        match event {
            WelcomeEvent::Close => self.close_welcome(now_ns),
            WelcomeEvent::Next if self.walk_guide(true) => {}
            // What was not shown yet is not agreed to.
            WelcomeEvent::Next
                if self.welcome.step == DOCUMENTS_STEP
                    && self.welcome.laid_step != Some(DOCUMENTS_STEP) => {}
            WelcomeEvent::Back if self.walk_guide(false) => {}
            WelcomeEvent::Back => {
                let Some(step) = self.welcome.step.checked_sub(1) else {
                    return;
                };
                self.turn_welcome(step);
                if step == pages::GUIDE_STEP {
                    // Where the player left it.
                    let last = GUIDE.len() - 1;
                    self.show_place(last, GUIDE[last].places.len() - 1);
                }
            }
            WelcomeEvent::Next => {
                if self.welcome.step == DOCUMENTS_STEP {
                    self.edit_from_welcome(true, |settings, _| {
                        settings.general.legal_accepted = legal::VERSION;
                    });
                }
                if self.welcome.step == pages::IMPORT_STEP {
                    self.import_from_welcome();
                }
                if self.welcome.step + 1 == STEPS {
                    self.close_welcome(now_ns);
                } else {
                    self.turn_welcome(self.welcome.step + 1);
                }
            }
            WelcomeEvent::Step(to) => self.turn_welcome(to.min(STEPS - 1)),
            WelcomeEvent::Control(id) => self.press_welcome(id),
            WelcomeEvent::Slide { id, to, done } => self.slide_welcome(id, to, done),
            WelcomeEvent::Arrow(pages::SKIN, way) => {
                let (count, now) = self.rows.skin_choice(&self.settings);
                if count > 1 {
                    let count = count as i32;
                    let to = (now as i32 + i32::from(way)).rem_euclid(count) as usize;
                    let name = to.checked_sub(1).and_then(|i| self.rows.skins().get(i));
                    self.select_skin(name.cloned());
                    self.welcome.dirty = true;
                    self.ui_sounds.push(MenuSound::ClickSoft);
                }
            }
            WelcomeEvent::Arrow(id, way) => {
                let Some(row) = pages::list_row(id) else {
                    return;
                };
                if self.welcome.pick.is_some_and(|pick| pick.id != id) {
                    self.apply_pick();
                }
                let Some((count, now)) = self.rows.list_of(row, self.live_settings()) else {
                    return;
                };
                let from = self.welcome.pick.map_or(now, |pick| pick.option);
                let count = count.max(1) as i32;
                self.welcome.pick = Some(Pick {
                    id,
                    option: (from as i32 + i32::from(way)).rem_euclid(count) as usize,
                    due_ns: now_ns.saturating_add(PICK_NS),
                });
                self.welcome.dirty = true;
                self.ui_sounds.push(MenuSound::ClickSoft);
            }
            WelcomeEvent::Tab(tab) if self.welcome.step == DOCUMENTS_STEP => {
                self.show_section(tab.min(Document::ALL.len() - 1), 0);
            }
            WelcomeEvent::Place(section) if self.welcome.step == DOCUMENTS_STEP => {
                self.show_section(self.welcome.document, section);
            }
            WelcomeEvent::Tab(tab) if tab != self.welcome.tab && tab < GUIDE.len() => {
                self.show_place(tab, 0);
                self.ui_sounds.push(MenuSound::ClickSoft);
            }
            WelcomeEvent::Place(place) if place < GUIDE[self.welcome.tab].places.len() => {
                self.show_place(self.welcome.tab, place);
                self.ui_sounds.push(MenuSound::ClickSoft);
            }
            WelcomeEvent::Feature(feature) => {
                self.welcome.feature = feature;
                self.welcome.dirty = true;
                self.ui_sounds.push(MenuSound::ClickSoft);
            }
            // Aside is the installer's.
            WelcomeEvent::Tab(_) | WelcomeEvent::Place(_) | WelcomeEvent::Aside => {}
        }
    }

    fn press_welcome(&mut self, id: Id) {
        let sound = match id {
            pages::LANGUAGE.. => {
                let language = usize::from(id - pages::LANGUAGE);
                self.edit_from_welcome(true, |settings, rows| {
                    rows.apply(settings, Row::Language as usize, RowValue::Choice(language));
                });
                MenuSound::ClickSoft
            }
            pages::FOLDER => {
                self.pick_folder();
                MenuSound::Click
            }
            pages::STABLE | pages::LAZER | pages::NOTHING => {
                self.welcome.source = match id {
                    pages::STABLE => Some(Source::Stable),
                    pages::LAZER => Some(Source::Lazer),
                    _ => None,
                };
                self.welcome.chosen = true;
                self.welcome.dirty = true;
                MenuSound::ClickSoft
            }
            pages::LEFT_KEY | pages::RIGHT_KEY => {
                self.welcome.waiting = pages::key_slot(id);
                self.welcome.refused = None;
                self.welcome.dirty = true;
                MenuSound::Click
            }
            pages::STANDARD | pages::PERFORMANCE => {
                self.edit_from_welcome(true, |settings, _| {
                    pages::set_performance(settings, id == pages::PERFORMANCE);
                });
                MenuSound::ClickSoft
            }
            pages::DOCUMENT => {
                let language = self
                    .localizer
                    .as_ref()
                    .map_or(legal::Language::English, |l| {
                        legal::Language::from_tag(&l.language().to_string())
                    });
                self.feedback_request = Some(crate::feedback::Kind::Document(
                    Document::ALL[self.welcome.document],
                    language,
                ));
                MenuSound::Click
            }
            pages::UI_SLAM | pages::UI_STABLE => {
                // With the interface, the screens that have their own look take it
                // (ADR-0320).
                let style = if id == pages::UI_STABLE {
                    crate::settings::UiStyle::Stable
                } else {
                    crate::settings::UiStyle::Slam
                };
                self.edit_from_welcome(true, |settings, _| {
                    if settings.general.ui_style != style {
                        style.apply_to(settings);
                    }
                });
                MenuSound::ClickSoft
            }
            pages::USUAL | pages::SPORT => {
                self.edit_from_welcome(true, |settings, _| {
                    pages::set_sport(settings, id == pages::SPORT);
                });
                MenuSound::ClickSoft
            }
            _ if pages::scheme_of(id).is_some() => {
                self.edit_from_welcome(true, |settings, _| {
                    if let Some(scheme) = pages::scheme_of(id) {
                        settings.general.colour_scheme = scheme;
                    }
                });
                MenuSound::ClickSoft
            }
            _ => {
                let Some(row) = pages::toggle_row(id) else {
                    return;
                };
                let on = !self
                    .rows
                    .toggle_of(row, self.live_settings())
                    .unwrap_or(false);
                self.edit_from_welcome(true, |settings, rows| {
                    rows.apply(settings, row as usize, RowValue::Toggle(on));
                });
                if on {
                    MenuSound::ToggleOn
                } else {
                    MenuSound::ToggleOff
                }
            }
        };
        self.ui_sounds.push(sound);
    }

    fn slide_welcome(&mut self, id: Id, to: f32, done: bool) {
        if let Some(row) = pages::rate_row(id) {
            let last = pages::RATES.len() - 1;
            let hz = pages::RATES[(to * last as f32).round() as usize];
            let settings = self.live_settings();
            if hz != pages::rate_of(row, settings, self.rows.refresh_hz()) {
                self.ui_sounds.push_at(MenuSound::SliderStep, to);
            }
            self.edit_from_welcome(done, |settings, rows| {
                rows.apply(settings, row as usize, RowValue::Slider(hz));
            });
            return;
        }
        let Some(row) = pages::slider_row(id) else {
            return;
        };
        let Some((min, max, step, before)) = self.rows.slider_of(row, self.live_settings()) else {
            return;
        };
        let value = min + ((max - min) * f64::from(to) / step).round() * step;
        if value != before {
            self.ui_sounds.push_at(MenuSound::SliderStep, to);
        }
        self.edit_from_welcome(done, |settings, rows| {
            rows.apply(settings, row as usize, RowValue::Slider(value));
        });
    }

    /// Takes the settings of the game chosen, once.
    fn import_from_welcome(&mut self) {
        let Some(source) = self.welcome.source else {
            return;
        };
        if self.welcome.imported == Some(source) {
            return;
        }
        let Some(mut import) = self
            .welcome
            .games
            .as_ref()
            .and_then(|games| games.of(source))
            .cloned()
        else {
            return;
        };
        self.keep_known_skin(&mut import);
        // The same skin chosen already keeps its profile.
        let skin = import
            .skin
            .take()
            .filter(|name| *name != self.settings.skin.name);
        self.edit_from_welcome(true, |settings, _| import.apply(settings));
        // The menus and the presets follow a skin chosen this way (ADR-0201), and the profile
        // of the one before goes (ADR-0194).
        if let Some(skin) = skin {
            self.select_skin(skin);
        }
        self.welcome.imported = Some(source);
        self.ui_sounds.push(MenuSound::Notify);
    }

    /// Leaves out a skin that is not among SLAM's: its folder may be another installation's.
    pub(super) fn keep_known_skin(&self, import: &mut Import) {
        if let Some(Some(name)) = &import.skin
            && !self.rows.skins().contains(name)
        {
            import.skin = None;
        }
    }

    /// Once per tick: opens it when it is due, takes what was found, lays the page out again
    /// after a change and hands the draw side its frame.
    pub(super) fn tick_welcome(&mut self, now_ns: u64, snapshot: &mut ShellSnapshot) {
        let request = self.welcome.request.take();
        let settled = self.intro.is_none()
            && matches!(self.stack.top(), AppScreen::Menu(_))
            && !self.stack.in_transition(now_ns);
        if let Some(step) = request {
            self.open_welcome(step, now_ns);
        } else if self.welcome.due && settled {
            // One who has seen the window only has the documents to read.
            let seen = self.settings.general.welcome_seen;
            self.open_welcome(if seen { DOCUMENTS_STEP } else { 0 }, now_ns);
        }
        if !self.welcome.window.shows(now_ns, &self.theme) {
            if snapshot.welcome.take().is_some()
                && let Some(pictures) = &mut self.welcome.pictures
            {
                pictures.hide();
            }
            return;
        }
        if self.welcome.pick.is_some_and(|pick| now_ns >= pick.due_ns) {
            self.apply_pick();
        }
        // Another songs folder may be another installation's.
        if self.welcome.window.is_open() && self.welcome.looked_beside != self.settings.paths.songs
        {
            self.look_for_games();
        }
        if let Some(games) = self
            .welcome
            .looking
            .as_ref()
            .and_then(|l| l.try_recv().ok())
        {
            if !self.welcome.chosen && self.welcome.fresh {
                self.welcome.source = if games.stable.is_some() {
                    Some(Source::Stable)
                } else {
                    games.lazer.is_some().then_some(Source::Lazer)
                };
            }
            self.welcome.games = Some(games);
            self.welcome.looking = None;
            self.welcome.dirty = true;
        }
        if self.welcome.window.is_open()
            && now_ns >= self.welcome.next_layout_ns
            && (self.welcome.dirty || self.welcome.laid != Some(self.welcome_laid_for()))
        {
            self.welcome.next_layout_ns = now_ns.saturating_add(LAYOUT_NS);
            let language = |laid: &Option<LaidFor>| laid.as_ref().map(|laid| laid.language);
            let before = language(&self.welcome.laid);
            if let Some(content) = self.lay_out_welcome() {
                // A new language fades in with the whole screen (ADR-0271).
                if language(&self.welcome.laid) == before {
                    self.welcome.window.show(content, now_ns);
                } else {
                    self.welcome.window.show_at_once(content, now_ns);
                }
                // What is under the pointer may be something else now.
                if !self.welcome.window.holds_slider() {
                    self.welcome.window.pointer(self.cursor, now_ns);
                }
            }
        }
        // From the step before on: they are there when the guide comes.
        let settings = self.editing.as_ref().unwrap_or(&self.settings);
        let language = settings.general.language.as_deref();
        let pictures = match &mut self.welcome.pictures {
            Some(pictures) if self.welcome.step + 1 >= pages::GUIDE_STEP => {
                pictures.show(language.unwrap_or(slam_ui::i18n::FALLBACK_LANGUAGE))
            }
            _ => Default::default(),
        };
        let window = &self.welcome.window;
        snapshot.welcome = window.content().map(|content| WelcomeShown {
            content: Arc::clone(content),
            leaving: window.leaving(now_ns, &self.theme).cloned(),
            swapped: window.swapped(now_ns, &self.theme).cloned(),
            pictures,
            frame: window.frame(now_ns, &self.theme),
        });
    }
}

/// What a preview shows of the window.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WelcomePreview {
    pub(crate) step: usize,
    pub(crate) tab: usize,
    pub(crate) place: usize,
    /// How long ago the player came to the step from the one before; `None`: long ago.
    pub(crate) turned_ms: Option<u64>,
}

impl ShellState {
    /// The window at `now_ns` with sample games, for the previews.
    pub(crate) fn preview_welcome(
        &mut self,
        preview: WelcomePreview,
        now_ns: u64,
    ) -> Option<WelcomeShown> {
        let stable = Import {
            master_volume: Some(1.0),
            music_volume: Some(0.3),
            hitsound_volume: Some(0.3),
            keys: [Some(Some(22)), Some(Some(7)), None],
            mouse_buttons: Some(false),
            sensitivity: Some(1.0),
            dim: Some(1.0),
            cursor_size: Some(1.0),
            skin: Some(None),
            beatmap_skins: Some(false),
            snaking_in: Some(true),
            hit_lighting: Some(false),
            key_overlay: Some(true),
            ..Import::default()
        };
        self.welcome.games = Some(Games {
            found: import::Found {
                stable: Some("/home/player/osu!".into()),
                lazer: None,
            },
            stable: Some(stable),
            lazer: None,
        });
        self.songs_folder = Arc::from("/home/player/osu!/Songs");
        self.welcome.source = Some(Source::Stable);
        self.welcome.step = preview.step.saturating_sub(1);
        let content = self.lay_out_welcome()?;
        let mut window = Welcome::default();
        window.open(content, 0, &self.theme);
        self.welcome.step = preview.step;
        (self.welcome.tab, self.welcome.place) = (preview.tab, preview.place);
        let content = self.lay_out_welcome()?;
        let since = preview
            .turned_ms
            .map_or(1, |ms| now_ns.saturating_sub(ms * 1_000_000));
        window.show(content, since);
        Some(WelcomeShown {
            content: Arc::clone(window.content()?),
            leaving: window.leaving(now_ns, &self.theme).cloned(),
            swapped: window.swapped(now_ns, &self.theme).cloned(),
            pictures: Default::default(),
            frame: window.frame(now_ns, &self.theme),
        })
    }
}

#[cfg(test)]
mod tests;
