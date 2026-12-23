//! What the menus hold, and the dialogs.

use super::catalogue::{Control, OptionLabel, settings_of};
use super::{Aspect, EditorKey, Snapshot, Source};
use crate::hud_layout::Anchor;

/// An open menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Menu {
    pub kind: MenuKind,
    pub sub: Option<SubKind>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum MenuKind {
    File,
    Edit,
    View,
    /// At the pointer, window pixels.
    Context([f32; 2]),
    Aspect,
    Skin,
    /// The dropdown of the setting at this place.
    Setting(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SubKind {
    Anchor,
    Origin,
}

/// A dialog over the dimmed screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dialog {
    /// Where to save: `way` is the chosen card; `skin` when saving into a skin is offered.
    Save {
        way: Way,
        skin: bool,
    },
    Leave,
    Revert,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    Skin,
    Layout,
    NewSkin,
}

impl Way {
    pub(crate) const ALL: [Way; 3] = [Way::Skin, Way::Layout, Way::NewSkin];
}

/// What an entry does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Command {
    Key(EditorKey),
    SaveAs,
    Export,
    Revert,
    Exit,
    ToggleSnap,
    Anchor(Option<Anchor>),
    Origin(Anchor),
    ResetPlace,
    ResetRotation,
    ResetSize,
    Front,
    Back,
    Aspect(Aspect),
    Skin(usize),
    Option(u8, u8),
    /// The image at this place of the skin's.
    Image(u16),
    /// A file of the player's.
    PickImage,
    Sub(SubKind),
}

/// An entry's text.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Text {
    Key(&'static str),
    Name(Box<str>),
}

#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub text: Text,
    pub shortcut: &'static str,
    pub enabled: bool,
    /// A radio or check mark, and whether it is on.
    pub mark: Option<bool>,
    pub separated: bool,
    pub danger: bool,
    pub command: Command,
}

fn entry(key: &'static str, command: Command) -> Entry {
    Entry {
        text: Text::Key(key),
        shortcut: "",
        enabled: true,
        mark: None,
        separated: false,
        danger: false,
        command,
    }
}

impl Entry {
    fn keys(mut self, shortcut: &'static str) -> Entry {
        self.shortcut = shortcut;
        self
    }

    fn when(mut self, enabled: bool) -> Entry {
        self.enabled = enabled;
        self
    }

    fn marked(mut self, on: bool) -> Entry {
        self.mark = Some(on);
        self
    }

    fn after_line(mut self) -> Entry {
        self.separated = true;
        self
    }
}

pub(crate) const ANCHOR_KEYS: [(Anchor, &str); 9] = [
    (Anchor::TopLeft, "hud-editor-anchor-top-left"),
    (Anchor::TopCentre, "hud-editor-anchor-top-centre"),
    (Anchor::TopRight, "hud-editor-anchor-top-right"),
    (Anchor::CentreLeft, "hud-editor-anchor-centre-left"),
    (Anchor::Centre, "hud-editor-anchor-centre"),
    (Anchor::CentreRight, "hud-editor-anchor-centre-right"),
    (Anchor::BottomLeft, "hud-editor-anchor-bottom-left"),
    (Anchor::BottomCentre, "hud-editor-anchor-bottom-centre"),
    (Anchor::BottomRight, "hud-editor-anchor-bottom-right"),
];

