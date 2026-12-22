//! Draw side of the miss browser (#461, ADR-0248, `results-misses.png`). The texts of the
//! list are laid out when the play's detail or the window changes, those of the shown miss
//! when another one is picked; a steady frame does not allocate once the batches have room.

use std::fmt::Write as _;
use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::{Affine, SpriteBatch};
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::board::{self, ResultsDetail, write_clock};
use super::misses::{
    BrowserControl, BrowserLayout, FrameObject, LIST_ROWS, MissBrowser, MissEntry, MissFilter,
    MissKind, MissReason, TRAIL_MS, facts, timeline_fraction,
};
use super::pen::{Pen, fill_template};
use super::preview::{self, PreviewSource};
use crate::menu::Rect;
use crate::menu::view::{Face, Line, Typesetter};
use crate::settings_screen::icons::Icon;
use crate::theme::{Theme, faded};

const CAPACITY: usize = 96;

/// The texture the application draws the miss preview into (ADR-0249): it renders the
/// play around the miss with the skin into a picture the size of the frame, and maps this id
/// to it.
pub const PREVIEW_TEXTURE: slam_render::textures::TextureId =
    slam_render::textures::TextureId(u32::MAX - 7);
/// How long a wait for a miss's picture goes before its spinner shows, and its words.
const STILL_SPINNER_MS: u64 = 350;
const STILL_WORDS_MS: u64 = 1200;

/// The browser's localised texts; templates carry [`super::pen::ARG1`] and
/// [`super::pen::ARG2`].
#[derive(Clone, Debug, Default)]
pub struct BrowserLabels {
    pub title: String,
    pub kept: String,
    pub filter: String,
    /// In [`MissFilter::ALL`] order.
    pub filters: [String; MissFilter::COUNT],
    /// The frame's corner before a press: the trail's length and the objects' numbers.
    pub frame_press: String,
    /// The same without a press.
    pub frame_target: String,
    pub press_tag: String,
    pub distance_tag: String,
    /// Time, object, press timing, distance.
    pub facts: [String; 4],
    /// "#n · circle m": the object's index and its kind with its number.
    pub object: String,
    /// In [`MissKind`] order: circle, slider head, slider tick, slider end, spinner.
    pub kinds: [String; 5],
    /// Why each reason was a miss, in [`MissReason::ALL`] order.
    pub why: [String; MissReason::COUNT],
    pub watch_from: String,
    /// Why "Watch from here" does nothing yet (ADR-0248).
    pub unavailable: String,
    /// Names of the reasons, in [`MissReason::ALL`] order (the miss card's names).
    pub reasons: [String; MissReason::COUNT],
    pub ms: String,
    pub radii: String,
    pub px: String,
    /// A speed or a zoom: "{ARG1}.{ARG2}×", the whole part and the fraction (ADR-0249).
    pub factor: String,
    /// Seconds from the miss: "{ARG1} s".
    pub seconds: String,
    /// While the preview is made.
    pub loading: String,
    /// Without a replay: only the saved cursor plays.
    pub cursor_only: String,
}

fn line() -> Line {
    Line::with_capacity(CAPACITY, 2)
}

fn face(size: f32, weight: u16) -> Face {
    Face {
        size,
        weight,
        width: slam_text::NORMAL_WIDTH,
    }
}

fn kind_index(kind: MissKind) -> usize {
    match kind {
        MissKind::Circle => 0,
        MissKind::SliderHead => 1,
        MissKind::SliderTick => 2,
        MissKind::SliderEnd => 3,
        MissKind::Spinner => 4,
    }
}

/// One row of the list: its number, reason, time and detail.
struct ListRow {
    number: Line,
    reason: Line,
    time: Line,
    detail: Line,
}

/// The draw side of the browser.
pub struct BrowserView {
    theme: Theme,
    ts: Typesetter,
    labels: BrowserLabels,
    /// The detail, the scale and the filter the list was laid out for.
    list_for: Option<(usize, u32, MissFilter)>,
    /// The miss and scale the frame's texts are for.
    shown_for: Option<(usize, usize, u32)>,
    title: Line,
    count: Line,
    kept: Line,
    filter_label: Line,
    filter: Line,
    rows: Vec<ListRow>,
    /// The detailed misses' indices the rows show.
    listed: Vec<usize>,
    corner: Line,
    numbers: [Line; 3],
    press_tag: Line,
    distance_tag: Line,
    fact_names: [Line; 4],
    fact_values: [Line; 4],
    why: Line,
    windows: [Line; 7],
    watch: Line,
    notice: Line,
    /// The speed's and the zoom's numbers, and the hundredth and tenth they show.
    speed: Line,
    speed_for: Option<(i64, u32)>,
    zoom: Line,
    zoom_for: Option<(i64, u32)>,
    status: [Line; 2],
    /// The preview's time, and the tenth of a second it shows.
    clock: Line,
    clock_for: Option<(i64, u32)>,
    /// The clock's whole seconds and hundredths, written before the template takes them.
    clock_parts: (String, String),
}

impl std::fmt::Debug for BrowserView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrowserView").finish_non_exhaustive()
    }
}

