//! A listed local score's hover card and its right-click menu (ADR-0237).
//!
//! The card comes up beside the score's row after the pointer rests on it, and moves to
//! another row without going away. It shows what the record has; a value it lacks leaves
//! its cell out. The menu (right click, the menu key or Shift+F10) takes the score's mods
//! or shows its replay's file.

use std::fmt::Write as _;

use slam_render::Color;

use super::info_panel::{civil, local_day, rank_ink};
use super::view::{DetailLabels, TEXT_CAPACITY};
use super::{
    ScoreExtra, ScoreRow, SongSelect, SongSelectAction, SongSelectInput, SongSelectLayout,
};
use crate::anim::{Towards, ease_in_out_cubic};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::results::StatKind;
use crate::settings_screen::icons::Icon;
use crate::theme::{Theme, faded};
use crate::widgets::Look;

/// What a score's menu offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScoreItem {
    /// Select the score's mods.
    UseMods,
    /// Show the replay's file.
    ShowFile,
}

/// A score's menu while it is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScoreMenu {
    /// The listed score's position.
    pub row: usize,
    pub score: ScoreRow,
    pub extra: ScoreExtra,
    /// Where it was asked for: its top left corner, kept inside the window.
    pub at: (f32, f32),
    /// The item under the pointer or picked by the arrows.
    pub item: Option<ScoreItem>,
    /// Every mod of the score is in the mod panel.
    pub can_use_mods: bool,
}

impl ScoreMenu {
    /// The items, in order: the replay's only for a score that names one.
    pub fn items(&self) -> impl Iterator<Item = ScoreItem> {
        [
            Some(ScoreItem::UseMods),
            self.extra.replay.then_some(ScoreItem::ShowFile),
        ]
        .into_iter()
        .flatten()
    }

    fn enabled(&self, item: ScoreItem) -> bool {
        item != ScoreItem::UseMods || self.can_use_mods
    }

    /// The menu's card: at where it was asked for, moved inside the window.
    pub fn rect(&self, layout: &SongSelectLayout, theme: &Theme) -> Rect {
        let m = &theme.song_mock;
        let s = layout.scale;
        let width = m.score_menu_width * s;
        let height = (2.0 * m.list_pad + self.items().count() as f32 * m.list_pitch) * s;
        let right = layout.window_right;
        let bottom = layout.footer.bar.y;
        Rect {
            x: self.at.0.min(right - width).max(0.0),
            y: self.at.1.min(bottom - height).max(0.0),
            width,
            height,
        }
    }

    /// The row of `item` in the card.
    pub fn item_rect(&self, item: ScoreItem, layout: &SongSelectLayout, theme: &Theme) -> Rect {
        let m = &theme.song_mock;
        let s = layout.scale;
        let card = self.rect(layout, theme);
        let at = self.items().position(|i| i == item).unwrap_or(0);
        Rect {
            x: card.x + m.list_pad * s,
            y: card.y + (m.list_pad + at as f32 * m.list_pitch) * s,
            width: (card.width - 2.0 * m.list_pad * s).max(0.0),
            height: m.list_pitch * s,
        }
    }

    fn item_at(
        &self,
        x: f32,
        y: f32,
        layout: &SongSelectLayout,
        theme: &Theme,
    ) -> Option<ScoreItem> {
        self.items()
            .find(|&item| self.item_rect(item, layout, theme).contains(x, y))
    }

    fn step(&self, forward: bool) -> Option<ScoreItem> {
        let count = self.items().count();
        let at = self
            .item
            .and_then(|item| self.items().position(|i| i == item));
        let next = match at {
            None if forward => 0,
            None => count - 1,
            Some(at) if forward => (at + 1) % count,
            Some(at) => (at + count - 1) % count,
        };
        self.items().nth(next)
    }
}

impl SongSelect {
    /// The open menu of a score.
    pub fn score_menu(&self) -> Option<&ScoreMenu> {
        self.score_menu.as_ref()
    }

