//! The highlight behind a search's words: it follows the glyphs the layout placed, line by
//! line, wherever a wrapped text breaks.

use std::sync::Arc;

use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_text::FontRegistry;

use super::view::{find_ci, push_marks};
use crate::menu::Rect;
use crate::menu::view::{Face, Line, Typesetter};

const SIZE: f32 = 20.0;

fn face(ts: &Typesetter) -> Face {
    Face {
        size: SIZE,
        weight: ts.weight(),
        width: slam_text::NORMAL_WIDTH,
    }
}

/// The boxes (left, top, right, bottom) of the highlights `push_marks` made.
fn boxes(line: &Line, rect: &Rect, marks: &[(u16, u16)]) -> Vec<[f32; 4]> {
    let mut shapes = ShapeBatch::new();
    let white = AtlasRegion {
        texture: slam_render::textures::TextureId(0),
        origin: slam_render::hal::Origin::new(0, 0),
        size: slam_render::Extent::new(1, 1),
        uv: slam_render::atlas::UvRect::FULL,
    };
    push_marks(
        &mut shapes,
        white,
        line,
        rect,
        marks,
        slam_render::Color::WHITE,
        1.0,
    );
    shapes
        .vertices()
        .chunks(4)
        .map(|q| {
            let xs = q.iter().map(|v| v.position[0]);
            let ys = q.iter().map(|v| v.position[1]);
            [
                xs.clone().fold(f32::MAX, f32::min),
                ys.clone().fold(f32::MAX, f32::min),
                xs.fold(f32::MIN, f32::max),
                ys.fold(f32::MIN, f32::max),
            ]
        })
        .collect()
}

fn width_of(ts: &mut Typesetter, text: &str) -> f32 {
    let mut line = Line::new(text);
    let f = face(ts);
    ts.lay_out_face(&mut line, f);
    line.layout.width()
}

fn check(text: &str, word: &str, room: f32) {
    let mut ts = Typesetter::new(Arc::new(FontRegistry::with_builtin()), 400);
    let mut line = Line::new(text);
    let f = face(&ts);
    ts.lay_out_ellipsis(&mut line, f, room, 3);
    let lines = line.layout.lines().len();
    assert!(lines >= 2, "the text wraps ({lines} lines)");
    let rect = Rect {
        x: 100.0,
        y: 40.0,
        width: room,
        height: line.layout.height() + 10.0,
    };
    let mark = find_ci(text, word).expect("the word is there");
    let found = boxes(&line, &rect, &[mark]);
    assert_eq!(found.len(), 1, "one band for a word on one line");
    // The quads reach a pixel past their edge for the anti-aliasing.
    let [left, top, right, bottom] = [
        found[0][0] + 1.0,
        found[0][1] + 1.0,
        found[0][2] - 1.0,
        found[0][3] - 1.0,
    ];
    // The word's own width, with the pad at each end.
    let want = width_of(&mut ts, &text[usize::from(mark.0)..usize::from(mark.1)]);
    assert!(
        (right - left - want - 3.0).abs() < 3.0,
        "band {} for a word {want} wide",
        right - left
    );
    // One line tall, on the line that holds the word.
    let line_height = line.layout.height() / lines as f32;
    assert!((bottom - top - line_height).abs() < 0.01);
    let text_top = rect.y + (rect.height - line.layout.height()) / 2.0;
    let which = ((top - text_top) / line_height).round() as usize;
    let l = &line.layout.lines()[which];
    assert!(
        l.text.start <= usize::from(mark.0) && usize::from(mark.1) <= l.text.end,
        "the band is on the line {which} that holds bytes {mark:?}"
    );
    // Inside the text's width, from the left edge.
    assert!(left >= rect.x - 2.0 && right <= rect.x + room + 2.0);
}

#[test]
fn a_word_on_the_second_line_is_lit_on_the_second_line() {
    check(
        "Minimise SLAM when switching to another app",
        "another",
        230.0,
    );
}

#[test]
fn a_word_on_the_first_line_is_lit_on_the_first_line() {
    check("Minimise SLAM when switching to another app", "slam", 230.0);
}

#[test]
fn russian_text_is_lit_where_its_letters_are() {
    check(
        "Сворачивать SLAM при переключении на другое приложение",
        "переключении",
        230.0,
    );
}

#[test]
fn a_word_split_by_the_wrap_is_lit_on_both_lines() {
    let mut ts = Typesetter::new(Arc::new(FontRegistry::with_builtin()), 400);
    let text = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let mut line = Line::new(text);
    let f = face(&ts);
    ts.lay_out_ellipsis(&mut line, f, 150.0, 3);
    let rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 150.0,
        height: line.layout.height(),
    };
    let found = boxes(&line, &rect, &[(0, 40)]);
    assert!(found.len() >= 2, "a band per line it reaches");
    for pair in found.windows(2) {
        assert!(pair[1][1] > pair[0][1], "lower lines have lower bands");
    }
}
