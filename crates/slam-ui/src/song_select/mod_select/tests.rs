use super::*;
use crate::widgets::EditKey;
use SongSelectInput as I;

const COLUMNS: ModColumns = [
    &["EZ", "NF", "HT", "DC"],
    &["HR", "SD", "PF", "DT", "NC", "HD", "TC"],
    &["AT", "RX"],
    &["DA", "CL"],
    &[],
    &[],
    &[],
    &[],
    &[],
    &[],
];

fn layout_at(width: f32, height: f32) -> ModSelectLayout {
    let mut layout = ModSelectLayout::new(width, height, &Theme::default());
    layout.place(column_counts(&COLUMNS));
    layout
}

fn layout() -> ModSelectLayout {
    layout_at(1280.0, 720.0)
}

fn open_panel() -> ModSelect {
    let mut panel = ModSelect::new(COLUMNS);
    panel.open();
    panel
}

fn toggle(column: usize, index: usize) -> Option<ModSelectAction> {
    Some(ModSelectAction::Toggle { column, index })
}

/// The layout as the panel's content has it.
fn at(panel: &ModSelect, l: &ModSelectLayout) -> ModSelectLayout {
    l.arranged(panel.flow())
}

fn centre(r: Rect) -> (f32, f32) {
    let [x, y] = r.centre();
    (x, y)
}

fn tile(panel: &ModSelect, l: &ModSelectLayout, column: usize, index: usize) -> Rect {
    at(panel, l)
        .tile_rect(column, index, panel.flow())
        .expect("tile shown")
}

fn number_row() -> SettingRow {
    SettingRow {
        label: "speed",
        suffix: "x",
        kind: SettingRowKind::Number {
            value: 1.5,
            min: 1.01,
            max: 2.0,
            step: 0.01,
            decimals: 2,
            unset: false,
        },
    }
}

fn toggle_row() -> SettingRow {
    SettingRow {
        label: "pitch",
        suffix: "",
        kind: SettingRowKind::Toggle { value: false },
    }
}

#[test]
fn hotkeys_toggle_by_index_among_the_column() {
    let mut panel = open_panel();
    let l = layout();
    let key = |column, index| I::ModHotkey { column, index };
    assert_eq!(panel.input(key(0, 0), &l), toggle(0, 0));
    assert_eq!(panel.input(key(1, 6), &l), toggle(1, 6));
    // Past the column's mods, and columns without hotkeys.
    assert_eq!(panel.input(key(0, 4), &l), None);
    assert_eq!(panel.input(key(3, 0), &l), None);
}

#[test]
fn close_keys_close_and_backspace_deselects() {
    let l = layout();
    for close in [I::Back, I::Activate, I::ToggleMods] {
        let mut panel = open_panel();
        assert_eq!(panel.input(close, &l), None);
        assert!(!panel.is_open(), "{close:?}");
    }
    let mut panel = open_panel();
    assert_eq!(
        panel.input(I::DeselectMods, &l),
        Some(ModSelectAction::DeselectAll)
    );
    assert!(panel.is_open());
}

#[test]
fn a_window_too_narrow_for_the_panel_draws_it_smaller() {
    let theme = |ui_scale: f32| Theme::new(Default::default(), ui_scale);
    let at = |width: f32, ui_scale: f32| {
        let mut layout = ModSelectLayout::new(width, 1080.0, &theme(ui_scale));
        layout.place([4, 7, 3, 3, 0, 0, 0, 0, 0, 0]);
        layout
    };
    // Wide enough at 0.8: as large as the menu scale has it.
    let small = at(1920.0, 0.8);
    assert!((small.scale - theme(0.8).scale(1080.0)).abs() < 1e-4);
    // At 1 the columns would not stand side by side: the same picture as at 0.8.
    let whole = at(1920.0, 1.0);
    assert!((whole.scale - small.scale).abs() < 1e-4);
    assert_eq!((whole.cells(1), small.cells(1)), (2, 2));
    // It stops shrinking somewhere and still stays inside the window.
    let narrow = at(1024.0, 1.0);
    let least = theme(1.0).scale(1080.0) * ModMock::LEAST_FIT;
    assert!((narrow.scale - least).abs() < 1e-4);
    let last = narrow.column_room(3);
    assert!(last.x + last.width <= 1024.0);
}

#[test]
fn the_columns_stand_right_of_the_presets_inside_the_window() {
    for (w, h) in [
        (1280.0, 720.0),
        (1920.0, 1080.0),
        (2560.0, 1080.0),
        (1024.0, 768.0),
    ] {
        let l = layout_at(w, h);
        let presets = l.column_room(PRESETS_COLUMN);
        assert!(presets.x >= 0.0, "{w}x{h}");
        let mut right = presets.x + presets.width;
        for column in 0..MAX_COLUMNS {
            if !l.is_shown(column) {
                continue;
            }
            let room = l.column_room(column);
            assert!(room.x > right, "{w}x{h} column {column} overlaps");
            right = room.x + room.width;
            assert!(right <= w + 0.01, "{w}x{h} column {column} past the window");
        }
        // The empty fun column is not shown; the rest are.
        assert!(!l.is_shown(4));
        assert!((0..4).all(|c| l.is_shown(c)));
        // Under the title row, above the bottom row.
        assert!(presets.y >= l.title.y + l.title.height, "{w}x{h}");
        assert!(presets.y + presets.height <= l.deselect.y, "{w}x{h}");
        assert!(l.deselect.y + l.deselect.height <= h, "{w}x{h}");
    }
}

#[test]
fn a_wide_window_keeps_the_columns_at_their_widest_and_centred() {
    let l = layout_at(3840.0, 1080.0);
    let presets = l.column_room(PRESETS_COLUMN);
    let last = l.column_room(3);
    let left = presets.x;
    let right = 3840.0 - (last.x + last.width);
    assert!((left - right).abs() < 1.0, "{left} {right}");
    assert!(l.column_width <= Theme::default().mod_mock.column_max * l.scale + 0.01);
}

