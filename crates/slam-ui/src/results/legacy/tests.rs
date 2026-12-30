use super::*;

const BLOCKS: [Option<Rect>; LEGACY_COUNT] = [Some(Rect {
    x: 100.0,
    y: 50.0,
    width: 200.0,
    height: 100.0,
}); LEGACY_COUNT];

fn layout(section: &[LayoutElement]) -> LegacyLayout {
    LegacyLayout::new(section, false, 1280.0, 960.0, 2.0, &BLOCKS)
}

#[test]
fn the_builtin_section_has_every_component_once_and_leaves_it_where_it_is() {
    for modern in [false, true] {
        let section = builtin_stable_section(modern);
        let found: Vec<_> = components(&section).flatten().collect();
        assert_eq!(found.len(), LEGACY_COUNT);
        for l in Legacy::ALL {
            assert!(found.contains(&l), "{l:?}");
        }
        assert!(is_stable_section(&section));
        let placed = LegacyLayout::new(&section, modern, 1280.0, 960.0, 2.0, &BLOCKS);
        for l in Legacy::ALL {
            let p = placed.placed(l).unwrap();
            let q = p.map.apply([123.0, 45.0]);
            assert!(
                (q[0] - 123.0).abs() < 1e-3 && (q[1] - 45.0).abs() < 1e-3,
                "{l:?}"
            );
        }
    }
}

#[test]
fn a_moved_element_moves_its_sprites_by_as_much_and_a_missing_one_is_gone() {
    let mut section = builtin_stable_section(false);
    let grade = section
        .iter()
        .position(|e| class(e) == Some(RANKING_GRADE))
        .unwrap();
    section[grade].position[0] -= 10.0;
    section.retain(|e| class(e) != Some(PERFECT_INDICATOR));
    let placed = layout(&section);
    let q = placed.placed(Legacy::Grade).unwrap().map.apply([0.0, 0.0]);
    assert!((q[0] + 20.0).abs() < 1e-3 && q[1].abs() < 1e-3, "{q:?}");
    assert!(placed.placed(Legacy::Perfect).is_none());
    assert_eq!(placed.element(Legacy::Grade), Some(grade));
}

#[test]
fn a_turned_element_turns_about_its_origin_and_scales_against_the_builtin() {
    let mut section = builtin_stable_section(false);
    let mods = section
        .iter()
        .position(|e| class(e) == Some(MOD_DISPLAY))
        .unwrap();
    // The built-in mods are at 1.5: 3 doubles them.
    section[mods].scale = [3.0, 3.0];
    section[mods].rotation = 90.0;
    let p = layout(&section).placed(Legacy::Mods).unwrap();
    // Origin centre right of the block: (300, 100) stays.
    let o = p.map.apply([300.0, 100.0]);
    assert!(
        (o[0] - 300.0).abs() < 1e-3 && (o[1] - 100.0).abs() < 1e-3,
        "{o:?}"
    );
    // A point 10 to its left goes 20 up.
    let q = p.map.apply([290.0, 100.0]);
    assert!(
        (q[0] - 300.0).abs() < 1e-3 && (q[1] - 80.0).abs() < 1e-3,
        "{q:?}"
    );
}

#[test]
fn only_the_first_of_a_component_and_the_title_by_its_sprite_count() {
    let mut section = builtin_stable_section(false);
    section.push(section[3].clone());
    let mut picture = element(Legacy::Title, Anchor::Centre, Anchor::Centre, [0.0, 0.0]);
    picture
        .properties
        .insert(crate::hud_editor::SPRITE_NAME.to_owned(), "cat.png".into());
    section.insert(0, picture);
    let found: Vec<_> = components(&section).collect();
    assert_eq!(found[0], None);
    assert_eq!(found.last().copied().flatten(), None);
    assert_eq!(found.iter().flatten().count(), LEGACY_COUNT);
}

#[test]
fn default_indices_point_at_the_builtin_elements() {
    for modern in [false, true] {
        let section = builtin_stable_section(modern);
        let found: Vec<_> = components(&section).collect();
        for l in Legacy::ALL {
            assert_eq!(found[l.default_index()], Some(l), "{l:?}");
        }
    }
}

#[test]
fn the_editor_boxes_sit_where_the_builtin_puts_the_components() {
    let skin = nominal_skin(&crate::results::stable::StableArt::default(), false);
    let data = crate::results::tests::sample_data();
    let (width, height) = (1280.0, 720.0);
    let blocks = blocks(&skin, &data, width, height);
    let section = builtin_stable_section(false);
    let drawn = drawn(&section, &blocks, false, width, height);
    let grade = drawn
        .iter()
        .find(|(i, ..)| *i == Legacy::Grade.default_index())
        .unwrap();
    let b = blocks.0[Legacy::Grade.index()].unwrap();
    // Its origin is the centre of its box.
    assert!((grade.2[0] - (b.x + b.width / 2.0)).abs() < 1e-3);
    assert!((grade.2[1] - (b.y + b.height / 2.0)).abs() < 1e-3);
    // The mods' box is measured before their own scale of 1.5.
    let mods = drawn
        .iter()
        .find(|(i, ..)| *i == Legacy::Mods.default_index());
    if let (Some(mods), Some(m)) = (mods, blocks.0[Legacy::Mods.index()]) {
        assert!((mods.1[0] * 1.5 - m.width).abs() < 1e-3);
    }
}

#[test]
fn the_results_editors_offer_the_drawn_components_where_stable_has_them() {
    use crate::hud_editor::{CATALOGUE, EditorKind, Group};
    let builtin = builtin_stable_section(false);
    let offered: Vec<_> = CATALOGUE
        .iter()
        .filter(|c| c.group == Group::Stable)
        .collect();
    assert_eq!(offered.len(), 6);
    for component in offered {
        assert!(EditorKind::Stable.offers(component));
        assert!(!EditorKind::Hud.offers(component));
        // lazer's results editor mixes them in under SLAM's and lazer's parts (ADR-0313).
        assert!(EditorKind::Results.offers(component));
        let e = component.element();
        assert!(is_legacy(&e), "{e:?}");
        assert!(builtin.contains(&e), "{e:?}");
        let legacy = components(std::slice::from_ref(&e))
            .next()
            .flatten()
            .unwrap();
        assert!(
            !matches!(legacy, Legacy::Online | Legacy::Replay),
            "only what the stable look draws"
        );
    }
}

#[test]
fn the_replay_and_the_online_ranking_have_names_though_not_drawn() {
    // They stand as named plates, not as unknown elements (ADR-0313).
    use crate::hud_editor::component_name_key;
    let builtin = builtin_stable_section(false);
    let key = |l: Legacy| component_name_key(&builtin[l.default_index()]);
    assert_eq!(key(Legacy::Replay), "hud-editor-component-stable-replay");
    assert_eq!(key(Legacy::Online), "hud-editor-component-stable-online");
    assert_eq!(key(Legacy::Overlay), "hud-editor-component-stable-overlay");
}

#[test]
fn stable_components_beside_parts_are_drawn_under_them() {
    // A section with one of stable's components and one of SLAM's parts is no stable
    // section: SLAM's screen draws its parts over stable's components (ADR-0313).
    let mut section = builtin_stable_section(false);
    assert!(is_stable_section(&section) && has_legacy(&section));
    section.push(crate::results::parts::new_element(
        crate::results::parts::Part::Tiles,
    ));
    assert!(!is_stable_section(&section) && has_legacy(&section));
}
