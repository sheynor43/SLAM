//! Lays a [`Page`] out: the shapes, icons and texts of the window in their places, and what
//! of them takes the pointer. Done once for a page and its values, on the update side.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use slam_render::Color;
use slam_text::{FontRegistry, Icon, NORMAL_WIDTH};

use super::scenes::{ASPECT, Scene};
use super::{
    Badge, Block, Camera, Choice, Fact, Feature, Hit, Id, MAX_BLOCKS, MAX_CONTROLS, Mark, Page,
    STEPS, Setting, Swatch, Value,
};
use crate::menu::Rect;
use crate::menu::view::{Face, Line, Typesetter};
use crate::theme::{Theme, typography};
use crate::widgets::{icon_centring, optical_top};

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

/// The weight of capitals: captions, badges, numbers.
const CAPS: u16 = 700;
/// The steps a text is made smaller by to fit.
const FIT_STEPS: [f32; 4] = [1.0, 0.92, 0.85, 0.78];

/// The width of the guide's picture; what it shows is told beside it.
const GUIDE_PICTURE: f32 = 592.0;
/// How much wider than its place the part of the picture that shows is, and the least of the
/// picture that does: closer, it would be blurred.
const GUIDE_AROUND: f32 = 1.7;
const GUIDE_CLOSEST: f32 = 0.35;

/// The colour schemes in a row.
const SWATCHES: usize = 7;

/// How far a slider's track takes the pointer above and below, in the mockup's pixels.
const TRACK_REACH: f32 = 14.0;

