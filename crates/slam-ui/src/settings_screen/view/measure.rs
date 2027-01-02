//! Measuring the texts and laying them out: what wraps, what gets a shorter hint and how
//! tall the rows are.

use super::*;

/// The texts of one row, already localised.
#[derive(Clone, Debug, Default)]
pub struct RowLabels {
    pub label: String,
    /// The unit shown after a slider's value, with its leading space if any.
    pub unit: String,
    /// The texts of a dropdown's options.
    pub options: Vec<String>,
    /// What a dropdown's options say besides their names; empty for a plain list.
    pub notes: crate::widgets::OptionNotes,
    /// The text on a button row's button.
    pub button: String,
    /// The button row shows the screen's value text ([`SettingsScreen::set_value_text`])
    /// instead of `button`, which then is the placeholder for an empty value. At most one
    /// row of a screen does.
    pub shows_value: bool,
    /// A slider shows its value without trailing zeros (`0.##`).
    pub trim_zeros: bool,
    /// A slider shows this instead of its value at zero; empty shows the number.
    pub zero_text: String,
    /// A number field's lines while it is typed into ([`crate::settings_screen::RowKind::Field`]).
    pub field: super::FieldTexts,
    /// A note on the row, shown while [`SettingsScreen::set_hint`] says so: in the room of
    /// a slider (which is then not drawn), beside a toggle. Lines are split by `\n`, at
    /// most [`MAX_HINT_LINES`]; each must fit the widget column on one line.
    pub hint: String,
    /// The row's name can be replaced at runtime ([`SettingsScreen::set_dynamic_labels`]);
    /// the view reserves room for it up front.
    pub dynamic_label: bool,
    /// The icon of a button or tile row.
    pub icon: Option<ButtonIcon>,
    /// The icons of the buttons of a row of buttons ([`RowKind::MiniButtons`]), by button.
    pub icons: Vec<Option<ButtonIcon>>,
    /// A button row's content is centred (its external mark after the text) instead of at
    /// the left.
    pub centred: bool,
    /// A button that opens something outside the game: it ends in an arrow.
    pub external: bool,
    /// The short line under a tile's title.
    pub subtitle: String,
    /// A dropdown row whose list is a searchable popup ([`SettingsScreen::set_picker`]):
    /// the texts of the popup around the options.
    pub picker: Option<PickerLabels>,
}

/// The screen's localised texts, already formatted.
#[derive(Clone, Debug, Default)]
pub struct SettingsLabels {
    pub toolbar_icon_hint: String,
    pub toolbar_pin_names: Vec<(usize, String)>,
    /// The screen's title, and the line under it.
    pub title: String,
    pub subtitle: String,
    /// The group names, indexed by [`RowSpec::group`]; the view shows them in capitals.
    pub groups: Vec<String>,
    /// The character on a help mark ("?").
    pub help_mark: String,
    /// Shown in the empty search box (ADR-0095).
    pub search_placeholder: String,
    /// Shown instead of rows when nothing matches the search.
    pub no_results: String,
    /// Section names, in section order.
    pub sections: Vec<String>,
    /// One entry per row, in row order.
    pub rows: Vec<RowLabels>,
    /// The badge of a row that needs a restart.
    pub restart: String,
    /// The results counter of a search, by the number of results (index 0 to
    /// [`MAX_ROWS`]; a count past the end shows the last): "6 results", in the right plural.
    pub results: Vec<String>,
    /// The key hints under the search box while a query is typed: a key and what it does,
    /// three times over ("↑↓", "move", "Enter", "edit", "Esc", "clear").
    pub search_hints: Vec<String>,
    /// The key hints under a rename field: a key and what it does, twice over ("Enter",
    /// "save", "Esc", "cancel").
    pub rename_hints: Vec<String>,
    pub keys: KeyLabels,
    /// The back button of the stable interface's panel (ADR-0320).
    pub back: String,
    /// The sections of the stable interface's panel.
    pub stable: StableLabels,
}

/// The sections of the stable interface's panel, which has its own (ADR-0320): their names
/// and icons in its order, and where each row stands in it, as the screen is told
/// ([`crate::settings_screen::SettingsScreen::set_stable_places`]). Empty, that panel shows
/// SLAM's sections with SLAM's icons.
#[derive(Clone, Debug, Default)]
pub struct StableLabels {
    pub sections: Vec<String>,
    pub icons: Vec<icons::Icon>,
    pub places: Vec<StablePlace>,
}

