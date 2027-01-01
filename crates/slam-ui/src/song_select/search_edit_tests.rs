//! Editing the search like the settings' (ADR-0237): selection, the caret by the pointer,
//! words, the clipboard, and the old behaviours that must stay.

use super::SongSelectInput as I;
use super::*;
use crate::widgets::Move;

fn screen() -> (SongSelect, SongSelectLayout) {
    let mut s = SongSelect::new();
    let list = Arc::new(SongList {
        sets: (0..4)
            .map(|i| SetRow {
                key: 10 + i,
                artist: format!("Artist {i}"),
                title: format!("Title {i}"),
                creator: "mapper".into(),
                artist_romanised: String::new(),
                title_romanised: String::new(),
                best_rank: [0; 2],
                difficulties: vec![DifficultyRow::new(SearchSource::default())],
            })
            .collect(),
    });
    let filter = SongFilter::for_list(&list);
    s.set_list(list, filter);
    let l = SongSelectLayout::new(1920.0, 1080.0, &Theme::default());
    (s, l)
}

fn type_in(s: &mut SongSelect, l: &SongSelectLayout, text: &str) {
    for c in text.chars() {
        s.input(I::Type(c), l);
    }
}

/// The x of the boundary after `chars` characters, with the fallback measure.
fn x_after(s: &mut SongSelect, l: &SongSelectLayout, chars: usize) -> f32 {
    s.sync_search(l);
    l.search_text.x + s.search_field.m.stops.x(chars) - s.search_scroll()
}

fn text(s: &SongSelect) -> String {
    s.query().as_str().to_owned()
}

#[test]
fn select_all_replaces_and_shift_arrows_select() {
    let (mut s, l) = screen();
    type_in(&mut s, &l, "hello world");
    s.input(I::Edit(EditKey::SelectAll), &l);
    assert_eq!(
        s.search_selection().selected(s.query().as_str()),
        "hello world"
    );
    s.input(I::Type('x'), &l);
    assert_eq!(text(&s), "x");
    // Shift+Left selects the character before the caret; plain Left collapses it.
    type_in(&mut s, &l, "yz");
    s.set_shift(true);
    s.input(I::Left, &l);
    s.input(I::Left, &l);
    assert_eq!(s.search_selection().selected(s.query().as_str()), "yz");
    s.set_shift(false);
    s.input(I::Left, &l);
    assert!(s.search_selection().is_empty());
    // Home and End move to the ends and extend with Shift.
    s.input(I::End, &l);
    s.set_shift(true);
    s.input(I::Home, &l);
    assert_eq!(s.search_selection().selected(s.query().as_str()), "xyz");
}

#[test]
fn the_pointer_places_the_caret_drags_a_selection_and_double_click_selects_a_word() {
    let (mut s, l) = screen();
    type_in(&mut s, &l, "alpha beta");
    let y = l.search.y + l.search.height / 2.0;
    // A click after the third character puts the caret there.
    let x = x_after(&mut s, &l, 3);
    s.input(I::PointerPress { x, y }, &l);
    s.input(I::PointerRelease, &l);
    assert_eq!(s.search_selection().head(), 3);
    // A drag selects from there to the pointer.
    s.tick(2_000_000_000, &l);
    let to = x_after(&mut s, &l, 8);
    s.input(I::PointerPress { x, y }, &l);
    s.input(I::PointerMove { x: to, y }, &l);
    s.input(I::PointerRelease, &l);
    assert_eq!(s.search_selection().selected(s.query().as_str()), "ha be");
    // Two quick presses select the word under the pointer.
    s.tick(4_000_000_000, &l);
    let inside = x_after(&mut s, &l, 7);
    s.input(I::PointerPress { x: inside, y }, &l);
    s.input(I::PointerRelease, &l);
    s.input(I::PointerPress { x: inside, y }, &l);
    s.input(I::PointerRelease, &l);
    assert_eq!(s.search_selection().selected(s.query().as_str()), "beta");
}

#[test]
fn words_and_the_clipboard_work_as_in_the_settings() {
    let (mut s, l) = screen();
    type_in(&mut s, &l, "one two three");
    s.input(I::EraseWord, &l);
    assert_eq!(text(&s), "one two ");
    // Ctrl+Left to the start of a word, Delete a word ahead.
    s.input(
        I::Edit(EditKey::Move {
            by: Move::WordLeft,
            extend: false,
        }),
        &l,
    );
    s.input(I::Edit(EditKey::Delete { word: true }), &l);
    assert_eq!(text(&s), "one ");
    // Copy leaves the selection for the clipboard, cut removes it, paste puts it back.
    s.input(I::Edit(EditKey::SelectAll), &l);
    s.input(I::Copy, &l);
    assert_eq!(s.take_clip().unwrap().as_str(), "one ");
    s.input(I::Cut, &l);
    assert_eq!(text(&s), "");
    assert_eq!(s.take_clip().unwrap().as_str(), "one ");
    s.paste("pasted\ttext", &l);
    // Control characters are dropped, as the typed ones are.
    assert_eq!(text(&s), "pastedtext");
}

