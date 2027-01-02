//! The pointer and the keys.

use serde_json::Value;

use super::catalogue::{Control, settings_of};
use super::document::Axis;
use super::menus::{self, Command, Dialog, Menu, MenuKind, Way};
use super::{
    EditorEvent, EditorInput, EditorKey, EditorLayout, EditorScreen, Field, FieldId, Gesture, Held,
    Id, Num, Picked, PointerButton, Source, colour_text,
};
use crate::hud_screen::{Press, Scroll};
use crate::menu::Rect;
use crate::theme::Theme;
use crate::widgets::EditKey;

/// How far the pointer goes before a press becomes a drag, and how near a line draws a
/// dragged selection, mockup pixels.
const DRAG_START: f32 = 6.0;
const SNAP: f32 = 8.0;
/// How near a box counts as on it.
const SLACK: f32 = 3.0;
/// One wheel line of a panel, mockup pixels.
const LINE: f32 = 48.0;

impl EditorScreen {
    /// The event left from an earlier call, and the canvas's size. Call it every tick.
    pub fn poll(&mut self, layout: &EditorLayout, _now_ns: u64) -> Option<EditorEvent> {
        self.sync(layout);
        self.settle();
        let event = self.pending.take();
        self.sending(event)
    }

    fn sync(&mut self, layout: &EditorLayout) {
        if self.default_text != layout.default_text {
            self.default_text.clone_from(&layout.default_text);
        }
        let settled = layout.canvas_settled();
        let canvas = super::Canvas {
            width: settled.width,
            height: settled.height,
            ..self.state.doc.canvas()
        };
        if settled.width > 0.0 && settled.height > 0.0 && canvas != self.state.doc.canvas() {
            self.state.doc.set_canvas(canvas);
            self.dirty = true;
        }
    }

    /// One input at `now_ns`.
    pub fn input(
        &mut self,
        input: EditorInput,
        layout: &EditorLayout,
        now_ns: u64,
    ) -> Option<EditorEvent> {
        self.sync(layout);
        let event = match input {
            EditorInput::Modifiers { shift, ctrl, alt } => {
                (self.shift, self.ctrl, self.alt) = (shift, ctrl, alt);
                None
            }
            EditorInput::Move { x, y } => {
                self.pointer = [x, y];
                self.moved(layout, now_ns)
            }
            EditorInput::Press { x, y, button } => {
                self.pointer = [x, y];
                self.pressed_down(button, layout, now_ns)
            }
            EditorInput::Release { button } => {
                self.released(button, now_ns);
                None
            }
            EditorInput::Scroll { lines } => {
                self.scroll(lines, layout, now_ns);
                None
            }
            EditorInput::Key(key) => self.key(key, &layout.theme, now_ns),
            EditorInput::Type(c) => {
                self.typed(|field| {
                    if !c.is_control() {
                        let mut sel = field.sel;
                        let mut utf8 = [0; 4];
                        sel.insert(field, c.encode_utf8(&mut utf8));
                        field.sel = sel;
                    }
                });
                None
            }
            EditorInput::Edit(key) => {
                self.typed(|field| {
                    let mut sel = field.sel;
                    key.apply(&mut sel, field);
                    field.sel = sel;
                });
                None
            }
            EditorInput::Erase | EditorInput::EraseWord => {
                let word = input == EditorInput::EraseWord;
                self.typed(|field| {
                    let mut sel = field.sel;
                    sel.erase(field, true, word);
                    field.sel = sel;
                });
                None
            }
        };
        self.settle();
        let event = event.or_else(|| self.pending.take());
        self.sending(event)
    }

    fn typed(&mut self, change: impl FnOnce(&mut Field)) {
        let Some(field) = &mut self.state.field else {
            return;
        };
        change(field);
        if field.id == FieldId::Search {
            self.state.search.clone_from(&field.text);
        }
        self.state.problem = None;
        self.dirty = true;
    }

    // ---- Text fields. ----

