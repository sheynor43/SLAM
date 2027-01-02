use std::sync::Arc;

use slam_text::FontRegistry;

use super::super::{
    DifficultyRow, MAX_SCORE_MODS, ScoreMods, SearchSource, SetRow, SongFilter, SongList,
    SongSelect,
};
use super::*;

fn labels() -> DetailLabels {
    DetailLabels {
        guest: "Guest".into(),
        mapped_by: "mapped by".into(),
        tab_local: "Local".into(),
        tab_replays: "Replays".into(),
        length: "Length".into(),
        bpm: "BPM".into(),
        circles: "Circles".into(),
        sliders: "Sliders".into(),
        spinners: "Spinners".into(),
        circle_size: "CS".into(),
        approach_rate: "AR".into(),
        overall_difficulty: "OD".into(),
        drain_rate: "HP".into(),
        scores: "Local scores".into(),
        no_scores: "No local scores".into(),
        accuracy: "ACCURACY".into(),
        combo: "MAX COMBO".into(),
        unstable_rate: "UR".into(),
        misses: "Miss".into(),
        speed: "speed".into(),
        use_mods: "Use mods".into(),
        show_file: "Show file".into(),
        pp_suffix: "pp".into(),
        months: [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ]
        .map(str::to_owned),
        months_long: std::array::from_fn(|i| format!("Month {i}")),
        current_year: 2026,
    }
}

fn stats() -> DetailStats {
    DetailStats {
        length_ms: 205_400,
        bpm_minimum: 180,
        bpm_maximum: 180,
        bpm_most_common: 180,
        circles: 512,
        sliders: 300,
        spinners: 2,
    }
}

fn details(scores: Option<LocalScores>) -> BeatmapDetails {
    BeatmapDetails {
        circle_size: 4.0,
        approach_rate: 9.3,
        overall_difficulty: 8.0,
        drain_rate: 5.0,
        stats: Some(stats()),
        scores,
    }
}

fn row(score: u64) -> ScoreRow {
    ScoreRow {
        total_score: score,
        accuracy: 0.98457,
        max_combo: 1234,
        rank: *b"SH",
        mods: ScoreMods::from_acronyms(["HD", "DT"]),
        multiplier: 1.1801,
        date_ms: 1_794_681_000_000,
        ..Default::default()
    }
}

struct Rig {
    panel: InfoPanel,
    type_setter: Typesetter,
    theme: Theme,
    screen: SongSelect,
}

impl Rig {
    fn new() -> Rig {
        let theme = Theme::default();
        let mut screen = SongSelect::new();
        let list = Arc::new(SongList {
            sets: vec![SetRow {
                key: 1,
                artist: "Artist".into(),
                title: "Title".into(),
                creator: "mapper".into(),
                artist_romanised: String::new(),
                title_romanised: String::new(),
                best_rank: [0; 2],
                difficulties: vec![DifficultyRow::new(SearchSource {
                    difficulty: "Insane",
                    ..SearchSource::default()
                })],
            }],
        });
        let filter = SongFilter::for_list(&list);
        screen.set_list(list, filter);
        let mut type_setter = Typesetter::new(Arc::new(FontRegistry::with_builtin()), 700);
        let mut panel = InfoPanel::new(&labels());
        panel.lay_out(&mut type_setter, &theme, 1.0);
        Rig {
            panel,
            type_setter,
            theme,
            screen,
        }
    }

    fn show(&mut self, details: BeatmapDetails) {
        self.screen.set_details(Some(details));
        let snapshot = self.screen.snapshot();
        let layout = SongSelectLayout::new(1280.0, 768.0, &self.theme);
        self.panel
            .refresh(&mut self.type_setter, &self.theme, &layout, &snapshot);
    }

    /// How many boxes and non-empty texts the panel draws for `details`.
    fn drawn(&mut self, details: BeatmapDetails) -> (usize, usize) {
        let mut screen = self.screen.clone();
        screen.set_details(Some(details));
        let snapshot = screen.snapshot();
        let layout = SongSelectLayout::new(1280.0, 768.0, &self.theme);
        let (mut rects, texts) = (0, std::cell::Cell::new(0));
        self.panel.push(
            &mut self.type_setter,
            &layout,
            &self.theme,
            &snapshot,
            1.0,
            0,
            &mut |_, _, _| rects += 1,
            &mut |line, _, _, _| texts.set(texts.get() + usize::from(!line.text.is_empty())),
        );
        (rects, texts.get())
    }

    /// The colours of the plain strips drawn at `opacity`: the beatmap card's top line.
    fn outlines(&mut self, details: BeatmapDetails, opacity: f32) -> Vec<Color> {
        let mut screen = self.screen.clone();
        screen.set_details(Some(details));
        let snapshot = screen.snapshot();
        let layout = SongSelectLayout::new(1280.0, 768.0, &self.theme);
        let mut found = Vec::new();
        self.panel.push(
            &mut self.type_setter,
            &layout,
            &self.theme,
            &snapshot,
            opacity,
            0,
            &mut |_, colour, look| {
                if matches!(look, Look::Plain) {
                    found.push(colour);
                }
            },
            &mut |_, _, _, _| {},
        );
        found
    }
}

#[test]
fn the_panel_writes_the_name_statistics_and_values() {
    let mut rig = Rig::new();
    rig.show(details(None));
    // The set's title and artist, then the difficulty's name (ADR-0210).
    assert_eq!(rig.panel.name.text, "Title");
    assert_eq!(rig.panel.artist.text, "Artist");
    assert_eq!(rig.panel.diff.text, "Insane");
    let chips: Vec<_> = rig
        .panel
        .chip_values
        .iter()
        .map(|l| l.text.as_str())
        .collect();
    assert_eq!(chips, ["03:25", "180", "512", "300", "2"]);
    assert_eq!(rig.panel.stats.text, "Length 03:25  \u{b7}  BPM 180");
    assert_eq!(
        rig.panel.counts.text,
        "Circles 512  \u{b7}  Sliders 300  \u{b7}  Spinners 2"
    );
    let values: Vec<_> = rig.panel.values.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(values, ["4", "9.3", "8", "5"]);
}

#[test]
fn no_scores_leave_the_rows_empty_and_scores_fill_them() {
    let mut rig = Rig::new();
    rig.show(details(Some(LocalScores::default())));
    assert!(rig.panel.scores.iter().all(|l| l.score.text.is_empty()));
    let mut scores = LocalScores::default();
    scores.rows[0] = Some(row(1_234_567));
    scores.rows[1] = Some(ScoreRow {
        mods: ScoreMods::default(),
        ..row(900)
    });
    rig.show(details(Some(scores)));
    let first = &rig.panel.scores[0];
    assert_eq!(first.rank.text, "SH");
    assert_eq!(first.score.text, "1,234,567");
    assert_eq!(first.place.text, "1");
    assert_eq!(first.sub.text, "98.45% \u{b7} 1234x \u{b7} 14 Nov");
    assert_eq!(first.pp.text, "", "no performance in the record");
    assert_eq!(first.extra.words(), "HD DT");
    assert_eq!(rig.panel.scores[1].extra.words(), "");
    assert_eq!(rig.panel.scores[1].place.text, "2");
    // With a performance and a date of another year.
    scores.extra[0] = ScoreExtra {
        pp: Some(312.4),
        local: Some((19_000, 0)),
        ..Default::default()
    };
    rig.show(details(Some(scores)));
    assert_eq!(rig.panel.scores[0].pp.text, "312pp");
    assert!(rig.panel.scores[0].sub.text.ends_with("8 Jan 2022"));
    assert!(rig.panel.scores[2].score.text.is_empty());
}

