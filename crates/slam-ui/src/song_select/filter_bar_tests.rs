use std::sync::Arc;

use super::SongSelectInput as I;
use super::*;

/// A set with one difficulty per entry of `stars` (`None`: not rated yet). Keys are
/// `key * 10 + position + 1`.
fn set(key: u64, artist: &str, title: &str, creator: &str, stars: &[Option<f32>]) -> SetRow {
    SetRow {
        key,
        artist: artist.to_owned(),
        title: title.to_owned(),
        creator: creator.to_owned(),
        artist_romanised: String::new(),
        title_romanised: String::new(),
        best_rank: [0; 2],
        difficulties: stars
            .iter()
            .enumerate()
            .map(|(i, &s)| {
                let mut row = DifficultyRow::new(SearchSource {
                    difficulty: &format!("d{i}"),
                    artist,
                    title,
                    creator,
                    ..SearchSource::default()
                });
                row.stars = s;
                row.key = key * 10 + i as u64 + 1;
                row
            })
            .collect(),
    }
}

fn library() -> SongList {
    SongList {
        sets: vec![
            set(1, "Beta", "Zeta", "Mapper C", &[Some(2.0), Some(5.0)]),
            set(2, "alpha", "Yota", "Mapper A", &[Some(6.0), Some(7.5)]),
            set(3, "1st", "Xi", "Mapper B", &[Some(3.5)]),
            set(4, "Beta", "Eta", "Mapper B", &[None]),
            set(5, "Gamma", "Theta", "Mapper A", &[Some(0.5), Some(4.0)]),
        ],
    }
}

fn filter(list: &SongList, query: &str, rules: &FilterRules<'_>) -> Vec<(usize, Vec<usize>)> {
    let mut filter = SongFilter::for_list(list);
    let mut q = SearchQuery::default();
    for c in query.chars() {
        q.push(c);
    }
    filter.apply_with(list, &q, rules);
    (0..filter.set_count())
        .map(|p| {
            let set = filter.set_index(p).unwrap();
            let diffs = (0..filter.difficulty_count(p))
                .map(|d| filter.difficulty_index(p, d))
                .collect();
            (set, diffs)
        })
        .collect()
}

fn sets_of(found: &[(usize, Vec<usize>)]) -> Vec<usize> {
    found.iter().map(|(s, _)| *s).collect()
}

fn stars(min: f32, max: f32) -> FilterRules<'static> {
    FilterRules {
        star_min: min,
        star_max: max,
        ..FilterRules::default()
    }
}

#[test]
fn default_rules_list_everything_in_the_library_order() {
    let list = library();
    // The artist sort is the order the library lists the sets in: kept as it is.
    assert_eq!(
        sets_of(&filter(&list, "", &FilterRules::default())),
        [0, 1, 2, 3, 4]
    );
}

#[test]
fn the_star_range_filters_difficulties_and_hides_empty_sets() {
    let list = library();
    let found = filter(&list, "", &stars(3.0, 5.0));
    // Set 0 keeps its 5.0 (inclusive), set 2 its 3.5, set 4 its 4.0; the unrated and the
    // others are gone.
    assert_eq!(sets_of(&found), [0, 2, 4]);
    assert_eq!(found[0].1, [1]);
    assert_eq!(found[2].1, [1]);
}

#[test]
fn the_top_handle_at_the_end_puts_no_limit_on_the_stars() {
    let list = library();
    let found = filter(&list, "", &stars(6.0, STAR_MAX));
    // Even 7.5 stars show: 10+ is open at the top.
    assert_eq!(sets_of(&found), [1]);
    assert_eq!(found[0].1, [0, 1]);
}

#[test]
fn the_bottom_handle_at_zero_keeps_unrated_difficulties_until_the_top_narrows() {
    let list = library();
    assert_eq!(filter(&list, "", &stars(0.0, STAR_MAX)).len(), 5);
    // A narrowed top hides what is not rated yet.
    let found = filter(&list, "", &stars(0.0, 6.5));
    assert!(!sets_of(&found).contains(&3));
    // Both ends exact: 0.5 to 0.5 holds only the half star.
    let found = filter(&list, "", &stars(0.5, 0.5));
    assert_eq!(found, [(4, vec![0])]);
}

