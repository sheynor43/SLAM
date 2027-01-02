//! The draw thread's side of the shell: every screen, the play and what lies over them.

use super::*;

/// Textures of the draw thread: the white square, the glyph pages and the song select's
/// backgrounds.
pub(super) const MAX_TEXTURES: usize = 16
    + MAX_BACKGROUNDS as usize
    + crate::thumbnails::MAX_HANDLES as usize
    + crate::menu_cursor::MAX_CURSOR_TEXTURES as usize
    + crate::ranking_skin::MAX_RANKING_TEXTURES as usize
    + crate::skin_preview::MAX_PREVIEW_TEXTURES as usize;

/// Rectangles of one frame: the buttons or rows of up to two layers (each a few layers deep,
/// ADR-0136), the FPS counter's
/// box, two backgrounds of each layer and the intro's
/// rifts and sparks (ADR-0256).
pub(super) const MAX_SHAPES: usize = 1024
    + 800
    + crate::play::fps::MAX_FPS_SHAPES
    + 1
    + 2 * MAX_LAYERS
    + 1
    + crate::menu_cursor::MAX_MENU_CURSOR_SHAPES
    + crate::skin_preview::MAX_PREVIEW_TRANSITION_SHAPES
    + slam_ui::results::stable::MAX_STABLE_SPRITES
    + slam_ui::results::stable::MAX_HEALTH_SEGMENTS
    + 16
    + MAX_VOLUME_SHAPES
    + slam_ui::welcome::MAX_WELCOME_SHAPES
    + 256;

/// Outlined glyphs of the startup intro's title (ADR-0114).
pub(super) const MAX_INTRO_OUTLINES: usize = 64;

/// How long the music fades at the exit (ADR-0257).
pub(super) const LEAVE_MUSIC_MS: f64 = 1_200.0;

/// Glyph sprites of one frame: the texts of up to two layers and the FPS counter.
pub(super) const MAX_GLYPH_SPRITES: usize =
    8192 + MAX_FPS_GLYPHS + MAX_VOLUME_GLYPHS + 4096 + slam_ui::welcome::MAX_WELCOME_GLYPHS;

/// The song select input of a mod hotkey.
/// The least height of a full-plate thumbnail in pixels: the plate is wide and sharp
/// enough only from here (ADR-0174).
pub(super) const FULL_THUMB_MIN_HEIGHT: u32 = 128;

pub(super) struct Resources<D: Device> {
    pub(super) device: D,
    pub(super) textures: Textures<D::Texture>,
    pub(super) renderer: SpriteRenderer<D>,
    /// Draws MSDF glyphs.
    pub(super) text_renderer: SpriteRenderer<D>,
    /// Draws outlined MSDF glyphs (ADR-0114).
    outline_renderer: SpriteRenderer<D>,
    pub(super) white: AtlasRegion,
    pub(super) flags: slam_ui::welcome::Flags,
    /// The logo's images (ADR-0186); `None` if they failed to load.
    pub(super) logo: Option<slam_ui::menu::LogoArt>,
    /// The menus' backgrounds blurred, up to two while one fades into another (ADR-0123).
    blurs: [BlurSlot<D>; 2],
    /// The last blur that failed, not tried again.
    blur_failed: Option<BlurKey>,
    glass_blurs: [BlurSlot<D>; 2],
    glass_blur_failed: Option<BlurKey>,
    /// The background blurred harder under the screen before play (ADR-0246).
    pub(super) loader_blurs: [BlurSlot<D>; 2],
    loader_blur_failed: Option<BlurKey>,
}

/// The draw thread's side. The device and its resources exist between `start` and `stop`.
pub(super) struct View<B: render::Backend> {
    /// Saves the tour's screens (`crate::tour`).
    pub(super) camera: Option<crate::tour::Camera>,
    /// Takes the frame a screenshot was asked for (ADR-0206).
    pub(super) screenshots: Option<crate::screenshots::Grabber>,
    pub(super) surface: Option<B>,
    pub(super) resources: Option<Resources<B::Device>>,
    pub(super) theme: Theme,
    pub(super) glyphs: GlyphCache,
    pub(super) menu: MenuView,
    pub(super) song_select: SongSelectView,
    pub(super) results: ResultsView,
    pub(super) settings: SettingsView,
    /// Skin dropdowns for a new songs folder (ADR-0064).
    pub(super) skin_views: Option<DropdownViews>,
    /// Display and resolution dropdowns (ADR-0072).
    pub(super) display_views: Option<ShownViews>,
    /// Output device dropdowns listed when the settings screen opens (ADR-0089).
    pub(super) device_views: Option<DropdownViews>,
    pub(super) shapes: ShapeBatch,
    pub(super) text: SpriteBatch,
    /// The startup intro's view (ADR-0256). Kept after the intro: it is small, and freeing
    /// it would allocate in a frame.
    pub(super) intro: IntroView,
    /// A snapshot with the intro has come: every start has one (ADR-0256).
    pub(super) intro_seen: bool,
    /// Outlined glyphs, drawn last with the MSDF outline shader (ADR-0114).
    pub(super) outlines: SpriteBatch,
    /// Set once a frame is shown: the intro starts then (ADR-0114).
    pub(super) shown: Arc<AtomicBool>,
    /// Scenes of plays the update thread starts, and the one shown with its GPU resources.
    pub(super) scenes: Option<rtrb::Consumer<(u64, PlayScene)>>,
    pub(super) scene: Option<(u64, PlayScene, SceneGpu<B::Device>)>,
    /// The miss browser's previews the update thread passes on, and the one held
    /// (ADR-0249).
    pub(super) previews: Option<rtrb::Consumer<MissPreview>>,
    pub(super) preview: Option<HeldPreview<B::Device>>,
    pub(super) preview_still: StillPicture<B::Device>,
    /// A shown play's new look (ADR-0202) loading behind `scene`, with when it came: it
    /// takes over once its images and glyphs are in, so the play never shows a scene
    /// without textures.
    pub(super) incoming: Option<(u64, PlayScene, SceneGpu<B::Device>, u64)>,
    /// The look the new one took the place of, fading over it.
    pub(super) leaving: Option<LeavingLook<B::Device>>,
    /// `scene` was on a layer: a snapshot without it now means it went (the scene arrives
    /// before the snapshot that shows it).
    pub(super) scene_shown: bool,
    /// When `scene` came and, once its images and glyphs are in (or it waited
    /// [`SCENE_MAX_WAIT_NS`]), when it was first shown: until then it loads unseen, so a
    /// play never opens on the default skin (ADR-0246).
    pub(super) scene_reveal: SceneReveal,
    /// Takes scenes no longer shown, to free them off this thread.
    pub(super) scene_trash: Option<SceneTrash>,
    /// Read by the update thread for the layout.
    pub(super) surface_size: Arc<AtomicU64>,
    /// The FPS counter over every screen (ADR-0060).
    pub(super) fps: FpsOverlay,
    /// The volume overlay over every screen (ADR-0145).
    pub(super) volume: VolumeView,
    /// The replay toast over every screen (ADR-0154).
    pub(super) toast: slam_ui::toast::ToastView,
    /// The window of a skin change.
    pub(super) skin_osd: slam_ui::skin_osd::SkinOsdView,
    /// An input method's composition at the caret (ADR-0315).
    pub(super) composition: slam_ui::widgets::composition::CompositionView,
    /// The line of key hints.
    pub(super) key_hints: slam_ui::key_hints::KeyHintsView,
    /// The menus' toolbar (ADR-0168).
    pub(super) toolbar: slam_ui::toolbar::ToolbarView,
    /// The screen before play (ADR-0190).
    pub(super) loader: slam_ui::player_loader::PlayerLoaderView,
    /// The skin builder (ADR-0193), its previews' textures and the profile row's dropdowns.
    pub(super) builder: slam_ui::skin_builder::SkinBuilderView,
    /// The HUD layouts screen (ADR-0195) and the layout row's dropdowns.
    pub(super) hud_layouts: slam_ui::hud_screen::HudScreenView,
    /// The HUD layout editor (ADR-0252).
    pub(super) hud_editor: slam_ui::hud_editor::EditorView,
    /// The results layouts' pictures and the play they show (ADR-0301).
    pub(super) results_picture: Box<slam_ui::results::picture::BoardPicture>,
    pub(super) results_sample: Option<Box<slam_ui::results::picture::Sample>>,
    pub(super) stable_picture: Box<slam_ui::results::picture::StablePicture>,
    /// The results layouts' own images (ADR-0302).
    pub(super) results_images: crate::results_images::ResultsImagesView,
    /// The layouts' pictures (ADR-0252); `None` when their thread did not start.
    pub(super) hud_pictures: Option<crate::hud_preview::Pictures<B::Device>>,
    pub(super) layout_views: Option<DropdownViews>,
    /// The results layout row's dropdowns, built on the results layouts' thread (ADR-0301).
    pub(super) results_layout_views: Option<DropdownViews>,
    pub(super) builder_textures: crate::skin_builder::BuilderTextures,
    pub(super) profile_views: Option<DropdownViews>,
    /// Views laid out in a language switched to (ADR-0091).
    pub(super) languages: Option<LanguageViews>,
    /// Prepared interface views waiting for their matching layout generation.
    pub(super) swap: LanguageSwap<Box<language::InterfaceViews>>,
    /// The language the views on show were laid out in (ADR-0210).
    pub(super) shown_language: String,
    /// The welcome window's pictures (ADR-0269).
    pub(super) guide: crate::guide_pictures::PictureView,
    /// The picture of the screen that fades over a new look (ADR-0271).
    pub(super) look: super::look_fade::LookFade<B::Device>,
    /// When the texts of a new language started fading in and for how long (ADR-0210).
    pub(super) text_refresh: Option<(u64, u64)>,
    /// The menu's texture loader and the song select's background (ADR-0066).
    pub(super) backgrounds: Option<(TextureUploads, BackgroundFade)>,
    /// Tells the update thread which snapshot was drawn (ADR-0127).
    pub(super) thumb_shown: Option<crate::thumbnails::ThumbShown>,
    /// The menu cursor over everything (ADR-0124).
    pub(super) menu_cursor: crate::menu_cursor::MenuCursorView,
    /// The skin's results screen images (ADR-0158).
    pub(super) ranking: crate::ranking_skin::RankingView,
    /// The settings panel's skin preview strip (ADR-0210).
    pub(super) skin_preview: crate::skin_preview::PreviewView,
    /// The pointer's smoothed place for the parallax (ADR-0132).
    pub(super) parallax: crate::parallax::Parallax,
    pub(super) _quit: crate::bench::QuitOnDrop,
}

/// Where the key hints go on the screen on top, and whether they are centred there: at the
/// bottom of the main menu between its tile of links and as far from the other edge, and in
/// the free part of the footer of the song select and of the results. `None` without a line.
pub(super) fn hint_room(
    snapshot: &ShellSnapshot,
    theme: &Theme,
    width: f32,
    height: f32,
) -> Option<(slam_ui::menu::Rect, bool)> {
    use slam_ui::key_hints::HintContext;
    let context = snapshot.hints.context?;
    let top = &snapshot.layers.iter().flatten().last()?.view;
    match (context, top) {
        (HintContext::MenuClosed { .. } | HintContext::MenuOpen, ScreenView::Menu(menu)) => {
            let layout = slam_ui::menu::MenuLayout::new(width, height, theme);
            Some((layout.hint_room(menu.links.is_some()), true))
        }
        (HintContext::SongSelect | HintContext::SongSearch, ScreenView::SongSelect(screen)) => {
            Some((screen.footer_room(width, height, theme), false))
        }
        (HintContext::Results | HintContext::ResultsMisses, ScreenView::Results(_))
            if !snapshot.ranking.stable() =>
        {
            let board = match &snapshot.results_section {
                Some(section) => slam_ui::results::parts::BoardLayout::from_section(
                    section, width, height, theme,
                ),
                None => slam_ui::results::board::BoardLayout::new(width, height, theme),
            };
            Some((board.bar_room(), false))
        }
        _ => None,
    }
}

