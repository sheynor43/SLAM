//! The draw side of the filter row (#456): sort, group and collection boxes, the star range
//! and the open list. Texts are laid out when the scale or the language changes, and the
//! collections' names when the library publishes others; a frame only draws.

use std::sync::Arc;

use slam_render::Color;
use slam_text::{GlyphCache, GlyphKey};

use super::filter_bar::{
    CollectionSet, FilterLayout, FilterSnapshot, FilterWidths, GroupMode, Menu, Part, STAR_MAX,
    SortMode,
};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::settings_screen::icons::Icon;
use crate::theme::{Theme, faded};
use crate::widgets::Look;
use crate::widgets::dropdown::DropdownLayout;

/// The filter row's texts, localised and formatted.
#[derive(Clone, Debug, Default)]
pub struct FilterLabels {
    /// Before the sort and group values: "Sort", "Group".
    pub sort: String,
    pub group: String,
    /// The names of [`SortMode::ALL`] and [`GroupMode::ALL`], in that order.
    pub sort_modes: [String; 4],
    pub group_modes: [String; 3],
    /// The collection option that lists everything.
    pub all_beatmaps: String,
    /// The star range's top end when it has no limit: "10+".
    pub stars_top: String,
    /// The count beside the search line ("1 284 sets"), as the plural forms of the language:
    /// see [`FilterLabels::with_set_forms`].
    pub set_forms: Vec<String>,
    /// Per count below 200, the index into `set_forms`; filled by [`FilterLabels::with_set_forms`].
    pub set_form_of: Vec<u8>,
}

/// Stands for the number in a plural form's text.
pub const COUNT_MARK: char = '\u{1}';

/// Counts below this have a form of their own; above it the last two digits choose the form,
/// as they do in the languages SLAM has (one, few, many).
const FORMED: usize = 200;

impl FilterLabels {
    /// Takes the plural forms of "N sets" from `format`, which gives the text for a count
    /// with [`COUNT_MARK`] where the number goes. Asks it for every count below 200 once and
    /// keeps the distinct texts: the view picks one without Fluent, which takes a lock.
    pub fn with_set_forms(mut self, format: impl Fn(usize) -> String) -> FilterLabels {
        self.set_forms.clear();
        self.set_form_of.clear();
        for count in 0..FORMED {
            let text = format(count);
            let at = match self.set_forms.iter().position(|f| *f == text) {
                Some(at) => at,
                None => {
                    self.set_forms.push(text);
                    self.set_forms.len() - 1
                }
            };
            self.set_form_of.push(at as u8);
        }
        self
    }

    /// Writes the text for `count` sets into `out`, clearing it first. Does not allocate once
    /// `out` has room.
    pub fn write_count(&self, count: usize, out: &mut String) {
        out.clear();
        let key = if count < FORMED {
            count
        } else {
            FORMED / 2 + count % (FORMED / 2)
        };
        let Some(form) = self
            .set_form_of
            .get(key)
            .and_then(|&at| self.set_forms.get(at as usize))
        else {
            return;
        };
        // The number with a thin space between thousands.
        let mut digits = [0u8; 20];
        let mut at = digits.len();
        let mut rest = count;
        loop {
            at -= 1;
            digits[at] = b'0' + (rest % 10) as u8;
            rest /= 10;
            if rest == 0 {
                break;
            }
        }
        for c in form.chars() {
            if c != COUNT_MARK {
                out.push(c);
                continue;
            }
            for (i, d) in digits[at..].iter().enumerate() {
                if i > 0 && (digits.len() - at - i).is_multiple_of(3) {
                    out.push('\u{2009}');
                }
                out.push(*d as char);
            }
        }
    }
}

