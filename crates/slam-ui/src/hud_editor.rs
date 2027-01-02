//! The HUD layout editor (ADR-0252), of the mockups `hudeditor` and `hudeditor-context`.
//!
//! The model ([`EditorScreen`]) knows nothing of the disk or of fonts: the application feeds
//! it what the HUD draws and does what the returned [`EditorEvent`]s ask. The geometry
//! ([`EditorLayout`], measured with [`EditorMeasure`]) is built from an [`EditorFrame`] on
//! both sides: build it again when [`EditorLayout::is_current`] says no. The draw side is
//! [`EditorView`]. A frame and a pointer move that changes nothing do not allocate.

use std::sync::Arc;

use serde_json::Value;
use slam_render::Color;

use crate::anim::{Towards, ease_out_cubic};
use crate::hud_layout::{Anchor, LayoutElement};
use crate::hud_screen::{Hover, Press, Scroll};
use crate::theme::Theme;
use crate::widgets::{EditBuffer, EditKey, Selection};

mod actions;
mod catalogue;
pub mod document;
mod input;
mod labels;
mod layout;
mod menus;
mod view;

pub use catalogue::{
    CATALOGUE, Component, Group, SPRITE_NAME, component_name_key, component_of, is_image, palette,
};
pub use document::{Align, Canvas, Document, Drawn, Guide};
pub use labels::EditorLabels;
pub use layout::{EditorLayout, EditorMeasure};
pub use view::EditorView;

use catalogue::{Control, settings_of};
use menus::{Dialog, Menu};

/// Where the layout being edited comes from, which decides what Save does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The player's own: saved in place.
    Own,
    /// The one a skin carries.
    Skin { name: String },
    /// The built-in stable one: only into a new layout.
    Stable,
}

/// What the editor edits: the HUD of a play or the results screen (ADR-0301). It decides
/// which components are offered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EditorKind {
    #[default]
    Hud,
    Results,
    /// A results layout of stable's components (ADR-0303): only the player's own images
    /// are offered.
    Stable,
}

impl EditorKind {
    /// The groups of components offered, in the list's order.
    pub fn groups(self) -> &'static [Group] {
        match self {
            EditorKind::Hud => &Group::ALL,
            // Of the shapes, the player's own images (ADR-0302); stable's components are
            // drawn under SLAM's and lazer's parts, as lazer mixes them (ADR-0313).
            EditorKind::Results => &[Group::Results, Group::Argon, Group::Stable, Group::Shapes],
            EditorKind::Stable => &[Group::Stable, Group::Shapes],
        }
    }

    /// Whether `component` is offered.
    pub fn offers(self, component: &Component) -> bool {
        match self {
            EditorKind::Hud => !component.group.results_only(),
            EditorKind::Results => component.group.results_only() || component.on_results(),
            EditorKind::Stable => component.group == Group::Stable || component.on_results(),
        }
    }
}

/// What the editor opens with.
#[derive(Clone, Debug)]
pub struct EditorStart {
    pub title: String,
    pub source: Source,
    /// The HUD's elements or the results screen's.
    pub kind: EditorKind,
    pub elements: Vec<LayoutElement>,
    /// The in-game interface scale the elements are shown at (ADR-0118).
    pub game_scale: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Left,
    Right,
    Middle,
}

/// The keys the screen knows, whatever they are bound to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorKey {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Clone,
    SelectAll,
    Save,
    Delete,
    FlipHorizontal,
    FlipVertical,
    Left,
    Right,
    Up,
    Down,
    PlayPause,
    Panels,
    Back,
    Enter,
    Tab,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EditorInput {
    Move {
        x: f32,
        y: f32,
    },
    Press {
        x: f32,
        y: f32,
        button: PointerButton,
    },
    Release {
        button: PointerButton,
    },
    /// Positive `lines` scroll the panel under the pointer towards its end.
    Scroll {
        lines: f32,
    },
    Key(EditorKey),
    Type(char),
    /// A caret or selection key of a text field.
    Edit(EditKey),
    Erase,
    EraseWord,
    Modifiers {
        shift: bool,
        ctrl: bool,
        alt: bool,
    },
}

/// Where Save puts the layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveTo {
    /// Over the player's own layout being edited.
    Layout,
    NewLayout(String),
    /// Into the skin the layout came from.
    Skin,
    NewSkin(String),
}

