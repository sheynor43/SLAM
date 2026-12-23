//! The key binding rows of the settings screen: converting inputs, the labels of keys, and
//! what the screen's key actions do to the edited settings (ADR-0049).

use std::sync::Arc;

use slam_input::MouseButton;
use slam_play::input::Input;
use slam_ui::i18n::{FluentArgs, Localizer};
use slam_ui::settings_screen::{KeyLabels, KeyValue, MouseKey, SettingsAction, SettingsScreen};

use super::rows::Row;
use crate::settings::{BINDING_SLOTS, Combo, KeySlot, Mods, Settings};

/// How many scancodes get a label: SDL's scancodes are below 512.
const SCANCODES: usize = 512;

/// The screen's value for a binding slot. A mouse button keeps no modifiers.
pub fn key_value(combo: Option<Combo>) -> KeyValue {
    let Some(Combo { mods, input }) = combo else {
        return KeyValue::Empty;
    };
    match input {
        Input::Key(key) if !mods.is_empty() => KeyValue::Chord {
            mods: mods.bits(),
            key,
        },
        Input::Key(code) => KeyValue::Key(code),
        Input::Mouse(button) => KeyValue::Mouse(match button {
            MouseButton::Left => MouseKey::Left,
            MouseButton::Middle => MouseKey::Middle,
            MouseButton::Right => MouseKey::Right,
            MouseButton::X1 => MouseKey::X1,
            MouseButton::X2 => MouseKey::X2,
        }),
    }
}

/// The hotkey or binding a captured value stands for; `None` for an empty slot.
pub fn combo_of(value: KeyValue) -> Option<Combo> {
    Some(match value {
        KeyValue::Empty => return None,
        KeyValue::Key(code) => Combo::plain(Input::Key(code)),
        KeyValue::Chord { mods, key } => Combo {
            mods: Mods::from_bits(mods),
            input: Input::Key(key),
        },
        KeyValue::Mouse(button) => Combo::plain(Input::Mouse(match button {
            MouseKey::Left => MouseButton::Left,
            MouseKey::Middle => MouseButton::Middle,
            MouseKey::Right => MouseButton::Right,
            MouseKey::X1 => MouseButton::X1,
            MouseKey::X2 => MouseButton::X2,
        })),
    })
}

/// The Fluent key of a named keyboard key.
fn named_key(scancode: u16) -> Option<&'static str> {
    Some(match scancode {
        40 => "key-enter",
        41 => "key-escape",
        42 => "key-backspace",
        43 => "key-tab",
        44 => "key-space",
        45 => "key-minus",
        46 => "key-equals",
        47 => "key-left-bracket",
        48 => "key-right-bracket",
        49 => "key-backslash",
        51 => "key-semicolon",
        52 => "key-apostrophe",
        53 => "key-grave",
        54 => "key-comma",
        55 => "key-period",
        56 => "key-slash",
        57 => "key-caps-lock",
        79 => "key-right",
        80 => "key-left",
        81 => "key-down",
        82 => "key-up",
        224 => "key-left-ctrl",
        225 => "key-left-shift",
        226 => "key-left-alt",
        228 => "key-right-ctrl",
        229 => "key-right-shift",
        230 => "key-right-alt",
        _ => return None,
    })
}