/// The widths the sort, group and collection boxes take round the texts of `snapshot` in
/// `labels`' language at `layout`'s scale (ADR-0237): what the draw side fits its boxes to,
/// measured the same way for the update thread's hit testing. Allocates: call it when the
/// language, the choice, the collections or the scale change, not every frame.
pub fn measure_filter_boxes(
    registry: Arc<slam_text::FontRegistry>,
    theme: &Theme,
    labels: &FilterLabels,
    layout: &super::SongSelectLayout,
    snapshot: &FilterSnapshot,
) -> FilterWidths {
    let theme = theme.song_select();
    let mut type_setter = Typesetter::new(registry, theme.font_weight);
    let mut view = FilterView::new(labels);
    view.lay_out(&mut type_setter, &theme, &layout.filters);
    view.refresh(&mut type_setter, &theme, &layout.filters, snapshot);
    FilterWidths {
        boxes: view.fitted(&theme, layout.scale, snapshot),
        lists: view.list_widths(&theme, layout.scale, snapshot),
    }
}

/// Texts of the filter row.
pub(super) struct FilterView {
    sort: Line,
    group: Line,
    sort_modes: Vec<Line>,
    group_modes: Vec<Line>,
    all: Line,
    stars_top: Line,
    /// The range's two numbers, and the text typed into one of them (ADR-0237).
    min_line: Line,
    max_line: Line,
    edit_line: Line,
    /// Where the boundaries of the typed text lie, for its selection and caret.
    edit_stops: crate::widgets::edit_line::Stops,
    edit_probe: Line,
    min_for: Option<f32>,
    max_for: Option<f32>,
    pub(super) count: Line,
    count_for: Option<usize>,
    forms: FilterLabels,
    collections: Vec<Line>,
    /// The same names cut to fit the collection box.
    boxed: Vec<Line>,
    collections_seen: Arc<[CollectionSet]>,
    ellipsis: f32,
    /// The room a list's option has for its text, pixels.
    option_room: f32,
    /// The room the box has for the chosen collection's name.
    box_room: f32,
}

/// The mockup's `--dim` text: white at the strength that reads as its lilac grey.
pub(super) fn dim(theme: &Theme) -> Color {
    Color {
        a: 0.68,
        ..theme.text
    }
}

/// Writes `value` stars as the labels show them: hundredths, trailing zeros dropped.
fn write_stars(text: &mut String, value: f32) {
    use std::fmt::Write as _;
    text.clear();
    let _ = write!(text, "{value:.2}");
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
}

impl FilterView {
    pub(super) fn new(labels: &FilterLabels) -> FilterView {
        let number = || {
            let mut line = Line::new("");
            line.text.reserve(24);
            line
        };
        FilterView {
            sort: Line::new(&labels.sort),
            group: Line::new(&labels.group),
            sort_modes: labels.sort_modes.iter().map(|t| Line::new(t)).collect(),
            group_modes: labels.group_modes.iter().map(|t| Line::new(t)).collect(),
            all: Line::new(&labels.all_beatmaps),
            stars_top: Line::new(&labels.stars_top),
            min_line: number(),
            max_line: number(),
            edit_line: number(),
            edit_stops: crate::widgets::edit_line::Stops::default(),
            edit_probe: number(),
            min_for: None,
            max_for: None,
            count: {
                let mut line = Line::new("");
                line.text.reserve(48);
                line
            },
            count_for: None,
            forms: labels.clone(),
            collections: Vec::new(),
            boxed: Vec::new(),
            box_room: 0.0,
            collections_seen: Arc::default(),
            ellipsis: 0.0,
            option_room: f32::INFINITY,
        }
    }

