//! Free placement of the toolbar's items (ADR-0235): every item may have a position, an
//! anchor (the bar's left edge, middle or right edge) and an offset from it in design units,
//! so that items at the right edge stay there when the window changes its width. Items
//! without a position stand where the groups' order puts them.
//!
//! Everything here is a pure function over fixed-capacity arrays: the layout resolves
//! overlaps once per layout, and nothing allocates.

use super::*;

/// How many items the bar has at most: the fixed ones, the menu button and the pins.
pub const ITEM_COUNT: usize = MAX_PINS + 6;

/// The slot of `item` in arrays of [`ITEM_COUNT`] places.
pub fn item_index(item: Target) -> usize {
    match item {
        Target::Settings => 0,
        Target::Home => 1,
        Target::Player => 2,
        Target::Clock => 3,
        Target::Notifications => 4,
        Target::PinMenu => 5,
        Target::Pin(pin) => 6 + pin.min(MAX_PINS - 1),
    }
}

/// The item of slot `index` of [`item_index`].
pub fn item_at(index: usize) -> Target {
    match index {
        0 => Target::Settings,
        1 => Target::Home,
        2 => Target::Player,
        3 => Target::Clock,
        4 => Target::Notifications,
        5 => Target::PinMenu,
        pin => Target::Pin((pin - 6).min(MAX_PINS - 1)),
    }
}

/// What an item's offset is measured from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Anchor {
    /// The bar's left edge, to the item's left edge.
    #[default]
    Left,
    /// The bar's middle, to the item's middle.
    Centre,
    /// The bar's right edge, to the item's right edge (the offset is negative inwards).
    Right,
}

impl Anchor {
    pub const ALL: [Self; 3] = [Self::Left, Self::Centre, Self::Right];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Centre => "centre",
            Self::Right => "right",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|anchor| anchor.name() == name)
    }
}

/// An item's place along the bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemPos {
    pub anchor: Anchor,
    /// Design units (the bar's scale 1) from the anchor.
    pub offset: f32,
}

/// The positions of the bar's items, by [`item_index`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ToolbarPositions {
    slots: [Option<ItemPos>; ITEM_COUNT],
}

impl ToolbarPositions {
    pub fn get(&self, item: Target) -> Option<ItemPos> {
        self.slots[item_index(item)]
    }

    pub fn set(&mut self, item: Target, pos: Option<ItemPos>) {
        self.slots[item_index(item)] = pos;
    }

    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(Option::is_none)
    }

    /// The items that have a position.
    pub fn iter(&self) -> impl Iterator<Item = (Target, ItemPos)> + '_ {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(i, pos)| pos.map(|pos| (item_at(i), pos)))
    }
}

/// Moves `xs` (left edges, widths `ws`) apart so that no two items overlap, a `gap` between
/// neighbours, all within `left..right`. With `first`, that item keeps its place and the
/// others give way to the nearest free side of it; without, the items are swept from the
/// left. Fixed capacity, deterministic: ties go to the lower index.
pub(super) fn resolve(
    xs: &mut [f32],
    ws: &[f32],
    first: Option<usize>,
    left: f32,
    right: f32,
    gap: f32,
) {
    let n = xs.len().min(ITEM_COUNT);
    let mut order = [0_usize; ITEM_COUNT];
    for (i, slot) in order.iter_mut().enumerate().take(n) {
        *slot = i;
    }
    let centre = |xs: &[f32], i: usize| xs[i] + ws[i] / 2.0;
    // Insertion sort by the items' middles.
    let sort = |order: &mut [usize], xs: &[f32]| {
        for i in 1..order.len() {
            let mut k = i;
            while k > 0 {
                let (a, b) = (order[k - 1], order[k]);
                if centre(xs, a) > centre(xs, b) {
                    order.swap(k - 1, k);
                    k -= 1;
                } else {
                    break;
                }
            }
        }
    };
    sort(&mut order[..n], xs);
    if let Some(first) = first.filter(|&p| p < n) {
        xs[first] = xs[first].clamp(left, (right - ws[first]).max(left));
        let at = order[..n].iter().position(|&i| i == first).unwrap_or(0);
        // Items right of it give way to the right; one that would be pushed off the bar
        // goes to its left instead, so the dropped item keeps its place.
        let mut limit = xs[first] + ws[first] + gap;
        let mut flipped = false;
        for &i in &order[at + 1..n] {
            let x = xs[i].max(limit);
            if x + ws[i] > right {
                xs[i] = xs[first] - gap - ws[i];
                flipped = true;
            } else {
                xs[i] = x;
                limit = x + ws[i] + gap;
            }
        }
        if flipped {
            sort(&mut order[..n], xs);
        }
        let at = order[..n].iter().position(|&i| i == first).unwrap_or(0);
        let mut limit = xs[first] - gap;
        for &i in order[..at].iter().rev() {
            xs[i] = xs[i].min(limit - ws[i]);
            limit = xs[i] - gap;
        }
    }
    let order = &order[..n];
    let mut limit = left;
    for &i in order {
        xs[i] = xs[i].max(limit);
        limit = xs[i] + ws[i] + gap;
    }
    let mut limit = right;
    for &i in order.iter().rev() {
        xs[i] = xs[i].min(limit - ws[i]);
        limit = xs[i] - gap;
    }
    for &i in order {
        xs[i] = xs[i].max(left);
    }
}