    pub(super) fn focus(&mut self, id: FieldId) {
        if self.state.field.as_ref().is_some_and(|f| f.id == id) {
            return;
        }
        self.commit_field();
        let doc = &self.state.doc;
        let first = doc.selected().first().map(|&i| &doc.elements()[i]);
        let text = match id {
            FieldId::Search => self.state.search.clone(),
            FieldId::Number(num) => first
                .map(|e| number_text(super::layout::number_of(num, e)))
                .unwrap_or_default(),
            FieldId::Setting(at) => first
                .and_then(|e| {
                    let setting = settings_of(e).get(usize::from(at))?;
                    let default = match setting.control {
                        Control::Text(text) => text.unwrap_or(&self.default_text),
                        Control::Colour(default) => default.unwrap_or("#FFFFFF"),
                        _ => "",
                    };
                    let value = e.properties.get(setting.key).and_then(Value::as_str);
                    Some(value.unwrap_or(default).to_owned())
                })
                .unwrap_or_default(),
            FieldId::NewLayout | FieldId::NewSkin => self.state.title.clone(),
        };
        self.state.field = Some(Field::new(id, text));
        self.dirty = true;
    }

    /// Takes what the focused field holds and leaves it.
    pub(super) fn commit_field(&mut self) {
        let Some(field) = self.state.field.take() else {
            return;
        };
        self.dirty = true;
        match field.id {
            FieldId::Search | FieldId::NewLayout | FieldId::NewSkin => {}
            FieldId::Number(num) => {
                let typed: Option<f64> = field.text.trim().replace(',', ".").parse().ok();
                let unchanged = {
                    let doc = &self.state.doc;
                    doc.selected().first().is_some_and(|&i| {
                        number_text(super::layout::number_of(num, &doc.elements()[i])) == field.text
                    })
                };
                if let Some(value) = typed.filter(|v| v.is_finite() && !unchanged) {
                    self.set_number(num, value);
                }
            }
            FieldId::Setting(at) => {
                let Some(setting) = self.setting(at) else {
                    return;
                };
                let has = self.state.doc.selected().first().is_some_and(|&i| {
                    let element = &self.state.doc.elements()[i];
                    element.properties.contains_key(setting.key)
                });
                // Left as it was, the element keeps its own colours.
                if matches!(setting.control, Control::Colour(None))
                    && !has
                    && field.text == "#FFFFFF"
                {
                    return;
                }
                let value = match setting.control {
                    Control::Colour(_) => colour_text(&field.text),
                    _ => Some(Value::from(field.text.as_str())),
                };
                if let Some(value) = value {
                    self.set_setting(setting.key, setting.control, Some(value));
                }
            }
        }
    }

    pub(super) fn setting(&self, at: u8) -> Option<super::catalogue::Setting> {
        let doc = &self.state.doc;
        let &first = doc.selected().first()?;
        settings_of(&doc.elements()[first])
            .get(usize::from(at))
            .copied()
    }

    /// Writes a setting; a value equal to the default of an element without the property
    /// is not written.
    pub(super) fn set_setting(
        &mut self,
        key: &'static str,
        control: Control,
        value: Option<Value>,
    ) {
        let default = match control {
            Control::Choice { options, default } => options[default].1.value(),
            Control::Number { default, .. } => {
                serde_json::Number::from_f64(default).map(Value::from)
            }
            Control::Flag(on) => Some(on.into()),
            Control::Text(text) => Some(text.unwrap_or(&self.default_text).into()),
            Control::Image => None,
            Control::Colour(default) => default.map(Value::from),
        };
        let doc = &self.state.doc;
        let absent = doc
            .selected()
            .iter()
            .all(|&i| !doc.elements()[i].properties.contains_key(key));
        if absent && value == default {
            return;
        }
        self.edit(|doc| doc.set_property(key, value.as_ref()));
    }

