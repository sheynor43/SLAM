//! Interface shapes (ADR-0116): rounded, optionally skewed rectangles, filled or
//! outlined, tinting a texture region, with a sweeping sheen or a pulsing glow (ADR-0123), drawn
//! by `shaders/ui_shape.wgsl` through a [`SpriteRenderer`](crate::sprite::SpriteRenderer)
//! made with [`SHAPE_LAYOUT`]. A [`ShapeBatch`] also takes plain [`Sprite`]s (square
//! corners, no effects), so a screen draws everything but its text into one batch, in
//! order.

use std::mem::size_of;

use crate::atlas::UvRect;
use crate::hal::{Blend, Color, VertexAttribute, VertexFormat, VertexLayout};
use crate::sprite::{Affine, Batch, PushSprite, QuadSource, Sprite, Tint, extend_batches};
use crate::textures::TextureId;

/// One corner of a shape, as `shaders/ui_shape.wgsl` reads it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeVertex {
    /// Pixels of the target, origin top left, y down.
    pub position: [f32; 2],
    /// sRGB-encoded, straight alpha (ADR-0020).
    pub colour: [f32; 4],
    pub uv: [f32; 2],
    /// Pixels from the shape's centre before the skew.
    pub local: [f32; 2],
    /// Half the shape's width and height in pixels.
    pub half_size: [f32; 2],
    /// Corner radius; outline width (0: filled; negative: glow width); the packed effect
    /// word (sheen strength or glow pulse depth, pattern strength and seed, see
    /// [`pack_effects`]); phase in cycles.
    pub params: [f32; 4],
}

const _: () = assert!(size_of::<ShapeVertex>() == 64);

pub const SHAPE_ATTRIBUTES: [VertexAttribute; 6] = [
    VertexAttribute {
        location: 0,
        format: VertexFormat::Float32x2,
        offset: 0,
    },
    VertexAttribute {
        location: 1,
        format: VertexFormat::Float32x4,
        offset: 8,
    },
    VertexAttribute {
        location: 2,
        format: VertexFormat::Float32x2,
        offset: 24,
    },
    VertexAttribute {
        location: 3,
        format: VertexFormat::Float32x2,
        offset: 32,
    },
    VertexAttribute {
        location: 4,
        format: VertexFormat::Float32x2,
        offset: 40,
    },
    VertexAttribute {
        location: 5,
        format: VertexFormat::Float32x4,
        offset: 48,
    },
];

pub const SHAPE_LAYOUT: VertexLayout<'static> = VertexLayout {
    stride: size_of::<ShapeVertex>() as u32,
    attributes: &SHAPE_ATTRIBUTES,
};

/// What a [`Shape`] outlines (ADR-0136): the shader's `kind`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShapeKind {
    /// A rounded rectangle.
    #[default]
    Rect = 0,
    /// A rounded rectangle that draws only its pattern, in its colour: a layer of floating
    /// triangles over another shape. Without a pattern it is how a [`Shape::band`] is drawn.
    PatternLayer = 1,
    /// A five-pointed star, point up, filling the smaller side.
    Star = 2,
    /// The menu pointer: an arrowhead with its tip at the top centre and a notch at the
    /// bottom; the radius rounds it.
    Arrow = 3,
}

impl ShapeKind {
    fn from_bits(bits: u32) -> ShapeKind {
        match bits & 3 {
            0 => ShapeKind::Rect,
            1 => ShapeKind::PatternLayer,
            2 => ShapeKind::Star,
            _ => ShapeKind::Arrow,
        }
    }
}

/// Seeds a pattern takes: [`pack_effects`] keeps the low 6 bits.
pub const PATTERN_SEEDS: u8 = 64;

/// Packs the effect strengths into one `f32` (`params[2]`): 8 bits each of the sheen (or
/// glow pulse) and the pattern's strength (ADR-0131), 6 bits of the pattern's seed and 2 of
/// the shape's kind (ADR-0136), so the vertex stays 64 bytes. The result is an integer
/// below 2^24, exact in an `f32`; the shader reads it flat, without interpolation.
pub fn pack_effects(sheen: f32, pattern: f32, seed: u8, kind: ShapeKind) -> f32 {
    let quantise = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    (quantise(sheen)
        | quantise(pattern) << 8
        | u32::from(seed % PATTERN_SEEDS) << 16
        | (kind as u32) << 22) as f32
}

/// The inverse of [`pack_effects`]: the sheen, the pattern's strength, its seed and the
/// shape's kind.
pub fn unpack_effects(word: f32) -> (f32, f32, u8, ShapeKind) {
    let bits = word as u32;
    (
        (bits & 255) as f32 / 255.0,
        (bits >> 8 & 255) as f32 / 255.0,
        (bits >> 16 & 63) as u8,
        ShapeKind::from_bits(bits >> 22),
    )
}

/// A shape's colour running to another across it (ADR-0136): from [`Shape::colour`] at the
/// left (top) edge to this one at the right (bottom) edge, before the skew.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gradient {
    Horizontal(Color),
    Vertical(Color),
}

/// Pixels the quad reaches past the shape on every side, so the shader can smooth the
/// edge outside it.
pub const EDGE_MARGIN: f32 = 1.0;

/// A rounded rectangle, sheared along x by `skew`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    /// Top-left corner of the unskewed rectangle, in target pixels.
    pub position: [f32; 2],
    pub size: [f32; 2],
    /// Corner radius in pixels, up to half the smaller side.
    pub radius: f32,
    /// Shear in radians: positive leans the top to the right (`/`), about the centre
    /// line, so the shape's centre stays put.
    pub skew: f32,
    /// Width of the outline in pixels, inside the edge; 0 fills.
    pub outline: f32,
    /// Multiplies the texture; sRGB-encoded, straight alpha.
    pub colour: Color,
    pub texture: TextureId,
    pub uv: UvRect,
    pub blend: Blend,
    /// A fill's sheen strength, or a glow's pulse depth, 0 to 1 (0: none).
    pub sheen: f32,
    /// Where the sheen's sweep or the glow's pulse is, in cycles; the batch's drift is
    /// added (ADR-0123).
    pub phase: f32,
    /// Width in pixels of a soft glow outside the edge: then the shape is only that glow,
    /// pulsing by `sheen` (0: none).
    pub glow: f32,
    /// The glow is a drop shadow, a CSS `box-shadow` without spread: `glow` is its blur
    /// radius (a Gaussian of sigma `glow / 2` about the edge), the shape is the dropped
    /// outline and `phase` is how far (pixels) it dropped. It fills under the shape too, and
    /// is left out where the undropped shape is, so a translucent body does not show it.
    pub shadow: bool,
    /// Strength, 0 to 1, of the pattern of triangles and circles floating up the fill
    /// (ADR-0131); 0: none, and the shader skips it. Rises faster the stronger it is.
    pub pattern: f32,
    /// Makes this shape's pattern differ from its neighbours' (low 6 bits).
    pub pattern_seed: u8,
    /// What the shape outlines (ADR-0136).
    pub kind: ShapeKind,
    /// The colour across the shape, if not even (ADR-0136).
    pub gradient: Option<Gradient>,
    /// Width in pixels of a band along the shape's left edge, inside it: then the shape is
    /// only that band, an accent strip that follows the rounded corners and the skew (a
    /// difficulty's colour on its card, a notification's kind). 0: none. Takes the place of
    /// the outline, the pattern and the kind (the band is a rounded rectangle's); a glow
    /// ignores it. A gradient or texture still spans the whole shape.
    pub band: f32,
    /// The texture stays upright on a skewed shape: `uv` spans the shape's bounding box
    /// and the skewed edges cut it, instead of the texture leaning with the shape
    /// (thumbnails, ADR-0167).
    pub upright: bool,
}

