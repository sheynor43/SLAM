//! The song select's follow-ups after the live check: the difficulty rows' selected look
//! easing, the left column's place and the gap between its cards, the filter row filling
//! to the window's right and wrapping when narrow, the list under a tall toolbar, and the
//! search and Backspace fixes.

use slam_render::Color;
use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::shape::Shape;

use super::SongSelectInput as I;
use super::card;
use super::info_panel::InfoLayout;
use super::*;

fn white() -> AtlasRegion {
    AtlasRegion {
        texture: slam_render::textures::TextureId(0),
        origin: slam_render::Origin::new(0, 0),
        size: slam_render::Extent::new(1, 1),
        uv: UvRect::FULL,
    }
}

fn plate(l: &SongSelectLayout) -> card::Plate {
    card::Plate {
        rect: Rect {
            x: 600.0,
            y: 300.0,
            width: l.card_width,
            height: 60.0,
        },
        skew: l.skew,
    }
}

fn stack(theme: &Theme, l: &SongSelectLayout, kind: card::Kind) -> Vec<Shape> {
    let mut out = Vec::new();
    card::push_card(
        &mut |s: &Shape| out.push(*s),
        white(),
        &plate(l),
        kind,
        None,
        0.5,
        Some((1.0, 3)),
        theme,
        l.scale,
    );
    out
}

fn navy() -> Color {
    crate::star_colour::for_stars(8.5)
}

#[test]
fn the_selected_look_of_a_difficulty_fades_in_with_its_amount() {
    let theme = Theme::default();
    let l = SongSelectLayout::new(1920.0, 1080.0, &theme);
    let colour = Color::rgb(0.2, 0.7, 0.4);
    let at = |lit: f32| stack(&theme, &l, card::Kind::Difficulty { lit, colour });
    let outline_alpha = |shapes: &[Shape]| {
        shapes
            .iter()
            .find(|s| s.outline > 0.0)
            .map_or(0.0, |s| s.colour.a)
    };
    let glow_alpha = |shapes: &[Shape]| {
        shapes
            .iter()
            .find(|s| s.glow > 0.0 && !s.shadow)
            .map_or(0.0, |s| s.colour.a)
    };
    let (off, half, full) = (at(0.0), at(0.5), at(1.0));
    assert_eq!(outline_alpha(&off), 0.0);
    assert_eq!(glow_alpha(&off), 0.0);
    assert!((outline_alpha(&half) - 0.5).abs() < 1e-4);
    assert!((outline_alpha(&full) - 1.0).abs() < 1e-4);
    assert!((glow_alpha(&half) * 2.0 - glow_alpha(&full)).abs() < 1e-4);
    // The base gradient moves from the plain card's fill to the tinted one's.
    let base_from = |shapes: &[Shape]| {
        shapes
            .iter()
            .find(|s| {
                s.gradient.is_some()
                    && s.band == 0.0
                    && s.kind != slam_render::shape::ShapeKind::PatternLayer
            })
            .map(|s| s.colour)
            .unwrap()
    };
    let (a, b, c) = (base_from(&off), base_from(&half), base_from(&full));
    let between = |x: f32, lo: f32, hi: f32| x >= lo.min(hi) - 1e-5 && x <= lo.max(hi) + 1e-5;
    assert!(between(b.g, a.g, c.g) && between(b.r, a.r, c.r) && between(b.b, a.b, c.b));
    assert!(a.g != c.g || a.r != c.r);
}

#[test]
fn a_dark_difficulty_colour_is_lifted_for_the_stripe_the_outline_and_the_glow() {
    let theme = Theme::default();
    let l = SongSelectLayout::new(1920.0, 1080.0, &theme);
    let shapes = stack(
        &theme,
        &l,
        card::Kind::Difficulty {
            lit: 1.0,
            colour: navy(),
        },
    );
    let min = crate::star_colour::lightness(crate::star_colour::accent_for(navy())) - 0.01;
    let stripe = shapes.iter().find(|s| s.band > 0.0).unwrap();
    assert!(crate::star_colour::lightness(stripe.colour) >= min);
    let outline = shapes.iter().find(|s| s.outline > 0.0).unwrap();
    assert!(crate::star_colour::lightness(outline.colour) >= min);
    let glow = shapes.iter().find(|s| s.glow > 0.0 && !s.shadow).unwrap();
    assert!(crate::star_colour::lightness(glow.colour) >= min);
    // The stripe of a dark colour is no longer the colour itself.
    assert!(crate::star_colour::lightness(stripe.colour) > crate::star_colour::lightness(navy()));
}

