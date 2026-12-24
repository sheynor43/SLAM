//! The toolbar in the shell: pinning from the settings panel, the popup and its settings,
//! the buttons.

use slam_ui::screen::TRANSITION_NS;
use slam_ui::toast::ToastFrame;
use slam_ui::toolbar::{PinnedStyle, Target, ToolbarEvent, ToolbarFrame, ToolbarStyle};

use super::super::*;
use super::MusicCommands;

const LATER: u64 = 10 * TRANSITION_NS;

fn settings(pins: &[&str]) -> Settings {
    let mut settings = Settings::default();
    settings.general.pinned_style = PinnedStyle::Icons;
    // These tests click the player's button; the pill has its own.
    settings.general.toolbar_player = slam_ui::toolbar::ToolbarPlayer::Button;
    settings.general.pinned_settings = pins.iter().map(|p| (*p).to_owned()).collect();
    settings
}

fn state(pins: &[&str]) -> ShellState {
    let settings = settings(pins);
    ShellState::new(
        interface_theme(&settings, settings.general.menu_scale),
        1280.0,
        720.0,
        1.0,
    )
    .with_settings(settings)
}

fn key(scancode: u16) -> InputEvent {
    InputEvent {
        time_ns: 0,
        kind: InputKind::Key {
            scancode,
            down: true,
        },
    }
}

fn at(x: f32, y: f32) -> InputEvent {
    InputEvent {
        time_ns: 0,
        kind: InputKind::MouseMove { x, y },
    }
}

fn button(button: MouseButton, down: bool) -> InputEvent {
    InputEvent {
        time_ns: 0,
        kind: InputKind::MouseButton { button, down },
    }
}

/// Moves to `point` and clicks.
fn click(s: &mut ShellState, snap: &mut ShellSnapshot, now: u64, point: [f32; 2]) {
    let [x, y] = point;
    s.tick(
        now,
        &[
            at(x, y),
            button(MouseButton::Left, true),
            button(MouseButton::Left, false),
        ],
        snap,
    );
}

fn pin_centre(s: &ShellState, pin: usize) -> [f32; 2] {
    s.toolbar_layout().pins()[pin].centre()
}

fn toast_variant(toast: ToastFrame) -> Option<u8> {
    toast.visible.then_some(toast.variant)
}

fn click_pin(s: &mut ShellState, snap: &mut ShellSnapshot, now: u64, pin: usize) {
    let point = pin_centre(s, pin);
    click(s, snap, now, point);
}

const MUSIC: &str = "audio-menu-music";
const VOLUME: &str = "audio-master-volume";

#[test]
fn the_design_settings_keep_glass_and_pins_independent() {
    let mut settings = settings(&[]);
    let default = interface_theme(&settings, settings.general.menu_scale);
    assert_eq!(default.toolbar_style, ToolbarStyle::Fade);
    assert_eq!(default.toolbar_fill.a, 1.0);
    settings.general.toolbar_style = ToolbarStyle::Glass;
    settings.general.toolbar_transparency = 0.65;
    settings.general.toolbar_blur = 0.15;
    let glass = interface_theme(&settings, settings.general.menu_scale);
    assert_eq!(glass.toolbar_style, ToolbarStyle::Glass);
    assert_eq!(glass.background_blur, default.background_blur);
    let mut shell = ShellState::new(glass, 1280.0, 720.0, 1.0).with_settings(settings);
    let mut snapshot = ShellSnapshot::default();
    shell.tick(0, &[], &mut snapshot);
    assert_eq!(snapshot.toolbar.transparency, 0.65);
    assert_eq!(snapshot.toolbar.blur, 0.15);
    let frame = ToolbarFrame {
        visible: true,
        follows: true,
        slide: 1.0,
        ..snapshot.toolbar
    };
    let full = super::super::toolbar_glass_height(&glass, &frame, 720.0, 1.0);
    assert_eq!(
        full,
        (glass.toolbar_height * glass.scale(720.0)).round() as u32
    );
    let halfway = ToolbarFrame {
        slide: 0.5,
        ..frame
    };
    let half = super::super::toolbar_glass_height(&glass, &halfway, 720.0, 1.0);
    assert!(full.abs_diff(2 * half) <= 1);
    assert_eq!(
        super::super::toolbar_glass_height(&default, &frame, 720.0, 0.0),
        0
    );
}

#[test]
fn disabling_the_toolbar_slides_it_out_and_keeps_settings_accessible() {
    use slam_ui::toolbar::ToolbarVisibility;
    let mut s = state(&[VOLUME]);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    s.tick(LATER, &[], &mut snap);
    assert_eq!(snap.toolbar.slide, 1.0);

    s.settings.general.toolbar_visibility = ToolbarVisibility::Off;
    s.tick(LATER + 1, &[], &mut snap);
    assert!(snap.toolbar.visible);
    let mid = LATER + 200_000_000;
    s.tick(mid, &[], &mut snap);
    assert!(snap.toolbar.slide > 0.0 && snap.toolbar.slide < 1.0);
    s.tick(2 * LATER, &[], &mut snap);
    assert!(!snap.toolbar.visible);
    let gear = s.toolbar_layout().settings.centre();
    click(&mut s, &mut snap, 2 * LATER + 1, gear);
    assert!(!s.settings_open(), "the hidden gear must not take input");
    s.toggle_settings(2 * LATER + 2);
    assert!(s.settings_open());
    assert_eq!(
        interface_theme(s.live_settings(), s.settings().general.menu_scale).toolbar_extent(),
        0.0
    );
}

#[test]
fn the_auto_hidden_toolbar_reveals_from_the_edge_and_waits_for_its_popup() {
    use slam_ui::toolbar::ToolbarVisibility;
    let mut settings = settings(&[Row::Skin.name()]);
    settings.general.toolbar_visibility = ToolbarVisibility::AutoHide;
    let theme = interface_theme(&settings, settings.general.menu_scale);
    let mut s = ShellState::new(theme, 1280.0, 720.0, 1.0)
        .with_settings(settings)
        .with_skins(vec!["Example".into()]);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    s.tick(LATER, &[at(640.0, 20.0)], &mut snap);
    assert!(!snap.toolbar.visible, "only the edge reveals it");
    s.tick(2 * LATER, &[at(640.0, 1.0)], &mut snap);
    s.tick(2 * LATER + 200_000_000, &[], &mut snap);
    assert!(snap.toolbar.visible && snap.toolbar.slide > 0.0 && snap.toolbar.slide < 1.0);
    s.tick(3 * LATER, &[], &mut snap);
    assert_eq!(snap.toolbar.slide, 1.0);

    click_pin(&mut s, &mut snap, 3 * LATER + 1, 0);
    let choice = s
        .toolbar_layout()
        .row(0, 0.0)
        .dropdown_at(0, 2)
        .bounds
        .centre();
    click(&mut s, &mut snap, 3 * LATER + 2, choice);
    assert!(
        matches!(snap.toolbar.popup.unwrap().widget, RowWidget::Dropdown(choice) if choice.is_open())
    );
    s.tick(4 * LATER, &[at(640.0, 350.0)], &mut snap);
    s.tick(5 * LATER, &[], &mut snap);
    assert_eq!(snap.toolbar.slide, 1.0, "the open pin holds the bar");
    s.tick(5 * LATER + 1, &[key(KEY_ESCAPE)], &mut snap);
    assert!(
        matches!(snap.toolbar.popup.unwrap().widget, RowWidget::Dropdown(choice) if !choice.is_open())
    );
    s.tick(5 * LATER + 2, &[key(KEY_ESCAPE)], &mut snap);
    assert!(snap.toolbar.popup.is_none());
    s.tick(6 * LATER, &[], &mut snap);
    s.tick(6 * LATER + 200_000_000, &[], &mut snap);
    assert!(snap.toolbar.slide > 0.0 && snap.toolbar.slide < 1.0);
    s.tick(7 * LATER, &[], &mut snap);
    assert!(!snap.toolbar.visible);

    s.tick(8 * LATER, &[at(640.0, 1.0)], &mut snap);
    s.tick(9 * LATER, &[], &mut snap);
    let player = s.toolbar_layout().player.centre();
    click(&mut s, &mut snap, 9 * LATER + 1, player);
    s.tick(10 * LATER, &[at(160.0, 420.0)], &mut snap);
    s.tick(11 * LATER, &[], &mut snap);
    assert_eq!(snap.toolbar.slide, 1.0);
    assert!(snap.toolbar.player.is_some());
}

#[test]
fn moving_outside_the_window_releases_auto_hide() {
    use slam_ui::toolbar::ToolbarVisibility;
    let mut settings = Settings::default();
    settings.general.toolbar_visibility = ToolbarVisibility::AutoHide;
    let theme = interface_theme(&settings, settings.general.menu_scale);
    let pointer = slam_input::PointerWatch::default();
    let mut s = ShellState::new(theme, 1280.0, 720.0, 1.0)
        .with_settings(settings)
        .with_pointer(pointer.clone());
    let mut snap = ShellSnapshot::default();
    pointer.record_move(640.0, 1.0);
    s.tick(0, &[], &mut snap);
    s.tick(LATER, &[], &mut snap);
    assert_eq!(snap.toolbar.slide, 1.0);
    pointer.record_outside(true);
    s.tick(2 * LATER, &[], &mut snap);
    s.tick(3 * LATER, &[], &mut snap);
    assert!(!snap.toolbar.visible);
}

#[test]
fn the_toolbar_geometry_follows_live_settings() {
    let committed = Settings::default();
    let mut live = committed.clone();
    live.general.toolbar_style = ToolbarStyle::Floating;
    live.general.toolbar_height = 64.0;
    live.general.toolbar_icon_size = 0.75;
    live.general.toolbar_margin_top = 10.0;
    live.general.toolbar_margin_right = 20.0;
    live.general.toolbar_margin_bottom = 30.0;
    live.general.toolbar_margin_left = 40.0;
    let theme = interface_theme(&live, committed.general.menu_scale);
    assert_eq!(theme.toolbar_height, 64.0);
    assert_eq!(theme.toolbar_icon_share, 0.75);
    assert_eq!(theme.toolbar_floating_margins, [10.0, 20.0, 30.0, 40.0]);
    assert_eq!(theme.toolbar_extent(), 104.0);
}

