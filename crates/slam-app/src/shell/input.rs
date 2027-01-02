//! Keys and the pointer: which key means what on each screen, the modifiers held and
//! the hotkeys.

use super::*;

// USB HID usage ids, as `SDL_Scancode`.
pub(super) const KEY_ENTER: u16 = 40;

pub(super) const KEY_ESCAPE: u16 = 41;

pub(super) const KEY_A: u16 = 4;

pub(super) const KEY_C: u16 = 6;

pub(super) const KEY_F: u16 = 9;

pub(super) const KEY_R: u16 = 21;

pub(super) const KEY_V: u16 = 25;

pub(super) const KEY_X: u16 = 27;

pub(super) const KEY_BACKSPACE: u16 = 42;

/// F1, the default of the mods' key: for the tests.
#[cfg(test)]
pub(super) const KEY_F1: u16 = 58;

pub(super) const KEY_F3: u16 = 60;

/// F10, with Shift the menu key's chord; and the menu key itself.
pub(super) const KEY_F10: u16 = 67;

pub(super) const KEY_APPLICATION: u16 = 101;

pub(super) const KEY_F4: u16 = 61;

pub(super) const KEY_F5: u16 = 62;

pub(super) const KEY_TAB: u16 = 43;

pub(super) const KEY_SPACE: u16 = 44;

pub(super) const KEY_HOME: u16 = 74;

pub(super) const KEY_DELETE: u16 = 76;

pub(super) const KEY_PAGE_UP: u16 = 75;

pub(super) const KEY_END: u16 = 77;

pub(super) const KEY_PAGE_DOWN: u16 = 78;

pub(super) const KEY_RIGHT: u16 = 79;

pub(super) const KEY_LEFT: u16 = 80;

pub(super) const KEY_DOWN: u16 = 81;

pub(super) const KEY_UP: u16 = 82;

pub(super) const KEY_KEYPAD_ENTER: u16 = 88;

pub(super) const KEY_LEFT_CTRL: u16 = 224;

pub(super) const KEY_LEFT_SHIFT: u16 = 225;

pub(super) const KEY_LEFT_ALT: u16 = 226;

pub(super) const KEY_RIGHT_CTRL: u16 = 228;

pub(super) const KEY_RIGHT_SHIFT: u16 = 229;

pub(super) const KEY_RIGHT_ALT: u16 = 230;

/// The keys of the mod select's hotkeys, by key row, as lazer's sequential hotkey handler maps
/// them: the top letter row is the first column, the home row the second (the third column,
/// conversion, has none). Keys are USB HID scancodes.
pub(super) const MOD_HOTKEY_ROWS: [&[u16]; 3] = [
    // Q W E R T Y U I O P
    &[20, 26, 8, 21, 23, 28, 24, 12, 18, 19],
    // A S D F G H J K L
    &[4, 22, 7, 9, 10, 11, 13, 14, 15],
    // Z X C V B N M
    &[29, 27, 6, 25, 5, 17, 16],
];

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Overlays/Mods/Input/ClassicModHotkeyHandler.cs (mod_type_lookup)
/// Stable's mod keys (ADR-0155): Q W E, A S D F G, Z V; a key of two mods steps between
/// them.
pub(super) const CLASSIC_MOD_HOTKEYS: [(u16, &[&str]); 10] = [
    (20, &["EZ"]),
    (26, &["NF"]),
    (8, &["HT", "DC"]),
    (4, &["HR"]),
    (22, &["SD", "PF"]),
    (7, &["DT", "NC"]),
    (9, &["HD", "TC"]),
    (10, &["FL", "BL"]),
    (29, &["RX"]),
    (25, &["AT", "CN"]),
];

pub(super) fn mod_hotkey(scancode: u16) -> Option<SongSelectInput> {
    MOD_HOTKEY_ROWS
        .iter()
        .enumerate()
        .find_map(|(column, row)| {
            let index = row.iter().position(|&key| key == scancode)?;
            Some(SongSelectInput::ModHotkey { column, index })
        })
}

impl ShellState {
    /// The pointer's last position in window points.
    pub fn cursor_points(&self) -> [f32; 2] {
        self.cursor.map(|c| c / self.pixels_per_point)
    }

    /// Follows the pointer and the modifier keys while the play has the input, so that the
    /// screen under it knows where they are when the play goes.
    pub fn follow_pointer(&mut self, events: &[InputEvent]) {
        for event in events {
            self.track_modifiers(event.kind);
            if let InputKind::MouseMove { x, y } = event.kind {
                self.cursor = [x * self.pixels_per_point, y * self.pixels_per_point];
            }
        }
    }