/// What the screen asks the application to do.
#[derive(Clone, Debug, PartialEq)]
pub enum EditorEvent {
    Save(SaveTo),
    Leave,
    Export,
    PreviewSkin(usize),
    /// Play from this time of the beatmap, milliseconds.
    Seek(f64),
    PlayPause,
    /// Copy the skin's sprites of the selected elements into the layout, or drop them;
    /// answer with [`EditorScreen::set_sprites`].
    Sprites {
        own: bool,
    },
    OpenSprites,
    /// The selected images show another one of the skin now.
    ImageChosen,
    /// Ask for a file for the selected image; answer with [`EditorScreen::show_image`].
    PickImage,
    /// Elements of another layout were pasted and are selected, in the clipboard's order.
    PastedForeign,
}

/// Why a save was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveProblem {
    NameTaken,
    Failed,
    /// Where the elements are is not known before the picture shows.
    NotDrawn,
    /// Not a save: an export or a copy of sprites.
    Action,
}

/// Where the preview's play is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Timeline {
    pub at_ms: f64,
    pub length_ms: f64,
    pub playing: bool,
}

/// The picture's shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Aspect {
    #[default]
    Window,
    Wide,
    SixteenTen,
    FourThree,
    Ultrawide,
}

impl Aspect {
    pub(crate) const ALL: [Aspect; 5] = [
        Aspect::Window,
        Aspect::Wide,
        Aspect::SixteenTen,
        Aspect::FourThree,
        Aspect::Ultrawide,
    ];

    pub(crate) fn ratio(self, window: f32) -> f32 {
        match self {
            Aspect::Window => window,
            Aspect::Wide => 16.0 / 9.0,
            Aspect::SixteenTen => 16.0 / 10.0,
            Aspect::FourThree => 4.0 / 3.0,
            Aspect::Ultrawide => 21.0 / 9.0,
        }
    }

    /// Its ratio's name; the window's has a key instead.
    pub(crate) fn name(self) -> Option<&'static str> {
        match self {
            Aspect::Window => None,
            Aspect::Wide => Some("16:9"),
            Aspect::SixteenTen => Some("16:10"),
            Aspect::FourThree => Some("4:3"),
            Aspect::Ultrawide => Some("21:9"),
        }
    }
}

/// A number of the right panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Num {
    X,
    Y,
    Size,
    Rotation,
    Opacity,
    /// The number setting at this place of the element's settings.
    Setting(u8),
    /// The hue, the saturation or the brightness of the colour setting there.
    Colour(u8, u8),
}

impl Num {
    /// The ends of its slider.
    pub(crate) fn range(self, element: Option<&LayoutElement>) -> [f64; 3] {
        match self {
            Num::X | Num::Y => [-2000.0, 2000.0, 0.1],
            Num::Size => [0.0, 3.0, 0.01],
            Num::Rotation => [-180.0, 180.0, 1.0],
            Num::Opacity => [0.0, 100.0, 1.0],
            Num::Colour(_, 0) => [0.0, 360.0, 1.0],
            Num::Colour(..) => [0.0, 100.0, 1.0],
            Num::Setting(k) => match element.and_then(|e| settings_of(e).get(usize::from(k))) {
                Some(setting) => match setting.control {
                    Control::Number { min, max, step, .. } => [min, max, step],
                    _ => [0.0, 1.0, 1.0],
                },
                None => [0.0, 1.0, 1.0],
            },
        }
    }
}

/// The texture of the components' pictures, which the application draws: a grid of
/// [`COMPONENT_COLUMNS`] in the order of [`CATALOGUE`].
pub const COMPONENTS_TEXTURE: slam_render::textures::TextureId =
    slam_render::textures::TextureId(u32::MAX - 9);
pub const COMPONENT_COLUMNS: usize = 6;

/// The rows of [`COMPONENTS_TEXTURE`].
pub fn component_rows() -> usize {
    CATALOGUE.len().div_ceil(COMPONENT_COLUMNS)
}

/// The swatch that gives the element its own colours back.
pub(crate) const OWN_COLOUR: u8 = u8::MAX;

