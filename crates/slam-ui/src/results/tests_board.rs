//! Tests of the screen B's model and the miss browser (ADR-0248).

use super::board::*;
use super::misses::*;
use super::{Rank, Results, ResultsInput, ResultsLayout};
use crate::theme::Theme;

const MS: u64 = 1_000_000;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn the_layout_keeps_the_columns_and_bar_inside_the_window() {
    let theme = Theme::default();
    for (w, h) in [
        (1920.0, 1080.0),
        (1280.0, 720.0),
        (1024.0, 768.0),
        (2560.0, 1080.0),
    ] {
        let l = BoardLayout::new(w, h, &theme);
        let inside = |r: &crate::menu::Rect| {
            r.x >= -0.5 && r.y >= -0.5 && r.x + r.width <= w + 0.5 && r.y + r.height <= h + 0.5
        };
        let bounds = |part: Part| {
            let p = l.find(part).unwrap();
            p.bounds(&p.own())
        };
        let left = bounds(Part::Panel);
        let bar = bounds(Part::Footer);
        assert!(inside(&left), "{w}x{h}");
        assert!(inside(&bar), "{w}x{h}");
        assert!((bar.width - w).abs() < 0.5 && (bar.y + bar.height - h).abs() < 0.5);
        for card in Card::ALL {
            let r = bounds(Part::Card(card));
            assert!(inside(&r), "{card:?} at {w}x{h}");
            // The cards end above the bar.
            assert!(r.y + r.height <= bar.y + 0.01, "{card:?} at {w}x{h}");
            assert!(r.x >= left.x + left.width, "{card:?} at {w}x{h}");
        }
        for b in BarButton::ALL {
            let r = l.button(b).unwrap();
            assert!(bar.contains(r.x + 1.0, r.y + 1.0));
            assert_eq!(l.button_at(r.x + 2.0, r.y + 2.0), Some(b));
        }
    }
    // At the mockup's size the left column is 600 px wide.
    let l = BoardLayout::new(1920.0, 1080.0, &theme);
    let p = l.find(Part::Panel).unwrap();
    assert!(close(p.bounds(&p.own()).width, 600.0));
    let p = l.find(Part::Card(Card::Judgements)).unwrap();
    assert!(close(p.bounds(&p.own()).x, 40.0 + 600.0 + 18.0));
}

#[test]
fn the_ring_runs_through_the_rank_colours_and_ends_in_the_ranks() {
    let theme = Theme::default();
    let same = |a: slam_render::Color, b: slam_render::Color| {
        close(a.r, b.r) && close(a.g, b.g) && close(a.b, b.b) && close(a.a, b.a)
    };
    assert!(same(
        ring_colour(0.5, 0.3, Rank::A, &theme),
        rank_colour(Rank::D, &theme)
    ));
    assert!(same(
        ring_colour(0.85, 0.5, Rank::A, &theme),
        rank_colour(Rank::B, &theme)
    ));
    // Filled: the rank's own colour, even when the accuracy says otherwise (stable).
    assert!(same(
        ring_colour(0.85, 1.0, Rank::S, &theme),
        rank_colour(Rank::S, &theme)
    ));
    // Silver ranks take the theme's silver.
    assert_eq!(rank_colour(Rank::XH, &theme), theme.rank_silver);
}

#[test]
fn the_entrance_follows_the_storyboard_and_a_press_skips_it() {
    let theme = Theme::default();
    let at = |ms: u64| Entrance::at(0, ms * MS, false, false, &theme);
    let start = at(0);
    assert_eq!(start.fill, 0.0);
    assert_eq!(start.rank.fall, 0.0);
    assert!(start.cards.iter().all(|c| *c == 0.0));
    // Cards rise one after another.
    let mid = at(300);
    assert!(mid.cards[0] > mid.cards[5]);
    // The ring fills before the letter drops.
    let filling = at(900);
    assert!(filling.fill > 0.0 && filling.fill < 1.0);
    assert_eq!(filling.rank.fall, 0.0);
    let done = at(5_000);
    assert!(done.done());
    // The blow, then what it set going.
    let blow = at(1_671);
    assert!(blow.rank.landed() && blow.rank.after < 0.01 && !blow.done());
    let skipped = Entrance::at(0, 0, true, false, &theme);
    assert_eq!(skipped, Entrance::DONE);
    // A saved score opened from the list: the rank in place at once, the cards still rise.
    let viewed = Entrance::at(0, 1, false, true, &theme);
    assert_eq!((viewed.fill, viewed.rank.after), (1.0, 1.0));
    assert!(viewed.cards.iter().all(|c| *c < 1.0));
}

