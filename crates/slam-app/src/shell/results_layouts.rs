//! The results layouts (ADR-0301) on the update thread: the layouts screen in its results
//! mode, the requests it sends to the `slam-results-layouts` thread, the pictures of the
//! layouts, and the section of the one in use for the results screen.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use slam_ui::hud_editor::SaveProblem;
use slam_ui::hud_layout::LayoutElement;
use slam_ui::hud_screen::{Badge, HudScreen, LayoutRow, Message, Picture, ScreenEvent};
use slam_ui::results::choice::ResultsChoice;
use slam_ui::screen::Nav;

use super::{AppScreen, ShellState, rows};
use std::path::{Path, PathBuf};

use crate::hud_layouts::sprites::SkinRef;
use crate::hud_layouts::worker::{LayoutsLink, Reply, Request};
use crate::hud_layouts::{LayoutEntry, LayoutId, LayoutStore, Section, results_builtin};
use crate::results_images::{ResultsImagesLink, SectionImages, image_file};

/// The id of "Like lazer".
fn like_lazer() -> LayoutId {
    LayoutId::parse(ResultsChoice::Skin.id()).expect("a built-in id")
}

/// Whether `id` is "Like lazer" (or the old setting's choice, which shows it).
fn is_like_lazer(id: &LayoutId) -> bool {
    matches!(
        ResultsChoice::from_id(id.as_str()),
        Some(ResultsChoice::Skin | ResultsChoice::FromStyle)
    )
}

/// Whether the skin's results `section` is a screen of its own: neither one of the
/// built-in ones nor without anything SLAM draws. lazer's Argon panels are drawn
/// (ADR-0307).
fn shows_own_screen(section: &[LayoutElement]) -> bool {
    let stable = slam_ui::results::legacy::is_stable_section(section);
    let parts = section
        .iter()
        .any(|e| slam_ui::results::parts::Part::of(&e.component).is_some());
    let builtin = |choice| results_builtin(choice).results == section;
    (stable || parts) && !builtin(ResultsChoice::Stable) && !builtin(ResultsChoice::Slam)
}

/// A section shown and the folder of its sprites, if it has its own.
type ShownSection = (Option<Arc<[LayoutElement]>>, Option<PathBuf>);

/// The layout a new one copies, and the one the settings fall back to when theirs goes.
const SLAM: &str = "builtin:slam";

/// What the draw side shows of the results layouts on the layouts screen: the selected
/// one's section, and each row's for its thumbnail (`None`: not read yet).
#[derive(Debug, Default)]
pub struct ResultsPictures {
    pub selected: Option<Arc<[LayoutElement]>>,
    /// The own images of the selected one (ADR-0302).
    pub selected_images: Option<SectionImages>,
    pub rows: Vec<Option<Arc<[LayoutElement]>>>,
}

/// The results layouts' side of the shell.
#[derive(Default)]
pub struct ResultsSide {
    pub(super) link: Option<LayoutsLink>,
    pub(super) store: Option<LayoutStore>,
    pub(super) entries: Vec<LayoutEntry>,
    /// The layouts screen shows these rather than the HUD's.
    pub(super) shown: bool,
    deleting: Option<LayoutId>,
    /// The sections read so far, by layout.
    known: HashMap<LayoutId, Arc<[LayoutElement]>>,
    asked: HashSet<LayoutId>,
    /// The built-in sections: SLAM's and stable's components (ADR-0303).
    builtin: [Option<Arc<[LayoutElement]>>; 2],
    /// The skin folder "Like lazer" is read from (ADR-0301), as the menu's skin: `None`
    /// inside for the default skin, `None` before the first.
    skin_of: Option<Option<Arc<Path>>>,
    /// Whether the "Like lazer" read is a screen of the skin's own, not a built-in one.
    like_lazer_own: bool,
    /// Its id, made once.
    like_lazer_id: Option<LayoutId>,
    pictures: Option<Arc<ResultsPictures>>,
    /// What [`Self::pictures`] was made of: the selected row and the reads.
    pictures_of: Option<(usize, u64)>,
    /// Goes up with every read.
    reads: u64,
    /// The section of the player's own layout in use, for the results screen.
    pub(super) active: Option<Arc<[LayoutElement]>>,
    /// The thread of the own images (ADR-0302).
    pub(super) images: Option<ResultsImagesLink>,
    /// The files the shown layouts' images are in, as last asked for.
    wanted: Vec<(Arc<Path>, f32)>,
    /// What the image lists were made of: the sections shown and the images in.
    images_of: Option<ImagesOf>,
    /// The own images of the section in use, of the edited one and of the selected one.
    pub(super) active_images: Option<SectionImages>,
    pub(super) editor_images: Option<SectionImages>,
    picture_images: Option<SectionImages>,
}

