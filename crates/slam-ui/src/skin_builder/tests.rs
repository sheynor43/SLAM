use super::*;
use crate::i18n::Localizer;

const T0: u64 = 1_000;

fn layout() -> BuilderLayout {
    BuilderLayout::new(1280.0, 720.0, &Theme::default())
}

fn names(list: &[&str]) -> Arc<[String]> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

fn builder() -> SkinBuilder {
    let mut b = SkinBuilder::new();
    b.set_skins(names(&["S1", "S2"]));
    b.set_profiles(names(&["A", "B"]), Some(0));
    b
}

fn key(b: &mut SkinBuilder, input: SettingsInput) -> Option<BuilderEvent> {
    b.input(input, &layout(), T0)
}

fn centre(r: Rect) -> (f32, f32) {
    let c = r.centre();
    (c[0], c[1])
}

fn click(b: &mut SkinBuilder, r: Rect, now: u64) -> Option<BuilderEvent> {
    let (x, y) = centre(r);
    b.input(SettingsInput::PointerMove { x, y }, &layout(), now);
    b.input(SettingsInput::PointerPress { x, y }, &layout(), now)
}

fn first_element(category: usize) -> &'static str {
    element_of(category, 0).unwrap().1.id
}

#[test]
fn shown_is_polled_once_on_the_first_frame() {
    let mut b = builder();
    assert_eq!(
        b.poll(T0),
        Some(BuilderEvent::ElementShown(first_element(0)))
    );
    assert_eq!(b.poll(T0), None);
}

#[test]
fn columns_switch_with_clamping_and_tab_wraps() {
    let mut b = builder();
    assert_eq!(b.column(), Column::Category);
    key(&mut b, SettingsInput::Left);
    assert_eq!(b.column(), Column::Category);
    key(&mut b, SettingsInput::Right);
    key(&mut b, SettingsInput::Right);
    key(&mut b, SettingsInput::Right);
    assert_eq!(b.column(), Column::Source);
    key(&mut b, SettingsInput::NextSection);
    assert_eq!(b.column(), Column::Category);
    key(&mut b, SettingsInput::PrevSection);
    assert_eq!(b.column(), Column::Source);
}

#[test]
fn category_moves_wrap_and_show_the_first_element() {
    let mut b = builder();
    assert_eq!(
        key(&mut b, SettingsInput::Up),
        Some(BuilderEvent::ElementShown(first_element(10)))
    );
    assert_eq!(b.category(), 10);
    assert_eq!(
        key(&mut b, SettingsInput::Down),
        Some(BuilderEvent::ElementShown(first_element(0)))
    );
}

#[test]
fn element_moves_show_the_element() {
    let mut b = builder();
    key(&mut b, SettingsInput::Right);
    let second = element_of(0, 1).unwrap().1.id;
    assert_eq!(
        key(&mut b, SettingsInput::Down),
        Some(BuilderEvent::ElementShown(second))
    );
    assert_eq!(b.element_index(), 1);
}

fn to_sources(b: &mut SkinBuilder) {
    key(b, SettingsInput::Right);
    key(b, SettingsInput::Right);
}

#[test]
fn moving_in_sources_gives_candidates_and_picking_sets_the_source() {
    let mut b = builder();
    to_sources(&mut b);
    assert_eq!(
        key(&mut b, SettingsInput::Down),
        Some(BuilderEvent::Candidate(Some(SourceChoice::Default)))
    );
    assert_eq!(
        key(&mut b, SettingsInput::Down),
        Some(BuilderEvent::Candidate(Some(SourceChoice::Skin(0))))
    );
    assert_eq!(
        key(&mut b, SettingsInput::Activate),
        Some(BuilderEvent::SetSource {
            element: first_element(0),
            source: Some(SourceChoice::Skin(0)),
        })
    );
    assert_eq!(b.frame().sources[0], Some(SourceChoice::Skin(0)));
}