    /// Watches for the hotkeys of the whole window while the play has the input: they
    /// reach the play too, which has no binding on them (ADR-0060).
    pub fn watch_hotkeys(&mut self, events: &[InputEvent], now_ns: u64) {
        for event in events {
            let up = match event.kind {
                InputKind::Key {
                    scancode,
                    down: false,
                } => Some(Input::Key(scancode)),
                InputKind::MouseButton {
                    button,
                    down: false,
                } => Some(Input::Mouse(button)),
                _ => None,
            };
            if up.is_some() && up == self.practice_key {
                self.practice_key = None;
            }
            let slot = self
                .hotkey(event.kind)
                .or_else(|| self.lone_modifier(event));
            match slot {
                Some(KeySlot::ToggleFps) => self.toggle_fps(),
                Some(KeySlot::Screenshot) => self.request_screenshot(),
                Some(KeySlot::ToggleLeaderboard) => self.toggle_leaderboard(),
                Some(KeySlot::ToggleHud) => {
                    self.toggle_hud(now_ns);
                    // Shift, held for the chord, is the practice bar's key: the bar goes.
                    self.practice_key = None;
                }
                // The play is the host's: it asks for this after its tick.
                Some(KeySlot::Practice) => {
                    self.practice_key = match event.kind {
                        InputKind::Key { scancode, .. } => Some(Input::Key(scancode)),
                        InputKind::MouseButton { button, .. } => Some(Input::Mouse(button)),
                        _ => None,
                    };
                }
                // Not while a key row listens: the open panel takes the input then, and
                // this is only called over the play itself.
                Some(slot) => {
                    if let Some(switch) = skin_switch_of(slot) {
                        self.switch_skin(switch, now_ns);
                    }
                }
                None => {}
            }
        }
    }

    /// The song select's key (mods, random, options) `kind` presses. A key bound without
    /// modifiers counts with any held, as F1 did before it could be bound: Ctrl+F1 still
    /// opens the mods while Ctrl+F3 and F4 step the approach rate.
    fn song_select_key(&self, kind: InputKind) -> Option<KeySlot> {
        let InputKind::Key {
            scancode,
            down: true,
        } = kind
        else {
            return None;
        };
        let mods = self.mods();
        [
            KeySlot::ToggleMods,
            KeySlot::RandomBeatmap,
            KeySlot::BeatmapOptions,
        ]
        .into_iter()
        .find(|slot| {
            self.settings.key(*slot).is_some_and(|combo| {
                combo.input == Input::Key(scancode) && (combo.mods.is_empty() || combo.mods == mods)
            })
        })
    }

    /// Hides the play's interface or brings it back, fading.
    fn toggle_hud(&mut self, now_ns: u64) {
        let to = if self.hud_hidden_at(now_ns) > 0.5 {
            0.0
        } else {
            1.0
        };
        self.hud_hidden
            .aim(to, now_ns, HUD_TOGGLE_NS, slam_ui::anim::ease_out_quint);
    }

    /// How far the play's interface is hidden at `now_ns`, 0 to 1.
    pub(super) fn hud_hidden_at(&self, now_ns: u64) -> f32 {
        self.hud_hidden
            .at(now_ns, HUD_TOGGLE_NS, slam_ui::anim::ease_out_quint)
    }

    /// The hotkey of a modifier key pressed alone, at once as it goes down: with another
    /// modifier held it is a combination. The right key counts as the left one.
    fn lone_modifier(&self, event: &InputEvent) -> Option<KeySlot> {
        let InputKind::Key {
            scancode: key,
            down: true,
        } = event.kind
        else {
            return None;
        };
        if self.modifiers & !modifier_bit(key)? != 0 {
            return None;
        }
        let left = match key {
            KEY_RIGHT_CTRL => KEY_LEFT_CTRL,
            KEY_RIGHT_SHIFT => KEY_LEFT_SHIFT,
            KEY_RIGHT_ALT => KEY_LEFT_ALT,
            key => key,
        };
        let bound = |key| self.settings.hotkey(Combo::plain(Input::Key(key)));
        // A key that hits is not a hotkey, though its twin is one.
        let hits = self
            .settings
            .input
            .bindings
            .as_slice()
            .iter()
            .any(|b| b.input == Input::Key(key));
        bound(key).or_else(|| bound(left).filter(|_| !hits))
    }

    /// Whether the practice key is held over the play.
    pub fn practice_held(&self) -> bool {
        self.practice_key.is_some()
    }

    /// Lets the practice key go: its release will not be seen here (another screen or the
    /// settings panel takes the input).
    pub fn drop_practice_key(&mut self) {
        self.practice_key = None;
    }

    /// The hotkey `kind` presses with the modifiers held, if any (ADR-0095).
    pub(super) fn hotkey(&self, kind: InputKind) -> Option<KeySlot> {
        hotkey_of(&self.settings, self.modifiers, kind)
    }

