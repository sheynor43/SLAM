//! The parts of screen B's left column (ADR-0248, ADR-0301): the beatmap, the accuracy
//! ring with the score, the tiles, the pp breakdown and the details. Each draws in its own
//! pixels, its box's top-left corner at (0, 0).

use super::{BoardView, TILE_GAP, TILE_HEIGHT};
use crate::menu::Rect;
use crate::menu::view::Line;
use crate::results::board::{self, Entrance, ResultsDetail};
use crate::results::pen::Pen;
use crate::results::{ResultsData, rank_drop};
use crate::theme::faded;

/// The edges the left parts' contents keep from their sides, in mockup pixels.
const PAD_X: f32 = 22.0;

impl BoardView {
    /// The title, the artist, and the row of stars, difficulty, mods and mapper.
    pub(super) fn push_beatmap(&self, pen: &mut Pen<'_>, r: &Rect) {
        let s = pen.s;
        let t = *pen.theme;
        let x0 = r.x + PAD_X * s;
        let x1 = r.x + r.width - PAD_X * s;
        let dim = faded(t.text, 0.68);
        let mut y = r.y + 18.0 * s;
        pen.line(&self.title, [x0, y], t.text);
        y += self.title.layout.height();
        pen.line(&self.artist, [x0, y], dim);
        y += self.artist.layout.height() + 10.0 * s;
        // Stars, difficulty, mods; the mapper at the right.
        let row_h = 28.0 * s;
        let mid = y + row_h / 2.0;
        let mut x = x0;
        if let Some(stars) = self.star_value {
            // The song select's pill, in the theme's reference units.
            let ps = s * 1080.0 / t.reference_height.max(1.0);
            let shapes = std::cell::RefCell::new(&mut *pen.shapes);
            let texts = std::cell::RefCell::new((&mut *pen.text, &mut *pen.glyphs));
            let alpha = pen.alpha;
            crate::song_select::info_panel::push_star_pill(
                &mut |rect: &Rect, colour, look| {
                    crate::widgets::draw(
                        &mut shapes.borrow_mut(),
                        pen.white,
                        rect,
                        faded(colour, alpha),
                        look,
                        &t,
                        ps,
                    );
                },
                &mut |line: &Line, lx: f32, cy: f32, colour| {
                    let (text, glyphs) = &mut *texts.borrow_mut();
                    crate::text::push_text(
                        text,
                        &line.layout,
                        [lx, cy - line.layout.height() / 2.0],
                        faded(colour, alpha),
                        glyphs,
                        &t,
                    );
                },
                &self.stars,
                stars,
                &t,
                ps,
                x,
                mid,
            );
            x += crate::song_select::info_panel::star_pill_width(&self.stars, &t, ps) + 10.0 * s;
        }
        pen.left(&self.version, x, mid, t.text);
        // Without a name the chips start at the column's edge, as the ring under them.
        if !self.version.text.is_empty() {
            x += self.version.layout.width() + 10.0 * s;
        }
        for i in 0..self.mod_count {
            let line = &self.mods[i];
            let w = line.layout.width() + 22.0 * s;
            let kind = usize::from(self.mod_kinds[i]);
            let tint = crate::mod_sign::ink(&t, kind);
            let pill = Rect {
                x,
                y: mid - 15.0 * s,
                width: w,
                height: 30.0 * s,
            };
            pen.rect(
                &pill,
                crate::mod_sign::plate(&t, kind),
                crate::mod_sign::radius(30.0),
            );
            pen.centred(line, pill.centre(), tint);
            x += w + 8.0 * s;
        }
        if !self.mapped.text.is_empty() && x1 - x > self.mapped.layout.width() + 8.0 * s {
            pen.right(&self.mapped, x1, mid, dim);
        }
    }

    /// The accuracy ring with the rank, and the score, who played and the personal best at
    /// its right. The rank's blow knocks the ring about and sends its waves out over what
    /// was drawn before it (ADR-0297).
    pub(super) fn push_accuracy(
        &self,
        pen: &mut Pen<'_>,
        r: &Rect,
        data: &ResultsData,
        detail: Option<&ResultsDetail>,
        entrance: &Entrance,
    ) {
        let s = pen.s;
        let t = *pen.theme;
        let x0 = r.x + PAD_X * s;
        let dim = faded(t.text, 0.68);
        let ring = 210.0 * s;
        let centre = [x0 + ring / 2.0, r.y + ring / 2.0];
        let stroke = 14.0 * s;
        let shown = data.accuracy * f64::from(entrance.fill);
        let gauge = rank_drop::Ring {
            centre,
            radius: ring / 2.0 - stroke / 2.0,
            stroke,
            accuracy: shown as f32,
            fill: entrance.fill,
            colour: board::ring_colour(shown, entrance.fill, data.rank, &t),
        };
        rank_drop::push_rays(pen, &gauge, data.rank, &entrance.rank);
        // The score at the ring's right.
        let sx = x0 + ring + 24.0 * s;
        let mut sy = centre[1] - 50.0 * s;
        pen.line(&self.score, [sx, sy], t.text);
        sy += self.score.layout.height() + 8.0 * s;
        pen.line(&self.played, [sx, sy], dim);
        sy += self.played.layout.height() + 8.0 * s;
        if !self.best.text.is_empty() {
            pen.line(&self.best, [sx, sy], dim);
            let diff = if data.score >= detail.and_then(|d| d.personal_best).map_or(0, |b| b.0) {
                board::OK
            } else {
                board::MISS
            };
            pen.line(
                &self.best_diff,
                [sx + self.best.layout.width() + 8.0 * s, sy],
                diff,
            );
        }
        rank_drop::push(pen, &gauge, data.rank, &self.rank, &entrance.rank);
    }