#[test]
fn a_long_column_stands_two_tiles_wide_and_a_narrow_window_one() {
    let panel = open_panel();
    let l = layout_at(1920.0, 1080.0);
    // Seven mods in the increase column: two side by side; four reductions: one.
    assert_eq!((l.cells(1), l.cells(0)), (2, 1));
    let (a, b, c) = (
        tile(&panel, &l, 1, 0),
        tile(&panel, &l, 1, 1),
        tile(&panel, &l, 1, 2),
    );
    assert_eq!(a.y, b.y);
    assert!((b.x - (a.x + a.width) - l.mock.cell_gap * l.scale).abs() < 0.01);
    assert!((c.y - (a.y + a.height) - l.mock.tile_gap * l.scale).abs() < 0.01);
    assert!((a.height - l.mock.tile_height * l.scale).abs() < 0.01);
    // At 4:3 and in a small window every column is one tile wide, and none overlap.
    for (w, h) in [(1440.0, 1080.0), (1024.0, 768.0), (800.0, 600.0)] {
        let l = layout_at(w, h);
        assert!((0..4).all(|c| l.cells(c) == 1), "{w}x{h}");
        for c in 1..4 {
            let (left, right) = (l.column_room(c - 1), l.column_room(c));
            assert!(left.x + left.width < right.x, "{w}x{h} column {c}");
        }
    }
}

#[test]
fn the_panel_is_as_high_as_its_content_and_stands_still_with_open_settings() {
    let mut panel = open_panel();
    let l = layout_at(1920.0, 1080.0);
    let at = l.arranged(panel.flow());
    assert!(at.panel.y > l.panel.y, "the panel stands lower");
    // The tallest column ends just above the bottom row.
    let increase = at.column_rect(1, panel.flow());
    assert!(
        (increase.y + increase.height - at.column_room(1).y - at.column_room(1).height).abs()
            < 0.01
    );
    // Searching does not move it.
    panel.input(I::Find, &l);
    panel.input(I::Type('z'), &l);
    assert_eq!(l.lift(panel.flow()), l.lift(open_panel().flow()));
    // Nor do a mod's settings (ADR-0323), beside any tile of the page.
    for (column, index) in [(0, 0), (1, 0), (1, 6), (2, 0), (3, 0)] {
        let mut panel = open_panel();
        panel.set_setting_rows(&[number_row(); 6]);
        let before = tile(&panel, &l, column, index);
        panel.open_settings(column, index);
        let open = l.arranged(panel.flow());
        assert_eq!(open.panel, at.panel, "{column} {index}");
        assert_eq!(tile(&panel, &l, column, index), before);
    }
}

#[test]
fn an_incompatible_tile_is_marked_and_keeps_its_height() {
    let l = layout();
    let mut panel = open_panel();
    let before = tile(&panel, &l, 0, 0).height;
    // EZ cannot go with the active HR.
    let mut blockers = [0; MAX_COLUMNS];
    blockers[1] = 1;
    panel.set_blockers(0, 0, blockers);
    let snap = panel.snapshot();
    assert_eq!(snap.flow.blocked[0], 1);
    // HR is the first tile of the second column.
    let bit = tile_bit(panel.columns(), 1, 0).unwrap();
    assert_eq!(snap.blockers[0][0], 1 << bit);
    assert_eq!(
        tile(&panel, &l, 0, 0).height,
        before,
        "why is in the tooltip"
    );
    // Free again.
    panel.set_blockers(0, 0, [0; MAX_COLUMNS]);
    assert_eq!(panel.snapshot().flow.blocked[0], 0);
}

#[test]
fn mouse_toggles_the_tile_under_the_cursor_and_hovers() {
    let mut panel = open_panel();
    let l = layout();
    let (x, y) = centre(tile(&panel, &l, 1, 2));
    assert_eq!(panel.input(I::PointerMove { x, y }, &l), None);
    assert_eq!(panel.snapshot().hover, ModHover::Tile(1, 2));
    assert_eq!(panel.input(I::PointerPress { x, y }, &l), toggle(1, 2));
    // Nothing under the pointer.
    assert_eq!(panel.input(I::PointerPress { x: 1.0, y: 1.0 }, &l), None);
    assert_eq!(panel.snapshot().hover, ModHover::None);
}

#[test]
fn flags_are_set_by_the_application() {
    let mut panel = open_panel();
    panel.set_active(1, 3, true);
    panel.set_active(1, 40, true);
    assert!(panel.is_active(1, 3));
    assert_eq!(panel.active_flags(), [0, 1 << 3, 0, 0, 0, 0, 0, 0, 0, 0]);
    panel.set_active(1, 3, false);
    assert!(!panel.is_active(1, 3));
}

#[test]
fn the_gear_right_click_and_tab_ask_for_a_mods_settings() {
    let l = layout();
    let mut panel = open_panel();
    panel.set_configurable(1, 3, true);
    let dt = tile(&panel, &l, 1, 3);
    let (x, y) = centre(l.gear_rect(&dt));
    panel.input(I::PointerMove { x, y }, &l);
    assert_eq!(panel.snapshot().hover, ModHover::Gear(1, 3));
    let settings = Some(ModSelectAction::Settings {
        column: 1,
        index: 3,
    });
    assert_eq!(panel.input(I::PointerPress { x, y }, &l), settings);
    let (x, y) = centre(dt);
    assert_eq!(panel.input(I::SecondaryPress { x, y }, &l), settings);
    // Tab: the hovered tile with settings.
    panel.input(I::PointerMove { x, y }, &l);
    assert_eq!(panel.input(I::ToggleCustomisation, &l), settings);
    // A tile without settings asks for nothing.
    let (x, y) = centre(tile(&panel, &l, 1, 0));
    assert_eq!(panel.input(I::SecondaryPress { x, y }, &l), None);
}

#[test]
fn tab_without_a_hovered_tile_opens_the_first_active_mod_with_settings() {
    let l = layout();
    let mut panel = open_panel();
    panel.set_configurable(1, 3, true);
    panel.set_configurable(3, 0, true);
    assert_eq!(panel.input(I::ToggleCustomisation, &l), None);
    panel.set_active(3, 0, true);
    assert_eq!(
        panel.input(I::ToggleCustomisation, &l),
        Some(ModSelectAction::Settings {
            column: 3,
            index: 0
        })
    );
}

