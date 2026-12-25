//! The second page of the mod panel (ADR-0300).

use super::*;
use SongSelectInput as I;

const PAGED: ModColumns = [
    &["EZ", "NF", "HT", "DC"],
    &["HR", "SD", "PF", "DT", "NC", "HD", "TC"],
    &["AT", "RX"],
    &["DA", "CL"],
    &[],
    &["FL", "BL", "ST", "AC"],
    &[],
    &[],
    &[],
    &[],
];

fn paged_layout() -> ModSelectLayout {
    let mut layout = ModSelectLayout::new(1280.0, 720.0, &Theme::default());
    layout.place(column_counts(&PAGED));
    layout
}

fn open_paged() -> ModSelect {
    let mut panel = ModSelect::new(PAGED);
    panel.open();
    panel
}

fn centre(r: Rect) -> (f32, f32) {
    let [x, y] = r.centre();
    (x, y)
}

#[test]
fn columns_have_a_page_and_a_kind() {
    assert_eq!(page_of(0), 0);
    assert_eq!(page_of(4), 0);
    assert_eq!(page_of(5), 1);
    assert_eq!(page_of(9), 1);
    // The second page has no difficulty reduction; system comes after fun.
    assert_eq!(column_kind(1), column_kind(5));
    assert_eq!(column_kind(4), column_kind(8));
    assert_eq!(column_kind(9), COLUMN_KINDS - 1);
}

#[test]
fn the_second_page_lies_under_the_first_and_scrolls_up() {
    let l = paged_layout();
    let first = Flow::default();
    let second = Flow {
        page: 1.0,
        ..Flow::default()
    };
    let window = l.arranged(&first).page_window();
    let on_first = l.arranged(&first);
    let on_second = l.arranged(&second);
    // Shown on its page: the increase column of each page at the window's top.
    assert_eq!(on_first.column_room(1).y, window.y);
    assert_eq!(on_second.column_room(5).y, window.y);
    // The other page lies past the window and has no room to draw in.
    assert!(on_first.column_room(5).y >= window.y + window.height);
    assert!(on_second.column_room(1).y + on_second.column_room(1).height <= window.y);
    assert_eq!(on_first.column_clip(5).height, 0.0);
    // The presets stand still.
    assert_eq!(on_first.presets, on_second.presets);
    // A tile of the other page cannot be hit: the first page's tile there is.
    let fl = on_second.tile_rect(5, 0, &second).unwrap();
    let (x, y) = centre(fl);
    assert!(
        on_first
            .tile_at(x, y, &first)
            .is_none_or(|(c, _)| c < PAGE_COLUMNS)
    );
    assert_eq!(on_second.tile_at(x, y, &second), Some((5, 0)));
}

#[test]
fn the_arrow_shows_only_with_a_second_page() {
    let l = paged_layout();
    assert!(l.page_button.width > 0.0);
    assert!(l.page_button.x >= l.random.x + l.random.width);
    let mut one = ModSelectLayout::new(1280.0, 720.0, &Theme::default());
    let mut counts = column_counts(&PAGED);
    counts[5] = 0;
    one.place(counts);
    assert_eq!(one.page_button.width, 0.0);
}

#[test]
fn the_arrow_and_page_keys_switch_pages() {
    let l = paged_layout();
    let mut panel = open_paged();
    assert!(panel.has_second_page());
    assert_eq!(panel.page(), 0);
    let (x, y) = centre(l.arranged(panel.flow()).page_button);
    assert_eq!(panel.input(I::PointerMove { x, y }, &l), None);
    assert_eq!(panel.snapshot().hover, ModHover::Page);
    assert_eq!(panel.input(I::PointerPress { x, y }, &l), None);
    assert_eq!(panel.page(), 1);
    assert_eq!(panel.snapshot().flow.page, 1.0);
    assert_eq!(panel.input(I::PointerPress { x, y }, &l), None);
    assert_eq!(panel.page(), 0);
    panel.input(I::PageDown, &l);
    assert_eq!(panel.page(), 1);
    panel.input(I::PageDown, &l);
    assert_eq!(panel.page(), 1);
    panel.input(I::PageUp, &l);
    assert_eq!(panel.page(), 0);
    // Without mods on it, the second page does not show.
    let mut plain = ModSelect::new([&["EZ"], &[], &[], &[], &[], &[], &[], &[], &[], &[]]);
    plain.open();
    plain.input(I::PageDown, &l);
    assert_eq!(plain.page(), 0);
}

#[test]
fn a_tile_of_the_second_page_toggles_there() {
    let l = paged_layout();
    let mut panel = open_paged();
    panel.show_page(1);
    let arranged = l.arranged(panel.flow());
    let (x, y) = centre(arranged.tile_rect(5, 1, panel.flow()).unwrap());
    assert_eq!(
        panel.input(I::PointerPress { x, y }, &l),
        Some(ModSelectAction::Toggle {
            column: 5,
            index: 1
        })
    );
}

#[test]
fn the_search_goes_to_the_page_with_the_matches() {
    let l = paged_layout();
    let mut panel = open_paged();
    panel.input(I::Find, &l);
    panel.input(I::Type('f'), &l);
    panel.input(I::Type('l'), &l);
    assert_eq!(panel.page(), 1);
    assert_eq!(panel.visible()[5], 1);
    // A match on the page shown keeps it.
    panel.input(I::Erase, &l);
    panel.input(I::Erase, &l);
    panel.input(I::Type('h'), &l);
    assert_eq!(panel.page(), 0);
    panel.input(I::Type('d'), &l);
    assert_eq!(panel.page(), 0);
}
