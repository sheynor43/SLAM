//! Which interface sounds a tick makes (ADR-0254): what the screens show is compared with
//! the last tick, so a change sounds the same from the mouse and from the keyboard. Actions
//! that leave nothing to compare note their sounds where they are handled.

use slam_input::{InputEvent, InputKind, MouseButton};
use slam_ui::menu::{MenuCue, MenuItem};
use slam_ui::settings_screen::RowValue;
use slam_ui::song_select::{ModHover, Row};
use slam_ui::toolbar::Target;

use super::{AppScreen, ShellState};
use crate::menu_sounds::MenuSound;

/// A hold to confirm ticks this many times on its way.
const HOLD_TICKS: f32 = 8.0;

/// What the sounds compare with, as of the last tick. Never allocates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Seen {
    pub depth: usize,
    item: Option<MenuItem>,
    selected: Option<(u64, u64)>,
    random: u64,
    focus: usize,
    /// Panels that slide in and out.
    panels: [bool; 5],
    /// Lists, menus and sections that open in place.
    lists: [bool; 6],
    mods_open: bool,
    dragging: bool,
    hold_tick: u8,
    editor: u64,
    /// The parts under the pointer: a card, the mod select, the toolbar.
    hover: (Option<Row>, ModHover, Option<Target>),
    bar_pressed: Option<u64>,
    entrance: Option<u64>,
}

impl Default for Seen {
    /// The shell as it starts: the menu alone, so that the start makes no sound.
    fn default() -> Seen {
        Seen {
            depth: 1,
            item: None,
            selected: None,
            random: 0,
            focus: 0,
            panels: [false; 5],
            lists: [false; 6],
            mods_open: false,
            dragging: false,
            hold_tick: 0,
            editor: 0,
            hover: (None, ModHover::None, None),
            bar_pressed: None,
            entrance: None,
        }
    }
}

/// The sound of a row changed to `value`.
pub(super) fn of_value(value: RowValue) -> MenuSound {
    match value {
        RowValue::Toggle(true) => MenuSound::ToggleOn,
        RowValue::Toggle(false) => MenuSound::ToggleOff,
        RowValue::Slider(_) => MenuSound::SliderStep,
        RowValue::Choice(_) => MenuSound::Click,
    }
}

impl ShellState {
    fn seen(&self, now_ns: u64) -> Seen {
        let settings = self.settings_screen();
        let mods = self.song_select.mods();
        let top = self.stack.top();
        let hold = match top {
            AppScreen::Menu(menu) => menu.exit_progress(now_ns),
            AppScreen::SkinBuilder(builder) => builder.delete_progress(now_ns),
            AppScreen::HudLayouts(screen) => screen.delete_progress(now_ns),
            _ => mods.preset_menu().map_or(0.0, |menu| menu.hold),
        }
        .max(settings.map_or(0.0, |s| s.hold_progress(now_ns)))
        .max(self.toolbar.hold_progress(now_ns));
        let results = match top {
            AppScreen::Results(results) => Some(results),
            _ => None,
        };
        let editor = match top {
            AppScreen::HudEditor(editor) => Some(editor),
            _ => None,
        };
        Seen {
            depth: self.stack.depth(),
            item: match top {
                AppScreen::Menu(menu) => Some(menu.selected()),
                _ => self.ui_seen.item,
            },
            // By key: a list reordered under the selection is not the player's move.
            selected: self.song_select.selected_keys(),
            random: self.song_select.random_state(),
            focus: settings.map_or(0, |s| s.focus()),
            panels: [
                self.settings_open(),
                self.notifications.panel.is_open(),
                self.toolbar.player_open(),
                self.toolbar.queue_open(),
                results.is_some_and(|r| r.browsing()),
            ],
            lists: [
                settings.is_some_and(|s| s.list_open()),
                self.song_select.filter_bar().is_open(),
                mods.customisation().is_expanded(),
                mods.preset_menu().is_some() || mods.save_form().is_some(),
                self.toolbar.popup_open(),
                editor.is_some_and(|e| e.popup_open()),
            ],
            mods_open: mods.is_open(),
            dragging: self.toolbar.dragging() || editor.is_some_and(|e| e.document().is_dragging()),
            hold_tick: (hold * HOLD_TICKS) as u8,
            editor: editor.map_or(0, |e| e.structure()),
            hover: (
                self.song_select
                    .hovered()
                    .filter(|_| matches!(top, AppScreen::SongSelect) && !mods.is_open()),
                mods.hover(),
                self.toolbar.hover(),
            ),
            bar_pressed: results.and_then(|r| r.bar_pressed_at()),
            entrance: results
                .filter(|_| self.results_layout.board.is_some())
                .and_then(|r| r.entrance_at(now_ns)),
        }
    }