/// A panel with the settings of the tile `index` of `column` open.
fn with_settings(column: usize, index: usize, rows: &[SettingRow]) -> ModSelect {
    let mut panel = open_panel();
    panel.set_configurable(column, index, true);
    panel.set_active(column, index, true);
    panel.set_setting_rows(rows);
    panel.open_settings(column, index);
    panel
}

#[test]
fn the_settings_stand_beside_their_tile_inside_the_window() {
    for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0), (2560.0, 1440.0)] {
        let l = layout_at(w, h);
        for (column, index) in [(0, 0), (0, 1), (1, 0), (1, 3), (1, 6), (2, 0), (3, 0)] {
            for count in [1, 3, 6] {
                let panel = with_settings(column, index, &[number_row(); 6][..count]);
                let name = format!("{w}x{h} {column}/{index} {count}");
                let shown = at(&panel, &l);
                let place = shown.settings_place(panel.flow()).expect("open");
                let (area, tile) = (place.area, tile(&panel, &l, column, index));
                assert!(area.x >= 0.0 && area.x + area.width <= w, "{name}");
                assert!(area.y >= 0.0, "{name}");
                assert!(area.y + area.height < shown.deselect.y, "{name}");
                if place.on_left {
                    assert!(area.x + area.width < tile.x, "{name}");
                } else {
                    assert!(area.x > tile.x + tile.width, "{name}");
                }
                let centre = tile.y + tile.height / 2.0;
                assert!((place.arrow - centre).abs() < 0.01, "{name}");
                if count <= 3 {
                    // The effect chips stay in sight.
                    assert!(area.y >= shown.title.y + shown.title.height, "{name}");
                }
            }
        }
    }
    // At the right edge it opens to the left.
    let l = layout_at(1920.0, 1080.0);
    let last = with_settings(3, 0, &[number_row()]);
    assert!(at(&last, &l).settings_place(last.flow()).unwrap().on_left);
}

#[test]
fn every_settings_label_ends_before_its_toggle_in_every_language() {
    use crate::menu::view::{Line, Typesetter};
    let theme = Theme::default().song_select();
    let mut l = ModSelectLayout::new(1920.0, 1080.0, &theme);
    l.place(column_counts(&COLUMNS));
    let panel = with_settings(3, 0, &[toggle_row()]);
    let rows = at(&panel, &l).settings_layout(panel.flow()).unwrap();
    let row = rows.row_rect(&[toggle_row()], 0);
    let room = rows.toggle(&row).track.x - rows.label_rect(&row, false).x;
    let registry = Arc::new(slam_text::FontRegistry::with_builtin());
    let mut ts = Typesetter::new(registry, theme.font_weight);
    let localizer = crate::i18n::Localizer::builtin().unwrap();
    let keys = include_str!("../../../../../locales/en/common.ftl")
        .lines()
        .filter_map(|line| line.split_once(" = "))
        .map(|(key, _)| key)
        .filter(|key| key.starts_with("song-select-mods-setting-"));
    let mut seen = 0;
    for key in keys {
        for word in localizer.format_every_language(key) {
            let mut line = Line::new(&word);
            ts.lay_out(&mut line, theme.mod_mock.setting_font * l.scale);
            let width = line.layout.width();
            assert!(width + 4.0 * l.scale <= room, "{word}: {width} in {room}");
            seen += 1;
        }
    }
    assert!(seen > 60, "{seen}");
}

#[test]
fn a_press_beside_the_settings_only_closes_them() {
    let l = layout();
    let open = || with_settings(1, 3, &[number_row()]);
    let shown = at(&open(), &l);
    let points = [
        // Another mod, the settings' own tile and its gear, the deselect button, the search,
        // and the screen over the panel.
        centre(tile(&open(), &l, 0, 0)),
        centre(tile(&open(), &l, 1, 3)),
        centre(shown.gear_rect(&tile(&open(), &l, 1, 3))),
        centre(shown.deselect),
        centre(shown.search),
        (shown.panel.width / 2.0, shown.panel.y / 2.0),
    ];
    for (x, y) in points {
        let mut panel = open();
        assert_eq!(panel.input(I::PointerPress { x, y }, &l), None);
        assert_eq!(panel.snapshot().customise.open_tile(), None, "{x} {y}");
        assert!(panel.is_open() && !panel.is_searching(), "{x} {y}");
        assert!(panel.is_active(1, 3));
    }
    // In their window, between the rows, it does not.
    let mut panel = open();
    let area = shown.settings_place(panel.flow()).unwrap().area;
    let (x, y) = (area.x + 1.0, area.y + 1.0);
    for press in [I::PointerPress { x, y }, I::SecondaryPress { x, y }] {
        panel.input(press, &l);
        assert!(panel.snapshot().customise.open_tile().is_some());
    }
}

#[test]
fn a_right_click_goes_over_to_another_mods_settings() {
    let l = layout();
    let mut panel = with_settings(1, 3, &[number_row()]);
    panel.set_configurable(3, 0, true);
    let (x, y) = centre(tile(&panel, &l, 3, 0));
    let wanted = Some(ModSelectAction::Settings {
        column: 3,
        index: 0,
    });
    assert_eq!(panel.input(I::SecondaryPress { x, y }, &l), wanted);
    // They stay open until the others take their place: nothing blinks.
    assert_eq!(panel.snapshot().customise.open_tile(), Some((1, 3)));
    panel.open_settings(3, 0);
    assert_eq!(panel.snapshot().customise.open_tile(), Some((3, 0)));
    // The same tile, or one without settings, closes them.
    let (x, y) = centre(tile(&panel, &l, 3, 0));
    assert_eq!(panel.input(I::SecondaryPress { x, y }, &l), None);
    assert_eq!(panel.snapshot().customise.open_tile(), None);
    panel.open_settings(3, 0);
    let (x, y) = centre(tile(&panel, &l, 0, 0));
    assert_eq!(panel.input(I::SecondaryPress { x, y }, &l), None);
    assert_eq!(panel.snapshot().customise.open_tile(), None);
}

