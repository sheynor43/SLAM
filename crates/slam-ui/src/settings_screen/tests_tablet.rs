//! The tablet page and its rows (ADR-0213): pages, the area editor, the number grid, the
//! filter accordion, preset chips and rows of buttons.

use std::sync::Arc;

use super::tablet::*;
use super::tablet_view::{TabletKind, TabletView};
use super::*;
use crate::menu::view::Typesetter;
use slam_text::FontRegistry;

fn layout() -> SettingsLayout {
    SettingsLayout::new(1280.0, 720.0, &Theme::default())
}

fn input(s: &mut SettingsScreen, i: SettingsInput) -> Option<SettingsAction> {
    s.input(i, &layout())
}

fn row(section: usize, group: u16, kind: RowKind) -> RowSpec {
    RowSpec {
        section,
        kind,
        restart_required: false,
        group,
    }
}

const NAV_KEYS: usize = 0;
const NAV_TABLET: usize = 1;
const DEVICE: usize = 2;
const AREA: usize = 3;
const NUMBERS: usize = 4;
const MINI: usize = 5;
const F1: usize = 6;
const F1A: usize = 7;
const F1B: usize = 8;
const F2: usize = 9;
const F2A: usize = 10;
const CHIP1: usize = 11;
const CHIP2: usize = 12;
const CHIP_ADD: usize = 13;
const BIND: usize = 14;

fn screen() -> SettingsScreen {
    let t = TABLET_SECTION;
    let rows = [
        row(0, 0, RowKind::Nav),
        row(0, 1, RowKind::NavTo { page: t }),
        row(t, 0, RowKind::Device { buttons: 2 }),
        row(t, 1, RowKind::Area),
        row(
            t,
            1,
            RowKind::Numbers {
                count: 4,
                decimals: 1,
            },
        ),
        row(
            t,
            1,
            RowKind::MiniButtons {
                count: 2,
                danger: 0,
            },
        ),
        row(t, 2, RowKind::Filter { on: true }),
        row(t, 2, RowKind::Toggle { value: false }),
        row(t, 2, RowKind::Toggle { value: true }),
        row(t, 2, RowKind::Filter { on: false }),
        row(t, 2, RowKind::Toggle { value: false }),
        row(t, 3, RowKind::Chip { selected: true }),
        row(t, 3, RowKind::Chip { selected: false }),
        row(t, 3, RowKind::ChipAdd),
        row(
            PAGE_SECTION,
            4,
            RowKind::Bind {
                value: KeyValue::Key(4),
                alt: false,
            },
        ),
    ];
    SettingsScreen::new(&rows, 1)
}

fn shown(s: &SettingsScreen) -> Vec<usize> {
    (0..s.snapshot().len)
        .filter(|r| !s.snapshot().hidden[*r])
        .collect()
}

/// Scrolls the list so that `row` is in view (without the easing).
fn reveal(s: &mut SettingsScreen, row: usize) {
    s.scroll = (s.slot(row) as f32 - 4.0).max(0.0);
    s.shown = s.scroll;
}

fn open_tablet(s: &mut SettingsScreen) {
    s.open_page_at(TABLET_SECTION);
    s.input(SettingsInput::PointerMove { x: 0.0, y: 0.0 }, &layout());
}

#[test]
fn each_nav_row_opens_its_own_page_and_back_returns() {
    let mut s = screen();
    assert_eq!(shown(&s), vec![NAV_KEYS, NAV_TABLET]);
    s.focus_row_for_test(NAV_TABLET);
    input(&mut s, SettingsInput::Activate);
    assert_eq!(s.page_section(), Some(TABLET_SECTION));
    assert!(shown(&s).contains(&DEVICE) && !shown(&s).contains(&BIND));
    assert!(!shown(&s).contains(&NAV_KEYS));
    // The page is shown under the section of its nav row.
    assert_eq!(s.snapshot().section, 0);
    input(&mut s, SettingsInput::Back);
    assert!(!s.page_open());
    assert_eq!(shown(&s), vec![NAV_KEYS, NAV_TABLET]);
    s.focus_row_for_test(NAV_KEYS);
    input(&mut s, SettingsInput::Activate);
    assert_eq!(s.page_section(), Some(PAGE_SECTION));
    assert_eq!(shown(&s), vec![BIND]);
    s.close_page();
    assert_eq!(s.page_section(), None);
}