#[test]
fn as_in_base_clears_the_override() {
    let mut b = builder();
    b.set_source(first_element(0), Some(SourceChoice::Default));
    assert_eq!(b.cursor(), 1);
    to_sources(&mut b);
    key(&mut b, SettingsInput::Up);
    assert_eq!(
        key(&mut b, SettingsInput::Activate),
        Some(BuilderEvent::SetSource {
            element: first_element(0),
            source: None,
        })
    );
}

#[test]
fn own_files_need_files() {
    let mut b = builder();
    to_sources(&mut b);
    // Up from the top skips the last entry while it cannot be picked.
    assert_eq!(
        key(&mut b, SettingsInput::Up),
        Some(BuilderEvent::Candidate(Some(SourceChoice::Skin(1))))
    );
    assert!(!b.selectable(4));
    assert!(key(&mut b, SettingsInput::Activate).is_some());
    b.set_files_available(true);
    assert_eq!(
        key(&mut b, SettingsInput::Down),
        Some(BuilderEvent::Candidate(Some(SourceChoice::Files)))
    );
    assert!(matches!(
        key(&mut b, SettingsInput::Activate),
        Some(BuilderEvent::SetSource {
            source: Some(SourceChoice::Files),
            ..
        })
    ));
    // A click on the greyed entry does nothing.
    let mut b = builder();
    let l = layout();
    assert_eq!(click(&mut b, l.row_rect(2, 4, 0), T0), None);
}

#[test]
fn no_profile_allows_new_and_back_only() {
    let mut b = SkinBuilder::new();
    assert_eq!(key(&mut b, SettingsInput::Down), None);
    assert_eq!(key(&mut b, SettingsInput::Right), None);
    assert_eq!(b.poll(T0), None);
    assert_eq!(
        key(&mut b, SettingsInput::Activate),
        Some(BuilderEvent::NewProfile)
    );
    assert_eq!(key(&mut b, SettingsInput::Back), Some(BuilderEvent::Back));
    let l = layout();
    assert_eq!(click(&mut b, l.columns[0], T0), None);
    assert_eq!(
        click(&mut b, l.new_button, T0),
        Some(BuilderEvent::NewProfile)
    );
    assert_eq!(click(&mut b, l.back_button, T0), Some(BuilderEvent::Back));
}

#[test]
fn rename_confirms_with_enter_and_cancels_with_back() {
    let mut b = builder();
    let l = layout();
    assert_eq!(click(&mut b, l.rename_button, T0), None);
    assert!(b.is_renaming());
    assert_eq!(b.frame().rename.unwrap().as_str(), "A");
    key(&mut b, SettingsInput::Type('x'));
    key(&mut b, SettingsInput::Type('y'));
    key(&mut b, SettingsInput::Erase);
    assert_eq!(
        key(&mut b, SettingsInput::Activate),
        Some(BuilderEvent::Rename("Ax".to_owned()))
    );
    assert!(b.is_renaming());
    b.set_name_taken(true);
    assert!(b.frame().name_taken);
    assert_eq!(key(&mut b, SettingsInput::Back), None);
    assert!(!b.is_renaming());
    assert!(!b.frame().name_taken);
    // Back is the screen's again.
    assert_eq!(key(&mut b, SettingsInput::Back), Some(BuilderEvent::Back));
}

#[test]
fn name_buffer_edits() {
    let mut n = NameBuf::new();
    assert!(!n.push(' '));
    for c in "one two".chars() {
        n.push(c);
    }
    n.pop_word();
    assert_eq!(n.as_str(), "one ");
    n.pop_word();
    assert_eq!(n.as_str(), "");
    assert!(n.is_blank());
    for _ in 0..100 {
        n.push('\u{e9}');
    }
    assert!(n.as_str().len() <= NAME_MAX_BYTES);
    n.pop();
    assert!(n.as_str().chars().all(|c| c == '\u{e9}'));
}

