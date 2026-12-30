//! Sprite batcher (ADR-0020). A [`SpriteBatch`] records a frame's sprites on the CPU,
//! in draw order, merging neighbours that share a texture and blending into one batch;
//! a [`SpriteRenderer`] uploads the recording once and draws each batch. Neither
//! allocates once its buffers have grown to the frame's size.

use std::mem::size_of;
use std::ops::Range;

use crate::atlas::UvRect;
use crate::hal::{
    Blend, BufferDesc, BufferKind, BufferUpdate, Color, DescError, Device, DeviceError, DrawError,
    Extent, IndexFormat, PipelineDesc, Shader, VertexAttribute, VertexFormat, VertexLayout,
};
use crate::shaders;
use crate::textures::TextureId;

/// One corner of a sprite, as `shaders/sprite.wgsl` reads it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpriteVertex {
    /// Pixels of the target, origin top left, y down.
    pub position: [f32; 2],
    /// sRGB-encoded, straight alpha (ADR-0020).
    pub colour: [f32; 4],
    pub uv: [f32; 2],
}

const _: () = assert!(size_of::<SpriteVertex>() == 32);

pub const SPRITE_ATTRIBUTES: [VertexAttribute; 3] = [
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
];

pub const SPRITE_LAYOUT: VertexLayout<'static> = VertexLayout {
    stride: size_of::<SpriteVertex>() as u32,
    attributes: &SPRITE_ATTRIBUTES,
};

/// A textured, tinted rectangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sprite {
    /// Where `origin` lands, in target pixels.
    pub position: [f32; 2],
    pub size: [f32; 2],
    /// Pivot of placement and rotation, in pixels from the sprite's top-left corner.
    pub origin: [f32; 2],
    /// Radians, clockwise on screen.
    pub rotation: f32,
    /// Multiplies the texture; sRGB-encoded, straight alpha.
    pub colour: Color,
    pub texture: TextureId,
    pub uv: UvRect,
    pub blend: Blend,
}

impl Sprite {
    /// An unrotated, untinted, alpha-blended sprite with its top-left corner at
    /// `position`.
    pub const fn new(texture: TextureId, uv: UvRect, position: [f32; 2], size: [f32; 2]) -> Self {
        Self {
            position,
            size,
            origin: [0.0, 0.0],
            rotation: 0.0,
            colour: Color::WHITE,
            texture,
            uv,
            blend: Blend::Alpha,
        }
    }
}

/// Consecutive quads drawn with one texture and blending.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Batch {
    pub texture: TextureId,
    pub blend: Blend,
    pub first_quad: u32,
    pub quads: u32,
}

/// Quads recorded in draw order, as a [`SpriteRenderer`] uploads and draws them: four
/// vertices per quad, of the layout the renderer was made with.
pub trait QuadSource {
    /// The vertices as bytes, four per quad.
    fn vertex_bytes(&self) -> &[u8];
    /// Runs of quads sharing a texture and blending, in quad order.
    fn quad_batches(&self) -> &[Batch];
    /// Number of quads recorded.
    fn quad_count(&self) -> u32;
}

/// Records a [`Sprite`]: what code drawing into either a [`SpriteBatch`] or a
/// [`ShapeBatch`](crate::shape::ShapeBatch) takes.
pub trait PushSprite {
    fn push_sprite(&mut self, sprite: &Sprite);
}

impl PushSprite for SpriteBatch {
    fn push_sprite(&mut self, sprite: &Sprite) {
        self.push(sprite);
    }
}

