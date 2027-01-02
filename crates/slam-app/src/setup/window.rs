//! The installer's window: the game's own renderer and input around [`Setup`] (ADR-0284).

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use slam_engine::clock::now_ns;
use slam_engine::limiter::LimiterMode;
use slam_engine::{Draw, Engine, EngineConfig, FrameInfo, TickInfo, Update};
use slam_input::{
    FolderDialog, FolderPick, FreeSizeHandle, InputEvent, InputKind, InputWindow, MouseButton,
    PriorityRequest, QuitHandle, TickMapper, WindowScale, event_ring, sdl_ticks_ns,
};
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{SHAPE_LAYOUT, ShapeBatch};
use slam_render::sprite::{DEFAULT_SLOTS, Projection, SpriteBatch, SpriteRenderer};
use slam_render::textures::Textures;
use slam_render::{Device, shaders};
use slam_text::{FontRegistry, GlyphAtlasConfig, GlyphCache, glyph_atlas};
use slam_ui::i18n::Localizer;
use slam_ui::menu::LogoArt;
use slam_ui::theme::Theme;
use slam_ui::welcome::{
    MAX_WELCOME_GLYPHS, MAX_WELCOME_SHAPES, Page, Welcome, WelcomeContent, WelcomeEvent,
    WelcomeFrame, WelcomeView,
};

use super::steps::{Request, Setup};
use super::tour::Tour;
use super::work::{Answer, Env, Work};
use crate::backend::{self as render, Backend, Opened, Renderer, WindowKind, WithBackend};
use crate::bench::QuitOnDrop;
use crate::failure::Failure;
use crate::play::{pack_size, unpack_size};

const WIDTH: i32 = 920;
const HEIGHT: i32 = 580;
/// Smaller than this the texts are too small to read.
const LEAST: [i32; 2] = [644, 406];
/// How long after its first frame the window has surely been placed.
const PLACED: Duration = Duration::from_millis(300);
const RATE_HZ: f64 = 240.0;

const KEY_RETURN: u16 = 40;
const KEY_ESCAPE: u16 = 41;
const KEY_KEYPAD_ENTER: u16 = 88;

/// Opens the installer and runs it to its end.
pub fn run() -> Result<(), (Failure, &'static str)> {
    let mut language = crate::i18n::system_language();
    run_in(&mut language).map_err(|error| (error, language))
}

fn run_in(language: &mut &'static str) -> Result<(), Failure> {
    let env = Env::detect()
        .ok_or_else(|| Failure::known("setup-error-dirs", "the player's folders are unknown"))?;
    let folder = super::default_folder()
        .ok_or_else(|| Failure::known("setup-error-folder", "the usual folder is unknown"))?;
    let video_driver = crate::settings::load(&env.usual.config.join(crate::settings::FILE_NAME))
        .settings
        .window
        .video_driver;
    let setup = Setup::new(&env, folder);
    *language = setup.language;
    let localizer =
        Localizer::builtin().map_err(|e| Failure::new("error-language").with_detail(e))?;
    localizer
        .set_language(setup.language)
        .map_err(|e| Failure::new("error-language").with_detail(e))?;
    let title = localizer.format("setup-title", None).into_owned();
    let work = Work::spawn(env).map_err(|e| Failure::new("setup-error-worker").with_detail(e))?;
    // As in the game, if the player has it set.
    slam_input::set_video_driver(video_driver);
    let window = |kind| {
        match kind {
            WindowKind::OpenGl => InputWindow::new_opengl(&title, WIDTH, HEIGHT),
            WindowKind::Native => InputWindow::new(&title, WIDTH, HEIGHT),
        }
        .map_err(|e| e.to_string())
    };
    let app = App {
        language,
        setup,
        work,
        localizer,
    };
    let start = render::run(Renderer::Auto, PriorityRequest::Default, window, app)
        .map_err(|e| Failure::new("error-display").with_detail(e))??;
    if let Some(exe) = start {
        launch(&exe).map_err(|e| Failure::new("setup-error-launch").with_detail(e).at(&exe))?;
    }
    Ok(())
}

/// Starts the installed game on its own: it outlives this window and the terminal it may
/// have come from.
fn launch(exe: &Path) -> std::io::Result<()> {
    let mut command = Command::new(exe);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // What this AppImage was told about itself is not about the other one.
    for name in ["APPIMAGE", "APPDIR", "ARGV0", "OWD"] {
        command.env_remove(name);
    }
    #[cfg(target_os = "linux")]
    if !super::links::linux::has_fuse() {
        command.env("APPIMAGE_EXTRACT_AND_RUN", "1");
    }
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command.spawn().map(drop)
}

