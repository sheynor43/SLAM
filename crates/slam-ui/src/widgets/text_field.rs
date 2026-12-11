//! A single-line text field (ADR-0210): an optional leading icon, a placeholder, a caret,
//! and an error state with a line of text under the field.
//!
//! The text is a fixed-capacity buffer ([`SearchQuery`]), so typing never allocates. Text
//! wider than the field is cut with an ellipsis; the caret then sits after the cut text.

use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::SpriteBatch;
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::button::ButtonIcon;
use super::focus::push_focus_ring;
use super::{Look, draw};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::settings_screen::icons::push_icon;
use crate::song_select::filter::{QUERY_CAPACITY, SearchQuery};
use crate::theme::{Theme, faded};
use crate::typing::{TypeFeedback, push_caret};

/// What a text field understands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextFieldInput {
    /// A typed character; control characters are ignored.
    Type(char),
    /// Backspace.
    Erase,
    /// Ctrl+Backspace.
    EraseWord,
    /// Empties the field.
    Clear,
    /// Primary button pressed: inside focuses the field, outside drops the focus.
    PointerPress { x: f32, y: f32 },
    /// Enter: submits a focused field, focuses an unfocused one.
    Activate,
    /// Escape: drops the focus.
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFieldAction {
    /// The text changed.
    Changed,
    /// Enter was pressed in the focused field.
    Submitted,
}

/// Where a text field is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextFieldLayout {
    pub bounds: Rect,
    /// The leading icon's square (empty width without an icon).
    pub icon: Rect,
    /// Where the text goes (left aligned, vertically centred).
    pub text: Rect,
    /// Where the error line goes: under the field.
    pub error: Rect,
    pub scale: f32,
}

impl TextFieldLayout {
    pub fn new(bounds: Rect, has_icon: bool, theme: &Theme, scale: f32) -> TextFieldLayout {
        let pad = theme.widget_pad * scale;
        let side = if has_icon {
            theme.caption_size * scale * 1.3
        } else {
            0.0
        };
        let icon = Rect {
            x: bounds.x + pad,
            y: bounds.y + (bounds.height - side) / 2.0,
            width: side,
            height: side,
        };
        let left = if has_icon {
            icon.x + side + pad / 2.0
        } else {
            bounds.x + pad
        };
        TextFieldLayout {
            bounds,
            icon,
            text: Rect {
                x: left,
                y: bounds.y,
                width: (bounds.x + bounds.width - pad - left).max(0.0),
                height: bounds.height,
            },
            error: Rect {
                x: bounds.x + pad,
                y: bounds.y + bounds.height + theme.text_field_error_gap * scale,
                width: (bounds.width - 2.0 * pad).max(0.0),
                height: theme.caption_size * scale * 1.4,
            },
            scale,
        }
    }
}

/// A text field's state on the update thread. Does not allocate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextField {
    text: SearchQuery,
    focused: bool,
    error: bool,
    /// The whole text is selected: typing replaces it, erasing empties it.
    selected: bool,
}

impl TextField {
    pub fn new() -> TextField {
        TextField::default()
    }

    /// The text, cut to the capacity.
    pub fn with_text(mut self, text: &str) -> TextField {
        self.set_text(text);
        self
    }

