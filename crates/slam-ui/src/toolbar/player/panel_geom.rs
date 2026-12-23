//! Where the parts of the player's queue and playlists panel are (ADR-0232): pure
//! functions of the window, the theme's scale and the model's counts, shared by hit testing
//! (update) and drawing.

use super::ToolbarLayout;
use super::snapshot::PlayerSnapshot;
use crate::menu::Rect;
use crate::theme::typography;

/// Sizes in design pixels (the card's unit), times the layout's scale.
pub(super) mod design {
    pub const PAD: f32 = 8.0;
    pub const GAP: f32 = 6.0;
    pub const TABS_H: f32 = 28.0;
    pub const TAB_INSET: f32 = 3.0;
    pub const HEAD_H: f32 = 18.0;
    pub const ROW_H: f32 = 42.0;
    pub const THUMB: f32 = 27.0;
    pub const HANDLE_W: f32 = 14.0;
    pub const CLOSE: f32 = 22.0;
    pub const LEN_W: f32 = 36.0;
    pub const FOOT_H: f32 = 32.0;
    pub const SHUFFLE_W: f32 = 84.0;
    pub const CLEAR_W: f32 = 64.0;
    pub const PL_ROW_H: f32 = 52.0;
    pub const COLLAGE: f32 = 38.0;
    pub const PLAY: f32 = 26.0;
    /// The playlist card's header: back arrow, name and count, pencil, play.
    pub const DETAIL_HEAD_H: f32 = 46.0;
    pub const BACK: f32 = 26.0;
    /// The "+" of a queue row.
    pub const ADD: f32 = 22.0;
    /// The "add to playlist" menu's width.
    pub const MENU_W: f32 = 190.0;
    pub const MENU_ROWS: usize = 6;
    pub const ICON_BTN: f32 = 22.0;
    pub const SOURCE_H: f32 = 30.0;
    pub const OPTION_H: f32 = 26.0;
    pub const OPTIONS_SHOWN: usize = 6;
    pub const QUEUE_ROWS: usize = 6;
    pub const PLAYLIST_ROWS: usize = 4;
    /// How far a removed row slides away.
    pub const AWAY: f32 = 40.0;
    /// A text that does not fit in its row's width wraps to at most this many lines.
    pub const MAX_LINES: u8 = 3;
    /// Room above and below the texts of a row.
    pub const ROW_PAD_Y: f32 = 6.0;
    /// A line's height, in times its type size.
    pub const LINE: f32 = 1.3;
}

/// The panel's two tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PanelTab {
    #[default]
    Queue,
    Playlists,
}

impl PanelTab {
    pub fn index(self) -> usize {
        match self {
            PanelTab::Queue => 0,
            PanelTab::Playlists => 1,
        }
    }
}

/// What the layout of the panel depends on besides the window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PanelShape {
    pub tab: PanelTab,
    /// Rows of "Up next".
    pub queue: usize,
    pub playlists: usize,
    /// The playlist rows have a "+" for the selected difficulty.
    pub add_slot: bool,
    pub source_open: bool,
    /// The playlist whose card is open (ADR-0234) and how many tracks it has: the panel is
    /// the card then, not a tab.
    pub detail: Option<(u16, usize)>,
    /// What the rows of the active list that wrap to more lines add to the height of the
    /// list, in pixels (ADR-0233); see [`ToolbarLayout::panel_geom_for`].
    pub extra: f32,
}

impl PanelShape {
    /// The rows of the active tab's list: the queue's, or the playlists and the "New
    /// playlist" row.
    pub fn rows(&self) -> usize {
        if let Some((_, rows)) = self.detail {
            return rows;
        }
        match self.tab {
            PanelTab::Queue => self.queue,
            PanelTab::Playlists => self.playlists + 1,
        }
    }
}

/// The parts of the panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelGeom {
    /// The panel's plate: the extension of the player's window under the card or the pill.
    pub plate: Rect,
    pub tab_bar: Rect,
    pub tabs: [Rect; 2],
    pub now_head: Rect,
    pub now_row: Rect,
    pub up_head: Rect,
    pub shuffle: Rect,
    pub clear: Rect,
    /// The rows' window; what is outside it is not drawn.
    pub list: Rect,
    pub row_h: f32,
    pub visible: usize,
    pub add: Rect,
    pub save: Rect,
    pub source_label: Rect,
    pub source: Rect,
    /// The open source list; empty when closed.
    pub options: Rect,
    /// How many options the open list shows at once: what the window has room for.
    pub options_visible: usize,
    pub scale: f32,
    /// The remaining space of a departing row, before the next live row.
    removal_gap: Option<(usize, f32)>,
    /// The active tab, and whether the playlist rows have the "+": what the rows' text
    /// widths depend on.
    pub tab: PanelTab,
    pub add_slot: bool,
    /// The playlist whose card this is, if it is one (ADR-0234).
    pub detail: Option<u16>,
    /// The card's header: back arrow, name and count, pencil and play; empty otherwise.
    pub back: Rect,
    pub head_text: Rect,
    pub head_rename: Rect,
    pub head_play: Rect,
    /// The card's footer: the held delete, and "add the selected map" on the song select.
    pub foot_delete: Rect,
    pub foot_add: Rect,
}

