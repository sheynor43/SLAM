//! One tick of the state: what the draw thread is shown.

use super::*;

/// What the draw thread needs to draw a screen.
#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)]
pub enum ScreenView {
    Menu(MenuSnapshot),
    SongSelect(SongSelectSnapshot),
    /// The play of this id, drawn from [`ShellSnapshot::play`]. Only while it is on top:
    /// a play going out leaves at once instead of sliding with a stale snapshot.
    Play(u64),
    Results(ResultsSnapshot),
    /// The screen before play; its card is [`ShellSnapshot::loader_card`].
    Loader(slam_ui::player_loader::LoaderFrame),
    /// The skin builder (ADR-0193), its previews' images and the update tick that made it.
    SkinBuilder {
        frame: slam_ui::skin_builder::BuilderFrame,
        images: skin_builder::PreviewImages,
        thumbs: std::sync::Arc<[crate::menu_cursor::SkinImage]>,
        seq: u32,
    },
    /// The HUD layouts (ADR-0195).
    HudLayouts(slam_ui::hud_screen::HudFrame),
    /// The HUD layout editor (ADR-0252), the places of its elements for the picture, and
    /// the gameplay ms the picture is held at.
    HudEditor {
        frame: slam_ui::hud_editor::EditorFrame,
        places: Option<Arc<crate::hud_preview::Places>>,
        at_ms: Option<f64>,
        /// The results section edited, drawn on the canvas in place of the HUD's picture
        /// (ADR-0301).
        board: Option<Arc<[slam_ui::hud_layout::LayoutElement]>>,
        /// Its own images (ADR-0302).
        board_images: Option<crate::results_images::SectionImages>,
    },
}

/// The settings panel as drawn (ADR-0095). Its snapshot is large (roughly 1 KB), but it is
/// written every tick the panel shows: a box would allocate on the update thread.
#[derive(Clone, Debug)]
pub struct PanelView {
    pub settings: SettingsSnapshot,
    /// How far the panel is in: 0 out of sight, 1 fully in.
    pub openness: f32,
}

#[derive(Clone, Debug)]
pub struct LayerSnapshot {
    pub view: ScreenView,
    pub pose: Pose,
}

