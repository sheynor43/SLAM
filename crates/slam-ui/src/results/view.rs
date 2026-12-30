//! Draw side of the results. Texts are laid out when the screen is entered (the data's id
//! changes) and again when the window size changes; a steady frame only pushes sprites and
//! does not allocate. Text buffers are reserved up front.

use std::fmt::Write as _;
use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::{Affine, Sprite, SpriteBatch};

use crate::widgets::Look;
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::board::{BoardLayout, Entrance};
use super::board_view::{BoardLabels, BoardView};
use super::legacy::{self, Blocks, Legacy, LegacyLayout, Placed};
use super::misses::BrowserLayout;
use super::misses_view::{BrowserLabels, BrowserView};
use super::placement::{BlockMap, SlotMaps, moves, place_rect, union};
use super::stable::{self, HeaderKind, Item, Metrics, Part, Slot, StableSkin, StableSprite};
use super::{
    ResultsButton, ResultsData, ResultsLayout, ResultsPlacement, ResultsSnapshot, StatKind,
    write_accuracy, write_fixed2, write_grouped, write_stat,
};
use crate::hud_layout::SlotPlacement;
use crate::menu::Rect;
use crate::menu::view::{Face, Frame, Line, Typesetter};
use crate::screen::Pose;
use crate::song_select::view::fit_face;
use crate::theme::{Theme, faded};

const ELLIPSIS: char = '\u{2026}';
/// Bytes reserved up front in every text buffer.
const TEXT_CAPACITY: usize = 256;
/// Rows of the left column.
const INFO_ROWS: usize = 6;
/// The mods' row, where "none" is drawn when there are no mods.
const MODS_ROW: usize = 3;

/// The screen's localised texts, already formatted.
#[derive(Clone)]
pub struct ResultsLabels {
    pub score: String,
    pub accuracy: String,
    pub max_combo: String,
    pub mods: String,
    /// Shown instead of the mods when there are none.
    pub no_mods: String,
    pub average_hit_error: String,
    pub unstable_rate: String,
    /// Shown instead of a hit error statistic the play has no value for.
    pub not_available: String,
    /// Names of the judgement rows, in [`StatKind::ALL`] order.
    pub stats: [String; StatKind::COUNT],
    pub retry: String,
    pub back: String,
    pub hint: String,
    /// Heading of the details page of the stable look (ADR-0161).
    pub details_title: String,
    /// The screen B's texts (ADR-0248).
    pub board: BoardLabels,
    /// The miss browser's texts.
    pub browser: BrowserLabels,
}

/// How long lazer's results overlay takes to turn once (`LegacyRankingBackgroundOverlay`).
const OVERLAY_TURN_NS: u64 = 20_000_000_000;

impl std::fmt::Debug for ResultsLabels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResultsLabels")
            .field("hint", &self.hint)
            .finish_non_exhaustive()
    }
}

fn line() -> Line {
    let mut line = Line::new("");
    line.text.reserve(TEXT_CAPACITY);
    line
}

/// The component of a header line of the stable look and the line itself.
fn header_line(view: &ResultsView, kind: HeaderKind) -> (Legacy, &Line) {
    match kind {
        HeaderKind::Title => (Legacy::Heading, &view.stable_title),
        HeaderKind::By => (Legacy::By, &view.stable_by),
        HeaderKind::Played => (Legacy::Played, &view.stable_played),
    }
}

/// The health line above half health and below it, as stable draws them.
const HEALTH_HIGH: Color = Color::rgb(0.0, 1.0, 0.0);
const HEALTH_LOW: Color = Color::rgb(1.0, 0.0, 0.0);

/// A line from `from` to `to` as one rotated sprite `thickness` thick.
fn line_segment(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    from: [f32; 2],
    to: [f32; 2],
    thickness: f32,
    colour: Color,
) {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let mut sprite = Sprite::new(
        white.texture,
        white.uv,
        from,
        [(dx * dx + dy * dy).sqrt(), thickness],
    );
    sprite.origin = [0.0, thickness / 2.0];
    sprite.rotation = dy.atan2(dx);
    sprite.colour = colour;
    shapes.push(&sprite);
}

/// A skin button drawn into `rect`: grown by `1 + 0.01 a` about its centre and brightened
/// by [`stable::hover_factor`], `a` being the hover animation. The sprite itself gets
/// brighter; nothing is drawn behind or over it.
// Ported from McOsu db2add2: src/App/Osu/OsuUIBackButton.cpp (draw)
fn push_button(
    shapes: &mut ShapeBatch,
    sprite: &StableSprite,
    rect: &Rect,
    amount: f32,
    opacity: f32,
) {
    let grow = 1.0 + 0.01 * amount;
    let size = [rect.width * grow, rect.height * grow];
    let at = [
        rect.x + rect.width / 2.0 - size[0] / 2.0,
        rect.y + rect.height / 2.0 - size[1] / 2.0,
    ];
    let gain = stable::hover_factor(amount);
    let mut quad = Sprite::new(sprite.texture, sprite.uv, at, size);
    quad.colour = faded(Color::rgb(gain, gain, gain), opacity);
    shapes.push(&quad);
}

/// A row of the details grid: a label and its value, in the left or the right column.
struct GridRow {
    label: Line,
    value: Line,
    right: bool,
}