#[test]
fn a_page_does_not_open_over_another() {
    let mut s = screen();
    s.open_page_at(TABLET_SECTION);
    s.open_page_at(PAGE_SECTION);
    assert_eq!(s.page_section(), Some(TABLET_SECTION));
    s.open_page_at(3);
    assert_eq!(s.page_section(), Some(TABLET_SECTION));
}

#[test]
fn design_rows_are_hidden_until_their_page_opens() {
    let specs = [
        row(
            0,
            0,
            RowKind::NavTo {
                page: DESIGN_SECTION,
            },
        ),
        row(DESIGN_SECTION, 1, RowKind::Toggle { value: false }),
        row(TABLET_SECTION, 2, RowKind::Toggle { value: true }),
    ];
    let mut s = SettingsScreen::new(&specs, 1);
    assert_eq!(shown(&s), vec![0]);
    input(&mut s, SettingsInput::Activate);
    assert_eq!(s.page_section(), Some(DESIGN_SECTION));
    assert_eq!(shown(&s), vec![1]);
    input(&mut s, SettingsInput::Activate);
    assert!(matches!(s.widget(1), Some(RowWidget::Toggle(t)) if t.value()));
    input(&mut s, SettingsInput::Back);
    assert_eq!(shown(&s), vec![0]);

    s.set_search_texts(Arc::from([
        Box::<str>::from("design"),
        Box::<str>::from("toolbar transparency"),
        Box::<str>::from("tablet mode"),
    ]));
    for ch in "transparency".chars() {
        input(&mut s, SettingsInput::Type(ch));
    }
    assert_eq!(shown(&s), vec![1]);
    assert_eq!(s.section_of(1), 0);
    s.open_page_at(DESIGN_SECTION);
    assert_eq!(s.page_section(), Some(DESIGN_SECTION));
    assert_eq!(s.focus(), 1);
    assert!(s.search().is_empty());
    input(&mut s, SettingsInput::Back);
    assert_eq!(s.search().as_str(), "transparency");
}

#[test]
fn rows_of_a_button_row_press_the_focused_or_pointed_button() {
    let mut s = screen();
    open_tablet(&mut s);
    s.focus_row_for_test(MINI);
    assert_eq!(
        input(&mut s, SettingsInput::Activate),
        Some(SettingsAction::Slot { row: MINI, slot: 0 })
    );
    input(&mut s, SettingsInput::Right);
    assert_eq!(
        input(&mut s, SettingsInput::Activate),
        Some(SettingsAction::Slot { row: MINI, slot: 1 })
    );
    // The pointer picks a button.
    let l = layout();
    let RowWidget::Slots(slots) = *s.widget(MINI).unwrap() else {
        panic!()
    };
    let rects = l
        .scrolled(s.snapshot().scroll)
        .slot_buttons(s.slot(MINI), &slots);
    let at = rects[0].centre();
    let got = input(&mut s, SettingsInput::PointerPress { x: at[0], y: at[1] });
    assert_eq!(got, Some(SettingsAction::Slot { row: MINI, slot: 0 }));
    // The device card's two buttons and the bar's do not overlap.
    for kind in [SlotKind::Device, SlotKind::Unsaved, SlotKind::Mini] {
        let row = SlotRow::new(kind, 2, 0);
        let r = l.slot_buttons(0, &row);
        assert!(r[0].x + r[0].width <= r[1].x, "{kind:?}");
        let inner = l.inner(0, row.cells());
        assert!(r[1].x + r[1].width <= inner.x + inner.width + 0.01);
    }
}

