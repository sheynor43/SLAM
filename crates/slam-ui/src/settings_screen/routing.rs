//! Input to actions: which row takes it and what its control makes of it.

use super::*;

/// Gives `input` to the toggle, slider or dropdown `widget` of the row at `slot` of
/// `layout`, in the form it understands; the new value, if it changed. Other widgets give
/// nothing. The screen and the toolbar's popup (ADR-0168) share it. Does not allocate.
pub fn route_value(
    widget: &mut RowWidget,
    input: SettingsInput,
    layout: &SettingsLayout,
    slot: usize,
) -> Option<RowValue> {
    route_value_at(widget, input, layout, slot, 0, 0)
}

/// [`route_value`] whose toggle, slider and segmented control slide to the new value over
/// `slide_ns` from `now_ns` (see [`Theme::control_slide_ms`]).
pub fn route_value_at(
    widget: &mut RowWidget,
    input: SettingsInput,
    layout: &SettingsLayout,
    slot: usize,
    now_ns: u64,
    slide_ns: u64,
) -> Option<RowValue> {
    route_value_grown(
        widget,
        input,
        layout,
        slot,
        Grow::default(),
        now_ns,
        slide_ns,
        slide_ns,
    )
}

pub(crate) fn route_slider(
    slider: &mut Slider,
    input: SettingsInput,
    layout: &SliderLayout,
    now_ns: u64,
    slide_ns: u64,
) -> Option<RowValue> {
    let input = match input {
        // Arrows change one unit. With Shift they follow the slider's step or rate notch.
        SettingsInput::Left => SliderInput::DecreaseUnit,
        SettingsInput::Right => SliderInput::IncreaseUnit,
        SettingsInput::FineLeft => SliderInput::Decrease,
        SettingsInput::FineRight => SliderInput::Increase,
        SettingsInput::Activate => SliderInput::Activate,
        SettingsInput::Type(c) => SliderInput::Type(c),
        SettingsInput::Erase => SliderInput::Erase,
        SettingsInput::EraseWord => SliderInput::EraseWord,
        SettingsInput::Back => SliderInput::Back,
        SettingsInput::Edit(key) => SliderInput::Edit(key),
        // Only while a value is typed; the wheel's lines count downwards.
        SettingsInput::Up => SliderInput::EditStep { up: true },
        SettingsInput::Down => SliderInput::EditStep { up: false },
        SettingsInput::Scroll { lines } | SettingsInput::FineScroll { lines } if lines != 0.0 => {
            SliderInput::EditStep { up: lines < 0.0 }
        }
        SettingsInput::PointerPress { x, y } => SliderInput::PointerPress { x, y },
        SettingsInput::PointerMove { x, y } => SliderInput::PointerMove { x, y },
        SettingsInput::PointerRelease => SliderInput::PointerRelease,
        _ => return None,
    };
    let SliderAction::Changed(value) = slider.input_at(input, layout, now_ns, slide_ns)?;
    Some(RowValue::Slider(value))
}

/// [`route_value_at`] for a row that grew by `grow`, its toggle sliding over `toggle_ns`.
#[allow(clippy::too_many_arguments)]
pub fn route_value_grown(
    widget: &mut RowWidget,
    input: SettingsInput,
    layout: &SettingsLayout,
    slot: usize,
    grow: Grow,
    now_ns: u64,
    slide_ns: u64,
    toggle_ns: u64,
) -> Option<RowValue> {
    Some(match widget {
        RowWidget::Toggle(toggle) => {
            let input = match input {
                SettingsInput::Activate => ToggleInput::Activate,
                SettingsInput::PointerPress { x, y } => ToggleInput::PointerPress { x, y },
                _ => return None,
            };
            let ToggleAction::Changed(v) =
                toggle.input_at(input, &layout.toggle(slot), now_ns, toggle_ns)?;
            RowValue::Toggle(v)
        }
        RowWidget::Slider(slider) => {
            return route_slider(slider, input, &layout.slider(slot, grow), now_ns, slide_ns);
        }
        RowWidget::Dropdown(dropdown) => {
            let open = dropdown.is_open();
            let input = match input {
                SettingsInput::Up => DropdownInput::Up,
                SettingsInput::Down => DropdownInput::Down,
                // Closed, the arrows step the selection; open they do nothing.
                SettingsInput::Left if !open => DropdownInput::Up,
                SettingsInput::Right if !open => DropdownInput::Down,
                SettingsInput::Activate => DropdownInput::Activate,
                SettingsInput::Back => DropdownInput::Back,
                SettingsInput::PointerMove { x, y } => DropdownInput::PointerMove { x, y },
                SettingsInput::PointerPress { x, y } => DropdownInput::PointerPress { x, y },
                SettingsInput::Scroll { lines } => DropdownInput::Scroll { lines },
                _ => return None,
            };
            let layout = layout.dropdown(slot, dropdown.count(), grow);
            let DropdownAction::Selected(i) = dropdown.input(input, &layout)?;
            RowValue::Choice(i)
        }
        RowWidget::Segmented(segmented) => {
            let input = match input {
                SettingsInput::Left => SegmentedInput::Left,
                SettingsInput::Right => SegmentedInput::Right,
                SettingsInput::Activate => SegmentedInput::Activate,
                SettingsInput::PointerPress { x, y } => SegmentedInput::PointerPress { x, y },
                _ => return None,
            };
            let layout = if segmented.is_bare() {
                layout.segmented_bare(slot, segmented.count())
            } else {
                layout.segmented(slot, segmented.count(), grow)
            };
            let SegmentedAction::Changed(i) =
                segmented.input_at(input, &layout, now_ns, slide_ns)?;
            RowValue::Choice(i)
        }
        _ => return None,
    })
}

