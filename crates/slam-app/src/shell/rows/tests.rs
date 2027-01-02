use super::skin_actions_enabled;

#[test]
fn the_built_in_skin_can_only_be_exported() {
    assert_eq!(skin_actions_enabled(0), [false, true, false]);
    assert_eq!(skin_actions_enabled(3), [true, true, true]);
}

#[test]
fn the_skin_actions_row_follows_the_skin_row_and_refresh_enables_it() {
    let at = |row: Row| Row::ALL.iter().position(|r| *r == row).unwrap();
    assert_eq!(at(Row::SkinActions), at(Row::Skin) + 1);
    let (mut rows, mut s) = with_skins(&["Alpha", "beta"], None);
    let specs = rows.specs(&s);
    let mut screen = SettingsScreen::new(&specs, SECTIONS);
    rows.refresh(&mut screen, &s);
    let enabled = |screen: &SettingsScreen| match screen.widget(at(Row::SkinActions)) {
        Some(RowWidget::SkinActions(a)) => a.buttons.map(|b| b.is_enabled()),
        _ => panic!("no skin actions"),
    };
    assert_eq!(enabled(&screen), [false, true, false]);
    s.skin.name = Some("Alpha".to_owned());
    rows.refresh(&mut screen, &s);
    assert_eq!(enabled(&screen), [true, true, true]);
    let _ = &mut rows;
}
use super::*;

/// A segmented choice as the dropdown it is in all but looks, to compare kinds.
fn choice_kind(kind: RowKind) -> RowKind {
    match kind {
        RowKind::Segmented { options, selected } => RowKind::Dropdown { options, selected },
        kind => kind,
    }
}

fn rows() -> (Rows, Settings) {
    let settings = Settings::default();
    (Rows::new(&settings), settings)
}

fn index(row: Row) -> usize {
    Row::ALL.iter().position(|r| *r == row).unwrap()
}

#[test]
fn row_names_are_unique_and_round_trip() {
    let mut seen = std::collections::HashSet::new();
    for row in Row::ALL {
        let name = row.name();
        assert!(!name.is_empty() && !name.starts_with("settings-"), "{name}");
        assert!(seen.insert(name), "{name} names two rows");
        assert_eq!(Row::from_name(name), Some(row));
    }
    assert_eq!(Row::from_name("no-such-row"), None);
    assert_eq!(Row::from_name(""), None);
}

#[test]
fn pinnable_rows_have_a_popup_widget_and_the_others_do_not() {
    let (rows, settings) = rows();
    assert!(Row::MenuCursor.pinnable());
    assert!(Row::MasterVolume.pinnable());
    for row in [
        Row::ResetKeys,
        Row::NotFullscreenNote,
        Row::BufferLatency,
        Row::SkinActions,
        Row::UiStyle,
    ] {
        assert!(!row.pinnable(), "{row:?}");
        assert!(rows.pin_widget(row, &settings).is_none());
    }
    for row in [
        Row::Skin,
        Row::Device,
        Row::Display,
        Row::Sensitivity,
        Row::DrawHz,
        Row::ConfigureTablet,
        Row::LeftKey1,
        Row::Language,
    ] {
        assert!(row.pinnable(), "{row:?}");
        assert!(rows.pin_widget(row, &settings).is_some());
    }
    assert_eq!(
        rows.pin_widget(Row::Language, &settings),
        Some(RowWidget::Nav)
    );
    assert_eq!(
        rows.pin_widget(Row::KeyBindings, &settings),
        Some(RowWidget::Nav)
    );
    assert!(matches!(
        rows.pin_widget(Row::MenuCursor, &settings),
        Some(RowWidget::Dropdown(_) | RowWidget::Segmented(_))
    ));
    assert!(matches!(
        rows.pin_widget(Row::MasterVolume, &settings),
        Some(RowWidget::Slider(_))
    ));
    assert!(matches!(
        rows.pin_widget(Row::MenuMusic, &settings),
        Some(RowWidget::Toggle(_))
    ));
}

#[test]
fn a_popup_value_applies_like_the_panels() {
    let (rows, mut settings) = rows();
    let row = index(Row::MenuMusic);
    rows.apply(&mut settings, row, RowValue::Toggle(false));
    assert!(!settings.audio.menu_music);
    let row = index(Row::MenuCursor);
    rows.apply(&mut settings, row, RowValue::Choice(0));
    assert_eq!(settings.general.menu_cursor, CursorStyle::ALL[0]);
}

fn sizes(fullscreen: &[[u16; 2]], windowed: &[[u16; 2]]) -> crate::displays::SizeLists {
    crate::displays::SizeLists {
        fullscreen: std::iter::once(None)
            .chain(fullscreen.iter().copied().map(Some))
            .collect(),
        windowed: windowed.to_vec(),
        custom_windowed: false,
        bounds: [0, 0, 1920, 1080],
        usable: [0, 0, 1920, 1080],
        refresh_mhz: 144_000,
    }
}

/// Rows over two displays, the second the primary one.
fn with_displays() -> (Rows, Settings) {
    let (mut rows, settings) = rows();
    let mut lists = Box::new(DisplayLists {
        displays: vec![
            sizes(&[[1920, 1080], [1280, 720]], &[[1920, 1080], [1366, 768]]),
            sizes(&[[2560, 1440]], &[[1366, 768]]),
        ],
        primary: 1,
        generation: 1,
        ..DisplayLists::default()
    });
    rows.swap_displays(&mut lists);
    assert!(lists.displays.is_empty(), "the old, empty lists come back");
    (rows, settings)
}

fn opened(rows: &Rows, settings: &Settings) -> SettingsScreen {
    let mut screen = SettingsScreen::new(&rows.specs(settings), SECTIONS);
    rows.refresh(&mut screen, settings);
    screen
}

fn dropdown(screen: &SettingsScreen, row: Row) -> (usize, usize) {
    match screen.widget(index(row)) {
        Some(RowWidget::Dropdown(d)) => (d.count(), d.selected()),
        Some(RowWidget::Segmented(d)) => (d.count(), d.selected()),
        other => panic!("{row:?} is {other:?}"),
    }
}

#[test]
fn the_screen_mode_row_sets_the_mode_and_warns_outside_fullscreen() {
    let (rows, mut s) = rows();
    assert_eq!(Row::ScreenMode.section(), section::LAYOUT);
    for (i, mode) in WindowMode::ALL.iter().enumerate() {
        rows.apply(&mut s, index(Row::ScreenMode), RowValue::Choice(i));
        assert_eq!(s.window.mode, *mode);
        let screen = opened(&rows, &s);
        assert_eq!(dropdown(&screen, Row::ScreenMode), (3, i));
        assert_eq!(
            screen.is_hidden(index(Row::NotFullscreenNote)),
            *mode == WindowMode::Fullscreen
        );
        assert!(!screen.is_hidden(index(Row::ScreenMode)));
    }
    rows.apply(&mut s, index(Row::ScreenMode), RowValue::Choice(3));
    assert_eq!(s.window.mode, WindowMode::Fullscreen);
}

#[test]
fn the_windows_key_row_shows_on_windows_and_linux() {
    let (rows, s) = rows();
    let screen = opened(&rows, &s);
    assert_eq!(
        screen.is_hidden(index(Row::DisableWinKey)),
        !cfg!(any(windows, target_os = "linux"))
    );
    // Linux says what it blocks: every shortcut of the desktop.
    let label = Row::DisableWinKey.label_key();
    assert_eq!(
        label == "settings-gameplay-disable-shortcuts",
        !cfg!(windows),
        "{label}"
    );
}

#[test]
fn the_minimise_row_shows_in_fullscreen_only_and_sets_the_setting() {
    let (rows, mut s) = rows();
    for mode in WindowMode::ALL {
        s.window.mode = mode;
        let screen = opened(&rows, &s);
        assert_eq!(
            screen.is_hidden(index(Row::MinimiseOnFocusLoss)),
            mode != WindowMode::Fullscreen,
            "{mode:?}"
        );
    }
    assert!(s.window.minimise_on_focus_loss);
    rows.apply(
        &mut s,
        index(Row::MinimiseOnFocusLoss),
        RowValue::Toggle(false),
    );
    assert!(!s.window.minimise_on_focus_loss);
}

#[test]
fn a_picked_windowed_size_is_fitted_and_centred() {
    let (mut rows, mut s) = with_displays();
    rows.set_title_bar(30);
    s.window.display = 0;
    s.window.mode = WindowMode::Windowed;
    // 1920×1080 on a 1920×1080 display: cut below the title bar, at its bottom.
    rows.apply(&mut s, index(Row::WindowedSize), RowValue::Choice(0));
    assert_eq!(s.window.windowed_size, [1920, 1050]);
    assert_eq!(s.window.windowed_position, [0.0, 1.0]);
    // 1366×768 fits: centred.
    rows.apply(&mut s, index(Row::WindowedSize), RowValue::Choice(1));
    assert_eq!(s.window.windowed_size, [1366, 768]);
    assert_eq!(s.window.windowed_position, [0.5, 0.5]);
    // The size in force picked again keeps a place the player gave the window, as
    // lazer's handler only runs on a new size.
    s.window.windowed_position = [0.1, 0.2];
    rows.apply(&mut s, index(Row::WindowedSize), RowValue::Choice(1));
    assert_eq!(s.window.windowed_position, [0.1, 0.2]);
}

#[test]
fn the_grid_rows_follow_the_snap_and_the_reset_is_a_hold() {
    let (rows, mut s) = rows();
    assert!(s.general.toolbar_grid_snap);
    assert!(!opened(&rows, &s).is_hidden(index(Row::ToolbarGridSize)));
    rows.apply(&mut s, index(Row::ToolbarGridSnap), RowValue::Toggle(false));
    assert!(!s.general.toolbar_grid_snap);
    assert!(opened(&rows, &s).is_hidden(index(Row::ToolbarGridSize)));
    // The step is whole units within 4 to 64.
    for (value, want) in [(24.4, 24.0), (1.0, 4.0), (500.0, 64.0)] {
        rows.apply(&mut s, index(Row::ToolbarGridSize), RowValue::Slider(value));
        assert_eq!(s.general.toolbar_grid_size, want);
    }
    let specs = rows.specs(&s);
    assert_eq!(specs[index(Row::ToolbarResetLayout)].kind, RowKind::Hold);
    assert!(!Row::ToolbarResetLayout.pinnable());
    assert_eq!(
        Row::ToolbarGridSnap.group(),
        "settings-group-toolbar-layout"
    );
}

#[test]
fn display_and_resolution_rows_hide_until_the_first_list() {
    let (rows, s) = rows();
    let screen = opened(&rows, &s);
    for row in [Row::Display, Row::FullscreenSize, Row::WindowedSize] {
        assert!(screen.is_hidden(index(row)), "{row:?}");
    }
}

#[test]
fn resolution_rows_show_in_their_mode_as_in_lazer() {
    let (rows, mut s) = with_displays();
    s.window.display = 0;
    s.window.mode = WindowMode::Fullscreen;
    let shown = |s: &Settings| {
        let screen = opened(&rows, s);
        [Row::Display, Row::FullscreenSize, Row::WindowedSize]
            .map(|row| !screen.is_hidden(index(row)))
    };
    assert_eq!(shown(&s), [true, true, false]);
    s.window.mode = WindowMode::Windowed;
    assert_eq!(shown(&s), [true, false, true]);
    s.window.mode = WindowMode::Borderless;
    assert_eq!(shown(&s), [true, false, false]);
    // The second display lists one windowed size: nothing to choose.
    s.window.display = 1;
    s.window.mode = WindowMode::Windowed;
    assert_eq!(shown(&s), [true, false, false]);
    s.window.mode = WindowMode::Fullscreen;
    assert_eq!(shown(&s), [true, true, false]);
}

#[test]
fn the_player_size_row_follows_the_player_and_hides_when_it_is_off() {
    let (rows, mut s) = rows();
    // The size slider sits right after the player's view row, in steps of 5 %.
    assert_eq!(
        index(Row::ToolbarPlayerScale),
        index(Row::ToolbarPlayer) + 1
    );
    assert_eq!(
        rows.specs(&s)[index(Row::ToolbarPlayerScale)].kind,
        RowKind::Slider {
            min: 75.0,
            max: 150.0,
            step: 5.0,
            value: 100.0
        }
    );
    for player in [
        ToolbarPlayer::Pill,
        ToolbarPlayer::Button,
        ToolbarPlayer::Off,
    ] {
        s.general.toolbar_player = player;
        let screen = opened(&rows, &s);
        assert_eq!(
            screen.is_hidden(index(Row::ToolbarPlayerScale)),
            player == ToolbarPlayer::Off,
            "{player:?}"
        );
    }
    // The slider writes the multiplier, within its range.
    for (value, want) in [(120.0, 1.2), (60.0, 0.75), (500.0, 1.5)] {
        rows.apply(
            &mut s,
            index(Row::ToolbarPlayerScale),
            RowValue::Slider(value),
        );
        assert!(
            (s.general.toolbar_player_scale - want).abs() < 1e-9,
            "{value}"
        );
    }
    // The choice row lists the pill first and "off" last.
    rows.apply(&mut s, index(Row::ToolbarPlayer), RowValue::Choice(2));
    assert_eq!(s.general.toolbar_player, ToolbarPlayer::Off);
    rows.apply(&mut s, index(Row::ToolbarPlayer), RowValue::Choice(0));
    assert_eq!(s.general.toolbar_player, ToolbarPlayer::Pill);
}

#[test]
fn one_display_hides_the_display_row() {
    let (mut rows, s) = rows();
    let mut lists = Box::new(DisplayLists {
        displays: vec![sizes(&[[1920, 1080]], &[[1366, 768]])],
        primary: 0,
        generation: 1,
        ..DisplayLists::default()
    });
    rows.swap_displays(&mut lists);
    let screen = opened(&rows, &s);
    assert!(screen.is_hidden(index(Row::Display)));
    assert!(!screen.is_hidden(index(Row::FullscreenSize)));
}

#[test]
fn the_windows_own_size_does_not_count_to_show_the_windowed_row() {
    let (mut rows, mut s) = rows();
    let mut custom = sizes(&[[1920, 1080]], &[[1920, 1080], [1366, 768]]);
    custom.custom_windowed = true;
    let mut lists = Box::new(DisplayLists {
        displays: vec![custom],
        primary: 0,
        generation: 1,
        ..DisplayLists::default()
    });
    rows.swap_displays(&mut lists);
    s.window.mode = WindowMode::Windowed;
    let screen = opened(&rows, &s);
    assert!(screen.is_hidden(index(Row::WindowedSize)));
    assert_eq!(rows.display_generation(), 1);
}

