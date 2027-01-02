//! The host's menu music: the player's commands, the track and the intro's sound.

use super::*;

impl PlayHost {
    /// Takes the output the output thread opened, once no play, play's preparation or
    /// play's track waits on the old one (ADR-0089; the preparation's samples are at the old
    /// output's rate, ADR-0102): the track plays on from where the old output left it, with its
    /// rate. The old handles go to the output thread to be freed: their player joins its
    /// decoder. Allocates only then.
    pub(super) fn switch_output(&mut self, state: &mut ShellState) {
        let Some(link) = &mut self.output else {
            return;
        };
        if let Some(old) = self.retired.take()
            && let Err(Request::Retire(old)) = link.request(Request::Retire(old))
        {
            self.retired = Some(old);
        }
        if !self.switching
            || self.retired.is_some()
            || self.game.is_some()
            || matches!(self.pending, Pending::Preparing(_) | Pending::Track { .. })
        {
            return;
        }
        let mut new = match link.opened() {
            None => return,
            Some(output::Opened::Lost(reason)) => {
                self.switching = false;
                self.no_output = true;
                tell(&mut self.told, state, AudioTrouble::NotOpened, reason);
                return;
            }
            Some(output::Opened::Asked(new)) => {
                if new.substitute {
                    tell(
                        &mut self.told,
                        state,
                        AudioTrouble::Substitute,
                        output::Reason::NotFound,
                    );
                } else {
                    self.told = None;
                }
                new
            }
            Some(output::Opened::Previous(new, reason)) => {
                tell(&mut self.told, state, AudioTrouble::Previous, reason);
                new
            }
        };
        self.switching = false;
        self.no_output = false;
        self.retry_output = false;
        let music = self
            .audio
            .music
            .read()
            .filter(|m| m.generation == self.audio.player.generation());
        let resume = output::resume_point(self.audio.output.read(), music, new.sample_rate);
        if let (Some(track), Some((frame, playing))) = (&self.track, resume) {
            let player = &mut new.player;
            // A fresh queue takes these; a failure leaves the track stopped.
            let _ = player.set_rate(self.audio.player.rate());
            let _ = player
                .load(TrackSource::File(track.clone()))
                .and_then(|_| player.seek(frame));
            if playing {
                let _ = player.play();
            }
        }
        std::mem::swap(&mut self.audio, &mut new);
        // The new preview decks play at the speed of a new player.
        self.preview_speed = None;
        // Voice ids count anew in the new mixer.
        self.intro_voices = [VoiceId::NONE; 2];
        // The new decks start from nothing: the menu music starts over.
        self.menu_music = MenuMusic::default();
        if let Err(Request::Retire(old)) = link.request(Request::Retire(new)) {
            self.retired = Some(old);
        }
    }

    /// Notices an output that failed while open (a device unplugged or taken away), and the
    /// settings closing without one, which asks for it once more (ADR-0318). One relaxed
    /// load a tick; allocates only when there is something to tell.
    pub(super) fn watch_output(&mut self, now_ns: u64, state: &mut ShellState) {
        if state.take_settings_closed() && self.no_output && !self.switching {
            self.retry_output = true;
        }
        if !self.switching && !self.no_output && self.audio.counters.failed.load(Ordering::Relaxed)
        {
            tracing::warn!("audio: the output failed; no sound until another opens");
            self.no_output = true;
            tell(
                &mut self.told,
                state,
                AudioTrouble::Lost,
                output::Reason::Other,
            );
            // A play on its way would start on a clock that stands still.
            if !matches!(self.pending, Pending::Idle) {
                self.free_pending();
                state.finish_loading(now_ns, None);
            }
        }
    }

    /// Plays the startup intro's sound when it starts and fades it out with a skip
    /// (ADR-0114). A full queue loses the sound: the intro goes on silent.
    pub(super) fn intro_sound(&mut self, state: &mut ShellState) {
        let events = state.take_intro_events();
        if self.no_output {
            return;
        }
        for (sample, voice) in self.intro_sounds.iter().zip(&mut self.intro_voices) {
            if events.started
                && let Some(sample) = sample
            {
                let params = VoiceParams {
                    group: VoiceGroup::Effects,
                    ..VoiceParams::default()
                };
                *voice = self
                    .audio
                    .mixer
                    .play_voice(sample, params)
                    .unwrap_or(VoiceId::NONE);
            }
            if events.skipped && *voice != VoiceId::NONE {
                let ramp_ms = slam_ui::intro::SKIP_NS as f64 / 1e6;
                let _ = self.audio.mixer.set_voice_gain(*voice, 0.0, ramp_ms);
            }
        }
    }

