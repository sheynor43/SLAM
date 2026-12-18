//! The draw side of the filter row (#456): sort, group and collection boxes, the star range
//! and the open list. Texts are laid out when the scale or the language changes, and the
//! collections' names when the library publishes others; a frame only draws.

use std::sync::Arc;

use slam_render::Color;
use slam_text::{GlyphCache, GlyphKey};

use super::filter_bar::{
    CollectionSet, FilterLayout, FilterSnapshot, GroupMode, Menu, Part, STAR_MAX, STAR_STEP,
    SortMode,
};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::settings_screen::icons::Icon;
use crate::theme::Theme;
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
    /// The star range's top end when it has no limit: "7+".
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

/// Texts of the filter row.
pub(super) struct FilterView {
    sort: Line,
    group: Line,
    sort_modes: Vec<Line>,
    group_modes: Vec<Line>,
    all: Line,
    stars_top: Line,
    /// "0", "0.5" ... "6.5": the whole range's values, by [`value_index`].
    values: Vec<Line>,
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

fn value_index(value: f32) -> usize {
    (value / STAR_STEP).round().max(0.0) as usize
}

impl FilterView {
    pub(super) fn new(labels: &FilterLabels) -> FilterView {
        let values = (0..=value_index(STAR_MAX))
            .map(|i| {
                let v = i as f32 * STAR_STEP;
                Line::new(&if v.fract() == 0.0 {
                    format!("{v:.0}")
                } else {
                    format!("{v:.1}")
                })
            })
            .collect();
        FilterView {
            sort: Line::new(&labels.sort),
            group: Line::new(&labels.group),
            sort_modes: labels.sort_modes.iter().map(|t| Line::new(t)).collect(),
            group_modes: labels.group_modes.iter().map(|t| Line::new(t)).collect(),
            all: Line::new(&labels.all_beatmaps),
            stars_top: Line::new(&labels.stars_top),
            values,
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
        let size = theme.song_filter_size * layout.scale;
        let face = theme.semibold_face(size);
        for line in [&mut self.sort, &mut self.group] {
            type_setter.lay_out_face(line, theme.regular_face(size));
        }
        for line in self
            .sort_modes
            .iter_mut()
            .chain(&mut self.group_modes)
            .chain(self.values.iter_mut())
            .chain([&mut self.all, &mut self.stars_top])
        {
            type_setter.lay_out_face(line, face);
        }
        let mut probe = Line::new(&super::view::ELLIPSIS.to_string());
        type_setter.lay_out_face(&mut probe, face);
        self.ellipsis = probe.layout.width();
        let pad = theme.song_text_pad * layout.scale;
        self.option_room = (layout.collection.width.max(layout.scale * 220.0) - 2.0 * pad).max(0.0);
        let side = theme.song_filter_size * layout.scale;
        self.box_room = (layout.collection.width - 2.0 * side - 3.0 * pad).max(0.0);
        // The count's note size, the collections' names again for this scale.
        type_setter.lay_out_face(&mut self.count, theme.note_face(layout.scale));
        self.collections_seen = Arc::default();
        self.count_for = None;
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
            type_setter.lay_out_face(&mut self.count, theme.note_face(layout.scale));
            count_changed = true;
        }
        if !Arc::ptr_eq(&self.collections_seen, &snapshot.collections) {
            self.collections_seen = Arc::clone(&snapshot.collections);
            let face = theme.semibold_face(theme.song_filter_size * layout.scale);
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
        count_changed
    }

    pub(super) fn lines(&self) -> impl Iterator<Item = &Line> {
        [
            &self.sort,
            &self.group,
            &self.all,
            &self.stars_top,
            &self.count,
        ]
        .into_iter()
        .chain(&self.sort_modes)
        .chain(&self.group_modes)
        .chain(&self.values)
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

    /// Draws the three boxes and the star range.
    pub(super) fn push_row(
        &self,
        layout: &FilterLayout,
        theme: &Theme,
        snapshot: &FilterSnapshot,
        rect: &mut impl FnMut(&Rect, Color, Look),
        left: &mut impl FnMut(&Line, f32, f32, Color),
        icon: &mut impl FnMut(&Rect, Color, Icon),
    ) {
        let scale = layout.scale;
        let pad = theme.song_text_pad * scale * 0.7;
        let size = theme.song_filter_size * scale;
        let radius = Look::Radius(9.0);
        for menu in [Menu::Sort, Menu::Group, Menu::Collection] {
            let bounds = layout.menu_box(menu);
            let open = snapshot.open.is_some_and(|(m, ..)| m == menu);
            rect(&bounds, theme.song_search_fill, radius);
            if open || snapshot.hover == Some(Part::Menu(menu)) {
                rect(&bounds, theme.row_hover_fill, radius);
            }
            let centre = bounds.y + bounds.height / 2.0;
            let chevron = Rect {
                x: bounds.x + bounds.width - pad - size,
                y: bounds.y,
                width: size,
                height: bounds.height,
            };
            icon(
                &chevron,
                theme.disabled_text,
                if open { Icon::ChevronUp } else { Icon::Chevron },
            );
            let mut x = bounds.x + pad;
            if menu == Menu::Collection {
                let mark = Rect {
                    x,
                    y: bounds.y,
                    width: size,
                    height: bounds.height,
                };
                icon(&mark, theme.disabled_text, Icon::Queue);
                x += size + pad * 0.6;
            }
            let room = chevron.x - pad * 0.6 - x;
            let prefix = match menu {
                Menu::Sort => Some(&self.sort),
                Menu::Group => Some(&self.group),
                Menu::Collection => None,
            };
            let Some(value) = self.chosen(menu, snapshot) else {
                continue;
            };
            // The dim word before the value gives way when the box is too narrow for both.
            if let Some(prefix) = prefix {
                let gap = pad * 0.6;
                if prefix.layout.width() + gap + value.layout.width() <= room {
                    left(prefix, x, centre, theme.disabled_text);
                    x += prefix.layout.width() + gap;
                }
            }
            left(value, x, centre, theme.text);
        }
        // The star range: "★ 0", the track with two handles, "7+".
        let stars = layout.stars;
        rect(&stars, theme.song_search_fill, radius);
        let centre = stars.y + stars.height / 2.0;
        let pad = theme.song_text_pad * scale * 0.7;
        let mark = Rect {
            x: stars.x + pad,
            y: centre - size * 0.35,
            width: size * 0.7,
            height: size * 0.7,
        };
        rect(&mark, theme.disabled_text, Look::Star);
        if let Some(line) = self.values.get(value_index(snapshot.star_min)) {
            left(line, mark.x + mark.width + pad * 0.5, centre, theme.text);
        }
        let top = if snapshot.star_max >= STAR_MAX {
            Some(&self.stars_top)
        } else {
            self.values.get(value_index(snapshot.star_max))
        };
        if let Some(line) = top {
            left(
                line,
                stars.x + stars.width - pad - line.layout.width(),
                centre,
                theme.text,
            );
        }
        let track = Rect {
            y: centre - theme.widget_track_height * scale / 2.0,
            height: theme.widget_track_height * scale,
            ..layout.track
        };
        rect(&track, theme.song_bar_track_fill, Look::Pill);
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
            theme.widget_accent_fill,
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
                theme.text,
                Look::Pill,
            );
        }
    }

