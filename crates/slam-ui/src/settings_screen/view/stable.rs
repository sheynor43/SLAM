//! The settings panel in the stable interface's style (ADR-0320): the strip of icons with the
//! open section's bar, the heading and the search over a veil, the sections' titles at the
//! right and the groups' headers with a line down their left, and rows of one line each:
//! checkboxes, inline sliders, dropdowns on a strip and buttons across the column. Every
//! place and colour is a [`crate::theme::StableSettings`] token, the places as measured on
//! stable, the colours the scheme's; the sections, their icons and the groups are stable's
//! ([`SettingsLabels::stable`]). The rows stand where [`SettingsLayout`] puts them, so
//! pointing at them works as in SLAM's.

use super::*;
use crate::settings_screen::{is_page_section, page_index, stable_row_cells};
use crate::widgets::{fill, optical_top};

/// The share of its box the ink of SLAM's magnifier and of its chevron takes: their boxes
/// are grown by it, so that the ink is as big as stable's.
const GLASS_INK: f32 = 0.72;
const CHEVRON_INK: f32 = 0.5;

/// A square `side` across about `centre`.
fn square(centre: [f32; 2], side: f32) -> Rect {
    Rect {
        x: centre[0] - side / 2.0,
        y: centre[1] - side / 2.0,
        width: side,
        height: side,
    }
}

/// The texts of the stable panel, laid out in its faces: only while the theme is stable's,
/// so SLAM's panel spends nothing on them.
pub(super) struct StableLines {
    title: Line,
    subtitle: Line,
    placeholder: Line,
    back: Line,
    /// The colon after the name of a row whose control is on its line.
    colon: Line,
    /// The sections' titles and the groups' headers, in capitals, and the sections' icons.
    sections: Vec<Line>,
    groups: Vec<Line>,
    icons: Vec<icons::Icon>,
    /// Per group: its section's name and its own, the title of its rows in a search; empty
    /// for a group the stable panel does not have, whose SLAM path stands.
    paths: Vec<Line>,
    /// Per row: the text a button or a dropdown shows, in the panel's face; laid out again
    /// when the text changes.
    shown: Vec<Line>,
    /// The face of the rows' texts and the room of a button's or a dropdown's, as laid out.
    face: Face,
    room: f32,
}

impl StableLines {
    pub(super) fn new(labels: &SettingsLabels, rows: usize) -> StableLines {
        let own = &labels.stable;
        let sections = if own.sections.is_empty() {
            &labels.sections
        } else {
            &own.sections
        };
        let icons = if own.icons.is_empty() {
            (0..sections.len()).map(icons::icon).collect()
        } else {
            own.icons.clone()
        };
        let paths = (0..labels.groups.len())
            .map(|group| {
                let section = own
                    .places
                    .iter()
                    .filter(|place| !is_page_section(place.section))
                    .find(|place| usize::from(place.group) == group)
                    .and_then(|place| sections.get(place.section));
                match section {
                    Some(section) => {
                        Line::new(&format!("{section} \u{203a} {}", labels.groups[group]))
                    }
                    None => Line::new(""),
                }
            })
            .collect();
        StableLines {
            icons,
            paths,
            title: Line::new(&labels.title),
            subtitle: Line::new(&labels.subtitle),
            placeholder: Line::new(&labels.search_placeholder),
            back: Line::new(&labels.back),
            colon: Line::new(":"),
            sections: sections
                .iter()
                .map(|s| Line::new(&s.to_uppercase()))
                .collect(),
            groups: labels
                .groups
                .iter()
                .map(|g| Line::new(&g.to_uppercase()))
                .collect(),
            shown: (0..rows)
                .map(|_| Line::with_capacity(DYNAMIC_LABEL_CAPACITY, 1))
                .collect(),
            face: Face {
                size: 0.0,
                weight: 0,
                width: slam_text::NORMAL_WIDTH,
            },
            room: 0.0,
        }
    }

