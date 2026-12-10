//! The draw side of a [`LinkTile`](super::button::LinkTile): icon, title and hint on a plate.

use std::sync::Arc;

use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::button::{ButtonIcon, ButtonLayout, LinkTile, colours_of_tile};
use super::focus::push_focus_ring;
use super::{Look, draw};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::settings_screen::icons::push_icon;
use crate::theme::{Theme, faded};

/// How much smaller than the title the hint is.
const HINT_SHARE: f32 = 0.85;

pub struct LinkTileView {
    theme: Theme,
    type_setter: Typesetter,
    scale: f32,
    width: f32,
    icon: ButtonIcon,
    glyph: Line,
    title: Line,
    hint: Line,
}

impl std::fmt::Debug for LinkTileView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinkTileView")
            .field("title", &self.title.text)
            .finish_non_exhaustive()
    }
}

impl LinkTileView {
    /// `title` and `hint` are localised. Lays the texts out once: call it off the hot paths.
    pub fn new(
        registry: Arc<FontRegistry>,
        theme: Theme,
        icon: ButtonIcon,
        title: &str,
        hint: &str,
    ) -> LinkTileView {
        let glyph = match icon {
            ButtonIcon::Char(c) => Line::new(&c.to_string()),
            ButtonIcon::Msdf(_) => Line::new(""),
        };
        let mut view = LinkTileView {
            type_setter: Typesetter::new(registry, theme.font_weight),
            scale: 1.0,
            width: f32::INFINITY,
            icon,
            glyph,
            title: Line::new(title),
            hint: Line::new(hint),
            theme,
        };
        view.lay_out();
        view
    }

    pub fn set_theme(&mut self, theme: &Theme) {
        self.theme = *theme;
    }

    fn lay_out(&mut self) {
        let face = self.theme.caption_face(self.scale);
        let mut small = face;
        small.size *= HINT_SHARE;
        self.type_setter
            .lay_out_ellipsis(&mut self.title, face, self.width, 1);
        self.type_setter
            .lay_out_ellipsis(&mut self.hint, small, self.width, 1);
        if matches!(self.icon, ButtonIcon::Char(_)) {
            let big = crate::menu::view::Face {
                size: self.theme.link_tile_icon * self.scale,
                ..face
            };
            self.type_setter.lay_out_face(&mut self.glyph, big);
        }
    }

    /// Asks `glyphs` for every glyph the tile shows. Returns how many are not ready yet.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        [&self.title, &self.hint, &self.glyph]
            .into_iter()
            .flat_map(|line| line.layout.glyphs())
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
            .count()
    }

    /// Writes the tile into `shapes` and its texts into `text`. Allocation-free once warm.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        tile: &LinkTile,
        layout: &ButtonLayout,
        opacity: f32,
        white: AtlasRegion,
    ) {
        let s = layout.scale;
        let pad = self.theme.widget_pad * s;
        let icon_side = self.theme.link_tile_icon * s;
        let width = (layout.bounds.width - 3.0 * pad - icon_side).max(0.0);
        if layout.scale != self.scale || width != self.width {
            self.scale = layout.scale;
            self.width = width;
            self.lay_out();
        }
        let theme = &self.theme;
        let button = &tile.button;
        let (fill, ink) = colours_of_tile(theme, button);
        let b = layout.bounds;
        draw(
            shapes,
            white,
            &b,
            faded(fill, opacity),
            Look::Round,
            theme,
            s,
        );
        if button.is_focused() {
            push_focus_ring(shapes, white, &b, theme, s);
        }
        let icon_rect = Rect {
            x: b.x + pad,
            y: b.y + (b.height - icon_side) / 2.0,
            width: icon_side,
            height: icon_side,
        };
        let primary = faded(theme.primary_light, opacity);
        match self.icon {
            ButtonIcon::Msdf(icon) => {
                push_icon(text, glyphs, &icon_rect, 1.0, primary, icon, theme)
            }
            ButtonIcon::Char(_) => {
                let position = [
                    icon_rect.x,
                    icon_rect.y + (icon_side - self.glyph.layout.height()) / 2.0,
                ];
                crate::text::push_text(text, &self.glyph.layout, position, primary, glyphs, theme);
            }
        }
        let x = icon_rect.x + icon_side + pad;
        let block = self.title.layout.height() + self.hint.layout.height();
        let y = b.y + (b.height - block) / 2.0;
        crate::text::push_text(
            text,
            &self.title.layout,
            [x, y],
            faded(ink, opacity),
            glyphs,
            theme,
        );
        crate::text::push_text(
            text,
            &self.hint.layout,
            [x, y + self.title.layout.height()],
            faded(theme.disabled_text, opacity),
            glyphs,
            theme,
        );
    }
}
