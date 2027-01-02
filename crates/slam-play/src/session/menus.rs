//! Pause, fail, resume and leaving: the moves between the play and its menus.

use super::*;

impl PlaySession {
    /// Lays the pause and fail menus out at the pause menu's scale (ADR-0122).
    pub fn set_menu_scale(&mut self, ui_scale: f32) {
        self.menu.set_ui_scale(ui_scale);
    }

    /// Draws the pause and fail menus in `style`, SLAM's in `scheme`'s colours, stable's
    /// with buttons of the display sizes `stable` (ADR-0122).
    pub fn set_menu_style(
        &mut self,
        style: crate::menu_overlay::MenuStyle,
        scheme: slam_ui::theme::ColourScheme,
        stable: [[f32; 2]; 3],
    ) {
        self.menu.set_style(style, scheme, stable);
    }

    /// Places the pause and fail menus' parts as the active HUD layout's `pause` section
    /// says (ADR-0199).
    pub fn set_menu_placement(&mut self, placement: crate::menu_overlay::MenuPlacement) {
        self.menu.set_placement(placement);
    }

    /// Applies animation and hotkey-hint preferences to the gameplay menus.
    pub fn set_menu_motion(&mut self, theme: &slam_ui::theme::Theme) {
        self.menu.set_motion(theme);
    }

    /// Turns the menus' glow and sheen on or off (ADR-0123).
    pub fn set_menu_effects(&mut self, effects: bool) {
        self.menu.set_effects(effects);
    }