    /// Lays the texts out at `k` pixels per stable pixel; a button's or a dropdown's text
    /// is cut to `room`.
    pub(super) fn lay_out(
        &mut self,
        type_setter: &mut Typesetter,
        theme: &Theme,
        k: f32,
        room: f32,
    ) {
        let m = theme.settings_stable;
        let face = |size: f32| stable_face(theme, size * k);
        type_setter.lay_out_face(&mut self.title, face(m.title_size));
        type_setter.lay_out_face(&mut self.subtitle, face(m.subtitle_size));
        type_setter.lay_out_face(&mut self.placeholder, face(m.search_size));
        type_setter.lay_out_face(&mut self.back, face(m.back_size));
        type_setter.lay_out_face(&mut self.colon, face(m.label_size));
        for line in &mut self.sections {
            type_setter.lay_out_face(line, face(m.section_size));
        }
        self.face = face(m.label_size);
        self.room = room;
        for line in &mut self.shown {
            line.text.clear();
        }
        let group = Face {
            weight: m.group_weight,
            ..face(m.group_size)
        };
        for line in &mut self.groups {
            type_setter.lay_out_face(line, group);
            line.layout
                .track_heading(&line.text, m.group_tracking * m.group_size * k);
        }
    }

    /// Every line, for the glyph requests.
    pub(super) fn all(&self) -> impl Iterator<Item = &Line> {
        [
            &self.title,
            &self.subtitle,
            &self.placeholder,
            &self.back,
            &self.colon,
        ]
        .into_iter()
        .chain(&self.sections)
        .chain(&self.groups)
        .chain(&self.paths)
        .chain(&self.shown)
    }

    /// The groups' paths, to be laid out with SLAM's.
    pub(super) fn paths_mut(&mut self) -> &mut [Line] {
        &mut self.paths
    }

    /// Row `i`'s shown text as `text`, laid out again only when it changed.
    fn shown(&mut self, type_setter: &mut Typesetter, i: usize, text: &str) -> Option<&Line> {
        let line = self.shown.get_mut(i)?;
        if line.text != text {
            line.text.clear();
            line.text.push_str(text);
            type_setter.lay_out_ellipsis(line, self.face, self.room, 1);
        }
        Some(line)
    }
}

/// The stable panel's face at `size` pixels.
fn stable_face(theme: &Theme, size: f32) -> Face {
    Face {
        size,
        weight: theme.settings_stable.weight,
        width: slam_text::NORMAL_WIDTH,
    }
}

/// Draws `line` from `x` with the middle of its capitals on `middle`.
fn push_at(
    text: &mut SpriteBatch,
    line: &Line,
    x: f32,
    middle: f32,
    colour: Color,
    glyphs: &mut GlyphCache,
    theme: &Theme,
) {
    let top = optical_top(&line.layout, middle);
    crate::text::push_text(text, &line.layout, [x, top], colour, glyphs, theme);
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
    shapes.push_shape(&Shape {
        radius: side / 2.0,
        outline: if hollow { stroke.max(1.0) } else { 0.0 },
        ..Shape::new(
            white.texture,
            white.uv,
            [centre[0] - side / 2.0, centre[1] - side / 2.0],
            [side, side],
            colour,
        )
    });
}

impl SettingsView {
    /// The cells row `i` takes in stable's panel, as the screen counts them
    /// ([`stable_row_cells`]); `None` in SLAM's panel and for the rows that keep their height.
    pub(super) fn stable_cells(&self, snapshot: &SettingsSnapshot, i: usize) -> Option<u16> {
        if !self.theme.ui_stable {
            return None;
        }
        let renaming = snapshot.rename.is_some_and(|r| r.row == i);
        stable_row_cells(&snapshot.widgets[i], snapshot.grow[i]).map(|cells| {
            cells
                + if renaming {
                    rename_cells(snapshot.rename_error.is_some())
                } else {
                    0
                }
        })
    }

    /// Lays out the stable panel's own texts, in that style only.
    pub(super) fn lay_out_stable(&mut self) {
        if self.theme.ui_stable {
            let k = self.layout.stable_unit();
            let room = self.layout.inner(0, crate::theme::stable_cells::ROW).width;
            self.stable
                .lay_out(&mut self.type_setter, &self.theme, k, room);
            // The paths of a search's groups, as SLAM's.
            let note = self.theme.note_face(self.layout.scale);
            for line in self.stable.paths_mut() {
                self.type_setter.lay_out_face(line, note);
            }
        }
    }

