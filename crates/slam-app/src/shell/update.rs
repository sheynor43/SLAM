//! The update thread's side of the shell: the window, the host and the state each tick.

use super::*;

/// The update thread's side.
pub(super) struct Shell {
    pub(super) state: ShellState,
    /// The scripted walk through the screens, under `SLAM_TOUR` (`crate::tour`).
    pub(super) tour: Option<crate::tour::Tour>,
    /// The engine's counters, for the tour's frame rate.
    pub(super) counters: Arc<slam_engine::EngineCounters>,
    /// Its tick's events and the player's.
    pub(super) tour_events: Vec<InputEvent>,
    /// The Discord status (ADR-0170).
    pub(super) discord: crate::discord::Discord,
    /// Without an audio output, the song select does not play.
    pub(super) host: Option<PlayHost>,
    /// Surface size in pixels the draw thread last drew at, see [`pack_size`].
    pub(super) surface: Arc<AtomicU64>,
    pub(super) layout_size: u64,
    /// The window's pixels per point: input arrives in points, the surface is in pixels.
    pub(super) scale: WindowScale,
    /// The scale the layouts were made for.
    pub(super) pixels_per_point: f32,
    /// Set when the menu quits; the window closes then.
    pub(super) exited: Arc<AtomicBool>,
    /// The window was asked to close (ADR-0257).
    pub(super) close: slam_input::CloseRequest,
    /// When the game began to go black.
    pub(super) leaving_since: Option<u64>,
    /// When the goodbye has been said.
    pub(super) goodbye_until: Option<Instant>,
    /// Hides the OS cursor while a cursor of our own is shown (ADR-0124).
    pub(super) os_cursor: CursorVisibility,
    /// Changes the draw thread's rate (ADR-0047).
    pub(super) draw_rate: DrawRateControl,
    pub(super) rate_switch: DrawRateSwitch,
    /// Changes this thread's own rate (ADR-0048).
    pub(super) update_rate: AppliedUpdateRate,
    /// The menu scale shown, on its way to the setting's (ADR-0230).
    pub(super) ui_scale: ScaleMotion,
    /// Writes the settings file on its own thread; without a settings folder, `None`.
    pub(super) saver: Option<SaveLink>,
    /// A new language or look waiting for the picture that fades over it (ADR-0271).
    pub(super) look: super::look_fade::LookChange,
    /// The interface language in force (ADR-0091).
    pub(super) language: language::AppliedLanguage,
    /// Typed text is on in the menus and off during plays (ADR-0065).
    pub(super) text_input: TextInput,
    /// The tick's events without the mouse side buttons, while they are off (ADR-0167).
    pub(super) side_filtered: Vec<InputEvent>,
    /// Screen scaling: the area, the events moved into it and into the play's own, and the
    /// corners of the two in window points.
    pub(super) scaling: crate::screen_scaling::ScreenScaling,
    /// The pointer in the window's points, and whether the area's and the play's corner have
    /// moved this tick.
    pub(super) pointer: Option<[f32; 2]>,
    pub(super) origins_moved: [bool; 2],
    pub(super) area_events: Vec<InputEvent>,
    pub(super) play_events: Vec<InputEvent>,
    pub(super) area_origin: [f32; 2],
    pub(super) play_origin: [f32; 2],
    /// What the layouts were made for: the window, its area and the play's.
    pub(super) laid_out_for: Option<[Extent; 3]>,
    /// Relative mouse mode and sensitivity, for the input thread (ADR-0069).
    pub(super) mouse: MouseSettings,
    /// Mode, display and sizes of the window, for the input thread (ADR-0070).
    pub(super) window: WindowSettings,
    /// The window state last handed to `window`, or switched to by the window itself.
    pub(super) window_sent: WindowState,
    /// The windowed position last handed to `window` or reported by it (ADR-0073).
    pub(super) position_sent: [f32; 2],
    /// When to save a size, display or position the window reported, once it stops
    /// changing; `None` when nothing waits.
    pub(super) window_save_at: Option<u64>,
}

