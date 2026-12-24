//! What the welcome window's pages say: the texts and values of each step.

use slam_osu::replay::Actions;
use slam_text::Icon;
use slam_ui::i18n::{BUILTIN_LANGUAGES, FluentArgs, Localizer};
use slam_ui::theme::{Animations, ColourScheme};
use slam_ui::welcome::{
    Badge, Block, Choice, Fact, Feature, Id, Mark, Page, STEPS, Scene, Setting, Swatch, Value,
};

use super::super::keybinds;
use super::super::rows::Row;
use super::super::*;
use crate::legal;
use crate::settings::import::{Import, Item, Source};
use crate::settings::{Combo, DrawRate, KeySlot, Settings};

pub(in crate::shell) const DOCUMENTS_STEP: usize = 1;
pub(super) const IMPORT_STEP: usize = 2;
pub(super) const SCREEN_STEP: usize = 3;
pub(super) const OWN_STEP: usize = 4;
pub(super) const GAME_STEP: usize = 5;
pub(super) const LOOK_STEP: usize = 6;
pub(super) const GUIDE_STEP: usize = 7;

pub(super) const FOLDER: Id = 1;
pub(super) const STABLE: Id = 2;
pub(super) const LAZER: Id = 3;
pub(super) const NOTHING: Id = 4;
pub(super) const LEFT_KEY: Id = 5;
pub(super) const RIGHT_KEY: Id = 6;
pub(super) const SKIN: Id = 7;
const SCALE: Id = 10;
const MASTER: Id = 11;
const MUSIC: Id = 12;
const HITSOUNDS: Id = 13;
const MOUSE: Id = 20;
const HINTS: Id = 21;
const PRACTICE: Id = 22;
const DRAW: Id = 14;
const MENU_DRAW: Id = 15;
const HUD_SIZE: Id = 16;
const CURSOR_SIZE: Id = 17;
const DIM: Id = 18;
const SENSITIVITY: Id = 19;
const PRECISE: Id = 23;
const SKINS: Id = 24;
const COLOURS: Id = 25;
const LIGHTING: Id = 26;
const SOUNDS: Id = 27;
const HIT_ANIMATIONS: Id = 28;
const TRAIL: Id = 29;
const SCREEN_MODE: Id = 60;
const DISPLAY: Id = 61;
pub(super) const FULLSCREEN_SIZE: Id = 62;
const WINDOWED_SIZE: Id = 63;
const DRIVER: Id = 64;
const RENDERER: Id = 65;
pub(super) const DEVICE: Id = 66;
const MINIMISE: Id = 67;
pub(super) const UI_SLAM: Id = 70;
const MENU_STYLE: Id = 71;
const PAUSE_STYLE: Id = 72;
const RESULTS_STYLE: Id = 73;
pub(super) const DOCUMENT: Id = 74;
pub(super) const STANDARD: Id = 31;
pub(super) const PERFORMANCE: Id = 32;
pub(super) const USUAL: Id = 33;
pub(super) const SPORT: Id = 34;
/// The first colour scheme; the others follow it.
pub(super) const SCHEME: Id = 40;
/// Of what cannot be chosen.
const SOON: Id = 30;
/// The first language; the others follow it, up to the last id.
pub(super) const LANGUAGE: Id = 100;

pub(super) fn slider_row(id: Id) -> Option<Row> {
    Some(match id {
        SCALE => Row::MenuScale,
        MASTER => Row::MasterVolume,
        MUSIC => Row::MusicVolume,
        HITSOUNDS => Row::HitsoundVolume,
        HUD_SIZE => Row::GameScale,
        CURSOR_SIZE => Row::CursorSize,
        DIM => Row::Dim,
        SENSITIVITY => Row::Sensitivity,
        _ => return None,
    })
}

/// The list that `id` steps through.
pub(super) fn list_row(id: Id) -> Option<Row> {
    Some(match id {
        SCREEN_MODE => Row::ScreenMode,
        DISPLAY => Row::Display,
        FULLSCREEN_SIZE => Row::FullscreenSize,
        WINDOWED_SIZE => Row::WindowedSize,
        DRIVER => Row::VideoDriver,
        RENDERER => Row::Renderer,
        DEVICE => Row::Device,
        MENU_STYLE => Row::MenuStyle,
        PAUSE_STYLE => Row::PauseMenuStyle,
        RESULTS_STYLE => Row::ResultsStyle,
        _ => return None,
    })
}

