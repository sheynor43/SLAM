//! The player's own images on the results screen (ADR-0302): lazer's `SkinnableSprite`
//! elements of a results layout, a still image or a GIF's frame each, drawn among the parts
//! in the layout's order.

use slam_render::atlas::UvRect;
use slam_render::sprite::Affine;
use slam_render::textures::TextureId;

use crate::hud_layout::{Anchor, LayoutElement};

/// The images a results screen draws at most; further ones are left out.
pub const MAX_IMAGES: usize = 16;

/// What an image element shows now: a part of a texture, and its size in the image's own
/// pixels (the file's, less its density).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageFrame {
    pub texture: TextureId,
    pub uv: UvRect,
    pub size: [f32; 2],
}

/// The frames of a section's images, by the index of their element. `Copy`: no heap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageFrames {
    items: [(usize, Option<ImageFrame>); MAX_IMAGES],
    len: usize,
}

impl Default for ImageFrames {
    fn default() -> ImageFrames {
        ImageFrames {
            items: [(usize::MAX, None); MAX_IMAGES],
            len: 0,
        }
    }
}

impl ImageFrames {
    /// Adds the frame of element `element`; nothing once full.
    pub fn push(&mut self, element: usize, frame: ImageFrame) {
        if self.len < MAX_IMAGES {
            self.items[self.len] = (element, Some(frame));
            self.len += 1;
        }
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn get(&self, element: usize) -> Option<ImageFrame> {
        self.items[..self.len]
            .iter()
            .find(|(e, _)| *e == element)
            .and_then(|(_, f)| *f)
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// Whether `element` is an image: lazer's `SkinnableSprite`.
pub fn is_image(element: &LayoutElement) -> bool {
    crate::hud_editor::is_image(element)
}

/// An image element of a section where the board places it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedImage {
    /// Its element's index in the section.
    pub element: usize,
    /// How many parts are drawn before it: it goes over them and under the rest.
    pub before: usize,
    anchor: Anchor,
    origin: Anchor,
    position: [f32; 2],
    scale: [f32; 2],
    rotation: f32,
    pub alpha: f32,
    /// Its own colours (ADR-0313): on an image only the tint, brightness and contrast show.
    pub grade: slam_render::grade::Grade,
}

impl PlacedImage {
    /// The image element `e`, index `element` in its section, `before` parts drawn under
    /// it; `None` for any other element or a hidden one.
    pub fn of(element: usize, before: usize, e: &LayoutElement) -> Option<PlacedImage> {
        (is_image(e) && e.visible && e.sprite.is_some()).then_some(PlacedImage {
            element,
            before,
            anchor: e.anchor,
            origin: e.origin,
            position: e.position,
            scale: e.scale,
            rotation: e.rotation,
            alpha: e.alpha.clamp(0.0, 1.0),
            grade: super::grade::grade_of(e),
        })
    }

    /// Its box in its own pixels, for an image `size` pixels big in a window of `width` ×
    /// `height` whose screen unit is `unit` pixels: an image pixel is a pixel of the 1080
    /// pixels high mockup, so a picture as big as the screen fills it at scale 1.
    pub fn own_size(size: [f32; 2], scale: f32) -> [f32; 2] {
        size.map(|side| side * scale)
    }

    /// From its own pixels (`size` big) to the window's, at the interface scale `k`.
    pub fn map(&self, width: f32, height: f32, unit: f32, size: [f32; 2], k: f32) -> Affine {
        let anchor = self.anchor.fraction();
        let origin = self.origin.fraction();
        let at = [
            anchor[0] * width + self.position[0] * k * unit,
            anchor[1] * height + self.position[1] * k * unit,
        ];
        let pivot = [origin[0] * size[0], origin[1] * size[1]];
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        let [sx, sy] = self.scale.map(|s| s * k);
        let (a, b, c, d) = (cos * sx, sin * sx, -sin * sy, cos * sy);
        Affine {
            a,
            b,
            c,
            d,
            tx: at[0] - (a * pivot[0] + c * pivot[1]),
            ty: at[1] - (b * pivot[0] + d * pivot[1]),
        }
    }
}
