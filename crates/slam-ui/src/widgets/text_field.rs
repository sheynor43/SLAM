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
use super::edit::{EditKey, Selection};
use super::edit_line::{EditLineView, Stops, follow};
use super::focus::push_focus_ring;
use super::{Look, draw};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::settings_screen::icons::push_icon;
use crate::song_select::filter::SearchQuery;
use crate::theme::{Theme, faded};
use crate::typing::TypeFeedback;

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
    /// Delete, the arrows, selecting, placing the caret.
    Edit(EditKey),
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
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextField {
    text: SearchQuery,
    focused: bool,
    error: bool,
    /// The caret and the selection: typing replaces the selected text.
    sel: Selection,
    /// How far the text is scrolled left, pixels; kept by [`TextField::follow_caret`].
    scroll: f32,
    /// Whoever owns the field keeps `scroll` ([`TextField::follow_caret`]); else the view
    /// scrolls to the caret on its own.
    managed: bool,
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

    /// Replaces the text without reporting an action; the caret goes to its end.
    pub fn set_text(&mut self, text: &str) {
        self.text.clear();
        for c in text.chars().filter(|c| !c.is_control()) {
            if !self.text.push(c) {
                break;
            }
        }
        self.sel.to_end(self.text.as_str());
        self.scroll = 0.0;
    }

    /// Selects the whole text (a rename starts with the old name selected).
    pub fn select_all(&mut self) {
        self.sel.select_all(self.text.as_str());
    }

    /// Part of the text is selected.
    pub fn is_selected(&self) -> bool {
        !self.sel.is_empty()
    }

    pub fn selection(&self) -> &Selection {
        &self.sel
    }

    /// The selected text (what Ctrl+C copies).
    pub fn selected_text(&self) -> &str {
        self.sel.selected(self.text.as_str())
    }

    /// The scroll the view draws with when [`TextField::follow_caret`] keeps it.
    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    /// Whether the owner keeps the scroll with [`TextField::follow_caret`].
    pub fn is_managed(&self) -> bool {
        self.managed
    }

    /// Takes over the scroll: the view then draws what [`TextField::follow_caret`] left.
    pub fn manage_scroll(&mut self) {
        self.managed = true;
    }

    /// Scrolls the text the least that shows the caret in a window of `inner` pixels, given
    /// where the text's boundaries lie.
    pub fn follow_caret(&mut self, stops: &Stops, inner: f32, margin: f32) {
        self.scroll = follow(
            self.scroll,
            stops.x(self.sel.head()),
            stops.width(),
            inner,
            margin,
        );
    }

    /// Replaces the selection with `text` (a paste). Control characters are dropped.
    pub fn paste(&mut self, text: &str) -> Option<TextFieldAction> {
        if !self.focused {
            return None;
        }
        let did = self.sel.insert(&mut self.text, text);
        self.changed(did)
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
        self.sel.clamp(self.text.as_str());
        match input {
            TextFieldInput::Type(c) if !c.is_control() => {
                let mut utf8 = [0u8; 4];
                let did = self.sel.insert(&mut self.text, c.encode_utf8(&mut utf8));
                self.changed(did)
            }
            TextFieldInput::Type(_) | TextFieldInput::PointerPress { .. } => None,
            TextFieldInput::Erase => {
                let did = self.sel.erase(&mut self.text, true, false);
                self.changed(did)
            }
            TextFieldInput::EraseWord => {
                let did = self.sel.erase(&mut self.text, true, true);
                self.changed(did)
            }
            TextFieldInput::Edit(key) => {
                let did = key.apply(&mut self.sel, &mut self.text);
                self.changed(did)
            }
            TextFieldInput::Clear => {
                let did = !self.text.is_empty();
                self.text.clear();
                self.sel = Selection::default();
                self.changed(did)
            }
            TextFieldInput::Activate => Some(TextFieldAction::Submitted),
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
    line: EditLineView,
    error: Line,
    feedback: TypeFeedback,
    was_focused: bool,
    error_width: f32,
    /// The scroll of a field nobody else scrolls ([`TextField::is_managed`]).
    own_scroll: f32,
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
            line: EditLineView::new(),
            error: Line::new(""),
            feedback: TypeFeedback::new(),
            was_focused: false,
            error_width: f32::INFINITY,
            own_scroll: 0.0,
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
        if matches!(self.icon, Some(ButtonIcon::Char(_))) {
            self.type_setter.lay_out_face(&mut self.glyph, face);
        }
        self.lay_out_error();
    }

    /// Asks `glyphs` for every glyph the field shows now. Returns how many are not ready.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        [&self.placeholder, &self.line.line, &self.glyph, &self.error]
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
        let face = self.theme.caption_face(self.scale);
        self.line
            .sync(&mut self.type_setter, face, field.text.as_str());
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
        if empty {
            let y = b.y + (b.height - self.placeholder.layout.height()) / 2.0;
            crate::text::push_text(
                text,
                &self.placeholder.layout,
                [layout.text.x, y],
                muted,
                glyphs,
                theme,
            );
        }
        // The text shows through a window of the field's inner width, scrolled to the caret.
        let margin = 2.0 * s;
        let scroll = if field.managed {
            field.scroll
        } else {
            let stops = self.line.stops();
            self.own_scroll = follow(
                self.own_scroll,
                stops.x(field.sel.head()),
                stops.width(),
                layout.text.width,
                margin,
            );
            self.own_scroll
        };
        let y = b.y + (b.height - self.line.line.layout.height()) / 2.0;
        let alpha = field
            .focused
            .then(|| self.feedback.caret_alpha(now_ns, theme, true));
        self.line.push(
            shapes,
            text,
            glyphs,
            white,
            theme,
            &layout.text,
            y,
            scroll,
            &field.sel,
            faded(theme.text, opacity),
            alpha,
            opacity,
            s,
        );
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
