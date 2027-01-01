//! Replay corpus harness: runs the replays of the corpus through the headless simulator and
//! compares the outcome with the result stored in the replay.
//!
//! Test-only by design: it reads files and hashes, which `slam-osu` itself must never do.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use sha2::{Digest, Sha256};
use slam_formats::osr::{self, Replay, ScoreRank};
use slam_formats::osu;
use slam_osu::judgement::{HitResult, Judgement, JudgementLog, Statistics};
use slam_osu::mods::{FIRST_LAZER_VERSION, MultiplierVersion};
use slam_osu::replay::{ReplayInput, Rules, Simulator, UPDATE_INTERVAL};
use slam_osu::rules::OsuRules;
use slam_osu::score_v1::ScoreV1;
use slam_osu::scoring::{ScoreProcessor, ScoringOptions};
use slam_osu::{Beatmap, GameplayMod, HealthProcessor, ModSet, RulesProfile};

/// Steps allowed on top of the replay's frames and twice the update steps of the map's length.
///
/// The slack also covers the steps before time zero: gameplay starts at a negative time
/// (first object minus its preempt, at least 2000 ms) and those steps are not part of the
/// map's length.
const STEP_CAP_SLACK: u64 = 100_000;

/// Entries within tolerance that never fail the run by their number alone (see
/// [`Report::too_many_within_tolerance`]), so that a small sample is not judged by its share.
pub const WITHIN_TOLERANCE_SLACK: usize = 2;

/// Lazer versions up to this one are stable replays converted by lazer
/// (`LegacyScoreDecoder`): their statistics are not lazer's own, so they cannot be a lazer
/// reference.
const LAST_CONVERTED_LAZER_VERSION: i32 = FIRST_LAZER_VERSION + 1;

/// Lazer's total score version that introduced the combo exponent in osu!standard
/// (`LegacyScoreEncoder`): lazer scores set before it used another formula and were not
/// recomputed, so their scores are not compared.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Scoring/Legacy/LegacyScoreEncoder.cs (version 30000005)
pub const FIRST_COMBO_EXPONENT_VERSION: i32 = 30_000_005;

/// The corpus directory: `$SLAM_CORPUS`, else `slam-corpus` next to the SLAM repository.
/// `None` if it does not exist.
pub fn corpus_root() -> Option<PathBuf> {
    let root = match std::env::var_os("SLAM_CORPUS") {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../slam-corpus"),
    };
    root.is_dir().then_some(root)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Lazer,
    Stable,
}

impl Source {
    fn dir(self) -> &'static str {
        match self {
            Source::Lazer => "lazer",
            Source::Stable => "stable",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    #[serde(default)]
    replay: Vec<RawEntry>,
}

/// One `[[replay]]` of a manifest, `source` still unchecked.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawEntry {
    pub file: String,
    pub map_sha256: String,
    pub source: String,
    pub client_version: Option<String>,
    pub notes: Option<String>,
    #[serde(default)]
    pub ci: bool,
    /// The ScoreV1 score of a stable entry is compared strictly too. Off by default: spinner
    /// counts are a half spin off in some replays and some plays still differ in the combo the
    /// score multiplies (ADR-0150).
    #[serde(default)]
    pub score: bool,
    /// A lazer mismatch investigated and found to be an artefact of the recording (ADR-0029).
    /// Such an entry does not fail the run while its counts differ exactly as recorded here.
    pub known_divergence: Option<KnownDivergence>,
}

/// `known_divergence = { reason = "...", counts = { Meh = [3, 6], ... } }`: why the replay
/// mismatches and its differing counts, by result name, as `[expected, got]`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnownDivergence {
    pub reason: String,
    pub counts: BTreeMap<String, [i64; 2]>,
}

/// Parses the text of a `manifest.toml`.
pub fn parse_manifest(text: &str) -> Result<Vec<RawEntry>, String> {
    toml::from_str::<Manifest>(text)
        .map(|m| m.replay)
        .map_err(|e| e.to_string())
}

/// One differing value: `name` is a result name, `max combo`, or a score field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diff {
    pub name: String,
    pub expected: i64,
    pub got: i64,
}

/// The earliest provable divergence: the first judgement whose running count exceeds the
/// expected total. The real first divergence is at or before it, since a count that is too low
/// shows only at the end.
#[derive(Debug, Clone, PartialEq)]
pub enum Divergence {
    Object {
        index: u32,
        nested: Option<u32>,
        time: f64,
        result: HitResult,
    },
    /// All counts match, our running max combo first exceeded the expected one here.
    ComboOnly {
        index: u32,
        nested: Option<u32>,
        time: f64,
    },
    /// All counts match and our max combo is lower than expected.
    ComboOnlyUndershoot,
    /// Counts too low, nothing exceeded.
    Undershoot,
    /// Counts and max combo match; only the score, its rank or both differ.
    ScoreOnly,
    /// Counts, max combo and score match; only the health differs (stable: its graph or a
    /// fail).
    HealthOnly,
}