    /// Draws the open list over the content: an opaque card with a shadow, the options
    /// within it, the chosen one marked.
    pub(super) fn push_list(
        &self,
        layout: &FilterLayout,
        theme: &Theme,
        snapshot: &FilterSnapshot,
        rect: &mut impl FnMut(&Rect, Color, Look),
        left: &mut impl FnMut(&Line, f32, f32, Color),
    ) {
        let Some((menu, scroll, highlight)) = snapshot.open else {
            return;
        };
        let count = match menu {
            Menu::Sort => SortMode::ALL.len(),
            Menu::Group => GroupMode::ALL.len(),
            Menu::Collection => snapshot.collections.len() + 1,
        };
        let dl: DropdownLayout = layout.dropdown(menu, count, scroll);
        let list = dl.list();
        let card = Color {
            a: 1.0,
            ..theme.widget_popup_fill
        };
        rect(&list, card, Look::Panel);
        let pad = theme.song_text_pad * layout.scale * 0.7;
        let chosen = match menu {
            Menu::Sort => SortMode::ALL.iter().position(|m| *m == snapshot.sort),
            Menu::Group => GroupMode::ALL.iter().position(|m| *m == snapshot.group),
            Menu::Collection => Some(snapshot.collection),
        };
        for index in dl.first()..(dl.first() + dl.visible()).min(count) {
            let row = dl.option(index);
            if index == highlight {
                rect(&row, theme.row_hover_fill, Look::Radius(7.0));
            }
            if let Some(line) = self.option(menu, index) {
                let colour = if Some(index) == chosen {
                    theme.accent
                } else {
                    theme.text
                };
                left(line, row.x + pad, row.y + row.height / 2.0, colour);
            }
        }
    }
}