#[test]
fn the_histogram_spans_the_hundreds_window_and_clamps_the_rest() {
    let timings = [
        [0.0, -200.0],
        [0.0, -90.0],
        [0.0, 0.0],
        [0.0, 0.1],
        [0.0, 89.9],
        [0.0, 500.0],
    ];
    let bins = histogram(&timings, 90.0);
    assert_eq!(bins.iter().sum::<u32>(), 6);
    assert_eq!(bins[0], 2);
    assert_eq!(bins[HISTOGRAM_BINS / 2], 2);
    assert_eq!(bins[HISTOGRAM_BINS - 1], 2);
    assert_eq!(histogram(&timings, 0.0), [0; HISTOGRAM_BINS]);
}

#[test]
fn drift_finds_the_span_furthest_from_the_average() {
    // Steady at 0 except 40–60 s, 15 ms late.
    let timings: Vec<_> = (0..120)
        .map(|i| {
            let t = f64::from(i) * 1000.0;
            [
                t,
                if (40_000.0..60_000.0).contains(&t) {
                    15.0
                } else {
                    0.0
                },
            ]
        })
        .collect();
    let d = drift(&timings, [0.0, 120_000.0]).unwrap();
    assert!(d.late);
    assert_eq!((d.from_ms, d.to_ms), (40_000.0, 60_000.0));
    let steady: Vec<_> = (0..120).map(|i| [f64::from(i) * 1000.0, 1.0]).collect();
    assert_eq!(drift(&steady, [0.0, 120_000.0]), None);
}

#[test]
fn shares_and_clock_texts() {
    let shares = judgement_shares([252, 18, 3, 7]);
    assert!(close(shares[0].share, 0.9));
    assert_eq!(judgement_shares([0; 4])[0].share, 0.0);
    let mut out = String::new();
    write_clock(&mut out, 42_315.0, true).unwrap();
    assert_eq!(out, "0:42.315");
    out.clear();
    write_clock(&mut out, 70_000.0, false).unwrap();
    assert_eq!(out, "1:10");
}

fn point(time: f64, x: f32, pressed: bool) -> CursorPoint {
    CursorPoint {
        time,
        position: [x, 192.0],
        held: pressed,
        pressed,
    }
}

fn circle(offset: Option<f64>, judgement: f64, trajectory: Vec<CursorPoint>) -> MissEntry {
    MissEntry {
        kind: MissKind::Circle,
        object: 3,
        target_ms: 1000.0,
        judgement_ms: judgement,
        position: [100.0, 192.0],
        radius: 10.0,
        offset,
        trajectory,
        neighbours: Vec::new(),
    }
}

#[test]
fn misses_read_why_from_the_press_and_the_cursor() {
    let meh = 137.0;
    // Judged at a press 151 ms early.
    let early = circle(Some(-151.0), 849.0, vec![point(849.0, 103.0, true)]);
    let f = facts(&early, meh);
    assert_eq!(f.reason, MissReason::TooEarly);
    assert_eq!(f.press_offset, Some(-151.0));
    assert!(close(f.distance.unwrap(), 0.3));
    // A press in time 1.6 radii off the circle, then the timeout.
    let off = circle(
        Some(137.0),
        1137.0,
        vec![point(990.0, 110.0, false), point(1018.0, 116.0, true)],
    );
    let f = facts(&off, meh);
    assert_eq!(f.reason, MissReason::OffCircle);
    assert_eq!(f.press_offset, Some(18.0));
    assert!(close(f.distance.unwrap(), 1.6));
    // In time and on the circle: something else held the input.
    let locked = circle(Some(137.0), 1137.0, vec![point(1010.0, 101.0, true)]);
    assert_eq!(facts(&locked, meh).reason, MissReason::Locked);
    // Pressed after the window.
    let late = circle(Some(137.0), 1137.0, vec![point(1164.0, 105.0, true)]);
    let f = facts(&late, meh);
    assert_eq!(f.reason, MissReason::TooLate);
    assert_eq!(f.press_offset, Some(164.0));
    // No press at all; the distance is the cursor's at the target.
    let none = circle(
        Some(137.0),
        1137.0,
        vec![point(900.0, 100.0, false), point(1100.0, 120.0, false)],
    );
    let f = facts(&none, meh);
    assert_eq!(f.reason, MissReason::NoPress);
    assert!(close(f.distance.unwrap(), 1.0));
    // Slider parts and spinners are named by their kind.
    let tick = MissEntry {
        kind: MissKind::SliderTick,
        ..none.clone()
    };
    assert_eq!(facts(&tick, meh).reason, MissReason::SliderBreak);
    let spinner = MissEntry {
        kind: MissKind::Spinner,
        trajectory: Vec::new(),
        ..none
    };
    let f = facts(&spinner, meh);
    assert_eq!((f.reason, f.distance), (MissReason::Spinner, None));
}

