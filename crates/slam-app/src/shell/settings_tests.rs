//! The settings screen in the shell: opening, editing, committing and saving.

use slam_engine::limiter::LimiterMode;
use slam_osu::replay::Actions;
use slam_play::Bindings;
use slam_play::input::Input;
use slam_ui::screen::TRANSITION_NS;
use slam_ui::settings_screen::{KeyValue, MouseKey, RowWidget};

use super::*;

/// A shell with the default settings.
fn state() -> ShellState {
    ShellState::new(Theme::default(), 1280.0, 720.0, 1.0).with_settings(test_settings())
}

fn test_settings() -> Settings {
    Settings::default()
}

/// The time a hold button takes, with margin (the theme's `hold_confirm_ms` is a second).
const HOLD_NS: u64 = 1_000_000_000;

fn key(scancode: u16) -> InputEvent {
    InputEvent {
        time_ns: 0,
        kind: InputKind::Key {
            scancode,
            down: true,
        },
    }
}

/// Opens the settings from the menu and lets the transition end.
fn opened(s: &mut ShellState, snap: &mut ShellSnapshot) {
    s.tick(0, &[key(KEY_DOWN), key(KEY_ENTER)], snap);
    assert!(s.settings_open());
    s.tick(TRANSITION_NS, &[], snap);
    // The General section's button holds the focus first; Tab goes on to the first Audio row,
    // where the tests below start.
    s.tick(LATER, &[key(KEY_TAB)], snap);
}

const LATER: u64 = 10 * TRANSITION_NS;

/// A little over the panel's slide.
const PANEL_NS: u64 = 300_000_000;

#[test]
fn the_menu_opens_the_settings_and_escape_closes_them() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[key(KEY_DOWN), key(KEY_ENTER)], &mut snap);
    assert!(snap.panel.is_some());
    assert!(s.settings_open());
    // The menu stays under the panel.
    s.tick(TRANSITION_NS, &[], &mut snap);
    assert_eq!(snap.layers.iter().flatten().count(), 1);
    s.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    assert!(!s.settings_open());
    // The panel slides out, then goes.
    s.tick(LATER + PANEL_NS * 2, &[], &mut snap);
    assert!(snap.panel.is_none());
    assert!(s.settings_screen().is_none());
}

#[test]
fn closing_without_a_change_saves_nothing() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    s.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    assert!(s.take_save_request().is_none());
    assert_eq!(*s.settings(), test_settings());
}

#[test]
fn edits_are_committed_and_saved_only_when_the_screen_closes() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    // The first row is the master volume, 100 %.
    s.tick(LATER, &[key(KEY_LEFT), key(KEY_LEFT)], &mut snap);
    assert_eq!(s.settings().audio.master_volume, 1.0);
    assert!(s.take_save_request().is_none());
    s.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    assert_eq!(s.settings().audio.master_volume, 0.98);
    let saved = s.take_save_request().expect("a save is asked for");
    assert_eq!(saved.audio.master_volume, 0.98);
    assert_eq!(*saved, *s.settings());
    assert!(s.take_save_request().is_none());
}

#[test]
fn the_frame_section_changes_the_draw_rates() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    // Audio, offset, keys, layout, skin, frame rates.
    let tabs = [key(KEY_TAB); 5];
    s.tick(LATER, &tabs, &mut snap);
    // The gameplay rate's list: on to no limit, VRR and "Custom", which brings the slider under
    // it, where the arrows change the rate by one hertz. Then the menu's list, one back.
    s.tick(LATER, &[key(KEY_RIGHT); 3], &mut snap);
    s.tick(LATER, &[key(KEY_DOWN), key(KEY_LEFT)], &mut snap);
    s.tick(LATER, &[key(KEY_DOWN), key(KEY_LEFT)], &mut snap);
    assert_eq!(s.settings().frame.draw, Settings::default().frame.draw);
    s.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    let frame = &s.settings().frame;
    // "Custom" starts from VRR's 58 on a display that does not tell its rate.
    assert_eq!(frame.draw, DrawRate::Hz(57.0));
    assert_eq!(frame.menu_draw, DrawRate::Refresh(8));
    assert_eq!(frame.update_hz, 1000.0);
}

#[test]
fn escape_closes_an_open_list_before_the_screen() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    s.tick(
        LATER,
        &[key(KEY_TAB), key(KEY_TAB), key(KEY_TAB)],
        &mut snap,
    );
    s.tick(LATER, &[key(KEY_ENTER)], &mut snap);
    s.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    assert!(s.settings_open());
    s.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    assert!(!s.settings_open());
}

#[test]
fn a_released_primary_button_ends_a_slider_drag() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    let layout = s
        .settings_layout
        .scrolled(settings_screen(&s).shown_scroll());
    let master = settings_screen(&s).slot(Row::MasterVolume as usize);
    let widget = slam_ui::widgets::SliderLayout::new(layout.widget(master), &s.theme, layout.scale);
    let (y, x) = (
        widget.hit.y + 2.0,
        widget.track.x + widget.track.width * 0.5,
    );
    let button = |down| InputEvent {
        time_ns: 0,
        kind: InputKind::MouseButton {
            button: MouseButton::Left,
            down,
        },
    };
    let at = |x: f32| InputEvent {
        time_ns: 0,
        kind: InputKind::MouseMove { x, y },
    };
    // Press at the middle, drag to the left end, release, move again.
    s.tick(LATER, &[at(x), button(true), at(widget.track.x)], &mut snap);
    s.tick(LATER, &[button(false), at(x)], &mut snap);
    // The clicked slider is active: Escape lets it go first, the next closes the panel.
    s.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    s.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    assert_eq!(s.settings().audio.master_volume, 0.0);
}

#[test]
fn gameplay_is_visible_while_a_play_is_on_a_layer() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    assert!(!s.gameplay_visible(0));
    s.tick(0, &[key(KEY_ENTER)], &mut snap);
    s.finish_loading(TRANSITION_NS, Some(7));
    assert!(s.playing());
    assert!(s.gameplay_visible(TRANSITION_NS));
    s.tick(2 * TRANSITION_NS, &[], &mut snap);
    assert!(s.gameplay_visible(2 * TRANSITION_NS));
    s.leave_play(3 * TRANSITION_NS, None);
    // Still leaving: the play goes out by its storyboard (ADR-0249).
    assert!(s.gameplay_visible(3 * TRANSITION_NS));
    let gone = 3 * TRANSITION_NS + 2_000_000_000;
    s.tick(gone, &[], &mut snap);
    assert!(!s.gameplay_visible(gone));
}

#[test]
fn a_shell_started_with_settings_shows_their_custom_rates_on_the_sliders() {
    let mut settings = Settings::default();
    settings.frame.menu_draw = DrawRate::Hz(75.0);
    settings.frame.update_hz = 1500.0;
    let s = state().with_settings(settings);
    let specs = s.rows().specs(s.settings());
    let RowKind::RateBare { value, .. } = specs[Row::MenuDrawHz as usize].kind else {
        panic!("a rate slider");
    };
    assert_eq!(value, 75.0);
    let RowKind::RateBare { value, .. } = specs[Row::UpdateHz as usize].kind else {
        panic!("a rate slider");
    };
    assert_eq!(value, 1500.0);
}

use crate::settings::DrawRate;
use slam_ui::settings_screen::RowKind;

pub(super) fn shell_with(link: crate::settings::saver::SaveLink) -> Shell {
    Shell {
        scaling: Default::default(),
        pointer: None,
        origins_moved: [false; 2],
        area_events: Vec::new(),
        play_events: Vec::new(),
        area_origin: [0.0; 2],
        play_origin: [0.0; 2],
        laid_out_for: None,
        tour: None,
        counters: Arc::default(),
        tour_events: Vec::new(),
        discord: crate::discord::Discord::disabled(),
        state: state(),
        host: None,
        surface: Arc::new(AtomicU64::new(0)),
        layout_size: 0,
        scale: slam_input::WindowScale::default(),
        pixels_per_point: 1.0,
        exited: Arc::new(AtomicBool::new(false)),
        close: slam_input::CloseRequest::default(),
        leaving_since: None,
        goodbye_until: None,
        os_cursor: slam_input::CursorVisibility::default(),
        draw_rate: DrawRateControl::new(),
        rate_switch: DrawRateSwitch::new(LimiterMode::Hz(1000.0)),
        update_rate: AppliedUpdateRate::new(UpdateRateControl::new(), 1000.0),
        // Nobody draws here: every picture counts as taken.
        look: crate::shell::look_fade::LookChange::new(
            &Settings::default(),
            Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)),
        ),
        ui_scale: ScaleMotion::new(1.0),
        saver: Some(link),
        text_input: slam_input::TextInput::default(),
        side_filtered: Vec::new(),
        mouse: slam_input::MouseSettings::default(),
        window: slam_input::WindowSettings::default(),
        window_sent: Settings::default().window.state(),
        position_sent: Settings::default().window.windowed_position,
        window_save_at: None,
        language: super::language::AppliedLanguage::new(
            Arc::new(slam_ui::i18n::Localizer::builtin().unwrap()),
            None,
            None,
            Theme::default(),
            slam_osu::RulesProfile::default(),
        ),
    }
}

/// The screens are laid out for their area of the window and the play for its own, and the
/// pointer is counted from there (ADR-0261).
#[test]
fn the_layouts_follow_the_scaled_area() {
    use crate::settings::{Scaling, ScalingMode};
    let size = |width: u64, height: u64| width << 32 | height;
    for (mode, screens, area, play) in [
        (ScalingMode::Off, [1920.0, 1080.0], [0.0; 2], [0.0; 2]),
        (
            ScalingMode::Everything,
            [960.0, 540.0],
            [480.0, 270.0],
            [0.0; 2],
        ),
        (
            ScalingMode::Gameplay,
            [1920.0, 1080.0],
            [0.0; 2],
            [480.0, 270.0],
        ),
    ] {
        let (link, _taken) = crate::settings::saver::detached(1);
        let mut shell = shell_with(link);
        let mut settings = shell.state.settings().clone();
        settings.scaling = Scaling {
            mode,
            width: 0.5,
            height: 0.5,
            x: 0.5,
            y: 0.5,
            ..Scaling::default()
        };
        shell.scaling.follow(&settings.scaling, false, 0, 100);
        shell.surface.store(size(1920, 1080), Ordering::Relaxed);
        shell.follow_surface();
        assert_eq!(shell.state.size, screens, "{mode:?}");
        assert_eq!((shell.area_origin, shell.play_origin), (area, play));
        // Minimised, the last layout stays.
        shell.surface.store(0, Ordering::Relaxed);
        shell.follow_surface();
        assert_eq!(shell.state.size, screens);
    }
}

/// What the window does on Alt+Enter or F11: moves its own wish to the next mode.
fn switch_window(shell: &Shell) -> WindowState {
    let mut state = shell.window.get();
    state.mode = state.mode.next();
    shell.window.set(state);
    state
}

#[test]
fn a_window_mode_switch_is_saved_and_not_sent_back() {
    use slam_input::WindowMode;
    let (link, mut taken) = crate::settings::saver::detached(1);
    let mut shell = shell_with(link);
    shell.apply_settings(0);
    // Nothing changed: the window keeps what it was opened with, nothing is saved.
    assert_eq!(shell.window.get(), WindowState::default());
    assert!(taken.pop().is_err());
    // Its report may be lost to a full ring: the wish word alone tells the shell.
    let switched = switch_window(&shell);
    shell.apply_settings(LATER);
    assert_eq!(shell.state.settings().window.mode, switched.mode);
    assert_eq!(shell.window.get(), switched);
    assert_eq!(taken.pop().unwrap().window.mode, switched.mode);
    // A change in the settings reaches the window.
    let mut settings = shell.state.settings().clone();
    settings.window.mode = WindowMode::Windowed;
    settings.window.windowed_size = [800, 600];
    shell.state = state().with_settings(settings);
    shell.apply_settings(LATER);
    assert_eq!(shell.window.get().mode, WindowMode::Windowed);
    assert_eq!(shell.window.get().windowed_size, [800, 600]);
}

#[test]
fn a_size_and_place_the_player_gave_the_window_are_saved_once_it_settles() {
    use slam_input::WindowMode;
    let (link, mut taken) = crate::settings::saver::detached(4);
    let mut shell = shell_with(link);
    shell.apply_settings(0);
    // What the window does when the player drags and resizes it.
    let resized = WindowState {
        windowed_size: [900, 700],
        display: 1,
        ..shell.window.get()
    };
    shell.window.set_position([0.25, 0.75]);
    shell.window.set(resized);
    shell.apply_settings(LATER);
    let window = shell.state.settings().window;
    assert_eq!(window.windowed_size, [900, 700]);
    assert_eq!(window.display, 1);
    assert_eq!(window.windowed_position, [0.25, 0.75]);
    // Not sent back, and not saved while the window may still be moving.
    assert_eq!(shell.window.get(), resized);
    assert!(taken.pop().is_err());
    shell.window.set_position([0.3, 0.75]);
    shell.apply_settings(LATER + WINDOW_SAVE_DELAY_NS / 2);
    shell.apply_settings(LATER + WINDOW_SAVE_DELAY_NS);
    assert!(taken.pop().is_err(), "the last move restarts the wait");
    shell.apply_settings(LATER + WINDOW_SAVE_DELAY_NS * 3 / 2);
    let saved = taken.pop().expect("saved once settled").window;
    assert_eq!(saved.windowed_position, [0.3, 0.75]);
    assert_eq!(saved.windowed_size, [900, 700]);
    shell.apply_settings(LATER * 2);
    assert!(taken.pop().is_err(), "saved once");
    // A mode switch is still saved at once.
    let mut switched = shell.window.get();
    switched.mode = WindowMode::Windowed.next();
    shell.window.set(switched);
    shell.apply_settings(LATER * 2);
    assert_eq!(taken.pop().unwrap().window.mode, switched.mode);
}