impl Shape {
    /// A filled, unskewed, square-cornered shape tinting `uv` of `texture` (the white
    /// texel for a plain fill) with `colour`, without effects.
    pub const fn new(
        texture: TextureId,
        uv: UvRect,
        position: [f32; 2],
        size: [f32; 2],
        colour: Color,
    ) -> Self {
        Self {
            position,
            size,
            radius: 0.0,
            skew: 0.0,
            outline: 0.0,
            colour,
            texture,
            uv,
            blend: Blend::Alpha,
            sheen: 0.0,
            phase: 0.0,
            glow: 0.0,
            shadow: false,
            pattern: 0.0,
            upright: false,
            pattern_seed: 0,
            kind: ShapeKind::Rect,
            gradient: None,
            band: 0.0,
        }
    }

    /// Horizontal shift of the top edge from the bottom edge.
    pub fn skew_offset(&self) -> f32 {
        self.size[1] * self.skew.tan()
    }

    /// Whether the target point `p` is inside the shape (square corners, sheared): what
    /// a mouse hit tests.
    pub fn contains(&self, p: [f32; 2]) -> bool {
        let [x, y] = self.position;
        let [w, h] = self.size;
        if p[1] < y || p[1] > y + h {
            return false;
        }
        let shift = (y + h * 0.5 - p[1]) * self.skew.tan();
        let px = p[0] - shift;
        px >= x && px <= x + w
    }
}

/// The vertex a fraction `t` of the way from `a` to `b` along a quad's edge: what
/// varies along the quad does, what the shape owns does not.
fn lerp_shape_vertex(a: &ShapeVertex, b: &ShapeVertex, t: f32) -> ShapeVertex {
    // The ends exactly: an edge the band does not cut stays where it was, to the bit.
    if t <= 0.0 {
        return *a;
    }
    if t >= 1.0 {
        return *b;
    }
    let mix = |x: f32, y: f32| x + (y - x) * t;
    ShapeVertex {
        position: [
            mix(a.position[0], b.position[0]),
            mix(a.position[1], b.position[1]),
        ],
        colour: std::array::from_fn(|i| mix(a.colour[i], b.colour[i])),
        uv: [mix(a.uv[0], b.uv[0]), mix(a.uv[1], b.uv[1])],
        local: [mix(a.local[0], b.local[0]), mix(a.local[1], b.local[1])],
        ..*a
    }
}

/// [`lerp_shape_vertex`] without the clamp: a point on the line through `a` and `b`.
fn extend_shape_vertex(a: &ShapeVertex, b: &ShapeVertex, t: f32) -> ShapeVertex {
    let mix = |x: f32, y: f32| x + (y - x) * t;
    ShapeVertex {
        position: [
            mix(a.position[0], b.position[0]),
            mix(a.position[1], b.position[1]),
        ],
        colour: std::array::from_fn(|i| mix(a.colour[i], b.colour[i])),
        uv: [mix(a.uv[0], b.uv[0]), mix(a.uv[1], b.uv[1])],
        local: [mix(a.local[0], b.local[0]), mix(a.local[1], b.local[1])],
        ..*a
    }
}

/// A frame's interface quads in draw order: shapes and plain sprites. Reuse it across
/// frames with [`ShapeBatch::clear`].
#[derive(Debug, Default)]
pub struct ShapeBatch {
    vertices: Vec<ShapeVertex>,
    batches: Vec<Batch>,
    /// Added to every shape's phase: the cycles the frame is at.
    drift: f32,
}

impl ShapeBatch {
    pub fn new() -> Self {
        Self::default()
    }

    /// Room for `quads` quads before the first frame grows the buffers.
    pub fn with_capacity(quads: usize) -> Self {
        Self {
            vertices: Vec::with_capacity(quads * 4),
            batches: Vec::with_capacity(quads),
            drift: 0.0,
        }
    }

    /// Sets the cycles added to the phase of the shapes recorded from now on: the frame
    /// sets it from the interface time, so screens need no clock. Kept by
    /// [`ShapeBatch::clear`].
    pub fn set_drift(&mut self, cycles: f32) {
        // Wrapped, so that a long session keeps the shader's precision.
        self.drift = cycles.rem_euclid(1024.0);
    }

