//! The guide: its sections, places and keys, and the features.

use super::*;

/// A key the guide names.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::shell::welcome) enum Key {
    /// Always this one.
    Fixed(u16),
    /// As the player bound it.
    Bound(KeySlot),
}

impl Key {
    pub(in crate::shell::welcome) fn combo(self, settings: &Settings) -> Option<Combo> {
        match self {
            Key::Fixed(code) => Some(Combo::plain(slam_play::input::Input::Key(code))),
            Key::Bound(slot) => settings.key(slot),
        }
    }
}

/// What there is to do at a place of the guide, one after another.
pub(super) const HOW: usize = 3;

/// A place of the guide: its texts are `welcome-guide-<tab>-<name>`, `…-note` and `…-1` to
/// [`HOW`].
#[derive(Clone, Copy, Debug)]
pub(in crate::shell::welcome) struct Place {
    pub(in crate::shell::welcome) name: &'static str,
    pub(in crate::shell::welcome) key: Option<Key>,
}

pub(super) const fn place(name: &'static str) -> Place {
    Place { name, key: None }
}

pub(super) const fn with_key(name: &'static str, key: Key) -> Place {
    Place {
        name,
        key: Some(key),
    }
}

pub(in crate::shell::welcome) struct Tab {
    pub(in crate::shell::welcome) name: &'static str,
    pub(in crate::shell::welcome) scene: Scene,
    pub(in crate::shell::welcome) places: &'static [Place],
}

pub(super) const KEY_F1: u16 = 58;

pub(in crate::shell::welcome) const GUIDE: [Tab; 5] = [
    Tab {
        name: "menu",
        scene: Scene::Menu,
        places: &[
            place("play"),
            with_key("settings", Key::Bound(KeySlot::ToggleSettings)),
            place("music"),
            place("notices"),
        ],
    },
    Tab {
        name: "songs",
        scene: Scene::SongSelect,
        places: &[
            place("list"),
            place("search"),
            place("card"),
            with_key("mods", Key::Fixed(KEY_F1)),
            place("scores"),
        ],
    },
    Tab {
        name: "game",
        scene: Scene::Play,
        places: &[
            place("score"),
            place("errors"),
            place("pause"),
            with_key("practice", Key::Bound(KeySlot::Practice)),
        ],
    },
    Tab {
        name: "options",
        scene: Scene::Settings,
        places: &[
            place("find"),
            place("sections"),
            place("pin"),
            place("reset"),
        ],
    },
    Tab {
        name: "skins",
        scene: Scene::Skins,
        places: &[
            with_key("skin", Key::Bound(KeySlot::NextSkin)),
            place("look"),
            place("profile"),
        ],
    },
];

pub(super) const FEATURES: [(&str, Icon, Scene); 6] = [
    ("pins", Icon::Pin, Scene::Pins),
    ("builder", Icon::Pen, Scene::Builder),
    ("hud", Icon::Layers, Scene::Hud),
    ("practice", Icon::Repeat, Scene::Practice),
    ("presets", Icon::Mods, Scene::Presets),
    ("sounds", Icon::Audio, Scene::Sounds),
];

impl ShellState {
    pub(super) fn guide_blocks(&self, words: &Words, localizer: &Localizer) -> Vec<Block> {
        let tab = &GUIDE[self.welcome.tab];
        let place = tab.places[self.welcome.place];
        let text =
            |part: &str| words.of(&format!("welcome-guide-{}-{}{part}", tab.name, place.name));
        let key = place
            .key
            .and_then(|key| key.combo(&self.settings))
            .map(|combo| {
                let labels = keybinds::key_labels(localizer);
                let name = keybinds::key_text(&labels, keybinds::key_value(Some(combo)));
                let word = if self.welcome.tried {
                    "welcome-guide-tried"
                } else {
                    "welcome-guide-try"
                };
                (name, words.of(word), self.welcome.tried)
            });
        vec![Block::Guide {
            tabs: GUIDE
                .iter()
                .map(|tab| words.of(&format!("welcome-guide-tab-{}", tab.name)))
                .collect(),
            tab: self.welcome.tab,
            scene: tab.scene,
            place: self.welcome.place,
            title: text(""),
            note: text("-note"),
            how: (1..=HOW).map(|i| text(&format!("-{i}"))).collect(),
            key,
        }]
    }
}