    /// Back or pause-gameplay pressed: lazer's `PerformExitWithConfirmation` from the hold-for-
    /// menu button, or the pause overlay's first button (continue) while paused.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (PerformExitWithConfirmation)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/PauseOverlay.cs (BackAction, OnPressed)
    pub(super) fn back(&mut self, now_ns: u64, sink: &mut impl VoiceSink) {
        match self.phase {
            // A restart on failing is on its way: nothing to pause.
            Phase::Playing if self.restart_on_fail => {}
            Phase::Playing | Phase::Resuming => self.pause(now_ns, sink),
            // The menu's back button: continue when paused, quit when failed.
            // Without a menu, a button of it was pressed this tick (retry): it goes on.
            Phase::Paused | Phase::Failed => {
                if let Some(kind) = self.menu.kind() {
                    self.press_menu(kind.back_button(), now_ns, sink);
                }
            }
            // The fail animation is cut short; the fail overlay shows.
            Phase::Failing { .. } => self.complete_fail(now_ns, sink, true),
            // Passed, pausing is over (`ValidForResume` is false): the exit goes on.
            Phase::Passed { .. } | Phase::Results => self.perform_exit(sink),
            Phase::Exited => {}
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/GameplayMenuOverlay.cs (AddButton)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (PauseOverlay, FailOverlay)
    /// A button of the menu pressed at `now_ns`: its action, then the menu hides.
    pub(super) fn press_menu(
        &mut self,
        button: MenuButton,
        now_ns: u64,
        sink: &mut impl VoiceSink,
    ) {
        // The menu shows only while paused or failed; quitting hides it.
        if !matches!(self.phase, Phase::Paused | Phase::Failed) {
            return;
        }
        if button == MenuButton::Continue && self.no_output {
            return;
        }
        match button {
            // The save button is in the fail menu's footer: the menu stays.
            MenuButton::SaveReplay => {
                self.save_failed_replay();
                self.menu.note_press(button);
                return;
            }
            MenuButton::Practice => {
                let at = self.fail.map_or(self.last_time, |fail| fail.time);
                if !self.start_practice(at - PRACTICE_LEAD_MS, now_ns) {
                    return;
                }
            }
            MenuButton::Continue => self.resume(),
            MenuButton::Retry => self.menu_restart = true,
            // The menu shows: `PerformExitWithConfirmation` exits at once.
            MenuButton::Quit => self.perform_exit(sink),
        }
        self.menu.note_press(button);
        if self.phase != Phase::Exited {
            self.menu.hide(now_ns);
        }
        self.sounds.hide_pause_loop(now_ns);
    }

    /// The menu's information now: lazer updates it as the menu shows.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/GameplayMenuOverlay.cs (updateInfoText)
    fn menu_info(&self) -> MenuInfo {
        MenuInfo {
            // Going somewhere in practice is no retry.
            retries: self.restarts - self.practice_seeks,
            progress: song_progress(self.last_time, self.playable.0, self.playable.1),
            accuracy: self.score.accuracy(),
        }
    }

    fn show_menu(&mut self, kind: MenuKind, now_ns: u64, sink: &mut impl VoiceSink) {
        let mut info = self.menu_info();
        let time = self.fail.map_or(self.last_time, |fail| fail.time);
        if self.menu.snapshot().style == crate::menu_overlay::MenuStyle::Slam {
            info.progress = song_progress(time, self.playable.0, self.playable.1);
        }
        let stats = self.score.statistics();
        let seconds = |ms: f64| (ms.max(0.0) / 1000.0) as u32;
        self.menu.set_slam_info(SlamMenuInfo {
            elapsed_seconds: seconds(time),
            duration_seconds: seconds(self.playable.1),
            combo: stats.combo,
            max_combo: stats.max_combo,
            misses: stats.count(HitResult::Miss),
        });
        let size = self.input.layout().window_size();
        self.menu.show(kind, info, now_ns, size);
        self.sounds.show_pause_loop(now_ns, sink);
    }

    /// The player asks to quit: lazer's `PerformExit` (or the results screen's exit).
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (PerformExit)
    pub(super) fn perform_exit(&mut self, sink: &mut impl VoiceSink) {
        match self.phase {
            // Matching stable, an exit while the results wait shows them instead.
            Phase::Passed { .. } => self.show_results(sink),
            _ => self.exit(sink),
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (Pause, PauseCooldownActive)
    pub(super) fn pause(&mut self, now_ns: u64, sink: &mut impl VoiceSink) {
        let current = self.last_time;
        let resuming = self.phase == Phase::Resuming;
        // The cooldown counts while playing outside breaks.
        let cooldown = self.phase == Phase::Playing
            && !self.is_break_time(current)
            && self
                .last_pause_time
                .is_some_and(|last| current < last + PAUSE_COOLDOWN);
        if !resuming && cooldown {
            return;
        }
        self.pause_now(now_ns, sink);
    }

    /// Pauses whatever the cooldown says.
    pub(super) fn pause_now(&mut self, now_ns: u64, sink: &mut impl VoiceSink) {
        self.phase = Phase::Paused;
        self.run = false;
        self.last_pause_time = Some(self.last_time);
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/PausableSkinnableSound.cs (SamplePlaybackDisabledChanged)
        // Looping samples stop; the others play out.
        self.sounds.stop_all(sink);
        self.input.suspend();
        self.show_menu(MenuKind::Pause, now_ns, sink);
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (Resume)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/UI/OsuResumeOverlay.cs (PopIn)
    pub(super) fn resume(&mut self) {
        // Breaks resume at once, and so does a hidden cursor (never moved), and a cursor the
        // game moves (ADR-0153; lazer has no resume overlay with replay input).
        if self.is_break_time(self.last_time)
            || !self.input.cursor_moved()
            || self.auto.as_deref().is_some_and(AutoInput::moves_cursor)
        {
            self.complete_resume();
        } else {
            self.phase = Phase::Resuming;
            self.resumes = self.resumes.wrapping_add(1);
            // The gameplay cursor stood still while paused; the overlay is outside the
            // playfield Barrel Roll turns.
            self.resume_target = self.input.shown_position();
        }
    }

    pub(super) fn complete_resume(&mut self) {
        self.phase = Phase::Playing;
        self.run = true;
        self.input.resume();
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (onFailComplete, PerformExitWithConfirmation)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/FailAnimationContainer.cs (Start)
    /// The fail animation ends, or Back cut it short (`cut`): its transforms jump to their
    /// end.
    pub(super) fn complete_fail(&mut self, now_ns: u64, sink: &mut impl VoiceSink, cut: bool) {
        self.phase = Phase::Failed;
        self.run = false;
        self.track_effects = TrackEffects::Failed;
        if let Some(fail) = &mut self.fail {
            fail.cut = cut;
        }
        self.sounds.stop_all(sink);
        self.input.suspend();
        self.show_menu(MenuKind::Fail, now_ns, sink);
        let save = self.replay_save();
        self.menu.set_replay_save(save);
    }

    pub(super) fn exit(&mut self, sink: &mut impl VoiceSink) {
        if self.phase == Phase::Exited {
            return;
        }
        self.phase = Phase::Exited;
        self.run = false;
        self.sounds.stop_all(sink);
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (OnExiting)
        self.sounds.stop_pause_loop(sink);
        self.sounds.stop_fail(sink);
        self.track_effects = TrackEffects::Neutral;
        self.input.suspend();
        // The menu stays as it is: the draw side has it leave with the play's last picture.
    }
}