#[test]
fn the_empty_state_draws_its_line_and_rows_draw_boxes() {
    let mut rig = Rig::new();
    let empty = details(Some(LocalScores::default()));
    rig.show(empty);
    let (rects, texts) = rig.drawn(empty);
    // The two cards and the line along the first's top, the bars (a track and a fill each),
    // the five chips and the active tab's pill.
    assert_eq!(rects, 2 + 1 + 8 + 5 + 1);
    // Title, artist, difficulty, "mapped by" and the mapper, 4 labels, 4 values, the chips'
    // five words and five values, the two tabs and the empty line.
    assert_eq!(texts, 5 + 4 + 4 + 10 + 2 + 1);
    let mut scores = LocalScores::default();
    scores.rows[0] = Some(row(5));
    scores.rows[1] = Some(row(4));
    let listed = details(Some(scores));
    rig.show(listed);
    let (rects, _) = rig.drawn(listed);
    // Each score has its card, its rank's tile and, with two mods, their signs.
    assert_eq!(rects, 2 + 1 + 8 + 5 + 1 + 2 + 2 + 4);
}

#[test]
fn unread_scores_draw_neither_rows_nor_the_empty_line() {
    let mut rig = Rig::new();
    rig.show(details(Some(LocalScores::default())));
    let (_, with) = rig.drawn(details(Some(LocalScores::default())));
    let (_, without) = rig.drawn(details(None));
    assert_eq!(with, without + 1);
}

#[test]
fn the_panel_fits_and_keeps_clear_of_the_list_at_common_sizes() {
    for &(w, h) in &[
        (1280.0_f32, 720.0_f32),
        (1920.0, 1080.0),
        (1024.0, 768.0),
        (800.0, 600.0),
        (2560.0, 1440.0),
    ] {
        // A menu scale of `m` makes the reference height `1 / m` as tall.
        for menu_scale in [0.75, 1.0, 1.5] {
            let theme = Theme::default().with_ui_scale(menu_scale);
            let layout = SongSelectLayout::new(w, h, &theme);
            let info = layout.info;
            let tag = format!("{w}x{h} x{menu_scale}");
            assert!(info.x > 0.0, "{tag}");
            // The info card ends before the list's search box starts.
            assert!(info.x + info.width <= layout.header.x, "{tag}");
            // The info content stays above the footer bar (ADR-0175).
            assert!(info.y + info.height <= layout.footer.bar.y, "{tag}");
            // The status line shares the search line's place (ADR-0177).
            assert_eq!(layout.search, layout.header, "{tag}");
            assert!(
                layout.list.y > layout.search.y + layout.search.height,
                "{tag}"
            );
            assert!(
                layout.list.y + layout.list.height <= layout.footer.bar.y + 1e-3,
                "{tag}"
            );
            let parts = InfoLayout::new(&info, &theme, layout.scale, layout.chip_rows);
            let bottom = info.y + info.height;
            // The scores card follows the beatmap card's last bar.
            assert!(
                parts.bars[3].label.y + parts.bars[3].label.height < parts.scores_title.y,
                "{tag}"
            );
            // At the largest scale the panel is shorter than its parts; every part shown
            // still lies inside, and the statistics fit at the others.
            if menu_scale <= 1.0 {
                assert!(
                    parts.scores_title.y + parts.scores_title.height <= bottom + 0.5,
                    "{tag}"
                );
                assert!(parts.row_count >= 2, "{tag}: {}", parts.row_count);
            }
            for bar in &parts.bars {
                assert!(bar.track.width > 0.0, "{tag}");
                assert!(bar.track.x + bar.track.width <= bar.value.x, "{tag}");
            }
            for area in &parts.rows[..parts.row_count] {
                assert!(area.y + area.height <= bottom, "{tag}");
            }
        }
    }
}

#[test]
fn a_scores_date_stays_in_a_narrow_panel_on_a_second_line() {
    let mut scores = LocalScores::default();
    scores.rows[0] = Some(row(1_234_567));
    scores.extra[0] = ScoreExtra {
        pp: Some(312.0),
        local: Some((19_000, 0)),
        ..Default::default()
    };
    let listed = details(Some(scores));
    for (width, lines) in [(1.0, 1), (0.5, 2)] {
        let mut rig = Rig::new();
        rig.theme.song_info_width_mult = width;
        rig.show(listed);
        rig.drawn(listed);
        let sub = &rig.panel.scores[0].sub;
        assert_eq!(sub.layout.lines().len(), lines, "{width}");
        assert!(sub.text.ends_with("8 Jan 2022"), "{}", sub.text);
    }
}

#[test]
fn numbers_dates_and_accuracy_are_formatted() {
    let grouped = |n| {
        let mut s = String::new();
        push_grouped(&mut s, n);
        s
    };
    assert_eq!(grouped(0), "0");
    assert_eq!(grouped(999), "999");
    assert_eq!(grouped(1000), "1,000");
    assert_eq!(grouped(1_234_567), "1,234,567");
    assert_eq!(grouped(u64::MAX), "18,446,744,073,709,551,615");
    let accuracy = |a| {
        let mut s = String::new();
        push_accuracy(&mut s, a);
        s
    };
    assert_eq!(accuracy(1.0), "100.00%");
    assert_eq!(accuracy(0.99996), "99.99%");
    assert_eq!(accuracy(0.9845), "98.45%");
    assert_eq!(accuracy(0.0), "0.00%");
    assert_eq!(civil(0), (1970, 0, 1));
    assert_eq!(civil(11_016), (2000, 1, 29));
    assert_eq!(civil(-1), (1969, 11, 31));
}

#[test]
fn mods_keep_their_order_and_are_cut_to_the_capacity() {
    let mods = ScoreMods::from_acronyms(["HD", "DT", "ABC"]);
    assert_eq!(mods.iter().collect::<Vec<_>>(), ["HD", "DT", "ABC"]);
    let many = ScoreMods::from_acronyms(["A"; 20]);
    assert_eq!(many.iter().count(), MAX_SCORE_MODS);
}

#[test]
fn stats_show_one_bpm_or_the_range_and_the_most_common() {
    let mut s = String::new();
    write_length_bpm(&mut s, &labels(), &stats());
    assert_eq!(s, "Length 03:25  \u{b7}  BPM 180");
    let ranged = DetailStats {
        bpm_minimum: 150,
        bpm_maximum: 200,
        ..stats()
    };
    s.clear();
    write_length_bpm(&mut s, &labels(), &ranged);
    assert!(s.contains("BPM 150-200 (180)"), "{s}");
}

#[test]
fn durations_as_lazer_formats_them() {
    let cases = [
        (0, "00:00"),
        (59_999, "00:59"),
        (205_000, "03:25"),
        (3_600_000, "01:00:00"),
        (90_061_000, "01:01:01:01"),
    ];
    for (ms, text) in cases {
        let mut s = String::new();
        push_duration(&mut s, ms);
        assert_eq!(s, text, "{ms}");
    }
}

#[test]
fn difficulty_values_keep_two_decimals_at_most() {
    let cases = [
        (4.0, "4"),
        (9.3, "9.3"),
        (7.666_667, "7.67"),
        (8.005, "8.01"),
        (10.0, "10"),
        (0.05, "0.05"),
        (-0.5, "-0.5"),
        // The float rounds to 2.675000 at seven digits before the decimals: EZ on CS 5.35.
        (5.35f32 * 0.5, "2.68"),
        // HR on CS 4.25: 5.5249996 to 5.525000.
        (4.25f32 * 1.3, "5.53"),
        (12345.678, "12345.68"),
    ];
    for (value, text) in cases {
        let mut s = String::new();
        push_difficulty(&mut s, value);
        assert_eq!(s, text, "{value}");
    }
}

