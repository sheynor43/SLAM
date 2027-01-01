//! The song select's cards against the mockup (ADR-0237): geometry, arc, skewed hit testing,
//! the selection marker, the list mask, the text-fitted filter boxes and the scores rows.

use std::sync::Arc;

use slam_text::FontRegistry;

use super::card;
use super::filter_view::FilterView;
use super::*;
use crate::menu::view::Typesetter;
use crate::theme::typography::units;

/// 1080p at the menu scale where one mockup pixel is one frame pixel.
fn mockup_theme() -> Theme {
    Theme::default().with_ui_scale(1.0 / crate::theme::SONG_SELECT_SCALE)
}

fn mockup_layout() -> SongSelectLayout {
    SongSelectLayout::new(1920.0, 1080.0, &mockup_theme())
}

/// The mockup's pixels in the layout's: 1.
fn mu(layout: &SongSelectLayout) -> f32 {
    layout.scale * units(1.0)
}

fn list(counts: &[usize]) -> (SongList, SongFilter) {
    let list = SongList {
        sets: counts
            .iter()
            .enumerate()
            .map(|(i, &n)| SetRow {
                key: 100 + i as u64,
                artist: String::new(),
                title: String::new(),
                creator: String::new(),
                artist_romanised: String::new(),
                title_romanised: String::new(),
                best_rank: [0; 2],
                difficulties: (0..n)
                    .map(|_| DifficultyRow::new(SearchSource::default()))
                    .collect(),
            })
            .collect(),
    };
    let filter = SongFilter::for_list(&list);
    (list, filter)
}

#[test]
fn the_mockups_scale_makes_a_token_unit_a_pixel() {
    let l = mockup_layout();
    assert!((mu(&l) - 1.0).abs() < 1e-4, "{}", mu(&l));
}

#[test]
fn the_cards_have_the_mockups_heights_and_gaps() {
    let l = mockup_layout();
    let (_, filter) = list(&[1, 1, 3, 1, 1]);
    // Set 2 is open: three difficulties follow it.
    let g = l.geometry(&filter, 2);
    let px = |tokens: f32| tokens * l.scale;
    // Plates: 82 for a set, 104 for the open one, 56 for a difficulty.
    assert!((px(g.plate(0)) - 82.0).abs() < 0.01);
    assert!((px(g.plate(2)) - 104.0).abs() < 0.01);
    assert!((px(g.plate(3)) - 56.0).abs() < 0.01);
    assert!((px(g.plate(6)) - 82.0).abs() < 0.01);
    // Gaps: 10 between sets, 8 under the open set, 6 between difficulties and 10 under
    // the last one (6 and 4 more).
    let gap = |a: usize, b: usize| px(g.top(b) - g.top(a) - g.plate(a));
    assert!((gap(0, 1) - 10.0).abs() < 0.01);
    assert!((gap(2, 3) - 8.0).abs() < 0.01);
    assert!((gap(3, 4) - 6.0).abs() < 0.01);
    assert!((gap(5, 6) - 10.0).abs() < 0.01);
    // The rows and the position under a point agree.
    for index in 0..g.total {
        assert_eq!(g.index_at(g.top(index) + g.plate(index) / 2.0), Some(index));
    }
}

#[test]
fn the_list_sits_on_the_mockups_arc() {
    let l = mockup_layout();
    // 0.00032 (y - 520)^2 from the list's edge, the open set 40 left of it, a difficulty 10.
    // The mockup had the edge at 1150; the list is held to 0.66 of the window's height.
    let edge = 1920.0 - 0.66 * 1080.0;
    assert!((l.list.x - edge).abs() < 0.01, "{}", l.list.x);
    assert!((l.arc_centre - 520.0).abs() < 0.01, "{}", l.arc_centre);
    for y in [200.0_f32, 520.0, 700.0, 980.0] {
        let want = 0.00032 * (y - 520.0) * (y - 520.0);
        assert!((l.arc_x(y) - want).abs() < 0.01, "{y}: {}", l.arc_x(y));
    }
    assert!((l.open_lift - 40.0).abs() < 0.01);
    assert!((l.difficulty_lift - 10.0).abs() < 0.01);
    assert!((l.card_width - 900.0).abs() < 0.01);
    assert!((l.skew.to_degrees() - 8.0).abs() < 1e-3);
}

