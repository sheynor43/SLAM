//! The welcome window, which is the quick setup too (ADR-0269): over the screens, in steps,
//! open at the first start and from the settings. The application makes a [`Page`] of its
//! texts and values; [`WelcomeContent`] lays it out once for hit testing and drawing alike,
//! [`Welcome`] holds the motion and turns the pointer and keys into [`WelcomeEvent`]s, and
//! [`WelcomeView`] draws a [`WelcomeFrame`].

use std::sync::Arc;

use slam_render::Color;
use slam_text::Icon;

use crate::anim::{Towards, ease_in_out_cubic, ease_out_cubic, progress};
use crate::menu::Rect;
use crate::theme::{Animations, Theme};
use crate::widgets::{HoldConfirm, HoldInput, HoldLayout};

mod compose;
mod parts;
mod scenes;
mod view;

pub use compose::WelcomeContent;
pub use parts::{Action, Frame, PathField, PathState, Progress, Stage, Status, Tone};
pub use scenes::Scene;
pub use view::{Flags, MAX_WELCOME_GLYPHS, MAX_WELCOME_SHAPES, Pictures, WelcomeView};

/// The steps of the welcome window.
pub const STEPS: usize = 9;
/// The controls whose motion a page has.
pub const MAX_CONTROLS: usize = 48;
/// The blocks a page comes in by.
pub const MAX_BLOCKS: usize = 12;

/// The application's name of a control.
pub type Id = u16;

/// Language illustrations, independent of the player's location.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    Gb,
    Ru,
    Cn,
}

/// What stands left of a choice's texts.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Mark {
    #[default]
    None,
    Text(String),
    Icon(Icon),
    Flag(Flag),
}

/// A small word at the right: something found, or not there yet.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Badge {
    #[default]
    None,
    Good(String),
    Quiet(String),
    /// Something new to be had.
    New(String),
}

/// One of several to choose from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    pub id: Id,
    pub mark: Mark,
    pub title: String,
    pub note: String,
    pub badge: Badge,
    pub selected: bool,
    /// A disabled one is dimmed and takes no pointer.
    pub enabled: bool,
}

/// A setting's control.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// Its place on the track, 0 to 1, and the value as text.
    Slider(f32, String),
    Toggle(bool),
    /// One of a list, stepped with the arrows beside it.
    Stepper(String),
    /// Keys, each a control of its own: the texts, and which waits for a key.
    Keys(Vec<(Id, String)>, Option<Id>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub id: Id,
    pub label: String,
    pub note: String,
    pub value: Value,
}

/// A colour scheme to choose, shown in its own colours: the background, then three of its
/// others.
#[derive(Clone, Debug, PartialEq)]
pub struct Swatch {
    pub id: Id,
    pub name: String,
    pub colours: [Color; 4],
    pub selected: bool,
}

/// A line of what the import changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fact {
    pub changes: bool,
    pub name: String,
    pub value: String,
}

/// A card of the features.
#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    pub icon: Icon,
    pub title: String,
    pub note: String,
    /// Where it is found.
    pub place: String,
    pub scene: Scene,
}