#[test]
fn display_and_size_choices_follow_the_display_shown() {
    let (rows, mut s) = with_displays();
    // A display that is gone shows as the primary one and stays saved.
    s.window.display = 7;
    let screen = opened(&rows, &s);
    assert_eq!(dropdown(&screen, Row::Display), (2, 1));
    assert_eq!(dropdown(&screen, Row::FullscreenSize), (2, 0));
    rows.apply(&mut s, index(Row::FullscreenSize), RowValue::Choice(1));
    assert_eq!(s.window.fullscreen_size, Some([2560, 1440]));
    assert_eq!(s.window.display, 7);

    rows.apply(&mut s, index(Row::Display), RowValue::Choice(0));
    assert_eq!(s.window.display, 0);
    // 2560x1440 is not a mode of display 0: shown as the default, kept.
    assert_eq!(dropdown(&opened(&rows, &s), Row::FullscreenSize), (3, 0));
    assert_eq!(s.window.fullscreen_size, Some([2560, 1440]));
    rows.apply(&mut s, index(Row::FullscreenSize), RowValue::Choice(2));
    assert_eq!(s.window.fullscreen_size, Some([1280, 720]));
    rows.apply(&mut s, index(Row::FullscreenSize), RowValue::Choice(0));
    assert_eq!(s.window.fullscreen_size, None);
    rows.apply(&mut s, index(Row::WindowedSize), RowValue::Choice(1));
    assert_eq!(s.window.windowed_size, [1366, 768]);
    assert_eq!(dropdown(&opened(&rows, &s), Row::WindowedSize), (2, 1));
    // Out of range: nothing changes.
    rows.apply(&mut s, index(Row::Display), RowValue::Choice(2));
    rows.apply(&mut s, index(Row::WindowedSize), RowValue::Choice(9));
    assert_eq!((s.window.display, s.window.windowed_size), (0, [1366, 768]));
}

#[test]
fn the_screenshot_format_and_quality_rows_edit_the_settings() {
    let (rows, mut s) = rows();
    assert_eq!(Row::ScreenshotFormat.section(), section::KEYS);
    assert_eq!(Row::ScreenshotQuality.section(), section::KEYS);
    assert_eq!(s.general.screenshot_format, ScreenshotFormat::Jpeg);
    rows.apply(&mut s, index(Row::ScreenshotFormat), RowValue::Choice(1));
    assert_eq!(s.general.screenshot_format, ScreenshotFormat::Png);
    rows.apply(&mut s, index(Row::ScreenshotFormat), RowValue::Choice(9));
    assert_eq!(s.general.screenshot_format, ScreenshotFormat::Png);
    assert_eq!(s.general.screenshot_quality, 90);
    rows.apply(
        &mut s,
        index(Row::ScreenshotQuality),
        RowValue::Slider(55.4),
    );
    assert_eq!(s.general.screenshot_quality, 55);
    rows.apply(
        &mut s,
        index(Row::ScreenshotQuality),
        RowValue::Slider(500.0),
    );
    assert_eq!(s.general.screenshot_quality, 100);
    rows.apply(
        &mut s,
        index(Row::ScreenshotQuality),
        RowValue::Slider(-4.0),
    );
    assert_eq!(s.general.screenshot_quality, 1);
    assert_eq!(
        choice_kind(rows.specs(&s)[index(Row::ScreenshotQuality)].kind),
        RowKind::Slider {
            min: 1.0,
            max: 100.0,
            step: 1.0,
            value: 1.0
        }
    );
}

#[test]
fn refresh_updates_the_resolution_options_for_another_display() {
    let (rows, mut s) = with_displays();
    s.window.display = 0;
    let mut screen = opened(&rows, &s);
    assert_eq!(dropdown(&screen, Row::FullscreenSize), (3, 0));
    s.window.display = 1;
    rows.refresh(&mut screen, &s);
    assert_eq!(dropdown(&screen, Row::FullscreenSize), (2, 0));
}

#[test]
fn the_search_finds_rows_by_their_names_in_both_languages() {
    let localizer = Localizer::builtin().unwrap();
    let row = index(Row::Skin);
    let english_ui = Rows::search_texts(&localizer);
    assert!(english_ui[row].contains("skin"));
    assert!(english_ui[row].contains("\u{441}\u{43a}\u{438}\u{43d}"));
    localizer.set_language("ru").unwrap();
    let russian_ui = Rows::search_texts(&localizer);
    assert!(russian_ui[row].contains("skin"));
    assert!(russian_ui[row].contains("\u{441}\u{43a}\u{438}\u{43d}"));
}

#[test]
fn screen_mode_options_are_labelled() {
    let (rows, _) = rows();
    let localizer = Localizer::builtin().unwrap();
    let labels = rows.labels(&localizer);
    let mode = &labels.rows[index(Row::ScreenMode)];
    assert_eq!(mode.options, ["Windowed", "Borderless", "Fullscreen"]);
    assert!(
        labels.rows[index(Row::NotFullscreenNote)]
            .label
            .contains("latency")
    );
    assert_eq!(labels.rows[index(Row::FullscreenSize)].label, "Resolution");
    assert_eq!(labels.sections[section::LAYOUT], "Layout");
}

#[test]
fn specs_show_the_settings() {
    let mut settings = Settings::default();
    settings.audio.music_volume = 0.35;
    settings.timing.global_offset_ms = -12.0;
    settings.gameplay.mouse_buttons = false;
    let rows = Rows::new(&settings);
    let specs = rows.specs(&settings);
    assert_eq!(
        specs.len(),
        super::super::sounds_page::FIRST + super::super::sounds_page::COUNT
    );
    assert!(matches!(
        choice_kind(specs[index(Row::MusicVolume)].kind),
        RowKind::Slider { value, max, .. } if value == 35.0 && max == 100.0
    ));
    assert!(matches!(
        choice_kind(specs[index(Row::GlobalOffset)].kind),
        RowKind::Slider { value, min, max, .. } if value == -12.0 && min == -500.0 && max == 500.0
    ));
    assert_eq!(
        choice_kind(specs[index(Row::MouseButtons)].kind),
        RowKind::Toggle { value: false }
    );
    for (row, value) in [
        (Row::SnakingIn, false),
        (Row::SnakingOut, false),
        (Row::HitLighting, true),
        (Row::HitAnimations, true),
        (Row::ComboBursts, true),
        (Row::KeyOverlay, false),
        (Row::HudAnimations, true),
        (Row::RestartAnimation, true),
        (Row::Intro, true),
        (Row::IntroVoice, true),
        (Row::DiscordPresence, crate::discord::registered()),
        (Row::FileAssociations, false),
        (Row::Effects, true),
        (Row::AlwaysPlayFirstComboBreak, true),
        (Row::WarningArrows, true),
        (Row::SkipBreaks, false),
        (Row::Practice, true),
        (Row::Countdown, true),
        (Row::ServiceSounds, true),
        (Row::DisableWinKey, true),
        (Row::CursorTrail, true),
        (Row::CursorRipple, false),
        (Row::AutoCursorSize, false),
    ] {
        assert_eq!(
            choice_kind(specs[index(row)].kind),
            RowKind::Toggle { value },
            "{row:?}"
        );
    }
    assert_eq!(
        choice_kind(specs[index(Row::PositionalHitsoundsLevel)].kind),
        RowKind::Slider {
            min: 0.0,
            max: 100.0,
            step: 1.0,
            value: 20.0
        }
    );
    assert_eq!(
        Row::ALL[index(Row::HitsoundDelay) + 1],
        Row::PositionalHitsoundsLevel
    );
    assert_eq!(Row::PositionalHitsoundsLevel.section(), section::AUDIO);
    assert_eq!(
        choice_kind(specs[index(Row::CursorSize)].kind),
        RowKind::Slider {
            min: 0.1,
            max: 2.0,
            step: 0.01,
            value: 1.0
        }
    );
    assert!(
        specs
            .iter()
            .all(|s| s.section < SECTIONS || slam_ui::settings_screen::is_page_section(s.section))
    );
}

#[test]
fn only_the_video_driver_renderer_and_intro_rows_wait_for_a_restart() {
    for row in Row::ALL {
        let waits = matches!(
            row,
            Row::VideoDriver | Row::Renderer | Row::Intro | Row::IntroVoice
        );
        assert_eq!(row.restart_required(), waits, "{row:?}");
    }
    let (rows, s) = rows();
    assert!(rows.specs(&s)[index(Row::VideoDriver)].restart_required);
    assert!(rows.specs(&s)[index(Row::Renderer)].restart_required);
}

#[test]
fn the_video_driver_row_shows_on_linux_only() {
    let (rows, s) = rows();
    let screen = opened(&rows, &s);
    assert_eq!(
        screen.is_hidden(index(Row::VideoDriver)),
        !cfg!(target_os = "linux")
    );
    assert_eq!(Row::VideoDriver.section(), Row::ScreenMode.section());
}

#[test]
fn picking_a_video_driver_updates_the_settings_and_labels_the_options() {
    let (rows, mut s) = rows();
    assert_eq!(dropdown(&opened(&rows, &s), Row::VideoDriver), (3, 0));
    for (i, driver) in VideoDriver::ALL.iter().enumerate() {
        rows.apply(&mut s, index(Row::VideoDriver), RowValue::Choice(i));
        assert_eq!(s.window.video_driver, *driver);
        assert_eq!(dropdown(&opened(&rows, &s), Row::VideoDriver), (3, i));
    }
    let localizer = Localizer::builtin().unwrap();
    let labels = rows.labels(&localizer);
    let row = &labels.rows[index(Row::VideoDriver)];
    assert_eq!(row.label, "Video driver (Linux)");
    assert_eq!(row.options, ["Auto", "Wayland", "X11"]);
}

#[test]
fn the_renderer_row_shows_on_windows_only() {
    let (rows, s) = rows();
    let screen = opened(&rows, &s);
    assert_eq!(screen.is_hidden(index(Row::Renderer)), !cfg!(windows));
    assert_eq!(Row::Renderer.section(), Row::ScreenMode.section());
}

#[test]
fn picking_a_renderer_updates_the_settings_and_labels_the_options() {
    let (rows, mut s) = rows();
    // Direct3D 11 to begin with on Windows (ADR-0294).
    let first = usize::from(cfg!(windows));
    assert_eq!(dropdown(&opened(&rows, &s), Row::Renderer), (2, first));
    for (i, renderer) in RendererChoice::ALL.iter().enumerate() {
        rows.apply(&mut s, index(Row::Renderer), RowValue::Choice(i));
        assert_eq!(s.window.renderer, *renderer);
        assert_eq!(dropdown(&opened(&rows, &s), Row::Renderer), (2, i));
    }
    let localizer = Localizer::builtin().unwrap();
    let labels = rows.labels(&localizer);
    let row = &labels.rows[index(Row::Renderer)];
    assert_eq!(row.label, "Renderer (Windows)");
    assert_eq!(row.options, ["OpenGL", "Direct3D 11"]);
}

#[test]
fn the_device_choice_follows_a_new_list() {
    let mut s = Settings::default();
    s.audio.device = Some("hdmi".into());
    let mut rows = Rows::new(&s);
    assert_eq!(rows.device_choice(&s), (2, 1), "saved, not listed yet");
    rows.set_devices(
        vec![device("usb", "USB"), device("hdmi", "HDMI")],
        s.audio.device.as_deref(),
    );
    assert_eq!(rows.device_choice(&s), (3, 2));
    assert_eq!(dropdown(&opened(&rows, &s), Row::Device), (3, 2));
    s.audio.device = None;
    assert_eq!(rows.device_choice(&s), (3, 0));
}

fn device(id: &str, name: &str) -> DeviceInfo {
    DeviceInfo {
        id: id.to_owned(),
        name: name.to_owned(),
    }
}

#[test]
fn the_device_row_offers_the_default_then_the_listed_devices_and_sets_the_id() {
    let mut s = Settings::default();
    assert_eq!(Row::Device.section(), section::AUDIO);
    assert_eq!(Row::ALL[index(Row::Backend) + 1], Row::Device);
    let mut rows = Rows::new(&s);
    rows.set_devices(
        vec![device("alsa_output.usb", "USB DAC"), device("hdmi", "HDMI")],
        s.audio.device.as_deref(),
    );
    // No device in the file follows the system default.
    assert_eq!(dropdown(&opened(&rows, &s), Row::Device), (3, 0));
    let labels = rows.labels(&Localizer::builtin().unwrap());
    assert_eq!(
        labels.rows[index(Row::Device)].options,
        ["Default", "USB DAC", "HDMI"]
    );
    rows.apply(&mut s, index(Row::Device), RowValue::Choice(2));
    assert_eq!(s.audio.device.as_deref(), Some("hdmi"));
    assert_eq!(dropdown(&opened(&rows, &s), Row::Device), (3, 2));
    rows.apply(&mut s, index(Row::Device), RowValue::Choice(0));
    assert_eq!(s.audio.device, None);
}

#[test]
fn a_saved_device_the_backend_does_not_list_stays_offered_as_unavailable() {
    let mut s = Settings::default();
    s.audio.device = Some("unplugged".into());
    let mut rows = Rows::new(&s);
    rows.set_devices(vec![device("hdmi", "HDMI")], s.audio.device.as_deref());
    assert_eq!(dropdown(&opened(&rows, &s), Row::Device), (3, 2));
    let labels = rows.labels(&Localizer::builtin().unwrap());
    let options = &labels.rows[index(Row::Device)].options;
    assert_eq!(options[1], "HDMI");
    assert!(options[2].contains("unplugged"), "{options:?}");
    assert_ne!(options[2], "unplugged", "marked as unavailable");
    // Picking it again keeps it saved.
    let mut applied = s.clone();
    applied.audio.device = None;
    rows.apply(&mut applied, index(Row::Device), RowValue::Choice(2));
    assert_eq!(applied.audio.device.as_deref(), Some("unplugged"));
    // Listed under its id, it is not offered twice.
    let mut listed = Rows::new(&s);
    listed.set_devices(vec![device("unplugged", "Back")], s.audio.device.as_deref());
    assert_eq!(dropdown(&opened(&listed, &s), Row::Device), (2, 1));
}