#[test]
fn the_selected_glow_is_off_with_the_effects() {
    let theme = Theme {
        effects: false,
        ..Theme::default()
    };
    let l = SongSelectLayout::new(1920.0, 1080.0, &theme);
    for kind in [
        card::Kind::Set { open: true },
        card::Kind::Difficulty {
            lit: 1.0,
            colour: Color::rgb(1.0, 0.4, 0.5),
        },
    ] {
        let shapes = stack(&theme, &l, kind);
        assert!(shapes.iter().all(|s| s.shadow || s.glow == 0.0), "{kind:?}");
    }
}

#[test]
fn the_left_column_is_closer_to_the_edge_and_its_cards_stand_apart_like_set_cards() {
    let theme = Theme::default();
    let song = theme.song_select();
    let l = SongSelectLayout::new(1920.0, 1080.0, &theme);
    let scale = l.scale;
    let m = &song.song_mock;
    assert!((l.info.x - m.info_left * 0.5 * scale).abs() < 1e-3);
    assert!(l.info.x < m.info_left * scale);
    // The gap between the beatmap card and the scores card: the one under the toolbar, and
    // never less than the one between two set cards.
    let toolbar_gap = l.info.y - song.toolbar_extent() * scale;
    let parts = l.info_parts;
    let beatmap_bottom =
        parts.bars[3].label.y + parts.bars[3].label.height + m.info_pad_bottom * scale;
    let scores_top = parts.scores_title.y - m.scores_pad_top * scale;
    let gap = toolbar_gap.max(m.set_gap * scale);
    assert!((scores_top - beatmap_bottom - gap).abs() < 1e-3);
}

#[test]
fn the_cards_below_ease_with_the_chip_rows() {
    let theme = Theme::default().song_select();
    let l = SongSelectLayout::new(1920.0, 1080.0, &theme);
    let at = |rows: f32| InfoLayout::with_rows(&l.info, &theme, l.scale, rows);
    let (one, mid, two) = (at(1.0), at(1.5), at(2.0));
    assert_eq!(one, InfoLayout::new(&l.info, &theme, l.scale, 1));
    assert_eq!(two, InfoLayout::new(&l.info, &theme, l.scale, 2));
    let y = |p: &InfoLayout| p.scores_title.y;
    assert!(y(&one) < y(&mid) && y(&mid) < y(&two));
    assert!((y(&mid) - (y(&one) + y(&two)) / 2.0).abs() < 1e-3);
    assert!(one.bars[0].track.y < mid.bars[0].track.y);
}

#[test]
fn the_star_range_reaches_the_plate_edge_and_its_texts_stay_in_the_row() {
    // At a larger scale the range has a line of its own.
    let theme = Theme {
        ui_scale: 0.8,
        ..Theme::default()
    };
    let l = SongSelectLayout::new(1920.0, 1080.0, &theme);
    let f = &l.filters;
    assert!(!f.is_wrapped());
    // The plate runs on to the window's edge and past, as the search line's.
    assert!(f.stars.x + f.stars.width >= l.window_right);
    assert!((f.stars_content_right() - (f.row.x + f.row.width)).abs() < 1e-3);
    // The track and the labels keep inside the row.
    assert!(f.track.x + f.track.width <= f.stars_content_right());
    // Hit testing sees the plate: a point past the row's end but in the plate is the range's.
    let x = f.row.x + f.row.width + 2.0;
    let y = f.stars.y + f.stars.height / 2.0;
    assert!(f.stars.contains(x, y));
    // The boxes keep their text-fitted widths, left-aligned under the search's left edge.
    assert_eq!(f.sort.x, l.search.x);
}

