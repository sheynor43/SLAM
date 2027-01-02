//! The play and the sound under the screens: loading a play, running it and ending it.

use super::*;

/// The window's audio: one output at a time (ADR-0045, ADR-0089).
pub(super) struct Audio {
    /// The play's track, playing on under the results.
    pub(super) player: MusicPlayer,
    /// The menus' two decks (ADR-0090).
    pub(super) previews: [MusicPlayer; 2],
    pub(super) mixer: MixerHandle,
    pub(super) output: Arc<AudioPosition>,
    pub(super) music: Arc<MusicPosition>,
    /// The gains `mixer` and `player` were last given.
    pub(super) volumes: AppliedVolumes,
    /// Rate of the mixer, the tracks and the output (ADR-0102).
    pub(super) sample_rate: u32,
    /// The output's counters and buffer, for the FPS counter (ADR-0138).
    pub(super) counters: Arc<StreamCounters>,
    pub(super) buffer_frames: u32,
    /// The device the output plays to: the key its offset is saved under (ADR-0231).
    pub(super) device: rows::OutputDevice,
    /// The device the settings name was not there: the system's default plays (ADR-0318).
    pub(super) substitute: bool,
}

impl Audio {
    /// The output's counters now, for the FPS counter. Relaxed loads only.
    pub(super) fn reading(&self) -> AudioReading {
        let [a, b] = &self.previews;
        AudioReading::of(
            &self.counters,
            &[self.player.stats(), a.stats(), b.stats()],
            self.buffer_frames,
            self.sample_rate,
        )
    }
}

/// Where the play the player asked for is.
pub(super) enum Pending {
    Idle,
    /// The loader prepares the play of this request.
    Preparing(u64),
    /// Play `id` is prepared; its track of `generation` is opening since `since_ns`, or
    /// opened (`opened`) and waiting for the screen before play to go (ADR-0190).
    Track {
        id: u64,
        prepared: Box<Prepared>,
        generation: u32,
        since_ns: u64,
        opened: bool,
    },
}

/// How far the play on the stack is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ending {
    Playing,
    /// The player quit: its looping sounds are stopping.
    Sounds,
}

/// Whether a play of `beatmap` starts in its intro, which counts as a break: its
/// background is lighter then (ADR-0249). Allocates the break periods (a play's start).
pub(super) fn starts_in_break(beatmap: &slam_osu::Beatmap) -> bool {
    let start = slam_osu::lead_in::earliest_start_time(beatmap, None);
    let gameplay = slam_osu::lead_in::gameplay_start_time(beatmap);
    slam_osu::breaks::BreakTracker::new(&beatmap.breaks, gameplay)
        .update(start, false)
        .is_break_time
}

/// A miss preview on its way to the draw thread (ADR-0249).
pub(super) struct MissPreview {
    pub(super) id: u64,
    pub(super) scene: PlayScene,
    pub(super) frames: crate::miss_preview::PreviewFrames,
}

/// A play on the stack.
pub(super) struct Game {
    pub(super) session: Box<PlaySession>,
    pub(super) ending: Ending,
    /// The play's id, and what its results show besides the score; made when it starts.
    pub(super) id: u64,
    pub(super) title: String,
    /// The mapper, star rating and difficulty, for the results (ADR-0161).
    pub(super) info: results::PlayInfo,
    pub(super) mods: ResultsMods,
    /// The beatmap file played: its offset is kept when the play ends.
    pub(super) map: Option<PathBuf>,
    /// What the replays of the play's passed attempts name its beatmap by.
    pub(super) beatmap: Arc<ReplayBeatmap>,
    /// What the play was prepared with; `None` when not known.
    pub(super) options: Option<PlayOptions>,
    /// The display sizes of the play's skin's stable pause buttons, if it has them all
    /// (ADR-0122).
    pub(super) stable_pause: Option<[[f32; 2]; 3]>,
    /// Autoplay: nothing to practise.
    pub(super) watched: bool,
}

/// Lays the pause and fail menus of `session` out as `(style, scale, scheme)` say
/// (ADR-0122): stable's style without the skin's buttons is SLAM's.
pub(super) fn style_menu(
    session: &mut PlaySession,
    (style, scale, scheme): (
        crate::settings::PauseMenuStyle,
        f32,
        slam_ui::theme::ColourScheme,
    ),
    stable_pause: Option<[[f32; 2]; 3]>,
) {
    let sizes = stable_pause.unwrap_or_default();
    session.set_menu_style(menu_style(style, stable_pause.is_some()), scheme, sizes);
    session.set_menu_scale(scale);
}

/// The style the pause and fail menus show for the setting `style` (ADR-0122).
pub(super) fn menu_style(
    style: crate::settings::PauseMenuStyle,
    stable_pause: bool,
) -> slam_play::menu_overlay::MenuStyle {
    use crate::settings::PauseMenuStyle;
    use slam_play::menu_overlay::MenuStyle;
    match style {
        PauseMenuStyle::Slam => MenuStyle::Slam,
        PauseMenuStyle::Stable if stable_pause => MenuStyle::Stable,
        PauseMenuStyle::Stable => MenuStyle::Slam,
    }
}