#[test]
fn the_pins_menu_changes_and_saves_more_than_one_setting() {
    let mut settings = settings(&[MUSIC, VOLUME]);
    settings.general.pinned_style = PinnedStyle::Menu;
    let theme = interface_theme(&settings, settings.general.menu_scale);
    let mut s = ShellState::new(theme, 1280.0, 720.0, 1.0).with_settings(settings);
    let mut snap = ShellSnapshot::default();
    let layout = s.toolbar_layout();
    let before = s.settings().audio.menu_music;
    click(&mut s, &mut snap, LATER, layout.pin_menu.unwrap().centre());
    assert!(snap.toolbar.pin_menu_since_ns.is_some());
    let toggle =
        slam_ui::widgets::ToggleLayout::new(layout.row(0, 0.0).row(0), &theme, layout.scale);
    click(&mut s, &mut snap, LATER + 1, toggle.track.centre());
    let slider = layout.row(1, 0.0).slider(0, Default::default()).track;
    click(&mut s, &mut snap, LATER + 2, slider.centre());
    assert_ne!(s.live_settings().audio.menu_music, before);
    assert_ne!(
        s.live_settings().audio.master_volume,
        s.settings().audio.master_volume
    );
    s.tick(LATER + 3, &[key(KEY_ESCAPE)], &mut snap);
    assert!(!s.toolbar.popup_open());
    let saved = s
        .take_save_request()
        .expect("pin menu changes are saved together");
    assert_eq!(saved.audio.master_volume, s.settings().audio.master_volume);
    assert_ne!(s.settings().audio.menu_music, before);
}

#[test]
fn the_skin_hotkey_updates_an_open_pinned_dropdown() {
    for style in [PinnedStyle::Menu, PinnedStyle::Icons] {
        let mut settings = settings(&[Row::Skin.name()]);
        settings.general.pinned_style = style;
        let theme = interface_theme(&settings, settings.general.menu_scale);
        let mut s = ShellState::new(theme, 1280.0, 720.0, 1.0)
            .with_settings(settings)
            .with_skins((0..30).map(|i| format!("Skin {i:02}")).collect());
        let mut snap = ShellSnapshot::default();
        s.tick(0, &[], &mut snap);
        let layout = s.toolbar_layout();
        let point = layout
            .pin_menu
            .unwrap_or_else(|| layout.pins()[layout.pins().len() - 1])
            .centre();
        click(&mut s, &mut snap, LATER, point);
        let dropdown = layout.row(0, 0.0).dropdown_at(0, 31);
        click(&mut s, &mut snap, LATER + 1, dropdown.bounds.centre());
        let [x, y] = dropdown.list().centre();
        s.tick(
            LATER + 2,
            &[
                at(x, y),
                InputEvent {
                    time_ns: 0,
                    kind: InputKind::MouseWheel { x: 0.0, y: -4.0 },
                },
            ],
            &mut snap,
        );
        let widget = |snap: &ShellSnapshot| {
            let item = snap
                .toolbar
                .popup
                .map(|p| p.widget)
                .or(snap.toolbar.pin_widgets[0]);
            let Some(RowWidget::Dropdown(dropdown)) = item else {
                panic!("skin dropdown")
            };
            dropdown
        };
        let before = widget(&snap);
        assert!(before.is_open());
        assert!(before.scroll() > 0);
        s.tick(
            LATER + 3,
            &[key(KEY_LEFT_CTRL), key(KEY_LEFT_SHIFT), key(KEY_RIGHT)],
            &mut snap,
        );
        assert_eq!(s.live_settings().skin.name.as_deref(), Some("Skin 00"));
        let after = widget(&snap);
        assert_eq!(after.selected(), 1);
        assert!(after.is_open());
        assert_eq!(after.scroll(), before.scroll());
    }
}

#[test]
fn an_external_toggle_change_moves_the_knob_of_an_open_pin() {
    let mut s = state(&[Row::ShowFps.name()]);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    let point = s.toolbar_layout().pins()[0].centre();
    click(&mut s, &mut snap, LATER, point);
    let read = |snap: &ShellSnapshot| {
        let RowWidget::Toggle(toggle) = snap.toolbar.popup.unwrap().widget else {
            panic!("FPS toggle");
        };
        toggle
    };
    let before = read(&snap);
    s.toggle_fps();
    let now = LATER + 1;
    s.tick(now, &[], &mut snap);
    let after = read(&snap);
    let duration = Theme::ns(s.theme.toggle_ms);
    assert_ne!(before.value(), after.value());
    let start = f32::from(before.value());
    let end = f32::from(after.value());
    assert_eq!(after.knob_at(now, duration), start);
    let mid = after.knob_at(now + duration / 2, duration);
    assert!(start.min(end) < mid && mid < start.max(end));
    assert_eq!(after.knob_at(now + duration, duration), end);
}

#[test]
fn the_wheel_changes_the_value_of_the_chip_under_the_pointer() {
    let mut settings = settings(&[MUSIC, VOLUME]);
    settings.general.pinned_style = PinnedStyle::Chips;
    settings.audio.master_volume = 0.6;
    let theme = interface_theme(&settings, settings.general.menu_scale);
    let mut state = ShellState::new(theme, 1280.0, 720.0, 1.0).with_settings(settings);
    let mut snapshot = ShellSnapshot::default();
    let [x, y] = pin_centre(&state, 1);
    let before = state.settings().audio.master_volume;
    state.tick(
        LATER,
        &[
            at(x, y),
            InputEvent {
                time_ns: 0,
                kind: InputKind::MouseWheel { x: 0.0, y: 1.0 },
            },
        ],
        &mut snapshot,
    );
    assert!(state.settings().audio.master_volume > before);
    assert_eq!(
        state.take_save_request().unwrap().audio.master_volume,
        state.settings().audio.master_volume
    );
    assert!(!state.toolbar.popup_open());
}

#[test]
fn the_toolbar_shows_on_the_menus_and_not_in_a_play() {
    let mut s = state(&[]);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    assert!(snap.toolbar.visible);
    assert!(snap.toolbar.clock < 24 * 60, "the clock is read");
    s.tick(1, &[key(KEY_ENTER)], &mut snap);
    s.tick(TRANSITION_NS, &[], &mut snap);
    assert!(snap.toolbar.visible, "on the song select too");
    s.stack.navigate(Nav::Push(AppScreen::Play(1)), 0);
    s.tick(LATER, &[], &mut snap);
    // It slides out first, then nothing of it shows.
    s.tick(2 * LATER, &[], &mut snap);
    assert!(!snap.toolbar.visible);
}

#[test]
fn the_pins_come_from_the_settings_and_unknown_names_are_skipped() {
    let s = state(&[MUSIC, "no-such-setting", VOLUME]);
    let rows: Vec<usize> = s.toolbar.pins().iter().map(|r| usize::from(*r)).collect();
    assert_eq!(
        rows,
        [Row::MenuMusic, Row::MasterVolume]
            .map(|row| Row::ALL.iter().position(|r| *r == row).unwrap())
    );
}

#[test]
fn a_right_click_on_a_row_pins_it_and_again_unpins_it() {
    let mut s = state(&[]);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[key(KEY_DOWN), key(KEY_ENTER)], &mut snap);
    assert!(s.settings_open());
    s.tick(TRANSITION_NS, &[], &mut snap);
    // Tab leaves the General section for the Audio one.
    s.tick(TRANSITION_NS * 10, &[key(KEY_TAB)], &mut snap);
    let panel = s.panel.as_ref().unwrap();
    // The first row of the Audio section: the master volume.
    let row = s.settings_layout.row(panel.screen.slot(0)).centre();
    let right = |down| button(MouseButton::Right, down);
    s.tick(
        LATER,
        &[at(row[0], row[1]), right(true), right(false)],
        &mut snap,
    );
    assert_eq!(s.toolbar.pins().len(), 1);
    assert_eq!(s.live_settings().general.pinned_settings, [VOLUME]);
    assert_eq!(toast_variant(snap.toast), Some(crate::import::TOAST_PINNED));
    s.tick(LATER + 1, &[right(true)], &mut snap);
    assert!(s.toolbar.pins().is_empty());
    assert_eq!(
        toast_variant(snap.toast),
        Some(crate::import::TOAST_UNPINNED)
    );
    s.tick(LATER + 2, &[right(true)], &mut snap);
    // Closing commits and saves the pin.
    s.tick(LATER + 3, &[key(KEY_ESCAPE)], &mut snap);
    assert_eq!(s.settings().general.pinned_settings, [VOLUME]);
    let saved = s.take_save_request().expect("the pin is saved");
    assert_eq!(saved.general.pinned_settings, [VOLUME]);
}

#[test]
fn a_right_click_off_the_rows_or_on_a_button_row_pins_nothing() {
    let mut s = state(&[]);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[key(KEY_DOWN), key(KEY_ENTER)], &mut snap);
    s.tick(TRANSITION_NS, &[], &mut snap);
    let right = |down| button(MouseButton::Right, down);
    s.tick(
        LATER,
        &[at(1270.0, 700.0), right(true), right(false)],
        &mut snap,
    );
    assert!(s.live_settings().general.pinned_settings.is_empty());
    // A status row cannot be pinned.
    let preview = Row::ALL
        .iter()
        .position(|r| *r == Row::SkinPreview)
        .unwrap();
    s.toggle_pin(preview, LATER);
    assert!(s.live_settings().general.pinned_settings.is_empty());
}

#[test]
fn at_most_eight_settings_can_be_pinned() {
    let mut s = state(&[]);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[key(KEY_DOWN), key(KEY_ENTER)], &mut snap);
    s.tick(TRANSITION_NS, &[], &mut snap);
    let pinnable: Vec<usize> = Row::ALL
        .iter()
        .enumerate()
        .filter(|(_, row)| s.rows.pin_widget(**row, &s.settings).is_some())
        .map(|(i, _)| i)
        .collect();
    assert!(pinnable.len() > 9);
    for row in &pinnable[..8] {
        s.toggle_pin(*row, LATER);
    }
    assert_eq!(s.toolbar.pins().len(), 8);
    assert_eq!(
        toast_variant(s.toast.frame()),
        Some(crate::import::TOAST_PINNED)
    );
    s.toggle_pin(pinnable[8], LATER);
    assert_eq!(s.toolbar.pins().len(), 8);
    assert_eq!(s.live_settings().general.pinned_settings.len(), 8);
    assert_eq!(
        toast_variant(s.toast.frame()),
        Some(crate::import::TOAST_PIN_FULL)
    );
    // Taking one off makes room.
    s.toggle_pin(pinnable[0], LATER);
    s.toggle_pin(pinnable[8], LATER);
    assert_eq!(s.toolbar.pins().len(), 8);
}