struct App<'a> {
    language: &'a mut &'static str,
    setup: Setup,
    work: Work,
    localizer: Localizer,
}

impl WithBackend for App<'_> {
    type Output = Result<Option<std::path::PathBuf>, Failure>;

    fn run<B: Backend>(self, mut window: InputWindow, opened: Opened<B>) -> Self::Output {
        let registry = Arc::new(FontRegistry::with_builtin());
        let glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(opened.limits))
            .map_err(|e| Failure::new("error-fonts").with_detail(e))?;
        let theme = Theme::default();
        let (tour, shots) = Tour::from_env().unzip();
        let (width, height) = opened.size_in_pixels;
        let size = Arc::new(AtomicU64::new(pack_size(width, height)));
        let quit = Arc::new(AtomicBool::new(false));
        // It opens floating wherever windows are tiled, and may be resized after that.
        let free = window.fix_size(LEAST);
        let drawn = Arc::new(AtomicBool::new(false));
        let (pick_tx, picks) = channel();
        let host = Host {
            language: self.setup.language,
            settings: window.window_settings(),
            setup: self.setup,
            work: self.work,
            localizer: self.localizer,
            registry,
            theme,
            window: Welcome::default(),
            page: None,
            size: Arc::clone(&size),
            laid_out: 0,
            cursor: [0.0; 2],
            scale: window.window_scale(),
            dialog: window.folder_dialog(),
            pick_tx: Mutex::new(pick_tx),
            picks,
            quit: Arc::clone(&quit),
            start: None,
            work_gone: false,
            tour,
        };
        let view = View {
            surface: Some(opened.surface),
            resources: None,
            theme,
            glyphs,
            shapes: ShapeBatch::with_capacity(MAX_WELCOME_SHAPES),
            text: SpriteBatch::with_capacity(MAX_WELCOME_GLYPHS),
            size,
            drawn: Arc::clone(&drawn),
            failed: false,
            shots: shots.map(|folder| (folder, 0)),
            _quit: QuitOnDrop(window.quit_handle()),
        };
        let (mut sink, source) = event_ring(1024);
        let engine = Engine::spawn(
            EngineConfig {
                update_hz: RATE_HZ,
                draw: LimiterMode::Hz(RATE_HZ),
                ..EngineConfig::default()
            },
            host,
            view,
            Shown::default(),
            source,
        )
        .map_err(|e| Failure::new("error-engine").with_detail(e))?;
        sink.set_notify(engine.waker().as_notify());
        let closed = Arc::new(AtomicBool::new(false));
        let watcher = watch(
            window.quit_handle(),
            quit,
            engine.ended(),
            Arc::clone(&closed),
            (free, drawn),
        );
        let mut mapper = TickMapper::new(now_ns, sdl_ticks_ns);
        let ran = window.run(&mut sink, &mut mapper);
        closed.store(true, Ordering::Relaxed);
        let _ = watcher.join();
        let slam_engine::Stopped {
            update: host, draw, ..
        } = engine.shutdown();
        // The surface goes before the window.
        drop(draw);
        window.hide();
        *self.language = host.setup.language;
        let start = host.start.clone();
        // Work under way is taken back before the process ends.
        drop(host);
        drop(window);
        ran.map_err(|e| Failure::new("error-window").with_detail(e))?;
        Ok(start)
    }
}

/// Closes the window once the installer is done or a thread of the engine is gone, and frees
/// its size once it has been on the screen.
fn watch(
    quit: QuitHandle,
    wanted: Arc<AtomicBool>,
    ended: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    (free, drawn): (FreeSizeHandle, Arc<AtomicBool>),
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut since = None;
        let mut freed = false;
        while !closed.load(Ordering::Relaxed) {
            if drawn.load(Ordering::Relaxed) && !freed {
                let since = *since.get_or_insert_with(Instant::now);
                freed = since.elapsed() >= PLACED && free.request();
            }
            let now = wanted.load(Ordering::Relaxed) || ended.load(Ordering::Acquire);
            if now && quit.request() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    })
}

/// What the draw side shows.
#[derive(Clone, Debug, Default)]
struct Shown {
    content: Option<Arc<WelcomeContent>>,
    leaving: Option<Arc<WelcomeContent>>,
    swapped: Option<Arc<WelcomeContent>>,
    frame: WelcomeFrame,
    /// How many pictures the tour has asked for.
    shots: u32,
}