fn object(time: f64, number: u32) -> FrameObject {
    FrameObject {
        time,
        position: [0.0, 0.0],
        radius: 30.0,
        number,
        spinner: false,
    }
}

#[test]
fn a_frame_takes_the_neighbours_on_screen_around_the_miss() {
    let objects = [
        object(0.0, 1),
        object(500.0, 2),
        object(1000.0, 3),
        object(1400.0, 4),
        object(3000.0, 5),
    ];
    let frame = frame_objects(&objects, 2, 600.0);
    assert_eq!(
        frame.iter().map(|o| o.number).collect::<Vec<_>>(),
        [2, 3, 4]
    );
    // Too far apart to be on screen together: the miss alone.
    let frame = frame_objects(&objects, 4, 600.0);
    assert_eq!(frame.iter().map(|o| o.number).collect::<Vec<_>>(), [5]);
    let frame = frame_objects(&objects, 0, 600.0);
    assert_eq!(frame.iter().map(|o| o.number).collect::<Vec<_>>(), [1, 2]);
    assert!(frame_objects(&objects, 9, 600.0).is_empty());
}

fn kinds() -> Vec<MissEntry> {
    [
        MissKind::Circle,
        MissKind::SliderTick,
        MissKind::Circle,
        MissKind::Spinner,
    ]
    .into_iter()
    .enumerate()
    .map(|(i, kind)| MissEntry {
        kind,
        target_ms: 1000.0 * (i + 1) as f64,
        ..circle(None, 0.0, Vec::new())
    })
    .collect()
}

#[test]
fn the_browser_steps_filters_and_closes() {
    let theme = Theme::default();
    let layout = BrowserLayout::new(1920.0, 1080.0, &theme);
    let motion = super::ResultsMotion::from_theme(&theme);
    let misses = kinds();
    let playable = [0.0, 5000.0];
    let mut browser = MissBrowser::open(0, 0);
    browser.input(BrowserInput::Next, &misses, playable, &layout, &motion, 1);
    assert_eq!(browser.selected, 1);
    browser.input(
        BrowserInput::Previous,
        &misses,
        playable,
        &layout,
        &motion,
        1,
    );
    browser.input(
        BrowserInput::Previous,
        &misses,
        playable,
        &layout,
        &motion,
        1,
    );
    assert_eq!(browser.selected, 0);
    // Circles only: the next one skips the slider tick.
    browser.input(
        BrowserInput::NextFilter,
        &misses,
        playable,
        &layout,
        &motion,
        1,
    );
    assert_eq!(browser.filter, MissFilter::Circles);
    browser.input(BrowserInput::Next, &misses, playable, &layout, &motion, 1);
    assert_eq!(browser.selected, 2);
    // Spinners only: the selection moves to one that is listed.
    browser.input(
        BrowserInput::NextFilter,
        &misses,
        playable,
        &layout,
        &motion,
        1,
    );
    browser.input(
        BrowserInput::NextFilter,
        &misses,
        playable,
        &layout,
        &motion,
        1,
    );
    assert_eq!(browser.filter, MissFilter::Spinners);
    assert_eq!(browser.selected, 3);
    // A press on the timeline picks the miss under it.
    let tl = layout.timeline;
    let x = tl.x + timeline_fraction(1000.0, playable) * tl.width;
    browser.input(
        BrowserInput::PointerPress {
            x,
            y: tl.y + tl.height / 2.0,
        },
        &misses,
        playable,
        &layout,
        &motion,
        1,
    );
    assert_eq!(browser.selected, 0);
    let watch = layout.control(BrowserControl::WatchFrom).centre();
    assert_eq!(
        browser.input(
            BrowserInput::PointerPress {
                x: watch[0],
                y: watch[1]
            },
            &misses,
            playable,
            &layout,
            &motion,
            1
        ),
        Some(BrowserAction::WatchUnavailable)
    );
    // A press outside the window closes it.
    assert_eq!(
        browser.input(
            BrowserInput::PointerPress { x: 1.0, y: 1.0 },
            &misses,
            playable,
            &layout,
            &motion,
            5
        ),
        Some(BrowserAction::Closed)
    );
    assert!(browser.gone(5 + Theme::ns(theme.results_window_ms), &theme));
}