impl SettingsScreen {
    /// The row the reset button is on: the focused one if it is shown, changed and takes
    /// input; the row of a hold in progress till it ends.
    pub fn reset_target(&self) -> Option<usize> {
        let row = if self.reset.hold().is_some_and(|h| h.is_held()) {
            self.reset_row
        } else {
            self.focus
        };
        (row < self.len
            && self.changed[row]
            && self.shown(row)
            && !self.disabled[row]
            && !is_inert(&self.widgets[row])
            && !matches!(self.widgets[row], RowWidget::Key(_))
            // A sound is reset by the button among its settings.
            && !matches!(self.widgets[row], RowWidget::Filter(f) if f.play))
        .then_some(row)
    }

    /// Where the reset button of `row` is under `layout` (scrolled).
    fn reset_bounds(&self, row: usize, layout: &SettingsLayout) -> ButtonLayout {
        ButtonLayout::new(
            layout.reset_pill(self.slot(row), self.cells(row)),
            layout.scale,
        )
    }

    /// Gives the reset button `input` (pointer or key); its action when held to the end.
    fn route_reset(
        &mut self,
        input: ButtonInput,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        let row = self.reset_target()?;
        if matches!(
            input,
            ButtonInput::PointerPress { .. } | ButtonInput::Activate
        ) {
            self.reset_row = row;
        }
        let bounds = self.reset_bounds(row, layout);
        (self.reset.input(input, &bounds, self.now_ns) == Some(ButtonAction::Confirmed))
            .then_some(SettingsAction::Reset { row })
    }

    /// Whether the reset button of the focused row is under the point.
    fn on_reset(&self, layout: &SettingsLayout, x: f32, y: f32) -> bool {
        self.reset_open
            && self
                .reset_target()
                .is_some_and(|row| self.reset_bounds(row, layout).bounds.contains(x, y))
    }

    /// Whether the reset pill is out: the focused changed row has the pointer on it or on
    /// the pill, the keys have the focus, or a hold is on.
    fn pill_open(&self, layout: &SettingsLayout) -> bool {
        let Some(row) = self.reset_target() else {
            return false;
        };
        if self.keyboard_focus || self.reset.hold().is_some_and(|h| h.is_held()) {
            return true;
        }
        let [x, y] = self.pointer;
        let band = layout.row_cells(self.slot(row), self.cells(row));
        band.contains(x, y)
            || layout
                .reset_pill(self.slot(row), self.cells(row))
                .contains(x, y)
    }

    /// The row with an open dropdown.
    pub(super) fn open_dropdown(&self) -> Option<usize> {
        self.shown_rows()
            .find(|row| matches!(&self.widgets[*row], RowWidget::Dropdown(d) if d.is_open()))
    }

    pub(super) fn close_dropdowns(&mut self) {
        self.picker.close();
        for widget in &mut self.widgets[..self.len] {
            if let RowWidget::Dropdown(d) = widget {
                // Closing never changes the selection; the layout is not looked at.
                d.input(
                    DropdownInput::Back,
                    &DropdownLayout::new(Rect::default(), 0, 1.0),
                );
            }
        }
    }

    fn move_focus(&mut self, forward: bool) {
        // Down and up follow the list, whatever the order the rows were given in.
        let at = self.slot(self.focus);
        let next = if forward {
            self.shown_rows()
                .filter(|row| self.slot(*row) > at)
                .min_by_key(|row| self.slot(*row))
        } else {
            self.shown_rows()
                .filter(|row| self.slot(*row) < at)
                .max_by_key(|row| self.slot(*row))
        };
        if let Some(row) = next {
            self.focus = row;
            self.pinned = None;
        }
        self.keyboard_focus = true;
    }