pub(super) fn toggle_row(id: Id) -> Option<Row> {
    Some(match id {
        MOUSE => Row::MouseButtons,
        HINTS => Row::ShowHotkeyHints,
        PRACTICE => Row::Practice,
        PRECISE => Row::HighPrecisionMouse,
        SKINS => Row::BeatmapSkins,
        COLOURS => Row::BeatmapColours,
        LIGHTING => Row::HitLighting,
        HIT_ANIMATIONS => Row::HitAnimations,
        TRAIL => Row::CursorTrail,
        SOUNDS => Row::BeatmapHitsounds,
        MINIMISE => Row::MinimiseOnFocusLoss,
        _ => return None,
    })
}

pub(super) fn key_slot(id: Id) -> Option<KeySlot> {
    match id {
        LEFT_KEY => Some(KeySlot::Play(Actions::LEFT, 0)),
        RIGHT_KEY => Some(KeySlot::Play(Actions::RIGHT, 0)),
        _ => None,
    }
}

pub(super) fn scheme_of(id: Id) -> Option<ColourScheme> {
    let index = usize::from(id.checked_sub(SCHEME)?);
    ColourScheme::ALL.get(index).copied()
}

/// The frame rates of the window's sliders, evenly apart; 0 is without a limit. The
/// settings take any other.
pub(super) const RATES: [f64; 12] = [
    60.0, 120.0, 144.0, 165.0, 240.0, 360.0, 480.0, 1000.0, 2000.0, 4000.0, 8000.0, 0.0,
];

pub(super) fn rate_row(id: Id) -> Option<Row> {
    match id {
        DRAW => Some(Row::DrawHz),
        MENU_DRAW => Some(Row::MenuDrawHz),
        _ => None,
    }
}

pub(super) fn rate_of(row: Row, settings: &Settings) -> f64 {
    let rate = match row {
        Row::DrawHz => settings.frame.draw,
        _ => settings.frame.menu_draw,
    };
    match rate {
        DrawRate::Unlimited => 0.0,
        DrawRate::Hz(hz) => hz,
    }
}

/// Where `hz` is among [`RATES`], 0 to 1; one between two of them is between their places.
fn rate_place(hz: f64) -> f32 {
    let last = RATES.len() - 1;
    if hz <= 0.0 {
        return 1.0;
    }
    let limits = &RATES[..last];
    let above = limits.partition_point(|rate| *rate < hz);
    let at = match above {
        0 => 0.0,
        n if n == limits.len() => (n - 1) as f64,
        n => (n - 1) as f64 + (hz - limits[n - 1]) / (limits[n] - limits[n - 1]),
    };
    (at / last as f64) as f32
}

/// The settings the performance mode turns off, and the standard one puts to their defaults:
/// what the interface moves, blurs and lets glow, and the HUD's counting. The skin, the
/// judgements and the frame limits are not its business.
pub(super) fn set_performance(settings: &mut Settings, on: bool) {
    let usual = Settings::default();
    let general = &mut settings.general;
    general.animations = if on {
        Animations::Off
    } else {
        usual.general.animations
    };
    for (setting, usual) in [
        (&mut general.effects, usual.general.effects),
        (
            &mut general.parallax_enabled,
            usual.general.parallax_enabled,
        ),
        (&mut general.blur, usual.general.blur),
        (&mut general.shadows, usual.general.shadows),
        (&mut general.cursor_trail, usual.general.cursor_trail),
        (&mut general.cursor_ripple, usual.general.cursor_ripple),
        (
            &mut settings.gameplay.hud_animations,
            usual.gameplay.hud_animations,
        ),
    ] {
        *setting = !on && usual;
    }
}

/// Whether `settings` are as [`set_performance`] leaves them.
fn performs(settings: &Settings, on: bool) -> bool {
    let mut set = settings.clone();
    set_performance(&mut set, on);
    set == *settings
}