/// A colour of the sliders: its hue in degrees, saturation and brightness in percent, and
/// how it is written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Picked {
    pub hsv: [f64; 3],
    pub rgb: [u8; 3],
}

impl Picked {
    pub(crate) fn from_hsv(hsv: [f64; 3]) -> Picked {
        let [h, s, v] = [
            hsv[0].rem_euclid(360.0) / 60.0,
            hsv[1] / 100.0,
            hsv[2] / 100.0,
        ];
        let channel = |n: f64| {
            let k = (n + h) % 6.0;
            let c = v - v * s * k.min(4.0 - k).clamp(0.0, 1.0);
            (c * 255.0).round() as u8
        };
        Picked {
            hsv,
            rgb: [channel(5.0), channel(3.0), channel(1.0)],
        }
    }

    pub(crate) fn from_rgb(rgb: [u8; 3]) -> Picked {
        let [r, g, b] = rgb.map(|c| f64::from(c) / 255.0);
        let v = r.max(g).max(b);
        let c = v - r.min(g).min(b);
        let h = if c == 0.0 {
            0.0
        } else if v == r {
            ((g - b) / c).rem_euclid(6.0)
        } else if v == g {
            (b - r) / c + 2.0
        } else {
            (r - g) / c + 4.0
        };
        let s = if v == 0.0 { 0.0 } else { c / v };
        Picked {
            hsv: [h * 60.0, s * 100.0, v * 100.0],
            rgb,
        }
    }

    /// The colour written as `hex`: `last`, if that is it.
    pub(crate) fn of(hex: &str, last: Option<Picked>) -> Picked {
        let channel = |i: usize| {
            hex.get(1 + 2 * i..3 + 2 * i)
                .and_then(|d| u8::from_str_radix(d, 16).ok())
                .unwrap_or(255)
        };
        let rgb = [channel(0), channel(1), channel(2)];
        last.filter(|last| last.rgb == rgb)
            .unwrap_or_else(|| Picked::from_rgb(rgb))
    }

    pub(crate) fn hex(&self) -> String {
        let [r, g, b] = self.rgb;
        format!("#{r:02X}{g:02X}{b:02X}")
    }

    pub(crate) fn colour(&self) -> Color {
        let [r, g, b] = self.rgb.map(|c| f32::from(c) / 255.0);
        Color::rgb(r, g, b)
    }
}

/// A text field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FieldId {
    Search,
    Number(Num),
    /// The text or colour setting at this place of the element's settings.
    Setting(u8),
    NewLayout,
    NewSkin,
}

/// A text being typed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Field {
    pub id: FieldId,
    pub text: String,
    pub sel: Selection,
}

/// The most bytes a field takes.
const FIELD_BYTES: usize = 256;

impl EditBuffer for Field {
    fn text(&self) -> &str {
        &self.text
    }

    fn replace(&mut self, from: usize, to: usize, with: &str) -> bool {
        if self.text.len() - (to - from) + with.len() > FIELD_BYTES {
            return false;
        }
        self.text.replace_range(from..to, with);
        true
    }
}

impl Field {
    pub(crate) fn new(id: FieldId, text: String) -> Field {
        let mut sel = Selection::default();
        sel.select_all(&text);
        Field { id, text, sel }
    }
}

/// Anything that can be pointed at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Id {
    #[default]
    None,
    Exit,
    File,
    EditMenu,
    ViewMenu,
    Undo,
    Redo,
    Skin,
    Save,
    Tab(bool),
    Field(FieldId),
    Component(u8),
    Layer(u16),
    Eye(u16),
    Lock(u16),
    Plate(u16),
    Snap,
    Aspect,
    Play,
    Seek,
    Align(Align),
    Closest,
    Anchor(Anchor),
    Origin(Anchor),
    Slider(Num),
    Flag(u8),
    Segment(u8, u8),
    Choice(u8),
    Swatch(u8, u8),
    Sprites(bool),
    Folder,
    Clone,
    Delete,
    /// An entry of the menu, or of its submenu.
    Entry(u16),
    SubEntry(u16),
    /// A menu's or the dialog's ground: presses on it do nothing.
    Ground,
    /// A card of the save dialog.
    Way(u8),
    /// A button of a dialog.
    Answer(u8),
}

