//! The sounds page (ADR-0255): the sound headers, the play button and the guest rows.

use super::*;

const NAV: usize = 0;
// Card A: two sounds; card B: two sounds; then the guests.
const A1: usize = 1;
const A2: usize = 2;
const B1: usize = 3;
const B2: usize = 4;
const G1: usize = 5;
const G2: usize = 6;
const G3: usize = 7;

fn layout() -> SettingsLayout {
    SettingsLayout::new(1280.0, 720.0, &Theme::default())
}

fn row(section: usize, group: u16, kind: RowKind) -> RowSpec {
    RowSpec {
        section,
        kind,
        restart_required: false,
        group,
    }
}

fn screen() -> SettingsScreen {
    let s = SOUNDS_SECTION;
    let sound = RowKind::Sound { on: true };
    let toggle = RowKind::Toggle { value: false };
    let rows = [
        row(0, 0, RowKind::NavTo { page: s }),
        row(s, 1, sound),
        row(s, 1, sound),
        row(s, 2, sound),
        row(s, 2, sound),
        row(s, 3, toggle),
        row(s, 3, toggle),
        row(s, 3, RowKind::Hold),
    ];
    let mut screen = SettingsScreen::new(&rows, 1);
    screen.set_guests(G1, 3);
    screen.open_page_at(s);
    screen.tick(1, &layout());
    screen
}

fn order(s: &SettingsScreen) -> Vec<usize> {
    let snap = s.snapshot();
    let mut rows: Vec<usize> = (0..snap.len).filter(|r| !snap.hidden[*r]).collect();
    rows.sort_by_key(|r| snap.slots[*r]);
    rows
}

/// Ends any closing: a second later.
fn settle(s: &mut SettingsScreen) {
    let now = s.now_ns + 1_000_000_000;
    s.tick(now, &layout());
}

/// The guests stand right after `head`, one after another.
fn assert_under(s: &SettingsScreen, head: usize, guests: &[usize]) {
    let mut at = s.slot(head) + usize::from(s.cells(head));
    for &g in guests {
        assert_eq!(s.slot(g), at, "guest {g} under {head}");
        at += usize::from(s.cells(g));
    }
}

fn press(s: &mut SettingsScreen, x: f32, y: f32) -> Option<SettingsAction> {
    s.input(SettingsInput::PointerPress { x, y }, &layout())
}

#[test]
fn no_header_open_no_guests() {
    let mut s = screen();
    assert_eq!(order(&s), vec![A1, A2, B1, B2]);
    assert_eq!(s.open_sound(), None);
    s.focus_row_for_test(B2);
    s.input(SettingsInput::Down, &layout());
    assert_eq!(s.focus(), B2);
}

#[test]
fn a_play_press_gives_the_slot_and_does_not_open() {
    let mut s = screen();
    let l = layout();
    let at = l.scrolled(s.shown_scroll()).filter_play(s.slot(A2));
    let [x, y] = at.centre();
    assert_eq!(
        press(&mut s, x, y),
        Some(SettingsAction::Slot { row: A2, slot: 0 })
    );
    assert_eq!(s.open_sound(), None);
    s.set_filter_expanded(A2, true);
    let at = l.scrolled(s.shown_scroll()).filter_play(s.slot(A2));
    let [x, y] = at.centre();
    assert_eq!(
        press(&mut s, x, y),
        Some(SettingsAction::Slot { row: A2, slot: 0 })
    );
    assert_eq!(s.open_sound(), Some(A2));
    // Left of the button the header opens and closes as before.
    assert_eq!(
        press(&mut s, at.x - 4.0, y),
        Some(SettingsAction::Expanded {
            row: A2,
            open: false
        })
    );
}

#[test]
fn one_sound_is_open_across_the_cards() {
    let mut s = screen();
    s.set_filter_expanded(A1, true);
    assert_eq!(order(&s), vec![A1, G1, G2, G3, A2, B1, B2]);
    assert_under(&s, A1, &[G1, G2, G3]);
    let snap = s.snapshot();
    assert_eq!(snap.groups[G2], snap.groups[A1]);
    assert_eq!((snap.subs[A1], snap.subs[G1]), (1, 2));
    s.set_filter_expanded(B1, true);
    assert_eq!(s.open_sound(), Some(B1));
    assert!(!s.is_filter_expanded(A1));
    assert_eq!(order(&s), vec![A1, A2, B1, G1, G2, G3, B2]);
    assert_under(&s, B1, &[G1, G2, G3]);
    assert_eq!(s.snapshot().groups[G1], 2);
}