#[test]
fn the_beatmap_card_has_a_line_of_the_difficultys_colour_along_its_top() {
    let mut rig = Rig::new();
    let shown = details(Some(LocalScores::default()));
    let lines = rig.outlines(shown, 1.0);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].a > 0.0, "the selected difficulty's line is drawn");
}

#[test]
fn the_cards_stand_inside_the_window() {
    let mut rig = Rig::new();
    let mut screen = rig.screen.clone();
    screen.set_details(Some(details(Some(LocalScores::default()))));
    let snapshot = screen.snapshot();
    let layout = SongSelectLayout::new(1280.0, 768.0, &rig.theme);
    let mut lefts = Vec::new();
    rig.panel.push(
        &mut rig.type_setter,
        &layout,
        &rig.theme,
        &snapshot,
        1.0,
        0,
        &mut |r, _, look| {
            if matches!(look, Look::Panel) {
                lefts.push(r.x);
            }
        },
        &mut |_, _, _, _| {},
    );
    assert_eq!(lefts.len(), 2);
    for left in lefts {
        assert!(left >= 0.0, "{left}");
    }
}

#[test]
fn the_difficulty_lines_stay_inside_the_wedge() {
    let mut rig = Rig::new();
    rig.show(details(Some(LocalScores::default())));
    let mut screen = rig.screen.clone();
    screen.set_details(Some(details(Some(LocalScores::default()))));
    let snapshot = screen.snapshot();
    let layout = SongSelectLayout::new(1280.0, 768.0, &rig.theme);
    let inset = rig.theme.song_margin * layout.scale / 2.0;
    let mut wedges = Vec::new();
    let lines = std::cell::RefCell::new(Vec::new());
    rig.panel.push(
        &mut rig.type_setter,
        &layout,
        &rig.theme,
        &snapshot,
        1.0,
        0,
        &mut |r, _, look| {
            if matches!(look, Look::Panel) {
                wedges.push(*r);
            }
        },
        &mut |line, x, centre_y, _| {
            if !line.text.is_empty() {
                lines
                    .borrow_mut()
                    .push((x, x + line.layout.width(), centre_y));
            }
        },
    );
    // The difficulty's wedge is the first.
    let wedge = wedges[0];
    let edge = wedge.x + wedge.width;
    let inside: Vec<_> = lines
        .into_inner()
        .into_iter()
        .filter(|&(_, _, y)| y > wedge.y && y < wedge.y + wedge.height)
        .collect();
    // The name, the artist, four bars of two lines and the two statistics lines.
    assert!(inside.len() >= 12, "{}", inside.len());
    for (left, right, y) in inside {
        assert!(right <= edge - inset + 0.5, "{right} vs edge {edge} at {y}");
        assert!(left >= inset, "{left} at {y}");
    }
}

/// Another difficulty's values: the bars move to them over the theme's time (ADR-0156); the
/// first one shows at once.
#[test]
fn the_bars_move_to_new_values_and_the_first_shows_at_once() {
    let mut rig = Rig::new();
    let ms = 1_000_000;
    let push = |rig: &mut Rig, details: BeatmapDetails, now: u64| {
        let mut screen = rig.screen.clone();
        screen.set_details(Some(details));
        let snapshot = screen.snapshot();
        let layout = SongSelectLayout::new(1280.0, 768.0, &rig.theme);
        rig.panel.push(
            &mut rig.type_setter,
            &layout,
            &rig.theme,
            &snapshot,
            1.0,
            now,
            &mut |_, _, _| {},
            &mut |_, _, _, _| {},
        );
    };
    let duration = rig.theme.song_info_transition_ms as u64 * ms;
    let at = |rig: &Rig, now: u64| {
        rig.panel.motion.bars[0].at(now, duration, crate::anim::ease_out_quint)
    };
    push(&mut rig, details(None), 10 * ms);
    assert_eq!(rig.panel.motion.texts_since, 0);
    assert_eq!(at(&rig, 10 * ms), 0.4);
    let harder = BeatmapDetails {
        circle_size: 8.0,
        ..details(None)
    };
    push(&mut rig, harder, 20 * ms);
    let early = at(&rig, 21 * ms);
    assert!(early > 0.4 && early < 0.8, "{early}");
    assert_eq!(at(&rig, 20 * ms + duration), 0.8);
    // The same values again change nothing.
    push(&mut rig, harder, 30 * ms);
    assert_eq!(at(&rig, 20 * ms + duration), 0.8);
}

/// The centres of the score rows as the panel draws them (the rounded fills).
fn drawn_score_centres(
    rig: &mut Rig,
    screen: &SongSelect,
    layout: &SongSelectLayout,
) -> Vec<[f32; 2]> {
    let snapshot = screen.snapshot();
    let tile = rig.theme.song_mock.score_rank * layout.scale;
    let mut centres = Vec::new();
    // The rows start coming in at the first frame; the second is long after.
    for now_ns in [0, 10_000_000_000] {
        centres.clear();
        rig.panel.push(
            &mut rig.type_setter,
            layout,
            &rig.theme,
            &snapshot,
            1.0,
            now_ns,
            &mut |r, _, look| {
                // A row's rank tile is the square of the tile's size.
                if matches!(look, Look::Radius(_)) && (r.width - tile).abs() < 0.01 {
                    centres.push(r.centre());
                }
            },
            &mut |_, _, _, _| {},
        );
    }
    centres
}

#[test]
fn a_click_on_a_listed_score_opens_it_and_hover_follows_the_pointer() {
    use super::super::{SongSelectAction, SongSelectInput as I};
    let mut rig = Rig::new();
    let mut screen = rig.screen.clone();
    let mut scores = LocalScores::default();
    scores.rows[0] = Some(row(1_234_567));
    scores.rows[1] = Some(row(900));
    screen.set_details(Some(details(Some(scores))));
    let layout = SongSelectLayout::new(1280.0, 768.0, &rig.theme);
    rig.show(details(Some(scores)));
    let centres = drawn_score_centres(&mut rig, &screen, &layout);
    assert_eq!(centres.len(), 2);

    for (i, [x, y]) in centres.iter().copied().enumerate() {
        assert_eq!(screen.input(I::PointerMove { x, y }, &layout), None);
        assert_eq!(screen.snapshot().score_hovered, Some(i));
        assert_eq!(screen.input(I::PointerPress { x, y }, &layout), None);
        assert_eq!(
            screen.input(I::PointerRelease, &layout),
            Some(SongSelectAction::OpenScore {
                row: scores.rows[i].unwrap()
            })
        );
    }
    // Past the last listed row there is nothing to open, and nothing is hovered.
    let [x, y] = centres[1];
    let pitch = (rig.theme.song_mock.score_row + rig.theme.song_mock.score_row_gap) * layout.scale;
    screen.input(I::PointerMove { x, y: y + pitch }, &layout);
    assert_eq!(screen.snapshot().score_hovered, None);
    screen.input(I::PointerPress { x, y: y + pitch }, &layout);
    assert_eq!(screen.input(I::PointerRelease, &layout), None);
}

