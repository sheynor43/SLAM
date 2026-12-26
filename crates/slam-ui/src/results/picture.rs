//! The results screen drawn small for a layout: on the layouts screen and on the editor's
//! canvas (ADR-0301). A sample play fills it; the parts stand where the layout puts them,
//! at rest, without the entrance.

use std::sync::Arc;

use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::{Affine, SpriteBatch};
use slam_text::{FontRegistry, GlyphCache};

use super::ResultsData;
use super::board::{Entrance, ResultsDetail};
use super::board_view::{BoardLabels, BoardMotion, BoardView};
use super::images::ImageFrames;
use super::parts::{BoardLayout, Part};
use super::pen::Pen;
use crate::hud_layout::LayoutElement;
use crate::menu::Rect;
use crate::screen::Stage;
use crate::theme::{Theme, faded};

/// Draws a picture itself, in place of a texture: into the rectangle given, at the opacity
/// given; for the row given, or the large picture with `None` (ADR-0301).
pub type Painter<'a> =
    dyn FnMut(&mut ShapeBatch, &mut SpriteBatch, &mut GlyphCache, Rect, f32, Option<usize>) + 'a;

/// The play the picture shows.
#[derive(Clone, Debug)]
pub struct Sample {
    pub data: ResultsData,
    pub detail: ResultsDetail,
}

/// Draws a layout's results screen into a rectangle.
pub struct BoardPicture {
    view: BoardView,
    theme: Theme,
}

impl std::fmt::Debug for BoardPicture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BoardPicture").finish_non_exhaustive()
    }
}

impl BoardPicture {
    pub fn new(registry: Arc<FontRegistry>, theme: Theme, labels: BoardLabels) -> BoardPicture {
        BoardPicture {
            view: BoardView::new(registry, theme, labels),
            theme,
        }
    }

    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.view.set_theme(theme);
    }

    /// Takes another interface scale (ADR-0230). Nothing when it is the one in force.
    pub fn set_ui_scale(&mut self, ui_scale: f32) {
        if self.theme.set_ui_scale(ui_scale) {
            self.view.set_theme(self.theme);
        }
    }

    pub fn set_labels(&mut self, labels: BoardLabels) {
        self.view.set_labels(labels);
    }

    /// Starts the glyphs the picture still needs and returns how many are pending.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        self.view.request_glyphs(glyphs)
    }

    /// The parts of `section` in a window the size of `rect`.
    pub fn layout(&self, section: &[LayoutElement], rect: &Rect) -> BoardLayout {
        BoardLayout::from_section(section, rect.width, rect.height, &self.theme)
    }

    /// Writes `section` showing `sample` into `rect`, cut to it, at `alpha`.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        white: AtlasRegion,
        rect: &Rect,
        section: &[LayoutElement],
        sample: &Sample,
        images: &ImageFrames,
        alpha: f32,
    ) {
        if alpha <= 0.0 || rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        let layout = self.layout(section, rect);
        let first = (shapes.len(), text.len());
        self.view.push(
            shapes,
            text,
            glyphs,
            white,
            &layout,
            &sample.data,
            &sample.data.header,
            Some(&sample.detail),
            &Entrance::DONE,
            &BoardMotion::default(),
            0.0,
            alpha,
            Stage::Rest,
            images,
        );
        let map = Affine::about([0.0, 0.0], 1.0, 0.0, [rect.x, rect.y]);
        shapes.transform_from(first.0, &map, [1.0; 4]);
        text.transform_from(first.1, &map, [1.0; 4]);
        let (right, bottom) = (rect.x + rect.width, rect.y + rect.height);
        shapes.clip_x_from(first.0, rect.x, right);
        shapes.clip_y_from(first.0, rect.y, bottom);
        text.clip_x_from(first.1, rect.x, right);
        text.clip_y_from(first.1, rect.y, bottom);
    }

    /// Writes only the boxes of the parts of `section` into `rect`: a thumbnail that needs no
    /// texts.
    #[allow(clippy::too_many_arguments)]
    pub fn push_boxes(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        white: AtlasRegion,
        rect: &Rect,
        section: &[LayoutElement],
        alpha: f32,
    ) {
        if alpha <= 0.0 || rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        let layout = self.layout(section, rect);
        let theme = self.theme;
        let first = shapes.len();
        let mut pen = Pen {
            shapes,
            text,
            glyphs,
            white,
            theme: &theme,
            s: layout.scale,
            alpha,
            clip: None,
        };
        for placed in layout.parts() {
            let at = pen.shapes.len();
            let fill = match placed.part {
                Part::Footer => faded(theme.text, 0.3),
                _ if placed.card => faded(theme.text, 0.16),
                _ => faded(theme.primary, 0.55),
            };
            pen.alpha = alpha * placed.alpha;
            pen.rect(&placed.own(), fill, 18.0);
            pen.shapes.transform_from(at, &placed.map, [1.0; 4]);
        }
        let map = Affine::about([0.0, 0.0], 1.0, 0.0, [rect.x, rect.y]);
        shapes.transform_from(first, &map, [1.0; 4]);
        shapes.clip_x_from(first, rect.x, rect.x + rect.width);
        shapes.clip_y_from(first, rect.y, rect.y + rect.height);
    }
}

#[cfg(test)]
mod tests;