    /// The modifiers held.
    pub(super) fn mods(&self) -> Mods {
        mods_of(self.modifiers)
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Overlays/Mods/Input/ClassicModHotkeyHandler.cs (HandleModHotkeyPressed)
    /// Stable's mod key `scancode` as the tile it toggles (ADR-0155): the key's only mod;
    /// of two, the one after the selected one (Shift: before), none past either end, which
    /// toggles the selected one off. The panel drops the other of the two, as they exclude
    /// each other. The first three columns have keys, as in lazer, and the second page's increase
    /// and automation (ADR-0300). Does not allocate.
    pub(super) fn classic_mod_hotkey(&self, scancode: u16) -> Option<SongSelectInput> {
        let (_, acronyms) = CLASSIC_MOD_HOTKEYS
            .iter()
            .find(|(code, _)| *code == scancode)?;
        let columns = self.song_select.mods().columns();
        // The key's mods in the panel, in column order, at most two.
        let mut matching = [(0, 0, false); 2];
        let mut count = 0;
        // The first page's first columns, and the second page's difficulty increase and
        // automation (Flashlight, Blinds and Cinema, ADR-0300).
        for (column, mods) in columns
            .iter()
            .enumerate()
            .filter(|&(c, _)| slam_ui::song_select::mod_select::has_hotkey_column(c))
        {
            for (index, acronym) in mods.iter().enumerate() {
                if count < matching.len() && acronyms.contains(acronym) {
                    let active = self.selected_mods.get(acronym).is_some();
                    matching[count] = (column, index, active);
                    count += 1;
                }
            }
        }
        let toggle =
            |(column, index, _): (usize, usize, bool)| SongSelectInput::ModHotkey { column, index };
        match count {
            0 => None,
            1 => Some(toggle(matching[0])),
            _ => {
                let matching = &matching[..count];
                let shift = self.mods().contains(Mods::SHIFT);
                let mut current = matching.iter().position(|m| m.2).map_or(-1, |i| i as isize);
                if current < 0 && shift {
                    current = count as isize;
                }
                let next = if shift { current - 1 } else { current + 1 };
                let at = |i: isize| {
                    usize::try_from(i)
                        .ok()
                        .and_then(|i| matching.get(i).copied())
                };
                // Selecting the next drops the current; past the end, the current goes off.
                at(next).or_else(|| at(current)).map(toggle)
            }
        }
    }

    /// Notes a modifier key going down or up.
    pub(super) fn track_modifiers(&mut self, kind: InputKind) {
        track(&mut self.modifiers, kind);
    }

    /// The keys of a text box in the settings panel (Ctrl+A/C/X/V, Home, End, Delete, Ctrl
    /// with the arrows): what is not typing. The plain arrows, with and without Shift, go
    /// the usual way; the panel decides whether they move a caret.
    fn text_key(&self, kind: InputKind) -> Option<ScreenInput> {
        use slam_ui::widgets::{EditKey, Move};
        let (scancode, repeat) = match kind {
            InputKind::Key {
                scancode,
                down: true,
            } => (scancode, false),
            InputKind::KeyRepeat { scancode } => (scancode, true),
            _ => return None,
        };
        let mods = self.mods();
        let (ctrl, shift) = (mods.contains(Mods::CTRL), mods.contains(Mods::SHIFT));
        // In the settings panel, or in the song select's search.
        let caret = match self.panel.as_ref().filter(|_| self.settings_open()) {
            Some(panel) => panel.screen.has_caret(),
            None => self.song_select.has_caret(),
        };
        let word = ctrl;
        match scancode {
            // On the song select the letters are mod hotkeys: A, C and X are the search's
            // only while it has a caret; paste always is.
            KEY_A if ctrl && !repeat && (caret || self.settings_open()) => {
                Some(ScreenInput::Edit(EditKey::SelectAll))
            }
            KEY_C if ctrl && !repeat && (caret || self.settings_open()) => Some(ScreenInput::Copy),
            KEY_X if ctrl && !repeat && (caret || self.settings_open()) => Some(ScreenInput::Cut),
            KEY_V if ctrl && !repeat => Some(ScreenInput::Paste),
            // On the song select Home and End walk the list unless the search has the caret.
            KEY_HOME if caret || self.settings_open() => Some(ScreenInput::Edit(EditKey::Move {
                by: Move::Home,
                extend: shift,
            })),
            KEY_END if caret || self.settings_open() => Some(ScreenInput::Edit(EditKey::Move {
                by: Move::End,
                extend: shift,
            })),
            KEY_DELETE if caret => Some(ScreenInput::Edit(EditKey::Delete { word })),
            KEY_LEFT | KEY_RIGHT if ctrl && (caret || self.settings_open()) => {
                Some(ScreenInput::Edit(EditKey::Move {
                    by: match (scancode == KEY_LEFT, word) {
                        (true, _) => Move::WordLeft,
                        (false, _) => Move::WordRight,
                    },
                    extend: shift,
                }))
            }
            _ => None,
        }
    }

    /// The input of the screens, as the song select (the larger set) understands it, and
    /// the key only the results use.
    pub(super) fn screen_input(&mut self, kind: InputKind) -> Option<ScreenInput> {
        self.track_modifiers(kind);
        // Lazer's key row in focus drops repeats (`KeyBindingRow.OnKeyDown`): a key held
        // past its capture neither walks the rows nor answers the conflict.
        match kind {
            InputKind::KeyRepeat { scancode } if scancode == self.captured_key => return None,
            InputKind::Key {
                scancode,
                down: false,
            } if scancode == self.captured_key => self.captured_key = 0,
            _ => {}
        }
        // A key row that listens takes every key and mouse button, whatever the menus make
        // of them; Escape still goes through, as it cancels.
        let listening = self
            .panel
            .as_ref()
            .filter(|p| p.motion.is_open())
            .and_then(|p| p.screen.listening_row());
        if let Some(row) = listening {
            // A hotkey takes the modifiers held with its key, which alone do not end the
            // capture (ADR-0095).
            let hotkey = Row::ALL
                .get(row)
                .and_then(|r| r.key_slot())
                .is_some_and(KeySlot::is_hotkey);
            match kind {
                InputKind::Key {
                    scancode: KEY_DELETE,
                    down: true,
                } => return Some(ScreenInput::Clear),
                InputKind::Key {
                    scancode,
                    down: true,
                } if hotkey && modifier_bit(scancode).is_some() => return None,
                InputKind::Key {
                    scancode,
                    down: true,
                } if scancode != KEY_ESCAPE => {
                    self.captured_key = scancode;
                    let mods = if hotkey { self.mods() } else { Mods::NONE };
                    return Some(ScreenInput::Capture(keybinds::key_value(Some(Combo {
                        mods,
                        input: Input::Key(scancode),
                    }))));
                }
                InputKind::MouseButton { button, down: true } => {
                    return Some(ScreenInput::Capture(keybinds::key_value(Some(
                        Combo::plain(Input::Mouse(button)),
                    ))));
                }
                _ => {}
            }
        }
        match self.hotkey(kind) {
            Some(KeySlot::ToggleFps) => return Some(ScreenInput::ToggleFps),
            Some(KeySlot::Screenshot) => return Some(ScreenInput::Screenshot),
            Some(KeySlot::ToggleSettings) => return Some(ScreenInput::ToggleSettings),
            Some(slot) if let Some(switch) = skin_switch_of(slot) => {
                return Some(ScreenInput::SkinKey(switch));
            }
            _ => {}
        }
        // The keys of a text box: the settings panel's, or the song select's search.
        if (self.settings_open() || matches!(self.stack.top(), AppScreen::SongSelect))
            && let Some(input) = self.text_key(kind)
        {
            return Some(input);
        }
        // Delete held on a changed row of the settings panel resets it, as holding its reset
        // button does.
        if self.settings_open()
            && let InputKind::Key {
                scancode: KEY_DELETE,
                down,
            } = kind
        {
            return Some(if down {
                ScreenInput::ResetRow
            } else {
                ScreenInput::ResetRowRelease
            });
        }
        // A held Enter confirms a hold button of the settings panel; its release ends it.
        if let InputKind::Key {
            scancode: KEY_ENTER | KEY_KEYPAD_ENTER,
            down: false,
        } = kind
            && self.settings_open()
        {
            return Some(ScreenInput::ActivateRelease);
        }
        // A skin key held past its press does not walk the screens either.
        if let InputKind::KeyRepeat { scancode } = kind
            && self
                .hotkey(InputKind::Key {
                    scancode,
                    down: true,
                })
                .is_some_and(|slot| skin_switch_of(slot).is_some())
        {
            return None;
        }
        // The letters are the mod hotkeys on the song select, and Retry on the results;
        // the open settings panel has them instead.
        let song_select =
            matches!(self.stack.top(), AppScreen::SongSelect) && !self.settings_open();
        let ctrl = self.mods().contains(Mods::CTRL);
        if let InputKind::Key {
            scancode,
            down: true,
        } = kind
            && song_select
            && self.mods().contains(Mods::CTRL)
        {
            match scancode {
                KEY_UP => return Some(ScreenInput::ModSpeed(SPEED_STEP)),
                KEY_DOWN => return Some(ScreenInput::ModSpeed(-SPEED_STEP)),
                KEY_F3 => return Some(ScreenInput::ApproachRate(-APPROACH_RATE_STEP)),
                KEY_F4 => return Some(ScreenInput::ApproachRate(APPROACH_RATE_STEP)),
                // Ctrl+F5 rescans the library; F5 alone is the frame counter's hotkey.
                KEY_F5 => return Some(ScreenInput::Rescan),
                // Ctrl+F gives the open mod panel's search the keys (ADR-0242).
                KEY_F if self.song_select.mods().is_open() => {
                    return Some(ScreenInput::Common(SongSelectInput::Find));
                }
                _ => {}
            }
        }
        // Lazer repeats the last pressed global action on OS key repeats. Here only the
        // steps and the walks repeat: a held Enter, Escape or letter acts once (ADR-0092).
        if let InputKind::KeyRepeat { scancode } = kind {
            if song_select && self.mods().contains(Mods::CTRL) {
                match scancode {
                    KEY_UP => return Some(ScreenInput::ModSpeed(SPEED_STEP)),
                    KEY_DOWN => return Some(ScreenInput::ModSpeed(-SPEED_STEP)),
                    KEY_F3 => return Some(ScreenInput::ApproachRate(-APPROACH_RATE_STEP)),
                    KEY_F4 => return Some(ScreenInput::ApproachRate(APPROACH_RATE_STEP)),
                    _ => {}
                }
            }
            return Some(ScreenInput::Repeat(match scancode {
                // Holding Backspace keeps erasing the search (ADR-0065).
                KEY_BACKSPACE if (song_select || self.settings_open()) && ctrl => {
                    SongSelectInput::EraseWord
                }
                KEY_BACKSPACE if song_select || self.settings_open() => SongSelectInput::Erase,
                KEY_UP => SongSelectInput::Up,
                KEY_DOWN => SongSelectInput::Down,
                KEY_LEFT => SongSelectInput::Left,
                KEY_RIGHT => SongSelectInput::Right,
                KEY_PAGE_UP => SongSelectInput::PageUp,
                KEY_PAGE_DOWN => SongSelectInput::PageDown,
                _ => return None,
            }));
        }
        // The song select's own keys, as the player bound them (F1, F2, F3 by default).
        let bound = self.song_select_key(kind);
        Some(ScreenInput::Common(match kind {
            InputKind::Key {
                scancode,
                down: true,
            } => match scancode {
                _ if bound == Some(KeySlot::ToggleMods) => SongSelectInput::ToggleMods,
                _ if song_select && bound == Some(KeySlot::RandomBeatmap) => {
                    SongSelectInput::Random
                }
                _ if song_select && bound == Some(KeySlot::BeatmapOptions) => {
                    SongSelectInput::Options
                }
                KEY_R if !song_select => return Some(ScreenInput::Retry),
                // With a query typed, Ctrl+Backspace erases a word; without, it deselects
                // the mods like Backspace.
                KEY_BACKSPACE
                    if ctrl
                        && (self.settings_open()
                            || (song_select
                                && (!self.song_select.query().is_empty()
                                    || self.song_select.mods().is_typing()))) =>
                {
                    SongSelectInput::EraseWord
                }
                KEY_BACKSPACE => SongSelectInput::DeselectMods,
                KEY_TAB if song_select => SongSelectInput::ToggleCustomisation,
                KEY_DELETE if song_select => SongSelectInput::ResetSetting,
                KEY_APPLICATION if song_select => SongSelectInput::ScoreMenu,
                KEY_F10 if song_select && self.mods().contains(Mods::SHIFT) => {
                    SongSelectInput::ScoreMenu
                }
                KEY_SPACE if song_select => SongSelectInput::Space,
                // Shift+Tab walks the settings' sections back.
                KEY_TAB if self.settings_open() && self.mods().contains(Mods::SHIFT) => {
                    SongSelectInput::PageUp
                }
                KEY_TAB => return Some(ScreenInput::Tab),
                KEY_UP => SongSelectInput::Up,
                KEY_DOWN => SongSelectInput::Down,
                KEY_LEFT => SongSelectInput::Left,
                KEY_RIGHT => SongSelectInput::Right,
                KEY_PAGE_UP => SongSelectInput::PageUp,
                KEY_PAGE_DOWN => SongSelectInput::PageDown,
                KEY_HOME => SongSelectInput::Home,
                KEY_END => SongSelectInput::End,
                KEY_ENTER | KEY_KEYPAD_ENTER => SongSelectInput::Activate,
                KEY_ESCAPE => SongSelectInput::Back,
                code if matches!(self.stack.top(), AppScreen::Menu(_))
                    && !self.settings_open()
                    && !ctrl
                    && !self.mods().contains(Mods::ALT) =>
                {
                    use slam_ui::menu::MenuItem;
                    // lazer's ButtonSystem keys.
                    let item = match code {
                        19 => MenuItem::Play,
                        18 => MenuItem::Settings,
                        22 => MenuItem::Skins,
                        20 => MenuItem::Exit,
                        _ => return None,
                    };
                    return Some(ScreenInput::MenuHotkey(item));
                }
                code => {
                    let hotkey = match self.live_settings().song_select.mod_hotkeys {
                        ModHotkeyStyle::Sequential => mod_hotkey(code),
                        ModHotkeyStyle::Classic => self.classic_mod_hotkey(code),
                    };
                    return hotkey.filter(|_| song_select).map(ScreenInput::Common);
                }
            },
            InputKind::MouseButton {
                button: MouseButton::X1,
                down: true,
            } => SongSelectInput::Back,
            InputKind::MouseButton {
                button: MouseButton::Right,
                down: true,
            } => SongSelectInput::SecondaryPress {
                x: self.cursor[0],
                y: self.cursor[1],
            },
            InputKind::MouseButton {
                button: MouseButton::Right,
                down: false,
            } => {
                // Whatever is open by now: the song list must not stay held (ADR-0325).
                self.song_select.release_secondary();
                return None;
            }
            InputKind::MouseButton {
                button: MouseButton::Left,
                down: false,
            } => return Some(ScreenInput::Release),
            InputKind::MouseButton {
                button: MouseButton::Left,
                down: true,
            } => SongSelectInput::PointerPress {
                x: self.cursor[0],
                y: self.cursor[1],
            },
            InputKind::MouseMove { x, y } => {
                self.cursor = [x * self.pixels_per_point, y * self.pixels_per_point];
                SongSelectInput::PointerMove {
                    x: self.cursor[0],
                    y: self.cursor[1],
                }
            }
            // The wheel's positive notches go away from the user, towards the list's start.
            InputKind::MouseWheel { y, .. } => SongSelectInput::Scroll { lines: -y },
            _ => return None,
        }))
    }
}

/// The input of a screen: the song select's set, plus the key of the results and the two
/// only the settings use.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ScreenInput {
    Common(SongSelectInput),
    /// An OS repeat of a held key that steps or walks (ADR-0092).
    Repeat(SongSelectInput),
    Retry,
    /// The Tab key.
    Tab,
    /// The primary button released.
    Release,
    /// Enter went up while the settings panel is open (a hold button ends).
    ActivateRelease,
    /// Delete went down or up while the settings panel is open and no key row listens: the
    /// hold that resets the focused changed row.
    ResetRow,
    ResetRowRelease,
    /// Any key or mouse button, while a key row listens.
    Capture(KeyValue),
    /// Delete, while a key row listens.
    Clear,
    /// Ctrl+Up/Down on the song select: the mod speed by this much.
    ModSpeed(f64),
    /// Ctrl+F3/F4 on the song select: the approach rate by this much.
    ApproachRate(f64),
    /// F5 on the song select: list the songs and skins folders again (ADR-0169).
    Rescan,
    /// The FPS counter's hotkey, on any screen (ADR-0060).
    ToggleFps,
    /// The screenshot hotkey, on any screen (ADR-0206).
    Screenshot,
    /// The settings panel's hotkey (ADR-0095).
    ToggleSettings,
    /// A main menu button's key (ADR-0186).
    MenuHotkey(slam_ui::menu::MenuItem),
    /// A skin key, on any screen the scope allows (ADR-0201).
    SkinKey(skin_keys::SkinSwitch),
    /// An editing key of a text field of the settings panel (Ctrl+arrows, Home, End, Delete,
    /// Ctrl+A).
    Edit(slam_ui::widgets::EditKey),
    /// Ctrl+C, Ctrl+X and Ctrl+V in the settings panel.
    Copy,
    Cut,
    Paste,
}