#[test]
fn the_hovered_score_row_takes_the_hover_fill() {
    use super::super::SongSelectInput as I;
    let mut rig = Rig::new();
    let mut screen = rig.screen.clone();
    let mut scores = LocalScores::default();
    scores.rows[0] = Some(row(1));
    scores.rows[1] = Some(row(2));
    screen.set_details(Some(details(Some(scores))));
    let layout = SongSelectLayout::new(1280.0, 768.0, &rig.theme);
    rig.show(details(Some(scores)));
    let [x, y] = drawn_score_centres(&mut rig, &screen, &layout)[1];
    screen.input(I::PointerMove { x, y }, &layout);
    let snapshot = screen.snapshot();
    let mut fills = Vec::new();
    // Long after the rows came in; the hover's fade has run by the second frame.
    rig.panel.push(
        &mut rig.type_setter,
        &layout,
        &rig.theme,
        &snapshot,
        1.0,
        19_000_000_000,
        &mut |_, _, _| {},
        &mut |_, _, _, _| {},
    );
    rig.panel.push(
        &mut rig.type_setter,
        &layout,
        &rig.theme,
        &snapshot,
        1.0,
        20_000_000_000,
        &mut |r, colour, look| {
            // The cards' fills: the hovered one is lighter.
            if matches!(look, Look::Radius(_)) && r.height > layout.scale * 30.0 {
                fills.push(colour);
            }
        },
        &mut |_, _, _, _| {},
    );
    assert_eq!(fills, [rig.theme.bg[2], rig.theme.bg[4]]);
}

#[test]
fn short_texts_narrow_the_panel_and_a_new_width_moves_there() {
    let mut rig = Rig::new();
    rig.theme.song_info_auto_width = true;
    rig.show(details(None));
    let layout = SongSelectLayout::new(1280.0, 768.0, &rig.theme);
    let snapshot = {
        let mut screen = rig.screen.clone();
        screen.set_details(Some(details(None)));
        screen.snapshot()
    };
    let right_edge = |panel: &mut InfoPanel, now_ns: u64| {
        let mut edge = 0.0_f32;
        let mut type_setter = Typesetter::new(Arc::new(FontRegistry::with_builtin()), 700);
        panel.push(
            &mut type_setter,
            &layout,
            &rig.theme,
            &snapshot,
            1.0,
            now_ns,
            &mut |r, _, look| {
                if matches!(look, Look::Panel) {
                    edge = edge.max(r.x + r.width);
                }
            },
            &mut |_, _, _, _| {},
        );
        edge
    };
    let first = right_edge(&mut rig.panel, 0);
    let full = layout.info.x + layout.info.width + rig.theme.song_margin;
    assert!(first < full, "short texts: {first} < {full}");
    // A longer name widens the panel over the transition, not at once.
    rig.panel
        .name
        .text
        .push_str(" with a much longer name that goes on and on and on and on");
    rig.type_setter
        .lay_out(&mut rig.panel.name, rig.theme.song_info_title_size);
    rig.panel.natural[0] = rig.panel.name.layout.width();
    rig.panel.cut[0] = f32::NAN;
    let start = right_edge(&mut rig.panel, 1);
    let later = right_edge(&mut rig.panel, 200_000_000);
    let end = right_edge(&mut rig.panel, 2_000_000_000);
    assert!(start - first < 1.0, "no jump: {first} -> {start}");
    assert!(start < later && later < end, "{start} < {later} < {end}");
}

/// The right edge of the widest wedge the panel draws.
fn wedge_edge(rig: &mut Rig) -> f32 {
    let layout = SongSelectLayout::new(1280.0, 768.0, &rig.theme);
    let mut screen = rig.screen.clone();
    screen.set_details(Some(details(None)));
    let snapshot = screen.snapshot();
    let mut edge = 0.0_f32;
    rig.panel.push(
        &mut rig.type_setter,
        &layout,
        &rig.theme,
        &snapshot,
        1.0,
        0,
        &mut |r, _, look| {
            if matches!(look, Look::Panel) {
                edge = edge.max(r.x + r.width);
            }
        },
        &mut |_, _, _, _| {},
    );
    edge
}

#[test]
fn the_panel_does_not_follow_its_texts_unless_asked() {
    let mut rig = Rig::new();
    assert!(!rig.theme.song_info_auto_width);
    rig.show(details(None));
    let fixed = wedge_edge(&mut rig);
    let mut auto = Rig::new();
    auto.theme.song_info_auto_width = true;
    auto.show(details(None));
    assert!(
        wedge_edge(&mut auto) < fixed - 1.0,
        "short texts narrow it only when asked"
    );
}

#[test]
fn the_default_width_is_the_mockups_and_the_multiplier_scales_it() {
    // The mockup's 560 px (the column is a little wider, 1.2 times) at the scale where its pixels are the frame's.
    let mockup = Theme::default().with_ui_scale(1.0 / crate::theme::SONG_SELECT_SCALE);
    let theme = mockup;
    let at = |theme: &Theme| SongSelectLayout::new(1920.0, 1080.0, theme).info.width;
    assert!((at(&mockup) - 560.0 * 1.2).abs() < 0.5, "{}", at(&mockup));
    let narrow = Theme {
        song_info_width_mult: 0.5,
        ..mockup
    };
    assert!((at(&narrow) - at(&theme) / 2.0).abs() < 1.0);
}

#[test]
fn the_height_multiplier_stretches_the_rows() {
    let theme = Theme::default();
    let tall = Theme {
        song_info_height_mult: 1.5,
        ..Theme::default()
    };
    let layout = SongSelectLayout::new(1280.0, 768.0, &theme);
    let taller = SongSelectLayout::new(1280.0, 768.0, &tall);
    assert!(taller.info_parts.bars[3].track.y > layout.info_parts.bars[3].track.y);
    assert!(taller.info_parts.rows[0].height > layout.info_parts.rows[0].height);
}

#[test]
fn texts_that_do_not_fit_end_with_an_ellipsis() {
    let mut rig = Rig::new();
    rig.show(details(None));
    let long = "A very long difficulty name that cannot fit the panel at all";
    rig.panel.name.text = long.into();
    let scale = SongSelectLayout::new(1280.0, 768.0, &rig.theme).scale;
    rig.type_setter.lay_out_face(
        &mut rig.panel.name,
        rig.theme
            .semibold_face(rig.theme.song_mock.info_title_font * scale * TITLE_GROW),
    );
    // The panel keeps the text whole and measures it so (the auto width follows that).
    rig.panel.natural[0] = rig.panel.name.layout.width();
    rig.panel.cut[0] = f32::NAN;
    let whole = rig.panel.natural[0];
    let mut screen = rig.screen.clone();
    screen.set_details(Some(details(None)));
    let snapshot = screen.snapshot();
    let layout = SongSelectLayout::new(1280.0, 768.0, &rig.theme);
    let room = std::cell::Cell::new(0.0_f32);
    rig.panel.push(
        &mut rig.type_setter,
        &layout,
        &rig.theme,
        &snapshot,
        1.0,
        0,
        &mut |_, _, _| {},
        &mut |line, _, _, _| {
            if line.text == long {
                room.set(line.layout.width());
            }
        },
    );
    assert_eq!(rig.panel.name.text, long);
    assert!(
        room.get() > 0.0 && room.get() < whole,
        "{} {whole}",
        room.get()
    );
    // A text that fits is laid out whole, at the width it was measured at.
    rig.panel.name.text = "Easy".into();
    let scale = SongSelectLayout::new(1280.0, 768.0, &rig.theme).scale;
    rig.type_setter.lay_out_face(
        &mut rig.panel.name,
        rig.theme
            .semibold_face(rig.theme.song_mock.info_title_font * scale * TITLE_GROW),
    );
    rig.panel.natural[0] = rig.panel.name.layout.width();
    rig.panel.cut[0] = f32::NAN;
    let short = rig.panel.natural[0];
    rig.panel.push(
        &mut rig.type_setter,
        &layout,
        &rig.theme,
        &snapshot,
        1.0,
        0,
        &mut |_, _, _| {},
        &mut |_, _, _, _| {},
    );
    assert_eq!(rig.panel.name.layout.width(), short);
}

