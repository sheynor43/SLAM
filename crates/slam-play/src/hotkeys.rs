//! Global actions of the gameplay screen: lazer's `GlobalAction` with its default bindings.
//!
//! Bindings match as lazer's `GlobalActionContainer` does (`KeyCombinationMatchingMode.Modifiers`):
//! the modifiers held must be exactly those of the binding; other keys may be held too.

use slam_input::{InputEvent, InputKind, MouseButton};

// SDL scancodes (USB HID usage ids).
const SCANCODE_R: u16 = 21;
const SCANCODE_RETURN: u16 = 40;
const SCANCODE_ESCAPE: u16 = 41;
const SCANCODE_SPACE: u16 = 44;
const SCANCODE_MINUS: u16 = 45;
/// `=`, lazer's `Plus` key.
const SCANCODE_EQUALS: u16 = 46;
const SCANCODE_GRAVE: u16 = 53;
const SCANCODE_F1: u16 = 58;
const SCANCODE_F10: u16 = 67;
const SCANCODE_DOWN: u16 = 81;
const SCANCODE_UP: u16 = 82;
const SCANCODE_KP_ENTER: u16 = 88;
/// Left control; the eight modifiers follow: shift, alt, GUI, then the right ones.
const SCANCODE_LCTRL: u16 = 224;
const SCANCODE_RGUI: u16 = 231;

/// Modifier kinds, a bit each.
const CTRL: u8 = 1;
const SHIFT: u8 = 2;
const ALT: u8 = 4;
const SUPER: u8 = 8;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Configuration/OsuConfigManager.cs (UIHoldActivationDelay)
/// How long quick retry and quick exit are held to fire by default, in nanoseconds: the
/// default hold-to-confirm delay, 200 ms. The player sets it (`Hotkeys::set_hold_ns`).
pub const HOLD_NS: u64 = 200_000_000;

/// A global action of the gameplay screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlobalAction {
    /// Escape or the first extra mouse button.
    Back,
    /// The middle mouse button.
    PauseGameplay,
    /// Space or the second extra mouse button.
    SkipCutscene,
    /// Held: `` ` `` or Ctrl+R.
    QuickRetry,
    /// Held: Ctrl+`` ` ``.
    QuickExit,
    /// F10: turns the mouse buttons off or on in gameplay (lazer's `MouseDisableButtons`).
    ToggleGameplayMouseButtons,
    /// `=` (the main row's plus): the beatmap offset goes up by a step.
    IncreaseOffset,
    /// `-`: the beatmap offset goes down by a step.
    DecreaseOffset,
}

/// Whether the gameplay screen gives `input` (without modifiers) an action of its own:
/// [`GlobalAction`]s and the pause and fail menus' keys. A hotkey of the whole window must
/// not take it, or both would fire (ADR-0060).
pub fn is_gameplay_hotkey(input: crate::input::Input) -> bool {
    use crate::input::Input;
    match input {
        Input::Key(scancode) => matches!(
            scancode,
            SCANCODE_RETURN
                | SCANCODE_ESCAPE
                | SCANCODE_SPACE
                | SCANCODE_MINUS
                | SCANCODE_EQUALS
                | SCANCODE_GRAVE
                | SCANCODE_F1
                | SCANCODE_F10
                | SCANCODE_DOWN
                | SCANCODE_UP
                | SCANCODE_KP_ENTER
        ),
        Input::Mouse(button) => matches!(
            button,
            MouseButton::X1 | MouseButton::Middle | MouseButton::X2
        ),
    }
}

/// A global action the pause and fail menus take ([`crate::menu_overlay`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKey {
    /// Up.
    SelectPrevious,
    /// Down.
    SelectNext,
    /// Space, Enter or the keypad's Enter.
    Select,
    /// F1: the fail menu's save button (lazer's `GlobalAction.SaveReplay`).
    SaveReplay,
}

/// A hold-to-confirm action (lazer's `HoldToConfirmContainer`).
#[derive(Debug, Clone, Copy, Default)]
struct Hold {
    /// Engine time the press started; none while not pressed.
    since: Option<u64>,
    /// The key that pressed it; releasing it, or a modifier, aborts.
    key: u16,
    /// Fired since the press: it fires again only after a release.
    fired: bool,
}