#[test]
fn a_move_of_the_window_keeps_an_edit_made_in_the_same_tick() {
    use slam_input::WindowMode;
    let (link, mut taken) = crate::settings::saver::detached(4);
    let mut shell = shell_with(link);
    let mut snap = ShellSnapshot::default();
    opened(&mut shell.state, &mut snap);
    shell.apply_settings(0);
    // The player picks windowed mode while the window reports a move.
    shell.state.editing.as_mut().expect("open").window.mode = WindowMode::Windowed;
    shell.window.set_position([0.1, 0.9]);
    shell.apply_settings(LATER);
    assert_eq!(edited(&shell.state).window.mode, WindowMode::Windowed);
    assert_eq!(edited(&shell.state).window.windowed_position, [0.1, 0.9]);
    assert_eq!(shell.window.get().mode, WindowMode::Windowed);
    assert_eq!(shell.window.position(), [0.1, 0.9]);
    // Dragged further while the edit is not committed: saved once settled, not each tick.
    while taken.pop().is_ok() {}
    shell.window.set_position([0.2, 0.9]);
    shell.apply_settings(LATER + 1);
    assert!(taken.pop().is_err());
    assert!(shell.window_save_at.is_some());
}

#[test]
fn window_place_and_minimise_edits_reach_the_window() {
    let (link, _taken) = crate::settings::saver::detached(1);
    let mut shell = shell_with(link);
    let mut snap = ShellSnapshot::default();
    opened(&mut shell.state, &mut snap);
    let editing = shell.state.editing.as_mut().expect("the screen is open");
    editing.window.windowed_size = [1024, 768];
    editing.window.windowed_position = [0.2, 0.4];
    editing.window.minimise_on_focus_loss = false;
    shell.apply_settings(LATER);
    assert_eq!(shell.window.get().windowed_size, [1024, 768]);
    assert_eq!(shell.window.position(), [0.2, 0.4]);
    assert!(!shell.window.minimise_on_focus_loss());
    // Sent, so not taken back as the window's own change.
    assert_eq!(shell.window_save_at, None);
}

#[test]
fn a_settings_change_racing_a_switch_loses_to_it() {
    use slam_input::WindowMode;
    let (link, mut taken) = crate::settings::saver::detached(1);
    let mut shell = shell_with(link);
    shell.apply_settings(0);
    // The window switches while the settings ask for another mode in the same tick.
    let switched = switch_window(&shell);
    let mut settings = shell.state.settings().clone();
    settings.window.mode = WindowMode::Borderless;
    assert_ne!(switched.mode, WindowMode::Borderless);
    shell.state = state().with_settings(settings);
    shell.apply_settings(LATER);
    // The window and the settings agree on the player's switch.
    assert_eq!(shell.window.get(), switched);
    assert_eq!(shell.state.settings().window.mode, switched.mode);
    assert_eq!(taken.pop().unwrap().window.mode, switched.mode);
    shell.apply_settings(LATER);
    assert_eq!(shell.window.get(), switched);
}

#[test]
fn window_mode_events_do_not_reach_the_screens() {
    let mut s = state();
    let mode = s.settings().window.mode.next();
    let mut snap = ShellSnapshot::default();
    s.tick(
        LATER,
        &[InputEvent {
            time_ns: 0,
            kind: InputKind::WindowMode(mode),
        }],
        &mut snap,
    );
    // The shell takes the mode from the window's wish, not from the event.
    assert_ne!(s.settings().window.mode, mode);
    assert!(s.take_save_request().is_none());
}

#[test]
fn a_new_window_scale_remaps_the_pointer() {
    let (link, _taken) = crate::settings::saver::detached(1);
    let mut shell = shell_with(link);
    shell
        .surface
        .store(crate::play::pack_size(2560, 1440), Ordering::Relaxed);
    shell.follow_surface();
    assert_eq!(shell.state.pixels_per_point, 1.0);
    // Same surface, the window moved to a 2× display.
    shell.scale = slam_input::WindowScale::fixed(2.0);
    shell.follow_surface();
    assert_eq!(shell.state.pixels_per_point, 2.0);
    shell.state.follow_pointer(&[InputEvent {
        time_ns: 0,
        kind: InputKind::MouseMove { x: 100.0, y: 50.0 },
    }]);
    assert_eq!(shell.state.cursor, [200.0, 100.0]);
}

#[test]
fn an_update_rate_edit_reaches_the_engine_before_the_screen_closes() {
    let (link, _taken) = crate::settings::saver::detached(1);
    let mut shell = shell_with(link);
    let control = UpdateRateControl::new();
    shell.update_rate = AppliedUpdateRate::new(control.clone(), 1000.0);
    let mut snap = ShellSnapshot::default();
    opened(&mut shell.state, &mut snap);
    // Audio, offset, keys, layout, skin, frame rates; the update rate is the third list.
    let tabs = [key(KEY_TAB); 5];
    shell.state.tick(LATER, &tabs, &mut snap);
    let to_update_rate = [key(KEY_DOWN), key(KEY_DOWN), key(KEY_RIGHT)];
    shell.state.tick(LATER, &to_update_rate, &mut snap);
    // At once, with the screen open (ADR-0230), and still after it closes.
    shell.apply_settings(LATER);
    assert_eq!(control.hz(), 2000.0);
    shell.state.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    shell.apply_settings(LATER);
    assert_eq!(control.hz(), 2000.0);
}

#[test]
fn a_save_the_full_ring_refused_is_retried_on_the_next_tick() {
    let (link, mut taken) = crate::settings::saver::detached(1);
    let mut shell = shell_with(link);
    let mut first = Settings::default();
    first.audio.master_volume = 0.5;
    // Fill the ring, then ask for another save.
    shell
        .saver
        .as_mut()
        .unwrap()
        .request(Box::new(first))
        .unwrap();
    let mut second = Settings::default();
    second.audio.master_volume = 0.25;
    shell.state.requeue_save_request(Box::new(second));
    shell.apply_settings(0);
    // Refused and kept.
    assert_eq!(taken.slots(), 1);
    assert!(shell.state.save_request.is_some());
    assert_eq!(taken.pop().unwrap().audio.master_volume, 0.5);
    shell.apply_settings(1);
    assert!(shell.state.save_request.is_none());
    assert_eq!(taken.pop().unwrap().audio.master_volume, 0.25);
}

fn mouse(button: MouseButton, down: bool) -> InputEvent {
    InputEvent {
        time_ns: 0,
        kind: InputKind::MouseButton { button, down },
    }
}

fn move_to(x: f32, y: f32) -> InputEvent {
    InputEvent {
        time_ns: 0,
        kind: InputKind::MouseMove { x, y },
    }
}

/// Opens the settings on the input section, opens the key bindings page with its button and
/// focuses its first row (left, slot 1).
fn on_keys(s: &mut ShellState, snap: &mut ShellSnapshot) {
    opened(s, snap);
    s.tick(LATER, &[key(KEY_TAB), key(KEY_TAB)], snap);
    assert_eq!(settings_screen(s).focus(), Row::KeyBindings as usize);
    s.tick(LATER, &[key(KEY_ENTER)], snap);
    assert!(settings_screen(s).page_open());
    assert_eq!(settings_screen(s).focus(), Row::LeftKey1 as usize);
}

/// Presses Down on the open page until `row` has the focus (the plates of a line are one stop).
fn focus_page_row(s: &mut ShellState, snap: &mut ShellSnapshot, row: Row) {
    for _ in 0..40 {
        if settings_screen(s).focus() == row as usize {
            return;
        }
        s.tick(LATER, &[key(KEY_DOWN)], snap);
    }
    panic!("{row:?} was not reached");
}

fn settings_screen(s: &ShellState) -> &SettingsScreen {
    s.settings_screen().expect("the settings panel is open")
}

fn edited(s: &ShellState) -> &Settings {
    s.editing.as_ref().expect("the screen is open")
}

const KEY_Q: u16 = 20;
const KEY_X: u16 = 27;
const KEY_Z: u16 = 29;

#[test]
fn a_key_the_menus_do_not_know_is_captured_and_saved_on_close() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    on_keys(&mut s, &mut snap);
    s.tick(LATER, &[key(KEY_ENTER)], &mut snap);
    assert!(settings_screen(&s).is_listening());
    s.tick(LATER, &[key(KEY_Q)], &mut snap);
    assert!(!settings_screen(&s).is_listening());
    assert_eq!(
        edited(&s).input.slot(Actions::LEFT, 0),
        Some(Input::Key(KEY_Q))
    );
    // Z was this slot's key and is gone; the settings in force wait for the close.
    assert_eq!(
        s.settings().input.slot(Actions::LEFT, 0),
        Some(Input::Key(KEY_Z))
    );
    // Escape leaves the page, then closes the panel.
    s.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    assert!(s.settings_open() && !settings_screen(&s).page_open());
    s.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    assert!(!s.settings_open());
    assert_eq!(
        s.settings().input.slot(Actions::LEFT, 0),
        Some(Input::Key(KEY_Q))
    );
    let saved = s.take_save_request().expect("a save is asked for");
    assert_eq!(saved.input.slot(Actions::LEFT, 0), Some(Input::Key(KEY_Q)));
}

#[test]
fn the_screen_shows_the_new_binding() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    on_keys(&mut s, &mut snap);
    s.tick(LATER, &[key(KEY_ENTER), key(KEY_Q)], &mut snap);
    let Some(RowWidget::Key(row)) = settings_screen(&s).widget(Row::LeftKey1 as usize) else {
        panic!("a key row");
    };
    assert_eq!(row.value(), KeyValue::Key(KEY_Q));
}

#[test]
fn escape_while_listening_cancels_and_keeps_the_screen_open() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    on_keys(&mut s, &mut snap);
    s.tick(LATER, &[key(KEY_ENTER), key(KEY_ESCAPE)], &mut snap);
    assert!(s.settings_open());
    assert!(!settings_screen(&s).is_listening());
    assert_eq!(*edited(&s), test_settings());
    // Then it leaves the page, then it closes.
    s.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    assert!(s.settings_open() && !settings_screen(&s).page_open());
    s.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    assert!(!s.settings_open());
    assert!(s.take_save_request().is_none());
}

#[test]
fn delete_while_listening_clears_the_slot() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    on_keys(&mut s, &mut snap);
    s.tick(LATER, &[key(KEY_ENTER), key(KEY_DELETE)], &mut snap);
    assert!(s.settings_open());
    // The mouse button moved up into the first slot.
    assert_eq!(
        edited(&s).input.slot(Actions::LEFT, 0),
        Some(Input::Mouse(MouseButton::Left))
    );
    assert_eq!(edited(&s).input.slot(Actions::LEFT, 1), None);
    let Some(RowWidget::Key(row)) = settings_screen(&s).widget(Row::LeftKey2 as usize) else {
        panic!("a key row");
    };
    assert_eq!(row.value(), KeyValue::Empty);
}

#[test]
fn a_click_starts_listening_and_the_next_press_of_any_button_is_captured() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    on_keys(&mut s, &mut snap);
    // Let the scroll to the focused row settle: the click lands where the layout says.
    s.tick(LATER * 2, &[], &mut snap);
    let screen = settings_screen(&s);
    let layout = s.settings_layout.scrolled(screen.shown_scroll());
    // The alternative plate of the left action's line.
    let plate = layout.plate(screen.slot(Row::LeftKey2 as usize), 1);
    let (x, y) = (plate.x + 4.0, plate.y + 4.0);
    s.tick(
        LATER * 2,
        &[
            move_to(x, y),
            mouse(MouseButton::Left, true),
            mouse(MouseButton::Left, false),
        ],
        &mut snap,
    );
    // The click itself was not taken as the binding.
    assert!(settings_screen(&s).is_listening());
    assert_eq!(*edited(&s), test_settings());
    s.tick(LATER, &[mouse(MouseButton::X1, true)], &mut snap);
    assert!(!settings_screen(&s).is_listening());
    assert!(s.settings_open());
    assert_eq!(
        edited(&s).input.slot(Actions::LEFT, 1),
        Some(Input::Mouse(MouseButton::X1))
    );
    // The primary button counts too.
    s.tick(LATER, &[key(KEY_DOWN), key(KEY_ENTER)], &mut snap);
    s.tick(LATER, &[mouse(MouseButton::Middle, true)], &mut snap);
    assert_eq!(
        edited(&s).input.slot(Actions::RIGHT, 0),
        Some(Input::Mouse(MouseButton::Middle))
    );
}

#[test]
fn a_taken_key_asks_and_keeping_changes_nothing() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    on_keys(&mut s, &mut snap);
    s.tick(LATER, &[key(KEY_ENTER), key(KEY_X)], &mut snap);
    let conflict = settings_screen(&s).conflict().copied().expect("asked");
    assert_eq!(conflict.row, Row::LeftKey1 as usize);
    assert_eq!(conflict.key, KeyValue::Key(KEY_X));
    assert_eq!(conflict.other, Some(Row::RightKey1 as usize));
    assert_eq!(*edited(&s), test_settings());
    // Escape keeps and does not close.
    s.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    assert!(s.settings_open());
    assert!(settings_screen(&s).conflict().is_none());
    assert_eq!(*edited(&s), test_settings());
    // Activate keeps by default.
    s.tick(
        LATER,
        &[key(KEY_ENTER), key(KEY_X), key(KEY_ENTER)],
        &mut snap,
    );
    assert!(settings_screen(&s).conflict().is_none());
    assert_eq!(*edited(&s), test_settings());
}

