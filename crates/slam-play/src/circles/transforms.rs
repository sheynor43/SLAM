//! The transforms a circle's pieces follow: osu-framework's easings and tweens, and a track of
//! them for one property.

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Easing {
    None,
    /// osu-framework's `Easing.In` (quadratic).
    In,
    /// osu-framework's `Easing.Out` (quadratic).
    Out,
    OutQuint,
    OutQuart,
    InQuint,
    OutElastic,
    OutElasticHalf,
    InSine,
    OutSine,
    InOutSine,
    OutBounce,
    InCubic,
    OutCubic,
    InOutCubic,
    InOutQuint,
    InBack,
}

impl Easing {
    // Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Transforms/DefaultEasingFunction.cs (ApplyEasing)
    pub(crate) fn apply(self, t: f64) -> f64 {
        const ELASTIC_CONST: f64 = 2.0 * std::f64::consts::PI / 0.3;
        const ELASTIC_CONST2: f64 = 0.3 / 4.0;
        match self {
            Easing::None => t,
            Easing::In => t * t,
            Easing::Out => t * (2.0 - t),
            Easing::OutQuint => {
                let t = t - 1.0;
                t * t * t * t * t + 1.0
            }
            Easing::OutQuart => {
                let t = t - 1.0;
                1.0 - t * t * t * t
            }
            Easing::InQuint => t * t * t * t * t,
            Easing::OutElastic => {
                let offset = 2f64.powi(-10) * ((1.0 - ELASTIC_CONST2) * ELASTIC_CONST).sin();
                2f64.powf(-10.0 * t) * ((t - ELASTIC_CONST2) * ELASTIC_CONST).sin() + 1.0
                    - offset * t
            }
            Easing::OutElasticHalf => {
                let offset = 2f64.powi(-10) * ((0.5 - ELASTIC_CONST2) * ELASTIC_CONST).sin();
                2f64.powf(-10.0 * t) * ((0.5 * t - ELASTIC_CONST2) * ELASTIC_CONST).sin() + 1.0
                    - offset * t
            }
            Easing::InSine => 1.0 - (t * std::f64::consts::PI * 0.5).cos(),
            Easing::OutSine => (t * std::f64::consts::PI * 0.5).sin(),
            Easing::InOutSine => 0.5 - 0.5 * (std::f64::consts::PI * t).cos(),
            // Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Transforms/DefaultEasingFunction.cs (ApplyEasing)
            Easing::InCubic => t * t * t,
            Easing::OutCubic => {
                let t = t - 1.0;
                t * t * t + 1.0
            }
            Easing::InOutCubic if t < 0.5 => t * t * t * 4.0,
            Easing::InOutCubic => {
                let t = t - 1.0;
                t * t * t * 4.0 + 1.0
            }
            Easing::InOutQuint if t < 0.5 => t * t * t * t * t * 16.0,
            Easing::InOutQuint => {
                let t = t - 1.0;
                t * t * t * t * t * 16.0 + 1.0
            }
            Easing::InBack => {
                const BACK: f64 = 1.70158;
                t * t * ((BACK + 1.0) * t - BACK)
            }
            Easing::OutBounce => {
                if t < 1.0 / 2.75 {
                    7.5625 * t * t
                } else if t < 2.0 / 2.75 {
                    let t = t - 1.5 / 2.75;
                    7.5625 * t * t + 0.75
                } else if t < 2.5 / 2.75 {
                    let t = t - 2.25 / 2.75;
                    7.5625 * t * t + 0.9375
                } else {
                    let t = t - 2.625 / 2.75;
                    7.5625 * t * t + 0.984375
                }
            }
        }
    }
}

/// osu-framework's `Interpolation.ValueAt` of a `float` (interpolated in `double`), without
/// clamping `time` to the range.
// Ported from osu-framework 2026.921.1: osu.Framework/Utils/Interpolation.cs (ValueAt)
pub(crate) fn value_at(time: f64, from: f32, to: f32, start: f64, end: f64, easing: Easing) -> f32 {
    let (from, to) = (f64::from(from), f64::from(to));
    if from == to {
        return from as f32;
    }
    let current = time - start;
    let duration = end - start;
    if current == 0.0 {
        return from as f32;
    }
    if duration == 0.0 {
        return to as f32;
    }
    (from + easing.apply(current / duration) * (to - from)) as f32
}

/// One transform of a single property.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Tween {
    start: f64,
    duration: f64,
    end: f32,
    easing: Easing,
}

impl Tween {
    const fn new(start: f64, duration: f64, end: f32, easing: Easing) -> Self {
        Tween {
            start,
            duration,
            end,
            easing,
        }
    }

    fn ease(&self, t: f64) -> f64 {
        self.easing.apply(t)
    }

