//! The shell's side of the menus' toolbar (ADR-0168): input and the popup's settings, the
//! pinned rows, the clock. The toolbar's state and drawing are `slam_ui::toolbar`.
//!
//! A popup edits a copy of the settings, as the settings panel does, and commits it when it
//! closes: live settings follow the popup's changes, and the file is saved once.

use slam_ui::settings_screen::route_value;
use slam_ui::toolbar::{
    MAX_PINS, NowPlayingFrame, NowPlayingText, OpenPlaylist, PinnedStyle, PlayerAction,
    PlayerSnapshot, PlaylistRow, QueueRow, Target, ToolbarEvent, ToolbarFrame, ToolbarLayout,
    ToolbarVisibility, TrackRef,
};

use slam_ui::widgets::{EditKey, Move};

use super::*;
use crate::menu_sounds::MenuSound;

mod customize;
pub(super) use customize::Drag;
use customize::row_index;

/// What the toolbar's music player asked of the menu music since the shell last took it
/// (ADR-0178). A seek keeps the latest position of a drag.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MusicCommands {
    pub previous: bool,
    pub play_pause: bool,
    pub next: bool,
    /// Share of the track to seek to, 0 ..= 1.
    pub seek: Option<f32>,
    /// The HUD editor holds its picture, and the music with it, or lets go.
    pub hold: Option<bool>,
    /// Where the editor lets the music go on, ms of the track.
    pub seek_ms: Option<f64>,
    /// Fades the music out and in again at this place, ms of the track.
    pub turn_ms: Option<f64>,
}

/// The keys of a text box that a playlist's name takes.
fn name_key(scancode: u16, mods: Mods) -> Option<EditKey> {
    let (ctrl, extend) = (mods.contains(Mods::CTRL), mods.contains(Mods::SHIFT));
    let by = match scancode {
        KEY_LEFT if ctrl => Move::WordLeft,
        KEY_RIGHT if ctrl => Move::WordRight,
        KEY_LEFT => Move::Left,
        KEY_RIGHT => Move::Right,
        KEY_HOME => Move::Home,
        KEY_END => Move::End,
        KEY_DELETE => return Some(EditKey::Delete { word: ctrl }),
        KEY_A if ctrl => return Some(EditKey::SelectAll),
        _ => return None,
    };
    Some(EditKey::Move { by, extend })
}

impl ShellState {
    /// Where the toolbar's parts are in the window.
    pub(super) fn toolbar_layout(&self) -> ToolbarLayout {
        self.toolbar_target_layout()
            .with_item_shift(self.toolbar_shift)
    }

    /// The layout with the items at their places, not where they are on their way
    /// (ADR-0235).
    pub(super) fn toolbar_target_layout(&self) -> ToolbarLayout {
        self.toolbar_base_layout()
            .with_positions(self.toolbar_positions())
    }

    /// The layout with the saved positions, without the parting of a drag.
    pub(super) fn toolbar_base_layout(&self) -> ToolbarLayout {
        ToolbarLayout::with_pin_widths(
            self.size[0],
            self.size[1],
            &self.theme,
            self.toolbar.pins().len(),
            self.toolbar.slider_pins(),
            self.toolbar.menu_label_width(),
            self.pin_chip_widths(),
            &self.toolbar_order(),
        )
        .with_menu_first(self.toolbar.pin_menu_first())
        .with_player_look(self.now_text.look)
        .with_player_text(self.now_text.widths)
        .with_player_subtitle(self.now_text.subtitle)
        .with_positions(self.toolbar_saved_positions())
    }

    pub(super) fn measure_pin_menu(&mut self) {
        if let (Some(fonts), Some(localizer)) = (&self.fonts, &self.localizer) {
            let width = slam_ui::toolbar::pin_menu_label_width(
                Arc::clone(fonts),
                &self.theme,
                &localizer.format("toolbar-pinned", None),
            );
            self.toolbar.set_menu_label_width(width);
            if self.theme.pinned_style != PinnedStyle::Chips {
                return;
            }
            let mut labels = self.rows.labels(localizer);
            for (row, options) in self.rows.outside_options(localizer) {
                labels.rows[row].options = options;
            }
            self.toolbar_chip_text = slam_ui::toolbar::ChipTextWidths::new(
                Arc::clone(fonts),
                &self.theme,
                &labels,
                [
                    localizer.format("toolbar-value-off", None),
                    localizer.format("toolbar-value-on", None),
                ]
                .each_ref()
                .map(|label| label.as_ref()),
            );
        }
    }

    fn pin_chip_widths(&self) -> [f32; MAX_PINS] {
        if self.theme.pinned_style != PinnedStyle::Chips {
            return [-1.0; MAX_PINS];
        }
        let widgets = self.pin_widgets();
        std::array::from_fn(|pin| {
            widgets[pin].map_or(0.0, |widget| {
                self.toolbar_chip_text
                    .width(usize::from(self.toolbar.pins()[pin]), widget)
            })
        })
    }

    fn pin_widgets(&self) -> [Option<RowWidget>; MAX_PINS] {
        std::array::from_fn(|pin| {
            let row = *self.toolbar.pins().get(pin)?;
            self.rows
                .pin_widget(Row::ALL[usize::from(row)], self.live_settings())
        })
    }

    /// Whether the toolbar stays over the results: by the setting and the look shown
    /// (ADR-0249).
    fn results_toolbar(&self) -> bool {
        self.live_settings()
            .general
            .results_toolbar
            .shown(self.ranking_art.is_some())
    }

    /// Whether this screen can show the toolbar: on the song select and the main menu, not in
    /// the play, and on the results as [`Self::results_toolbar`] says (ADR-0178, ADR-0249). Over the intro it comes in when the
    /// black starts to fade, with the menu, so it is there as the menu is.
    pub(super) fn toolbar_available(&self, now_ns: u64) -> bool {
        let screen = match self.stack.top() {
            AppScreen::Play(_) | AppScreen::Loader(_) | AppScreen::HudEditor(_) => false,
            AppScreen::Results(_) => self.results_toolbar(),
            _ => true,
        };
        let revealed = match &self.intro {
            Some(intro) => intro.reveal_at().is_some_and(|at| now_ns >= at),
            None => true,
        };
        screen
            && revealed
            && self.live_settings().general.toolbar_visibility != ToolbarVisibility::Off
    }