impl WelcomeContent {
    /// Lays `page` out for a window of `width` × `height` pixels. Allocates.
    pub fn new(
        page: &Page,
        registry: Arc<FontRegistry>,
        theme: &Theme,
        width: f32,
        height: f32,
    ) -> WelcomeContent {
        let wanted = theme.scale(height) * typography::units(1.0) / MOCKUP_SCALE;
        // Smaller in a window it does not fit in.
        let unit = wanted
            .min(width / (WIDTH + 2.0 * AROUND))
            .min(height / (HEIGHT + 2.0 * AROUND))
            .max(0.05);
        let window = Rect {
            x: (width - WIDTH * unit) / 2.0,
            y: (height - HEIGHT * unit) / 2.0,
            width: WIDTH * unit,
            height: HEIGHT * unit,
        };
        let mut pen = Pen {
            set: Typesetter::new(registry, theme.font_weight),
            strong: theme.semibold_weight,
            body: theme.font_weight,
            origin: [window.x, window.y],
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
        pen.rail(page);
        pen.page(page);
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

/// Where the camera goes to show `place`, which is left with some room around it.
fn camera_to(place: [f32; 4]) -> Camera {
    let [x, y, w, h] = place;
    let size = (w.max(h) * GUIDE_AROUND).clamp(GUIDE_CLOSEST, 1.0);
    let from = |start: f32, long: f32| (start + (long - size) / 2.0).clamp(0.0, 1.0 - size);
    [from(x, w), from(y, h), size, x, y, w, h]
}

/// Lays pieces out one after another. Places and sizes are the mockup's pixels from the
/// window's corner.
pub(super) struct Pen {
    set: Typesetter,
    strong: u16,
    body: u16,
    origin: [f32; 2],
    pub(super) unit: f32,
    parts: Vec<Part>,
    lines: Vec<Line>,
    hits: Vec<(Rect, Hit)>,
    controls: Vec<f32>,
    camera: Option<(Scene, Camera)>,
    words: Option<(u8, usize)>,
    block: Option<u8>,
    alpha: f32,
}

/// Where a text stands on its line.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Align {
    Left,
    Middle,
}

impl Pen {
    pub(super) fn put(&mut self, piece: Piece) {
        self.parts.push(Part {
            piece,
            block: self.block,
            alpha: self.alpha,
        });
    }

    pub(super) fn rect(&self, [x, y, w, h]: [f32; 4]) -> Rect {
        let u = self.unit;
        Rect {
            x: self.origin[0] + x * u,
            y: self.origin[1] + y * u,
            width: w * u,
            height: h * u,
        }
    }

    pub(super) fn plate(&mut self, area: [f32; 4], radius: f32, ink: Ink, hit: Option<Hit>) {
        let rect = self.rect(area);
        let radius = radius * self.unit;
        self.put(Piece::Plate {
            rect,
            radius,
            ink,
            hit,
        });
        if let Some(hit) = hit {
            self.hits.push((rect, hit));
        }
    }

    fn control(&mut self, value: f32) -> usize {
        self.controls.push(value);
        debug_assert!(self.controls.len() <= MAX_CONTROLS);
        // Beyond the most it has no motion; the last one's is shared.
        self.controls.len().min(MAX_CONTROLS) - 1
    }

    /// Lays `text` out in `room` and returns its line and height, in the mockup's pixels.
    fn measure(&mut self, text: &str, size: f32, weight: u16, room: f32) -> (usize, f32) {
        let mut line = Line::new(text);
        let face = Face {
            size: size * self.unit,
            weight,
            width: NORMAL_WIDTH,
        };
        self.set.lay_out_wrapped(&mut line, face, room * self.unit);
        let height = line.layout.height() / self.unit;
        self.lines.push(line);
        (self.lines.len() - 1, height)
    }

    /// Writes `text` with its top at `y`, wrapped to `room`; returns the height it takes.
    pub(super) fn paragraph(
        &mut self,
        text: &str,
        (size, weight): (f32, u16),
        [x, y]: [f32; 2],
        room: f32,
        ink: Ink,
    ) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let (line, height) = self.measure(text, size, weight, room);
        let rect = self.rect([x, y, 0.0, 0.0]);
        self.put(Piece::Text {
            line,
            at: [rect.x, rect.y],
            ink,
        });
        height
    }

    /// Writes one line of `text` with its capitals centred on `centre`, at `x` by `align`;
    /// returns its width.
    pub(super) fn label(
        &mut self,
        text: &str,
        (size, weight): (f32, u16),
        [x, centre]: [f32; 2],
        align: Align,
        ink: Ink,
    ) -> f32 {
        let (line, _) = self.measure(text, size, weight, 10_000.0);
        let layout = &self.lines[line].layout;
        let width = layout.width();
        let rect = self.rect([x, centre, 0.0, 0.0]);
        let left = match align {
            Align::Left => rect.x,
            Align::Middle => rect.x - width / 2.0,
        };
        let at = [left, optical_top(layout, rect.y)];
        self.put(Piece::Text { line, at, ink });
        width / self.unit
    }

    fn width_of(&mut self, text: &str, size: f32, weight: u16) -> f32 {
        let (line, _) = self.measure(text, size, weight, 10_000.0);
        let width = self.lines[line].layout.width() / self.unit;
        self.lines.pop();
        width
    }

    fn icon(&mut self, icon: Icon, centre: [f32; 2], side: f32, ink: Ink) {
        let [dx, dy] = icon_centring(icon);
        let (x, y) = (centre[0] + (dx - 0.5) * side, centre[1] + (dy - 0.5) * side);
        let rect = self.rect([x, y, side, side]);
        self.put(Piece::Icon { rect, icon, ink });
    }

    /// A key's cap with its left edge at `x`; returns its width.
    fn cap(&mut self, text: &str, [x, centre]: [f32; 2], height: f32) -> f32 {
        let size = height * 0.52;
        let width = (self.width_of(text, size, self.strong) + height * 0.6).max(height);
        self.plate(
            [x, centre - height / 2.0, width, height],
            height * 0.25,
            Ink::Bg(3),
            None,
        );
        let strong = self.strong;
        self.label(
            text,
            (size, strong),
            [x + width / 2.0, centre],
            Align::Middle,
            Ink::Text,
        );
        width
    }

    /// A button with its left or right edge at `x`; returns its width.
    fn button(
        &mut self,
        text: &str,
        [x, y]: [f32; 2],
        height: f32,
        right: bool,
        primary: bool,
        hit: Hit,
    ) -> f32 {
        let strong = self.strong;
        let width = self.width_of(text, 15.5, strong) + 44.0;
        let left = if right { x - width } else { x };
        let (fill, ink) = if primary {
            (Ink::Primary, Ink::OnPrimary)
        } else {
            (Ink::Bg(2), Ink::Text)
        };
        self.plate([left, y, width, height], 10.0, fill, Some(hit));
        self.label(
            text,
            (15.5, strong),
            [left + width / 2.0, y + height / 2.0],
            Align::Middle,
            ink,
        );
        width
    }

    /// A badge with its right edge at `x`; returns its width.
    fn badge(&mut self, badge: &Badge, [x, centre]: [f32; 2]) -> f32 {
        let (text, wash, ink) = match badge {
            Badge::None => return 0.0,
            Badge::Good(text) => (text, Ink::GoodWash, Ink::Good),
            Badge::Quiet(text) => (text, Ink::QuietWash, Ink::Dim),
        };
        let text = text.to_uppercase();
        let width = self.width_of(&text, 11.0, CAPS) + 16.0;
        self.plate([x - width, centre - 10.0, width, 20.0], 6.0, wash, None);
        self.label(
            &text,
            (11.0, CAPS),
            [x - width / 2.0, centre],
            Align::Middle,
            ink,
        );
        width
    }

    fn rail(&mut self, page: &Page) {
        let (strong, body) = (self.strong, self.body);
        self.plate([0.0, 0.0, WIDTH, HEIGHT], 18.0, Ink::Bg(0), None);
        let rect = self.rect([0.0, 0.0, WIDTH, HEIGHT]);
        self.put(Piece::Rail {
            rect,
            width: RAIL * self.unit,
        });
        let logo = self.rect([59.0, 59.0, 0.0, 0.0]);
        self.put(Piece::Logo {
            at: [logo.x, logo.y],
            size: 58.0 * self.unit,
        });
        self.label("SLAM", (22.0, CAPS), [102.0, 50.0], Align::Left, Ink::Text);
        self.paragraph(&page.subtitle, (13.0, body), [102.0, 65.0], 180.0, Ink::Dim);
        let (top, pitch) = (118.0, 56.0);
        let row = [20.0, top, 260.0, 52.0];
        let first = self.rect(row);
        self.put(Piece::RailPlate {
            first,
            pitch: pitch * self.unit,
        });
        for i in 0..STEPS {
            let y = top + i as f32 * pitch;
            let hit = Some(Hit::Step(i as u8));
            self.plate([20.0, y, 260.0, 52.0], 10.0, Ink::Clear, hit);
            self.plate(
                [34.0, y + 11.0, 30.0, 30.0],
                9.0,
                if i < page.step { Ink::Wash } else { Ink::Bg(2) },
                None,
            );
        }
        let square = self.rect([34.0, top + 11.0, 30.0, 30.0]);
        self.put(Piece::RailSquare {
            first: square,
            pitch: pitch * self.unit,
        });
        for (i, name) in page.steps.iter().enumerate() {
            let centre = top + i as f32 * pitch + 26.0;
            if i < page.step {
                self.icon(Icon::Check, [49.0, centre], 16.0, Ink::PrimaryLight);
            } else {
                let ink = if i == page.step {
                    Ink::OnPrimary
                } else {
                    Ink::Dim
                };
                let number = (i + 1).to_string();
                self.label(&number, (14.0, CAPS), [49.0, centre], Align::Middle, ink);
            }
            let (weight, ink) = match i.cmp(&page.step) {
                std::cmp::Ordering::Equal => (strong, Ink::Text),
                std::cmp::Ordering::Less => (body, Ink::Text),
                std::cmp::Ordering::Greater => (body, Ink::Dim),
            };
            self.label(name, (15.5, weight), [78.0, centre], Align::Left, ink);
        }
        let (line, height) = self.measure(&page.again, 13.5, body, 240.0);
        let at = self.rect([30.0, HEIGHT - 30.0 - height, 0.0, 0.0]);
        self.put(Piece::Text {
            line,
            at: [at.x, at.y],
            ink: Ink::Dim,
        });
    }

    fn page(&mut self, page: &Page) {
        let strong = self.strong;
        let body = self.body;
        let left = RAIL + PAD_X;
        let right = WIDTH - PAD_X;
        // The way out, at any time.
        self.plate(
            [WIDTH - 64.0, 26.0, 38.0, 38.0],
            10.0,
            Ink::Bg(2),
            Some(Hit::Close),
        );
        self.cap("Esc", [WIDTH - 107.0, 45.0], 24.0);
        let cross = self.rect([WIDTH - 51.0, 39.0, 12.0, 12.0]);
        self.put(Piece::Cross {
            rect: cross,
            ink: Ink::Text,
        });
        let bottom = HEIGHT - 26.0 - 44.0;
        let skip = self.width_of(&page.skip, 15.5, strong);
        let area = [left - 14.0, bottom, skip + 28.0, 44.0];
        self.plate(area, 10.0, Ink::Clear, Some(Hit::Skip));
        self.label(
            &page.skip,
            (15.5, strong),
            [left, bottom + 22.0],
            Align::Left,
            Ink::Dim,
        );
        let next = self.button(&page.next, [right, bottom], 44.0, true, true, Hit::Next);
        if page.step > 0 {
            let x = right - next - 12.0;
            self.button(&page.back, [x, bottom], 44.0, true, false, Hit::Back);
        }

        self.block = Some(0);
        let room = right - left - 120.0;
        let mut y = 30.0;
        y += self.paragraph(&page.title, (34.0, strong), [left, y], room, Ink::Text);
        y += 4.0;
        y += self.paragraph(&page.lead, (15.0, body), [left, y], right - left, Ink::Dim);
        y += 20.0;
        for (i, block) in page.blocks.iter().enumerate() {
            self.block = Some((i + 1).min(MAX_BLOCKS - 1) as u8);
            y += self.block(block, [left, y], right - left, bottom - 18.0);
        }
        self.block = None;
    }

    /// Lays `block` out at `at` in `room`; returns the height it takes with its gap.
    fn block(&mut self, block: &Block, [x, y]: [f32; 2], room: f32, bottom: f32) -> f32 {
        match block {
            Block::Caption(text, badge) => {
                let width = self.caption(text, [x, y + 9.0]);
                if *badge != Badge::None {
                    let own = self.badge_width(badge);
                    self.badge(badge, [x + width + 12.0 + own, y + 9.0]);
                }
                28.0
            }
            Block::Choices(items) => {
                let gap = 12.0;
                let count = items.len().max(1) as f32;
                let width = (room - gap * (count - 1.0)) / count;
                let height = items
                    .iter()
                    .map(|item| self.choice_height(item, width))
                    .fold(0.0, f32::max);
                for (i, item) in items.iter().enumerate() {
                    let left = x + i as f32 * (width + gap);
                    self.choice(item, [left, y, width, height]);
                }
                height + 24.0
            }
            Block::Swatches(items) => self.swatches(items, [x, y], room),
            Block::Settings(cards) => {
                let gap = 14.0;
                let count = cards.len().max(1) as f32;
                let width = (room - gap * (count - 1.0)) / count;
                // The plates go under what is on them, as tall as the tallest.
                let plates = self.parts.len();
                let height = cards
                    .iter()
                    .enumerate()
                    .map(|(i, (caption, settings))| {
                        let left = x + i as f32 * (width + gap);
                        self.settings(caption, settings, [left, y], width)
                    })
                    .fold(0.0, f32::max);
                for i in 0..cards.len() {
                    let left = x + i as f32 * (width + gap);
                    let rect = self.rect([left, y, width, height]);
                    let part = Part {
                        piece: Piece::Plate {
                            rect,
                            radius: 12.0 * self.unit,
                            ink: Ink::Bg(1),
                            hit: None,
                        },
                        block: self.block,
                        alpha: 1.0,
                    };
                    self.parts.insert(plates, part);
                }
                height + 14.0
            }
            Block::Place(icon, title, note, badge, (id, button)) => {
                let height = 70.0;
                self.plate([x, y, room, height], 12.0, Ink::Bg(1), None);
                self.icon(*icon, [x + 28.0, y + height / 2.0], 20.0, Ink::Text);
                let right = x + room - 18.0;
                let hit = Hit::Control(*id);
                let button = self.button(button, [right, y + 16.0], 38.0, true, false, hit);
                let badge = self.badge(badge, [right - button - 14.0, y + height / 2.0]);
                let texts = room - 52.0 - 18.0 - button - badge - 42.0;
                self.two_lines(title, note, [x + 52.0, y + height / 2.0], texts);
                height + 24.0
            }
            Block::Import(items, title, facts) => self.import(items, title, facts, [x, y], room),
            Block::Guide { .. } => self.guide(block, [x, y], room, bottom),
            Block::Document { .. } => self.document(block, [x, y], room, bottom),
            Block::Features(items, chosen) => self.features(items, *chosen, [x, y], room, bottom),
        }
    }

    /// The schemes, [`SWATCHES`] in a row; returns the height they take with their gap.
    fn swatches(&mut self, items: &[Swatch], [x, y]: [f32; 2], room: f32) -> f32 {
        let gap = 10.0;
        let (width, height) = (
            (room - gap * (SWATCHES as f32 - 1.0)) / SWATCHES as f32,
            70.0,
        );
        let strong = self.strong;
        for (i, item) in items.iter().enumerate() {
            let left = x + (i % SWATCHES) as f32 * (width + gap);
            let top = y + (i / SWATCHES) as f32 * (height + gap);
            let area = [left, top, width, height];
            self.plate(area, 10.0, Ink::Bg(1), Some(Hit::Control(item.id)));
            let [back, colours @ ..] = item.colours;
            let paint = |pen: &mut Pen, area: [f32; 4], radius: f32, colour| {
                let rect = pen.rect(area);
                let radius = radius * pen.unit;
                pen.put(Piece::Paint {
                    rect,
                    radius,
                    colour,
                });
            };
            paint(self, [left + 8.0, top + 8.0, width - 16.0, 30.0], 7.0, back);
            for (j, colour) in colours.into_iter().enumerate() {
                let centre = left + width / 2.0 + (j as f32 - 1.0) * 24.0;
                paint(self, [centre - 8.0, top + 15.0, 16.0, 16.0], 8.0, colour);
            }
            let control = self.control(f32::from(u8::from(item.selected)));
            let rect = self.rect(area);
            self.put(Piece::Chosen {
                rect,
                radius: 10.0 * self.unit,
                control,
            });
            let ink = if item.selected { Ink::Text } else { Ink::Dim };
            let at = [left + width / 2.0, top + 53.0];
            self.label(&item.name, (13.0, strong), at, Align::Middle, ink);
        }
        let rows = items.len().div_ceil(SWATCHES) as f32;
        rows * (height + gap) - gap + 24.0
    }

    /// `scene`'s picture, whole, in `area`.
    fn picture(&mut self, scene: Scene, area: [f32; 4]) {
        // Until it is loaded.
        self.plate(area, 12.0, Ink::Sky, None);
        let rect = self.rect(area);
        self.put(Piece::Picture {
            rect,
            radius: 12.0 * self.unit,
            scene,
        });
    }

    fn caption(&mut self, text: &str, [x, centre]: [f32; 2]) -> f32 {
        let text = text.to_uppercase();
        let size = 12.0;
        let (line, _) = self.measure(&text, size, CAPS, 10_000.0);
        let tracking = 1.3 * self.unit;
        self.lines[line].layout.track_heading(&text, tracking);
        let layout = &self.lines[line].layout;
        let width = layout.width() / self.unit;
        let rect = self.rect([x, centre, 0.0, 0.0]);
        let at = [rect.x, optical_top(layout, rect.y)];
        self.put(Piece::Text {
            line,
            at,
            ink: Ink::Dim,
        });
        width
    }

    fn badge_width(&mut self, badge: &Badge) -> f32 {
        match badge {
            Badge::None => 0.0,
            Badge::Good(text) | Badge::Quiet(text) => {
                self.width_of(&text.to_uppercase(), 11.0, CAPS) + 16.0
            }
        }
    }

    /// The title over the note, the two centred on `centre`; returns their height.
    fn two_lines(&mut self, title: &str, note: &str, [x, centre]: [f32; 2], room: f32) -> f32 {
        let (strong, body) = (self.strong, self.body);
        let (first, title_height) = self.measure(title, 16.0, strong, room);
        let (second, note_height) = if note.is_empty() {
            (None, 0.0)
        } else {
            let (line, height) = self.measure(note, 13.5, body, room);
            (Some(line), height + 1.0)
        };
        let height = title_height + note_height;
        let rect = self.rect([x, centre - height / 2.0, 0.0, 0.0]);
        self.put(Piece::Text {
            line: first,
            at: [rect.x, rect.y],
            ink: Ink::Text,
        });
        if let Some(line) = second {
            let y = rect.y + (title_height + 1.0) * self.unit;
            self.put(Piece::Text {
                line,
                at: [rect.x, y],
                ink: Ink::Dim,
            });
        }
        height
    }

    /// The room a choice of `width` has for its texts, left of its badge.
    fn choice_room(&mut self, item: &Choice, width: f32) -> (f32, f32) {
        let mark = if item.mark == Mark::None { 0.0 } else { 58.0 };
        let left =
            18.0 + if item.enabled || mark == 0.0 {
                38.0
            } else {
                0.0
            } + mark;
        let badge = self.badge_width(&item.badge);
        let badge = if badge > 0.0 { badge + 14.0 } else { 0.0 };
        (left, (width - left - badge - 18.0).max(40.0))
    }

    fn choice_height(&mut self, item: &Choice, width: f32) -> f32 {
        let (_, room) = self.choice_room(item, width);
        let before = self.lines.len();
        let (strong, body) = (self.strong, self.body);
        let (_, title) = self.measure(&item.title, 16.0, strong, room);
        let note = if item.note.is_empty() {
            0.0
        } else {
            self.measure(&item.note, 13.5, body, room).1 + 1.0
        };
        self.lines.truncate(before);
        (title + note + 28.0).max(74.0)
    }

    fn choice(&mut self, item: &Choice, [x, y, w, h]: [f32; 4]) {
        let was = self.alpha;
        if !item.enabled {
            self.alpha = 0.45;
        }
        let hit = item.enabled.then_some(Hit::Control(item.id));
        self.plate([x, y, w, h], 12.0, Ink::Bg(1), hit);
        let control = self.control(f32::from(u8::from(item.selected)));
        let rect = self.rect([x, y, w, h]);
        self.put(Piece::Chosen {
            rect,
            radius: 12.0 * self.unit,
            control,
        });
        let centre = y + h / 2.0;
        let mut left = x + 18.0;
        if item.enabled || item.mark == Mark::None {
            let rect = self.rect([left, centre - 11.0, 22.0, 22.0]);
            self.put(Piece::Radio { rect, control });
            left += 38.0;
        }
        if item.mark != Mark::None {
            self.plate([left, centre - 21.0, 42.0, 42.0], 11.0, Ink::Bg(2), None);
            let at = [left + 21.0, centre];
            match &item.mark {
                Mark::Icon(icon) => self.icon(*icon, at, 20.0, Ink::Text),
                Mark::Text(text) => {
                    self.label(text, (16.0, CAPS), at, Align::Middle, Ink::Text);
                }
                Mark::None => {}
            }
        }
        self.badge(&item.badge, [x + w - 18.0, centre]);
        let (left, room) = self.choice_room(item, w);
        self.two_lines(&item.title, &item.note, [x + left, centre], room);
        self.alpha = was;
    }

    /// A card's caption and settings; returns the card's height.
    fn settings(
        &mut self,
        caption: &str,
        settings: &[Setting],
        [x, top]: [f32; 2],
        width: f32,
    ) -> f32 {
        let body = self.body;
        let strong = self.strong;
        let (left, right) = (x + 18.0, x + width - 18.0);
        let mut y = top + 14.0;
        if !caption.is_empty() {
            self.caption(caption, [left, y + 9.0]);
            y += 26.0;
        }
        for setting in settings {
            match &setting.value {
                Value::Slider(at, text) => {
                    let label = self.width_of(&setting.label, 15.5, body);
                    self.label(
                        &setting.label,
                        (15.5, body),
                        [left, y + 11.0],
                        Align::Left,
                        Ink::Text,
                    );
                    let room = right - left - label - 14.0;
                    let noted = if setting.note.is_empty() {
                        0.0
                    } else if self.width_of(&setting.note, 13.5, body) <= room {
                        let at = [left + label + 14.0, y + 11.0];
                        self.label(&setting.note, (13.5, body), at, Align::Left, Ink::Dim);
                        0.0
                    } else {
                        let at = [left, y + 22.0];
                        self.paragraph(&setting.note, (13.5, body), at, right - left, Ink::Dim)
                    };
                    let centre = y + 38.0 + noted;
                    let control = self.control(*at);
                    let rect = self.rect([left, centre - 3.0, right - left - 72.0, 6.0]);
                    let hit = Hit::Slider(setting.id);
                    self.put(Piece::Track { rect, control, hit });
                    let reach = TRACK_REACH * self.unit;
                    let wide = Rect {
                        x: rect.x - reach,
                        y: rect.y - reach,
                        width: rect.width + 2.0 * reach,
                        height: rect.height + 2.0 * reach,
                    };
                    self.hits.push((wide, hit));
                    self.plate(
                        [right - 58.0, centre - 14.0, 58.0, 28.0],
                        7.0,
                        Ink::Bg(2),
                        None,
                    );
                    let at = [right - 29.0, centre];
                    self.label(text, (14.0, strong), at, Align::Middle, Ink::Text);
                    y += 60.0 + noted;
                }
                Value::Toggle(on) => {
                    let room = right - left - 64.0;
                    let before = self.lines.len();
                    let (_, a) = self.measure(&setting.label, 15.5, body, room);
                    let b = if setting.note.is_empty() {
                        0.0
                    } else {
                        self.measure(&setting.note, 13.5, body, room).1
                    };
                    self.lines.truncate(before);
                    let height = (a + b + 14.0).max(40.0);
                    let row = [x, y, width, height];
                    self.plate(row, 0.0, Ink::Clear, Some(Hit::Control(setting.id)));
                    let first = y + (height - a - b) / 2.0;
                    self.paragraph(&setting.label, (15.5, body), [left, first], room, Ink::Text);
                    self.paragraph(
                        &setting.note,
                        (13.5, body),
                        [left, first + a],
                        room,
                        Ink::Dim,
                    );
                    let control = self.control(f32::from(u8::from(*on)));
                    let rect = self.rect([right - 46.0, y + height / 2.0 - 13.0, 46.0, 26.0]);
                    self.put(Piece::Toggle { rect, control });
                    y += height + 4.0;
                }
                Value::Stepper(text) => {
                    self.label(
                        &setting.label,
                        (15.5, body),
                        [left, y + 11.0],
                        Align::Left,
                        Ink::Text,
                    );
                    let row = y + 26.0;
                    self.plate([left, row, right - left, 40.0], 9.0, Ink::Bg(2), None);
                    for (way, icon, at) in [
                        (-1, Icon::ChevronLeft, left),
                        (1, Icon::ChevronRight, right - 40.0),
                    ] {
                        let hit = Some(Hit::Arrow(setting.id, way));
                        self.plate([at, row, 40.0, 40.0], 9.0, Ink::Bg(2), hit);
                        self.icon(icon, [at + 20.0, row + 20.0], 18.0, Ink::Dim);
                    }
                    let room = right - left - 88.0;
                    let (line, height) = self.fitted(text, 15.0, body, room);
                    let wide = self.lines[line].layout.width() / self.unit;
                    let at = self.rect([
                        (left + right - wide) / 2.0,
                        row + 20.0 - height / 2.0,
                        0.0,
                        0.0,
                    ]);
                    self.put(Piece::Option {
                        id: setting.id,
                        line,
                        at: [at.x, at.y],
                    });
                    y += 78.0;
                    if !setting.note.is_empty() {
                        let at = [left, y - 8.0];
                        y +=
                            self.paragraph(&setting.note, (13.5, body), at, right - left, Ink::Dim);
                    }
                }
                Value::Keys(keys, waiting) => {
                    let mut end = right;
                    for (id, key) in keys.iter().rev() {
                        let cap = (self.width_of(key, 13.5, strong) + 20.0).max(38.0);
                        let ink = if *waiting == Some(*id) {
                            Ink::Primary
                        } else {
                            Ink::Bg(2)
                        };
                        let area = [end - cap, y + 4.0, cap, 32.0];
                        self.plate(area, 7.0, ink, Some(Hit::Control(*id)));
                        let on = if *waiting == Some(*id) {
                            Ink::OnPrimary
                        } else {
                            Ink::Text
                        };
                        let at = [end - cap / 2.0, y + 20.0];
                        self.label(key, (13.5, strong), at, Align::Middle, on);
                        end -= cap + 8.0;
                    }
                    self.two_lines_small(setting, [left, y + 20.0], end - left - 8.0);
                    y += 44.0;
                }
            }
        }
        y + 10.0 - top
    }

    /// A setting's label over its note, centred on `centre`.
    fn two_lines_small(&mut self, setting: &Setting, [x, centre]: [f32; 2], room: f32) {
        let body = self.body;
        let (first, a) = self.measure(&setting.label, 15.5, body, room);
        let (second, b) = if setting.note.is_empty() {
            (None, 0.0)
        } else {
            let (line, height) = self.measure(&setting.note, 13.5, body, room);
            (Some(line), height)
        };
        let rect = self.rect([x, centre - (a + b) / 2.0, 0.0, 0.0]);
        self.put(Piece::Text {
            line: first,
            at: [rect.x, rect.y],
            ink: Ink::Text,
        });
        if let Some(line) = second {
            self.put(Piece::Text {
                line,
                at: [rect.x, rect.y + a * self.unit],
                ink: Ink::Dim,
            });
        }
    }

    /// `text` in `room` on two lines at most, a step smaller each time it needs more.
    fn fitted(&mut self, text: &str, size: f32, weight: u16, room: f32) -> (usize, f32) {
        for step in FIT_STEPS {
            let (line, height) = self.measure(text, size * step, weight, room);
            if self.lines[line].layout.lines().len() <= 2 {
                return (line, height);
            }
            self.lines.pop();
        }
        self.measure(text, size * 0.7, weight, room)
    }

    fn import(
        &mut self,
        items: &[Choice],
        title: &str,
        facts: &[Fact],
        [x, y]: [f32; 2],
        room: f32,
    ) -> f32 {
        let body = self.body;
        let card = 372.0;
        let width = room - card - 18.0;
        let mut left_height = 0.0;
        for item in items {
            let height = self.choice_height(item, width);
            self.choice(item, [x, y + left_height, width, height]);
            left_height += height + 10.0;
        }
        left_height -= 10.0;
        let row = 28.0;
        let right_height = 44.0 + facts.len() as f32 * row + 8.0;
        let height = f32::max(left_height, right_height);
        let at = x + width + 18.0;
        self.plate([at, y, card, height], 12.0, Ink::Bg(1), None);
        self.caption(title, [at + 18.0, y + 24.0]);
        for (i, fact) in facts.iter().enumerate() {
            let centre = y + 54.0 + i as f32 * row;
            let ink = if fact.changes { Ink::Text } else { Ink::Dim };
            if fact.changes {
                self.icon(Icon::Check, [at + 26.0, centre], 15.0, Ink::Good);
            } else {
                self.label(
                    "–",
                    (14.5, body),
                    [at + 26.0, centre],
                    Align::Middle,
                    Ink::Faint,
                );
            }
            let name = self.label(
                &fact.name,
                (14.5, body),
                [at + 44.0, centre],
                Align::Left,
                ink,
            );
            let space = card - 44.0 - name - 32.0;
            let (line, height) = self.fitted(&fact.value, 13.5, body, space);
            let wide = self.lines[line].layout.width();
            let rect = self.rect([at + card - 18.0, centre - height / 2.0, 0.0, 0.0]);
            self.put(Piece::Text {
                line,
                at: [rect.x - wide, rect.y],
                ink: Ink::Dim,
            });
        }
        height + 14.0
    }

    fn tabs(&mut self, tabs: &[String], tab: usize, [x, y]: [f32; 2]) {
        let strong = self.strong;
        let widest = tabs
            .iter()
            .map(|text| self.width_of(text, 14.0, strong))
            .fold(0.0, f32::max);
        let width = widest + 30.0;
        let count = tabs.len();
        let row = [x, y, width * count as f32, 38.0];
        self.plate(row, 9.0, Ink::Bg(2), None);
        let control = self.control(tab as f32);
        let rect = self.rect(row);
        self.put(Piece::TabPlate {
            row: rect,
            count,
            control,
        });
        for (i, text) in tabs.iter().enumerate() {
            let area = [x + i as f32 * width, y, width, 38.0];
            self.plate(area, 9.0, Ink::Clear, Some(Hit::Tab(i as u8)));
            let ink = if i == tab { Ink::Text } else { Ink::Dim };
            let at = [x + (i as f32 + 0.5) * width, y + 19.0];
            self.label(text, (14.0, strong), at, Align::Middle, ink);
        }
    }

    /// A document: its sections in a column, the text of the one shown beside them.
    fn document(&mut self, block: &Block, [x, y]: [f32; 2], room: f32, bottom: f32) -> f32 {
        let Block::Document {
            tabs,
            tab,
            sections,
            section,
            text,
            open: (id, open),
        } = block
        else {
            return 0.0;
        };
        let (strong, body) = (self.strong, self.body);
        self.tabs(tabs, *tab, [x, y]);
        self.button(open, [x + room, y], 38.0, true, false, Hit::Control(*id));
        let top = y + 52.0;
        let (column, gap, row) = (244.0, 14.0, 44.0);
        let left = x + column + gap;
        let wide = room - column - gap;
        self.plate([left, top, wide, bottom - top], 12.0, Ink::Bg(1), None);
        let first = self.rect([x, top, column, row - 4.0]);
        let control = self.control(*section as f32);
        self.put(Piece::Picked {
            first,
            pitch: row * self.unit,
            radius: 9.0 * self.unit,
            control,
        });
        self.block = self.block.map(|block| block + 1);
        for (i, name) in sections.iter().enumerate() {
            let at = top + i as f32 * row;
            let area = [x, at, column, row - 4.0];
            self.plate(area, 9.0, Ink::Clear, Some(Hit::Place(i as u8)));
            let ink = if i == *section { Ink::Text } else { Ink::Dim };
            let (line, tall) = self.fitted(name, 14.5, strong, column - 28.0);
            let rect = self.rect([x + 14.0, at + (row - 4.0 - tall) / 2.0, 0.0, 0.0]);
            self.put(Piece::Text {
                line,
                at: [rect.x, rect.y],
                ink,
            });
        }
        self.block = self.block.map(|block| block + 1);
        // The other document comes after all of this one.
        self.words = self.block.map(|block| (block, tab * 1000 + section));
        let (inner, words) = (left + 22.0, wide - 44.0);
        let mut line = top + 18.0;
        if let Some(name) = sections.get(*section) {
            line += self.paragraph(name, (20.0, strong), [inner, line], words, Ink::Text) + 10.0;
        }
        for (item, text) in text {
            let indent = if *item { 18.0 } else { 0.0 };
            let at = [inner + indent, line];
            let tall = self.paragraph(text, (14.5, body), at, words - indent, Ink::Text);
            if *item {
                // Beside the item's first line.
                self.plate(
                    [inner + 3.0, line + 7.5, 5.0, 5.0],
                    2.5,
                    Ink::PrimaryLight,
                    None,
                );
            }
            line += tall + if *item { 7.0 } else { 11.0 };
        }
        bottom - y
    }

    /// The guide: the picture, beside it what the place on it is and the key that does it,
    /// and under both what to do, one card after another.
    fn guide(&mut self, block: &Block, [x, y]: [f32; 2], room: f32, bottom: f32) -> f32 {
        let Block::Guide {
            tabs,
            tab,
            scene,
            place,
            title,
            note,
            how,
            key,
        } = block
        else {
            return 0.0;
        };
        let (strong, body) = (self.strong, self.body);
        self.tabs(tabs, *tab, [x, y]);
        let (gap, top) = (14.0, y + 52.0);
        let (width, height) = (GUIDE_PICTURE, GUIDE_PICTURE / ASPECT);
        let area = [x, top, width, height];
        self.plate(area, 12.0, Ink::Sky, None);
        let rect = self.rect(area);
        self.put(Piece::Screen {
            rect,
            radius: 12.0 * self.unit,
            scene: *scene,
        });
        let places = scene.places();
        if let Some(place) = places.get(*place) {
            self.camera = Some((*scene, camera_to(*place)));
        }

        let left = x + width + gap;
        let wide = x + room - left;
        self.plate([left, top, wide, height], 12.0, Ink::Bg(1), None);
        let (inner, room_in) = (left + 18.0, wide - 36.0);
        // How far through this screen the player is; each mark leads to its place.
        let count = places.len().max(1) as f32;
        let mark = (room_in - 6.0 * (count - 1.0)) / count;
        for i in 0..places.len() {
            let control = self.control(f32::from(u8::from(i <= *place)));
            let at = inner + i as f32 * (mark + 6.0);
            let rect = self.rect([at, top + 18.0, mark, 4.0]);
            let hit = Hit::Place(i as u8);
            self.put(Piece::Mark { rect, control, hit });
            let area = self.rect([at - 3.0, top + 6.0, mark + 6.0, 28.0]);
            self.hits.push((area, hit));
        }

        // The words change with the place, the picture does not.
        self.block = self.block.map(|block| block + 1);
        let mut line = top + 40.0;
        line += self.paragraph(title, (22.0, strong), [inner, line], room_in, Ink::Text) + 6.0;
        self.paragraph(note, (15.5, body), [inner, line], room_in, Ink::Dim);
        if let Some((key, word, done)) = key {
            let cap = (self.width_of(key, 15.0, strong) + 24.0).max(48.0);
            let edge = if *done { Ink::Good } else { Ink::Primary };
            let area = [inner, top + height - 18.0 - 40.0, cap, 40.0];
            self.plate(area, 9.0, edge, None);
            let face = [area[0] + 2.0, area[1] + 2.0, cap - 4.0, 36.0];
            self.plate(face, 7.5, Ink::Bg(3), None);
            let centre = area[1] + 20.0;
            let at = [inner + cap / 2.0, centre];
            self.label(key, (15.0, strong), at, Align::Middle, Ink::Text);
            let ink = if *done { Ink::Good } else { Ink::Dim };
            let at = [inner + cap + 12.0, centre];
            self.label(word, (13.5, body), at, Align::Left, ink);
        }

        let under = top + height + gap;
        let arrow = 30.0;
        let count = how.len().max(1) as f32;
        let card = (room - arrow * (count - 1.0)) / count;
        let texts: Vec<(usize, f32)> = how
            .iter()
            .map(|text| self.measure(text, 15.5, body, card - 36.0))
            .collect();
        let tall = texts.iter().map(|(_, tall)| *tall).fold(0.0, f32::max);
        let tall = (tall + 40.0).max(96.0).min(bottom - under);
        for (i, (line, own)) in texts.into_iter().enumerate() {
            let left = x + i as f32 * (card + arrow);
            self.plate([left, under, card, tall], 12.0, Ink::Bg(1), None);
            let at = self.rect([left + 18.0, under + (tall - own) / 2.0, 0.0, 0.0]);
            self.put(Piece::Text {
                line,
                at: [at.x, at.y],
                ink: Ink::Text,
            });
            if i > 0 {
                let at = [left - arrow / 2.0, under + tall / 2.0];
                self.icon(Icon::ChevronRight, at, 18.0, Ink::PrimaryLight);
            }
        }
        bottom - y
    }

    /// The features: their names in a column, beside it the picture of the one chosen, whole,
    /// and what it is under the picture.
    fn features(
        &mut self,
        items: &[Feature],
        chosen: usize,
        [x, y]: [f32; 2],
        room: f32,
        bottom: f32,
    ) -> f32 {
        let (strong, body) = (self.strong, self.body);
        let (column, gap, row) = (276.0, 14.0, 58.0);
        let first = self.rect([x, y, column, row - 6.0]);
        let control = self.control(chosen as f32);
        self.put(Piece::Picked {
            first,
            pitch: row * self.unit,
            radius: 11.0 * self.unit,
            control,
        });
        for (i, feature) in items.iter().enumerate() {
            let at = y + i as f32 * row;
            let area = [x, at, column, row - 6.0];
            self.plate(area, 11.0, Ink::Clear, Some(Hit::Feature(i as u8)));
            let middle = at + (row - 6.0) / 2.0;
            self.plate([x + 9.0, middle - 17.0, 34.0, 34.0], 9.0, Ink::Bg(2), None);
            self.icon(feature.icon, [x + 26.0, middle], 18.0, Ink::PrimaryLight);
            let ink = if i == chosen { Ink::Text } else { Ink::Dim };
            let (line, tall) = self.fitted(&feature.title, 15.0, strong, column - 68.0);
            let rect = self.rect([x + 55.0, middle - tall / 2.0, 0.0, 0.0]);
            self.put(Piece::Text {
                line,
                at: [rect.x, rect.y],
                ink,
            });
        }
        self.block = self.block.map(|block| block + 1);
        self.words = self.block.map(|block| (block, chosen));
        let Some(feature) = items.get(chosen) else {
            return bottom - y;
        };
        let left = x + column + gap;
        let wide = room - column - gap;
        let tall = wide / ASPECT;
        self.picture(feature.scene, [left, y, wide, tall]);
        let mut line = y + tall + 18.0;
        let at = [left + 2.0, line];
        line += self.paragraph(&feature.title, (20.0, strong), at, wide, Ink::Text) + 5.0;
        let at = [left + 2.0, line];
        line += self.paragraph(&feature.note, (15.5, body), at, wide, Ink::Dim) + 9.0;
        let at = [left + 2.0, line];
        self.paragraph(&feature.place, (14.5, strong), at, wide, Ink::PrimaryLight);
        bottom - y
    }
}