struct Host {
    settings: slam_input::WindowSettings,
    setup: Setup,
    work: Work,
    localizer: Localizer,
    language: &'static str,
    registry: Arc<FontRegistry>,
    theme: Theme,
    window: Welcome,
    page: Option<Page>,
    size: Arc<AtomicU64>,
    laid_out: u64,
    /// In pixels.
    cursor: [f32; 2],
    scale: WindowScale,
    dialog: FolderDialog,
    pick_tx: Mutex<Sender<FolderPick>>,
    picks: Receiver<FolderPick>,
    quit: Arc<AtomicBool>,
    start: Option<std::path::PathBuf>,
    work_gone: bool,
    tour: Option<Tour>,
}

impl Host {
    fn ask(&mut self, event: WelcomeEvent) {
        match self.setup.event(event) {
            None => {}
            Some(Request::PickFolder(from)) => {
                if let Ok(tell) = self.pick_tx.lock() {
                    let tell = tell.clone();
                    let done = Box::new(move |pick| drop(tell.send(pick)));
                    self.dialog.open(Some(&from), done);
                }
            }
            Some(Request::Close) => self.quit.store(true, Ordering::Relaxed),
            Some(Request::Start(exe)) => {
                self.start = Some(exe);
                self.quit.store(true, Ordering::Relaxed);
            }
        }
    }

    fn input(&mut self, event: &InputEvent, now_ns: u64) {
        let asked = match event.kind {
            InputKind::MouseMove { x, y } => {
                let scale = self.scale.pixels_per_point();
                self.cursor = [x * scale, y * scale];
                self.window.pointer(self.cursor, now_ns)
            }
            InputKind::MouseButton {
                button: MouseButton::Left,
                down: true,
            } => self.window.press(self.cursor, now_ns),
            InputKind::MouseButton {
                button: MouseButton::Left,
                down: false,
            } => self.window.release(self.cursor, now_ns),
            InputKind::Key {
                scancode: KEY_RETURN | KEY_KEYPAD_ENTER,
                down,
            } => {
                use slam_ui::welcome::Action;
                match self.page.as_ref().map(|page| page.action) {
                    Some(Action::Hold) => self.window.hold_key(down, now_ns),
                    Some(Action::Primary) if down => Some(WelcomeEvent::Next),
                    _ => None,
                }
            }
            InputKind::Key {
                scancode: KEY_ESCAPE,
                down: true,
            } => Some(WelcomeEvent::Close),
            _ => None,
        };
        if let Some(asked) = asked {
            self.ask(asked);
        }
    }

    /// Lays the page out again if it or the window has changed.
    fn lay_out(&mut self, now_ns: u64) {
        let size = self.size.load(Ordering::Relaxed);
        if !self.setup.take_changed() && size == self.laid_out {
            return;
        }
        let language = self.setup.language;
        if self.language != language {
            self.language = language;
            if let Err(e) = self.localizer.set_language(language) {
                tracing::warn!("install: {e}");
            } else {
                self.settings
                    .set_title(&self.localizer.format("setup-title", None));
            }
        }
        let page = self.setup.page(&self.localizer);
        if size == self.laid_out && self.page.as_ref() == Some(&page) {
            return;
        }
        let (width, height) = unpack_size(size);
        if width == 0 || height == 0 {
            return;
        }
        let content = Arc::new(WelcomeContent::new(
            &page,
            Arc::clone(&self.registry),
            &self.theme,
            width as f32,
            height as f32,
        ));
        if self.window.is_open() {
            self.window.show(content, now_ns);
        } else {
            self.window.open(content, now_ns, &self.theme);
        }
        self.laid_out = size;
        self.page = Some(page);
    }
}

impl Update for Host {
    type Snapshot = Shown;

    /// Lays out and talks to its thread: this window has no play to keep on time.
    fn tick(&mut self, info: &TickInfo, events: &[InputEvent], shown: &mut Shown) {
        let now_ns = info.now_ns;
        for event in events {
            self.input(event, now_ns);
        }
        if let Some(event) = self.window.update(now_ns) {
            self.ask(event);
        }
        while let Ok(pick) = self.picks.try_recv() {
            self.setup.picked(pick);
        }
        loop {
            match self.work.poll() {
                Ok(answer) => self.setup.answered(answer),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    // It ended with a panic, which the log has: nobody works any more.
                    if !self.work_gone && !self.setup.closable() {
                        self.work_gone = true;
                        let e = crate::failure::Failure::new("setup-error-worker");
                        self.setup.answered(Answer::Done(Some(Err(e))));
                    }
                    break;
                }
            }
        }
        for job in self.setup.take_jobs() {
            self.work.ask(job);
        }
        if self.setup.take_cancel() {
            self.work.cancel();
        }
        if let Some(tour) = &mut self.tour {
            let event = tour.next(&self.setup.screen, now_ns);
            shown.shots = tour.shots;
            if let Some(event) = event {
                self.ask(event);
            }
        }
        self.lay_out(now_ns);
        shown.content = self.window.content().cloned();
        shown.leaving = self.window.leaving(now_ns, &self.theme).cloned();
        shown.swapped = self.window.swapped(now_ns, &self.theme).cloned();
        shown.frame = self.window.frame(now_ns, &self.theme);
    }
}

