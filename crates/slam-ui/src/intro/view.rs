//! Draw side of the intro (ADR-0256). The menu is drawn first, under it; this covers what
//! the rifts have not opened, draws their glowing edges, the words, and lands the logo where
//! the menu draws its own. Over the desktop the cover is taken out of the picture instead
//! ([`Blend::Erase`]), so that the desktop shows through it, darkened. Colours are the
//! theme's. Does not allocate once the batches have room.

use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::hal::Blend;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::{Sprite, SpriteBatch};
use slam_text::{
    FamilyId, FontRegistry, Glyph, GlyphCache, GlyphKey, Layout, LayoutContext, MICHROMA_FAMILY,
    TextStyle,
};

use super::poly::{Corner, Poly};
use super::{
    BURST_TRIANGLES, CUTS_S, IMPACT_S, IntroKind, IntroSnapshot, Stage, WORD_TEXTS, WORDS,
    WordPose, burst_triangle, dim, fade_in_black, flash, logo_pose, part, rift_half_width, shake,
    word_pose,
};
use crate::anim::{ease_in_cubic, ease_out_cubic, ease_out_quint};
use crate::menu::MenuLayout;
use crate::menu::view::{LogoArt, mark, push_mask};
use crate::theme::{Theme, faded};

/// Size the words are laid out at; they are scaled to their place.
const TEXT_SIZE: f32 = 100.0;
/// Height of Michroma's capitals in ems, if the font does not tell.
const CAP_HEIGHT: f32 = 0.72;
/// How much the words lean, as the menu's buttons do.
const LEAN: f32 = 0.14;
/// Segments of a spark: a power of two.
const SPARK_SEGMENTS: usize = 32;
/// The parts of the window between four rifts.
const CELLS: usize = 1 << WORDS;

/// A laid-out word.
#[derive(Debug)]
struct Word {
    layout: Layout,
    /// From its first glyph's edge to its last one's, at [`TEXT_SIZE`].
    width: f32,
}

/// The draw side of [`super::Intro`].
#[derive(Debug)]
pub struct IntroView {
    theme: Theme,
    words: [Word; WORDS],
    /// Height of the capitals at [`TEXT_SIZE`].
    cap: f32,
}

/// The menu's picture and the window the intro is drawn over.
#[derive(Clone, Copy, Debug)]
pub struct IntroFrame<'a> {
    pub width: f32,
    pub height: f32,
    /// An opaque white image.
    pub white: AtlasRegion,
    pub art: Option<&'a LogoArt>,
    /// The menu's logo, centre and size; the slam menu's when `None`.
    pub logo: Option<([f32; 2], f32)>,
    /// The window lets the desktop through where it is not drawn.
    pub over_desktop: bool,
}

/// `a` moved `k` of the way to `b`.
fn mix(a: Color, b: Color, k: f32) -> Color {
    let m = |a: f32, b: f32| a + (b - a) * k;
    Color {
        r: m(a.r, b.r),
        g: m(a.g, b.g),
        b: m(a.b, b.b),
        a: m(a.a, b.a),
    }
}

/// Places in units from the window's middle, in pixels.
#[derive(Clone, Copy)]
struct Screen {
    middle: [f32; 2],
    unit: f32,
}

impl Screen {
    fn at(&self, p: [f32; 2]) -> [f32; 2] {
        [
            self.middle[0] + p[0] * self.unit,
            self.middle[1] + p[1] * self.unit,
        ]
    }
}