    /// Scrolls to `section`'s header, leaving a search; the sidebar then shows it as the
    /// section at the top even where the list cannot scroll far enough.
    fn switch_section(&mut self, section: usize) {
        self.close_dropdowns();
        self.clear_search();
        if let Some(header) = self.header(section) {
            let target = if !self.stable {
                header as f32
            } else if self.headers.iter().flatten().next() == Some(&(header as u16)) {
                // Stable's first section is the top of the list, its heading with it.
                0.0
            } else {
                // Stable's section lands with its title below the pinned search.
                header as f32 + f32::from(self.section_head()) / 2.0 - self.landing_cells
            };
            self.scroll = target.clamp(0.0, self.max_scroll());
            self.pinned = Some(section);
        }
        if let Some(row) = self.first_row(section) {
            self.focus = row;
        }
        self.keyboard_focus = true;
    }

    /// Goes to the next (or previous) section that has rows shown.
    fn step_section(&mut self, forward: bool) {
        let n = self.sections;
        // From where the list is going, so that quick presses go on.
        let mut section = self.pinned.unwrap_or_else(|| self.section_at(self.scroll));
        for _ in 0..n {
            section = if forward {
                (section + 1) % n
            } else {
                (section + n - 1) % n
            };
            if self.header(section).is_some() {
                self.switch_section(section);
                return;
            }
        }
    }

    /// Gives `input` to row `row`'s widget, if the row may take input: visible and not a
    /// note.
    pub(super) fn route(
        &mut self,
        row: usize,
        input: SettingsInput,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        if !self.shown(row) || is_inert(&self.widgets[row]) {
            return None;
        }
        self.route_widget(row, input, layout)
    }

    /// Gives `input` to row `row`'s widget, in the form that widget understands.
    pub(super) fn route_widget(
        &mut self,
        row: usize,
        input: SettingsInput,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        let layout = &self.layout_of(row, layout);
        let slot = self.slot(row);
        let disabled = self.disabled[row];
        let value = match &mut self.widgets[row] {
            RowWidget::Toggle(_) | RowWidget::Slider(_) if disabled => return None,
            RowWidget::Nav => {
                if matches!(
                    input,
                    SettingsInput::Activate | SettingsInput::PointerPress { .. }
                ) {
                    self.open_page_at(usize::from(self.nav_page[row]));
                }
                return None;
            }
            RowWidget::Key(key) if key.compact && !self.page => {
                // A result of the list's search: it opens the page on this row.
                if matches!(
                    input,
                    SettingsInput::Activate | SettingsInput::PointerPress { .. }
                ) {
                    self.open_page();
                }
                return None;
            }
            RowWidget::Key(key) if key.compact => {
                // The row was chosen by `row_at`: any press on it starts listening.
                if matches!(
                    input,
                    SettingsInput::Activate | SettingsInput::PointerPress { .. }
                ) {
                    key.bind.input::<KeyValue>(
                        KeyBindInput::Activate,
                        &KeyBindLayout::new(Rect::default(), layout.scale),
                    );
                }
                return None;
            }
            RowWidget::Key(key) => {
                let input = match input {
                    SettingsInput::Activate => KeyBindInput::Activate,
                    SettingsInput::PointerPress { x, y } => KeyBindInput::PointerPress { x, y },
                    _ => return None,
                };
                // Starting to listen is not for the application to know; it asks the screen.
                key.bind.input::<KeyValue>(
                    input,
                    &KeyBindLayout::new(layout.widget_g(slot, self.grow[row]), layout.scale),
                );
                return None;
            }
            RowWidget::Note | RowWidget::Preview | RowWidget::Strip | RowWidget::Status(_) => {
                return None;
            }
            RowWidget::Slots(_)
            | RowWidget::Area(_)
            | RowWidget::Numbers(_)
            | RowWidget::Filter(_)
            | RowWidget::Chip(_)
            | RowWidget::ChipAdd
            | RowWidget::Steps
            | RowWidget::Hero => {
                return self.route_tablet(row, input, layout).flatten();
            }
            RowWidget::Dropdown(_) if self.picker_row == Some(row) => {
                return self.route_picker(row, input, layout);
            }
            RowWidget::SkinActions(skin) => {
                let rects = layout.skin_buttons_g(slot, self.grow[row]);
                let (at, now, scale) = (self.pointer, self.now_ns, layout.scale);
                let place = |i: usize| ButtonLayout::new(rects[i], scale);
                let mut pressed = None;
                let mut give = |skin: &mut SkinButtons, i: usize, input: ButtonInput| {
                    if matches!(
                        skin.buttons[i].input(input, &place(i), now),
                        Some(ButtonAction::Pressed | ButtonAction::Confirmed)
                    ) {
                        pressed = Some(i);
                    }
                };
                match input {
                    SettingsInput::Left | SettingsInput::Right => {
                        let forward = matches!(input, SettingsInput::Right);
                        if let Some(i) = skin.step(usize::from(skin.focus), forward) {
                            skin.focus = i as u8;
                        }
                    }
                    SettingsInput::Activate => {
                        give(skin, usize::from(skin.focus), ButtonInput::Activate);
                    }
                    SettingsInput::ActivateRelease => {
                        give(skin, 2, ButtonInput::ActivateRelease);
                    }
                    SettingsInput::PointerMove { x, y } => {
                        for i in 0..3 {
                            give(skin, i, ButtonInput::PointerMove { x, y });
                        }
                    }
                    SettingsInput::PointerPress { x, y } => {
                        for (i, rect) in rects.iter().enumerate() {
                            if skin.buttons[i].is_enabled() && rect.contains(x, y) {
                                skin.focus = i as u8;
                            }
                            give(skin, i, ButtonInput::PointerPress { x, y });
                        }
                    }
                    SettingsInput::PointerRelease => {
                        for i in 0..3 {
                            give(skin, i, ButtonInput::PointerRelease { x: at[0], y: at[1] });
                        }
                    }
                    _ => {}
                }
                return pressed.map(|i| SettingsAction::Skin {
                    row,
                    action: SkinAction::ALL[i],
                });
            }
            RowWidget::Button | RowWidget::Primary | RowWidget::Tile => {
                return matches!(
                    input,
                    SettingsInput::Activate | SettingsInput::PointerPress { .. }
                )
                .then_some(SettingsAction::Pressed { row });
            }
            RowWidget::Hold(button) => {
                let at = self.pointer;
                let input = match input {
                    SettingsInput::Activate => ButtonInput::Activate,
                    SettingsInput::ActivateRelease => ButtonInput::ActivateRelease,
                    SettingsInput::PointerMove { x, y } => ButtonInput::PointerMove { x, y },
                    SettingsInput::PointerPress { x, y } => ButtonInput::PointerPress { x, y },
                    SettingsInput::PointerRelease => {
                        ButtonInput::PointerRelease { x: at[0], y: at[1] }
                    }
                    _ => return None,
                };
                let bounds = ButtonLayout::new(layout.button_g(slot, self.grow[row]), layout.scale);
                return (button.input(input, &bounds, self.now_ns)
                    == Some(ButtonAction::Confirmed))
                .then_some(SettingsAction::Pressed { row });
            }
            widget @ (RowWidget::Toggle(_)
            | RowWidget::Slider(_)
            | RowWidget::Dropdown(_)
            | RowWidget::Segmented(_)) => route_value_grown(
                widget,
                input,
                layout,
                slot,
                self.grow[row],
                self.now_ns,
                self.slide_ns,
                self.toggle_ns,
            )?,
        };
        Some(SettingsAction::Changed { row, value })
    }