#[test]
fn clicking_a_pin_opens_its_popup_and_a_click_elsewhere_closes_it() {
    let mut s = state(&[MUSIC]);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    click_pin(&mut s, &mut snap, 1, 0);
    assert!(snap.toolbar.popup.is_some());
    assert!(s.popup_editing && s.editing.is_some());
    // Only one popup at a time; a click outside takes it away, and the click is its own.
    click(&mut s, &mut snap, 2, [20.0, 600.0]);
    assert!(snap.toolbar.popup.is_none());
    assert!(!s.popup_editing && s.editing.is_none());
    assert!(matches!(s.stack().top(), AppScreen::Menu(menu) if !menu.is_open()));
}

#[test]
fn escape_closes_the_popup_before_it_leaves_the_screen() {
    let mut s = state(&[MUSIC]);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    click_pin(&mut s, &mut snap, 1, 0);
    assert!(snap.toolbar.popup.is_some());
    // The popup consumes Escape before the main menu can start its exit hold.
    let nav = s.tick(2, &[key(KEY_ESCAPE)], &mut snap);
    assert_eq!(nav, Navigated::Stay);
    assert!(snap.toolbar.popup.is_none());
    let hold = Theme::ns(s.theme().hold_confirm_ms);
    assert_eq!(s.tick(hold + 2, &[], &mut snap), Navigated::Stay);
    let mut escape = key(KEY_ESCAPE);
    escape.time_ns = hold + 3;
    assert_eq!(
        s.tick(escape.time_ns, &[escape], &mut snap),
        Navigated::Stay
    );
    assert_eq!(
        s.tick(escape.time_ns + hold, &[], &mut snap),
        Navigated::Exit
    );
}

#[test]
fn a_value_from_the_popup_applies_at_once_and_is_saved_when_it_closes() {
    let mut s = state(&[MUSIC]);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    assert!(s.settings().audio.menu_music);
    click_pin(&mut s, &mut snap, 1, 0);
    let popup = snap.toolbar.popup.expect("open");
    assert_eq!(usize::from(popup.row), s.toolbar.pins()[0] as usize);
    let row = s.toolbar_layout().row(0, 0.0).row(0).centre();
    click(&mut s, &mut snap, 2, row);
    // Live, not yet committed.
    assert!(!s.live_settings().audio.menu_music);
    assert!(s.settings().audio.menu_music);
    assert!(s.take_save_request().is_none());
    click(&mut s, &mut snap, 3, [20.0, 600.0]);
    assert!(!s.settings().audio.menu_music);
    let saved = s.take_save_request().expect("saved once it closed");
    assert!(!saved.audio.menu_music);
    assert!(s.take_settings_changed());
}

#[test]
fn a_slider_popup_drags() {
    let mut s = state(&[VOLUME]);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    click_pin(&mut s, &mut snap, 1, 0);
    let widget = s.toolbar_layout().row(0, 0.0).widget(0);
    let y = widget.y + widget.height / 2.0;
    let x = widget.x + widget.width * 0.1;
    s.tick(
        2,
        &[at(x, y), button(MouseButton::Left, true), at(x + 5.0, y)],
        &mut snap,
    );
    let low = s.live_settings().audio.master_volume;
    assert!(low < 0.5, "{low}");
    s.tick(
        3,
        &[at(x + 100.0, y), button(MouseButton::Left, false)],
        &mut snap,
    );
    let high = s.live_settings().audio.master_volume;
    assert!(high > low, "{low} -> {high}");
    s.tick(4, &[at(x + 300.0, y)], &mut snap);
    assert_eq!(s.live_settings().audio.master_volume, high, "released");
}

#[test]
fn another_pin_switches_the_popup() {
    let mut s = state(&[MUSIC, VOLUME]);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    click_pin(&mut s, &mut snap, 1, 0);
    let first = snap.toolbar.popup.unwrap().row;
    click_pin(&mut s, &mut snap, 2, 1);
    let second = snap.toolbar.popup.unwrap();
    assert_ne!(first, second.row);
    assert_eq!(second.pin, 1);
    click_pin(&mut s, &mut snap, 3, 1);
    assert!(snap.toolbar.popup.is_none());
}

#[test]
fn the_settings_button_opens_the_panel_and_commits_the_popup_first() {
    let mut s = state(&[MUSIC]);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    click_pin(&mut s, &mut snap, 1, 0);
    let row = s.toolbar_layout().row(0, 0.0).row(0).centre();
    click(&mut s, &mut snap, 2, row);
    let button = s.toolbar_layout().settings.centre();
    click(&mut s, &mut snap, 3, button);
    assert!(s.settings_open());
    assert!(snap.toolbar.popup.is_none());
    assert!(
        !s.settings().audio.menu_music,
        "the popup's change was kept"
    );
    // The panel starts from it.
    assert!(!s.live_settings().audio.menu_music);
}

#[test]
fn the_home_button_goes_back_to_the_main_menu() {
    let mut s = state(&[]);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[key(KEY_ENTER)], &mut snap);
    s.tick(TRANSITION_NS, &[], &mut snap);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    let home = s.toolbar_layout().home.centre();
    click(&mut s, &mut snap, 2 * TRANSITION_NS, home);
    assert!(matches!(s.stack().top(), AppScreen::Menu(_)));
    assert_eq!(s.stack().depth(), 1);
}

#[test]
fn the_toolbar_takes_clicks_on_it_and_the_menu_below_still_works() {
    let mut s = state(&[]);
    let mut snap = ShellSnapshot::default();
    // The bar's empty middle is not clicked through to anything.
    let bar = s.toolbar_layout().bar;
    click(&mut s, &mut snap, 0, [bar.width / 2.0, bar.height / 2.0]);
    assert!(matches!(s.stack().top(), AppScreen::Menu(_)));
    // The logo opens the buttons, then Play goes on (ADR-0186).
    let (logo, _) = s.layout.logo_alone();
    click(&mut s, &mut snap, 1, logo);
    let later = 2_000_000_000;
    let play = match s.stack().top() {
        AppScreen::Menu(menu) => menu.snapshot(&s.layout, later).buttons[0].rect.centre(),
        other => panic!("{other:?}"),
    };
    click(&mut s, &mut snap, later, play);
    assert_eq!(*s.stack().top(), AppScreen::SongSelect);
    assert!(snap.logo_flight.is_some());
}

/// Opens the player's popup by clicking its button, the bar being in.
fn open_player(s: &mut ShellState, snap: &mut ShellSnapshot, now: u64) {
    let point = s.toolbar_layout().player.centre();
    click(s, snap, now, point);
    assert!(snap.toolbar.player.is_some());
}

/// Clicks the player's button `button` (0 shuffle, 1 previous, 2 play/pause, 3 next, 4 repeat,
/// 5 queue).
fn click_player_button(s: &mut ShellState, snap: &mut ShellSnapshot, now: u64, button: usize) {
    let point = s.toolbar_layout().player_rects(0.0).buttons[button].centre();
    click(s, snap, now, point);
}

#[test]
fn the_player_button_opens_its_popup_and_a_click_outside_or_escape_closes_it() {
    let mut s = state(&[]);
    let mut snap = ShellSnapshot::default();
    open_player(&mut s, &mut snap, LATER);
    click(&mut s, &mut snap, 2 * LATER, [5.0, 700.0]);
    assert!(snap.toolbar.player.is_none());
    open_player(&mut s, &mut snap, 3 * LATER);
    s.tick(4 * LATER, &[key(KEY_ESCAPE)], &mut snap);
    assert!(snap.toolbar.player.is_none());
    // Escape closed the popup only: the menu is still there.
    assert!(matches!(s.stack().top(), AppScreen::Menu(_)));
    // The button again closes it.
    open_player(&mut s, &mut snap, 5 * LATER);
    let point = s.toolbar_layout().player.centre();
    click(&mut s, &mut snap, 6 * LATER, point);
    assert!(snap.toolbar.player.is_none());
}

#[test]
fn the_player_and_a_setting_popup_do_not_show_together() {
    let mut s = state(&[MUSIC]);
    let mut snap = ShellSnapshot::default();
    click_pin(&mut s, &mut snap, LATER, 0);
    assert!(snap.toolbar.popup.is_some());
    open_player(&mut s, &mut snap, 2 * LATER);
    assert!(snap.toolbar.popup.is_none());
    click_pin(&mut s, &mut snap, 3 * LATER, 0);
    assert!(snap.toolbar.popup.is_some() && snap.toolbar.player.is_none());
}

#[test]
fn the_players_buttons_and_seek_reach_the_menu_music_once() {
    let mut s = state(&[]);
    let mut snap = ShellSnapshot::default();
    open_player(&mut s, &mut snap, LATER);
    assert_eq!(s.take_music_commands(), MusicCommands::default());
    click_player_button(&mut s, &mut snap, 2 * LATER, 3);
    assert_eq!(
        s.take_music_commands(),
        MusicCommands {
            next: true,
            ..MusicCommands::default()
        }
    );
    assert_eq!(s.take_music_commands(), MusicCommands::default());
    click_player_button(&mut s, &mut snap, 3 * LATER, 1);
    assert!(s.take_music_commands().previous);
    click_player_button(&mut s, &mut snap, 4 * LATER, 2);
    assert!(s.take_music_commands().play_pause);
    assert!(snap.toolbar.player.is_some(), "the buttons keep it open");
    // A drag along the bar keeps its latest position.
    let rects = s.toolbar_layout().player_rects(0.0);
    let y = rects.bar.y + rects.bar.height / 2.0;
    let x_at = |share: f32| rects.bar.x + rects.bar.width * share;
    s.tick(
        5 * LATER,
        &[
            at(x_at(0.2), y),
            button(MouseButton::Left, true),
            at(x_at(0.5), y),
            at(x_at(0.75), y),
            button(MouseButton::Left, false),
            at(x_at(0.9), y),
        ],
        &mut snap,
    );
    let seek = s.take_music_commands().seek.expect("a seek");
    assert!((seek - 0.75).abs() < 1e-3, "{seek}");
}

#[test]
fn on_the_song_select_previous_and_next_move_the_selection_by_set() {
    let (mut s, mut snap, _producer) = super::super::tests::in_song_select();
    let t = 4 * LATER;
    s.tick(t, &[], &mut snap);
    assert_eq!(s.song_select().selected(), Some((0, 0)));
    open_player(&mut s, &mut snap, t + LATER);
    click_player_button(&mut s, &mut snap, t + 2 * LATER, 3);
    assert_eq!(s.song_select().selected().map(|(set, _)| set), Some(1));
    click_player_button(&mut s, &mut snap, t + 3 * LATER, 1);
    assert_eq!(s.song_select().selected().map(|(set, _)| set), Some(0));
    // The music is not asked to change track itself: the selection does that.
    let commands = s.take_music_commands();
    assert!(!commands.next && !commands.previous);
    // Play/pause and seek still go to the music.
    click_player_button(&mut s, &mut snap, t + 4 * LATER, 2);
    assert!(s.take_music_commands().play_pause);
}