#[test]
fn delete_needs_the_full_hold() {
    let mut b = builder();
    b.set_hold_ns(1_000);
    b.poll(0);
    let l = layout();
    assert_eq!(click(&mut b, l.delete_button, 100), None);
    assert_eq!(b.poll(600), None);
    assert!(b.frame().hold_progress(600) > 0.4);
    assert_eq!(b.poll(1_100), Some(BuilderEvent::DeleteProfile));
    assert_eq!(b.poll(1_200), None);
    // Let go early: nothing.
    click(&mut b, l.delete_button, 2_000);
    b.input(SettingsInput::PointerRelease, &l, 2_500);
    assert_eq!(b.poll(5_000), None);
    // Leaving the button cancels it too; the Delete key holds.
    b.input(SettingsInput::Clear, &l, 6_000);
    assert!(b.frame().hold_since.is_some());
    b.hold_delete(false, 6_100);
    assert_eq!(b.poll(9_000), None);
}

#[test]
fn pointer_hit_testing() {
    let mut b = builder();
    let l = layout();
    // A category row.
    assert_eq!(
        click(&mut b, l.row_rect(0, 3, 0), T0),
        Some(BuilderEvent::ElementShown(first_element(3)))
    );
    assert_eq!(b.column(), Column::Category);
    // An element row.
    let n = b.frame().listed_elements().count();
    if n > 1 {
        let second = element_of(3, 1).unwrap().1.id;
        assert_eq!(
            click(&mut b, l.row_rect(1, 1, 0), T0),
            Some(BuilderEvent::ElementShown(second))
        );
    }
    // Hovering a source moves the cursor and gives a candidate.
    let (x, y) = centre(l.row_rect(2, 1, 0));
    assert_eq!(
        b.input(SettingsInput::PointerMove { x, y }, &l, T0),
        Some(BuilderEvent::Candidate(Some(SourceChoice::Default)))
    );
    assert_eq!(b.frame().hover, Hover::Source(1));
    // Clicking it picks it.
    assert!(matches!(
        click(&mut b, l.row_rect(2, 1, 0), T0),
        Some(BuilderEvent::SetSource { .. })
    ));
    assert_eq!(click(&mut b, l.back_button, T0), Some(BuilderEvent::Back));
}

#[test]
fn lists_open_pick_and_close() {
    let mut b = builder();
    let l = layout();
    assert_eq!(click(&mut b, l.profile_box, T0), None);
    assert_eq!(b.open_list().unwrap().kind, ListKind::Profile);
    key(&mut b, SettingsInput::Down);
    assert_eq!(
        key(&mut b, SettingsInput::Activate),
        Some(BuilderEvent::SelectProfile(1))
    );
    assert!(b.open_list().is_none());
    // The base box is read-only.
    assert_eq!(click(&mut b, l.base, T0), None);
    assert!(b.open_list().is_none());
    assert_eq!(b.frame().hover, Hover::None);
}

#[test]
fn save_as_skin_emits_and_needs_a_profile() {
    let mut b = builder();
    let l = layout();
    assert_eq!(
        click(&mut b, l.save_button, T0),
        Some(BuilderEvent::SaveAsSkin)
    );
    let mut none = SkinBuilder::new();
    assert_eq!(click(&mut none, l.save_button, T0), None);
}

#[test]
fn notice_shows_until_another_event() {
    let mut b = builder();
    let l = layout();
    let name = NameBuf::from_text("Skin 2");
    b.set_notice(Some(Notice::Saved(name)));
    assert_eq!(b.frame().notice, Some(Notice::Saved(name)));
    // Save again keeps it; moving without an event keeps it.
    click(&mut b, l.save_button, T0);
    assert!(b.frame().notice.is_some());
    // Another event clears it.
    key(&mut b, SettingsInput::Down);
    assert_eq!(b.frame().notice, None);
    b.set_notice(Some(Notice::SaveFailed));
    assert_eq!(b.frame().notice, Some(Notice::SaveFailed));
    b.set_base_name(Some(Arc::from("S1")));
    assert_eq!(b.frame().base.as_deref(), Some("S1"));
}

#[test]
fn sample_preview_click_plays() {
    let mut b = builder();
    let l = layout();
    let id = first_element(0);
    b.set_previews(Preview::Sample, Preview::None);
    assert_eq!(
        click(&mut b, l.previews[0], T0),
        Some(BuilderEvent::PlaySample(id))
    );
    assert_eq!(click(&mut b, l.previews[1], T0), None);
}

