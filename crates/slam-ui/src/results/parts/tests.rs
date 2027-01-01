use super::*;
use crate::hud_layout::LayoutElement;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.05
}

fn window_box(l: &BoardLayout, part: Part) -> Rect {
    let p = l.find(part).unwrap_or_else(|| panic!("no {part:?}"));
    p.bounds(&p.own())
}

#[test]
fn every_part_has_a_kind_of_its_own() {
    for part in Part::ALL {
        assert_eq!(Part::of(&part.kind()), Some(part));
    }
    assert_eq!(Part::of(&ComponentKind::Score), None);
    assert_eq!(Part::of(&ComponentKind::ResultsTitle), None);
}

#[test]
fn the_builtin_layout_is_screen_b() {
    let theme = Theme::default();
    let l = BoardLayout::new(1920.0, 1080.0, &theme);
    assert_eq!(l.parts().len(), Part::ALL.len());
    // ADR-0248 at the mockup's size: 40 px margins, a 600 px column, 18 px gaps.
    let top = 40.0 + toolbar_band(1080.0, &theme);
    let panel = window_box(&l, Part::Panel);
    assert!(close(panel.x, 40.0) && close(panel.y, top) && close(panel.width, 600.0));
    let beatmap = window_box(&l, Part::Beatmap);
    assert!(close(beatmap.y, top) && close(beatmap.height, 136.0));
    let accuracy = window_box(&l, Part::Accuracy);
    assert!(close(accuracy.y, top + 136.0));
    assert!(close(window_box(&l, Part::Panel).height, 702.0));
    let details = window_box(&l, Part::Details);
    assert!(close(details.y + details.height, panel.y + panel.height));
    let judgements = window_box(&l, Part::Card(Card::Judgements));
    assert!(close(judgements.x, 658.0) && close(judgements.height, 266.0));
    let timing = window_box(&l, Part::Card(Card::Timing));
    assert!(close(timing.y, top + 266.0 + 18.0));
    let health = window_box(&l, Part::Card(Card::Health));
    assert!(close(health.x, 658.0 + judgements.width + 18.0));
    let footer = window_box(&l, Part::Footer);
    assert!(close(footer.y, 1080.0 - FOOTER_HEIGHT) && close(footer.width, 1920.0));
    // The left column's parts stand on the card without cards of their own.
    for part in [
        Part::Beatmap,
        Part::Accuracy,
        Part::Tiles,
        Part::Pp,
        Part::Details,
    ] {
        assert!(!l.find(part).unwrap().card, "{part:?}");
    }
    assert!(l.find(Part::Card(Card::Misses)).unwrap().card);
    assert!(!l.find(Part::Footer).unwrap().card);
    // The parts draw at the window's unit and their elements scale them to screen B's.
    assert!(close(l.scale, unit_scale(1920.0, 1080.0) / MOCKUP_PER_UNIT));
}

#[test]
fn the_builtin_section_reads_back_as_the_same_layout() {
    let theme = Theme::default();
    for (w, h) in [(1920.0, 1080.0), (1024.0, 768.0), (2560.0, 1080.0)] {
        let section = builtin_section(w, h, &theme);
        let text = serde_json::to_string(&section).unwrap();
        let again: Vec<LayoutElement> = serde_json::from_str(&text).unwrap();
        let a = BoardLayout::new(w, h, &theme);
        let b = BoardLayout::from_section(&again, w, h, &theme);
        assert_eq!(a.parts().len(), b.parts().len());
        for (x, y) in a.parts().iter().zip(b.parts()) {
            assert_eq!(x.part, y.part);
            let (bx, by) = (x.bounds(&x.own()), y.bounds(&y.own()));
            assert!(
                close(bx.x, by.x) && close(bx.y, by.y),
                "{:?} at {w}x{h}",
                x.part
            );
            assert!(close(bx.width, by.width) && close(bx.height, by.height));
        }
    }
}