#[test]
fn the_wheel_rests_over_the_settings_and_the_pages_and_the_search_close_them() {
    let l = layout();
    let mut panel = with_settings(1, 3, &[number_row()]);
    let (x, y) = centre(tile(&panel, &l, 0, 0));
    panel.input(I::PointerMove { x, y }, &l);
    assert_eq!(panel.hover(), ModHover::None, "the tiles are under the dim");
    panel.input(I::Scroll { lines: 1.0 }, &l);
    assert_eq!(panel.snapshot().customise.open_tile(), Some((1, 3)));
    for key in [I::Find, I::PageDown] {
        let mut panel = with_settings(1, 3, &[number_row()]);
        panel.input(key, &l);
        assert_eq!(panel.snapshot().customise.open_tile(), None, "{key:?}");
        assert!(panel.is_open());
    }
    // Opened from a search, they have the keys and the search keeps its text.
    let mut panel = open_panel();
    panel.set_configurable(1, 0, true);
    panel.input(I::Find, &l);
    panel.input(I::Type('h'), &l);
    panel.set_setting_rows(&[number_row()]);
    panel.open_settings(1, 0);
    assert!(!panel.is_searching());
    panel.input(I::Back, &l);
    assert_eq!(panel.snapshot().customise.open_tile(), None);
    assert_eq!(panel.snapshot().search.as_str(), "h");
}

#[test]
fn esc_closes_the_settings_first_then_the_panel() {
    let l = layout();
    let mut panel = open_panel();
    panel.set_configurable(1, 3, true);
    panel.set_active(1, 3, true);
    panel.set_setting_rows(&[number_row()]);
    panel.open_settings(1, 3);
    panel.input(I::Back, &l);
    assert!(panel.is_open());
    assert_eq!(panel.snapshot().customise.open_tile(), None);
    panel.input(I::Back, &l);
    assert!(!panel.is_open());
}

#[test]
fn the_settings_close_when_their_mod_goes_off() {
    let mut panel = open_panel();
    panel.set_active(1, 3, true);
    panel.set_setting_rows(&[number_row()]);
    panel.open_settings(1, 3);
    // Another mod going off leaves them.
    panel.set_active(1, 0, false);
    assert_eq!(panel.snapshot().customise.open_tile(), Some((1, 3)));
    panel.set_active(1, 3, false);
    assert_eq!(panel.snapshot().customise.open_tile(), None);
    assert_eq!(panel.flow().settings, None);
}

#[test]
fn keys_change_the_open_settings_and_hotkeys_still_toggle() {
    let l = layout();
    let mut panel = open_panel();
    panel.set_active(1, 3, true);
    panel.set_setting_rows(&[number_row(), toggle_row()]);
    panel.open_settings(1, 3);
    match panel.input(I::Right, &l) {
        Some(ModSelectAction::SetSetting {
            row: 0,
            value: SettingValue::Number(v),
        }) => assert!((v - 1.51).abs() < 1e-9, "{v}"),
        other => panic!("{other:?}"),
    }
    panel.input(I::Down, &l);
    assert_eq!(
        panel.input(I::Space, &l),
        Some(ModSelectAction::SetSetting {
            row: 1,
            value: SettingValue::Toggle(true)
        })
    );
    assert_eq!(
        panel.input(I::ResetSetting, &l),
        Some(ModSelectAction::ResetSetting { row: 1 })
    );
    assert_eq!(
        panel.input(
            I::ModHotkey {
                column: 0,
                index: 1
            },
            &l
        ),
        toggle(0, 1)
    );
}

#[test]
fn a_press_on_a_setting_changes_it() {
    let l = layout();
    let mut panel = open_panel();
    panel.set_active(1, 3, true);
    let rows = [number_row(), toggle_row()];
    panel.set_setting_rows(&rows);
    panel.open_settings(1, 3);
    let settings = at(&panel, &l).settings_layout(panel.flow()).expect("open");
    let (x, y) = centre(settings.row_rect(&rows, 1));
    assert_eq!(
        panel.input(I::PointerPress { x, y }, &l),
        Some(ModSelectAction::SetSetting {
            row: 1,
            value: SettingValue::Toggle(true)
        })
    );
    // The slider's track, at its right end.
    let slider = settings.slider(&settings.row_rect(&rows, 0));
    let (x, y) = (
        slider.track.x + slider.track.width,
        slider.track.y + slider.track.height / 2.0,
    );
    match panel.input(I::PointerPress { x, y }, &l) {
        Some(ModSelectAction::SetSetting {
            row: 0,
            value: SettingValue::Number(v),
        }) => assert!((v - 2.0).abs() < 1e-9, "{v}"),
        other => panic!("{other:?}"),
    }
    assert!(panel.customisation().is_dragging());
    panel.input(I::PointerRelease, &l);
    assert!(!panel.customisation().is_dragging());
}

fn names() -> Arc<[Vec<String>]> {
    let column = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect();
    Arc::from(vec![
        column(&["Easy", "No Fail", "Half Time", "Daycore"]),
        column(&[
            "Hard Rock",
            "Sudden Death",
            "Perfect",
            "Double Time",
            "Nightcore",
            "Hidden",
            "Traceable",
        ]),
    ])
}

#[test]
fn the_search_takes_the_keys_while_in_focus() {
    let l = layout();
    let mut panel = open_panel();
    panel.set_names(names());
    assert!(!panel.is_searching());
    panel.input(I::Find, &l);
    assert!(panel.is_searching());
    for c in "time".chars() {
        assert_eq!(panel.input(I::Type(c), &l), None);
    }
    assert_eq!(panel.search().as_str(), "time");
    // Half Time and Double Time show; the rest and empty columns hide.
    assert_eq!(panel.visible()[0], 1 << 2);
    assert_eq!(panel.visible()[1], 1 << 3);
    assert_eq!(panel.visible()[2], 0);
    assert!(!l.has_visible(2, panel.flow()));
    // Backspace edits the query instead of deselecting.
    assert_eq!(panel.input(I::DeselectMods, &l), None);
    assert_eq!(panel.search().as_str(), "tim");
    // Esc in the box clears the query; acronyms match too, whatever the case.
    panel.input(I::Back, &l);
    assert_eq!(panel.search().as_str(), "");
    assert!(panel.is_searching());
    for c in "hr".chars() {
        panel.input(I::Type(c), &l);
    }
    assert_eq!(panel.visible()[1], 1);
    // Enter leaves the box with the query; letters are hotkeys again, but not for hidden
    // tiles.
    panel.input(I::Activate, &l);
    assert!(!panel.is_searching());
    assert!(panel.is_open());
    let key = |column, index| I::ModHotkey { column, index };
    assert_eq!(panel.input(key(1, 0), &l), toggle(1, 0));
    assert_eq!(panel.input(key(1, 1), &l), None);
    // Esc out of the box clears the query before it closes the panel.
    panel.input(I::Back, &l);
    assert!(panel.is_open());
    assert_eq!(panel.visible()[1], (1 << COLUMNS[1].len()) - 1);
}