#[test]
fn the_original_metadata_row_follows_the_language_and_toggles_the_setting() {
    let (rows, mut s) = rows();
    assert_eq!(Row::OriginalMetadata.section(), Row::Language.section());
    assert_eq!(Row::OriginalMetadata.group(), Row::Language.group());
    // Off by default, as lazer's "Prefer metadata in original language" (ADR-0315).
    assert!(!s.general.original_metadata);
    rows.apply(&mut s, index(Row::OriginalMetadata), RowValue::Toggle(true));
    assert!(s.general.original_metadata);
    assert_eq!(
        Row::OriginalMetadata.hint_key(),
        Some("settings-general-original-metadata-hint")
    );
}

#[test]
fn the_language_row_lists_languages_by_their_own_names_and_sets_the_tag() {
    let (rows, mut s) = rows();
    assert_eq!(Row::Language.section(), section::LAYOUT);
    assert_eq!(Row::ALL[index(Row::Language) + 1], Row::OriginalMetadata);
    assert_eq!(Row::ALL[index(Row::Language) + 2], Row::ScreenMode);
    // No language in the file is English.
    assert_eq!(dropdown(&opened(&rows, &s), Row::Language), (3, 0));
    let localizer = Localizer::builtin().unwrap();
    for (i, tag) in [(1, "ru"), (2, "zh-CN"), (0, "en")] {
        rows.apply(&mut s, index(Row::Language), RowValue::Choice(i));
        assert_eq!(s.general.language.as_deref(), Some(tag));
        assert_eq!(dropdown(&opened(&rows, &s), Row::Language), (3, i));
        localizer.set_language(tag).unwrap();
        let labels = rows.labels(&localizer);
        assert_eq!(
            labels.rows[index(Row::Language)].options,
            ["English", "Русский", "简体中文"]
        );
    }
    rows.apply(&mut s, index(Row::Language), RowValue::Choice(3));
    assert_eq!(s.general.language.as_deref(), Some("en"));
}

#[test]
fn the_interface_rows_edit_their_settings() {
    let (rows, mut s) = rows();
    let specs = rows.specs(&s);
    assert_eq!(Row::ColourScheme.section(), section::DESIGN);
    assert_eq!(Row::Design.section(), section::LAYOUT);
    assert!(Row::Design.pinnable());
    assert_eq!(
        choice_kind(specs[index(Row::Design)].kind),
        RowKind::NavTo {
            page: slam_ui::settings_screen::DESIGN_SECTION,
        }
    );
    assert_eq!(Row::MenuSounds.section(), section::SOUNDS);
    assert!(Row::Sounds.pinnable());
    assert!(!Row::MenuSoundsReset.pinnable());
    assert_eq!(
        choice_kind(specs[index(Row::MenuScale)].kind),
        RowKind::Slider {
            min: 75.0,
            max: 150.0,
            step: 5.0,
            value: 80.0
        }
    );
    assert_eq!(
        choice_kind(specs[index(Row::ColourScheme)].kind),
        RowKind::Dropdown {
            options: ColourScheme::ALL.len(),
            selected: 0
        }
    );
    rows.apply(&mut s, index(Row::ColourScheme), RowValue::Choice(5));
    assert_eq!(s.general.colour_scheme, ColourScheme::Mono);
    rows.apply(&mut s, index(Row::ColourScheme), RowValue::Choice(99));
    assert_eq!(s.general.colour_scheme, ColourScheme::Mono);
    assert_eq!(
        choice_kind(rows.specs(&s)[index(Row::VolumeOverlay)].kind),
        RowKind::Dropdown {
            options: 2,
            selected: 0
        }
    );
    rows.apply(&mut s, index(Row::VolumeOverlay), RowValue::Choice(1));
    assert_eq!(s.general.volume_overlay, OverlayStyle::Pill);
    rows.apply(&mut s, index(Row::VolumeOverlay), RowValue::Choice(9));
    assert_eq!(s.general.volume_overlay, OverlayStyle::Pill);
    rows.apply(&mut s, index(Row::MenuScale), RowValue::Slider(125.0));
    rows.apply(&mut s, index(Row::GameScale), RowValue::Slider(10.0));
    assert_eq!(s.general.menu_scale, 1.25);
    assert_eq!(s.general.game_scale, 0.75);
    rows.apply(&mut s, index(Row::BreakDisplay), RowValue::Choice(1));
    assert_eq!(s.gameplay.break_display, BreakDisplay::Slam);
    rows.apply(&mut s, index(Row::Rules), RowValue::Choice(1));
    assert_eq!(s.gameplay.rules, RulesProfile::Stable);
    assert_eq!(Row::Rules.section(), Row::Dim.section());
    rows.apply(&mut s, index(Row::PauseMenuStyle), RowValue::Choice(1));
    assert_eq!(s.gameplay.pause_menu_style, PauseMenuStyle::Stable);
    rows.apply(&mut s, index(Row::SkipButton), RowValue::Choice(1));
    assert_eq!(s.gameplay.skip_button, SkipButtonStyle::Lazer);
    assert_eq!(s.results.layout, "builtin:slam");
    rows.apply(&mut s, index(Row::ResultsLayout), RowValue::Choice(0));
    assert_eq!(s.results.layout, "builtin:stable");
    // The old setting's choice reads as "As in lazer" and stays while that is picked.
    s.results.layout = "builtin:from-style".into();
    rows.apply(&mut s, index(Row::ResultsLayout), RowValue::Choice(1));
    assert_eq!(s.results.layout, "builtin:from-style");
    rows.apply(&mut s, index(Row::ResultsLayout), RowValue::Choice(2));
    assert_eq!(s.results.layout, "builtin:slam");
    // The player's own layouts follow the built-ins (ADR-0301).
    assert_eq!(rows.results_layout_choice(&s), (3, 2));
    let mut rows = rows;
    rows.set_results_layouts(vec![("mine".into(), "Mine".into())]);
    assert_eq!(rows.results_layout_choice(&s), (4, 2));
    rows.apply(&mut s, index(Row::ResultsLayout), RowValue::Choice(3));
    assert_eq!(s.results.layout, "mine");
    assert_eq!(rows.results_layout_choice(&s), (4, 3));
    // Back to SLAM from an own one, which also reads as SLAM's.
    rows.apply(&mut s, index(Row::ResultsLayout), RowValue::Choice(2));
    assert_eq!(s.results.layout, "builtin:slam");
    // One that is gone shows as SLAM.
    s.results.layout = "gone".into();
    assert_eq!(rows.results_layout_choice(&s), (4, 2));
    rows.apply(&mut s, index(Row::ResultsLayouts), RowValue::Choice(0));
    s.results.layout = "builtin:slam".into();
    assert_eq!(s.general.results_toolbar, ResultsToolbar::Auto);
    rows.apply(&mut s, index(Row::ResultsToolbar), RowValue::Choice(2));
    assert_eq!(s.general.results_toolbar, ResultsToolbar::Hidden);
    assert_eq!(s.general.menu_style, MenuStyle::Slam);
    rows.apply(&mut s, index(Row::MenuStyle), RowValue::Choice(1));
    assert_eq!(s.general.menu_style, MenuStyle::Stable);
    rows.apply(&mut s, index(Row::PauseMenuScale), RowValue::Slider(150.0));
    assert_eq!(s.gameplay.pause_menu_scale, 1.5);
    assert_eq!(s.general.animations, Animations::Full);
    rows.apply(&mut s, index(Row::Animations), RowValue::Choice(2));
    assert_eq!(s.general.animations, Animations::Off);
    rows.apply(&mut s, index(Row::Animations), RowValue::Choice(9));
    assert_eq!(s.general.animations, Animations::Off);
    rows.apply(&mut s, index(Row::Animations), RowValue::Choice(1));
    assert_eq!(s.general.animations, Animations::Reduced);
    assert!(matches!(
        choice_kind(rows.specs(&s)[index(Row::AnimationSpeed)].kind),
        RowKind::Slider { value, min, max, step } if value == 100.0 && min == 50.0 && max == 200.0 && step == 5.0
    ));
    rows.apply(&mut s, index(Row::AnimationSpeed), RowValue::Slider(150.0));
    assert_eq!(s.general.animation_speed, 1.5);
    rows.apply(&mut s, index(Row::AnimationSpeed), RowValue::Slider(10.0));
    assert_eq!(s.general.animation_speed, 0.5);
    rows.apply(&mut s, index(Row::AnimationSpeed), RowValue::Slider(999.0));
    assert_eq!(s.general.animation_speed, 2.0);
    assert_eq!(Row::AnimationSpeed.section(), Row::Animations.section());
    assert_eq!(Row::ShowHotkeyHints.section(), Row::Animations.section());
    assert!(s.general.show_hotkey_hints);
    rows.apply(&mut s, index(Row::ShowHotkeyHints), RowValue::Toggle(false));
    assert!(!s.general.show_hotkey_hints);
    assert!(s.gameplay.player_loader);
    rows.apply(&mut s, index(Row::PlayerLoader), RowValue::Toggle(false));
    assert!(!s.gameplay.player_loader);
    assert_eq!(Row::PlayerLoader.section(), Row::Dim.section());
    assert_eq!(Row::Animations.section(), section::DESIGN);
    assert!(matches!(
        choice_kind(rows.specs(&s)[index(Row::Animations)].kind),
        RowKind::Dropdown { selected: 1, .. }
    ));
    rows.apply(&mut s, index(Row::MenuCursor), RowValue::Choice(2));
    assert_eq!(s.general.menu_cursor, CursorStyle::System);
    rows.apply(&mut s, index(Row::CursorStyle), RowValue::Choice(0));
    assert_eq!(s.gameplay.cursor_style, CursorStyle::Slam);
    rows.apply(&mut s, index(Row::CursorStyle), RowValue::Choice(7));
    assert_eq!(s.gameplay.cursor_style, CursorStyle::Slam);
    assert_eq!(
        choice_kind(rows.specs(&s)[index(Row::MenuCursor)].kind),
        RowKind::Dropdown {
            options: 3,
            selected: 2
        }
    );
    rows.apply(&mut s, index(Row::MenuBackground), RowValue::Choice(2));
    assert_eq!(s.general.menu_background, MenuBackground::None);
    rows.apply(&mut s, index(Row::MenuSounds), RowValue::Choice(1));
    assert_eq!(s.audio.menu_sounds, MenuSounds::Skin);
    let specs = rows.specs(&s);
    assert!(!specs[index(Row::MenuScale)].restart_required);
    assert!(matches!(
        choice_kind(specs[index(Row::MenuScale)].kind),
        RowKind::Slider { value, .. } if value == 125.0
    ));
}

#[test]
fn apply_maps_values_back_to_the_settings() {
    let (rows, mut s) = rows();
    rows.apply(&mut s, index(Row::MasterVolume), RowValue::Slider(30.0));
    rows.apply(&mut s, index(Row::Dim), RowValue::Slider(7.0));
    rows.apply(&mut s, index(Row::GlobalOffset), RowValue::Slider(-3.0));
    rows.apply(&mut s, index(Row::BeatmapSkins), RowValue::Toggle(false));
    rows.apply(
        &mut s,
        index(Row::BeatmapSkinOverProfile),
        RowValue::Toggle(true),
    );
    rows.apply(&mut s, index(Row::BeatmapColours), RowValue::Toggle(false));
    rows.apply(&mut s, index(Row::SnakingIn), RowValue::Toggle(true));
    rows.apply(&mut s, index(Row::SnakingOut), RowValue::Toggle(true));
    rows.apply(&mut s, index(Row::HitLighting), RowValue::Toggle(false));
    rows.apply(&mut s, index(Row::ComboBursts), RowValue::Toggle(false));
    rows.apply(&mut s, index(Row::KeyOverlay), RowValue::Toggle(true));
    rows.apply(&mut s, index(Row::KeyOverlayAnimation), RowValue::Choice(3));
    rows.apply(&mut s, index(Row::HudAnimations), RowValue::Toggle(false));
    rows.apply(
        &mut s,
        index(Row::RestartAnimation),
        RowValue::Toggle(false),
    );
    rows.apply(&mut s, index(Row::Intro), RowValue::Toggle(false));
    rows.apply(&mut s, index(Row::IntroVoice), RowValue::Toggle(false));
    rows.apply(&mut s, index(Row::CursorTrail), RowValue::Toggle(false));
    rows.apply(&mut s, index(Row::CursorRipple), RowValue::Toggle(true));
    rows.apply(
        &mut s,
        index(Row::BeatmapHitsounds),
        RowValue::Toggle(false),
    );
    rows.apply(
        &mut s,
        index(Row::AlwaysPlayFirstComboBreak),
        RowValue::Toggle(false),
    );
    rows.apply(&mut s, index(Row::DisableWinKey), RowValue::Toggle(false));
    rows.apply(
        &mut s,
        index(Row::CursorSize),
        RowValue::Slider(0.7000000000000001),
    );
    assert_eq!(s.gameplay.cursor_size, 0.7);
    rows.apply(&mut s, index(Row::CursorSize), RowValue::Slider(0.0));
    assert_eq!(s.gameplay.cursor_size, 0.1);
    rows.apply(
        &mut s,
        index(Row::PositionalHitsoundsLevel),
        RowValue::Slider(35.0),
    );
    assert_eq!(s.audio.positional_hitsounds_level, 0.35);
    rows.apply(
        &mut s,
        index(Row::PositionalHitsoundsLevel),
        RowValue::Slider(400.0),
    );
    assert_eq!(s.audio.positional_hitsounds_level, 1.0);
    rows.apply(&mut s, index(Row::AutoCursorSize), RowValue::Toggle(true));
    assert!(s.gameplay.auto_cursor_size);
    // Gamma (ADR-0246): to two decimals, within its range.
    rows.apply(
        &mut s,
        index(Row::Gamma),
        RowValue::Slider(1.2500000000000002),
    );
    assert_eq!(s.gameplay.gamma, 1.25);
    rows.apply(&mut s, index(Row::Gamma), RowValue::Slider(9.0));
    assert_eq!(s.gameplay.gamma, 2.0);
    rows.apply(&mut s, index(Row::Gamma), RowValue::Slider(0.1));
    assert_eq!(s.gameplay.gamma, 0.5);
    // The extended gamma lets it up to 10; switched off, it comes back to 2 (ADR-0249).
    assert!(!s.gameplay.extended_gamma, "off by default");
    rows.apply(&mut s, index(Row::ExtendedGamma), RowValue::Toggle(true));
    rows.apply(&mut s, index(Row::Gamma), RowValue::Slider(7.5));
    assert_eq!(s.gameplay.gamma, 7.5);
    rows.apply(&mut s, index(Row::Gamma), RowValue::Slider(40.0));
    assert_eq!(s.gameplay.gamma, 10.0);
    rows.apply(&mut s, index(Row::ExtendedGamma), RowValue::Toggle(false));
    assert_eq!(s.gameplay.gamma, 2.0);
    // 0.3 and 0.07 exactly as typed, not 0.30000000000000004.
    assert_eq!(s.audio.master_volume, 0.3);
    assert_eq!(s.gameplay.dim, 0.07);
    assert_eq!(s.timing.global_offset_ms, -3.0);
    assert!(!s.gameplay.beatmap_skins);
    assert!(s.gameplay.beatmap_skin_over_profile);
    assert!(!s.gameplay.beatmap_colours);
    assert!(s.gameplay.snaking_in);
    assert!(s.gameplay.snaking_out);
    assert!(!s.gameplay.hit_lighting);
    assert!(s.gameplay.key_overlay);
    assert_eq!(s.gameplay.key_overlay_animation, KeyOverlayAnimation::Lazer);
    assert!(!s.gameplay.hud_animations);
    assert!(!s.gameplay.restart_animation);
    assert!(!s.general.intro && !s.general.intro_voice);
    assert!(!s.gameplay.cursor_trail);
    assert!(s.gameplay.cursor_ripple);
    assert!(!s.gameplay.beatmap_hitsounds);
    assert!(!s.gameplay.always_play_first_combo_break);
    assert!(!s.gameplay.disable_win_key);
    rows.apply(&mut s, index(Row::ShowFps), RowValue::Toggle(true));
    assert!(s.frame.show_fps);
    // The rate sliders give hertz; 0 is unlimited.
    rows.apply(&mut s, index(Row::MenuDrawHz), RowValue::Slider(0.0));
    rows.apply(&mut s, index(Row::DrawHz), RowValue::Slider(60.0));
    assert_eq!(s.frame.menu_draw, DrawRate::Unlimited);
    assert_eq!(s.frame.draw, DrawRate::Hz(60.0));
    rows.apply(&mut s, index(Row::BufferFrames), RowValue::Choice(0));
    assert_eq!(s.audio.buffer_frames, 64);
    rows.apply(&mut s, index(Row::UpdateHz), RowValue::Slider(2000.0));
    assert_eq!(s.frame.update_hz, 2000.0);
    rows.apply(&mut s, index(Row::Backend), RowValue::Choice(0));
    assert_eq!(s.audio.backend, None);
}