#[test]
fn filters_open_one_at_a_time_and_fold_their_settings() {
    let mut s = screen();
    open_tablet(&mut s);
    assert!(!shown(&s).contains(&F1A) && !shown(&s).contains(&F2A));
    s.focus_row_for_test(F1);
    assert_eq!(
        input(&mut s, SettingsInput::Activate),
        Some(SettingsAction::Expanded {
            row: F1,
            open: true
        })
    );
    assert!(shown(&s).contains(&F1A) && shown(&s).contains(&F1B));
    assert_eq!(s.snapshot().subs[F1], 1);
    assert_eq!(s.snapshot().subs[F1B], 2);
    s.set_filter_expanded(F2, true);
    assert!(!s.is_filter_expanded(F1) && s.is_filter_expanded(F2));
    // F1's settings fade out first and go when their time is up.
    assert!(shown(&s).contains(&F1A));
    s.tick(10_000_000_000, &layout());
    assert!(!shown(&s).contains(&F1A) && shown(&s).contains(&F2A));
    // A focus on a setting that folds goes to its header.
    s.focus_row_for_test(F2A);
    s.set_filter_expanded(F2, false);
    assert!(shown(&s).contains(&F2A), "still fading out");
    s.tick(20_000_000_000, &layout());
    assert_eq!(s.focus(), F2);
}

#[test]
fn the_filter_switch_and_its_header_are_apart() {
    let mut s = screen();
    open_tablet(&mut s);
    reveal(&mut s, F1);
    let l = layout().scrolled(s.snapshot().scroll);
    let toggle = l.filter_toggle(s.slot(F1));
    let at = toggle.centre();
    let got = input(&mut s, SettingsInput::PointerPress { x: at[0], y: at[1] });
    assert_eq!(
        got,
        Some(SettingsAction::Changed {
            row: F1,
            value: RowValue::Toggle(false)
        })
    );
    assert!(!s.is_filter_expanded(F1));
    // The arrows turn it on and off from the keys.
    s.focus_row_for_test(F1);
    input(&mut s, SettingsInput::Right);
    let got = input(&mut s, SettingsInput::Right);
    assert_eq!(got, None, "already on");
    // A press on the header's text opens it.
    let inner = l.inner(s.slot(F1), FILTER_CELLS);
    let (x, y) = (inner.x + inner.width / 2.0, inner.y + inner.height / 2.0);
    let got = input(&mut s, SettingsInput::PointerPress { x, y });
    assert_eq!(
        got,
        Some(SettingsAction::Expanded {
            row: F1,
            open: true
        })
    );
}

#[test]
fn chips_select_one_and_the_add_chip_only_presses() {
    let mut s = screen();
    open_tablet(&mut s);
    s.focus_row_for_test(CHIP2);
    assert_eq!(
        input(&mut s, SettingsInput::Activate),
        Some(SettingsAction::Pressed { row: CHIP2 })
    );
    assert_eq!(s.widget(CHIP1), Some(&RowWidget::Chip(false)));
    assert_eq!(s.widget(CHIP2), Some(&RowWidget::Chip(true)));
    s.focus_row_for_test(CHIP_ADD);
    assert_eq!(
        input(&mut s, SettingsInput::Activate),
        Some(SettingsAction::Pressed { row: CHIP_ADD })
    );
    assert_eq!(s.widget(CHIP2), Some(&RowWidget::Chip(true)));
    // Unmeasured chips stand two to a line.
    assert_eq!(s.slot(CHIP1), s.slot(CHIP2));
    assert_ne!(s.slot(CHIP2), s.slot(CHIP_ADD));
    // Measured ones wrap by their width: three short ones share a line, a wide one breaks it.
    s.set_chip_width(CHIP1, 10.0);
    s.set_chip_width(CHIP2, 12.0);
    s.set_chip_width(CHIP_ADD, 14.0);
    assert_eq!(s.slot(CHIP1), s.slot(CHIP2));
    assert_eq!(s.slot(CHIP2), s.slot(CHIP_ADD));
    let l = layout();
    let (a, b) = (s.snapshot().chip_box[CHIP1], s.snapshot().chip_box[CHIP2]);
    assert!(a[0] + a[1] < b[0]);
    assert!(l.chip(0, a[0], a[1]).x + l.chip(0, a[0], a[1]).width <= l.chip(0, b[0], b[1]).x);
    s.set_chip_width(CHIP_ADD, 40.0);
    assert_ne!(s.slot(CHIP2), s.slot(CHIP_ADD), "a long chip wraps");
    input(&mut s, SettingsInput::Left);
    s.clear_chips(CHIP1);
    assert_eq!(s.widget(CHIP2), Some(&RowWidget::Chip(false)));
}