#[test]
fn applying_a_taken_key_moves_it() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    on_keys(&mut s, &mut snap);
    s.tick(
        LATER,
        &[key(KEY_ENTER), key(KEY_X), key(KEY_RIGHT), key(KEY_ENTER)],
        &mut snap,
    );
    assert!(settings_screen(&s).conflict().is_none());
    let input = &edited(&s).input;
    assert_eq!(input.slot(Actions::LEFT, 0), Some(Input::Key(KEY_X)));
    // X left the right button; its mouse button moved up.
    assert_eq!(
        input.slot(Actions::RIGHT, 0),
        Some(Input::Mouse(MouseButton::Right))
    );
    assert_eq!(input.slot(Actions::RIGHT, 1), None);
    let Some(RowWidget::Key(row)) = settings_screen(&s).widget(Row::RightKey2 as usize) else {
        panic!("a key row");
    };
    assert_eq!(row.value(), KeyValue::Empty);
    let Some(RowWidget::Key(row)) = settings_screen(&s).widget(Row::RightKey1 as usize) else {
        panic!("a key row");
    };
    assert_eq!(row.value(), KeyValue::Mouse(MouseKey::Right));
}

#[test]
fn the_reset_button_restores_the_default_bindings() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    on_keys(&mut s, &mut snap);
    s.tick(LATER, &[key(KEY_ENTER), key(KEY_Q)], &mut snap);
    assert_ne!(edited(&s).input.bindings, Bindings::default());
    let downs = [key(KEY_DOWN); Row::ResetKeys as usize - Row::LeftKey1 as usize];
    s.tick(LATER, &downs, &mut snap);
    // A hold: a tap does nothing, Enter held for the time does.
    s.tick(LATER, &[key(KEY_ENTER)], &mut snap);
    assert_ne!(edited(&s).input.bindings, Bindings::default());
    s.tick(LATER + HOLD_NS / 4, &[key_up(KEY_ENTER)], &mut snap);
    s.tick(LATER + HOLD_NS, &[], &mut snap);
    assert_ne!(edited(&s).input.bindings, Bindings::default());
    s.tick(LATER + HOLD_NS * 2, &[key(KEY_ENTER)], &mut snap);
    s.tick(LATER + HOLD_NS * 4, &[], &mut snap);
    assert_eq!(edited(&s).input.bindings, Bindings::default());
    let Some(RowWidget::Key(row)) = settings_screen(&s).widget(Row::LeftKey1 as usize) else {
        panic!("a key row");
    };
    assert_eq!(row.value(), KeyValue::Key(KEY_Z));
    // Back to the starting bindings: nothing to save.
    s.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    assert!(s.take_save_request().is_none());
}

const KEY_F9: u16 = 66;

fn with_fps_hotkey() -> ShellState {
    let mut s = state();
    s.settings.hotkeys.toggle_fps = Some(Combo::plain(Input::Key(KEY_F9)));
    s
}

#[test]
fn the_fps_hotkey_toggles_the_counter_on_the_menu_and_saves() {
    let mut s = with_fps_hotkey();
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    assert!(!snap.fps.show);
    s.tick(LATER, &[key(KEY_F9)], &mut snap);
    assert!(snap.fps.show);
    assert!(matches!(s.stack().top(), AppScreen::Menu(_)));
    let saved = s.take_save_request().expect("a save is asked for");
    assert!(saved.frame.show_fps);
    s.tick(LATER, &[key(KEY_F9)], &mut snap);
    assert!(!snap.fps.show);
    assert!(!s.settings().frame.show_fps);
}

#[test]
fn without_a_hotkey_nothing_toggles() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[key(KEY_F9)], &mut snap);
    assert!(!snap.fps.show);
    assert!(s.take_save_request().is_none());
}

#[test]
fn the_fps_hotkey_is_watched_while_the_play_has_the_input() {
    let mut s = with_fps_hotkey();
    s.watch_hotkeys(&[key(KEY_Q), key(KEY_F9)], 0);
    assert!(s.settings().frame.show_fps);
    assert!(s.take_save_request().is_some());
}

#[test]
fn the_snapshot_follows_the_edited_fps_settings() {
    let mut s = with_fps_hotkey();
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    s.editing.as_mut().unwrap().frame.fps_corner = slam_play::FpsCorner::TopLeft;
    s.editing.as_mut().unwrap().frame.fps_screens = crate::settings::FpsScreens::Menus;
    s.tick(LATER, &[], &mut snap);
    assert_eq!(snap.fps.corner, slam_play::FpsCorner::TopLeft);
    assert_eq!(snap.fps.screens, crate::settings::FpsScreens::Menus);
    // The hotkey changes the setting in force, the edited one and the row.
    s.tick(LATER, &[key(KEY_F9)], &mut snap);
    assert!(snap.fps.show);
    assert!(s.settings().frame.show_fps);
    assert!(edited(&s).frame.show_fps);
    let Some(RowWidget::Toggle(row)) = settings_screen(&s).widget(Row::ShowFps as usize) else {
        panic!("a toggle row");
    };
    assert!(row.value());
}

#[test]
fn the_fps_hotkey_row_captures_a_key_and_a_gameplay_key_asks() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    on_keys(&mut s, &mut snap);
    focus_page_row(&mut s, &mut snap, Row::ToggleFpsKey);
    s.tick(LATER, &[key(KEY_ENTER), key(KEY_F9)], &mut snap);
    assert_eq!(
        edited(&s).hotkeys.toggle_fps,
        Some(Combo::plain(Input::Key(KEY_F9)))
    );
    // Captured, not toggled: the hotkey in force is still unbound.
    assert!(!edited(&s).frame.show_fps);
    // Space skips in gameplay and a left click works the menus: refused, F11 stays.
    s.tick(LATER, &[key(KEY_ENTER), key(KEY_SPACE)], &mut snap);
    assert_eq!(
        edited(&s).hotkeys.toggle_fps,
        Some(Combo::plain(Input::Key(KEY_F9)))
    );
    let Some(RowWidget::Key(row)) = settings_screen(&s).widget(Row::ToggleFpsKey as usize) else {
        panic!("a key row");
    };
    assert_eq!(row.value(), KeyValue::Key(KEY_F9));
    s.tick(
        LATER,
        &[key(KEY_ENTER), mouse(MouseButton::Left, true)],
        &mut snap,
    );
    assert_eq!(
        edited(&s).hotkeys.toggle_fps,
        Some(Combo::plain(Input::Key(KEY_F9)))
    );
    assert!(settings_screen(&s).conflict().is_none());
    // Z is the left key: the screen asks before taking it.
    s.tick(LATER, &[key(KEY_ENTER), key(KEY_Z)], &mut snap);
    assert_eq!(
        settings_screen(&s).conflict().map(|c| c.other),
        Some(Some(Row::LeftKey1 as usize))
    );
    assert_eq!(
        edited(&s).hotkeys.toggle_fps,
        Some(Combo::plain(Input::Key(KEY_F9)))
    );
}

fn with_folder_commands() -> (
    ShellState,
    rtrb::Producer<crate::songs::Published>,
    rtrb::Consumer<crate::songs::Command>,
) {
    let (producer, link, commands) = crate::songs::link_with_commands();
    (state().with_songs(link), producer, commands)
}

fn published_folder(folder: &str) -> crate::songs::Published {
    let mut published = crate::songs::publish(&[], SongSelectStatus::Ready, Arc::from(""));
    published.folder = Arc::from(folder);
    published
}

#[test]
fn the_song_select_button_asks_for_the_folder_picker() {
    use crate::songs::Command;
    let (mut s, mut producer, mut commands) = with_folder_commands();
    let mut snap = ShellSnapshot::default();
    producer
        .push(published_folder(""))
        .unwrap_or_else(|_| panic!("ring"));
    s.tick(0, &[key(KEY_ENTER)], &mut snap);
    s.tick(TRANSITION_NS, &[], &mut snap);
    assert!(commands.pop().is_err());
    let b = s.song_layout.choose_folder;
    let click = [
        move_to(b.x + b.width / 2.0, b.y + b.height / 2.0),
        mouse(MouseButton::Left, true),
        mouse(MouseButton::Left, false),
    ];
    s.tick(LATER, &click, &mut snap);
    assert_eq!(commands.pop(), Ok(Command::PickFolder));
    // Enter does the same on an empty list.
    s.tick(LATER, &[key(KEY_ENTER)], &mut snap);
    assert_eq!(commands.pop(), Ok(Command::PickFolder));
    assert!(commands.pop().is_err());
}

#[test]
fn the_songs_folder_row_shows_the_folder_and_opens_the_picker() {
    use crate::songs::Command;
    let (mut s, mut producer, mut commands) = with_folder_commands();
    let mut snap = ShellSnapshot::default();
    producer
        .push(published_folder("/games/osu/Songs"))
        .unwrap_or_else(|_| panic!("ring"));
    opened(&mut s, &mut snap);
    // The folder arrived while the screen was open.
    s.tick(LATER, &[], &mut snap);
    assert_eq!(settings_screen(&s).value_text(), "/games/osu/Songs");
    let view = &snap.panel.as_ref().expect("the panel").settings;
    assert_eq!(&*view.value_text, "/games/osu/Songs");
    // The library section is the second from the end (Feedback follows); its only row is the
    // focused one.
    let tabs = [key(KEY_TAB); SECTIONS - 3];
    s.tick(LATER, &tabs, &mut snap);
    assert_eq!(settings_screen(&s).focus(), Row::SongsFolder as usize);
    s.tick(LATER, &[key(KEY_ENTER)], &mut snap);
    assert_eq!(commands.pop(), Ok(Command::PickFolder));
    // A new folder replaces the text; an unchanged one keeps the same `Arc`.
    producer
        .push(published_folder("/other"))
        .unwrap_or_else(|_| panic!("ring"));
    s.tick(LATER, &[], &mut snap);
    assert_eq!(settings_screen(&s).value_text(), "/other");
    let kept = Arc::clone(&s.songs_folder);
    producer
        .push(published_folder("/other"))
        .unwrap_or_else(|_| panic!("ring"));
    s.tick(LATER, &[], &mut snap);
    assert!(Arc::ptr_eq(&kept, &s.songs_folder));
    // Opened again later, the screen starts with the folder.
    s.tick(2 * LATER, &[key(KEY_ESCAPE)], &mut snap);
    s.tick(3 * LATER, &[key(KEY_ENTER)], &mut snap);
    assert_eq!(settings_screen(&s).value_text(), "/other");
}

#[test]
fn a_new_folder_brings_its_skins_and_survives_closing_the_screen() {
    use crate::songs::{Command, FolderChange};
    let (mut s, mut producer, mut commands) = with_folder_commands();
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    let mut published = published_folder("/picked/Songs");
    published.change = Some(Box::new(FolderChange {
        songs: Some("/picked/Songs".into()),
        skins: vec!["Alpha".to_owned(), "Beta".to_owned()],
        texts: None,
    }));
    producer.push(published).unwrap_or_else(|_| panic!("ring"));
    s.tick(LATER, &[], &mut snap);
    assert_eq!(
        s.settings().paths.songs.as_deref(),
        Some(std::path::Path::new("/picked/Songs"))
    );
    // The open screen's skin row lists the new skins (and the default one).
    let Some(RowWidget::Dropdown(skin)) = settings_screen(&s).widget(super::rows::skin_row())
    else {
        panic!("the skin row is a dropdown");
    };
    assert_eq!(skin.count(), 3);
    // The old values go back to the library thread.
    let Ok(Command::Retire(old)) = commands.pop() else {
        panic!("the change is handed back");
    };
    assert_eq!(old.songs, None);
    assert!(old.skins.is_empty());
    // Closing the screen keeps the library's folder.
    s.tick(2 * LATER, &[key(KEY_ESCAPE)], &mut snap);
    assert_eq!(
        s.settings().paths.songs.as_deref(),
        Some(std::path::Path::new("/picked/Songs"))
    );
}

/// Opens the settings on the keys section, focused on the high precision toggle.
fn on_mouse_rows(s: &mut ShellState, snap: &mut ShellSnapshot) -> usize {
    opened(s, snap);
    s.tick(
        LATER,
        &[
            key(KEY_TAB),
            key(KEY_TAB),
            key(KEY_DOWN),
            key(KEY_DOWN),
            key(KEY_DOWN),
        ],
        snap,
    );
    assert_eq!(settings_screen(s).focus(), Row::HighPrecisionMouse as usize);
    Row::HighPrecisionMouse as usize
}

#[test]
fn the_sensitivity_slider_is_locked_with_a_hint_until_high_precision_is_on() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    let toggle = on_mouse_rows(&mut s, &mut snap);
    let slider = Row::Sensitivity as usize;
    let off = !edited(&s).input.high_precision_mouse;
    // Whatever the platform's default is, bring the toggle to off first.
    if !off {
        s.tick(LATER, &[key(KEY_ENTER)], &mut snap);
    }
    assert!(!edited(&s).input.high_precision_mouse);
    assert!(settings_screen(&s).is_disabled(slider));
    assert!(settings_screen(&s).is_hinted(slider));
    // The toggle always shows what it does.
    assert!(settings_screen(&s).is_hinted(toggle));
    // The slider does not move while it is locked.
    s.tick(
        LATER,
        &[key(KEY_DOWN), key(KEY_DOWN), key(KEY_RIGHT)],
        &mut snap,
    );
    assert_eq!(edited(&s).input.sensitivity, 1.0);
    // Turning high precision on unlocks it; the toggle's hint (and the platform's warning where
    // it applies) stays.
    s.tick(
        LATER,
        &[key(KEY_UP), key(KEY_UP), key(KEY_ENTER)],
        &mut snap,
    );
    assert!(edited(&s).input.high_precision_mouse);
    assert!(!settings_screen(&s).is_disabled(slider));
    assert!(!settings_screen(&s).is_hinted(slider));
    assert!(settings_screen(&s).is_hinted(toggle));
    s.tick(
        LATER,
        &[key(KEY_DOWN), key(KEY_DOWN), key(KEY_RIGHT)],
        &mut snap,
    );
    assert_eq!(edited(&s).input.sensitivity, 1.01);
}