impl IntroView {
    pub fn new(registry: &Arc<FontRegistry>, theme: Theme) -> IntroView {
        let family = registry.family(MICHROMA_FAMILY).unwrap_or(FamilyId(0));
        let style = TextStyle::new(family, theme.font_weight, TEXT_SIZE);
        let mut context = LayoutContext::new();
        IntroView {
            theme,
            words: WORD_TEXTS.map(|text| {
                let layout = context.layout(registry, text, &style);
                let width = layout.width().max(1.0);
                Word { layout, width }
            }),
            cap: registry.cap_height(family).unwrap_or(CAP_HEIGHT) * TEXT_SIZE,
        }
    }

    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
    }

    /// Asks for every glyph of the words, so that they are there when their cut falls.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) {
        for word in &self.words {
            for glyph in word.layout.glyphs() {
                glyphs.glyph(GlyphKey::hires_of(glyph));
            }
        }
    }

    /// Writes the intro at `snapshot` over the menu recorded before.
    pub fn push(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        snapshot: &IntroSnapshot,
        frame: &IntroFrame,
    ) {
        let t = (snapshot.elapsed_ns as f64 / 1e9) as f32;
        if snapshot.kind == IntroKind::FadeIn {
            let black = fade_in_black(t);
            whole(
                shapes,
                frame,
                faded(self.theme.intro_backdrop, black),
                Blend::Over,
            );
            return;
        }
        let fade = 1.0 - snapshot.exit;
        self.request_glyphs(glyphs);
        let stage = Stage::new(frame.width, frame.height);
        let jolt = shake(t);
        let screen = Screen {
            middle: [
                frame.width / 2.0 + jolt[0] * stage.unit,
                frame.height / 2.0 + jolt[1] * stage.unit,
            ],
            unit: stage.unit,
        };
        if t < IMPACT_S {
            self.push_rifts(shapes, frame, &stage, &screen, t, fade);
            for index in 0..WORDS {
                if let Some(pose) = word_pose(index, t, &stage) {
                    self.push_word(
                        shapes, text, glyphs, frame, &stage, &screen, index, &pose, fade,
                    );
                }
            }
        }
        if !snapshot.skipped {
            self.push_logo(shapes, frame, snapshot, jolt, t);
        }
        self.push_blast(shapes, frame, &screen, t, fade);
        let white = flash(t) * fade;
        if white > 0.0 {
            whole(shapes, frame, faded(Color::WHITE, white), Blend::Over);
        }
    }

    /// The two colours the rifts and bars take in turn: the theme's logo ring.
    fn glow(&self, index: usize) -> Color {
        self.theme.logo.ring[index % 2]
    }

    fn push_rifts(
        &self,
        shapes: &mut ShapeBatch,
        frame: &IntroFrame,
        stage: &Stage,
        screen: &Screen,
        t: f32,
        fade: f32,
    ) {
        let rifts: [Rift; WORDS] = std::array::from_fn(|index| {
            let (point, angle) = stage.rift(index);
            let (sin, cos) = angle.sin_cos();
            let half = rift_half_width(index, t, stage) * screen.unit;
            (screen.at(point), [cos, sin], half)
        });
        // What no rift has opened: the window cut by both edges of every rift.
        let mut cells: [Option<Poly>; CELLS] = [None; CELLS];
        cells[0] = Some(Poly::quad(
            [
                [0.0, 0.0],
                [frame.width, 0.0],
                [frame.width, frame.height],
                [0.0, frame.height],
            ]
            .map(|at| Corner {
                at,
                ..Corner::default()
            }),
        ));
        let mut count = 1;
        for (point, [cos, sin], half) in rifts {
            if half <= 0.0 {
                continue;
            }
            let normal = [-sin, cos];
            let edge = |side: f32| {
                [
                    point[0] + normal[0] * half * side,
                    point[1] + normal[1] * half * side,
                ]
            };
            let (split, rest) = cells.split_at_mut(count);
            for (cell, other) in split.iter_mut().zip(rest) {
                let whole = cell.take();
                *cell = whole.and_then(|c| c.cut(edge(1.0), normal));
                *other = whole.and_then(|c| c.cut(edge(-1.0), normal.map(|n| -n)));
            }
            count *= 2;
        }
        let covers = [
            (Some(faded(self.theme.intro_backdrop, fade)), Blend::Over),
            // Then the desktop comes through the black, but for the dimming.
            (
                frame
                    .over_desktop
                    .then(|| faded(Color::BLACK, fade * (1.0 - dim(t)))),
                Blend::Erase,
            ),
        ];
        for (colour, blend) in covers {
            let Some(colour) = colour else { continue };
            for cell in cells.iter().flatten() {
                for quad in cell.quads() {
                    shapes.push_quad_colours(
                        frame.white.texture,
                        frame.white.uv,
                        blend,
                        quad.map(|c| c.at),
                        [colour; 4],
                    );
                }
            }
        }
        let length = stage.diagonal() * 1.3 * screen.unit;
        for (index, (point, dir, half)) in rifts.into_iter().enumerate() {
            let since = t - CUTS_S[index];
            if since < 0.0 {
                continue;
            }
            let normal = [-dir[1], dir[0]];
            let along = |s: f32, off: f32| {
                [
                    point[0] + dir[0] * s + normal[0] * off,
                    point[1] + dir[1] * s + normal[1] * off,
                ]
            };
            let glow = self.glow(index);
            if half > 0.0 {
                for side in [-1.0, 1.0] {
                    let from = along(-length, half * side);
                    let gaps = opened(&rifts, index, from, dir);
                    let mut start = 0.0f32;
                    // The parts of the edge no other rift has opened.
                    for [gap, end] in gaps.into_iter().chain([[2.0 * length; 2]]) {
                        if gap > start {
                            let at = |s: f32| [from[0] + dir[0] * s, from[1] + dir[1] * s];
                            let (a, b) = (at(start), at(gap.min(2.0 * length)));
                            line(shapes, frame.white, a, b, 3.0 * screen.unit, glow, fade);
                        }
                        start = start.max(end);
                    }
                }
            }
            // The cut itself: across the window in 70 ms, thick and white, then gone.
            let burn = 1.0 - part(since, 0.06, 0.2);
            if burn > 0.0 {
                let reach = ease_out_quint(part(since, 0.0, 0.07));
                let tip = along(length * (2.0 * reach - 1.0), 0.0);
                let width = (10.0 + 3.0 * index as f32) * (0.3 + 0.7 * burn) * screen.unit;
                line(
                    shapes,
                    frame.white,
                    along(-length, 0.0),
                    tip,
                    width,
                    glow,
                    burn * fade,
                );
            }
            let spark = 1.0 - part(since, 0.0, 0.17);
            if spark > 0.0 {
                // A new shape every 40 ms.
                let step = (since / 0.04) as u32;
                for bolt in 0..2 {
                    let seed = (index as u32) << 8 | step << 2 | bolt;
                    let ends = [along(-length, 0.0), along(length, 0.0)];
                    let rough = (150.0 + 50.0 * index as f32) * screen.unit;
                    sparks(
                        shapes,
                        frame.white,
                        ends,
                        rough,
                        seed,
                        2.2 * screen.unit,
                        glow,
                        0.85 * spark * fade,
                    );
                }
            }
        }
    }

    /// Word `index`: its glyphs leaning, its bar under them; both in halves once chopped by
    /// the next rift.
    #[allow(clippy::too_many_arguments)]
    fn push_word(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        frame: &IntroFrame,
        stage: &Stage,
        screen: &Screen,
        index: usize,
        pose: &WordPose,
        fade: f32,
    ) {
        let word = &self.words[index];
        let fit = (pose.height / self.cap).min(pose.max_width / word.width);
        let (width, height) = (word.width * fit, self.cap * fit);
        // The last word is drawn into the window's middle.
        let scale = pose.scale * (1.0 - 0.9 * ease_in_cubic(pose.drawn_in));
        // Not nearer the window's sides than a twenty-fifth of its width.
        let room = (stage.size[0] * 0.46 - width / 2.0).max(0.0);
        let centre = [pose.centre[0].clamp(-room, room), pose.centre[1]];
        // From the word's own units (its middle, y down) to the window's pixels.
        let place =
            |x: f32, y: f32| screen.at([centre[0] + (x - LEAN * y) * scale, centre[1] + y * scale]);
        let alpha = pose.alpha * fade * (1.0 - ease_in_cubic(pose.split)) * (1.0 - pose.drawn_in);
        if alpha <= 0.0 {
            return;
        }
        // The chop: along the next rift's direction, through the word's middle.
        let middle = place(0.0, 0.0);
        let dir = stage.rift((index + 1) % WORDS).1.sin_cos();
        let (dir, normal) = ([dir.1, dir.0], [-dir.0, dir.1]);
        let sides: &[f32] = if pose.split > 0.0 {
            &[1.0, -1.0]
        } else {
            &[0.0]
        };
        let apart = (14.0 + 210.0 * ease_out_cubic(pose.split)) * screen.unit;
        let slide = 60.0 * pose.split * screen.unit;
        let pieces = |quad: [Corner; 4], push: &mut dyn FnMut([Corner; 4])| {
            for &side in sides {
                let mut piece = Some(Poly::quad(quad));
                let mut shift = [0.0; 2];
                if side != 0.0 {
                    piece = piece.and_then(|p| p.cut(middle, normal.map(|n| n * side)));
                    shift = [
                        side * (normal[0] * apart + dir[0] * slide),
                        side * (normal[1] * apart + dir[1] * slide),
                    ];
                }
                for mut quad in piece.iter().flat_map(Poly::quads) {
                    for corner in &mut quad {
                        corner.at = [corner.at[0] + shift[0], corner.at[1] + shift[1]];
                    }
                    push(quad);
                }
            }
        };
        let last = index == WORDS - 1;
        let [top, bottom] = if last {
            self.theme
                .logo
                .frame
                .map(|c| mix(c, Color::WHITE, pose.white))
        } else {
            [self.theme.text; 2]
        };
        let scale_px = TEXT_SIZE / slam_text::EM_PX_HIRES;
        // A shadow under it first: it must read on a white window too.
        for (drop, colours) in [
            (
                0.045 * height,
                [faded(self.theme.intro_backdrop, 0.55 * alpha); 2],
            ),
            (0.0, [faded(top, alpha), faded(bottom, alpha)]),
        ] {
            for glyph in word.layout.glyphs() {
                let Glyph::Ready { region, offset } = glyphs.glyph(GlyphKey::hires_of(glyph))
                else {
                    continue;
                };
                let x0 = (glyph.x + offset[0] * scale_px - word.width / 2.0) * fit;
                let y0 = offset[1] * scale_px * fit + height / 2.0;
                let x1 = x0 + region.size.width as f32 * scale_px * fit;
                let y1 = y0 + region.size.height as f32 * scale_px * fit;
                let uv = region.uv;
                let quad = [
                    (x0, y0, uv.u0, uv.v0),
                    (x1, y0, uv.u1, uv.v0),
                    (x1, y1, uv.u1, uv.v1),
                    (x0, y1, uv.u0, uv.v1),
                ]
                .map(|(x, y, u, v)| Corner {
                    at: place(x, y + drop),
                    uv: [u, v],
                    shade: y / height + 0.5,
                });
                pieces(quad, &mut |quad| {
                    text.push_quad_colours(
                        region.texture,
                        Blend::Over,
                        quad.map(|c| c.at),
                        quad.map(|c| c.uv),
                        quad.map(|c| mix(colours[0], colours[1], c.shade.clamp(0.0, 1.0))),
                    );
                });
            }
        }
        if pose.bar > 0.0 {
            let colour = faded(self.glow(index + 1), alpha);
            let (y0, thick) = (height * 0.7, (height * 0.055).max(6.0));
            let (x0, x1) = (-width / 2.0, width * (pose.bar - 0.5));
            let quad =
                [(x0, y0), (x1, y0), (x1, y0 + thick), (x0, y0 + thick)].map(|(x, y)| Corner {
                    at: place(x, y),
                    ..Corner::default()
                });
            pieces(quad, &mut |quad| {
                shapes.push_quad_colours(
                    frame.white.texture,
                    frame.white.uv,
                    Blend::Over,
                    quad.map(|c| c.at),
                    [colour; 4],
                );
            });
        }
    }

    /// The logo falling into the menu's place, until the menu draws it.
    fn push_logo(
        &self,
        shapes: &mut ShapeBatch,
        frame: &IntroFrame,
        snapshot: &IntroSnapshot,
        jolt: [f32; 2],
        t: f32,
    ) {
        let pose = logo_pose(t);
        let Some(art) = frame.art else { return };
        if pose.alpha <= 0.0 || !snapshot.hides_menu_logo() {
            return;
        }
        let (home, size) = frame.logo.unwrap_or_else(|| {
            MenuLayout::new(frame.width, frame.height, &self.theme).logo_alone()
        });
        let unit = Stage::new(frame.width, frame.height).unit;
        let centre = [home[0] + jolt[0] * unit, home[1] + jolt[1] * unit];
        let size = size * pose.scale;
        let layers = art.layers(size);
        let colours = &self.theme.logo;
        let shine = [colours.shine, faded(colours.shine, 0.0)];
        let body = [
            (layers.disc, colours.disc),
            (layers.shine, shine),
            (layers.ring, colours.ring),
        ];
        for (image, colours) in body.into_iter().chain(mark(layers, colours)) {
            push_mask(
                shapes,
                image,
                centre,
                size,
                0.0,
                colours,
                pose.alpha,
                Blend::Over,
            );
        }
    }

    /// The impact's shock waves and triangles.
    fn push_blast(
        &self,
        shapes: &mut ShapeBatch,
        frame: &IntroFrame,
        screen: &Screen,
        t: f32,
        fade: f32,
    ) {
        if t < IMPACT_S {
            return;
        }
        let logo = frame.logo.map_or(428.0, |(_, size)| size / screen.unit) / 2.0;
        for (delay, reach, width, strength, colour) in [
            (0.0, 1100.0, 30.0, 0.9, Color::WHITE),
            (0.06, 800.0, 10.0, 0.6, self.glow(0)),
        ] {
            let q = part(t, IMPACT_S + delay, 0.54);
            if q <= 0.0 || q >= 1.0 {
                continue;
            }
            let radius = (logo + reach * ease_out_cubic(q)) * screen.unit;
            let mut wave = Shape::new(
                frame.white.texture,
                frame.white.uv,
                [screen.middle[0] - radius, screen.middle[1] - radius],
                [2.0 * radius; 2],
                faded(colour, strength * (1.0 - q) * fade),
            );
            wave.radius = radius;
            wave.outline = (width * (1.0 - q)).max(1.0) * screen.unit;
            wave.blend = Blend::Additive;
            shapes.push_shape(&wave);
        }
        let q = part(t, IMPACT_S, 0.9);
        let Some(art) = frame.art.filter(|_| q > 0.0 && q < 1.0) else {
            return;
        };
        let palette = [self.glow(0), self.glow(1), self.theme.text];
        for index in 0..BURST_TRIANGLES {
            let (angle, far, side, turn) = burst_triangle(index);
            let distance = 0.9 * logo + far * ease_out_cubic(q);
            let (sin, cos) = angle.sin_cos();
            let side = side * 1.7 * screen.unit;
            let mut sprite = Sprite::new(
                art.triangle.texture,
                art.triangle.uv,
                screen.at([cos * distance, sin * distance]),
                [side, side],
            );
            // `at` moves with the jolt, as everything else.
            sprite.origin = [side / 2.0, side / 2.0];
            sprite.rotation = angle + turn * q;
            sprite.colour = faded(palette[index % palette.len()], (1.0 - q) * fade);
            sprite.blend = Blend::Over;
            shapes.push(&sprite);
        }
    }
}