impl Shell {
    /// Tells the input method where the caret of the field with the keys is, in window
    /// points (ADR-0315): its candidates open at the caret. The view draws the composition
    /// in the area's pixels, as everything else.
    fn follow_text_area(&mut self, snapshot: &ShellSnapshot) {
        let ppp = self.pixels_per_point.max(f32::EPSILON);
        let [ox, oy] = self.area_origin;
        let area = snapshot
            .composition
            .caret
            .filter(|_| self.text_input.is_enabled())
            .map(|c| {
                let point = |px: f32| (px / ppp).round();
                slam_input::TextArea {
                    x: (ox + point(c.field.x)) as i16,
                    y: (oy + point(c.field.y)) as i16,
                    width: point(c.field.width).max(0.0) as u16,
                    height: point(c.field.height).max(1.0) as u16,
                    cursor: point(c.x - c.field.x).max(0.0) as u16,
                }
            });
        self.text_input.set_area(area);
    }

    /// Remakes the layouts when the surface size or the window's scale changed.
    pub(super) fn follow_surface(&mut self) {
        let size = self.surface.load(Ordering::Relaxed);
        let ppp = self.scale.pixels_per_point();
        let window = Extent::new((size >> 32) as u32, (size & 0xffff_ffff) as u32);
        // A minimised window may report 0×0: keep the last layout.
        if window.is_empty() {
            return;
        }
        // The screens are laid out for their area of the window (ADR-0261), the play for
        // its own.
        let frame = self.scaling.frame();
        let part = |mode| {
            frame.area(mode, window).map_or(([0.0; 2], window), |area| {
                (
                    [area.x as f32 / ppp, area.y as f32 / ppp],
                    Extent::new(area.width, area.height),
                )
            })
        };
        let (area_origin, area) = part(crate::settings::ScalingMode::Everything);
        let (play_origin, play) = match part(crate::settings::ScalingMode::Gameplay) {
            (_, whole) if whole == window => ([0.0; 2], area),
            own => own,
        };
        self.origins_moved = [
            self.area_origin != area_origin,
            self.play_origin != play_origin,
        ];
        (self.area_origin, self.play_origin) = (area_origin, play_origin);
        if let Some(host) = &mut self.host {
            host.play_origin = play_origin;
        }
        let wanted = Some([window, area, play]);
        if wanted != self.laid_out_for || ppp != self.pixels_per_point {
            // The screens keep their layout while only the play's area moves.
            let screens = self.laid_out_for.map(|[_, area, _]| area) != Some(area)
                || ppp != self.pixels_per_point;
            self.laid_out_for = wanted;
            self.layout_size = size;
            self.pixels_per_point = ppp;
            if screens {
                self.state.set_pixels_per_point(ppp);
                self.state.set_size(area.width as f32, area.height as f32);
            }
            if let Some(host) = &mut self.host {
                host.set_size(play.width as f32 / ppp, play.height as f32 / ppp);
            }
        }
    }

    /// Keeps the window and the settings in step (ADR-0070, ADR-0073). The window's
    /// handle is the truth: a mode the window switched to by itself (Alt+Enter, F11) is
    /// taken into the settings even if its [`InputKind::WindowMode`] report was lost to a
    /// full ring, and a settings change racing a switch loses to it rather than
    /// overwriting it. Sizes, displays and positions the player gave the window are taken
    /// too and saved [`WINDOW_SAVE_DELAY_NS`] after the last change, as dragging reports
    /// one every frame. A few atomic loads per tick; a lock and an allocation only on
    /// changes.
    fn sync_window(&mut self, now_ns: u64) {
        let actual = self.window.get();
        let position = self.window.position();
        if actual != self.window_sent || position != self.position_sent {
            self.window_reported((actual, position), now_ns);
        }
        self.state.set_title_bar(self.window.title_bar());
        let rate = self.host.as_ref().map_or(0, |host| host.audio.sample_rate);
        self.state.set_audio_rate(rate);
        if let Some(host) = &self.host {
            self.state.set_output_device(&host.audio.device);
        }
        let live = *self.state.live_window();
        self.window
            .set_minimise_on_focus_loss(live.minimise_on_focus_loss);
        // The position goes first: the window reads it after the word (ADR-0073).
        if live.windowed_position != self.position_sent {
            self.window.set_position(live.windowed_position);
            // Not read back: a move of the window meanwhile is reported next tick.
            self.position_sent = slam_input::clamp_position(live.windowed_position);
        }
        let wanted = live.state();
        if wanted != self.window_sent {
            match self.window.compare_and_set(self.window_sent, wanted) {
                Ok(stored) => self.window_sent = stored,
                Err(found) => self.window_reported((found, self.position_sent), now_ns),
            }
        }
        if self.window_save_at.is_some_and(|at| now_ns >= at) {
            self.window_save_at = None;
            self.state.save_settings();
        }
    }

