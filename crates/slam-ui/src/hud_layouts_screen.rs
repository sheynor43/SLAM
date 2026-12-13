//! The "HUD layouts" screen (ADR-0195): the list of layouts and the actions on the
//! selected one (make active, duplicate, rename, export, delete by holding).
//!
//! The model ([`LayoutsScreen`]) knows nothing of the disk: the application feeds it the
//! rows and does what the returned [`LayoutsEvent`]s ask. The draw side is
//! [`LayoutsView`]. Neither the input nor [`LayoutsScreen::frame`] allocate (apart from the
//! name a rename hands over).

use std::sync::Arc;

use crate::menu::Rect;
use crate::settings_screen::SettingsInput;
use crate::skin_builder::NameBuf;
use crate::theme::Theme;

mod view;

pub use view::{LayoutsLabels, LayoutsView};

/// One layout in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutRow {
    /// The name as shown (a built-in's is localised by the application).
    pub name: String,
    /// A built-in layout can be made active and duplicated, nothing else.
    pub builtin: bool,
}

/// The buttons under the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Activate,
    Duplicate,
    Rename,
    /// Writes the layout to a `.slamhud` file (ADR-0197).
    Export,
    Delete,
    Back,
}

impl Button {
    pub const ALL: [Button; 6] = [
        Button::Activate,
        Button::Duplicate,
        Button::Rename,
        Button::Export,
        Button::Delete,
        Button::Back,
    ];
}

/// What the line over the buttons says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    /// A rename was refused: another layout has the name.
    NameTaken,
    /// A rename was refused: the name is empty.
    NameEmpty,
    /// The disk refused an action.
    Failed,
}

/// What the screen asks the application to do. Indices are into the rows last given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutsEvent {
    /// Make the layout the active one.
    Activate(usize),
    Duplicate(usize),
    /// The rename field was confirmed. It stays open until the application calls
    /// [`LayoutsScreen::set_rows`] (done) or [`LayoutsScreen::set_message`] (refused).
    Rename(usize, String),
    Export(usize),
    /// The delete button was held long enough.
    Delete(usize),
    Back,
}

/// What the pointer is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hover {
    None,
    Row(usize),
    Button(Button),
}

/// What the keyboard acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    List,
    Button(Button),
}

/// Where the screen's parts are in a window.
#[derive(Clone, Copy, Debug)]
pub struct LayoutsLayout {
    scale: f32,
    pub title: Rect,
    pub list: Rect,
    pub row_height: f32,
    /// The line of the message, or the rename field in its place.
    pub input: Rect,
    pub buttons: [Rect; 6],
}