impl PanelGeom {
    pub(super) fn new(
        x: f32,
        y: f32,
        width: f32,
        shape: &PanelShape,
        scale: f32,
        window_h: f32,
    ) -> PanelGeom {
        let u = scale;
        let pad = design::PAD * u;
        let gap = design::GAP * u;
        let inner_x = x + pad;
        let inner_w = (width - 2.0 * pad).max(0.0);
        let row_x = x + pad / 2.0;
        let row_w = (width - pad).max(0.0);
        let tab_bar = Rect {
            x: inner_x,
            y: y + pad,
            width: inner_w,
            height: design::TABS_H * u,
        };
        let inset = design::TAB_INSET * u;
        let half = (tab_bar.width - 2.0 * inset) / 2.0;
        let tab = |i: f32| Rect {
            x: tab_bar.x + inset + half * i,
            y: tab_bar.y + inset,
            width: half,
            height: tab_bar.height - 2.0 * inset,
        };
        let tabs = [tab(0.0), tab(1.0)];
        let nothing = Rect::default();
        let mut geom = PanelGeom {
            plate: Rect {
                x,
                y,
                width,
                height: 0.0,
            },
            tab_bar,
            tabs,
            now_head: nothing,
            now_row: nothing,
            up_head: nothing,
            shuffle: nothing,
            clear: nothing,
            list: nothing,
            row_h: 0.0,
            visible: 0,
            add: nothing,
            save: nothing,
            source_label: nothing,
            source: nothing,
            options: nothing,
            options_visible: 0,
            scale,
            removal_gap: None,
            tab: shape.tab,
            add_slot: shape.add_slot,
            detail: shape.detail.map(|(index, _)| index),
            back: nothing,
            head_text: nothing,
            head_rename: nothing,
            head_play: nothing,
            foot_delete: nothing,
            foot_add: nothing,
        };
        let mut cy = tab_bar.y + tab_bar.height + gap;
        if shape.detail.is_some() {
            // The card: its header takes the tab bar's place.
            cy = y + pad;
            let head_h = design::DETAIL_HEAD_H * u;
            let mid = cy + head_h / 2.0;
            let side = |size: f32| size * u;
            geom.back = Rect {
                x: inner_x,
                y: mid - side(design::BACK) / 2.0,
                width: side(design::BACK),
                height: side(design::BACK),
            };
            geom.head_play = Rect {
                x: inner_x + inner_w - side(design::PLAY),
                y: mid - side(design::PLAY) / 2.0,
                width: side(design::PLAY),
                height: side(design::PLAY),
            };
            geom.head_rename = Rect {
                x: geom.head_play.x - 4.0 * u - side(design::ICON_BTN),
                y: mid - side(design::ICON_BTN) / 2.0,
                width: side(design::ICON_BTN),
                height: side(design::ICON_BTN),
            };
            let text_x = geom.back.x + geom.back.width + 8.0 * u;
            geom.head_text = Rect {
                x: text_x,
                y: cy,
                width: (geom.head_rename.x - 6.0 * u - text_x).max(0.0),
                height: head_h,
            };
            cy += head_h + gap;
            let row_h = design::ROW_H * u;
            let foot = design::FOOT_H * u + pad + gap;
            geom.row_h = row_h;
            let (visible, height) = list_size(
                shape.rows(),
                shape.extra,
                design::QUEUE_ROWS,
                cy,
                foot,
                row_h,
                window_h,
                u,
            );
            geom.visible = visible;
            geom.list = Rect {
                x: row_x,
                y: cy,
                width: row_w,
                height,
            };
            cy += geom.list.height + gap;
            let button = Rect {
                x: inner_x,
                y: cy,
                width: if shape.add_slot {
                    (inner_w - gap) / 2.0
                } else {
                    inner_w
                },
                height: design::FOOT_H * u,
            };
            geom.foot_delete = button;
            if shape.add_slot {
                geom.foot_add = Rect {
                    x: button.x + button.width + gap,
                    ..button
                };
            }
            cy += button.height + pad;
            geom.plate.height = cy - y;
            return geom;
        }
        match shape.tab {
            PanelTab::Queue => {
                let head = design::HEAD_H * u;
                geom.now_head = Rect {
                    x: inner_x,
                    y: cy,
                    width: inner_w,
                    height: head,
                };
                cy += head;
                let row_h = design::ROW_H * u;
                geom.now_row = Rect {
                    x: row_x,
                    y: cy,
                    width: row_w,
                    height: row_h,
                };
                cy += row_h + gap;
                geom.up_head = Rect {
                    x: inner_x,
                    y: cy,
                    width: inner_w,
                    height: head,
                };
                let clear_w = design::CLEAR_W * u;
                let shuffle_w = design::SHUFFLE_W * u;
                geom.clear = Rect {
                    x: inner_x + inner_w - clear_w,
                    width: clear_w,
                    ..geom.up_head
                };
                geom.shuffle = Rect {
                    x: geom.clear.x - shuffle_w,
                    width: shuffle_w,
                    ..geom.up_head
                };
                cy += head;
                let foot = design::FOOT_H * u + pad + gap;
                geom.row_h = row_h;
                let (visible, height) = list_size(
                    shape.queue,
                    shape.extra,
                    design::QUEUE_ROWS,
                    cy,
                    foot,
                    row_h,
                    window_h,
                    u,
                );
                geom.visible = visible;
                geom.list = Rect {
                    x: row_x,
                    y: cy,
                    width: row_w,
                    height,
                };
                cy += geom.list.height + gap;
                let button = Rect {
                    x: inner_x,
                    y: cy,
                    width: (inner_w - gap) / 2.0,
                    height: design::FOOT_H * u,
                };
                geom.add = button;
                geom.save = Rect {
                    x: button.x + button.width + gap,
                    ..button
                };
                cy += button.height + pad;
            }
            PanelTab::Playlists => {
                let row_h = design::PL_ROW_H * u;
                let foot = design::SOURCE_H * u + pad + gap;
                geom.row_h = row_h;
                let (visible, height) = list_size(
                    shape.rows(),
                    shape.extra,
                    design::PLAYLIST_ROWS,
                    cy,
                    foot,
                    row_h,
                    window_h,
                    u,
                );
                geom.visible = visible;
                geom.list = Rect {
                    x: row_x,
                    y: cy,
                    width: row_w,
                    height,
                };
                cy += geom.list.height + gap;
                let h = design::SOURCE_H * u;
                let button_w = inner_w * 0.5;
                geom.source_label = Rect {
                    x: inner_x,
                    y: cy,
                    width: inner_w - button_w - gap,
                    height: h,
                };
                geom.source = Rect {
                    x: inner_x + inner_w - button_w,
                    y: cy,
                    width: button_w,
                    height: h,
                };
                cy += h + pad;
                if shape.source_open {
                    // The list opens downward inside the window: the window grows under
                    // it, so that the list never crosses the frame (ADR-0233).
                    let count = shape.playlists + 1;
                    let option_h = design::OPTION_H * u;
                    let margin = 4.0 * u;
                    let below_y = geom.source.y + geom.source.height + margin;
                    let room = (window_h - pad - below_y - 8.0 * u).max(0.0);
                    let want = count.min(design::OPTIONS_SHOWN);
                    let fits = ((room / option_h).floor() as usize).max(1);
                    let shown = want.min(fits);
                    let height = shown as f32 * option_h + 8.0 * u;
                    geom.options_visible = shown;
                    geom.options = Rect {
                        x: geom.source.x,
                        y: below_y,
                        width: geom.source.width,
                        height,
                    };
                    cy = cy.max(geom.options.y + geom.options.height + pad);
                }
            }
        }
        geom.plate.height = cy - y;
        geom
    }

