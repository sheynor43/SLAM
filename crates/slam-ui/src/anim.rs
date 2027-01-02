//! Easing and time-based progress for interface animations (ARCHITECTURE §12: fade/slide
//! 150–250 ms, ease-out).

/// Straight from 0 to 1: for a time that another easing is applied to.
pub fn linear(t: f32) -> f32 {
    t
}

/// Cubic ease-out: fast start, gentle stop. `t` is clamped to `0 ..= 1`.
pub fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

/// Cubic ease-in: gentle start, fast finish. `t` is clamped to `0 ..= 1`.
pub fn ease_in_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t
}

/// Cubic ease-in-out: gentle start, fast middle, gentle finish. `t` is clamped to `0 ..= 1`.
pub fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        let back = 2.0 - 2.0 * t;
        1.0 - back * back * back / 2.0
    }
}

/// The curve of what crosses a good part of the screen (panels): it gathers way for a
/// moment, goes fast and lands softly. As [`ease_in_out_cubic`] with the fast part nearer
/// the start, so that the answer to a key is seen at once. `t` is clamped to `0 ..= 1`.
pub fn ease_swift(t: f32) -> f32 {
    ease_in_out_cubic(t.clamp(0.0, 1.0).powf(0.7))
}

/// Quadratic ease-out. `t` is clamped to `0 ..= 1`.
pub fn ease_out_quad(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    -t * (t - 2.0)
}

/// Quintic ease-out: faster start and softer stop than cubic. `t` is clamped to `0 ..= 1`.
pub fn ease_out_quint(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv * inv * inv
}

// Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Transforms/DefaultEasingFunction.cs (OutExpo)
/// Exponential ease-out: very fast start, long soft stop. `t` is clamped to `0 ..= 1`.
pub fn ease_out_expo(t: f32) -> f32 {
    let t = f64::from(t.clamp(0.0, 1.0));
    (-(2f64.powf(-10.0 * t)) + 1.0 + 2f64.powi(-10) * t) as f32
}

// Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Transforms/DefaultEasingFunction.cs (OutBack)
/// Back ease-out: overshoots a little past 1 and settles there. `t` is clamped to `0 ..= 1`.
pub fn ease_out_back(t: f32) -> f32 {
    const BACK: f64 = 1.70158;
    let t = f64::from(t.clamp(0.0, 1.0)) - 1.0;
    (t * t * ((BACK + 1.0) * t + BACK) + 1.0) as f32
}

// Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Transforms/DefaultEasingFunction.cs (OutBounce)
/// Bounce ease-out: reaches 1 and bounces back from it a few times, lower each time. `t` is
/// clamped to `0 ..= 1`.
pub fn ease_out_bounce(t: f32) -> f32 {
    const K: f64 = 7.5625;
    const D: f64 = 2.75;
    let t = f64::from(t.clamp(0.0, 1.0));
    let (shift, rest) = if t < 1.0 / D {
        (0.0, 0.0)
    } else if t < 2.0 / D {
        (1.5 / D, 0.75)
    } else if t < 2.5 / D {
        (2.25 / D, 0.9375)
    } else {
        (2.625 / D, 0.984375)
    };
    let t = t - shift;
    (K * t * t + rest) as f32
}

// Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Transforms/DefaultEasingFunction.cs (OutElastic)
/// Elastic ease-out: overshoots and settles, ending exactly at 1. `t` is clamped to `0 ..= 1`.
pub fn ease_out_elastic(t: f32) -> f32 {
    elastic(f64::from(t.clamp(0.0, 1.0)), 1.0) as f32
}

// Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Transforms/DefaultEasingFunction.cs (OutElasticQuarter)
/// Elastic ease-out of a quarter of the wave: a short, tight wobble. `t` is clamped to `0 ..= 1`.
pub fn ease_out_elastic_quarter(t: f32) -> f32 {
    elastic(f64::from(t.clamp(0.0, 1.0)), 0.25) as f32
}

/// The framework's elastic curves share one shape; `part` is the share of the wave used.
fn elastic(t: f64, part: f64) -> f64 {
    const CONST: f64 = 2.0 * std::f64::consts::PI / 0.3;
    const CONST2: f64 = 0.3 / 4.0;
    // Fixes the curve to end at 1 (the full wave's offset is 2^-11).
    let offset = if part == 1.0 {
        2f64.powi(-11)
    } else {
        2f64.powi(-10) * ((part - CONST2) * CONST).sin()
    };
    2f64.powf(-10.0 * t) * ((part * t - CONST2) * CONST).sin() + 1.0 - offset * t
}

