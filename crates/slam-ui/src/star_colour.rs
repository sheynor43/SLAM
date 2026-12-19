//! The colour of a star rating (ADR-0131): the spectrum osu!lazer paints difficulty badges,
//! icons and spectrum bars with, from grey-blue through green, yellow and pink to purple and
//! black. Colours are sRGB-encoded, like [`Color`]; the gradient is mixed in linear light as
//! lazer does.

use slam_render::Color;

/// Stars below which lazer's badge text is dark.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/OsuColour.cs
// (`STAR_DIFFICULTY_DEFINED_COLOUR_CUTOFF`)
const DEFINED_COLOUR_CUTOFF: f32 = 6.5;

/// Stars from which lazer's badge text follows a gradient instead of one colour.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/OsuColour.cs
// (`STAR_DIFFICULTY_TEXT_GRADIENT_CUTOFF`)
const TEXT_GRADIENT_CUTOFF: f32 = 9.0;

const fn hex(rgb: u32) -> Color {
    Color::rgb(
        ((rgb >> 16) & 255) as f32 / 255.0,
        ((rgb >> 8) & 255) as f32 / 255.0,
        (rgb & 255) as f32 / 255.0,
    )
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/OsuColour.cs
// (`STAR_DIFFICULTY_SPECTRUM`)
const SPECTRUM: [(f32, Color); 13] = [
    (0.1, hex(0xaaaaaa)),
    (0.1, hex(0x4290fb)),
    (1.25, hex(0x4fc0ff)),
    (2.0, hex(0x4fffd5)),
    (2.5, hex(0x7cff4f)),
    (3.3, hex(0xf6f05c)),
    (4.2, hex(0xff8068)),
    (4.9, hex(0xff4e6f)),
    (5.8, hex(0xc645b8)),
    (6.7, hex(0x6563de)),
    (7.7, hex(0x18158e)),
    (9.0, Color::BLACK),
    (10.0, Color::BLACK),
];

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/OsuColour.cs
// (`STAR_DIFFICULTY_TEXT_SPECTRUM`)
const TEXT_SPECTRUM: [(f32, Color); 5] = [
    (9.0, hex(0xf6f05c)),
    (9.9, hex(0xff8068)),
    (10.6, hex(0xff4e6f)),
    (11.5, hex(0xc645b8)),
    (12.4, hex(0x6563de)),
];

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/OsuColour.cs (`Orange1`)
const ORANGE: Color = hex(0xffd966);

// Ported from osu-framework 2026.921.1:
// osu.Framework/Extensions/Color4Extensions/Color4Extensions.cs (`ToLinear`)
fn to_linear(c: f32) -> f32 {
    if c == 1.0 {
        return 1.0;
    }
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

// Ported from osu-framework 2026.921.1:
// osu.Framework/Extensions/Color4Extensions/Color4Extensions.cs (`ToSRGB`)
fn to_srgb(c: f32) -> f32 {
    if c == 1.0 {
        return 1.0;
    }
    if c < 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Utils/ColourUtils.cs
// (`SampleFromLinearGradient`) and osu-framework 2026.921.1:
// osu.Framework/Utils/Interpolation.cs (`ValueAt` for `Color4`: mixed in linear light)
fn sample(gradient: &[(f32, Color)], point: f32) -> Color {
    if point < gradient[0].0 {
        return gradient[0].1;
    }
    for pair in gradient.windows(2) {
        let ((start, from), (end, to)) = (pair[0], pair[1]);
        if point >= end {
            continue;
        }
        if from == to
            || f64::from(point) - f64::from(start) == 0.0
            || f64::from(end) - f64::from(start) == 0.0
        {
            return from;
        }
        // The fraction is a double in lazer, narrowed to a float after the division.
        let t = (((f64::from(point) - f64::from(start)) / (f64::from(end) - f64::from(start)))
            as f32)
            .clamp(0.0, 1.0);
        let mix = |a: f32, b: f32| {
            let (a, b) = (to_linear(a), to_linear(b));
            to_srgb(a + t * (b - a))
        };
        return Color::rgb(mix(from.r, to.r), mix(from.g, to.g), mix(from.b, to.b));
    }
    gradient[gradient.len() - 1].1
}

/// Rounds half away from zero to two decimals in double precision, as lazer's
/// `Math.Round(double, 2, MidpointRounding.AwayFromZero)` does before sampling.
fn round_hundredths(stars: f32) -> f32 {
    ((f64::from(stars) * 100.0).round() / 100.0) as f32
}

/// The colour of `stars`.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/OsuColour.cs
// (`ForStarDifficulty`)
pub fn for_stars(stars: f32) -> Color {
    sample(&SPECTRUM, round_hundredths(stars))
}

/// The colour of the text on a badge in [`for_stars`]'s colour: dark on the light colours.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/OsuColour.cs
// (`ForStarDifficultyText`)
pub fn text_for_stars(stars: f32) -> Color {
    if stars < DEFINED_COLOUR_CUTOFF {
        return Color {
            a: 0.75,
            ..Color::BLACK
        };
    }
    if stars < TEXT_GRADIENT_CUTOFF {
        return ORANGE;
    }
    sample(&TEXT_SPECTRUM, round_hundredths(stars))
}

/// [`for_stars`] for a glow or a strip on a dark interface: lifted towards white until it
/// is as bright as a mid grey, because the spectrum ends in black. `None` (not calculated
/// yet) gives `fallback`.
pub fn glow_for(stars: Option<f32>, fallback: Color) -> Color {
    let Some(stars) = stars else {
        return fallback;
    };
    let c = for_stars(stars);
    let luma = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    const FLOOR: f32 = 0.35;
    if luma >= FLOOR {
        return c;
    }
    let lift = (FLOOR - luma) / (1.0 - luma);
    Color::rgb(
        c.r + (1.0 - c.r) * lift,
        c.g + (1.0 - c.g) * lift,
        c.b + (1.0 - c.b) * lift,
    )
}

/// The least OKLab lightness of [`accent_for`]: bright enough to read on the dark cards.
const ACCENT_MIN_LIGHTNESS: f32 = 0.62;

/// Below this OKLab lightness a badge in the star colour is too dark to tell from the card
/// behind it, so it gets a light outline ([`is_dark`]).
const DARK_LIGHTNESS: f32 = 0.45;

/// sRGB-encoded `c` in OKLab, as `[L, a, b]`.
// Ottosson, "A perceptual color space for image processing" (public domain, 2020).
fn to_oklab(c: Color) -> [f32; 3] {
    let (r, g, b) = (to_linear(c.r), to_linear(c.g), to_linear(c.b));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// The linear RGB of OKLab `[L, a, b]`, not clamped.
fn from_oklab([lightness, a, b]: [f32; 3]) -> [f32; 3] {
    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

/// The perceived lightness of `c` (OKLab L, 0 black to 1 white).
pub fn lightness(c: Color) -> f32 {
    to_oklab(c)[0]
}

/// `c` with its OKLab lightness raised to at least `min`, keeping its hue; the chroma gives
/// way where the lifted colour would leave the sRGB gamut. Colours already that light are
/// returned as they are.
pub fn lifted(c: Color, min: f32) -> Color {
    let [l, a, b] = to_oklab(c);
    if l >= min {
        return c;
    }
    let mut keep = 1.0_f32;
    for _ in 0..12 {
        let [r, g, bl] = from_oklab([min, a * keep, b * keep]);
        if [r, g, bl].iter().all(|v| (-0.0005..=1.0005).contains(v)) {
            return Color {
                r: to_srgb(r.clamp(0.0, 1.0)),
                g: to_srgb(g.clamp(0.0, 1.0)),
                b: to_srgb(bl.clamp(0.0, 1.0)),
                a: c.a,
            };
        }
        keep *= 0.7;
    }
    let grey = to_srgb(from_oklab([min, 0.0, 0.0])[0].clamp(0.0, 1.0));
    Color {
        r: grey,
        g: grey,
        b: grey,
        a: c.a,
    }
}

/// The colour of a difficulty's stripe, small stars, outline, glow and tint on a dark card:
/// `colour` lifted to a lightness that reads there (the spectrum ends in near-black navy).
pub fn accent_for(colour: Color) -> Color {
    lifted(colour, ACCENT_MIN_LIGHTNESS)
}

/// Whether a badge filled with `colour` is too dark to stand out on the dark cards.
pub fn is_dark(colour: Color) -> bool {
    lightness(colour) < DARK_LIGHTNESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb8(c: Color) -> [u8; 3] {
        [c.r, c.g, c.b].map(|x| (x * 255.0).round() as u8)
    }

    #[test]
    fn the_stops_give_lazers_colours_exactly() {
        let expected = [
            (0.1, [0x42, 0x90, 0xfb]),
            (1.25, [0x4f, 0xc0, 0xff]),
            (2.0, [0x4f, 0xff, 0xd5]),
            (2.5, [0x7c, 0xff, 0x4f]),
            (3.3, [0xf6, 0xf0, 0x5c]),
            (4.2, [0xff, 0x80, 0x68]),
            (4.9, [0xff, 0x4e, 0x6f]),
            (5.8, [0xc6, 0x45, 0xb8]),
            (6.7, [0x65, 0x63, 0xde]),
            (7.7, [0x18, 0x15, 0x8e]),
            (9.0, [0, 0, 0]),
            (10.0, [0, 0, 0]),
            (14.0, [0, 0, 0]),
        ];
        for (stars, rgb) in expected {
            assert_eq!(rgb8(for_stars(stars)), rgb, "{stars}");
        }
        // Below the first stop: grey.
        assert_eq!(rgb8(for_stars(0.0)), [0xaa, 0xaa, 0xaa]);
        assert_eq!(rgb8(for_stars(0.05)), [0xaa, 0xaa, 0xaa]);
        assert_eq!(for_stars(3.3).a, 1.0);
    }

    #[test]
    fn between_the_stops_it_mixes_in_linear_light() {
        // Half way between 2.0 (4fffd5) and 2.5 (7cff4f): green stays full, and the mix of
        // the other channels is done on linear values, not on the encoded ones.
        let c = for_stars(2.25);
        let (a, b) = (0x4f as f32 / 255.0, 0x7c as f32 / 255.0);
        let linear_red = to_srgb((to_linear(a) + to_linear(b)) / 2.0);
        assert!((c.r - linear_red).abs() < 1e-5);
        assert!(c.r > (a + b) / 2.0);
        assert!((c.g - 1.0).abs() < 1e-5);
        // Rounded to hundredths first: 2.504 samples as 2.5.
        assert_eq!(for_stars(2.504), for_stars(2.5));
    }

    #[test]
    fn the_conversions_keep_one_and_split_where_lazer_does() {
        assert_eq!(to_linear(1.0), 1.0);
        assert_eq!(to_srgb(1.0), 1.0);
        // `<` below the sRGB threshold, so the threshold itself takes the power branch.
        let edge = 0.003_130_8_f32;
        assert_eq!(to_srgb(edge), 1.055 * edge.powf(1.0 / 2.4) - 0.055);
        assert_eq!(to_srgb(edge * 0.5), 12.92 * edge * 0.5);
        assert_eq!(to_linear(0.04045), 0.04045 / 12.92);
    }

    #[test]
    fn rounding_is_done_in_double_precision() {
        // f32 2.675 is 2.67499995...: below the midpoint in double precision.
        assert_eq!(round_hundredths(2.675), 2.67);
        assert_eq!(round_hundredths(2.504), 2.5);
        assert_eq!(round_hundredths(2.5), 2.5);
        assert_eq!(round_hundredths(0.5), 0.5);
        assert_eq!(round_hundredths(0.0), 0.0);
    }

    #[test]
    fn badge_text_follows_lazer() {
        assert_eq!(text_for_stars(3.0).a, 0.75);
        assert_eq!(rgb8(text_for_stars(3.0)), [0, 0, 0]);
        assert_eq!(rgb8(text_for_stars(6.5)), [0xff, 0xd9, 0x66]);
        assert_eq!(rgb8(text_for_stars(9.0)), [0xf6, 0xf0, 0x5c]);
        assert_eq!(rgb8(text_for_stars(12.4)), [0x65, 0x63, 0xde]);
    }

    #[test]
    fn a_glow_is_never_black_and_unknown_stars_use_the_fallback() {
        let accent = Color::rgb(0.2, 0.4, 0.9);
        assert_eq!(glow_for(None, accent), accent);
        assert_eq!(glow_for(Some(3.3), accent), for_stars(3.3));
        let black = glow_for(Some(9.5), accent);
        let luma = 0.2126 * black.r + 0.7152 * black.g + 0.0722 * black.b;
        assert!((luma - 0.35).abs() < 1e-4);
    }

    #[test]
    fn oklab_round_trips_and_orders_lightness() {
        for rgb in [0x4290fb, 0xff4e6f, 0x18158e, 0x808080] {
            let c = hex(rgb);
            let back = from_oklab(to_oklab(c));
            for (got, want) in back.into_iter().zip([c.r, c.g, c.b]) {
                assert!(
                    (to_srgb(got.clamp(0.0, 1.0)) - want).abs() < 2e-3,
                    "{rgb:x}"
                );
            }
        }
        assert!(lightness(Color::BLACK) < 0.01);
        assert!((lightness(Color::WHITE) - 1.0).abs() < 0.01);
        assert!(lightness(hex(0x18158e)) < lightness(hex(0x6563de)));
    }

    #[test]
    fn dark_difficulty_colours_are_lifted_to_read_on_the_cards() {
        // Every star rating's accent is light enough, in the gamut, and the hue stays on the
        // side of the original's.
        for tenth in 0..=140 {
            let stars = tenth as f32 / 10.0;
            let accent = accent_for(for_stars(stars));
            assert!(lightness(accent) >= ACCENT_MIN_LIGHTNESS - 0.015, "{stars}");
            for v in [accent.r, accent.g, accent.b] {
                assert!((0.0..=1.0).contains(&v), "{stars}");
            }
            assert_eq!(accent.a, 1.0);
        }
        // Black becomes a grey; navy stays blue.
        let grey = accent_for(Color::BLACK);
        assert!((grey.r - grey.b).abs() < 1e-3);
        let navy = accent_for(hex(0x18158e));
        assert!(navy.b > navy.r && navy.b > navy.g);
    }

    #[test]
    fn light_colours_are_left_alone() {
        for stars in [2.0, 2.5, 3.3] {
            let c = for_stars(stars);
            assert_eq!(accent_for(c), c, "{stars}");
        }
    }

    #[test]
    fn only_the_dark_end_of_the_spectrum_is_dark() {
        assert!(is_dark(for_stars(8.5)));
        assert!(is_dark(for_stars(10.0)));
        assert!(!is_dark(for_stars(2.0)));
        assert!(!is_dark(for_stars(6.0)));
    }
}
