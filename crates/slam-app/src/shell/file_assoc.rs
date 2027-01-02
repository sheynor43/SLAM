//! The update tick's side of the file associations (ADR-0204): the start-up offer, the jobs
//! sent to the `slam-file-assoc` thread (`crate::file_assoc`) and the toasts of its answers.
//! The registry and the XDG tools are never touched on this thread.

use super::{AppScreen, ShellState};
use crate::file_assoc::{FileAssocLink, Job, Outcome};

/// The associations' state on the update thread.
#[derive(Default)]
pub struct AssocSide {
    link: Option<FileAssocLink>,
    /// The start-up offer is due: shown once the screen on top is not a play.
    offer_due: bool,
}

impl ShellState {
    /// A shell whose associations are done by the thread behind `link` (ADR-0204). With the
    /// setting on, the entries are checked at once (and rewritten if they changed); with it
    /// off and the offer not yet made, the offer is made on the first tick.
    pub fn with_file_assoc(mut self, link: FileAssocLink) -> ShellState {
        let general = &self.settings.general;
        if general.file_associations {
            link.send(Job::SelfHeal);
        } else {
            self.assoc.offer_due = !general.file_associations_offered;
        }
        self.assoc.link = Some(link);
        self
    }

    /// Sends the thread the job that follows the setting having been `before` and now
    /// being what the settings say (settings panel closed).
    pub(super) fn follow_file_associations(&mut self, before: bool) {
        let now = self.settings.general.file_associations;
        if now != before
            && let Some(link) = &self.assoc.link
        {
            link.send(if now { Job::Register } else { Job::Unregister });
        }
    }

    pub(super) fn notification_assoc_offer(&self) -> bool {
        self.assoc.link.is_some() && !self.settings.general.file_associations
    }

    /// A press on the offer toast: turns the setting on, in an open panel's draft too, saves
    /// it and registers. Returns whether it did.
    pub(super) fn accept_file_assoc_offer(&mut self) -> bool {
        let Some(link) = &self.assoc.link else {
            return false;
        };
        if self.settings.general.file_associations {
            return false;
        }
        link.send(Job::Register);
        self.settings.general.file_associations = true;
        if let Some(editing) = &mut self.editing {
            editing.general.file_associations = true;
        }
        self.save_request = Some(Box::new(self.settings.clone()));
        true
    }