/// How far, in pixels, an item has to be pushed to count as moved.
const MOVED: f32 = 0.5;

fn round2(value: f32) -> f32 {
    (value * 100.0).round() / 100.0
}

/// How far the pill snaps to the middle, in grid steps (ADR-0235).
pub const MAGNET_STEPS: f32 = 2.0;

impl ToolbarLayout {
    /// The layout with the items at `positions` (ADR-0235).
    pub fn with_positions(mut self, positions: ToolbarPositions) -> Self {
        self.positions = positions;
        self.place_player();
        self
    }

    /// The layout with every item moved by `shift` design units along the bar: where the
    /// items are on their way to their places (see [`ItemEase`]).
    pub fn with_item_shift(mut self, shift: [f32; ITEM_COUNT]) -> Self {
        self.shift = shift;
        self.place_player();
        self
    }

    pub fn positions(&self) -> &ToolbarPositions {
        &self.positions
    }

    /// The items that have a place on the bar now, with their left edges and widths.
    fn free_items(
        &self,
    ) -> (
        [Target; ITEM_COUNT],
        [f32; ITEM_COUNT],
        [f32; ITEM_COUNT],
        usize,
    ) {
        let mut ids = [Target::Settings; ITEM_COUNT];
        let mut xs = [0.0; ITEM_COUNT];
        let mut ws = [0.0; ITEM_COUNT];
        let mut n = 0;
        for slot in self.order.items() {
            if let Slot::Item(item) = *slot
                && n < ITEM_COUNT
                && let Some(rect) = self.item(item)
            {
                (ids[n], xs[n], ws[n]) = (item, rect.x, rect.width);
                n += 1;
            }
        }
        (ids, xs, ws, n)
    }

    fn x_of(&self, pos: ItemPos, width: f32) -> f32 {
        let offset = pos.offset * self.scale;
        match pos.anchor {
            Anchor::Left => self.bar.x + offset,
            Anchor::Centre => self.bar.x + self.bar.width / 2.0 + offset - width / 2.0,
            Anchor::Right => self.bar.x + self.bar.width + offset - width,
        }
    }

    fn offset_of(&self, anchor: Anchor, x: f32, width: f32) -> f32 {
        let units = match anchor {
            Anchor::Left => x - self.bar.x,
            Anchor::Centre => x + width / 2.0 - (self.bar.x + self.bar.width / 2.0),
            Anchor::Right => x + width - (self.bar.x + self.bar.width),
        };
        units / self.scale.max(f32::EPSILON)
    }

