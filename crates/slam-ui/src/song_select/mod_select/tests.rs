use super::*;
use crate::widgets::EditKey;
use SongSelectInput as I;

const COLUMNS: ModColumns = [
    &["EZ", "NF", "HT", "DC"],
    &["HR", "SD", "PF", "DT", "NC", "HD", "TC"],
    &["AT", "RX"],
    &["DA", "CL"],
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

fn centre(r: Rect) -> (f32, f32) {
    let [x, y] = r.centre();
    (x, y)
}

fn tile(panel: &ModSelect, l: &ModSelectLayout, column: usize, index: usize) -> Rect {
    l.tile_rect(column, index, panel.flow())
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
fn tiles_grow_with_their_text_and_stack_without_overlapping() {
    let mut l = layout();
    let mut measure = TileMeasure::default();
    measure.text[1][0] = 90.0;
    measure.text[1][1] = 30.0;
    l.fit(&measure);
    let panel = open_panel();
    let a = tile(&panel, &l, 1, 0);
    let b = tile(&panel, &l, 1, 1);
    assert!(a.height > b.height);
    let gap = l.mock.tile_gap * l.scale;
    assert!((b.y - (a.y + a.height) - gap).abs() < 0.01);
    // A tile is never shorter than its acronym square and its padding.
    let empty = tile(&panel, &l, 0, 0);
    assert!(empty.height >= (l.mock.tile_square + 2.0 * l.mock.tile_pad_y) * l.scale - 0.01);
    // Every tile of a column is inside its plate's room horizontally.
    let room = l.column_room(1);
    for index in 0..COLUMNS[1].len() {
        let t = tile(&panel, &l, 1, index);
        assert!(t.x >= room.x && t.x + t.width <= room.x + room.width);
    }
}

#[test]
fn an_incompatible_tile_shows_why_on_a_line_of_its_own() {
    let mut l = layout();
    let mut measure = TileMeasure {
        reason: 14.0,
        ..TileMeasure::default()
    };
    // A name and a line of description fill the square's height already.
    measure.text[0][0] = l.mock.tile_square * l.scale;
    l.fit(&measure);
    let mut panel = open_panel();
    let before = tile(&panel, &l, 0, 0).height;
    // EZ cannot go with the active HR.
    let mut blockers = [0; MAX_COLUMNS];
    blockers[1] = 1;
    panel.set_blockers(0, 0, blockers);
    let snap = panel.snapshot();
    assert_eq!(snap.flow.blocked[0], 1);
    assert_eq!(snap.blockers[0][0][1], 1);
    let after = tile(&panel, &l, 0, 0).height;
    assert!(after > before, "{after} {before}");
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
    assert_eq!(panel.active_flags(), [0, 1 << 3, 0, 0, 0]);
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

#[test]
fn the_settings_open_under_their_tile_and_push_the_rest_down() {
    let l = layout();
    let mut panel = open_panel();
    panel.set_configurable(1, 3, true);
    panel.set_active(1, 3, true);
    let below = tile(&panel, &l, 1, 4).y;
    panel.set_setting_rows(&[number_row(), toggle_row()]);
    panel.open_settings(1, 3);
    let snap = panel.snapshot();
    assert_eq!(snap.customise.open_tile(), Some((1, 3)));
    let dt = tile(&panel, &l, 1, 3);
    let area = l.settings_rect(panel.flow()).expect("settings shown");
    assert!((area.y - (dt.y + dt.height)).abs() < 0.01);
    assert!(area.height > 0.0);
    let pushed = tile(&panel, &l, 1, 4).y;
    assert!((pushed - below - area.height).abs() < 0.01);
    // The other columns do not move.
    assert_eq!(
        tile(&panel, &l, 0, 1).y,
        l.tile_rect(0, 1, &Flow::default()).unwrap().y
    );
    // The same gear closes them.
    let (x, y) = centre(l.gear_rect(&dt));
    assert_eq!(panel.input(I::PointerPress { x, y }, &l), None);
    assert_eq!(panel.snapshot().customise.open_tile(), None);
    assert_eq!(tile(&panel, &l, 1, 4).y, below);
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
    let settings = l.settings_layout(panel.flow()).expect("open");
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
    let area = l.search_text();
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
    let (x, y) = centre(l.search);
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
    let (x, y) = centre(l.search);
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
    let first = l.preset_rect(0, panel.flow()).unwrap();
    let second = l.preset_rect(1, panel.flow()).unwrap();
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
    let save = l.preset_rect(2, panel.flow()).unwrap();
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
    let save = l.preset_rect(1, panel.flow()).unwrap();
    let (x, y) = centre(save);
    assert_eq!(panel.input(I::PointerPress { x, y }, &l), None);
    assert!(panel.flow().save_form);
    let parts = l.save_form(panel.flow()).expect("the form is laid out");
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
    let (x, y) = centre(l.preset_rect(0, panel.flow()).unwrap());
    assert_eq!(panel.input(I::SecondaryPress { x, y }, &l), None);
    let menu = panel.snapshot().menu.expect("the menu is open");
    assert_eq!(menu.preset, 0);
    // The menu stays inside the panel.
    let plate = l.menu_rect(menu.at);
    assert!(plate.x + plate.width <= l.panel.x + l.panel.width);
    let row = |item| centre(l.menu_row(menu.at, item));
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
    let (x, y) = centre(l.preset_rect(0, panel.flow()).unwrap());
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
    if let Some(save) = l.preset_rect(MAX_PRESETS, panel.flow()) {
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
    let (x, y) = centre(l.preset_rect(0, panel.flow()).unwrap());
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
        ..TileMeasure::default()
    };
    l.fit(&measure);
    assert!(l.search.x > l.title.x + 120.0);
    assert!(l.deselect.width > 200.0 && l.random.width > 100.0);
    assert!(l.effect.x > l.search.x + l.search.width);
}

#[test]
fn a_column_taller_than_its_room_scrolls_under_the_pointer() {
    // A short window and tall tiles: the increase column's seven tiles do not fit.
    let mut l = layout_at(1280.0, 520.0);
    let mut measure = TileMeasure::default();
    measure.text[1] = [80.0; MAX_COLUMN_MODS];
    l.fit(&measure);
    let mut panel = open_panel();
    let max = l.max_scroll(1, panel.flow());
    assert!(max > 0.0, "{max}");
    let first = tile(&panel, &l, 1, 0).y;
    let (x, y) = centre(l.column_clip(1));
    panel.input(I::PointerMove { x, y }, &l);
    panel.input(I::Scroll { lines: 1.0 }, &l);
    let scrolled = tile(&panel, &l, 1, 0).y;
    assert!(scrolled < first);
    panel.input(I::Scroll { lines: 1000.0 }, &l);
    assert!((panel.flow().scroll[1] - max).abs() < 0.01);
    panel.input(I::Scroll { lines: -1000.0 }, &l);
    assert_eq!(panel.flow().scroll[1], 0.0);
    // A tile scrolled out of the column's view is not hit.
    panel.input(I::Scroll { lines: 1000.0 }, &l);
    let clip = l.column_clip(1);
    assert_eq!(
        l.tile_at(x, clip.y + 1.0, panel.flow()).map(|t| t.0),
        Some(1)
    );
    assert_eq!(l.tile_at(x, clip.y - 1.0, panel.flow()), None);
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