/// The update side of plays: loads them, runs the one on top, frees them via the loader.
pub(super) struct PlayHost {
    pub(super) audio: Audio,
    /// Feeds the FPS counter's audio figures (ADR-0138).
    pub(super) audio_feed: AudioFeed,
    /// The `slam-audio-output` thread, which owns the output (ADR-0089); `None` in tests
    /// and when it did not start.
    pub(super) output: Option<OutputLink<Audio>>,
    /// The output settings last asked of the output thread.
    pub(super) requested: crate::settings::Audio,
    /// An output is opening: `audio` is silent, and no play starts until it comes.
    pub(super) switching: bool,
    /// Neither the asked nor the previous output opened: `audio` is silent, and no play
    /// starts until an output opens. Also when none opened at the start, or the open one
    /// failed (ADR-0318).
    pub(super) no_output: bool,
    /// Ask for the output again though the settings did not change (ADR-0318).
    pub(super) retry_output: bool,
    /// What the player was last told of the output: not told again until one opens.
    pub(super) told: Option<(AudioTrouble, output::Reason)>,
    /// Old handles the output thread has not taken yet, offered again every tick.
    pub(super) retired: Option<Box<Audio>>,
    /// An output that opened under a play: taken once it has a position (ADR-0319).
    pub(super) arriving: Option<Box<Audio>>,
    /// The rate the output thread was last told a play needs.
    pub(super) playing_rate: Option<u32>,
    /// Where the menu music was heard as its output went, and what played then.
    pub(super) music_left: Option<(f64, menu_music::TrackId)>,
    /// The track `audio.player` last loaded, to play on in a new output.
    pub(super) track: Option<PathBuf>,
    /// The music of the menus and the song select (ADR-0090).
    pub(super) menu_music: MenuMusic,
    /// A playlist was asked to play on the song select, which owns the music: its first
    /// track starts when the main menu is next on top.
    pub(super) play_on_menu: bool,
    /// The song select's selection and since when, to wait for it to settle.
    pub(super) selection: (Option<(usize, usize)>, u64),
    /// The beatmap whose music plays in the menus, by set and difficulty (ADR-0119).
    pub(super) music_at: Option<(usize, usize)>,
    /// The list `music_at` counts in.
    pub(super) music_files: Arc<SongFiles>,
    /// Where the menu music was last heard, ms: the player keeps showing it for the few
    /// milliseconds a seek leaves the position unknown (ADR-0178).
    pub(super) player_ms: f64,
    /// The tempo and frequency the preview decks have (ADR-0167); `None` until both
    /// took them, so a failed send is retried.
    pub(super) preview_speed: Option<(f64, f64)>,
    /// Plays the menus' sounds (ADR-0120).
    pub(super) ui_sounds: ui_sounds::UiSoundPlayer,
    pub(super) loader: LoaderLink,
    /// Scenes for the draw thread, one per play, named by the play's id.
    pub(super) scenes: rtrb::Producer<(u64, PlayScene)>,
    /// The miss browser's previews for the draw thread (ADR-0249).
    pub(super) previews: rtrb::Producer<MissPreview>,
    /// Blocks the Windows key while playing (ADR-0094).
    pub(super) win_key: WinKeyBlock,
    /// The play showed its pause or fail menu at its last tick (ADR-0095).
    pub(super) menu_shown: bool,
    /// The play's restarts and whether it is practice, for the Discord status.
    pub(super) restarts: u32,
    pub(super) practising: bool,
    pub(super) pending: Pending,
    pub(super) game: Option<Game>,
    /// The last snapshot of the play that ended, and until when it is still shown.
    pub(super) last_play: Box<PlaySnapshot>,
    pub(super) last_until_ns: u64,
    /// Apart from `game`: a mixer that stops taking commands (lost device) keeps this
    /// session to the end, not the next play from starting.
    pub(super) retiring: Option<Retiring>,
    /// The track still has to be given its plain sound after a play.
    pub(super) track_reset: bool,
    pub(super) next_request: u64,
    /// The options and rules profile of the play asked of the loader, as request id. The
    /// session takes the profile asked with its request (ADR-0150), so a settings change
    /// meanwhile affects the next play only.
    pub(super) play_requested: Option<(u64, PlayOptions, RulesProfile)>,
    /// The running play prepared again with changed settings (ADR-0096).
    pub(super) reskin: Reskin,
    /// The window in points, as gameplay input takes it.
    pub(super) points: [f32; 2],
    /// Where the play's own area starts, in the points of `points` (ADR-0261).
    pub(super) play_origin: [f32; 2],
    pub(super) input: PlayInput,
    /// Formats the texts of a play's results, which hold numbers.
    pub(super) localizer: Arc<Localizer>,
    /// The startup intro's effects and its speech (ADR-0256); `None` with either off. Kept
    /// for good, so that the audio thread never drops the last reference.
    pub(super) intro_sounds: [Option<Arc<Sample>>; 2],
    /// The voices playing `intro_sounds`, or [`VoiceId::NONE`].
    pub(super) intro_voices: [VoiceId; 2],
    /// The menu's first track, picked while the intro still holds the music (ADR-0256).
    pub(super) first_track: Option<Picked>,
    /// What the voice says at the exit; `None` with it off (ADR-0257). Kept for good.
    pub(super) goodbye: Option<Arc<Sample>>,
    /// The pause and fail menus' style, scale and colour scheme (ADR-0122).
    pub(super) pause_menu: (
        crate::settings::PauseMenuStyle,
        f32,
        slam_ui::theme::ColourScheme,
    ),
    /// How long quick retry and quick exit are held, in nanoseconds
    /// (`gameplay.hold_to_confirm_ms`). Applies live.
    pub(super) hold_ns: u64,
    /// Practice mode may start (`gameplay.practice`, ADR-0262).
    pub(super) practice: bool,
    /// The practice's metronome, for the next play (ADR-0268).
    pub(super) metronome: slam_play::metronome::MetronomeConfig,
    /// `gameplay.restart_animation` (ADR-0164).
    pub(super) restart_animation: bool,
    /// A running play takes a look prepared again at once, not in its menu
    /// (`skin.apply_in_play`, ADR-0202). Applies live.
    pub(super) reskin_now: bool,
    /// Whether the interface effects are on (ADR-0123).
    pub(super) effects: bool,
}

