//! What the application puts into the rows: values, options, hints and states.

use super::*;

impl SettingsScreen {
    /// Gives the key rows the lowercased names of their keys, which the page's search looks
    /// in besides the action's name. The application builds the `Arc` off the update
    /// thread each time a binding changes; a page search in progress is applied again.
    pub fn set_key_texts(&mut self, texts: Arc<[Box<str>]>) {
        self.key_texts = texts;
        if self.page && self.searching() {
            let (scroll, focus) = (self.scroll, self.focus);
            self.compute_matches();
            self.recompute_slots();
            self.scroll = scroll.clamp(0.0, self.max_scroll());
            if !self.shown(focus) {
                self.focus = self.first_shown().unwrap_or(focus);
            }
        }
    }

    /// Gives the key rows their conflicts: the text of row `i`'s ("D is also Right hit"),
    /// empty for none. A conflicting row gets a red outline and a line with a button under
    /// it, which answers with [`SettingsAction::ConflictResolved`] taking the key there
    /// (the other binding is emptied). Does not allocate.
    pub fn set_key_conflicts(&mut self, conflicts: Arc<[Box<str>]>) {
        self.key_conflicts = conflicts;
        self.sync_key_hints();
    }

    /// The conflict text of key row `row`, empty for none.
    pub fn key_conflict(&self, row: usize) -> &str {
        self.key_conflicts.get(row).map_or("", |t| &**t)
    }

    /// Shows a line under the rows of the page that listen (the keys that end it) or
    /// conflict, and takes it away again: makes the line's rows taller. Does not allocate.
    pub(super) fn sync_key_hints(&mut self) {
        let mut changed = false;
        let wants = |screen: &SettingsScreen, row: usize| match &screen.widgets[row] {
            RowWidget::Key(k) if k.compact => {
                (k.is_listening() && screen.hotkey_hints) || !screen.key_conflict(row).is_empty()
            }
            _ => false,
        };
        for row in 0..self.len {
            let RowWidget::Key(k) = &self.widgets[row] else {
                continue;
            };
            if !k.compact || k.alt {
                continue;
            }
            let pair = matches!(self.widgets.get(row + 1), Some(RowWidget::Key(a)) if row + 1 < self.len && a.compact && a.alt);
            let on = wants(self, row) || (pair && wants(self, row + 1));
            for r in [row, row + usize::from(pair)] {
                if self.hinted[r] != on {
                    self.hinted[r] = on;
                    changed = true;
                }
            }
        }
        // A lone alternative row has no primary to follow.
        for row in 0..self.len {
            if let RowWidget::Key(k) = &self.widgets[row]
                && k.compact
                && k.alt
                && !matches!(self.widgets.get(row.wrapping_sub(1)), Some(RowWidget::Key(p)) if p.compact && !p.alt)
            {
                let on = wants(self, row);
                if self.hinted[row] != on {
                    self.hinted[row] = on;
                    changed = true;
                }
            }
        }
        if changed {
            self.recompute_slots();
        }
    }

    /// Tells how many cells row `row`'s wrapped texts add ([`view::measure_rows`]).
    pub fn set_grow(&mut self, row: usize, grow: Grow) {
        if row < self.len && self.grow_set[row] != grow {
            self.grow_set[row] = grow;
            self.recompute_slots();
        }
    }

    /// The numbers shown by the options of dropdowns with notes that follow something
    /// outside the screen ([`crate::widgets::NoteValue::Live`]). Does not allocate.
    pub fn set_live_numbers(&mut self, numbers: [u32; LIVE_VALUES]) {
        self.live = numbers;
    }

    /// Tells how many cells each option of dropdown row `row` makes its box grow by when it is
    /// the one shown ([`view::measure_options`]): the box is as tall as the option it shows
    /// needs, not the longest one.
    pub fn set_option_grows(&mut self, row: usize, grows: Arc<[u8]>) {
        if row >= self.len {
            return;
        }
        if self.option_grow.len() <= row {
            self.option_grow.resize(row + 1, Arc::from([]));
        }
        if self.option_grow[row] != grows {
            self.option_grow[row] = grows;
            self.recompute_slots();
        }
    }