/// What the image lists were made of.
#[derive(Clone, PartialEq)]
struct ImagesOf {
    sections: [Option<(*const LayoutElement, usize)>; 3],
    revision: u64,
}

// The pointers are only compared, never read.
unsafe impl Send for ImagesOf {}

impl std::fmt::Debug for ResultsSide {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResultsSide")
            .field("entries", &self.entries.len())
            .field("shown", &self.shown)
            .finish_non_exhaustive()
    }
}

impl ResultsSide {
    pub(super) fn send(&self, request: Request) {
        if let Some(link) = &self.link {
            link.send(request);
        }
    }

    fn builtin(&mut self, id: &LayoutId) -> Arc<[LayoutElement]> {
        let choice = match ResultsChoice::from_id(id.as_str()) {
            Some(ResultsChoice::Stable) => ResultsChoice::Stable,
            _ => ResultsChoice::Slam,
        };
        let slot = &mut self.builtin[usize::from(choice == ResultsChoice::Stable)];
        Arc::clone(slot.get_or_insert_with(|| results_builtin(choice).results.into()))
    }

    /// The section of `entry`, if known; asks for it otherwise.
    fn section_of(&mut self, entry: &LayoutId) -> Option<Arc<[LayoutElement]>> {
        if entry.is_builtin() && !is_like_lazer(entry) {
            return Some(self.builtin(entry));
        }
        if let Some(known) = self.known.get(entry) {
            return Some(Arc::clone(known));
        }
        if self.asked.insert(entry.clone()) {
            let skin = match (is_like_lazer(entry), &self.skin_of) {
                (true, Some(Some(dir))) => SkinRef {
                    dir: Some(dir.to_path_buf()),
                    profile: None,
                },
                _ => Default::default(),
            };
            self.send(Request::Open {
                id: entry.clone(),
                skin,
            });
        }
        None
    }

    /// The section of "Like lazer" of the skin followed, if read; asks for it otherwise.
    /// Makes nothing once it has its id.
    fn like_lazer_section(&mut self) -> Option<Arc<[LayoutElement]>> {
        let id = self.like_lazer_id.get_or_insert_with(like_lazer);
        if let Some(known) = self.known.get(id) {
            return Some(Arc::clone(known));
        }
        if self.asked.contains(id) {
            return None;
        }
        let id = id.clone();
        self.section_of(&id)
    }

    /// Follows the skin "Like lazer" is read from: another one forgets what was read.
    fn follow_skin(&mut self, skin: Option<&Arc<Path>>) {
        let same = match (&self.skin_of, skin) {
            (Some(Some(a)), Some(b)) => Arc::ptr_eq(a, b),
            (Some(None), None) => true,
            _ => false,
        };
        if same {
            return;
        }
        let first = self.skin_of.is_none();
        self.skin_of = Some(skin.cloned());
        if first {
            return;
        }
        self.known.retain(|id, _| !is_like_lazer(id));
        self.asked.retain(|id| !is_like_lazer(id));
        self.like_lazer_own = false;
        self.reads += 1;
    }

    /// Takes a section read from the disk; "Like lazer" only of the skin followed now.
    fn learn_of(&mut self, id: LayoutId, skin: &SkinRef, elements: Vec<LayoutElement>) {
        let followed = self.skin_of.as_ref().map(|s| s.as_deref());
        if is_like_lazer(&id) && followed != Some(skin.dir.as_deref()) {
            self.asked.remove(&id);
            return;
        }
        if is_like_lazer(&id) {
            self.like_lazer_own = shows_own_screen(&elements);
        }
        self.learn(id, elements);
    }

    /// Takes a section read from the disk.
    fn learn(&mut self, id: LayoutId, elements: Vec<LayoutElement>) {
        self.asked.remove(&id);
        self.known.insert(id, elements.into());
        self.reads += 1;
    }