#[test]
fn a_card_is_hit_where_its_skewed_edge_is() {
    let l = mockup_layout();
    let (_, filter) = list(&[1, 1, 1, 1]);
    // Set 0 is open; set 1 is the second row below its difficulty.
    let g = l.geometry(&filter, 0);
    let index = 2;
    let top = l.row_y(&g, index, 0.0);
    let plate = l.plate_height(&g, index);
    let centre = top + plate / 2.0;
    let edge_at = |y: f32| l.card_left(centre, Row::Set(1)) + l.skew_shift(y, centre);
    // The top edge leans right of the bottom one by the height times tan 8 degrees.
    let lean = edge_at(top + 1.0) - edge_at(top + plate - 1.0);
    assert!((lean - (plate - 2.0) * 8f32.to_radians().tan()).abs() < 0.01);
    assert!(lean > 8.0);
    for (y, inside_of) in [
        (top + 2.0, edge_at(top + 2.0)),
        (top + plate - 2.0, edge_at(top + plate - 2.0)),
    ] {
        assert_eq!(
            l.row_at(inside_of + 1.0, y, 0.0, &filter, 0),
            Some(Row::Set(1)),
            "just inside at {y}"
        );
        assert_eq!(
            l.row_at(inside_of - 1.0, y, 0.0, &filter, 0),
            None,
            "just outside at {y}"
        );
    }
}

#[test]
fn the_open_set_and_a_difficulty_lie_left_of_the_arc() {
    let l = mockup_layout();
    let (_, filter) = list(&[2, 1]);
    let g = l.geometry(&filter, 0);
    let at = |index: usize| {
        let centre = l.row_y(&g, index, 0.0) + l.plate_height(&g, index) / 2.0;
        (centre, l.arc_x(centre))
    };
    let open = at(0);
    let diff = at(1);
    let plain = at(3);
    let hit = |index: usize, x: f32, y: f32| l.row_at(x, y, 0.0, &filter, 0).is_some() && index < 9;
    // 5 px left of where a plain card's edge would be is outside it, inside the open one's.
    assert!(hit(0, l.list.x + open.1 - 20.0, open.0));
    assert!(!hit(0, l.list.x + open.1 - 60.0, open.0));
    assert!(hit(1, l.list.x + diff.1 - 5.0, diff.0));
    assert!(!hit(3, l.list.x + plain.1 - 20.0, plain.0));
}

#[test]
fn the_list_is_cut_under_the_filter_row_and_fades_only_in_the_mockups_bands() {
    let l = mockup_layout();
    let height = 82.0;
    let filters_bottom = l.filters.stars.y + l.filters.stars.height;
    // The cut starts under the filter row and ends at the footer.
    assert!(l.clip[0] >= filters_bottom && l.clip[0] < l.clip[0] + 50.0);
    assert!((l.clip[0] - 160.0).abs() < 0.01 && (l.clip[1] - l.footer.bar.y).abs() < 1e-3);
    // Cards are not hidden outside the bands: one that shows 40 px of its bottom in the
    // list is drawn, the mockup's 170 px card among them.
    assert_eq!(l.edge_alpha(170.0, height), 1.0);
    assert_eq!(l.edge_alpha(262.0, height), 1.0);
    // Above the band they are gone, and fade in through it.
    assert_eq!(l.edge_alpha(l.fade_top[0] - height, height), 0.0);
    let mid = l.edge_alpha(l.fade_top[0] - height + 18.0, height);
    assert!(mid > 0.0 && mid < 1.0, "{mid}");
    // Fully there in the middle, fading towards the footer.
    assert_eq!(l.edge_alpha(500.0, height), 1.0);
    assert!(l.edge_alpha(960.0, height) < 1.0);
    assert_eq!(l.edge_alpha(l.footer.bar.y + 50.0, height), 0.0);
    let ramp: Vec<f32> = (0..30)
        .map(|i| l.edge_alpha(l.fade_top[0] - height + i as f32 * 3.0, height))
        .collect();
    assert!(ramp.windows(2).all(|w| w[1] >= w[0] - 1e-6), "{ramp:?}");
}