/// The entries of `menu` as the screen is now.
pub(crate) fn entries(snapshot: &Snapshot, kind: MenuKind) -> Vec<Entry> {
    use Command as C;
    use EditorKey as K;
    let some = snapshot.selection.count > 0;
    match kind {
        MenuKind::File => vec![
            entry("hud-editor-menu-save", C::Key(K::Save)).keys("Ctrl+S"),
            entry("hud-editor-menu-save-new", C::SaveAs),
            // The file is made of the layout as it is saved.
            entry("hud-editor-menu-export", C::Export).when(!snapshot.changed),
            entry("hud-editor-menu-revert", C::Revert)
                .when(snapshot.changed)
                .after_line(),
            entry("hud-editor-menu-exit", C::Exit)
                .keys("Esc")
                .after_line(),
        ],
        MenuKind::Edit => vec![
            entry("hud-editor-menu-undo", C::Key(K::Undo))
                .keys("Ctrl+Z")
                .when(snapshot.can_undo),
            entry("hud-editor-menu-redo", C::Key(K::Redo))
                .keys("Ctrl+Y")
                .when(snapshot.can_redo),
            entry("hud-editor-menu-cut", C::Key(K::Cut))
                .keys("Ctrl+X")
                .when(some)
                .after_line(),
            entry("hud-editor-menu-copy", C::Key(K::Copy))
                .keys("Ctrl+C")
                .when(some),
            entry("hud-editor-menu-paste", C::Key(K::Paste))
                .keys("Ctrl+V")
                .when(snapshot.can_paste),
            entry("hud-editor-clone", C::Key(K::Clone))
                .keys("Ctrl+D")
                .when(some),
            entry("hud-editor-menu-select-all", C::Key(K::SelectAll))
                .keys("Ctrl+A")
                .after_line(),
            {
                let mut delete = entry("hud-editor-delete", C::Key(K::Delete))
                    .keys("Del")
                    .when(some);
                delete.danger = true;
                delete
            },
        ],
        MenuKind::View => vec![
            entry("hud-editor-menu-hide-panels", C::Key(K::Panels))
                .keys("H")
                .marked(snapshot.hidden),
            entry("hud-editor-menu-snap", C::ToggleSnap).marked(snapshot.snapping),
        ],
        MenuKind::Context(_) => {
            let mut delete = entry("hud-editor-delete", C::Key(K::Delete)).keys("Del");
            delete.danger = true;
            vec![
                entry("hud-editor-menu-anchor", C::Sub(SubKind::Anchor)),
                entry("hud-editor-menu-origin", C::Sub(SubKind::Origin)),
                entry("hud-editor-menu-reset-place", C::ResetPlace).after_line(),
                entry("hud-editor-menu-reset-rotation", C::ResetRotation),
                entry("hud-editor-menu-reset-size", C::ResetSize),
                entry("hud-editor-menu-front", C::Front).after_line(),
                entry("hud-editor-menu-back", C::Back),
                entry("hud-editor-clone", C::Key(K::Clone))
                    .keys("Ctrl+D")
                    .after_line(),
                delete,
            ]
        }
        MenuKind::Aspect => Aspect::ALL
            .into_iter()
            .map(|aspect| {
                let mut e = entry("hud-editor-aspect-window", C::Aspect(aspect))
                    .marked(aspect == snapshot.aspect);
                if let Some(name) = aspect.name() {
                    e.text = Text::Name(name.into());
                }
                e
            })
            .collect(),
        MenuKind::Skin => snapshot
            .skins
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let mut e = entry("hud-editor-preview-skin", C::Skin(i)).marked(i == snapshot.skin);
                e.text = Text::Name(name.clone());
                e
            })
            .collect(),
        MenuKind::Setting(at) => {
            let Some(element) = &snapshot.first else {
                return Vec::new();
            };
            let Some(setting) = settings_of(element).get(usize::from(at)) else {
                return Vec::new();
            };
            if let Control::Image = setting.control {
                let chosen = element
                    .properties
                    .get(setting.key)
                    .and_then(|v| v.as_str())
                    .filter(|_| element.sprite.is_none());
                let mut out = vec![entry("hud-editor-image-pick", C::PickImage)];
                out.extend(snapshot.images.iter().enumerate().map(|(i, name)| {
                    let mut e = entry("hud-editor-image-pick", C::Image(i as u16))
                        .marked(chosen == Some(&**name));
                    e.text = Text::Name(name.clone());
                    e.separated = i == 0;
                    e
                }));
                return out;
            }
            let Control::Choice { options, .. } = setting.control else {
                return Vec::new();
            };
            let chosen = chosen_option(element, setting.key, setting.control);
            options
                .iter()
                .enumerate()
                .map(|(i, (label, _))| {
                    let mut e = entry("hud-editor-font-default", C::Option(at, i as u8))
                        .marked(chosen == Some(i));
                    e.text = match label {
                        OptionLabel::Key(key) => Text::Key(key),
                        OptionLabel::Name(name) => Text::Name((*name).into()),
                    };
                    e
                })
                .collect()
        }
    }
}

/// The option `element`'s property `key` holds: the default's without one.
pub(crate) fn chosen_option(
    element: &crate::hud_layout::LayoutElement,
    key: &str,
    control: Control,
) -> Option<usize> {
    let Control::Choice { options, default } = control else {
        return None;
    };
    match element.properties.get(key) {
        None => Some(default),
        Some(value) => options
            .iter()
            .position(|(_, v)| v.value().as_ref() == Some(value)),
    }
}

/// The entries of a submenu.
pub(crate) fn sub_entries(snapshot: &Snapshot, kind: SubKind) -> Vec<Entry> {
    let selection = &snapshot.selection;
    let mut out = Vec::with_capacity(10);
    if kind == SubKind::Anchor {
        out.push(entry("hud-editor-menu-closest", Command::Anchor(None)).marked(selection.closest));
    }
    for (i, (anchor, key)) in ANCHOR_KEYS.into_iter().enumerate() {
        let (command, on) = match kind {
            SubKind::Anchor => (
                Command::Anchor(Some(anchor)),
                !selection.closest && selection.anchor == Some(anchor),
            ),
            SubKind::Origin => (Command::Origin(anchor), selection.origin == Some(anchor)),
        };
        let mut e = entry(key, command).marked(on);
        e.separated = i == 0 && kind == SubKind::Anchor;
        out.push(e);
    }
    out
}

/// The ways the save dialog offers.
pub(crate) fn save_dialog(source: &Source, new_only: bool) -> Dialog {
    let skin = matches!(source, Source::Skin { .. }) && !new_only;
    Dialog::Save {
        way: if skin { Way::Skin } else { Way::Layout },
        skin,
    }
}
