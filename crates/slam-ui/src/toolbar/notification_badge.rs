//! The unread count's entrance, bump, pulse and exit (ADR-0239).

use crate::anim::{Towards, ease_out_back, ease_out_cubic, linear, progress};
use crate::theme::{Animations, Theme};

/// Draw-side appearance, separate from the actual unread count during the exit animation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NotificationBadgeFrame {
    pub count: u16,
    pub opacity: f32,
    pub scale: f32,
    pub fill_alpha: f32,
}

impl NotificationBadgeFrame {
    pub fn steady(count: u16) -> Self {
        Self {
            count,
            opacity: if count > 0 { 1.0 } else { 0.0 },
            scale: 1.0,
            fill_alpha: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NotificationBadge {
    count: u16,
    visible: bool,
    arrived: bool,
    show: Towards,
    bump_since: Option<u64>,
    pulse_since: u64,
}

impl NotificationBadge {
    /// A fresh notice also restarts the motion when the history is at its limit.
    pub fn note_arrival(&mut self) {
        self.arrived = true;
    }

    pub fn update(&mut self, unread: u16, now_ns: u64, theme: &Theme) -> NotificationBadgeFrame {
        let arrived = std::mem::take(&mut self.arrived);
        let visible = unread > 0;
        if visible && (!self.visible || arrived || unread != self.count) {
            self.pulse_since = now_ns;
            self.bump_since = self.visible.then_some(now_ns);
        }
        if visible {
            self.count = unread;
        }
        self.visible = visible;
        let wanted = f32::from(u8::from(visible));
        if theme.animations == Animations::Off {
            self.show = Towards::rest(wanted, now_ns);
            return NotificationBadgeFrame::steady(unread);
        }
        let duration = Theme::ns(theme.settings_badge_ms);
        self.show.aim(wanted, now_ns, duration, linear);
        let shown = self.show.at(now_ns, duration, linear);
        let mut frame = NotificationBadgeFrame {
            count: self.count,
            opacity: ease_out_cubic(shown),
            scale: 1.0,
            fill_alpha: 1.0,
        };
        if theme.animations == Animations::Full {
            let from = theme.settings_badge_from;
            frame.scale = from + (1.0 - from) * ease_out_back(shown);
            if let Some(since) = self.bump_since {
                let t = progress(since, now_ns, duration);
                frame.scale *= 1.0 + theme.settings_badge_bump * (t * std::f32::consts::PI).sin();
            }
            if frame.opacity > 0.0 {
                let period = Theme::ns(theme.notification_badge_pulse_ms).max(1);
                let phase =
                    (now_ns.saturating_sub(self.pulse_since) % period) as f32 / period as f32;
                let wave = (phase * std::f32::consts::PI).sin();
                frame.fill_alpha = 1.0 - theme.notification_badge_pulse_depth * wave * wave;
            }
        }
        frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MS: u64 = 1_000_000;

    #[test]
    fn count_pops_pulses_bumps_and_fades_away() {
        let theme = Theme::default();
        let mut badge = NotificationBadge::default();
        badge.note_arrival();
        let start = badge.update(1, MS, &theme);
        assert_eq!(start.opacity, 0.0);
        let appearing = badge.update(1, 80 * MS, &theme);
        assert!(appearing.opacity > 0.0 && appearing.opacity < 1.0);
        let pulsing = badge.update(1, 801 * MS, &theme);
        assert_eq!(pulsing.opacity, 1.0);
        assert!(pulsing.fill_alpha < 0.8);
        assert!(pulsing.fill_alpha > 0.5);
        // A new notice bumps even when the visible number stayed the same.
        badge.note_arrival();
        badge.update(1, 900 * MS, &theme);
        let bumped = badge.update(1, 1000 * MS, &theme);
        assert!(bumped.scale > 1.1);
        let leaving = badge.update(0, 1300 * MS, &theme);
        assert_eq!(leaving.count, 1);
        assert_eq!(leaving.opacity, 1.0);
        let faded = badge.update(0, 1600 * MS, &theme);
        assert_eq!(faded.opacity, 0.0);
    }

    #[test]
    fn reduced_motion_only_fades_and_disabled_motion_is_immediate() {
        let reduced = Theme::default().with_animations(Animations::Reduced, 1.0);
        let mut badge = NotificationBadge::default();
        badge.update(2, MS, &reduced);
        let frame = badge.update(2, 80 * MS, &reduced);
        assert!(frame.opacity > 0.0 && frame.opacity < 1.0);
        assert_eq!(frame.scale, 1.0);
        assert_eq!(frame.fill_alpha, 1.0);
        let off = Theme::default().with_animations(Animations::Off, 1.0);
        assert_eq!(
            badge.update(2, 100 * MS, &off),
            NotificationBadgeFrame::steady(2)
        );
        assert_eq!(
            badge.update(0, 100 * MS, &off),
            NotificationBadgeFrame::steady(0)
        );
    }
}
