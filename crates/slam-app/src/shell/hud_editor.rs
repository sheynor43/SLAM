//! The HUD layout editor on the update thread (ADR-0252): opens a layout read by the
//! layouts thread, gives the screen its input, keeps the picture on what is edited and
//! sends the saves.

use std::path::PathBuf;
use std::sync::Arc;

use slam_input::{InputKind, MouseButton};
use slam_ui::hud_editor::{
    Drawn, EditorEvent, EditorInput, EditorKey, EditorKind, EditorLabels, EditorLayout,
    EditorMeasure, EditorScreen, EditorStart, PointerButton, SaveProblem, SaveTo, Source, Timeline,
};
use slam_ui::hud_layout::{Builtin, HudLayout, LayoutElement, unit_scale};
use slam_ui::screen::Nav;
use slam_ui::widgets::{EditKey, Move};

use super::Mods;
use super::{AppScreen, KeySlot, ShellState};
use crate::hud_layouts::sprites::SkinRef;
use crate::hud_layouts::worker::{Request, Save, Saved};
use crate::hud_layouts::{LayoutId, Section};
use crate::hud_preview::{Job, Places, Shown, Stand};
use crate::loader::PlayOptions;
use slam_ui::results::choice::ResultsChoice;

/// How often the boxes the HUD draws reach the screen: digits change their width all the
/// time, and each change lays the screen out again.
const BOXES_NS: u64 = 50_000_000;

/// How long the seek bar rests before another part of the beatmap is recorded.
const SEEK_NS: u64 = 150_000_000;

/// A place in the beatmap the player asked for that is not recorded yet.
#[derive(Clone, Copy, Debug)]
struct Seek {
    ms: f64,
    at_ns: u64,
    asked: bool,
}

/// The update side's view of the editor.
#[derive(Default)]
pub struct EditorSide {
    /// The layout asked for, with the skin it was read from: its answer opens the editor.
    pub(super) opening: Option<(LayoutId, SkinRef)>,
    /// What is asked for is a results layout (ADR-0301).
    pub(super) opening_results: bool,
    /// What is asked for replaces the open editor: the same layout of another skin, picked
    /// in its list (ADR-0313).
    pub(super) reopening: bool,
    /// Which layouts the open editor edits.
    pub(super) section: Section,
    /// The results section edited, for the canvas's picture.
    board: Option<Arc<[LayoutElement]>>,
    /// The layout edited.
    id: Option<LayoutId>,
    /// The skin it was opened with, and is saved to whatever skin it is shown with.
    skin: SkinRef,
    /// That skin's folder, shared: stable's look of the results editor is read from it
    /// (ADR-0313). `None` for the default skin.
    skin_dir: Option<Arc<std::path::Path>>,
    /// How many skins the screen's list has.
    skins: usize,
    measure: Option<Box<EditorMeasure>>,
    layout: Option<Box<EditorLayout>>,
    places: Option<Arc<Places>>,
    /// The changes of the document the picture has: its structure and its placement.
    structure: Option<u64>,
    placement: Option<u64>,
    /// Where the picture is held; playing without.
    held_ms: Option<f64>,
    seek: Option<Seek>,
    /// Where the recorded stretch was asked to start.
    start_ms: Option<f64>,
    /// The options of the last job, as in `LayoutsSide::preview_of`.
    of: Option<(u64, u32, u32)>,
    boxes_ns: u64,
    drawn: Option<crate::hud_preview::Drawn>,
    /// What was copied, with the layout and the skin it is of: it outlives the editor, so
    /// that elements can be taken to another layout or skin, as in lazer.
    clipboard: Option<Clipboard>,
    /// The skin shown at the last copy.
    copied_with: Option<SkinRef>,
    /// The components of the list, for their pictures.
    palette: Option<crate::hud_preview::Palette>,
    /// The element the player is choosing a file for.
    picking: Option<u32>,
}

#[derive(Debug)]
struct Clipboard {
    id: LayoutId,
    skin: SkinRef,
    /// The skin its images were seen with as it was copied.
    shown: SkinRef,
    elements: Vec<LayoutElement>,
}

/// Whether the file at `path` is an image the editor takes.
/// Whether `path` is an image the editor takes: a GIF too on the results screen, where it
/// moves (ADR-0302).
fn is_image_file(path: &std::path::Path, section: Section) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["png", "jpg", "jpeg"]
            .iter()
            .any(|i| e.eq_ignore_ascii_case(i))
            || (section == Section::Results && e.eq_ignore_ascii_case("gif"))
    })
}

/// `elements` for another layout: without the sprites and the places of their own.
fn carried(elements: &[LayoutElement]) -> Vec<LayoutElement> {
    let mut elements = elements.to_vec();
    for element in &mut elements {
        element.sprite = None;
        crate::hud_layouts::lazer::forget_place(element);
    }
    elements
}

impl EditorSide {
    pub(super) fn places(&self) -> Option<Arc<Places>> {
        self.places.clone()
    }

    pub(super) fn held_ms(&self) -> Option<f64> {
        self.held_ms
    }

    /// Another beatmap: the picture is asked for anew and plays.
    pub(super) fn forget_picture(&mut self) {
        self.held_ms = None;
        self.seek = None;
        self.start_ms = None;
        self.structure = None;
    }

    /// The language changed: the texts are measured anew.
    pub(super) fn forget_texts(&mut self) {
        self.measure = None;
        self.layout = None;
    }
}