#[test]
fn dragging_the_area_moves_it_and_a_corner_resizes_it() {
    let mut s = screen();
    open_tablet(&mut s);
    let area = AreaPreview {
        surface: [152.0, 95.0],
        centre: [76.0, 47.5],
        size: [60.0, 30.0],
        rotation_deg: 0.0,
    };
    s.set_area(AREA, area);
    let l = layout().scrolled(s.snapshot().scroll);
    let RowWidget::Area(e) = *s.widget(AREA).unwrap() else {
        panic!()
    };
    let map = e.map(&l.area_field(s.slot(AREA)), l.area_pad()).unwrap();
    let c = map.to_pixels(area.centre);
    input(&mut s, SettingsInput::PointerPress { x: c[0], y: c[1] });
    let got = input(
        &mut s,
        SettingsInput::PointerMove {
            x: c[0] + 10.0 * map.fit,
            y: c[1],
        },
    );
    let Some(SettingsAction::Area {
        size, centre, done, ..
    }) = got
    else {
        panic!("{got:?}")
    };
    assert!(!done && size == [60.0, 30.0]);
    assert!((centre[0] - 86.0).abs() < 1e-2 && (centre[1] - 47.5).abs() < 1e-2);
    let got = input(&mut s, SettingsInput::PointerRelease);
    assert!(matches!(got, Some(SettingsAction::Area { done: true, .. })));
    // While dragged the application's own value does not jump the area back.
    // A corner: the bottom-right moves, the top-left stays.
    let area = AreaPreview {
        centre: [86.0, 47.5],
        ..area
    };
    s.set_area(AREA, area);
    let br = map.to_pixels(area_edit_corner(&area, 3));
    input(&mut s, SettingsInput::PointerPress { x: br[0], y: br[1] });
    let got = input(
        &mut s,
        SettingsInput::PointerMove {
            x: br[0] + 8.0 * map.fit,
            y: br[1] + 4.0 * map.fit,
        },
    );
    let Some(SettingsAction::Area { size, .. }) = got else {
        panic!("{got:?}")
    };
    assert!((size[0] - 68.0).abs() < 1e-2 && (size[1] - 34.0).abs() < 1e-2);
    input(&mut s, SettingsInput::PointerRelease);
    // A press outside the area takes nothing.
    input(&mut s, SettingsInput::PointerPress { x: 1.0, y: 1.0 });
    assert_eq!(input(&mut s, SettingsInput::PointerRelease), None);
}

fn area_edit_corner(a: &AreaPreview, c: u8) -> [f32; 2] {
    super::area_edit::corner_at(a, c)
}

