//! Draws the window from its layout and its motion. Nothing here allocates.

use slam_render::Color;
use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::shape::{Gradient, Shape, ShapeBatch};
use slam_render::sprite::SpriteBatch;
use slam_text::GlyphCache;

use super::compose::{Ink, Piece, WelcomeContent};
use super::{Camera, Flag, Frame, Hit, Scene, Swapped, WHOLE, WelcomeFrame};
use crate::menu::Rect;
use crate::menu::view::{LogoArt, push_whole};
use crate::text::{push_icon, push_text};
use crate::theme::{Animations, Theme, faded};
use crate::widgets::{fill, push_cross, push_shadow, rounded};

/// Room for the glyphs and the shapes of a page and the one that goes.
pub const MAX_WELCOME_GLYPHS: usize = 8192;
pub const MAX_WELCOME_SHAPES: usize = 1536;

/// How dark the screens behind get.
const DIM: f32 = 0.62;
/// How far a page comes from and goes to at a step, and a block and the window rise, in the
/// mockup's pixels.
const TURN: f32 = 36.0;
const RISE: f32 = 14.0;
const WINDOW_RISE: f32 = 26.0;
/// How far a stepper's options slide past each other.
const SWAP: f32 = 46.0;
/// How far what a list shows slides out of the way of the next, up or down.
const WORDS: f32 = 26.0;
/// How much of the guide's picture is left of its light beside the place it shows.
const DARK: f32 = 0.36;
/// How much closer than the whole the camera is once only the picture for near shows.
const NEAR: f32 = 0.3;
/// A round of the pulse of the guide's place.
const PULSE_NS: u64 = 1_800_000_000;

/// The game's screens that are loaded: a scene's, or the one to see it from near.
pub type Pictures<'a> = &'a dyn Fn(Scene, bool) -> Option<AtlasRegion>;

/// Flag regions in the UI atlas. The language name stands alone if an image failed to load.
#[derive(Clone, Copy, Default)]
pub struct Flags {
    pub gb: Option<AtlasRegion>,
    pub ru: Option<AtlasRegion>,
    pub cn: Option<AtlasRegion>,
}

pub struct WelcomeView {
    theme: Theme,
    flags: Flags,
}

/// Where a part is drawn and how opaque.
#[derive(Clone, Copy)]
struct Place {
    shift: [f32; 2],
    alpha: f32,
}

impl WelcomeView {
    pub fn new(theme: Theme) -> WelcomeView {
        WelcomeView {
            theme,
            flags: Flags::default(),
        }
    }

    pub fn with_flags(mut self, flags: Flags) -> Self {
        self.flags = flags;
        self
    }