#[test]
fn the_screen_opens_with_the_states_of_the_saved_settings() {
    let mut settings = Settings::default();
    settings.input.high_precision_mouse = true;
    let mut s = state().with_settings(settings);
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    let slider = Row::Sensitivity as usize;
    assert!(!settings_screen(&s).is_disabled(slider));
    assert!(!settings_screen(&s).is_hinted(slider));
}

#[test]
fn mouse_edits_reach_the_input_thread_at_once() {
    let (link, _taken) = crate::settings::saver::detached(1);
    let mut shell = shell_with(link);
    let mut snap = ShellSnapshot::default();
    let mouse = shell.mouse.clone();
    shell.apply_settings(LATER);
    assert_eq!(mouse.is_relative(), cfg!(target_os = "windows"));
    assert_eq!(mouse.sensitivity(), 1.0);
    on_mouse_rows(&mut shell.state, &mut snap);
    if !edited(&shell.state).input.high_precision_mouse {
        shell.state.tick(LATER, &[key(KEY_ENTER)], &mut snap);
    }
    shell.state.tick(
        LATER,
        &[key(KEY_DOWN), key(KEY_DOWN), key(KEY_RIGHT), key(KEY_RIGHT)],
        &mut snap,
    );
    // The screen is still open, nothing is committed.
    assert!(shell.state.editing.is_some());
    shell.apply_settings(LATER);
    assert!(mouse.is_relative());
    assert_eq!(mouse.sensitivity(), 1.02);
    // Closing commits the edit; the thread keeps it.
    shell.state.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    shell.apply_settings(LATER);
    assert!(mouse.is_relative());
    assert_eq!(mouse.sensitivity(), 1.02);
}

#[test]
fn a_window_mode_switch_reaches_an_open_settings_screen() {
    use slam_input::WindowMode;
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    // The edited copy differs from the settings in force (as a mode row will allow).
    s.editing.as_mut().unwrap().window.mode = WindowMode::Borderless;
    let applied = s.settings().window;
    let mut before = applied.state();
    before.mode = WindowMode::Borderless;
    let after = (applied.state(), applied.windowed_position);
    assert!(!s.window_reported((before, applied.windowed_position), after));
    assert_eq!(edited(&s).window.mode, applied.mode);
    // Same mode in force: nothing to save.
    assert!(s.take_save_request().is_none());
}

#[test]
fn display_lists_reach_an_open_settings_screen_and_go_back() {
    let (sender, link, _views, _thread) =
        crate::displays::spawn(Box::new(|_, _| None), Box::new(|| 0)).expect("thread starts");
    let mut s = state().with_displays(link);
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    let display_row = super::rows::display_rows()[0];
    assert!(settings_screen(&s).is_hidden(display_row));
    let display = slam_input::Display {
        name: "Test".to_owned(),
        bounds: [0, 0, 1920, 1080],
        usable: [0, 0, 1920, 1080],
        modes: vec![[1920, 1080], [1280, 720]],
    };
    sender
        .send(slam_input::Displays {
            list: vec![display.clone(), display],
            primary: 0,
            windowed_size: [1366, 768],
        })
        .expect("thread listens");
    for _ in 0..200 {
        s.tick(LATER, &[], &mut snap);
        if !settings_screen(&s).is_hidden(display_row) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!settings_screen(&s).is_hidden(display_row));
    let Some(RowWidget::Dropdown(display)) = settings_screen(&s).widget(display_row) else {
        panic!("the display row is a dropdown");
    };
    assert_eq!((display.count(), display.selected()), (2, 0));
}

#[test]
fn window_edits_reach_the_window_before_the_screen_closes() {
    use slam_input::WindowMode;
    let (link, _taken) = crate::settings::saver::detached(1);
    let mut shell = shell_with(link);
    let mut snap = ShellSnapshot::default();
    opened(&mut shell.state, &mut snap);
    let editing = shell.state.editing.as_mut().expect("the screen is open");
    editing.window.mode = WindowMode::Windowed;
    editing.window.windowed_size = [1024, 768];
    shell.apply_settings(LATER);
    assert_eq!(shell.window.get().mode, WindowMode::Windowed);
    assert_eq!(shell.window.get().windowed_size, [1024, 768]);
    // An Alt+Enter meanwhile lands in the edits too, and is not undone.
    let switched = switch_window(&shell);
    shell.apply_settings(LATER);
    assert_eq!(edited(&shell.state).window.mode, switched.mode);
    shell.apply_settings(LATER);
    assert_eq!(shell.window.get(), switched);
}

#[test]
fn committed_settings_in_another_language_switch_the_interface() {
    let (link, _taken) = crate::settings::saver::detached(1);
    let mut shell = shell_with(link);
    let localizer = Arc::new(slam_ui::i18n::Localizer::builtin().unwrap());
    shell.language = super::language::AppliedLanguage::new(
        Arc::clone(&localizer),
        None,
        None,
        Theme::default(),
        slam_osu::RulesProfile::default(),
    );
    shell.apply_settings(0);
    assert_eq!(localizer.generation(), 0);
    let mut settings = shell.state.settings().clone();
    settings.general.language = Some("ru".to_owned());
    shell.state = state().with_settings(settings);
    shell.apply_settings(LATER);
    assert_eq!(localizer.format("settings-layout-language", None), "Язык");
    shell.apply_settings(LATER);
    assert_eq!(localizer.generation(), 1, "switched once");
}

#[test]
fn a_language_picked_on_the_open_settings_screen_switches_at_once() {
    let (link, _taken) = crate::settings::saver::detached(1);
    let mut shell = shell_with(link);
    let localizer = Arc::new(slam_ui::i18n::Localizer::builtin().unwrap());
    shell.language = super::language::AppliedLanguage::new(
        Arc::clone(&localizer),
        None,
        None,
        Theme::default(),
        slam_osu::RulesProfile::default(),
    );
    let mut snap = ShellSnapshot::default();
    opened(&mut shell.state, &mut snap);
    shell.apply_settings(0);
    shell.state.editing.as_mut().expect("open").general.language = Some("ru".to_owned());
    shell.apply_settings(LATER);
    assert_eq!(localizer.format("settings-layout-language", None), "Язык");
    assert!(
        shell.state.settings().general.language.is_none(),
        "not committed yet"
    );
}

#[test]
fn a_language_switch_on_the_open_screen_lists_the_devices_again() {
    let (link, _taken) = crate::settings::saver::detached(1);
    let mut shell = shell_with(link);
    let mut snap = ShellSnapshot::default();
    opened(&mut shell.state, &mut snap);
    // Opening asked for the list already.
    let _ = shell.state.take_device_list_request();
    shell.apply_settings(0);
    assert!(shell.state.take_device_list_request().is_none());
    shell.state.editing.as_mut().expect("open").general.language = Some("ru".to_owned());
    shell.apply_settings(LATER);
    assert!(shell.state.take_device_list_request().is_some());
}

fn repeat(scancode: u16) -> InputEvent {
    InputEvent {
        time_ns: 0,
        kind: InputKind::KeyRepeat { scancode },
    }
}

#[test]
fn held_arrows_walk_and_step_the_settings_but_not_the_language() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    s.tick(
        LATER,
        &[repeat(KEY_PAGE_DOWN), repeat(KEY_PAGE_DOWN)],
        &mut snap,
    );
    assert_eq!(settings_screen(&s).section(), 3);
    s.tick(LATER, &[key(KEY_TAB)], &mut snap);
    assert_eq!(settings_screen(&s).focus(), Row::Language as usize);
    // A held arrow would switch the language again and again.
    s.tick(LATER, &[repeat(KEY_RIGHT), repeat(KEY_LEFT)], &mut snap);
    assert!(s.editing.as_ref().expect("open").general.language.is_none());
    s.tick(LATER, &[key(KEY_RIGHT)], &mut snap);
    assert!(s.editing.as_ref().expect("open").general.language.is_some());
    // Elsewhere the repeats walk the rows and step the values.
    s.tick(LATER, &[repeat(KEY_DOWN), repeat(KEY_DOWN)], &mut snap);
    assert_eq!(settings_screen(&s).focus(), Row::ScreenMode as usize);
    let mode = s.editing.as_ref().expect("open").window.mode;
    s.tick(LATER, &[repeat(KEY_LEFT)], &mut snap);
    assert_ne!(s.editing.as_ref().expect("open").window.mode, mode);
    // Neither Enter nor Escape repeats.
    s.tick(LATER, &[repeat(KEY_ESCAPE), repeat(KEY_ENTER)], &mut snap);
    assert!(s.settings_open());
}

#[test]
fn a_key_held_past_its_capture_does_not_walk_until_released() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    on_keys(&mut s, &mut snap);
    s.tick(LATER, &[key(KEY_ENTER), key(KEY_DOWN)], &mut snap);
    assert_eq!(
        edited(&s).input.slot(Actions::LEFT, 0),
        Some(Input::Key(KEY_DOWN))
    );
    s.tick(LATER, &[repeat(KEY_DOWN), repeat(KEY_DOWN)], &mut snap);
    assert_eq!(settings_screen(&s).focus(), Row::LeftKey1 as usize);
    let up = InputEvent {
        time_ns: 0,
        kind: InputKind::Key {
            scancode: KEY_DOWN,
            down: false,
        },
    };
    s.tick(LATER, &[up, repeat(KEY_DOWN)], &mut snap);
    // The next line of the page: the left action's two plates are one stop.
    assert_eq!(settings_screen(&s).focus(), Row::RightKey1 as usize);
}

const KEY_O: u16 = 18;
const KEY_P: u16 = 19;
const KEY_LCTRL: u16 = 224;
const KEY_LSHIFT: u16 = 225;

fn key_up(scancode: u16) -> InputEvent {
    InputEvent {
        time_ns: 0,
        kind: InputKind::Key {
            scancode,
            down: false,
        },
    }
}

fn text(text: &str) -> InputEvent {
    InputEvent {
        time_ns: 0,
        kind: InputKind::Text(slam_input::TextChunk::new(text).unwrap()),
    }
}

/// Presses `scancode` with the modifiers already held and lets it go.
fn tap(s: &mut ShellState, snap: &mut ShellSnapshot, now: u64, scancode: u16) {
    s.tick(now, &[key(scancode), key_up(scancode)], snap);
}

fn with_localizer() -> ShellState {
    let mut s = state();
    s.set_localizer(Arc::new(
        slam_ui::i18n::Localizer::builtin().expect("the built-in languages"),
    ));
    s
}

#[test]
fn ctrl_o_opens_and_closes_the_panel_on_the_menu() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[key(KEY_LCTRL)], &mut snap);
    tap(&mut s, &mut snap, 1, KEY_O);
    assert!(s.settings_open());
    assert!(snap.panel.is_some());
    assert!(matches!(s.stack().top(), AppScreen::Menu(_)));
    s.tick(LATER, &[], &mut snap);
    assert_eq!(snap.panel.as_ref().unwrap().openness, 1.0);
    tap(&mut s, &mut snap, LATER, KEY_O);
    assert!(!s.settings_open());
    s.tick(LATER + PANEL_NS, &[], &mut snap);
    assert!(snap.panel.is_none());
    assert!(s.settings_screen().is_none());
}

#[test]
fn ctrl_o_opens_and_closes_the_panel_on_the_song_select() {
    let (mut s, mut snap, _producer) = super::tests::in_song_select();
    let t = super::tests::at(1);
    s.tick(t, &[key(KEY_LCTRL)], &mut snap);
    tap(&mut s, &mut snap, t, KEY_O);
    assert!(s.settings_open());
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    tap(&mut s, &mut snap, t + LATER, KEY_O);
    assert!(!s.settings_open());
    s.tick(t + LATER + PANEL_NS, &[], &mut snap);
    assert!(s.settings_screen().is_none());
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
}

#[test]
fn plain_o_does_not_toggle_the_panel() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    tap(&mut s, &mut snap, 1, KEY_O);
    assert!(!s.settings_open());
    // Nor with a different modifier set.
    s.tick(2, &[key(KEY_LCTRL), key(KEY_LSHIFT)], &mut snap);
    tap(&mut s, &mut snap, 3, KEY_O);
    assert!(!s.settings_open());
}

#[test]
fn rebinding_the_settings_hotkey_moves_the_toggle() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    on_keys(&mut s, &mut snap);
    focus_page_row(&mut s, &mut snap, Row::ToggleSettingsKey);
    // The modifiers alone do not end the capture.
    s.tick(
        LATER,
        &[key(KEY_ENTER), key(KEY_LCTRL), key(KEY_LSHIFT)],
        &mut snap,
    );
    assert!(settings_screen(&s).is_listening());
    s.tick(LATER, &[key(KEY_P)], &mut snap);
    assert!(!settings_screen(&s).is_listening());
    let combo = Combo {
        mods: Mods::CTRL.with(Mods::SHIFT),
        input: Input::Key(KEY_P),
    };
    assert_eq!(edited(&s).hotkeys.toggle_settings, Some(combo));
    s.tick(
        LATER,
        &[key_up(KEY_P), key_up(KEY_LCTRL), key_up(KEY_LSHIFT)],
        &mut snap,
    );
    // Escape leaves the page and closes the panel: the new binding is in force.
    s.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    s.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    assert_eq!(s.settings().hotkeys.toggle_settings, Some(combo));
    let t = 2 * LATER;
    s.tick(t, &[], &mut snap);
    assert!(s.settings_screen().is_none());

    s.tick(t, &[key(KEY_LCTRL)], &mut snap);
    tap(&mut s, &mut snap, t, KEY_O);
    assert!(!s.settings_open(), "Ctrl+O no longer toggles");
    s.tick(t, &[key_up(KEY_LCTRL)], &mut snap);
    s.tick(t, &[key(KEY_LCTRL), key(KEY_LSHIFT)], &mut snap);
    tap(&mut s, &mut snap, t, KEY_P);
    assert!(s.settings_open(), "Ctrl+Shift+P does");
    // Ctrl+P alone is not it.
    let t = 3 * LATER;
    tap(&mut s, &mut snap, t, KEY_P);
    assert!(!s.settings_open());
}