    /// Finds the tracks' beatmaps again in a new list: while the library is read it is
    /// published several times, each time in another order.
    fn follow_files(&mut self, files: &Arc<SongFiles>) {
        if Arc::ptr_eq(&self.music_files, files) {
            return;
        }
        // The library thread frees the old one.
        let old = std::mem::replace(&mut self.music_files, Arc::clone(files));
        self.music_at = self.music_at.and_then(|at| moved_to(&old, files, at));
        if let Some(first) = &mut self.first_track
            && let Some(at) = moved_to(&old, files, first.at)
        {
            first.at = at;
        }
    }

    /// Fades every track out and says goodbye (ADR-0257). Returns how long the voice speaks.
    pub(super) fn say_goodbye(&mut self) -> Duration {
        if self.no_output {
            return Duration::ZERO;
        }
        for player in std::iter::once(&mut self.audio.player).chain(&mut self.audio.previews) {
            menu_music::Deck::fade(player, 0.0, 0.0, LEAVE_MUSIC_MS, slam_audio::Easing::Out);
        }
        let Some(sample) = &self.goodbye else {
            return Duration::ZERO;
        };
        let params = VoiceParams {
            group: VoiceGroup::Effects,
            ..VoiceParams::default()
        };
        if self.audio.mixer.play_voice(sample, params).is_err() {
            return Duration::ZERO;
        }
        let frames = sample.data().len() / usize::from(CHANNELS);
        Duration::from_secs_f64(frames as f64 / f64::from(self.audio.sample_rate))
    }

    /// Plays the menus' music the screens call for (ADR-0090). Allocates only when another
    /// track starts; frees failed tracks' messages on the loader thread.
    pub(super) fn menu_music(
        &mut self,
        now_ns: u64,
        state: &mut ShellState,
        commands: toolbar::MusicCommands,
    ) {
        // Without an output nothing takes the decks' commands: they would only fill up.
        if self.no_output {
            state.first_track_known = true;
            return;
        }
        for deck in 0..2 {
            while let Some(event) = self.audio.previews[deck].poll_event() {
                match event {
                    MusicEvent::Loaded { generation, length } => {
                        self.menu_music
                            .loaded(deck, generation, length, &mut self.audio.previews);
                    }
                    MusicEvent::Failed { generation, .. } => {
                        self.menu_music
                            .failed(now_ns, deck, generation, &mut self.audio.previews);
                        self.loader.free(Trash::Music(event));
                    }
                }
            }
        }
        let selected = state.selected();
        if selected != self.selection.0 {
            self.selection = (selected, now_ns);
        }
        let settled = now_ns.saturating_sub(self.selection.1) >= SELECTION_DEBOUNCE_NS;
        let gameplay =
            self.game.is_some() || !matches!(self.pending, Pending::Idle) || state.is_loading();
        let want = if !state.live_settings().audio.menu_music
            || gameplay
            || state.intro_holds_music(now_ns)
        {
            Want::Silence
        } else {
            match state.stack().top() {
                // A saved score opened from the song select keeps its music (ADR-0249).
                AppScreen::Results(results) if results.viewed() => Want::Keep,
                AppScreen::Play(_) | AppScreen::Results(_) | AppScreen::Loader(_) => Want::Silence,
                AppScreen::SongSelect => selected
                    .filter(|_| settled)
                    .and_then(|at| Some((at, state.files.get(at.0)?.get(at.1)?)))
                    .and_then(|(at, file)| {
                        Some(Want::Preview {
                            path: file.audio.as_deref()?,
                            preview_ms: file.preview_ms,
                            at,
                        })
                    })
                    .unwrap_or(Want::Keep),
                AppScreen::Menu(_) => Want::Menu,
                // The music of the screen it opened over plays on (ADR-0193).
                AppScreen::SkinBuilder(_) | AppScreen::HudLayouts(_) | AppScreen::HudEditor(_) => {
                    Want::Keep
                }
            }
        };
        self.follow_files(&state.files);
        if state.wants_first_track() {
            state.first_track_known = true;
            if state.live_settings().audio.menu_music {
                let files: &SongFiles = &state.files;
                self.first_track = state
                    .next_track
                    .pick(files, &mut state.rng, None, |rng| random_track(rng, files));
                state.next_track.commit_pick();
                self.music_at = self.first_track.as_ref().map(|picked| picked.at);
            }
        }
        // The background behind the menu follows the music (ADR-0119).
        if matches!(want, Want::Preview { .. }) {
            self.music_at = selected;
        }
        if want != Want::Silence {
            self.player_commands(
                now_ns,
                (&*state.files, &mut state.next_track, &mut state.rng),
                commands,
            );
        }
        self.preview_speed(state);
        let music_at = &mut self.music_at;
        let files: &SongFiles = &state.files;
        let next_track = &mut state.next_track;
        let rng = &mut state.rng;
        let first_track = &mut self.first_track;
        let mut picked_at = None;
        let started = self
            .menu_music
            .tick(now_ns, want, &mut self.audio.previews, |ended| {
                // The one shown since the start, unless the library has changed under it.
                let first = first_track.take().filter(|first| {
                    next_track::picked_at(files, first.at).is_some_and(|at| at.path == first.path)
                });
                let picked = first
                    .or_else(|| next_track.pick(files, rng, ended, |rng| random_track(rng, files)));
                picked_at = picked.as_ref().map(|picked| picked.at);
                picked
            });
        if started {
            next_track.commit_pick();
            *music_at = picked_at;
        } else {
            next_track.abort_pick();
        }
    }

