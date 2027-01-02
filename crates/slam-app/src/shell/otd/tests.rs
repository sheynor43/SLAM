use super::*;
use crate::settings::Settings as AppSettings;
use crate::shell::rows::{Rows, SECTIONS, group_keys};
use slam_otd::model::parse_tablets;
use slam_otd::{AppInfo, Snapshot};

fn result(sample: &str) -> serde_json::Value {
    serde_json::from_str::<serde_json::Value>(sample).unwrap()["result"].clone()
}

fn snapshot() -> Box<Snapshot> {
    Box::new(Snapshot {
        app: AppInfo::from_value(&result(include_str!(
            "../../../../slam-otd/tests/data/get_application_info.json"
        )))
        .unwrap(),
        tablets: parse_tablets(&result(include_str!(
            "../../../../slam-otd/tests/data/get_tablets_ctl470.json"
        )))
        .unwrap(),
        settings: slam_otd::Settings::from_value(result(include_str!(
            "../../../../slam-otd/tests/data/get_settings.json"
        )))
        .unwrap(),
    })
}

fn screen() -> SettingsScreen {
    let rows = Rows::new(&AppSettings::default());
    SettingsScreen::new(&rows.specs(&AppSettings::default()), SECTIONS)
}

fn ready() -> (OtdSection, SettingsScreen) {
    let mut otd = OtdSection::default();
    otd.take(Event::Snapshot(snapshot()));
    let mut screen = screen();
    otd.refresh(&mut screen);
    (otd, screen)
}

fn shown(screen: &SettingsScreen, row: OtdRow) -> bool {
    !screen.is_hidden(row.index())
}

fn slider(screen: &SettingsScreen, row: OtdRow) -> f64 {
    match screen.widget(row.index()) {
        Some(RowWidget::Slider(s)) => s.value(),
        other => panic!("{row:?} is {other:?}"),
    }
}

fn toggle(screen: &SettingsScreen, row: OtdRow) -> bool {
    match screen.widget(row.index()) {
        Some(RowWidget::Toggle(t)) => t.value(),
        other => panic!("{row:?} is {other:?}"),
    }
}

fn number(screen: &SettingsScreen, row: OtdRow, field: usize) -> f64 {
    match screen.widget(row.index()) {
        Some(RowWidget::Numbers(n)) => f64::from(n.values[field]),
        other => panic!("{row:?} is {other:?}"),
    }
}

fn area(otd: &OtdSection) -> Area {
    otd.draft
        .as_ref()
        .unwrap()
        .profile(0)
        .unwrap()
        .absolute
        .unwrap()
        .tablet
}

fn two_displays() -> Vec<DisplayInfo> {
    vec![
        DisplayInfo {
            name: "A".into(),
            bounds: [0, 0, 1920, 1080],
        },
        DisplayInfo {
            name: "B".into(),
            bounds: [1920, 0, 1920, 1080],
        },
    ]
}

#[test]
fn rows_stand_on_the_tablet_page_after_the_other_rows_and_fit_the_screen() {
    let specs = Rows::new(&AppSettings::default()).specs(&AppSettings::default());
    assert_eq!(
        specs.len(),
        FIRST + OtdRow::ALL.len() + crate::shell::sounds_page::COUNT
    );
    let own = &specs[FIRST..FIRST + OtdRow::ALL.len()];
    assert!(own.iter().all(|s| s.section == TABLET_SECTION));
    assert_eq!(OtdRow::at(FIRST), Some(OtdRow::Device));
    assert_eq!(OtdRow::at(FIRST - 1), None);
    for row in OtdRow::ALL {
        assert_eq!(OtdRow::at(row.index()), Some(row));
    }
    // In mockup order: the unsaved bar under the device, the area editor over its numbers,
    // the filters before the presets.
    assert!(OtdRow::Device.index() < OtdRow::Unsaved.index());
    assert!(OtdRow::Area.index() < OtdRow::TabletSize.index());
    assert!(OtdRow::TabletSize.index() < OtdRow::TabletRotation.index());
    assert!(OtdRow::ParamNumber(5, 11).index() < OtdRow::Chip(0).index());
    assert!(OtdRow::ChipAdd.index() < OtdRow::PresetMini.index());
}

#[test]
fn the_input_section_opens_the_tablet_page_and_the_old_section_is_gone() {
    let specs = Rows::new(&AppSettings::default()).specs(&AppSettings::default());
    let nav = &specs[Row::ConfigureTablet as usize];
    assert_eq!(
        nav.kind,
        RowKind::NavTo {
            page: TABLET_SECTION
        }
    );
    assert_eq!(nav.section, Row::KeyBindings.section());
    let localizer = Localizer::builtin().unwrap();
    let labels = Rows::new(&AppSettings::default()).labels(&localizer);
    assert_eq!(labels.sections.len(), SECTIONS);
    assert!(!labels.sections.iter().any(|s| s == "Tablet"));
    // The page's rows are found by the list's search under the button's section.
    let mut screen = screen();
    assert!(screen.page_section().is_none());
    screen.open_page_at(TABLET_SECTION);
    assert_eq!(screen.page_section(), Some(TABLET_SECTION));
}

