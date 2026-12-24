//! The pictures of the guide and of the features: the game's own screens, taken from it
//! (`scripts/guide-pictures.py`). The application loads them; here is what they are called
//! and where on them what the guide shows is.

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

    /// The places the guide shows, one after another: left, top, width and height as parts
    /// of the picture's.
    pub fn places(self) -> &'static [[f32; 4]] {
        match self {
            Scene::Menu => &[
                [0.372, 0.405, 0.396, 0.195],
                [0.297, 0.449, 0.076, 0.106],
                [0.404, 0.002, 0.205, 0.040],
                [0.976, 0.004, 0.023, 0.034],
            ],
            Scene::SongSelect => &[
                [0.630, 0.124, 0.370, 0.625],
                [0.630, 0.047, 0.370, 0.077],
                [0.006, 0.047, 0.308, 0.240],
                [0.047, 0.955, 0.070, 0.038],
                [0.006, 0.289, 0.308, 0.088],
            ],
            Scene::Play => &[
                [0.857, 0.003, 0.143, 0.107],
                [0.411, 0.975, 0.180, 0.025],
                [0.0, 0.0, 1.0, 1.0],
                [0.187, 0.830, 0.628, 0.146],
            ],
            Scene::Settings => &[
                [0.048, 0.084, 0.210, 0.038],
                [0.006, 0.083, 0.024, 0.475],
                [0.050, 0.469, 0.205, 0.071],
                [0.050, 0.432, 0.205, 0.038],
            ],
            Scene::Skins => &[
                [0.050, 0.306, 0.205, 0.068],
                [0.050, 0.204, 0.205, 0.102],
                [0.050, 0.469, 0.205, 0.069],
            ],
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
