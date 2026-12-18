//! The filter row under the search line (ADR-0210): the sort and group modes, the collection
//! and the star range. They narrow and order the list together with the search (ADR-0099):
//! a difficulty is listed when it passes the query, the star range and the collection.

use std::sync::Arc;

use crate::menu::Rect;
use crate::widgets::dropdown::{Dropdown, DropdownAction, DropdownInput, DropdownLayout};

/// The top of the star range: a handle resting here puts no limit on the stars.
pub const STAR_MAX: f32 = 7.0;
/// The star range moves in steps of this many stars.
pub const STAR_STEP: f32 = 0.5;

/// How the sets are ordered, within a group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortMode {
    /// By artist, then title (the library's own order).
    #[default]
    Artist,
    Title,
    /// By the mapper's name.
    Mapper,
    /// By the lowest star rating among the listed difficulties; unrated sets last.
    Stars,
}

impl SortMode {
    pub const ALL: [SortMode; 4] = [
        SortMode::Artist,
        SortMode::Title,
        SortMode::Mapper,
        SortMode::Stars,
    ];

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            SortMode::Artist => "artist",
            SortMode::Title => "title",
            SortMode::Mapper => "mapper",
            SortMode::Stars => "stars",
        }
    }

    pub fn from_name(name: &str) -> Option<SortMode> {
        SortMode::ALL.into_iter().find(|m| m.name() == name)
    }
}

/// How the sets are grouped: the groups come first in the order, the sort mode orders the
/// sets inside each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GroupMode {
    #[default]
    None,
    /// By the artist's first letter: digits, A to Z, then everything else.
    Artist,
    /// By the whole stars of the lowest listed difficulty; unrated sets last.
    Stars,
}

impl GroupMode {
    pub const ALL: [GroupMode; 3] = [GroupMode::None, GroupMode::Artist, GroupMode::Stars];

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            GroupMode::None => "none",
            GroupMode::Artist => "artist",
            GroupMode::Stars => "stars",
        }
    }

    pub fn from_name(name: &str) -> Option<GroupMode> {
        GroupMode::ALL.into_iter().find(|m| m.name() == name)
    }
}

/// A collection: its name and the keys ([`super::DifficultyRow::key`]) of the listed
/// difficulties it holds, ascending. Made off the update thread.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CollectionSet {
    pub name: Arc<str>,
    pub keys: Vec<u64>,
}

/// What the player chose, as the settings keep it.
#[derive(Clone, Debug, PartialEq)]
pub struct FilterChoice {
    pub sort: SortMode,
    pub group: GroupMode,
    /// The collection's name; empty for all beatmaps.
    pub collection: String,
    pub star_min: f32,
    pub star_max: f32,
}

impl Default for FilterChoice {
    fn default() -> FilterChoice {
        FilterChoice {
            sort: SortMode::default(),
            group: GroupMode::default(),
            collection: String::new(),
            star_min: 0.0,
            star_max: STAR_MAX,
        }
    }
}

impl FilterChoice {
    /// The range in steps, `min` below `max`, within `0..=STAR_MAX`.
    pub fn clamped(mut self) -> FilterChoice {
        let snap = |v: f32| {
            let v = if v.is_nan() { 0.0 } else { v };
            ((v / STAR_STEP).round() * STAR_STEP).clamp(0.0, STAR_MAX)
        };
        self.star_min = snap(self.star_min);
        self.star_max = snap(self.star_max).max(self.star_min);
        self
    }
}

/// The rules [`super::SongFilter::apply_with`] narrows and orders by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FilterRules<'a> {
    pub sort: SortMode,
    pub group: GroupMode,
    pub star_min: f32,
    pub star_max: f32,
    /// The keys of the chosen collection's difficulties, ascending; `None` for all.
    pub collection: Option<&'a [u64]>,
}