#[test]
fn the_player_shows_the_title_and_artist_of_the_playing_set() {
    let (mut s, mut snap, _producer) = super::super::tests::in_song_select();
    s.set_menu_track(Some((1, 0)));
    s.tick(5 * LATER, &[], &mut snap);
    assert_eq!(&*snap.now_playing.title, "b");
    assert_eq!(&*snap.now_playing.artist, "b");
    let key = snap.now_playing.key;
    s.set_menu_track(Some((0, 1)));
    s.tick(6 * LATER, &[], &mut snap);
    assert_eq!(&*snap.now_playing.title, "a");
    assert_ne!(snap.now_playing.key, key);
    // The same set again keeps the same strings, without a new allocation.
    let title = Arc::clone(&snap.now_playing.title);
    s.tick(7 * LATER, &[], &mut snap);
    assert!(Arc::ptr_eq(&title, &snap.now_playing.title));
    s.set_menu_track(None);
    s.tick(8 * LATER, &[], &mut snap);
    assert!(snap.now_playing.title.is_empty());
}

/// The bar is sized for what it shows: the artist without the source, which the popup adds.
#[test]
fn the_player_is_sized_for_the_texts_of_the_bar() {
    let (s, mut snap, _producer) = super::super::tests::in_song_select();
    let fonts = Arc::new(slam_text::FontRegistry::with_builtin());
    let mut s = s.with_fonts(Arc::clone(&fonts));
    s.set_localizer(Arc::new(slam_ui::i18n::Localizer::builtin().unwrap()));
    s.set_menu_track(None);
    s.tick(5 * LATER, &[], &mut snap);
    assert!(s.now_widths[0] == 0.0 && s.now_widths[1] > 60.0);
    s.set_menu_track(Some((1, 0)));
    s.tick(6 * LATER, &[], &mut snap);
    let bar = slam_ui::toolbar::player_text_widths(fonts, &s.theme, "b", "b");
    assert_eq!(s.now_widths, bar);
    assert!(s.now_text.subtitle > bar[1] * 2.0, "with the source");
}

#[test]
fn the_playing_state_reaches_the_frame() {
    let mut s = state(&[]);
    let mut snap = ShellSnapshot::default();
    s.set_now_playing(true, true, Some(12_000.0), Some(60_000.0));
    s.tick(LATER, &[], &mut snap);
    let now = snap.toolbar.now_playing;
    assert!(now.available && now.paused);
    assert_eq!((now.position_ms, now.length_ms), (12_000.0, 60_000.0));
    assert_eq!(now.progress(), 0.2);
    s.set_now_playing(false, false, None, None);
    s.tick(2 * LATER, &[], &mut snap);
    assert_eq!(snap.toolbar.now_playing, Default::default());
}

#[test]
fn leaving_for_a_play_closes_the_players_popup() {
    let mut s = state(&[]);
    let mut snap = ShellSnapshot::default();
    open_player(&mut s, &mut snap, LATER);
    s.stack.navigate(Nav::Push(AppScreen::Play(1)), 0);
    s.tick(2 * LATER, &[], &mut snap);
    assert!(snap.toolbar.player.is_none());
}

#[test]
fn the_song_select_makes_room_for_the_bar() {
    let s = state(&[]);
    let bar = s.toolbar_layout().height();
    assert!(s.song_layout.header.y >= bar);
}

#[test]
fn the_toolbar_leaves_with_the_screen_into_a_play() {
    let mut s = state(&[]);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    s.tick(1, &[key(KEY_ENTER)], &mut snap);
    s.tick(LATER, &[], &mut snap);
    assert_eq!(snap.toolbar.slide, 1.0);
    assert!(!snap.toolbar.follows);
    let start = 2 * LATER;
    s.stack.navigate(Nav::Push(AppScreen::Play(1)), start);
    // Half-way the leaving screen is half gone, and so is the bar: it follows the pose.
    s.tick(start + TRANSITION_NS / 2, &[], &mut snap);
    assert!(snap.toolbar.follows);
    assert!(snap.toolbar.visible);
    let mid = snap.toolbar.slide;
    assert!(mid > 0.0 && mid < 1.0, "{mid}");
    let early = {
        s.tick(start + TRANSITION_NS / 8, &[], &mut snap);
        snap.toolbar.slide
    };
    assert!(
        early > mid,
        "{early} then {mid}: it goes out with the screen"
    );
    // At the end the own timer takes over from where the bar was, and hides it.
    let slide = (s.theme.toolbar_slide_ms * 1e6) as u64;
    s.tick(start + TRANSITION_NS, &[], &mut snap);
    s.tick(start + TRANSITION_NS + slide + 1, &[], &mut snap);
    assert!(!snap.toolbar.follows);
    assert!(!snap.toolbar.visible);
}

#[test]
fn the_toolbar_stays_between_the_menus_during_their_transition() {
    let mut s = state(&[]);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    s.tick(LATER, &[], &mut snap);
    s.stack
        .navigate(Nav::Push(AppScreen::SongSelect), 2 * LATER);
    s.tick(2 * LATER + TRANSITION_NS / 3, &[], &mut snap);
    assert!(snap.toolbar.follows);
    assert!(
        (snap.toolbar.slide - 1.0).abs() < 1e-3,
        "{}",
        snap.toolbar.slide
    );
}

#[test]
fn the_toolbar_comes_in_with_the_screen_leaving_a_play() {
    let mut s = state(&[]);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    s.stack.navigate(Nav::Push(AppScreen::Play(1)), 0);
    s.tick(LATER, &[], &mut snap);
    s.tick(2 * LATER, &[], &mut snap);
    assert!(!snap.toolbar.visible);
    let start = 3 * LATER;
    s.stack.navigate(Nav::Pop, start);
    s.tick(start + TRANSITION_NS / 4, &[], &mut snap);
    let early = snap.toolbar.slide;
    s.tick(start + 3 * TRANSITION_NS / 4, &[], &mut snap);
    assert!(snap.toolbar.follows);
    assert!(snap.toolbar.slide > early, "it arrives with the screen");
}

#[test]
fn arrows_step_a_slider_popup() {
    let mut s = state(&[VOLUME]);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    click_pin(&mut s, &mut snap, 1, 0);
    let before = s.live_settings().audio.master_volume;
    s.tick(2, &[key(KEY_LEFT)], &mut snap);
    let lower = s.live_settings().audio.master_volume;
    assert!(lower < before, "{before} -> {lower}");
    let repeat = InputEvent {
        time_ns: 0,
        kind: InputKind::KeyRepeat {
            scancode: KEY_RIGHT,
        },
    };
    s.tick(3, &[key(KEY_LEFT), key(KEY_RIGHT), repeat], &mut snap);
    let higher = s.live_settings().audio.master_volume;
    assert!(higher > lower && higher <= before, "{lower} -> {higher}");
}

#[test]
fn arrows_go_to_the_screen_without_a_slider_popup() {
    let mut s = state(&[VOLUME]);
    let mut snap = ShellSnapshot::default();
    s.tick(0, &[], &mut snap);
    let before = s.live_settings().audio.master_volume;
    s.tick(1, &[key(KEY_LEFT)], &mut snap);
    assert_eq!(s.live_settings().audio.master_volume, before);
}

#[test]
fn the_default_shows_only_the_menu_and_the_menu_opens_the_editor() {
    let settings = Settings::default();
    let mut settings = settings;
    let pins = [Row::MenuMusic, Row::ConfigureTablet];
    settings.general.pinned_settings = pins.map(|row| row.name().to_owned()).into();
    let mut s = ShellState::new(
        interface_theme(&settings, settings.general.menu_scale),
        1280.0,
        720.0,
        1.0,
    )
    .with_settings(settings);
    let mut snap = ShellSnapshot::default();
    let layout = s.toolbar_layout();
    assert!(layout.pins().is_empty());
    let [x, y] = layout.pin_menu.unwrap().centre();
    s.handle(&[at(x, y), button(MouseButton::Left, true)], LATER);
    assert!(s.toolbar.pin_menu_open());
    s.toolbar_event(ToolbarEvent::EditPins, LATER);
    s.tick(LATER + TRANSITION_NS, &[], &mut snap);
    let panel = s.settings_screen().unwrap();
    assert_eq!(
        panel.page_section(),
        Some(slam_ui::settings_screen::DESIGN_SECTION)
    );
    assert!(s.editor_layout(LATER + TRANSITION_NS).is_some());
}

#[test]
fn ctrl_drag_moves_fixed_items_and_saves_without_opening_them() {
    let mut s = state(&[VOLUME]);
    let layout = s.toolbar_layout();
    let [x, y] = layout.home.centre();
    s.handle(
        &[
            key(KEY_LEFT_CTRL),
            at(x, y),
            button(MouseButton::Left, true),
            at(layout.settings.x + layout.settings.width / 4.0, y),
            button(MouseButton::Left, false),
        ],
        LATER,
    );
    let layout = s.toolbar_layout();
    assert!(layout.home.x < layout.settings.x);
    assert!(!s.settings_open());
    let saved = s.take_save_request().expect("the layout is saved");
    assert!(saved.general.toolbar_layout.contains_key("home"));
    assert_eq!(saved.general.pinned_settings, [VOLUME]);
    // Nothing overlaps and everything stays on the bar.
    for (item, rect) in [
        (Target::Settings, layout.settings),
        (Target::Home, layout.home),
        (Target::Clock, layout.clock),
        (Target::Notifications, layout.notifications),
    ] {
        assert!(rect.x >= layout.bar.x - 0.01, "{item:?}");
        for other in [layout.settings, layout.home] {
            if other != rect {
                assert!(
                    rect.x + rect.width <= other.x + 0.01 || other.x + other.width <= rect.x + 0.01
                );
            }
        }
    }
}

#[test]
fn a_ctrl_drop_snaps_to_the_grid_and_without_the_snap_lands_exactly() {
    for snap in [true, false] {
        let mut s = state(&[VOLUME]);
        s.settings.general.toolbar_grid_snap = snap;
        s.settings.general.toolbar_grid_size = 16.0;
        let layout = s.toolbar_layout();
        let [x, y] = layout.clock.centre();
        let want = layout.bar.x + 301.0;
        s.handle(
            &[
                key(KEY_LEFT_CTRL),
                at(x, y),
                button(MouseButton::Left, true),
                at(want + layout.clock.width / 2.0, y),
                button(MouseButton::Left, false),
            ],
            LATER,
        );
        let saved = s.take_save_request().expect("saved");
        let slot = &saved.general.toolbar_layout["clock"];
        let units = slot.offset;
        if snap {
            assert!(
                (units / 16.0 - (units / 16.0).round()).abs() < 1e-3,
                "{slot:?}"
            );
        } else {
            assert!((s.toolbar_layout().clock.x - want).abs() < 0.5);
        }
        // The grid ticks show while an item is held, and only with the snap.
        assert_eq!(s.toolbar_grid().is_some(), snap);
    }
}

