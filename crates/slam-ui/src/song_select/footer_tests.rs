//! The footer bar of the song select and what stands above it (ADR-0175, ADR-0177).

use super::SongSelectInput as I;
use super::*;

const MOD_COLUMNS: ModColumns = [
    &["EZ", "HT"],
    &["HR", "DT"],
    &["RX"],
    &[],
    &[],
    &[],
    &[],
    &[],
    &[],
    &[],
];

fn layout() -> SongSelectLayout {
    SongSelectLayout::new(1280.0, 720.0, &Theme::default()).with_mod_columns(&MOD_COLUMNS)
}

fn screen() -> SongSelect {
    let mut s = SongSelect::new();
    let list = Arc::new(SongList {
        sets: vec![SetRow {
            key: 1,
            artist: "artist".to_owned(),
            title: "title".to_owned(),
            creator: "mapper".to_owned(),
            artist_romanised: String::new(),
            title_romanised: String::new(),
            best_rank: [0; 2],
            difficulties: vec![DifficultyRow::new(SearchSource::default())],
        }],
    });
    let filter = SongFilter::for_list(&list);
    s.set_list(list, filter);
    *s.mods_mut() = ModSelect::new(MOD_COLUMNS);
    s
}

fn centre_of(s: &SongSelect, button: FooterButton) -> (f32, f32) {
    let [x, y] = s
        .footer_buttons(&layout())
        .rect(button)
        .unwrap_or_else(|| panic!("{button:?} is not shown"))
        .centre();
    (x, y)
}

/// Clicks `button` with the primary button.
fn click(s: &mut SongSelect, button: FooterButton) -> Option<SongSelectAction> {
    let (x, y) = centre_of(s, button);
    let l = layout();
    s.input(I::PointerMove { x, y }, &l);
    assert_eq!(s.input(I::PointerPress { x, y }, &l), None);
    s.input(I::PointerRelease, &l)
}

fn select_a_mod(s: &mut SongSelect) {
    s.mods_mut().set_active(0, 0, true);
}

#[test]
fn back_and_mods_are_always_there_and_the_rest_waits_for_mods() {
    let mut s = screen();
    assert_eq!(s.footer_state(), FooterState::default());
    let buttons = s.footer_buttons(&layout());
    assert!(buttons.pin.is_none() && buttons.reset.is_none());
    assert_eq!(buttons.preset_count, 0);
    // The presets, the pin and the reset are in the mod select panel now (ADR-0242).
    select_a_mod(&mut s);
    assert_eq!(s.footer_state(), FooterState::default());
}

#[test]
fn back_leaves_and_mods_toggles_the_panel() {
    let mut s = screen();
    assert_eq!(
        click(&mut s, FooterButton::Back),
        Some(SongSelectAction::Back)
    );
    assert_eq!(click(&mut s, FooterButton::Mods), None);
    assert!(s.snapshot().mods.open);
    // With the panel open its own bottom row stands over the footer (ADR-0242): Esc
    // closes it.
    assert_eq!(s.input(I::Back, &layout()), None);
    assert!(!s.snapshot().mods.open);
}

#[test]
fn the_panel_covers_the_footer_while_open() {
    let mut s = screen();
    click(&mut s, FooterButton::Mods);
    assert!(s.snapshot().mods.open);
    // The panel's own bottom row stands where the footer is (ADR-0242): a click there is the
    // panel's, not the footer's.
    assert_eq!(click(&mut s, FooterButton::Options), None);
    assert!(s.snapshot().mods.open);
}

#[test]
fn a_press_released_elsewhere_does_nothing() {
    let mut s = screen();
    let l = layout();
    let (x, y) = centre_of(&s, FooterButton::Back);
    s.input(I::PointerPress { x, y }, &l);
    s.input(I::PointerMove { x: x + 600.0, y }, &l);
    assert_eq!(s.input(I::PointerRelease, &l), None);
    assert_eq!(s.snapshot().footer_pressed, None);
}

#[test]
fn hover_follows_the_pointer() {
    let mut s = screen();
    let l = layout();
    let (x, y) = centre_of(&s, FooterButton::Mods);
    s.input(I::PointerMove { x, y }, &l);
    assert_eq!(s.snapshot().footer_hover, Some(FooterButton::Mods));
    s.input(I::PointerMove { x: 640.0, y: 300.0 }, &l);
    assert_eq!(s.snapshot().footer_hover, None);
}

#[test]
fn only_back_works_while_a_difficulty_loads() {
    let mut s = screen();
    select_a_mod(&mut s);
    s.set_status(SongSelectStatus::Loading);
    assert_eq!(click(&mut s, FooterButton::Mods), None);
    assert!(!s.snapshot().mods.open);
    assert_eq!(
        click(&mut s, FooterButton::Back),
        Some(SongSelectAction::Back)
    );
}

#[test]
fn a_press_on_the_bar_does_not_reach_the_list() {
    let mut s = screen();
    let l = layout();
    // Between the buttons, on the bar, under where list rows run (left of the corner logo).
    let x = l.logo_centre[0] - l.logo_size;
    let y = l.footer.bar.y + 3.0;
    assert_eq!(s.input(I::PointerPress { x, y }, &l), None);
    assert_eq!(s.input(I::PointerRelease, &l), None);
}