    /// Takes what the window changed by itself since the state and position last sent.
    pub(super) fn window_reported(&mut self, after: (WindowState, [f32; 2]), now_ns: u64) {
        let before = (self.window_sent, self.position_sent);
        (self.window_sent, self.position_sent) = after;
        if self.state.window_reported(before, after) {
            self.window_save_at = Some(now_ns.saturating_add(WINDOW_SAVE_DELAY_NS));
        }
    }

    /// Tells the Discord status what the player does; sends only on a change.
    fn follow_discord(&mut self) {
        use crate::discord::Scene;
        let Some(localizer) = self.state.localizer.as_deref() else {
            return;
        };
        let menu_shown = self.host.as_ref().is_some_and(PlayHost::menu_shown);
        let run = |id: u64| {
            let run = self.host.as_ref().and_then(PlayHost::discord_run);
            run.unwrap_or(crate::discord::Run {
                id,
                restarts: 0,
                how: Default::default(),
            })
        };
        let scene = match self.state.stack.top() {
            AppScreen::Play(id) if menu_shown => Scene::Paused(run(*id)),
            AppScreen::Play(id) => Scene::Playing(run(*id)),
            _ if self.state.welcome_open() => Scene::Welcome,
            _ if self.state.settings_open() => match self.state.panel_section() {
                Some(section) if section == Row::Skin.section() => Scene::SkinChoice,
                _ => Scene::Settings,
            },
            AppScreen::Menu(_) => Scene::Menu,
            AppScreen::SkinBuilder(_) => Scene::SkinBuilder,
            AppScreen::HudLayouts(_) | AppScreen::HudEditor(_) => Scene::Hud,
            AppScreen::SongSelect | AppScreen::Loader(_) => Scene::SongSelect,
            AppScreen::Results(_) => Scene::Results,
        };
        let host = self.host.as_ref();
        self.discord.follow(
            self.state.settings().general.discord_presence,
            scene,
            || host.and_then(PlayHost::discord_play).unwrap_or_default(),
            localizer,
        );
    }

    /// Puts the language, the look and the menu scale of the settings in force.
    fn follow_look(&mut self, now_ns: u64) {
        // The menus follow the scale setting smoothly (ADR-0230); off with the animations.
        let live = self.state.live_settings();
        let mut theme = interface_theme(live, live.general.menu_scale);
        let duration_ns = match theme.animations {
            slam_ui::theme::Animations::Off => 0,
            _ => Theme::ns(theme.ui_scale_ms),
        };
        self.ui_scale
            .set_target(live.general.menu_scale, now_ns, duration_ns);
        theme.set_ui_scale(self.ui_scale.value(now_ns, duration_ns));
        if self
            .language
            .apply(self.state.live_settings(), self.state.rows(), theme)
        {
            // The open screen's device list in the new language too.
            self.state.relist_devices();
            self.state.refresh_tablet_language();
            self.state.refresh_hud_language();
            self.state.measure_pin_menu();
        }
        // Update the input layout while the view thread prepares the matching draw layout.
        // Without that thread the theme stays, so both sides keep the same layout.
        if self.language.lays_out_views() {
            self.state.set_theme(theme);
        }
    }

    /// Asks for the draw rate the visible screens call for, hands changed settings to the
    /// threads that use them (ADR-0048) and to the saver. Neither blocks nor touches the
    /// disk; allocates only to ask for another output (ADR-0089) and when the rules profile
    /// changes ([`ShellState::sync_rules`]).
    pub(super) fn apply_settings(&mut self, now_ns: u64) {
        // The settings screen's edits count at once, not when it closes (ADR-0230).
        self.update_rate.sync(self.state.live_settings());
        let input = self.state.live_input();
        self.mouse.set_relative(input.high_precision_mouse);
        self.mouse.set_sensitivity(input.sensitivity);
        if let Some(host) = &mut self.host {
            let music = self.state.music_scale(now_ns);
            host.apply_settings(self.state.live_settings(), self.state.volume_muted(), music);
            if let Some(game) = &mut host.game {
                game.session.set_menu_motion(self.state.theme());
            }
        }
        self.state.sync_rules();
        let fades = !self.state.gameplay_visible(now_ns);
        if self.look.ready(self.state.live_settings(), fades, now_ns) {
            self.follow_look(now_ns);
        }
        self.sync_window(now_ns);
        let gameplay = self.state.gameplay_visible(now_ns);
        if let Some(mode) = self.rate_switch.next(
            gameplay,
            self.state.settings_screen().is_some(),
            &self.state.live_settings().frame,
            self.state.refresh_hz(),
        ) {
            // Validated when the settings were read.
            let _ = self.draw_rate.set_mode(mode);
        }
        if let Some(request) = self.state.take_save_request()
            && let Some(saver) = &mut self.saver
            && let Err(request) = saver.request(request)
        {
            self.state.requeue_save_request(request);
        }
        if let Some(saver) = &mut self.saver
            && let Some((path, bytes)) = self.state.notifications.history.take_save()
            && !saver.request_file(path, bytes)
        {
            self.state.notifications.history.mark_dirty();
        }
    }

