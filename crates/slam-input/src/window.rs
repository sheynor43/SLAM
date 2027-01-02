use std::ffi::{CStr, CString};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use sdl3_sys::events::{
    SDL_EVENT_DISPLAY_CURRENT_MODE_CHANGED, SDL_EVENT_DISPLAY_FIRST, SDL_EVENT_DISPLAY_LAST,
    SDL_EVENT_DROP_FILE, SDL_EVENT_KEY_DOWN, SDL_EVENT_MOUSE_MOTION, SDL_EVENT_QUIT,
    SDL_EVENT_WINDOW_CLOSE_REQUESTED, SDL_EVENT_WINDOW_DISPLAY_CHANGED,
    SDL_EVENT_WINDOW_ENTER_FULLSCREEN, SDL_EVENT_WINDOW_FIRST, SDL_EVENT_WINDOW_FOCUS_GAINED,
    SDL_EVENT_WINDOW_FOCUS_LOST, SDL_EVENT_WINDOW_LAST, SDL_EVENT_WINDOW_LEAVE_FULLSCREEN,
    SDL_EVENT_WINDOW_MOUSE_ENTER, SDL_EVENT_WINDOW_MOUSE_LEAVE, SDL_EVENT_WINDOW_MOVED,
    SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED, SDL_EVENT_WINDOW_RESIZED, SDL_Event, SDL_EventType,
    SDL_HasEvents, SDL_PumpEvents, SDL_PushEvent, SDL_QuitEvent, SDL_RegisterEvents, SDL_UserEvent,
    SDL_WaitEvent, SDL_WaitEventTimeout,
};
use sdl3_sys::hints::{
    SDL_HINT_IME_IMPLEMENTED_UI, SDL_HINT_INVALID_PARAM_CHECKS, SDL_HINT_MOUSE_AUTO_CAPTURE,
    SDL_HINT_OVERRIDE, SDL_HINT_VIDEO_MINIMIZE_ON_FOCUS_LOSS, SDL_SetHint, SDL_SetHintWithPriority,
};
use sdl3_sys::init::{SDL_INIT_VIDEO, SDL_Init, SDL_Quit};
use sdl3_sys::keyboard::{
    SDL_GetKeyboardState, SDL_SetTextInputArea, SDL_StartTextInput, SDL_StopTextInput,
};
use sdl3_sys::mouse::{
    SDL_GetMouseState, SDL_HideCursor, SDL_SetWindowRelativeMouseMode, SDL_ShowCursor,
    SDL_WarpMouseInWindow,
};
use sdl3_sys::rect::SDL_Rect;
use sdl3_sys::timer::SDL_GetTicksNS;
use sdl3_sys::video::{
    SDL_CreateWindow, SDL_DestroyWindow, SDL_DisplayID, SDL_GetCurrentDisplayMode,
    SDL_GetCurrentVideoDriver, SDL_GetDisplayForWindow, SDL_GetWindowBordersSize,
    SDL_GetWindowFlags, SDL_GetWindowID, SDL_GetWindowPosition, SDL_GetWindowSize,
    SDL_GetWindowSizeInPixels, SDL_HideWindow, SDL_RaiseWindow, SDL_RestoreWindow,
    SDL_SetWindowFullscreen, SDL_SetWindowMinimumSize, SDL_SetWindowResizable, SDL_SetWindowTitle,
    SDL_ShowWindow, SDL_WINDOW_FULLSCREEN, SDL_WINDOW_HIDDEN, SDL_WINDOW_HIGH_PIXEL_DENSITY,
    SDL_WINDOW_INPUT_FOCUS, SDL_WINDOW_MAXIMIZED, SDL_WINDOW_MINIMIZED, SDL_WINDOW_MOUSE_FOCUS,
    SDL_WINDOW_OCCLUDED, SDL_WINDOW_OPENGL, SDL_WINDOW_RESIZABLE, SDL_Window, SDL_WindowFlags,
};

use crate::clipboard::{CLIPBOARD_CODE, Clipboard, Shared as ClipboardShared};
use crate::dialog::{self, FolderDialog};
use crate::displays::{self, DisplaysCallback};
use crate::drop::{DropCallback, drop_path};
use crate::gl::{self, GlContext, PixelSize, PriorityRequest};
use crate::mode::{
    MAX_SIDE, MIN_WINDOWED_SIZE, WindowMode, WindowRefresh, WindowScale, WindowSettings,
    WindowState, cycles_mode, minimise_hint, only_held, position_fraction,
};
#[cfg(windows)]
use crate::native::NativeHandle;
use crate::overlay::{Overlay, Step};
use crate::relative::{Change, MouseSettings, RelativeMouse};
use crate::video_driver as choice;
use crate::win_key::{WinKeyBlock, WinKeyHook, should_hook};
use crate::{
    EventSink, InputCounters, InputEvent, InputKind, TickMapper, convert, convert_editing,
    convert_text, windowing,
};

/// The longest the intro's surface stays over the desktop: its wait for the menu, its length
/// and the hand-over take under 6 s. It covers everything and holds the keyboard, so a
/// stalled thread must not keep it there (ADR-0256).
const OVERLAY_MAX_NS: u64 = 12_000_000_000;
/// How long a deferred close waits for the program to quit (ADR-0257).
const CLOSE_MAX_NS: u64 = 3_000_000_000;
/// How often the window's thread looks after either without events.
const OVERLAY_POLL_MS: i32 = 100;

/// SDL supports a single initialisation per process at a time.
static SDL_ACTIVE: AtomicBool = AtomicBool::new(false);

#[derive(Debug, thiserror::Error)]
pub enum WindowError {
    #[error("an InputWindow already exists")]
    AlreadyActive,
    #[error("window title contains a NUL byte")]
    InvalidTitle,
    #[error("SDL_Init failed: {0}")]
    Init(String),
    #[error("SDL_CreateWindow failed: {0}")]
    CreateWindow(String),
    #[error("SDL_WaitEvent failed: {0}")]
    WaitEvent(String),
    #[error("the window was not created with OpenGL support")]
    NotOpenGl,
    #[error("the window was created with OpenGL support")]
    OpenGlWindow,
    #[error("a GlContext or NativeHandle for this window already exists")]
    SurfaceExists,
    #[error("native window handle unavailable: {0}")]
    NativeHandle(String),
    #[error("OpenGL context creation failed: {0}")]
    GlContext(String),
    #[error("SDL_SetWindowFullscreen failed: {0}")]
    Fullscreen(String),
}

/// The SDL window and its event loop. Must be created and run on the OS main thread:
/// SDL treats the thread that calls `SDL_Init` as main, which Linux and Windows
/// tolerate from any thread but macOS will not. Not `Send`: SDL video calls are bound
/// to the thread that initialised SDL.
pub struct InputWindow {
    window: *mut SDL_Window,
    opengl: bool,
    /// Drawable size for the draw thread, updated by [`InputWindow::run`]. Shared with
    /// the [`GlContext`] or native handle, if any: a strong count above one means it is
    /// alive.
    size: Arc<PixelSize>,
    counters: Arc<InputCounters>,
    /// The intro's see-through surface, while the window is hidden behind it (ADR-0256).
    /// Dropped before the window and SDL.
    overlay: Option<Overlay>,
    /// The overlay left the screen before the draw thread was done with it.
    overlay_gave_up: bool,
    /// The first request to close goes here instead of ending the loop.
    close: Option<CloseRequest>,
    /// The window was closed without waiting for the program.
    closed_at_once: bool,
    /// Whether [`QuitHandle`]s may push events; cleared when the window is dropped,
    /// before `SDL_Quit`.
    alive: Arc<Mutex<bool>>,
    /// Whether the OS cursor should be hidden over the window, set by any thread.
    cursor_hidden: Arc<AtomicBool>,
    /// The pointer's last position and buttons, for the draw thread (ADR-0124).
    pointer: crate::PointerWatch,
    /// Whether it is hidden now.
    cursor_applied: bool,
    /// Whether the Windows key should be blocked, set by any thread (ADR-0094).
    win_key_wanted: Arc<AtomicBool>,
    win_key_hook: WinKeyHook,
    /// Whether the window has keyboard focus.
    focused: bool,
    /// Whether typed text should be delivered, set by any thread.
    text_wanted: Arc<AtomicBool>,
    /// Whether SDL delivers it now.
    text_applied: bool,
    /// Where the text being typed is ([`TextArea`] packed), set by any thread, and what
    /// SDL was told last (ADR-0315).
    text_area: Arc<AtomicU64>,
    text_area_applied: u64,
    /// Relative mode and sensitivity, set by any thread (ADR-0069).
    mouse_settings: MouseSettings,
    /// The relative mode setting applied last.
    relative_applied: bool,
    relative: RelativeMouse,
    /// The SDL event type of [`FolderDialog`] requests; 0 when none could be registered.
    dialog_event: u32,
    /// The SDL event type that wakes the window for a new [`WindowState`]; 0 when none
    /// could be registered.
    wake_event: u32,
    /// What [`Clipboard`] handles ask, served on this thread.
    clipboard: Arc<ClipboardShared>,
    /// Mode, display and sizes, set by any thread (ADR-0070).
    window_settings: WindowSettings,
    /// The [`WindowState`] word applied last, or reported by the window itself.
    state_applied: u64,
    /// The minimise-on-focus-loss hint set last; `None` before the first.
    minimise_applied: Option<bool>,
    /// Whether the window is a borderless one wider than its display (Windows,
    /// [`windowing::BORDERLESS_WIDTH_HACK`]): its reported sizes leave the extra out.
    borderless_hack: bool,
    /// Whether SDL reports the window fullscreen (`SDL_WINDOW_FULLSCREEN`).
    sdl_fullscreen: bool,
    /// The display the window was last seen on and reported; 0 before the first look.
    display_id: SDL_DisplayID,
    /// SDL's clock when a state was last applied: window events stamped earlier come
    /// from the mode change, not from the player, as osu-framework's
    /// `updatingWindowStateAndSize` (ADR-0073).
    applied_at_ns: u64,
    /// Pixels per point, for other threads.
    scale: WindowScale,
    refresh: WindowRefresh,
    /// Whether the video driver is Wayland (fullscreen sizes are in pixels there).
    wayland: bool,
    /// The window's place on the desktop was published once ([`Self::publish_origin`]).
    origin_published: bool,
    /// The origin last published, for the log: one line per change.
    origin_traced: Option<Option<[i32; 2]>>,
    /// Gets the display list on display events (ADR-0072).
    displays: Option<DisplaysCallback>,
    /// A display event came since the list was last collected.
    displays_changed: bool,
    /// Gets each file dropped on the window (ADR-0169).
    drop: Option<DropCallback>,
}

