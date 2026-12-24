//! The footer buttons' feedback (ADR-0175): the hover fade, the press pop, the Mods flash and
//! the sliding in and out of the presets, the pin and the reset button. A state machine over
//! time; the view feeds it the targets each frame and reads the amounts back. Without the
//! effects every amount jumps to its target.

use super::footer::{FooterButton, FooterButtons, MAX_PRESETS};
use crate::anim::{Glide, GlideTimes, approach};
use crate::theme::Theme;

/// Buttons that have a hover and a press amount: Back, Mods, Random, Options, the presets,
/// the pin, reset.
const SLOTS: usize = 6 + MAX_PRESETS;

fn slot(button: FooterButton) -> usize {
    match button {
        FooterButton::Back => 0,
        FooterButton::Mods => 1,
        FooterButton::Pin => 2,
        FooterButton::Reset => 3,
        FooterButton::Random => 4,
        FooterButton::Options => 5,
        FooterButton::Preset(i) => 6 + i.min(MAX_PRESETS - 1),
    }
}

/// How much of each optional button's place is open, 0 (gone) to 1 (fully there).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FooterPresence {
    pub presets: [f32; MAX_PRESETS],
    pub pin: f32,
    pub reset: f32,
}

/// The animation state of the footer.
#[derive(Clone, Copy, Debug, Default)]
pub struct FooterAnim {
    hover: [f32; SLOTS],
    press: [f32; SLOTS],
    presence: FooterPresence,
    last_ns: Option<u64>,
    flash_at: Option<u64>,
}

impl FooterAnim {
    /// Advances to `now_ns` towards the targets: the hovered and pressed buttons, and which
    /// buttons `target` shows.
    pub fn update(
        &mut self,
        now_ns: u64,
        target: &FooterButtons,
        hover: Option<FooterButton>,
        pressed: Option<FooterButton>,
        theme: &Theme,
    ) {
        let dt_ms = match self.last_ns {
            Some(last) => now_ns.saturating_sub(last) as f32 / 1.0e6,
            None => 0.0,
        };
        let first = self.last_ns.is_none();
        self.last_ns = Some(now_ns);
        // Without the effects (or on the first frame) everything stands at its target.
        let snap = !theme.effects || first;
        let step = |ms: f32| {
            if snap || ms <= 0.0 {
                1.0
            } else {
                (dt_ms / ms).min(1.0)
            }
        };
        let hot = hover.map(slot);
        let held = pressed.map(slot);
        for i in 0..SLOTS {
            let up = if hot == Some(i) { 1.0 } else { 0.0 };
            let down = if held == Some(i) { 1.0 } else { 0.0 };
            self.hover[i] = approach(self.hover[i], up, step(theme.footer_hover_ms));
            let ms = if down > self.press[i] {
                theme.footer_press_ms
            } else {
                theme.footer_release_ms
            };
            self.press[i] = approach(self.press[i], down, step(ms));
        }
        let slide = step(theme.footer_slot_ms);
        for (i, p) in self.presence.presets.iter_mut().enumerate() {
            let to = (i < target.preset_count) as u32 as f32;
            *p = approach(*p, to, slide);
        }
        self.presence.pin = approach(self.presence.pin, target.pin.is_some() as u32 as f32, slide);
        self.presence.reset = approach(
            self.presence.reset,
            target.reset.is_some() as u32 as f32,
            slide,
        );
    }

    /// The Mods button's selection changed: it flashes and its text fades in.
    pub fn flash_mods(&mut self, now_ns: u64, theme: &Theme) {
        if theme.effects {
            self.flash_at = Some(now_ns);
        }
    }

    /// How lit `button` is by the pointer, 0 to 1.
    pub fn hover(&self, button: FooterButton) -> f32 {
        self.hover[slot(button)]
    }

    /// How far `button` is pressed in, 0 to 1; it fades back after the release.
    pub fn press(&self, button: FooterButton) -> f32 {
        self.press[slot(button)]
    }

    /// The flash of the Mods button at `now_ns`: 1 at the change, 0 after
    /// [`Theme::footer_flash_ms`].
    pub fn mods_flash(&self, now_ns: u64, theme: &Theme) -> f32 {
        let Some(at) = self.flash_at else { return 0.0 };
        let ms = theme.footer_flash_ms.max(0.0);
        let done = crate::anim::progress(at, now_ns, (ms * 1.0e6) as u64);
        1.0 - crate::anim::ease_out_quint(done)
    }

    pub fn presence(&self) -> &FooterPresence {
        &self.presence
    }
}

/// Where the footer bar is between its place and under the window.
#[derive(Clone, Copy, Debug, Default)]
pub struct FooterSlide(Glide);

/// The way down, as a part of `Theme::footer_slide_ms`: as long as the other parts leave.
const DOWN: f32 = 0.7;
/// The bar waits as long, as a part of the same: the menu's tile of links, which stands where
/// it comes, is gone by then.
const WAIT: f32 = 0.32;

impl FooterSlide {
    /// How far down the bar is at `now_ns`: 0 in its place, 1 out of sight. `leaving`: the
    /// screen goes back to the menu. Call once a frame while the screen is drawn.
    pub fn step(&mut self, leaving: bool, now_ns: u64, theme: &Theme) -> f32 {
        let ms = theme.footer_slide_ms;
        let times = GlideTimes {
            leave_ms: ms * DOWN,
            enter_ms: ms,
            wait_ms: ms * WAIT,
        };
        let away = Theme::ns(theme.song_footer_away_ms);
        self.0.step(leaving, now_ns, away, times)
    }
}

#[cfg(test)]
mod tests;
