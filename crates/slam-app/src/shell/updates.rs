//! The update tick's side of the self-updater (ADR-0185): the state shown on the settings
//! panel's rows and in the toasts. The thread (`crate::update`) does the network and file
//! work; this only sends it commands and polls what it tells.

use slam_ui::i18n::{FluentArgs, Localizer};
use slam_ui::settings_screen::SettingsScreen;
use slam_ui::widgets::BadgeKind;

use super::rows::Row;
use crate::update::{Channel, Command, Event, Failure, State, Updater};

/// The toast variants of the updater, after the import and pin ones (`import::toast_keys`).
pub const TOAST_AVAILABLE: u8 = 9;
pub const TOAST_READY: u8 = 10;

/// How long after a check the next one comes by itself (ADR-0284).
const CHECK_EVERY_NS: u64 = 6 * 60 * 60 * 1_000_000_000;

/// What a poll found out.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Polled {
    /// The state changed: the rows need to be shown again.
    pub changed: bool,
    /// A toast to show.
    pub toast: Option<u8>,
    /// The files are in place: the application restarts.
    pub installed: bool,
}

/// The badge of the version line, per state of the updater ([`badge_index`]): the tone and
/// the key of its text, in the same order.
pub const BADGE_TONES: [BadgeKind; 8] = [
    BadgeKind::Recommended,
    BadgeKind::New,
    BadgeKind::Experimental,
    BadgeKind::Experimental,
    BadgeKind::New,
    BadgeKind::Unsupported,
    BadgeKind::Restart,
    BadgeKind::Experimental,
];
pub const BADGE_KEYS: [&str; 8] = [
    "settings-updates-badge-up-to-date",
    "settings-updates-badge-available",
    "settings-updates-badge-checking",
    "settings-updates-badge-downloading",
    "settings-updates-badge-ready",
    "settings-updates-badge-failed",
    "settings-updates-badge-unavailable",
    "settings-updates-badge-idle",
];

/// Which of [`BADGE_KEYS`] says where the update stands.
pub fn badge_index(state: &State) -> usize {
    match state {
        State::UpToDate => 0,
        State::Available(_) => 1,
        State::Checking => 2,
        State::Downloading(_) => 3,
        State::Ready { .. } => 4,
        State::Failed(_) => 5,
        State::Unavailable => 6,
        State::Idle => 7,
    }
}

pub struct UpdatesSection {
    updater: Option<Updater>,
    state: State,
    /// When the last check of its own was sent; the first is at the start.
    checked_ns: Option<u64>,
    /// The check in flight is not the player's: a version it finds is told by a toast.
    toast_on_found: bool,
    /// The version a toast has told of: once a run is enough.
    told: Option<String>,
}

impl UpdatesSection {
    pub fn new(updater: Option<Updater>) -> UpdatesSection {
        let state = if crate::update::available() {
            State::Idle
        } else {
            State::Unavailable
        };
        UpdatesSection {
            updater,
            state,
            checked_ns: None,
            toast_on_found: false,
            told: None,
        }
    }

    /// Sends a check at the start and every few hours after it, unless the player turned
    /// them off. One that falls due while `playing` waits for the end of the map.
    pub fn tick(&mut self, enabled: bool, channel: Channel, now_ns: u64, playing: bool) {
        let due = match self.checked_ns {
            None => true,
            Some(at) => !playing && now_ns.saturating_sub(at) >= CHECK_EVERY_NS,
        };
        // A download under way or done is not asked about again.
        let busy = matches!(
            self.state,
            State::Checking | State::Downloading(_) | State::Ready { .. }
        );
        if !enabled || !due || busy {
            return;
        }
        self.checked_ns = Some(now_ns);
        if crate::update::available() {
            self.toast_on_found = true;
            self.send(Command::Check {
                channel,
                manual: false,
            });
        }
    }

    /// The player asked for a check.
    pub fn check(&mut self, channel: Channel) {
        self.toast_on_found = false;
        self.send(Command::Check {
            channel,
            manual: true,
        });
    }

    /// The player said "Update".
    pub fn download(&mut self) {
        // A check that falls due before the thread answers must not go after it.
        self.checked_ns = self.checked_ns.map(|_| u64::MAX);
        self.send(Command::Download);
    }

    /// The player said "Restart".
    pub fn install(&self) {
        self.send(Command::Install);
    }

