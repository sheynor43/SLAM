//! The text an input method (IME) is composing, shown at the caret of the field that has
//! the keys (ADR-0315): for Chinese pinyin, the letters typed so far; for Japanese, the
//! kana and kanji not committed yet. The method's own composition window stays closed, and
//! its list of candidates opens next to this plate.

use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_text::{FontRegistry, GlyphCache};

use super::{Look, draw};
use crate::menu::Rect;
use crate::menu::view::{Face, Line, Typesetter};
use crate::theme::{Theme, faded};

/// The most bytes of a composition kept; an input method's composition is a few words.
pub const COMPOSITION_CAPACITY: usize = 192;

/// Where the caret of the field that has the keys is, in the pixels of the screen's area:
/// the field's box, the caret's x, the size of the field's text and its fill (the
/// composition covers the field's text after the caret with it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caret {
    pub field: Rect,
    pub x: f32,
    pub font_size: f32,
    pub surface: Color,
}

impl Default for Caret {
    fn default() -> Self {
        Caret {
            field: Rect::default(),
            x: 0.0,
            font_size: 0.0,
            surface: Color::rgb(0.0, 0.0, 0.0),
        }
    }
}

/// A fixed buffer of composed text. Does not allocate.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ComposedText {
    bytes: [u8; COMPOSITION_CAPACITY],
    len: u8,
}

impl Default for ComposedText {
    fn default() -> Self {
        ComposedText {
            bytes: [0; COMPOSITION_CAPACITY],
            len: 0,
        }
    }
}

impl std::fmt::Debug for ComposedText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("ComposedText").field(&self.as_str()).finish()
    }
}

impl ComposedText {
    pub fn as_str(&self) -> &str {
        // SAFETY: `push` copies whole characters of a `&str`.
        unsafe { std::str::from_utf8_unchecked(&self.bytes[..usize::from(self.len)]) }
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    /// Appends the characters of `text` that fit.
    pub fn push(&mut self, text: &str) {
        for c in text.chars() {
            let at = usize::from(self.len);
            let n = c.len_utf8();
            if at + n > COMPOSITION_CAPACITY.min(usize::from(u8::MAX)) {
                return;
            }
            c.encode_utf8(&mut self.bytes[at..at + n]);
            self.len += n as u8;
        }
    }
}

/// The composition being typed, assembled from the input method's pieces on the update
/// thread. Does not allocate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Composition {
    shown: ComposedText,
    /// The cursor in `shown`, in characters.
    cursor: u16,
    /// The pieces of the composition coming in.
    coming: ComposedText,
}

impl Composition {
    /// Takes a piece of the composition: `first` starts it anew, `last` shows it with the
    /// cursor at character `cursor`.
    pub fn take(&mut self, text: &str, first: bool, last: bool, cursor: u16) {
        if first {
            self.coming.clear();
        }
        self.coming.push(text);
        if last {
            self.shown = self.coming;
            self.cursor = cursor.min(self.shown.as_str().chars().count() as u16);
        }
    }

    /// Whether a composition is being typed: the keys are the input method's then.
    pub fn is_active(&self) -> bool {
        !self.shown.as_str().is_empty()
    }

    /// Forgets the composition (the text was typed, or the field lost the keys).
    pub fn clear(&mut self) {
        *self = Composition::default();
    }

    pub fn text(&self) -> &str {
        self.shown.as_str()
    }

    /// The cursor, in characters.
    pub fn cursor(&self) -> u16 {
        self.cursor
    }
}

/// What the draw thread shows: the composition and where.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CompositionFrame {
    pub composition: Composition,
    /// The caret of the field that has the keys, in the area's pixels; `None`: nothing
    /// shows.
    pub caret: Option<Caret>,
}

/// The band behind the composition: the theme's main colour at this opacity, as a lighter
/// kin of the selection's band.
const BAND_ALPHA: f32 = 0.22;
/// The underline's thickness and its gap under the text, reference pixels.
const UNDERLINE: f32 = 2.0;
const UNDERLINE_GAP: f32 = 1.0;
/// The band's corner radius, reference pixels, as the selection's.
const BAND_RADIUS: f32 = 3.0;

/// The draw side: the composed text set in the field itself from the caret on, in the
/// field's font and colour, on a band of the main colour with an underline of it, and the
/// field's caret inside it, as a selection and the caret look in SLAM's fields.
pub struct CompositionView {
    theme: Theme,
    type_setter: Typesetter,
    text: Line,
    before_cursor: Line,
    /// The text, cursor and size laid out.
    laid: Option<(ComposedText, u16, u32)>,
}

