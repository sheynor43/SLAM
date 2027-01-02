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
    /// The editor's pictures of the components (ADR-0313): a view of their own, so that the
    /// canvas's texts are not laid out again for them.
    thumbnails: BoardView,
    theme: Theme,
    /// The built-in layout "SLAM"'s section, as the store gives it: drawn as the results
    /// screen draws that layout, laid out for the window (ADR-0313).
    builtin: Vec<LayoutElement>,
}

impl std::fmt::Debug for BoardPicture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BoardPicture").finish_non_exhaustive()
    }
}

impl BoardPicture {
    pub fn new(registry: Arc<FontRegistry>, theme: Theme, labels: BoardLabels) -> BoardPicture {
        BoardPicture {
            thumbnails: BoardView::new(Arc::clone(&registry), theme, labels.clone()),
            view: BoardView::new(registry, theme, labels),
            theme,
            builtin: super::parts::builtin_section(1920.0, 1080.0, &Theme::default()),
        }
    }

    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.view.set_theme(theme);
        self.thumbnails.set_theme(theme);
    }

    /// Takes another interface scale (ADR-0230). Nothing when it is the one in force.
    pub fn set_ui_scale(&mut self, ui_scale: f32) {
        if self.theme.set_ui_scale(ui_scale) {
            self.view.set_theme(self.theme);
            self.thumbnails.set_theme(self.theme);
        }
    }

    pub fn set_labels(&mut self, labels: BoardLabels) {
        self.thumbnails.set_labels(labels.clone());
        self.view.set_labels(labels);
    }

    /// Starts the glyphs the picture still needs and returns how many are pending.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        self.view.request_glyphs(glyphs) + self.thumbnails.request_glyphs(glyphs)
    }

    /// The editor's picture of `part` showing `sample`, fitted into `rect` (ADR-0313).
    #[allow(clippy::too_many_arguments)]
    pub fn push_thumbnail(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        white: AtlasRegion,
        rect: &Rect,
        part: Part,
        sample: &Sample,
        alpha: f32,
    ) {
        self.thumbnails.push_thumbnail(
            shapes,
            text,
            glyphs,
            white,
            part,
            rect,
            &sample.data,
            &sample.data.header,
            Some(&sample.detail),
            alpha,
        );
    }

    /// The parts of `section` in a window the size of `rect`.
    /// A section of stable's components, drawn here when the skin has no panel, shows
    /// SLAM's parts, as the results screen does then (ADR-0303). The built-in "SLAM" is
    /// laid out for the window as the results screen lays it out, whatever the interface's
    /// scale and the window's shape (ADR-0313).
    pub fn layout(&self, section: &[LayoutElement], rect: &Rect) -> BoardLayout {
        if super::legacy::is_stable_section(section) || section == self.builtin.as_slice() {
            return BoardLayout::new(rect.width, rect.height, &self.theme);
        }
        BoardLayout::from_section(section, rect.width, rect.height, &self.theme)
    }

    /// The editor's canvas: as [`push`](Self::push), but every part stands at its own
    /// coordinates, where the editor's boxes are, also while the section still equals the
    /// built-in one.
    #[allow(clippy::too_many_arguments)]
    pub fn push_edited(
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
        let layout = self.edited_layout(section, rect);
        self.push_laid(
            shapes, text, glyphs, white, rect, &layout, sample, images, alpha,
        );
    }

    /// The parts of `section` as the editor's canvas shows them: at their own coordinates.
    /// A section of stable's components shows SLAM's parts, as in [`layout`](Self::layout).
    fn edited_layout(&self, section: &[LayoutElement], rect: &Rect) -> BoardLayout {
        if super::legacy::is_stable_section(section) {
            return BoardLayout::new(rect.width, rect.height, &self.theme);
        }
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
        let layout = self.layout(section, rect);
        self.push_laid(
            shapes, text, glyphs, white, rect, &layout, sample, images, alpha,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn push_laid(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        white: AtlasRegion,
        rect: &Rect,
        layout: &BoardLayout,
        sample: &Sample,
        images: &ImageFrames,
        alpha: f32,
    ) {
        if alpha <= 0.0 || rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        let first = (shapes.len(), text.len());
        self.view.push(
            shapes,
            text,
            glyphs,
            white,
            layout,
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

    /// [`push_boxes`](Self::push_boxes) for a layout of stable's components (ADR-0303):
    /// their boxes measured on stable's usual sprites and `sample`.
    #[allow(clippy::too_many_arguments)]
    pub fn push_stable_boxes(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        white: AtlasRegion,
        rect: &Rect,
        section: &[LayoutElement],
        sample: &Sample,
        alpha: f32,
    ) {
        use super::legacy::{self, Legacy, LegacyLayout};
        if alpha <= 0.0 || rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        let (width, height) = (rect.width, rect.height);
        let skin = legacy::nominal_skin(&super::stable::StableArt::default(), false);
        let blocks = legacy::blocks(&skin, &sample.data, width, height);
        let unit = super::stable::Metrics::new(width, height).ui(1.0);
        let layout = LegacyLayout::new(section, false, width, height, unit, &blocks.0);
        let theme = self.theme;
        let first = shapes.len();
        let mut pen = Pen {
            shapes,
            text,
            glyphs,
            white,
            theme: &theme,
            s: unit / 2.25,
            alpha,
            clip: None,
        };
        for l in Legacy::ALL {
            let (Some(placed), Some(block)) = (layout.placed(l), blocks.0[l.index()]) else {
                continue;
            };
            let fill = match l {
                Legacy::Bar => faded(theme.text, 0.3),
                Legacy::Panel => faded(theme.text, 0.16),
                _ => faded(theme.primary, 0.55),
            };
            let at = pen.shapes.len();
            pen.alpha = alpha * placed.alpha;
            pen.rect(&block, fill, 8.0);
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

/// Draws a layout of stable's components (ADR-0303) into a rectangle: the stable look of
/// the skin, with the sample play.
pub struct StablePicture {
    view: Box<super::view::ResultsView>,
    snapshot: Option<super::ResultsSnapshot>,
    /// The editor's pictures of the components (ADR-0313), on a view of their own so that
    /// the canvas's is not laid out again for them.
    thumbnails: Option<Box<StablePicture>>,
    /// The play the components' pictures show: the sample, at full combo, so that the
    /// perfect banner shows too.
    full_combo: Option<Box<Sample>>,
}

impl std::fmt::Debug for StablePicture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StablePicture").finish_non_exhaustive()
    }
}

impl StablePicture {
    pub fn new(view: Box<super::view::ResultsView>) -> StablePicture {
        StablePicture {
            view,
            snapshot: None,
            thumbnails: None,
            full_combo: None,
        }
    }

    /// Draws the editor's pictures of the components on `view`.
    pub fn with_thumbnails(mut self, view: Box<super::view::ResultsView>) -> StablePicture {
        self.thumbnails = Some(Box::new(StablePicture::new(view)));
        self
    }

    /// The view the picture draws with, for its theme, scale and labels.
    pub fn view_mut(&mut self) -> &mut super::view::ResultsView {
        &mut self.view
    }

    /// Starts the glyphs the picture still needs and returns how many are pending.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        self.view.request_glyphs(glyphs)
    }

    /// Writes `section` in `skin`'s look showing `sample` into `rect`, cut to it, at
    /// `alpha`.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        white: AtlasRegion,
        rect: &Rect,
        section: &Arc<[LayoutElement]>,
        skin: &super::stable::StableSkin,
        sample: &Sample,
        images: &ImageFrames,
        alpha: f32,
    ) {
        self.push_look(
            shapes, text, glyphs, white, rect, section, skin, sample, images, alpha, false,
        );
    }

    /// Only the stable components of `section`, which has SLAM's or lazer's parts too, for
    /// a [`BoardPicture`] to draw them over (ADR-0313).
    #[allow(clippy::too_many_arguments)]
    pub fn push_components(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        white: AtlasRegion,
        rect: &Rect,
        section: &Arc<[LayoutElement]>,
        skin: &super::stable::StableSkin,
        sample: &Sample,
        alpha: f32,
    ) {
        let images = ImageFrames::default();
        self.push_look(
            shapes, text, glyphs, white, rect, section, skin, sample, &images, alpha, true,
        );
    }

    /// The editor's picture of stable's component `section` (one element of it) in `skin`'s
    /// look, fitted into `rect` (ADR-0313): drawn on a window of one size whatever the
    /// card's, around the box the component has there.
    #[allow(clippy::too_many_arguments)]
    pub fn push_thumbnail(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        white: AtlasRegion,
        rect: &Rect,
        section: &Arc<[LayoutElement]>,
        skin: &super::stable::StableSkin,
        sample: &Sample,
        alpha: f32,
    ) {
        const WINDOW: [f32; 2] = [1280.0, 720.0];
        let Some(picture) = self.thumbnails.as_deref_mut() else {
            return;
        };
        let sample = self.full_combo.get_or_insert_with(|| {
            let mut full = sample.clone();
            full.data.combo = full.data.max_combo;
            Box::new(full)
        });
        let Some(legacy) = super::legacy::components(section).next().flatten() else {
            return;
        };
        let blocks = super::legacy::blocks(skin, &sample.data, WINDOW[0], WINDOW[1]);
        let Some(block) = blocks.0[legacy.index()].filter(|b| b.width > 0.0 && b.height > 0.0)
        else {
            return;
        };
        let window = Rect {
            x: 0.0,
            y: 0.0,
            width: WINDOW[0],
            height: WINDOW[1],
        };
        let first = (shapes.len(), text.len());
        picture.push_components(
            shapes, text, glyphs, white, &window, section, skin, sample, alpha,
        );
        let k = (rect.width * 0.9 / block.width).min(rect.height * 0.86 / block.height);
        let at = [
            rect.x + (rect.width - block.width * k) / 2.0 - block.x * k,
            rect.y + (rect.height - block.height * k) / 2.0 - block.y * k,
        ];
        let map = Affine::about([0.0, 0.0], k, 0.0, at);
        shapes.transform_from(first.0, &map, [1.0; 4]);
        text.transform_from(first.1, &map, [1.0; 4]);
        let (right, bottom) = (rect.x + rect.width, rect.y + rect.height);
        shapes.clip_x_from(first.0, rect.x, right);
        shapes.clip_y_from(first.0, rect.y, bottom);
        text.clip_x_from(first.1, rect.x, right);
        text.clip_y_from(first.1, rect.y, bottom);
    }

    #[allow(clippy::too_many_arguments)]
    fn push_look(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        white: AtlasRegion,
        rect: &Rect,
        section: &Arc<[LayoutElement]>,
        skin: &super::stable::StableSkin,
        sample: &Sample,
        images: &ImageFrames,
        alpha: f32,
        components: bool,
    ) {
        if alpha <= 0.0 || rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        self.view.set_images(images);
        let snapshot = self.snapshot.get_or_insert_with(|| {
            super::ResultsSnapshot::new(Arc::new(sample.data.clone()))
                .settled(Some(Arc::new(sample.detail.clone())))
        });
        self.view.set_section(Some(section));
        let first = (shapes.len(), text.len());
        let pose = crate::screen::Pose {
            opacity: alpha,
            ..crate::screen::Pose::SHOWN
        };
        let view = &mut self.view;
        let (w, h) = (rect.width, rect.height);
        match components {
            true => view.push_legacy(shapes, text, glyphs, w, h, snapshot, pose, white, skin),
            false => {
                let _ = view.push_stable(shapes, text, glyphs, w, h, snapshot, pose, white, skin);
            }
        }
        let map = Affine::about([0.0, 0.0], 1.0, 0.0, [rect.x, rect.y]);
        shapes.transform_from(first.0, &map, [1.0; 4]);
        text.transform_from(first.1, &map, [1.0; 4]);
        let (right, bottom) = (rect.x + rect.width, rect.y + rect.height);
        shapes.clip_x_from(first.0, rect.x, right);
        shapes.clip_y_from(first.0, rect.y, bottom);
        text.clip_x_from(first.1, rect.x, right);
        text.clip_y_from(first.1, rect.y, bottom);
    }
}

/// What the editor's card of a results component shows (ADR-0313): a part of SLAM's or
/// lazer's screen, or stable's component as a section of its own.
#[derive(Debug)]
pub enum Thumbnail {
    Part(Part),
    Stable(Arc<[LayoutElement]>),
}

/// The picture of the editor's component `index` ([`crate::hud_editor::CATALOGUE`]); `None`
/// for one of the HUD's. Built once.
pub fn thumbnail(index: usize) -> Option<&'static Thumbnail> {
    static ALL: std::sync::OnceLock<Vec<Option<Thumbnail>>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        crate::hud_editor::CATALOGUE
            .iter()
            .map(|c| {
                if !c.group.results_only() {
                    return None;
                }
                let e = c.element();
                if let Some(part) = Part::of(&e.component) {
                    return Some(Thumbnail::Part(part));
                }
                super::legacy::is_legacy(&e).then(|| Thumbnail::Stable(vec![e].into()))
            })
            .collect()
    })
    .get(index)?
    .as_ref()
}