    /// Makes the offer once it is due and takes what the thread answered. Allocates only
    /// when an answer or the offer comes.
    pub(super) fn tick_file_assoc(&mut self, now_ns: u64) {
        // Accepted before it was shown (from the settings, say): nothing left to offer.
        if self.assoc.offer_due && self.settings.general.file_associations {
            self.assoc.offer_due = false;
        }
        if self.assoc.offer_due && !matches!(self.stack.top(), AppScreen::Play(_)) {
            self.assoc.offer_due = false;
            self.show_notice(crate::import::TOAST_ASSOC_OFFER, now_ns);
            // Shown once, whatever the player does with it.
            for settings in std::iter::once(&mut self.settings).chain(self.editing.as_mut()) {
                settings.general.file_associations_offered = true;
            }
            self.save_request = Some(Box::new(self.settings.clone()));
        }
        while let Some(outcome) = self.assoc.link.as_ref().and_then(|link| link.poll()) {
            match outcome {
                Outcome::Registered => self.show_notice(crate::import::TOAST_ASSOC_ON, now_ns),
                Outcome::Unregistered => self.show_notice(crate::import::TOAST_ASSOC_OFF, now_ns),
                Outcome::Failed(reason) => {
                    tracing::warn!("file associations: {reason}");
                    self.show_failure(crate::import::TOAST_ASSOC_FAILED, reason, now_ns);
                }
                Outcome::Healed | Outcome::Current => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use slam_ui::theme::Theme;

    use super::*;
    use crate::settings::Settings;

    type Jobs = Arc<Mutex<Vec<Job>>>;

    /// A link whose thread records the jobs and answers each with `answer`.
    fn link(answer: Outcome) -> (FileAssocLink, Jobs) {
        let jobs: Jobs = Arc::default();
        let seen = Arc::clone(&jobs);
        let link = FileAssocLink::spawn_with(Box::new(move |job| {
            seen.lock().unwrap().push(job);
            answer.clone()
        }))
        .unwrap();
        (link, jobs)
    }

    fn shell(settings: Settings, link: FileAssocLink) -> ShellState {
        ShellState::new(Theme::default(), 1280.0, 720.0, 1.0)
            .with_settings(settings)
            .with_file_assoc(link)
    }

    /// Waits for the thread to have done `count` jobs.
    fn wait_for(jobs: &Jobs, count: usize) {
        for _ in 0..1000 {
            if jobs.lock().unwrap().len() >= count {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("the thread did not run {count} jobs");
    }

    /// Ticks until the toast shows or gives up.
    fn tick_until_toast(s: &mut ShellState, now_ns: u64) -> bool {
        for _ in 0..1000 {
            s.tick_file_assoc(now_ns);
            if s.toast.is_shown() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        false
    }

    #[test]
    fn the_offer_comes_once_and_is_saved_as_made() {
        let (link, jobs) = link(Outcome::Registered);
        let mut s = shell(Settings::default(), link);
        assert!(s.take_save_request().is_none());
        s.tick_file_assoc(1);
        assert!(s.toast.is_shown());
        assert_eq!(s.toast.frame().variant, crate::import::TOAST_ASSOC_OFFER);
        assert!(s.settings.general.file_associations_offered);
        assert!(!s.settings.general.file_associations);
        assert!(
            s.take_save_request()
                .is_some_and(|saved| saved.general.file_associations_offered)
        );
        s.tick_file_assoc(2);
        assert!(s.take_save_request().is_none());
        assert!(jobs.lock().unwrap().is_empty());
    }

    #[test]
    fn no_offer_after_it_was_made_or_with_the_setting_on() {
        for (on, offered) in [(false, true), (true, false), (true, true)] {
            let (link, _jobs) = link(Outcome::Current);
            let mut settings = Settings::default();
            settings.general.file_associations = on;
            settings.general.file_associations_offered = offered;
            let mut s = shell(settings, link);
            s.tick_file_assoc(1);
            assert!(!s.toast.is_shown(), "{on} {offered}");
            assert!(s.take_save_request().is_none());
        }
    }

    #[test]
    fn accepting_the_offer_turns_the_setting_on_and_registers() {
        let (link, jobs) = link(Outcome::Registered);
        let mut s = shell(Settings::default(), link);
        assert!(s.accept_file_assoc_offer());
        assert!(s.settings.general.file_associations);
        assert!(
            s.take_save_request()
                .is_some_and(|saved| saved.general.file_associations)
        );
        wait_for(&jobs, 1);
        assert_eq!(*jobs.lock().unwrap(), [Job::Register]);
        assert!(tick_until_toast(&mut s, 5));
        assert_eq!(s.toast.frame().variant, crate::import::TOAST_ASSOC_ON);
        // Nothing to accept the second time.
        assert!(!s.accept_file_assoc_offer());
    }

    #[test]
    fn a_start_with_the_setting_on_self_heals_silently() {
        let (link, jobs) = link(Outcome::Healed);
        let mut settings = Settings::default();
        settings.general.file_associations = true;
        let mut s = shell(settings, link);
        wait_for(&jobs, 1);
        assert_eq!(*jobs.lock().unwrap(), [Job::SelfHeal]);
        std::thread::sleep(std::time::Duration::from_millis(20));
        s.tick_file_assoc(1);
        assert!(!s.toast.is_shown());
    }

    #[test]
    fn changing_the_setting_sends_the_matching_job() {
        let (link, jobs) = link(Outcome::Unregistered);
        let mut settings = Settings::default();
        settings.general.file_associations = true;
        let mut s = shell(settings, link);
        s.follow_file_associations(true);
        s.settings.general.file_associations = false;
        s.follow_file_associations(true);
        wait_for(&jobs, 2);
        assert_eq!(*jobs.lock().unwrap(), [Job::SelfHeal, Job::Unregister]);
        assert!(tick_until_toast(&mut s, 5));
        assert_eq!(s.toast.frame().variant, crate::import::TOAST_ASSOC_OFF);
    }

    #[test]
    fn a_failure_shows_its_reason() {
        let (link, _jobs) = link(Outcome::Failed(crate::failure::Failure::known(
            "error-write-access",
            "access denied",
        )));
        let mut settings = Settings::default();
        settings.general.file_associations = true;
        let mut s = shell(settings, link);
        assert!(tick_until_toast(&mut s, 5));
        assert_eq!(s.toast.frame().variant, crate::import::TOAST_ASSOC_FAILED);
        assert!(s.toast.frame().dynamic);
        assert_eq!(&*s.toast_text.text, "access denied");
        let loc = slam_ui::i18n::Localizer::builtin().unwrap();
        loc.set_language("zh-CN").unwrap();
        let record = &s.notifications.history.records()[0];
        assert!(
            record
                .failure
                .as_ref()
                .unwrap()
                .render(&loc)
                .contains("访问被拒绝")
        );
    }
}