    /// The pictures for the draw side, while the screen shows the results layouts.
    pub(super) fn pictures(&self) -> Option<Arc<ResultsPictures>> {
        self.shown.then(|| self.pictures.clone()).flatten()
    }

    /// The `seq` the frame of the images' last tick must carry.
    pub(super) fn images_seq(&self) -> u32 {
        self.images.as_ref().map_or(0, ResultsImagesLink::seq)
    }
}

/// The images of `section`, whose sprites are in `sprites`, among those in.
fn section_images(
    link: &ResultsImagesLink,
    section: Option<&Arc<[LayoutElement]>>,
    sprites: Option<&Path>,
) -> Option<SectionImages> {
    let (section, sprites) = (section?, sprites?);
    let images: Vec<_> = section
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            let (path, _) = image_file(sprites, e)?;
            Some((i, link.get(&path)?.clone()))
        })
        .take(slam_ui::results::images::MAX_IMAGES)
        .collect();
    (!images.is_empty()).then(|| images.into())
}

impl ShellState {
    /// The skin the results layouts are shown and edited with: the menu's, whose
    /// "Like lazer" the preview reads, with the profile a play takes (ADR-0313).
    pub(super) fn results_skin_ref(&mut self) -> SkinRef {
        let dir = self.menu_skin().map(|dir| dir.to_path_buf());
        let settings = self.editing.as_ref().unwrap_or(&self.settings);
        SkinRef {
            dir,
            profile: super::live::skin_profile(settings),
        }
    }
    /// A shell whose results layouts thread is `link`, on `store` (ADR-0301); asks it for
    /// the list at once.
    /// A shell whose results layouts' own images come through `link` (ADR-0302).
    pub fn with_results_images(mut self, link: ResultsImagesLink) -> ShellState {
        self.results_layouts.images = Some(link);
        self
    }

    pub fn with_results_layouts(mut self, link: LayoutsLink, store: LayoutStore) -> ShellState {
        link.send(Request::List);
        self.results_layouts.link = Some(link);
        self.results_layouts.store = Some(store);
        self
    }

    /// The name a results layout is shown by.
    fn results_title(&self, entry: &LayoutEntry) -> String {
        match (ResultsChoice::from_id(entry.id.as_str()), &self.localizer) {
            (Some(choice), Some(l)) if entry.builtin => l
                .format(rows::results_layout_key(choice), None)
                .into_owned(),
            _ => entry.name.clone(),
        }
    }

    /// What a card says of its layout.
    fn results_note(&self, entry: &LayoutEntry) -> String {
        let Some(l) = &self.localizer else {
            return String::new();
        };
        let key = match ResultsChoice::from_id(entry.id.as_str()) {
            Some(ResultsChoice::Stable) if entry.builtin => "results-layouts-about-stable",
            Some(ResultsChoice::Skin) if entry.builtin => "results-layouts-about-skin",
            Some(_) if entry.builtin => "results-layouts-about-slam",
            _ => "results-layouts-about-own",
        };
        l.format(key, None).into_owned()
    }

    /// The rows of the screen and the active one: the layout in the settings, or SLAM when
    /// it is not listed (the results screen falls back to it too).
    fn results_rows(&self) -> (Arc<[LayoutRow]>, Option<usize>) {
        let rows: Arc<[LayoutRow]> = self
            .results_layouts
            .entries
            .iter()
            .map(|e| LayoutRow {
                name: self.results_title(e),
                note: self.results_note(e),
                badge: match ResultsChoice::from_id(e.id.as_str()) {
                    Some(ResultsChoice::Stable | ResultsChoice::Skin) if e.builtin => {
                        Badge::FollowsSkin
                    }
                    _ => Badge::Independent,
                },
                builtin: e.builtin,
            })
            .collect();
        // The panel's draft when it is open: what the settings' list shows is the active
        // one here too (ADR-0313).
        let settings = self.live_settings();
        let shown = settings.results.choice().shown();
        let id = match settings.results.is_own() {
            true => settings.results.layout.as_str(),
            false => shown.id(),
        };
        let entries = &self.results_layouts.entries;
        let active = entries
            .iter()
            .position(|e| e.id.as_str() == id)
            .or_else(|| entries.iter().position(|e| e.id.as_str() == SLAM));
        (rows, active)
    }

