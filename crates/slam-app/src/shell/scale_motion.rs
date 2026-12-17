//! The interface scale the menus show, following the setting smoothly (ADR-0230).

use slam_ui::anim::ease_out_quint;

/// A value that eases to a new target. Copy; no allocation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaleMotion {
    from: f32,
    to: f32,
    start_ns: u64,
}

impl ScaleMotion {
    /// At rest on `value`.
    pub fn new(value: f32) -> ScaleMotion {
        ScaleMotion {
            from: value,
            to: value,
            start_ns: 0,
        }
    }

    /// Aims at `to`. A new target starts from the value shown at `now_ns`; the same
    /// target changes nothing. `duration_ns` is the length of the move in force.
    pub fn set_target(&mut self, to: f32, now_ns: u64, duration_ns: u64) {
        if to != self.to {
            self.from = self.value(now_ns, duration_ns);
            self.to = to;
            self.start_ns = now_ns;
        }
    }

    /// The value shown at `now_ns`: `to` once `duration_ns` has passed, at once for 0.
    pub fn value(&self, now_ns: u64, duration_ns: u64) -> f32 {
        if duration_ns == 0 {
            return self.to;
        }
        let t = now_ns.saturating_sub(self.start_ns) as f64 / duration_ns as f64;
        if t >= 1.0 {
            return self.to;
        }
        self.from + (self.to - self.from) * ease_out_quint(t as f32)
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
}