/// The cells a row of `view` takes with its hint `hinted` (as [`crate::settings_screen::row_cells`]).
pub(super) fn view_cells(view: &RowView, hinted: bool, short: bool) -> u16 {
    match view {
        RowView::Note | RowView::Preview => NOTE_CELLS,
        RowView::Strip => STRIP_CELLS,
        RowView::Nav(_) => NAV_CELLS,
        RowView::Bind if hinted => TOGGLE_HINT_CELLS,
        RowView::Bind => TOGGLE_CELLS,
        RowView::Status(_) => NOTE_CELLS,
        RowView::Action(_) => BUTTON_CELLS,
        RowView::SkinActions(_) => SKIN_ACTIONS_CELLS,
        RowView::Tile(_) => TILE_CELLS,
        RowView::Tablet(t) => t.cells,
        RowView::Segmented(v) if v.is_bare() => crate::settings_screen::SEGMENT_BARE_CELLS,
        RowView::Field(_) => crate::settings_screen::FIELD_ROW_CELLS,
        RowView::Slider(_) if !hinted => crate::settings_screen::SLIDER_CELLS,
        RowView::Slider(_) => crate::settings_screen::SLIDER_HINT_CELLS,
        RowView::Toggle(_) if hinted && short => TOGGLE_SHORT_HINT_CELLS,
        RowView::Toggle(_) if hinted => TOGGLE_HINT_CELLS,
        RowView::Toggle(_) => TOGGLE_CELLS,
        _ if hinted => FIELD_HINT_CELLS,
        _ => FIELD_CELLS,
    }
}

/// For each of `hints` (the hint texts of toggle rows, `\n` between lines) whether it is a
/// single line as the panel lays it out under `layout` (the panel's, made with the theme
/// from [`Theme::settings`]): a toggle's row is then shorter ([`SettingsScreen::set_short_hint`]).
/// Allocates: call it when the panel opens, not per frame.
pub fn short_hints(
    registry: Arc<FontRegistry>,
    layout: &SettingsLayout,
    hints: &[&str],
) -> Vec<bool> {
    let theme = layout.theme;
    let mut type_setter = Typesetter::new(registry, theme.font_weight);
    let room = (layout.inner(0, TOGGLE_HINT_CELLS).width
        - (theme.widget_toggle_width + theme.widget_pad) * layout.scale)
        .max(0.0);
    let note = theme.note_face(layout.scale);
    hints
        .iter()
        .map(|hint| {
            let mut count = 0;
            for text in hint.lines().take(MAX_HINT_LINES) {
                let mut line = Line::new(text);
                type_setter.lay_out_ellipsis(&mut line, note, room, TOGGLE_HINT_LINES);
                count += line.layout.lines().len();
            }
            count == 1
        })
        .collect()
}

/// What a row's widget holds, as one number: it differs after the row's value changed.
pub(super) fn value_key(widget: &RowWidget) -> u64 {
    match widget {
        RowWidget::Toggle(toggle) => u64::from(toggle.value()),
        RowWidget::Slider(slider) => slider.value().to_bits(),
        RowWidget::Dropdown(dropdown) => dropdown.selected() as u64,
        RowWidget::Segmented(segmented) => segmented.selected() as u64,
        RowWidget::Numbers(n) if n.is_field() => u64::from(n.values[0].to_bits()),
        _ => 0,
    }
}

/// Whether a row's name wraps to a second line (ADR-0210): the rows with a name over or
/// beside a control. The others cut theirs.
pub(super) fn wraps(view: &RowView) -> bool {
    matches!(
        view,
        RowView::Toggle(_)
            | RowView::Slider(_)
            | RowView::Dropdown(_)
            | RowView::Segmented(_)
            | RowView::Key
    )
}