    /// Gives the searchable popup as many rows as its height cap lets show under `layout`.
    fn sync_picker_rows(&mut self, layout: &SettingsLayout) {
        let Some(row) = self.picker_row else {
            return;
        };
        let RowWidget::Dropdown(dropdown) = &self.widgets[row] else {
            return;
        };
        let _ = dropdown;
        self.picker.set_rows(layout.picker_rows());
    }

    /// Applies `input`; `layout` places the rows for pointer input, unscrolled (the screen
    /// scrolls it). Does not allocate.
    pub fn input(
        &mut self,
        input: SettingsInput,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        self.follow_style(layout);
        self.visible_lines = layout.visible_rows();
        let layout = layout.scrolled(self.shown);
        self.sync_picker_rows(&layout);
        if self.scrollbar_input(input, &layout) {
            self.scroll = self.scroll.clamp(0.0, self.max_scroll());
            return None;
        }
        self.track_pointer(input);
        let was_editing = self.editing_row().is_some();
        let extra = self.rate_extra_total();
        let action = self.input_scrolled(input, &layout);
        if self.rate_extra_total() != extra {
            // A rate row grew or shrank by its line: the rows below move.
            self.recompute_slots();
        }
        self.reveal_open_list(&layout);
        // The list stays where it is as the panel slides out.
        if !was_editing
            && action != Some(SettingsAction::Close)
            && matches!(
                input,
                SettingsInput::Up
                    | SettingsInput::Down
                    | SettingsInput::Type(_)
                    | SettingsInput::Erase
                    | SettingsInput::EraseWord
                    | SettingsInput::Edit(_)
                    | SettingsInput::Back
                    | SettingsInput::NextSection
                    | SettingsInput::PrevSection
            )
        {
            self.scroll_to_focus();
        }
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
        // A row that started or stopped listening shows or hides its line.
        self.sync_key_hints();
        self.reset_open = self.pill_open(&layout);
        self.sync_edit(&layout);
        self.sync_option_grow();
        action
    }