    pub(super) fn set_number(&mut self, num: Num, value: f64) {
        let v = value as f32;
        match num {
            Num::X | Num::Y => {
                let axis = usize::from(num == Num::Y);
                // Each keeps its other coordinate.
                self.edit(|doc| {
                    let chosen = doc.selected().to_vec();
                    doc.begin_edit();
                    for &i in &chosen {
                        let mut position = doc.elements()[i].position;
                        position[axis] = v;
                        doc.deselect();
                        doc.select(i, false);
                        doc.set_position(position);
                    }
                    doc.deselect();
                    for &i in &chosen {
                        doc.select(i, true);
                    }
                    doc.end_edit();
                });
            }
            Num::Size => self.edit(|doc| doc.set_scale(v.clamp(0.1, 20.0))),
            Num::Rotation => self.edit(|doc| doc.set_rotation(v)),
            Num::Opacity => self.edit(|doc| doc.set_alpha(v / 100.0)),
            Num::Colour(at, channel) => {
                let Some(setting) = self.setting(at) else {
                    return;
                };
                let first = self.state.doc.selected().first();
                let element = first.map(|&i| &self.state.doc.elements()[i]);
                let mut hsv = super::layout::colour_of(&setting, element, self.state.picked).hsv;
                hsv[usize::from(channel).min(2)] = value;
                let picked = Picked::from_hsv(hsv);
                self.state.picked = Some(picked);
                self.set_setting(setting.key, setting.control, Some(picked.hex().into()));
            }
            Num::Setting(at) => {
                let Some(setting) = self.setting(at) else {
                    return;
                };
                if let Control::Number { min, max, step, .. } = setting.control {
                    // Rounded to the step, without the float's tail in the file.
                    let per = (1.0 / step).round();
                    let value = (value.clamp(min, max) * per).round() / per;
                    let value = serde_json::Number::from_f64(value).map(Value::from);
                    self.set_setting(setting.key, setting.control, value);
                }
            }
        }
    }

    // ---- The pointer. ----

    fn hit(&self, layout: &EditorLayout, now_ns: u64) -> Id {
        layout.hit(&self.frame, self.pointer, now_ns)
    }

    /// The pointer in canvas pixels.
    pub(super) fn on_canvas(&self, layout: &EditorLayout, point: [f32; 2]) -> [f32; 2] {
        let canvas = layout.canvas_settled();
        [point[0] - canvas.x, point[1] - canvas.y]
    }

    fn moved(&mut self, layout: &EditorLayout, now_ns: u64) -> Option<EditorEvent> {
        let hit = self.hit(layout, now_ns);
        self.frame.hover.to(hit, now_ns);
        if self.gesture.is_some() {
            return self.drag(layout);
        }
        // A submenu opens and closes under the pointer.
        if let Some(menu) = self.state.menu
            && matches!(menu.kind, MenuKind::Context(_))
            && let Id::Entry(at) = hit
        {
            let sub = menus::entries(&self.frame.content, menu.kind)
                .get(usize::from(at))
                .and_then(|e| match e.command {
                    Command::Sub(sub) => Some(sub),
                    _ => None,
                });
            if sub != menu.sub {
                self.state.menu = Some(Menu { sub, ..menu });
                self.state.shown_menu = self.state.menu;
                self.dirty = true;
            }
        }
        None
    }

