//! The cards of screen B's middle and right columns (ADR-0248, ADR-0301): judgements,
//! timing, hit error, health, misses and local scores. Each draws in its own pixels.

use super::{BoardMotion, BoardView};
use crate::menu::Rect;
use crate::results::board::{self, Card, HISTOGRAM_BINS, MISS_ROWS, ResultsDetail};
use crate::results::parts::misses_geometry;
use crate::results::pen::Pen;
use crate::results::{ResultsData, StatKind};
use crate::settings_screen::icons::Icon;
use crate::theme::faded;

impl BoardView {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_card(
        &self,
        pen: &mut Pen<'_>,
        card: Card,
        r: &Rect,
        data: &ResultsData,
        detail: Option<&ResultsDetail>,
        motion: &BoardMotion,
    ) {
        let s = pen.s;
        let t = *pen.theme;
        let dim = faded(t.text, 0.68);
        let x0 = r.x + 22.0 * s;
        let x1 = r.x + r.width - 22.0 * s;
        let head_y = r.y + 26.0 * s;
        pen.left(&self.heads[card as usize], x0, head_y, dim);
        pen.right(&self.corners[card as usize], x1, head_y, t.text);
        let body = Rect {
            x: x0,
            y: r.y + 44.0 * s,
            width: x1 - x0,
            height: r.height - 62.0 * s,
        };
        if card == Card::Judgements {
            self.push_judgements(pen, &body, data);
            return;
        }
        let d = match detail {
            None => {
                pen.centred(&self.loading, body.centre(), dim);
                return;
            }
            Some(d) if d.missing && card != Card::Local => {
                pen.centred(&self.empty, body.centre(), dim);
                return;
            }
            Some(d) => d,
        };
        // A detail that came after the screen fades in (ADR-0249).
        let alpha = pen.alpha;
        pen.alpha = alpha * motion.detail_fade;
        match card {
            Card::Judgements => {}
            Card::Timing => self.push_timing(pen, &body, d),
            Card::HitError => self.push_hit_error(pen, &body, d),
            Card::Health => self.push_health(pen, &body, d),
            Card::Misses => self.push_misses(pen, r, d, &motion.miss_hover),
            Card::Local => self.push_local(pen, &body),
        }
        pen.alpha = alpha;
    }

    fn push_judgements(&self, pen: &mut Pen<'_>, body: &Rect, data: &ResultsData) {
        let s = pen.s;
        let t = *pen.theme;
        let dim = faded(t.text, 0.68);
        let size = (180.0 * s).min(body.height - 8.0 * s);
        let centre = [body.x + 8.0 * s + size / 2.0, body.y + body.height / 2.0];
        let stroke = 22.0 * s;
        let radius = size / 2.0 - stroke / 2.0;
        let counts = [StatKind::Great, StatKind::Ok, StatKind::Meh, StatKind::Miss]
            .map(|k| data.stats[k.index()].value);
        let shares = board::judgement_shares(counts);
        let colours = [board::GREAT, board::OK, board::MEH, board::MISS];
        pen.ring(centre, size / 2.0, stroke, faded(t.bg[3], 0.6));
        let gap = 0.004;
        let mut from = 0.0;
        for (share, colour) in shares.iter().zip(colours) {
            if share.share <= 0.0 {
                continue;
            }
            let to = from + share.share;
            let pad = if share.share > 2.0 * gap { gap } else { 0.0 };
            pen.arc(centre, radius, stroke, from + pad, to - pad, colour, false);
            from = to;
        }
        pen.centred(&self.donut_count, [centre[0], centre[1] - 8.0 * s], t.text);
        pen.centred(&self.donut_word, [centre[0], centre[1] + 20.0 * s], dim);
        // The legend.
        let lx = centre[0] + size / 2.0 + 24.0 * s;
        let rx = body.x + body.width;
        let widest = self
            .judgement_rows
            .iter()
            .map(|r| r.label.layout.width())
            .fold(0.0, f32::max);
        let share_x = lx + 22.0 * s + (64.0 * s).max(widest + 12.0 * s);
        let mut y = body.y + 12.0 * s;
        for (i, row) in self.judgement_rows.iter().enumerate() {
            let cy = y + 10.0 * s;
            pen.rect(
                &Rect {
                    x: lx,
                    y: cy - 6.0 * s,
                    width: 12.0 * s,
                    height: 12.0 * s,
                },
                colours[i],
                3.0,
            );
            pen.left(&row.label, lx + 22.0 * s, cy, colours[i]);
            pen.left(&self.judgement_shares[i], share_x, cy, dim);
            pen.right(&row.value, rx, cy, t.text);
            y += 29.0 * s;
        }
        pen.rect(
            &Rect {
                x: lx,
                y: y + 4.0 * s,
                width: rx - lx,
                height: s.max(1.0),
            },
            t.bg[3],
            0.0,
        );
        let cy = y + 26.0 * s;
        pen.left(&self.combo_row.label, lx + 22.0 * s, cy, dim);
        pen.right(&self.combo_row.value, rx, cy, t.text);
    }