#[test]
fn the_items_ease_to_their_places_and_hit_tests_follow() {
    let mut s = state(&[VOLUME]);
    let mut snap = ShellSnapshot::default();
    s.tick(LATER, &[], &mut snap);
    let layout = s.toolbar_layout();
    let before = layout.home;
    let [x, y] = layout.settings.centre();
    // Settings dropped on the home button: home gives way, smoothly.
    s.tick(
        LATER + 1,
        &[
            key(KEY_LEFT_CTRL),
            at(x, y),
            button(MouseButton::Left, true),
            at(before.x + before.width / 2.0, y),
            button(MouseButton::Left, false),
        ],
        &mut snap,
    );
    s.tick(LATER + 2, &[], &mut snap);
    let start = s.toolbar_layout().home;
    let end = s.toolbar_target_layout().home;
    assert!((end.x - before.x).abs() > 10.0, "{before:?} {end:?}");
    assert!(
        (start.x - before.x).abs() < 1.0,
        "it starts where it was: {start:?}"
    );
    s.tick(LATER + 2 + 125_000_000, &[], &mut snap);
    let middle = s.toolbar_layout();
    assert!((middle.home.x - end.x).abs() < (start.x - end.x).abs());
    assert!((middle.home.x - end.x).abs() > 0.5, "still on its way");
    // The press goes to what is shown there.
    let [mx, my] = middle.home.centre();
    assert_eq!(middle.target_at(mx, my), Some(Target::Home));
    s.tick(LATER + 2 + 400_000_000, &[], &mut snap);
    assert_eq!(s.toolbar_layout().home, end);
}

#[test]
fn reset_layout_clears_the_positions_and_a_resize_keeps_right_edge_items_right() {
    let mut s = state(&[VOLUME]);
    s.settings.general.toolbar_layout.insert(
        "notifications".into(),
        crate::settings::model::ToolbarSlot {
            anchor: "right".into(),
            offset: -120.0,
        },
    );
    let right_gap = |s: &ShellState| {
        let l = s.toolbar_target_layout();
        l.bar.x + l.bar.width - (l.notifications.x + l.notifications.width)
    };
    let wide = right_gap(&s);
    assert!(wide > 100.0 * s.toolbar_target_layout().scale);
    s.reset_toolbar_layout();
    assert!(s.live_settings().general.toolbar_layout.is_empty());
    assert!(right_gap(&s) < wide);
}

#[test]
fn throwing_a_pin_off_the_toolbar_unpins_it_and_saves() {
    let mut s = state(&[VOLUME, MUSIC]);
    s.settings.general.toolbar_order = vec![format!("pin:{VOLUME}"), format!("pin:{MUSIC}")];
    let [x, y] = s.toolbar_layout().pins()[0].centre();
    let mut snap = ShellSnapshot::default();
    s.tick(
        LATER,
        &[
            key(KEY_LEFT_CTRL),
            at(x, y),
            button(MouseButton::Left, true),
            at(x, y + 100.0),
            button(MouseButton::Left, false),
        ],
        &mut snap,
    );
    assert_eq!(s.settings().general.pinned_settings, [MUSIC]);
    assert_eq!(s.settings().general.toolbar_order, [format!("pin:{MUSIC}")]);
    assert_eq!(
        toast_variant(snap.toast),
        Some(crate::import::TOAST_UNPINNED)
    );
    assert_eq!(
        s.take_save_request().unwrap().general.pinned_settings,
        [MUSIC]
    );

    let thrown = snap
        .toolbar
        .thrown_pin
        .expect("the removed pin still has a visual");
    assert_eq!(usize::from(thrown.row), Row::MasterVolume as usize);
    assert!((thrown.rect.centre()[1] - (y + 100.0)).abs() < 0.01);
    s.tick(
        LATER + slam_ui::toolbar::ThrownPin::duration(&s.theme),
        &[],
        &mut snap,
    );
    assert!(snap.toolbar.thrown_pin.is_none());
}

#[test]
fn throwing_a_pin_off_the_preview_unpins_it_in_the_settings_edit() {
    let mut s = state(&[VOLUME, MUSIC]);
    let mut snap = ShellSnapshot::default();
    s.toolbar_event(ToolbarEvent::EditPins, LATER);
    let now = LATER + TRANSITION_NS;
    s.tick(now, &[], &mut snap);
    let editor = s.editor_layout(now).expect("editor revealed");
    let [x, y] = editor.bar.pins()[0].centre();
    s.tick(
        now + 1,
        &[
            at(x, y),
            button(MouseButton::Left, true),
            at(1050.0, y),
            button(MouseButton::Left, false),
        ],
        &mut snap,
    );
    assert_eq!(s.live_settings().general.pinned_settings, [MUSIC]);
    assert_eq!(s.settings().general.pinned_settings, [VOLUME, MUSIC]);
    assert_eq!(
        toast_variant(snap.toast),
        Some(crate::import::TOAST_UNPINNED)
    );

    let thrown = snap
        .toolbar
        .thrown_pin
        .expect("the released preview pin is an overlay");
    assert!((thrown.rect.centre()[0] - 1050.0).abs() < 0.01);
}

#[test]
fn the_design_preview_edits_the_icon_and_reorders_without_ctrl() {
    let mut s = state(&[VOLUME]);
    let mut snap = ShellSnapshot::default();
    s.toolbar_event(ToolbarEvent::EditPins, LATER);
    let now = LATER + TRANSITION_NS;
    s.tick(now, &[], &mut snap);
    let editor = s.editor_layout(now).expect("editor revealed");
    let [x, y] = editor.choices[2].centre();
    s.handle(
        &[
            at(x, y),
            button(MouseButton::Left, true),
            button(MouseButton::Left, false),
        ],
        now,
    );
    s.tick(now + 1, &[], &mut snap);
    assert_eq!(s.live_settings().general.pinned_icons.get(VOLUME), Some(&2));
    assert_eq!(
        snap.toolbar.pin_icons[0],
        Some(slam_ui::settings_screen::icons::Icon::Headphones)
    );
    let [x, y] = editor.bar.home.centre();
    s.handle(
        &[
            at(x, y),
            button(MouseButton::Left, true),
            at(editor.bar.settings.x + editor.bar.settings.width / 4.0, y),
            button(MouseButton::Left, false),
        ],
        now + 2,
    );
    assert!(s.toolbar_layout().home.x < s.toolbar_layout().settings.x);
    assert!(s.settings_open());
    s.close_settings(now + 3);
    assert_eq!(
        s.take_save_request().unwrap().general.pinned_icons[VOLUME],
        2
    );
}

#[test]
fn pin_addition_pulses_for_a_second_and_complex_pins_open_their_page() {
    use super::customize::row_index;
    let mut s = state(&[]);
    let mut snap = ShellSnapshot::default();
    s.open_settings(0);
    let row = row_index(Row::ConfigureTablet);
    s.toggle_pin(row, LATER);
    s.tick(LATER + 999_999_999, &[], &mut snap);
    assert_eq!(snap.toolbar.pin_pulse, Some((row as u16, LATER)));
    s.tick(LATER + 1_000_000_000, &[], &mut snap);
    assert!(snap.toolbar.pin_pulse.is_none());
    s.close_settings(LATER + 1_000_000_001);
    s.tick(LATER + 1_000_000_001 + TRANSITION_NS, &[], &mut snap);
    s.toolbar_event(ToolbarEvent::OpenPopup { pin: 0 }, LATER + 2_000_000_000);
    let [x, y] = s.toolbar_layout().popup(0).centre();
    s.handle(
        &[at(x, y), button(MouseButton::Left, true)],
        LATER + 2_000_000_001,
    );
    assert_eq!(
        s.settings_screen().unwrap().page_section(),
        Some(slam_ui::settings_screen::TABLET_SECTION)
    );
}

#[test]
fn shuffle_repeat_and_queue_buttons_change_the_settings_and_the_frame() {
    use slam_ui::toolbar::Repeat;
    let mut s = state(&[]);
    let mut snap = ShellSnapshot::default();
    open_player(&mut s, &mut snap, LATER);
    assert!(!s.live_settings().general.player_shuffle);
    click_player_button(&mut s, &mut snap, 2 * LATER, 0);
    assert!(s.live_settings().general.player_shuffle);
    click_player_button(&mut s, &mut snap, 3 * LATER, 0);
    assert!(!s.live_settings().general.player_shuffle);
    for want in [Repeat::All, Repeat::One, Repeat::Off] {
        let at = 4 * LATER + 4 * want as u64 * LATER;
        click_player_button(&mut s, &mut snap, at, 4);
        assert_eq!(s.live_settings().general.player_repeat, want);
    }
    assert!(!snap.toolbar.queue_open);
    click_player_button(&mut s, &mut snap, 20 * LATER, 5);
    assert!(snap.toolbar.queue_open);
    click_player_button(&mut s, &mut snap, 21 * LATER, 5);
    assert!(!snap.toolbar.queue_open);
    assert!(
        snap.toolbar.player.is_some(),
        "none of them closes the card"
    );
}

#[test]
fn the_player_model_is_rebuilt_only_when_the_picker_changed() {
    use super::super::next_track::{NextTrack, PlayerCommand};
    use crate::playlists::Playlists;
    let (mut s, _snap, _producer) = super::super::tests::in_song_select();
    let mut next = NextTrack::new(Playlists::in_memory(Vec::new()));
    let mut rng = 5;
    next.sync(
        s.files(),
        false,
        slam_ui::toolbar::Repeat::Off,
        None,
        &mut rng,
    );
    s.set_player_model(&next);
    let first = Arc::clone(&s.now_text.model);
    assert!(first.queue.is_empty());
    // Nothing changed: the same snapshot, not a copy.
    s.set_player_model(&next);
    assert!(Arc::ptr_eq(&first, &s.now_text.model));
    // The settings are followed by the model.
    next.sync(
        s.files(),
        true,
        slam_ui::toolbar::Repeat::One,
        None,
        &mut rng,
    );
    s.set_player_model(&next);
    let second = Arc::clone(&s.now_text.model);
    assert!(!Arc::ptr_eq(&first, &second));
    assert!(second.shuffle && second.repeat == slam_ui::toolbar::Repeat::One);
    assert!(second.generation > first.generation);
    // A queued map shows its set's title and artist.
    let files = Arc::new(s.files().to_vec());
    next.apply(
        PlayerCommand::QueueAdd {
            set: 1,
            difficulty: 0,
        },
        &files,
        &mut rng,
        None,
    );
    s.set_player_model(&next);
    let third = Arc::clone(&s.now_text.model);
    assert_eq!(third.queue.len(), 1);
    assert_eq!(third.queue[0].set, 1);
    assert_eq!(
        &*third.queue[0].title,
        &*s.song_select().list().sets[1].title
    );
    s.set_player_model(&next);
    assert!(Arc::ptr_eq(&third, &s.now_text.model));
}

