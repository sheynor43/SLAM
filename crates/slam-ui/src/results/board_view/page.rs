//! SLAM's parts away from a layout's places (ADR-0313): lazer's statistics page under its
//! results, stable's statistics under its details, and the editor's pictures of the
//! components.

use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::{Affine, SpriteBatch};
use slam_text::GlyphCache;

use super::{BoardMotion, BoardView, left};
use crate::results::ResultsData;
use crate::results::board::{Entrance, Part, ResultsDetail, ResultsHeader};
use crate::results::pen::Pen;
use crate::theme::faded;

use crate::menu::Rect;

/// Pixels per mockup pixel the editor's pictures of the parts are drawn at before they
/// are fitted into their cards.
const THUMBNAIL_SCALE: f32 = 0.5;

/// How much larger than whole a wide part's picture may be, showing its left.
const THUMBNAIL_ZOOM: f32 = 1.8;

impl BoardView {
    /// Draws `items`, parts of SLAM's screen at their places in a page whose top left is
    /// `origin` in the window, each on its card: lazer's statistics page and stable's
    /// statistics under its details (ADR-0313). The performance's card holds the details
    /// under it, as on screen B's left.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_page(
        &self,
        pen: &mut Pen<'_>,
        items: &[(Part, Rect)],
        origin: [f32; 2],
        data: &ResultsData,
        detail: Option<&ResultsDetail>,
        entrance: &Entrance,
        motion: &BoardMotion,
    ) {
        let s = pen.s;
        let pane = faded(pen.theme.bg[0], 0.9);
        for &(part, own) in items {
            let first = (pen.shapes.len(), pen.text.len());
            let noted = crate::results::pen::audit::len();
            let local = Rect {
                x: 0.0,
                y: 0.0,
                ..own
            };
            match part {
                Part::Pp => {
                    let inset = crate::results::parts::PAGE_INSET * s;
                    let details = Part::Details.mockup_size()[1] * s;
                    let card = Rect {
                        y: -inset,
                        height: inset + local.height + details,
                        ..local
                    };
                    pen.panel(&card, pane, 18.0);
                }
                Part::Details => {}
                _ => pen.panel(&local, pane, 18.0),
            }
            match part {
                Part::Pp => self.push_pp(pen, &local, entrance),
                Part::Details => self.push_details(pen, &local),
                Part::Card(card) => self.push_card(pen, card, &local, data, detail, motion),
                _ => {}
            }
            let map = Affine::about([0.0, 0.0], 1.0, 0.0, [origin[0] + own.x, origin[1] + own.y]);
            pen.shapes.transform_from(first.0, &map, [1.0; 4]);
            pen.text.transform_from(first.1, &map, [1.0; 4]);
            crate::results::pen::audit::place_from(noted, &map);
        }
    }

    /// Stable's statistics page (ADR-0313): `items` of screen B, at `s` pixels
    /// per mockup pixel, from `origin` in the window, at `opacity`. Allocation-free once the
    /// data's texts are laid out.
    #[allow(clippy::too_many_arguments)]
    pub fn push_statistics(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        white: AtlasRegion,
        data: &ResultsData,
        detail: Option<&ResultsDetail>,
        s: f32,
        origin: [f32; 2],
        items: &[(Part, Rect)],
        opacity: f32,
        miss_hover: [f32; crate::results::board::MISS_ROWS],
    ) {
        if opacity <= 0.0 {
            return;
        }
        self.prepare(data, &data.header, detail, s, left::title_box([0.0; 2], s));
        self.count(data, detail, 1.0, s);
        let theme = self.theme;
        let mut pen = Pen {
            shapes,
            text,
            glyphs,
            white,
            theme: &theme,
            s,
            alpha: opacity,
            clip: None,
        };
        let motion = BoardMotion {
            miss_hover,
            ..BoardMotion::default()
        };
        self.push_page(
            &mut pen,
            items,
            origin,
            data,
            detail,
            &Entrance::DONE,
            &motion,
        );
    }

    /// The editor's picture of `part`: drawn at one size whatever the card's, then fitted
    /// into `rect` and cut to it, so that its texts are laid out once (ADR-0313).
    #[allow(clippy::too_many_arguments)]
    pub fn push_thumbnail(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        white: AtlasRegion,
        part: Part,
        rect: &Rect,
        data: &ResultsData,
        header: &ResultsHeader,
        detail: Option<&ResultsDetail>,
        alpha: f32,
    ) {
        if alpha <= 0.0 || rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        let s = THUMBNAIL_SCALE;
        let [w, h] = part.mockup_size().map(|m| m * s);
        let beatmap = Part::Beatmap.mockup_size().map(|m| m * s);
        self.prepare(data, header, detail, s, left::title_box(beatmap, s));
        self.count(data, detail, 1.0, s);
        let theme = self.theme;
        let first = (shapes.len(), text.len());
        let mut pen = Pen {
            shapes,
            text,
            glyphs,
            white,
            theme: &theme,
            s,
            alpha,
            clip: None,
        };
        let own = Rect {
            x: 0.0,
            y: 0.0,
            width: w,
            height: h,
        };
        // A card a step lighter than the list's well it stands in.
        if part.carded() {
            pen.panel(&own, theme.bg[2], 18.0);
        }
        let motion = BoardMotion::default();
        match part {
            Part::Panel => {}
            Part::Beatmap => self.push_beatmap(&mut pen, &own),
            Part::Accuracy => self.push_accuracy(&mut pen, &own, data, detail, &Entrance::DONE),
            Part::Tiles => self.push_tiles(&mut pen, &own),
            Part::Pp => self.push_pp(&mut pen, &own, &Entrance::DONE),
            Part::Details => self.push_details(&mut pen, &own),
            Part::Card(card) => self.push_card(&mut pen, card, &own, data, detail, &motion),
            Part::Footer => self.push_bar(&mut pen, [w, h], detail, &motion, 0.0, false),
            Part::Argon(panel) => self.push_argon(&mut pen, panel, &own, data, &Entrance::DONE),
        }
        // Fitted into the card's well with a little room, the bar by its buttons' end.
        let content = match part {
            Part::Footer => crate::results::parts::footer_end(s).min(w),
            _ => w,
        };
        // A wide part shows its left, larger than it would whole: its title and the start
        // of what it shows.
        let k = (rect.width * 0.9 / content * THUMBNAIL_ZOOM).min(rect.height * 0.86 / h);
        let x = match content * k > rect.width * 0.9 {
            true => rect.x + rect.width * 0.05,
            false => rect.x + (rect.width - content * k) / 2.0,
        };
        let at = [x, rect.y + (rect.height - h * k) / 2.0];
        let map = Affine::about([0.0, 0.0], k, 0.0, at);
        shapes.transform_from(first.0, &map, [1.0; 4]);
        text.transform_from(first.1, &map, [1.0; 4]);
        let (right, bottom) = (rect.x + rect.width, rect.y + rect.height);
        shapes.clip_x_from(first.0, rect.x, right);
        shapes.clip_y_from(first.0, rect.y, bottom);
        text.clip_x_from(first.1, rect.x, right);
        text.clip_y_from(first.1, rect.y, bottom);
    }
}
