use super::*;
use crate::theme::ModMock;
use SongSelectInput as I;

fn number(value: f64) -> SettingRow {
    SettingRow {
        label: "number",
        suffix: "",
        kind: SettingRowKind::Number {
            value,
            min: 0.0,
            max: 10.0,
            step: 0.1,
            decimals: 1,
            unset: false,
        },
    }
}

fn toggle(value: bool) -> SettingRow {
    SettingRow {
        label: "toggle",
        suffix: "",
        kind: SettingRowKind::Toggle { value },
    }
}

fn choice(index: Option<usize>) -> SettingRow {
    SettingRow {
        label: "choice",
        suffix: "",
        kind: SettingRowKind::Choice {
            index,
            count: 3,
            values: &["a", "b", "c"],
        },
    }
}

fn header() -> SettingRow {
    SettingRow {
        label: "mod",
        ..SettingRow::EMPTY
    }
}

/// Rows: 0 header, 1 number, 2 toggle, 3 choice.
fn rows() -> [SettingRow; 4] {
    [header(), number(5.0), toggle(false), choice(Some(0))]
}

fn layout() -> CustomisationLayout {
    let m = ModMock::DEFAULT;
    let area = Rect {
        x: 100.0,
        y: 200.0,
        width: 300.0,
        height: settings_height(&rows(), &m) * 1.4,
    };
    CustomisationLayout::new(area, &m, 1.4)
}

fn open() -> Customisation {
    let mut c = Customisation::default();
    c.set_rows(&rows());
    c.open_under(1, 3);
    c
}

#[test]
fn the_rows_take_their_room_and_a_header_none() {
    let m = ModMock::DEFAULT;
    assert_eq!(settings_height(&[header()], &m), 0.0);
    let height = settings_height(&rows(), &m);
    let expected = m.setting_pad_top
        + m.setting_number_height
        + 2.0 * m.setting_line_height
        + m.setting_pad_bottom;
    assert!((height - expected).abs() < 1e-4);
    let l = layout();
    let rows = rows();
    assert_eq!(l.row_rect(&rows, 0).height, 0.0);
    let number = l.row_rect(&rows, 1);
    let toggle = l.row_rect(&rows, 2);
    assert!((toggle.y - (number.y + number.height)).abs() < 1e-4);
    assert!(number.height > toggle.height);
    // All inside the area.
    let choice = l.row_rect(&rows, 3);
    assert!(choice.y + choice.height <= l.area.y + l.area.height + 1e-3);
    assert!(number.x > l.area.x && number.x + number.width < l.area.x + l.area.width);
}

#[test]
fn it_opens_under_a_tile_with_the_first_setting_selected() {
    let c = open();
    assert!(c.is_expanded());
    assert_eq!(c.open_tile(), Some((1, 3)));
    assert_eq!(c.selected(), 1);
    assert_eq!(c.snapshot().open_tile(), Some((1, 3)));
    // Without settings it does not open, and losing them closes it.
    let mut empty = Customisation::default();
    empty.set_rows(&[header()]);
    empty.open_under(0, 0);
    assert!(!empty.is_expanded());
    let mut c = open();
    c.set_rows(&[header()]);
    assert!(!c.is_expanded());
}

#[test]
fn arrows_pick_rows_and_change_them() {
    let l = layout();
    let mut c = open();
    match c.key(I::Right, &l) {
        Some(Some(ModSelectAction::SetSetting {
            row: 1,
            value: SettingValue::Number(v),
        })) => assert!((v - 5.1).abs() < 1e-9, "{v}"),
        other => panic!("{other:?}"),
    }
    c.key(I::Down, &l);
    assert_eq!(c.selected(), 2);
    assert_eq!(
        c.key(I::Space, &l),
        Some(Some(ModSelectAction::SetSetting {
            row: 2,
            value: SettingValue::Toggle(true)
        }))
    );
    c.key(I::Down, &l);
    assert_eq!(
        c.key(I::Left, &l),
        Some(Some(ModSelectAction::SetSetting {
            row: 3,
            value: SettingValue::Choice(2)
        }))
    );
    // Up skips the header and stops at the first setting.
    c.key(I::Up, &l);
    c.key(I::Up, &l);
    c.key(I::Up, &l);
    assert_eq!(c.selected(), 1);
    assert_eq!(
        c.key(I::ResetSetting, &l),
        Some(Some(ModSelectAction::ResetSetting { row: 1 }))
    );
    // Keys the settings do not take go to the panel.
    assert_eq!(
        c.key(
            I::ModHotkey {
                column: 0,
                index: 0
            },
            &l
        ),
        None
    );
    assert_eq!(c.key(I::Back, &l), None);
}

#[test]
fn closed_settings_take_no_keys() {
    let l = layout();
    let mut c = Customisation::default();
    c.set_rows(&rows());
    assert_eq!(c.key(I::Right, &l), None);
}

#[test]
fn the_pointer_drags_a_slider_and_flips_a_toggle() {
    let l = layout();
    let mut c = open();
    let rows = rows();
    let slider = l.slider(&l.row_rect(&rows, 1));
    let start = (slider.track.x, slider.track.y + slider.track.height / 2.0);
    match c.press(start.0, start.1, &l) {
        Some(ModSelectAction::SetSetting {
            row: 1,
            value: SettingValue::Number(v),
        }) => assert!(v.abs() < 1e-9, "{v}"),
        other => panic!("{other:?}"),
    }
    assert!(c.is_dragging());
    let end = slider.track.x + slider.track.width;
    match c.pointer_move(end, start.1, Some(&l)) {
        Some(ModSelectAction::SetSetting {
            row: 1,
            value: SettingValue::Number(v),
        }) => assert!((v - 10.0).abs() < 1e-9, "{v}"),
        other => panic!("{other:?}"),
    }
    c.release();
    assert!(!c.is_dragging());
    let [x, y] = l.row_rect(&rows, 2).centre();
    assert_eq!(
        c.press(x, y, &l),
        Some(ModSelectAction::SetSetting {
            row: 2,
            value: SettingValue::Toggle(true)
        })
    );
    assert_eq!(c.selected(), 2);
    // Outside the rows: nothing.
    assert_eq!(c.press(0.0, 0.0, &l), None);
}

#[test]
fn hovering_follows_the_rows() {
    let l = layout();
    let mut c = open();
    let [x, y] = l.row_rect(&rows(), 3).centre();
    c.pointer_move(x, y, Some(&l));
    assert_eq!(c.snapshot().hover, Some(3));
    c.pointer_move(x, y, None);
    assert_eq!(c.snapshot().hover, None);
}