#[test]
fn add_from_library_adds_the_selection_on_the_song_select_and_opens_it_elsewhere() {
    use super::super::next_track::PlayerCommand;
    use slam_ui::toolbar::PlayerAction;
    // On the song select the selected difficulty is queued.
    let (mut s, _snap, _producer) = super::super::tests::in_song_select();
    let selected = s.song_select().selected().expect("a selection");
    s.toolbar_event(
        ToolbarEvent::Player(PlayerAction::AddFromLibrary),
        2 * LATER,
    );
    assert_eq!(
        s.take_player_commands(),
        vec![PlayerCommand::QueueAdd {
            set: selected.0,
            difficulty: selected.1,
        }]
    );
    assert!(matches!(s.stack().top(), AppScreen::SongSelect));
    // The "+" of a playlist adds the same one to it.
    s.toolbar_event(
        ToolbarEvent::Player(PlayerAction::PlaylistAddSelected(3)),
        3 * LATER,
    );
    assert_eq!(
        s.take_player_commands(),
        vec![PlayerCommand::PlaylistAddMap {
            index: 3,
            set: selected.0,
            difficulty: selected.1,
        }]
    );
    // On the main menu it opens the song select and queues nothing.
    let mut menu = state(&[]);
    assert!(matches!(menu.stack().top(), AppScreen::Menu(_)));
    menu.toolbar_event(
        ToolbarEvent::Player(PlayerAction::AddFromLibrary),
        2 * LATER,
    );
    assert!(matches!(menu.stack().top(), AppScreen::SongSelect));
    assert!(menu.take_player_commands().is_empty());
}

#[test]
fn the_panels_actions_become_the_pickers_commands() {
    use super::super::next_track::{NextTrack, PlayerCommand};
    use crate::playlists::{Playlist, Playlists};
    use slam_ui::toolbar::PlayerAction;
    let (mut s, _snap, _producer) = super::super::tests::in_song_select();
    let list = |name: &str| Playlist {
        name: name.to_owned(),
        maps: Vec::new(),
    };
    let mut next = NextTrack::new(Playlists::in_memory(vec![list("Warm-up"), list("Streams")]));
    let mut rng = 3;
    next.sync(
        s.files(),
        false,
        slam_ui::toolbar::Repeat::Off,
        None,
        &mut rng,
    );
    s.set_player_model(&next);
    let player = |s: &mut ShellState, action| {
        s.toolbar_event(ToolbarEvent::Player(action), 2 * LATER);
        s.take_player_commands()
    };
    // A default name, numbered after the playlists there are.
    assert_eq!(
        player(&mut s, PlayerAction::SaveAsPlaylist),
        vec![PlayerCommand::PlaylistFromQueue {
            name: "Playlist 3".to_owned()
        }]
    );
    assert_eq!(
        player(&mut s, PlayerAction::PlaylistCreate),
        vec![PlayerCommand::PlaylistCreate {
            name: "Playlist 3".to_owned()
        }]
    );
    assert_eq!(
        player(&mut s, PlayerAction::PlaylistDelete(1)),
        vec![PlayerCommand::PlaylistDelete(1)]
    );
    assert_eq!(
        player(&mut s, PlayerAction::QueueMove { from: 1, to: 0 }),
        vec![PlayerCommand::QueueMove { from: 1, to: 0 }]
    );
    // Playing a playlist makes it the source and replaces the queue.
    assert_eq!(
        player(&mut s, PlayerAction::PlayPlaylist(1)),
        vec![PlayerCommand::PlayPlaylist]
    );
    assert_eq!(
        s.live_settings().general.menu_music_source.as_deref(),
        Some("Streams")
    );
    // Picking the library clears the source, a playlist names it.
    player(&mut s, PlayerAction::SetSource(Some(0)));
    assert_eq!(
        s.live_settings().general.menu_music_source.as_deref(),
        Some("Warm-up")
    );
    player(&mut s, PlayerAction::SetSource(None));
    assert_eq!(s.live_settings().general.menu_music_source, None);
    // A rename carries the typed name.
    s.toolbar.show_player(2 * LATER);
    assert!(player(&mut s, PlayerAction::PlaylistRename(0)).is_empty());
}

fn state_with_player(player: slam_ui::toolbar::ToolbarPlayer) -> ShellState {
    let mut settings = settings(&[VOLUME]);
    settings.general.toolbar_player = player;
    ShellState::new(
        interface_theme(&settings, settings.general.menu_scale),
        1280.0,
        720.0,
        1.0,
    )
    .with_settings(settings)
}

#[test]
fn throwing_the_pill_or_the_chip_off_the_toolbar_turns_the_player_off_and_saves() {
    use slam_ui::toolbar::ToolbarPlayer;
    for player in [ToolbarPlayer::Pill, ToolbarPlayer::Button] {
        let mut s = state_with_player(player);
        let mut snap = ShellSnapshot::default();
        s.tick(LATER, &[], &mut snap);
        let rect = s.toolbar_layout().player;
        assert!(rect.width > 0.0, "{player:?} is on the bar");
        let [x, y] = rect.centre();
        s.tick(
            LATER + 1,
            &[
                key(KEY_LEFT_CTRL),
                at(x, y),
                button(MouseButton::Left, true),
                at(x, y + 100.0),
                button(MouseButton::Left, false),
            ],
            &mut snap,
        );
        assert_eq!(
            s.settings().general.toolbar_player,
            ToolbarPlayer::Off,
            "{player:?}"
        );
        assert_eq!(
            s.take_save_request().unwrap().general.toolbar_player,
            ToolbarPlayer::Off
        );
        // The plate flies off like a pin's: thrown from where it was let go.
        let thrown = snap.toolbar.thrown_pin.expect("the player has a visual");
        assert!((thrown.rect.centre()[1] - (y + 100.0)).abs() < 0.01);
        assert!(thrown.widget.is_none());
        // Off the bar: no room, no popup.
        // (The shell follows the settings with a new theme every tick.)
        let live = s.live_settings().clone();
        s.set_theme(interface_theme(&live, live.general.menu_scale));
        s.tick(LATER + 2, &[], &mut snap);
        assert!(s.toolbar_layout().player_off());
        assert_eq!(s.toolbar_layout().player.width, 0.0);
        assert!(!s.toolbar.player_open());
    }
}

#[test]
fn a_pill_dropped_on_the_bar_keeps_the_player_and_a_click_opens_the_popup() {
    use slam_ui::toolbar::ToolbarPlayer;
    let mut s = state_with_player(ToolbarPlayer::Pill);
    let mut snap = ShellSnapshot::default();
    s.tick(LATER, &[], &mut snap);
    let [x, y] = s.toolbar_layout().pill_parts().text.centre();
    // Ctrl+drag within the bar only reorders: it is not a throw.
    s.tick(
        LATER + 1,
        &[
            key(KEY_LEFT_CTRL),
            at(x, y),
            button(MouseButton::Left, true),
            at(x + 40.0, y),
            button(MouseButton::Left, false),
        ],
        &mut snap,
    );
    assert_eq!(s.settings().general.toolbar_player, ToolbarPlayer::Pill);
    // A click (no Ctrl) opens the popup.
    let mut s = state_with_player(ToolbarPlayer::Pill);
    s.tick(LATER, &[], &mut snap);
    let [x, y] = s.toolbar_layout().pill_parts().text.centre();
    s.tick(
        LATER + 1,
        &[
            at(x, y),
            button(MouseButton::Left, true),
            button(MouseButton::Left, false),
        ],
        &mut snap,
    );
    assert!(s.toolbar.player_open());
}

#[test]
fn ctrl_dragging_the_pill_along_the_bar_moves_it_and_saves_the_position_on_release() {
    use slam_ui::toolbar::ToolbarPlayer;
    let mut s = state_with_player(ToolbarPlayer::Pill);
    let mut snap = ShellSnapshot::default();
    s.tick(LATER, &[], &mut snap);
    assert!(s.settings().general.toolbar_layout.is_empty());
    let before = s.toolbar_layout().player;
    let [x, y] = s.toolbar_layout().pill_parts().text.centre();
    let mut now = LATER + 1;
    s.tick(
        now,
        &[
            key(KEY_LEFT_CTRL),
            at(x, y),
            button(MouseButton::Left, true),
        ],
        &mut snap,
    );
    s.tick(now, &[at(x - 120.0, y)], &mut snap);
    // The pill is held at the pointer while dragging, nothing saved and the popup shut.
    now += 16_000_000;
    s.tick(now, &[], &mut snap);
    assert!(matches!(snap.toolbar.drag, Some((Target::Player, ..))));
    assert!(s.take_save_request().is_none());
    assert!(!s.toolbar.player_open());
    s.tick(now + 1, &[button(MouseButton::Left, false)], &mut snap);
    // Let go, it eases to its place: some time later it has got there.
    for _ in 0..40 {
        now += 16_000_000;
        s.tick(now, &[], &mut snap);
    }
    let after = s.toolbar_layout().player;
    assert!(after.x < before.x - 80.0, "{after:?} vs {before:?}");
    let saved = s.take_save_request().expect("saved on release");
    assert!(saved.general.toolbar_layout.contains_key("player"));
    assert_eq!(saved.general.toolbar_player, ToolbarPlayer::Pill);
    assert!(!s.toolbar.player_open(), "a drag is not a click");
}

#[test]
fn dragging_the_pill_without_ctrl_does_not_move_it() {
    use slam_ui::toolbar::ToolbarPlayer;
    let mut s = state_with_player(ToolbarPlayer::Pill);
    let mut snap = ShellSnapshot::default();
    s.tick(LATER, &[], &mut snap);
    let before = s.toolbar_layout().player;
    let [x, y] = s.toolbar_layout().pill_parts().text.centre();
    let mut now = LATER + 1;
    s.tick(
        now,
        &[at(x, y), button(MouseButton::Left, true), at(x - 200.0, y)],
        &mut snap,
    );
    assert!(snap.toolbar.drag.is_none());
    s.tick(now + 1, &[button(MouseButton::Left, false)], &mut snap);
    for _ in 0..40 {
        now += 16_000_000;
        s.tick(now, &[], &mut snap);
    }
    assert_eq!(s.toolbar_layout().player, before);
    assert!(s.take_save_request().is_none());
    assert!(!s.toolbar.player_open(), "a drag is not a click");
}

