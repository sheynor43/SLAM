//! The `results` section of a HUD layout applied to the results screen (ADR-0199). The
//! screen's look still computes every part's rectangle, the slot; the element of the
//! matching kind then places the part relative to it.

use super::stable::{SLOT_COUNT, Slot};
use crate::hud_layout::{ComponentKind, LayoutElement, SlotPlacement};
use crate::menu::Rect;

/// One placement per part of the results screen; the default leaves every part where its
/// look puts it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ResultsPlacement {
    /// Only alpha and visibility apply: the stable look's panel and details plate. The
    /// theme look draws no background of its own.
    pub background: SlotPlacement,
    pub title: SlotPlacement,
    pub rank: SlotPlacement,
    /// The left column as one block.
    pub info: SlotPlacement,
    /// The right column as one block.
    pub stats: SlotPlacement,
    /// The stable look's health graph.
    pub graph: SlotPlacement,
    /// Both buttons as one block.
    pub buttons: SlotPlacement,
    pub hint: SlotPlacement,
}

impl ResultsPlacement {
    /// The first element of each kind in `section` (a layout's `results`); the style's own
    /// placement for a kind without one.
    pub fn from_section(section: &[LayoutElement]) -> ResultsPlacement {
        let find = |kind| SlotPlacement::find(section, &kind);
        ResultsPlacement {
            background: find(ComponentKind::ResultsBackground),
            title: find(ComponentKind::ResultsTitle),
            rank: find(ComponentKind::ResultsRank),
            info: find(ComponentKind::ResultsInfo),
            stats: find(ComponentKind::ResultsStats),
            graph: find(ComponentKind::ResultsGraph),
            buttons: find(ComponentKind::ResultsButtons),
            hint: find(ComponentKind::ResultsHint),
        }
    }

    /// The placement of a stable sprite's slot.
    pub fn slot(&self, slot: Slot) -> &SlotPlacement {
        match slot {
            Slot::Background => &self.background,
            Slot::Title => &self.title,
            Slot::Rank => &self.rank,
            Slot::Info => &self.info,
            Slot::Stats => &self.stats,
        }
    }
}

/// Whether `p` moves or resizes its part (alpha and visibility aside).
pub(super) fn moves(p: &SlotPlacement) -> bool {
    !p.keeps_the_slot()
}

/// `rect` placed by `p` on a `width` x `height` window.
pub(super) fn place_rect(p: &SlotPlacement, rect: Rect, width: f32, height: f32) -> Rect {
    if !moves(p) {
        return rect;
    }
    let (at, size) = p.place([rect.x, rect.y], [rect.width, rect.height], width, height);
    Rect {
        x: at[0],
        y: at[1],
        width: size[0],
        height: size[1],
    }
}

/// The bounding box of the non-empty `rects`.
pub(super) fn union<'a>(rects: impl IntoIterator<Item = &'a Rect>) -> Option<Rect> {
    rects
        .into_iter()
        .filter(|r| r.width > 0.0 && r.height > 0.0)
        .fold(None, |acc, r| {
            Some(match acc {
                None => *r,
                Some(a) => {
                    let (x0, y0) = (a.x.min(r.x), a.y.min(r.y));
                    let x1 = (a.x + a.width).max(r.x + r.width);
                    let y1 = (a.y + a.height).max(r.y + r.height);
                    Rect {
                        x: x0,
                        y: y0,
                        width: x1 - x0,
                        height: y1 - y0,
                    }
                }
            })
        })
}

/// How the parts of a block follow it: a point `p` of the slot goes to
/// `to + (p - from) * scale`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BlockMap {
    from: [f32; 2],
    to: [f32; 2],
    scale: [f32; 2],
}

impl BlockMap {
    pub(super) const IDENTITY: BlockMap = BlockMap {
        from: [0.0, 0.0],
        to: [0.0, 0.0],
        scale: [1.0, 1.0],
    };

    /// The map of a block whose slot is `slot`, placed by `p`.
    pub(super) fn new(p: &SlotPlacement, slot: Rect, width: f32, height: f32) -> BlockMap {
        if !moves(p) {
            return BlockMap::IDENTITY;
        }
        let (at, _) = p.place([slot.x, slot.y], [slot.width, slot.height], width, height);
        BlockMap {
            from: [slot.x, slot.y],
            to: at,
            scale: p.scale,
        }
    }

    pub(super) fn point(&self, p: [f32; 2]) -> [f32; 2] {
        [
            self.to[0] + (p[0] - self.from[0]) * self.scale[0],
            self.to[1] + (p[1] - self.from[1]) * self.scale[1],
        ]
    }

    pub(super) fn rect(&self, r: Rect) -> Rect {
        if *self == BlockMap::IDENTITY {
            return r;
        }
        let at = self.point([r.x, r.y]);
        Rect {
            x: at[0],
            y: at[1],
            width: r.width * self.scale[0],
            height: r.height * self.scale[1],
        }
    }
}

/// The maps of the stable look's slots; [`Slot::Background`] never moves.
pub(super) type SlotMaps = [BlockMap; SLOT_COUNT];