#[test]
fn an_element_places_turns_and_hides_its_part() {
    let theme = Theme::default();
    let (w, h) = (1280.0, 960.0);
    let mut misses = LayoutElement::new(ComponentKind::ResultsMisses, Anchor::Centre, [0.0, 0.0]);
    misses.origin = Anchor::Centre;
    misses.rotation = 90.0;
    let mut footer = LayoutElement::new(ComponentKind::ResultsFooter, Anchor::TopLeft, [0.0; 2]);
    footer.rotation = 30.0;
    let mut hidden = LayoutElement::new(ComponentKind::ResultsLocal, Anchor::TopLeft, [0.0; 2]);
    hidden.visible = false;
    let again = LayoutElement::new(ComponentKind::ResultsMisses, Anchor::TopLeft, [0.0; 2]);
    let other = LayoutElement::new(ComponentKind::Score, Anchor::TopLeft, [0.0; 2]);
    let section = [misses, footer, hidden, again, other];
    let l = BoardLayout::from_section(&section, w, h, &theme);
    // One misses card (the first), the footer; nothing of the rest.
    assert_eq!(l.parts().len(), 2);
    let card = l.find(Part::Card(Card::Misses)).unwrap();
    let own = Part::Card(Card::Misses)
        .mockup_size()
        .map(|m| m / MOCKUP_PER_UNIT);
    let unit = unit_scale(w, h);
    assert!(close(card.size[0], own[0] * unit) && close(card.size[1], own[1] * unit));
    // Turned a quarter about the window's centre: the box stands on its side.
    let b = card.bounds(&card.own());
    assert!(close(b.width, card.size[1]) && close(b.height, card.size[0]));
    assert!(close(b.x + b.width / 2.0, w / 2.0) && close(b.y + b.height / 2.0, h / 2.0));
    // The rows are hit through the turn: the first row lies along the right of the box.
    let (rows, browse) = misses_geometry(card.size, l.scale);
    let row = card.map.apply(rows[0].centre());
    assert_eq!(l.miss_row_at(row[0], row[1], 5), Some(0));
    assert_eq!(l.miss_row_at(row[0], row[1], 0), None);
    let press = card.map.apply(browse.centre());
    assert!(l.browse_at(press[0], press[1]));
    assert!(
        !l.browse_at(w / 2.0, h / 2.0) || browse.contains(card.size[0] / 2.0, card.size[1] / 2.0)
    );
    // The footer stays level and spans the window.
    let footer = window_box(&l, Part::Footer);
    assert!(close(footer.width, w) && close(footer.y, 0.0));
}

#[test]
fn sizes_and_cards_come_from_the_properties() {
    let theme = Theme::default();
    let mut e = LayoutElement::new(ComponentKind::ResultsTiming, Anchor::TopLeft, [10.0, 20.0]);
    e.properties.insert(WIDTH_PROPERTY.into(), 100.0.into());
    e.properties.insert(HEIGHT_PROPERTY.into(), 50.0.into());
    e.properties.insert(CARD_PROPERTY.into(), false.into());
    e.scale = [2.0, 2.0];
    e.alpha = 0.5;
    let mut panel = LayoutElement::new(ComponentKind::ResultsCard, Anchor::TopLeft, [0.0; 2]);
    panel.properties.insert(CARD_PROPERTY.into(), true.into());
    let (w, h) = (640.0, 480.0);
    let l = BoardLayout::from_section(&[e, panel], w, h, &theme);
    let timing = l.find(Part::Card(Card::Timing)).unwrap();
    assert_eq!(timing.size, [100.0, 50.0]);
    assert!(!timing.card);
    assert_eq!(timing.alpha, 0.5);
    let b = timing.bounds(&timing.own());
    assert!(close(b.x, 10.0) && close(b.y, 20.0) && close(b.width, 200.0));
    // A plain card is the card itself.
    assert!(l.find(Part::Panel).unwrap().card);
    // Without a footer there are no buttons and no room for hints.
    assert_eq!(l.button(BarButton::Back), None);
    assert_eq!(l.bar_room(), Rect::default());
    assert_eq!(l.button_at(5.0, 5.0), None);
}

#[test]
fn the_interface_scale_grows_the_parts_about_their_anchor() {
    let theme = Theme {
        ui_scale: 0.8,
        ..Theme::default()
    };
    let e = LayoutElement::new(ComponentKind::ResultsHealth, Anchor::BottomRight, [0.0; 2]);
    let l = BoardLayout::from_section(&[e], 1920.0, 1080.0, &theme);
    let p = l.find(Part::Card(Card::Health)).unwrap();
    let b = p.bounds(&p.own());
    assert!(close(b.x + b.width, 1920.0) && close(b.y + b.height, 1080.0));
    assert!(close(b.width, p.size[0] * 0.8));
}

#[test]
fn each_placed_part_names_the_element_that_placed_it() {
    let theme = Theme::default();
    let mut section = builtin_section(1920.0, 1080.0, &theme);
    // A second footer and a hidden card place nothing.
    section.push(new_element(Part::Footer));
    section[1].visible = false;
    let l = BoardLayout::from_section(&section, 1920.0, 1080.0, &theme);
    assert_eq!(l.parts().len(), Part::ALL.len() - 1);
    for placed in l.parts() {
        let i = placed.element.expect("placed from the section");
        assert_eq!(Part::of(&section[i].component), Some(placed.part));
        assert!(i != 1 && i != section.len() - 1);
    }
    assert!(
        BoardLayout::new(1920.0, 1080.0, &theme)
            .parts()
            .iter()
            .all(|p| p.element.is_none())
    );
}