#[test]
fn the_text_of_a_captured_key_does_not_reach_the_search() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    on_keys(&mut s, &mut snap);
    let scroll = snap.panel.as_ref().unwrap().settings.scroll;
    s.tick(LATER, &[key(KEY_ENTER), key(KEY_Q), text("q")], &mut snap);
    assert!(!settings_screen(&s).is_listening());
    assert!(settings_screen(&s).search().is_empty());
    // Held, the key repeats its text; none of it is typed either.
    s.tick(LATER, &[text("q"), key_up(KEY_Q)], &mut snap);
    let screen = settings_screen(&s);
    assert!(screen.search().is_empty());
    assert_eq!(screen.focus(), Row::LeftKey1 as usize);
    assert_eq!(snap.panel.as_ref().unwrap().settings.scroll, scroll);
    assert_eq!(
        edited(&s).input.slot(Actions::LEFT, 0),
        Some(Input::Key(KEY_Q))
    );
    // Released, the next key types again.
    s.tick(LATER, &[key(KEY_X), text("x")], &mut snap);
    assert_eq!(settings_screen(&s).search().as_str(), "x");
}

#[test]
fn text_typed_over_the_panel_searches_its_rows() {
    let mut s = with_localizer();
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[key(KEY_LCTRL)], &mut snap);
    tap(&mut s, &mut snap, 1, KEY_O);
    s.tick(LATER, &[key(KEY_LEFT)], &mut snap);
    assert!(settings_screen(&s).search().is_empty());
    s.tick(LATER, &[text("vol"), text("ume")], &mut snap);
    let screen = settings_screen(&s);
    assert!(screen.searching());
    assert_eq!(screen.search().as_str(), "volume");
    let view = &snap.panel.as_ref().unwrap().settings;
    let shown = view.hidden[..view.len].iter().filter(|h| !**h).count();
    assert!(shown > 0 && shown < view.len, "{shown} of {}", view.len);
    // The menu under the panel got no text.
    assert!(matches!(s.stack().top(), AppScreen::Menu(_)));
}

#[test]
fn escape_clears_the_search_and_then_closes() {
    let mut s = with_localizer();
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[key(KEY_LCTRL)], &mut snap);
    tap(&mut s, &mut snap, 1, KEY_O);
    s.tick(LATER, &[text("volume")], &mut snap);
    assert!(settings_screen(&s).searching());
    tap(&mut s, &mut snap, LATER, KEY_ESCAPE);
    assert!(s.settings_open());
    assert!(!settings_screen(&s).searching());
    tap(&mut s, &mut snap, LATER, KEY_ESCAPE);
    assert!(!s.settings_open());
}

/// A press and release at `x`, `y`: the primary button.
fn click_events(x: f32, y: f32) -> [InputEvent; 3] {
    [
        move_to(x, y),
        mouse(MouseButton::Left, true),
        mouse(MouseButton::Left, false),
    ]
}

#[test]
fn a_press_and_release_outside_the_panel_closes_it() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    let width = s.settings_layout.width();
    s.tick(LATER, &click_events(width + 20.0, 300.0), &mut snap);
    assert!(!s.settings_open());

    // Pressed inside, released outside: stays.
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    let width = s.settings_layout.width();
    s.tick(
        LATER,
        &[
            move_to(width * 0.5, 300.0),
            mouse(MouseButton::Left, true),
            move_to(width + 20.0, 300.0),
            mouse(MouseButton::Left, false),
        ],
        &mut snap,
    );
    assert!(s.settings_open());

    // Pressed outside, released inside: stays too.
    s.tick(
        LATER,
        &[
            move_to(width + 20.0, 300.0),
            mouse(MouseButton::Left, true),
            move_to(width * 0.5, 300.0),
            mouse(MouseButton::Left, false),
        ],
        &mut snap,
    );
    assert!(s.settings_open());
}

#[test]
fn the_panel_opens_over_a_play_only_with_its_menu() {
    let (mut s, mut snap, _producer) = super::tests::in_song_select();
    let t = super::tests::at(1);
    s.tick(t, &[key(KEY_ENTER)], &mut snap);
    let start = 2 * TRANSITION_NS;
    s.finish_loading(start, Some(1));
    assert_eq!(*s.stack().top(), AppScreen::Play(1));
    let t = start + TRANSITION_NS;
    s.tick(t, &[], &mut snap);

    s.follow_pointer(&[key(KEY_LCTRL)]);
    s.watch_hotkeys(&[key(KEY_O)], 0);
    s.tick(t + 1, &[key(KEY_O)], &mut snap);
    assert!(!s.settings_open());
    assert!(!s.settings_allowed());

    s.set_play_menu(true);
    assert!(s.settings_allowed());
    s.tick(t + 2, &[key_up(KEY_O), key(KEY_O)], &mut snap);
    assert!(s.settings_open());
    assert!(snap.panel.is_some());
    assert_eq!(*s.stack().top(), AppScreen::Play(1));
}

#[test]
fn the_snapshot_carries_the_song_select_dim() {
    // The main menu dims its background by the theme's token (ADR-0119).
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.tick(LATER, &[], &mut snap);
    assert_eq!(snap.background_dim, s.theme().menu_background_dim);
    assert!(snap.menu_background);

    let (mut s, mut snap, _producer) = super::tests::in_song_select();
    let t = super::tests::at(1);
    s.tick(t, &[], &mut snap);
    assert!((snap.background_dim - 0.58).abs() < 1e-6);
    s.editing = Some(s.settings.clone());
    s.editing.as_mut().unwrap().song_select.background_dim = 0.25;
    s.tick(t, &[], &mut snap);
    assert!((snap.background_dim - 0.25).abs() < 1e-6);
}

/// Ticks a shell asked to quit at `LATER`, `after` ns later; how long it has been leaving and whether the
/// window may close.
fn quitting(shell: &mut Shell, after: u64) -> (Option<u64>, bool) {
    let info = slam_engine::TickInfo {
        now_ns: LATER + after,
        deadline_ns: LATER + after,
        by_input: false,
    };
    let mut snap = ShellSnapshot::default();
    slam_engine::Update::tick(shell, &info, &[], &mut snap);
    (snap.leaving_ns, shell.exited.load(Ordering::Relaxed))
}

#[test]
fn the_picture_goes_black_before_the_window_closes() {
    let (link, _taken) = crate::settings::saver::detached(1);
    let mut shell = shell_with(link);
    shell.state.quit_request = true;
    quitting(&mut shell, 0);
    let end = slam_ui::outro::LENGTH_NS;
    assert_eq!(quitting(&mut shell, end / 2), (Some(end / 2), false));
    assert_eq!(quitting(&mut shell, end), (Some(end), true));
    // Whatever slot is shown last, it is black.
    assert_eq!(quitting(&mut shell, 2 * end), (Some(2 * end), true));
}

#[test]
fn without_animations_or_during_the_intro_the_window_closes_at_once() {
    let (link, _taken) = crate::settings::saver::detached(1);
    let mut shell = shell_with(link);
    shell.state.settings.general.animations = slam_ui::theme::Animations::Off;
    shell.state.quit_request = true;
    assert_eq!(quitting(&mut shell, 0), (None, true));

    let (link, _taken) = crate::settings::saver::detached(1);
    let mut shell = shell_with(link);
    shell.state = state().with_intro(
        slam_ui::intro::IntroKind::Rifts,
        Arc::new(AtomicBool::new(true)),
    );
    shell.state.quit_request = true;
    assert_eq!(quitting(&mut shell, 0), (None, true));
}

#[test]
fn the_menu_cursor_style_hides_the_os_cursor_and_reaches_the_snapshot_live() {
    use slam_ui::cursor::CursorStyle;
    let (link, _taken) = crate::settings::saver::detached(1);
    let mut shell = shell_with(link);
    let info = slam_engine::TickInfo {
        now_ns: LATER,
        deadline_ns: LATER,
        by_input: false,
    };
    let mut snap = ShellSnapshot::default();
    for (style, hidden) in [
        (CursorStyle::Slam, true),
        (CursorStyle::Skin, true),
        (CursorStyle::System, false),
    ] {
        shell.state.settings.general.menu_cursor = style;
        slam_engine::Update::tick(&mut shell, &info, &[], &mut snap);
        assert_eq!(snap.menu_cursor.style, style);
        assert_eq!(shell.os_cursor.is_hidden(), hidden, "{style:?}");
    }
}

#[test]
fn pressing_a_feedback_row_asks_to_open_its_page_once() {
    use crate::feedback::Kind;
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    // The Feedback section is the last: Tab walks to it (the hidden Tablet section is skipped)
    // and focuses its first row.
    let tabs = [key(KEY_TAB); SECTIONS - 2];
    s.tick(LATER, &tabs, &mut snap);
    assert_eq!(settings_screen(&s).focus(), Row::FeedbackBug as usize);
    assert_eq!(s.take_feedback_request(), None);
    s.tick(LATER, &[key(KEY_ENTER)], &mut snap);
    assert_eq!(s.take_feedback_request(), Some(Kind::Bug));
    assert_eq!(s.take_feedback_request(), None);
    // The links occupy separate rows. Right leaves the focus in place.
    s.tick(LATER, &[key(KEY_RIGHT)], &mut snap);
    assert_eq!(settings_screen(&s).focus(), Row::FeedbackBug as usize);
    s.tick(LATER, &[key(KEY_DOWN), key(KEY_ENTER)], &mut snap);
    assert_eq!(s.take_feedback_request(), Some(Kind::Feature));
    s.tick(LATER, &[key(KEY_DOWN), key(KEY_ENTER)], &mut snap);
    assert_eq!(s.take_feedback_request(), Some(Kind::Github));
}

