//! A see-through surface over the desktop for the startup intro (ADR-0256), on Wayland
//! compositors with `wlr-layer-shell`. The game's window stays hidden meanwhile; once the
//! picture hides everything behind it, the window is shown underneath and takes over, so
//! that it is never seen opening.
//!
//! The main thread owns both windows ([`Overlay`]); the draw thread draws into one at a time
//! with the same context ([`Cover`]). They agree through [`Link`].

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use sdl3_sys::events::{SDL_Event, SDL_PushEvent, SDL_UserEvent};
use sdl3_sys::video::{SDL_DisplayID, SDL_Window, SDL_WindowID};

use crate::gl::PixelSize;

/// The `code` of a wake event of a [`Link`].
const OVERLAY_CODE: i32 = 3;

/// How long the overlay stays over the window after its first frame: compositors animate a
/// window opening.
const SETTLE_NS: u64 = 500_000_000;

/// How far the hand-over is: written by one thread at a time, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Stage {
    /// The overlay alone is shown.
    Covering = 0,
    /// The draw thread asks for the window.
    WindowWanted = 1,
    /// The main thread has shown it.
    WindowShown = 2,
    /// The draw thread draws into the window for good: the overlay may go.
    Uncovered = 3,
}

/// What the two threads share.
pub(crate) struct Link {
    stage: AtomicU8,
    alive: Arc<Mutex<bool>>,
    wake_event: u32,
}

impl Link {
    fn new(alive: Arc<Mutex<bool>>, wake_event: u32) -> Link {
        Link {
            stage: AtomicU8::new(Stage::Covering as u8),
            alive,
            wake_event,
        }
    }

    fn is(&self, stage: Stage) -> bool {
        self.stage.load(Ordering::Acquire) == stage as u8
    }

    fn set(&self, stage: Stage) {
        self.stage.store(stage as u8, Ordering::Release);
    }

    /// Sets `stage` and wakes the main thread. Takes a lock: twice in the program's life.
    fn ask(&self, stage: Stage) {
        self.set(stage);
        let alive = self.alive.lock().unwrap_or_else(PoisonError::into_inner);
        if !*alive || self.wake_event == 0 {
            return;
        }
        let mut event = SDL_Event {
            user: SDL_UserEvent {
                r#type: self.wake_event,
                code: OVERLAY_CODE,
                ..Default::default()
            },
        };
        // SAFETY: SDL is initialised while `alive` is set, and the window's drop waits for
        // this lock before shutting SDL down. SDL_PushEvent is thread-safe.
        unsafe { SDL_PushEvent(&mut event) };
    }
}

/// Where the draw thread's next frame goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Overlay,
    Window,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// Drawing into the overlay, the window not asked for.
    Covering,
    /// The window is asked for.
    Waiting,
    /// This frame goes into the window, so that the compositor shows it.
    FirstFrame,
    /// Back in the overlay until this time, while the window opens underneath.
    Settling(u64),
    /// This frame goes into the window; the overlay goes after it.
    LastFrame,
    /// The overlay is gone.
    Done,
}

/// The draw thread's side.
pub(crate) struct Cover {
    pub(crate) window: *mut SDL_Window,
    pub(crate) size: Arc<PixelSize>,
    link: Arc<Link>,
    phase: Phase,
}

impl Cover {
    /// Moves on by a frame at `now_ns` and says where it goes; `opaque`: its picture hides
    /// everything behind it.
    pub(crate) fn advance(&mut self, opaque: bool, now_ns: u64) -> Target {
        self.phase = match self.phase {
            Phase::Covering if opaque => {
                self.link.ask(Stage::WindowWanted);
                Phase::Waiting
            }
            Phase::Waiting if self.link.is(Stage::WindowShown) => Phase::FirstFrame,
            Phase::FirstFrame => Phase::Settling(now_ns + SETTLE_NS),
            Phase::Settling(until) if now_ns >= until => Phase::LastFrame,
            Phase::LastFrame => {
                self.link.ask(Stage::Uncovered);
                Phase::Done
            }
            phase => phase,
        };
        self.target()
    }

