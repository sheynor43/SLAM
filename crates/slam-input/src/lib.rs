//! Window and input handling, input event timestamps, input thread.
//!
//! The OS main thread owns the SDL window and blocks in [`InputWindow::run`] until the
//! OS delivers an event. Each keyboard/mouse event is converted to an [`InputEvent`]
//! stamped with the time SDL attached to it, translated into the engine clock by
//! [`TickMapper`], and pushed into a lock-free SPSC ring ([`EventSink`]) that the
//! update thread drains through [`EventSource`]. A [`Notify`] set on the sink wakes the
//! update thread after each queued event. A window made with
//! [`InputWindow::new_opengl`] hands its [`GlContext`] to the draw thread.
//! [`InputCounters`] count the main thread's wake-ups and queued events. A
//! [`FolderDialog`] shows the OS folder picker from any thread. [`TextInput`] turns typed
//! text ([`InputKind::Text`]) on and off from any thread. [`MouseSettings`] turns relative
//! ("high precision") mouse mode on and sets its sensitivity (ADR-0069). A
//! [`DisplaysCallback`] gets the display list for the settings screen (ADR-0072).

mod clipboard;
mod clock;
mod convert;
mod counters;
mod dialog;
mod displays;
mod drop;
mod event;
mod gl;
mod message_box;
mod mode;
#[cfg(windows)]
mod native;
// Only Wayland opens one so far (ADR-0256).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod overlay;
mod pointer;
mod relative;
mod ring;
mod video_driver;
mod win_key;
mod window;
mod windowing;

pub use clipboard::Clipboard;
pub use clock::{
    MAX_BRACKET_NS, MAX_REJECTIONS, RECALIBRATE_INTERVAL_NS, RETRY_SPACING_NS, TickMapper,
    sdl_ticks_ns,
};
pub use convert::{convert, convert_editing, convert_text};
pub use counters::InputCounters;
pub use dialog::{FolderCallback, FolderDialog, FolderPick};
pub use displays::{Display, Displays, DisplaysCallback};
pub use drop::DropCallback;
pub use event::{CompositionPiece, InputEvent, InputKind, MouseButton, TextChunk};
pub use gl::{ContextPriority, GlContext, PriorityOutcome, PriorityRequest};
pub use message_box::show_error_box;
pub use mode::{
    DEFAULT_POSITION, DEFAULT_WINDOWED_SIZE, MAX_DISPLAY, MAX_SIDE, MIN_WINDOWED_SIZE,
    POSITION_RANGE, WindowMode, WindowRefresh, WindowScale, WindowSettings, WindowState,
    clamp_position,
};
#[cfg(windows)]
pub use native::NativeHandle;
pub use pointer::PointerWatch;
pub use relative::{MAX_SENSITIVITY, MIN_SENSITIVITY, MouseSettings};
pub use ring::{BUTTON_RESERVE, EventSink, EventSource, Notify, event_ring};
pub use video_driver::{VIDEO_DRIVER_ENV, VideoDriver, preferred_video_driver, set_video_driver};
pub use win_key::WinKeyBlock;
pub use window::{
    CloseRequest, CursorVisibility, FreeSizeHandle, InputWindow, QuitHandle, RaiseHandle, TextArea,
    TextInput, WindowError, dispatch,
};