    pub fn text(&self) -> &str {
        self.text.as_str()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Replaces the text without reporting an action.
    pub fn set_text(&mut self, text: &str) {
        self.selected = false;
        self.text.clear();
        for c in text.chars().filter(|c| !c.is_control()) {
            if !self.text.push(c) {
                break;
            }
        }
    }

    /// Selects the whole text (a rename starts with the old name selected).
    pub fn select_all(&mut self) {
        self.selected = !self.text.is_empty();
    }

    pub fn is_selected(&self) -> bool {
        self.selected
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    pub fn is_error(&self) -> bool {
        self.error
    }

    /// Marks the text as invalid: an error outline and, if the view has one, its error line.
    pub fn set_error(&mut self, error: bool) {
        self.error = error;
    }

    fn changed(&self, did: bool) -> Option<TextFieldAction> {
        did.then_some(TextFieldAction::Changed)
    }

    /// Applies `input`. Keys act only on a focused field.
    pub fn input(
        &mut self,
        input: TextFieldInput,
        layout: &TextFieldLayout,
    ) -> Option<TextFieldAction> {
        if let TextFieldInput::PointerPress { x, y } = input {
            self.focused = layout.bounds.contains(x, y);
            return None;
        }
        if !self.focused {
            if input == TextFieldInput::Activate {
                self.focused = true;
            }
            return None;
        }
        let selected = std::mem::take(&mut self.selected);
        match input {
            TextFieldInput::Type(c) if !c.is_control() => {
                if selected {
                    self.text.clear();
                }
                let did = self.text.push(c);
                self.changed(did)
            }
            TextFieldInput::Type(_) | TextFieldInput::PointerPress { .. } => {
                self.selected = selected;
                None
            }
            TextFieldInput::Erase | TextFieldInput::EraseWord if selected => {
                self.text.clear();
                Some(TextFieldAction::Changed)
            }
            TextFieldInput::Erase => {
                let did = self.text.pop();
                self.changed(did)
            }
            TextFieldInput::EraseWord => {
                let did = self.text.pop_word();
                self.changed(did)
            }
            TextFieldInput::Clear => {
                let did = !self.text.is_empty();
                self.text.clear();
                self.changed(did)
            }
            TextFieldInput::Activate => {
                self.selected = selected;
                Some(TextFieldAction::Submitted)
            }
            TextFieldInput::Back => {
                self.focused = false;
                None
            }
        }
    }
}

/// The draw side of a [`TextField`].
pub struct TextFieldView {
    theme: Theme,
    type_setter: Typesetter,
    scale: f32,
    width: f32,
    icon: Option<ButtonIcon>,
    glyph: Line,
    placeholder: Line,
    line: Line,
    error: Line,
    shown: SearchQuery,
    feedback: TypeFeedback,
    was_focused: bool,
    error_width: f32,
}

impl std::fmt::Debug for TextFieldView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextFieldView")
            .field("placeholder", &self.placeholder.text)
            .finish_non_exhaustive()
    }
}

impl TextFieldView {
    /// `placeholder` is localised and shown while the field is empty. Lays the texts out
    /// once: call it off the hot paths.
    pub fn new(
        registry: Arc<FontRegistry>,
        theme: Theme,
        placeholder: &str,
        icon: Option<ButtonIcon>,
    ) -> TextFieldView {
        let mut line = Line::new("");
        line.text.reserve(QUERY_CAPACITY);
        let glyph = match icon {
            Some(ButtonIcon::Char(c)) => Line::new(&c.to_string()),
            _ => Line::new(""),
        };
        let mut view = TextFieldView {
            type_setter: Typesetter::new(registry, theme.font_weight),
            scale: 1.0,
            width: f32::INFINITY,
            icon,
            glyph,
            placeholder: Line::new(placeholder),
            line,
            error: Line::new(""),
            shown: SearchQuery::default(),
            feedback: TypeFeedback::new(),
            was_focused: false,
            error_width: f32::INFINITY,
            theme,
        };
        view.lay_out();
        view
    }

    /// Sets the error line's text (localised); empty shows none. Off the hot paths.
    pub fn set_error_text(&mut self, text: &str) {
        self.error.text.clear();
        self.error.text.push_str(text);
        self.lay_out_error();
    }

    pub fn set_theme(&mut self, theme: &Theme) {
        self.theme = *theme;
    }

    fn lay_out_error(&mut self) {
        let face = self.theme.caption_face(self.scale * 0.9);
        self.type_setter
            .lay_out_ellipsis(&mut self.error, face, self.error_width, 1);
    }

    fn lay_out(&mut self) {
        let face = self.theme.caption_face(self.scale);
        self.type_setter
            .lay_out_ellipsis(&mut self.placeholder, face, self.width, 1);
        self.lay_out_text();
        if matches!(self.icon, Some(ButtonIcon::Char(_))) {
            self.type_setter.lay_out_face(&mut self.glyph, face);
        }
        self.lay_out_error();
    }

