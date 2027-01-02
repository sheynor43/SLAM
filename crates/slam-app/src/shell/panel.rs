//! The settings panel: opening it, its edits, and what other threads report into it.

use super::*;

impl ShellState {
    /// Opens the data folder in the file manager; without a known folder it only warns.
    /// Opens the log of this run (`logs/slam.log` in the data folder) with the system's
    /// opener.
    fn open_log_file(&self) {
        match &self.data_dir {
            Some(dir) => crate::reveal::open_file(crate::logging::log_path(
                &dir.join(crate::logging::LOG_DIR),
                0,
            )),
            None => tracing::warn!("the data folder is unknown: no log file to open"),
        }
    }

    /// Puts every edited setting back to its default but the folders (the songs folder,
    /// the only path the settings hold), the key bindings included, and shows the new
    /// values on the open panel. The edits are committed, saved and applied as any others
    /// when the panel closes.
    fn reset_all_settings(&mut self) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        reset_all(editing);
        self.rows.forget_custom_rates();
        // The filter row on the screen behind the panel takes the default choices too.
        let choice = editing.song_select.filter_choice();
        self.song_select.set_filter_choice(&choice);
        self.filter_fit = None;
        let Some(panel) = &mut self.panel else {
            return;
        };
        let settings = self.editing.as_ref().unwrap_or(&self.settings);
        // The screen's widgets take their values from the specs: a new screen, left where
        // the old one was.
        let (scroll, pinned) = panel.screen.position();
        let mut screen = self.rows.screen(settings);
        self.rows.refresh(&mut screen, settings);
        skin_manage::set_picker(&self.rows, self.localizer.as_deref(), &mut screen);
        self.otd.refresh(&mut screen);
        screen.set_value_text(Arc::clone(&self.songs_folder));
        if let Some(localizer) = &self.localizer {
            screen.set_search_texts(Rows::search_texts(localizer));
        }
        screen.restore_position(scroll, pinned);
        if let Some(position) = self.settings_page_position {
            screen.restore_page(position);
        }
        *panel.screen = screen;
        self.refresh_updates();
        self.refresh_latency();
        self.refresh_offset_device();
        self.refresh_sounds();
    }

    fn open_data_folder(&self) {
        match &self.data_dir {
            Some(dir) => crate::reveal::open_folder(dir.clone()),
            None => tracing::warn!("the data folder is unknown: nothing to open"),
        }
    }

    /// The audio settings to list the output devices for, once after the settings screen
    /// opened (ADR-0089).
    /// Lists the output devices again if the settings screen is open (ADR-0091).
    pub fn relist_devices(&mut self) {
        if self.editing.is_some() {
            self.device_list_request = true;
        }
    }

    pub fn take_device_list_request(&mut self) -> Option<&crate::settings::Audio> {
        std::mem::take(&mut self.device_list_request).then_some(&self.settings.audio)
    }

    /// Offers the devices of `list` on the device row and on an open settings screen; the
    /// draw thread gets the dropdown made for the same list (ADR-0089).
    pub fn set_devices(&mut self, list: &mut DeviceList) {
        self.rows
            .set_devices(std::mem::take(&mut list.devices), list.saved.as_deref());
        self.measure_pin_menu();
        if let Some(panel) = &mut self.panel {
            let settings = self.editing.as_ref().unwrap_or(&self.settings);
            let (options, selected) = self.rows.device_choice(settings);
            panel
                .screen
                .set_dropdown(rows::device_row(), options, selected);
        }
    }

    /// The settings in force.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The input settings the input thread follows: the open settings screen's edits, else
    /// the ones in force.
    pub fn live_input(&self) -> &InputSettings {
        &self.editing.as_ref().unwrap_or(&self.settings).input
    }

    /// The settings in force with the settings screen's edits: the language switches as it
    /// is picked (ADR-0091).
    pub fn live_settings(&self) -> &Settings {
        self.editing.as_ref().unwrap_or(&self.settings)
    }

    /// The window settings in force: the settings screen's edits count at once, as lazer
    /// applies its layout settings (ADR-0072).
    pub fn live_window(&self) -> &crate::settings::model::Window {
        &self.editing.as_ref().unwrap_or(&self.settings).window
    }

    /// The options of the settings screen's rows.
    pub fn rows(&self) -> &Rows {
        &self.rows
    }

    /// The settings the player changed, to write to the file, once. Taking them is up to
    /// the update thread, which hands them to the saver thread.
    pub fn take_save_request(&mut self) -> Option<Box<Settings>> {
        self.save_request.take()
    }

    /// Puts back a request the saver could not take yet.
    pub fn requeue_save_request(&mut self, settings: Box<Settings>) {
        // A newer request wins.
        self.save_request.get_or_insert(settings);
    }

    /// Commits the edits of a settings screen still open, as closing it does.
    pub fn commit_editing(&mut self) {
        let associations = self.settings.general.file_associations;
        let _ = commit_settings(
            &mut self.settings,
            &mut self.editing,
            &mut self.save_request,
        );
        self.follow_file_associations(associations);
    }

    /// Whether the settings panel is open or opening, and so takes the input.
    pub fn settings_open(&self) -> bool {
        self.panel.as_ref().is_some_and(|p| p.motion.is_open())
    }

    /// Whether the settings panel is at the section of `row`, in the panel shown: SLAM's,
    /// or stable's with its own sections (ADR-0320).
    pub(super) fn panel_at(&self, row: Row) -> bool {
        self.panel.as_ref().is_some_and(|p| {
            let section = if p.screen.is_stable() {
                rows::stable::section_index(row)
            } else {
                Some(row.section())
            };
            section == Some(p.screen.section())
        })
    }

    /// Whether `events` press the settings panel's hotkey.
    pub fn toggles_settings(&mut self, events: &[InputEvent]) -> bool {
        let mut modifiers = self.modifiers;
        events.iter().any(|event| {
            track(&mut modifiers, event.kind);
            hotkey_of(&self.settings, modifiers, event.kind) == Some(KeySlot::ToggleSettings)
        })
    }

    /// Whether the settings panel may open over the screen shown: not over the play
    /// itself, only its pause or fail menu (ADR-0095).
    pub fn settings_allowed(&self) -> bool {
        match self.stack.top() {
            AppScreen::Play(_) => self.play_menu,
            AppScreen::Loader(_) | AppScreen::HudEditor(_) => false,
            _ => true,
        }
    }

    /// Opens the settings panel over the screen shown, or, open, starts closing it.
    /// Allocates on opening, as a navigation.
    pub(super) fn toggle_settings(&mut self, now_ns: u64) {
        if self.settings_open() {
            self.close_settings(now_ns);
        } else if self.settings_allowed() {
            self.open_settings(now_ns);
        }
    }

    /// Opens the settings panel with the settings in force to edit, or turns a closing one
    /// back. Allocates.
    pub(super) fn open_settings(&mut self, now_ns: u64) {
        if std::mem::take(&mut self.presets_due) {
            self.list_presets_for(self.settings.skin.name.clone());
        }
        // A toolbar popup's edits are committed first: the panel starts from the settings
        // in force (ADR-0168).
        self.close_popup();
        if let Some(panel) = &mut self.panel {
            if !panel.motion.is_open() {
                panel.pressed_outside = false;
                panel.motion.reopen(now_ns);
                self.editing = Some(self.settings.clone());
            }
            return;
        }
        self.editing = Some(self.settings.clone());
        self.measure_hints();
        let mut screen = self.rows.screen(&self.settings);
        self.rows.refresh(&mut screen, &self.settings);
        skin_manage::set_picker(&self.rows, self.localizer.as_deref(), &mut screen);
        self.otd.panel_opened();
        self.otd_text_sources();
        self.otd.refresh(&mut screen);
        screen.set_value_text(Arc::clone(&self.songs_folder));
        if let Some(localizer) = &self.localizer {
            screen.set_search_texts(Rows::search_texts(localizer));
        }
        let (scroll, pinned) = self.settings_position;
        screen.restore_position(scroll, pinned);
        if let Some(position) = self.settings_page_position {
            screen.restore_page(position);
        }
        self.panel = Some(Panel {
            screen: Box::new(screen),
            motion: PanelMotion::opening(now_ns, &self.theme),
            pressed_outside: false,
        });
        self.refresh_updates();
        self.refresh_key_page();
        self.refresh_latency();
        self.refresh_offset_device();
        self.refresh_sounds();
        self.device_list_request = true;
    }

    /// Commits the edits and starts sliding the panel out; it goes when out of sight.
    pub(super) fn close_settings(&mut self, now_ns: u64) {
        let Some(panel) = &mut self.panel else {
            return;
        };
        panel.motion.close(now_ns);
        self.settings_closed = true;
        self.toolbar_drag = None;
        self.toolbar_parting = None;
        let associations = self.settings.general.file_associations;
        if commit_settings(
            &mut self.settings,
            &mut self.editing,
            &mut self.save_request,
        ) {
            self.settings_changed = true;
        }
        self.follow_file_associations(associations);
    }

    /// Whether the settings panel closed with changes since last asked: a play running takes
    /// the ones it was prepared with anew (ADR-0096).
    pub fn take_settings_changed(&mut self) -> bool {
        std::mem::take(&mut self.settings_changed)
    }

    /// The open settings panel's screen.
    pub fn settings_screen(&self) -> Option<&SettingsScreen> {
        self.panel.as_ref().map(|p| &*p.screen)
    }

    /// The window changed itself from `before` to `after` (ADR-0071, ADR-0073), each a
    /// state and a windowed position: keeps the fields it changed in the settings, and
    /// only those, so an edit of another field in the same tick stands. A new mode
    /// (Alt+Enter, F11) is saved at once, as lazer's `CycleMode` changes its `WindowMode`
    /// setting; returns whether anything else changed, which the caller saves once the
    /// window settles. Allocates for a save only: a rare action of the player, as
    /// [`ShellState::toggle_fps`]. An open settings screen's copy follows on its own, or
    /// closing the screen would undo the change.
    pub fn window_reported(
        &mut self,
        before: (WindowState, [f32; 2]),
        after: (WindowState, [f32; 2]),
    ) -> bool {
        let ((was, was_at), (state, position)) = (before, after);
        let take = |window: &mut crate::settings::model::Window| {
            if state.mode != was.mode {
                window.mode = state.mode;
            }
            if state.display != was.display {
                window.display = state.display;
            }
            if state.windowed_size != was.windowed_size {
                window.windowed_size = state.windowed_size;
            }
            if position != was_at {
                window.windowed_position = position;
            }
        };
        if let Some(editing) = &mut self.editing {
            take(&mut editing.window);
        }
        let before = self.settings.window;
        take(&mut self.settings.window);
        // A mode the window switched to by itself, new to the settings in force. Compared
        // with `was` too: while the settings screen's edit is applied, the settings in
        // force may hold another mode that no report should save again.
        if state.mode != was.mode && before.mode != state.mode {
            self.save_request = Some(Box::new(self.settings.clone()));
            return false;
        }
        before != self.settings.window
    }

    /// Queues the settings in force for the file. Allocates.
    pub fn save_settings(&mut self) {
        self.save_request = Some(Box::new(self.settings.clone()));
    }

    /// Keeps the metronome as the player set it on the practice bar, and saves the settings.
    /// Allocates for the save: a rare action of the player.
    pub fn keep_metronome(&mut self, metronome: slam_play::metronome::MetronomeConfig) {
        self.settings.metronome = metronome;
        if let Some(editing) = &mut self.editing {
            editing.metronome = metronome;
        }
        self.save_settings();
    }

    /// Shows or hides the FPS counter and saves the settings, as lazer's
    /// `ToggleFPSDisplay`. An open settings screen shows the change. Allocates for the save:
    /// a rare action of the player, as navigation (ADR-0060).
    pub fn toggle_fps(&mut self) {
        let show = !self.settings.frame.show_fps;
        self.settings.frame.show_fps = show;
        if let Some(editing) = &mut self.editing {
            editing.frame.show_fps = show;
        }
        if let (Some(panel), Some(row)) = (
            &mut self.panel,
            Row::ALL.iter().position(|r| *r == Row::ShowFps),
        ) {
            panel.screen.set_toggle(row, show);
        }
        self.save_request = Some(Box::new(self.settings.clone()));
    }

    /// Shows or hides the table of scores and saves the settings, as lazer's
    /// `ToggleInGameLeaderboard`. Allocates for the save, as [`ShellState::toggle_fps`].
    pub(super) fn toggle_leaderboard(&mut self) {
        let show = !self.settings.hud.leaderboard;
        self.settings.hud.leaderboard = show;
        if let Some(editing) = &mut self.editing {
            editing.hud.leaderboard = show;
        }
        self.save_request = Some(Box::new(self.settings.clone()));
    }

    /// Whether the tablet daemon has answered (or failed to) since the panel opened: for
    /// tests that measure only after the answer was taken.
    #[doc(hidden)]
    pub fn tablet_daemon_answered(&self) -> bool {
        self.otd.has_answer()
    }

    /// A display of `hz`: for the screenshots, which have no window.
    #[doc(hidden)]
    pub fn set_screenshot_refresh_rate(&mut self, hz: f32) {
        self.window_refresh = slam_input::WindowRefresh::fixed(hz);
    }

    /// Stops the tablet page from asking a daemon: for the screenshots.
    #[doc(hidden)]
    pub fn disable_tablet_daemon(&mut self) {
        self.otd.disable_daemon();
    }

    /// Puts the tablet page in a state of the screenshots' fake daemon, and the filter
    /// `expand` open. Does nothing without an open panel.
    #[doc(hidden)]
    pub fn demo_tablet(&mut self, step: TabletDemo, expand: Option<u8>) {
        self.otd.demo(step);
        let summary = self.otd.summary();
        self.otd
            .set_extra_name(Row::ConfigureTablet as usize, &summary);
        if let Some(panel) = &mut self.panel {
            self.otd.refresh(&mut panel.screen);
            if let Some(f) = expand {
                panel
                    .screen
                    .set_filter_expanded(otd::OtdRow::Filter(f).index(), true);
            }
        }
    }

    /// Refresh cached names immediately, without reopening the panel or touching the draft.
    pub(super) fn refresh_tablet_language(&mut self) {
        if self.panel.is_none() {
            return;
        }
        self.otd_text_sources();
        if let Some(panel) = &mut self.panel {
            self.otd.refresh(&mut panel.screen);
        }
    }

    /// Gives the tablet page the language and the fonts its texts are built and measured
    /// with, and the tablet name for the input section's button.
    fn otd_text_sources(&mut self) {
        let Some(localizer) = &self.localizer else {
            return;
        };
        let measure = self.fonts.as_ref().map(|fonts| {
            let (fonts, layout) = (Arc::clone(fonts), self.settings_layout);
            Box::new(move |text: &str, icon: bool| {
                slam_ui::settings_screen::measure_chip(Arc::clone(&fonts), &layout, text, icon)
            }) as otd::ChipMeasure
        });
        self.otd.set_text_sources(Arc::clone(localizer), measure);
        let summary = self.otd.summary();
        self.otd
            .set_extra_name(Row::ConfigureTablet as usize, &summary);
    }

    /// The refresh rate of the display the window is on, 0 when not known.
    pub(super) fn refresh_hz(&self) -> f64 {
        self.rows.refresh_hz()
    }

    /// Takes the refresh rate of the display the window is on, and shows the rates it makes
    /// on the open settings panel. Does not allocate.
    pub(super) fn follow_refresh_rate(&mut self) {
        if self.rows.set_refresh_hz(self.window_refresh.hz())
            && let Some(panel) = &mut self.panel
        {
            self.rows.refresh(
                &mut panel.screen,
                self.editing.as_ref().unwrap_or(&self.settings),
            );
        }
    }

    /// Takes the newest display lists, if any, and shows them on the open settings panel.
    /// The old lists go back to the `slam-displays` thread.
    pub(super) fn receive_displays(&mut self) {
        let Some(link) = &mut self.displays else {
            return;
        };
        let Some(mut lists) = link.take() else {
            return;
        };
        self.rows.swap_displays(&mut lists);
        let infos = lists
            .names
            .iter()
            .zip(&lists.displays)
            .map(|(name, d)| otd::screens::DisplayInfo {
                name: name.clone(),
                bounds: d.bounds,
            })
            .collect();
        link.give_back(lists);
        self.measure_pin_menu();
        self.otd.set_displays(infos);
        if self.panel.is_some() {
            // New names may wrap differently.
            self.measure_hints();
        }
        if let Some(panel) = &mut self.panel {
            self.rows.refresh(
                &mut panel.screen,
                self.editing.as_ref().unwrap_or(&self.settings),
            );
            self.otd.refresh(&mut panel.screen);
        }
    }

    /// Sends the checks that are due, takes the updater's news, shows it on the open settings
    /// panel and in a toast (ADR-0185). Does not allocate when nothing changed.
    pub(super) fn receive_updates(&mut self, now_ns: u64) {
        let settings = self.settings.updates;
        let playing = matches!(self.stack.top(), AppScreen::Play(_) | AppScreen::Loader(_));
        self.updates
            .tick(settings.check, settings.channel, now_ns, playing);
        let polled = self.updates.poll();
        if let Some(variant) = polled.toast {
            self.show_notice(variant, now_ns);
        }
        if polled.installed {
            crate::update::request_restart();
            self.quit_request = true;
        }
        if polled.changed {
            self.notifications.invalidate();
            self.refresh_updates();
        }
    }

    /// Shows the updater's state on the settings panel's rows.
    fn refresh_updates(&mut self) {
        let (Some(panel), Some(localizer)) = (&mut self.panel, &self.localizer) else {
            return;
        };
        if let Some(row) = Row::ALL.iter().position(|r| *r == Row::UpdatesStatus) {
            self.otd
                .set_extra_name(row, &self.updates.status_text(localizer));
        }
        self.otd.refresh(&mut panel.screen);
        self.updates.refresh(&mut panel.screen);
    }

    /// Shows the output latency of the buffer size on the open panel's line under it
    /// (ADR-0210). Allocates: call it when the buffer size, the output's rate or the panel
    /// changes.
    fn refresh_latency(&mut self) {
        let (Some(panel), Some(localizer)) = (&mut self.panel, &self.localizer) else {
            return;
        };
        let settings = self.editing.as_ref().unwrap_or(&self.settings);
        let text = rows::latency_text(localizer, settings.audio.buffer_frames, self.audio_rate);
        self.otd.set_extra_name(Row::BufferLatency as usize, &text);
        self.otd.refresh(&mut panel.screen);
    }

    /// Tells the settings which device the output plays to (ADR-0231): the offset row edits
    /// its entry. Does nothing while it is the same device; allocates only when it changes.
    pub fn set_output_device(&mut self, device: &rows::OutputDevice) {
        if self.rows.output_device() == device {
            return;
        }
        self.rows.set_output_device(device.clone());
        if let Some(panel) = &mut self.panel {
            let settings = self.editing.as_ref().unwrap_or(&self.settings);
            self.rows.refresh(&mut panel.screen, settings);
        }
        self.refresh_offset_device();
    }

    /// Shows the device the offset row edits on the open panel's line under it (ADR-0231).
    /// Allocates: call it when the device or the panel changes.
    fn refresh_offset_device(&mut self) {
        let (Some(panel), Some(localizer)) = (&mut self.panel, &self.localizer) else {
            return;
        };
        let text = self.rows.offset_device_text(localizer);
        self.otd.set_extra_name(Row::OffsetDevice as usize, &text);
        self.otd.refresh(&mut panel.screen);
    }

    /// Tells the settings which rate the output runs at (0: not open), for the latency line.
    pub fn set_audio_rate(&mut self, rate: u32) {
        if self.audio_rate != rate {
            self.audio_rate = rate;
            self.refresh_latency();
        }
    }

    /// Shows the key bindings page's texts on the open panel: the conflicts, the key names
    /// the page's search looks in and the nav button's summary. Allocates: call it when a
    /// binding changes or the panel opens.
    fn refresh_key_page(&mut self) {
        let (Some(panel), Some(editing), Some(localizer)) =
            (&mut self.panel, &self.editing, &self.localizer)
        else {
            return;
        };
        let texts = keybinds::page_texts(editing, localizer);
        if let Some(row) = Row::ALL.iter().position(|r| *r == Row::KeyBindings) {
            self.otd.set_extra_name(row, &texts.summary);
        }
        self.otd.refresh(&mut panel.screen);
        panel.screen.set_key_conflicts(texts.conflicts);
        panel.screen.set_key_texts(texts.keys);
    }

    /// A press on an updater row (ADR-0185).
    fn press_updates(&mut self, row: Row) {
        match row {
            Row::UpdatesStatus => self.updates.check(self.live_settings().updates.channel),
            Row::UpdatesInstall => self.updates.download(),
            Row::UpdatesRestart => self.updates.install(),
            _ => {}
        }
    }

    /// Takes the OpenTabletDriver worker's news and shows it on the open settings panel
    /// (ADR-0166).
    pub(super) fn receive_otd(&mut self, now_ns: u64) {
        let Some(panel) = &mut self.panel else {
            return;
        };
        if panel.screen.page_section() == Some(otd::SECTION) && self.otd.is_live() {
            let cursor = self
                .pointer
                .as_ref()
                .and_then(|p| otd::desktop_cursor(p.position(), p.origin()));
            self.otd.update_pen(cursor, &mut panel.screen);
        }
        if self.otd.poll(now_ns) {
            let summary = self.otd.summary();
            self.otd
                .set_extra_name(Row::ConfigureTablet as usize, &summary);
            self.otd.refresh(&mut panel.screen);
        }
    }

    /// Gives `events` to the top screen and applies what it asks for at `now_ns`. Stops at
    /// the first exit.
    /// Gives `input` to the open settings panel: its screen, laid out where the panel is
    /// now, or, outside the panel, a press and release that close it (ADR-0095).
    pub(super) fn panel_input(&mut self, input: ScreenInput, now_ns: u64) {
        if input == ScreenInput::Paste {
            // The window's thread reads the clipboard; the text comes back to `tick`.
            self.paste_target = PasteTarget::Settings;
            self.clipboard.request_paste();
            return;
        }
        let Some(panel) = &mut self.panel else {
            return;
        };
        panel
            .screen
            .set_shift(mods_of(self.modifiers).contains(Mods::SHIFT));
        let width = self.settings_layout.width();
        let shift = panel.motion.shift(now_ns, width);
        let outside = |x: f32| x >= width + shift;
        match input {
            ScreenInput::Common(SongSelectInput::PointerPress { x, .. }) => {
                panel.pressed_outside = outside(x);
                if panel.pressed_outside {
                    return;
                }
            }
            ScreenInput::Release if panel.pressed_outside => {
                panel.pressed_outside = false;
                if outside(self.cursor[0]) {
                    self.close_settings(now_ns);
                }
                return;
            }
            // Each language choice rebuilds the interface; a held arrow must not keep
            // queuing builds while a previous choice is settling (ADR-0223).
            ScreenInput::Repeat(SongSelectInput::Left | SongSelectInput::Right)
                if Row::ALL.get(panel.screen.focus()) == Some(&Row::Language) =>
            {
                return;
            }
            _ => {}
        }
        let layout = self.settings_layout.shifted(shift);
        // Shift with an arrow steps a slider by its step.
        let fine = self.modifiers & 12 != 0;
        let action = settings_input(input)
            .map(|input| match input {
                SettingsInput::Left if fine => SettingsInput::FineLeft,
                SettingsInput::Right if fine => SettingsInput::FineRight,
                SettingsInput::Scroll { lines } if fine => SettingsInput::FineScroll { lines },
                other => other,
            })
            .and_then(|input| panel.screen.input(input, &layout));
        self.sync_text_fields();
        self.settings_action(action, now_ns);
    }

    /// After the panel's text fields changed: measures them, and hands what a copy or cut
    /// selected to the clipboard.
    pub(super) fn sync_text_fields(&mut self) {
        let Some(panel) = &mut self.panel else {
            return;
        };
        if let Some(measure) = &mut self.edit_measure {
            measure.sync(&mut panel.screen, &self.settings_layout);
        }
        if let Some(clip) = panel.screen.take_clip() {
            self.clipboard.copy(clip.as_str());
        }
    }

    /// Does what the settings screen asked for: an edit, a press, the close.
    pub(super) fn settings_action(&mut self, action: Option<SettingsAction>, now_ns: u64) {
        if self.sounds_action(action.as_ref()) {
            return;
        }
        let Some(panel) = &mut self.panel else {
            return;
        };
        let screen = &mut panel.screen;
        match action {
            Some(action @ (SettingsAction::Changed { .. } | SettingsAction::Reset { .. })) => {
                use crate::menu_sounds::MenuSound;
                // A reset puts the row's default in; then it is a change like any other.
                let (row, value, reset) = match action {
                    SettingsAction::Changed { row, value } => (row, Some(value), false),
                    SettingsAction::Reset { row } => (row, self.rows.default_value(row), true),
                    _ => return,
                };
                let Some(value) = value else {
                    return;
                };
                if otd::OtdRow::at(row).is_some() && reset {
                    return;
                }
                if reset {
                    self.ui_sounds.push(MenuSound::HoldDone);
                } else {
                    let at = screen.slider_fraction(row).unwrap_or(0.5);
                    self.ui_sounds.push_at(sound_watch::of_value(value), at);
                }
                if let Some(row) = otd::OtdRow::at(row) {
                    self.otd.apply(row, value);
                    self.otd.refresh(screen);
                } else if let Some(editing) = &mut self.editing {
                    let value = if reset {
                        self.rows.apply_reset(editing, row, value)
                    } else {
                        self.rows.apply(editing, row, value);
                        value
                    };
                    if reset {
                        screen.set_value(row, value);
                    }
                    self.rows.refresh(screen, editing);
                    // "Custom" puts the caret into its field.
                    if !reset && let Some(field) = self.rows.custom_field(row, value) {
                        screen.begin_field(field);
                    }
                    if row == rows::skin_row() {
                        let skin = editing.skin.name.clone();
                        self.list_presets_for(skin);
                        self.offer_lazer_layout();
                    }
                    if Row::ALL.get(row) == Some(&Row::BufferFrames) {
                        self.refresh_latency();
                    }
                    if Row::ALL.get(row) == Some(&Row::OffsetPerDevice) {
                        self.refresh_offset_device();
                    }
                    // The layouts screen under the panel shows the layout picked here as
                    // the active one at once (ADR-0313).
                    if Row::ALL.get(row) == Some(&Row::ResultsLayout) {
                        self.show_results_rows(None, now_ns);
                    }
                }
            }
            Some(SettingsAction::Slot { row, slot }) if otd::OtdRow::at(row).is_some() => {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                if let Some(row) = otd::OtdRow::at(row) {
                    self.otd.press_slot(row, slot);
                }
                self.otd.refresh(screen);
            }
            Some(SettingsAction::Area {
                row, size, centre, ..
            }) if otd::OtdRow::at(row) == Some(otd::OtdRow::Area) => {
                self.otd.set_tablet_area(size, centre);
                self.otd.refresh(screen);
            }
            Some(SettingsAction::Number { row, field, value })
                if otd::OtdRow::at(row).is_some() =>
            {
                if let Some(row) = otd::OtdRow::at(row) {
                    self.otd.set_number(row, usize::from(field), value);
                }
                self.otd.refresh(screen);
            }
            Some(SettingsAction::Pressed { row }) if otd::OtdRow::at(row).is_some() => {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                if let Some(row) = otd::OtdRow::at(row)
                    && self.otd.press(row) == otd::Pressed::Download
                {
                    self.feedback_request = Some(crate::feedback::Kind::OpenTabletDriver);
                }
                self.otd.refresh(screen);
            }
            Some(SettingsAction::Pressed { row })
                if Row::ALL.get(row).is_some_and(|row| row.is_updater_button()) =>
            {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.press_updates(Row::ALL[row]);
                self.refresh_updates();
            }
            Some(SettingsAction::Pressed { row })
                if Row::ALL.get(row) == Some(&Row::QuickSetup) =>
            {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.welcome.request = Some(0);
            }
            Some(SettingsAction::Pressed { row }) if Row::ALL.get(row) == Some(&Row::Documents) => {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.welcome.request = Some(super::welcome::DOCUMENTS_STEP);
            }
            Some(SettingsAction::Pressed { row })
                if Row::ALL.get(row) == Some(&Row::OpenDataFolder) =>
            {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.open_data_folder();
            }
            Some(SettingsAction::Pressed { row })
                if Row::ALL.get(row) == Some(&Row::MoveDataFolder) =>
            {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.data_move.pick();
            }
            Some(SettingsAction::Pressed { row })
                if Row::ALL.get(row) == Some(&Row::OpenLogFile) =>
            {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.open_log_file();
            }
            Some(SettingsAction::Pressed { row })
                if Row::ALL.get(row) == Some(&Row::ToolbarResetLayout) =>
            {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.reset_toolbar_layout();
            }
            Some(SettingsAction::Pressed { row }) if Row::ALL.get(row) == Some(&Row::ResetAll) => {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::HoldDone);
                self.reset_all_settings();
            }
            Some(SettingsAction::Pressed { row })
                if Row::ALL.get(row) == Some(&Row::SongsFolder) =>
            {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.pick_folder();
            }
            Some(SettingsAction::Pressed { row })
                if Row::ALL.get(row) == Some(&Row::SkinBuilder) =>
            {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.builder_request = true;
            }
            Some(SettingsAction::Pressed { row })
                if Row::ALL.get(row) == Some(&Row::HudLayouts) =>
            {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.layouts_request = true;
            }
            Some(SettingsAction::Pressed { row })
                if Row::ALL.get(row) == Some(&Row::ResultsLayouts) =>
            {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.results_layouts_request = true;
            }
            Some(SettingsAction::Pressed { row })
                if Row::ALL.get(row).and_then(|row| row.feedback()).is_some() =>
            {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.feedback_request = Row::ALL.get(row).and_then(|row| row.feedback());
            }
            Some(
                action @ (SettingsAction::KeyCaptured { .. }
                | SettingsAction::KeyCleared { .. }
                | SettingsAction::Pressed { .. }
                | SettingsAction::ConflictResolved { .. }),
            ) => {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                if let Some(editing) = &mut self.editing {
                    keybinds::apply(screen, editing, action);
                }
                self.refresh_key_page();
            }
            Some(SettingsAction::Skin { action, .. }) => {
                self.ui_sounds.push(match action {
                    slam_ui::settings_screen::SkinAction::Delete => {
                        crate::menu_sounds::MenuSound::HoldDone
                    }
                    _ => crate::menu_sounds::MenuSound::Click,
                });
                self.skin_action(action, now_ns);
            }
            Some(SettingsAction::RenameSubmit { .. }) => self.skin_rename_submit(now_ns),
            Some(SettingsAction::Close) => self.close_settings(now_ns),
            // The tablet page's actions are wired with the page (ADR-0213).
            Some(
                SettingsAction::Slot { .. }
                | SettingsAction::Area { .. }
                | SettingsAction::Number { .. }
                | SettingsAction::Expanded { .. },
            )
            | None => {}
        }
    }
}