    /// Notes the sounds of what changed since the last tick.
    pub(super) fn note_ui_sounds(&mut self, events: &[InputEvent], now_ns: u64) {
        let now = self.seen(now_ns);
        let old = std::mem::replace(&mut self.ui_seen, now);
        // The play has its own sounds; its menus tell theirs by cues (ADR-0157).
        if matches!(self.stack.top(), AppScreen::Play(_)) {
            return;
        }
        let sounds = &mut self.ui_sounds;
        if now.depth != old.depth {
            sounds.push(if now.depth > old.depth && self.ui_play_pressed {
                MenuSound::MenuPlay
            } else if now.depth > old.depth {
                MenuSound::Enter
            } else {
                MenuSound::Back
            });
        }
        for (now, old) in now.panels.into_iter().zip(old.panels) {
            if now != old {
                sounds.push(if now {
                    MenuSound::Open
                } else {
                    MenuSound::Close
                });
            }
        }
        for (now, old) in now.lists.into_iter().zip(old.lists) {
            if now != old {
                sounds.push(if now {
                    MenuSound::Expand
                } else {
                    MenuSound::Collapse
                });
            }
        }
        if now.mods_open != old.mods_open {
            sounds.push(if now.mods_open {
                MenuSound::ModsOpen
            } else {
                MenuSound::ModsClose
            });
            if now.mods_open {
                sounds.push(MenuSound::ModColumn);
            }
        }
        // The player's own move: a selection appearing with the library or moved by the
        // search, whose list comes later, is not.
        let acted = events.iter().any(|e| {
            matches!(
                e.kind,
                InputKind::Key { down: true, .. }
                    | InputKind::MouseButton { .. }
                    | InputKind::MouseWheel { .. }
            )
        });
        if acted && old.selected.is_some() && now.selected != old.selected {
            sounds.push(if now.random != old.random {
                MenuSound::Random
            } else {
                MenuSound::SelectCard
            });
        }
        let moved = old.item.is_some() && now.item != old.item;
        if moved || (now.panels[0] && now.focus != old.focus) {
            sounds.push(MenuSound::Hover);
        }
        if now.dragging != old.dragging {
            sounds.push(if now.dragging {
                MenuSound::Grab
            } else {
                MenuSound::Drop
            });
        }
        if now.hold_tick > old.hold_tick {
            sounds.push_at(MenuSound::HoldTick, f32::from(now.hold_tick) / HOLD_TICKS);
        }
        if now.bar_pressed != old.bar_pressed && now.bar_pressed.is_some() {
            sounds.push(MenuSound::Click);
        }
        if now.depth == old.depth && now.editor != old.editor {
            // A slider of the editor changes the layout each tick it is dragged.
            let holding =
                matches!(self.stack.top(), AppScreen::HudEditor(editor) if editor.is_holding());
            sounds.push(if holding {
                MenuSound::SliderStep
            } else {
                MenuSound::Click
            });
        }
        // Only the pointer's own move: not a list scrolling or sorting itself under it.
        let pointed = events
            .iter()
            .any(|e| matches!(e.kind, InputKind::MouseMove { .. }));
        let onto = |now: bool, changed: bool| now && changed;
        if pointed
            && (onto(now.hover.0.is_some(), now.hover.0 != old.hover.0)
                || onto(now.hover.1 != ModHover::None, now.hover.1 != old.hover.1)
                || onto(now.hover.2.is_some(), now.hover.2 != old.hover.2))
        {
            sounds.push(MenuSound::Hover);
        }
        // The numbers count up while the ring fills, then the letter falls: its sound is the
        // blow's (ADR-0248, ADR-0297).
        if let Some(at) = now.entrance {
            let ms = |ms: f32| (f64::from(ms) * 1e6) as u64;
            let from = ms(self.theme.results_fill_delay_ms);
            let filled = from + ms(self.theme.results_fill_ms);
            let blow = filled + ms(self.theme.results_rank_ms);
            if (from..filled).contains(&at) {
                sounds.push(MenuSound::Tally);
            } else if at >= blow && old.entrance.is_some_and(|old| old < blow) {
                sounds.push(MenuSound::Rank);
            }
        }
        // These screens do not tell what a press did: any press on them is a soft click.
        let clicked = events.iter().any(|e| {
            matches!(
                e.kind,
                InputKind::MouseButton {
                    button: MouseButton::Left,
                    down: true
                }
            )
        });
        if clicked
            && matches!(
                self.stack.top(),
                AppScreen::SkinBuilder(_) | AppScreen::HudEditor(_)
            )
        {
            sounds.push(MenuSound::ClickSoft);
        }
        // The menu's buttons coming out of the logo and going back (ADR-0186).
        if let AppScreen::Menu(menu) = self.stack.top_mut()
            && let Some(cue) = menu.take_cue()
        {
            self.ui_sounds.push(match cue {
                MenuCue::Open => MenuSound::Logo,
                MenuCue::Close => MenuSound::Back,
            });
        }
        self.ui_play_pressed = false;
        self.note_typing_sounds();
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, in_song_select, results_data};
    use super::*;
    use crate::shell::ShellSnapshot;

