//! The screen before play (ADR-0190, variant C of ADR-0210 and ADR-0246), after lazer's
//! `PlayerLoader`: the beatmap that is about to start in a card in the middle, under the
//! logo, and groups of quick settings at the top right made of the settings screen's own
//! widgets. Play starts once it is prepared, no sooner than
//! [`Theme::loader_push_delay_ms`] after the screen came in, and not while the pointer is
//! on the quick settings.
//!
//! The logo is not the screen's: the application flies it in, holds it over the card and
//! turns the loading arc around it ([`crate::choreography::push_loading_arc`]); the screen
//! says where it goes ([`LoaderLayout::logo_place`]) and how far the arc and the leaving are
//! ([`LoaderFrame::arc`], [`LoaderFrame::logo_fade`]).
//!
//! With `gameplay.player_loader` off the same screen stands in without its card and column
//! ([`PlayerLoader::direct`]): a darkened scene with the logo small in the middle until the
//! play is prepared.
//!
//! The update side ([`PlayerLoader`]) keeps the rows' widgets, follows the pointer and
//! decides when the screen may go; the draw side ([`PlayerLoaderView`]) draws a
//! [`LoaderFrame`] and a [`LoaderCard`]. Neither allocates once warm; the card's texts are
//! laid out (allocating) when another beatmap is shown.

use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::{Affine, SpriteBatch};
use slam_text::{FontRegistry, GlyphCache, Icon};

use crate::anim::{
    Towards, ease_in_cubic, ease_in_out_cubic, ease_out_bounce, ease_out_cubic, ease_out_quint,
    progress,
};
use crate::choreography::LogoPlace;
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter, push_centred};
use crate::settings_screen::panel::panel_width;
use crate::settings_screen::{
    RowValue, RowWidget, SettingsInput, SettingsLayout, SettingsView, route_value,
};
use crate::song_select::ScoreMods;
use crate::theme::{Animations, SETTINGS_SCALE, Theme, faded};
use crate::widgets::{Look, SliderView, draw, push_left};

/// The most quick settings the column holds.
pub const MAX_QUICK_ROWS: usize = 12;

/// The row of a [`QuickRow`] that is not a settings row: the offset of the beatmap about to
/// be played, which the screen draws and names itself.
pub const BEATMAP_OFFSET_ROW: u16 = u16::MAX;

/// Rows of stable's bar that SLAM has nothing behind yet: stable's «Disable storyboard» and
/// «Disable video», shown greyed as stable shows what a beatmap lacks, taking no input
/// (ADR-0319).
pub const STABLE_STORYBOARD_ROW: u16 = u16::MAX - 1;
pub const STABLE_VIDEO_ROW: u16 = u16::MAX - 2;

/// Whether `row` is one of stable's rows with nothing behind it.
fn stable_unavailable(row: u16) -> bool {
    row == STABLE_STORYBOARD_ROW || row == STABLE_VIDEO_ROW
}

/// The range of the beatmap offset's slider, milliseconds, to either side.
pub const BEATMAP_OFFSET_RANGE: f64 = 50.0;

/// The number of the groups.
pub const GROUPS: usize = 4;

/// The groups of the quick settings, top to bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickGroup {
    Visual,
    Audio,
    Offset,
    Input,
}

impl QuickGroup {
    pub const ALL: [QuickGroup; GROUPS] = [
        QuickGroup::Visual,
        QuickGroup::Audio,
        QuickGroup::Offset,
        QuickGroup::Input,
    ];

    pub fn index(self) -> usize {
        match self {
            QuickGroup::Visual => 0,
            QuickGroup::Audio => 1,
            QuickGroup::Offset => 2,
            QuickGroup::Input => 3,
        }
    }
}

/// The quick settings' controls as a part of the settings screen's: the same size, as the
/// rest of the interface (the user found them too small at 0.75).
const CONTROL_SCALE: f32 = 1.0;

/// How far the quick settings move in from the right as they fade in, in points.
const COLUMN_SLIDE: f32 = 40.0;

/// How far open a card is at `now_ns`, 0 to 1.
fn opened(fold: &Towards, now_ns: u64, theme: &Theme) -> f32 {
    fold.at(now_ns, Theme::ns(theme.loader_fold_ms), ease_in_out_cubic)
}

/// The share of its rows' height a card as far open as `opened` has. With reduced
/// animations it only fades: the card stands at its full height until it has closed.
fn height_share(opened: f32, theme: &Theme) -> f32 {
    if theme.animations == Animations::Reduced && opened > 0.0 {
        1.0
    } else {
        opened
    }
}

/// The opacity of the `row`th of `rows` rows of a card as far open as `opened`: each
/// starts `stagger` of the way after the one above and all end together.
fn row_alpha(opened: f32, row: usize, rows: usize, stagger: f32) -> f32 {
    let last = rows.saturating_sub(1) as f32;
    let stagger = stagger.clamp(0.0, 0.5 / last.max(1.0));
    ((opened - row as f32 * stagger) / (1.0 - last * stagger)).clamp(0.0, 1.0)
}

fn shown(folded: [bool; GROUPS]) -> [f32; GROUPS] {
    folded.map(|c| if c { 0.0 } else { 1.0 })
}

/// Which groups are folded to their headers: «Ввод» by default (ADR-0246).
pub const DEFAULT_COLLAPSED: [bool; GROUPS] = [false, false, false, true];

/// One quick setting: a row of the settings screen, its group and its widget's state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuickRow {
    /// The row's index on the settings screen.
    pub row: u16,
    pub group: QuickGroup,
    pub widget: RowWidget,
}

/// What the screen asks the application to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LoaderEvent {
    /// The input was the screen's and asks for nothing.
    Absorbed,
    /// A quick setting changed: the settings screen's row `row` takes `value`.
    Changed { row: usize, value: RowValue },
    /// A group was folded or unfolded: the application keeps the groups' state for the
    /// next time the screen comes in.
    Folded { collapsed: [bool; GROUPS] },
    /// Back to the song select; the play being prepared is dropped.
    Back,
}

/// Where the screen's parts are in a window.
#[derive(Clone, Copy, Debug)]
pub struct LoaderLayout {
    window: [f32; 2],
    scale: f32,
    theme: Theme,
    /// Without the card and the column ([`PlayerLoader::direct`]).
    direct: bool,
    /// Each row's place, in the order of the screen's rows; empty in a folded group.
    slots: [Rect; MAX_QUICK_ROWS],
    /// Whether each row is a slider: its name over its track and value. The screen writes
    /// every row's name itself ([`SettingsLayout::stacked`]).
    stacked: [bool; MAX_QUICK_ROWS],
    /// Each group's plate and header; empty when the group has no rows. A folded group's
    /// plate is its header.
    groups: [Rect; GROUPS],
    /// Groups folded or folding: their rows take no input.
    collapsed: [bool; GROUPS],
    headers: [Rect; GROUPS],
    /// The button at the right of each header that folds the group.
    folds: [Rect; GROUPS],
    /// The button that matches the beatmap offset to the last play, under its slider
    /// (empty without one), and the line under it.
    matcher: Rect,
    note: Rect,
    /// How far the column is scrolled and may be, pixels: more groups than fit.
    scroll: f32,
    max_scroll: f32,
    /// All the groups together.
    column: Rect,
    /// The back button at the bottom left.
    back: Rect,
    /// Stable's interface ([`PlayerLoader::stable`]): the bar along the bottom with its line
    /// on top, and how tall its top is and all of it, pixels, line included.
    stable: bool,
    bar: Rect,
    peek: f32,
    open: f32,
}

impl LoaderLayout {
    /// The layout of `rows` in a `width` × `height` window, the groups `collapsed` folded.
    pub fn new(
        width: f32,
        height: f32,
        theme: &Theme,
        rows: &[QuickRow],
        collapsed: [bool; GROUPS],
    ) -> LoaderLayout {
        LoaderLayout::at_heights(
            width,
            height,
            theme,
            rows,
            collapsed,
            shown(collapsed),
            false,
            0.0,
        )
    }

    /// The layout while cards fold: `heights` of each group's rows showing, 0 to 1. The
    /// rows keep their places under the header, and the plate cuts them off.
    #[allow(clippy::too_many_arguments)]
    fn at_heights(
        width: f32,
        height: f32,
        theme: &Theme,
        rows: &[QuickRow],
        collapsed: [bool; GROUPS],
        heights: [f32; GROUPS],
        matching: bool,
        scroll: f32,
    ) -> LoaderLayout {
        let scale = theme.scale(height);
        let column_width = theme.loader_column_width * scale;
        let margin = theme.loader_margin * scale;
        let pad = theme.widget_pad * scale;
        let header = theme.loader_header * scale;
        let x = (width - column_width - margin).max(0.0);
        let mut y = margin;
        let mut slots = [Rect::default(); MAX_QUICK_ROWS];
        let mut stacked = [false; MAX_QUICK_ROWS];
        let mut groups = [Rect::default(); GROUPS];
        let mut headers = [Rect::default(); GROUPS];
        let mut folds = [Rect::default(); GROUPS];
        let mut matcher = Rect::default();
        let mut note = Rect::default();
        for (i, row) in rows.iter().take(MAX_QUICK_ROWS).enumerate() {
            stacked[i] = matches!(row.widget, RowWidget::Slider(_));
        }
        for group in QuickGroup::ALL {
            let g = group.index();
            let members = rows.iter().take(MAX_QUICK_ROWS).enumerate();
            let mut members = members.filter(|(_, r)| r.group == group).peekable();
            if members.peek().is_none() {
                continue;
            }
            let top = y;
            headers[g] = Rect {
                x: x + pad,
                y: top + pad / 2.0,
                width: column_width - 2.0 * pad,
                height: header,
            };
            let side = header * 0.8;
            folds[g] = Rect {
                x: x + column_width - pad - side,
                y: headers[g].y + (header - side) / 2.0,
                width: side,
                height: side,
            };
            y = top + pad / 2.0 + header;
            if heights[g] > 0.0 {
                let open_top = y;
                for (i, _) in members {
                    let tall = if stacked[i] {
                        theme.loader_slider_row
                    } else {
                        theme.loader_toggle_row
                    };
                    let row_height = tall * scale;
                    slots[i] = Rect {
                        x: x + pad,
                        y,
                        width: column_width - 2.0 * pad,
                        height: row_height,
                    };
                    y += row_height;
                    if rows[i].row == BEATMAP_OFFSET_ROW {
                        // The button and its line under the beatmap offset.
                        let inner = Rect {
                            x: x + pad,
                            y,
                            width: column_width - 2.0 * pad,
                            height: 0.0,
                        };
                        if matching {
                            matcher = Rect {
                                y: y + theme.loader_offset_gap * scale,
                                height: theme.loader_offset_button * scale,
                                ..inner
                            };
                            y = matcher.y + matcher.height;
                        }
                        let lines = if matching { 1.0 } else { 2.0 };
                        note = Rect {
                            y,
                            height: theme.loader_offset_line * scale * lines,
                            ..inner
                        };
                        y += note.height;
                    }
                }
                y = open_top + (y - open_top) * heights[g].min(1.0);
            }
            y += pad / 2.0;
            groups[g] = Rect {
                x,
                y: top,
                width: column_width,
                height: y - top,
            };
            y += theme.loader_group_gap * scale;
        }
        let column = Rect {
            x,
            y: margin,
            width: column_width,
            height: (y - margin - theme.loader_group_gap * scale).max(0.0),
        };
        // More groups than fit under one another scroll.
        let max_scroll = (column.y + column.height + margin - height).max(0.0);
        let scroll = scroll.clamp(0.0, max_scroll);
        let back_height = theme.widget_height * scale;
        let back = Rect {
            x: margin,
            y: height - margin - back_height,
            width: back_height * 3.2,
            height: back_height,
        };
        let mut moved = [column, matcher, note];
        for rect in moved
            .iter_mut()
            .chain(&mut slots)
            .chain(&mut groups)
            .chain(&mut headers)
            .chain(&mut folds)
        {
            // Empty places stay empty.
            if rect.width > 0.0 {
                rect.y -= scroll;
            }
        }
        let [column, matcher, note] = moved;
        LoaderLayout {
            window: [width, height],
            scale,
            theme: *theme,
            direct: false,
            matcher,
            note,
            scroll,
            max_scroll,
            slots,
            stacked,
            groups,
            collapsed,
            headers,
            folds,
            column,
            back,
            stable: false,
            bar: Rect::default(),
            peek: 0.0,
            open: 0.0,
        }
    }

