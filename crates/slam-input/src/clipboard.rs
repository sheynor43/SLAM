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
    /// Polling an idle clipboard on the update thread only reads this flag.
    paste_ready: AtomicBool,
    paste_wanted: AtomicBool,
}

impl Shared {
    fn publish_paste(&self, text: String) {
        let mut incoming = self.incoming.lock().unwrap_or_else(PoisonError::into_inner);
        *incoming = Some(text);
        // Change the flag under the same lock as the text, including on replacement.
        self.paste_ready.store(true, Ordering::Release);
    }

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
            // On X11 and Wayland this asks the clipboard's owner and can hold the input thread
            // for a round trip (up to SDL's timeout if the owner hangs). It only runs on an
            // explicit paste, never during play.
            // SAFETY: SDL video is initialised on this thread. The result is NUL-terminated
            // and ours to free; only its first `MAX_PASTE` bytes are copied before that.
            let text = unsafe {
                let raw = SDL_GetClipboardText();
                if raw.is_null() {
                    String::new()
                } else {
                    let text = utf8_prefix(CStr::from_ptr(raw).to_bytes(), MAX_PASTE);
                    SDL_free(raw.cast());
                    text
                }
            };
            self.publish_paste(text);
        }
    }
}

/// The first `max` bytes of `bytes` as text: a character cut by the limit is dropped, other
/// invalid UTF-8 becomes U+FFFD. Only the kept bytes are copied.
fn utf8_prefix(bytes: &[u8], max: usize) -> String {
    let mut head = &bytes[..bytes.len().min(max)];
    if head.len() < bytes.len() {
        // Drop a character split by the cut (at most 3 continuation bytes).
        if let Err(e) = std::str::from_utf8(head)
            && e.error_len().is_none()
        {
            head = &head[..e.valid_up_to()];
        }
    }
    String::from_utf8_lossy(head).into_owned()
}

/// Copies text to the clipboard and asks for it back, from any thread. Both go through the
/// window thread, so a paste arrives a moment after [`Clipboard::request_paste`]: poll
/// [`Clipboard::take_paste`]. The default handle belongs to no window: it keeps the last
/// copied text and gives it back (for tests).
#[derive(Clone, Default)]
pub struct Clipboard {
    shared: Arc<Shared>,
    link: Option<Link>,
    /// Belongs to a window whose wake event could not be registered: requests are dropped
    /// rather than faking a clipboard.
    dead: bool,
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
        if wake_event == 0 {
            tracing::warn!("no wake event for the window: clipboard copy and paste are off");
        }
        Clipboard {
            shared,
            link: (wake_event != 0).then_some(Link { alive, wake_event }),
            dead: wake_event == 0,
        }
    }

    fn wake(&self) {
        if self.dead {
            self.shared
                .outgoing
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            self.shared.paste_wanted.store(false, Ordering::Release);
            return;
        }
        let Some(link) = &self.link else {
            // No window: answer at once.
            let out = self
                .shared
                .outgoing
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            if self.shared.paste_wanted.swap(false, Ordering::AcqRel) {
                self.shared.publish_paste(out.unwrap_or_default());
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
        if !self.shared.paste_ready.load(Ordering::Acquire) {
            return None;
        }
        let mut incoming = self.shared.incoming.try_lock().ok()?;
        self.shared.paste_ready.store(false, Ordering::Release);
        incoming.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polling_skips_unpublished_text_and_retries_a_busy_paste() {
        let clipboard = Clipboard::default();
        let shared = &clipboard.shared;
        *shared.incoming.lock().unwrap() = Some("unpublished".into());
        assert_eq!(clipboard.take_paste(), None);
        shared.publish_paste("first".into());
        let busy = shared.incoming.lock().unwrap();
        assert_eq!(clipboard.take_paste(), None);
        drop(busy);
        assert_eq!(clipboard.take_paste().as_deref(), Some("first"));
        assert!(!shared.paste_ready.load(Ordering::Acquire));
        shared.publish_paste("second".into());
        shared.publish_paste("latest".into());
        assert_eq!(clipboard.take_paste().as_deref(), Some("latest"));
        assert_eq!(clipboard.take_paste(), None);
    }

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
        assert_eq!(utf8_prefix("ab".repeat(10).as_bytes(), 5), "ababa");
        assert_eq!(utf8_prefix("жж".as_bytes(), 3), "ж");
        assert_eq!(utf8_prefix("жж".as_bytes(), 4), "жж");
        assert_eq!(utf8_prefix(b"a\xffb", 10), "a\u{FFFD}b");
    }

    #[test]
    fn a_window_without_a_wake_event_drops_requests() {
        let clipboard = Clipboard::linked(Arc::default(), Arc::new(Mutex::new(true)), 0);
        clipboard.copy("hello");
        clipboard.request_paste();
        assert_eq!(clipboard.take_paste(), None);
    }
}