impl BrowserView {
    pub fn new(registry: Arc<FontRegistry>, theme: Theme, labels: BrowserLabels) -> BrowserView {
        BrowserView {
            ts: Typesetter::new(registry, theme.font_weight),
            theme,
            labels,
            list_for: None,
            shown_for: None,
            title: line(),
            count: line(),
            kept: line(),
            filter_label: line(),
            filter: line(),
            rows: Vec::new(),
            listed: Vec::new(),
            corner: line(),
            numbers: std::array::from_fn(|_| line()),
            press_tag: line(),
            distance_tag: line(),
            fact_names: std::array::from_fn(|_| line()),
            fact_values: std::array::from_fn(|_| line()),
            why: line(),
            windows: std::array::from_fn(|_| line()),
            watch: line(),
            notice: line(),
            speed: line(),
            speed_for: None,
            zoom: line(),
            zoom_for: None,
            status: std::array::from_fn(|_| line()),
            clock: line(),
            clock_for: None,
            clock_parts: (String::with_capacity(16), String::with_capacity(8)),
        }
    }

    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.list_for = None;
        self.shown_for = None;
    }

    pub fn set_labels(&mut self, labels: BrowserLabels) {
        self.labels = labels;
        self.list_for = None;
        self.shown_for = None;
    }

    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        [
            &self.title,
            &self.count,
            &self.kept,
            &self.filter_label,
            &self.filter,
            &self.corner,
            &self.press_tag,
            &self.distance_tag,
            &self.why,
            &self.watch,
            &self.notice,
            &self.clock,
        ]
        .into_iter()
        .chain([&self.speed, &self.zoom])
        .chain(&self.status)
        .chain(&self.numbers)
        .chain(&self.fact_names)
        .chain(&self.fact_values)
        .chain(&self.windows)
        .chain(
            self.rows
                .iter()
                .flat_map(|r| [&r.number, &r.reason, &r.time, &r.detail]),
        )
        .flat_map(|l| l.layout.glyphs())
        .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
        .count()
    }

    fn lay_out_list(&mut self, detail: &ResultsDetail, filter: MissFilter, s: f32) {
        let key = (detail as *const _ as usize, s.to_bits(), filter);
        if self.list_for == Some(key) {
            return;
        }
        self.list_for = Some(key);
        let l = &self.labels;
        let ts = &mut self.ts;
        let bold = 700;
        let semi = 650;
        let regular = self.theme.font_weight;
        self.title.text.clear();
        self.title.text.push_str(&l.title);
        ts.lay_out_face(&mut self.title, face(super::board::text(21.0) * s, bold));
        self.count.text.clear();
        let _ = write!(self.count.text, "{}", detail.miss_count);
        ts.lay_out_face(&mut self.count, face(super::board::text(13.0) * s, 800));
        self.kept.text.clear();
        self.kept.text.push_str(&l.kept);
        ts.lay_out_face(&mut self.kept, face(super::board::text(14.0) * s, regular));
        self.filter_label.text.clear();
        self.filter_label.text.push_str(&l.filter);
        ts.lay_out_face(
            &mut self.filter_label,
            face(super::board::text(13.5) * s, regular),
        );
        self.filter.text.clear();
        self.filter.text.push_str(&l.filters[filter.index()]);
        ts.lay_out_face(&mut self.filter, face(super::board::text(14.0) * s, semi));
        self.watch.text.clear();
        self.watch.text.push_str(&l.watch_from);
        ts.lay_out_face(&mut self.watch, face(super::board::text(15.0) * s, semi));
        self.notice.text.clear();
        self.notice.text.push_str(&l.unavailable);
        ts.lay_out_face(&mut self.notice, face(super::board::text(13.5) * s, semi));
        self.speed_for = None;
        self.zoom_for = None;
        for (line, label) in self.status.iter_mut().zip([&l.loading, &l.cursor_only]) {
            line.text.clear();
            line.text.push_str(label);
            ts.lay_out_face(line, face(super::board::text(13.0) * s, semi));
        }
        self.clock_for = None;
        self.listed.clear();
        self.listed.extend(
            detail
                .misses
                .iter()
                .enumerate()
                .filter(|(_, m)| filter.keeps(m.kind))
                .map(|(i, _)| i),
        );
        let meh = detail.hit_windows[2];
        self.rows.truncate(self.listed.len());
        while self.rows.len() < self.listed.len() {
            self.rows.push(ListRow {
                number: line(),
                reason: line(),
                time: line(),
                detail: line(),
            });
        }
        for (n, (row, index)) in self.rows.iter_mut().zip(&self.listed).enumerate() {
            let miss = &detail.misses[*index];
            let f = facts(miss, meh);
            row.number.text.clear();
            let _ = write!(row.number.text, "{}", n + 1);
            row.reason.text.clear();
            row.reason.text.push_str(&l.reasons[f.reason.index()]);
            row.time.text.clear();
            let _ = write_clock(&mut row.time.text, miss.target_ms, true);
            row.detail.text.clear();
            match f.press_offset {
                Some(o) => {
                    let _ = write!(row.detail.text, "{o:+.0} {}", l.ms);
                }
                None => row.detail.text.push('\u{2013}'),
            }
            if let Some(d) = f.distance {
                let _ = write!(row.detail.text, " \u{b7} {d:.1} {}", l.radii);
            }
            ts.lay_out_face(&mut row.number, face(super::board::text(14.0) * s, 800));
            ts.lay_out_face(&mut row.reason, face(super::board::text(15.0) * s, semi));
            ts.lay_out_face(&mut row.time, face(super::board::text(13.0) * s, regular));
            ts.lay_out_face(&mut row.detail, face(super::board::text(12.5) * s, regular));
        }
    }

    fn lay_out_shown(&mut self, detail: &ResultsDetail, selected: usize, s: f32) {
        let key = (detail as *const _ as usize, selected, s.to_bits());
        if self.shown_for == Some(key) {
            return;
        }
        self.shown_for = Some(key);
        let Some(miss) = detail.misses.get(selected) else {
            return;
        };
        let l = &self.labels;
        let ts = &mut self.ts;
        let regular = self.theme.font_weight;
        let [great, ok, meh] = detail.hit_windows;
        let f = facts(miss, meh);
        let neighbours = frame_of(miss);
        // The corner tag.
        let mut numbers = String::new();
        match (neighbours.first(), neighbours.last()) {
            (Some(a), Some(b)) if a.number != b.number => {
                let _ = write!(numbers, "{}\u{2013}{}", a.number, b.number);
            }
            (Some(a), _) => {
                let _ = write!(numbers, "{}", a.number);
            }
            _ => {}
        }
        let template = if f.press_offset.is_some() {
            &l.frame_press
        } else {
            &l.frame_target
        };
        fill_template(
            &mut self.corner.text,
            template,
            &format!("{TRAIL_MS:.0}"),
            &numbers,
        );
        ts.lay_out_face(&mut self.corner, face(super::board::text(13.0) * s, 700));
        for (line, object) in self.numbers.iter_mut().zip(neighbours.iter()) {
            line.text.clear();
            if !object.spinner {
                let _ = write!(line.text, "{}", object.number);
            }
            ts.lay_out_face(line, face(super::board::text(30.0) * s, 700));
        }
        let mut value = String::new();
        match f.press_offset {
            Some(o) => {
                let _ = write!(value, "{o:+.0} {}", l.ms);
            }
            None => value.push('\u{2013}'),
        }
        fill_template(&mut self.press_tag.text, &l.press_tag, &value, "");
        ts.lay_out_face(&mut self.press_tag, face(super::board::text(13.0) * s, 700));
        self.distance_tag.text.clear();
        if let Some(d) = f.distance {
            fill_template(
                &mut self.distance_tag.text,
                &l.distance_tag,
                &format!("{d:.1}"),
                "",
            );
        }
        ts.lay_out_face(
            &mut self.distance_tag,
            face(super::board::text(13.0) * s, 700),
        );
        // Facts.
        for (line, name) in self.fact_names.iter_mut().zip(&l.facts) {
            line.text.clear();
            line.text.push_str(name);
            ts.lay_out_face(line, face(super::board::text(12.5) * s, regular));
        }
        let [time, object, timing, distance] = &mut self.fact_values;
        time.text.clear();
        let _ = write_clock(&mut time.text, miss.target_ms, true);
        let number = neighbours
            .iter()
            .find(|o| o.time == miss.target_ms || (o.position == miss.position))
            .map_or(0, |o| o.number);
        let mut kind = l.kinds[kind_index(miss.kind)].clone();
        if number > 0 && matches!(miss.kind, MissKind::Circle | MissKind::SliderHead) {
            let _ = write!(kind, " {number}");
        }
        fill_template(
            &mut object.text,
            &l.object,
            &(miss.object + 1).to_string(),
            &kind,
        );
        timing.text.clear();
        timing.text.push_str(&value);
        distance.text.clear();
        match f.distance {
            Some(d) => {
                let _ = write!(
                    distance.text,
                    "{d:.1} {} \u{b7} {:.0} {}",
                    l.radii,
                    d * miss.radius,
                    l.px
                );
            }
            None => distance.text.push('\u{2013}'),
        }
        for line in &mut self.fact_values {
            ts.lay_out_face(line, face(super::board::text(18.0) * s, 700));
        }
        // Why.
        let mut a = String::new();
        let mut b = String::new();
        match f.reason {
            MissReason::OffCircle | MissReason::SliderBreak => {
                let _ = write!(a, "{:.1}", (f.distance.unwrap_or(1.0) - 1.0).max(0.0));
            }
            MissReason::TooEarly => {
                let _ = write!(a, "{:.0}", f.press_offset.unwrap_or(0.0).abs());
                let _ = write!(b, "{meh:.0}");
            }
            MissReason::TooLate => {
                let _ = write!(a, "{:.0}", f.press_offset.unwrap_or(0.0));
                let _ = write!(b, "{meh:.0}");
            }
            _ => {}
        }
        fill_template(&mut self.why.text, &l.why[f.reason.index()], &a, &b);
        ts.lay_out_face(&mut self.why, face(super::board::text(14.5) * s, regular));
        // The timing bar's marks.
        let marks = [-meh, -ok, -great, 0.0, great, ok, meh];
        for (line, mark) in self.windows.iter_mut().zip(marks) {
            line.text.clear();
            if mark > 0.0 {
                line.text.push('+');
            }
            let _ = write!(line.text, "{mark:.0}");
            ts.lay_out_face(line, face(super::board::text(11.5) * s, regular));
        }
    }

    /// Lays out the preview's time `at` (ms from the miss) when the tenth it shows changes.
    fn lay_out_clock(&mut self, at: Option<f64>, s: f32) {
        let tenths = at.map_or(i64::MIN, |at| (at / 10.0).round() as i64);
        let key = (tenths, s.to_bits());
        if self.clock_for == Some(key) {
            return;
        }
        self.clock_for = Some(key);
        self.clock.text.clear();
        if let Some(at) = at {
            let hundredths = (at / 10.0).round() as i64;
            let sign = match hundredths.signum() {
                -1 => "\u{2212}",
                1 => "+",
                _ => "",
            };
            let whole = hundredths.abs() / 100;
            let (first, second) = &mut self.clock_parts;
            first.clear();
            second.clear();
            let _ = write!(first, "{sign}{whole}");
            let _ = write!(second, "{:02}", hundredths.abs() % 100);
            fill_template(&mut self.clock.text, &self.labels.seconds, first, second);
        }
        self.ts
            .lay_out_face(&mut self.clock, face(super::board::text(14.0) * s, 650));
    }

    /// Lays out the speed and the zoom when the hundredth or tenth they show changes.
    fn lay_out_factors(&mut self, speed: f64, zoom: f32, s: f32) {
        let hundredths = (speed * 100.0).round() as i64;
        if self.speed_for != Some((hundredths, s.to_bits())) {
            self.speed_for = Some((hundredths, s.to_bits()));
            let (first, second) = &mut self.clock_parts;
            first.clear();
            second.clear();
            let _ = write!(first, "{}", hundredths / 100);
            let _ = write!(second, "{:02}", hundredths % 100);
            fill_template(&mut self.speed.text, &self.labels.factor, first, second);
            self.ts
                .lay_out_face(&mut self.speed, face(super::board::text(14.0) * s, 650));
            // The clock shares the parts: lay it out again.
            self.clock_for = None;
        }
        let tenths = (zoom * 10.0).round() as i64;
        if self.zoom_for != Some((tenths, s.to_bits())) {
            self.zoom_for = Some((tenths, s.to_bits()));
            let (first, second) = &mut self.clock_parts;
            first.clear();
            second.clear();
            let _ = write!(first, "{}", tenths / 10);
            let _ = write!(second, "{}", tenths % 10);
            fill_template(&mut self.zoom.text, &self.labels.factor, first, second);
            self.ts
                .lay_out_face(&mut self.zoom, face(super::board::text(13.0) * s, 700));
            self.clock_for = None;
        }
    }

    /// Writes the browser over the screen.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        white: AtlasRegion,
        layout: &BrowserLayout,
        browser: &MissBrowser,
        detail: &ResultsDetail,
        opacity: f32,
        notice: f32,
        now_ns: u64,
        width: f32,
        height: f32,
    ) {
        let theme = self.theme;
        let shown = browser.shown(now_ns, &theme) * opacity;
        if shown <= 0.0 {
            return;
        }
        let s = layout.scale;
        self.lay_out_list(detail, browser.filter, s);
        self.lay_out_shown(detail, browser.selected, s);
        let at = browser.preview_at(now_ns);
        self.lay_out_factors(browser.playback.speed, browser.zoom.zoom, s);
        self.lay_out_clock(at, s);
        let mut pen = Pen {
            shapes,
            text,
            glyphs,
            white,
            theme: &theme,
            s,
            alpha: shown,
            clip: None,
        };
        pen.rect(
            &Rect {
                x: 0.0,
                y: 0.0,
                width,
                height,
            },
            Color {
                a: 0.62,
                ..Color::rgb(0.03, 0.024, 0.04)
            },
            0.0,
        );
        let first = (pen.shapes.len(), pen.text.len());
        let w = layout.window;
        pen.panel(&w, theme.bg[0], 20.0);
        self.push_header(&mut pen, layout, browser, now_ns);
        self.push_list(&mut pen, layout, browser, now_ns);
        if let Some(miss) = detail.misses.get(browser.selected) {
            self.push_frame(&mut pen, layout, browser, miss, detail, at, now_ns);
            self.push_playbar(&mut pen, layout, browser, at, now_ns);
            self.push_facts(&mut pen, layout, miss, detail);
        }
        self.push_timeline(&mut pen, layout, browser, detail);
        if notice > 0.0 {
            let watch = layout.control(BrowserControl::WatchFrom);
            let w = self.notice.layout.width() + 24.0 * s;
            let h = 34.0 * s;
            let r = Rect {
                x: watch.x + watch.width - w,
                y: watch.y - h - 10.0 * s,
                width: w,
                height: h,
            };
            let alpha = pen.alpha;
            pen.alpha = alpha * notice;
            pen.panel(&r, theme.widget_popup_fill, 8.0);
            pen.left(&self.notice, r.x + 12.0 * s, r.y + h / 2.0, theme.text);
            pen.alpha = alpha;
        }
        // The window grows a little as it opens.
        let grow = 0.96 + 0.04 * shown;
        if grow != 1.0 {
            let map = Affine::about(w.centre(), grow, 0.0, [0.0, 0.0]);
            pen.shapes.transform_from(first.0, &map, [1.0; 4]);
            pen.text.transform_from(first.1, &map, [1.0; 4]);
        }
    }

    fn push_header(
        &self,
        pen: &mut Pen<'_>,
        layout: &BrowserLayout,
        browser: &MissBrowser,
        now_ns: u64,
    ) {
        let s = pen.s;
        let t = *pen.theme;
        let hover = browser.hover_amounts(now_ns, Theme::ns(t.results_hover_ms));
        let h = layout.header;
        let cy = h.y + h.height / 2.0;
        let mut x = h.x + 22.0 * s;
        pen.left(&self.title, x, cy, t.text);
        x += self.title.layout.width() + 14.0 * s;
        let pill = Rect {
            x,
            y: cy - 11.0 * s,
            width: self.count.layout.width() + 18.0 * s,
            height: 22.0 * s,
        };
        pen.rect(&pill, faded(board::MISS, 0.16), 6.0);
        pen.centred(&self.count, pill.centre(), board::MISS);
        x += pill.width + 14.0 * s;
        pen.left(&self.kept, x, cy, faded(t.text, 0.68));
        let filter = layout.control(BrowserControl::Filter);
        pen.right(
            &self.filter_label,
            filter.x - 10.0 * s,
            cy,
            faded(t.text, 0.68),
        );
        for control in [
            BrowserControl::Filter,
            BrowserControl::Previous,
            BrowserControl::Next,
            BrowserControl::Close,
        ] {
            let r = layout.control(control);
            pen.rect(&r, mix(t.bg[2], t.bg[3], hover[control as usize]), 10.0);
            let c = r.centre();
            match control {
                BrowserControl::Filter => pen.centred(&self.filter, c, t.text),
                BrowserControl::Previous => pen.icon(Icon::ChevronLeft, c, 18.0 * s, t.text),
                BrowserControl::Next => {
                    let from = pen.text.len();
                    pen.icon(Icon::ChevronLeft, c, 18.0 * s, t.text);
                    let map = Affine::about(c, 1.0, std::f32::consts::PI, [0.0, 0.0]);
                    pen.text.transform_from(from, &map, [1.0; 4]);
                }
                BrowserControl::Close => {
                    crate::widgets::push_cross(
                        pen.shapes,
                        pen.white,
                        c,
                        12.0 * s,
                        faded(t.text, pen.alpha),
                    );
                }
                _ => {}
            }
        }
        pen.rect(
            &Rect {
                x: h.x,
                y: h.y + h.height - s.max(1.0),
                width: h.width,
                height: s.max(1.0),
            },
            t.bg[2],
            0.0,
        );
    }

    fn push_list(
        &self,
        pen: &mut Pen<'_>,
        layout: &BrowserLayout,
        browser: &MissBrowser,
        now_ns: u64,
    ) {
        let s = pen.s;
        let t = *pen.theme;
        let list = layout.list;
        pen.rect(
            &Rect {
                x: list.x + list.width - s.max(1.0),
                width: s.max(1.0),
                ..list
            },
            t.bg[2],
            0.0,
        );
        let pad = 10.0 * s;
        let row_h = layout.row_height;
        // The list eases to its scroll and fades in after a filter change (ADR-0249).
        let scroll = browser.scroll_at(now_ns, Theme::ns(t.results_scroll_ms));
        let alpha = pen.alpha;
        let fresh = crate::anim::ease_out_cubic(crate::anim::progress(
            browser.filter_since,
            now_ns,
            Theme::ns(t.results_window_ms),
        ));
        pen.alpha = alpha * fresh;
        let rise = (1.0 - fresh) * 12.0 * s;
        let top = list.y + pad;
        let bottom = list.y + list.height - pad;
        let y_of = |n: usize| top + (n as f32 - scroll) * row_h + rise;
        let row_rect = |y: f32| Rect {
            x: list.x + pad,
            y,
            width: list.width - 2.0 * pad,
            height: row_h - 4.0 * s,
        };
        // How much of a row at `y` is inside the list: rows scrolling out fade.
        let inside = |y: f32| {
            let h = row_h - 4.0 * s;
            ((y + h).min(bottom) - y.max(top)).max(0.0) / h
        };
        // The selection's highlight slides from the miss shown before.
        let at = |index: usize| self.listed.iter().position(|i| *i == index);
        if let Some(to) = at(browser.selected) {
            let slide = crate::anim::ease_out_cubic(crate::anim::progress(
                browser.selected_ns,
                now_ns,
                Theme::ns(t.results_window_ms),
            ));
            let from = at(browser.previous).unwrap_or(to);
            let y = y_of(from) + (y_of(to) - y_of(from)) * slide;
            let shown = inside(y);
            if shown > 0.0 {
                let r = row_rect(y);
                let a = pen.alpha;
                pen.alpha = a * shown;
                pen.rect(&r, faded(t.primary, 0.16), 12.0);
                pen.rect(
                    &Rect {
                        width: 3.0 * s,
                        ..r
                    },
                    t.primary,
                    1.5,
                );
                pen.alpha = a;
            }
        }
        let hover_in = crate::anim::ease_out_quad(crate::anim::progress(
            browser.row_hover_since,
            now_ns,
            Theme::ns(t.results_hover_ms),
        ));
        let first = scroll.floor().max(0.0) as usize;
        for (n, (row, index)) in self
            .rows
            .iter()
            .zip(&self.listed)
            .enumerate()
            .skip(first)
            .take(LIST_ROWS + 1)
        {
            let y = y_of(n);
            let shown = inside(y);
            if shown <= 0.0 {
                continue;
            }
            let a = pen.alpha;
            pen.alpha = a * shown;
            let r = row_rect(y);
            if browser.row_hovered == Some(n) && *index != browser.selected {
                pen.rect(&r, faded(t.text, 0.05 * hover_in), 12.0);
            }
            let top_line = r.y + 20.0 * s;
            let bottom_line = r.y + 42.0 * s;
            pen.left(
                &row.number,
                r.x + 12.0 * s,
                r.y + r.height / 2.0,
                faded(t.text, 0.48),
            );
            pen.left(&row.reason, r.x + 46.0 * s, top_line, t.text);
            pen.right(
                &row.time,
                r.x + r.width - 12.0 * s,
                top_line,
                faded(t.text, 0.68),
            );
            pen.left(
                &row.detail,
                r.x + 46.0 * s,
                bottom_line,
                faded(t.text, 0.68),
            );
            pen.alpha = a;
        }
        pen.alpha = alpha;
    }

    #[allow(clippy::too_many_arguments)]
    fn push_frame(
        &self,
        pen: &mut Pen<'_>,
        layout: &BrowserLayout,
        browser: &MissBrowser,
        miss: &MissEntry,
        detail: &ResultsDetail,
        at: Option<f64>,
        now_ns: u64,
    ) {
        let t = *pen.theme;
        let field = layout.field;
        pen.rect(&field, Color::rgb(0.047, 0.035, 0.063), 14.0);
        match browser.source {
            // A picture replaces the one before at once, as a film cuts.
            PreviewSource::Ready { .. } => {
                self.push_preview(pen, layout, browser, miss, at, now_ns);
                return;
            }
            PreviewSource::Loading => {
                self.push_waiting(pen, layout, browser, now_ns);
                return;
            }
            PreviewSource::Cursor { .. } => {}
        }
        // The drawn frame fades in when another miss is picked.
        let alpha = pen.alpha;
        let fresh = crate::anim::ease_out_cubic(crate::anim::progress(
            browser.selected_ns,
            now_ns,
            Theme::ns(t.results_window_ms),
        ));
        pen.alpha = alpha * fresh;
        self.push_diagram(pen, layout, browser, miss, detail, at);
        pen.alpha = alpha;
    }

    /// While the next miss's picture is made: the last picture stays, a little darker,
    /// so a pick in the list does not flash the empty frame or its words. A spinner comes
    /// only if the wait goes on, and the words later still, where no picture was shown yet.
    fn push_waiting(
        &self,
        pen: &mut Pen<'_>,
        layout: &BrowserLayout,
        browser: &MissBrowser,
        now_ns: u64,
    ) {
        let s = pen.s;
        let t = *pen.theme;
        let field = layout.field;
        let waited = now_ns.saturating_sub(browser.selected_ns);
        let after = |delay_ms: u64| {
            crate::anim::ease_out_cubic(crate::anim::progress(
                browser.selected_ns + delay_ms * 1_000_000,
                now_ns,
                Theme::ns(t.results_hover_ms).max(1),
            ))
        };
        if browser.still {
            pen.image(
                &field,
                PREVIEW_TEXTURE,
                slam_render::atlas::UvRect::FULL,
                Color::WHITE,
                14.0,
            );
            pen.rect(&field, faded(t.bg[0], 0.35 * after(0)), 14.0);
        }
        if waited < STILL_SPINNER_MS * 1_000_000 {
            return;
        }
        let alpha = pen.alpha;
        pen.alpha = alpha * after(STILL_SPINNER_MS);
        let c = field.centre();
        // A turning arc, a turn a second.
        let turn = (now_ns % 1_000_000_000) as f32 / 1e9;
        pen.arc(c, 18.0 * s, 3.0 * s, 0.0, 1.0, faded(t.text, 0.15), false);
        pen.arc(c, 18.0 * s, 3.0 * s, turn, turn + 0.28, t.primary, false);
        if !browser.still && waited >= STILL_WORDS_MS * 1_000_000 {
            pen.alpha = alpha * after(STILL_WORDS_MS);
            pen.centred(&self.status[0], [c[0], c[1] + 40.0 * s], faded(t.text, 0.8));
        }
        pen.alpha = alpha;
    }

    /// The application's picture of the play around the miss, with the missed object
    /// marked about its time (ADR-0249).
    fn push_preview(
        &self,
        pen: &mut Pen<'_>,
        layout: &BrowserLayout,
        browser: &MissBrowser,
        miss: &MissEntry,
        at: Option<f64>,
        now_ns: u64,
    ) {
        let s = pen.s;
        let t = *pen.theme;
        let field = layout.field;
        pen.image(
            &field,
            PREVIEW_TEXTURE,
            slam_render::atlas::UvRect::FULL,
            Color::WHITE,
            14.0,
        );
        let (origin, scale) = browser.zoom.fit(field.width, field.height);
        let centre = [
            field.x + origin[0] + miss.position[0] * scale,
            field.y + origin[1] + miss.position[1] * scale,
        ];
        if let Some(at) = at {
            let near = 1.0 - (at.abs() / 450.0).clamp(0.0, 1.0) as f32;
            if near > 0.0 {
                let alpha = pen.alpha;
                pen.alpha = alpha * near;
                // Zoomed in, the ring may reach past the frame: it is cut at its edge.
                let clip = pen.clip.replace(field);
                dashed_ring(
                    pen,
                    centre,
                    miss.radius * scale + 8.0 * s,
                    2.0 * s,
                    board::MISS,
                );
                pen.clip = clip;
                pen.alpha = alpha;
            }
        }
        if !self.clock.text.is_empty() {
            let r = Pen::chip_rect(&self.clock, field.x + 14.0 * s, field.y + 24.0 * s, 8.0 * s);
            pen.rect(&r, faded(t.bg[2], 0.9), 6.0);
            pen.centred_cap(&self.clock, r.centre(), faded(t.text, 0.9));
        }
        // Zoomed: the zoom in the corner; a press on it shows the whole playfield again.
        if browser.zoom.zoom > preview::ZOOM_RANGE[0] {
            let chip = layout.control(BrowserControl::Zoom);
            let lit = browser.hover_amounts(now_ns, Theme::ns(t.results_hover_ms))
                [BrowserControl::Zoom as usize];
            pen.rect(&chip, mix(faded(t.bg[2], 0.9), t.bg[3], lit), 6.0);
            let total = 14.0 * s + 6.0 * s + self.zoom.layout.width();
            let x = chip.x + (chip.width - total) / 2.0;
            let cy = chip.y + chip.height / 2.0;
            pen.icon(
                Icon::Search,
                [x + 7.0 * s, cy],
                14.0 * s,
                faded(t.text, 0.85),
            );
            pen.left(&self.zoom, x + 20.0 * s, cy, faded(t.text, 0.9));
        }
    }

    /// The drawn frame: the objects, the saved cursor and the press, where no replay was
    /// saved: the saved cursor plays over it.
    #[allow(clippy::too_many_arguments)]
    fn push_diagram(
        &self,
        pen: &mut Pen<'_>,
        layout: &BrowserLayout,
        browser: &MissBrowser,
        miss: &MissEntry,
        detail: &ResultsDetail,
        at: Option<f64>,
    ) {
        let s = pen.s;
        let t = *pen.theme;
        let field = layout.field;
        let meh = detail.hit_windows[2];
        let f = facts(miss, meh);
        let neighbours = frame_of(miss);
        // The view: everything drawn fits with a margin, no closer than 2.4 times the
        // playfield's own height.
        let press_time = f
            .press_offset
            .map_or(miss.target_ms, |o| miss.target_ms + o);
        let mut min = [f32::MAX; 2];
        let mut max = [f32::MIN; 2];
        let mut grow = |p: [f32; 2], r: f32| {
            min = [min[0].min(p[0] - r), min[1].min(p[1] - r)];
            max = [max[0].max(p[0] + r), max[1].max(p[1] + r)];
        };
        for o in neighbours {
            grow(o.position, o.radius);
        }
        for p in miss
            .trajectory
            .iter()
            .filter(|p| p.time >= press_time - TRAIL_MS && p.time <= press_time)
        {
            grow(p.position, 0.0);
        }
        if let Some(at) = f.press_at {
            grow(at, miss.radius * 0.4);
        }
        let margin = miss.radius.max(16.0);
        let bw = (max[0] - min[0] + 2.0 * margin).max(1.0);
        let bh = (max[1] - min[1] + 2.0 * margin).max(1.0);
        let zoom = (field.width / bw)
            .min(field.height / bh)
            .min(field.height / 384.0 * 2.4);
        let centre = [(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0];
        let to_screen = |p: [f32; 2]| {
            [
                field.x + field.width / 2.0 + (p[0] - centre[0]) * zoom,
                field.y + field.height / 2.0 + (p[1] - centre[1]) * zoom,
            ]
        };
        // Everything over the frame stays in it.
        let clip = pen.clip.replace(field);
        // A faint grid every 32 playfield pixels.
        let step = 32.0 * zoom;
        if step > 6.0 * s {
            let grid = faded(t.text, 0.035);
            let ox = (field.x + field.width / 2.0 - centre[0] * zoom).rem_euclid(step);
            let mut x = field.x + ox;
            while x < field.x + field.width {
                pen.rect(
                    &Rect {
                        x,
                        y: field.y,
                        width: s.max(1.0),
                        height: field.height,
                    },
                    grid,
                    0.0,
                );
                x += step;
            }
            let oy = (field.y + field.height / 2.0 - centre[1] * zoom).rem_euclid(step);
            let mut y = field.y + oy;
            while y < field.y + field.height {
                pen.rect(
                    &Rect {
                        x: field.x,
                        y,
                        width: field.width,
                        height: s.max(1.0),
                    },
                    grid,
                    0.0,
                );
                y += step;
            }
        }
        // The objects: the missed one filled, the one before plain, the next one dashed.
        for (i, o) in neighbours.iter().enumerate() {
            let c = to_screen(o.position);
            let r = o.radius * zoom;
            let missed = o.time == miss.target_ms || o.position == miss.position;
            if missed {
                pen.dot(c, r, mix(board::MISS, t.bg[0], 0.55));
                pen.ring(c, r, 4.0 * s, Color::WHITE);
                dashed_ring(pen, c, r + 8.0 * s, 2.0 * s, faded(t.text, 0.55));
            } else if o.time < miss.target_ms {
                pen.ring(c, r, 2.0 * s, faded(t.text, 0.5));
            } else {
                dashed_ring(pen, c, r, 2.0 * s, faded(t.text, 0.4));
            }
            if let Some(number) = self.numbers.get(i) {
                let colour = if missed {
                    Color::WHITE
                } else {
                    faded(t.text, 0.5)
                };
                pen.centred(number, c, colour);
            }
        }
        if neighbours.is_empty() {
            let c = to_screen(miss.position);
            let r = miss.radius * zoom;
            pen.dot(c, r, mix(board::MISS, t.bg[0], 0.55));
            pen.ring(c, r, 4.0 * s, Color::WHITE);
        }
        // The cursor's trail up to the press (or the target); without a replay up to where
        // the saved cursor plays.
        let playing = match browser.source {
            PreviewSource::Cursor { .. } => at.map(|at| miss.target_ms + at),
            _ => None,
        };
        let trail_end = playing.unwrap_or(press_time);
        let mut previous: Option<[f32; 2]> = None;
        for p in miss
            .trajectory
            .iter()
            .filter(|p| p.time >= trail_end - TRAIL_MS && p.time <= trail_end + 0.5)
        {
            let at = to_screen(p.position);
            if let Some(before) = previous {
                pen.segment(before, at, 2.0 * s, faded(t.text, 0.55));
            }
            pen.dot(at, 2.5 * s, faded(t.text, 0.7));
            previous = Some(at);
        }
        if let Some(time) = playing
            && let Some(cursor) = super::misses::cursor_at(&miss.trajectory, time)
        {
            let c = to_screen(cursor);
            pen.glow(c, 5.0 * s, 10.0 * s, faded(t.primary, 0.5));
            pen.dot(c, 6.0 * s, Color::WHITE);
        }
        if let Some(press) = f.press_at {
            let at = to_screen(press);
            let centre_px = to_screen(miss.position);
            // Dotted from the centre to the press.
            let (dx, dy) = (at[0] - centre_px[0], at[1] - centre_px[1]);
            let length = (dx * dx + dy * dy).sqrt();
            let dots = (length / (6.0 * s)).floor() as usize;
            for k in 0..dots {
                let u = k as f32 / dots.max(1) as f32;
                pen.dot(
                    [centre_px[0] + dx * u, centre_px[1] + dy * u],
                    1.3 * s,
                    board::MEH,
                );
            }
            let mark = 15.0 * s;
            pen.dot(at, mark, faded(board::MISS, 0.18));
            pen.ring(at, mark, 2.5 * s, board::MISS);
            crate::widgets::push_cross(
                pen.shapes,
                pen.white,
                at,
                mark,
                faded(board::MISS, pen.alpha),
            );
            // Tags: the press's timing beside it, the distance under it.
            let tag = |pen: &mut Pen<'_>, line: &Line, at: [f32; 2], colour: Color| {
                let r = Pen::chip_rect(line, at[0], at[1], 8.0 * s);
                pen.rect(&r, faded(colour, 0.2), 6.0);
                pen.centred_cap(line, r.centre(), colour);
            };
            tag(
                pen,
                &self.press_tag,
                [at[0] + mark + 14.0 * s, at[1] - 30.0 * s],
                board::MISS,
            );
            if !self.distance_tag.text.is_empty() {
                tag(
                    pen,
                    &self.distance_tag,
                    [
                        centre_px[0] + 60.0 * s,
                        centre_px[1] + miss.radius * zoom + 8.0 * s,
                    ],
                    board::MEH,
                );
            }
        }
        pen.clip = clip;
        // The corner tag.
        let r = Pen::chip_rect(
            &self.corner,
            field.x + 14.0 * s,
            field.y + 24.0 * s,
            8.0 * s,
        );
        pen.rect(&r, faded(t.bg[2], 0.95), 6.0);
        pen.centred_cap(&self.corner, r.centre(), faded(t.text, 0.85));
        match browser.source {
            PreviewSource::Loading | PreviewSource::Ready { .. } => {}
            PreviewSource::Cursor { .. } => {
                let r = Pen::chip_rect(
                    &self.status[1],
                    field.x + 14.0 * s,
                    field.y + field.height - 24.0 * s,
                    8.0 * s,
                );
                pen.rect(&r, faded(t.bg[2], 0.95), 6.0);
                pen.centred_cap(&self.status[1], r.centre(), faded(t.text, 0.7));
            }
        }
    }

    /// The preview's bar: play and pause, the speeds and the scrub line over the window,
    /// with the miss in its middle (ADR-0249).
    fn push_playbar(
        &self,
        pen: &mut Pen<'_>,
        layout: &BrowserLayout,
        browser: &MissBrowser,
        at: Option<f64>,
        now_ns: u64,
    ) {
        let s = pen.s;
        let t = *pen.theme;
        let span = browser.source.span();
        let lit = browser.hover_amounts(now_ns, Theme::ns(t.results_hover_ms));
        let ink = if span.is_some() {
            t.text
        } else {
            faded(t.text, 0.4)
        };
        let play = layout.control(BrowserControl::PlayPause);
        let hover = |c: BrowserControl| if span.is_some() { lit[c as usize] } else { 0.0 };
        pen.rect(
            &play,
            mix(t.bg[2], t.bg[3], hover(BrowserControl::PlayPause)),
            10.0,
        );
        let icon = if browser.playback.playing {
            Icon::Pause
        } else {
            Icon::Play
        };
        pen.icon(icon, play.centre(), 16.0 * s, ink);
        // The speed slider with its number at its right.
        let speed = layout.control(BrowserControl::Speed);
        let scy = speed.y + speed.height / 2.0;
        let fraction = preview::speed_fraction(browser.playback.speed);
        let track = Rect {
            x: speed.x,
            y: scy - 2.0 * s,
            width: speed.width,
            height: 4.0 * s,
        };
        pen.rect(
            &track,
            mix(t.bg[2], t.bg[3], hover(BrowserControl::Speed)),
            2.0,
        );
        pen.rect(
            &Rect {
                width: track.width * fraction,
                ..track
            },
            faded(t.primary, if span.is_some() { 0.8 } else { 0.35 }),
            2.0,
        );
        let knob = [speed.x + speed.width * fraction, scy];
        let grow = if browser.drag == Some(super::misses::Drag::Speed) {
            1.25
        } else {
            1.0 + 0.15 * hover(BrowserControl::Speed)
        };
        pen.dot(knob, 6.5 * s * grow, ink);
        pen.left(&self.speed, speed.x + speed.width + 14.0 * s, scy, ink);
        let bar = layout.scrub;
        let cy = bar.y + bar.height / 2.0;
        let x_of = |ms: f64| bar.x + preview::bar_fraction(ms) * bar.width;
        let track = |pen: &mut Pen<'_>, from: f32, to: f32, colour: Color| {
            pen.rect(
                &Rect {
                    x: from,
                    y: cy - 2.0 * s,
                    width: (to - from).max(0.0),
                    height: 4.0 * s,
                },
                colour,
                2.0,
            );
        };
        track(pen, bar.x, bar.x + bar.width, t.bg[2]);
        if let Some(span) = span {
            track(pen, x_of(span[0]), x_of(span[1]), faded(t.text, 0.22));
            if let Some(at) = at {
                track(pen, x_of(span[0]), x_of(at), faded(t.primary, 0.7));
            }
        }
        // The miss in the middle.
        let mx = x_of(0.0);
        pen.rect(
            &Rect {
                x: mx - 1.5 * s,
                y: cy - 9.0 * s,
                width: 3.0 * s,
                height: 18.0 * s,
            },
            board::MISS,
            1.5,
        );
        if let Some(at) = at {
            let x = x_of(at);
            let grow = if browser.playback.scrubbing {
                1.25
            } else {
                1.0
            };
            pen.glow([x, cy], 5.0 * s * grow, 8.0 * s, faded(t.primary, 0.45));
            pen.dot([x, cy], 7.0 * s * grow, Color::WHITE);
        }
        pen.left(
            &self.clock,
            bar.x + bar.width + 14.0 * s,
            cy,
            faded(t.text, 0.85),
        );
    }

    fn push_facts(
        &self,
        pen: &mut Pen<'_>,
        layout: &BrowserLayout,
        miss: &MissEntry,
        detail: &ResultsDetail,
    ) {
        let s = pen.s;
        let t = *pen.theme;
        for ((r, name), value) in layout
            .facts
            .iter()
            .zip(&self.fact_names)
            .zip(&self.fact_values)
        {
            pen.rect(r, t.bg[2], 12.0);
            pen.pair(
                r,
                r.x + 13.0 * s,
                (name, faded(t.text, 0.68)),
                (value, t.text),
            );
        }
        let why = layout.why;
        pen.rect(&why, faded(board::MISS, 0.3), 12.0);
        pen.rect(
            &Rect {
                x: why.x + s,
                y: why.y + s,
                width: why.width - 2.0 * s,
                height: why.height - 2.0 * s,
            },
            mix(t.bg[0], board::MISS, 0.1),
            11.0,
        );
        pen.left(
            &self.why,
            why.x + 14.0 * s,
            why.y + why.height / 2.0,
            mix(board::MISS, Color::WHITE, 0.55),
        );
        // The timing bar: the windows from −50 to +50 and the press.
        let [great, ok, meh] = detail.hit_windows;
        let bar = layout.timing;
        if meh <= 0.0 {
            return;
        }
        let x_of =
            |ms: f64| bar.x + (((ms + meh) / (2.0 * meh)).clamp(0.0, 1.0) as f32) * bar.width;
        let zone = |pen: &mut Pen<'_>, from: f64, to: f64, colour: Color| {
            pen.rect(
                &Rect {
                    x: x_of(from),
                    y: bar.y + 12.0 * s,
                    width: x_of(to) - x_of(from),
                    height: 16.0 * s,
                },
                colour,
                0.0,
            );
        };
        zone(pen, -meh, meh, faded(board::MEH, 0.25));
        zone(pen, -ok, ok, faded(board::OK, 0.4));
        zone(pen, -great, great, faded(board::GREAT, 0.6));
        let marks = [-meh, -ok, -great, 0.0, great, ok, meh];
        for (line, mark) in self.windows.iter().zip(marks) {
            pen.centred(line, [x_of(mark), bar.y + 44.0 * s], faded(t.text, 0.48));
        }
        let f = facts(miss, meh);
        if let Some(o) = f.press_offset {
            let x = x_of(o);
            pen.glow(
                [x, bar.y + 20.0 * s],
                1.5 * s,
                8.0 * s,
                faded(board::MISS, 0.6),
            );
            pen.rect(
                &Rect {
                    x: x - 1.5 * s,
                    y: bar.y + 4.0 * s,
                    width: 3.0 * s,
                    height: 32.0 * s,
                },
                board::MISS,
                1.5,
            );
        }
    }

    fn push_timeline(
        &self,
        pen: &mut Pen<'_>,
        layout: &BrowserLayout,
        browser: &MissBrowser,
        detail: &ResultsDetail,
    ) {
        let s = pen.s;
        let t = *pen.theme;
        let tl = layout.timeline;
        pen.rect(&tl, t.bg[2], 9.0);
        for (i, miss) in detail.misses.iter().enumerate() {
            let x = tl.x
                + 8.0 * s
                + timeline_fraction(miss.target_ms, detail.playable) * (tl.width - 16.0 * s);
            let selected = i == browser.selected;
            let colour = if selected {
                Color::WHITE
            } else {
                faded(board::MISS, 0.6)
            };
            if selected {
                pen.glow(
                    [x, tl.y + tl.height / 2.0],
                    1.5 * s,
                    8.0 * s,
                    faded(Color::WHITE, 0.5),
                );
            }
            pen.rect(
                &Rect {
                    x: x - 1.5 * s,
                    y: tl.y + 7.0 * s,
                    width: 3.0 * s,
                    height: tl.height - 14.0 * s,
                },
                colour,
                1.5,
            );
        }
        // "Watch from here": dimmed until replays can be watched (ADR-0248).
        let watch = layout.control(BrowserControl::WatchFrom);
        pen.rect(&watch, faded(t.primary, 0.45), 11.0);
        let ink = faded(t.bg[0], 0.7);
        let total = 18.0 * s + 8.0 * s + self.watch.layout.width();
        let x = watch.x + (watch.width - total) / 2.0;
        let cy = watch.y + watch.height / 2.0;
        pen.icon(Icon::Play, [x + 9.0 * s, cy], 16.0 * s, ink);
        pen.left(&self.watch, x + 26.0 * s, cy, ink);
    }
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

/// A dashed circle.
fn dashed_ring(pen: &mut Pen<'_>, centre: [f32; 2], radius: f32, stroke: f32, colour: Color) {
    let dashes = ((std::f32::consts::TAU * radius) / (10.0 * pen.s))
        .floor()
        .max(8.0) as usize;
    for k in 0..dashes {
        let from = k as f32 / dashes as f32;
        pen.arc(
            centre,
            radius,
            stroke,
            from,
            from + 0.5 / dashes as f32,
            colour,
            false,
        );
    }
}

/// The objects of a miss's frame, the missed one among them.
fn frame_of(miss: &MissEntry) -> &[FrameObject] {
    &miss.neighbours
}