/// What a press started, followed until the button comes up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Held {
    Move,
    Scale(Anchor),
    Rotate,
    Rubber,
    Layer(usize),
    Slider(Num),
    Seek,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Gesture {
    pub what: Held,
    /// Where it began, window pixels.
    pub from: [f32; 2],
    pub begun: bool,
    /// The element to select alone if the pointer comes up without having moved.
    pub only: Option<usize>,
}

/// A thing that opens and closes with an animation.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Motion {
    pub open: bool,
    towards: Towards,
}

impl Motion {
    fn set(&mut self, open: bool, now_ns: u64, theme: &Theme) {
        self.open = open;
        let to = if open { 1.0 } else { 0.0 };
        self.towards.aim(
            to,
            now_ns,
            Theme::ns(theme.results_window_ms),
            ease_out_cubic,
        );
    }

    pub(crate) fn at(&self, now_ns: u64, theme: &Theme) -> f32 {
        self.towards
            .at(now_ns, Theme::ns(theme.results_window_ms), ease_out_cubic)
    }
}

/// What the screen is, apart from the pointer and time.
#[derive(Clone, Debug)]
pub(crate) struct State {
    pub doc: Document,
    pub title: String,
    pub source: Source,
    pub kind: EditorKind,
    /// The elements as last saved.
    saved: Vec<LayoutElement>,
    /// The numbers of the locked elements.
    pub locked: Vec<u32>,
    pub empty: u64,
    pub skins: Arc<[Box<str>]>,
    pub skin: usize,
    /// The images of the shown skin.
    pub images: Arc<[Box<str>]>,
    pub layers_tab: bool,
    pub search: String,
    pub snapping: bool,
    pub aspect: Aspect,
    pub hidden: bool,
    pub menu: Option<Menu>,
    /// The menu and the dialog last opened: they stay drawn while they fade out.
    pub shown_menu: Option<Menu>,
    pub dialog: Option<Dialog>,
    pub shown_dialog: Option<Dialog>,
    pub field: Option<Field>,
    pub problem: Option<SaveProblem>,
    pub guides: [Option<Guide>; 2],
    /// The rubber band's corners, canvas pixels.
    pub rubber: Option<[[f32; 2]; 2]>,
    /// Where a dragged layer would go.
    pub drop_at: Option<usize>,
    /// The colour last set with the sliders: a grey keeps the hue it was made of.
    pub picked: Option<Picked>,
    /// The components with a picture, a bit each.
    pub components: u64,
    /// The results components are drawn by the picture's painter (ADR-0313).
    pub thumbnails: bool,
}

impl State {
    pub(crate) fn is_locked(&self, index: usize) -> bool {
        self.locked.contains(&self.doc.id(index))
    }
}

/// What the layout is built from: a copy of the state, taken when it changed.
#[derive(Clone, Debug)]
pub(crate) struct Snapshot {
    pub title: String,
    pub changed: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub can_paste: bool,
    pub source: Source,
    pub kind: EditorKind,
    pub elements: Vec<ElementInfo>,
    /// The first selected element.
    pub first: Option<Box<LayoutElement>>,
    pub selection: Selected,
    pub layers_tab: bool,
    pub search: String,
    pub snapping: bool,
    pub aspect: Aspect,
    pub hidden: bool,
    pub menu: Option<Menu>,
    pub dialog: Option<Dialog>,
    pub field: Option<Field>,
    pub problem: Option<SaveProblem>,
    /// The canvas the quads are in.
    pub canvas: Canvas,
    pub bounds: Option<crate::menu::Rect>,
    /// The single selected element's anchor and origin points.
    pub tether: Option<[[f32; 2]; 2]>,
    pub guides: [Option<Guide>; 2],
    pub rubber: Option<[[f32; 2]; 2]>,
    pub drop_at: Option<usize>,
    pub picked: Option<Picked>,
    pub components: u64,
    pub thumbnails: bool,
    pub skins: Arc<[Box<str>]>,
    pub skin: usize,
    /// The images of the shown skin.
    pub images: Arc<[Box<str>]>,
}

#[derive(Clone, Debug)]
pub(crate) struct ElementInfo {
    pub element: LayoutElement,
    pub quad: [[f32; 2]; 4],
    pub origin: [f32; 2],
    pub selected: bool,
    pub locked: bool,
    pub empty: bool,
}