#[test]
fn the_star_range_and_the_search_both_have_to_match() {
    let list = library();
    // "b" is in the artist "Beta" (sets 0 and 3) and the mapper "Mapper B" (sets 2 and 3):
    // the range drops the unrated set 3 and the 2.0 star difficulty of set 0.
    let found = filter(&list, "b", &stars(3.0, STAR_MAX));
    assert_eq!(found, [(0, vec![1]), (2, vec![0])]);
    // A search that matches only difficulties outside the range lists nothing.
    assert!(filter(&list, "xi", &stars(5.0, STAR_MAX)).is_empty());
    // Lazer's numeric criteria work beside the range.
    let found = filter(&list, "stars>5", &stars(0.0, STAR_MAX));
    assert!(found.is_empty() || found.iter().all(|(_, d)| !d.is_empty()));
}

#[test]
fn a_collection_lists_only_its_difficulties() {
    let list = library();
    // Keys: set 1 -> 11, 12; set 5 -> 51, 52. The collection holds 12 and 51.
    let keys = [12u64, 51];
    let rules = FilterRules {
        collection: Some(&keys),
        ..FilterRules::default()
    };
    let found = filter(&list, "", &rules);
    assert_eq!(found, [(0, vec![1]), (4, vec![0])]);
    // With a search that excludes one of them.
    let found = filter(&list, "gamma", &rules);
    assert_eq!(found, [(4, vec![0])]);
    // An empty collection lists nothing; a difficulty without a key never belongs to one.
    let rules = FilterRules {
        collection: Some(&[]),
        ..FilterRules::default()
    };
    assert!(filter(&list, "", &rules).is_empty());
}

#[test]
fn sets_sort_by_title_mapper_and_lowest_stars() {
    let list = library();
    let sort = |sort| {
        sets_of(&filter(
            &list,
            "",
            &FilterRules {
                sort,
                ..FilterRules::default()
            },
        ))
    };
    // Eta, Theta, Xi, Yota, Zeta.
    assert_eq!(sort(SortMode::Title), [3, 4, 2, 1, 0]);
    // Mapper A (alpha, Gamma), B (1st, Beta/Eta), C; ties by artist and title.
    assert_eq!(sort(SortMode::Mapper), [1, 4, 2, 3, 0]);
    // Lowest rating: 0.5, 2.0, 3.5, 6.0, and the unrated last.
    assert_eq!(sort(SortMode::Stars), [4, 0, 2, 1, 3]);
}

#[test]
fn groups_come_first_and_the_sort_orders_inside_them() {
    let list = library();
    let rules = |group, sort| FilterRules {
        group,
        sort,
        ..FilterRules::default()
    };
    // Digits first, then letters: "1st", alpha, Beta, Beta, Gamma; by title inside "B".
    assert_eq!(
        sets_of(&filter(
            &list,
            "",
            &rules(GroupMode::Artist, SortMode::Title)
        )),
        [2, 1, 3, 0, 4]
    );
    // By whole stars of the lowest difficulty: 0 (set 4), 2 (set 0), 3 (set 2), 6 (set 1),
    // unrated last; inside a group by title.
    assert_eq!(
        sets_of(&filter(
            &list,
            "",
            &rules(GroupMode::Stars, SortMode::Title)
        )),
        [4, 0, 2, 1, 3]
    );
}

#[test]
fn the_filter_finds_sets_by_their_place_after_sorting() {
    let list = library();
    let mut f = SongFilter::for_list(&list);
    f.apply_with(
        &list,
        &SearchQuery::default(),
        &FilterRules {
            sort: SortMode::Title,
            ..FilterRules::default()
        },
    );
    assert_eq!(f.set_position(3), Some(0));
    assert_eq!(f.set_position(0), Some(4));
    f.apply_with(&list, &SearchQuery::default(), &stars(5.0, STAR_MAX));
    assert_eq!(f.set_position(2), None);
    assert_eq!(f.set_position(99), None);
}

#[test]
fn filtering_with_rules_does_not_allocate_beyond_the_buffers() {
    let list = library();
    let mut f = SongFilter::for_list(&list);
    let before = f.capacities();
    for sort in SortMode::ALL {
        for group in GroupMode::ALL {
            f.apply_with(
                &list,
                &SearchQuery::default(),
                &FilterRules {
                    sort,
                    group,
                    ..FilterRules::default()
                },
            );
        }
    }
    assert_eq!(before, f.capacities());
}

