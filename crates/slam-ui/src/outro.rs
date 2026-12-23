//! The exit (ADR-0257): the picture goes black at once, the logo comes to the middle, large,
//! turning into its own white silhouette, then slowly turns and fades while the voice says
//! goodbye. After osu!lazer's `IntroScreen.LogoArriving(resuming)`. A pure function of time
//! ([`outro_pose`]); [`push_outro`] draws it over the last picture without allocating.

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::hal::Blend;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::Sprite;

use crate::anim::{ease_out_cubic, ease_out_quint, progress};
use crate::menu::MenuLayout;
use crate::menu::view::{LogoArt, mark, push_mask};
use crate::theme::{LogoColours, Theme, faded};

/// How long the exit lasts; then all is black.
pub const LENGTH_NS: u64 = 1_500_000_000;
/// Everything but the logo goes black.
const BLACK_NS: u64 = 120_000_000;
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Menu/IntroScreen.cs (LogoArriving, quick_appear)
/// The logo comes to the middle and grows.
const ARRIVE_NS: u64 = 350_000_000;
/// The logo turns white.
const WHITEN_NS: u64 = 250_000_000;
/// How much larger than the menu's logo it gets, and how much it still grows as it fades.
const GROWTH: f32 = 1.35;
const DRIFT: f32 = 0.1;
/// The largest part of the window's shorter side the logo takes.
const MAX_SHARE: f32 = 0.75;
/// How far it turns, in radians: lazer turns 20° over a time and a half of its fade.
const TURN: f32 = 0.23;

/// The exit at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutroPose {
    /// Opacity of the black over the last picture.
    pub black: f32,
    /// How far the logo is on its way to the middle and its full size, 0 ..= 1.
    pub arrived: f32,
    /// How white it is, 0 ..= 1.
    pub white: f32,
    /// Scale and turn (radians) while it fades.
    pub scale: f32,
    pub rotation: f32,
    pub alpha: f32,
}

/// The exit `elapsed_ns` after it began.
pub fn outro_pose(elapsed_ns: u64) -> OutroPose {
    let left = progress(ARRIVE_NS, elapsed_ns, LENGTH_NS - ARRIVE_NS);
    OutroPose {
        black: progress(0, elapsed_ns, BLACK_NS),
        arrived: ease_out_quint(progress(0, elapsed_ns, ARRIVE_NS)),
        white: ease_out_cubic(progress(0, elapsed_ns, WHITEN_NS)),
        scale: 1.0 + DRIFT * left,
        rotation: TURN * left,
        // Holds a little, then goes faster and faster.
        alpha: 1.0 - left * left,
    }
}

/// Draws the exit over the last picture of a `width` × `height` window. `from`: where that
/// picture has the logo, centre and size; without one it fades in in the middle.
#[allow(clippy::too_many_arguments)]
pub fn push_outro(
    shapes: &mut ShapeBatch,
    theme: &Theme,
    white: AtlasRegion,
    art: Option<&LogoArt>,
    from: Option<([f32; 2], f32)>,
    width: f32,
    height: f32,
    elapsed_ns: u64,
) {
    let pose = outro_pose(elapsed_ns);
    let mut black = Sprite::new(white.texture, white.uv, [0.0, 0.0], [width, height]);
    black.colour = faded(theme.intro_backdrop, pose.black);
    shapes.push(&black);
    let Some(art) = art.filter(|_| pose.alpha > 0.0) else {
        return;
    };
    let (middle, alone) = MenuLayout::new(width, height, theme).logo_alone();
    let full = (alone * GROWTH).min(width.min(height) * MAX_SHARE);
    let (start, start_size, appear) = match from {
        Some((centre, size)) => (centre, size, 1.0),
        None => (middle, full * 0.8, pose.arrived),
    };
    let way = |a: f32, b: f32| a + (b - a) * pose.arrived;
    let centre = [way(start[0], middle[0]), way(start[1], middle[1])];
    let size = way(start_size, full) * pose.scale;
    // Darkened rather than made see-through: its pieces overlap, and all behind is black.
    let colours = darkened(&whitened(&theme.logo, pose.white), pose.alpha * appear);
    let layers = art.layers(size);
    let shine = [colours.shine, faded(colours.shine, 0.0)];
    let body = [
        (layers.disc, colours.disc),
        (layers.shine, shine),
        (layers.ring, colours.ring),
    ];
    for (image, colours) in body.into_iter().chain(mark(layers, &colours)) {
        push_mask(
            shapes,
            image,
            centre,
            size,
            pose.rotation,
            colours,
            1.0,
            Blend::Alpha,
        );
    }
}

/// `colours` with a part `k` of their light.
fn darkened(colours: &LogoColours, k: f32) -> LogoColours {
    let dark = |c: Color| Color {
        r: c.r * k,
        g: c.g * k,
        b: c.b * k,
        a: c.a,
    };
    LogoColours {
        disc: colours.disc.map(dark),
        shine: dark(colours.shine),
        ring: colours.ring.map(dark),
        frame: colours.frame.map(dark),
        play: colours.play.map(dark),
        facet: colours.facet.map(dark),
        accent: colours.accent.map(dark),
    }
}

/// The logo's colours `k` of the way to its silhouette: white marks and ring, the rest black.
fn whitened(colours: &LogoColours, k: f32) -> LogoColours {
    let mix = |a: Color, b: Color| Color {
        r: a.r + (b.r - a.r) * k,
        g: a.g + (b.g - a.g) * k,
        b: a.b + (b.b - a.b) * k,
        a: a.a,
    };
    let to = |pair: [Color; 2], colour: Color| pair.map(|c| mix(c, colour));
    LogoColours {
        disc: to(colours.disc, Color::BLACK),
        shine: faded(colours.shine, 1.0 - k),
        ring: to(colours.ring, Color::WHITE),
        frame: to(colours.frame, Color::WHITE),
        play: to(colours.play, Color::BLACK),
        facet: to(colours.facet, Color::WHITE),
        accent: to(colours.accent, Color::WHITE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_starts_as_the_last_picture_and_ends_black() {
        let start = outro_pose(0);
        assert_eq!((start.black, start.arrived, start.white), (0.0, 0.0, 0.0));
        assert_eq!((start.scale, start.rotation, start.alpha), (1.0, 0.0, 1.0));
        let end = outro_pose(LENGTH_NS);
        assert_eq!((end.black, end.alpha), (1.0, 0.0));
        assert_eq!(outro_pose(2 * LENGTH_NS), end);
    }

    #[test]
    fn the_logo_is_large_and_white_before_it_fades() {
        let there = outro_pose(ARRIVE_NS);
        assert_eq!((there.arrived, there.white, there.alpha), (1.0, 1.0, 1.0));
        assert!(outro_pose(LENGTH_NS / 2).rotation > 0.0);
    }

    #[test]
    fn its_silhouette_is_black_and_white_whatever_the_theme() {
        let white = whitened(&Theme::default().logo, 1.0);
        assert_eq!(white.ring.map(|c| [c.r, c.g, c.b]), [[1.0; 3]; 2]);
        assert_eq!(white.disc.map(|c| [c.r, c.g, c.b]), [[0.0; 3]; 2]);
        assert_eq!(white.shine.a, 0.0);
    }
}
