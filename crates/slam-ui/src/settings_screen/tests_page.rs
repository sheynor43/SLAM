//! The key bindings page (ADR-0210): its rows are in `PAGE_SECTION`, hidden from the list.

use super::*;

const LEFT1: usize = 2;
const LEFT2: usize = 3;
const RIGHT1: usize = 4;
const RIGHT2: usize = 5;
const FPS: usize = 6;
const SHOT: usize = 7;
const RESET: usize = 8;
const NAV: usize = 1;

fn layout() -> SettingsLayout {
    SettingsLayout::new(1280.0, 720.0, &Theme::default())
}

fn input(s: &mut SettingsScreen, i: SettingsInput) -> Option<SettingsAction> {
    s.input(i, &layout())
}

fn bind(group: u16, value: KeyValue, alt: bool) -> RowSpec {
    RowSpec {
        section: PAGE_SECTION,
        kind: RowKind::Bind { value, alt },
        restart_required: false,
        group,
    }
}

fn screen() -> SettingsScreen {
    let main = |kind, group| RowSpec {
        section: 0,
        kind,
        restart_required: false,
        group,
    };
    let rows = [
        main(RowKind::Toggle { value: false }, 0),
        main(RowKind::Nav, 1),
        bind(2, KeyValue::Key(22), false),
        bind(2, KeyValue::Mouse(MouseKey::Left), true),
        bind(2, KeyValue::Key(7), false),
        bind(2, KeyValue::Empty, true),
        bind(3, KeyValue::Key(7), false),
        bind(3, KeyValue::Key(68), false),
        RowSpec {
            section: PAGE_SECTION,
            kind: RowKind::Hold,
            restart_required: false,
            group: 4,
        },
    ];
    SettingsScreen::new(&rows, 1)
}

fn names(s: &mut SettingsScreen) {
    // The lowercased texts of the actions (all languages) and of their keys.
    let texts: Vec<Box<str>> = [
        "",
        "edit key bindings",
        "left hit",
        "left hit",
        "right hit",
        "right hit",
        "toggle fps",
        "screenshot",
        "reset",
    ]
    .iter()
    .map(|t| Box::from(*t))
    .collect();
    s.set_search_texts(Arc::from(texts));
    let keys: Vec<Box<str>> = ["", "", "s", "mouse left", "d", "", "d", "f12", ""]
        .iter()
        .map(|t| Box::from(*t))
        .collect();
    s.set_key_texts(Arc::from(keys));
}

fn visible(s: &SettingsScreen) -> Vec<usize> {
    let snap = s.snapshot();
    (0..snap.len).filter(|i| !snap.hidden[*i]).collect()
}

fn open(s: &mut SettingsScreen) {
    s.focus = NAV;
    assert_eq!(input(s, SettingsInput::Activate), None);
    assert!(s.page_open());
}

#[test]
fn the_list_has_no_binding_rows_and_the_page_only_them() {
    let mut s = screen();
    assert_eq!(visible(&s), vec![0, NAV]);
    assert!(!s.page_open());
    open(&mut s);
    assert_eq!(
        visible(&s),
        vec![LEFT1, LEFT2, RIGHT1, RIGHT2, FPS, SHOT, RESET]
    );
    // The page has no section headers.
    assert!(s.snapshot().headers.iter().all(Option::is_none));
    // It starts on its first row, at its top.
    assert_eq!((s.focus(), s.scroll()), (LEFT1, 0.0));
}

#[test]
fn an_action_with_two_plates_stands_on_one_line() {
    let mut s = screen();
    open(&mut s);
    let snap = s.snapshot();
    assert_eq!(snap.slots[LEFT1], snap.slots[LEFT2]);
    assert_eq!((snap.columns[LEFT1], snap.columns[LEFT2]), (2, 1));
    assert_eq!(snap.slots[RIGHT1], snap.slots[RIGHT2]);
    assert_eq!(
        usize::from(snap.slots[RIGHT1] - snap.slots[LEFT1]),
        usize::from(TOGGLE_CELLS)
    );
    // Single rows have one plate and no column.
    assert_eq!((snap.columns[FPS], snap.columns[SHOT]), (0, 0));
    assert!(snap.slots[SHOT] > snap.slots[FPS]);
    // Left and Right move between the plates; Down goes to the next line.
    input(&mut s, SettingsInput::Right);
    assert_eq!(s.focus(), LEFT2);
    input(&mut s, SettingsInput::Left);
    assert_eq!(s.focus(), LEFT1);
    input(&mut s, SettingsInput::Right);
    input(&mut s, SettingsInput::Down);
    assert_eq!(s.focus(), RIGHT1);
}