/// What the selected elements have in common; `None` where they differ.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Selected {
    pub count: usize,
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub size: Option<f32>,
    pub rotation: Option<f32>,
    pub opacity: Option<f32>,
    pub anchor: Option<Anchor>,
    pub closest: bool,
    pub origin: Option<Anchor>,
    /// All of one component: its settings are shown.
    pub alike: bool,
    /// All have skin sprites, and whether they are all the layout's own.
    pub sprites: Option<bool>,
}

fn common<T: PartialEq + Copy>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let first = values.next()?;
    values.all(|v| v == first).then_some(first)
}

impl Selected {
    fn of(doc: &Document) -> Selected {
        let chosen = || doc.selected().iter().map(|&i| &doc.elements()[i]);
        let count = doc.selected().len();
        Selected {
            count,
            x: common(chosen().map(|e| e.position[0])),
            y: common(chosen().map(|e| e.position[1])),
            size: common(chosen().map(|e| e.scale[0].abs())),
            rotation: common(chosen().map(|e| e.rotation)),
            opacity: common(chosen().map(|e| e.alpha)),
            anchor: common(chosen().map(|e| e.anchor)),
            closest: count > 0 && doc.selected().iter().all(|&i| !doc.is_fixed(i)),
            origin: common(chosen().map(|e| e.origin)),
            alike: common(chosen().map(component_name_and_detail)).is_some(),
            sprites: (count > 0 && chosen().all(catalogue::has_skin_sprites))
                .then(|| chosen().all(|e| e.sprite.is_some())),
        }
    }
}

fn component_name_and_detail(e: &LayoutElement) -> (&'static str, &'static str) {
    component_of(e).map_or(("", ""), |c| (c.name_key, c.detail_key))
}

/// The screen as the draw side sees it; cheap to clone.
#[derive(Clone, Debug)]
pub struct EditorFrame {
    pub(crate) revision: u64,
    pub(crate) content: Arc<Snapshot>,
    pub(crate) hover: Hover<Id>,
    pub(crate) pressed: Press<Id>,
    pub(crate) timeline: Timeline,
    pub(crate) picture_ready: bool,
    pub(crate) picture_since: u64,
    pub(crate) menu: Motion,
    pub(crate) dialog: Motion,
    pub(crate) panels: Motion,
    pub(crate) left_scroll: Scroll,
    pub(crate) right_scroll: Scroll,
    pub(crate) menu_scroll: Scroll,
}

/// The screen on the update thread.
#[derive(Clone, Debug)]
pub struct EditorScreen {
    default_text: String,
    pub(crate) state: State,
    pub(crate) frame: EditorFrame,
    pub(crate) pointer: [f32; 2],
    pub(crate) gesture: Option<Gesture>,
    pub(crate) shift: bool,
    pub(crate) ctrl: bool,
    pub(crate) alt: bool,
    /// Leave once the save that is under way is done.
    pub(crate) leaving: bool,
    pub(crate) pending: Option<EditorEvent>,
    /// What the save under way was sent, by the elements' ids.
    sent: Option<(Vec<LayoutElement>, Vec<u32>)>,
    placement: u64,
    structure: u64,
    dirty: bool,
}

/// The same screen in the same state: every change counts up.
impl PartialEq for EditorScreen {
    fn eq(&self, other: &EditorScreen) -> bool {
        self.frame.revision == other.frame.revision
            && self.pointer == other.pointer
            && self.state.doc.elements() == other.state.doc.elements()
    }
}

/// Whether the two differ in what only needs the HUD to place its elements again.
fn placed_differently(a: &LayoutElement, b: &LayoutElement) -> bool {
    a.anchor != b.anchor
        || a.origin != b.origin
        || a.position != b.position
        || a.scale != b.scale
        || a.rotation != b.rotation
        || a.alpha != b.alpha
        || a.visible != b.visible
}

/// Whether the two differ in what the HUD is built from.
fn built_differently(a: &LayoutElement, b: &LayoutElement) -> bool {
    // The fixed anchor is the editor's own note.
    let read = |e: &LayoutElement, other: &LayoutElement| {
        e.properties
            .iter()
            .any(|(k, v)| k != document::FIXED_ANCHOR && other.properties.get(k) != Some(v))
    };
    // The HUD only takes an attachment away in place, not back.
    a.component != b.component
        || a.sprite != b.sprite
        || a.attach != b.attach
        || read(a, b)
        || read(b, a)
}