    fn push_timing(&self, pen: &mut Pen<'_>, body: &Rect, d: &ResultsDetail) {
        let s = pen.s;
        let t = *pen.theme;
        let dimmer = faded(t.text, 0.48);
        let hist = Rect {
            height: 118.0 * s,
            ..*body
        };
        let most = self.histogram.iter().copied().max().unwrap_or(0).max(1);
        let gap = 3.0 * s;
        let bar_w = (hist.width - gap * (HISTOGRAM_BINS - 1) as f32) / HISTOGRAM_BINS as f32;
        for (i, count) in self.histogram.iter().enumerate() {
            let h = hist.height * *count as f32 / most as f32;
            if h <= 0.0 {
                continue;
            }
            let bar = Rect {
                x: hist.x + i as f32 * (bar_w + gap),
                y: hist.y + hist.height - h,
                width: bar_w,
                height: h,
            };
            pen.rect(&bar, t.primary, 3.0);
        }
        let [great, ok, _] = d.hit_windows;
        if ok > 0.0 {
            for w in [-great, great] {
                let x = hist.x + ((w + ok) / (2.0 * ok)) as f32 * hist.width;
                pen.dashed(
                    x,
                    hist.y - 4.0 * s,
                    hist.y + hist.height + 4.0 * s,
                    faded(t.text, 0.3),
                );
            }
            let zero = hist.x + hist.width / 2.0;
            pen.rect(
                &Rect {
                    x: zero - s,
                    y: hist.y - 6.0 * s,
                    width: 2.0 * s,
                    height: hist.height + 12.0 * s,
                },
                faded(t.text, 0.55),
                0.0,
            );
        }
        let ay = hist.y + hist.height + 12.0 * s;
        pen.left(&self.axis[0], hist.x, ay, dimmer);
        pen.centred(&self.axis[1], [hist.x + hist.width / 2.0, ay], dimmer);
        pen.right(&self.axis[2], hist.x + hist.width, ay, dimmer);
        let gap = 10.0 * s;
        let tile_w = (body.width - 2.0 * gap) / 3.0;
        let ty = ay + 16.0 * s;
        for (i, row) in self.timing_tiles.iter().enumerate() {
            let tile = Rect {
                x: body.x + i as f32 * (tile_w + gap),
                y: ty,
                width: tile_w,
                height: 52.0 * s,
            };
            pen.rect(&tile, t.bg[2], 10.0);
            pen.pair(
                &tile,
                tile.x + 11.0 * s,
                (&row.label, faded(t.text, 0.68)),
                (&row.value, t.text),
            );
        }
    }