impl ScreenInput {
    pub(super) fn common(self) -> Option<SongSelectInput> {
        match self {
            ScreenInput::Common(input) | ScreenInput::Repeat(input) => Some(input),
            ScreenInput::Release => Some(SongSelectInput::PointerRelease),
            // The song select's search edits like the settings' (ADR-0237).
            ScreenInput::Edit(key) => Some(SongSelectInput::Edit(key)),
            ScreenInput::Copy => Some(SongSelectInput::Copy),
            ScreenInput::Cut => Some(SongSelectInput::Cut),
            _ => None,
        }
    }
}

/// The input as the settings screen understands it.
pub(super) fn settings_input(input: ScreenInput) -> Option<SettingsInput> {
    Some(match input {
        ScreenInput::Tab => SettingsInput::NextSection,
        ScreenInput::Release => SettingsInput::PointerRelease,
        ScreenInput::ActivateRelease => SettingsInput::ActivateRelease,
        ScreenInput::ResetRow => SettingsInput::ResetRow,
        ScreenInput::ResetRowRelease => SettingsInput::ResetRowRelease,
        ScreenInput::Capture(key) => SettingsInput::Captured(key),
        ScreenInput::Clear => SettingsInput::Clear,
        ScreenInput::Edit(key) => SettingsInput::Edit(key),
        ScreenInput::Copy => SettingsInput::Copy,
        ScreenInput::Cut => SettingsInput::Cut,
        ScreenInput::Paste => return None,
        ScreenInput::Retry
        | ScreenInput::ModSpeed(_)
        | ScreenInput::ApproachRate(_)
        | ScreenInput::Rescan
        | ScreenInput::ToggleFps
        | ScreenInput::Screenshot
        | ScreenInput::ToggleSettings
        | ScreenInput::SkinKey(_)
        | ScreenInput::MenuHotkey(_) => {
            return None;
        }
        ScreenInput::Common(input) => match input {
            SongSelectInput::Up => SettingsInput::Up,
            SongSelectInput::Down => SettingsInput::Down,
            SongSelectInput::Left => SettingsInput::Left,
            SongSelectInput::Right => SettingsInput::Right,
            SongSelectInput::PageUp => SettingsInput::PrevSection,
            SongSelectInput::PageDown => SettingsInput::NextSection,
            SongSelectInput::Activate => SettingsInput::Activate,
            SongSelectInput::Back => SettingsInput::Back,
            SongSelectInput::PointerMove { x, y } => SettingsInput::PointerMove { x, y },
            SongSelectInput::PointerPress { x, y } => SettingsInput::PointerPress { x, y },
            SongSelectInput::Scroll { lines } => SettingsInput::Scroll { lines },
            // Backspace, as the song select's search takes it.
            SongSelectInput::DeselectMods => SettingsInput::Erase,
            SongSelectInput::EraseWord => SettingsInput::EraseWord,
            _ => return None,
        },
        ScreenInput::Repeat(input) => match input {
            SongSelectInput::Up => SettingsInput::Up,
            SongSelectInput::Down => SettingsInput::Down,
            SongSelectInput::Left => SettingsInput::Left,
            SongSelectInput::Right => SettingsInput::Right,
            SongSelectInput::PageUp => SettingsInput::PrevSection,
            SongSelectInput::PageDown => SettingsInput::NextSection,
            SongSelectInput::Erase => SettingsInput::Erase,
            SongSelectInput::EraseWord => SettingsInput::EraseWord,
            _ => return None,
        },
    })
}