    /// Opens the menu of the listed score `row` at `at`; nothing without such a score.
    fn open_score_menu(&mut self, row: usize, at: (f32, f32)) {
        let Some(scores) = self.details.as_ref().and_then(|d| d.scores) else {
            return;
        };
        let Some(Some(score)) = scores.rows.get(row).copied() else {
            return;
        };
        let columns = self.mods.columns();
        let can_use_mods = score
            .mods
            .iter()
            .all(|acronym| columns.iter().any(|c| c.contains(&acronym)));
        self.score_menu = Some(ScoreMenu {
            row,
            score,
            extra: scores.extra[row],
            at,
            item: None,
            can_use_mods,
        });
    }

    /// Closes the menu once its score is not the listed one any more.
    pub(super) fn check_score_menu(&mut self) {
        if let Some(menu) = self.score_menu {
            let listed = self
                .details
                .as_ref()
                .and_then(|d| d.scores)
                .and_then(|s| s.rows.get(menu.row).copied().flatten());
            if listed != Some(menu.score) {
                self.score_menu = None;
            }
        }
    }

    fn run_score_item(&mut self, menu: ScoreMenu, item: ScoreItem) -> Option<SongSelectAction> {
        if !menu.enabled(item) {
            return None;
        }
        self.score_menu = None;
        Some(match item {
            ScoreItem::UseMods => SongSelectAction::UseScoreMods {
                mods: menu.score.mods,
                rate: menu.extra.rate,
            },
            ScoreItem::ShowFile => SongSelectAction::ShowScoreReplay { row: menu.score },
        })
    }

    /// The score menu's part of the input: opening it, and every key and press while it is
    /// open. `Some(action)` when it took the input.
    pub(super) fn score_menu_input(
        &mut self,
        input: SongSelectInput,
        layout: &SongSelectLayout,
        theme: &Theme,
    ) -> Option<Option<SongSelectAction>> {
        use SongSelectInput as I;
        let Some(mut menu) = self.score_menu else {
            // An open list lies over the scores: the press or the key is not theirs.
            if self.filters.open.is_some() {
                return None;
            }
            return match input {
                I::SecondaryPress { x, y } => {
                    let row = self.score_at(x, y, layout)?;
                    self.open_score_menu(row, (x, y));
                    Some(None)
                }
                // The keys ask for the score the pointer rests on.
                I::ScoreMenu => {
                    if let Some(row) = self.score_hovered {
                        let area = layout.info_parts.rows[row];
                        let [_, y] = area.centre();
                        self.open_score_menu(row, (area.x + area.width / 2.0, y));
                        self.step_score_menu(true);
                    }
                    Some(None)
                }
                _ => None,
            };
        };
        match input {
            I::PointerMove { x, y } => {
                self.pointer = Some((x, y));
                if let Some(item) = menu.item_at(x, y, layout, theme) {
                    menu.item = Some(item);
                    self.score_menu = Some(menu);
                }
                Some(None)
            }
            I::PointerPress { x, y } => {
                let inside = menu.rect(layout, theme).contains(x, y);
                match menu.item_at(x, y, layout, theme) {
                    Some(item) => Some(self.run_score_item(menu, item)),
                    None => {
                        if !inside {
                            self.score_menu = None;
                        }
                        Some(None)
                    }
                }
            }
            I::SecondaryPress { x, y } => {
                // On another score it opens that one's menu.
                self.score_menu = None;
                if let Some(row) = self.score_at(x, y, layout) {
                    self.open_score_menu(row, (x, y));
                }
                Some(None)
            }
            I::Up | I::Down => {
                self.step_score_menu(input == I::Down);
                Some(None)
            }
            I::Activate => Some(menu.item.and_then(|item| self.run_score_item(menu, item))),
            I::Back | I::ScoreMenu => {
                self.score_menu = None;
                Some(None)
            }
            I::PointerRelease | I::Scroll { .. } => Some(None),
            // Anything else closes it and goes its usual way.
            _ => {
                self.score_menu = None;
                None
            }
        }
    }

    fn step_score_menu(&mut self, forward: bool) {
        if let Some(menu) = &mut self.score_menu {
            menu.item = menu.step(forward);
        }
    }
}

/// The card's statistics: accuracy, combo, unstable rate, then the four judgements.
const CELLS: usize = 7;
const ACCURACY: usize = 0;
const COMBO: usize = 1;
const UNSTABLE_RATE: usize = 2;
const JUDGEMENTS: usize = 3;
/// The judgements' captions' colours: 300, 100, 50 and misses.
const JUDGEMENT_INKS: [[f32; 3]; 4] = [
    [0.36, 0.72, 1.0],
    [0.49, 0.86, 0.42],
    [1.0, 0.78, 0.36],
    [1.0, 0.37, 0.50],
];