/// A rift on the window: its middle, its direction and half its width, in pixels.
type Rift = ([f32; 2], [f32; 2], f32);

/// Where the line from `from` along `dir` runs through the rifts other than `own`, as
/// distances from `from`, in order; empty ones lie at its start.
fn opened(rifts: &[Rift; WORDS], own: usize, from: [f32; 2], dir: [f32; 2]) -> [[f32; 2]; WORDS] {
    let mut spans = [[0.0f32; 2]; WORDS];
    for (index, (point, other, half)) in rifts.iter().enumerate() {
        // How fast the line leaves the other rift's middle line. No two are parallel.
        let across = dir[1] * other[0] - dir[0] * other[1];
        if index == own || *half <= 0.0 || across.abs() < 1e-3 {
            continue;
        }
        let away = (from[1] - point[1]) * other[0] - (from[0] - point[0]) * other[1];
        let (a, b) = ((-half - away) / across, (half - away) / across);
        spans[index] = [a.min(b).max(0.0), a.max(b).max(0.0)];
    }
    spans.sort_unstable_by(|a, b| a[0].total_cmp(&b[0]));
    spans
}

/// `colour` over the whole window.
fn whole(shapes: &mut ShapeBatch, frame: &IntroFrame, colour: Color, blend: Blend) {
    let size = [frame.width, frame.height];
    let mut sprite = Sprite::new(frame.white.texture, frame.white.uv, [0.0, 0.0], size);
    sprite.colour = colour;
    sprite.blend = blend;
    shapes.push(&sprite);
}