    /// Lays the static texts out for `layout`'s scale.
    pub(super) fn lay_out(
        &mut self,
        type_setter: &mut Typesetter,
        theme: &Theme,
        layout: &FilterLayout,
    ) {
        let m = &theme.song_mock;
        let size = m.filter_font * layout.scale;
        let face = theme.semibold_face(size);
        for line in [&mut self.sort, &mut self.group] {
            type_setter.lay_out_face(line, theme.regular_face(size));
        }
        for line in self
            .sort_modes
            .iter_mut()
            .chain(&mut self.group_modes)
            .chain([&mut self.all])
        {
            type_setter.lay_out_face(line, face);
        }
        // The star range's numbers are the dim, regular ones.
        let range = theme.regular_face(m.range_font * layout.scale);
        for line in [
            &mut self.stars_top,
            &mut self.min_line,
            &mut self.max_line,
            &mut self.edit_line,
        ] {
            type_setter.lay_out_face(line, range);
        }
        self.min_for = None;
        self.max_for = None;
        let mut probe = Line::new(&super::view::ELLIPSIS.to_string());
        type_setter.lay_out_face(&mut probe, face);
        self.ellipsis = probe.layout.width();
        let pad = m.filter_pad * layout.scale;
        // A collection's name has at most this much room in a list.
        self.option_room = (LIST_NAME_ROOM * layout.scale).max(0.0);
        let others = (m.filter_widths[0] + m.filter_widths[1]) * layout.scale;
        let chrome =
            2.0 * pad + (m.filter_chevron + 2.0 * m.filter_gap + m.filter_chevron) * layout.scale;
        // On a line of its own the range takes nothing from the boxes.
        let range = if layout.is_wrapped() {
            0.0
        } else {
            layout.gap + m.range_min * layout.scale
        };
        self.box_room = (layout.row.width - 2.0 * layout.gap - range - others - chrome).max(0.0);
        // The count's size, the collections' names again for this scale.
        type_setter.lay_out_face(
            &mut self.count,
            theme.regular_face(m.search_count_font * layout.scale),
        );
        self.collections_seen = Arc::default();
        self.count_for = None;
    }

    /// The widths the sort, group and collection boxes take round their texts as chosen
    /// (ADR-0237): the padding, the dim word, the value, the chevron.
    pub(super) fn fitted(&self, theme: &Theme, scale: f32, snapshot: &FilterSnapshot) -> [f32; 3] {
        let m = &theme.song_mock;
        let (pad, gap, chevron) = (
            m.filter_pad * scale,
            m.filter_gap * scale,
            m.filter_chevron * scale,
        );
        let mut widths = [0.0; 3];
        for (width, menu) in widths
            .iter_mut()
            .zip([Menu::Sort, Menu::Group, Menu::Collection])
        {
            let mut inner = chevron;
            if let Some(value) = self.chosen(menu, snapshot) {
                inner += gap + value.layout.width();
            }
            match menu {
                Menu::Sort => inner += gap + self.sort.layout.width(),
                Menu::Group => inner += gap + self.group.layout.width(),
                Menu::Collection => inner += gap + m.filter_chevron * scale,
            }
            // A pixel over, so that rounding does not cut the dim word.
            *width = 2.0 * pad + inner + 1.0;
        }
        widths
    }

    /// The widths the open lists take round their widest texts.
    pub(super) fn list_widths(
        &self,
        theme: &Theme,
        scale: f32,
        snapshot: &FilterSnapshot,
    ) -> [f32; 3] {
        let m = &theme.song_mock;
        let chrome = (2.0 * (m.list_pad + m.list_row_pad)
            + m.list_icon
            + 2.0 * m.list_icon_gap
            + m.list_check)
            * scale;
        [Menu::Sort, Menu::Group, Menu::Collection].map(|menu| {
            let count = option_count(menu, snapshot);
            let widest = (0..count)
                .filter_map(|i| self.option(menu, i))
                .map(|line| line.layout.width())
                .fold(0.0_f32, f32::max);
            widest + chrome
        })
    }