    fn heard(s: &mut ShellState) -> Vec<MenuSound> {
        let noted = s.take_ui_sounds();
        MenuSound::ALL
            .into_iter()
            .filter(|sound| noted[sound.index()])
            .collect()
    }

    fn event(kind: InputKind) -> InputEvent {
        InputEvent { time_ns: 0, kind }
    }

    fn key(scancode: u16) -> InputEvent {
        event(InputKind::Key {
            scancode,
            down: true,
        })
    }

    fn quiet(s: &mut ShellState, snap: &mut ShellSnapshot, now: u64) {
        s.tick(now, &[], snap);
        let _ = heard(s);
    }

    #[test]
    fn selecting_a_beatmap_sounds_from_the_keyboard() {
        let (mut s, mut snap, _producer) = in_song_select();
        quiet(&mut s, &mut snap, at(1));
        s.tick(at(2), &[key(super::super::KEY_DOWN)], &mut snap);
        assert_eq!(heard(&mut s), [MenuSound::SelectCard]);
        s.tick(at(3), &[], &mut snap);
        assert_eq!(heard(&mut s), []);
    }

    #[test]
    fn a_press_on_an_empty_place_is_silent() {
        let (mut s, mut snap, _producer) = in_song_select();
        quiet(&mut s, &mut snap, at(1));
        let press = |down| {
            event(InputKind::MouseButton {
                button: MouseButton::Left,
                down,
            })
        };
        let away = event(InputKind::MouseMove { x: 640.0, y: 1.0 });
        s.tick(at(2), &[away], &mut snap);
        let _ = heard(&mut s);
        let before = s.ui_seen;
        s.tick(at(3), &[press(true)], &mut snap);
        s.tick(at(4), &[press(false)], &mut snap);
        assert_eq!(s.ui_seen, before);
        assert_eq!(heard(&mut s), []);
    }

    #[test]
    fn the_settings_panel_slides_in_and_out() {
        let (mut s, mut snap, _producer) = in_song_select();
        quiet(&mut s, &mut snap, at(1));
        s.open_settings(at(2));
        s.tick(at(2), &[], &mut snap);
        assert_eq!(heard(&mut s), [MenuSound::Open]);
        s.close_settings(at(3));
        s.tick(at(3), &[], &mut snap);
        assert_eq!(heard(&mut s), [MenuSound::Close]);
    }

    #[test]
    fn a_notification_sounds_by_its_kind() {
        let (mut s, mut snap, _producer) = in_song_select();
        quiet(&mut s, &mut snap, at(1));
        s.show_notice(slam_ui::toast::REPLAY_SAVED, at(2));
        assert_eq!(heard(&mut s), [MenuSound::Notify]);
    }

    #[test]
    fn a_screenshot_is_the_shutter_alone() {
        let (mut s, mut snap, _producer) = in_song_select();
        quiet(&mut s, &mut snap, at(1));
        s.request_screenshot();
        s.show_notice(crate::import::TOAST_SCREENSHOT_SAVED, at(2));
        assert_eq!(heard(&mut s), [MenuSound::Shutter]);
    }