/// The two profiles of the play's settings. `sport`: a black background and nothing that
/// takes the eyes off the objects, or that the player did not mean to press; otherwise all of
/// it as SLAM comes. Sizes, the skin, the keys and the mouse's precision are the player's own.
pub(super) fn set_sport(settings: &mut Settings, sport: bool) {
    let usual = Settings::default().gameplay;
    let play = &mut settings.gameplay;
    play.dim = if sport { 1.0 } else { usual.dim };
    for (setting, usual) in [
        (&mut play.mouse_buttons, usual.mouse_buttons),
        (&mut play.beatmap_skins, usual.beatmap_skins),
        (&mut play.beatmap_colours, usual.beatmap_colours),
        (&mut play.beatmap_hitsounds, usual.beatmap_hitsounds),
        (&mut play.hit_lighting, usual.hit_lighting),
        (&mut play.hit_animations, usual.hit_animations),
        (&mut play.cursor_trail, usual.cursor_trail),
        (&mut play.combo_bursts, usual.combo_bursts),
        (&mut play.countdown, usual.countdown),
        (&mut play.restart_animation, usual.restart_animation),
        (&mut play.cursor_ripple, usual.cursor_ripple),
        (&mut play.snaking_in, usual.snaking_in),
        (&mut play.snaking_out, usual.snaking_out),
    ] {
        *setting = !sport && usual;
    }
}

/// Whether `settings` are as [`set_sport`] leaves them.
fn plays(settings: &Settings, sport: bool) -> bool {
    let mut set = settings.clone();
    set_sport(&mut set, sport);
    set == *settings
}

/// A key the guide names.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Key {
    /// Always this one.
    Fixed(u16),
    /// As the player bound it.
    Bound(KeySlot),
}

impl Key {
    pub(super) fn combo(self, settings: &Settings) -> Option<Combo> {
        match self {
            Key::Fixed(code) => Some(Combo::plain(slam_play::input::Input::Key(code))),
            Key::Bound(slot) => settings.key(slot),
        }
    }
}

/// What there is to do at a place of the guide, one after another.
const HOW: usize = 3;

/// A place of the guide: its texts are `welcome-guide-<tab>-<name>`, `…-note` and `…-1` to
/// [`HOW`].
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    pub(super) name: &'static str,
    pub(super) key: Option<Key>,
}

const fn place(name: &'static str) -> Place {
    Place { name, key: None }
}

const fn with_key(name: &'static str, key: Key) -> Place {
    Place {
        name,
        key: Some(key),
    }
}

pub(super) struct Tab {
    pub(super) name: &'static str,
    pub(super) scene: Scene,
    pub(super) places: &'static [Place],
}

const KEY_F1: u16 = 58;

pub(super) const GUIDE: [Tab; 5] = [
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

const FEATURES: [(&str, Icon, Scene); 6] = [
    ("pins", Icon::Pin, Scene::Pins),
    ("builder", Icon::Pen, Scene::Builder),
    ("hud", Icon::Layers, Scene::Hud),
    ("practice", Icon::Repeat, Scene::Practice),
    ("presets", Icon::Mods, Scene::Presets),
    ("sounds", Icon::Audio, Scene::Sounds),
];

/// The rows' texts and the options of the lists the system fills.
struct ListTexts(
    slam_ui::settings_screen::SettingsLabels,
    Vec<(usize, Vec<String>)>,
);

impl ListTexts {
    fn option(&self, row: Row, at: usize, state: &ShellState) -> String {
        if matches!(row, Row::FullscreenSize | Row::WindowedSize) {
            return state
                .rows
                .size_text(row, at, state.live_settings())
                .unwrap_or_else(|| {
                    // The display's own size.
                    self.0.rows[Row::Device as usize]
                        .options
                        .first()
                        .cloned()
                        .unwrap_or_default()
                });
        }
        let outside = self.1.iter().find(|(r, _)| *r == row as usize);
        let options = outside.map_or(&self.0.rows[row as usize].options, |(_, texts)| texts);
        options.get(at).cloned().unwrap_or_default()
    }
}

/// The texts' source.
struct Words<'a>(&'a Localizer);

impl Words<'_> {
    fn of(&self, key: &str) -> String {
        self.0.format(key, None).into_owned()
    }

    fn with(&self, key: &str, name: &'static str, value: impl Into<String>) -> String {
        let mut args = FluentArgs::new();
        args.set(name, value.into());
        self.0.format(key, Some(&args)).into_owned()
    }
}