    /// The layout of the screen in stable's interface ([`PlayerLoader::stable`]) with its
    /// bar at `level`: 0 out of sight below the window, 1 showing its top, 2 open. As stable's
    /// visual settings, measured on stable ([`crate::theme::StableLoader`]): sliders in a
    /// column at the left under their names, the other rows as dots with their names in
    /// columns of three at the right, under «Options».
    pub fn stable(
        width: f32,
        height: f32,
        theme: &Theme,
        rows: &[QuickRow],
        level: f32,
    ) -> LoaderLayout {
        let scale = theme.scale(height);
        let m = theme.loader_stable;
        // Stable's pixels at 1080 lines, with the interface scale.
        let k = height / 1080.0 * theme.ui_scale;
        let top_part = m.peek * k;
        let open = m.open * k;
        let level = level.clamp(0.0, 2.0);
        let shown = if level <= 1.0 {
            level * top_part
        } else {
            top_part + (level - 1.0) * (open - top_part)
        };
        let top = height - shown;
        let bar = Rect {
            x: 0.0,
            y: top,
            width,
            height: open,
        };
        let mut slots = [Rect::default(); MAX_QUICK_ROWS];
        let mut stacked = [false; MAX_QUICK_ROWS];
        let (mut sliders, mut toggles) = (0_usize, 0_usize);
        for (i, row) in rows.iter().take(MAX_QUICK_ROWS).enumerate() {
            if matches!(row.widget, RowWidget::Slider(_)) {
                stacked[i] = true;
                let y = top + (m.caption_top + sliders as f32 * m.slider_pitch) * k;
                slots[i] = Rect {
                    x: m.slider_x * k,
                    y,
                    width: m.slider_width * k,
                    height: (m.slider_y - m.caption_top + m.knob) * k,
                };
                sliders += 1;
            } else {
                let column = (toggles / 3) as f32;
                let middle = top + (m.toggle_first + (toggles % 3) as f32 * m.toggle_pitch) * k;
                slots[i] = Rect {
                    x: (m.toggles_x + column * m.toggles_column) * k,
                    y: middle - m.toggle_pitch * k / 2.0,
                    width: (m.toggles_column - m.toggle_pitch) * k,
                    height: m.toggle_pitch * k,
                };
                toggles += 1;
            }
        }
        let column = Rect {
            height: shown,
            ..bar
        };
        LoaderLayout {
            window: [width, height],
            scale,
            theme: *theme,
            direct: false,
            slots,
            stacked,
            groups: [Rect::default(); GROUPS],
            collapsed: [false; GROUPS],
            headers: [Rect::default(); GROUPS],
            folds: [Rect::default(); GROUPS],
            matcher: Rect::default(),
            note: Rect::default(),
            scroll: 0.0,
            max_scroll: 0.0,
            column,
            back: Rect::default(),
            stable: true,
            bar,
            peek: top_part,
            open,
        }
    }

    /// Stable's pixels at 1080 lines in this window, with the interface scale.
    fn stable_unit(&self) -> f32 {
        self.window[1] / 1080.0 * self.theme.ui_scale
    }

    /// The slider of row `i` of stable's bar: its line across the slot under the name, the
    /// ring travelling its whole length.
    pub fn stable_slider(&self, i: usize) -> crate::widgets::SliderLayout {
        let m = self.theme.loader_stable;
        let k = self.stable_unit();
        let slot = self.slots.get(i).copied().unwrap_or_default();
        let y = self.bar.y + m.slider_y * k;
        let line = m.slider_line * k;
        let reach = m.knob * k;
        crate::widgets::SliderLayout {
            bounds: slot,
            track: Rect {
                x: slot.x,
                y: y - line / 2.0,
                width: slot.width,
                height: line,
            },
            hit: Rect {
                x: slot.x - reach / 2.0,
                y: y - reach,
                width: slot.width + reach,
                height: 2.0 * reach,
            },
            value: Rect::default(),
            value_pad: 0.0,
            scale: self.scale,
        }
    }

    /// The bar of stable's interface, its line on top; empty in SLAM's.
    pub fn bar(&self) -> Rect {
        self.bar
    }

    /// The layout of the screen without its card and column ([`PlayerLoader::direct`]).
    pub fn direct(width: f32, height: f32, theme: &Theme) -> LoaderLayout {
        LoaderLayout {
            direct: true,
            column: Rect::default(),
            back: Rect::default(),
            ..LoaderLayout::new(width, height, theme, &[], [false; GROUPS])
        }
    }

    /// The layout of row `i` of the screen, as a single settings row: a slider's track and
    /// value under the top line, any other widget across the row, at its right. The screen
    /// writes the names itself.
    pub fn row(&self, i: usize) -> SettingsLayout {
        let slot = self.slots.get(i).copied().unwrap_or_default();
        SettingsLayout::stacked(slot, self.window[1], &self.row_theme())
    }

    /// The theme of the rows' controls: the settings panel's, at its size (fills, corners,
    /// toggles, the slider's knob, track and value chip), except that the value's text is
    /// a step under the row's name, not the panel's larger one.
    fn row_theme(&self) -> Theme {
        let mut theme = self.theme.settings();
        theme.value_text_size = self.theme.value_text_size / SETTINGS_SCALE;
        theme.ui_scale *= CONTROL_SCALE;
        theme
    }

    /// The button that matches the beatmap offset to the last play; empty without one.
    pub fn matcher(&self) -> Rect {
        self.matcher
    }

    /// All the quick settings: the pointer on it holds play back.
    pub fn column(&self) -> Rect {
        self.column
    }

    /// The header of group `group`; empty when it has no rows.
    pub fn header(&self, group: QuickGroup) -> Rect {
        self.headers[group.index()]
    }

    /// The back button.
    pub fn back(&self) -> Rect {
        self.back
    }

    /// The middle of the window, across which the card is centred.
    pub fn card_centre(&self) -> [f32; 2] {
        [self.window[0] / 2.0, self.window[1] / 2.0]
    }

    /// Where the logo stands on the screen: over the title (`loader.png`), or small in the
    /// middle of the scene without the card (`storyboard-direct.png`).
    pub fn logo_place(&self) -> LogoPlace {
        let [cx, cy] = self.card_centre();
        if self.stable {
            // Stable's screen has no logo: it shrinks into the middle and fades there, where
            // the loading ring turns.
            return LogoPlace {
                centre: [cx, cy],
                size: self.theme.loader_stable_spinner * self.scale,
                opacity: 0.0,
            };
        }
        if self.direct {
            return LogoPlace {
                centre: [cx, cy],
                size: self.theme.loader_direct_logo * self.scale,
                opacity: 1.0,
            };
        }
        LogoPlace {
            centre: [cx, cy - self.theme.loader_logo_rise * self.scale],
            size: self.theme.loader_logo_size * self.scale,
            opacity: 1.0,
        }
    }

    /// Where the card's texts start: under the logo's disc.
    fn card_top(&self) -> f32 {
        let logo = self.logo_place();
        logo.centre[1] + logo.size / 2.0 + self.theme.widget_pad * self.scale * 4.0
    }
}

/// The screen on the update thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerLoader {
    since_ns: u64,
    rows: [Option<QuickRow>; MAX_QUICK_ROWS],
    count: usize,
    /// The groups folded to their headers.
    collapsed: [bool; GROUPS],
    /// The pointer is on the quick settings: play waits.
    over_column: bool,
    /// The row under the pointer: it takes the arrows.
    hover_row: Option<usize>,
    /// The pointer is on the back button.
    back_hover: bool,
    /// The play is prepared and waits for the screen, since when.
    prepared: Option<u64>,
    leaving_since: Option<u64>,
    /// Without the card and the column: play starts as soon as it is prepared.
    direct: bool,
    /// How much darker the scene gets, 0 to 1 ([`PlayerLoader::direct`]).
    dim: f32,
    /// How dark the scene goes going to play: black (1) unless the play starts lighter.
    out_dim: f32,
    /// The update side's time, as of the last tick.
    now_ns: u64,
    /// How far open each card is.
    folds: [Towards; GROUPS],
    /// How lit each card is, and the card under the pointer.
    lit: [Towards; GROUPS],
    hover_card: Option<usize>,
    /// How visible the line saying that the start is paused is.
    held_fade: Towards,
    /// Something held the start at the last look, and when it last stopped holding it.
    was_held: bool,
    released: Option<u64>,
    /// The beatmap offset the last play suggests.
    suggestion: Option<f64>,
    /// How far the column is scrolled, points.
    scroll: Towards,
    /// Stable's interface ([`PlayerLoader::stable`]): the bar's level (see
    /// [`LoaderLayout::stable`]) and how it moves there; whether it is open or opening;
    /// where the pointer was first seen and whether it has moved enough from there since;
    /// whether it is where the bar opens.
    stable: bool,
    bar: Towards,
    bar_motion: BarMotion,
    extended: bool,
    pointer_from: Option<[f32; 2]>,
    pointer_moved: bool,
    in_zone: bool,
}

/// How the bar of stable's interface moves: up, opening; down to its top, bouncing; out of
/// sight, going to play.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum BarMotion {
    #[default]
    Up,
    Down,
    Away,
}

impl BarMotion {
    fn ease(self, theme: &Theme) -> (u64, fn(f32) -> f32) {
        match self {
            BarMotion::Up => (Theme::ns(theme.loader_stable_in_ms), ease_out_cubic),
            BarMotion::Down => (Theme::ns(theme.loader_stable_out_ms), ease_out_bounce),
            BarMotion::Away => (Theme::ns(theme.loader_stable_in_ms), ease_in_cubic),
        }
    }
}

/// The level of a bar moving `motion` at `now_ns`.
fn bar_level(bar: &Towards, motion: BarMotion, now_ns: u64, theme: &Theme) -> f32 {
    let (length, ease) = motion.ease(theme);
    bar.at(now_ns, length, ease)
}