/// Per row, when its entrance started, after the frame at `now`.
fn row_starts(rig: &mut Rig, screen: &SongSelect, now: u64) -> [u64; MAX_LOCAL_SCORES] {
    let snapshot = screen.snapshot();
    let layout = SongSelectLayout::new(1280.0, 768.0, &rig.theme);
    rig.panel.push(
        &mut rig.type_setter,
        &layout,
        &rig.theme,
        &snapshot,
        1.0,
        now,
        &mut |_, _, _| {},
        &mut |_, _, _, _| {},
    );
    rig.panel.motion.row_since
}

#[test]
fn score_rows_come_in_staggered_and_only_new_rows_animate_again() {
    let mut rig = Rig::new();
    let ms = 1_000_000u64;
    let mut scores = LocalScores::default();
    for (i, slot) in scores.rows.iter_mut().enumerate().take(3) {
        *slot = Some(row(100 - i as u64));
    }
    let mut screen = rig.screen.clone();
    screen.set_details(Some(details(Some(scores))));
    let t = &rig.theme;
    let (delay, stagger) = (
        t.song_score_enter_delay_ms as u64 * ms,
        t.song_score_enter_stagger_ms as u64 * ms,
    );
    let now = 10 * ms;
    let first = row_starts(&mut rig, &screen, now);
    for (i, start) in first.iter().enumerate().take(3) {
        assert_eq!(*start, now + delay + stagger * i as u64, "row {i}");
    }
    // The same difficulty with a refreshed list of the same length: nothing starts over.
    let mut refreshed = scores;
    refreshed.rows[0] = Some(row(5000));
    screen.set_details(Some(details(Some(refreshed))));
    assert_eq!(row_starts(&mut rig, &screen, 900 * ms), first);
    // A new row comes in alone, after the delay.
    refreshed.rows[3] = Some(row(1));
    screen.set_details(Some(details(Some(refreshed))));
    let more = row_starts(&mut rig, &screen, 2000 * ms);
    assert_eq!(more[..3], first[..3]);
    assert_eq!(more[3], 2000 * ms + delay);
    // Another difficulty starts all over.
    let mut other = screen.clone();
    let list = Arc::new(SongList {
        sets: vec![SetRow {
            key: 2,
            artist: "Artist".into(),
            title: "Title".into(),
            creator: "mapper".into(),
            artist_romanised: String::new(),
            title_romanised: String::new(),
            best_rank: [0; 2],
            difficulties: vec![DifficultyRow {
                key: 77,
                ..DifficultyRow::new(SearchSource::default())
            }],
        }],
    });
    let filter = SongFilter::for_list(&list);
    other.set_list(list, filter);
    other.set_details(Some(details(Some(scores))));
    let again = row_starts(&mut rig, &other, 3000 * ms);
    assert_eq!(again[0], 3000 * ms + delay);
}

#[test]
fn the_panel_does_not_move_sideways_when_scores_come_or_go() {
    let mut rig = Rig::new();
    let layout = SongSelectLayout::new(1280.0, 768.0, &rig.theme);
    let wedge_x = |rig: &mut Rig, details: BeatmapDetails| {
        rig.show(details);
        let mut screen = rig.screen.clone();
        screen.set_details(Some(details));
        let snapshot = screen.snapshot();
        let mut first = None;
        rig.panel.push(
            &mut rig.type_setter,
            &layout,
            &rig.theme,
            &snapshot,
            1.0,
            0,
            &mut |r, _, look| {
                if first.is_none() && matches!(look, Look::Panel) {
                    first = Some(r.x + r.width);
                }
            },
            &mut |_, _, _, _| {},
        );
        first.unwrap()
    };
    let none = wedge_x(&mut rig, details(None));
    let empty = wedge_x(&mut rig, details(Some(LocalScores::default())));
    let mut some = LocalScores::default();
    some.rows[0] = Some(row(1_000_000));
    let one = wedge_x(&mut rig, details(Some(some)));
    assert!(
        (none - empty).abs() < 1e-3 && (empty - one).abs() < 1e-3,
        "{none} {empty} {one}"
    );
}

#[test]
fn a_new_star_rating_eases_the_pills_colour() {
    let mut rig = Rig::new();
    let layout = SongSelectLayout::new(1280.0, 768.0, &rig.theme);
    let with_stars = |stars: f32| {
        let mut difficulty = DifficultyRow::new(SearchSource {
            difficulty: "Insane",
            ..SearchSource::default()
        });
        difficulty.stars = Some(stars);
        Arc::new(SongList {
            sets: vec![SetRow {
                key: 1,
                artist: "Artist".into(),
                title: "Title".into(),
                creator: "mapper".into(),
                artist_romanised: String::new(),
                title_romanised: String::new(),
                best_rank: [0; 2],
                difficulties: vec![difficulty],
            }],
        })
    };
    let pill = |rig: &mut Rig, now_ns: u64| {
        let snapshot = rig.screen.snapshot();
        let mut colour = None;
        rig.panel.push(
            &mut rig.type_setter,
            &layout,
            &rig.theme,
            &snapshot,
            1.0,
            now_ns,
            &mut |_, c, look| {
                if colour.is_none() && matches!(look, Look::Pill) {
                    colour = Some(c);
                }
            },
            &mut |_, _, _, _| {},
        );
        colour.expect("a star pill")
    };
    let list = with_stars(2.0);
    let filter = SongFilter::for_list(&list);
    rig.screen.set_list(list, filter);
    let low = pill(&mut rig, 1_000_000_000);
    let list = with_stars(7.0);
    let filter = SongFilter::for_list(&list);
    rig.screen.refresh_list(list, filter);
    let start = pill(&mut rig, 1_001_000_000);
    let end = pill(&mut rig, 3_000_000_000);
    let far = |a: Color, b: Color| (a.r - b.r).abs() + (a.g - b.g).abs() + (a.b - b.b).abs();
    assert!(far(start, low) < 0.05, "no jump at once");
    assert!(far(end, low) > 0.2, "it gets there");
    assert_eq!(end, crate::star_colour::for_stars(7.0));
}

#[test]
fn the_stars_and_values_roll_to_new_numbers_with_their_colour_and_bars() {
    let mut rig = Rig::new();
    let ms = 1_000_000;
    let layout = SongSelectLayout::new(1280.0, 768.0, &rig.theme);
    let rated = |stars: f32| {
        let mut difficulty = DifficultyRow::new(SearchSource {
            difficulty: "Insane",
            ..SearchSource::default()
        });
        difficulty.stars = Some(stars);
        Arc::new(SongList {
            sets: vec![SetRow {
                key: 1,
                artist: "Artist".into(),
                title: "Title".into(),
                creator: "mapper".into(),
                artist_romanised: String::new(),
                title_romanised: String::new(),
                best_rank: [0; 2],
                difficulties: vec![difficulty],
            }],
        })
    };
    let frame = |rig: &mut Rig, now: u64| {
        let snapshot = rig.screen.snapshot();
        rig.panel
            .refresh(&mut rig.type_setter, &rig.theme, &layout, &snapshot);
        rig.panel.push(
            &mut rig.type_setter,
            &layout,
            &rig.theme,
            &snapshot,
            1.0,
            now,
            &mut |_, _, _| {},
            &mut |_, _, _, _| {},
        );
        (
            rig.panel.stars.text.clone(),
            rig.panel.values[0].text.clone(),
        )
    };
    let list = rated(2.0);
    let filter = SongFilter::for_list(&list);
    rig.screen.set_list(list, filter);
    rig.screen.set_details(Some(details(None)));
    // The first selection shows its numbers at once.
    assert_eq!(frame(&mut rig, 1_000 * ms), ("2.00".into(), "4".into()));
    // Harder: a higher rating and CS.
    let list = rated(7.0);
    let filter = SongFilter::for_list(&list);
    rig.screen.refresh_list(list, filter);
    rig.screen.set_details(Some(BeatmapDetails {
        circle_size: 8.0,
        ..details(None)
    }));
    let (stars, cs) = frame(&mut rig, 1_001 * ms);
    assert_eq!((stars.as_str(), cs.as_str()), ("2.00", "4"));
    let (stars, cs) = frame(&mut rig, 1_001 * ms + 250 * ms);
    let (stars, cs): (f32, f32) = (stars.parse().unwrap(), cs.parse().unwrap());
    assert!(
        stars > 2.5 && stars < 7.0 && cs > 4.0 && cs < 8.0,
        "{stars} {cs}"
    );
    let end = frame(&mut rig, 1_001 * ms + 2_000 * ms);
    assert_eq!(end, ("7.00".into(), "8".into()));
}