    pub(crate) fn target(&self) -> Target {
        match self.phase {
            Phase::Covering | Phase::Waiting | Phase::Settling(_) => Target::Overlay,
            Phase::FirstFrame | Phase::LastFrame | Phase::Done => Target::Window,
        }
    }

    /// Whether the frame is to be drawn at the overlay's size: the window's own is not known
    /// yet for its first frame, which nobody sees, and the interface must not be laid out
    /// anew for it.
    pub(crate) fn has_overlay_size(&self) -> bool {
        self.target() == Target::Overlay || self.phase == Phase::FirstFrame
    }

    pub(crate) fn is_done(&self) -> bool {
        self.phase == Phase::Done
    }
}

/// What the main thread does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// Show the window, then call [`Overlay::window_shown`].
    ShowWindow,
    /// Drop the overlay.
    Close,
}

/// The main thread's side: the surface and its SDL window, destroyed with it.
pub(crate) struct Overlay {
    /// Declared first: the role goes before the surface. `None` once taken off the screen.
    #[cfg(target_os = "linux")]
    layer: Option<wayland::LayerSurface>,
    window: SdlWindow,
    id: SDL_WindowID,
    size: Arc<PixelSize>,
    link: Arc<Link>,
}

/// An SDL window destroyed on drop.
struct SdlWindow(*mut SDL_Window);

impl Drop for SdlWindow {
    fn drop(&mut self) {
        // SAFETY: created by `Overlay::open` on the thread that owns SDL, where the overlay
        // is dropped too, before SDL shuts down; destroyed once.
        unsafe { sdl3_sys::video::SDL_DestroyWindow(self.0) };
    }
}

impl Overlay {
    /// Opens the overlay over `display`, or over the display the compositor picks. Nothing
    /// shows until its first frame. Call on the thread that initialised SDL, with a wake
    /// event registered.
    #[cfg(target_os = "linux")]
    pub(crate) fn open(
        display: Option<SDL_DisplayID>,
        alive: Arc<Mutex<bool>>,
        wake_event: u32,
    ) -> Result<Overlay, String> {
        if wake_event == 0 {
            return Err("the draw thread could not wake the window".into());
        }
        let window = wayland::create_window()?;
        let layer = wayland::LayerSurface::new(window.0, display)?;
        let (width, height) = layer.size();
        // SAFETY: `window` is valid, on the thread that initialised SDL.
        if !unsafe { sdl3_sys::video::SDL_SetWindowSize(window.0, width, height) } {
            return Err(crate::window::sdl_error());
        }
        let overlay = Overlay {
            layer: Some(layer),
            // SAFETY: `window` is valid.
            id: unsafe { sdl3_sys::video::SDL_GetWindowID(window.0) },
            window,
            size: Arc::default(),
            link: Arc::new(Link::new(alive, wake_event)),
        };
        overlay.store_size();
        Ok(overlay)
    }

    #[cfg(not(target_os = "linux"))]
    pub(crate) fn open(
        _: Option<SDL_DisplayID>,
        _: Arc<Mutex<bool>>,
        _: u32,
    ) -> Result<Overlay, String> {
        Err("no see-through surface on this system yet".into())
    }

    /// The draw thread's side. Only one is made.
    pub(crate) fn cover(&self) -> Cover {
        Cover {
            window: self.window.0,
            size: Arc::clone(&self.size),
            link: Arc::clone(&self.link),
            phase: Phase::Covering,
        }
    }

    pub(crate) fn id(&self) -> SDL_WindowID {
        self.id
    }

    /// Publishes the drawable size, after it changed.
    pub(crate) fn store_size(&self) {
        let (mut w, mut h) = (0, 0);
        // SAFETY: the window is valid; `w` and `h` are valid out pointers.
        if unsafe { sdl3_sys::video::SDL_GetWindowSizeInPixels(self.window.0, &mut w, &mut h) } {
            self.size.store(w, h);
        }
    }

    /// What the draw thread waits for.
    pub(crate) fn step(&self) -> Option<Step> {
        if self.link.is(Stage::WindowWanted) {
            Some(Step::ShowWindow)
        } else if self.link.is(Stage::Uncovered) {
            Some(Step::Close)
        } else {
            None
        }
    }