/// How long the screen takes to go: twice as long into a play that starts in its intro,
/// whose background it clears and lightens to (ADR-0249).
fn out_ms(theme: &Theme, out_dim: f32) -> f32 {
    let base = theme.loader_out_ms.max(0.0);
    if out_dim < 1.0 { 2.0 * base } else { base }
}

impl PlayerLoader {
    /// The screen coming in at `now_ns` with the quick settings `rows` (the first
    /// [`MAX_QUICK_ROWS`]), the groups `collapsed` folded.
    pub fn new(rows: &[QuickRow], collapsed: [bool; GROUPS], now_ns: u64) -> PlayerLoader {
        let mut all = [None; MAX_QUICK_ROWS];
        let count = rows.len().min(MAX_QUICK_ROWS);
        for (slot, row) in all.iter_mut().zip(rows) {
            *slot = Some(*row);
        }
        PlayerLoader {
            since_ns: now_ns,
            rows: all,
            count,
            collapsed,
            over_column: false,
            hover_row: None,
            back_hover: false,
            prepared: None,
            leaving_since: None,
            direct: false,
            dim: 0.0,
            out_dim: 1.0,
            now_ns,
            folds: shown(collapsed).map(|to| Towards::rest(to, now_ns)),
            lit: [Towards::default(); GROUPS],
            hover_card: None,
            held_fade: Towards::default(),
            was_held: false,
            released: None,
            suggestion: None,
            scroll: Towards::default(),
            stable: false,
            bar: Towards::default(),
            bar_motion: BarMotion::Up,
            extended: false,
            pointer_from: None,
            pointer_moved: false,
            in_zone: false,
        }
    }

    // Ported from g0v0 12930cb: osu.Game/Screens/Play/LegacyPlayerLoaderOverlay.cs (BeginLoading, Update, setExtended)
    /// The screen in stable's interface (ADR-0319), after g0v0's `LegacyPlayerLoaderOverlay`:
    /// no card and no logo, the scene going `dim` darker, a loading ring in the middle when
    /// the play takes long, and the quick settings `rows` on a bar along the bottom. The bar
    /// rises open, stays so a moment, then shows only its top until the pointer goes down
    /// to it. Play starts once it is prepared and the pointer is not on the bar.
    pub fn stable(rows: &[QuickRow], dim: f32, now_ns: u64) -> PlayerLoader {
        let mut bar = Towards::rest(0.0, now_ns);
        // Its length and curve are read with the motion: up.
        bar.aim(2.0, now_ns, 1, ease_out_cubic);
        PlayerLoader {
            stable: true,
            dim: dim.clamp(0.0, 1.0),
            bar,
            bar_motion: BarMotion::Up,
            extended: true,
            ..PlayerLoader::new(rows, [false; GROUPS], now_ns)
        }
    }

    /// Whether this is the screen of stable's interface ([`PlayerLoader::stable`]).
    pub fn is_stable(&self) -> bool {
        self.stable
    }

    /// Opens or closes the bar of stable's interface from where it stands.
    fn set_extended(&mut self, extended: bool, theme: &Theme) {
        self.extended = extended;
        self.move_bar(
            if extended { 2.0 } else { 1.0 },
            if extended {
                BarMotion::Up
            } else {
                BarMotion::Down
            },
            theme,
        );
    }

    fn move_bar(&mut self, to: f32, motion: BarMotion, theme: &Theme) {
        let now_ns = self.now_ns;
        let at = bar_level(&self.bar, self.bar_motion, now_ns, theme);
        let (length, ease) = motion.ease(theme);
        self.bar = Towards::rest(at, now_ns);
        self.bar.aim(to, now_ns, length, ease);
        self.bar_motion = motion;
    }

    /// The scene that stands in for the screen when it is off (ADR-0246): no card, no
    /// quick settings, no delay; the scene goes `dim` darker.
    pub fn direct(dim: f32, now_ns: u64) -> PlayerLoader {
        PlayerLoader {
            direct: true,
            dim: dim.clamp(0.0, 1.0),
            ..PlayerLoader::new(&[], [false; GROUPS], now_ns)
        }
    }

    /// The beatmap offset the last play of this beatmap suggests, for the offset card's
    /// button.
    pub fn set_suggestion(&mut self, suggestion: Option<f64>) {
        self.suggestion = suggestion;
    }

    /// The wheel turned `lines` over the column (positive down): more groups than fit
    /// scroll. Returns whether they do.
    fn scrolled(&mut self, lines: f32, layout: &LoaderLayout) -> bool {
        if layout.max_scroll <= 0.0 {
            return false;
        }
        let step = layout.theme.loader_scroll_step;
        let max = layout.max_scroll / layout.scale;
        let to = (layout.scroll / layout.scale + lines * step).clamp(0.0, max);
        let time = Theme::ns(layout.theme.loader_fold_ms);
        self.scroll.aim(to, self.now_ns, time, ease_in_out_cubic);
        true
    }

    /// How dark the scene goes going to play, 0 to 1 over it: a play that starts in its
    /// intro, a break, shows its background lighter than its dim, so the screen does not
    /// go to black only for the background to come back (ADR-0191, ADR-0249). Without
    /// the card the scene's own darkening goes to it.
    pub fn set_out_dim(&mut self, dim: f32) {
        let dim = dim.clamp(0.0, 1.0);
        if self.direct {
            self.dim = dim;
            self.out_dim = 0.0;
        } else {
            self.out_dim = dim;
        }
    }

    /// Whether this is the scene without the card ([`PlayerLoader::direct`]).
    pub fn is_direct(&self) -> bool {
        self.direct
    }

    /// The layout of the screen in a `width` × `height` window.
    pub fn layout(&self, width: f32, height: f32, theme: &Theme) -> LoaderLayout {
        if self.direct {
            return LoaderLayout::direct(width, height, theme);
        }
        let (rows, count) = self.row_list();
        if self.stable {
            let level = bar_level(&self.bar, self.bar_motion, self.now_ns, theme);
            return LoaderLayout::stable(width, height, theme, &rows[..count], level);
        }
        let heights = self
            .folds
            .map(|f| height_share(opened(&f, self.now_ns, theme), theme));
        let scroll = self.scroll.at(
            self.now_ns,
            Theme::ns(theme.loader_fold_ms),
            ease_in_out_cubic,
        );
        LoaderLayout::at_heights(
            width,
            height,
            theme,
            &rows[..count],
            self.collapsed,
            heights,
            self.suggestion.is_some(),
            scroll * theme.scale(height),
        )
    }

    /// The tick's time: what the layout shows and what input starts from.
    pub fn advance(&mut self, now_ns: u64, theme: &Theme) {
        self.now_ns = now_ns;
        self.settle(theme);
    }

    /// Aims the cards' light and the paused line at what the pointer and the controls
    /// are doing now.
    fn settle(&mut self, theme: &Theme) {
        if self.leaving_since.is_some() {
            return;
        }
        let now_ns = self.now_ns;
        if self.stable {
            // Open a moment as the screen comes, then as the pointer and the controls ask.
            let hold = Theme::ns(theme.loader_stable_hold_ms);
            if now_ns >= self.since_ns.saturating_add(hold) {
                let used = self.rows().any(|r| uses(&r.widget));
                let wanted = used || (self.pointer_moved && self.in_zone);
                if wanted != self.extended {
                    self.set_extended(wanted, theme);
                }
            }
        }
        let fade = Theme::ns(theme.loader_card_fade_ms);
        for group in QuickGroup::ALL {
            let g = group.index();
            let used = self.rows().any(|r| r.group == group && uses(&r.widget));
            let to = if used || self.hover_card == Some(g) {
                1.0
            } else {
                0.0
            };
            self.lit[g].aim(to, now_ns, fade, ease_in_out_cubic);
        }
        let held = self.holds();
        if self.was_held && !held {
            self.released = Some(now_ns);
        }
        self.was_held = held;
        self.held_fade.aim(
            f32::from(u8::from(held)),
            now_ns,
            Theme::ns(theme.loader_held_fade_ms),
            ease_in_out_cubic,
        );
    }

    /// The quick settings, in order.
    pub fn rows(&self) -> impl Iterator<Item = &QuickRow> {
        self.rows[..self.count].iter().flatten()
    }

    /// The quick settings, for the application to refresh their values.
    pub fn rows_mut(&mut self) -> impl Iterator<Item = &mut QuickRow> {
        self.rows[..self.count].iter_mut().flatten()
    }

    /// A copy of the quick settings for a layout.
    pub fn row_list(&self) -> ([QuickRow; MAX_QUICK_ROWS], usize) {
        let filler = QuickRow {
            row: 0,
            group: QuickGroup::Visual,
            widget: RowWidget::Note,
        };
        let mut list = [filler; MAX_QUICK_ROWS];
        for (slot, row) in list.iter_mut().zip(self.rows()) {
            *slot = *row;
        }
        (list, self.count)
    }

    /// The groups folded to their headers.
    pub fn collapsed(&self) -> [bool; GROUPS] {
        self.collapsed
    }

    /// Whether the play is prepared, as of `now_ns`: the loading arc fades from then.
    pub fn set_prepared(&mut self, prepared: bool, now_ns: u64) {
        self.prepared = match (prepared, self.prepared) {
            (true, Some(since)) => Some(since),
            (true, None) => Some(now_ns),
            (false, _) => None,
        };
    }

    /// Whether the play is prepared.
    pub fn is_prepared(&self) -> bool {
        self.prepared.is_some()
    }

    /// Whether something on the screen holds play back: the pointer on the quick settings,
    /// a slider dragged or typed into, a list open.
    pub fn holds(&self) -> bool {
        self.over_column || self.rows().any(|r| uses(&r.widget))
    }

    /// Whether the screen may start going to play at `now_ns`: prepared, shown long
    /// enough, nothing holding it (nor just let go, [`Theme::loader_resume_ms`]), not going
    /// already. Without the card, as soon as it is prepared.
    pub fn may_leave(&self, now_ns: u64, theme: &Theme) -> bool {
        let delay = if self.direct {
            0
        } else if self.stable {
            (f64::from(theme.loader_stable_hold_ms.max(0.0)) * 1e6) as u64
        } else {
            (f64::from(theme.loader_push_delay_ms.max(0.0)) * 1e6) as u64
        };
        self.leaving_since.is_none()
            && self.prepared.is_some()
            && now_ns >= self.since_ns.saturating_add(delay)
            && !self.holds()
            && self.released.is_none_or(|at| {
                let resume = (f64::from(theme.loader_resume_ms.max(0.0)) * 1e6) as u64;
                now_ns >= at.saturating_add(resume)
            })
    }

    /// Starts going to play.
    pub fn leave(&mut self, now_ns: u64) {
        if self.stable && self.leaving_since.is_none() {
            // The bar goes down out of sight from where it is; the curve's length is read
            // with the motion.
            let at = bar_level(&self.bar, self.bar_motion, now_ns, &Theme::default());
            self.bar = Towards::rest(at, now_ns);
            self.bar.aim(0.0, now_ns, 1, ease_in_cubic);
            self.bar_motion = BarMotion::Away;
            self.extended = false;
        }
        self.leaving_since.get_or_insert(now_ns);
        self.over_column = false;
        self.hover_row = None;
        self.back_hover = false;
    }