    /// The anchor nearest to an item's middle.
    fn nearest_anchor(&self, x: f32, width: f32) -> Anchor {
        let middle = x + width / 2.0;
        let points = [
            self.bar.x,
            self.bar.x + self.bar.width / 2.0,
            self.bar.x + self.bar.width,
        ];
        let mut best = (Anchor::Left, f32::MAX);
        for (anchor, point) in Anchor::ALL.into_iter().zip(points) {
            let distance = (middle - point).abs();
            if distance < best.1 {
                best = (anchor, distance);
            }
        }
        best.0
    }

    fn pos_of(&self, x: f32, width: f32) -> ItemPos {
        let anchor = self.nearest_anchor(x, width);
        ItemPos {
            anchor,
            offset: round2(self.offset_of(anchor, x, width)),
        }
    }

    /// Puts the positioned items where their positions say, and the rest where they stand,
    /// then keeps the items clear of one another and within the bar. Then moves them by the
    /// shift.
    pub(super) fn apply_free(&mut self) {
        let moving = self.shift.iter().any(|shift| *shift != 0.0);
        if self.positions.is_empty() && !moving {
            return;
        }
        let (ids, mut xs, ws, n) = self.free_items();
        for k in 0..n {
            if let Some(pos) = self.positions.get(ids[k]) {
                xs[k] = self.x_of(pos, ws[k]);
            }
        }
        let (left, right) = (self.bar.x, self.bar.x + self.bar.width);
        resolve(&mut xs[..n], &ws[..n], None, left, right, self.gap);
        for k in 0..n {
            let shift = self.shift[item_index(ids[k])] * self.scale;
            if let Some(rect) = self.item_mut(ids[k]) {
                rect.x = xs[k] + shift;
            }
        }
    }

    /// The positions after `item` is let go with its left edge at `x`: the item takes the
    /// place, snapped to the grid of `grid` design units when given (the pill to the middle
    /// of the bar when within two steps of it), the items it overlaps give way to the
    /// nearest free side, and all stay within the bar. Items that did not have to move keep
    /// their positions, or none. `None` when the item is not on the bar.
    pub fn drop_positions(
        &self,
        item: Target,
        x: f32,
        grid: Option<f32>,
    ) -> Option<ToolbarPositions> {
        let (ids, mut xs, ws, n) = self.free_items();
        let before = xs;
        let p = ids[..n].iter().position(|&id| id == item)?;
        let width = ws[p];
        let mut wanted = None;
        let mut desired = x;
        if let Some(step) = grid.filter(|step| *step > 0.0) {
            let middle = self.offset_of(Anchor::Centre, x, width);
            let pos = if item == Target::Player && middle.abs() <= MAGNET_STEPS * step {
                ItemPos {
                    anchor: Anchor::Centre,
                    offset: 0.0,
                }
            } else {
                let anchor = self.nearest_anchor(x, width);
                let offset = self.offset_of(anchor, x, width);
                ItemPos {
                    anchor,
                    offset: round2((offset / step).round() * step),
                }
            };
            desired = self.x_of(pos, width);
            wanted = Some(pos);
        }
        xs[p] = desired;
        let (left, right) = (self.bar.x, self.bar.x + self.bar.width);
        resolve(&mut xs[..n], &ws[..n], Some(p), left, right, self.gap);
        let mut out = self.positions;
        for k in 0..n {
            if k == p {
                let kept = wanted.filter(|_| (xs[p] - desired).abs() < 0.01);
                out.set(
                    item,
                    Some(kept.unwrap_or_else(|| self.pos_of(xs[k], ws[k]))),
                );
            } else if (xs[k] - before[k]).abs() > MOVED {
                out.set(ids[k], Some(self.pos_of(xs[k], ws[k])));
            }
        }
        Some(out)
    }

    /// The left edges of the items on the bar, in design units, and whether each is there:
    /// where [`ItemEase`] starts and ends its motions.
    pub fn item_places(&self) -> ([f32; ITEM_COUNT], [bool; ITEM_COUNT]) {
        let mut places = [0.0; ITEM_COUNT];
        let mut present = [false; ITEM_COUNT];
        let scale = self.scale.max(f32::EPSILON);
        for i in 0..ITEM_COUNT {
            if let Some(rect) = self.item(item_at(i)) {
                places[i] = (rect.x - self.shift[i] * self.scale) / scale;
                present[i] = true;
            }
        }
        (places, present)
    }