/// The draw side of [`super::Results`].
pub struct ResultsView {
    theme: Theme,
    type_setter: Typesetter,
    frame: Frame,
    layout: ResultsLayout,
    /// What the layout's `results` section does to the parts (ADR-0199).
    placement: ResultsPlacement,
    /// The data id the dynamic texts are for.
    holds: Option<u64>,
    /// Drawing only stable's components, under SLAM's or lazer's parts (ADR-0313).
    components_only: bool,
    ellipsis: f32,
    title: Line,
    /// The beatmap line in the stable look's top bar, and what it was laid out for.
    stable_title: Line,
    stable_by: Line,
    stable_played: Line,
    details_title: Line,
    details: Vec<Line>,
    grid: Vec<GridRow>,
    stable_holds: Option<(u64, u32, u32, u32)>,
    /// The frame's time, for the animations of the stable look.
    now_ns: u64,
    rank: Line,
    info_labels: [Line; INFO_ROWS],
    info_values: [Line; INFO_ROWS],
    no_mods: Line,
    not_available: Line,
    stat_labels: [Line; StatKind::COUNT],
    stat_values: [Line; StatKind::COUNT],
    buttons: [Line; 2],
    hint: Line,
    /// The screen B (ADR-0248) and its miss browser.
    board: BoardView,
    browser: BrowserView,
    /// The `results` section of the player's own layout in use; `None`: SLAM's (ADR-0301).
    section: Option<Arc<[crate::hud_layout::LayoutElement]>>,
    /// The frames of the section's own images now (ADR-0302).
    images: super::images::ImageFrames,
}

impl std::fmt::Debug for ResultsView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResultsView")
            .field("holds", &self.holds)
            .finish_non_exhaustive()
    }
}

