//! The pictures of the guide and of the features: the game's own screens, taken from it
//! (`scripts/guide-pictures.py`). The application loads them; here is what they are called
//! and where on them the guide points.

/// What a picture shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Scene {
    #[default]
    Menu,
    SongSelect,
    Play,
    Settings,
    Skins,
    Pins,
    Builder,
    Hud,
    Practice,
    Presets,
    Sounds,
}

/// The pictures' width by their height.
pub(super) const ASPECT: f32 = 16.0 / 9.0;

impl Scene {
    pub const ALL: [Scene; 11] = [
        Scene::Menu,
        Scene::SongSelect,
        Scene::Play,
        Scene::Settings,
        Scene::Skins,
        Scene::Pins,
        Scene::Builder,
        Scene::Hud,
        Scene::Practice,
        Scene::Presets,
        Scene::Sounds,
    ];

    /// The picture's file, without its ending. Two scenes may show one.
    pub fn file(self) -> &'static str {
        match self {
            Scene::Menu => "menu",
            Scene::SongSelect => "songs",
            Scene::Play | Scene::Practice => "game",
            Scene::Settings => "options",
            Scene::Skins => "skins",
            Scene::Pins => "pins",
            Scene::Builder => "builder",
            Scene::Hud => "hud",
            Scene::Presets => "presets",
            Scene::Sounds => "sounds",
        }
    }

    /// The places the guide points at, as parts of the picture's width and height.
    pub fn places(self) -> &'static [[f32; 2]] {
        match self {
            Scene::Menu => &[[0.235, 0.45], [0.60, 0.45], [0.305, 0.032], [0.975, 0.09]],
            Scene::SongSelect => &[
                [0.40, 0.11],
                [0.40, 0.48],
                [0.118, 0.905],
                [0.80, 0.10],
                [0.80, 0.37],
            ],
            Scene::Play => &[[0.80, 0.06], [0.63, 0.955], [0.185, 0.85], [0.50, 0.16]],
            Scene::Settings => &[[0.37, 0.15], [0.06, 0.42], [0.25, 0.73], [0.315, 0.63]],
            Scene::Skins => &[[0.36, 0.53], [0.36, 0.30], [0.36, 0.78]],
            _ => &[],
        }
    }

    /// The part of the picture a wide card shows is centred here, 0 its top and 1 its bottom.
    pub(super) fn focus(self) -> f32 {
        match self {
            Scene::Practice => 1.0,
            Scene::Pins => 0.0,
            Scene::Presets => 0.75,
            Scene::Builder | Scene::Hud => 0.35,
            _ => 0.5,
        }
    }
}