impl LayoutsLayout {
    pub fn new(width: f32, height: f32, theme: &Theme) -> LayoutsLayout {
        let scale = theme.scale(height);
        let m = theme.widget_pad * scale * 3.0;
        let gap = theme.widget_pad * scale;
        let row = theme.widget_height * scale;
        let avail = (width - 2.0 * m).max(0.0);
        let title = Rect {
            x: m,
            y: m.max(theme.toolbar_extent() * scale + gap),
            width: avail,
            height: row,
        };
        let buttons_y = (height - m - row).max(title.y + row);
        let weights = [1.6, 1.4, 1.4, 1.2, 1.8, 1.0];
        let unit = ((avail - gap * 5.0) / weights.iter().sum::<f32>()).max(0.0);
        let mut x = m;
        let buttons = weights.map(|w| {
            let r = Rect {
                x,
                y: buttons_y,
                width: unit * w,
                height: row,
            };
            x += r.width + gap;
            r
        });
        let input = Rect {
            x: m,
            y: (buttons_y - gap - row).max(title.y + row),
            width: avail.min(unit * 6.8),
            height: row,
        };
        let top = title.y + title.height + gap;
        let list = Rect {
            x: m,
            y: top,
            width: avail,
            height: (input.y - gap - top).max(0.0),
        };
        LayoutsLayout {
            scale,
            title,
            list,
            row_height: row + gap * 0.5,
            input,
            buttons,
        }
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// How many rows fit in the list.
    pub fn visible_rows(&self) -> usize {
        if self.row_height <= 0.0 {
            return 0;
        }
        ((self.list.height / self.row_height) as usize).max(1)
    }

    /// The place of row `row` when the list is scrolled to `scroll`.
    pub fn row_rect(&self, row: usize, scroll: usize) -> Rect {
        Rect {
            y: self.list.y + self.row_height * (row as f32 - scroll as f32),
            height: self.row_height,
            ..self.list
        }
    }

    fn row_at(&self, scroll: usize, x: f32, y: f32) -> Option<usize> {
        if !self.list.contains(x, y) || self.row_height <= 0.0 {
            return None;
        }
        Some(((y - self.list.y) / self.row_height) as usize + scroll)
    }
}

/// The screen as the draw side sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutsFrame {
    pub rows: Arc<[LayoutRow]>,
    /// The row of the layout in use, when it is listed.
    pub active: Option<usize>,
    pub selected: usize,
    pub scroll: usize,
    pub hover: Hover,
    pub focus: Focus,
    pub enabled: [bool; 6],
    pub rename: Option<NameBuf>,
    pub message: Option<Message>,
    pub hold_since: Option<u64>,
    pub hold_ns: u64,
}

impl LayoutsFrame {
    /// How far the delete hold is at `now_ns`, 0 to 1.
    pub fn hold_progress(&self, now_ns: u64) -> f32 {
        match self.hold_since {
            Some(since) if self.hold_ns > 0 => {
                (now_ns.saturating_sub(since) as f64 / self.hold_ns as f64).min(1.0) as f32
            }
            Some(_) => 1.0,
            None => 0.0,
        }
    }
}

/// The screen on the update thread.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutsScreen {
    rows: Arc<[LayoutRow]>,
    active: Option<usize>,
    selected: usize,
    scroll: usize,
    hover: Hover,
    focus: Focus,
    pointer: [f32; 2],
    rename: Option<NameBuf>,
    message: Option<Message>,
    hold_since: Option<u64>,
    hold_ns: u64,
}

impl Default for LayoutsScreen {
    fn default() -> LayoutsScreen {
        LayoutsScreen::new()
    }
}

impl LayoutsScreen {
    pub fn new() -> LayoutsScreen {
        LayoutsScreen {
            rows: Arc::from(Vec::new()),
            active: None,
            selected: 0,
            scroll: 0,
            hover: Hover::None,
            focus: Focus::List,
            pointer: [0.0; 2],
            rename: None,
            message: None,
            hold_since: None,
            hold_ns: 1_000_000_000,
        }
    }

    // ---- State the application feeds in. ----

    /// The rows, the active one and the one to select. Closes the rename field and lets go
    /// of a delete hold.
    pub fn set_rows(&mut self, rows: Arc<[LayoutRow]>, active: Option<usize>, selected: usize) {
        self.rows = rows;
        self.active = active;
        self.selected = selected.min(self.rows.len().saturating_sub(1));
        self.scroll = self.scroll.min(self.selected);
        self.rename = None;
        self.hold_since = None;
        self.refocus();
    }

    /// Only the active row changed.
    pub fn set_active(&mut self, active: Option<usize>) {
        self.active = active;
        self.refocus();
    }

    pub fn set_message(&mut self, message: Option<Message>) {
        self.message = message;
    }

    /// How long the delete button must be held.
    pub fn set_hold_ns(&mut self, ns: u64) {
        self.hold_ns = ns;
    }

    // ---- Reading. ----