    /// Lays the count and the collections' names out again when they changed.
    pub(super) fn refresh(
        &mut self,
        type_setter: &mut Typesetter,
        theme: &Theme,
        layout: &FilterLayout,
        snapshot: &FilterSnapshot,
    ) -> bool {
        let mut count_changed = false;
        if self.count_for != Some(snapshot.count) {
            self.count_for = Some(snapshot.count);
            self.forms.write_count(snapshot.count, &mut self.count.text);
            type_setter.lay_out_face(
                &mut self.count,
                theme.regular_face(theme.song_mock.search_count_font * layout.scale),
            );
            count_changed = true;
        }
        if !Arc::ptr_eq(&self.collections_seen, &snapshot.collections) {
            self.collections_seen = Arc::clone(&snapshot.collections);
            let face = theme.semibold_face(theme.song_mock.filter_font * layout.scale);
            self.collections
                .resize_with(snapshot.collections.len(), || Line::new(""));
            self.boxed
                .resize_with(snapshot.collections.len(), || Line::new(""));
            for ((line, boxed), set) in self
                .collections
                .iter_mut()
                .zip(&mut self.boxed)
                .zip(snapshot.collections.iter())
            {
                for (line, room) in [(line, self.option_room), (boxed, self.box_room)] {
                    line.text.clear();
                    line.text.push_str(&set.name);
                    super::view::fit_face(type_setter, line, face, room, self.ellipsis);
                }
            }
        }
        // The range's numbers and the text being typed, laid out when they change.
        let range = theme.regular_face(theme.song_mock.range_font * layout.scale);
        for (line, shown, value) in [
            (&mut self.min_line, &mut self.min_for, snapshot.star_min),
            (&mut self.max_line, &mut self.max_for, snapshot.star_max),
        ] {
            if *shown != Some(value) {
                *shown = Some(value);
                write_stars(&mut line.text, value);
                type_setter.lay_out_face(line, range);
            }
        }
        let typed = snapshot.star_edit.as_ref().map_or("", |(_, e)| e.as_str());
        if self.edit_line.text != typed {
            self.edit_line.text.clear();
            self.edit_line.text.push_str(typed);
            type_setter.lay_out_face(&mut self.edit_line, range);
            crate::widgets::edit_line::measure(
                type_setter,
                &mut self.edit_probe,
                range,
                typed,
                &mut self.edit_stops,
            );
        }
        count_changed
    }

    pub(super) fn lines(&self) -> impl Iterator<Item = &Line> {
        [
            &self.sort,
            &self.group,
            &self.all,
            &self.stars_top,
            &self.count,
            &self.min_line,
            &self.max_line,
            &self.edit_line,
        ]
        .into_iter()
        .chain(&self.sort_modes)
        .chain(&self.group_modes)
        .chain(&self.collections)
        .chain(&self.boxed)
    }