#[test]
fn a_ctrl_dragged_pill_sticks_to_the_middle_with_the_snap() {
    use slam_ui::toolbar::ToolbarPlayer;
    let mut s = state_with_player(ToolbarPlayer::Pill);
    s.settings.general.toolbar_grid_snap = true;
    s.settings.general.toolbar_grid_size = 16.0;
    let mut snap = ShellSnapshot::default();
    s.tick(LATER, &[], &mut snap);
    let layout = s.toolbar_layout();
    let [x, y] = layout.pill_parts().text.centre();
    // Let go 20 units (about a step and a bit) off the middle: it magnets back.
    s.tick(
        LATER + 1,
        &[
            key(KEY_LEFT_CTRL),
            at(x, y),
            button(MouseButton::Left, true),
            at(x + 20.0 * layout.scale, y),
            button(MouseButton::Left, false),
        ],
        &mut snap,
    );
    let saved = s.take_save_request().expect("saved");
    let slot = &saved.general.toolbar_layout["player"];
    assert_eq!(slot.anchor, "centre");
    assert!(slot.offset.abs() < 1e-6, "{slot:?}");
}

#[test]
fn the_player_scale_and_off_follow_the_settings() {
    use slam_ui::toolbar::ToolbarPlayer;
    let mut s = state_with_player(ToolbarPlayer::Pill);
    let mut snap = ShellSnapshot::default();
    s.tick(LATER, &[], &mut snap);
    let normal = s.toolbar_layout().player;
    s.settings.general.toolbar_player_scale = 1.5;
    let mut now = LATER;
    // The size eases to the setting.
    now += 16_000_000;
    s.tick(now, &[], &mut snap);
    let started = s.toolbar_layout().player.width;
    for _ in 0..40 {
        now += 16_000_000;
        s.tick(now, &[], &mut snap);
    }
    let grown = s.toolbar_layout().player;
    assert!(grown.width > normal.width, "{grown:?} vs {normal:?}");
    assert!(
        started < grown.width,
        "it eased: {started} < {}",
        grown.width
    );
    // Open popup, then off: the popup goes.
    s.toolbar.show_player(now);
    s.settings.general.toolbar_player = ToolbarPlayer::Off;
    s.tick(now + 1, &[], &mut snap);
    assert!(!s.toolbar.player_open());
}

#[test]
fn the_cards_and_menus_actions_become_the_pickers_commands() {
    use super::super::next_track::{NextTrack, PlayerCommand};
    use crate::playlists::Playlists;
    use slam_ui::toolbar::{PlayerAction, TrackRef};
    let (mut s, _snap, _producer) = super::super::tests::in_song_select();
    let mut next = NextTrack::new(Playlists::in_memory(Vec::new()));
    let mut rng = 3;
    next.sync(
        s.files(),
        false,
        slam_ui::toolbar::Repeat::Off,
        None,
        &mut rng,
    );
    let files = Arc::new(s.files().to_vec());
    next.apply(
        PlayerCommand::QueueAdd {
            set: 1,
            difficulty: 0,
        },
        &files,
        &mut rng,
        None,
    );
    s.next_track = next;
    s.menu_track = Some((0, 1));
    let selected = s.song_select().selected().expect("a selection");
    let player = |s: &mut ShellState, action| {
        s.toolbar_event(ToolbarEvent::Player(action), 2 * LATER);
        s.take_player_commands()
    };
    let add = |index, set, difficulty| PlayerCommand::PlaylistAddMap {
        index,
        set,
        difficulty,
    };
    // The queue row, the playing track and the selected map each name their own.
    for (track, (set, difficulty)) in [
        (TrackRef::Queue(0), (1, 0)),
        (TrackRef::Playing, (0, 1)),
        (TrackRef::Selected, selected),
    ] {
        assert_eq!(
            player(
                &mut s,
                PlayerAction::PlaylistAddTrack { playlist: 2, track }
            ),
            vec![add(2, set, difficulty)],
            "{track:?}"
        );
    }
    // A queue row that is gone adds nothing.
    assert!(
        player(
            &mut s,
            PlayerAction::PlaylistAddTrack {
                playlist: 0,
                track: TrackRef::Queue(9)
            }
        )
        .is_empty()
    );
    // "New playlist" starts with the track, named by the application.
    assert_eq!(
        player(&mut s, PlayerAction::PlaylistCreateWith(TrackRef::Playing)),
        vec![PlayerCommand::PlaylistCreateWith {
            name: "Playlist 1".to_owned(),
            set: 0,
            difficulty: 1
        }]
    );
    assert_eq!(
        player(
            &mut s,
            PlayerAction::PlaylistRemoveTrack {
                playlist: 1,
                index: 4
            }
        ),
        vec![PlayerCommand::PlaylistRemoveMap { index: 1, map: 4 }]
    );
    assert_eq!(
        player(
            &mut s,
            PlayerAction::PlaylistMoveTrack {
                playlist: 1,
                from: 4,
                to: 0
            }
        ),
        vec![PlayerCommand::PlaylistMove {
            index: 1,
            from: 4,
            to: 0
        }]
    );
}

#[test]
fn the_model_marks_playlists_that_have_a_track_and_carries_the_open_cards_tracks() {
    use super::super::next_track::NextTrack;
    use crate::playlists::{MapRef, Playlist, Playlists};
    use slam_ui::toolbar::PlayerAction;
    let (mut s, mut snap, _producer) = super::super::tests::in_song_select();
    let selected = s.song_select().selected().expect("a selection");
    let file = |set: usize, difficulty: usize| s.files()[set][difficulty].path.clone();
    let map = |set, difficulty| MapRef::new(&file(set, difficulty), None);
    let playlist = |name: &str, maps: Vec<MapRef>| Playlist {
        name: name.to_owned(),
        maps,
    };
    // "One" has the second difficulty of set 0, "Two" has a map that is not in the library
    // and then the same one; "Three" has nothing.
    let lists = vec![
        playlist("One", vec![map(0, 1)]),
        playlist(
            "Two",
            vec![
                MapRef {
                    md5: None,
                    path: "gone/map.osu".into(),
                },
                map(0, 1),
            ],
        ),
        playlist("Three", vec![map(selected.0, selected.1)]),
    ];
    s.next_track = NextTrack::new(Playlists::in_memory(lists));
    s.menu_track = Some((0, 1));
    s.update_player(2 * LATER);
    let model = Arc::clone(&s.now_text.model);
    assert!(model.playing);
    // (0, 1) is the selection's own map or not: the marks are by map.
    let want = if selected == (0, 1) { 0b111 } else { 0b011 };
    assert_eq!(model.playing_in, want);
    assert_eq!(model.selected_in, 0, "only while the menu for it is open");
    assert!(model.open.is_none());
    // The queue's rows carry the marks too.
    let files = Arc::new(s.files().to_vec());
    let mut rng = 1;
    s.next_track.apply(
        super::super::next_track::PlayerCommand::QueueAdd {
            set: 0,
            difficulty: 1,
        },
        &files,
        &mut rng,
        None,
    );
    s.update_player(3 * LATER);
    assert_eq!(s.now_text.model.queue[0].in_playlists, want);
    // Open the queue and the card of "Two" through the toolbar, as a click would.
    open_player(&mut s, &mut snap, 4 * LATER);
    click_player_button(&mut s, &mut snap, 5 * LATER, 5);
    let layout = s.toolbar_input_layout();
    let press = |s: &mut ShellState, rect: slam_ui::menu::Rect| {
        let [x, y] = rect.centre();
        s.toolbar.pointer(x, y, &layout);
        s.toolbar.press(x, y, &layout);
        s.toolbar.release(&layout);
    };
    s.player_tick(6 * LATER);
    let shape = |s: &ShellState| s.toolbar.frame(true, 0).player.unwrap().panel.shape();
    let geom = layout.panel_geom_for(&shape(&s), &s.now_text.model);
    press(
        &mut s,
        geom.tabs[slam_ui::toolbar::PanelTab::Playlists.index()],
    );
    let geom = layout.panel_geom_for(&shape(&s), &s.now_text.model);
    let row = geom.row_in(&geom.sizes(&s.now_text.model), 1, 0.0);
    press(&mut s, geom.playlist_row(row, false).collage);
    assert_eq!(s.toolbar.opened_playlist(), Some(1));
    s.update_player(7 * LATER);
    let model = Arc::clone(&s.now_text.model);
    let open = model.open.as_ref().expect("the open card's tracks");
    assert_eq!(open.index, 1);
    assert_eq!(open.tracks.len(), 2);
    assert_eq!(open.tracks[0].set, u32::MAX, "not in the library");
    assert_eq!(&*open.tracks[0].title, "map.osu");
    assert_eq!(open.tracks[1].set, 0);
    assert_eq!(open.tracks[1].in_playlists, want);
    assert!(model.generation > 0);
    // Unchanged: not built again.
    s.update_player(8 * LATER);
    assert!(Arc::ptr_eq(&model, &s.now_text.model));
    // The menu for the selected map marks what has it.
    let [x, y] = layout.header_add().centre();
    s.toolbar.pointer(x, y, &layout);
    s.toolbar_event(ToolbarEvent::Player(PlayerAction::PanelClick), 9 * LATER);
    s.toolbar.press(x, y, &layout);
    s.toolbar.release(&layout);
    assert_eq!(
        s.toolbar.menu_track(),
        Some(slam_ui::toolbar::TrackRef::Selected)
    );
    s.update_player(10 * LATER);
    assert_eq!(
        s.now_text.model.selected_in,
        0b100 | (u64::from(selected == (0, 1)) * 0b011)
    );
}

fn positions_differ(
    a: &slam_ui::toolbar::ToolbarLayout,
    b: &slam_ui::toolbar::ToolbarLayout,
) -> bool {
    use slam_ui::toolbar::{ITEM_COUNT, item_at};
    (0..ITEM_COUNT).any(|i| {
        let item = item_at(i);
        match (a.item(item), b.item(item)) {
            (Some(a), Some(b)) => (a.x - b.x).abs() > 0.5,
            _ => false,
        }
    })
}