    /// Whether the screen is going to play.
    pub fn is_leaving(&self) -> bool {
        self.leaving_since.is_some()
    }

    /// Whether the screen has gone out and play may start; at once without effects.
    pub fn gone(&self, now_ns: u64, theme: &Theme) -> bool {
        let out = if theme.effects {
            (f64::from(out_ms(theme, self.out_dim)) * 1e6) as u64
        } else {
            0
        };
        self.leaving_since
            .is_some_and(|since| now_ns >= since.saturating_add(out))
    }

    /// What the draw side shows.
    pub fn frame(&self) -> LoaderFrame {
        let (rows, count) = self.row_list();
        LoaderFrame {
            since_ns: self.since_ns,
            leaving_since: self.leaving_since,
            prepared_since: self.prepared,
            loading: self.prepared.is_none(),
            held: self.holds() && self.leaving_since.is_none(),
            held_fade: self.held_fade,
            folds: self.folds,
            lit: self.lit,
            matching: self.suggestion.map(|to| self.offset_at(to)),
            scroll: self.scroll,
            over_column: self.over_column,
            back_hover: self.back_hover,
            collapsed: self.collapsed,
            direct: self.direct,
            stable: self.stable,
            bar: self.bar,
            bar_motion: self.bar_motion,
            dim: self.dim,
            out_dim: self.out_dim,
            rows,
            count,
        }
    }

    /// Whether the beatmap offset's slider stands at `offset`.
    fn offset_at(&self, offset: f64) -> bool {
        self.rows().any(|r| {
            r.row == BEATMAP_OFFSET_ROW
                && matches!(r.widget, RowWidget::Slider(s) if (s.value() - offset).abs() < 0.5)
        })
    }

    /// The button pressed: the beatmap offset slides to what the last play suggests.
    fn match_offset(&mut self, layout: &LoaderLayout) -> Option<LoaderEvent> {
        let to = self.suggestion.filter(|to| !self.offset_at(*to))?;
        let now_ns = self.now_ns;
        let slide = Theme::ns(layout.theme.control_slide_ms);
        for row in self.rows.iter_mut().flatten() {
            if row.row == BEATMAP_OFFSET_ROW
                && let RowWidget::Slider(slider) = &mut row.widget
            {
                slider.set_at(to, now_ns, slide);
                return Some(LoaderEvent::Changed {
                    row: usize::from(BEATMAP_OFFSET_ROW),
                    value: RowValue::Slider(slider.value()),
                });
            }
        }
        None
    }

    /// The row at `x`, `y`; not one a folding card cuts off or is closing over.
    fn slot_at(&self, x: f32, y: f32, layout: &LoaderLayout) -> Option<usize> {
        (0..self.count).find(|&i| {
            let Some(row) = &self.rows[i] else {
                return false;
            };
            if layout.stable {
                return layout.slots[i].contains(x, y);
            }
            let g = row.group.index();
            let plate = layout.groups[g];
            !layout.collapsed[g] && y < plate.y + plate.height && layout.slots[i].contains(x, y)
        })
    }

    fn open_dropdown(&self) -> Option<usize> {
        (0..self.count).find(|&i| {
            matches!(self.rows[i], Some(QuickRow { widget: RowWidget::Dropdown(d), .. }) if d.is_open())
        })
    }

    fn editing(&self) -> Option<usize> {
        (0..self.count).find(|&i| {
            matches!(self.rows[i], Some(QuickRow { widget: RowWidget::Slider(s), .. }) if s.is_editing())
        })
    }

    fn route(
        &mut self,
        i: usize,
        input: SettingsInput,
        layout: &LoaderLayout,
    ) -> Option<LoaderEvent> {
        let now_ns = self.now_ns;
        let row = self.rows.get_mut(i)?.as_mut()?;
        if layout.stable && stable_unavailable(row.row) {
            return None;
        }
        if layout.stable {
            // Stable's bar: the slider's line runs the slot's width; a press anywhere on a
            // toggle's row, its dot or its name, turns it.
            let slide = Theme::ns(layout.theme.control_slide_ms);
            let value = match &mut row.widget {
                RowWidget::Slider(slider) => crate::settings_screen::route_slider(
                    slider,
                    input,
                    &layout.stable_slider(i),
                    now_ns,
                    slide,
                )?,
                RowWidget::Toggle(toggle) => {
                    let turn = match input {
                        SettingsInput::Activate => true,
                        SettingsInput::PointerPress { x, y } => layout.slots[i].contains(x, y),
                        _ => false,
                    };
                    if !turn {
                        return None;
                    }
                    let on = !toggle.value();
                    toggle.set(on);
                    RowValue::Toggle(on)
                }
                widget => route_value(widget, input, &layout.row(i), 0)?,
            };
            return Some(LoaderEvent::Changed {
                row: usize::from(row.row),
                value,
            });
        }
        let value = route_value(&mut row.widget, input, &layout.row(i), 0)?;
        Some(LoaderEvent::Changed {
            row: usize::from(row.row),
            value,
        })
    }

    /// The pointer moved to `x`, `y`: the hover, and a slider's drag or a list's highlight.
    pub fn pointer(&mut self, x: f32, y: f32, layout: &LoaderLayout) -> Option<LoaderEvent> {
        let event = self.pointer_moved(x, y, layout);
        self.settle(&layout.theme);
        event
    }

    fn pointer_moved(&mut self, x: f32, y: f32, layout: &LoaderLayout) -> Option<LoaderEvent> {
        if self.leaving_since.is_some() {
            return None;
        }
        // A little room around the column, so that the pointer at its edge holds too.
        let room = layout.theme.widget_pad * layout.scale * 2.0;
        let column = layout.column;
        if layout.stable {
            // Ported from g0v0 12930cb: osu.Game/Screens/Play/LegacyPlayerLoaderOverlay.cs (Update)
            // The bar opens once the pointer has moved a little since the screen came, and is
            // down where the bar is, or would be open.
            let from = *self.pointer_from.get_or_insert([x, y]);
            let far = layout.theme.loader_stable_move * layout.scale;
            if (x - from[0]).hypot(y - from[1]) > far {
                self.pointer_moved = true;
            }
            let zone = if self.extended {
                layout.open
            } else {
                layout.peek
            };
            self.in_zone = y > layout.window[1] - zone;
            self.over_column = column.height > 0.0 && y >= column.y - room;
        } else {
            self.over_column =
                column.width > 0.0 && x >= column.x - room && y <= column.y + column.height + room;
        }
        self.hover_row = if self.over_column {
            self.slot_at(x, y, layout)
        } else {
            None
        };
        self.back_hover = layout.back.contains(x, y);
        self.hover_card = layout.groups.iter().position(|g| g.contains(x, y));
        let input = SettingsInput::PointerMove { x, y };
        if let Some(i) = self.open_dropdown() {
            return self.route(i, input, layout);
        }
        let dragging = (0..self.count).find(|&i| {
            matches!(self.rows[i], Some(QuickRow { widget: RowWidget::Slider(s), .. }) if s.is_dragging())
        });
        dragging.and_then(|i| self.route(i, input, layout))
    }

    /// A press of the primary button at `x`, `y`.
    pub fn press(&mut self, x: f32, y: f32, layout: &LoaderLayout) -> Option<LoaderEvent> {
        let event = self.pressed(x, y, layout);
        self.settle(&layout.theme);
        event
    }

    fn pressed(&mut self, x: f32, y: f32, layout: &LoaderLayout) -> Option<LoaderEvent> {
        if self.leaving_since.is_some() {
            // Until the play is there, it can still be called off.
            return layout.back.contains(x, y).then_some(LoaderEvent::Back);
        }
        let input = SettingsInput::PointerPress { x, y };
        if let Some(i) = self.editing().or_else(|| self.open_dropdown()) {
            return self.route(i, input, layout).or(Some(LoaderEvent::Absorbed));
        }
        if layout.back.contains(x, y) {
            return Some(LoaderEvent::Back);
        }
        // A press anywhere on a header folds or unfolds its group.
        if let Some(group) = QuickGroup::ALL
            .into_iter()
            .find(|g| layout.headers[g.index()].contains(x, y))
        {
            let g = group.index();
            self.collapsed[g] = !self.collapsed[g];
            self.hover_row = None;
            // From where the card stands now, so a press mid-way turns it back.
            let to = if self.collapsed[g] { 0.0 } else { 1.0 };
            let fold = Theme::ns(layout.theme.loader_fold_ms);
            self.folds[g].aim(to, self.now_ns, fold, ease_in_out_cubic);
            return Some(LoaderEvent::Folded {
                collapsed: self.collapsed,
            });
        }
        let offset = QuickGroup::Offset.index();
        if layout.matcher.contains(x, y) && !layout.collapsed[offset] {
            return self.match_offset(layout).or(Some(LoaderEvent::Absorbed));
        }
        let i = self.slot_at(x, y, layout)?;
        self.route(i, input, layout).or(Some(LoaderEvent::Absorbed))
    }

    /// The primary button released: ends a slider's drag.
    pub fn release(&mut self, layout: &LoaderLayout) -> Option<LoaderEvent> {
        let mut event = None;
        for i in 0..self.count {
            if matches!(
                self.rows[i],
                Some(QuickRow {
                    widget: RowWidget::Slider(_),
                    ..
                })
            ) {
                event = self
                    .route(i, SettingsInput::PointerRelease, layout)
                    .or(event);
            }
        }
        self.settle(&layout.theme);
        event
    }

    /// A key, in the settings screen's terms: arrows step the row under the pointer, Enter
    /// starts and commits typing a slider's value, typing edits it; Back leaves the typing
    /// or the list first, then the screen.
    pub fn key(&mut self, input: SettingsInput, layout: &LoaderLayout) -> Option<LoaderEvent> {
        let event = self.keyed(input, layout);
        self.settle(&layout.theme);
        event
    }

    fn keyed(&mut self, input: SettingsInput, layout: &LoaderLayout) -> Option<LoaderEvent> {
        if self.leaving_since.is_some() {
            return (input == SettingsInput::Back).then_some(LoaderEvent::Back);
        }
        if let Some(i) = self.editing().or_else(|| self.open_dropdown()) {
            return self.route(i, input, layout).or(Some(LoaderEvent::Absorbed));
        }
        match input {
            SettingsInput::Back => Some(LoaderEvent::Back),
            SettingsInput::Scroll { lines } if self.over_column => self
                .scrolled(lines, layout)
                .then_some(LoaderEvent::Absorbed),
            SettingsInput::Left | SettingsInput::Right | SettingsInput::Activate => {
                let i = self.hover_row?;
                self.route(i, input, layout).or(Some(LoaderEvent::Absorbed))
            }
            _ => None,
        }
    }
}

/// Whether a control is being used: dragged, typed into or with its list open.
fn uses(widget: &RowWidget) -> bool {
    match widget {
        RowWidget::Slider(s) => s.is_dragging() || s.is_editing(),
        RowWidget::Dropdown(d) => d.is_open(),
        _ => false,
    }
}

