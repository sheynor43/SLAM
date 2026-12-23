//! The geometry and drawing of an edited single line of text: where each character boundary
//! lies ([`Stops`]), which part of a long line shows (the scroll that keeps the caret in
//! view), the selection's band, the caret, and the text cut to the field's inner window.
//!
//! The update thread measures [`Stops`] (to place the caret by the pointer and to scroll);
//! the draw side measures the same way, so both agree on every pixel.

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_text::{Clip, GlyphCache};

use super::edit::Selection;
use super::{Look, draw};
use crate::menu::Rect;
use crate::menu::view::{Face, Line, Typesetter};
use crate::song_select::filter::QUERY_CAPACITY;
use crate::theme::{Theme, faded};

/// How strong the band behind selected text is: a plain light wash, not the accent.
const SELECTION_ALPHA: f32 = 0.24;

/// How many boundaries a line has at most: one per byte and the end.
pub const MAX_STOPS: usize = QUERY_CAPACITY + 1;

/// The x of every character boundary of a text, from the text's left edge, by byte offset
/// (an offset inside a character holds the one before it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stops {
    x: [f32; MAX_STOPS],
    len: u8,
}

impl Default for Stops {
    fn default() -> Stops {
        Stops {
            x: [0.0; MAX_STOPS],
            len: 0,
        }
    }
}

impl Stops {
    /// Stops of `text` with every character `advance` wide: what a screen without fonts
    /// (tests) measures with.
    pub fn fixed(text: &str, advance: f32) -> Stops {
        let mut stops = Stops {
            len: text.len().min(MAX_STOPS - 1) as u8,
            ..Stops::default()
        };
        let mut count = 0.0;
        for (i, c) in text.char_indices() {
            for slot in stops.x.iter_mut().skip(i).take(c.len_utf8()) {
                *slot = count * advance;
            }
            count += 1.0;
        }
        stops.x[usize::from(stops.len)] = count * advance;
        stops
    }

    /// The x of the boundary at byte `offset`.
    pub fn x(&self, offset: usize) -> f32 {
        self.x[offset.min(usize::from(self.len))]
    }

    /// The text's width.
    pub fn width(&self) -> f32 {
        self.x(usize::from(self.len))
    }

    /// The byte offset of the boundary of `text` nearest to `x`.
    pub fn offset_at(&self, text: &str, x: f32) -> usize {
        let mut best = (0, f32::INFINITY);
        for at in text
            .char_indices()
            .map(|(i, _)| i)
            .chain(std::iter::once(text.len()))
        {
            let d = (self.x(at) - x).abs();
            if d < best.1 {
                best = (at, d);
            }
        }
        best.0
    }
}

/// Lays `line` out as `text` in `face` and reads the stops from the glyphs. The line has a
/// sentinel after the text so that the end (and trailing spaces) have a pen position.
pub(crate) fn measure(
    type_setter: &mut Typesetter,
    probe: &mut Line,
    face: Face,
    text: &str,
    out: &mut Stops,
) {
    probe.text.clear();
    probe.text.push_str(text);
    probe.text.push('|');
    type_setter.lay_out_face(probe, face);
    let glyphs = probe.layout.glyphs();
    out.len = text.len().min(MAX_STOPS - 1) as u8;
    let mut next = 0;
    let mut at = 0.0;
    for (i, c) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')))
        .take_while(|(i, _)| *i < MAX_STOPS)
    {
        while next < glyphs.len() && (glyphs[next].cluster as usize) < i {
            next += 1;
        }
        if let Some(g) = glyphs.get(next) {
            at = g.x;
        }
        let width = if i == text.len() { 1 } else { c.len_utf8() };
        for slot in out.x.iter_mut().skip(i).take(width) {
            *slot = at;
        }
    }
}

/// The scroll that keeps `caret_x` (from the text's left edge) inside a window of `inner`
/// pixels, moving `scroll` the least: past either edge the text follows the caret, with
/// `margin` of room. A text that fits does not scroll.
pub fn follow(scroll: f32, caret_x: f32, text_width: f32, inner: f32, margin: f32) -> f32 {
    let max = (text_width + margin - inner).max(0.0);
    let mut scroll = scroll.clamp(0.0, max);
    if caret_x - scroll > inner - margin {
        scroll = caret_x - inner + margin;
    }
    if caret_x - scroll < margin.min(caret_x) {
        scroll = caret_x - margin.min(caret_x);
    }
    scroll.clamp(0.0, max)
}

/// The draw side of an edited line.
pub(crate) struct EditLineView {
    pub(crate) line: Line,
    probe: Line,
    stops: Stops,
    seen_face: Option<Face>,
}

impl EditLineView {
    pub(crate) fn new() -> EditLineView {
        let mut line = Line::new("");
        line.text.reserve(QUERY_CAPACITY);
        let mut probe = Line::new("");
        probe.text.reserve(QUERY_CAPACITY + 1);
        EditLineView {
            line,
            probe,
            stops: Stops::default(),
            seen_face: None,
        }
    }

