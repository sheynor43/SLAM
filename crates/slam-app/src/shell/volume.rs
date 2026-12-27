//! The volume overlay: its keys, its wheel and the levels it sets.

use super::*;

impl ShellState {
    /// Hides the volume overlay once it waited, saves what it changed then, and puts it
    /// into the snapshot (ADR-0145). The save allocates: once per use of the overlay.
    pub(super) fn tick_volume(&mut self, now_ns: u64, snapshot: &mut ShellSnapshot) {
        self.volume.set_animation(&self.theme);
        let layout = self.volume_layout(now_ns);
        let [x, y] = self.cursor;
        self.volume.hover(x, y, &layout, now_ns);
        self.volume.tick(now_ns);
        if self.volume.take_save() {
            self.save_settings();
        }
        let style = self.live_settings().general.volume_overlay;
        let (edge, meter_style) = match style {
            slam_ui::volume::OverlayStyle::Rings => (
                slam_ui::volume::Edge::Left,
                slam_ui::volume::MeterStyle::Rings,
            ),
            slam_ui::volume::OverlayStyle::Pill => (
                slam_ui::volume::Edge::Top,
                slam_ui::volume::MeterStyle::Pill,
            ),
        };
        snapshot.volume = self.volume.frame(edge, meter_style, &self.volume_levels());
        self.refresh_toast_geometry();
        if self.toast.is_shown() {
            let layout = self
                .toast
                .layout_at(self.size[0], self.size[1], &self.theme, now_ns);
            self.toast.pointer(x, y, &layout, now_ns);
        }
        self.toast.tick(now_ns);
        snapshot.toast = self.toast.frame();
        snapshot.toast_text.clone_from(&self.toast_text);
    }

    /// Whether the sound is muted by the volume overlay (ADR-0145).
    pub fn volume_muted(&self) -> bool {
        self.volume.muted()
    }

    /// What the music's volume is multiplied by at `now_ns`: the inactive window's volume
    /// while the window is out of focus and the setting is on, easing there and back.
    pub fn music_scale(&mut self, now_ns: u64) -> f32 {
        let focused = self
            .pointer
            .as_ref()
            .is_none_or(|pointer| pointer.keyboard_focused());
        let audio = &self.live_settings().audio;
        let quiet = audio.quieter_unfocused && !focused;
        let level = if audio.unfocused_volume.is_finite() {
            audio.unfocused_volume.clamp(0.0, 1.0) as f32
        } else {
            1.0
        };
        let ease = slam_ui::anim::ease_out_quint;
        self.unfocused
            .aim(f32::from(u8::from(quiet)), now_ns, UNFOCUSED_FADE_NS, ease);
        let away = self.unfocused.at(now_ns, UNFOCUSED_FADE_NS, ease);
        1.0 - away * (1.0 - level)
    }

    /// Whether the volume overlay changed a level that is not saved yet; forgets it. For
    /// the window closing (ADR-0145).
    pub fn take_volume_unsaved(&mut self) -> bool {
        self.volume.take_unsaved()
    }

    /// Watches the input for the volume overlay while the play has it (ADR-0145): the
    /// play has no use for the wheel or the volume hotkeys.
    pub fn watch_volume(&mut self, events: &[InputEvent], now_ns: u64) {
        for event in events {
            self.volume_input(event.kind, now_ns);
            // The results take their own clicks; the toast still shows the file.
            self.toast_input(event.kind, now_ns);
        }
    }

    /// Where the volume overlay's meters are in the window (ADR-0145).
    pub(super) fn volume_layout(&self, now_ns: u64) -> VolumeLayout {
        self.volume.redesigned_layout(
            self.live_settings().general.volume_overlay,
            self.size[0],
            self.size[1],
            &self.theme,
            now_ns,
        )
    }

    /// The levels the volume overlay shows, in `Meter::ALL` order: the settings screen's
    /// edits while it is open, so that the overlay starts from what its sliders show.
    pub(super) fn volume_levels(&self) -> Levels {
        let audio = &self.live_settings().audio;
        [
            audio.hitsound_volume,
            audio.effects_volume,
            audio.master_volume,
            audio.music_volume,
        ]
    }

    /// Takes the levels the volume overlay changed from `before`: into the settings in
    /// force, the ones being edited and the open settings screen's sliders. Only the meters
    /// that changed are written, so the screen's unsaved edits of the others stay. Applied
    /// to the sound by the next tick's settings sync; saved when the overlay hides.
    pub(super) fn set_volume_levels(&mut self, before: Levels, levels: Levels) {
        fn level(audio: &mut crate::settings::Audio, meter: usize) -> &mut f64 {
            match meter {
                0 => &mut audio.hitsound_volume,
                1 => &mut audio.effects_volume,
                2 => &mut audio.master_volume,
                _ => &mut audio.music_volume,
            }
        }
        const ROWS: [Row; 4] = [
            Row::HitsoundVolume,
            Row::EffectsVolume,
            Row::MasterVolume,
            Row::MusicVolume,
        ];
        for meter in 0..levels.len() {
            if levels[meter] == before[meter] {
                continue;
            }
            if !matches!(self.stack.top(), AppScreen::Play(_)) {
                self.ui_sounds.push_at(
                    crate::menu_sounds::MenuSound::SliderStep,
                    levels[meter] as f32,
                );
            }
            *level(&mut self.settings.audio, meter) = levels[meter];
            if let Some(editing) = &mut self.editing {
                *level(&mut editing.audio, meter) = levels[meter];
            }
            if let Some(panel) = &mut self.panel
                && let Some(index) = Row::ALL.iter().position(|r| *r == ROWS[meter])
            {
                panel.screen.set_slider(index, levels[meter] * 100.0);
            }
        }
    }

