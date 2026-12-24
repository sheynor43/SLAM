//! Discord rich presence (ADR-0170): what the player does, shown on their Discord profile.
//!
//! The update tick calls [`Discord::follow`] every tick; it compares a small key and builds
//! strings and sends a [`Presence`] to the `slam-discord` thread only when the key changes.
//! The thread does all the I/O.

mod ipc;
mod worker;

use std::sync::mpsc::Sender;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use slam_ui::i18n::{FluentArgs, Localizer};

use worker::Msg;

/// The application ID of "SLAM" on discord.com/developers; it is not a secret. A fork puts
/// its own here, or `"0"` for no status: then no connection is ever made.
pub const DISCORD_APP_ID: &str = "1585613954091192454";

/// Whether there is an application to show a status by. Its setting cannot be changed
/// without one.
pub fn registered() -> bool {
    DISCORD_APP_ID != "0"
}

/// What the player is doing, as far as the status tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    Menu,
    SongSelect,
    Playing(Run),
    /// The play is paused or failed.
    Paused(Run),
    Results,
    /// The welcome window.
    Welcome,
    Settings,
    /// The settings at their skin.
    SkinChoice,
    SkinBuilder,
    /// The HUD layouts and their editor.
    Hud,
}

/// A play as it goes: another restart is another try.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    /// The play's id.
    pub id: u64,
    pub restarts: u32,
    pub how: How,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum How {
    #[default]
    Play,
    /// Autoplay.
    Watch,
    Practice,
}

/// The beatmap of a play, as the status names it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Play {
    /// "artist - title [difficulty]".
    pub title: String,
    /// The mods' acronyms, separated by commas; empty without mods.
    pub mods: String,
}

/// One status, as Discord shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Presence {
    /// The first line.
    pub details: String,
    /// The second line.
    pub state: Option<String>,
    /// Since when the beatmap is played, in seconds since the Unix epoch.
    pub start: Option<u64>,
}

/// The activity object of `SET_ACTIVITY`.
pub fn activity_json(presence: &Presence) -> Value {
    let mut activity = json!({ "details": presence.details });
    if let Some(state) = &presence.state {
        activity["state"] = json!(state);
    }
    if let Some(start) = presence.start {
        activity["timestamps"] = json!({ "start": start });
    }
    activity
}

/// The first frame's payload.
pub fn handshake_payload(app_id: &str) -> Value {
    json!({ "v": 1, "client_id": app_id })
}

/// The payload of a `SET_ACTIVITY` command; `None` clears the status.
pub fn set_activity_payload(pid: u32, presence: Option<&Presence>, nonce: u64) -> Value {
    json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": pid, "activity": presence.map(activity_json) },
        "nonce": nonce.to_string(),
    })
}

/// The status for `scene`; `play` names the beatmap of a play, `start` is since when it is
/// played, and `tries` how many times it was begun.
pub fn presence(
    scene: Scene,
    play: &Play,
    start: Option<u64>,
    tries: u32,
    localizer: &Localizer,
) -> Presence {
    let text = |key: &str| localizer.format(key, None).into_owned();
    let with = |key: &str, name: &'static str, value: String| {
        let mut args = FluentArgs::new();
        args.set(name, value);
        localizer.format(key, Some(&args)).into_owned()
    };
    let doing = |name: &str, how: How| match how {
        How::Watch => text("discord-watching"),
        How::Practice => text("discord-practising"),
        How::Play => {
            let mut doing = if play.mods.is_empty() {
                text(&format!("discord-{name}"))
            } else {
                with(&format!("discord-{name}-mods"), "mods", play.mods.clone())
            };
            if tries > 1 {
                doing.push_str(" \u{b7} ");
                doing.push_str(&with("discord-try", "count", tries.to_string()));
            }
            doing
        }
    };
    match scene {
        Scene::Menu => line(text("discord-menu")),
        Scene::SongSelect => line(text("discord-song-select")),
        Scene::Results => line(text("discord-results")),
        Scene::Welcome => line(text("discord-welcome")),
        Scene::Settings => line(text("discord-settings")),
        Scene::SkinChoice => line(text("discord-skin")),
        Scene::SkinBuilder => line(text("discord-skin-builder")),
        Scene::Hud => line(text("discord-hud")),
        Scene::Playing(run) => Presence {
            details: play.title.clone(),
            state: Some(doing("playing", run.how)),
            start,
        },
        Scene::Paused(run) => Presence {
            details: play.title.clone(),
            state: Some(doing(
                "paused",
                if run.how == How::Watch {
                    How::Watch
                } else {
                    How::Play
                },
            )),
            start: None,
        },
    }
}

