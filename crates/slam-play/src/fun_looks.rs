//! How the Fun mods change the objects' looks (ADR-0300): Approach Different's approach
//! circles and Synesthesia's colours.

use slam_osu::control_points::ControlPoints;
use slam_osu::mods::AnimationStyle;
use slam_render::Color;

use crate::circles::Easing;

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModApproachDifferent.cs (getEasing)
/// The easing Approach Different's approach circles shrink with. Lazer throws on a style
/// without a name; it shrinks linearly here.
pub(crate) fn approach_easing(style: AnimationStyle) -> Easing {
    use AnimationStyle::*;
    match style {
        Linear | Undefined(_) => Easing::None,
        Gravity => Easing::InBack,
        InOut1 => Easing::InOutCubic,
        InOut2 => Easing::InOutQuint,
        Accelerate1 => Easing::In,
        Accelerate2 => Easing::InCubic,
        Accelerate3 => Easing::InQuint,
        Decelerate1 => Easing::Out,
        Decelerate2 => Easing::OutCubic,
        Decelerate3 => Easing::OutQuint,
    }
}

const fn hex(rgb: u32) -> Color {
    Color {
        r: ((rgb >> 16) & 0xff) as f32 / 255.0,
        g: ((rgb >> 8) & 0xff) as f32 / 255.0,
        b: (rgb & 0xff) as f32 / 255.0,
        a: 1.0,
    }
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Screens/Edit/BindableBeatDivisor.cs (GetColourFor)
// Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Graphics/OsuColour.cs (Red, Blue, Yellow, PurpleDark, Purple, YellowDark, YellowDarker, GreenLight)
/// The editor's colour of a beat divisor.
pub fn divisor_colour(divisor: i32) -> Color {
    match divisor {
        1 => Color::WHITE,
        2 => hex(0xed1121),
        4 => hex(0x66ccff),
        8 => hex(0xffcc22),
        16 => hex(0x6644cc),
        3 => hex(0x8866ee),
        6 => hex(0xeeaa00),
        12 => hex(0xcc6600),
        5 | 7 | 9 => hex(0xb3d944),
        // `Color4.Red`.
        _ => Color {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        },
    }
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModSynesthesia.cs (ApplyToDrawableHitObject)
/// Synesthesia's colour of an object at `time`: its beat divisor's.
pub fn synesthesia_colour(control_points: &ControlPoints, time: f64) -> Color {
    divisor_colour(control_points.closest_beat_divisor(time))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easings_end_where_they_start_and_finish() {
        for raw in 0..10 {
            let easing = approach_easing(AnimationStyle::from_raw(raw));
            assert!(easing.apply(0.0).abs() < 1e-12, "{raw}");
            assert!((easing.apply(1.0) - 1.0).abs() < 1e-12, "{raw}");
        }
        // Gravity goes back first.
        assert!(approach_easing(AnimationStyle::Gravity).apply(0.2) < 0.0);
    }

    #[test]
    fn divisors_take_the_editor_colours() {
        assert_eq!(divisor_colour(1), Color::WHITE);
        assert_eq!(divisor_colour(4), hex(0x66ccff));
        assert_eq!(divisor_colour(7), divisor_colour(9));
        assert_eq!(divisor_colour(0).g, 0.0);
    }
}