/// The texts of the key rows and of the conflict question, formatted once when the screen
/// is built: letters, digits and function keys are shown as they are, the other named keys
/// and the mouse buttons come from Fluent, and so does the "Key 123" of a scancode without a
/// name.
pub fn key_labels(localizer: &Localizer) -> KeyLabels {
    let text = |key: &str| localizer.format(key, None).into_owned();
    let keys = (0..SCANCODES as u16)
        .map(|code| match code {
            4..=39 | 58..=69 => crate::settings::keys::key_name(code),
            _ => match named_key(code) {
                Some(key) => text(key),
                None => {
                    let mut args = FluentArgs::new();
                    args.set("code", code.to_string());
                    localizer.format("key-unknown", Some(&args)).into_owned()
                }
            },
        })
        .collect();
    KeyLabels {
        empty: text("settings-keybind-empty"),
        prompt: text("settings-keybind-listening"),
        keys,
        mouse: [
            text("key-mouse-left"),
            text("key-mouse-middle"),
            text("key-mouse-right"),
            text("key-mouse-x1"),
            text("key-mouse-x2"),
        ],
        mods: [
            text("key-mod-ctrl"),
            text("key-mod-shift"),
            text("key-mod-alt"),
        ],
        conflict_title: text("settings-keybind-conflict-title"),
        conflict_current: text("settings-keybind-conflict-current"),
        conflict_new: text("settings-keybind-conflict-new"),
        conflict_keep: text("settings-keybind-conflict-keep"),
        conflict_apply: text("settings-keybind-conflict-apply"),
        primary: text("settings-keybind-primary"),
        alternative: text("settings-keybind-alternative"),
        unbind: text("settings-keybind-unbind"),
        esc: text("settings-keybind-hint-esc"),
        cancel: text("settings-keybind-hint-cancel"),
        del: text("settings-keybind-hint-del"),
        clear: text("settings-keybind-hint-clear"),
        page_title: text("settings-keybind-page-title"),
        page_path: text("settings-keybind-page-path"),
        page_placeholder: text("settings-keybind-page-placeholder"),
        tablet_title: text("settings-tablet-page-title"),
        tablet_path: text("settings-tablet-page-path"),
        tablet_placeholder: text("settings-tablet-page-placeholder"),
        design_title: text("settings-design-title"),
        design_subtitle: text("settings-design-subtitle"),
        design_placeholder: text("settings-design-search-placeholder"),
        sounds_title: text("settings-sounds-title"),
        sounds_subtitle: text("settings-sounds-subtitle"),
        sounds_search_placeholder: text("settings-sounds-search-placeholder"),
    }
}

/// What the key bindings page shows besides the keys themselves.
#[derive(Debug)]
pub struct PageTexts {
    /// The nav button's summary: "N actions", then after a line break the conflicts part.
    pub summary: String,
    /// Per screen row: "D is also Right hit" on the later row of two that share a key.
    pub conflicts: Arc<[Box<str>]>,
    /// Per screen row: the lowercased text of its key, which the page's search looks in.
    pub keys: Arc<[Box<str>]>,
}

/// The text of `value` as a plate shows it: modifiers, then the key or mouse button.
pub fn key_text(labels: &KeyLabels, value: KeyValue) -> String {
    let mut text = String::new();
    if let KeyValue::Chord { mods, .. } = value {
        for (bit, prefix) in [KeyValue::CTRL, KeyValue::SHIFT, KeyValue::ALT]
            .into_iter()
            .zip(&labels.mods)
        {
            if mods & bit != 0 {
                text.push_str(prefix);
            }
        }
    }
    match value {
        KeyValue::Empty => text.push_str(&labels.empty),
        KeyValue::Key(code) | KeyValue::Chord { key: code, .. } => {
            text.push_str(labels.keys.get(usize::from(code)).map_or("", |k| k));
        }
        KeyValue::Mouse(button) => text.push_str(&labels.mouse[button.index()]),
    }
    text
}

/// The page's texts for `settings` in the language of `localizer`: the conflicts (a key
/// bound to two actions is marked on the later of them, as the page lists them), the
/// summary of the nav button and the key names the page's search looks in. Allocates: call
/// it when a binding changes.
pub fn page_texts(settings: &Settings, localizer: &Localizer) -> PageTexts {
    let labels = key_labels(localizer);
    let rows = Row::ALL.len();
    let mut conflicts = vec![Box::<str>::from(""); rows];
    let mut keys = vec![Box::<str>::from(""); rows];
    let (mut actions, mut conflict_count) = (0, 0);
    for (row, kind) in Row::ALL.iter().enumerate() {
        let Some(slot) = kind.key_slot() else {
            continue;
        };
        // A second plate is the same action.
        if !matches!(kind, Row::LeftKey2 | Row::RightKey2 | Row::SmokeKey2) {
            actions += 1;
        }
        let combo = settings.key(slot);
        let value = key_value(combo);
        keys[row] = key_text(&labels, value).to_lowercase().into();
        let Some(combo) = combo else {
            continue;
        };
        // The other binding's row: an action's extra slots show with its first.
        let other = settings.key_conflict(slot, combo).and_then(|other| {
            Row::key_row(match other {
                KeySlot::Play(action, n) if n >= BINDING_SLOTS => KeySlot::Play(action, 0),
                other => other,
            })
        });
        if let Some(other) = other
            && other < row
        {
            let mut args = FluentArgs::new();
            args.set("key", key_text(&labels, value));
            args.set(
                "action",
                localizer
                    .format(Row::ALL[other].label_key(), None)
                    .into_owned(),
            );
            conflicts[row] = localizer
                .format("settings-keybind-conflict-line", Some(&args))
                .into_owned()
                .into();
            conflict_count += 1;
        }
    }
    let count = |key: &str, n: usize| {
        let mut args = FluentArgs::new();
        args.set("count", n as i64);
        localizer.format(key, Some(&args)).into_owned()
    };
    let mut summary = count("settings-keys-summary-actions", actions);
    if conflict_count > 0 {
        summary.push_str(" \u{b7} \n");
        summary.push_str(&count("settings-keys-summary-conflicts", conflict_count));
    }
    PageTexts {
        summary,
        conflicts: conflicts.into(),
        keys: keys.into(),
    }
}

