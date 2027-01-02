//! Local scores: one JSON file per beatmap in `scores/` of the data folder (ADR-0125).
//!
//! The loader thread appends a record after a passed attempt's replay is saved; the library
//! thread reads the best ones with the selected difficulty's statistics. Nothing here runs
//! on the update or draw thread but reading [`SCORES_WRITTEN`].

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::UNIX_EPOCH;

use crate::replays::ReplayJob;
use crate::shell::results::hit_result;
use serde::{Deserialize, Serialize};
use slam_osu::RulesProfile;
use slam_osu::scoring::ScoreRank;
use slam_ui::results::StatKind;
use slam_ui::song_select::{
    LocalScores, MAX_LOCAL_SCORES, ScoreExtra, ScoreMods, ScorePlayer, ScoreRow,
};

pub(crate) mod analysis;
use analysis::Analysis;

/// The file's format version.
pub const VERSION: u32 = 1;

/// One saved score.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// Unix milliseconds.
    pub date: i64,
    pub total_score: i64,
    /// 0..=1.
    pub accuracy: f64,
    pub max_combo: u32,
    /// Lazer's letters: `XH`, `X`, `SH`, `S`, `A`, `B`, `C`, `D`.
    pub rank: String,
    /// Lazer's acronyms.
    pub mods: Vec<String>,
    /// The speed of each mod that changes it from its own default, by its acronym, such as
    /// `DT` at 1.1; absent in older records and for mods at their defaults.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub rates: BTreeMap<String, f64>,
    /// Hits by kind, named as lazer names them.
    pub statistics: BTreeMap<String, u32>,
    /// The hits of a perfect play, named the same way, with the highest combo as
    /// `max_combo`; empty in records saved before it was kept.
    #[serde(default)]
    pub maximum_statistics: BTreeMap<String, u32>,
    pub player: String,
    /// The `.osr` file's name in `replays/`, if it was saved.
    pub replay: Option<String>,
    /// The rules profile of the play, [`slam_osu::RulesProfile::name`] (ADR-0150); records
    /// saved before it was kept are lazer's.
    #[serde(default = "default_rules")]
    pub rules: String,
    /// Detailed analysis of the attempt; absent in older records (ADR-0247).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analysis: Option<Analysis>,
}

fn default_rules() -> String {
    slam_osu::RulesProfile::Lazer.name().to_owned()
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    scores: Vec<Record>,
}

impl Record {
    /// The record of a finished attempt saved at `date_ms` (Unix milliseconds); `replay` is
    /// its replay file's name and `analysis` its analysis (ADR-0247).
    pub fn of(
        job: &ReplayJob,
        date_ms: i64,
        replay: Option<String>,
        analysis: Option<Analysis>,
    ) -> Record {
        let attempt = &job.attempt;
        let statistics = attempt.statistics();
        let maximum = attempt.maximum_statistics();
        Record {
            date: date_ms,
            total_score: attempt.score(),
            accuracy: attempt.accuracy(),
            max_combo: statistics.max_combo,
            rank: attempt.rank().to_score_key().as_str().to_owned(),
            mods: attempt
                .mods()
                .to_api()
                .into_iter()
                .map(|m| m.acronym)
                .collect(),
            rates: rates_of(attempt.mods().mods()),
            statistics: counts_of(statistics),
            maximum_statistics: {
                let mut counts = counts_of(maximum);
                counts.insert(COMBO_KEY.to_owned(), maximum.max_combo);
                counts
            },
            player: crate::replays::PLAYER_NAME.to_owned(),
            replay,
            rules: attempt.profile().name().to_owned(),
            analysis,
        }
    }
}

/// The speeds of `mods` that are not their mod's default, by acronym.
fn rates_of(mods: &[slam_osu::mods::Mod]) -> BTreeMap<String, f64> {
    use slam_osu::mods::GameplayMod;
    mods.iter()
        .filter(|m| !m.uses_default_configuration())
        .filter_map(|m| Some((m.acronym().to_owned(), m.rate()?.rate)))
        .collect()
}

