//! Saves passed plays as `.osr` replays into `replays/` of the data folder (ARCHITECTURE
//! §17), as lazer imports every passed play with its replay, and failed ones the fail menu
//! saves (ADR-0084). Runs on the loader thread.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use md5::{Digest, Md5};
use slam_formats::osr;
use slam_osu::replay::{PlayScore, ReplayInfo, replay_of_play};
use slam_play::FinishedAttempt;

/// The player's name in replays: there are no accounts yet (lazer's guest user).
pub const PLAYER_NAME: &str = "Guest";

/// What a replay names its beatmap by, taken when the play is prepared.
#[derive(Debug, Clone)]
pub struct ReplayBeatmap {
    /// MD5 of the beatmap file, lowercase hex.
    pub hash: String,
    /// The actual playable map, with mods and stacking already applied.
    pub map: slam_osu::Beatmap,
    /// Its original file, for performance calculation even if the file changes later.
    pub bytes: Vec<u8>,
    /// The beatmap file's name without its extension, for the replay's.
    pub name: String,
}

/// An attempt that passed or whose fail was saved, with what its replay needs besides; made
/// as it is taken.
pub struct ReplayJob {
    pub attempt: Box<FinishedAttempt>,
    /// Shared by the play's attempts.
    pub beatmap: Arc<ReplayBeatmap>,
    /// When the attempt was taken.
    pub ended: SystemTime,
    /// The play it was taken in: its results screen's data id (ADR-0248).
    pub play_id: u64,
}

/// The `.osr` file of `job`'s attempt: its name and contents. `None` if its recording is
/// incomplete.
pub fn build(job: &ReplayJob) -> Option<(String, Vec<u8>)> {
    let attempt = &job.attempt;
    let frames = attempt.frames()?;
    let unix_millis = job
        .ended
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    let replay = replay_of_play(
        frames,
        &PlayScore {
            mods: attempt.mods(),
            statistics: attempt.statistics(),
            maximum_statistics: attempt.maximum_statistics(),
            total_score: attempt.score(),
            total_score_without_mods: attempt.score_without_mods(),
            rank: attempt.rank(),
            life_bar: Some(attempt.life_bar()),
        },
        &ReplayInfo {
            beatmap_hash: job.beatmap.hash.clone(),
            beatmap_format_version: job.beatmap.map.format_version,
            player_name: PLAYER_NAME.to_owned(),
            date_ticks: osr::ticks_from_unix_millis(unix_millis),
            client_version: concat!("slam-", env!("CARGO_PKG_VERSION")).to_owned(),
        },
    );
    let name = if job.beatmap.name.is_empty() {
        "replay"
    } else {
        &job.beatmap.name
    };
    Some((format!("{name} ({unix_millis}).osr"), osr::encode(&replay)))
}

/// Saves `job`'s replay into `dir`, logging the outcome; the file's name if it was written.
pub fn save(job: &ReplayJob, dir: &Path) -> Option<String> {
    let Some((name, bytes)) = build(job) else {
        tracing::warn!("replay not saved: the recording overflowed");
        return None;
    };
    let path = dir.join(&name);
    // Atomically, so that a reader of the folder never sees a half-written `.osr`.
    match std::fs::create_dir_all(dir).and_then(|()| crate::atomic_file::write(&path, &bytes)) {
        Ok(()) => {
            tracing::info!("replay saved: {}", path.display());
            Some(name)
        }
        Err(e) => {
            tracing::warn!("replay not saved: {}: {e}", path.display());
            None
        }
    }
}

/// How many practiced attempts' replays [`save_practice`] keeps.
const PRACTICE_KEPT: usize = 8;

/// Where this run keeps its practiced attempts' replays: a folder of its own in the
/// system's temporary folder.
fn practice_dir() -> PathBuf {
    std::env::temp_dir().join(format!("slam-practice-replays-{}", std::process::id()))
}

/// Writes the replay of `job`'s practiced attempt where only the miss browser's preview
/// reads it (practice keeps nothing of its own, ADR-0265), keeping the newest
/// [`PRACTICE_KEPT`] of this run; the file's path if it was written.
pub fn save_practice(job: &ReplayJob) -> Option<PathBuf> {
    save_practice_in(job, &practice_dir())
}

fn save_practice_in(job: &ReplayJob, dir: &Path) -> Option<PathBuf> {
    let (_, bytes) = build(job)?;
    let path = dir.join(format!("{}.osr", job.play_id));
    if let Err(e) =
        std::fs::create_dir_all(dir).and_then(|()| crate::atomic_file::write(&path, &bytes))
    {
        tracing::warn!("practice replay not written: {}: {e}", path.display());
        return None;
    }
    // The older ones of this run go: their results screens are long gone.
    prune_practice(dir, PRACTICE_KEPT);
    Some(path)
}

/// Deletes all but the newest `keep` practice replays in `dir`, by their play's number.
fn prune_practice(dir: &Path, keep: usize) {
    let mut ids: Vec<u64> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            name.to_str()?.strip_suffix(".osr")?.parse().ok()
        })
        .collect();
    ids.sort_unstable();
    let old = ids.len().saturating_sub(keep);
    for id in &ids[..old] {
        let _ = std::fs::remove_file(dir.join(format!("{id}.osr")));
    }
}

/// Lowercase hex MD5, as lazer stores beatmap hashes.
pub(crate) fn md5_hex(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(32);
    for byte in Md5::digest(bytes) {
        // Writing to a String does not fail.
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_newest_practice_replays_stay() {
        let dir = std::env::temp_dir().join(format!("slam-practice-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for id in [3, 10, 9, 1] {
            std::fs::write(dir.join(format!("{id}.osr")), b"x").unwrap();
        }
        std::fs::write(dir.join("other.txt"), b"x").unwrap();
        prune_practice(&dir, 2);
        let mut left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["10.osr", "9.osr", "other.txt"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn md5_is_lowercase_hex() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(
            md5_hex(b"The quick brown fox jumps over the lazy dog"),
            "9e107d9d372bb6826bd81d3542a419d6"
        );
    }
}