impl ShellState {
    /// The page of the step the player is on. Allocates.
    pub(super) fn welcome_page(&self, localizer: &Localizer) -> Page {
        let words = Words(localizer);
        let step = self.welcome.step;
        const NAMES: [&str; STEPS] = [
            "language",
            "documents",
            "import",
            "screen",
            "own",
            "game",
            "look",
            "guide",
            "features",
        ];
        let blocks = match step {
            0 => self.language_blocks(&words),
            DOCUMENTS_STEP => self.document_blocks(&words),
            IMPORT_STEP => self.import_blocks(&words),
            SCREEN_STEP => self.screen_blocks(&words, localizer),
            OWN_STEP => self.own_blocks(&words, localizer),
            GAME_STEP => self.game_blocks(&words),
            LOOK_STEP => self.look_blocks(&words),
            GUIDE_STEP => self.guide_blocks(&words, localizer),
            _ => vec![Block::Features(
                FEATURES
                    .iter()
                    .map(|(name, icon, scene)| Feature {
                        icon: *icon,
                        title: words.of(&format!("welcome-feature-{name}")),
                        note: words.of(&format!("welcome-feature-{name}-note")),
                        place: words.of(&format!("welcome-feature-{name}-place")),
                        scene: *scene,
                    })
                    .collect(),
                self.welcome.feature.min(FEATURES.len() - 1),
            )],
        };
        let takes = self.welcome.source.is_some()
            && self.welcome.source != self.welcome.imported
            && step == IMPORT_STEP;
        Page {
            step,
            steps: NAMES.map(|name| words.of(&format!("welcome-step-{name}"))),
            subtitle: words.of("welcome-subtitle"),
            again: words.of("welcome-again"),
            title: words.of(&format!("welcome-title-{}", NAMES[step])),
            lead: words.of(&format!("welcome-lead-{}", NAMES[step])),
            blocks,
            skip: words.of("welcome-skip"),
            back: words.of("welcome-back"),
            next: words.of(if takes {
                "welcome-import-button"
            } else if step == DOCUMENTS_STEP && !self.legal_accepted() {
                "welcome-accept"
            } else if step + 1 == STEPS {
                "welcome-done"
            } else {
                "welcome-next"
            }),
        }
    }

    fn slider(&self, id: Id, label: String, note: String) -> Setting {
        let (min, max, _, value) = slider_row(id)
            .and_then(|row| self.rows.slider_of(row, self.live_settings()))
            .unwrap_or((0.0, 1.0, 1.0, 0.0));
        let text = match id {
            CURSOR_SIZE => format!("{:.0}%", value * 100.0),
            SENSITIVITY => format!("{value:.2}×"),
            _ => format!("{value:.0}%"),
        };
        Setting {
            id,
            label,
            note,
            value: Value::Slider(((value - min) / (max - min)) as f32, text),
        }
    }

    fn toggle(&self, id: Id, words: &Words, name: &str) -> Setting {
        Setting {
            note: words.of(&format!("welcome-{name}-note")),
            ..self.plain_toggle(id, words, name)
        }
    }

    /// A toggle whose name says it all.
    fn plain_toggle(&self, id: Id, words: &Words, name: &str) -> Setting {
        Setting {
            id,
            label: words.of(&format!("welcome-{name}")),
            note: String::new(),
            value: Value::Toggle(
                toggle_row(id)
                    .and_then(|row| self.rows.toggle_of(row, self.live_settings()))
                    .unwrap_or(false),
            ),
        }
    }