/// The visible screens, bottom first.
#[derive(Clone, Debug, Default)]
pub struct ShellSnapshot {
    /// The tour's last capture: its count and name (`crate::tour`).
    pub tour: (u32, &'static str),
    pub layers: [Option<LayerSnapshot>; MAX_LAYERS],
    /// The play, while its screen is shown; too large for a layer (ADR-0044).
    pub play: PlaySnapshot,
    /// How far the play has gone out after the player left it, 0 to 1 (ADR-0249): its
    /// last picture stays up for the first part of the storyboard and goes to black.
    pub play_exit: f32,
    /// The play came out of the screen before play in its intro: its background's dim
    /// there (ADR-0249), shown before its scene is in.
    pub play_soft_start: Option<f32>,
    /// Whether plays show their table of scores.
    pub leaderboard: bool,
    /// How far the play's interface is hidden by its key (Shift+Tab), 0 to 1.
    pub hud_hidden: f32,
    /// Where the music is in the beatmap the HUD pictures show, while they go with it.
    pub preview_music: Option<f64>,
    /// The FPS counter's settings, in force or being edited (ADR-0060).
    pub fps: FpsDisplay,
    /// The song select's background (ADR-0066).
    pub background: BackgroundTarget,
    /// The thumbnails of the song list's rows (ADR-0127).
    pub thumbnails: crate::thumbnails::ThumbSnapshot,
    /// Dim of the background, 0 ..= 1: the song select's (ADR-0098), or the theme's behind
    /// the main menu (ADR-0119).
    pub background_dim: f32,
    /// The main menu shows the background (ADR-0119).
    pub menu_background: bool,
    /// Strength of the menus' parallax, 0 ..= 2: 0 with it off (ADR-0132, ADR-0136).
    pub parallax: f32,
    /// How far the open settings panel moves the screens and the background aside, as a
    /// part of the window's width (ADR-0179, ADR-0180).
    pub aside: f32,
    /// The logo flying over the screens between two of them (ADR-0210); the screens leave
    /// out their own meanwhile.
    pub logo_flight: Option<LogoPlace>,
    /// How much the flying logo is the main menu's own, 0 to 1.
    pub logo_menu_share: f32,
    /// The loading arc around that logo while the screen before play waits for the play:
    /// how visible it is and how far round it has turned (ADR-0246).
    pub logo_arc: Option<(f32, f32)>,
    /// The beat of that logo when no screen under it has one: the song select's.
    pub logo_beat: Option<slam_ui::menu::LogoSnapshot>,
    /// The display lists the settings screen shows (ADR-0072).
    pub display_generation: u64,
    pub display_selection: usize,
    /// Generation of the layout and language the interface is showing (ADR-0223).
    pub language_switch: u64,
    /// Pictures of the screen asked for so far, to fade over a new look (ADR-0271).
    pub look_still: u64,
    /// The interface scale the menus show now, 0 before the first tick (ADR-0230): the
    /// draw side's views follow it each frame.
    pub ui_scale: f32,
    /// The settings panel over the screens, while it shows.
    pub panel: Option<PanelView>,
    /// The startup intro over everything, while it shows (ADR-0114).
    pub intro: Option<IntroSnapshot>,
    /// How long the exit has been playing (ADR-0257).
    pub leaving_ns: Option<u64>,
    /// The menu cursor drawn over everything (ADR-0124).
    pub menu_cursor: crate::menu_cursor::MenuCursorFrame,
    /// What is drawn into a part of the window (ADR-0261).
    pub scaling: crate::screen_scaling::ScalingFrame,
    /// The line round the playfield.
    pub playfield_border: crate::settings::PlayfieldBorder,
    /// The results layouts' pictures, while the layouts screen shows them (ADR-0301).
    pub results_pictures: Option<Arc<super::results_layouts::ResultsPictures>>,
    /// The section of the player's own results layout in use; `None`: SLAM's (ADR-0301).
    pub results_section: Option<Arc<[slam_ui::hud_layout::LayoutElement]>>,
    /// Its own images, and the tick the images were last followed at (ADR-0302).
    pub results_section_images: Option<crate::results_images::SectionImages>,
    pub results_images_seq: u32,
    /// The menu skin's results screen images (ADR-0158) and the tick that made them.
    pub ranking: crate::ranking_skin::RankingSkin,
    pub ranking_seq: u32,
    /// The skin preview strip's images (ADR-0210) and the tick that made them.
    pub skin_preview: crate::skin_preview::PreviewSkin,
    pub skin_preview_seq: u32,
    /// The volume overlay over the screens and the play (ADR-0145).
    pub volume: VolumeFrame,
    /// The replay toast (ADR-0154).
    pub toast: slam_ui::toast::ToastFrame,
    /// The text of a toast that carries its own (ADR-0201).
    pub toast_text: slam_ui::toast::ToastText,
    /// The window of a skin change.
    pub skin_osd: slam_ui::skin_osd::SkinOsdFrame,
    /// An input method's composition and the caret it shows at (ADR-0315), in the area's
    /// pixels.
    pub composition: slam_ui::widgets::composition::CompositionFrame,
    /// The line of key hints at the bottom of the screen.
    pub hints: slam_ui::key_hints::HintsFrame,
    /// The notification centre (ADR-0210), with shared prepared card geometry.
    pub notifications: Option<Arc<slam_ui::notifications::NotificationContent>>,
    pub notifications_frame: slam_ui::notifications::NotificationPanelFrame,
    /// The welcome window (ADR-0269), while it shows.
    pub welcome: Option<welcome::WelcomeShown>,
    /// The menus' toolbar (ADR-0168).
    pub toolbar: slam_ui::toolbar::ToolbarFrame,
    /// The texts of the playing track, for the toolbar's player (ADR-0178).
    pub now_playing: slam_ui::toolbar::NowPlayingText,
    /// The card of the screen before play (ADR-0190).
    pub loader_card: slam_ui::player_loader::LoaderCard,
}

/// What the player's model shows besides the picker's revision (see
/// [`ShellState::set_player_model`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PlayerView {
    pub(super) opened: Option<u16>,
    pub(super) selected: Option<(usize, usize)>,
    pub(super) playing: Option<(usize, usize)>,
    /// The localizer's switch the texts were made in (0 without one).
    pub(super) language: u64,
}