/// A panel with the search focused and `text` typed into it.
fn searching(text: &str) -> (ModSelect, ModSelectLayout) {
    let mut panel = open_panel();
    let l = layout();
    panel.set_names(names());
    panel.input(I::Find, &l);
    for c in text.chars() {
        panel.input(I::Type(c), &l);
    }
    (panel, l)
}

fn selected(panel: &ModSelect) -> &str {
    panel.search_selection().selected(panel.search().as_str())
}

#[test]
fn the_search_edits_like_a_text_field() {
    let (mut panel, l) = searching("half time");
    panel.input(I::Edit(EditKey::SelectAll), &l);
    assert_eq!(selected(&panel), "half time");
    panel.input(I::Type('h'), &l);
    assert_eq!(panel.search().as_str(), "h");
    // The arrows, Home and End move the caret and select with Shift.
    for c in "alf time".chars() {
        panel.input(I::Type(c), &l);
    }
    panel.set_shift(true);
    panel.input(I::Left, &l);
    panel.input(I::Left, &l);
    assert_eq!(selected(&panel), "me");
    panel.input(I::Home, &l);
    assert_eq!(selected(&panel), "half time");
    panel.set_shift(false);
    panel.input(I::End, &l);
    assert!(panel.search_selection().is_empty());
    // Ctrl+Backspace erases a word, Delete the character after the caret.
    panel.input(I::EraseWord, &l);
    assert_eq!(panel.search().as_str(), "half ");
    panel.input(I::Home, &l);
    panel.input(I::Edit(EditKey::Delete { word: false }), &l);
    assert_eq!(panel.search().as_str(), "alf ");
    // The list follows the edited text.
    panel.input(I::Edit(EditKey::SelectAll), &l);
    panel.input(I::Erase, &l);
    assert!(panel.search().is_empty());
    assert_eq!(panel.visible()[0], 0b1111, "every tile shows again");
}

#[test]
fn copy_and_cut_leave_the_selection_for_the_clipboard() {
    let (mut panel, l) = searching("hard");
    assert!(panel.has_caret());
    panel.input(I::Copy, &l);
    assert_eq!(panel.take_clip(), None, "nothing selected");
    panel.input(I::Edit(EditKey::SelectAll), &l);
    panel.input(I::Copy, &l);
    assert_eq!(
        panel.take_clip().map(|c| c.as_str().to_owned()),
        Some("hard".into())
    );
    assert_eq!(panel.search().as_str(), "hard");
    panel.input(I::Cut, &l);
    assert_eq!(
        panel.take_clip().map(|c| c.as_str().to_owned()),
        Some("hard".into())
    );
    assert!(panel.search().is_empty() && !panel.has_caret());
}

#[test]
fn the_pointer_places_the_caret_drags_and_double_clicks_in_the_search() {
    let (mut panel, l) = searching("alpha beta");
    let area = at(&panel, &l).search_text();
    let y = area.y + area.height / 2.0;
    // The fallback measure: each character the same width.
    let x = |chars: f32| area.x + chars * 10.0 * l.scale;
    panel.tick(1_000_000_000);
    panel.input(I::PointerPress { x: x(2.0), y }, &l);
    assert_eq!(panel.search_selection().head(), 2);
    panel.input(I::PointerMove { x: x(7.0), y }, &l);
    assert_eq!(selected(&panel), "pha b");
    panel.input(I::PointerRelease, &l);
    panel.input(I::PointerMove { x: x(9.0), y }, &l);
    assert_eq!(selected(&panel), "pha b", "the drag ended");
    panel.tick(2_000_000_000);
    panel.input(I::PointerPress { x: x(8.0), y }, &l);
    panel.input(I::PointerRelease, &l);
    panel.input(I::PointerPress { x: x(8.0), y }, &l);
    assert_eq!(selected(&panel), "beta");
}

#[test]
fn hotkeys_work_while_the_search_is_not_focused() {
    let (mut panel, l) = searching("");
    panel.input(I::Activate, &l);
    assert!(!panel.is_searching() && !panel.has_caret());
    assert_eq!(
        panel.input(
            I::ModHotkey {
                column: 0,
                index: 0
            },
            &l
        ),
        toggle(0, 0)
    );
}

#[test]
fn a_click_on_the_search_box_focuses_it_and_elsewhere_leaves_it() {
    let l = layout();
    let mut panel = open_panel();
    let (x, y) = centre(at(&panel, &l).search);
    panel.input(I::PointerPress { x, y }, &l);
    assert!(panel.is_searching());
    let (x, y) = centre(tile(&panel, &l, 0, 0));
    assert_eq!(panel.input(I::PointerPress { x, y }, &l), toggle(0, 0));
    assert!(!panel.is_searching());
}

#[test]
fn closing_clears_the_search_and_the_hover() {
    let l = layout();
    let mut panel = open_panel();
    panel.input(I::Find, &l);
    panel.input(I::Type('x'), &l);
    let (x, y) = centre(at(&panel, &l).search);
    panel.input(I::PointerMove { x, y }, &l);
    panel.close();
    let snap = panel.snapshot();
    assert!(snap.search.is_empty() && !snap.search_focus);
    assert_eq!(snap.hover, ModHover::None);
    assert_eq!(snap.flow.visible[0], 0b1111);
}