    /// Begins to leave: the logo takes its leave, the music fades and the voice says goodbye
    /// (ADR-0257). At once without animations, and while the intro is over the desktop.
    pub(super) fn leave(&mut self, now_ns: u64) {
        if self.leaving_since.is_some() || self.exited.load(Ordering::Relaxed) {
            return;
        }
        let animated =
            self.state.live_settings().general.animations != slam_ui::theme::Animations::Off;
        if !animated || self.state.intro.is_some() {
            self.exited.store(true, Ordering::Relaxed);
            return;
        }
        self.leaving_since = Some(now_ns);
        self.os_cursor.set_hidden(true);
        if let Some(host) = &mut self.host {
            self.goodbye_until = Some(Instant::now() + host.say_goodbye());
        }
    }
}

impl Update for Shell {
    type Snapshot = ShellSnapshot;

    fn tick(&mut self, info: &TickInfo, events: &[InputEvent], snapshot: &mut ShellSnapshot) {
        // First: every slot published carries it, the early returns' too. A switch applied
        // later this tick shows on the next.
        snapshot.language_switch = self.language.switches();
        snapshot.look_still = self.look.asked();
        let now = info.now_ns;
        // Before the layout, and before an early return: every frame has its area.
        let dragging = self
            .state
            .settings_screen()
            .is_some_and(|screen| screen.is_dragging());
        let length = self.state.theme().transition_ns(Theme::ns(SCALING_MS));
        self.scaling
            .follow(&self.state.live_settings().scaling, dragging, now, length);
        snapshot.scaling = self.scaling.frame();
        self.follow_surface();
        if self.close.is_asked() {
            self.leave(now);
        }
        snapshot.leaving_ns = self.leaving_since.map(|since| now.saturating_sub(since));
        if snapshot
            .leaving_ns
            .is_some_and(|ns| ns >= slam_ui::outro::LENGTH_NS)
        {
            self.exited.store(true, Ordering::Relaxed);
        }
        // From the exit on input no longer navigates: the picture goes black as it is.
        if self.leaving_since.is_some() || self.exited.load(Ordering::Relaxed) {
            // Asked again until the mixer has taken every stop.
            if let Some(host) = &mut self.host
                && let Some(game) = &mut host.game
            {
                game.session.stop_sounds(&mut host.audio.mixer);
            }
            return;
        }
        // The tour's keys join the player's (a developer tool: it allocates).
        let toured;
        let mut leave = false;
        let events: &[InputEvent] = match &mut self.tour {
            Some(tour) if self.state.intro_began() => {
                let step = tour.tick(now, self.counters.draw_frames());
                let mut joined = std::mem::take(&mut self.tour_events);
                joined.clear();
                joined.extend_from_slice(events);
                joined.extend_from_slice(step.events);
                if let Some(acronym) = step.select_mod {
                    self.state.select_mod_alone(acronym);
                }
                if step.layouts {
                    self.state.layouts_request = true;
                }
                if step.welcome {
                    self.state.welcome.request = Some(0);
                }
                if step.builder {
                    self.state.builder_request = true;
                }
                if step.exit {
                    leave = true;
                }
                snapshot.tour = tour.capture();
                toured = joined;
                &toured
            }
            _ => events,
        };
        // The mouse side buttons do nothing while they are off: not in the menus, not as
        // gameplay bindings (ADR-0167).
        let events = if self.state.live_settings().input.mouse_side_buttons {
            events
        } else {
            without_side_buttons(events, &mut self.side_filtered)
        };
        // An area that moved from under a still pointer moves it as the player's hand would.
        let [area_moved, play_moved] = self.origins_moved;
        let still = |moved: bool, at: Option<[f32; 2]>| at.filter(|_| moved);
        let area_still = still(area_moved, self.pointer);
        let play_still = still(
            play_moved,
            self.pointer
                .map(|[x, y]| [x - self.area_origin[0], y - self.area_origin[1]]),
        );
        for event in events {
            if let InputKind::MouseMove { x, y } = event.kind {
                self.pointer = Some([x, y]);
            }
        }
        let events = crate::screen_scaling::into_area(
            events,
            self.area_origin,
            area_still,
            now,
            &mut self.area_events,
        );
        let play_events = crate::screen_scaling::into_area(
            events,
            self.play_origin,
            play_still,
            now,
            &mut self.play_events,
        );
        let playing = self.state.playing();
        // The settings panel may open over the pause and fail menus, not over the play
        // itself (ADR-0095); the play's last tick tells which shows.
        self.state
            .set_play_menu(self.host.as_ref().is_some_and(PlayHost::menu_shown));
        // Over the play, the open panel (or the hotkey opening it) takes the input; the
        // play stands still in its menu meanwhile.
        let panel = playing
            && (self.state.settings_open()
                || self.state.welcome_open()
                || (self.state.settings_allowed() && self.state.toggles_settings(events)));
        // On from the menus, so the first letter typed on the song select is not lost while
        // the window applies the wish after its next event.
        self.text_input.set_enabled(!playing || panel);
        let navigated = match &mut self.host {
            Some(host) if playing && !panel => {
                let cues = host.tick_game(now, play_events, &mut snapshot.play);
                if let Some(metronome) = host.take_metronome() {
                    self.state.keep_metronome(metronome);
                }
                self.state.note_menu_cues(cues);
                self.state.follow_pointer(events);
                let held = self.state.practice_held();
                self.state.watch_hotkeys(events, now);
                if self.state.practice_held() != held {
                    host.hold_practice(!held, now);
                }
                self.state.watch_volume(events, now);
                self.state.tick(now, &[], snapshot)
            }
            Some(host) if playing => {
                if self.state.practice_held() {
                    self.state.drop_practice_key();
                    host.hold_practice(false, now);
                }
                // The play still follows the keys held, or one released over the panel
                // stays held after it (#324). First, as a release goes before a hold fires
                // on the play's own ticks.
                host.follow_covered(play_events);
                let cues = host.tick_game(now, &[], &mut snapshot.play);
                self.state.note_menu_cues(cues);
                self.state.tick(now, events, snapshot)
            }
            _ => {
                self.state.drop_practice_key();
                if let Some(host) = &self.host {
                    host.keep_last_play(now, &mut snapshot.play);
                }
                self.state.tick(now, events, snapshot)
            }
        };
        if navigated == Navigated::Exit || self.state.take_quit_request() || leave {
            self.leave(now);
            return;
        }
        match &mut self.host {
            Some(host) => host.advance(now, &mut self.state),
            // Nothing plays without an audio output: the song select says so (#317).
            None => {
                if let Some(kind) = self.state.take_feedback_request() {
                    crate::feedback::open(kind);
                }
                // The menu has no track to wait for (ADR-0256).
                self.state.first_track_known = true;
                // The queue and the playlists need no output: they are managed, and a play
                // asked for does nothing (they are saved when an output exists).
                self.state.update_player(now);
                // Saved scores' details come from their own threads (ADR-0248).
                self.state.take_results_details(now);
                // No loader either: the miss browser's saved cursor plays (ADR-0249).
                self.state.want_preview(now);
                if let Some(request) = self.state.take_preview_request() {
                    self.state.preview_failed(request.id, now);
                }
                if self.state.take_play_request().is_some() {
                    tracing::warn!("play: not started, the audio output failed to open");
                    self.state.set_no_audio(true);
                    self.state.finish_loading(now, None);
                }
            }
        }
        self.follow_text_area(snapshot);
        self.apply_settings(now);
        snapshot.playfield_border = self.state.live_settings().gameplay.playfield_border;
        snapshot.ui_scale = self.state.theme().ui_scale;
        self.follow_discord();
        let play = self
            .host
            .as_ref()
            .and_then(|host| host.game.as_ref())
            .map(|_| snapshot.play.state);
        self.os_cursor
            .set_hidden(crate::menu_cursor::os_cursor_hidden(
                self.state.live_settings(),
                play,
            ));
    }
}