/// Moves `value` towards `target` by `step` at most.
pub fn approach(value: f32, target: f32, step: f32) -> f32 {
    if value < target {
        (value + step).min(target)
    } else {
        (value - step).max(target)
    }
}

/// Linear progress of an animation that started at `start_ns` and lasts `duration_ns`, at
/// `now_ns`: 0 before the start, 1 from its end on. A zero duration is already done.
pub fn progress(start_ns: u64, now_ns: u64, duration_ns: u64) -> f32 {
    if duration_ns == 0 {
        return 1.0;
    }
    let elapsed = now_ns.saturating_sub(start_ns);
    if elapsed >= duration_ns {
        1.0
    } else {
        (elapsed as f64 / duration_ns as f64) as f32
    }
}

/// Animation towards a target value.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Towards {
    from: f32,
    to: f32,
    since_ns: u64,
}

impl Towards {
    pub fn at(&self, now_ns: u64, duration_ns: u64, ease: fn(f32) -> f32) -> f32 {
        let t = ease(progress(self.since_ns, now_ns, duration_ns));
        self.from + (self.to - self.from) * t
    }

    pub fn aim(&mut self, to: f32, now_ns: u64, duration_ns: u64, ease: fn(f32) -> f32) {
        if self.to != to {
            self.from = self.at(now_ns, duration_ns, ease);
            self.to = to;
            self.since_ns = now_ns;
        }
    }

    /// The value at `now_ns`, or `actual` when the target is not `actual`: the owner
    /// changed its value without telling the animation, which then has nothing to show.
    pub(crate) fn shown(
        &self,
        actual: f32,
        now_ns: u64,
        duration_ns: u64,
        ease: fn(f32) -> f32,
    ) -> f32 {
        if (self.to - actual).abs() > 1e-6 {
            actual
        } else {
            self.at(now_ns, duration_ns, ease)
        }
    }

    pub fn rest(value: f32, now_ns: u64) -> Towards {
        Towards {
            from: value,
            to: value,
            since_ns: now_ns,
        }
    }
}

/// Something that leaves the window as its screen goes and comes back with it, and goes on
/// from where it was last seen however often the player turns back: a storyboard turned back
/// starts from its middle, where the thing would be there at once.
#[derive(Clone, Copy, Debug)]
pub struct Glide {
    from: f32,
    gone: bool,
    since_ns: u64,
    seen: Option<(u64, f32)>,
}

/// How a [`Glide`] goes, in ms: how long away it takes, how long back, and how long it waits
/// out of sight before it comes back.
#[derive(Clone, Copy, Debug)]
pub struct GlideTimes {
    pub leave_ms: f32,
    pub enter_ms: f32,
    pub wait_ms: f32,
}

impl Default for Glide {
    /// Out of sight.
    fn default() -> Self {
        Glide {
            from: 1.0,
            gone: true,
            since_ns: 0,
            seen: None,
        }
    }
}

impl Glide {
    /// Puts it in its place without a motion, unless it was seen within `away_ns`: for a
    /// screen that comes without a storyboard.
    pub fn rest_if_away(&mut self, now_ns: u64, away_ns: u64) {
        let here = |(seen_ns, _): (u64, f32)| now_ns.saturating_sub(seen_ns) <= away_ns;
        if !self.seen.is_some_and(here) {
            *self = Glide {
                from: 0.0,
                gone: false,
                since_ns: now_ns,
                seen: Some((now_ns, 0.0)),
            };
        }
    }