/// The screen as the draw side sees it; `Copy`.
#[derive(Clone, Copy, Debug)]
pub struct LoaderFrame {
    pub since_ns: u64,
    pub leaving_since: Option<u64>,
    /// When the play was prepared, if it is.
    pub prepared_since: Option<u64>,
    /// The play is still being prepared.
    pub loading: bool,
    /// The start is held back by the pointer on the quick settings or a control in use.
    pub held: bool,
    held_fade: Towards,
    folds: [Towards; GROUPS],
    lit: [Towards; GROUPS],
    /// With a last play to match: whether the slider stands at what it suggests.
    matching: Option<bool>,
    scroll: Towards,
    /// The pointer is on the quick settings.
    pub over_column: bool,
    /// The pointer is on the back button.
    pub back_hover: bool,
    /// The groups folded to their headers.
    pub collapsed: [bool; GROUPS],
    /// Without the card and the column ([`PlayerLoader::direct`]).
    pub direct: bool,
    /// Stable's interface ([`PlayerLoader::stable`]) and its bar.
    pub stable: bool,
    bar: Towards,
    bar_motion: BarMotion,
    /// How much darker the scene gets.
    pub dim: f32,
    /// How dark it goes going to play ([`PlayerLoader::set_out_dim`]).
    pub out_dim: f32,
    pub rows: [QuickRow; MAX_QUICK_ROWS],
    pub count: usize,
}

impl LoaderFrame {
    /// The layout of the frame's screen in a `width` × `height` window.
    pub fn layout(&self, width: f32, height: f32, theme: &Theme) -> LoaderLayout {
        if self.direct {
            LoaderLayout::direct(width, height, theme)
        } else if self.stable {
            let level = bar_level(&self.bar, self.bar_motion, u64::MAX, theme);
            LoaderLayout::stable(width, height, theme, &self.rows[..self.count], level)
        } else {
            LoaderLayout::new(
                width,
                height,
                theme,
                &self.rows[..self.count],
                self.collapsed,
            )
        }
    }

    /// The layout as it stands at `now_ns`, while cards fold.
    fn layout_at(&self, width: f32, height: f32, theme: &Theme, now_ns: u64) -> LoaderLayout {
        if self.direct {
            return LoaderLayout::direct(width, height, theme);
        }
        if self.stable {
            let level = bar_level(&self.bar, self.bar_motion, now_ns, theme);
            return LoaderLayout::stable(width, height, theme, &self.rows[..self.count], level);
        }
        let heights = self
            .folds
            .map(|f| height_share(opened(&f, now_ns, theme), theme));
        let scroll = self
            .scroll
            .at(now_ns, Theme::ns(theme.loader_fold_ms), ease_in_out_cubic);
        LoaderLayout::at_heights(
            width,
            height,
            theme,
            &self.rows[..self.count],
            self.collapsed,
            heights,
            self.matching.is_some(),
            scroll * theme.scale(height),
        )
    }

    /// How far the screen has gone out at `now_ns`, 0 to 1; 1 at once without effects.
    pub fn out(&self, now_ns: u64, theme: &Theme) -> f32 {
        let Some(since) = self.leaving_since else {
            return 0.0;
        };
        if !theme.effects {
            return 1.0;
        }
        ease_out_cubic(progress(
            since,
            now_ns,
            Theme::ns(out_ms(theme, self.out_dim)),
        ))
    }

    /// How visible the loading arc around the logo is at `now_ns`, 0 to 1: it fades in as
    /// the screen comes, and out once the play is prepared.
    pub fn arc(&self, now_ns: u64, theme: &Theme) -> f32 {
        let fade = Theme::ns(theme.loader_arc_fade_ms);
        let shown = progress(self.since_ns, now_ns, fade);
        let gone = self
            .prepared_since
            .map_or(0.0, |since| progress(since, now_ns, fade));
        (shown * (1.0 - gone) * (1.0 - self.out(now_ns, theme))).clamp(0.0, 1.0)
    }

    /// How far round the arc has turned at `now_ns`, in turns.
    pub fn arc_turns(&self, now_ns: u64, theme: &Theme) -> f32 {
        let turn = Theme::ns(theme.loader_arc_turn_ms).max(1);
        let elapsed = now_ns.saturating_sub(self.since_ns);
        (elapsed % turn) as f32 / turn as f32
    }

    /// The logo's opacity and size, as parts of its own, at `now_ns`: going to play it
    /// fades and shrinks a little with the card.
    pub fn logo_fade(&self, now_ns: u64, theme: &Theme) -> (f32, f32) {
        let out = self.out(now_ns, theme);
        (1.0 - out, 1.0 - 0.2 * out)
    }
}

/// The beatmap the card shows; cloning it shares the strings.
#[derive(Clone, Debug, Default)]
pub struct LoaderCard {
    /// Changes with the beatmap: the draw side lays the texts out again when it does.
    pub key: u64,
    pub title: Arc<str>,
    pub artist: Arc<str>,
    pub version: Arc<str>,
    /// Star rating with the selected mods, when known.
    pub stars: Option<f32>,
    /// CS, AR, OD, HP with the selected mods.
    pub stats: [f32; 4],
    pub mods: ScoreMods,
    /// The mods' columns in the mod select, as indices into [`Theme::mod_column_tints`]
    /// (none past them: the accent).
    pub mod_kinds: [u8; CARD_MODS],
    /// The setting each mod shows after its acronym, as on the song select's pills: a
    /// custom speed ("DT 1.20x"), Difficulty Adjust's approach rate.
    pub mod_details: [crate::song_select::mod_select::TileDetail; CARD_MODS],
    pub offset: LoaderOffset,
}

/// The texts of the screen that do not come from the beatmap.
#[derive(Clone, Debug, Default)]
pub struct LoaderLabels {
    /// Group headers: visual, audio, offset, input.
    pub groups: [String; GROUPS],
    /// The hint at the bottom, before and after the key's chip: «Loading… hover the
    /// settings to pause,» «Esc» «to go back».
    pub hint_before: String,
    pub hint_key: String,
    pub hint_after: String,
    /// In the hint's place while the pointer holds play back.
    pub held: String,
    pub back: String,
    /// The bars' captions: CS, AR, OD, HP.
    pub stats: [String; 4],
    /// The name of the beatmap offset's slider, and its unit.
    pub beatmap_offset: String,
    pub offset_unit: String,
    /// Stable's bar (ADR-0319): its heading's two words and its toggles' caption, and its
    /// toggles' names in stable's words, in the order the rows come: disable storyboard,
    /// ignore the beatmap's skin, ignore its hitsounds, disable video.
    pub stable_visual: String,
    pub stable_settings: String,
    pub stable_options: String,
    pub stable_toggles: [String; 4],
}

/// The offset card's texts about the last play of this beatmap, made by the application.
#[derive(Clone, Debug, Default)]
pub struct LoaderOffset {
    /// «Match the last play: -4 ms»; empty without a last play to match.
    pub button: Arc<str>,
    /// «Matched», once the slider is there.
    pub matched: Arc<str>,
    /// «On average 4 ms early», or what to do to have it.
    pub note: Arc<str>,
}

/// How many mod acronyms the card shows.
pub const CARD_MODS: usize = crate::song_select::MAX_SCORE_MODS;

/// The draw side of the screen.
pub struct PlayerLoaderView {
    theme: Theme,
    type_setter: Typesetter,
    scale: f32,
    seen: Option<u64>,
    title: Line,
    artist: Line,
    version: Line,
    stars: Line,
    star_value: Option<f32>,
    stats: [f32; 4],
    stat_labels: [Line; 4],
    stat_values: [Line; 4],
    mods: [Line; CARD_MODS],
    mod_kinds: [u8; CARD_MODS],
    mod_count: usize,
    groups: [Line; GROUPS],
    /// The sliders' names, on their rows' top lines; laid out again when a name changes
    /// (another language).
    row_labels: [Line; MAX_QUICK_ROWS],
    row_label_scale: [f32; MAX_QUICK_ROWS],
    hint_before: Line,
    hint_key: Line,
    hint_after: Line,
    held: Line,
    back: Line,
    /// The beatmap offset's name and slider, and the card's button and line.
    offset_name: Line,
    offset_slider: SliderView,
    offset_button: Line,
    offset_matched: Line,
    offset_note: Line,
    /// Stable's bar: its heading's two words, its toggles' caption, the rows' names at its
    /// sizes, and the scale they were laid out for.
    stable_visual: Line,
    stable_settings: Line,
    stable_options: Line,
    stable_labels: [Line; MAX_QUICK_ROWS],
    stable_toggles: [String; 4],
    stable_scale: f32,
}

impl PlayerLoaderView {
    pub fn new(
        registry: Arc<FontRegistry>,
        theme: Theme,
        labels: &LoaderLabels,
    ) -> PlayerLoaderView {
        let registry_for_offset = Arc::clone(&registry);
        PlayerLoaderView {
            theme,
            type_setter: Typesetter::new(registry, theme.font_weight),
            scale: 0.0,
            seen: None,
            title: Line::new(""),
            artist: Line::new(""),
            version: Line::new(""),
            stars: Line::new(""),
            star_value: None,
            stats: [0.0; 4],
            stat_labels: std::array::from_fn(|i| Line::new(&labels.stats[i])),
            stat_values: std::array::from_fn(|_| Line::new("")),
            mods: std::array::from_fn(|_| Line::new("")),
            mod_kinds: [u8::MAX; CARD_MODS],
            mod_count: 0,
            groups: std::array::from_fn(|i| Line::new(&labels.groups[i])),
            row_labels: std::array::from_fn(|_| Line::new("")),
            row_label_scale: [0.0; MAX_QUICK_ROWS],
            hint_before: Line::new(&labels.hint_before),
            hint_key: Line::new(&labels.hint_key),
            hint_after: Line::new(&labels.hint_after),
            held: Line::new(&labels.held),
            back: Line::new(&labels.back),
            offset_name: Line::new(&labels.beatmap_offset),
            offset_slider: SliderView::new(
                Arc::clone(&registry_for_offset),
                theme.settings(),
                0,
                &labels.offset_unit,
            ),
            offset_button: Line::new(""),
            offset_matched: Line::new(""),
            offset_note: Line::new(""),
            stable_visual: Line::new(&labels.stable_visual),
            stable_settings: Line::new(&labels.stable_settings),
            stable_options: Line::new(&labels.stable_options),
            stable_labels: std::array::from_fn(|_| Line::new("")),
            stable_toggles: labels.stable_toggles.clone(),
            stable_scale: 0.0,
        }
    }

    /// Takes another interface scale (ADR-0230); the texts are laid out again at the next
    /// `push`, which sees the scale changed. Nothing when it is the one in force.
    pub fn set_ui_scale(&mut self, ui_scale: f32) {
        self.theme.set_ui_scale(ui_scale);
    }