    /// The rows' sizes of the active list for `model`.
    pub fn sizes<'a>(&self, model: &'a PlayerSnapshot) -> RowSizes<'a> {
        let u = self.scale;
        let probe = Rect {
            x: 0.0,
            y: 0.0,
            width: self.list.width,
            height: self.row_h,
        };
        let queue = self.queue_row(probe);
        let detail = self.detail_row(probe);
        let left = queue.thumb.x + queue.thumb.width + 8.0 * u;
        RowSizes {
            model,
            tab: self.tab,
            detail: self.detail,
            scale: u,
            row_h: self.row_h,
            removal_gap: self.removal_gap,
            queue_w: (queue.add.x - 4.0 * u - left).max(0.0),
            detail_w: (detail.close.x - 4.0 * u - left).max(0.0),
            length_w: design::LEN_W * u,
            playlist_w: self.playlist_row(probe, self.add_slot).text.width,
        }
    }

    /// The rectangle of row `row` at `scroll`, the rows having the heights of `sizes`.
    pub fn row_in(&self, sizes: &RowSizes, row: usize, scroll: f32) -> Rect {
        Rect {
            y: self.list.y + sizes.top(row) - sizes.offset(scroll),
            height: sizes.height(row),
            ..self.list
        }
    }

    /// The row under the point at `scroll`, if it is in the list's window.
    pub fn row_at_in(&self, sizes: &RowSizes, x: f32, y: f32, scroll: f32) -> Option<usize> {
        if !self.list.contains(x, y) {
            return None;
        }
        sizes.row_at(y - self.list.y + sizes.offset(scroll))
    }

    /// The row a dragged row `from`, held by `grab` below its top with the pointer at `y`,
    /// would take its place of.
    pub fn drop_slot_in(
        &self,
        sizes: &RowSizes,
        y: f32,
        grab: f32,
        scroll: f32,
        from: usize,
    ) -> usize {
        let rows = sizes.rows();
        if rows == 0 {
            return 0;
        }
        let centre = y - grab + sizes.height(from) / 2.0;
        let offset = centre - self.list.y + sizes.offset(scroll);
        sizes.row_at_clamped(offset)
    }

    /// The most the list scrolls (the scroll that puts the last row at the window's end).
    pub fn max_scroll_in(&self, sizes: &RowSizes) -> f32 {
        sizes.scroll_of((sizes.total() - self.list.height).max(0.0))
    }

    /// The most the list scrolls, in rows.
    pub fn max_scroll(&self, rows: usize) -> f32 {
        rows.saturating_sub(self.visible) as f32
    }

    /// The rectangle of row `row` of the list at `scroll` rows.
    pub fn row(&self, row: usize, scroll: f32) -> Rect {
        Rect {
            y: self.list.y + (row as f32 - scroll) * self.row_h,
            height: self.row_h,
            ..self.list
        }
    }

    /// The row under `y` in the list at `scroll` rows, if the point is in the window.
    pub fn row_at(&self, x: f32, y: f32, scroll: f32, rows: usize) -> Option<usize> {
        if !self.list.contains(x, y) || self.row_h <= 0.0 {
            return None;
        }
        let at = ((y - self.list.y) / self.row_h + scroll).floor();
        (at >= 0.0 && (at as usize) < rows).then_some(at as usize)
    }

    /// The row a dragged row, held by `grab` below its top with the pointer at `y`, would
    /// take its place of.
    pub fn drop_slot(&self, y: f32, grab: f32, scroll: f32, rows: usize) -> usize {
        if self.row_h <= 0.0 || rows == 0 {
            return 0;
        }
        let centre = y - grab + self.row_h / 2.0;
        let at = ((centre - self.list.y) / self.row_h + scroll).floor();
        (at.max(0.0) as usize).min(rows - 1)
    }

    /// The parts of a queue row.
    pub fn queue_row(&self, row: Rect) -> QueueRowParts {
        let u = self.scale;
        let handle = Rect {
            x: row.x + 2.0 * u,
            y: row.y,
            width: design::HANDLE_W * u,
            height: row.height,
        };
        let side = design::THUMB * u;
        let thumb = Rect {
            x: handle.x + handle.width,
            y: row.y + (row.height - side) / 2.0,
            width: side,
            height: side,
        };
        let close_side = design::CLOSE * u;
        let close = Rect {
            x: row.x + row.width - close_side - 4.0 * u,
            y: row.y + (row.height - close_side) / 2.0,
            width: close_side,
            height: close_side,
        };
        let add_side = design::ADD * u;
        let add = Rect {
            x: close.x - add_side - 2.0 * u,
            y: row.y + (row.height - add_side) / 2.0,
            width: add_side,
            height: add_side,
        };
        let length = Rect {
            x: add.x - design::LEN_W * u,
            y: row.y,
            width: design::LEN_W * u,
            height: row.height,
        };
        QueueRowParts {
            handle,
            thumb,
            close,
            add,
            length,
        }
    }

    /// The playing row has a "+" in the cross's place and no remove button.
    pub fn playing_row(&self, add: bool) -> QueueRowParts {
        let u = self.scale;
        let row = self.now_row;
        let parts = self.queue_row(row);
        QueueRowParts {
            close: Rect {
                x: row.x + row.width - 4.0 * u,
                width: 0.0,
                ..parts.close
            },
            add: if add {
                parts.close
            } else {
                Rect {
                    width: 0.0,
                    ..parts.close
                }
            },
            length: Rect {
                x: if add {
                    parts.close.x - design::LEN_W * u - 2.0 * u
                } else {
                    row.x + row.width - design::LEN_W * u - 8.0 * u
                },
                ..parts.length
            },
            ..parts
        }
    }

    /// The parts of a track row of a playlist's card: a queue row without the "+" and the
    /// length (ADR-0234).
    pub fn detail_row(&self, row: Rect) -> QueueRowParts {
        let parts = self.queue_row(row);
        QueueRowParts {
            add: Rect {
                x: parts.close.x,
                width: 0.0,
                ..parts.add
            },
            length: Rect {
                x: parts.close.x,
                width: 0.0,
                ..parts.length
            },
            ..parts
        }
    }

    /// The "add to playlist" menu for a button at `anchor`, of `count` entries: under the
    /// button, its right edge on the button's, kept inside `window`; above the button when
    /// there is no room below, and as short as the room needs.
    pub fn add_menu(&self, anchor: &Rect, count: usize, window: [f32; 2]) -> AddMenuGeom {
        let u = self.scale;
        let width = (design::MENU_W * u).min(window[0]);
        let item_h = design::OPTION_H * u;
        let pad = 4.0 * u;
        let margin = 6.0 * u;
        let want = count.clamp(1, design::MENU_ROWS);
        let below = anchor.y + anchor.height + 4.0 * u;
        let room_below = window[1] - margin - below - 2.0 * pad;
        let room_above = anchor.y - 4.0 * u - margin - 2.0 * pad;
        let fit = |room: f32| ((room / item_h).floor().max(0.0) as usize).min(want);
        let (visible, above) = if fit(room_below) >= want || fit(room_below) >= fit(room_above) {
            (fit(room_below), false)
        } else {
            (fit(room_above), true)
        };
        let visible = visible.max(1);
        let height = visible as f32 * item_h + 2.0 * pad;
        let y = if above {
            anchor.y - 4.0 * u - height
        } else {
            below
        };
        let x = (anchor.x + anchor.width - width)
            .clamp(margin.min(window[0]), (window[0] - width - margin).max(0.0));
        AddMenuGeom {
            rect: Rect {
                x,
                y: y.clamp(0.0, (window[1] - height).max(0.0)),
                width,
                height,
            },
            visible,
            scale: u,
        }
    }

    /// The parts of a playlist row.
    pub fn playlist_row(&self, row: Rect, add_slot: bool) -> PlaylistRowParts {
        let u = self.scale;
        let side = design::COLLAGE * u;
        let collage = Rect {
            x: row.x + 6.0 * u,
            y: row.y + (row.height - side) / 2.0,
            width: side,
            height: side,
        };
        let play_side = design::PLAY * u;
        let play = Rect {
            x: row.x + row.width - play_side - 6.0 * u,
            y: row.y + (row.height - play_side) / 2.0,
            width: play_side,
            height: play_side,
        };
        let icon = design::ICON_BTN * u;
        let icon_at = |right: f32| Rect {
            x: right - icon,
            y: row.y + (row.height - icon) / 2.0,
            width: icon,
            height: icon,
        };
        let delete = icon_at(play.x - 3.0 * u);
        let rename = icon_at(delete.x - 1.0 * u);
        let add = if add_slot {
            icon_at(rename.x - 1.0 * u)
        } else {
            Rect::default()
        };
        let left = if add_slot { add.x } else { rename.x };
        PlaylistRowParts {
            collage,
            play,
            delete,
            rename,
            add,
            text: Rect {
                x: collage.x + collage.width + 10.0 * u,
                y: row.y,
                width: (left - 6.0 * u - (collage.x + collage.width + 10.0 * u)).max(0.0),
                height: row.height,
            },
        }
    }

    /// Option `index` of the open source list when it shows from `first`.
    pub fn option(&self, index: usize, first: usize) -> Rect {
        let u = self.scale;
        Rect {
            x: self.options.x + 4.0 * u,
            y: self.options.y + 4.0 * u + index.saturating_sub(first) as f32 * design::OPTION_H * u,
            width: self.options.width - 8.0 * u,
            height: design::OPTION_H * u,
        }
    }

    /// The option under the point, from `first`, of `count`.
    pub fn option_at(&self, x: f32, y: f32, first: usize, count: usize) -> Option<usize> {
        if !self.options.contains(x, y) {
            return None;
        }
        let u = self.scale;
        let at = ((y - self.options.y - 4.0 * u) / (design::OPTION_H * u)).floor();
        if at < 0.0 {
            return None;
        }
        let index = first + at as usize;
        ((at as usize) < self.options_visible && index < count).then_some(index)
    }
}

