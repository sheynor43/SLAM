//! Drawing helpers shared by the results screen B and its miss browser (ADR-0248): panels,
//! rings, arcs, segments and texts in one place, faded by the layer's opacity.

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Gradient, Shape, ShapeBatch};
use slam_render::sprite::SpriteBatch;
use slam_text::GlyphCache;

use crate::menu::Rect;
use crate::menu::view::Line;
use crate::settings_screen::icons::{Icon, push_icon};
use crate::theme::{Theme, faded};

/// Placeholders the application puts in the screen's labels in place of Fluent arguments:
/// the view writes the numbers into them.
pub const ARG1: char = '\u{1}';
pub const ARG2: char = '\u{2}';

/// `template` with [`ARG1`] and [`ARG2`] replaced, into `out` (cleared first).
pub fn fill_template(out: &mut String, template: &str, first: &str, second: &str) {
    out.clear();
    for c in template.chars() {
        match c {
            ARG1 => out.push_str(first),
            ARG2 => out.push_str(second),
            c => out.push(c),
        }
    }
}

/// The pen: batches, the white texel, the theme, the scale and the opacity.
pub struct Pen<'a> {
    pub shapes: &'a mut ShapeBatch,
    pub text: &'a mut SpriteBatch,
    pub glyphs: &'a mut GlyphCache,
    pub white: AtlasRegion,
    pub theme: &'a Theme,
    /// Pixels per reference unit.
    pub s: f32,
    /// The layer's opacity.
    pub alpha: f32,
}