    /// Re-places the rows when a dropdown now shows an option that needs more or fewer lines
    /// than the one before.
    pub(super) fn sync_option_grow(&mut self) {
        let stale = (0..self.len).any(|row| {
            matches!(&self.widgets[row], RowWidget::Dropdown(d)
                if self.option_grow.get(row).and_then(|g| g.get(d.selected()))
                    .is_some_and(|v| *v != self.grow[row].value))
        });
        if stale {
            self.recompute_slots();
        }
    }

    /// The scrollbar's part of the pointer input (ADR-0173): a press on its track takes hold
    /// of the thumb (jumping first outside it), moves drag it, the release lets go. The
    /// list follows at once. Returns whether the bar took the input.
    pub(super) fn scrollbar_input(
        &mut self,
        input: SettingsInput,
        layout: &SettingsLayout,
    ) -> bool {
        let bar = self.scrollbar(layout);
        let offset = match input {
            SettingsInput::PointerPress { x, y } => {
                if self.conflict.is_some()
                    || self.listening_row().is_some()
                    || self.open_dropdown().is_some()
                {
                    return false;
                }
                self.pointer = [x, y];
                self.bar.press(&bar, self.shown, x, y)
            }
            SettingsInput::PointerMove { x, y } if self.bar.is_dragging() => {
                self.pointer = [x, y];
                self.bar.drag(&bar, y)
            }
            SettingsInput::PointerRelease if self.bar.is_dragging() => {
                self.bar.release();
                return true;
            }
            _ => None,
        };
        let Some(offset) = offset else {
            return false;
        };
        let offset = offset.clamp(0.0, self.max_scroll());
        self.scroll = offset;
        self.shown = offset;
        self.pinned = None;
        true
    }

    /// Keeps where the pointer is, for the hover looks.
    fn track_pointer(&mut self, input: SettingsInput) {
        if let SettingsInput::PointerMove { x, y } | SettingsInput::PointerPress { x, y } = input {
            self.pointer = [x, y];
            self.keyboard_focus = false;
        }
    }