/// The height of the scores' wedge (the second wedge drawn) at `now`.
fn board_height(rig: &mut Rig, screen: &SongSelect, now: u64) -> f32 {
    let snapshot = screen.snapshot();
    let layout = SongSelectLayout::new(1280.0, 768.0, &rig.theme);
    let mut heights = Vec::new();
    rig.panel.push(
        &mut rig.type_setter,
        &layout,
        &rig.theme,
        &snapshot,
        1.0,
        now,
        &mut |r, _, look| {
            if matches!(look, Look::Panel) {
                heights.push(r.height);
            }
        },
        &mut |_, _, _, _| {},
    );
    assert!(heights.len() >= 2, "the info wedge and the board");
    heights[1]
}

#[test]
fn the_board_eases_its_height_instead_of_jumping() {
    let mut rig = Rig::new();
    let ms = 1_000_000u64;
    let mut screen = rig.screen.clone();
    // No scores: the board holds the empty line.
    screen.set_details(Some(details(Some(LocalScores::default()))));
    let empty = board_height(&mut rig, &screen, 10 * ms);
    assert_eq!(board_height(&mut rig, &screen, 5000 * ms), empty);
    // Scores arrive: the board grows to the rows' height, over the theme's time.
    let mut scores = LocalScores::default();
    for (i, slot) in scores.rows.iter_mut().enumerate().take(3) {
        *slot = Some(row(100 - i as u64));
    }
    screen.set_details(Some(details(Some(scores))));
    let start = 6000 * ms;
    let at_start = board_height(&mut rig, &screen, start);
    assert!((at_start - empty).abs() < 0.5, "starts where it was");
    let span = rig.theme.song_board_ms as u64 * ms;
    let middle = board_height(&mut rig, &screen, start + span / 4);
    let done = board_height(&mut rig, &screen, start + span);
    assert!(done > empty + 10.0, "the rows make it taller");
    assert!(middle > empty && middle < done, "{empty} {middle} {done}");
    assert_eq!(board_height(&mut rig, &screen, start + 3 * span), done);
    // Fewer rows shrink it the same way.
    let mut one = scores;
    one.rows[1] = None;
    one.rows[2] = None;
    screen.set_details(Some(details(Some(one))));
    let shrinking = board_height(&mut rig, &screen, start + 4 * span);
    let settled = board_height(&mut rig, &screen, start + 4 * span + span / 4);
    assert!((shrinking - done).abs() < 0.5);
    assert!(settled < done && settled > shrinking - 1000.0);
}

#[test]
fn the_rank_tile_is_the_mockups_forty_square() {
    let theme = Theme::default();
    let sizes = ScoreSizes::new(&theme, 1.0);
    assert!((sizes.rank - 40.0 * crate::theme::typography::units(1.0)).abs() < 1e-4);
}

/// The texts start where lazer's wedge content does, whatever their height (the wedge's
/// edge leans, the texts stand straight), and the wedge keeps below the toolbar.
#[test]
fn the_texts_start_at_the_content_margin_and_the_wedge_clears_the_toolbar() {
    for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0)] {
        let mut rig = Rig::new();
        rig.show(details(Some(LocalScores::default())));
        let mut screen = rig.screen.clone();
        screen.set_details(Some(details(Some(LocalScores::default()))));
        let snapshot = screen.snapshot();
        let layout = SongSelectLayout::new(w, h, &rig.theme);
        let wanted = layout.info_parts.name.x;
        let starts = std::cell::RefCell::new(Vec::new());
        let tops = std::cell::RefCell::new(Vec::new());
        rig.panel.push(
            &mut rig.type_setter,
            &layout,
            &rig.theme,
            &snapshot,
            1.0,
            0,
            &mut |r, _, look| {
                if matches!(look, Look::Panel) {
                    tops.borrow_mut().push(r.y);
                }
            },
            &mut |line, x, _, _| {
                if !line.text.is_empty() {
                    starts.borrow_mut().push(x);
                }
            },
        );
        let toolbar = rig.theme.toolbar_height * layout.scale;
        let tops = tops.into_inner();
        assert!(!tops.is_empty());
        for top in tops {
            assert!(
                top >= toolbar - 0.01,
                "{w}x{h}: wedge top {top} < {toolbar}"
            );
        }
        let starts = starts.into_inner();
        assert!(!starts.is_empty());
        let at_margin = starts
            .iter()
            .filter(|&&x| (x - wanted).abs() < 0.01)
            .count();
        assert!(at_margin >= 6, "{w}x{h}: {starts:?} vs {wanted}");
        assert!(starts.iter().all(|&x| x >= wanted - 0.01));
    }
}

#[test]
fn the_score_rows_stand_in_one_column() {
    let mut rig = Rig::new();
    let layout = SongSelectLayout::new(1280.0, 768.0, &rig.theme);
    let tile = rig.theme.song_mock.score_rank * layout.scale;
    let rows_of = |rig: &mut Rig, count: usize| {
        let mut scores = LocalScores::default();
        for i in 0..count {
            scores.rows[i] = Some(row(1_000_000 - i as u64));
        }
        let details = details(Some(scores));
        rig.show(details);
        let mut screen = rig.screen.clone();
        screen.set_details(Some(details));
        let snapshot = screen.snapshot();
        let mut found = Vec::new();
        rig.panel.push(
            &mut rig.type_setter,
            &layout,
            &rig.theme,
            &snapshot,
            1.0,
            // Long after the rows came in.
            10_000_000_000,
            &mut |r: &Rect, _, look| {
                // The rank tiles of the rows.
                if matches!(look, Look::Radius(_)) && (r.width - tile).abs() < 0.01 {
                    found.push((r.x, r.x + r.width));
                }
            },
            &mut |_, _, _, _| {},
        );
        found.truncate(count);
        found
    };
    let many = rows_of(&mut rig, MAX_LOCAL_SCORES);
    assert!(many.len() >= 4, "{many:?}");
    // One left edge, never past the window's.
    assert!(
        many.iter()
            .all(|r| (r.0 - many[0].0).abs() < 0.5 && r.0 > 0.0),
        "{many:?}"
    );
    // The right ends line up: the rows stand straight.
    assert!(
        many.iter().all(|r| (r.1 - many[0].1).abs() < 0.5),
        "{many:?}"
    );
    // The first row is where it is with one score as with many.
    let one = rows_of(&mut rig, 1);
    assert!((one[0].1 - many[0].1).abs() < 0.5, "{one:?} {many:?}");
}

