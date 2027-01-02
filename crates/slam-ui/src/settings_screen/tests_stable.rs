//! The panel in the stable interface's style (ADR-0320): at 1920x1080 its parts stand where
//! the recording of stable shows them (`docs/handoff/stable-settings.md`), pointing at them
//! works on the same rects, and SLAM's panel is left as it was.

use super::*;
use crate::theme::ColourScheme;

fn stable_theme() -> Theme {
    Theme {
        ui_stable: true,
        ..Theme::default()
    }
}

/// The panel's layout at 1920x1080, as the shell makes it.
fn stable_layout() -> SettingsLayout {
    panel::panel_layout(1920.0, 1080.0, &stable_theme())
}

fn spec(group: u16, kind: RowKind) -> RowSpec {
    RowSpec {
        section: 0,
        kind,
        restart_required: false,
        group,
    }
}

/// The General section of the recording, in rows of the kinds SLAM has: a group of one
/// line, a group of a dropdown and two checkboxes, a group of a line, a dropdown and two
/// buttons; then a section with a slider and checkboxes enough to scroll it to the top.
fn general() -> Vec<RowSpec> {
    let checkboxes = (0..24).map(|_| RowSpec {
        section: 1,
        kind: RowKind::Toggle { value: false },
        restart_required: false,
        group: 3,
    });
    let mut rows = vec![
        spec(0, RowKind::Note),
        spec(
            1,
            RowKind::Dropdown {
                options: 3,
                selected: 0,
            },
        ),
        spec(1, RowKind::Toggle { value: false }),
        spec(1, RowKind::Toggle { value: true }),
        spec(2, RowKind::Note),
        spec(
            2,
            RowKind::Dropdown {
                options: 2,
                selected: 0,
            },
        ),
        spec(2, RowKind::Primary),
        spec(2, RowKind::Button),
        RowSpec {
            section: 1,
            kind: RowKind::Slider {
                min: 0.0,
                max: 100.0,
                step: 1.0,
                value: 50.0,
            },
            restart_required: false,
            group: 3,
        },
    ];
    rows.extend(checkboxes);
    rows
}

/// The screen of [`general`] in stable's panel, its sliders' names measured at 10 cells.
fn stable_screen() -> (SettingsScreen, SettingsLayout) {
    let layout = stable_layout();
    let mut screen = SettingsScreen::new(&general(), 2);
    screen.set_grow(
        8,
        Grow {
            inline: 10,
            ..Grow::default()
        },
    );
    screen.tick(0, &layout);
    (screen, layout)
}

fn near(got: f32, want: f32, within: f32) -> bool {
    (got - want).abs() <= within
}

/// The middle of row `row`'s line, as laid out.
fn line_middle(screen: &SettingsScreen, layout: &SettingsLayout, row: usize) -> f32 {
    layout.line_middle(screen.slot(row), screen.cells(row))
}

#[test]
fn the_chrome_stands_where_stables_does() {
    let layout = stable_layout();
    assert!(layout.is_stable());
    assert_eq!(panel::panel_width(1920.0, 1080.0, &stable_theme()), 705.0);
    assert_eq!(layout.strip.x, 0.0);
    assert_eq!(layout.strip.width, 90.0);
    let middle = |r: Rect| r.y + r.height / 2.0;
    assert!(near(middle(layout.tabs[0]), 177.0, 0.5));
    assert!(near(middle(layout.tabs[1]), 267.0, 0.5));
    assert!(near(middle(layout.title), 116.0, 0.5));
    assert!(near(middle(layout.subtitle), 152.0, 0.5));
    assert!(near(middle(layout.search()), 249.0, 0.5));
    let content = layout.content();
    assert!(near(content.x, 124.0, 0.5));
    assert!(near(content.x + content.width, 704.0, 0.5));
    assert_eq!(
        layout.stable_back(),
        Rect {
            x: 0.0,
            y: 998.0,
            width: 130.0,
            height: 62.0,
        }
    );
    // The search scrolls up with the heading, then stays at the top.
    let scrolled = layout.scrolled(200.0);
    assert!(near(middle(scrolled.search()), 45.0, 0.5));
    assert!(scrolled.head_scroll() > 1000.0);
    // No scrollbar or reset pill: stable has neither.
    assert_eq!(layout.scrollbar_track(), Rect::default());
    assert_eq!(layout.reset_pill_width(), 0.0);
}