#[test]
fn presets_apply_save_and_remove() {
    let l = layout();
    let mut panel = open_panel();
    panel.set_presets(2, 0b01, Some(1));
    let snap = panel.snapshot();
    assert_eq!(snap.current_preset, Some(1));
    // The preset with a skin has its second line.
    let first = at(&panel, &l).preset_rect(0, panel.flow()).unwrap();
    let second = at(&panel, &l).preset_rect(1, panel.flow()).unwrap();
    assert!(first.height > second.height);
    assert!(second.y > first.y + first.height);
    let (x, y) = centre(second);
    assert_eq!(
        panel.input(I::PointerPress { x, y }, &l),
        Some(ModSelectAction::ApplyPreset(1))
    );
    // A right click opens its menu (removing takes a held Delete there).
    assert_eq!(panel.input(I::SecondaryPress { x, y }, &l), None);
    assert_eq!(panel.snapshot().menu.map(|m| m.preset), Some(1));
    panel.close_menu();
    let save = at(&panel, &l).preset_rect(2, panel.flow()).unwrap();
    let (x, y) = centre(save);
    panel.input(I::PointerMove { x, y }, &l);
    assert_eq!(panel.snapshot().hover, ModHover::SavePreset);
    // Nothing selected: nothing to keep, the form does not open.
    assert_eq!(panel.input(I::PointerPress { x, y }, &l), None);
    assert!(panel.save_form().is_none());
    // A current preset past the count is none.
    panel.set_presets(1, 0, Some(3));
    assert_eq!(panel.snapshot().current_preset, None);
}

#[test]
fn the_save_form_takes_a_name_and_a_skin_choice() {
    let l = layout();
    let mut panel = open_panel();
    panel.set_active(1, 0, true);
    panel.set_presets(1, 0, None);
    let save = at(&panel, &l).preset_rect(1, panel.flow()).unwrap();
    let (x, y) = centre(save);
    assert_eq!(panel.input(I::PointerPress { x, y }, &l), None);
    assert!(panel.flow().save_form);
    let parts = at(&panel, &l)
        .save_form(panel.flow())
        .expect("the form is laid out");
    // The form is taller than the row it replaces, and its parts stand inside it.
    assert!(parts.form.height > save.height);
    for part in [
        parts.name,
        parts.keep,
        parts.current,
        parts.cancel,
        parts.save,
    ] {
        assert!(part.y >= parts.form.y && part.y + part.height <= parts.form.y + parts.form.height);
    }
    assert!(parts.keep.x + parts.keep.width <= parts.current.x);
    // Without a name nothing is kept.
    assert_eq!(panel.input(I::Activate, &l), None);
    assert!(panel.save_form().is_some());
    // The letters, the space and Backspace edit the name; hotkeys toggle nothing.
    for input in [
        I::Type('F'),
        I::Type('a'),
        I::Type('r'),
        I::Type('m'),
        I::Type('x'),
    ] {
        assert_eq!(panel.input(input, &l), None);
    }
    assert_eq!(panel.input(I::DeselectMods, &l), None);
    assert_eq!(
        panel.input(
            I::ModHotkey {
                column: 0,
                index: 0
            },
            &l
        ),
        None
    );
    assert_eq!(panel.save_form().unwrap().name.as_str(), "Farm");
    assert!(panel.is_typing());
    // Without a skin in use, the form keeps none; with one, Right picks it.
    panel.input(I::Right, &l);
    assert_eq!(panel.save_form().unwrap().skin, SaveSkin::Keep);
    panel.set_skin_in_use(true);
    panel.input(I::Right, &l);
    assert_eq!(panel.save_form().unwrap().skin, SaveSkin::Current);
    let (kx, ky) = centre(parts.keep);
    panel.input(I::PointerPress { x: kx, y: ky }, &l);
    assert_eq!(panel.save_form().unwrap().skin, SaveSkin::Keep);
    // Enter and Save ask the application to keep it.
    assert_eq!(
        panel.input(I::Activate, &l),
        Some(ModSelectAction::SavePreset)
    );
    let (sx, sy) = centre(parts.save);
    assert_eq!(
        panel.input(I::PointerPress { x: sx, y: sy }, &l),
        Some(ModSelectAction::SavePreset)
    );
    // The name stops at its longest.
    for _ in 0..40 {
        panel.input(I::Type('z'), &l);
    }
    assert_eq!(
        panel.save_form().unwrap().name.as_str().chars().count(),
        MAX_PRESET_NAME
    );
    // Cancel and Esc drop it; closing the panel does too.
    let (cx, cy) = centre(parts.cancel);
    panel.input(I::PointerPress { x: cx, y: cy }, &l);
    assert!(panel.save_form().is_none() && !panel.flow().save_form);
    panel.input(I::PointerPress { x, y }, &l);
    assert!(panel.save_form().is_some());
    panel.input(I::Back, &l);
    assert!(panel.save_form().is_none());
    assert!(panel.is_open());
    panel.input(I::PointerPress { x, y }, &l);
    panel.close();
    assert!(panel.save_form().is_none());
}

