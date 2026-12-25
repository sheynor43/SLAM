use std::sync::Arc;

use slam_text::FontRegistry;

use super::super::*;
use super::*;

const MS: u64 = 1_000_000;

fn row(mods: &[&str]) -> ScoreRow {
    ScoreRow {
        total_score: 862_358,
        accuracy: 0.8903,
        max_combo: 105,
        rank: *b"B\0",
        mods: ScoreMods::from_acronyms(mods.iter().copied()),
        date_ms: 1_794_681_000_000,
        hits: [241, 38, 4, 6, 0, 0, 0, 0, 0],
        ..Default::default()
    }
}

fn details(rows: &[ScoreRow], replay: bool) -> BeatmapDetails {
    let mut scores = LocalScores::default();
    for (i, row) in rows.iter().enumerate() {
        scores.rows[i] = Some(*row);
        scores.extra[i] = ScoreExtra {
            replay,
            rate: Some(1.5),
            ..Default::default()
        };
    }
    BeatmapDetails {
        circle_size: 4.0,
        approach_rate: 9.0,
        overall_difficulty: 8.0,
        drain_rate: 5.0,
        stats: None,
        scores: Some(scores),
    }
}

/// A screen listing `rows`, with its layout and the centre of the first score.
fn screen(rows: &[ScoreRow], replay: bool) -> (SongSelect, SongSelectLayout, [f32; 2]) {
    let columns: ModColumns = [
        &["EZ", "NF"],
        &["HD", "HR", "DT"],
        &[],
        &[],
        &[],
        &[],
        &[],
        &[],
        &[],
        &[],
    ];
    let mut screen = SongSelect::new();
    *screen.mods_mut() = ModSelect::new(columns);
    screen.set_status(SongSelectStatus::Ready);
    screen.set_details(Some(details(rows, replay)));
    let layout = SongSelectLayout::new(1920.0, 1080.0, &Theme::default());
    let at = layout.info_parts.rows[0].centre();
    (screen, layout, at)
}

#[test]
fn an_open_list_keeps_the_scores_menu_shut() {
    let (mut s, l, [x, y]) = screen(&[row(&["HD"])], true);
    let [sx, sy] = l.filters.sort.centre();
    s.input(SongSelectInput::PointerPress { x: sx, y: sy }, &l);
    assert!(s.filters.is_open());
    s.input(SongSelectInput::SecondaryPress { x, y }, &l);
    assert!(s.score_menu().is_none());
}

#[test]
fn a_right_click_opens_the_menu_and_use_mods_takes_the_scores_mods() {
    let score = row(&["HD", "DT"]);
    let (mut s, l, [x, y]) = screen(&[score], true);
    assert_eq!(s.input(SongSelectInput::SecondaryPress { x, y }, &l), None);
    let menu = *s.score_menu().expect("open");
    assert!(menu.can_use_mods);
    assert_eq!(
        menu.items().collect::<Vec<_>>(),
        [ScoreItem::UseMods, ScoreItem::ShowFile]
    );
    assert_eq!(s.snapshot().score_hovered, Some(0));
    let [ix, iy] = menu
        .item_rect(ScoreItem::UseMods, &l, &Theme::default())
        .centre();
    assert_eq!(
        s.input(SongSelectInput::PointerPress { x: ix, y: iy }, &l),
        Some(SongSelectAction::UseScoreMods {
            mods: score.mods,
            rate: Some(1.5),
        })
    );
    assert!(s.score_menu().is_none());
    // The release that follows opens no results.
    assert_eq!(s.input(SongSelectInput::PointerRelease, &l), None);
}