    /// The cells row `row`'s wrapped texts add.
    pub fn grow(&self, row: usize) -> Grow {
        self.grow.get(row).copied().unwrap_or_default()
    }

    /// Makes toggle or slider row `row` unchangeable (or changeable again): input to it is
    /// ignored and it is drawn dimmed. Rows of other kinds and unknown rows are left alone.
    pub fn set_disabled(&mut self, row: usize, disabled: bool) {
        if row < self.len {
            self.disabled[row] = disabled;
        }
    }

    /// Whether row `row` is unchangeable.
    pub fn is_disabled(&self, row: usize) -> bool {
        self.disabled.get(row).copied().unwrap_or(false) && row < self.len
    }

    /// Shows or hides the hint text of row `row` ([`RowLabels::hint`]).
    pub fn set_hint(&mut self, row: usize, shown: bool) {
        if row < self.len && self.hinted[row] != shown {
            self.hinted[row] = shown;
            // A toggle's row is taller with its hint.
            self.recompute_slots();
        }
    }

    /// Tells that the hint of row `row` is a single line (or two again): a toggle's row is
    /// shorter with one. The application measures it ([`short_hints`]).
    pub fn set_short_hint(&mut self, row: usize, short: bool) {
        if row < self.len && self.short_hint[row] != short {
            self.short_hint[row] = short;
            self.recompute_slots();
        }
    }

    /// Tells which groups have no title: their cards leave no room for one.
    pub fn set_untitled(&mut self, groups: [u16; MAX_UNTITLED]) {
        if self.untitled != groups {
            self.untitled = groups;
            self.recompute_slots();
        }
    }

    /// What the button of row `row` started is under way (or over): its icon turns
    /// meanwhile, for one turn at least, so that a quick answer is seen too. More than
    /// [`MAX_BUSY`] rows at once are not shown.
    pub fn set_busy(&mut self, row: usize, busy: bool) {
        let now = self.now_ns;
        let row = row as u16;
        let place = self
            .busy
            .iter()
            .position(|(r, until)| *r == row && *until > now);
        match (place, busy) {
            (Some(at), true) => self.busy[at].1 = u64::MAX,
            (Some(at), false) if self.busy[at].1 == u64::MAX => {
                self.busy[at].1 = now + BUSY_SHOWN_NS;
            }
            (None, true) => {
                if let Some(free) = self.busy.iter_mut().find(|(_, until)| *until <= now) {
                    *free = (row, u64::MAX);
                }
            }
            _ => {}
        }
    }

    /// Marks row `row` as differing from its default (or not): the draw side shows a dot by
    /// its name, and a reset button while it holds the focus.
    pub fn set_changed(&mut self, row: usize, changed: bool) {
        if row < self.len {
            self.changed[row] = changed;
        }
    }

    /// Whether row `row` is marked as changed.
    pub fn is_changed(&self, row: usize) -> bool {
        row < self.len && self.changed[row]
    }

    /// Whether the hint of row `row` is a single line.
    pub fn is_short_hint(&self, row: usize) -> bool {
        row < self.len && self.short_hint[row]
    }

    /// Whether the hint of row `row` is shown.
    pub fn is_hinted(&self, row: usize) -> bool {
        self.hinted.get(row).copied().unwrap_or(false) && row < self.len
    }

