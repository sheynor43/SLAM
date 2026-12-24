//! The interface scale the menus show, following the setting smoothly (ADR-0230).

/// Half-lives of the way's exponent in the length of a move: what is left at its end does
/// not show.
const STIFFNESS: f32 = 9.2;

/// How fast the spring takes the way, a second, for a move of `duration_ns`.
fn rate(duration_ns: u64) -> f32 {
    STIFFNESS / (duration_ns.max(1) as f64 / 1e9) as f32
}

/// A value that goes to its target as a damped spring: it leaves gently, and a target that
/// moves on under it, as a held slider's does, bends its way without a jolt. Copy; no
/// allocation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaleMotion {
    from: f32,
    /// How fast it went when the target was set, a second.
    speed: f32,
    to: f32,
    start_ns: u64,
}

impl ScaleMotion {
    /// At rest on `value`.
    pub fn new(value: f32) -> ScaleMotion {
        ScaleMotion {
            from: value,
            speed: 0.0,
            to: value,
            start_ns: 0,
        }
    }

    /// Aims at `to`. A new target takes the value and the speed there are at `now_ns`; the
    /// same target changes nothing. `duration_ns` is the length of the move in force.
    pub fn set_target(&mut self, to: f32, now_ns: u64, duration_ns: u64) {
        if to != self.to {
            (self.from, self.speed) = self.state(now_ns, duration_ns);
            self.to = to;
            self.start_ns = now_ns;
            // Faster than this towards a near target it would go past it.
            let most = -rate(duration_ns) * (self.from - to);
            self.speed = if most >= 0.0 {
                self.speed.min(most)
            } else {
                self.speed.max(most)
            };
        }
    }

    /// The value shown at `now_ns`: `to` once `duration_ns` has passed, at once for 0.
    pub fn value(&self, now_ns: u64, duration_ns: u64) -> f32 {
        self.state(now_ns, duration_ns).0
    }

    /// The value and its speed. Critically damped: the fastest way without going past.
    fn state(&self, now_ns: u64, duration_ns: u64) -> (f32, f32) {
        let since = now_ns.saturating_sub(self.start_ns);
        if since >= duration_ns {
            return (self.to, 0.0);
        }
        let t = (since as f64 / 1e9) as f32;
        let rate = rate(duration_ns);
        let away = self.from - self.to;
        let push = self.speed + rate * away;
        let fade = (-rate * t).exp();
        let left = (away + push * t) * fade;
        (self.to + left, push * fade - rate * left)
    }

    /// Whether the value shown at `now_ns` is still on its way.
    #[cfg(test)]
    pub fn moving(&self, now_ns: u64, duration_ns: u64) -> bool {
        self.value(now_ns, duration_ns) != self.to
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    #[test]
    fn it_reaches_the_target_after_the_duration() {
        let mut motion = ScaleMotion::new(1.0);
        motion.set_target(1.5, 10 * MS, 250 * MS);
        assert_eq!(motion.value(10 * MS, 250 * MS), 1.0);
        let mid = motion.value(100 * MS, 250 * MS);
        assert!(mid > 1.0 && mid < 1.5);
        assert!(motion.moving(100 * MS, 250 * MS));
        assert_eq!(motion.value(260 * MS, 250 * MS), 1.5);
        assert!(!motion.moving(260 * MS, 250 * MS));
    }

    #[test]
    fn a_new_target_starts_from_the_value_shown() {
        let mut motion = ScaleMotion::new(1.0);
        motion.set_target(2.0, 0, 250 * MS);
        let shown = motion.value(50 * MS, 250 * MS);
        motion.set_target(0.5, 50 * MS, 250 * MS);
        assert_eq!(motion.value(50 * MS, 250 * MS), shown);
        assert_eq!(motion.value(300 * MS, 250 * MS), 0.5);
        // It turns without a jolt: the next moment goes on as the last one went.
        let before = shown - ScaleMotion::new(1.0).value(0, 0);
        assert!(before > 0.0 && motion.value(51 * MS, 250 * MS) > shown);
        // The same target again restarts nothing.
        let before = motion;
        motion.set_target(0.5, 60 * MS, 250 * MS);
        assert_eq!(motion, before);
    }

    #[test]
    fn no_duration_is_at_once() {
        let mut motion = ScaleMotion::new(1.0);
        motion.set_target(1.8, 5, 0);
        assert_eq!(motion.value(5, 0), 1.8);
        assert!(!motion.moving(5, 0));
    }

    #[test]
    fn it_leaves_gently_and_never_goes_past() {
        let mut motion = ScaleMotion::new(1.0);
        motion.set_target(2.0, 0, 500 * MS);
        let steps: Vec<f32> = (0..=500)
            .map(|ms| motion.value(ms * MS, 500 * MS))
            .collect();
        assert!(steps.windows(2).all(|w| w[1] >= w[0] && w[1] <= 2.0));
        // The first moments are slower than the middle of the way.
        assert!(steps[5] - steps[0] < steps[60] - steps[55]);
        assert!(2.0 - steps[499] < 2e-3, "no jump at the end");
    }

    #[test]
    fn a_nearer_target_on_the_way_is_not_passed() {
        let mut motion = ScaleMotion::new(1.0);
        motion.set_target(1.5, 0, 500 * MS);
        motion.set_target(1.15, 50 * MS, 500 * MS);
        for ms in 50..600 {
            assert!(motion.value(ms * MS, 500 * MS) <= 1.15 + 1e-4, "{ms} ms");
        }
    }
}
