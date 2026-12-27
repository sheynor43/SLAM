//! The miss browser's preview (ADR-0249): the play around a miss, played again from its
//! saved replay by the offline session and drawn with the skin by the gameplay renderer.
//!
//! Three ends, as the play's scene: the update thread asks the loader for a preview of a
//! miss; the loader prepares a scene of the beatmap with the play's mods and settings and
//! hands the rest to a `slam-miss-preview` thread, which plays the replay up to the miss
//! and keeps the snapshots of the window around it; the draw thread draws the snapshot of
//! the browser's time into a picture the window shows.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;

use slam_osu::replay::ReplayInput;
use slam_osu::{Beatmap, ModSet, RulesProfile, Vec2};
use slam_play::{GameplaySounds, PlaySnapshot, PlayfieldLayout};

use crate::offline::OfflinePlay;
use crate::play::scene::PlayScene;

/// Snapshots a second of the window keeps: the cursor is interpolated between them and the
/// objects follow the clock, so this is smooth at a quarter speed.
pub const FRAMES_PER_SECOND: f64 = 60.0;

/// Milliseconds the session ticks by on its way to the window.
const COARSE_MS: u64 = 4;

/// Milliseconds it ticks by inside the window.
const FINE_MS: u64 = 1;

/// Engine time the run may take beyond the game time it needs at the play's rate, so a
/// beatmap whose clock never reaches the window (a broken one) still ends.
const SLACK_NS: u64 = 10_000_000_000;

/// Engine time the window's clock may stand still before the run ends: the play passed or
/// failed before the window's end.
const STALL_NS: u64 = 50_000_000;

/// One kept tick: its engine time and its snapshot.
pub struct PreviewFrame {
    pub now_ns: u64,
    pub snapshot: PlaySnapshot,
}

/// The snapshots of the window around a miss, in time order.
pub struct PreviewFrames {
    frames: Vec<PreviewFrame>,
    /// Gameplay ms of the miss: the window's middle.
    miss_ms: f64,
}

impl std::fmt::Debug for PreviewFrames {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewFrames")
            .field("frames", &self.frames.len())
            .field("miss_ms", &self.miss_ms)
            .finish()
    }
}

impl PreviewFrames {
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    /// Gameplay ms the frames' times are told from.
    pub fn origin(&self) -> f64 {
        self.miss_ms
    }

    /// The part of the window the play covers, ms from the miss.
    pub fn span(&self) -> [f64; 2] {
        match (self.frames.first(), self.frames.last()) {
            (Some(first), Some(last)) => [
                first.snapshot.time - self.miss_ms,
                last.snapshot.time - self.miss_ms,
            ],
            _ => [0.0, 0.0],
        }
    }

    /// Writes the play at `at` (ms from the miss) into `into` and gives the engine time to
    /// draw it at: the snapshot before it, with the cursor where it was between that
    /// snapshot and the next. Does not allocate: `into` is overwritten in place.
    pub fn write(&self, at: f64, into: &mut PlaySnapshot) -> Option<u64> {
        let time = self.miss_ms + at;
        let after = self.frames.partition_point(|f| f.snapshot.time <= time);
        let index = after.saturating_sub(1);
        let frame = self.frames.get(index)?;
        into.clone_from(&frame.snapshot);
        let Some(next) = self.frames.get(index + 1) else {
            return Some(frame.now_ns);
        };
        let span = next.snapshot.time - frame.snapshot.time;
        if span <= 0.0 {
            return Some(frame.now_ns);
        }
        let t = ((time - frame.snapshot.time) / span).clamp(0.0, 1.0);
        let lerp = |a: f32, b: f32| a + (b - a) * t as f32;
        into.cursor = Vec2::new(
            lerp(frame.snapshot.cursor.x, next.snapshot.cursor.x),
            lerp(frame.snapshot.cursor.y, next.snapshot.cursor.y),
        );
        let gap = next.now_ns.saturating_sub(frame.now_ns) as f64;
        Some(frame.now_ns + (gap * t) as u64)
    }
}