impl Default for FilterRules<'_> {
    fn default() -> Self {
        FilterRules {
            sort: SortMode::Artist,
            group: GroupMode::None,
            star_min: 0.0,
            star_max: STAR_MAX,
            collection: None,
        }
    }
}

impl FilterRules<'_> {
    /// Whether the star range excludes anything.
    pub fn stars_active(&self) -> bool {
        self.star_min > 0.0 || self.star_max < STAR_MAX
    }

    /// Whether the rules hide difficulties (a blank search then no longer lists every set).
    pub fn narrows(&self) -> bool {
        self.stars_active() || self.collection.is_some()
    }

    /// Whether a difficulty with `stars` and `key` passes the star range and the collection.
    /// A difficulty not rated yet fails a range that is narrowed.
    pub fn passes(&self, stars: Option<f32>, key: u64) -> bool {
        let stars_ok = !self.stars_active()
            || stars.is_some_and(|s| {
                s >= self.star_min - 1e-4
                    && (self.star_max >= STAR_MAX || s <= self.star_max + 1e-4)
            });
        stars_ok
            && self
                .collection
                .is_none_or(|keys| key != 0 && keys.binary_search(&key).is_ok())
    }
}

/// The three dropdowns of the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Sort,
    Group,
    Collection,
}

/// A handle of the star range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Min,
    Max,
}

/// Where the row's parts are.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FilterLayout {
    pub sort: Rect,
    pub group: Rect,
    pub collection: Rect,
    /// The star range's box.
    pub stars: Rect,
    /// The range's track: handles stay within it (their centres within a radius of its
    /// ends).
    pub track: Rect,
    /// The handle's radius, pixels.
    pub handle_radius: f32,
    /// The room the star range's texts take left and right of the track.
    pub label_width: f32,
    pub scale: f32,
    /// The window's height: open lists stay above it.
    pub window_height: f32,
}

impl FilterLayout {
    /// The row of height `height` at `row`, split by the shares of `row.width`; `gap` pixels
    /// between the boxes.
    pub fn new(
        row: Rect,
        gap: f32,
        shares: [f32; 3],
        handle_radius: f32,
        label_width: f32,
        scale: f32,
        window_height: f32,
    ) -> FilterLayout {
        let usable = (row.width - 3.0 * gap).max(0.0);
        let mut x = row.x;
        let mut next = |width: f32| {
            let rect = Rect {
                x,
                y: row.y,
                width,
                height: row.height,
            };
            x += width + gap;
            rect
        };
        let sort = next(usable * shares[0]);
        let group = next(usable * shares[1]);
        let collection = next(usable * shares[2]);
        let used = 3.0 * gap + usable * (shares[0] + shares[1] + shares[2]);
        let stars = next((row.width - used).max(0.0));
        let track = Rect {
            x: stars.x + label_width + gap,
            y: stars.y + stars.height / 2.0 - handle_radius,
            width: (stars.width - 2.0 * (label_width + gap)).max(0.0),
            height: 2.0 * handle_radius,
        };
        FilterLayout {
            sort,
            group,
            collection,
            stars,
            track,
            handle_radius,
            label_width,
            scale,
            window_height,
        }
    }

    pub fn menu_box(&self, menu: Menu) -> Rect {
        match menu {
            Menu::Sort => self.sort,
            Menu::Group => self.group,
            Menu::Collection => self.collection,
        }
    }

    /// Where `menu`'s list is when it holds `count` options, `scroll` of them scrolled off.
    pub fn dropdown(&self, menu: Menu, count: usize, scroll: usize) -> DropdownLayout {
        let bounds = self.menu_box(menu);
        let wide = Rect {
            width: bounds.width.max(self.scale * 220.0),
            ..bounds
        };
        DropdownLayout::new(wide, count, self.scale)
            .capped(self.scale * 8.0 * bounds.height)
            .below(self.window_height)
            .scrolled(scroll)
    }