impl QuadSource for SpriteBatch {
    fn vertex_bytes(&self) -> &[u8] {
        // SAFETY: `SpriteVertex` is `repr(C)` of `f32`s only, without padding (32
        // bytes, asserted above), so its memory is fully initialised bytes; `u8` has
        // no alignment requirement.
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

/// A frame's sprites in draw order. Reuse it across frames with [`SpriteBatch::clear`].
#[derive(Debug, Default)]
pub struct SpriteBatch {
    vertices: Vec<SpriteVertex>,
    batches: Vec<Batch>,
}

impl SpriteBatch {
    pub fn new() -> Self {
        Self::default()
    }

    /// Room for `quads` sprites before the first frame grows the buffers, however often
    /// their textures and blending change.
    pub fn with_capacity(quads: usize) -> Self {
        Self {
            vertices: Vec::with_capacity(quads * 4),
            batches: Vec::with_capacity(quads),
        }
    }

    /// Forgets the sprites, keeping the memory.
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.batches.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }

    /// Number of sprites recorded.
    pub fn len(&self) -> usize {
        self.vertices.len() / 4
    }

    /// Corners, four per sprite: top left, top right, bottom right, bottom left.
    pub fn vertices(&self) -> &[SpriteVertex] {
        &self.vertices
    }

    pub fn batches(&self) -> &[Batch] {
        &self.batches
    }

    /// Grades the colours of the items from the `first`-th on (ADR-0313).
    pub fn grade_from(&mut self, first: usize, grade: &crate::grade::Grade) {
        if grade.is_none() {
            return;
        }
        for vertex in self.vertices.iter_mut().skip(first * 4) {
            vertex.colour = grade.apply(vertex.colour);
        }
    }

    /// Moves the sprites from the `first`-th on by `map` and multiplies their colours by
    /// `tint` ([`tint_srgb`]): a layer placed, tinted and faded after it was recorded.
    pub fn transform_from(&mut self, first: usize, map: &Affine, tint: [f32; 4]) {
        let identity = map.is_identity();
        let tint = Tint::new(tint);
        for vertex in self.vertices.iter_mut().skip(first * 4) {
            if !identity {
                vertex.position = map.apply(vertex.position);
            }
            vertex.colour = tint.apply(vertex.colour);
        }
    }

    /// Cuts the upright sprites from the `first`-th on to the band `top..bottom` (window
    /// pixels, in the batch's coordinates at the call: before a later
    /// [`SpriteBatch::transform_from`]): the parts outside go and every vertex attribute
    /// (texture coordinates, colour) follows along the sprite's vertical edges, as a
    /// scissor would, for text of a list that scrolls under other parts of a panel. A
    /// sprite wholly outside collapses to nothing; a turned sprite that is not wholly
    /// inside goes. An empty or invalid band (`top > bottom`, NaN) collapses them all.
    pub fn clip_y_from(&mut self, first: usize, top: f32, bottom: f32) {
        let valid = top <= bottom;
        for quad in self.vertices.as_chunks_mut::<4>().0.iter_mut().skip(first) {
            let (y0, y1) = (quad[0].position[1], quad[3].position[1]);
            let upright = quad[1].position[1] == y0
                && quad[2].position[1] == y1
                && quad[0].position[0] == quad[3].position[0]
                && quad[1].position[0] == quad[2].position[0];
            let (low, high) = quad.iter().fold((f32::MAX, f32::MIN), |(low, high), v| {
                (low.min(v.position[1]), high.max(v.position[1]))
            });
            if valid && low >= top && high <= bottom {
                continue;
            }
            // Wholly outside, a turned sprite crossing an edge (it cannot be cut square),
            // a flat one or an invalid band: nothing left.
            if !valid || !upright || y1 == y0 || high <= top || low >= bottom {
                let at = quad[0].position;
                for corner in quad.iter_mut() {
                    corner.position = at;
                }
                continue;
            }
            // Upright and crossing an edge; a flipped sprite (y1 < y0) is cut the same way.
            let (c0, c1) = (y0.clamp(top, bottom), y1.clamp(top, bottom));
            let (t0, t1) = ((c0 - y0) / (y1 - y0), (c1 - y0) / (y1 - y0));
            let (top_left, top_right, bottom_right, bottom_left) =
                (quad[0], quad[1], quad[2], quad[3]);
            quad[0] = lerp_vertex(&top_left, &bottom_left, t0);
            quad[3] = lerp_vertex(&top_left, &bottom_left, t1);
            quad[1] = lerp_vertex(&top_right, &bottom_right, t0);
            quad[2] = lerp_vertex(&top_right, &bottom_right, t1);
        }
    }

    /// [`clip_y_from`](Self::clip_y_from) for the band `left..right`: the upright sprites
    /// from the `first`-th on are cut to it along their horizontal edges. A turned sprite
    /// that is not wholly inside the band collapses, as does everything for an empty or NaN
    /// band.
    pub fn clip_x_from(&mut self, first: usize, left: f32, right: f32) {
        let valid = left <= right;
        for quad in self.vertices.as_chunks_mut::<4>().0.iter_mut().skip(first) {
            let (x0, x1) = (quad[0].position[0], quad[1].position[0]);
            let upright = quad[3].position[0] == x0
                && quad[2].position[0] == x1
                && quad[0].position[1] == quad[1].position[1]
                && quad[3].position[1] == quad[2].position[1];
            let (low, high) = quad.iter().fold((f32::MAX, f32::MIN), |(low, high), v| {
                (low.min(v.position[0]), high.max(v.position[0]))
            });
            if valid && low >= left && high <= right {
                continue;
            }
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
            quad[0] = lerp_vertex(&top_left, &top_right, t0);
            quad[1] = lerp_vertex(&top_left, &top_right, t1);
            quad[3] = lerp_vertex(&bottom_left, &bottom_right, t0);
            quad[2] = lerp_vertex(&bottom_left, &bottom_right, t1);
        }
    }

    /// Records `sprite` on top of those recorded before.
    pub fn push(&mut self, sprite: &Sprite) {
        self.extend_batch(sprite, 1);
        let at = Placement::new(sprite);
        self.vertices.extend_from_slice(&[
            at.vertex(0.0, 0.0),
            at.vertex(1.0, 0.0),
            at.vertex(1.0, 1.0),
            at.vertex(0.0, 1.0),
        ]);
    }

    /// Records `sprite` like [`push`](Self::push) but leaves out an octagon inscribed in
    /// the ellipse around its centre with semi-axes `hole` (fractions of the size, up to
    /// 0.5): [`RING_QUADS`] quads instead of one. Where the texture is fully transparent
    /// inside that ellipse (an approach circle), it draws what the single quad would with
    /// less fill: the texture coordinates are an affine function of the position, so
    /// every pixel left in samples the same point, up to the rounding of interpolating
    /// over other triangles (a last-bit difference at most). A hole under
    /// [`MIN_RING_HOLE`] on either axis is not worth the vertices: one quad.
    pub fn push_ring(&mut self, sprite: &Sprite, hole: [f32; 2]) {
        if !(hole[0] >= MIN_RING_HOLE && hole[1] >= MIN_RING_HOLE) {
            self.push(sprite);
            return;
        }
        let [hx, hy] = hole.map(|h| h.min(0.5));
        self.extend_batch(sprite, RING_QUADS as u32);
        let at = Placement::new(sprite);
        // Rays every 45°: the inner ends on the ellipse, the outer ones alternately at
        // the middles of the sides and at the corners, so each outer segment runs along
        // one side and the quads tile the sprite outside the octagon exactly. Shared
        // corners are computed once, so neighbouring quads meet without gaps.
        let d = std::f32::consts::FRAC_1_SQRT_2;
        let dirs = [
            (1.0, 0.0),
            (d, d),
            (0.0, 1.0),
            (-d, d),
            (-1.0, 0.0),
            (-d, -d),
            (0.0, -1.0),
            (d, -d),
        ];
        let inner = dirs.map(|(x, y)| at.vertex(0.5 + hx * x, 0.5 + hy * y));
        let outer = [
            (1.0, 0.5),
            (1.0, 1.0),
            (0.5, 1.0),
            (0.0, 1.0),
            (0.0, 0.5),
            (0.0, 0.0),
            (0.5, 0.0),
            (1.0, 0.0),
        ]
        .map(|(x, y)| at.vertex(x, y));
        for k in 0..RING_QUADS {
            let next = (k + 1) % RING_QUADS;
            // The same winding as `push`'s corners.
            self.vertices
                .extend_from_slice(&[inner[k], outer[k], outer[next], inner[next]]);
        }
    }

    /// Records a quad of `texture` with corners `corners` (window pixels) and texture
    /// coordinates `uv`, in order around it, all tinted `colour`. Repeating a corner makes
    /// a triangle (a pie's slice).
    pub fn push_quad(
        &mut self,
        texture: TextureId,
        blend: Blend,
        corners: [[f32; 2]; 4],
        uv: [[f32; 2]; 4],
        colour: Color,
    ) {
        self.extend(texture, blend, 1);
        let Color { r, g, b, a } = colour;
        for (position, uv) in corners.into_iter().zip(uv) {
            self.vertices.push(SpriteVertex {
                position,
                colour: [r, g, b, a],
                uv,
            });
        }
    }

    /// Records a quad like [`push_quad`](Self::push_quad) with its own colour at each
    /// corner (straight alpha, interpolated across the quad).
    pub fn push_quad_colours(
        &mut self,
        texture: TextureId,
        blend: Blend,
        corners: [[f32; 2]; 4],
        uv: [[f32; 2]; 4],
        colours: [Color; 4],
    ) {
        self.extend(texture, blend, 1);
        for ((position, uv), Color { r, g, b, a }) in corners.into_iter().zip(uv).zip(colours) {
            self.vertices.push(SpriteVertex {
                position,
                colour: [r, g, b, a],
                uv,
            });
        }
    }

    /// Accounts for `quads` quads of `sprite`'s texture and blend.
    fn extend_batch(&mut self, sprite: &Sprite, quads: u32) {
        self.extend(sprite.texture, sprite.blend, quads);
    }

    fn extend(&mut self, texture: TextureId, blend: Blend, quads: u32) {
        // A u32 quad index overflows only past 2^32 sprites (128 GiB of vertices).
        let quad = self.len() as u32;
        extend_batches(&mut self.batches, quad, texture, blend, quads);
    }
}

/// Adds `quads` quads from `first_quad` on to the last batch if it has `texture` and
/// `blend`, or starts a new batch.
pub(crate) fn extend_batches(
    batches: &mut Vec<Batch>,
    first_quad: u32,
    texture: TextureId,
    blend: Blend,
    quads: u32,
) {
    match batches.last_mut() {
        Some(last) if last.texture == texture && last.blend == blend => {
            last.quads += quads;
        }
        _ => batches.push(Batch {
            texture,
            blend,
            first_quad,
            quads,
        }),
    }
}

/// Quads of [`SpriteBatch::push_ring`].
pub const RING_QUADS: usize = 8;
/// The smallest hole, as a fraction of the size on each axis, that
/// [`SpriteBatch::push_ring`] leaves out: below it the octagon saves less fill than the
/// extra vertices cost.
pub const MIN_RING_HOLE: f32 = 0.2;

/// Where a sprite's unit square goes: position, rotation, colour and texture rectangle.
struct Placement {
    size: [f32; 2],
    origin: [f32; 2],
    position: [f32; 2],
    sin: f32,
    cos: f32,
    colour: [f32; 4],
    uv: UvRect,
}

impl Placement {
    fn new(sprite: &Sprite) -> Self {
        let (sin, cos) = sprite.rotation.sin_cos();
        let Color { r, g, b, a } = sprite.colour;
        Self {
            size: sprite.size,
            origin: sprite.origin,
            position: sprite.position,
            sin,
            cos,
            colour: [r, g, b, a],
            uv: sprite.uv,
        }
    }

    /// The vertex at `(fx, fy)` of the unit square (0, 0 the top left, 1, 1 the bottom
    /// right). The corners take the texture rectangle's edges exactly.
    fn vertex(&self, fx: f32, fy: f32) -> SpriteVertex {
        let lerp = |a: f32, b: f32, t: f32| match t {
            0.0 => a,
            1.0 => b,
            _ => a + (b - a) * t,
        };
        let [w, h] = self.size;
        let [ox, oy] = self.origin;
        let [px, py] = self.position;
        let UvRect { u0, v0, u1, v1 } = self.uv;
        let (x, y) = (lerp(0.0, w, fx) - ox, lerp(0.0, h, fy) - oy);
        SpriteVertex {
            position: [
                px + x * self.cos - y * self.sin,
                py + x * self.sin + y * self.cos,
            ],
            colour: self.colour,
            uv: [lerp(u0, u1, fx), lerp(v0, v1, fy)],
        }
    }
}

/// A 2D affine map of target pixels: `p ↦ (a·x + c·y + tx, b·x + d·y + ty)`. Places a
/// layer drawn in place somewhere else: scaled and rotated about a point, moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub tx: f32,
    pub ty: f32,
}

impl Default for Affine {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Affine {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    /// Scales by `scale` and rotates by `rotation` (radians, clockwise on screen) about
    /// `pivot`, then moves by `offset`.
    pub fn about(pivot: [f32; 2], scale: f32, rotation: f32, offset: [f32; 2]) -> Self {
        let (sin, cos) = rotation.sin_cos();
        let (a, b, c, d) = (cos * scale, sin * scale, -sin * scale, cos * scale);
        let [px, py] = pivot;
        Self {
            a,
            b,
            c,
            d,
            tx: px - (a * px + c * py) + offset[0],
            ty: py - (b * px + d * py) + offset[1],
        }
    }

    pub fn is_identity(&self) -> bool {
        *self == Self::IDENTITY
    }

    pub fn apply(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        [
            self.a * x + self.c * y + self.tx,
            self.b * x + self.d * y + self.ty,
        ]
    }

    /// `self` after `inner`: `p ↦ self(inner(p))`.
    pub fn then_after(&self, inner: &Affine) -> Self {
        Self {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
            tx: self.a * inner.tx + self.c * inner.ty + self.tx,
            ty: self.b * inner.tx + self.d * inner.ty + self.ty,
        }
    }
}

// Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Colour/SRGBColour.cs (operator *)
/// `colour` tinted by `tint`, both sRGB-encoded with straight alpha: the colours multiply
/// in linear light, as a parent's colour multiplies a child's; the alphas multiply as
/// they are.
pub fn tint_srgb(colour: [f32; 4], tint: [f32; 4]) -> [f32; 4] {
    Tint::new(tint).apply(colour)
}

/// A tint with its colour in linear light, for many colours.
pub(crate) struct Tint {
    srgb: [f32; 4],
    linear: [f32; 3],
    white: bool,
}

impl Tint {
    pub(crate) fn new(srgb: [f32; 4]) -> Self {
        Self {
            srgb,
            linear: [0, 1, 2].map(|i| srgb_to_linear(srgb[i])),
            white: srgb[..3] == [1.0; 3],
        }
    }

    // Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Colour/SRGBColour.cs (operator *)
    /// A white side gives the other colour as it is.
    pub(crate) fn apply(&self, colour: [f32; 4]) -> [f32; 4] {
        let alpha = colour[3] * self.srgb[3];
        if self.white {
            [colour[0], colour[1], colour[2], alpha]
        } else if colour[..3] == [1.0; 3] {
            [self.srgb[0], self.srgb[1], self.srgb[2], alpha]
        } else {
            let [r, g, b] =
                [0, 1, 2].map(|i| linear_to_srgb(srgb_to_linear(colour[i]) * self.linear[i]));
            [r, g, b, alpha]
        }
    }
}

// Ported from osu-framework 2026.921.1: osu.Framework/Extensions/Color4Extensions/Color4Extensions.cs (ToLinear)
fn srgb_to_linear(c: f32) -> f32 {
    if c == 1.0 {
        1.0
    } else if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

// Ported from osu-framework 2026.921.1: osu.Framework/Extensions/Color4Extensions/Color4Extensions.cs (ToSRGB)
fn linear_to_srgb(c: f32) -> f32 {
    if c == 1.0 {
        1.0
    } else if c < 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Maps target pixels (origin top left, y down) to clip space: a column-major 4x4
/// matrix, then the frame's parameters; the `Globals` uniform block of
/// `shaders/sprite.wgsl`, `ui_shape.wgsl`, `msdf.wgsl` and `msdf_outline.wgsl`.
/// `params[0]` is the power the drawn colours are raised to before blending: 1 / gamma
/// (ADR-0246), 1 to draw them as they are.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Projection(pub [f32; 16], pub [f32; 4]);

// The `Globals` block: the matrix, then the parameters, with no padding between them.
const _: () = assert!(size_of::<Projection>() == 80);

/// The frame's parameters of a [`Projection`] that draws colours as they are.
pub const PLAIN_PARAMS: [f32; 4] = [1.0, 0.0, 0.0, 0.0];

impl Projection {
    /// Pixels of a target of `size`.
    pub fn pixels(size: Extent) -> Self {
        let (w, h) = (size.width.max(1) as f32, size.height.max(1) as f32);
        #[rustfmt::skip]
        let m = [
            2.0 / w, 0.0, 0.0, 0.0,
            0.0, -2.0 / h, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            -1.0, 1.0, 0.0, 1.0,
        ];
        Self(m, PLAIN_PARAMS)
    }

    /// This projection drawing with `gamma` (ADR-0246): colours are raised to 1 / `gamma`
    /// before blending, so a gamma over 1 brightens. Gammas that are not positive and
    /// finite draw as they are.
    pub fn with_gamma(self, gamma: f32) -> Self {
        let power = if gamma.is_finite() && gamma > 0.0 {
            1.0 / gamma
        } else {
            1.0
        };
        Self(self.0, [power, self.1[1], self.1[2], self.1[3]])
    }

    /// The power colours are raised to (see [`Projection::with_gamma`]).
    pub fn power(&self) -> f32 {
        self.1[0]
    }

    /// The projection of points `p` drawn at `offset + p * scale` by this one: for
    /// geometry in its own units (a slider path in osu! pixels) placed on the target.
    pub fn scaled(&self, scale: f32, [ox, oy]: [f32; 2]) -> Self {
        let mut m = self.0;
        for row in 0..4 {
            let (x, y) = (self.0[row], self.0[4 + row]);
            m[row] = x * scale;
            m[4 + row] = y * scale;
            m[12 + row] = x * ox + y * oy + self.0[12 + row];
        }
        Self(m, self.1)
    }

    /// The projection of points `p` drawn at `map(p)` by this one.
    pub fn transformed(&self, map: &Affine) -> Self {
        let mut m = self.0;
        for row in 0..4 {
            let (x, y) = (self.0[row], self.0[4 + row]);
            m[row] = x * map.a + y * map.b;
            m[4 + row] = x * map.c + y * map.d;
            m[12 + row] = x * map.tx + y * map.ty + self.0[12 + row];
        }
        Self(m, self.1)
    }

    /// Clip-space x and y of a point.
    pub fn apply(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let m = &self.0;
        [m[0] * x + m[4] * y + m[12], m[1] * x + m[5] * y + m[13]]
    }
}

/// What one [`SpriteRenderer::draw`] did, for the frame-time overlay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpriteStats {
    pub sprites: u32,
    pub batches: u32,
    pub draw_calls: u32,
}

impl std::ops::AddAssign for SpriteStats {
    fn add_assign(&mut self, rhs: Self) {
        self.sprites += rhs.sprites;
        self.batches += rhs.batches;
        self.draw_calls += rhs.draw_calls;
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SpriteError {
    #[error("texture {0:?} is not available")]
    MissingTexture(TextureId),
    #[error("the batch's vertices are not of the renderer's layout")]
    Layout,
    #[error("more than {slots} sprite draws this frame")]
    OutOfSlots { slots: usize },
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error(transparent)]
    Desc(#[from] DescError),
    /// Growing a vertex buffer failed.
    #[error(transparent)]
    Device(#[from] DeviceError),
}

/// Quads one indexed draw can address with `u16` indices.
pub const MAX_QUADS_PER_DRAW: u32 = 1 << 14;

/// Smallest vertex buffer a slot creates, in bytes.
const MIN_VERTEX_BUFFER: u64 = 64 * 1024;

/// Slots for up to three draws per frame.
pub const DEFAULT_SLOTS: usize = 3;

/// Vertex and projection buffers for one [`SpriteRenderer::draw`].
struct Slot<B> {
    vertices: Option<(B, u64)>,
    globals: B,
}

/// Draws [`SpriteBatch`]es with `shaders/sprite.wgsl`, or another shader with the same
/// vertices and bindings (`shaders/msdf.wgsl` for text), or any [`QuadSource`] with a
/// shader of its vertex layout ([`SpriteRenderer::with_layout`]). Each draw uses the next of a
/// ring of `slots` buffer sets, continuing across frames (ADR-0020). At most `slots`
/// draws are allowed between [`SpriteRenderer::begin_frame`] calls, so no buffer is
/// written twice in a frame (the `replace_buffer` contract); spare slots space out
/// rewrites of a buffer the GPU may still be reading from an earlier frame.
pub struct SpriteRenderer<D: Device> {
    /// Indexed by [`blend_index`].
    pipelines: [D::Pipeline; BLEND_MODES],
    indices: D::Buffer,
    slots: Vec<Slot<D::Buffer>>,
    next: usize,
    /// Draws since `begin_frame`.
    draws: usize,
    /// Bytes per vertex.
    stride: u64,
}

const BLEND_MODES: usize = 7;

const fn blend_index(blend: Blend) -> usize {
    match blend {
        Blend::Replace => 0,
        Blend::Alpha => 1,
        Blend::Premultiplied => 2,
        Blend::Additive => 3,
        Blend::Max => 4,
        Blend::Erase => 5,
        Blend::Over => 6,
    }
}

/// `u16` indices of two triangles per quad (corners 0-1-2 and 2-3-0).
pub(crate) fn quad_indices(quads: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(quads as usize * 12);
    for q in 0..quads {
        let base = (q * 4) as u16;
        for i in [0, 1, 2, 2, 3, 0] {
            out.extend_from_slice(&(base + i).to_ne_bytes());
        }
    }
    out
}

impl<D: Device> SpriteRenderer<D> {
    /// Creates the pipelines and buffers; on failure, frees what was created.
    pub fn new(device: &mut D, slots: usize) -> Result<Self, DeviceError> {
        Self::with_shader(device, slots, &shaders::SPRITE)
    }

    /// Like [`SpriteRenderer::new`], drawing with `shader`, which takes
    /// [`SPRITE_LAYOUT`] vertices and the bindings of `shaders/sprite.wgsl`.
    pub fn with_shader(device: &mut D, slots: usize, shader: &Shader) -> Result<Self, DeviceError> {
        Self::with_layout(device, slots, shader, SPRITE_LAYOUT)
    }

    /// Like [`SpriteRenderer::with_shader`] for vertices of `layout`: `shader` takes them
    /// and the bindings of `shaders/sprite.wgsl` (projection, texture, sampler).
    pub fn with_layout(
        device: &mut D,
        slots: usize,
        shader: &Shader,
        layout: VertexLayout<'static>,
    ) -> Result<Self, DeviceError> {
        let mut pipelines = Vec::with_capacity(BLEND_MODES);
        let mut buffers = Vec::with_capacity(slots.max(1) + 1);
        match Self::create(
            device,
            shader,
            layout,
            slots.max(1),
            &mut pipelines,
            &mut buffers,
        ) {
            Ok(()) => {}
            Err(e) => {
                pipelines
                    .into_iter()
                    .for_each(|p| device.destroy_pipeline(p));
                buffers.into_iter().for_each(|b| device.destroy_buffer(b));
                return Err(e);
            }
        }
        let mut buffers = buffers.into_iter();
        let indices = buffers.next().expect("created first");
        let slots = buffers
            .map(|globals| Slot {
                vertices: None,
                globals,
            })
            .collect();
        let Ok(pipelines) = <[D::Pipeline; BLEND_MODES]>::try_from(pipelines) else {
            unreachable!("one pipeline per blend mode")
        };
        Ok(Self {
            pipelines,
            indices,
            slots,
            next: 0,
            draws: 0,
            stride: u64::from(layout.stride),
        })
    }

    /// Pushes the pipelines (in [`blend_index`] order), then the index buffer and
    /// one uniform buffer per slot.
    fn create(
        device: &mut D,
        shader: &Shader,
        layout: VertexLayout<'static>,
        slots: usize,
        pipelines: &mut Vec<D::Pipeline>,
        buffers: &mut Vec<D::Buffer>,
    ) -> Result<(), DeviceError> {
        for blend in [
            Blend::Replace,
            Blend::Alpha,
            Blend::Premultiplied,
            Blend::Additive,
            Blend::Max,
            Blend::Erase,
            Blend::Over,
        ] {
            debug_assert_eq!(blend_index(blend), pipelines.len());
            pipelines.push(device.create_pipeline(&PipelineDesc {
                shader,
                layout,
                blend,
            })?);
        }
        let indices = quad_indices(MAX_QUADS_PER_DRAW);
        buffers.push(device.create_buffer(
            &BufferDesc {
                kind: BufferKind::Index,
                size: indices.len() as u64,
                update: BufferUpdate::Static,
            },
            Some(&indices),
        )?);
        let globals = BufferDesc {
            kind: BufferKind::Uniform,
            size: size_of::<Projection>() as u64,
            update: BufferUpdate::Dynamic,
        };
        for _ in 0..slots {
            buffers.push(device.create_buffer(&globals, None)?);
        }
        Ok(())
    }

    /// Starts counting the frame's draws; call once per frame before drawing.
    pub fn begin_frame(&mut self) {
        self.draws = 0;
    }

    /// Frees the device resources.
    pub fn destroy(self, device: &mut D) {
        for pipeline in self.pipelines {
            device.destroy_pipeline(pipeline);
        }
        device.destroy_buffer(self.indices);
        for slot in self.slots {
            device.destroy_buffer(slot.globals);
            if let Some((buffer, _)) = slot.vertices {
                device.destroy_buffer(buffer);
            }
        }
    }

    /// Draws `batch` into the current pass. `texture` resolves the batch's texture
    /// ids; every one must resolve, or nothing is drawn. Leaves the pipeline, buffers
    /// and texture slot 0 bound. Call [`SpriteRenderer::begin_frame`] every frame, or
    /// draws past the first `slots` fail with [`SpriteError::OutOfSlots`].
    pub fn draw<'t>(
        &mut self,
        device: &mut D,
        batch: &impl QuadSource,
        projection: &Projection,
        texture: impl Fn(TextureId) -> Option<&'t D::Texture>,
    ) -> Result<SpriteStats, SpriteError>
    where
        D::Texture: 't,
    {
        let uploaded = self.upload(device, batch, projection, &texture)?;
        self.draw_range(device, &uploaded, batch, 0..batch.quad_count(), texture)
    }

    /// Puts `batch` on the GPU for [`SpriteRenderer::draw_range`], taking one of the
    /// frame's slots (none for an empty batch). Every texture of the batch must resolve,
    /// or nothing is uploaded. Lets other drawing (slider bodies) go between parts of
    /// one batch without a slot per part.
    pub fn upload<'t>(
        &mut self,
        device: &mut D,
        batch: &impl QuadSource,
        projection: &Projection,
        texture: impl Fn(TextureId) -> Option<&'t D::Texture>,
    ) -> Result<UploadedBatch, SpriteError>
    where
        D::Texture: 't,
    {
        if batch.quad_count() == 0 {
            return Ok(UploadedBatch {
                slot: None,
                quads: 0,
            });
        }
        if let Some(b) = batch
            .quad_batches()
            .iter()
            .find(|b| texture(b.texture).is_none())
        {
            return Err(SpriteError::MissingTexture(b.texture));
        }
        if self.draws == self.slots.len() {
            return Err(SpriteError::OutOfSlots {
                slots: self.slots.len(),
            });
        }
        let current = self.next;
        self.next = (current + 1) % self.slots.len();
        let slot = &mut self.slots[current];

        let bytes = batch.vertex_bytes();
        if bytes.len() as u64 != u64::from(batch.quad_count()) * 4 * self.stride {
            // Vertices of another layout would make the GPU read past the buffer.
            return Err(SpriteError::Layout);
        }
        let needed = bytes.len() as u64;
        if slot
            .vertices
            .as_ref()
            .is_none_or(|(_, size)| *size < needed)
        {
            if let Some((old, _)) = slot.vertices.take() {
                device.destroy_buffer(old);
            }
            let size = needed.max(MIN_VERTEX_BUFFER).next_power_of_two();
            let desc = BufferDesc {
                kind: BufferKind::Vertex,
                size,
                update: BufferUpdate::Dynamic,
            };
            slot.vertices = Some((device.create_buffer(&desc, None)?, size));
        }
        self.draws += 1;
        let Some((vertices, _)) = &slot.vertices else {
            unreachable!("created above")
        };
        device.replace_buffer(vertices, bytes)?;
        // SAFETY: `Projection` is `repr(C)` over two `f32` arrays, 80 bytes without padding:
        // initialised bytes.
        let globals = unsafe {
            std::slice::from_raw_parts(
                std::ptr::from_ref(projection).cast::<u8>(),
                size_of::<Projection>(),
            )
        };
        device.replace_buffer(&slot.globals, globals)?;
        Ok(UploadedBatch {
            slot: Some(current),
            quads: batch.quad_count(),
        })
    }

    /// Draws the sprites `quads` (indices in recording order) of `batch`, uploaded as
    /// `uploaded` this frame, into the current pass. Binds everything it needs, so
    /// other drawing may happen between ranges; leaves the pipeline, buffers and
    /// texture slot 0 bound. The batch must not change between upload and draws.
    pub fn draw_range<'t>(
        &mut self,
        device: &mut D,
        uploaded: &UploadedBatch,
        batch: &impl QuadSource,
        quads: Range<u32>,
        texture: impl Fn(TextureId) -> Option<&'t D::Texture>,
    ) -> Result<SpriteStats, SpriteError>
    where
        D::Texture: 't,
    {
        debug_assert_eq!(
            uploaded.quads,
            batch.quad_count(),
            "batch changed after upload"
        );
        let quads = quads.start..quads.end.min(uploaded.quads);
        let Some(slot) = uploaded.slot.filter(|_| !quads.is_empty()) else {
            return Ok(SpriteStats::default());
        };
        let slot = &self.slots[slot];
        let Some((vertices, _)) = &slot.vertices else {
            unreachable!("an uploaded slot has vertices")
        };
        device.set_uniform_buffer(0, &slot.globals)?;
        device.set_index_buffer(&self.indices, IndexFormat::U16)?;

        let mut stats = SpriteStats {
            sprites: quads.end - quads.start,
            batches: 0,
            draw_calls: 0,
        };
        let stride = self.stride;
        let batches = batch.quad_batches();
        // Batches are in quad order; skip those ending before the range.
        let from = batches.partition_point(|b| b.first_quad + b.quads <= quads.start);
        for b in &batches[from..] {
            if b.first_quad >= quads.end {
                break;
            }
            stats.batches += 1;
            device.set_pipeline(&self.pipelines[blend_index(b.blend)]);
            let tex = texture(b.texture).ok_or(SpriteError::MissingTexture(b.texture))?;
            device.set_texture(0, tex)?;
            let mut first = b.first_quad.max(quads.start);
            let end = (b.first_quad + b.quads).min(quads.end);
            while first < end {
                let quads = (end - first).min(MAX_QUADS_PER_DRAW);
                device.set_vertex_buffer(vertices, u64::from(first) * 4 * stride)?;
                device.draw_indexed(0..quads * 6)?;
                stats.draw_calls += 1;
                first += quads;
            }
        }
        Ok(stats)
    }
}

/// A [`SpriteBatch`] put on the GPU by [`SpriteRenderer::upload`] for this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UploadedBatch {
    /// The slot holding the vertices; none for an empty batch.
    slot: Option<usize>,
    quads: u32,
}

/// The vertex a share `t` of the way from `a` to `b`, every attribute alike.
fn lerp_vertex(a: &SpriteVertex, b: &SpriteVertex, t: f32) -> SpriteVertex {
    // The ends exactly: an edge the band does not cut stays where it was, to the bit.
    if t <= 0.0 {
        return *a;
    }
    if t >= 1.0 {
        return *b;
    }
    let mix = |x: f32, y: f32| x + (y - x) * t;
    SpriteVertex {
        position: [
            mix(a.position[0], b.position[0]),
            mix(a.position[1], b.position[1]),
        ],
        colour: std::array::from_fn(|i| mix(a.colour[i], b.colour[i])),
        uv: [mix(a.uv[0], b.uv[0]), mix(a.uv[1], b.uv[1])],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake_device::{Call, Fake};

    slam_testkit::install_counting_allocator!();

    const RED: Color = Color::rgb(1.0, 0.0, 0.0);

    fn sprite(texture: u32, blend: Blend) -> Sprite {
        Sprite {
            blend,
            ..Sprite::new(TextureId(texture), UvRect::FULL, [0.0, 0.0], [1.0, 1.0])
        }
    }

    #[test]
    fn clip_x_cuts_sprites_to_a_band_with_their_texture_coordinates() {
        let mut batch = SpriteBatch::with_capacity(2);
        batch.push(&Sprite::new(
            TextureId(0),
            UvRect::FULL,
            [90.0, 0.0],
            [20.0, 10.0],
        ));
        batch.push(&Sprite::new(
            TextureId(0),
            UvRect::FULL,
            [200.0, 0.0],
            [20.0, 10.0],
        ));
        batch.clip_x_from(0, 0.0, 100.0);
        let v = &batch.vertices;
        assert_eq!(v[0].position[0], 90.0);
        assert_eq!(v[1].position[0], 100.0);
        assert!((v[1].uv[0] - 0.5).abs() < 1e-6, "{:?}", v[1].uv);
        assert_eq!(v[4].position, v[6].position, "the other one is gone");
    }

    fn positions(batch: &SpriteBatch) -> Vec<[f32; 2]> {
        batch.vertices().iter().map(|v| v.position).collect()
    }

    #[test]
    fn clipping_to_a_band_cuts_sprites_and_their_texture_coordinates() {
        let mut batch = SpriteBatch::new();
        let at = |y: f32| Sprite::new(TextureId(1), UvRect::FULL, [0.0, y], [10.0, 10.0]);
        // Inside, straddling the bottom, straddling the top, wholly below.
        for y in [0.0, 15.0, -5.0, 40.0] {
            batch.push(&at(y));
        }
        batch.clip_y_from(1, 0.0, 20.0);
        let v = batch.vertices();
        assert_eq!(
            (v[0].position[1], v[3].position[1]),
            (0.0, 10.0),
            "before `first`"
        );
        // Straddling the bottom: 15..25 cut to 15..20, the lower half of the texture gone.
        assert_eq!((v[4].position[1], v[7].position[1]), (15.0, 20.0));
        assert_eq!((v[4].uv[1], v[7].uv[1]), (0.0, 0.5));
        // Straddling the top: -5..5 cut to 0..5, the upper half gone.
        assert_eq!((v[8].position[1], v[11].position[1]), (0.0, 5.0));
        assert_eq!((v[8].uv[1], v[11].uv[1]), (0.5, 1.0));
        // Wholly outside: nothing left.
        assert_eq!(v[12].position[1], v[15].position[1]);
        assert_eq!(batch.len(), 4);
        // A turned sprite is kept whole inside the band and goes when it crosses an edge.
        let mut turned = SpriteBatch::new();
        let diamond = |y: f32| [[5.0, y], [10.0, y + 5.0], [5.0, y + 10.0], [0.0, y + 5.0]];
        for y in [2.0, 15.0] {
            turned.push_quad(TextureId(1), Blend::Alpha, diamond(y), [[0.0; 2]; 4], RED);
        }
        turned.clip_y_from(0, 0.0, 20.0);
        let v = turned.vertices();
        assert_eq!((v[0].position, v[2].position), ([5.0, 2.0], [5.0, 12.0]));
        assert_eq!(v[4].position, v[6].position);
    }

    #[test]
    fn clipping_follows_every_attribute_and_survives_odd_bands() {
        // A sub-rectangle of the texture and a vertical colour gradient: the cut keeps
        // u and lerps v and colour along the edges.
        let mut batch = SpriteBatch::new();
        let uv = [[0.25, 0.5], [0.75, 0.5], [0.75, 1.0], [0.25, 1.0]];
        let blue = Color {
            r: 0.0,
            g: 0.0,
            b: 1.0,
            a: 1.0,
        };
        let colours = [RED, RED, blue, blue];
        let square = [[0.0, 10.0], [10.0, 10.0], [10.0, 20.0], [0.0, 20.0]];
        batch.push_quad_colours(TextureId(1), Blend::Alpha, square, uv, colours);
        batch.clip_y_from(0, 0.0, 15.0);
        let v = batch.vertices();
        assert_eq!((v[0].position[1], v[3].position[1]), (10.0, 15.0));
        assert_eq!((v[0].uv, v[3].uv), ([0.25, 0.5], [0.25, 0.75]));
        assert_eq!((v[1].uv, v[2].uv), ([0.75, 0.5], [0.75, 0.75]));
        assert_eq!(v[3].colour, [0.5, 0.0, 0.5, 1.0]);
        // Edges exactly on the band are inside; wholly above goes.
        let mut edges = SpriteBatch::new();
        edges.push(&Sprite::new(
            TextureId(1),
            UvRect::FULL,
            [0.0, 0.0],
            [10.0, 20.0],
        ));
        edges.push(&Sprite::new(
            TextureId(1),
            UvRect::FULL,
            [0.0, -30.0],
            [10.0, 10.0],
        ));
        edges.clip_y_from(0, 0.0, 20.0);
        let v = edges.vertices();
        assert_eq!((v[0].position[1], v[3].position[1]), (0.0, 20.0));
        assert_eq!(v[4].position, v[6].position);
        // A flipped sprite (negative height) is cut too.
        let mut flipped = SpriteBatch::new();
        let upside = [[0.0, 25.0], [10.0, 25.0], [10.0, 5.0], [0.0, 5.0]];
        flipped.push_quad(
            TextureId(1),
            Blend::Alpha,
            upside,
            [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            RED,
        );
        flipped.clip_y_from(0, 0.0, 20.0);
        let v = flipped.vertices();
        assert_eq!((v[0].position[1], v[3].position[1]), (20.0, 5.0));
        assert_eq!((v[0].uv[1], v[3].uv[1]), (0.25, 1.0));
        // An inverted or NaN band collapses everything instead of panicking.
        for (top, bottom) in [(20.0, 0.0), (f32::NAN, 10.0)] {
            let mut odd = SpriteBatch::new();
            odd.push(&Sprite::new(
                TextureId(1),
                UvRect::FULL,
                [0.0, 5.0],
                [10.0, 10.0],
            ));
            odd.clip_y_from(0, top, bottom);
            let v = odd.vertices();
            assert_eq!(v[0].position, v[2].position);
        }
    }

    #[test]
    fn a_quad_takes_its_own_corners_and_joins_the_batch() {
        let mut batch = SpriteBatch::new();
        batch.push(&sprite(3, Blend::Alpha));
        let corners = [[0.0, 0.0], [4.0, 0.0], [4.0, 2.0], [0.0, 0.0]];
        let uv = [[0.5, 0.5], [1.0, 0.5], [1.0, 1.0], [0.5, 0.5]];
        batch.push_quad(TextureId(3), Blend::Alpha, corners, uv, RED);
        assert_eq!(batch.len(), 2);
        assert_eq!(batch.batches().len(), 1);
        assert_eq!(&positions(&batch)[4..], &corners);
        let v = &batch.vertices()[4..];
        assert!(v.iter().zip(uv).all(|(v, uv)| v.uv == uv));
        assert!(v.iter().all(|v| v.colour == [1.0, 0.0, 0.0, 1.0]));
        batch.push_quad(TextureId(4), Blend::Additive, corners, uv, RED);
        assert_eq!(batch.batches().len(), 2);
    }

    #[test]
    fn a_quad_with_corner_colours_keeps_each_colour() {
        let mut batch = SpriteBatch::new();
        let corners = [[0.0, 0.0], [4.0, 0.0], [4.0, 2.0], [0.0, 2.0]];
        let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let clear = Color { a: 0.0, ..RED };
        batch.push_quad_colours(
            TextureId(3),
            Blend::Alpha,
            corners,
            uv,
            [clear, RED, RED, clear],
        );
        let alphas: Vec<f32> = batch.vertices().iter().map(|v| v.colour[3]).collect();
        assert_eq!(alphas, [0.0, 1.0, 1.0, 0.0]);
        assert_eq!(positions(&batch), corners);
        assert_eq!(batch.batches().len(), 1);
    }

    fn assert_close(actual: &[[f32; 2]], expected: &[[f32; 2]]) {
        assert_eq!(actual.len(), expected.len());
        for (a, e) in actual.iter().zip(expected) {
            assert!(
                (a[0] - e[0]).abs() < 1e-4 && (a[1] - e[1]).abs() < 1e-4,
                "{actual:?} != {expected:?}"
            );
        }
    }

    /// A rotated, tinted sprite on part of an atlas page.
    fn ring_sprite() -> Sprite {
        Sprite {
            origin: [60.0, 50.0],
            rotation: 0.4,
            colour: RED,
            ..Sprite::new(
                TextureId(2),
                UvRect {
                    u0: 0.25,
                    v0: 0.5,
                    u1: 0.75,
                    v1: 0.625,
                },
                [300.0, 200.0],
                [120.0, 100.0],
            )
        }
    }

    /// Signed area of the quad, from its corners in order.
    fn quad_area(q: &[SpriteVertex]) -> f32 {
        (0..4)
            .map(|i| {
                let (a, b) = (q[i].position, q[(i + 1) % 4].position);
                a[0] * b[1] - b[0] * a[1]
            })
            .sum::<f32>()
            / 2.0
    }

    #[test]
    fn a_ring_samples_the_texture_like_the_whole_quad() {
        let s = ring_sprite();
        let mut whole = SpriteBatch::with_capacity(1);
        whole.push(&s);
        let mut ring = SpriteBatch::with_capacity(RING_QUADS);
        ring.push_ring(&s, [0.4, 0.45]);
        assert_eq!(ring.len(), RING_QUADS);
        assert_eq!(
            ring.batches(),
            [Batch {
                texture: TextureId(2),
                blend: Blend::Alpha,
                first_quad: 0,
                quads: RING_QUADS as u32,
            }]
        );
        // The whole quad's texture coordinates as an affine function of the position.
        let c = whole.vertices();
        let (o, ex, ey) = (c[0], c[1], c[3]);
        let sub = |a: [f32; 2], b: [f32; 2]| [a[0] - b[0], a[1] - b[1]];
        let (dx, dy) = (sub(ex.position, o.position), sub(ey.position, o.position));
        let det = dx[0] * dy[1] - dx[1] * dy[0];
        let uv_at = |p: [f32; 2]| {
            let r = sub(p, o.position);
            let a = (r[0] * dy[1] - r[1] * dy[0]) / det;
            let b = (dx[0] * r[1] - dx[1] * r[0]) / det;
            [
                o.uv[0] + (ex.uv[0] - o.uv[0]) * a,
                o.uv[1] + (ey.uv[1] - o.uv[1]) * b,
            ]
        };
        for v in ring.vertices() {
            let uv = uv_at(v.position);
            assert!((uv[0] - v.uv[0]).abs() < 1e-5 && (uv[1] - v.uv[1]).abs() < 1e-5);
            assert_eq!(v.colour, c[0].colour);
        }
        // The quads keep `push`'s winding and cover the sprite less the octagon
        // inscribed in the ellipse of semi-axes 48 × 45 pixels.
        let whole_area = quad_area(c);
        let quads: Vec<f32> = ring.vertices().chunks(4).map(quad_area).collect();
        assert!(quads.iter().all(|a| a.signum() == whole_area.signum()));
        let octagon = 2.0 * std::f32::consts::SQRT_2 * 48.0 * 45.0;
        let covered: f32 = quads.iter().sum();
        assert!((covered - (whole_area.abs() - octagon) * whole_area.signum()).abs() < 0.5);
        // The outer corners are the whole quad's, bit for bit.
        for corner in c {
            assert!(ring.vertices().iter().any(|v| v == corner));
        }
    }

    #[test]
    fn rings_of_uneven_holes_are_made_of_convex_quads() {
        let s = ring_sprite();
        let mut whole = SpriteBatch::with_capacity(1);
        whole.push(&s);
        let whole_area = quad_area(whole.vertices());
        let [w, h] = s.size;
        for [hx, hy] in [[0.5, 0.2], [0.2, 0.5], [0.45, 0.25], [0.7, 0.3]] {
            let mut ring = SpriteBatch::with_capacity(RING_QUADS);
            ring.push_ring(&s, [hx, hy]);
            for q in ring.vertices().chunks(4) {
                // No turn goes against the whole quad's: convex, and split into two
                // triangles along either diagonal without folding.
                for i in 0..4 {
                    let (a, b, c) = (
                        q[i].position,
                        q[(i + 1) % 4].position,
                        q[(i + 2) % 4].position,
                    );
                    let turn = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
                    // A hole of half the size meets the side: that triangle is empty.
                    assert!(turn * whole_area >= 0.0, "{hx}, {hy}: {q:?}");
                }
            }
            let octagon = 2.0 * std::f32::consts::SQRT_2 * hx.min(0.5) * w * hy.min(0.5) * h;
            let covered: f32 = ring.vertices().chunks(4).map(quad_area).sum();
            let expected = (whole_area.abs() - octagon) * whole_area.signum();
            assert!((covered - expected).abs() < 0.5, "{hx}, {hy}");
        }
    }

    #[test]
    fn a_small_hole_draws_one_quad() {
        let s = ring_sprite();
        let mut whole = SpriteBatch::with_capacity(1);
        whole.push(&s);
        for hole in [[0.0, 0.0], [0.1, 0.4], [0.4, 0.1], [f32::NAN, 0.4]] {
            let mut ring = SpriteBatch::with_capacity(1);
            ring.push_ring(&s, hole);
            assert_eq!(ring.vertices(), whole.vertices(), "{hole:?}");
        }
    }

    #[test]
    fn rings_extend_the_batch_of_the_same_texture() {
        let mut batch = SpriteBatch::with_capacity(RING_QUADS + 2);
        let s = ring_sprite();
        batch.push(&s);
        batch.push_ring(&s, [0.45, 0.45]);
        batch.push(&sprite(7, Blend::Alpha));
        let quads: Vec<_> = batch
            .batches()
            .iter()
            .map(|b| (b.first_quad, b.quads))
            .collect();
        assert_eq!(
            quads,
            [(0, RING_QUADS as u32 + 1), (RING_QUADS as u32 + 1, 1)]
        );
    }

    #[test]
    fn affine_about_keeps_its_pivot_and_turns_clockwise() {
        let map = Affine::about([10.0, 20.0], 2.0, std::f32::consts::FRAC_PI_2, [0.0, 0.0]);
        assert_close(&[map.apply([10.0, 20.0])], &[[10.0, 20.0]]);
        // Right of the pivot goes below it (y down), twice as far.
        assert_close(&[map.apply([11.0, 20.0])], &[[10.0, 22.0]]);
        let moved = Affine::about([10.0, 20.0], 1.0, 0.0, [3.0, -4.0]);
        assert_close(&[moved.apply([0.0, 0.0])], &[[3.0, -4.0]]);
        assert!(Affine::default().is_identity());
    }

    #[test]
    fn then_after_applies_the_inner_map_first() {
        let inner = Affine::about([0.0, 0.0], 1.0, 0.0, [5.0, 0.0]);
        let outer = Affine::about([0.0, 0.0], 2.0, 0.0, [0.0, 0.0]);
        let both = outer.then_after(&inner);
        // (1, 1) → (6, 1) → (12, 2).
        assert_close(&[both.apply([1.0, 1.0])], &[[12.0, 2.0]]);
        let p = [3.0, -7.0];
        let a = Affine::about([1.0, 2.0], 0.7, 0.3, [4.0, 5.0]);
        let b = Affine::about([-3.0, 8.0], 1.3, -1.1, [-2.0, 1.0]);
        assert_close(&[a.then_after(&b).apply(p)], &[a.apply(b.apply(p))]);
    }

    #[test]
    fn gamma_sets_the_power_and_survives_placing() {
        let projection = Projection::pixels(Extent::new(800, 600));
        assert_eq!(projection.power(), 1.0, "drawn as they are");
        let bright = projection.with_gamma(2.0);
        assert_eq!(bright.power(), 0.5);
        assert_eq!(bright.0, projection.0, "the matrix is the same");
        let placed = bright
            .transformed(&Affine::about([10.0, 20.0], 2.0, 0.3, [5.0, 0.0]))
            .scaled(1.5, [100.0, 50.0]);
        assert_eq!(placed.power(), 0.5);
        for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(projection.with_gamma(bad).power(), 1.0, "{bad}");
        }
        // The `Globals` block: the matrix, then the parameters.
        assert_eq!(size_of::<Projection>(), 80);
    }

    #[test]
    fn transformed_projection_projects_the_mapped_point() {
        let projection = Projection::pixels(Extent::new(800, 600));
        let map = Affine::about([400.0, 300.0], 0.85, 0.017, [0.0, 10.0]);
        let scaled = projection.transformed(&map).scaled(1.5, [100.0, 50.0]);
        for p in [[0.0, 0.0], [12.0, -30.0], [200.0, 150.0]] {
            let placed = [100.0 + p[0] * 1.5, 50.0 + p[1] * 1.5];
            assert_close(&[scaled.apply(p)], &[projection.apply(map.apply(placed))]);
        }
        assert_eq!(projection.transformed(&Affine::IDENTITY), projection);
    }

    #[test]
    fn transform_from_moves_and_tints_only_the_later_sprites() {
        let mut batch = SpriteBatch::new();
        batch.push(&sprite(1, Blend::Alpha));
        batch.push(&Sprite {
            colour: Color {
                r: 0.2,
                g: 1.0,
                b: 0.0,
                a: 0.5,
            },
            ..sprite(1, Blend::Alpha)
        });
        let map = Affine::about([0.0, 0.0], 1.0, 0.0, [10.0, 0.0]);
        let grey = 128.0 / 255.0;
        batch.transform_from(1, &map, [grey, grey, grey, 0.5]);
        assert_eq!(batch.vertices()[0].position, [0.0, 0.0]);
        assert_eq!(batch.vertices()[0].colour, [1.0; 4]);
        assert_eq!(batch.vertices()[4].position, [10.0, 0.0]);
        let [r, g, b, a] = batch.vertices()[4].colour;
        // In linear light: white times the grey is the grey, 0.2 goes darker than 0.2·grey.
        assert!((g - grey).abs() < 1e-5);
        assert!((r - 0.080).abs() < 0.002, "{r}");
        assert_eq!((b, a), (0.0, 0.25));
    }

    #[test]
    fn tint_srgb_with_white_changes_nothing() {
        let c = [0.3, 0.6, 0.9, 0.7];
        assert_eq!(tint_srgb(c, [1.0; 4]), c);
    }

    #[test]
    fn quad_corners_follow_position_size_and_uv() {
        let mut batch = SpriteBatch::new();
        let uv = UvRect {
            u0: 0.25,
            v0: 0.5,
            u1: 0.75,
            v1: 1.0,
        };
        batch.push(&Sprite {
            colour: RED,
            ..Sprite::new(TextureId(3), uv, [10.0, 20.0], [4.0, 2.0])
        });
        assert_eq!(
            positions(&batch),
            [[10.0, 20.0], [14.0, 20.0], [14.0, 22.0], [10.0, 22.0]]
        );
        let uvs: Vec<_> = batch.vertices().iter().map(|v| v.uv).collect();
        assert_eq!(uvs, [[0.25, 0.5], [0.75, 0.5], [0.75, 1.0], [0.25, 1.0]]);
        assert!(
            batch
                .vertices()
                .iter()
                .all(|v| v.colour == [1.0, 0.0, 0.0, 1.0])
        );
    }

    #[test]
    fn origin_is_placed_at_position() {
        let mut batch = SpriteBatch::new();
        batch.push(&Sprite {
            origin: [2.0, 1.0],
            ..Sprite::new(TextureId(0), UvRect::FULL, [10.0, 20.0], [4.0, 2.0])
        });
        assert_eq!(
            positions(&batch),
            [[8.0, 19.0], [12.0, 19.0], [12.0, 21.0], [8.0, 21.0]]
        );
    }

    #[test]
    fn rotates_clockwise_around_origin() {
        let mut batch = SpriteBatch::new();
        batch.push(&Sprite {
            origin: [2.0, 1.0],
            rotation: std::f32::consts::FRAC_PI_2,
            ..Sprite::new(TextureId(0), UvRect::FULL, [10.0, 20.0], [4.0, 2.0])
        });
        // A quarter turn clockwise (y down): the top edge becomes the right edge.
        assert_close(
            &positions(&batch),
            &[[11.0, 18.0], [11.0, 22.0], [9.0, 22.0], [9.0, 18.0]],
        );
    }

    #[test]
    fn merges_neighbours_and_keeps_order() {
        let mut batch = SpriteBatch::new();
        for s in [
            sprite(1, Blend::Alpha),
            sprite(1, Blend::Alpha),
            sprite(2, Blend::Alpha),
            sprite(2, Blend::Additive),
            sprite(2, Blend::Additive),
            sprite(1, Blend::Alpha),
        ] {
            batch.push(&s);
        }
        let b = |texture, blend, first_quad, quads| Batch {
            texture: TextureId(texture),
            blend,
            first_quad,
            quads,
        };
        assert_eq!(
            batch.batches(),
            [
                b(1, Blend::Alpha, 0, 2),
                b(2, Blend::Alpha, 2, 1),
                b(2, Blend::Additive, 3, 2),
                b(1, Blend::Alpha, 5, 1),
            ]
        );
        assert_eq!(batch.len(), 6);
        batch.clear();
        assert!(batch.is_empty());
        assert!(batch.batches().is_empty());
    }

    #[test]
    fn projection_maps_pixels_to_clip_space() {
        let p = Projection::pixels(Extent::new(200, 100));
        assert_eq!(p.apply([0.0, 0.0]), [-1.0, 1.0]);
        assert_eq!(p.apply([200.0, 100.0]), [1.0, -1.0]);
        assert_eq!(p.apply([100.0, 25.0]), [0.0, 0.5]);
    }

    #[test]
    fn scaled_projection_places_local_points() {
        let p = Projection::pixels(Extent::new(200, 100));
        let local = p.scaled(2.0, [50.0, 10.0]);
        assert_close(&[local.apply([0.0, 0.0])], &[p.apply([50.0, 10.0])]);
        assert_close(&[local.apply([25.0, 20.0])], &[p.apply([100.0, 50.0])]);
    }

    #[test]
    fn quad_indices_cover_u16_range() {
        let bytes = quad_indices(MAX_QUADS_PER_DRAW);
        let indices: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_ne_bytes(*c))
            .collect();
        assert_eq!(&indices[..12], &[0, 1, 2, 2, 3, 0, 4, 5, 6, 6, 7, 4]);
        assert_eq!(indices.iter().max(), Some(&u16::MAX));
        assert_eq!(indices.len() as u32, MAX_QUADS_PER_DRAW * 6);
    }

    /// Texture ids resolve to themselves times 10; id 0 is missing.
    fn resolve(id: TextureId) -> Option<&'static u32> {
        const TEXTURES: [u32; 4] = [0, 10, 20, 30];
        TEXTURES.get(id.0 as usize).filter(|t| **t != 0)
    }

