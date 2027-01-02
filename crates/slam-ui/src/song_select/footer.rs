//! The footer bar of the song select (ADR-0175, ADR-0210): Back, Mods, Random, Options.
//! Geometry only: the bar and where its buttons are, shared by hit testing (update) and
//! drawing.

use crate::menu::Rect;
use crate::theme::Theme;

/// A button of the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FooterButton {
    Back,
    Mods,
    /// A random set.
    Random,
    /// The beatmap options.
    Options,
}

/// The bar and the sizes its buttons are laid out with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FooterLayout {
    /// The strip along the bottom of the window.
    pub bar: Rect,
    margin: f32,
    top: f32,
    height: f32,
    gap: f32,
    back_width: f32,
    action_width: f32,
    mods_width: f32,
}

/// Where the buttons are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FooterButtons {
    pub back: Rect,
    pub mods: Rect,
    /// Random and Options, after Mods (ADR-0210).
    pub random: Rect,
    pub options: Rect,
    bar: Rect,
}

impl FooterLayout {
    pub fn new(width: f32, height: f32, theme: &Theme) -> FooterLayout {
        let scale = theme.scale(height);
        let m = &theme.song_mock;
        let bar_height = m.footer_height * scale;
        let button_height = m.button_height * scale;
        FooterLayout {
            bar: Rect {
                x: 0.0,
                y: height - bar_height,
                width,
                height: bar_height,
            },
            margin: m.footer_pad * scale,
            top: height - bar_height + (bar_height - button_height) / 2.0,
            height: button_height,
            gap: m.footer_gap * scale,
            back_width: m.footer_back_width * scale,
            action_width: m.footer_action_width * scale,
            mods_width: m.footer_mods_width * scale,
        }
    }

    /// The buttons of the bar, left to right in the order of [`FooterButton`].
    pub fn buttons(&self) -> FooterButtons {
        let mut x = self.margin;
        let mut place = |width: f32| {
            let rect = Rect {
                x,
                y: self.top,
                width,
                height: self.height,
            };
            x += width + self.gap;
            rect
        };
        FooterButtons {
            back: place(self.back_width),
            mods: place(self.mods_width),
            random: place(self.action_width),
            options: place(self.action_width),
            bar: self.bar,
        }
    }
}

impl FooterButtons {
    /// The button under the point, if any.
    pub fn at(&self, x: f32, y: f32) -> Option<FooterButton> {
        let hit = |r: &Rect| r.contains(x, y);
        if hit(&self.back) {
            return Some(FooterButton::Back);
        }
        if hit(&self.mods) {
            return Some(FooterButton::Mods);
        }
        if hit(&self.random) {
            return Some(FooterButton::Random);
        }
        if hit(&self.options) {
            return Some(FooterButton::Options);
        }
        None
    }

    /// Whether the point is on the bar (a button or not).
    pub fn on_bar(&self, x: f32, y: f32) -> bool {
        self.bar.contains(x, y)
    }

    /// The rectangle of `button`.
    pub fn rect(&self, button: FooterButton) -> Rect {
        match button {
            FooterButton::Back => self.back,
            FooterButton::Mods => self.mods,
            FooterButton::Random => self.random,
            FooterButton::Options => self.options,
        }
    }
}