#[test]
fn the_screen_skips_its_entrance_on_a_press_then_opens_the_browser() {
    let theme = Theme::default();
    let layout = ResultsLayout::new(1920.0, 1080.0, &theme);
    let board = layout.board.unwrap();
    let mut screen = Results::new(super::tests::sample_data());
    screen.start(0);
    // During the entrance Retry only skips it.
    assert_eq!(screen.input(ResultsInput::Retry, &layout, MS), None);
    assert!(screen.snapshot().skipped);
    let detail = ResultsDetail {
        misses: kinds(),
        miss_count: 4,
        playable: [0.0, 5000.0],
        hit_windows: [42.0, 90.0, 137.0],
        ..ResultsDetail::default()
    };
    screen.set_detail(std::sync::Arc::new(detail), 0);
    let [x, y] = board.miss_row(2).unwrap().centre();
    screen.input(ResultsInput::PointerPress { x, y }, &layout, 2 * MS);
    assert!(screen.browsing());
    assert_eq!(screen.snapshot().browser.unwrap().selected, 2);
    // Down steps through the browser, Esc closes it and does not leave the screen.
    screen.input(ResultsInput::Step { forward: true }, &layout, 3 * MS);
    assert_eq!(screen.snapshot().browser.unwrap().selected, 3);
    assert_eq!(screen.input(ResultsInput::Back, &layout, 4 * MS), None);
    assert!(!screen.browsing());
    // Once it has gone, Esc leaves.
    let later = 4 * MS + Theme::ns(theme.results_window_ms) + 1;
    assert_eq!(
        screen.input(ResultsInput::Back, &layout, later),
        Some(super::ResultsAction::Back)
    );
}

#[test]
fn the_preview_zooms_under_the_wheel_pans_and_takes_its_speed_from_the_slider() {
    use super::preview::{PreviewSource, ZOOM_RANGE};
    let theme = Theme::default();
    let layout = BrowserLayout::new(1920.0, 1080.0, &theme);
    let motion = super::ResultsMotion::from_theme(&theme);
    let misses = kinds();
    let playable = [0.0, 5000.0];
    let mut browser = MissBrowser::open(0, 0);
    browser.set_source(
        PreviewSource::Ready {
            id: 1,
            span: [-2000.0, 2000.0],
        },
        0,
    );
    let input = |b: &mut MissBrowser, i| b.input(i, &misses, playable, &layout, &motion, 1);
    // The wheel over the picture zooms in.
    let [cx, cy] = layout.field.centre();
    input(&mut browser, BrowserInput::PointerMove { x: cx, y: cy });
    input(&mut browser, BrowserInput::Scroll(-2.0));
    assert!(browser.zoom.zoom > ZOOM_RANGE[0]);
    assert_eq!(browser.scroll, 0.0);
    // A drag moves the zoomed picture.
    let centre = browser.zoom.centre;
    input(&mut browser, BrowserInput::PointerPress { x: cx, y: cy });
    input(
        &mut browser,
        BrowserInput::PointerMove {
            x: cx + 40.0,
            y: cy,
        },
    );
    input(&mut browser, BrowserInput::PointerRelease);
    assert!(browser.zoom.centre[0] < centre[0]);
    assert!(browser.drag.is_none());
    // The chip shows the whole playfield again.
    let chip = layout.control(BrowserControl::Zoom).centre();
    input(
        &mut browser,
        BrowserInput::PointerPress {
            x: chip[0],
            y: chip[1],
        },
    );
    assert_eq!(browser.zoom.zoom, ZOOM_RANGE[0]);
    // The speed slider's right end is 2x.
    let speed = layout.control(BrowserControl::Speed);
    input(
        &mut browser,
        BrowserInput::PointerPress {
            x: speed.x + speed.width - 0.5,
            y: speed.y + speed.height / 2.0,
        },
    );
    assert_eq!(browser.playback.speed, 2.0);
    input(&mut browser, BrowserInput::PointerRelease);
}

#[test]
fn a_saved_score_opened_from_the_list_leaves_on_the_first_back() {
    let theme = Theme::default();
    let layout = ResultsLayout::new(1920.0, 1080.0, &theme);
    let mut screen = Results::new(super::tests::sample_data());
    screen.view_saved();
    screen.start(0);
    // No rank entrance to skip (ADR-0249): Back leaves at once.
    assert_eq!(
        screen.input(ResultsInput::Back, &layout, MS),
        Some(super::ResultsAction::Back)
    );
}

