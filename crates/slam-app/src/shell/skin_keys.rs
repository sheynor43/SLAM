//! The skin keys (ADR-0201): previous, next and random skin of the settings' skin list,
//! on any screen the scope allows.

use std::sync::Arc;

use slam_ui::i18n::FluentArgs;
use slam_ui::skin_osd::SkinOsdWords;

use crate::settings::model::SkinHotkeyScope;

use super::{ShellState, rows};

/// What a skin key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SkinSwitch {
    Previous,
    Next,
    Random,
}

/// One step of xorshift64; never 0 once seeded non-zero, as the menu music's.
fn step(rng: &mut u64) -> u64 {
    *rng ^= *rng << 13;
    *rng ^= *rng >> 7;
    *rng ^= *rng << 17;
    *rng
}

/// The entry of a list of `len` (the default skin, then the skin folders) that `switch`
/// goes to from entry `current`. `Previous` and `Next` wrap around; `Random` is uniform
/// among the others. `None` when the list has fewer than two entries. A `current` past the
/// end counts as the default skin, the first entry.
pub(super) fn pick(switch: SkinSwitch, len: usize, current: usize, rng: &mut u64) -> Option<usize> {
    if len < 2 {
        return None;
    }
    let current = if current < len { current } else { 0 };
    Some(match switch {
        SkinSwitch::Previous => (current + len - 1) % len,
        SkinSwitch::Next => (current + 1) % len,
        SkinSwitch::Random => {
            // One of the `len - 1` others: skip over `current`.
            let other = (step(rng) % (len as u64 - 1)) as usize;
            if other >= current { other + 1 } else { other }
        }
    })
}

/// Whether the skin keys act, by the scope, whether a play is the screen shown and whether
/// it shows its pause or fail menu.
pub(super) fn allowed(scope: SkinHotkeyScope, playing: bool, play_menu: bool) -> bool {
    match scope {
        SkinHotkeyScope::Everywhere => true,
        SkinHotkeyScope::OutsidePlay => !playing || play_menu,
        SkinHotkeyScope::Menus => !playing,
    }
}

impl ShellState {
    /// Switches the skin by `switch` when the scope allows it: sets the skin (a preset
    /// belongs to its skin and goes, ADR-0194), saves the settings, has a running play
    /// prepared again (ADR-0096) and, if the settings ask, shows the window of the change
    /// (ADR-0201). An open settings panel shows the new choice. Allocates: a rare action
    /// of the player.
    pub(super) fn switch_skin(&mut self, switch: SkinSwitch, now_ns: u64) {
        if !allowed(
            self.settings.skin.hotkeys_scope,
            self.playing(),
            self.play_menu,
        ) {
            return;
        }
        let settings = self.editing.as_ref().unwrap_or(&self.settings);
        let (len, current) = self.rows.skin_choice(settings);
        let Some(next) = pick(switch, len, current, &mut self.skin_rng) else {
            return;
        };
        let name = next
            .checked_sub(1)
            .and_then(|i| self.rows.skins().get(i))
            .cloned();
        self.select_skin(name.clone());
        if self.settings.skin.hotkey_toast {
            let step = match switch {
                SkinSwitch::Previous => -1,
                SkinSwitch::Next | SkinSwitch::Random => 1,
            };
            self.show_skin_osd(next, step, now_ns);
        }
    }