    /// Never takes the keyboard, or gives it back.
    pub(crate) fn leave_keyboard(&self) {
        #[cfg(target_os = "linux")]
        if let Some(layer) = &self.layer {
            layer.release_keyboard();
        }
    }

    /// The window is shown: it takes the keyboard.
    pub(crate) fn window_shown(&self) {
        self.leave_keyboard();
        self.link.set(Stage::WindowShown);
    }

    /// Follows what the compositor says of the surface. Returns false once it is off the
    /// screen: the compositor closed it (its display is gone).
    #[cfg(target_os = "linux")]
    pub(crate) fn poll(&mut self) -> bool {
        let Some(layer) = &mut self.layer else {
            return false;
        };
        match layer.poll() {
            wayland::News::None => true,
            wayland::News::Size((width, height)) => {
                // SAFETY: the window is valid, on the thread that initialised SDL.
                unsafe { sdl3_sys::video::SDL_SetWindowSize(self.window.0, width, height) };
                self.store_size();
                true
            }
            wayland::News::Closed => {
                self.take_off();
                false
            }
        }
    }

    #[cfg(not(target_os = "linux"))]
    pub(crate) fn poll(&mut self) -> bool {
        true
    }

    /// Takes the picture off the screen and gives the keyboard back, whatever the draw
    /// thread is doing: its window and surface stay for it to draw into, unseen.
    pub(crate) fn take_off(&mut self) {
        #[cfg(target_os = "linux")]
        {
            self.layer = None;
        }
    }

    /// Takes the picture off the screen and leaks the window, which a [`Cover`] may still
    /// point at.
    pub(crate) fn abandon(mut self) {
        self.take_off();
        std::mem::forget(self.window);
    }
}

#[cfg(target_os = "linux")]
mod wayland {
    use std::ffi::c_void;
    use std::ptr;

