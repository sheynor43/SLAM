use super::*;
use crate::hud_editor::{Group, component_of};
use crate::results::parts::{BoardLayout, Part};
use crate::theme::Theme;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.05
}

#[test]
fn the_built_in_argon_section_places_lazers_six_components() {
    let section = builtin_argon_section();
    assert_eq!(section.len(), 6);
    assert!(is_argon_section(&section));
    let parts: Vec<_> = section
        .iter()
        .map(|e| Part::of(&e.component).unwrap())
        .collect();
    let mut expected: Vec<_> = Part::ARGON.to_vec();
    expected.push(Part::Footer);
    for part in expected {
        assert!(parts.contains(&part), "{part:?}");
    }
    // Every class survives: the footer stays lazer's.
    assert!(
        section
            .iter()
            .all(|e| matches!(e.component, ComponentKind::Unknown(_)))
    );
}

#[test]
fn a_type_name_without_its_namespace_is_known_too() {
    let kind = ComponentKind::Unknown("ArgonTotalScorePanel".to_owned());
    assert_eq!(panel_of(&kind), Some(ArgonPanel::Score));
    assert!(is_footer(&ComponentKind::Unknown(
        "ArgonResultsFooter".to_owned()
    )));
    assert_eq!(panel_of(&ComponentKind::ResultsCard), None);
    assert!(!is_argon_section(&crate::results::parts::builtin_section(
        1920.0,
        1080.0,
        &Theme::default()
    )));
}

#[test]
fn the_panels_are_where_and_as_big_as_lazer_has_them() {
    let theme = Theme::default();
    let section = builtin_argon_section();
    let layout = BoardLayout::from_section(&section, 1920.0, 1080.0, &theme);
    // 1080 / 768 window pixels per lazer pixel at 1080p.
    let px = 1080.0 / 768.0;
    let window = |part: Part| {
        let p = layout.find(part).unwrap();
        let [w, h] = p.size;
        let corner = p.map.apply([0.0, 0.0]);
        let far = p.map.apply([w, h]);
        (corner, [far[0] - corner[0], far[1] - corner[1]], p.card)
    };
    // Under lazer's toolbar, 40 of its pixels high.
    assert!(layout.lazer);
    let top = TOOLBAR * px;
    let (at, size, card) = window(Part::Argon(ArgonPanel::Beatmap));
    assert!(
        close(at[0], -7.0 * px) && close(at[1], top - 7.0 * px),
        "{at:?}"
    );
    assert!(
        close(size[0], 560.0 * px) && close(size[1], 150.0 * px),
        "{size:?}"
    );
    assert!(!card, "the panels draw their own fills");
    let (at, _, _) = window(Part::Argon(ArgonPanel::Statistics));
    assert!(
        close(at[0], 20.0 * px) && close(at[1], top + 354.0 * px),
        "{at:?}"
    );
    // The rank hangs off the right edge of the middle between the toolbar and lazer's
    // screen footer, half that footer above it (ADR-0313).
    let (at, size, _) = window(Part::Argon(ArgonPanel::Rank));
    assert!(close(at[0] + size[0], 1920.0), "{at:?} {size:?}");
    let middle = top + (1080.0 - top - FOOTER * px) / 2.0;
    assert!(
        close(at[1] + size[1] / 2.0, middle - 25.0 * px),
        "{at:?} {size:?}"
    );
    // The footer is the bar along the bottom.
    let (at, size, _) = window(Part::Footer);
    assert!(
        close(at[1] + size[1], 1080.0) && close(size[0], 1920.0),
        "{at:?} {size:?}"
    );
    // SLAM's own sections keep the whole window.
    let slam = crate::results::parts::builtin_section(1920.0, 1080.0, &theme);
    assert!(!BoardLayout::from_section(&slam, 1920.0, 1080.0, &theme).lazer);
}

#[test]
fn slams_bar_stands_on_the_bottom_of_a_window_of_another_shape() {
    let theme = Theme::default();
    let slam = crate::results::parts::builtin_section(1920.0, 1080.0, &theme);
    let layout = BoardLayout::from_section(&slam, 1920.0, 1200.0, &theme);
    let p = layout.find(Part::Footer).unwrap();
    let bottom = p.map.apply([0.0, p.size[1]])[1];
    assert!(close(bottom, 1200.0), "{bottom}");
}

#[test]
fn the_editor_offers_the_panels_under_argon_with_lazers_types() {
    for e in builtin_argon_section() {
        let component = component_of(&e).unwrap();
        assert_eq!(component.group, Group::Argon);
        let made = component.element();
        assert_eq!(made.component, e.component);
        assert!(made.properties.is_empty(), "{:?}", made.properties);
        assert!(crate::hud_editor::EditorKind::Results.offers(component));
        assert!(!crate::hud_editor::EditorKind::Hud.offers(component));
    }
}