impl fmt::Display for Divergence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Divergence::Object {
                index,
                nested,
                time,
                result,
            } => {
                write!(f, "object {index}")?;
                if let Some(n) = nested {
                    write!(f, " (nested {n})")?;
                }
                write!(f, " at {time:.1} ms got {result:?}")
            }
            Divergence::ComboOnly {
                index,
                nested,
                time,
            } => {
                write!(f, "combo only: object {index}")?;
                if let Some(n) = nested {
                    write!(f, " (nested {n})")?;
                }
                write!(f, " at {time:.1} ms exceeds the expected max combo")
            }
            Divergence::ComboOnlyUndershoot => f.write_str("combo only, undershoot"),
            Divergence::Undershoot => {
                f.write_str("undershoot, no object exceeds its expected count")
            }
            Divergence::ScoreOnly => f.write_str("score only: counts and max combo match"),
            Divergence::HealthOnly => f.write_str("health only: counts, max combo and score match"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Match,
    Mismatch {
        diffs: Vec<Diff>,
        first_divergence: Divergence,
    },
    /// Lazer replay whose strict counts match and whose tolerated counts are within the
    /// tolerance (ADR-0029). Never fails the run.
    LazerWithinTolerance {
        diffs: Vec<Diff>,
        first_divergence: Divergence,
    },
    /// Lazer mismatch marked `known_divergence` in the manifest. Never fails the run.
    KnownDivergence {
        reason: String,
        diffs: Vec<Diff>,
        first_divergence: Divergence,
    },
    /// Stable replay whose counts or max combo differ from its header. Never fails the run
    /// until SLAM has the stable rules (ADR-0150); a `ci = true` stable entry is strict and
    /// mismatches as [`Outcome::Mismatch`] instead.
    StableMismatch {
        diffs: Vec<Diff>,
        first_divergence: Divergence,
    },
    /// Not comparable; the reason is shown. Never fails the run.
    Skipped(String),
    Error(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct EntryReport {
    /// `source/file`.
    pub name: String,
    pub outcome: Outcome,
}

#[derive(Debug, Default)]
pub struct Report {
    pub entries: Vec<EntryReport>,
}

impl Report {
    fn count(&self, f: impl Fn(&Outcome) -> bool) -> usize {
        self.entries.iter().filter(|e| f(&e.outcome)).count()
    }

    pub fn matched(&self) -> usize {
        self.count(|o| matches!(o, Outcome::Match))
    }

    pub fn mismatched(&self) -> usize {
        self.count(|o| matches!(o, Outcome::Mismatch { .. }))
    }

    pub fn within_tolerance(&self) -> usize {
        self.count(|o| matches!(o, Outcome::LazerWithinTolerance { .. }))
    }

    pub fn known(&self) -> usize {
        self.count(|o| matches!(o, Outcome::KnownDivergence { .. }))
    }

    pub fn errors(&self) -> usize {
        self.count(|o| matches!(o, Outcome::Error(_)))
    }

    pub fn skipped(&self) -> usize {
        self.count(|o| matches!(o, Outcome::Skipped(_)))
    }

    pub fn stable_mismatched(&self) -> usize {
        self.count(|o| matches!(o, Outcome::StableMismatch { .. }))
    }

    /// Stable entries in the report, whatever their outcome.
    pub fn stable_entries(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| e.name.starts_with("stable/"))
            .count()
    }

    /// Lazer entries compared: matched, within tolerance, known or mismatched.
    pub fn lazer_compared(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| e.name.starts_with("lazer/"))
            .filter(|e| {
                matches!(
                    e.outcome,
                    Outcome::Match
                        | Outcome::LazerWithinTolerance { .. }
                        | Outcome::KnownDivergence { .. }
                        | Outcome::Mismatch { .. }
                )
            })
            .count()
    }

    /// Whether so many lazer entries are within tolerance rather than matched that a systematic
    /// error is more likely than the recording (ADR-0029): more than a quarter of those
    /// compared, and more than [`WITHIN_TOLERANCE_SLACK`].
    pub fn too_many_within_tolerance(&self) -> bool {
        let within = self.within_tolerance();
        within > WITHIN_TOLERANCE_SLACK && within * 4 > self.lazer_compared()
    }

    /// Any mismatch (lazer, or a strict stable entry), any error, or too many entries within
    /// tolerance; [`Outcome::StableMismatch`] never fails the run.
    pub fn failed(&self) -> bool {
        self.mismatched() > 0 || self.errors() > 0 || self.too_many_within_tolerance()
    }
}