#[test]
fn nothing_the_list_draws_reaches_over_the_filter_row_even_scrolled() {
    use slam_render::shape::{Shape, ShapeBatch};
    // Shapes of cards at any scroll, cut to the band as the view cuts them.
    let theme = mockup_theme();
    let l = mockup_layout();
    let white = super::view::tests::thumb(4, 4);
    let filters_bottom = l.filters.stars.y + l.filters.stars.height;
    for top in [-100.0_f32, 20.0, 90.0, 140.0, 165.0, 400.0] {
        let plate = card::Plate {
            rect: Rect {
                x: 1100.0,
                y: top,
                width: l.card_width,
                height: 104.0,
            },
            skew: l.skew,
        };
        let mut batch = ShapeBatch::default();
        card::push_card(
            &mut |s: &Shape| batch.push_shape(s),
            white,
            &plate,
            card::Kind::Set { open: true },
            None,
            1.0,
            None,
            &theme,
            l.scale,
        );
        let marker = Rect {
            x: 1080.0,
            y: top + 20.0,
            width: 7.0,
            height: 60.0,
        };
        card::push_marker(
            &mut |s: &Shape| batch.push_shape(s),
            white,
            &marker,
            l.skew,
            false,
            1.0,
            true,
            &theme,
            l.scale,
        );
        batch.clip_y_from(0, l.clip[0], l.clip[1]);
        // A quad is cut into the band or collapsed to a point.
        for quad in batch.vertices().chunks(4) {
            let collapsed = quad.iter().all(|v| v.position == quad[0].position);
            let inside = quad
                .iter()
                .all(|v| v.position[1] >= l.clip[0] - 1e-3 && v.position[1] <= l.clip[1] + 1e-3);
            assert!(
                collapsed || inside,
                "{top}: a quad over the filter row (bottom {filters_bottom})"
            );
            assert!(collapsed || quad[0].position[1] >= filters_bottom);
        }
    }
}

#[test]
fn the_marker_follows_its_card_and_stays_in_the_list_clip() {
    let theme = mockup_theme();
    let l = mockup_layout();
    let (_, filter) = list(&[1, 1, 1, 1, 1, 1]);
    let g = l.geometry(&filter, 3);
    for scroll in [0.0_f32, 7.0, 50.0, 120.0] {
        let top = l.row_y(&g, 3, scroll);
        let plate = l.plate_height(&g, 3);
        let area = Rect {
            x: l.list.x,
            y: top,
            width: l.card_width,
            height: plate,
        };
        let marker = card::marker_rect(&area, false, 0.0, 0.0, &theme, l.scale);
        // Centred on the card, within its height, whatever the scroll.
        let centre = marker.y + marker.height / 2.0;
        assert!((centre - (top + plate / 2.0)).abs() < 1e-3, "{scroll}");
        assert!(marker.y >= top && marker.y + marker.height <= top + plate);
        // Left of the card, its 7 px wide, as the mockup has it.
        assert!((area.x - (marker.x + marker.width) - 15.0).abs() < 0.01);
        // Faded with the card: where the card is not drawn, nor is the marker.
        // Cut with the cards: the band starts under the filter row.
        assert!(l.clip[0] >= l.filters.stars.y + l.filters.stars.height);
        assert!(l.edge_alpha(top, plate) <= 1.0);
    }
    // Offset by a shift it is the card's place plus the shift.
    let area = Rect {
        x: 100.0,
        y: 300.0,
        width: 900.0,
        height: 104.0,
    };
    let moved = card::marker_rect(&area, false, 30.0, 12.0, &theme, l.scale);
    let rest = card::marker_rect(&area, false, 0.0, 0.0, &theme, l.scale);
    assert!(((moved.y + moved.height / 2.0) - (rest.y + rest.height / 2.0) - 30.0).abs() < 1e-3);
    assert!((moved.height - rest.height - 12.0).abs() < 1e-3);
}