impl std::fmt::Debug for CompositionView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompositionView")
            .field("text", &self.text.text)
            .finish_non_exhaustive()
    }
}

impl CompositionView {
    pub fn new(registry: Arc<FontRegistry>, theme: Theme) -> CompositionView {
        CompositionView {
            type_setter: Typesetter::new(registry, theme.font_weight),
            text: Line::with_capacity(COMPOSITION_CAPACITY, 1),
            before_cursor: Line::with_capacity(COMPOSITION_CAPACITY, 1),
            laid: None,
            theme,
        }
    }

    pub fn set_theme(&mut self, theme: &Theme) {
        self.theme = *theme;
        self.laid = None;
    }

    fn lay_out(&mut self, composition: &Composition, size: f32) {
        let key = (composition.shown, composition.cursor, size.to_bits());
        if self.laid == Some(key) {
            return;
        }
        self.laid = Some(key);
        let text = composition.text();
        self.text.text.clear();
        self.text.text.push_str(text);
        let end = text
            .char_indices()
            .nth(usize::from(composition.cursor))
            .map_or(text.len(), |(at, _)| at);
        self.before_cursor.text.clear();
        self.before_cursor.text.push_str(&text[..end]);
        let face = Face {
            size,
            weight: self.theme.font_weight,
            width: slam_text::NORMAL_WIDTH,
        };
        self.type_setter.lay_out_face(&mut self.text, face);
        self.type_setter.lay_out_face(&mut self.before_cursor, face);
    }

    /// Writes the composition while one shows. `width` and `height` are the area's, in
    /// pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        frame: &CompositionFrame,
        width: f32,
        height: f32,
        white: AtlasRegion,
    ) {
        let Some(caret) = frame.caret.filter(|_| frame.composition.is_active()) else {
            return;
        };
        let theme = self.theme;
        let scale = theme.scale(height);
        self.lay_out(&frame.composition, caret.font_size.max(1.0));
        let text_w = self.text.layout.width();
        let text_h = self.text.layout.height();
        // From the caret on, kept inside the window; centred in the field as its text.
        let x = caret.x.min(width - text_w).max(0.0);
        let y = caret.field.y + (caret.field.height - text_h) / 2.0;
        let band = Rect {
            x: x - scale,
            y,
            width: text_w + 2.0 * scale,
            height: text_h,
        };
        // The field's own text after the caret goes under the composition.
        draw(
            shapes,
            white,
            &band,
            caret.surface,
            Look::Radius(BAND_RADIUS),
            &theme,
            scale,
        );
        draw(
            shapes,
            white,
            &band,
            faded(theme.primary, BAND_ALPHA),
            Look::Radius(BAND_RADIUS),
            &theme,
            scale,
        );
        crate::text::push_text(text, &self.text.layout, [x, y], theme.text, glyphs, &theme);
        // The underline input methods mark a composition with, in the main colour.
        let under = (UNDERLINE * scale).max(1.0);
        draw(
            shapes,
            white,
            &Rect {
                x,
                y: y + text_h + UNDERLINE_GAP * scale - under,
                width: text_w,
                height: under,
            },
            theme.primary,
            Look::Pill,
            &theme,
            scale,
        );
        // The field's caret, at the composition's cursor.
        crate::typing::push_caret(
            shapes,
            white,
            x + self.before_cursor.layout.width(),
            y + text_h / 2.0,
            text_h.max(theme.caption_size * scale),
            1.0,
            &theme,
            scale,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_make_the_composition_and_an_empty_one_ends_it() {
        let mut c = Composition::default();
        assert!(!c.is_active());
        c.take("ce'shi", true, false, 0);
        // Not shown until the last piece.
        assert!(!c.is_active());
        c.take("'sou'suo", false, true, 14);
        assert_eq!(c.text(), "ce'shi'sou'suo");
        assert_eq!(c.cursor(), 14);
        c.take("测试", true, true, 9);
        assert_eq!(c.text(), "测试");
        // The cursor stays inside the text.
        assert_eq!(c.cursor(), 2);
        c.take("", true, true, 0);
        assert!(!c.is_active());
    }

    #[test]
    fn a_long_composition_is_cut_at_a_whole_character() {
        let mut c = Composition::default();
        let long = "测".repeat(COMPOSITION_CAPACITY);
        c.take(&long, true, true, 0);
        assert!(c.text().len() <= COMPOSITION_CAPACITY);
        assert!(c.text().chars().all(|ch| ch == '测'));
    }
}
