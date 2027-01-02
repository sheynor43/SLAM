//! The song list's scrollbar (ADR-0174).

use super::SongSelectInput as I;
use super::*;

fn list(sets: &[(u64, usize)]) -> Arc<SongList> {
    Arc::new(SongList {
        sets: sets
            .iter()
            .map(|&(key, diffs)| SetRow {
                key,
                artist: format!("artist {key}"),
                title: format!("title {key}"),
                creator: "mapper".to_owned(),
                artist_romanised: String::new(),
                title_romanised: String::new(),
                best_rank: [0; 2],
                difficulties: (0..diffs)
                    .map(|d| {
                        DifficultyRow::new(SearchSource {
                            difficulty: &format!("diff {d}"),
                            ..SearchSource::default()
                        })
                    })
                    .collect(),
            })
            .collect(),
    })
}

fn screen(sets: &[(u64, usize)]) -> SongSelect {
    let mut s = SongSelect::new();
    let list = list(sets);
    let filter = SongFilter::for_list(&list);
    s.set_list(list, filter);
    s
}

fn layout() -> SongSelectLayout {
    SongSelectLayout::new(1280.0, 720.0, &Theme::default())
}

fn press(s: &mut SongSelect, input: SongSelectInput) -> Option<SongSelectAction> {
    s.input(input, &layout())
}

#[test]
fn the_scrollbar_sits_at_the_mockups_place_by_the_windows_right_edge() {
    let theme = Theme::default().song_select();
    let m = theme.song_mock;
    let l = layout();
    // 4 px wide, 8 px from the edge, in the mockup's pixels.
    assert!(
        (l.window_right - (l.scrollbar.x + l.scrollbar.width) - m.bar_right * l.scale).abs() < 1e-3
    );
    assert!((l.scrollbar.width - m.bar_width * l.scale).abs() < 1e-3);
    // Under the filter row, above the footer.
    assert!(l.scrollbar.y > l.filters.stars.y + l.filters.stars.height);
    assert!(l.scrollbar.y + l.scrollbar.height <= l.footer.bar.y);
}

#[test]
fn a_short_list_has_no_scrollbar() {
    let mut s = screen(&[(1, 2), (2, 2)]);
    let l = layout();
    assert!(!s.scrollbar(&l).is_scrollable());
    // A press there is not the bar's.
    let (x, y) = (l.scrollbar.x + 1.0, l.scrollbar.y + 40.0);
    press(&mut s, I::PointerPress { x, y });
    assert!(!s.snapshot().scrollbar_held);
}

#[test]
fn a_press_on_the_track_jumps_and_a_drag_scrolls_the_list_at_once() {
    let sets: Vec<(u64, usize)> = (0..100).map(|k| (k, 2)).collect();
    let mut s = screen(&sets);
    let l = layout();
    s.tick(1, &l);
    assert!(s.scrollbar(&l).is_scrollable());
    let x = l.scrollbar.x + l.scrollbar.width / 2.0;
    // Low on the track: far from the thumb at the top.
    let y = l.scrollbar.y + l.scrollbar.height * 0.75;
    assert_eq!(press(&mut s, I::PointerPress { x, y }), None);
    let snap = s.snapshot();
    assert!(snap.scrollbar_held);
    assert!(snap.scroll > 0.0);
    // No easing: what is shown is where the bar put it, and the press selected nothing.
    assert_eq!(snap.shown_scroll, snap.scroll);
    assert_eq!(snap.selected, Some((0, 0)));
    let thumb = s.scrollbar(&l).thumb(snap.shown_scroll);
    assert!((thumb.y + thumb.height / 2.0 - y).abs() < 1.0);
    // Dragging up moves the list back.
    let jumped = snap.scroll;
    press(&mut s, I::PointerMove { x, y: y - 100.0 });
    assert!(s.snapshot().scroll < jumped);
    // To the end of the track the list ends.
    press(&mut s, I::PointerMove { x, y: 10_000.0 });
    let end = s.snapshot();
    assert_eq!(end.scroll, s.max_scroll());
    // The release lets go and clicks nothing.
    assert_eq!(press(&mut s, I::PointerRelease), None);
    assert!(!s.snapshot().scrollbar_held);
    assert_eq!(s.snapshot().selected, Some((0, 0)));
    // Moves no longer scroll.
    press(&mut s, I::PointerMove { x, y: y - 100.0 });
    assert_eq!(s.snapshot().scroll, end.scroll);
}

/// Forty sets, settled at the top, and a point over the list at `part` of its height.
fn long_list(part: f32) -> (SongSelect, f32, f32) {
    let sets: Vec<(u64, usize)> = (0..40).map(|key| (key, 1)).collect();
    let mut s = screen(&sets);
    let l = layout();
    press(&mut s, I::Home);
    s.tick(1, &l);
    s.tick(5_000_000_000, &l);
    let x = l.list.x + l.list.width / 2.0;
    (s, x, l.scrollbar.y + l.scrollbar.height * part)
}

#[test]
fn the_secondary_button_sends_the_list_to_its_height_and_holds_it_there() {
    let l = layout();
    let (mut s, x, y) = long_list(0.97);
    let selected = s.selected();
    let end = s.scrollbar(&l).max_offset();
    assert_eq!(press(&mut s, I::SecondaryPress { x, y }), None);
    // Quickly: most of the way in a tenth of a second, without a jump.
    let start = s.snapshot().shown_scroll;
    s.tick(5_010_000_000, &l);
    let soon = s.snapshot().shown_scroll;
    assert!(
        soon > start && soon < end * 0.5,
        "{start} to {soon} of {end}"
    );
    s.tick(5_100_000_000, &l);
    assert!(s.snapshot().shown_scroll > end * 0.8);
    // Held, it follows the pointer, also off the list; let go, it stays.
    let top = l.scrollbar.y;
    press(&mut s, I::PointerMove { x: 5.0, y: top });
    s.tick(7_000_000_000, &l);
    assert!(s.snapshot().shown_scroll < 1.0);
    press(&mut s, I::PointerMove { x, y });
    s.release_secondary();
    press(&mut s, I::PointerMove { x, y: top });
    s.tick(9_000_000_000, &l);
    assert!(s.snapshot().shown_scroll > end * 0.9);
    assert_eq!(s.selected(), selected, "nothing is selected by it");
}

#[test]
fn the_secondary_button_beside_the_list_does_not_scroll_it() {
    let l = layout();
    let (mut s, x, y) = long_list(0.9);
    let over_filters = l.filters.stars.y + l.filters.stars.height / 2.0;
    for (x, y) in [(20.0, y), (x, over_filters), (x, l.footer.bar.y + 4.0)] {
        press(&mut s, I::SecondaryPress { x, y });
        s.tick(7_000_000_000, &l);
        assert!(s.snapshot().shown_scroll < 1.0, "{x} {y}");
    }
    // The wheel afterwards has its own pace again.
    press(&mut s, I::SecondaryPress { x, y });
    s.release_secondary();
    press(&mut s, I::Scroll { lines: -1.0 });
    assert!(!s.races);
}