    fn setup(slots: usize) -> (Fake, SpriteRenderer<Fake>) {
        let mut device = Fake::default();
        let renderer = SpriteRenderer::new(&mut device, slots).expect("renderer");
        (device, renderer)
    }

    const P: Projection = Projection([0.0; 16], PLAIN_PARAMS);

    #[test]
    fn draws_each_batch_with_its_pipeline_and_texture() {
        let (mut d, mut r) = setup(3);
        let mut batch = SpriteBatch::new();
        for s in [
            sprite(1, Blend::Alpha),
            sprite(1, Blend::Alpha),
            sprite(2, Blend::Additive),
        ] {
            batch.push(&s);
        }
        let stats = r.draw(&mut d, &batch, &P, resolve).expect("draw");
        assert_eq!(
            stats,
            SpriteStats {
                sprites: 3,
                batches: 2,
                draw_calls: 2
            }
        );
        let Some(Call::Vertices { buffer: vb, .. }) = d.draws().get(2).copied() else {
            panic!("{:?}", d.log)
        };
        assert_eq!(
            d.draws(),
            [
                Call::Pipeline(Blend::Alpha),
                Call::Texture(10),
                Call::Vertices {
                    buffer: vb,
                    offset: 0
                },
                Call::DrawIndexed(12),
                Call::Pipeline(Blend::Additive),
                Call::Texture(20),
                Call::Vertices {
                    buffer: vb,
                    offset: 2 * 4 * 32
                },
                Call::DrawIndexed(6),
            ]
        );
        // One upload of all vertices, one of the projection.
        let writes: Vec<_> = d
            .log
            .iter()
            .filter_map(|c| match c {
                Call::Write { len, .. } => Some(*len),
                _ => None,
            })
            .collect();
        assert_eq!(writes, [3 * 4 * 32, 80]);
    }

