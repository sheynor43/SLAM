use super::*;

fn labels(names: &[&str]) -> Arc<[Box<str>]> {
    names.iter().map(|n| Box::from(*n)).collect()
}

fn list(names: &[&str], selected: usize) -> SearchList {
    let mut list = SearchList::new();
    list.set_options(labels(names), labels(&[]), selected);
    list.open(selected);
    list
}

fn type_all(list: &mut SearchList, text: &str) {
    for c in text.chars() {
        list.type_char(c);
    }
}

const SKINS: [&str; 6] = [
    "SLAM default",
    "# - nm MonkoBubble ver 1.2",
    "# - nm Monkopel by sheynor",
    "# - nm monkvax 2026",
    "Rafis",
    "Other",
];

#[test]
fn an_open_list_shows_everything_with_the_chosen_option_highlighted() {
    let list = list(&SKINS, 3);
    assert_eq!((list.matched(), list.total()), (6, 6));
    assert_eq!(list.highlighted(), Some(3));
    assert_eq!(list.query(), "");
    assert!(list.is_open());
}

#[test]
fn typing_narrows_the_list_by_substring_without_regard_to_case() {
    let mut list = list(&SKINS, 0);
    type_all(&mut list, "MONK");
    assert_eq!(list.matches().collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!((list.matched(), list.total()), (3, 6));
    // The first match is highlighted, whatever was chosen.
    assert_eq!(list.highlighted(), Some(1));
    type_all(&mut list, "v");
    assert_eq!(list.matches().collect::<Vec<_>>(), [3]);
    // A substring from the middle matches too; spaces at the ends do not matter.
    list.erase_word();
    type_all(&mut list, "  ther ");
    assert_eq!(list.matches().collect::<Vec<_>>(), [5]);
    type_all(&mut list, "zzz");
    assert_eq!(list.matched(), 0);
    assert_eq!(list.highlighted(), None);
}

#[test]
fn erasing_widens_the_list_again() {
    let mut list = list(&SKINS, 0);
    type_all(&mut list, "monk");
    assert_eq!(list.matched(), 3);
    list.erase_word();
    assert_eq!(list.matched(), 6);
    assert_eq!(list.query(), "");
    list.erase();
    assert_eq!(list.matched(), 6);
}

#[test]
fn the_matched_text_is_marked_in_each_label() {
    let mut list = list(&SKINS, 0);
    type_all(&mut list, "Monk");
    let text = SKINS[1];
    let (from, to) = list.mark(text).unwrap();
    assert_eq!(&text[usize::from(from)..usize::from(to)], "Monk");
    let (from, to) = list.mark(SKINS[3]).unwrap();
    assert_eq!(&SKINS[3][usize::from(from)..usize::from(to)], "monk");
    assert_eq!(list.mark("Rafis"), None);
    // No query, no mark.
    list.erase_word();
    assert_eq!(list.mark(text), None);
}

#[test]
fn the_arrows_move_without_wrapping_and_enter_takes_the_highlighted_option() {
    let mut list = list(&SKINS, 0);
    type_all(&mut list, "nm");
    assert_eq!(list.highlighted(), Some(1));
    list.up();
    assert_eq!(list.highlighted(), Some(1), "stays at the top");
    list.down();
    list.down();
    assert_eq!(list.highlighted(), Some(3));
    list.down();
    assert_eq!(list.highlighted(), Some(3), "stays at the end");
    assert_eq!(list.highlighted(), Some(3));
    // Typing starts over from the top.
    list.erase();
    assert_eq!(list.highlighted(), Some(1));
}

#[test]
fn a_long_list_scrolls_to_keep_the_highlight_in_view() {
    let names: Vec<String> = (0..20).map(|i| format!("skin {i}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut list = list(&refs, 0);
    assert_eq!(list.shown(), PICKER_ROWS);
    for _ in 0..PICKER_ROWS + 2 {
        list.down();
    }
    let frame = list.frame(true);
    assert_eq!(list.highlighted(), Some(PICKER_ROWS + 2));
    // The window has the row before the first shown, for the scroll's motion.
    assert_eq!((frame.lead, frame.trail), (1, 1));
    assert_eq!(usize::from(frame.options[0]), 2);
    assert_eq!(usize::from(frame.options[1]), 3);
    assert_eq!(usize::from(frame.highlight), PICKER_ROWS - 1);
    for _ in 0..PICKER_ROWS + 2 {
        list.up();
    }
    let top = list.frame(true);
    assert_eq!((top.lead, usize::from(top.options[0])), (0, 0));
    // The wheel scrolls without moving the highlight and stops at the end.
    list.scroll_by(100.0);
    let frame = list.frame(true);
    assert_eq!(
        usize::from(frame.options[usize::from(frame.lead)]),
        20 - PICKER_ROWS
    );
    assert_eq!(frame.trail, 0);
    assert_eq!(frame.highlight, u8::MAX, "the highlight is out of view");
    assert_eq!(list.highlighted(), Some(0));
}

#[test]
fn opening_on_a_late_option_shows_it() {
    let names: Vec<String> = (0..20).map(|i| format!("skin {i}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let list = list(&refs, 15);
    let frame = list.frame(false);
    assert_eq!(list.highlighted(), Some(15));
    assert!(frame.highlight != u8::MAX);
    assert_eq!(usize::from(frame.selected), 15);
    assert!(!frame.hints);
}

#[test]
fn a_closed_list_ignores_typing_and_closing_clears_the_query() {
    let mut list = SearchList::new();
    list.set_options(labels(&SKINS), labels(&[]), 0);
    list.type_char('m');
    assert_eq!(list.query(), "");
    list.open(0);
    list.type_char('m');
    assert_eq!(list.query(), "m");
    list.type_char('\n');
    assert_eq!(list.query(), "m");
    list.close();
    assert!(!list.is_open());
    assert_eq!(list.query(), "");
    assert_eq!(list.matched(), 0);
}

#[test]
fn the_layout_stacks_field_items_and_hints_and_finds_the_item_under_a_point() {
    let bounds = Rect {
        x: 100.0,
        y: 50.0,
        width: 400.0,
        height: 40.0,
    };
    let layout = PickerLayout::new(bounds, 3, true, 1.0);
    assert!(layout.panel.y >= bounds.y + bounds.height);
    assert!(layout.field.y > layout.panel.y);
    assert!(layout.item(0).y >= layout.field.y + layout.field.height);
    assert!(layout.item(1).y > layout.item(0).y);
    assert!(layout.hints.y >= layout.item(2).y + layout.item(2).height);
    assert!(layout.hints.y + layout.hints.height <= layout.panel.y + layout.panel.height);
    let mid = layout.item(1);
    assert_eq!(layout.item_at(mid.x + 5.0, mid.y + 5.0), Some(1));
    assert_eq!(layout.item_at(mid.x + 5.0, layout.item(3).y + 1.0), None);
    assert_eq!(layout.item_at(mid.x - 1.0, mid.y + 5.0), None);
    // Without hints the panel is shorter.
    let bare = PickerLayout::new(bounds, 3, false, 1.0);
    assert!(bare.panel.height < layout.panel.height);
    assert_eq!(bare.hints.height, 0.0);
}

#[test]
fn the_frame_carries_the_visible_options_and_the_query() {
    let mut list = list(&SKINS, 3);
    type_all(&mut list, "nm");
    let frame = list.frame(true);
    assert_eq!(frame.query.as_str(), "nm");
    assert_eq!((frame.matched, frame.total, frame.shown), (3, 6, 3));
    assert_eq!(&frame.options[..3], &[1, 2, 3]);
    assert_eq!(frame.highlight, 0);
    assert_eq!(frame.selected, 3);
    assert_eq!(list.option_at(2), Some(3));
    assert_eq!(list.option_at(3), None);
    list.highlight_slot(2);
    assert_eq!(list.highlighted(), Some(3));
    list.highlight_slot(5);
    assert_eq!(list.highlighted(), Some(3), "no such slot");
}

#[test]
fn the_counter_fills_its_numbers_without_losing_other_text() {
    let mut out = String::new();
    fill_counter(&mut out, "{matched} of {total}", 3, 48);
    assert_eq!(out, "3 of 48");
    fill_counter(&mut out, "{matched} из {total} скинов", 0, 5);
    assert_eq!(out, "0 из 5 скинов");
    fill_counter(&mut out, "no numbers", 1, 2);
    assert_eq!(out, "no numbers");
}

#[test]
fn skin_picker_names_keep_their_brackets_and_corners() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let names: Arc<[Box<str>]> =
        Arc::from(["YUGEN ❯REMASTERED v1.2".into(), "⌞Freedom Dive  ↓⌝".into()]);
    let sources: Arc<[Box<str>]> = Arc::from(["".into(), "".into()]);
    let mut view = PickerView::new(registry, Theme::default(), &PickerLabels::default());
    view.scale = 1.0;
    view.width = 512.0;
    view.sync(&names, &sources);
    assert_eq!(view.items.len(), names.len());
    for (item, name) in view.items.iter().zip(names.iter()) {
        assert_eq!(item.layout.lines()[0].text, 0..name.len());
        let glyphs = item.layout.glyphs();
        assert_eq!(glyphs.len(), name.chars().count(), "{name}");
        assert!(glyphs.iter().all(|g| g.glyph_id != 0), "{name}");
    }
}

#[test]
fn a_match_past_the_cut_of_a_long_name_is_not_marked() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let long = "# - nm Monkopel by sheynor [sheynor] (second edition of the long name)";
    let names: Arc<[Box<str>]> = Arc::from(vec![Box::<str>::from(long), Box::<str>::from("short")]);
    let sources: Arc<[Box<str>]> = Arc::from(vec![Box::<str>::from(""), Box::<str>::from("")]);
    let mut view = PickerView::new(registry, Theme::default(), &PickerLabels::default());
    view.scale = 1.0;
    view.width = 260.0;
    view.sync(&names, &sources);
    let shown = view.items[0].text.clone();
    let cut_at = view.items[0].layout.lines().last().unwrap().text.end;
    assert!(cut_at < shown.len(), "the name is cut");
    assert!(view.items[0].layout.width() <= view.width);
    let marked = |view: &mut PickerView, query: &str| {
        view.needle = query.to_lowercase();
        view.mark_of(0)
    };
    // A match in the visible part is lit, inside the shown text and before the ellipsis.
    let (from, to) = marked(&mut view, "monk").expect("a visible match");
    assert!(usize::from(to) <= cut_at);
    assert_eq!(&shown[usize::from(from)..usize::from(to)], "Monk");
    // One in the part that was cut away is not lit anywhere, nor past the ellipsis.
    assert_eq!(marked(&mut view, "second edition"), None);
    assert_eq!(marked(&mut view, "long name"), None);
    // One that straddles the cut is lit up to the cut and not a pixel further.
    let straddle = &shown[cut_at - 2..cut_at];
    let (from, to) = marked(
        &mut view,
        &format!("{straddle}{}", &long[cut_at..cut_at + 3]),
    )
    .expect("the visible part of a straddling match");
    assert_eq!((usize::from(from), usize::from(to)), (cut_at - 2, cut_at));
}

#[test]
fn the_lists_scroll_eases_within_a_row_and_is_instant_when_the_time_is_zero() {
    use crate::widgets::{ListScroll, row_fade};
    let ms = 1_000_000;
    let mut scroll = ListScroll::default();
    // A list that opens stands where its target is.
    assert_eq!(scroll.lag(0, 0, 150 * ms), 0.0);
    // The target moves a row: the shown offset trails it, then eases in.
    let start = scroll.lag(1, 10 * ms, 150 * ms);
    assert!((start - -1.0).abs() < 1e-6, "{start}");
    let mid = scroll.lag(1, 85 * ms, 150 * ms);
    assert!(mid < 0.0 && mid > start, "{mid}");
    assert_eq!(scroll.lag(1, 400 * ms, 150 * ms), 0.0);
    // A far jump shows at most a row of lag.
    assert_eq!(scroll.lag(30, 500 * ms, 150 * ms), -1.0);
    // Animations off: the theme's time is a microsecond, the move is over at once.
    let mut off = ListScroll::default();
    off.lag(0, 0, 1_000);
    assert_eq!(off.lag(3, 5_000_000, 1_000), 0.0);
    // A row half out of the list is half drawn; one wholly out is not.
    assert_eq!(row_fade(0.0, 100.0, 80.0, 40.0), 0.0);
    assert_eq!(row_fade(0.0, 100.0, 70.0, 40.0), 0.5);
    assert_eq!(row_fade(0.0, 100.0, 110.0, 40.0), 0.0);
    assert_eq!(row_fade(0.0, 100.0, 10.0, 40.0), 1.0);
}
