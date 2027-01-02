//! Telling the player that the audio output failed (ADR-0318). The host knows it; the state
//! shows it, once the intro is over.

use super::*;
use crate::failure::Failure;
use crate::import;
use output::Reason;

/// What happened to the output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AudioTrouble {
    /// No output opened: there is no sound.
    NotOpened,
    /// The open output failed: the sound is gone.
    Lost,
    /// The chosen output did not open: the one before it plays on.
    Previous,
    /// The chosen device is not there: the system's default plays.
    Substitute,
}

impl AudioTrouble {
    fn toast(self) -> u8 {
        match self {
            AudioTrouble::NotOpened => import::TOAST_AUDIO_FAILED,
            AudioTrouble::Lost => import::TOAST_AUDIO_LOST,
            AudioTrouble::Previous => import::TOAST_AUDIO_PREVIOUS,
            AudioTrouble::Substitute => import::TOAST_AUDIO_SUBSTITUTE,
        }
    }
}

/// The second line of the notice.
fn words(trouble: AudioTrouble, reason: Reason) -> &'static str {
    match (trouble, reason) {
        // Nobody says why an open output failed.
        (AudioTrouble::Lost, _) => "audio-trouble-lost-hint",
        (_, Reason::Busy) => "audio-trouble-busy",
        (_, Reason::NotFound) => "audio-trouble-not-found",
        (_, Reason::Other) => "audio-trouble-other",
    }
}

impl ShellState {
    /// Keeps the newest trouble to show.
    pub(super) fn note_audio_trouble(&mut self, trouble: AudioTrouble, reason: Reason) {
        self.audio_trouble = Some((trouble, reason));
    }

    /// Shows it once per note. Allocates only then.
    pub(super) fn tick_audio_trouble(&mut self, now_ns: u64) {
        if self.intro.is_some() {
            return;
        }
        if let Some((trouble, reason)) = self.audio_trouble.take() {
            self.show_failure(
                trouble.toast(),
                Failure::new(words(trouble, reason)),
                now_ns,
            );
        }
    }

    /// Whether the settings closed since last asked.
    pub(super) fn take_settings_closed(&mut self) -> bool {
        std::mem::take(&mut self.settings_closed)
    }
}