    /// Opens the layouts screen on the results layouts over the screen shown. Not over a
    /// play. Allocates, as a navigation.
    pub(super) fn open_results_layouts(&mut self, now_ns: u64) {
        if self.playing() || matches!(self.stack.top(), AppScreen::HudLayouts(_)) {
            return;
        }
        self.close_settings(now_ns);
        self.results_layouts.shown = true;
        let mut screen = HudScreen::new(now_ns);
        screen.set_hold_ns((self.settings.gameplay.hold_to_confirm_ms * 1e6) as u64);
        let (rows, active) = self.results_rows();
        screen.set_rows(rows, active, active.unwrap_or(0));
        screen.set_picture(Picture::Ready, now_ns);
        // The parts look the same with every skin: no skin to show them with.
        screen.set_results(true);
        self.results_layouts.send(Request::List);
        self.results_layouts.pictures_of = None;
        self.navigate_screens(Nav::Push(AppScreen::HudLayouts(Box::new(screen))), now_ns);
        self.lay_out_layouts(true);
    }

    /// Puts the last list on the open screen, with row `selected`, or the one selected now.
    pub(super) fn show_results_rows(&mut self, selected: Option<usize>, now_ns: u64) {
        if !self.results_layouts.shown {
            return;
        }
        let (rows, active) = self.results_rows();
        let AppScreen::HudLayouts(screen) = self.stack.top_mut() else {
            return;
        };
        let selected = selected.unwrap_or(screen.selected());
        screen.set_rows(rows, active, selected);
        self.lay_out_layouts(false);
        if let (AppScreen::HudLayouts(screen), Some(layout)) =
            (self.stack.top_mut(), &self.layouts.layout)
        {
            screen.reveal_selected(layout, now_ns);
        }
        self.results_layouts.pictures_of = None;
    }

    /// Makes `id` the results layout of the settings and saves them.
    fn set_results_layout(&mut self, id: &str) {
        // The old setting's choice stays as it is while the same is shown. The panel's draft,
        // when it is open, counts: it is what the settings show (ADR-0313).
        let live = self.live_settings();
        let keeps = !live.results.is_own()
            && ResultsChoice::from_id(id)
                .is_some_and(|choice| live.results.choice().shown() == choice);
        let changed = live.results.layout != id || self.settings.results.layout != id;
        if changed && !keeps {
            self.settings.results.layout = id.to_owned();
            if let Some(editing) = &mut self.editing {
                editing.results.layout = id.to_owned();
            }
            self.save_request = Some(Box::new(self.settings.clone()));
            self.settings_changed = true;
        }
        self.show_active_results_layout();
    }

    /// Shows the settings' results layout in the open panel's row.
    fn show_active_results_layout(&mut self) {
        if let Some(panel) = &mut self.panel {
            let settings = self.editing.as_ref().unwrap_or(&self.settings);
            let (options, selected) = self.rows.results_layout_choice(settings);
            panel
                .screen
                .set_dropdown(rows::results_layout_row(), options, selected);
        }
    }