    pub(super) fn toolbar_wanted(&self, now_ns: u64) -> bool {
        self.toolbar_available(now_ns)
            && (self.live_settings().general.toolbar_visibility != ToolbarVisibility::AutoHide
                || now_ns < self.toolbar_auto_until)
    }

    pub(super) fn toolbar_input_layout(&self) -> ToolbarLayout {
        let layout = self.toolbar_layout();
        if self.live_settings().general.toolbar_visibility == ToolbarVisibility::AutoHide {
            layout.shifted_y(-self.toolbar_slide.hidden_share() * layout.height())
        } else {
            layout
        }
    }

    fn update_toolbar_auto_hide(&mut self, now_ns: u64) {
        const HIDE_DELAY_NS: u64 = 360_000_000;
        if self.live_settings().general.toolbar_visibility != ToolbarVisibility::AutoHide
            || !self.toolbar_available(now_ns)
        {
            self.toolbar_auto_until = 0;
            return;
        }
        let layout = self.toolbar_input_layout();
        let engaged = self.toolbar.holds_auto_hide(&layout)
            || (self.toolbar_drag.is_some() && !self.settings_open())
            || self.notifications.panel.is_open();
        let pointer = match &self.pointer {
            Some(pointer) => pointer
                .position()
                .map(|pos| pos.map(|v| v * self.pixels_per_point)),
            None => self.toolbar_pointer_seen.then_some(self.cursor),
        };
        let over = !self.settings_open()
            && pointer.is_some_and(|[x, y]| {
                let at_edge = (0.0..self.size[0]).contains(&x)
                    && (0.0..=(3.0 * self.pixels_per_point).max(2.0)).contains(&y);
                at_edge || self.toolbar_slide.value() > 0.0 && layout.bar.contains(x, y)
            });
        if engaged || over {
            self.toolbar_auto_until = now_ns.saturating_add(HIDE_DELAY_NS);
        }
    }

    /// How far in the toolbar is while a screen transition runs: the opacity of the layers
    /// that show it (not a play or the results), so it fades and slides with them. `None`
    /// at rest, without a transition, and over the intro.
    pub(super) fn toolbar_transition(&self, now_ns: u64) -> Option<f32> {
        if !self.stack.in_transition(now_ns) || self.intro.is_some() {
            return None;
        }
        let shown: f32 = self
            .stack
            .layers(now_ns)
            .iter()
            .flatten()
            .filter(|(screen, _)| match screen {
                AppScreen::Play(_) | AppScreen::Loader(_) | AppScreen::HudEditor(_) => false,
                AppScreen::Results(_) => self.results_toolbar(),
                _ => true,
            })
            // A storyboarded screen stays opaque while its parts move: the bar goes with
            // its stage instead (ADR-0236), out as it leaves, in as it comes.
            .map(|(_, pose)| pose.opacity * pose.stage.fade())
            .sum();
        Some(shown.clamp(0.0, 1.0))
    }

    /// What the music player asked for since the last call.
    pub fn take_music_commands(&mut self) -> MusicCommands {
        std::mem::take(&mut self.music_commands)
    }

    /// What the player asked of the queue and the playlists since the last call. Does not
    /// allocate when there is nothing.
    pub fn take_player_commands(&mut self) -> Vec<PlayerCommand> {
        std::mem::take(&mut self.player_commands)
    }

    /// A command of the player for the queue or the playlists (ADR-0232). `PlayPlaylist`
    /// takes the playlist `name` as the music source first, saved with the settings.
    pub fn player_command(&mut self, command: PlayerCommand) {
        self.ui_sounds.push(MenuSound::Click);
        self.player_commands.push(command);
    }

    /// Plays the playlist `name` now: it becomes the menu music's source and replaces the
    /// queue.
    pub fn play_playlist(&mut self, name: &str) {
        self.set_menu_music_source(Some(name.to_owned()));
        self.player_command(PlayerCommand::PlayPlaylist);
    }

    /// Sets the playlist the menu music plays from (`None`: the library) and saves it.
    pub fn set_menu_music_source(&mut self, source: Option<String>) {
        self.edit_player_settings(|g| g.menu_music_source = source.clone());
    }

    /// Changes `general` in the settings in force and in the settings screen's edit of
    /// them, and saves. Allocates: an action of the player.
    fn edit_player_settings(&mut self, change: impl Fn(&mut crate::settings::model::General)) {
        change(&mut self.settings.general);
        if let Some(editing) = &mut self.editing {
            change(&mut editing.general);
        }
        self.save_settings();
    }

    /// What the menu music is doing, for the player: whether there is a track, whether it
    /// is paused, where it is and how long it is (milliseconds).
    pub fn set_now_playing(
        &mut self,
        available: bool,
        paused: bool,
        position_ms: Option<f64>,
        length_ms: Option<f64>,
    ) {
        self.now_playing = NowPlayingFrame {
            available,
            paused,
            position_ms: position_ms.unwrap_or(0.0) as f32,
            length_ms: length_ms.unwrap_or(0.0) as f32,
            beat: self.now_playing.beat,
            stars: self.now_playing.stars,
        };
    }

    /// The beat of what the menu music plays, 0 to 1, for the player's glow, and its
    /// difficulty's star rating, for the outline; `None` when unknown.
    pub fn set_now_playing_beat(&mut self, beat: Option<f32>, stars: Option<f32>) {
        self.now_playing.beat = beat;
        self.now_playing.stars = stars;
    }