/// How tall the rows of the active list are, for the model's texts (ADR-0233): a row is
/// one line of each text high, and a title, an artist or a name that does not fit in the
/// row's width takes more lines, up to [`design::MAX_LINES`]. A pure function of the
/// measured one-line widths, the scale and the row's width, so the update side (hits,
/// drags, scroll) and the draw side agree without shaping.
///
/// The list's scroll is a row number and a share of that row: scroll 2.5 is half way down
/// the third row, whatever its height.
#[derive(Clone, Copy, Debug)]
pub struct RowSizes<'a> {
    model: &'a PlayerSnapshot,
    tab: PanelTab,
    /// The playlist whose card is open: the rows are its tracks.
    detail: Option<u16>,
    scale: f32,
    row_h: f32,
    removal_gap: Option<(usize, f32)>,
    /// The width of a queue row's texts without a length, and what a length takes.
    queue_w: f32,
    /// The width of a card's track row's texts.
    detail_w: f32,
    length_w: f32,
    playlist_w: f32,
}

/// Which list of tracks a row belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Queue,
    Playlists,
    /// The open playlist's tracks.
    Detail,
}

/// How many lines a text of `natural` one-line width (at the design size) takes in `avail`
/// pixels at `scale`.
pub fn lines_for(natural: f32, scale: f32, avail: f32) -> u8 {
    if natural <= 0.0 || avail <= 0.0 {
        return 1;
    }
    // A little slack: the words break before the line is full.
    let lines = (natural * scale / (avail * 0.94)).ceil();
    (lines.max(1.0) as u8).min(design::MAX_LINES)
}