fn write_diffs(f: &mut fmt::Formatter<'_>, diffs: &[Diff]) -> fmt::Result {
    writeln!(f, "  {:<20} {:>9} {:>9}", "result", "expected", "got")?;
    for d in diffs {
        writeln!(f, "  {:<20} {:>9} {:>9}", d.name, d.expected, d.got)?;
    }
    Ok(())
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "corpus: total {}, matched {}, within tolerance {}, known divergences {}, mismatched {}, errors {}, stable mismatched {}, skipped {}",
            self.entries.len(),
            self.matched(),
            self.within_tolerance(),
            self.known(),
            self.mismatched(),
            self.errors(),
            self.stable_mismatched(),
            self.skipped(),
        )?;
        if self.stable_entries() > 0 {
            writeln!(
                f,
                "stable: 300/100/50/miss and max combo compared exactly (strict for ci entries); the ScoreV1 score too (strict for entries with score = true); health: no fail, life bar within 0.015 (never strict yet)"
            )?;
        }
        if self.too_many_within_tolerance() {
            writeln!(
                f,
                "TOO MANY within tolerance: {} of {} lazer entries compared; look for a systematic error",
                self.within_tolerance(),
                self.lazer_compared()
            )?;
        }
        for e in &self.entries {
            match &e.outcome {
                Outcome::Match => {}
                Outcome::Mismatch {
                    diffs,
                    first_divergence,
                } => {
                    writeln!(f, "\n{}: MISMATCH", e.name)?;
                    write_diffs(f, diffs)?;
                    writeln!(
                        f,
                        "  earliest provable divergence (the real first divergence is at or before it): {first_divergence}"
                    )?;
                }
                Outcome::LazerWithinTolerance {
                    diffs,
                    first_divergence,
                } => {
                    writeln!(f, "\n{}: within tolerance", e.name)?;
                    write_diffs(f, diffs)?;
                    writeln!(f, "  earliest provable divergence: {first_divergence}")?;
                }
                Outcome::KnownDivergence {
                    reason,
                    diffs,
                    first_divergence,
                } => {
                    writeln!(f, "\n{}: known divergence, {reason}", e.name)?;
                    write_diffs(f, diffs)?;
                    writeln!(f, "  earliest provable divergence: {first_divergence}")?;
                }
                Outcome::StableMismatch {
                    diffs,
                    first_divergence,
                } => {
                    writeln!(f, "\n{}: stable mismatch", e.name)?;
                    write_diffs(f, diffs)?;
                    writeln!(f, "  earliest provable divergence: {first_divergence}")?;
                }
                Outcome::Skipped(reason) => writeln!(f, "\n{}: skipped, {reason}", e.name)?,
                Outcome::Error(msg) => writeln!(f, "\n{}: ERROR {msg}", e.name)?,
            }
        }
        Ok(())
    }
}

/// The rules the corpus is simulated with: stable replays by the stable profile (ADR-0150),
/// lazer replays by the lazer profile, which honours `mods` (Classic included).
fn rules_for(beatmap: &Beatmap, mods: &ModSet, source: Source) -> OsuRules {
    let profile = match source {
        Source::Lazer => RulesProfile::Lazer,
        Source::Stable => RulesProfile::Stable,
    };
    OsuRules::for_profile(beatmap, mods, profile)
}

/// Runs the corpus under `root`. `filter` is a case-sensitive substring of an entry's
/// `source/file` path (empty selects all, `stable/` only the stable corpus); `ci_only` keeps
/// only entries with `ci = true`.
pub fn run_corpus(root: &Path, filter: &str, ci_only: bool) -> Report {
    let mut report = Report::default();
    for source in [Source::Lazer, Source::Stable] {
        let dir = root.join(source.dir());
        if !dir.is_dir() {
            continue;
        }
        let manifest = dir.join("manifest.toml");
        let text = match std::fs::read_to_string(&manifest) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => {
                report.entries.push(EntryReport {
                    name: format!("{}/manifest.toml", source.dir()),
                    outcome: Outcome::Error(e.to_string()),
                });
                continue;
            }
        };
        let entries = match parse_manifest(&text) {
            Ok(entries) => entries,
            Err(e) => {
                report.entries.push(EntryReport {
                    name: format!("{}/manifest.toml", source.dir()),
                    outcome: Outcome::Error(format!("invalid manifest: {e}")),
                });
                continue;
            }
        };
        for entry in entries {
            let name = format!("{}/{}", source.dir(), entry.file);
            if !name.contains(filter) || (ci_only && !entry.ci) {
                continue;
            }
            let outcome = match run_entry(&dir, source, &entry) {
                // A strict entry guards a known result: it must be compared, not skipped.
                Ok(Outcome::Skipped(reason)) if entry.ci && source == Source::Stable => {
                    Outcome::Error(format!("strict ci entry skipped: {reason}"))
                }
                Ok(o) => o,
                Err(e) => Outcome::Error(e),
            };
            report.entries.push(EntryReport { name, outcome });
        }
    }
    report
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The beatmap, mods and input of a replay, ready to simulate.
pub struct Prepared {
    pub beatmap: Beatmap,
    pub mods: ModSet,
    pub input: ReplayInput,
}

/// Applies the replay's mods to the map and builds its input (with the format-version shift).
pub fn prepare(replay: &Replay, map_bytes: &[u8]) -> Result<Prepared, String> {
    let file = osu::decode(map_bytes)
        .map_err(|e| format!("map decode: {e}"))?
        .beatmap;
    let mut mods = ModSet::from_replay(replay).map_err(|e| format!("mods: {e}"))?;
    let beatmap = mods
        .playable_beatmap(file)
        .map_err(|e| format!("beatmap: {e}"))?;
    let input = ReplayInput::from_replay(replay, beatmap.format_version);
    Ok(Prepared {
        beatmap,
        mods,
        input,
    })
}

/// The result of [`simulate`].
#[derive(Debug)]
pub struct Simulated {
    pub log: JudgementLog,
    pub score: Option<ScoreProcessor>,
    /// Time of the failing judgement, if the play failed.
    pub failed_at: Option<f64>,
    /// The health (0..=1) at each of the `life_times` given, at the first step at or after it;
    /// fewer if the play ended first.
    pub life: Vec<f64>,
}

