//! What a press on a control, a menu entry or a dialog's button does.

use super::catalogue::{CATALOGUE, Control, SWATCHES};
use super::menus::{self, Command, Dialog, MenuKind, Way};
use super::{EditorEvent, EditorScreen, Id, SaveTo, Source};
use crate::hud_screen::Scroll;
use crate::theme::Theme;

impl EditorScreen {
    // ---- What a press does. ----

    pub(super) fn click(&mut self, id: Id, theme: &Theme, now_ns: u64) -> Option<EditorEvent> {
        match id {
            Id::Exit => return self.leave(theme, now_ns),
            Id::File => self.open_menu(MenuKind::File, theme, now_ns),
            Id::EditMenu => self.open_menu(MenuKind::Edit, theme, now_ns),
            Id::ViewMenu => self.open_menu(MenuKind::View, theme, now_ns),
            Id::Skin => self.open_menu(MenuKind::Skin, theme, now_ns),
            Id::Aspect => self.open_menu(MenuKind::Aspect, theme, now_ns),
            Id::Choice(at) => self.open_menu(MenuKind::Setting(at), theme, now_ns),
            Id::Undo => self.edit(|doc| doc.undo()),
            Id::Redo => self.edit(|doc| doc.redo()),
            Id::Save => return self.save(theme, now_ns),
            Id::Tab(layers) => {
                self.state.layers_tab = layers;
                self.frame.left_scroll = Scroll::default();
                self.dirty = true;
            }
            Id::Field(field) => self.focus(field),
            Id::Component(at) => {
                if let Some(component) = CATALOGUE.get(usize::from(at)) {
                    let element = component.element();
                    self.edit(|doc| doc.add(element));
                }
            }
            Id::Eye(i) => {
                let i = usize::from(i);
                let visible = self.state.doc.elements().get(i).is_some_and(|e| e.visible);
                self.edit(|doc| doc.set_visible(i, !visible));
            }
            Id::Lock(i) => {
                let number = self.state.doc.id(usize::from(i));
                match self.state.locked.iter().position(|&n| n == number) {
                    Some(at) => {
                        self.state.locked.remove(at);
                    }
                    None => {
                        self.state.locked.push(number);
                        self.unselect_locked();
                    }
                }
                self.dirty = true;
            }
            Id::Snap => {
                self.state.snapping = !self.state.snapping;
                self.dirty = true;
            }
            Id::Play => return Some(EditorEvent::PlayPause),
            Id::Align(to) => self.edit(|doc| doc.align(to)),
            Id::Closest => {
                let closest = self.frame.content.selection.closest;
                let first = self.frame.content.first.as_ref().map(|e| e.anchor);
                self.edit(|doc| {
                    if closest {
                        // Each stays with the anchor it has now.
                        let chosen = doc.selected().to_vec();
                        doc.begin_edit();
                        for &i in &chosen {
                            let anchor = doc.elements()[i].anchor;
                            doc.deselect();
                            doc.select(i, false);
                            doc.set_anchor(Some(anchor));
                        }
                        doc.deselect();
                        for &i in &chosen {
                            doc.select(i, true);
                        }
                        doc.end_edit();
                    } else if first.is_some() {
                        doc.set_anchor(None);
                    }
                });
            }
            Id::Anchor(anchor) => self.edit(|doc| doc.set_anchor(Some(anchor))),
            Id::Origin(origin) => self.edit(|doc| doc.set_origin(origin)),
            Id::Flag(at) => {
                if let Some(setting) = self.setting(at)
                    && let Control::Flag(default) = setting.control
                {
                    let on = self
                        .frame
                        .content
                        .first
                        .as_ref()
                        .and_then(|e| e.properties.get(setting.key)?.as_bool())
                        .unwrap_or(default);
                    self.set_setting(setting.key, setting.control, Some((!on).into()));
                }
            }
            Id::Segment(at, option) => self.pick(at, option),
            Id::Swatch(at, super::OWN_COLOUR) => {
                if let Some(setting) = self.setting(at) {
                    self.set_setting(setting.key, setting.control, None);
                }
            }
            Id::Swatch(at, swatch) => {
                if let Some(setting) = self.setting(at)
                    && let Some(colour) = SWATCHES.get(usize::from(swatch))
                {
                    self.set_setting(setting.key, setting.control, Some((*colour).into()));
                }
            }
            Id::Sprites(own) => return Some(EditorEvent::Sprites { own }),
            Id::Folder => return Some(EditorEvent::OpenSprites),
            Id::Clone => self.edit(|doc| doc.duplicate()),
            Id::Delete => self.edit(|doc| doc.delete()),
            Id::Entry(at) => {
                let menu = self.state.menu?;
                let entry = menus::entries(&self.frame.content, menu.kind)
                    .into_iter()
                    .nth(usize::from(at))?;
                if entry.enabled && !matches!(entry.command, Command::Sub(_)) {
                    self.close_menu(theme, now_ns);
                    return self.run(entry.command, theme, now_ns);
                }
            }
            Id::SubEntry(at) => {
                let sub = self.state.menu?.sub?;
                let entry = menus::sub_entries(&self.frame.content, sub)
                    .into_iter()
                    .nth(usize::from(at))?;
                self.close_menu(theme, now_ns);
                return self.run(entry.command, theme, now_ns);
            }
            Id::Way(at) => {
                if let Some(way) = Way::ALL.get(usize::from(at)) {
                    self.choose_way(*way);
                }
            }
            Id::Answer(at) => return self.answer(at, theme, now_ns),
            Id::None | Id::Ground | Id::Layer(_) | Id::Plate(_) | Id::Seek | Id::Slider(_) => {}
        }
        None
    }