    /// Records `content` as `frame` has it, over `leaving`, the page before; `swapped` is the
    /// page with the option a stepper goes from. `pictures` are
    /// the game's screens that are loaded.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        frame: &WelcomeFrame,
        content: &WelcomeContent,
        leaving: Option<&WelcomeContent>,
        swapped: Option<&WelcomeContent>,
        art: Option<&LogoArt>,
        pictures: Pictures<'_>,
        white: AtlasRegion,
    ) {
        let open = frame.openness;
        if open <= 0.0 {
            return;
        }
        let full = self.theme.animations == Animations::Full;
        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width: content.screen[0],
            height: content.screen[1],
        };
        // The installer's window is the program's own: nothing to dim, nothing rises.
        let own = content.frame == Frame::Installer;
        let black = Color::rgb(0.0, 0.0, 0.0);
        if !own {
            fill(shapes, white, &screen, faded(black, DIM * open));
        }
        let unit = content.unit;
        let moved = |px: f32| if full { px * unit } else { 0.0 };
        let rise = if own {
            0.0
        } else {
            moved(WINDOW_RISE) * (1.0 - open)
        };
        let still = Place {
            shift: [0.0, rise],
            alpha: if own { 1.0 } else { open },
        };
        let window = Rect {
            y: content.window.y + rise,
            ..content.window
        };
        let shape = Shape {
            radius: 18.0 * unit,
            ..Shape::new(
                white.texture,
                white.uv,
                [window.x, window.y],
                [window.width, window.height],
                self.theme.bg[0],
            )
        };
        if !own {
            push_shadow(shapes, &shape, &self.theme, 1.6 * unit, open);
        }

        let way = if frame.forward { 1.0 } else { -1.0 };
        let mut pens = Pens {
            view: self,
            swapped,
            shapes,
            text,
            glyphs,
            frame,
            art,
            pictures,
            white,
            full,
        };
        for part in content.parts.iter().filter(|p| p.block.is_none()) {
            pens.part(content, &part.piece, part.alpha, still, true);
        }
        if let Some(before) = leaving.filter(|_| frame.turn < 1.0) {
            // Out of the way before the new texts are strong.
            let gone = (1.0 - 1.6 * frame.turn).max(0.0);
            let place = Place {
                shift: [-way * moved(TURN) * frame.turn, rise],
                alpha: open * gone * gone,
            };
            for part in before.parts.iter().filter(|p| p.block.is_some()) {
                pens.part(before, &part.piece, part.alpha, place, false);
            }
        }
        // What the list shows beside it: the one before goes the way the list does, the new one
        // follows.
        let words = match frame.swap {
            Some((Swapped::Words, t, way)) => content.words_block().map(|block| (block, t, way)),
            _ => None,
        };
        if let (Some((_, t, way)), Some(before)) = (words, swapped) {
            let gone = (1.0 - 1.6 * t).max(0.0);
            let place = Place {
                shift: [0.0, rise - way * moved(WORDS) * t],
                alpha: open * gone,
            };
            let block = before.words_block();
            for part in before.parts.iter().filter(|p| p.block == block) {
                pens.part(before, &part.piece, part.alpha, place, false);
            }
        }
        for part in &content.parts {
            let Some(block) = part.block else {
                continue;
            };
            if let Some((_, t, way)) = words.filter(|(own, ..)| *own == block) {
                let place = Place {
                    shift: [0.0, rise + way * moved(WORDS) * (1.0 - t)],
                    alpha: open * t,
                };
                pens.part(content, &part.piece, part.alpha, place, true);
                continue;
            }
            let come = frame.blocks[usize::from(block).min(frame.blocks.len() - 1)];
            if come <= 0.0 {
                continue;
            }
            let place = Place {
                shift: [
                    way * moved(TURN) * (1.0 - frame.turn),
                    rise + moved(RISE) * (1.0 - come),
                ],
                alpha: open * come,
            };
            pens.part(content, &part.piece, part.alpha, place, true);
        }
    }

    /// The colour of `ink`.
    fn ink(&self, ink: Ink) -> Color {
        let theme = &self.theme;
        match ink {
            Ink::Text => theme.text,
            Ink::Dim => theme.notice_detail,
            Ink::Faint => theme.disabled_text,
            Ink::OnPrimary => on(theme.primary, theme),
            Ink::Primary => theme.primary,
            Ink::PrimaryLight => theme.primary_light,
            Ink::Good => theme.success,
            Ink::Bg(step) => theme.bg[step.min(theme.bg.len() - 1)],
            Ink::Rail => theme.bg[0].mix(Color::rgb(0.0, 0.0, 0.0), 0.25),
            Ink::Wash => faded(theme.primary, 0.22),
            Ink::GoodWash => faded(theme.success, 0.14),
            Ink::QuietWash => faded(theme.notice_detail, 0.14),
            Ink::Clear => Color::TRANSPARENT,
            Ink::ErrorText => theme.error.mix(theme.text, 0.3),
            Ink::ErrorWash => faded(theme.error, 0.16),
            Ink::ErrorFaint => faded(theme.error, 0.10),
            Ink::Warning => theme.warning,
            Ink::Line => faded(theme.text, 0.05),
            Ink::Sky => theme.bg[1].mix(theme.primary, 0.34),
        }
    }
}