    pub(super) fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        self.lines()
            .flat_map(|line| line.layout.glyphs())
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), slam_text::Glyph::Pending))
            .count()
    }

    /// The text of option `index` of `menu`: collections follow "all beatmaps".
    fn option(&self, menu: Menu, index: usize) -> Option<&Line> {
        match menu {
            Menu::Sort => self.sort_modes.get(index),
            Menu::Group => self.group_modes.get(index),
            Menu::Collection => match index.checked_sub(1) {
                None => Some(&self.all),
                Some(i) => self.collections.get(i),
            },
        }
    }

    fn chosen(&self, menu: Menu, snapshot: &FilterSnapshot) -> Option<&Line> {
        let index = match menu {
            Menu::Sort => SortMode::ALL.iter().position(|m| *m == snapshot.sort)?,
            Menu::Group => GroupMode::ALL.iter().position(|m| *m == snapshot.group)?,
            Menu::Collection => snapshot.collection,
        };
        match (menu, index.checked_sub(1)) {
            (Menu::Collection, Some(i)) => self.boxed.get(i),
            _ => self.option(menu, index),
        }
    }

    /// Draws the three boxes and the star range. `panel` draws a box of a radius, a fill
    /// and its shadows.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_row(
        &self,
        layout: &FilterLayout,
        theme: &Theme,
        snapshot: &FilterSnapshot,
        panel: &mut impl FnMut(&Rect, f32, Color, &[crate::theme::Shadow]),
        rect: &mut impl FnMut(&Rect, Color, Look),
        left: &mut impl FnMut(&Line, f32, f32, Color),
        icon: &mut impl FnMut(&Rect, Color, Icon),
        chevrons: &mut impl FnMut(Menu, &Rect, Color),
    ) {
        let m = &theme.song_mock;
        let scale = layout.scale;
        let (pad, gap) = (m.filter_pad * scale, m.filter_gap * scale);
        let size = m.filter_chevron * scale;
        let (dim, fill) = (
            dim(theme),
            Color {
                a: 0.96,
                ..theme.bg[2]
            },
        );
        let radius = m.filter_radius * scale;
        let shadows = m.shadow_filter;
        for menu in [Menu::Sort, Menu::Group, Menu::Collection] {
            let bounds = layout.menu_box(menu);
            let content = layout.menu_content(menu);
            let open = snapshot.open.is_some_and(|(m, ..)| m == menu);
            panel(&bounds, radius, fill, &shadows);
            if open || snapshot.hover == Some(Part::Menu(menu)) {
                rect(&bounds, theme.row_hover_fill, Look::Radius(m.filter_radius));
            }
            let centre = bounds.y + bounds.height / 2.0;
            let chevron = Rect {
                x: content.x + content.width - pad - size,
                y: bounds.y,
                width: size,
                height: bounds.height,
            };
            chevrons(menu, &chevron, dim);
            let mut x = bounds.x + pad;
            if menu == Menu::Collection {
                let mark = Rect {
                    x,
                    y: bounds.y,
                    width: size,
                    height: bounds.height,
                };
                icon(&mark, dim, Icon::Queue);
                x += size + gap;
            }
            let room = chevron.x - gap - x;
            let prefix = match menu {
                Menu::Sort => Some(&self.sort),
                Menu::Group => Some(&self.group),
                Menu::Collection => None,
            };
            let Some(value) = self.chosen(menu, snapshot) else {
                continue;
            };
            // The dim word before the value gives way when the box is too narrow for both.
            if let Some(prefix) = prefix
                && prefix.layout.width() + gap + value.layout.width() <= room
            {
                left(prefix, x, centre, dim);
                x += prefix.layout.width() + gap;
            }
            left(value, x, centre, theme.text);
        }
        // The star range: "★ 0", the track with two handles, "10+".
        let stars = layout.stars;
        panel(&stars, radius, fill, &shadows);
        let centre = stars.y + stars.height / 2.0;
        let pad = m.range_pad * scale;
        let star = m.range_font * scale * 0.8;
        let mark = Rect {
            x: stars.x + pad,
            y: centre - star / 2.0,
            width: star,
            height: star,
        };
        rect(&mark, dim, Look::Star);
        let min_x = mark.x + mark.width + m.range_gap * scale;
        let top = if snapshot.star_max >= STAR_MAX {
            &self.stars_top
        } else {
            &self.max_line
        };
        let max_x = layout.stars_content_right() - pad - top.layout.width();
        let typing = snapshot
            .star_edit
            .as_ref()
            .map(|(handle, edit)| (*handle, edit));
        if !matches!(typing, Some((super::filter_bar::Handle::Min, _))) {
            left(&self.min_line, min_x, centre, dim);
        }
        if !matches!(typing, Some((super::filter_bar::Handle::Max, _))) {
            left(top, max_x, centre, dim);
        }
        // The number being typed: a field over its label, the text selected or with a caret.
        if let Some((handle, edit)) = typing {
            let line = &self.edit_line;
            let pad_x = m.range_gap * scale;
            let x = match handle {
                super::filter_bar::Handle::Min => min_x,
                super::filter_bar::Handle::Max => max_x,
            };
            let height = line.layout.height() + 2.0 * pad_x;
            let width = line.layout.width().max(star * 2.0) + 2.0 * pad_x;
            let (field_x, text_x) = match handle {
                super::filter_bar::Handle::Min => (x - pad_x, x),
                super::filter_bar::Handle::Max => (
                    x + top.layout.width() - width + pad_x,
                    x + top.layout.width() - line.layout.width(),
                ),
            };
            rect(
                &Rect {
                    x: field_x,
                    y: centre - height / 2.0,
                    width,
                    height,
                },
                theme.bg[4],
                Look::Radius(m.tab_item_radius),
            );
            let (from, to) = edit.selection().range();
            if from != to {
                rect(
                    &Rect {
                        x: text_x + self.edit_stops.x(from),
                        y: centre - line.layout.height() / 2.0,
                        width: self.edit_stops.x(to) - self.edit_stops.x(from),
                        height: line.layout.height(),
                    },
                    faded(theme.primary, 0.5),
                    Look::Radius(m.badge_radius),
                );
            } else {
                rect(
                    &Rect {
                        x: text_x + self.edit_stops.x(edit.selection().head()),
                        y: centre - line.layout.height() / 2.0,
                        width: m.range_track * scale / 2.0,
                        height: line.layout.height(),
                    },
                    theme.caret,
                    Look::Pill,
                );
            }
            left(line, text_x, centre, theme.text);
        }
        let track = Rect {
            y: centre - m.range_track * scale / 2.0,
            height: m.range_track * scale,
            ..layout.track
        };
        rect(&track, theme.bg[4], Look::Pill);
        let (lo, hi) = (
            layout.handle_x(snapshot.star_min),
            layout.handle_x(snapshot.star_max),
        );
        rect(
            &Rect {
                x: lo,
                width: (hi - lo).max(0.0),
                ..track
            },
            theme.primary,
            Look::Pill,
        );
        for (value, handle) in [
            (snapshot.star_min, super::filter_bar::Handle::Min),
            (snapshot.star_max, super::filter_bar::Handle::Max),
        ] {
            let r = layout.handle_radius
                * if snapshot.dragging == Some(handle) {
                    1.15
                } else {
                    1.0
                };
            let x = layout.handle_x(value);
            rect(
                &Rect {
                    x: x - r,
                    y: centre - r,
                    width: 2.0 * r,
                    height: 2.0 * r,
                },
                Color::WHITE,
                Look::Pill,
            );
        }
    }

    /// Draws the open list over the content: an opaque card with a shadow, a gap under its
    /// box, a row of an icon and a name for each option, the chosen one on a soft fill with
    /// a check mark. `level` is how far the list is open, 0 to 1: the card grows and the
    /// rows come in one a little after another; `rows_from` marks where the rows start so
    /// that the caller clips them to the returned band.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_list(
        &self,
        layout: &FilterLayout,
        theme: &Theme,
        snapshot: &FilterSnapshot,
        (menu, scroll, highlight): (Menu, usize, f32),
        level: ListLevel,
        panel: &mut impl FnMut(&Rect, f32, Color, &[crate::theme::Shadow]),
        rect: &mut impl FnMut(&Rect, Color, Look),
        left: &mut impl FnMut(&Line, f32, f32, Color),
        icon: &mut impl FnMut(&Rect, Color, Icon),
        layer: &std::cell::Cell<f32>,
        rows_from: &mut impl FnMut(),
    ) -> (f32, f32) {
        let m = &theme.song_mock;
        let s = layout.scale;
        let count = option_count(menu, snapshot);
        let dl: DropdownLayout = layout.dropdown(menu, count, scroll);
        let full = dl.list();
        let list = Rect {
            height: full.height * level.height,
            ..full
        };
        let base = layer.get();
        layer.set(base * level.alpha);
        let radius = m.list_radius * s;
        // A thin light edge round the card.
        let edge = s.max(1.0);
        panel(
            &list,
            radius,
            mix(Color::WHITE, theme.bg[2], 0.05),
            &[m.shadow_list],
        );
        panel(
            &Rect {
                x: list.x + edge,
                y: list.y + edge,
                width: (list.width - 2.0 * edge).max(0.0),
                height: (list.height - 2.0 * edge).max(0.0),
            },
            (radius - edge).max(0.0),
            Color {
                a: 1.0,
                ..theme.bg[2]
            },
            &[],
        );
        rows_from();
        let chosen = match menu {
            Menu::Sort => SortMode::ALL.iter().position(|m| *m == snapshot.sort),
            Menu::Group => GroupMode::ALL.iter().position(|m| *m == snapshot.group),
            Menu::Collection => Some(snapshot.collection),
        };
        let first = dl.first();
        let shown = (first + dl.visible()).min(count);
        // The hover's fill glides between the rows (`highlight` is a position among them).
        let last = shown.saturating_sub(1);
        let at = highlight.clamp(first as f32, last as f32);
        let (below, frac) = (at.floor() as usize, at.fract());
        let (a, b) = (dl.option(below), dl.option((below + 1).min(last)));
        layer.set(base * level.alpha * level.row(below - first));
        rect(
            &Rect {
                y: a.y + (b.y - a.y) * frac,
                ..a
            },
            faded(Color::WHITE, 0.05),
            Look::Radius(m.list_row_radius),
        );
        for index in first..shown {
            let row = dl.option(index);
            let selected = Some(index) == chosen;
            layer.set(base * level.alpha * level.row(index - first));
            if selected {
                rect(
                    &row,
                    faded(theme.primary, 0.16),
                    Look::Radius(m.list_row_radius),
                );
            }
            // How far the hover is on this row.
            let lit = (1.0 - (at - index as f32).abs()).max(0.0);
            let ink = if selected {
                theme.text
            } else {
                mix(theme.text, dim(theme), lit)
            };
            let centre = row.y + row.height / 2.0;
            let side = m.list_icon * s / ICON_SHARE;
            let icon_x = row.x + m.list_row_pad * s;
            let mark = Rect {
                x: icon_x + (m.list_icon * s - side) / 2.0,
                y: centre - side / 2.0,
                width: side,
                height: side,
            };
            let mark_ink = if selected {
                theme.primary
            } else {
                faded(theme.text, 0.42)
            };
            icon(&mark, mark_ink, option_icon(menu, index));
            if let Some(line) = self.option(menu, index) {
                left(
                    line,
                    icon_x + (m.list_icon + m.list_icon_gap) * s,
                    centre,
                    ink,
                );
            }
            if selected {
                let side = m.list_check * s / ICON_SHARE;
                let x = row.x + row.width - m.list_row_pad * s - m.list_check * s;
                icon(
                    &Rect {
                        x: x + (m.list_check * s - side) / 2.0,
                        y: centre - side / 2.0,
                        width: side,
                        height: side,
                    },
                    theme.primary,
                    Icon::Check,
                );
            }
        }
        layer.set(base);
        (list.y, list.y + list.height)
    }
}