    fn lay_out_text(&mut self) {
        self.line.text.clear();
        self.line.text.push_str(self.shown.as_str());
        let face = self.theme.caption_face(self.scale);
        self.type_setter
            .lay_out_ellipsis(&mut self.line, face, self.width, 1);
    }

    /// Asks `glyphs` for every glyph the field shows now. Returns how many are not ready.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        [&self.placeholder, &self.line, &self.glyph, &self.error]
            .into_iter()
            .flat_map(|line| line.layout.glyphs())
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
            .count()
    }

    /// Writes the field into `shapes` and its texts into `text`. Allocation-free once warm
    /// (typing included, up to the capacity) and once the batches have room.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        field: &TextField,
        layout: &TextFieldLayout,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        let error_width = layout.error.width;
        if layout.scale != self.scale
            || layout.text.width != self.width
            || error_width != self.error_width
        {
            self.scale = layout.scale;
            self.width = layout.text.width;
            self.error_width = error_width;
            self.lay_out();
        }
        if self.shown != field.text {
            self.shown = field.text;
            self.lay_out_text();
        }
        if field.focused && !self.was_focused {
            self.feedback.reset(now_ns);
        }
        self.was_focused = field.focused;
        self.feedback.observe(field.text(), now_ns);
        let theme = &self.theme;
        let s = layout.scale;
        let b = layout.bounds;
        draw(
            shapes,
            white,
            &b,
            faded(theme.bg[2], opacity),
            Look::Round,
            theme,
            s,
        );
        if field.error {
            shapes.push_shape(&Shape {
                radius: theme.button_radius * s,
                outline: theme.outline_width * s,
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [b.x, b.y],
                    [b.width, b.height],
                    faded(theme.error, opacity),
                )
            });
        }
        if field.focused {
            push_focus_ring(shapes, white, &b, theme, s, opacity);
        }
        let muted = faded(theme.disabled_text, opacity);
        match self.icon {
            Some(ButtonIcon::Msdf(icon)) => {
                push_icon(text, glyphs, &layout.icon, 1.0, muted, icon, theme);
            }
            Some(ButtonIcon::Char(_)) => {
                let position = [
                    layout.icon.x,
                    b.y + (b.height - self.glyph.layout.height()) / 2.0,
                ];
                crate::text::push_text(text, &self.glyph.layout, position, muted, glyphs, theme);
            }
            None => {}
        }
        let empty = field.is_empty();
        let shown = if empty { &self.placeholder } else { &self.line };
        let ink = if empty {
            muted
        } else {
            faded(theme.text, opacity)
        };
        let y = b.y + (b.height - shown.layout.height()) / 2.0;
        if field.selected && !empty {
            let pad = s;
            draw(
                shapes,
                white,
                &Rect {
                    x: layout.text.x - pad,
                    y,
                    width: self.line.layout.width() + 2.0 * pad,
                    height: shown.layout.height(),
                },
                faded(theme.highlight, opacity * 0.45),
                Look::Radius(3.0),
                theme,
                s,
            );
        }
        crate::text::push_text(text, &shown.layout, [layout.text.x, y], ink, glyphs, theme);
        if field.focused {
            let alpha = self.feedback.caret_alpha(now_ns, theme, true);
            if alpha > 0.0 {
                let x = layout.text.x + if empty { 0.0 } else { self.line.layout.width() };
                push_caret(
                    shapes,
                    white,
                    x + s,
                    b.y + b.height / 2.0,
                    self.line.layout.height().max(theme.caption_size * s),
                    opacity * alpha,
                    theme,
                    s,
                );
            }
        }
        if field.error && !self.error.text.is_empty() {
            let colour: Color = faded(theme.error, opacity);
            crate::text::push_text(
                text,
                &self.error.layout,
                [layout.error.x, layout.error.y],
                colour,
                glyphs,
                theme,
            );
        }
    }
}