    /// Lays the text out when it or the face changed; the first call allocates.
    pub(crate) fn sync(&mut self, type_setter: &mut Typesetter, face: Face, text: &str) {
        if self.seen_face == Some(face) && self.line.text == text {
            return;
        }
        self.seen_face = Some(face);
        self.line.text.clear();
        self.line.text.push_str(text);
        type_setter.lay_out_face(&mut self.line, face);
        measure(type_setter, &mut self.probe, face, text, &mut self.stops);
    }

    pub(crate) fn stops(&self) -> &Stops {
        &self.stops
    }

    /// Draws the selection band, the text cut to `window` (the field's inner rectangle,
    /// the line starting at its left edge less `scroll`) and, with `caret` an opacity, the
    /// caret. `y` is the line's top.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push(
        &self,
        shapes: &mut ShapeBatch,
        sprites: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        white: AtlasRegion,
        theme: &Theme,
        window: &Rect,
        y: f32,
        scroll: f32,
        selection: &Selection,
        ink: Color,
        caret: Option<f32>,
        opacity: f32,
        scale: f32,
    ) {
        let height = self.line.layout.height();
        let origin = window.x - scroll;
        let (from, to) = selection.range();
        if from != to {
            let (a, b) = (origin + self.stops.x(from), origin + self.stops.x(to));
            let (a, b) = (a.max(window.x), b.min(window.x + window.width));
            if b > a {
                draw(
                    shapes,
                    white,
                    &Rect {
                        x: a,
                        y,
                        width: b - a,
                        height,
                    },
                    faded(theme.text, SELECTION_ALPHA * opacity),
                    Look::Radius(3.0),
                    theme,
                    scale,
                );
            }
        }
        if !self.line.text.is_empty() && ink.a > 0.0 {
            // Where the text goes on past the window it fades out over a few pixels, not
            // cut through a letter.
            let soft = 6.0 * scale;
            let clip = Clip {
                left: window.x,
                right: window.x + window.width,
                fade_left: if scroll > 0.5 { soft } else { 0.0 },
                fade_right: if scroll + window.width + 0.5 < self.stops.width() {
                    soft
                } else {
                    0.0
                },
            };
            crate::text::push_text_clipped(
                sprites,
                &self.line.layout,
                [origin, y],
                ink,
                &clip,
                glyphs,
                theme,
            );
        }
        if let Some(alpha) = caret.filter(|a| *a > 0.0) {
            let x = origin + self.stops.x(selection.head());
            // The caret sits one pixel in from the window's edge so that it is not cut.
            let x = x.clamp(window.x + scale, window.x + window.width - scale);
            crate::typing::push_caret(
                shapes,
                white,
                x,
                y + height / 2.0,
                height.max(theme.caption_size * scale),
                opacity * alpha,
                theme,
                scale,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_stops_advance_per_character() {
        let s = Stops::fixed("aжb", 10.0);
        assert_eq!(s.x(0), 0.0);
        assert_eq!(s.x(1), 10.0);
        assert_eq!(s.x(3), 20.0);
        assert_eq!(s.x(4), 30.0);
        assert_eq!(s.width(), 30.0);
        assert_eq!(s.x(99), 30.0, "past the end holds the end");
    }

    #[test]
    fn the_pointer_picks_the_nearest_boundary() {
        let text = "aжb";
        let s = Stops::fixed(text, 10.0);
        assert_eq!(s.offset_at(text, -5.0), 0);
        assert_eq!(s.offset_at(text, 4.0), 0);
        assert_eq!(s.offset_at(text, 6.0), 1);
        assert_eq!(s.offset_at(text, 16.0), 3);
        assert_eq!(s.offset_at(text, 500.0), 4);
        assert_eq!(Stops::fixed("", 10.0).offset_at("", 7.0), 0);
    }

    #[test]
    fn the_scroll_keeps_the_caret_in_view() {
        // A text that fits does not scroll.
        assert_eq!(follow(0.0, 50.0, 50.0, 100.0, 2.0), 0.0);
        // A caret past the right edge pulls the text left.
        let s = follow(0.0, 150.0, 150.0, 100.0, 2.0);
        assert_eq!(s, 52.0);
        // Moving back inside the window does not move it.
        assert_eq!(follow(s, 100.0, 150.0, 100.0, 2.0), s);
        // Past the left edge pulls it right again.
        assert_eq!(follow(s, 30.0, 150.0, 100.0, 2.0), 28.0);
        // Home shows the start.
        assert_eq!(follow(s, 0.0, 150.0, 100.0, 2.0), 0.0);
        // Deleting text shortens the range.
        assert_eq!(follow(52.0, 20.0, 20.0, 100.0, 2.0), 0.0);
    }
}