#[test]
fn the_neighbours_part_while_an_item_is_held_and_ease_back_on_cancel() {
    let mut s = state(&[VOLUME]);
    let mut snap = ShellSnapshot::default();
    s.tick(LATER, &[], &mut snap);
    let base = s.toolbar_layout();
    let [x, y] = base.settings.centre();
    let target = base.home.centre()[0];
    let mut now = LATER + 1;
    s.tick(
        now,
        &[
            key(KEY_LEFT_CTRL),
            at(x, y),
            button(MouseButton::Left, true),
            at(target, y),
        ],
        &mut snap,
    );
    // The provisional layout is resolved, nothing is saved yet.
    assert!(s.toolbar_parting.is_some());
    assert!(s.take_save_request().is_none());
    assert!(positions_differ(
        &s.toolbar_target_layout(),
        &s.toolbar_base_layout()
    ));
    // The neighbours ease towards it: a little later they are on their way, then there.
    now += 30_000_000;
    s.tick(now, &[], &mut snap);
    let way = s.toolbar_layout();
    let goal = s.toolbar_target_layout();
    assert!(positions_differ(&way, &goal), "still on the way");
    assert!(positions_differ(&way, &base), "already moving");
    // The held item follows the pointer in the frame.
    let (item, _start, pointer) = snap.toolbar.drag.expect("a drag frame");
    assert_eq!(item, Target::Settings);
    assert!((pointer[0] - base.settings.x - (target - x)).abs() < 1.0);
    // Cancelled: they ease back, nothing saved.
    s.tick(now + 1, &[key(KEY_ESCAPE)], &mut snap);
    assert!(s.toolbar_parting.is_none());
    for _ in 0..40 {
        now += 16_000_000;
        s.tick(now, &[], &mut snap);
    }
    assert!(!positions_differ(&s.toolbar_layout(), &base));
    assert!(s.take_save_request().is_none());
}

#[test]
fn the_parting_is_resolved_again_only_when_the_held_item_moves() {
    let mut s = state(&[VOLUME]);
    let mut snap = ShellSnapshot::default();
    s.tick(LATER, &[], &mut snap);
    let base = s.toolbar_layout();
    let [x, y] = base.settings.centre();
    s.tick(
        LATER + 1,
        &[
            key(KEY_LEFT_CTRL),
            at(x, y),
            button(MouseButton::Left, true),
            at(base.home.centre()[0], y),
        ],
        &mut snap,
    );
    let drag = s.toolbar_drag.expect("held");
    assert!(drag.parted.is_some());
    // A move of the pointer up or down leaves the held edge: no new resolution.
    let parting = s.toolbar_parting;
    s.tick(LATER + 2, &[at(base.home.centre()[0], y + 3.0)], &mut snap);
    assert_eq!(s.toolbar_parting, parting);
}

#[test]
fn letting_go_commits_the_parting_the_neighbours_showed() {
    let mut s = state(&[VOLUME]);
    s.settings.general.toolbar_grid_snap = false;
    let mut snap = ShellSnapshot::default();
    s.tick(LATER, &[], &mut snap);
    let base = s.toolbar_layout();
    let [x, y] = base.settings.centre();
    let target = base.home.centre()[0];
    s.tick(
        LATER + 1,
        &[
            key(KEY_LEFT_CTRL),
            at(x, y),
            button(MouseButton::Left, true),
            at(target, y),
        ],
        &mut snap,
    );
    let parted = s.toolbar_target_layout();
    s.tick(LATER + 2, &[button(MouseButton::Left, false)], &mut snap);
    assert!(s.toolbar_parting.is_none());
    s.take_save_request().expect("saved on release");
    let end = s.toolbar_target_layout();
    for item in [Target::Settings, Target::Home, Target::Clock] {
        let (a, b) = (parted.item(item).unwrap(), end.item(item).unwrap());
        assert!((a.x - b.x).abs() < 0.5, "{item:?}: {a:?} {b:?}");
    }
}

#[test]
fn an_item_thrown_off_the_bar_lets_the_neighbours_come_back() {
    let mut s = state(&[VOLUME, MUSIC]);
    let mut snap = ShellSnapshot::default();
    s.tick(LATER, &[], &mut snap);
    let base = s.toolbar_layout();
    let [x, y] = base.pins()[0].centre();
    s.tick(
        LATER + 1,
        &[
            key(KEY_LEFT_CTRL),
            at(x, y),
            button(MouseButton::Left, true),
            at(base.home.centre()[0], y),
        ],
        &mut snap,
    );
    assert!(s.toolbar_parting.is_some());
    s.tick(
        LATER + 2,
        &[at(base.home.centre()[0], y + 200.0)],
        &mut snap,
    );
    assert!(s.toolbar_parting.is_none());
}

#[test]
fn the_miniature_places_an_item_freely_with_parting_and_snapping() {
    for snap_on in [false, true] {
        let mut s = state(&[VOLUME]);
        s.settings.general.toolbar_grid_snap = snap_on;
        s.settings.general.toolbar_grid_size = 16.0;
        let mut snap = ShellSnapshot::default();
        s.toolbar_event(ToolbarEvent::EditPins, LATER);
        // The panel is all the way in.
        let now = LATER + 2 * TRANSITION_NS;
        s.tick(now, &[], &mut snap);
        let editor = s.editor_layout(now).expect("editor revealed");
        let [x, y] = editor.bar.home.centre();
        // A free spot: letting go there moves nobody else.
        let want = (1..9)
            .map(|k| editor.bar.bar.x + k as f32 * 0.1 * editor.bar.bar.width)
            .find(|&at| {
                (at - editor.bar.home.x).abs() > 20.0
                    && editor
                        .drop_positions(Target::Home, at, s.toolbar_grid())
                        .is_some_and(|positions| positions.iter().count() == 1)
            })
            .expect("a free spot on the miniature");
        let dx = want - editor.bar.home.x;
        s.tick(
            now + 1,
            &[at(x, y), button(MouseButton::Left, true), at(x + dx, y)],
            &mut snap,
        );
        assert!(s.toolbar_drag.is_some_and(|drag| drag.moved));
        // Live: the toolbar's positions are provisional, the settings untouched.
        assert!(s.toolbar_parting.is_some(), "snap {snap_on}");
        assert!(s.live_settings().general.toolbar_layout.is_empty());
        assert!(snap.toolbar.editor_drag.is_some());
        s.tick(now + 2, &[button(MouseButton::Left, false)], &mut snap);
        let slot = s.live_settings().general.toolbar_layout["home"].clone();
        let factor = editor.factor();
        let scale = editor.bar.scale;
        if snap_on {
            // The miniature keeps hundredths of its own units.
            let off = slot.offset - (slot.offset / 16.0).round() * 16.0;
            assert!(off.abs() <= f64::from(0.005 / factor) + 1e-3, "{slot:?}");
        } else {
            // The anchor and the offset put the item back where it was let go.
            let units = slot.offset as f32 * factor * scale;
            let at = match slot.anchor.as_str() {
                "left" => editor.bar.bar.x + units,
                "centre" => {
                    editor.bar.bar.x + editor.bar.bar.width / 2.0 + units
                        - editor.bar.home.width / 2.0
                }
                _ => editor.bar.bar.x + editor.bar.bar.width + units - editor.bar.home.width,
            };
            // (A neighbour in the way may have pushed it a little aside.)
            let end = s.editor_layout(now + 3).unwrap().bar.home.x;
            assert!((at - end).abs() < 1.5, "{slot:?} {at} vs {end}");
            assert!((end - want).abs() < 40.0, "{end} vs {want}");
        }
        assert!(s.toolbar_parting.is_none());
        assert!(s.settings_open());
    }
}

#[test]
fn the_miniature_pill_sticks_to_the_middle_and_a_throw_keeps_its_meaning() {
    use slam_ui::toolbar::ToolbarPlayer;
    let mut s = state_with_player(ToolbarPlayer::Pill);
    s.settings.general.toolbar_grid_snap = true;
    s.settings.general.toolbar_grid_size = 16.0;
    let mut snap = ShellSnapshot::default();
    s.toolbar_event(ToolbarEvent::EditPins, LATER);
    let now = LATER + TRANSITION_NS;
    s.tick(now, &[], &mut snap);
    let editor = s.editor_layout(now).expect("editor revealed");
    let rect = editor.bar.item(Target::Player).expect("the pill");
    let [x, y] = rect.centre();
    s.tick(
        now + 1,
        &[
            at(x, y),
            button(MouseButton::Left, true),
            at(x + 12.0 * editor.bar.scale * editor.factor(), y),
            button(MouseButton::Left, false),
        ],
        &mut snap,
    );
    let slot = s
        .live_settings()
        .general
        .toolbar_layout
        .get("player")
        .cloned();
    // It is within two steps of the middle: it stays or sticks there.
    assert!(
        slot.as_ref()
            .is_none_or(|slot| slot.anchor == "centre" && slot.offset.abs() < 1e-6)
    );
    // Thrown out of the miniature, it turns the player off, as on the bar.
    let now = now + 10;
    let editor = s.editor_layout(now).unwrap();
    let [x, y] = editor.bar.item(Target::Player).unwrap().centre();
    s.tick(
        now,
        &[
            at(x, y),
            button(MouseButton::Left, true),
            at(1050.0, y),
            button(MouseButton::Left, false),
        ],
        &mut snap,
    );
    assert_eq!(s.live_settings().general.toolbar_player, ToolbarPlayer::Off);
    assert!(s.toolbar_parting.is_none());
}

#[test]
fn a_language_switch_on_the_shared_localizer_rebuilds_the_playlist_counts() {
    use super::super::next_track::NextTrack;
    use crate::playlists::{MapRef, Playlist, Playlists};
    let (mut s, _snap, _producer) = super::super::tests::in_song_select();
    let localizer = Arc::new(Localizer::builtin().unwrap());
    s.set_localizer(Arc::clone(&localizer));
    let mut next = NextTrack::new(Playlists::in_memory(vec![Playlist {
        name: "P".into(),
        maps: vec![MapRef {
            md5: None,
            path: "x/1.osu".into(),
        }],
    }]));
    let mut rng = 5;
    next.sync(
        s.files(),
        false,
        slam_ui::toolbar::Repeat::Off,
        None,
        &mut rng,
    );
    s.set_player_model(&next);
    let before = Arc::clone(&s.now_text.model.playlists[0].detail);
    localizer.set_language("ru").unwrap();
    s.set_player_model(&next);
    assert_ne!(before, s.now_text.model.playlists[0].detail);
}

#[test]
fn the_song_rows_never_fill_the_players_thumbnail_slots() {
    use crate::thumbnails::{MARGIN, ROWS_END, WANTED};
    // A list long enough to have rows for every slot.
    let wanted = super::super::song_rows_wanted(MARGIN, Some);
    assert!(wanted[..ROWS_END].iter().all(Option::is_some));
    assert!(wanted[ROWS_END..WANTED].iter().all(Option::is_none));
}