/// Puts every setting back to its default but the folders. Of the paths the settings hold
/// only the songs folder is kept.
pub(crate) fn reset_all(settings: &mut Settings) {
    let paths = settings.paths.clone();
    let welcome_seen = settings.general.welcome_seen;
    let legal_accepted = settings.general.legal_accepted;
    *settings = Settings {
        paths,
        ..Settings::default()
    };
    // It was shown already.
    settings.general.welcome_seen = welcome_seen;
    settings.general.legal_accepted = legal_accepted;
}

/// Makes the edited settings the ones in force, and asks for them to be saved, if they
/// differ. The sliders' values are rounded to their steps first.
pub(super) fn commit_settings(
    settings: &mut Settings,
    editing: &mut Option<Settings>,
    save_request: &mut Option<Box<Settings>>,
) -> bool {
    let Some(mut edited) = editing.take() else {
        return false;
    };
    // The songs folder is the library's: it may have changed while the screen was open.
    edited.paths.songs.clone_from(&settings.paths.songs);
    round_for_save(&mut edited);
    if edited == *settings {
        return false;
    }
    *settings = edited.clone();
    *save_request = Some(Box::new(edited));
    true
}

/// Whether the play screen goes: the player quit, or the results show (a second after
/// passing, as lazer's `progressToResults`).
/// The settings panel over the screens (ADR-0095).
pub(super) struct Panel {
    pub(super) screen: Box<SettingsScreen>,
    pub(super) motion: PanelMotion,
    /// The primary button went down outside the panel: its release outside closes it, as
    /// lazer's `OsuFocusedOverlayContainer`.
    pressed_outside: bool,
}