/// Whether a layer of `snapshot` shows the play `id`.
pub(super) fn scene_on_layers(snapshot: &ShellSnapshot, id: u64) -> bool {
    snapshot
        .layers
        .iter()
        .flatten()
        .any(|layer| matches!(layer.view, ScreenView::Play(shown) if shown == id))
}

/// Whether the results on a layer of `snapshot` have their miss browser open.
pub(super) fn browser_open(snapshot: &ShellSnapshot) -> bool {
    snapshot.layers.iter().flatten().any(
        |layer| matches!(&layer.view, ScreenView::Results(results) if results.browser.is_some()),
    )
}

/// The miss preview the results on a layer of `snapshot` show, where it is at `now_ns`
/// (ms from the miss) and how close (ADR-0249).
pub(super) fn shown_preview(
    snapshot: &ShellSnapshot,
    now_ns: u64,
) -> Option<(u64, f64, slam_ui::results::preview::Zoom)> {
    snapshot
        .layers
        .iter()
        .flatten()
        .find_map(|layer| match &layer.view {
            ScreenView::Results(results) => {
                let browser = results.browser.as_ref()?;
                Some((
                    browser.source.ready()?,
                    browser.preview_at(now_ns)?,
                    browser.zoom,
                ))
            }
            _ => None,
        })
}

impl<B: render::Backend> Draw<ShellSnapshot> for View<B> {
    fn start(&mut self) {
        // The window thread made the surface and a device on it (ADR-0018, ADR-0080);
        // failing now is a driver fault the shell does not recover from.
        let surface = self.surface.take().expect("surface is set before start");
        let mut device = surface.create_device().expect("render device");
        crate::feedback::set_driver(format!("{}, {}", B::NAME, B::driver_info(&device)));
        let renderer = SpriteRenderer::with_layout(
            &mut device,
            DEFAULT_SLOTS,
            &shaders::UI_SHAPE,
            SHAPE_LAYOUT,
        )
        .expect("renderer");
        let text_renderer = SpriteRenderer::with_shader(&mut device, DEFAULT_SLOTS, &shaders::MSDF)
            .expect("text renderer");
        let outline_renderer =
            SpriteRenderer::with_shader(&mut device, DEFAULT_SLOTS, &shaders::MSDF_OUTLINE)
                .expect("outline renderer");
        let mut textures = Textures::with_capacity(MAX_TEXTURES);
        let (white, flags) =
            crate::ui_atlas::upload(&mut device, &mut textures).expect("white square");
        let logo = crate::logo_art::upload(&mut device, &mut textures).map(|(_, art)| art);
        // Glyphs are made before the first frame: a glyph takes several frames to appear.
        let deadline = Instant::now() + GLYPH_WARM_TIMEOUT;
        while self.request_glyphs() > 0 && Instant::now() < deadline {
            self.glyphs.process(&mut device, &mut textures);
            std::thread::sleep(Duration::from_millis(1));
        }
        let blur_slot = |device: &mut B::Device| BlurSlot {
            blur: Blur::new(device).expect("blur"),
            image: None,
            window: Extent::new(0, 0),
            radius: 0.0,
        };
        let blurs = [blur_slot(&mut device), blur_slot(&mut device)];
        let glass_blurs = [blur_slot(&mut device), blur_slot(&mut device)];
        let loader_blurs = [blur_slot(&mut device), blur_slot(&mut device)];
        self.resources = Some(Resources {
            device,
            textures,
            renderer,
            text_renderer,
            outline_renderer,
            white,
            flags,
            logo,
            blurs,
            blur_failed: None,
            glass_blurs,
            glass_blur_failed: None,
            loader_blurs,
            loader_blur_failed: None,
        });
    }

    fn set_vertical_sync(&mut self, on: bool) {
        let r = self.resources.as_mut().expect("started");
        if let Err(e) = r.device.set_vertical_sync(on) {
            tracing::warn!("vertical sync cannot be set to {on}: {e}");
        }
    }

