//! Text and icons with the soft shadow of light ink (ADR-0210).
//!
//! Every helper draws the shadow pass first (the whole layout, black, dropped by the
//! theme's offset) and the text pass after it, so the shadow never covers a neighbouring
//! glyph. Dark ink has no shadow ([`Theme::text_shadow`]) and costs one pass. The drop
//! grows with the text: its reference size is the theme's widget text size. Nothing here
//! allocates once the batch has room.

use slam_render::Color;
use slam_render::sprite::SpriteBatch;
use slam_text::{Clip, GlyphCache, Icon, Layout, PositionedGlyph, TextStats};

use crate::theme::Theme;

/// The shadow's colour and offset in pixels for ink of `colour` at `size` pixels (the font
/// size or the icon's side).
fn shadow_of(theme: &Theme, colour: Color, size: f32) -> Option<(Color, [f32; 2])> {
    theme.text_shadow(colour, size / theme.widget_text_size)
}

/// Records `layout` at `position` in `colour`, light ink over its shadow.
pub fn push_text(
    batch: &mut SpriteBatch,
    layout: &Layout,
    position: [f32; 2],
    colour: Color,
    glyphs: &mut GlyphCache,
    theme: &Theme,
) -> TextStats {
    if let Some((shadow, [dx, dy])) = shadow_of(theme, colour, layout.font_size()) {
        slam_text::push_layout(
            batch,
            layout,
            [position[0] + dx, position[1] + dy],
            shadow,
            glyphs,
        );
    }
    slam_text::push_layout(batch, layout, position, colour, glyphs)
}

/// [`push_text`] cut and faded by `clip`.
pub fn push_text_clipped(
    batch: &mut SpriteBatch,
    layout: &Layout,
    position: [f32; 2],
    colour: Color,
    clip: &Clip,
    glyphs: &mut GlyphCache,
    theme: &Theme,
) -> TextStats {
    if let Some((shadow, [dx, dy])) = shadow_of(theme, colour, layout.font_size()) {
        slam_text::push_layout_clipped(
            batch,
            layout,
            [position[0] + dx, position[1] + dy],
            shadow,
            clip,
            glyphs,
        );
    }
    slam_text::push_layout_clipped(batch, layout, position, colour, clip, glyphs)
}

/// [`push_text`] where `style` gives each glyph its colour and offset. `ink` is the
/// colour the glyphs mostly have: it decides whether there is a shadow, whose opacity
/// follows each glyph's own.
pub fn push_text_styled(
    batch: &mut SpriteBatch,
    layout: &Layout,
    position: [f32; 2],
    ink: Color,
    glyphs: &mut GlyphCache,
    theme: &Theme,
    style: impl Fn(&PositionedGlyph) -> (Color, [f32; 2]),
) -> TextStats {
    if let Some((_, [dx, dy])) = shadow_of(theme, ink, layout.font_size()) {
        slam_text::push_layout_styled(batch, layout, position, glyphs, |g| {
            let (colour, shift) = style(g);
            let shadow = theme
                .text_shadow(colour, layout.font_size() / theme.widget_text_size)
                .map_or(Color::TRANSPARENT, |(shadow, _)| shadow);
            (shadow, [shift[0] + dx, shift[1] + dy])
        });
    }
    slam_text::push_layout_styled(batch, layout, position, glyphs, style)
}

/// Records `icon` in a square of `side` pixels at `position`, light ink over its shadow.
pub fn push_icon(
    batch: &mut SpriteBatch,
    glyphs: &mut GlyphCache,
    icon: Icon,
    position: [f32; 2],
    side: f32,
    colour: Color,
    theme: &Theme,
) -> TextStats {
    if let Some((shadow, [dx, dy])) = shadow_of(theme, colour, side) {
        slam_text::push_icon(
            batch,
            glyphs,
            icon,
            [position[0] + dx, position[1] + dy],
            side,
            shadow,
        );
    }
    slam_text::push_icon(batch, glyphs, icon, position, side, colour)
}