/// The bit of [`ShellState::modifiers`] for a modifier key's scancode.
pub(super) fn modifier_bit(scancode: u16) -> Option<u8> {
    Some(match scancode {
        KEY_LEFT_CTRL => 1,
        KEY_RIGHT_CTRL => 2,
        KEY_LEFT_SHIFT => 4,
        KEY_RIGHT_SHIFT => 8,
        KEY_LEFT_ALT => 16,
        KEY_RIGHT_ALT => 32,
        _ => return None,
    })
}

/// Notes in `modifiers` a modifier key going down or up.
pub(super) fn track(modifiers: &mut u8, kind: InputKind) {
    if let InputKind::Key { scancode, down } = kind
        && let Some(bit) = modifier_bit(scancode)
    {
        if down {
            *modifiers |= bit;
        } else {
            *modifiers &= !bit;
        }
    }
}

/// The modifiers held in `modifiers`, left and right as one.
pub(super) fn mods_of(modifiers: u8) -> Mods {
    let mut mods = Mods::NONE;
    for (bits, m) in [(3, Mods::CTRL), (12, Mods::SHIFT), (48, Mods::ALT)] {
        if modifiers & bits != 0 {
            mods = mods.with(m);
        }
    }
    mods
}

/// The skin switch a hotkey slot makes, if it is one of the skin keys.
pub(super) fn skin_switch_of(slot: KeySlot) -> Option<skin_keys::SkinSwitch> {
    match slot {
        KeySlot::PreviousSkin => Some(skin_keys::SkinSwitch::Previous),
        KeySlot::NextSkin => Some(skin_keys::SkinSwitch::Next),
        KeySlot::RandomSkin => Some(skin_keys::SkinSwitch::Random),
        _ => None,
    }
}

