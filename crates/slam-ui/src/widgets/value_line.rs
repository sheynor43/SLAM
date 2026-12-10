//! A computed value under a control (ADR-0210): a muted single line such as
//! "≈ 12.3 ms latency".

use std::sync::Arc;

use slam_render::sprite::SpriteBatch;
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::TEXT_CAPACITY;
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::theme::{Theme, faded};

pub struct ValueLineView {
    theme: Theme,
    type_setter: Typesetter,
    scale: f32,
    prefix: String,
    suffix: String,
    value: String,
    line: Line,
    dirty: bool,
}

impl std::fmt::Debug for ValueLineView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ValueLineView")
            .field("text", &self.line.text)
            .finish_non_exhaustive()
    }
}

impl ValueLineView {
    /// The line reads `prefix`, the value, `suffix` (both localised, spaces included as
    /// wanted). Off the hot paths.
    pub fn new(
        registry: Arc<FontRegistry>,
        theme: Theme,
        prefix: &str,
        suffix: &str,
    ) -> ValueLineView {
        let mut line = Line::new("");
        line.text.reserve(TEXT_CAPACITY);
        let mut view = ValueLineView {
            type_setter: Typesetter::new(registry, theme.font_weight),
            scale: 1.0,
            prefix: prefix.to_owned(),
            suffix: suffix.to_owned(),
            value: String::with_capacity(TEXT_CAPACITY),
            line,
            dirty: true,
            theme,
        };
        view.update_text();
        view
    }

    pub fn set_theme(&mut self, theme: &Theme) {
        self.theme = *theme;
        self.dirty = true;
    }

    /// The line's text as shown.
    pub fn text(&self) -> &str {
        &self.line.text
    }

    /// Sets the value text; the line is formatted and laid out again only if it differs
    /// from the last. Returns whether it did. Allocation-free while the text fits the
    /// capacity reserved.
    pub fn set_value(&mut self, value: &str) -> bool {
        if self.value == value && !self.line.text.is_empty() {
            return false;
        }
        self.value.clear();
        self.value.push_str(value);
        self.dirty = true;
        self.update_text();
        true
    }

    fn update_text(&mut self) {
        self.line.text.clear();
        self.line.text.push_str(&self.prefix);
        self.line.text.push_str(&self.value);
        self.line.text.push_str(&self.suffix);
        let face = self.theme.caption_face(self.scale * 0.9);
        self.type_setter.lay_out_face(&mut self.line, face);
        self.dirty = false;
    }

    /// Asks `glyphs` for the line's glyphs. Returns how many are not ready yet.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        self.line
            .layout
            .glyphs()
            .iter()
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
            .count()
    }

    /// Draws the line in `rect`, left aligned and vertically centred. Allocation-free once
    /// warm.
    pub fn push(
        &mut self,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        rect: &Rect,
        scale: f32,
        opacity: f32,
    ) {
        if scale != self.scale || self.dirty {
            self.scale = scale;
            self.update_text();
        }
        let position = [
            rect.x,
            rect.y + (rect.height - self.line.layout.height()) / 2.0,
        ];
        crate::text::push_text(
            text,
            &self.line.layout,
            position,
            faded(self.theme.disabled_text, opacity),
            glyphs,
            &self.theme,
        );
    }
}