    #[test]
    fn draws_ranges_of_one_upload() {
        let (mut d, mut r) = setup(1);
        let mut batch = SpriteBatch::new();
        for s in [
            sprite(1, Blend::Alpha),
            sprite(1, Blend::Alpha),
            sprite(1, Blend::Alpha),
            sprite(2, Blend::Additive),
        ] {
            batch.push(&s);
        }
        let uploaded = r.upload(&mut d, &batch, &P, resolve).expect("upload");
        let first = r
            .draw_range(&mut d, &uploaded, &batch, 0..2, resolve)
            .expect("first part");
        let rest = r
            .draw_range(&mut d, &uploaded, &batch, 2..4, resolve)
            .expect("second part");
        let empty = r
            .draw_range(&mut d, &uploaded, &batch, 4..9, resolve)
            .expect("past the end");
        assert_eq!(
            [first, rest, empty],
            [
                SpriteStats {
                    sprites: 2,
                    batches: 1,
                    draw_calls: 1
                },
                SpriteStats {
                    sprites: 2,
                    batches: 2,
                    draw_calls: 2
                },
                SpriteStats::default(),
            ]
        );
        let quad = 4 * 32;
        let draws: Vec<_> = d
            .draws()
            .into_iter()
            .filter_map(|c| match c {
                Call::Vertices { offset, .. } => Some(Call::Vertices { buffer: 0, offset }),
                Call::DrawIndexed(_) | Call::Texture(_) => Some(c),
                _ => None,
            })
            .collect();
        assert_eq!(
            draws,
            [
                Call::Texture(10),
                Call::Vertices {
                    buffer: 0,
                    offset: 0
                },
                Call::DrawIndexed(12),
                Call::Texture(10),
                Call::Vertices {
                    buffer: 0,
                    offset: 2 * quad
                },
                Call::DrawIndexed(6),
                Call::Texture(20),
                Call::Vertices {
                    buffer: 0,
                    offset: 3 * quad
                },
                Call::DrawIndexed(6),
            ]
        );
        // One slot for the whole batch: a second upload this frame has none left.
        assert!(matches!(
            r.upload(&mut d, &batch, &P, resolve),
            Err(SpriteError::OutOfSlots { slots: 1 })
        ));
    }