/// The hotkey of `settings` that `kind` presses with `modifiers` held: the modifiers must
/// be exactly the hotkey's (ADR-0095).
pub(super) fn hotkey_of(settings: &Settings, modifiers: u8, kind: InputKind) -> Option<KeySlot> {
    let input = match kind {
        InputKind::Key {
            scancode,
            down: true,
        } if modifier_bit(scancode).is_none() => Input::Key(scancode),
        InputKind::MouseButton { button, down: true } => Input::Mouse(button),
        _ => return None,
    };
    settings.hotkey(Combo {
        mods: mods_of(modifiers),
        input,
    })
}

/// The input as the results understand it.
pub(super) fn results_input(input: ScreenInput) -> Option<ResultsInput> {
    Some(match input {
        ScreenInput::Tab
        | ScreenInput::ActivateRelease
        | ScreenInput::ResetRow
        | ScreenInput::ResetRowRelease
        | ScreenInput::Capture(_)
        | ScreenInput::Clear
        | ScreenInput::Edit(_)
        | ScreenInput::Copy
        | ScreenInput::Cut
        | ScreenInput::Paste
        | ScreenInput::ModSpeed(_)
        | ScreenInput::ApproachRate(_)
        | ScreenInput::Rescan
        | ScreenInput::ToggleFps
        | ScreenInput::Screenshot
        | ScreenInput::ToggleSettings
        | ScreenInput::SkinKey(_)
        | ScreenInput::MenuHotkey(_) => {
            return None;
        }
        // The stable look scrolls (ADR-0161).
        ScreenInput::Common(scroll) | ScreenInput::Repeat(scroll)
            if matches!(
                scroll,
                SongSelectInput::Up
                    | SongSelectInput::Down
                    | SongSelectInput::PageUp
                    | SongSelectInput::PageDown
                    | SongSelectInput::Home
                    | SongSelectInput::End
                    | SongSelectInput::Scroll { .. }
            ) =>
        {
            match scroll {
                SongSelectInput::Up => ResultsInput::Step { forward: false },
                SongSelectInput::Down => ResultsInput::Step { forward: true },
                SongSelectInput::PageUp => ResultsInput::Page { delta: -1.0 },
                SongSelectInput::PageDown => ResultsInput::Page { delta: 1.0 },
                SongSelectInput::Home => ResultsInput::Edge { bottom: false },
                SongSelectInput::End => ResultsInput::Edge { bottom: true },
                SongSelectInput::Scroll { lines } => ResultsInput::Scroll { delta: lines },
                _ => return None,
            }
        }
        ScreenInput::Retry => ResultsInput::Retry,
        ScreenInput::Common(SongSelectInput::Back) => ResultsInput::Back,
        // The miss browser's preview (ADR-0249).
        ScreenInput::Common(SongSelectInput::Space) => ResultsInput::Toggle,
        ScreenInput::Common(SongSelectInput::Left) | ScreenInput::Repeat(SongSelectInput::Left) => {
            ResultsInput::Nudge { forward: false }
        }
        ScreenInput::Common(SongSelectInput::Right)
        | ScreenInput::Repeat(SongSelectInput::Right) => ResultsInput::Nudge { forward: true },
        // The left button comes up as its own input: it ends a drag of the preview or of
        // the speed slider.
        ScreenInput::Release | ScreenInput::Common(SongSelectInput::PointerRelease) => {
            ResultsInput::PointerRelease
        }
        ScreenInput::Common(SongSelectInput::PointerMove { x, y }) => {
            ResultsInput::PointerMove { x, y }
        }
        ScreenInput::Common(SongSelectInput::PointerPress { x, y }) => {
            ResultsInput::PointerPress { x, y }
        }
        ScreenInput::Common(_) | ScreenInput::Repeat(_) => return None,
    })
}