    /// Carries out what the toolbar's player asked of the menu music (ADR-0178): a seek, a
    /// pause or play, and on the main menu the previous and next track (the song select
    /// moves its selection instead, and the music follows).
    pub(super) fn player_commands(
        &mut self,
        now_ns: u64,
        picker: Picker<'_>,
        commands: toolbar::MusicCommands,
    ) {
        if commands == toolbar::MusicCommands::default() {
            return;
        }
        let decks = &mut self.audio.previews;
        if let Some(share) = commands.seek
            && let Some(length) = self.menu_music.length_ms(decks)
        {
            self.menu_music
                .seek_ms(f64::from(share.clamp(0.0, 1.0)) * length, decks);
        }
        if let Some(ms) = commands.turn_ms {
            self.menu_music.turn_to(now_ns, ms, decks);
        }
        if let Some(ms) = commands.seek_ms {
            self.menu_music.seek_ms(ms, decks);
        }
        if commands.play_pause
            || commands
                .hold
                .is_some_and(|h| h != self.menu_music.is_paused())
        {
            self.menu_music.toggle_pause(now_ns, decks);
        }
        if commands.previous
            && let menu_music::Previous::Started(at) =
                self.menu_music
                    .previous(now_ns, Some(self.player_ms), decks)
        {
            self.music_at = Some(at);
        }
        if commands.next
            && let Some(at) = self.skip_to_next(now_ns, picker)
        {
            self.music_at = Some(at);
        }
    }

    /// The player's Next on the main menu: the queue, else the source (ADR-0232).
    fn skip_to_next(
        &mut self,
        now_ns: u64,
        (files, next_track, rng): Picker<'_>,
    ) -> Option<(usize, usize)> {
        let started = self.menu_music.next(now_ns, &mut self.audio.previews, || {
            next_track.pick(files, rng, None, |rng| random_track(rng, files))
        });
        if started.is_some() {
            next_track.commit_pick();
        } else {
            next_track.abort_pick();
        }
        started
    }

    /// Carries out the picker's side of the tick (it lives in the state, without audio too)
    /// and then what needs the music: a playlist asked to play starts its first track, unless
    /// the song select is on top (it owns the music then: the selection's preview plays, and
    /// the playlist's first track comes when the menu music is next asked for), and the
    /// loader saves changed playlists.
    pub(super) fn player_model(&mut self, now_ns: u64, state: &mut ShellState) {
        if state.update_player(now_ns) && !self.no_output {
            if state.on_song_select() {
                self.play_on_menu = true;
            } else if let Some(at) = self.skip_to_next(
                now_ns,
                (&*state.files, &mut state.next_track, &mut state.rng),
            ) {
                self.music_at = Some(at);
            }
        }
        if self.play_on_menu && matches!(state.stack().top(), AppScreen::Menu(_)) {
            self.play_on_menu = false;
            if !self.no_output
                && let Some(at) = self.skip_to_next(
                    now_ns,
                    (&*state.files, &mut state.next_track, &mut state.rng),
                )
            {
                self.music_at = Some(at);
            }
        }
        if let Some((path, bytes)) = state.next_track.playlists.take_save()
            && !self.loader.write_file(path, bytes)
        {
            // The loader is behind: asked again on the next tick.
            state.next_track.playlists.mark_dirty();
        }
    }

    /// Tells the toolbar's player what the menu music is doing.
    pub(super) fn tell_player(&mut self, state: &mut ShellState, track_ms: Option<f64>) {
        let available = !self.no_output && self.menu_music.has_track();
        match track_ms {
            Some(ms) => self.player_ms = ms,
            None if !available => self.player_ms = 0.0,
            None => {}
        }
        let length = self.menu_music.length_ms(&self.audio.previews);
        state.set_now_playing(
            available,
            self.menu_music.is_paused(),
            available.then_some(self.player_ms),
            length,
        );
    }