    /// Follows the track the menu music plays: the player shows its set's title and artist.
    /// Allocates only when the set changes.
    fn refresh_now_text(&mut self) {
        let set = self
            .menu_track
            .and_then(|(set, _)| self.song_select.list().sets.get(set));
        let key = set.map(|set| set.key);
        if key == self.now_key && !self.now_stale {
            return;
        }
        self.now_key = key;
        self.now_stale = false;
        let Some(set) = set else {
            // In place: nothing new to hold, and a text already empty (the first tick)
            // allocates nothing.
            let text = &mut self.now_text;
            text.key = 0;
            text.subtitle = 0.0;
            self.now_widths = [0.0, self.nothing_width];
            if !text.title.is_empty() {
                text.title = Arc::from("");
            }
            if !text.artist.is_empty() {
                text.artist = Arc::from("");
            }
            return;
        };
        let model = Arc::clone(&self.now_text.model);
        self.now_text = NowPlayingText {
            key: set.key,
            title: set.title.as_str().into(),
            artist: set.artist.as_str().into(),
            // Measured here, when the track changes, so that the layout needs no
            // shaping.
            // The widths shown ease to them (`now_widths`, see `tick`).
            widths: self.now_text.widths,
            subtitle: 0.0,
            look: self.now_text.look,
            model,
        };
        self.measure_now_widths();
    }

    /// Measures the "nothing is playing" line, which the bar shows without a track: when the
    /// language or the theme's fonts change.
    pub(super) fn measure_nothing_playing(&mut self) {
        let (Some(fonts), Some(localizer)) = (&self.fonts, &self.localizer) else {
            return;
        };
        [_, self.nothing_width] = slam_ui::toolbar::player_text_widths(
            Arc::clone(fonts),
            &self.theme,
            "",
            &localizer.format("player-nothing-playing", None),
        );
        if self.now_text.key == 0 {
            self.now_widths = [0.0, self.nothing_width];
        }
    }

    /// Measures the playing track's texts at the design size: the title and the artist for
    /// the bar, and the subtitle (artist, dot and source) for the popup, which alone shows it.
    fn measure_now_widths(&mut self) {
        if self.now_text.key == 0 {
            return;
        }
        let source = match self.now_text.model.source.as_deref() {
            Some(source) => source.to_owned(),
            None => self
                .localizer
                .as_ref()
                .map(|l| l.format("player-source-menu-music", None).into_owned())
                .unwrap_or_default(),
        };
        let subtitle = format!("{} \u{b7} {source}", self.now_text.artist);
        let Some(fonts) = &self.fonts else {
            return;
        };
        let measure = |title: &str, artist: &str| {
            slam_ui::toolbar::player_text_widths(Arc::clone(fonts), &self.theme, title, artist)
        };
        self.now_widths = measure(&self.now_text.title, &self.now_text.artist);
        [_, self.now_text.subtitle] = measure("", &subtitle);
    }

    /// The player's model (queue, playlists, shuffle, repeat, source) for the toolbar,
    /// built by the host when the picker's `revision` changed. Allocates: only then.
    pub fn set_player_model(&mut self, next: &NextTrack) {
        if let Some((revision, view, model)) = self.build_player_model(next) {
            self.player_revision = revision;
            self.player_view = view;
            self.now_text.model = model;
            self.measure_now_widths();
        }
    }

    /// What the model follows besides the picker's revision (ADR-0234).
    fn current_player_view(&self) -> PlayerView {
        PlayerView {
            opened: self.toolbar.opened_playlist(),
            // Only while the menu for it is open: the selection moves all the time.
            selected: (self.toolbar.menu_track() == Some(TrackRef::Selected))
                .then(|| self.song_select.selected())
                .flatten(),
            playing: self.menu_track,
            language: self.localizer.as_ref().map_or(0, |l| l.generation()),
        }
    }

    /// The model for `next` if it is not the one shown: the picker changed, another
    /// playlist's card opened, or the selected or the playing map changed.
    fn build_player_model(
        &self,
        next: &NextTrack,
    ) -> Option<(u64, PlayerView, Arc<PlayerSnapshot>)> {
        let revision = next.revision();
        let view = self.current_player_view();
        if revision == self.player_revision && view == self.player_view {
            return None;
        }
        let list = self.song_select.list();
        let text = |set: usize, pick: fn(&slam_ui::song_select::SetRow) -> &str| -> Arc<str> {
            list.sets
                .get(set)
                .map_or_else(|| Arc::from(""), |row| pick(row).into())
        };
        // The texts' widths decide how many lines a row takes (ADR-0233): measured here,
        // with the model, so that a hit and a frame size the rows alike.
        let measure = |title: &str, artist: &str| {
            self.fonts.as_ref().map_or([0.0; 2], |fonts| {
                slam_ui::toolbar::row_text_widths(Arc::clone(fonts), &self.theme, title, artist)
            })
        };
        // Every playlist's maps as the library has them: for the collages, the card and the
        // check marks of the add menu.
        let lists = next.track_lists(self.files());
        // Which of the first 64 playlists have the map.
        let member_of = |at: Option<(usize, usize)>| -> u64 {
            let Some(at) = at else {
                return 0;
            };
            lists
                .iter()
                .take(64)
                .enumerate()
                .filter(|(_, maps)| maps.iter().flatten().any(|m| *m == at))
                .fold(0, |mask, (k, _)| mask | 1 << k)
        };
        let row_of = |at: (usize, usize), set: usize| QueueRow {
            title: text(set, |row| &row.title),
            artist: text(set, |row| &row.artist),
            widths: list
                .sets
                .get(set)
                .map_or([0.0; 2], |row| measure(&row.title, &row.artist)),
            // The library does not know track lengths.
            length_ms: 0,
            set: set as u32,
            in_playlists: member_of(Some(at)),
        };
        let queue = next
            .queue
            .iter()
            .map(|entry| row_of(entry.at, entry.at.0))
            .collect();
        let collages = NextTrack::collages_of(&lists);
        let playlists = next
            .playlists
            .list()
            .iter()
            .zip(collages)
            .map(|(playlist, (sets, sets_known))| PlaylistRow {
                name: playlist.name.as_str().into(),
                name_width: measure(&playlist.name, "")[0],
                count: playlist.maps.len() as u32,
                // The library does not know track lengths.
                minutes: 0,
                detail: self.playlist_detail(playlist.maps.len(), 0),
                sets,
                sets_known,
            })
            .collect();
        // The tracks of the playlist whose card is open: those the library does not have
        // are shown by their file's name.
        let open = view.opened.and_then(|index| {
            let playlist = next.playlists.get(usize::from(index))?;
            let tracks = playlist
                .maps
                .iter()
                .zip(lists.get(usize::from(index))?)
                .map(|(map, at)| match at {
                    Some(at) => row_of(*at, at.0),
                    None => {
                        let name = map.path.rsplit('/').next().unwrap_or(&map.path);
                        QueueRow {
                            title: name.into(),
                            widths: measure(name, ""),
                            set: u32::MAX,
                            ..QueueRow::default()
                        }
                    }
                })
                .collect();
            Some(OpenPlaylist { index, tracks })
        });
        Some((
            revision,
            view,
            Arc::new(PlayerSnapshot {
                generation: self.now_text.model.generation.wrapping_add(1),
                shuffle: next.shuffle(),
                repeat: next.repeat(),
                source: next.source().map(Arc::from),
                queue,
                playlists,
                open,
                playing_in: member_of(view.playing),
                selected_in: member_of(view.selected),
                playing: view.playing.is_some(),
            }),
        ))
    }