/// Steps the simulation to its end, failing if it does not finish within a generous cap.
/// Tracks health with `health` (the processor and the mods deciding the fail) and scores the
/// play with `score` if given. The log holds the judgements the play counts: those up to the
/// fail for a failed play. The time of the failing judgement is returned for a failed play.
/// `recorded_rate` is the speed of a live lazer play to rebuild the input of
/// (`Simulator::with_recorded_play`).
pub fn simulate<R: Rules>(
    beatmap: &Beatmap,
    input: ReplayInput,
    rules: R,
    health: Option<(HealthProcessor, ModSet)>,
    score: Option<ScoreProcessor>,
    life_times: &[i32],
    recorded_rate: Option<f64>,
) -> Result<Simulated, String> {
    let frames = input.frames().len() as u64;
    let mut sim = Simulator::new(beatmap, input, rules);
    if let Some(rate) = recorded_rate {
        sim = sim.with_recorded_play(rate);
    }
    if let Some((processor, mods)) = health {
        sim = sim.with_health(processor, mods);
    }
    if let Some(score) = score {
        sim = sim.with_scoring(score);
    }
    // Every frame, twice the update steps of the whole map, and a fixed slack.
    let end_time = beatmap
        .hit_objects
        .iter()
        .map(|o| o.end_time())
        .fold(0.0, f64::max);
    let interval = UPDATE_INTERVAL * recorded_rate.unwrap_or(1.0);
    let cap = frames + (end_time / interval * 2.0) as u64 + STEP_CAP_SLACK;
    // The steps of a real play must not allocate (ARCHITECTURE §18): the check runs on every
    // replay of the corpus.
    let mut life = Vec::with_capacity(life_times.len());
    let (finished, allocs) = slam_testkit::count_allocs(|| {
        while sim.step() {
            if sim.steps() > cap {
                return false;
            }
            while let Some(&t) = life_times.get(life.len())
                && sim.time() >= f64::from(t)
            {
                life.push(sim.health().map_or(1.0, HealthProcessor::health));
            }
        }
        true
    });
    if !finished {
        return Err(format!("simulation did not finish within {cap} steps"));
    }
    if allocs.total() != 0 {
        return Err(format!("simulation steps allocated: {allocs}"));
    }
    let counted = sim.counted_judgements();
    let mut log = JudgementLog::with_capacity(counted.len());
    for &judgement in counted {
        log.apply(judgement);
    }
    let failed_at = sim
        .health()
        .filter(|h| h.has_failed())
        .and_then(|_| counted.last())
        .map(|j| j.time);
    Ok(Simulated {
        log,
        score: sim.score().cloned(),
        failed_at,
        life,
    })
}

