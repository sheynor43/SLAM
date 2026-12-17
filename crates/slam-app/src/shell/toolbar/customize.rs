use slam_ui::toolbar::{
    Anchor, EditorLayout, ItemPos, Slot, Target, ThrownPin, ToolbarOrder, ToolbarPositions,
};

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Surface {
    Bar,
    Preview,
    Pins,
}

#[derive(Clone, Copy, Debug)]
pub(in crate::shell) struct Drag {
    item: Target,
    surface: Surface,
    row: Option<u16>,
    start: [f32; 2],
    /// Where the item's left edge was at the press, pixels of the surface it is on.
    origin_x: f32,
    pub(super) moved: bool,
    /// The held left edge and whether it is over a surface that takes it, for which the
    /// parting was last resolved: it is resolved again only when this changes.
    pub(super) parted: Option<(f32, bool)>,
}

impl ShellState {
    pub(super) fn toolbar_order(&self) -> ToolbarOrder {
        let general = &self.live_settings().general;
        ToolbarOrder::new(
            general.toolbar_order.iter().filter_map(|name| {
                let item = match name.as_str() {
                    "settings" => Target::Settings,
                    "home" => Target::Home,
                    "player" => Target::Player,
                    "clock" => Target::Clock,
                    "notifications" => Target::Notifications,
                    "pins" => Target::PinMenu,
                    "split" => return Some(Slot::Split),
                    name => {
                        let name = name.strip_prefix("pin:")?;
                        let index = self
                            .toolbar
                            .pins()
                            .iter()
                            .position(|&i| Row::ALL[i as usize].name() == name)?;
                        Target::Pin(index)
                    }
                };
                Some(Slot::Item(item))
            }),
            self.toolbar.pins().len(),
        )
    }

    /// The target an item name of the settings stands for.
    fn toolbar_item(&self, name: &str) -> Option<Target> {
        Some(match name {
            "settings" => Target::Settings,
            "home" => Target::Home,
            "player" => Target::Player,
            "clock" => Target::Clock,
            "notifications" => Target::Notifications,
            "pins" => Target::PinMenu,
            name => {
                let name = name.strip_prefix("pin:")?;
                let index = self
                    .toolbar
                    .pins()
                    .iter()
                    .position(|&i| Row::ALL[i as usize].name() == name)?;
                Target::Pin(index)
            }
        })
    }

    /// The positions of the toolbar's items from the settings (ADR-0235). Does not allocate.
    pub(super) fn toolbar_positions(&self) -> ToolbarPositions {
        self.toolbar_parting
            .unwrap_or_else(|| self.toolbar_saved_positions())
    }

    /// The saved positions of the toolbar's items (ADR-0235). Does not allocate.
    pub(super) fn toolbar_saved_positions(&self) -> ToolbarPositions {
        let mut positions = ToolbarPositions::default();
        for (name, slot) in &self.live_settings().general.toolbar_layout {
            if let Some(item) = self.toolbar_item(name)
                && let Some(anchor) = Anchor::from_name(&slot.anchor)
            {
                positions.set(
                    item,
                    Some(ItemPos {
                        anchor,
                        offset: slot.offset as f32,
                    }),
                );
            }
        }
        positions
    }

    /// The grid's step in design units while the snap is on.
    pub(super) fn toolbar_grid(&self) -> Option<f32> {
        let general = &self.live_settings().general;
        general
            .toolbar_grid_snap
            .then_some(general.toolbar_grid_size as f32)
    }