#[test]
fn a_narrow_row_wraps_the_range_to_a_second_line_and_the_boxes_never_vanish() {
    let theme = Theme::default();
    // A tall, narrow window: the row cannot hold the boxes and the range side by side.
    let l = SongSelectLayout::new(400.0, 1080.0, &theme);
    let f = l.filters;
    assert!(f.is_wrapped(), "{:?}", f.row);
    assert!(f.stars.y >= f.row.y + f.row.height);
    assert!(f.bottom() > f.row.y + f.row.height);
    for b in [f.sort, f.group, f.collection] {
        assert!(b.width > 20.0 * l.scale, "{b:?}");
    }
    // The three boxes share the first line inside the row.
    let end = |f: &FilterLayout| {
        let last = f.menu_content(Menu::Collection);
        last.x + last.width
    };
    assert!(end(&f) <= f.row.x + f.row.width + 1e-3);
    // Wide texts cannot push them to nothing or off the line.
    let mut g = f;
    g.fit([10_000.0, 10_000.0, 10_000.0]);
    assert!(end(&g) <= g.row.x + g.row.width + 1e-3);
    assert!(g.sort.width > 0.0 && g.group.width > 0.0 && g.collection.width > 0.0);
    // The list stands under the second line.
    assert!(l.list.y >= f.bottom());
    // A wide window does not wrap, and the boxes keep a usable width however long the texts.
    let small = Theme {
        ui_scale: 0.8,
        ..theme
    };
    let wide = SongSelectLayout::new(1920.0, 1080.0, &small);
    assert!(!wide.filters.is_wrapped());
    let mut w = wide.filters;
    w.fit([10_000.0, 10_000.0, 10_000.0]);
    assert!(w.stars.width - w.bleed >= w.range_min - 1e-3);
    assert!(w.sort.width > 0.0 && w.group.width > 0.0 && w.collection.width > 0.0);
}

#[test]
fn a_tall_toolbar_pushes_the_list_below_the_filter_row() {
    let normal = SongSelectLayout::new(1920.0, 1080.0, &Theme::default());
    let theme = Theme {
        toolbar_height: 80.0,
        ..Theme::default()
    };
    let tall = SongSelectLayout::new(1920.0, 1080.0, &theme);
    assert!(theme.song_select().toolbar_extent() > 44.0);
    assert!(tall.list.y >= tall.filters.bottom());
    assert!(tall.clip[0] >= tall.filters.bottom());
    assert!(tall.fade_top[0] >= tall.filters.bottom());
    assert!(tall.scrollbar.y > normal.scrollbar.y);
    assert!(tall.list.y > normal.list.y);
}

fn sets(n: u64) -> Arc<SongList> {
    Arc::new(SongList {
        sets: (0..n)
            .map(|i| SetRow {
                key: 10 + i,
                artist: format!("artist {i}"),
                title: format!("title {i}"),
                creator: "m".into(),
                artist_romanised: String::new(),
                title_romanised: String::new(),
                best_rank: [0; 2],
                difficulties: vec![DifficultyRow::new(SearchSource {
                    title: &format!("title {i}"),
                    artist: &format!("artist {i}"),
                    ..SearchSource::default()
                })],
            })
            .collect(),
    })
}

#[test]
fn the_open_cards_left_edge_is_found_by_its_position_in_a_filtered_list() {
    let theme = Theme::default();
    let l = SongSelectLayout::new(1920.0, 1080.0, &theme);
    let list = sets(3);
    // Only "title 2" is listed: library set 2 is at position 0.
    let mut filter = SongFilter::for_list(&list);
    let mut q = SearchQuery::default();
    for c in "title 2".chars() {
        assert!(q.push(c));
    }
    filter.apply(&list, &q);
    assert_eq!(filter.set_count(), 1);
    assert_eq!(filter.set_position(2), Some(0));
    let geometry = l.geometry(&filter, 0);
    let y = l.list.y + (geometry.top(0) + geometry.plate(0) / 2.0) * l.scale;
    // Between the open card's lifted edge and where an ordinary card would start.
    let x = l.card_left(y, Row::Set(2)) - l.open_lift / 2.0;
    assert_eq!(l.row_at(x, y, 0.0, &filter, 0), Some(Row::Set(2)));
}