/// A white-hot line from `a` to `b` in a glow of `colour`.
fn line(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    a: [f32; 2],
    b: [f32; 2],
    width: f32,
    colour: Color,
    alpha: f32,
) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx.hypot(dy);
    if length <= 0.0 || alpha <= 0.0 {
        return;
    }
    let normal = [-dy / length, dx / length];
    let off = |p: [f32; 2], by: f32| [p[0] + normal[0] * by, p[1] + normal[1] * by];
    let core = faded(mix(colour, Color::WHITE, 0.85), alpha);
    // From the inside out: the core, its soft edge, the near and the far glow.
    let bands = [
        (0.0, 0.35 * width, core, core),
        (0.35 * width, 0.65 * width, core, faded(colour, 0.5 * alpha)),
        (
            0.65 * width,
            3.0 * width,
            faded(colour, 0.5 * alpha),
            faded(colour, 0.12 * alpha),
        ),
        (
            3.0 * width,
            8.0 * width,
            faded(colour, 0.12 * alpha),
            faded(colour, 0.0),
        ),
    ];
    for (from, to, inner, outer) in bands {
        for side in [-1.0, 1.0] {
            let (from, to) = (from * side, to * side);
            shapes.push_quad_colours(
                white.texture,
                white.uv,
                Blend::Over,
                [off(a, from), off(b, from), off(b, to), off(a, to)],
                [inner, inner, outer, outer],
            );
        }
    }
}