#[test]
fn the_nav_button_opens_the_page_and_back_returns_to_the_same_place() {
    let mut s = screen();
    s.scroll = 3.0;
    s.shown = 3.0;
    s.focus = NAV;
    let (scroll, shown) = (s.scroll, s.shown);
    for open_with in [SettingsInput::Activate, {
        let r = layout().inner(s.slot(NAV), NAV_CELLS);
        SettingsInput::PointerPress {
            x: r.x + 5.0,
            y: r.y + r.height / 2.0,
        }
    }] {
        let mut s = s.clone();
        assert_eq!(s.input(open_with, &layout()), None);
        assert!(s.page_open());
        // Escape leaves for the list, not the screen.
        assert_eq!(input(&mut s, SettingsInput::Back), None);
        assert!(!s.page_open());
        assert_eq!(s.focus(), NAV);
        assert_eq!(
            (s.scroll, s.shown),
            (scroll.min(s.max_scroll()), shown.min(s.max_scroll()))
        );
    }
    // The back button does the same, and a list's Escape then closes the screen.
    open(&mut s);
    let back = layout().back_button();
    let (x, y) = (back.x + back.width / 2.0, back.y + back.height / 2.0);
    assert_eq!(input(&mut s, SettingsInput::PointerPress { x, y }), None);
    assert!(!s.page_open());
    assert_eq!(
        input(&mut s, SettingsInput::Back),
        Some(SettingsAction::Close)
    );
}

#[test]
fn the_page_searches_action_names_and_key_names_and_keeps_a_line_whole() {
    let mut s = screen();
    names(&mut s);
    open(&mut s);
    let type_text = |s: &mut SettingsScreen, text: &str| {
        for c in text.chars() {
            input(s, SettingsInput::Type(c));
        }
    };
    type_text(&mut s, "right");
    assert_eq!(visible(&s), vec![RIGHT1, RIGHT2]);
    // A search of the page is not the list's: no result counter, no section paths.
    assert!(!s.snapshot().searching && s.snapshot().page);
    assert_eq!(s.focus(), RIGHT1);
    // By key name: "mouse" finds the line of the action it is bound to, both plates.
    for _ in 0..5 {
        input(&mut s, SettingsInput::Erase);
    }
    type_text(&mut s, "mouse");
    assert_eq!(visible(&s), vec![LEFT1, LEFT2]);
    // "d" is the key of two actions on the page (and the start of "right hit"? no: names
    // are looked in too, so every row whose name or key has a d).
    for _ in 0..5 {
        input(&mut s, SettingsInput::Erase);
    }
    type_text(&mut s, "f12");
    assert_eq!(visible(&s), vec![SHOT]);
    // A changed binding is searched in again.
    let keys: Vec<Box<str>> = ["", "", "s", "f12", "d", "", "d", "f9", ""]
        .iter()
        .map(|t| Box::from(*t))
        .collect();
    s.set_key_texts(Arc::from(keys));
    assert_eq!(visible(&s), vec![LEFT1, LEFT2]);
}

#[test]
fn escape_cancels_listening_then_clears_the_search_then_leaves_the_page() {
    let mut s = screen();
    names(&mut s);
    open(&mut s);
    input(&mut s, SettingsInput::Type('s'));
    input(&mut s, SettingsInput::Type('h'));
    assert_eq!(s.search().as_str(), "sh");
    assert_eq!(visible(&s), vec![SHOT]);
    assert_eq!(s.focus(), SHOT);
    input(&mut s, SettingsInput::Activate);
    assert!(s.is_listening() && s.listening_row() == Some(SHOT));
    // The first Escape only stops the listening.
    assert_eq!(input(&mut s, SettingsInput::Back), None);
    assert!(!s.is_listening() && s.page_open() && !s.search().is_empty());
    // The second clears the search.
    assert_eq!(input(&mut s, SettingsInput::Back), None);
    assert!(s.page_open() && s.search().is_empty());
    assert_eq!(visible(&s).len(), 7);
    // The third leaves for the list; the fourth closes the screen.
    assert_eq!(input(&mut s, SettingsInput::Back), None);
    assert!(!s.page_open());
    assert_eq!(
        input(&mut s, SettingsInput::Back),
        Some(SettingsAction::Close)
    );
}