#[test]
fn the_volume_overlay_moves_the_open_settings_sliders_and_edits() {
    use slam_ui::settings_screen::RowWidget;
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    let alt = key(KEY_LEFT_ALT);
    let wheel = |y| InputEvent {
        time_ns: 0,
        kind: InputKind::MouseWheel { x: 0.0, y },
    };
    s.tick(LATER, &[alt, wheel(1.0)], &mut snap);
    s.tick(LATER + 300_000_000, &[wheel(-1.0)], &mut snap);
    assert!((edited(&s).audio.master_volume - 0.99).abs() < 1e-9);
    assert!((s.settings().audio.master_volume - 0.99).abs() < 1e-9);
    let row = Row::ALL
        .iter()
        .position(|r| *r == Row::MasterVolume)
        .unwrap();
    match &settings_screen(&s).snapshot().widgets[row] {
        RowWidget::Slider(slider) => assert!((slider.value() - 99.0).abs() < 1e-9),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_volume_overlay_keeps_the_screens_edits_of_other_volumes() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    // Edited on the screen, not yet committed.
    s.editing.as_mut().unwrap().audio.hitsound_volume = 0.3;
    s.editing.as_mut().unwrap().audio.master_volume = 0.5;
    let wheel = |y| InputEvent {
        time_ns: 0,
        kind: InputKind::MouseWheel { x: 0.0, y },
    };
    s.tick(LATER, &[key(KEY_LEFT_ALT), wheel(1.0)], &mut snap);
    s.tick(LATER + 300_000_000, &[wheel(1.0)], &mut snap);
    // The master starts from the screen's 50 %, the hitsounds keep their edit.
    assert_eq!(edited(&s).audio.master_volume, 0.51);
    assert_eq!(edited(&s).audio.hitsound_volume, 0.3);
    assert_eq!(s.settings().audio.hitsound_volume, 1.0);
}

#[test]
fn the_screen_slides_right_with_the_panel_and_back_when_it_closes() {
    let offset = |snap: &ShellSnapshot| snap.layers.iter().flatten().next().unwrap().pose.offset;
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    assert_eq!(offset(&snap), 0.0);
    s.tick(TRANSITION_NS, &[key(KEY_DOWN), key(KEY_ENTER)], &mut snap);
    let settled = TRANSITION_NS + PANEL_NS * 2;
    s.tick(settled, &[], &mut snap);
    let full = offset(&snap);
    assert!(full > 0.0, "{full}");
    // Part of the way through the slide out it is part of the shift.
    s.tick(settled + LATER, &[key(KEY_ESCAPE)], &mut snap);
    s.tick(settled + LATER + PANEL_NS / 4, &[], &mut snap);
    let mid = offset(&snap);
    assert!(mid > 0.0 && mid < full, "{mid} {full}");
    // Closed: back at rest.
    s.tick(settled + LATER + PANEL_NS * 3, &[], &mut snap);
    assert_eq!(offset(&snap), 0.0);
}

/// A menu shell with the skin folders `names`, past its start.
fn with_skins(names: &[&str]) -> (ShellState, ShellSnapshot) {
    let mut s = state();
    s.rows
        .swap_skins(&mut names.iter().map(|n| (*n).to_owned()).collect());
    let mut snap = ShellSnapshot::default();
    s.tick(LATER, &[], &mut snap);
    (s, snap)
}

/// Holds Ctrl and Shift, presses `scancode` and lets go of it.
fn skin_key(s: &mut ShellState, snap: &mut ShellSnapshot, scancode: u16, t: u64) {
    s.tick(
        t,
        &[
            key(KEY_LCTRL),
            key(KEY_LSHIFT),
            key(scancode),
            key_up(scancode),
        ],
        snap,
    );
}

#[test]
fn the_skin_keys_walk_the_list_around_and_reset_the_profile() {
    let (mut s, mut snap) = with_skins(&["A", "B"]);
    s.settings.skin.profile = Some("preset".into());
    assert!(s.take_save_request().is_none());
    skin_key(&mut s, &mut snap, KEY_RIGHT, LATER);
    assert_eq!(s.settings().skin.name.as_deref(), Some("A"));
    assert_eq!(s.settings().skin.profile, None);
    assert!(s.take_save_request().is_some());
    assert!(s.take_settings_changed());
    skin_key(&mut s, &mut snap, KEY_RIGHT, LATER + 1);
    assert_eq!(s.settings().skin.name.as_deref(), Some("B"));
    skin_key(&mut s, &mut snap, KEY_RIGHT, LATER + 2);
    assert_eq!(s.settings().skin.name, None);
    skin_key(&mut s, &mut snap, KEY_LEFT, LATER + 3);
    assert_eq!(s.settings().skin.name.as_deref(), Some("B"));
    skin_key(&mut s, &mut snap, KEY_LEFT, LATER + 4);
    assert_eq!(s.settings().skin.name.as_deref(), Some("A"));
}

#[test]
fn the_random_skin_key_changes_the_skin_each_time() {
    let (mut s, mut snap) = with_skins(&["A", "B", "C"]);
    for i in 0..30 {
        let before = s.settings().skin.name.clone();
        skin_key(&mut s, &mut snap, KEY_R, LATER + i);
        assert_ne!(s.settings().skin.name, before);
    }
}

#[test]
fn the_skin_keys_do_nothing_with_one_skin() {
    let (mut s, mut snap) = with_skins(&[]);
    for scancode in [KEY_RIGHT, KEY_LEFT, KEY_R] {
        skin_key(&mut s, &mut snap, scancode, LATER);
    }
    assert_eq!(s.settings().skin.name, None);
    assert!(s.take_save_request().is_none());
    assert!(!s.take_settings_changed());
    assert!(!snap.toast.visible);
}

/// Runs a test on a thread with a large stack: the shell and its snapshot take a few
/// hundred kilobytes each, and a debug build's copies of them overflow the test thread's
/// stack on Windows.
fn on_big_stack(test: fn()) {
    let thread = std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(test)
        .expect("test thread");
    if let Err(panic) = thread.join() {
        std::panic::resume_unwind(panic);
    }
}

#[test]
fn the_window_of_a_skin_change_names_the_skin_and_follows_its_setting() {
    on_big_stack(the_window_of_a_skin_change_names_the_skin_and_follows_its_setting_body);
}

fn the_window_of_a_skin_change_names_the_skin_and_follows_its_setting_body() {
    let (mut s, mut snap) = with_skins(&["A", "B"]);
    s.localizer = Some(Arc::new(slam_ui::i18n::Localizer::builtin().unwrap()));
    skin_key(&mut s, &mut snap, KEY_RIGHT, LATER);
    assert!(!snap.toast.visible, "no notification");
    assert_eq!(&*snap.skin_osd.words.name, "A");
    let beside = |text: &str| text.replace(['\u{2068}', '\u{2069}'], "");
    assert!(beside(&snap.skin_osd.words.previous).starts_with("← "));
    assert_eq!(beside(&snap.skin_osd.words.next), "B →");
    // Several presses: only the last one shows.
    skin_key(&mut s, &mut snap, KEY_RIGHT, LATER + 1);
    skin_key(&mut s, &mut snap, KEY_RIGHT, LATER + 2);
    skin_key(&mut s, &mut snap, KEY_LEFT, LATER + 3);
    assert_eq!(&*snap.skin_osd.words.name, "B");
    assert_eq!(snap.skin_osd.step, -1);

    let (mut s, mut snap) = with_skins(&["A", "B"]);
    s.settings.skin.hotkey_toast = false;
    skin_key(&mut s, &mut snap, KEY_RIGHT, LATER);
    assert_eq!(s.settings().skin.name.as_deref(), Some("A"));
    assert_eq!(snap.skin_osd.pressed_ns, None);
}

#[test]
fn a_skin_key_does_not_repeat_into_the_screens() {
    let (mut s, mut snap) = with_skins(&["A", "B"]);
    skin_key(&mut s, &mut snap, KEY_RIGHT, LATER);
    let repeat = InputEvent {
        time_ns: 0,
        kind: InputKind::KeyRepeat {
            scancode: KEY_RIGHT,
        },
    };
    s.tick(LATER + 1, &[repeat], &mut snap);
    assert_eq!(s.settings().skin.name.as_deref(), Some("A"));
}

#[test]
fn the_skin_keys_change_the_open_panels_edits_and_survive_closing_it() {
    let (mut s, mut snap) = with_skins(&["A", "B"]);
    opened(&mut s, &mut snap);
    skin_key(&mut s, &mut snap, KEY_RIGHT, LATER);
    assert_eq!(s.settings().skin.name.as_deref(), Some("A"));
    assert_eq!(s.live_settings().skin.name.as_deref(), Some("A"));
    s.tick(LATER + 1, &[key(KEY_ESCAPE)], &mut snap);
    assert!(!s.settings_open());
    assert_eq!(s.settings().skin.name.as_deref(), Some("A"));
}

#[test]
fn the_scope_keeps_the_skin_keys_out_of_a_play() {
    use crate::settings::model::SkinHotkeyScope;
    let cases = [
        // (scope, play menu shown, acts)
        (SkinHotkeyScope::Everywhere, false, true),
        (SkinHotkeyScope::OutsidePlay, false, false),
        (SkinHotkeyScope::OutsidePlay, true, true),
        (SkinHotkeyScope::Menus, false, false),
        (SkinHotkeyScope::Menus, true, false),
    ];
    for (scope, menu, acts) in cases {
        let (mut s, mut snap, _producer) = super::tests::in_song_select();
        s.rows.swap_skins(&mut vec!["A".to_owned(), "B".to_owned()]);
        s.settings.skin.hotkeys_scope = scope;
        let t = super::tests::at(1);
        s.tick(t, &[key(KEY_ENTER)], &mut snap);
        let start = 2 * TRANSITION_NS;
        s.finish_loading(start, Some(1));
        assert_eq!(*s.stack().top(), AppScreen::Play(1));
        s.tick(start + TRANSITION_NS, &[], &mut snap);
        s.set_play_menu(menu);
        s.follow_pointer(&[key(KEY_LCTRL), key(KEY_LSHIFT)]);
        s.watch_hotkeys(&[key(KEY_RIGHT)], start + TRANSITION_NS + 1);
        let name = s.settings().skin.name.as_deref();
        assert_eq!(name, acts.then_some("A"), "{scope:?} menu {menu}");
        assert_eq!(s.take_settings_changed(), acts);
    }
}

#[test]
fn pressing_the_data_folder_row_reaches_the_open_call() {
    let mut s = state().with_data_dir(Some(std::path::PathBuf::from("/data/slam")));
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[key(KEY_DOWN), key(KEY_ENTER)], &mut snap);
    s.tick(TRANSITION_NS, &[], &mut snap);
    // The quick setup's button holds the focus when the panel opens; this one is next.
    s.tick(LATER, &[key(KEY_DOWN)], &mut snap);
    assert_eq!(settings_screen(&s).focus(), Row::OpenDataFolder as usize);
    // The open call is a no-op under test; pressing must go through it without a panic, with
    // and without a known folder.
    s.tick(LATER, &[key(KEY_ENTER)], &mut snap);
    let mut none = state().with_data_dir(None);
    none.tick(0, &[key(KEY_DOWN), key(KEY_ENTER)], &mut snap);
    none.tick(TRANSITION_NS, &[], &mut snap);
    none.tick(LATER, &[key(KEY_DOWN), key(KEY_ENTER)], &mut snap);
}

const KEY_F12: u16 = 69;

#[test]
fn the_screenshot_key_asks_the_draw_thread_for_a_frame_in_menus_and_plays() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    assert!(!s.screenshot_request.load(Ordering::Relaxed));
    s.tick(LATER, &[key(KEY_Q)], &mut snap);
    assert!(!s.screenshot_request.load(Ordering::Relaxed));
    s.tick(LATER, &[key(KEY_F12)], &mut snap);
    assert!(s.screenshot_request.swap(false, Ordering::Relaxed));
    // The screen under it did not take the key.
    assert!(matches!(s.stack().top(), AppScreen::Menu(_)));
    s.watch_hotkeys(&[key(KEY_Q), key(KEY_F12)], 0);
    assert!(s.screenshot_request.swap(false, Ordering::Relaxed));
}

#[test]
fn an_unbound_screenshot_key_asks_for_nothing() {
    let mut s = state();
    s.settings.hotkeys.screenshot = None;
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    s.tick(LATER, &[key(KEY_F12)], &mut snap);
    assert!(!s.screenshot_request.load(Ordering::Relaxed));
}

#[test]
fn the_screenshot_outcomes_show_as_toasts() {
    struct TempDir(std::path::PathBuf);
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = TempDir(
        std::env::temp_dir().join(format!("slam-shell-shots-{}-{nanos}", std::process::id())),
    );
    let (link, grabber, thread) = crate::screenshots::start(dir.0.clone()).unwrap();
    let mut s = state().with_screenshots(link);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    // The key raises the flag the draw side holds.
    s.tick(LATER, &[key(KEY_F12)], &mut snap);
    assert!(grabber.requested());
    grabber.submit(None);
    s.tick(LATER + 1, &[], &mut snap);
    assert!(snap.toast.visible);
    assert_eq!(
        snap.toast.variant,
        crate::import::TOAST_SCREENSHOT_UNSUPPORTED
    );
    grabber.submit(Some(crate::screenshot::Frame {
        width: 1,
        height: 1,
        pixels: vec![0, 0, 0, 255],
    }));
    let mut tick = LATER + 2;
    while snap.toast.variant != crate::import::TOAST_SCREENSHOT_SAVED && tick < LATER + 2000 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        s.tick(tick, &[], &mut snap);
        tick += 1;
    }
    assert_eq!(snap.toast.variant, crate::import::TOAST_SCREENSHOT_SAVED);
    assert!(snap.toast.dynamic);
    assert!(snap.toast_text.text.starts_with("slam-"));
    drop(grabber);
    thread.join().unwrap();
}

#[test]
fn the_screenshot_row_edits_the_screenshot_slot() {
    assert_eq!(Row::ScreenshotKey.key_slot(), Some(KeySlot::Screenshot));
    assert!(Row::ALL.contains(&Row::ScreenshotKey));
    assert!(KeySlot::HOTKEYS.contains(&KeySlot::Screenshot));
    // The default F12 is taken: another hotkey cannot bind it without unbinding this one.
    let mut settings = Settings::default();
    assert_eq!(
        settings.key(KeySlot::Screenshot),
        Some(Combo::plain(Input::Key(KEY_F12)))
    );
    assert_eq!(
        settings.key_conflict(KeySlot::ToggleFps, Combo::plain(Input::Key(KEY_F12))),
        Some(KeySlot::Screenshot)
    );
    assert!(settings.bind_key(KeySlot::ToggleFps, Combo::plain(Input::Key(KEY_F12))));
    assert_eq!(settings.key(KeySlot::Screenshot), None);
}

/// Walks the focus down the open panel to `row`.
fn focus_row(s: &mut ShellState, snap: &mut ShellSnapshot, row: Row) {
    for _ in 0..60 {
        if settings_screen(s).focus() == row as usize {
            return;
        }
        s.tick(LATER, &[key(KEY_DOWN)], snap);
    }
    panic!("the focus never reached {row:?}");
}

#[test]
fn the_log_file_button_follows_the_folder_button_and_reaches_the_open_call() {
    let mut s = state().with_data_dir(Some(std::path::PathBuf::from("/data/slam")));
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[key(KEY_DOWN), key(KEY_ENTER)], &mut snap);
    s.tick(TRANSITION_NS, &[], &mut snap);
    assert_eq!(Row::OpenLogFile as usize, Row::OpenDataFolder as usize + 2);
    s.tick(
        LATER,
        &[key(KEY_DOWN), key(KEY_DOWN), key(KEY_DOWN)],
        &mut snap,
    );
    assert_eq!(settings_screen(&s).focus(), Row::OpenLogFile as usize);
    // The open call is a no-op under test; pressing goes through it, with and without a
    // known data folder, and the screen stays open.
    s.tick(LATER, &[key(KEY_ENTER)], &mut snap);
    assert!(s.settings_open());
    let mut none = state().with_data_dir(None);
    none.tick(0, &[key(KEY_DOWN), key(KEY_ENTER)], &mut snap);
    none.tick(TRANSITION_NS, &[], &mut snap);
    none.tick(
        LATER,
        &[key(KEY_DOWN), key(KEY_DOWN), key(KEY_DOWN), key(KEY_ENTER)],
        &mut snap,
    );
    assert!(none.settings_open());
}

#[test]
fn reset_all_puts_every_setting_back_but_the_folders() {
    let mut s = Settings::default();
    s.audio.master_volume = 0.2;
    s.general.effects = false;
    s.general.menu_scale = 1.4;
    s.updates.check = false;
    s.skin.name = Some("Some skin".to_owned());
    s.paths.songs = Some(std::path::PathBuf::from("/games/osu/Songs"));
    s.bind_key(
        KeySlot::Play(Actions::LEFT, 0),
        Combo::plain(Input::Key(KEY_Q)),
    );
    super::reset_all(&mut s);
    let expected = Settings {
        paths: slam_settings_paths("/games/osu/Songs"),
        ..Settings::default()
    };
    assert_eq!(s, expected);
    assert_eq!(s.input.bindings, Bindings::default());
    assert_eq!(
        s.audio.master_volume,
        Settings::default().audio.master_volume
    );
}

fn slam_settings_paths(songs: &str) -> crate::settings::model::Paths {
    crate::settings::model::Paths {
        songs: Some(std::path::PathBuf::from(songs)),
    }
}