/// A jagged spark between `ends`: midpoints pushed aside, half as far at every step.
#[allow(clippy::too_many_arguments)]
fn sparks(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    ends: [[f32; 2]; 2],
    rough: f32,
    seed: u32,
    width: f32,
    colour: Color,
    alpha: f32,
) {
    let mut points = [[0.0f32; 2]; SPARK_SEGMENTS + 1];
    points[0] = ends[0];
    points[SPARK_SEGMENTS] = ends[1];
    let mut step = SPARK_SEGMENTS;
    let mut away = rough;
    while step > 1 {
        for at in (step / 2..SPARK_SEGMENTS).step_by(step) {
            let (a, b) = (points[at - step / 2], points[at + step / 2]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let length = dx.hypot(dy).max(1.0);
            let push = (random(seed, at as u32) - 0.5) * away;
            points[at] = [
                (a[0] + b[0]) / 2.0 - dy / length * push,
                (a[1] + b[1]) / 2.0 + dx / length * push,
            ];
        }
        step /= 2;
        away *= 0.55;
    }
    for pair in points.windows(2) {
        line(shapes, white, pair[0], pair[1], width, colour, alpha);
    }
}

/// A fixed number in 0 .. 1 for `seed` and `index` (the finalizer of MurmurHash3).
fn random(seed: u32, index: u32) -> f32 {
    let mut h = seed.wrapping_mul(0x9E37_79B9) ^ index.wrapping_mul(0x85EB_CA6B);
    h = (h ^ h >> 16).wrapping_mul(0x85EB_CA6B);
    h = (h ^ h >> 13).wrapping_mul(0xC2B2_AE35);
    ((h ^ h >> 16) >> 8) as f32 / (1u32 << 24) as f32
}

#[cfg(test)]
mod tests {
    use slam_render::atlas::UvRect;
    use slam_render::hal::{Extent, Limits, Origin};
    use slam_render::textures::TextureId;
    use slam_text::{GlyphAtlasConfig, glyph_atlas};

    use super::*;

    const SIZE: [f32; 2] = [1920.0, 1080.0];

    fn region(id: u32) -> AtlasRegion {
        AtlasRegion {
            texture: TextureId(id),
            origin: Origin { x: 0, y: 0 },
            size: Extent::new(8, 8),
            uv: UvRect {
                u0: 0.0,
                v0: 0.0,
                u1: 1.0,
                v1: 1.0,
            },
        }
    }

    fn drawn(kind: IntroKind, t: f32, exit: f32, over_desktop: bool) -> ShapeBatch {
        let registry = Arc::new(FontRegistry::with_builtin());
        let limits = Limits {
            max_texture_size: 4096,
            max_uniform_block_size: 16384,
            max_uniform_buffer_slots: 12,
            max_texture_slots: 16,
        };
        let mut glyphs =
            glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits)).unwrap();
        let art = LogoArt::all(region(1));
        let mut shapes = ShapeBatch::new();
        IntroView::new(&registry, Theme::default()).push(
            &mut shapes,
            &mut SpriteBatch::new(),
            &mut glyphs,
            &IntroSnapshot {
                kind,
                elapsed_ns: (f64::from(t) * 1e9) as u64,
                exit,
                skipped: exit > 0.0,
            },
            &IntroFrame {
                width: SIZE[0],
                height: SIZE[1],
                white: region(0),
                art: Some(&art),
                logo: None,
                over_desktop,
            },
        );
        shapes
    }

    /// The area the quads of the batches with `blend` cover, and their opacity.
    fn covered(shapes: &ShapeBatch, blend: Blend) -> (f32, f32) {
        let quads = shapes.vertices().as_chunks::<4>().0;
        let mut area = 0.0;
        let mut alpha = 0.0f32;
        for batch in shapes.batches().iter().filter(|b| b.blend == blend) {
            for quad in &quads[batch.first_quad as usize..][..batch.quads as usize] {
                alpha = alpha.max(quad[0].colour[3]);
                for i in 0..4 {
                    let (a, b) = (quad[i].position, quad[(i + 1) % 4].position);
                    area += (a[0] * b[1] - b[0] * a[1]) / 2.0;
                }
            }
        }
        (area, alpha)
    }

    #[test]
    fn the_desktop_shows_through_all_but_the_rifts() {
        let whole = SIZE[0] * SIZE[1];
        let (area, alpha) = covered(&drawn(IntroKind::Rifts, 0.0, 0.0, true), Blend::Erase);
        assert!(
            (area - whole).abs() < 1.0 && alpha == 1.0,
            "nothing is dimmed yet"
        );
        let mut before = whole;
        for t in [0.8, 1.3, 1.75, 2.2, 2.45] {
            let (area, _) = covered(&drawn(IntroKind::Rifts, t, 0.0, true), Blend::Erase);
            assert!(area < before, "{t}: {area} of {before}");
            before = area;
        }
        let landed = covered(&drawn(IntroKind::Rifts, IMPACT_S, 0.0, true), Blend::Erase);
        assert_eq!(landed.0, 0.0);
    }

    #[test]
    fn an_edge_is_open_where_it_runs_through_another_rift() {
        let none = ([0.0; 2], [1.0, 0.0], 0.0);
        let level = ([0.0, 0.0], [1.0, 0.0], 5.0);
        let upright = ([100.0, 0.0], [0.0, 1.0], 10.0);
        let spans = opened(&[level, upright, none, none], 0, [0.0, 5.0], [1.0, 0.0]);
        assert_eq!(spans[3], [90.0, 110.0]);
        assert_eq!(spans[0], [0.0, 0.0]);
    }

    #[test]
    fn in_a_window_nothing_is_erased() {
        let shapes = drawn(IntroKind::Rifts, 1.0, 0.0, false);
        assert!(shapes.batches().iter().all(|b| b.blend != Blend::Erase));
    }

    #[test]
    fn a_skip_gives_the_window_back_as_it_fades() {
        let half = covered(&drawn(IntroKind::Rifts, 0.2, 0.5, true), Blend::Erase).1;
        let full = covered(&drawn(IntroKind::Rifts, 0.2, 0.0, true), Blend::Erase).1;
        assert!((half - full / 2.0).abs() < 1e-4);
    }

    #[test]
    fn out_of_black_it_is_one_quad_that_clears() {
        let shapes = drawn(IntroKind::FadeIn, 0.0, 0.0, true);
        assert_eq!((shapes.len(), shapes.vertices()[0].colour[3]), (1, 1.0));
        let later = drawn(IntroKind::FadeIn, 0.9, 0.0, true);
        assert!(later.vertices()[0].colour[3] < 0.1);
    }
}
