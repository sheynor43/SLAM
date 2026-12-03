//! Where a layout element lands in a window: its anchor, origin, offset, scale and
//! rotation as one affine map from the element's own pixels to the window's.
//!
//! An element draws itself with its box's top-left corner at (0, 0), already at the
//! window's size ([`unit_scale`] pixels per screen unit), then [`LayoutElement::transform`]
//! moves it into place. The editor (M5) uses the same map.

use slam_render::sprite::Affine;

use super::{Anchor, LayoutElement};

/// The screen the offsets are given in, as stable's HUD and lazer's HUD JSON.
pub const SCREEN_UNITS: [f32; 2] = [640.0, 480.0];

/// Window pixels per screen unit: the 640x480 screen fitted inside the window.
pub fn unit_scale(width: f32, height: f32) -> f32 {
    (width / SCREEN_UNITS[0]).min(height / SCREEN_UNITS[1])
}

impl Anchor {
    /// The point as a fraction of a rectangle's size: `[0, 0]` top left, `[1, 1]` bottom
    /// right.
    pub fn fraction(self) -> [f32; 2] {
        match self {
            Self::TopLeft => [0.0, 0.0],
            Self::TopCentre => [0.5, 0.0],
            Self::TopRight => [1.0, 0.0],
            Self::CentreLeft => [0.0, 0.5],
            Self::Centre => [0.5, 0.5],
            Self::CentreRight => [1.0, 0.5],
            Self::BottomLeft => [0.0, 1.0],
            Self::BottomCentre => [0.5, 1.0],
            Self::BottomRight => [1.0, 1.0],
        }
    }
}

impl LayoutElement {
    /// The element at the in-game interface scale `factor` (ADR-0118): bigger or smaller
    /// about the screen point it is placed from, so an element at an edge stays there.
    /// Its scale and offset are multiplied; an attached element follows the one it is
    /// attached to (ADR-0112).
    pub fn scaled_by(&self, factor: f32) -> LayoutElement {
        let mut element = self.clone();
        element.scale = self.scale.map(|s| s * factor);
        element.position = self.position.map(|p| p * factor);
        element
    }

    /// The map from the element's own pixels (its box of `size` pixels with the top-left
    /// corner at (0, 0)) to a window of `width` × `height` pixels: the element's origin
    /// lands on the window's anchor point plus the offset; the scale (negative mirrors) and
    /// the rotation (degrees, clockwise on screen) turn the element about its origin, as a
    /// drawable's in osu-framework.
    pub fn transform(&self, width: f32, height: f32, size: [f32; 2]) -> Affine {
        let anchor = self.anchor.fraction();
        self.transform_from([anchor[0] * width, anchor[1] * height], width, height, size)
    }

    /// [`Self::transform`] with the origin placed from `point` (window pixels) instead of
    /// the screen's anchor point: for an element attached to another one (ADR-0112).
    pub fn transform_from(
        &self,
        point: [f32; 2],
        width: f32,
        height: f32,
        size: [f32; 2],
    ) -> Affine {
        let unit = unit_scale(width, height);
        let origin = self.origin.fraction();
        let at = [
            point[0] + self.position[0] * unit,
            point[1] + self.position[1] * unit,
        ];
        let pivot = [origin[0] * size[0], origin[1] * size[1]];
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        let [sx, sy] = self.scale;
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

/// What an element of the `pause` or `results` section does to the part of the screen it
/// names (ADR-0199): the screen's style lays the part out in its slot, and the element
/// places the part from a point of that slot. Fixed size, so a menu can carry it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlotPlacement {
    /// The point of the slot the offset is measured from.
    pub anchor: Anchor,
    /// The point of the part that lands there.
    pub origin: Anchor,
    /// Offset in 640x480 screen units.
    pub position: [f32; 2],
    /// Non-negative: a placed part is never mirrored.
    pub scale: [f32; 2],
    pub alpha: f32,
    pub visible: bool,
}

impl Default for SlotPlacement {
    /// The part where its style puts it.
    fn default() -> Self {
        SlotPlacement {
            anchor: Anchor::Centre,
            origin: Anchor::Centre,
            position: [0.0, 0.0],
            scale: [1.0, 1.0],
            alpha: 1.0,
            visible: true,
        }
    }
}

impl SlotPlacement {
    /// What `element` does; its rotation, perspective, sprite and attachment are not
    /// applied to a slot.
    pub fn of(element: &LayoutElement) -> SlotPlacement {
        SlotPlacement {
            anchor: element.anchor,
            origin: element.origin,
            position: element.position,
            scale: element.scale.map(f32::abs),
            alpha: element.alpha,
            visible: element.visible,
        }
    }

    /// What the first element of `kind` in `section` does; the style's own placement when
    /// there is none.
    pub fn find(section: &[LayoutElement], kind: &super::ComponentKind) -> SlotPlacement {
        section
            .iter()
            .find(|e| &e.component == kind)
            .map(SlotPlacement::of)
            .unwrap_or_default()
    }

    /// Whether the part stays in its slot: no offset, scale 1 and the origin on the anchor.
    pub fn keeps_the_slot(&self) -> bool {
        self.anchor == self.origin && self.position == [0.0, 0.0] && self.scale == [1.0, 1.0]
    }

    /// The factor text of the part is laid out at: the vertical scale.
    pub fn text_scale(&self) -> f32 {
        self.scale[1]
    }

    /// Top left and size of a part whose slot has top left `position` and size `size` (at
    /// scale 1) on a window of `width` × `height` pixels: its origin lands on the slot's
    /// anchor point plus the offset, its size times the scale.
    pub fn place(
        &self,
        position: [f32; 2],
        size: [f32; 2],
        width: f32,
        height: f32,
    ) -> ([f32; 2], [f32; 2]) {
        // Exactly the slot, not the slot give or take a rounding: the style's own layout.
        if self.keeps_the_slot() {
            return (position, size);
        }
        let unit = unit_scale(width, height);
        let anchor = self.anchor.fraction();
        let origin = self.origin.fraction();
        let placed = [size[0] * self.scale[0], size[1] * self.scale[1]];
        let at = |axis: usize| {
            position[axis] + anchor[axis] * size[axis] + self.position[axis] * unit
                - origin[axis] * placed[axis]
        };
        ([at(0), at(1)], placed)
    }
}