/// A part of a page, top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Caption(String, Badge),
    /// Choices side by side.
    Choices(Vec<Choice>),
    /// Colour schemes, in rows.
    Swatches(Vec<Swatch>),
    /// Cards of settings side by side, each with its caption (empty: none).
    Settings(Vec<(String, Vec<Setting>)>),
    /// A place with a button: the icon, the texts, the badge, the button.
    Place(Icon, String, String, Badge, (Id, String)),
    /// Choices under one another beside a card of what the chosen one changes.
    Import(Vec<Choice>, String, Vec<Fact>),
    /// The guide, a place at a time: tabs, a picture that comes closer to the place, what
    /// it is, and what to do there.
    Guide {
        tabs: Vec<String>,
        tab: usize,
        scene: Scene,
        /// Which of the scene's places is shown.
        place: usize,
        title: String,
        note: String,
        /// What to do, one after another.
        how: Vec<String>,
        /// The key that does it, a word under it, and whether the player has tried it.
        key: Option<(String, String, bool)>,
    },
    /// A document to read: tabs of several, its sections beside the text of the one shown, and
    /// a button that opens it elsewhere.
    Document {
        tabs: Vec<String>,
        tab: usize,
        sections: Vec<String>,
        section: usize,
        /// The paragraphs, and whether each is an item of a list.
        text: Vec<(bool, String)>,
        open: (Id, String),
    },
    /// The features, and which one's picture and words are shown.
    Features(Vec<Feature>, usize),
    /// Choices under one another, each with its mark at the left and its badge at the right.
    Options(Vec<Choice>),
    Path(PathField),
    Status(Status),
    /// A card that warns, or says what is wrong.
    Message {
        tone: Tone,
        title: String,
        note: String,
    },
    /// A button of its own, under what it is about.
    Button(Id, String),
    /// A quiet paragraph.
    Note(String),
    Progress(Progress),
    /// The end: the logo over a title and lines.
    Finale {
        title: String,
        lines: Vec<String>,
    },
}

/// A page and the texts around it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub step: usize,
    pub steps: Vec<String>,
    pub frame: Frame,
    /// Whether the window has its cross.
    pub closable: bool,
    /// What the main button is.
    pub action: Action,
    /// Under the window's name, and at the bottom of the rail.
    pub subtitle: String,
    pub again: String,
    pub title: String,
    pub lead: String,
    pub blocks: Vec<Block>,
    pub skip: String,
    pub back: String,
    pub next: String,
}

/// What of the window the pointer is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Close,
    Skip,
    Back,
    Next,
    Step(u8),
    Control(Id),
    Slider(Id),
    Arrow(Id, i8),
    Tab(u8),
    /// A place of the guide's screen.
    Place(u8),
    Feature(u8),
}

/// What the player asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WelcomeEvent {
    /// The cross, Escape or "Skip".
    Close,
    /// The installer's button at the left, where "Skip" is.
    Aside,
    /// The main button: on with what the page offers.
    Next,
    /// The button beside it: back where the player was.
    Back,
    /// To this step, and nothing else.
    Step(usize),
    Control(Id),
    /// A slider at this place of its track; `done` once it is let go.
    Slide {
        id: Id,
        to: f32,
        done: bool,
    },
    Arrow(Id, i8),
    Tab(usize),
    Place(usize),
    Feature(usize),
}

/// What of the guide's picture shows and what is lit on it, as parts of its width and
/// height: the left, the top and the size of what shows, then the left, the top, the width
/// and the height of the place.
pub(crate) type Camera = [f32; 7];

/// All of the picture, all of it lit.
pub(crate) const WHOLE: Camera = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0];

/// The motion of the window as the draw side needs it.
#[derive(Clone, Copy, Debug)]
pub struct WelcomeFrame {
    pub openness: f32,
    /// The page before goes the other way: how far it has gone, 0 to 1, and which way the
    /// player went.
    pub turn: f32,
    pub forward: bool,
    /// How far each block has come in.
    pub blocks: [f32; MAX_BLOCKS],
    /// The controls on their way to their values.
    pub controls: [f32; MAX_CONTROLS],
    /// Where the rail's plate is, in steps.
    pub rail: f32,
    /// How full the main button's hold is.
    pub hold: f32,
    pub camera: Camera,
    /// What gives way to another in its place: which, how far, and which way it goes.
    pub swap: Option<(Swapped, f32, f32)>,
    pub hover: Option<Hit>,
    /// The one pointed at before, and how lit both are.
    pub hovered: Option<Hit>,
    pub light: [f32; 2],
    pub pressed: Option<Hit>,
    pub now_ns: u64,
}

impl Default for WelcomeFrame {
    fn default() -> Self {
        WelcomeFrame {
            openness: 0.0,
            turn: 1.0,
            forward: true,
            blocks: [1.0; MAX_BLOCKS],
            controls: [0.0; MAX_CONTROLS],
            rail: 0.0,
            hold: 0.0,
            camera: WHOLE,
            swap: None,
            hover: None,
            hovered: None,
            light: [0.0; 2],
            pressed: None,
            now_ns: 0,
        }
    }
}