    fn pick(&mut self, at: u8, option: u8) {
        if let Some(setting) = self.setting(at)
            && let Control::Choice { options, .. } = setting.control
            && let Some((_, value)) = options.get(usize::from(option))
        {
            self.set_setting(setting.key, setting.control, value.value());
        }
    }

    fn run(&mut self, command: Command, theme: &Theme, now_ns: u64) -> Option<EditorEvent> {
        match command {
            Command::Key(key) => return self.key(key, theme, now_ns),
            Command::SaveAs => {
                let dialog = menus::save_dialog(&self.state.source, true);
                self.open_dialog(dialog, theme, now_ns);
            }
            Command::Export => return Some(EditorEvent::Export),
            Command::Revert => self.open_dialog(Dialog::Revert, theme, now_ns),
            Command::Exit => return self.leave(theme, now_ns),
            Command::ToggleSnap => {
                self.state.snapping = !self.state.snapping;
                self.dirty = true;
            }
            Command::Anchor(anchor) => self.edit(|doc| doc.set_anchor(anchor)),
            Command::Origin(origin) => self.edit(|doc| doc.set_origin(origin)),
            Command::ResetPlace => self.edit(|doc| doc.reset_position()),
            Command::ResetRotation => self.edit(|doc| doc.reset_rotation()),
            Command::ResetSize => self.edit(|doc| doc.reset_scale()),
            Command::Front => self.edit(|doc| doc.bring_to_front()),
            Command::Back => self.edit(|doc| doc.send_to_back()),
            Command::Aspect(aspect) => {
                self.state.aspect = aspect;
                self.dirty = true;
            }
            Command::Skin(skin) => {
                self.state.skin = skin;
                self.dirty = true;
                return Some(EditorEvent::PreviewSkin(skin));
            }
            Command::Option(at, option) => self.pick(at, option),
            Command::Image(at) => {
                let name = self.state.images.get(usize::from(at)).cloned()?;
                self.edit(|doc| doc.set_image(&name));
                return Some(EditorEvent::ImageChosen);
            }
            Command::PickImage => return Some(EditorEvent::PickImage),
            Command::Sub(_) => {}
        }
        None
    }

    pub(super) fn save(&mut self, theme: &Theme, now_ns: u64) -> Option<EditorEvent> {
        self.commit_field();
        if self.state.source == Source::Own {
            self.state.problem = None;
            return Some(EditorEvent::Save(SaveTo::Layout));
        }
        let dialog = menus::save_dialog(&self.state.source, false);
        self.open_dialog(dialog, theme, now_ns);
        None
    }

    pub(super) fn leave(&mut self, theme: &Theme, now_ns: u64) -> Option<EditorEvent> {
        self.commit_field();
        if !self.state.doc.is_changed() {
            return Some(EditorEvent::Leave);
        }
        self.open_dialog(Dialog::Leave, theme, now_ns);
        None
    }

    /// A dialog's button: 0 is the accented one, the last one goes back.
    pub(super) fn answer(&mut self, at: u8, theme: &Theme, now_ns: u64) -> Option<EditorEvent> {
        match (self.state.dialog?, at) {
            (Dialog::Save { way, .. }, 0) => {
                let name = self
                    .state
                    .field
                    .as_ref()
                    .map(|f| f.text.trim().to_owned())
                    .unwrap_or_default();
                let to = match way {
                    Way::Skin => SaveTo::Skin,
                    Way::Layout if !name.is_empty() => SaveTo::NewLayout(name),
                    Way::NewSkin if !name.is_empty() => SaveTo::NewSkin(name),
                    _ => return None,
                };
                // Open until the application answers.
                return Some(EditorEvent::Save(to));
            }
            (Dialog::Leave, 0) => {
                self.close_dialog(theme, now_ns);
                self.leaving = true;
                return self.save(theme, now_ns);
            }
            (Dialog::Leave, 1) => {
                self.close_dialog(theme, now_ns);
                return Some(EditorEvent::Leave);
            }
            (Dialog::Revert, 0) => {
                self.close_dialog(theme, now_ns);
                let saved = self.state.saved.clone();
                self.edit(|doc| doc.replace(saved));
                self.state.doc.mark_saved();
            }
            _ => self.close_dialog(theme, now_ns),
        }
        None
    }
}