    /// The queue's and the playlists's side of the update tick, which needs no audio output
    /// (ADR-0232): follows the settings and the library, carries out the player's commands,
    /// and rebuilds the toolbar's model when something changed. Whether a playlist was
    /// asked to play now. Allocates only on commands and changes.
    pub fn update_player(&mut self, now_ns: u64) -> bool {
        let live = self.editing.as_ref().unwrap_or(&self.settings);
        let general = &live.general;
        self.next_track.sync(
            &self.files,
            general.player_shuffle,
            general.player_repeat,
            general.menu_music_source.as_deref(),
            &mut self.rng,
        );
        let mut play = false;
        if !self.player_commands.is_empty() {
            for command in self.take_player_commands() {
                let source = self.live_settings().general.menu_music_source.clone();
                play |=
                    self.next_track
                        .apply(command, &self.files, &mut self.rng, source.as_deref());
            }
        }
        if let Some(source) = self.next_track.take_source_change() {
            self.set_menu_music_source(source);
        }
        if let Some((revision, view, model)) = self.build_player_model(&self.next_track) {
            self.player_revision = revision;
            self.player_view = view;
            self.now_text.model = model;
        }
        self.player_tick(now_ns);
        play
    }

    /// The song select is the top screen: it owns the music (the selection's preview).
    pub fn on_song_select(&self) -> bool {
        matches!(self.stack.top(), AppScreen::SongSelect)
    }

    /// "Add from library": on the song select the selected difficulty joins the queue,
    /// elsewhere the song select opens.
    fn add_from_library(&mut self, now_ns: u64) {
        match self.stack.top() {
            AppScreen::SongSelect => {
                if let Some((set, difficulty)) = self.song_select.selected() {
                    self.player_command(PlayerCommand::QueueAdd { set, difficulty });
                }
            }
            AppScreen::Play(_) | AppScreen::Loader(_) | AppScreen::HudEditor(_) => {}
            _ => {
                self.toolbar.close_player();
                self.go_home(now_ns);
                if matches!(self.stack.top(), AppScreen::Menu(_)) {
                    self.stack
                        .navigate(Nav::Push(AppScreen::SongSelect), now_ns);
                    self.ui_sounds.push(MenuSound::Click);
                }
            }
        }
    }

    /// "12 songs · 24 min" in the language in force; the minutes are left out at 0.
    fn playlist_detail(&self, songs: usize, minutes: u32) -> Arc<str> {
        let Some(localizer) = &self.localizer else {
            return Arc::from(songs.to_string());
        };
        let mut args = slam_ui::i18n::FluentArgs::new();
        args.set("count", songs as i64);
        let mut text = localizer
            .format("player-playlist-songs", Some(&args))
            .into_owned();
        if minutes > 0 {
            let mut args = slam_ui::i18n::FluentArgs::new();
            args.set("minutes", i64::from(minutes));
            text.push_str(" \u{b7} ");
            text.push_str(&localizer.format("player-playlist-minutes", Some(&args)));
        }
        text.into()
    }

    /// A default name for a new playlist: "Playlist 3" in the language in force (the
    /// playlists make it unique).
    fn default_playlist_name(&self) -> String {
        let number = self.now_text.model.playlists.len() + 1;
        match &self.localizer {
            Some(localizer) => {
                let mut args = slam_ui::i18n::FluentArgs::new();
                args.set("n", number as i64);
                localizer
                    .format("player-playlist-default-name", Some(&args))
                    .into_owned()
            }
            None => format!("Playlist {number}"),
        }
    }

    /// Follows the screen and the model every tick: what the toolbar's panel scrolls over,
    /// the song select's selection it can add, and its holds and drags in time. Does not
    /// allocate.
    pub fn player_tick(&mut self, now_ns: u64) {
        let on_song_select = matches!(self.stack.top(), AppScreen::SongSelect);
        self.toolbar
            .sync_player(&self.now_text.model, on_song_select);
        if self.toolbar.panel_open() {
            let layout = self.toolbar_input_layout();
            if let Some(event) = self.toolbar.tick(now_ns, &layout) {
                self.toolbar_event(event, now_ns);
            }
        } else {
            self.toolbar.set_clock(now_ns);
        }
    }