const OPEN_MS: f32 = 320.0;
const CLOSE_MS: f32 = 200.0;
const TURN_MS: f32 = 300.0;
/// A block begins to come in this long after the one before it.
const STAGGER_MS: f32 = 40.0;
const BLOCK_MS: f32 = 260.0;
const CONTROL_MS: f32 = 180.0;
const LIGHT_MS: f32 = 120.0;
/// A stepper's option or a section's words give way to the next.
const SWAP_MS: f32 = 240.0;
/// The guide's picture goes to another place.
const CAMERA_MS: f32 = 560.0;

fn ns(ms: f32) -> u64 {
    Theme::ns(ms)
}

/// Where `x` is along `track`, 0 to 1.
fn along(track: &Rect, x: f32) -> f32 {
    ((x - track.x) / track.width.max(1.0)).clamp(0.0, 1.0)
}

/// What changes in its place while the page stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Swapped {
    /// The option of a stepper, sideways.
    Option(Id),
    /// What a list shows beside it, down or up as the list goes: a document's words, a
    /// feature's picture.
    Words,
}

/// Something that shows another content than before.
#[derive(Clone, Debug)]
struct Swap {
    what: Swapped,
    /// The page with what goes.
    from: Arc<WelcomeContent>,
    since_ns: u64,
    way: f32,
}

/// The window on the update side.
#[derive(Clone, Debug)]
pub struct Welcome {
    open: bool,
    openness: Towards,
    content: Option<Arc<WelcomeContent>>,
    /// The page that goes, while it goes.
    leaving: Option<Arc<WelcomeContent>>,
    turned_ns: u64,
    forward: bool,
    block_ns: [u64; MAX_BLOCKS],
    controls: [Towards; MAX_CONTROLS],
    rail: Towards,
    camera: [Towards; 7],
    swap: Option<Swap>,
    /// The way of the arrow pressed last.
    way: f32,
    hover: Option<Hit>,
    hovered: Option<Hit>,
    light: [Towards; 2],
    pressed: Option<Hit>,
    /// The track of the slider held, as it was when taken: the window may grow under the
    /// pointer with the scale the slider sets.
    grip: Option<Rect>,
    /// The hold of a dangerous main button, timed by the theme the window was opened with.
    hold: Option<HoldConfirm>,
}

impl Default for Welcome {
    fn default() -> Self {
        Welcome {
            open: false,
            openness: Towards::default(),
            content: None,
            leaving: None,
            turned_ns: 0,
            forward: true,
            block_ns: [0; MAX_BLOCKS],
            controls: [Towards::default(); MAX_CONTROLS],
            rail: Towards::default(),
            camera: WHOLE.map(|value| Towards::rest(value, 0)),
            swap: None,
            way: 1.0,
            hover: None,
            hovered: None,
            light: [Towards::default(); 2],
            pressed: None,
            grip: None,
            hold: None,
        }
    }
}