    fn drag(&mut self, layout: &EditorLayout) -> Option<EditorEvent> {
        let mut gesture = self.gesture?;
        let [dx, dy] = [
            self.pointer[0] - gesture.from[0],
            self.pointer[1] - gesture.from[1],
        ];
        match gesture.what {
            Held::Seek => return Some(self.seek(layout)),
            Held::Slider(num) => {
                self.slide(num, layout);
                return None;
            }
            _ => {}
        }
        if !gesture.begun && dx.hypot(dy) < DRAG_START * layout.s {
            return None;
        }
        if !gesture.begun {
            gesture.begun = true;
            if matches!(gesture.what, Held::Move | Held::Scale(_) | Held::Rotate) {
                self.state.doc.begin_drag();
            }
        }
        self.gesture = Some(gesture);
        match gesture.what {
            Held::Move => {
                let snap = if self.state.snapping && !self.alt {
                    SNAP * layout.s
                } else {
                    0.0
                };
                self.state.guides = self.edit(|doc| doc.drag_move([dx, dy], snap));
            }
            Held::Scale(handle) => {
                let centred = self.alt;
                self.edit(|doc| doc.drag_scale(handle, [dx, dy], centred));
            }
            Held::Rotate => {
                // About the middle the selection had when the turn began.
                let from = self.on_canvas(layout, gesture.from);
                let to = self.on_canvas(layout, self.pointer);
                let step = if self.shift { 15.0 } else { 1.0 };
                self.edit(|doc| {
                    doc.drag_rotate(0.0);
                    let Some(b) = doc.selection_bounds() else {
                        return;
                    };
                    let angle = |p: [f32; 2]| {
                        (p[1] - b.y - b.height / 2.0).atan2(p[0] - b.x - b.width / 2.0)
                    };
                    let turn = (angle(to) - angle(from)).to_degrees();
                    doc.drag_rotate((turn / step).round() * step);
                });
            }
            Held::Rubber => {
                let a = self.on_canvas(layout, gesture.from);
                let b = self.on_canvas(layout, self.pointer);
                self.state.rubber = Some([a, b]);
                let area = Rect {
                    x: a[0].min(b[0]),
                    y: a[1].min(b[1]),
                    width: (a[0] - b[0]).abs(),
                    height: (a[1] - b[1]).abs(),
                };
                self.state.doc.select_in(area);
                self.unselect_locked();
                self.dirty = true;
            }
            Held::Layer(_) => {
                self.state.drop_at = layout.layer_at(&self.frame, self.pointer);
                self.dirty = true;
            }
            Held::Seek | Held::Slider(_) => {}
        }
        None
    }

    pub(super) fn unselect_locked(&mut self) {
        let locked: Vec<bool> = (0..self.state.doc.elements().len())
            .map(|i| self.state.is_locked(i))
            .collect();
        self.state.doc.retain_selected(|i| !locked[i]);
    }

    fn seek(&mut self, layout: &EditorLayout) -> EditorEvent {
        let bar = layout.seek_bar(&self.frame);
        let t = ((self.pointer[0] - bar.x) / bar.width.max(1.0)).clamp(0.0, 1.0);
        EditorEvent::Seek(f64::from(t) * self.frame.timeline.length_ms)
    }

    fn slide(&mut self, num: Num, layout: &EditorLayout) {
        let Some(track) = layout.slider_track(num) else {
            return;
        };
        let t = f64::from(((self.pointer[0] - track.x) / track.width.max(1.0)).clamp(0.0, 1.0));
        let [min, max, step] = num.range(self.frame.content.first.as_deref());
        let value = ((min + t * (max - min)) / step).round() * step;
        self.set_number(num, value);
    }

    fn released(&mut self, button: PointerButton, now_ns: u64) {
        if button != PointerButton::Left {
            return;
        }
        self.frame.pressed.release(now_ns);
        let Some(gesture) = self.gesture.take() else {
            return;
        };
        match gesture.what {
            Held::Move | Held::Scale(_) | Held::Rotate => {
                if gesture.begun {
                    self.edit(|doc| doc.end_drag());
                } else if let Some(only) = gesture.only {
                    self.state.doc.select(only, false);
                }
                self.state.guides = [None; 2];
            }
            Held::Rubber => self.state.rubber = None,
            Held::Layer(from) => {
                if let Some(to) = self.state.drop_at.take() {
                    self.edit(|doc| doc.reorder(from, to));
                } else if let Some(only) = gesture.only {
                    self.state.doc.select(only, false);
                }
            }
            Held::Slider(_) => self.edit(|doc| doc.end_edit()),
            Held::Seek => {}
        }
        self.dirty = true;
    }

