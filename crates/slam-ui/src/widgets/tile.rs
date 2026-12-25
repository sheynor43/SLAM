//! The draw side of a [`LinkTile`](super::button::LinkTile): icon, title and hint on a plate.

use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::SpriteBatch;
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::button::{Button, ButtonIcon, ButtonKind, ButtonLayout, LinkTile, colours_of_tile};
use super::{Look, draw};
use crate::anim::{Towards, ease_out_cubic};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::settings_screen::icons::push_icon;
use crate::theme::{SETTINGS_ICON_RADIUS, SETTINGS_TILE_RADIUS, Theme, faded};

/// The accent's share in the square behind the icon, and the glyph's size in the square.
const ICON_TINT: f32 = 0.2;
const ICON_SHARE: f32 = 0.56;

pub struct LinkTileView {
    theme: Theme,
    type_setter: Typesetter,
    scale: f32,
    width: f32,
    icon: ButtonIcon,
    glyph: Line,
    title: Line,
    hint: Line,
    /// How far the hover has come: the fill fades to its hovered colour.
    hover: Towards,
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
            hover: Towards::rest(0.0, 0),
            theme,
        };
        view.lay_out();
        view
    }

    pub fn set_theme(&mut self, theme: &Theme) {
        self.theme = *theme;
    }

    fn lay_out(&mut self) {
        let face = self
            .theme
            .heading_face(self.theme.widget_text_size * self.scale);
        let small = self.theme.note_face(self.scale);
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

    fn fit_text(&mut self, tile_width: f32, scale: f32) {
        let pad = self.theme.widget_pad * scale;
        let icon_side = self.theme.link_tile_icon * scale;
        let width = (tile_width - icon_side - 3.0 * pad).max(0.0);
        if scale != self.scale || width != self.width {
            self.scale = scale;
            self.width = width;
            self.lay_out();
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
        now_ns: u64,
    ) {
        let s = layout.scale;
        let pad = self.theme.widget_pad * s;
        let icon_side = self.theme.link_tile_icon * s;
        self.fit_text(layout.bounds.width, s);
        let theme = &self.theme;
        let button = &tile.button;
        let fade = Theme::ns(theme.control_slide_ms / 2.0);
        self.hover.aim(
            f32::from(u8::from(button.is_hovered())),
            now_ns,
            fade,
            ease_out_cubic,
        );
        let hover = self.hover.at(now_ns, fade, ease_out_cubic);
        let (hot, ink) = colours_of_tile(theme, button);
        let fill = if button.is_hovered() || hover > 0.0 {
            let idle = colours_of_tile(theme, &Button::new(ButtonKind::Normal)).0;
            Color::mix(idle, hot, hover)
        } else {
            hot
        };
        let b = layout.bounds;
        draw(
            shapes,
            white,
            &b,
            faded(fill, opacity),
            Look::Radius(SETTINGS_TILE_RADIUS),
            theme,
            s,
        );
        if button.is_focused() || button.is_hovered() {
            // The accent's outline on the tile, inside its edge.
            shapes.push_shape(&Shape {
                radius: SETTINGS_TILE_RADIUS * s,
                outline: (theme.focus_ring_width * s).max(1.0),
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [b.x, b.y],
                    [b.width, b.height],
                    faded(theme.control_accent, opacity),
                )
            });
        }
        let icon_rect = Rect {
            x: b.x + pad,
            y: b.y + (b.height - icon_side) / 2.0,
            width: icon_side,
            height: icon_side,
        };
        // The icon in a small rounded square tinted with the accent.
        draw(
            shapes,
            white,
            &icon_rect,
            faded(
                Color {
                    a: ICON_TINT,
                    ..theme.control_accent
                },
                opacity,
            ),
            Look::Radius(SETTINGS_ICON_RADIUS),
            theme,
            s,
        );
        let primary = faded(theme.primary_light, opacity);
        let glyph_rect = Rect {
            x: icon_rect.x + icon_side * (1.0 - ICON_SHARE) / 2.0,
            y: icon_rect.y + icon_side * (1.0 - ICON_SHARE) / 2.0,
            width: icon_side * ICON_SHARE,
            height: icon_side * ICON_SHARE,
        };
        match self.icon {
            ButtonIcon::Msdf(icon) => {
                push_icon(text, glyphs, &glyph_rect, 1.0, primary, icon, theme)
            }
            ButtonIcon::Char(_) => {
                let position = [
                    glyph_rect.x,
                    glyph_rect.y + (glyph_rect.height - self.glyph.layout.height()) / 2.0,
                ];
                crate::text::push_text(text, &self.glyph.layout, position, primary, glyphs, theme);
            }
        }
        let x = icon_rect.x + icon_side + pad;
        let text_height = self.title.layout.height() + self.hint.layout.height();
        let y = b.y + (b.height - text_height) / 2.0;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Localizer;
    use crate::settings_screen::{TILE_CELLS, panel::panel_layout};

    #[test]
    fn feedback_text_fits_on_one_line_in_both_languages() {
        let localizer = Localizer::builtin().unwrap();
        let fonts = Arc::new(FontRegistry::with_builtin());
        for language in ["en", "ru"] {
            localizer.set_language(language).unwrap();
            for (row, (title_key, hint_key, icon)) in [
                (
                    "settings-feedback-bug-button",
                    "settings-feedback-bug-subtitle",
                    slam_text::Icon::Bug,
                ),
                (
                    "settings-feedback-feature-button",
                    "settings-feedback-feature-subtitle",
                    slam_text::Icon::Mods,
                ),
                (
                    "settings-feedback-home-button",
                    "settings-feedback-home-subtitle",
                    slam_text::Icon::Branch,
                ),
                (
                    "settings-feedback-support-button",
                    "settings-feedback-support-subtitle",
                    slam_text::Icon::Heart,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let title = localizer.format(title_key, None);
                let hint = localizer.format(hint_key, None);
                for (width, height) in [(1280.0, 720.0), (1920.0, 1080.0)] {
                    for menu_scale in [0.8, 1.0, 1.25] {
                        let menu = Theme::default().with_ui_scale(menu_scale);
                        let layout = panel_layout(width, height, &menu);
                        let theme = menu.settings();
                        let tile = layout.tile(row * usize::from(TILE_CELLS));
                        let mut view = LinkTileView::new(
                            Arc::clone(&fonts),
                            theme,
                            ButtonIcon::Msdf(icon),
                            &title,
                            &hint,
                        );
                        view.fit_text(tile.width, layout.scale);

                        let text_height = view.title.layout.height() + view.hint.layout.height();
                        assert!(text_height <= tile.height, "{title} at {menu_scale}");
                        assert!(theme.link_tile_icon * layout.scale <= tile.height);
                        for line in [&view.title, &view.hint] {
                            assert_eq!(line.layout.lines().len(), 1);
                            assert_eq!(
                                line.layout.lines()[0].text.end,
                                line.text.len(),
                                "{} at {width} × {height}, scale {menu_scale}",
                                line.text
                            );
                            assert!(line.layout.width() <= view.width);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn narrow_tile_ellipsizes_each_line() {
        let mut view = LinkTileView::new(
            Arc::new(FontRegistry::with_builtin()),
            Theme::default().settings(),
            ButtonIcon::Msdf(slam_text::Icon::Bug),
            "Report a bug",
            "Opens an issue to fill in",
        );
        view.fit_text(110.0, 1.0);

        for line in [&view.title, &view.hint] {
            assert_eq!(line.layout.lines().len(), 1);
            let cut = line.layout.lines()[0].text.end;
            assert!(cut < line.text.len());
            assert!(
                line.layout
                    .glyphs()
                    .iter()
                    .any(|g| g.cluster as usize == cut)
            );
            assert!(line.layout.width() <= view.width);
        }
    }
}
