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

/// A record of where the pen put its rectangles and texts, kept only while a test asks
/// for it: the layout audit finds texts that leave their box or run into each other.
#[doc(hidden)]
pub mod audit {
    use std::cell::RefCell;

    use crate::menu::Rect;

    /// One drawn item, in drawing order.
    #[derive(Clone, Debug)]
    pub enum Item {
        Rect(Rect),
        /// The line's box, its ink (cap height to baseline, and the descent where a
        /// letter goes below it) and its text.
        Text(Rect, Rect, String),
    }

    thread_local! {
        static ITEMS: RefCell<Option<Vec<Item>>> = const { RefCell::new(None) };
    }

    /// Starts recording on this thread.
    pub fn start() {
        ITEMS.with(|i| *i.borrow_mut() = Some(Vec::new()));
    }

    /// Stops recording and returns what was drawn.
    pub fn take() -> Vec<Item> {
        ITEMS.with(|i| i.borrow_mut().take()).unwrap_or_default()
    }

    /// How many items are recorded; 0 when not recording.
    pub(crate) fn len() -> usize {
        ITEMS.with(|i| i.borrow().as_ref().map_or(0, Vec::len))
    }

    /// Moves the items from the `first`-th on by `map`, as a drawn part is moved into
    /// place: each box becomes the box around its moved corners.
    pub(crate) fn place_from(first: usize, map: &slam_render::sprite::Affine) {
        let moved = |r: &Rect| {
            let corners = [
                [r.x, r.y],
                [r.x + r.width, r.y],
                [r.x, r.y + r.height],
                [r.x + r.width, r.y + r.height],
            ]
            .map(|p| map.apply(p));
            let x0 = corners.iter().map(|p| p[0]).fold(f32::MAX, f32::min);
            let y0 = corners.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
            let x1 = corners.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
            let y1 = corners.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
            Rect {
                x: x0,
                y: y0,
                width: x1 - x0,
                height: y1 - y0,
            }
        };
        ITEMS.with(|i| {
            if let Some(items) = i.borrow_mut().as_mut() {
                for item in items.iter_mut().skip(first) {
                    match item {
                        Item::Rect(r) => *r = moved(r),
                        Item::Text(r, ink, _) => {
                            *r = moved(r);
                            *ink = moved(ink);
                        }
                    }
                }
            }
        });
    }