    fn pressed_down(
        &mut self,
        button: PointerButton,
        layout: &EditorLayout,
        now_ns: u64,
    ) -> Option<EditorEvent> {
        let id = self.hit(layout, now_ns);
        self.frame.hover.to(id, now_ns);
        if self.gesture.is_some() {
            return None;
        }
        let theme = layout.theme;
        // A press anywhere but in the field takes what it holds.
        if self.state.dialog.is_none()
            && self
                .state
                .field
                .as_ref()
                .is_some_and(|f| id != Id::Field(f.id))
        {
            self.commit_field();
        }
        if self.state.menu.is_some() && !matches!(id, Id::Entry(_) | Id::SubEntry(_) | Id::Ground) {
            let again = self.opener() == Some(id);
            self.close_menu(&theme, now_ns);
            if again || id == Id::None {
                return None;
            }
        }
        if button != PointerButton::Left {
            self.other_button(button, id, layout, now_ns);
            return None;
        }
        self.frame.pressed = Press::down(id, now_ns);
        match id {
            Id::None => {
                if self.state.dialog.is_none() {
                    self.press_canvas(layout);
                }
                None
            }
            Id::Plate(i) => {
                self.state.doc.select(usize::from(i), self.ctrl);
                self.dirty = true;
                None
            }
            Id::Seek => {
                self.gesture = Some(self.gesture(Held::Seek));
                Some(self.seek(layout))
            }
            Id::Slider(num) => {
                self.state.doc.begin_edit();
                self.gesture = Some(self.gesture(Held::Slider(num)));
                self.slide(num, layout);
                None
            }
            Id::Layer(i) => {
                let i = usize::from(i);
                let many = self.state.doc.is_selected(i);
                if self.ctrl || !many {
                    self.state.doc.select(i, self.ctrl);
                }
                self.gesture = Some(Gesture {
                    only: (!self.ctrl && many).then_some(i),
                    ..self.gesture(Held::Layer(i))
                });
                self.dirty = true;
                None
            }
            _ => self.click(id, &theme, now_ns),
        }
    }

    fn gesture(&self, what: Held) -> Gesture {
        Gesture {
            what,
            from: self.pointer,
            begun: false,
            only: None,
        }
    }

    /// The element of the canvas under the pointer that can be selected.
    fn under(&self, layout: &EditorLayout) -> Option<usize> {
        let at = self.on_canvas(layout, self.pointer);
        self.state
            .doc
            .hit_where(at, SLACK * layout.s, |i| !self.state.is_locked(i))
    }

    fn press_canvas(&mut self, layout: &EditorLayout) {
        if let Some(handle) = layout.handle_at(&self.frame, self.pointer) {
            self.gesture = Some(self.gesture(handle));
            return;
        }
        if !layout
            .canvas_settled()
            .contains(self.pointer[0], self.pointer[1])
        {
            return;
        }
        let ctrl = self.ctrl;
        match self.under(layout) {
            Some(i) => {
                let was = self.state.doc.is_selected(i);
                if ctrl || !was {
                    self.state.doc.select(i, ctrl);
                }
                if self.state.doc.is_selected(i) {
                    self.gesture = Some(Gesture {
                        only: (!ctrl && was).then_some(i),
                        ..self.gesture(Held::Move)
                    });
                }
            }
            None => {
                if !ctrl {
                    self.state.doc.deselect();
                }
                self.gesture = Some(self.gesture(Held::Rubber));
            }
        }
        self.dirty = true;
    }

    /// The right button's menu; Shift with it, or the middle button, deletes.
    fn other_button(&mut self, button: PointerButton, id: Id, layout: &EditorLayout, now_ns: u64) {
        if self.state.dialog.is_some() {
            return;
        }
        let under = match id {
            Id::Layer(i) | Id::Plate(i) => Some(usize::from(i)),
            Id::None
                if layout
                    .canvas_settled()
                    .contains(self.pointer[0], self.pointer[1]) =>
            {
                self.under(layout)
            }
            _ => return,
        };
        if let Some(i) = under
            && !self.state.doc.is_selected(i)
        {
            self.state.doc.select(i, false);
            self.dirty = true;
        }
        let delete = button == PointerButton::Middle || self.shift;
        if delete {
            if under.is_some() {
                self.edit(|doc| doc.delete());
            }
        } else if !self.state.doc.selected().is_empty() {
            let kind = MenuKind::Context(self.pointer);
            self.open_menu(kind, &layout.theme, now_ns);
        }
    }