    fn set_toolbar_positions(&mut self, positions: &ToolbarPositions) {
        let mut layout = std::collections::BTreeMap::new();
        for (item, pos) in positions.iter() {
            let name = match item {
                Target::Settings => "settings".to_owned(),
                Target::Home => "home".to_owned(),
                Target::Player => "player".to_owned(),
                Target::Clock => "clock".to_owned(),
                Target::Notifications => "notifications".to_owned(),
                Target::PinMenu => "pins".to_owned(),
                Target::Pin(pin) => match self.toolbar.pins().get(pin) {
                    Some(&row) => format!("pin:{}", Row::ALL[row as usize].name()),
                    None => continue,
                },
            };
            layout.insert(
                name,
                crate::settings::model::ToolbarSlot {
                    anchor: pos.anchor.name().to_owned(),
                    offset: f64::from(pos.offset),
                },
            );
        }
        let editing = self.editing.get_or_insert_with(|| self.settings.clone());
        editing.general.toolbar_layout = layout;
        if !self.settings_open() {
            self.popup_editing = true;
            self.close_popup();
        }
    }

    /// `item` was let go on the bar with its left edge at `x` (ADR-0235): it takes the place
    /// and eases to its final one, the overlapped items give way.
    pub(super) fn drop_toolbar_item(&mut self, item: Target, x: f32) {
        self.toolbar_parting = None;
        let target = self.toolbar_base_layout();
        self.toolbar_ease.kick(item, x, target.scale);
        if let Some(positions) = target.drop_positions(item, x, self.toolbar_grid())
            && positions != self.toolbar_saved_positions()
        {
            self.set_toolbar_positions(&positions);
        }
    }

    /// "Reset layout": every item back to where the arrangement puts it.
    pub(in crate::shell) fn reset_toolbar_layout(&mut self) {
        let editing = self.editing.get_or_insert_with(|| self.settings.clone());
        editing.general.toolbar_layout.clear();
    }

    fn set_toolbar_order(&mut self, order: ToolbarOrder) {
        let mut names = Vec::new();
        let mut pins = Vec::new();
        for slot in order.items() {
            let name = match *slot {
                Slot::Split => "split",
                Slot::Item(Target::Settings) => "settings",
                Slot::Item(Target::Home) => "home",
                Slot::Item(Target::Player) => "player",
                Slot::Item(Target::Clock) => "clock",
                Slot::Item(Target::Notifications) => "notifications",
                Slot::Item(Target::PinMenu) => "pins",
                Slot::Item(Target::Pin(pin)) => {
                    let Some(&row) = self.toolbar.pins().get(pin) else {
                        continue;
                    };
                    let name = Row::ALL[row as usize].name();
                    names.push(format!("pin:{name}"));
                    pins.push(name.to_owned());
                    continue;
                }
            };
            names.push(name.to_owned());
        }
        let editing = self.editing.get_or_insert_with(|| self.settings.clone());
        editing.general.pinned_settings = pins;
        editing.general.toolbar_order = names;
        if !self.settings_open() {
            self.popup_editing = true;
            self.close_popup();
        }
        self.refresh_pins();
    }

    pub(crate) fn toolbar_editor_row() -> usize {
        row_index(Row::ToolbarEditor)
    }

    pub(crate) fn editor_layout(&self, now_ns: u64) -> Option<EditorLayout> {
        self.editor_layout_at(now_ns, self.toolbar_positions())
    }

    /// The miniature with the items at `positions` of the toolbar.
    fn editor_layout_at(&self, now_ns: u64, positions: ToolbarPositions) -> Option<EditorLayout> {
        let panel = self.panel.as_ref().filter(|panel| panel.motion.is_open())?;
        let width = self.settings_layout.width();
        let shift = panel.motion.shift(now_ns, width);
        let layout = self.settings_layout.shifted(shift);
        let row = Self::toolbar_editor_row();
        let rect = panel.screen.interactive_strip(&layout, row)?;
        let editor = EditorLayout::new(
            rect,
            layout.content(),
            self.size[1],
            &self.theme.settings(),
            &self.toolbar_order(),
            self.toolbar.pins().len(),
        );
        let factor = editor.bar.bar.width / self.toolbar_base_layout().bar.width.max(1.0);
        Some(editor.with_positions(positions, factor))
    }

