//! A colour grade of drawn vertices (ADR-0313): brightness, contrast, saturation, hue and a
//! tint, applied to the colours of shapes and of text and images already recorded. Images
//! are drawn with white vertices, so on them only the tint, brightness and contrast show.

/// How a part's colours are changed. [`Grade::NONE`] changes nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grade {
    /// Added to each channel, -1..=1.
    pub brightness: f32,
    /// The channels' spread about the middle grey, 0..=2: 1 leaves them.
    pub contrast: f32,
    /// How far from grey, 0..=2: 0 grey, 1 as drawn.
    pub saturation: f32,
    /// A turn of the hue, degrees.
    pub hue: f32,
    /// Multiplied in last, in sRGB.
    pub tint: [f32; 3],
}

impl Default for Grade {
    fn default() -> Self {
        Grade::NONE
    }
}

impl Grade {
    pub const NONE: Grade = Grade {
        brightness: 0.0,
        contrast: 1.0,
        saturation: 1.0,
        hue: 0.0,
        tint: [1.0; 3],
    };

    pub fn is_none(&self) -> bool {
        *self == Grade::NONE
    }

    /// `colour` (sRGB, straight alpha) graded; its alpha stays.
    pub fn apply(&self, colour: [f32; 4]) -> [f32; 4] {
        let [mut r, mut g, mut b, a] = colour;
        if self.hue != 0.0 {
            // A turn about the grey axis (the usual hue rotation matrix).
            let (sin, cos) = self.hue.to_radians().sin_cos();
            let m = |k0: f32, kc: f32, ks: f32| k0 + kc * cos + ks * sin;
            let rr = m(0.213, 0.787, -0.213) * r
                + m(0.715, -0.715, -0.715) * g
                + m(0.072, -0.072, 0.928) * b;
            let gg = m(0.213, -0.213, 0.143) * r
                + m(0.715, 0.285, 0.140) * g
                + m(0.072, -0.072, -0.283) * b;
            let bb = m(0.213, -0.213, -0.787) * r
                + m(0.715, -0.715, 0.715) * g
                + m(0.072, 0.928, 0.072) * b;
            (r, g, b) = (rr, gg, bb);
        }
        if self.saturation != 1.0 {
            let grey = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let k = self.saturation;
            (r, g, b) = (
                grey + (r - grey) * k,
                grey + (g - grey) * k,
                grey + (b - grey) * k,
            );
        }
        let k = self.contrast;
        let o = self.brightness;
        let f = |c: f32, t: f32| (((c - 0.5) * k + 0.5 + o) * t).clamp(0.0, 1.0);
        [
            f(r, self.tint[0]),
            f(g, self.tint[1]),
            f(b, self.tint[2]),
            a,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_grade_leaves_a_colour() {
        let c = [0.2, 0.5, 0.9, 0.7];
        let out = Grade::NONE.apply(c);
        for i in 0..4 {
            assert!((out[i] - c[i]).abs() < 1e-6);
        }
    }

    #[test]
    fn no_saturation_is_grey_and_a_full_turn_of_hue_is_the_colour() {
        let grey = Grade {
            saturation: 0.0,
            ..Grade::NONE
        }
        .apply([1.0, 0.0, 0.0, 1.0]);
        assert!((grey[0] - grey[1]).abs() < 1e-6 && (grey[1] - grey[2]).abs() < 1e-6);
        let turned = Grade {
            hue: 360.0,
            ..Grade::NONE
        }
        .apply([0.3, 0.6, 0.1, 1.0]);
        for (a, b) in turned.iter().zip([0.3, 0.6, 0.1, 1.0]) {
            assert!((a - b).abs() < 1e-4, "{turned:?}");
        }
        let half = Grade {
            hue: 120.0,
            ..Grade::NONE
        }
        .apply([1.0, 0.0, 0.0, 1.0]);
        assert!(half[1] > half[0] && half[1] > half[2], "{half:?}");
    }

    #[test]
    fn brightness_contrast_and_tint_move_the_channels() {
        let g = Grade {
            brightness: 0.1,
            contrast: 2.0,
            tint: [1.0, 0.5, 1.0],
            ..Grade::NONE
        };
        let out = g.apply([0.6, 0.6, 0.4, 1.0]);
        assert!((out[0] - 0.8).abs() < 1e-5);
        assert!((out[1] - 0.4).abs() < 1e-5);
        assert!((out[2] - 0.4).abs() < 1e-5);
    }
}