#[test]
fn labels_cover_every_row_in_all_languages() {
    let localizer = Localizer::builtin().unwrap();
    for language in slam_ui::i18n::BUILTIN_LANGUAGES.iter().map(|l| l.langid) {
        localizer.set_language(language).unwrap();
        let rows = Rows::new(&AppSettings::default());
        let labels = rows.labels(&localizer);
        assert_eq!(
            labels.rows.len(),
            FIRST + OtdRow::ALL.len() + crate::shell::sounds_page::COUNT
        );
        assert_eq!(labels.sections.len(), SECTIONS);
        for (row, label) in OtdRow::ALL.iter().zip(&labels.rows[FIRST..]) {
            assert!(
                (label.label.is_empty() == (*row == OtdRow::OutputMode))
                    && !label.label.starts_with("settings-"),
                "{language} {row:?}: {:?}",
                label.label
            );
            assert!(!label.button.starts_with("settings-"), "{row:?}");
            assert!(label.options.iter().all(|o| !o.starts_with("settings-")));
            assert_eq!(label.dynamic_label, row.dynamic());
        }
        let modes = &labels.rows[OtdRow::OutputMode.index()].options;
        assert_eq!(modes.len(), mode_options().len());
        let steps = &labels.rows[OtdRow::Steps.index()].label;
        assert_eq!(steps.lines().count(), 3);
        assert!(steps.contains("__"), "{steps}");
        assert_eq!(
            Rows::search_texts(&localizer).len(),
            FIRST + OtdRow::ALL.len() + crate::shell::sounds_page::COUNT
        );
        // The titled groups have names, the untitled ones none.
        for (key, name) in group_keys().iter().zip(&labels.groups) {
            assert_eq!(name.is_empty(), UNTITLED_GROUPS.contains(key), "{key}");
        }
    }
}

#[test]
fn before_any_news_nothing_shows() {
    let mut otd = OtdSection::default();
    let mut screen = screen();
    otd.refresh(&mut screen);
    for row in OtdRow::ALL {
        assert!(!shown(&screen, row), "{row:?}");
    }
}

#[test]
fn no_daemon_and_unsupported_show_the_empty_state_and_failed_a_note() {
    let empty = [OtdRow::Download, OtdRow::Refresh, OtdRow::Steps];
    for (event, hero, other_hero) in [
        (
            Event::NotRunning,
            OtdRow::HeroNotRunning,
            OtdRow::HeroUnsupported,
        ),
        (
            Event::Unsupported {
                version: "0.7.0.0".into(),
            },
            OtdRow::HeroUnsupported,
            OtdRow::HeroNotRunning,
        ),
    ] {
        let mut otd = OtdSection::default();
        otd.take(event);
        let mut screen = screen();
        otd.refresh(&mut screen);
        for row in OtdRow::ALL {
            let expected = row == hero || empty.contains(&row);
            assert_eq!(shown(&screen, row), expected, "{hero:?}: {row:?}");
        }
        assert!(!shown(&screen, other_hero));
        assert!(!shown(&screen, OtdRow::Device));
    }
    let mut otd = OtdSection::default();
    otd.take(Event::Failed("x".into()));
    let mut screen = screen();
    otd.refresh(&mut screen);
    for row in OtdRow::ALL {
        let expected = row == OtdRow::Failed || row == OtdRow::Refresh;
        assert_eq!(shown(&screen, row), expected, "{row:?}");
    }
}

#[test]
fn the_download_button_asks_for_the_site() {
    let mut otd = OtdSection::default();
    otd.take(Event::NotRunning);
    assert_eq!(otd.press(OtdRow::Download), Pressed::Download);
    assert_eq!(otd.press(OtdRow::Refresh), Pressed::Nothing);
}

#[test]
fn the_summary_names_the_tablet_or_says_the_daemon_is_not_running() {
    let (otd, _) = ready();
    assert_eq!(otd.summary(), "Wacom CTL-470");
    let mut off = OtdSection::default();
    off.take(Event::NotRunning);
    assert!(off.summary().starts_with('\n'));
    assert_eq!(OtdSection::default().summary(), "");
    // Asked and not answered yet: the button says it is looking.
    let mut waiting = OtdSection::default();
    waiting.panel_opened();
    assert_eq!(waiting.summary(), "settings-tablet-checking");
}