/// What a play takes from the settings on the update thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PlayInput {
    pub(super) bindings: Bindings,
    /// Mouse buttons press in gameplay (lazer's `MouseDisableButtons` off).
    pub(super) mouse_buttons: bool,
    pub(super) offsets: Offsets,
    /// Block the Windows key while playing (lazer's `GameplayDisableWinKey`, ADR-0094);
    /// applies at once, not from the next play.
    pub(super) disable_win_key: bool,
}

impl PlayInput {
    pub(super) fn new(settings: &Settings) -> PlayInput {
        PlayInput {
            bindings: settings.bindings(),
            mouse_buttons: settings.gameplay.mouse_buttons,
            offsets: Offsets {
                global_ms: settings.timing.global_offset_ms,
                // Each play takes its beatmap's ([`ShellState::beatmap_offset`]).
                beatmap_ms: 0.0,
            },
            disable_win_key: settings.gameplay.disable_win_key,
        }
    }
}

/// Whether the Windows key is blocked in `state`: while lazer's player is
/// `LocalUserPlayingState.Playing`, so not paused, resuming, in a break, failed or passed.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (updateGameplayState)
pub(super) fn blocks_win_key(state: PlayState, is_break_time: bool) -> bool {
    matches!(state, PlayState::Waiting | PlayState::Playing) && !is_break_time
}

impl PlayHost {
    /// The title and mods of the running play, for the Discord status.
    pub(super) fn discord_play(&self) -> Option<crate::discord::Play> {
        let game = self.game.as_ref()?;
        let mods = game.mods.iter().map(|m| m.as_str()).collect::<Vec<_>>();
        Some(crate::discord::Play {
            title: game.title.clone(),
            mods: mods.join(","),
        })
    }

    /// The running play as it goes, for the Discord status.
    pub(super) fn discord_run(&self) -> Option<crate::discord::Run> {
        use crate::discord::How;
        let game = self.game.as_ref()?;
        Some(crate::discord::Run {
            id: game.id,
            restarts: self.restarts,
            how: if game.watched {
                How::Watch
            } else if self.practising {
                How::Practice
            } else {
                How::Play
            },
        })
    }

    /// Whether the play shows its pause or fail menu, over which the settings panel may
    /// open (ADR-0095).
    pub(super) fn menu_shown(&self) -> bool {
        self.game.is_some() && self.menu_shown
    }

    /// Blocks the Windows key as the play's state asks.
    pub(super) fn follow_play(&mut self, snapshot: &PlaySnapshot) {
        self.restarts = snapshot.restarts;
        self.practising = snapshot.practice.used;
        self.menu_shown = match snapshot.state {
            PlayState::Paused | PlayState::Failed => true,
            // Left from its menu, which leaves with it.
            PlayState::Exited => snapshot.menu.visible,
            _ => false,
        };
        self.win_key.set_blocked(
            self.input.disable_win_key && blocks_win_key(snapshot.state, snapshot.is_break_time),
        );
    }

    /// Lets the play on top follow `events` the settings panel takes over its menu.
    pub(super) fn follow_covered(&mut self, events: &[InputEvent]) {
        if let Some(game) = self.game.as_mut()
            && game.ending == Ending::Playing
        {
            game.session.follow_covered(events);
        }
    }

    /// Runs the play on top with `events`.
    /// Ticks the play; returns the interface sounds its menu asked for (ADR-0157).
    pub(super) fn tick_game(
        &mut self,
        now_ns: u64,
        events: &[InputEvent],
        snapshot: &mut PlaySnapshot,
    ) -> MenuCues {
        let Some(game) = self
            .game
            .as_mut()
            .filter(|game| game.ending == Ending::Playing)
        else {
            self.keep_last_play(now_ns, snapshot);
            return MenuCues::default();
        };
        let audio = &mut self.audio;
        if self.no_output {
            game.session.hold_without_output(now_ns, &mut audio.mixer);
        }
        let (output, music) = (audio.output.read(), audio.music.read());
        game.session.tick(
            now_ns,
            events,
            output,
            music,
            &mut audio.player,
            &mut audio.mixer,
            snapshot,
        );
        // A passed attempt's replay is saved as it passes, as lazer imports the score on
        // completion: quitting before the results or retrying keeps it. A failed one comes
        // when the fail menu's button saves it (ADR-0084).
        if let Some(attempt) = game.session.take_finished_attempt() {
            self.loader.free(Trash::Replay(ReplayJob {
                attempt,
                beatmap: Arc::clone(&game.beatmap),
                ended: SystemTime::now(),
                play_id: game.id,
            }));
        }
        if play_over(snapshot.state) {
            game.ending = Ending::Sounds;
            (*self.last_play).clone_from(snapshot);
            self.last_until_ns = now_ns + LAST_PLAY_NS;
        }
        self.follow_play(snapshot);
        snapshot.menu_cues
    }

    /// Keeps the play's last picture up while it leaves: every slot of the snapshot needs it,
    /// or the frames would take turns between it and older ones. Called on every tick, also
    /// once the play is no longer the screen on top, as the screen it uncovers comes in over it.
    pub(super) fn keep_last_play(&self, now_ns: u64, snapshot: &mut PlaySnapshot) {
        if now_ns < self.last_until_ns {
            snapshot.clone_from(&*self.last_play);
        }
    }

    /// The metronome as the player just set it on the practice bar, for the settings.
    pub(super) fn take_metronome(&mut self) -> Option<slam_play::metronome::MetronomeConfig> {
        let changed = self.game.as_mut()?.session.take_metronome_changed()?;
        self.metronome = changed;
        Some(changed)
    }