impl EditorScreen {
    pub fn new(start: EditorStart, now_ns: u64) -> EditorScreen {
        // The size is a guess until the first layout says it.
        let canvas = Canvas {
            width: 1280.0,
            height: 720.0,
            game_scale: start.game_scale,
        };
        let state = State {
            saved: start.elements.clone(),
            doc: Document::new(start.elements, canvas),
            title: start.title,
            source: start.source,
            kind: start.kind,
            locked: Vec::new(),
            empty: 0,
            skins: Arc::from(Vec::new()),
            skin: 0,
            images: Arc::from(Vec::new()),
            layers_tab: false,
            search: String::new(),
            snapping: true,
            aspect: Aspect::Window,
            hidden: false,
            menu: None,
            shown_menu: None,
            dialog: None,
            shown_dialog: None,
            field: None,
            problem: None,
            guides: [None; 2],
            rubber: None,
            drop_at: None,
            picked: None,
            components: 0,
            thumbnails: false,
        };
        let frame = EditorFrame {
            revision: 1,
            content: Arc::new(snapshot(&state)),
            hover: Hover::default(),
            pressed: Press::default(),
            timeline: Timeline::default(),
            picture_ready: false,
            picture_since: now_ns,
            menu: Motion::default(),
            dialog: Motion::default(),
            panels: Motion::default(),
            left_scroll: Scroll::default(),
            right_scroll: Scroll::default(),
            menu_scroll: Scroll::default(),
        };
        EditorScreen {
            default_text: String::new(),
            state,
            frame,
            pointer: [-1.0; 2],
            gesture: None,
            shift: false,
            ctrl: false,
            alt: false,
            leaving: false,
            pending: None,
            sent: None,
            placement: 0,
            structure: 0,
            dirty: false,
        }
    }

    pub fn title(&self) -> &str {
        &self.state.title
    }

    /// Takes over what was copied in the layout edited before; `foreign`: another one.
    pub fn set_clipboard(&mut self, elements: Vec<LayoutElement>, foreign: bool) {
        self.state.doc.set_clipboard(elements, foreign);
        self.publish();
    }

    pub fn source(&self) -> &Source {
        &self.state.source
    }

    pub fn document(&self) -> &Document {
        &self.state.doc
    }

    /// Goes up when elements are placed differently.
    pub fn placement(&self) -> u64 {
        self.placement
    }

    /// Goes up when the HUD must be built again.
    pub fn structure(&self) -> u64 {
        self.structure
    }

    /// Whether the pointer holds something: an element, a handle or a slider.
    pub fn is_holding(&self) -> bool {
        self.gesture.is_some()
    }

    /// Whether a menu or a dialog is open.
    pub fn popup_open(&self) -> bool {
        self.state.menu.is_some() || self.state.dialog.is_some()
    }

    pub fn is_changed(&self) -> bool {
        self.state.doc.is_changed()
    }

    /// Whether a text field has the caret: the typing keys are then to come as
    /// [`EditorInput::Type`], `Erase` and `Edit`, not as the editor's shortcuts.
    pub fn is_typing(&self) -> bool {
        self.state.field.is_some()
    }

    /// Takes what was drawn; shown after the next [`Self::input`] or [`Self::poll`].
    pub fn set_drawn(&mut self, index: usize, drawn: Drawn) {
        let old = self.state.doc.drawn(index);
        let far =
            |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() > 0.05 || (a[1] - b[1]).abs() > 0.05;
        if index < self.state.doc.elements().len()
            && (far(old.size, drawn.size) || far(old.origin, drawn.origin))
        {
            self.state.doc.set_drawn(index, drawn);
            self.dirty = true;
        }
    }

    /// Which elements draw nothing with this skin, a bit per element.
    pub fn set_empty(&mut self, bits: u64) {
        if self.state.empty != bits {
            self.state.empty = bits;
            self.publish();
        }
    }

    pub fn set_skins(&mut self, names: Arc<[Box<str>]>, selected: usize) {
        self.state.skin = selected.min(names.len().saturating_sub(1));
        self.state.skins = names;
        self.publish();
    }

