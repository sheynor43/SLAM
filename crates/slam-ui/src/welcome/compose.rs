//! Lays a [`Page`] out: the shapes, icons and texts of the window in their places, and what
//! of them takes the pointer. Done once for a page and its values, on the update side.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use slam_render::Color;
use slam_text::{FontRegistry, Icon, NORMAL_WIDTH};

use super::scenes::{ASPECT, Scene};
use super::{
    Action, Badge, Block, Camera, Choice, Fact, Feature, Flag, Frame, Hit, Id, MAX_BLOCKS,
    MAX_CONTROLS, Mark, Page, PathState, Setting, Stage, Swatch, Tone, Value,
};
use crate::menu::Rect;
use crate::menu::view::{Face, Line, Typesetter};
use crate::theme::{Theme, typography};
use crate::widgets::{icon_centring, optical_top};

mod cards;
mod guide;
mod installer;
mod pen;

pub(super) use pen::{Align, Pen};

use pen::CAPS;

/// The window, in the mockup's pixels; the mockup is what a menu scale of 0.8 shows.
const WIDTH: f32 = 1240.0;

const HEIGHT: f32 = 760.0;

/// The room kept around it in a small window.
const AROUND: f32 = 30.0;

const RAIL: f32 = 300.0;
const PAD_X: f32 = 38.0;
const MOCKUP_SCALE: f32 = 0.8;

/// A colour of the theme, picked when drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Ink {
    Text,
    Dim,
    Faint,
    /// On a plate of the primary colour.
    OnPrimary,
    Primary,
    PrimaryLight,
    Good,
    /// A step of the background.
    Bg(usize),
    /// The rail, a step under the panel.
    Rail,
    /// The primary or the good colour as a wash.
    Wash,
    GoodWash,
    QuietWash,
    /// The danger's colour as text on a dark plate, and its washes.
    ErrorText,
    ErrorWash,
    ErrorFaint,
    Warning,
    /// A thin line between rows.
    Line,
    /// Nothing until the pointer is on it.
    Clear,
    /// The sky behind the guide's pictures.
    Sky,
}

/// One thing drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Piece {
    /// A plate; `hit` lights it under the pointer.
    Plate {
        rect: Rect,
        radius: f32,
        ink: Ink,
        hit: Option<Hit>,
    },
    /// The edge and the wash of a choice, as strong as its control.
    Chosen {
        rect: Rect,
        radius: f32,
        control: usize,
    },
    Flag {
        rect: Rect,
        flag: Flag,
    },
    /// A plate in a colour that is not the theme's.
    Paint {
        rect: Rect,
        radius: f32,
        colour: Color,
    },
    /// The dot of a choice.
    Radio {
        rect: Rect,
        control: usize,
    },
    /// The side of the steps: the window's rounded plate up to `width`.
    Rail {
        rect: Rect,
        width: f32,
    },
    /// The rail's plate and the number's square of the step the player is on.
    RailPlate {
        first: Rect,
        pitch: f32,
    },
    RailSquare {
        first: Rect,
        pitch: f32,
    },
    Toggle {
        rect: Rect,
        control: usize,
    },
    Track {
        rect: Rect,
        control: usize,
        hit: Hit,
    },
    /// The plate that slides between `count` tabs.
    TabPlate {
        row: Rect,
        count: usize,
        control: usize,
    },
    /// A picture of the game.
    Picture {
        rect: Rect,
        radius: f32,
        scene: Scene,
    },
    /// The guide's picture, by the camera, its place lit.
    Screen {
        rect: Rect,
        radius: f32,
        scene: Scene,
    },
    /// One of the marks of how far through a screen's places the player is.
    Mark {
        rect: Rect,
        control: usize,
        hit: Hit,
    },
    Icon {
        rect: Rect,
        icon: Icon,
        ink: Ink,
    },
    Cross {
        rect: Rect,
        ink: Ink,
    },
    /// The edge of a plate, `width` pixels.
    Outline {
        rect: Rect,
        radius: f32,
        width: f32,
        ink: Ink,
    },
    /// The fill of a progress bar, as far as its control.
    Fill {
        rect: Rect,
        control: usize,
    },
    /// The fill of the main button's hold.
    Hold {
        rect: Rect,
        radius: f32,
    },
    /// A soft light round a disc (effects on).
    Glow {
        centre: [f32; 2],
        size: f32,
        blur: f32,
    },
    Logo {
        at: [f32; 2],
        size: f32,
    },
    Text {
        line: usize,
        at: [f32; 2],
        ink: Ink,
    },
    /// The frame of the one chosen in a list, which slides between its rows.
    Picked {
        first: Rect,
        pitch: f32,
        radius: f32,
        control: usize,
    },
    /// The option of the stepper `id`: another takes its place with a slide.
    Option {
        id: Id,
        line: usize,
        at: [f32; 2],
    },
}

/// A piece, the block it comes in with (`None`: the window's own, which stays) and how
/// opaque it is: a disabled choice is dimmed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Part {
    pub piece: Piece,
    pub block: Option<u8>,
    pub alpha: f32,
}