    pub(super) fn input_scrolled(
        &mut self,
        input: SettingsInput,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        if self.len == 0 {
            return matches!(input, SettingsInput::Back).then_some(SettingsAction::Close);
        }
        if let Some(done) = self.edit_input(input, layout) {
            return done;
        }
        // Shift with an arrow means something to a slider only.
        let input = match input {
            SettingsInput::FineLeft
                if !matches!(
                    self.widgets[self.focus],
                    RowWidget::Slider(_) | RowWidget::Area(_)
                ) =>
            {
                SettingsInput::Left
            }
            SettingsInput::FineRight
                if !matches!(
                    self.widgets[self.focus],
                    RowWidget::Slider(_) | RowWidget::Area(_)
                ) =>
            {
                SettingsInput::Right
            }
            other => other,
        };
        if let Some(conflict) = self.conflict {
            return self.answer(conflict, input, layout);
        }
        if let Some(row) = self.listening_row() {
            return self.listen(row, input);
        }
        if let Some(row) = self.editing_row() {
            return self.edit_value(row, input, layout);
        }
        if self.rename.is_some() {
            return self.rename_input(input);
        }
        if let Some(row) = self.open_picker()
            && matches!(
                input,
                SettingsInput::Type(_) | SettingsInput::Erase | SettingsInput::EraseWord
            )
        {
            return self.route(row, input, layout);
        }
        match input {
            SettingsInput::Up | SettingsInput::Down => {
                if self.open_dropdown().is_some() {
                    return self.route(self.focus, input, layout);
                }
                self.search_focus = false;
                self.move_focus(matches!(input, SettingsInput::Down));
                None
            }
            SettingsInput::Left | SettingsInput::Right
                if matches!(
                    self.widgets[self.focus],
                    RowWidget::Chip(_) | RowWidget::ChipAdd
                ) =>
            {
                self.step_chip(matches!(input, SettingsInput::Right));
                None
            }
            SettingsInput::Left | SettingsInput::Right if matches!(&self.widgets[self.focus], RowWidget::Key(k) if k.compact) =>
            {
                self.step_plate(matches!(input, SettingsInput::Right));
                None
            }
            SettingsInput::Left
            | SettingsInput::Right
            | SettingsInput::FineLeft
            | SettingsInput::FineRight
            | SettingsInput::Activate => self.route(self.focus, input, layout),
            SettingsInput::ActivateRelease => self.route_holds(input, layout),
            SettingsInput::ResetRow => self.route_reset(ButtonInput::Activate, layout),
            SettingsInput::ResetRowRelease => {
                self.route_reset(ButtonInput::ActivateRelease, layout)
            }
            SettingsInput::Back => {
                if let Some(row) = self.open_dropdown() {
                    return self.route(row, input, layout);
                }
                // An active slider lets go first.
                if self.active.take().is_some() {
                    self.sync_active(None);
                    return None;
                }
                // As the search on the song select: Escape clears it before it leaves; on the
                // key bindings page it leaves for the list first.
                if self.clear_search() {
                    return None;
                }
                if self.page {
                    self.close_page();
                    return None;
                }
                Some(SettingsAction::Close)
            }
            SettingsInput::Type(c) => {
                self.type_char(c);
                None
            }
            SettingsInput::Erase => {
                self.erase();
                None
            }
            SettingsInput::EraseWord => {
                self.erase_word();
                None
            }
            SettingsInput::NextSection => {
                self.step_section(true);
                None
            }
            SettingsInput::PrevSection => {
                self.step_section(false);
                None
            }
            SettingsInput::PointerMove { x, y } => {
                if let Some(row) = self.open_dropdown() {
                    return self.route(row, input, layout);
                }
                let dragging = self.shown_rows().find(
                    |row| matches!(&self.widgets[*row], RowWidget::Slider(s) if s.is_dragging()),
                );
                if let Some(row) = dragging {
                    return self.route(row, input, layout);
                }
                if let Some(row) = self.area_dragging() {
                    return self.route_widget(row, input, layout);
                }
                if let Some(row) = self.row_at(layout, x, y) {
                    self.focus = row;
                }
                // A hold dropped when the pointer leaves it, a hover when it enters.
                let reset = if self.reset_target().is_some() {
                    self.route_reset(ButtonInput::PointerMove { x, y }, layout)
                } else {
                    // Off every row: the button forgets its hover.
                    self.reset
                        .input(
                            ButtonInput::PointerMove {
                                x: f32::MIN,
                                y: f32::MIN,
                            },
                            &ButtonLayout::new(Rect::default(), layout.scale),
                            self.now_ns,
                        )
                        .map(|_| SettingsAction::Reset {
                            row: self.reset_row,
                        })
                };
                self.route_holds(input, layout).or(reset)
            }
            SettingsInput::PointerPress { x, y } => {
                // An open list takes the press, inside it or not.
                if let Some(row) = self.open_dropdown() {
                    return self.route(row, input, layout);
                }
                // A press anywhere lets an active slider go; one on a slider takes it.
                self.set_active(None);
                if self.searching() && layout.search_clear().contains(x, y) {
                    self.clear_search();
                    return None;
                }
                // Stable's back button closes the panel, or leaves a page for the list.
                if layout.stable_back().contains(x, y) {
                    if self.page {
                        self.close_page();
                        return None;
                    }
                    return Some(SettingsAction::Close);
                }
                if self.page {
                    if layout.back_button().contains(x, y) {
                        self.close_page();
                        return None;
                    }
                    let unbind = self.shown_rows().find(|row| {
                        !self.key_conflict(*row).is_empty()
                            && layout.unbind_button(self.slot(*row)).contains(x, y)
                    });
                    if let Some(row) = unbind {
                        self.focus = row;
                        return self.page_unbind(row);
                    }
                }
                if let Some(section) = layout.tab_at(self.sections, x, y) {
                    // A section's icon leaves the page for the list.
                    self.close_page();
                    if !self.searching() {
                        self.switch_section(section);
                    } else if self.section_counts[section] > 0 {
                        self.jump_in_results(section);
                    }
                    // A section without results is dimmed and does nothing.
                    return None;
                }
                // The pill stands outside the rows: a press on it is not on a row.
                if self.on_reset(layout, x, y) {
                    return self.route_reset(ButtonInput::PointerPress { x, y }, layout);
                }
                let row = self.row_at(layout, x, y)?;
                self.focus = row;
                if self.on_reset(layout, x, y) {
                    return self.route_reset(ButtonInput::PointerPress { x, y }, layout);
                }
                if matches!(self.widgets[row], RowWidget::Slider(_))
                    && !self.disabled[row]
                    && self
                        .layout_of(row, layout)
                        .slider(self.slot(row), self.grow[row])
                        .bounds
                        .contains(x, y)
                {
                    self.set_active(Some(row));
                }
                self.route(row, input, layout)
            }
            SettingsInput::Scroll { lines } | SettingsInput::FineScroll { lines } => {
                // Over an open list the wheel scrolls the list; anywhere else, the panel.
                if let Some(row) = self.open_dropdown()
                    && self.pointer_over_list(row, layout)
                {
                    return self.route(row, SettingsInput::Scroll { lines }, layout);
                }
                // The wheel changes a slider only while it is active and the pointer is on it;
                // anywhere else it scrolls the panel (and lets the slider go).
                if let Some(row) = self.active_slider_under_pointer(layout) {
                    return self.step_slider(
                        row,
                        lines,
                        matches!(input, SettingsInput::FineScroll { .. }),
                        layout,
                    );
                }
                self.set_active(None);
                self.scroll += lines * WHEEL_CELLS;
                self.pinned = None;
                None
            }
            // Captured keys only matter while a key row listens; Delete on a conflicting row
            // of the page takes its key there, as its button does.
            SettingsInput::Clear => self.page_unbind(self.focus),
            SettingsInput::Captured(_)
            | SettingsInput::Edit(_)
            | SettingsInput::Copy
            | SettingsInput::Cut => None,
            SettingsInput::PointerRelease => {
                self.picker_bar.release();
                let mut action = None;
                for row in 0..self.len {
                    if matches!(
                        self.widgets[row],
                        RowWidget::Slider(_)
                            | RowWidget::Hold(_)
                            | RowWidget::SkinActions(_)
                            | RowWidget::Slots(_)
                            | RowWidget::Area(_)
                    ) {
                        // Not `route`: a drag must end wherever the slider is.
                        action = self.route_widget(row, input, layout).or(action);
                    }
                }
                let at = self.pointer;
                let reset =
                    self.route_reset(ButtonInput::PointerRelease { x: at[0], y: at[1] }, layout);
                action.or(reset)
            }
        }
    }