impl Hold {
    fn press(&mut self, key: u16, time_ns: u64) {
        if self.since.is_none() {
            *self = Hold {
                since: Some(time_ns),
                key,
                fired: false,
            };
        }
    }

    fn abort(&mut self) {
        *self = Hold::default();
    }

    fn fire(&mut self, now_ns: u64, hold_ns: u64) -> bool {
        match self.since {
            Some(since) if !self.fired && now_ns.saturating_sub(since) >= hold_ns => {
                self.fired = true;
                true
            }
            _ => false,
        }
    }

    fn progress(&self, now_ns: u64, hold_ns: u64) -> f32 {
        match self.since {
            Some(_) if self.fired || hold_ns == 0 => 1.0,
            Some(since) => (now_ns.saturating_sub(since) as f64 / hold_ns as f64).min(1.0) as f32,
            None => 0.0,
        }
    }
}

/// Recognises global actions in input events. Never allocates.
#[derive(Debug, Clone, Copy)]
pub struct Hotkeys {
    /// Modifier keys held, a bit per scancode from left control.
    modifiers: u8,
    /// A Shift held does not count: it holds the practice bar out.
    shift_free: bool,
    retry: Hold,
    exit: Hold,
    /// How long quick retry and quick exit are held to fire.
    hold_ns: u64,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Hotkeys {
            modifiers: 0,
            shift_free: false,
            retry: Hold::default(),
            exit: Hold::default(),
            hold_ns: HOLD_NS,
        }
    }
}

impl Hotkeys {
    /// Whether a Shift held leaves the other keys as they are (Escape pauses, Space skips):
    /// while it holds the practice bar out.
    pub fn set_shift_free(&mut self, free: bool) {
        self.shift_free = free;
    }

    /// Sets how long quick retry and quick exit are held to fire (lazer's
    /// `UIHoldActivationDelay`); 0 fires them in the tick of the press.
    pub fn set_hold_ns(&mut self, hold_ns: u64) {
        self.hold_ns = hold_ns;
    }

    /// Takes one event. Returns the action it presses, if any; quick retry and quick exit
    /// only start their hold here and fire from [`fire`](Self::fire).
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Input/Bindings/GlobalActionContainer.cs (globalKeyBindings, InGameKeyBindings)
    pub fn on_event(&mut self, event: &InputEvent) -> Option<GlobalAction> {
        match event.kind {
            InputKind::Key { scancode, down } if is_modifier(scancode) => {
                let bit = 1 << (scancode - SCANCODE_LCTRL);
                if down {
                    self.modifiers |= bit;
                } else {
                    self.modifiers &= !bit;
                }
                // A combination stops matching when one of its keys is released; a
                // modifier pressed while holding changes nothing until the next press.
                if !down {
                    self.retry.abort();
                    self.exit.abort();
                }
                None
            }
            InputKind::Key {
                scancode,
                down: false,
            } => {
                if self.retry.key == scancode {
                    self.retry.abort();
                }
                if self.exit.key == scancode {
                    self.exit.abort();
                }
                None
            }
            InputKind::Key {
                scancode,
                down: true,
            } => {
                let modifiers = self.kinds();
                match (scancode, modifiers) {
                    (SCANCODE_ESCAPE, 0) => Some(GlobalAction::Back),
                    (SCANCODE_SPACE, 0) => Some(GlobalAction::SkipCutscene),
                    (SCANCODE_F10, 0) => Some(GlobalAction::ToggleGameplayMouseButtons),
                    (SCANCODE_EQUALS, 0) => Some(GlobalAction::IncreaseOffset),
                    (SCANCODE_MINUS, 0) => Some(GlobalAction::DecreaseOffset),
                    (SCANCODE_GRAVE, 0) | (SCANCODE_R, CTRL) => {
                        self.retry.press(scancode, event.time_ns);
                        None
                    }
                    (SCANCODE_GRAVE, CTRL) => {
                        self.exit.press(scancode, event.time_ns);
                        None
                    }
                    _ => None,
                }
            }
            // Lazer's `KeyBindingContainer` repeats the last pressed action on OS key
            // repeats (`HandleRepeats` is true outside ruleset bindings) and the offset
            // control takes every press. Only the steps repeat here (ADR-0092).
            // Ported from osu!lazer 2026.1005.0-lazer: osu-framework/osu.Framework/Input/Bindings/KeyBindingContainer.cs (handleRepeat)
            InputKind::KeyRepeat { scancode } if self.kinds() == 0 => match scancode {
                SCANCODE_EQUALS => Some(GlobalAction::IncreaseOffset),
                SCANCODE_MINUS => Some(GlobalAction::DecreaseOffset),
                _ => None,
            },
            InputKind::MouseButton { button, down: true } if self.kinds() == 0 => match button {
                MouseButton::X1 => Some(GlobalAction::Back),
                MouseButton::Middle => Some(GlobalAction::PauseGameplay),
                MouseButton::X2 => Some(GlobalAction::SkipCutscene),
                _ => None,
            },
            _ => None,
        }
    }