    use sdl3_sys::properties::{
        SDL_CreateProperties, SDL_DestroyProperties, SDL_GetPointerProperty,
        SDL_SetBooleanProperty, SDL_SetNumberProperty,
    };
    use sdl3_sys::video::{
        SDL_CreateWindowWithProperties, SDL_DisplayID, SDL_GetDisplayProperties,
        SDL_GetWindowProperties, SDL_PROP_DISPLAY_WAYLAND_WL_OUTPUT_POINTER,
        SDL_PROP_WINDOW_CREATE_HEIGHT_NUMBER, SDL_PROP_WINDOW_CREATE_HIGH_PIXEL_DENSITY_BOOLEAN,
        SDL_PROP_WINDOW_CREATE_OPENGL_BOOLEAN, SDL_PROP_WINDOW_CREATE_TRANSPARENT_BOOLEAN,
        SDL_PROP_WINDOW_CREATE_WAYLAND_SURFACE_ROLE_CUSTOM_BOOLEAN,
        SDL_PROP_WINDOW_CREATE_WIDTH_NUMBER, SDL_PROP_WINDOW_WAYLAND_DISPLAY_POINTER,
        SDL_PROP_WINDOW_WAYLAND_SURFACE_POINTER, SDL_Window,
    };
    use wayland_client::backend::{Backend, ObjectId};
    use wayland_client::globals::{GlobalListContents, registry_queue_init};
    use wayland_client::protocol::{wl_output::WlOutput, wl_registry, wl_surface::WlSurface};
    use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop};
    use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::{
        Layer, ZwlrLayerShellV1,
    };
    use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::{
        self, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1,
    };

    use super::SdlWindow;
    use crate::window::sdl_error;

    /// Roundtrips waited for the surface's first size.
    const CONFIGURE_TRIES: usize = 5;

    /// A see-through OpenGL window whose surface has no role yet.
    pub(super) fn create_window() -> Result<SdlWindow, String> {
        // SAFETY: SDL is initialised on this thread (the caller holds a window); the names
        // are valid C strings, and the properties are destroyed once.
        let window = unsafe {
            let props = SDL_CreateProperties();
            for name in [
                SDL_PROP_WINDOW_CREATE_WAYLAND_SURFACE_ROLE_CUSTOM_BOOLEAN,
                SDL_PROP_WINDOW_CREATE_OPENGL_BOOLEAN,
                SDL_PROP_WINDOW_CREATE_TRANSPARENT_BOOLEAN,
                SDL_PROP_WINDOW_CREATE_HIGH_PIXEL_DENSITY_BOOLEAN,
            ] {
                SDL_SetBooleanProperty(props, name, true);
            }
            // Until the compositor gives the size.
            SDL_SetNumberProperty(props, SDL_PROP_WINDOW_CREATE_WIDTH_NUMBER, 640);
            SDL_SetNumberProperty(props, SDL_PROP_WINDOW_CREATE_HEIGHT_NUMBER, 360);
            let window = SDL_CreateWindowWithProperties(props);
            SDL_DestroyProperties(props);
            window
        };
        if window.is_null() {
            return Err(sdl_error());
        }
        Ok(SdlWindow(window))
    }

    #[derive(Default)]
    struct State {
        /// Given since it was last taken.
        size: Option<(u32, u32)>,
        closed: bool,
    }

    impl State {
        fn take_size(&mut self) -> Option<(i32, i32)> {
            let (w, h) = self.size.take()?;
            let size = (i32::try_from(w).ok()?, i32::try_from(h).ok()?);
            (size.0 > 0 && size.1 > 0).then_some(size)
        }
    }

    /// What the compositor said since the last look.
    pub(super) enum News {
        None,
        Size((i32, i32)),
        Closed,
    }

    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
        fn event(
            _: &mut Self,
            _: &wl_registry::WlRegistry,
            _: wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<ZwlrLayerSurfaceV1, ()> for State {
        fn event(
            state: &mut Self,
            surface: &ZwlrLayerSurfaceV1,
            event: zwlr_layer_surface_v1::Event,
            (): &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            match event {
                zwlr_layer_surface_v1::Event::Configure {
                    serial,
                    width,
                    height,
                } => {
                    surface.ack_configure(serial);
                    state.size = Some((width, height));
                }
                zwlr_layer_surface_v1::Event::Closed => state.closed = true,
                _ => {}
            }
        }
    }

    delegate_noop!(State: ZwlrLayerShellV1);

    /// The surface's role: over everything on one display, the panels too.
    pub(super) struct LayerSurface {
        role: ZwlrLayerSurfaceV1,
        shell: ZwlrLayerShellV1,
        connection: Connection,
        queue: EventQueue<State>,
        state: State,
        size: (i32, i32),
    }

    impl LayerSurface {
        /// Gives `window`'s surface the role and waits for its size. `window` is from
        /// [`create_window`]; its first frame shows it.
        pub(super) fn new(
            window: *mut SDL_Window,
            display: Option<SDL_DisplayID>,
        ) -> Result<LayerSurface, String> {
            // SAFETY: the window is valid and SDL is initialised on this thread; the names
            // are valid C strings. A missing property gives null.
            let (wl_display, wl_surface, wl_output) = unsafe {
                let props = SDL_GetWindowProperties(window);
                let get = |name| SDL_GetPointerProperty(props, name, ptr::null_mut());
                let output = display.map_or(ptr::null_mut(), |id| {
                    SDL_GetPointerProperty(
                        SDL_GetDisplayProperties(id),
                        SDL_PROP_DISPLAY_WAYLAND_WL_OUTPUT_POINTER,
                        ptr::null_mut(),
                    )
                });
                (
                    get(SDL_PROP_WINDOW_WAYLAND_DISPLAY_POINTER),
                    get(SDL_PROP_WINDOW_WAYLAND_SURFACE_POINTER),
                    output,
                )
            };
            if wl_display.is_null() || wl_surface.is_null() {
                return Err("SDL gives no Wayland surface".into());
            }
            // SAFETY: SDL's `wl_display`, connected for as long as SDL is initialised, which
            // outlives this object (it goes before the window).
            let connection = Connection::from_backend(unsafe {
                Backend::from_foreign_display(wl_display.cast())
            });
            let (globals, mut queue) =
                registry_queue_init::<State>(&connection).map_err(|e| e.to_string())?;
            let handle = queue.handle();
            let shell: ZwlrLayerShellV1 = globals
                .bind(&handle, 1..=4, ())
                .map_err(|e| e.to_string())?;
            let surface: WlSurface = foreign(&connection, wl_surface)?;
            let output: Option<WlOutput> = (!wl_output.is_null())
                .then(|| foreign(&connection, wl_output))
                .transpose()?;
            let role = shell.get_layer_surface(
                &surface,
                output.as_ref(),
                Layer::Overlay,
                "slam-intro".into(),
                &handle,
                (),
            );
            role.set_anchor(Anchor::all());
            // Over the panels too, rather than beside them.
            role.set_exclusive_zone(-1);
            // A key must skip the intro.
            role.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
            surface.commit();
            let mut state = State::default();
            for _ in 0..CONFIGURE_TRIES {
                queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
                if state.size.is_some() {
                    break;
                }
            }
            let Some(size) = state.take_size() else {
                role.destroy();
                return Err("the compositor gave the surface no size".into());
            };
            Ok(LayerSurface {
                role,
                shell,
                connection,
                queue,
                state,
                size,
            })
        }

        pub(super) fn size(&self) -> (i32, i32) {
            self.size
        }

        /// Handles the events SDL's loop has read for this surface. Never waits.
        pub(super) fn poll(&mut self) -> News {
            if self.queue.dispatch_pending(&mut self.state).is_err() || self.state.closed {
                return News::Closed;
            }
            match self.state.take_size() {
                Some(size) if size != self.size => {
                    self.size = size;
                    News::Size(size)
                }
                _ => News::None,
            }
        }

        /// Lets another window have the keyboard. Takes effect with the next frame.
        pub(super) fn release_keyboard(&self) {
            self.role
                .set_keyboard_interactivity(KeyboardInteractivity::None);
            let _ = self.connection.flush();
        }
    }

    impl Drop for LayerSurface {
        fn drop(&mut self) {
            self.role.destroy();
            if self.shell.version() >= 3 {
                self.shell.destroy();
            }
            let _ = self.connection.flush();
        }
    }

    /// SDL's object `proxy` as one of this connection's.
    fn foreign<P: Proxy>(connection: &Connection, proxy: *mut c_void) -> Result<P, String> {
        // SAFETY: a live `wl_proxy` of SDL's on the same display, of the interface its
        // property names; `from_ptr` checks the interface.
        let id = unsafe { ObjectId::from_ptr(P::interface(), proxy.cast()) }
            .map_err(|e| format!("{}: {e}", P::interface().name))?;
        P::from_id(connection, id).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cover() -> (Cover, Arc<Link>) {
        let link = Arc::new(Link::new(Arc::new(Mutex::new(false)), 0));
        let cover = Cover {
            window: std::ptr::null_mut(),
            size: Arc::default(),
            link: Arc::clone(&link),
            phase: Phase::Covering,
        };
        (cover, link)
    }

    #[test]
    fn the_window_opens_under_the_overlay_and_then_takes_over() {
        let (mut cover, link) = cover();
        assert_eq!(cover.advance(false, 0), Target::Overlay);
        assert!(
            link.is(Stage::Covering),
            "not while the desktop shows through"
        );
        assert_eq!(cover.advance(true, 1), Target::Overlay);
        assert!(link.is(Stage::WindowWanted));
        // Until the main thread has shown it, however long that takes.
        assert_eq!(cover.advance(true, 2 * SETTLE_NS), Target::Overlay);
        link.set(Stage::WindowShown);
        let t = 3 * SETTLE_NS;
        assert_eq!(cover.advance(true, t), Target::Window, "one frame shows it");
        assert!(cover.has_overlay_size(), "its own size is not known yet");
        assert_eq!(cover.advance(true, t + 1), Target::Overlay);
        assert_eq!(cover.advance(true, t + SETTLE_NS), Target::Overlay);
        assert_eq!(cover.advance(true, t + 1 + SETTLE_NS), Target::Window);
        assert!(!cover.has_overlay_size());
        assert!(link.is(Stage::WindowShown), "its frame is not out yet");
        assert_eq!(cover.advance(true, t + 2 + SETTLE_NS), Target::Window);
        assert!(link.is(Stage::Uncovered) && cover.is_done());
    }
}