fn run_entry(dir: &Path, manifest_source: Source, entry: &RawEntry) -> Result<Outcome, String> {
    let source = match entry.source.as_str() {
        "lazer" => Source::Lazer,
        "stable" => Source::Stable,
        other => return Err(format!("unknown source {other:?}")),
    };
    if source != manifest_source {
        return Err(format!(
            "source {:?} in the {} manifest",
            entry.source,
            manifest_source.dir()
        ));
    }

    // Map files are named by the lowercase hex digest.
    let wanted = entry.map_sha256.to_lowercase();
    let map_bytes = std::fs::read(dir.join("maps").join(format!("{wanted}.osu")))
        .map_err(|e| format!("map: {e}"))?;
    let digest = sha256_hex(&map_bytes);
    if digest != wanted {
        return Err(format!(
            "map hash mismatch: file is {digest}, manifest says {}",
            entry.map_sha256
        ));
    }
    let replay_bytes = std::fs::read(dir.join(&entry.file)).map_err(|e| format!("replay: {e}"))?;
    let replay = osr::decode(&replay_bytes)
        .map_err(|e| format!("replay decode: {e}"))?
        .replay;
    if replay.mode != 0 {
        return Err(format!("unsupported ruleset {}", replay.mode));
    }
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Scoring/Legacy/LegacyScoreDecoder.cs (version checks)
    match source {
        Source::Lazer if replay.version <= LAST_CONVERTED_LAZER_VERSION => {
            return Err(
                "converted legacy score: re-exported stable replay (lazer source needs version >= 30000002)"
                    .into(),
            );
        }
        Source::Stable if replay.version >= FIRST_LAZER_VERSION => {
            return Err(format!(
                "stable source with lazer version {}",
                replay.version
            ));
        }
        _ => {}
    }

    let info = match source {
        Source::Lazer => Some(
            replay
                .score_info()
                .map_err(|e| format!("score info: {e}"))?
                .ok_or("lazer replay without a score-info block")?,
        ),
        Source::Stable => None,
    };
    let Prepared {
        beatmap,
        mods,
        input,
    } = prepare(&replay, &map_bytes)?;
    if !mods.is_supported() {
        let unsupported: Vec<&str> = mods
            .mods()
            .iter()
            .filter(|m| !m.is_supported())
            .map(|m| m.acronym())
            .collect();
        return Ok(Outcome::Skipped(format!(
            "unsupported mods: {}",
            unsupported.join(", ")
        )));
    }
    // Relax replays carry no presses; the simulator does not make them (ADR-0153).
    if mods.has_automation() {
        return Ok(Outcome::Skipped("automation mods".to_owned()));
    }
    // `compare_stable` folds top-level results, which only Classic gives sliders and spinners.
    if source == Source::Stable && !mods.mods().iter().any(|m| m.acronym() == "CL") {
        return Err("stable replay without Classic".into());
    }
    let rules = rules_for(&beatmap, &mods, source);
    // Stable replays carry a ScoreV1 score, compared after the simulation.
    let compare_score_of = info
        .as_ref()
        .filter(|_| replay.version >= FIRST_COMBO_EXPONENT_VERSION);
    let score = compare_score_of.map(|_| {
        // The score was set with the multipliers of its total score version.
        let version = MultiplierVersion::for_total_score_version(Some(replay.version));
        ScoreProcessor::new(
            &beatmap,
            ScoringOptions::with_multipliers(&beatmap, &mods, version),
        )
    });
    let fresh_score = score.clone();
    // Lazer's statistics are those of the live play, whose input the replay only samples
    // (ADR-0316). Stable's rules take the replay's own frames.
    let recorded_rate = (source == Source::Lazer).then(|| mods.rate().rate);
    // A lazer score was played by lazer's `Player`, which fails as soon as a fail condition
    // is met: its statistics stop at the fail, except in multiplayer (below). Stable never saves
    // a failed play: its replays run with stable's health, which must not fail and must follow
    // the life bar graph.
    let health = match info {
        Some(_) => HealthProcessor::for_play(&beatmap, &mods),
        None => HealthProcessor::for_profile(&beatmap, &mods, RulesProfile::Stable),
    };
    let life_times: Vec<i32> = match info {
        Some(_) => Vec::new(),
        None => replay.life_bar_points().iter().map(|p| p.time).collect(),
    };
    let Simulated {
        log,
        score,
        failed_at,
        life,
    } = simulate(
        &beatmap,
        input.clone(),
        rules,
        Some((health, mods.clone())),
        score,
        &life_times,
        recorded_rate,
    )?;
    // A wrong fail cuts the log short; name it rather than leave only the count diffs.
    if let (Some(info), Some(time)) = (&info, failed_at)
        && let Some(rank) = &info.rank
        && *rank != ScoreRank::F
    {
        return Err(format!(
            "simulated fail at {time:.1} ms in a play lazer passed with rank {}",
            rank.as_str()
        ));
    }

    if let (Some(_), Some(time)) = (&info, failed_at) {
        check_fail_time(&replay, time, mods.rate().rate)?;
    }

    // A multiplayer play goes on after the fail, which only gives it the rank F.
    let (log, score) = match &info {
        Some(info) if failed_at.is_some() && info.rank == Some(ScoreRank::F) => {
            let rules = rules_for(&beatmap, &mods, source);
            let whole = simulate(
                &beatmap,
                input,
                rules,
                None,
                fresh_score,
                &[],
                recorded_rate,
            )?;
            if judged_to_the_end(&info.statistics, &whole.log) {
                let mut score = whole.score;
                if let Some(score) = &mut score {
                    score.fail();
                }
                (whole.log, score)
            } else {
                (log, score)
            }
        }
        _ => (log, score),
    };

    match info {
        Some(info) => {
            let outcome = lazer_outcome(&info.statistics, u32::from(replay.max_combo), &log)?;
            let score_diffs = score.map_or_else(Vec::new, |score| {
                compare_score(&replay, &info, &score, &mods)
            });
            let outcome = with_score_diffs(outcome, score_diffs, has_tolerated_misses(&log));
            with_known_divergence(outcome, entry.known_divergence.as_ref())
        }
        None => {
            let mut v1 = ScoreV1::new(&beatmap, &mods);
            for j in log.events() {
                v1.apply(j);
            }
            // The score fails only entries marked for it: spinner counts and the combo of a few
            // plays still differ from stable by a little (ADR-0150).
            let outcome = strict_if_ci(compare_stable(&replay, &log), entry.ci);
            let outcome = strict_if_ci(with_stable_score(outcome, &replay, &v1), entry.score);
            // The health is compared but never strict yet: stable's drain is not settled
            // (ADR-0150). A wrong fail cuts the counts short, which a strict entry catches.
            Ok(with_stable_health(
                outcome,
                &replay,
                &life,
                failed_at.is_some(),
            ))
        }
    }
}

/// Checks the time of the simulated fail against the replay's life graph, whose last point is
/// the failing judgement: lazer adds no points after the fail, even if the play goes on.
/// They may differ by the rounding of the replay's times and one update, `rate` milliseconds
/// long. Replays of older clients have no graph and are not checked.
// See osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Scoring/HealthProcessor.cs (ApplyResultInternal), osu.Game/Scoring/Legacy/LegacyScoreEncoder.cs (getHpGraphFormatted)
fn check_fail_time(replay: &Replay, failed_at: f64, rate: f64) -> Result<(), String> {
    match replay.life_bar_points().last() {
        Some(last) if (f64::from(last.time) - failed_at).abs() > 1.0 + rate => Err(format!(
            "simulated fail at {failed_at:.1} ms, but the life graph ends at {} ms",
            last.time
        )),
        _ => Ok(()),
    }
}

/// Whether the statistics of a failed play count as many judgements as `whole`, the log of the
/// play simulated to the end of the map. The number of judgements of a map does not depend on
/// how it is played, so a play that stopped at its fail has fewer; one that failed at the very
/// last judgement has as many, and both logs are then the same.
// See osu!lazer 2026.1223.1-lazer: osu.Game/Screens/OnlinePlay/Multiplayer/MultiplayerPlayer.cs (ApplyNewJudgementsWhenFailed, PerformFail)
fn judged_to_the_end(statistics: &[(osr::HitResult, i32)], whole: &JudgementLog) -> bool {
    let (mut want, mut got) = (0, 0);
    for result in HitResult::ALL {
        // Not in lazer's statistics (see `compare_lazer`).
        if result == HitResult::None || result == HitResult::LegacyComboIncrease {
            continue;
        }
        let key = result.to_score_key();
        want += statistics
            .iter()
            .filter(|(k, _)| *k == key)
            .map(|(_, n)| i64::from(*n))
            .sum::<i64>();
        got += i64::from(whole.statistics().count(result));
    }
    want == got
}