#[test]
fn the_last_guest_carries_the_cards_bottom() {
    let mut s = screen();
    s.set_filter_expanded(A2, true);
    let snap = s.snapshot();
    assert_eq!(snap.edges[A2] & EDGE_LAST, 0);
    assert_eq!(snap.edges[G1], 0);
    assert_eq!(snap.edges[G3], EDGE_LAST);
    assert_eq!(snap.edges[B1], EDGE_FIRST);
    assert_eq!(
        s.slot(B1),
        s.slot(G3) + usize::from(s.cells(G3) + GROUP_TAIL_CELLS + GROUP_HEAD_CELLS)
    );
}

#[test]
fn the_keys_go_from_the_header_through_the_guests() {
    let mut s = screen();
    s.set_filter_expanded(A1, true);
    s.focus_row_for_test(A1);
    for want in [G1, G2, G3, A2, B1] {
        s.input(SettingsInput::Down, &layout());
        assert_eq!(s.focus(), want);
    }
    for want in [A2, G3, G2, G1, A1] {
        s.input(SettingsInput::Up, &layout());
        assert_eq!(s.focus(), want);
    }
}

#[test]
fn closing_fades_the_guests_in_place_then_takes_them() {
    let mut s = screen();
    s.set_filter_expanded(A1, true);
    s.focus_row_for_test(G2);
    s.set_filter_expanded(A1, false);
    // Still there while they fade; the focus stays.
    assert_under(&s, A1, &[G1, G2, G3]);
    assert_eq!(s.open_sound(), None);
    settle(&mut s);
    assert_eq!(order(&s), vec![A1, A2, B1, B2]);
    assert_eq!(s.focus(), A1);
}

#[test]
fn another_header_takes_the_guests_from_a_closing_one() {
    let mut s = screen();
    s.set_filter_expanded(A1, true);
    s.set_filter_expanded(A1, false);
    s.set_filter_expanded(B2, true);
    assert_under(&s, B2, &[G1, G2, G3]);
    assert_eq!(s.snapshot().subs[A1], 0);
}

#[test]
fn a_search_hides_the_guests() {
    let mut s = screen();
    let texts: Arc<[Box<str>]> = (0..8).map(|_| Box::from("click")).collect();
    s.set_search_texts(texts);
    s.set_filter_expanded(A1, true);
    for c in "click".chars() {
        s.input(SettingsInput::Type(c), &layout());
    }
    assert_eq!(order(&s), vec![A1, A2, B1, B2]);
    // Nor are they counted in the main list's search.
    s.input(SettingsInput::Back, &layout());
    s.input(SettingsInput::Back, &layout());
    assert!(!s.page_open());
    for c in "click".chars() {
        s.input(SettingsInput::Type(c), &layout());
    }
    assert_eq!(s.snapshot().results, 5);
    assert_eq!(order(&s), vec![NAV, A1, A2, B1, B2]);
}

#[test]
fn a_hidden_guest_takes_no_room() {
    let mut s = screen();
    s.set_filter_expanded(A1, true);
    let (before, cells) = (s.slot(A2), usize::from(s.cells(G2)));
    s.set_hidden(G2, true);
    assert_under(&s, A1, &[G1, G3]);
    assert_eq!(s.slot(A2), before - cells);
    // It stays hidden under the next header.
    s.set_filter_expanded(B1, true);
    assert_eq!(order(&s), vec![A1, A2, B1, G1, G3, B2]);
}

#[test]
fn a_changed_header_has_no_reset_pill() {
    let mut s = screen();
    s.set_changed(A1, true);
    s.focus_row_for_test(A1);
    assert_eq!(s.reset_target(), None);
}

#[test]
fn a_guest_slider_is_pressed_where_it_is_drawn() {
    let page = SOUNDS_SECTION;
    let slider = RowKind::Slider {
        min: 0.0,
        max: 100.0,
        step: 1.0,
        value: 0.0,
    };
    let rows = [
        row(0, 0, RowKind::NavTo { page }),
        row(page, 1, RowKind::Sound { on: true }),
        row(page, 2, slider),
    ];
    let mut s = SettingsScreen::new(&rows, 1);
    s.set_guests(2, 1);
    s.open_page_at(page);
    s.set_filter_expanded(1, true);
    settle(&mut s);
    // Clear of the accent line and of the card's own edge.
    let plain = layout().inner(s.slot(2), 1);
    let nested = layout().nested().inner(s.slot(2), 1);
    assert!(nested.x > plain.x && nested.x + nested.width < plain.x + plain.width);
    let shown = layout().scrolled(s.shown).nested();
    let track = shown.slider(s.slot(2), s.grow(2)).hit;
    assert_eq!(
        s.row_at(&layout().scrolled(s.shown), track.x + 1.0, track.y + 1.0),
        Some(2)
    );
    let middle = track.y + track.height / 2.0;
    press(&mut s, track.x + track.width - 1.0, middle);
    assert!(
        s.slider_fraction(2).unwrap() > 0.95,
        "{:?} {track:?}",
        s.widget(2)
    );
    press(&mut s, track.x + 1.0, middle);
    assert!(s.slider_fraction(2).unwrap() < 0.05);
}
