use slam_ui::toolbar::{EditorLayout, Slot, Target, ThrownPin, ToolbarOrder};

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
    moved: bool,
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

    pub(super) fn editor_layout(&self, now_ns: u64) -> Option<EditorLayout> {
        let panel = self.panel.as_ref().filter(|panel| panel.motion.is_open())?;
        let width = self.settings_layout.width();
        let shift = panel.motion.shift(now_ns, width);
        let layout = self.settings_layout.shifted(shift);
        let row = Self::toolbar_editor_row();
        let rect = panel.screen.interactive_strip(&layout, row)?;
        Some(EditorLayout::new(
            rect,
            layout.content(),
            self.size[1],
            &self.theme.settings(),
            &self.toolbar_order(),
            self.toolbar.pins().len(),
        ))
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
                    self.toolbar_drag = Some(drag);
                    return true;
                }
                InputKind::MouseButton {
                    button: MouseButton::Left,
                    down: false,
                } => {
                    self.toolbar_drag = None;
                    self.finish_toolbar_drag(drag, now_ns);
                    return true;
                }
                InputKind::Key {
                    scancode: KEY_ESCAPE,
                    down: true,
                } => {
                    self.toolbar_drag = None;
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
        let (surface, item) = if self.settings_open() {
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
                (Surface::Pins, Target::Pin(pin))
            } else if let Some(item) = editor.bar.drag_target(x, y) {
                (Surface::Preview, item)
            } else {
                return true;
            }
        } else if self.mods().contains(Mods::CTRL)
            && self.toolbar_wanted(now_ns)
            && self.intro.is_none()
        {
            let Some(item) = self.toolbar_input_layout().drag_target(x, y) else {
                return false;
            };
            self.close_popup();
            self.toolbar.close_player();
            (Surface::Bar, item)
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
            moved: false,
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
                (
                    layout.drop_anchor(x, y),
                    !layout.bar.contains(x, y),
                    layout.item(drag.item),
                )
            }
            Surface::Bar => return,
            Surface::Preview | Surface::Pins => {
                let Some(editor) = self.editor_layout(now_ns) else {
                    return;
                };
                let drop = match drag.surface {
                    Surface::Pins => editor
                        .pin_drop(x, y)
                        .or_else(|| editor.bar.drop_anchor(x, y)),
                    _ => editor
                        .bar
                        .drop_anchor(x, y)
                        .or_else(|| editor.pin_drop(x, y)),
                };
                let rect = match (drag.surface, drag.item) {
                    (Surface::Pins, Target::Pin(pin)) => editor.pin_rect(pin),
                    _ => editor.bar.item(drag.item),
                };
                (drop, !editor.contains(x, y), rect)
            }
        };
        if outside && let Some(row) = drag.row {
            if let Some(mut rect) = rect {
                let setting = Row::ALL[usize::from(row)];
                let variant = self
                    .live_settings()
                    .general
                    .pinned_icons
                    .get(setting.name())
                    .copied()
                    .unwrap_or(0) as usize;
                let choices = setting.pin_icons();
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
                    row,
                    icon: choices.get(variant).copied().unwrap_or(choices[0]),
                    widget: (drag.surface == Surface::Bar)
                        .then(|| self.rows.pin_widget(setting, self.live_settings()))
                        .flatten(),
                });
            }
            self.editing.get_or_insert_with(|| self.settings.clone());
            self.toggle_pin(usize::from(row), now_ns);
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

    pub(super) fn toolbar_design_frame(&self, frame: &mut ToolbarFrame) {
        frame.order = Some(self.toolbar_order());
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
                Surface::Bar => frame.drag = Some((drag.item, drag.start, self.cursor)),
                Surface::Preview => frame.editor_drag = Some((drag.item, self.cursor, false)),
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