    /// Resolves the neighbours' parting for the held item (ADR-0235): when its left edge or
    /// the surface under the pointer changed. Fixed capacity, no allocation.
    fn part_toolbar(&mut self, drag: &mut Drag, now_ns: u64) {
        let [x, y] = self.cursor;
        let held = drag.origin_x + x - drag.start[0];
        let parting = match drag.surface {
            Surface::Bar if !self.settings_open() => {
                let layout = self.toolbar_input_layout();
                let removable = drag.row.is_some() || drag.item == Target::Player;
                let inside = layout.bar.contains(x, y) || !removable;
                if drag.parted == Some((held, inside)) {
                    return;
                }
                drag.parted = Some((held, inside));
                inside
                    .then(|| {
                        self.toolbar_base_layout().drop_positions(
                            drag.item,
                            held,
                            self.toolbar_grid(),
                        )
                    })
                    .flatten()
            }
            Surface::Preview => {
                let editor = self.editor_layout_at(now_ns, self.toolbar_saved_positions());
                let inside = editor
                    .as_ref()
                    .is_some_and(|e| e.contains(x, y) && e.pin_at(x, y).is_none());
                if drag.parted == Some((held, inside)) {
                    return;
                }
                drag.parted = Some((held, inside));
                editor
                    .filter(|_| inside)
                    .and_then(|e| e.drop_positions(drag.item, held, self.toolbar_grid()))
            }
            _ => None,
        };
        self.toolbar_parting = parting.filter(|p| *p != self.toolbar_saved_positions());
    }

    pub(in crate::shell) fn toolbar_customization_input(
        &mut self,
        kind: InputKind,
        now_ns: u64,
    ) -> bool {
        if let Some(mut drag) = self.toolbar_drag {
            match kind {
                InputKind::MouseMove { x, y } => {
                    self.cursor = [x * self.pixels_per_point, y * self.pixels_per_point];
                    let [x, y] = self.cursor;
                    let [start_x, start_y] = drag.start;
                    drag.moved |= (x - start_x).abs().max((y - start_y).abs()) >= 5.0;
                    if drag.moved {
                        self.part_toolbar(&mut drag, now_ns);
                    }
                    self.toolbar_drag = Some(drag);
                    return true;
                }
                InputKind::MouseButton {
                    button: MouseButton::Left,
                    down: false,
                } => {
                    self.toolbar_drag = None;
                    self.toolbar_parting = None;
                    self.finish_toolbar_drag(drag, now_ns);
                    return true;
                }
                InputKind::Key {
                    scancode: KEY_ESCAPE,
                    down: true,
                } => {
                    self.toolbar_drag = None;
                    self.toolbar_parting = None;
                    return true;
                }
                _ => {}
            }
        }
        if !matches!(
            kind,
            InputKind::MouseButton {
                button: MouseButton::Left,
                down: true
            }
        ) {
            return false;
        }
        let [x, y] = self.cursor;
        let (surface, item, origin_x) = if self.settings_open() {
            let Some(editor) = self.editor_layout(now_ns) else {
                return false;
            };
            if !editor.contains(x, y) {
                return false;
            }
            if let Some(variant) = editor.choices.iter().position(|rect| rect.contains(x, y)) {
                if let Some(row) = self.selected_toolbar_pin()
                    && let Some(editing) = &mut self.editing
                {
                    let name = Row::ALL[row as usize].name();
                    if variant == 0 {
                        editing.general.pinned_icons.remove(name);
                    } else {
                        editing
                            .general
                            .pinned_icons
                            .insert(name.to_owned(), variant as u8);
                    }
                }
                return true;
            }
            if let Some(pin) = editor.pin_at(x, y) {
                (
                    Surface::Pins,
                    Target::Pin(pin),
                    editor.pin_rect(pin).map_or(0.0, |rect| rect.x),
                )
            } else if let Some(item) = editor.bar.drag_target(x, y) {
                (
                    Surface::Preview,
                    item,
                    editor.bar.item(item).map_or(0.0, |rect| rect.x),
                )
            } else {
                return true;
            }
        } else if self.mods().contains(Mods::CTRL)
            && self.toolbar_wanted(now_ns)
            && self.intro.is_none()
        {
            let layout = self.toolbar_input_layout();
            let Some(item) = layout.drag_target(x, y) else {
                return false;
            };
            let origin_x = layout.item(item).map_or(0.0, |rect| rect.x);
            self.close_popup();
            self.toolbar.close_player();
            (Surface::Bar, item, origin_x)
        } else {
            return false;
        };
        let row = match item {
            Target::Pin(pin) => self.toolbar.pins().get(pin).copied(),
            _ => None,
        };
        self.toolbar_drag = Some(Drag {
            item,
            surface,
            row,
            start: self.cursor,
            origin_x,
            moved: false,
            parted: None,
        });
        true
    }