#[test]
fn backspace_at_the_start_of_a_query_does_not_deselect_the_mods() {
    let theme = Theme::default();
    let l = SongSelectLayout::new(1920.0, 1080.0, &theme);
    let mut s = SongSelect::new();
    s.set_list(sets(3), SongFilter::for_list(&sets(3)));
    for c in "ti".chars() {
        s.input(I::Type(c), &l);
    }
    s.input(I::Home, &l);
    // Nothing before the caret: the key does nothing, the mods stay.
    assert_eq!(s.input(I::DeselectMods, &l), None);
    assert_eq!(s.query().as_str(), "ti");
    // With the query emptied, it deselects the mods.
    s.input(I::End, &l);
    s.input(I::DeselectMods, &l);
    s.input(I::DeselectMods, &l);
    assert_eq!(s.query().as_str(), "");
    assert_eq!(
        s.input(I::DeselectMods, &l),
        Some(SongSelectAction::DeselectMods)
    );
}

#[test]
fn a_dark_star_pill_gets_a_light_ring_and_a_light_one_does_not() {
    let theme = Theme::default();
    let line = {
        let mut l = crate::menu::view::Line::new("8.40");
        let mut ts = crate::menu::view::Typesetter::new(
            std::sync::Arc::new(slam_text::FontRegistry::with_builtin()),
            700,
        );
        ts.lay_out(&mut l, 14.0);
        l
    };
    let pills = |stars: f32| {
        let mut fills = Vec::new();
        super::info_panel::push_star_pill(
            &mut |r, c, look| fills.push((*r, c, matches!(look, crate::widgets::Look::Pill))),
            &mut |_, _, _, _| {},
            &line,
            stars,
            &theme,
            1.0,
            0.0,
            0.0,
        );
        fills.into_iter().filter(|f| f.2).collect::<Vec<_>>()
    };
    let dark = pills(8.4);
    assert_eq!(dark.len(), 2);
    assert!(crate::star_colour::lightness(dark[0].1) > crate::star_colour::lightness(dark[1].1));
    assert!(dark[1].0.width < dark[0].0.width);
    assert_eq!(pills(3.3).len(), 1);
}

/// The grey the card's fill layers leave at a pixel of coverage `c` over `backdrop`, for art
/// of brightness `art`: layers blended in drawing order as the shader does (straight alpha),
/// `at_end` choosing the gradient's end instead of its start.
fn composite(
    shapes: &[Shape],
    art_texture: u32,
    art: f32,
    c: f32,
    backdrop: f32,
    at_end: bool,
) -> f32 {
    let mut dst = backdrop;
    for s in shapes {
        let fill = !s.shadow
            && s.glow == 0.0
            && s.band == 0.0
            && s.outline == 0.0
            && s.kind == slam_render::shape::ShapeKind::Rect;
        if !fill {
            continue;
        }
        let colour = match (s.gradient, at_end) {
            (Some(slam_render::shape::Gradient::Horizontal(end)), true) => end,
            _ => s.colour,
        };
        let grey = (colour.r + colour.g + colour.b) / 3.0;
        let texel = if s.texture.0 == art_texture { art } else { 1.0 };
        let a = colour.a * c;
        dst = dst * (1.0 - a) + grey * texel * a;
    }
    dst
}

#[test]
fn a_set_card_with_art_is_one_layer_so_its_edge_is_never_lighter_than_its_inside() {
    let theme = Theme::default();
    let l = SongSelectLayout::new(1920.0, 1080.0, &theme);
    let region = AtlasRegion {
        texture: slam_render::textures::TextureId(7),
        ..white()
    };
    for open in [false, true] {
        for alpha in [1.0, 0.6, 0.2] {
            let mut shapes = Vec::new();
            card::push_card(
                &mut |s: &Shape| shapes.push(*s),
                white(),
                &plate(&l),
                card::Kind::Set { open },
                Some(card::Art { region, alpha }),
                0.5,
                None,
                &theme,
                l.scale,
            );
            for art in [0.3, 1.0] {
                for at_end in [false, true] {
                    let inside = composite(&shapes, 7, art, 1.0, 0.02, at_end);
                    for c in [0.25, 0.5, 0.75] {
                        let edge = composite(&shapes, 7, art, c, 0.02, at_end);
                        assert!(
                            edge <= inside + 1e-4,
                            "open {open} alpha {alpha} art {art} end {at_end} c {c}: {edge} > {inside}"
                        );
                    }
                }
            }
        }
    }
    // Fully shown, the art is the only fill, and it is opaque only through its shade.
    let mut shapes = Vec::new();
    card::push_card(
        &mut |s: &Shape| shapes.push(*s),
        white(),
        &plate(&l),
        card::Kind::Set { open: false },
        Some(card::Art { region, alpha: 1.0 }),
        0.5,
        None,
        &theme,
        l.scale,
    );
    let fills: Vec<_> = shapes
        .iter()
        .filter(|s| !s.shadow && s.glow == 0.0 && s.band == 0.0 && s.outline == 0.0)
        .collect();
    assert_eq!(fills.len(), 1);
    // Even white art is darkened at both ends of the shade.
    let end = match fills[0].gradient {
        Some(slam_render::shape::Gradient::Horizontal(end)) => end,
        other => panic!("{other:?}"),
    };
    for c in [fills[0].colour, end] {
        assert!(c.r < 0.9 && c.g < 0.9 && c.b < 0.9);
    }
}

