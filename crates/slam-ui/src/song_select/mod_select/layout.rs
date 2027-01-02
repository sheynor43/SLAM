//! Where the mod select panel's parts are: [`ModSelectLayout`], shared by hit testing and
//! drawing.

use super::*;

/// The narrowest a column of two tiles is drawn, as a part of its widest.
const WIDE_LEAST: f32 = 0.85;

/// The most tiles a column's row holds side by side.
const MAX_CELLS: usize = 2;

/// Where the panel's parts are: a function of the window size, the theme, which columns have
/// mods ([`ModSelectLayout::place`]) and the texts' measures ([`ModSelectLayout::fit`]),
/// shared by hit testing (update) and drawing. Tiles depend on the [`Flow`] too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModSelectLayout {
    pub scale: f32,
    /// The panel's area: from its top to the window's bottom.
    pub panel: Rect,
    /// The title, the search box and the room right of them for the effect chips.
    pub title: Rect,
    pub search: Rect,
    pub effect: Rect,
    /// The bottom row's buttons and the key hints at its right.
    pub deselect: Rect,
    pub random: Rect,
    /// The arrow to the other page (ADR-0300), right of "random mods"; zero-wide while the
    /// second page has no mods.
    pub page_button: Rect,
    pub hint: Rect,
    /// The presets column's plate, header to the bottom of the room the columns have.
    pub presets: Rect,
    /// The mod columns' left edges, widths and tiles side by side, which show; and the
    /// width of a column of one tile on the first page.
    column_x: [f32; MAX_COLUMNS],
    widths: [f32; MAX_COLUMNS],
    cells: [usize; MAX_COLUMNS],
    pub column_width: f32,
    shown: [bool; MAX_COLUMNS],
    counts: [usize; MAX_COLUMNS],
    /// Top of the columns and the lowest their plates reach.
    columns_top: f32,
    columns_bottom: f32,
    /// Which page the columns show, 0 to 1 in between (ADR-0300): [`ModSelectLayout::arranged`]
    /// takes it from the flow.
    page: f32,
    width: f32,
    margin: f32,
    pub measure: TileMeasure,
    pub mock: ModMock,
}

/// Where the window of a mod's settings stands beside its tile (ADR-0323).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SettingsPlace {
    pub area: Rect,
    /// It is left of the tile: no room right of it.
    pub on_left: bool,
    /// Where its arrow points at the tile, from the window's top.
    pub arrow: f32,
}

impl ModSelectLayout {
    /// The layout with every column shown; [`ModSelectLayout::place`] hides the empty ones.
    pub fn new(width: f32, height: f32, theme: &Theme) -> ModSelectLayout {
        let m = theme.mod_mock;
        // As large as the window is wide enough for: the columns stand side by side.
        let full = theme.scale(height);
        let fit = (width / (ModMock::FULL_WIDTH * full)).clamp(ModMock::LEAST_FIT, 1.0);
        // The names keep whole at a large menu scale (ADR-0275).
        let usual = height / theme.reference_height;
        let most = (width / ModMock::FULL_WIDTH).max(usual * ModMock::LEAST_FIT);
        let scale = (full * fit).min(most);
        let margin = m.margin * scale;
        // Under the toolbar (ADR-0168), with the song's header seen above.
        let top = (m.top * scale).max((theme.toolbar_extent() + m.title_top) * full);
        let panel = Rect {
            x: 0.0,
            y: top,
            width,
            height: (height - top).max(0.0),
        };
        let bar_height = m.bar_height * scale;
        let bar_y = height - m.bottom * scale - bar_height;
        let columns_top = top + m.columns_top * scale;
        let mut layout = ModSelectLayout {
            scale,
            panel,
            title: Rect {
                x: margin,
                y: top + m.title_top * scale,
                width: 0.0,
                height: m.title_height * scale,
            },
            search: Rect::default(),
            effect: Rect::default(),
            deselect: Rect {
                x: margin,
                y: bar_y,
                width: 0.0,
                height: bar_height,
            },
            random: Rect {
                y: bar_y,
                height: bar_height,
                ..Rect::default()
            },
            page_button: Rect {
                y: bar_y,
                height: bar_height,
                ..Rect::default()
            },
            hint: Rect {
                x: margin,
                y: bar_y,
                width: width - 2.0 * margin,
                height: bar_height,
            },
            presets: Rect::default(),
            column_x: [0.0; MAX_COLUMNS],
            widths: [0.0; MAX_COLUMNS],
            cells: [1; MAX_COLUMNS],
            column_width: 0.0,
            shown: [true; MAX_COLUMNS],
            counts: [1; MAX_COLUMNS],
            columns_top,
            // The columns stop above the bottom row, as far from it as the row from the
            // window's edge.
            columns_bottom: (bar_y - m.bottom * scale).max(columns_top),
            page: 0.0,
            width,
            margin,
            measure: TileMeasure::default(),
            mock: m,
        };
        layout.fit(&TileMeasure::default());
        layout.place([1; MAX_COLUMNS]);
        layout
    }