    /// The volume overlay's share of the input (ADR-0145), as lazer's: Alt + wheel
    /// anywhere, the wheel over a shown meter, the volume hotkeys; the pointer over it is
    /// only watched. Returns whether it took `kind`.
    pub(super) fn volume_input(&mut self, kind: InputKind, now_ns: u64) -> bool {
        self.volume.set_animation(&self.theme);
        self.track_modifiers(kind);
        // A key row that listens takes every key, the volume ones too.
        let listening = self
            .panel
            .as_ref()
            .filter(|p| p.motion.is_open())
            .and_then(|p| p.screen.listening_row())
            .is_some()
            || self.welcome.waiting.is_some();
        if listening {
            return false;
        }
        match kind {
            InputKind::MouseMove { x, y } => {
                self.cursor = [x * self.pixels_per_point, y * self.pixels_per_point];
                let layout = self.volume_layout(now_ns);
                self.volume
                    .pointer(self.cursor[0], self.cursor[1], &layout, now_ns);
                false
            }
            // A horizontal wheel has no volume to change.
            InputKind::MouseWheel { y: 0.0, .. } => false,
            // Over the main menu's tile of links the wheel changes the link: down to the
            // next one.
            InputKind::MouseWheel { y, .. }
                if !self.mods().contains(Mods::ALT) && self.on_menu_links() =>
            {
                let layout = self.layout;
                if let AppScreen::Menu(menu) = self.stack.top_mut() {
                    menu.input(MenuInput::Wheel { notches: -y }, &layout, now_ns);
                }
                true
            }
            InputKind::MouseWheel { y, .. } => {
                let amount = f64::from(y);
                // Whole notches from a wheel, fractions from a touchpad.
                let precise = amount.fract() != 0.0;
                let before = self.volume_levels();
                let mut levels = before;
                let taken = if self.mods().contains(Mods::ALT) {
                    self.volume.adjust(&mut levels, amount, precise, now_ns);
                    true
                } else if self.notifications.panel.is_open() || self.welcome_open() {
                    false
                } else {
                    let layout = self.volume_layout(now_ns);
                    let [x, y] = self.cursor;
                    if self
                        .volume
                        .wheel_over(&mut levels, amount, precise, x, y, &layout, now_ns)
                    {
                        true
                    } else if matches!(self.stack.top(), AppScreen::Menu(_))
                        && !self.settings_open()
                        && !self.toolbar.popup_open()
                        && !self.toolbar.pin_menu_open()
                        && !self.toolbar.player_open()
                        && !(self.toolbar_wanted(now_ns)
                            && self.theme.pinned_style == slam_ui::toolbar::PinnedStyle::Chips
                            && matches!(
                                self.toolbar_input_layout().target_at(x, y),
                                Some(slam_ui::toolbar::Target::Pin(_))
                            ))
                    {
                        self.volume.show(now_ns);
                        self.volume.adjust(&mut levels, amount, precise, now_ns);
                        true
                    } else {
                        false
                    }
                };
                if levels != before {
                    self.set_volume_levels(before, levels);
                }
                taken
            }
            InputKind::Key {
                scancode,
                down: true,
            }
            | InputKind::KeyRepeat { scancode } => {
                let repeat = matches!(kind, InputKind::KeyRepeat { .. });
                let pressed = InputKind::Key {
                    scancode,
                    down: true,
                };
                let step = match self.hotkey(pressed) {
                    Some(KeySlot::VolumeUp) => 1.0,
                    Some(KeySlot::VolumeDown) => -1.0,
                    // Only the volume itself repeats while held, as lazer's.
                    Some(KeySlot::VolumePrevious) if !repeat => {
                        return self.volume.step_meter(false, now_ns);
                    }
                    Some(KeySlot::VolumeNext) if !repeat => {
                        return self.volume.step_meter(true, now_ns);
                    }
                    Some(KeySlot::ToggleMute) if !repeat => {
                        self.volume.toggle_mute(now_ns);
                        if !matches!(self.stack.top(), AppScreen::Play(_)) {
                            self.ui_sounds.push(if self.volume.muted() {
                                crate::menu_sounds::MenuSound::ToggleOff
                            } else {
                                crate::menu_sounds::MenuSound::ToggleOn
                            });
                        }
                        return true;
                    }
                    Some(KeySlot::VolumePrevious | KeySlot::VolumeNext) => {
                        return self.volume.visible();
                    }
                    Some(KeySlot::ToggleMute) => return true,
                    _ => return false,
                };
                let before = self.volume_levels();
                let mut levels = before;
                self.volume.adjust(&mut levels, step, false, now_ns);
                if levels != before {
                    self.set_volume_levels(before, levels);
                }
                true
            }
            _ => false,
        }
    }
}