/// The ink that reads on `plate`: dark on a light colour, light on a dark one.
fn on(plate: Color, theme: &Theme) -> Color {
    let luma = 0.2126 * plate.r + 0.7152 * plate.g + 0.0722 * plate.b;
    if luma > 0.42 { theme.bg[0] } else { theme.text }
}

/// The batches a part goes to.
struct Pens<'a> {
    view: &'a WelcomeView,
    swapped: Option<&'a WelcomeContent>,
    shapes: &'a mut ShapeBatch,
    text: &'a mut SpriteBatch,
    glyphs: &'a mut GlyphCache,
    frame: &'a WelcomeFrame,
    art: Option<&'a LogoArt>,
    pictures: Pictures<'a>,
    white: AtlasRegion,
    full: bool,
}

fn moved(rect: Rect, [dx, dy]: [f32; 2]) -> Rect {
    Rect {
        x: rect.x + dx,
        y: rect.y + dy,
        ..rect
    }
}

impl Pens<'_> {
    /// How lit what `hit` names is by the pointer.
    fn light(&self, hit: Hit, live: bool) -> f32 {
        if !live {
            0.0
        } else if self.frame.hover == Some(hit) {
            self.frame.light[0]
        } else if self.frame.hovered == Some(hit) {
            self.frame.light[1]
        } else {
            0.0
        }
    }

    /// A control's value: on its way on the page there is, at its place on the one that goes.
    fn control(&self, content: &WelcomeContent, index: usize, live: bool) -> f32 {
        if live {
            self.frame.controls[index]
        } else {
            content.control(index)
        }
    }

    fn plate(&mut self, rect: &Rect, radius: f32, colour: Color) {
        rounded(self.shapes, self.white, rect, radius, colour);
    }

    fn outline(&mut self, rect: &Rect, radius: f32, width: f32, colour: Color) {
        self.shapes.push_shape(&Shape {
            radius,
            outline: width,
            ..Shape::new(
                self.white.texture,
                self.white.uv,
                [rect.x, rect.y],
                [rect.width, rect.height],
                colour,
            )
        });
    }

    fn disc(&mut self, [x, y]: [f32; 2], size: f32, colour: Color) {
        let rect = Rect {
            x: x - size / 2.0,
            y: y - size / 2.0,
            width: size,
            height: size,
        };
        self.plate(&rect, size / 2.0, colour);
    }

    /// The guide's picture as `camera` sees it: its place lit and edged, the rest darker.
    fn screen(
        &mut self,
        rect: &Rect,
        radius: f32,
        scene: Scene,
        camera: Camera,
        unit: f32,
        alpha: f32,
    ) {
        let [x, y, size, left, top, width, height] = camera;
        // The one for near comes in over the other on the way there.
        let near = ((1.0 - size) / NEAR).clamp(0.0, 1.0);
        let far = (self.pictures)(scene, false);
        let close = (self.pictures)(scene, true).filter(|_| near > 0.0);
        let layers = [far.map(|p| (p, 1.0)), close.map(|p| (p, near))];
        if far.is_none() && close.is_none() {
            return;
        }
        let place_of = |[x0, y0, x1, y1]: [f32; 4]| Rect {
            x: rect.x + rect.width * x0,
            y: rect.y + rect.height * y0,
            width: rect.width * (x1 - x0),
            height: rect.height * (y1 - y0),
        };
        // A part of what shows, 0 to 1, as a rounded piece of the pictures.
        let mut part = |part: [f32; 4], radius: f32, colour: Color| {
            let [x0, y0, x1, y1] = part;
            let at = place_of(part);
            for (picture, opacity) in layers.into_iter().flatten() {
                let whole = picture.uv;
                let (wide, tall) = (whole.u1 - whole.u0, whole.v1 - whole.v0);
                self.shapes.push_shape(&Shape {
                    radius,
                    ..Shape::new(
                        picture.texture,
                        UvRect {
                            u0: whole.u0 + wide * (x + size * x0),
                            v0: whole.v0 + tall * (y + size * y0),
                            u1: whole.u0 + wide * (x + size * x1),
                            v1: whole.v0 + tall * (y + size * y1),
                        },
                        [at.x, at.y],
                        [at.width, at.height],
                        faded(colour, alpha * opacity),
                    )
                });
            }
        };
        part([0.0, 0.0, 1.0, 1.0], radius, Color::rgb(DARK, DARK, DARK));
        let (dx, dy) = (4.0 * unit / rect.width, 4.0 * unit / rect.height);
        let place = [
            ((left - x) / size - dx).clamp(0.0, 1.0),
            ((top - y) / size - dy).clamp(0.0, 1.0),
            ((left + width - x) / size + dx).clamp(0.0, 1.0),
            ((top + height - y) / size + dy).clamp(0.0, 1.0),
        ];
        let corner = 9.0 * unit;
        part(place, corner, Color::WHITE);
        let edge = place_of(place);
        let theme = &self.view.theme;
        let pulse = if self.full {
            let t = (self.frame.now_ns % PULSE_NS) as f32 / PULSE_NS as f32;
            0.5 + 0.5 * (t * std::f32::consts::TAU).sin()
        } else {
            0.5
        };
        let glow = faded(theme.primary, (0.08 + 0.14 * pulse) * alpha);
        self.plate(&edge, corner, glow);
        let colour = faded(theme.primary_light, (0.7 + 0.3 * pulse) * alpha);
        self.outline(&edge, corner, 2.0 * unit, colour);
    }

    /// Records `piece`; `live` on the page there is, which the pointer and motion are of.
    fn part(
        &mut self,
        content: &WelcomeContent,
        piece: &Piece,
        alpha: f32,
        place: Place,
        live: bool,
    ) {
        let view = self.view;
        let theme = &view.theme;
        let unit = content.unit;
        let alpha = alpha * place.alpha;
        let ink = |ink: Ink| faded(view.ink(ink), alpha);
        let shift = place.shift;
        match *piece {
            Piece::Plate {
                rect,
                radius,
                ink: colour,
                hit,
            } => {
                let rect = moved(rect, shift);
                match colour {
                    Ink::Clear => {}
                    Ink::Sky => self.shapes.push_shape(&Shape {
                        radius,
                        gradient: Some(Gradient::Vertical(ink(Ink::Bg(1)))),
                        ..Shape::new(
                            self.white.texture,
                            self.white.uv,
                            [rect.x, rect.y],
                            [rect.width, rect.height],
                            ink(Ink::Sky),
                        )
                    }),
                    _ => self.plate(&rect, radius, ink(colour)),
                }
                if let Some(hit) = hit {
                    let pressed = live && self.frame.pressed == Some(hit);
                    let light = self.light(hit, live) * if pressed { 0.13 } else { 0.07 };
                    if light > 0.0 {
                        self.plate(&rect, radius, faded(theme.text, light * alpha));
                    }
                }
            }
            Piece::Chosen {
                rect,
                radius,
                control,
            } => {
                let on = self.control(content, control, live);
                if on > 0.0 {
                    let rect = moved(rect, shift);
                    let wash = faded(theme.primary, 0.13 * on * alpha);
                    self.plate(&rect, radius, wash);
                    self.outline(&rect, radius, 2.0 * unit, faded(ink(Ink::Primary), on));
                }
            }
            Piece::Picked {
                first,
                pitch,
                radius,
                control,
            } => {
                let mut rect = moved(first, shift);
                rect.y += pitch * self.control(content, control, live);
                self.plate(&rect, radius, faded(theme.primary, 0.13 * alpha));
                self.outline(&rect, radius, 2.0 * unit, ink(Ink::Primary));
            }
            Piece::Flag { rect, flag } => {
                let image = match flag {
                    Flag::Gb => view.flags.gb,
                    Flag::Ru => view.flags.ru,
                    Flag::Cn => view.flags.cn,
                };
                if let Some(image) = image {
                    let rect = moved(rect, shift);
                    self.shapes.push_shape(&Shape {
                        radius: rect.height * 0.15,
                        ..Shape::new(
                            image.texture,
                            image.uv,
                            [rect.x, rect.y],
                            [rect.width, rect.height],
                            faded(Color::WHITE, alpha),
                        )
                    });
                }
            }
            Piece::Paint {
                rect,
                radius,
                colour,
            } => self.plate(&moved(rect, shift), radius, faded(colour, alpha)),
            Piece::Radio { rect, control } => {
                let on = self.control(content, control, live);
                let rect = moved(rect, shift);
                let edge = theme.disabled_text.mix(theme.primary, on);
                self.outline(&rect, rect.width / 2.0, 2.0 * unit, faded(edge, alpha));
                if on > 0.0 {
                    let size = 10.0 * unit * on;
                    self.disc(rect.centre(), size, faded(ink(Ink::Primary), on));
                }
            }
            Piece::Rail { rect, width } => {
                let rect = moved(rect, shift);
                let from = self.shapes.len();
                self.plate(&rect, 18.0 * unit, ink(Ink::Rail));
                self.shapes.clip_x_from(from, rect.x, rect.x + width);
            }
            Piece::RailPlate { first, pitch } => {
                let mut rect = moved(first, shift);
                rect.y += pitch * self.frame.rail;
                self.plate(&rect, 10.0 * unit, faded(theme.text, 0.05 * alpha));
            }
            Piece::RailSquare { first, pitch } => {
                let mut rect = moved(first, shift);
                rect.y += pitch * self.frame.rail;
                self.plate(&rect, 9.0 * unit, ink(Ink::Primary));
            }
            Piece::Toggle { rect, control } => {
                let on = self.control(content, control, live);
                let rect = moved(rect, shift);
                let colour = theme.bg[3].mix(theme.primary, on);
                self.plate(&rect, rect.height / 2.0, faded(colour, alpha));
                let run = rect.width - rect.height;
                let at = [
                    rect.x + rect.height / 2.0 + run * on,
                    rect.y + rect.height / 2.0,
                ];
                self.disc(at, rect.height - 7.0 * unit, ink(Ink::Text));
            }
            Piece::Track { rect, control, hit } => {
                let to = self.control(content, control, live).clamp(0.0, 1.0);
                let rect = moved(rect, shift);
                let radius = rect.height / 2.0;
                self.plate(&rect, radius, ink(Ink::Bg(3)));
                let done = Rect {
                    width: rect.width * to,
                    ..rect
                };
                self.plate(&done, radius, ink(Ink::Primary));
                let size = (18.0 + 4.0 * self.light(hit, live)) * unit;
                let at = [rect.x + rect.width * to, rect.y + radius];
                self.disc(at, size, ink(Ink::Text));
            }
            Piece::TabPlate {
                row,
                count,
                control,
            } => {
                let at = self.control(content, control, live);
                let row = moved(row, shift);
                let width = row.width / count.max(1) as f32;
                let inset = 3.0 * unit;
                let rect = Rect {
                    x: row.x + width * at + inset,
                    y: row.y + inset,
                    width: width - 2.0 * inset,
                    height: row.height - 2.0 * inset,
                };
                self.plate(&rect, 7.0 * unit, ink(Ink::Bg(3)));
            }
            Piece::Picture {
                rect,
                radius,
                scene,
            } => {
                if let Some(picture) = (self.pictures)(scene, false) {
                    let rect = moved(rect, shift);
                    self.shapes.push_shape(&Shape {
                        radius,
                        ..Shape::new(
                            picture.texture,
                            picture.uv,
                            [rect.x, rect.y],
                            [rect.width, rect.height],
                            faded(Color::WHITE, alpha),
                        )
                    });
                }
            }
            Piece::Screen {
                rect,
                radius,
                scene,
            } => {
                let camera = if live { self.frame.camera } else { WHOLE };
                let rect = moved(rect, shift);
                self.screen(&rect, radius, scene, camera, unit, alpha);
            }
            Piece::Mark { rect, control, hit } => {
                let on = self.control(content, control, live);
                let rect = moved(rect, shift);
                let light = 0.25 * self.light(hit, live);
                let colour = theme.bg[3].mix(theme.primary, on).mix(theme.text, light);
                self.plate(&rect, rect.height / 2.0, faded(colour, alpha));
            }
            Piece::Icon {
                rect,
                icon,
                ink: colour,
            } => {
                push_icon(
                    self.text,
                    self.glyphs,
                    icon,
                    [rect.x + shift[0], rect.y + shift[1]],
                    rect.width,
                    ink(colour),
                    theme,
                );
            }
            Piece::Cross { rect, ink: colour } => {
                let rect = moved(rect, shift);
                let side = rect.width * 1.15;
                push_cross(self.shapes, self.white, rect.centre(), side, ink(colour));
            }
            Piece::Outline {
                rect,
                radius,
                width,
                ink: colour,
            } => self.outline(&moved(rect, shift), radius, width, ink(colour)),
            Piece::Fill { rect, control } => {
                let to = self.control(content, control, live).clamp(0.0, 1.0);
                let rect = moved(rect, shift);
                let done = Rect {
                    width: rect.width * to,
                    ..rect
                };
                self.plate(&done, rect.height / 2.0, ink(Ink::Primary));
            }
            Piece::Hold { rect, radius } => {
                let held = if live { self.frame.hold } else { 0.0 };
                if held > 0.0 {
                    let rect = moved(rect, shift);
                    let from = self.shapes.len();
                    self.plate(&rect, radius, faded(theme.error, 0.35 * alpha));
                    self.shapes
                        .clip_x_from(from, rect.x, rect.x + rect.width * held);
                }
            }
            Piece::Glow {
                centre: [x, y],
                size,
                blur,
            } => {
                if theme.effects {
                    self.shapes.push_shape(&Shape {
                        radius: size / 2.0,
                        glow: blur,
                        ..Shape::new(
                            self.white.texture,
                            self.white.uv,
                            [x + shift[0] - size / 2.0, y + shift[1] - size / 2.0],
                            [size, size],
                            faded(theme.primary, 0.55 * alpha),
                        )
                    });
                }
            }
            Piece::Logo { at, size } => {
                let at = [at[0] + shift[0], at[1] + shift[1]];
                if let Some(art) = self.art {
                    push_whole(self.shapes, art.layers(size), &theme.logo, at, size, alpha);
                }
            }
            Piece::Option { id, line, at } => {
                let this = Swapped::Option(id);
                let swap = self.frame.swap.filter(|(what, ..)| live && *what == this);
                let (t, way) = swap.map_or((1.0, 0.0), |(_, t, way)| (t, way));
                let mut push = |layout, [x, y]: [f32; 2], dx: f32, strength: f32| {
                    let at = [x + shift[0] + dx * unit, y + shift[1]];
                    let colour = faded(ink(Ink::Text), strength);
                    push_text(self.text, layout, at, colour, self.glyphs, theme);
                };
                // The one before goes the way of the arrow, the new one follows it.
                let old = self
                    .swapped
                    .filter(|_| t < 1.0)
                    .and_then(|before| Some((before, before.options().find(|(o, ..)| *o == id)?)));
                if let Some((before, (_, _, (line, at)))) = old {
                    let gone = (1.0 - 1.6 * t).max(0.0);
                    push(&before.lines[line].layout, at, -way * SWAP * t, gone);
                }
                push(&content.lines[line].layout, at, way * SWAP * (1.0 - t), t);
            }
            Piece::Text {
                line,
                at,
                ink: colour,
            } => {
                push_text(
                    self.text,
                    &content.lines[line].layout,
                    [at[0] + shift[0], at[1] + shift[1]],
                    ink(colour),
                    self.glyphs,
                    theme,
                );
            }
        }
    }
}