    /// Gives the preview decks the selected rate mods' tempo and frequency in the song
    /// select, and plain speed elsewhere, as lazer's song select (ADR-0167).
    pub(super) fn preview_speed(&mut self, state: &ShellState) {
        let want = match state.stack().top() {
            AppScreen::SongSelect => slam_play::fail::preview_track_speed(state.selected_mods()),
            _ => (1.0, 1.0),
        };
        if self.preview_speed == Some(want) {
            return;
        }
        let (tempo, frequency) = want;
        let applied = self
            .audio
            .previews
            .iter_mut()
            .all(|deck| slam_play::fail::apply_mod_track(deck, tempo, frequency).is_ok());
        self.preview_speed = applied.then_some(want);
    }

    /// Where the menu music is heard at `now_ns`, in ms of its track; `None` while nothing
    /// plays. Lock-free reads only.
    pub(super) fn menu_track_ms(&self, now_ns: u64) -> Option<f64> {
        if self.no_output {
            return None;
        }
        let deck = &self.audio.previews[self.menu_music.active()];
        let output = self.audio.output.read()?;
        let music = deck.position().read()?;
        if music.ended || music.generation != deck.generation() || output.sample_rate == 0 {
            return None;
        }
        let frame = music.track_frame_at(output.output_frame_at(now_ns));
        Some(frame / f64::from(output.sample_rate) * 1000.0)
    }

    /// The menu music's spectrum at `now_ns` into `out` (ADR-0186); false while nothing
    /// plays or the decoder has not measured that far. Lock-free reads only.
    pub(super) fn menu_spectrum(
        &self,
        now_ns: u64,
        out: &mut [f32; slam_audio::SPECTRUM_BINS],
    ) -> bool {
        if self.no_output {
            return false;
        }
        let deck = &self.audio.previews[self.menu_music.active()];
        let (Some(output), Some(music)) = (self.audio.output.read(), deck.position().read()) else {
            return false;
        };
        // Paused (or waiting for data) the music is silent, as lazer's amplitudes are
        // empty for a channel that does not play.
        if music.ended || music.generation != deck.generation() || !music.anchor.moves() {
            return false;
        }
        let frame = music.track_frame_at(output.output_frame_at(now_ns));
        deck.spectrum().read(deck.generation(), frame, out)
    }
}

/// Tells the player of `trouble`, unless that was the last thing `told`.
fn tell(
    told: &mut Option<(AudioTrouble, output::Reason)>,
    state: &mut ShellState,
    trouble: AudioTrouble,
    reason: output::Reason,
) {
    if *told != Some((trouble, reason)) {
        *told = Some((trouble, reason));
        state.note_audio_trouble(trouble, reason);
    }
}

/// What choosing the next track needs: the library, the picker and the generator.
pub(super) type Picker<'a> = (&'a SongFiles, &'a mut NextTrack, &'a mut u64);

/// Where the background comes from (ADR-0119): on the main menu, the skin's folder or the
/// beatmap whose music plays, as `setting` says; elsewhere the song select's selection.
pub(super) fn background_source<'a>(
    on_menu: bool,
    setting: MenuBackground,
    files: &'a Arc<SongFiles>,
    menu_track: Option<(usize, usize)>,
    selected: Option<(usize, usize)>,
    skin: Option<&'a Arc<Path>>,
) -> BackgroundSource<'a> {
    match (on_menu, setting) {
        (true, MenuBackground::Skin) => BackgroundSource::Skin(skin),
        (true, _) => BackgroundSource::Beatmap {
            files,
            selected: menu_track,
        },
        (false, _) => BackgroundSource::Beatmap { files, selected },
    }
}

/// A random difficulty with an audio file in `files`, for the main menu (ADR-0090): a few
/// tries, `None` for a library without one.
pub(super) fn random_track(rng: &mut u64, files: &SongFiles) -> Option<Picked> {
    for _ in 0..8 {
        // xorshift64; never 0 once seeded non-zero.
        *rng ^= *rng << 13;
        *rng ^= *rng >> 7;
        *rng ^= *rng << 17;
        let index = (*rng % files.len().max(1) as u64) as usize;
        let set = files.get(index)?;
        if let Some((difficulty, file)) = set.iter().enumerate().find(|(_, f)| f.audio.is_some()) {
            return Some(Picked {
                path: file.audio.clone()?,
                preview_ms: file.preview_ms,
                at: (index, difficulty),
            });
        }
    }
    None
}