impl RowSizes<'_> {
    /// The rows of the list: the queue's, or the playlists and the "New playlist" row.
    pub fn rows(&self) -> usize {
        if let Some(index) = self.detail {
            return self.model.open_tracks(index).len();
        }
        match self.tab {
            PanelTab::Queue => self.model.queue.len(),
            PanelTab::Playlists => self.model.playlists.len() + 1,
        }
    }

    /// The list the rows are of.
    pub fn kind(&self) -> ListKind {
        if self.detail.is_some() {
            ListKind::Detail
        } else if self.tab == PanelTab::Queue {
            ListKind::Queue
        } else {
            ListKind::Playlists
        }
    }

    /// The width a queue row's texts have, given its length.
    pub fn queue_text_width(&self, length_ms: u32) -> f32 {
        if length_ms > 0 {
            (self.queue_w - self.length_w).max(0.0)
        } else {
            self.queue_w
        }
    }

    /// The width the texts of a track row of `kind` have.
    pub fn track_text_width(&self, kind: ListKind, length_ms: u32) -> f32 {
        if kind == ListKind::Detail {
            self.detail_w
        } else {
            self.queue_text_width(length_ms)
        }
    }

    /// The width a playlist row's name has.
    pub fn playlist_text_width(&self) -> f32 {
        self.playlist_w
    }

    /// The lines of each text of row `i`: the title and the artist of a queue row, the
    /// name of a playlist row (and 1).
    pub fn lines(&self, i: usize) -> [u8; 2] {
        let u = self.scale;
        if let Some(index) = self.detail {
            return self.model.open_tracks(index).get(i).map_or([1, 1], |row| {
                [
                    lines_for(row.widths[0], u, self.detail_w),
                    lines_for(row.widths[1], u, self.detail_w),
                ]
            });
        }
        match self.tab {
            PanelTab::Queue => self.model.queue.get(i).map_or([1, 1], |row| {
                let avail = self.queue_text_width(row.length_ms);
                [
                    lines_for(row.widths[0], u, avail),
                    lines_for(row.widths[1], u, avail),
                ]
            }),
            PanelTab::Playlists => self.model.playlists.get(i).map_or([1, 1], |row| {
                [lines_for(row.name_width, u, self.playlist_w), 1]
            }),
        }
    }

    /// The height of a queue row of `row`'s texts (a row of the model, or one that left it).
    pub fn queue_row_height(&self, row: &super::snapshot::QueueRow) -> f32 {
        self.track_row_height(row, ListKind::Queue)
    }

    /// The height of a track row of `kind` (a queue row, or a row of a playlist's card).
    pub fn track_row_height(&self, row: &super::snapshot::QueueRow, kind: ListKind) -> f32 {
        let avail = if kind == ListKind::Detail {
            self.detail_w
        } else {
            self.queue_text_width(row.length_ms)
        };
        self.height_of([
            lines_for(row.widths[0], self.scale, avail),
            lines_for(row.widths[1], self.scale, avail),
        ])
    }

    /// The height of a playlist row of `row`'s name (one in the model, or one that left it).
    pub fn playlist_row_height(&self, row: &super::snapshot::PlaylistRow) -> f32 {
        self.height_of([lines_for(row.name_width, self.scale, self.playlist_w), 1])
    }

    /// The height of row `i`.
    pub fn height(&self, i: usize) -> f32 {
        self.height_of(self.lines(i))
    }

    fn height_of(&self, [first, second]: [u8; 2]) -> f32 {
        let u = self.scale;
        let text = (f32::from(first) * typography::LG + f32::from(second) * typography::MD)
            * design::LINE
            * u;
        self.row_h.max(text + 2.0 * design::ROW_PAD_Y * u)
    }

    /// The offset of the top of row `i` from the top of the list.
    pub fn top(&self, i: usize) -> f32 {
        let gap = self
            .removal_gap
            .filter(|(row, _)| i >= *row)
            .map_or(0.0, |(_, height)| height);
        (0..i.min(self.rows()))
            .map(|row| self.height(row))
            .sum::<f32>()
            + gap
    }

    /// The top of the departing row, before its shrinking gap.
    pub(super) fn gap_top(&self, row: usize) -> f32 {
        (0..row.min(self.rows())).map(|i| self.height(i)).sum()
    }

    /// The height of all the rows.
    pub fn total(&self) -> f32 {
        self.top(self.rows())
    }

    /// How much taller the rows are than `rows` rows of the base height.
    pub fn extra(&self) -> f32 {
        (self.total() - self.rows() as f32 * self.row_h).max(0.0)
    }

    /// The offset of the list's top edge at `scroll`. If the first visible row
    /// leaves, its gap remains in view and scrolls with the row after it.
    pub fn offset(&self, scroll: f32) -> f32 {
        let scroll = scroll.max(0.0);
        let row = scroll.floor() as usize;
        if row >= self.rows() {
            return if row == 0 { 0.0 } else { self.total() };
        }
        let gap = self
            .removal_gap
            .filter(|(index, _)| *index == row)
            .map_or(0.0, |(_, height)| height);
        self.top(row) - gap + scroll.fract() * (self.height(row) + gap)
    }

    /// The scroll whose offset is `offset`.
    pub fn scroll_of(&self, offset: f32) -> f32 {
        let mut top = 0.0;
        for row in 0..self.rows() {
            let gap = self
                .removal_gap
                .filter(|(index, _)| *index == row)
                .map_or(0.0, |(_, height)| height);
            let height = self.height(row) + gap;
            if offset < top + height {
                return row as f32 + ((offset - top) / height).max(0.0);
            }
            top += height;
        }
        self.rows() as f32
    }

    /// The row at `offset` from the list's top, if there is one.
    pub fn row_at(&self, offset: f32) -> Option<usize> {
        if offset < 0.0 {
            return None;
        }
        let mut top = 0.0;
        for row in 0..self.rows() {
            if let Some((index, gap)) = self.removal_gap
                && index == row
            {
                top += gap;
                if offset < top {
                    return None;
                }
            }
            top += self.height(row);
            if offset < top {
                return Some(row);
            }
        }
        None
    }

    /// The row at `offset`, the first or the last when it is outside the rows.
    pub fn row_at_clamped(&self, offset: f32) -> usize {
        self.row_at(offset).unwrap_or_else(|| {
            (self.scroll_of(offset).floor().max(0.0) as usize).min(self.rows().saturating_sub(1))
        })
    }
}