/// The draw side of the hover card and the menu.
pub(super) struct ScoreOverlay {
    labels: DetailLabels,
    /// The score the card's texts are for, at this scale.
    filled: Option<(ScoreRow, ScoreExtra, u32)>,
    rank: Line,
    score: Line,
    date: Line,
    pp: Line,
    captions: [Line; CELLS],
    values: [Line; CELLS],
    mods: Line,
    speed: Line,
    use_mods: Line,
    show_file: Line,
    menu_mods: Line,
    menu_for: Option<(ScoreRow, u32)>,
    /// The row the card is for and when the pointer came to rest on it.
    row: Option<usize>,
    since_ns: u64,
    shown: Towards,
    top: Towards,
    menu_shown: Towards,
    menu: Option<ScoreMenu>,
}

/// What the overlay draws with.
pub(super) struct CardPainter<'a, P, R, L, I>
where
    P: FnMut(&Rect, f32, Color, &[crate::theme::Shadow]),
    R: FnMut(&Rect, Color, Look),
    L: FnMut(&Line, f32, f32, Color),
    I: FnMut(&Rect, Color, Icon),
{
    pub panel: P,
    pub rect: R,
    pub text: L,
    pub icon: I,
    pub layer: &'a std::cell::Cell<f32>,
}

fn line(text: &str) -> Line {
    let mut line = Line::new(text);
    line.text.reserve(TEXT_CAPACITY);
    line
}

impl ScoreOverlay {
    pub(super) fn new(labels: &DetailLabels) -> ScoreOverlay {
        let captions = [
            labels.accuracy.as_str(),
            &labels.combo,
            &labels.unstable_rate,
            "300",
            "100",
            "50",
            &labels.misses,
        ];
        ScoreOverlay {
            labels: labels.clone(),
            filled: None,
            rank: line(""),
            score: line(""),
            date: line(""),
            pp: line(""),
            captions: captions.map(line),
            values: std::array::from_fn(|_| line("")),
            mods: line(""),
            speed: line(""),
            use_mods: line(&labels.use_mods),
            show_file: line(&labels.show_file),
            menu_mods: line(""),
            menu_for: None,
            row: None,
            since_ns: 0,
            shown: Towards::default(),
            top: Towards::default(),
            menu_shown: Towards::default(),
            menu: None,
        }
    }

    pub(super) fn lines(&self) -> impl Iterator<Item = &Line> {
        [
            &self.rank,
            &self.score,
            &self.date,
            &self.pp,
            &self.mods,
            &self.speed,
            &self.use_mods,
            &self.show_file,
            &self.menu_mods,
        ]
        .into_iter()
        .chain(&self.captions)
        .chain(&self.values)
    }

    /// How visible the card and the menu are at `now_ns`.
    fn levels(&self, now_ns: u64, theme: &Theme) -> (f32, f32) {
        let fade = Theme::ns(theme.tooltip_fade_ms);
        (
            self.shown.at(now_ns, fade, ease_in_out_cubic),
            self.menu_shown.at(now_ns, fade, ease_in_out_cubic),
        )
    }