    /// Hides row `row` or shows it again. A hidden row is not drawn, takes no room (the rows
    /// below move up), cannot be pointed at and is skipped by the focus; its value, disabled
    /// and hint state are kept. If it holds the focus, the focus moves to the next visible
    /// row of the list, else the previous; an open dropdown closes and a listening key row
    /// stops, without an action; a slider being dragged is released (as by
    /// [`SettingsInput::PointerRelease`]: dragging ends, no `Changed`). Unknown rows are left
    /// alone. Does not allocate.
    pub fn set_hidden(&mut self, row: usize, hidden: bool) {
        if row >= self.len || self.hidden[row] == hidden {
            return;
        }
        let at = self.slot(row);
        if hidden && self.active == Some(row) {
            self.set_active(None);
        }
        self.hidden[row] = hidden;
        self.recompute_slots();
        if !hidden {
            return;
        }
        match &mut self.widgets[row] {
            RowWidget::Dropdown(d) => {
                // Closing never changes the selection; the layout is not looked at.
                d.input(
                    DropdownInput::Back,
                    &DropdownLayout::new(Rect::default(), 0, 1.0),
                );
            }
            RowWidget::Key(k) => {
                k.bind.input::<KeyValue>(
                    KeyBindInput::Back,
                    &KeyBindLayout::new(Rect::default(), 1.0),
                );
            }
            RowWidget::Numbers(n) if n.is_field() => n.cancel(),
            RowWidget::Slider(s) => {
                // Release emits nothing, so neither does hiding.
                s.input(SliderInput::PointerRelease, &layout_none());
            }
            _ => {}
        }
        if self.focus == row {
            // Notes take no focus either.
            let next = self
                .shown_rows()
                .filter(|r| self.slot(*r) >= at)
                .min_by_key(|r| self.slot(*r))
                .or_else(|| {
                    self.shown_rows()
                        .filter(|r| self.slot(*r) < at)
                        .max_by_key(|r| self.slot(*r))
                });
            if let Some(next) = next {
                self.focus = next;
            }
        }
    }

    /// Whether row `row` is hidden.
    pub fn is_hidden(&self, row: usize) -> bool {
        self.hidden.get(row).copied().unwrap_or(false) && row < self.len
    }

    /// Shows or hides the key hints under the search box while a query is typed.
    pub fn set_hotkey_hints(&mut self, shown: bool) {
        self.hotkey_hints = shown;
        self.sync_key_hints();
    }

    /// Sets the text of the button row that shows a value (an empty text shows the row's
    /// own button label as a placeholder). The application builds the `Arc` off the update
    /// thread; this only stores it.
    pub fn set_value_text(&mut self, text: Arc<str>) {
        self.value_text = text;
    }

    /// Updates a dropdown's options and selected value in place.
    pub fn set_dropdown(&mut self, row: usize, options: usize, selected: usize) {
        if let Some(RowWidget::Dropdown(dropdown)) = self.widgets[..self.len].get_mut(row) {
            let before = dropdown.selected();
            dropdown.reconcile(options, selected);
            if self.picker_row == Some(row) {
                self.picker.set_selected(dropdown.selected());
            }
            if before != dropdown.selected() {
                self.sync_option_grow();
            }
        }
    }

    /// Makes the list of dropdown row `row` a searchable popup over the options `labels`
    /// (the texts the search looks in, as many as the dropdown has options): a search field
    /// takes the typing while the list is open. Call it again when the options change. The
    /// application builds the `Arc` off the update thread; the buffers are made here.
    pub fn set_picker(&mut self, row: usize, labels: Arc<[Box<str>]>, sources: Arc<[Box<str>]>) {
        if let Some(RowWidget::Dropdown(dropdown)) = self.widgets[..self.len].get(row) {
            self.picker_row = Some(row);
            self.picker
                .set_options(labels, sources, dropdown.selected());
        }
    }

    /// Takes the prepared texts `texts` for the list of dropdown row `row`, handing the old
    /// ones back in their place (for another thread to free). Does not allocate.
    pub fn swap_picker(&mut self, row: usize, texts: &mut PickerTexts) {
        if self.picker_row == Some(row)
            && let Some(RowWidget::Dropdown(dropdown)) = self.widgets[..self.len].get(row)
        {
            self.picker.swap_options(texts, dropdown.selected());
        }
    }

    /// The row whose searchable popup is open.
    pub(super) fn open_picker(&self) -> Option<usize> {
        let row = self.picker_row?;
        let open = self.picker.is_open()
            && matches!(&self.widgets[row], RowWidget::Dropdown(d) if d.is_open());
        open.then_some(row)
    }