    pub fn set_timeline(&mut self, timeline: Timeline) {
        self.frame.timeline = timeline;
    }

    pub fn set_picture_ready(&mut self, ready: bool, now_ns: u64) {
        if self.frame.picture_ready != ready {
            self.frame.picture_ready = ready;
            self.frame.picture_since = now_ns;
        }
    }

    /// The layout was saved: the dialog closes. If the player was leaving, the next
    /// [`Self::poll`] returns [`EditorEvent::Leave`].
    ///
    /// `written` are the elements sent, as they were written: with the sprite folders and
    /// the places in a lazer file they have now.
    pub fn saved(&mut self, title: String, source: Source, written: Vec<LayoutElement>) {
        self.state.title = title;
        self.state.source = source;
        if let Some((elements, ids)) = self.sent.take() {
            let sprites = |doc: &Document| -> Vec<Option<String>> {
                doc.elements().iter().map(|e| e.sprite.clone()).collect()
            };
            let before = sprites(&self.state.doc);
            self.state.doc.mark_saved_as(&elements, &ids, &written);
            if sprites(&self.state.doc) != before {
                self.structure += 1;
            }
            self.state.saved = written;
        }
        self.state.problem = None;
        self.state.dialog = None;
        self.state.shown_dialog = None;
        self.state.field = None;
        self.frame.dialog = Motion::default();
        // Changed since it was sent, it is not saved whole: the player is asked again.
        if std::mem::take(&mut self.leaving) && !self.state.doc.is_changed() {
            self.pending = Some(EditorEvent::Leave);
        }
        self.publish();
    }

    pub fn save_refused(&mut self, problem: SaveProblem) {
        self.sent = None;
        self.state.problem = Some(problem);
        if self.state.dialog.is_none() {
            self.leaving = false;
        }
        self.publish();
    }

    /// Tells that something other than a save failed; one under way goes on.
    pub fn action_failed(&mut self) {
        self.state.problem = Some(SaveProblem::Action);
        self.publish();
    }

    /// Lets one save go at a time: `None` while another is under way.
    pub fn sending(&mut self, event: Option<EditorEvent>) -> Option<EditorEvent> {
        if matches!(event, Some(EditorEvent::Save(_))) {
            if self.sent.is_some() {
                return None;
            }
            let doc = &self.state.doc;
            self.sent = Some((doc.elements().to_vec(), doc.ids().to_vec()));
        }
        event
    }

    /// The application copied the skin's sprites of the element with this
    /// [`Document::id`] into `folder` of the layout, or dropped them: one step of undo.
    pub fn set_sprites(&mut self, id: u32, folder: Option<String>) {
        self.edit(|doc| doc.set_sprite(id, folder));
        self.publish();
    }

    /// Whether the results components' cards show them as the screen draws them, by the
    /// picture's painter (ADR-0313).
    pub fn set_thumbnails(&mut self, thumbnails: bool) {
        if self.state.thumbnails != thumbnails {
            self.state.thumbnails = thumbnails;
            self.publish();
        }
    }

    /// Which components have their picture in [`COMPONENTS_TEXTURE`], a bit each.
    pub fn set_components(&mut self, components: u64) {
        if self.state.components != components {
            self.state.components = components;
            self.publish();
        }
    }

    /// The images of the shown skin that can be chosen.
    pub fn set_images(&mut self, names: Arc<[Box<str>]>) {
        self.state.images = names;
        self.publish();
    }

    /// The application copied the image `name` into `folder` of the layout: for the element
    /// with this [`Document::id`], or a new one about `at` (the middle without).
    pub fn show_image(
        &mut self,
        id: Option<u32>,
        at: Option<[f32; 2]>,
        folder: String,
        name: &str,
    ) {
        self.edit(|doc| match id {
            Some(id) => doc.set_own_image(id, folder, name),
            None => {
                let image = CATALOGUE
                    .iter()
                    .find(|c| c.sample == catalogue::Sample::Image);
                let Some(mut element) = image.map(|c| c.element()) else {
                    return;
                };
                element.sprite = Some(folder);
                element
                    .properties
                    .insert(SPRITE_NAME.to_owned(), name.into());
                doc.add_at(element, at);
            }
        });
        self.publish();
    }