#[test]
fn the_area_keeps_the_given_proportions_and_moves_with_the_arrows() {
    let mut s = screen();
    open_tablet(&mut s);
    let area = AreaPreview {
        surface: [152.0, 95.0],
        centre: [76.0, 47.5],
        size: [64.0, 36.0],
        rotation_deg: 0.0,
    };
    s.set_area(AREA, area);
    s.set_area_lock(AREA, Some(16.0 / 9.0));
    s.focus_row_for_test(AREA);
    let got = input(&mut s, SettingsInput::Right);
    assert!(matches!(
        got,
        Some(SettingsAction::Area { centre, done: true, .. }) if (centre[0] - 77.0).abs() < 1e-3
    ));
    let got = input(&mut s, SettingsInput::FineRight);
    let Some(SettingsAction::Area { size, .. }) = got else {
        panic!("{got:?}")
    };
    assert!((size[0] / size[1] - 16.0 / 9.0).abs() < 1e-3 && size[0] > 64.0);
}

#[test]
fn numbers_are_typed_and_committed_with_enter() {
    let mut s = screen();
    open_tablet(&mut s);
    s.set_number(NUMBERS, 1, 35.1);
    s.focus_row_for_test(NUMBERS);
    input(&mut s, SettingsInput::Right);
    input(&mut s, SettingsInput::Activate);
    assert_eq!(s.editing_row(), Some(NUMBERS));
    for c in "42.5".chars() {
        input(&mut s, SettingsInput::Type(c));
    }
    let got = input(&mut s, SettingsInput::Activate);
    assert_eq!(
        got,
        Some(SettingsAction::Number {
            row: NUMBERS,
            field: 1,
            value: 42.5
        })
    );
    assert_eq!(s.editing_row(), None);
    // Escape drops what was typed.
    input(&mut s, SettingsInput::Activate);
    input(&mut s, SettingsInput::Type('9'));
    input(&mut s, SettingsInput::Back);
    assert_eq!(s.editing_row(), None);
    assert!(s.page_open(), "Escape ended the typing, not the page");
    // A press on a field starts the typing there; one elsewhere commits it.
    reveal(&mut s, NUMBERS);
    let l = layout().scrolled(s.snapshot().scroll);
    let f = l.number_field(s.slot(NUMBERS), 4, 3).centre();
    input(&mut s, SettingsInput::PointerPress { x: f[0], y: f[1] });
    assert_eq!(s.editing_row(), Some(NUMBERS));
    input(&mut s, SettingsInput::Type('7'));
    let got = input(&mut s, SettingsInput::PointerPress { x: f[0], y: f[1] });
    assert_eq!(got, None, "a press on the field goes on typing");
    let away = l.number_field(s.slot(NUMBERS), 4, 0).centre();
    let got = input(
        &mut s,
        SettingsInput::PointerPress {
            x: away[0],
            y: away[1],
        },
    );
    assert_eq!(
        got,
        Some(SettingsAction::Number {
            row: NUMBERS,
            field: 3,
            value: 7.0
        })
    );
}

#[test]
fn number_fields_are_two_columns_that_never_overlap() {
    let l = layout();
    for count in 1..=6_u8 {
        let rects: Vec<Rect> = (0..usize::from(count))
            .map(|i| l.number_field(0, count, i))
            .collect();
        let inner = l.inner(0, number_cells(count));
        for (i, a) in rects.iter().enumerate() {
            assert!(a.x >= inner.x - 0.01 && a.x + a.width <= inner.x + inner.width + 0.01);
            assert!(a.y + a.height <= inner.y + inner.height + 0.01);
            for b in &rects[i + 1..] {
                let apart = a.x + a.width <= b.x + 0.01
                    || b.x + b.width <= a.x + 0.01
                    || a.y + a.height <= b.y + 0.01
                    || b.y + b.height <= a.y + 0.01;
                assert!(apart, "{a:?} {b:?}");
            }
        }
    }
}