    /// The accuracy, combo and pp tiles.
    pub(super) fn push_tiles(&self, pen: &mut Pen<'_>, r: &Rect) {
        let s = pen.s;
        let t = *pen.theme;
        let x0 = r.x + PAD_X * s;
        let x1 = r.x + r.width - PAD_X * s;
        let dim = faded(t.text, 0.68);
        let gap = 10.0 * s;
        let tile_w = (x1 - x0 - 2.0 * gap) / 3.0;
        let tile_h = TILE_HEIGHT * s;
        for (i, row) in self.tiles.iter().enumerate() {
            let tile = Rect {
                x: x0 + i as f32 * (tile_w + gap),
                y: r.y,
                width: tile_w,
                height: tile_h,
            };
            pen.rect(&tile, t.bg[2], 12.0);
            let base = pen.pair_spaced(
                &tile,
                tile.x + 12.0 * s,
                (&row.label, dim),
                (&row.value, t.text),
                TILE_GAP,
            );
            if i == 1 {
                let vx = tile.x + 12.0 * s + row.value.layout.width() + 5.0 * s;
                pen.line(
                    &self.combo_of,
                    [vx, base - Pen::baseline(&self.combo_of)],
                    dim,
                );
            }
        }
    }

    /// The performance breakdown: aim, speed and accuracy as bars, and pp if it were a full
    /// combo.
    pub(super) fn push_pp(&self, pen: &mut Pen<'_>, r: &Rect, entrance: &Entrance) {
        let s = pen.s;
        let t = *pen.theme;
        let x0 = r.x + PAD_X * s;
        let x1 = r.x + r.width - PAD_X * s;
        let dim = faded(t.text, 0.68);
        let mut y = r.y;
        pen.left(&self.breakdown, x0, y + 8.0 * s, dim);
        pen.right(&self.if_fc, x1, y + 8.0 * s, t.text);
        y += 30.0 * s;
        // The bars start after the widest label.
        let label_w = self
            .pp_rows
            .iter()
            .map(|r| r.label.layout.width())
            .fold(0.0, f32::max)
            + 16.0 * s;
        let value_w = 54.0 * s;
        for (row, share) in self.pp_rows.iter().zip(self.pp_share) {
            let cy = y + 9.0 * s;
            pen.left(&row.label, x0, cy, dim);
            let track = Rect {
                x: x0 + label_w,
                y: cy - 4.0 * s,
                width: x1 - x0 - label_w - value_w - 12.0 * s,
                height: 8.0 * s,
            };
            pen.rect(&track, t.bg[3], 4.0);
            let filled = share * entrance.fill;
            pen.rect(
                &Rect {
                    width: track.width * filled,
                    ..track
                },
                t.primary,
                4.0,
            );
            pen.right(&row.value, x1, cy, t.text);
            y += 27.0 * s;
        }
    }

    /// The details of the play in two columns.
    pub(super) fn push_details(&self, pen: &mut Pen<'_>, r: &Rect) {
        let s = pen.s;
        let t = *pen.theme;
        let x0 = r.x + PAD_X * s;
        let x1 = r.x + r.width - PAD_X * s;
        let dim = faded(t.text, 0.68);
        pen.left(&self.details, x0, r.y + 8.0 * s, dim);
        let y = r.y + 30.0 * s;
        let half = (x1 - x0 - 14.0 * s) / 2.0;
        for (i, row) in self.detail_rows.iter().enumerate() {
            let col = i % 2;
            let cy = y + (i / 2) as f32 * 25.0 * s + 8.0 * s;
            let lx = x0 + col as f32 * (half + 14.0 * s);
            pen.left(&row.label, lx, cy, dim);
            pen.right(&row.value, lx + half, cy, t.text);
        }
    }
}

/// What the beatmap's part has around its title and artist, in mockup pixels: the
/// padding above, the gap under the artist, the stars' row and the gap under it.
pub(super) const BEATMAP_FRAME: f32 = 18.0 + 10.0 + 28.0 + 18.0;

/// The width the beatmap's texts may take and the height of the part, for a part of
/// `size` pixels.
pub(super) fn title_box(size: [f32; 2], s: f32) -> [f32; 2] {
    [(size[0] - 2.0 * PAD_X * s).max(0.0), size[1]]
}