    /// Shows the window of a skin change for entry `at` of the skin list (the default
    /// skin, then the folders), `step` the way the list was walked. Allocates its texts.
    pub(super) fn show_skin_osd(&mut self, at: usize, step: i8, now_ns: u64) {
        let count = self.rows.skins().len() + 1;
        let format = |key: &str, args: Option<&FluentArgs<'_>>| {
            self.localizer
                .as_ref()
                .map_or_else(String::new, |l| l.format(key, args).into_owned())
        };
        let name = |i: usize| {
            i.checked_sub(1)
                .and_then(|i| self.rows.skins().get(i))
                .cloned()
                .unwrap_or_else(|| format("settings-option-default-skin", None))
        };
        let mut place = FluentArgs::new();
        place.set("number", at + 1);
        place.set("count", count);
        let mut around = FluentArgs::new();
        around.set("previous", name((at + count - 1) % count));
        around.set("next", name((at + 1) % count));
        let words = SkinOsdWords {
            title: Arc::from(format("skin-osd-title", Some(&place))),
            name: Arc::from(name(at)),
            neighbours: Arc::from(format("skin-osd-neighbours", Some(&around))),
        };
        self.skin_osd.show(words, step, now_ns, &self.theme);
    }

    /// Makes `name` (`None`: the default skin) the skin in use: sets it on the settings
    /// (a preset belongs to its skin and goes, ADR-0194), has an open settings panel show
    /// the choice and its presets, and saves the settings. Allocates: a rare action of the
    /// player.
    pub(super) fn select_skin(&mut self, name: Option<String>) {
        for settings in std::iter::once(&mut self.settings).chain(self.editing.as_mut()) {
            if settings.skin.name != name {
                settings.skin.name.clone_from(&name);
                settings.skin.profile = None;
            }
        }
        // The open panel shows the new skin and its presets; closed, it asks for them when
        // it opens, so a key pressed in a play does no file work on this thread.
        let live = self.editing.as_ref().unwrap_or(&self.settings);
        if let Some(panel) = &mut self.panel {
            let (options, selected) = self.rows.skin_choice(live);
            panel
                .screen
                .set_dropdown(rows::skin_row(), options, selected);
            self.rows.refresh(&mut panel.screen, live);
            self.list_presets_for(name);
        } else if self.toolbar.popup_open() {
            self.list_presets_for(name);
        } else {
            self.presets_due = true;
        }
        self.save_request = Some(Box::new(self.settings.clone()));
        self.settings_changed = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previous_and_next_wrap_around() {
        let mut rng = 1;
        assert_eq!(pick(SkinSwitch::Next, 3, 0, &mut rng), Some(1));
        assert_eq!(pick(SkinSwitch::Next, 3, 2, &mut rng), Some(0));
        assert_eq!(pick(SkinSwitch::Previous, 3, 1, &mut rng), Some(0));
        assert_eq!(pick(SkinSwitch::Previous, 3, 0, &mut rng), Some(2));
    }

    #[test]
    fn a_list_of_fewer_than_two_does_nothing() {
        let mut rng = 1;
        for switch in [SkinSwitch::Previous, SkinSwitch::Next, SkinSwitch::Random] {
            assert_eq!(pick(switch, 0, 0, &mut rng), None);
            assert_eq!(pick(switch, 1, 0, &mut rng), None);
        }
    }

    #[test]
    fn a_current_past_the_end_counts_as_the_default_skin() {
        let mut rng = 1;
        assert_eq!(pick(SkinSwitch::Next, 3, 9, &mut rng), Some(1));
        assert_eq!(pick(SkinSwitch::Previous, 3, 9, &mut rng), Some(2));
        for _ in 0..50 {
            assert_ne!(pick(SkinSwitch::Random, 3, 9, &mut rng), Some(0));
        }
    }

    #[test]
    fn random_never_picks_the_current_and_reaches_every_other() {
        let mut rng = 0x9E37_79B9_7F4A_7C15;
        for len in [2, 3, 7] {
            for current in 0..len {
                let mut seen = vec![false; len];
                for _ in 0..400 {
                    let next = pick(SkinSwitch::Random, len, current, &mut rng).unwrap();
                    assert!(next < len);
                    assert_ne!(next, current);
                    seen[next] = true;
                }
                for (i, seen) in seen.iter().enumerate() {
                    assert_eq!(*seen, i != current, "len {len} current {current} entry {i}");
                }
            }
        }
    }

    #[test]
    fn the_scope_decides_where_the_keys_act() {
        use SkinHotkeyScope::*;
        // (playing, play menu shown)
        let states = [(false, false), (true, false), (true, true)];
        let acts = |scope| states.map(|(playing, menu)| allowed(scope, playing, menu));
        assert_eq!(acts(Everywhere), [true, true, true]);
        assert_eq!(acts(OutsidePlay), [true, false, true]);
        assert_eq!(acts(Menus), [true, false, false]);
    }
}