/// How tall the list window is and how many base rows it spans: the rows' height up to
/// `cap` rows, at least one, and no more than the window has room for below `top` once
/// `foot` is kept. `extra` is what wrapped rows add to the height.
#[allow(clippy::too_many_arguments)]
fn list_size(
    rows: usize,
    extra: f32,
    cap: usize,
    top: f32,
    foot: f32,
    row_h: f32,
    window_h: f32,
    scale: f32,
) -> (usize, f32) {
    let room = ((window_h - top - foot - 8.0 * scale) / row_h).floor();
    let room = if room.is_finite() {
        room.max(2.0) as usize
    } else {
        cap
    };
    let most = cap.min(room) as f32 * row_h;
    let height = (rows.max(1) as f32 * row_h + extra.max(0.0)).clamp(row_h, most.max(row_h));
    (((height / row_h) - 1e-3).ceil().max(1.0) as usize, height)
}

/// The parts of a queue row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QueueRowParts {
    pub handle: Rect,
    pub thumb: Rect,
    pub close: Rect,
    /// The "+" that adds the track to a playlist; empty in a playlist's card.
    pub add: Rect,
    pub length: Rect,
}

/// The "add to playlist" menu (ADR-0234).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AddMenuGeom {
    pub rect: Rect,
    /// How many entries show at once.
    pub visible: usize,
    scale: f32,
}