/// Exact comparison of the score: `TotalScore` (stored as `int` in the replay header),
/// `TotalScoreWithoutMods` and the rank when the score-info block has them.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Scoring/Legacy/LegacyScoreEncoder.cs (Encode)
pub fn compare_score(
    replay: &Replay,
    info: &osr::ScoreInfo,
    score: &ScoreProcessor,
    mods: &ModSet,
) -> Vec<Diff> {
    let mut diffs = Vec::new();
    let mut check = |name: String, expected: i64, got: i64| {
        if expected != got {
            diffs.push(Diff {
                name,
                expected,
                got,
            });
        }
    };
    check(
        "total score".into(),
        i64::from(replay.total_score),
        // Lazer writes `(int)TotalScore`.
        i64::from(score.total_score() as i32),
    );
    if let Some(expected) = info.total_score_without_mods {
        check(
            "total score without mods".into(),
            expected,
            score.total_score_without_mods(),
        );
    }
    if let Some(expected) = &info.rank {
        let got = score.rank(mods).to_score_key();
        if *expected != got {
            check(
                format!(
                    "rank (expected {}, got {})",
                    expected.as_str(),
                    got.as_str()
                ),
                0,
                1,
            );
        }
    }
    diffs
}

/// Adds the score's diffs to the verdict on the counts. With equal counts and max combo, the
/// score still depends on the order of the judgements: if the play has tolerated misses, which
/// may have hit other objects than lazer's (ADR-0029), a score-only difference is within
/// tolerance, otherwise it is a mismatch.
pub fn with_score_diffs(outcome: Outcome, score_diffs: Vec<Diff>, reorderable: bool) -> Outcome {
    if score_diffs.is_empty() {
        return outcome;
    }
    match outcome {
        Outcome::Match if reorderable => Outcome::LazerWithinTolerance {
            diffs: score_diffs,
            first_divergence: Divergence::ScoreOnly,
        },
        Outcome::Match => Outcome::Mismatch {
            diffs: score_diffs,
            first_divergence: Divergence::ScoreOnly,
        },
        Outcome::Mismatch {
            mut diffs,
            first_divergence,
        } => {
            diffs.extend(score_diffs);
            Outcome::Mismatch {
                diffs,
                first_divergence,
            }
        }
        Outcome::LazerWithinTolerance {
            mut diffs,
            first_divergence,
        } => {
            diffs.extend(score_diffs);
            Outcome::LazerWithinTolerance {
                diffs,
                first_divergence,
            }
        }
        other => other,
    }
}

/// Applies the manifest's `known_divergence`: a mismatch whose counts differ exactly as
/// recorded becomes known. Any other mismatch, and an annotated entry that no longer
/// mismatches, is an error: a new divergence must not hide behind an old one, and stale
/// annotations get removed.
pub fn with_known_divergence(
    outcome: Outcome,
    known: Option<&KnownDivergence>,
) -> Result<Outcome, String> {
    let Some(known) = known else {
        return Ok(outcome);
    };
    match outcome {
        Outcome::Mismatch {
            diffs,
            first_divergence,
        } => {
            let counts: BTreeMap<String, [i64; 2]> = diffs
                .iter()
                .filter(|d| HitResult::ALL.iter().any(|r| format!("{r:?}") == d.name))
                .map(|d| (d.name.clone(), [d.expected, d.got]))
                .collect();
            if counts != known.counts {
                return Err(format!(
                    "known divergence changed: recorded {:?}, now {counts:?} ({})",
                    known.counts, known.reason
                ));
            }
            Ok(Outcome::KnownDivergence {
                reason: known.reason.clone(),
                diffs,
                first_divergence,
            })
        }
        Outcome::Match | Outcome::LazerWithinTolerance { .. } => Err(format!(
            "known_divergence is set but the replay no longer mismatches: remove it ({})",
            known.reason
        )),
        other => Ok(other),
    }
}

/// Results the replay cannot pin down exactly, compared within a tolerance (ADR-0029): slider
/// tails, ticks and repeats and spinner bonuses depend on the cursor between replay frames.
/// Circles, slider heads and spinners (`Great`, `Ok`, `Meh`, `Miss`) are strict.
pub fn is_tolerated(result: HitResult) -> bool {
    matches!(
        result,
        HitResult::SliderTailHit
            | HitResult::IgnoreHit
            | HitResult::IgnoreMiss
            | HitResult::LargeTickHit
            | HitResult::LargeTickMiss
            | HitResult::SmallTickHit
            | HitResult::SmallTickMiss
            | HitResult::SmallBonus
            | HitResult::LargeBonus
    )
}

/// The tolerance of a tolerated count: `max(2, ceil(0.5 % of expected))`.
pub fn tolerance(expected: i64) -> i64 {
    2.max((expected * 5 + 999) / 1000)
}

/// The tolerance of the sum of the tolerated counts' differences: `max(4, ceil(0.25 % of the
/// expected tolerated total))`.
pub fn total_tolerance(expected_total: i64) -> i64 {
    4.max((expected_total * 25 + 9999) / 10000)
}

/// Whether the log has a tolerated miss. Only such a miss can make equal counts come from
/// another order of judgements (another slider's tail missed), and so another combo and score.
pub fn has_tolerated_misses(log: &JudgementLog) -> bool {
    [
        HitResult::IgnoreMiss,
        HitResult::LargeTickMiss,
        HitResult::SmallTickMiss,
    ]
    .iter()
    .any(|&r| log.statistics().count(r) > 0)
}