struct Resources<D: Device> {
    device: D,
    textures: Textures<D::Texture>,
    shapes: SpriteRenderer<D>,
    text: SpriteRenderer<D>,
    white: AtlasRegion,
    flags: slam_ui::welcome::Flags,
    logo: Option<LogoArt>,
}

struct View<B: Backend> {
    surface: Option<B>,
    resources: Option<Resources<B::Device>>,
    theme: Theme,
    glyphs: GlyphCache,
    shapes: ShapeBatch,
    text: SpriteBatch,
    size: Arc<AtomicU64>,
    /// The page has been on the screen.
    drawn: Arc<AtomicBool>,
    /// A frame could not be drawn, which the log has.
    failed: bool,
    /// Where the tour's pictures go, and how many there are.
    shots: Option<(std::path::PathBuf, u32)>,
    _quit: QuitOnDrop,
}

impl<B: Backend> Draw<Shown> for View<B> {
    fn start(&mut self) {
        // The window thread made a device on this surface already.
        let surface = self.surface.take().expect("surface is set before start");
        let mut device = surface.create_device().expect("render device");
        let shapes = SpriteRenderer::with_layout(
            &mut device,
            DEFAULT_SLOTS,
            &shaders::UI_SHAPE,
            SHAPE_LAYOUT,
        )
        .expect("renderer");
        let text = SpriteRenderer::with_shader(&mut device, DEFAULT_SLOTS, &shaders::MSDF)
            .expect("text renderer");
        let mut textures = Textures::with_capacity(16);
        let (white, flags) =
            crate::ui_atlas::upload(&mut device, &mut textures).expect("white square");
        let logo = crate::logo_art::upload(&mut device, &mut textures).map(|(_, art)| art);
        self.resources = Some(Resources {
            device,
            textures,
            shapes,
            text,
            white,
            flags,
            logo,
        });
    }

    fn frame(&mut self, _: &FrameInfo, shown: &Shown) {
        let r = self.resources.as_mut().expect("started");
        self.glyphs.process(&mut r.device, &mut r.textures);
        let size = r.device.begin_frame(self.theme.bg[0]);
        if !size.is_empty() {
            self.size
                .store(pack_size(size.width, size.height), Ordering::Relaxed);
        }
        self.shapes.clear();
        self.text.clear();
        if let Some(content) = &shown.content {
            WelcomeView::new(self.theme).with_flags(r.flags).push(
                &mut self.shapes,
                &mut self.text,
                &mut self.glyphs,
                &shown.frame,
                content,
                shown.leaving.as_deref(),
                shown.swapped.as_deref(),
                r.logo.as_ref(),
                &|_, _| None,
                r.white,
            );
        }
        // Each frame anew: without it they run out of buffers after a few.
        r.shapes.begin_frame();
        r.text.begin_frame();
        let projection = Projection::pixels(size);
        let textures = &r.textures;
        let texture = |id| textures.get(id);
        let drawn = r
            .shapes
            .draw(&mut r.device, &self.shapes, &projection, texture)
            .and_then(|_| r.text.draw(&mut r.device, &self.text, &projection, texture));
        if let Err(e) = drawn
            && !self.failed
        {
            // Once: the next frames would say the same.
            self.failed = true;
            tracing::error!("install: cannot draw: {e}");
        }
        if let Some((folder, taken)) = &mut self.shots
            && *taken < shown.shots
        {
            *taken = shown.shots;
            if let Some(pixels) = B::read_frame(&mut r.device, size) {
                let frame = crate::screenshot::Frame {
                    width: size.width,
                    height: size.height,
                    pixels,
                };
                if let Err(e) = frame.write_png(&folder.join(format!("setup-{taken}.png"))) {
                    tracing::warn!("install: no picture: {e}");
                }
            }
        }
        let _ = r.device.present();
        if shown.content.is_some() {
            self.drawn.store(true, Ordering::Relaxed);
        }
    }

    fn stop(&mut self) {
        let Resources {
            mut device,
            mut textures,
            shapes,
            text,
            ..
        } = self.resources.take().expect("started");
        shapes.destroy(&mut device);
        text.destroy(&mut device);
        for texture in textures.drain() {
            device.destroy_texture(texture);
        }
        self.surface = B::release(device).expect("release the render device");
    }
}