    /// Follows `event` without acting on it: the modifiers held and the keys released,
    /// for input another screen takes (the settings panel over the pause menu). A release
    /// missed here would leave its modifier held, and every binding without modifiers
    /// (Escape, F10) dead until it is pressed again (#324). Presses other than modifiers
    /// start nothing.
    pub fn follow(&mut self, event: &InputEvent) {
        match event.kind {
            InputKind::Key { scancode, .. } if is_modifier(scancode) => {
                self.on_event(event);
            }
            InputKind::Key { down: false, .. } => {
                self.on_event(event);
            }
            _ => {}
        }
    }

    /// The menu action `event` presses, if any. Call it after [`on_event`](Self::on_event)
    /// took the event (for the modifiers held). Space is also
    /// [`GlobalAction::SkipCutscene`]: the menu takes it first while it shows.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Input/Bindings/GlobalActionContainer.cs (globalKeyBindings)
    pub fn menu_key(&self, event: &InputEvent) -> Option<MenuKey> {
        match event.kind {
            InputKind::Key {
                scancode,
                down: true,
            } if self.kinds() == 0 => match scancode {
                SCANCODE_UP => Some(MenuKey::SelectPrevious),
                SCANCODE_DOWN => Some(MenuKey::SelectNext),
                SCANCODE_SPACE | SCANCODE_RETURN | SCANCODE_KP_ENTER => Some(MenuKey::Select),
                SCANCODE_F1 => Some(MenuKey::SaveReplay),
                _ => None,
            },
            // Holding an arrow walks the buttons; a held Enter or F1 does not press
            // again (ADR-0092).
            InputKind::KeyRepeat { scancode } if self.kinds() == 0 => match scancode {
                SCANCODE_UP => Some(MenuKey::SelectPrevious),
                SCANCODE_DOWN => Some(MenuKey::SelectNext),
                _ => None,
            },
            _ => None,
        }
    }

    /// The hold action that fires at engine time `now_ns`, once per press.
    pub fn fire(&mut self, now_ns: u64) -> Option<GlobalAction> {
        if self.retry.fire(now_ns, self.hold_ns) {
            Some(GlobalAction::QuickRetry)
        } else if self.exit.fire(now_ns, self.hold_ns) {
            Some(GlobalAction::QuickExit)
        } else {
            None
        }
    }

    /// How far quick retry is held at `now_ns`, 0..=1.
    pub fn retry_progress(&self, now_ns: u64) -> f32 {
        self.retry.progress(now_ns, self.hold_ns)
    }

    /// Whether quick retry fired and its key is still held (ADR-0246).
    pub fn retry_held(&self) -> bool {
        self.retry.since.is_some() && self.retry.fired
    }

    /// How far quick exit is held at `now_ns`, 0..=1.
    pub fn exit_progress(&self, now_ns: u64) -> f32 {
        self.exit.progress(now_ns, self.hold_ns)
    }