    /// A press in the player's popup. On the song select Previous and Next move the
    /// selection to the neighbouring set (the music follows it); elsewhere they go to the
    /// menu music with the rest.
    fn player_action(&mut self, action: PlayerAction, now_ns: u64) {
        let on_song_select = matches!(self.stack.top(), AppScreen::SongSelect);
        match action {
            PlayerAction::Previous | PlayerAction::Next if on_song_select => {
                let input = if action == PlayerAction::Next {
                    SongSelectInput::Right
                } else {
                    SongSelectInput::Left
                };
                let _ = self.song_select.input(input, &self.song_layout);
                self.ui_sounds.push(MenuSound::Click);
            }
            PlayerAction::Previous => {
                self.music_commands.previous = true;
                self.ui_sounds.push(MenuSound::Click);
            }
            PlayerAction::Next => {
                self.music_commands.next = true;
                self.ui_sounds.push(MenuSound::Click);
            }
            PlayerAction::PlayPause => {
                self.music_commands.play_pause = !self.music_commands.play_pause;
                self.ui_sounds.push(MenuSound::Click);
            }
            PlayerAction::Seek(share) => {
                self.ui_sounds.push_at(MenuSound::SliderStep, share);
                self.music_commands.seek = Some(share);
            }
            PlayerAction::ToggleShuffle => {
                let shuffle = !self.live_settings().general.player_shuffle;
                self.edit_player_settings(|g| g.player_shuffle = shuffle);
                self.ui_sounds.push(MenuSound::Click);
            }
            PlayerAction::CycleRepeat => {
                let repeat = self.live_settings().general.player_repeat.cycled();
                self.edit_player_settings(|g| g.player_repeat = repeat);
                self.ui_sounds.push(MenuSound::Click);
            }
            // The queue button: the toolbar keeps its state. The pill's button opens the
            // popup the panel is in.
            PlayerAction::ToggleQueue => {
                if self.toolbar.queue_open() && !self.toolbar.player_open() {
                    self.close_popup();
                    self.toolbar.show_player(now_ns);
                }
                self.ui_sounds.push(MenuSound::Click);
            }
            PlayerAction::PanelClick => self.ui_sounds.push(MenuSound::Click),
            PlayerAction::AddFromLibrary => self.add_from_library(now_ns),
            PlayerAction::SaveAsPlaylist => {
                let name = self.default_playlist_name();
                self.player_command(PlayerCommand::PlaylistFromQueue { name });
            }
            PlayerAction::PlayPlaylist(i) => {
                if let Some(row) = self.now_text.model.playlists.get(usize::from(i)) {
                    let name = row.name.to_string();
                    self.play_playlist(&name);
                }
            }
            PlayerAction::PlaylistCreate => {
                let name = self.default_playlist_name();
                self.player_command(PlayerCommand::PlaylistCreate { name });
            }
            PlayerAction::PlaylistRename(_) => {
                if let Some((index, name)) = self.toolbar.take_rename() {
                    self.player_command(PlayerCommand::PlaylistRename { index, name });
                }
            }
            PlayerAction::PlaylistDelete(i) => {
                self.ui_sounds.push(MenuSound::HoldDone);
                self.player_command(PlayerCommand::PlaylistDelete(usize::from(i)));
            }
            PlayerAction::PlaylistAddSelected(i) => {
                if let Some((set, difficulty)) = self.song_select.selected() {
                    self.player_command(PlayerCommand::PlaylistAddMap {
                        index: usize::from(i),
                        set,
                        difficulty,
                    });
                }
            }
            PlayerAction::SetSource(choice) => {
                let name = choice
                    .and_then(|i| self.now_text.model.playlists.get(usize::from(i)))
                    .map(|row| row.name.to_string());
                self.set_menu_music_source(name);
                self.ui_sounds.push(MenuSound::Click);
            }
            PlayerAction::QueueRemove(i) => {
                self.player_command(PlayerCommand::QueueRemove(usize::from(i)));
            }
            PlayerAction::QueueMove { from, to } => self.player_command(PlayerCommand::QueueMove {
                from: usize::from(from),
                to: usize::from(to),
            }),
            PlayerAction::QueueShuffle => self.player_command(PlayerCommand::QueueShuffle),
            PlayerAction::QueueClear => self.player_command(PlayerCommand::QueueClear),
            PlayerAction::PlaylistAddTrack { playlist, track } => {
                if let Some((set, difficulty)) = self.track_at(track) {
                    self.player_command(PlayerCommand::PlaylistAddMap {
                        index: usize::from(playlist),
                        set,
                        difficulty,
                    });
                }
            }
            PlayerAction::PlaylistCreateWith(track) => {
                let name = self.default_playlist_name();
                match self.track_at(track) {
                    Some((set, difficulty)) => {
                        self.player_command(PlayerCommand::PlaylistCreateWith {
                            name,
                            set,
                            difficulty,
                        })
                    }
                    None => self.player_command(PlayerCommand::PlaylistCreate { name }),
                }
            }
            PlayerAction::PlaylistRemoveTrack { playlist, index } => {
                self.player_command(PlayerCommand::PlaylistRemoveMap {
                    index: usize::from(playlist),
                    map: usize::from(index),
                });
            }
            PlayerAction::PlaylistMoveTrack { playlist, from, to } => {
                self.player_command(PlayerCommand::PlaylistMove {
                    index: usize::from(playlist),
                    from: usize::from(from),
                    to: usize::from(to),
                });
            }
        }
    }

    /// The library's `(set, difficulty)` a "+" of the player means.
    fn track_at(&self, track: TrackRef) -> Option<(usize, usize)> {
        match track {
            TrackRef::Queue(i) => self.next_track.queue.get(usize::from(i)).map(|e| e.at),
            TrackRef::Playing => self.menu_track,
            TrackRef::Selected => self.song_select.selected(),
        }
    }

    /// The rows the settings in force pin, as indices on the settings screen, in the order
    /// pinned; names no row has are skipped. Does not allocate.
    fn pinned_rows(&self) -> ([u16; MAX_PINS], usize) {
        let mut rows = [0_u16; MAX_PINS];
        let mut count = 0;
        for name in &self.live_settings().general.pinned_settings {
            let at = Row::ALL.iter().position(|row| row.name() == name);
            if let Some(at) = at
                && count < MAX_PINS
            {
                rows[count] = at as u16;
                count += 1;
            }
        }
        (rows, count)
    }

    /// Gives the toolbar the pins of the settings in force. A popup of a pin that changed
    /// closes.
    pub(super) fn refresh_pins(&mut self) {
        let (rows, count) = self.pinned_rows();
        if self.toolbar.set_pins(&rows[..count]) {
            self.close_popup();
        }
        self.toolbar.set_slider_pins(
            self.pin_widgets()
                .map(|widget| matches!(widget, Some(RowWidget::Slider(_)))),
        );
    }