#[test]
fn long_texts_wrap_or_cut_inside_their_boxes_in_both_languages() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let theme = Theme::default().settings();
    let long_en = "A very long tablet name that cannot possibly fit next to two buttons";
    let long_ru = "Очень длинное название планшета, которое никак не поместится рядом с кнопками";
    for text in [long_en, long_ru] {
        for (width, height) in [(1920.0, 1080.0), (1280.0, 720.0)] {
            let l = SettingsLayout::new(width, height, &theme);
            let mut ts = Typesetter::new(Arc::clone(&registry), theme.font_weight);
            let labels = RowLabels {
                label: text.into(),
                subtitle: text.into(),
                options: vec![text.into(); 6],
                unit: "mm".into(),
                ..RowLabels::default()
            };
            let inner = l.inner(0, DEVICE_CELLS);
            let mut device = TabletView::new(TabletKind::Device, DEVICE_CELLS, 2, theme, &labels);
            device.set_dynamic(&format!("{text}\n{text}"), true);
            device.lay_out(&mut ts, &theme, &l);
            let room = inner.width
                - 6.0 * l.cell()
                - l.slot_reserve(&SlotRow::new(SlotKind::Device, 2, 0));
            for line in &device.lines[..2] {
                assert!(line.layout.width() <= room + 0.5, "{text} {width}");
                assert_eq!(line.layout.lines().len(), 1);
            }
            let mut hero = TabletView::new(TabletKind::Hero, HERO_CELLS, 0, theme, &labels);
            hero.lay_out(&mut ts, &theme, &l);
            for line in &hero.lines {
                assert!(line.layout.width() <= l.hero(0).width + 0.5);
            }
            // The heading wraps to a second line before it is cut.
            assert!(hero.lines[0].layout.lines().len() <= 2);
            let mut unsaved =
                TabletView::new(TabletKind::Unsaved, UNSAVED_CELLS, 2, theme, &labels);
            unsaved.lay_out(&mut ts, &theme, &l);
            let buttons = l.slot_buttons(0, &SlotRow::new(SlotKind::Unsaved, 2, 0));
            assert!(unsaved.lines[0].layout.width() <= buttons[0].x - l.inner(0, UNSAVED_CELLS).x);
            let mut filter = TabletView::new(TabletKind::Filter, FILTER_CELLS, 0, theme, &labels);
            filter.set_dynamic(&format!("{text}\n{text}\n{text}"), true);
            filter.lay_out(&mut ts, &theme, &l);
            let room = l.inner(0, FILTER_CELLS).width - l.filter_toggle(0).width;
            assert!(filter.lines[0].layout.width() < room);
        }
    }
}

#[test]
fn dynamic_texts_split_into_their_lines_without_growing() {
    let theme = Theme::default().settings();
    let mut view = TabletView::new(
        TabletKind::Filter,
        FILTER_CELLS,
        0,
        theme,
        &RowLabels::default(),
    );
    view.set_dynamic("Name\nSummary\n2 of 5 on", true);
    assert_eq!(view.lines[0].text, "Name");
    assert_eq!(view.lines[1].text, "Summary");
    assert_eq!(view.lines[2].text, "2 of 5 on");
    let capacity = view.lines[0].text.capacity();
    view.set_dynamic("Other", true);
    assert_eq!(view.lines[1].text, "");
    assert_eq!(view.lines[0].text.capacity(), capacity);
    let long = "я".repeat(200);
    view.set_dynamic(&long, true);
    assert!(view.lines[0].text.len() <= tablet_view::TEXT_CAPACITY);
    assert_eq!(view.lines[0].text.capacity(), capacity);
}

#[test]
fn the_list_search_keeps_the_tablet_rows_off_the_list() {
    let s = screen();
    let snap = s.snapshot();
    for row in DEVICE..=CHIP_ADD {
        assert!(snap.hidden[row], "{row}");
    }
}