    /// Follows the pointer and the menu, and lays out the texts that changed. Returns
    /// whether anything is to be drawn. Allocates nothing once warm.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn update(
        &mut self,
        type_setter: &mut Typesetter,
        theme: &Theme,
        layout: &SongSelectLayout,
        hovered: Option<usize>,
        menu: Option<ScoreMenu>,
        scores: Option<&super::LocalScores>,
        now_ns: u64,
    ) -> bool {
        let fade = Theme::ns(theme.tooltip_fade_ms);
        let move_ns = Theme::ns(theme.control_slide_ms);
        let delay = Theme::ns(theme.song_mock.score_card_delay_ms);
        let listed = |row: usize| {
            let scores = scores?;
            Some((scores.rows.get(row).copied().flatten()?, scores.extra[row]))
        };
        let over = hovered.filter(|&row| menu.is_none() && listed(row).is_some());
        let (visible, _) = self.levels(now_ns, theme);
        match over {
            Some(row) => {
                if self.row != Some(row) {
                    // A card already up moves on at once.
                    self.since_ns = if visible > 0.0 {
                        now_ns.saturating_sub(delay)
                    } else {
                        now_ns
                    };
                    self.row = Some(row);
                }
                let due = now_ns >= self.since_ns.saturating_add(delay);
                if due && let Some((score, extra)) = listed(row) {
                    self.fill(type_setter, theme, layout.scale, &score, &extra);
                    let to = self.card_top(row, layout, theme);
                    if visible > 0.0 {
                        self.top.aim(to, now_ns, move_ns, ease_in_out_cubic);
                    } else {
                        self.top = Towards::rest(to, now_ns);
                    }
                    self.shown.aim(1.0, now_ns, fade, ease_in_out_cubic);
                }
            }
            None => {
                self.row = None;
                self.shown.aim(0.0, now_ns, fade, ease_in_out_cubic);
            }
        }
        if let Some(menu) = menu {
            let key = (menu.score, layout.scale.to_bits());
            if self.menu_for != Some(key) {
                self.menu_for = Some(key);
                self.lay_out_menu(type_setter, theme, layout.scale, &menu);
            }
            self.menu = Some(menu);
            self.menu_shown.aim(1.0, now_ns, fade, ease_in_out_cubic);
        } else {
            self.menu_shown.aim(0.0, now_ns, fade, ease_in_out_cubic);
        }
        let (card, menu) = self.levels(now_ns, theme);
        card > 0.0 || menu > 0.0
    }

    fn lay_out_menu(&mut self, ts: &mut Typesetter, theme: &Theme, scale: f32, menu: &ScoreMenu) {
        let m = &theme.song_mock;
        let face = theme.semibold_face(m.list_font * scale);
        ts.lay_out_face(&mut self.use_mods, face);
        ts.lay_out_face(&mut self.show_file, face);
        write_mods(&mut self.menu_mods.text, &menu.score);
        ts.lay_out_face(
            &mut self.menu_mods,
            theme.heading_face(m.mod_badge_font * scale),
        );
    }

    /// Writes and lays out the card's texts for `score`.
    fn fill(
        &mut self,
        ts: &mut Typesetter,
        theme: &Theme,
        scale: f32,
        score: &ScoreRow,
        extra: &ScoreExtra,
    ) {
        let key = (*score, *extra, scale.to_bits());
        if self.filled == Some(key) {
            return;
        }
        self.filled = Some(key);
        for line in [
            &mut self.rank,
            &mut self.score,
            &mut self.date,
            &mut self.pp,
        ] {
            line.text.clear();
        }
        for &b in score.rank.iter().take_while(|&&b| b != 0) {
            self.rank.text.push(char::from(b));
        }
        super::info_panel::push_grouped(&mut self.score.text, score.total_score);
        let (year, month, day) = civil(local_day(score, extra));
        let minute = extra.local.map_or_else(
            || (score.date_ms.div_euclid(60_000).rem_euclid(1440)) as u16,
            |(_, minute)| minute,
        );
        let _ = write!(
            self.date.text,
            "{day} {} {year}, {:02}:{:02}",
            self.labels.months_long[month],
            minute / 60,
            minute % 60
        );
        if let Some(pp) = extra.pp {
            super::push_pp(&mut self.pp.text, pp, &self.labels.pp_suffix);
        }
        for value in &mut self.values {
            value.text.clear();
        }
        super::info_panel::push_accuracy(&mut self.values[ACCURACY].text, score.accuracy);
        let _ = write!(self.values[COMBO].text, "{}x", score.max_combo);
        if let Some(rate) = extra.unstable_rate {
            let _ = write!(self.values[UNSTABLE_RATE].text, "{rate:.1}");
        }
        for (slot, kind) in [StatKind::Great, StatKind::Ok, StatKind::Meh, StatKind::Miss]
            .into_iter()
            .enumerate()
        {
            let _ = write!(
                self.values[JUDGEMENTS + slot].text,
                "{}",
                score.hits[kind.index()]
            );
        }
        write_mods(&mut self.mods.text, score);
        self.speed.text.clear();
        if let Some(rate) = extra.rate.filter(|r| (r - 1.0).abs() > 0.001) {
            let _ = write!(self.speed.text, "{} {rate:.2}\u{d7}", self.labels.speed);
        }
        let m = &theme.song_mock;
        ts.lay_out_face(
            &mut self.rank,
            theme.heading_face(m.score_card_tile * RANK_PART * scale),
        );
        ts.lay_out_face(
            &mut self.score,
            theme.semibold_face(m.score_card_score_font * scale),
        );
        ts.lay_out(&mut self.date, m.score_sub_font * scale);
        ts.lay_out_face(
            &mut self.pp,
            theme.semibold_face(m.score_card_pp_font * scale),
        );
        for caption in &mut self.captions {
            ts.lay_out_face(
                caption,
                theme.semibold_face(m.score_card_caption_font * scale),
            );
        }
        for value in &mut self.values {
            ts.lay_out_face(value, theme.semibold_face(m.score_card_value_font * scale));
        }
        ts.lay_out_face(&mut self.mods, theme.heading_face(m.mod_badge_font * scale));
        ts.lay_out(&mut self.speed, m.score_sub_font * scale * SPEED_PART);
    }

    /// The height of the card's two rows of statistics' boxes.
    fn box_height(&self, theme: &Theme, scale: f32) -> f32 {
        self.captions[0].layout.height()
            + self.values[0].layout.height()
            + 2.0 * theme.song_mock.score_card_box_pad_y * scale
    }

    fn card_height(&self, theme: &Theme, scale: f32) -> f32 {
        let m = &theme.song_mock;
        let mods = if self.mods.text.is_empty() {
            0.0
        } else {
            (m.score_card_mods_gap + m.score_card_mods_height) * scale
        };
        (2.0 * m.score_card_pad + m.score_card_tile + m.score_card_head_gap + m.score_card_box_gap)
            * scale
            + 2.0 * self.box_height(theme, scale)
            + mods
    }

    /// The card's top beside `row`, kept above the footer.
    fn card_top(&self, row: usize, layout: &SongSelectLayout, theme: &Theme) -> f32 {
        let area = layout.info_parts.rows[row];
        let height = self.card_height(theme, layout.scale);
        area.y.min(layout.footer.bar.y - height).max(0.0)
    }

    /// Draws the card and the menu as far as they are shown.
    pub(super) fn push<P, R, L, I>(
        &self,
        p: &mut CardPainter<'_, P, R, L, I>,
        layout: &SongSelectLayout,
        theme: &Theme,
        now_ns: u64,
    ) where
        P: FnMut(&Rect, f32, Color, &[crate::theme::Shadow]),
        R: FnMut(&Rect, Color, Look),
        L: FnMut(&Line, f32, f32, Color),
        I: FnMut(&Rect, Color, Icon),
    {
        let (card, menu) = self.levels(now_ns, theme);
        let base = p.layer.get();
        if card > 0.0 && self.filled.is_some() {
            p.layer.set(base * card);
            self.push_card(p, layout, theme, now_ns, card);
        }
        if let Some(open) = self.menu.filter(|_| menu > 0.0) {
            p.layer.set(base * menu);
            self.push_menu(p, &open, layout, theme);
        }
        p.layer.set(base);
    }

    fn push_card<P, R, L, I>(
        &self,
        p: &mut CardPainter<'_, P, R, L, I>,
        layout: &SongSelectLayout,
        theme: &Theme,
        now_ns: u64,
        level: f32,
    ) where
        P: FnMut(&Rect, f32, Color, &[crate::theme::Shadow]),
        R: FnMut(&Rect, Color, Look),
        L: FnMut(&Line, f32, f32, Color),
        I: FnMut(&Rect, Color, Icon),
    {
        let m = &theme.song_mock;
        let s = layout.scale;
        let row = layout.info_parts.rows[0];
        // It slides out from the row's side as it comes.
        let slide = (1.0 - level) * m.score_card_gap * s;
        let area = Rect {
            x: row.x + row.width + m.score_card_gap * s - slide,
            y: self
                .top
                .at(now_ns, Theme::ns(theme.control_slide_ms), ease_in_out_cubic),
            width: m.score_card_width * s,
            height: self.card_height(theme, s),
        };
        push_plate(
            p,
            &area,
            m.score_card_radius * s,
            theme,
            s,
            &[m.shadow_card_hover],
        );
        let pad = m.score_card_pad * s;
        let dim = super::filter_view::dim(theme);
        // The rank's tile, the score over its date, the performance at the right.
        let side = m.score_card_tile * s;
        let [r, g, b] = rank_ink(self.filled.map_or([0; 2], |(score, ..)| score.rank));
        let ink = Color { r, g, b, a: 1.0 };
        let tile = Rect {
            x: area.x + pad,
            y: area.y + pad,
            width: side,
            height: side,
        };
        (p.rect)(&tile, faded(ink, 0.2), Look::Radius(m.score_tile_radius));
        let centre = tile.y + side / 2.0;
        (p.text)(
            &self.rank,
            tile.x + (side - self.rank.layout.width()) / 2.0,
            centre,
            ink,
        );
        let x = tile.x + side + m.score_gap * s;
        (p.text)(&self.score, x, tile.y + side * HEAD_TOP_LINE, theme.text);
        (p.text)(&self.date, x, tile.y + side * HEAD_BOTTOM_LINE, dim);
        if !self.pp.text.is_empty() {
            let right = area.x + area.width - pad;
            (p.text)(
                &self.pp,
                right - self.pp.layout.width(),
                centre,
                theme.primary_light,
            );
        }
        // Two rows of boxes; a value the record lacks leaves its box out.
        let gap = m.score_card_box_gap * s;
        let height = self.box_height(theme, s);
        let inner = area.width - 2.0 * pad;
        let mut y = tile.y + side + m.score_card_head_gap * s;
        for cells in [ACCURACY..JUDGEMENTS, JUDGEMENTS..CELLS] {
            let count = cells
                .clone()
                .filter(|&i| !self.values[i].text.is_empty())
                .count();
            let width = (inner - gap * count.saturating_sub(1) as f32) / count.max(1) as f32;
            let mut x = area.x + pad;
            for i in cells.filter(|&i| !self.values[i].text.is_empty()) {
                let cell = Rect {
                    x,
                    y,
                    width,
                    height,
                };
                (p.rect)(&cell, theme.bg[1], Look::Radius(m.score_tile_radius));
                let left = x + m.score_card_box_pad_x * s;
                let top = y + m.score_card_box_pad_y * s;
                let caption = &self.captions[i];
                let ink = match i.checked_sub(JUDGEMENTS) {
                    Some(n) => {
                        let [r, g, b] = JUDGEMENT_INKS[n];
                        Color { r, g, b, a: 1.0 }
                    }
                    None => dim,
                };
                (p.text)(caption, left, top + caption.layout.height() / 2.0, ink);
                let value = &self.values[i];
                (p.text)(
                    value,
                    left,
                    top + caption.layout.height() + value.layout.height() / 2.0,
                    theme.text,
                );
                x += width + gap;
            }
            y += height + gap;
        }
        if !self.mods.text.is_empty() {
            let height = m.score_card_mods_height * s;
            let centre = y - gap + m.score_card_mods_gap * s + height / 2.0;
            let end = push_badge(p, &self.mods, area.x + pad, centre, theme, s);
            if !self.speed.text.is_empty() {
                (p.text)(&self.speed, end + m.score_badge_gap * s, centre, dim);
            }
        }
    }

    fn push_menu<P, R, L, I>(
        &self,
        p: &mut CardPainter<'_, P, R, L, I>,
        menu: &ScoreMenu,
        layout: &SongSelectLayout,
        theme: &Theme,
    ) where
        P: FnMut(&Rect, f32, Color, &[crate::theme::Shadow]),
        R: FnMut(&Rect, Color, Look),
        L: FnMut(&Line, f32, f32, Color),
        I: FnMut(&Rect, Color, Icon),
    {
        let m = &theme.song_mock;
        let s = layout.scale;
        let card = menu.rect(layout, theme);
        push_plate(p, &card, m.list_radius * s, theme, s, &[m.shadow_list]);
        for item in menu.items() {
            let row = menu.item_rect(item, layout, theme);
            let enabled = menu.enabled(item);
            if menu.item == Some(item) && enabled {
                (p.rect)(
                    &row,
                    faded(Color::WHITE, 0.06),
                    Look::Radius(m.list_row_radius),
                );
            }
            let ink = if enabled {
                theme.text
            } else {
                faded(theme.text, 0.38)
            };
            let (icon, label) = match item {
                ScoreItem::UseMods => (Icon::Copy, &self.use_mods),
                ScoreItem::ShowFile => (Icon::Library, &self.show_file),
            };
            let centre = row.y + row.height / 2.0;
            let side = m.list_icon * s / ICON_SHARE;
            let x = row.x + m.list_row_pad * s;
            (p.icon)(
                &Rect {
                    x: x + (m.list_icon * s - side) / 2.0,
                    y: centre - side / 2.0,
                    width: side,
                    height: side,
                },
                ink,
                icon,
            );
            (p.text)(label, x + (m.list_icon + m.list_icon_gap) * s, centre, ink);
            if item == ScoreItem::UseMods && !self.menu_mods.text.is_empty() {
                let width = self.menu_mods.layout.width() + 2.0 * m.score_badge_pad * s;
                let right = row.x + row.width - m.list_row_pad * s;
                push_badge(p, &self.menu_mods, right - width, centre, theme, s);
            }
        }
    }
}