    /// Forgets the quads, keeping the memory.
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.batches.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }

    /// Number of quads recorded.
    pub fn len(&self) -> usize {
        self.vertices.len() / 4
    }

    /// Corners, four per quad: top left, top right, bottom right, bottom left.
    pub fn vertices(&self) -> &[ShapeVertex] {
        &self.vertices
    }

    pub fn batches(&self) -> &[Batch] {
        &self.batches
    }

    /// Scales the quads from the `first`-th on by `scale` about `pivot`: a layer shrunk or
    /// grown after it was recorded. The shape's size, radius, outline and glow follow, so
    /// it stays the same shape; the skew angle and the colours are kept.
    pub fn scale_from(&mut self, first: usize, pivot: [f32; 2], scale: f32) {
        if scale == 1.0 {
            return;
        }
        for v in self.vertices.iter_mut().skip(first * 4) {
            v.position = [
                pivot[0] + (v.position[0] - pivot[0]) * scale,
                pivot[1] + (v.position[1] - pivot[1]) * scale,
            ];
            v.local = [v.local[0] * scale, v.local[1] * scale];
            v.half_size = [v.half_size[0] * scale, v.half_size[1] * scale];
            // Radius and edge width (outline or glow) are lengths.
            v.params[0] *= scale;
            v.params[1] *= scale;
            // A shadow's drop is a length too (its flag is the pattern strength of a glow).
            if v.params[1] < 0.0 && unpack_effects(v.params[2]).1 > 0.0 {
                v.params[3] *= scale;
            }
        }
    }

    /// Cuts the quads from the `first`-th on to the band `top..bottom` (pixels): the parts
    /// outside go and every vertex attribute follows along the quads' vertical edges, so a
    /// shape keeps its corners and its edge and is cut straight, as a scissor would. For
    /// rows of a list that scrolls under other parts of a panel. A quad wholly outside
    /// collapses to nothing; a quad that is not upright and not wholly inside goes too; an
    /// empty or invalid band (`top > bottom`, NaN) collapses them all. Call before
    /// [`scale_from`](Self::scale_from) and [`transform_from`](Self::transform_from) of the
    /// same quads.
    pub fn clip_y_from(&mut self, first: usize, top: f32, bottom: f32) {
        let valid = top <= bottom;
        for quad in self.vertices.as_chunks_mut::<4>().0.iter_mut().skip(first) {
            let (y0, y1) = (quad[0].position[1], quad[3].position[1]);
            let upright = quad[1].position[1] == y0 && quad[2].position[1] == y1;
            let (low, high) = quad.iter().fold((f32::MAX, f32::MIN), |(low, high), v| {
                (low.min(v.position[1]), high.max(v.position[1]))
            });
            if valid && low >= top && high <= bottom {
                continue;
            }
            if !valid || !upright || y1 == y0 || high <= top || low >= bottom {
                let at = quad[0].position;
                for corner in quad.iter_mut() {
                    corner.position = at;
                }
                continue;
            }
            let (c0, c1) = (y0.clamp(top, bottom), y1.clamp(top, bottom));
            let (t0, t1) = ((c0 - y0) / (y1 - y0), (c1 - y0) / (y1 - y0));
            let (top_left, top_right, bottom_right, bottom_left) =
                (quad[0], quad[1], quad[2], quad[3]);
            quad[0] = lerp_shape_vertex(&top_left, &bottom_left, t0);
            quad[3] = lerp_shape_vertex(&top_left, &bottom_left, t1);
            quad[1] = lerp_shape_vertex(&top_right, &bottom_right, t0);
            quad[2] = lerp_shape_vertex(&top_right, &bottom_right, t1);
        }
    }

    /// [`clip_y_from`](Self::clip_y_from) for the band `left..right`: the upright quads from
    /// the `first`-th on are cut to it along their horizontal edges, for the parts of a
    /// panel that slide sideways under its plate. Translations and uniform scales made
    /// before the call are fine (they keep a quad upright); turns are not. A quad skewed
    /// along x is first stood upright over its bounding box (its pixels outside the shape
    /// stay clear), then cut. A turned quad that is not wholly inside the band collapses, as
    /// does everything for an empty or NaN band.
    pub fn clip_x_from(&mut self, first: usize, left: f32, right: f32) {
        let valid = left <= right;
        for quad in self.vertices.as_chunks_mut::<4>().0.iter_mut().skip(first) {
            let (low, high) = quad.iter().fold((f32::MAX, f32::MIN), |(low, high), v| {
                (low.min(v.position[0]), high.max(v.position[0]))
            });
            if valid && low >= left && high <= right {
                continue;
            }
            let level = quad[0].position[1] == quad[1].position[1]
                && quad[3].position[1] == quad[2].position[1];
            let (top_span, bottom_span) = (
                quad[1].position[0] - quad[0].position[0],
                quad[2].position[0] - quad[3].position[0],
            );
            let skewed = quad[3].position[0] != quad[0].position[0]
                || quad[2].position[0] != quad[1].position[0];
            if valid && level && skewed && top_span != 0.0 && bottom_span != 0.0 {
                // The shape's attributes are affine in the position: carried along each
                // horizontal edge to the box's sides, they still describe it.
                let (top_left, top_right, bottom_right, bottom_left) =
                    (quad[0], quad[1], quad[2], quad[3]);
                let along = |a: &ShapeVertex, span: f32, x: f32| (x - a.position[0]) / span;
                quad[0] =
                    extend_shape_vertex(&top_left, &top_right, along(&top_left, top_span, low));
                quad[1] =
                    extend_shape_vertex(&top_left, &top_right, along(&top_left, top_span, high));
                quad[3] = extend_shape_vertex(
                    &bottom_left,
                    &bottom_right,
                    along(&bottom_left, bottom_span, low),
                );
                quad[2] = extend_shape_vertex(
                    &bottom_left,
                    &bottom_right,
                    along(&bottom_left, bottom_span, high),
                );
                // Exactly on the box's sides, whatever the rounding.
                for (corner, x) in quad.iter_mut().zip([low, high, high, low]) {
                    corner.position[0] = x;
                }
            }
            let (x0, x1) = (quad[0].position[0], quad[1].position[0]);
            let upright = quad[3].position[0] == x0 && quad[2].position[0] == x1;
            if !valid || !upright || x1 == x0 || high <= left || low >= right {
                let at = quad[0].position;
                for corner in quad.iter_mut() {
                    corner.position = at;
                }
                continue;
            }
            let (c0, c1) = (x0.clamp(left, right), x1.clamp(left, right));
            let (t0, t1) = ((c0 - x0) / (x1 - x0), (c1 - x0) / (x1 - x0));
            let (top_left, top_right, bottom_right, bottom_left) =
                (quad[0], quad[1], quad[2], quad[3]);
            quad[0] = lerp_shape_vertex(&top_left, &top_right, t0);
            quad[1] = lerp_shape_vertex(&top_left, &top_right, t1);
            quad[3] = lerp_shape_vertex(&bottom_left, &bottom_right, t0);
            quad[2] = lerp_shape_vertex(&bottom_left, &bottom_right, t1);
        }
    }

    /// Grades the colours of the items from the `first`-th on (ADR-0313).
    pub fn grade_from(&mut self, first: usize, grade: &crate::grade::Grade) {
        if grade.is_none() {
            return;
        }
        for v in self.vertices.iter_mut().skip(first * 4) {
            v.colour = grade.apply(v.colour);
        }
    }

    /// Moves the quads from the `first`-th on by `map` and multiplies their colours by
    /// `tint`, as [`SpriteBatch::transform_from`](crate::sprite::SpriteBatch::transform_from)
    /// does for sprites: a layer turned, moved or faded after it was recorded. Only the
    /// corners move; the shape's own pixels (`local`, size, radius) are kept, so the shape
    /// turns and scales with the corners and its edge stays smooth.
    pub fn transform_from(&mut self, first: usize, map: &Affine, tint: [f32; 4]) {
        let identity = map.is_identity();
        let tint = Tint::new(tint);
        for v in self.vertices.iter_mut().skip(first * 4) {
            if !identity {
                v.position = map.apply(v.position);
            }
            v.colour = tint.apply(v.colour);
        }
    }

    /// Records `shape` on top of what was recorded before. Empty shapes are skipped.
    pub fn push_shape(&mut self, shape: &Shape) {
        let [w, h] = shape.size;
        if !(w > 0.0 && h > 0.0) {
            return;
        }
        let glow = shape.glow.max(0.0);
        // A band is a pattern layer without a pattern, its width in the outline's place
        // (the shader draws the band there).
        let band = glow <= 0.0 && shape.band > 0.0;
        // A pattern layer whose pattern rounds to nothing draws nothing; left out, so only a
        // band takes that encoding.
        if !band
            && glow <= 0.0
            && shape.kind == ShapeKind::PatternLayer
            && unpack_effects(pack_effects(0.0, shape.pattern, 0, ShapeKind::Rect)).1 == 0.0
        {
            return;
        }
        self.extend(shape.texture, shape.blend, 1);
        let half = [w * 0.5, h * 0.5];
        let centre = [shape.position[0] + half[0], shape.position[1] + half[1]];
        let radius = shape.radius.clamp(0.0, half[0].min(half[1]));
        let shadow = shape.shadow && glow > 0.0;
        let edge = if glow > 0.0 {
            -glow
        } else if band {
            shape.band
        } else {
            shape.outline.max(0.0)
        };
        let Color { r, g, b, a } = shape.colour;
        let tan = shape.skew.tan();
        let UvRect { u0, v0, u1, v1 } = shape.uv;
        // The quad reaches EDGE_MARGIN (and the glow) past the shape; the texture
        // coordinates go on at the same rate, so the shape's own edges still take the
        // region's edges.
        // A shadow's Gaussian is cut at three sigma.
        let margin = EDGE_MARGIN + if shadow { glow * 1.5 } else { glow };
        let (mx, my) = (margin / w, margin / h);
        let params = [
            radius,
            edge,
            // A glow has no pattern; a shadow's flag takes the pattern's place.
            pack_effects(
                shape.sheen,
                if shadow {
                    1.0
                } else if glow > 0.0 || band {
                    0.0
                } else {
                    shape.pattern
                },
                shape.pattern_seed,
                if band {
                    ShapeKind::PatternLayer
                } else {
                    shape.kind
                },
            ),
            // A shadow's drop does not drift.
            if shadow {
                shape.phase
            } else {
                shape.phase + self.drift
            },
        ];
        // A gradient's corners take the colour where they are, a margin past the edges, so
        // that the interpolation across the quad is the gradient's within the shape.
        let corner_colour = |tx: f32, ty: f32| -> [f32; 4] {
            let (end, t) = match shape.gradient {
                None => return [r, g, b, a],
                Some(Gradient::Horizontal(end)) => (end, tx),
                Some(Gradient::Vertical(end)) => (end, ty),
            };
            let mix = |x: f32, y: f32| x + (y - x) * t;
            [mix(r, end.r), mix(g, end.g), mix(b, end.b), mix(a, end.a)]
        };
        // An upright texture runs across the bounding box of the skewed shape.
        let box_width = (w + (tan * h).abs()).max(f32::EPSILON);
        for (fx, fy) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
            let tx = if fx == 0.0 { -mx } else { 1.0 + mx };
            let ty = if fy == 0.0 { -my } else { 1.0 + my };
            let local = [(tx - 0.5) * w, (ty - 0.5) * h];
            let across = local[0] - local[1] * tan;
            let u = if shape.upright {
                0.5 + across / box_width
            } else {
                tx
            };
            self.vertices.push(ShapeVertex {
                position: [centre[0] + across, centre[1] + local[1]],
                colour: corner_colour(tx, ty),
                uv: [u0 + (u1 - u0) * u, v0 + (v1 - v0) * ty],
                local,
                half_size: half,
                params,
            });
        }
    }

    /// Records a filled shape with a solid accent at its left edge, measured in the
    /// shape's local pixels. Both fills use the same signed-distance contour. The two
    /// quads meet at the split, including their antialiasing and opacity (ADR-0240).
    pub fn push_shape_with_left_fill(&mut self, shape: &Shape, width: f32, accent: Color) {
        if width <= 0.0 || width.is_nan() {
            self.push_shape(shape);
            return;
        }
        if width >= shape.size[0] {
            self.push_shape(&Shape {
                colour: accent,
                gradient: None,
                ..*shape
            });
            return;
        }

        let first = self.vertices.len();
        self.push_shape(shape);
        if self.vertices.len() == first {
            return;
        }
        let [top_left, top_right, bottom_right, bottom_left]: [ShapeVertex; 4] = self.vertices
            [first..first + 4]
            .try_into()
            .expect("a shape is one quad");
        let cut = width - shape.size[0] * 0.5;
        let t = (cut - top_left.local[0]) / (top_right.local[0] - top_left.local[0]);
        let top = lerp_shape_vertex(&top_left, &top_right, t);
        let bottom = lerp_shape_vertex(&bottom_left, &bottom_right, t);
        self.vertices[first] = top;
        self.vertices[first + 3] = bottom;

        self.extend(shape.texture, shape.blend, 1);
        let colour = [accent.r, accent.g, accent.b, accent.a];
        self.vertices.extend(
            [top_left, top, bottom, bottom_left].map(|vertex| ShapeVertex { colour, ..vertex }),
        );
    }

    /// Records `sprite` as a plain quad: square corners, no effects, its own rotation and
    /// texture coordinates, like [`SpriteBatch::push`](crate::sprite::SpriteBatch::push).
    pub fn push(&mut self, sprite: &Sprite) {
        self.extend(sprite.texture, sprite.blend, 1);
        let [w, h] = sprite.size;
        let half = [w.abs() * 0.5, h.abs() * 0.5];
        let (sin, cos) = sprite.rotation.sin_cos();
        let Color { r, g, b, a } = sprite.colour;
        let UvRect { u0, v0, u1, v1 } = sprite.uv;
        let [ox, oy] = sprite.origin;
        let [px, py] = sprite.position;
        for (fx, fy) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
            let (x, y) = (w * fx - ox, h * fy - oy);
            // Inside the shape everywhere: the rounded-box distance stays negative, so
            // coverage is 1 and the quad draws like a sprite.
            self.vertices.push(ShapeVertex {
                position: [px + x * cos - y * sin, py + x * sin + y * cos],
                colour: [r, g, b, a],
                uv: [u0 + (u1 - u0) * fx, v0 + (v1 - v0) * fy],
                local: [0.0, 0.0],
                half_size: [half[0] + 1.0, half[1] + 1.0],
                params: [0.0; 4],
            });
        }
    }

    /// Records a plain quad with corners `corners` (target pixels), in order around it, and
    /// its own colour at each; all of it samples the middle of `uv` (the white texel).
    /// Repeating a corner makes a triangle. Its edges are not smoothed.
    pub fn push_quad_colours(
        &mut self,
        texture: TextureId,
        uv: UvRect,
        blend: Blend,
        corners: [[f32; 2]; 4],
        colours: [Color; 4],
    ) {
        self.extend(texture, blend, 1);
        let uv = [(uv.u0 + uv.u1) / 2.0, (uv.v0 + uv.v1) / 2.0];
        for (position, Color { r, g, b, a }) in corners.into_iter().zip(colours) {
            // Inside the shape everywhere, as in `push`.
            self.vertices.push(ShapeVertex {
                position,
                colour: [r, g, b, a],
                uv,
                local: [0.0, 0.0],
                half_size: [2.0, 2.0],
                params: [0.0; 4],
            });
        }
    }

    fn extend(&mut self, texture: TextureId, blend: Blend, quads: u32) {
        let quad = self.len() as u32;
        extend_batches(&mut self.batches, quad, texture, blend, quads);
    }
}

