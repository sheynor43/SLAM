//! Which draw rate applies (ADR-0047): the gameplay rate while a play is on a visible
//! layer of the stack, the menu rate otherwise.

use slam_engine::limiter::LimiterMode;

use crate::settings::Frame;

/// The lowest menu draw rate while the settings panel is on screen, hertz.
pub const PANEL_MIN_HZ: f64 = 60.0;

/// Remembers the rate last requested, so that the engine is only written on a change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawRateSwitch {
    last: LimiterMode,
}

impl DrawRateSwitch {
    /// A switch for an engine that starts at `initial`.
    pub fn new(initial: LimiterMode) -> DrawRateSwitch {
        DrawRateSwitch { last: initial }
    }

    /// The rate to request now, `None` while it is the one already requested. Does not
    /// allocate.
    ///
    /// A rate that follows the display is a multiple of its `refresh_hz`, 0 when not known.
    ///
    /// While the settings panel is on screen (`panel`) the menu rate is at least
    /// [`PANEL_MIN_HZ`], whatever the setting: a slow menu rate must never hide the panel
    /// that sets it. Unlimited stays unlimited; the setting comes back with the panel gone.
    pub fn next(
        &mut self,
        gameplay_visible: bool,
        panel: bool,
        frame: &Frame,
        refresh_hz: f64,
    ) -> Option<LimiterMode> {
        let wanted = if gameplay_visible {
            frame.draw.to_limiter(refresh_hz)
        } else {
            match frame.menu_draw.to_limiter(refresh_hz) {
                LimiterMode::Hz(hz) if panel && hz < PANEL_MIN_HZ => LimiterMode::Hz(PANEL_MIN_HZ),
                other => other,
            }
        };
        if wanted == self.last {
            return None;
        }
        self.last = wanted;
        Some(wanted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::DrawRate;

    fn frame(draw: f64, menu: f64) -> Frame {
        Frame {
            draw: DrawRate::Hz(draw),
            menu_draw: DrawRate::Hz(menu),
            ..Frame::default()
        }
    }

    #[test]
    fn it_follows_the_play_and_writes_only_on_a_change() {
        let f = frame(1000.0, 60.0);
        let mut switch = DrawRateSwitch::new(LimiterMode::Hz(60.0));
        // On the menu at the start: nothing to do, however often it is asked.
        assert_eq!(switch.next(false, false, &f, 144.0), None);
        assert_eq!(switch.next(false, false, &f, 144.0), None);
        // A play comes in.
        assert_eq!(
            switch.next(true, false, &f, 144.0),
            Some(LimiterMode::Hz(1000.0))
        );
        assert_eq!(switch.next(true, false, &f, 144.0), None);
        // And goes.
        assert_eq!(
            switch.next(false, false, &f, 144.0),
            Some(LimiterMode::Hz(60.0))
        );
        assert_eq!(switch.next(false, false, &f, 144.0), None);
    }

    #[test]
    fn new_settings_apply_to_the_mode_in_force() {
        let mut switch = DrawRateSwitch::new(LimiterMode::Hz(60.0));
        assert_eq!(
            switch.next(false, false, &frame(1000.0, 144.0), 144.0),
            Some(LimiterMode::Hz(144.0))
        );
        // The gameplay rate alone changing is not seen from the menu.
        assert_eq!(switch.next(false, false, &frame(240.0, 144.0), 144.0), None);
        assert_eq!(
            switch.next(true, false, &frame(240.0, 144.0), 144.0),
            Some(LimiterMode::Hz(240.0))
        );
    }

    #[test]
    fn unlimited_is_a_rate_too() {
        let mut f = frame(1000.0, 60.0);
        f.menu_draw = DrawRate::Unlimited;
        let mut switch = DrawRateSwitch::new(LimiterMode::Hz(60.0));
        assert_eq!(
            switch.next(false, false, &f, 144.0),
            Some(LimiterMode::Unlimited)
        );
    }

    #[test]
    fn the_panel_keeps_the_menu_at_sixty_or_more_and_the_setting_comes_back() {
        let slow = frame(1000.0, 30.0);
        let mut switch = DrawRateSwitch::new(LimiterMode::Hz(30.0));
        // The panel opens: 60 Hz whatever the setting says.
        assert_eq!(
            switch.next(false, true, &slow, 144.0),
            Some(LimiterMode::Hz(60.0))
        );
        assert_eq!(switch.next(false, true, &slow, 144.0), None);
        // It closes: the configured rate again.
        assert_eq!(
            switch.next(false, false, &slow, 144.0),
            Some(LimiterMode::Hz(30.0))
        );
        // A rate of 60 or more is left alone, and so is unlimited.
        let fast = frame(1000.0, 144.0);
        assert_eq!(
            switch.next(false, true, &fast, 144.0),
            Some(LimiterMode::Hz(144.0))
        );
        let mut unlimited = frame(1000.0, 30.0);
        unlimited.menu_draw = DrawRate::Unlimited;
        assert_eq!(
            switch.next(false, true, &unlimited, 144.0),
            Some(LimiterMode::Unlimited)
        );
        // A play over the panel runs at the gameplay rate.
        assert_eq!(
            switch.next(true, true, &slow, 144.0),
            Some(LimiterMode::Hz(1000.0))
        );
    }

    #[test]
    fn a_multiple_of_the_refresh_rate_follows_the_display() {
        let mut f = frame(1000.0, 60.0);
        f.menu_draw = DrawRate::Refresh(2);
        let mut switch = DrawRateSwitch::new(LimiterMode::Hz(60.0));
        assert_eq!(
            switch.next(false, false, &f, 144.0),
            Some(LimiterMode::Hz(288.0))
        );
        assert_eq!(switch.next(false, false, &f, 144.0), None);
        // The window goes to another display.
        assert_eq!(
            switch.next(false, false, &f, 60.0),
            Some(LimiterMode::Hz(120.0))
        );
        // One that does not tell its rate counts as 60 Hz.
        assert_eq!(switch.next(false, false, &f, 0.0), None);
        // Never past what the limiter takes.
        f.menu_draw = DrawRate::Refresh(8);
        assert_eq!(
            switch.next(false, false, &f, 1440.0),
            Some(LimiterMode::Hz(slam_engine::limiter::MAX_HZ))
        );
    }

    #[test]
    fn vrr_in_play_and_a_number_in_the_menus_switch_the_sync_with_the_rate() {
        let mut f = frame(0.0, 240.0);
        f.draw = DrawRate::Vrr;
        let mut switch = DrawRateSwitch::new(LimiterMode::Hz(240.0));
        let synced = |refresh| DrawRate::Vrr.to_limiter(refresh);
        assert_eq!(switch.next(true, false, &f, 75.0), Some(synced(75.0)));
        assert_eq!(switch.next(true, false, &f, 75.0), None);
        assert_eq!(switch.next(true, false, &f, 180.0), Some(synced(180.0)));
        assert_eq!(
            switch.next(false, false, &f, 180.0),
            Some(LimiterMode::Hz(240.0))
        );
        // The open panel leaves a synced rate under 60 alone: a higher one would fill the
        // display's queue.
        f.menu_draw = DrawRate::Vrr;
        assert_eq!(switch.next(false, true, &f, 60.0), Some(synced(60.0)));
    }
}