    fn push_hit_error(&self, pen: &mut Pen<'_>, body: &Rect, d: &ResultsDetail) {
        let s = pen.s;
        let t = *pen.theme;
        let plot = Rect {
            height: 140.0 * s,
            ..*body
        };
        let [great, ok, meh] = d.hit_windows;
        let span = d.playable[1] - d.playable[0];
        let x_of = |ms: f64| {
            if span <= 0.0 {
                plot.x
            } else {
                plot.x + (((ms - d.playable[0]) / span).clamp(0.0, 1.0) as f32) * plot.width
            }
        };
        let mid = plot.y + plot.height / 2.0;
        let range = meh.max(1.0);
        let y_of = |o: f64| mid + ((o / range).clamp(-1.0, 1.0) as f32) * plot.height / 2.0;
        // The 300's band.
        pen.rect(
            &Rect {
                x: plot.x,
                y: y_of(-great),
                width: plot.width,
                height: y_of(great) - y_of(-great),
            },
            faded(board::GREAT, 0.08),
            4.0,
        );
        pen.rect(
            &Rect {
                x: plot.x,
                y: mid - 0.5 * s,
                width: plot.width,
                height: s.max(1.0),
            },
            faded(t.text, 0.15),
            0.0,
        );
        if let Some(drift) = self.drift {
            let from = x_of(drift.from_ms);
            pen.rect(
                &Rect {
                    x: from,
                    y: plot.y,
                    width: x_of(drift.to_ms) - from,
                    height: plot.height,
                },
                faded(t.primary, 0.08),
                4.0,
            );
        }
        for p in &d.miss_progress {
            let x = plot.x + f32::from(*p) / 100.0 * plot.width;
            pen.rect(
                &Rect {
                    x: x - 0.75 * s,
                    y: plot.y - 4.0 * s,
                    width: 1.5 * s,
                    height: plot.height + 8.0 * s,
                },
                faded(board::MISS, 0.75),
                0.0,
            );
        }
        let dot = 2.2 * s;
        for [time, offset] in &d.timings {
            let colour = if offset.abs() <= great {
                board::GREAT
            } else if offset.abs() <= ok {
                board::OK
            } else {
                board::MEH
            };
            pen.dot([x_of(*time), y_of(*offset)], dot, faded(colour, 0.85));
        }
        let ly = plot.y + plot.height + 14.0 * s;
        let dim = faded(t.text, 0.68);
        let mut x = plot.x;
        pen.left(&self.legend[0], x, ly, dim);
        x += self.legend[0].layout.width() + 16.0 * s;
        pen.left(&self.legend[1], x, ly, dim);
        x += self.legend[1].layout.width() + 16.0 * s;
        pen.rect(
            &Rect {
                x,
                y: ly - 5.0 * s,
                width: 10.0 * s,
                height: 10.0 * s,
            },
            board::MISS,
            2.0,
        );
        pen.left(&self.legend[2], x + 15.0 * s, ly, dim);
    }

    fn push_health(&self, pen: &mut Pen<'_>, body: &Rect, d: &ResultsDetail) {
        let s = pen.s;
        let t = *pen.theme;
        let plot = Rect {
            height: 130.0 * s,
            ..*body
        };
        let n = d.health.len();
        if n >= 2 {
            let step = plot.width / (n - 1) as f32;
            let y_of = |h: f32| plot.y + (1.0 - h.clamp(0.0, 1.0)) * plot.height;
            let fill_top = faded(t.primary, 0.38);
            let fill_bottom = faded(t.primary, 0.0);
            // Columns on whole pixels, so that their edges meet without seams.
            let edge = |i: usize| {
                (plot.x + (i as f32 - 0.5) * step)
                    .clamp(plot.x, plot.x + plot.width)
                    .round()
            };
            for (i, h) in d.health.iter().enumerate() {
                let (left, right) = (edge(i), edge(i + 1));
                let y = y_of(*h);
                pen.gradient(
                    &Rect {
                        x: left,
                        y,
                        width: right - left,
                        height: plot.y + plot.height - y,
                    },
                    fill_top,
                    fill_bottom,
                );
            }
            for i in 1..n {
                let a = [plot.x + (i - 1) as f32 * step, y_of(d.health[i - 1])];
                let b = [plot.x + i as f32 * step, y_of(d.health[i])];
                pen.segment(a, b, 2.0 * s, t.primary_light);
            }
        }
        for p in &d.miss_progress {
            let x = plot.x + f32::from(*p) / 100.0 * plot.width;
            pen.rect(
                &Rect {
                    x: x - 0.75 * s,
                    y: plot.y,
                    width: 1.5 * s,
                    height: plot.height,
                },
                faded(board::MISS, 0.85),
                0.0,
            );
        }
        for p in &d.slider_break_progress {
            let x = plot.x + f32::from(*p) / 100.0 * plot.width;
            pen.dot(
                [x, plot.y + plot.height - 6.0 * s],
                3.0 * s,
                board::SLIDER_BREAK,
            );
        }
        let ly = plot.y + plot.height + 16.0 * s;
        let dim = faded(t.text, 0.68);
        let mut x = plot.x;
        for (line, colour) in
            self.health_legend
                .iter()
                .zip([t.primary, board::MISS, board::SLIDER_BREAK])
        {
            pen.rect(
                &Rect {
                    x,
                    y: ly - 5.0 * s,
                    width: 10.0 * s,
                    height: 10.0 * s,
                },
                colour,
                if colour == board::SLIDER_BREAK {
                    5.0
                } else {
                    2.0
                },
            );
            pen.left(line, x + 15.0 * s, ly, dim);
            x += 15.0 * s + line.layout.width() + 16.0 * s;
        }
    }