    /// The stable panel's lines, for the glyph requests.
    pub(super) fn stable_lines(&self) -> impl Iterator<Item = &Line> {
        self.stable.all()
    }

    /// The face of the rows' names: stable's size in its panel, SLAM's caption otherwise.
    pub(super) fn label_face(&self, scale: f32) -> Face {
        if self.theme.ui_stable {
            let size = self.theme.settings_stable.label_size * self.layout.stable_unit();
            stable_face(&self.theme, size)
        } else {
            self.theme.caption_face(scale)
        }
    }

    /// The panel as stable's (see [`SettingsView::push_with_strip`]): the chrome under the
    /// list, the list clipped to the panel beside the strip, then the open dropdown, the
    /// pinned search and the back button over it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_stable(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        width: f32,
        height: f32,
        snapshot: &SettingsSnapshot,
        layout: &SettingsLayout,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
        artwork: &mut dyn FnMut(&mut ShapeBatch, &StripPlacement),
    ) -> PanelLayers {
        let theme = self.theme;
        let m = theme.settings_stable;
        let k = layout.stable_unit();
        let pointer = snapshot.pointer;
        let ink = |alpha: f32| faded(theme.text, opacity * alpha);
        // The strip and its icons; the open section's bar at the strip's edge.
        fill(shapes, white, &layout.strip, faded(m.strip_fill, opacity));
        let icon = m.icon * k;
        for i in 0..self.stable.icons.len().min(MAX_SECTIONS) {
            let tab = layout.tabs[i];
            let middle = tab.y + tab.height / 2.0;
            let current = i == snapshot.section;
            let mut alpha = if current || tab.contains(pointer[0], pointer[1]) {
                1.0
            } else {
                m.icon_idle
            };
            if snapshot.searching && snapshot.section_counts[i] == 0 {
                alpha *= EMPTY_TAB_ALPHA;
            }
            let square = Rect {
                x: layout.strip.x + m.icon_x * k - icon / 2.0,
                y: middle - icon / 2.0,
                width: icon,
                height: icon,
            };
            icons::push_icon(
                text,
                glyphs,
                &square,
                1.0,
                ink(alpha),
                self.stable.icons[i],
                &theme,
            );
            if current {
                let bar = Rect {
                    x: layout.strip.x + m.tab_bar_x * k,
                    y: middle - m.tab_bar_height * k / 2.0,
                    width: (m.strip - m.tab_bar_x) * k,
                    height: m.tab_bar_height * k,
                };
                fill(shapes, white, &bar, faded(m.tab_bar, opacity));
            }
        }
        // The heading, centred over the panel, scrolls away with the list; a page shows its
        // own title and path.
        let centre = layout.strip.x + m.head_x * k;
        let up = layout.head_scroll();
        let (title, subtitle) = if snapshot.page {
            let [title, path, _] = &self.keys.pages[page_index(snapshot.page_section)];
            (title, path)
        } else {
            (&self.stable.title, &self.stable.subtitle)
        };
        for (line, middle, colour) in [
            (title, m.title_middle, theme.text),
            (subtitle, m.subtitle_middle, m.subtitle),
        ] {
            let middle = middle * k - up;
            if middle + line.layout.height() > 0.0 {
                let x = centre - line.layout.width() / 2.0;
                push_at(
                    text,
                    line,
                    x,
                    middle,
                    faded(colour, opacity),
                    glyphs,
                    &theme,
                );
            }
        }
        if let Some(conflict) = snapshot.conflict {
            self.prepare_dialog_key(conflict.key);
            self.push_conflict(shapes, text, glyphs, layout, &conflict, opacity, white);
            let end = (shapes.len() as u32, text.len() as u32);
            return PanelLayers {
                list: end,
                over: end,
                clip: Rect::default(),
            };
        }
        let list_from = (shapes.len() as u32, text.len() as u32);
        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width,
            height,
        };
        let out = self.push_list(
            shapes, text, glyphs, white, layout, snapshot, opacity, now_ns, false, &screen, artwork,
        );
        let over = (shapes.len() as u32, text.len() as u32);
        let side = layout.strip.x + layout.strip.width;
        let clip = Rect {
            x: side,
            y: 0.0,
            width: (self.layout.width() - self.layout.strip.width).max(0.0),
            height,
        };
        if let Some(i) = out.open_row {
            self.push_open_list(
                shapes, text, glyphs, layout, snapshot, i, opacity, white, now_ns,
            );
        }
        // The search over the rows that pass under it at the top.
        let search = layout.search();
        let glass = square(
            [
                layout.strip.x + (m.search_x + m.search_glass / 2.0) * k,
                search.y + search.height / 2.0,
            ],
            m.search_glass * k / GLASS_INK,
        );
        icons::push_icon(
            text,
            glyphs,
            &glass,
            1.0,
            ink(1.0),
            icons::Icon::Search,
            &theme,
        );
        let window = layout.search_text();
        let middle = search.y + search.height / 2.0;
        if snapshot.search.is_empty() {
            let placeholder = if snapshot.page {
                &self.keys.pages[page_index(snapshot.page_section)][2]
            } else {
                &self.stable.placeholder
            };
            push_at(
                text,
                placeholder,
                window.x,
                middle,
                ink(1.0),
                glyphs,
                &theme,
            );
        }
        let caret_alpha = self
            .search_type
            .caret_alpha(now_ns, &theme, !snapshot.search.is_empty());
        let line_y = middle - self.search.line.layout.height() / 2.0;
        self.search.push(
            shapes,
            text,
            glyphs,
            white,
            &theme,
            &window,
            line_y,
            snapshot.search_scroll,
            &snapshot.search_sel,
            ink(1.0),
            Some(caret_alpha),
            opacity,
            layout.scale,
        );
        if snapshot.searching {
            let clear = layout.search_clear();
            let hover = clear.contains(pointer[0], pointer[1]);
            let alpha = if hover { 1.0 } else { m.icon_idle };
            push_at(
                text,
                &self.clear_mark,
                clear.x + (clear.width - self.clear_mark.layout.width()) / 2.0,
                middle,
                ink(alpha),
                glyphs,
                &theme,
            );
        }
        // The back button at the bottom left.
        let back = layout.stable_back();
        fill(shapes, white, &back, faded(m.back, opacity));
        let icon = m.back_icon * k;
        let disc = [back.x + m.back_icon_x * k, back.y + back.height / 2.0];
        push_ring(shapes, white, disc, icon, 0.0, ink(1.0), false);
        let chevron = Rect {
            x: disc[0] - icon / 2.0,
            y: disc[1] - icon / 2.0,
            width: icon,
            height: icon,
        };
        icons::push_icon(
            text,
            glyphs,
            &chevron,
            0.7,
            faded(m.back, opacity),
            icons::Icon::ChevronLeft,
            &theme,
        );
        push_at(
            text,
            &self.stable.back,
            disc[0] + icon / 2.0 + m.search_gap * k,
            disc[1],
            ink(1.0),
            glyphs,
            &theme,
        );
        PanelLayers {
            list: list_from,
            over,
            clip,
        }
    }

    /// The title of `section`, whose header is at `slot`: capitals in light blue at the
    /// column's right.
    pub(super) fn push_stable_section(
        &self,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &SettingsLayout,
        slot: usize,
        section: usize,
        opacity: f32,
    ) {
        let Some(line) = self.stable.sections.get(section) else {
            return;
        };
        let rect = layout.stable_section(slot);
        let colour = faded(self.theme.settings_stable.section, opacity);
        push_at(
            text,
            line,
            rect.x + rect.width - line.layout.width(),
            rect.y + rect.height / 2.0,
            colour,
            glyphs,
            &self.theme,
        );
    }

    /// The header of the group from the row at `first` (its header `head` cells over it) to
    /// row `last` at `slot`, `cells` high, and the line down its left.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_stable_group(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        white: AtlasRegion,
        layout: &SettingsLayout,
        snapshot: &SettingsSnapshot,
        first: usize,
        head: u16,
        last: usize,
        slot: usize,
        cells: u16,
        opacity: f32,
    ) {
        let m = self.theme.settings_stable;
        let line = layout.stable_group_line(first, head, slot, cells);
        fill(shapes, white, &line, faded(m.group_line_colour, opacity));
        if head == 0 {
            return;
        }
        let title = layout.group_title(first);
        let middle = title.y + title.height / 2.0;
        let group = usize::from(snapshot.groups[last]);
        let (line, colour) = if snapshot.searching {
            let own = self.stable.paths.get(group).filter(|l| !l.text.is_empty());
            (own.or(self.path_lines.get(group)), self.theme.disabled_text)
        } else {
            (self.stable.groups.get(group), self.theme.text)
        };
        if let Some(line) = line {
            push_at(
                text,
                line,
                title.x,
                middle,
                faded(colour, opacity),
                glyphs,
                &self.theme,
            );
        }
    }

    /// Row `i` at `slot` (`cells` high) as stable draws it, with its band while pointed at
    /// (`hover`, 0 to 1) and its bar when changed. Returns whether it is one stable has a
    /// look for; the others are drawn as in SLAM's panel, at the places stable's grid gives.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_stable_row(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        white: AtlasRegion,
        layout: &SettingsLayout,
        snapshot: &SettingsSnapshot,
        i: usize,
        (slot, cells): (usize, u16),
        opacity: f32,
        hover: f32,
        open_row: &mut Option<usize>,
    ) -> bool {
        let theme = self.theme;
        let m = theme.settings_stable;
        let k = layout.stable_unit();
        let row = layout.row_cells(slot, cells);
        let middle = row.y + row.height / 2.0;
        if hover > 0.0 {
            let band = Rect {
                x: layout.strip.x + layout.strip.width,
                width: (m.panel - m.strip) * k,
                ..row
            };
            fill(shapes, white, &band, faded(m.hover, opacity * hover));
        }
        if snapshot.changed[i] {
            let bar = layout.stable_changed(slot, cells);
            shapes.push_shape(&Shape {
                gradient: Some(Gradient::Horizontal(faded(m.changed, 0.0))),
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [bar.x, bar.y],
                    [bar.width, bar.height],
                    faded(m.changed, opacity),
                )
            });
        }
        let disabled = snapshot.disabled[i];
        let name_colour = faded(
            if disabled {
                theme.disabled_text
            } else {
                theme.text
            },
            opacity,
        );
        let dim = if disabled { DISABLED_OPACITY } else { 1.0 };
        let line = layout.label(slot);
        // The name, and the colon after it where the control follows on the line.
        let push_name = |text: &mut SpriteBatch, glyphs: &mut GlyphCache, x: f32, colon: bool| {
            let name = &self.labels[i];
            push_at(text, name, x, middle, name_colour, glyphs, &theme);
            if colon {
                let after = x + name.layout.width();
                push_at(
                    text,
                    &self.stable.colon,
                    after,
                    middle,
                    name_colour,
                    glyphs,
                    &theme,
                );
            }
        };
        match (&mut self.views[i], &snapshot.widgets[i]) {
            (RowView::Toggle(_), RowWidget::Toggle(toggle)) => {
                let (centre, side) = layout.stable_ring(slot);
                let on = toggle.value();
                let colour = if on { m.accent } else { m.ring_off };
                push_ring(
                    shapes,
                    white,
                    centre,
                    side,
                    m.stroke * k,
                    faded(colour, opacity * dim),
                    !on,
                );
                push_name(text, glyphs, layout.strip.x + m.check_label_x * k, false);
                true
            }
            (RowView::Slider(_), RowWidget::Slider(slider)) => {
                push_name(text, glyphs, line.x, true);
                let bounds = layout.slider(slot, snapshot.grow[i]);
                let track = bounds.track;
                let knob = m.knob * k;
                let at = track.x + track.width * slider.fraction().clamp(0.0, 1.0);
                let (from, to) = (bounds.hit.x, bounds.hit.x + bounds.hit.width);
                let accent = faded(m.accent, opacity * dim);
                let before = Rect {
                    x: from,
                    width: (at - knob / 2.0 - from).max(0.0),
                    ..track
                };
                let after = Rect {
                    x: at + knob / 2.0,
                    width: (to - at - knob / 2.0).max(0.0),
                    ..track
                };
                fill(shapes, white, &before, accent);
                fill(
                    shapes,
                    white,
                    &after,
                    faded(m.accent, opacity * dim * m.slider_rest),
                );
                push_ring(
                    shapes,
                    white,
                    [at, track.y + track.height / 2.0],
                    knob,
                    m.stroke * k,
                    accent,
                    true,
                );
                true
            }
            (RowView::Dropdown(_), RowWidget::Dropdown(_))
                if snapshot.rename.is_some_and(|r| r.row == i) =>
            {
                false
            }
            (RowView::Dropdown(view), RowWidget::Dropdown(dropdown)) => {
                let grow = snapshot.grow[i];
                let bounds = layout.dropdown_at_g(slot, dropdown.count(), grow);
                fill(
                    shapes,
                    white,
                    &bounds.bounds,
                    faded(m.strip_colour, opacity),
                );
                push_name(text, glyphs, line.x, true);
                let value = layout.widget_g(slot, grow);
                let shown = view
                    .shown_line(dropdown.selected(), &bounds)
                    .map(|line| line.text.as_str())
                    .and_then(|option| self.stable.shown(&mut self.type_setter, i, option));
                if let Some(shown) = shown {
                    push_at(text, shown, value.x, middle, name_colour, glyphs, &theme);
                }
                let chevron = square(
                    [
                        layout.strip.x + (m.chevron_right - m.chevron / 2.0) * k,
                        middle,
                    ],
                    m.chevron * k / CHEVRON_INK,
                );
                icons::push_icon(
                    text,
                    glyphs,
                    &chevron,
                    1.0,
                    name_colour,
                    icons::Icon::Chevron,
                    &theme,
                );
                if dropdown.is_open() || view.is_showing() {
                    // Its list is drawn in the layer over the rows.
                    *open_row = Some(i);
                }
                true
            }
            (RowView::Note, _) => {
                let name = &self.labels[i];
                if name.layout.lines().len() > 1 {
                    push_left(text, name, &line, 0.0, name_colour, glyphs, &theme);
                } else {
                    push_name(text, glyphs, line.x, false);
                }
                true
            }
            (RowView::Action(view), widget) => {
                let bounds =
                    ButtonLayout::new(layout.button_g(slot, snapshot.grow[i]), layout.scale);
                let fill_colour = match widget {
                    RowWidget::Primary => m.button_primary,
                    RowWidget::Hold(_) => m.button_danger,
                    _ => m.button,
                };
                fill(
                    shapes,
                    white,
                    &bounds.bounds,
                    faded(fill_colour, opacity * dim),
                );
                view.set_theme(&theme);
                view.fit(&bounds);
                let Some(label) =
                    self.stable
                        .shown(&mut self.type_setter, i, &view.label_line().text)
                else {
                    return true;
                };
                let rect = bounds.bounds;
                push_at(
                    text,
                    label,
                    rect.x + (rect.width - label.layout.width()) / 2.0,
                    rect.y + rect.height / 2.0,
                    name_colour,
                    glyphs,
                    &theme,
                );
                true
            }
            (RowView::Nav(nav), _) => {
                let rect = layout.button(slot);
                fill(shapes, white, &rect, faded(m.button, opacity * dim));
                let Some(title) = self.stable.shown(&mut self.type_setter, i, &nav.title.text)
                else {
                    return true;
                };
                push_at(
                    text,
                    title,
                    rect.x + (rect.width - title.layout.width()) / 2.0,
                    rect.y + rect.height / 2.0,
                    name_colour,
                    glyphs,
                    &theme,
                );
                true
            }
            _ => false,
        }
    }
}
