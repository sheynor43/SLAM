//! The song select's corner logo as the mockup draws it (ADR-0237): thin bars around it by
//! the music's level, a pink ring a little outside with a soft glow, and a pink glow under
//! the logo. The main menu keeps lazer's visualiser; this is the song select's own.

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::Affine;

use crate::menu::logo::{BARS, LogoSnapshot};
use crate::menu::view::{LogoArt, push_whole};
use crate::theme::{Theme, faded};

/// Every third bar is this pale pink, the rest white (`#ffd0ea`).
const PINK_BAR: Color = Color::rgb(1.0, 0.816, 0.918);

/// Draws the logo `size` across at `centre`, faded by `opacity`. `scale` is the layout's
/// pixels per reference unit. Does not allocate once the batch has room.
#[allow(clippy::too_many_arguments)]
pub(super) fn push(
    bars: &mut Bars,
    now_ns: u64,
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
    // The bars: thin, butt-ended, exactly radial and evenly spaced, white with every third
    // pale pink, longer and brighter with the (smoothed) level.
    let levels = bars.update(&logo.bars, now_ns, m.bars_gain);
    let start = radius * (m.bars_radius / (m.logo_size / 2.0));
    let width = m.bars_width * scale;
    for (k, &level) in levels.iter().enumerate() {
        // A bar grows out of nothing instead of popping in.
        let grow = (level / BAR_GROW).min(1.0);
        let grow = grow * grow * (3.0 - 2.0 * grow);
        if grow <= 0.0 {
            continue;
        }
        let length = (m.bars_min + m.bars_span * level) * scale * grow;
        let ink = if k % 3 == 0 { PINK_BAR } else { Color::WHITE };
        let first = shapes.len();
        shapes.push_shape(&Shape::new(
            white.texture,
            white.uv,
            [centre[0] - width / 2.0, centre[1] - start - length],
            [width, length],
            faded(ink, (m.bar_alpha + m.bar_gain * level) * opacity * grow),
        ));
        // Turned about the logo's centre, the shape's edge stays smooth.
        let turn = Affine::about(
            centre,
            1.0,
            std::f32::consts::TAU * k as f32 / BARS as f32,
            [0.0, 0.0],
        );
        shapes.transform_from(first, &turn, [1.0; 4]);
    }
    let layers = art.layers(drawn);
    push_whole(shapes, layers, &theme.logo, centre, drawn, opacity);
}

/// The level below which a bar is still growing out of nothing.
const BAR_GROW: f32 = 0.04;
/// How fast a bar rises to a louder level and falls to a quieter one, nanoseconds of the
/// time constant: a quick attack and a slower decay, as lazer's visualiser has.
const ATTACK_NS: f64 = 25_000_000.0;
const DECAY_NS: f64 = 140_000_000.0;

/// The levels the bars show: the music's, smoothed across neighbours and in time, the same
/// on both sides of the logo.
#[derive(Clone, Debug)]
pub(super) struct Bars {
    level: [f32; BARS],
    last_ns: u64,
}

impl Default for Bars {
    fn default() -> Bars {
        Bars {
            level: [0.0; BARS],
            last_ns: 0,
        }
    }
}

impl Bars {
    /// Moves the shown levels towards `raw` (scaled up by `gain`) for the time since the last
    /// call; the shown levels.
    fn update(&mut self, raw: &[f32; BARS], now_ns: u64, gain: f32) -> &[f32; BARS] {
        let dt = now_ns.saturating_sub(self.last_ns).min(100_000_000) as f64;
        self.last_ns = now_ns;
        // Mirrored about the vertical axis, then a small blur across the neighbours.
        let mirrored = |k: usize| raw[k.min(BARS - k) % BARS];
        let mut target = [0.0f32; BARS];
        for (k, t) in target.iter_mut().enumerate() {
            let (a, b, c) = (
                mirrored((k + BARS - 1) % BARS),
                mirrored(k),
                mirrored((k + 1) % BARS),
            );
            *t = ((a + 2.0 * b + c) * 0.25 * gain).clamp(0.0, 1.0);
        }
        for (shown, to) in self.level.iter_mut().zip(target) {
            let tau = if to > *shown { ATTACK_NS } else { DECAY_NS };
            let step = 1.0 - (-dt / tau).exp() as f32;
            *shown += (to - *shown) * step;
        }
        &self.level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    #[test]
    fn the_bars_are_symmetric_blurred_and_rise_faster_than_they_fall() {
        let mut raw = [0.0f32; BARS];
        raw[20] = 0.5;
        let mut bars = Bars::default();
        bars.update(&raw, 0, 1.0);
        let rising = *bars.update(&raw, 16 * MS, 1.0);
        // The spike shows on both sides of the logo and spreads to its neighbours.
        assert!(rising[20] > 0.0 && (rising[20] - rising[BARS - 20]).abs() < 1e-6);
        assert!(rising[19] > 0.0 && rising[19] < rising[20]);
        assert!((rising[19] - rising[21]).abs() < 1e-6);
        assert_eq!(rising[40], 0.0);
        // A level takes the same time to rise through half a step as to fall through one.
        let up = rising[20];
        let mut bars = Bars::default();
        bars.update(&raw, 0, 1.0);
        let mut now = 16 * MS;
        for _ in 0..30 {
            bars.update(&raw, now, 1.0);
            now += 16 * MS;
        }
        let peak = bars.level[20];
        assert!(peak > up);
        let quiet = [0.0f32; BARS];
        let fallen = bars.update(&quiet, now + 16 * MS, 1.0)[20];
        assert!(
            peak - fallen < up,
            "falls slower than it rises: {peak} {fallen} {up}"
        );
    }

    #[test]
    fn the_gain_fills_the_range_and_silence_stays_calm() {
        let mut bars = Bars::default();
        let loud = [0.3f32; BARS];
        let mut now = 0;
        for _ in 0..40 {
            bars.update(&loud, now, 4.0);
            now += 16 * MS;
        }
        assert!(bars.level.iter().all(|&l| (l - 1.0).abs() < 0.01));
        let quiet = [0.0f32; BARS];
        for _ in 0..200 {
            bars.update(&quiet, now, 4.0);
            now += 16 * MS;
        }
        assert!(bars.level.iter().all(|&l| l < 0.001));
    }
}