#[test]
fn a_snapshot_shows_the_connected_tablets_profile() {
    let (otd, screen) = ready();
    assert!(shown(&screen, OtdRow::Device));
    assert!(!shown(&screen, OtdRow::NoTablet));
    assert!(!shown(&screen, OtdRow::Download));
    assert!(!shown(&screen, OtdRow::Unsaved), "no changes yet");
    assert!(screen.dynamic_labels()[OtdRow::Device.index()].starts_with("Wacom CTL-470\n"),);
    // One tablet: "next tablet" is off, refresh on.
    match screen.widget(OtdRow::Device.index()) {
        Some(RowWidget::Slots(s)) => assert_eq!(s.off, 0b01),
        other => panic!("{other:?}"),
    }

    // Absolute mode: the area groups, not the sensitivity.
    for row in [
        OtdRow::OutputMode,
        OtdRow::Area,
        OtdRow::TabletSize,
        OtdRow::TabletMini,
        OtdRow::Display,
        OtdRow::WholeScreen,
        OtdRow::Clipping,
    ] {
        assert!(shown(&screen, row), "{row:?}");
    }
    for row in [OtdRow::RelativeX, OtdRow::SameAxes, OtdRow::ArtistNote] {
        assert!(!shown(&screen, row), "{row:?}");
    }
    assert!(!shown(&screen, OtdRow::NoFilters));
    assert!((number(&screen, OtdRow::TabletSize, 0) - 60.0).abs() < 1e-4);
    assert!((number(&screen, OtdRow::TabletSize, 2) - 21.5).abs() < 0.01);
    assert!((slider(&screen, OtdRow::TabletRotation) + 90.0).abs() < 1e-6);
    // Without a display list the fields are in OTD's own coordinates.
    assert!((number(&screen, OtdRow::DisplaySize, 2) - 2880.0).abs() < 1e-3);
    assert!(toggle(&screen, OtdRow::Clipping));
    assert!(!toggle(&screen, OtdRow::LockAspect));
    match screen.widget(OtdRow::Area.index()) {
        Some(RowWidget::Area(e)) => {
            assert_eq!(e.area.surface, [147.2, 92.0]);
            assert_eq!(e.area.size, [60.0, 43.0]);
            assert_eq!(e.area.rotation_deg, -90.0);
            assert_eq!(e.lock, None);
        }
        other => panic!("{other:?}"),
    }

    // Five filters, each with its summary; the settings of all are there to unfold.
    for f in 0..MAX_FILTERS {
        assert_eq!(shown(&screen, OtdRow::Filter(f as u8)), f < 5, "{f}");
    }
    assert!(matches!(
        screen.widget(OtdRow::Filter(4).index()),
        Some(RowWidget::Filter(f)) if f.toggle.value()
    ));
    let label = &screen.dynamic_labels()[OtdRow::Filter(2).index()];
    let parts: Vec<&str> = label.split('\n').collect();
    assert_eq!(parts[0], "Noise Reduction");
    assert_eq!(parts[1], "settings-tablet-filter-off");
    let first = &screen.dynamic_labels()[OtdRow::Filter(0).index()];
    assert_eq!(
        first.split('\n').count(),
        3,
        "the first carries the counter"
    );
    assert_eq!(label.split('\n').count(), 2);
    let numbers = (0..MAX_PARAMS)
        .filter(|s| shown(&screen, OtdRow::ParamNumber(4, *s as u8)))
        .count();
    let flags = (0..MAX_PARAMS)
        .filter(|s| shown(&screen, OtdRow::ParamFlag(4, *s as u8)))
        .count();
    assert_eq!(
        (numbers, flags),
        (10, 1),
        "Antichatter: PredictionEnabled is a flag"
    );
    assert_eq!(
        &*screen.dynamic_labels()[OtdRow::ParamNumber(4, 0).index()],
        "Latency"
    );
    // The settings follow their filter on the screen.
    assert!(OtdRow::ParamNumber(4, 0).index() > OtdRow::Filter(4).index());
    assert!(OtdRow::ParamNumber(4, 0).index() < OtdRow::Filter(5).index());
    assert_eq!(otd.status, Status::Ready);
}

#[test]
fn edits_go_to_the_draft_and_show_the_unsaved_bar() {
    let (mut otd, mut screen) = ready();
    otd.set_number(OtdRow::TabletSize, 0, 50.0);
    otd.apply(OtdRow::Filter(2), RowValue::Toggle(true));
    otd.refresh(&mut screen);
    assert!(shown(&screen, OtdRow::Unsaved));
    let p = otd.draft.as_ref().unwrap().profile(0).unwrap();
    assert_eq!(p.absolute.unwrap().tablet.width, 50.0);
    assert!(p.filters[2].enabled);
    assert!((number(&screen, OtdRow::TabletSize, 0) - 50.0).abs() < 1e-4);

    otd.press_slot(OtdRow::Unsaved, 0);
    otd.refresh(&mut screen);
    assert_eq!(
        otd.draft.as_ref(),
        Some(&otd.snapshot.as_ref().unwrap().settings)
    );
    assert!(!shown(&screen, OtdRow::Unsaved));
    assert!((number(&screen, OtdRow::TabletSize, 0) - 60.0).abs() < 1e-4);
}

#[test]
fn the_area_editor_and_the_buttons_edit_the_tablet_area() {
    let (mut otd, _) = ready();
    otd.set_tablet_area([40.0, 30.0], [50.0, 40.0]);
    let t = area(&otd);
    assert_eq!(
        ([t.width, t.height, t.x, t.y], t.rotation),
        ([40.0, 30.0, 50.0, 40.0], -90.0)
    );
    otd.press_slot(OtdRow::TabletMini, 1);
    let t = area(&otd);
    assert_eq!((t.x, t.y), (147.2 / 2.0, 46.0));
    otd.press_slot(OtdRow::TabletMini, 0);
    let t = area(&otd);
    assert_eq!((t.width, t.height), (147.2, 92.0));
    // Locked to the display's proportions, the full area is the biggest that fits.
    otd.apply(OtdRow::LockAspect, RowValue::Toggle(true));
    otd.press_slot(OtdRow::TabletMini, 0);
    let t = area(&otd);
    assert!((t.width / t.height - 16.0 / 9.0).abs() < 1e-3, "{t:?}");
    assert!(t.width <= 147.2 && t.height <= 92.0);
}