/// The lazer verdict (ADR-0029): `Match` if everything is equal; `LazerWithinTolerance` if the
/// strict counts are equal and the tolerated ones within tolerance, each and in sum (max combo
/// then follows the tolerated results; with equal counts a combo difference needs a tolerated
/// miss to reorder); `Mismatch` otherwise.
pub fn lazer_outcome(
    expected: &[(osr::HitResult, i32)],
    expected_max_combo: u32,
    log: &JudgementLog,
) -> Result<Outcome, String> {
    let (diffs, divergence) = compare_lazer(expected, expected_max_combo, log)?;
    let Some(first_divergence) = divergence else {
        return Ok(Outcome::Match);
    };
    let mut counts_equal = true;
    let mut within = true;
    let mut tolerated_expected = 0;
    let mut tolerated_off = 0;
    for result in HitResult::ALL {
        if result == HitResult::None || result == HitResult::LegacyComboIncrease {
            continue;
        }
        let key = result.to_score_key();
        let want = expected
            .iter()
            .filter(|(k, _)| *k == key)
            .map(|(_, n)| i64::from(*n))
            .sum::<i64>();
        let got = i64::from(log.statistics().count(result));
        if is_tolerated(result) {
            tolerated_expected += want;
            tolerated_off += (want - got).abs();
        }
        if want != got {
            counts_equal = false;
            within &= is_tolerated(result) && (want - got).abs() <= tolerance(want);
        }
    }
    within &= tolerated_off <= total_tolerance(tolerated_expected);
    if counts_equal {
        within = has_tolerated_misses(log);
    }
    Ok(if within {
        Outcome::LazerWithinTolerance {
            diffs,
            first_divergence,
        }
    } else {
        Outcome::Mismatch {
            diffs,
            first_divergence,
        }
    })
}

/// Exact comparison of the hit counts and max combo; the divergence is `Some` iff there are
/// diffs. A statistic lazer would reject (unknown key, negative count) is an error.
///
/// `LegacyComboIncrease` is not compared: lazer's `PopulateScore` iterates
/// `HitResultExtensions.ALL_TYPES`, which excludes it. It still counts towards the combo.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Scoring/HitResult.cs (ALL_TYPES), osu.Game/Rulesets/Scoring/ScoreProcessor.cs (PopulateScore)
pub fn compare_lazer(
    expected: &[(osr::HitResult, i32)],
    expected_max_combo: u32,
    log: &JudgementLog,
) -> Result<(Vec<Diff>, Option<Divergence>), String> {
    for (key, count) in expected {
        if let osr::HitResult::Unknown(name) = key {
            return Err(format!("unknown statistic key {name:?}"));
        }
        if *count < 0 {
            return Err(format!("negative count {count} for {}", key.as_str()));
        }
    }
    let mut expected_counts = [0i64; HitResult::COUNT];
    let mut diffs = Vec::new();
    for result in HitResult::ALL {
        if result == HitResult::None || result == HitResult::LegacyComboIncrease {
            continue;
        }
        let key = result.to_score_key();
        let want = expected
            .iter()
            .filter(|(k, _)| *k == key)
            .map(|(_, n)| i64::from(*n))
            .sum::<i64>();
        expected_counts[result.index()] = want;
        let got = i64::from(log.statistics().count(result));
        if want != got {
            diffs.push(Diff {
                name: format!("{result:?}"),
                expected: want,
                got,
            });
        }
    }
    let counts_match = diffs.is_empty();
    let got_combo = i64::from(log.statistics().max_combo);
    if i64::from(expected_max_combo) != got_combo {
        diffs.push(Diff {
            name: "max combo".into(),
            expected: i64::from(expected_max_combo),
            got: got_combo,
        });
    }
    if diffs.is_empty() {
        return Ok((diffs, None));
    }
    let divergence = if counts_match {
        combo_divergence(expected_max_combo, log)
    } else {
        first_divergence(&expected_counts, log)
    };
    Ok((diffs, Some(divergence)))
}

/// The first judgement at which our running max combo exceeds the expected one.
fn combo_divergence(expected_max_combo: u32, log: &JudgementLog) -> Divergence {
    let mut running = Statistics::default();
    for j in log.events() {
        running.apply(j.result);
        if running.max_combo > expected_max_combo {
            return Divergence::ComboOnly {
                index: j.object.index,
                nested: j.object.nested,
                time: j.time,
            };
        }
    }
    Divergence::ComboOnlyUndershoot
}

/// Walks the log keeping running counts; the first judgement pushing a count over its expected
/// total is the divergence. `LegacyComboIncrease` is skipped as in the comparison.
fn first_divergence(expected: &[i64; HitResult::COUNT], log: &JudgementLog) -> Divergence {
    let mut running = [0i64; HitResult::COUNT];
    for j in log.events() {
        if j.result == HitResult::LegacyComboIncrease {
            continue;
        }
        let i = j.result.index();
        running[i] += 1;
        if running[i] > expected[i] {
            return Divergence::Object {
                index: j.object.index,
                nested: j.object.nested,
                time: j.time,
                result: j.result,
            };
        }
    }
    Divergence::Undershoot
}