    /// Turns the dropdown box of row `row` into a text field holding `name`, selected, for
    /// the player to rename in: Enter asks the application ([`SettingsAction::RenameSubmit`]),
    /// Escape ends it. Other rows' rename ends.
    pub fn begin_rename(&mut self, row: usize, name: &str) {
        if row >= self.len || !matches!(self.widgets[row], RowWidget::Dropdown(_)) {
            return;
        }
        self.close_dropdowns();
        let mut field = TextField::new().with_text(name);
        field.set_focused(true);
        field.select_all();
        self.rename = Some(Rename { row, field });
        self.rename_error = None;
        self.focus = row;
        self.keyboard_focus = true;
        self.recompute_slots();
        self.scroll_to_focus();
    }

    /// Ends the rename, keeping nothing.
    pub fn end_rename(&mut self) {
        if self.rename.take().is_some() {
            self.rename_error = None;
            self.recompute_slots();
        }
    }

    /// Whether a rename is in progress.
    pub fn is_renaming(&self) -> bool {
        self.rename.is_some()
    }

    /// The text in the rename field.
    pub fn rename_text(&self) -> Option<&str> {
        self.rename.as_ref().map(|r| r.field.text())
    }

    /// Shows `error` under the rename field in red (the field is outlined), or clears it.
    /// The application builds the `Arc` off the update thread.
    pub fn set_rename_error(&mut self, error: Option<Arc<str>>) {
        if let Some(rename) = &mut self.rename {
            rename.field.set_error(error.is_some());
            let changed = error.is_some() != self.rename_error.is_some();
            self.rename_error = error;
            // The row grows by the error's line, and the rows below it move down.
            if changed {
                self.recompute_slots();
            }
        }
    }

    /// Enables or disables the buttons of the skin action row `row` (rename, export,
    /// delete). A disabled one is dimmed and inert.
    pub fn set_skin_actions(&mut self, row: usize, enabled: [bool; 3]) {
        let now = self.now_ns;
        if let Some(RowWidget::SkinActions(skin)) = self.widgets[..self.len].get_mut(row) {
            for (button, on) in skin.buttons.iter_mut().zip(enabled) {
                if button.is_enabled() != on {
                    button.set_enabled(on, now);
                }
            }
            if !skin.buttons[usize::from(skin.focus)].is_enabled() {
                skin.focus = enabled.iter().position(|e| *e).unwrap_or(0) as u8;
            }
        }
    }

    /// Gives the rows with [`RowLabels::dynamic_label`] their names, indexed by row: an
    /// empty or missing entry keeps the static label. The application builds the `Arc` off
    /// the update thread; this stores it and bumps the generation the view watches.
    pub fn set_dynamic_labels(&mut self, labels: Arc<[Box<str>]>) {
        self.dynamic_labels = labels;
        self.dynamic_generation = self.dynamic_generation.wrapping_add(1);
    }

    /// The texts set by [`Self::set_dynamic_labels`].
    pub fn dynamic_labels(&self) -> &Arc<[Box<str>]> {
        &self.dynamic_labels
    }

    /// The number of times the dynamic labels were set.
    pub fn dynamic_generation(&self) -> u64 {
        self.dynamic_generation
    }

    /// Replaces the range of the slider row `row`, keeping its value (clamped and snapped to
    /// the new range). Other rows are left alone. The view's number of decimals stays the one
    /// from the row's construction step, so choose a step no finer than that.
    pub fn set_slider_range(&mut self, row: usize, min: f64, max: f64, step: f64) {
        if let Some(RowWidget::Slider(slider)) = self.widgets[..self.len].get_mut(row) {
            *slider = Slider::new(min, max, step, slider.value()).with_free(slider.is_free());
        }
    }

    /// Makes slider `row` keep typed and set values exact, outside its range too (ADR-0176).
    pub fn set_slider_free(&mut self, row: usize) {
        if let Some(RowWidget::Slider(slider)) = self.widgets[..self.len].get_mut(row)
            && !slider.is_free()
        {
            *slider = slider.with_free(true);
        }
    }

    /// Sets the badge a status row shows (an index into its options; out of range shows
    /// none).
    pub fn set_status(&mut self, row: usize, selected: usize) {
        if let Some(RowWidget::Status(shown)) = self.widgets[..self.len].get_mut(row) {
            *shown = selected;
        }
    }