#[test]
fn listening_captures_and_clears_as_in_the_list_and_shows_its_line() {
    let mut s = screen();
    open(&mut s);
    s.set_hotkey_hints(true);
    let flat = s.snapshot().slots[FPS];
    input(&mut s, SettingsInput::Right);
    input(&mut s, SettingsInput::Down);
    input(&mut s, SettingsInput::Activate);
    assert_eq!(s.listening_row(), Some(RIGHT1));
    // The line under it takes room, for both plates of the action.
    let snap = s.snapshot();
    assert!(snap.hinted[RIGHT1] && snap.hinted[RIGHT2]);
    assert_eq!(snap.slots[FPS] - flat, 3);
    assert_eq!(
        input(&mut s, SettingsInput::Captured(KeyValue::Key(9))),
        Some(SettingsAction::KeyCaptured {
            row: RIGHT1,
            key: KeyValue::Key(9)
        })
    );
    // The line goes with the listening; without hints it never shows.
    assert!(!s.snapshot().hinted[RIGHT1]);
    input(&mut s, SettingsInput::Activate);
    assert_eq!(
        input(&mut s, SettingsInput::Clear),
        Some(SettingsAction::KeyCleared { row: RIGHT1 })
    );
    s.set_hotkey_hints(false);
    input(&mut s, SettingsInput::Activate);
    assert!(s.is_listening() && !s.snapshot().hinted[RIGHT1]);
}

#[test]
fn a_conflict_shows_a_line_and_its_button_takes_the_key_there() {
    let mut s = screen();
    open(&mut s);
    let conflicts: Vec<Box<str>> = ["", "", "", "", "D is also Right hit", "", "", "", ""]
        .iter()
        .map(|t| Box::from(*t))
        .collect();
    let before = s.snapshot().slots[SHOT];
    s.set_key_conflicts(Arc::from(conflicts));
    assert_eq!(s.key_conflict(RIGHT1), "D is also Right hit");
    let snap = s.snapshot();
    assert!(snap.hinted[RIGHT1] && snap.hinted[RIGHT2] && !snap.hinted[LEFT1]);
    assert_eq!(snap.slots[SHOT] - before, 3);
    // The button under the line answers with the existing resolution: this row's key
    // stays, the other binding of it goes.
    let rect = layout().unbind_button(s.slot(RIGHT1));
    let click = SettingsInput::PointerPress {
        x: rect.x + rect.width / 2.0,
        y: rect.y + rect.height / 2.0,
    };
    assert_eq!(
        s.input(click, &layout().scrolled(s.shown)),
        Some(SettingsAction::ConflictResolved {
            row: RIGHT1,
            key: KeyValue::Key(7),
            apply: true
        })
    );
    // So does Delete on the focused row; a row without a conflict ignores it.
    s.focus = RIGHT1;
    assert!(matches!(
        input(&mut s, SettingsInput::Clear),
        Some(SettingsAction::ConflictResolved { .. })
    ));
    s.focus = LEFT1;
    assert_eq!(input(&mut s, SettingsInput::Clear), None);
    // Resolved: the application sends no conflicts, the line goes.
    s.set_key_conflicts(Arc::from([]));
    assert_eq!(s.snapshot().slots[SHOT], before);
}

#[test]
fn a_binding_found_by_the_lists_search_opens_the_page_on_it() {
    let mut s = screen();
    names(&mut s);
    for c in "screen".chars() {
        input(&mut s, SettingsInput::Type(c));
    }
    // It is a result of the list: under the nav row's section and group.
    assert!(s.snapshot().searching);
    assert_eq!(visible(&s), vec![SHOT]);
    assert_eq!(s.snapshot().results, 1);
    assert_eq!(s.snapshot().groups[SHOT], 1);
    assert_eq!(s.section_of(SHOT), 0);
    assert_eq!(s.focus(), SHOT);
    // Key names are not looked in outside the page.
    for _ in 0..6 {
        input(&mut s, SettingsInput::Erase);
    }
    for c in "f12".chars() {
        input(&mut s, SettingsInput::Type(c));
    }
    assert!(visible(&s).is_empty());
    for _ in 0..3 {
        input(&mut s, SettingsInput::Erase);
    }
    for c in "screen".chars() {
        input(&mut s, SettingsInput::Type(c));
    }
    assert_eq!(input(&mut s, SettingsInput::Activate), None);
    assert!(s.page_open());
    // The page is whole (its own search is empty) and on the action.
    assert!(s.search().is_empty());
    assert_eq!(visible(&s).len(), 7);
    assert_eq!(s.focus(), SHOT);
    // Back returns to the results as they were.
    input(&mut s, SettingsInput::Back);
    assert!(!s.page_open());
    assert_eq!(s.search().as_str(), "screen");
    assert_eq!(visible(&s), vec![SHOT]);
    assert_eq!(s.focus(), SHOT);
}