/// A `ci = true` stable entry is strict: its mismatch fails the run. Such entries are chosen
/// among the replays SLAM already judges exactly, so they guard against regressions.
pub fn strict_if_ci(outcome: Outcome, ci: bool) -> Outcome {
    match outcome {
        Outcome::StableMismatch {
            diffs,
            first_divergence,
        } if ci => Outcome::Mismatch {
            diffs,
            first_divergence,
        },
        other => other,
    }
}

/// The stable verdict: exact comparison of the 300/100/50/miss counts and max combo with the
/// replay header (ADR-0150).
///
/// Stable replays are played by the stable profile (`rules_for`), whose sliders, like
/// Classic's, and spinners get a top-level Great/Ok/Meh/Miss, which the fold assumes.
pub fn compare_stable(replay: &Replay, log: &JudgementLog) -> Outcome {
    let mut got = [0i64; 4];
    for j in top_level(log) {
        if let Some(i) = stable_slot(j.result) {
            got[i] += 1;
        }
    }
    let expected = [
        i64::from(replay.count_300),
        i64::from(replay.count_100),
        i64::from(replay.count_50),
        i64::from(replay.count_miss),
    ];
    let mut diffs = Vec::new();
    for (i, name) in ["300", "100", "50", "miss"].into_iter().enumerate() {
        if expected[i] != got[i] {
            diffs.push(Diff {
                name: name.into(),
                expected: expected[i],
                got: got[i],
            });
        }
    }
    let counts_match = diffs.is_empty();
    let got_combo = i64::from(log.statistics().max_combo);
    if i64::from(replay.max_combo) != got_combo {
        diffs.push(Diff {
            name: "max combo".into(),
            expected: i64::from(replay.max_combo),
            got: got_combo,
        });
    }
    if diffs.is_empty() {
        return Outcome::Match;
    }
    let first_divergence = if counts_match {
        combo_divergence(u32::from(replay.max_combo), log)
    } else {
        stable_first_divergence(&expected, log)
    };
    Outcome::StableMismatch {
        diffs,
        first_divergence,
    }
}

/// Adds the ScoreV1 score to a stable comparison: the header's total score, exactly.
pub fn with_stable_score(outcome: Outcome, replay: &Replay, score: &ScoreV1) -> Outcome {
    let expected = i64::from(replay.total_score);
    let got = score.total_score();
    if expected == got {
        return outcome;
    }
    let diff = Diff {
        name: "score v1".into(),
        expected,
        got,
    };
    with_stable_diff(outcome, diff, Divergence::ScoreOnly)
}

/// How far the health of a life bar point may be from the header's, which stable rounds to
/// hundredths.
pub const LIFE_TOLERANCE: f64 = 0.015;

/// Adds the health to a stable comparison: a stable replay never failed (stable does not save
/// failed plays), and the health `life` at the life bar's times is within [`LIFE_TOLERANCE`]
/// of the header's.
pub fn with_stable_health(
    outcome: Outcome,
    replay: &Replay,
    life: &[f64],
    failed: bool,
) -> Outcome {
    let mut outcome = outcome;
    if failed {
        let diff = Diff {
            name: "failed".into(),
            expected: 0,
            got: 1,
        };
        outcome = with_stable_diff(outcome, diff, Divergence::HealthOnly);
    }
    let points = replay.life_bar_points();
    let off = points
        .iter()
        .zip(life)
        .filter(|(p, h)| (p.hp - **h).abs() > LIFE_TOLERANCE)
        .count();
    if off > 0 {
        let diff = Diff {
            name: format!("life points off (of {})", points.len()),
            expected: 0,
            got: off as i64,
        };
        outcome = with_stable_diff(outcome, diff, Divergence::HealthOnly);
    }
    outcome
}

/// Adds a difference to a stable comparison; a match becomes a mismatch that diverges as
/// `divergence`.
fn with_stable_diff(outcome: Outcome, diff: Diff, divergence: Divergence) -> Outcome {
    match outcome {
        Outcome::Match => Outcome::StableMismatch {
            diffs: vec![diff],
            first_divergence: divergence,
        },
        Outcome::StableMismatch {
            mut diffs,
            first_divergence,
        } => {
            diffs.push(diff);
            Outcome::StableMismatch {
                diffs,
                first_divergence,
            }
        }
        Outcome::Mismatch {
            mut diffs,
            first_divergence,
        } => {
            diffs.push(diff);
            Outcome::Mismatch {
                diffs,
                first_divergence,
            }
        }
        other => other,
    }
}

/// The judgements of top-level objects: the only ones a stable header counts.
fn top_level(log: &JudgementLog) -> impl Iterator<Item = &Judgement> {
    log.events().iter().filter(|j| j.object.nested.is_none())
}

/// The header count a top-level result goes to: 300, 100, 50, miss.
fn stable_slot(result: HitResult) -> Option<usize> {
    match result {
        HitResult::Great => Some(0),
        HitResult::Ok => Some(1),
        HitResult::Meh => Some(2),
        HitResult::Miss => Some(3),
        _ => None,
    }
}

/// The first top-level judgement pushing a header count over its expected total.
fn stable_first_divergence(expected: &[i64; 4], log: &JudgementLog) -> Divergence {
    let mut running = [0i64; 4];
    for j in top_level(log) {
        let Some(i) = stable_slot(j.result) else {
            continue;
        };
        running[i] += 1;
        if running[i] > expected[i] {
            return Divergence::Object {
                index: j.object.index,
                nested: None,
                time: j.time,
                result: j.result,
            };
        }
    }
    Divergence::Undershoot
}