    /// How far away it is at `now_ns`: 0 in its place, 1 out of sight. Call once a frame while
    /// the screen is drawn; after `away_ns` without a call the screen was away, and it comes
    /// from out of sight.
    pub fn step(&mut self, leaving: bool, now_ns: u64, away_ns: u64, times: GlideTimes) -> f32 {
        let last = match self.seen {
            Some((seen_ns, gone)) if now_ns.saturating_sub(seen_ns) <= away_ns => gone,
            _ => {
                (self.gone, self.from) = (true, 1.0);
                1.0
            }
        };
        let ns = |ms: f32| (f64::from(ms.max(0.0)) * 1e6) as u64;
        if leaving != self.gone {
            self.gone = leaving;
            self.from = last;
            let wait = if !leaving && last >= 1.0 {
                ns(times.wait_ms)
            } else {
                0
            };
            self.since_ns = now_ns.saturating_add(wait);
        }
        let gone = if leaving {
            let t = progress(self.since_ns, now_ns, ns(times.leave_ms));
            self.from + (1.0 - self.from) * ease_in_cubic(t)
        } else {
            let t = progress(self.since_ns, now_ns, ns(times.enter_ms));
            self.from * (1.0 - ease_out_quint(t))
        };
        self.seen = Some((now_ns, gone));
        gone
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_in_out_curves_start_and_end_gently() {
        for ease in [ease_in_out_cubic, ease_swift] {
            assert_eq!(ease(0.0), 0.0);
            assert_eq!(ease(1.0), 1.0);
            // Both ends go slower than the middle.
            let slope = |t: f32| (ease(t + 0.02) - ease(t)) / 0.02;
            assert!(slope(0.0) < 0.5 && slope(0.98) < 0.1, "{}", slope(0.0));
            assert!(slope(0.4) > 1.5);
        }
        assert!(ease_swift(0.5) > 0.7);
    }

    #[test]
    fn ease_out_cubic_ends_and_shape() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert_eq!(ease_out_cubic(-1.0), 0.0);
        assert_eq!(ease_out_cubic(2.0), 1.0);
        // Ease-out is ahead of linear in the middle.
        assert!((ease_out_cubic(0.5) - 0.875).abs() < 1e-6);
        let mut last = 0.0;
        for i in 1..=100 {
            let v = ease_out_cubic(i as f32 / 100.0);
            assert!(v >= last);
            last = v;
        }
    }

    #[test]
    fn elastic_curves_start_at_0_end_at_1_and_overshoot() {
        for ease in [ease_out_elastic, ease_out_elastic_quarter] {
            assert!(ease(0.0).abs() < 1e-5);
            assert!((ease(1.0) - 1.0).abs() < 1e-5);
        }
        let peak = (1..100)
            .map(|i| ease_out_elastic(i as f32 / 100.0))
            .fold(0.0, f32::max);
        assert!(peak > 1.0, "{peak}");
        let quarter = (1..100)
            .map(|i| ease_out_elastic_quarter(i as f32 / 100.0))
            .fold(0.0, f32::max);
        assert!(quarter > 1.0, "{quarter}");
    }

    #[test]
    fn expo_and_back_end_at_1_and_back_overshoots() {
        assert!(ease_out_expo(0.0).abs() < 1e-6);
        assert!((ease_out_expo(1.0) - 1.0).abs() < 1e-6);
        assert!(ease_out_expo(0.2) > 0.7);
        assert!(ease_out_back(0.0).abs() < 1e-6);
        assert!((ease_out_back(1.0) - 1.0).abs() < 1e-6);
        let peak = (1..100)
            .map(|i| ease_out_back(i as f32 / 100.0))
            .fold(0.0, f32::max);
        assert!(peak > 1.05 && peak < 1.15, "{peak}");
    }

    #[test]
    fn progress_clamps_to_the_animation() {
        assert_eq!(progress(100, 50, 200), 0.0);
        assert_eq!(progress(100, 100, 200), 0.0);
        assert_eq!(progress(100, 200, 200), 0.5);
        assert_eq!(progress(100, 300, 200), 1.0);
        assert_eq!(progress(100, u64::MAX, 200), 1.0);
        assert_eq!(progress(100, 100, 0), 1.0);
    }

    #[test]
    fn a_glide_waits_out_of_sight_and_never_jumps() {
        const MS: u64 = 1_000_000;
        let times = GlideTimes {
            leave_ms: 130.0,
            enter_ms: 400.0,
            wait_ms: 200.0,
        };
        let away = 250 * MS;
        let mut glide = Glide::default();
        glide.rest_if_away(1_000 * MS, away);
        assert_eq!(glide.step(false, 1_000 * MS, away, times), 0.0, "in place");
        // It is gone soon, and waits before it comes back.
        let mut now = 1_000 * MS;
        let mut go = |leaving: bool, ms: u64| {
            let mut last = f32::NAN;
            for _ in 0..ms / 4 {
                now += 4 * MS;
                let gone = glide.step(leaving, now, away, times);
                assert!(last.is_nan() || (gone - last).abs() < 0.1, "{last} {gone}");
                last = gone;
            }
            last
        };
        assert_eq!(go(true, 140), 1.0);
        assert_eq!(go(false, 196), 1.0);
        assert!(go(false, 60) < 1.0);
        // Turned back before it is there: from where it is, without the wait.
        let half = go(true, 40);
        assert!(half > 0.0 && half < 1.0);
        assert!(go(false, 40) < half);
        assert_eq!(go(false, 480), 0.0);
    }
}