    /// The value at `time` (not before the start) when starting from `from`, interpolated as
    /// osu-framework interpolates properties of type `kind`.
    // Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Transforms/Transform.cs
    // Ported from osu-framework 2026.921.1: osu.Framework/Utils/Interpolation.cs (ValueAt, ApplyEasing)
    fn value_at(&self, kind: Kind, from: f32, time: f64) -> f32 {
        if time >= self.start + self.duration {
            return self.end;
        }
        match kind {
            Kind::Alpha => {
                let t = self.ease((time - self.start) / self.duration);
                let from = f64::from(from);
                (from + t * (f64::from(self.end) - from)) as f32
            }
            Kind::Scale => {
                let current = (time - self.start) as f32;
                let duration = self.duration as f32;
                if current == 0.0 {
                    return from;
                }
                let t = self.ease(f64::from(current / duration)) as f32;
                from + t * (self.end - from)
            }
            Kind::Colour => {
                let current = time - self.start;
                if from == self.end || current == 0.0 {
                    return from;
                }
                let t = (self.ease(current / self.duration) as f32).clamp(0.0, 1.0);
                let (a, b) = (to_linear(from), to_linear(self.end));
                to_srgb(a + t * (b - a))
            }
        }
    }
}

/// How osu-framework interpolates a property.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    /// A `float`, interpolated in `double`.
    Alpha,
    /// A `Vector2`, interpolated in `float`.
    Scale,
    /// One channel of a grey `Color4`, interpolated in linear space.
    Colour,
}

/// osu-framework's gamma of sRGB.
const GAMMA: f32 = 2.4;

// Ported from osu-framework 2026.921.1: osu.Framework/Extensions/Color4Extensions/Color4Extensions.cs (ToLinear)
pub(crate) fn to_linear(colour: f32) -> f32 {
    if colour == 1.0 {
        1.0
    } else if colour <= 0.04045 {
        colour / 12.92
    } else {
        ((colour + 0.055) / 1.055).powf(GAMMA)
    }
}

// Ported from osu-framework 2026.921.1: osu.Framework/Extensions/Color4Extensions/Color4Extensions.cs (ToSRGB)
pub(crate) fn to_srgb(colour: f32) -> f32 {
    if colour == 1.0 {
        1.0
    } else if colour < 0.003_130_8 {
        12.92 * colour
    } else {
        1.055 * colour.powf(1.0 / GAMMA) - 0.055
    }
}

/// Most transforms a [`Track`] holds: a legacy judgement's scale takes five.
const MAX_TWEENS: usize = 6;

/// The transforms of one property, by start time. A circle's properties hold at most three at
/// once (the approach circle's alpha: its fade-in, the fade at the start time and the fade on
/// a hit); a legacy judgement's scale holds five.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Track {
    kind: Kind,
    tweens: [Tween; MAX_TWEENS],
    pub(super) len: usize,
}

impl Track {
    pub(crate) const fn new(kind: Kind) -> Self {
        Track {
            kind,
            tweens: [Tween::new(0.0, 0.0, 0.0, Easing::None); MAX_TWEENS],
            len: 0,
        }
    }

    // Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Transforms/TargetGroupingTransformTracker.cs (AddTransform)
    pub(crate) fn add(&mut self, start: f64, duration: f64, end: f32, easing: Easing) {
        // Inserted after the transforms starting no later (osu-framework orders by start time,
        // then by creation); the ones starting after it are removed.
        let i = self.tweens[..self.len]
            .iter()
            .take_while(|t| t.start <= start)
            .count();
        assert!(i < self.tweens.len(), "too many transforms on one property");
        self.tweens[i] = Tween::new(start, duration, end, easing);
        self.len = i + 1;
    }

    /// Drops the transforms superseded by `time`: all but the latest started by then, which
    /// starts from `initial`, updated to the value the property had when it started. Lets a
    /// long series of transforms, added in time order, fit.
    pub(crate) fn settle(&mut self, initial: &mut f32, time: f64) {
        let started = self.tweens[..self.len]
            .iter()
            .take_while(|t| t.start <= time)
            .count();
        if started < 2 {
            return;
        }
        let last = started - 1;
        // As `value` steps from one transform to the next.
        for j in 1..=last {
            *initial = self.tweens[j - 1].value_at(self.kind, *initial, self.tweens[j].start);
        }
        self.tweens.copy_within(last..self.len, 0);
        self.len -= last;
    }

    pub(crate) fn fade_out(&mut self, start: f64, duration: f64) {
        self.add(start, duration, 0.0, Easing::None);
    }

    /// The value at `time` of a property starting at `initial`: the latest transform started by
    /// then, from the value the property had when it started.
    pub(crate) fn value(&self, initial: f32, time: f64) -> f32 {
        let mut value = initial;
        let mut active: Option<&Tween> = None;
        for tween in &self.tweens[..self.len] {
            if tween.start > time {
                break;
            }
            if let Some(a) = active {
                value = a.value_at(self.kind, value, tween.start);
            }
            active = Some(tween);
        }
        active.map_or(value, |a| a.value_at(self.kind, value, time))
    }
}