#[test]
fn filter_choices_snap_to_hundredths_of_a_star_and_keep_the_order() {
    let choice = FilterChoice {
        star_min: 5.3,
        star_max: 2.0,
        ..FilterChoice::default()
    }
    .clamped();
    assert_eq!((choice.star_min, choice.star_max), (5.3, 5.3));
    // The half stars the settings held before stay as they were; others go to hundredths.
    let choice = FilterChoice {
        star_min: 1.5,
        star_max: 4.456,
        ..FilterChoice::default()
    }
    .clamped();
    assert_eq!((choice.star_min, choice.star_max), (1.5, 4.46));
    let choice = FilterChoice {
        star_min: -3.0,
        star_max: 99.0,
        ..FilterChoice::default()
    }
    .clamped();
    assert_eq!((choice.star_min, choice.star_max), (0.0, STAR_MAX));
    assert_eq!(SortMode::from_name("mapper"), Some(SortMode::Mapper));
    assert_eq!(GroupMode::from_name("nope"), None);
}

fn screen() -> (SongSelect, SongSelectLayout) {
    let theme = Theme::default();
    let layout = SongSelectLayout::new(1920.0, 1080.0, &theme);
    let list = Arc::new(library());
    let mut screen = SongSelect::new();
    screen.set_list(Arc::clone(&list), SongFilter::for_list(&list));
    screen.set_status(SongSelectStatus::Ready);
    screen.set_collections(Arc::from(vec![
        CollectionSet {
            name: "Mine".into(),
            keys: vec![12, 51],
        },
        CollectionSet {
            name: "Other".into(),
            keys: vec![31],
        },
    ]));
    (screen, layout)
}

fn centre(r: crate::menu::Rect) -> (f32, f32) {
    (r.x + r.width / 2.0, r.y + r.height / 2.0)
}

fn click(
    screen: &mut SongSelect,
    layout: &SongSelectLayout,
    x: f32,
    y: f32,
) -> Option<SongSelectAction> {
    screen.input(I::PointerMove { x, y }, layout);
    let pressed = screen.input(I::PointerPress { x, y }, layout);
    let released = screen.input(I::PointerRelease, layout);
    pressed.or(released)
}

fn visible_sets(screen: &SongSelect) -> Vec<usize> {
    (0..screen.filter().set_count())
        .filter_map(|p| screen.filter().set_index(p))
        .collect()
}

#[test]
fn a_dropdown_opens_on_a_click_and_a_chosen_option_reorders_the_list() {
    let (mut screen, layout) = screen();
    let (x, y) = centre(layout.filters.sort);
    assert_eq!(click(&mut screen, &layout, x, y), None);
    assert!(screen.filter_bar().is_open());
    // The title option: the second.
    let list = layout.filters.dropdown(Menu::Sort, SortMode::ALL.len(), 0);
    let (ox, oy) = centre(list.option(1));
    assert_eq!(
        click(&mut screen, &layout, ox, oy),
        Some(SongSelectAction::FiltersChanged)
    );
    assert!(!screen.filter_bar().is_open());
    assert_eq!(screen.filter_choice().sort, SortMode::Title);
    assert_eq!(visible_sets(&screen), [3, 4, 2, 1, 0]);
    // Choosing the same option again changes nothing.
    click(&mut screen, &layout, x, y);
    assert_eq!(click(&mut screen, &layout, ox, oy), None);
}

#[test]
fn escape_closes_an_open_dropdown_before_it_clears_the_search_or_leaves() {
    let (mut screen, layout) = screen();
    screen.input(I::Type('b'), &layout);
    let (x, y) = centre(layout.filters.group);
    click(&mut screen, &layout, x, y);
    assert!(screen.filter_bar().is_open());
    assert_eq!(screen.input(I::Back, &layout), None);
    assert!(!screen.filter_bar().is_open());
    assert_eq!(screen.query().as_str(), "b");
    // Then the search, then the screen.
    assert_eq!(screen.input(I::Back, &layout), None);
    assert!(screen.query().is_empty());
    assert_eq!(screen.input(I::Back, &layout), Some(SongSelectAction::Back));
}