impl AddMenuGeom {
    /// Entry `index` when the menu shows from `first`.
    pub fn item(&self, index: usize, first: usize) -> Rect {
        let u = self.scale;
        Rect {
            x: self.rect.x + 4.0 * u,
            y: self.rect.y + 4.0 * u + index.saturating_sub(first) as f32 * design::OPTION_H * u,
            width: self.rect.width - 8.0 * u,
            height: design::OPTION_H * u,
        }
    }

    /// The entry under the point, from `first`, of `count`.
    pub fn item_at(&self, x: f32, y: f32, first: usize, count: usize) -> Option<usize> {
        if !self.rect.contains(x, y) {
            return None;
        }
        let u = self.scale;
        let at = ((y - self.rect.y - 4.0 * u) / (design::OPTION_H * u)).floor();
        if at < 0.0 {
            return None;
        }
        let index = first + at as usize;
        ((at as usize) < self.visible && index < count).then_some(index)
    }
}

/// The parts of a playlist row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaylistRowParts {
    pub collage: Rect,
    pub play: Rect,
    pub delete: Rect,
    pub rename: Rect,
    /// Empty without the "+" slot.
    pub add: Rect,
    pub text: Rect,
}

impl ToolbarLayout {
    /// The panel's parts for `shape`: the lower part of the player's window, under the
    /// card or the pill's popup and as wide (ADR-0233).
    pub fn panel_geom(&self, shape: &PanelShape) -> PanelGeom {
        let rects = self.player_rects(0.0);
        let u = self.scale;
        let y = rects.popup.y + rects.popup.height - self.theme.player_pad * u * 0.4;
        PanelGeom::new(
            rects.popup.x,
            y,
            rects.popup.width,
            shape,
            u,
            self.window[1],
        )
    }
}