/// The rank letter's size as a part of its tile.
const RANK_PART: f32 = 0.44;
/// The middles of the card's two header lines, as parts of the tile's height.
const HEAD_TOP_LINE: f32 = 0.32;
const HEAD_BOTTOM_LINE: f32 = 0.74;
/// The speed's size as a part of the figures'.
const SPEED_PART: f32 = 1.04;
/// How much of its box an icon fills, as the screen draws them.
const ICON_SHARE: f32 = 0.85;

/// An opaque card with a thin light edge and `shadows`.
fn push_plate<P, R, L, I>(
    p: &mut CardPainter<'_, P, R, L, I>,
    area: &Rect,
    radius: f32,
    theme: &Theme,
    scale: f32,
    shadows: &[crate::theme::Shadow],
) where
    P: FnMut(&Rect, f32, Color, &[crate::theme::Shadow]),
    R: FnMut(&Rect, Color, Look),
    L: FnMut(&Line, f32, f32, Color),
    I: FnMut(&Rect, Color, Icon),
{
    let edge = scale.max(1.0);
    let bg = theme.bg[2];
    let light = |c: f32| c + (1.0 - c) * 0.06;
    (p.panel)(
        area,
        radius,
        Color {
            r: light(bg.r),
            g: light(bg.g),
            b: light(bg.b),
            a: 1.0,
        },
        shadows,
    );
    (p.panel)(
        &Rect {
            x: area.x + edge,
            y: area.y + edge,
            width: (area.width - 2.0 * edge).max(0.0),
            height: (area.height - 2.0 * edge).max(0.0),
        },
        (radius - edge).max(0.0),
        Color { a: 1.0, ..bg },
        &[],
    );
}