fn line(details: String) -> Presence {
    Presence {
        details,
        state: None,
        start: None,
    }
}

/// The update side: remembers what was last sent and sends a status when it changes.
pub struct Discord {
    /// The thread's inbox; `None` without an application ID or when the thread would not
    /// start.
    tx: Option<Sender<Msg>>,
    /// What the shown status stands for; `None` is "cleared".
    sent: Option<Scene>,
    /// The beatmap played last.
    on: Option<OnBeatmap>,
}

/// How long a beatmap is played, over its restarts and its plays one after another.
struct OnBeatmap {
    title: String,
    start: u64,
    tries: u32,
    /// The try counted last: the play and its restarts.
    counted: Option<(u64, u32)>,
    /// When it was last shown.
    seen: u64,
}

/// A beatmap come back to later than this begins anew, seconds.
const COME_BACK: u64 = 600;

impl Discord {
    /// Starts the thread, unless the application ID is not filled in yet.
    pub fn spawn() -> Discord {
        let tx = if !registered() {
            None
        } else {
            worker::spawn(DISCORD_APP_ID)
                .inspect_err(|e| tracing::warn!("discord: cannot start the thread: {e}"))
                .ok()
        };
        Discord::with_sender(tx)
    }

    /// A status that never sends anything.
    pub fn disabled() -> Discord {
        Discord::with_sender(None)
    }

    fn with_sender(tx: Option<Sender<Msg>>) -> Discord {
        Discord {
            tx,
            sent: None,
            on: None,
        }
    }

    /// Shows `scene` while `enabled`, else clears the status. Called every tick: does
    /// nothing, allocation included, until `scene` or `enabled` changes. `play` names the
    /// beatmap and is called only when a change needs it.
    pub fn follow(
        &mut self,
        enabled: bool,
        scene: Scene,
        play: impl FnOnce() -> Play,
        localizer: &Localizer,
    ) {
        if self.tx.is_none() {
            return;
        }
        let wanted = enabled.then_some(scene);
        if wanted == self.sent {
            return;
        }
        self.sent = wanted;
        let message = match wanted {
            None => Msg::Set(None),
            Some(scene) => {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                let (play, start, tries) = match scene {
                    Scene::Playing(run) | Scene::Paused(run) => {
                        let play = play();
                        let (start, tries) = self.on_beatmap(&play.title, run, now);
                        (play, Some(start), tries)
                    }
                    _ => (Play::default(), None, 0),
                };
                Msg::Set(Some(presence(scene, &play, start, tries, localizer)))
            }
        };
        // The thread ending means the status is gone; nothing to do about it.
        if let Some(tx) = &self.tx {
            let _ = tx.send(message);
        }
    }

    /// Counts `run` of the beatmap `title` at `now`: since when it is played, and which try
    /// it is. Neither practice nor watching is a try.
    fn on_beatmap(&mut self, title: &str, run: Run, now: u64) -> (u64, u32) {
        let same = self
            .on
            .take()
            .filter(|on| on.title == title && now.saturating_sub(on.seen) <= COME_BACK);
        let mut on = same.unwrap_or_else(|| OnBeatmap {
            title: title.to_owned(),
            start: now,
            tries: 0,
            counted: None,
            seen: now,
        });
        on.seen = now;
        let this = Some((run.id, run.restarts));
        if run.how == How::Play && on.counted != this {
            on.tries += 1;
            on.counted = this;
        }
        let shown = (on.start, on.tries);
        self.on = Some(on);
        shown
    }
}

impl Drop for Discord {
    fn drop(&mut self) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Msg::Stop);
        }
    }
}

#[cfg(test)]
mod tests;
