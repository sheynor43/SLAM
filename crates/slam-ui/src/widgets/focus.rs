//! Shared marks of the controls (ADR-0210): the keyboard focus ring and the "changed" dot.

use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};

use crate::menu::Rect;
use crate::theme::Theme;

/// The keyboard focus ring: an outline in the controls' accent around `rect`, one gap
/// outside it, with the corner radius of a button.
pub fn push_focus_ring(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    rect: &Rect,
    theme: &Theme,
    scale: f32,
) {
    push_focus_ring_rounded(
        shapes,
        white,
        rect,
        theme.button_radius * scale,
        theme,
        scale,
    );
}

/// [`push_focus_ring`] around a control whose own corners have `radius` pixels (a pill's
/// is half its height).
pub fn push_focus_ring_rounded(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    rect: &Rect,
    radius: f32,
    theme: &Theme,
    scale: f32,
) {
    let gap = theme.focus_ring_gap * scale;
    let width = theme.focus_ring_width * scale;
    shapes.push_shape(&Shape {
        radius: radius + gap,
        outline: width,
        ..Shape::new(
            white.texture,
            white.uv,
            [rect.x - gap - width, rect.y - gap - width],
            [
                rect.width + 2.0 * (gap + width),
                rect.height + 2.0 * (gap + width),
            ],
            theme.control_accent,
        )
    });
}

/// A small dot in the controls' accent whose centre is `centre`: marks a setting that
/// differs from its default. `opacity` fades it.
pub fn push_changed_dot(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    centre: [f32; 2],
    theme: &Theme,
    scale: f32,
    opacity: f32,
) {
    let size = theme.changed_dot_size * scale;
    shapes.push_shape(&Shape {
        radius: size / 2.0,
        ..Shape::new(
            white.texture,
            white.uv,
            [centre[0] - size / 2.0, centre[1] - size / 2.0],
            [size, size],
            crate::theme::faded(theme.control_accent, opacity),
        )
    });
}