    pub fn rows(&self) -> &[LayoutRow] {
        &self.rows
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn active(&self) -> Option<usize> {
        self.active
    }

    pub fn is_renaming(&self) -> bool {
        self.rename.is_some()
    }

    pub fn message(&self) -> Option<Message> {
        self.message
    }

    pub fn focus(&self) -> Focus {
        self.focus
    }

    /// Whether `button` acts on the selected row.
    pub fn enabled(&self, button: Button) -> bool {
        let Some(row) = self.rows.get(self.selected) else {
            return button == Button::Back;
        };
        match button {
            Button::Activate => self.active != Some(self.selected),
            Button::Duplicate | Button::Export | Button::Back => true,
            Button::Rename | Button::Delete => !row.builtin,
        }
    }

    pub fn frame(&self) -> LayoutsFrame {
        LayoutsFrame {
            rows: Arc::clone(&self.rows),
            active: self.active,
            selected: self.selected,
            scroll: self.scroll,
            hover: self.hover,
            focus: self.focus,
            enabled: Button::ALL.map(|b| self.enabled(b)),
            rename: self.rename,
            message: self.message,
            hold_since: self.hold_since,
            hold_ns: self.hold_ns,
        }
    }

    // ---- Time. ----

    /// The completed delete hold. Call it every tick.
    pub fn poll(&mut self, now_ns: u64) -> Option<LayoutsEvent> {
        let since = self.hold_since?;
        if now_ns.saturating_sub(since) >= self.hold_ns {
            self.hold_since = None;
            if self.enabled(Button::Delete) {
                self.message = None;
                return Some(LayoutsEvent::Delete(self.selected));
            }
        }
        None
    }

    // ---- Input. ----

    /// One input at `now_ns`. `Clear` (the Delete key) is ignored: deleting is by the
    /// pointer only, as its release would not reach the screen.
    pub fn input(
        &mut self,
        input: SettingsInput,
        layout: &LayoutsLayout,
        now_ns: u64,
    ) -> Option<LayoutsEvent> {
        if self.rename.is_some() {
            return self.rename_input(input);
        }
        let event = match input {
            SettingsInput::PointerMove { x, y } => {
                self.pointer = [x, y];
                self.hover = self.hit(x, y, layout);
                if self.hold_since.is_some() && self.hover != Hover::Button(Button::Delete) {
                    self.hold_since = None;
                }
                None
            }
            SettingsInput::PointerPress { x, y } => {
                self.hover = self.hit(x, y, layout);
                self.press(self.hover, now_ns)
            }
            SettingsInput::PointerRelease => {
                self.hold_since = None;
                None
            }
            SettingsInput::Scroll { lines } => {
                let step = lines.round() as isize;
                let step = if step == 0 {
                    lines.signum() as isize
                } else {
                    step
                };
                let max = self.rows.len().saturating_sub(layout.visible_rows());
                self.scroll = self.scroll.saturating_add_signed(step).min(max);
                None
            }
            SettingsInput::Back => Some(LayoutsEvent::Back),
            SettingsInput::Up => {
                self.step(false, layout);
                None
            }
            SettingsInput::Down => {
                self.step(true, layout);
                None
            }
            SettingsInput::Left => {
                self.move_focus(false);
                None
            }
            SettingsInput::Right => {
                self.move_focus(true);
                None
            }
            SettingsInput::Activate => match self.focus {
                Focus::List => self.press_button(Button::Activate),
                Focus::Button(button) => self.press_button(button),
            },
            _ => None,
        };
        if event.is_some() {
            self.message = None;
        }
        event
    }

    fn rename_input(&mut self, input: SettingsInput) -> Option<LayoutsEvent> {
        let name = self.rename.as_mut()?;
        match input {
            SettingsInput::Type(c) => {
                name.push(c);
                self.message = None;
            }
            SettingsInput::Erase => {
                name.pop();
                self.message = None;
            }
            SettingsInput::EraseWord => {
                name.pop_word();
                self.message = None;
            }
            SettingsInput::Activate => {
                let typed = name.as_str().trim().to_owned();
                if typed.is_empty() {
                    self.message = Some(Message::NameEmpty);
                } else if self
                    .rows
                    .get(self.selected)
                    .is_some_and(|r| r.name == typed)
                {
                    // Unchanged: nothing to do.
                    self.rename = None;
                } else if self.name_taken(&typed) {
                    self.message = Some(Message::NameTaken);
                } else {
                    return Some(LayoutsEvent::Rename(self.selected, typed));
                }
            }
            SettingsInput::Back => {
                self.rename = None;
                self.message = None;
            }
            _ => {}
        }
        None
    }

    /// Whether a layout other than the selected one has `name` (ignoring case).
    fn name_taken(&self, name: &str) -> bool {
        let lower = name.to_lowercase();
        self.rows
            .iter()
            .enumerate()
            .any(|(i, r)| i != self.selected && r.name.to_lowercase() == lower)
    }

    fn hit(&self, x: f32, y: f32, layout: &LayoutsLayout) -> Hover {
        if let Some(button) = Button::ALL
            .into_iter()
            .zip(layout.buttons)
            .find(|(b, rect)| self.enabled(*b) && rect.contains(x, y))
            .map(|(b, _)| b)
        {
            return Hover::Button(button);
        }
        match layout.row_at(self.scroll, x, y) {
            Some(i) if i < self.rows.len() => Hover::Row(i),
            _ => Hover::None,
        }
    }

    fn press(&mut self, hover: Hover, now_ns: u64) -> Option<LayoutsEvent> {
        match hover {
            Hover::Row(i) => {
                self.selected = i;
                self.refocus();
                None
            }
            Hover::Button(Button::Delete) => {
                if self.hold_since.is_none() {
                    self.hold_since = Some(now_ns);
                }
                None
            }
            Hover::Button(button) => self.press_button(button),
            Hover::None => None,
        }
    }

    fn press_button(&mut self, button: Button) -> Option<LayoutsEvent> {
        if !self.enabled(button) {
            return None;
        }
        match button {
            Button::Activate => Some(LayoutsEvent::Activate(self.selected)),
            Button::Duplicate => Some(LayoutsEvent::Duplicate(self.selected)),
            Button::Export => Some(LayoutsEvent::Export(self.selected)),
            Button::Rename => {
                let name = self.rows.get(self.selected)?.name.as_str();
                self.rename = Some(NameBuf::from_text(name));
                self.message = None;
                None
            }
            // Held, not pressed.
            Button::Delete => None,
            Button::Back => Some(LayoutsEvent::Back),
        }
    }

    fn step(&mut self, forward: bool, layout: &LayoutsLayout) {
        let count = self.rows.len();
        if count == 0 {
            return;
        }
        self.selected = if forward {
            (self.selected + 1) % count
        } else {
            (self.selected + count - 1) % count
        };
        let visible = layout.visible_rows();
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + visible {
            self.scroll = self.selected + 1 - visible;
        }
        self.refocus();
    }

    /// The buttons the keyboard reaches: all but the delete, which is held.
    fn focusable(&self, button: Button) -> bool {
        button != Button::Delete && self.enabled(button)
    }

    fn move_focus(&mut self, forward: bool) {
        let order: [Focus; 6] = [
            Focus::List,
            Focus::Button(Button::Activate),
            Focus::Button(Button::Duplicate),
            Focus::Button(Button::Rename),
            Focus::Button(Button::Export),
            Focus::Button(Button::Back),
        ];
        let at = order.iter().position(|f| *f == self.focus).unwrap_or(0);
        for k in 1..order.len() {
            let i = if forward {
                (at + k) % order.len()
            } else {
                (at + order.len() - k) % order.len()
            };
            let ok = match order[i] {
                Focus::List => true,
                Focus::Button(b) => self.focusable(b),
            };
            if ok {
                self.focus = order[i];
                return;
            }
        }
    }

    /// Keeps the keyboard focus on something that can act.
    fn refocus(&mut self) {
        if let Focus::Button(b) = self.focus
            && !self.focusable(b)
        {
            self.focus = Focus::List;
        }
    }
}

#[cfg(test)]
mod tests;
