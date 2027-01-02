//! Motion of the mod tiles' tooltip: after a wait it fades in rising, glides from tile to
//! tile while one text gives way to the next, and fades away once the pointer has left.
//! Allocation-free.

use super::mod_select::{ModHover, ModSelectSnapshot};
use crate::anim::{Towards, ease_in_out_cubic};
use crate::menu::Rect;
use crate::theme::{Animations, Theme};

/// A tile: its column and its place there.
type Tile = (usize, usize);

/// How long a tooltip that is up stays while the pointer crosses the gap between two tiles.
const LINGER_NS: u64 = 80_000_000;

/// Where a tile's tooltip belongs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TipPlace {
    pub x: f32,
    pub width: f32,
    /// The edge at the tile: the top, or the bottom of a tooltip `over` its tile.
    pub edge: f32,
    pub over: bool,
    pub height: f32,
}

impl TipPlace {
    fn top(&self, height: f32) -> f32 {
        if self.over {
            self.edge - height
        } else {
            self.edge
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Tip {
    /// The tile it belongs to.
    tile: Option<Tile>,
    /// When the pointer came to rest; `None` once it left.
    since_ns: Option<u64>,
    /// When the pointer went off the tiles.
    left_ns: Option<u64>,
    shown: Towards,
    /// The tile whose text it shows: the last one's until that has faded.
    text: Option<Tile>,
    text_shown: Towards,
    /// Its place now, and the tile that is for.
    place: Option<(Tile, TipPlace)>,
    /// How far it still is from that place.
    off: [Towards; 2],
    height: Towards,
}

impl Tip {
    /// Follows the pointer. Call [`Tip::aim`] with the place of [`Tip::tile`] after it.
    pub(super) fn update(&mut self, now_ns: u64, snapshot: &ModSelectSnapshot, theme: &Theme) {
        let over = match snapshot.hover {
            ModHover::Tile(c, i) | ModHover::Gear(c, i) => Some((c, i)),
            _ => None,
        }
        .filter(|&tile| {
            // Not over the open settings' tile, a menu or the save form's typing.
            snapshot.menu.is_none() && snapshot.flow.settings.map(|(c, i, _)| (c, i)) != Some(tile)
        });
        let length = Theme::ns(theme.mod_tip_ms);
        let delay = Theme::ns(theme.tooltip_delay_ms);
        let visible = self.alpha(now_ns, theme) > 0.0;
        match over {
            Some(tile) => {
                self.left_ns = None;
                if self.tile != Some(tile) || self.since_ns.is_none() {
                    self.tile = Some(tile);
                    // A tooltip already up moves on at once.
                    self.since_ns = Some(if visible {
                        now_ns.saturating_sub(delay)
                    } else {
                        now_ns
                    });
                }
                let due = self.since_ns.is_some_and(|at| now_ns >= at + delay);
                self.shown
                    .aim(f32::from(u8::from(due)), now_ns, length, ease_in_out_cubic);
            }
            None => {
                let left = *self.left_ns.get_or_insert(now_ns);
                let crossing = snapshot.hover == ModHover::None
                    && snapshot.menu.is_none()
                    && now_ns < left.saturating_add(LINGER_NS);
                if !(visible && crossing) {
                    self.since_ns = None;
                    self.shown.aim(0.0, now_ns, length, ease_in_out_cubic);
                }
            }
        }
    }

    /// The tile the tooltip belongs to.
    pub(super) fn tile(&self) -> Option<Tile> {
        self.tile
    }

    /// Goes to `place`, that of [`Tip::tile`]; `None` when the tile is not shown.
    pub(super) fn aim(&mut self, now_ns: u64, place: Option<TipPlace>, theme: &Theme) {
        let Some((tile, place)) = self.tile.zip(place) else {
            self.place = None;
            return;
        };
        let length = Theme::ns(theme.mod_tip_ms);
        let half = length / 2;
        let full = theme.animations == Animations::Full;
        let drawn = self
            .area(now_ns, theme)
            .filter(|_| self.alpha(now_ns, theme) > 0.0);
        let Some(drawn) = drawn else {
            // Out of sight it is there at once.
            self.place = Some((tile, place));
            self.off = [Towards::rest(0.0, now_ns); 2];
            self.height = Towards::rest(place.height, now_ns);
            self.text = Some(tile);
            self.text_shown = Towards::rest(1.0, now_ns);
            return;
        };
        let moved = self.place.is_some_and(|(of, _)| of != tile);
        self.place = Some((tile, place));
        if !full {
            self.off = [Towards::rest(0.0, now_ns); 2];
            self.height = Towards::rest(place.height, now_ns);
            if moved {
                self.text = Some(tile);
                self.text_shown = Towards::rest(0.0, now_ns);
            }
            self.text_shown.aim(1.0, now_ns, half, ease_in_out_cubic);
            return;
        }
        if moved {
            let top = place.top(drawn.height);
            self.off = [drawn.x - place.x, drawn.y - top].map(|from| {
                let mut off = Towards::rest(from, now_ns);
                off.aim(0.0, now_ns, length, ease_in_out_cubic);
                off
            });
        }
        // The old text goes, then the new one comes.
        let gone = self.text_shown.at(now_ns, half, ease_in_out_cubic) <= 0.0;
        if self.text != Some(tile) && gone {
            self.text = Some(tile);
        }
        let own = self.text == Some(tile);
        self.text_shown
            .aim(f32::from(u8::from(own)), now_ns, half, ease_in_out_cubic);
        // It grows before the longer text comes and shrinks after the longer one has gone.
        if own || place.height > drawn.height {
            self.height
                .aim(place.height, now_ns, half, ease_in_out_cubic);
        }
    }

    /// How opaque the tooltip is.
    pub(super) fn alpha(&self, now_ns: u64, theme: &Theme) -> f32 {
        self.shown
            .at(now_ns, Theme::ns(theme.mod_tip_ms), ease_in_out_cubic)
    }

    /// The tile whose text is shown and how opaque it is in the tooltip.
    pub(super) fn text(&self, now_ns: u64, theme: &Theme) -> Option<(Tile, f32)> {
        let half = Theme::ns(theme.mod_tip_ms) / 2;
        let alpha = self.text_shown.at(now_ns, half, ease_in_out_cubic);
        self.text.map(|tile| (tile, alpha))
    }

    /// Where the tooltip is now, without its rise.
    pub(super) fn area(&self, now_ns: u64, theme: &Theme) -> Option<Rect> {
        let length = Theme::ns(theme.mod_tip_ms);
        let (_, place) = self.place?;
        let [dx, dy] = self
            .off
            .map(|off| off.at(now_ns, length, ease_in_out_cubic));
        let height = self.height.at(now_ns, length / 2, ease_in_out_cubic);
        Some(Rect {
            x: place.x + dx,
            y: place.top(height) + dy,
            width: place.width,
            height,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::ModColumns;
    use super::super::mod_select::{MAX_COLUMNS, ModSelect};
    use super::*;

    const MS: u64 = 1_000_000;

    /// The tooltip with a pointer over three tiles side by side, the middle one's text
    /// three times as long and the last one's tooltip over its tile.
    struct Bench {
        tip: Tip,
        snapshot: ModSelectSnapshot,
        theme: Theme,
    }

    impl Bench {
        fn new(theme: Theme) -> Bench {
            let mut columns: ModColumns = [&[]; MAX_COLUMNS];
            columns[0] = &["EZ", "NF", "HT"];
            let mut panel = ModSelect::new(columns);
            panel.open();
            Bench {
                tip: Tip::default(),
                snapshot: panel.snapshot(),
                theme,
            }
        }

        fn place((_, index): Tile) -> TipPlace {
            TipPlace {
                x: 100.0 * index as f32,
                width: 200.0,
                edge: 300.0,
                over: index == 2,
                height: if index == 1 { 90.0 } else { 30.0 },
            }
        }

        /// One frame at `at_ms`.
        fn frame(&mut self, at_ms: u64, hover: ModHover) {
            self.snapshot.hover = hover;
            let now = at_ms * MS;
            self.tip.update(now, &self.snapshot, &self.theme);
            let place = self.tip.tile().map(Self::place);
            self.tip.aim(now, place, &self.theme);
        }

        fn alpha(&self, at_ms: u64) -> f32 {
            self.tip.alpha(at_ms * MS, &self.theme)
        }

        fn area(&self, at_ms: u64) -> Rect {
            self.tip.area(at_ms * MS, &self.theme).unwrap()
        }

        fn text(&self, at_ms: u64) -> (Tile, f32) {
            self.tip.text(at_ms * MS, &self.theme).unwrap()
        }

        /// Rests on the first tile until its tooltip is up, at 1000 ms.
        fn up(&mut self) {
            for at in 1..=1000 {
                self.frame(at, ModHover::Tile(0, 0));
            }
            assert_eq!(self.alpha(1000), 1.0);
        }
    }

    #[test]
    fn a_tooltip_waits_for_the_pointer_to_rest_and_fades_away() {
        let mut b = Bench::new(Theme::default());
        b.frame(1, ModHover::Tile(0, 0));
        b.frame(300, ModHover::Tile(0, 0));
        assert_eq!(b.alpha(300), 0.0);
        b.up();
        for at in 1001..=1400 {
            b.frame(at, ModHover::None);
        }
        assert_eq!(b.alpha(1400), 0.0);
        // Gone, it waits again.
        b.frame(1401, ModHover::Tile(0, 1));
        b.frame(1500, ModHover::Tile(0, 1));
        assert_eq!(b.alpha(1500), 0.0);
    }

    #[test]
    fn it_goes_from_tile_to_tile_without_a_jump() {
        let mut b = Bench::new(Theme::default());
        b.up();
        let (mut area, mut text) = (b.area(1000), b.text(1000));
        // To the long text, and on to the one over its tile before the move is over.
        for at in 1001..=1800 {
            let index = if at < 1130 { 1 } else { 2 };
            b.frame(at, ModHover::Tile(0, index));
            let (now, shown) = (b.area(at), b.text(at));
            assert!((now.x - area.x).abs() < 5.0, "x at {at}");
            assert!((now.y - area.y).abs() < 5.0, "y at {at}");
            assert!((now.height - area.height).abs() < 5.0, "height at {at}");
            // A text changes only unseen, and never hangs out of the tooltip.
            assert!(shown.0 == text.0 || text.1 < 0.05, "text at {at}");
            assert!(shown.1 == 0.0 || now.height >= Bench::place(shown.0).height - 1e-3);
            assert_eq!(b.alpha(at), 1.0);
            (area, text) = (now, shown);
        }
        assert_eq!(text, ((0, 2), 1.0));
        assert_eq!((area.x, area.y, area.height), (200.0, 270.0, 30.0));
    }

    #[test]
    fn crossing_the_tiles_quickly_does_not_blink() {
        let mut b = Bench::new(Theme::default());
        b.up();
        for at in 1001..=1600 {
            // 40 ms on a tile, 20 in the gap after it.
            let step = at - 1001;
            let hover = if step % 60 < 40 {
                ModHover::Tile(0, (step / 60 % 3) as usize)
            } else {
                ModHover::None
            };
            b.frame(at, hover);
            assert_eq!(b.alpha(at), 1.0, "at {at}");
        }
        // And a pointer that never rests brings none up.
        let mut b = Bench::new(Theme::default());
        for at in 1..=900 {
            b.frame(at, ModHover::Tile(0, (at / 60 % 3) as usize));
            assert_eq!(b.alpha(at), 0.0, "at {at}");
        }
    }

    #[test]
    fn without_animations_it_is_there_at_once() {
        for (mode, fades) in [(Animations::Off, false), (Animations::Reduced, true)] {
            let mut b = Bench::new(Theme::default().with_animations(mode, 1.0));
            b.frame(1, ModHover::Tile(0, 0));
            b.frame(402, ModHover::Tile(0, 0));
            b.frame(403, ModHover::Tile(0, 0));
            assert_eq!(b.alpha(403) < 1.0, fades);
            b.frame(1000, ModHover::Tile(0, 0));
            b.frame(1001, ModHover::Tile(0, 1));
            // Neither slides.
            let area = b.area(1001);
            assert_eq!((area.x, area.height), (100.0, 90.0));
            b.frame(1002, ModHover::Tile(0, 1));
            let (tile, alpha) = b.text(1002);
            assert_eq!((tile, alpha < 1.0), ((0, 1), fades));
        }
    }
}