/// The width in cells of a preset chip showing `text` in the panel as laid out under `layout`
/// (the panel's, made with the theme from [`Theme::settings`]), with room for the add
/// chip's icon when `with_icon`: what [`SettingsScreen::set_chip_width`] takes. Allocates:
/// call it when the chips' names change.
pub fn measure_chip(
    registry: Arc<FontRegistry>,
    layout: &SettingsLayout,
    text: &str,
    with_icon: bool,
) -> f32 {
    let theme = layout.theme;
    let mut type_setter = Typesetter::new(registry, theme.font_weight);
    let mut line = Line::new(text);
    let cell = layout.cell();
    // As the mockup's preset chip: 14 px text, 14 px at each side, 36 px high.
    let face = theme.value_face(layout.scale);
    type_setter.lay_out_face(&mut line, face);
    let icon = if with_icon {
        super::super::tablet::CHIP_PLUS + super::super::tablet::CHIP_PLUS_GAP
    } else {
        0.0
    };
    line.layout.width() / cell + icon + 2.0 * super::super::tablet::CHIP_PAD
}

/// How many cells each of the `rows` grows by in the panel as laid out under `layout` (the
/// panel's, made with the theme from [`Theme::settings`]), because its name wraps to a second
/// line, its dropdown's longest option does, or its toggle's hint takes more than two lines
/// ([`SettingsScreen::set_grow`]). The application measures it as the panel opens, as
/// [`short_hints`]; the room of each text is as [`SettingsView`] cuts them to. Allocates:
/// call it when the panel opens, not per frame.
pub fn measure_rows(
    registry: Arc<FontRegistry>,
    layout: &SettingsLayout,
    rows: &[RowSpec],
    labels: &SettingsLabels,
) -> Vec<Grow> {
    let theme = layout.theme;
    let scale = layout.scale;
    let mut type_setter = Typesetter::new(Arc::clone(&registry), theme.font_weight);
    let (caption, note) = (theme.caption_face(scale), theme.note_face(scale));
    let pad = theme.widget_pad * scale;
    let gap = pad / 2.0;
    let inner = layout.inner(0, FIELD_CELLS).width;
    let toggle_room = (theme.widget_toggle_width + theme.widget_pad) * scale;
    let badge = BadgeView::new(
        Arc::clone(&registry),
        theme,
        BadgeKind::Restart,
        &labels.restart,
    )
    .size(scale)[0];
    let lines_of = |type_setter: &mut Typesetter, text: &str, face, room: f32, max: u32| {
        let mut line = Line::new(text);
        type_setter.lay_out_ellipsis(&mut line, face, room.max(0.0), max);
        line.layout.lines().len()
    };
    rows.iter()
        .zip(&labels.rows)
        .map(|(spec, row)| {
            if matches!(spec.kind, RowKind::SkinActions) {
                return SkinActionsView::measure(Arc::clone(&registry), layout, row);
            }
            if layout.is_stable() {
                return stable_grow(&mut type_setter, layout, spec, row);
            }
            if matches!(spec.kind, RowKind::Hold) {
                let text = if row.button.is_empty() {
                    &row.label
                } else {
                    &row.button
                };
                let button = ButtonView::new(Arc::clone(&registry), theme, text, row.icon);
                let mut button = if row.centred {
                    button.centred(row.external)
                } else {
                    button.left_aligned(row.external)
                }
                .with_wrap();
                let bounds = layout.button(0);
                button.fit(&ButtonLayout::new(bounds, scale));
                let extra = (button.label_height() + 2.0 * scale - bounds.height).max(0.0);
                return Grow {
                    value: (extra / layout.cell().max(f32::EPSILON)).ceil() as u8,
                    ..Grow::default()
                };
            }
            if matches!(spec.kind, RowKind::Note) {
                let mut line = Line::new(&row.label);
                type_setter.lay_out_wrapped(&mut line, caption, inner);
                let extra = (line.layout.height() - f32::from(NOTE_CELLS) * layout.cell()).max(0.0);
                return Grow {
                    label: (extra / layout.cell().max(f32::EPSILON)).ceil() as u8,
                    ..Grow::default()
                };
            }
            if matches!(spec.kind, RowKind::Field { .. }) {
                let lines = lines_of(&mut type_setter, &row.field.error, note, inner, 3);
                return Grow {
                    hint: (lines.saturating_sub(1) as u8) * LINE_CELLS,
                    ..Grow::default()
                };
            }
            let toggle = matches!(spec.kind, RowKind::Toggle { .. });
            let field = matches!(
                spec.kind,
                RowKind::Toggle { .. }
                    | RowKind::Slider { .. }
                    | RowKind::Dropdown { .. }
                    | RowKind::Segmented { .. }
                    | RowKind::Key { .. }
            );
            if !field || row.dynamic_label {
                return Grow::default();
            }
            let mut room = if toggle { inner - toggle_room } else { inner };
            if spec.restart_required {
                room -= badge + gap;
            }
            if !toggle && !row.hint.is_empty() {
                room -= theme.tooltip_mark_size * scale + gap;
            }
            room -= theme.changed_dot_size * scale + gap;
            room -= layout.reset_reserve(toggle);
            let label = lines_of(&mut type_setter, &row.label, caption, room, MAX_WRAP_LINES);
            let mut grow = Grow {
                label: (label.saturating_sub(1) as u8) * LINE_CELLS,
                ..Grow::default()
            };
            if matches!(spec.kind, RowKind::Slider { .. }) {
                let lines = lines_of(&mut type_setter, &row.hint, note, inner, SLIDER_HINT_LINES);
                grow.hint = (lines.saturating_sub(1) as u8) * LINE_CELLS;
                if !row.zero_text.is_empty() && layout.cell() > 0.0 {
                    let mut value = Line::new(&row.zero_text);
                    type_setter.lay_out_face(&mut value, theme.value_face(scale));
                    let width = value.layout.width() + 2.0 * pad;
                    let extra = (width - theme.widget_value_width * scale).max(0.0);
                    grow.value_width = (extra / layout.cell()).ceil() as u8;
                }
            }
            if matches!(spec.kind, RowKind::Dropdown { .. }) && !row.notes.is_empty() {
                let (lines, _) = crate::widgets::dropdown_notes::measure(
                    Arc::clone(&registry),
                    &theme,
                    &row.options,
                    &row.notes,
                    inner,
                    scale,
                );
                grow.notes = lines;
            }
            if toggle {
                let room = inner - toggle_room;
                let total: usize = row
                    .hint
                    .lines()
                    .take(MAX_HINT_LINES)
                    .map(|text| lines_of(&mut type_setter, text, note, room, TOGGLE_HINT_LINES))
                    .sum();
                grow.hint = (total.saturating_sub(2) as u8) * LINE_CELLS;
            }
            grow
        })
        .collect()
}