/// Shows or hides the OS cursor over the window, from any thread, without locks. The
/// window applies the wish before waiting for its next event, so a change takes effect
/// after the next event at the latest; until then a still pointer keeps its look. Set the
/// state wanted at the start before [`InputWindow::run`]. The default handle belongs to no
/// window: wishes on it change nothing (for tests).
#[derive(Clone, Default)]
pub struct CursorVisibility {
    hidden: Arc<AtomicBool>,
}

impl CursorVisibility {
    /// Asks for the OS cursor to be hidden over the window (the game draws its own) or
    /// shown.
    pub fn set_hidden(&self, hidden: bool) {
        self.hidden.store(hidden, Ordering::Relaxed);
    }

    /// The last wish.
    pub fn is_hidden(&self) -> bool {
        self.hidden.load(Ordering::Relaxed)
    }
}

/// Turns typed text ([`crate::InputKind::Text`]) on or off, from any thread, without
/// locks (ADR-0065). Like [`CursorVisibility`], the window applies the wish before
/// waiting for its next event, so a change takes effect after the next event at the
/// latest. Off at start: SDL then sends no text and shows no on-screen keyboard or IME.
/// It also tells the input method where the text being typed is (ADR-0315), so that its
/// list of candidates opens at the caret. The default handle belongs to no window (for
/// tests).
#[derive(Clone, Default)]
pub struct TextInput {
    wanted: Arc<AtomicBool>,
    area: Arc<AtomicU64>,
}

/// Where the text being typed is, in window points (ADR-0315): the field, and the caret's
/// offset from its left edge. The input method puts its candidates at the caret, outside
/// the field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextArea {
    pub x: i16,
    pub y: i16,
    pub width: u16,
    pub height: u16,
    pub cursor: u16,
}

impl TextArea {
    /// The area as one word, for the wish: 0 is none (a field is never 0 points tall).
    fn pack(area: Option<TextArea>) -> u64 {
        let Some(a) = area else {
            return 0;
        };
        // 11 bits of cursor and height (up to 2047 points), 14 of width, 14 of each
        // corner coordinate (signed): a window of 8K points fits.
        let clip = |v: i32, bits: u32| (v.clamp(0, (1 << bits) - 1)) as u64;
        let signed = |v: i16| (i32::from(v).clamp(-(1 << 13), (1 << 13) - 1) + (1 << 13)) as u64;
        let height = clip(i32::from(a.height).max(1), 11);
        signed(a.x)
            | signed(a.y) << 14
            | clip(i32::from(a.width), 14) << 28
            | height << 42
            | clip(i32::from(a.cursor), 11) << 53
    }

    fn unpack(word: u64) -> Option<TextArea> {
        let field = |shift: u32, bits: u32| ((word >> shift) & ((1 << bits) - 1)) as i32;
        let height = field(42, 11);
        (height != 0).then(|| TextArea {
            x: (field(0, 14) - (1 << 13)) as i16,
            y: (field(14, 14) - (1 << 13)) as i16,
            width: field(28, 14) as u16,
            height: height as u16,
            cursor: field(53, 11) as u16,
        })
    }
}

impl TextInput {
    /// Asks for typed text to be delivered or not.
    pub fn set_enabled(&self, enabled: bool) {
        self.wanted.store(enabled, Ordering::Relaxed);
    }

    /// The last wish.
    pub fn is_enabled(&self) -> bool {
        self.wanted.load(Ordering::Relaxed)
    }

    /// Tells where the text being typed is; `None` when no field has the keys.
    pub fn set_area(&self, area: Option<TextArea>) {
        self.area.store(TextArea::pack(area), Ordering::Relaxed);
    }

    /// The last area asked for (clamped to what the wish holds).
    pub fn area(&self) -> Option<TextArea> {
        TextArea::unpack(self.area.load(Ordering::Relaxed))
    }
}

/// The `code` of a wake event that ends [`InputWindow::run`] ([`QuitHandle`]).
const QUIT_CODE: i32 = 4;

/// Whether the player or the system asked to close the window: see
/// [`InputWindow::defer_close`].
#[derive(Clone, Default)]
pub struct CloseRequest {
    asked: Arc<AtomicBool>,
}

impl CloseRequest {
    pub fn is_asked(&self) -> bool {
        self.asked.load(Ordering::Relaxed)
    }
}

/// Asks [`InputWindow::run`] to return, from any thread. Outliving the window is
/// harmless: requests after the window is dropped do nothing.
#[derive(Clone)]
pub struct QuitHandle {
    alive: Arc<Mutex<bool>>,
    wake_event: u32,
}

impl QuitHandle {
    /// Queues a quit event, so `run` returns after the events queued before it.
    /// Returns whether the event was queued. Takes a lock: not for hot paths.
    pub fn request(&self) -> bool {
        let alive = self.alive.lock().unwrap_or_else(PoisonError::into_inner);
        if !*alive {
            return false;
        }
        // Told apart from the system's own request, which may be deferred.
        let mut event = if self.wake_event != 0 {
            SDL_Event {
                user: SDL_UserEvent {
                    r#type: self.wake_event,
                    code: QUIT_CODE,
                    ..Default::default()
                },
            }
        } else {
            SDL_Event {
                quit: SDL_QuitEvent {
                    r#type: SDL_EVENT_QUIT,
                    ..Default::default()
                },
            }
        };
        // SAFETY: SDL is initialised while `alive` is set, and the window's drop
        // waits for this lock before shutting SDL down. SDL_PushEvent is thread-safe.
        unsafe { SDL_PushEvent(&mut event) }
    }
}

/// The `code` of a wake event that also raises the window ([`RaiseHandle`]); a
/// [`WindowSettings`] wake-up leaves it 0.
const RAISE_CODE: i32 = 1;

/// Asks the window to come to the front, from any thread: a second launch of the game
/// handed it files (ADR-0204). Outliving the window is harmless.
#[derive(Clone)]
pub struct RaiseHandle {
    alive: Arc<Mutex<bool>>,
    wake_event: u32,
}

impl RaiseHandle {
    /// Queues the request. Returns whether it was queued. Takes a lock: not for hot paths.
    /// The window manager may refuse to raise (Wayland without an activation token).
    pub fn request(&self) -> bool {
        if self.wake_event == 0 {
            return false;
        }
        let alive = self.alive.lock().unwrap_or_else(PoisonError::into_inner);
        if !*alive {
            return false;
        }
        let mut event = SDL_Event {
            user: SDL_UserEvent {
                r#type: self.wake_event,
                code: RAISE_CODE,
                ..Default::default()
            },
        };
        // SAFETY: SDL is initialised while `alive` is set, and the window's drop
        // waits for this lock before shutting SDL down. SDL_PushEvent is thread-safe.
        unsafe { SDL_PushEvent(&mut event) }
    }
}

/// The `code` of a wake event that lets the window be resized ([`FreeSizeHandle`]). The codes
/// of one event: 1 raise, 2 clipboard, 3 overlay, 4 quit, 5 this.
const FREE_SIZE_CODE: i32 = 5;

/// Lets a window opened with [`InputWindow::fix_size`] be resized, from any thread.
/// Outliving the window is harmless.
#[derive(Clone)]
pub struct FreeSizeHandle {
    alive: Arc<Mutex<bool>>,
    wake_event: u32,
}

impl FreeSizeHandle {
    /// Queues the request. Returns whether it was queued. Takes a lock: not for hot paths.
    pub fn request(&self) -> bool {
        if self.wake_event == 0 {
            return false;
        }
        let alive = self.alive.lock().unwrap_or_else(PoisonError::into_inner);
        if !*alive {
            return false;
        }
        let mut event = SDL_Event {
            user: SDL_UserEvent {
                r#type: self.wake_event,
                code: FREE_SIZE_CODE,
                ..Default::default()
            },
        };
        // SAFETY: SDL is initialised while `alive` is set, and the window's drop
        // waits for this lock before shutting SDL down. SDL_PushEvent is thread-safe.
        unsafe { SDL_PushEvent(&mut event) }
    }
}

impl InputWindow {
    /// A window without a GPU surface. A Wayland compositor does not show it (and so
    /// delivers it no input) until a frame is attached; use
    /// [`InputWindow::new_opengl`] for a window the renderer draws into.
    pub fn new(title: &str, width: i32, height: i32) -> Result<Self, WindowError> {
        Self::create(title, width, height, SDL_WindowFlags(0), false)
    }

    /// A window for the OpenGL 3.3 core renderer; create its context with
    /// [`InputWindow::create_gl_context`].
    pub fn new_opengl(title: &str, width: i32, height: i32) -> Result<Self, WindowError> {
        Self::create(title, width, height, SDL_WINDOW_OPENGL, false)
    }

    /// A capture surface on the Windows desktop driver, without displaying a window
    /// or requiring SDL's offscreen EGL driver.
    #[cfg(windows)]
    pub fn new_hidden_opengl(title: &str, width: i32, height: i32) -> Result<Self, WindowError> {
        Self::create(
            title,
            width,
            height,
            SDL_WINDOW_OPENGL | SDL_WINDOW_HIDDEN,
            false,
        )
    }