#[test]
fn the_reset_all_hold_resets_the_panel_and_the_close_saves_the_defaults_with_the_folders() {
    let mut s = state();
    s.settings.audio.master_volume = 0.2;
    s.settings.general.effects = false;
    s.settings.updates.check = false;
    s.settings.paths.songs = Some(std::path::PathBuf::from("/games/osu/Songs"));
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    // Back to the General section, then down to its last row.
    s.tick(LATER, &[key(KEY_PAGE_UP)], &mut snap);
    focus_row(&mut s, &mut snap, Row::ResetAll);
    assert_eq!(edited(&s).audio.master_volume, 0.2);
    // A tap does nothing.
    s.tick(LATER, &[key(KEY_ENTER)], &mut snap);
    s.tick(LATER + HOLD_NS / 4, &[key_up(KEY_ENTER)], &mut snap);
    s.tick(LATER + 3 * HOLD_NS, &[], &mut snap);
    assert_eq!(edited(&s).audio.master_volume, 0.2);
    // Held to the end it does, and the panel shows the defaults.
    s.tick(LATER + 4 * HOLD_NS, &[key(KEY_ENTER)], &mut snap);
    s.tick(LATER + 6 * HOLD_NS, &[], &mut snap);
    let defaults = Settings::default();
    assert_eq!(edited(&s).audio.master_volume, defaults.audio.master_volume);
    assert_eq!(edited(&s).general.effects, defaults.general.effects);
    assert_eq!(edited(&s).updates, defaults.updates);
    assert_eq!(
        edited(&s).paths.songs,
        Some(std::path::PathBuf::from("/games/osu/Songs"))
    );
    let Some(slam_ui::settings_screen::RowWidget::Slider(master)) =
        settings_screen(&s).widget(Row::MasterVolume as usize)
    else {
        panic!("a slider");
    };
    assert_eq!(
        master.value(),
        (defaults.audio.master_volume * 100.0).round()
    );
    // Closing the panel commits and saves them like any other edits.
    s.tick(
        LATER + 7 * HOLD_NS,
        &[key_up(KEY_ENTER), key(KEY_ESCAPE)],
        &mut snap,
    );
    let saved = s.take_save_request().expect("the reset is saved");
    assert_eq!(saved.audio.master_volume, defaults.audio.master_volume);
    assert_eq!(
        saved.paths.songs,
        Some(std::path::PathBuf::from("/games/osu/Songs"))
    );
    assert_eq!(
        s.settings().audio.master_volume,
        defaults.audio.master_volume
    );
}

// ---- The key bindings page (ADR-0210) ----

/// A shell with the panel open on the input section, its focus on the key bindings button.
fn on_input_section(settings: Settings) -> (ShellState, ShellSnapshot) {
    let mut s = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0).with_settings(settings);
    s.set_localizer(Arc::new(
        slam_ui::i18n::Localizer::builtin().expect("the built-in languages"),
    ));
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    s.tick(LATER, &[key(KEY_TAB), key(KEY_TAB)], &mut snap);
    assert_eq!(settings_screen(&s).focus(), Row::KeyBindings as usize);
    (s, snap)
}

fn visible_rows(s: &ShellState) -> Vec<Row> {
    let snap = settings_screen(s).snapshot();
    Row::ALL
        .iter()
        .enumerate()
        .filter(|(i, _)| !snap.hidden[*i])
        .map(|(_, r)| *r)
        .collect()
}

/// D is the right button's key and the FPS counter's hotkey.
fn shared_key() -> Settings {
    let mut settings = test_settings();
    assert!(settings.input.bind(Actions::RIGHT, 0, Input::Key(7)));
    settings.hotkeys.toggle_fps = Some(Combo::plain(Input::Key(7)));
    settings
}

#[test]
fn the_list_has_the_button_and_the_page_has_the_bindings() {
    let (mut s, mut snap) = on_input_section(test_settings());
    let in_list = visible_rows(&s);
    assert!(in_list.contains(&Row::KeyBindings));
    assert!(
        !in_list
            .iter()
            .any(|r| r.key_slot().is_some() || *r == Row::ResetKeys)
    );
    assert!(in_list.contains(&Row::ScreenshotFormat) && in_list.contains(&Row::MouseButtons));
    s.tick(LATER, &[key(KEY_ENTER)], &mut snap);
    let on_page = visible_rows(&s);
    assert!(
        on_page
            .iter()
            .all(|r| r.key_slot().is_some() || *r == Row::ResetKeys)
    );
    assert!(on_page.contains(&Row::ScreenshotKey) && on_page.contains(&Row::ResetKeys));
    // The summary counts the actions (a line of two plates is one).
    let labels = settings_screen(&s).dynamic_labels();
    assert_eq!(&*labels[Row::KeyBindings as usize], "20 actions");
}

#[test]
fn the_page_opens_and_closes_at_the_same_scroll_with_the_focus_on_the_button() {
    let (mut s, mut snap) = on_input_section(test_settings());
    s.tick(LATER * 2, &[], &mut snap);
    let (scroll, shown) = {
        let screen = settings_screen(&s);
        (screen.scroll(), screen.shown_scroll())
    };
    s.tick(LATER, &[key(KEY_ENTER)], &mut snap);
    assert!(settings_screen(&s).page_open());
    assert_eq!(settings_screen(&s).focus(), Row::LeftKey1 as usize);
    // Escape goes back, not out of the panel.
    s.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    assert!(s.settings_open() && !settings_screen(&s).page_open());
    let screen = settings_screen(&s);
    assert_eq!(screen.focus(), Row::KeyBindings as usize);
    assert_eq!((screen.scroll(), screen.shown_scroll()), (scroll, shown));
}

#[test]
fn the_page_search_finds_actions_by_name_and_by_key_name() {
    let (mut s, mut snap) = on_input_section(test_settings());
    s.tick(LATER, &[key(KEY_ENTER)], &mut snap);
    s.tick(LATER, &[text("smoke")], &mut snap);
    assert_eq!(visible_rows(&s), vec![Row::SmokeKey1, Row::SmokeKey2]);
    // Escape clears the search first and stays on the page.
    s.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    assert!(settings_screen(&s).page_open() && settings_screen(&s).search().is_empty());
    // The settings hotkey is Ctrl+O: "ctrl" finds it by its key.
    s.tick(LATER, &[text("ctrl")], &mut snap);
    assert!(visible_rows(&s).contains(&Row::ToggleSettingsKey));
    assert!(!visible_rows(&s).contains(&Row::LeftKey1));
}

#[test]
fn a_shared_key_is_marked_and_unbinding_there_takes_it_from_the_other_action() {
    let (mut s, mut snap) = on_input_section(shared_key());
    let labels = settings_screen(&s).dynamic_labels();
    assert_eq!(
        &*labels[Row::KeyBindings as usize],
        "20 actions \u{b7} \n1 conflict"
    );
    s.tick(LATER, &[key(KEY_ENTER)], &mut snap);
    focus_page_row(&mut s, &mut snap, Row::ToggleFpsKey);
    assert_eq!(
        settings_screen(&s).key_conflict(Row::ToggleFpsKey as usize),
        "D is also Right hit"
    );
    s.tick(LATER * 2, &[], &mut snap);
    let screen = settings_screen(&s);
    let layout = s.settings_layout.scrolled(screen.shown_scroll());
    let button = layout.unbind_button(screen.slot(Row::ToggleFpsKey as usize));
    let (x, y) = (button.x + 4.0, button.y + 4.0);
    s.tick(
        LATER * 2,
        &[
            move_to(x, y),
            mouse(MouseButton::Left, true),
            mouse(MouseButton::Left, false),
        ],
        &mut snap,
    );
    // The existing resolution: the FPS counter keeps D, the right button loses it.
    assert_eq!(
        edited(&s).hotkeys.toggle_fps,
        Some(Combo::plain(Input::Key(7)))
    );
    // (The other slot moved up, as when a slot is emptied.)
    assert_ne!(
        edited(&s).input.slot(Actions::RIGHT, 0),
        Some(Input::Key(7))
    );
    let screen = settings_screen(&s);
    assert!(screen.key_conflict(Row::ToggleFpsKey as usize).is_empty());
    assert_eq!(
        &*screen.dynamic_labels()[Row::KeyBindings as usize],
        "20 actions"
    );
}

#[test]
fn a_binding_found_by_the_lists_search_opens_the_page_on_its_action() {
    let (mut s, mut snap) = on_input_section(test_settings());
    s.tick(LATER, &[text("screenshot")], &mut snap);
    assert!(settings_screen(&s).searching());
    // The result stands in the list under its own group, with the screenshot options.
    assert!(visible_rows(&s).contains(&Row::ScreenshotKey));
    focus_page_row(&mut s, &mut snap, Row::ScreenshotKey);
    s.tick(LATER, &[key(KEY_ENTER)], &mut snap);
    let screen = settings_screen(&s);
    assert!(screen.page_open());
    assert_eq!(screen.focus(), Row::ScreenshotKey as usize);
    assert!(screen.search().is_empty());
    // Back to the results as they were.
    s.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    let screen = settings_screen(&s);
    assert!(!screen.page_open() && screen.searching());
    assert_eq!(screen.search().as_str(), "screenshot");
    assert_eq!(screen.focus(), Row::ScreenshotKey as usize);
}

#[test]
fn a_changed_row_is_flagged_and_holding_delete_puts_its_default_back() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    let master = Row::MasterVolume as usize;
    assert_eq!(settings_screen(&s).focus(), master);
    assert!(!settings_screen(&s).is_changed(master));
    // Left lowers the volume: the row is flagged, and holds the focus, so it has the button.
    s.tick(LATER, &[key(KEY_LEFT)], &mut snap);
    assert!(edited(&s).audio.master_volume < Settings::default().audio.master_volume);
    assert!(settings_screen(&s).is_changed(master));
    assert_eq!(
        snap.panel.as_ref().unwrap().settings.reset_row,
        Some(master)
    );
    // A short press of Delete does nothing.
    // The screen takes its clock from the tick before: a quiet one first.
    s.tick(2 * LATER, &[], &mut snap);
    s.tick(2 * LATER + 1, &[key(KEY_DELETE)], &mut snap);
    s.tick(2 * LATER + HOLD_NS / 4, &[], &mut snap);
    s.tick(
        2 * LATER + HOLD_NS / 4 + 1,
        &[key_up(KEY_DELETE)],
        &mut snap,
    );
    s.tick(2 * LATER + 2 * HOLD_NS, &[], &mut snap);
    assert!(settings_screen(&s).is_changed(master));
    // Held to the end, the default comes back, on the screen too.
    s.tick(3 * LATER, &[], &mut snap);
    s.tick(3 * LATER + 1, &[key(KEY_DELETE)], &mut snap);
    s.tick(3 * LATER + HOLD_NS / 2, &[], &mut snap);
    s.tick(3 * LATER + 2 * HOLD_NS, &[], &mut snap);
    assert_eq!(
        edited(&s).audio.master_volume,
        Settings::default().audio.master_volume
    );
    let screen = settings_screen(&s);
    assert!(!screen.is_changed(master));
    assert!(matches!(
        screen.widget(master),
        Some(RowWidget::Slider(slider)) if slider.value() == 100.0
    ));
    s.tick(4 * LATER, &[key_up(KEY_DELETE)], &mut snap);
}

#[test]
fn the_latency_line_follows_the_buffer_size_and_the_output_rate() {
    let mut s =
        ShellState::new(Theme::default(), 1280.0, 720.0, 1.0).with_settings(test_settings());
    s.set_localizer(Arc::new(Localizer::builtin().unwrap()));
    s.set_audio_rate(48_000);
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    let latency = Row::BufferLatency as usize;
    let name = |s: &ShellState| settings_screen(s).dynamic_labels()[latency].to_string();
    let frames = Settings::default().audio.buffer_frames;
    let ms = f64::from(frames) * 1000.0 / 48_000.0;
    assert!(name(&s).contains("48 kHz"), "{}", name(&s));
    assert!(name(&s).starts_with('\u{2248}'));
    let _ = ms;
    // The output opens at another rate.
    s.set_audio_rate(44_100);
    assert!(name(&s).contains("44.1 kHz"), "{}", name(&s));
}

/// Presses `scancode` with `held` down.
fn chord(s: &mut ShellState, snap: &mut ShellSnapshot, held: u16, scancode: u16) {
    s.tick(LATER, &[key(held)], snap);
    s.tick(LATER, &[key(scancode), key_up(scancode)], snap);
    s.tick(LATER, &[key_up(held)], snap);
}

const KEY_BACKSPACE_CODE: u16 = 42;
const KEY_A_CODE: u16 = 4;
const KEY_C_CODE: u16 = 6;
const KEY_V_CODE: u16 = 25;
const KEY_X_CODE: u16 = 27;
const KEY_LEFT_CTRL_CODE: u16 = 224;
const KEY_LEFT_SHIFT_CODE: u16 = 225;

#[test]
fn ctrl_a_c_x_v_select_copy_cut_and_paste_in_the_panels_search() {
    let clipboard = slam_input::Clipboard::default();
    let mut s = state().with_clipboard(clipboard.clone());
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    s.tick(LATER, &[text("volume")], &mut snap);
    assert_eq!(settings_screen(&s).search().as_str(), "volume");
    // Ctrl+A selects it all, Ctrl+C copies it.
    chord(&mut s, &mut snap, KEY_LEFT_CTRL_CODE, KEY_A_CODE);
    assert_eq!(
        settings_screen(&s).search_selection().selected("volume"),
        "volume"
    );
    chord(&mut s, &mut snap, KEY_LEFT_CTRL_CODE, KEY_C_CODE);
    clipboard.request_paste();
    assert_eq!(clipboard.take_paste().as_deref(), Some("volume"));
    // Backspace erases the selection; Ctrl+V brings the text back on the next tick.
    s.tick(LATER, &[key(KEY_BACKSPACE_CODE)], &mut snap);
    assert_eq!(settings_screen(&s).search().as_str(), "");
    chord(&mut s, &mut snap, KEY_LEFT_CTRL_CODE, KEY_V_CODE);
    s.tick(LATER, &[], &mut snap);
    assert_eq!(settings_screen(&s).search().as_str(), "volume");
    // Ctrl+X cuts a selection made with Shift and the arrows.
    s.tick(LATER, &[key(KEY_LEFT_SHIFT_CODE)], &mut snap);
    s.tick(
        LATER,
        &[
            key(KEY_LEFT),
            key_up(KEY_LEFT),
            key(KEY_LEFT),
            key_up(KEY_LEFT),
        ],
        &mut snap,
    );
    s.tick(LATER, &[key_up(KEY_LEFT_SHIFT_CODE)], &mut snap);
    assert_eq!(
        settings_screen(&s).search_selection().selected("volume"),
        "me"
    );
    chord(&mut s, &mut snap, KEY_LEFT_CTRL_CODE, KEY_X_CODE);
    assert_eq!(settings_screen(&s).search().as_str(), "volu");
    clipboard.request_paste();
    assert_eq!(clipboard.take_paste().as_deref(), Some("me"));
}

