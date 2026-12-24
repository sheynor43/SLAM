//! The notification centre (ADR-0210). Drawing and hit testing share prepared, wrapped
//! text and card geometry; only history changes, resizing and relocalization lay out text.

use std::sync::Arc;

use slam_render::{
    Color,
    atlas::AtlasRegion,
    shape::{Shape, ShapeBatch},
    sprite::SpriteBatch,
};
use slam_text::{FontRegistry, GlyphCache, Icon};

use crate::anim::{Towards, ease_in_out_cubic, ease_out_cubic};
use crate::menu::{
    Rect,
    view::{Face, Line, Typesetter},
};
use crate::text::{push_icon, push_text};
use crate::theme::{Animations, Theme, faded, typography};
use crate::toast::push_soft_shadow;
use crate::toolbar::{ToolbarStyle, surfaces};
use crate::widgets::{Look, draw, icon_centring, optical_top, push_shadow};

mod motion;
pub use motion::{CardVisual, GroupVisual, MAX_MOTION_CARDS};
use motion::{GROUPS, ListMotion};

// The mockup's sizes at the menu scale 1 and 1080p, in the theme's 768-high units. The panel
// stands across from the settings' and takes its type steps (ADR-0215), so that the two read
// as one.
const fn units(px: f32) -> f32 {
    typography::units(px)
}
const WIDTH: f32 = units(625.0);
/// The panel's padding on every side.
const PAD: f32 = units(30.0);
const TITLE: f32 = typography::settings::TITLE;
const HEADER_HEIGHT: f32 = units(48.0);
const CLEAR: f32 = typography::settings::BODY;
const CHIP_TEXT: f32 = typography::settings::VALUE;
const CHIP_HEIGHT: f32 = units(42.0);
const CHIP_PAD: f32 = units(18.0);
const CHIP_GAP: f32 = units(10.0);
const CHIPS_TOP: f32 = units(18.0);
const CHIP_RADIUS: f32 = units(11.0);
const HEADING: f32 = units(16.0);
const HEADING_TOP: f32 = units(22.0);
const HEADING_GAP: f32 = units(10.0);
const HEADING_INDENT: f32 = units(5.0);
const TRACKING: f32 = units(1.6);
const CARD_RADIUS: f32 = units(16.0);
const ROW_PAD_X: f32 = units(22.0);
/// Room above the title's capitals and below the lowest ink of a row.
const ROW_PAD_INK: f32 = units(20.0);
const ROW_HEIGHT: f32 = units(84.0);
const PROGRESS_ROW_HEIGHT: f32 = units(76.0);
const ICON: f32 = units(27.0);
const ICON_GAP: f32 = units(17.0);
const ROW_TITLE: f32 = typography::settings::SEARCH;
const DETAIL: f32 = typography::settings::VALUE;
const TIME: f32 = typography::settings::SMALL;
const LINE_GAP: f32 = units(3.0);
const DOT: f32 = units(9.0);
const DOT_GAP: f32 = units(10.0);
const TIME_GAP: f32 = units(10.0);
const ACTION_GAP: f32 = units(14.0);
const HIT_PAD: f32 = units(8.0);
const PROGRESS: f32 = units(6.0);
const PROGRESS_TOP: f32 = units(11.0);
const DIVIDER: f32 = units(1.25);
const TRACK: f32 = units(5.0);
/// Half of the capitals' height in an em (see [`optical_top`]).
const CAP_HALF: f32 = 0.35;

fn rounded(white: AtlasRegion, rect: Rect, radius: f32, fill: Color) -> Shape {
    Shape {
        radius,
        ..Shape::new(
            white.texture,
            white.uv,
            [rect.x, rect.y],
            [rect.width, rect.height],
            fill,
        )
    }
}

/// The card a notification is listed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationGroup {
    InProgress,
    Screenshots,
    Import,
    System,
}
impl NotificationGroup {
    fn index(self) -> usize {
        match self {
            Self::InProgress => 0,
            Self::Screenshots => 1,
            Self::Import => 2,
            Self::System => 3,
        }
    }
}

/// What the category chips show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotificationFilter {
    #[default]
    All,
    /// Imported files and the work under way.
    Downloads,
    Screenshots,
    System,
}
impl NotificationFilter {
    pub const ALL: [Self; 4] = [Self::All, Self::Downloads, Self::Screenshots, Self::System];

    fn index(self) -> usize {
        match self {
            Self::All => 0,
            Self::Downloads => 1,
            Self::Screenshots => 2,
            Self::System => 3,
        }
    }

