//! The draw side of a number field across the card (ADR-0321): the number at the left of a box
//! as high as a dropdown's, its unit dim at the right, and under it the key hints while it is
//! typed or what is wrong with it. The state is a [`NumberGrid`] of one field.

use std::fmt::Write as _;
use std::sync::Arc;

use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::SpriteBatch;
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::super::tablet::NumberGrid;
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::theme::{Theme, faded};
use crate::widgets::edit_line::{EditLineView, follow};
use crate::widgets::{Look, draw, push_focus_ring, push_left, push_right};

/// The localised texts of a number field.
#[derive(Clone, Debug, Default)]
pub struct FieldTexts {
    /// While typing, the key hints: a key and what it does, over and over.
    pub hints: Vec<String>,
    /// A number out of range: "From 30 to 8000".
    pub error: String,
}

/// The digits a number can show, asked for up front.
const DIGITS: &str = "0123456789";

/// How the field is drawn in a frame.
pub(super) struct FieldPose {
    /// The box, and the room under it for the hints or the error.
    pub bounds: Rect,
    pub below: Rect,
    pub scale: f32,
    pub hover: bool,
    pub focused: bool,
    pub opacity: f32,
}

pub(super) struct FieldView {
    setter: Typesetter,
    unit: Line,
    number: Line,
    error: Line,
    digits: Line,
    keys: Vec<Line>,
    actions: Vec<Line>,
    laid: Option<(f32, f32)>,
    edit_line: EditLineView,
    /// Where the typed text is scrolled to, pixels.
    edit_scroll: f32,
}

impl FieldView {
    pub(super) fn new(
        registry: Arc<FontRegistry>,
        theme: &Theme,
        unit: &str,
        texts: &FieldTexts,
    ) -> Self {
        let mut number = Line::new("");
        number.text.reserve(16);
        FieldView {
            setter: Typesetter::new(registry, theme.font_weight),
            unit: Line::new(unit.trim_start()),
            number,
            error: Line::new(&texts.error),
            digits: Line::new(DIGITS),
            keys: texts
                .hints
                .iter()
                .step_by(2)
                .map(|t| Line::new(t))
                .collect(),
            actions: texts
                .hints
                .iter()
                .skip(1)
                .step_by(2)
                .map(|t| Line::new(t))
                .collect(),
            laid: None,
            edit_line: EditLineView::new(),
            edit_scroll: 0.0,
        }
    }

    fn lay_out(&mut self, theme: &Theme, width: f32, scale: f32) {
        if self.laid == Some((scale, width)) {
            return;
        }
        self.laid = Some((scale, width));
        let caption = theme.caption_face(scale);
        let note = theme.note_face(scale);
        self.setter.lay_out_face(&mut self.unit, caption);
        self.setter.lay_out_face(&mut self.digits, caption);
        if !self.number.text.is_empty() {
            self.setter.lay_out_face(&mut self.number, caption);
        }
        self.setter.lay_out_wrapped(&mut self.error, note, width);
        for line in self.keys.iter_mut().chain(&mut self.actions) {
            self.setter.lay_out_face(line, note);
        }
    }

    pub(super) fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        [&self.unit, &self.number, &self.error, &self.digits]
            .into_iter()
            .chain(&self.keys)
            .chain(&self.actions)
            .flat_map(|line| line.layout.glyphs())
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
            .count()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        theme: &Theme,
        field: &NumberGrid,
        hints: bool,
        at: &FieldPose,
        white: AtlasRegion,
    ) {
        let FieldPose {
            bounds,
            below,
            scale: s,
            hover,
            focused,
            opacity,
        } = *at;
        self.lay_out(theme, bounds.width, s);
        let face = theme.caption_face(s);
        let shown = field.values[0] as u32;
        let mut number = [0_u8; 10];
        let written = {
            let mut rest = &mut number[..];
            // Ten digits hold any u32.
            let _ = std::io::Write::write_fmt(&mut rest, format_args!("{shown}"));
            10 - rest.len()
        };
        // Digits are ASCII.
        let number = std::str::from_utf8(&number[..written]).unwrap_or("");
        if self.number.text != number {
            self.number.text.clear();
            let _ = self.number.text.write_str(number);
            self.setter.lay_out_face(&mut self.number, face);
        }
        let fill = if hover {
            theme.button_hover_fill
        } else {
            theme.button_fill
        };
        draw(
            shapes,
            white,
            &bounds,
            faded(fill, opacity),
            Look::Round,
            theme,
            s,
        );
        let edit = field.edit();
        if field.is_invalid() {
            shapes.push_shape(&Shape {
                radius: theme.button_radius * s,
                outline: theme.outline_width * s,
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [bounds.x, bounds.y],
                    [bounds.width, bounds.height],
                    faded(theme.error, opacity),
                )
            });
        }
        if edit.is_some() || focused {
            push_focus_ring(shapes, white, &bounds, theme, s, opacity);
        }
        let pad = theme.widget_pad * s;
        push_right(
            text,
            &self.unit,
            &bounds,
            pad,
            faded(theme.disabled_text, opacity),
            glyphs,
            theme,
        );
        let Some(edit) = edit else {
            push_left(
                text,
                &self.number,
                &bounds,
                pad,
                faded(theme.text, opacity),
                glyphs,
                theme,
            );
            return;
        };
        // The typed text in a window that stops before the unit.
        self.edit_line.sync(&mut self.setter, face, edit.as_str());
        let window = Rect {
            x: bounds.x + pad,
            width: (bounds.width - 3.0 * pad - self.unit.layout.width()).max(0.0),
            ..bounds
        };
        let stops = self.edit_line.stops();
        self.edit_scroll = follow(
            self.edit_scroll,
            stops.x(edit.selection().head()),
            stops.width(),
            window.width,
            2.0 * s,
        );
        let y = bounds.y + (bounds.height - self.edit_line.line.layout.height()) / 2.0;
        self.edit_line.push(
            shapes,
            text,
            glyphs,
            white,
            theme,
            &window,
            y,
            self.edit_scroll,
            edit.selection(),
            faded(theme.text, opacity),
            Some(1.0),
            opacity,
            s,
        );
        if field.is_invalid() {
            let line = Rect {
                height: self.error.layout.height(),
                ..below
            };
            push_left(
                text,
                &self.error,
                &line,
                0.0,
                faded(theme.error, opacity),
                glyphs,
                theme,
            );
        } else if hints {
            // The keys on plates, as every hint row has them.
            let small = pad / 2.0;
            let mut x = below.x;
            for (key, what) in self.keys.iter().zip(&self.actions) {
                let plate = Rect {
                    x,
                    y: below.y,
                    width: key.layout.width() + 2.0 * small,
                    height: key.layout.height() + small,
                };
                let fill = faded(theme.bg[3], opacity);
                draw(shapes, white, &plate, fill, Look::Round, theme, s);
                push_left(
                    text,
                    key,
                    &plate,
                    small,
                    faded(theme.text, opacity),
                    glyphs,
                    theme,
                );
                x += plate.width + small;
                let label = Rect {
                    x,
                    width: what.layout.width(),
                    ..plate
                };
                push_left(
                    text,
                    what,
                    &label,
                    0.0,
                    faded(theme.disabled_text, opacity),
                    glyphs,
                    theme,
                );
                x += label.width + pad;
            }
        }
    }
}