/// The song select's input as the main menu understands it.
pub(super) fn menu_input(input: SongSelectInput) -> Option<MenuInput> {
    Some(match input {
        SongSelectInput::Up => MenuInput::Up,
        SongSelectInput::Down => MenuInput::Down,
        SongSelectInput::Activate => MenuInput::Activate,
        SongSelectInput::Back => MenuInput::Back,
        SongSelectInput::PointerMove { x, y } => MenuInput::PointerMove { x, y },
        SongSelectInput::PointerPress { x, y } => MenuInput::PointerPress { x, y },
        _ => return None,
    })
}

/// Whether `event` is a press or release of a mouse side button.
pub(super) fn is_side_button(event: &InputEvent) -> bool {
    matches!(
        event.kind,
        InputKind::MouseButton {
            button: MouseButton::X1 | MouseButton::X2,
            ..
        }
    )
}

/// `events` without the mouse side buttons. Copies into `scratch` only when there is one to
/// drop, so a tick without them does not touch it.
pub(super) fn without_side_buttons<'a>(
    events: &'a [InputEvent],
    scratch: &'a mut Vec<InputEvent>,
) -> &'a [InputEvent] {
    if !events.iter().any(is_side_button) {
        return events;
    }
    scratch.clear();
    scratch.extend(events.iter().filter(|e| !is_side_button(e)));
    scratch
}