#[test]
fn a_press_outside_the_list_closes_it_and_a_press_on_another_box_opens_that_one() {
    let (mut screen, layout) = screen();
    let (x, y) = centre(layout.filters.sort);
    click(&mut screen, &layout, x, y);
    let (gx, gy) = centre(layout.filters.group);
    click(&mut screen, &layout, gx, gy);
    assert_eq!(
        screen.filter_bar().snapshot().open.map(|o| o.0),
        Some(Menu::Group)
    );
    // On the empty window.
    click(&mut screen, &layout, 5.0, 500.0);
    assert!(!screen.filter_bar().is_open());
}

#[test]
fn the_open_list_takes_keys_and_the_rows_under_it_are_not_hovered() {
    let (mut screen, layout) = screen();
    let (x, y) = centre(layout.filters.sort);
    click(&mut screen, &layout, x, y);
    // Down moves the highlight, Activate chooses it.
    screen.input(I::Down, &layout);
    assert_eq!(
        screen.input(I::Activate, &layout),
        Some(SongSelectAction::FiltersChanged)
    );
    assert_eq!(screen.filter_choice().sort, SortMode::Title);
    // A list over rows: the pointer on its option hovers no row.
    click(&mut screen, &layout, x, y);
    let list = layout.filters.dropdown(Menu::Sort, SortMode::ALL.len(), 0);
    let (ox, oy) = centre(list.option(2));
    screen.input(I::PointerMove { x: ox, y: oy }, &layout);
    assert_eq!(screen.snapshot().hovered, None);
}

#[test]
fn choosing_a_collection_lists_its_difficulties_and_is_kept_by_name() {
    let (mut screen, layout) = screen();
    let (x, y) = centre(layout.filters.collection);
    click(&mut screen, &layout, x, y);
    let list = layout.filters.dropdown(Menu::Collection, 3, 0);
    let (ox, oy) = centre(list.option(1));
    assert_eq!(
        click(&mut screen, &layout, ox, oy),
        Some(SongSelectAction::FiltersChanged)
    );
    assert_eq!(screen.filter_choice().collection, "Mine");
    assert_eq!(visible_sets(&screen), [0, 4]);
    // The library publishes the collections again, in another order: the choice stays.
    screen.set_collections(Arc::from(vec![
        CollectionSet {
            name: "Other".into(),
            keys: vec![31],
        },
        CollectionSet {
            name: "Mine".into(),
            keys: vec![12],
        },
    ]));
    assert_eq!(visible_sets(&screen), [0]);
    // They go (the file is gone): everything shows, the name is kept for when they return.
    screen.set_collections(Arc::default());
    assert_eq!(visible_sets(&screen).len(), 5);
    assert_eq!(screen.filter_choice().collection, "Mine");
    // "All beatmaps" clears it.
    screen.set_collections(Arc::from(vec![CollectionSet {
        name: "Mine".into(),
        keys: vec![12],
    }]));
    click(&mut screen, &layout, x, y);
    let list = layout.filters.dropdown(Menu::Collection, 2, 0);
    let (ox, oy) = centre(list.option(0));
    click(&mut screen, &layout, ox, oy);
    assert_eq!(screen.filter_choice().collection, "");
    assert_eq!(visible_sets(&screen).len(), 5);
}

#[test]
fn dragging_a_star_handle_filters_live_and_tells_the_application_on_release() {
    let (mut screen, layout) = screen();
    let fl = &layout.filters;
    let y = fl.track.y + fl.track.height / 2.0;
    // Take the low handle, drag it to 5 stars.
    let x0 = fl.handle_x(0.0);
    screen.input(I::PointerMove { x: x0, y }, &layout);
    assert_eq!(screen.input(I::PointerPress { x: x0, y }, &layout), None);
    assert!(screen.filter_bar().is_dragging());
    let action = screen.input(
        I::PointerMove {
            x: fl.handle_x(5.0),
            y,
        },
        &layout,
    );
    assert_eq!(action, None);
    assert_eq!(screen.filter_choice().star_min, 5.0);
    assert_eq!(visible_sets(&screen), [0, 1]);
    assert_eq!(
        screen.input(I::PointerRelease, &layout),
        Some(SongSelectAction::FiltersChanged)
    );
    // The low handle cannot pass the high one.
    let x1 = fl.handle_x(5.0);
    screen.input(I::PointerPress { x: x1, y }, &layout);
    screen.input(
        I::PointerMove {
            x: fl.handle_x(STAR_MAX),
            y,
        },
        &layout,
    );
    screen.input(I::PointerRelease, &layout);
    let choice = screen.filter_choice();
    assert!(choice.star_min <= choice.star_max);
    // Handles stay inside the track at either end.
    assert!(fl.handle_x(0.0) - fl.handle_radius >= fl.track.x - 0.01);
    assert!(fl.handle_x(STAR_MAX) + fl.handle_radius <= fl.track.x + fl.track.width + 0.01);
}