impl PushSprite for ShapeBatch {
    fn push_sprite(&mut self, sprite: &Sprite) {
        self.push(sprite);
    }
}

impl QuadSource for ShapeBatch {
    fn vertex_bytes(&self) -> &[u8] {
        // SAFETY: `ShapeVertex` is `repr(C)` of `f32`s only, without padding (64 bytes,
        // asserted above), so its memory is fully initialised bytes; `u8` has no
        // alignment requirement.
        unsafe {
            std::slice::from_raw_parts(
                self.vertices.as_ptr().cast::<u8>(),
                size_of_val(self.vertices.as_slice()),
            )
        }
    }

    fn quad_batches(&self) -> &[Batch] {
        &self.batches
    }

    fn quad_count(&self) -> u32 {
        self.len() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: TextureId = TextureId(1);

    fn shape(position: [f32; 2], size: [f32; 2]) -> Shape {
        Shape::new(WHITE, UvRect::FULL, position, size, Color::WHITE)
    }

    fn close(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4
    }

    #[test]
    fn scale_from_scales_only_the_later_shapes_about_the_pivot() {
        let mut batch = ShapeBatch::new();
        let kept = Shape {
            radius: 4.0,
            ..shape([0.0, 0.0], [10.0, 10.0])
        };
        batch.push_shape(&kept);
        batch.push_shape(&Shape {
            radius: 4.0,
            outline: 2.0,
            skew: 0.2,
            ..shape([10.0, 20.0], [40.0, 10.0])
        });
        let before = batch.vertices().to_vec();
        batch.scale_from(1, [10.0, 20.0], 2.0);
        let v = batch.vertices();
        assert_eq!(v[..4], before[..4]);
        // The pivot stays; other points move away from it.
        let (a, b) = (before[4], v[4]);
        assert!(close(
            b.position,
            [
                10.0 + (a.position[0] - 10.0) * 2.0,
                20.0 + (a.position[1] - 20.0) * 2.0
            ]
        ));
        assert!(close(b.local, [a.local[0] * 2.0, a.local[1] * 2.0]));
        assert!(close(
            b.half_size,
            [a.half_size[0] * 2.0, a.half_size[1] * 2.0]
        ));
        assert_eq!(b.params[0], a.params[0] * 2.0);
        assert_eq!(b.params[1], a.params[1] * 2.0);
        assert_eq!(b.params[2], a.params[2]);
        assert_eq!(b.colour, a.colour);
        batch.scale_from(0, [0.0, 0.0], 1.0);
        assert_eq!(batch.vertices()[4], b);
    }

    #[test]
    fn transform_from_moves_and_tints_only_the_later_shapes_keeping_their_own_pixels() {
        let mut batch = ShapeBatch::new();
        batch.push_shape(&shape([0.0, 0.0], [10.0, 10.0]));
        batch.push_shape(&Shape {
            radius: 4.0,
            ..shape([10.0, 20.0], [40.0, 10.0])
        });
        let before = batch.vertices().to_vec();
        let map = Affine {
            tx: 5.0,
            ty: -3.0,
            ..Affine::IDENTITY
        };
        batch.transform_from(1, &map, [1.0, 1.0, 1.0, 0.5]);
        let v = batch.vertices();
        assert_eq!(v[..4], before[..4]);
        for (a, b) in before[4..].iter().zip(&v[4..]) {
            assert!(close(
                b.position,
                [a.position[0] + 5.0, a.position[1] - 3.0]
            ));
            assert_eq!(b.local, a.local);
            assert_eq!(b.half_size, a.half_size);
            assert_eq!(b.params, a.params);
            assert_eq!(b.colour[3], a.colour[3] * 0.5);
        }
    }

    #[test]
    fn a_shape_reaches_the_margin_past_its_edges() {
        let mut batch = ShapeBatch::new();
        batch.push_shape(&Shape {
            radius: 50.0,
            ..shape([10.0, 20.0], [40.0, 10.0])
        });
        let v = batch.vertices();
        assert_eq!(v.len(), 4);
        assert!(close(v[0].position, [9.0, 19.0]));
        assert!(close(v[2].position, [51.0, 31.0]));
        assert!(close(v[0].local, [-21.0, -6.0]));
        assert!(close(v[0].half_size, [20.0, 5.0]));
        // The radius is held to half the smaller side.
        assert_eq!(v[0].params[0], 5.0);
        // The texture coordinates go on past the edges at the same rate.
        assert!(close(v[0].uv, [-1.0 / 40.0, -0.1]));
        assert!(close(v[2].uv, [1.0 + 1.0 / 40.0, 1.1]));
    }

    #[test]
    fn the_skew_shears_about_the_centre_line() {
        let mut batch = ShapeBatch::new();
        let skewed = Shape {
            skew: std::f32::consts::FRAC_PI_4,
            ..shape([0.0, 0.0], [20.0, 10.0])
        };
        batch.push_shape(&skewed);
        let v = batch.vertices();
        // Top corners 6 px right (5 px above the centre plus the margin), bottom 6 px
        // left; the local coordinates stay unsheared.
        assert!(close(v[0].position, [-1.0 + 6.0, -1.0]));
        assert!(close(v[3].position, [-1.0 - 6.0, 11.0]));
        assert!(close(v[0].local, [-11.0, -6.0]));
        assert!((skewed.skew_offset() - 10.0).abs() < 1e-4);
        assert!(skewed.contains([24.0, 0.5]));
        assert!(!skewed.contains([2.0, 0.5]));
        assert!(skewed.contains([-4.0, 9.5]));
        assert!(!skewed.contains([18.0, 9.5]));
        assert!(!skewed.contains([10.0, 10.5]));
    }

    #[test]
    fn shapes_and_sprites_share_batches_by_texture_and_blend() {
        let mut batch = ShapeBatch::new();
        batch.push_shape(&shape([0.0, 0.0], [4.0, 4.0]));
        batch.push(&Sprite::new(WHITE, UvRect::FULL, [0.0, 0.0], [4.0, 4.0]));
        batch.push(&Sprite::new(
            TextureId(2),
            UvRect::FULL,
            [0.0, 0.0],
            [4.0, 4.0],
        ));
        batch.push_shape(&Shape {
            blend: Blend::Additive,
            ..shape([0.0, 0.0], [4.0, 4.0])
        });
        // Empty shapes are skipped.
        batch.push_shape(&shape([0.0, 0.0], [0.0, 4.0]));
        assert_eq!(batch.len(), 4);
        let runs: Vec<_> = batch
            .batches()
            .iter()
            .map(|b| (b.first_quad, b.quads))
            .collect();
        assert_eq!(runs, [(0, 2), (2, 1), (3, 1)]);
        assert_eq!(batch.quad_count(), 4);
        assert_eq!(batch.vertex_bytes().len(), 4 * 4 * 64);
    }

    #[test]
    fn an_upright_texture_runs_with_the_screen_not_the_skew() {
        let mut batch = ShapeBatch::new();
        let skewed = Shape {
            skew: 0.5_f32.atan(),
            upright: true,
            ..shape([0.0, 0.0], [20.0, 10.0])
        };
        batch.push_shape(&skewed);
        let v = batch.vertices();
        // u grows with x at one rate on all four corners: the image does not lean.
        let rate = |a: &ShapeVertex, b: &ShapeVertex| {
            (b.uv[0] - a.uv[0]) / (b.position[0] - a.position[0])
        };
        let (top, bottom) = (rate(&v[0], &v[1]), rate(&v[3], &v[2]));
        assert!((top - bottom).abs() < 1e-6);
        assert!(
            (rate(&v[0], &v[3]) - top).abs() < 1e-6,
            "left edge runs at the same rate"
        );
    }

    #[test]
    fn the_drift_adds_to_the_phase() {
        let mut batch = ShapeBatch::new();
        batch.set_drift(1026.5);
        batch.clear();
        batch.push_shape(&Shape {
            phase: 0.25,
            ..shape([0.0, 0.0], [4.0, 4.0])
        });
        assert_eq!(batch.vertices()[0].params[3], 2.75);
    }

    #[test]
    fn a_glow_reaches_past_the_shape_and_marks_itself_negative() {
        let mut batch = ShapeBatch::new();
        batch.push_shape(&Shape {
            glow: 6.0,
            outline: 2.0,
            sheen: 0.4,
            ..shape([10.0, 10.0], [20.0, 10.0])
        });
        let v = batch.vertices();
        assert!(close(v[0].position, [3.0, 3.0]));
        assert_eq!(v[0].params[1], -6.0);
        assert_eq!(
            unpack_effects(v[0].params[2]),
            (102.0 / 255.0, 0.0, 0, ShapeKind::Rect)
        );
    }

    #[test]
    fn a_shadow_flags_itself_reaches_one_and_a_half_blurs_and_keeps_its_drop() {
        let mut batch = ShapeBatch::new();
        batch.set_drift(0.25);
        batch.push_shape(&Shape {
            glow: 8.0,
            shadow: true,
            phase: 3.0,
            ..shape([100.0, 100.0], [40.0, 20.0])
        });
        let v = batch.vertices();
        // The quad reaches the margin plus one and a half blurs past the shape.
        let reach = EDGE_MARGIN + 12.0;
        assert!(close(v[0].position, [100.0 - reach, 100.0 - reach]));
        assert_eq!(v[0].params[1], -8.0);
        // The pattern's byte flags a shadow; the drop is not drifted.
        assert_eq!(unpack_effects(v[0].params[2]).1, 1.0);
        assert_eq!(v[0].params[3], 3.0);
        // A layer scaled after it was recorded scales the drop with the blur.
        batch.scale_from(0, [0.0, 0.0], 2.0);
        assert_eq!(batch.vertices()[0].params[1], -16.0);
        assert_eq!(batch.vertices()[0].params[3], 6.0);
        // A plain glow is no shadow, and its phase drifts.
        let mut plain = ShapeBatch::new();
        plain.set_drift(0.25);
        plain.push_shape(&Shape {
            glow: 8.0,
            phase: 0.5,
            ..shape([100.0, 100.0], [40.0, 20.0])
        });
        assert_eq!(unpack_effects(plain.vertices()[0].params[2]).1, 0.0);
        assert_eq!(plain.vertices()[0].params[3], 0.75);
    }

    #[test]
    fn a_gradient_runs_across_the_shape_between_its_two_colours() {
        let mut batch = ShapeBatch::new();
        let end = Color {
            r: 0.0,
            g: 0.0,
            b: 1.0,
            a: 0.0,
        };
        batch.push_shape(&Shape {
            gradient: Some(Gradient::Horizontal(end)),
            ..shape([0.0, 0.0], [100.0, 10.0])
        });
        let v = batch.vertices();
        // The corners lie a margin past the edges; the colour there continues the line
        // from the left edge's colour to the right edge's.
        let margin = EDGE_MARGIN / 100.0;
        let left = v[0].colour;
        let right = v[1].colour;
        let at = |t: f32| left[3] + (right[3] - left[3]) * (t + margin) / (1.0 + 2.0 * margin);
        assert!((at(0.0) - 1.0).abs() < 1e-5, "{left:?} {right:?}");
        assert!(at(1.0).abs() < 1e-5);
        // A vertical one changes from top to bottom only.
        batch.clear();
        batch.push_shape(&Shape {
            gradient: Some(Gradient::Vertical(end)),
            ..shape([0.0, 0.0], [100.0, 10.0])
        });
        let v = batch.vertices();
        assert_eq!(v[0].colour, v[1].colour);
        assert_eq!(v[2].colour, v[3].colour);
        assert!(v[0].colour[3] > v[3].colour[3]);
    }

    #[test]
    fn a_band_is_a_pattern_layer_without_a_pattern_and_its_width_in_the_outlines_place() {
        let mut batch = ShapeBatch::new();
        batch.push_shape(&Shape {
            band: 6.0,
            outline: 2.0,
            pattern: 0.8,
            radius: 12.0,
            skew: -0.14,
            ..shape([0.0, 0.0], [300.0, 56.0])
        });
        let v = batch.vertices();
        // The band's width takes the outline's place; the pattern is left out.
        assert_eq!(v[0].params[1], 6.0);
        let (_, pattern, _, kind) = unpack_effects(v[0].params[2]);
        assert_eq!((pattern, kind), (0.0, ShapeKind::PatternLayer));
        // A glow keeps its own meaning: the band does not apply to it.
        batch.clear();
        batch.push_shape(&Shape {
            band: 6.0,
            glow: 10.0,
            ..shape([0.0, 0.0], [300.0, 56.0])
        });
        let v = batch.vertices();
        assert!(v[0].params[1] < 0.0);
        assert_eq!(unpack_effects(v[0].params[2]).3, ShapeKind::Rect);
        // A pattern layer whose pattern rounds to nothing is left out, so that encoding
        // stays the band's.
        batch.clear();
        batch.push_shape(&Shape {
            kind: ShapeKind::PatternLayer,
            pattern: 0.001,
            outline: 3.0,
            ..shape([0.0, 0.0], [300.0, 56.0])
        });
        assert!(batch.vertices().is_empty());
        assert!(batch.batches().is_empty());
        // A band on a star is a rounded rectangle's band.
        batch.push_shape(&Shape {
            kind: ShapeKind::Star,
            band: 4.0,
            ..shape([0.0, 0.0], [40.0, 40.0])
        });
        assert_eq!(
            unpack_effects(batch.vertices()[0].params[2]).3,
            ShapeKind::PatternLayer
        );
    }

    #[test]
    fn the_pattern_rides_in_the_effect_word_and_the_vertex_stays_64_bytes() {
        assert_eq!(size_of::<ShapeVertex>(), 64);
        let word = pack_effects(0.35, 0.3, 200, ShapeKind::Arrow);
        let (sheen, pattern, seed, kind) = unpack_effects(word);
        assert!((sheen - 0.35).abs() < 1.0 / 255.0);
        assert!((pattern - 0.3).abs() < 1.0 / 255.0);
        // The seed keeps its low 6 bits.
        assert_eq!(seed, 200 % PATTERN_SEEDS);
        assert_eq!(kind, ShapeKind::Arrow);
        // Exact in an f32, so the shader can read it back with `u32(...)`.
        assert!(word < 16_777_216.0);
        for kind in [
            ShapeKind::Rect,
            ShapeKind::PatternLayer,
            ShapeKind::Star,
            ShapeKind::Arrow,
        ] {
            assert_eq!(
                unpack_effects(pack_effects(1.0, 1.0, 63, kind)),
                (1.0, 1.0, 63, kind)
            );
            assert!(pack_effects(1.0, 1.0, 255, kind) < 16_777_216.0);
        }
        assert_eq!(pack_effects(0.0, 0.0, 0, ShapeKind::Rect), 0.0);
        assert_eq!(pack_effects(-1.0, 7.0, 0, ShapeKind::Rect), 65_280.0);
        let mut batch = ShapeBatch::new();
        batch.push_shape(&Shape {
            pattern: 0.3,
            pattern_seed: 9,
            ..shape([0.0, 0.0], [10.0, 10.0])
        });
        batch.push_shape(&Shape {
            pattern: 0.3,
            glow: 4.0,
            ..shape([0.0, 0.0], [10.0, 10.0])
        });
        batch.push_shape(&shape([0.0, 0.0], [10.0, 10.0]));
        let v = batch.vertices();
        let on = unpack_effects(v[0].params[2]);
        assert!((on.1 - 0.3).abs() < 0.01 && on.2 == 9);
        // A glow carries no pattern; a shape without strength skips it (strength 0).
        assert_eq!(unpack_effects(v[4].params[2]).1, 0.0);
        assert_eq!(unpack_effects(v[8].params[2]).1, 0.0);
        // Sprites are plain.
        batch.push(&Sprite::new(WHITE, UvRect::FULL, [0.0, 0.0], [1.0, 1.0]));
        assert_eq!(batch.vertices()[12].params, [0.0; 4]);
    }

    #[test]
    fn a_sprite_is_a_plain_quad_inside_its_shape() {
        let mut batch = ShapeBatch::new();
        batch.push(&Sprite {
            origin: [2.0, 1.0],
            ..Sprite::new(WHITE, UvRect::FULL, [10.0, 10.0], [4.0, 2.0])
        });
        let v = batch.vertices();
        assert!(close(v[0].position, [8.0, 9.0]));
        assert!(close(v[2].position, [12.0, 11.0]));
        assert!(
            v.iter()
                .all(|v| v.params == [0.0; 4] && v.local == [0.0, 0.0])
        );
        assert!(
            v.iter()
                .all(|v| v.half_size[0] > 0.0 && v.half_size[1] > 0.0)
        );
    }

    #[test]
    fn left_fill_shares_the_whole_rounded_contour_without_overlapping() {
        let mut batch = ShapeBatch::with_capacity(2);
        let body = Shape {
            radius: 12.0,
            colour: Color {
                a: 0.4,
                ..Color::BLACK
            },
            ..shape([25.0, 50.0], [120.0, 80.0])
        };
        let accent = Color {
            a: 0.4,
            ..Color::WHITE
        };
        batch.push_shape_with_left_fill(&body, 4.0, accent);
        assert_eq!(batch.len(), 2);
        assert_eq!(batch.batches().len(), 1);
        let v = batch.vertices();
        assert_eq!(v[0].position, v[5].position);
        assert_eq!(v[3].position, v[6].position);
        assert!(close(v[0].position, [29.0, 49.0]));
        assert!(close(v[3].position, [29.0, 131.0]));
        assert!(
            v.iter()
                .all(|v| v.half_size == [60.0, 40.0] && v.params[0] == 12.0)
        );
        assert!(v[..4].iter().all(|v| v.colour == [0.0, 0.0, 0.0, 0.4]));
        assert!(v[4..].iter().all(|v| v.colour == [1.0, 1.0, 1.0, 0.4]));
        assert!((v[5].local[0] + 56.0).abs() < 0.0001);
        // The list can still clip the two pieces with one vertical viewport.
        batch.clip_y_from(0, 65.0, 110.0);
        let v = batch.vertices();
        assert_eq!(v[0].position, v[5].position);
        assert_eq!(v[3].position, v[6].position);
        assert!(v.iter().all(|v| v.params[0] == 12.0));

        batch.clear();
        batch.push_shape_with_left_fill(&body, 0.0, accent);
        assert_eq!(batch.len(), 1);
        assert_eq!(batch.vertices()[0].colour, [0.0, 0.0, 0.0, 0.4]);
        batch.clear();
        batch.push_shape_with_left_fill(&body, 120.0, accent);
        assert_eq!(batch.len(), 1);
        assert_eq!(batch.vertices()[0].colour, [1.0, 1.0, 1.0, 0.4]);
    }

    #[test]
    fn clip_x_cuts_to_a_band_and_drops_what_is_outside() {
        let shape = |x: f32| {
            Shape::new(
                TextureId(0),
                UvRect::FULL,
                [x, 0.0],
                [20.0, 10.0],
                Color::WHITE,
            )
        };
        let mut batch = ShapeBatch::with_capacity(3);
        batch.push_shape(&shape(-30.0));
        batch.push_shape(&shape(5.0));
        batch.push_shape(&shape(90.0));
        batch.clip_x_from(0, 0.0, 100.0);
        let v = batch.vertices();
        // Wholly out on the left: collapsed; inside: kept; crossing the right edge: cut.
        assert_eq!(v[0].position, v[1].position);
        assert!(
            v[4..8]
                .iter()
                .all(|v| v.position[0] >= 0.0 && v.position[0] <= 30.0)
        );
        assert!(v[8..].iter().all(|v| v.position[0] <= 100.0));
        assert!(v[8..].iter().any(|v| v.position[0] > 99.0));
        batch.clip_x_from(0, 10.0, 0.0);
        assert!(
            batch
                .vertices()
                .chunks(4)
                .all(|q| q[0].position == q[2].position)
        );
    }

    #[test]
    fn clip_x_keeps_the_shapes_own_pixels_exact_and_composes_with_clip_y() {
        let mut batch = ShapeBatch::with_capacity(4);
        let square = Shape::new(
            TextureId(0),
            UvRect::FULL,
            [0.0, 0.0],
            [100.0, 40.0],
            Color::WHITE,
        );
        batch.push_shape(&square);
        let before: Vec<ShapeVertex> = batch.vertices().to_vec();
        batch.clip_x_from(0, 30.0, 1000.0);
        let v = batch.vertices();
        // The cut corners sit on the band's edge, with the shape's own coordinates there:
        // `local` 30 - 50 from the centre, `uv` as far along as the cut.
        for i in [0, 3] {
            assert!((v[i].position[0] - 30.0).abs() < 1e-4);
            assert!(
                (v[i].local[0] - (30.0 - 50.0)).abs() < 1e-4,
                "{:?}",
                v[i].local
            );
            let span = before[1].position[0] - before[0].position[0];
            let t = (30.0 - before[0].position[0]) / span;
            let uv = before[0].uv[0] + (before[1].uv[0] - before[0].uv[0]) * t;
            assert!((v[i].uv[0] - uv).abs() < 1e-5);
        }
        // The corners inside are untouched, bit for bit.
        assert_eq!(v[1], before[1]);
        assert_eq!(v[2], before[2]);
        // Both cuts, in either order, leave the same corner quad.
        let corner = |x_first: bool| {
            let mut batch = ShapeBatch::with_capacity(1);
            batch.push_shape(&square);
            if x_first {
                batch.clip_x_from(0, 30.0, 1000.0);
                batch.clip_y_from(0, 10.0, 1000.0);
            } else {
                batch.clip_y_from(0, 10.0, 1000.0);
                batch.clip_x_from(0, 30.0, 1000.0);
            }
            batch.vertices().to_vec()
        };
        let (a, b) = (corner(true), corner(false));
        for (a, b) in a.iter().zip(&b) {
            assert!((a.position[0] - b.position[0]).abs() < 1e-4);
            assert!((a.position[1] - b.position[1]).abs() < 1e-4);
        }
        assert!((a[0].position[0] - 30.0).abs() < 1e-4 && (a[0].position[1] - 10.0).abs() < 1e-4);
        // A skewed shape crossing the band's edge stands upright over its box and is cut
        // there, its own coordinates carried on: what it draws is the same shape, cut.
        let mut batch = ShapeBatch::with_capacity(2);
        batch.push_shape(&Shape {
            skew: 0.2,
            ..square
        });
        let skewed: Vec<ShapeVertex> = batch.vertices().to_vec();
        batch.clip_x_from(0, 30.0, 1000.0);
        let q = batch.vertices().to_vec();
        // `local` as the skewed quad maps it: affine in the position, from three corners.
        let (o, u, w) = (skewed[0], skewed[1], skewed[3]);
        let local_at = |p: [f32; 2]| {
            let (ux, uy) = (u.position[0] - o.position[0], u.position[1] - o.position[1]);
            let (wx, wy) = (w.position[0] - o.position[0], w.position[1] - o.position[1]);
            let (px, py) = (p[0] - o.position[0], p[1] - o.position[1]);
            let det = ux * wy - uy * wx;
            let a = (px * wy - py * wx) / det;
            let b = (ux * py - uy * px) / det;
            std::array::from_fn::<f32, 2, _>(|i| {
                o.local[i] + a * (u.local[i] - o.local[i]) + b * (w.local[i] - o.local[i])
            })
        };
        assert_eq!(q[0].position[0], q[3].position[0], "upright");
        assert!((q[0].position[0] - 30.0).abs() < 1e-4);
        for v in &q {
            assert!(v.position[0] >= 30.0 - 1e-4);
            let want = local_at(v.position);
            assert!(close(v.local, want), "{:?} {:?}", v.local, want);
        }
        batch.push_shape(&square);
        batch.clip_x_from(0, f32::NAN, 1000.0);
        assert!(
            batch.vertices()[4..]
                .iter()
                .all(|v| v.position == batch.vertices()[4].position)
        );
    }

    #[test]
    fn clipping_keeps_a_skewed_shape_exact_and_odd_bands_safe() {
        // A skewed shape cut by the band: on the cut, position follows `local` through the
        // skew, so the SDF sees the true point.
        let mut batch = ShapeBatch::new();
        let skewed = Shape {
            skew: std::f32::consts::FRAC_PI_8,
            radius: 4.0,
            ..shape([0.0, 0.0], [40.0, 20.0])
        };
        batch.push_shape(&skewed);
        let before = batch.vertices().to_vec();
        // The quad has a pixel of room for the edge's smoothing: a band from -5 cuts only
        // the bottom.
        batch.clip_y_from(0, -5.0, 12.0);
        let tan = skewed.skew.tan();
        let (cx, cy) = (20.0, 10.0);
        for v in batch.vertices() {
            assert!((v.position[1] - (cy + v.local[1])).abs() < 1e-3);
            assert!((v.position[0] - (cx + v.local[0] - v.local[1] * tan)).abs() < 1e-3);
            assert_eq!(
                (v.params, v.half_size),
                (before[0].params, before[0].half_size)
            );
        }
        // The edge the band does not cut is kept to the bit.
        assert_eq!(batch.vertices()[0], before[0]);
        // A plain sprite keeps `local` at 0.
        let mut plain = ShapeBatch::new();
        plain.push(&Sprite::new(
            TextureId(1),
            UvRect::FULL,
            [0.0, -5.0],
            [10.0, 10.0],
        ));
        plain.clip_y_from(0, 0.0, 20.0);
        assert!(plain.vertices().iter().all(|v| v.local == [0.0, 0.0]));
        // An inverted or NaN band collapses instead of panicking.
        for (top, bottom) in [(20.0, 0.0), (f32::NAN, 10.0)] {
            let mut odd = ShapeBatch::new();
            odd.push_shape(&skewed);
            odd.clip_y_from(0, top, bottom);
            let v = odd.vertices();
            assert!(v.iter().all(|c| c.position == v[0].position));
        }
    }

    #[test]
    fn clipping_cuts_a_shape_straight_and_keeps_its_corners() {
        let mut batch = ShapeBatch::new();
        let round = Shape {
            radius: 6.0,
            ..shape([0.0, 5.0], [20.0, 20.0])
        };
        batch.push_shape(&round); // 0: inside
        batch.push_shape(&Shape {
            position: [0.0, 40.0],
            ..round
        }); // 1: crosses the bottom
        batch.push_shape(&Shape {
            position: [0.0, 100.0],
            ..round
        }); // 2: outside
        batch.push_shape(&Shape {
            position: [0.0, -10.0],
            ..round
        }); // 3: crosses the top
        let before = batch.vertices().to_vec();
        batch.clip_y_from(0, 0.0, 50.0);
        let v = batch.vertices();
        assert_eq!(&v[..4], &before[..4], "inside: untouched");
        // Crossing the bottom: cut at 50, the shape's own pixels and size kept, `local`
        // follows so the corner stays where it was.
        assert!(close(v[6].position, [21.0, 50.0]));
        assert!(v[4..8].iter().all(|v| v.params == before[4].params));
        assert!(v[4..8].iter().all(|v| v.half_size == before[4].half_size));
        // The cut passes through the shape's centre line (y 50): local y is 0 there.
        assert!(v[6].local[1].abs() < 1e-3);
        // Wholly outside: nothing left.
        let gone = v[8].position;
        assert!(v[8..12].iter().all(|c| c.position == gone));
        // Crossing the top.
        assert!((v[12].position[1] - 0.0).abs() < 1e-4);
        assert!(v[12..16].iter().all(|v| v.position[1] >= 0.0));
        // An invalid band takes everything.
        batch.clip_y_from(0, 5.0, 1.0);
        assert!(
            batch
                .vertices()
                .chunks(4)
                .all(|q| q.iter().all(|v| v.position == q[0].position))
        );
    }

    #[test]
    fn recording_again_does_not_allocate() {
        let mut batch = ShapeBatch::with_capacity(4);
        let record = |batch: &mut ShapeBatch| {
            batch.clear();
            batch.push_shape(&Shape {
                radius: 3.0,
                skew: 0.2,
                sheen: 0.5,
                pattern: 0.3,
                pattern_seed: 3,
                glow: 4.0,
                ..shape([0.0, 0.0], [10.0, 10.0])
            });
            batch.push(&Sprite::new(
                TextureId(2),
                UvRect::FULL,
                [0.0, 0.0],
                [1.0, 1.0],
            ));
        };
        record(&mut batch);
        let ((), allocs) = slam_testkit::count_allocs(|| record(&mut batch));
        assert_eq!(allocs.total(), 0, "recording again allocated: {allocs}");
    }
}