/// [`measure_rows`] in the stable interface's panel (ADR-0320): the cells a note's text
/// wraps to past its row, and the cells the name of a row with its control on its line
/// takes, with its colon (as [`SettingsView`] cuts it); nothing else grows there.
fn stable_grow(
    type_setter: &mut Typesetter,
    layout: &SettingsLayout,
    spec: &RowSpec,
    row: &RowLabels,
) -> Grow {
    use crate::theme::stable_cells::ROW;
    let theme = layout.theme;
    let m = theme.settings_stable;
    let cell = layout.cell().max(f32::EPSILON);
    let face = Face {
        size: m.label_size * layout.stable_unit(),
        ..theme.caption_face(layout.scale)
    };
    let inner = layout.inner(0, ROW).width;
    match spec.kind {
        RowKind::Note => {
            let mut line = Line::new(&row.label);
            type_setter.lay_out_wrapped(&mut line, face, inner);
            let extra = (line.layout.height() - f32::from(ROW) * cell).max(0.0);
            Grow {
                label: (extra / cell).ceil() as u8,
                ..Grow::default()
            }
        }
        RowKind::Slider { .. }
        | RowKind::Dropdown { .. }
        | RowKind::Segmented { .. }
        | RowKind::Key { .. } => {
            let mut name = Line::new(&row.label);
            type_setter.lay_out_ellipsis(&mut name, face, inner * m.name_share, 1);
            let mut colon = Line::new(":");
            type_setter.lay_out_face(&mut colon, face);
            let width = name.layout.width() + colon.layout.width();
            Grow {
                inline: (width / cell).ceil().min(f32::from(u8::MAX)) as u8,
                ..Grow::default()
            }
        }
        _ => Grow::default(),
    }
}