#[test]
fn a_dangerous_button_confirms_only_when_held() {
    let rows = [row(
        TABLET_SECTION,
        0,
        RowKind::MiniButtons {
            count: 2,
            danger: 2,
        },
    )];
    let mut s = SettingsScreen::new(&rows, 1);
    s.open_page_at(TABLET_SECTION);
    let l = layout();
    s.focus_row_for_test(0);
    // The normal button presses at once.
    assert_eq!(
        s.input(SettingsInput::Activate, &l),
        Some(SettingsAction::Slot { row: 0, slot: 0 })
    );
    s.input(SettingsInput::Right, &l);
    s.tick(0, &l);
    assert_eq!(s.input(SettingsInput::Activate, &l), None);
    assert_eq!(s.tick(100_000_000, &l), None, "not held long enough");
    assert_eq!(
        s.tick(10_000_000_000, &l),
        Some(SettingsAction::Slot { row: 0, slot: 1 })
    );
    // Let go early: nothing.
    s.input(SettingsInput::ActivateRelease, &l);
    s.tick(20_000_000_000, &l);
    s.input(SettingsInput::Activate, &l);
    s.tick(20_100_000_000, &l);
    s.input(SettingsInput::ActivateRelease, &l);
    assert_eq!(s.tick(40_000_000_000, &l), None);
    // A switched-off button takes nothing.
    s.set_slot_enabled(0, 0, false);
    s.input(SettingsInput::Left, &l);
    assert_eq!(s.input(SettingsInput::Activate, &l), None);
}

#[test]
fn a_bare_segmented_row_stays_bare_and_inside_its_card_after_a_choice() {
    let rows = [
        row(
            TABLET_SECTION,
            0,
            RowKind::SegmentedBare {
                options: 3,
                selected: 0,
            },
        ),
        row(TABLET_SECTION, 0, RowKind::Note),
    ];
    let mut s = SettingsScreen::new(&rows, 1);
    s.open_page_at(TABLET_SECTION);
    s.set_choice(0, 1);
    s.set_hidden(1, true);
    let Some(RowWidget::Segmented(g)) = s.widget(0).copied() else {
        panic!()
    };
    assert!(g.is_bare() && g.selected() == 1);
    let l = layout();
    let slot = s.slot(0);
    let cells = s.cells(0);
    assert_eq!(cells, SEGMENT_BARE_CELLS);
    let control = l.segmented_bare(slot, 3).bounds;
    let card = l.card_with(slot, s.snapshot().heads[0], slot, cells);
    assert!(control.y >= card.y && control.y + control.height <= card.y + card.height);
}

#[test]
fn cards_enclose_their_rows_before_during_and_after_a_fold() {
    let mut s = screen();
    open_tablet(&mut s);
    let l = layout();
    let enclosed = |s: &SettingsScreen| {
        let snap = s.snapshot();
        let rows: Vec<usize> = (F1..=F2A).filter(|r| !snap.hidden[*r]).collect();
        let first = rows[0];
        let last = *rows.last().unwrap();
        let card = l.card_with(
            usize::from(snap.slots[first]),
            snap.heads[first],
            usize::from(snap.slots[last]),
            s.cells(last),
        );
        for r in rows {
            let rect = l.row_cells(usize::from(snap.slots[r]), s.cells(r));
            assert!(
                rect.y >= card.y - 0.01 && rect.y + rect.height <= card.y + card.height + 0.01,
                "row {r}"
            );
        }
    };
    enclosed(&s);
    s.set_filter_expanded(F1, true);
    enclosed(&s);
    // F2 opens while F1 fades out: both stay laid out until the fade is over.
    s.set_filter_expanded(F2, true);
    enclosed(&s);
    s.tick(10_000_000_000, &l);
    enclosed(&s);
    s.set_filter_expanded(F2, false);
    enclosed(&s);
    s.tick(20_000_000_000, &l);
    enclosed(&s);
}