    /// The practice key over the play goes down or up (ADR-0265).
    pub(super) fn hold_practice(&mut self, down: bool, now_ns: u64) {
        if let Some(game) = self
            .game
            .as_mut()
            .filter(|game| game.ending == Ending::Playing)
        {
            game.session.hold_practice(down, now_ns);
        }
    }

    /// The window is `width` × `height` points.
    pub(super) fn set_size(&mut self, width: f32, height: f32) {
        self.points = [width, height];
        if let Some(game) = &mut self.game {
            game.session.set_layout(PlayfieldLayout::new(width, height));
        }
    }

    /// Hands changed settings to the audio thread and to the next play (ADR-0048). Does
    /// not block; allocates only to ask for another output (ADR-0089).
    pub(super) fn apply_settings(&mut self, settings: &Settings, muted: bool, music: f32) {
        self.pause_menu = (
            settings.gameplay.pause_menu_style,
            settings.gameplay.pause_menu_scale,
            settings.general.colour_scheme,
        );
        self.effects = settings.general.effects;
        self.hold_ns = hold_ns(settings);
        self.restart_animation = settings.gameplay.restart_animation;
        self.practice = settings.gameplay.practice;
        self.metronome = settings.metronome;
        self.reskin_now = settings.skin.apply_in_play == crate::settings::model::ReskinTiming::Now;
        if let Some(game) = &mut self.game {
            style_menu(&mut game.session, self.pause_menu, game.stable_pause);
            game.session.set_menu_effects(self.effects);
            game.session.set_hold_ns(self.hold_ns);
            game.session.set_restart_animation(self.restart_animation);
            game.session
                .set_practice_allowed(self.practice && !game.watched);
            game.session.set_metronome(self.metronome);
        }
        let audio = &mut self.audio;
        audio.volumes.sync(
            Volumes::of(&settings.audio)
                .muted(muted)
                .music_scaled(music),
            &mut audio.mixer,
            &mut audio.player,
            &mut audio.previews,
        );
        self.want_output(&settings.audio);
        // One output at a time, and none under a play: its clock follows the output.
        if !self.switching
            && self.game.is_none()
            && (self.retry_output || output::output_changed(&settings.audio, &self.requested))
            && let Some(link) = &mut self.output
        {
            // Allocates, as the player picked another device or buffer; a full ring asks
            // again on the next tick.
            if link
                .request(Request::Open(Box::new(settings.audio.clone())))
                .is_ok()
            {
                // Another output is worth another word, if it fails as the last one did.
                if output::output_changed(&settings.audio, &self.requested) {
                    self.told = None;
                }
                self.requested.clone_from(&settings.audio);
                self.switching = true;
                self.retry_output = false;
                self.leave_music();
            }
        }
        // A play copies these when it starts (ADR-0049 for the bindings).
        self.input.bindings = settings.input.bindings;
        // The open device's own offset, or the global one (ADR-0231); follows an output switch
        // on the next tick. No allocation: a map lookup by the device's key.
        self.input.offsets.global_ms = settings.timing.effective_offset(&self.audio.device.key);
        self.input.mouse_buttons = settings.gameplay.mouse_buttons;
        self.input.disable_win_key = settings.gameplay.disable_win_key;
    }

    /// Sends the miss browser's preview requests to the loader and passes the previews it
    /// makes to the draw thread (ADR-0249). Navigation: allocates when a miss is picked.
    fn miss_previews(&mut self, now_ns: u64, state: &mut ShellState) {
        state.want_preview(now_ns);
        if let Some(request) = state.take_preview_request() {
            let options = state.play_options();
            if !self
                .loader
                .request_preview(request.clone(), options, self.audio.sample_rate)
            {
                state.return_preview_request(request);
            }
        }
        while let Some(message) = state.poll_preview() {
            let crate::miss_preview::PreviewMessage { id, result } = message;
            match result {
                Ok(ready) if state.preview_wanted(id) => {
                    let crate::miss_preview::PreviewReady { scene, frames } = *ready;
                    let span = frames.span();
                    match self.previews.push(MissPreview { id, scene, frames }) {
                        Ok(()) => state.preview_ready(id, span, now_ns),
                        Err(rtrb::PushError::Full(preview)) => {
                            self.loader.free(Trash::Other(Box::new(preview)));
                            state.preview_failed(id, now_ns);
                        }
                    }
                }
                Ok(ready) => self.loader.free(Trash::Other(ready)),
                Err(_) => state.preview_failed(id, now_ns),
            }
        }
    }