#[test]
fn a_right_click_on_a_preset_opens_its_menu_and_delete_wants_a_hold() {
    let l = layout();
    let mut panel = open_panel();
    panel.set_presets(2, 0b10, None);
    let (x, y) = centre(at(&panel, &l).preset_rect(0, panel.flow()).unwrap());
    assert_eq!(panel.input(I::SecondaryPress { x, y }, &l), None);
    let menu = panel.snapshot().menu.expect("the menu is open");
    assert_eq!(menu.preset, 0);
    // The menu stays inside the panel.
    let plate = at(&panel, &l).menu_rect(menu.at);
    assert!(plate.x + plate.width <= l.panel.x + l.panel.width);
    let shown = at(&panel, &l);
    let row = |item| centre(shown.menu_row(menu.at, item));
    // The first preset has no skin and nothing is selected: those rows do nothing.
    let (rx, ry) = row(MenuItem::RemoveSkin);
    assert_eq!(panel.input(I::PointerPress { x: rx, y: ry }, &l), None);
    let (ux, uy) = row(MenuItem::Update);
    assert_eq!(panel.input(I::PointerPress { x: ux, y: uy }, &l), None);
    assert!(panel.snapshot().menu.is_some());
    // The keys do nothing while it is open; Esc closes it.
    assert_eq!(
        panel.input(
            I::ModHotkey {
                column: 0,
                index: 0
            },
            &l
        ),
        None
    );
    assert!(panel.snapshot().menu.is_some());
    // Delete: held to the end it removes; let go before, nothing goes.
    panel.set_hold_ms(200.0);
    panel.tick(1_000);
    let (dx, dy) = row(MenuItem::Delete);
    panel.input(I::PointerPress { x: dx, y: dy }, &l);
    assert_eq!(panel.tick(100_001_000), None);
    assert!(panel.snapshot().menu.unwrap().hold > 0.4);
    panel.input(I::PointerRelease, &l);
    assert_eq!(panel.tick(400_000_000), None);
    assert_eq!(panel.snapshot().menu.unwrap().hold, 0.0);
    panel.input(I::PointerPress { x: dx, y: dy }, &l);
    assert_eq!(
        panel.tick(600_000_001),
        Some(ModSelectAction::RemovePreset(0))
    );
    assert!(panel.snapshot().menu.is_none());
    // Edit asks for the form; the song select fills the name in.
    panel.input(I::SecondaryPress { x, y }, &l);
    let (ex, ey) = row(MenuItem::Edit);
    assert_eq!(
        panel.input(I::PointerPress { x: ex, y: ey }, &l),
        Some(ModSelectAction::EditPreset(0))
    );
    panel.edit_preset(0, "Farm");
    assert_eq!(panel.save_form().unwrap().editing, Some(0));
    assert_eq!(panel.save_form().unwrap().name.as_str(), "Farm");
    // A press outside a menu closes it; Esc does too.
    panel.close_save_form();
    panel.input(I::SecondaryPress { x, y }, &l);
    panel.input(I::Back, &l);
    assert!(panel.snapshot().menu.is_none() && panel.is_open());
}

#[test]
fn the_form_follows_a_removed_preset_and_the_menu_waits_for_it() {
    let l = layout();
    let mut panel = open_panel();
    panel.set_active(1, 0, true);
    panel.set_presets(3, 0, None);
    panel.edit_preset(2, "Third");
    // A right click on a preset does not open its menu while the form is open.
    let (x, y) = centre(at(&panel, &l).preset_rect(0, panel.flow()).unwrap());
    panel.input(I::SecondaryPress { x, y }, &l);
    assert!(panel.snapshot().menu.is_none());
    // A preset before it goes: the form edits the same preset at its new place.
    panel.preset_removed(0);
    assert_eq!(panel.save_form().unwrap().editing, Some(1));
    // The preset itself goes: the form closes.
    panel.preset_removed(1);
    assert!(panel.save_form().is_none());
}

#[test]
fn the_save_row_does_nothing_when_the_presets_are_full() {
    let l = layout();
    let mut panel = open_panel();
    panel.set_active(1, 0, true);
    panel.set_presets(MAX_PRESETS, 0, None);
    if let Some(save) = at(&panel, &l).preset_rect(MAX_PRESETS, panel.flow()) {
        let (x, y) = centre(save);
        panel.input(I::PointerPress { x, y }, &l);
    }
    assert!(panel.save_form().is_none());
}

#[test]
fn an_open_menu_takes_the_keys_before_the_search() {
    let l = layout();
    let mut panel = open_panel();
    panel.set_presets(1, 0, None);
    panel.input(I::Find, &l);
    let (x, y) = centre(at(&panel, &l).preset_rect(0, panel.flow()).unwrap());
    panel.input(I::SecondaryPress { x, y }, &l);
    assert!(panel.snapshot().menu.is_some());
    panel.input(I::Type('h'), &l);
    assert!(panel.search().is_empty());
    panel.input(I::Back, &l);
    assert!(panel.snapshot().menu.is_none());
    assert!(panel.is_searching());
}

#[test]
fn the_bottom_row_deselects_and_picks_random_mods() {
    let l = layout();
    let mut panel = open_panel();
    let (x, y) = centre(l.deselect);
    assert_eq!(
        panel.input(I::PointerPress { x, y }, &l),
        Some(ModSelectAction::DeselectAll)
    );
    let (x, y) = centre(l.random);
    assert_eq!(
        panel.input(I::PointerPress { x, y }, &l),
        Some(ModSelectAction::RandomMods)
    );
    assert!(l.random.x > l.deselect.x + l.deselect.width);
}

#[test]
fn the_search_box_follows_the_title_and_the_buttons_their_texts() {
    let mut l = layout();
    let measure = TileMeasure {
        title: 120.0,
        buttons: [200.0, 100.0],
    };
    l.fit(&measure);
    assert!(l.search.x > l.title.x + 120.0);
    assert!(l.deselect.width > 200.0 && l.random.width > 100.0);
    assert!(l.effect.x > l.search.x + l.search.width);
}

#[test]
fn a_column_taller_than_its_room_scrolls_under_the_pointer() {
    // More mods than the window has room for: the increase column's content does not fit.
    const MANY: ModColumns = [
        &["EZ"],
        &["HR"; 24],
        &["AT"],
        &["DA"],
        &[],
        &[],
        &[],
        &[],
        &[],
        &[],
    ];
    let mut l = ModSelectLayout::new(1280.0, 720.0, &Theme::default());
    l.place(column_counts(&MANY));
    let mut panel = ModSelect::new(MANY);
    panel.open();
    let max = l.max_scroll(1, panel.flow());
    assert!(max > 0.0, "{max}");
    let first = tile(&panel, &l, 1, 0).y;
    // A bar beside it says so, beside none of the others.
    let bar = |panel: &ModSelect| at(panel, &l).scroll_bar(1, panel.flow()).unwrap();
    let (track, thumb) = bar(&panel);
    assert_eq!(thumb.y, track.y);
    assert!(thumb.height < track.height);
    assert!(track.x >= at(&panel, &l).column_clip(1).x + at(&panel, &l).column_clip(1).width);
    assert_eq!(at(&panel, &l).scroll_bar(0, panel.flow()), None);
    let (x, y) = centre(at(&panel, &l).column_clip(1));
    panel.input(I::PointerMove { x, y }, &l);
    panel.input(I::Scroll { lines: 1.0 }, &l);
    let scrolled = tile(&panel, &l, 1, 0).y;
    assert!(scrolled < first);
    panel.input(I::Scroll { lines: 1000.0 }, &l);
    assert!((panel.flow().scroll[1] - max).abs() < 0.01);
    let (track, thumb) = bar(&panel);
    assert!((thumb.y + thumb.height - track.y - track.height).abs() < 0.01);
    panel.input(I::Scroll { lines: -1000.0 }, &l);
    assert_eq!(panel.flow().scroll[1], 0.0);
    // A tile scrolled out of the column's view is not hit.
    panel.input(I::Scroll { lines: 1000.0 }, &l);
    let shown = at(&panel, &l);
    let clip = shown.column_clip(1);
    let first = tile(&panel, &l, 1, 0);
    assert!(first.y + first.height < clip.y);
    assert_eq!(shown.tile_at(x, first.y + 1.0, panel.flow()), None);
}