/// Plays `beatmap` with `mods` under `profile` from `frames` (the saved replay's; Autoplay
/// makes its own) up to the window around `miss_ms` and keeps its snapshots. A practiced
/// attempt's replay begins where practice started it, `from`: the play starts there too.
/// Stops early, with nothing kept, once `wanted` names another preview.
#[allow(clippy::too_many_arguments)]
pub fn capture(
    beatmap: &Beatmap,
    mods: &ModSet,
    profile: RulesProfile,
    sounds: GameplaySounds,
    frames: Option<ReplayInput>,
    from: Option<f64>,
    miss_ms: f64,
    id: u64,
    wanted: &AtomicU64,
) -> PreviewFrames {
    let layout = PlayfieldLayout::new(1024.0, 768.0);
    let mut play = OfflinePlay::replay(beatmap, mods, profile, sounds, layout, frames);
    if let Some(from) = from {
        play.start_at(from);
    }
    let window = slam_ui::results::preview::WINDOW_MS;
    record(
        &mut play,
        [miss_ms - window, miss_ms + window],
        miss_ms,
        mods.true_gameplay_rate(),
        &|| wanted.load(Ordering::Relaxed) != id,
    )
}

/// Runs `play`, whose track goes at `rate`, up to `span` (gameplay ms) and keeps its
/// snapshots, their times told from `origin`. Stops early, with nothing kept, once `stale`.
pub(crate) fn record(
    play: &mut OfflinePlay,
    span: [f64; 2],
    origin: f64,
    rate: f64,
    stale: &dyn Fn() -> bool,
) -> PreviewFrames {
    let [from, to] = span;
    let needed_ms = (to - play.snapshot().time).max(0.0) / rate.max(0.05);
    let deadline = play.now_ns() + (needed_ms * 1e6) as u64 + SLACK_NS;
    let nothing = || PreviewFrames {
        frames: Vec::new(),
        miss_ms: origin,
    };
    // Up to just before the window in coarse ticks.
    let mut ticks = 0u32;
    while play.snapshot().time < from - 2.0 * COARSE_MS as f64 && play.now_ns() < deadline {
        ticks = ticks.wrapping_add(1);
        if ticks.is_multiple_of(1024) && stale() {
            return nothing();
        }
        if over(play.snapshot().state) {
            break;
        }
        let next = play.now_ns() + COARSE_MS * 1_000_000;
        play.run_coarse_to(next, COARSE_MS);
    }
    let step = 1000.0 / FRAMES_PER_SECOND;
    let count = ((to - from).max(0.0) / step).ceil() as usize + 2;
    let mut kept = Vec::with_capacity(count);
    let mut next_kept = from;
    let mut last_time = play.snapshot().time;
    let mut moved_ns = play.now_ns();
    while play.snapshot().time <= to + step && play.now_ns() < deadline && kept.len() < count {
        let time = play.snapshot().time;
        if time >= next_kept {
            kept.push(PreviewFrame {
                now_ns: play.now_ns(),
                snapshot: play.snapshot().clone(),
            });
            while next_kept <= time {
                next_kept += step;
            }
        }
        if time != last_time {
            last_time = time;
            moved_ns = play.now_ns();
        } else if play.now_ns() - moved_ns >= STALL_NS || over(play.snapshot().state) {
            break;
        }
        if kept.len().is_multiple_of(32) && stale() {
            return nothing();
        }
        let next = play.now_ns() + FINE_MS * 1_000_000;
        play.run_coarse_to(next, FINE_MS);
    }
    PreviewFrames {
        frames: kept,
        miss_ms: origin,
    }
}

/// Whether gameplay is over: the clock stands still from here on.
fn over(state: slam_play::PlayState) -> bool {
    matches!(
        state,
        slam_play::PlayState::Failed | slam_play::PlayState::Results | slam_play::PlayState::Exited
    )
}