    fn finish_toolbar_drag(&mut self, drag: Drag, now_ns: u64) {
        if let Target::Pin(pin) = drag.item {
            if self.toolbar.pins().get(pin).copied() != drag.row {
                return;
            }
            if drag.surface != Surface::Bar {
                self.toolbar_selected_pin = drag.row;
            }
        }
        if !drag.moved {
            return;
        }

        let [x, y] = self.cursor;
        let (drop, outside, rect) = match drag.surface {
            Surface::Bar if !self.settings_open() && self.toolbar_wanted(now_ns) => {
                let layout = self.toolbar_input_layout();
                let removable = drag.row.is_some() || drag.item == Target::Player;
                match layout.item(drag.item) {
                    // Let go on the bar, or off it with nothing to throw away: the item
                    // takes its place and eases to it (ADR-0235).
                    Some(_) if layout.bar.contains(x, y) || !removable => {
                        let held = drag.origin_x + x - drag.start[0];
                        if layout.bar.contains(x, y) {
                            self.drop_toolbar_item(drag.item, held);
                        } else {
                            let scale = layout.scale;
                            self.toolbar_ease.kick(drag.item, held, scale);
                        }
                        return;
                    }
                    rect => (None, !layout.bar.contains(x, y), rect),
                }
            }
            Surface::Bar => return,
            Surface::Preview | Surface::Pins => {
                let Some(editor) = self.editor_layout(now_ns) else {
                    return;
                };
                // An item let go on the miniature is placed freely (ADR-0235), like on the
                // bar; only the pins' strip still orders.
                let on_pins = editor.pin_at(x, y).is_some();
                if drag.surface == Surface::Preview && editor.contains(x, y) && !on_pins {
                    let held = drag.origin_x + x - drag.start[0];
                    if let Some(positions) =
                        editor.drop_positions(drag.item, held, self.toolbar_grid())
                        && positions != self.toolbar_saved_positions()
                    {
                        self.set_toolbar_positions(&positions);
                    }
                    return;
                }
                let drop = match drag.surface {
                    Surface::Pins => editor
                        .pin_drop(x, y)
                        .or_else(|| editor.bar.drop_anchor(x, y)),
                    _ => editor.pin_drop(x, y),
                };
                let rect = match (drag.surface, drag.item) {
                    (Surface::Pins, Target::Pin(pin)) => editor.pin_rect(pin),
                    _ => editor.bar.item(drag.item),
                };
                (drop, !editor.contains(x, y), rect)
            }
        };
        if outside && (drag.row.is_some() || drag.item == Target::Player) {
            if let Some(mut rect) = rect {
                let (icon, widget) = match drag.row {
                    Some(row) => {
                        let setting = Row::ALL[usize::from(row)];
                        let variant = self
                            .live_settings()
                            .general
                            .pinned_icons
                            .get(setting.name())
                            .copied()
                            .unwrap_or(0) as usize;
                        let choices = setting.pin_icons();
                        (
                            choices.get(variant).copied().unwrap_or(choices[0]),
                            (drag.surface == Surface::Bar)
                                .then(|| self.rows.pin_widget(setting, self.live_settings()))
                                .flatten(),
                        )
                    }
                    // The player's plate flies off with a note (ADR-0233).
                    None => (slam_ui::settings_screen::icons::Icon::Note, None),
                };
                let dx = x - drag.start[0];
                let dy = y - drag.start[1];
                let distance = dx.hypot(dy).max(1.0);
                if drag.surface == Surface::Bar {
                    rect.x += dx;
                    rect.y += dy;
                } else {
                    rect.x = x - rect.width / 2.0;
                    rect.y = y - rect.height / 2.0;
                }
                self.toolbar_thrown = Some(ThrownPin {
                    rect,
                    direction: [dx / distance, dy / distance],
                    since_ns: now_ns,
                    row: drag.row.unwrap_or(0),
                    icon,
                    widget,
                });
            }
            self.editing.get_or_insert_with(|| self.settings.clone());
            match drag.row {
                Some(row) => self.toggle_pin(usize::from(row), now_ns),
                // Thrown off the bar, the player is off; settings bring it back.
                None => {
                    if let Some(editing) = &mut self.editing {
                        editing.general.toolbar_player = slam_ui::toolbar::ToolbarPlayer::Off;
                    }
                }
            }
            if !self.settings_open() {
                self.popup_editing = true;
                self.close_popup();
            }
            return;
        }
        if let Some((anchor, after)) = drop {
            let mut order = self.toolbar_order();
            if order.move_item(drag.item, anchor, after) {
                self.set_toolbar_order(order);
            }
        }
    }