impl Record {
    /// Its mods with the speed of each that has its own, for the song select's list.
    pub fn score_mods(&self) -> ScoreMods {
        ScoreMods::from_rated(
            self.mods
                .iter()
                .map(|m| (m.as_str(), self.rates.get(m).copied())),
        )
    }

    /// Its mods as a line, the speed after each that has its own: `HD DT 1.1x`.
    pub fn mods_text(&self) -> String {
        let mut text = String::new();
        for m in &self.mods {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(m);
            if let Some(rate) = self.rates.get(m) {
                text.push(' ');
                slam_ui::mod_sign::push_rate(&mut text, *rate);
            }
        }
        text
    }
}

/// The non-zero counts of `statistics`, named as lazer names them.
fn counts_of(statistics: &slam_osu::judgement::Statistics) -> BTreeMap<String, u32> {
    slam_osu::judgement::HitResult::ALL
        .iter()
        .map(|&r| (r, statistics.count(r)))
        .filter(|&(_, n)| n != 0)
        .map(|(r, n)| (r.to_score_key().as_str().to_owned(), n))
        .collect()
}

/// Where the highest possible combo sits in a record's `maximum_statistics`.
const COMBO_KEY: &str = "max_combo";

/// Whether `hash` is a lowercase MD5 hex string: it names a file, so nothing else goes
/// into a path.
pub fn valid_hash(hash: &str) -> bool {
    hash.len() == 32 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn file_of(dir: &Path, hash: &str) -> Option<PathBuf> {
    valid_hash(hash).then(|| dir.join(format!("{hash}.json")))
}

/// The records in `path`: `Ok(None)` if there is no file, `Err` if it is unreadable or of
/// another version.
fn read(path: &Path) -> Result<Option<Vec<Record>>, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let file: File = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if file.version != VERSION {
        return Err(format!("version {}", file.version));
    }
    Ok(Some(file.scores))
}

/// Adds `record` to the beatmap's file in `dir`, creating it. The file is written to a
/// temporary name and renamed over; one that does not read is renamed to `<md5>.json.bad`
/// first.
pub fn append(dir: &Path, hash: &str, record: Record) -> std::io::Result<()> {
    let invalid = || std::io::Error::new(std::io::ErrorKind::InvalidInput, "not an md5 hash");
    let path = file_of(dir, hash).ok_or_else(invalid)?;
    std::fs::create_dir_all(dir)?;
    let mut scores = match read(&path) {
        Ok(found) => found.unwrap_or_default(),
        Err(reason) => {
            tracing::warn!("scores {}: {reason}; kept as .bad", path.display());
            let bad = path.with_extension("json.bad");
            std::fs::rename(&path, bad)?;
            Vec::new()
        }
    };
    scores.push(record);
    let bytes = serde_json::to_vec(&File {
        version: VERSION,
        scores,
    })
    .map_err(std::io::Error::other)?;
    let temporary = path.with_extension("json.tmp");
    let mut file = std::fs::File::create(&temporary)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&temporary, &path)
}

/// The best `count` records of the beatmap played under `profile` by total score, best first.
/// Records of another profile, or of a name no profile has, are left out. A missing or
/// unreadable file gives none.
pub fn load_top(dir: &Path, hash: &str, count: usize, profile: RulesProfile) -> Vec<Record> {
    let Some(path) = file_of(dir, hash) else {
        return Vec::new();
    };
    let mut scores = match read(&path) {
        Ok(found) => found.unwrap_or_default(),
        Err(reason) => {
            tracing::warn!("scores {}: {reason}", path.display());
            Vec::new()
        }
    };
    scores.retain(|r| r.rules == profile.name());
    scores.sort_by_key(|r| std::cmp::Reverse(r.total_score));
    scores.truncate(count);
    scores
}

/// The replay file's name of the score of `date` and `total` among the records of the
/// beatmap file `map`; `None` when the record or its replay is not there.
pub fn replay_of(
    dir: &Path,
    map: &Path,
    profile: RulesProfile,
    date: i64,
    total: i64,
) -> Option<String> {
    let bytes = std::fs::read(map).ok()?;
    load_top(dir, &crate::replays::md5_hex(&bytes), usize::MAX, profile)
        .into_iter()
        .find(|r| r.date == date && r.total_score == total)?
        .replay
}