    /// Sets what the area preview row draws.
    pub fn set_preview(&mut self, preview: AreaPreview) {
        self.preview = preview;
    }

    /// The text set by [`Self::set_value_text`].
    pub fn value_text(&self) -> &str {
        &self.value_text
    }

    /// Whether a key row waits for a key: the application then gives it every key and mouse
    /// button as [`SettingsInput::Captured`].
    pub fn is_listening(&self) -> bool {
        self.listening_row().is_some()
    }

    /// The key row that waits for a key, if any.
    pub fn listening_row(&self) -> Option<usize> {
        self.widgets[..self.len]
            .iter()
            .position(|w| matches!(w, RowWidget::Key(k) if k.is_listening()))
    }

    /// Shows `value` in key row `row`. Anything else is left alone.
    pub fn set_key(&mut self, row: usize, value: KeyValue) {
        if let Some(RowWidget::Key(k)) = self.widgets[..self.len].get_mut(row) {
            k.value = value;
        }
    }

    /// Shows `value` in toggle row `row`, changed from outside the screen (a hotkey).
    /// Anything else is left alone.
    pub fn set_toggle(&mut self, row: usize, value: bool) {
        if let Some(RowWidget::Toggle(t)) = self.widgets[..self.len].get_mut(row) {
            t.set_at(value, self.now_ns, self.toggle_ns);
        }
    }

    /// Shows `value` in slider row `row`, changed from outside the screen (the volume
    /// overlay, ADR-0145), unless the slider is being dragged. Anything else is left alone.
    pub fn set_slider(&mut self, row: usize, value: f64) {
        if let Some(RowWidget::Numbers(n)) = self.widgets[..self.len].get_mut(row)
            && n.is_field()
            // A number being typed stays.
            && n.edit().is_none()
        {
            n.values[0] = value as f32;
        }
        if let Some(RowWidget::Slider(s)) = self.widgets[..self.len].get_mut(row)
            && !s.is_dragging()
        {
            s.set_at(value, self.now_ns, self.slide_ns);
            self.recompute_slots();
        }
    }

    /// Lets only the first `available` segments of segmented row `row` be chosen.
    pub fn set_available(&mut self, row: usize, available: usize) {
        if let Some(RowWidget::Segmented(g)) = self.widgets[..self.len].get_mut(row) {
            g.set_available(available);
        }
    }

    /// Shows option `selected` in dropdown or segmented row `row`, changed from outside the
    /// screen (a reset to the default). Anything else is left alone.
    pub fn set_choice(&mut self, row: usize, selected: usize) {
        match self.widgets[..self.len].get_mut(row) {
            Some(RowWidget::Dropdown(d)) => *d = Dropdown::new(d.count(), selected),
            Some(RowWidget::Segmented(g)) => {
                let (bare, available) = (g.is_bare(), g.available());
                *g = Segmented::new(g.count(), selected);
                g.set_available(available);
                if bare {
                    *g = g.bare();
                }
            }
            _ => {}
        }
        self.sync_option_grow();
    }

    /// Shows `value` in row `row` as [`SettingsScreen::set_toggle`], [`SettingsScreen::set_slider`]
    /// and [`SettingsScreen::set_choice`] do.
    pub fn set_value(&mut self, row: usize, value: RowValue) {
        match value {
            RowValue::Toggle(on) => self.set_toggle(row, on),
            RowValue::Slider(v) => self.set_slider(row, v),
            RowValue::Choice(i) => self.set_choice(row, i),
        }
    }

    /// Asks whether to take `key` for key row `row` although the key row `other` (if on the
    /// screen) has it. The screen answers with [`SettingsAction::ConflictResolved`].
    pub fn ask_conflict(&mut self, row: usize, key: KeyValue, other: Option<usize>) {
        self.conflict = Some(Conflict {
            row,
            key,
            other,
            apply: false,
        });
    }

    /// The question being asked.
    pub fn conflict(&self) -> Option<&Conflict> {
        self.conflict.as_ref()
    }
}