/// How far an open filter list is: its card's height as a part of the whole, its opacity,
/// and how far the rows' stagger has run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ListLevel {
    pub height: f32,
    pub alpha: f32,
    stagger: f32,
}

impl ListLevel {
    /// The list `t` of the way open (linear); with `reduced` only its opacity moves.
    pub(super) fn new(t: f32, reduced: bool) -> ListLevel {
        let t = t.clamp(0.0, 1.0);
        let eased = crate::anim::ease_in_out_cubic(t);
        if reduced {
            ListLevel {
                height: 1.0,
                alpha: eased,
                stagger: 1.0,
            }
        } else {
            ListLevel {
                height: LIST_START + (1.0 - LIST_START) * eased,
                alpha: eased,
                stagger: t,
            }
        }
    }

    /// How visible the `n`th row is: each starts a little after the one above.
    pub(super) fn row(&self, n: usize) -> f32 {
        let start = (n.min(8) as f32) * ROW_STAGGER;
        crate::anim::ease_out_cubic(
            ((self.stagger - start) / (1.0 - 8.0 * ROW_STAGGER)).clamp(0.0, 1.0),
        )
    }
}

/// The part of its height an opening list starts at, and how much later each row starts.
const LIST_START: f32 = 0.4;
const ROW_STAGGER: f32 = 0.06;