    #[test]
    fn splits_batches_past_the_u16_range() {
        let (mut d, mut r) = setup(1);
        let mut batch = SpriteBatch::new();
        let n = MAX_QUADS_PER_DRAW * 2 + 5;
        for _ in 0..n {
            batch.push(&sprite(1, Blend::Alpha));
        }
        let stats = r.draw(&mut d, &batch, &P, resolve).expect("draw");
        assert_eq!(stats.batches, 1);
        assert_eq!(stats.draw_calls, 3);
        let draws: Vec<_> = d
            .draws()
            .into_iter()
            .filter_map(|c| match c {
                Call::Vertices { offset, .. } => Some(Call::Vertices { buffer: 0, offset }),
                Call::DrawIndexed(_) => Some(c),
                _ => None,
            })
            .collect();
        let quad = 4 * 32;
        let max = u64::from(MAX_QUADS_PER_DRAW);
        assert_eq!(
            draws,
            [
                Call::Vertices {
                    buffer: 0,
                    offset: 0
                },
                Call::DrawIndexed(MAX_QUADS_PER_DRAW * 6),
                Call::Vertices {
                    buffer: 0,
                    offset: max * quad
                },
                Call::DrawIndexed(MAX_QUADS_PER_DRAW * 6),
                Call::Vertices {
                    buffer: 0,
                    offset: 2 * max * quad
                },
                Call::DrawIndexed(5 * 6),
            ]
        );
    }