/// How many of `kind` the counts name `statistics` hold.
fn count_in(statistics: &BTreeMap<String, u32>, result: slam_osu::judgement::HitResult) -> u32 {
    statistics
        .get(result.to_score_key().as_str())
        .copied()
        .unwrap_or(0)
}

/// The song select's rows for `records`, best first.
pub fn rows_of(records: &[Record]) -> LocalScores {
    let mut scores = LocalScores::default();
    for ((slot, extra), r) in scores
        .rows
        .iter_mut()
        .zip(&mut scores.extra)
        .zip(records.iter().take(MAX_LOCAL_SCORES))
    {
        *extra = extra_of(r);
        let mut rank = [0; 2];
        for (to, from) in rank.iter_mut().zip(r.rank.bytes()) {
            *to = from;
        }
        *slot = Some(ScoreRow {
            total_score: r.total_score.max(0) as u64,
            accuracy: r.accuracy,
            max_combo: r.max_combo,
            rank,
            mods: r.score_mods(),
            multiplier: crate::multipliers::acronyms_multiplier(r.mods.iter().map(String::as_str)),
            date_ms: r.date,
            hits: StatKind::ALL.map(|k| count_in(&r.statistics, hit_result(k))),
            maximums: StatKind::ALL.map(|k| count_in(&r.maximum_statistics, hit_result(k))),
            maximum_combo: r.maximum_statistics.get(COMBO_KEY).copied().unwrap_or(0),
            player: if r.player == crate::replays::PLAYER_NAME {
                ScorePlayer::local_guest(&r.player)
            } else {
                ScorePlayer::new(&r.player)
            },
        });
    }
    scores
}

/// What the song select's card of `r` shows beyond its row: only what the record has.
fn extra_of(r: &Record) -> ScoreExtra {
    let analysis = r.analysis.as_ref();
    let seconds = r.date.div_euclid(1000);
    ScoreExtra {
        local: Some((
            crate::local_time::day_at(seconds),
            crate::local_time::minute_at(seconds),
        )),
        pp: analysis.and_then(|a| a.pp.as_ref()).map(|p| p.total as f32),
        unstable_rate: analysis.and_then(|a| a.unstable_rate).map(|v| v as f32),
        rate: analysis.map(|a| a.rate as f32),
        replay: r.replay.is_some(),
    }
}

/// Whether a play with `mods` keeps its replay and score: not Autoplay's or Cinema's
/// (ADR-0153).
pub fn is_kept_play(mods: &slam_osu::ModSet) -> bool {
    !mods.is_autoplay()
}

/// Whether the attempt is saved as a score: lazer does not keep failed ones.
pub fn is_kept(rank: ScoreRank) -> bool {
    rank != ScoreRank::F
}

/// When `job`'s attempt was taken, in Unix milliseconds: its record's date.
pub fn date_of(job: &ReplayJob) -> i64 {
    job.ended
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Saves the score of `job`'s attempt into `dir` if it passed; `replay` is its replay
/// file's name, `analysis` its analysis. Logs the outcome; whether it saved.
pub fn save_passed(
    job: &ReplayJob,
    replay: Option<String>,
    dir: &Path,
    analysis: Option<Analysis>,
) -> bool {
    if !is_kept(job.attempt.rank()) {
        return false;
    }
    let record = Record::of(job, date_of(job), replay, analysis);
    if let Err(e) = append(dir, &job.beatmap.hash, record) {
        tracing::warn!("score not saved: {e}");
        return false;
    }
    SCORES_WRITTEN.fetch_add(1, Ordering::Release);
    true
}

/// Scores saved since start: the song select reads the selected difficulty's scores again
/// when it changes (ADR-0167), without waiting for another selection.
pub static SCORES_WRITTEN: AtomicU32 = AtomicU32::new(0);

#[cfg(test)]
mod tests;