    /// The grid's tick positions across the bar: from its left edge, a step of `step`
    /// design units each. At most `limit` of them: wide bars with fine grids show every
    /// other step as often as needed.
    pub(super) fn grid_ticks(&self, step: f32, limit: usize) -> (f32, f32, usize) {
        let pitch = step.max(f32::EPSILON) * self.scale;
        let count = (self.bar.width / pitch).floor() as usize + 1;
        let skip = count.div_ceil(limit.max(1)).max(1);
        (self.bar.x, pitch * skip as f32, count.div_ceil(skip))
    }
}

/// The offsets of the items from where they are heading, easing out over
/// `player_resize_ms` on `ease_out_quint` (ADR-0235): the update side builds its layout with
/// them, so that hit testing follows the places the items are shown at. A change of the
/// positions, or a [`kick`](Self::kick) of an item let go, starts a motion from where the
/// items are shown; a change of the window's size does not.
#[derive(Clone, Copy, Debug)]
pub struct ItemEase {
    started: bool,
    key: ToolbarPositions,
    /// Where the items were heading at the last update, in design units.
    places: [f32; ITEM_COUNT],
    present: [bool; ITEM_COUNT],
    /// The offsets the running motion started with.
    from: [f32; ITEM_COUNT],
    since_ns: u64,
    kick: Option<(usize, f32)>,
}

impl Default for ItemEase {
    fn default() -> Self {
        ItemEase {
            started: false,
            key: ToolbarPositions::default(),
            places: [0.0; ITEM_COUNT],
            present: [false; ITEM_COUNT],
            from: [0.0; ITEM_COUNT],
            since_ns: 0,
            kick: None,
        }
    }
}

impl ItemEase {
    /// `item` was let go with its left edge at `x` pixels (of a layout of `scale`): it
    /// eases from there to its place, whether or not it moved.
    pub fn kick(&mut self, item: Target, x: f32, scale: f32) {
        self.kick = Some((item_index(item), x / scale.max(f32::EPSILON)));
    }

    fn duration(theme: &Theme) -> u64 {
        if theme.animations == Animations::Off || theme.player_resize_ms <= 0.0 {
            0
        } else {
            Theme::ns(theme.player_resize_ms)
        }
    }

    fn offsets(&self, now_ns: u64, duration: u64) -> [f32; ITEM_COUNT] {
        let left = 1.0 - ease_out_quint(progress(self.since_ns, now_ns, duration));
        self.from.map(|from| from * left)
    }

    /// The offsets, in design units, of the items shown at `now_ns` from the places of
    /// `target` (a layout without shift) built with `positions`.
    pub fn update(
        &mut self,
        positions: &ToolbarPositions,
        target: &ToolbarLayout,
        now_ns: u64,
        theme: &Theme,
    ) -> [f32; ITEM_COUNT] {
        let (places, present) = target.item_places();
        let duration = Self::duration(theme);
        if !self.started {
            self.started = true;
            self.key = *positions;
            self.kick = None;
        } else if *positions != self.key || self.kick.is_some() {
            let now = self.offsets(now_ns, duration);
            for i in 0..ITEM_COUNT {
                self.from[i] = if self.present[i] && present[i] {
                    self.places[i] + now[i] - places[i]
                } else {
                    0.0
                };
            }
            if let Some((i, x)) = self.kick.take()
                && present[i]
            {
                self.from[i] = x - places[i];
            }
            self.key = *positions;
            self.since_ns = now_ns;
        }
        self.places = places;
        self.present = present;
        self.offsets(now_ns, duration)
    }

    /// Whether anything is still on its way.
    pub fn moving(&self, now_ns: u64, theme: &Theme) -> bool {
        self.from.iter().any(|from| *from != 0.0)
            && progress(self.since_ns, now_ns, Self::duration(theme)) < 1.0
    }
}