/// Shows the bindings of `settings` in every key row of `screen`.
pub fn refresh(screen: &mut SettingsScreen, settings: &Settings) {
    for (row, kind) in Row::ALL.iter().enumerate() {
        if let Some(slot) = kind.key_slot() {
            screen.set_key(row, key_value(settings.key(slot)));
        }
    }
}

/// Does what the screen asked about key bindings to the edited `settings`, and shows the
/// result in the screen. Other actions are not its business.
pub fn apply(screen: &mut SettingsScreen, settings: &mut Settings, action: SettingsAction) {
    match action {
        SettingsAction::KeyCaptured { row, key } => {
            let (Some(slot), Some(combo)) =
                (Row::ALL.get(row).and_then(|r| r.key_slot()), combo_of(key))
            else {
                return;
            };
            // A key the slot may not take leaves it as it was.
            if !Settings::key_allowed(slot, combo) {
                refresh(screen, settings);
                return;
            }
            match settings.key_conflict(slot, combo) {
                None => {
                    settings.bind_key(slot, combo);
                }
                Some(other) => {
                    let other_row = match other {
                        KeySlot::Play(_, n) if n >= BINDING_SLOTS => None,
                        other => Row::key_row(other),
                    };
                    screen.ask_conflict(row, key, other_row);
                }
            }
        }
        SettingsAction::ConflictResolved {
            row,
            key,
            apply: true,
        } => {
            if let (Some(slot), Some(combo)) =
                (Row::ALL.get(row).and_then(|r| r.key_slot()), combo_of(key))
            {
                settings.bind_key(slot, combo);
            }
        }
        SettingsAction::KeyCleared { row } => {
            if let Some(slot) = Row::ALL.get(row).and_then(|r| r.key_slot()) {
                settings.clear_key(slot);
            }
        }
        SettingsAction::Pressed { row } => {
            if Row::ALL.get(row) == Some(&Row::ResetKeys) {
                settings.reset_keys();
            }
        }
        _ => return,
    }
    refresh(screen, settings);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inputs_convert_both_ways() {
        let inputs = [
            Input::Key(29),
            Input::Key(300),
            Input::Mouse(MouseButton::Left),
            Input::Mouse(MouseButton::Middle),
            Input::Mouse(MouseButton::Right),
            Input::Mouse(MouseButton::X1),
            Input::Mouse(MouseButton::X2),
        ];
        for input in inputs {
            let combo = Combo::plain(input);
            assert_eq!(combo_of(key_value(Some(combo))), Some(combo));
        }
        let chord = Combo {
            mods: Mods::CTRL.with(Mods::ALT),
            input: Input::Key(18),
        };
        assert_eq!(
            key_value(Some(chord)),
            KeyValue::Chord {
                mods: KeyValue::CTRL | KeyValue::ALT,
                key: 18
            }
        );
        assert_eq!(combo_of(key_value(Some(chord))), Some(chord));
        assert_eq!(key_value(None), KeyValue::Empty);
        assert_eq!(combo_of(KeyValue::Empty), None);
    }

    fn with_shared_key() -> Settings {
        let mut settings = Settings::default();
        // D is the right button and, again, the FPS counter's hotkey.
        assert!(
            settings
                .input
                .bind(slam_osu::replay::Actions::RIGHT, 0, Input::Key(7))
        );
        settings.hotkeys.toggle_fps = Some(Combo::plain(Input::Key(7)));
        settings
    }

    #[test]
    fn the_page_counts_actions_and_conflicts_in_both_languages() {
        let localizer = Localizer::builtin().unwrap();
        let none = Settings::default();
        localizer.set_language("en").unwrap();
        let clean = page_texts(&none, &localizer);
        // The three gameplay actions with two plates each count once; no conflict part.
        assert_eq!(clean.summary, "15 actions");
        assert!(clean.conflicts.iter().all(|c| c.is_empty()));
        let texts = page_texts(&with_shared_key(), &localizer);
        assert_eq!(texts.summary, "15 actions \u{b7} \n1 conflict");
        // The later row of the two carries the line, naming the earlier one.
        let fps = Row::ToggleFpsKey as usize;
        assert_eq!(&*texts.conflicts[fps], "D is also Right hit");
        assert_eq!(texts.conflicts.iter().filter(|c| !c.is_empty()).count(), 1);
        localizer.set_language("ru").unwrap();
        let ru = page_texts(&with_shared_key(), &localizer);
        assert!(ru.summary.starts_with("15 действий") && ru.summary.contains("1 конфликт"));
        assert!(ru.conflicts[fps].contains("Правый удар"));
        localizer.set_language("en").unwrap();
    }

    #[test]
    fn the_page_keeps_the_lowercased_names_of_the_keys_for_its_search() {
        let localizer = Localizer::builtin().unwrap();
        localizer.set_language("en").unwrap();
        let mut settings = Settings::default();
        settings.hotkeys.toggle_settings = Some(Combo {
            mods: Mods::CTRL.with(Mods::SHIFT),
            input: Input::Key(18),
        });
        let texts = page_texts(&settings, &localizer);
        let at = |row: Row| &*texts.keys[row as usize];
        assert_eq!(at(Row::ToggleSettingsKey), "ctrl+shift+o");
        assert!(at(Row::LeftKey2).contains("mouse") || at(Row::LeftKey2) == "not set");
        // A row that is not a binding has none.
        assert_eq!(at(Row::MasterVolume), "");
    }

    #[test]
    fn a_key_row_page_has_one_nav_row_and_no_binding_row_in_the_list() {
        let settings = Settings::default();
        let rows = super::super::rows::Rows::new(&settings);
        let specs = rows.specs(&settings);
        let screen = SettingsScreen::new(&specs, super::super::rows::SECTIONS);
        let snap = screen.snapshot();
        for (i, row) in Row::ALL.iter().enumerate() {
            let in_list = !snap.hidden[i];
            // Only the nav row stands in the list; the bindings and the reset are the page's.
            assert_eq!(
                row.key_slot().is_some() || *row == Row::ResetKeys,
                specs[i].section == slam_ui::settings_screen::PAGE_SECTION,
                "{row:?}"
            );
            if specs[i].section == slam_ui::settings_screen::PAGE_SECTION {
                assert!(!in_list, "{row:?} is in the list");
            }
        }
        assert!(!snap.hidden[Row::KeyBindings as usize]);
    }

    #[test]
    fn every_key_and_mouse_label_exists_in_both_languages() {
        let localizer = Localizer::builtin().unwrap();
        for language in ["en", "ru"] {
            localizer.set_language(language).unwrap();
            let labels = key_labels(&localizer);
            assert_eq!(labels.keys.len(), SCANCODES);
            let texts = labels.keys.iter().chain(&labels.mouse).chain([
                &labels.empty,
                &labels.prompt,
                &labels.conflict_title,
                &labels.conflict_keep,
                &labels.conflict_apply,
            ]);
            for text in texts {
                // An unknown Fluent key formats as itself.
                assert!(!text.is_empty());
                assert!(
                    !text.starts_with("key-") && !text.starts_with("settings-"),
                    "{language}: {text}"
                );
            }
            // Fluent adds no direction marks around the number.
            assert!(labels.keys[123].contains("123") && !labels.keys[123].contains('\u{2068}'));
        }
        localizer.set_language("en").unwrap();
        let labels = key_labels(&localizer);
        assert_eq!(labels.keys[29], "Z");
        assert_eq!(labels.keys[39], "0");
        assert_eq!(labels.keys[58], "F1");
        assert_eq!(labels.keys[41], "Escape");
        assert_eq!(labels.keys[49], "\\");
        assert_eq!(labels.keys[123], "Key 123");
        assert_eq!(labels.mouse[0], "Mouse left");
    }
}