    /// Takes the measures of the texts: the search box follows the title, the buttons are as
    /// wide as their texts.
    pub fn fit(&mut self, measure: &TileMeasure) {
        let s = self.scale;
        let m = self.mock;
        self.measure = *measure;
        self.title.width = measure.title;
        let search_height = m.search_height * s;
        self.search = Rect {
            x: 0.0,
            y: self.title.y + (self.title.height - search_height) / 2.0,
            width: m.search_width * s,
            height: search_height,
        };
        let button = |text: f32| text + 2.0 * m.bar_pad * s;
        self.deselect.width = button(measure.buttons[0]);
        self.random = Rect {
            width: button(measure.buttons[1]),
            ..self.deselect
        };
        self.align();
    }

    /// Shows the columns with tiles (`counts` per column) right of the presets, each page from
    /// the same left edge, the whole centred by the widest page (ADR-0300), so that the
    /// presets stand still between the pages. A column of many mods is two tiles wide while the window has
    /// the room for it (a little narrower than at its widest at least); else every column of
    /// the page is one tile wide and as wide as the window lets it. Does not allocate.
    pub fn place(&mut self, counts: [usize; MAX_COLUMNS]) {
        let s = self.scale;
        let m = self.mock;
        self.counts = counts.map(|c| c.min(MAX_COLUMN_MODS));
        let gap = m.column_gap * s;
        let preset_width = m.preset_width * s;
        let mut totals = [0.0_f32; PAGES];
        for (page, total) in totals.iter_mut().enumerate() {
            *total = self.place_page(page, preset_width, gap);
        }
        let widest = totals.iter().copied().fold(0.0_f32, f32::max);
        let total = preset_width + widest;
        let left = ((self.width - total) / 2.0).max(self.margin.min(self.width - total));
        self.presets = Rect {
            x: left,
            y: self.columns_top,
            width: preset_width,
            height: self.columns_bottom - self.columns_top,
        };
        // Each page starts right of the presets, so that the second reads as more of the
        // same columns, not a group of its own.
        for page in 0..PAGES {
            let mut x = left + preset_width + gap;
            for column in page * PAGE_COLUMNS..(page + 1) * PAGE_COLUMNS {
                if !self.shown[column] {
                    self.column_x[column] = 0.0;
                    continue;
                }
                self.column_x[column] = x;
                x += self.widths[column] + gap;
            }
        }
        // The arrow is as tall as the row and square.
        self.page_button.width = if counts[PAGE_COLUMNS..].iter().any(|&n| n > 0) {
            self.page_button.height
        } else {
            0.0
        };
        self.align();
    }

    /// Sizes the columns of `page`: which show, their tiles side by side and their widths.
    /// Returns how wide the page's columns are with a gap after each.
    fn place_page(&mut self, page: usize, preset_width: f32, gap: f32) -> f32 {
        let s = self.scale;
        let m = self.mock;
        let columns = page * PAGE_COLUMNS..(page + 1) * PAGE_COLUMNS;
        let counts = &self.counts[columns.clone()];
        let shown = counts.iter().filter(|&&n| n > 0).count();
        let room = (self.width - 2.0 * self.margin - preset_width - gap * shown as f32).max(0.0);
        let wide = |count: usize| count > ModMock::WIDE_ABOVE;
        let wanted: f32 = counts
            .iter()
            .filter(|&&n| n > 0)
            .map(|&n| if wide(n) { m.column_wide } else { m.column_max } * s)
            .sum();
        let squeeze = if wanted > 0.0 { room / wanted } else { 1.0 };
        let two = squeeze >= WIDE_LEAST;
        let column_width = if two {
            m.column_max * s * squeeze.min(1.0)
        } else if shown == 0 {
            m.column_max * s
        } else {
            (room / shown as f32).min(m.column_max * s)
        };
        if page == 0 {
            self.column_width = column_width;
        }
        let mut total = 0.0;
        for column in columns {
            let count = self.counts[column];
            self.shown[column] = count > 0;
            self.cells[column] = if two && wide(count) { 2 } else { 1 };
            self.widths[column] = if self.cells[column] == 2 {
                m.column_wide * s * squeeze.min(1.0)
            } else {
                column_width
            };
            if self.shown[column] {
                total += self.widths[column] + gap;
            }
        }
        total
    }

