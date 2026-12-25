//! The tile of the project's links at the bottom left of the main menu: the site, the
//! sources and the way to support it take turns in it. The pointer on it holds it and lifts it, a click opens the
//! link shown, the wheel over it or a click on a dot changes it.
//!
//! [`Carousel`] is the update side, [`LinksSnapshot`] what the draw side shows. Neither
//! allocates.

use super::Rect;
use crate::anim::{Towards, ease_in_out_cubic, progress};
use crate::theme::{Theme, typography::units};

/// Where a link leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuLink {
    Site,
    Github,
    /// Where the project can be given money.
    Support,
}

impl MenuLink {
    /// In the order they take turns.
    pub const ALL: [MenuLink; 3] = [MenuLink::Site, MenuLink::Github, MenuLink::Support];
}

/// The tile's sizes, in the menu's points: the mockup's pixels at 1080p.
pub(super) const WIDTH: f32 = units(330.0);
pub(super) const HEIGHT: f32 = units(76.0);
const LEFT: f32 = units(40.0);
const BOTTOM: f32 = units(34.0);
/// The most of the window's width it takes.
const MOST_OF_WIDTH: f32 = 0.34;

/// The tile in a `width` × `height` window at `scale` pixels per point.
pub(super) fn place(width: f32, height: f32, scale: f32) -> Rect {
    let scale = scale.min(width * MOST_OF_WIDTH / WIDTH);
    Rect {
        x: LEFT * scale,
        y: height - (BOTTOM + HEIGHT) * scale,
        width: WIDTH * scale,
        height: HEIGHT * scale,
    }
}

/// The place pointed at to take dot `i`, at the tile's bottom right.
pub(super) fn dot_cell(tile: &Rect, i: usize) -> Rect {
    let unit = tile.height / HEIGHT;
    let (w, h) = (units(22.0) * unit, units(22.0) * unit);
    let count = MenuLink::ALL.len();
    Rect {
        x: tile.x + tile.width - units(6.0) * unit - w * (count - i) as f32,
        y: tile.y + tile.height - h,
        width: w,
        height: h,
    }
}

/// The update side.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Carousel {
    pub(super) hidden: bool,
    shown: usize,
    from: usize,
    /// The way it went: 1 forwards, -1 back.
    way: f32,
    changed_ns: Option<u64>,
    /// Since when the link shown has had its turn.
    since_ns: Option<u64>,
    hovered: bool,
    lift: Towards,
    /// The wheel's parts of a notch.
    wheel: f32,
}

/// The tile as drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinksSnapshot {
    /// Where it stands, lifted under the pointer.
    pub rect: Rect,
    pub shown: MenuLink,
    pub from: MenuLink,
    /// How far the link shown has taken the other's place, 0 to 1, and which way.
    pub turn: f32,
    pub way: f32,
    /// How much the pointer lights it, 0 to 1.
    pub lit: f32,
    /// Where the faint logo is on its round, in turns.
    pub drift: f32,
    /// When this was, for the tile's way out of the window and back.
    pub now_ns: u64,
}

impl Carousel {
    pub(super) fn link(&self) -> MenuLink {
        MenuLink::ALL[self.shown]
    }

    pub(super) fn hovered(&self) -> bool {
        self.hovered && !self.hidden
    }

    pub(super) fn hover(&mut self, on: bool, now_ns: u64, theme_ms: f32) {
        let on = on && !self.hidden;
        if on != self.hovered {
            self.hovered = on;
            // Left, the link shown has a whole turn again.
            self.since_ns = Some(now_ns);
            self.lift.aim(
                f32::from(u8::from(on)),
                now_ns,
                Theme::ns(theme_ms),
                ease_in_out_cubic,
            );
        }
    }

    /// Shows link `to`, stepping `way`; its turn starts again.
    pub(super) fn show(&mut self, to: usize, way: f32, now_ns: u64) {
        self.since_ns = Some(now_ns);
        let to = to % MenuLink::ALL.len();
        if to != self.shown {
            self.from = self.shown;
            self.shown = to;
            self.way = way;
            self.changed_ns = Some(now_ns);
        }
    }

    /// The wheel turned `notches` over the tile, positive towards the next link.
    pub(super) fn wheel(&mut self, notches: f32, now_ns: u64) {
        self.wheel += notches;
        if self.wheel.abs() >= 1.0 {
            let way = self.wheel.signum();
            self.wheel = 0.0;
            let len = MenuLink::ALL.len();
            let to = self.shown + if way > 0.0 { 1 } else { len - 1 };
            self.show(to, way, now_ns);
        }
    }

    /// Passes the turn on after `period_ms`; not while pointed at.
    pub(super) fn tick(&mut self, now_ns: u64, period_ms: f32) {
        let since = *self.since_ns.get_or_insert(now_ns);
        if self.hovered {
            self.since_ns = Some(now_ns);
        } else if now_ns.saturating_sub(since) >= Theme::ns(period_ms) {
            self.show(self.shown + 1, 1.0, now_ns);
        }
    }

    /// The tile standing at `tile`, lifted as it is now.
    pub(super) fn lifted(&self, tile: Rect, now_ns: u64, times: &LinkTimes) -> Rect {
        let lit = self
            .lift
            .at(now_ns, Theme::ns(times.hover_ms), ease_in_out_cubic);
        Rect {
            y: tile.y - times.lift * (tile.height / HEIGHT) * lit,
            ..tile
        }
    }

    pub(super) fn snapshot(
        &self,
        tile: Rect,
        now_ns: u64,
        times: &LinkTimes,
    ) -> Option<LinksSnapshot> {
        if self.hidden {
            return None;
        }
        let lit = self
            .lift
            .at(now_ns, Theme::ns(times.hover_ms), ease_in_out_cubic);
        let turn = self.changed_ns.map_or(1.0, |at| {
            ease_in_out_cubic(progress(at, now_ns, Theme::ns(times.slide_ms)))
        });
        let drift_ns = Theme::ns(times.drift_ms);
        Some(LinksSnapshot {
            rect: self.lifted(tile, now_ns, times),
            shown: self.link(),
            from: MenuLink::ALL[self.from],
            turn,
            way: if times.moves { self.way } else { 0.0 },
            lit,
            drift: if times.moves {
                (now_ns % drift_ns) as f32 / drift_ns as f32
            } else {
                0.0
            },
            now_ns,
        })
    }
}

/// The theme's durations and distances of the tile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct LinkTimes {
    pub period_ms: f32,
    pub slide_ms: f32,
    pub hover_ms: f32,
    pub drift_ms: f32,
    pub lift: f32,
    /// Whether it slides, lifts and drifts, not only fades.
    pub moves: bool,
}

impl LinkTimes {
    pub(super) fn new(theme: &Theme) -> LinkTimes {
        let moves = theme.animations == crate::theme::Animations::Full;
        LinkTimes {
            period_ms: theme.menu_links_period_ms,
            slide_ms: theme.menu_links_slide_ms,
            hover_ms: theme.menu_links_hover_ms,
            drift_ms: theme.menu_links_drift_ms,
            lift: if moves { theme.menu_links_lift } else { 0.0 },
            moves,
        }
    }
}