impl ShellState {
    /// One tick: ends a finished transition, handles `events`, rewrites every layer of
    /// `snapshot`. Allocates only when `events` navigate.
    pub fn tick(
        &mut self,
        now_ns: u64,
        events: &[InputEvent],
        snapshot: &mut ShellSnapshot,
    ) -> Navigated {
        self.stack.tick(now_ns);
        self.follow_skins();
        self.start_intro(now_ns);
        self.receive_songs();
        self.receive_imports(now_ns);
        self.tick_skin_manage(now_ns);
        self.receive_screenshots(now_ns);
        self.receive_displays();
        self.follow_refresh_rate();
        self.receive_otd(now_ns);
        self.receive_updates(now_ns);
        let navigated = self.handle(events, now_ns);
        if std::mem::take(&mut self.builder_request) {
            self.open_skin_builder(now_ns);
            self.back_to_settings = matches!(self.stack.top(), AppScreen::SkinBuilder(_));
        }
        if std::mem::take(&mut self.layouts_request) {
            self.open_hud_layouts(now_ns);
            self.back_to_settings = matches!(self.stack.top(), AppScreen::HudLayouts(_));
        }
        if std::mem::take(&mut self.results_layouts_request) {
            self.open_results_layouts(now_ns);
            self.back_to_settings = matches!(self.stack.top(), AppScreen::HudLayouts(_));
        }
        self.builder_seq = self.tick_skin_builder(now_ns);
        self.tick_hud_layouts(now_ns);
        self.tick_results_layouts(now_ns);
        self.tick_hud_editor(now_ns);
        self.tick_file_assoc(now_ns);
        self.tick_sounds_page(now_ns);
        self.tick_volume(now_ns, snapshot);
        self.tick_data_move(now_ns);
        self.tick_audio_trouble(now_ns);
        self.tick_welcome(now_ns, snapshot);
        self.tick_notifications(now_ns, snapshot);
        self.tick_toolbar(now_ns, snapshot);
        self.tick_loader(now_ns);
        if matches!(self.stack.top(), AppScreen::Loader(_)) {
            snapshot.loader_card.clone_from(&self.loader_card);
        }
        self.note_ui_sounds(events, now_ns);
        if self.intro.is_some_and(|intro| intro.is_done(now_ns)) {
            self.intro = None;
        }
        snapshot.intro = self.intro.and_then(|intro| intro.snapshot(now_ns));
        self.refit_song_filters();
        self.refit_mod_panel();
        self.sync_skin_in_use();
        // Delete in a preset's menu, held to the end, removes it (ADR-0242).
        let hold_ms = self.live_settings().gameplay.hold_to_confirm_ms;
        let mods = self.song_select.mods_mut();
        mods.set_hold_ms(hold_ms);
        if let Some(slam_ui::song_select::ModSelectAction::RemovePreset(index)) = mods.tick(now_ns)
        {
            self.ui_sounds.push(crate::menu_sounds::MenuSound::HoldDone);
            self.remove_preset(index);
        }
        self.song_select.tick(now_ns, &self.song_layout);
        self.sync_song_search();
        // The star thread calculates what is in view first (ADR-0134).
        if let (Some(songs), Some((key, span))) = (&self.songs, self.song_select.view_focus()) {
            songs.set_focus(key, span);
        }
        // The ratings shown are with the selected mods (ADR-0151).
        if let Some(songs) = &self.songs {
            songs.set_rating_mods(&slam_osu::stars::RatingMods::of(&self.selected_mods));
        }
        // Not while a play is loading or running: stars wait for the way out (ADR-0135).
        if let Some(songs) = &self.songs {
            songs.set_playing(self.loading || self.playing() || self.gameplay_visible(now_ns));
        }
        if self.setting_rows_for != Some(self.rows_key()) {
            self.rebuild_setting_rows();
        }
        snapshot.display_generation = self.rows.display_generation();
        snapshot.display_selection = self
            .rows
            .display_choice(Row::Display, self.live_settings())
            .1;
        snapshot.leaderboard = self.settings.hud.leaderboard;
        snapshot.hud_hidden = self.hud_hidden_at(now_ns);
        snapshot.preview_music = self.preview_music(now_ns);
        snapshot.fps = FpsDisplay::of(&self.editing.as_ref().unwrap_or(&self.settings).frame);
        snapshot.background_dim = self
            .editing
            .as_ref()
            .unwrap_or(&self.settings)
            .song_select
            .background_dim as f32;
        let details = self.beatmap_details(now_ns);
        self.song_select.set_details(details);
        // The selection glows with the beat of its own music only (ADR-0167).
        let beat = self
            .beat_timing
            .filter(|_| self.menu_track.is_some() && self.menu_track == self.song_select.selected())
            .zip(self.menu_track_ms)
            .map(|(timing, ms)| timing.pulse_at(ms));
        self.song_select.set_beat(beat);
        // The player glows with the beat of what plays: the timing read is the menu
        // music's on the main menu and when it plays the selection.
        let on_menu_now = matches!(self.stack.top(), AppScreen::Menu(_));
        let playing_beat = self
            .beat_timing
            .filter(|_| {
                self.menu_track.is_some()
                    && (on_menu_now || self.menu_track == self.song_select.selected())
            })
            .zip(self.menu_track_ms)
            .map(|(timing, ms)| timing.pulse_at(ms));
        let playing_stars = self.menu_track.and_then(|(set, difficulty)| {
            self.song_select
                .list()
                .sets
                .get(set)?
                .difficulties
                .get(difficulty)?
                .stars
        });
        self.set_now_playing_beat(playing_beat, playing_stars);
        // The logos beat with the menu music (ADR-0186): the main menu's to whatever plays,
        // the song select's corner one to its selection's preview.
        let effects = self.theme.effects;
        let spectrum = self.menu_spectrum_known.then_some(&self.menu_spectrum[..]);
        let timing = self.beat_timing;
        let menu_style = self.live_settings().general.menu_style.ui();
        let menu_links = self.live_settings().general.menu_links;
        if let AppScreen::Menu(menu) = self.stack.top_mut() {
            menu.set_style(menu_style);
            menu.set_links(menu_links);
            menu.set_motion(&self.theme);
            menu.set_hold_ns(Theme::ns(self.theme.hold_confirm_ms));
            let audio = slam_ui::menu::LogoAudio {
                track_ms: self.menu_track_ms,
                timing: timing.as_ref().filter(|_| self.menu_track.is_some()),
                spectrum,
            };
            menu.tick(now_ns, &audio, effects);
        }
        let own = self.menu_track.is_some() && self.menu_track == self.song_select.selected();
        let audio = slam_ui::menu::LogoAudio {
            track_ms: self.menu_track_ms,
            timing: timing.as_ref().filter(|_| own),
            spectrum,
        };
        self.song_select.set_logo_motion(&self.theme);
        self.song_select.tick_logo(now_ns, &audio, effects);
        // The main menu shows the menu music's beatmap or the skin's background
        // (ADR-0119); the other screens the song select's selection.
        let live_general = &self.editing.as_ref().unwrap_or(&self.settings).general;
        let menu_background = live_general.menu_background;
        // Transitions started from now on; one running keeps its length (ADR-0210).
        self.stack.set_animations(
            self.theme.animations,
            self.theme.transition_ns(slam_ui::screen::TRANSITION_NS),
        );
        let on_menu = matches!(self.stack.top(), AppScreen::Menu(_));
        snapshot.menu_background = menu_background != MenuBackground::None;
        snapshot.parallax = if live_general.parallax_enabled {
            live_general.parallax as f32
        } else {
            0.0
        };
        if on_menu {
            snapshot.background_dim = self.theme.menu_background_dim;
        }
        // Between the menu and the song select the one background clears from the menu's
        // dim to the song select's (ADR-0236).
        if let Some(p) = menu_song_progress(self.stack.layers(now_ns).iter().flatten().map(
            |(screen, pose)| {
                (
                    matches!(screen, AppScreen::Menu(_)),
                    matches!(screen, AppScreen::SongSelect),
                    pose.stage,
                )
            },
        )) {
            let menu = self.theme.menu_background_dim;
            let song = self.live_settings().song_select.background_dim as f32;
            snapshot.background_dim = menu + (song - menu) * slam_ui::anim::ease_out_cubic(p);
        }
        let skin = match menu_background {
            MenuBackground::Skin if on_menu => Some(self.menu_skin().cloned()),
            _ => None,
        };
        if let Some(backgrounds) = &mut self.backgrounds {
            // The screens that keep the menu's music show its beatmap too.
            let follows_music = self.menu_track.is_some()
                && matches!(
                    self.stack.top(),
                    AppScreen::SkinBuilder(_) | AppScreen::HudLayouts(_) | AppScreen::HudEditor(_)
                );
            let selected = match follows_music {
                true => self.menu_track,
                false => self.song_select.selected(),
            };
            let source = background_source(
                on_menu,
                menu_background,
                &self.files,
                self.menu_track,
                selected,
                skin.as_ref().and_then(Option::as_ref),
            );
            backgrounds.set_hurried(self.intro.is_some_and(|intro| !intro.is_started()));
            snapshot.background = backgrounds.tick_source(now_ns, source);
        }
        self.tick_thumbnails(&mut snapshot.thumbnails);
        // The cursor's style as edited in the settings screen counts at once (ADR-0124).
        let cursor_style = self
            .editing
            .as_ref()
            .unwrap_or(&self.settings)
            .general
            .menu_cursor;
        let cursor_skin = (cursor_style == CursorStyle::Skin).then(|| self.menu_skin().cloned());
        snapshot.menu_cursor.style = cursor_style;
        snapshot.menu_cursor.size = self
            .editing
            .as_ref()
            .unwrap_or(&self.settings)
            .general
            .menu_cursor_size
            .clamp(0.5, 2.0) as f32;
        snapshot.menu_cursor.skin = match &mut self.skin_cursor {
            Some(link) => {
                let skin = link.tick(cursor_skin.as_ref().map(Option::as_ref));
                snapshot.menu_cursor.seq = link.seq();
                skin
            }
            None => Default::default(),
        };
        // Held only around a play and its results: loaded while the play runs, so the
        // results come up in the skin's look at once. The results layouts' screen and
        // editor draw stable's look too (ADR-0303).
        let results_layouts = self.results_layouts.shown
            || self.editor.section == crate::hud_layouts::Section::Results;
        let ranking_skin = self
            .stack
            .layers(now_ns)
            .iter()
            .flatten()
            .any(|(screen, _)| match screen {
                AppScreen::Play(_) | AppScreen::Results(_) => true,
                AppScreen::HudLayouts(_) | AppScreen::HudEditor(_) => results_layouts,
                _ => false,
            })
            .then(|| self.results_look_skin());
        snapshot.ranking = match &mut self.ranking_link {
            Some(link) => {
                let skin = link.tick(ranking_skin.as_ref().map(Option::as_ref));
                snapshot.ranking_seq = link.seq();
                skin
            }
            None => Default::default(),
        };
        // The skin preview strip's images, while the settings panel is open (ADR-0210).
        let shows_skin = self.panel.is_some();
        let preview_wish = shows_skin.then(|| self.skin_preview_wish());
        snapshot.skin_osd = self.skin_osd.frame();
        // The caret in the area's pixels, where the view draws.
        snapshot.composition = slam_ui::widgets::composition::CompositionFrame {
            composition: self.composition,
            caret: Some(self.text_caret()),
        };
        snapshot.hints = self.hints_frame(now_ns);
        if !shows_skin {
            self.preview_wish = None;
        }
        if let Some(link) = &mut self.preview_link {
            snapshot.skin_preview = link.tick(preview_wish.as_ref());
            snapshot.skin_preview_seq = link.seq();
        }
        snapshot.ranking.choice = self.live_settings().results.choice();
        // A section in use (the player's own, or the skin's `Results.json`) shows stable's
        // look when it is made of stable's components (ADR-0303), SLAM's parts otherwise.
        if let Some(section) = self.results_layouts.active.as_deref() {
            snapshot.ranking.choice = match slam_ui::results::legacy::is_stable_section(section) {
                true => slam_ui::results::choice::ResultsChoice::Stable,
                false => slam_ui::results::choice::ResultsChoice::Slam,
            };
        }
        snapshot.results_pictures = self.results_layouts.pictures();
        snapshot.results_section = self.results_layouts.active.clone();
        snapshot.results_section_images = self.results_layouts.active_images.clone();
        snapshot.results_images_seq = self.results_layouts.images_seq();
        self.settle_results_choice(&snapshot.ranking);
        let ranking_art = snapshot.ranking.stable().then_some(snapshot.ranking.art);
        if ranking_art != self.ranking_art {
            self.ranking_art = ranking_art;
            self.lay_out_results();
        }
        // The beatmap's background behind stable's results is grey 0x99, as McOsu's.
        if self.ranking_art.is_some() && matches!(self.stack.top(), AppScreen::Results(_)) {
            snapshot.background_dim = 1.0 - 0x99 as f32 / 255.0;
        }
        // The screens move aside under the open settings panel (ADR-0179).
        let aside = self.panel.as_ref().map_or(0.0, |p| {
            let [w, h] = self.size;
            screen_shift(
                p.motion.openness(now_ns),
                panel_width(w, h, &self.theme),
                w,
                &self.theme,
            )
        });
        let aside = aside
            + snapshot.notifications.as_ref().map_or(0.0, |content| {
                content.screen_offset(&snapshot.notifications_frame, &self.theme, self.size[0])
            });
        snapshot.aside = aside;
        // Keep the landed logo above both screens until the source layer is gone.
        if self.logo_flight.is_some_and(|f| f.is_done(now_ns)) && !self.stack.in_transition(now_ns)
        {
            self.logo_flight = None;
        }
        // The screen before play holds the logo over its card, the loading arc round it,
        // once it has flown there; going to play, it fades with the card (ADR-0246).
        let held = match self.stack.top() {
            AppScreen::Loader(loader) => {
                let frame = loader.frame();
                let layout = loader.layout(self.size[0], self.size[1], &self.theme);
                let (alpha, size) = frame.logo_fade(now_ns, &self.theme);
                Some((
                    layout.logo_place(),
                    alpha,
                    size,
                    (
                        frame.arc(now_ns, &self.theme),
                        frame.arc_turns(now_ns, &self.theme),
                    ),
                ))
            }
            _ => None,
        };
        self.aim_logo_flight(now_ns);
        let flown = self.logo_flight.map(|f| f.place(now_ns));
        snapshot.logo_menu_share = self.logo_flight.map_or(0.0, |f| f.menu_share(now_ns));
        let shown = match (flown, held) {
            (Some(place), None) => Some(place),
            (place, Some((at, alpha, size, _))) => {
                let mut place = place.unwrap_or(at);
                place.opacity *= alpha;
                place.size *= size;
                Some(place)
            }
            (None, None) => None,
        };
        snapshot.logo_arc = held.map(|(.., arc)| arc).filter(|(alpha, _)| *alpha > 0.0);
        snapshot.logo_beat = held.map(|_| self.song_select.logo_snapshot());
        // It moves aside with the screens under the settings panel (ADR-0179).
        snapshot.logo_flight = shown.map(|mut place| {
            place.centre[0] += aside * self.size[0];
            place
        });
        let top: *const AppScreen = self.stack.top();
        let storyboard_ms = self.storyboard_ms;
        snapshot.play_exit = 0.0;
        let mut play_exit = 0.0;
        let mut play_exiting = false;
        let layers = self.stack.layers(now_ns);
        // Under the layouts screen the other one only fades: their storyboard is not its own.
        let over = layers.iter().flatten().any(|(screen, _)| {
            matches!(
                screen,
                AppScreen::HudLayouts(_) | AppScreen::HudEditor(_) | AppScreen::SkinBuilder(_)
            )
        });
        // Of the two of them the editor has the storyboard.
        let editor = layers
            .iter()
            .flatten()
            .any(|(screen, _)| matches!(screen, AppScreen::HudEditor(_)));
        for (slot, layer) in snapshot.layers.iter_mut().zip(layers) {
            *slot = layer.and_then(|(screen, mut pose)| {
                pose.offset += aside;
                // A play the player left goes out over the first part of its storyboard
                // (ADR-0249); the screen it uncovers comes in after.
                let exiting = match (screen, pose.stage) {
                    (AppScreen::Play(_), Stage::Leave { t, back: true }) if t < PLAY_SHOWN => {
                        play_exit = t / PLAY_SHOWN;
                        play_exiting = true;
                        true
                    }
                    _ => false,
                };
                let its_own = match screen {
                    AppScreen::HudEditor(_) => true,
                    AppScreen::HudLayouts(_) | AppScreen::SkinBuilder(_) => !editor,
                    _ => !over,
                };
                if !choreographs(screen) || !its_own {
                    // A screen without a storyboard part of its own fades (ADR-0210).
                    pose.opacity *= unchoreographed_fade(pose.stage, storyboard_ms);
                    pose.stage = Stage::Rest;
                }
                let view = match screen {
                    AppScreen::Menu(menu) => ScreenView::Menu(menu.snapshot(&self.layout, now_ns)),
                    AppScreen::SongSelect => ScreenView::SongSelect(self.song_select.snapshot()),
                    AppScreen::Results(results) => ScreenView::Results(results.snapshot()),
                    AppScreen::Loader(loader) => ScreenView::Loader(loader.frame()),
                    AppScreen::SkinBuilder(builder) => ScreenView::SkinBuilder {
                        frame: builder.frame(),
                        images: self.builder_images(),
                        thumbs: std::sync::Arc::clone(&self.builder.images),
                        seq: self.builder_seq,
                    },
                    AppScreen::HudLayouts(screen) => ScreenView::HudLayouts(screen.frame()),
                    AppScreen::HudEditor(screen) => ScreenView::HudEditor {
                        frame: screen.frame(),
                        places: self.editor.places(),
                        at_ms: self.editor.held_ms(),
                        board: self.edited_board(),
                        board_images: self.edited_board_images(),
                    },
                    AppScreen::Play(id) if std::ptr::eq(screen, top) || exiting => {
                        ScreenView::Play(*id)
                    }
                    AppScreen::Play(_) => return None,
                };
                Some(LayerSnapshot { view, pose })
            });
        }
        snapshot.play_exit = play_exit;
        // The play the player left is drawn under the song select coming back, which fades
        // in over its last picture (ADR-0249): no black between them.
        if play_exiting {
            snapshot.layers.swap(0, 1);
        }
        snapshot.play_soft_start = self
            .soft_start
            .filter(|_| matches!(self.stack.top(), AppScreen::Play(_) | AppScreen::Loader(_)));
        if self
            .panel
            .as_ref()
            .is_some_and(|p| p.motion.is_gone(now_ns))
        {
            // Navigation: the screen goes with the panel, the place in its list stays.
            if let Some(panel) = self.panel.take() {
                self.settings_position = panel.screen.main_position();
                self.settings_page_position = panel.screen.page_position();
            }
        }
        let layout = self.settings_layout;
        if let Some(text) = self.clipboard.take_paste() {
            match std::mem::take(&mut self.paste_target) {
                PasteTarget::Settings => {
                    if let Some(panel) = &mut self.panel {
                        panel.screen.paste(&text);
                        self.sync_text_fields();
                    }
                }
                PasteTarget::SongSearch => {
                    if matches!(self.stack.top(), AppScreen::SongSelect) {
                        self.song_select.paste(&text, &self.song_layout);
                    }
                }
                PasteTarget::None => {}
            }
        }
        if let Some(panel) = &mut self.panel {
            // The list scrolls smoothly (ADR-0133).
            let confirmed = panel.screen.tick(now_ns, &layout);
            self.settings_action(confirmed, now_ns);
        }
        snapshot.panel = self.panel.as_ref().map(|p| {
            let mut settings = p.screen.snapshot();
            settings.toolbar_editor =
                Some((ShellState::toolbar_editor_row(), snapshot.toolbar.editor()));
            settings.pin_feedback = self.toolbar_pin_feedback;
            PanelView {
                settings,
                openness: p.motion.openness(now_ns),
            }
        });
        navigated
    }
}