#[test]
fn apply_ignores_wrong_kinds_and_out_of_range_indices() {
    let (rows, mut s) = rows();
    let before = s.clone();
    rows.apply(&mut s, index(Row::MasterVolume), RowValue::Toggle(true));
    rows.apply(&mut s, index(Row::DrawHz), RowValue::Choice(999));
    rows.apply(&mut s, index(Row::UpdateHz), RowValue::Choice(1));
    rows.apply(&mut s, 999, RowValue::Slider(1.0));
    assert_eq!(s, before);
}

#[test]
fn a_selection_round_trips_through_the_options() {
    let (rows, s) = rows();
    for row in [Row::Backend, Row::Device, Row::BufferFrames] {
        let RowKind::Dropdown { options, selected } = choice_kind(rows.specs(&s)[index(row)].kind)
        else {
            panic!("{row:?} is a dropdown");
        };
        let mut applied = Settings::default();
        // Another value first, so that applying the selected one is a change back.
        applied.audio.buffer_frames = 1;
        applied.audio.backend = Some("other".into());
        applied.audio.device = Some("other".into());
        rows.apply(&mut applied, index(row), RowValue::Choice(selected));
        assert!(selected < options);
        let again = choice_kind(rows.specs(&applied)[index(row)].kind);
        assert_eq!(again, RowKind::Dropdown { options, selected }, "{row:?}");
    }
}

#[test]
fn the_rate_rows_are_sliders_and_take_custom_values_validated() {
    let (rows, mut s) = rows();
    let kind = |rows: &Rows, s: &Settings, row| rows.specs(s)[index(row)].kind;
    let RowKind::Rate { scale, value } = kind(&rows, &s, Row::DrawHz) else {
        panic!("the draw rate is a rate slider");
    };
    assert!(scale.unlimited);
    assert_eq!(value, rate_value(s.frame.draw));
    let RowKind::Rate { scale, .. } = kind(&rows, &s, Row::UpdateHz) else {
        panic!("the update rate is a rate slider");
    };
    assert!(!scale.unlimited, "the update rate has no unlimited end");
    // A custom value is taken as it is and shown again.
    rows.apply(&mut s, index(Row::DrawHz), RowValue::Slider(750.0));
    rows.apply(&mut s, index(Row::UpdateHz), RowValue::Slider(1500.0));
    assert_eq!(s.frame.draw, DrawRate::Hz(750.0));
    assert_eq!(s.frame.update_hz, 1500.0);
    assert_eq!(
        kind(&rows, &s, Row::DrawHz),
        RowKind::Rate {
            scale: DRAW_SCALE,
            value: 750.0
        }
    );
    // Out of the limiter's range is refused; 0 is unlimited for a frame rate only.
    rows.apply(&mut s, index(Row::DrawHz), RowValue::Slider(9000.0));
    rows.apply(&mut s, index(Row::UpdateHz), RowValue::Slider(0.0));
    rows.apply(&mut s, index(Row::UpdateHz), RowValue::Slider(9000.0));
    assert_eq!(s.frame.draw, DrawRate::Hz(750.0));
    assert_eq!(s.frame.update_hz, 1500.0);
    rows.apply(&mut s, index(Row::MenuDrawHz), RowValue::Slider(0.0));
    assert_eq!(s.frame.menu_draw, DrawRate::Unlimited);
    assert_eq!(
        rows.default_value(index(Row::DrawHz)),
        Some(RowValue::Slider(rate_value(Settings::default().frame.draw)))
    );
}

#[test]
fn a_value_that_is_not_a_preset_is_offered_in_order() {
    let mut s = Settings::default();
    s.audio.buffer_frames = 300;
    s.frame.update_hz = 1500.0;
    s.frame.draw = DrawRate::Hz(100.0);
    s.audio.backend = Some("jack".into());
    let rows = Rows::new(&s);
    assert_eq!(rows.buffers, [64, 128, 256, 300, 512, 1024, 2048]);
    assert_eq!(rows.backends.last(), Some(&Some("jack".to_owned())));
    let specs = rows.specs(&s);
    assert!(matches!(
        choice_kind(specs[index(Row::BufferFrames)].kind),
        RowKind::Dropdown { selected: 3, .. }
    ));
}

fn with_skins(names: &[&str], saved: Option<&str>) -> (Rows, Settings) {
    let mut s = Settings::default();
    s.skin.name = saved.map(str::to_owned);
    let mut rows = Rows::new(&s);
    rows.skins = names.iter().map(|n| (*n).to_owned()).collect();
    (rows, s)
}

