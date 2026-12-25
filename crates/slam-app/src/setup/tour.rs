//! The installer going through its own screens and saving each as the window has it, to look
//! at (as `crate::tour` does the game's). Asked for by the environment, in a throwaway home:
//! what it does to the disk is real.
//!
//! `SLAM_SETUP_TOUR=DIR` installs, or installs again what is there; with
//! `SLAM_SETUP_SCRIPT=remove` it removes the game and keeps the data.

use std::path::PathBuf;

use slam_ui::welcome::WelcomeEvent;

use super::steps::{CHOICES, Screen};

/// How long a screen has to come in, and the picture to be taken after that.
const LOOK_NS: u64 = 900_000_000;
const STEP_NS: u64 = 1_200_000_000;

pub(super) struct Tour {
    remove: bool,
    chosen: bool,
    since: Option<(Screen, u64)>,
    /// The picture of this screen has been asked for.
    taken: bool,
    /// How many pictures have been asked for.
    pub(super) shots: u32,
}

impl Tour {
    pub(super) fn from_env() -> Option<(Tour, PathBuf)> {
        let folder = PathBuf::from(std::env::var_os("SLAM_SETUP_TOUR")?);
        let remove = std::env::var("SLAM_SETUP_SCRIPT").is_ok_and(|script| script == "remove");
        let tour = Tour {
            remove,
            chosen: false,
            since: None,
            taken: false,
            shots: 0,
        };
        Some((tour, folder))
    }

    /// What to do on `screen` now.
    pub(super) fn next(&mut self, screen: &Screen, now_ns: u64) -> Option<WelcomeEvent> {
        let since = match &self.since {
            Some((on, since)) if on == screen => *since,
            _ => {
                self.since = Some((screen.clone(), now_ns));
                self.taken = false;
                now_ns
            }
        };
        if *screen == Screen::Work {
            return None;
        }
        let been = now_ns.saturating_sub(since);
        if self.remove && !self.chosen && *screen == Screen::Found {
            self.chosen = true;
            return Some(WelcomeEvent::Control(CHOICES + 3));
        }
        if been >= LOOK_NS && !self.taken {
            self.taken = true;
            self.shots += 1;
        }
        if been < STEP_NS {
            return None;
        }
        // The end is only looked at: nothing is started.
        Some(match screen {
            Screen::Done(_) | Screen::Failed(_) => WelcomeEvent::Close,
            _ => WelcomeEvent::Next,
        })
    }
}
