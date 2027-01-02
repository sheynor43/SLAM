//! Starting the game: the arguments, the settings, the threads and the engine.

use super::*;
use crate::failure::Failure;

pub const USAGE: &str = "usage: slam-app [--songs DIR] [FILE...]\n\
                         slam-app [bench|click|click-analyze|play|i18n] ...\n\
                         without a command, opens the window with the main menu; --songs is \
                         the folder of beatmap sets (as stable's Songs) and overrides \
                         paths.songs of slam.toml; each FILE (.osz, .olz, .osk, .osr, \
                         .slamhud, .slamresults) is imported as if dropped on the window";

/// How long the draw thread waits for the glyphs before the first frame.
pub(super) const GLYPH_WARM_TIMEOUT: Duration = Duration::from_secs(1);

/// Parses the arguments of the window: `--songs DIR`.
/// The game's command line: the songs folder and the files to import (ADR-0197).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct GameArgs {
    pub songs: Option<PathBuf>,
    /// Files with an import extension, imported as if dropped on the window.
    pub open: Vec<PathBuf>,
}

pub fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Result<GameArgs, String> {
    let mut parsed = GameArgs::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--songs" => parsed.songs = Some(args.next().ok_or("--songs needs a value")?.into()),
            _ if crate::import::classify(Path::new(&arg)).is_some() => {
                parsed.open.push(arg.into());
            }
            _ => return Err(format!("unexpected argument {arg}")),
        }
    }
    Ok(parsed)
}

/// The settings of `slam.toml` in the settings folder, created with the defaults if missing;
/// `songs` from the command line overrides the file's folder. Without either, an osu!stable
/// install found in the usual places gives the folder, saved to the file (ADR-0064). Without
/// a settings folder or with a broken file, the defaults.
pub fn load_settings(songs: Option<PathBuf>) -> Settings {
    let dirs = Dirs::detect();
    let settings = match &dirs {
        Some(dirs) => {
            let loaded = crate::settings::load_or_create(&dirs.settings_file());
            let mut settings = loaded.settings;
            if let Some(scale) = loaded.legacy_hit_error_scale {
                migrate_hit_error_scale(dirs, &mut settings, scale);
            }
            let store = crate::hud_layouts::LayoutStore::in_data_dir(dirs);
            crate::hud_layouts::migrate::refresh_migrated_copies(&store);
            settings
        }
        None => {
            tracing::warn!("settings: no settings folder, using the defaults");
            Settings::default()
        }
    };
    let mut settings = with_songs(settings, songs);
    if settings.paths.songs.is_none()
        && let Some(found) = crate::settings::stable::detect()
    {
        tracing::info!("songs: found osu!stable songs at {}", found.display());
        if let Some(dirs) = &dirs
            && let Err(e) = crate::settings::saver::write_songs(&dirs.settings_file(), &found)
        {
            tracing::warn!("settings: {e}");
        }
        settings.paths.songs = Some(found);
    }
    settings
}

/// Moves the retired `gameplay.hit_error_scale` into a HUD layout and rewrites the settings
/// file without the key (ADR-0109). Failures are warnings: the play goes on with the layout
/// as it is.
pub(super) fn migrate_hit_error_scale(dirs: &Dirs, settings: &mut Settings, scale: f64) {
    let localizer = match interface_localizer(settings) {
        Ok(localizer) => localizer,
        Err(e) => {
            tracing::warn!("hud: cannot migrate the hit error meter size: {e}");
            return;
        }
    };
    let store = crate::hud_layouts::LayoutStore::in_data_dir(dirs);
    if crate::hud_layouts::migrate::migrate_on_startup(&store, settings, scale, &localizer)
        && let Err(e) = crate::settings::saver::write(&dirs.settings_file(), settings.clone())
    {
        tracing::warn!("settings: {e}");
    }
}

/// `settings` with the songs folder of the command line, if given.
pub(super) fn with_songs(mut settings: Settings, songs: Option<PathBuf>) -> Settings {
    if songs.is_some() {
        settings.paths.songs = songs;
    }
    settings
}

/// Opens the window with the main menu and runs until it is closed. With a songs folder, the
/// song select lists the beatmap sets of that folder.
pub fn run(settings: Settings, open: Vec<PathBuf>) -> Result<(), Failure> {
    // Read once, before SDL starts; a change at runtime waits for a restart (ADR-0097).
    slam_input::set_video_driver(settings.window.video_driver);
    let (state, position) = (settings.window.state(), settings.window.windowed_position);
    // The guide generator uses a fixed-size window without taking over the desktop.
    #[cfg(windows)]
    let guide = std::env::var_os("SLAM_TOUR").is_some()
        && std::env::var("SLAM_TOUR_SCRIPT").as_deref() == Ok("guide");
    let window = |kind| {
        match kind {
            #[cfg(windows)]
            WindowKind::OpenGl if guide => {
                let [width, height] = state.windowed_size.map(i32::from);
                InputWindow::new_hidden_opengl("SLAM guide", width, height)
            }
            WindowKind::OpenGl => InputWindow::new_opengl_behind_intro("SLAM", state, position),
            WindowKind::Native => InputWindow::new_native_in("SLAM", state, position),
        }
        .map_err(|e| e.to_string())
    };
    let renderer = settings.window.renderer.to_backend();
    // Do not fall back to a visible Direct3D window on a machine without OpenGL.
    #[cfg(windows)]
    let renderer = if guide {
        render::Renderer::OpenGl
    } else {
        renderer
    };
    render::run_for_ui(
        renderer,
        slam_input::PriorityRequest::High,
        window,
        App(settings, open),
    )?
}

pub(super) struct App(Settings, Vec<PathBuf>);

impl WithBackend for App {
    type Output = Result<(), Failure>;

    fn run<B: render::Backend>(self, window: InputWindow, opened: Opened<B>) -> Self::Output {
        run_with(self.0, self.1, window, opened)
    }
}