    fn language_blocks(&self, words: &Words) -> Vec<Block> {
        let chosen = self.live_settings().general.language.as_deref();
        let chosen = chosen.unwrap_or(slam_ui::i18n::FALLBACK_LANGUAGE);
        let languages = BUILTIN_LANGUAGES
            .iter()
            .enumerate()
            .map(|(i, language)| {
                let tag = language.langid;
                Choice {
                    id: LANGUAGE + i as Id,
                    mark: Mark::Text(tag.to_uppercase()),
                    title: words.of(&format!("welcome-language-{tag}")),
                    note: words.of(&format!("welcome-language-{tag}-note")),
                    badge: Badge::None,
                    selected: tag == chosen,
                    enabled: true,
                }
            })
            .collect();
        let sets = self.song_select.list().sets.len();
        let known = !self.songs_folder.is_empty();
        let place = if known {
            self.songs_folder.to_string()
        } else {
            words.of("welcome-folder-none")
        };
        let note = if known {
            words.with("welcome-folder-sets", "count", grouped(sets))
        } else {
            words.of("welcome-folder-none-note")
        };
        let badge = if known {
            Badge::Good(words.of("welcome-folder-found"))
        } else {
            Badge::None
        };
        let button = words.of(if known {
            "welcome-folder-other"
        } else {
            "welcome-folder-choose"
        });
        vec![
            Block::Caption(words.of("welcome-language"), Badge::None),
            Block::Choices(languages),
            Block::Caption(words.of("welcome-ui"), Badge::None),
            Block::Choices(vec![
                Choice {
                    id: UI_SLAM,
                    mark: Mark::Text("S".into()),
                    title: words.of("settings-option-ui-style-slam"),
                    note: words.of("welcome-ui-slam-note"),
                    badge: Badge::None,
                    selected: true,
                    enabled: true,
                },
                Choice {
                    id: SOON,
                    mark: Mark::Text("st".into()),
                    title: words.of("settings-option-ui-style-stable"),
                    note: words.of("welcome-ui-stable-note"),
                    badge: Badge::Quiet(words.of("welcome-soon")),
                    ..Choice::default()
                },
            ]),
            Block::Caption(words.of("welcome-scale"), Badge::None),
            Block::Settings(vec![(
                String::new(),
                vec![self.slider(
                    SCALE,
                    words.of("settings-general-menu-scale"),
                    words.of("welcome-scale-note"),
                )],
            )]),
            Block::Caption(words.of("welcome-folder"), Badge::None),
            Block::Place(Icon::Library, place, note, badge, (FOLDER, button)),
        ]
    }

    /// Whether the documents of now were accepted.
    fn legal_accepted(&self) -> bool {
        self.live_settings().general.legal_accepted >= legal::VERSION
    }

    fn document_blocks(&self, words: &Words) -> Vec<Block> {
        let language = self.live_settings().general.language.as_deref();
        let language = language.unwrap_or(slam_ui::i18n::FALLBACK_LANGUAGE);
        let document = legal::Document::ALL[self.welcome.document];
        let sections = legal::sections(document.text(language));
        let section = self.welcome.section.min(sections.len().saturating_sub(1));
        let text = sections.get(section).map_or(Vec::new(), |section| {
            let text = section.text.iter();
            text.map(|p| (p.item, p.text.replace("**", ""))).collect()
        });
        vec![Block::Document {
            tabs: vec![
                words.of("welcome-document-privacy"),
                words.of("welcome-document-agreement"),
            ],
            tab: self.welcome.document,
            sections: sections.iter().map(|s| s.heading.to_owned()).collect(),
            section,
            text,
            open: (DOCUMENT, words.of("welcome-document-open")),
        }]
    }

    fn import_blocks(&self, words: &Words) -> Vec<Block> {
        let side = &self.welcome;
        let source = |id, source: Source, mark: &str, name: &str| {
            let games = side.games.as_ref();
            let folder = games.and_then(|games| {
                games.of(source)?;
                match source {
                    Source::Stable => games.found.stable.as_deref(),
                    Source::Lazer => games.found.lazer.as_deref(),
                }
            });
            let badge = if side.imported == Some(source) {
                Badge::Good(words.of("welcome-import-done"))
            } else if folder.is_some() {
                Badge::Good(words.of("welcome-import-found"))
            } else if games.is_some() {
                Badge::Quiet(words.of("welcome-import-missing"))
            } else {
                Badge::None
            };
            Choice {
                id,
                mark: Mark::Text(mark.into()),
                title: words.of(&format!("welcome-import-{name}")),
                note: folder.map_or_else(
                    || words.of("welcome-import-missing-note"),
                    |folder| folder.display().to_string(),
                ),
                badge,
                selected: side.source == Some(source),
                enabled: folder.is_some(),
            }
        };
        let nothing = Choice {
            id: NOTHING,
            mark: Mark::Text("—".into()),
            title: words.of("welcome-import-nothing"),
            note: words.of("welcome-import-nothing-note"),
            badge: Badge::None,
            selected: side.source.is_none(),
            enabled: true,
        };
        let library = Choice {
            id: SOON,
            mark: Mark::Icon(Icon::Library),
            title: words.of("welcome-import-library"),
            note: words.of("welcome-import-library-note"),
            badge: Badge::Quiet(words.of("welcome-soon")),
            ..Choice::default()
        };
        vec![
            Block::Import(
                vec![
                    source(STABLE, Source::Stable, "S", "stable"),
                    source(LAZER, Source::Lazer, "L", "lazer"),
                    nothing,
                ],
                words.of("welcome-import-changes"),
                self.import_facts(words),
            ),
            Block::Choices(vec![library]),
        ]
    }