    /// Whether the pointer is over the open list of dropdown row `row`.
    fn pointer_over_list(&self, row: usize, layout: &SettingsLayout) -> bool {
        let RowWidget::Dropdown(dropdown) = &self.widgets[row] else {
            return false;
        };
        let [x, y] = self.pointer;
        let boxed = layout.dropdown_at_g(self.slot(row), dropdown.count(), self.grow[row]);
        if self.picker_row == Some(row) {
            self.picker_layout(row, layout).panel.contains(x, y)
        } else {
            boxed.list().contains(x, y)
        }
    }

    /// Where the open searchable popup of row `row` is.
    fn picker_layout(&self, row: usize, layout: &SettingsLayout) -> PickerLayout {
        let count = match &self.widgets[row] {
            RowWidget::Dropdown(d) => d.count(),
            _ => 0,
        };
        let bounds = layout
            .dropdown_at_g(self.slot(row), count, self.grow[row])
            .bounds;
        PickerLayout::with_unit(
            bounds,
            layout.picker_unit(),
            self.picker.shown(),
            self.hotkey_hints,
            layout.scale,
        )
    }

    /// The row of the rate slider whose control is under the pointer, if any.
    fn active_slider_under_pointer(&self, layout: &SettingsLayout) -> Option<usize> {
        let row = self.active?;
        let [x, y] = self.pointer;
        if self.row_at(layout, x, y)? != row {
            return None;
        }
        let layout = self.layout_of(row, layout);
        let at = layout.slider(self.slot(row), self.grow[row]);
        (!self.disabled[row] && at.bounds.contains(x, y)).then_some(row)
    }

    /// The slider the player has clicked: the wheel and the arrows change it by one unit.
    pub fn active_slider(&self) -> Option<usize> {
        self.active
    }

    /// Makes slider `row` active (it shows its ring) or, with `None`, lets the active one go.
    pub fn set_active(&mut self, row: Option<usize>) {
        if self.active != row {
            self.active = row;
            self.sync_active(row);
        }
    }

    /// Shows the ring on the slider that is active and on no other.
    fn sync_active(&mut self, active: Option<usize>) {
        for (i, widget) in self.widgets[..self.len].iter_mut().enumerate() {
            if let RowWidget::Slider(s) = widget {
                s.set_focused(active == Some(i));
            }
        }
    }

    /// The wheel over the active slider: a unit per notch of the wheel, up raises, as the
    /// arrows do (with `fine`, as Shift and the arrows: by the slider's step, a rate's notch).
    fn step_slider(
        &mut self,
        row: usize,
        lines: f32,
        fine: bool,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        if lines == 0.0 || lines.is_nan() {
            return None;
        }
        self.focus = row;
        let up = lines < 0.0;
        let step = match (up, fine) {
            (true, false) => SettingsInput::Right,
            (false, false) => SettingsInput::Left,
            (true, true) => SettingsInput::FineRight,
            (false, true) => SettingsInput::FineLeft,
        };
        let steps = (lines.abs().round() as usize).clamp(1, 8);
        let mut action = None;
        for _ in 0..steps {
            action = self.route_widget(row, step, layout).or(action);
        }
        action
    }

    /// Gives `input` to every hold button, shown or not: a release or a move ends a hold
    /// wherever it is.
    fn route_holds(
        &mut self,
        input: SettingsInput,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        let mut action = None;
        for row in 0..self.len {
            if matches!(
                self.widgets[row],
                RowWidget::Hold(_) | RowWidget::SkinActions(_) | RowWidget::Slots(_)
            ) {
                action = self.route_widget(row, input, layout).or(action);
            }
        }
        action
    }

