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

use crate::anim::{Towards, ease_out_cubic};
use crate::menu::{
    Rect,
    view::{Line, Typesetter},
};
use crate::theme::{Animations, Theme, faded, typography};
use crate::toolbar::{ToolbarStyle, surfaces};
use crate::widgets::{Look, draw, push_left, push_shadow};

mod motion;
use motion::ListMotion;
pub use motion::{CardVisual, MAX_MOTION_CARDS};

// The approved 1080p mockup's dimensions, expressed in the theme's 768-high units.
const fn units(px: f32) -> f32 {
    px * 768.0 / 1080.0
}
const WIDTH: f32 = units(600.0);
const PAD: f32 = units(24.0);
const CARD_PAD: f32 = units(16.0);
const CARD_GAP: f32 = units(12.0);
const ICON: f32 = units(48.0);
const ICON_GAP: f32 = units(16.0);
const GROUP_GAP: f32 = units(24.0);
const STRIP: f32 = units(4.0);
const PROGRESS: f32 = units(5.0);
const TRACK: f32 = units(5.0);

/// A notification's single rounded fill, with its accent clipped to the same contour.
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_card(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    rect: Rect,
    fill: Color,
    accent: Option<(f32, Color)>,
    theme: &Theme,
    scale: f32,
    shadow: bool,
) {
    let radius = if shadow {
        theme.panel_radius
    } else {
        theme.button_radius
    };
    let shape = Shape {
        radius: radius * scale,
        ..Shape::new(
            white.texture,
            white.uv,
            [rect.x, rect.y],
            [rect.width, rect.height],
            fill,
        )
    };
    if shadow {
        push_shadow(shapes, &shape, theme, scale, fill.a.min(1.0));
    }
    // A toast in the Fade style is on the surface of the toolbar's lists: its gradient,
    // with the accent strip drawn over it.
    let fade_surface = shadow && theme.toolbar_style == ToolbarStyle::Fade;
    if fade_surface {
        surfaces::fill(shapes, &shape, surfaces::Surface::Popup, theme);
    }
    if let Some((width, colour)) = accent {
        let shape = if fade_surface {
            Shape {
                colour: Color { a: 0.0, ..fill },
                ..shape
            }
        } else {
            shape
        };
        shapes.push_shape_with_left_fill(&shape, width, colour);
    } else if fade_surface {
    } else {
        shapes.push_shape(&shape);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationGroup {
    InProgress,
    Today,
    Earlier,
}
impl NotificationGroup {
    fn index(self) -> usize {
        match self {
            Self::InProgress => 0,
            Self::Today => 1,
            Self::Earlier => 2,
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
    pub groups: [String; 3],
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
}

#[derive(Clone, Copy, Debug)]
pub struct NotificationPanelFrame {
    pub open: bool,
    pub openness: f32,
    pub scroll: f32,
    pub cursor: [f32; 2],
    pub opened_at_ns: u64,
    pub rows: [CardVisual; MAX_MOTION_CARDS],
}

impl Default for NotificationPanelFrame {
    fn default() -> Self {
        Self {
            open: false,
            openness: 0.0,
            scroll: 0.0,
            cursor: [0.0; 2],
            opened_at_ns: 0,
            rows: [CardVisual::default(); MAX_MOTION_CARDS],
        }
    }
}

impl NotificationPanelFrame {
    fn row(&self, index: usize) -> CardVisual {
        self.rows.get(index).copied().unwrap_or_default()
    }
}

struct PreparedItem {
    item: NotificationItem,
    title: Line,
    body: Line,
    time: Line,
    action: Option<Line>,
    rect: Rect,
    heading: Option<Rect>,
    icon: Rect,
    title_rect: Rect,
    body_rect: Rect,
    time_rect: Rect,
    action_rect: Option<Rect>,
    progress_rect: Option<Rect>,
}

/// Shared immutable content. Rectangles are in pixels at the settled panel position.
pub struct NotificationContent {
    labels: [Line; 6],
    items: Vec<PreparedItem>,
    panel: Rect,
    title_rect: Rect,
    clear_rect: Rect,
    list: Rect,
    content_bottom: f32,
    scale: f32,
}

fn text_rect(x: f32, y: f32, width: f32, line: &Line) -> Rect {
    Rect {
        x,
        y,
        width,
        height: line.layout.height(),
    }
}

impl NotificationContent {
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        items: Vec<NotificationItem>,
        labels: NotificationLabels,
        registry: Arc<FontRegistry>,
        theme: &Theme,
        width: f32,
        height: f32,
        top: f32,
    ) -> Self {
        // Fit the panel even in a very narrow window at the largest menu zoom.
        let scale = theme.scale(height).min(width / WIDTH).max(0.01);
        let panel_width = (WIDTH * scale).min(width).max(0.0);
        // The panel is as tall as the window and covers the toolbar, like the settings panel;
        // its header starts at the panel's own top padding.
        let _ = top;
        let panel = Rect {
            x: width - panel_width,
            y: 0.0,
            width: panel_width,
            height,
        };
        let pad = PAD * scale;
        let card_pad = CARD_PAD * scale;
        let gap = CARD_GAP * scale;
        let icon_size = ICON * scale;
        let icon_gap = ICON_GAP * scale;
        let card_width = (panel.width - 2.0 * pad).max(0.0);
        let mut typesetter = Typesetter::new(registry, theme.font_weight);
        let mut lines = [
            Line::new(&labels.title),
            Line::new(&labels.clear),
            Line::new(&labels.empty),
            Line::new(&labels.groups[0].to_uppercase()),
            Line::new(&labels.groups[1].to_uppercase()),
            Line::new(&labels.groups[2].to_uppercase()),
        ];
        let title_face = theme.heading_face(typography::settings::TITLE * scale);
        let normal_face = theme.semibold_face(typography::settings::TILE_TITLE * scale);
        let caption_face = theme.regular_face(typography::settings::SMALL * scale);
        let action_face = theme.semibold_face(typography::settings::BODY * scale);
        typesetter.lay_out_wrapped(&mut lines[1], action_face, card_width * 0.42);
        let clear_w = (lines[1].layout.width() + gap * 2.0).min(card_width * 0.45);
        typesetter.lay_out_wrapped(
            &mut lines[0],
            title_face,
            (card_width - clear_w - gap).max(0.0),
        );
        typesetter.lay_out_wrapped(&mut lines[2], action_face, card_width);
        for line in &mut lines[3..] {
            typesetter.lay_out_wrapped(
                line,
                theme.heading_face(typography::settings::SMALL * scale),
                card_width,
            );
        }
        let header_h = lines[0].layout.height().max(lines[1].layout.height()) + gap;
        let title_rect = Rect {
            x: panel.x + pad,
            y: panel.y + pad,
            width: card_width - clear_w - gap,
            height: header_h,
        };
        let clear_rect = Rect {
            x: panel.x + panel.width - pad - clear_w,
            y: title_rect.y,
            width: clear_w,
            height: header_h,
        };
        let list_y = title_rect.y + header_h + gap;
        let list = Rect {
            x: panel.x,
            y: list_y,
            width: panel.width,
            height: (height - list_y).max(0.0),
        };
        let mut y = list.y;
        let mut last_group = None;
        let mut prepared = Vec::with_capacity(items.len());
        for item in items {
            let heading = (last_group != Some(item.group)).then(|| {
                last_group = Some(item.group);
                y += GROUP_GAP * scale;
                let rect = text_rect(panel.x + pad, y, card_width, &lines[3 + item.group.index()]);
                y += rect.height + gap;
                rect
            });
            let x = panel.x + pad;
            let text_x = x + card_pad + STRIP * scale + icon_size + icon_gap;
            let right = x + card_width - card_pad;
            let text_width = (right - text_x).max(0.0);
            let mut time = Line::new(&item.time);
            typesetter.lay_out_wrapped(&mut time, caption_face, text_width * 0.36);
            let time_width = if item.time.is_empty() {
                0.0
            } else {
                time.layout.width() + gap
            };
            let mut title = Line::new(&item.title);
            typesetter.lay_out_wrapped(&mut title, normal_face, (text_width - time_width).max(0.0));
            let mut body = Line::new(&item.body);
            typesetter.lay_out_wrapped(&mut body, caption_face, text_width);
            let title_rect = text_rect(text_x, y + card_pad, text_width - time_width, &title);
            let time_rect = text_rect(
                right - time.layout.width(),
                y + card_pad,
                time.layout.width(),
                &time,
            );
            let mut bottom = title_rect.y + title_rect.height.max(time_rect.height);
            if !item.body.is_empty() {
                bottom += gap * 0.35;
            }
            let body_rect = text_rect(text_x, bottom, text_width, &body);
            bottom += body_rect.height;
            let mut action = item.action.as_ref().map(|label| Line::new(label));
            let action_rect = action.as_mut().map(|line| {
                typesetter.lay_out_wrapped(line, action_face, (text_width - 2.0 * gap).max(0.0));
                let rect = Rect {
                    x: text_x,
                    y: bottom + gap,
                    width: (line.layout.width() + 2.0 * gap).min(text_width),
                    height: line.layout.height() + gap,
                };
                bottom = rect.y + rect.height;
                rect
            });
            let progress_rect = item.progress.map(|_| {
                let rect = Rect {
                    x: text_x,
                    y: bottom + gap,
                    width: text_width,
                    height: PROGRESS * scale,
                };
                bottom = rect.y + rect.height;
                rect
            });
            let card_height = (bottom - y + card_pad).max(icon_size + 2.0 * card_pad);
            let rect = Rect {
                x,
                y,
                width: card_width,
                height: card_height,
            };
            let icon = Rect {
                x: x + card_pad + STRIP * scale,
                y: y + (card_height - icon_size) / 2.0,
                width: icon_size,
                height: icon_size,
            };
            prepared.push(PreparedItem {
                item,
                title,
                body,
                time,
                action,
                rect,
                heading,
                icon,
                title_rect,
                body_rect,
                time_rect,
                action_rect,
                progress_rect,
            });
            y += card_height + gap;
        }
        Self {
            labels: lines,
            items: prepared,
            panel,
            title_rect,
            clear_rect,
            list,
            content_bottom: y + pad,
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
    fn max_scroll(&self) -> f32 {
        (self.content_bottom - self.list.y - self.list.height).max(0.0)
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
    }
    pub fn close(&mut self, now_ns: u64, theme: &Theme) {
        self.aim_openness(false, now_ns, theme);
        self.motion.cancel_drag();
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
            .clamp(0.0, content.max_scroll());
        NotificationPanelFrame {
            open: self.open,
            openness,
            scroll,
            cursor: self.cursor,
            opened_at_ns: self.opened_at_ns,
            rows: self.motion.visuals(content, now_ns, theme),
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
        self.motion.replace(old, content, now_ns, theme);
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
        self.scroll_to = (self.scroll_to.clamp(0.0, content.max_scroll()) - delta)
            .clamp(0.0, content.max_scroll());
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
        if !content.list.contains(x, y) {
            return NotificationAction::None;
        }
        content
            .items
            .iter()
            .enumerate()
            .find_map(|(index, entry)| {
                let progress = row_openness(&frame, index, now_ns, theme);
                let visual = frame.row(index);
                let x = x - row_slide(progress, content.scale, theme) - visual.dx;
                let y = y + frame.scroll - visual.dy;
                if progress * visual.alpha <= 0.01 || !entry.rect.contains(x, y) {
                    return None;
                }
                Some(
                    if entry
                        .action_rect
                        .is_some_and(|action| action.contains(x, y))
                    {
                        NotificationAction::Action(entry.item.id)
                    } else {
                        NotificationAction::Open(entry.item.id)
                    },
                )
            })
            .unwrap_or(NotificationAction::None)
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

pub(crate) fn blend(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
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
        let fading = theme.toolbar_style == ToolbarStyle::Fade;
        let scale = content.scale;
        let dx = slide(frame, content, theme);
        let dy = -frame.scroll;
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
        if fading {
            // The Fade style's popup surface: the same denser gradient and shadow as the
            // toolbar's lists, square at the window's edge.
            let plate = Shape::new(
                white.texture,
                white.uv,
                [panel.x, panel.y],
                [panel.width, panel.height],
                faded(theme.widget_popup_fill, panel_alpha),
            );
            push_shadow(shapes, &plate, theme, scale, panel_alpha);
            surfaces::fill(shapes, &plate, surfaces::Surface::Popup, theme);
        } else {
            draw(
                shapes,
                white,
                &panel,
                faded(theme.settings_panel_fill, panel_alpha),
                Look::Panel,
                &Theme {
                    panel_radius: 0.0,
                    ..*theme
                },
                scale,
            );
        }
        let ink = |colour| faded(colour, fade);
        let header = shifted(content.title_rect, dx, 0.0);
        push_left(
            text,
            &content.labels[0],
            &header,
            0.0,
            ink(theme.text),
            glyphs,
            theme,
        );
        let clear = shifted(content.clear_rect, dx, 0.0);
        if content.has_history() && clear.contains(frame.cursor[0], frame.cursor[1]) {
            draw(
                shapes,
                white,
                &clear,
                ink(theme.bg[2]),
                Look::Round,
                theme,
                scale,
            );
        }
        push_left(
            text,
            &content.labels[1],
            &clear,
            (clear.width - content.labels[1].layout.width()) / 2.0,
            ink(if !content.has_history() {
                theme.disabled_text
            } else {
                theme.primary_light
            }),
            glyphs,
            theme,
        );
        if content.items.is_empty() {
            let empty = Rect {
                x: panel.x + PAD * scale,
                y: content.list.y + PAD * scale,
                width: panel.width - 2.0 * PAD * scale,
                height: content.labels[2].layout.height(),
            };
            push_left(
                text,
                &content.labels[2],
                &empty,
                0.0,
                ink(faded(theme.text, 0.68)),
                glyphs,
                theme,
            );
            return;
        }
        let from = (shapes.len(), text.len());
        let bottom = content.list.y + content.list.height;
        for (index, entry) in content.items.iter().enumerate() {
            let progress = row_openness(frame, index, now_ns, theme);
            if progress <= 0.0 {
                continue;
            }
            let visual = frame.row(index);
            let dx = dx + row_slide(progress, scale, theme);
            let fade = fade * progress;
            let ink = |colour| faded(colour, fade);
            if let Some(heading) = entry.heading {
                let heading = shifted(heading, dx, dy + visual.heading_dy);
                if heading.y + heading.height > content.list.y && heading.y < bottom {
                    push_left(
                        text,
                        &content.labels[3 + entry.item.group.index()],
                        &heading,
                        0.0,
                        ink(faded(theme.text, 0.68 * visual.heading_alpha)),
                        glyphs,
                        theme,
                    );
                }
            }
            let dy = dy + visual.dy;
            let dx = dx + visual.dx;
            let fade = fade * visual.alpha;
            let ink = |colour| faded(colour, fade);
            let rect = shifted(entry.rect, dx, dy);
            if rect.y + rect.height <= content.list.y || rect.y >= bottom {
                continue;
            }
            let tone = entry.item.kind.colour(theme);
            let read = entry.item.read && entry.item.group != NotificationGroup::InProgress;
            let alpha = if read { 0.78 } else { 1.0 };
            let card_ink = |colour| faded(colour, fade * alpha);
            let card_fill = if fading {
                // No plate at rest: it comes with the pointer.
                faded(theme.bg[3], visual.hover.clamp(0.0, 1.0))
            } else {
                blend(theme.bg[2], theme.bg[3], visual.hover)
            };
            push_card(
                shapes,
                white,
                rect,
                card_ink(card_fill),
                (!read).then_some((STRIP * scale, ink(tone))),
                theme,
                scale,
                false,
            );
            let icon = shifted(entry.icon, dx, dy);
            draw(
                shapes,
                white,
                &icon,
                faded(tone, 0.18 * fade * alpha),
                Look::Round,
                theme,
                scale,
            );
            let side = icon.width * 0.55;
            if entry.item.kind == NotificationKind::Error {
                crate::widgets::push_cross(shapes, white, icon.centre(), side, card_ink(tone));
            } else {
                crate::text::push_icon(
                    text,
                    glyphs,
                    entry.item.icon.unwrap_or_else(|| {
                        if entry.item.progress.is_some() {
                            Icon::Download
                        } else {
                            entry.item.kind.icon()
                        }
                    }),
                    [
                        icon.x + (icon.width - side) / 2.0,
                        icon.y + (icon.height - side) / 2.0,
                    ],
                    side,
                    card_ink(tone),
                    theme,
                );
            }
            push_left(
                text,
                &entry.title,
                &shifted(entry.title_rect, dx, dy),
                0.0,
                card_ink(theme.text),
                glyphs,
                theme,
            );
            push_left(
                text,
                &entry.body,
                &shifted(entry.body_rect, dx, dy),
                0.0,
                card_ink(faded(theme.text, 0.68)),
                glyphs,
                theme,
            );
            push_left(
                text,
                &entry.time,
                &shifted(entry.time_rect, dx, dy),
                0.0,
                card_ink(faded(theme.text, 0.68)),
                glyphs,
                theme,
            );
            if let (Some(action), Some(plate)) = (&entry.action, entry.action_rect) {
                let plate = shifted(plate, dx, dy);
                draw(
                    shapes,
                    white,
                    &plate,
                    card_ink(if fading {
                        faded(theme.bg[4], visual.action_hover.clamp(0.0, 1.0))
                    } else {
                        blend(theme.bg[3], theme.bg[4], visual.action_hover)
                    }),
                    Look::Round,
                    theme,
                    scale,
                );
                push_left(
                    text,
                    action,
                    &plate,
                    CARD_GAP * scale,
                    card_ink(theme.primary_light),
                    glyphs,
                    theme,
                );
            }
            if let (Some(value), Some(track)) = (entry.item.progress, entry.progress_rect) {
                let track = shifted(track, dx, dy);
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
        shapes.clip_y_from(from.0, content.list.y, bottom);
        text.clip_y_from(from.1, content.list.y, bottom);
        let max_scroll = content.max_scroll();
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content(count: u64, theme: &Theme) -> NotificationContent {
        let labels = NotificationLabels {
            title: "Notifications".into(),
            clear: "Clear all".into(),
            empty: "Nothing here".into(),
            groups: ["In progress".into(), "Today".into(), "Earlier".into()],
        };
        let items = (0..count)
            .map(|id| NotificationItem {
                id,
                group: NotificationGroup::Today,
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
            40.0,
        )
    }

    #[test]
    fn the_panel_is_as_tall_as_the_window_and_its_header_starts_at_its_own_top() {
        let theme = Theme::default();
        let content = content(0, &theme);
        // Like the settings panel: from the window's top edge to its bottom, over the bar.
        assert_eq!(content.panel.y, 0.0);
        assert_eq!(content.panel.height, 720.0);
        // The header starts at the panel's own padding, under no bar; the list follows it.
        assert!(content.title_rect.y < 40.0);
        assert_eq!(content.clear_rect.y, content.title_rect.y);
        assert!(content.list.y > content.title_rect.y + content.title_rect.height);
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
        assert_eq!(vertices[4].colour, rgba(theme.settings_panel_fill));
        assert_eq!(vertices[4].params[0], 0.0);
        shapes.clear();
        let card = Rect {
            x: 25.0,
            y: 50.0,
            width: 120.0,
            height: 80.0,
        };
        push_card(
            &mut shapes,
            white,
            card,
            theme.bg[2],
            Some((4.0, theme.accent)),
            &theme,
            1.0,
            false,
        );
        let vertices = shapes.vertices();
        assert_eq!(vertices.len(), 8);
        assert_eq!(vertices[0].position, vertices[5].position);
        assert_eq!(vertices[3].position, vertices[6].position);
        assert!(vertices.iter().all(|v| v.params[0] == theme.button_radius));
    }

    #[test]
    fn wrapped_cards_use_the_same_geometry_for_actions_and_drawing() {
        let theme = Theme::default().with_animations(Animations::Off, 1.0);
        let content = content(2, &theme);
        assert_eq!(content.unread_count(), 1);
        let mut panel = NotificationPanel::new();
        panel.open(100, &theme);
        let entry = &content.items[0];
        assert!(entry.body.layout.height() > entry.title.layout.height());
        let [x, y] = entry.action_rect.unwrap().centre();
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
        let point = entry.action_rect.unwrap().centre();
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
        let end = [point[0] + entry.rect.width * 0.4, point[1]];
        panel.release_press(end, &content, later + 1, &theme);
        assert_eq!(
            panel.poll_removal(later + 1, &theme, false),
            NotificationAction::None
        );
        let mid = panel.frame(later + 70_000_000, &theme, &content).rows[0];
        assert!(mid.dx > entry.rect.width * 0.4 && mid.alpha < 1.0);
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
        assert!((after.items[0].rect.y + frame.rows[0].dy - before.items[1].rect.y).abs() < 0.01);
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
            let point = content.items[0].rect.centre();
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
            content.max_scroll()
        );
        let [x, y] = content.title_rect.centre();
        assert_eq!(
            panel.press(x, y, &content, 1, &theme),
            NotificationAction::None
        );
        assert_eq!(
            panel.press(0.0, 0.0, &content, 1, &theme),
            NotificationAction::Close
        );
    }
}