impl Welcome {
    /// How long a motion of `ms` lasts: only fades stay without the full animations.
    fn length(theme: &Theme, ms: f32) -> u64 {
        match theme.animations {
            Animations::Off => 0,
            _ => theme.transition_ns(ns(ms)),
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Whether any of it shows.
    pub fn shows(&self, now_ns: u64, theme: &Theme) -> bool {
        self.open || self.openness_at(now_ns, theme) > 0.0
    }

    fn openness_at(&self, now_ns: u64, theme: &Theme) -> f32 {
        let ms = if self.open { OPEN_MS } else { CLOSE_MS };
        self.openness
            .at(now_ns, Self::length(theme, ms), ease_out_cubic)
    }

    fn aim(&mut self, open: bool, now_ns: u64, theme: &Theme) {
        let now = self.openness_at(now_ns, theme);
        self.openness = Towards::rest(now, now_ns);
        self.open = open;
        let ms = if open { OPEN_MS } else { CLOSE_MS };
        let to = f32::from(u8::from(open));
        self.openness
            .aim(to, now_ns, Self::length(theme, ms), ease_out_cubic);
    }

    /// Opens it on `content`.
    pub fn open(&mut self, content: Arc<WelcomeContent>, now_ns: u64, theme: &Theme) {
        self.content = None;
        self.leaving = None;
        self.hover = None;
        self.hovered = None;
        self.pressed = None;
        self.hold = Some(HoldConfirm::new(theme));
        self.show(content, now_ns);
        self.aim(true, now_ns, theme);
    }

    pub fn close(&mut self, now_ns: u64, theme: &Theme) {
        if self.open {
            self.aim(false, now_ns, theme);
            self.pressed = None;
            self.drop_hold(now_ns);
        }
    }

    fn drop_hold(&mut self, now_ns: u64) {
        if let Some(hold) = &mut self.hold {
            hold.cancel(now_ns);
        }
    }

    /// The main button's place, when it is one to hold.
    fn held_button(&self) -> Option<HoldLayout> {
        let content = self.content.as_ref().filter(|_| self.open)?;
        if content.action != Action::Hold {
            return None;
        }
        Some(HoldLayout {
            bounds: content.area_of(Hit::Next)?,
            scale: content.unit,
        })
    }

    /// Gives `input` to the main button's hold.
    fn hold_input(&mut self, input: HoldInput, now_ns: u64) -> Option<WelcomeEvent> {
        let layout = self.held_button()?;
        let done = self.hold.as_mut()?.input(input, &layout, now_ns);
        done.map(|_| WelcomeEvent::Next)
    }

    /// The confirming key went down or up: it holds a button that is to be held.
    pub fn hold_key(&mut self, down: bool, now_ns: u64) -> Option<WelcomeEvent> {
        let input = if down {
            HoldInput::KeyDown
        } else {
            HoldInput::KeyUp
        };
        self.hold_input(input, now_ns)
    }

    /// Advances the clock of a hold: [`WelcomeEvent::Next`] once, when it is full.
    pub fn update(&mut self, now_ns: u64) -> Option<WelcomeEvent> {
        self.held_button()?;
        self.hold.as_mut()?.update(now_ns)?;
        Some(WelcomeEvent::Next)
    }

    /// Whether the pointer holds a slider.
    pub fn holds_slider(&self) -> bool {
        matches!(self.pressed, Some(Hit::Slider(_)))
    }

    /// What the pointer is on.
    pub fn hover(&self) -> Option<Hit> {
        self.hover.filter(|_| self.open)
    }

    pub fn content(&self) -> Option<&Arc<WelcomeContent>> {
        self.content.as_ref()
    }

    /// The page with the option or the words that go, while they go, for the draw side.
    pub fn swapped(&self, now_ns: u64, theme: &Theme) -> Option<&Arc<WelcomeContent>> {
        self.swapping(now_ns, theme).map(|swap| &swap.from)
    }

    fn swapping(&self, now_ns: u64, theme: &Theme) -> Option<&Swap> {
        let length = Self::length(theme, SWAP_MS);
        self.swap
            .as_ref()
            .filter(|swap| now_ns < swap.since_ns.saturating_add(length))
    }

    /// The page on its way out, for the draw side.
    pub fn leaving(&self, now_ns: u64, theme: &Theme) -> Option<&Arc<WelcomeContent>> {
        let length = Self::length(theme, TURN_MS);
        self.leaving
            .as_ref()
            .filter(|_| now_ns < self.turned_ns.saturating_add(length))
    }

    /// Shows `content`: another step's page takes the place of the one there; the same
    /// page's values go to their new places, and what its texts changed fades in.
    pub fn show(&mut self, content: Arc<WelcomeContent>, now_ns: u64) {
        let turned = self
            .content
            .as_ref()
            .is_none_or(|before| before.step() != content.step() || before.steps != content.steps);
        if turned || content.action != Action::Hold {
            // Nothing of a hold goes over to another page's button.
            if let Some(hold) = &mut self.hold {
                hold.cancel(now_ns);
            }
        }
        for (i, control) in self.controls.iter_mut().enumerate() {
            let value = content.control(i);
            if turned {
                *control = Towards::rest(value, now_ns);
            } else if self
                .pressed
                .is_some_and(|hit| matches!(hit, Hit::Slider(_)))
            {
                // Under the pointer it does not lag.
                *control = Towards::rest(value, now_ns);
            } else {
                control.aim(value, now_ns, ns(CONTROL_MS), ease_out_cubic);
            }
        }
        if let Some((scene, to)) = content.camera() {
            let shown = self.content.as_ref().and_then(|before| before.camera());
            // Another screen is seen whole first.
            if turned || shown.is_none_or(|(before, _)| before != scene) {
                self.camera = WHOLE.map(|value| Towards::rest(value, now_ns));
            }
            for (part, to) in self.camera.iter_mut().zip(to) {
                part.aim(to, now_ns, ns(CAMERA_MS), ease_in_out_cubic);
            }
        }
        if turned {
            self.swap = None;
            self.block_ns = [now_ns; MAX_BLOCKS];
            let step = content.step();
            match self.content.take() {
                Some(before) => {
                    self.forward = step > before.step();
                    self.leaving = Some(before);
                    self.rail
                        .aim(step as f32, now_ns, ns(TURN_MS), ease_in_out_cubic);
                }
                None => {
                    self.forward = true;
                    self.rail = Towards::rest(step as f32, now_ns);
                }
            }
            self.turned_ns = now_ns;
        } else if let Some(before) = &self.content {
            let stepped = content.stepped_from(before);
            let turned = content.section_from(before);
            let swap = stepped
                .map(|id| (Swapped::Option(id), self.way))
                .or(turned.map(|way| (Swapped::Words, way)));
            if let Some((what, way)) = swap {
                self.swap = Some(Swap {
                    what,
                    from: Arc::clone(before),
                    since_ns: now_ns,
                    way,
                });
            }
            for (i, since) in self.block_ns.iter_mut().enumerate() {
                if before.block_key(i) != content.block_key(i) {
                    // Without the wait of a page that comes in.
                    *since = now_ns.saturating_sub(ns(STAGGER_MS) * i as u64);
                }
            }
        }
        self.content = Some(content);
    }

    /// Shows `content` as [`Welcome::show`], its new texts there at once: something else
    /// brings the new language in.
    pub fn show_at_once(&mut self, content: Arc<WelcomeContent>, now_ns: u64) {
        let blocks = self.block_ns;
        let same = self
            .content
            .as_ref()
            .is_some_and(|before| before.step() == content.step());
        self.show(content, now_ns);
        if same {
            self.block_ns = blocks;
        }
    }

    /// The pointer at `at`, in window pixels; a slider held follows it.
    pub fn pointer(&mut self, at: [f32; 2], now_ns: u64) -> Option<WelcomeEvent> {
        let content = self.content.as_ref().filter(|_| self.open)?;
        let hit = content.hit(at);
        if hit != self.hover {
            self.hovered = self.hover;
            self.hover = hit;
            let was = self.light[0].at(now_ns, ns(LIGHT_MS), ease_out_cubic);
            self.light = [Towards::rest(0.0, now_ns), Towards::rest(was, now_ns)];
            self.light[0].aim(1.0, now_ns, ns(LIGHT_MS), ease_out_cubic);
            self.light[1].aim(0.0, now_ns, ns(LIGHT_MS), ease_out_cubic);
        }
        let moved = HoldInput::PointerMove { x: at[0], y: at[1] };
        if let Some(event) = self.hold_input(moved, now_ns) {
            return Some(event);
        }
        let Some(Hit::Slider(id)) = self.pressed else {
            return None;
        };
        let to = along(&self.grip?, at[0]);
        Some(WelcomeEvent::Slide {
            id,
            to,
            done: false,
        })
    }

    /// The left button goes down at `at`.
    pub fn press(&mut self, at: [f32; 2], now_ns: u64) -> Option<WelcomeEvent> {
        self.pointer(at, now_ns);
        self.pressed = self.hover;
        if self.pressed == Some(Hit::Next) {
            let input = HoldInput::PointerPress { x: at[0], y: at[1] };
            if let Some(event) = self.hold_input(input, now_ns) {
                return Some(event);
            }
        }
        let Some(Hit::Slider(id)) = self.pressed else {
            return None;
        };
        self.grip = self.content.as_ref()?.track(id);
        let to = along(&self.grip?, at[0]);
        Some(WelcomeEvent::Slide {
            id,
            to,
            done: false,
        })
    }

    /// The left button goes up at `at`: what was pressed there is asked for. A button to be
    /// held asks only if it had filled by `now_ns`.
    pub fn release(&mut self, at: [f32; 2], now_ns: u64) -> Option<WelcomeEvent> {
        let pressed = self.pressed.take()?;
        if pressed == Hit::Next && self.held_button().is_some() {
            return self.hold_input(HoldInput::PointerRelease, now_ns);
        }
        let content = self.content.as_ref().filter(|_| self.open)?;
        if let Hit::Slider(id) = pressed {
            let to = along(&self.grip.take()?, at[0]);
            return Some(WelcomeEvent::Slide { id, to, done: true });
        }
        if content.hit(at) != Some(pressed) {
            return None;
        }
        Some(match pressed {
            Hit::Skip if content.frame == Frame::Installer => WelcomeEvent::Aside,
            Hit::Close | Hit::Skip => WelcomeEvent::Close,
            Hit::Back => WelcomeEvent::Back,
            Hit::Next => WelcomeEvent::Next,
            Hit::Step(to) => WelcomeEvent::Step(usize::from(to)),
            Hit::Control(id) => WelcomeEvent::Control(id),
            Hit::Slider(_) => return None,
            Hit::Arrow(id, way) => {
                self.way = f32::from(way);
                WelcomeEvent::Arrow(id, way)
            }
            Hit::Tab(tab) => WelcomeEvent::Tab(usize::from(tab)),
            Hit::Place(place) => WelcomeEvent::Place(usize::from(place)),
            Hit::Feature(i) => WelcomeEvent::Feature(usize::from(i)),
        })
    }

    /// What the draw side shows at `now_ns`. Does not allocate.
    pub fn frame(&self, now_ns: u64, theme: &Theme) -> WelcomeFrame {
        let full = theme.animations == Animations::Full;
        let off = theme.animations == Animations::Off;
        let turn = progress(self.turned_ns, now_ns, Self::length(theme, TURN_MS));
        let at = |motion: &Towards, ms: f32| {
            let length = if full { ns(ms) } else { 0 };
            motion.at(now_ns, length, ease_out_cubic)
        };
        WelcomeFrame {
            openness: self.openness_at(now_ns, theme),
            turn: ease_out_cubic(turn),
            forward: self.forward,
            blocks: std::array::from_fn(|i| {
                if off {
                    return 1.0;
                }
                let wait = if full { ns(STAGGER_MS) * i as u64 } else { 0 };
                let since = self.block_ns[i].saturating_add(wait);
                if now_ns < since {
                    return 0.0;
                }
                ease_out_cubic(progress(since, now_ns, ns(BLOCK_MS)))
            }),
            controls: std::array::from_fn(|i| at(&self.controls[i], CONTROL_MS)),
            rail: self.rail.at(
                now_ns,
                if full { ns(TURN_MS) } else { 0 },
                ease_in_out_cubic,
            ),
            hold: self.hold.map_or(0.0, |hold| hold.progress(now_ns)),
            camera: self.camera.map(|part| {
                let length = if full { ns(CAMERA_MS) } else { 0 };
                part.at(now_ns, length, ease_in_out_cubic)
            }),
            swap: self.swapping(now_ns, theme).map(|swap| {
                let t = progress(swap.since_ns, now_ns, Self::length(theme, SWAP_MS));
                (
                    swap.what,
                    ease_out_cubic(t),
                    if full { swap.way } else { 0.0 },
                )
            }),
            hover: self.hover,
            hovered: self.hovered,
            light: [at(&self.light[0], LIGHT_MS), at(&self.light[1], LIGHT_MS)],
            pressed: self.pressed,
            now_ns,
        }
    }
}

#[cfg(test)]
mod tests;