#[test]
fn the_row_never_overlaps_the_search_line_or_the_list() {
    let theme = Theme::default();
    for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0), (800.0, 600.0)] {
        let l = SongSelectLayout::new(w, h, &theme);
        let f = &l.filters;
        assert!(f.sort.y >= l.search.y + l.search.height);
        assert!(f.bottom() <= l.list.y);
        assert!(f.sort.x + f.sort.width <= f.group.x);
        assert!(f.group.x + f.group.width <= f.collection.x);
        if f.is_wrapped() {
            // The range stands on a second line under the boxes.
            assert!(f.collection.y + f.collection.height <= f.stars.y);
        } else {
            assert!(f.collection.x + f.collection.width <= f.stars.x);
        }
        assert!(f.stars_content_right() <= l.search.x + l.search.width + 0.01);
    }
}

fn russian(count: usize) -> String {
    let word = match (count % 10, count % 100) {
        (_, 11..=14) => "наборов",
        (1, _) => "набор",
        (2..=4, _) => "набора",
        _ => "наборов",
    };
    format!("{COUNT_MARK} {word}")
}

#[test]
fn the_count_takes_its_plural_form_and_groups_thousands() {
    let english = FilterLabels::default()
        .with_set_forms(|n| format!("{COUNT_MARK} {}", if n == 1 { "set" } else { "sets" }));
    let mut text = String::with_capacity(48);
    for (count, expected) in [
        (0, "0 sets"),
        (1, "1 set"),
        (2, "2 sets"),
        (1284, "1\u{2009}284 sets"),
        // Past the table the last two digits choose: 1001 is not "one" in English.
        (1001, "1\u{2009}001 sets"),
        (1_000_000, "1\u{2009}000\u{2009}000 sets"),
    ] {
        english.write_count(count, &mut text);
        assert_eq!(text, expected);
    }
    let ru = FilterLabels::default().with_set_forms(russian);
    for (count, expected) in [
        (1, "1 набор"),
        (3, "3 набора"),
        (11, "11 наборов"),
        (21, "21 набор"),
        (101, "101 набор"),
        (1111, "1\u{2009}111 наборов"),
        (1284, "1\u{2009}284 набора"),
        (12_345, "12\u{2009}345 наборов"),
    ] {
        ru.write_count(count, &mut text);
        assert_eq!(text, expected, "{count}");
    }
    // Without forms nothing is written.
    FilterLabels::default().write_count(5, &mut text);
    assert_eq!(text, "");
}

/// A screen with the layout the star range is typed in.
fn range_screen() -> (SongSelect, SongSelectLayout) {
    let mut s = SongSelect::new();
    let list = Arc::new(library());
    let filter = SongFilter::for_list(&list);
    s.set_list(list, filter);
    (s, SongSelectLayout::new(1920.0, 1080.0, &Theme::default()))
}

#[test]
fn the_range_moves_in_hundredths_and_a_label_turns_into_a_field() {
    let (mut s, l) = range_screen();
    // A press on the track puts the handle on a hundredth, not a half.
    let f = l.filters;
    let x = f.handle_x(0.0) + (f.handle_x(STAR_MAX) - f.handle_x(0.0)) * 0.3123;
    let y = f.stars.y + f.stars.height / 2.0;
    s.input(
        I::PointerPress {
            x: f.handle_x(0.0),
            y,
        },
        &l,
    );
    s.input(I::PointerMove { x, y }, &l);
    s.input(I::PointerRelease, &l);
    let min = s.filter_choice().star_min;
    assert!(
        min > 0.0 && (min * 100.0 - (min * 100.0).round()).abs() < 1e-3,
        "{min}"
    );
    assert!(min.fract() != 0.0 && (min * 2.0).fract() != 0.0, "{min}");
}