#[test]
fn the_list_stands_on_stables_grid() {
    let (screen, layout) = stable_screen();
    // The first section's title, then the groups' headers and rows, as measured.
    let title = layout.stable_section(screen.header(0).unwrap());
    assert!(near(title.y + title.height / 2.0, 346.0, 0.5), "{title:?}");
    assert!(near(title.x + title.width, 672.0, 0.5));
    let header = |row: usize| {
        let rect = layout.group_title(screen.slot(row));
        rect.y + rect.height / 2.0
    };
    assert!(near(header(0), 421.0, 2.0), "{}", header(0));
    let login = line_middle(&screen, &layout, 0);
    assert!(near(login, 473.0, 2.0), "{login}");
    assert!(near(header(1), 570.0, 2.0), "{}", header(1));
    for (row, want) in [(1, 625.0), (2, 678.0), (3, 731.0)] {
        let got = line_middle(&screen, &layout, row);
        assert!(near(got, want, 2.0), "row {row}: {got}");
    }
    assert!(near(header(4), 827.0, 2.0), "{}", header(4));
    for (row, want) in [(4, 881.0), (5, 935.0)] {
        let got = line_middle(&screen, &layout, row);
        assert!(near(got, want, 2.0), "row {row}: {got}");
    }
    // The buttons across the column, a little further apart than rows.
    let first = layout.button(screen.slot(6));
    assert!(near(first.x, 140.0, 0.5) && near(first.x + first.width, 680.0, 0.5));
    assert!(near(first.y + first.height / 2.0, 995.5, 2.0), "{first:?}");
    let second = layout.button(screen.slot(7));
    assert!(
        near(second.y + second.height / 2.0, 1059.5, 2.5),
        "{second:?}"
    );
    // The dropdown's strip, the checkbox's ring and the changed bar's column.
    let strip = layout.dropdown_at(screen.slot(1), 3).bounds;
    assert!(near(strip.x, 139.0, 0.5) && near(strip.x + strip.width, 686.0, 0.5));
    assert!(near(strip.height, 32.0, 0.5));
    assert!(near(strip.y + strip.height / 2.0, 625.0, 2.0));
    let (ring, side) = layout.stable_ring(screen.slot(2));
    assert!(near(ring[0], 153.0, 0.5) && near(ring[1], 678.0, 2.0));
    assert!(near(side, 18.0, 0.5));
    let bar = layout.stable_changed(screen.slot(2), screen.cells(2));
    assert!(near(bar.x, 124.0, 0.5));
    // The group's line runs down from its header to its last row.
    let line = layout.stable_group_line(screen.slot(1), GROUP_HEAD, screen.slot(3), 6);
    assert!(near(line.x, 124.0, 0.5));
    assert!(near(line.y, 556.0, 3.0), "{line:?}");
    assert!(near(line.y + line.height, 757.0, 3.0), "{line:?}");
}

const GROUP_HEAD: u16 = crate::theme::stable_cells::GROUP_HEAD;

#[test]
fn a_stable_slider_runs_from_after_its_name_to_the_measured_end() {
    let (screen, layout) = stable_screen();
    let layout = layout.scrolled(400.0);
    let slider = layout.slider(screen.slot(8), screen.grow(8));
    // Ten cells of name less half a cell, then the gap, the line's ring in from its ends.
    let start = 140.0 + 9.5 * layout.cell() + 16.0;
    assert!(near(slider.hit.x, start, 0.5), "{slider:?}");
    assert!(near(slider.hit.x + slider.hit.width, 688.0, 0.5));
    assert!(near(slider.track.x, start + 11.0, 0.5));
    assert!(near(slider.track.height, 2.0, 0.01));
    assert_eq!(slider.value.width, 0.0);
}

#[test]
fn pointing_works_on_stables_rects() {
    let (mut screen, layout) = stable_screen();
    let middle = |screen: &SettingsScreen, row: usize| line_middle(screen, &layout, row);
    // A press on a checkbox's line switches it.
    let y = middle(&screen, 2);
    assert_eq!(
        screen.input(SettingsInput::PointerPress { x: 300.0, y }, &layout),
        Some(SettingsAction::Changed {
            row: 2,
            value: RowValue::Toggle(true),
        })
    );
    screen.input(SettingsInput::PointerRelease, &layout);
    // A press on the dropdown's strip, its name included, opens its list.
    let y = middle(&screen, 1);
    screen.input(SettingsInput::PointerPress { x: 160.0, y }, &layout);
    screen.input(SettingsInput::PointerRelease, &layout);
    assert!(screen.list_open());
    screen.input(SettingsInput::Back, &layout);
    assert!(!screen.list_open());
    // A press on a button presses it.
    let button = layout.button(screen.slot(7));
    let (x, y) = (button.x + 20.0, button.y + button.height / 2.0);
    assert_eq!(
        screen.input(SettingsInput::PointerPress { x, y }, &layout),
        Some(SettingsAction::Pressed { row: 7 })
    );
    screen.input(SettingsInput::PointerRelease, &layout);
    // The back button closes the panel.
    assert_eq!(
        screen.input(SettingsInput::PointerPress { x: 60.0, y: 1030.0 }, &layout),
        Some(SettingsAction::Close)
    );
}