    #[test]
    fn rotates_through_slots_and_grows_buffers() {
        let (mut d, mut r) = setup(2);
        let mut batch = SpriteBatch::new();
        batch.push(&sprite(1, Blend::Alpha));
        let vertex_buffer = |d: &Fake| match d.draws()[2] {
            Call::Vertices { buffer, .. } => buffer,
            c => panic!("{c:?}"),
        };
        let mut used = Vec::new();
        for _ in 0..4 {
            d.log.clear();
            r.begin_frame();
            r.draw(&mut d, &batch, &P, resolve).expect("draw");
            used.push(vertex_buffer(&d));
        }
        assert_ne!(used[0], used[1]);
        assert_eq!(used[0], used[2]);
        assert_eq!(used[1], used[3]);

        // More than the minimum buffer: the slot's buffer is replaced by a larger one.
        let quads = MIN_VERTEX_BUFFER / (4 * 32) + 1;
        for _ in 0..quads {
            batch.push(&sprite(1, Blend::Alpha));
        }
        d.log.clear();
        r.begin_frame();
        r.draw(&mut d, &batch, &P, resolve).expect("draw");
        let grown = vertex_buffer(&d);
        assert_ne!(grown, used[0]);
        assert!(!d.live_buffers.iter().any(|(id, _)| *id == used[0]));
        let size = d
            .live_buffers
            .iter()
            .find(|(id, _)| *id == grown)
            .unwrap()
            .1;
        assert_eq!(size, (2 * MIN_VERTEX_BUFFER).next_power_of_two());

        r.destroy(&mut d);
        assert!(d.is_empty(), "{:?}", d.live_buffers);
    }