    /// The layouts screen's event in its results mode.
    pub(super) fn results_layouts_event(&mut self, event: ScreenEvent) -> Option<Nav<AppScreen>> {
        self.ui_sounds.push(match event {
            ScreenEvent::Back => crate::menu_sounds::MenuSound::Back,
            _ => crate::menu_sounds::MenuSound::Click,
        });
        let side = &self.results_layouts;
        match event {
            ScreenEvent::Selected(_) => self.results_layouts.pictures_of = None,
            // Not yet: a results layout is not packed into a file (ADR-0301).
            // A `.slamresults` picked joins the drops, as a HUD layout's does (ADR-0305).
            ScreenEvent::Import => {
                if let Some(pick) = &self.layouts.pick_file {
                    pick();
                }
            }
            ScreenEvent::Export(i) => {
                let entry = side.entries.get(i)?;
                let id = entry.id.clone();
                let title = self.results_title(entry);
                // A built-in's skin sprites go in the file: "Like stable"'s title image.
                let skin = self.skin_ref();
                self.results_layouts
                    .send(Request::Export { id, title, skin });
            }
            ScreenEvent::PreviewSkin(_) => {}
            ScreenEvent::New => {
                let name = match &self.localizer {
                    Some(l) => l.format("hud-layouts-new-name", None).into_owned(),
                    None => "New layout".to_owned(),
                };
                let taken: Vec<String> = side
                    .entries
                    .iter()
                    .map(|e| self.results_title(e).to_lowercase())
                    .collect();
                let name = if taken.contains(&name.to_lowercase()) {
                    self.copy_name(&name, &taken)
                } else {
                    name
                };
                let from = LayoutId::parse(SLAM)?;
                let elements = self.section_for_window(&from);
                self.results_layouts.send(Request::Duplicate {
                    from,
                    name,
                    skin: Default::default(),
                    sprites: false,
                    elements,
                });
            }
            ScreenEvent::Duplicate(i) => {
                let from = side.entries.get(i)?.id.clone();
                let AppScreen::HudLayouts(screen) = self.stack.top() else {
                    return None;
                };
                let rows = screen.rows();
                let name = rows.get(i)?.name.clone();
                let taken: Vec<String> = rows.iter().map(|r| r.name.to_lowercase()).collect();
                let name = self.copy_name(&name, &taken);
                let elements = self.section_for_window(&from);
                self.results_layouts.send(Request::Duplicate {
                    from,
                    name,
                    skin: Default::default(),
                    sprites: false,
                    elements,
                });
            }
            ScreenEvent::Edit(i) => {
                let id = side.entries.get(i)?.id.clone();
                let skin = self.results_skin_ref();
                self.editor.opening = Some((id.clone(), skin.clone()));
                self.editor.opening_results = true;
                // "Like lazer" is read from the skin the preview shows, so the editor opens
                // on the same screen (ADR-0313).
                self.results_layouts.send(Request::Open { id, skin });
            }
            ScreenEvent::Activate(i) => {
                let id = side.entries.get(i)?.id.as_str().to_owned();
                self.set_results_layout(&id);
                let (_, active) = self.results_rows();
                if let AppScreen::HudLayouts(screen) = self.stack.top_mut() {
                    screen.set_active(active);
                }
            }
            ScreenEvent::Rename(i, name) => {
                let id = side.entries.get(i)?.id.clone();
                side.send(Request::Rename { id, name });
            }
            ScreenEvent::Delete(i) => {
                let id = side.entries.get(i)?.id.clone();
                self.results_layouts.deleting = Some(id.clone());
                self.forget_copied(&id);
                self.results_layouts.send(Request::Delete(id));
            }
            ScreenEvent::Back => {
                self.results_layouts.shown = false;
                return Some(Nav::Pop);
            }
        }
        None
    }