#[test]
fn hotkeys_and_configurable_flags_reach_the_snapshot() {
    let mut panel = open_panel();
    panel.set_hotkey(0, 1, Some('w'));
    panel.set_hotkey(0, 2, Some('?'));
    panel.set_configurable(1, 3, true);
    let snap = panel.snapshot();
    assert_eq!(snap.hotkeys[0][1], b'W');
    assert_eq!(snap.hotkeys[0][2], 0);
    assert_eq!(snap.configurable[1], 1 << 3);
}

#[test]
fn multipliers_are_formatted_as_lazer_does() {
    let show = |x: f64| {
        let mut text = String::new();
        push_multiplier(&mut text, x);
        text
    };
    assert_eq!(show(1.0), "1.00x");
    assert_eq!(show(1.0001), "1.01x");
    assert_eq!(show(1.055), "1.06x");
    assert_eq!(show(0.9999), "0.99x");
    assert_eq!(show(1.23), "1.23x");
    assert_eq!(show(0.5), "0.50x");
}

#[test]
fn multiplier_tones_follow_the_value() {
    assert_eq!(MultiplierTone::of(1.12), MultiplierTone::Up);
    assert_eq!(MultiplierTone::of(0.5), MultiplierTone::Down);
    assert_eq!(MultiplierTone::of(1.0), MultiplierTone::Neutral);
}

#[test]
fn the_panel_hands_its_multipliers_and_effect_to_the_snapshot() {
    let mut panel = open_panel();
    assert_eq!(panel.snapshot().total_multiplier, 1.0);
    panel.set_multiplier(1, 0, 1.06);
    panel.set_multiplier(1, 9, 5.0);
    panel.set_total_multiplier(1.12);
    let effect = ModEffect {
        shown: true,
        stars: [2.42, 4.1],
        ..ModEffect::default()
    };
    panel.set_effect(effect);
    let snap = panel.snapshot();
    assert_eq!(snap.multipliers[1][0], 1.06);
    assert_eq!(snap.multipliers[1][9], 1.0);
    assert_eq!(snap.total_multiplier, 1.12);
    assert_eq!(snap.effect, effect);
}

#[test]
fn matching_ignores_case_without_allocating() {
    assert!(contains_ignore_case("Double Time", "time"));
    assert!(contains_ignore_case("Double Time", "LE T"));
    assert!(contains_ignore_case("Скрытность", "скрыт"));
    assert!(!contains_ignore_case("Hidden", "time"));
    assert!(contains_ignore_case("anything", ""));
}

#[test]
fn a_press_beside_the_panel_closes_it_and_one_on_its_empty_part_does_not() {
    let l = layout();
    let mut panel = open_panel();
    let top = l.arranged(&panel.flow).panel.y;
    let press = |y| I::PointerPress { x: 1.0, y };
    assert_eq!(panel.input(press(top + 1.0), &l), None);
    assert!(panel.is_open());
    assert_eq!(panel.input(press(top - 5.0), &l), None);
    assert!(!panel.is_open());
}

/// ADR-0275: at a large menu scale the tiles keep the room their names need.
#[test]
fn a_large_menu_scale_leaves_the_mods_names_whole() {
    let at = |ui_scale: f32| {
        let theme = Theme::new(Default::default(), ui_scale);
        let mut layout = ModSelectLayout::new(1920.0, 1080.0, &theme);
        layout.place([4, 7, 3, 3, 0, 0, 0, 0, 0, 0]);
        layout
    };
    let usual = at(0.8);
    for large in [at(1.0), at(1.25), at(1.5)] {
        assert!((usual.scale - large.scale).abs() < 1e-3);
        assert!((large.name_width(2, true) - usual.name_width(2, true)).abs() < 0.1);
    }
}

#[test]
fn tile_bits_count_the_tiles_of_the_earlier_columns() {
    let a: &[&str] = &["A", "B", "C"];
    let b: &[&str] = &["D"];
    let long: Vec<&str> = (0..20).map(|_| "X").collect();
    let long: &'static [&str] = Box::leak(long.into_boxed_slice());
    let mut columns: ModColumns = [&[]; MAX_COLUMNS];
    columns[0] = a;
    columns[2] = b;
    columns[3] = long;
    assert_eq!(tile_bit(&columns, 0, 2), Some(2));
    assert_eq!(tile_bit(&columns, 2, 0), Some(3));
    // A tile past the 16th of its column.
    assert_eq!(tile_bit(&columns, 3, 18), Some(22));
    let mut panel = ModSelect::new(columns);
    panel.set_active(3, 18, true);
    let mut blockers = [0; MAX_COLUMNS];
    blockers[3] = 1 << 18;
    panel.set_blockers(0, 1, blockers);
    let snap = panel.snapshot();
    assert_eq!(snap.blockers[0][1], 1 << 22);
    assert_eq!(snap.flow.blocked[0], 1 << 1);
    // Past the 64th tile there is no bit.
    assert_eq!(tile_bit(&columns, 9, 41), None);
}