#[test]
fn the_marker_slides_out_from_behind_its_card_and_back_in() {
    let theme = mockup_theme();
    let l = mockup_layout();
    let area = Rect {
        x: 1100.0,
        y: 500.0,
        width: l.card_width,
        height: 104.0,
    };
    let rest = card::marker_rect(&area, false, 0.0, 0.0, &theme, l.scale);
    // At rest: where the mockup puts it, opaque.
    let (at, alpha) = card::marker_slide(&area, false, 1.0, true, &theme, l.scale);
    assert_eq!((at, alpha), (rest, 1.0));
    // Wholly behind the card's left edge, and not drawn.
    let (hidden, alpha) = card::marker_slide(&area, false, 0.0, true, &theme, l.scale);
    assert!(hidden.x >= area.x && hidden.x + hidden.width > area.x);
    assert_eq!(alpha, 0.0);
    assert_eq!((hidden.y, hidden.height), (rest.y, rest.height));
    // Coming out it moves left, right to left, and is opaque before it is half out.
    let mut last = hidden.x;
    for step in 1..=10 {
        let out = step as f32 / 10.0;
        let (at, alpha) = card::marker_slide(&area, false, out, true, &theme, l.scale);
        assert!(at.x < last, "{out}");
        assert!(alpha > 0.0 && alpha <= 1.0);
        last = at.x;
    }
    let (half, alpha) = card::marker_slide(&area, false, 0.5, true, &theme, l.scale);
    assert_eq!(alpha, 1.0);
    assert!(half.x > rest.x && half.x < hidden.x);
    // Reduced animations: it stays at rest and only fades.
    for out in [0.25, 0.5, 1.0] {
        let (at, alpha) = card::marker_slide(&area, false, out, false, &theme, l.scale);
        assert_eq!(at, rest);
        assert_eq!(alpha, out);
    }
    // The small one for a difficulty, the same way.
    let small_rest = card::marker_rect(&area, true, 0.0, 0.0, &theme, l.scale);
    let (small, _) = card::marker_slide(&area, true, 1.0, true, &theme, l.scale);
    assert_eq!(small, small_rest);
}

#[test]
fn an_open_card_is_a_stack_of_skewed_shapes_with_a_glow_that_breathes() {
    let theme = mockup_theme();
    let l = mockup_layout();
    let white = super::view::tests::thumb(4, 4);
    let plate = card::Plate {
        rect: Rect {
            x: 1100.0,
            y: 500.0,
            width: l.card_width,
            height: 104.0,
        },
        skew: l.skew,
    };
    let shapes = |beat: f32| {
        let mut out = Vec::new();
        card::push_card(
            &mut |s: &slam_render::shape::Shape| out.push(*s),
            white,
            &plate,
            card::Kind::Set { open: true },
            Some(card::Art {
                region: white,
                alpha: 1.0,
            }),
            beat,
            Some((0.35, 1)),
            &theme,
            l.scale,
        );
        out
    };
    let (quiet, loud) = (shapes(0.0), shapes(1.0));
    // Shadow, glow, art (its shade baked in), pattern, outline: under full art there is no
    // base and no second layer on the art's edge, whose light rim would show round it.
    assert_eq!(quiet.len(), 5);
    assert!(quiet.iter().all(|s| s.skew == l.skew));
    assert!(quiet[0].shadow);
    // The pink glow is stronger on the beat than between.
    assert!(loud[1].colour.a > quiet[1].colour.a);
    // The art stays upright on the skew and its texture is the set's.
    assert!(quiet[2].upright);
    // A closed card has no glow, pattern or outline.
    let mut closed = Vec::new();
    card::push_card(
        &mut |s: &slam_render::shape::Shape| closed.push(*s),
        white,
        &plate,
        card::Kind::Set { open: false },
        None,
        0.0,
        None,
        &theme,
        l.scale,
    );
    assert!(closed.len() < quiet.len());
    assert!(
        closed
            .iter()
            .all(|s| s.outline == 0.0 && (s.glow == 0.0 || s.shadow))
    );
}