    /// The toolbar's part of the input, before the screens'. Returns whether it took the
    /// event: a press on the bar or its popup, Escape with a popup open, the wheel over its
    /// dropdown list.
    pub(super) fn toolbar_input(&mut self, kind: InputKind, now_ns: u64) -> bool {
        if let InputKind::MouseMove { x, y } = kind {
            self.cursor = [x * self.pixels_per_point, y * self.pixels_per_point];
            self.toolbar_pointer_seen = true;
        }
        self.update_toolbar_auto_hide(now_ns);
        if !self.toolbar_wanted(now_ns)
            || self.intro.is_some()
            || self.settings_open()
            || (self.live_settings().general.toolbar_visibility == ToolbarVisibility::AutoHide
                && self.toolbar_slide.value() <= 0.0)
        {
            return false;
        }
        self.sync_open_pins(now_ns);
        let layout = self.toolbar_input_layout();
        let event = match kind {
            InputKind::MouseMove { .. } => {
                let [x, y] = self.cursor;
                // A slider's drag goes on; the screens under the bar see the move too.
                if let Some(event) = self.toolbar.pointer(x, y, &layout) {
                    self.toolbar_event(event, now_ns);
                }
                return false;
            }
            InputKind::MouseButton {
                button: MouseButton::Left,
                down: true,
            } => {
                let [x, y] = self.cursor;
                self.toolbar.press(x, y, &layout)
            }
            InputKind::MouseButton {
                button: MouseButton::Left,
                down: false,
            } => {
                if let Some(event) = self.toolbar.release(&layout) {
                    self.toolbar_event(event, now_ns);
                }
                return false;
            }
            InputKind::Key {
                scancode: KEY_ESCAPE,
                down: true,
            } => self.toolbar.back(&layout),
            InputKind::MouseWheel { y, .. } => {
                let [px, py] = self.cursor;
                if y != 0.0
                    && !self.toolbar.popup_open()
                    && self.theme.pinned_style == PinnedStyle::Chips
                    && let Some(Target::Pin(pin)) = layout.target_at(px, py)
                {
                    self.toolbar_event(
                        ToolbarEvent::StepPin {
                            pin,
                            increase: y > 0.0,
                        },
                        now_ns,
                    );
                    return true;
                }
                return self.toolbar.scroll(-y, px, py, &layout);
            }
            // A slider of the popup typed into (ADR-0173): Enter starts and commits, text and
            // Backspace edit.
            InputKind::Key {
                scancode: KEY_ENTER | KEY_KEYPAD_ENTER,
                down: true,
            } => self.toolbar.key(SettingsInput::Activate, &layout),
            InputKind::Key {
                scancode: KEY_BACKSPACE,
                down: true,
            }
            | InputKind::KeyRepeat {
                scancode: KEY_BACKSPACE,
            } => {
                let erase = if self.mods().contains(Mods::CTRL) {
                    SettingsInput::EraseWord
                } else {
                    SettingsInput::Erase
                };
                self.toolbar.key(erase, &layout)
            }
            // A playlist's name: the caret, the selection and Delete.
            InputKind::Key {
                scancode,
                down: true,
            }
            | InputKind::KeyRepeat { scancode }
                if self.toolbar.is_renaming()
                    && let Some(key) = name_key(scancode, self.mods()) =>
            {
                self.toolbar.key(SettingsInput::Edit(key), &layout)
            }
            // Arrows step a popup's slider, held ones repeat.
            InputKind::Key {
                scancode: code @ (KEY_LEFT | KEY_RIGHT | KEY_UP | KEY_DOWN),
                down: true,
            }
            | InputKind::KeyRepeat {
                scancode: code @ (KEY_LEFT | KEY_RIGHT | KEY_UP | KEY_DOWN),
            } if self.mods().is_empty() => {
                let step = match code {
                    KEY_LEFT => SettingsInput::Left,
                    KEY_RIGHT => SettingsInput::Right,
                    KEY_UP => SettingsInput::Up,
                    _ => SettingsInput::Down,
                };
                self.toolbar.key(step, &layout)
            }
            // A playlist's name typed: the screens under do not see the keys.
            InputKind::Key { down: true, .. } | InputKind::KeyRepeat { .. }
                if self.toolbar.is_renaming() =>
            {
                Some(ToolbarEvent::Absorbed)
            }
            InputKind::Text(text) if self.toolbar.is_editing() => {
                for c in text.as_str().chars() {
                    self.toolbar.key(SettingsInput::Type(c), &layout);
                }
                Some(ToolbarEvent::Absorbed)
            }
            _ => None,
        };
        match event {
            Some(event) => {
                self.toolbar_event(event, now_ns);
                true
            }
            None => false,
        }
    }