#[test]
fn hiding_and_the_page_state_are_part_of_the_screen_without_allocating() {
    let mut s = screen();
    names(&mut s);
    open(&mut s);
    // A listening row stops with the page.
    input(&mut s, SettingsInput::Activate);
    assert!(s.is_listening());
    s.close_page();
    assert!(!s.is_listening());
    // The reset button of the danger zone is a hold row of the page.
    open(&mut s);
    assert!(matches!(s.widget(RESET), Some(RowWidget::Hold(_))));
}

#[test]
fn the_strip_keeps_the_section_of_the_nav_row_on_the_page() {
    let main = |section, kind, group| RowSpec {
        section,
        kind,
        restart_required: false,
        group,
    };
    let rows = [
        main(0, RowKind::Toggle { value: false }, 0),
        main(1, RowKind::Nav, 1),
        bind(2, KeyValue::Key(22), false),
    ];
    let mut s = SettingsScreen::new(&rows, 2);
    s.focus = 1;
    assert_eq!(input(&mut s, SettingsInput::Activate), None);
    assert!(s.page_open());
    assert_eq!(s.snapshot().section, 1);
    s.close_page();
    assert!(!s.snapshot().page);
}

#[test]
fn russian_hit_names_fit_beside_both_bindings_before_ellipsis() {
    let rows = [
        bind(0, KeyValue::Key(22), false),
        bind(0, KeyValue::Mouse(MouseKey::Left), true),
        bind(0, KeyValue::Key(7), false),
        bind(0, KeyValue::Mouse(MouseKey::Right), true),
    ];
    let labels = SettingsLabels {
        sections: vec!["A".to_owned()],
        rows: ["Левый удар", "Левый удар", "Правый удар", "Правый удар"]
            .map(|name| RowLabels {
                label: name.to_owned(),
                ..RowLabels::default()
            })
            .into(),
        ..SettingsLabels::default()
    };
    let theme = Theme::default();
    let registry = Arc::new(slam_text::FontRegistry::with_builtin());
    let mut view = SettingsView::new(registry, theme, &rows, &labels);
    for (width, height) in [(1920.0, 1080.0), (1280.0, 720.0)] {
        view.lay_out_for_panel(width, height);
        let layout = panel::panel_layout(width, height, &theme);
        let inner = layout.inner(0, TOGGLE_CELLS);
        let pad = theme.settings().widget_pad * layout.scale;
        for i in [0, 2] {
            let lines = view.label_lines(i).map(str::trim).collect::<Vec<_>>();
            assert!(lines.len() <= 2);
            assert_eq!(lines.join(" "), labels.rows[i].label);
            assert!(view.label_heights(i).unwrap().0 <= inner.height);
            assert!(inner.x + pad + view.shown_label(i).unwrap().1 <= layout.plate(0, 2).x);
        }
    }
}

#[test]
fn a_single_plate_row_names_itself_up_to_its_plate() {
    use slam_text::FontRegistry;
    let registry = Arc::new(FontRegistry::with_builtin());
    let long = "A binding name that is far too long for any column of the page at all. ".repeat(8);
    let labels = SettingsLabels {
        sections: vec!["A".to_owned()],
        rows: (0..3)
            .map(|_| RowLabels {
                label: long.clone(),
                ..RowLabels::default()
            })
            .collect(),
        ..SettingsLabels::default()
    };
    let rows = [
        bind(0, KeyValue::Key(22), false),
        bind(0, KeyValue::Key(7), true),
        bind(1, KeyValue::Key(7), false),
    ];
    let theme = Theme::default();
    let mut view = SettingsView::new(registry, theme, &rows, &labels);
    view.lay_out_for(1280.0, 720.0);
    let layout = SettingsLayout::new(1280.0, 720.0, &theme.settings());
    let inner = layout.inner(0, TOGGLE_CELLS);
    let pad = theme.settings().widget_pad * layout.scale;
    let (_, pair) = view.shown_label(0).unwrap();
    let (_, single) = view.shown_label(2).unwrap();
    assert_eq!(view.label_lines(0).count(), 2);
    assert_eq!(view.label_lines(2).count(), 2);
    // The name is flush with its group's title.
    let name = super::view::bind_name(&layout, 0, pair);
    assert_eq!(name.x, layout.group_title(0).x);
    // It ends before the first plate of its line.
    let first_plate = layout.plate(0, 2).x - inner.x;
    let only_plate = layout.plate(0, 1).x - inner.x;
    assert!(pair + pad <= first_plate, "{pair} past {first_plate}");
    assert!(single + pad <= only_plate, "{single} past {only_plate}");
    // It reaches within a few gaps of that plate, not further off.
    assert!(
        single + 6.0 * pad > only_plate,
        "{single} short of {only_plate}"
    );
    assert!(
        pair + 6.0 * pad > first_plate,
        "{pair} short of {first_plate}"
    );
}