#[test]
fn the_panel_stacks_title_artist_the_pill_row_bars_and_chips_in_order() {
    for (w, h) in [(1280.0_f32, 720.0_f32), (1920.0, 1080.0), (800.0, 600.0)] {
        let layout = SongSelectLayout::new(w, h, &Theme::default());
        let p = layout.info_parts;
        let tag = format!("{w}x{h}");
        let below = |upper: &Rect, lower: &Rect| lower.y >= upper.y + upper.height - 0.01;
        assert!(below(&p.name, &p.artist), "{tag}");
        assert!(below(&p.artist, &p.meta), "{tag}");
        // The chips flow over two rows below the pill row, as the mockup has them; the bars
        // follow, then the scores' tabs.
        assert!(below(&p.meta, &p.stats), "{tag}");
        assert!(below(&p.stats, &p.counts), "{tag}");
        // With one row of chips the bars come right after them; with two, after the second.
        assert!(below(&p.stats, &p.bars[0].label), "{tag}");
        let two = layout.with_chip_rows(2, &Theme::default()).info_parts;
        assert!(below(&two.counts, &two.bars[0].label), "{tag}");
        assert!(two.scores_title.y > p.scores_title.y, "{tag}");
        for pair in p.bars.windows(2) {
            assert!(below(&pair[0].label, &pair[1].label), "{tag}");
        }
        assert!(below(&p.bars[3].label, &p.scores_title), "{tag}");
        assert!(below(&p.scores_title, &p.rows[0]), "{tag}");
        for part in [p.name, p.artist, p.meta] {
            let pad = Theme::default().song_mock.info_pad_x * layout.scale;
            assert!((part.x - (layout.info.x + pad)).abs() < 1e-3, "{tag}");
            assert!(
                (part.width - (layout.info.width - 2.0 * pad)).abs() < 1e-3,
                "{tag}"
            );
        }
    }
}

#[test]
fn the_chips_stay_in_the_cards_rows_and_wrap_to_the_second_in_a_narrow_panel() {
    let mut rig = Rig::new();
    rig.show(details(None));
    let mut screen = rig.screen.clone();
    screen.set_details(Some(details(None)));
    let snapshot = screen.snapshot();
    for width in [1.0_f32, 0.5] {
        rig.theme.song_info_width_mult = width;
        let layout = SongSelectLayout::new(1280.0, 768.0, &rig.theme);
        let stats = screen.detail_stats();
        let rows = chip_rows(
            &mut rig.type_setter,
            &rig.theme.song_select(),
            &labels(),
            &layout,
            stats.as_ref(),
        );
        let layout = layout.with_chip_rows(rows, &rig.theme);
        let parts = layout.info_parts;
        let chip_radius = rig.theme.song_mock.info_chip_radius;
        let chips = std::cell::RefCell::new(Vec::new());
        rig.panel.push(
            &mut rig.type_setter,
            &layout,
            &rig.theme,
            &snapshot,
            1.0,
            0,
            &mut |r, _, look| {
                // The chips stand above the bars (the tab's pill has the same radius).
                if matches!(look, Look::Radius(v) if v == chip_radius)
                    && r.y < parts.bars[0].label.y
                {
                    chips.borrow_mut().push(*r);
                }
            },
            &mut |_, _, _, _| {},
        );
        let chips = chips.into_inner();
        assert_eq!(chips.len(), 5, "{width}");
        for chip in &chips {
            let in_row = |row: &Rect| chip.y >= row.y && chip.y + chip.height <= row.y + row.height;
            assert!(
                in_row(&parts.stats) || in_row(&parts.counts),
                "{width}: {chip:?}"
            );
        }
        let second = chips.iter().filter(|c| c.y >= parts.counts.y).count();
        if width < 1.0 {
            assert!(second > 0, "a narrow panel wraps the chips");
        }
    }
}

#[test]
fn the_card_and_the_update_thread_count_the_chip_rows_alike() {
    let mut rig = Rig::new();
    let mut screen = rig.screen.clone();
    screen.set_details(Some(details(None)));
    let snapshot = screen.snapshot();
    for width in [1.0_f32, 0.7, 0.5] {
        rig.theme.song_info_width_mult = width;
        let layout = SongSelectLayout::new(1920.0, 1080.0, &rig.theme);
        let measured = chip_rows(
            &mut rig.type_setter,
            &rig.theme.song_select(),
            &labels(),
            &layout,
            screen.detail_stats().as_ref(),
        );
        // The card lays its chips out for the snapshot, then counts them.
        rig.panel
            .refresh(&mut rig.type_setter, &rig.theme, &layout, &snapshot);
        assert_eq!(
            rig.panel.chip_rows(&rig.theme, &layout),
            measured,
            "{width}"
        );
    }
    // Without statistics there are no chips: one row, nothing reserved.
    let layout = SongSelectLayout::new(1920.0, 1080.0, &rig.theme);
    assert_eq!(
        chip_rows(&mut rig.type_setter, &rig.theme, &labels(), &layout, None),
        1
    );
}

#[test]
fn a_long_difficulty_name_gives_way_to_the_mapper_on_its_row() {
    let mut rig = Rig::new();
    let long = "A very long difficulty name that cannot possibly fit beside the mapper".to_owned();
    let list = Arc::new(SongList {
        sets: vec![SetRow {
            key: 1,
            artist: "Artist".into(),
            title: "Title".into(),
            creator: "Some Mapper".into(),
            artist_romanised: String::new(),
            title_romanised: String::new(),
            best_rank: [0; 2],
            difficulties: vec![DifficultyRow::new(SearchSource {
                difficulty: &long,
                ..SearchSource::default()
            })],
        }],
    });
    let filter = SongFilter::for_list(&list);
    rig.screen = SongSelect::new();
    rig.screen.set_list(list, filter);
    rig.show(details(Some(LocalScores::default())));
    let snapshot = rig.screen.snapshot();
    let layout = SongSelectLayout::new(1280.0, 768.0, &rig.theme);
    let lines = std::cell::RefCell::new(Vec::new());
    rig.panel.push(
        &mut rig.type_setter,
        &layout,
        &rig.theme,
        &snapshot,
        1.0,
        0,
        &mut |_, _, _| {},
        &mut |line, x, y, _| {
            lines
                .borrow_mut()
                .push((line.text.clone(), x, x + line.layout.width(), y));
        },
    );
    let lines = lines.into_inner();
    let find = |text: &str| {
        lines
            .iter()
            .find(|l| l.0.starts_with(text))
            .unwrap_or_else(|| panic!("{text:?} in {lines:?}"))
            .clone()
    };
    let diff = find("A ");
    let by = lines
        .iter()
        .find(|l| l.0 == rig.panel.mapped_by.text)
        .unwrap()
        .clone();
    // On one row, the name ends before "mapped by" starts.
    assert!((diff.3 - by.3).abs() < 1.0);
    assert!(diff.2 <= by.1, "{} vs {}", diff.2, by.1);
    // The text was laid out cut: narrower than the whole name.
    assert!(
        diff.2 - diff.1 < rig.panel.diff_natural,
        "the name was cut to its room"
    );
}