    /// Takes requests, prepared plays and track events; ends a quit play. Allocates only
    /// when a play is asked for, starts or ends; logs and frees on the loader thread.
    pub(super) fn advance(&mut self, now_ns: u64, state: &mut ShellState) {
        self.end_game(now_ns, state);
        while let Some(path) = self.loader.saved_replay() {
            if let Some(older) = state.replay_saved(path, now_ns) {
                self.loader.free(Trash::Path(older));
            }
        }
        state.take_results_details(now_ns);
        self.miss_previews(now_ns, state);
        self.watch_output(now_ns, state);
        self.switch_output(now_ns, state);
        let live = !(self.switching || self.no_output);
        self.audio_feed.follow(live.then(|| self.audio.reading()));
        if !self.no_output {
            state.set_no_audio(false);
        }
        self.intro_sound(state);
        self.player_model(now_ns, state);
        let commands = state.take_music_commands();
        self.menu_music(now_ns, state, commands);
        state.set_menu_track(self.music_at);
        let track_ms = self.menu_track_ms(now_ns);
        state.set_menu_track_ms(track_ms);
        let mut spectrum = [0.0; slam_audio::SPECTRUM_BINS];
        let heard = self.menu_spectrum(now_ns, &mut spectrum);
        state.set_menu_spectrum(heard.then_some(&spectrum));
        self.tell_player(state, track_ms);
        let noted = state.take_ui_sounds();
        let at = state.ui_sounds.at();
        let skin = state.menu_skin().cloned();
        self.ui_sounds
            .follow(&state.live_settings().audio, skin.as_ref());
        self.ui_sounds
            .play(now_ns, noted, at, &mut self.audio.mixer);
        self.sounds_page(state);
        if let Some(kind) = state.take_feedback_request() {
            crate::feedback::open(kind);
        }
        if let Some(link) = &mut self.output {
            if let Some(settings) = state.take_device_list_request() {
                // A full ring drops it: the screen keeps the list it has.
                let _ = link.request(Request::List(Box::new(settings.clone())));
            }
            if let Some(mut list) = link.list() {
                state.set_devices(&mut list);
            }
        }
        // Tried until the queue takes it, while no play owns the track.
        if self.track_reset
            && self.game.is_none()
            && slam_play::fail::reset_track(&mut self.audio.player).is_ok()
        {
            self.track_reset = false;
        }
        if state.take_track_stop() {
            // A failed command leaves the track playing under the song select.
            let _ = self.audio.player.pause();
            // Nor does another output play it on: a lost one never took the pause.
            self.track = None;
            // The results go: the track loses the play's mods.
            self.track_reset = true;
        }
        // From the song select, or the results playing their beatmap again.
        let request = match state.take_play_request() {
            Some((set, difficulty)) => Some(state.file(set, difficulty).cloned()),
            None => state
                .take_retry_request()
                .then(|| state.last_file().cloned()),
        };
        if let Some(map) = request {
            self.next_request += 1;
            let asked = match map {
                // A play started on a closed output would never hear its track.
                Some(map) if self.game.is_none() && !self.switching && !self.no_output => {
                    // The mods the profile offers, before they reach the beatmap.
                    let options = PlayOptions {
                        mods: state.rules().offered_mods(state.selected_mods()),
                        ..state.play_options()
                    };
                    self.play_requested = Some((self.next_request, options.clone(), state.rules()));
                    self.loader
                        .request(self.next_request, map, options, self.audio.sample_rate)
                }
                Some(_) if self.no_output => {
                    tracing::warn!("play: not started, no audio output is open");
                    state.ui_sounds.push(crate::menu_sounds::MenuSound::Denied);
                    state.set_no_audio(true);
                    false
                }
                Some(_) if self.switching => {
                    tracing::warn!("play: not started, the audio output is being switched");
                    false
                }
                _ => false,
            };
            if asked {
                self.free_pending();
                self.pending = Pending::Preparing(self.next_request);
            } else {
                state.finish_loading(now_ns, None);
            }
        }
        self.ask_reskin(state);
        let loaded = match self.loader.poll() {
            Some(loaded) if matches!(self.reskin, Reskin::Preparing(id, ..) if id == loaded.id) => {
                self.take_reskin(loaded);
                None
            }
            other => other,
        };
        self.apply_reskin();
        if let Some(loaded) = loaded {
            let current = matches!(self.pending, Pending::Preparing(id) if id == loaded.id);
            match loaded.result {
                Ok(mut prepared) if current && state.is_loading() => {
                    let audio = std::mem::take(&mut prepared.audio);
                    let track = audio.clone();
                    match self.audio.player.load(TrackSource::File(audio)) {
                        Ok(generation) => {
                            self.track = Some(track);
                            self.pending = Pending::Track {
                                id: loaded.id,
                                prepared,
                                generation,
                                since_ns: now_ns,
                                opened: false,
                            }
                        }
                        Err(error) => {
                            self.loader.free(Trash::Prepared(prepared));
                            self.loader.free(Trash::TrackCommand(error));
                            self.pending = Pending::Idle;
                            state.finish_loading(now_ns, None);
                        }
                    }
                }
                // Cancelled, or an older request's.
                Ok(prepared) => {
                    self.loader.free(Trash::Prepared(prepared));
                    if current {
                        self.pending = Pending::Idle;
                    }
                }
                // The loader logged it.
                Err(message) => {
                    self.loader.free(Trash::Message(message));
                    if current {
                        self.pending = Pending::Idle;
                        if state.is_loading() {
                            state.finish_loading(now_ns, None);
                        }
                    }
                }
            }
        }
        if let Pending::Track {
            id,
            generation,
            since_ns,
            opened,
            ..
        } = self.pending
        {
            if !state.is_loading() {
                self.free_pending();
                return;
            }
            let event = if opened {
                None
            } else {
                self.audio.player.poll_event()
            };
            match event {
                Some(MusicEvent::Loaded { generation: g, .. }) if g == generation => {
                    if let Pending::Track { opened, .. } = &mut self.pending {
                        *opened = true;
                    }
                    // The screen before play may go now (ADR-0190).
                    let starts_in_break = match &self.pending {
                        Pending::Track { prepared, .. } => starts_in_break(&prepared.beatmap),
                        _ => false,
                    };
                    state.set_play_prepared(now_ns, starts_in_break);
                    self.start_when_allowed(state, id, now_ns);
                }
                None if opened => self.start_when_allowed(state, id, now_ns),
                Some(event @ MusicEvent::Failed { generation: g, .. }) => {
                    self.loader.free(Trash::Music(event));
                    if g == generation {
                        self.free_pending();
                        state.finish_loading(now_ns, None);
                    }
                }
                Some(MusicEvent::Loaded { .. }) => {}
                None if now_ns.saturating_sub(since_ns) > TRACK_TIMEOUT_NS => {
                    self.free_pending();
                    state.finish_loading(now_ns, None);
                }
                None => {}
            }
        }
    }