/// A page laid out.
pub struct WelcomeContent {
    pub(super) step: usize,
    /// How many steps the rail has.
    pub(super) steps: usize,
    pub(super) frame: Frame,
    pub(super) action: Action,
    /// The whole of the application's window, which it dims.
    pub(super) screen: [f32; 2],
    pub(super) window: Rect,
    /// Pixels per pixel of the mockup.
    pub(super) unit: f32,
    pub(super) parts: Vec<Part>,
    pub(super) lines: Vec<Line>,
    hits: Vec<(Rect, Hit)>,
    controls: Vec<f32>,
    camera: Option<(Scene, Camera)>,
    /// The block that slides when another of a list is chosen (a document's words, a feature's
    /// picture), and which it is, in the list's order.
    words: Option<(u8, usize)>,
    keys: [u64; MAX_BLOCKS],
}

impl std::fmt::Debug for WelcomeContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WelcomeContent")
            .field("step", &self.step)
            .field("window", &self.window)
            .finish_non_exhaustive()
    }
}

impl WelcomeContent {
    /// Lays `page` out for a window of `width` × `height` pixels. Allocates.
    pub fn new(
        page: &Page,
        registry: Arc<FontRegistry>,
        theme: &Theme,
        width: f32,
        height: f32,
    ) -> WelcomeContent {
        let installer = page.frame == Frame::Installer;
        let wanted = theme.scale(height) * typography::units(1.0) / MOCKUP_SCALE;
        // Smaller in a window it does not fit in.
        let unit = if installer {
            (width / installer::WIDTH).min(height / installer::HEIGHT)
        } else {
            wanted
                .min(width / (WIDTH + 2.0 * AROUND))
                .min(height / (HEIGHT + 2.0 * AROUND))
        }
        .max(0.05);
        let [own_width, own_height] = if installer {
            // The rest of a window of another shape is its own too.
            [width / unit, height / unit]
        } else {
            [WIDTH, HEIGHT]
        };
        let origin = [
            (width - own_width * unit) / 2.0,
            (height - own_height * unit) / 2.0,
        ];
        // The installer's window is all there is.
        let window = if installer {
            Rect {
                x: 0.0,
                y: 0.0,
                width,
                height,
            }
        } else {
            Rect {
                x: origin[0],
                y: origin[1],
                width: WIDTH * unit,
                height: HEIGHT * unit,
            }
        };
        let mut pen = Pen {
            set: Typesetter::new(registry, theme.font_weight),
            strong: theme.semibold_weight,
            body: theme.font_weight,
            origin,
            size: [own_width, own_height],
            installer,
            unit,
            parts: Vec::with_capacity(256),
            lines: Vec::with_capacity(96),
            hits: Vec::with_capacity(48),
            controls: Vec::with_capacity(MAX_CONTROLS),
            camera: None,
            words: None,
            block: None,
            alpha: 1.0,
        };
        if installer {
            pen.installer_rail(page, window);
            pen.installer_page(page);
        } else {
            pen.rail(page);
            pen.page(page);
        }
        let mut keys = [0; MAX_BLOCKS];
        for (key, block) in keys.iter_mut().zip(&page.blocks) {
            *key = texts_of(block);
        }
        // The title and the lead come first.
        keys.rotate_right(1);
        let mut hasher = DefaultHasher::new();
        (&page.title, &page.lead).hash(&mut hasher);
        keys[0] = hasher.finish();
        // The guide's words come in by themselves, under its picture that stays.
        if let [Block::Guide { .. }] = page.blocks[..] {
            keys[2] = words_of_guide(&page.blocks[0]);
        }
        // A document's list comes in anew with another document; its words change by a slide.
        if let [Block::Document { tab, sections, .. }] = &page.blocks[..] {
            let mut hasher = DefaultHasher::new();
            (tab, sections).hash(&mut hasher);
            keys[2] = hasher.finish();
        }
        let Pen {
            parts,
            lines,
            hits,
            controls,
            camera,
            words,
            ..
        } = pen;
        WelcomeContent {
            step: page.step,
            steps: page.steps.len(),
            frame: page.frame,
            action: page.action,
            screen: [width, height],
            window,
            unit,
            parts,
            lines,
            hits,
            controls,
            camera,
            words,
            keys,
        }
    }

    pub fn step(&self) -> usize {
        self.step
    }

    /// The window's place, settled.
    pub fn window(&self) -> Rect {
        self.window
    }

    pub(super) fn control(&self, index: usize) -> f32 {
        self.controls.get(index).copied().unwrap_or(0.0)
    }

    /// The stepper that shows another option here than in `before`.
    pub(super) fn stepped_from(&self, before: &WelcomeContent) -> Option<Id> {
        self.options().find_map(|(id, text, _)| {
            let (_, old, _) = before.options().find(|(other, ..)| *other == id)?;
            (old != text).then_some(id)
        })
    }