    fn frame(&mut self, info: &FrameInfo, snapshot: &ShellSnapshot) {
        let r = self.resources.as_mut().expect("started");
        let mut layer_views = snapshot.layers.iter().flatten().map(|layer| &layer.view);
        let gameplay = layer_views
            .clone()
            .next_back()
            .is_some_and(|view| matches!(view, ScreenView::Play(_)));
        // Black with a play on any layer, as lazer's renderer clears: a fully dimmed
        // background is not drawn (`BackgroundView::push`) and shows as this.
        let clear = if layer_views.any(|view| matches!(view, ScreenView::Play(_))) {
            Color::BLACK
        } else {
            self.theme.background
        };
        // Until the update thread's first snapshot there is nothing to show, and it must not
        // cover the desktop (ADR-0256).
        self.intro_seen |= snapshot.intro.is_some();
        if !self.intro_seen {
            return;
        }
        // Before the frame: it may go to another surface (ADR-0256).
        let opaque = snapshot.intro.is_none_or(|intro| intro.is_opaque());
        let over_desktop = B::cover(&mut r.device, opaque, info.wait.woke_ns) && !opaque;
        r.device.set_surface_area(None);
        let window = r.device.begin_frame(clear);
        // Everything goes into its area of the window (ADR-0261).
        let everything = snapshot
            .scaling
            .area(crate::settings::ScalingMode::Everything, window);
        let scaled_play = snapshot
            .scaling
            .area(crate::settings::ScalingMode::Gameplay, window);
        let size = everything.map_or(window, |area| Extent::new(area.width, area.height));
        r.device.set_surface_area(everything);
        self.menu_cursor
            .set_origin(everything.map_or([0.0; 2], |area| [area.x as f32, area.y as f32]));
        if let Some(scenes) = &mut self.scenes
            && let Ok((id, mut scene)) = scenes.pop()
        {
            // A play's new look (ADR-0096) is shown as its old scene was: if the play has
            // gone meanwhile, it goes at once instead of waiting for the next play.
            let shown = self.scene_shown && self.scene.as_ref().is_some_and(|(old, ..)| *old == id);
            // The glyphs come in over the first frames; the lead-in runs meanwhile.
            let gpu = scene.start(&mut r.device, Duration::ZERO, None);
            if shown {
                // The shown play's new look loads behind the old one (ADR-0202); a newer
                // one replaces one still loading.
                retire_incoming(&mut self.incoming, &mut self.scene_trash, &mut r.device);
                self.incoming = Some((id, scene, gpu, info.wait.woke_ns));
            } else {
                retire_incoming(&mut self.incoming, &mut self.scene_trash, &mut r.device);
                retire(&mut self.scene, &mut self.scene_trash, &mut r.device);
                self.scene = Some((id, scene, gpu));
                self.scene_shown = false;
                self.scene_reveal = SceneReveal::arrived(info.wait.woke_ns);
            }
        }
        if let Some((_, scene, gpu)) = &mut self.scene
            && self.scene_reveal.shown_ns.is_none()
        {
            scene.load(gpu, &mut r.device);
            self.scene_reveal.settle(scene.loaded(), info.wait.woke_ns);
        }
        // How big the play shows: its pictures are as big.
        let play_size = scaled_play.map_or(size, |area| Extent::new(area.width, area.height));
        if let Some((id, scene, gpu, since)) = &mut self.incoming {
            scene.load(gpu, &mut r.device);
            let current = self.scene.as_ref().is_some_and(|(old, ..)| old == id);
            let waited = info.wait.woke_ns.saturating_sub(*since) >= INCOMING_MAX_WAIT_NS;
            if !current {
                // The play went while its new look loaded: it goes too, now.
                retire_incoming(&mut self.incoming, &mut self.scene_trash, &mut r.device);
            } else if scene.loaded() || waited {
                // The old look fades over the new one while the play goes on; without a
                // picture to draw it into (or with the animations off) it goes at once.
                retire_look(&mut self.leaving, &mut self.scene_trash, &mut r.device);
                if self.theme.transition_ns(LOOK_FADE_NS) > 0
                    && snapshot.play_exit <= 0.0
                    && !play_size.is_empty()
                    && let Ok(target) =
                        r.device
                            .create_render_target(&slam_render::RenderTargetDesc {
                                size: play_size,
                                format: TextureFormat::Rgba8,
                            })
                    && let Some((id, scene, gpu)) = self.scene.take()
                {
                    self.leaving = Some(LeavingLook {
                        id,
                        scene,
                        gpu,
                        target,
                        size: play_size,
                        since_ns: info.wait.woke_ns,
                    });
                }
                retire(&mut self.scene, &mut self.scene_trash, &mut r.device);
                self.scene = self
                    .incoming
                    .take()
                    .map(|(id, scene, gpu, _)| (id, scene, gpu));
                // `scene_shown` stays: the play is shown, now with its new look.
            }
        }
        if let Some((id, _, _)) = &self.scene {
            match (scene_on_layers(snapshot, *id), self.scene_shown) {
                (true, _) => self.scene_shown = true,
                (false, true) => {
                    retire(&mut self.scene, &mut self.scene_trash, &mut r.device);
                    self.scene_shown = false;
                }
                (false, false) => {}
            }
        }
        if let Some(look) = &mut self.leaving {
            // The player leaving has the play's own way out, which the still menu of the
            // old look would cover.
            let gone = look.alpha(info.wait.woke_ns, &self.theme) <= 0.0
                || snapshot.play_exit > 0.0
                || look.size != play_size
                || !scene_on_layers(snapshot, look.id);
            if gone {
                retire_look(&mut self.leaving, &mut self.scene_trash, &mut r.device);
            } else {
                look.scene.draw_into(
                    &mut look.gpu,
                    &mut r.device,
                    &look.target,
                    play_size,
                    info.wait.woke_ns,
                    &snapshot.play,
                );
            }
        }
        if let Some(previews) = &mut self.previews
            && let Ok(MissPreview {
                id,
                mut scene,
                frames,
            }) = previews.pop()
        {
            retire_preview(
                &mut self.preview,
                &mut self.preview_still,
                true,
                &mut self.scene_trash,
                &mut r.device,
            );
            let gpu = scene.start(&mut r.device, Duration::ZERO, None);
            self.preview = Some(HeldPreview {
                id,
                scene,
                gpu,
                frames,
                target: None,
                snapshot: Box::default(),
                arrived_ns: info.wait.woke_ns,
                loaded: false,
                shown: false,
                last_at: f64::NEG_INFINITY,
                rewinds: 0,
                drawn: false,
            });
        }
        let shown = shown_preview(snapshot, info.wait.woke_ns);
        if let Some(held) = &mut self.preview {
            let on_show = shown.is_some_and(|(id, ..)| id == held.id);
            held.shown |= on_show;
            // Another preview shows, or this one showed and went, or it never came to show.
            let other = shown.is_some_and(|(id, ..)| id != held.id);
            let gone = held.shown && !on_show;
            let unwanted = !held.shown
                && info.wait.woke_ns.saturating_sub(held.arrived_ns) >= 2 * SCENE_MAX_WAIT_NS;
            if other || gone || unwanted {
                retire_preview(
                    &mut self.preview,
                    &mut self.preview_still,
                    true,
                    &mut self.scene_trash,
                    &mut r.device,
                );
            }
        }
        // The browser closed: the last picture is not wanted any more.
        if !browser_open(snapshot)
            && let Some((still, _)) = self.preview_still.take()
        {
            r.device.destroy_render_target(still);
        }
        if let (Some(held), Some((id, at, zoom))) = (&mut self.preview, shown)
            && held.id == id
        {
            let field = self
                .results
                .preview_frame(size.width as f32, size.height as f32);
            let want = Extent::new(
                field.width.round().max(0.0) as u32,
                field.height.round().max(0.0) as u32,
            );
            if held.target.as_ref().is_none_or(|(_, has)| *has != want) {
                if let Some((target, _)) = held.target.take() {
                    r.device.destroy_render_target(target);
                }
                if !want.is_empty()
                    && let Ok(target) =
                        r.device
                            .create_render_target(&slam_render::RenderTargetDesc {
                                size: want,
                                format: TextureFormat::Rgba8,
                            })
                {
                    held.target = Some((target, want));
                }
            }
            if !held.loaded {
                held.scene.load(&mut held.gpu, &mut r.device);
                held.loaded = held.scene.loaded()
                    || info.wait.woke_ns.saturating_sub(held.arrived_ns) >= SCENE_MAX_WAIT_NS;
            }
            let background = Color::rgb(0.047, 0.035, 0.063);
            if let Some((target, _)) = &held.target
                && !held.loaded
            {
                r.device.begin_pass(Some(target), Some(background));
                r.device.begin_pass(None, None);
            } else if let Some((target, extent)) = &held.target
                && let Some(now_ns) = held.frames.write(at, &mut held.snapshot)
            {
                if at < held.last_at {
                    held.rewinds = held.rewinds.wrapping_add(1);
                }
                held.last_at = at;
                held.snapshot.restarts = held.snapshot.restarts.wrapping_add(held.rewinds);
                let (origin, scale) = zoom.fit(extent.width as f32, extent.height as f32);
                held.scene.draw_preview(
                    &mut held.gpu,
                    &mut r.device,
                    target,
                    *extent,
                    origin,
                    scale,
                    now_ns,
                    &held.snapshot,
                    background,
                );
                held.drawn = true;
            }
        }
        if let Some(pictures) = &mut self.hud_pictures {
            let (width, height) = (size.width as f32, size.height as f32);
            let whole = |[w, h]: [f32; 2]| {
                Extent::new(w.round().max(0.0) as u32, h.round().max(0.0) as u32)
            };
            let views = || snapshot.layers.iter().flatten().map(|layer| &layer.view);
            let frame = views().find_map(|view| match view {
                ScreenView::HudLayouts(frame) => Some(frame),
                _ => None,
            });
            // The editor's canvas goes before the picture of the layouts screen under it.
            let edited = views().find_map(|view| match view {
                ScreenView::HudEditor { places, at_ms, .. } => Some((places.as_deref(), *at_ms)),
                _ => None,
            });
            let canvas = self.hud_editor.canvas().or(self.hud_layouts.picture_rect());
            let edited = edited.map(|(places, at_ms)| crate::hud_preview::Wanted {
                selected: crate::hud_preview::ONLY,
                instead: frame.map_or(0, |frame| frame.selected()),
                at_ms,
                music: snapshot.preview_music,
                component: self
                    .hud_editor
                    .component()
                    .map(|(size, behind)| (whole(size), behind)),
                places,
                picture: whole(canvas.map_or([0.0; 2], |r| [r.width, r.height])),
                thumb: Extent::new(0, 0),
            });
            let wanted = frame.map(|frame| {
                let picture = self.hud_layouts.picture_rect();
                crate::hud_preview::Wanted {
                    selected: frame.selected(),
                    instead: 0,
                    at_ms: None,
                    music: snapshot.preview_music,
                    component: None,
                    places: None,
                    picture: whole(picture.map_or([0.0; 2], |r| [r.width, r.height])),
                    thumb: whole(slam_ui::hud_screen::thumb_size(width, height, &self.theme)),
                }
            });
            let built = views().find_map(|view| match view {
                ScreenView::SkinBuilder { frame, .. } => Some(frame),
                _ => None,
            });
            let built = built.map(|frame| {
                let picture = slam_ui::skin_builder::SkinBuilderView::picture_rect(
                    width,
                    height,
                    &self.theme,
                );
                let whole_skin = frame.mode == slam_ui::skin_builder::PreviewMode::Whole;
                crate::hud_preview::Wanted {
                    selected: usize::from(whole_skin),
                    instead: 0,
                    at_ms: None,
                    music: snapshot.preview_music,
                    component: None,
                    places: None,
                    picture: whole([picture.width, picture.height]),
                    thumb: Extent::new(16, 9),
                }
            });
            let wanted = edited.or(wanted).or(built);
            pictures.frame(&mut r.device, wanted, info.wait.woke_ns);
        }
        self.surface_size
            .store(pack_size(window.width, window.height), Ordering::Relaxed);
        if let Some(views) = &mut self.skin_views
            && let Some(mut view) = views.take()
        {
            // Its glyphs are requested as it is drawn, like every text's.
            self.settings.swap_dropdown(rows::skin_row(), &mut view);
            views.give_back(view);
        }
        if let Some(views) = &mut self.device_views
            && let Some(mut view) = views.take()
        {
            self.settings.swap_dropdown(rows::device_row(), &mut view);
            views.give_back(view);
        }
        if let Some(views) = &mut self.display_views {
            views.receive();
        }
        let arrived = self.languages.as_mut().and_then(LanguageViews::take);
        if let Some(older) = self.swap.receive(snapshot.language_switch, arrived)
            && let Some(languages) = &mut self.languages
        {
            languages.give_back(older);
        }
        if let Some(mut views) = self.swap.take(|views| {
            glyphs_pending(
                &mut self.glyphs,
                &views.menu,
                &views.song_select,
                &views.results,
                &views.settings,
                |glyphs| views.fps.request_glyphs(glyphs),
                &views.volume,
                &views.toast,
                &views.toolbar,
            ) == 0
        }) && let Some(languages) = &mut self.languages
        {
            language::carry_dropdowns(
                &mut self.settings,
                &mut views.settings,
                &[rows::skin_row(), rows::device_row()],
            );
            if let Some(shown) = &mut self.display_views {
                shown.move_screen(&mut self.settings, &mut views.settings);
            }
            std::mem::swap(&mut self.menu, &mut views.menu);
            views.song_select.carry_motion(&mut self.song_select);
            std::mem::swap(&mut self.song_select, &mut views.song_select);
            std::mem::swap(&mut self.results, &mut views.results);
            views.settings.carry_motion(&mut self.settings);
            views.volume.carry_motion(&self.volume);
            views.toolbar.carry_motion(&self.toolbar);
            std::mem::swap(&mut self.settings, &mut views.settings);
            self.fps.swap_view(&mut views.fps);
            std::mem::swap(&mut self.volume, &mut views.volume);
            std::mem::swap(&mut self.toast, &mut views.toast);
            std::mem::swap(&mut self.skin_osd, &mut views.skin_osd);
            std::mem::swap(&mut self.key_hints, &mut views.key_hints);
            std::mem::swap(&mut self.toolbar, &mut views.toolbar);
            std::mem::swap(&mut self.loader, &mut views.loader);
            std::mem::swap(&mut self.builder, &mut views.builder);
            std::mem::swap(&mut self.hud_layouts, &mut views.hud_layouts);
            std::mem::swap(&mut self.hud_editor, &mut views.hud_editor);
            std::mem::swap(&mut self.results_picture, &mut views.results_picture);
            std::mem::swap(&mut self.stable_picture, &mut views.stable_picture);
            self.theme = views.theme;
            self.composition.set_theme(&self.theme);
            if views.language != self.shown_language {
                // Instead of the curtain, the texts fade in again in the new language
                // (ADR-0210). Swapped rather than copied: no allocation here.
                std::mem::swap(&mut self.shown_language, &mut views.language);
                let length = self.theme.transition_ns(Theme::ns(TEXT_REFRESH_MS));
                // Under the picture of the old ones they are there at once (ADR-0271).
                self.text_refresh =
                    (length > 0 && !self.look.shows()).then_some((info.wait.woke_ns, length));
            }
            languages.give_back(views);
        }
        // Not in a part of the window (ADR-0261), nor with a play: its scene draws itself.
        let can_fade = everything.is_none()
            && !window.is_empty()
            && !over_desktop
            && !snapshot
                .layers
                .iter()
                .flatten()
                .any(|layer| matches!(layer.view, ScreenView::Play(_)));
        self.look.follow(
            &mut r.device,
            snapshot.look_still,
            can_fade,
            window,
            snapshot.language_switch,
            self.swap.shown(),
            info.wait.woke_ns,
            &self.theme,
        );
        // After a swap too: views made for an older scale catch up here.
        // Each view lays its texts out again at its next push, as after a resize (ADR-0230);
        // 0 is a slot no tick has filled yet.
        if snapshot.ui_scale > 0.0 && self.theme.set_ui_scale(snapshot.ui_scale) {
            let ui_scale = self.theme.ui_scale;
            self.menu.set_ui_scale(ui_scale);
            self.song_select.set_ui_scale(ui_scale);
            self.results.set_ui_scale(ui_scale);
            self.settings.set_ui_scale(ui_scale);
            self.volume.set_ui_scale(ui_scale);
            self.toast.set_ui_scale(ui_scale);
            self.skin_osd.set_ui_scale(ui_scale);
            self.composition.set_theme(&self.theme);
            self.key_hints.set_ui_scale(ui_scale);
            self.toolbar.set_ui_scale(ui_scale);
            self.loader.set_ui_scale(ui_scale);
            self.builder.set_ui_scale(ui_scale);
            self.hud_layouts.set_ui_scale(ui_scale);
            self.hud_editor.set_ui_scale(ui_scale);
            self.results_picture.set_ui_scale(ui_scale);
            self.stable_picture.view_mut().set_ui_scale(ui_scale);
        }
        self.glyphs.process(&mut r.device, &mut r.textures);
        self.menu_cursor.process(&mut r.device, &mut r.textures);
        self.ranking.process(&mut r.device, &mut r.textures);
        self.ranking.acknowledge(snapshot.ranking_seq);
        self.results_images.process(&mut r.device, &mut r.textures);
        self.results_images.acknowledge(snapshot.results_images_seq);
        self.skin_preview.process(&mut r.device, &mut r.textures);
        self.guide.process(&mut r.device, &mut r.textures);
        self.skin_preview.advance(
            info.wait.woke_ns,
            snapshot.skin_preview_seq,
            snapshot.skin_preview,
            &self.theme,
        );
        self.builder_textures
            .process(&mut r.device, &mut r.textures);
        if let Some(views) = &mut self.profile_views
            && let Some(mut view) = views.take()
        {
            self.settings.swap_dropdown(rows::profile_row(), &mut view);
            views.give_back(view);
        }
        if let Some(views) = &mut self.layout_views
            && let Some(mut view) = views.take()
        {
            self.settings.swap_dropdown(rows::layout_row(), &mut view);
            views.give_back(view);
        }
        if let Some(views) = &mut self.results_layout_views
            && let Some(mut view) = views.take()
        {
            self.settings
                .swap_dropdown(rows::results_layout_row(), &mut view);
            views.give_back(view);
        }
        // On every screen: releases queued during a play would otherwise fill the queue.
        if let Some(shown) = &self.thumb_shown {
            shown.set(snapshot.thumbnails.seq);
        }
        let glass_mix = self.toolbar.glass_mix(info.wait.woke_ns);
        let glass_height = toolbar_glass_height(
            &self.theme,
            &snapshot.toolbar,
            size.height as f32,
            glass_mix,
        );
        let scale = self.theme.scale(size.height as f32);
        let blur_radius = self.theme.background_blur
            * scale
            * if snapshot.notifications.is_some() {
                1.5
            } else {
                1.0
            };
        let glass_radius = self.theme.toolbar_blur_radius * snapshot.toolbar.blur * scale;
        let glass_separate = glass_height > 0 && glass_radius != blur_radius;
        // The screen before play blurs the background harder (`loader.png`, ADR-0246);
        // stable's leaves it sharp (ADR-0320).
        let loader_radius = self.theme.loader_blur * scale;
        let loader_shown = snapshot
            .layers
            .iter()
            .flatten()
            .any(|layer| matches!(&layer.view, ScreenView::Loader(frame) if !frame.stable));
        if let Some((uploads, fade)) = &mut self.backgrounds {
            uploads.process(&mut r.device, &mut r.textures);
            fade.set_dim(snapshot.background_dim);
            fade.set_instant(snapshot.intro.is_some_and(|intro| intro.elapsed_ns == 0));
            fade.advance(snapshot.background, info.wait.woke_ns, |h| uploads.get(h));
            // Only where a background shows, and not in a minimised window.
            let shows_background = snapshot
                .layers
                .iter()
                .flatten()
                .any(|layer| match layer.view {
                    ScreenView::Menu(_) => snapshot.menu_background,
                    ScreenView::SongSelect(_) | ScreenView::Loader(_) => true,
                    _ => false,
                });
            let around = (everything.is_some() || scaled_play.is_some())
                && snapshot.scaling.background
                && loader_radius > 0.0;
            if (shows_background || around) && size.width > 0 && size.height > 0 {
                let visible = fade.visible(info.wait.woke_ns);
                if blur_radius > 0.0 {
                    blur_backgrounds(
                        &mut r.device,
                        &r.textures,
                        &mut r.blurs,
                        &mut r.blur_failed,
                        uploads,
                        visible,
                        size,
                        blur_radius,
                    );
                }
                if (loader_shown || around) && loader_radius > 0.0 {
                    blur_backgrounds(
                        &mut r.device,
                        &r.textures,
                        &mut r.loader_blurs,
                        &mut r.loader_blur_failed,
                        uploads,
                        visible,
                        size,
                        loader_radius,
                    );
                }
                if glass_separate && glass_radius > 0.0 {
                    blur_backgrounds(
                        &mut r.device,
                        &r.textures,
                        &mut r.glass_blurs,
                        &mut r.glass_blur_failed,
                        uploads,
                        visible,
                        size,
                        glass_radius,
                    );
                }
            }
        }
        let effects = self.theme.effects;
        let in_place = |region, image| {
            blurred_region(region, image, &r.blurs, BLUR_TEXTURES, size, blur_radius)
        };
        // The main menu's background drifts in and back out (ADR-0123).
        let zoom = if effects {
            let t =
                info.wait.woke_ns as f64 / 1e9 / f64::from(self.theme.background_motion_seconds);
            1.0 + self.theme.background_motion
                * 0.5
                * (1.0 - (t * std::f64::consts::TAU).cos()) as f32
        } else {
            1.0
        };
        let (width, height) = (size.width as f32, size.height as f32);
        self.fps
            .frame(info.wait.woke_ns, width, height, snapshot.fps, gameplay);
        self.shapes.clear();
        self.text.clear();
        self.outlines.clear();
        // What is around everything, under it: black or the background, for the whole window.
        // Not while the intro is over the desktop: that is around it then (ADR-0256).
        if everything.is_some() && !over_desktop {
            push_around(
                &mut self.shapes,
                &mut self.backgrounds,
                snapshot,
                r,
                window,
                size,
                loader_radius,
                info.wait.woke_ns,
            );
        }
        let around_end = self.shapes.len() as u32;
        // Where the play is on the window, and how big.
        let play_place = scaled_play.map_or(([0.0; 2], [width, height]), |area| {
            (
                [area.x as f32, area.y as f32],
                [area.width as f32, area.height as f32],
            )
        });
        // Where the shapes around a scaled play end.
        let mut play_around: Option<u32> = None;
        // The menus' parallax: the pointer's smoothed place and the shifts it makes
        // (ADR-0132). Not in a play, a pause or the results.
        let pointer = self.parallax.update(
            info.wait.woke_ns,
            [width, height],
            self.theme.parallax_half_life,
        );
        let strength = snapshot.parallax;
        // The background follows the screens aside under the settings panel (ADR-0180).
        let background_map = crate::parallax::aside_map(snapshot.aside * width, [width, height])
            .then_after(&crate::parallax::layer_map(
                pointer,
                [width, height],
                self.theme.parallax_background,
                strength,
                true,
            ));
        let menu_map = crate::parallax::layer_map(
            pointer,
            [width, height],
            self.theme.parallax_menu,
            strength,
            false,
        );
        // The sheens sweep and the glows pulse with the frame's time (ADR-0123), wrapped in
        // f64 before it narrows to f32.
        let cycles = (info.wait.woke_ns as f64 / 1e9 * f64::from(self.theme.effect_speed))
            .rem_euclid(1024.0);
        self.shapes.set_drift(cycles as f32);
        self.menu.set_logo_hidden(
            snapshot.intro.is_some_and(|i| i.hides_menu_logo()) || snapshot.logo_flight.is_some(),
        );
        // Where each layer's sprites end: layers are drawn one after another, shapes then
        // text, so a screen coming in covers the text of the one leaving.
        // The song list's thumbnails that are uploaded (ADR-0127).
        let mut thumb_rows: [Option<RowThumb>; MAX_VISIBLE_ROWS] = [None; MAX_VISIBLE_ROWS];
        if let Some((uploads, _)) = &self.backgrounds {
            for (slot, handle) in thumb_rows.iter_mut().zip(snapshot.thumbnails.handles) {
                if let Some(handle) = handle
                    && let TextureState::Ready(region) = uploads.get(handle)
                {
                    *slot = Some(RowThumb { handle, region });
                }
            }
        }
        // The screens' layers and the settings panel's.
        // Six a screen, the key hints, the flying logo, the toolbar's two, the notification
        // centre and the settings panel's, the welcome window.
        const DRAW_LAYERS: usize =
            6 * MAX_LAYERS + 1 + 1 + 2 + 2 + 1 + crate::panel_layers::PANEL_LAYER_COUNT;
        let mut ends = [(0_u32, 0_u32, false); DRAW_LAYERS];
        let mut clips: [Option<ScissorRect>; DRAW_LAYERS] = [None; DRAW_LAYERS];
        let mut layers = 0;
        // Between the menu and the song select they show one background: the menu's layer
        // draws it once while it settles from the menu's drift to the song select's rest, the
        // song select's layer leaves its own out (ADR-0236).
        let shared = snapshot
            .menu_background
            .then(|| {
                menu_song_progress(snapshot.layers.iter().flatten().map(|layer| {
                    (
                        matches!(layer.view, ScreenView::Menu(_)),
                        matches!(layer.view, ScreenView::SongSelect(_)),
                        layer.pose.stage,
                    )
                }))
            })
            .flatten();
        let exit_hold = snapshot
            .layers
            .iter()
            .flatten()
            .find_map(|layer| match &layer.view {
                ScreenView::Menu(menu) if menu.exit_hold.is_some() => Some(menu),
                _ => None,
            });
        let over_play_exit = snapshot.play_exit > 0.0
            || snapshot
                .layers
                .iter()
                .flatten()
                .any(|layer| matches!(layer.view, ScreenView::Play(_)));
        for layer in snapshot.layers.iter().flatten() {
            // Where the screen's own quads start: its background is not scaled.
            let mut layer_from = (self.shapes.len(), self.text.len());
            let background_zoom = match (&layer.view, shared) {
                (ScreenView::Menu(_), Some(p)) => {
                    Some(zoom + (1.0 - zoom) * slam_ui::anim::ease_out_cubic(p))
                }
                (ScreenView::Menu(_), None) if snapshot.menu_background => Some(zoom),
                (ScreenView::SongSelect(_), Some(_)) => None,
                (ScreenView::SongSelect(_), None) => Some(1.0),
                _ => None,
            };
            // A storyboard keeps each screen's background out of the other's way (ADR-0236),
            // unless the two share it.
            let stage_background = if shared.is_some() {
                1.0
            } else if matches!(layer.view, ScreenView::SongSelect(_)) && over_play_exit {
                // Back from a play that went to black: out of its black (ADR-0249). Back
                // from the results it keeps the background they shared.
                slam_ui::choreography::background_fade(layer.pose.stage)
                    * slam_ui::choreography::song_select_back_background(layer.pose.stage)
            } else {
                slam_ui::choreography::background_fade(layer.pose.stage)
            };
            if let (Some(zoom), Some((uploads, fade))) = (background_zoom, &self.backgrounds) {
                let mut push_background = |glass, opacity| {
                    let from = self.shapes.len();
                    fade.push(
                        &mut self.shapes,
                        width,
                        height,
                        info.wait.woke_ns,
                        layer.pose.opacity * opacity * stage_background,
                        zoom,
                        |h| {
                            let TextureState::Ready(region) = uploads.get(h) else {
                                return None;
                            };
                            Some(if glass {
                                blurred_region(
                                    region,
                                    h,
                                    &r.glass_blurs,
                                    GLASS_TEXTURES,
                                    size,
                                    glass_radius,
                                )
                            } else {
                                in_place(region, h)
                            })
                        },
                    );
                    self.shapes.transform_from(from, &background_map, [1.0; 4]);
                    (self.shapes.len() as u32, self.text.len() as u32, false)
                };
                if glass_separate {
                    let top = ScissorRect {
                        x: 0,
                        y: 0,
                        width: size.width,
                        height: glass_height,
                    };
                    if glass_mix < 1.0 {
                        // Only the transition overlaps two backdrop draws. Both blur
                        // textures keep their original radii so they remain cached.
                        ends[layers] = push_background(false, 1.0);
                        layers += 1;
                        ends[layers] = push_background(true, glass_mix);
                        clips[layers] = Some(top);
                        layers += 1;
                    } else {
                        let bottom = ScissorRect {
                            y: glass_height,
                            height: size.height - glass_height,
                            ..top
                        };
                        for (glass, clip) in [(true, top), (false, bottom)] {
                            ends[layers] = push_background(glass, 1.0);
                            clips[layers] = Some(clip);
                            layers += 1;
                        }
                    }
                } else {
                    push_background(false, 1.0);
                }
                layer_from.0 = self.shapes.len();
            }
            match &layer.view {
                ScreenView::Menu(menu) => {
                    self.menu.push(
                        &mut self.shapes,
                        &mut self.text,
                        &mut self.glyphs,
                        width,
                        height,
                        menu,
                        layer.pose,
                        r.white,
                        r.logo.as_ref(),
                    );
                    // The buttons shift less than the background; hit-testing stays on
                    // the layout without it.
                    self.shapes
                        .transform_from(layer_from.0, &menu_map, [1.0; 4]);
                    // Glyphs move by whole pixels: a fraction would blur them.
                    self.text.transform_from(
                        layer_from.1,
                        &crate::parallax::snap_to_pixels(&menu_map),
                        [1.0; 4],
                    );
                }
                ScreenView::SongSelect(song_select) => {
                    let split = self.song_select.push(
                        &mut self.shapes,
                        &mut self.text,
                        &mut self.glyphs,
                        width,
                        height,
                        song_select,
                        layer.pose,
                        r.white,
                        Thumbs {
                            enabled: snapshot.thumbnails.enabled,
                            full: snapshot.thumbnails.full,
                            rows: &thumb_rows,
                            now_ns: info.wait.woke_ns,
                            // The flying logo stands in for the corner one (ADR-0210).
                            logo: r.logo.as_ref().filter(|_| snapshot.logo_flight.is_none()),
                        },
                    );
                    // The mod panel over the list's texts (ADR-0152).
                    // A preset's menu over the panel (ADR-0242).
                    // The corner logo over the list's texts (ADR-0186).
                    let splits = [split.logo, split.panel, split.popup];
                    for (shapes_at, text_at) in splits.into_iter().flatten() {
                        ends[layers] = (shapes_at, text_at, false);
                        layers += 1;
                    }
                }
                ScreenView::Results(results) => {
                    self.results.set_section(snapshot.results_section.as_ref());
                    let mut frames = slam_ui::results::images::ImageFrames::default();
                    self.results_images.frames(
                        snapshot.results_section_images.as_ref(),
                        info.wait.woke_ns / 1_000_000,
                        &mut frames,
                    );
                    self.results.set_images(&frames);
                    // The skin's own screen when it has a panel (ADR-0158).
                    match self.ranking.resolve(&snapshot.ranking) {
                        Some(skin) => {
                            // The beatmap's background under it, as McOsu's
                            // `drawSelectedBeatmapBackgroundImage` (ADR-0161); not blurred.
                            if let Some((uploads, fade)) = &self.backgrounds {
                                fade.push(
                                    &mut self.shapes,
                                    width,
                                    height,
                                    info.wait.woke_ns,
                                    // It rises with the results after the play's pause
                                    // (ADR-0236).
                                    layer.pose.opacity
                                        * slam_ui::choreography::results_rise(layer.pose.stage).0,
                                    1.0,
                                    |h| match uploads.get(h) {
                                        TextureState::Ready(region) => Some(region),
                                        _ => None,
                                    },
                                );
                                layer_from = (self.shapes.len(), self.text.len());
                            }
                            self.results.set_time(info.wait.woke_ns);
                            // The miss browser over the screen's texts (ADR-0313).
                            if let Some((shapes_at, text_at)) = self.results.push_stable(
                                &mut self.shapes,
                                &mut self.text,
                                &mut self.glyphs,
                                width,
                                height,
                                results,
                                layer.pose,
                                r.white,
                                &skin,
                            ) {
                                ends[layers] = (shapes_at as u32, text_at as u32, false);
                                layers += 1;
                            }
                        }
                        None => {
                            // The beatmap's background under the screen B, dimmed so that
                            // its cards read (`results-b.png`); it rises with the results.
                            // Drawn as the song select draws it, with its parallax, so the
                            // two screens show one background across their transition
                            // (ADR-0249).
                            if let Some((uploads, fade)) = &self.backgrounds {
                                let shown = layer.pose.opacity
                                    * slam_ui::choreography::results_rise(layer.pose.stage).0;
                                let from = self.shapes.len();
                                fade.push(
                                    &mut self.shapes,
                                    width,
                                    height,
                                    info.wait.woke_ns,
                                    shown,
                                    1.0,
                                    |h| match uploads.get(h) {
                                        TextureState::Ready(region) => Some(in_place(region, h)),
                                        _ => None,
                                    },
                                );
                                self.shapes.transform_from(from, &background_map, [1.0; 4]);
                                self.shapes.push_shape(&slam_render::shape::Shape::new(
                                    r.white.texture,
                                    r.white.uv,
                                    [0.0, 0.0],
                                    [width, height],
                                    Color {
                                        a: RESULTS_B_DIM * shown,
                                        ..self.theme.background
                                    },
                                ));
                                layer_from = (self.shapes.len(), self.text.len());
                            }
                            // stable's components under SLAM's or lazer's parts (ADR-0313).
                            if snapshot
                                .results_section
                                .as_deref()
                                .is_some_and(slam_ui::results::legacy::has_legacy)
                                && let Some(skin) = stable_look(&self.ranking, &snapshot.ranking)
                            {
                                self.results.set_time(info.wait.woke_ns);
                                self.results.push_legacy(
                                    &mut self.shapes,
                                    &mut self.text,
                                    &mut self.glyphs,
                                    width,
                                    height,
                                    results,
                                    layer.pose,
                                    r.white,
                                    &skin,
                                );
                            }
                            // The miss browser over the screen's texts (ADR-0248).
                            if let Some((shapes_at, text_at)) = self.results.push(
                                &mut self.shapes,
                                &mut self.text,
                                &mut self.glyphs,
                                width,
                                height,
                                results,
                                layer.pose,
                                r.white,
                                info.wait.woke_ns,
                            ) {
                                ends[layers] = (shapes_at as u32, text_at as u32, false);
                                layers += 1;
                            }
                        }
                    }
                }
                ScreenView::Loader(frame) => {
                    // The song select's background stays under it, without the slide, and
                    // blurs harder as the screen comes in (ADR-0246). Going to play it goes
                    // with the screen's black: the play comes in out of black alone, with
                    // no glimpse of the background as the screen fades (ADR-0191). A play
                    // that starts in its intro shows its background lighter: the background
                    // goes only as dark as the play's (ADR-0249).
                    let now = info.wait.woke_ns;
                    let out = frame.out(now, &self.theme);
                    let shown = layer.pose.opacity * (1.0 - out * frame.out_dim);
                    // Into a play in its intro, the background clears and lightens to the
                    // play's own as the screen goes (ADR-0249).
                    let intro = snapshot.play_soft_start.filter(|_| out > 0.0);
                    let song_dim = self.backgrounds.as_ref().map_or(0.0, |(_, f)| f.dim());
                    if let (Some(intro), Some((_, fade))) = (intro, &mut self.backgrounds) {
                        fade.set_dim(song_dim + (intro - song_dim) * out);
                    }
                    // Stable's screen leaves the background sharp, as stable does (ADR-0320).
                    let clear = if frame.stable {
                        0.0
                    } else if intro.is_some() {
                        1.0 - out
                    } else {
                        1.0
                    };
                    let soft = clear
                        * if self.theme.effects {
                            slam_ui::anim::ease_out_cubic(slam_ui::anim::progress(
                                frame.since_ns,
                                now,
                                Theme::ns(self.theme.loader_fade_ms),
                            ))
                        } else {
                            1.0
                        };
                    if let Some((uploads, fade)) = &self.backgrounds
                        && shown > 0.0
                    {
                        let from = self.shapes.len();
                        fade.push(&mut self.shapes, width, height, now, shown, 1.0, |h| {
                            match uploads.get(h) {
                                TextureState::Ready(region) => Some(in_place(region, h)),
                                _ => None,
                            }
                        });
                        if soft > 0.0 {
                            fade.push(
                                &mut self.shapes,
                                width,
                                height,
                                now,
                                shown * soft,
                                1.0,
                                |h| match uploads.get(h) {
                                    TextureState::Ready(region) => Some(blurred_region(
                                        region,
                                        h,
                                        &r.loader_blurs,
                                        LOADER_BLUR_TEXTURES,
                                        size,
                                        loader_radius,
                                    )),
                                    _ => None,
                                },
                            );
                        }
                        // Into a play in its intro the parallax settles to the middle as
                        // the screen goes: the play's background does not move (ADR-0249).
                        let map = if intro.is_some() {
                            crate::parallax::aside_map(snapshot.aside * width, [width, height])
                                .then_after(&crate::parallax::layer_map(
                                    pointer,
                                    [width, height],
                                    self.theme.parallax_background,
                                    strength * (1.0 - out),
                                    true,
                                ))
                        } else {
                            background_map
                        };
                        self.shapes.transform_from(from, &map, [1.0; 4]);
                    }
                    if intro.is_some()
                        && let Some((_, fade)) = &mut self.backgrounds
                    {
                        fade.set_dim(song_dim);
                    }
                    layer_from = (self.shapes.len(), self.text.len());
                    self.loader.push(
                        &mut self.shapes,
                        &mut self.text,
                        &mut self.glyphs,
                        &mut self.settings,
                        frame,
                        &snapshot.loader_card,
                        width,
                        height,
                        layer.pose.opacity,
                        info.wait.woke_ns,
                        r.white,
                    );
                }
                ScreenView::SkinBuilder {
                    frame,
                    images,
                    thumbs,
                    seq,
                } => {
                    // The beatmap's background, as under the results screen B.
                    if let Some((uploads, fade)) = &self.backgrounds {
                        let from = self.shapes.len();
                        let shown = layer.pose.opacity * layer.pose.stage.fade();
                        fade.push(
                            &mut self.shapes,
                            width,
                            height,
                            info.wait.woke_ns,
                            shown,
                            1.0,
                            |h| match uploads.get(h) {
                                TextureState::Ready(region) => Some(in_place(region, h)),
                                _ => None,
                            },
                        );
                        self.shapes.transform_from(from, &background_map, [1.0; 4]);
                        self.shapes.push_shape(&slam_render::shape::Shape::new(
                            r.white.texture,
                            r.white.uv,
                            [0.0, 0.0],
                            [width, height],
                            Color {
                                a: RESULTS_B_DIM * shown,
                                ..self.theme.background
                            },
                        ));
                        layer_from = (self.shapes.len(), self.text.len());
                    }
                    self.builder_textures.acknowledge(*seq);
                    // The previews' textures are put in once uploaded; the clone shares
                    // the frame's lists.
                    let mut frame = frame.clone();
                    let sprite = |image: crate::menu_cursor::SkinImage| match self
                        .builder_textures
                        .get(image)?
                    {
                        TextureState::Ready(region) => Some(slam_ui::skin_builder::PreviewSprite {
                            texture: region.texture,
                            uv: region.uv,
                            size: [region.size.width as f32, region.size.height as f32],
                            density: image.scale,
                        }),
                        TextureState::Pending | TextureState::Failed(_) => None,
                    };
                    use slam_ui::skin_builder::Preview;
                    if let Some(now) = images[0].and_then(sprite) {
                        frame.now = Preview::Image(now);
                    }
                    if let Some(selected) = images[1].and_then(sprite) {
                        frame.selected = Preview::Image(selected);
                    }
                    let layout =
                        slam_ui::skin_builder::BuilderLayout::new(width, height, &self.theme);
                    if let Some((shapes_at, text_at)) = self.builder.push(
                        &mut self.shapes,
                        &mut self.text,
                        &mut self.glyphs,
                        &frame,
                        &layout,
                        layer.pose.opacity,
                        layer.pose.stage,
                        r.white,
                        info.wait.woke_ns,
                        &|n| thumbs.get(n).copied().and_then(sprite),
                    ) {
                        ends[layers] = (shapes_at as u32, text_at as u32, false);
                        layers += 1;
                    }
                }
                ScreenView::HudLayouts(frame) => {
                    // The beatmap's background, as under the results screen B.
                    if let Some((uploads, fade)) = &self.backgrounds {
                        let from = self.shapes.len();
                        let shown = layer.pose.opacity * layer.pose.stage.fade();
                        fade.push(
                            &mut self.shapes,
                            width,
                            height,
                            info.wait.woke_ns,
                            shown,
                            1.0,
                            |h| match uploads.get(h) {
                                TextureState::Ready(region) => Some(in_place(region, h)),
                                _ => None,
                            },
                        );
                        self.shapes.transform_from(from, &background_map, [1.0; 4]);
                        self.shapes.push_shape(&slam_render::shape::Shape::new(
                            r.white.texture,
                            r.white.uv,
                            [0.0, 0.0],
                            [width, height],
                            Color {
                                a: RESULTS_B_DIM * shown,
                                ..self.theme.background
                            },
                        ));
                        layer_from = (self.shapes.len(), self.text.len());
                    }
                    let white = r.white;
                    let pictures = snapshot.results_pictures.as_deref();
                    let stable_skin = stable_look(&self.ranking, &snapshot.ranking);
                    let backgrounds = self.backgrounds.as_ref();
                    let background = self.theme.background;
                    let now_ns = info.wait.woke_ns;
                    let stable_picture = &mut self.stable_picture;
                    let (board, sample) = (&mut self.results_picture, &mut self.results_sample);
                    let mut frames = slam_ui::results::images::ImageFrames::default();
                    self.results_images.frames(
                        pictures.and_then(|p| p.selected_images.as_ref()),
                        info.wait.woke_ns / 1_000_000,
                        &mut frames,
                    );
                    let mut paint = |shapes: &mut ShapeBatch,
                                     text: &mut SpriteBatch,
                                     glyphs: &mut GlyphCache,
                                     rect: slam_ui::menu::Rect,
                                     alpha: f32,
                                     row: Option<usize>| {
                        let Some(pictures) = pictures else { return };
                        match row {
                            None => {
                                if let Some(section) = &pictures.selected {
                                    let sample = sample.get_or_insert_with(|| {
                                        Box::new(crate::screenshot::results::sample())
                                    });
                                    let stable = stable_skin.as_ref().filter(|_| {
                                        slam_ui::results::legacy::is_stable_section(section)
                                    });
                                    // The beatmap's background under it, as on the screen.
                                    push_picture_background(
                                        shapes,
                                        backgrounds,
                                        white,
                                        rect,
                                        alpha,
                                        now_ns,
                                        stable.is_none().then_some(background),
                                    );
                                    if let Some(skin) = stable {
                                        stable_picture.push(
                                            shapes, text, glyphs, white, &rect, section, skin,
                                            sample, &frames, alpha,
                                        );
                                    } else {
                                        if let Some(skin) = stable_skin.as_ref().filter(|_| {
                                            slam_ui::results::legacy::has_legacy(section)
                                        }) {
                                            stable_picture.push_components(
                                                shapes, text, glyphs, white, &rect, section, skin,
                                                sample, alpha,
                                            );
                                        }
                                        board.push(
                                            shapes, text, glyphs, white, &rect, section, sample,
                                            &frames, alpha,
                                        );
                                    }
                                }
                            }
                            Some(i) => {
                                if let Some(Some(section)) = pictures.rows.get(i) {
                                    if slam_ui::results::legacy::is_stable_section(section) {
                                        let sample = sample.get_or_insert_with(|| {
                                            Box::new(crate::screenshot::results::sample())
                                        });
                                        board.push_stable_boxes(
                                            shapes, text, glyphs, white, &rect, section, sample,
                                            alpha,
                                        );
                                    } else {
                                        board.push_boxes(
                                            shapes, text, glyphs, white, &rect, section, alpha,
                                        );
                                    }
                                }
                            }
                        }
                    };
                    let painter: Option<&mut slam_ui::results::picture::Painter<'_>> =
                        match pictures {
                            Some(_) => Some(&mut paint),
                            None => None,
                        };
                    if let Some((shapes_at, text_at)) = self.hud_layouts.push(
                        &mut self.shapes,
                        &mut self.text,
                        &mut self.glyphs,
                        frame,
                        width,
                        height,
                        layer.pose.opacity,
                        layer.pose.stage,
                        white,
                        painter,
                        info.wait.woke_ns,
                    ) {
                        ends[layers] = (shapes_at as u32, text_at as u32, false);
                        layers += 1;
                    }
                }
                ScreenView::HudEditor {
                    frame,
                    board,
                    board_images,
                    ..
                } => {
                    let white = r.white;
                    let stable_skin = stable_look(&self.ranking, &snapshot.ranking);
                    let backgrounds = self.backgrounds.as_ref();
                    let background = self.theme.background;
                    let now_ns = info.wait.woke_ns;
                    let stable_picture = &mut self.stable_picture;
                    let (picture, sample) = (&mut self.results_picture, &mut self.results_sample);
                    let mut frames = slam_ui::results::images::ImageFrames::default();
                    self.results_images.frames(
                        board_images.as_ref(),
                        info.wait.woke_ns / 1_000_000,
                        &mut frames,
                    );
                    let mut paint = |shapes: &mut ShapeBatch,
                                     text: &mut SpriteBatch,
                                     glyphs: &mut GlyphCache,
                                     rect: slam_ui::menu::Rect,
                                     alpha: f32,
                                     component: Option<usize>| {
                        // A component's card in the list, as the screen draws it (ADR-0313).
                        if let Some(index) = component {
                            let sample = sample.get_or_insert_with(|| {
                                Box::new(crate::screenshot::results::sample())
                            });
                            use slam_ui::results::picture::{Thumbnail, thumbnail};
                            match thumbnail(index) {
                                Some(Thumbnail::Part(part)) => picture.push_thumbnail(
                                    shapes, text, glyphs, white, &rect, *part, sample, alpha,
                                ),
                                Some(Thumbnail::Stable(section)) => {
                                    if let Some(skin) = &stable_skin {
                                        stable_picture.push_thumbnail(
                                            shapes, text, glyphs, white, &rect, section, skin,
                                            sample, alpha,
                                        );
                                    }
                                }
                                None => {}
                            }
                            return;
                        }
                        if let Some(section) = board {
                            let sample = sample.get_or_insert_with(|| {
                                Box::new(crate::screenshot::results::sample())
                            });
                            let stable = stable_skin
                                .as_ref()
                                .filter(|_| slam_ui::results::legacy::is_stable_section(section));
                            // The beatmap's background under it, as on the screen.
                            push_picture_background(
                                shapes,
                                backgrounds,
                                white,
                                rect,
                                alpha,
                                now_ns,
                                stable.is_none().then_some(background),
                            );
                            if let Some(skin) = stable {
                                stable_picture.push(
                                    shapes, text, glyphs, white, &rect, section, skin, sample,
                                    &frames, alpha,
                                );
                            } else {
                                // stable's components under SLAM's or lazer's parts (ADR-0313).
                                if let Some(skin) = stable_skin
                                    .as_ref()
                                    .filter(|_| slam_ui::results::legacy::has_legacy(section))
                                {
                                    stable_picture.push_components(
                                        shapes, text, glyphs, white, &rect, section, skin, sample,
                                        alpha,
                                    );
                                }
                                picture.push(
                                    shapes, text, glyphs, white, &rect, section, sample, &frames,
                                    alpha,
                                );
                            }
                        }
                    };
                    let painter: Option<&mut slam_ui::results::picture::Painter<'_>> = match board {
                        Some(_) => Some(&mut paint),
                        None => None,
                    };
                    if let Some((shapes_at, text_at)) = self.hud_editor.push(
                        &mut self.shapes,
                        &mut self.text,
                        &mut self.glyphs,
                        frame,
                        width,
                        height,
                        layer.pose.opacity,
                        layer.pose.stage,
                        self.hud_layouts.picture_rect(),
                        white,
                        painter,
                        info.wait.woke_ns,
                    ) {
                        ends[layers] = (shapes_at as u32, text_at as u32, false);
                        layers += 1;
                    }
                }
                // Drawn whole, without the transition's slide. Out of the screen before
                // play in its intro, its background stands in until the scene is in
                // (ADR-0249): the play does not open out of black then.
                ScreenView::Play(id) => {
                    let revealed = self.scene.as_ref().is_some_and(|(shown, ..)| shown == id)
                        && self.scene_reveal.shown_ns.is_some();
                    if let Some(dim) = snapshot.play_soft_start
                        && !revealed
                        && self.backgrounds.is_some()
                    {
                        // At the play's own dim in its intro, sharp, as it will show.
                        let now = info.wait.woke_ns;
                        // In the play's area, over what is around it (ADR-0261).
                        if scaled_play.is_some() {
                            push_around(
                                &mut self.shapes,
                                &mut self.backgrounds,
                                snapshot,
                                r,
                                window,
                                window,
                                loader_radius,
                                now,
                            );
                        }
                        let (at, [w, h]) = play_place;
                        let first = self.shapes.len();
                        let Some((uploads, fade)) = &mut self.backgrounds else {
                            continue;
                        };
                        let song = fade.dim();
                        fade.set_dim(dim);
                        fade.push(&mut self.shapes, w, h, now, 1.0, 1.0, |h| {
                            match uploads.get(h) {
                                TextureState::Ready(region) => Some(in_place(region, h)),
                                _ => None,
                            }
                        });
                        fade.set_dim(song);
                        if scaled_play.is_some() {
                            let map = Affine {
                                tx: at[0],
                                ty: at[1],
                                ..Affine::IDENTITY
                            };
                            self.shapes.transform_from(first, &map, [1.0; 4]);
                        }
                        ends[layers] = (self.shapes.len() as u32, self.text.len() as u32, false);
                        layers += 1;
                    }
                    if scaled_play.is_some() && revealed {
                        push_around(
                            &mut self.shapes,
                            &mut self.backgrounds,
                            snapshot,
                            r,
                            window,
                            window,
                            loader_radius,
                            info.wait.woke_ns,
                        );
                        play_around = Some(self.shapes.len() as u32);
                    }
                    if let Some(look) = self.leaving.as_ref().filter(|look| look.id == *id) {
                        let (at, look_size) = play_place;
                        self.shapes.push_shape(&slam_render::shape::Shape::new(
                            LOOK_TEXTURE,
                            slam_render::atlas::UvRect::FULL,
                            at,
                            look_size,
                            Color {
                                a: look.alpha(info.wait.woke_ns, &self.theme),
                                ..Color::WHITE
                            },
                        ));
                    }
                }
            }
            // The transition's scale, about the window's centre, for all the layer's quads
            // (ADR-0126).
            if layer.pose.scale != 1.0 {
                let centre = [width * 0.5, height * 0.5];
                self.shapes
                    .scale_from(layer_from.0, centre, layer.pose.scale);
                self.text.transform_from(
                    layer_from.1,
                    &Affine::about(centre, layer.pose.scale, 0.0, [0.0, 0.0]),
                    [1.0; 4],
                );
            }
            let play = matches!(layer.view, ScreenView::Play(_));
            ends[layers] = (self.shapes.len() as u32, self.text.len() as u32, play);
            layers += 1;
        }
        // The key hints of the screen go with it: aside under the notification centre and
        // the settings panel, and under their backdrops (ADR-0290).
        let on_songs = matches!(
            snapshot.layers.iter().flatten().last().map(|l| &l.view),
            Some(ScreenView::SongSelect(_))
        );
        // The mod select panel lies over the footer while it leaves too: the line waits.
        let under_mods = on_songs && self.song_select.mods_panel_shown(info.wait.woke_ns);
        if let Some((room, centred)) =
            hint_room(snapshot, &self.theme, width, height).filter(|_| !under_mods)
        {
            let from = (self.shapes.len(), self.text.len());
            // The selected mods come first on the song select's footer.
            let room = if on_songs {
                self.song_select.after_signs(room)
            } else {
                room
            };
            self.key_hints.push(
                &mut self.shapes,
                &mut self.text,
                &mut self.glyphs,
                &snapshot.hints,
                room,
                centred,
                height,
                info.wait.woke_ns,
                r.white,
            );
            if snapshot.aside != 0.0 {
                let map = Affine {
                    tx: snapshot.aside * width,
                    ..Affine::IDENTITY
                };
                self.shapes.transform_from(from.0, &map, [1.0; 4]);
                // Glyphs on whole pixels, as the menu sets its own.
                let snapped = Affine {
                    tx: map.tx.round(),
                    ..map
                };
                self.text.transform_from(from.1, &snapped, [1.0; 4]);
            }
            ends[layers] = (self.shapes.len() as u32, self.text.len() as u32, false);
            layers += 1;
        } else {
            // Not drawn now (a panel over it, a transition): it fades in when it returns.
            self.key_hints.hide();
        }
        // The logo flying between screens, over both (ADR-0210): it beats as the logos of the
        // screens it is between do.
        if let (Some(place), Some(art)) = (snapshot.logo_flight, r.logo.as_ref()) {
            let views = || snapshot.layers.iter().flatten().map(|layer| &layer.view);
            let corner = views()
                .find_map(|view| match view {
                    ScreenView::SongSelect(select) => Some(&select.logo),
                    _ => None,
                })
                .or(snapshot.logo_beat.as_ref());
            let menu = views().find_map(|view| match view {
                ScreenView::Menu(menu) => Some(&menu.logo),
                _ => None,
            });
            // Between the two it is a mix of both, each whole at its own end.
            let share = snapshot.logo_menu_share;
            if let Some((corner, menu)) = corner.or(menu).zip(menu.or(corner)) {
                let beat = slam_ui::menu::LogoSnapshot::between(corner, menu, share);
                let centre = flying_logo_centre(&place, share, &menu_map);
                slam_ui::menu::view::push_logo(
                    &mut self.shapes,
                    art,
                    r.white,
                    &self.theme,
                    &beat,
                    centre,
                    place.size,
                    place.opacity,
                    Some([width, height]),
                );
                if let Some((alpha, turns)) = snapshot.logo_arc {
                    slam_ui::choreography::push_loading_arc(
                        &mut self.shapes,
                        r.white,
                        place,
                        turns,
                        self.theme.text,
                        alpha,
                    );
                }
                ends[layers] = (self.shapes.len() as u32, self.text.len() as u32, false);
                layers += 1;
            }
        }
        // The toolbar over the menus, under the settings panel (ADR-0168); its tooltip is a
        // layer of its own, over the popup's texts.
        if let Some(views) = &mut self.display_views {
            views.show(
                &mut self.settings,
                snapshot.display_generation,
                snapshot.display_selection,
            );
        }
        if snapshot.toolbar.visible {
            // The player's popup lies on the playing beatmap's background, which is the
            // one the menus show (ADR-0178); looked up while it closes too.
            let cover = self.backgrounds.as_ref().and_then(|(uploads, fade)| {
                fade.visible(info.wait.woke_ns)
                    .into_iter()
                    .flatten()
                    .find_map(|h| match uploads.get(h) {
                        TextureState::Ready(region) => Some(region),
                        _ => None,
                    })
            });
            // The thumbnails of the playing track and the queue, when loaded (ADR-0127).
            let mut art = slam_ui::toolbar::PlayerArt {
                background: cover,
                ..slam_ui::toolbar::PlayerArt::default()
            };
            if let Some((uploads, _)) = &self.backgrounds {
                for (slot, handle) in art.thumbs.iter_mut().zip(snapshot.thumbnails.player) {
                    if let Some(handle) = handle
                        && let TextureState::Ready(region) = uploads.get(handle)
                    {
                        *slot = Some(region);
                    }
                }
            }
            let tip = self.toolbar.push(
                &mut self.shapes,
                &mut self.text,
                &mut self.glyphs,
                &mut self.settings,
                &snapshot.toolbar,
                &snapshot.now_playing,
                &art,
                width,
                height,
                info.wait.woke_ns,
                r.white,
            );
            if let Some((shapes_at, text_at)) = tip {
                ends[layers] = (shapes_at, text_at, false);
                layers += 1;
            }
            ends[layers] = (self.shapes.len() as u32, self.text.len() as u32, false);
            layers += 1;
        }
        // The settings panel over the screens and the play (ADR-0095).
        if let Some(panel) = &snapshot.panel {
            let settings = &panel.settings;
            push_backdrop(
                &mut self.shapes,
                &self.theme,
                r.white,
                width,
                height,
                panel.openness,
            );
            let split = self.settings.push_with_strip(
                &mut self.shapes,
                &mut self.text,
                &mut self.glyphs,
                panel_width(width, height, &self.theme),
                height,
                settings,
                panel_pose(panel.openness),
                r.white,
                info.wait.woke_ns,
                &mut |shapes, strip| self.skin_preview.push(shapes, strip),
            );
            // The list is clipped to its viewport; the scrollbar, an open list and the
            // tooltips lie over its texts.
            let end = (self.shapes.len() as u32, self.text.len() as u32);
            for layer in crate::panel_layers::panel_layers(&split, end) {
                ends[layers] = (layer.shapes_end, layer.text_end, false);
                clips[layers] = layer.clip;
                layers += 1;
            }
        }
        // The notification centre covers the screens and the toolbar.
        if let Some(content) = &snapshot.notifications {
            slam_ui::notifications::NotificationView::new(self.theme).push(
                &mut self.shapes,
                &mut self.text,
                &mut self.glyphs,
                &snapshot.notifications_frame,
                content,
                info.wait.woke_ns,
                r.white,
            );
            ends[layers] = (self.shapes.len() as u32, self.text.len() as u32, false);
            layers += 1;
        }
        // The welcome window is over all of them.
        if let Some(welcome) = &snapshot.welcome {
            slam_ui::welcome::WelcomeView::new(self.theme)
                .with_flags(r.flags)
                .push(
                    &mut self.shapes,
                    &mut self.text,
                    &mut self.glyphs,
                    &welcome.frame,
                    &welcome.content,
                    welcome.leaving.as_deref(),
                    welcome.swapped.as_deref(),
                    r.logo.as_ref(),
                    &|scene, close| self.guide.region(&welcome.pictures, scene, close),
                    r.white,
                );
            ends[layers] = (self.shapes.len() as u32, self.text.len() as u32, false);
            layers += 1;
        }
        // The exit hold dims the whole menu including the toolbar, without menu parallax.
        if let Some(menu) = exit_hold {
            self.menu.push_exit_hold(
                &mut self.shapes,
                &mut self.text,
                &mut self.glyphs,
                width,
                height,
                menu,
                1.0,
                r.white,
            );
            ends[layers] = (self.shapes.len() as u32, self.text.len() as u32, false);
            layers += 1;
        }
        let overlay_from = (self.shapes.len() as u32, self.text.len() as u32);
        // Where the exit's black is: over the texts too.
        let mut leaving_from = None;
        // Over every screen and the panel, under the FPS counter.
        if let Some(intro) = &snapshot.intro {
            // Settling on the menu's logo, whichever its style (ADR-0186).
            let logo = snapshot
                .layers
                .iter()
                .flatten()
                .find_map(|layer| match &layer.view {
                    ScreenView::Menu(menu) => Some(shown_logo(menu, &menu_map)),
                    _ => None,
                });
            self.intro.push(
                &mut self.shapes,
                &mut self.text,
                &mut self.glyphs,
                intro,
                &IntroFrame {
                    width,
                    height,
                    white: r.white,
                    art: r.logo.as_ref(),
                    logo,
                    over_desktop,
                },
            );
        }
        if let Some(pin) = snapshot.toolbar.thrown_pin {
            self.toolbar.push_thrown_pin(
                &mut self.shapes,
                &mut self.text,
                &mut self.glyphs,
                &mut self.settings,
                pin,
                height,
                info.wait.woke_ns,
                r.white,
            );
        }
        self.volume.push(
            &mut self.shapes,
            &mut self.text,
            &mut self.glyphs,
            &snapshot.volume,
            width,
            height,
            info.wait.woke_ns,
            r.white,
        );
        // The replay toast, over every screen too (ADR-0154).
        self.toast.push(
            &mut self.shapes,
            &mut self.text,
            &mut self.glyphs,
            &snapshot.toast,
            &snapshot.toast_text,
            width,
            height,
            info.wait.woke_ns,
            r.white,
        );
        // The line of a skin change, over every screen and the play.
        self.skin_osd.push(
            &mut self.shapes,
            &mut self.text,
            &mut self.glyphs,
            &snapshot.skin_osd,
            width,
            height,
            info.wait.woke_ns,
            r.white,
        );
        // An input method's composition, over the field with the keys (ADR-0315).
        self.composition.push(
            &mut self.shapes,
            &mut self.text,
            &mut self.glyphs,
            &snapshot.composition,
            width,
            height,
            r.white,
        );
        self.fps.push(
            &mut self.shapes,
            &self.theme,
            &mut self.text,
            &mut self.glyphs,
            r.white,
        );
        // The picture of the old look, under the cursor: that one is live.
        let look_from = self
            .look
            .push(&mut self.shapes, size, info.wait.woke_ns, &self.theme);
        // The menu cursor is the last of all, over the FPS counter, unless
        // gameplay draws its own (ADR-0124).
        let mut cursor = snapshot.menu_cursor;
        cursor.gameplay_cursor = gameplay && snapshot.play.state.hides_os_cursor();
        self.menu_cursor.push(
            &mut self.shapes,
            &self.theme,
            r.white,
            [width, height],
            info.wait.woke_ns,
            &cursor,
        );
        if let Some(elapsed_ns) = snapshot.leaving_ns {
            leaving_from = Some(self.shapes.len() as u32);
            let logo = snapshot
                .layers
                .iter()
                .flatten()
                .find_map(|layer| match &layer.view {
                    ScreenView::Menu(menu) => Some(shown_logo(menu, &menu_map)),
                    _ => None,
                });
            slam_ui::outro::push_outro(
                &mut self.shapes,
                &self.theme,
                r.white,
                r.logo.as_ref(),
                logo,
                width,
                height,
                elapsed_ns,
            );
        }
        if let Some((start, length)) = self.text_refresh {
            let shown = slam_ui::anim::progress(start, info.wait.woke_ns, length);
            if shown >= 1.0 {
                self.text_refresh = None;
            } else {
                let alpha = slam_ui::anim::ease_out_cubic(shown);
                self.text
                    .transform_from(0, &Affine::IDENTITY, [1.0, 1.0, 1.0, alpha]);
            }
        }
        r.renderer.begin_frame();
        r.text_renderer.begin_frame();
        r.outline_renderer.begin_frame();
        let gpu_textures = &r.textures;
        let projection = Projection::pixels(size);
        let blur_results = [
            r.blurs[0].blur.result(&r.device),
            r.blurs[1].blur.result(&r.device),
        ];
        let glass_results = [
            r.glass_blurs[0].blur.result(&r.device),
            r.glass_blurs[1].blur.result(&r.device),
        ];
        let loader_results = [
            r.loader_blurs[0].blur.result(&r.device),
            r.loader_blurs[1].blur.result(&r.device),
        ];
        // The held preview's picture once drawn; until then the last one, if any.
        let drawn = self
            .preview
            .as_ref()
            .filter(|held| held.drawn)
            .and_then(|held| held.target.as_ref());
        let preview_picture = drawn
            .or(self.preview_still.as_ref())
            .or(self.preview.as_ref().and_then(|held| held.target.as_ref()))
            .map(|(target, _)| r.device.render_target_texture(target));
        let look_picture = self
            .leaving
            .as_ref()
            .map(|look| r.device.render_target_texture(&look.target));
        let look_stills = self.look.pictures(&r.device);
        let hud_pictures = self.hud_pictures.as_ref();
        // One missing texture loses the whole batch: a picture not there yet is plain.
        let plain = r.textures.get(r.white.texture);
        let hud_picture = hud_pictures.and_then(|p| p.picture(&r.device)).or(plain);
        let components = hud_pictures.and_then(|p| p.components(&r.device)).or(plain);
        let hud_thumbs: [_; crate::hud_preview::MAX_THUMBS] =
            std::array::from_fn(|i| hud_pictures.and_then(|p| p.thumb(&r.device, i)).or(plain));
        let texture = |id: TextureId| {
            if let Some(slot) = BLUR_TEXTURES.iter().position(|b| *b == id) {
                blur_results[slot]
            } else if let Some(slot) = GLASS_TEXTURES.iter().position(|b| *b == id) {
                glass_results[slot]
            } else if let Some(slot) = LOADER_BLUR_TEXTURES.iter().position(|b| *b == id) {
                loader_results[slot]
            } else if id == slam_ui::results::misses_view::PREVIEW_TEXTURE {
                preview_picture
            } else if id == LOOK_TEXTURE {
                look_picture
            } else if super::look_fade::STILL_TEXTURES.contains(&id) {
                look_stills[usize::from(id == super::look_fade::STILL_TEXTURES[1])]
            } else if id == slam_ui::hud_screen::PREVIEW_TEXTURE {
                hud_picture
            } else if id == slam_ui::hud_editor::COMPONENTS_TEXTURE {
                components
            } else if let Some(slot) = slam_ui::hud_screen::thumb_slot(id) {
                hud_thumbs[slot]
            } else {
                gpu_textures.get(id)
            }
        };
        // A failed draw or present loses one frame; the next one tries again.
        let shapes = r
            .renderer
            .upload(&mut r.device, &self.shapes, &projection, texture);
        let text = r
            .text_renderer
            .upload(&mut r.device, &self.text, &projection, texture);
        let pointer = self.menu_cursor.pointer_pixels();
        // The frame goes into the picture first, and from it to the window.
        if let Some(target) = self.look.target() {
            r.device
                .begin_pass(Some(target), Some(Color { a: 1.0, ..clear }));
        }
        let mut from = (around_end, 0);
        if around_end > 0
            && let Ok(uploaded) = &shapes
        {
            // Pushed first and in the area's units: with the area lifted it covers the
            // whole window.
            r.device.set_surface_area(None);
            let _ = r.renderer.draw_range(
                &mut r.device,
                uploaded,
                &self.shapes,
                0..around_end,
                texture,
            );
            r.device.set_surface_area(everything);
        }
        for (i, &(shapes_end, text_end, play)) in ends[..layers].iter().enumerate() {
            if play {
                // Only the scene of the play on the layer: another one's snapshot would
                // mislead its views.
                if let Some((id, scene, gpu)) = &mut self.scene
                    && scene_on_layers(snapshot, *id)
                    && let Some((shown, hud)) = self.scene_reveal.alphas(info.wait.woke_ns)
                {
                    // Out of the screen before play in its intro it does not rise from
                    // black: its background stood in for it (ADR-0249).
                    let shown = if snapshot.play_soft_start.is_some() {
                        1.0
                    } else {
                        shown
                    };
                    scene.set_reveal(shown, hud);
                    scene.set_hud_hidden(snapshot.hud_hidden);
                    scene.set_exit(snapshot.play_exit);
                    scene.show_leaderboard(snapshot.leaderboard);
                    // Over the screen it enters from (a 200 ms transition), the background
                    // must hide that screen even when fully dimmed.
                    let over_layer = i > 0;
                    scene.set_border(snapshot.playfield_border);
                    // The play in its own part of the window, over what is around it.
                    let play_from = play_around.map_or(from.0, |end| end.max(from.0));
                    if let (Some(area), Ok(uploaded)) = (scaled_play, &shapes) {
                        let _ = r.renderer.draw_range(
                            &mut r.device,
                            uploaded,
                            &self.shapes,
                            from.0..play_from,
                            texture,
                        );
                        r.device.set_surface_area(Some(area));
                    }
                    from.0 = play_from;
                    let pointer = pointer.map(|[x, y]| match scaled_play {
                        Some(area) => [x - area.x as f32, y - area.y as f32],
                        None => [x, y],
                    });
                    scene.draw(
                        gpu,
                        &mut r.device,
                        play_size,
                        info.wait.woke_ns,
                        &snapshot.play,
                        pointer,
                        None,
                        over_layer,
                    );
                    if scaled_play.is_some() {
                        r.device.set_surface_area(everything);
                    }
                }
                // The play's old look, fading over the new one.
                if shapes_end > from.0
                    && let Ok(uploaded) = &shapes
                {
                    let _ = r.renderer.draw_range(
                        &mut r.device,
                        uploaded,
                        &self.shapes,
                        from.0..shapes_end,
                        texture,
                    );
                }
                from = (shapes_end, text_end);
                continue;
            }
            if clips[i].is_some() {
                r.device.set_scissor(clips[i]);
            }
            if let Ok(uploaded) = &shapes {
                let _ = r.renderer.draw_range(
                    &mut r.device,
                    uploaded,
                    &self.shapes,
                    from.0..shapes_end,
                    texture,
                );
            }
            if let Ok(uploaded) = &text {
                let _ = r.text_renderer.draw_range(
                    &mut r.device,
                    uploaded,
                    &self.text,
                    from.1..text_end,
                    texture,
                );
            }
            if clips[i].is_some() {
                r.device.set_scissor(None);
            }
            from = (shapes_end, text_end);
        }
        if let Ok(uploaded) = &shapes {
            let _ = r.renderer.draw_range(
                &mut r.device,
                uploaded,
                &self.shapes,
                overlay_from.0
                    ..look_from
                        .map(|(under, _)| under)
                        .or(leaving_from)
                        .unwrap_or(self.shapes.len() as u32),
                texture,
            );
        }
        if let Ok(uploaded) = &text {
            let _ = r.text_renderer.draw_range(
                &mut r.device,
                uploaded,
                &self.text,
                overlay_from.1..self.text.len() as u32,
                texture,
            );
        }
        if let Some((under, look_from)) = look_from {
            if under < look_from
                && let Ok(uploaded) = &shapes
            {
                let _ = r.renderer.draw_range(
                    &mut r.device,
                    uploaded,
                    &self.shapes,
                    under..look_from,
                    texture,
                );
            }
            if self.look.target().is_some() {
                r.device.begin_pass(None, None);
                self.look.took();
            }
            if let Ok(uploaded) = &shapes {
                let _ = r.renderer.draw_range(
                    &mut r.device,
                    uploaded,
                    &self.shapes,
                    look_from..leaving_from.unwrap_or(self.shapes.len() as u32),
                    texture,
                );
            }
        }
        if let (Some(mut from), Ok(uploaded)) = (leaving_from, &shapes) {
            if everything.is_some() {
                // The exit's black is its first shape: over what is around the area too.
                r.device.set_surface_area(None);
                let _ = r.renderer.draw_range(
                    &mut r.device,
                    uploaded,
                    &self.shapes,
                    from..from + 1,
                    texture,
                );
                r.device.set_surface_area(everything);
                from += 1;
            }
            let _ = r.renderer.draw_range(
                &mut r.device,
                uploaded,
                &self.shapes,
                from..self.shapes.len() as u32,
                texture,
            );
        }
        if !self.outlines.is_empty()
            && let Ok(uploaded) =
                r.outline_renderer
                    .upload(&mut r.device, &self.outlines, &projection, texture)
        {
            let _ = r.outline_renderer.draw_range(
                &mut r.device,
                &uploaded,
                &self.outlines,
                0..self.outlines.len() as u32,
                texture,
            );
        }
        if let Some(camera) = &mut self.camera
            && let Some(name) = camera.due(snapshot.tour)
            && let Some(pixels) = B::read_frame(&mut r.device, window)
        {
            camera.save(name, window.width, window.height, pixels);
        }
        // One atomic load in a frame without a request (ADR-0206).
        // Not on a frame without a surface (minimised): the request waits for a real one.
        if let Some(grabber) = &self.screenshots
            && !window.is_empty()
            && grabber.requested()
        {
            // The whole window, with what is around a scaled picture.
            grabber.grab::<B>(&mut r.device, window);
        }
        let _ = r.device.present();
        self.shown.store(true, Ordering::Release);
    }

    fn stop(&mut self) {
        let Resources {
            mut device,
            mut textures,
            renderer,
            text_renderer,
            outline_renderer,
            blurs,
            glass_blurs,
            loader_blurs,
            ..
        } = self.resources.take().expect("started");
        for slot in blurs.into_iter().chain(glass_blurs).chain(loader_blurs) {
            slot.blur.destroy(&mut device);
        }
        retire(&mut self.scene, &mut self.scene_trash, &mut device);
        retire_incoming(&mut self.incoming, &mut self.scene_trash, &mut device);
        retire_look(&mut self.leaving, &mut self.scene_trash, &mut device);
        self.look.free(&mut device);
        retire_preview(
            &mut self.preview,
            &mut self.preview_still,
            false,
            &mut self.scene_trash,
            &mut device,
        );
        if let Some((still, _)) = self.preview_still.take() {
            device.destroy_render_target(still);
        }
        if let Some(pictures) = &mut self.hud_pictures {
            pictures.clear(&mut device);
        }
        renderer.destroy(&mut device);
        text_renderer.destroy(&mut device);
        outline_renderer.destroy(&mut device);
        for texture in textures.drain() {
            device.destroy_texture(texture);
        }
        self.surface = B::release(device).expect("release the render device");
    }
}