    /// Moves a quit play along: its sounds stop and its screen goes; once the mixer has
    /// let go of its samples, the loader frees the session.
    fn end_game(&mut self, now_ns: u64, state: &mut ShellState) {
        let mixer = &mut self.audio.mixer;
        if let Some(game) = &mut self.game
            && game.ending == Ending::Sounds
            // A full queue retries on the next tick; nobody empties a lost output's.
            && (self.no_output
                || game.session.stop_sounds(mixer) && mixer.stop_all().is_ok())
            && let Some(mut game) = self.game.take()
        {
            self.win_key.set_blocked(false);
            // The results come from the session before it retires.
            let results = game.session.results().map(|r| {
                let date = crate::local_time::now_text();
                let guest = self.localizer.format("player-guest", None);
                results::results_data(
                    game.id,
                    std::mem::take(&mut game.title),
                    game.mods,
                    &r,
                    &self.localizer,
                    results::extra(
                        &game.info,
                        &guest,
                        &date,
                        game.session.health_curve(),
                        game.session.hit_offsets(),
                        &self.localizer,
                    ),
                    results::header(
                        &game.info,
                        &guest,
                        &if game.session.practised() {
                            self.localizer
                                .format("results-b-practice", None)
                                .into_owned()
                        } else {
                            date.clone()
                        },
                        &game.mods,
                    ),
                )
            });
            // The track plays on under the results, as in lazer; a failed command leaves it
            // playing under the song select.
            if results.is_none() {
                let _ = self.audio.player.pause();
                // Nor does another output play it on: a lost one never took the pause.
                self.track = None;
            }
            // A failed play leaves the track stopped and filtered, a play with rate mods
            // sped up; the next play resets it too, but the song select may play it before.
            // Under the results the track keeps the mods until they go, as lazer's
            // `Player.OnExiting` resets it (ADR-0055).
            self.track_reset = results.is_none();
            if let Some(map) = game.map.take() {
                let offset = game.session.beatmap_offset();
                // The hits must be the player's: with Autopilot they are.
                let judged = !game
                    .mods
                    .iter()
                    .any(|m| matches!(m.as_str(), "AT" | "RX" | "CN"));
                let timing = judged.then(|| game.session.timing()).flatten();
                state.note_play_end(map, offset, timing);
            }
            state.leave_play(now_ns, results);
            // Two quits in a row on a stuck mixer: the older session goes anyway.
            if let Some(old) = self.retiring.replace(Retiring {
                session: game.session,
                beatmap: game.beatmap,
                idle_since: None,
            }) {
                self.loader.free(old.into_trash());
            }
        }
        if let Some(retiring) = &mut self.retiring {
            // The session still holds every sample: these only drop references.
            mixer.collect();
            if mixer.stats().active_voices.load(Ordering::Acquire) == 0 {
                let since = *retiring.idle_since.get_or_insert(now_ns);
                if now_ns.saturating_sub(since) >= VOICES_IDLE_NS {
                    mixer.collect();
                    if let Some(retiring) = self.retiring.take() {
                        self.loader.free(retiring.into_trash());
                    }
                }
            } else {
                retiring.idle_since = None;
            }
        }
    }

    /// Starts the opened play `id` once the shell lets it (ADR-0190).
    fn start_when_allowed(&mut self, state: &mut ShellState, id: u64, now_ns: u64) {
        if !state.play_may_start(now_ns) {
            return;
        }
        if self.scenes.slots() == 0 {
            // The draw thread has not taken the last scene (a reskin's of the play before,
            // ADR-0096): a play without a scene must not start.
            self.free_pending();
            state.finish_loading(now_ns, None);
        } else if let Pending::Track { mut prepared, .. } =
            std::mem::replace(&mut self.pending, Pending::Idle)
        {
            // Out of the screen before play's black: no flash of the background first.
            if matches!(state.stack().top(), AppScreen::Loader(_)) {
                prepared.scene.settle_background();
            }
            let title = state.last_title().to_owned();
            let info = state.last_info().clone();
            let map = state.last_file().cloned();
            // In the play's own area, as its events come (ADR-0261).
            let [x, y] = state.cursor_points();
            let pointer = [x - self.play_origin[0], y - self.play_origin[1]];
            let offset = map.as_ref().map_or(0.0, |map| state.beatmap_offset(map));
            self.start(id, *prepared, title, info, (map, offset), pointer);
            state.finish_loading(now_ns, Some(id));
        }
    }

    /// Frees a prepared play nobody waits for.
    pub(super) fn free_pending(&mut self) {
        if let Pending::Track { prepared, .. } = std::mem::replace(&mut self.pending, Pending::Idle)
        {
            self.loader.free(Trash::Prepared(prepared));
        }
    }