    /// What the game chosen brings: what it has, and what stays SLAM's own and why.
    fn import_facts(&self, words: &Words) -> Vec<Fact> {
        let side = &self.welcome;
        let import = side
            .source
            .and_then(|source| side.games.as_ref()?.of(source).cloned());
        let Some(mut import) = import else {
            return vec![Fact {
                changes: false,
                name: words.of("welcome-import-no-changes"),
                value: String::new(),
            }];
        };
        self.keep_known_skin(&mut import);
        let mut facts: Vec<Fact> = Item::ALL
            .into_iter()
            .filter_map(|item| {
                let name = words.of(item_key(item));
                if import.has(item) {
                    let default = item == Item::Skin && import.skin == Some(None);
                    let value = if default {
                        words.of("settings-option-default-skin")
                    } else if let Some(on) = switch_of(item, &import) {
                        words.of(if on {
                            "toolbar-value-on"
                        } else {
                            "toolbar-value-off"
                        })
                    } else {
                        import.text(item).unwrap_or_default()
                    };
                    return Some(Fact {
                        changes: true,
                        name,
                        value,
                    });
                }
                // Lazer keeps these in its database.
                (side.source == Some(Source::Lazer) && matches!(item, Item::Keys | Item::Skin))
                    .then(|| Fact {
                        changes: false,
                        name,
                        value: words.of("welcome-import-unread"),
                    })
            })
            .collect();
        facts.push(Fact {
            changes: false,
            name: words.of("welcome-item-offset"),
            value: words.of("welcome-item-offset-note"),
        });
        facts
    }

    /// The list `id` as a stepper: its option as picked, or as the settings have it. `None`
    /// when there is nothing to choose between.
    fn stepper(&self, id: Id, note: String, texts: &ListTexts) -> Option<Setting> {
        let row = list_row(id)?;
        let (count, now) = self.rows.list_of(row, self.live_settings())?;
        if count < 2 {
            return None;
        }
        let at = match self.welcome.pick {
            Some(pick) if pick.id == id => pick.option,
            _ => now,
        };
        Some(Setting {
            id,
            label: texts.0.rows[row as usize].label.clone(),
            note,
            value: Value::Stepper(texts.option(row, at, self)),
        })
    }

    fn screen_blocks(&self, words: &Words, localizer: &Localizer) -> Vec<Block> {
        use slam_input::WindowMode;
        let texts = ListTexts(
            self.rows.labels(localizer),
            self.rows.outside_options(localizer),
        );
        let of = |id| self.stepper(id, String::new(), &texts);
        let size = match self.live_settings().window.mode {
            WindowMode::Fullscreen => of(FULLSCREEN_SIZE),
            WindowMode::Windowed => of(WINDOWED_SIZE),
            _ => None,
        };
        let screen = [of(SCREEN_MODE), size, of(DISPLAY)];
        // One system has the drivers, the other the renderers.
        let driver = if cfg!(windows) { RENDERER } else { DRIVER };
        let after = words.of("welcome-next-start");
        let other = [of(DEVICE), self.stepper(driver, after, &texts)];
        let mut blocks = vec![Block::Settings(vec![
            (
                words.of("welcome-screen"),
                screen.into_iter().flatten().collect(),
            ),
            (
                words.of("welcome-sound"),
                other.into_iter().flatten().collect(),
            ),
        ])];
        blocks.push(Block::Settings(vec![(
            String::new(),
            vec![self.toggle(MINIMISE, words, "minimise")],
        )]));
        blocks.push(Block::Caption(words.of("welcome-looks"), Badge::None));
        let looks = [MENU_STYLE, PAUSE_STYLE, RESULTS_STYLE].map(of);
        let card = |look| (String::new(), vec![look]);
        blocks.push(Block::Settings(
            looks.into_iter().flatten().map(card).collect(),
        ));
        blocks
    }