    fn opener(&self) -> Option<Id> {
        Some(match self.state.menu?.kind {
            MenuKind::File => Id::File,
            MenuKind::Edit => Id::EditMenu,
            MenuKind::View => Id::ViewMenu,
            MenuKind::Aspect => Id::Aspect,
            MenuKind::Skin => Id::Skin,
            MenuKind::Setting(at) => Id::Choice(at),
            MenuKind::Context(_) => return None,
        })
    }

    pub(super) fn open_menu(&mut self, kind: MenuKind, theme: &Theme, now_ns: u64) {
        self.state.menu = Some(Menu { kind, sub: None });
        self.state.shown_menu = self.state.menu;
        self.frame.menu_scroll = Scroll::default();
        self.frame.menu = super::Motion::default();
        self.frame.menu.set(true, now_ns, theme);
        self.dirty = true;
    }

    pub(super) fn close_menu(&mut self, theme: &Theme, now_ns: u64) {
        // The menu stays in the snapshot while it fades; it takes no presses.
        self.frame.menu.set(false, now_ns, theme);
        self.state.shown_menu = self.state.menu.take();
        self.dirty = true;
    }

    pub(super) fn open_dialog(&mut self, dialog: Dialog, theme: &Theme, now_ns: u64) {
        self.commit_field();
        self.state.dialog = Some(dialog);
        self.state.shown_dialog = None;
        self.state.problem = None;
        self.frame.dialog.set(true, now_ns, theme);
        if let Dialog::Save { way, .. } = dialog {
            self.choose_way(way);
        }
        self.dirty = true;
    }

    pub(super) fn close_dialog(&mut self, theme: &Theme, now_ns: u64) {
        self.frame.dialog.set(false, now_ns, theme);
        self.state.shown_dialog = self.state.dialog.take();
        self.state.field = None;
        self.state.problem = None;
        self.leaving = false;
        self.dirty = true;
    }

    pub(super) fn choose_way(&mut self, way: Way) {
        let Some(Dialog::Save { skin, .. }) = self.state.dialog else {
            return;
        };
        self.state.dialog = Some(Dialog::Save { way, skin });
        self.state.problem = None;
        self.state.field = match way {
            Way::Skin => None,
            Way::Layout => Some(Field::new(FieldId::NewLayout, self.state.title.clone())),
            Way::NewSkin => {
                let name = match &self.state.source {
                    Source::Skin { name } => name.clone(),
                    _ => self.state.title.clone(),
                };
                Some(Field::new(FieldId::NewSkin, name))
            }
        };
        self.dirty = true;
    }

    fn scroll(&mut self, lines: f32, layout: &EditorLayout, now_ns: u64) {
        let [x, y] = self.pointer;
        if self.state.dialog.is_some() {
            return;
        }
        if self.state.menu.is_some() {
            let max = layout.menu_max_scroll();
            scroll_by(
                &mut self.frame.menu_scroll,
                lines * LINE * layout.s,
                max,
                &layout.theme,
                now_ns,
            );
            let hit = self.hit(layout, now_ns);
            self.frame.hover.to(hit, now_ns);
            return;
        }
        for (left, scroll) in [
            (true, &mut self.frame.left_scroll),
            (false, &mut self.frame.right_scroll),
        ] {
            let (view, max) = layout.panel(left);
            if view.contains(x, y) {
                scroll_by(scroll, lines * LINE * layout.s, max, &layout.theme, now_ns);
            }
        }
        let hit = self.hit(layout, now_ns);
        self.frame.hover.to(hit, now_ns);
    }

    // ---- Keys. ----