/// The name of the folder of `skin`.
fn folder_name(skin: &SkinRef) -> String {
    skin.dir
        .as_ref()
        .and_then(|dir| dir.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `elements` each placed on its own: lazer has no attachments (ADR-0112).
fn detached(screen: &EditorScreen) -> Vec<LayoutElement> {
    let doc = screen.document();
    let canvas = doc.canvas();
    let unit = unit_scale(canvas.width, canvas.height) * canvas.game_scale;
    let mut elements = doc.elements().to_vec();
    for (i, element) in elements.iter_mut().enumerate() {
        if element.attach.take().is_some() {
            let [x, y] = doc.origin(i);
            let [ax, ay] = element.anchor.fraction();
            element.position = [
                (x - ax * canvas.width) / unit,
                (y - ay * canvas.height) / unit,
            ];
        }
    }
    elements
}

// Scancodes of the editor's letters (USB HID).
const KEY_A: u16 = 4;
const KEY_C: u16 = 6;
const KEY_D: u16 = 7;
const KEY_H: u16 = 11;
const KEY_J: u16 = 13;
const KEY_S: u16 = 22;
const KEY_V: u16 = 25;
const KEY_X: u16 = 27;
const KEY_Y: u16 = 28;
const KEY_Z: u16 = 29;

/// The key as the editor understands it; `typing`: a text field has the caret.
fn editor_key(scancode: u16, repeat: bool, mods: Mods, typing: bool) -> Option<EditorInput> {
    let (ctrl, shift) = (mods.contains(Mods::CTRL), mods.contains(Mods::SHIFT));
    let step = |by, key| match typing {
        true => EditorInput::Edit(EditKey::Move { by, extend: shift }),
        false => EditorInput::Key(key),
    };
    // Held, only the steps and the erasing repeat.
    Some(match scancode {
        super::KEY_LEFT if ctrl => step(Move::WordLeft, EditorKey::Left),
        super::KEY_RIGHT if ctrl => step(Move::WordRight, EditorKey::Right),
        super::KEY_LEFT => step(Move::Left, EditorKey::Left),
        super::KEY_RIGHT => step(Move::Right, EditorKey::Right),
        super::KEY_UP => EditorInput::Key(EditorKey::Up),
        super::KEY_DOWN => EditorInput::Key(EditorKey::Down),
        super::KEY_BACKSPACE if ctrl => EditorInput::EraseWord,
        super::KEY_BACKSPACE => EditorInput::Erase,
        super::KEY_DELETE if typing => EditorInput::Edit(EditKey::Delete { word: ctrl }),
        KEY_Z if ctrl && shift => EditorInput::Key(EditorKey::Redo),
        KEY_Z if ctrl => EditorInput::Key(EditorKey::Undo),
        KEY_Y if ctrl => EditorInput::Key(EditorKey::Redo),
        _ if repeat => return None,
        super::KEY_HOME if typing => EditorInput::Edit(EditKey::Move {
            by: Move::Home,
            extend: shift,
        }),
        super::KEY_END if typing => EditorInput::Edit(EditKey::Move {
            by: Move::End,
            extend: shift,
        }),
        super::KEY_DELETE => EditorInput::Key(EditorKey::Delete),
        super::KEY_ESCAPE => EditorInput::Key(EditorKey::Back),
        super::KEY_ENTER | super::KEY_KEYPAD_ENTER => EditorInput::Key(EditorKey::Enter),
        super::KEY_TAB => EditorInput::Key(EditorKey::Tab),
        KEY_A if ctrl && typing => EditorInput::Edit(EditKey::SelectAll),
        KEY_A if ctrl => EditorInput::Key(EditorKey::SelectAll),
        KEY_S if ctrl => EditorInput::Key(EditorKey::Save),
        _ if typing => return None,
        super::KEY_SPACE => EditorInput::Key(EditorKey::PlayPause),
        KEY_C if ctrl => EditorInput::Key(EditorKey::Copy),
        KEY_X if ctrl => EditorInput::Key(EditorKey::Cut),
        KEY_V if ctrl => EditorInput::Key(EditorKey::Paste),
        KEY_D if ctrl => EditorInput::Key(EditorKey::Clone),
        KEY_H if ctrl => EditorInput::Key(EditorKey::FlipHorizontal),
        KEY_J if ctrl => EditorInput::Key(EditorKey::FlipVertical),
        KEY_H => EditorInput::Key(EditorKey::Panels),
        _ => return None,
    })
}

impl EditorSide {
    /// The layout edited.
    pub(super) fn edited_id(&self) -> Option<LayoutId> {
        self.id.clone()
    }

    /// Makes the boxes of the results canvas be placed anew.
    pub(super) fn forget_placement(&mut self) {
        if self.section == Section::Results {
            self.placement = None;
        }
    }
}

impl ShellState {
    /// Asks for layout `id` to edit; the editor opens when it comes.
    pub(super) fn edit_layout(&mut self, id: LayoutId) {
        let skin = self.skin_ref();
        self.editor.opening = Some((id.clone(), skin.clone()));
        self.layouts_link.send(Request::Open { id, skin });
    }

    /// Opens the editor on `layout`, if it is the one asked for last.
    pub(super) fn open_editor(
        &mut self,
        id: LayoutId,
        skin: SkinRef,
        mut layout: HudLayout,
        section: Section,
        now_ns: u64,
    ) {
        // Every skin's layout has the same id: the skin tells them apart.
        let asked = |opening: &mut (LayoutId, SkinRef)| opening.0 == id && opening.1 == skin;
        if self.editor.opening.take_if(asked).is_none() {
            return;
        }
        let reopening = std::mem::take(&mut self.editor.reopening);
        let replaces = reopening && matches!(self.stack.top(), AppScreen::HudEditor(_));
        if !replaces && !matches!(self.stack.top(), AppScreen::HudLayouts(_)) {
            return;
        }
        let results = section == Section::Results;
        if results && let Some(elements) = self.section_for_window(&id) {
            layout.results = elements;
        }
        let source = match Builtin::from_id(id.as_str()) {
            // "Like lazer" goes into the skin's `Results.json` or a new layout, another
            // built-in results layout into a new one (ADR-0301).
            _ if results => match ResultsChoice::from_id(id.as_str()) {
                Some(ResultsChoice::Skin | ResultsChoice::FromStyle) if id.is_builtin() => {
                    Source::Skin {
                        name: match skin.dir {
                            Some(_) => folder_name(&skin),
                            None => self.default_skin_title(),
                        },
                    }
                }
                _ if id.is_builtin() => Source::Stable,
                _ => Source::Own,
            },
            None => Source::Own,
            Some(Builtin::Stable) => Source::Stable,
            Some(Builtin::Skin) => Source::Skin {
                name: match skin.dir {
                    Some(_) => folder_name(&skin),
                    None => self.default_skin_title(),
                },
            },
        };
        let title = match &self.localizer {
            Some(l) if results && source != Source::Own => {
                let choice = ResultsChoice::from_id(id.as_str()).unwrap_or_default();
                l.format(super::rows::results_layout_key(choice), None)
                    .into_owned()
            }
            Some(l) if source != Source::Own => {
                let builtin = Builtin::from_id(id.as_str()).unwrap_or(Builtin::Stable);
                l.format(super::rows::builtin_layout_key(builtin), None)
                    .into_owned()
            }
            _ => layout.name.clone(),
        };
        let source_is_own = source == Source::Own;
        let stable =
            results && slam_ui::results::legacy::is_stable_section(section.elements(&layout));
        let start = EditorStart {
            title,
            source,
            elements: section.elements(&layout).clone(),
            // The results screen is at the interface's scale (ADR-0301); stable's look at
            // stable's own (ADR-0303).
            game_scale: match (results, stable) {
                (true, true) => 1.0,
                (true, false) => self.theme.ui_scale,
                (false, _) => self.settings.general.game_scale,
            },
            kind: match (results, stable) {
                (true, true) => EditorKind::Stable,
                (true, false) => EditorKind::Results,
                (false, _) => EditorKind::Hud,
            },
        };
        let mut screen = EditorScreen::new(start, now_ns);
        // The results components' cards show them as the screen draws them (ADR-0313).
        screen.set_thumbnails(results);
        let (skins, shown) = self.skin_choices();
        screen.set_skins(skins, shown);
        let clipboard = self.editor.clipboard.take();
        if let Some(c) = &clipboard {
            // All skins' layouts have one id.
            let same = c.id == id && (source_is_own || c.skin == skin);
            let elements = match same {
                true => c.elements.clone(),
                false => carried(&c.elements),
            };
            screen.set_clipboard(elements, !same);
        }
        // The picture of the layouts screen flies to the canvas as it is.
        let ready = results || matches!(self.layouts.preview.stand(), Stand::Ready(_));
        screen.set_picture_ready(ready, 0);
        let skin_dir = skin.dir.as_deref().map(Arc::from);
        self.editor = EditorSide {
            id: Some(id),
            section,
            skin_dir,
            skin,
            skins: self.rows.skins().len(),
            measure: self.editor.measure.take(),
            clipboard,
            ..EditorSide::default()
        };
        let screen = AppScreen::HudEditor(Box::new(screen));
        let nav = match replaces {
            true => Nav::Replace(screen),
            false => Nav::Push(screen),
        };
        self.navigate_screens(nav, now_ns);
        self.lay_out_editor();
        self.ask_images();
    }

    /// The skin stable's results look is read from: the open results editor's, the menu's
    /// otherwise (ADR-0313).
    pub(super) fn results_look_skin(&mut self) -> Option<Arc<std::path::Path>> {
        if self.editor.section == Section::Results
            && matches!(self.stack.top(), AppScreen::HudEditor(_))
        {
            return self.editor.skin_dir.clone();
        }
        self.menu_skin().cloned()
    }

    /// Whether the open editor edits a skin's own layout: lazer's "Like lazer" of the HUD or
    /// of the results screen, read from whatever skin is shown.
    fn edits_skin_layout(&self) -> bool {
        let Some(id) = &self.editor.id else {
            return false;
        };
        id.is_builtin()
            && match self.editor.section {
                Section::Hud => Builtin::from_id(id.as_str()) == Some(Builtin::Skin),
                Section::Results => matches!(
                    ResultsChoice::from_id(id.as_str()),
                    Some(ResultsChoice::Skin | ResultsChoice::FromStyle)
                ),
            }
    }

    /// Sends `request` to the thread of the layouts the editor edits.
    fn send_edited(&self, request: Request) {
        match self.editor.section {
            Section::Hud => self.layouts_link.send(request),
            Section::Results => self.results_layouts.send(request),
        }
    }

    /// The results section edited, for the canvas's picture (ADR-0301).
    pub(super) fn edited_board(&self) -> Option<Arc<[LayoutElement]>> {
        self.editor.board.clone()
    }

    /// The own images of the results section edited (ADR-0302).
    pub(super) fn edited_board_images(&self) -> Option<crate::results_images::SectionImages> {
        self.results_layouts.editor_images.clone()
    }

    /// Asks for the images of the shown skin.
    fn ask_images(&self) {
        // Not offered on the results screen yet (ADR-0301).
        if self.editor.section == Section::Hud {
            self.layouts_link.send(Request::Images(self.skin_ref()));
        }
    }

    /// The layouts thread listed the images of `skin`.
    pub(super) fn editor_images(&mut self, skin: &SkinRef, names: Vec<String>) {
        if *skin != self.skin_ref() {
            return;
        }
        if let AppScreen::HudEditor(screen) = self.stack.top_mut() {
            screen.set_images(names.into_iter().map(String::into_boxed_str).collect());
        }
    }

    /// The layouts thread copied the player's image into `folder` of layout `id`.
    pub(super) fn editor_image_added(
        &mut self,
        id: &LayoutId,
        number: Option<u32>,
        at: Option<[f32; 2]>,
        folder: String,
        name: &str,
    ) {
        if self.editor.id.as_ref() == Some(id)
            && let AppScreen::HudEditor(screen) = self.stack.top_mut()
        {
            screen.show_image(number, at, folder, name);
        }
    }

    /// An image dropped on the open editor becomes a new element under the pointer; whether
    /// the editor took the file.
    pub(super) fn editor_drop(&mut self, path: &std::path::Path) -> bool {
        let (AppScreen::HudEditor(screen), true) =
            (self.stack.top(), is_image_file(path, self.editor.section))
        else {
            return false;
        };
        if let Some(id) = &self.editor.id {
            let layout = self.editor.layout.as_ref();
            self.send_edited(Request::AddImage {
                id: id.clone(),
                file: path.to_path_buf(),
                number: None,
                at: layout.and_then(|layout| screen.pointer_on_canvas(layout)),
            });
        }
        true
    }

    /// Takes the file chosen for an image.
    fn take_picked_image(&mut self) {
        let Some((_, picked)) = &self.layouts.pick_image else {
            return;
        };
        while let Ok(file) = picked.try_recv() {
            if let (Some(id), Some(number)) = (&self.editor.id, self.editor.picking.take()) {
                self.send_edited(Request::AddImage {
                    id: id.clone(),
                    file,
                    number: Some(number),
                    at: None,
                });
            }
        }
    }

    /// Lays the editor out when what it shows, the window or the theme changed. Allocates
    /// only then.
    fn lay_out_editor(&mut self) {
        let AppScreen::HudEditor(screen) = self.stack.top() else {
            return;
        };
        let [width, height] = self.size;
        let frame = screen.frame();
        if self
            .editor
            .layout
            .as_ref()
            .is_some_and(|layout| layout.is_current(&frame, width, height))
        {
            return;
        }
        if self.editor.measure.is_none() {
            let Some(l) = &self.localizer else { return };
            let fonts = self
                .fonts
                .clone()
                .unwrap_or_else(|| Arc::new(slam_text::FontRegistry::with_builtin()));
            let labels = EditorLabels::from_localizer(l);
            let measure = EditorMeasure::new(fonts, &self.theme, &labels);
            self.editor.measure = Some(Box::new(measure));
        }
        if let Some(measure) = &mut self.editor.measure {
            let layout = EditorLayout::new(width, height, &self.theme, measure, &frame);
            self.editor.layout = Some(Box::new(layout));
        }
    }

    /// The window or the theme changed: the editor is laid out on the next tick.
    pub(super) fn editor_resized(&mut self) {
        self.editor.layout = None;
    }

    /// Takes the events of the open editor; whether it did.
    pub(super) fn editor_input(&mut self, kind: InputKind, now_ns: u64) -> bool {
        let AppScreen::HudEditor(screen) = self.stack.top() else {
            return false;
        };
        // The hotkeys of the whole window stay.
        if matches!(
            self.hotkey(kind),
            Some(KeySlot::Screenshot | KeySlot::ToggleFps)
        ) {
            return false;
        }
        let typing = screen.is_typing();
        let mods = self.mods();
        let button = |button| match button {
            MouseButton::Left => Some(PointerButton::Left),
            MouseButton::Right => Some(PointerButton::Right),
            MouseButton::Middle => Some(PointerButton::Middle),
            _ => None,
        };
        let [x, y] = self.cursor;
        self.give_editor(
            EditorInput::Modifiers {
                shift: mods.contains(Mods::SHIFT),
                ctrl: mods.contains(Mods::CTRL),
                alt: mods.contains(Mods::ALT),
            },
            now_ns,
        );
        let input = match kind {
            InputKind::MouseMove { x, y } => {
                let k = self.pixels_per_point;
                self.cursor = [x * k, y * k];
                Some(EditorInput::Move { x: x * k, y: y * k })
            }
            InputKind::MouseButton { button: b, down } => button(b).map(|button| match down {
                true => EditorInput::Press { x, y, button },
                false => EditorInput::Release { button },
            }),
            InputKind::MouseWheel { y, .. } => Some(EditorInput::Scroll { lines: -y }),
            InputKind::Key {
                scancode,
                down: true,
            } => editor_key(scancode, false, mods, typing),
            InputKind::KeyRepeat { scancode } => editor_key(scancode, true, mods, typing),
            InputKind::Text(text) => {
                if typing {
                    for c in text.as_str().chars() {
                        self.give_editor(EditorInput::Type(c), now_ns);
                    }
                }
                None
            }
            _ => None,
        };
        if let Some(input) = input {
            self.give_editor(input, now_ns);
        }
        true
    }

    fn give_editor(&mut self, input: EditorInput, now_ns: u64) {
        self.lay_out_editor();
        let (AppScreen::HudEditor(screen), Some(layout)) =
            (self.stack.top_mut(), &self.editor.layout)
        else {
            return;
        };
        let copies = screen.document().copies();
        let event = screen.input(input, layout, now_ns);
        if screen.document().copies() != copies {
            self.editor.copied_with = Some(self.skin_ref());
        }
        if let Some(event) = event {
            self.editor_event(event, now_ns);
        }
    }

    pub(super) fn editor_event(&mut self, event: EditorEvent, now_ns: u64) {
        match event {
            EditorEvent::Save(to) => self.save_edited(to),
            EditorEvent::Leave => {
                self.keep_clipboard();
                self.editor.held_ms = None;
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Back);
                self.navigate_screens(Nav::Pop, now_ns);
                // The layouts screen shows the layouts as they are now.
                self.send_edited(Request::List);
                if self.editor.section == Section::Hud {
                    self.describe_skin();
                }
            }
            EditorEvent::Export => {
                if self.editor.section == Section::Results {
                    // Not yet: a results layout is not packed into a file (ADR-0301).
                    self.editor_refused(SaveProblem::Failed);
                } else if let Some(id) = self.editor.id.clone() {
                    let AppScreen::HudEditor(screen) = self.stack.top() else {
                        return;
                    };
                    let title = screen.title().to_owned();
                    let skin = self.edited_skin();
                    self.layouts_link.send(Request::Export { id, title, skin });
                }
            }
            EditorEvent::PreviewSkin(i) => {
                self.show_with_skin(i);
                let (skins, shown) = self.skin_choices();
                let unchanged = match self.stack.top_mut() {
                    AppScreen::HudEditor(screen) => {
                        screen.set_skins(skins, shown);
                        !screen.is_changed()
                    }
                    _ => false,
                };
                self.editor.of = None;
                // Stable's look follows the skin shown (ADR-0313).
                self.editor.skin_dir = self.skin_ref().dir.as_deref().map(Arc::from);
                // A skin's own layout opens as the other skin has it, unless it has edits
                // to keep (ADR-0313).
                if unchanged
                    && self.edits_skin_layout()
                    && let Some(id) = self.editor.id.clone()
                {
                    let skin = self.skin_ref();
                    self.editor.opening = Some((id.clone(), skin.clone()));
                    self.editor.opening_results = self.editor.section == Section::Results;
                    self.editor.reopening = true;
                    self.send_edited(Request::Open { id, skin });
                }
                self.ask_images();
            }
            EditorEvent::PickImage => {
                let AppScreen::HudEditor(screen) = self.stack.top() else {
                    return;
                };
                let doc = screen.document();
                self.editor.picking = doc.selected().first().map(|&i| doc.id(i));
                if let Some((pick, _)) = &self.layouts.pick_image {
                    pick();
                }
            }
            // An own layout keeps its images itself.
            EditorEvent::ImageChosen => {
                if self.editor.id.as_ref().is_some_and(|id| !id.is_builtin()) {
                    self.editor_event(EditorEvent::Sprites { own: true }, now_ns);
                }
            }
            // The results screen has no play to move through (ADR-0301).
            EditorEvent::Seek(_) | EditorEvent::PlayPause
                if self.editor.section == Section::Results => {}
            EditorEvent::Seek(ms) => {
                if self.editor.held_ms.is_none() {
                    self.hold_music(now_ns);
                }
                self.editor.held_ms = Some(ms);
                self.editor.seek = None;
            }
            EditorEvent::PlayPause => {
                self.editor.held_ms = match self.editor.held_ms {
                    Some(ms) => {
                        self.let_music_go(Some((ms, now_ns)));
                        None
                    }
                    None => {
                        self.hold_music(now_ns);
                        Some(self.layouts.preview.time().0)
                    }
                };
            }
            EditorEvent::Sprites { own } => {
                let skin = self.skin_ref();
                let (hud, results) = (&self.layouts_link, &self.results_layouts);
                let send = |request| match self.editor.section {
                    Section::Hud => hud.send(request),
                    Section::Results => results.send(request),
                };
                let AppScreen::HudEditor(screen) = self.stack.top_mut() else {
                    return;
                };
                let chosen = screen.document().selected().to_vec();
                for index in chosen {
                    let number = screen.document().id(index);
                    let element = &screen.document().elements()[index];
                    if !own {
                        screen.set_sprites(number, None);
                    } else if let Some(id) = &self.editor.id
                        // Its own stay: the player may have drawn them.
                        && element.sprite.is_none()
                    {
                        send(Request::TakeSprites {
                            id: id.clone(),
                            number,
                            element: Box::new(element.clone()),
                            skin: skin.clone(),
                        });
                    }
                }
            }
            EditorEvent::PastedForeign => self.bring_sprites(),
            EditorEvent::OpenSprites => {
                if let Some(dir) = self.edited_sprites() {
                    crate::reveal::open_folder(dir);
                }
            }
        }
    }

    /// Keeps what was copied in the open editor for the next one.
    fn keep_clipboard(&mut self) {
        let AppScreen::HudEditor(screen) = self.stack.top() else {
            return;
        };
        let (elements, foreign) = screen.document().clipboard();
        // Nothing copied here: what came from elsewhere is still that.
        if elements.is_empty() || foreign {
            return;
        }
        if let Some(id) = self.editor.id.clone() {
            self.editor.clipboard = Some(Clipboard {
                id,
                skin: self.editor.skin.clone(),
                shown: self.editor.copied_with.clone().unwrap_or_default(),
                elements: elements.to_vec(),
            });
        }
    }

    /// Copies the own sprites of the elements just pasted from another layout into this one.
    fn bring_sprites(&mut self) {
        let (AppScreen::HudEditor(screen), Some(id), Some(clipboard)) =
            (self.stack.top(), &self.editor.id, &self.editor.clipboard)
        else {
            return;
        };
        let doc = screen.document();
        for (&index, element) in doc.selected().iter().zip(&clipboard.elements) {
            let image = slam_play::hud::is_sprite(&element.component);
            // A built-in layout has no place for other sprites: the skin's show there.
            if id.is_builtin() && !image {
                continue;
            }
            if element.sprite.is_none() && image {
                // The other skin may not have it.
                self.send_edited(Request::BringImage {
                    id: id.clone(),
                    number: doc.id(index),
                    element: Box::new(element.clone()),
                    skin: clipboard.shown.clone(),
                });
            } else if let Some(folder) = &element.sprite {
                self.send_edited(Request::CopySprites {
                    id: id.clone(),
                    number: doc.id(index),
                    from: clipboard.id.clone(),
                    folder: folder.clone(),
                });
            }
        }
    }

    /// The skin whose layout is edited; for one of no skin, the skin it is shown with.
    fn edited_skin(&self) -> SkinRef {
        match self.stack.top() {
            AppScreen::HudEditor(screen) if matches!(screen.source(), Source::Skin { .. }) => {
                self.editor.skin.clone()
            }
            _ => self.skin_ref(),
        }
    }

    /// The folder of the edited layout's own sprites.
    fn edited_sprites(&self) -> Option<PathBuf> {
        let store = self.layouts_store.as_ref()?;
        Some(store.edit_dir(self.editor.id.as_ref()?))
    }

    pub(super) fn save_edited(&mut self, to: SaveTo) {
        let (AppScreen::HudEditor(screen), Some(id)) = (self.stack.top(), self.editor.id.clone())
        else {
            return;
        };
        let elements = screen.document().elements().to_vec();
        let known = screen.document().places_known();
        // A results layout goes into the skin's `Results.json` (ADR-0301).
        let skin = matches!(to, SaveTo::Skin | SaveTo::NewSkin(_));
        if !known && skin {
            self.editor_refused(SaveProblem::NotDrawn);
            return;
        }
        let folders = screen.document().sprite_folders();
        let skin = self.edited_skin();
        let skins = self
            .settings
            .paths
            .songs
            .as_deref()
            .and_then(crate::settings::skins::skins_root);
        let save = match to {
            SaveTo::Layout => Some(Save::Layout { id, elements }),
            SaveTo::NewLayout(name) => Some(Save::NewLayout {
                from: id,
                name,
                elements,
                skin,
                folders,
            }),
            SaveTo::Skin => skin.dir.map(|dir| Save::Skin {
                id,
                dir,
                elements: detached(screen),
            }),
            SaveTo::NewSkin(name) => skins.map(|root| Save::NewSkin {
                id,
                dir: skin.dir,
                root,
                name,
                elements: detached(screen),
                folders,
            }),
        };
        match save {
            Some(save) => self.send_edited(Request::Save(save)),
            // The default skin has no folder to write to, or no songs folder is set.
            None => self.editor_refused(SaveProblem::Failed),
        }
    }

    pub(super) fn editor_refused(&mut self, problem: SaveProblem) {
        if let AppScreen::HudEditor(screen) = self.stack.top_mut() {
            screen.save_refused(problem);
        }
    }

    /// The layouts thread saved what the editor sent.
    pub(super) fn editor_saved(&mut self, saved: Saved) {
        let AppScreen::HudEditor(screen) = self.stack.top_mut() else {
            return;
        };
        match saved {
            Saved::Layout { id, name, elements } => {
                screen.saved(name, Source::Own, elements);
                self.editor.id = Some(id);
            }
            Saved::Skin { elements } => {
                let title = screen.title().to_owned();
                let name = folder_name(&self.editor.skin);
                screen.saved(title, Source::Skin { name }, elements);
                self.skin_generation = self.skin_generation.wrapping_add(1);
            }
            Saved::NewSkin { name, elements } => {
                let title = screen.title().to_owned();
                screen.saved(title, Source::Skin { name: name.clone() }, elements);
                // The editor goes on with the new skin; it is listed once the library has
                // looked.
                self.skins_unlisted = true;
                self.layouts.shown_skin = Some(Some(name));
                self.editor.skin = self.skin_ref();
                self.editor.id = LayoutId::parse(Builtin::Skin.id());
                self.editor.of = None;
            }
        }
    }

    /// The layouts thread copied the sprites of element `number` of layout `id`.
    pub(super) fn editor_sprites(&mut self, id: &LayoutId, number: u32, folder: Option<String>) {
        if self.editor.id.as_ref() == Some(id)
            && let AppScreen::HudEditor(screen) = self.stack.top_mut()
            && folder.is_some()
        {
            screen.set_sprites(number, folder);
        }
    }

    /// The layouts thread copied the sprites of the pasted element `number`.
    pub(super) fn editor_brought(&mut self, id: &LayoutId, number: u32, folder: Option<String>) {
        if self.editor.id.as_ref() == Some(id)
            && let AppScreen::HudEditor(screen) = self.stack.top_mut()
            && let Some(folder) = folder
        {
            screen.bring_sprites(number, &folder);
        }
    }

    /// Layout `id` is being deleted: what was copied in it has no sprites left to bring.
    pub(super) fn forget_copied(&mut self, id: &LayoutId) {
        if self.editor.clipboard.as_ref().is_some_and(|c| c.id == *id) {
            self.editor.clipboard = None;
        }
    }

    /// One tick of the open editor: its delayed events, the picture and its time. Allocates
    /// only when something changed.
    pub(super) fn tick_hud_editor(&mut self, now_ns: u64) {
        if !matches!(self.stack.top(), AppScreen::HudEditor(_)) {
            return;
        }
        self.lay_out_editor();
        let event = match (self.stack.top_mut(), &self.editor.layout) {
            (AppScreen::HudEditor(screen), Some(layout)) => screen.poll(layout, now_ns),
            _ => None,
        };
        if let Some(event) = event {
            self.editor_event(event, now_ns);
        }
        self.take_picked_image();
        self.follow_edited(now_ns);
        self.lay_out_editor();
    }

    /// Keeps the results canvas on the document: its picture and the parts' boxes, from the
    /// same placing the results screen does (ADR-0301).
    fn follow_results_canvas(&mut self) {
        let theme = self.theme;
        let AppScreen::HudEditor(screen) = self.stack.top_mut() else {
            return;
        };
        let placement = screen.placement();
        if self.editor.placement == Some(placement) {
            return;
        }
        self.editor.placement = Some(placement);
        let doc = screen.document();
        let canvas = doc.canvas();
        let elements = doc.elements();
        self.editor.board = Some(elements.into());
        // stable's components, measured on stable's usual sprites (ADR-0303).
        if slam_ui::results::legacy::is_stable_section(elements) {
            use slam_ui::results::legacy;
            let art = self.ranking_art.unwrap_or_default();
            let skin = legacy::nominal_skin(&art, false);
            let data = crate::screenshot::results::sample().data;
            let blocks = legacy::blocks(&skin, &data, canvas.width, canvas.height);
            let drawn = legacy::drawn(elements, &blocks, false, canvas.width, canvas.height);
            let count = elements.len();
            let mut empty = if count >= 64 {
                u64::MAX
            } else {
                (1 << count) - 1
            };
            let images = self.results_layouts.editor_images.as_ref();
            let image_boxes = elements.iter().enumerate().filter_map(|(index, e)| {
                if legacy::is_title(e) {
                    return None;
                }
                let image = slam_ui::results::images::PlacedImage::of(index, 0, e)?;
                let size = images?
                    .iter()
                    .find(|(i, _)| *i == index)
                    .map(|(_, i)| i.size)?;
                let (own, map) = legacy::image_place(&image, size, canvas.width, canvas.height);
                let o = e.origin.fraction();
                Some((index, own, map.apply([o[0] * own[0], o[1] * own[1]])))
            });
            let all: Vec<_> = drawn.into_iter().chain(image_boxes).collect();
            for (index, size, origin) in all {
                if index < 64 {
                    empty &= !(1 << index);
                }
                screen.set_drawn(index, Drawn { size, origin });
            }
            screen.set_empty(empty);
            return;
        }
        let board = slam_ui::results::parts::BoardLayout::from_section(
            elements,
            canvas.width,
            canvas.height,
            &theme,
        );
        let count = elements.len();
        let mut empty = if count >= 64 {
            u64::MAX
        } else {
            (1 << count) - 1
        };
        let images = self.results_layouts.editor_images.as_ref();
        let k = theme.ui_scale;
        let image_boxes = board.images().filter_map(|image| {
            let size = images?
                .iter()
                .find(|(e, _)| *e == image.element)
                .map(|(_, i)| i.size)?;
            let (own, map) = board.image_place(image, size, k);
            let origin = elements[image.element].origin.fraction();
            let pivot = [origin[0] * own[0], origin[1] * own[1]];
            Some((
                image.element,
                Drawn {
                    size: own,
                    origin: map.apply(pivot),
                },
            ))
        });
        let drawn: Vec<(usize, Drawn)> = board
            .parts()
            .iter()
            .filter_map(|part| {
                let index = part.element?;
                let origin = elements[index].origin.fraction();
                let pivot = [origin[0] * part.size[0], origin[1] * part.size[1]];
                let drawn = Drawn {
                    size: part.size,
                    origin: part.map.apply(pivot),
                };
                Some((index, drawn))
            })
            .chain(image_boxes)
            .collect();
        // stable's components beside the parts, measured as stable's look has them
        // (ADR-0313).
        let legacy: Vec<(usize, Drawn)> = match slam_ui::results::legacy::has_legacy(elements) {
            true => {
                use slam_ui::results::legacy as l;
                let skin = l::nominal_skin(&self.ranking_art.unwrap_or_default(), false);
                let data = crate::screenshot::results::sample().data;
                let blocks = l::blocks(&skin, &data, canvas.width, canvas.height);
                l::drawn(elements, &blocks, false, canvas.width, canvas.height)
                    .into_iter()
                    .map(|(index, size, origin)| (index, Drawn { size, origin }))
                    .collect()
            }
            false => Vec::new(),
        };
        for (index, drawn) in drawn.into_iter().chain(legacy) {
            if index < 64 {
                empty &= !(1 << index);
            }
            screen.set_drawn(index, drawn);
        }
        screen.set_empty(empty);
    }

    /// Keeps the picture on the document and gives the screen what the HUD drew.
    fn follow_edited(&mut self, now_ns: u64) {
        if self.editor.section == Section::Results {
            self.follow_results_canvas();
            return;
        }
        let of = self.pictures_of();
        let map = self.layouts.preview_map.is_some();
        let options = (map && self.editor.of != Some(of)).then(|| self.shown_options());
        let structure = match self.stack.top() {
            AppScreen::HudEditor(screen) => screen.structure(),
            _ => return,
        };
        let start = self.preview_start(now_ns);
        let follows = self.preview_music(now_ns).is_some();
        let skins = self.rows.skins().len();
        if self.editor.skins != skins {
            self.editor.skins = skins;
            let (names, shown) = self.skin_choices();
            if let AppScreen::HudEditor(screen) = self.stack.top_mut() {
                screen.set_skins(names, shown);
            }
        }
        let AppScreen::HudEditor(screen) = self.stack.top_mut() else {
            return;
        };
        let editor = &mut self.editor;
        // Held where nothing is recorded, that part is recorded once the bar rests.
        let [from, to] = self.layouts.preview.span();
        match editor.held_ms {
            Some(ms) if to > from && !(from..=to).contains(&ms) => {
                let seek = editor.seek.get_or_insert(Seek {
                    ms,
                    at_ns: now_ns,
                    asked: false,
                });
                if !seek.asked && now_ns.saturating_sub(seek.at_ns) >= SEEK_NS {
                    seek.asked = true;
                    editor.start_ms = Some(seek.ms.max(0.0));
                    editor.structure = None;
                }
            }
            _ => editor.seek = None,
        }
        let doc = screen.document();
        let game_scale = doc.canvas().game_scale;
        let placement = screen.placement();
        if (editor.structure != Some(structure) || options.is_some())
            && let Some(start_ms) = start
            && let Some((map, _)) = self.layouts.preview_map.clone()
        {
            editor.structure = Some(structure);
            editor.of = Some(of);
            let store = self.layouts_store.as_ref();
            let sprites = store
                .zip(editor.id.as_ref())
                .map(|(store, id)| store.edit_dir(id));
            let options = options.unwrap_or_else(|| match self.layouts.preview.asked() {
                Some(job) => job.options.clone(),
                None => crate::shell::play_options(&self.settings),
            });
            self.layouts.preview.show(Job {
                map,
                start_ms: editor.start_ms.take().unwrap_or(start_ms),
                follows,
                options: PlayOptions {
                    hud_layout: Builtin::Stable.id().to_owned(),
                    // An element to be placed shows even when plays go without it.
                    key_overlay: options.key_overlay.or(Some(Default::default())),
                    ..options
                },
                sample_rate: slam_audio::DEFAULT_SAMPLE_RATE,
                layouts: vec![Shown::Edited(doc.elements().into(), sprites)],
                palette: Arc::clone(
                    editor
                        .palette
                        .get_or_insert_with(|| slam_ui::hud_editor::palette().into()),
                ),
                revision: structure,
            });
            editor.placement = None;
            // Boxes of the elements as they were in the last one's order.
            editor.drawn = None;
        }
        if editor.placement != Some(placement) {
            editor.placement = Some(placement);
            let revision = editor.places.as_ref().map_or(0, |p| p.revision) + 1;
            editor.places = Some(Arc::new(Places {
                revision,
                elements: doc.elements().into(),
                game_scale,
            }));
        }
        if let Some(drawn) = self.layouts.preview.drawn() {
            editor.drawn = Some(drawn);
        }
        if now_ns.saturating_sub(editor.boxes_ns) >= BOXES_NS
            && !screen.document().is_dragging()
            && let Some(drawn) = editor.drawn.take()
        {
            editor.boxes_ns = now_ns;
            let count = screen.document().elements().len();
            let mut empty = if count >= 64 {
                u64::MAX
            } else {
                (1 << count) - 1
            };
            for element in drawn.elements() {
                if element.shows && element.index < 64 {
                    empty &= !(1 << element.index);
                }
                screen.set_drawn(
                    element.index,
                    Drawn {
                        size: element.size,
                        origin: element.origin,
                    },
                );
            }
            screen.set_empty(empty);
        }
        let (at_ms, length_ms) = self.layouts.preview.time();
        screen.set_timeline(Timeline {
            at_ms: editor.held_ms.unwrap_or(at_ms),
            length_ms,
            playing: editor.held_ms.is_none(),
        });
        let ready = matches!(self.layouts.preview.stand(), Stand::Ready(_));
        screen.set_picture_ready(ready, now_ns);
        screen.set_components(self.layouts.preview.components());
    }
}

#[cfg(test)]
mod tests;