    /// Takes another theme; the texts are laid out again.
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.scale = 0.0;
    }

    /// Lays the texts out for `scale` and `card`, when either changed. Allocates then.
    fn lay_out(&mut self, card: &LoaderCard, scale: f32) {
        if self.scale == scale && self.seen == Some(card.key) {
            return;
        }
        let theme = self.theme;
        let fill = |line: &mut Line, text: &str| {
            line.text.clear();
            line.text.push_str(if text.is_empty() { "-" } else { text });
        };
        fill(&mut self.title, &card.title);
        fill(&mut self.artist, &card.artist);
        fill(&mut self.version, &card.version);
        self.stars.text.clear();
        self.star_value = card.stars;
        if let Some(stars) = card.stars {
            crate::song_select::push_stars(&mut self.stars.text, stars);
        }
        self.stats = card.stats;
        for (line, value) in self.stat_values.iter_mut().zip(card.stats) {
            line.text.clear();
            crate::song_select::info_panel::push_difficulty(&mut line.text, value);
        }
        self.mod_count = 0;
        for ((line, acronym), detail) in self
            .mods
            .iter_mut()
            .zip(card.mods.iter())
            .zip(card.mod_details)
        {
            line.text.clear();
            line.text.push_str(acronym);
            crate::song_select::view::push_detail(&mut line.text, detail);
            self.mod_count += 1;
        }
        self.mod_kinds = card.mod_kinds;
        // Long names wrap under the logo: no ellipsis (rule of ADR-0221).
        let room = theme.loader_bar_width * scale * 3.0;
        let ts = &mut self.type_setter;
        ts.lay_out_centred(
            &mut self.title,
            theme.heading_face(theme.loader_title_size * scale),
            room,
            3,
        );
        ts.lay_out_centred(
            &mut self.artist,
            theme.regular_face(theme.loader_artist_size * scale),
            room,
            2,
        );
        ts.lay_out_face(
            &mut self.version,
            theme.heading_face(theme.loader_artist_size * scale),
        );
        let small = theme.value_text_size * scale;
        ts.lay_out_face(&mut self.stars, theme.heading_face(small));
        for line in self.stat_labels.iter_mut().chain(&mut self.stat_values) {
            ts.lay_out_face(line, theme.semibold_face(small));
        }
        for line in &mut self.mods[..self.mod_count] {
            ts.lay_out_face(line, theme.heading_face(theme.note_size * scale));
        }
        for line in &mut self.groups {
            ts.lay_out_face(line, theme.heading_face(theme.section_text_size * scale));
        }
        for line in [&mut self.hint_before, &mut self.hint_after, &mut self.held] {
            ts.lay_out_face(line, theme.regular_face(small));
        }
        ts.lay_out_face(
            &mut self.hint_key,
            theme.heading_face(theme.note_size * scale),
        );
        ts.lay_out_face(&mut self.back, theme.semibold_face(small));
        ts.lay_out_face(&mut self.offset_name, theme.caption_face(scale));
        let room = theme.loader_column_width * scale - 4.0 * theme.widget_pad * scale;
        for (line, text, face) in [
            (
                &mut self.offset_button,
                &card.offset.button,
                theme.semibold_face(small),
            ),
            (
                &mut self.offset_matched,
                &card.offset.matched,
                theme.semibold_face(small),
            ),
            (
                &mut self.offset_note,
                &card.offset.note,
                theme.regular_face(theme.note_size * scale),
            ),
        ] {
            line.text.clear();
            line.text.push_str(text);
            ts.lay_out_wrapped(line, face, room);
        }
        self.scale = scale;
        self.seen = Some(card.key);
    }

    /// Draws the screen at `now_ns` with the layer's `opacity` (its transition, ADR-0126).
    /// `rows` draws the quick settings. The logo is the application's (see the module).
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        rows: &mut SettingsView,
        frame: &LoaderFrame,
        card: &LoaderCard,
        width: f32,
        height: f32,
        opacity: f32,
        now_ns: u64,
        white: AtlasRegion,
    ) {
        let theme = self.theme;
        let layout = frame.layout_at(width, height, &theme, now_ns);
        let scale = layout.scale;
        self.lay_out(card, scale);
        let ms = |ms: f32| (f64::from(ms.max(0.0)) * 1e6) as u64;
        let (fade, grow, slide) = if theme.effects {
            (
                ease_out_cubic(progress(frame.since_ns, now_ns, ms(theme.loader_fade_ms))),
                ease_out_quint(progress(frame.since_ns, now_ns, ms(theme.loader_grow_ms))),
                ease_out_cubic(progress(frame.since_ns, now_ns, ms(theme.loader_column_ms))),
            )
        } else {
            (1.0, 1.0, 1.0)
        };
        let out = frame.out(now_ns, &theme);
        let away = if theme.effects {
            let out_since = frame.leaving_since.unwrap_or(u64::MAX);
            ease_out_quint(progress(out_since, now_ns, ms(2.0 * theme.loader_out_ms)))
        } else {
            out
        };
        let all = Rect {
            x: 0.0,
            y: 0.0,
            width,
            height,
        };
        // The scene darkens to the play's dim (`storyboard-direct.png`).
        if (frame.direct || frame.stable) && frame.dim > 0.0 {
            let shade = slam_render::Color {
                a: (frame.dim * fade * opacity).clamp(0.0, 1.0),
                ..slam_render::Color::rgb(0.0, 0.0, 0.0)
            };
            crate::widgets::fill(shapes, white, &all, shade);
        }
        if frame.stable {
            self.push_stable(
                shapes, text, glyphs, rows, &layout, frame, opacity, out, now_ns, white,
            );
        } else if !frame.direct {
            // The card.
            let first = (shapes.len(), text.len());
            self.push_card(shapes, text, glyphs, &layout, white);
            let from = theme.loader_card_from;
            let size = (from + (1.0 - from) * grow) * (1.0 - (1.0 - from) * away);
            let alpha = (fade * (1.0 - out) * opacity).clamp(0.0, 1.0);
            let map = Affine::about(layout.logo_place().centre, size, 0.0, [0.0, 0.0]);
            shapes.transform_from(first.0, &map, [1.0, 1.0, 1.0, alpha]);
            text.transform_from(first.1, &map, [1.0, 1.0, 1.0, alpha]);
            // The hint and the back button.
            let first = (shapes.len(), text.len());
            self.push_footer(shapes, text, glyphs, &layout, frame, now_ns, white);
            let alpha = (fade * (1.0 - out) * opacity).clamp(0.0, 1.0);
            shapes.transform_from(first.0, &Affine::IDENTITY, [1.0, 1.0, 1.0, alpha]);
            text.transform_from(first.1, &Affine::IDENTITY, [1.0, 1.0, 1.0, alpha]);
            // The quick settings fade in moving a little from the right, and away going to
            // play.
            let shown = slide * (1.0 - away);
            if shown > 0.0 {
                let first = (shapes.len(), text.len());
                self.push_column(shapes, text, glyphs, rows, &layout, frame, now_ns, white);
                let dx = COLUMN_SLIDE * scale * (1.0 - shown);
                let alpha = (shown * (1.0 - out) * opacity).clamp(0.0, 1.0);
                let map = Affine::about([0.0, 0.0], 1.0, 0.0, [dx, 0.0]);
                shapes.transform_from(first.0, &map, [1.0, 1.0, 1.0, alpha]);
                text.transform_from(first.1, &map, [1.0, 1.0, 1.0, alpha]);
            }
        }
        // Going to play, everything goes to black, or to the play's first dim: the play
        // comes in from it (ADR-0191).
        if out > 0.0 && frame.out_dim > 0.0 {
            let black = slam_render::Color {
                a: (out * frame.out_dim * opacity).clamp(0.0, 1.0),
                ..slam_render::Color::rgb(0.0, 0.0, 0.0)
            };
            crate::widgets::fill(shapes, white, &all, black);
        }
    }

    /// Stable's interface (ADR-0319): the loading ring in the middle, and the bar along the
    /// bottom with its heading and the quick settings. The bar moves itself; going to play,
    /// the ring fades with the screen.
    #[allow(clippy::too_many_arguments)]
    fn push_stable(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        rows: &mut SettingsView,
        layout: &LoaderLayout,
        frame: &LoaderFrame,
        opacity: f32,
        out: f32,
        now_ns: u64,
        white: AtlasRegion,
    ) {
        let theme = self.theme;
        let scale = layout.scale;
        // The ring: only when the play takes long, after g0v0's spinner (a second's wait,
        // then a pop in), gone once the play is prepared.
        let delay = Theme::ns(theme.loader_stable_spinner_delay_ms);
        let fade = Theme::ns(theme.loader_stable_spinner_fade_ms);
        let from = frame.since_ns.saturating_add(delay);
        let shown = progress(from, now_ns, fade);
        let gone = frame
            .prepared_since
            .map_or(0.0, |since| progress(since, now_ns, fade));
        let ring = (shown * (1.0 - gone) * (1.0 - out) * opacity).clamp(0.0, 1.0);
        if ring > 0.0 {
            let pop = stable_spinner_pop(now_ns.saturating_sub(from));
            let turn = Theme::ns(theme.loader_stable_spinner_turn_ms).max(1);
            let turns = (now_ns.saturating_sub(frame.since_ns) % turn) as f32 / turn as f32;
            crate::choreography::push_loading_arc(
                shapes,
                white,
                LogoPlace {
                    centre: layout.card_centre(),
                    size: theme.loader_stable_spinner * scale * pop,
                    opacity: 1.0,
                },
                turns,
                theme.primary,
                ring,
            );
        }
        let bar = layout.bar;
        if bar.y >= layout.window[1] {
            return;
        }
        let m = theme.loader_stable;
        let k = layout.stable_unit();
        self.lay_out_stable(rows, frame, k);
        let first = (shapes.len(), text.len());
        let at = |x: f32, y: f32| [x * k, bar.y + y * k];
        crate::widgets::fill(shapes, white, &bar, theme.loader_stable_fill);
        crate::widgets::fill(
            shapes,
            white,
            &Rect {
                height: m.line * k,
                ..bar
            },
            m.line_colour,
        );
        let [x, y] = at(m.visual_at[0], m.visual_at[1]);
        push_at(
            text,
            &self.stable_visual,
            [x, y],
            m.heading_colour,
            glyphs,
            &theme,
        );
        let [x, y] = at(m.settings_at[0], m.settings_at[1]);
        push_at(
            text,
            &self.stable_settings,
            [x, y],
            Color::WHITE,
            glyphs,
            &theme,
        );
        let toggles = frame.rows[..frame.count]
            .iter()
            .any(|r| !matches!(r.widget, RowWidget::Slider(_)));
        if toggles {
            let [x, y] = at(m.toggles_x, m.caption_top);
            push_at(
                text,
                &self.stable_options,
                [x, y],
                Color::WHITE,
                glyphs,
                &theme,
            );
        }
        for r in 0..frame.count {
            let slot = layout.slots[r];
            match &frame.rows[r].widget {
                RowWidget::Slider(slider) => {
                    push_at(
                        text,
                        &self.stable_labels[r],
                        [slot.x, slot.y],
                        Color::WHITE,
                        glyphs,
                        &theme,
                    );
                    let track = layout.stable_slider(r).track;
                    let side = m.knob * k;
                    let centre = [
                        track.x + track.width * slider.fraction(),
                        track.y + track.height / 2.0,
                    ];
                    // The line stops at the ring on either side: nothing inside it.
                    let gap = side / 2.0;
                    let right = track.x + track.width;
                    for (from, to) in [(track.x, centre[0] - gap), (centre[0] + gap, right)] {
                        if to > from {
                            let part = Rect {
                                x: from,
                                width: to - from,
                                ..track
                            };
                            crate::widgets::fill(shapes, white, &part, m.accent);
                        }
                    }
                    push_ring(
                        shapes,
                        white,
                        centre,
                        side,
                        m.slider_line * k,
                        m.accent,
                        true,
                    );
                }
                widget => {
                    // Stable's words say what is turned off: the dot is full when the
                    // setting is not on. What SLAM has nothing behind is grey.
                    let unavailable = stable_unavailable(frame.rows[r].row);
                    let on = matches!(widget, RowWidget::Toggle(t) if !t.value());
                    let (dot, words) = if unavailable {
                        (m.unavailable, m.unavailable)
                    } else {
                        (m.accent, Color::WHITE)
                    };
                    let middle = slot.y + slot.height / 2.0;
                    let x = slot.x;
                    push_ring(
                        shapes,
                        white,
                        [x + m.dot_x * k, middle],
                        m.dot * k,
                        m.slider_line * k,
                        dot,
                        !on && !unavailable,
                    );
                    let line = &self.stable_labels[r];
                    push_at(
                        text,
                        line,
                        [x + m.label_x * k, middle - line.layout.height() / 2.0],
                        words,
                        glyphs,
                        &theme,
                    );
                }
            }
        }
        // Whatever of the bar is below the window is not drawn.
        let bottom = layout.window[1];
        shapes.clip_y_from(first.0, bar.y, bottom);
        text.clip_y_from(first.1, bar.y, bottom);
        let alpha = opacity.clamp(0.0, 1.0);
        shapes.transform_from(first.0, &Affine::IDENTITY, [1.0, 1.0, 1.0, alpha]);
        text.transform_from(first.1, &Affine::IDENTITY, [1.0, 1.0, 1.0, alpha]);
    }

    /// Lays out stable's bar's texts at `k` stable pixels a pixel, when the scale or a row's
    /// name changed. Allocates then.
    fn lay_out_stable(&mut self, rows: &SettingsView, frame: &LoaderFrame, k: f32) {
        let theme = self.theme;
        let m = theme.loader_stable;
        let ts = &mut self.type_setter;
        if self.stable_scale != k {
            ts.lay_out_face(
                &mut self.stable_visual,
                theme.heading_face(m.visual_size * k),
            );
            ts.lay_out_face(
                &mut self.stable_settings,
                theme.heading_face(m.settings_size * k),
            );
            ts.lay_out_face(
                &mut self.stable_options,
                theme.heading_face(m.caption_size * k),
            );
        }
        let mut toggle = 0;
        for r in 0..frame.count {
            let row = frame.rows[r];
            let slider = matches!(row.widget, RowWidget::Slider(_));
            let name = if slider {
                rows.shown_label(usize::from(row.row))
                    .map_or("", |(t, _)| t)
            } else {
                toggle += 1;
                self.stable_toggles
                    .get(toggle - 1)
                    .map_or("", String::as_str)
            };
            let line = &mut self.stable_labels[r];
            if line.text != name || self.stable_scale != k {
                line.text.clear();
                line.text.push_str(name);
                // The slider's name is a caption over it, as «Options»; the toggles' names
                // are plain.
                let face = if slider {
                    theme.heading_face(m.caption_size * k)
                } else {
                    theme.regular_face(m.label_size * k)
                };
                ts.lay_out_face(line, face);
            }
        }
        self.stable_scale = k;
    }

    /// The card under the logo: title, artist, stars and difficulty, the CS/AR/OD/HP
    /// bars and the mods (`loader.png`).
    fn push_card(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &LoaderLayout,
        white: AtlasRegion,
    ) {
        let theme = self.theme;
        let scale = layout.scale;
        let [cx, _] = layout.card_centre();
        let gap = theme.widget_pad * scale * 2.0;
        let text_colour = theme.text;
        let mut y = layout.card_top();
        // Title and artist.
        // The wrapped lines are centred in the room they were laid out in.
        let room = theme.loader_bar_width * scale * 3.0;
        let title_h = self.title.layout.height();
        crate::text::push_text(
            text,
            &self.title.layout,
            [cx - room / 2.0, y],
            text_colour,
            glyphs,
            &theme,
        );
        y += title_h;
        let artist_h = self.artist.layout.height();
        crate::text::push_text(
            text,
            &self.artist.layout,
            [cx - room / 2.0, y],
            faded(text_colour, 0.7),
            glyphs,
            &theme,
        );
        y += artist_h + gap;
        // The stars' pill and the difficulty's name, as the song select's card has them.
        let row_h = self.version.layout.height();
        let version_w = self.version.layout.width();
        let small_gap = gap / 2.0;
        let pill_w = if self.star_value.is_some() {
            crate::song_select::info_panel::star_pill_width(&self.stars, &theme, scale)
        } else {
            0.0
        };
        let row_w = version_w
            + if pill_w > 0.0 {
                small_gap + pill_w
            } else {
                0.0
            };
        let left = cx - row_w / 2.0;
        let mid = y + row_h / 2.0;
        if let Some(stars) = self.star_value {
            let shapes = std::cell::RefCell::new(&mut *shapes);
            let texts = std::cell::RefCell::new((&mut *text, &mut *glyphs));
            crate::song_select::info_panel::push_star_pill(
                &mut |rect: &Rect, colour, look| {
                    draw(
                        &mut shapes.borrow_mut(),
                        white,
                        rect,
                        colour,
                        look,
                        &theme,
                        scale,
                    );
                },
                &mut |line: &crate::menu::view::Line, x: f32, centre_y: f32, colour| {
                    let (text, glyphs) = &mut *texts.borrow_mut();
                    crate::text::push_text(
                        text,
                        &line.layout,
                        [x, centre_y - line.layout.height() / 2.0],
                        colour,
                        glyphs,
                        &theme,
                    );
                },
                &self.stars,
                stars,
                &theme,
                scale,
                left,
                mid,
            );
        }
        let version_x = left
            + if pill_w > 0.0 {
                pill_w + small_gap
            } else {
                0.0
            };
        push_centred(
            text,
            &self.version,
            [version_x + version_w / 2.0, mid],
            text_colour,
            glyphs,
            &theme,
        );
        y += row_h + gap;
        // CS, AR, OD, HP: caption, bar out of 10, value.
        let bar_w = theme.loader_bar_width * scale;
        let bar_row = theme.loader_bar_row * scale;
        let caption_w = self
            .stat_labels
            .iter()
            .map(|l| l.layout.width())
            .fold(0.0, f32::max);
        let value_w = 2.0 * self.stat_values[0].layout.height();
        let total = caption_w + small_gap + bar_w + small_gap + value_w;
        let x0 = cx - total / 2.0;
        let thickness = theme.widget_track_height * scale;
        for i in 0..4 {
            let mid = y + bar_row / 2.0;
            let label = &self.stat_labels[i];
            push_centred(
                text,
                label,
                [x0 + label.layout.width() / 2.0, mid],
                faded(text_colour, 0.65),
                glyphs,
                &theme,
            );
            let track = Rect {
                x: x0 + caption_w + small_gap,
                y: mid - thickness / 2.0,
                width: bar_w,
                height: thickness,
            };
            draw(
                shapes,
                white,
                &track,
                theme.bg[3],
                Look::Pill,
                &theme,
                scale,
            );
            let part = (self.stats[i] / 10.0).clamp(0.0, 1.0);
            if part > 0.0 {
                let filled = Rect {
                    width: bar_w * part,
                    ..track
                };
                draw(
                    shapes,
                    white,
                    &filled,
                    theme.primary,
                    Look::Pill,
                    &theme,
                    scale,
                );
            }
            let value = &self.stat_values[i];
            let right = x0 + total;
            push_centred(
                text,
                value,
                [right - value.layout.width() / 2.0, mid],
                text_colour,
                glyphs,
                &theme,
            );
            y += bar_row;
        }
        y += gap;
        // The mods, as pills in their columns' colours.
        if self.mod_count > 0 {
            let height = self.mods[0].layout.height() * 2.0;
            let pad = height * 0.4;
            let widths = self.mods[..self.mod_count]
                .iter()
                .map(|l| l.layout.width() + 2.0 * pad);
            let total: f32 = widths.clone().sum::<f32>() + gap * (self.mod_count - 1) as f32 / 2.0;
            let mut x = cx - total / 2.0;
            for ((line, w), kind) in self.mods[..self.mod_count]
                .iter()
                .zip(widths)
                .zip(self.mod_kinds)
            {
                let kind = usize::from(kind);
                let tint = crate::mod_sign::ink(&theme, kind);
                let pill = Rect {
                    x,
                    y,
                    width: w,
                    height,
                };
                shadow(shapes, white, &pill, &theme, scale, 1.0);
                draw(
                    shapes,
                    white,
                    &pill,
                    crate::mod_sign::plate(&theme, kind),
                    Look::Radius(crate::mod_sign::radius(height) / scale),
                    &theme,
                    scale,
                );
                push_centred(text, line, pill.centre(), tint, glyphs, &theme);
                x += w + gap / 2.0;
            }
        }
    }

    /// The hint at the bottom and the back button at the bottom left.
    #[allow(clippy::too_many_arguments)]
    fn push_footer(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &LoaderLayout,
        frame: &LoaderFrame,
        now_ns: u64,
        white: AtlasRegion,
    ) {
        let theme = self.theme;
        let scale = layout.scale;
        let back = layout.back;
        let mid = back.y + back.height / 2.0;
        let [cx, _] = layout.card_centre();
        let gap = theme.widget_pad * scale;
        let dim = faded(theme.text, 0.7);
        // The hint and the line saying the start is paused take turns in one place: one
        // fades out before the other fades in.
        let turn = frame.held_fade.at(
            now_ns,
            Theme::ns(theme.loader_held_fade_ms),
            ease_in_out_cubic,
        );
        let held = (2.0 * turn - 1.0).max(0.0);
        if held > 0.0 {
            // As lazer's blocking layer: breathing between 0.6 and 1.
            let seconds = (now_ns as f64 / 1e9) as f32;
            let wave = 0.5 + 0.5 * (seconds * std::f32::consts::TAU).sin();
            push_centred(
                text,
                &self.held,
                [cx, mid],
                faded(theme.text, (0.6 + 0.4 * wave) * held),
                glyphs,
                &theme,
            );
        }
        let hint = (1.0 - 2.0 * turn).max(0.0);
        if hint > 0.0 {
            let first = (shapes.len(), text.len());
            let dim = faded(dim, hint);
            let chip_w = self.hint_key.layout.width() + 2.0 * gap;
            let chip_h = self.hint_key.layout.height() * 1.7;
            let total = self.hint_before.layout.width()
                + gap
                + chip_w
                + gap
                + self.hint_after.layout.width();
            let mut x = cx - total / 2.0;
            push_centred(
                text,
                &self.hint_before,
                [x + self.hint_before.layout.width() / 2.0, mid],
                dim,
                glyphs,
                &theme,
            );
            x += self.hint_before.layout.width() + gap;
            let chip = Rect {
                x,
                y: mid - chip_h / 2.0,
                width: chip_w,
                height: chip_h,
            };
            shadow(shapes, white, &chip, &theme, scale, 1.0);
            draw(
                shapes,
                white,
                &chip,
                theme.widget_popup_fill,
                Look::Round,
                &theme,
                scale,
            );
            push_centred(
                text,
                &self.hint_key,
                chip.centre(),
                faded(theme.text, hint),
                glyphs,
                &theme,
            );
            x += chip_w + gap;
            push_centred(
                text,
                &self.hint_after,
                [x + self.hint_after.layout.width() / 2.0, mid],
                dim,
                glyphs,
                &theme,
            );
            // The key's chip fades with the words.
            shapes.transform_from(first.0, &Affine::IDENTITY, [1.0, 1.0, 1.0, hint]);
        }
        // Back: a chevron and its word on a plate, the key's chip after them with hints on.
        let fill = if frame.back_hover {
            theme.widget_accent_fill
        } else {
            theme.widget_popup_fill
        };
        let hints = theme.hotkey_hints;
        let chip_w = if hints {
            self.hint_key.layout.width() + 2.0 * gap
        } else {
            0.0
        };
        let side = back.height * 0.42;
        let content =
            side + gap + self.back.layout.width() + if hints { gap + chip_w } else { 0.0 };
        let width = back.width.max(content + 3.0 * gap);
        let plate = Rect { width, ..back };
        shadow(shapes, white, &plate, &theme, scale, 1.0);
        draw(shapes, white, &plate, fill, Look::Round, &theme, scale);
        let mut x = plate.x + (plate.width - content) / 2.0;
        crate::text::push_icon(
            text,
            glyphs,
            Icon::ChevronLeft,
            [x, mid - side / 2.0],
            side,
            theme.text,
            &theme,
        );
        x += side + gap;
        push_centred(
            text,
            &self.back,
            [x + self.back.layout.width() / 2.0, mid],
            theme.text,
            glyphs,
            &theme,
        );
        if hints {
            x += self.back.layout.width() + gap;
            let chip_h = self.hint_key.layout.height() * 1.6;
            let chip = Rect {
                x,
                y: mid - chip_h / 2.0,
                width: chip_w,
                height: chip_h,
            };
            draw(
                shapes,
                white,
                &chip,
                faded(theme.bg[3], 0.8),
                Look::Round,
                &theme,
                scale,
            );
            push_centred(text, &self.hint_key, chip.centre(), dim, glyphs, &theme);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_column(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        rows: &mut SettingsView,
        layout: &LoaderLayout,
        frame: &LoaderFrame,
        now_ns: u64,
        white: AtlasRegion,
    ) {
        let theme = self.theme;
        let scale = layout.scale;
        let fade = Theme::ns(theme.loader_card_fade_ms);
        for group in QuickGroup::ALL {
            let i = group.index();
            let plate = layout.groups[i];
            if plate.height <= 0.0 {
                continue;
            }
            // Half transparent until pointed at, as lazer's cards: then its full fill.
            let lit = frame.lit[i].at(now_ns, fade, ease_in_out_cubic);
            let fill = Color::mix(theme.loader_card_idle, theme.widget_popup_fill, lit);
            shadow(shapes, white, &plate, &theme, scale, lit);
            draw(shapes, white, &plate, fill, Look::Round, &theme, scale);
            push_left(
                text,
                &self.groups[i],
                &layout.headers[i],
                0.0,
                theme.text,
                glyphs,
                &theme,
            );
            // The fold button, flat: its arrow points up while the group is open and turns
            // to point down as it folds.
            let fold = layout.folds[i];
            draw(
                shapes,
                white,
                &fold,
                faded(theme.bg[3], 0.8 * (0.4 + 0.6 * lit)),
                Look::Round,
                &theme,
                scale,
            );
            let open = opened(&frame.folds[i], now_ns, &theme);
            let turned = if theme.animations == Animations::Reduced {
                f32::from(u8::from(frame.collapsed[i]))
            } else {
                1.0 - open
            };
            let side = fold.height * 0.55;
            let first = text.len();
            crate::text::push_icon(
                text,
                glyphs,
                Icon::ChevronUp,
                [
                    fold.x + (fold.width - side) / 2.0,
                    fold.y + (fold.height - side) / 2.0,
                ],
                side,
                faded(theme.text, 0.8),
                &theme,
            );
            if turned > 0.0 {
                let map = Affine::about(
                    fold.centre(),
                    1.0,
                    turned * std::f32::consts::PI,
                    [0.0, 0.0],
                );
                text.transform_from(first, &map, [1.0; 4]);
            }
            let mine = || {
                frame.rows[..frame.count]
                    .iter()
                    .enumerate()
                    .filter(move |(_, r)| r.group == group)
            };
            let members = mine().count();
            let first = (shapes.len(), text.len());
            for (k, (r, row)) in mine().enumerate() {
                let alpha = row_alpha(open, k, members, theme.loader_fold_stagger);
                if layout.slots[r].height <= 0.0 || alpha <= 0.0 {
                    continue;
                }
                self.push_quick_row(
                    shapes, text, glyphs, rows, layout, r, row, alpha, now_ns, white,
                );
            }
            if group == QuickGroup::Offset && open > 0.0 {
                self.push_matcher(shapes, text, glyphs, layout, frame, open, white);
            }
            // The card cuts its rows off while it folds.
            if open < 1.0 {
                let top = layout.headers[i].y + layout.headers[i].height;
                let bottom = (plate.y + plate.height).max(top);
                shapes.clip_y_from(first.0, top, bottom);
                text.clip_y_from(first.1, top, bottom);
            }
        }
    }
    /// Quick setting `r`, `row`, at `alpha`: its name, and its control drawn by the
    /// settings screen's view.
    #[allow(clippy::too_many_arguments)]
    fn push_quick_row(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        rows: &mut SettingsView,
        layout: &LoaderLayout,
        r: usize,
        row: &QuickRow,
        alpha: f32,
        now_ns: u64,
        white: AtlasRegion,
    ) {
        let theme = self.theme;
        let scale = layout.scale;
        let [width, height] = layout.window;
        // The name on a slider's top line, the track and the value's chip under
        // it (drawn by the row); on any other row, left of its control.
        let own = row.row == BEATMAP_OFFSET_ROW;
        let name = if own {
            self.offset_name.text.as_str()
        } else {
            rows.shown_label(usize::from(row.row))
                .map_or("", |(t, _)| t)
        };
        let line = &mut self.row_labels[r];
        if line.text != name || self.row_label_scale[r] != scale {
            line.text.clear();
            line.text.push_str(name);
            // The settings menu's row names (ADR-0246).
            self.type_setter
                .lay_out_face(line, theme.caption_face(scale));
            self.row_label_scale[r] = scale;
        }
        let slot = layout.slots[r];
        let top = if layout.stacked[r] {
            Rect {
                height: slot.height * crate::settings_screen::STACKED_LINE,
                ..slot
            }
        } else {
            slot
        };
        push_left(
            text,
            line,
            &top,
            0.0,
            faded(theme.text, alpha),
            glyphs,
            &theme,
        );
        if let (true, RowWidget::Slider(slider)) = (own, &row.widget) {
            let row_theme = layout.row_theme();
            let bounds = layout
                .row(r)
                .slider(0, crate::settings_screen::Grow::default());
            self.offset_slider.push_themed(
                shapes, text, glyphs, slider, &bounds, alpha, white, now_ns, &row_theme, false,
            );
            return;
        }
        rows.push_row(
            shapes,
            text,
            glyphs,
            &layout.row(r),
            panel_width(width, height, &theme),
            height,
            usize::from(row.row),
            &row.widget,
            alpha,
            white,
            now_ns,
        );
    }

    /// The offset card's button, «Matched» once the slider is there, and its line.
    #[allow(clippy::too_many_arguments)]
    fn push_matcher(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &LoaderLayout,
        frame: &LoaderFrame,
        alpha: f32,
        white: AtlasRegion,
    ) {
        let theme = self.theme;
        let scale = layout.scale;
        if let Some(matched) = frame.matching {
            let button = layout.matcher;
            let fill = if matched {
                faded(theme.bg[3], 0.5 * alpha)
            } else {
                faded(theme.widget_accent_fill, alpha)
            };
            draw(shapes, white, &button, fill, Look::Round, &theme, scale);
            let line = if matched {
                &self.offset_matched
            } else {
                &self.offset_button
            };
            push_centred(
                text,
                line,
                button.centre(),
                faded(theme.text, if matched { 0.7 * alpha } else { alpha }),
                glyphs,
                &theme,
            );
        }
        let note = layout.note;
        push_left(
            text,
            &self.offset_note,
            &note,
            0.0,
            faded(theme.text, 0.65 * alpha),
            glyphs,
            &theme,
        );
    }
}

/// The soft shadow under a plate drawn with [`Look::Round`], as the rest of the
/// interface casts (ADR-0210).
/// `line` with its top left corner at `at`.
fn push_at(
    text: &mut SpriteBatch,
    line: &Line,
    at: [f32; 2],
    colour: Color,
    glyphs: &mut GlyphCache,
    theme: &Theme,
) {
    let rect = Rect {
        x: at[0],
        y: at[1],
        width: line.layout.width(),
        height: line.layout.height(),
    };
    push_left(text, line, &rect, 0.0, colour, glyphs, theme);
}

/// A circle `side` across about `centre`: a ring `stroke` wide when `hollow`, a dot otherwise.
fn push_ring(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    centre: [f32; 2],
    side: f32,
    stroke: f32,
    colour: Color,
    hollow: bool,
) {
    shapes.push_shape(&slam_render::shape::Shape {
        radius: side / 2.0,
        outline: if hollow { stroke.max(1.0) } else { 0.0 },
        ..slam_render::shape::Shape::new(
            white.texture,
            white.uv,
            [centre[0] - side / 2.0, centre[1] - side / 2.0],
            [side, side],
            colour,
        )
    });
}

/// The size of the stable interface's loading ring, as a part of its own, `elapsed_ns` after
/// it starts to show: it pops in from half its size past it and back, as g0v0's spinner.
// Ported from g0v0 12930cb: osu.Game/Screens/Play/LegacyPlayerLoaderOverlay.cs (BeginLoading)
fn stable_spinner_pop(elapsed_ns: u64) -> f32 {
    let ms = (elapsed_ns / 1_000_000) as f32;
    let part = |from: f32, to: f32, start: f32, length: f32, ease: fn(f32) -> f32| {
        from + (to - from) * ease(((ms - start) / length).clamp(0.0, 1.0))
    };
    if ms < 200.0 {
        part(0.5, 1.3, 0.0, 200.0, ease_out_cubic)
    } else if ms < 400.0 {
        part(1.3, 0.9, 200.0, 200.0, ease_in_cubic)
    } else {
        part(0.9, 1.0, 400.0, 100.0, ease_out_cubic)
    }
}

fn shadow(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    rect: &Rect,
    theme: &Theme,
    scale: f32,
    strength: f32,
) {
    let plate = slam_render::shape::Shape {
        radius: theme.button_radius * scale,
        ..slam_render::shape::Shape::new(
            white.texture,
            white.uv,
            [rect.x, rect.y],
            [rect.width, rect.height],
            theme.widget_popup_fill,
        )
    };
    crate::widgets::push_shadow(shapes, &plate, theme, scale, strength);
}

impl Default for LoaderFrame {
    fn default() -> LoaderFrame {
        PlayerLoader::new(&[], [false; GROUPS], 0).frame()
    }
}

#[cfg(test)]
mod tests;