    /// Takes what the thread answered, keeps the pictures and the section in use. Allocates
    /// only when an answer comes or the selection changes.
    pub(super) fn tick_results_layouts(&mut self, now_ns: u64) {
        while let Some(reply) = self
            .results_layouts
            .link
            .as_ref()
            .and_then(LayoutsLink::poll)
        {
            match reply {
                Reply::Listed { entries, select } => {
                    self.take_results_list(entries, select, now_ns);
                }
                Reply::Opened { id, skin, layout } => {
                    let asked = self.editor.opening_results
                        && self
                            .editor
                            .opening
                            .as_ref()
                            .is_some_and(|(opening, _)| *opening == id);
                    if asked {
                        let skin = self.editor.opening.as_ref().map_or(skin, |o| o.1.clone());
                        self.editor.opening_results = false;
                        self.open_editor(id, skin, *layout, Section::Results, now_ns);
                    } else {
                        self.results_layouts.learn_of(id, &skin, layout.results);
                    }
                }
                Reply::NotOpened => {
                    if self.editor.opening_results {
                        self.editor.opening_results = false;
                        self.editor.opening = None;
                        if let AppScreen::HudLayouts(screen) = self.stack.top_mut() {
                            screen.set_message(Some(Message::Failed));
                        }
                    }
                }
                Reply::Saved(saved) => {
                    if let crate::hud_layouts::worker::Saved::Layout { id, elements, .. } = &saved {
                        self.results_layouts.learn(id.clone(), elements.clone());
                    }
                    self.editor_saved(saved);
                    self.results_layouts.send(Request::List);
                }
                Reply::SaveNameTaken => self.editor_refused(SaveProblem::NameTaken),
                Reply::SaveFailed => self.editor_refused(SaveProblem::Failed),
                Reply::SpritesFailed => {
                    if let AppScreen::HudEditor(screen) = self.stack.top_mut() {
                        screen.action_failed();
                    }
                }
                Reply::ImageAdded {
                    id,
                    number,
                    at,
                    folder,
                    name,
                } => self.editor_image_added(&id, number, at, folder, &name),
                Reply::Brought { id, number, folder } => {
                    self.editor_brought(&id, number, folder);
                }
                Reply::Sprites { id, number, folder } => {
                    self.editor_sprites(&id, number, folder);
                }
                Reply::NameTaken => {
                    if let AppScreen::HudLayouts(screen) = self.stack.top_mut() {
                        screen.set_message(Some(Message::NameTaken));
                    }
                }
                Reply::Failed => {
                    self.results_layouts.deleting = None;
                    match self.stack.top_mut() {
                        AppScreen::HudLayouts(screen) => screen.set_message(Some(Message::Failed)),
                        AppScreen::HudEditor(screen) => screen.action_failed(),
                        _ => {}
                    }
                }
                // A press on the toast shows the file (ADR-0305).
                Reply::Exported(path) => {
                    self.show_file_notice(
                        crate::import::TOAST_LAYOUT_EXPORTED,
                        None,
                        path,
                        false,
                        now_ns,
                    );
                }
                // Asked of the HUD's thread only.
                Reply::LazerOffer { .. }
                | Reply::NoLazerLayout
                | Reply::SkinLayout(_)
                | Reply::Images { .. } => {}
            }
        }
        self.follow_results_active();
        self.follow_results_pictures();
        self.follow_results_images();
    }

    /// Where the sprites of the three sections shown are: the one in use, the edited one
    /// and the selected one.
    fn shown_sections(&self) -> [ShownSection; 3] {
        let side = &self.results_layouts;
        let store = side.store.as_ref();
        let settings = self.live_settings();
        let active = settings
            .results
            .is_own()
            .then(|| LayoutId::parse(&settings.results.layout))
            .flatten();
        let edited = (self.editor.section == Section::Results)
            .then(|| self.editor.edited_id())
            .flatten();
        let selected = match (side.shown, self.stack.top()) {
            (true, AppScreen::HudLayouts(screen)) => side.entries.get(screen.selected()),
            _ => None,
        };
        [
            (
                side.active.clone(),
                store
                    .zip(active.as_ref())
                    .and_then(|(s, id)| s.sprites_dir(id)),
            ),
            (
                self.edited_board(),
                store.zip(edited.as_ref()).map(|(s, id)| s.edit_dir(id)),
            ),
            (
                side.pictures.as_ref().and_then(|p| p.selected.clone()),
                store.zip(selected).and_then(|(s, e)| s.sprites_dir(&e.id)),
            ),
        ]
    }

    /// Keeps the images of the sections shown coming in and the lists of them current.
    /// Allocates only when a section or the images in change.
    fn follow_results_images(&mut self) {
        if self.results_layouts.images.is_none() {
            return;
        }
        let sections = self.shown_sections();
        let wanted: Vec<(Arc<Path>, f32)> = sections
            .iter()
            .filter_map(|(section, dir)| Some((section.as_ref()?, dir.as_deref()?)))
            .flat_map(|(section, dir)| section.iter().filter_map(|e| image_file(dir, e)))
            .collect();
        let side = &mut self.results_layouts;
        if side.wanted != wanted {
            side.wanted = wanted;
        }
        let Some(link) = side.images.as_mut() else {
            return;
        };
        link.tick(&side.wanted);
        let of = ImagesOf {
            sections: sections
                .each_ref()
                .map(|(s, _)| s.as_ref().map(|s| (s.as_ptr(), s.len()))),
            revision: link.revision(),
        };
        if side.images_of.as_ref() == Some(&of) {
            return;
        }
        side.images_of = Some(of);
        let [active, edited, selected] = sections
            .each_ref()
            .map(|(s, dir)| section_images(link, s.as_ref(), dir.as_deref()));
        side.active_images = active;
        side.editor_images = edited;
        side.picture_images = selected.clone();
        if let Some(pictures) = &side.pictures
            && pictures.selected_images.as_ref().map(Arc::as_ptr)
                != selected.as_ref().map(Arc::as_ptr)
        {
            side.pictures = Some(Arc::new(ResultsPictures {
                selected: pictures.selected.clone(),
                selected_images: selected,
                rows: pictures.rows.clone(),
            }));
        }
        // The editor's boxes take the images' sizes.
        self.editor.forget_placement();
    }

