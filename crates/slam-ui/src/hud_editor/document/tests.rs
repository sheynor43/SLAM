use super::*;
use crate::hud_layout::{Attach, ComponentKind};

/// 1280×960: two pixels per layout unit.
const CANVAS: Canvas = Canvas {
    width: 1280.0,
    height: 960.0,
    game_scale: 1.0,
};

fn element(anchor: Anchor, position: [f32; 2]) -> LayoutElement {
    LayoutElement::new(ComponentKind::Score, anchor, position)
}

/// A document of `elements`, each drawn 100×40 pixels.
fn document(elements: Vec<LayoutElement>) -> Document {
    let mut doc = Document::new(elements, CANVAS);
    draw(&mut doc);
    doc
}

fn draw(doc: &mut Document) {
    for i in 0..doc.elements().len() {
        let origin = if doc.elements()[i].attach.is_some() {
            [300.0, 200.0]
        } else {
            doc.origin(i)
        };
        doc.set_drawn(
            i,
            Drawn {
                size: [100.0, 40.0],
                origin,
            },
        );
    }
}

fn near(a: [f32; 2], b: [f32; 2]) -> bool {
    (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01
}

fn free(doc: &mut Document) {
    doc.set_anchor(None);
}

#[test]
fn a_quad_is_where_the_hud_draws_the_element() {
    let mut turned = element(Anchor::BottomRight, [-20.0, -30.0]);
    turned.scale = [-1.5, 2.0];
    turned.rotation = 30.0;
    for game_scale in [1.0, 0.8] {
        let canvas = Canvas {
            game_scale,
            ..CANVAS
        };
        let mut doc = Document::new(vec![turned.clone()], canvas);
        doc.set_drawn(
            0,
            Drawn {
                size: [100.0, 40.0],
                origin: [0.0; 2],
            },
        );
        let hud = turned
            .scaled_by(game_scale)
            .transform(1280.0, 960.0, [100.0, 40.0]);
        for (p, corner) in [[0.0, 0.0], [100.0, 0.0], [100.0, 40.0], [0.0, 40.0]]
            .into_iter()
            .zip(doc.quad(0))
        {
            assert!(near(hud.apply(p), corner), "{game_scale}: {corner:?}");
        }
    }
}

#[test]
fn the_topmost_element_under_the_pointer_is_hit_even_turned() {
    let mut top = element(Anchor::TopLeft, [50.0, 50.0]);
    top.origin = Anchor::Centre;
    top.rotation = 90.0;
    let doc = document(vec![element(Anchor::TopLeft, [40.0, 40.0]), top]);
    // Both: the later one is on top. Turned, it is 40 wide and 100 tall about (100, 100).
    assert_eq!(doc.hit([100.0, 100.0], 0.0), Some(1));
    assert_eq!(doc.hit([100.0, 145.0], 0.0), Some(1));
    assert_eq!(doc.hit([150.0, 100.0], 0.0), Some(0));
    assert_eq!(doc.hit([700.0, 700.0], 0.0), None);
    // A little beside it still counts.
    assert_eq!(doc.hit([100.0, 153.0], 5.0), Some(1));
}

#[test]
fn moving_keeps_a_fixed_anchor_and_follows_the_closest_otherwise() {
    let mut doc = document(vec![element(Anchor::TopLeft, [10.0, 10.0])]);
    doc.select(0, false);
    doc.begin_drag();
    doc.drag_move([1000.0, 800.0], 0.0);
    doc.end_drag();
    assert_eq!(doc.elements()[0].anchor, Anchor::TopLeft);
    assert!(near(doc.origin(0), [1020.0, 820.0]));
    // Following: the anchor and the origin change, the box does not move.
    let before = doc.quad(0);
    free(&mut doc);
    let e = &doc.elements()[0];
    assert_eq!(
        (e.anchor, e.origin),
        (Anchor::BottomRight, Anchor::BottomRight)
    );
    for (a, b) in before.into_iter().zip(doc.quad(0)) {
        assert!(near(a, b));
    }
    // Back across the canvas it takes the corner there, in one drag.
    doc.begin_drag();
    doc.drag_move([-500.0, -400.0], 0.0);
    doc.drag_move([-1000.0, -800.0], 0.0);
    doc.end_drag();
    assert_eq!(doc.elements()[0].anchor, Anchor::TopLeft);
    assert!(near(doc.quad(0)[0], [20.0, 20.0]));
}

#[test]
fn anchors_and_origins_change_without_moving_the_element() {
    let mut e = element(Anchor::TopLeft, [100.0, 90.0]);
    e.rotation = 40.0;
    e.scale = [1.3, 1.3];
    let mut doc = document(vec![e]);
    doc.select(0, false);
    let before = doc.quad(0);
    doc.set_anchor(Some(Anchor::BottomCentre));
    doc.set_origin(Anchor::CentreRight);
    assert!(doc.is_fixed(0));
    for (a, b) in before.into_iter().zip(doc.quad(0)) {
        assert!(near(a, b));
    }
    doc.undo();
    doc.undo();
    assert_eq!(doc.elements()[0].anchor, Anchor::TopLeft);
}

#[test]
fn a_corner_scales_evenly_about_the_one_across() {
    let mut doc = document(vec![
        element(Anchor::TopLeft, [50.0, 50.0]),
        element(Anchor::TopLeft, [100.0, 70.0]),
    ]);
    doc.select_all();
    // 100..300 by 100..180.
    let bounds = doc.selection_bounds().unwrap();
    assert!(near([bounds.width, bounds.height], [200.0, 80.0]));
    doc.begin_drag();
    doc.drag_scale(Anchor::BottomRight, [200.0, 80.0], false);
    let grown = doc.selection_bounds().unwrap();
    assert!(near([grown.x, grown.y], [100.0, 100.0]));
    assert!(near([grown.width, grown.height], [400.0, 160.0]));
    // About the middle the same drag counts on both sides.
    doc.drag_scale(Anchor::BottomRight, [100.0, 40.0], true);
    let grown = doc.selection_bounds().unwrap();
    assert!(near([grown.x, grown.y], [0.0, 60.0]));
    // Dragged through the corner across, it is mirrored.
    doc.drag_scale(Anchor::BottomRight, [-400.0, -160.0], false);
    doc.end_drag();
    assert_eq!(doc.elements()[0].scale, [-1.0, -1.0]);
    doc.undo();
    assert!(!doc.can_undo());
}

#[test]
fn one_element_turns_about_its_origin_and_several_about_their_middle() {
    let mut doc = document(vec![
        element(Anchor::TopLeft, [50.0, 50.0]),
        element(Anchor::TopLeft, [150.0, 50.0]),
    ]);
    doc.select(0, false);
    doc.begin_drag();
    doc.drag_rotate(90.0);
    doc.end_drag();
    assert_eq!(doc.elements()[0].rotation, 90.0);
    assert!(near(doc.origin(0), [100.0, 100.0]));
    doc.undo();
    // 100..400 by 100..140: the middle is (250, 120).
    doc.select_all();
    doc.begin_drag();
    doc.drag_rotate(180.0);
    doc.end_drag();
    assert!(near(doc.origin(0), [400.0, 140.0]));
    assert!(near(doc.origin(1), [200.0, 140.0]));
    doc.begin_drag();
    doc.drag_rotate(90.0);
    doc.end_drag();
    assert_eq!(doc.elements()[0].rotation, -90.0);
}

#[test]
fn mirroring_keeps_the_box_and_goes_back() {
    let mut e = element(Anchor::TopLeft, [50.0, 50.0]);
    e.rotation = 20.0;
    let mut doc = document(vec![e.clone(), element(Anchor::TopLeft, [150.0, 90.0])]);
    doc.select_all();
    let before = doc.selection_bounds().unwrap();
    doc.flip(Axis::Horizontal, false);
    let after = doc.selection_bounds().unwrap();
    assert!(near([before.x, before.y], [after.x, after.y]));
    assert_eq!(doc.elements()[0].scale, [-1.0, 1.0]);
    assert_eq!(doc.elements()[0].rotation, -20.0);
    doc.flip(Axis::Horizontal, false);
    assert!(near(doc.elements()[0].position, e.position));
    // Over the canvas it goes to the other side.
    doc.select(1, false);
    doc.flip(Axis::Vertical, true);
    assert!((doc.bounds(1).y - (960.0 - 180.0 - 40.0)).abs() < 0.01);
}

#[test]
fn a_move_snaps_to_the_canvas_and_to_other_elements() {
    let mut doc = document(vec![
        element(Anchor::TopLeft, [100.0, 100.0]),
        element(Anchor::TopLeft, [300.0, 300.0]),
    ]);
    doc.select(0, false);
    doc.begin_drag();
    // The left edge a few pixels from the canvas's, the top nowhere near a line.
    let guides = doc.drag_move([-196.0, 37.0], 8.0);
    assert_eq!(guides, [Some(Guide::X(0.0)), None]);
    assert!(near(doc.origin(0), [0.0, 237.0]));
    // The top to the other element's bottom (640).
    let guides = doc.drag_move([90.0, 443.0], 8.0);
    assert_eq!(guides, [None, Some(Guide::Y(640.0))]);
    assert!(near(doc.origin(0), [290.0, 640.0]));
    // Without snapping it goes where it is put.
    assert_eq!(doc.drag_move([-196.0, 37.0], 0.0), [None; 2]);
    assert!(near(doc.origin(0), [4.0, 237.0]));
}

#[test]
fn order_changes_keep_the_selection_on_its_elements() {
    let e = |x: f32| element(Anchor::TopLeft, [x, 0.0]);
    let xs =
        |doc: &Document| -> Vec<f32> { doc.elements().iter().map(|e| e.position[0]).collect() };
    let mut doc = document(vec![e(0.0), e(1.0), e(2.0), e(3.0)]);
    doc.select(2, false);
    doc.select(0, true);
    doc.bring_to_front();
    assert_eq!(xs(&doc), [1.0, 3.0, 0.0, 2.0]);
    assert!(doc.is_selected(2) && doc.is_selected(3));
    doc.send_to_back();
    assert_eq!(xs(&doc), [0.0, 2.0, 1.0, 3.0]);
    doc.reorder(3, 0);
    assert_eq!(xs(&doc), [3.0, 0.0, 2.0, 1.0]);
    doc.delete();
    assert_eq!(xs(&doc), [3.0, 1.0]);
    assert!(doc.selected().is_empty());
    doc.undo();
    assert_eq!(xs(&doc).len(), 4);
}

#[test]
fn copies_go_on_top_and_new_elements_in_the_middle() {
    let mut doc = document(vec![element(Anchor::TopLeft, [5.0, 6.0])]);
    assert!(!doc.can_paste());
    doc.select(0, false);
    doc.duplicate();
    assert_eq!(doc.elements().len(), 2);
    assert_eq!(doc.elements()[1], doc.elements()[0]);
    assert_eq!(doc.selected(), [1]);
    doc.cut();
    assert_eq!(doc.elements().len(), 1);
    doc.paste();
    assert_eq!(doc.elements().len(), 2);
    doc.add(element(Anchor::BottomLeft, [1.0, 1.0]));
    assert!(near(doc.origin(2), [640.0, 480.0]));
    assert!(!doc.is_fixed(2));
}

#[test]
fn an_attached_element_stays_when_it_is_moved_or_loses_its_target() {
    let mut follower = element(Anchor::TopLeft, [-5.0, 0.0]);
    follower.component = ComponentKind::SongProgress;
    follower.attach = Some(Attach {
        to: ComponentKind::Score,
        point: Anchor::CentreLeft,
    });
    let layout = vec![element(Anchor::TopRight, [0.0, 0.0]), follower];
    let mut doc = document(layout.clone());
    assert!(near(doc.origin(1), [300.0, 200.0]));
    doc.select(0, false);
    doc.delete();
    assert!(doc.elements()[0].attach.is_none());
    assert!(near(doc.origin(0), [300.0, 200.0]));
    doc.undo();
    assert_eq!(doc.elements(), layout);
    draw(&mut doc);
    doc.select(1, false);
    doc.begin_drag();
    doc.drag_move([10.0, 0.0], 0.0);
    doc.end_drag();
    assert!(doc.elements()[1].attach.is_none());
    assert!(near(doc.origin(1), [310.0, 200.0]));
}

#[test]
fn undo_knows_what_was_saved_and_keeps_fifty_states() {
    let mut doc = document(vec![element(Anchor::TopLeft, [0.0, 0.0])]);
    doc.select(0, false);
    assert!(!doc.is_changed());
    doc.nudge([1.0, 0.0]);
    assert!(doc.is_changed());
    doc.mark_saved();
    doc.nudge([1.0, 0.0]);
    doc.undo();
    assert!(!doc.is_changed());
    assert_eq!(doc.elements()[0].position, [1.0, 0.0]);
    // Another way from here: the state ahead goes.
    doc.nudge([0.0, 1.0]);
    assert!(!doc.can_redo() && doc.is_changed());
    // Nothing changed is no step.
    doc.set_alpha(1.0);
    doc.undo();
    assert!(!doc.is_changed());
    for _ in 0..60 {
        doc.nudge([1.0, 0.0]);
    }
    let mut steps = 0;
    while doc.can_undo() {
        doc.undo();
        steps += 1;
    }
    assert_eq!(steps, MAX_STATES - 1);
    // The saved state is long gone.
    assert!(doc.is_changed());
}

#[test]
fn properties_and_numbers_apply_to_the_whole_selection() {
    let mut mirrored = element(Anchor::TopLeft, [0.0, 0.0]);
    mirrored.scale = [-1.0, 1.0];
    let mut doc = document(vec![element(Anchor::TopLeft, [0.0, 0.0]), mirrored]);
    doc.select_all();
    doc.set_scale(2.0);
    doc.set_property("font_family", Some(&Value::from("inter")));
    assert_eq!(doc.elements()[0].scale, [2.0, 2.0]);
    assert_eq!(doc.elements()[1].scale, [-2.0, 2.0]);
    assert!(
        doc.elements()
            .iter()
            .all(|e| e.properties["font_family"] == "inter")
    );
    doc.set_property("font_family", None);
    assert!(doc.elements().iter().all(|e| e.properties.is_empty()));
    doc.set_visible(1, false);
    assert!(!doc.elements()[1].visible);
}

#[test]
fn ids_stay_with_their_elements_through_reordering_and_undo() {
    let canvas = Canvas {
        width: 640.0,
        height: 480.0,
        game_scale: 1.0,
    };
    let element = |x| LayoutElement::new(ComponentKind::Score, Anchor::TopLeft, [x, 0.0]);
    // Two alike elements are still two.
    let mut doc = Document::new(vec![element(0.0), element(0.0)], canvas);
    doc.reorder(0, 1);
    assert_eq!([doc.id(0), doc.id(1)], [1, 0]);
    assert!(doc.is_changed());
    doc.undo();
    assert_eq!([doc.id(0), doc.id(1)], [0, 1]);
}

#[test]
fn align_lines_the_boxes_up_and_an_edit_is_one_step() {
    let canvas = Canvas {
        width: 640.0,
        height: 480.0,
        game_scale: 1.0,
    };
    let element = |x, y| LayoutElement::new(ComponentKind::Score, Anchor::TopLeft, [x, y]);
    let mut doc = Document::new(vec![element(10.0, 10.0), element(100.0, 60.0)], canvas);
    for i in 0..2 {
        doc.set_drawn(
            i,
            Drawn {
                size: [50.0, 20.0],
                origin: [0.0, 0.0],
            },
        );
    }
    doc.select_all();
    for (to, expect) in [
        (Align::Left, [10.0, 10.0]),
        (Align::Right, [100.0, 100.0]),
        (Align::Centre, [55.0, 55.0]),
    ] {
        doc.align(to);
        assert_eq!([doc.bounds(0).x, doc.bounds(1).x], expect, "{to:?}");
        doc.undo();
    }
    for (to, expect) in [
        (Align::Top, [10.0, 10.0]),
        (Align::Bottom, [60.0, 60.0]),
        (Align::Middle, [35.0, 35.0]),
    ] {
        doc.align(to);
        assert_eq!([doc.bounds(0).y, doc.bounds(1).y], expect, "{to:?}");
        doc.undo();
    }
    doc.begin_edit();
    doc.set_alpha(0.5);
    doc.set_alpha(0.25);
    doc.end_edit();
    doc.undo();
    assert_eq!(doc.elements()[0].alpha, 1.0);
    assert!(!doc.can_undo());
}

#[test]
fn a_save_only_gives_the_folders_it_made() {
    let mut doc = document(vec![element(Anchor::TopLeft, [10.0, 10.0]); 2]);
    let ids = doc.ids().to_vec();
    doc.set_sprite(ids[0], Some("score".to_owned()));
    // Taken away, saved and undone: the player's folder is back.
    doc.set_sprite(ids[0], None);
    let sent = doc.elements().to_vec();
    let mut written = sent.clone();
    written[1].sprite = Some("score-2".to_owned());
    // Chosen while the save was under way.
    doc.set_sprite(ids[0], Some("score-3".to_owned()));
    doc.mark_saved_as(&sent, &ids, &written);
    let folders = |doc: &Document| [0, 1].map(|i| doc.elements()[i].sprite.clone());
    let own = Some("score-2".to_owned());
    assert!(doc.is_changed());
    assert_eq!(folders(&doc), [Some("score-3".to_owned()), own.clone()]);
    doc.undo();
    assert!(!doc.is_changed());
    assert_eq!(folders(&doc), [None, own.clone()]);
    doc.undo();
    assert_eq!(folders(&doc), [Some("score".to_owned()), own]);
}

#[test]
fn an_attached_elements_place_is_known_once_its_target_is_drawn() {
    let mut attached = element(Anchor::TopLeft, [0.0, 4.0]);
    attached.component = ComponentKind::Accuracy;
    attached.attach = Some(Attach {
        to: ComponentKind::Score,
        point: Anchor::BottomLeft,
    });
    let score = element(Anchor::TopLeft, [10.0, 10.0]);
    let mut doc = Document::new(vec![score, attached], CANVAS);
    assert!(!doc.places_known());
    draw(&mut doc);
    assert!(doc.places_known());
}