/// The widest a collection's name is in the list, mockup pixels.
const LIST_NAME_ROOM: f32 = crate::theme::typography::units(240.0);

/// How much of its box an icon fills, as the screen draws them.
const ICON_SHARE: f32 = 0.85;

fn option_count(menu: Menu, snapshot: &FilterSnapshot) -> usize {
    match menu {
        Menu::Sort => SortMode::ALL.len(),
        Menu::Group => GroupMode::ALL.len(),
        Menu::Collection => snapshot.collections.len() + 1,
    }
}

/// The icon before option `index` of `menu`.
fn option_icon(menu: Menu, index: usize) -> Icon {
    match menu {
        Menu::Sort => match SortMode::ALL.get(index) {
            Some(SortMode::Artist) => Icon::User,
            Some(SortMode::Title) => Icon::Title,
            Some(SortMode::Mapper) => Icon::Pen,
            _ => Icon::Star,
        },
        Menu::Group => match GroupMode::ALL.get(index) {
            Some(GroupMode::Artist) => Icon::User,
            Some(GroupMode::None) | None => Icon::Queue,
            _ => Icon::Star,
        },
        Menu::Collection => {
            if index == 0 {
                Icon::Queue
            } else {
                Icon::Library
            }
        }
    }
}

/// `to` mixed into `from` by `t`.
fn mix(to: Color, from: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let step = |a: f32, b: f32| a + (b - a) * t;
    Color {
        r: step(from.r, to.r),
        g: step(from.g, to.g),
        b: step(from.b, to.b),
        a: step(from.a, to.a),
    }
}