    fn selected_toolbar_pin(&self) -> Option<u16> {
        let pins = self.toolbar.pins();
        self.toolbar_selected_pin
            .filter(|row| pins.contains(row))
            .or_else(|| pins.first().copied())
    }

    pub(super) fn toolbar_design_frame(&self, frame: &mut ToolbarFrame, now_ns: u64) {
        frame.order = Some(self.toolbar_order());
        frame.positions = self.toolbar_positions();
        frame.item_shift = self.toolbar_shift;
        frame.grid = self.toolbar_grid();
        if let Some(editor) = self.editor_layout(now_ns) {
            frame.editor_factor = editor.factor();
        }
        let general = &self.live_settings().general;
        for (i, &pin) in self.toolbar.pins().iter().enumerate() {
            let row = Row::ALL[usize::from(pin)];
            let variant = general.pinned_icons.get(row.name()).copied().unwrap_or(0) as usize;
            frame.pin_icons[i] = row.pin_icons().get(variant).copied();
        }
        if let Some(row) = self.selected_toolbar_pin() {
            let row = Row::ALL[usize::from(row)];
            frame.editor_pin = self
                .toolbar
                .pins()
                .iter()
                .position(|&i| Row::ALL[usize::from(i)] == row);
            frame.editor_choices = Some(row.pin_icons());
            frame.editor_variant = general.pinned_icons.get(row.name()).copied().unwrap_or(0);
        }
        if let Some(drag) = self.toolbar_drag.filter(|drag| drag.moved) {
            match drag.surface {
                Surface::Bar => {
                    // The item follows the pointer from where it was shown at the press.
                    let held = drag.origin_x + self.cursor[0] - drag.start[0];
                    if let Some(rect) = self.toolbar_layout().item(drag.item) {
                        frame.drag =
                            Some((drag.item, [rect.x, drag.start[1]], [held, self.cursor[1]]));
                    }
                }
                Surface::Preview => {
                    let held = drag.origin_x + self.cursor[0] - drag.start[0];
                    frame.editor_drag = Some((drag.item, [held, self.cursor[1]], false));
                }
                Surface::Pins => frame.editor_drag = Some((drag.item, self.cursor, true)),
            }
        }
    }
}

pub(super) fn row_index(row: Row) -> usize {
    Row::ALL
        .iter()
        .position(|entry| *entry == row)
        .expect("known setting row")
}