/// Per row: the cells a dropdown's box grows by when each of its options is the one shown
/// ([`SettingsScreen::set_option_grows`]); an option that fits one line adds none, so
/// dropdowns with short values are all as tall as each other whatever their longest option.
/// Rows that are not dropdowns have an empty list. Allocates: call it as the panel opens.
pub fn measure_options(
    registry: Arc<FontRegistry>,
    layout: &SettingsLayout,
    rows: &[RowSpec],
    labels: &SettingsLabels,
) -> Vec<Arc<[u8]>> {
    let theme = layout.theme;
    let scale = layout.scale;
    let mut type_setter = Typesetter::new(Arc::clone(&registry), theme.font_weight);
    let caption = theme.caption_face(scale);
    let pad = theme.widget_pad * scale;
    let inner = layout.inner(0, FIELD_CELLS).width;
    let room = (inner - 2.0 * pad - theme.caption_size * scale * 1.3).max(0.0);
    rows.iter()
        .zip(&labels.rows)
        .map(|(spec, row)| {
            if !matches!(spec.kind, RowKind::Dropdown { .. }) {
                return Arc::from([]);
            }
            if !row.notes.is_empty() {
                let (_, boxed) = crate::widgets::dropdown_notes::measure(
                    Arc::clone(&registry),
                    &theme,
                    &row.options,
                    &row.notes,
                    inner,
                    scale,
                );
                return boxed
                    .iter()
                    .take(row.options.len())
                    .map(|lines| (lines - 1) * LINE_CELLS)
                    .collect();
            }
            row.options
                .iter()
                .map(|option| {
                    let mut line = Line::new(option);
                    type_setter.lay_out_ellipsis(&mut line, caption, room, MAX_WRAP_LINES);
                    (line.layout.lines().len().max(1) as u8 - 1) * LINE_CELLS
                })
                .collect()
        })
        .collect()
}

/// The text a row's name line starts with: a nav row's is its summary.
pub(super) fn row_text<'a>(rows: &[RowSpec], labels: &'a SettingsLabels, i: usize) -> &'a str {
    let Some(row) = labels.rows.get(i) else {
        return "";
    };
    if rows.get(i).is_some_and(|r| is_nav(r.kind)) {
        &row.subtitle
    } else {
        &row.label
    }
}

/// Whether row `i`'s name line takes runtime texts: the rows that ask for it, and the nav
/// row's summary.
pub(super) fn is_dynamic(rows: &[RowSpec], labels: &SettingsLabels, i: usize) -> bool {
    labels.rows.get(i).is_some_and(|r| r.dynamic_label)
        || rows.get(i).is_some_and(|r| is_nav(r.kind))
}

/// Whether `kind` opens a page.
pub(super) fn is_nav(kind: RowKind) -> bool {
    matches!(kind, RowKind::Nav | RowKind::NavTo { .. })
}

/// Decimals a slider with this `step` shows.
pub(super) fn decimals(step: f64) -> usize {
    let mut decimals = 0;
    let mut scaled = step;
    while decimals < 6 && (scaled - scaled.round()).abs() > 1e-9 {
        scaled *= 10.0;
        decimals += 1;
    }
    decimals
}

impl SettingsView {
    pub(crate) fn label_extent(&self, row: usize) -> Option<[f32; 2]> {
        let line = self.labels.get(row)?;
        Some([line.layout.width(), line.layout.height()])
    }

    /// The heights of row `row`'s name as the panel and as the toolbar's popup lay it out.
    #[cfg(test)]
    pub(crate) fn label_heights(&self, row: usize) -> Option<(f32, f32)> {
        Some((
            self.labels.get(row)?.layout.height(),
            self.popup_labels.get(row)?.layout.height(),
        ))
    }

    #[cfg(test)]
    pub(crate) fn label_lines(&self, row: usize) -> impl Iterator<Item = &str> {
        let line = &self.labels[row];
        line.layout
            .lines()
            .iter()
            .map(|l| &line.text[l.text.clone()])
    }

    /// The width of line `line` of row `row`'s hint as laid out, if it exists.
    pub fn hint_width(&self, row: usize, line: usize) -> Option<f32> {
        self.hints
            .get(row)
            .and_then(|lines| lines.get(line))
            .map(|line| line.layout.width())
    }