    /// Puts the title row and the bottom row over and under the columns' edges.
    fn align(&mut self) {
        let s = self.scale;
        let m = self.mock;
        let left = self.presets.x.max(self.margin.min(self.presets.x));
        let right = (0..MAX_COLUMNS)
            .filter(|&c| self.shown[c])
            .map(|c| self.column_x[c] + self.widths[c])
            .fold(0.0_f32, f32::max)
            .max(self.width - left);
        let left = if self.presets.width > 0.0 {
            left
        } else {
            self.margin
        };
        self.title.x = left;
        self.search.x = left + self.title.width + m.title_gap * s;
        let effect_x = self.search.x + self.search.width + m.title_gap * s;
        self.effect = Rect {
            x: effect_x,
            y: self.title.y,
            width: (right - effect_x).max(0.0),
            height: self.title.height,
        };
        self.deselect.x = left;
        self.random.x = left + self.deselect.width + m.bar_gap * s;
        self.page_button.x = self.random.x + self.random.width + m.bar_gap * s;
        self.hint.x = left;
        self.hint.width = (right - left).max(0.0);
    }

    /// How far below its highest place the panel's top stands: it is as high as its
    /// content, all the mods (searched or not) and the presets.
    pub fn lift(&self, flow: &Flow) -> f32 {
        let all = Flow {
            visible: [u32::MAX; MAX_COLUMNS],
            ..*flow
        };
        // The first page sets it, so that the panel keeps its height on the second: a long
        // column there scrolls, and the wheel past a column's end moves between the pages.
        let content = (0..PAGE_COLUMNS)
            .filter(|&c| self.is_shown(c))
            .chain([PRESETS_COLUMN])
            .map(|c| self.content_height(c, &all))
            .fold(0.0_f32, f32::max);
        let needed = self.px(self.mock.column_header) + content;
        (self.columns_bottom - self.columns_top - needed).max(0.0)
    }

    /// The layout with the panel's top `dy` lower: the title row and the columns move, the
    /// bottom row stays.
    pub fn lifted(&self, dy: f32) -> ModSelectLayout {
        let down = |r: Rect| Rect { y: r.y + dy, ..r };
        ModSelectLayout {
            panel: Rect {
                y: self.panel.y + dy,
                height: (self.panel.height - dy).max(0.0),
                ..self.panel
            },
            title: down(self.title),
            search: down(self.search),
            effect: down(self.effect),
            presets: Rect {
                y: self.presets.y + dy,
                height: (self.presets.height - dy).max(0.0),
                ..self.presets
            },
            columns_top: self.columns_top + dy,
            ..*self
        }
    }

    /// The layout as `flow` has it: what hit testing and drawing place things by.
    pub fn arranged(&self, flow: &Flow) -> ModSelectLayout {
        self.lifted(self.lift(flow)).with_page(flow.page)
    }

    /// Which page the columns show, 0 to 1 in between.
    pub fn page(&self) -> f32 {
        self.page
    }

    /// The layout with the columns scrolled to `page` (0 to 1): the drawn flow's, while the
    /// pages move.
    pub fn with_page(&self, page: f32) -> ModSelectLayout {
        ModSelectLayout {
            page: page.clamp(0.0, (PAGES - 1) as f32),
            ..*self
        }
    }

    /// The band the columns show in (ADR-0300): from the columns' top to their bottom. A
    /// column of the other page, or both while the pages move, is cut to it.
    pub fn page_window(&self) -> Rect {
        Rect {
            x: 0.0,
            y: self.columns_top,
            width: self.width,
            height: self.columns_bottom - self.columns_top,
        }
    }