/// The built-in languages with the settings' language active; an unknown one stays English.
pub(super) fn interface_localizer(settings: &Settings) -> Result<Localizer, String> {
    let localizer = Localizer::builtin().map_err(|e| e.to_string())?;
    if let Some(language) = &settings.general.language
        && let Err(e) = localizer.set_language(language)
    {
        tracing::warn!("settings: general.language: {e}, using English");
    }
    Ok(localizer)
}

/// The interface theme the settings ask for (ADR-0117, ADR-0118): `live` (with the settings
/// screen's edits) at `ui_scale`, the menu scale now shown, which follows the setting
/// smoothly (ADR-0230, [`ScaleMotion`]).
pub fn interface_theme(live: &Settings, ui_scale: f32) -> Theme {
    let general = &live.general;
    let mut theme = Theme::new(general.colour_scheme, ui_scale)
        .with_effects(general.effects)
        .with_animations(general.animations, general.animation_speed as f32)
        .with_hotkey_hints(general.show_hotkey_hints)
        .with_shadow(if general.shadows {
            general.shadow_strength as f32
        } else {
            0.0
        })
        .with_cursor_fx(CursorFx {
            rotate: general.cursor_rotate,
            // The menu pointer no longer spins while resting (ADR-0167).
            spin: false,
            trail: general.cursor_trail,
            ripple: general.cursor_ripple,
        });
    // The background blur is its own switch, whatever the effects say (ADR-0136).
    theme.background_blur = if general.blur {
        theme.background_blur * (general.blur_strength as f32).clamp(0.0, 2.0)
    } else {
        0.0
    };
    // The screens without a style of their own follow the interface's (ADR-0320).
    theme.ui_stable = general.ui_style == crate::settings::UiStyle::Stable;
    theme.toolbar_style = general.toolbar_style;
    theme.toolbar_fade_length =
        (general.toolbar_fade_length as f32).clamp(0.0, slam_ui::toolbar::MAX_FADE_LENGTH);
    theme.toolbar_visibility = general.toolbar_visibility;
    // SLAM's results screen keeps clear of the bar when it stays over it (ADR-0249).
    theme.results_toolbar = general.results_toolbar.shown(false);
    theme.pinned_style = general.pinned_style;
    theme.toolbar_player = general.toolbar_player;
    theme.toolbar_player_scale = general.toolbar_player_scale as f32;
    theme.toolbar_height = general.toolbar_height as f32;
    theme.toolbar_icon_share = general.toolbar_icon_size as f32;
    theme.toolbar_chip_width = general.toolbar_chip_width as f32;
    theme.toolbar_popup_width = general.toolbar_popup_width as f32;
    theme.toolbar_popup_height = general.toolbar_popup_height as f32;
    theme.toolbar_floating_margins = [
        general.toolbar_margin_top as f32,
        general.toolbar_margin_right as f32,
        general.toolbar_margin_bottom as f32,
        general.toolbar_margin_left as f32,
    ];
    theme.song_set_height = live.song_select.set_height;
    theme.song_difficulty_height = live.song_select.difficulty_height;
    theme.song_difficulty_info = live.song_select.difficulty_info;
    theme.song_info_width_mult = live.song_select.info_width.clamp(0.5, 1.5);
    theme.song_info_height_mult = live.song_select.info_height.clamp(0.5, 1.5);
    theme.song_info_auto_width = live.song_select.info_auto_width;
    theme.song_curve = live.song_select.curve.clamp(0.0, 2.0);
    // The selected card's pattern turns off with its setting (ADR-0210).
    if !live.song_select.selected_pattern {
        theme.pattern_card = 0.0;
    }
    theme
}

