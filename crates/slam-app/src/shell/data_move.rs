//! Moving the data folder in the shell (ADR-0270): the settings' button, the notices and the
//! restart that finishes the move.

use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use super::*;
use crate::data_move::{Event, Mover, Refusal, Report, take_report};
use crate::import;

#[derive(Default)]
pub(super) struct DataMoveSide {
    /// Opens the folder dialog; its answers come in `picked`.
    pick: Option<Box<dyn Fn() + Send>>,
    picked: Option<Receiver<PathBuf>>,
    mover: Option<Mover>,
    /// The per cent the notification centre was told of.
    told: u32,
    /// Copied: the game restarts once no play is on.
    ready: bool,
    /// What the start had to say was asked for.
    reported: bool,
}

impl DataMoveSide {
    /// Asks for a folder, unless a move is on.
    pub(super) fn pick(&self) {
        if self.mover.is_none()
            && !self.ready
            && let Some(pick) = &self.pick
        {
            pick();
        }
    }

    pub(super) fn progress(&self) -> Option<f32> {
        self.mover.as_ref().map(Mover::progress)
    }
}

impl ShellState {
    /// Opens the dialog with `pick`; its answers come in `picked`. By reference: the state is
    /// big, and every one moved adds to the stack of the start.
    pub(super) fn set_data_move(&mut self, pick: Box<dyn Fn() + Send>, picked: Receiver<PathBuf>) {
        self.data_move.pick = Some(pick);
        self.data_move.picked = Some(picked);
    }

    fn data_move_text(&self, key: &str) -> String {
        self.localizer
            .as_ref()
            .map_or_else(String::new, |l| l.format(key, None).into_owned())
    }

    /// Once per tick: what the start did, a folder picked, the move's news. Allocates only
    /// when there is any.
    pub(super) fn tick_data_move(&mut self, now_ns: u64) {
        if !self.data_move.reported && self.intro.is_none() {
            self.data_move.reported = true;
            if let Some(report) = take_report() {
                self.show_data_report(report, now_ns);
            }
        }
        let picked = self.data_move.picked.as_ref();
        if let Some(folder) = picked.and_then(|picked| picked.try_recv().ok())
            && self.data_move.mover.is_none()
            && let Some(dirs) = crate::settings::Dirs::detect()
        {
            self.data_move.told = 0;
            match Mover::start(dirs, folder) {
                Ok(mover) => self.data_move.mover = Some(mover),
                Err(e) => {
                    self.show_dynamic_notice(import::TOAST_DATA_FAILED, e.to_string(), now_ns)
                }
            }
        }
        if let Some(event) = self.data_move.mover.as_ref().and_then(Mover::poll) {
            self.data_move_event(event, now_ns);
        }
        let told = self
            .data_move
            .progress()
            .map_or(0, |share| (share * 100.0) as u32);
        if told != self.data_move.told {
            self.data_move.told = told;
            self.notifications.invalidate();
        }
        if self.data_move.ready && !self.playing() {
            self.data_move.ready = false;
            crate::update::request_restart();
            self.quit_request = true;
        }
    }

    pub(super) fn data_move_event(&mut self, event: Event, now_ns: u64) {
        if !matches!(event, Event::Started) {
            self.data_move.mover = None;
            self.notifications.invalidate();
        }
        match event {
            Event::Started => self.show_notice(import::TOAST_DATA_MOVING, now_ns),
            Event::Refused(refusal) => {
                let key = match refusal {
                    Refusal::Portable => "data-move-portable",
                    Refusal::Same => "data-move-same",
                    Refusal::Taken => "data-move-taken",
                    Refusal::Name => "data-move-name",
                };
                let reason = self.data_move_text(key);
                self.show_dynamic_notice(import::TOAST_DATA_FAILED, reason, now_ns);
            }
            Event::Failed(reason) => {
                self.show_dynamic_notice(import::TOAST_DATA_FAILED, reason, now_ns);
            }
            Event::Ready => self.data_move.ready = true,
        }
    }

    fn show_data_report(&mut self, report: Report, now_ns: u64) {
        let (variant, detail) = match report {
            Report::Moved(folder) => (import::TOAST_DATA_MOVED, folder.display().to_string()),
            Report::Failed(reason) => (import::TOAST_DATA_FAILED, reason),
            Report::Gone(folder) => {
                let mut args = slam_ui::i18n::FluentArgs::new();
                args.set("folder", folder.display().to_string());
                let reason = self.localizer.as_ref().map_or_else(String::new, |l| {
                    l.format("data-move-gone", Some(&args)).into_owned()
                });
                (import::TOAST_DATA_FAILED, reason)
            }
            Report::Missing(folder) => (import::TOAST_DATA_MISSING, folder.display().to_string()),
        };
        self.show_dynamic_notice(variant, detail, now_ns);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> ShellState {
        let mut state = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0);
        state.set_localizer(Arc::new(Localizer::builtin().unwrap()));
        state
    }

    #[test]
    fn a_copied_folder_restarts_the_game() {
        let mut s = state();
        s.data_move_event(Event::Started, 1);
        assert_eq!(s.toast.frame().variant, import::TOAST_DATA_MOVING);
        s.tick_data_move(2);
        assert!(!s.take_quit_request());
        s.data_move.ready = true;
        s.tick_data_move(3);
        assert!(s.take_quit_request());
    }

    #[test]
    fn a_folder_that_cannot_take_it_says_why() {
        for refusal in [
            Refusal::Portable,
            Refusal::Same,
            Refusal::Taken,
            Refusal::Name,
        ] {
            let mut s = state();
            s.data_move_event(Event::Refused(refusal), 1);
            assert_eq!(s.toast.frame().variant, import::TOAST_DATA_FAILED);
            assert!(!s.toast_text.text.starts_with("data-move"), "{refusal:?}");
            assert!(!s.take_quit_request());
        }
    }
}