#[test]
fn the_star_range_slider_spans_zero_to_ten() {
    let l = SongSelectLayout::new(1920.0, 1080.0, &Theme::default());
    let f = &l.filters;
    assert_eq!(STAR_MAX, 10.0);
    let (low, high) = (f.handle_x(0.0), f.handle_x(STAR_MAX));
    assert!((low - (f.track.x + f.handle_radius)).abs() < 1e-3);
    assert!((high - (f.track.x + f.track.width - f.handle_radius)).abs() < 1e-3);
    // The middle of the track is 5 stars, and 10 is "no upper limit".
    assert!((f.value_at((low + high) / 2.0) - 5.0).abs() < 0.02);
    assert_eq!(f.value_at(high + 50.0), STAR_MAX);
    let choice = FilterChoice {
        star_min: 3.0,
        star_max: 10.0,
        ..FilterChoice::default()
    };
    assert_eq!(choice.clone().clamped().star_max, 10.0);
    assert!(
        FilterChoice {
            star_max: 12.0,
            ..choice
        }
        .clamped()
        .star_max
            <= STAR_MAX
    );
}

#[test]
fn the_left_column_is_wider_and_clear_of_the_list_at_every_scale() {
    let theme = Theme::default();
    let song = theme.song_select();
    let base = SongSelectLayout::new(1920.0, 1080.0, &theme);
    let mockup_width = song.song_mock.info_width * base.scale;
    assert!(base.info.width > mockup_width);
    for (w, h, ui) in [
        (1920.0, 1080.0, 1.0),
        (1280.0, 720.0, 1.0),
        (1280.0, 720.0, 1.5),
        (1440.0, 1080.0, 1.2),
        (2560.0, 1440.0, 0.8),
        (800.0, 600.0, 1.0),
    ] {
        let l = SongSelectLayout::new(w, h, &theme.with_ui_scale(ui));
        assert!(l.info.x >= 0.0 && l.info.x + l.info.width <= w, "{w}x{h}");
        assert!(l.info.x + l.info.width <= l.search.x, "{w}x{h} ui {ui}");
        assert!(l.info.x + l.info.width <= l.list.x + l.open_lift, "{w}x{h}");
    }
}

#[test]
fn a_rating_beyond_ten_fills_the_row_and_adds_a_plus_chip() {
    use super::card::{filled_stars, stars_beyond_the_row};
    // 9.99: nine stars, no chip. 10.0 and 10.5: the full row, still no chip. 12.4: "+2".
    assert_eq!((filled_stars(9.99), stars_beyond_the_row(9.99)), (9, None));
    assert_eq!((filled_stars(10.0), stars_beyond_the_row(10.0)), (10, None));
    assert_eq!((filled_stars(10.5), stars_beyond_the_row(10.5)), (10, None));
    assert_eq!(
        (filled_stars(11.0), stars_beyond_the_row(11.0)),
        (10, Some(1))
    );
    assert_eq!(
        (filled_stars(12.4), stars_beyond_the_row(12.4)),
        (10, Some(2))
    );
    assert_eq!(stars_beyond_the_row(1000.0), Some(card::MAX_PLUS));
    assert_eq!(stars_beyond_the_row(0.0), None);
}