    /// How far below its place on the first page a column of `column`'s page stands, as the
    /// pages are scrolled: a page lies a whole window and a column gap below the one before.
    fn page_offset(&self, column: usize) -> f32 {
        if column >= MAX_COLUMNS {
            return 0.0;
        }
        let step = self.columns_bottom - self.columns_top + self.px(self.mock.column_gap);
        (page_of(column) as f32 - self.page) * step
    }

    /// How many tiles stand side by side in `column`.
    pub fn cells(&self, column: usize) -> usize {
        self.cells.get(column).copied().unwrap_or(1)
    }

    /// Whether `column` is shown.
    pub fn is_shown(&self, column: usize) -> bool {
        self.shown.get(column).copied().unwrap_or(false)
    }

    /// The tiles of `column` the layout was placed for.
    pub fn count(&self, column: usize) -> usize {
        self.counts.get(column).copied().unwrap_or(0)
    }

    pub(super) fn px(&self, units: f32) -> f32 {
        units * self.scale
    }

    /// The most room a column's plate takes: from the columns' top to their bottom.
    pub fn column_room(&self, column: usize) -> Rect {
        if column == PRESETS_COLUMN {
            return self.presets;
        }
        Rect {
            x: self.column_x[column.min(MAX_COLUMNS - 1)],
            y: self.columns_top + self.page_offset(column),
            width: self.widths[column.min(MAX_COLUMNS - 1)],
            height: self.columns_bottom - self.columns_top,
        }
    }

    /// The column's header: the colour bar and the title.
    pub fn column_header(&self, column: usize) -> Rect {
        Rect {
            height: self.px(self.mock.column_header),
            ..self.column_room(column)
        }
    }

    /// Where the column's tiles scroll: under its header, above its bottom padding.
    /// The window the search text shows in, inside the search box.
    pub fn search_text(&self) -> Rect {
        let area = self.search;
        let pad = self.mock.bar_pad * self.scale * 0.9;
        let lead = pad + area.height * SEARCH_ICON + pad * 0.7;
        Rect {
            x: area.x + lead,
            y: area.y,
            width: (area.width - lead - pad).max(0.0),
            height: area.height,
        }
    }

    /// Where the column's tiles scroll, wherever its page stands: under its header, as tall
    /// as the room. Tiles are placed in it, so that a page moves whole.
    fn column_inner(&self, column: usize) -> Rect {
        let room = self.column_room(column);
        let header = self.px(self.mock.column_header);
        Rect {
            y: room.y + header,
            height: (room.height - header).max(0.0),
            ..room
        }
    }

    /// Cut to the page window too, as the pages move.
    pub fn column_clip(&self, column: usize) -> Rect {
        let room = self.column_room(column);
        let header = self.px(self.mock.column_header);
        let window = self.page_window();
        let top = (room.y + header).max(window.y);
        let bottom = (room.y + room.height).min(window.y + window.height);
        Rect {
            y: top,
            height: (bottom - top).max(0.0),
            ..room
        }
    }

    /// A tile's height: one line.
    pub fn tile_height(&self) -> f32 {
        self.px(self.mock.tile_height)
    }