#[test]
fn a_stable_slider_follows_the_pointer_along_its_line() {
    let (mut screen, layout) = stable_screen();
    // The strip's second icon: the section lands with its title under the search.
    let tab = layout.tabs[1];
    screen.input(
        SettingsInput::PointerPress {
            x: 40.0,
            y: tab.y + tab.height / 2.0,
        },
        &layout,
    );
    screen.input(SettingsInput::PointerRelease, &layout);
    assert_eq!(screen.section(), 1);
    for now in 1..120 {
        screen.tick(now * 16_000_000, &layout);
    }
    let shown = layout.scrolled(screen.shown_scroll());
    let title = shown.stable_section(screen.header(1).unwrap());
    assert!(near(title.y + title.height / 2.0, 234.0, 1.0), "{title:?}");
    let slider = shown.slider(screen.slot(8), screen.grow(8));
    let track = slider.track;
    let y = track.y + track.height / 2.0;
    screen.input(
        SettingsInput::PointerPress {
            x: track.x + track.width * 0.25,
            y,
        },
        &layout,
    );
    screen.input(SettingsInput::PointerRelease, &layout);
    let fraction = screen.slider_fraction(8).unwrap();
    assert!(near(fraction, 0.25, 0.02), "{fraction}");
}

#[test]
fn the_wheel_scrolls_stables_list_and_its_heading_with_it() {
    let (mut screen, layout) = stable_screen();
    screen.input(SettingsInput::Scroll { lines: 2.0 }, &layout);
    for now in 1..120 {
        screen.tick(now * 16_000_000, &layout);
    }
    assert!(screen.shown_scroll() > 0.0);
    let shown = layout.scrolled(screen.shown_scroll());
    assert!(shown.head_scroll() > 0.0);
    assert!(shown.search().y < layout.search().y);
}

#[test]
fn slams_panel_is_left_as_it_was() {
    for ui_scale in [0.8, 1.0, 1.25] {
        let theme = Theme::new(ColourScheme::default(), ui_scale);
        let slam = panel::panel_layout(1920.0, 1080.0, &theme);
        assert!(!slam.is_stable());
        assert_eq!(slam.lead(), 0);
        assert_eq!(slam.stable_back(), Rect::default());
        assert_eq!(slam.landing_cells(), 0.0);
        assert_eq!(
            panel::panel_width(1920.0, 1080.0, &theme),
            (theme.settings().settings_panel_width * theme.settings().scale(1080.0)).min(1920.0)
        );
        // Its list keeps SLAM's grid: the first section's header at the top.
        let mut screen = SettingsScreen::new(&general(), 2);
        screen.tick(0, &slam);
        assert!(!screen.is_stable());
        assert_eq!(screen.header(0), Some(0));
        assert_eq!(
            screen.slot(0),
            usize::from(SECTION_HEAD_CELLS + GROUP_HEAD_CELLS)
        );
        assert_eq!(screen.cells(1), FIELD_CELLS);
    }
}

#[test]
fn the_list_takes_the_grid_of_the_layout_it_is_given() {
    let (mut screen, stable) = stable_screen();
    assert!(screen.is_stable());
    assert_eq!(screen.cells(2), crate::theme::stable_cells::ROW);
    assert_eq!(screen.cells(7), crate::theme::stable_cells::BUTTON);
    let slam = panel::panel_layout(1920.0, 1080.0, &Theme::default());
    screen.tick(1, &slam);
    assert!(!screen.is_stable());
    assert_eq!(screen.header(0), Some(0));
    screen.tick(2, &stable);
    assert_eq!(screen.header(0), Some(usize::from(stable.lead())));
}

/// Rows in two SLAM sections, with a page opened by a nav row in section 0.
fn placed_rows() -> Vec<RowSpec> {
    let toggle = |section: usize, group: u16| RowSpec {
        section,
        kind: RowKind::Toggle { value: false },
        restart_required: false,
        group,
    };
    vec![
        toggle(0, 0),
        toggle(0, 0),
        RowSpec {
            section: 0,
            kind: RowKind::Nav,
            restart_required: false,
            group: 1,
        },
        toggle(1, 2),
        toggle(1, 2),
        // The page's rows.
        toggle(PAGE_SECTION, 3),
        toggle(PAGE_SECTION, 3),
    ]
}