impl ResultsView {
    /// Takes the `results` section of the layout in use: the player's own, or `None` for
    /// SLAM's (ADR-0301). Does not allocate.
    pub fn set_section(&mut self, section: Option<&Arc<[crate::hud_layout::LayoutElement]>>) {
        let same = match (&self.section, section) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.section = section.cloned();
        }
    }

    /// Takes the frames of the own images of the section in use now (ADR-0302).
    pub fn set_images(&mut self, images: &super::images::ImageFrames) {
        self.images = *images;
    }

    /// A view with the fonts of `registry`. Lays the static texts out once: call it off
    /// the hot paths.
    pub fn new(registry: Arc<FontRegistry>, theme: Theme, labels: &ResultsLabels) -> ResultsView {
        let (width, height) = (1280.0, theme.reference_height);
        let labelled = |text: &str| Line::new(text);
        let board = BoardView::new(Arc::clone(&registry), theme, labels.board.clone());
        let browser = BrowserView::new(Arc::clone(&registry), theme, labels.browser.clone());
        let mut view = ResultsView {
            board,
            browser,
            section: None,
            images: super::images::ImageFrames::default(),
            type_setter: Typesetter::new(registry, theme.font_weight),
            frame: Frame { width, height },
            layout: ResultsLayout::new(width, height, &theme),
            placement: ResultsPlacement::default(),
            holds: None,
            components_only: false,
            ellipsis: 0.0,
            title: line(),
            stable_title: line(),
            stable_by: line(),
            stable_played: line(),
            details_title: labelled(&labels.details_title),
            details: Vec::new(),
            grid: Vec::new(),
            stable_holds: None,
            now_ns: 0,
            rank: line(),
            info_labels: [
                labelled(&labels.score),
                labelled(&labels.accuracy),
                labelled(&labels.max_combo),
                labelled(&labels.mods),
                labelled(&labels.average_hit_error),
                labelled(&labels.unstable_rate),
            ],
            info_values: std::array::from_fn(|_| line()),
            no_mods: labelled(&labels.no_mods),
            not_available: labelled(&labels.not_available),
            stat_labels: labels.stats.each_ref().map(|text| labelled(text)),
            stat_values: std::array::from_fn(|_| line()),
            buttons: [labelled(&labels.retry), labelled(&labels.back)],
            hint: labelled(&labels.hint),
            theme,
        };
        view.lay_out();
        view
    }

    /// Sets the time the animations of the next `push` are drawn at.
    pub fn set_time(&mut self, now_ns: u64) {
        self.now_ns = now_ns;
    }

    fn text_size(&self) -> f32 {
        self.theme.results_text_size * self.layout.scale
    }

    /// Sets what the layout's `results` section does to the parts (ADR-0199). A change
    /// lays the texts out again (they change size); the same placement costs nothing, so
    /// the application may call this every frame. Allocates when it changes.
    pub fn set_placement(&mut self, placement: ResultsPlacement) {
        if placement != self.placement {
            self.placement = placement;
            self.lay_out();
        }
    }

    /// Lays the texts out for a `width` × `height` window ahead of the first `push`, so that
    /// a view made off the draw thread does not lay them out there (ADR-0091). Allocates:
    /// call it off the hot paths.
    pub fn lay_out_for(&mut self, width: f32, height: f32) {
        let frame = Frame { width, height };
        if frame != self.frame {
            self.frame = frame;
            self.lay_out();
        }
    }

    /// Takes another interface scale (ADR-0230); the next `push` lays the texts out again,
    /// as after a resize. Nothing when it is the one in force.
    pub fn set_ui_scale(&mut self, ui_scale: f32) {
        if self.theme.set_ui_scale(ui_scale) {
            self.frame = Frame::STALE;
            self.board.set_theme(self.theme);
            self.browser.set_theme(self.theme);
        }
    }

    fn lay_out(&mut self) {
        let Frame { width, height } = self.frame;
        self.layout =
            ResultsLayout::new(width, height, &self.theme).placed(self.placement, width, height);
        let scale = self.layout.scale;
        let info_size = self.text_size() * self.placement.info.text_scale();
        let stats_size = self.text_size() * self.placement.stats.text_scale();
        for line in self.info_labels.iter_mut().chain(&mut self.info_values) {
            self.type_setter.lay_out(line, info_size);
        }
        for line in self.stat_labels.iter_mut().chain(&mut self.stat_values) {
            self.type_setter.lay_out(line, stats_size);
        }
        self.type_setter.lay_out(&mut self.no_mods, info_size);
        self.type_setter.lay_out(&mut self.not_available, info_size);
        for button in &mut self.buttons {
            self.type_setter.lay_out_face(
                button,
                self.theme.semibold_face(
                    self.theme.button_text_size * scale * self.placement.buttons.text_scale(),
                ),
            );
        }
        self.type_setter.lay_out(
            &mut self.hint,
            self.theme.song_detail_size * scale * self.placement.hint.text_scale(),
        );
        let heading = Face {
            size: self.theme.results_title_size * scale,
            weight: self.theme.heading_weight,
            width: slam_text::NORMAL_WIDTH,
        };
        self.type_setter
            .lay_out_face(&mut self.details_title, heading);
        let mut probe = Line::new(&ELLIPSIS.to_string());
        self.type_setter.lay_out_face(
            &mut probe,
            self.theme.heading_face(
                self.theme.results_title_size * scale * self.placement.title.text_scale(),
            ),
        );
        self.ellipsis = probe.layout.width();
        // The title and rank depend on the data; they are laid out again from it.
        self.holds = None;
        self.stable_holds = None;
    }

    /// Writes the texts of `data` and lays them out.
    fn fill(&mut self, data: &ResultsData) {
        let info_size = self.text_size() * self.placement.info.text_scale();
        let stats_size = self.text_size() * self.placement.stats.text_scale();
        let scale = self.layout.scale;
        self.title.text.clear();
        self.title.text.push_str(&data.title);
        fit_face(
            &mut self.type_setter,
            &mut self.title,
            self.theme.heading_face(
                self.theme.results_title_size * scale * self.placement.title.text_scale(),
            ),
            self.layout.title.width * 0.9,
            self.ellipsis,
        );
        self.rank.text.clear();
        self.rank.text.push_str(data.rank.letters());
        self.type_setter.lay_out(
            &mut self.rank,
            self.theme.results_rank_size * scale * self.placement.rank.text_scale(),
        );

        let [score, accuracy, combo, mods, average, rate] = &mut self.info_values;
        for line in [
            &mut *score,
            &mut *accuracy,
            &mut *combo,
            &mut *mods,
            &mut *average,
            &mut *rate,
        ] {
            line.text.clear();
        }
        let _ = write_grouped(&mut score.text, data.score);
        let _ = write_accuracy(&mut accuracy.text, data.accuracy);
        let _ = write!(combo.text, "{}x/{}x", data.combo, data.max_combo);
        for (i, acronym) in data.mods.iter().enumerate() {
            if i > 0 {
                mods.text.push(' ');
            }
            mods.text.push_str(acronym.as_str());
        }
        // Without a value the row shows the "not available" text instead, see `push`.
        if let Some(text) = &data.average_hit_error_text {
            average.text.push_str(text);
        }
        if let Some(rate_value) = data.unstable_rate {
            let _ = write_fixed2(&mut rate.text, rate_value);
        }
        for line in [score, accuracy, combo, mods, average, rate] {
            self.type_setter.lay_out(line, info_size);
        }
        for ((kind, stat), line) in StatKind::ALL
            .into_iter()
            .zip(data.stats)
            .zip(&mut self.stat_values)
        {
            line.text.clear();
            let _ = write_stat(&mut line.text, kind, stat);
            self.type_setter.lay_out(line, stats_size);
        }
    }

    /// Writes the details grid: the play's numbers in the left column and the judgement
    /// counts in the right one. Allocates; runs when the data or the window changes.
    fn fill_grid(&mut self, data: &ResultsData, light: Face, strong: Face) {
        let rows = INFO_ROWS + data.rows().count();
        self.grid.truncate(rows);
        while self.grid.len() < rows {
            self.grid.push(GridRow {
                label: line(),
                value: line(),
                right: false,
            });
        }
        let unavailable = |i: usize| match i {
            3 => data.mods.is_empty().then_some(&self.no_mods),
            4 => data
                .average_hit_error_text
                .is_none()
                .then_some(&self.not_available),
            5 => data.unstable_rate.is_none().then_some(&self.not_available),
            _ => None,
        };
        let mut sources: [Option<(usize, bool)>; INFO_ROWS + StatKind::COUNT] =
            [None; INFO_ROWS + StatKind::COUNT];
        for (i, source) in sources.iter_mut().enumerate().take(INFO_ROWS) {
            *source = Some((i, false));
        }
        for (n, (kind, _)) in data.rows().enumerate() {
            sources[INFO_ROWS + n] = Some((kind.index(), true));
        }
        for (row, source) in self.grid.iter_mut().zip(sources) {
            let Some((i, right)) = source else { continue };
            row.right = right;
            let (label, value) = if right {
                (&self.stat_labels[i], &self.stat_values[i])
            } else {
                (
                    &self.info_labels[i],
                    unavailable(i).unwrap_or(&self.info_values[i]),
                )
            };
            row.label.text.clear();
            row.label.text.push_str(&label.text);
            row.value.text.clear();
            row.value.text.push_str(&value.text);
            self.type_setter.lay_out_face(&mut row.label, light);
            self.type_setter.lay_out_face(&mut row.value, strong);
        }
    }

    /// The stable look's art: the details page, the graph, the skin's sprites, the black
    /// bar with the header in it, the Back button and the scroll-down hint.
    #[allow(clippy::too_many_arguments)]
    fn push_art(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        snapshot: &ResultsSnapshot,
        pose: Pose,
        white: AtlasRegion,
        skin: &StableSkin,
    ) {
        let Frame { width, height } = self.frame;
        let shift = pose.offset * width;
        let opacity = pose.opacity;
        let data = &*snapshot.data;
        let now = self.now_ns;
        let unit = Metrics::new(width, height).ui(1.0);
        // The buttons are where the layout's placement puts them.
        let layout = self.layout.stable(width, height, &skin.art());
        let pl = layout.placement;
        let mut geometry = stable::geometry(width, height, &skin.art());
        // Where the look puts Retry: its element moves it from there (ADR-0303).
        let base_retry = geometry.retry;
        geometry.retry = layout.buttons[0];
        geometry.back = layout.buttons[1];
        let maps = self.slot_maps(
            skin,
            data,
            geometry.bar_height,
            stable::header_min_height(unit),
        );
        let title_map = maps[Slot::Title as usize];
        let title_scale = pl.title.text_scale();
        let tint_of = |p: &SlotPlacement| faded(Color::WHITE, opacity * p.alpha);
        let scroll = snapshot.scroll_at(now);
        let scrolled = scroll * geometry.scroll_area;
        let bar = geometry.bar_height;

        // Texts first: laid out again when the data, the window or the bar changes.
        let key = (data.id, width as u32, height as u32, bar as u32);
        let (lines, count) = stable::header_lines(unit, bar, !data.extra.beatmap_by.is_empty());
        let em = stable::header_em(unit);
        if self.stable_holds != Some(key) {
            self.stable_holds = Some(key);
            let margin = unit * 5.0;
            self.stable_title.text.clear();
            self.stable_title.text.push_str(&data.title);
            let regular = |size| Face {
                size,
                weight: self.theme.results_header_weight,
                width: slam_text::NORMAL_WIDTH,
            };
            let face = regular(em * lines[0].scale * title_scale);
            let mut probe = Line::new(&ELLIPSIS.to_string());
            self.type_setter.lay_out_face(&mut probe, face);
            fit_face(
                &mut self.type_setter,
                &mut self.stable_title,
                face,
                (width - 2.0 * margin).max(0.0) * pl.title.scale[0],
                probe.layout.width(),
            );
            for (line, source, scale) in [
                (&mut self.stable_by, &data.extra.beatmap_by, lines[1].scale),
                (
                    &mut self.stable_played,
                    &data.extra.played_by,
                    lines[count - 1].scale,
                ),
            ] {
                line.text.clear();
                line.text.push_str(source);
                self.type_setter
                    .lay_out_face(line, regular(em * scale * title_scale));
            }
            let scale = self.layout.scale;
            let size = self.theme.results_text_size * scale;
            let light = Face {
                size,
                weight: self.theme.results_header_weight,
                width: slam_text::NORMAL_WIDTH,
            };
            let strong = Face {
                weight: self.theme.heading_weight,
                ..light
            };
            self.details.truncate(data.extra.details.len());
            while self.details.len() < data.extra.details.len() {
                self.details.push(line());
            }
            for (line, source) in self.details.iter_mut().zip(&data.extra.details) {
                line.text.clear();
                line.text.push_str(source);
                self.type_setter.lay_out_face(line, light);
            }
            self.fill_grid(data, light, strong);
        }

        // Where the section's components go (ADR-0303): from where the look lays them out.
        let f = geometry.screen_scale;
        let graph_slot = skin.images.graph.as_ref().map(|graph| Rect {
            x: stable::GRAPH_AT[0] * f,
            y: stable::GRAPH_AT[1] * f,
            width: graph.size[0] / graph.density * f,
            height: graph.size[1] / graph.density * f,
        });
        let legacy = match self.section.as_deref().filter(|s| legacy::has_legacy(s)) {
            Some(section) => {
                let mut blocks = Blocks::default();
                stable::lay_out(
                    skin,
                    data,
                    width,
                    height,
                    stable::header_min_height(unit),
                    |item| match item {
                        Item::Bar { height } => blocks.add(
                            Legacy::Bar,
                            Rect {
                                x: 0.0,
                                y: 0.0,
                                width,
                                height,
                            },
                        ),
                        Item::Sprite {
                            part, centre, size, ..
                        } => blocks.add(
                            legacy::of_part(part),
                            Rect {
                                x: centre[0] - size[0] / 2.0,
                                y: centre[1] - size[1] / 2.0,
                                width: size[0],
                                height: size[1],
                            },
                        ),
                    },
                );
                if let Some(r) = graph_slot {
                    blocks.add(Legacy::Graph, r);
                }
                blocks.add(Legacy::Retry, base_retry);
                for line_at in &lines[..count] {
                    let (legacy, line) = header_line(self, line_at.kind);
                    blocks.add(
                        legacy,
                        Rect {
                            x: line_at.x,
                            y: line_at.y,
                            width: line.layout.width(),
                            height: line.layout.height(),
                        },
                    );
                }
                LegacyLayout::new(section, skin.modern, width, height, unit, &blocks.0)
            }
            None => LegacyLayout::BUILTIN,
        };
        // Draws with `draw` the sprites of `component` where the section puts it: drawn
        // where the look has them, then moved by its element. `dy` is the scroll they move
        // by after.
        let place = |shapes: &mut ShapeBatch,
                     text: &mut SpriteBatch,
                     component: Legacy,
                     dy: f32,
                     draw: &mut dyn FnMut(&mut ShapeBatch, &mut SpriteBatch)| {
            let Some(placed) = legacy.placed(component) else {
                return;
            };
            let first = (shapes.len(), text.len());
            draw(shapes, text);
            if placed == Placed::IDENTITY {
                return;
            }
            // The element's own colours (ADR-0313).
            shapes.grade_from(first.0, &placed.grade);
            text.grade_from(first.1, &placed.grade);
            let to = Affine::about([0.0, 0.0], 1.0, 0.0, [shift, dy]);
            let back = Affine::about([0.0, 0.0], 1.0, 0.0, [-shift, -dy]);
            let map = to.then_after(&placed.map).then_after(&back);
            let tint = [1.0, 1.0, 1.0, placed.alpha];
            shapes.transform_from(first.0, &map, tint);
            text.transform_from(first.1, &map, tint);
        };

        // The scrolled content, under the bar; not under SLAM's or lazer's parts.
        let details = if self.components_only {
            None
        } else {
            self.push_details(
                shapes,
                text,
                glyphs,
                &geometry,
                scrolled,
                pose,
                white,
                &pl.background,
            )
        };
        // SLAM's statistics under the details: the timing, the hit error over time and the
        // health, made smaller where the window has no room for them (ADR-0313).
        if let Some(panel) = details
            && scrolled > 0.0
        {
            let Frame { height, .. } = self.frame;
            let margin = self.theme.results_margin * self.layout.scale;
            let top = panel.y + panel.height + margin;
            let room = height + geometry.scroll_area - scrolled - top - margin;
            let s = (height / 1080.0 * self.theme.ui_scale)
                .min(room / crate::results::board::statistics_row_height());
            if s > 0.2 {
                let items = crate::results::board::statistics_row(panel.width, s);
                self.board.push_statistics(
                    shapes,
                    text,
                    glyphs,
                    white,
                    data,
                    snapshot.detail.as_deref(),
                    s,
                    [panel.x, top],
                    &items,
                    pose.opacity,
                );
            }
        }
        if let (Some(graph), Some(slot)) = (&skin.images.graph, graph_slot)
            && pl.graph.visible
        {
            let placed = place_rect(&pl.graph, slot, width, height);
            place(shapes, text, Legacy::Graph, -scrolled, &mut |shapes, _| {
                let at = [placed.x + shift, placed.y - scrolled];
                let size = [placed.width, placed.height];
                let mut quad = Sprite::new(graph.texture, graph.uv, at, size);
                quad.colour = tint_of(&pl.graph);
                shapes.push(&quad);
                let rect = Rect {
                    x: at[0],
                    y: at[1],
                    width: size[0],
                    height: size[1],
                };
                let thickness = (2.0 * f * pl.graph.scale[1]).max(1.0);
                let alpha = opacity * pl.graph.alpha;
                stable::health_segments(rect, &data.extra.health, |from, to, low| {
                    let colour = if low { HEALTH_LOW } else { HEALTH_HIGH };
                    line_segment(shapes, white, from, to, thickness, faded(colour, alpha));
                });
            });
        }
        if let Some(retry) = &skin.images.retry
            && pl.buttons.visible
        {
            let mut rect = base_retry;
            rect.x += shift;
            rect.y -= scrolled;
            let amount = snapshot.hover_amount(ResultsButton::Retry, now);
            place(shapes, text, Legacy::Retry, -scrolled, &mut |shapes, _| {
                push_button(shapes, retry, &rect, amount, opacity * pl.buttons.alpha);
            });
        }
        stable::lay_out(
            skin,
            data,
            width,
            height,
            stable::header_min_height(unit),
            |item| match item {
                Item::Bar { height } => place(shapes, text, Legacy::Bar, 0.0, &mut |shapes, _| {
                    if !pl.title.visible {
                        return;
                    }
                    let placed = title_map.rect(Rect {
                        x: 0.0,
                        y: 0.0,
                        width,
                        height,
                    });
                    let mut bar = Sprite::new(
                        white.texture,
                        white.uv,
                        [placed.x + shift, placed.y],
                        [placed.width, placed.height],
                    );
                    bar.colour = faded(
                        Color {
                            a: stable::BAR_ALPHA,
                            ..Color::BLACK
                        },
                        opacity * pl.title.alpha,
                    );
                    shapes.push(&bar);
                }),
                Item::Sprite {
                    part,
                    slot,
                    sprite,
                    centre,
                    size,
                } => {
                    let p = pl.slot(slot);
                    if !p.visible {
                        return;
                    }
                    let placed = maps[slot as usize].rect(Rect {
                        x: centre[0] - size[0] / 2.0,
                        y: centre[1] - size[1] / 2.0,
                        width: size[0],
                        height: size[1],
                    });
                    let dy = if part == Part::Title { 0.0 } else { -scrolled };
                    let at = [placed.x + shift, placed.y + dy];
                    // The overlay turns once in 20 s, as lazer's does (ADR-0313).
                    let turn = if part == Part::Overlay {
                        (now % OVERLAY_TURN_NS) as f32 / OVERLAY_TURN_NS as f32
                            * std::f32::consts::TAU
                    } else {
                        0.0
                    };
                    place(shapes, text, legacy::of_part(part), dy, &mut |shapes, _| {
                        let size = [placed.width, placed.height];
                        let mut quad = Sprite::new(sprite.texture, sprite.uv, at, size);
                        if turn != 0.0 {
                            quad.origin = [size[0] / 2.0, size[1] / 2.0];
                            quad.position = [at[0] + size[0] / 2.0, at[1] + size[1] / 2.0];
                            quad.rotation = turn;
                        }
                        quad.colour = tint_of(p);
                        shapes.push(&quad);
                    });
                }
            },
        );
        for line_at in lines[..count].iter().filter(|_| pl.title.visible) {
            let (component, line) = header_line(self, line_at.kind);
            let at = title_map.point([line_at.x, line_at.y]);
            place(shapes, text, component, 0.0, &mut |_, text| {
                crate::text::push_text(
                    text,
                    &line.layout,
                    [at[0] + shift, at[1]],
                    tint_of(&pl.title),
                    glyphs,
                    &self.theme,
                );
            });
        }
        if let Some(back) = &skin.images.back
            && pl.buttons.visible
            && !self.components_only
        {
            let mut rect = geometry.back;
            rect.x += shift;
            let amount = snapshot.hover_amount(ResultsButton::Back, now);
            push_button(shapes, back, &rect, amount, opacity * pl.buttons.alpha);
        }
        // The player's own images over it all (ADR-0303), scrolled with the panel.
        if let Some(section) = self
            .section
            .as_deref()
            .filter(|s| legacy::is_stable_section(s) && !self.components_only)
        {
            for (index, e) in section
                .iter()
                .enumerate()
                .filter(|(_, e)| !legacy::is_title(e))
            {
                let (Some(image), Some(frame)) = (
                    super::images::PlacedImage::of(index, 0, e),
                    self.images.get(index),
                ) else {
                    continue;
                };
                let (own, map) = legacy::image_place(&image, frame.size, width, height);
                let first = shapes.len();
                let mut quad = Sprite::new(frame.texture, frame.uv, [0.0, 0.0], own);
                quad.colour = faded(Color::WHITE, opacity * image.alpha);
                shapes.push(&quad);
                let shifted = Affine::about([0.0, 0.0], 1.0, 0.0, [shift, -scrolled]);
                shapes.transform_from(first, &shifted.then_after(&map), [1.0; 4]);
            }
        }
    }

    /// How the stable look's slots follow their placements: each slot's block is the
    /// bounding box of its sprites (the title's, the bar). Without a moving placement it
    /// does no work.
    fn slot_maps(
        &self,
        skin: &StableSkin,
        data: &ResultsData,
        bar_height: f32,
        min_bar: f32,
    ) -> SlotMaps {
        let mut maps = [BlockMap::IDENTITY; stable::SLOT_COUNT];
        let pl = &self.placement;
        let slots = [Slot::Title, Slot::Rank, Slot::Info, Slot::Stats];
        if !slots.iter().any(|slot| moves(pl.slot(*slot))) {
            return maps;
        }
        let Frame { width, height } = self.frame;
        let mut boxes: [Option<Rect>; stable::SLOT_COUNT] = [None; stable::SLOT_COUNT];
        stable::lay_out(skin, data, width, height, min_bar, |item| {
            if let Item::Sprite {
                slot, centre, size, ..
            } = item
            {
                let rect = Rect {
                    x: centre[0] - size[0] / 2.0,
                    y: centre[1] - size[1] / 2.0,
                    width: size[0],
                    height: size[1],
                };
                let all = [boxes[slot as usize].unwrap_or(rect), rect];
                boxes[slot as usize] = union(&all);
            }
        });
        // The header's block is the whole bar.
        boxes[Slot::Title as usize] = Some(Rect {
            x: 0.0,
            y: 0.0,
            width,
            height: bar_height,
        });
        for slot in slots {
            if let Some(block) = boxes[slot as usize] {
                maps[slot as usize] = BlockMap::new(pl.slot(slot), block, width, height);
            }
        }
        maps
    }

    /// The details page under the first screen: a translucent plate with the heading, the
    /// two-column grid of the play's numbers and the extra lines. Rows above the bar are
    /// skipped (texts are drawn over the shapes).
    #[allow(clippy::too_many_arguments)]
    fn push_details(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        geometry: &stable::Geometry,
        scrolled: f32,
        pose: Pose,
        white: AtlasRegion,
        background: &SlotPlacement,
    ) -> Option<Rect> {
        let Frame { width, .. } = self.frame;
        if self.details.is_empty() && self.grid.is_empty() {
            return None;
        }
        let theme = &self.theme;
        let scale = self.layout.scale;
        let shift = pose.offset * width;
        let pad = theme.song_text_pad * scale * 1.5;
        let margin = theme.results_margin * scale;
        let heading = theme.results_title_size * scale;
        let left = width * 0.05;
        let left_rows = self.grid.iter().filter(|row| !row.right).count();
        let right_rows = self.grid.len() - left_rows;
        let top = geometry.bar_height + geometry.scroll_area - scrolled + margin;
        let metrics = stable::details_metrics(
            left_rows.max(right_rows),
            self.details.len(),
            theme.results_row_height * scale,
            heading,
            pad,
            geometry.scroll_area - margin,
        );
        let panel = Rect {
            x: left - pad + shift,
            y: top,
            width: width - 2.0 * (left - pad),
            height: metrics.height,
        };
        if background.visible {
            let colour = faded(theme.button_fill, pose.opacity * background.alpha);
            crate::widgets::draw(shapes, white, &panel, colour, Look::Round, theme, scale);
        }
        let strong = faded(theme.text, pose.opacity);
        let dim = faded(theme.disabled_text, pose.opacity);
        let visible = |y: f32, line: &Line| y + line.layout.height() > geometry.bar_height;
        let centred = |line: &Line, y: f32| y + (metrics.pitch - line.layout.height()) / 2.0;

        let mut y = top + pad;
        let at = [
            left + shift,
            y + (heading - self.details_title.layout.height()) / 2.0,
        ];
        if visible(at[1], &self.details_title) {
            crate::text::push_text(text, &self.details_title.layout, at, strong, glyphs, theme);
        }
        y += heading;

        let column = ((width - 2.0 * left) - theme.results_column_gap * scale) / 2.0;
        let grid_top = y;
        let mut next = [0_usize; 2];
        for row in &self.grid {
            let side = usize::from(row.right);
            let row_y = grid_top + next[side] as f32 * metrics.pitch;
            next[side] += 1;
            let x = left + side as f32 * (column + theme.results_column_gap * scale) + shift;
            let ly = centred(&row.label, row_y);
            if visible(ly, &row.label) {
                crate::text::push_text(text, &row.label.layout, [x, ly], dim, glyphs, theme);
                let vx = x + column - row.value.layout.width();
                crate::text::push_text(
                    text,
                    &row.value.layout,
                    [vx, centred(&row.value, row_y)],
                    strong,
                    glyphs,
                    theme,
                );
            }
        }
        y = grid_top + metrics.grid_rows as f32 * metrics.pitch;
        if !self.grid.is_empty() && !self.details.is_empty() {
            y += metrics.pitch * 0.5;
        }
        for line in &self.details {
            let ly = centred(line, y);
            if visible(ly, line) {
                crate::text::push_text(text, &line.layout, [left + shift, ly], dim, glyphs, theme);
            }
            y += metrics.pitch;
        }
        Some(panel)
    }

    /// Asks `glyphs` for every glyph of the texts laid out so far. Returns how many are
    /// not ready yet; repeat with [`GlyphCache::process`] in between.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        self.info_labels
            .iter()
            .chain(&self.info_values)
            .chain(&self.stat_labels)
            .chain(&self.stat_values)
            .chain(&self.buttons)
            .chain(&self.details)
            .chain(self.grid.iter().flat_map(|row| [&row.label, &row.value]))
            .chain([
                &self.title,
                &self.stable_title,
                &self.stable_by,
                &self.stable_played,
                &self.details_title,
                &self.rank,
                &self.no_mods,
                &self.not_available,
                &self.hint,
            ])
            .flat_map(|line| line.layout.glyphs())
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
            .count()
            + self.board.request_glyphs(glyphs)
            + self.browser.request_glyphs(glyphs)
    }

    /// Lays out the texts of `data` (the draw thread does it on entering), so that
    /// [`ResultsView::request_glyphs`] sees their glyphs.
    pub fn prepare(&mut self, data: &ResultsData) {
        if self.holds != Some(data.id) {
            self.fill(data);
            self.holds = Some(data.id);
        }
    }

    /// Writes the screen B at `pose` on a `width` x `height` window: rectangles into
    /// `shapes` (tinting `white`, an opaque white image) and texts into `text` (drawn with
    /// the MSDF shader). Allocation-free once the data's texts are laid out. With the miss
    /// browser open, returns where its layer starts in `shapes` and `text`: the caller
    /// draws the screen's texts before it.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        width: f32,
        height: f32,
        snapshot: &ResultsSnapshot,
        pose: Pose,
        white: AtlasRegion,
        now_ns: u64,
    ) -> Option<(usize, usize)> {
        // The frame's time comes with every call: the entrance, the hovers and the preview
        // all run on it (ADR-0249).
        self.now_ns = now_ns;
        // The screen B (ADR-0248): it rises with the storyboard from the play (ADR-0210),
        // then its cards and numbers come in by its own entrance.
        // Leaving, its parts go one by one (ADR-0249) rather than the whole fading.
        let (shown, lift) = match pose.stage {
            crate::screen::Stage::Leave { .. } => (1.0, 0.0),
            stage => crate::choreography::results_rise(stage),
        };
        if shown <= 0.0 {
            return None;
        }
        let opacity = pose.opacity * shown;
        let theme = self.theme;
        let now = self.now_ns;
        // A section of stable's components without the skin's panel falls back on SLAM's
        // parts (ADR-0303).
        let layout = match self
            .section
            .as_deref()
            .filter(|s| !legacy::is_stable_section(s))
        {
            Some(section) => BoardLayout::from_section(section, width, height, &theme),
            None => BoardLayout::new(width, height, &theme),
        };
        let entrance = match snapshot.since_ns {
            Some(since) => Entrance::at(since, now, snapshot.skipped, snapshot.viewed, &theme),
            None => Entrance::DONE,
        };
        let from = (shapes.len(), text.len());
        let browsing = snapshot.browser.is_some();
        self.board.push(
            shapes,
            text,
            glyphs,
            white,
            &layout,
            &snapshot.data,
            &snapshot.data.header,
            snapshot.detail.as_deref(),
            &entrance,
            &super::board_view::BoardMotion {
                bar_hover: snapshot.bar_hover(now),
                bar_press: snapshot.bar_press(now),
                miss_hover: snapshot.miss_hover_amount(now),
                detail_fade: snapshot.detail_fade(now),
                scroll: snapshot.scroll_at(now).clamp(0.0, 1.0),
            },
            if browsing { 0.0 } else { snapshot.notice(now) },
            opacity,
            pose.stage,
            &self.images,
        );
        if lift != 0.0 {
            let map = Affine::about([0.0, 0.0], 1.0, 0.0, [0.0, lift * height]);
            shapes.transform_from(from.0, &map, [1.0; 4]);
            text.transform_from(from.1, &map, [1.0; 4]);
        }
        let (Some(browser), Some(detail)) = (&snapshot.browser, snapshot.detail.as_deref()) else {
            return None;
        };
        // The browser is a layer over the screen: its shapes cover the screen's texts.
        let split = (shapes.len(), text.len());
        {
            let layout = BrowserLayout::new(width, height, &theme);
            self.browser.push(
                shapes,
                text,
                glyphs,
                white,
                &layout,
                browser,
                detail,
                // Leaving, the browser goes before the screen under it.
                opacity
                    * match pose.stage {
                        crate::screen::Stage::Leave { t, .. } => 1.0 - (t / 0.4).min(1.0),
                        _ => 1.0,
                    },
                snapshot.notice(now),
                now,
                width,
                height,
            );
        }
        Some(split)
    }

    /// The miss browser's frame at a window of `width` × `height`: the application draws
    /// the preview into a picture of its size (ADR-0249).
    pub fn preview_frame(&self, width: f32, height: f32) -> crate::menu::Rect {
        BrowserLayout::new(width, height, &self.theme).field
    }

    /// [`push`](Self::push) in stable's look when the skin gives one (ADR-0158): the
    /// skin's panel, letter and counters replace SLAM's rows; the buttons stay.
    #[allow(clippy::too_many_arguments)]
    pub fn push_stable(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        width: f32,
        height: f32,
        snapshot: &ResultsSnapshot,
        pose: Pose,
        white: AtlasRegion,
        skin: &StableSkin,
    ) {
        self.push_with(
            shapes,
            text,
            glyphs,
            width,
            height,
            snapshot,
            pose,
            white,
            Some(skin),
        );
    }

    /// Only stable's components of a section that has SLAM's or lazer's parts too, in
    /// `skin`'s look, for those parts to be drawn over (ADR-0313): no details, no Back and
    /// no own images, which the parts' screen draws itself.
    #[allow(clippy::too_many_arguments)]
    pub fn push_legacy(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        width: f32,
        height: f32,
        snapshot: &ResultsSnapshot,
        pose: Pose,
        white: AtlasRegion,
        skin: &StableSkin,
    ) {
        let (shown, lift) = match pose.stage {
            crate::screen::Stage::Leave { .. } => (1.0, 0.0),
            stage => crate::choreography::results_rise(stage),
        };
        if shown <= 0.0 {
            return;
        }
        let pose = Pose {
            opacity: pose.opacity * shown,
            ..pose
        };
        let frame = Frame { width, height };
        if frame != self.frame {
            self.frame = frame;
            self.lay_out();
        }
        self.prepare(&snapshot.data);
        let from = (shapes.len(), text.len());
        self.components_only = true;
        self.push_art(shapes, text, glyphs, snapshot, pose, white, skin);
        self.components_only = false;
        if lift != 0.0 {
            let map = Affine::about([0.0, 0.0], 1.0, 0.0, [0.0, lift * height]);
            shapes.transform_from(from.0, &map, [1.0; 4]);
            text.transform_from(from.1, &map, [1.0; 4]);
        }
    }

    /// [`push_inner`](Self::push_inner) with the storyboard from the play (ADR-0210): after
    /// a pause the screen rises from below with a light spring and fades in.
    #[allow(clippy::too_many_arguments)]
    fn push_with(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        width: f32,
        height: f32,
        snapshot: &ResultsSnapshot,
        pose: Pose,
        white: AtlasRegion,
        stable: Option<&StableSkin>,
    ) {
        let (shown, lift) = crate::choreography::results_rise(pose.stage);
        if shown <= 0.0 {
            return;
        }
        let pose = Pose {
            opacity: pose.opacity * shown,
            ..pose
        };
        let from = (shapes.len(), text.len());
        self.push_inner(
            shapes, text, glyphs, width, height, snapshot, pose, white, stable,
        );
        if lift != 0.0 {
            let map = Affine::about([0.0, 0.0], 1.0, 0.0, [0.0, lift * height]);
            shapes.transform_from(from.0, &map, [1.0; 4]);
            text.transform_from(from.1, &map, [1.0; 4]);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_inner(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        width: f32,
        height: f32,
        snapshot: &ResultsSnapshot,
        pose: Pose,
        white: AtlasRegion,
        stable: Option<&StableSkin>,
    ) {
        let frame = Frame { width, height };
        if frame != self.frame {
            self.frame = frame;
            self.lay_out();
        }
        self.prepare(&snapshot.data);
        if let Some(skin) = stable {
            self.push_art(shapes, text, glyphs, snapshot, pose, white, skin);
        }

        let shift = pose.offset * width;
        let opacity = pose.opacity;
        let theme = &self.theme;
        let layout = &self.layout;
        let layout = &match stable {
            Some(skin) => layout.stable(width, height, &skin.art()),
            None => *layout,
        };
        let pl = layout.placement;
        let info_pad = theme.song_text_pad * layout.scale * pl.info.text_scale();
        let stats_pad = theme.song_text_pad * layout.scale * pl.stats.text_scale();
        let data = &*snapshot.data;

        let scale = layout.scale;
        let mut rect = |rect: &Rect, colour: Color, look: Look, alpha: f32| {
            let moved = Rect {
                x: rect.x + shift,
                ..*rect
            };
            let colour = faded(colour, opacity * alpha);
            crate::widgets::draw(shapes, white, &moved, colour, look, theme, scale);
        };
        let mut place = |line: &Line, x: f32, centre_y: f32, colour: Color, alpha: f32| {
            let position = [x + shift, centre_y - line.layout.height() / 2.0];
            crate::text::push_text(
                text,
                &line.layout,
                position,
                faded(colour, opacity * alpha),
                glyphs,
                theme,
            );
        };

        if stable.is_none() {
            if pl.title.visible {
                place(
                    &self.title,
                    layout.title.centre()[0] - self.title.layout.width() / 2.0,
                    layout.title.centre()[1],
                    theme.text,
                    pl.title.alpha,
                );
            }
            if pl.rank.visible {
                let rank_colour = if data.rank.silver() {
                    theme.rank_silver
                } else {
                    theme.text
                };
                place(
                    &self.rank,
                    layout.rank.centre()[0] - self.rank.layout.width() / 2.0,
                    layout.rank.centre()[1],
                    rank_colour,
                    pl.rank.alpha,
                );
            }

            let mut row = |area: &Rect, label: &Line, value: &Line, part: &SlotPlacement, pad| {
                rect(area, theme.button_fill, Look::Round, part.alpha);
                let y = area.y + area.height / 2.0;
                place(label, area.x + pad, y, theme.disabled_text, part.alpha);
                place(
                    value,
                    area.x + area.width - pad - value.layout.width(),
                    y,
                    theme.text,
                    part.alpha,
                );
            };
            if pl.info.visible {
                for (i, area) in layout.info.iter().enumerate() {
                    row(
                        area,
                        &self.info_labels[i],
                        &self.info_values[i],
                        &pl.info,
                        info_pad,
                    );
                }
            }
            if pl.stats.visible {
                for (n, (kind, _)) in data.rows().enumerate() {
                    let i = kind.index();
                    row(
                        &layout.stat_row(n),
                        &self.stat_labels[i],
                        &self.stat_values[i],
                        &pl.stats,
                        stats_pad,
                    );
                }
            }
            if pl.info.visible {
                // Mods with none: the "none" text over the empty value.
                if data.mods.is_empty() {
                    let area = &layout.info[MODS_ROW];
                    place(
                        &self.no_mods,
                        area.x + area.width - info_pad - self.no_mods.layout.width(),
                        area.y + area.height / 2.0,
                        theme.disabled_text,
                        pl.info.alpha,
                    );
                }
                // The hit error rows without a value: the "not available" text over the
                // empty one.
                for (row, present) in [
                    (4, data.average_hit_error_text.is_some()),
                    (5, data.unstable_rate.is_some()),
                ] {
                    if !present {
                        let area = &layout.info[row];
                        place(
                            &self.not_available,
                            area.x + area.width - info_pad - self.not_available.layout.width(),
                            area.y + area.height / 2.0,
                            theme.disabled_text,
                            pl.info.alpha,
                        );
                    }
                }
            }
        }

        // The stable look has the skin's buttons and no hint line.
        if stable.is_some() {
            return;
        }
        if pl.buttons.visible {
            for (i, button) in ResultsButton::ALL.into_iter().enumerate() {
                let fill = if snapshot.hovered == Some(button) {
                    theme.button_hover_fill
                } else {
                    theme.button_fill
                };
                let look = Look::Button {
                    highlighted: snapshot.hovered == Some(button),
                    seed: i as f32 * 0.37,
                    fade: opacity * pl.buttons.alpha,
                };
                rect(&layout.buttons[i], fill, look, pl.buttons.alpha);
            }
            for (i, area) in layout.buttons.iter().enumerate() {
                let c = area.centre();
                let line = &self.buttons[i];
                place(
                    line,
                    c[0] - line.layout.width() / 2.0,
                    c[1],
                    theme.text,
                    pl.buttons.alpha,
                );
            }
        }
        if pl.hint.visible && theme.hotkey_hints {
            let c = layout.hint.centre();
            place(
                &self.hint,
                c[0] - self.hint.layout.width() / 2.0,
                c[1],
                theme.disabled_text,
                pl.hint.alpha,
            );
        }
    }
}