    /// A window for the OpenGL 3.3 core renderer that is never shown: SDL's offscreen
    /// driver on Mesa's software EGL device (llvmpipe), so it needs neither a display nor a
    /// GPU and draws the same pixels on every machine with the same Mesa. For screenshot
    /// tests; create its context with [`InputWindow::create_gl_context`].
    pub fn new_headless_opengl(title: &str, width: i32, height: i32) -> Result<Self, WindowError> {
        Self::create(title, width, height, SDL_WINDOW_OPENGL, true)
    }

    /// Like [`InputWindow::new_opengl`], but in `state`, windowed at `position`
    /// ([`WindowSettings::set_position`]): the window is created hidden and shown once in
    /// its mode, so a fullscreen start does not flash a window first.
    pub fn new_opengl_in(
        title: &str,
        state: WindowState,
        position: [f32; 2],
    ) -> Result<Self, WindowError> {
        Self::create_in(title, state, position, SDL_WINDOW_OPENGL)
    }

    /// Like [`InputWindow::new_opengl_in`], but for a renderer that makes its own
    /// swapchain on the native window (D3D11, ADR-0082); see
    /// [`InputWindow::native_handle`].
    pub fn new_native_in(
        title: &str,
        state: WindowState,
        position: [f32; 2],
    ) -> Result<Self, WindowError> {
        Self::create_in(title, state, position, SDL_WindowFlags(0))
    }

    /// Like [`InputWindow::new_opengl_in`], but the window opens unseen behind a picture over
    /// the desktop (ADR-0256): its [`GlContext`] first draws into a see-through surface
    /// covering the display, until [`GlContext::cover`] hands over to the window. A windowed
    /// window, and any where there is no such surface, is shown at once.
    pub fn new_opengl_behind_intro(
        title: &str,
        state: WindowState,
        position: [f32; 2],
    ) -> Result<Self, WindowError> {
        let mut window = Self::create_hidden(title, state, position, SDL_WINDOW_OPENGL)?;
        if window.wayland && state.mode != WindowMode::Windowed {
            // SAFETY: `window` is valid and this is the thread that initialised SDL.
            let display = unsafe { SDL_GetDisplayForWindow(window.window) };
            let display = (display.0 != 0).then_some(display);
            match Overlay::open(display, Arc::clone(&window.alive), window.wake_event) {
                Ok(overlay) => {
                    window.overlay = Some(overlay);
                    return Ok(window);
                }
                Err(e) => tracing::info!("intro: inside the window: {e}"),
            }
        }
        window.show()?;
        Ok(window)
    }

    fn create_in(
        title: &str,
        state: WindowState,
        position: [f32; 2],
        extra: SDL_WindowFlags,
    ) -> Result<Self, WindowError> {
        let mut window = Self::create_hidden(title, state, position, extra)?;
        window.show()?;
        Ok(window)
    }

    fn show(&mut self) -> Result<(), WindowError> {
        // SAFETY: `window` is valid and this is the thread that initialised SDL.
        if unsafe { SDL_ShowWindow(self.window) } {
            Ok(())
        } else {
            Err(WindowError::CreateWindow(sdl_error()))
        }
    }

    /// From now on the first request of the player or the system to close the window only
    /// shows in the returned handle, so that the program can take its leave (ADR-0257): it
    /// then quits through [`QuitHandle`]. A second request, or 3 s without an answer, ends
    /// [`InputWindow::run`].
    pub fn defer_close(&mut self) -> CloseRequest {
        self.close.get_or_insert_default().clone()
    }

    /// Covers the display with a see-through surface that `context` draws into from now on,
    /// for the picture to dissolve over the desktop once the window is gone (ADR-0257).
    /// After [`InputWindow::run`]; the context is current on no thread. Returns whether
    /// there is one: not for a windowed window, nor when closed in haste.
    pub fn cover_for_farewell(&mut self, context: &mut GlContext) -> bool {
        let mode = WindowState::unpack(self.state_applied).mode;
        if !self.wayland
            || mode == WindowMode::Windowed
            || self.overlay.is_some()
            || self.closed_at_once
        {
            return false;
        }
        // SAFETY: `window` is valid and this is the thread that initialised SDL.
        let (display, flags) = unsafe {
            (
                SDL_GetDisplayForWindow(self.window),
                SDL_GetWindowFlags(self.window),
            )
        };
        // Minimised, or on another workspace: nobody looks.
        if flags.0 & (SDL_WINDOW_MINIMIZED.0 | SDL_WINDOW_OCCLUDED.0) != 0 {
            return false;
        }
        let display = (display.0 != 0).then_some(display);
        let opened =
            Overlay::open(display, Arc::clone(&self.alive), self.wake_event).and_then(|overlay| {
                overlay.leave_keyboard();
                context.start_in(overlay.cover())?;
                Ok(overlay)
            });
        match opened {
            Ok(overlay) => self.overlay = Some(overlay),
            Err(e) => tracing::info!("exit: no surface over the desktop: {e}"),
        }
        self.overlay.is_some()
    }

    /// Closes the surface of [`InputWindow::cover_for_farewell`], once its context is gone.
    pub fn end_farewell(&mut self) {
        self.overlay = None;
    }

    /// Whether [`InputWindow::run`] ended without waiting for the program: a second request
    /// to close, or no answer to the first.
    pub fn closed_at_once(&self) -> bool {
        self.closed_at_once
    }

    /// Takes the window off the screen for good: before the program has ended.
    pub fn hide(&mut self) {
        // SAFETY: `window` is valid and this is the thread that initialised SDL.
        if !unsafe { SDL_HideWindow(self.window) } {
            tracing::warn!("hiding the window failed: {}", sdl_error());
        }
    }

    /// Lets SDL and the surface see their events, outside [`InputWindow::run`].
    pub fn pump_events(&mut self) {
        // SAFETY: SDL is initialised on this thread.
        unsafe { SDL_PumpEvents() };
        if let Some(overlay) = &mut self.overlay {
            overlay.poll();
        }
    }

    /// Does what the draw thread waits for to hand over from the overlay to the window. Past
    /// `deadline_ns` (SDL ticks), or once the compositor has closed it, the overlay leaves
    /// the screen and the keyboard whatever the other threads do.
    fn apply_overlay(&mut self, deadline_ns: u64) -> Result<(), WindowError> {
        let Some(overlay) = &mut self.overlay else {
            return Ok(());
        };
        // SAFETY: SDL is initialised.
        let late = unsafe { SDL_GetTicksNS() } >= deadline_ns;
        if late {
            overlay.take_off();
        }
        if (late || !overlay.poll()) && !self.overlay_gave_up {
            tracing::warn!("intro: its surface is gone, showing the window");
            self.overlay_gave_up = true;
            self.show()?;
        }
        match self.overlay.as_ref().and_then(Overlay::step) {
            Some(Step::ShowWindow) => {
                self.show()?;
                if let Some(overlay) = &self.overlay {
                    overlay.window_shown();
                }
                self.store_scale();
                self.store_title_bar();
            }
            Some(Step::Close) => self.overlay = None,
            None => {}
        }
        Ok(())
    }