#[test]
fn locked_aspect_ratio_keeps_the_display_ratio() {
    let (mut otd, _) = ready();
    otd.apply(OtdRow::LockAspect, RowValue::Toggle(true));
    otd.set_number(OtdRow::TabletSize, 0, 64.0);
    let t = area(&otd);
    assert_eq!(t.width, 64.0);
    assert!((t.height - 36.0).abs() < 1e-4, "1920×1080: {}", t.height);
    // The editor drags a corner with the same ratio.
    let (_, mut screen) = ready();
    otd.refresh(&mut screen);
    match screen.widget(OtdRow::Area.index()) {
        Some(RowWidget::Area(e)) => assert!((e.lock.unwrap() - 16.0 / 9.0).abs() < 1e-3),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_screen_area_is_by_display_and_otd_gets_the_absolute_centre() {
    let (mut otd, mut screen) = ready();
    otd.set_displays(two_displays());
    otd.refresh(&mut screen);
    // The snapshot's screen area is on the second display (its centre is at x 2880).
    assert_eq!(otd.display_choice, 1);
    // It covers that display exactly: whole screen, the fields hidden until it is turned off.
    assert!(otd.whole);
    assert!(!shown(&screen, OtdRow::DisplaySize));
    otd.apply(OtdRow::WholeScreen, RowValue::Toggle(false));
    otd.refresh(&mut screen);
    let row = OtdRow::DisplaySize;
    assert!((number(&screen, row, 2) - (2880.0 - 1920.0)).abs() < 1e-3);
    // Typing the centre X on the display writes the absolute one.
    otd.set_number(row, 2, 500.0);
    let d = otd
        .draft
        .as_ref()
        .unwrap()
        .profile(0)
        .unwrap()
        .absolute
        .unwrap()
        .display;
    assert_eq!(d.x, 2420.0);
    // The dropdown lists the displays and "all".
    otd.refresh(&mut screen);
    match screen.widget(OtdRow::Display.index()) {
        Some(RowWidget::Dropdown(d)) => assert_eq!((d.count(), d.selected()), (3, 1)),
        other => panic!("{other:?}"),
    }
    // Whole screen covers the display shown, and the fields hide.
    otd.apply(OtdRow::WholeScreen, RowValue::Toggle(true));
    otd.refresh(&mut screen);
    let d = otd
        .draft
        .as_ref()
        .unwrap()
        .profile(0)
        .unwrap()
        .absolute
        .unwrap()
        .display;
    assert!(screens::is_whole(&d, [1920, 0, 1920, 1080]));
    assert!(toggle(&screen, OtdRow::WholeScreen));
    assert!(!shown(&screen, OtdRow::DisplaySize));
    // Another display: the area follows while the toggle is on.
    otd.apply(OtdRow::Display, RowValue::Choice(0));
    let d = otd
        .draft
        .as_ref()
        .unwrap()
        .profile(0)
        .unwrap()
        .absolute
        .unwrap()
        .display;
    assert!(screens::is_whole(&d, [0, 0, 1920, 1080]));
    // Off: the fields come back with the same area.
    otd.apply(OtdRow::WholeScreen, RowValue::Toggle(false));
    otd.refresh(&mut screen);
    assert!(shown(&screen, OtdRow::DisplaySize));
    assert!((number(&screen, OtdRow::DisplaySize, 2) - 960.0).abs() < 1e-3);
    // The centre button puts the area's centre in the middle of the display.
    otd.apply(OtdRow::Display, RowValue::Choice(1));
    otd.set_number(OtdRow::DisplaySize, 2, 100.0);
    otd.press_slot(OtdRow::DisplayMini, 0);
    let d = otd
        .draft
        .as_ref()
        .unwrap()
        .profile(0)
        .unwrap()
        .absolute
        .unwrap()
        .display;
    assert_eq!((d.x, d.y), (2880.0, 540.0));
}

#[test]
fn the_display_follows_a_list_that_arrives_late_and_all_is_the_fallback() {
    let (mut otd, _) = ready();
    // No display holds the centre (x 2880): "all".
    otd.set_displays(vec![DisplayInfo {
        name: "A".into(),
        bounds: [0, 0, 1920, 1080],
    }]);
    assert_eq!(otd.display_choice, 1);
    otd.set_displays(two_displays());
    assert_eq!(otd.display_choice, 1);
}

#[test]
fn turning_a_filter_on_shows_its_settings_with_their_types() {
    let (mut otd, mut screen) = ready();
    // NoiseReduction: Samples (int), DistanceThreshold (float).
    otd.apply(OtdRow::Filter(2), RowValue::Toggle(true));
    otd.refresh(&mut screen);
    assert!(shown(&screen, OtdRow::ParamNumber(2, 0)));
    assert!(shown(&screen, OtdRow::ParamNumber(2, 1)));
    assert!(!shown(&screen, OtdRow::ParamNumber(2, 2)));
    assert!((slider(&screen, OtdRow::ParamNumber(2, 0)) - 10.0).abs() < 1e-9);
    otd.apply(OtdRow::ParamNumber(2, 0), RowValue::Slider(4.4));
    otd.apply(
        OtdRow::ParamNumber(2, 1),
        RowValue::Slider(0.30000000000000004),
    );
    let draft = otd.draft.as_ref().unwrap().as_value();
    let settings = &draft["Profiles"][0]["Filters"][2]["Settings"];
    assert_eq!(settings[0]["Value"].to_string(), "4");
    assert_eq!(settings[1]["Value"].to_string(), "0.3");
    // Off again: the values stay in the draft.
    otd.apply(OtdRow::Filter(2), RowValue::Toggle(false));
    otd.refresh(&mut screen);
    assert_eq!(
        otd.draft.as_ref().unwrap().as_value()["Profiles"][0]["Filters"][2]["Settings"][0]["Value"]
            .to_string(),
        "4"
    );
}

#[test]
fn edits_are_locked_while_a_command_is_in_flight() {
    let (mut otd, mut screen) = ready();
    otd.apply(OtdRow::Clipping, RowValue::Toggle(false));
    // A worker whose daemon never answers.
    otd.service = Some(OtdService::spawn_with(|| Ok(Stuck)).unwrap());
    otd.press_slot(OtdRow::Unsaved, 1);
    otd.refresh(&mut screen);
    assert!(screen.is_disabled(OtdRow::Clipping.index()));
    assert!(screen.is_disabled(OtdRow::Filter(4).index()));
    assert!(screen.is_disabled(OtdRow::Refresh.index()));
    match screen.widget(OtdRow::Unsaved.index()) {
        Some(RowWidget::Slots(s)) => assert_eq!(s.off, 0b11, "save and revert wait"),
        other => panic!("{other:?}"),
    }
    // Given up after the timeout: the editing comes back, with the error note.
    assert!(!otd.poll(1));
    assert!(otd.poll(1 + WORKER_TIMEOUT_NS + 1));
    assert!(otd.service.is_none());
    otd.refresh(&mut screen);
    assert!(shown(&screen, OtdRow::Failed));
    assert!(!screen.is_disabled(OtdRow::Clipping.index()));
    match screen.widget(OtdRow::Unsaved.index()) {
        Some(RowWidget::Slots(s)) => assert_eq!(s.off, 0),
        other => panic!("{other:?}"),
    }
}

#[test]
fn unchanged_names_keep_their_generation() {
    let (mut otd, mut screen) = ready();
    let generation = screen.dynamic_generation();
    otd.refresh(&mut screen);
    assert_eq!(screen.dynamic_generation(), generation);
}

#[test]
fn switching_to_relative_mode_swaps_the_rows_and_ties_the_axes() {
    let (mut otd, mut screen) = ready();
    let relative = mode_options()
        .iter()
        .position(|m| *m == RELATIVE_MODE)
        .unwrap();
    otd.apply(OtdRow::OutputMode, RowValue::Choice(relative));
    otd.refresh(&mut screen);
    assert!(!shown(&screen, OtdRow::Area));
    assert!(!shown(&screen, OtdRow::TabletSize));
    assert!(!shown(&screen, OtdRow::Clipping));
    assert!(shown(&screen, OtdRow::RelativeX));
    assert!(shown(&screen, OtdRow::SameAxes));
    assert!((slider(&screen, OtdRow::RelativeX) - 15.0).abs() < 1e-6);
    let sens = |otd: &OtdSection| {
        let r = otd
            .draft
            .as_ref()
            .unwrap()
            .profile(0)
            .unwrap()
            .relative
            .unwrap();
        (r.x_sensitivity, r.y_sensitivity)
    };
    // The axes are the same in the snapshot or not: the toggle shows it.
    let (x, y) = sens(&otd);
    assert_eq!(otd.same_axes, x == y);
    otd.apply(OtdRow::SameAxes, RowValue::Toggle(true));
    assert_eq!(sens(&otd).0, sens(&otd).1);
    otd.apply(OtdRow::RelativeY, RowValue::Slider(22.0));
    assert_eq!(sens(&otd), (22.0, 22.0));
    otd.apply(OtdRow::SameAxes, RowValue::Toggle(false));
    otd.apply(OtdRow::RelativeX, RowValue::Slider(5.0));
    assert_eq!(sens(&otd), (5.0, 22.0));
    // Another mode keeps the mode when the choice is not a built-in one.
    otd.apply(OtdRow::OutputMode, RowValue::Choice(mode_options().len()));
    assert_eq!(
        otd.draft.as_ref().unwrap().profile(0).unwrap().output_mode,
        RELATIVE_MODE
    );
}

#[test]
fn the_artist_note_shows_in_artist_mode_only() {
    let mode = mode_options().iter().position(|m| *m == LINUX_ARTIST_MODE);
    let Some(mode) = mode else {
        return;
    };
    let (mut otd, mut screen) = ready();
    assert!(!shown(&screen, OtdRow::ArtistNote));
    otd.apply(OtdRow::OutputMode, RowValue::Choice(mode));
    otd.refresh(&mut screen);
    assert!(shown(&screen, OtdRow::ArtistNote));
    assert!(shown(&screen, OtdRow::Area));
}

#[test]
fn a_tablet_without_a_profile_says_so() {
    let mut snap = snapshot();
    snap.tablets[0].name = "Unknown Tablet".into();
    let mut otd = OtdSection::default();
    otd.take(Event::Snapshot(snap));
    let mut screen = screen();
    otd.refresh(&mut screen);
    assert!(shown(&screen, OtdRow::NoTablet));
    assert!(shown(&screen, OtdRow::Refresh));
    assert!(!shown(&screen, OtdRow::Area));
    assert!(!shown(&screen, OtdRow::Unsaved));
}

#[test]
fn a_failed_apply_keeps_the_draft() {
    let (mut otd, mut screen) = ready();
    otd.apply(OtdRow::Clipping, RowValue::Toggle(false));
    otd.take(Event::Failed("pipe closed".into()));
    otd.refresh(&mut screen);
    assert!(shown(&screen, OtdRow::Failed));
    assert!(shown(&screen, OtdRow::Clipping));
    assert!(!toggle(&screen, OtdRow::Clipping));
    assert!(shown(&screen, OtdRow::Unsaved));
    // A daemon gone hides the editing.
    otd.take(Event::NotRunning);
    otd.refresh(&mut screen);
    assert!(!shown(&screen, OtdRow::Clipping));
}

#[test]
fn param_ranges_cover_the_value() {
    assert_eq!(param_range(&SettingValue::Float(0.5)), (0.0, 1.0, 0.01));
    assert_eq!(param_range(&SettingValue::Int(10)), (0.0, 1000.0, 1.0));
    assert_eq!(param_range(&SettingValue::Int(3)), (0.0, 1000.0, 1.0));
    assert_eq!(param_range(&SettingValue::Float(5.0)), (0.0, 1000.0, 0.1));
    assert_eq!(
        param_range(&SettingValue::Float(-2.0)),
        (-1000.0, 1000.0, 0.1)
    );
    assert_eq!(
        param_range(&SettingValue::Float(150.0)),
        (0.0, 10000.0, 1.0)
    );
}

/// A daemon connection that takes every write and never answers a read.
struct Stuck;

impl std::io::Read for Stuck {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        loop {
            std::thread::park();
        }
    }
}

impl std::io::Write for Stuck {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The latency setting of the Antichatter filter (filter 4, setting 0) is 18.0.
fn latency() -> OtdRow {
    OtdRow::ParamNumber(4, 0)
}

#[test]
fn typed_filter_values_stay_exact_and_may_exceed_the_range() {
    let (mut otd, mut screen) = ready();
    // Antichatter is on, so its settings show.
    otd.refresh(&mut screen);
    assert!((slider(&screen, latency()) - 18.0).abs() < 1e-9);
    let row = latency().index();
    for typed in [18.0, 1000.0, 2500.5] {
        otd.apply(latency(), RowValue::Slider(typed));
        otd.refresh(&mut screen);
        assert!((slider(&screen, latency()) - typed).abs() < 1e-9, "{typed}");
        let p = otd.draft.as_ref().unwrap().profile(0).unwrap();
        assert_eq!(p.filters[4].settings[0].value, SettingValue::Float(typed));
    }
    assert!(matches!(screen.widget(row), Some(RowWidget::Slider(s)) if s.is_free()));
}

#[test]
fn a_preset_round_trips_through_its_file() {
    let dir = std::env::temp_dir().join(format!("slam-otd-presets-{}", std::process::id()));
    let path = presets::file_in(&dir);
    assert!(presets::read(&path).is_empty());
    let snap = snapshot();
    let list = vec![
        Preset {
            name: "Preset 1".into(),
            profile: snap.settings.profile_preset(0).unwrap(),
        },
        Preset {
            name: "Smooth".into(),
            profile: snap.settings.profile_preset(1).unwrap(),
        },
    ];
    presets::write(&path, &list).unwrap();
    assert_eq!(presets::read(&path), list);
    std::fs::write(&path, b"not json").unwrap();
    assert!(presets::read(&path).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn auto_names_skip_taken_ones() {
    let mk = |n: &str| Preset {
        name: n.into(),
        profile: serde_json::Value::Null,
    };
    assert_eq!(presets::auto_name(&[], None), "Preset 1");
    assert_eq!(
        presets::auto_name(&[mk("Preset 1"), mk("x")], None),
        "Preset 2"
    );
    assert_eq!(presets::auto_name(&[mk("Preset 2")], None), "Preset 1");
}

#[test]
fn tablet_names_follow_the_language_but_saved_names_and_settings_do_not() {
    let (mut otd, _) = ready();
    let loc = Arc::new(Localizer::builtin().unwrap());
    loc.set_language("zh-CN").unwrap();
    otd.set_text_sources(Arc::clone(&loc), None);
    let profile = otd.profile().unwrap().1;
    assert!(otd.names[OtdRow::Filter(2).index()].starts_with("降噪\n"));
    assert_eq!(&*otd.names[OtdRow::ParamNumber(2, 0).index()], "采样数");
    assert_eq!(otd.filter_words("ExternalPlugin"), "External Plugin");
    otd.press(OtdRow::ChipAdd);
    otd.press(OtdRow::ChipAdd);
    assert_eq!(otd.presets[1].name, "预设 2");
    loc.set_language("ru").unwrap();
    otd.set_text_sources(loc, None);
    assert!(otd.names[OtdRow::Filter(2).index()].starts_with("Подавление шума\n"));
    assert_eq!(&*otd.names[OtdRow::Chip(0).index()], "预设 1");
    assert_eq!(otd.profile().unwrap().1.filters, profile.filters);
}

#[test]
fn presets_save_apply_and_delete_through_the_draft() {
    let (mut otd, mut screen) = ready();
    assert!(!shown(&screen, OtdRow::PresetMini));
    assert!(!shown(&screen, OtdRow::Chip(0)));
    assert!(shown(&screen, OtdRow::ChipAdd));
    otd.press(OtdRow::ChipAdd);
    otd.refresh(&mut screen);
    assert_eq!(otd.presets.len(), 1);
    assert_eq!(otd.presets[0].name, "Preset 1");
    assert!(shown(&screen, OtdRow::PresetMini));
    assert!(shown(&screen, OtdRow::Chip(0)));
    assert!(!shown(&screen, OtdRow::Chip(1)));
    assert_eq!(&*otd.names[OtdRow::Chip(0).index()], "Preset 1");
    assert_eq!(
        screen.widget(OtdRow::Chip(0).index()),
        Some(&RowWidget::Chip(true))
    );
    // Saving a preset does not touch the draft.
    assert!(!otd.dirty);

    otd.set_number(OtdRow::TabletSize, 0, 50.0);
    otd.apply(latency(), RowValue::Slider(33.0));
    otd.press_slot(OtdRow::PresetMini, 0);
    otd.refresh(&mut screen);
    let p = otd.draft.as_ref().unwrap().profile(0).unwrap();
    assert_eq!(p.absolute.unwrap().tablet.width, 60.0);
    assert_eq!(p.filters[4].settings[0].value, SettingValue::Float(18.0));
    // Loaded into the draft, not sent: it waits for Save.
    assert!(otd.dirty);
    assert!(shown(&screen, OtdRow::Unsaved));

    otd.press_slot(OtdRow::PresetMini, 1);
    otd.refresh(&mut screen);
    assert!(otd.presets.is_empty());
    assert!(!shown(&screen, OtdRow::PresetMini));
}

#[test]
fn a_preset_with_filters_the_profile_lacks_applies_the_rest() {
    let (mut otd, mut screen) = ready();
    // A preset with a filter the profile does not have, and a new area.
    let mut profile = otd
        .snapshot
        .as_ref()
        .unwrap()
        .settings
        .profile_preset(0)
        .unwrap();
    profile["Filters"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"Path": "Gone.Filter", "Settings": [], "Enable": true}));
    profile["AbsoluteModeSettings"]["Tablet"]["Width"] = serde_json::json!(40.0);
    otd.presets.push(Preset {
        name: "Odd".into(),
        profile,
    });
    otd.press_slot(OtdRow::PresetMini, 0);
    otd.refresh(&mut screen);
    let p = otd.draft.as_ref().unwrap().profile(0).unwrap();
    assert_eq!(p.filters.len(), 5);
    assert_eq!(p.absolute.unwrap().tablet.width, 40.0);
    assert!(otd.dirty);
}

#[test]
fn the_search_finds_the_configure_tablet_button() {
    let localizer = Localizer::builtin().unwrap();
    for (language, word) in [("en", "configure tablet"), ("ru", "настроить планшет")]
    {
        localizer.set_language(language).unwrap();
        let texts = Rows::search_texts(&localizer);
        let at = Row::ConfigureTablet as usize;
        assert!(texts[at].contains(word), "{language}: {:?}", texts[at]);
        // The other language finds it as well.
        let other = if language == "en" {
            "настроить"
        } else {
            "configure"
        };
        assert!(texts[at].contains(other));
    }
}

#[test]
fn the_tablet_button_reports_an_empty_tablet_list() {
    let localizer = Arc::new(Localizer::builtin().unwrap());
    let mut otd = OtdSection::default();
    otd.set_text_sources(Arc::clone(&localizer), None);
    otd.demo(Demo::Connected);
    assert!(!otd.summary().is_empty());
    otd.demo(Demo::NoTablet);
    assert_eq!(otd.summary(), "No tablet connected");
    localizer.set_language("ru").unwrap();
    assert_eq!(otd.summary(), "Планшет не подключён");
    otd.demo(Demo::NotRunning);
    assert_eq!(otd.summary(), "\nOpenTabletDriver не запущен");
}

#[test]
fn camel_case_names_are_split_into_words() {
    for (name, words) in [
        (
            "RadialFollowSmoothingScreenSpace",
            "Radial Follow Smoothing Screen Space",
        ),
        ("PredictionOffsetY", "Prediction Offset Y"),
        ("HTTPServer", "HTTP Server"),
        ("Latency", "Latency"),
        ("Samples2Use", "Samples2 Use"),
        ("", ""),
        ("already split", "already split"),
    ] {
        assert_eq!(split_words(name), words, "{name}");
    }
}

#[test]
#[ignore = "requires a running OpenTabletDriver daemon and an absolute-mode tablet"]
fn live_tablet_page_maps_the_pointer_through_the_connected_profile() {
    use crate::shell::{ShellSnapshot, ShellState};
    use slam_input::PointerWatch;
    use slam_ui::theme::Theme;
    use std::time::{Duration, Instant};

    // Read the real profile without applying any changes or loading local presets.
    let pointer = PointerWatch::default();
    let mut shell =
        ShellState::new(Theme::default(), 1920.0, 1080.0, 1.0).with_pointer(pointer.clone());
    shell.otd.enabled = true;
    shell.otd.presets_path = None;
    let mut snapshot = ShellSnapshot::default();
    let start = Instant::now();
    shell.open_settings(0);
    while !shell.tablet_daemon_answered() {
        assert!(start.elapsed() < Duration::from_secs(20));
        shell.tick(start.elapsed().as_nanos() as u64, &[], &mut snapshot);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(shell.otd.status, Status::Ready);
    let areas = shell.otd.applied_absolute().expect("absolute tablet");
    let screen = &mut shell.panel.as_mut().unwrap().screen;
    screen.open_page_at(TABLET_SECTION);
    assert!(shown(screen, OtdRow::Device));
    assert!(shown(screen, OtdRow::Area));

    // The same window-local cursor after a display rearrangement.
    let origin = [
        areas.display.x.floor() as i32,
        areas.display.y.floor() as i32,
    ];
    pointer.record_move(
        areas.display.x - origin[0] as f32,
        areas.display.y - origin[1] as f32,
    );
    let mut read_pen = |offset| {
        pointer.record_origin(offset);
        shell.tick(start.elapsed().as_nanos() as u64, &[], &mut snapshot);
        match shell
            .settings_screen()
            .unwrap()
            .widget(OtdRow::Area.index())
        {
            Some(RowWidget::Area(editor)) => editor.pen,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(read_pen(None), None);
    let pen = read_pen(Some(origin)).expect("visible pen at the centre");
    assert!((pen[0] - areas.tablet.x).abs() < 1e-3);
    assert!((pen[1] - areas.tablet.y).abs() < 1e-3);
    assert_eq!(
        read_pen(Some([
            origin[0] + areas.display.width.ceil() as i32,
            origin[1]
        ])),
        None
    );
}

#[test]
fn the_pen_follows_the_cursor_inside_the_screen_area_in_absolute_modes_only() {
    let (mut otd, mut screen) = ready();
    let pen = |screen: &SettingsScreen| match screen.widget(OtdRow::Area.index()) {
        Some(RowWidget::Area(e)) => e.pen,
        other => panic!("{other:?}"),
    };
    assert_eq!(pen(&screen), None);
    let a = otd
        .draft
        .as_ref()
        .unwrap()
        .profile(0)
        .unwrap()
        .absolute
        .unwrap();
    // The cursor in the middle of the screen area: the middle of the tablet area.
    otd.update_pen(Some([a.display.x, a.display.y]), &mut screen);
    let at = pen(&screen).expect("the pen shows");
    assert!((at[0] - a.tablet.x).abs() < 1e-3 && (at[1] - a.tablet.y).abs() < 1e-3);
    // Outside it: gone.
    otd.update_pen(
        Some([a.display.x + a.display.width, a.display.y]),
        &mut screen,
    );
    assert_eq!(pen(&screen), None);
    otd.update_pen(None, &mut screen);
    assert_eq!(pen(&screen), None);
    // Relative mode has no pen.
    let relative = mode_options()
        .iter()
        .position(|m| *m == RELATIVE_MODE)
        .unwrap();
    otd.apply(OtdRow::OutputMode, RowValue::Choice(relative));
    otd.refresh(&mut screen);
    otd.update_pen(Some([a.display.x, a.display.y]), &mut screen);
    assert_eq!(pen(&screen), None);
}

#[test]
fn the_pen_is_worked_out_through_the_applied_areas_not_the_draft() {
    let (mut otd, mut screen) = ready();
    let applied = otd.snapshot.as_ref().unwrap().settings.profile(0).unwrap();
    let a = applied.absolute.unwrap();
    let pen = |screen: &SettingsScreen| match screen.widget(OtdRow::Area.index()) {
        Some(RowWidget::Area(e)) => e.pen,
        other => panic!("{other:?}"),
    };
    // An edit that is not saved moves the draft's area, not the pen's map.
    otd.set_tablet_area([30.0, 20.0], [100.0, 60.0]);
    otd.refresh(&mut screen);
    otd.update_pen(Some([a.display.x, a.display.y]), &mut screen);
    let at = pen(&screen).expect("the pen shows");
    assert!(
        (at[0] - a.tablet.x).abs() < 1e-3 && (at[1] - a.tablet.y).abs() < 1e-3,
        "{at:?}"
    );
}

#[test]
fn the_cursor_on_the_desktop_needs_both_the_pointer_and_the_windows_place() {
    assert_eq!(
        super::desktop_cursor(Some([10.5, 20.0]), Some([1920, -40])),
        Some([1930.5, -20.0])
    );
    // A fullscreen window on the primary display: its origin is the display's.
    assert_eq!(
        super::desktop_cursor(Some([960.0, 540.0]), Some([0, 0])),
        Some([960.0, 540.0])
    );
    assert_eq!(super::desktop_cursor(None, Some([0, 0])), None);
    assert_eq!(super::desktop_cursor(Some([1.0, 1.0]), None), None);
}
