//! Shared marks of the controls (ADR-0210): the keyboard focus ring and the "changed" dot.

use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::Affine;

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
    opacity: f32,
) {
    push_focus_ring_rounded(
        shapes,
        white,
        rect,
        theme.button_radius * scale,
        theme,
        scale,
        opacity,
    );
}

/// [`push_focus_ring`] around a control whose own corners have `radius` pixels (a pill's
/// is half its height). `opacity` fades it with its control.
pub fn push_focus_ring_rounded(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    rect: &Rect,
    radius: f32,
    theme: &Theme,
    scale: f32,
    opacity: f32,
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
            crate::theme::faded(theme.control_accent, opacity),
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

/// Draws one bar: the batch, its centre, its size and how far it is turned.
type BarFn<'a> = dyn FnMut(&mut ShapeBatch, [f32; 2], [f32; 2], f32) + 'a;

/// Most shapes [`push_dashed_outline`] writes: four edges of dashes and a dash at each corner.
pub const DASHED_OUTLINE_MAX: usize = 4 * 24 + 4;

/// A dashed outline `width` thick round `rect`, whose corners have `radius`: short bars along
/// the straight edges and one turned bar across each corner (an approximation of its arc),
/// in `colour`, for an empty slot. Does not allocate once the batch has room: at most
/// [`DASHED_OUTLINE_MAX`] shapes.
pub fn push_dashed_outline(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    rect: &Rect,
    radius: f32,
    width: f32,
    colour: slam_render::Color,
) {
    let dash = 4.0 * width.max(1.0);
    let gap = 2.5 * width.max(1.0);
    let radius = radius.min(rect.width / 2.0).min(rect.height / 2.0);
    let mut bar = |shapes: &mut ShapeBatch, centre: [f32; 2], size: [f32; 2], turn: f32| {
        let first = shapes.len();
        shapes.push_shape(&Shape {
            radius: width / 2.0,
            ..Shape::new(
                white.texture,
                white.uv,
                [centre[0] - size[0] / 2.0, centre[1] - size[1] / 2.0],
                size,
                colour,
            )
        });
        if turn != 0.0 {
            shapes.transform_from(
                first,
                &Affine::about(centre, 1.0, turn, [0.0, 0.0]),
                [1.0; 4],
            );
        }
    };
    let half = width / 2.0;
    // One edge: dashes evenly spread between its corners, along `x` or `y`.
    let edge = |shapes: &mut ShapeBatch,
                bar: &mut BarFn,
                from: f32,
                length: f32,
                fixed: f32,
                horizontal: bool| {
        if length <= 0.0 {
            return;
        }
        let count = ((length / (dash + gap)).round() as usize).clamp(1, 24);
        let pitch = length / count as f32;
        for k in 0..count {
            let at = from + pitch * (k as f32 + 0.5);
            if horizontal {
                bar(shapes, [at, fixed], [dash.min(pitch), width], 0.0);
            } else {
                bar(shapes, [fixed, at], [width, dash.min(pitch)], 0.0);
            }
        }
    };
    let (x0, y0) = (rect.x + half, rect.y + half);
    let (x1, y1) = (rect.x + rect.width - half, rect.y + rect.height - half);
    let r = (radius - half).max(0.0);
    edge(shapes, &mut bar, x0 + r, x1 - x0 - 2.0 * r, y0, true);
    edge(shapes, &mut bar, x0 + r, x1 - x0 - 2.0 * r, y1, true);
    edge(shapes, &mut bar, y0 + r, y1 - y0 - 2.0 * r, x0, false);
    edge(shapes, &mut bar, y0 + r, y1 - y0 - 2.0 * r, x1, false);
    if r > 0.0 {
        // The corner: a bar across the arc's chord, turned to it.
        let chord = r * std::f32::consts::SQRT_2;
        let turn = std::f32::consts::FRAC_PI_4;
        for (cx, cy, sx, sy) in [
            (x0 + r, y0 + r, -1.0, -1.0),
            (x1 - r, y0 + r, 1.0, -1.0),
            (x1 - r, y1 - r, 1.0, 1.0),
            (x0 + r, y1 - r, -1.0, 1.0),
        ] {
            let mid = std::f32::consts::FRAC_1_SQRT_2 * r;
            // The chord of a corner leans the way its diagonal does.
            let angle = if sx * sy > 0.0 { -turn } else { turn };
            bar(
                shapes,
                [cx + sx * mid, cy + sy * mid],
                [chord, width],
                angle,
            );
        }
    }
}