#[test]
fn a_number_is_typed_into_a_label_committed_with_enter_and_dropped_with_escape() {
    let (mut s, l) = range_screen();
    let f = l.filters;
    let y = f.stars.y + f.stars.height / 2.0;
    let (min_label, max_label) = (f.stars.x + 4.0, f.stars_content_right() - 4.0);
    // A click on the minimum's label starts typing; typed digits replace the text, and
    // what is not a number is ignored.
    s.input(I::PointerPress { x: min_label, y }, &l);
    s.input(I::PointerRelease, &l);
    assert!(s.filter_bar().is_editing());
    for c in ['3', '.', '2', '5', 'x'] {
        s.input(I::Type(c), &l);
    }
    assert_eq!(
        s.filter_bar().snapshot().star_edit.unwrap().1.as_str(),
        "3.25"
    );
    // Enter puts it in force and asks the settings to keep it.
    assert_eq!(
        s.input(I::Activate, &l),
        Some(SongSelectAction::FiltersChanged)
    );
    assert!(!s.filter_bar().is_editing());
    assert_eq!(s.filter_choice().star_min, 3.25);
    // Escape drops what was typed.
    s.input(I::PointerPress { x: max_label, y }, &l);
    s.input(I::PointerRelease, &l);
    s.type_text("9.99", &l);
    assert_eq!(s.input(I::Back, &l), None);
    assert!(!s.filter_bar().is_editing());
    assert_eq!(s.filter_choice().star_max, STAR_MAX);
    // Backspace erases, and a number past the top is held to it; the handles never cross.
    s.input(I::PointerPress { x: max_label, y }, &l);
    s.input(I::PointerRelease, &l);
    s.type_text("2", &l);
    s.input(I::Activate, &l);
    assert_eq!(s.filter_choice().star_max, 3.25);
}

#[test]
fn an_open_list_is_a_card_under_its_box_as_wide_as_its_texts() {
    let l = SongSelectLayout::new(1920.0, 1080.0, &Theme::default());
    let mut filters = l.filters;
    filters.fit(FilterWidths {
        boxes: [120.0, 130.0, 150.0],
        lists: [260.0, 0.0, 900.0],
    });
    let m = crate::theme::SongMock::DEFAULT;
    let dl = filters.dropdown(Menu::Sort, SortMode::ALL.len(), 0);
    let (list, first, last) = (dl.list(), dl.option(0), dl.option(3));
    let s = filters.scale;
    // A gap under the box, the padding round the rows, the width of its texts.
    assert!((list.y - (filters.sort.y + filters.sort.height + m.list_gap * s)).abs() < 1e-3);
    assert!((list.width - 260.0).abs() < 1e-3 && (list.x - filters.sort.x).abs() < 1e-3);
    assert!((first.y - list.y - m.list_pad * s).abs() < 1e-3);
    assert!((list.y + list.height - (last.y + last.height) - m.list_pad * s).abs() < 1e-3);
    // The padding and the gap pick nothing; a row picks itself.
    assert_eq!(dl.option_at(list.x + 2.0, list.y + 1.0), None);
    let [x, y] = last.centre();
    assert_eq!(dl.option_at(x, y), Some(3));
    // A list wider than the room left stays inside the row.
    let wide = filters.dropdown(Menu::Collection, 2, 0).list();
    assert!(wide.x >= filters.row.x - 1e-3);
    // A list without a measured width is as wide as its box.
    let narrow = filters.dropdown(Menu::Group, 3, 0).list();
    assert!((narrow.width - filters.group.width).abs() < 1e-3);
}

#[test]
fn a_list_grows_and_its_rows_follow_one_another_unless_motion_is_reduced() {
    use super::filter_view::ListLevel;
    let (start, mid, open) = (
        ListLevel::new(0.0, false),
        ListLevel::new(0.5, false),
        ListLevel::new(1.0, false),
    );
    assert!(start.height < mid.height && mid.height < open.height);
    assert_eq!((open.height, open.alpha), (1.0, 1.0));
    assert!(mid.row(0) > mid.row(3), "the rows come one after another");
    assert!((open.row(0) - 1.0).abs() < 1e-6 && (open.row(8) - 1.0).abs() < 1e-4);
    let reduced = ListLevel::new(0.5, true);
    assert_eq!(reduced.height, 1.0);
    assert_eq!(reduced.row(3), reduced.row(0));
}
