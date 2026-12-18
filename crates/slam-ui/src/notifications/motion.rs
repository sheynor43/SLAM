//! Transient list motion. The immutable layout still owns all settled card rectangles.

use super::{NotificationAction, NotificationContent, NotificationGroup, ns, units};
use crate::anim::{Towards, ease_out_cubic, progress};
use crate::theme::{Animations, Theme};

/// History contains at most fifty records and two live tasks.
pub const MAX_MOTION_CARDS: usize = 52;

#[derive(Clone, Copy, Debug)]
pub struct CardVisual {
    pub dx: f32,
    pub dy: f32,
    pub alpha: f32,
    pub hover: f32,
    pub action_hover: f32,
    pub heading_dy: f32,
    pub heading_alpha: f32,
}

impl Default for CardVisual {
    fn default() -> Self {
        Self {
            dx: 0.0,
            dy: 0.0,
            alpha: 1.0,
            hover: 0.0,
            action_hover: 0.0,
            heading_dy: 0.0,
            heading_alpha: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Row {
    id: Option<u64>,
    y: Towards,
    heading_y: Towards,
    appearance: Towards,
    hover: Towards,
    return_x: Towards,
    action: Towards,
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    id: u64,
    click: NotificationAction,
    origin: [f32; 2],
    since: u64,
    offset: f32,
    moved: bool,
    swipe: bool,
    dismissible: bool,
}

#[derive(Clone, Copy, Debug)]
struct Removal {
    action: NotificationAction,
    from: f32,
    since: u64,
    stagger: usize,
}

impl Removal {
    fn matches(self, id: u64, group: NotificationGroup) -> bool {
        group != NotificationGroup::InProgress
            && match self.action {
                NotificationAction::Remove(target) => id == target,
                NotificationAction::ClearThrough(last) => id <= last,
                _ => false,
            }
    }

    fn delay(self, index: usize, theme: &Theme) -> f32 {
        if theme.animations == Animations::Full
            && matches!(self.action, NotificationAction::ClearThrough(_))
        {
            theme.player_queue_stagger_ms * index.min(self.stagger) as f32
        } else {
            0.0
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ListMotion {
    rows: [Row; MAX_MOTION_CARDS],
    prepared: bool,
    drag: Option<Drag>,
    pending: Option<Removal>,
}

impl Default for ListMotion {
    fn default() -> Self {
        Self {
            rows: [Row::default(); MAX_MOTION_CARDS],
            prepared: false,
            drag: None,
            pending: None,
        }
    }
}

fn duration(ms: f32, theme: &Theme) -> u64 {
    if theme.animations == Animations::Off {
        0
    } else {
        ns(ms)
    }
}

fn at(value: Towards, now: u64, ms: f32, theme: &Theme) -> f32 {
    value.at(now, duration(ms, theme), ease_out_cubic)
}

fn row_id(action: NotificationAction) -> Option<u64> {
    match action {
        NotificationAction::Open(id) | NotificationAction::Action(id) => Some(id),
        _ => None,
    }
}

impl ListMotion {
    pub(super) fn replace(
        &mut self,
        old: Option<&NotificationContent>,
        new: &NotificationContent,
        now: u64,
        theme: &Theme,
    ) {
        let old =
            old.filter(|old| self.prepared && old.panel == new.panel && old.scale == new.scale);
        let before = self.rows;
        self.rows = [Row::default(); MAX_MOTION_CARDS];
        for (row, item) in self.rows.iter_mut().zip(&new.items) {
            let id = item.item.id;
            let previous = old.and_then(|old| {
                old.items
                    .iter()
                    .position(|entry| entry.item.id == id)
                    .map(|i| (old, i))
            });
            if let Some((old, i)) = previous
                && let Some(previous) = before.get(i)
            {
                *row = *previous;
                let displacement = old.items[i].rect.y - item.rect.y;
                if displacement != 0.0 {
                    row.y = Towards::rest(
                        at(row.y, now, theme.player_part_ms, theme) + displacement,
                        now,
                    );
                    row.y.aim(
                        0.0,
                        now,
                        duration(theme.player_part_ms, theme),
                        ease_out_cubic,
                    );
                }
            } else {
                row.id = Some(id);
                row.appearance = Towards::rest(if old.is_some() { 0.0 } else { 1.0 }, now);
                row.appearance.aim(
                    1.0,
                    now,
                    duration(theme.player_queue_ms, theme),
                    ease_out_cubic,
                );
            }
            if let Some(heading) = item.heading {
                let previous_heading = old.and_then(|old| {
                    old.items.iter().enumerate().find_map(|(i, entry)| {
                        (entry.item.group == item.item.group)
                            .then_some(entry.heading)
                            .flatten()
                            .map(|rect| (i, rect))
                    })
                });
                if let Some((i, rect)) = previous_heading
                    && let Some(previous) = before.get(i)
                {
                    row.heading_y = Towards::rest(
                        at(previous.heading_y, now, theme.player_part_ms, theme) + rect.y
                            - heading.y,
                        now,
                    );
                    row.heading_y.aim(
                        0.0,
                        now,
                        duration(theme.player_part_ms, theme),
                        ease_out_cubic,
                    );
                } else {
                    row.heading_y = row.y;
                }
            }
        }
        self.prepared = true;
        if self
            .drag
            .is_some_and(|drag| !new.items.iter().any(|entry| entry.item.id == drag.id))
        {
            self.drag = None;
        }
    }

    pub(super) fn visuals(
        &self,
        content: &NotificationContent,
        now: u64,
        theme: &Theme,
    ) -> [CardVisual; MAX_MOTION_CARDS] {
        let mut visuals = [CardVisual::default(); MAX_MOTION_CARDS];
        for (i, ((visual, row), entry)) in visuals
            .iter_mut()
            .zip(&self.rows)
            .zip(&content.items)
            .enumerate()
        {
            if row.id == Some(entry.item.id) {
                let appearance = at(row.appearance, now, theme.player_queue_ms, theme);
                visual.alpha = appearance;
                visual.hover = at(row.hover, now, theme.player_hover_ms, theme);
                visual.action_hover = at(row.action, now, theme.player_hover_ms, theme);
                if theme.animations == Animations::Full {
                    visual.dy = at(row.y, now, theme.player_part_ms, theme);
                    visual.heading_dy = at(row.heading_y, now, theme.player_part_ms, theme);
                    visual.dx = (1.0 - appearance) * units(32.0) * content.scale;
                    visual.dx += at(row.return_x, now, theme.player_part_ms, theme);
                }
            }
            if let Some(drag) = self.drag.filter(|drag| drag.id == entry.item.id) {
                visual.dx += drag.offset;
            }
            if let Some(removal) = self
                .pending
                .filter(|removal| removal.matches(entry.item.id, entry.item.group))
            {
                let t = ease_out_cubic(progress(
                    removal.since.saturating_add(ns(removal.delay(i, theme))),
                    now,
                    duration(theme.player_remove_ms, theme),
                ));
                visual.alpha *= 1.0 - t;
                if entry.heading.is_some()
                    && content
                        .items
                        .iter()
                        .filter(|other| other.item.group == entry.item.group)
                        .all(|other| removal.matches(other.item.id, other.item.group))
                {
                    visual.heading_alpha = 1.0 - t;
                }
                if theme.animations == Animations::Full {
                    visual.dx += removal.from + (content.panel.width - removal.from) * t;
                } else {
                    visual.dx += removal.from;
                }
            }
        }
        visuals
    }

    pub(super) fn hover(&mut self, action: NotificationAction, now: u64, theme: &Theme) {
        let action = if self.drag.is_some_and(|drag| drag.moved) {
            NotificationAction::None
        } else {
            action
        };
        let id = row_id(action);
        for row in &mut self.rows {
            if row.id.is_none() {
                continue;
            }
            row.hover.aim(
                if row.id == id { 1.0 } else { 0.0 },
                now,
                duration(theme.player_hover_ms, theme),
                ease_out_cubic,
            );
            row.action.aim(
                if matches!(action, NotificationAction::Action(id) if row.id == Some(id)) {
                    1.0
                } else {
                    0.0
                },
                now,
                duration(theme.player_hover_ms, theme),
                ease_out_cubic,
            );
        }
    }

    pub(super) fn begin(
        &mut self,
        action: NotificationAction,
        point: [f32; 2],
        content: &NotificationContent,
        now: u64,
    ) -> NotificationAction {
        if action == NotificationAction::Close {
            return action;
        }
        if self.pending.is_some() {
            return NotificationAction::None;
        }
        if action == NotificationAction::ClearAll {
            if let Some(last) = content
                .items
                .iter()
                .filter(|entry| entry.item.group != NotificationGroup::InProgress)
                .map(|entry| entry.item.id)
                .max()
            {
                self.pending = Some(Removal {
                    action: NotificationAction::ClearThrough(last),
                    from: 0.0,
                    since: now,
                    stagger: content.items.len().saturating_sub(1).min(7),
                });
            }
        } else if let Some(id) = row_id(action)
            && let Some(entry) = content.items.iter().find(|entry| entry.item.id == id)
        {
            self.drag = Some(Drag {
                id,
                click: action,
                origin: point,
                since: now,
                offset: 0.0,
                moved: false,
                swipe: false,
                dismissible: entry.item.group != NotificationGroup::InProgress,
            });
        }
        NotificationAction::None
    }

    pub(super) fn move_drag(&mut self, point: [f32; 2], scale: f32) {
        let Some(drag) = &mut self.drag else {
            return;
        };
        let dx = point[0] - drag.origin[0];
        let dy = point[1] - drag.origin[1];
        let slop = units(8.0) * scale;
        if !drag.moved && dx.abs().max(dy.abs()) > slop {
            drag.moved = true;
            drag.swipe = drag.dismissible && dx > dy.abs();
        }
        if drag.swipe {
            drag.offset = dx.max(0.0);
        }
    }

    pub(super) fn release(
        &mut self,
        hit: NotificationAction,
        content: &NotificationContent,
        now: u64,
        theme: &Theme,
    ) -> NotificationAction {
        let Some(drag) = self.drag.take() else {
            return NotificationAction::None;
        };
        if !drag.moved {
            return if hit == drag.click {
                hit
            } else {
                NotificationAction::None
            };
        }
        let Some(entry) = content.items.iter().find(|entry| entry.item.id == drag.id) else {
            return NotificationAction::None;
        };
        let flick = now.saturating_sub(drag.since) <= 200_000_000
            && drag.offset >= units(48.0) * content.scale;
        if drag.swipe && (drag.offset >= entry.rect.width * 0.3 || flick) {
            self.pending = Some(Removal {
                action: NotificationAction::Remove(drag.id),
                from: drag.offset,
                since: now,
                stagger: 0,
            });
        } else if let Some(row) = self.rows.iter_mut().find(|row| row.id == Some(drag.id)) {
            row.return_x = Towards::rest(drag.offset, now);
            row.return_x.aim(
                0.0,
                now,
                duration(theme.player_part_ms, theme),
                ease_out_cubic,
            );
        }
        NotificationAction::None
    }

    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub(super) fn cancel_drag(&mut self) {
        self.drag = None;
    }

    pub(super) fn poll(&mut self, now: u64, theme: &Theme, force: bool) -> NotificationAction {
        let Some(removal) = self.pending else {
            return NotificationAction::None;
        };
        let wait = duration(
            theme.player_remove_ms + removal.delay(removal.stagger, theme),
            theme,
        );
        if force || now.saturating_sub(removal.since) >= wait {
            self.pending = None;
            removal.action
        } else {
            NotificationAction::None
        }
    }
}