    #[test]
    fn the_results_count_up_then_the_rank_lands_once() {
        let (mut s, mut snap, _producer) = in_song_select();
        s.finish_loading(at(1), Some(1));
        s.leave_play(at(2), Some(results_data(1)));
        let (mut tallies, mut ranks) = (0, 0);
        for ms in 0..3_000 {
            s.tick(at(3) + ms * 1_000_000, &[], &mut snap);
            let sounds = heard(&mut s);
            let tally = sounds.contains(&MenuSound::Tally);
            assert!(!(tally && ranks > 0), "counting after the rank");
            tallies += usize::from(tally);
            ranks += usize::from(sounds.contains(&MenuSound::Rank));
        }
        assert!(tallies > 100, "{tallies}");
        assert_eq!(ranks, 1);
    }

    #[test]
    fn a_hold_ticks_on_its_way() {
        let mut s = ShellState::new(slam_ui::theme::Theme::default(), 1280.0, 720.0, 1.0);
        let mut snap = Box::<ShellSnapshot>::default();
        quiet(&mut s, &mut snap, 1);
        let start = 10_000_000;
        s.tick(start, &[key(super::super::KEY_ESCAPE)], &mut snap);
        let mut ticks = 0;
        for ms in 1..3_000 {
            s.tick(start + ms * 1_000_000, &[], &mut snap);
            ticks += usize::from(heard(&mut s).contains(&MenuSound::HoldTick));
        }
        // The last tick of the hold is its end.
        assert!((6..=8).contains(&ticks), "{ticks}");
    }

    #[test]
    fn moving_onto_a_card_is_a_hover_once() {
        let (mut s, mut snap, _producer) = in_song_select();
        quiet(&mut s, &mut snap, at(1));
        let mut hovers = 0;
        // Down the right side, across the cards and the gaps between them.
        for (i, y) in (100..620).step_by(4).enumerate() {
            let y = y as f32;
            let move_to = event(InputKind::MouseMove { x: 1_100.0, y });
            let before = s.song_select.hovered();
            s.tick(at(2 + i as u64), &[move_to], &mut snap);
            let onto = s.song_select.hovered().is_some_and(|r| Some(r) != before);
            assert_eq!(heard(&mut s).contains(&MenuSound::Hover), onto, "{y}");
            hovers += usize::from(onto);
        }
        assert!(hovers >= 2, "{hovers}");
    }

    #[test]
    fn the_logo_and_play_have_their_own_sounds() {
        let mut s = ShellState::new(slam_ui::theme::Theme::default(), 1280.0, 720.0, 1.0);
        let mut snap = Box::<ShellSnapshot>::default();
        quiet(&mut s, &mut snap, 1);
        let mut run = |s: &mut ShellState, start: u64, events: &[InputEvent]| {
            s.tick(start, events, &mut snap);
            let mut all = heard(s);
            for ms in 1..1_500 {
                s.tick(start + ms * 1_000_000, &[], &mut snap);
                all.extend(heard(s));
            }
            all.retain(|sound| *sound != MenuSound::Hover);
            all
        };
        let click = [
            event(InputKind::MouseMove { x: 640.0, y: 360.0 }),
            event(InputKind::MouseButton {
                button: MouseButton::Left,
                down: true,
            }),
            event(InputKind::MouseButton {
                button: MouseButton::Left,
                down: false,
            }),
        ];
        assert_eq!(run(&mut s, at(0), &click), [MenuSound::Logo]);
        let enter = [key(super::super::KEY_ENTER)];
        assert_eq!(
            run(&mut s, at(2_000_000_000), &enter),
            [MenuSound::MenuPlay]
        );
    }

    #[test]
    fn no_sound_starts_again_every_tick() {
        for sound in MenuSound::ALL {
            assert!(sound.repeat_ns() >= 20_000_000, "{sound:?}");
        }
    }

    #[test]
    fn the_start_is_silent() {
        let mut s = ShellState::new(slam_ui::theme::Theme::default(), 1280.0, 720.0, 1.0);
        let mut snap = Box::<ShellSnapshot>::default();
        s.tick(1, &[], &mut snap);
        assert_eq!(heard(&mut s), []);
    }

    #[test]
    fn a_volume_step_is_pitched_by_the_level() {
        let (mut s, mut snap, _producer) = in_song_select();
        quiet(&mut s, &mut snap, at(1));
        let before = s.volume_levels();
        let mut levels = before;
        levels[2] = 0.25;
        s.set_volume_levels(before, levels);
        assert_eq!(s.ui_sounds.at()[MenuSound::SliderStep.index()], 0.25);
        assert_eq!(heard(&mut s), [MenuSound::SliderStep]);
    }
}