    fn push_misses(
        &self,
        pen: &mut Pen<'_>,
        card: &Rect,
        d: &ResultsDetail,
        hover: &[f32; MISS_ROWS],
    ) {
        let s = pen.s;
        let (rows, browse) = misses_geometry([card.width, card.height], s);
        let at = |r: Rect| Rect {
            x: r.x + card.x,
            y: r.y + card.y,
            ..r
        };
        let t = *pen.theme;
        let dim = faded(t.text, 0.68);
        let dimmer = faded(t.text, 0.48);
        for (i, row) in self.miss_rows.iter().take(self.miss_shown).enumerate() {
            let r = at(rows[i]);
            if i % 2 == 0 {
                pen.rect(&r, faded(t.text, 0.03), 10.0);
            }
            // The pointer's highlight fades in and out.
            if hover[i] > 0.0 {
                pen.rect(&r, faded(t.primary, 0.16 * hover[i]), 10.0);
            }
            let cy = r.y + r.height / 2.0;
            pen.left(&row[0], r.x + 8.0 * s, cy, dimmer);
            pen.left(&row[1], r.x + 44.0 * s, cy, dim);
            pen.left(&row[2], r.x + 140.0 * s, cy, t.text);
            pen.right(&row[3], r.x + r.width - 8.0 * s, cy, dim);
        }
        if d.misses.is_empty() {
            return;
        }
        let b = at(browse);
        pen.rect(&b, t.primary, 11.0);
        let total = 18.0 * s + 8.0 * s + self.browse.layout.width();
        let x = b.x + (b.width - total) / 2.0;
        let ink = t.bg[0];
        pen.icon(
            Icon::Search,
            [x + 9.0 * s, b.y + b.height / 2.0],
            18.0 * s,
            ink,
        );
        pen.left(&self.browse, x + 26.0 * s, b.y + b.height / 2.0, ink);
    }

    fn push_local(&self, pen: &mut Pen<'_>, body: &Rect) {
        let s = pen.s;
        let t = *pen.theme;
        let dim = faded(t.text, 0.68);
        let dimmer = faded(t.text, 0.48);
        let _ = dim;
        let mut y = body.y;
        for (i, row) in self.local_rows.iter().take(self.local_shown).enumerate() {
            let r = Rect {
                x: body.x - 8.0 * s,
                y,
                width: body.width + 16.0 * s,
                height: 36.0 * s,
            };
            if self.local_current == Some(i) {
                pen.rect(&r, faded(t.primary, 0.16), 10.0);
                pen.rect(
                    &Rect {
                        width: 3.0 * s,
                        ..r
                    },
                    t.primary,
                    1.5,
                );
            }
            let cy = r.y + r.height / 2.0;
            pen.left(&row[0], r.x + 8.0 * s, cy, dimmer);
            let rank = &self.local_ranks[i];
            let colour = self.local_colours[i];
            pen.left(rank, r.x + 40.0 * s, cy, colour);
            pen.left(&row[1], r.x + 80.0 * s, cy, t.text);
            pen.right(&row[2], r.x + r.width - 8.0 * s, cy, faded(t.text, 0.68));
            y += 40.0 * s;
        }
    }
}