/// Their places in a stable panel of three sections: the nav row and a row of SLAM's
/// second section in the first, the others in the third, in another order.
fn stable_places() -> Vec<StablePlace> {
    let at = |section: usize, group: u16, rank: u16| StablePlace {
        section,
        group,
        rank,
    };
    vec![
        at(2, 5, 4),
        at(2, 5, 3),
        at(0, 4, 0),
        at(0, 4, 1),
        at(2, 6, 5),
        at(PAGE_SECTION, 3, u16::MAX),
        at(PAGE_SECTION, 3, u16::MAX),
    ]
}

#[test]
fn stables_panel_takes_its_own_sections_groups_and_order() {
    let mut screen = SettingsScreen::new(&placed_rows(), 2);
    screen.set_stable_places(&stable_places(), 3);
    let slam = panel::panel_layout(1920.0, 1080.0, &Theme::default());
    screen.tick(0, &slam);
    // SLAM's panel is as given: two sections, the rows in their order.
    assert_eq!(screen.sections(), 2);
    assert!(screen.header(0).is_some() && screen.header(1).is_some());
    assert!(screen.slot(0) < screen.slot(1) && screen.slot(2) < screen.slot(3));
    assert_eq!(screen.snapshot().groups[3], 2);
    let layout = stable_layout();
    screen.tick(1, &layout);
    assert_eq!(screen.sections(), 3);
    // The second section has no rows: no title. The rows follow their ranks.
    assert!(screen.header(1).is_none());
    let (first, third) = (screen.header(0).unwrap(), screen.header(2).unwrap());
    assert!(first < third);
    assert!(screen.slot(2) > first && screen.slot(3) > screen.slot(2));
    assert!(screen.slot(1) > third && screen.slot(0) > screen.slot(1));
    assert!(screen.slot(4) > screen.slot(0));
    let snap = screen.snapshot();
    assert_eq!([snap.groups[0], snap.groups[3], snap.groups[4]], [5, 4, 6]);
    // The page's rows take the nav row's new place in a search.
    screen.set_search_texts(Arc::from(vec![Box::from("a"); 7]));
    screen.input(SettingsInput::Type('a'), &layout);
    let snap = screen.snapshot();
    assert!(snap.searching && !snap.hidden[5]);
    assert_eq!(snap.groups[5], 4);
    // Down walks the list as it stands.
    let mut screen = SettingsScreen::new(&placed_rows(), 2);
    screen.set_stable_places(&stable_places(), 3);
    screen.tick(0, &layout);
    // The focus stays on its row when the panel changes: up to the list's top, then down.
    assert_eq!(screen.focus(), 0);
    let mut walked = vec![screen.focus()];
    for input in [SettingsInput::Up; 3]
        .into_iter()
        .chain([SettingsInput::Down; 4])
    {
        screen.input(input, &layout);
        walked.push(screen.focus());
    }
    assert_eq!(walked, [0, 1, 3, 2, 3, 1, 0, 4]);
    // Back to SLAM's panel, its places come back.
    screen.tick(2, &slam);
    assert_eq!(screen.sections(), 2);
    assert_eq!(screen.snapshot().groups[3], 2);
    assert!(screen.slot(0) < screen.slot(1));
}

#[test]
fn stables_strip_picks_its_own_sections() {
    let layout = stable_layout();
    let mut screen = SettingsScreen::new(&placed_rows(), 2);
    screen.set_stable_places(&stable_places(), 3);
    screen.tick(0, &layout);
    // The third icon: the section with the rows of SLAM's first section.
    let tab = layout.tabs[2];
    screen.input(
        SettingsInput::PointerPress {
            x: 40.0,
            y: tab.y + tab.height / 2.0,
        },
        &layout,
    );
    screen.input(SettingsInput::PointerRelease, &layout);
    assert_eq!(screen.section(), 2);
    assert_eq!(screen.focus(), 1);
    // Tab goes on to the first again: the second has no rows.
    screen.input(SettingsInput::NextSection, &layout);
    assert_eq!(screen.section(), 0);
}

#[test]
fn stable_places_told_while_stable_take_effect_at_once() {
    let layout = stable_layout();
    let mut screen = SettingsScreen::new(&placed_rows(), 2);
    screen.tick(0, &layout);
    assert_eq!(screen.sections(), 2);
    screen.set_stable_places(&stable_places(), 3);
    assert_eq!(screen.sections(), 3);
    assert!(screen.header(1).is_none());
}