pub(super) fn run_with<B: render::Backend>(
    settings: Settings,
    open: Vec<PathBuf>,
    mut window: InputWindow,
    opened: Opened<B>,
) -> Result<(), Failure> {
    let Opened {
        surface,
        limits,
        size_in_pixels: (pixels_w, pixels_h),
        priority,
    } = opened;
    crate::gpu::log_priority(&priority);
    let theme = interface_theme(&settings, settings.general.menu_scale);
    let scale = window.window_scale();
    let refresh = window.window_refresh();
    let pixels_per_point = scale.pixels_per_point();
    let initial_size = pack_size(pixels_w, pixels_h);
    let surface_size = Arc::new(AtomicU64::new(initial_size));
    let registry = Arc::new(FontRegistry::with_builtin());
    let glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits))
        .map_err(|e| Failure::new("error-fonts").with_detail(e))?;
    let localizer = Arc::new(
        interface_localizer(&settings)
            .map_err(|e| Failure::new("error-language").with_detail(e))?,
    );
    let mut state = ShellState::new(theme, pixels_w as f32, pixels_h as f32, pixels_per_point)
        .with_settings(settings.clone())
        .with_window_refresh(refresh.clone())
        .with_profiles(
            crate::settings::Dirs::detect()
                .map(|dirs| {
                    crate::skin_profiles::list_for(
                        &dirs.skin_profiles(),
                        settings.skin.name.as_deref(),
                    )
                })
                .unwrap_or_default(),
        )
        .with_devices(output_devices(&settings.audio))
        .with_playlists(match crate::settings::Dirs::detect() {
            Some(dirs) => crate::playlists::Playlists::load(dirs.playlists()),
            None => crate::playlists::Playlists::default(),
        })
        .with_notification_history(match Dirs::detect() {
            Some(dirs) => {
                crate::notifications::History::load(dirs.data.join(crate::notifications::FILE_NAME))
            }
            None => crate::notifications::History::default(),
        })
        .with_fonts(Arc::clone(&registry))
        .with_pointer(window.pointer())
        .with_clipboard(window.clipboard());
    state.set_localizer(Arc::clone(&localizer));
    let shown = Arc::new(AtomicBool::new(false));
    let look_taken = Arc::new(AtomicU64::new(0));
    let intro_kind = if settings.general.intro
        && settings.general.animations != slam_ui::theme::Animations::Off
    {
        IntroKind::Rifts
    } else {
        IntroKind::FadeIn
    };
    state = state.with_intro(intro_kind, Arc::clone(&shown));
    // The tours walk the screens themselves.
    if std::env::var_os("SLAM_TOUR").is_none() {
        state.greet_once();
    }
    let intro_view = IntroView::new(&registry, theme);
    // Laid out again in another language by the `slam-language` thread (ADR-0091).
    let language::InterfaceViews {
        menu,
        song_select,
        results,
        settings: settings_view,
        fps: fps_view,
        volume: mut volume_view,
        toast: mut toast_view,
        skin_osd: skin_osd_view,
        key_hints: key_hints_view,
        toolbar: mut toolbar_view,
        loader: loader_view,
        builder: builder_view,
        hud_layouts: hud_layouts_view,
        hud_editor: hud_editor_view,
        results_picture,
        stable_picture,
        ..
    } = language::interface_views(&registry, theme, &localizer, state.rows(), &settings);
    // Its first showing would otherwise lay out and grow its lines in a frame (ADR-0145).
    volume_view.lay_out_for(pixels_w as f32, pixels_h as f32);
    toast_view.lay_out_for(pixels_w as f32, pixels_h as f32);
    toolbar_view.lay_out_for(pixels_w as f32, pixels_h as f32);
    let (language_link, language_views, _language) = match language::spawn(
        Arc::clone(&registry),
        Arc::clone(&localizer),
        Arc::clone(&surface_size),
    ) {
        Ok((link, views, thread)) => (Some(link), Some(views), Some(thread)),
        Err(e) => {
            tracing::warn!("language: cannot start the thread: {e}");
            (None, None, None)
        }
    };
    // Joined when `run` returns, after the engine: it writes what is still queued.
    let (saver, saver_thread) = match Dirs::detect() {
        Some(dirs) => match crate::settings::saver::spawn(dirs.settings_file()) {
            Ok((link, thread)) => (Some(link), Some(thread)),
            Err(e) => {
                tracing::warn!("settings: cannot start the saver: {e}");
                (None, None)
            }
        },
        None => (None, None),
    };
    // The thumbnail thread is joined when `run` returns, after the engine (ADR-0127).
    let mut thumb_worker = None;
    let mut thumb_shown = None;
    // The library thread is joined when `run` returns, after the engine.
    let (skin_views, _library, backgrounds) = {
        let scanning_localizer = Arc::clone(&localizer);
        let scanning = Box::new(move |count: usize| {
            let mut args = slam_ui::i18n::FluentArgs::new();
            args.set("count", count);
            scanning_localizer
                .format("song-select-scanning", Some(&args))
                .into_owned()
        });
        let dialog = window.folder_dialog();
        let settings_file = Dirs::detect().map(|dirs| dirs.settings_file());
        let folders = crate::songs::Folders {
            open: Box::new(move |start, done| dialog.open(start, done)),
            resolve: |folder| {
                crate::settings::stable::songs_of(folder, &crate::settings::stable::RealFs)
            },
            save: Box::new(move |songs| {
                if let Some(file) = &settings_file
                    && let Err(e) = crate::settings::saver::write_songs(file, songs)
                {
                    tracing::warn!("settings: {e}");
                }
            }),
            skins: {
                let (registry, localizer) = (Arc::clone(&registry), Arc::clone(&localizer));
                Box::new(move |songs| {
                    let names: Vec<String> = crate::settings::skins::skin_dirs(songs)
                        .into_iter()
                        .map(|(name, _)| name)
                        .collect();
                    let options = rows::skin_options(&localizer, &names);
                    let texts = crate::skin_manage::picker_texts(&localizer, &names);
                    let view = DropdownView::new(Arc::clone(&registry), theme, &options)
                        .with_picker(Arc::clone(&registry), &rows::skin_picker_labels(&localizer))
                        .with_picker_texts(&texts.0, &texts.1);
                    crate::songs::SkinList {
                        names,
                        view: Some(view),
                        texts: Some(texts),
                    }
                })
            },
            relabel: {
                let (registry, localizer) = (Arc::clone(&registry), Arc::clone(&localizer));
                let language = Arc::clone(&localizer);
                crate::songs::SkinRelabel {
                    names: state.rows().skins().to_vec(),
                    language: Box::new(move || language.generation()),
                    view: Box::new(move |names| {
                        let options = rows::skin_options(&localizer, names);
                        Some(
                            DropdownView::new(Arc::clone(&registry), theme, &options).with_picker(
                                Arc::clone(&registry),
                                &rows::skin_picker_labels(&localizer),
                            ),
                        )
                    }),
                }
            },
        };
        // Without the menu's texture loader the song select shows the theme's background.
        let loader_config = TextureLoaderConfig {
            max_textures: MAX_BACKGROUNDS + crate::thumbnails::MAX_HANDLES,
            request_capacity: 128,
            job_capacity: 8,
            ..TextureLoaderConfig::new(limits)
        };
        let (loader, fade) = match texture_loader(&loader_config) {
            Ok((requests, uploads)) => {
                let (picker, loader, fade) = crate::backgrounds::link(requests);
                state = state.with_backgrounds(picker);
                let cache = Dirs::detect().map(|dirs| dirs.cache());
                let loader = match crate::thumbnails::link(
                    cache,
                    theme.song_thumbnail_aspect,
                    theme.song_thumbnail_wide_aspect,
                    loader_config.image_limits(),
                ) {
                    Ok((thumbnails, bridge, worker, shown)) => {
                        state = state.with_thumbnails(thumbnails);
                        thumb_worker = Some(worker);
                        thumb_shown = Some(shown);
                        loader.with_thumbnails(bridge)
                    }
                    Err(e) => {
                        tracing::warn!("thumbnails: cannot start the thread: {e}");
                        loader
                    }
                };
                (Some(loader), Some((uploads, fade)))
            }
            Err(e) => {
                tracing::warn!("backgrounds: cannot start the texture loader: {e}");
                (None, None)
            }
        };
        let (picker, reader) = crate::details::link();
        let reader = match Dirs::detect() {
            Some(dirs) => reader.with_scores(dirs.scores()),
            None => reader,
        };
        state = state.with_details(picker);
        let (link, skin_views, thread) = crate::songs::spawn(
            settings.paths.songs.clone(),
            folders,
            scanning,
            loader,
            Some(reader),
            Some(crate::songs::StarsConfig {
                cache: Dirs::detect().map(|dirs| dirs.cache().join("stars.bin")),
                calculator: crate::stars::rosu_calculator(),
                version: slam_osu::stars::CALCULATOR_VERSION,
            }),
        )
        .map_err(|e| Failure::new("error-library").with_detail(e))?;
        state = state.with_songs(link);
        // The settings follow skin folders added or removed, the menu and a play the files
        // of the skin in use (ADR-0200).
        match crate::skin_watch::SkinWatch::spawn() {
            Ok(watch) => state = state.with_skin_watch(watch),
            Err(e) => tracing::warn!("skin watch: cannot start the thread: {e}"),
        }
        (Some(skin_views), thread, fade)
    };
    // The skin's cursor for the menus; it ends once the update side drops its link.
    let mut cursor_thread = None;
    let mut cursor_shown = None;
    let cursor_uploads = match crate::menu_cursor::spawn(&TextureLoaderConfig::new(limits)) {
        Ok((link, uploads, shown, thread)) => {
            state = state.with_skin_cursor(link);
            cursor_thread = Some(thread);
            cursor_shown = Some(shown);
            Some(uploads)
        }
        Err(e) => {
            tracing::warn!("menu cursor: cannot start the loader: {e}");
            None
        }
    };
    // The HUD layouts thread (ADR-0195); it ends once the update side drops its link.
    let layout_views = match Dirs::detect() {
        Some(dirs) => {
            let (registry, localizer) = (Arc::clone(&registry), Arc::clone(&localizer));
            let dropdown: crate::hud_layouts::worker::LayoutDropdown = Box::new(move |own| {
                let options = rows::layout_options(&localizer, own);
                DropdownView::new(Arc::clone(&registry), theme, &options)
            });
            let store = crate::hud_layouts::LayoutStore::in_data_dir(&dirs);
            state = state.with_layout_store(store.clone());
            match crate::hud_layouts::worker::LayoutsLink::spawn(store, dropdown) {
                Ok((link, views)) => {
                    state = state.with_layouts_link(link);
                    Some(views)
                }
                Err(e) => {
                    tracing::warn!("HUD layouts: cannot start the thread: {e}");
                    None
                }
            }
        }
        None => None,
    };
    // The results layouts' thread (ADR-0301), as the HUD's.
    let results_layout_views = match Dirs::detect() {
        Some(dirs) => {
            let (registry, localizer) = (Arc::clone(&registry), Arc::clone(&localizer));
            let dropdown: crate::hud_layouts::worker::LayoutDropdown = Box::new(move |own| {
                let options = rows::results_layout_options(&localizer, own);
                DropdownView::new(Arc::clone(&registry), theme, &options)
            });
            let store = crate::hud_layouts::LayoutStore::results_in_data_dir(&dirs);
            match crate::hud_layouts::worker::LayoutsLink::spawn(store.clone(), dropdown) {
                Ok((link, views)) => {
                    state = state.with_results_layouts(link, store);
                    Some(views)
                }
                Err(e) => {
                    tracing::warn!("results layouts: cannot start the thread: {e}");
                    None
                }
            }
        }
        None => None,
    };
    // The skin builder's thread (ADR-0193); it ends once the update side drops its link.
    let mut builder_thread = None;
    let mut builder_shown = None;
    let mut profile_views = None;
    let builder_uploads = {
        let (registry, localizer) = (Arc::clone(&registry), Arc::clone(&localizer));
        let dropdown: crate::skin_builder::ProfileDropdown = Box::new(move |names| {
            let options = rows::profile_options(&localizer, names);
            DropdownView::new(Arc::clone(&registry), theme, &options)
        });
        let profiles: Arc<[String]> = state.rows().profiles().into();
        match crate::skin_builder::spawn(&TextureLoaderConfig::new(limits), profiles, dropdown) {
            Ok((link, uploads, shown, views, thread)) => {
                state = state.with_builder_link(link);
                builder_thread = Some(thread);
                builder_shown = Some(shown);
                profile_views = Some(views);
                Some(uploads)
            }
            Err(e) => {
                tracing::warn!("skin builder: cannot start the loader: {e}");
                None
            }
        }
    };
    // The skin's results screen images; it ends once the update side drops its link.
    let mut ranking_thread = None;
    let mut ranking_shown = None;
    let ranking_uploads = match crate::ranking_skin::spawn(&TextureLoaderConfig::new(limits)) {
        Ok((link, uploads, shown, thread)) => {
            state = state.with_ranking_link(link);
            ranking_thread = Some(thread);
            ranking_shown = Some(shown);
            Some(uploads)
        }
        Err(e) => {
            tracing::warn!("ranking skin: cannot start the loader: {e}");
            None
        }
    };
    // The results layouts' own images (ADR-0302); it ends once the update side drops its link.
    let mut results_images_thread = None;
    let mut results_images_shown = None;
    let results_images_uploads =
        match crate::results_images::spawn(&TextureLoaderConfig::new(limits)) {
            Ok((link, uploads, shown, thread)) => {
                state = state.with_results_images(link);
                results_images_thread = Some(thread);
                results_images_shown = Some(shown);
                Some(uploads)
            }
            Err(e) => {
                tracing::warn!("results images: cannot start the loader: {e}");
                None
            }
        };
    // The settings panel's skin preview images; it ends once the update side drops its link.
    let mut preview_thread = None;
    let mut preview_shown = None;
    let guide_uploads = match crate::guide_pictures::spawn(limits) {
        Ok((link, uploads)) => {
            state.welcome.pictures = Some(link);
            Some(uploads)
        }
        Err(e) => {
            tracing::warn!("guide: no pictures: {e}");
            None
        }
    };
    let preview_uploads = match crate::skin_preview::spawn(&TextureLoaderConfig::new(limits)) {
        Ok((link, uploads, shown, thread)) => {
            state = state.with_preview_link(link);
            preview_thread = Some(thread);
            preview_shown = Some(shown);
            Some(uploads)
        }
        Err(e) => {
            tracing::warn!("skin preview: cannot start the loader: {e}");
            None
        }
    };
    // Files dropped on the window are imported on a thread of their own (ADR-0169).
    // Held until the game ends: dropping it closes the channel of a second launch (ADR-0204).
    let mut _instance_listener = None;
    match crate::import::Importer::spawn() {
        Ok(importer) => {
            let (drops, mut callback, sender) = crate::import::drop_queue_with_sender();
            // Files that a second launch hands over join the drops (the update thread polls
            // them every tick), and the window comes to the front.
            let raise = window.raise_handle();
            let picked = sender.clone();
            _instance_listener = Dirs::detect().and_then(|dirs| {
                crate::instance::Listener::start(&dirs.data, sender, move || {
                    raise.request();
                })
            });
            // Explorer starts a process per file at once: one that found no game a moment
            // ago and now finds the channel taken hands its files to the game that took it
            // and leaves, instead of a second window (ADR-0204).
            if _instance_listener.is_none()
                && !open.is_empty()
                && let Some(dirs) = Dirs::detect()
                && crate::instance::try_forward(&dirs.data, &open)
            {
                tracing::info!(
                    "instance: another game opened the channel first; handed {} file(s) to it",
                    open.len()
                );
                return Ok(());
            }
            // The layouts screen's Import picks a file, which joins the drops too.
            let picker = window.folder_dialog();
            state = state.with_layout_picker(Box::new(move || {
                let picked = picked.clone();
                picker.open_file(
                    None,
                    c"slamhud;slamresults",
                    Box::new(move |pick| match pick {
                        slam_input::FolderPick::Chosen(path) => {
                            let _ = picked.send(path);
                        }
                        slam_input::FolderPick::Cancelled => {}
                        slam_input::FolderPick::Failed(e) => {
                            tracing::warn!("HUD layouts: no file dialog: {e}");
                        }
                    }),
                );
            }));
            let (chosen_folder, folders) = std::sync::mpsc::channel();
            let folder_picker = window.folder_dialog();
            state.set_data_move(
                Box::new(move || {
                    let chosen = chosen_folder.clone();
                    folder_picker.open(
                        None,
                        Box::new(move |pick| match pick {
                            slam_input::FolderPick::Chosen(path) => {
                                let _ = chosen.send(path);
                            }
                            slam_input::FolderPick::Cancelled => {}
                            slam_input::FolderPick::Failed(e) => {
                                tracing::warn!("data folder: no folder dialog: {e}");
                            }
                        }),
                    );
                }),
                folders,
            );
            let (chosen, images) = std::sync::mpsc::channel();
            let picker = window.folder_dialog();
            let (chosen_sound, sounds) = std::sync::mpsc::channel();
            let sound_picker = window.folder_dialog();
            state = state.with_sound_picker(
                Box::new(move || {
                    let chosen = chosen_sound.clone();
                    sound_picker.open_file(
                        None,
                        c"wav;ogg;mp3",
                        Box::new(move |pick| match pick {
                            slam_input::FolderPick::Chosen(path) => {
                                let _ = chosen.send(path);
                            }
                            slam_input::FolderPick::Cancelled => {}
                            slam_input::FolderPick::Failed(e) => {
                                tracing::warn!("menu sounds: no file dialog: {e}");
                            }
                        }),
                    );
                }),
                sounds,
            );
            state = state.with_image_picker(
                Box::new(move || {
                    let chosen = chosen.clone();
                    picker.open_file(
                        None,
                        c"png;jpg;jpeg;gif",
                        Box::new(move |pick| match pick {
                            slam_input::FolderPick::Chosen(path) => {
                                let _ = chosen.send(path);
                            }
                            slam_input::FolderPick::Cancelled => {}
                            slam_input::FolderPick::Failed(e) => {
                                tracing::warn!("HUD editor: no file dialog: {e}");
                            }
                        }),
                    );
                }),
                images,
            );
            // Files from the command line wait in the queue as dropped ones (ADR-0197).
            for path in open {
                callback(path);
            }
            window.set_drop_callback(callback);
            state = state.with_imports(crate::import::Imports {
                drops,
                importer,
                replays: Dirs::detect().map(|dirs| dirs.replays()),
                hud_layouts: Dirs::detect().map(|dirs| dirs.hud_layouts()),
                results_layouts: Dirs::detect().map(|dirs| dirs.results_layouts()),
            });
        }
        Err(e) => tracing::warn!("import: cannot start the thread: {e}"),
    }
    // Looks for a newer version and downloads one when the player agrees (ADR-0185).
    if let Some(dirs) = Dirs::detect() {
        match crate::update::Updater::spawn(crate::update::Config::detect(dirs.data)) {
            Ok(updater) => state = state.with_updater(updater),
            Err(e) => tracing::warn!("update: cannot start the thread: {e}"),
        }
    }
    // Registers or removes the file associations off the update tick (ADR-0204); the thread
    // ends once the update side drops its link.
    match crate::file_assoc::FileAssocLink::spawn() {
        Ok(link) => state = state.with_file_assoc(link),
        Err(e) => tracing::warn!("file associations: cannot start the thread: {e}"),
    }
    // Joined when `run` returns, after the engine. Without the thread the settings screen
    // hides the display and resolution rows.
    let (display_views, _displays) = {
        let language = Arc::clone(&localizer);
        let (registry, localizer) = (Arc::clone(&registry), Arc::clone(&localizer));
        let make_views: crate::displays::MakeViews = Box::new(move |displays, lists| {
            Some(rows::display_views(
                &registry, theme, &localizer, displays, lists,
            ))
        });
        match crate::displays::spawn(make_views, Box::new(move || language.generation())) {
            Ok((sender, lists, views, thread)) => {
                state = state.with_displays(lists);
                window.set_displays_callback(Box::new(move |displays| {
                    // The thread outlives the window's events; a send fails only after it
                    // stopped, when nobody needs the list.
                    let _ = sender.send(displays);
                }));
                (
                    Some(ShownViews::new(views, rows::display_rows())),
                    Some(thread),
                )
            }
            Err(e) => {
                tracing::warn!("displays: cannot start the thread: {e}");
                (None, None)
            }
        }
    };
    // The play: a loader thread, scenes for the draw thread, the audio output.
    let play_loader = LoaderConfig {
        // The skin travels with each request; this is what the first one starts from.
        settings: {
            let options = live::play_options(&settings);
            PlaySettings {
                beatmap_skins: options.beatmap_skins,
                beatmap_colours: options.beatmap_colours,
                beatmap_hitsounds: options.beatmap_hitsounds,
                always_play_first_combo_break: options.always_play_first_combo_break,
                service: options.service,
                dim: options.dim,
                snaking: options.snaking(),
                hit_lighting: options.hit_lighting,
                hit_animations: options.hit_animations,
                combo_bursts: options.combo_bursts,
                key_overlay: options.key_overlay,
                hud_animations: options.hud_animations,
                cursor_trail: options.cursor_trail,
                cursor_size: options.cursor_size as f32,
                auto_cursor_size: options.auto_cursor_size,
                cursor_style: options.cursor_style,
                cursor_scheme: options.cursor_scheme,
                positional_hitsounds_level: options.positional_hitsounds_level,
                skin: options.skin,
                skin_profile: options.skin_profile,
                ..PlaySettings::default()
            }
        },
        limits,
        registry: Arc::clone(&registry),
        localizer: Arc::clone(&localizer),
        replays: Dirs::detect().map(|dirs| dirs.replays()),
        scores: Dirs::detect().map(|dirs| dirs.scores()),
        hud_layouts: Dirs::detect().map(|dirs| crate::hud_layouts::LayoutStore::in_data_dir(&dirs)),
        details: Some(state.details_sender()),
        previews: Some(state.previews_sender()),
    };
    // The layouts screen's pictures (ADR-0252); its thread ends once the update side drops
    // its link.
    let hud_pictures = match crate::hud_preview::spawn(LoaderConfig {
        replays: None,
        scores: Dirs::detect().map(|dirs| dirs.scores()),
        details: None,
        previews: None,
        ..play_loader.clone()
    }) {
        Ok((link, pictures)) => {
            state = state.with_hud_preview(link);
            Some(crate::hud_preview::Pictures::new(pictures))
        }
        Err(e) => {
            tracing::warn!("HUD previews: cannot start the thread: {e}");
            None
        }
    };
    let (loader, scene_trash, _loader) = crate::loader::spawn(play_loader)
        .map_err(|e| Failure::new("error-loader").with_detail(e))?;
    let (scene_tx, scene_rx) = rtrb::RingBuffer::<(u64, PlayScene)>::new(2);
    let (preview_tx, preview_rx) = rtrb::RingBuffer::<MissPreview>::new(2);
    // Without an output the window still opens; the song select does not play.
    // The output thread owns the output from here on and closes it when it is dropped,
    // after the engine (ADR-0089). Without the thread there is no output.
    let mut start_trouble = None;
    let opened = match open_audio(&settings.audio, None, false) {
        Ok((audio, stream)) => {
            if audio.substitute {
                start_trouble = Some((AudioTrouble::Substitute, output::Reason::NotFound));
            }
            Some((audio, Some(stream)))
        }
        // The game runs on without sound, and the output thread opens the next output the
        // player picks (ADR-0318).
        Err(e) => {
            tracing::warn!("audio: {e}");
            start_trouble = Some((AudioTrouble::NotOpened, e.reason));
            silent_audio(&settings.audio, e.reason)
                .inspect_err(|e| tracing::warn!("audio: no mixer: {e}"))
                .ok()
                .map(|audio| (audio, None))
        }
    };
    if let Some((trouble, reason)) = start_trouble {
        state.note_audio_trouble(trouble, reason);
    }
    let no_output = opened.as_ref().is_some_and(|(_, stream)| stream.is_none());
    let (audio, output, device_views, output_thread) = match opened {
        Some((audio, stream)) => {
            let opener = AppOpener {
                registry: Arc::clone(&registry),
                theme,
                localizer: Arc::clone(&localizer),
                watch: opener::Watch::default(),
            };
            match output::spawn(opener, stream, settings.audio.clone()) {
                Ok((link, views, thread)) => (Some(audio), Some(link), Some(views), Some(thread)),
                Err(e) => {
                    tracing::warn!("audio: cannot start the output thread: {e}");
                    state.note_audio_trouble(AudioTrouble::NotOpened, output::Reason::Other);
                    (None, None, None, None)
                }
            }
        }
        None => (None, None, None, None),
    };
    // The FPS counter's audio figures, fed by the update thread across output switches.
    let audio_meter = Arc::<AudioMeter>::default();
    let host = audio.map(|audio| {
        let audio_rate = audio.sample_rate;
        PlayHost {
            audio_feed: AudioFeed::new(Arc::clone(&audio_meter)),
            audio,
            output,
            requested: settings.audio.clone(),
            switching: false,
            no_output,
            retry_output: false,
            told: start_trouble,
            retired: None,
            arriving: None,
            playing_rate: None,
            music_left: None,
            track: None,
            menu_music: MenuMusic::default(),
            play_on_menu: false,
            selection: (None, 0),
            music_at: None,
            music_files: Arc::default(),
            player_ms: 0.0,
            preview_speed: None,
            ui_sounds: ui_sounds::UiSoundPlayer::new(
                audio_rate,
                Dirs::detect().map(|dirs| dirs.sounds()),
            ),
            loader,
            scenes: scene_tx,
            previews: preview_tx,
            win_key: window.win_key_block(),
            menu_shown: false,
            restarts: 0,
            practising: false,
            pending: Pending::Idle,
            game: None,
            last_play: Box::default(),
            last_until_ns: 0,
            retiring: None,
            track_reset: false,
            next_request: 0,
            play_requested: None,
            reskin: Reskin::Idle,
            points: [
                pixels_w as f32 / pixels_per_point,
                pixels_h as f32 / pixels_per_point,
            ],
            play_origin: [0.0; 2],
            input: PlayInput::new(&settings),
            localizer: Arc::clone(&localizer),
            intro_sounds: if intro_kind == IntroKind::Rifts {
                crate::menu_sounds::load_intro(settings.general.intro_voice, audio_rate).map(
                    |sample| {
                        sample
                            .inspect_err(|e| tracing::warn!("intro: no sound: {e}"))
                            .ok()
                            .flatten()
                            .map(Arc::new)
                    },
                )
            } else {
                [None, None]
            },
            intro_voices: [VoiceId::NONE; 2],
            first_track: None,
            goodbye: settings
                .general
                .intro_voice
                .then(|| crate::menu_sounds::load_goodbye(audio_rate))
                .and_then(|sample| {
                    sample
                        .inspect_err(|e| tracing::warn!("exit: no voice: {e}"))
                        .ok()
                })
                .map(Arc::new),
            pause_menu: (
                settings.gameplay.pause_menu_style,
                settings.gameplay.pause_menu_scale,
                settings.general.colour_scheme,
            ),
            effects: settings.general.effects,
            reskin_now: settings.skin.apply_in_play == crate::settings::model::ReskinTiming::Now,
            hold_ns: hold_ns(&settings),
            restart_animation: settings.gameplay.restart_animation,
            practice: settings.gameplay.practice,
            metronome: settings.metronome,
        }
    });

    let exited = Arc::new(AtomicBool::new(false));
    let scale_for_cursor = scale.clone();
    let scale_for_parallax = scale.clone();
    // The window opens on the menu: it starts at the menu's rate.
    let menu_rate = settings.frame.menu_draw.to_limiter(refresh.hz());
    let draw_rate = DrawRateControl::new();
    let update_rate = UpdateRateControl::new();
    let counters = Arc::<slam_engine::EngineCounters>::default();
    // The saver thread ends once the draw side drops its grabber.
    let (screenshots, screenshot_saver) =
        match Dirs::detect().map(|dirs| crate::screenshots::start(dirs.screenshots())) {
            Some(Ok((link, grabber, thread))) => {
                state = state.with_screenshots(link);
                (Some(grabber), Some(thread))
            }
            Some(Err(e)) => {
                tracing::warn!("screenshots: cannot start the thread: {e}");
                (None, None)
            }
            None => (None, None),
        };
    let (tour, camera) = crate::tour::Tour::from_env().unzip();
    let shell = Shell {
        state,
        tour,
        counters: Arc::clone(&counters),
        tour_events: Vec::new(),
        discord: crate::discord::Discord::spawn(),
        host,
        surface: Arc::clone(&surface_size),
        layout_size: initial_size,
        scale,
        pixels_per_point,
        exited: Arc::clone(&exited),
        close: window.defer_close(),
        leaving_since: None,
        goodbye_until: None,
        text_input: window.text_input(),
        side_filtered: Vec::with_capacity(SIDE_FILTER_CAPACITY),
        scaling: Default::default(),
        pointer: None,
        origins_moved: [false; 2],
        area_events: Vec::with_capacity(SIDE_FILTER_CAPACITY),
        play_events: Vec::with_capacity(SIDE_FILTER_CAPACITY),
        area_origin: [0.0; 2],
        play_origin: [0.0; 2],
        laid_out_for: None,
        mouse: {
            let mouse = window.mouse_settings();
            mouse.set_relative(settings.input.high_precision_mouse);
            mouse.set_sensitivity(settings.input.sensitivity);
            mouse
        },
        window: {
            let handle = window.window_settings();
            handle.set_minimise_on_focus_loss(settings.window.minimise_on_focus_loss);
            handle
        },
        window_sent: settings.window.state(),
        position_sent: settings.window.windowed_position,
        window_save_at: None,
        os_cursor: window.cursor_visibility(),
        draw_rate: draw_rate.clone(),
        rate_switch: DrawRateSwitch::new(menu_rate),
        update_rate: AppliedUpdateRate::new(update_rate.clone(), settings.frame.update_hz),
        look: super::look_fade::LookChange::new(&settings, Arc::clone(&look_taken)),
        ui_scale: ScaleMotion::new(settings.general.menu_scale),
        saver,
        language: language::AppliedLanguage::new(
            Arc::clone(&localizer),
            settings.general.language.clone(),
            language_link,
            theme,
            settings.gameplay.rules,
        ),
    };
    let draw = View {
        camera,
        screenshots,
        surface: Some(surface),
        resources: None,
        theme,
        glyphs,
        menu,
        song_select,
        results,
        settings: settings_view,
        skin_views,
        display_views,
        device_views,
        shapes: ShapeBatch::with_capacity(MAX_SHAPES),
        text: SpriteBatch::with_capacity(MAX_GLYPH_SPRITES),
        intro: intro_view,
        intro_seen: false,
        outlines: SpriteBatch::with_capacity(MAX_INTRO_OUTLINES),
        shown,
        scenes: Some(scene_rx),
        scene: None,
        previews: Some(preview_rx),
        preview: None,
        preview_still: None,
        incoming: None,
        leaving: None,
        scene_shown: false,
        scene_reveal: SceneReveal::default(),
        scene_trash: Some(scene_trash),
        surface_size,
        fps: FpsOverlay::with_view(
            FpsSource::new(
                Arc::clone(&counters),
                update_rate.clone(),
                draw_rate.clone(),
            )
            .with_input(Arc::clone(window.counters()))
            .with_audio_meter(audio_meter),
            fps_view,
        ),
        volume: volume_view,
        toast: toast_view,
        skin_osd: skin_osd_view,
        composition: slam_ui::widgets::composition::CompositionView::new(
            Arc::clone(&registry),
            theme,
        ),
        key_hints: key_hints_view,
        toolbar: toolbar_view,
        loader: loader_view,
        builder: builder_view,
        hud_layouts: hud_layouts_view,
        hud_editor: hud_editor_view,
        results_picture,
        stable_picture,
        results_sample: None,
        results_images: crate::results_images::ResultsImagesView::new(
            results_images_uploads,
            results_images_shown,
        ),
        hud_pictures,
        layout_views,
        results_layout_views,
        builder_textures: crate::skin_builder::BuilderTextures::new(builder_uploads, builder_shown),
        profile_views,
        languages: language_views,
        swap: LanguageSwap::default(),
        shown_language: localizer.language().to_string(),
        text_refresh: None,
        guide: crate::guide_pictures::PictureView::new(guide_uploads),
        look: super::look_fade::LookFade::new(Arc::clone(&look_taken)),
        backgrounds,
        thumb_shown,
        menu_cursor: crate::menu_cursor::MenuCursorView::new(
            window.pointer(),
            scale_for_cursor,
            cursor_uploads,
        )
        .with_shown_opt(cursor_shown),
        ranking: crate::ranking_skin::RankingView::new(ranking_uploads, ranking_shown),
        skin_preview: crate::skin_preview::PreviewView::new(preview_uploads, preview_shown),
        parallax: crate::parallax::Parallax::new(window.pointer(), scale_for_parallax),
        _quit: crate::bench::QuitOnDrop(window.quit_handle()),
    };
    let (mut sink, source) = event_ring(1024);
    let engine = Engine::spawn_shared(
        EngineConfig {
            update_hz: settings.frame.update_hz,
            draw: menu_rate,
            ..EngineConfig::default()
        },
        shell,
        draw,
        ShellSnapshot::default(),
        source,
        EngineShared {
            counters,
            update_rate,
            draw_rate,
        },
    )
    .map_err(|e| Failure::new("error-engine").with_detail(e))?;
    sink.set_notify(engine.waker().as_notify());

    // The update thread must not take the window's lock: a watcher closes the window
    // once the menu quits, or once an engine thread is gone (a panic, resumed by
    // `shutdown` below and shown in the error dialog, ADR-0143).
    let closed = Arc::new(AtomicBool::new(false));
    let watcher = {
        let (quit, exited, ended, closed) = (
            window.quit_handle(),
            Arc::clone(&exited),
            engine.ended(),
            Arc::clone(&closed),
        );
        std::thread::spawn(move || {
            while !closed.load(Ordering::Relaxed) {
                let quit_wanted = exited.load(Ordering::Relaxed) || ended.load(Ordering::Acquire);
                // A full event queue refuses the request: try again.
                if quit_wanted && quit.request() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        })
    };
    let mut mapper = TickMapper::new(now_ns, sdl_ticks_ns);
    let ran = window.run(&mut sink, &mut mapper);
    closed.store(true, Ordering::Relaxed);
    let _ = watcher.join();
    // Not kept waiting by a thread that may not answer.
    if window.closed_at_once() {
        window.hide();
    }

    let slam_engine::Stopped {
        update: mut shell,
        draw,
        ..
    } = engine.shutdown();
    // First of all: nothing that comes after may cost the player their changes.
    // A place the window was given just before closing waits no longer.
    if shell.window_save_at.take().is_some() {
        shell.state.save_settings();
    }
    // Neither does a volume the overlay changed before it hid (ADR-0145).
    if shell.state.take_volume_unsaved() {
        shell.state.save_settings();
    }
    // Closing the window saves, as leaving the settings screen does.
    shell.state.commit_editing();
    if let Some(mut link) = shell.saver.take() {
        let deadline = Instant::now() + Duration::from_secs(1);
        while let Some(request) = shell.state.take_save_request() {
            if let Err(request) = link.request(request) {
                shell.state.requeue_save_request(request);
                if Instant::now() >= deadline {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
    // Keep an unsent history revision (including a change on the exit tick). Queued
    // revisions finish on the saver first, so an older write cannot replace this one.
    shell.state.finish_notification_removals(0, true);
    let notification_save = shell.state.notifications.history.take_save();
    if let Some(thread) = saver_thread {
        thread.finish();
    }
    if let Some((path, bytes)) = notification_save
        && let Err(e) = crate::atomic_file::write(&path, &bytes)
    {
        tracing::warn!("{}: not saved: {e}", path.display());
    }
    // The surface goes before the window; what it ended in dissolves over the desktop.
    let mut draw = draw;
    if let Some(surface) = draw.surface.take()
        && shell.leaving_since.is_some()
    {
        surface.farewell(&mut window);
    }
    drop(draw);
    // Gone while the voice finishes and the threads end.
    window.hide();
    // The grabber went with the view: the saver finishes the PNG it writes and ends.
    if let Some(thread) = screenshot_saver {
        let _ = thread.join();
    }
    // A play still on: its sounds stop before the output closes.
    if let Some(host) = &mut shell.host
        && let Some(game) = &mut host.game
    {
        let deadline = Instant::now() + Duration::from_secs(1);
        while !game.session.stop_sounds(&mut host.audio.mixer) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    // The voice finishes its sentence.
    if let Some(until) = shell.goodbye_until
        && !window.closed_at_once()
    {
        std::thread::sleep(until.saturating_duration_since(Instant::now()));
    }
    drop(output_thread);
    // After the engine: the update thread no longer asks it for anything.
    drop(thumb_worker);
    // Dropping the update state dropped the cursor link, which ends the loader thread.
    drop(shell);
    if let Some(thread) = cursor_thread {
        let _ = thread.join();
    }
    if let Some(thread) = ranking_thread {
        let _ = thread.join();
    }
    if let Some(thread) = results_images_thread {
        let _ = thread.join();
    }
    if let Some(thread) = preview_thread {
        let _ = thread.join();
    }
    if let Some(thread) = builder_thread {
        let _ = thread.join();
    }
    drop(window);
    // An install asked for the new build to start.
    crate::update::relaunch_if_requested(crate::update::Target::detect().as_ref());
    ran.map_err(|e| Failure::new("error-window").with_detail(e))
}