    pub(super) fn lay_out(&mut self) {
        let Frame { width, height } = self.frame;
        self.layout = SettingsLayout::new(width, height, &self.theme);
        let scale = self.layout.scale;
        let editor_width = self.layout.inner(0, STRIP_CELLS).width;
        self.toolbar_editor
            .lay_out(&mut self.type_setter, &self.theme, scale, editor_width);

        let pin_scale = scale * crate::toolbar::PIN_DESIGN_UNIT / SETTINGS_SCALE;
        let bar_scale = pin_scale * crate::toolbar::bar_height_ratio(&self.theme);
        for (_, line) in &mut self.pin_names {
            self.type_setter.lay_out_ellipsis(
                line,
                self.theme.semibold_face(pins::CHIP * bar_scale),
                104.0 * bar_scale,
                1,
            );
        }
        for line in &mut self.pin_headings {
            self.type_setter.lay_out_ellipsis(
                line,
                self.theme.semibold_face(pins::CARD_TITLE * pin_scale),
                274.0 * pin_scale,
                1,
            );
        }

        let text = self.theme.caption_size * scale;
        // Every text class has one size: a name that does not fit its column is cut with
        // an ellipsis (ADR-0173, ADR-0210).
        let caption = self.label_face(scale);
        for (line, whole) in self.labels.iter_mut().zip(&self.label_texts) {
            line.text.clone_from(whole);
            self.type_setter.lay_out_face(line, caption);
        }
        for line in &mut self.tabs {
            self.type_setter.lay_out(line, text);
        }
        for line in &mut self.headers {
            let face = self
                .theme
                .heading_face(self.theme.section_text_size * scale);
            self.type_setter.lay_out_face(line, face);
        }
        let search_size = self.theme.settings_search_size * scale;
        self.type_setter.lay_out(&mut self.placeholder, search_size);
        self.type_setter.lay_out(&mut self.no_results, text);
        self.type_setter.lay_out_face(
            &mut self.title,
            self.theme
                .heading_face(self.theme.settings_title_size * scale),
        );
        let subtitle = self
            .theme
            .regular_face(self.theme.settings_subtitle_size * scale);
        self.type_setter.lay_out_face(&mut self.subtitle, subtitle);
        let group_face = crate::menu::view::Face {
            weight: crate::theme::typography::CAPS,
            ..self.theme.note_face(scale)
        };
        for line in &mut self.group_lines {
            self.type_setter.lay_out_face(line, group_face);
            line.layout
                .track_heading(&line.text, self.theme.group_tracking * scale);
        }
        let note = self.theme.note_face(scale);
        for line in self
            .path_lines
            .iter_mut()
            .chain(&mut self.hint_keys)
            .chain(&mut self.hint_texts)
            .chain(&mut self.rename_keys)
            .chain(&mut self.rename_texts)
            .chain(&mut self.count_lines)
            .chain([&mut self.counter])
        {
            self.type_setter.lay_out_face(line, note);
        }
        self.type_setter
            .lay_out_face(&mut self.clear_mark, self.theme.heading_face(text));
        self.badge_size = self.badge.size(scale);
        for line in self.keys.all_mut() {
            self.type_setter.lay_out(line, text);
        }
        // The keys' names in their fields: 14 px at 1080p, regular, like a slider's value; the
        // second set, a shade smaller, is for a combination too long for its field.
        for (keys, shrink) in [(&mut self.keys, 1.0), (&mut self.keys_small, KEY_SHRINK)] {
            let plate_face = self.theme.value_face(scale * shrink);
            for line in [&mut keys.empty, &mut keys.prompt]
                .into_iter()
                .chain(&mut keys.keys)
                .chain(&mut keys.mouse)
                .chain(&mut keys.mods)
            {
                self.type_setter.lay_out_face(line, plate_face);
            }
        }
        let note = self.theme.note_face(scale);
        let keys = &mut self.keys;
        for line in [
            &mut keys.primary,
            &mut keys.alternative,
            &mut keys.unbind,
            &mut keys.esc,
            &mut keys.cancel,
            &mut keys.del,
            &mut keys.clear,
        ] {
            self.type_setter.lay_out_face(line, note);
        }
        self.type_setter.lay_out_face(
            &mut keys.back,
            self.theme
                .heading_face(self.theme.section_text_size * scale),
        );
        let title = self
            .theme
            .heading_face(self.theme.settings_title_size * scale);
        for [head, path, placeholder] in &mut keys.pages {
            self.type_setter.lay_out_face(head, title);
            self.type_setter.lay_out_face(path, subtitle);
            self.type_setter.lay_out(placeholder, search_size);
        }
        for view in &mut self.views {
            if let RowView::Tablet(t) = view {
                t.lay_out(&mut self.type_setter, &self.theme, &self.layout);
            }
            if let RowView::SkinActions(actions) = view {
                actions.lay_out_for(&self.layout);
            }
        }
        for view in &mut self.views {
            if let RowView::Nav(nav) = view {
                self.type_setter.lay_out_face(
                    &mut nav.title,
                    self.theme.heading_face(self.theme.widget_text_size * scale),
                );
            }
        }
        let dialog_scale = self.layout.dialog_scale();
        // The cards speak as the rows do: the name as a row's, its caption as a hint.
        let dialog_body = self.theme.caption_face(dialog_scale);
        let dialog_caption = self.theme.note_face(dialog_scale);
        let dialog_heading = self
            .theme
            .semibold_face(crate::theme::typography::XL * dialog_scale);
        let dialog_button = self.theme.semibold_face(dialog_body.size);
        let room =
            self.layout.dialog_row(2).width - 2.0 * self.theme.settings_card_pad * dialog_scale;
        self.type_setter.lay_out_wrapped(
            &mut self.keys.title,
            dialog_heading,
            room - 44.0 * dialog_scale,
        );
        for line in [&mut self.keys.current, &mut self.keys.new] {
            self.type_setter.lay_out_wrapped(line, dialog_caption, room);
        }
        for line in [&mut self.keys.keep, &mut self.keys.apply] {
            self.type_setter.lay_out_wrapped(line, dialog_button, room);
        }
        for line in self
            .dialog_targets
            .iter_mut()
            .filter(|line| !line.text.is_empty())
        {
            self.type_setter.lay_out_wrapped(line, dialog_body, room);
        }
        // The conflict lines of the page keep their texts and fit the new width.
        let conflict_room = self.conflict_room();
        for line in &mut self.conflict_lines {
            self.type_setter
                .lay_out_ellipsis(line, note, conflict_room, 1);
        }
        let note = self.theme.note_face(scale);
        for lines in &mut self.hints {
            for line in lines {
                self.type_setter.lay_out_face(line, note);
            }
        }
        self.lay_out_stable();
        self.cut_rows();
    }