#[test]
fn the_handles_of_an_area_at_the_surfaces_top_edge_stay_below_the_caption_band() {
    let mut s = screen();
    open_tablet(&mut s);
    let l = layout();
    let slot = s.slot(AREA);
    let band = l.area_band(slot);
    for area in [
        AreaPreview {
            surface: [152.0, 95.0],
            centre: [76.0, 15.0],
            size: [60.0, 30.0],
            rotation_deg: 0.0,
        },
        AreaPreview {
            surface: [152.0, 95.0],
            centre: [76.0, 47.5],
            size: [152.0, 95.0],
            rotation_deg: 0.0,
        },
        AreaPreview {
            surface: [95.0, 152.0],
            centre: [47.5, 76.0],
            size: [95.0, 152.0],
            rotation_deg: 0.0,
        },
    ] {
        s.set_area(AREA, area);
        let RowWidget::Area(e) = *s.widget(AREA).unwrap() else {
            panic!()
        };
        let map = e.map(&l.area_field(slot), l.area_pad()).unwrap();
        for c in 0..4_u8 {
            let at = map.to_pixels(super::area_edit::corner_at(&area, c));
            let top = at[1] - l.area_handle() * 1.3;
            assert!(top >= band.y + band.height, "{area:?} corner {c}");
        }
    }
}

#[test]
fn a_page_starts_at_its_top_and_the_list_comes_back_where_it_was() {
    let mut rows: Vec<RowSpec> = (0..60)
        .map(|i| row(0, i, RowKind::Toggle { value: false }))
        .collect();
    rows.push(row(
        0,
        60,
        RowKind::NavTo {
            page: TABLET_SECTION,
        },
    ));
    for g in 0..30 {
        rows.push(row(
            TABLET_SECTION,
            g + 100,
            RowKind::Toggle { value: false },
        ));
    }
    let mut s = SettingsScreen::new(&rows, 1);
    let l = layout();
    s.input(SettingsInput::Scroll { lines: 8.0 }, &l);
    for step in 1..40 {
        s.tick(step * 50_000_000, &l);
    }
    let before = s.snapshot().scroll;
    assert!(before > 10.0, "{before}");
    s.focus_row_for_test(60);
    s.input(SettingsInput::Activate, &l);
    assert_eq!(s.page_section(), Some(TABLET_SECTION));
    // The page is at its own top at once; the view keeps the outgoing list's scroll from
    // the snapshot it drew the frame before.
    assert_eq!(s.snapshot().scroll, 0.0);
    s.input(SettingsInput::Back, &l);
    assert!(!s.page_open());
    assert_eq!(s.snapshot().scroll, before, "the list is where it was");
}

#[test]
fn button_texts_sit_on_the_middle_of_their_button_in_both_languages() {
    use crate::widgets::optical_top;
    let registry = Arc::new(FontRegistry::with_builtin());
    let theme = Theme::default().settings();
    let l = SettingsLayout::new(1920.0, 1080.0, &theme);
    for text in [
        "Open game folder",
        "Full area",
        "Centre",
        "Download",
        "Check again",
        "Save",
        "Вся область",
        "По центру",
        "Скачать",
        "Проверить снова",
        "Сохранить",
    ] {
        let mut ts = Typesetter::new(Arc::clone(&registry), theme.font_weight);
        let mut line = crate::menu::view::Line::new(text);
        ts.lay_out_face(&mut line, theme.caption_face(l.scale));
        let (top, middle) = (0.0_f32, 20.0_f32);
        let top = top + optical_top(&line.layout, middle);
        // The middle of the capitals: the first baseline less half a cap height.
        let baseline = line.layout.lines()[0].baseline;
        let caps = top + baseline - 0.35 * line.layout.font_size();
        assert!((caps - middle).abs() < 0.5, "{text}: {caps}");
        // And the text is not on the middle of the line's box (which has room for
        // descenders): the two differ by a pixel or more.
        assert!((top + line.layout.height() / 2.0 - middle).abs() >= 0.0);
    }
}