#[test]
fn the_filter_boxes_are_as_wide_as_their_texts_and_the_range_takes_the_rest() {
    let l = mockup_layout();
    let row = l.filters.row;
    let gap = l.filters.gap;
    let mut f = l.filters;
    f.fit([100.0, 120.0, 150.0]);
    assert_eq!(
        [f.sort.width, f.group.width, f.collection.width],
        [100.0, 120.0, 150.0]
    );
    assert!((f.stars.x - (f.collection.x + f.collection.width + gap)).abs() < 1e-3);
    assert!((f.stars_content_right() - (row.x + row.width)).abs() < 1e-3);
    // Wider texts, wider boxes, a shorter range.
    let before = f.stars.width;
    f.fit([160.0, 120.0, 150.0]);
    assert_eq!(f.sort.width, 160.0);
    assert!(f.stars.width < before);
    // The range keeps its least width: the collection box gives way first, then the group.
    f.fit([100.0, 120.0, 10_000.0]);
    assert!((f.stars.width - f.bleed - f.range_min).abs() < 1e-3);
    assert_eq!(f.sort.width, 100.0);
    assert_eq!(f.group.width, 120.0);
    assert!(f.collection.width < 10_000.0);
}

#[test]
fn the_filter_view_measures_its_boxes_from_the_texts_it_shows() {
    let theme = mockup_theme().song_select();
    let l = mockup_layout();
    let labels = |sort: &str| FilterLabels {
        sort: "Sort".into(),
        group: "Group".into(),
        sort_modes: [sort.into(), "Title".into(), "Mapper".into(), "Stars".into()],
        group_modes: ["None".into(), "Artist".into(), "Stars".into()],
        all_beatmaps: "All beatmaps".into(),
        stars_top: "10+".into(),
        ..FilterLabels::default()
    };
    let snapshot = SongSelect::new().snapshot().filters;
    let mut type_setter = Typesetter::new(Arc::new(FontRegistry::with_builtin()), 500);
    let mut short = FilterView::new(&labels("Artist"));
    short.lay_out(&mut type_setter, &theme, &l.filters);
    let mut long = FilterView::new(&labels("Artist and a much longer name"));
    long.lay_out(&mut type_setter, &theme, &l.filters);
    let (a, b) = (
        short.fitted(&theme, l.scale, &snapshot),
        long.fitted(&theme, l.scale, &snapshot),
    );
    // Only the sort box follows its text.
    assert!(b[0] > a[0] + 40.0, "{a:?} {b:?}");
    assert!((a[1] - b[1]).abs() < 0.01 && (a[2] - b[2]).abs() < 0.01);
    // About the mockup's: the sort box is near 119 px with "Sort Artist".
    assert!((a[0] - 119.0).abs() < 14.0, "{a:?}");
}

#[test]
fn the_score_rows_are_the_mockups_tile_text_and_points() {
    let l = mockup_layout();
    let m = mockup_theme().song_mock;
    let p = l.info_parts;
    let px = |tokens: f32| tokens * l.scale;
    // 560 wide (and the column's wider factor), 14 padding, cards of 58 with 6 between, the
    // tile 40.
    assert!((l.info.width - 560.0 * 1.2).abs() < 0.5);
    assert!((p.rows[0].x - (l.info.x + 14.0)).abs() < 0.01);
    assert!((p.rows[0].width - (560.0 * 1.2 - 28.0)).abs() < 0.01);
    assert!((p.rows[0].height - 58.0).abs() < 0.01);
    assert!((p.rows[1].y - p.rows[0].y - 64.0).abs() < 0.01);
    assert!((px(m.score_rank) - 40.0).abs() < 0.01);
    // The tabs are above the rows, in the card's padding.
    assert!((p.scores_title.height - 31.5).abs() < 0.01);
    assert!(p.scores_title.y + p.scores_title.height < p.rows[0].y);
}