    pub(super) fn key(
        &mut self,
        key: EditorKey,
        theme: &Theme,
        now_ns: u64,
    ) -> Option<EditorEvent> {
        use EditorKey as K;
        if self.state.dialog.is_some() {
            return match key {
                K::Back => {
                    self.close_dialog(theme, now_ns);
                    None
                }
                K::Enter => self.answer(0, theme, now_ns),
                _ => None,
            };
        }
        if let Some(field) = &self.state.field {
            let search = field.id == FieldId::Search;
            match key {
                K::Back => {
                    self.state.field = None;
                    if search {
                        self.state.search.clear();
                    }
                    self.dirty = true;
                }
                K::Enter | K::Tab => self.commit_field(),
                // The field's keys come as `Edit`; these two are the arrows of a plain
                // key map.
                K::Left | K::Right => {
                    let by = if key == K::Left {
                        crate::widgets::Move::Left
                    } else {
                        crate::widgets::Move::Right
                    };
                    let shift = self.shift;
                    self.typed(|field| {
                        let mut sel = field.sel;
                        EditKey::Move { by, extend: shift }.apply(&mut sel, field);
                        field.sel = sel;
                    });
                }
                K::SelectAll => self.typed(|field| field.sel.select_all(&field.text.clone())),
                K::Save => return self.save(theme, now_ns),
                _ => {}
            }
            return None;
        }
        // Not in the middle of a drag, save for letting go of it.
        if self.gesture.is_some() && key != K::PlayPause {
            return None;
        }
        if key == K::Back {
            if self.state.menu.is_some() {
                self.close_menu(theme, now_ns);
                return None;
            }
            if !self.state.doc.selected().is_empty() {
                self.state.doc.deselect();
                self.dirty = true;
                return None;
            }
            return self.leave(theme, now_ns);
        }
        if self.state.menu.is_some() {
            self.close_menu(theme, now_ns);
        }
        let step = if self.shift { 10.0 } else { 1.0 };
        match key {
            K::Undo => self.edit(|doc| doc.undo()),
            K::Redo => self.edit(|doc| doc.redo()),
            K::Cut => self.edit(|doc| doc.cut()),
            K::Copy => {
                self.state.doc.copy();
                self.dirty = true;
            }
            K::Paste => {
                self.edit(|doc| doc.paste());
                if self.state.doc.clipboard().1 {
                    return Some(EditorEvent::PastedForeign);
                }
            }
            K::Clone => self.edit(|doc| doc.duplicate()),
            K::SelectAll => {
                self.state.doc.select_all();
                self.unselect_locked();
                self.dirty = true;
            }
            K::Save => return self.save(theme, now_ns),
            K::Delete => self.edit(|doc| doc.delete()),
            K::FlipHorizontal => self.edit(|doc| doc.flip(Axis::Horizontal, false)),
            K::FlipVertical => self.edit(|doc| doc.flip(Axis::Vertical, false)),
            K::Left => self.edit(|doc| doc.nudge([-step, 0.0])),
            K::Right => self.edit(|doc| doc.nudge([step, 0.0])),
            K::Up => self.edit(|doc| doc.nudge([0.0, -step])),
            K::Down => self.edit(|doc| doc.nudge([0.0, step])),
            K::PlayPause => return Some(EditorEvent::PlayPause),
            K::Panels => {
                self.state.hidden = !self.state.hidden;
                let hidden = self.state.hidden;
                self.frame.panels.set(hidden, now_ns, theme);
                self.dirty = true;
            }
            K::Back | K::Enter | K::Tab => {}
        }
        None
    }
}

fn scroll_by(scroll: &mut Scroll, by: f32, max: f32, theme: &Theme, now_ns: u64) {
    let target = (scroll.target() + by).clamp(0.0, max.max(0.0));
    scroll.to(target, now_ns, theme);
}

/// A number as its field shows it: at most two decimals.
pub(crate) fn number_text(value: f64) -> String {
    let mut text = format!("{value:.2}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if text == "-0" {
        text.remove(0);
    }
    text
}