    /// Starts `prepared` as play `id` of the beatmap file `map` on its opened track, with
    /// the offset the file last had. Navigation.
    /// Starts the prepared play; `pointer` is the mouse in window points, for the skip
    /// button before the first motion (ADR-0141).
    pub(super) fn start(
        &mut self,
        id: u64,
        prepared: Prepared,
        title: String,
        info: results::PlayInfo,
        (map, beatmap_offset): (Option<PathBuf>, f64),
        pointer: [f32; 2],
    ) {
        let Prepared {
            beatmap,
            mods,
            sounds,
            scene,
            beatmap_hash,
            beatmap_bytes,
            live_pp,
            ..
        } = prepared;
        let shown_mods = results::mods(&mods);
        // The difficulty as the mods make it, for the results' details (ADR-0161).
        let info = results::PlayInfo {
            difficulty: Some(slam_osu::statistics::adjusted_display_difficulty(
                beatmap.difficulty,
                &mods,
            )),
            rate: mods.rate().rate,
            ..info
        };
        let mut input = LiveInput::new(
            self.input.bindings,
            PlayfieldLayout::new(self.points[0], self.points[1]),
        );
        input.set_mouse_buttons_disabled(!self.input.mouse_buttons);
        // The profile asked with this play's request; a play without one (none is known)
        // takes lazer's, which offers every mod.
        let profile = match &self.play_requested {
            Some((request, _, profile)) if *request == id => *profile,
            _ => RulesProfile::Lazer,
        };
        let session = Box::new(PlaySession::new(
            &beatmap,
            &mods,
            profile,
            &self.audio.player,
            input,
            sounds,
            Offsets {
                beatmap_ms: beatmap_offset,
                ..self.input.offsets
            },
        ));
        let mut session = session;
        session.set_live_pp(live_pp);
        let stable_pause = scene.stable_pause_sizes();
        style_menu(&mut session, self.pause_menu, stable_pause);
        session.set_menu_placement(scene.menu_placement());
        let (skip_element, skip_size) = scene.skip_button();
        session.set_skip_button(skip_element, skip_size);
        session.set_skip_style(scene.skip_style());
        session.set_service_options(scene.service_options());
        session.set_hold_ns(self.hold_ns);
        session.set_pointer(slam_osu::Vec2::new(pointer[0], pointer[1]));
        session.set_menu_effects(self.effects);
        session.set_restart_animation(self.restart_animation);
        // Autoplay is watched, not practised.
        let watched = mods.is_autoplay();
        session.set_practice_allowed(self.practice && !watched);
        session.set_metronome(self.metronome);
        let replay_beatmap = Arc::new(ReplayBeatmap {
            hash: beatmap_hash,
            map: beatmap,
            bytes: beatmap_bytes,
            name: map.as_ref().map_or_else(String::new, |map| {
                map.file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default()
            }),
        });
        self.loader.free(Trash::Other(Box::new(mods)));
        // The caller checked for a free slot.
        let _ = self.scenes.push((id, scene));
        self.game = Some(Game {
            session,
            ending: Ending::Playing,
            id,
            title,
            info,
            mods: shown_mods,
            map,
            beatmap: replay_beatmap,
            stable_pause,
            watched,
            options: self
                .play_requested
                .take()
                .and_then(|(request, options, _)| (request == id).then_some(options)),
        });
    }
}

/// The backend `name` names if this build has it, else the first available one.
pub(super) fn pick_backend(name: Option<&str>, available: &[Backend]) -> Option<Backend> {
    let named = name.and_then(|name| {
        let backend = Backend::from_name(name).filter(|b| available.contains(b));
        if backend.is_none() {
            tracing::warn!("audio: backend {name} is not available, taking the first one");
        }
        backend
    });
    named.or_else(|| available.first().copied())
}

/// The device to open: the saved one while the backend still lists it, else the default.
/// An endpoint can vanish between runs (unplugged, or recreated with a new id when its
/// format changes on Windows); opening it would leave the game without sound. `listed` is
/// `None` when the backend cannot list its devices: the saved one is tried as is.
pub(super) fn pick_device(
    saved: Option<&str>,
    listed: Option<&[slam_audio::DeviceInfo]>,
) -> Option<String> {
    let saved = saved?;
    match listed {
        Some(devices) if !devices.iter().any(|d| d.id == saved) => {
            tracing::warn!("audio: device {saved} is gone, taking the default one");
            None
        }
        _ => Some(saved.to_owned()),
    }
}

/// The output devices of the backend the settings pick, for the settings screen (#286):
/// at the start, then by the output thread each time the screen opens (ADR-0089). Empty if
/// the backend cannot list them.
pub(super) fn output_devices(settings: &crate::settings::Audio) -> Vec<slam_audio::DeviceInfo> {
    let Some(backend) = pick_backend(settings.backend.as_deref(), Backend::available()) else {
        return Vec::new();
    };
    slam_audio::devices(backend).unwrap_or_else(|e| {
        tracing::warn!("audio: cannot list the output devices: {e}");
        Vec::new()
    })
}

/// The mixer, the players and their handles at one rate: an output without its stream.
struct Silent {
    audio: Audio,
    mixer: slam_audio::Mixer,
}

/// Makes the mixer and the music players of an output at `sample_rate`, with the volumes
/// of `settings`.
fn build_audio(
    settings: &crate::settings::Audio,
    sample_rate: u32,
) -> Result<Silent, slam_audio::AudioError> {
    let (mut mixer, mut mixer_handle) = slam_audio::mixer(&MixerConfig {
        sample_rate,
        channels: CHANNELS,
        ..MixerConfig::default()
    })?;
    let music_config = MusicConfig {
        sample_rate,
        channels: CHANNELS,
        ..MusicConfig::default()
    };
    let (music, mut player) = slam_audio::music(&music_config)?;
    mixer.set_music(music)?;
    let volumes = Volumes::of(settings);
    let queued = |result: Result<(), slam_audio::PlayError>| {
        result.map_err(|e| slam_audio::AudioError::Stream(e.to_string()))
    };
    let mut deck = || {
        let (music, mut preview) = slam_audio::music(&music_config)?;
        mixer.add_music(music)?;
        queued(preview.set_volume(volumes.menu_music))?;
        Ok::<_, slam_audio::AudioError>(preview)
    };
    let previews = [deck()?, deck()?];
    queued(player.set_volume(volumes.music))?;
    queued(mixer_handle.set_master_gain(volumes.master))?;
    queued(mixer_handle.set_group_gain(VoiceGroup::Hitsounds, volumes.hitsounds))?;
    queued(mixer_handle.set_group_gain(VoiceGroup::Effects, volumes.effects))?;
    queued(mixer_handle.set_group_delay(VoiceGroup::Hitsounds, volumes.hitsound_delay_ms))?;
    Ok(Silent {
        audio: Audio {
            output: Arc::new(AudioPosition::new()),
            music: Arc::clone(player.position()),
            player,
            previews,
            mixer: mixer_handle,
            volumes: AppliedVolumes::new(volumes),
            sample_rate,
            counters: Arc::default(),
            buffer_frames: settings.buffer_frames,
            device: rows::OutputDevice::default(),
            substitute: false,
        },
        mixer,
    })
}