#[test]
fn the_content_stands_above_the_footer_at_common_sizes() {
    for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0)] {
        for ui_scale in [0.85, 1.0] {
            let theme = Theme::default().with_ui_scale(ui_scale);
            let l = SongSelectLayout::new(w, h, &theme).with_mod_columns(&MOD_COLUMNS);
            let at = format!("{w}x{h} x{ui_scale}");
            let bar = l.footer.bar;
            assert_eq!(bar.y + bar.height, h, "{at}");
            assert!(l.list.y + l.list.height <= bar.y, "{at}");
            assert!(l.info.y + l.info.height <= bar.y, "{at}");
            assert!(l.hint.y + l.hint.height <= bar.y, "{at}");
            // The search line is right under the toolbar, as lazer's filter control.
            let toolbar = theme.toolbar_height * l.scale;
            assert!(l.search.y >= toolbar, "{at}");
            assert!(l.search.y - toolbar <= 8.0 * l.scale, "{at}");
            // The mod select: below the toolbar, its columns above its bottom row, which
            // stays in the window.
            let m = &l.mods;
            assert!(m.title.y >= toolbar, "{at}");
            assert!(m.deselect.y + m.deselect.height <= h, "{at}");
            let room = m.column_room(0);
            assert!(room.y + room.height <= m.deselect.y, "{at}");
        }
    }
}

/// A screen with `count` one-difficulty sets.
fn screen_of(count: u64) -> SongSelect {
    let mut s = SongSelect::new();
    let list = Arc::new(SongList {
        sets: (0..count)
            .map(|key| SetRow {
                key,
                artist: format!("artist {key}"),
                title: format!("title {key}"),
                creator: "mapper".to_owned(),
                artist_romanised: String::new(),
                title_romanised: String::new(),
                best_rank: [0; 2],
                difficulties: vec![DifficultyRow::new(SearchSource::default())],
            })
            .collect(),
    });
    let filter = SongFilter::for_list(&list);
    s.set_list(list, filter);
    s
}

#[test]
fn random_and_options_follow_mods_in_order_inside_the_bar() {
    let s = screen();
    let b = s.footer_buttons(&layout());
    let gap = b.mods.x - (b.back.x + b.back.width);
    // Back, Mods, Random, Options (ADR-0210), a gap apart and in the bar.
    assert!(gap > 0.0);
    assert!((b.random.x - (b.mods.x + b.mods.width) - gap).abs() < 1e-3);
    assert!((b.options.x - (b.random.x + b.random.width) - gap).abs() < 1e-3);
    let bar = layout().footer.bar;
    for area in [b.back, b.mods, b.random, b.options] {
        assert!(area.y >= bar.y && area.y + area.height <= bar.y + bar.height);
    }
    // Back is narrower than the other buttons, which are alike.
    assert!(b.back.width < b.random.width);
    assert_eq!(b.random.width, b.options.width);
    for (button, area) in [
        (FooterButton::Back, b.back),
        (FooterButton::Mods, b.mods),
        (FooterButton::Random, b.random),
        (FooterButton::Options, b.options),
    ] {
        let [x, y] = area.centre();
        assert_eq!(b.at(x, y), Some(button));
        assert_eq!(b.rect(button), Some(area));
    }
}

#[test]
fn the_random_button_selects_another_set_and_asks_for_nothing() {
    let mut s = screen_of(12);
    let l = layout();
    assert_eq!(s.selected(), Some((0, 0)));
    let mut seen = std::collections::HashSet::new();
    for _ in 0..20 {
        let before = s.selected().map(|(set, _)| set);
        assert_eq!(click(&mut s, FooterButton::Random), None);
        let after = s.selected().map(|(set, _)| set);
        assert_ne!(before, after, "another set each time");
        assert_eq!(s.selected().map(|(_, d)| d), Some(0));
        seen.insert(after);
    }
    assert!(seen.len() > 3, "{seen:?}");
    // The key does the same.
    let before = s.selected();
    assert_eq!(s.input(I::Random, &l), None);
    assert_ne!(s.selected(), before);
}

#[test]
fn random_keeps_the_only_set_and_an_empty_list() {
    let l = layout();
    let mut one = screen_of(1);
    assert_eq!(one.input(I::Random, &l), None);
    assert_eq!(one.selected(), Some((0, 0)));
    let mut none = screen_of(0);
    assert_eq!(none.input(I::Random, &l), None);
    assert_eq!(none.selected(), None);
}

#[test]
fn the_options_button_and_f3_ask_for_the_options() {
    let mut s = screen();
    assert_eq!(
        click(&mut s, FooterButton::Options),
        Some(SongSelectAction::Options)
    );
    assert!(!s.mods().is_open());
    let l = layout();
    assert_eq!(
        s.input(SongSelectInput::Options, &l),
        Some(SongSelectAction::Options)
    );
}

#[test]
fn the_buttons_have_room_for_their_words_and_keys_in_every_language() {
    use crate::menu::view::{Line, Typesetter};
    let theme = Theme::default().song_select();
    let layout = FooterLayout::new(1920.0, 1080.0, &theme);
    let scale = theme.scale(1080.0);
    let state = FooterState {
        pin: true,
        reset: true,
        ..FooterState::default()
    };
    let buttons = layout.buttons(state);
    let registry = Arc::new(slam_text::FontRegistry::with_builtin());
    let mut ts = Typesetter::new(registry, theme.font_weight);
    let mut width = |text: &str| {
        let mut line = Line::new(text);
        ts.lay_out(&mut line, theme.song_detail_size * scale);
        line.layout.width()
    };
    // The key's chip, its gap and the least room at both sides.
    let key = width("F3") + 10.0 * scale + 8.0 * scale;
    let localizer = crate::i18n::Localizer::builtin().unwrap();
    for (name, area, hint) in [
        ("random", buttons.random, key),
        ("options", buttons.options, key),
        ("reset", buttons.reset.unwrap(), 0.0),
    ] {
        for word in localizer.format_every_language(&format!("song-select-footer-{name}")) {
            let wanted = width(&word) + hint + 2.0 * 8.0 * scale;
            assert!(wanted <= area.width, "{word}: {wanted} in {}", area.width);
        }
    }
}
