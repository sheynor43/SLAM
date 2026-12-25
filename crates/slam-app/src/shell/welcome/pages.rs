//! What the welcome window's pages say: the texts and values of each step.

use slam_osu::replay::Actions;
use slam_text::Icon;
use slam_ui::i18n::{BUILTIN_LANGUAGES, FluentArgs, Localizer};
use slam_ui::theme::{Animations, ColourScheme};
use slam_ui::welcome::{
    Action, Badge, Block, Choice, Fact, Feature, Frame, Id, Mark, Page, STEPS, Scene, Setting,
    Swatch, Value,
};

use super::super::keybinds;
use super::super::rows::Row;
use super::super::*;
use crate::legal;
use crate::settings::import::{Import, Item, Source};
use crate::settings::{Combo, DrawRate, KeySlot, Settings};

mod guide;
mod ids;
mod import;
mod profiles;

pub(super) use guide::GUIDE;
pub(in crate::shell) use ids::DOCUMENTS_STEP;
pub(super) use ids::{
    DEVICE, DOCUMENT, FOLDER, FULLSCREEN_SIZE, GAME_STEP, GUIDE_STEP, IMPORT_STEP, LANGUAGE, LAZER,
    LEFT_KEY, LOOK_STEP, NOTHING, OWN_STEP, PERFORMANCE, RIGHT_KEY, SCHEME, SCREEN_STEP, SKIN,
    SPORT, STABLE, STANDARD, UI_SLAM, USUAL, key_slot, list_row, scheme_of, slider_row, toggle_row,
};
pub(super) use profiles::{RATES, rate_of, rate_row, set_performance, set_sport};

use guide::FEATURES;
use ids::{
    COLOURS, CURSOR_SIZE, DIM, DISPLAY, DRAW, DRIVER, HINTS, HIT_ANIMATIONS, HITSOUNDS, HUD_SIZE,
    LIGHTING, MASTER, MENU_DRAW, MENU_STYLE, MINIMISE, MOUSE, MUSIC, PAUSE_STYLE, PRACTICE,
    PRECISE, RENDERER, RESULTS_STYLE, SCALE, SCREEN_MODE, SENSITIVITY, SKINS, SOON, SOUNDS, TRAIL,
    WINDOWED_SIZE,
};
use import::grouped;
use profiles::{performs, plays, rate_place};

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
            steps: NAMES
                .map(|name| words.of(&format!("welcome-step-{name}")))
                .into(),
            frame: Frame::Welcome,
            closable: true,
            action: Action::Primary,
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

    /// The window's mode as the page shows it: the one picked, in force or not yet.
    pub(super) fn picked_mode(&self) -> slam_input::WindowMode {
        let settings = self.live_settings();
        let Some(pick) = self.welcome.pick.filter(|pick| pick.id == SCREEN_MODE) else {
            return settings.window.mode;
        };
        let mut settings = settings.clone();
        let choice = slam_ui::settings_screen::RowValue::Choice(pick.option);
        let row = Row::ScreenMode as usize;
        self.rows.apply(&mut settings, row, choice);
        settings.window.mode
    }

    fn screen_blocks(&self, words: &Words, localizer: &Localizer) -> Vec<Block> {
        use slam_input::WindowMode;
        let texts = ListTexts(
            self.rows.labels(localizer),
            self.rows.outside_options(localizer),
        );
        let of = |id| self.stepper(id, String::new(), &texts);
        let size = match self.picked_mode() {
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
}