    /// The x of the handle at `value` stars.
    pub fn handle_x(&self, value: f32) -> f32 {
        let span = (self.track.width - 2.0 * self.handle_radius).max(0.0);
        self.track.x + self.handle_radius + span * (value / STAR_MAX).clamp(0.0, 1.0)
    }

    /// The stars at x, in steps.
    pub fn value_at(&self, x: f32) -> f32 {
        let span = (self.track.width - 2.0 * self.handle_radius).max(1.0);
        let t = ((x - self.track.x - self.handle_radius) / span).clamp(0.0, 1.0);
        ((t * STAR_MAX / STAR_STEP).round() * STAR_STEP).clamp(0.0, STAR_MAX)
    }

    /// The handle under the point: the nearer when both are, the max one when they overlap
    /// at the top.
    pub fn handle_at(&self, x: f32, y: f32, min: f32, max: f32) -> Option<Handle> {
        let reach = self.handle_radius * 1.6;
        if (y - (self.track.y + self.track.height / 2.0)).abs() > reach.max(self.stars.height / 2.0)
            || x < self.track.x - reach
            || x > self.track.x + self.track.width + reach
        {
            return None;
        }
        let (dmin, dmax) = (
            (x - self.handle_x(min)).abs(),
            (x - self.handle_x(max)).abs(),
        );
        if dmin.min(dmax) > reach {
            // On the track away from both handles: the nearer one jumps there.
            let nearer = if dmin < dmax {
                Handle::Min
            } else {
                Handle::Max
            };
            return self.stars.contains(x, y).then_some(nearer);
        }
        Some(if dmin < dmax {
            Handle::Min
        } else {
            Handle::Max
        })
    }
}

/// The row's state on the update thread.
#[derive(Clone, Debug)]
pub struct FilterBar {
    pub(super) sort: SortMode,
    pub(super) group: GroupMode,
    /// The collection the player chose, by name; kept while the library has no such
    /// collection (its file is gone for now).
    wanted: Option<Arc<str>>,
    pub(super) collections: Arc<[CollectionSet]>,
    /// Index into `collections` of the one in force.
    pub(super) collection: Option<usize>,
    pub(super) star_min: f32,
    pub(super) star_max: f32,
    pub(super) open: Option<(Menu, Dropdown)>,
    pub(super) dragging: Option<Handle>,
    pub(super) hover: Option<Part>,
}

/// A part of the row under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Menu(Menu),
    Stars,
}

impl Default for FilterBar {
    fn default() -> FilterBar {
        FilterBar {
            sort: SortMode::default(),
            group: GroupMode::default(),
            wanted: None,
            collections: Arc::default(),
            collection: None,
            star_min: 0.0,
            star_max: STAR_MAX,
            open: None,
            dragging: None,
            hover: None,
        }
    }
}

/// What the draw side needs of the row.
#[derive(Clone, Debug)]
pub struct FilterSnapshot {
    pub sort: SortMode,
    pub group: GroupMode,
    /// The collections to list after "all beatmaps", and the chosen option (0 for all).
    pub collections: Arc<[CollectionSet]>,
    pub collection: usize,
    pub star_min: f32,
    pub star_max: f32,
    /// The open list: its menu, first option shown and highlighted option.
    pub open: Option<(Menu, usize, usize)>,
    pub hover: Option<Part>,
    pub dragging: Option<Handle>,
    /// The number of sets listed, for the count beside the search line.
    pub count: usize,
}

impl FilterBar {
    /// Applies what the settings hold. `collection` is the name, empty for all.
    pub fn choose(&mut self, choice: &FilterChoice) {
        let choice = choice.clone().clamped();
        self.sort = choice.sort;
        self.group = choice.group;
        self.star_min = choice.star_min;
        self.star_max = choice.star_max;
        self.wanted = (!choice.collection.is_empty()).then(|| Arc::from(choice.collection));
        self.resolve();
        self.open = None;
    }