    /// Cuts every row's name and hint lines to their boxes with an ellipsis (ADR-0210):
    /// the boxes are the same for every slot, so this runs when the layout changes.
    fn cut_rows(&mut self) {
        let scale = self.layout.scale;
        let pad = self.theme.widget_pad * scale;
        let gap = pad / 2.0;
        let (caption, note) = (self.label_face(scale), self.theme.note_face(scale));
        let toggle_room = (self.theme.widget_toggle_width + self.theme.widget_pad) * scale;
        for i in 0..self.labels.len() {
            let Some(view) = self.views.get(i) else {
                continue;
            };
            let cells = view_cells(view, false, false);
            let inner = self.layout.inner(0, cells).width;
            if self.theme.ui_stable {
                // Stable's names keep to one line: after a checkbox's ring, or before the
                // control on their line.
                let m = self.theme.settings_stable;
                let k = self.layout.stable_unit();
                let room = match view {
                    RowView::Toggle(_) => inner - (m.check_label_x - m.text_x) * k,
                    RowView::Slider(_)
                    | RowView::Dropdown(_)
                    | RowView::Segmented(_)
                    | RowView::Key => inner * m.name_share,
                    _ => inner,
                }
                .max(0.0);
                self.label_room[i] = room;
                if matches!(view, RowView::Note) {
                    self.type_setter
                        .lay_out_wrapped(&mut self.labels[i], caption, inner);
                } else {
                    self.type_setter
                        .lay_out_ellipsis(&mut self.labels[i], caption, room, 1);
                }
                continue;
            }
            // The name stands left of the first plate of its line, a gap short of it
            // (the plates are a pad apart).
            let count = f32::from(self.plate_count.get(i).copied().unwrap_or(1));
            let plates = count * crate::settings_screen::PLATE_CELLS as f32 * self.layout.cell()
                + count * pad;
            let nav = (NAV_CELLS as f32 + 6.0) * self.layout.cell();
            let mut room = match view {
                RowView::Toggle(_) => inner - toggle_room,
                // The name of a page row stands left of its plates.
                RowView::Bind => inner - plates,
                RowView::Nav(_) => inner - nav,
                _ => inner,
            };
            if self.meta.get(i).is_some_and(|m| m.2) {
                room -= self.badge_size[0] + gap;
            }
            if self.help.get(i).is_some_and(Option::is_some) {
                room -= self.theme.tooltip_mark_size * scale + gap;
            }
            // Binding names have only the fields beside them, no changed dot.
            if !matches!(view, RowView::Bind) {
                room -= self.theme.changed_dot_size * scale + gap;
            }
            // The reset button at the end of the name's line.
            if wraps(view) {
                room -= self
                    .layout
                    .reset_reserve(matches!(view, RowView::Toggle(_)));
            }
            let room = room.max(0.0);
            self.label_room[i] = room;
            // A binding's fixed-height row already has room for two lines.
            let lines = if wraps(view) || matches!(view, RowView::Bind) {
                MAX_WRAP_LINES
            } else {
                1
            };
            if matches!(view, RowView::Note) {
                self.type_setter
                    .lay_out_wrapped(&mut self.labels[i], caption, inner);
            } else {
                self.type_setter
                    .lay_out_ellipsis(&mut self.labels[i], caption, room, lines);
            }
            let pin_scale = scale * crate::toolbar::PIN_DESIGN_UNIT / SETTINGS_SCALE;
            let popup_face = self.theme.semibold_face(pins::CARD_LABEL * pin_scale);
            self.popup_labels[i].text.clone_from(&self.label_texts[i]);
            self.type_setter.lay_out_wrapped(
                &mut self.popup_labels[i],
                popup_face,
                154.0 * pin_scale,
            );
            let hint_room = match view {
                RowView::Toggle(_) => inner - toggle_room,
                _ => inner,
            };
            let lines = match view {
                RowView::Toggle(_) => TOGGLE_HINT_LINES,
                RowView::Slider(_) => SLIDER_HINT_LINES,
                _ => 1,
            };
            for line in &mut self.hints[i] {
                self.type_setter
                    .lay_out_ellipsis(line, note, hint_room.max(0.0), lines);
            }
        }
    }