fn skin_selected(rows: &Rows, s: &Settings) -> (usize, usize) {
    match rows.specs(s)[index(Row::Skin)].kind {
        RowKind::Dropdown { options, selected } => (options, selected),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_layout_row_offers_the_builtins_then_own_layouts() {
    let (mut rows, mut s) = with_skins(&[], None);
    rows.set_layouts(vec![
        ("mine".into(), "Mine".into()),
        ("other".into(), "Other".into()),
    ]);
    assert_eq!(Row::HudLayout.section(), section::SKIN);
    assert_eq!(Row::HudLayouts.section(), section::SKIN);
    assert_eq!(
        choice_kind(rows.specs(&s)[index(Row::HudLayouts)].kind),
        RowKind::Button
    );
    // The default is the first built-in.
    assert_eq!(rows.layout_choice(&s), (4, 0));
    rows.apply(&mut s, index(Row::HudLayout), RowValue::Choice(1));
    assert_eq!(s.hud.layout, "builtin:skin");
    assert_eq!(rows.layout_choice(&s), (4, 1));
    rows.apply(&mut s, index(Row::HudLayout), RowValue::Choice(3));
    assert_eq!(s.hud.layout, "other");
    assert_eq!(rows.layout_choice(&s), (4, 3));
    // Out of range changes nothing.
    rows.apply(&mut s, index(Row::HudLayout), RowValue::Choice(9));
    assert_eq!(s.hud.layout, "other");
    // An id that is not listed shows as the stable layout and stays saved.
    s.hud.layout = "gone".into();
    assert_eq!(rows.layout_choice(&s), (4, 0));
    rows.apply(&mut s, index(Row::HudLayout), RowValue::Choice(1));
    assert_eq!(s.hud.layout, "builtin:skin");
}

#[test]
fn the_meter_size_belongs_to_the_stable_layout() {
    let (rows, mut s) = with_skins(&[], None);
    let row = index(Row::HudMeterScale);
    rows.apply(&mut s, row, RowValue::Slider(130.0));
    assert_eq!(s.hud.stable_meter_scale, 1.3);
    assert_eq!(s.hud.meter_scale(), 1.3);
    rows.apply(&mut s, row, RowValue::Slider(900.0));
    assert_eq!(s.hud.stable_meter_scale, 2.0);
    // Another layout places its meters itself, and the size waits for the stable one.
    s.hud.layout = "builtin:skin".into();
    assert_eq!(s.hud.meter_scale(), 1.0);
    s.hud.layout = "builtin:stable".into();
    assert_eq!(s.hud.meter_scale(), 2.0);
}

#[test]
fn the_profile_row_offers_none_and_the_profiles() {
    let (mut rows, mut s) = with_skins(&[], None);
    rows.set_profiles(vec!["Mine".into(), "Other".into()]);
    assert_eq!(Row::SkinProfile.section(), section::SKIN);
    assert_eq!(Row::SkinBuilder.section(), section::SKIN);
    assert_eq!(rows.profile_choice(&s), (3, 0));
    rows.apply(&mut s, index(Row::SkinProfile), RowValue::Choice(2));
    assert_eq!(s.skin.profile.as_deref(), Some("Other"));
    assert_eq!(rows.profile_choice(&s), (3, 2));
    rows.apply(&mut s, index(Row::SkinProfile), RowValue::Choice(9));
    assert_eq!(s.skin.profile.as_deref(), Some("Other"));
    rows.apply(&mut s, index(Row::SkinProfile), RowValue::Choice(0));
    assert_eq!(s.skin.profile, None);
    assert_eq!(
        choice_kind(rows.specs(&s)[index(Row::SkinBuilder)].kind),
        RowKind::Button
    );
    // A preset belongs to its skin: another skin drops it, the same one keeps it.
    let (rows, mut s) = with_skins(&["Alpha", "beta"], None);
    s.skin.profile = Some("Mine".into());
    rows.apply(&mut s, index(Row::Skin), RowValue::Choice(0));
    assert_eq!(s.skin.profile.as_deref(), Some("Mine"));
    rows.apply(&mut s, index(Row::Skin), RowValue::Choice(1));
    assert_eq!(s.skin.profile, None);
}

#[test]
fn the_skin_row_offers_the_default_and_the_folders() {
    let (rows, mut s) = with_skins(&["Alpha", "beta"], None);
    assert_eq!(skin_selected(&rows, &s), (3, 0));
    assert_eq!(Row::Skin.section(), section::SKIN);
    assert!(!Row::Skin.restart_required());
    rows.apply(&mut s, index(Row::Skin), RowValue::Choice(2));
    assert_eq!(s.skin.name.as_deref(), Some("beta"));
    assert_eq!(skin_selected(&rows, &s), (3, 2));
    rows.apply(&mut s, index(Row::Skin), RowValue::Choice(99));
    assert_eq!(s.skin.name.as_deref(), Some("beta"));
    rows.apply(&mut s, index(Row::Skin), RowValue::Choice(0));
    assert_eq!(s.skin.name, None);
    // Case matters: the folder name is matched as saved.
    s.skin.name = Some("ALPHA".into());
    assert_eq!(skin_selected(&rows, &s), (3, 0));
}

#[test]
fn a_missing_skin_shows_as_default_and_stays_saved() {
    let (rows, s) = with_skins(&["Alpha"], Some("Gone"));
    assert_eq!(skin_selected(&rows, &s), (2, 0));
    assert_eq!(s.skin.name.as_deref(), Some("Gone"));
    // No songs folder: only the default skin.
    let (rows, s) = with_skins(&[], Some("Gone"));
    assert_eq!(skin_selected(&rows, &s), (1, 0));
}

#[test]
fn the_skin_options_are_labelled() {
    let (rows, _) = with_skins(&["Alpha"], None);
    let localizer = Localizer::builtin().unwrap();
    localizer.set_language("en").unwrap();
    let labels = rows.labels(&localizer);
    assert_eq!(labels.rows[index(Row::Skin)].label, "Skin");
    assert_eq!(labels.rows[index(Row::Skin)].options, ["Default", "Alpha"]);
    localizer.set_language("ru").unwrap();
    let labels = rows.labels(&localizer);
    assert_eq!(labels.rows[index(Row::Skin)].label, "Скин");
    assert_eq!(labels.rows[index(Row::Skin)].options[0], "Стандартный");
}

#[test]
fn the_thumbnails_row_chooses_the_height_and_is_labelled_in_both_languages() {
    let (rows, mut s) = rows();
    let at = index(Row::SongSelectThumbnails);
    assert_eq!(at, index(Row::SongSelectDim) + 9);
    assert_eq!(s.song_select.thumbnails, Thumbnails::H128);
    assert_eq!(
        choice_kind(rows.specs(&s)[at].kind),
        RowKind::Dropdown {
            options: 4,
            selected: 2
        }
    );
    rows.apply(&mut s, at, RowValue::Choice(3));
    assert_eq!(s.song_select.thumbnails, Thumbnails::H256);
    rows.apply(&mut s, at, RowValue::Choice(0));
    assert_eq!(s.song_select.thumbnails, Thumbnails::Off);
    // Out of range changes nothing.
    rows.apply(&mut s, at, RowValue::Choice(9));
    assert_eq!(s.song_select.thumbnails, Thumbnails::Off);
    let localizer = Localizer::builtin().unwrap();
    localizer.set_language("en").unwrap();
    let labels = rows.labels(&localizer);
    assert_eq!(
        labels.rows[at].options,
        ["Off", "64 px", "128 px", "256 px"]
    );
    localizer.set_language("ru").unwrap();
    let labels = rows.labels(&localizer);
    assert_eq!(labels.rows[at].options[0], "Выкл.");
    assert!(!labels.rows[at].label.is_empty());
}

#[test]
fn the_thumbnail_style_row_follows_the_thumbnails_row_in_both_languages() {
    let (rows, mut s) = rows();
    let at = index(Row::SongSelectThumbnailStyle);
    assert_eq!(at, index(Row::SongSelectThumbnails) + 1);
    // The whole card's art is the default (ADR-0210); the cover on the left is the option.
    assert_eq!(s.song_select.thumbnail_style, ThumbnailStyle::Full);
    assert_eq!(
        choice_kind(rows.specs(&s)[at].kind),
        RowKind::Dropdown {
            options: 2,
            selected: 1
        }
    );
    rows.apply(&mut s, at, RowValue::Choice(0));
    assert_eq!(s.song_select.thumbnail_style, ThumbnailStyle::Left);
    rows.apply(&mut s, at, RowValue::Choice(7));
    assert_eq!(s.song_select.thumbnail_style, ThumbnailStyle::Left);
    let localizer = Localizer::builtin().unwrap();
    localizer.set_language("en").unwrap();
    assert_eq!(
        rows.labels(&localizer).rows[at].options,
        ["Small, left", "Full plate"]
    );
    localizer.set_language("ru").unwrap();
    let labels = rows.labels(&localizer);
    assert_eq!(labels.rows[at].options[1], "На всю плашку");
    assert!(!labels.rows[at].label.is_empty());
}

#[test]
fn the_mod_hotkeys_row_chooses_the_style_in_both_languages() {
    let (rows, mut s) = rows();
    let at = index(Row::SongSelectModHotkeys);
    assert_eq!(at, index(Row::SongSelectDifficultyInfo) + 1);
    assert_eq!(
        choice_kind(rows.specs(&s)[at].kind),
        RowKind::Dropdown {
            options: 2,
            selected: 0
        }
    );
    rows.apply(&mut s, at, RowValue::Choice(1));
    assert_eq!(s.song_select.mod_hotkeys, ModHotkeyStyle::Classic);
    rows.apply(&mut s, at, RowValue::Choice(5));
    assert_eq!(s.song_select.mod_hotkeys, ModHotkeyStyle::Classic);
    let localizer = Localizer::builtin().unwrap();
    localizer.set_language("en").unwrap();
    assert_eq!(
        rows.labels(&localizer).rows[at].options,
        ["Sequential (lazer)", "Classic (stable)"]
    );
    localizer.set_language("ru").unwrap();
    assert_eq!(
        rows.labels(&localizer).rows[at].options[1],
        "Классические (stable)"
    );
}

#[test]
fn the_selected_pattern_row_toggles_the_cards_pattern() {
    let (rows, mut s) = rows();
    let pattern = index(Row::SongSelectSelectedPattern);
    assert!(s.song_select.selected_pattern);
    rows.apply(&mut s, pattern, RowValue::Toggle(false));
    assert!(!s.song_select.selected_pattern);
    assert_eq!(
        choice_kind(rows.specs(&s)[pattern].kind),
        RowKind::Toggle { value: false }
    );
}

#[test]
fn the_info_panel_rows_adjust_its_size_and_width_mode() {
    let (rows, mut s) = rows();
    let (w, h, a) = (
        index(Row::SongSelectInfoWidth),
        index(Row::SongSelectInfoHeight),
        index(Row::SongSelectInfoAutoWidth),
    );
    assert_eq!(s.song_select.info_width, 1.0);
    assert!(!s.song_select.info_auto_width);
    rows.apply(&mut s, w, RowValue::Slider(0.77));
    rows.apply(&mut s, h, RowValue::Slider(9.0));
    rows.apply(&mut s, a, RowValue::Toggle(true));
    assert_eq!(s.song_select.info_width, 0.75);
    assert_eq!(s.song_select.info_height, 1.5);
    assert!(s.song_select.info_auto_width);
    assert_eq!(
        choice_kind(rows.specs(&s)[w].kind),
        RowKind::Slider {
            min: 0.5,
            max: 1.5,
            step: 0.05,
            value: 0.75
        }
    );
}

#[test]
fn the_difficulty_info_row_chooses_the_info_and_is_labelled_in_both_languages() {
    let (rows, mut s) = rows();
    let at = index(Row::SongSelectDifficultyInfo);
    assert_eq!(at, index(Row::SongSelectDifficultyHeight) + 5);
    assert_eq!(s.song_select.difficulty_info, DifficultyInfo::Stars);
    assert_eq!(
        choice_kind(rows.specs(&s)[at].kind),
        RowKind::Dropdown {
            options: 3,
            selected: 0
        }
    );
    rows.apply(&mut s, at, RowValue::Choice(1));
    assert_eq!(s.song_select.difficulty_info, DifficultyInfo::Pp);
    rows.apply(&mut s, at, RowValue::Choice(2));
    assert_eq!(s.song_select.difficulty_info, DifficultyInfo::StarsAndPp);
    // Out of range changes nothing.
    rows.apply(&mut s, at, RowValue::Choice(9));
    assert_eq!(s.song_select.difficulty_info, DifficultyInfo::StarsAndPp);
    let localizer = Localizer::builtin().unwrap();
    localizer.set_language("en").unwrap();
    let labels = rows.labels(&localizer);
    assert_eq!(
        labels.rows[at].options,
        ["Stars", "Max pp", "Stars and max pp"]
    );
    localizer.set_language("ru").unwrap();
    let labels = rows.labels(&localizer);
    assert_eq!(labels.rows[at].options[0], "Звёзды");
    assert!(!labels.rows[at].label.is_empty());
}

#[test]
fn the_skin_section_follows_the_layout_section_and_holds_what_the_skin_gives() {
    assert_eq!(section::SKIN, section::LAYOUT + 1);
    assert_eq!(SECTION_KEYS[section::SKIN], "settings-section-skin");
    for row in [
        Row::Skin,
        Row::BeatmapSkins,
        Row::BeatmapSkinOverProfile,
        Row::BeatmapColours,
        Row::BeatmapHitsounds,
        Row::CursorStyle,
        Row::CursorSize,
        Row::AutoCursorSize,
        Row::CursorTrail,
        Row::CursorRipple,
        Row::HitLighting,
        Row::SkipButton,
    ] {
        assert_eq!(row.section(), section::SKIN, "{row:?}");
    }
    // The preview strip leads the section, over the skin choice, in the same group.
    let first = Row::ALL
        .iter()
        .find(|row| row.section() == section::SKIN)
        .expect("the section has rows");
    assert_eq!(*first, Row::SkinPreview);
    assert_eq!(Row::SkinPreview.group(), Row::Skin.group());
    assert_eq!(skin_row(), index_of(Row::SkinPreview) + 1);
    let (rows, s) = rows();
    let specs = rows.specs(&s);
    assert_eq!(specs[index_of(Row::SkinPreview)].kind, RowKind::Strip);
    assert_eq!(
        specs[index_of(Row::SkinPreview)].group,
        specs[skin_row()].group
    );
    // Every section has rows, and a row's index is its place in `Row::ALL`.
    for s in 0..SECTIONS {
        assert!(Row::ALL.iter().any(|row| row.section() == s), "{s}");
    }
    for (i, row) in Row::ALL.iter().enumerate() {
        assert_eq!(*row as usize, i);
    }
}

#[test]
fn design_page_holds_menu_and_song_select_appearance_settings() {
    for row in [
        Row::ColourScheme,
        Row::VolumeOverlay,
        Row::MenuStyle,
        Row::MenuBackground,
        Row::MenuScale,
        Row::MenuCursor,
        Row::MenuCursorSize,
        Row::Effects,
        Row::Animations,
        Row::ToolbarStyle,
        Row::PinnedStyle,
        Row::ToolbarPlayer,
        Row::ToolbarPlayerScale,
        Row::ToolbarTransparency,
        Row::ToolbarBlur,
        Row::ToolbarHeight,
        Row::ToolbarIconSize,
        Row::ToolbarMarginTop,
        Row::ToolbarMarginRight,
        Row::ToolbarMarginBottom,
        Row::ToolbarMarginLeft,
        Row::ToolbarShadowStrength,
        Row::ToolbarFadeLength,
        Row::SongSelectDim,
        Row::SongSelectSetHeight,
        Row::SongSelectInfoWidth,
        Row::PauseMenuStyle,
        Row::PauseMenuScale,
        Row::ResultsLayout,
        Row::ResultsToolbar,
    ] {
        assert_eq!(row.section(), section::DESIGN, "{row:?}");
    }
    for row in [
        Row::GameScale,
        Row::CursorStyle,
        Row::CursorSize,
        Row::HudLayout,
        Row::Renderer,
        Row::ScreenMode,
        Row::SongSelectModHotkeys,
    ] {
        assert_ne!(row.section(), section::DESIGN, "{row:?}");
    }
    assert_eq!(Row::Design.name(), "general-design");
}

fn index_of(row: Row) -> usize {
    Row::ALL.iter().position(|r| *r == row).unwrap()
}

#[test]
fn the_version_line_is_a_status_row_above_the_updater_button() {
    let (rows, s) = rows();
    let specs = rows.specs(&s);
    let version = index_of(Row::UpdatesVersion);
    assert_eq!(version + 1, index_of(Row::UpdatesStatus));
    assert_eq!(
        specs[version].group,
        specs[index_of(Row::UpdatesStatus)].group
    );
    assert!(matches!(
        specs[version].kind,
        RowKind::Status { selected: 0, tones } if tones.len() == super::super::updates::BADGE_KEYS.len()
    ));
    let localizer = Localizer::builtin().unwrap();
    localizer.set_language("en").unwrap();
    let labels = rows.labels(&localizer);
    let row = &labels.rows[version];
    assert!(
        row.label
            .contains(&format!("Version {}", env!("CARGO_PKG_VERSION"))),
        "{}",
        row.label
    );
    assert_eq!(row.options.len(), super::super::updates::BADGE_KEYS.len());
    assert_eq!(row.options[0], "Up to date");
    // Neither the version line nor the strip is a search result.
    let texts = Rows::search_texts(&localizer);
    assert!(texts[version].is_empty());
    assert!(texts[index_of(Row::SkinPreview)].is_empty());
}

#[test]
fn the_feedback_rows_are_buttons_in_the_last_section() {
    let (rows, s) = rows();
    let localizer = Localizer::builtin().unwrap();
    localizer.set_language("en").unwrap();
    let labels = rows.labels(&localizer);
    assert_eq!(labels.sections[SECTIONS - 1], "Feedback");
    for (row, button, kind) in [
        (
            Row::FeedbackHome,
            "Open GitHub",
            crate::feedback::Kind::Github,
        ),
        (Row::FeedbackBug, "Report a bug", crate::feedback::Kind::Bug),
        (
            Row::FeedbackFeature,
            "Suggest a feature",
            crate::feedback::Kind::Feature,
        ),
        (Row::Support, "Support SLAM", crate::feedback::Kind::Support),
    ] {
        assert_eq!(row.section(), SECTIONS - 1);
        assert_eq!(choice_kind(rows.specs(&s)[index(row)].kind), RowKind::Tile);
        // A tile's title is the button's text, and it has a line under it.
        assert_eq!(labels.rows[index(row)].button, button);
        assert_eq!(labels.rows[index(row)].label, button);
        assert!(!labels.rows[index(row)].subtitle.is_empty());
        assert_eq!(row.feedback(), Some(kind));
    }
    assert_eq!(Row::SongsFolder.feedback(), None);
    // The way to support the project is the very last of the screen.
    let last = Row::ALL
        .into_iter()
        .rfind(|row| row.section() == SECTIONS - 1);
    assert_eq!(last, Some(Row::Support));
}

#[test]
fn the_quick_setup_button_leads_the_first_section() {
    assert_eq!(Row::ALL[0], Row::QuickSetup);
    assert_eq!(Row::ALL[1], Row::OpenDataFolder);
    assert_eq!(Row::OpenDataFolder.section(), section::GENERAL);
    assert_eq!(section::GENERAL, 0);
    assert_eq!(SECTION_KEYS[0], "settings-section-general");
    let first = Row::ALL.iter().find(|row| row.section() == 0);
    assert_eq!(first, Some(&Row::QuickSetup));
    let s = Settings::default();
    let rows = Rows::new(&s);
    assert_eq!(choice_kind(rows.specs(&s)[0].kind), RowKind::Button);
    let labels = rows.labels(&Localizer::builtin().unwrap());
    assert_eq!(labels.sections[0], "General");
    assert_eq!(labels.rows[0].button, "Open the quick setup");
    assert_eq!(labels.rows[1].label, "Game folder");
    assert_eq!(labels.rows[1].button, "Open game folder");
}

#[test]
fn the_songs_folder_row_is_a_button_in_its_own_section() {
    let (rows, s) = rows();
    assert_eq!(Row::SongsFolder.section(), SECTIONS - 2);
    assert_eq!(
        choice_kind(rows.specs(&s)[index(Row::SongsFolder)].kind),
        RowKind::Button
    );
    let localizer = Localizer::builtin().unwrap();
    localizer.set_language("en").unwrap();
    let labels = rows.labels(&localizer);
    let row = &labels.rows[index(Row::SongsFolder)];
    assert_eq!(row.label, "Songs folder");
    assert_eq!(row.button, "Not selected");
    assert!(row.shows_value);
    assert_eq!(labels.sections[SECTIONS - 2], "Library");
    // Only this row shows a value.
    assert_eq!(labels.rows.iter().filter(|r| r.shows_value).count(), 1);
}

#[test]
fn the_parallax_row_is_a_stepped_percent_slider_in_the_general_section() {
    assert_eq!(Row::Parallax.section(), Row::Effects.section());
    let rows = Rows::new(&Settings::default());
    let s = Settings::default();
    assert_eq!(
        choice_kind(rows.specs(&s)[index(Row::Parallax)].kind),
        RowKind::Slider {
            min: 0.0,
            max: 200.0,
            step: 5.0,
            value: 100.0
        }
    );
    let mut s = Settings::default();
    rows.apply(&mut s, index(Row::Parallax), RowValue::Slider(35.0));
    assert_eq!(s.general.parallax, 0.35);
    rows.apply(&mut s, index(Row::Parallax), RowValue::Slider(0.0));
    assert_eq!(s.general.parallax, 0.0);
    s.general.parallax = 0.30000000000000004;
    round_for_save(&mut s);
    assert_eq!(s.general.parallax, 0.3);
}

#[test]
fn toolbar_rows_expose_live_styles_and_glass_percent_sliders() {
    let rows = Rows::new(&Settings::default());
    let mut settings = Settings::default();
    assert_eq!(Row::ToolbarStyle.section(), Row::MenuStyle.section());
    assert_eq!(Row::PinnedStyle.section(), Row::MenuStyle.section());
    assert_eq!(Row::ToolbarHeight.group(), "settings-group-toolbar");
    assert_eq!(Row::ToolbarIconSize.group(), Row::ToolbarHeight.group());
    assert_eq!(Row::ToolbarMarginTop.group(), Row::ToolbarHeight.group());
    assert_eq!(Row::ToolbarMarginRight.group(), Row::ToolbarHeight.group());
    assert_eq!(Row::ToolbarMarginBottom.group(), Row::ToolbarHeight.group());
    assert_eq!(Row::ToolbarMarginLeft.group(), Row::ToolbarHeight.group());
    assert_eq!(
        Row::ToolbarShadowStrength.group(),
        Row::ToolbarHeight.group()
    );
    assert_eq!(
        choice_kind(rows.specs(&settings)[index(Row::ToolbarStyle)].kind),
        RowKind::Dropdown {
            options: ToolbarStyle::ALL.len(),
            selected: 0,
        }
    );
    assert_eq!(
        choice_kind(rows.specs(&settings)[index(Row::PinnedStyle)].kind),
        RowKind::Dropdown {
            options: PinnedStyle::ALL.len(),
            selected: 0,
        }
    );
    for (row, value) in [(Row::ToolbarTransparency, 35.0), (Row::ToolbarBlur, 50.0)] {
        assert_eq!(
            choice_kind(rows.specs(&settings)[index(row)].kind),
            RowKind::Slider {
                min: 0.0,
                max: 100.0,
                step: 5.0,
                value,
            }
        );
    }
    for (row, min, max, step, value) in [
        (Row::ToolbarHeight, 28.0, 80.0, 1.0, 40.0),
        (Row::ToolbarIconSize, 25.0, 85.0, 1.0, 50.0),
        (Row::ToolbarMarginTop, 0.0, 96.0, 1.0, 12.0),
        (Row::ToolbarMarginRight, 0.0, 96.0, 1.0, 12.0),
        (Row::ToolbarMarginBottom, 0.0, 96.0, 1.0, 0.0),
        (Row::ToolbarMarginLeft, 0.0, 96.0, 1.0, 12.0),
        (Row::ToolbarShadowStrength, 0.0, 200.0, 5.0, 100.0),
        (Row::ToolbarFadeLength, 0.0, 400.0, 5.0, 150.0),
    ] {
        assert_eq!(
            choice_kind(rows.specs(&settings)[index(row)].kind),
            RowKind::Slider {
                min,
                max,
                step,
                value,
            },
            "{row:?}"
        );
    }

    rows.apply(&mut settings, index(Row::ToolbarStyle), RowValue::Choice(2));
    rows.apply(&mut settings, index(Row::PinnedStyle), RowValue::Choice(3));
    rows.apply(
        &mut settings,
        index(Row::ToolbarTransparency),
        RowValue::Slider(65.0),
    );
    rows.apply(
        &mut settings,
        index(Row::ToolbarBlur),
        RowValue::Slider(80.0),
    );
    for (row, value) in [
        (Row::ToolbarHeight, 55.0),
        (Row::ToolbarIconSize, 67.0),
        (Row::ToolbarMarginTop, 20.0),
        (Row::ToolbarMarginRight, 30.0),
        (Row::ToolbarMarginBottom, 10.0),
        (Row::ToolbarMarginLeft, 25.0),
        (Row::ToolbarShadowStrength, 125.0),
    ] {
        rows.apply(&mut settings, index(row), RowValue::Slider(value));
    }
    assert_eq!(settings.general.toolbar_style, ToolbarStyle::Glass);
    assert_eq!(settings.general.pinned_style, PinnedStyle::Slider);
    assert_eq!(settings.general.toolbar_transparency, 0.65);
    assert_eq!(settings.general.toolbar_blur, 0.8);
    assert_eq!(settings.general.toolbar_height, 55.0);
    assert_eq!(settings.general.toolbar_icon_size, 0.67);
    assert_eq!(settings.general.toolbar_margin_top, 20.0);
    assert_eq!(settings.general.toolbar_margin_right, 30.0);
    assert_eq!(settings.general.toolbar_margin_bottom, 10.0);
    assert_eq!(settings.general.toolbar_margin_left, 25.0);
    assert_eq!(settings.general.toolbar_shadow_strength, 1.25);
    assert!(settings.general.shadows, "toolbar shadows are independent");

    rows.apply(
        &mut settings,
        index(Row::ToolbarTransparency),
        RowValue::Slider(200.0),
    );
    rows.apply(
        &mut settings,
        index(Row::ToolbarBlur),
        RowValue::Slider(-1.0),
    );
    assert_eq!(settings.general.toolbar_transparency, 1.0);
    assert_eq!(settings.general.toolbar_blur, 0.0);
    rows.apply(
        &mut settings,
        index(Row::ToolbarHeight),
        RowValue::Slider(100.0),
    );
    rows.apply(
        &mut settings,
        index(Row::ToolbarIconSize),
        RowValue::Slider(100.0),
    );
    rows.apply(
        &mut settings,
        index(Row::ToolbarMarginLeft),
        RowValue::Slider(-1.0),
    );
    assert_eq!(settings.general.toolbar_height, 80.0);
    assert_eq!(settings.general.toolbar_icon_size, 0.85);
    assert_eq!(settings.general.toolbar_margin_left, 0.0);
    rows.apply(
        &mut settings,
        index(Row::ToolbarShadowStrength),
        RowValue::Slider(900.0),
    );
    assert_eq!(settings.general.toolbar_shadow_strength, 2.0);
    rows.apply(
        &mut settings,
        index(Row::ToolbarShadowStrength),
        RowValue::Slider(-5.0),
    );
    assert_eq!(settings.general.toolbar_shadow_strength, 0.0);

    let localizer = Localizer::builtin().unwrap();
    let labels = rows.labels(&localizer);
    assert_eq!(labels.rows[index(Row::ToolbarStyle)].options.len(), 4);
    assert_eq!(labels.rows[index(Row::PinnedStyle)].options.len(), 4);
    assert!(
        labels.rows[index(Row::ToolbarTransparency)]
            .hint
            .contains("Glass")
    );
    assert!(labels.rows[index(Row::ToolbarBlur)].hint.contains("Glass"));
    assert_eq!(labels.rows[index(Row::ToolbarShadowStrength)].unit, "%");
    assert!(
        labels.rows[index(Row::ToolbarShadowStrength)]
            .hint
            .contains("global shadows")
    );
    assert_eq!(
        labels.rows[index(Row::Design)].subtitle,
        localizer.format("settings-general-design-description", None)
    );
}

#[test]
fn the_look_rows_edit_their_settings_and_sit_with_their_neighbours() {
    assert_eq!(Row::ParallaxEnabled.section(), Row::Effects.section());
    assert_eq!(Row::Blur.section(), Row::Effects.section());
    assert_eq!(Row::Shadows.section(), Row::Effects.section());
    assert_eq!(Row::MenuCursorRipple.section(), Row::MenuCursor.section());
    let (rows, mut s) = rows();
    for row in [
        Row::ParallaxEnabled,
        Row::Blur,
        Row::Shadows,
        Row::MenuCursorRotate,
        Row::MenuCursorTrail,
        Row::MenuCursorRipple,
    ] {
        assert_eq!(
            choice_kind(rows.specs(&s)[index(row)].kind),
            RowKind::Toggle { value: true }
        );
        rows.apply(&mut s, index(row), RowValue::Toggle(false));
        assert_eq!(
            choice_kind(rows.specs(&s)[index(row)].kind),
            RowKind::Toggle { value: false }
        );
    }
    let g = &s.general;
    assert!(!g.parallax_enabled && !g.blur && !g.shadows);
    assert!(!g.cursor_rotate && !g.cursor_spin && !g.cursor_trail && !g.cursor_ripple);
    for row in [Row::Parallax, Row::BlurStrength, Row::ShadowStrength] {
        assert_eq!(
            choice_kind(rows.specs(&s)[index(row)].kind),
            RowKind::Slider {
                min: 0.0,
                max: 200.0,
                step: 5.0,
                value: 100.0
            }
        );
        rows.apply(&mut s, index(row), RowValue::Slider(170.0));
    }
    assert_eq!(s.general.parallax, 1.7);
    assert_eq!(s.general.blur_strength, 1.7);
    assert_eq!(s.general.shadow_strength, 1.7);
    rows.apply(&mut s, index(Row::BlurStrength), RowValue::Slider(900.0));
    assert_eq!(s.general.blur_strength, 2.0);
}

#[test]
fn the_menu_cursor_size_row_sits_in_the_menu_cursor_section_and_edits_its_setting() {
    assert_eq!(Row::MenuCursorSize.section(), Row::MenuCursor.section());
    assert_eq!(index(Row::MenuCursorSize), index(Row::MenuCursorTrail) + 1);
    let (rows, mut s) = rows();
    assert_eq!(
        choice_kind(rows.specs(&s)[index(Row::MenuCursorSize)].kind),
        RowKind::Slider {
            min: 0.5,
            max: 2.0,
            step: 0.05,
            value: 0.8
        }
    );
    rows.apply(&mut s, index(Row::MenuCursorSize), RowValue::Slider(1.25));
    assert_eq!(s.general.menu_cursor_size, 1.25);
    rows.apply(&mut s, index(Row::MenuCursorSize), RowValue::Slider(9.0));
    assert_eq!(s.general.menu_cursor_size, 2.0);
    rows.apply(&mut s, index(Row::MenuCursorSize), RowValue::Slider(0.0));
    assert_eq!(s.general.menu_cursor_size, 0.5);
    // The gameplay cursor size is untouched.
    assert_eq!(s.gameplay.cursor_size, 1.0);
}

#[test]
fn the_song_select_dim_row_follows_the_dim_row() {
    assert_eq!(index(Row::SongSelectDim), index(Row::Dim) + 1);
    assert_eq!(Row::SongSelectDim.section(), section::DESIGN);
    let rows = Rows::new(&Settings::default());
    let mut s = Settings::default();
    rows.apply(&mut s, index(Row::SongSelectDim), RowValue::Slider(35.0));
    assert_eq!(s.song_select.background_dim, 0.35);
    assert_eq!(s.gameplay.dim, Settings::default().gameplay.dim);
    let mut s = Settings::default();
    s.song_select.background_dim = 0.30000000000000004;
    round_for_save(&mut s);
    assert_eq!(s.song_select.background_dim, 0.3);
}

#[test]
fn the_row_height_sliders_follow_the_song_select_dim() {
    assert_eq!(
        index(Row::SongSelectSetHeight),
        index(Row::SongSelectDim) + 1
    );
    assert_eq!(
        index(Row::SongSelectDifficultyHeight),
        index(Row::SongSelectDim) + 2
    );
    assert_eq!(Row::SongSelectSetHeight.section(), section::DESIGN);
    let rows = Rows::new(&Settings::default());
    let mut s = Settings::default();
    rows.apply(
        &mut s,
        index(Row::SongSelectSetHeight),
        RowValue::Slider(80.4),
    );
    rows.apply(
        &mut s,
        index(Row::SongSelectDifficultyHeight),
        RowValue::Slider(500.0),
    );
    assert_eq!(s.song_select.set_height, 80.0);
    assert_eq!(s.song_select.difficulty_height, 90.0);
    assert_eq!(
        choice_kind(rows.specs(&s)[index(Row::SongSelectSetHeight)].kind),
        RowKind::Slider {
            min: 48.0,
            max: 120.0,
            step: 1.0,
            value: 80.0
        }
    );
}

#[test]
fn saving_rounds_to_the_slider_steps() {
    let mut s = Settings::default();
    s.audio.master_volume = 0.1 + 0.2;
    s.audio.music_volume = 0.555;
    s.gameplay.dim = 0.30000000000000004;
    s.timing.global_offset_ms = 12.4;
    round_for_save(&mut s);
    assert_eq!(s.audio.master_volume, 0.3);
    assert_eq!(s.audio.music_volume, 0.56);
    assert_eq!(s.gameplay.dim, 0.3);
    assert_eq!(s.timing.global_offset_ms, 12.0);
}

#[test]
fn labels_cover_every_row_and_option_in_both_languages() {
    let (rows, s) = rows();
    let specs = rows.specs(&s);
    let localizer = Localizer::builtin().unwrap();
    for language in ["en", "ru"] {
        localizer.set_language(language).unwrap();
        let labels = rows.labels(&localizer);
        assert_eq!(labels.sections.len(), SECTIONS);
        assert_eq!(labels.rows.len(), specs.len());
        let texts = labels
            .sections
            .iter()
            .chain([
                &labels.search_placeholder,
                &labels.no_results,
                &labels.restart,
            ])
            // The tablet section's preview lines are empty: its own test covers it.
            .chain(
                labels.rows[..Row::ALL.len()]
                    .iter()
                    .flat_map(|r| [&r.label].into_iter().chain(&r.options)),
            );
        for text in texts {
            // An unknown key formats as itself.
            assert!(!text.starts_with("settings-"), "{language}: {text}");
            assert!(!text.is_empty());
        }
        for row in &labels.rows {
            assert!(
                !row.hint.starts_with("settings-"),
                "{language}: {}",
                row.hint
            );
        }
        for (spec, row) in specs.iter().zip(&labels.rows) {
            if let RowKind::Dropdown { options, .. } = spec.kind {
                assert_eq!(row.options.len(), options);
            }
        }
    }
    localizer.set_language("en").unwrap();
    let labels = rows.labels(&localizer);
    let draw = &labels.rows[index(Row::DrawHz)];
    assert_eq!(draw.zero_text, "Unlimited");
    assert_eq!(draw.unit, " Hz");
    assert_eq!(draw.rate.error, "From 30 to 8000 Hz");
    assert_eq!(
        labels.rows[index(Row::UpdateHz)].rate.error,
        "From 250 to 8000 Hz"
    );
    assert_eq!(
        draw.rate.hints,
        ["Enter", "apply", "Esc", "cancel", "0", "unlimited"]
    );
    assert_eq!(
        labels.rows[index(Row::UpdateHz)].rate.hints,
        ["Enter", "apply", "Esc", "cancel"]
    );
    assert_eq!(labels.rows[index(Row::GlobalOffset)].unit, " ms");
    assert_eq!(labels.rows[index(Row::CursorSize)].unit, "×");
    assert!(labels.rows[index(Row::CursorSize)].trim_zeros);
    let level = &labels.rows[index(Row::PositionalHitsoundsLevel)];
    assert_eq!(level.label, "Hitsound stereo separation");
    assert_eq!(level.unit, "%");
    assert_eq!(level.zero_text, "Disabled");
    assert!(labels.rows[index(Row::Dim)].zero_text.is_empty());
    localizer.set_language("ru").unwrap();
    let labels = rows.labels(&localizer);
    let draw = &labels.rows[index(Row::DrawHz)];
    assert_eq!(draw.zero_text, "Без ограничения");
    assert_eq!(draw.unit, " Гц");
    assert_eq!(draw.rate.error, "От 30 до 8000 Гц");
}

#[test]
fn the_mouse_rows_show_and_edit_the_input_settings() {
    let (rows, mut settings) = rows();
    settings.input.high_precision_mouse = true;
    settings.input.sensitivity = 2.25;
    let specs = rows.specs(&settings);
    assert_eq!(
        choice_kind(specs[index(Row::HighPrecisionMouse)].kind),
        RowKind::Toggle { value: true }
    );
    assert!(matches!(
        choice_kind(specs[index(Row::Sensitivity)].kind),
        RowKind::Slider { min, max, step, value }
            if min == 0.1 && max == 10.0 && step == 0.01 && value == 2.25
    ));
    assert_eq!(specs[index(Row::Sensitivity)].section, section::KEYS);
    rows.apply(
        &mut settings,
        index(Row::Sensitivity),
        RowValue::Slider(1.2300000000000002),
    );
    assert_eq!(settings.input.sensitivity, 1.23);
    rows.apply(
        &mut settings,
        index(Row::Sensitivity),
        RowValue::Slider(99.0),
    );
    assert_eq!(settings.input.sensitivity, 10.0);
    rows.apply(
        &mut settings,
        index(Row::HighPrecisionMouse),
        RowValue::Toggle(false),
    );
    assert!(!settings.input.high_precision_mouse);
}

#[test]
fn the_sensitivity_hint_and_unit_are_localised() {
    let localizer = Localizer::builtin().unwrap();
    localizer.set_language("en").unwrap();
    let (rows, _) = rows();
    let labels = rows.labels(&localizer);
    let sensitivity = &labels.rows[index(Row::Sensitivity)];
    assert_eq!(sensitivity.label, "Cursor sensitivity");
    assert!(sensitivity.trim_zeros);
    assert_eq!(sensitivity.unit, "\u{d7}");
    assert_eq!(
        sensitivity.hint,
        "Enable high precision mouse to adjust sensitivity"
    );
    let toggle = &labels.rows[index(Row::HighPrecisionMouse)];
    assert_eq!(toggle.label, "High precision mouse");
    // The plain description always; the platform's warning follows it where it applies.
    assert!(toggle.hint.starts_with("Raw mouse movement"));
    assert_eq!(
        toggle.hint.contains("known issues"),
        cfg!(any(target_os = "linux", target_os = "macos"))
    );
    assert!(toggle.hint.lines().count() <= 2);
}

#[test]
fn the_approved_hints_exist_in_both_languages() {
    let localizer = Localizer::builtin().unwrap();
    let (rows, _) = rows();
    let with_hints = [
        Row::HitsoundDelay,
        Row::PositionalHitsoundsLevel,
        Row::Backend,
        Row::GlobalOffset,
        Row::MouseButtons,
        Row::HighPrecisionMouse,
        Row::MouseSideButtons,
        Row::VolumeOverlay,
        Row::Design,
        Row::ToolbarStyle,
        Row::PinnedStyle,
        Row::ToolbarPlayer,
        Row::ToolbarTransparency,
        Row::ToolbarBlur,
        Row::ToolbarShadowStrength,
        Row::ToolbarFadeLength,
        Row::Effects,
        Row::Animations,
        Row::ShowHotkeyHints,
        Row::MenuScale,
        Row::GameScale,
        Row::MenuBackground,
        Row::MenuStyle,
        Row::ScreenMode,
        Row::VideoDriver,
        Row::Renderer,
        Row::UpdateHz,
        Row::DrawHz,
        Row::MenuDrawHz,
        Row::FpsMode,
        Row::PlayerLoader,
        Row::SongSelectInfoAutoWidth,
        Row::SongSelectModHotkeys,
        Row::BreakDisplay,
        Row::AlwaysPlayFirstComboBreak,
        Row::ServiceSounds,
        Row::SnakingIn,
        Row::SnakingOut,
        Row::HitLighting,
        Row::HudAnimations,
        Row::HoldToConfirm,
        Row::RestartAnimation,
        Row::BeatmapSkins,
        Row::BeatmapColours,
        Row::BeatmapHitsounds,
        Row::BeatmapSkinOverProfile,
        Row::AutoCursorSize,
        Row::SkipButton,
        Row::PauseMenuStyle,
        Row::ResultsLayout,
        Row::ResultsToolbar,
        Row::SkinProfile,
        Row::SkinHotkeysScope,
        Row::SkinApplyInPlay,
        Row::HudLayout,
        Row::HudMeterScale,
        Row::DiscordPresence,
        Row::UpdatesChannel,
    ];
    let mut texts = std::collections::HashMap::new();
    for language in ["en", "ru"] {
        localizer.set_language(language).unwrap();
        let labels = rows.labels(&localizer);
        for row in with_hints {
            let key = row
                .hint_key()
                .unwrap_or_else(|| panic!("{row:?} has no hint"));
            let hint = &labels.rows[index(row)].hint;
            assert!(
                !hint.is_empty() && !hint.contains("settings-"),
                "{language} {key}"
            );
            texts.insert((language, key), hint.clone());
        }
    }
    // The approved English texts, word for word.
    assert_eq!(
        texts[&("en", Row::HitsoundDelay.hint_key().unwrap())],
        "When hit sounds play after a hit. Like stable: 20 ms later, as osu!stable is believed to."
    );
    assert_eq!(
        texts[&("en", Row::UpdatesChannel.hint_key().unwrap())],
        "Pre-releases come earlier and may be less stable."
    );
    assert_eq!(
        texts[&("en", Row::HoldToConfirm.hint_key().unwrap())],
        "How long to hold quick retry and exit; 0: on press."
    );
    // Russian is not the English text.
    for row in with_hints {
        let key = row.hint_key().unwrap();
        assert_ne!(texts[&("en", key)], texts[&("ru", key)], "{row:?}");
    }
}

#[test]
fn a_toggle_shows_its_hint_in_place_and_other_rows_keep_it_for_the_popup() {
    let (rows, settings) = rows();
    let screen = opened(&rows, &settings);
    assert!(!screen.is_hinted(index(Row::MenuStyle)));
    // Toggles with a hint show it under their name.
    assert!(screen.is_hinted(index(Row::ShowHotkeyHints)));
    assert!(screen.is_hinted(index(Row::HitLighting)));
    // The segmented and slider rows do not (their hint is the "?" popup's).
    assert!(!screen.is_hinted(index(Row::HitsoundDelay)));
    assert!(!screen.is_hinted(index(Row::GlobalOffset)));
}

#[test]
fn the_measured_wraps_reach_the_screen() {
    let (mut rows, settings) = rows();
    let mut grows = vec![Grow::default(); Row::ALL.len()];
    grows[index(Row::GlobalOffset)] = Grow {
        label: 2,
        value: 0,
        hint: 0,
        ..Grow::default()
    };
    rows.set_grows(grows);
    let screen = opened(&rows, &settings);
    assert_eq!(screen.grow(index(Row::GlobalOffset)).label, 2);
    assert_eq!(screen.grow(index(Row::HitsoundDelay)), Grow::default());
}

#[test]
fn the_update_rows_edit_the_settings_and_sit_in_the_general_section() {
    let (rows, mut s) = rows();
    for row in [
        Row::UpdatesCheck,
        Row::UpdatesChannel,
        Row::UpdatesStatus,
        Row::UpdatesInstall,
        Row::UpdatesRestart,
        Row::UpdatesPage,
    ] {
        assert_eq!(row.section(), section::GENERAL, "{row:?}");
        assert_eq!(
            row.pinnable(),
            matches!(row, Row::UpdatesCheck | Row::UpdatesChannel)
        );
    }
    let specs = rows.specs(&s);
    assert!(matches!(
        choice_kind(specs[index(Row::UpdatesCheck)].kind),
        RowKind::Toggle { value: true }
    ));
    assert!(matches!(
        choice_kind(specs[index(Row::UpdatesChannel)].kind),
        RowKind::Dropdown {
            options: 2,
            selected: 0
        }
    ));
    rows.apply(&mut s, index(Row::UpdatesCheck), RowValue::Toggle(false));
    rows.apply(&mut s, index(Row::UpdatesChannel), RowValue::Choice(1));
    assert!(!s.updates.check);
    assert_eq!(s.updates.channel, Channel::Stable);
    assert!(matches!(
        choice_kind(rows.specs(&s)[index(Row::UpdatesChannel)].kind),
        RowKind::Dropdown { selected: 1, .. }
    ));
}

#[test]
fn the_update_buttons_are_told_apart() {
    assert!(Row::UpdatesStatus.is_updater_button());
    assert!(Row::UpdatesInstall.is_updater_button());
    assert!(Row::UpdatesRestart.is_updater_button());
    // The page row opens a link like a feedback row.
    assert!(!Row::UpdatesPage.is_updater_button());
    assert_eq!(
        Row::UpdatesPage.feedback(),
        Some(crate::feedback::Kind::Releases)
    );
}

#[test]
fn every_section_has_its_own_tab_and_icon_within_the_screens_capacity() {
    use slam_ui::settings_screen::{MAX_SECTIONS, SettingsLayout, icons};
    use slam_ui::theme::Theme;
    const { assert!(SECTIONS <= MAX_SECTIONS) };
    const { assert!(SECTIONS <= icons::ICONS) };
    let layout = SettingsLayout::new(1920.0, 1080.0, &Theme::default());
    let (rows, s) = rows();
    let mut used = [false; SECTIONS];
    for spec in rows.specs(&s) {
        // The key bindings page's rows are in no section of the list.
        if !slam_ui::settings_screen::is_page_section(spec.section) {
            used[spec.section] = true;
        }
    }
    for (i, used) in used.iter().enumerate() {
        assert!(used, "section {i} has no row");
        let tab = layout.tabs[i];
        assert!(
            tab.width > 0.0 && tab.height > 0.0,
            "section {i} has no tab"
        );
        assert_eq!(layout.tab_at(SECTIONS, tab.x + 1.0, tab.y + 1.0), Some(i));
        for j in 0..i {
            assert_ne!(
                icons::icon(i),
                icons::icon(j),
                "sections {i} and {j} share an icon"
            );
        }
    }
    // The icons follow the sections' order, General first.
    assert_eq!(icons::icon(section::GENERAL), icons::Icon::Gear);
    assert_eq!(icons::icon(section::AUDIO), icons::Icon::Audio);
    assert_eq!(icons::icon(section::FEEDBACK), icons::Icon::Feedback);
    assert_eq!(section::FEEDBACK, SECTIONS - 1);
}

#[test]
fn groups_are_contiguous_in_their_section_and_named_in_both_languages() {
    let (rows, s) = rows();
    let specs = rows.specs(&s);
    let keys = group_keys();
    // A group's rows follow one another within a section: once left, never met again.
    for section in 0..=slam_ui::settings_screen::PAGE_SECTION {
        let mut left = Vec::new();
        let mut current = None;
        for (i, spec) in specs
            .iter()
            .enumerate()
            .filter(|(_, s)| s.section == section)
        {
            if current != Some(spec.group) {
                assert!(
                    !left.contains(&spec.group),
                    "row {i}: group {:?} of section {section} is split",
                    keys[usize::from(spec.group)],
                );
                left.extend(current);
                current = Some(spec.group);
            }
        }
    }
    for (i, row) in Row::ALL.iter().enumerate() {
        assert_eq!(keys[usize::from(specs[i].group)], row.group());
    }
    let localizer = Localizer::builtin().unwrap();
    for language in ["en", "ru"] {
        localizer.set_language(language).unwrap();
        let labels = rows.labels(&localizer);
        assert_eq!(labels.groups.len(), keys.len());
        for (key, name) in keys.iter().zip(&labels.groups) {
            // An unknown key formats as itself.
            assert!(
                (name.is_empty() == super::super::otd::UNTITLED_GROUPS.contains(key))
                    && !name.starts_with("settings-"),
                "{language}: {key} has no text"
            );
        }
        for text in [&labels.title, &labels.subtitle, &labels.help_mark] {
            assert!(
                !text.is_empty() && !text.starts_with("settings-"),
                "{language}"
            );
        }
    }
    assert!(
        specs
            .iter()
            .all(|spec| usize::from(spec.group) < keys.len())
    );
}

#[test]
fn segmented_rows_have_two_to_four_short_options_in_both_languages() {
    let (rows, s) = rows();
    let specs = rows.specs(&s);
    let localizer = Localizer::builtin().unwrap();
    let mut any = false;
    let mut bad = Vec::new();
    for language in ["en", "ru"] {
        localizer.set_language(language).unwrap();
        let labels = rows.labels(&localizer);
        for (i, spec) in specs.iter().enumerate() {
            let RowKind::Segmented { options, .. } = spec.kind else {
                continue;
            };
            any = true;
            assert!((2..=MAX_SEGMENTS).contains(&options), "{i}");
            let names = &labels.rows[i].options;
            assert_eq!(names.len(), options, "{language}: row {i}");
            // Short enough to fit a segment of the panel's column (about 420 px for the
            // segments, at some 8 px a letter, less the segments' padding).
            let longest = names.iter().map(|n| n.chars().count()).max().unwrap_or(0);
            let room = match options {
                2 => 22,
                3 => 14,
                _ => 10,
            };
            if longest > room {
                bad.push(format!("{language}: {:?} {names:?}", Row::ALL.get(i)));
            }
        }
    }
    assert!(bad.is_empty(), "these will not fit a segment: {bad:#?}");
    assert!(any, "some choices are segmented");
    // The machine's and the player's own lists stay dropdowns.
    for row in [
        Row::Display,
        Row::Backend,
        Row::ToolbarStyle,
        Row::Skin,
        Row::Device,
        Row::Language,
    ] {
        assert!(
            !matches!(specs[index(row)].kind, RowKind::Segmented { .. }),
            "{row:?}"
        );
    }
}

#[test]
fn the_search_looks_in_names_and_hints_of_every_language_but_not_in_sections() {
    let localizer = Localizer::builtin().unwrap();
    localizer.set_language("en").unwrap();
    let texts = Rows::search_texts(&localizer);
    assert_eq!(
        texts.len(),
        super::super::sounds_page::FIRST + super::super::sounds_page::COUNT
    );
    let at = |row: Row| &*texts[index(row)];
    // The name in any built-in language finds the row.
    assert!(at(Row::MasterVolume).contains("master"));
    assert!(at(Row::MasterVolume).contains("общая") || at(Row::MasterVolume).contains("громк"));
    assert!(at(Row::MasterVolume).contains("主音量"));
    // The hint is searched too.
    assert!(at(Row::Sensitivity).contains("high precision"));
    // The names of the section and the group are not.
    assert!(!at(Row::MasterVolume).contains("audio"));
    assert!(!at(Row::MasterVolume).contains("volume ") || at(Row::MasterVolume).contains("master"));
    assert!(!at(Row::Skin).contains("gameplay"));
    for row in [Row::MasterVolume, Row::MouseButtons, Row::Language] {
        let section = localizer
            .format(SECTION_KEYS[row.section()], None)
            .to_lowercase();
        let group = localizer.format(row.group(), None).to_lowercase();
        let own = localizer.format(row.label_key(), None).to_lowercase();
        if !own.contains(&section) {
            assert!(!at(row).contains(&section), "{row:?} matches its section");
        }
        if !own.contains(&group) && !section.contains(&group) {
            assert!(!at(row).contains(&group), "{row:?} matches its group");
        }
    }
}

#[test]
fn the_results_counter_is_worded_in_the_right_plural_in_both_languages() {
    let (rows, _) = rows();
    let localizer = Localizer::builtin().unwrap();
    localizer.set_language("en").unwrap();
    let en = rows.labels(&localizer);
    assert_eq!(en.results.len(), slam_ui::settings_screen::MAX_ROWS + 1);
    assert_eq!(
        (en.results[0].as_str(), en.results[1].as_str()),
        ("0 results", "1 result")
    );
    assert_eq!(en.results[6], "6 results");
    localizer.set_language("ru").unwrap();
    let ru = rows.labels(&localizer);
    let words: Vec<&str> = [1, 2, 5, 11, 21, 22]
        .iter()
        .map(|n| ru.results[*n].as_str())
        .collect();
    assert_eq!(
        words,
        [
            "1 результат",
            "2 результата",
            "5 результатов",
            "11 результатов",
            "21 результат",
            "22 результата"
        ]
    );
    for labels in [&en, &ru] {
        assert_eq!(labels.search_hints.len(), 6);
        assert!(
            labels
                .search_hints
                .iter()
                .all(|h| !h.is_empty() && !h.starts_with("settings-"))
        );
    }
}

#[test]
fn button_rows_have_text_and_dangerous_ones_are_holds() {
    let (rows, s) = rows();
    let specs = rows.specs(&s);
    let localizer = Localizer::builtin().unwrap();
    let labels = rows.labels(&localizer);
    for row in [Row::ResetKeys, Row::ResetAll] {
        assert_eq!(specs[index(row)].kind, RowKind::Hold, "{row:?}");
        assert!(!labels.rows[index(row)].button.is_empty());
    }
    assert_eq!(specs[index(Row::UpdatesStatus)].kind, RowKind::Primary);
    assert_eq!(specs[index(Row::UpdatesInstall)].kind, RowKind::Primary);
    // The status button's text is the status: its label.
    assert_eq!(
        labels.rows[index(Row::UpdatesStatus)].label,
        "Check for updates"
    );
    assert!(labels.rows[index(Row::UpdatesStatus)].dynamic_label);
    for row in [Row::OpenDataFolder, Row::OpenLogFile, Row::UpdatesPage] {
        assert!(row.external(), "{row:?}");
        assert!(labels.rows[index(row)].external);
        assert!(row.icon().is_some() || row == Row::UpdatesPage);
    }
    // The folder and the log buttons sit together under the General section's game group.
    assert_eq!(Row::OpenLogFile.section(), section::GENERAL);
    assert_eq!(Row::OpenLogFile.group(), Row::OpenDataFolder.group());
    assert_eq!(Row::ResetAll.group(), "settings-group-danger-zone");
    assert_eq!(*Row::ALL.last().unwrap(), Row::ResetAll);
}

#[test]
fn rows_know_their_defaults_and_can_be_put_back() {
    let (rows, mut s) = rows();
    let master = index(Row::MasterVolume);
    let menu_music = index(Row::MenuMusic);
    let channel = index(Row::UpdatesChannel);
    for row in [master, menu_music, channel] {
        assert!(!rows.is_changed(row, &s));
    }
    s.audio.master_volume = 0.5;
    s.audio.menu_music = !s.audio.menu_music;
    s.updates.channel = Channel::ALL[Channel::ALL.len() - 1];
    let default_channel = Settings::default().updates.channel;
    assert_ne!(s.updates.channel, default_channel);
    for row in [master, menu_music, channel] {
        assert!(rows.is_changed(row, &s), "{row}");
    }
    assert_eq!(
        rows.reset(&mut s, master),
        Some(RowValue::Slider(
            (Settings::default().audio.master_volume * 100.0).round()
        ))
    );
    assert_eq!(
        s.audio.master_volume,
        Settings::default().audio.master_volume
    );
    assert!(rows.reset(&mut s, menu_music).is_some());
    assert!(rows.reset(&mut s, channel).is_some());
    assert_eq!(s.updates.channel, default_channel);
    for row in [master, menu_music, channel] {
        assert!(!rows.is_changed(row, &s));
    }
}

#[test]
fn rows_without_a_value_or_with_the_machines_own_have_no_reset() {
    let (rows, mut s) = rows();
    for row in [
        Row::OpenDataFolder,
        Row::NotFullscreenNote,
        Row::BufferLatency,
        Row::ResetAll,
        Row::LeftKey1,
        Row::Language,
        Row::Device,
        Row::Backend,
        Row::Display,
    ] {
        assert_eq!(rows.default_value(index(row)), None, "{row:?}");
        assert!(!rows.is_changed(index(row), &s));
        assert_eq!(rows.reset(&mut s, index(row)), None);
    }
    assert_eq!(rows.default_value(Row::ALL.len() + 5), None);
}

#[test]
fn refresh_flags_the_changed_rows_on_the_screen() {
    let (mut rows, mut s) = rows();
    s.audio.music_volume = 0.1;
    let mut screen = SettingsScreen::new(&rows.specs(&s), SECTIONS);
    rows.set_short_hints(vec![true; Row::ALL.len()]);
    rows.refresh(&mut screen, &s);
    assert!(screen.is_changed(index(Row::MusicVolume)));
    assert!(!screen.is_changed(index(Row::MasterVolume)));
    assert!(screen.is_short_hint(index(Row::MenuMusic)));
    // The reset button's action puts the default back, and the flag goes.
    rows.reset(&mut s, index(Row::MusicVolume));
    rows.refresh(&mut screen, &s);
    assert!(!screen.is_changed(index(Row::MusicVolume)));
}

#[test]
fn the_latency_line_uses_the_local_separator_with_the_rate_or_without() {
    let localizer = Localizer::builtin().unwrap();
    assert_eq!(
        latency_text(&localizer, 64, 48_000),
        "\u{2248}1.3 ms of output latency at 48 kHz"
    );
    assert_eq!(
        latency_text(&localizer, 64, 44_100),
        "\u{2248}1.5 ms of output latency at 44.1 kHz"
    );
    // The rate is not known: it is not named.
    assert_eq!(
        latency_text(&localizer, 480, 0),
        "\u{2248}10 ms of output latency"
    );
    localizer.set_language("zh-CN").unwrap();
    assert_eq!(
        latency_text(&localizer, 64, 48_000),
        "采样率 48 kHz 时，输出延迟约 1.3 ms"
    );
    assert_eq!(
        latency_text(&localizer, 64, 44_100),
        "采样率 44.1 kHz 时，输出延迟约 1.5 ms"
    );
    localizer.set_language("ru").unwrap();
    assert_eq!(
        latency_text(&localizer, 64, 44_100),
        "\u{2248}1,5 \u{43c}\u{441} \u{437}\u{430}\u{434}\u{435}\u{440}\u{436}\u{43a}\u{438} \u{432}\u{44b}\u{432}\u{43e}\u{434}\u{430} \u{43f}\u{440}\u{438} 44,1 \u{43a}\u{413}\u{446}"
    );
}

#[test]
fn the_latency_row_is_a_dynamic_note_under_the_buffer_size() {
    let (rows, _) = rows();
    let localizer = Localizer::builtin().unwrap();
    let labels = rows.labels(&localizer);
    let latency = index(Row::BufferLatency);
    assert_eq!(latency, index(Row::BufferFrames) + 1);
    assert!(labels.rows[latency].dynamic_label);
    assert_eq!(Row::BufferLatency.group(), Row::BufferFrames.group());
    assert_eq!(Row::BufferLatency.section(), section::AUDIO);
}

#[test]
fn the_new_icons_mark_the_log_the_bug_and_the_project() {
    let icon = |row: Row| row.icon();
    assert_eq!(icon(Row::OpenLogFile), Some(ButtonIcon::Msdf(Icon::File)));
    assert_eq!(icon(Row::FeedbackBug), Some(ButtonIcon::Msdf(Icon::Bug)));
    assert_eq!(
        icon(Row::FeedbackHome),
        Some(ButtonIcon::Msdf(Icon::Branch))
    );
}

fn out_dev(key: &str, name: Option<&str>) -> OutputDevice {
    OutputDevice {
        key: key.into(),
        name: name.map(Into::into),
    }
}

fn offset_of(rows: &Rows, s: &Settings) -> f64 {
    match rows.kind(Row::GlobalOffset, s) {
        RowKind::Slider { value, .. } => value,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_offset_row_edits_the_open_devices_entry() {
    let (mut rows, mut s) = rows();
    let (a, b) = (
        out_dev("pipewire:a", Some("Headphones")),
        out_dev("pipewire:b", None),
    );
    let at = index(Row::GlobalOffset);
    rows.set_output_device(a.clone());
    // The first edit creates the entry; the global offset stays.
    rows.apply(&mut s, at, RowValue::Slider(20.0));
    assert_eq!(s.timing.device_offsets.get("pipewire:a"), Some(&20.0));
    assert_eq!(s.timing.global_offset_ms, 0.0);
    assert_eq!(s.timing.effective_offset(&a.key), 20.0);
    assert_eq!(offset_of(&rows, &s), 20.0);
    // The other device has no entry: the global offset.
    rows.set_output_device(b.clone());
    assert_eq!(s.timing.effective_offset(&b.key), 0.0);
    assert_eq!(offset_of(&rows, &s), 0.0);
    assert!(!rows.is_changed(at, &s));
    // Back: the entry again, and it survives a save and a load.
    rows.set_output_device(a.clone());
    assert_eq!(s.timing.effective_offset(&a.key), 20.0);
    assert!(rows.is_changed(at, &s));
    let loaded =
        crate::settings::file::from_toml_str(&crate::settings::file::to_toml_string(&s).unwrap());
    assert_eq!(loaded.settings.timing.effective_offset(&a.key), 20.0);
    assert_eq!(loaded.settings.timing.effective_offset(&b.key), 0.0);
}

#[test]
fn with_the_flag_off_the_offset_row_edits_the_global_offset() {
    let (mut rows, mut s) = rows();
    rows.set_output_device(out_dev("pipewire:a", None));
    rows.apply(&mut s, index(Row::OffsetPerDevice), RowValue::Toggle(false));
    rows.apply(&mut s, index(Row::GlobalOffset), RowValue::Slider(7.0));
    assert_eq!(s.timing.global_offset_ms, 7.0);
    assert!(s.timing.device_offsets.is_empty());
    assert_eq!(offset_of(&rows, &s), 7.0);
    // Without an open output the global offset is edited too.
    let (rows, mut s) = (Rows::new(&s), Settings::default());
    rows.apply(&mut s, index(Row::GlobalOffset), RowValue::Slider(3.0));
    assert_eq!(s.timing.global_offset_ms, 3.0);
}

#[test]
fn resetting_the_offset_row_removes_the_devices_entry() {
    let (mut rows, mut s) = rows();
    let at = index(Row::GlobalOffset);
    s.timing.global_offset_ms = 4.0;
    rows.set_output_device(out_dev("pipewire:a", None));
    rows.apply(&mut s, at, RowValue::Slider(-9.0));
    assert_eq!(rows.reset(&mut s, at), Some(RowValue::Slider(4.0)));
    assert!(s.timing.device_offsets.is_empty());
    assert_eq!(offset_of(&rows, &s), 4.0);
    assert_eq!(s.timing.global_offset_ms, 4.0);
    assert!(!rows.is_changed(at, &s));
}

#[test]
fn the_device_line_names_the_device_and_shows_only_with_the_flag() {
    let (mut rows, mut s) = rows();
    let localizer = Localizer::builtin().unwrap();
    rows.set_output_device(out_dev("pipewire:a", Some("Headphones")));
    assert!(rows.offset_device_text(&localizer).contains("Headphones"));
    rows.set_output_device(out_dev("pipewire:x.y", None));
    assert!(rows.offset_device_text(&localizer).contains("x.y"));
    rows.set_output_device(out_dev("pipewire:default", None));
    assert!(
        rows.offset_device_text(&localizer)
            .contains("System default")
    );
    let mut screen = SettingsScreen::new(&rows.specs(&s), SECTIONS);
    let at = index(Row::OffsetDevice);
    rows.refresh(&mut screen, &s);
    assert!(!screen.is_hidden(at));
    s.timing.offset_per_device = false;
    rows.refresh(&mut screen, &s);
    assert!(screen.is_hidden(at));
}

#[test]
fn device_offsets_are_rounded_on_save() {
    let mut s = Settings::default();
    s.timing.device_offsets.insert("pipewire:a".into(), 12.4);
    round_for_save(&mut s);
    assert_eq!(s.timing.device_offsets["pipewire:a"], 12.0);
}

/// Without an application of its own at Discord the status has nothing to show.
#[test]
fn the_discord_status_cannot_be_changed_until_it_works() {
    let settings = Settings::default();
    let (rows, _) = with_displays();
    let screen = opened(&rows, &settings);
    assert_eq!(
        screen.is_disabled(index(Row::DiscordPresence)),
        !crate::discord::registered()
    );
}