    /// Where the pointer is on the canvas, in its pixels.
    pub fn pointer_on_canvas(&self, layout: &EditorLayout) -> Option<[f32; 2]> {
        let [x, y] = self.on_canvas(layout, self.pointer);
        let canvas = self.state.doc.canvas();
        let inside = (0.0..=canvas.width).contains(&x) && (0.0..=canvas.height).contains(&y);
        inside.then_some([x, y])
    }

    /// The application copied the own sprites of the pasted element with this
    /// [`Document::id`] into `folder` of the layout.
    pub fn bring_sprites(&mut self, id: u32, folder: &str) {
        self.edit(|doc| doc.bring_sprite(id, folder));
        self.publish();
    }

    pub fn frame(&self) -> EditorFrame {
        self.frame.clone()
    }

    /// Changes the document and counts what kind of change it was.
    pub(crate) fn edit<T>(&mut self, change: impl FnOnce(&mut Document) -> T) -> T {
        let doc = &mut self.state.doc;
        let before = doc.elements().to_vec();
        let ids: Vec<u32> = (0..before.len()).map(|i| doc.id(i)).collect();
        let out = change(doc);
        let after = doc.elements();
        if after.len() != before.len()
            || ids.iter().enumerate().any(|(i, id)| doc.id(i) != *id)
            || before
                .iter()
                .zip(after)
                .any(|(a, b)| built_differently(a, b))
        {
            self.structure += 1;
        }
        if before.len() != after.len()
            || before
                .iter()
                .zip(after)
                .any(|(a, b)| placed_differently(a, b))
        {
            self.placement += 1;
        }
        self.dirty = true;
        out
    }

    /// Takes a new snapshot: the layout must be built again.
    pub(crate) fn publish(&mut self) {
        self.dirty = false;
        self.frame.content = Arc::new(snapshot(&self.state));
        self.frame.revision += 1;
    }

    /// Publishes if anything marked the state changed.
    pub(crate) fn settle(&mut self) {
        if self.dirty {
            self.publish();
        }
    }
}

fn snapshot(state: &State) -> Snapshot {
    let doc = &state.doc;
    let elements = doc
        .elements()
        .iter()
        .enumerate()
        .map(|(i, e)| ElementInfo {
            element: e.clone(),
            quad: doc.quad(i),
            origin: doc.origin(i),
            selected: doc.is_selected(i),
            locked: state.is_locked(i),
            empty: i < 64 && state.empty & (1 << i) != 0,
        })
        .collect();
    let canvas = doc.canvas();
    let tether = match doc.selected() {
        &[i] if doc.elements()[i].attach.is_none() => {
            let [x, y] = doc.elements()[i].anchor.fraction();
            Some([[x * canvas.width, y * canvas.height], doc.origin(i)])
        }
        _ => None,
    };
    Snapshot {
        title: state.title.clone(),
        changed: doc.is_changed(),
        can_undo: doc.can_undo(),
        can_redo: doc.can_redo(),
        can_paste: doc.can_paste(),
        source: state.source.clone(),
        kind: state.kind,
        elements,
        first: doc
            .selected()
            .first()
            .map(|&i| Box::new(doc.elements()[i].clone())),
        selection: Selected::of(doc),
        layers_tab: state.layers_tab,
        search: state.search.clone(),
        snapping: state.snapping,
        aspect: state.aspect,
        hidden: state.hidden,
        menu: state.menu.or(state.shown_menu),
        dialog: state.dialog.or(state.shown_dialog),
        field: state.field.clone(),
        problem: state.problem,
        canvas,
        bounds: doc.selection_bounds(),
        tether,
        guides: state.guides,
        rubber: state.rubber,
        drop_at: state.drop_at,
        picked: state.picked,
        components: state.components,
        thumbnails: state.thumbnails,
        skins: Arc::clone(&state.skins),
        skin: state.skin,
        images: Arc::clone(&state.images),
    }
}

/// A colour setting's text if it reads as one: `#RRGGBB` or `#RRGGBBAA`.
pub(crate) fn colour_text(text: &str) -> Option<Value> {
    let digits = text.trim().trim_start_matches('#');
    (matches!(digits.len(), 6 | 8) && digits.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| format!("#{}", digits.to_uppercase()).into())
}

#[cfg(test)]
mod tests;