    fn toolbar_event(&mut self, event: ToolbarEvent, now_ns: u64) {
        match event {
            ToolbarEvent::Absorbed => {}
            ToolbarEvent::OpenSettings => {
                self.close_popup();
                if self.settings_allowed() {
                    self.open_settings(now_ns);
                }
            }
            ToolbarEvent::Home => {
                self.close_popup();
                self.go_home(now_ns);
            }
            ToolbarEvent::OpenNotifications => {
                self.close_popup();
                self.toggle_notifications(now_ns);
            }
            ToolbarEvent::OpenPinMenu => {
                self.close_popup();
                let widgets = self.pin_widgets();
                self.editing = Some(self.settings.clone());
                self.popup_editing = true;
                self.toolbar.show_pin_menu(widgets, now_ns);
            }
            ToolbarEvent::EditPins => self.open_pin_setting(row_index(Row::ToolbarEditor), now_ns),
            ToolbarEvent::OpenPinSetting { row } => self.open_pin_setting(row, now_ns),
            ToolbarEvent::OpenPopup { pin } => self.open_popup(pin, now_ns),
            ToolbarEvent::OpenInline { pin, x, y } => {
                self.open_popup(pin, now_ns);
                let layout = self.toolbar_input_layout();
                if self.toolbar.popup_open()
                    && let Some(ToolbarEvent::Changed { row, value }) =
                        self.toolbar.press(x, y, &layout)
                {
                    self.toolbar_event(ToolbarEvent::Changed { row, value }, now_ns);
                }
            }
            ToolbarEvent::StepPin { pin, increase } => {
                self.ui_sounds.push(MenuSound::SliderStep);
                self.step_pin(pin, increase, now_ns);
            }
            ToolbarEvent::ClosePopup => self.close_popup(),
            ToolbarEvent::OpenPlayer => {
                self.close_popup();
                self.toolbar.show_player(now_ns);
            }
            ToolbarEvent::ClosePlayer => {}
            ToolbarEvent::Player(action) => self.player_action(action, now_ns),
            ToolbarEvent::Changed { row, value } => {
                self.ui_sounds.push(super::sound_watch::of_value(value));
                if let Some(editing) = &mut self.editing {
                    self.rows.apply(editing, row, value);
                }
                if Row::ALL.get(row) == Some(&Row::Skin) {
                    let skin = self.live_settings().skin.name.clone();
                    self.list_presets_for(skin);
                    self.offer_lazer_layout();
                }
            }
        }
    }

    /// Opens the settings at the row `row`, if they may open over the screen shown.
    pub(super) fn open_pin_setting(&mut self, row: usize, now_ns: u64) {
        self.close_popup();
        if !self.settings_allowed() {
            return;
        }
        self.open_settings(now_ns);
        if let Some(panel) = &mut self.panel {
            let page = match Row::ALL.get(row) {
                Some(Row::KeyBindings) => Some(slam_ui::settings_screen::PAGE_SECTION),
                Some(Row::ConfigureTablet) => Some(slam_ui::settings_screen::TABLET_SECTION),
                Some(Row::Design) => Some(slam_ui::settings_screen::DESIGN_SECTION),
                Some(Row::Sounds) => Some(slam_ui::settings_screen::SOUNDS_SECTION),
                _ => None,
            };
            if let Some(page) = page {
                if panel.screen.page_section() != Some(page) {
                    panel.screen.close_page();
                    panel.screen.open_page_at(page);
                }
            } else {
                panel.screen.reveal_row(row, &self.settings_layout);
            }
        }
    }

    fn sync_open_pins(&mut self, now_ns: u64) {
        if self.toolbar.popup_open() {
            self.toolbar
                .update_pin_widgets(self.pin_widgets(), now_ns, &self.theme);
        }
    }

    fn step_pin(&mut self, pin: usize, increase: bool, now_ns: u64) {
        let Some(&row) = self.toolbar.pins().get(pin) else {
            return;
        };
        let Some(mut widget) = self
            .rows
            .pin_widget(Row::ALL[usize::from(row)], &self.settings)
        else {
            return;
        };
        let input = match widget {
            RowWidget::Nav => return,
            RowWidget::Toggle(toggle) if toggle.value() != increase => SettingsInput::Activate,
            RowWidget::Toggle(_) => return,
            RowWidget::Slider(_) if increase => SettingsInput::FineRight,
            RowWidget::Slider(_) => SettingsInput::FineLeft,
            _ if increase => SettingsInput::Right,
            _ => SettingsInput::Left,
        };
        let layout = self.toolbar_layout().row(pin, 0.0);
        let Some(value) = route_value(&mut widget, input, &layout, 0) else {
            return;
        };
        self.editing = Some(self.settings.clone());
        self.popup_editing = true;
        self.toolbar_event(
            ToolbarEvent::Changed {
                row: usize::from(row),
                value,
            },
            now_ns,
        );
        self.close_popup();
    }

    /// Shows the popup of the pin at `pin` over the settings to edit. Allocates, as opening
    /// the settings panel does.
    fn open_popup(&mut self, pin: usize, now_ns: u64) {
        self.close_popup();
        let Some(row) = self
            .toolbar
            .pins()
            .get(pin)
            .and_then(|at| Row::ALL.get(usize::from(*at)))
        else {
            return;
        };
        let widget = self.rows.pin_widget(*row, &self.settings);
        let Some(widget) = widget else {
            return;
        };
        self.editing = Some(self.settings.clone());
        self.popup_editing = true;
        self.toolbar.show_popup(pin, widget, now_ns);
    }

    /// Closes the popup and commits what it changed.
    pub(super) fn close_popup(&mut self) {
        self.toolbar.close_popup();
        if !std::mem::take(&mut self.popup_editing) {
            return;
        }
        if commit_settings(
            &mut self.settings,
            &mut self.editing,
            &mut self.save_request,
        ) {
            self.settings_changed = true;
        }
    }

    /// Back to the main menu from any menu screen. Not while a play loads.
    fn go_home(&mut self, now_ns: u64) {
        if self.loading {
            return;
        }
        while self.stack.depth() > 1 && !matches!(self.stack.top(), AppScreen::Play(_)) {
            if matches!(self.stack.top(), AppScreen::Results(results) if !results.viewed()) {
                self.track_stop = true;
            }
            self.stack.navigate(Nav::Pop, now_ns);
        }
    }

    /// The right-click on a row of the open settings panel: pins it to the toolbar or takes
    /// it off, and tells which with the toast. Returns whether it took the event.
    pub(super) fn pin_input(&mut self, kind: InputKind, now_ns: u64) -> bool {
        let InputKind::MouseButton {
            button: MouseButton::Right,
            down: true,
        } = kind
        else {
            return false;
        };
        let Some(panel) = self.panel.as_ref().filter(|p| p.motion.is_open()) else {
            return false;
        };
        // A key row that listens takes the button as its binding.
        if panel.screen.is_listening() {
            return false;
        }
        let [x, y] = self.cursor;
        let width = self.settings_layout.width();
        let layout = self
            .settings_layout
            .shifted(panel.motion.shift(now_ns, width));
        if let Some(row) = panel.screen.row_under(&layout, x, y) {
            self.toggle_pin(row, now_ns);
        }
        true
    }