impl Pen<'_> {
    fn shape(&self, position: [f32; 2], size: [f32; 2], colour: Color) -> Shape {
        Shape::new(
            self.white.texture,
            self.white.uv,
            position,
            size,
            faded(colour, self.alpha),
        )
    }

    /// A rounded rectangle, `radius` in reference units.
    pub fn rect(&mut self, r: &Rect, colour: Color, radius: f32) {
        if r.width <= 0.0 || r.height <= 0.0 {
            return;
        }
        let shape = Shape {
            radius: (radius * self.s).min(r.width.min(r.height) / 2.0),
            ..self.shape([r.x, r.y], [r.width, r.height], colour)
        };
        self.shapes.push_shape(&shape);
    }

    /// `uv` of `texture` over `r`, tinted by `colour`, with rounded corners: the miss
    /// preview's picture (ADR-0249).
    pub fn image(
        &mut self,
        r: &Rect,
        texture: slam_render::textures::TextureId,
        uv: slam_render::atlas::UvRect,
        colour: Color,
        radius: f32,
    ) {
        if r.width <= 0.0 || r.height <= 0.0 {
            return;
        }
        let shape = Shape {
            radius: (radius * self.s).min(r.width.min(r.height) / 2.0),
            ..Shape::new(
                texture,
                uv,
                [r.x, r.y],
                [r.width, r.height],
                faded(colour, self.alpha),
            )
        };
        self.shapes.push_shape(&shape);
    }

    /// A rectangle running from `colour` at the top to `bottom` at the bottom.
    pub fn gradient(&mut self, r: &Rect, colour: Color, bottom: Color) {
        if r.width <= 0.0 || r.height <= 0.0 {
            return;
        }
        let shape = Shape {
            gradient: Some(Gradient::Vertical(faded(bottom, self.alpha))),
            ..self.shape([r.x, r.y], [r.width, r.height], colour)
        };
        self.shapes.push_shape(&shape);
    }

    /// A panel of the screen: its soft shadow and its fill, `radius` in reference units.
    pub fn panel(&mut self, r: &Rect, colour: Color, radius: f32) {
        let shape = Shape {
            radius: radius * self.s,
            ..self.shape([r.x, r.y], [r.width, r.height], colour)
        };
        // The shadow is the theme's, in its own reference units.
        let theme_scale = self.s * 1080.0 / self.theme.reference_height.max(1.0);
        crate::widgets::push_shadow(self.shapes, &shape, self.theme, theme_scale, self.alpha);
        self.shapes.push_shape(&shape);
    }

    /// A ring of `stroke` pixels inside the circle of `radius` pixels about `centre`.
    pub fn ring(&mut self, centre: [f32; 2], radius: f32, stroke: f32, colour: Color) {
        let shape = Shape {
            radius,
            outline: stroke,
            ..self.shape(
                [centre[0] - radius, centre[1] - radius],
                [2.0 * radius, 2.0 * radius],
                colour,
            )
        };
        self.shapes.push_shape(&shape);
    }

    /// A filled circle.
    pub fn dot(&mut self, centre: [f32; 2], radius: f32, colour: Color) {
        let shape = Shape {
            radius,
            ..self.shape(
                [centre[0] - radius, centre[1] - radius],
                [2.0 * radius, 2.0 * radius],
                colour,
            )
        };
        self.shapes.push_shape(&shape);
    }

    /// A soft glow of `width` pixels about the circle of `radius`.
    pub fn glow(&mut self, centre: [f32; 2], radius: f32, width: f32, colour: Color) {
        let shape = Shape {
            radius,
            glow: width,
            ..self.shape(
                [centre[0] - radius, centre[1] - radius],
                [2.0 * radius, 2.0 * radius],
                colour,
            )
        };
        self.shapes.push_shape(&shape);
    }

    /// A straight stroke from `from` to `to`, `thickness` pixels wide with flat ends.
    pub fn segment(&mut self, from: [f32; 2], to: [f32; 2], thickness: f32, colour: Color) {
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let length = (dx * dx + dy * dy).sqrt();
        if length <= 0.0 {
            return;
        }
        // A shape turned into place, not a sprite: a turned shape keeps its edge smooth, a
        // sprite's edge is a hard stair on a real display (ADR-0249).
        let first = self.shapes.len();
        let shape = self.shape(
            [from[0], from[1] - thickness / 2.0],
            [length, thickness],
            colour,
        );
        self.shapes.push_shape(&shape);
        let map = slam_render::sprite::Affine::about(from, 1.0, dy.atan2(dx), [0.0, 0.0]);
        self.shapes.transform_from(first, &map, [1.0; 4]);
    }

    /// A dashed vertical line.
    pub fn dashed(&mut self, x: f32, top: f32, bottom: f32, colour: Color) {
        let dash = 4.0 * self.s;
        let mut y = top;
        while y < bottom {
            let end = (y + dash).min(bottom);
            self.rect(
                &Rect {
                    x: x - 0.5 * self.s.max(1.0),
                    y,
                    width: self.s.max(1.0),
                    height: end - y,
                },
                colour,
                0.0,
            );
            y += 2.0 * dash;
        }
    }

    /// An arc of a circle of `radius` about `centre`, `stroke` pixels wide, from `from` to
    /// `to` turns clockwise from the top. Round ends with `caps`.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(
        &mut self,
        centre: [f32; 2],
        radius: f32,
        stroke: f32,
        from: f32,
        to: f32,
        colour: Color,
        caps: bool,
    ) {
        if to <= from || radius <= 0.0 {
            return;
        }
        let point = |turn: f32| {
            let angle = std::f32::consts::TAU * turn;
            [
                centre[0] + radius * angle.sin(),
                centre[1] - radius * angle.cos(),
            ]
        };
        let length = std::f32::consts::TAU * radius * (to - from);
        let steps = ((length / (4.0 * self.s.max(0.5))).ceil() as usize).clamp(1, 256);
        let mut previous = point(from);
        for k in 1..=steps {
            let next = point(from + (to - from) * k as f32 / steps as f32);
            // A little over the step's length so that neighbours overlap without seams.
            let (dx, dy) = (next[0] - previous[0], next[1] - previous[1]);
            let reach = 0.6 / (dx * dx + dy * dy).sqrt().max(1e-3);
            self.segment(
                [previous[0] - dx * reach, previous[1] - dy * reach],
                [next[0] + dx * reach, next[1] + dy * reach],
                stroke,
                colour,
            );
            previous = next;
        }
        if caps {
            self.dot(point(from), stroke / 2.0, colour);
            self.dot(point(to), stroke / 2.0, colour);
        }
    }

    /// Draws `line` with its top left at `at`.
    pub fn line(&mut self, line: &Line, at: [f32; 2], colour: Color) {
        crate::text::push_text(
            self.text,
            &line.layout,
            at,
            faded(colour, self.alpha),
            self.glyphs,
            self.theme,
        );
    }

    /// Draws `line` from `x`, centred on `centre_y`.
    pub fn left(&mut self, line: &Line, x: f32, centre_y: f32, colour: Color) {
        self.line(line, [x, centre_y - line.layout.height() / 2.0], colour);
    }

    /// Draws `line` ending at `right`, centred on `centre_y`.
    pub fn right(&mut self, line: &Line, right: f32, centre_y: f32, colour: Color) {
        self.line(
            line,
            [
                right - line.layout.width(),
                centre_y - line.layout.height() / 2.0,
            ],
            colour,
        );
    }

    /// Draws `line` centred on `centre`.
    pub fn centred(&mut self, line: &Line, centre: [f32; 2], colour: Color) {
        self.line(
            line,
            [
                centre[0] - line.layout.width() / 2.0,
                centre[1] - line.layout.height() / 2.0,
            ],
            colour,
        );
    }

    /// An icon of `side` pixels centred on `centre`.
    pub fn icon(&mut self, icon: Icon, centre: [f32; 2], side: f32, colour: Color) {
        let rect = Rect {
            x: centre[0] - side / 2.0,
            y: centre[1] - side / 2.0,
            width: side,
            height: side,
        };
        push_icon(
            self.text,
            self.glyphs,
            &rect,
            1.0,
            faded(colour, self.alpha),
            icon,
            self.theme,
        );
    }
}