impl ToolbarLayout {
    /// The "+" in the player's header, for the map selected on the song select (ADR-0234):
    /// in the corner of the card's cover, or of the pill's popup.
    pub fn header_add(&self) -> Rect {
        let popup = self.player_rects(0.0).popup;
        let u = self.scale;
        let side = design::ICON_BTN * u * 1.1;
        Rect {
            x: popup.x + popup.width - side - design::PAD * u,
            y: popup.y + design::PAD * u,
            width: side,
            height: side,
        }
    }

    /// [`ToolbarLayout::panel_geom`] for the rows of `model`: the list's window is as tall
    /// as its rows are, which wrap to more lines when their texts are long (ADR-0233).
    pub fn panel_geom_for(&self, shape: &PanelShape, model: &PlayerSnapshot) -> PanelGeom {
        self.panel_geom_for_gap(shape, model, None)
    }

    /// Geometry of a list while the space of the removed row closes. Both input and draw
    /// use this geometry, so the gap cannot be hit as if it were the next track.
    pub(super) fn panel_geom_for_gap(
        &self,
        shape: &PanelShape,
        model: &PlayerSnapshot,
        gap: Option<(usize, f32)>,
    ) -> PanelGeom {
        let base = self.panel_geom(&PanelShape {
            extra: 0.0,
            ..*shape
        });
        let sizes = base.sizes(model);
        let total = sizes.total() + gap.map_or(0.0, |(_, height)| height);
        let extra = (total - shape.rows().max(1) as f32 * base.row_h).max(0.0);
        let mut geom = if extra > 0.0 {
            self.panel_geom(&PanelShape { extra, ..*shape })
        } else {
            base
        };
        geom.removal_gap = gap;
        geom
    }
}

/// The first row in view at `scroll` rows.
pub fn first_row(scroll: f32) -> usize {
    scroll.max(0.0).floor() as usize
}