#[test]
fn escape_and_a_press_elsewhere_close_the_menu_and_no_replay_means_no_file_item() {
    let (mut s, l, [x, y]) = screen(&[row(&[])], false);
    s.input(SongSelectInput::SecondaryPress { x, y }, &l);
    assert_eq!(s.score_menu().expect("open").items().count(), 1);
    assert_eq!(s.input(SongSelectInput::Back, &l), None);
    assert!(s.score_menu().is_none());
    s.input(SongSelectInput::SecondaryPress { x, y }, &l);
    assert_eq!(
        s.input(SongSelectInput::PointerPress { x: 1800.0, y: 20.0 }, &l),
        None
    );
    assert!(s.score_menu().is_none());
    // Another list of scores closes it too.
    s.input(SongSelectInput::SecondaryPress { x, y }, &l);
    s.set_details(Some(details(&[row(&["HD"])], false)));
    assert!(s.score_menu().is_none());
}

#[test]
fn a_mod_the_panel_does_not_offer_disables_use_mods() {
    let (mut s, l, [x, y]) = screen(&[row(&["FL"])], false);
    s.input(SongSelectInput::SecondaryPress { x, y }, &l);
    let menu = *s.score_menu().expect("open");
    assert!(!menu.can_use_mods);
    let [ix, iy] = menu
        .item_rect(ScoreItem::UseMods, &l, &Theme::default())
        .centre();
    assert_eq!(
        s.input(SongSelectInput::PointerPress { x: ix, y: iy }, &l),
        None
    );
    assert!(s.score_menu().is_some());
}

#[test]
fn the_menu_key_asks_for_the_score_under_the_pointer_and_the_arrows_pick() {
    let score = row(&["HR"]);
    let (mut s, l, [x, y]) = screen(&[score], true);
    assert_eq!(s.input(SongSelectInput::ScoreMenu, &l), None);
    assert!(s.score_menu().is_none(), "no score under the pointer");
    s.input(SongSelectInput::PointerMove { x, y }, &l);
    s.input(SongSelectInput::ScoreMenu, &l);
    assert_eq!(s.score_menu().expect("open").item, Some(ScoreItem::UseMods));
    s.input(SongSelectInput::Down, &l);
    assert_eq!(
        s.input(SongSelectInput::Activate, &l),
        Some(SongSelectAction::ShowScoreReplay { row: score })
    );
}

#[test]
fn the_card_comes_after_a_rest_moves_to_the_next_score_and_leaves_out_missing_values() {
    let theme = Theme::default().song_select();
    let (s, l, _) = screen(&[row(&["DT"]), row(&[])], false);
    let scores = s.snapshot().details.and_then(|d| d.scores).expect("listed");
    let mut overlay = ScoreOverlay::new(&DetailLabels {
        months_long: std::array::from_fn(|i| format!("Month {}", i + 1)),
        speed: "speed".to_owned(),
        ..DetailLabels::default()
    });
    let mut ts = Typesetter::new(Arc::new(FontRegistry::with_builtin()), theme.font_weight);
    let mut at = |overlay: &mut ScoreOverlay, hovered, ms: u64| {
        overlay.update(&mut ts, &theme, &l, hovered, None, Some(&scores), ms * MS)
    };
    assert!(!at(&mut overlay, Some(0), 1_000));
    assert!(!at(&mut overlay, Some(0), 1_150), "not yet rested");
    at(&mut overlay, Some(0), 1_200);
    assert!(at(&mut overlay, Some(0), 2_000));
    assert_eq!(overlay.values[ACCURACY].text, "89.03%");
    assert_eq!(overlay.values[JUDGEMENTS].text, "241");
    assert_eq!(overlay.values[JUDGEMENTS + 3].text, "6");
    // The record has no unstable rate and no performance.
    assert_eq!(overlay.values[UNSTABLE_RATE].text, "");
    assert_eq!(overlay.pp.text, "");
    assert_eq!(overlay.speed.text, "speed 1.50\u{d7}");
    assert_eq!(overlay.mods.words(), "DT");
    assert!(
        overlay.date.text.contains("Month 11 2026"),
        "{}",
        overlay.date.text
    );
    // The next score: the card stays and takes it over.
    assert!(at(&mut overlay, Some(1), 2_001));
    assert_eq!(overlay.mods.words(), "");
    assert_eq!(overlay.levels(2_001 * MS, &theme).0, 1.0);
    at(&mut overlay, None, 2_002);
    assert!(!at(&mut overlay, None, 4_000));
}