#[test]
fn a_score_rows_sub_line_never_runs_over_its_points() {
    for (ui, ru) in [
        (0.8, false),
        (1.0, false),
        (1.2, false),
        (0.8, true),
        (1.0, true),
        (1.2, true),
    ] {
        let theme = Theme::default().with_ui_scale(ui);
        let mut labels = labels();
        if ru {
            labels.accuracy = "ТОЧНОСТЬ".into();
            labels.combo = "МАКС. КОМБО".into();
        }
        let layout = SongSelectLayout::new(1280.0, 720.0, &theme);
        let mut type_setter = Typesetter::new(Arc::new(FontRegistry::with_builtin()), 700);
        let mut panel = InfoPanel::new(&labels);
        panel.lay_out(&mut type_setter, &theme, layout.scale);
        let mut screen = SongSelect::new();
        let list = Arc::new(SongList {
            sets: vec![SetRow {
                key: 1,
                artist: "Artist".into(),
                title: "Title".into(),
                creator: "mapper".into(),
                artist_romanised: String::new(),
                title_romanised: String::new(),
                best_rank: [0; 2],
                difficulties: vec![DifficultyRow::new(SearchSource::default())],
            }],
        });
        let filter = SongFilter::for_list(&list);
        screen.set_list(list, filter);
        let mut scores = LocalScores::default();
        for (i, slot) in scores.rows.iter_mut().enumerate().take(3) {
            *slot = Some(row(1_234_567 * (i as u64 + 1)));
        }
        screen.set_details(Some(details(Some(scores))));
        let snapshot = screen.snapshot();
        panel.refresh(&mut type_setter, &theme, &layout, &snapshot);
        let lines = std::cell::RefCell::new(Vec::new());
        panel.push(
            &mut type_setter,
            &layout,
            &theme,
            &snapshot,
            1.0,
            0,
            &mut |_, _, _| {},
            &mut |line, x, y, _| {
                lines
                    .borrow_mut()
                    .push((line.text.clone(), x, x + line.layout.width(), y));
            },
        );
        let lines = lines.into_inner();
        let dates: Vec<_> = lines.iter().filter(|l| l.0 == "2026-11-14").collect();
        let points: Vec<_> = lines
            .iter()
            .filter(|l| l.0.contains(',') && l.0.chars().all(|c| c.is_ascii_digit() || c == ','))
            .collect();
        assert!(!points.is_empty(), "ui {ui} ru {ru}");
        let pitch = layout.info_parts.rows[1].y - layout.info_parts.rows[0].y;
        for d in &dates {
            for p in &points {
                if (d.3 - p.3).abs() < pitch / 2.0 {
                    assert!(
                        d.2 <= p.1 || p.2 <= d.1,
                        "ui {ui} ru {ru}: {d:?} over {p:?}"
                    );
                }
            }
        }
    }
}

/// The chips' numbers count from the last selection's to the new one's, and stay while its
/// statistics are still being read.
#[test]
fn the_chips_count_to_the_next_selection() {
    const MS: u64 = 1_000_000;
    let mut rig = Rig::new();
    let layout = SongSelectLayout::new(1280.0, 768.0, &rig.theme);
    let first = details(None);
    let mut second = first;
    let stats = second.stats.as_mut().unwrap();
    (stats.bpm_minimum, stats.bpm_maximum, stats.circles) = (100, 100, 12);
    let mut reading = first;
    reading.stats = None;
    let mut at = |details: BeatmapDetails, now_ns: u64| -> Vec<String> {
        rig.show(details);
        rig.panel.push(
            &mut rig.type_setter,
            &layout,
            &rig.theme,
            &rig.screen.snapshot(),
            1.0,
            now_ns,
            &mut |_, _, _| {},
            &mut |_, _, _, _| {},
        );
        let rolled = &rig.panel.chip_rolled;
        rolled.iter().map(|l| l.text.clone()).collect()
    };
    assert_eq!(at(first, 0)[1..3], ["180", "512"]);
    // Read in a moment: the old ones stay, then move.
    assert_eq!(at(reading, 1_000 * MS)[1..3], ["180", "512"]);
    at(second, 1_100 * MS);
    let half = at(second, 1_140 * MS);
    let circles: u32 = half[2].parse().unwrap();
    assert!(circles > 12 && circles < 512, "{half:?}");
    assert_eq!(at(second, 3_000 * MS)[1..3], ["100", "12"]);
    // Never read, they go.
    at(reading, 4_000 * MS);
    at(reading, 4_500 * MS);
    assert!(at(reading, 9_000 * MS).iter().all(String::is_empty));
}

/// Another difficulty of the same set fades in its own texts only: the set's title, artist
/// and mapper stay as they are drawn; another set's fade in.
#[test]
fn another_difficulty_of_the_set_keeps_the_sets_texts() {
    let mut rig = Rig::new();
    let difficulty = |name: &str, key: u64| DifficultyRow {
        key,
        ..DifficultyRow::new(SearchSource {
            difficulty: name,
            ..SearchSource::default()
        })
    };
    let set = |key: u64, title: &str| SetRow {
        key,
        artist: "Artist".into(),
        title: title.into(),
        creator: "mapper".into(),
        artist_romanised: String::new(),
        title_romanised: String::new(),
        best_rank: [0; 2],
        difficulties: vec![
            difficulty("Hard", key * 10),
            difficulty("Insane", key * 10 + 1),
        ],
    };
    let list = Arc::new(SongList {
        sets: vec![set(1, "Title"), set(2, "Other")],
    });
    let filter = SongFilter::for_list(&list);
    rig.screen.set_list(list, filter);
    let ms = 1_000_000;
    // Long after the start of the clock: a first selection shows at once.
    let start = 60_000 * ms;
    // The alpha each text is drawn with at `now`, after selecting `selection`.
    let drawn = |rig: &mut Rig, selection: (usize, usize), now: u64| {
        rig.screen.select(selection);
        rig.screen.set_details(Some(details(None)));
        let snapshot = rig.screen.snapshot();
        let layout = SongSelectLayout::new(1280.0, 768.0, &rig.theme);
        rig.panel
            .refresh(&mut rig.type_setter, &rig.theme, &layout, &snapshot);
        let mut alphas = Vec::new();
        rig.panel.push(
            &mut rig.type_setter,
            &layout,
            &rig.theme,
            &snapshot,
            1.0,
            now,
            &mut |_, _, _| {},
            &mut |line, _, _, colour| alphas.push((line.text.clone(), colour.a)),
        );
        alphas
    };
    let alpha = |alphas: &[(String, f32)], text: &str| {
        alphas
            .iter()
            .find(|(t, _)| t == text)
            .map(|&(_, a)| a)
            .unwrap_or_else(|| panic!("{text} not drawn: {alphas:?}"))
    };
    let first = drawn(&mut rig, (0, 0), start + 10 * ms);
    assert_eq!(alpha(&first, "Title"), 1.0, "the first shows at once");
    let width = rig.panel.name.layout.width();
    // A frame after another difficulty of the set: its name fades in, the set's do not.
    let same_set = drawn(&mut rig, (0, 1), start + 20 * ms);
    let later = drawn(&mut rig, (0, 1), start + 21 * ms);
    for text in ["Title", "Artist", "mapper", "mapped by"] {
        assert_eq!(alpha(&same_set, text), alpha(&first, text), "{text}");
        assert_eq!(alpha(&later, text), alpha(&first, text), "{text}");
    }
    let diff = alpha(&later, "Insane");
    assert!(
        diff < alpha(&first, "Hard"),
        "the difficulty's name fades in: {diff}"
    );
    assert_eq!(
        rig.panel.name.layout.width(),
        width,
        "the title is not laid out anew"
    );
    // Another set: its title fades in too.
    let _ = drawn(&mut rig, (1, 0), start + 30 * ms);
    let other = drawn(&mut rig, (1, 0), start + 31 * ms);
    let title = alpha(&other, "Other");
    assert!(
        title < alpha(&first, "Title"),
        "another set's title fades in: {title}"
    );
}
