//! Clipboard text for the threads that do not own the window. SDL's clipboard calls belong
//! to the window thread, so the update thread leaves its requests in a shared box and wakes
//! the window ([`Clipboard`]); the window answers on its own thread ([`Shared::serve`]).

use std::ffi::{CStr, CString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use sdl3_sys::clipboard::{SDL_GetClipboardText, SDL_SetClipboardText};
use sdl3_sys::events::{SDL_Event, SDL_PushEvent, SDL_UserEvent};
use sdl3_sys::stdinc::SDL_free;

/// The `code` of the wake event that asks the window to serve the clipboard.
pub(crate) const CLIPBOARD_CODE: i32 = 2;

/// The longest text taken from the clipboard, in bytes; the rest is cut.
const MAX_PASTE: usize = 4096;

/// What the handles and the window share.
#[derive(Default)]
pub(crate) struct Shared {
    /// Text to put on the clipboard, left by [`Clipboard::copy`].
    outgoing: Mutex<Option<String>>,
    /// The clipboard's text, left for [`Clipboard::take_paste`].
    incoming: Mutex<Option<String>>,
    paste_wanted: AtomicBool,
}

impl Shared {
    /// Does what the handles asked, on the window thread.
    pub(crate) fn serve(&self) {
        let out = self
            .outgoing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(text) = out
            && let Ok(text) = CString::new(text)
        {
            // SAFETY: SDL video is initialised on this thread; `text` is NUL-terminated.
            unsafe { SDL_SetClipboardText(text.as_ptr()) };
        }
        if self.paste_wanted.swap(false, Ordering::AcqRel) {
            // SAFETY: SDL video is initialised on this thread. The result is NUL-terminated
            // and ours to free; it is copied before that.
            let text = unsafe {
                let raw = SDL_GetClipboardText();
                if raw.is_null() {
                    String::new()
                } else {
                    let text = CStr::from_ptr(raw).to_string_lossy().into_owned();
                    SDL_free(raw.cast());
                    text
                }
            };
            *self.incoming.lock().unwrap_or_else(PoisonError::into_inner) =
                Some(cut(text, MAX_PASTE));
        }
    }
}

fn cut(mut text: String, max: usize) -> String {
    if text.len() > max {
        let mut end = max;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

/// Copies text to the clipboard and asks for it back, from any thread. Both go through the
/// window thread, so a paste arrives a moment after [`Clipboard::request_paste`]: poll
/// [`Clipboard::take_paste`]. The default handle belongs to no window: it keeps the last
/// copied text and gives it back (for tests).
#[derive(Clone, Default)]
pub struct Clipboard {
    shared: Arc<Shared>,
    link: Option<Link>,
}

#[derive(Clone)]
struct Link {
    alive: Arc<Mutex<bool>>,
    wake_event: u32,
}

impl Clipboard {
    pub(crate) fn linked(
        shared: Arc<Shared>,
        alive: Arc<Mutex<bool>>,
        wake_event: u32,
    ) -> Clipboard {
        Clipboard {
            shared,
            link: (wake_event != 0).then_some(Link { alive, wake_event }),
        }
    }

    fn wake(&self) {
        let Some(link) = &self.link else {
            // No window: answer at once.
            let out = self
                .shared
                .outgoing
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            if self.shared.paste_wanted.swap(false, Ordering::AcqRel) {
                *self
                    .shared
                    .incoming
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = Some(out.unwrap_or_default());
            }
            return;
        };
        let alive = link.alive.lock().unwrap_or_else(PoisonError::into_inner);
        if !*alive {
            return;
        }
        let mut event = SDL_Event {
            user: SDL_UserEvent {
                r#type: link.wake_event,
                code: CLIPBOARD_CODE,
                ..Default::default()
            },
        };
        // SAFETY: SDL is initialised while `alive` is set, and the window's drop waits for
        // this lock before shutting SDL down. SDL_PushEvent is thread-safe.
        unsafe { SDL_PushEvent(&mut event) };
    }

    /// Puts `text` on the clipboard. Allocates and takes a lock: for a key press, not a
    /// frame.
    pub fn copy(&self, text: &str) {
        *self
            .shared
            .outgoing
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(text.to_owned());
        self.wake();
    }

    /// Asks for the clipboard's text; it shows up in [`Clipboard::take_paste`].
    pub fn request_paste(&self) {
        self.shared.paste_wanted.store(true, Ordering::Release);
        self.wake();
    }

    /// The text asked for with [`Clipboard::request_paste`], once it has arrived (empty
    /// when the clipboard holds none). Never waits for a lock.
    pub fn take_paste(&self) -> Option<String> {
        self.shared.incoming.try_lock().ok()?.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handle_without_a_window_gives_back_what_was_copied() {
        let clipboard = Clipboard::default();
        assert_eq!(clipboard.take_paste(), None);
        clipboard.copy("hello");
        clipboard.request_paste();
        assert_eq!(clipboard.take_paste().as_deref(), Some("hello"));
        assert_eq!(clipboard.take_paste(), None);
    }

    #[test]
    fn a_long_text_is_cut_on_a_character_boundary() {
        assert_eq!(cut("ab".repeat(10), 5), "ababa");
        assert_eq!(cut("жж".to_string(), 3), "ж");
    }
}