    /// The tiles the flow shows in `column`, in order.
    fn visible_tiles<'a>(&'a self, column: usize, flow: &'a Flow) -> impl Iterator<Item = usize> {
        (0..self.count(column)).filter(move |&i| flow.visible[column] >> i & 1 != 0)
    }

    /// The column's tiles in its lanes, the cells side by side: each visible tile with its
    /// lane and its top below the column's first, then the bottom of the lowest lane.
    fn lanes(&self, column: usize, flow: &Flow, mut each: impl FnMut(usize, usize, f32)) -> f32 {
        let cells = self.cells(column).clamp(1, MAX_CELLS);
        let mut tops = [0.0_f32; MAX_CELLS];
        let gap = self.px(self.mock.tile_gap);
        for (at, index) in self.visible_tiles(column, flow).enumerate() {
            let lane = at % cells;
            each(index, lane, tops[lane]);
            tops[lane] += self.tile_height() + gap;
        }
        tops[..cells]
            .iter()
            .map(|top| (top - gap).max(0.0))
            .fold(0.0, f32::max)
    }

    /// The height of the column's content as the flow stands: its tiles, their gaps
    /// and the padding.
    pub fn content_height(&self, column: usize, flow: &Flow) -> f32 {
        let m = &self.mock;
        if column == PRESETS_COLUMN {
            let rows = flow.presets.min(MAX_PRESETS);
            return self.preset_top(rows, flow)
                + self.save_row_height(flow)
                + self.px(m.column_pad_bottom);
        }
        let rows = self.lanes(column, flow, |_, _, _| {});
        self.px(m.column_pad_top + m.column_pad_bottom) + rows
    }

    /// The farthest the column scrolls: its content past its room.
    pub fn max_scroll(&self, column: usize, flow: &Flow) -> f32 {
        (self.content_height(column, flow) - self.column_inner(column).height).max(0.0)
    }

    /// The bar beside a column that scrolls, and its thumb as `flow` has it; `None` with all
    /// of the column in sight.
    pub fn scroll_bar(&self, column: usize, flow: &Flow) -> Option<(Rect, Rect)> {
        let max = self.max_scroll(column, flow);
        let track = self.column_clip(column);
        if max <= 0.5 || track.height <= 0.0 {
            return None;
        }
        let [width, least] = self.mock.column_scroll.map(|v| self.px(v));
        let track = Rect {
            x: track.x + track.width + (self.px(self.mock.column_gap) - width) / 2.0,
            width,
            ..track
        };
        let height = (track.height * track.height / (track.height + max))
            .max(least)
            .min(track.height);
        let at = (flow.scroll[column] / max).clamp(0.0, 1.0);
        let thumb = Rect {
            y: track.y + (track.height - height) * at,
            height,
            ..track
        };
        Some((track, thumb))
    }

    /// The column's plate: its header and as much of its content as fits.
    pub fn column_rect(&self, column: usize, flow: &Flow) -> Rect {
        let room = self.column_room(column);
        let header = self.px(self.mock.column_header);
        Rect {
            height: (header + self.content_height(column, flow)).min(room.height),
            ..room
        }
    }

    /// Whether some tile of the column shows.
    pub fn has_visible(&self, column: usize, flow: &Flow) -> bool {
        column < MAX_COLUMNS
            && self.is_shown(column)
            && (0..self.count(column)).any(|i| flow.visible[column] >> i & 1 != 0)
    }

    /// The tile `index` of `column` as the flow places it (scrolled; draw it clipped to
    /// [`ModSelectLayout::column_clip`]); `None` when it does not show.
    pub fn tile_rect(&self, column: usize, index: usize, flow: &Flow) -> Option<Rect> {
        if column >= MAX_COLUMNS
            || !self.is_shown(column)
            || index >= self.count(column)
            || flow.visible[column] >> index & 1 == 0
        {
            return None;
        }
        let m = &self.mock;
        // Placed in the column as its page stands, cut to the window only when drawn: the
        // pages scroll as one list (ADR-0300).
        let clip = self.column_inner(column);
        let pad = self.px(m.column_pad);
        let cells = self.cells(column).clamp(1, MAX_CELLS);
        let mut place = None;
        self.lanes(column, flow, |i, lane, top| {
            if i == index {
                place = Some((lane, top));
            }
        });
        let (lane, top) = place?;
        let gap = self.px(m.cell_gap);
        let width = ((clip.width - 2.0 * pad - (cells - 1) as f32 * gap) / cells as f32).max(0.0);
        Some(Rect {
            x: clip.x + pad + lane as f32 * (width + gap),
            y: clip.y + self.px(m.column_pad_top) - flow.scroll[column] + top,
            width,
            height: self.tile_height(),
        })
    }

    /// Where the window of the open settings stands (ADR-0323).
    pub fn settings_place(&self, flow: &Flow) -> Option<SettingsPlace> {
        let (column, index, height) = flow.settings?;
        let tile = self.tile_rect(column, index, flow)?;
        let m = &self.mock;
        let (width, gap) = (self.px(m.popup_width), self.px(m.popup_gap));
        let height = self.px(height);
        let margin = self.px(m.margin);
        let (left, right) = (self.panel.x, self.panel.x + self.panel.width);
        // Right of the tile, left of it where that is past the panel's edge.
        let after = tile.x + tile.width + gap;
        let on_left = after + width > right - margin * 0.5;
        let x = if on_left { tile.x - gap - width } else { after };
        // Its first row level with the tile, as far as the panel's rows leave room; what
        // does not fit goes up, over the title row last.
        let y = (tile.y - self.px(m.setting_pad_top))
            .min(self.deselect.y - gap - height)
            .max((self.columns_top).min(self.deselect.y - gap - height))
            .max(0.0);
        let arrow = (tile.y + tile.height / 2.0).clamp(y, y + height);
        Some(SettingsPlace {
            area: Rect {
                x: x.min(right - width).max(left),
                y,
                width,
                height,
            },
            on_left,
            arrow,
        })
    }

    /// The open settings' layout.
    pub fn settings_layout(&self, flow: &Flow) -> Option<CustomisationLayout> {
        self.settings_place(flow)
            .map(|place| CustomisationLayout::new(place.area, &self.mock, self.scale))
    }

    /// The gear of a tile with settings, at its right end.
    pub fn gear_rect(&self, tile: &Rect) -> Rect {
        let size = self.px(self.mock.gear_size);
        Rect {
            x: tile.x + tile.width - self.px(self.mock.tile_pad_x) * 0.5 - size,
            y: tile.y + (tile.height - size) / 2.0,
            width: size,
            height: size,
        }
    }

    /// The acronym square of a tile.
    pub fn square_rect(&self, tile: &Rect) -> Rect {
        let m = &self.mock;
        let height = self.px(m.tile_square_height);
        Rect {
            x: tile.x + self.px(m.tile_pad_x),
            y: tile.y + (tile.height - height) / 2.0,
            width: self.px(m.tile_square),
            height,
        }
    }

    /// The width a tile's name has, between the square and the multiplier (with the hotkey's
    /// badge where `hotkey`).
    pub fn name_width(&self, column: usize, hotkey: bool) -> f32 {
        let m = &self.mock;
        let cells = self.cells(column);
        let cell = (self.column_room(column).width - (cells - 1) as f32 * self.px(m.cell_gap))
            / cells as f32;
        let key = if hotkey {
            m.tile_key_width + m.tile_pad_x
        } else {
            0.0
        };
        (cell
            - self.px(2.0 * m.tile_pad_x
                + m.tile_square
                + m.tile_text_gap
                + m.tile_multiplier_width
                + m.gear_size
                + key))
        .max(0.0)
    }

    /// The height of preset row `index`: two lines when it keeps a skin.
    pub fn preset_height(&self, index: usize, flow: &Flow) -> f32 {
        let m = &self.mock;
        let skin = index < 16 && flow.preset_skins >> index & 1 != 0;
        self.px(m.preset_height + if skin { m.preset_skin_line } else { 0.0 })
    }

    /// The offset of preset row `index` from the top of the column's content (padding
    /// included), unscrolled.
    fn preset_top(&self, index: usize, flow: &Flow) -> f32 {
        let gap = self.px(self.mock.preset_gap);
        self.px(self.mock.column_pad_top)
            + (0..index)
                .map(|i| self.preset_height(i, flow) + gap)
                .sum::<f32>()
    }

    /// The preset row `index` (scrolled; clipped like the tiles), or "save current" for
    /// `index == flow.presets`.
    pub fn preset_rect(&self, index: usize, flow: &Flow) -> Option<Rect> {
        let rows = flow.presets.min(MAX_PRESETS);
        if index > rows {
            return None;
        }
        let m = &self.mock;
        let clip = self.column_clip(PRESETS_COLUMN);
        let pad = self.px(m.column_pad);
        Some(Rect {
            x: clip.x + pad,
            y: clip.y + self.preset_top(index, flow) - flow.scroll[PRESETS_COLUMN],
            width: (clip.width - 2.0 * pad).max(0.0),
            height: if index == rows {
                self.save_row_height(flow)
            } else {
                self.preset_height(index, flow)
            },
        })
    }

    /// The height of the "save" row, or of the form in its place.
    fn save_row_height(&self, flow: &Flow) -> f32 {
        let m = &self.mock;
        if flow.save_form {
            self.px(2.0 * m.form_pad
                + 4.0 * m.form_row
                + m.form_field
                + m.form_segment
                + m.form_button
                + 6.0 * m.form_gap)
        } else {
            self.px(m.preset_save_height)
        }
    }

    /// The parts of the open form that keeps the current mods as a preset; `None` when it
    /// is closed.
    pub fn save_form(&self, flow: &Flow) -> Option<SaveFormParts> {
        if !flow.save_form {
            return None;
        }
        let form = self.preset_rect(flow.presets.min(MAX_PRESETS), flow)?;
        let m = &self.mock;
        let pad = self.px(m.form_pad);
        let gap = self.px(m.form_gap);
        let x = form.x + pad;
        let width = (form.width - 2.0 * pad).max(0.0);
        let mut y = form.y + pad;
        let mut next = |height: f32| {
            let rect = Rect {
                x,
                y,
                width,
                height,
            };
            y += height + gap;
            rect
        };
        let caption = next(self.px(m.form_row));
        let name = next(self.px(m.form_field));
        let mods = next(self.px(m.form_row));
        let skin_caption = next(self.px(m.form_row));
        let segment = next(self.px(m.form_segment));
        let skin = next(self.px(m.form_row));
        let buttons = next(self.px(m.form_button));
        let half = |r: Rect, right: bool| {
            let w = (r.width - gap) / 2.0;
            Rect {
                x: if right { r.x + w + gap } else { r.x },
                width: w,
                ..r
            }
        };
        Some(SaveFormParts {
            form,
            caption,
            name,
            mods,
            skin_caption,
            keep: half(segment, false),
            current: half(segment, true),
            skin,
            cancel: half(buttons, false),
            save: half(buttons, true),
        })
    }

    /// The plate of a preset menu opened at `at`, kept inside the panel.
    pub fn menu_rect(&self, at: (f32, f32)) -> Rect {
        let m = &self.mock;
        let width = self.px(m.menu_width);
        let height = self.px(2.0 * m.menu_pad + MenuItem::ALL.len() as f32 * m.menu_row);
        let panel = self.panel;
        Rect {
            x: at.0.min(panel.x + panel.width - width).max(panel.x),
            y: at.1.min(panel.y + panel.height - height).max(panel.y),
            width,
            height,
        }
    }

    /// The row of `item` in a preset menu opened at `at`.
    pub fn menu_row(&self, at: (f32, f32), item: MenuItem) -> Rect {
        let m = &self.mock;
        let plate = self.menu_rect(at);
        let index = MenuItem::ALL.iter().position(|&i| i == item).unwrap_or(0);
        let pad = self.px(m.menu_pad);
        Rect {
            x: plate.x + pad,
            y: plate.y + pad + index as f32 * self.px(m.menu_row),
            width: plate.width - 2.0 * pad,
            height: self.px(m.menu_row),
        }
    }

    /// The column under the point (the presets as [`PRESETS_COLUMN`]); a mod column only
    /// where it shows in the page window.
    pub fn column_at(&self, x: f32, y: f32, flow: &Flow) -> Option<usize> {
        if self.column_rect(PRESETS_COLUMN, flow).contains(x, y) {
            return Some(PRESETS_COLUMN);
        }
        if !self.page_window().contains(x, y) {
            return None;
        }
        (0..MAX_COLUMNS)
            .find(|&c| self.has_visible(c, flow) && self.column_rect(c, flow).contains(x, y))
    }

    /// The tile under the point.
    pub fn tile_at(&self, x: f32, y: f32, flow: &Flow) -> Option<(usize, usize)> {
        let column = self.column_at(x, y, flow).filter(|&c| c < MAX_COLUMNS)?;
        if !self.column_clip(column).contains(x, y) {
            return None;
        }
        (0..self.count(column)).find_map(|index| {
            self.tile_rect(column, index, flow)
                .filter(|r| r.contains(x, y))
                .map(|_| (column, index))
        })
    }

    /// The preset row under the point; `Some(flow.presets)` for "save current".
    pub fn preset_at(&self, x: f32, y: f32, flow: &Flow) -> Option<usize> {
        if !self.column_clip(PRESETS_COLUMN).contains(x, y) {
            return None;
        }
        (0..=flow.presets.min(MAX_PRESETS))
            .find(|&i| self.preset_rect(i, flow).is_some_and(|r| r.contains(x, y)))
    }
}