impl<B: render::Backend> View<B> {
    pub(super) fn request_glyphs(&mut self) -> usize {
        glyphs_pending(
            &mut self.glyphs,
            &self.menu,
            &self.song_select,
            &self.results,
            &self.settings,
            |glyphs| self.fps.request_glyphs(glyphs),
            &self.volume,
            &self.toast,
            &self.toolbar,
        )
    }
}

/// Asks `glyphs` for every glyph of the screens' texts; how many are not ready yet.
#[allow(clippy::too_many_arguments)]
pub(super) fn glyphs_pending(
    glyphs: &mut GlyphCache,
    menu: &MenuView,
    song_select: &SongSelectView,
    results: &ResultsView,
    settings: &SettingsView,
    fps: impl FnOnce(&mut GlyphCache) -> usize,
    volume: &VolumeView,
    toast: &slam_ui::toast::ToastView,
    toolbar: &slam_ui::toolbar::ToolbarView,
) -> usize {
    menu.request_glyphs(glyphs)
        + song_select.request_glyphs(glyphs)
        + results.request_glyphs(glyphs)
        + settings.request_glyphs(glyphs)
        + fps(glyphs)
        + volume.request_glyphs(glyphs)
        + toast.request_glyphs(glyphs)
        + toolbar.request_glyphs(glyphs)
}

