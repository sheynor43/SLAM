//! A badge (ADR-0210): a small uppercase label on a tinted plate, such as "RESTART".

use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::{Look, draw};
use crate::menu::Rect;
use crate::menu::view::{Face, Line, Typesetter};
use crate::theme::{Theme, faded};

/// What a badge says, and so its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeKind {
    /// Needs a restart: the warning colour.
    Restart,
    /// Not finished: the info colour.
    Experimental,
    /// Advised: the success colour.
    Recommended,
    /// Not available here: the error colour.
    Unsupported,
    /// Added lately: the scheme's colour.
    New,
}

impl BadgeKind {
    /// The badge's colour in `theme`: its text; the plate is the same at low alpha.
    pub fn colour(self, theme: &Theme) -> Color {
        match self {
            BadgeKind::Restart => theme.warning,
            BadgeKind::Experimental => theme.info,
            BadgeKind::Recommended => theme.success,
            BadgeKind::Unsupported => theme.error,
            BadgeKind::New => theme.primary_light,
        }
    }
}

pub struct BadgeView {
    theme: Theme,
    type_setter: Typesetter,
    scale: f32,
    kind: BadgeKind,
    line: Line,
}

impl std::fmt::Debug for BadgeView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BadgeView")
            .field("text", &self.line.text)
            .finish_non_exhaustive()
    }
}

impl BadgeView {
    /// `text` is localised; it is uppercased here, once. Off the hot paths.
    pub fn new(
        registry: Arc<FontRegistry>,
        theme: Theme,
        kind: BadgeKind,
        text: &str,
    ) -> BadgeView {
        let mut view = BadgeView {
            type_setter: Typesetter::new(registry, theme.font_weight),
            scale: 1.0,
            kind,
            line: Line::new(&text.to_uppercase()),
            theme,
        };
        view.lay_out();
        view
    }

    pub fn kind(&self) -> BadgeKind {
        self.kind
    }

    /// The text as shown.
    pub fn text(&self) -> &str {
        &self.line.text
    }

    pub fn set_theme(&mut self, theme: &Theme) {
        self.theme = *theme;
    }

    fn lay_out(&mut self) {
        let face = Face {
            size: self.theme.badge_text_size * self.scale,
            weight: crate::theme::typography::CAPS,
            width: self.theme.caption_width,
        };
        self.type_setter.lay_out_face(&mut self.line, face);
    }

    /// The badge's size at `scale`: its text and padding. Lays out again only when the
    /// scale changed.
    pub fn size(&mut self, scale: f32) -> [f32; 2] {
        if scale != self.scale {
            self.scale = scale;
            self.lay_out();
        }
        let pad = self.theme.badge_pad * scale;
        [
            self.line.layout.width() + 2.0 * pad,
            self.line.layout.height() + pad,
        ]
    }

    /// Asks `glyphs` for the badge's glyphs. Returns how many are not ready yet.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        self.line
            .layout
            .glyphs()
            .iter()
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
            .count()
    }

    /// Draws the badge with its top left at `x`, `y`. Allocation-free once warm.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        x: f32,
        y: f32,
        scale: f32,
        opacity: f32,
        white: AtlasRegion,
    ) {
        self.push_flashing(shapes, text, glyphs, x, y, scale, opacity, 0.0, white);
    }

    /// [`BadgeView::push`] with a glow of `flash` (0 to 1) round it, for a badge that calls
    /// for attention; none with the effects off.
    #[allow(clippy::too_many_arguments)]
    pub fn push_flashing(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        x: f32,
        y: f32,
        scale: f32,
        opacity: f32,
        flash: f32,
        white: AtlasRegion,
    ) {
        let [width, height] = self.size(scale);
        let theme = &self.theme;
        let rect = Rect {
            x,
            y,
            width,
            height,
        };
        let colour = self.kind.colour(theme);
        let plate = Color {
            a: theme.badge_plate_alpha,
            ..colour
        };
        if flash > 0.0 && theme.effects {
            shapes.push_shape(&slam_render::shape::Shape {
                radius: theme.button_radius * scale,
                glow: theme.glow_width * scale * flash,
                ..slam_render::shape::Shape::new(
                    white.texture,
                    white.uv,
                    [rect.x, rect.y],
                    [rect.width, rect.height],
                    faded(colour, opacity * flash),
                )
            });
        }
        draw(
            shapes,
            white,
            &rect,
            faded(plate, opacity),
            Look::Round,
            theme,
            scale,
        );
        let position = [
            x + (width - self.line.layout.width()) / 2.0,
            y + (height - self.line.layout.height()) / 2.0,
        ];
        crate::text::push_text(
            text,
            &self.line.layout,
            position,
            faded(colour, opacity),
            glyphs,
            theme,
        );
    }
}