#[test]
fn wheel_scrolls_the_column_under_the_pointer() {
    let mut b = builder();
    // Low and wide: few rows fit.
    let mut small = BuilderLayout::new(1280.0, 400.0, &Theme::default());
    small.columns[0].height = 5.0 * small.row_heights[0];
    let rows = small.visible_rows(0);
    assert!(rows < BUILDER_CATEGORIES.len());
    let (x, y) = centre(small.columns[0]);
    b.input(SettingsInput::PointerMove { x, y }, &small, T0);
    b.input(SettingsInput::Scroll { lines: 2.0 }, &small, T0);
    assert_eq!(b.frame().scroll[0], 2);
    b.input(SettingsInput::Scroll { lines: 100.0 }, &small, T0);
    assert_eq!(b.frame().scroll[0], BUILDER_CATEGORIES.len() - rows);
    b.input(SettingsInput::Scroll { lines: -100.0 }, &small, T0);
    assert_eq!(b.frame().scroll[0], 0);
    // Keyboard moves keep the cursor row in view.
    for _ in 0..BUILDER_CATEGORIES.len() - 1 {
        b.input(SettingsInput::Down, &small, T0);
    }
    assert!(b.frame().scroll[0] > 0);
    small = layout();
    let _ = small;
}

#[test]
fn every_label_key_exists_in_en_and_ru() {
    let loc = Localizer::builtin().unwrap();
    let mut keys = vec![
        "skin-builder-title".to_owned(),
        "skin-builder-profile".to_owned(),
        "skin-builder-base".to_owned(),
        "skin-builder-save-as-skin".to_owned(),
        "skin-builder-saved".to_owned(),
        "skin-builder-save-failed".to_owned(),
        "skin-builder-new".to_owned(),
        "skin-builder-rename".to_owned(),
        "skin-builder-delete".to_owned(),
        "skin-builder-back".to_owned(),
        "skin-builder-source-base".to_owned(),
        "skin-builder-source-default".to_owned(),
        "skin-builder-source-files".to_owned(),
        "skin-builder-no-profile".to_owned(),
        "skin-builder-preview-current".to_owned(),
        "skin-builder-preview-selected".to_owned(),
        "skin-builder-drop-hint".to_owned(),
        "skin-builder-play-sample".to_owned(),
        "skin-builder-no-image".to_owned(),
        "skin-builder-name-taken".to_owned(),
        "skin-builder-column-category".to_owned(),
        "skin-builder-column-element".to_owned(),
        "skin-builder-column-source".to_owned(),
        "skin-builder-column-preview".to_owned(),
        "skin-builder-search-element".to_owned(),
        "skin-builder-search-source".to_owned(),
        "skin-builder-as-base".to_owned(),
        "skin-builder-no-files".to_owned(),
        "skin-builder-drop-own".to_owned(),
        "skin-builder-mode-play".to_owned(),
        "skin-builder-mode-element".to_owned(),
        "skin-builder-mode-whole".to_owned(),
        "skin-builder-changed".to_owned(),
        "skin-builder-key-column".to_owned(),
        "skin-builder-key-choose".to_owned(),
        "skin-builder-key-apply".to_owned(),
        "skin-builder-key-back".to_owned(),
        "skin-builder-no-play".to_owned(),
    ];
    for c in BUILDER_CATEGORIES {
        keys.push(format!("skin-category-{}", c.key()));
        for e in registry::elements_in(c) {
            keys.push(format!("skin-element-{}", e.id));
        }
    }
    let languages = loc.available_languages().count();
    let missing: Vec<_> = keys
        .iter()
        .filter(|k| loc.format_every_language(k).len() < languages)
        .collect();
    assert!(missing.is_empty(), "missing in some language: {missing:?}");
}