/// The mods' badge with its left edge at `x`; returns its right edge.
fn push_badge<P, R, L, I>(
    p: &mut CardPainter<'_, P, R, L, I>,
    line: &Line,
    x: f32,
    centre: f32,
    theme: &Theme,
    scale: f32,
) -> f32
where
    P: FnMut(&Rect, f32, Color, &[crate::theme::Shadow]),
    R: FnMut(&Rect, Color, Look),
    L: FnMut(&Line, f32, f32, Color),
    I: FnMut(&Rect, Color, Icon),
{
    let m = &theme.song_mock;
    let width = line.layout.width() + 2.0 * m.score_badge_pad * scale;
    let height = line.layout.height() + 2.0 * m.score_badge_pad_y * scale;
    (p.rect)(
        &Rect {
            x,
            y: centre - height / 2.0,
            width,
            height,
        },
        faded(theme.highlight, 0.18),
        Look::Radius(m.score_badge_radius),
    );
    (p.text)(line, x + m.score_badge_pad * scale, centre, theme.highlight);
    x + width
}

/// The score's mods as the badge writes them: "HD DT".
fn write_mods(text: &mut String, score: &ScoreRow) {
    text.clear();
    for (i, acronym) in score.mods.iter().enumerate() {
        if i > 0 {
            text.push(' ');
        }
        text.push_str(acronym);
    }
}

#[cfg(test)]
#[path = "score_card_tests.rs"]
mod tests;