#[test]
fn the_users_set_and_difficulty_heights_scale_the_mockups_plates() {
    let (_, filter) = list(&[1, 1, 3, 1]);
    let heights = |set: f32, difficulty: f32| {
        let theme = Theme {
            song_set_height: set,
            song_difficulty_height: difficulty,
            ..mockup_theme()
        };
        let l = SongSelectLayout::new(1920.0, 1080.0, &theme);
        let g = l.geometry(&filter, 2);
        let px = |tokens: f32| tokens * l.scale;
        (px(g.plate(0)), px(g.plate(2)), px(g.plate(3)), l)
    };
    // The defaults (72 and 45) are the mockup's.
    let (set, open, difficulty, _) = heights(72.0, 45.0);
    assert!((set - 82.0).abs() < 0.01 && (open - 104.0).abs() < 0.01);
    assert!((difficulty - 56.0).abs() < 0.01);
    // A setting of half scales the plates, not the gaps.
    let (set, open, difficulty, l) = heights(36.0, 90.0);
    assert!((set - 41.0).abs() < 0.01 && (open - 52.0).abs() < 0.01);
    assert!((difficulty - 112.0).abs() < 0.01);
    assert!((l.pitches.set_gap * l.scale - 10.0).abs() < 0.01);
    assert!(l.choose_folder.height < 45.0);
}

#[test]
fn the_base_gives_way_to_the_art_and_the_stripe_is_a_band_of_the_cards_own_shape() {
    let theme = mockup_theme();
    let l = mockup_layout();
    let white = super::view::tests::thumb(4, 4);
    let plate = card::Plate {
        rect: Rect {
            x: 1100.0,
            y: 500.0,
            width: l.card_width,
            height: 56.0,
        },
        skew: l.skew,
    };
    let stack = |kind, art: Option<card::Art>| {
        let mut out = Vec::new();
        card::push_card(
            &mut |s: &slam_render::shape::Shape| out.push(*s),
            white,
            &plate,
            kind,
            art,
            0.0,
            None,
            &theme,
            l.scale,
        );
        out
    };
    let set = |alpha| {
        stack(
            card::Kind::Set { open: false },
            Some(card::Art {
                region: white,
                alpha,
            }),
        )
    };
    // Half-shown art keeps half of the base under it; fully shown, none.
    assert_eq!(set(1.0).len() + 1, set(0.5).len());
    assert_eq!(set(0.0).len(), set(0.5).len());
    // A difficulty's stripe is the card's shape with a band, the same place, radius and skew.
    let colour = slam_render::Color::rgb(1.0, 0.4, 0.5);
    let row = stack(card::Kind::Difficulty { lit: 1.0, colour }, None);
    let band = row.last().unwrap();
    assert_eq!(band.band, theme.song_mock.difficulty_stripe * l.scale);
    assert_eq!(band.position, [plate.rect.x, plate.rect.y]);
    assert_eq!(band.size, [plate.rect.width, plate.rect.height]);
    assert_eq!(band.skew, l.skew);
    assert_eq!(band.radius, theme.song_mock.card_radius * l.scale);
    // Only that one shape has a band: no separate bars.
    assert_eq!(row.iter().filter(|s| s.band > 0.0).count(), 1);
}

#[test]
fn the_search_and_the_beatmap_card_stand_at_the_same_height() {
    for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0), (1440.0, 1080.0)] {
        let l = SongSelectLayout::new(w, h, &Theme::default());
        assert_eq!(l.search.y, l.info.y, "{w}x{h}");
    }
}

#[test]
fn a_larger_scale_does_not_widen_the_list_past_its_most() {
    let reach = |ui_scale| {
        let theme = Theme {
            ui_scale,
            ..Theme::default()
        };
        1920.0 - SongSelectLayout::new(1920.0, 1080.0, &theme).list.x
    };
    assert!(reach(0.8) < reach(1.0));
    assert!((reach(1.0) - 0.66 * 1080.0).abs() < 0.01);
    assert!((reach(1.3) - reach(1.0)).abs() < 0.01);
}