    fn own_blocks(&self, words: &Words, localizer: &Localizer) -> Vec<Block> {
        let settings = self.live_settings();
        let labels = keybinds::key_labels(localizer);
        let key = |id: Id| {
            let combo = key_slot(id).and_then(|slot| settings.key(slot));
            let text = if self.welcome.waiting == key_slot(id) {
                words.of("welcome-key-press")
            } else {
                keybinds::key_text(&labels, keybinds::key_value(combo))
            };
            (id, text)
        };
        let waiting = [LEFT_KEY, RIGHT_KEY]
            .into_iter()
            .find(|id| self.welcome.waiting.is_some() && self.welcome.waiting == key_slot(*id));
        let refused = self
            .welcome
            .refused
            .and_then(Row::key_row)
            .map(|row| words.of(Row::ALL[row].label_key()));
        let (_, at) = self.rows.skin_choice(settings);
        let skin = at
            .checked_sub(1)
            .and_then(|i| self.rows.skins().get(i))
            .cloned()
            .unwrap_or_else(|| words.of("settings-option-default-skin"));
        let volume = |id, name: &str| {
            self.slider(
                id,
                words.of(&format!("welcome-volume-{name}")),
                String::new(),
            )
        };
        let judging = |name: &str, selected| Choice {
            id: SOON,
            title: words.of(&format!("welcome-rules-{name}")),
            note: words.of(&format!("welcome-rules-{name}-note")),
            selected,
            ..Choice::default()
        };
        vec![
            Block::Settings(vec![
                (
                    words.of("welcome-volume"),
                    vec![
                        volume(MASTER, "master"),
                        volume(MUSIC, "music"),
                        volume(HITSOUNDS, "hitsounds"),
                    ],
                ),
                (
                    words.of("welcome-skin-keys"),
                    vec![
                        Setting {
                            id: SKIN,
                            label: words.of("welcome-skin"),
                            note: String::new(),
                            value: Value::Stepper(skin),
                        },
                        Setting {
                            id: LEFT_KEY,
                            label: words.of("welcome-keys"),
                            note: refused.map_or_else(
                                || words.of("welcome-keys-note"),
                                |name| words.with("welcome-keys-taken", "name", name),
                            ),
                            value: Value::Keys(vec![key(LEFT_KEY), key(RIGHT_KEY)], waiting),
                        },
                    ],
                ),
            ]),
            Block::Settings(vec![(
                String::new(),
                vec![
                    self.toggle(HINTS, words, "hints"),
                    self.toggle(PRACTICE, words, "practice"),
                ],
            )]),
            Block::Caption(
                words.of("welcome-rules"),
                Badge::Quiet(words.of("welcome-soon")),
            ),
            Block::Choices(vec![judging("lazer", true), judging("stable", false)]),
        ]
    }