/// The handles of no output (ADR-0318): the game starts with them when none opened, and
/// nobody takes their commands, as after an output is lost.
pub(super) fn silent_audio(
    settings: &crate::settings::Audio,
    reason: output::Reason,
) -> Result<Audio, slam_audio::AudioError> {
    // A device that is taken still tells its rate, which the sounds loaded at the start are
    // made for. Any other is not asked: a server that hangs would hold the start once more.
    let rate = pick_backend(settings.backend.as_deref(), Backend::available())
        .filter(|_| reason == output::Reason::Busy)
        .map_or(slam_audio::DEFAULT_SAMPLE_RATE, |backend| {
            slam_audio::stream_rate(slam_audio::device_rate(backend, settings.device.as_deref()))
        });
    Ok(build_audio(settings, rate)?.audio)
}

/// Fails while there is no right device to open. With no device at all, a PipeWire stream
/// opens and plays to nothing. And as the server starts, some devices are there before the
/// chosen one (`missing`) and before the system has named its `default`:
/// whoever can wait (`patient`) should, rather than take another (ADR-0319).
pub(super) fn ready_to_open(
    listed: Option<&[slam_audio::DeviceInfo]>,
    missing: Option<&str>,
    default: Option<&str>,
    patient: bool,
) -> Result<(), output::OpenError> {
    let not_found = |what: String, not_ready| {
        Err(output::OpenError {
            not_ready,
            ..slam_audio::AudioError::NotFound(what).into()
        })
    };
    match (listed, missing) {
        (Some([]), _) => not_found("the system has no output device".to_owned(), false),
        (_, Some(missing)) if patient && default.is_none() => {
            not_found(format!("{missing}; the system names no default yet"), true)
        }
        _ => Ok(()),
    }
}

/// Opens the output the settings name with the mixer and music player, at `rate` if given: a
/// play's sounds are made for it (ADR-0319). See [`ready_to_open`] for `patient`.
pub(super) fn open_audio(
    settings: &crate::settings::Audio,
    rate: Option<u32>,
    patient: bool,
) -> Result<(Audio, OpenOutput), output::OpenError> {
    let backend =
        pick_backend(settings.backend.as_deref(), Backend::available()).ok_or_else(|| {
            slam_audio::AudioError::Unavailable("no audio backend in this build".to_owned())
        })?;
    // Listed for the chosen device's check and for the name the offset row shows.
    let listed = slam_audio::devices(backend).ok();
    let device = pick_device(settings.device.as_deref(), listed.as_deref());
    let substitute = settings.device.is_some() && device.is_none();
    // The device the output plays to: the named one, else the one the system names for us.
    let device_id = device
        .clone()
        .or_else(|| slam_audio::default_device(backend).ok().flatten());
    ready_to_open(
        listed.as_deref(),
        settings.device.as_deref().filter(|_| substitute),
        device_id.as_deref(),
        patient,
    )?;
    // The device's own rate spares the system a resampler and lets WASAPI LowLatency
    // and Exclusive open (ADR-0102).
    let sample_rate = rate.unwrap_or_else(|| {
        slam_audio::stream_rate(slam_audio::device_rate(backend, device.as_deref()))
    });
    tracing::info!(sample_rate, "audio: mixer rate");
    let Silent { audio, mixer } = build_audio(settings, sample_rate)?;
    let stream = slam_audio::open_output(
        backend,
        StreamConfig {
            device,
            sample_rate,
            channels: CHANNELS,
            buffer_frames: settings.buffer_frames,
            name: "SLAM".to_owned(),
        },
        Box::new(mixer),
    )?;
    let output = output_device(backend, device_id.as_deref(), listed.as_deref());
    // The stream's own backend is the mode opened after any fallback.
    tracing::info!(
        "{}",
        super::audio_log::Granted {
            requested_backend: backend.name(),
            backend: stream.backend().name(),
            device: output
                .name
                .as_deref()
                .or(device_id.as_deref())
                .unwrap_or("default"),
            sample_rate: stream.config().sample_rate,
            requested_frames: settings.buffer_frames,
            frames: stream.config().buffer_frames,
        }
        .line()
    );
    let audio = Audio {
        output: Arc::clone(stream.position()),
        counters: Arc::clone(stream.counters()),
        buffer_frames: stream.config().buffer_frames,
        device: output,
        substitute,
        ..audio
    };
    // Once the output is open: a failed open keeps the last backend that did.
    crate::feedback::set_audio(format!("{backend:?}"));
    let output = OpenOutput {
        stream,
        backend,
        device: device_id,
        kept_rate: rate.is_some(),
    };
    Ok((audio, output))
}

/// The key the offset of the device `id` is saved under: `<backend>:<id>`, or
/// `<backend>:default` when the backend did not tell (ADR-0231). The name is the one `listed`
/// has for it. Allocates: call it where outputs open.
pub(super) fn output_device(
    backend: Backend,
    id: Option<&str>,
    listed: Option<&[slam_audio::DeviceInfo]>,
) -> rows::OutputDevice {
    let key = format!("{}:{}", backend.name(), id.unwrap_or("default"));
    let name = id.and_then(|id| {
        listed?
            .iter()
            .find(|d| d.id == id)
            .map(|d| Arc::<str>::from(d.name.as_str()))
    });
    rows::OutputDevice {
        key: key.into(),
        name,
    }
}