/// What the update thread asks for: the preview `id` of the miss at `miss_ms` of a play of
/// `map` under `profile`, from the replay at `replay` (none for Autoplay, whose mods are
/// `mods`).
#[derive(Clone, Debug)]
pub struct PreviewRequest {
    pub id: u64,
    pub map: PathBuf,
    pub replay: Option<PathBuf>,
    /// Where practice started the attempt, `None` from the start: its replay begins there.
    pub practice_from: Option<f64>,
    /// The play's mods, by acronym: used when there is no replay to read them from.
    pub mods: Vec<String>,
    pub profile: RulesProfile,
    pub miss_ms: f64,
}

/// A preview ready to show: its scene for the draw thread and the window's snapshots.
pub struct PreviewReady {
    pub scene: PlayScene,
    pub frames: PreviewFrames,
}

/// The loader's answer to [`PreviewRequest`] `id`.
pub struct PreviewMessage {
    pub id: u64,
    pub result: Result<Box<PreviewReady>, String>,
}

impl std::fmt::Debug for PreviewMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewMessage")
            .field("id", &self.id)
            .field("ok", &self.result.is_ok())
            .finish()
    }
}

/// The mods of the replay at `path`, and its frames on a beatmap of `format_version`, read
/// later: the frames need the playable beatmap, which needs the mods.
pub fn read_replay(path: &std::path::Path) -> Result<slam_formats::osr::Replay, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let replay = slam_formats::osr::decode(&bytes)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .replay;
    if replay.mode != 0 {
        return Err(format!("unsupported ruleset {}", replay.mode));
    }
    Ok(replay)
}

/// The mods of a play from its replay, or from `acronyms` without one.
pub fn mods_of(
    replay: Option<&slam_formats::osr::Replay>,
    acronyms: &[String],
) -> Result<ModSet, String> {
    match replay {
        Some(replay) => ModSet::from_replay(replay).map_err(|e| format!("mods: {e}")),
        None => ModSet::new(
            acronyms
                .iter()
                .map(|a| slam_osu::mods::Mod::from_acronym(a))
                .collect(),
        )
        .map_err(|e| format!("mods: {e}")),
    }
}

/// Plays the replay of a prepared play on a `slam-miss-preview` thread and sends the
/// result to `to`: the update thread passes the scene on to the draw thread. A preview no
/// longer `wanted` stops early and is sent as a failure nobody waits for.
#[allow(clippy::too_many_arguments)]
pub fn spawn_capture(
    id: u64,
    scene: PlayScene,
    beatmap: Beatmap,
    mods: ModSet,
    profile: RulesProfile,
    sounds: GameplaySounds,
    replay: Option<slam_formats::osr::Replay>,
    practice_from: Option<f64>,
    miss_ms: f64,
    to: Sender<PreviewMessage>,
    wanted: Arc<AtomicU64>,
) {
    let answer = to.clone();
    let spawned = std::thread::Builder::new()
        .name("slam-miss-preview".to_owned())
        .spawn(move || {
            // A bad replay or map must not take the game down: the browser keeps the saved
            // cursor then.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let frames = replay
                    .as_ref()
                    .map(|replay| ReplayInput::from_replay(replay, beatmap.format_version));
                capture(
                    &beatmap,
                    &mods,
                    profile,
                    sounds,
                    frames,
                    practice_from,
                    miss_ms,
                    id,
                    &wanted,
                )
            }));
            let result = match result {
                Ok(frames) if !frames.is_empty() => Ok(Box::new(PreviewReady { scene, frames })),
                Ok(_) => {
                    Err("the play did not reach the miss, or another one is wanted".to_owned())
                }
                Err(_) => Err("the preview's play panicked".to_owned()),
            };
            if let Err(e) = &result {
                tracing::warn!("miss preview {id}: {e}");
            }
            let _ = to.send(PreviewMessage { id, result });
        });
    if let Err(e) = spawned {
        tracing::warn!("miss preview {id}: {e}");
        let _ = answer.send(PreviewMessage {
            id,
            result: Err(e.to_string()),
        });
    }
}

#[cfg(test)]
mod tests;