#[test]
fn the_plus_chip_stays_clear_of_the_pp_and_the_pill_at_ui_1_2() {
    let theme = Theme::default().with_ui_scale(1.2);
    let song = theme.song_select();
    let m = &song.song_mock;
    for (w, h) in [(1440.0, 1080.0), (1280.0, 720.0), (1920.0, 1080.0)] {
        let l = SongSelectLayout::new(w, h, &song);
        let scale = l.scale;
        // The widest chip, "+30" in the badge font, at a generous 0.7 em per glyph.
        let chip_width = (3.0 * 0.7 * m.badge_font + 2.0 * 6.0) * scale;
        let star = m.difficulty_star * scale;
        let row_end = m.difficulty_stars_left * scale
            + 10.0 * (star + m.difficulty_star_gap * scale)
            + star * 0.25
            + chip_width;
        // The card's left edge to the pp's left edge: the pp text is 5 digits and "pp" wide.
        let pp_left = (l
            .card_width
            .min(w + (m.card_width - m.arc_reach) * scale - l.list.x))
            - m.difficulty_pp_right * scale
            - 7.0 * 0.6 * m.pill_font * scale;
        assert!(row_end < pp_left, "{w}x{h}: {row_end} vs {pp_left}");
    }
}

#[test]
fn the_difficulty_name_sits_lower_and_closer_to_its_stars_with_the_pair_centred() {
    use super::view::{DIFFICULTY_NAME_DROP, DIFFICULTY_STARS_DROP};
    let m = Theme::default().song_mock;
    // The name drops more than the stars: the gap closes, and neither leaves the 56 px card.
    const { assert!(DIFFICULTY_NAME_DROP > DIFFICULTY_STARS_DROP && DIFFICULTY_STARS_DROP > 0.0) };
    let unit = crate::theme::typography::units(1.0);
    let gap =
        |name: f32, stars: f32| (m.difficulty_stars_top + stars) - (m.difficulty_name_top + name);
    assert!(gap(DIFFICULTY_NAME_DROP, DIFFICULTY_STARS_DROP) < gap(0.0, 0.0));
    // The pair (name line of about 19 mockup px down to the stars' bottom) is centred within
    // 1.5 mockup px of the card's middle, after the drop.
    let (top, bottom) = (
        m.difficulty_name_top + DIFFICULTY_NAME_DROP,
        m.difficulty_stars_top + DIFFICULTY_STARS_DROP + m.difficulty_star,
    );
    let middle = m.difficulty_height / 2.0;
    assert!(
        ((top + bottom) / 2.0 - middle).abs() < 1.5 * unit,
        "{} vs {middle}",
        (top + bottom) / 2.0
    );
}

#[test]
fn the_filter_boxes_are_never_squeezed_under_their_words() {
    for ui_scale in [0.8, 0.9, 1.0, 1.2, 1.4] {
        let theme = Theme {
            ui_scale,
            ..Theme::default()
        };
        let l = SongSelectLayout::new(1920.0, 1080.0, &theme);
        let f = l.filters;
        let words = theme.song_select().song_mock.filter_widths;
        for (b, words) in [f.sort, f.group, f.collection].into_iter().zip(words) {
            assert!(b.width >= words * l.scale - 1e-3, "{ui_scale}: {b:?}");
        }
        let track = 100.0 * (768.0 / 1080.0) * l.scale;
        assert!(f.track.width >= track, "{ui_scale}: {}", f.track.width);
    }
}

#[test]
fn the_boxes_alone_on_their_line_fill_it() {
    let l = SongSelectLayout::new(1920.0, 1080.0, &Theme::default());
    let mut f = l.filters;
    assert!(f.is_wrapped());
    f.fit([150.0, 100.0, 120.0]);
    // The words and the chevron keep in the row, the plate runs on as the range's under it.
    let last = f.menu_content(Menu::Collection);
    assert!((last.x + last.width - f.row.x - f.row.width).abs() < 1e-2);
    let edge = |r: crate::menu::Rect| r.x + r.width;
    assert!((edge(f.collection) - edge(f.stars)).abs() < 1e-2);
    assert!(f.sort.width > f.collection.width - f.bleed);
}