    /// Input while the rename field has the focus: keys type, Enter asks the application,
    /// Escape ends the rename, the wheel scrolls. The rest waits.
    pub(super) fn rename_input(&mut self, input: SettingsInput) -> Option<SettingsAction> {
        let rename = self.rename.as_mut()?;
        let row = rename.row;
        let key = match input {
            SettingsInput::Type(c) => TextFieldInput::Type(c),
            SettingsInput::Erase => TextFieldInput::Erase,
            SettingsInput::EraseWord => TextFieldInput::EraseWord,
            SettingsInput::Activate => return Some(SettingsAction::RenameSubmit { row }),
            SettingsInput::Back => {
                self.end_rename();
                return None;
            }
            SettingsInput::Scroll { lines } => {
                self.scroll += lines * WHEEL_CELLS;
                self.pinned = None;
                return None;
            }
            _ => return None,
        };
        // Only the text matters to a keyboard input.
        let none = TextFieldLayout::new(Rect::default(), false, &Theme::default(), 1.0);
        if rename.field.input(key, &none).is_some() && self.rename_error.take().is_some() {
            rename.field.set_error(false);
            // The error's line goes, and the rows below move back up.
            self.recompute_slots();
        }
        None
    }

    /// Input to the searchable list of dropdown row `row`: closed, the dropdown's own rules
    /// (and an opening opens the popup); open, the search field has the keys.
    fn route_picker(
        &mut self,
        row: usize,
        input: SettingsInput,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        let (slot, grow) = (self.slot(row), self.grow[row]);
        let RowWidget::Dropdown(dropdown) = &self.widgets[row] else {
            return None;
        };
        let count = dropdown.count();
        if !dropdown.is_open() {
            let widget = &mut self.widgets[row];
            let value = route_value_grown(
                widget,
                input,
                layout,
                slot,
                grow,
                self.now_ns,
                self.slide_ns,
                self.toggle_ns,
            );
            if let RowWidget::Dropdown(d) = &self.widgets[row]
                && d.is_open()
            {
                self.picker.open(d.selected());
            }
            return value.map(|value| SettingsAction::Changed { row, value });
        }
        let bounds = layout.dropdown_at_g(slot, count, grow).bounds;
        let popup = PickerLayout::with_unit(
            bounds,
            layout.picker_unit(),
            self.picker.shown(),
            self.hotkey_hints,
            layout.scale,
        );
        // The popup's scrollbar: a press takes hold, moves drag the list, the release lets go.
        let bar = popup.scrollbar(self.picker.matched());
        match input {
            SettingsInput::PointerPress { x, y } if bar.is_scrollable() => {
                let offset = self.picker.first() as f32;
                if let Some(first) = self.picker_bar.press(&bar, offset, x, y) {
                    self.picker.set_first(first.round() as usize);
                    return None;
                }
            }
            SettingsInput::PointerMove { y, .. } if self.picker_bar.is_dragging() => {
                if let Some(first) = self.picker_bar.drag(&bar, y) {
                    self.picker.set_first(first.round() as usize);
                }
                return None;
            }
            SettingsInput::PointerRelease if self.picker_bar.is_dragging() => {
                self.picker_bar.release();
                return None;
            }
            _ => {}
        }
        match input {
            SettingsInput::Type(c) => self.picker.type_char(c),
            SettingsInput::Erase => self.picker.erase(),
            SettingsInput::EraseWord => self.picker.erase_word(),
            SettingsInput::Up => self.picker.up(),
            SettingsInput::Down => self.picker.down(),
            SettingsInput::Scroll { lines } => self.picker.scroll_by(lines),
            SettingsInput::Activate => {
                let option = self.picker.highlighted()?;
                return self.pick(row, option);
            }
            SettingsInput::Back => self.close_picker(row),
            SettingsInput::PointerMove { x, y } => {
                if let Some(slot) = popup.item_at(x, y) {
                    self.picker.highlight_slot(slot);
                }
            }
            SettingsInput::PointerPress { x, y } => {
                if let Some(slot) = popup.item_at(x, y) {
                    self.picker.highlight_slot(slot);
                    let option = self.picker.highlighted()?;
                    return self.pick(row, option);
                }
                // A press on the popup's own parts keeps it open; anywhere else closes it.
                if !popup.panel.contains(x, y) {
                    self.close_picker(row);
                }
            }
            _ => {}
        }
        None
    }

    /// Closes the popup of dropdown row `row` without a choice.
    fn close_picker(&mut self, row: usize) {
        self.picker.close();
        if let RowWidget::Dropdown(d) = &mut self.widgets[row] {
            d.input(
                DropdownInput::Back,
                &DropdownLayout::new(Rect::default(), 0, 1.0),
            );
        }
    }
}