#[test]
fn a_search_lists_matches_of_every_category_and_back_ends_it() {
    let mut b = builder();
    let loc = Localizer::builtin().unwrap();
    let names: Arc<[String]> = ELEMENTS
        .iter()
        .map(|e| {
            loc.format(&format!("skin-element-{}", e.id), None)
                .into_owned()
        })
        .collect();
    let last = ELEMENTS
        .iter()
        .rposition(|e| BUILDER_CATEGORIES.contains(&e.category))
        .unwrap();
    b.set_element_names(Arc::clone(&names));
    for c in names[last].to_uppercase().chars() {
        assert_eq!(key(&mut b, SettingsInput::Type(c)), None);
    }
    let listed: Vec<usize> = b.frame().listed_elements().collect();
    assert!(listed.contains(&last), "{listed:?}");
    let row = listed.iter().position(|i| *i == last).unwrap();
    assert_eq!(
        click(&mut b, layout().row_rect(1, row, 0), T0),
        Some(BuilderEvent::ElementShown(ELEMENTS[last].id))
    );
    // Its category comes with it once the search is over.
    assert_eq!(BUILDER_CATEGORIES[b.category()], ELEMENTS[last].category);
    assert_eq!(key(&mut b, SettingsInput::Back), None);
    assert!(b.frame().queries[0].is_blank());
    assert_eq!(key(&mut b, SettingsInput::Back), Some(BuilderEvent::Back));
}

#[test]
fn a_search_over_the_sources_leaves_the_skins_that_match() {
    let mut b = builder();
    b.set_skins(names(&["Rafis", "monkvax", "Monko"]));
    to_sources(&mut b);
    for c in "monk".chars() {
        key(&mut b, SettingsInput::Type(c));
    }
    assert_eq!(b.frame().listed_sources().collect::<Vec<_>>(), [3, 4]);
    assert_eq!(
        key(&mut b, SettingsInput::Down),
        Some(BuilderEvent::Candidate(Some(SourceChoice::Skin(1))))
    );
    key(&mut b, SettingsInput::EraseWord);
    assert_eq!(b.frame().listed_sources().count(), 6);
}

#[test]
fn the_picture_has_three_modes() {
    let mut b = builder();
    assert_eq!(b.mode(), PreviewMode::Play);
    for (i, mode) in PreviewMode::ALL.into_iter().enumerate().rev() {
        assert_eq!(click(&mut b, layout().modes[i], T0), None);
        assert_eq!(b.mode(), mode);
    }
}

#[test]
fn everything_is_in_the_window_and_apart() {
    for (w, h) in [
        (1920.0, 1080.0),
        (1280.0, 720.0),
        (1024.0, 768.0),
        (2560.0, 1080.0),
    ] {
        let l = BuilderLayout::new(w, h, &Theme::default());
        let inside = |r: &Rect| {
            r.x >= 0.0 && r.y >= 0.0 && r.x + r.width <= w + 0.5 && r.y + r.height <= h + 0.5
        };
        let apart = |a: &Rect, b: &Rect| {
            a.x + a.width <= b.x + 0.5
                || b.x + b.width <= a.x + 0.5
                || a.y + a.height <= b.y + 0.5
                || b.y + b.height <= a.y + 0.5
        };
        let bar = [
            l.back_button,
            l.title,
            l.profile_box,
            l.new_button,
            l.rename_button,
            l.save_button,
            l.delete_button,
        ];
        let right = [l.picture, l.modes[0], l.modes[2], l.cards[0], l.cards[1]];
        for group in [&bar[..], &l.panels[..], &right[..]] {
            for (i, a) in group.iter().enumerate() {
                assert!(inside(a), "{w}x{h}: {a:?}");
                for b in &group[i + 1..] {
                    assert!(apart(a, b), "{w}x{h}: {a:?} {b:?}");
                }
            }
        }
        assert!(l.picture.height > 0.0 && l.base.width > 0.0);
    }
}

/// ADR-0275: a menu scale over 1 leaves the screen as it is at 1.
#[test]
fn a_large_menu_scale_keeps_the_builders_bar_apart() {
    let at =
        |scale: f32| BuilderLayout::new(1920.0, 1080.0, &Theme::new(Default::default(), scale));
    assert_eq!(at(1.5).scale(), at(1.0).scale());
    assert!(at(0.8).scale() < at(1.0).scale());
    let l = at(1.5);
    assert!(l.profile_box.x + l.profile_box.width <= l.new_button.x);
}