#[test]
fn the_old_behaviours_stay() {
    let (mut s, l) = screen();
    // Typing anywhere focuses the search; arrows walk the list while it is empty.
    s.input(I::Right, &l);
    assert_eq!(s.selected().map(|(set, _)| set), Some(1));
    type_in(&mut s, &l, "title");
    let before = s.selected();
    // With a caret the arrows move it, not the list.
    s.input(I::Left, &l);
    assert_eq!(s.selected(), before);
    assert_eq!(s.search_selection().head(), 4);
    // A click on the list hands the arrows back to it.
    let g = s.geometry();
    let x = l.list.x + l.list.width / 2.0;
    let y = l.row_y(&g, 0, 0.0) + 5.0;
    s.input(I::PointerPress { x, y }, &l);
    s.input(I::PointerRelease, &l);
    s.input(I::Right, &l);
    assert_eq!(s.search_selection().head(), 4);
    // Escape clears the query first, then leaves; Backspace on an empty search deselects mods.
    assert_eq!(s.input(I::Back, &l), None);
    assert_eq!(text(&s), "");
    assert_eq!(
        s.input(I::DeselectMods, &l),
        Some(SongSelectAction::DeselectMods)
    );
    assert_eq!(s.input(I::Back, &l), Some(SongSelectAction::Back));
    // A leading space is dropped and the language swap still finds text typed on the other
    // layout (the query itself is untouched).
    s.input(I::Type(' '), &l);
    assert_eq!(text(&s), "");
}

#[test]
fn a_long_search_scrolls_to_its_caret() {
    let (mut s, l) = screen();
    type_in(&mut s, &l, &"abcdefghij".repeat(8));
    s.sync_search(&l);
    assert!(s.search_scroll() > 0.0);
    s.input(
        I::Edit(EditKey::Move {
            by: Move::Home,
            extend: false,
        }),
        &l,
    );
    s.sync_search(&l);
    assert_eq!(s.search_scroll(), 0.0);
}

#[test]
fn a_star_number_is_edited_with_the_same_keys() {
    let (mut s, l) = screen();
    let f = l.filters;
    let y = f.stars.y + f.stars.height / 2.0;
    s.input(
        I::PointerPress {
            x: f.stars.x + 4.0,
            y,
        },
        &l,
    );
    s.input(I::PointerRelease, &l);
    assert!(s.has_caret());
    // The old number is selected: typing replaces it; arrows, Home and End move the caret.
    type_in(&mut s, &l, "3.25");
    s.input(I::Home, &l);
    type_in(&mut s, &l, "1");
    s.input(I::End, &l);
    s.input(I::Left, &l);
    s.set_shift(true);
    s.input(I::Left, &l);
    s.set_shift(false);
    assert_eq!(
        s.filter_bar()
            .snapshot()
            .star_edit
            .unwrap()
            .1
            .selected_text(),
        "2"
    );
    // Copy puts the selection on the clipboard, cut removes it.
    s.input(I::Copy, &l);
    assert_eq!(s.take_clip().unwrap().as_str(), "2");
    s.input(I::Cut, &l);
    assert_eq!(
        s.filter_bar().snapshot().star_edit.unwrap().1.as_str(),
        "13.5"
    );
    // Select all, paste a number over it, commit with Enter.
    s.input(I::Edit(EditKey::SelectAll), &l);
    s.paste("4.5", &l);
    s.input(I::Activate, &l);
    assert_eq!(s.filter_choice().star_min, 4.5);
}

#[test]
fn the_open_mod_panel_has_the_caret_and_the_clipboard() {
    let (mut s, l) = screen();
    type_in(&mut s, &l, "xx");
    s.input(I::ToggleMods, &l);
    // The panel has the keys: the song search's caret is out of reach.
    assert!(!s.has_caret());
    s.input(I::Find, &l);
    type_in(&mut s, &l, "hr");
    assert!(s.has_caret());
    s.input(I::Edit(EditKey::SelectAll), &l);
    s.input(I::Cut, &l);
    assert_eq!(
        s.take_clip().map(|c| c.as_str().to_owned()),
        Some("hr".into())
    );
    s.paste("dt", &l);
    assert_eq!(s.mods().search().as_str(), "dt");
    assert_eq!(text(&s), "xx");
}

#[test]
fn a_query_without_matches_keeps_the_selection_for_when_it_is_listed_again() {
    let (mut s, l) = screen();
    s.input(I::Down, &l);
    s.input(I::Down, &l);
    let chosen = s.selected().expect("a set is selected");
    assert_ne!(chosen.0, 0);
    type_in(&mut s, &l, "zzz");
    assert_eq!(s.selected(), None);
    // Changing the empty query keeps it, too.
    s.input(I::Erase, &l);
    s.input(I::Edit(EditKey::SelectAll), &l);
    s.input(I::Edit(EditKey::Delete { word: false }), &l);
    assert_eq!(s.selected(), Some(chosen));
}