    pub fn shows(self, group: NotificationGroup) -> bool {
        use NotificationGroup as G;
        match self {
            Self::All => true,
            Self::Downloads => matches!(group, G::InProgress | G::Import),
            Self::Screenshots => group == G::Screenshots,
            Self::System => group == G::System,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotificationKind {
    #[default]
    Info,
    Success,
    Warning,
    Error,
}
impl NotificationKind {
    pub(crate) fn colour(self, theme: &Theme) -> Color {
        match self {
            Self::Info => theme.accent,
            Self::Success => theme.success,
            Self::Warning => theme.warning,
            Self::Error => theme.error,
        }
    }
    pub(crate) fn icon(self) -> Icon {
        match self {
            Self::Info => Icon::Bell,
            Self::Success => Icon::Check,
            Self::Warning => Icon::Warning,
            Self::Error => Icon::Warning,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NotificationItem {
    pub id: u64,
    pub group: NotificationGroup,
    pub title: String,
    pub body: String,
    pub time: String,
    pub action: Option<String>,
    pub read: bool,
    pub kind: NotificationKind,
    pub icon: Option<Icon>,
    pub progress: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct NotificationLabels {
    pub title: String,
    pub clear: String,
    pub empty: String,
    /// The cards' headings, by [`NotificationGroup`].
    pub groups: [String; 4],
    /// The chips, by [`NotificationFilter`].
    pub filters: [String; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationAction {
    None,
    Close,
    ClearAll,
    ClearThrough(u64),
    Remove(u64),
    Open(u64),
    Action(u64),
    Filter(NotificationFilter),
}

#[derive(Clone, Copy, Debug)]
pub struct NotificationPanelFrame {
    pub open: bool,
    pub openness: f32,
    pub scroll: f32,
    pub cursor: [f32; 2],
    pub opened_at_ns: u64,
    pub filter: NotificationFilter,
    /// The list shown before, how visible it still is and where it was scrolled to.
    pub previous: NotificationFilter,
    pub leaving: f32,
    pub previous_scroll: f32,
    /// Where the chips' fill is, in chips from the left.
    pub chip: f32,
    pub rows: [CardVisual; MAX_MOTION_CARDS],
    pub cards: [GroupVisual; GROUPS],
}

impl Default for NotificationPanelFrame {
    fn default() -> Self {
        Self {
            open: false,
            openness: 0.0,
            scroll: 0.0,
            cursor: [0.0; 2],
            opened_at_ns: 0,
            filter: NotificationFilter::All,
            previous: NotificationFilter::All,
            leaving: 0.0,
            previous_scroll: 0.0,
            chip: 0.0,
            rows: [CardVisual::default(); MAX_MOTION_CARDS],
            cards: [GroupVisual::default(); GROUPS],
        }
    }
}

impl NotificationPanelFrame {
    fn row(&self, index: usize) -> CardVisual {
        self.rows.get(index).copied().unwrap_or_default()
    }
}

/// A row's content; positions are relative to the row's top left corner.
struct PreparedItem {
    item: NotificationItem,
    title: Line,
    body: Line,
    time: Line,
    action: Option<Line>,
    height: f32,
    icon: Rect,
    title_at: [f32; 2],
    dot: [f32; 2],
    body_at: [f32; 2],
    time_at: [f32; 2],
    action_at: [f32; 2],
    action_hit: Option<Rect>,
    progress_rect: Option<Rect>,
    /// The first of its card: no hairline above.
    first: bool,
    /// Where the row is under each filter, or not listed.
    ys: [Option<f32>; 4],
}

#[derive(Clone, Copy, Debug)]
struct CardSpan {
    heading_y: f32,
    top: f32,
    bottom: f32,
}

/// Shared immutable content. Rectangles are in pixels at the settled panel position.
pub struct NotificationContent {
    title: Line,
    clear: Line,
    empty: Line,
    headings: [Line; GROUPS],
    counts: [Line; GROUPS],
    chip_lines: [Line; 4],
    chips: [Rect; 4],
    items: Vec<PreparedItem>,
    cards: [[Option<CardSpan>; GROUPS]; 4],
    panel: Rect,
    title_at: [f32; 2],
    clear_at: [f32; 2],
    clear_rect: Rect,
    /// The line of the title and "Clear".
    #[cfg(test)]
    header: Rect,
    list: Rect,
    bottoms: [f32; 4],
    scale: f32,
}

/// The first and last baselines of a laid out text.
pub(crate) fn baselines(line: &Line) -> (f32, f32) {
    let lines = line.layout.lines();
    let fallback = line.layout.height();
    (
        lines.first().map_or(fallback, |l| l.baseline),
        lines.last().map_or(fallback, |l| l.baseline),
    )
}

fn face(size: f32, weight: u16) -> Face {
    Face {
        size,
        weight,
        width: slam_text::NORMAL_WIDTH,
    }
}

impl NotificationContent {
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        mut items: Vec<NotificationItem>,
        labels: NotificationLabels,
        registry: Arc<FontRegistry>,
        theme: &Theme,
        width: f32,
        height: f32,
    ) -> Self {
        // Fit the panel even in a very narrow window at the largest menu zoom.
        let scale = theme.scale(height).min(width / WIDTH).max(0.01);
        let panel_width = (WIDTH * scale).min(width).max(0.0);
        // Over the toolbar, the window's whole height, as the settings panel.
        let panel = Rect {
            x: width - panel_width,
            y: 0.0,
            width: panel_width,
            height,
        };
        let pad = PAD * scale;
        let inner = (panel.width - 2.0 * pad).max(0.0);
        let mut set = Typesetter::new(registry, theme.font_weight);

        // The work under way first, then the cards by their newest notice.
        let mut rank = [usize::MAX; GROUPS];
        for (i, item) in items.iter().enumerate() {
            let g = item.group.index();
            rank[g] = rank[g].min(i + 1);
        }
        rank[NotificationGroup::InProgress.index()] = 0;
        items.sort_by_key(|item| rank[item.group.index()]);

        // The header: the title and "Clear" on one baseline.
        let header = Rect {
            x: panel.x + pad,
            y: panel.y + pad,
            width: inner,
            height: HEADER_HEIGHT * scale,
        };
        let mut clear = Line::new(&labels.clear);
        set.lay_out_wrapped(
            &mut clear,
            face(CLEAR * scale, theme.semibold_weight),
            inner * 0.45,
        );
        let mut title = Line::new(&labels.title);
        set.lay_out_wrapped(
            &mut title,
            face(TITLE * scale, theme.semibold_weight),
            (inner - clear.layout.width() - 2.0 * ACTION_GAP * scale).max(0.0),
        );
        let title_at = [
            header.x,
            optical_top(&title.layout, header.y + header.height / 2.0),
        ];
        let clear_at = [
            header.x + header.width - clear.layout.width(),
            title_at[1] + baselines(&title).0 - baselines(&clear).0,
        ];
        let clear_rect = Rect {
            x: clear_at[0] - HIT_PAD * scale,
            y: header.y,
            width: clear.layout.width() + 2.0 * HIT_PAD * scale,
            height: header.height,
        };

        // The chips, on as many lines as they need.
        let chip_face = face(CHIP_TEXT * scale, theme.semibold_weight);
        let mut chip_lines = [0, 1, 2, 3].map(|i| Line::new(&labels.filters[i]));
        let mut chips = [Rect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        }; 4];
        let mut x = header.x;
        let mut y = header.y + header.height + CHIPS_TOP * scale;
        for (line, chip) in chip_lines.iter_mut().zip(&mut chips) {
            set.lay_out_wrapped(line, chip_face, (inner - 2.0 * CHIP_PAD * scale).max(0.0));
            let w = line.layout.width() + 2.0 * CHIP_PAD * scale;
            if x > header.x && x + w > header.x + inner + 0.5 {
                x = header.x;
                y += (CHIP_HEIGHT + CHIP_GAP) * scale;
            }
            *chip = Rect {
                x,
                y,
                width: w,
                height: CHIP_HEIGHT * scale,
            };
            x += w + CHIP_GAP * scale;
        }
        let list_y = y + CHIP_HEIGHT * scale;
        let list = Rect {
            x: panel.x,
            y: list_y,
            width: panel.width,
            height: (height - list_y).max(0.0),
        };

        let mut empty = Line::new(&labels.empty);
        set.lay_out_wrapped(
            &mut empty,
            face(ROW_TITLE * scale, theme.font_weight),
            inner,
        );
        let mut headings = [0, 1, 2, 3].map(|i| Line::new(&labels.groups[i].to_uppercase()));
        let mut counts = [0, 1, 2, 3].map(|g| {
            let count = items.iter().filter(|item| item.group.index() == g).count();
            Line::new(&count.to_string())
        });
        for line in headings.iter_mut().chain(&mut counts) {
            set.lay_out_wrapped(line, face(HEADING * scale, typography::CAPS), inner);
        }
        for heading in &mut headings {
            let text = std::mem::take(&mut heading.text);
            heading.layout.track_heading(&text, TRACKING * scale);
            heading.text = text;
        }

        let mut prepared: Vec<PreparedItem> = Vec::with_capacity(items.len());
        let mut last = None;
        for item in items {
            let first = last != Some(item.group);
            last = Some(item.group);
            prepared.push(prepare_row(&mut set, theme, item, inner, scale, first));
        }

        let mut cards = [[None; GROUPS]; 4];
        let mut bottoms = [list.y; 4];
        for filter in NotificationFilter::ALL {
            let f = filter.index();
            let mut y = list.y;
            let mut current = None;
            for entry in &mut prepared {
                let group = entry.item.group;
                if !filter.shows(group) {
                    continue;
                }
                let g = group.index();
                if current != Some(g) {
                    current = Some(g);
                    y += HEADING_TOP * scale;
                    let heading_y = y;
                    y += headings[g].layout.height() + HEADING_GAP * scale;
                    cards[f][g] = Some(CardSpan {
                        heading_y,
                        top: y,
                        bottom: y,
                    });
                }
                entry.ys[f] = Some(y);
                y += entry.height;
                if let Some(card) = &mut cards[f][g] {
                    card.bottom = y;
                }
            }
            bottoms[f] = y + pad;
        }
        Self {
            title,
            clear,
            empty,
            headings,
            counts,
            chip_lines,
            chips,
            items: prepared,
            cards,
            panel,
            title_at,
            clear_at,
            clear_rect,
            #[cfg(test)]
            header,
            list,
            bottoms,
            scale,
        }
    }

    pub fn unread_count(&self) -> u16 {
        self.items
            .iter()
            .filter(|entry| !entry.item.read)
            .count()
            .min(u16::MAX as usize) as u16
    }
    pub fn items(&self) -> impl Iterator<Item = &NotificationItem> {
        self.items.iter().map(|entry| &entry.item)
    }
    pub fn screen_offset(&self, frame: &NotificationPanelFrame, theme: &Theme, width: f32) -> f32 {
        if theme.animations == Animations::Full && theme.effects && width > 0.0 {
            -frame.openness * self.panel.width * theme.settings_screen_shift / width
        } else {
            0.0
        }
    }
    fn has_history(&self) -> bool {
        self.items
            .iter()
            .any(|entry| entry.item.group != NotificationGroup::InProgress)
    }
    fn max_scroll(&self, filter: NotificationFilter) -> f32 {
        (self.bottoms[filter.index()] - self.list.y - self.list.height).max(0.0)
    }
    /// The settled rectangle of the row `index` under `filter`.
    fn row_rect(&self, index: usize, filter: NotificationFilter) -> Option<Rect> {
        let entry = self.items.get(index)?;
        entry.ys[filter.index()].map(|y| Rect {
            x: self.panel.x + PAD * self.scale,
            y,
            width: self.panel.width - 2.0 * PAD * self.scale,
            height: entry.height,
        })
    }
}

fn prepare_row(
    set: &mut Typesetter,
    theme: &Theme,
    item: NotificationItem,
    width: f32,
    scale: f32,
    first: bool,
) -> PreparedItem {
    let pad_x = ROW_PAD_X * scale;
    let text_x = pad_x + (ICON + ICON_GAP) * scale;
    let right = width - pad_x;
    let column = (right - text_x).max(0.0);
    let mut time = Line::new(&item.time);
    set.lay_out_wrapped(
        &mut time,
        face(TIME * scale, theme.font_weight),
        column * 0.45,
    );
    let time_room = if item.time.is_empty() {
        0.0
    } else {
        time.layout.width() + TIME_GAP * scale
    };
    let dot_room = if item.read {
        0.0
    } else {
        (DOT + DOT_GAP) * scale
    };
    let mut title = Line::new(&item.title);
    set.lay_out_wrapped(
        &mut title,
        face(ROW_TITLE * scale, theme.semibold_weight),
        (column - time_room - dot_room).max(0.0),
    );
    let mut action = item.action.as_ref().map(|label| Line::new(label));
    if let Some(line) = &mut action {
        set.lay_out_wrapped(line, face(DETAIL * scale, theme.semibold_weight), column);
    }
    // A long action goes on a line of its own.
    let mut beside = action
        .as_ref()
        .is_some_and(|line| line.layout.width() <= column * 0.45);
    let body_width = match &action {
        Some(line) if beside => (column - line.layout.width() - ACTION_GAP * scale).max(0.0),
        _ => column,
    };
    let mut body = Line::new(&item.body);
    set.lay_out_wrapped(
        &mut body,
        face(DETAIL * scale, theme.font_weight),
        body_width,
    );
    // A detail that would break only for the action's sake (a file's name) keeps its line.
    if beside && action.is_some() && body.layout.lines().len() > 1 {
        let mut whole = Line::new(&item.body);
        set.lay_out_wrapped(&mut whole, face(DETAIL * scale, theme.font_weight), column);
        if whole.layout.lines().len() == 1 {
            body = whole;
            beside = false;
        }
    }

    let title_size = ROW_TITLE * scale;
    let (title_base, title_last) = baselines(&title);
    // From the top of the title's capitals, at first as if the row began there.
    let title_y = CAP_HALF * 2.0 * title_size - title_base;
    let time_at = [
        right - time.layout.width(),
        title_y + title_base - baselines(&time).0,
    ];
    let mut bottom = title_y + title_last;
    let mut body_y = title_y + title.layout.height() + LINE_GAP * scale;
    let body_base = body_y + baselines(&body).0;
    let progress_rect = item.progress.map(|_| {
        let rect = Rect {
            x: text_x,
            y: title_y + title.layout.height() + PROGRESS_TOP * scale,
            width: column,
            height: PROGRESS * scale,
        };
        bottom = rect.y + rect.height;
        body_y = bottom + PROGRESS_TOP * scale;
        rect
    });
    if !item.body.is_empty() {
        bottom = bottom.max(body_y + baselines(&body).1);
    }
    let mut action_at = [0.0; 2];
    let action_hit = action.as_ref().map(|line| {
        let width = line.layout.width();
        let (base, last) = baselines(line);
        action_at = if beside {
            [right - width, body_base - base]
        } else {
            let y = if item.body.is_empty() {
                body_y
            } else {
                body_y + body.layout.height() + LINE_GAP * scale
            };
            [text_x, y]
        };
        bottom = bottom.max(action_at[1] + last);
        Rect {
            x: action_at[0] - HIT_PAD * scale,
            y: action_at[1] - HIT_PAD * scale / 2.0,
            width: width + 2.0 * HIT_PAD * scale,
            height: line.layout.height() + HIT_PAD * scale,
        }
    });
    let min = if item.progress.is_some() {
        PROGRESS_ROW_HEIGHT
    } else {
        ROW_HEIGHT
    } * scale;
    let ink_pad = ROW_PAD_INK * scale;
    let height = (bottom + 2.0 * ink_pad).max(min);
    // Equal room above the title's capitals and below the lowest ink.
    let dy = (height - bottom) / 2.0;
    let cap_centre = dy + CAP_HALF * title_size;
    let shift = |[x, y]: [f32; 2]| [x, y + dy];
    let lower = |r: Rect| Rect { y: r.y + dy, ..r };
    let title_width = title.layout.lines().first().map_or(0.0, |l| l.width);
    PreparedItem {
        icon: Rect {
            x: pad_x,
            // Between the title and what is under it, for both.
            y: (height - ICON * scale) / 2.0,
            width: ICON * scale,
            height: ICON * scale,
        },
        title_at: [text_x, title_y + dy],
        dot: [text_x + title_width + DOT_GAP * scale, cap_centre],
        body_at: shift([text_x, body_y]),
        time_at: shift(time_at),
        action_at: shift(action_at),
        action_hit: action_hit.map(lower),
        progress_rect: progress_rect.map(lower),
        height,
        first,
        ys: [None; 4],
        item,
        title,
        body,
        time,
        action,
    }
}

impl std::fmt::Debug for NotificationContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotificationContent")
            .field("items", &self.items.len())
            .field("panel", &self.panel)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NotificationPanel {
    open: bool,
    opened_at_ns: u64,
    openness: Towards,
    scroll_to: f32,
    scroll: Towards,
    cursor: [f32; 2],
    motion: ListMotion,
    /// Kept while the game runs.
    filter: NotificationFilter,
    previous: NotificationFilter,
    previous_scroll: f32,
    leaving: Towards,
    chip: Towards,
}

fn ns(ms: f32) -> u64 {
    (ms.max(0.0) as f64 * 1e6) as u64
}

impl NotificationPanel {
    pub fn new() -> Self {
        Self::default()
    }
    fn aim_openness(&mut self, open: bool, now_ns: u64, theme: &Theme) {
        let duration = |opening| {
            ns(if opening {
                theme.toolbar_popup_open_ms
            } else {
                theme.toolbar_popup_close_ms
            })
        };
        let current = self
            .openness
            .at(now_ns, duration(self.open), ease_out_cubic);
        self.openness = Towards::rest(current, now_ns);
        self.openness.aim(
            if open { 1.0 } else { 0.0 },
            now_ns,
            duration(open),
            ease_out_cubic,
        );
        self.open = open;
    }

    pub fn open(&mut self, now_ns: u64, theme: &Theme) {
        self.aim_openness(true, now_ns, theme);
        self.opened_at_ns = now_ns;
        self.scroll_to = 0.0;
        self.scroll = Towards::rest(0.0, now_ns);
        self.motion = ListMotion::default();
        self.leaving = Towards::rest(0.0, now_ns);
        self.chip = Towards::rest(self.filter.index() as f32, now_ns);
    }
    pub fn close(&mut self, now_ns: u64, theme: &Theme) {
        self.aim_openness(false, now_ns, theme);
        self.motion.cancel_drag();
    }
    pub fn filter(&self) -> NotificationFilter {
        self.filter
    }
    /// Shows another category: the lists cross-fade and the chips' fill slides over.
    pub fn set_filter(&mut self, filter: NotificationFilter, now_ns: u64, theme: &Theme) -> bool {
        if filter == self.filter {
            return false;
        }
        let switch = if theme.animations == Animations::Off {
            0
        } else {
            ns(theme.notification_switch_ms)
        };
        let scroll_ms = ns(theme.song_scrollbar_ease_ms);
        self.previous = self.filter;
        self.previous_scroll = self.scroll.at(now_ns, scroll_ms, ease_out_cubic);
        self.filter = filter;
        self.scroll_to = 0.0;
        self.scroll = Towards::rest(0.0, now_ns);
        self.leaving = Towards::rest(if switch == 0 { 0.0 } else { 1.0 }, now_ns);
        self.leaving.aim(0.0, now_ns, switch, ease_in_out_cubic);
        let index = filter.index() as f32;
        if theme.animations == Animations::Full {
            self.chip.aim(index, now_ns, switch, ease_in_out_cubic);
        } else {
            self.chip = Towards::rest(index, now_ns);
        }
        self.motion.rest_positions();
        true
    }
    /// The chip `step` to the right (left when negative), up to the ends.
    pub fn step_filter(&mut self, step: i32, now_ns: u64, theme: &Theme) -> bool {
        let index = (self.filter.index() as i32 + step).clamp(0, 3) as usize;
        self.set_filter(NotificationFilter::ALL[index], now_ns, theme)
    }
    pub fn frame(
        &self,
        now_ns: u64,
        theme: &Theme,
        content: &NotificationContent,
    ) -> NotificationPanelFrame {
        let duration = if self.open {
            theme.toolbar_popup_open_ms
        } else {
            theme.toolbar_popup_close_ms
        };
        let openness = if theme.animations == Animations::Off {
            if self.open { 1.0 } else { 0.0 }
        } else {
            self.openness.at(now_ns, ns(duration), ease_out_cubic)
        };
        let scroll = self
            .scroll
            .at(now_ns, ns(theme.song_scrollbar_ease_ms), ease_out_cubic)
            .clamp(0.0, content.max_scroll(self.filter));
        let switch = ns(theme.notification_switch_ms);
        let (leaving, chip) = if theme.animations == Animations::Off {
            (0.0, self.filter.index() as f32)
        } else {
            (
                self.leaving.at(now_ns, switch, ease_in_out_cubic),
                self.chip.at(now_ns, switch, ease_in_out_cubic),
            )
        };
        let (rows, cards) = self.motion.visuals(content, self.filter, now_ns, theme);
        NotificationPanelFrame {
            open: self.open,
            openness,
            scroll,
            cursor: self.cursor,
            opened_at_ns: self.opened_at_ns,
            filter: self.filter,
            previous: self.previous,
            leaving,
            previous_scroll: self.previous_scroll,
            chip,
            rows,
            cards,
        }
    }
    pub fn settled(&self, now_ns: u64, theme: &Theme, content: &NotificationContent) -> bool {
        self.open
            && (theme.animations == Animations::Off
                || now_ns.saturating_sub(self.opened_at_ns)
                    >= ns(row_delay(theme, content.items.len().saturating_sub(1))
                        + row_duration(theme)))
    }
    pub fn is_open(&self) -> bool {
        self.open
    }
    pub fn active(&self, now_ns: u64, theme: &Theme) -> bool {
        self.open
            || (theme.animations != Animations::Off
                && self
                    .openness
                    .at(now_ns, ns(theme.toolbar_popup_close_ms), ease_out_cubic)
                    > 0.0)
    }
    pub fn pointer(&mut self, point: [f32; 2]) {
        self.cursor = point;
    }
    pub fn replace_content(
        &mut self,
        old: Option<&NotificationContent>,
        content: &NotificationContent,
        now_ns: u64,
        theme: &Theme,
    ) {
        self.motion
            .replace(old, content, self.filter, now_ns, theme);
    }
    pub fn pointer_at(
        &mut self,
        point: [f32; 2],
        content: &NotificationContent,
        now_ns: u64,
        theme: &Theme,
    ) {
        self.cursor = point;
        self.motion.move_drag(point, content.scale);
        let action = self.press(point[0], point[1], content, now_ns, theme);
        self.motion.hover(action, now_ns, theme);
    }

    pub fn begin_press(
        &mut self,
        point: [f32; 2],
        content: &NotificationContent,
        now_ns: u64,
        theme: &Theme,
    ) -> NotificationAction {
        let action = self.press(point[0], point[1], content, now_ns, theme);
        self.motion.begin(action, point, content, now_ns)
    }

    pub fn release_press(
        &mut self,
        point: [f32; 2],
        content: &NotificationContent,
        now_ns: u64,
        theme: &Theme,
    ) -> NotificationAction {
        self.pointer_at(point, content, now_ns, theme);
        let action = self.press(point[0], point[1], content, now_ns, theme);
        self.motion.release(action, content, now_ns, theme)
    }

    pub fn poll_removal(&mut self, now_ns: u64, theme: &Theme, force: bool) -> NotificationAction {
        self.motion.poll(now_ns, theme, force)
    }

    pub fn wheel(&mut self, delta: f32, content: &NotificationContent, now_ns: u64, theme: &Theme) {
        if self.motion.dragging() {
            return;
        }
        let max = content.max_scroll(self.filter);
        self.scroll_to = (self.scroll_to.clamp(0.0, max) - delta).clamp(0.0, max);
        if theme.animations == Animations::Off {
            self.scroll = Towards::rest(self.scroll_to, now_ns);
        } else {
            self.scroll.aim(
                self.scroll_to,
                now_ns,
                ns(theme.song_scrollbar_ease_ms),
                ease_out_cubic,
            );
        }
    }
    pub fn press(
        &self,
        x: f32,
        y: f32,
        content: &NotificationContent,
        now_ns: u64,
        theme: &Theme,
    ) -> NotificationAction {
        if !self.open {
            return NotificationAction::None;
        }
        let frame = self.frame(now_ns, theme, content);
        let x = x - slide(&frame, content, theme);
        if !content.panel.contains(x, y) {
            return NotificationAction::Close;
        }
        if content.has_history() && content.clear_rect.contains(x, y) {
            return NotificationAction::ClearAll;
        }
        if let Some(filter) = NotificationFilter::ALL
            .into_iter()
            .zip(&content.chips)
            .find_map(|(filter, chip)| chip.contains(x, y).then_some(filter))
        {
            return NotificationAction::Filter(filter);
        }
        if !content.list.contains(x, y) {
            return NotificationAction::None;
        }
        let mut shown = 0;
        for (index, entry) in content.items.iter().enumerate() {
            let Some(rect) = content.row_rect(index, frame.filter) else {
                continue;
            };
            let progress = row_openness(&frame, shown, now_ns, theme);
            shown += 1;
            let visual = frame.row(index);
            let x = x - row_slide(progress, content.scale, theme) - visual.dx;
            let y = y + frame.scroll - visual.dy;
            // A row hardly seen yet (the list opens, or another category comes in) is not
            // what the player pressed.
            if progress * visual.alpha < 0.5 || !rect.contains(x, y) {
                continue;
            }
            return if entry
                .action_hit
                .is_some_and(|action| action.contains(x - rect.x, y - rect.y))
            {
                NotificationAction::Action(entry.item.id)
            } else {
                NotificationAction::Open(entry.item.id)
            };
        }
        NotificationAction::None
    }
}

fn row_delay(theme: &Theme, index: usize) -> f32 {
    if theme.animations == Animations::Full {
        theme.toolbar_popup_open_ms * 0.33 + theme.player_queue_stagger_ms * index.min(7) as f32
    } else {
        0.0
    }
}
fn row_duration(theme: &Theme) -> f32 {
    theme.toolbar_popup_open_ms * 0.8
}
fn row_openness(frame: &NotificationPanelFrame, index: usize, now_ns: u64, theme: &Theme) -> f32 {
    if theme.animations == Animations::Off {
        return 1.0;
    }
    let delay = ns(row_delay(theme, index));
    ease_out_cubic(crate::anim::progress(
        frame.opened_at_ns.saturating_add(delay),
        now_ns,
        ns(row_duration(theme)),
    ))
}
fn row_slide(openness: f32, scale: f32, theme: &Theme) -> f32 {
    if theme.animations == Animations::Full {
        (1.0 - openness) * 2.0 * PAD * scale
    } else {
        0.0
    }
}

fn slide(frame: &NotificationPanelFrame, content: &NotificationContent, theme: &Theme) -> f32 {
    if theme.animations == Animations::Full {
        (1.0 - frame.openness) * content.panel.width
    } else {
        0.0
    }
}
fn shifted(rect: Rect, dx: f32, dy: f32) -> Rect {
    Rect {
        x: rect.x + dx,
        y: rect.y + dy,
        ..rect
    }
}

pub struct NotificationView {
    theme: Theme,
}
impl NotificationView {
    pub fn new(theme: Theme) -> Self {
        Self { theme }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        frame: &NotificationPanelFrame,
        content: &NotificationContent,
        now_ns: u64,
        white: AtlasRegion,
    ) {
        if frame.openness <= 0.0 {
            return;
        }
        let theme = &self.theme;
        let scale = content.scale;
        let dx = slide(frame, content, theme);
        let fade = frame.openness;
        let panel = shifted(content.panel, dx, 0.0);
        let backdrop = Rect {
            x: 0.0,
            y: panel.y,
            width: content.panel.x + content.panel.width,
            height: panel.height,
        };
        draw(
            shapes,
            white,
            &backdrop,
            faded(theme.settings_dim_fill, fade),
            Look::Plain,
            theme,
            scale,
        );
        let panel_alpha = if theme.animations == Animations::Full {
            1.0
        } else {
            fade
        };
        if theme.toolbar_style == ToolbarStyle::Fade {
            // The Fade style's popup surface: the same denser gradient and shadow as the
            // toolbar's lists, square at the window's edge.
            let plate = rounded(
                white,
                panel,
                0.0,
                faded(theme.widget_popup_fill, panel_alpha),
            );
            push_shadow(shapes, &plate, theme, scale, panel_alpha);
            surfaces::fill(shapes, &plate, surfaces::Surface::Popup, theme);
        } else {
            push_soft_shadow(
                shapes,
                white,
                panel,
                0.0,
                theme.notice_panel_shadow,
                theme,
                scale,
                panel_alpha,
            );
            shapes.push_shape(&rounded(
                white,
                panel,
                0.0,
                faded(theme.bg[0], 0.95 * panel_alpha),
            ));
        }
        let ink = |colour| faded(colour, fade);
        push_text(
            text,
            &content.title.layout,
            [content.title_at[0] + dx, content.title_at[1]],
            ink(theme.text),
            glyphs,
            theme,
        );
        let clear = shifted(content.clear_rect, dx, 0.0);
        if content.has_history() && clear.contains(frame.cursor[0], frame.cursor[1]) {
            shapes.push_shape(&rounded(
                white,
                clear,
                CHIP_RADIUS * scale,
                ink(theme.bg[2]),
            ));
        }
        push_text(
            text,
            &content.clear.layout,
            [content.clear_at[0] + dx, content.clear_at[1]],
            ink(if content.has_history() {
                theme.primary_light
            } else {
                theme.disabled_text
            }),
            glyphs,
            theme,
        );
        self.push_chips(shapes, text, glyphs, frame, content, dx, fade, white);

        let from = (shapes.len(), text.len());
        if frame.leaving > 0.0 {
            self.push_list(
                shapes,
                text,
                glyphs,
                frame,
                content,
                now_ns,
                white,
                frame.previous,
                frame.previous_scroll,
                fade * frame.leaving,
                false,
            );
        }
        self.push_list(
            shapes,
            text,
            glyphs,
            frame,
            content,
            now_ns,
            white,
            frame.filter,
            frame.scroll,
            fade * (1.0 - frame.leaving),
            true,
        );
        let bottom = content.list.y + content.list.height;
        shapes.clip_y_from(from.0, content.list.y, bottom);
        text.clip_y_from(from.1, content.list.y, bottom);

        let max_scroll = content.max_scroll(frame.filter);
        if max_scroll > 0.0 {
            let list_h = content.list.height;
            let thumb_h = (list_h * list_h / (max_scroll + list_h))
                .max(TRACK * scale)
                .min(list_h);
            let thumb = Rect {
                x: panel.x + panel.width - TRACK * scale,
                y: content.list.y + (list_h - thumb_h) * (frame.scroll / max_scroll),
                width: TRACK * scale,
                height: thumb_h,
            };
            draw(
                shapes,
                white,
                &thumb,
                faded(theme.disabled_text, 0.55 * fade),
                Look::Pill,
                theme,
                scale,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_chips(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        frame: &NotificationPanelFrame,
        content: &NotificationContent,
        dx: f32,
        fade: f32,
        white: AtlasRegion,
    ) {
        let theme = &self.theme;
        let radius = CHIP_RADIUS * content.scale;
        let full = theme.animations == Animations::Full;
        // How much of the accent each chip has: by the fill's place when it slides, by the
        // cross-fade when it does not.
        let lit = |i: usize| {
            if full {
                (1.0 - (frame.chip - i as f32).abs()).max(0.0)
            } else if i == frame.filter.index() {
                1.0 - frame.leaving
            } else if i == frame.previous.index() {
                frame.leaving
            } else {
                0.0
            }
        };
        for (i, chip) in content.chips.iter().enumerate() {
            let chip = shifted(*chip, dx, 0.0);
            let fill = if chip.contains(frame.cursor[0], frame.cursor[1]) {
                theme.bg[3]
            } else {
                theme.bg[2]
            };
            shapes.push_shape(&rounded(white, chip, radius, faded(fill, fade)));
            if !full && lit(i) > 0.0 {
                shapes.push_shape(&rounded(
                    white,
                    chip,
                    radius,
                    faded(theme.primary, fade * lit(i)),
                ));
            }
        }
        if full {
            let at = frame.chip.clamp(0.0, 3.0);
            let (low, t) = (at.floor() as usize, at.fract());
            let (a, b) = (content.chips[low], content.chips[(low + 1).min(3)]);
            let mix = |a: f32, b: f32| a + (b - a) * t;
            let pill = Rect {
                x: mix(a.x, b.x) + dx,
                y: mix(a.y, b.y),
                width: mix(a.width, b.width),
                height: a.height,
            };
            shapes.push_shape(&rounded(white, pill, radius, faded(theme.primary, fade)));
        }
        for (i, (line, chip)) in content.chip_lines.iter().zip(&content.chips).enumerate() {
            let [cx, cy] = chip.centre();
            let colour = Color::mix(theme.notice_detail, theme.text, lit(i));
            push_text(
                text,
                &line.layout,
                [
                    cx + dx - line.layout.width() / 2.0,
                    optical_top(&line.layout, cy),
                ],
                faded(colour, fade),
                glyphs,
                theme,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_list(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        frame: &NotificationPanelFrame,
        content: &NotificationContent,
        now_ns: u64,
        white: AtlasRegion,
        filter: NotificationFilter,
        scroll: f32,
        fade: f32,
        // The list in force: it has the motion of its rows and takes the pointer.
        live: bool,
    ) {
        if fade <= 0.0 {
            return;
        }
        let theme = &self.theme;
        let scale = content.scale;
        let dx = slide(frame, content, theme);
        let dy = -scroll;
        let f = filter.index();
        let card_x = content.panel.x + PAD * scale;
        let card_width = content.panel.width - 2.0 * PAD * scale;
        let radius = CARD_RADIUS * scale;
        let bottom = content.list.y + content.list.height;
        let shown = |index: usize| content.items[index].ys[f].is_some();
        if !(0..content.items.len()).any(shown) {
            push_text(
                text,
                &content.empty.layout,
                [card_x + dx, content.list.y + PAD * scale],
                faded(theme.notice_detail, fade),
                glyphs,
                theme,
            );
            return;
        }
        // Each card under its rows, with its heading; `first` is the card's first row's
        // place among the shown ones, which its opening follows.
        let mut row = 0;
        let mut card_of: Option<(Rect, f32)> = None;
        let mut current = None;
        for (index, entry) in content.items.iter().enumerate() {
            let Some(y) = entry.ys[f] else {
                continue;
            };
            let progress = row_openness(frame, row, now_ns, theme);
            row += 1;
            let group = entry.item.group.index();
            if current != Some(group) {
                current = Some(group);
                card_of = None;
                if let Some(span) = content.cards[f][group] {
                    let motion = if live {
                        frame.cards[group]
                    } else {
                        GroupVisual::default()
                    };
                    let alpha = fade * progress * motion.alpha;
                    let slide_x = dx + row_slide(progress, scale, theme);
                    let top = span.top + motion.top + dy;
                    let card = Rect {
                        x: card_x + slide_x,
                        y: top,
                        width: card_width,
                        height: (span.bottom + motion.bottom + dy - top).max(0.0),
                    };
                    let heading = &content.headings[group];
                    let heading_at = [
                        card_x + HEADING_INDENT * scale + slide_x,
                        span.heading_y + motion.top + dy,
                    ];
                    push_text(
                        text,
                        &heading.layout,
                        heading_at,
                        faded(theme.notice_detail, alpha),
                        glyphs,
                        theme,
                    );
                    push_text(
                        text,
                        &content.counts[group].layout,
                        [
                            heading_at[0] + heading.layout.width() + DOT_GAP * scale,
                            heading_at[1],
                        ],
                        faded(theme.notice_faint, alpha),
                        glyphs,
                        theme,
                    );
                    // On the Fade style's tinted panel a plate of the background would be a
                    // dark hole: a light wash instead.
                    let tinted = theme.toolbar_style == ToolbarStyle::Fade;
                    let fill = if tinted {
                        faded(theme.text, 0.055 * alpha)
                    } else {
                        faded(theme.bg[1], alpha)
                    };
                    if !tinted {
                        push_soft_shadow(
                            shapes,
                            white,
                            card,
                            radius,
                            theme.notice_card_shadow,
                            theme,
                            scale,
                            alpha,
                        );
                    }
                    shapes.push_shape(&rounded(white, card, radius, fill));
                    card_of = Some((card, alpha));
                }
            }
            if progress <= 0.0 {
                continue;
            }
            let visual = if live {
                frame.row(index)
            } else {
                CardVisual::default()
            };
            let origin = [
                card_x + dx + row_slide(progress, scale, theme) + visual.dx,
                y + dy + visual.dy,
            ];
            if origin[1] + entry.height <= content.list.y || origin[1] >= bottom {
                continue;
            }
            let fade = fade * progress * visual.alpha;
            let ink = |colour| faded(colour, fade);
            let at = |[x, y]: [f32; 2]| [origin[0] + x, origin[1] + y];
            let local = |r: Rect| shifted(r, origin[0], origin[1]);
            if !entry.first {
                let line = Rect {
                    x: origin[0] + ROW_PAD_X * scale,
                    y: origin[1],
                    width: card_width - 2.0 * ROW_PAD_X * scale,
                    height: (DIVIDER * scale).max(1.0),
                };
                draw(
                    shapes,
                    white,
                    &line,
                    ink(Color {
                        a: 0.06,
                        ..Color::rgb(1.0, 1.0, 1.0)
                    }),
                    Look::Plain,
                    theme,
                    scale,
                );
            }
            if live && visual.hover > 0.0 {
                // The card's own contour, cut to the row.
                if let Some((card, _)) = card_of {
                    let from = shapes.len();
                    shapes.push_shape(&rounded(
                        white,
                        shifted(card, visual.dx, 0.0),
                        radius,
                        ink(Color {
                            a: 0.04 * visual.hover.clamp(0.0, 1.0),
                            ..Color::rgb(1.0, 1.0, 1.0)
                        }),
                    ));
                    shapes.clip_y_from(from, origin[1], origin[1] + entry.height);
                }
            }
            let tone = if entry.item.progress.is_some() {
                theme.info
            } else {
                entry.item.kind.colour(theme)
            };
            let icon = local(entry.icon);
            let sign = entry.item.icon.unwrap_or_else(|| {
                if entry.item.progress.is_some() {
                    Icon::Download
                } else {
                    entry.item.kind.icon()
                }
            });
            let [right, down] = icon_centring(sign);
            push_icon(
                text,
                glyphs,
                sign,
                [icon.x + right * icon.width, icon.y + down * icon.width],
                icon.width,
                ink(tone),
                theme,
            );
            for (line, position, colour) in [
                (&entry.title, entry.title_at, theme.text),
                (&entry.body, entry.body_at, theme.notice_detail),
                (&entry.time, entry.time_at, theme.notice_faint),
            ] {
                push_text(text, &line.layout, at(position), ink(colour), glyphs, theme);
            }
            if !entry.item.read {
                let size = DOT * scale;
                let [x, y] = at(entry.dot);
                draw(
                    shapes,
                    white,
                    &Rect {
                        x,
                        y: y - size / 2.0,
                        width: size,
                        height: size,
                    },
                    ink(theme.primary),
                    Look::Pill,
                    theme,
                    scale,
                );
            }
            if let (Some(action), Some(hit)) = (&entry.action, entry.action_hit) {
                if live && visual.action_hover > 0.0 {
                    shapes.push_shape(&rounded(
                        white,
                        local(hit),
                        CHIP_RADIUS * scale,
                        ink(faded(theme.bg[3], visual.action_hover.clamp(0.0, 1.0))),
                    ));
                }
                push_text(
                    text,
                    &action.layout,
                    at(entry.action_at),
                    ink(theme.primary_light),
                    glyphs,
                    theme,
                );
            }
            if let (Some(value), Some(track)) = (entry.item.progress, entry.progress_rect) {
                let track = local(track);
                draw(
                    shapes,
                    white,
                    &track,
                    ink(theme.bg[4]),
                    Look::Pill,
                    theme,
                    scale,
                );
                draw(
                    shapes,
                    white,
                    &Rect {
                        width: track.width * value.clamp(0.0, 1.0),
                        ..track
                    },
                    ink(tone),
                    Look::Pill,
                    theme,
                    scale,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content(count: u64, theme: &Theme) -> NotificationContent {
        let labels = NotificationLabels {
            title: "Notifications".into(),
            clear: "Clear all".into(),
            empty: "Nothing here".into(),
            groups: [
                "In progress".into(),
                "Screenshots".into(),
                "Import".into(),
                "System".into(),
            ],
            filters: [
                "All".into(),
                "Downloads".into(),
                "Screenshots".into(),
                "System".into(),
            ],
        };
        let items = (0..count)
            .map(|id| NotificationItem {
                id,
                group: NotificationGroup::System,
                title: "Update ready".to_owned(),
                body: "A new version is available".repeat(3),
                time: "12:45".to_owned(),
                action: Some("Install".to_owned()),
                read: id == 1,
                kind: NotificationKind::Info,
                icon: None,
                progress: None,
            })
            .collect();
        NotificationContent::prepare(
            items,
            labels,
            Arc::new(FontRegistry::with_builtin()),
            theme,
            1280.0,
            720.0,
        )
    }

    #[test]
    fn the_panel_covers_the_toolbar_with_header_chips_and_list_in_order() {
        let theme = Theme::default();
        let content = content(0, &theme);
        assert_eq!(content.panel.y, 0.0);
        assert_eq!(content.panel.height, 720.0);
        assert!((content.panel.width - WIDTH * content.scale).abs() < 0.01);
        assert!(content.header.y > content.panel.y);
        assert!(content.chips[0].y > content.header.y + content.header.height);
        assert!(content.list.y >= content.chips[0].y + content.chips[0].height);
        // One left edge for the title and the chips; "Clear" ends at the right padding.
        assert_eq!(content.title_at[0], content.chips[0].x);
        let right = content.clear_at[0] + content.clear.layout.width();
        assert!((right - (content.header.x + content.header.width)).abs() < 0.01);
    }

    #[test]
    fn background_shares_the_settings_geometry_and_colour() {
        use slam_render::{Extent, Limits, Origin, atlas::UvRect, textures::TextureId};
        use slam_text::{GlyphAtlasConfig, glyph_atlas};

        let theme = Theme::default().with_shadow(0.0);
        let content = content(0, &theme);
        let frame = NotificationPanelFrame {
            openness: 1.0,
            ..Default::default()
        };
        let offset = content.screen_offset(&frame, &theme, 1280.0);
        assert!((offset * 1280.0 + content.panel.width * theme.settings_screen_shift).abs() < 0.01);
        let registry = Arc::new(FontRegistry::with_builtin());
        let mut glyphs = glyph_atlas(
            registry,
            &GlyphAtlasConfig::new(Limits {
                max_texture_size: 4096,
                max_uniform_block_size: 16384,
                max_uniform_buffer_slots: 12,
                max_texture_slots: 16,
            }),
        )
        .unwrap();
        let white = AtlasRegion {
            texture: TextureId(0),
            origin: Origin::new(0, 0),
            size: Extent::new(1, 1),
            uv: UvRect {
                u0: 0.0,
                v0: 0.0,
                u1: 1.0,
                v1: 1.0,
            },
        };
        let mut shapes = ShapeBatch::with_capacity(32);
        let mut text = SpriteBatch::with_capacity(256);
        NotificationView::new(theme).push(
            &mut shapes,
            &mut text,
            &mut glyphs,
            &frame,
            &content,
            0,
            white,
        );
        let vertices = shapes.vertices();
        let rgba = |colour: Color| [colour.r, colour.g, colour.b, colour.a];
        assert_eq!(vertices[0].colour, rgba(theme.settings_dim_fill));
        // Then the panel's own fill (the shadows are off): the darkest step, nearly opaque.
        assert_eq!(vertices[4].colour, rgba(faded(theme.bg[0], 0.95)));
        assert_eq!(vertices[4].params[0], 0.0);
    }

    #[test]
    fn rows_use_the_same_geometry_for_actions_and_drawing() {
        let theme = Theme::default().with_animations(Animations::Off, 1.0);
        let content = content(2, &theme);
        assert_eq!(content.unread_count(), 1);
        let mut panel = NotificationPanel::new();
        panel.open(100, &theme);
        let entry = &content.items[0];
        // A long detail wraps and the row grows with it.
        assert!(entry.body.layout.lines().len() > 1);
        assert!(entry.height > ROW_HEIGHT * content.scale);
        let [x, y] = action_centre(&content, 0);
        assert_eq!(
            panel.press(x, y, &content, 100, &theme),
            NotificationAction::Action(0)
        );
        let [x, y] = content.clear_rect.centre();
        assert_eq!(
            panel.press(x, y, &content, 100, &theme),
            NotificationAction::ClearAll
        );
    }

    #[test]
    fn swiping_distinguishes_click_short_drag_and_removal() {
        let theme = Theme::default();
        let content = content(3, &theme);
        let mut panel = NotificationPanel::new();
        panel.open(0, &theme);
        panel.replace_content(None, &content, 0, &theme);
        let entry = &content.items[0];
        let point = action_centre(&content, 0);
        let row = content.row_rect(0, NotificationFilter::All).unwrap();
        let start = 1_000_000_000;
        assert_eq!(
            panel.begin_press(point, &content, start, &theme),
            NotificationAction::None
        );
        assert_eq!(
            panel.release_press(point, &content, start + 1, &theme),
            NotificationAction::Action(entry.item.id)
        );

        panel.begin_press(point, &content, start + 2, &theme);
        let small = [point[0] + units(25.0) * content.scale, point[1]];
        panel.pointer_at(small, &content, start + 3, &theme);
        assert!(panel.frame(start + 3, &theme, &content).rows[0].dx > 0.0);
        assert_eq!(
            panel.release_press(small, &content, start + 4, &theme),
            NotificationAction::None
        );
        assert_eq!(
            panel.poll_removal(start + 4, &theme, true),
            NotificationAction::None
        );
        let later = start + 500_000_000;
        assert_eq!(panel.frame(later, &theme, &content).rows[0].dx, 0.0);

        panel.begin_press(point, &content, later, &theme);
        let end = [point[0] + row.width * 0.4, point[1]];
        panel.release_press(end, &content, later + 1, &theme);
        assert_eq!(
            panel.poll_removal(later + 1, &theme, false),
            NotificationAction::None
        );
        let mid = panel.frame(later + 120_000_000, &theme, &content).rows[0];
        assert!(mid.dx > row.width * 0.4 && mid.alpha < 1.0);
        assert_eq!(
            panel.poll_removal(later + 500_000_000, &theme, false),
            NotificationAction::Remove(entry.item.id)
        );
    }

    #[test]
    fn insert_and_remove_move_surviving_rows_from_their_old_positions() {
        let theme = Theme::default();
        let before = content(3, &theme);
        let mut after = content(2, &theme);
        // Keep cards 1 and 2, which now have the settled geometry of rows 0 and 1.
        for item in &mut after.items {
            item.item.id += 1;
        }
        let mut panel = NotificationPanel::new();
        panel.open(0, &theme);
        panel.replace_content(None, &before, 0, &theme);
        let start = 1_000_000_000;
        panel.replace_content(Some(&before), &after, start, &theme);
        let frame = panel.frame(start, &theme, &after);
        let y = |content: &NotificationContent, i| {
            content.row_rect(i, NotificationFilter::All).unwrap().y
        };
        assert!((y(&after, 0) + frame.rows[0].dy - y(&before, 1)).abs() < 0.01);
        // The card closes up with its rows: its lower edge starts where it was.
        let card = |content: &NotificationContent| content.cards[0][3].unwrap();
        let system = frame.cards[3];
        assert!((card(&after).bottom + system.bottom - card(&before).bottom).abs() < 0.01);
        assert_eq!(
            panel.frame(start + 500_000_000, &theme, &after).rows[0].dy,
            0.0
        );
        let next = start + 600_000_000;
        panel.replace_content(Some(&after), &before, next, &theme);
        let frame = panel.frame(next, &theme, &before);
        assert_eq!(frame.rows[0].alpha, 0.0);
        assert!(frame.rows[1].dy < 0.0);
        let final_frame = panel.frame(next + 500_000_000, &theme, &before);
        assert_eq!(final_frame.rows[0].alpha, 1.0);
        assert_eq!(final_frame.rows[1].dy, 0.0);
    }

    #[test]
    fn clear_and_live_tasks_respect_the_animation_mode() {
        for animations in [Animations::Full, Animations::Reduced, Animations::Off] {
            let theme = Theme::default().with_animations(animations, 1.0);
            let mut content = content(3, &theme);
            content.items[0].item.group = NotificationGroup::InProgress;
            let mut panel = NotificationPanel::new();
            panel.open(0, &theme);
            panel.replace_content(None, &content, 0, &theme);
            let time = 1_000_000_000;
            let point = content
                .row_rect(0, NotificationFilter::All)
                .unwrap()
                .centre();
            panel.begin_press(point, &content, time, &theme);
            panel.release_press([point[0] + 200.0, point[1]], &content, time + 1, &theme);
            assert_eq!(
                panel.poll_removal(time + 1, &theme, true),
                NotificationAction::None
            );
            panel.begin_press(content.clear_rect.centre(), &content, time + 2, &theme);
            let frame = panel.frame(time + 100_000_000, &theme, &content);
            assert_eq!(frame.rows[0].alpha, 1.0);
            assert!(frame.rows[1].alpha < 1.0);
            assert_eq!(
                panel.poll_removal(time + 1_000_000_000, &theme, false),
                NotificationAction::ClearThrough(2)
            );
        }
    }

    #[test]
    fn scroll_is_bounded_and_cards_do_not_take_clicks_through_header() {
        let theme = Theme::default().with_animations(Animations::Off, 1.0);
        let content = content(20, &theme);
        let mut panel = NotificationPanel::new();
        panel.open(0, &theme);
        panel.wheel(-100_000.0, &content, 0, &theme);
        assert_eq!(
            panel.frame(1, &theme, &content).scroll,
            content.max_scroll(NotificationFilter::All)
        );
        let [x, y] = content.header.centre();
        assert_eq!(
            panel.press(x, y, &content, 1, &theme),
            NotificationAction::None
        );
        assert_eq!(
            panel.press(0.0, 0.0, &content, 1, &theme),
            NotificationAction::Close
        );
    }

    fn action_centre(content: &NotificationContent, index: usize) -> [f32; 2] {
        let row = content.row_rect(index, content_filter()).unwrap();
        shifted(content.items[index].action_hit.unwrap(), row.x, row.y).centre()
    }

    fn content_filter() -> NotificationFilter {
        NotificationFilter::All
    }

    fn mixed(theme: &Theme) -> NotificationContent {
        let labels = NotificationLabels {
            title: "Notifications".into(),
            clear: "Clear".into(),
            empty: "Nothing here".into(),
            groups: ["Now", "Screenshots", "Import", "System"].map(String::from),
            filters: ["All", "Downloads", "Screenshots", "System"].map(String::from),
        };
        use NotificationGroup as G;
        let items = [G::Screenshots, G::Import, G::Screenshots, G::InProgress]
            .into_iter()
            .zip(1..)
            .map(|(group, id)| NotificationItem {
                id,
                group,
                title: "Title".into(),
                body: "Detail".into(),
                time: "12:45".into(),
                action: None,
                read: true,
                kind: NotificationKind::Info,
                icon: None,
                progress: (group == G::InProgress).then_some(0.5),
            })
            .collect();
        NotificationContent::prepare(
            items,
            labels,
            Arc::new(FontRegistry::with_builtin()),
            theme,
            1920.0,
            1080.0,
        )
    }

    #[test]
    fn work_under_way_leads_and_the_cards_follow_their_newest_notice() {
        let theme = Theme::default();
        let content = mixed(&theme);
        let ids: Vec<u64> = content.items().map(|item| item.id).collect();
        assert_eq!(ids, [4, 1, 3, 2]);
        assert_eq!(content.counts[1].text, "2");
        // Rows of one card touch; the second card starts under its own heading.
        let row = |i| content.row_rect(i, NotificationFilter::All).unwrap();
        assert_eq!(row(2).y, row(1).y + row(1).height);
        assert!(!content.items[2].first && content.items[1].first);
        assert!(row(3).y > row(2).y + row(2).height);
        // The mockup's row, at least 56 px at 1080p.
        assert!((row(1).height / content.scale / units(1.0) - 84.0).abs() < 1.0);
    }

    #[test]
    fn a_chip_filters_the_list_and_is_kept_over_reopening() {
        let theme = Theme::default();
        let content = mixed(&theme);
        let mut panel = NotificationPanel::new();
        panel.open(0, &theme);
        let now = 2_000_000_000;
        let chip = content.chips[1].centre();
        assert_eq!(
            panel.begin_press(chip, &content, now, &theme),
            NotificationAction::Filter(NotificationFilter::Downloads)
        );
        assert!(panel.set_filter(NotificationFilter::Downloads, now, &theme));
        let ids: Vec<u64> = (0..content.items.len())
            .filter(|&i| content.row_rect(i, NotificationFilter::Downloads).is_some())
            .map(|i| content.items[i].item.id)
            .collect();
        assert_eq!(ids, [4, 2]);
        // The fill slides and the lists cross-fade, slow at both ends.
        let at = |part: f32| {
            let ns = now + (f64::from(theme.notification_switch_ms * part) * 1e6) as u64;
            panel.frame(ns, &theme, &content)
        };
        assert_eq!(at(0.0).chip, 0.0);
        assert_eq!(at(0.0).leaving, 1.0);
        assert!(at(0.1).chip < 0.02);
        assert!((at(0.5).chip - 0.5).abs() < 0.01);
        assert_eq!(at(0.5).previous, NotificationFilter::All);
        assert_eq!(at(1.0).chip, 1.0);
        assert_eq!(at(1.0).leaving, 0.0);
        panel.close(now, &theme);
        panel.open(now * 2, &theme);
        assert_eq!(panel.filter(), NotificationFilter::Downloads);
        assert_eq!(panel.frame(now * 2, &theme, &content).chip, 1.0);
        // Arrows stop at the ends.
        assert!(panel.step_filter(-1, now * 2, &theme));
        assert!(!panel.step_filter(-1, now * 2, &theme));
        assert!(panel.step_filter(5, now * 2, &theme));
        assert_eq!(panel.filter(), NotificationFilter::System);
    }

    #[test]
    fn the_chips_change_at_once_or_only_fade_with_less_motion() {
        let content = mixed(&Theme::default());
        for (mode, leaving) in [(Animations::Off, false), (Animations::Reduced, true)] {
            let theme = Theme::default().with_animations(mode, 1.0);
            let mut panel = NotificationPanel::new();
            panel.open(0, &theme);
            panel.set_filter(NotificationFilter::Screenshots, 10, &theme);
            let frame = panel.frame(11, &theme, &content);
            assert_eq!(frame.chip, 2.0);
            assert_eq!(frame.leaving > 0.0, leaving);
        }
    }
}