    pub(super) fn note(item: impl FnOnce() -> Item) {
        ITEMS.with(|i| {
            if let Some(items) = i.borrow_mut().as_mut() {
                items.push(item());
            }
        });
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
    /// What is drawn is cut to this box when set: the marks over the miss preview stay in
    /// its frame however far it is zoomed.
    pub clip: Option<Rect>,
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

    /// Cuts the shapes from the `first`-th on to [`Self::clip`].
    fn cut(&mut self, first: usize) {
        if let Some(c) = self.clip {
            self.shapes.clip_x_from(first, c.x, c.x + c.width);
            self.shapes.clip_y_from(first, c.y, c.y + c.height);
        }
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
        let first = self.shapes.len();
        self.shapes.push_shape(&shape);
        self.cut(first);
        audit::note(|| audit::Item::Rect(*r));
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

    /// A rectangle running from `colour` at its left to `right` at its right.
    pub fn gradient_across(&mut self, r: &Rect, colour: Color, right: Color) {
        let shape = Shape {
            gradient: Some(Gradient::Horizontal(faded(right, self.alpha))),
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
        audit::note(|| audit::Item::Rect(*r));
    }

    /// A rounded rectangle leaning by `shear` (the top's shift right per pixel of height)
    /// about its middle line, with the panel's soft shadow when `shadow`: lazer's sheared
    /// panels (ADR-0307). `radius` in reference units.
    pub fn slant(&mut self, r: &Rect, colour: Color, radius: f32, shear: f32, shadow: bool) {
        if r.width <= 0.0 || r.height <= 0.0 {
            return;
        }
        let shape = Shape {
            radius: (radius * self.s).min(r.width.min(r.height) / 2.0),
            skew: shear.atan(),
            ..self.shape([r.x, r.y], [r.width, r.height], colour)
        };
        if shadow {
            let theme_scale = self.s * 1080.0 / self.theme.reference_height.max(1.0);
            crate::widgets::push_shadow(self.shapes, &shape, self.theme, theme_scale, self.alpha);
        }
        self.shapes.push_shape(&shape);
        audit::note(|| audit::Item::Rect(*r));
    }

    /// A rounded rectangle leaning by `shear`, without a shadow: an outline `outline`
    /// pixels wide inside its edge (0 fills), and a gradient from `colour` to the other end
    /// when given (ADR-0311). `radius` in reference units.
    pub fn slant_with(
        &mut self,
        r: &Rect,
        colour: Color,
        radius: f32,
        shear: f32,
        outline: f32,
        gradient: Option<Gradient>,
    ) {
        if r.width <= 0.0 || r.height <= 0.0 {
            return;
        }
        let gradient = gradient.map(|g| match g {
            Gradient::Horizontal(c) => Gradient::Horizontal(faded(c, self.alpha)),
            Gradient::Vertical(c) => Gradient::Vertical(faded(c, self.alpha)),
        });
        let shape = Shape {
            radius: (radius * self.s).min(r.width.min(r.height) / 2.0),
            skew: shear.atan(),
            outline,
            gradient,
            ..self.shape([r.x, r.y], [r.width, r.height], colour)
        };
        self.shapes.push_shape(&shape);
    }

    /// A five-pointed star filling the square `r`, its gradient from `colour` to the other
    /// end when given: the star of a star rating's pill (ADR-0313).
    pub fn star(&mut self, r: &Rect, colour: Color, gradient: Option<Gradient>) {
        if r.width <= 0.0 || r.height <= 0.0 {
            return;
        }
        let gradient = gradient.map(|g| match g {
            Gradient::Horizontal(c) => Gradient::Horizontal(faded(c, self.alpha)),
            Gradient::Vertical(c) => Gradient::Vertical(faded(c, self.alpha)),
        });
        let shape = Shape {
            kind: slam_render::shape::ShapeKind::Star,
            gradient,
            ..self.shape([r.x, r.y], [r.width, r.height], colour)
        };
        let first = self.shapes.len();
        self.shapes.push_shape(&shape);
        self.cut(first);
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
        let first = self.shapes.len();
        self.shapes.push_shape(&shape);
        self.cut(first);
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
        let first = self.shapes.len();
        self.shapes.push_shape(&shape);
        self.cut(first);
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
        let first = self.shapes.len();
        self.shapes.push_shape(&shape);
        self.cut(first);
    }

    /// A straight stroke from `from` to `to`, `thickness` pixels wide with flat ends.
    pub fn segment(&mut self, from: [f32; 2], to: [f32; 2], thickness: f32, colour: Color) {
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let length = (dx * dx + dy * dy).sqrt();
        if length <= 0.0 {
            return;
        }
        // A turned piece cannot be cut straight: one that leaves the box goes. The arcs'
        // pieces are a few pixels long, so the cut still reads as the box's edge.
        if let Some(c) = self.clip {
            let room = thickness / 2.0;
            let inside = |p: [f32; 2]| {
                p[0] >= c.x + room
                    && p[0] <= c.x + c.width - room
                    && p[1] >= c.y + room
                    && p[1] <= c.y + c.height - room
            };
            if !inside(from) || !inside(to) {
                return;
            }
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
        if let Some(c) = self.clip
            && (at[0] < c.x
                || at[1] < c.y
                || at[0] + line.layout.width() > c.x + c.width
                || at[1] + line.layout.height() > c.y + c.height)
        {
            return;
        }
        audit::note(|| {
            let size = line.layout.font_size();
            let lines = line.layout.lines();
            let first = lines.first().map_or(0.0, |l| l.baseline);
            let last = lines.last().map_or(0.0, |l| l.baseline);
            let descends = line
                .text
                .chars()
                .any(|c| "gjpqyQ()[]{}|,;@_рудфцщзДЦЩ".contains(c));
            let top = at[1] + first - 0.72 * size;
            let bottom = at[1] + last + if descends { 0.21 * size } else { 0.0 };
            audit::Item::Text(
                Rect {
                    x: at[0],
                    y: at[1],
                    width: line.layout.width(),
                    height: line.layout.height(),
                },
                Rect {
                    x: at[0],
                    y: top,
                    width: line.layout.width(),
                    height: bottom - top,
                },
                line.text.clone(),
            )
        });
        crate::text::push_text(
            self.text,
            &line.layout,
            at,
            faded(colour, self.alpha),
            self.glyphs,
            self.theme,
        );
    }

    /// The height from the top of `line`'s box to its first baseline.
    pub fn baseline(line: &Line) -> f32 {
        line.layout
            .lines()
            .first()
            .map_or(line.layout.height(), |l| l.baseline)
    }

    /// A tile's two lines, `label` over `value`, from `x`: the block from the label's cap
    /// height to the value's baseline centred in `tile`. Returns the value's baseline.
    pub fn pair(
        &mut self,
        tile: &Rect,
        x: f32,
        label: (&Line, Color),
        value: (&Line, Color),
    ) -> f32 {
        self.pair_spaced(tile, x, label, value, 0.5)
    }

    /// [`Pen::pair`] with `gap` label sizes between the label and the value.
    pub fn pair_spaced(
        &mut self,
        tile: &Rect,
        x: f32,
        (label, label_colour): (&Line, Color),
        (value, value_colour): (&Line, Color),
        gap: f32,
    ) -> f32 {
        let [label_base, value_base] = pair_baselines(
            tile,
            label.layout.font_size(),
            value.layout.font_size(),
            gap,
        );
        self.line(label, [x, label_base - Self::baseline(label)], label_colour);
        self.line(value, [x, value_base - Self::baseline(value)], value_colour);
        value_base
    }

    /// Draws `line` centred on `centre` by its cap height, not its box: a label in a chip
    /// or a button sits in the middle whatever the font's leading.
    pub fn centred_cap(&mut self, line: &Line, centre: [f32; 2], colour: Color) {
        let base = centre[1] + 0.36 * line.layout.font_size();
        self.line(
            line,
            [
                centre[0] - line.layout.width() / 2.0,
                base - Self::baseline(line),
            ],
            colour,
        );
    }

    /// A chip around `line`: `pad` pixels either side, as tall as the text needs with room
    /// above and below, its middle at `centre_y`, from `x`.
    pub fn chip_rect(line: &Line, x: f32, centre_y: f32, pad: f32) -> Rect {
        let height = 1.85 * line.layout.font_size();
        Rect {
            x,
            y: centre_y - height / 2.0,
            width: line.layout.width() + 2.0 * pad,
            height,
        }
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

/// The baselines of [`Pen::pair_spaced`]: the block from the label's cap height to the
/// value's baseline has the same room over and under it.
pub(crate) fn pair_baselines(tile: &Rect, label: f32, value: f32, gap: f32) -> [f32; 2] {
    const CAP: f32 = 0.72;
    let block = CAP * label + gap * label + CAP * value;
    let top = tile.y + (tile.height - block) / 2.0;
    [top + CAP * label, top + block]
}