    /// Keeps the section of the player's own layout in use for the results screen.
    fn follow_results_active(&mut self) {
        let skin = self.menu_skin().cloned();
        self.results_layouts.follow_skin(skin.as_ref());
        let settings = self.live_settings();
        let choice = settings.results.choice();
        let own = settings
            .results
            .is_own()
            .then(|| LayoutId::parse(&settings.results.layout))
            .flatten();
        let active = match own {
            Some(id) => self.results_layouts.section_of(&id),
            // "Like lazer" shows the skin's `Results.json` (ADR-0301); its base's defaults
            // are the built-in screens, which follow the skin themselves.
            None if matches!(choice, ResultsChoice::Skin | ResultsChoice::FromStyle) => self
                .results_layouts
                .like_lazer_section()
                .filter(|_| self.results_layouts.like_lazer_own),
            None => None,
        };
        let same = match (&self.results_layouts.active, &active) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.results_layouts.active = active;
            self.lay_out_results();
        }
    }

    /// What a copy of `id` starts from when that is the built-in "SLAM": its parts where the
    /// results screen has them in this window at this interface scale, which the copy then
    /// keeps (ADR-0301). `None` for the other layouts, which are copied as they are.
    pub(super) fn section_for_window(&self, id: &LayoutId) -> Option<Vec<LayoutElement>> {
        let [width, height] = self.size;
        (id.as_str() == SLAM && width > 0.0 && height > 0.0)
            .then(|| slam_ui::results::parts::builtin_section(width, height, &self.theme))
    }

    /// Keeps the pictures of the open screen on the selected row and the reads.
    fn follow_results_pictures(&mut self) {
        if !self.results_layouts.shown {
            return;
        }
        let selected = match self.stack.top() {
            AppScreen::HudLayouts(screen) => screen.selected(),
            _ => return,
        };
        let of = (selected, self.results_layouts.reads);
        if self.results_layouts.pictures_of == Some(of) {
            return;
        }
        self.results_layouts.pictures_of = Some(of);
        let ids: Vec<LayoutId> = self
            .results_layouts
            .entries
            .iter()
            .map(|e| e.id.clone())
            .collect();
        let rows: Vec<_> = ids
            .iter()
            .map(|id| self.results_layouts.section_of(id))
            .collect();
        let pictures = ResultsPictures {
            selected: rows.get(selected).cloned().flatten(),
            selected_images: None,
            rows,
        };
        // The selected one's images are listed anew.
        self.results_layouts.images_of = None;
        self.results_layouts.pictures = Some(Arc::new(pictures));
    }

    fn take_results_list(
        &mut self,
        entries: Vec<LayoutEntry>,
        select: Option<LayoutId>,
        now_ns: u64,
    ) {
        // A deleted layout in use is replaced by SLAM, once a list without it comes: an
        // answer to an earlier request may still come first.
        let deleted = self
            .results_layouts
            .deleting
            .as_ref()
            .is_some_and(|gone| !entries.iter().any(|e| e.id == *gone));
        if deleted && let Some(gone) = self.results_layouts.deleting.take() {
            self.results_layouts.known.remove(&gone);
            if self.settings.results.layout == gone.as_str() {
                self.set_results_layout(SLAM);
            }
        }
        let own: Vec<(String, String)> = entries
            .iter()
            .filter(|e| !e.builtin)
            .map(|e| (e.id.as_str().to_owned(), e.name.clone()))
            .collect();
        self.results_layouts.entries = entries;
        self.rows.set_results_layouts(own);
        self.show_active_results_layout();
        let selected =
            select.and_then(|id| self.results_layouts.entries.iter().position(|e| e.id == id));
        self.show_results_rows(selected, now_ns);
    }
}

#[cfg(test)]
mod tests;