    /// The modifier kinds held.
    fn kinds(&self) -> u8 {
        let both = self.modifiers | (self.modifiers >> 4);
        let mut kinds = 0;
        for (bit, kind) in [(1, CTRL), (2, SHIFT), (4, ALT), (8, SUPER)] {
            if both & bit != 0 {
                kinds |= kind;
            }
        }
        // With another modifier it is a combination again (Ctrl+Shift+R is a skin's).
        if self.shift_free && kinds == SHIFT {
            return 0;
        }
        kinds
    }
}

fn is_modifier(scancode: u16) -> bool {
    (SCANCODE_LCTRL..=SCANCODE_RGUI).contains(&scancode)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    fn key(t: u64, scancode: u16, down: bool) -> InputEvent {
        InputEvent {
            time_ns: t * MS,
            kind: InputKind::Key { scancode, down },
        }
    }

    fn repeat(t: u64, scancode: u16) -> InputEvent {
        InputEvent {
            time_ns: t * MS,
            kind: InputKind::KeyRepeat { scancode },
        }
    }

    #[test]
    fn repeats_step_the_offset_only() {
        let mut h = Hotkeys::default();
        assert_eq!(
            h.on_event(&repeat(0, SCANCODE_EQUALS)),
            Some(GlobalAction::IncreaseOffset)
        );
        assert_eq!(
            h.on_event(&repeat(0, SCANCODE_MINUS)),
            Some(GlobalAction::DecreaseOffset)
        );
        for scancode in [
            SCANCODE_ESCAPE,
            SCANCODE_SPACE,
            SCANCODE_F10,
            SCANCODE_GRAVE,
        ] {
            assert_eq!(h.on_event(&repeat(0, scancode)), None, "{scancode}");
        }
        // A held R with Ctrl repeats, but quick retry keeps its single hold.
        h.on_event(&key(0, SCANCODE_LCTRL, true));
        assert_eq!(h.on_event(&repeat(0, SCANCODE_EQUALS)), None);
        assert_eq!(h.on_event(&repeat(0, SCANCODE_R)), None);
        assert_eq!(h.fire(10_000 * MS), None);
    }

    #[test]
    fn menu_repeats_move_the_selection_only() {
        let h = Hotkeys::default();
        assert_eq!(
            h.menu_key(&repeat(0, SCANCODE_UP)),
            Some(MenuKey::SelectPrevious)
        );
        assert_eq!(
            h.menu_key(&repeat(0, SCANCODE_DOWN)),
            Some(MenuKey::SelectNext)
        );
        for scancode in [
            SCANCODE_SPACE,
            SCANCODE_RETURN,
            SCANCODE_KP_ENTER,
            SCANCODE_F1,
        ] {
            assert_eq!(h.menu_key(&repeat(0, scancode)), None, "{scancode}");
        }
    }

    fn button(t: u64, button: MouseButton) -> InputEvent {
        InputEvent {
            time_ns: t * MS,
            kind: InputKind::MouseButton { button, down: true },
        }
    }

    #[test]
    fn single_presses_map_to_their_actions() {
        let mut h = Hotkeys::default();
        assert_eq!(
            h.on_event(&key(0, SCANCODE_ESCAPE, true)),
            Some(GlobalAction::Back)
        );
        assert_eq!(
            h.on_event(&button(0, MouseButton::X1)),
            Some(GlobalAction::Back)
        );
        assert_eq!(
            h.on_event(&button(0, MouseButton::Middle)),
            Some(GlobalAction::PauseGameplay)
        );
        assert_eq!(
            h.on_event(&key(0, SCANCODE_SPACE, true)),
            Some(GlobalAction::SkipCutscene)
        );
        assert_eq!(
            h.on_event(&button(0, MouseButton::X2)),
            Some(GlobalAction::SkipCutscene)
        );
        assert_eq!(
            h.on_event(&key(0, SCANCODE_F10, true)),
            Some(GlobalAction::ToggleGameplayMouseButtons)
        );
        assert_eq!(
            h.on_event(&key(0, SCANCODE_EQUALS, true)),
            Some(GlobalAction::IncreaseOffset)
        );
        assert_eq!(
            h.on_event(&key(0, SCANCODE_MINUS, true)),
            Some(GlobalAction::DecreaseOffset)
        );
        assert_eq!(h.on_event(&key(0, SCANCODE_ESCAPE, false)), None);
        assert_eq!(h.on_event(&button(0, MouseButton::Left)), None);
    }

    #[test]
    fn menu_keys_need_no_modifiers() {
        let mut h = Hotkeys::default();
        for (scancode, menu_key) in [
            (SCANCODE_UP, MenuKey::SelectPrevious),
            (SCANCODE_DOWN, MenuKey::SelectNext),
            (SCANCODE_SPACE, MenuKey::Select),
            (SCANCODE_RETURN, MenuKey::Select),
            (SCANCODE_KP_ENTER, MenuKey::Select),
            (SCANCODE_F1, MenuKey::SaveReplay),
        ] {
            let event = key(0, scancode, true);
            h.on_event(&event);
            assert_eq!(h.menu_key(&event), Some(menu_key), "{scancode}");
            assert_eq!(h.menu_key(&key(0, scancode, false)), None);
        }
        assert_eq!(h.menu_key(&key(0, SCANCODE_ESCAPE, true)), None);
        h.on_event(&key(1, SCANCODE_LCTRL + 1, true));
        assert_eq!(h.menu_key(&key(1, SCANCODE_RETURN, true)), None);
    }

    #[test]
    fn a_shift_that_holds_the_bar_counts_only_with_another_modifier() {
        let mut h = Hotkeys::default();
        h.set_shift_free(true);
        h.on_event(&key(0, SCANCODE_LCTRL + 1, true));
        assert_eq!(
            h.on_event(&key(1, SCANCODE_ESCAPE, true)),
            Some(GlobalAction::Back)
        );
        // Shift, Ctrl, R: a skin's keys, not the quick retry.
        h.on_event(&key(2, SCANCODE_LCTRL, true));
        h.on_event(&key(3, SCANCODE_R, true));
        assert_eq!(h.fire(5_000 * MS), None);
        h.on_event(&key(5_001, SCANCODE_R, false));
        h.on_event(&key(5_002, SCANCODE_LCTRL, false));
        h.on_event(&key(5_003, SCANCODE_GRAVE, true));
        assert_eq!(h.fire(9_000 * MS), Some(GlobalAction::QuickRetry));
    }

    #[test]
    fn modifiers_must_match_exactly() {
        let mut h = Hotkeys::default();
        h.on_event(&key(0, SCANCODE_LCTRL, true));
        assert_eq!(h.on_event(&key(1, SCANCODE_ESCAPE, true)), None);
        assert_eq!(h.on_event(&button(1, MouseButton::Middle)), None);
        // Ctrl+` is quick exit, not quick retry.
        h.on_event(&key(2, SCANCODE_GRAVE, true));
        assert_eq!(h.fire(202 * MS), Some(GlobalAction::QuickExit));
    }

    #[test]
    fn quick_retry_fires_once_after_a_200_ms_hold() {
        let mut h = Hotkeys::default();
        h.on_event(&key(100, SCANCODE_GRAVE, true));
        assert_eq!(h.fire(299 * MS), None);
        assert!((h.retry_progress(200 * MS) - 0.5).abs() < 1e-6);
        assert_eq!(h.fire(300 * MS), Some(GlobalAction::QuickRetry));
        assert_eq!(h.fire(400 * MS), None);
        h.on_event(&key(500, SCANCODE_GRAVE, false));
        assert_eq!(h.retry_progress(500 * MS), 0.0);
        // Right control works as control.
        h.on_event(&key(600, SCANCODE_LCTRL + 4, true));
        h.on_event(&key(600, SCANCODE_R, true));
        assert_eq!(h.fire(800 * MS), Some(GlobalAction::QuickRetry));
    }

    #[test]
    fn releasing_early_aborts_the_hold() {
        let mut h = Hotkeys::default();
        h.on_event(&key(0, SCANCODE_LCTRL, true));
        h.on_event(&key(0, SCANCODE_R, true));
        h.on_event(&key(150, SCANCODE_LCTRL, false));
        assert_eq!(h.fire(300 * MS), None);
        h.on_event(&key(400, SCANCODE_GRAVE, true));
        h.on_event(&key(500, SCANCODE_GRAVE, false));
        assert_eq!(h.fire(700 * MS), None);
    }

    #[test]
    fn the_gameplay_hotkeys_are_reserved() {
        use crate::input::Input;
        for scancode in [
            SCANCODE_ESCAPE,
            SCANCODE_SPACE,
            SCANCODE_F1,
            SCANCODE_F10,
            SCANCODE_EQUALS,
            SCANCODE_MINUS,
            SCANCODE_GRAVE,
            SCANCODE_RETURN,
            SCANCODE_UP,
        ] {
            assert!(is_gameplay_hotkey(Input::Key(scancode)), "{scancode}");
        }
        for button in [MouseButton::X1, MouseButton::Middle, MouseButton::X2] {
            assert!(is_gameplay_hotkey(Input::Mouse(button)), "{button:?}");
        }
        // F11, R (retry needs Ctrl) and the main buttons (gameplay bindings) are free here.
        assert!(!is_gameplay_hotkey(Input::Key(68)));
        assert!(!is_gameplay_hotkey(Input::Key(SCANCODE_R)));
        assert!(!is_gameplay_hotkey(Input::Mouse(MouseButton::Left)));
    }

    #[test]
    fn followed_releases_free_the_modifiers() {
        let lctrl = SCANCODE_LCTRL;
        let mut h = Hotkeys::default();
        // Ctrl goes down in gameplay; the settings panel takes its release (#324).
        h.on_event(&key(0, lctrl, true));
        h.follow(&key(10, lctrl, false));
        assert_eq!(
            h.on_event(&key(20, SCANCODE_ESCAPE, true)),
            Some(GlobalAction::Back)
        );
        // A modifier pressed in the panel is held when it closes.
        h.follow(&key(30, lctrl, true));
        assert_eq!(h.on_event(&key(40, SCANCODE_F10, true)), None);
        h.on_event(&key(50, lctrl, false));
        assert_eq!(
            h.on_event(&key(60, SCANCODE_F10, true)),
            Some(GlobalAction::ToggleGameplayMouseButtons)
        );
    }

    #[test]
    fn followed_presses_start_no_hold() {
        let mut h = Hotkeys::default();
        h.follow(&key(0, SCANCODE_GRAVE, true));
        assert_eq!(h.fire(HOLD_NS * 2), None);
        assert_eq!(h.retry_progress(HOLD_NS * 2), 0.0);
        // A release ends a hold that gameplay started.
        h.on_event(&key(0, SCANCODE_GRAVE, true));
        h.follow(&key(10, SCANCODE_GRAVE, false));
        assert_eq!(h.fire(HOLD_NS * 2), None);
    }

    #[test]
    fn a_zero_hold_fires_at_the_press() {
        let mut h = Hotkeys::default();
        h.set_hold_ns(0);
        assert_eq!(h.on_event(&key(5, SCANCODE_GRAVE, true)), None);
        assert_eq!(h.retry_progress(5), 1.0);
        assert_eq!(h.fire(5), Some(GlobalAction::QuickRetry));
        // Once per press.
        assert_eq!(h.fire(6), None);
        h.on_event(&key(7, SCANCODE_GRAVE, false));
        h.on_event(&key(8, SCANCODE_GRAVE, true));
        assert_eq!(h.fire(8), Some(GlobalAction::QuickRetry));
    }

    #[test]
    fn the_hold_takes_the_delay_set() {
        let mut h = Hotkeys::default();
        h.set_hold_ns(400 * MS);
        h.on_event(&key(0, SCANCODE_GRAVE, true));
        assert_eq!(h.fire(399 * MS), None);
        assert!((h.retry_progress(200 * MS) - 0.5).abs() < 1e-6);
        assert_eq!(h.fire(400 * MS), Some(GlobalAction::QuickRetry));
    }
}