    /// Which way the list goes from the one chosen in `before`: 1 down, -1 up; `None` when it
    /// is the same one, or the page has no such list.
    pub(super) fn section_from(&self, before: &WelcomeContent) -> Option<f32> {
        let ((_, now), (_, was)) = (self.words?, before.words?);
        (now != was).then_some(if now > was { 1.0 } else { -1.0 })
    }

    /// The block that slides when another of the list is chosen.
    pub(super) fn words_block(&self) -> Option<u8> {
        self.words.map(|(block, _)| block)
    }

    /// Every stepper's option: the text, and where it is.
    pub(super) fn options(&self) -> impl Iterator<Item = (Id, &str, (usize, [f32; 2]))> {
        self.parts.iter().filter_map(|part| match part.piece {
            Piece::Option { id, line, at } => {
                Some((id, self.lines[line].text.as_str(), (line, at)))
            }
            _ => None,
        })
    }

    /// Where the lowest text of the page ends, in window pixels, for tests of what fits.
    pub fn text_bottom(&self) -> f32 {
        let texts = self.parts.iter().filter_map(|part| match part.piece {
            Piece::Text { line, at, .. } if part.block.is_some() => {
                Some(at[1] + self.lines[line].layout.height())
            }
            _ => None,
        });
        texts.fold(0.0, f32::max)
    }

    /// The guide's picture and where on it the camera goes.
    pub(super) fn camera(&self) -> Option<(Scene, Camera)> {
        self.camera
    }

    /// Changes when the texts of block `index` do.
    pub(super) fn block_key(&self, index: usize) -> u64 {
        self.keys.get(index).copied().unwrap_or(0)
    }

    /// What is at `at`; the last laid out is on top.
    pub fn hit(&self, [x, y]: [f32; 2]) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, hit)| *hit)
    }

    /// Where what `hit` names takes the pointer.
    pub(super) fn area_of(&self, hit: Hit) -> Option<Rect> {
        let (rect, _) = self.hits.iter().find(|(_, h)| *h == hit)?;
        Some(*rect)
    }

    /// The middle of what `hit` names, for tests and the first pointer.
    pub fn place_of(&self, hit: Hit) -> Option<[f32; 2]> {
        let (rect, _) = self.hits.iter().find(|(_, h)| *h == hit)?;
        Some(rect.centre())
    }

    /// The track of the slider `id`.
    pub(super) fn track(&self, id: Id) -> Option<Rect> {
        self.parts.iter().find_map(|part| match part.piece {
            Piece::Track { rect, hit, .. } if hit == Hit::Slider(id) => Some(rect),
            _ => None,
        })
    }
}

/// A number that follows the texts of `block`, not its values: what is chosen or moved goes
/// to its place, what is worded anew fades in.
fn texts_of(block: &Block) -> u64 {
    let mut h = DefaultHasher::new();
    let choices = |choices: &[Choice], h: &mut DefaultHasher| {
        for c in choices {
            (&c.title, &c.note, c.enabled).hash(h);
        }
    };
    match block {
        Block::Caption(text, _) => text.hash(&mut h),
        Block::Choices(items) => choices(items, &mut h),
        Block::Swatches(items) => {
            for item in items {
                item.name.hash(&mut h);
            }
        }
        Block::Settings(cards) => {
            for (caption, settings) in cards {
                caption.hash(&mut h);
                for s in settings {
                    (&s.label, &s.note).hash(&mut h);
                }
            }
        }
        Block::Place(_, title, note, _, (_, button)) => (title, note, button).hash(&mut h),
        Block::Import(items, title, facts) => {
            choices(items, &mut h);
            title.hash(&mut h);
            for f in facts {
                (&f.name, &f.value, f.changes).hash(&mut h);
            }
        }
        // The picture stays as the player goes from place to place.
        Block::Guide { tab, tabs, .. } => (tab, tabs).hash(&mut h),
        // The frame stays; what is in it changes by itself.
        Block::Document { tabs, .. } => tabs.hash(&mut h),
        // The list stays; the picture and the words of the one chosen slide in.
        Block::Features(items, _) => {
            for f in items {
                f.title.hash(&mut h);
            }
        }
        Block::Options(items) => choices(items, &mut h),
        Block::Path(path) => (&path.text, path.state, &path.button).hash(&mut h),
        Block::Status(status) => {
            status.text.hash(&mut h);
            if let Badge::Good(text) | Badge::Quiet(text) | Badge::New(text) = &status.badge {
                text.hash(&mut h);
            }
        }
        Block::Message { tone, title, note } => (tone, title, note).hash(&mut h),
        Block::Button(_, text) | Block::Note(text) => text.hash(&mut h),
        // The card stays as the work goes on.
        Block::Progress(progress) => {
            for (_, name) in &progress.stages {
                name.hash(&mut h);
            }
        }
        Block::Finale { title, lines } => (title, lines).hash(&mut h),
    }
    h.finish()
}

/// As [`texts_of`], of what the guide tells about its place.
fn words_of_guide(block: &Block) -> u64 {
    let mut h = DefaultHasher::new();
    if let Block::Guide {
        title, note, how, ..
    } = block
    {
        (title, note, how).hash(&mut h);
    }
    h.finish()
}