    pub(super) fn notification_action_key(&self, variant: u8) -> Option<&'static str> {
        match (variant, &self.state) {
            (TOAST_AVAILABLE, State::Available(a)) if a.installable => {
                Some("settings-updates-install-button")
            }
            (TOAST_AVAILABLE, State::Available(_)) => Some("settings-updates-page-button"),
            (TOAST_READY, State::Ready { .. }) => Some("settings-updates-restart-button"),
            _ => None,
        }
    }

    pub(super) fn notification_progress(&self) -> Option<f32> {
        match self.state {
            State::Downloading(percent) => Some(f32::from(percent) / 100.0),
            _ => None,
        }
    }

    /// What a click on the update toast does: starts the download of an available version,
    /// installs a downloaded one. Returns whether only the release page can be offered.
    pub fn answer_toast(&mut self, variant: u8) -> bool {
        match (variant, &self.state) {
            (TOAST_AVAILABLE, State::Available(a)) if a.installable => self.download(),
            (TOAST_AVAILABLE, State::Available(_)) => return true,
            (TOAST_READY, State::Ready { .. }) => self.install(),
            _ => {}
        }
        false
    }

    fn send(&self, command: Command) {
        if let Some(updater) = &self.updater {
            updater.send(command);
        }
    }

    /// Takes what the thread told since the last tick. Does not allocate when it told
    /// nothing.
    pub fn poll(&mut self) -> Polled {
        let mut polled = Polled::default();
        while let Some(event) = self.updater.as_ref().and_then(Updater::poll) {
            match event {
                Event::State(state) => {
                    polled.changed = true;
                    match &state {
                        State::Available(found) if std::mem::take(&mut self.toast_on_found) => {
                            if self.told.as_ref() != Some(&found.version) {
                                self.told = Some(found.version.clone());
                                polled.toast = Some(TOAST_AVAILABLE);
                            }
                        }
                        State::Ready { .. } => polled.toast = Some(TOAST_READY),
                        State::UpToDate | State::Idle | State::Failed(_) => {
                            self.toast_on_found = false;
                        }
                        _ => {}
                    }
                    self.state = state;
                }
                Event::Installed => polled.installed = true,
            }
        }
        polled
    }

    /// The status line's text in the language of `localizer`.
    pub fn status_text(&self, localizer: &Localizer) -> String {
        let text = |key: &str| localizer.format(key, None).into_owned();
        let with = |key: &str, name: &str, value: &str| {
            let mut args = FluentArgs::new();
            args.set(name, value);
            localizer.format(key, Some(&args)).into_owned()
        };
        match &self.state {
            State::Idle => text("settings-updates-status-button"),
            State::Unavailable => text("settings-updates-status-unavailable"),
            State::Checking => text("settings-updates-status-checking"),
            State::UpToDate => text("settings-updates-status-up-to-date"),
            State::Available(a) => with("settings-updates-status-available", "version", &a.version),
            State::Downloading(percent) => with(
                "settings-updates-status-downloading",
                "percent",
                &percent.to_string(),
            ),
            State::Ready { version } => with("settings-updates-status-ready", "version", version),
            State::Failed(Failure::Network) => text("settings-updates-status-failed-network"),
            State::Failed(Failure::Signature) => text("settings-updates-status-failed-signature"),
            State::Failed(Failure::Install) => text("settings-updates-status-failed-install"),
        }
    }

    /// Shows which of the rows apply to the state.
    pub fn refresh(&self, screen: &mut SettingsScreen) {
        let (installable, page, ready, busy) = match &self.state {
            State::Available(a) => (a.installable, !a.installable, false, false),
            State::Ready { .. } => (false, false, true, false),
            State::Checking | State::Downloading(_) => (false, false, false, true),
            _ => (false, false, false, false),
        };
        let index = |row: Row| Row::ALL.iter().position(|r| *r == row);
        if let Some(i) = index(Row::UpdatesVersion) {
            screen.set_status(i, badge_index(&self.state));
        }
        let mut set = |row: Row, shown: bool| {
            if let Some(i) = index(row) {
                screen.set_hidden(i, !shown);
            }
        };
        set(Row::UpdatesInstall, installable);
        set(Row::UpdatesPage, page);
        set(Row::UpdatesRestart, ready);
        let off = busy || self.updater.is_none() || matches!(self.state, State::Unavailable);
        if let Some(i) = index(Row::UpdatesStatus) {
            screen.set_disabled(i, off);
            screen.set_busy(i, busy);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::Available;

    fn section(state: State) -> UpdatesSection {
        UpdatesSection {
            updater: None,
            state,
            checked_ns: None,
            toast_on_found: false,
            told: None,
        }
    }

    fn found() -> State {
        State::Available(Available {
            version: "0.2.0-alpha".into(),
            page_url: String::new(),
            installable: true,
        })
    }

    #[test]
    fn a_click_on_the_toast_downloads_installs_or_offers_the_page() {
        assert!(!section(found()).answer_toast(TOAST_AVAILABLE));
        let page = State::Available(Available {
            installable: false,
            ..match found() {
                State::Available(a) => a,
                _ => unreachable!(),
            }
        });
        assert!(section(page).answer_toast(TOAST_AVAILABLE));
        assert!(!section(State::Idle).answer_toast(TOAST_AVAILABLE));
    }

    #[test]
    fn status_lines_cover_every_state_in_both_languages() {
        let states = [
            State::Idle,
            State::Unavailable,
            State::Checking,
            State::UpToDate,
            found(),
            State::Downloading(42),
            State::Ready {
                version: "0.2.0-alpha".into(),
            },
            State::Failed(Failure::Network),
            State::Failed(Failure::Signature),
            State::Failed(Failure::Install),
        ];
        let localizer = Localizer::builtin().unwrap();
        for language in ["en", "ru"] {
            localizer.set_language(language).unwrap();
            for state in &states {
                let text = section(state.clone()).status_text(&localizer);
                assert!(
                    !text.is_empty() && !text.contains("settings-updates"),
                    "{text}"
                );
                // The arguments are filled in, without Fluent's isolation marks mixed up.
                assert!(!text.contains("{ $"), "{text}");
            }
        }
        localizer.set_language("en").unwrap();
        assert_eq!(
            section(State::Downloading(42))
                .status_text(&localizer)
                .replace(['\u{2068}', '\u{2069}'], ""),
            "Downloading the update: 42%"
        );
    }

    #[test]
    fn the_version_badge_has_a_text_and_a_tone_for_every_state() {
        assert_eq!(BADGE_TONES.len(), BADGE_KEYS.len());
        let states = [
            State::Idle,
            State::Unavailable,
            State::Checking,
            State::UpToDate,
            found(),
            State::Downloading(1),
            State::Ready {
                version: "1".into(),
            },
            State::Failed(Failure::Network),
        ];
        let mut seen: Vec<usize> = states.iter().map(badge_index).collect();
        seen.sort_unstable();
        // Every badge is used by some state, none twice.
        assert_eq!(seen, (0..BADGE_KEYS.len()).collect::<Vec<_>>());
        let localizer = Localizer::builtin().unwrap();
        for language in ["en", "ru"] {
            localizer.set_language(language).unwrap();
            for key in BADGE_KEYS {
                let text = localizer.format(key, None);
                assert!(
                    !text.is_empty() && !text.contains("settings-updates"),
                    "{text}"
                );
            }
        }
    }

    #[test]
    fn checks_come_every_few_hours_but_not_during_a_map() {
        let mut s = section(State::Idle);
        let mut sent = |now_ns, enabled, playing| {
            let before = s.checked_ns;
            s.tick(enabled, Channel::Prerelease, now_ns, playing);
            s.checked_ns != before
        };
        assert!(!sent(1, false, false));
        assert!(sent(2, true, false));
        assert!(!sent(3, true, false));
        let due = 2 + CHECK_EVERY_NS;
        assert!(!sent(due - 1, true, false));
        assert!(!sent(due, true, true));
        assert!(sent(due + 5, true, false));
        assert!(!sent(due + 6, true, false));
        let mut ready = section(State::Ready {
            version: "1".into(),
        });
        ready.tick(true, Channel::Prerelease, 1, false);
        assert_eq!(ready.checked_ns, None);
    }

    #[test]
    fn a_section_without_a_thread_polls_nothing_and_keeps_its_state() {
        let mut s = section(State::UpToDate);
        assert_eq!(s.poll(), Polled::default());
        assert_eq!(s.state, State::UpToDate);
    }
}