/// The skin's stable look for the results layouts' pictures (ADR-0303), whatever layout the
/// settings choose: `None` while its images are not in or it has no `ranking-panel`.
fn stable_look(
    view: &crate::ranking_skin::RankingView,
    ranking: &crate::ranking_skin::RankingSkin,
) -> Option<slam_ui::results::stable::StableSkin> {
    let mut ranking = *ranking;
    ranking.choice = slam_ui::results::choice::ResultsChoice::Stable;
    view.resolve(&ranking)
}

/// The beatmap's background under a results picture in `rect`, as under the results screen
/// (ADR-0313): dimmed as under SLAM's parts, as it is under stable's look otherwise.
#[allow(clippy::too_many_arguments)]
fn push_picture_background(
    shapes: &mut ShapeBatch,
    backgrounds: Option<&(TextureUploads, BackgroundFade)>,
    white: slam_render::atlas::AtlasRegion,
    rect: slam_ui::menu::Rect,
    alpha: f32,
    now_ns: u64,
    dim: Option<Color>,
) {
    let Some((uploads, fade)) = backgrounds else {
        return;
    };
    if alpha <= 0.0 || rect.width <= 0.0 || rect.height <= 0.0 {
        return;
    }
    let first = shapes.len();
    fade.push(
        shapes,
        rect.width,
        rect.height,
        now_ns,
        alpha,
        1.0,
        |h| match uploads.get(h) {
            TextureState::Ready(region) => Some(region),
            _ => None,
        },
    );
    if let Some(colour) = dim {
        shapes.push_shape(&slam_render::shape::Shape::new(
            white.texture,
            white.uv,
            [0.0, 0.0],
            [rect.width, rect.height],
            Color {
                a: RESULTS_B_DIM * alpha,
                ..colour
            },
        ));
    }
    let map = slam_render::sprite::Affine::about([0.0, 0.0], 1.0, 0.0, [rect.x, rect.y]);
    shapes.transform_from(first, &map, [1.0; 4]);
    shapes.clip_x_from(first, rect.x, rect.x + rect.width);
    shapes.clip_y_from(first, rect.y, rect.y + rect.height);
}
