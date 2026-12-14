use super::{MAX_PINS, Target};

/// A movable item or the split between the two aligned sides of the toolbar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Slot {
    Item(Target),
    #[default]
    Split,
}

const LIMIT: usize = MAX_PINS + 7;

/// An ordered sequence of items with one split. Keeps hidden pins in their slots when the
/// toolbar is showing the combined menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ToolbarOrder {
    slots: [Slot; LIMIT],
    len: usize,
}

impl ToolbarOrder {
    pub fn new(saved: impl IntoIterator<Item = Slot>, pins: usize) -> Self {
        let pins = pins.min(MAX_PINS);
        let mut order = Self::default();
        for slot in saved
            .into_iter()
            .filter(|slot| !matches!(slot, Slot::Item(Target::Pin(index)) if *index >= pins))
        {
            order.add(slot, order.len);
        }
        let left = [Slot::Item(Target::Settings), Slot::Item(Target::Home)];
        for slot in left {
            order.add(slot, order.split());
        }
        order.add(Slot::Split, order.len);
        let menu = Slot::Item(Target::PinMenu);
        order.add(menu, order.split() + 1);
        let mut at = order
            .items()
            .iter()
            .rposition(|slot| matches!(slot, Slot::Item(Target::Pin(_) | Target::PinMenu)))
            .map_or(order.split() + 1, |i| i + 1);
        for pin in 0..pins {
            if order.add(Slot::Item(Target::Pin(pin)), at) {
                at += 1;
            }
        }
        for item in [Target::Player, Target::Clock, Target::Notifications] {
            order.add(Slot::Item(item), order.len);
        }
        order
    }

    fn add(&mut self, slot: Slot, at: usize) -> bool {
        if self.items().contains(&slot) || self.len == LIMIT {
            return false;
        }
        self.slots.copy_within(at..self.len, at + 1);
        self.slots[at] = slot;
        self.len += 1;
        true
    }

    pub fn items(&self) -> &[Slot] {
        &self.slots[..self.len]
    }

    fn split(&self) -> usize {
        self.items()
            .iter()
            .position(|slot| *slot == Slot::Split)
            .unwrap_or(self.len)
    }

    pub fn move_item(&mut self, item: Target, anchor: Slot, after: bool) -> bool {
        let slot = Slot::Item(item);
        let Some(from) = self.items().iter().position(|value| *value == slot) else {
            return false;
        };
        let Some(to) = self.items().iter().position(|value| *value == anchor) else {
            return false;
        };
        if from == to {
            return false;
        }
        let at = to + usize::from(after) - usize::from(from < to);
        if at == from {
            return false;
        }
        if from < at {
            self.slots[from..=at].rotate_left(1);
        } else {
            self.slots[at..=from].rotate_right(1);
        }
        true
    }
}