    /// Copies the runtime names of the dynamic rows from the snapshot into their reserved
    /// buffers (cut at a character boundary to [`DYNAMIC_LABEL_CAPACITY`], with an ellipsis)
    /// and lays them out again. Does not allocate once [`SettingsView::warm_dynamic`] has
    /// grown the buffers (but for font caches meeting a new fallback font).
    pub(super) fn refresh_dynamic(&mut self, overrides: &[Box<str>]) {
        let scale = self.layout.scale;
        let caption = self.label_face(scale);
        for (row, fallback) in &self.dynamic {
            let (Some(whole), Some(line)) =
                (self.label_texts.get_mut(*row), self.labels.get_mut(*row))
            else {
                continue;
            };
            let source = overrides
                .get(*row)
                .map(|text| &**text)
                .filter(|text| !text.is_empty())
                .unwrap_or(fallback);
            if let Some(RowView::Tablet(t)) = self.views.get_mut(*row) {
                let overridden = overrides.get(*row).is_some_and(|text| !text.is_empty());
                t.set_dynamic(source, overridden);
                t.lay_out(&mut self.type_setter, &self.theme, &self.layout);
                continue;
            }
            whole.clear();
            if source.len() <= DYNAMIC_LABEL_CAPACITY {
                whole.push_str(source);
            } else {
                let mut cut = DYNAMIC_LABEL_CAPACITY - ELLIPSIS.len_utf8();
                while !source.is_char_boundary(cut) {
                    cut -= 1;
                }
                whole.push_str(&source[..cut]);
                whole.push(ELLIPSIS);
            }
            let room = self.label_room.get(*row).copied().unwrap_or(f32::INFINITY);
            // A nav row's summary: the text before a line break, then the danger part.
            if let Some(RowView::Nav(nav)) = self.views.get_mut(*row) {
                let (head, danger) = whole.split_once('\n').unwrap_or((whole, ""));
                line.text.clear();
                line.text.push_str(head);
                nav.danger.text.clear();
                nav.danger.text.push_str(danger);
                self.type_setter.lay_out_ellipsis(line, caption, room, 1);
                // An empty part is not drawn, so its layout is left as it was.
                if !danger.is_empty() {
                    self.type_setter
                        .lay_out_ellipsis(&mut nav.danger, caption, room, 1);
                }
                continue;
            }
            line.text.clone_from(whole);
            self.type_setter.lay_out_ellipsis(line, caption, room, 1);
            // A button's text is its status.
            if let Some(RowView::Action(button)) = self.views.get_mut(*row) {
                button.set_label(whole);
            }
        }
    }
}