#[test]
fn delete_erases_a_character_after_the_caret_in_the_search() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    s.tick(LATER, &[text("abc")], &mut snap);
    s.tick(LATER, &[key(KEY_LEFT), key_up(KEY_LEFT)], &mut snap);
    s.tick(LATER, &[key(KEY_DELETE), key_up(KEY_DELETE)], &mut snap);
    assert_eq!(settings_screen(&s).search().as_str(), "ab");
}

/// Opens the skin picker of a shell listing 40 skins, with the pointer over its list.
fn skin_picker_open(snap: &mut ShellSnapshot) -> (ShellState, (f32, f32)) {
    let skins: Vec<String> = (0..40).map(|i| format!("Skin {i:02}")).collect();
    let mut s = state().with_skins(skins);
    s.set_localizer(Arc::new(slam_ui::i18n::Localizer::builtin().unwrap()));
    opened(&mut s, snap);
    let skin = Row::ALL.iter().position(|r| *r == Row::Skin).unwrap();
    const MS: u64 = 1_000_000;
    let mut now = LATER;
    for _ in 0..80 {
        if settings_screen(&s).focus() == skin {
            break;
        }
        now += MS;
        let next = if settings_screen(&s).focus() > skin {
            KEY_UP
        } else {
            KEY_DOWN
        };
        let pressed = if settings_screen(&s).section()
            < Rows::new(&Settings::default()).specs(&Settings::default())[skin].section
        {
            KEY_TAB
        } else {
            next
        };
        s.tick(now, &[key(pressed)], snap);
    }
    assert_eq!(settings_screen(&s).focus(), skin);
    s.tick(now + MS, &[key(KEY_ENTER)], snap);
    s.tick(now + 400 * MS, &[], snap);
    let screen = settings_screen(&s);
    assert!(screen.snapshot().picker.is_some(), "the picker is open");
    let layout = s.settings_layout.scrolled(screen.shown_scroll());
    let bounds = layout
        .dropdown_at_g(screen.slot(skin), 40, screen.grow(skin))
        .bounds;
    let popup = slam_ui::widgets::PickerLayout::with_unit(
        bounds,
        layout.picker_unit(),
        screen.snapshot().picker.unwrap().1.shown.into(),
        true,
        layout.scale,
    );
    let item = popup.item(2);
    (s, (item.x + 5.0, item.y + 2.0))
}

fn first_of_picker(s: &ShellState) -> u16 {
    settings_screen(s).snapshot().picker.expect("open").1.first
}

#[test]
fn the_wheel_scrolls_the_open_skin_list_through_the_shell() {
    let mut snap = ShellSnapshot::default();
    let (mut s, (x, y)) = skin_picker_open(&mut snap);
    let panel = settings_screen(&s).scroll();
    const MS: u64 = 1_000_000;
    let at = LATER * 2;
    let event = |kind| InputEvent { time_ns: 0, kind };
    s.tick(at, &[event(InputKind::MouseMove { x, y })], &mut snap);
    s.tick(
        at + MS,
        &[event(InputKind::MouseWheel { x: 0.0, y: -2.0 })],
        &mut snap,
    );
    assert!(first_of_picker(&s) > 0, "the list scrolled");
    assert_eq!(settings_screen(&s).scroll(), panel, "the panel stayed");
}

#[test]
fn closing_from_a_subpage_restores_its_section_and_scroll() {
    use slam_ui::settings_screen::{DESIGN_SECTION, PAGE_SECTION, TABLET_SECTION};
    for page in [DESIGN_SECTION, PAGE_SECTION, TABLET_SECTION] {
        let mut s = state();
        let mut snap = ShellSnapshot::default();
        s.open_settings(0);
        s.tick(LATER, &[], &mut snap);
        let screen = &mut s.panel.as_mut().unwrap().screen;
        screen.open_page_at(page);
        let scroll = 8.0_f32.min(screen.lines().saturating_sub(1) as f32);
        screen.restore_position(scroll, None);

        s.close_settings(LATER + 1);
        assert_eq!(settings_screen(&s).page_section(), Some(page));
        s.open_settings(LATER + 2);
        assert_eq!(settings_screen(&s).page_section(), Some(page));
        assert_eq!(settings_screen(&s).scroll(), scroll);
        assert!(s.editing.is_some());

        s.close_settings(LATER + 3);
        s.tick(LATER + 3 + PANEL_NS, &[], &mut snap);
        assert!(s.settings_screen().is_none());
        s.open_settings(LATER + 4 + PANEL_NS);
        assert_eq!(settings_screen(&s).page_section(), Some(page));
        assert_eq!(settings_screen(&s).scroll(), scroll);
    }
}

#[test]
fn a_volume_edit_reaches_the_mixer_before_the_screen_closes() {
    let (link, _taken) = crate::settings::saver::detached(1);
    let mut shell = shell_with(link);
    let fixture = super::tests::host("live-volume", false);
    let super::tests::HostFixture {
        host,
        scenes: _scenes,
        ..
    } = fixture;
    shell.host = Some(host);
    let mut snap = ShellSnapshot::default();
    opened(&mut shell.state, &mut snap);
    // The first Audio row is the master volume.
    shell.state.tick(LATER, &[key(KEY_LEFT)], &mut snap);
    assert!(shell.state.settings_open());
    let live = shell.state.live_settings().audio.clone();
    assert_ne!(live, Settings::default().audio);
    shell.apply_settings(LATER);
    let applied = shell.host.as_ref().unwrap().audio.volumes;
    assert_eq!(applied, AppliedVolumes::new(Volumes::of(&live)));
    assert_ne!(
        applied,
        AppliedVolumes::new(Volumes::of(&Settings::default().audio))
    );
}

#[test]
fn the_shown_scale_eases_to_the_edited_setting() {
    let (link, _taken) = crate::settings::saver::detached(1);
    let mut shell = shell_with(link);
    let mut snap = ShellSnapshot::default();
    opened(&mut shell.state, &mut snap);
    shell.apply_settings(LATER);
    // A new scale in the open panel: the theme follows over `ui_scale_ms`.
    // Without the language thread the input theme stays; the motion itself is checked.
    shell.state.editing.as_mut().unwrap().general.menu_scale = 1.5;
    shell.apply_settings(LATER);
    assert!(shell.ui_scale.moving(LATER + 1, 250_000_000));
    shell.apply_settings(LATER + 300_000_000);
    assert!(!shell.ui_scale.moving(LATER + 300_000_000, 250_000_000));
    assert_eq!(shell.ui_scale.value(LATER + 300_000_000, 250_000_000), 1.5);
}

fn out_dev(key: &str) -> rows::OutputDevice {
    rows::OutputDevice {
        key: key.into(),
        name: Some(key.into()),
    }
}

#[test]
fn each_device_keeps_its_own_offset_across_switches_and_saves() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    let (a, b) = (out_dev("pipewire:a"), out_dev("pipewire:b"));
    s.set_output_device(&a);
    opened(&mut s, &mut snap);
    focus_page_row(&mut s, &mut snap, Row::GlobalOffset);
    for _ in 0..20 {
        s.tick(LATER, &[key(KEY_RIGHT)], &mut snap);
    }
    let offset = Row::GlobalOffset as usize;
    let shown = |s: &ShellState| match settings_screen(s).widget(offset) {
        Some(RowWidget::Slider(slider)) => slider.value(),
        other => panic!("{other:?}"),
    };
    assert_eq!(edited(&s).timing.global_offset_ms, 0.0);
    assert_eq!(
        edited(&s).timing.device_offsets.get("pipewire:a"),
        Some(&20.0)
    );
    assert_eq!(shown(&s), 20.0);
    // Another output opens while the panel is open: its offset shows at once.
    s.set_output_device(&b);
    assert_eq!(edited(&s).timing.effective_offset(&b.key), 0.0);
    assert_eq!(shown(&s), 0.0);
    s.set_output_device(&a);
    assert_eq!(shown(&s), 20.0);
    s.tick(LATER, &[key(KEY_ESCAPE)], &mut snap);
    let saved = s.take_save_request().expect("a save is asked for");
    let loaded = crate::settings::file::from_toml_str(
        &crate::settings::file::to_toml_string(&saved).unwrap(),
    );
    assert_eq!(loaded.settings.timing.effective_offset(&a.key), 20.0);
    assert_eq!(loaded.settings.timing.effective_offset(&b.key), 0.0);
    assert_eq!(loaded.settings.timing.global_offset_ms, 0.0);
}

#[test]
fn the_reset_all_hold_also_resets_the_live_filter_row() {
    let mut s = state();
    let custom = slam_ui::song_select::FilterChoice {
        sort: slam_ui::song_select::SortMode::Title,
        star_min: 1.0,
        ..Default::default()
    };
    s.song_select.set_filter_choice(&custom);
    assert_eq!(s.song_select.filter_choice(), custom.clone().clamped());
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    s.tick(LATER, &[key(KEY_PAGE_UP)], &mut snap);
    focus_row(&mut s, &mut snap, Row::ResetAll);
    s.tick(LATER + 4 * HOLD_NS, &[key(KEY_ENTER)], &mut snap);
    s.tick(LATER + 6 * HOLD_NS, &[], &mut snap);
    assert_eq!(
        s.song_select.filter_choice(),
        Settings::default().song_select.filter_choice().clamped()
    );
}

#[test]
fn a_paste_goes_to_the_editor_that_asked_for_it() {
    let clipboard = slam_input::Clipboard::default();
    let mut s = state().with_clipboard(clipboard.clone());
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    // Something to paste.
    s.tick(LATER, &[text("volume")], &mut snap);
    chord(&mut s, &mut snap, KEY_LEFT_CTRL_CODE, KEY_A_CODE);
    chord(&mut s, &mut snap, KEY_LEFT_CTRL_CODE, KEY_C_CODE);
    s.tick(LATER, &[key(KEY_BACKSPACE_CODE)], &mut snap);
    assert_eq!(settings_screen(&s).search().as_str(), "");
    // The song search asked for the text; the panel opened before it came back.
    s.paste_target = PasteTarget::SongSearch;
    clipboard.request_paste();
    s.tick(LATER, &[], &mut snap);
    assert_eq!(settings_screen(&s).search().as_str(), "");
    assert_eq!(s.paste_target, PasteTarget::None);
}

#[test]
fn the_list_stays_where_it_was_as_the_panel_closes() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[key(KEY_LCTRL)], &mut snap);
    tap(&mut s, &mut snap, 1, KEY_O);
    let mouse = |kind| InputEvent { time_ns: 0, kind };
    s.tick(
        LATER,
        &[
            mouse(InputKind::MouseMove { x: 200.0, y: 400.0 }),
            mouse(InputKind::MouseWheel { x: 0.0, y: -20.0 }),
        ],
        &mut snap,
    );
    s.tick(2 * LATER, &[], &mut snap);
    let scroll = snap.panel.as_ref().unwrap().settings.scroll;
    assert!(scroll > 50.0);
    tap(&mut s, &mut snap, 2 * LATER, KEY_ESCAPE);
    assert!(!s.settings_open());
    s.tick(2 * LATER + PANEL_NS / 2, &[], &mut snap);
    assert_eq!(snap.panel.as_ref().unwrap().settings.scroll, scroll);
}

#[test]
fn the_key_hints_follow_the_screen_and_the_bound_key() {
    use slam_ui::key_hints::HintContext;
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.tick(LATER, &[], &mut snap);
    assert_eq!(
        snap.hints.context,
        Some(HintContext::MenuClosed { hold: true })
    );
    assert_eq!(&*snap.hints.settings_key, "Ctrl+O");
    s.settings.hotkeys.toggle_settings = None;
    s.tick(LATER + 1, &[], &mut snap);
    assert!(snap.hints.settings_key.is_empty());
    s.open_settings(LATER + 2);
    s.tick(LATER + 3, &[], &mut snap);
    assert_eq!(
        snap.hints.context,
        Some(HintContext::MenuClosed { hold: true }),
        "the line stays under the panel"
    );
}

#[test]
fn the_notification_centre_keeps_the_screen_hints() {
    use slam_ui::key_hints::HintContext;
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    s.tick(LATER, &[], &mut snap);
    s.toggle_notifications(LATER + 1);
    s.tick(LATER + 2, &[], &mut snap);
    assert!(s.notifications.panel.is_open());
    assert_eq!(
        snap.hints.context,
        Some(HintContext::MenuClosed { hold: true })
    );
    tap(&mut s, &mut snap, LATER + 3, KEY_ESCAPE);
    assert!(!s.notifications.panel.is_open());
    s.tick(LATER + 4, &[], &mut snap);
    assert_eq!(
        snap.hints.context,
        Some(HintContext::MenuClosed { hold: true })
    );
}

#[test]
fn shift_and_tab_walk_the_sections_back() {
    let mut s = state();
    let mut snap = ShellSnapshot::default();
    opened(&mut s, &mut snap);
    let section = |s: &ShellState| settings_screen(s).section();
    let start = section(&s);
    s.tick(LATER, &[key(KEY_TAB), key(KEY_TAB)], &mut snap);
    let ahead = section(&s);
    assert!(ahead > start);
    s.tick(LATER + 1, &[key(KEY_LSHIFT), key(KEY_TAB)], &mut snap);
    assert_eq!(section(&s), ahead - 1);
}