    /// Pins settings row `row` or, pinned, unpins it, in the edited settings.
    fn toggle_pin(&mut self, row: usize, now_ns: u64) {
        let Some(row) = Row::ALL.get(row).copied() else {
            return;
        };
        let pinnable = row.pinnable();
        let Some(editing) = &mut self.editing else {
            return;
        };
        let pins = &mut editing.general.pinned_settings;
        let variant = if let Some(at) = pins.iter().position(|name| name == row.name()) {
            pins.remove(at);
            editing
                .general
                .toolbar_order
                .retain(|name| name.strip_prefix("pin:") != Some(row.name()));
            if self
                .toolbar_pin_pulse
                .is_some_and(|(pin, _)| pin as usize == row_index(row))
            {
                self.toolbar_pin_pulse = None;
            }
            crate::import::TOAST_UNPINNED
        } else if !pinnable {
            return;
        } else if pins.len() >= MAX_PINS {
            crate::import::TOAST_PIN_FULL
        } else {
            pins.push(row.name().to_owned());
            self.toolbar_pin_pulse = Some((row_index(row) as u16, now_ns));
            self.toolbar_selected_pin = Some(row_index(row) as u16);
            crate::import::TOAST_PINNED
        };
        if variant != crate::import::TOAST_PIN_FULL {
            self.toolbar_pin_feedback = Some((row_index(row), now_ns));
        }
        self.refresh_pins();
        self.show_notice(variant, now_ns);
    }

    /// One tick of the toolbar: closes a popup the screen went from under, keeps the clock,
    /// and writes the frame. Does not allocate.
    pub(super) fn tick_toolbar(&mut self, now_ns: u64, snapshot: &mut ShellSnapshot) {
        self.update_toolbar_auto_hide(now_ns);
        let wanted = self.toolbar_wanted(now_ns);
        if self.toolbar.popup_open()
            && self.toolbar.pin_menu_open() != self.toolbar_layout().pin_menu.is_some()
        {
            self.close_popup();
        }
        if !wanted && !self.settings_open() {
            self.toolbar_drag = None;
            self.toolbar_parting = None;
        }
        if !wanted {
            if self.toolbar.popup_open() || self.popup_editing {
                self.close_popup();
            }
            self.toolbar.close_player();
        }
        // A player thrown off the bar has no popup either (ADR-0233).
        if self.live_settings().general.toolbar_player == slam_ui::toolbar::ToolbarPlayer::Off {
            self.toolbar.close_player();
        }
        // While screens change, the bar follows their transition (ADR-0126): it goes with
        // the leaving screen into a play and comes with the arriving one; elsewhere it
        // runs its own slide.
        let followed =
            if self.live_settings().general.toolbar_visibility == ToolbarVisibility::Always {
                self.toolbar_transition(now_ns)
            } else {
                None
            };
        let slide = match followed {
            Some(value) => self.toolbar_slide.follow(value, wanted),
            None => self.toolbar_slide.update(wanted, now_ns, &self.theme),
        };
        self.refresh_now_text();
        // The chip and the pill change width smoothly (ADR-0233).
        self.now_text.widths = self
            .now_width_ease
            .update(self.now_widths, now_ns, &self.theme);
        // The player's size and the pill's place too.
        let general = &self.live_settings().general;
        let look = [general.toolbar_player_scale as f32, 0.5];
        self.now_text.look = self.now_look_ease.update(look, now_ns, &self.theme);
        // The items ease to their places; the layout of the update side follows.
        let positions = self.toolbar_positions();
        let target = self.toolbar_target_layout();
        self.toolbar_shift = self
            .toolbar_ease
            .update(&positions, &target, now_ns, &self.theme);
        if !wanted || self.settings_open() {
            // A hiding bar and a covered bar no longer have anything under the pointer.
            let layout = self.toolbar_layout();
            self.toolbar.pointer(-1.0, -1.0, &layout);
        }
        if now_ns >= self.clock_at_ns {
            self.clock = crate::local_time::minute_now();
            self.clock_at_ns = now_ns.saturating_add(1_000_000_000);
        }
        self.sync_open_pins(now_ns);
        let mut frame: ToolbarFrame = self.toolbar.frame(wanted || slide > 0.0, self.clock);
        frame.transparency = self.live_settings().general.toolbar_transparency as f32;
        frame.blur = self.live_settings().general.toolbar_blur as f32;
        frame.shadow_strength = self.live_settings().general.toolbar_shadow_strength as f32;
        frame.slide = slide;
        frame.follows = followed.is_some();
        frame.now_playing = self.now_playing;
        frame.unread_notifications = self.notifications.history.unread();
        frame.notification_badge = Some(self.notifications.badge.update(
            frame.unread_notifications,
            now_ns,
            &self.theme,
        ));
        frame.notifications_open = self.notifications.panel.is_open();
        frame.cover = self
            .notifications
            .content
            .as_deref()
            .map_or(0.0, |content| {
                self.notifications
                    .panel
                    .frame(now_ns, &self.theme, content)
                    .openness
            });
        if self
            .toolbar_pin_pulse
            .is_some_and(|(_, since)| now_ns.saturating_sub(since) >= 1_000_000_000)
        {
            self.toolbar_pin_pulse = None;
        }
        frame.pin_pulse = self.toolbar_pin_pulse;
        self.toolbar_design_frame(&mut frame, now_ns);
        self.toolbar_thrown = self
            .toolbar_thrown
            .filter(|pin| pin.is_visible(&self.theme, now_ns));
        frame.thrown_pin = self.toolbar_thrown;
        frame.pin_chip_widths = self.pin_chip_widths();
        if !self.toolbar.pin_menu_open()
            && matches!(
                self.theme.pinned_style,
                PinnedStyle::Chips | PinnedStyle::Slider
            )
        {
            frame.pin_widgets = self.pin_widgets();
        }
        snapshot.toolbar = frame;
        snapshot.now_playing = self.now_text.clone();
    }
}

#[cfg(test)]
mod tests;