    /// What the player chose now.
    pub fn choice(&self) -> FilterChoice {
        FilterChoice {
            sort: self.sort,
            group: self.group,
            collection: self.wanted.as_deref().unwrap_or_default().to_owned(),
            star_min: self.star_min,
            star_max: self.star_max,
        }
    }

    /// Gives the row the library's collections; the chosen one is found again by its name.
    pub fn set_collections(&mut self, collections: Arc<[CollectionSet]>) {
        self.collections = collections;
        self.resolve();
        if let Some((Menu::Collection, _)) = self.open {
            self.open = None;
        }
    }

    fn resolve(&mut self) {
        self.collection = self
            .wanted
            .as_deref()
            .and_then(|name| self.collections.iter().position(|c| &*c.name == name));
    }

    /// The rules in force.
    pub fn rules(&self) -> FilterRules<'_> {
        FilterRules {
            sort: self.sort,
            group: self.group,
            star_min: self.star_min,
            star_max: self.star_max,
            collection: self
                .collection
                .and_then(|i| self.collections.get(i))
                .map(|c| c.keys.as_slice()),
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging.is_some()
    }

    pub fn collections(&self) -> &Arc<[CollectionSet]> {
        &self.collections
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    pub fn snapshot(&self) -> FilterSnapshot {
        FilterSnapshot {
            sort: self.sort,
            group: self.group,
            collections: Arc::clone(&self.collections),
            collection: self.collection.map_or(0, |i| i + 1),
            star_min: self.star_min,
            star_max: self.star_max,
            open: self
                .open
                .map(|(menu, state)| (menu, state.scroll(), state.highlight())),
            hover: self.hover,
            dragging: self.dragging,
            count: 0,
        }
    }

    /// Options of `menu` and the chosen one.
    fn options(&self, menu: Menu) -> (usize, usize) {
        match menu {
            Menu::Sort => (
                SortMode::ALL.len(),
                SortMode::ALL
                    .iter()
                    .position(|m| *m == self.sort)
                    .unwrap_or(0),
            ),
            Menu::Group => (
                GroupMode::ALL.len(),
                GroupMode::ALL
                    .iter()
                    .position(|m| *m == self.group)
                    .unwrap_or(0),
            ),
            Menu::Collection => (
                self.collections.len() + 1,
                self.collection.map_or(0, |i| i + 1),
            ),
        }
    }

    /// Applies a chosen option of `menu`; whether the rules changed.
    fn choose_option(&mut self, menu: Menu, index: usize) -> bool {
        match menu {
            Menu::Sort => {
                let new = SortMode::ALL.get(index).copied().unwrap_or(self.sort);
                std::mem::replace(&mut self.sort, new) != new
            }
            Menu::Group => {
                let new = GroupMode::ALL.get(index).copied().unwrap_or(self.group);
                std::mem::replace(&mut self.group, new) != new
            }
            Menu::Collection => {
                let new = index.checked_sub(1).filter(|i| *i < self.collections.len());
                let name = new.map(|i| Arc::clone(&self.collections[i].name));
                let changed = new != self.collection || self.wanted != name;
                self.collection = new;
                self.wanted = name;
                changed
            }
        }
    }

    fn hit(&self, layout: &FilterLayout, x: f32, y: f32) -> Option<Part> {
        [Menu::Sort, Menu::Group, Menu::Collection]
            .into_iter()
            .find(|m| layout.menu_box(*m).contains(x, y))
            .map(Part::Menu)
            .or_else(|| layout.stars.contains(x, y).then_some(Part::Stars))
    }

    /// Whether the point is over the row or its open list: the list under it takes no input.
    pub fn covers(&self, layout: &FilterLayout, x: f32, y: f32) -> bool {
        if let Some((menu, state)) = self.open {
            let list = layout.dropdown(menu, state.count(), state.scroll()).list();
            if list.contains(x, y) {
                return true;
            }
        }
        self.hit(layout, x, y).is_some()
    }

    /// Pointer input. Returns `Some(changed)` when the row took it: `changed` when the rules
    /// changed. `None` when the input is not the row's.
    pub fn pointer(&mut self, input: BarPointer, layout: &FilterLayout) -> Option<bool> {
        match input {
            BarPointer::Move { x, y } => {
                self.hover = self.hit(layout, x, y);
                if let Some(handle) = self.dragging {
                    return Some(self.drag(handle, layout.value_at(x)));
                }
                if let Some((menu, state)) = &mut self.open {
                    let dl = layout.dropdown(*menu, state.count(), state.scroll());
                    state.input(DropdownInput::PointerMove { x, y }, &dl);
                }
                None
            }
            BarPointer::Press { x, y } => {
                if let Some((menu, mut state)) = self.open {
                    let dl = layout.dropdown(menu, state.count(), state.scroll());
                    let outcome = state.input(DropdownInput::PointerPress { x, y }, &dl);
                    let on_list = dl.list().contains(x, y);
                    let on_box = layout.menu_box(menu).contains(x, y);
                    let mut changed = false;
                    if let Some(DropdownAction::Selected(index)) = outcome {
                        changed = self.choose_option(menu, index);
                    }
                    // The press outside the list closes it; the one on its own box toggles.
                    self.open = None;
                    if !on_list && !on_box {
                        // A press on another box opens that one.
                        if let Some(Part::Menu(other)) = self.hit(layout, x, y) {
                            self.open_menu(other, layout);
                        }
                    }
                    return Some(changed);
                }
                match self.hit(layout, x, y)? {
                    Part::Menu(menu) => {
                        self.open_menu(menu, layout);
                        Some(false)
                    }
                    Part::Stars => {
                        let handle = layout.handle_at(x, y, self.star_min, self.star_max)?;
                        self.dragging = Some(handle);
                        Some(self.drag(handle, layout.value_at(x)))
                    }
                }
            }
            BarPointer::Release => self.dragging.take().map(|_| false),
            BarPointer::Scroll { lines } => {
                let (menu, mut state) = self.open?;
                let dl = layout.dropdown(menu, state.count(), state.scroll());
                state.input(DropdownInput::Scroll { lines }, &dl);
                self.open = Some((menu, state));
                Some(false)
            }
        }
    }

    fn open_menu(&mut self, menu: Menu, layout: &FilterLayout) {
        let (count, selected) = self.options(menu);
        let mut state = Dropdown::new(count, selected);
        let dl = layout.dropdown(menu, count, 0);
        state.input(DropdownInput::Activate, &dl);
        self.open = Some((menu, state));
    }

    /// Moves `handle` to `value` stars, the handles never crossing; whether it moved.
    fn drag(&mut self, handle: Handle, value: f32) -> bool {
        let before = (self.star_min, self.star_max);
        match handle {
            Handle::Min => self.star_min = value.min(self.star_max),
            Handle::Max => self.star_max = value.max(self.star_min),
        }
        before != (self.star_min, self.star_max)
    }

    /// Escape: closes an open list; whether there was one.
    pub fn back(&mut self) -> bool {
        self.dragging = None;
        self.open.take().is_some()
    }

    /// Keyboard input for an open list (Up, Down, Activate); `Some(changed)` when it took it.
    pub fn key(&mut self, input: DropdownInput, layout: &FilterLayout) -> Option<bool> {
        let (menu, mut state) = self.open?;
        let dl = layout.dropdown(menu, state.count(), state.scroll());
        let outcome = state.input(input, &dl);
        self.open = state.is_open().then_some((menu, state));
        let changed = match outcome {
            Some(DropdownAction::Selected(index)) => self.choose_option(menu, index),
            None => false,
        };
        Some(changed)
    }
}

/// The pointer input of the row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BarPointer {
    Move { x: f32, y: f32 },
    Press { x: f32, y: f32 },
    Release,
    Scroll { lines: f32 },
}