#[test]
fn lazers_screen_scrolls_to_its_statistics_page_and_slams_does_not() {
    // lazer's results have a statistics page under them; the wheel brings it up by the room
    // between the toolbar and the footer, which stays (ADR-0313).
    let theme = Theme::default();
    let argon = super::argon::builtin_argon_section();
    let board = BoardLayout::from_section(&argon, 1920.0, 1080.0, &theme);
    assert!(board.lazer);
    let span = 1080.0 - board.top - board.bottom;
    assert!(close(board.scrolled(1.0), span) && close(board.page_top(1.0), board.top));
    assert!(close(board.page_top(0.0), 1080.0 - board.bottom));
    let mut layout = ResultsLayout::new(1920.0, 1080.0, &theme);
    layout.board = Some(board);
    let mut screen = Results::new(super::tests::data(
        [super::ResultsStat::default(); super::StatKind::COUNT],
    ));
    screen.input(ResultsInput::Scroll { delta: 2.0 }, &layout, 0);
    assert!(screen.snapshot().scroll_target() > 0.0);
    screen.input(ResultsInput::Edge { bottom: true }, &layout, 0);
    assert_eq!(screen.snapshot().scroll_target(), 1.0);
    // The page's parts stand in three columns inside the window.
    for (_, r) in statistics_page(1920.0, 1.0) {
        assert!(r.x >= 0.0 && r.x + r.width <= 1920.0 && r.y + r.height <= span);
    }
    let slam = BoardLayout::new(1920.0, 1080.0, &theme);
    assert_eq!(slam.scrolled(1.0), 0.0);
    let mut layout = ResultsLayout::new(1920.0, 1080.0, &theme);
    layout.board = Some(slam);
    let mut screen = Results::new(super::tests::data(
        [super::ResultsStat::default(); super::StatKind::COUNT],
    ));
    screen.input(ResultsInput::Edge { bottom: true }, &layout, 0);
    assert_eq!(screen.snapshot().scroll_target(), 0.0);
}

#[test]
fn the_statistics_pages_misses_open_the_browser() {
    // lazer's statistics page and stable's both list the misses; a row opens the browser at
    // it (ADR-0313).
    let theme = Theme::default();
    let detail = std::sync::Arc::new(ResultsDetail {
        misses: kinds(),
        miss_count: 4,
        playable: [0.0, 5000.0],
        hit_windows: [42.0, 90.0, 137.0],
        ..ResultsDetail::default()
    });
    let rows_of = |width: f32, s: f32| {
        let card = super::parts::statistics_misses(width, s);
        let (rows, _) = super::parts::misses_geometry([card.width, card.height], s);
        (card, rows)
    };
    // lazer's: scrolled all the way, the page stands under the toolbar.
    let argon = super::argon::builtin_argon_section();
    let board = BoardLayout::from_section(&argon, 1920.0, 1080.0, &theme);
    let mut layout = ResultsLayout::new(1920.0, 1080.0, &theme);
    layout.board = Some(board);
    let mut screen = Results::new(super::tests::sample_data());
    screen.set_detail(std::sync::Arc::clone(&detail), 0);
    screen.input(ResultsInput::Edge { bottom: true }, &layout, MS);
    let (card, rows) = rows_of(1920.0, board.scale);
    let later = 10 * Theme::ns(theme.results_scroll_ms) + MS;
    let [x, y] = rows[1].centre();
    let at = [card.x + x, board.page_top(1.0) + card.y + y];
    screen.input(
        ResultsInput::PointerPress { x: at[0], y: at[1] },
        &layout,
        later,
    );
    assert_eq!(screen.snapshot().browser.unwrap().selected, 1);
    // stable's, scrolled all the way.
    let layout = ResultsLayout::new_for(1920.0, 1080.0, &theme, Some(&super::tests::art()));
    let page = layout.page.unwrap();
    let mut screen = Results::new(super::tests::sample_data());
    screen.set_detail(detail, 0);
    screen.input(ResultsInput::Edge { bottom: true }, &layout, MS);
    let (card, rows) = rows_of(page.width, page.scale);
    let [x, y] = rows[2].centre();
    let top = page.top - layout.scroll_area;
    screen.input(
        ResultsInput::PointerPress {
            x: card.x + x,
            y: top + card.y + y,
        },
        &layout,
        later,
    );
    assert_eq!(screen.snapshot().browser.unwrap().selected, 2);
}