    fn game_blocks(&self, words: &Words) -> Vec<Block> {
        let settings = self.live_settings();
        let profile = |id, name: &str, icon| Choice {
            id,
            mark: Mark::Icon(icon),
            title: words.of(&format!("welcome-profile-{name}")),
            note: words.of(&format!("welcome-profile-{name}-note")),
            badge: Badge::None,
            selected: plays(settings, id == SPORT),
            enabled: true,
        };
        let size = |id, name: &str| {
            let label = words.of(&format!("welcome-{name}"));
            self.slider(id, label, String::new())
        };
        let mut mouse = vec![self.toggle(PRECISE, words, "precise")];
        if settings.input.high_precision_mouse {
            mouse.push(size(SENSITIVITY, "item-sensitivity"));
        }
        mouse.push(self.toggle(MOUSE, words, "mouse"));
        vec![
            Block::Caption(words.of("welcome-profile"), Badge::None),
            Block::Choices(vec![
                profile(USUAL, "usual", Icon::Mods),
                profile(SPORT, "sport", Icon::Power),
            ]),
            Block::Settings(vec![
                (
                    words.of("welcome-sizes"),
                    vec![
                        size(HUD_SIZE, "hud-size"),
                        size(CURSOR_SIZE, "item-cursor"),
                        size(DIM, "item-dim"),
                    ],
                ),
                (words.of("welcome-mouse-card"), mouse),
            ]),
            // Named so that they need no note: three cards of them fit.
            Block::Settings(
                [
                    [(SKINS, "map-skins"), (COLOURS, "map-colours")],
                    [(SOUNDS, "map-sounds"), (LIGHTING, "lighting")],
                    [(HIT_ANIMATIONS, "hit-animations"), (TRAIL, "trail")],
                ]
                .map(|card| {
                    let toggles = card.map(|(id, name)| self.plain_toggle(id, words, name));
                    (String::new(), toggles.into())
                })
                .into(),
            ),
        ]
    }

    fn look_blocks(&self, words: &Words) -> Vec<Block> {
        let settings = self.live_settings();
        let schemes = ColourScheme::ALL
            .into_iter()
            .enumerate()
            .map(|(i, scheme)| Swatch {
                id: SCHEME + i as Id,
                name: words.of(scheme.label_key()),
                colours: scheme.swatch(),
                selected: scheme == settings.general.colour_scheme,
            })
            .collect();
        let mode = |id, name: &str, icon| Choice {
            id,
            mark: Mark::Icon(icon),
            title: words.of(&format!("welcome-mode-{name}")),
            note: words.of(&format!("welcome-mode-{name}-note")),
            badge: Badge::None,
            selected: performs(settings, id == PERFORMANCE),
            enabled: true,
        };
        let rate = |id: Id, name: &str| {
            let hz = rate_row(id).map_or(0.0, |row| rate_of(row, settings));
            let text = if hz <= 0.0 {
                words.of("settings-rate-infinity")
            } else {
                format!("{hz:.0}")
            };
            Setting {
                id,
                label: words.of(&format!("welcome-rate-{name}")),
                note: String::new(),
                value: Value::Slider(rate_place(hz), text),
            }
        };
        vec![
            Block::Caption(words.of("welcome-scheme"), Badge::None),
            Block::Swatches(schemes),
            Block::Caption(words.of("welcome-mode"), Badge::None),
            Block::Choices(vec![
                mode(STANDARD, "standard", Icon::Mods),
                mode(PERFORMANCE, "performance", Icon::Power),
            ]),
            Block::Caption(words.of("welcome-rate"), Badge::None),
            Block::Settings(vec![
                (String::new(), vec![rate(DRAW, "play")]),
                (String::new(), vec![rate(MENU_DRAW, "menu")]),
            ]),
        ]
    }

    fn guide_blocks(&self, words: &Words, localizer: &Localizer) -> Vec<Block> {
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

/// What `import` puts a switch to; `None` for what is not one, or is several.
fn switch_of(item: Item, import: &Import) -> Option<bool> {
    match item {
        Item::MouseButtons => import.mouse_buttons,
        Item::BeatmapSkins => import.beatmap_skins,
        Item::Snaking => import.snaking_in,
        Item::HitLighting => import.hit_lighting,
        Item::KeyOverlay => import.key_overlay,
        _ => None,
    }
}

fn item_key(item: Item) -> &'static str {
    match item {
        Item::Volume => "welcome-volume",
        Item::Keys => "welcome-keys",
        Item::MouseButtons => "welcome-mouse",
        Item::Sensitivity => "welcome-item-sensitivity",
        Item::Dim => "welcome-item-dim",
        Item::CursorSize => "welcome-item-cursor",
        Item::Skin => "welcome-skin",
        Item::BeatmapSkins => "welcome-item-beatmap-skins",
        Item::Snaking => "welcome-item-snaking",
        Item::HitLighting => "welcome-item-lighting",
        Item::KeyOverlay => "welcome-item-key-overlay",
    }
}

/// `n` with a thin gap between the thousands.
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3 * 2);
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push('\u{a0}');
        }
        text.push(digit);
    }
    text
}