    #[test]
    fn missing_texture_draws_nothing() {
        let (mut d, mut r) = setup(1);
        let mut batch = SpriteBatch::new();
        batch.push(&sprite(1, Blend::Alpha));
        batch.push(&sprite(0, Blend::Alpha));
        let err = r.draw(&mut d, &batch, &P, resolve).unwrap_err();
        assert!(matches!(err, SpriteError::MissingTexture(TextureId(0))));
        assert!(d.log.is_empty(), "{:?}", d.log);
        // An empty batch draws nothing and needs no textures.
        batch.clear();
        assert_eq!(
            r.draw(&mut d, &batch, &P, resolve).unwrap(),
            SpriteStats::default()
        );
        assert!(d.log.is_empty());
    }

    #[test]
    fn steady_frames_do_not_allocate() {
        let (mut d, mut r) = setup(3);
        d.log.reserve(10_000);
        let mut batch = SpriteBatch::new();
        let mut frame = |batch: &mut SpriteBatch, d: &mut Fake| {
            d.log.clear();
            r.begin_frame();
            batch.clear();
            for i in 0..500u32 {
                batch.push(&Sprite {
                    rotation: i as f32 * 0.01,
                    ..sprite(1 + i / 100 % 3, Blend::Alpha)
                });
            }
            r.draw(d, batch, &P, resolve).expect("draw")
        };
        // Warm up: grow the batch and every slot's buffer.
        for _ in 0..3 {
            frame(&mut batch, &mut d);
        }
        let (stats, allocs) = slam_testkit::count_allocs(|| {
            let mut total = SpriteStats::default();
            for _ in 0..100 {
                total += frame(&mut batch, &mut d);
            }
            total
        });
        assert_eq!(allocs.total(), 0, "steady frames allocated: {allocs}");
        assert_eq!(stats.sprites, 500 * 100);
        assert_eq!(stats.draw_calls, 5 * 100);
    }

    #[test]
    fn limits_draws_per_frame_to_the_slots() {
        let (mut d, mut r) = setup(2);
        let mut batch = SpriteBatch::new();
        batch.push(&sprite(1, Blend::Alpha));
        r.draw(&mut d, &batch, &P, resolve).expect("first");
        r.draw(&mut d, &batch, &P, resolve).expect("second");
        d.log.clear();
        let err = r.draw(&mut d, &batch, &P, resolve).unwrap_err();
        assert!(matches!(err, SpriteError::OutOfSlots { slots: 2 }));
        assert!(d.log.is_empty());
        r.begin_frame();
        r.draw(&mut d, &batch, &P, resolve).expect("next frame");
    }

    #[test]
    fn splits_exactly_at_the_limit_and_mid_recording() {
        let (mut d, mut r) = setup(1);
        let mut batch = SpriteBatch::new();
        batch.push(&sprite(2, Blend::Alpha));
        for _ in 0..MAX_QUADS_PER_DRAW {
            batch.push(&sprite(1, Blend::Alpha));
        }
        let stats = r.draw(&mut d, &batch, &P, resolve).expect("draw");
        assert_eq!((stats.batches, stats.draw_calls), (2, 2));
        batch.push(&sprite(1, Blend::Alpha));
        d.log.clear();
        r.begin_frame();
        let stats = r.draw(&mut d, &batch, &P, resolve).expect("draw");
        assert_eq!((stats.batches, stats.draw_calls), (2, 3));
        let offsets: Vec<_> = d
            .draws()
            .into_iter()
            .filter_map(|c| match c {
                Call::Vertices { offset, .. } => Some(offset / (4 * 32)),
                _ => None,
            })
            .collect();
        assert_eq!(offsets, [0, 1, 1 + u64::from(MAX_QUADS_PER_DRAW)]);
    }

    #[test]
    fn sprite_shaders_fit_the_sprite_pipelines() {
        for shader in [&shaders::SPRITE, &shaders::MSDF, &shaders::MSDF_OUTLINE] {
            let mut d = Fake::default();
            let r = SpriteRenderer::with_shader(&mut d, 1, shader).expect("renderer");
            assert!(r.pipelines.iter().all(|p| p.shader == shader.name));
            // The batcher binds what `sprite.wgsl` declares, at the same slots; only the
            // sprite shader reads the frame's parameters in its fragment stage (ADR-0246).
            for binding in shader.glsl.bindings {
                assert!(
                    shaders::SPRITE.glsl.bindings.contains(binding),
                    "{}: {binding:?}",
                    shader.name
                );
            }
            r.destroy(&mut d);
        }
    }

    #[test]
    fn failed_creation_frees_what_was_made() {
        // 7 pipelines, the index buffer and 3 uniform buffers.
        for fail_after in 0..11 {
            let mut d = Fake::failing_after(fail_after);
            assert!(SpriteRenderer::new(&mut d, 3).is_err());
            assert!(d.is_empty(), "fail after {fail_after}");
        }
        let mut d = Fake::failing_after(11);
        let mut r = SpriteRenderer::new(&mut d, 3).expect("renderer");
        // A failed buffer growth leaves the slot empty, to be made on the next draw.
        let mut batch = SpriteBatch::new();
        batch.push(&sprite(1, Blend::Alpha));
        assert!(matches!(
            r.draw(&mut d, &batch, &P, resolve),
            Err(SpriteError::Device(_))
        ));
        d.fail_after = None;
        r.begin_frame();
        r.draw(&mut d, &batch, &P, resolve).expect("draw");
        r.destroy(&mut d);
        assert!(d.is_empty());
    }
}