    /// Whether `event` is about another window than this one: the overlay's, or one already
    /// gone whose events were still queued. Only the overlay's size matters; its keys and
    /// buttons are the window's.
    fn is_foreign_window_event(&self, event: &SDL_Event) -> bool {
        // SAFETY: `type` is the common prefix of every SDL_Event variant.
        let kind = unsafe { event.r#type };
        if !(SDL_EVENT_WINDOW_FIRST.0..=SDL_EVENT_WINDOW_LAST.0).contains(&kind) {
            return false;
        }
        // SAFETY: the event type says this is a window event; `window` is valid.
        let (id, own) = unsafe { (event.window.windowID, SDL_GetWindowID(self.window)) };
        // SDL names the window in all of its events; only made-up ones have none.
        if id == own || id.0 == 0 {
            return false;
        }
        if kind == SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED.0
            && let Some(overlay) = self.overlay.as_ref().filter(|o| o.id() == id)
        {
            overlay.store_size();
        }
        true
    }

    fn create_hidden(
        title: &str,
        state: WindowState,
        position: [f32; 2],
        extra: SDL_WindowFlags,
    ) -> Result<Self, WindowError> {
        let [w, h] = state.windowed_size.map(i32::from);
        let mut window = Self::create(title, w, h, extra | SDL_WINDOW_HIDDEN, false)?;
        window.window_settings.set_position(position);
        window.window_settings.set(state);
        // Applied even when it matches the window as created, so a windowed start is
        // centred on its display too.
        window.state_applied = !window.window_settings.word();
        window.apply_window_state();
        Ok(window)
    }

    fn create(
        title: &str,
        width: i32,
        height: i32,
        extra: SDL_WindowFlags,
        headless: bool,
    ) -> Result<Self, WindowError> {
        let title = CString::new(title).map_err(|_| WindowError::InvalidTitle)?;
        if SDL_ACTIVE.swap(true, Ordering::AcqRel) {
            return Err(WindowError::AlreadyActive);
        }
        let started = if headless {
            // Over `SDL_VIDEO_DRIVER` in the environment too: a headless window must not open
            // on the desktop.
            // SAFETY: valid C strings; SDL_Init reads the hint, so set it first.
            unsafe {
                SDL_SetHintWithPriority(
                    sdl3_sys::hints::SDL_HINT_VIDEO_DRIVER,
                    c"offscreen".as_ptr(),
                    SDL_HINT_OVERRIDE,
                )
            };
            init_video(None).and_then(|()| {
                let driver = video_driver();
                let picked = if driver == "offscreen" {
                    gl::use_software_egl_device()
                } else {
                    Err(format!("video driver {driver}, not offscreen"))
                };
                picked.map_err(|err| {
                    // SAFETY: no window exists; shuts SDL down (and resets the hints).
                    unsafe { SDL_Quit() };
                    WindowError::Init(err)
                })
            })
        } else {
            let hint =
                choice::driver_hint(choice::preferred_video_driver(), choice::env_sets_driver());
            choice::init_with_fallback(hint, init_video)
        };
        if let Err(err) = started {
            SDL_ACTIVE.store(false, Ordering::Release);
            return Err(err);
        }
        let opengl = extra.0 & SDL_WINDOW_OPENGL.0 != 0;
        if opengl {
            // Attributes pick the EGL/GLX config at window creation, so set them first.
            gl::set_attributes();
        }
        let flags = SDL_WINDOW_RESIZABLE | SDL_WINDOW_HIGH_PIXEL_DENSITY | extra;
        // SAFETY: SDL video is initialised; `title` is a valid C string.
        let window = unsafe { SDL_CreateWindow(title.as_ptr(), width, height, flags) };
        if window.is_null() {
            let err = WindowError::CreateWindow(sdl_error());
            // SAFETY: no window was created; shuts SDL down.
            unsafe { SDL_Quit() };
            SDL_ACTIVE.store(false, Ordering::Release);
            return Err(err);
        }
        let size = Arc::new(PixelSize::default());
        let (mut w, mut h) = (0, 0);
        // SAFETY: `window` is valid; `w` and `h` are valid out pointers.
        if unsafe { SDL_GetWindowSizeInPixels(window, &mut w, &mut h) } {
            size.store(w, h);
        }
        // SAFETY: SDL is initialised. Returns 0 when no event types are left.
        let first_event = unsafe { SDL_RegisterEvents(2) };
        let (dialog_event, wake_event) = match first_event {
            0 => (0, 0),
            first => (first, first + 1),
        };
        let refresh = WindowRefresh::default();
        // SAFETY: `window` is valid and SDL is initialised on this thread.
        refresh.store(unsafe { refresh_rate(window) });
        let scale = WindowScale::default();
        let (mut pw, mut ww) = (0, 0);
        // SAFETY: `window` is valid; the out pointers are valid. On failure the scale
        // stays 1 until the first resize.
        unsafe {
            SDL_GetWindowSizeInPixels(window, &mut pw, ptr::null_mut());
            SDL_GetWindowSize(window, &mut ww, ptr::null_mut());
        }
        scale.store(pw, ww);
        let wayland = video_driver() == "wayland";
        let alive = Arc::new(Mutex::new(true));
        let clamp = |v: i32| v.clamp(0, i32::from(u16::MAX)) as u16;
        // What SDL_CreateWindow did; `new_opengl_in` replaces it before showing.
        let created = WindowState {
            mode: WindowMode::Windowed,
            windowed_size: [clamp(width), clamp(height)],
            ..WindowState::default()
        };
        let window_settings = WindowSettings::new(created, Some(Arc::clone(&alive)), wake_event);
        // SAFETY: `window` is valid.
        let window_flags = unsafe { SDL_GetWindowFlags(window) };
        let (mut w, mut h) = (width, height);
        // SAFETY: `window` is valid; `w` and `h` are valid out pointers. On failure the
        // requested size stands.
        unsafe { SDL_GetWindowSize(window, &mut w, &mut h) };
        let mut relative = RelativeMouse::new(
            window_flags.0 & SDL_WINDOW_INPUT_FOCUS.0 != 0,
            window_flags.0 & SDL_WINDOW_MOUSE_FOCUS.0 != 0,
            [w as f32, h as f32],
        );
        let sdl_fullscreen = window_flags.0 & SDL_WINDOW_FULLSCREEN.0 != 0;
        // Off at this point, so nothing to apply.
        relative.set_confined(sdl_fullscreen);
        let pointer = crate::PointerWatch::default();
        let focused = window_flags.0 & SDL_WINDOW_INPUT_FOCUS.0 != 0;
        pointer.record_keyboard_focus(focused);
        Ok(Self {
            window,
            opengl,
            size,
            overlay: None,
            overlay_gave_up: false,
            close: None,
            closed_at_once: false,
            counters: Arc::default(),
            alive,
            cursor_hidden: Arc::default(),
            pointer,
            cursor_applied: false,
            win_key_wanted: Arc::default(),
            win_key_hook: WinKeyHook::default(),
            focused,
            text_wanted: Arc::default(),
            text_applied: false,
            text_area: Arc::default(),
            text_area_applied: 0,
            mouse_settings: MouseSettings::default(),
            relative_applied: false,
            relative,
            dialog_event,
            wake_event,
            clipboard: Arc::default(),
            state_applied: window_settings.word(),
            minimise_applied: None,
            borderless_hack: false,
            sdl_fullscreen,
            display_id: SDL_DisplayID(0),
            applied_at_ns: 0,
            window_settings,
            scale,
            refresh,
            wayland,
            origin_published: false,
            origin_traced: None,
            displays: None,
            displays_changed: false,
            drop: None,
        })
    }

    /// Creates the window's OpenGL 3.3 core context (with the debug flag in debug
    /// builds) and sets swap interval 0. The context is left current on no thread:
    /// the draw thread takes it over (ADR-0018). One context per window.
    /// Asks for high GPU priority (ADR-0075); see [`GlContext::priority`].
    pub fn create_gl_context(&mut self) -> Result<GlContext, WindowError> {
        self.create_gl_context_with(PriorityRequest::High)
    }

    /// [`Self::create_gl_context`] with the given GPU priority request.
    pub fn create_gl_context_with(
        &mut self,
        request: PriorityRequest,
    ) -> Result<GlContext, WindowError> {
        if !self.opengl {
            return Err(WindowError::NotOpenGl);
        }
        if Arc::get_mut(&mut self.size).is_none() {
            return Err(WindowError::SurfaceExists);
        }
        // SAFETY: `window` is valid, was created with SDL_WINDOW_OPENGL, and this is
        // the thread that initialised SDL.
        let mut context =
            unsafe { GlContext::create(self.window, Arc::clone(&self.size), request) }
                .map_err(WindowError::GlContext)?;
        if let Some(overlay) = &self.overlay
            && let Err(e) = context.start_in(overlay.cover())
        {
            tracing::warn!("intro: inside the window: {e}");
            self.overlay = None;
            self.show()?;
        }
        Ok(context)
    }

    /// The native handle of a window created without OpenGL, for the draw thread's
    /// swapchain (ADR-0082). One per window, and not together with a [`GlContext`].
    #[cfg(windows)]
    pub fn native_handle(&mut self) -> Result<NativeHandle, WindowError> {
        if self.opengl {
            return Err(WindowError::OpenGlWindow);
        }
        if Arc::get_mut(&mut self.size).is_none() {
            return Err(WindowError::SurfaceExists);
        }
        // SAFETY: `window` is valid and this is the thread that initialised SDL.
        unsafe { NativeHandle::create(self.window, Arc::clone(&self.size)) }
            .map_err(WindowError::NativeHandle)
    }

    /// Switches between windowed and borderless desktop fullscreen. The change is
    /// asynchronous: the new drawable size arrives through [`InputWindow::run`].
    pub fn set_fullscreen(&mut self, fullscreen: bool) -> Result<(), WindowError> {
        // SAFETY: `window` is valid and this is the thread that initialised SDL. No
        // display mode is set, so fullscreen uses the desktop mode.
        if unsafe { SDL_SetWindowFullscreen(self.window, fullscreen) } {
            Ok(())
        } else {
            Err(WindowError::Fullscreen(sdl_error()))
        }
    }

    /// Keeps the window at the size it has until the handle returned says otherwise; it then
    /// shrinks no further than `least`, in points. Tiling compositors choose when a window
    /// appears, and show one of a fixed size floating: free it after its first frames.
    /// Call before [`InputWindow::run`].
    pub fn fix_size(&mut self, least: [i32; 2]) -> FreeSizeHandle {
        // SAFETY: `window` is valid and this is the thread that initialised SDL. On failure
        // the window can be resized from the start, which its content follows.
        unsafe {
            SDL_SetWindowMinimumSize(self.window, least[0], least[1]);
            SDL_SetWindowResizable(self.window, false);
        }
        FreeSizeHandle {
            alive: Arc::clone(&self.alive),
            wake_event: self.wake_event,
        }
    }

    /// Name of the SDL video driver in use (`wayland`, `x11`, `windows`, ...).
    pub fn video_driver(&self) -> String {
        video_driver()
    }

    /// A handle that sets the window mode, display and sizes (ADR-0070).
    pub fn window_settings(&self) -> WindowSettings {
        self.window_settings.clone()
    }

    /// Hands the display list to `callback` now and again on every display event that may
    /// change it (ADR-0072). Replaces an earlier callback.
    pub fn set_displays_callback(&mut self, callback: DisplaysCallback) {
        self.displays = Some(callback);
        self.publish_displays();
    }

    /// Hands every file dropped on the window to `callback` (ADR-0169), on the window's
    /// thread between events. Replaces an earlier callback.
    pub fn set_drop_callback(&mut self, callback: DropCallback) {
        self.drop = Some(callback);
    }

    /// Collects the display list for the callback, if any. Allocates: display events only.
    fn publish_displays(&mut self) {
        let Some(callback) = &mut self.displays else {
            return;
        };
        let windowed_size = WindowState::unpack(self.state_applied).windowed_size;
        // SAFETY: SDL is initialised on this thread while the window lives.
        callback(unsafe { displays::collect(windowed_size) });
    }

    /// The window's size in points, as SDL knows it now; `(0, 0)` on failure.
    pub fn size_in_points(&self) -> (i32, i32) {
        let (mut w, mut h) = (0, 0);
        // SAFETY: `window` is valid; `w` and `h` are valid out pointers.
        unsafe { SDL_GetWindowSize(self.window, &mut w, &mut h) };
        (w, h)
    }

    /// A handle that reads the window's pixels per point.
    pub fn window_scale(&self) -> WindowScale {
        self.scale.clone()
    }

    /// A handle that reads the refresh rate of the display the window is on.
    pub fn window_refresh(&self) -> WindowRefresh {
        self.refresh.clone()
    }

    /// Main thread, on the events that change the window's display or its mode.
    fn store_refresh(&self) {
        // SAFETY: `window` is valid and this is the thread that initialised SDL.
        self.refresh.store(unsafe { refresh_rate(self.window) });
    }

    /// Applies the wished [`WindowState`] if it changed since the last time, and the
    /// minimise-on-focus-loss hint for the mode.
    fn apply_window_state(&mut self) {
        if let Some(title) = self.window_settings.take_title() {
            // SAFETY: the SDL thread owns the live window. The C string lasts through the call.
            unsafe { SDL_SetWindowTitle(self.window, title.as_ptr()) };
        }
        let word = self.window_settings.word();
        if word != self.state_applied {
            self.state_applied = word;
            // Read after the word: the update thread writes the position first (ADR-0073).
            let position = self.window_settings.position();
            // SAFETY: `window` is valid and this is the thread that initialised SDL.
            self.borderless_hack = unsafe {
                windowing::apply(
                    self.window,
                    WindowState::unpack(word),
                    position,
                    self.wayland,
                )
            };
            let change = self.relative.set_confined(self.covers_display());
            self.apply_change(change);
            // SAFETY: SDL is initialised.
            self.applied_at_ns = unsafe { SDL_GetTicksNS() };
            // The mode change may end in a size SDL reports through events, or not at all
            // when it is unchanged: read the scale now too.
            self.store_scale();
            self.store_refresh();
            self.store_title_bar();
        }
        self.apply_minimise_hint();
    }

    /// Sets SDL's minimise-on-focus-loss hint: on only in [`WindowMode::Fullscreen`] with
    /// the setting on. SDL3 would minimise a borderless window with the hint on too, which
    /// osu-framework's own test does not expect (ADR-0073).
    // Ported from osu-framework 2026.921.1: osu.Framework/Platform/SDL3/SDL3Window.Windowing.cs (minimiseOnFocusLoss)
    fn apply_minimise_hint(&mut self) {
        let minimise = minimise_hint(
            WindowState::unpack(self.state_applied).mode,
            self.window_settings.minimise_on_focus_loss(),
        );
        if self.minimise_applied == Some(minimise) {
            return;
        }
        self.minimise_applied = Some(minimise);
        let value = if minimise { c"1" } else { c"0" };
        // SAFETY: valid C strings; hints may be set at any time. SDL reads this one on
        // each focus loss.
        unsafe { SDL_SetHint(SDL_HINT_VIDEO_MINIMIZE_ON_FOCUS_LOSS, value.as_ptr()) };
    }

    /// Publishes the height of the window's top border, if SDL can tell it.
    fn store_title_bar(&self) {
        let mut top = 0;
        // SAFETY: `window` is valid; the out pointers are valid or null, as SDL allows.
        let known = unsafe {
            SDL_GetWindowBordersSize(
                self.window,
                &mut top,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if known {
            self.window_settings.store_title_bar(top);
        }
    }

    /// Whether the window is a plain windowed one the player may move and resize: the
    /// applied mode is windowed and it is neither minimised nor maximised, as
    /// osu-framework's `WindowState.Normal`.
    fn is_normal_windowed(&self) -> bool {
        if WindowState::unpack(self.state_applied).mode != WindowMode::Windowed {
            return false;
        }
        // SAFETY: `window` is valid.
        let flags = unsafe { SDL_GetWindowFlags(self.window) };
        let other = SDL_WINDOW_MINIMIZED.0 | SDL_WINDOW_MAXIMIZED.0 | SDL_WINDOW_FULLSCREEN.0;
        flags.0 & other == 0
    }

    /// Writes `state` into the handle as the window's own change (ADR-0073). Returns
    /// false when a wish from another thread waits to be applied, which then wins.
    fn report(&mut self, state: WindowState) -> bool {
        if state.pack() == self.state_applied {
            return true;
        }
        match self.window_settings.report(self.state_applied, state) {
            Some(word) => {
                self.state_applied = word;
                true
            }
            None => false,
        }
    }

    /// The player resized a windowed window to `size` points: keeps it as the windowed
    /// size, as osu-framework's `storeWindowSizeToConfig`.
    // Ported from osu-framework 2026.921.1: osu.Framework/Platform/SDL3/SDL3Window.Windowing.cs (storeWindowSizeToConfig)
    fn window_resized(&mut self, size: [i32; 2]) {
        if !self.is_normal_windowed() {
            return;
        }
        let side = |v: i32, min: u16| v.clamp(i32::from(min), i32::from(MAX_SIDE)) as u16;
        let state = WindowState {
            windowed_size: [
                side(size[0], MIN_WINDOWED_SIZE[0]),
                side(size[1], MIN_WINDOWED_SIZE[1]),
            ],
            ..WindowState::unpack(self.state_applied)
        };
        self.report(state);
    }

    /// Tells the pointer handle where the window's top-left is on the desktop: the display's
    /// own origin while the window covers it, the window's position otherwise, and nothing on
    /// Wayland, which does not tell a window its place. Main thread, on the events that
    /// change it; the update thread reads it without a lock.
    fn publish_origin(&mut self) {
        self.origin_published = true;
        // The display the window is on now: `display_id` follows window-moved events only,
        // which a Wayland window in fullscreen may never get, leaving it unset.
        // SAFETY: `window` is valid.
        let fresh = unsafe { SDL_GetDisplayForWindow(self.window) };
        let display = SDL_DisplayID(display_to_ask(self.display_id.0, fresh.0));
        let covers = self.covers_display();
        let origin = window_origin(
            covers,
            self.wayland,
            || windowing::display_bounds(display).map(|b| [b[0], b[1]]),
            || {
                let (mut x, mut y) = (0, 0);
                // SAFETY: `window` is valid; `x` and `y` are valid out pointers.
                unsafe { SDL_GetWindowPosition(self.window, &mut x, &mut y) }.then_some([x, y])
            },
        );
        if self.origin_traced != Some(origin) {
            self.origin_traced = Some(origin);
            tracing::debug!(
                ?origin,
                covers,
                wayland = self.wayland,
                tracked_display = self.display_id.0,
                window_display = fresh.0,
                "window origin published"
            );
        }
        self.pointer.record_origin(origin);
    }

    /// The window moved: follows its display, and keeps a windowed window's place as
    /// fractions of the display's free space.
    // Ported from osu-framework 2026.921.1: osu.Framework/Platform/SDL3/SDL3Window.Windowing.cs (SDL_EVENT_WINDOW_MOVED)
    fn window_moved(&mut self) {
        self.follow_display();
        if self.display_id.0 == 0 || !self.is_normal_windowed() {
            return;
        }
        let Some(bounds) = windowing::display_bounds(self.display_id) else {
            return;
        };
        // Asked again rather than taken from the event, as osu-framework: SDL's value
        // is not always up to date.
        let (mut x, mut y) = (0, 0);
        // SAFETY: `window` is valid; `x` and `y` are valid out pointers.
        if !unsafe { SDL_GetWindowPosition(self.window, &mut x, &mut y) } {
            return;
        }
        let size = WindowState::unpack(self.state_applied)
            .windowed_size
            .map(i32::from);
        let position = position_fraction(bounds, size, [x, y]);
        self.window_settings.set_position(position);
    }

    /// Keeps the display the window is on as the `display` setting, in any mode, as
    /// osu-framework's `CurrentDisplayBindable` writes `LastDisplayDevice`. Lists the
    /// displays only when the window's display changed.
    fn follow_display(&mut self) {
        // SAFETY: `window` is valid.
        let id = unsafe { SDL_GetDisplayForWindow(self.window) };
        if id.0 == 0 || id == self.display_id {
            return;
        }
        let Some(index) = windowing::display_index(id) else {
            self.display_id = id;
            return;
        };
        let state = WindowState {
            display: index,
            ..WindowState::unpack(self.state_applied)
        };
        // Tried again on the next move while a wish waits.
        if self.report(state) {
            self.display_id = id;
        }
    }

    /// Whether the cursor is confined to the window (ADR-0069): in every mode but windowed,
    /// as osu-framework's default `ConfineMouseMode.Fullscreen`, or when SDL reports it
    /// fullscreen. The borderless window on Windows is a plain window without SDL's
    /// fullscreen: unconfined there, a cursor handed to the OS at the screen's edge stays in
    /// the window, no enter event comes, and relative mode (with its sensitivity) would not
    /// come back.
    fn covers_display(&self) -> bool {
        covers_display(
            self.sdl_fullscreen,
            WindowState::unpack(self.state_applied).mode,
        )
    }

    /// Pixels at the right edge the window leaves out of its reported sizes: the extra
    /// column of a borderless window on Windows, in pixels at `scale`.
    fn hack_pixels(&self) -> i32 {
        if self.borderless_hack {
            (windowing::BORDERLESS_WIDTH_HACK as f32 * self.scale.pixels_per_point()).ceil() as i32
        } else {
            0
        }
    }

    /// Publishes pixels per point from the window's current sizes.
    fn store_scale(&self) {
        let (mut pixels, mut points) = (0, 0);
        // SAFETY: `window` is valid; the out pointers are valid or null. On failure the
        // zero sizes are ignored.
        unsafe {
            SDL_GetWindowSizeInPixels(self.window, &mut pixels, ptr::null_mut());
            SDL_GetWindowSize(self.window, &mut points, ptr::null_mut());
        }
        self.scale.store(pixels, points);
    }

    /// Counters updated by [`InputWindow::run`]; share them with the thread that shows
    /// them.
    pub fn counters(&self) -> &Arc<InputCounters> {
        &self.counters
    }

    /// A handle that shows or hides the OS cursor over the window.
    pub fn cursor_visibility(&self) -> CursorVisibility {
        CursorVisibility {
            hidden: Arc::clone(&self.cursor_hidden),
        }
    }

    /// A handle that reads the pointer's last position and buttons (ADR-0124).
    pub fn pointer(&self) -> crate::PointerWatch {
        self.pointer.clone()
    }

    /// Hides or shows the OS cursor as [`CursorVisibility`] last asked.
    fn apply_cursor(&mut self) {
        let hidden = self.cursor_hidden.load(Ordering::Relaxed);
        if hidden == self.cursor_applied {
            return;
        }
        // SAFETY: SDL video is initialised on this thread, which owns the window.
        let done = unsafe {
            if hidden {
                SDL_HideCursor()
            } else {
                SDL_ShowCursor()
            }
        };
        // A failure is tried again after the next event.
        if done {
            self.cursor_applied = hidden;
        }
    }

    /// A handle that blocks the Windows key while a play runs.
    pub fn win_key_block(&self) -> WinKeyBlock {
        WinKeyBlock::new(Arc::clone(&self.win_key_wanted))
    }

    /// Hooks the Windows key while [`WinKeyBlock`] asks and the window has focus.
    fn apply_win_key(&mut self) {
        let wanted = self.win_key_wanted.load(Ordering::Relaxed);
        if self
            .win_key_hook
            .set(should_hook(wanted, self.focused), self.window)
        {
            // Rare (a play starts, pauses, ends, or the focus moves): says which path the
            // block took, as an X11 grab under a Wayland compositor blocks nothing of it.
            tracing::info!(
                on = self.win_key_hook.is_on(),
                wayland = self.wayland,
                "system shortcuts block"
            );
        }
    }

    /// A handle that turns typed text on and off.
    pub fn text_input(&self) -> TextInput {
        TextInput {
            wanted: Arc::clone(&self.text_wanted),
            area: Arc::clone(&self.text_area),
        }
    }

    /// Starts or stops SDL text input as [`TextInput`] last asked.
    fn apply_text_input(&mut self) {
        let wanted = self.text_wanted.load(Ordering::Relaxed);
        self.apply_text_area();
        if wanted == self.text_applied {
            return;
        }
        // SAFETY: SDL video is initialised on this thread, which owns the window.
        let done = unsafe {
            if wanted {
                SDL_StartTextInput(self.window)
            } else {
                SDL_StopTextInput(self.window)
            }
        };
        // A failure is tried again after the next event.
        if done {
            self.text_applied = wanted;
        }
    }

    /// Tells SDL where the text being typed is, if that changed (ADR-0315): the input
    /// method then shows its candidates at the caret rather than in a corner.
    fn apply_text_area(&mut self) {
        let word = self.text_area.load(Ordering::Relaxed);
        if word == self.text_area_applied {
            return;
        }
        let rect = TextArea::unpack(word).map(|a| {
            (
                SDL_Rect {
                    x: i32::from(a.x),
                    y: i32::from(a.y),
                    w: i32::from(a.width),
                    h: i32::from(a.height),
                },
                i32::from(a.cursor),
            )
        });
        // SAFETY: the window is valid and this is the thread that initialised SDL; the
        // rect outlives the call.
        let done = unsafe {
            match &rect {
                Some((rect, cursor)) => SDL_SetTextInputArea(self.window, rect, *cursor),
                None => SDL_SetTextInputArea(self.window, std::ptr::null(), 0),
            }
        };
        // A failure is tried again after the next event.
        if done {
            self.text_area_applied = word;
        }
    }

    /// A handle that turns relative mouse mode on and sets its sensitivity.
    pub fn mouse_settings(&self) -> MouseSettings {
        self.mouse_settings.clone()
    }

    /// Applies the relative mode setting and the OS cursor's visibility to
    /// [`RelativeMouse`]. Without the setting SDL captures the mouse while a button is
    /// held (its default); with it, capture is off, since SDL then sends no
    /// enter/leave and relative mode would not come back, as osu-framework's
    /// `MouseAutoCapture`.
    fn apply_mouse(&mut self) {
        let relative = self.mouse_settings.is_relative();
        if relative != self.relative_applied {
            let capture = if relative { c"0" } else { c"1" };
            // SAFETY: valid C strings; hints may be set at any time.
            unsafe { SDL_SetHint(SDL_HINT_MOUSE_AUTO_CAPTURE, capture.as_ptr()) };
            self.relative_applied = relative;
            let change = self.relative.set_enabled(relative);
            self.apply_change(change);
        }
        let change = self.relative.set_cursor_hidden(self.cursor_applied);
        self.apply_change(change);
    }

    /// Does what [`RelativeMouse`] asked: relative mode first, then the OS cursor.
    fn apply_change(&mut self, change: Change) {
        if let Some(on) = change.relative {
            // SAFETY: `window` is valid and this is the thread that owns it.
            let done = unsafe { SDL_SetWindowRelativeMouseMode(self.window, on) };
            if on && !done {
                self.relative.rejected();
            }
        }
        if let Some([x, y]) = change.warp {
            // SAFETY: `window` is valid and this is the thread that owns it.
            unsafe { SDL_WarpMouseInWindow(self.window, x, y) };
        }
    }

    /// Window events [`RelativeMouse`] follows. Returns whether `event` was one.
    fn follow_window(&mut self, event: &SDL_Event) -> bool {
        // SAFETY: `type` is the common prefix of every SDL_Event variant.
        let kind = SDL_EventType(unsafe { event.r#type });
        // What can change where the window is on the desktop.
        let places = matches!(
            kind,
            SDL_EVENT_WINDOW_MOVED
                | SDL_EVENT_WINDOW_DISPLAY_CHANGED
                | SDL_EVENT_WINDOW_RESIZED
                | SDL_EVENT_WINDOW_ENTER_FULLSCREEN
                | SDL_EVENT_WINDOW_LEAVE_FULLSCREEN
                | SDL_EVENT_WINDOW_FOCUS_GAINED
        );
        let change = match kind {
            SDL_EVENT_WINDOW_FOCUS_GAINED => {
                self.focused = true;
                self.pointer.record_keyboard_focus(true);
                self.relative.set_focused(true)
            }
            SDL_EVENT_WINDOW_FOCUS_LOST => {
                self.focused = false;
                self.pointer.record_keyboard_focus(false);
                self.pointer.release_all();
                self.relative.set_focused(false)
            }
            SDL_EVENT_WINDOW_MOUSE_ENTER => {
                self.pointer.record_outside(false);
                self.relative.set_cursor_in_window(true)
            }
            SDL_EVENT_WINDOW_MOUSE_LEAVE => {
                self.pointer.record_outside(true);
                self.relative.set_cursor_in_window(false)
            }
            SDL_EVENT_WINDOW_ENTER_FULLSCREEN => {
                self.sdl_fullscreen = true;
                self.relative.set_confined(self.covers_display())
            }
            SDL_EVENT_WINDOW_LEAVE_FULLSCREEN => {
                self.sdl_fullscreen = false;
                self.relative.set_confined(self.covers_display())
            }
            SDL_EVENT_WINDOW_RESIZED => {
                // SAFETY: the event type says this is a window event.
                let window = unsafe { event.window };
                let players = window.timestamp >= self.applied_at_ns;
                let hack = if self.borderless_hack {
                    windowing::BORDERLESS_WIDTH_HACK
                } else {
                    0
                };
                self.relative
                    .set_size((window.data1 - hack) as f32, window.data2 as f32);
                self.store_scale();
                self.store_title_bar();
                if players {
                    self.window_resized([window.data1, window.data2]);
                }
                Change::default()
            }
            SDL_EVENT_WINDOW_MOVED | SDL_EVENT_WINDOW_DISPLAY_CHANGED => {
                // SAFETY: the event type says this is a window event.
                let window = unsafe { event.window };
                if window.timestamp >= self.applied_at_ns {
                    self.window_moved();
                }
                Change::default()
            }
            _ => return false,
        };
        self.apply_change(change);
        if places {
            self.publish_origin();
            self.store_refresh();
        }
        true
    }

    /// A handle that makes [`InputWindow::run`] return as if the window was closed.
    pub fn quit_handle(&self) -> QuitHandle {
        QuitHandle {
            alive: Arc::clone(&self.alive),
            wake_event: self.wake_event,
        }
    }

    /// A handle that brings this window to the front from any thread (ADR-0204).
    pub fn raise_handle(&self) -> RaiseHandle {
        RaiseHandle {
            alive: Arc::clone(&self.alive),
            wake_event: self.wake_event,
        }
    }

    /// A handle that copies to and pastes from the clipboard from any thread.
    pub fn clipboard(&self) -> Clipboard {
        Clipboard::linked(
            Arc::clone(&self.clipboard),
            Arc::clone(&self.alive),
            self.wake_event,
        )
    }

    /// A handle that shows the OS folder picker over this window (ADR-0064).
    pub fn folder_dialog(&self) -> FolderDialog {
        FolderDialog::new(Arc::clone(&self.alive), self.dialog_event)
    }

    /// Blocks on OS events until the window is closed or a [`QuitHandle`] asks. Keyboard and mouse events are
    /// stamped with `mapper` and pushed into `sink`; when the ring is full they are
    /// dropped and counted, never waited on. No allocations per input event; window
    /// moves may allocate in SDL (display lookups), as they do in osu-framework. `mapper` is
    /// recalibrated first, since SDL re-bases its clock on every initialisation.
    pub fn run<E, S>(
        &mut self,
        sink: &mut EventSink,
        mapper: &mut TickMapper<E, S>,
    ) -> Result<(), WindowError>
    where
        E: FnMut() -> u64,
        S: FnMut() -> u64,
    {
        let result = self.pump(sink, mapper);
        // Nobody looks after it from here on, and a stalled draw thread would keep it over
        // the desktop with the keyboard.
        if let Some(overlay) = &mut self.overlay {
            overlay.take_off();
        }
        // Nothing runs the hook once the loop is left: a global hook that stays until the
        // window drops would stall every key press of the system while the program shuts
        // down (ADR-0094).
        let _ = self.win_key_hook.set(false, self.window);
        result
    }

    /// The event loop of [`InputWindow::run`].
    fn pump<E, S>(
        &mut self,
        sink: &mut EventSink,
        mapper: &mut TickMapper<E, S>,
    ) -> Result<(), WindowError>
    where
        E: FnMut() -> u64,
        S: FnMut() -> u64,
    {
        mapper.calibrate();
        if !self.origin_published {
            self.publish_origin();
        }
        let mut event = SDL_Event::default();
        let mut close_deadline_ns: Option<u64> = None;
        // SAFETY: SDL is initialised.
        let overlay_deadline_ns = unsafe { SDL_GetTicksNS() }.saturating_add(OVERLAY_MAX_NS);
        loop {
            self.apply_cursor();
            self.apply_win_key();
            self.apply_text_input();
            self.apply_mouse();
            self.apply_window_state();
            self.apply_overlay(overlay_deadline_ns)?;
            // One list for a burst: a display plugged in sends several events at once.
            // SAFETY: SDL is initialised on this thread.
            if self.displays_changed
                && !unsafe { SDL_HasEvents(SDL_EVENT_DISPLAY_FIRST.0, SDL_EVENT_DISPLAY_LAST.0) }
            {
                self.displays_changed = false;
                self.store_refresh();
                self.publish_displays();
                // Rearranging displays can move the fullscreen origin without moving
                // the window to another display or sending a window event.
                self.publish_origin();
            }
            // SAFETY: SDL is initialised.
            if close_deadline_ns.is_some_and(|at| unsafe { SDL_GetTicksNS() } >= at) {
                tracing::warn!("closing: the game did not answer in time");
                self.closed_at_once = true;
                return Ok(());
            }
            if self.overlay.is_some() || close_deadline_ns.is_some() {
                // Looks at the overlay and the time now and then, whatever the OS sends.
                // SAFETY: as below.
                if !unsafe { SDL_WaitEventTimeout(&mut event, OVERLAY_POLL_MS) } {
                    continue;
                }
            // SAFETY: SDL is initialised on this thread; `event` is a valid out pointer.
            } else if !unsafe { SDL_WaitEvent(&mut event) } {
                return Err(WindowError::WaitEvent(sdl_error()));
            }
            self.counters.record_poll();
            // SAFETY: `type` is the common prefix of every SDL_Event variant.
            if self.dialog_event != 0 && unsafe { event.r#type } == self.dialog_event {
                // SAFETY: only `FolderDialog::open` queues events of this registered type,
                // each handled once here, on the thread that owns SDL and the window.
                unsafe { dialog::show(self.window, &event) };
                continue;
            }
            // SAFETY: `type` is the common prefix of every SDL_Event variant.
            if self.wake_event != 0 && unsafe { event.r#type } == self.wake_event {
                // A WindowSettings wake-up (its new state is applied at the loop's top) or a
                // RaiseHandle request.
                // SAFETY: events of this registered type are pushed only as `user` events.
                if unsafe { event.user.code } == QUIT_CODE {
                    return Ok(());
                }
                // SAFETY: as above.
                if unsafe { event.user.code } == CLIPBOARD_CODE {
                    self.clipboard.serve();
                } else if unsafe { event.user.code } == RAISE_CODE {
                    // A minimised window (fullscreen after alt-tab) is restored first: raising
                    // alone does not show it on every backend.
                    // SAFETY: `self.window` is valid; this is the thread that owns it.
                    unsafe {
                        if SDL_GetWindowFlags(self.window).0 & SDL_WINDOW_MINIMIZED.0 != 0 {
                            SDL_RestoreWindow(self.window);
                        }
                        SDL_RaiseWindow(self.window);
                    }
                } else if unsafe { event.user.code } == FREE_SIZE_CODE {
                    // SAFETY: `self.window` is valid; this is the thread that owns it.
                    // On failure the window keeps its size.
                    unsafe { SDL_SetWindowResizable(self.window, true) };
                }
                continue;
            }
            if self.is_foreign_window_event(&event) {
                continue;
            }
            // SAFETY: `type` is the common prefix of every SDL_Event variant.
            match SDL_EventType(unsafe { event.r#type }) {
                // SDL makes a quit of it only for the last window, and the overlay is one.
                kind if kind == SDL_EVENT_QUIT
                    || (kind == SDL_EVENT_WINDOW_CLOSE_REQUESTED && self.overlay.is_some()) =>
                {
                    match &self.close {
                        // The first request is the program's to answer, within a time.
                        Some(close) if self.wake_event != 0 && !close.is_asked() => {
                            close.asked.store(true, Ordering::Relaxed);
                            // SAFETY: SDL is initialised.
                            let now = unsafe { SDL_GetTicksNS() };
                            close_deadline_ns = Some(now.saturating_add(CLOSE_MAX_NS));
                        }
                        Some(_) => {
                            self.closed_at_once = true;
                            return Ok(());
                        }
                        None => return Ok(()),
                    }
                }
                SDL_EVENT_DROP_FILE => {
                    // SAFETY: the event type says this is a drop event; its data is a
                    // NUL-terminated string valid until the next poll, copied here.
                    let path = unsafe { drop_path(&event) };
                    if let (Some(path), Some(callback)) = (path, &mut self.drop) {
                        callback(path);
                    }
                }
                SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED => {
                    // SAFETY: the event type says this is a window event.
                    let window = unsafe { event.window };
                    self.store_scale();
                    self.size
                        .store(window.data1 - self.hack_pixels(), window.data2);
                }
                SDL_EVENT_DISPLAY_CURRENT_MODE_CHANGED => self.store_refresh(),
                // Our own fullscreen mode switches send CURRENT_MODE_CHANGED; the list of
                // modes does not change with it.
                kind if (SDL_EVENT_DISPLAY_FIRST.0..=SDL_EVENT_DISPLAY_LAST.0)
                    .contains(&kind.0) =>
                {
                    self.displays_changed = true;
                }
                SDL_EVENT_KEY_DOWN if is_mode_key(&event) => {
                    // SAFETY: the event type says this is a keyboard event.
                    let key = unsafe { event.key };
                    // Swallowed, repeats too, as osu-framework handles the binding before
                    // the game sees it: Alt+Enter must not also press Enter.
                    if !key.repeat {
                        let state = self.window_settings.cycle_mode();
                        self.apply_window_state();
                        let queued = sink.push(InputEvent {
                            time_ns: mapper.map(key.timestamp),
                            kind: InputKind::WindowMode(state.mode),
                        });
                        if queued {
                            self.counters.record_queued();
                        }
                    }
                }
                SDL_EVENT_MOUSE_MOTION => {
                    // SAFETY: the event type says this is a motion event.
                    let motion = unsafe { &mut event.motion };
                    let sensitivity = self.mouse_settings.sensitivity();
                    let ([x, y], change) = self.relative.motion(
                        [motion.x, motion.y],
                        [motion.xrel, motion.yrel],
                        sensitivity,
                    );
                    // Consumers see the position the game tracks (ADR-0069).
                    motion.x = x;
                    motion.y = y;
                    self.pointer.record_move(x, y);
                    // When relative mode turns off, SDL first restores the OS cursor to
                    // its own position (kept inside the window), then the warp below
                    // moves it to ours: one motion event jumps, as in osu-framework.
                    // SAFETY: `event` came from SDL_WaitEvent just now; the next poll is
                    // after this call.
                    if unsafe { dispatch(&event, sink, mapper) } {
                        self.counters.record_queued();
                    }
                    self.apply_change(change);
                }
                _ if self.follow_window(&event) => {}
                _ => {
                    if let Some((_, InputKind::MouseButton { button, down })) = convert(&event) {
                        self.pointer.record_button(button, down);
                    }
                    // SAFETY: `event` came from SDL_WaitEvent just now; the next poll is
                    // after this call.
                    if unsafe { dispatch(&event, sink, mapper) } {
                        self.counters.record_queued();
                    }
                }
            }
        }
    }
}

/// Per-event work of [`InputWindow::run`]: convert, stamp in engine time, push.
/// Returns whether an event was queued (for text split into chunks, whether any was).
/// Public for allocation tests.
///
/// # Safety
/// As [`convert_text`]: a text event's pointer must be valid for the call.
#[doc(hidden)]
pub unsafe fn dispatch<E, S>(
    event: &SDL_Event,
    sink: &mut EventSink,
    mapper: &mut TickMapper<E, S>,
) -> bool
where
    E: FnMut() -> u64,
    S: FnMut() -> u64,
{
    if let Some((timestamp, kind)) = convert(event) {
        return sink.push(InputEvent {
            time_ns: mapper.map(timestamp),
            kind,
        });
    }
    // SAFETY: passed on from the caller.
    if let Some((timestamp, pieces)) = unsafe { convert_editing(event) } {
        let time_ns = mapper.map(timestamp);
        let mut queued = false;
        for kind in pieces {
            queued |= sink.push(InputEvent { time_ns, kind });
        }
        return queued;
    }
    // SAFETY: passed on from the caller.
    let Some((timestamp, chunks)) = (unsafe { convert_text(event) }) else {
        return false;
    };
    let time_ns = mapper.map(timestamp);
    let mut queued = false;
    for kind in chunks {
        queued |= sink.push(InputEvent { time_ns, kind });
    }
    queued
}

/// The rate the display of `window` runs at now, hertz; 0 when SDL does not know it.
///
/// # Safety
/// `window` is valid and this is the thread that initialised SDL.
unsafe fn refresh_rate(window: *mut SDL_Window) -> f32 {
    // SAFETY: guaranteed by the caller. The mode is SDL's, valid while the display is; read
    // at once.
    unsafe {
        SDL_GetCurrentDisplayMode(SDL_GetDisplayForWindow(window))
            .as_ref()
            .map_or(0.0, |mode| mode.refresh_rate)
    }
}

impl Drop for InputWindow {
    fn drop(&mut self) {
        // While the window and SDL still live: the grab needs them, and a hook must not
        // outlive the thread's message loop.
        let _ = self.win_key_hook.set(false, self.window);
        // `get_mut` synchronises with the drop of a GlContext on another thread, so
        // its SDL calls happen before the teardown below.
        *self.alive.lock().unwrap_or_else(PoisonError::into_inner) = false;
        if Arc::get_mut(&mut self.size).is_none() {
            // A GlContext (possibly current on the draw thread) or a native handle (a
            // swapchain) still points at the window: leak the window and SDL rather
            // than destroy them under it, but leave nothing over the desktop.
            if let Some(overlay) = self.overlay.take() {
                overlay.abandon();
            }
            return;
        }
        // Leave the OS cursor where the game's was, as osu-framework's `Window.Exited`.
        let change = self.relative.set_enabled(false);
        self.apply_change(change);
        // SAFETY: SDL is still initialised on this thread, and no request is shown after
        // `alive` was cleared above.
        if self.dialog_event != 0 {
            unsafe { dialog::fail_queued(self.dialog_event) };
        }
        self.overlay = None;
        // SAFETY: `window` was created by `new` and is destroyed exactly once, on the
        // thread that owns SDL.
        unsafe {
            SDL_DestroyWindow(self.window);
            SDL_Quit();
        }
        SDL_ACTIVE.store(false, Ordering::Release);
    }
}

/// Whether a key-down event is Alt+Enter or F11 with nothing else held (ADR-0070).
fn is_mode_key(event: &SDL_Event) -> bool {
    // SAFETY: called for key-down events only, so `key` is the variant SDL filled.
    let key = unsafe { event.key };
    let Ok(scancode) = u16::try_from(key.scancode.0) else {
        return false;
    };
    if !cycles_mode(scancode, key.r#mod.0) {
        return false;
    }
    let mut count = 0;
    // SAFETY: SDL video is initialised on this thread (the event came from it). The
    // array is SDL's, valid for the program's life and `count` long.
    let pressed = unsafe {
        let state = SDL_GetKeyboardState(&mut count);
        if state.is_null() {
            return true;
        }
        std::slice::from_raw_parts(state, usize::try_from(count).unwrap_or(0))
    };
    // SAFETY: null positions are allowed; SDL is initialised on this thread.
    let buttons = unsafe { SDL_GetMouseState(ptr::null_mut(), ptr::null_mut()) };
    buttons.0 == 0 && only_held(scancode, pressed)
}

pub(crate) fn video_driver() -> String {
    // SAFETY: SDL video is initialised while a window exists.
    let ptr = unsafe { SDL_GetCurrentVideoDriver() };
    if ptr.is_null() {
        return String::new();
    }
    // SAFETY: SDL returns a static NUL-terminated string.
    unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned()
}

/// Sets the hints SDL reads at initialisation, `driver` among them, and starts the video
/// subsystem; on failure shuts SDL down again. SDL_Quit resets hints, so they are set
/// on every attempt.
fn init_video(driver: Option<&CStr>) -> Result<(), WindowError> {
    // Fast parameter checks only: full checks validate every window pointer in a
    // global registry under an rwlock, on each frame's swap (ADR-0018). Our
    // pointers are valid by construction.
    // SAFETY: valid C strings; hints may be set before SDL_Init.
    unsafe { SDL_SetHint(SDL_HINT_INVALID_PARAM_CHECKS, c"1".as_ptr()) };
    // The game shows the text an input method composes in its own field (ADR-0315): the
    // method's composition window does not open in a corner, and SDL sends the text as
    // editing events. The candidates stay the method's, placed at the caret.
    // SAFETY: valid C strings; SDL reads the hint at initialisation.
    unsafe { SDL_SetHint(SDL_HINT_IME_IMPLEMENTED_UI, c"composition".as_ptr()) };
    // X11 defaults to GLX, which has no context priority (ADR-0075).
    #[cfg(target_os = "linux")]
    // SAFETY: valid C strings; X11 reads the hint inside SDL_Init, so set it first.
    // The environment variable still overrides it.
    unsafe {
        SDL_SetHint(sdl3_sys::hints::SDL_HINT_VIDEO_FORCE_EGL, c"1".as_ptr())
    };
    if let Some(driver) = driver {
        // SAFETY: valid C strings; SDL_Init reads the hint, so set it first (ADR-0097).
        unsafe { SDL_SetHint(sdl3_sys::hints::SDL_HINT_VIDEO_DRIVER, driver.as_ptr()) };
    }
    // SAFETY: SDL is not initialised: the caller holds `SDL_ACTIVE`, and a failed
    // attempt shuts SDL down below.
    if !unsafe { SDL_Init(SDL_INIT_VIDEO) } {
        let err = WindowError::Init(sdl_error());
        // SAFETY: undoes the partial initialisation.
        unsafe { SDL_Quit() };
        return Err(err);
    }
    Ok(())
}

pub(crate) fn sdl_error() -> String {
    let ptr = sdl3_sys::error::SDL_GetError();
    if ptr.is_null() {
        return String::new();
    }
    // SAFETY: SDL returns a valid NUL-terminated string owned by SDL.
    unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned()
}

/// The display to ask the bounds of: the one the window is on now, else the last tracked.
fn display_to_ask(tracked: u32, fresh: u32) -> u32 {
    if fresh != 0 { fresh } else { tracked }
}

/// Where the window's top-left is on the desktop: the display's own origin while the window
/// covers it, the window's position otherwise, and nothing on Wayland, which does not tell a
/// window its place. The lookups run only when needed.
fn window_origin(
    covers_display: bool,
    wayland: bool,
    display_origin: impl FnOnce() -> Option<[i32; 2]>,
    window_position: impl FnOnce() -> Option<[i32; 2]>,
) -> Option<[i32; 2]> {
    if covers_display {
        display_origin()
    } else if wayland {
        None
    } else {
        window_position()
    }
}

/// See [`InputWindow::covers_display`].
// Ported from osu-framework 2026.921.1: osu.Framework/Platform/SDL3/SDL3Window.Input.cs (updateConfineMode)
// Unlike there, SDL's own fullscreen confines too, whatever the mode wished; and only
// `RelativeMouse` is confined, not the OS cursor (`CursorState.Confined`).
fn covers_display(sdl_fullscreen: bool, mode: WindowMode) -> bool {
    sdl_fullscreen || mode != WindowMode::Windowed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_display_asked_is_the_one_the_window_is_on_now() {
        // A Wayland window that never got a moved event has no tracked display.
        assert_eq!(display_to_ask(0, 3), 3);
        assert_eq!(display_to_ask(2, 3), 3);
        assert_eq!(display_to_ask(2, 0), 2);
        assert_eq!(display_to_ask(0, 0), 0);
    }

    #[test]
    fn the_origin_is_the_displays_when_covering_it_and_unknown_on_wayland_otherwise() {
        let display = || Some([1920, 0]);
        let position = || Some([40, 60]);
        assert_eq!(
            window_origin(true, true, display, position),
            Some([1920, 0])
        );
        assert_eq!(
            window_origin(true, false, display, position),
            Some([1920, 0])
        );
        assert_eq!(window_origin(false, true, display, position), None);
        assert_eq!(
            window_origin(false, false, display, position),
            Some([40, 60])
        );
        // A display without bounds leaves it unknown, a covering window never asks the
        // window's position.
        assert_eq!(
            window_origin(true, false, || None, || panic!("not asked")),
            None
        );
        assert_eq!(
            window_origin(false, false, || panic!("not asked"), position),
            Some([40, 60])
        );
    }

    #[test]
    fn every_mode_but_windowed_confines_the_cursor() {
        assert!(covers_display(false, WindowMode::Fullscreen));
        // Not fullscreen for SDL on Windows, yet confined.
        assert!(covers_display(false, WindowMode::Borderless));
        assert!(!covers_display(false, WindowMode::Windowed));
        assert!(covers_display(true, WindowMode::Windowed));
    }

    #[test]
    fn cursor_visibility_handles_share_one_wish() {
        let a = CursorVisibility {
            hidden: Arc::default(),
        };
        let b = a.clone();
        assert!(!a.is_hidden());
        b.set_hidden(true);
        assert!(a.is_hidden());
    }

    #[test]
    fn text_input_handles_share_one_wish() {
        let a = TextInput::default();
        let b = a.clone();
        assert!(!a.is_enabled());
        b.set_enabled(true);
        assert!(a.is_enabled());
        a.set_enabled(false);
        assert!(!b.is_enabled());
    }
}

#[cfg(test)]
mod text_area_tests {
    use super::*;

    #[test]
    fn the_text_area_wish_keeps_the_field_and_the_caret() {
        let input = TextInput::default();
        assert_eq!(input.area(), None);
        let area = TextArea {
            x: -20,
            y: 540,
            width: 612,
            height: 38,
            cursor: 117,
        };
        input.set_area(Some(area));
        assert_eq!(input.area(), Some(area));
        // A field never has no height: it is at least a point tall.
        input.set_area(Some(TextArea { height: 0, ..area }));
        assert_eq!(input.area().map(|a| a.height), Some(1));
        input.set_area(None);
        assert_eq!(input.area(), None);
    }
}
