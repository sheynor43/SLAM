//! The song select's corner logo as the mockup draws it (ADR-0237): thin bars around it by
//! the music's level, a pink ring a little outside with a soft glow, and a pink glow under
//! the logo. The main menu keeps lazer's visualiser; this is the song select's own.

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::Sprite;

use crate::menu::logo::{BARS, LogoSnapshot};
use crate::menu::view::{LogoArt, push_whole};
use crate::theme::{Theme, faded};

/// Every third bar is this pale pink, the rest white (`#ffd0ea`).
const PINK_BAR: Color = Color::rgb(1.0, 0.816, 0.918);

/// Draws the logo `size` across at `centre`, faded by `opacity`. `scale` is the layout's
/// pixels per reference unit. Does not allocate once the batch has room.
#[allow(clippy::too_many_arguments)]
pub(super) fn push(
    shapes: &mut ShapeBatch,
    art: &LogoArt,
    white: AtlasRegion,
    theme: &Theme,
    logo: &LogoSnapshot,
    centre: [f32; 2],
    size: f32,
    opacity: f32,
    scale: f32,
) {
    if opacity <= 0.0 || size <= 0.0 {
        return;
    }
    let m = &theme.song_mock;
    let drawn = size * logo.scale;
    let radius = drawn / 2.0;
    let circle = |reach: f32, colour: Color| Shape {
        radius: radius + reach,
        ..Shape::new(
            white.texture,
            white.uv,
            [centre[0] - radius - reach, centre[1] - radius - reach],
            [drawn + 2.0 * reach, drawn + 2.0 * reach],
            colour,
        )
    };
    if theme.effects {
        // The pink glow under the logo, and the ring's violet one.
        shapes.push_shape(&Shape {
            glow: m.logo_glow * scale,
            ..circle(
                0.0,
                faded(theme.control_accent, m.logo_glow_alpha * opacity),
            )
        });
        shapes.push_shape(&Shape {
            glow: m.ring_glow * scale,
            ..circle(
                m.logo_ring * scale,
                faded(theme.primary, m.ring_glow_alpha * opacity),
            )
        });
    }
    // The ring, a little outside the logo.
    shapes.push_shape(&Shape {
        outline: m.ring_width * scale,
        ..circle(
            m.logo_ring * scale,
            faded(theme.control_accent, m.ring_alpha * opacity),
        )
    });
    // The bars: butt-ended, white, longer and brighter with the level.
    let start = radius * (m.bars_radius / (m.logo_size / 2.0));
    let width = m.bars_width * scale;
    for (k, &level) in logo.bars.iter().enumerate().take(BARS) {
        // Calm when silent; the music's amplitudes are scaled up to fill the range.
        if level < crate::menu::logo::DEAD_ZONE {
            continue;
        }
        let level = (level * m.bars_gain).clamp(0.0, 1.0);
        let angle = std::f32::consts::TAU * k as f32 / BARS as f32 - std::f32::consts::FRAC_PI_2;
        let (sin, cos) = angle.sin_cos();
        let length = m.bars_min * scale + m.bars_span * scale * level;
        let mut bar = Sprite::new(
            white.texture,
            white.uv,
            [centre[0] + cos * start, centre[1] + sin * start],
            [width, length],
        );
        bar.origin = [width / 2.0, 0.0];
        bar.rotation = angle - std::f32::consts::FRAC_PI_2;
        let ink = if k % 3 == 0 { PINK_BAR } else { Color::WHITE };
        bar.colour = faded(ink, (m.bar_alpha + m.bar_gain * level) * opacity);
        shapes.push(&bar);
    }
    let layers = art.layers(drawn);
    push_whole(shapes, layers, &theme.logo, centre, drawn, opacity);
}
