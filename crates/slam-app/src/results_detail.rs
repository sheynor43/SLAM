//! The results screen B's detail (ADR-0248), built off the update thread from a local
//! score's analysis (ADR-0247): the loader makes it for a finished attempt, a short-lived
//! thread for a saved score opened from the song select.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Sender;

use slam_osu::objects::{OBJECT_RADIUS, OsuHitObjectKind};
use slam_osu::{Beatmap, RulesProfile};
use slam_ui::results::board::{LocalScore, Performance, ResultsDetail};
use slam_ui::results::misses::{CursorPoint, FrameObject, MissEntry, MissKind, frame_objects};

use crate::scores::Record;
use crate::scores::analysis::{Analysis, MissKind as SavedKind};
use crate::shell::results::rank_of_letters;

/// A detail for the results screen whose data has `id`.
pub struct DetailMessage {
    pub id: u64,
    pub detail: Arc<ResultsDetail>,
    /// The replay file, for "Export .osr".
    pub replay: Option<PathBuf>,
    /// A practiced attempt's replay, kept only for the miss browser's preview, and the
    /// game time practice started the attempt at, if it did not start from the beginning
    /// (ADR-0249, ADR-0265).
    pub practice: Option<(PathBuf, Option<f64>)>,
}

/// The local scores a card lists at most.
const LOCAL: usize = 50;

/// What a detail is made of besides the analysis.
pub struct Sources<'a> {
    pub analysis: Option<&'a Analysis>,
    /// The beatmap as played (mods, stacking), for the misses' frames.
    pub map: Option<&'a Beatmap>,
    pub slider_breaks: u32,
    pub miss_count: u32,
    /// The beatmap's local scores of the play's profile, best first.
    pub records: &'a [Record],
    /// The date and score of this play's record, if it was saved.
    pub current: Option<(i64, i64)>,
    pub replay_saved: bool,
}

fn kind(kind: SavedKind) -> MissKind {
    match kind {
        SavedKind::Circle => MissKind::Circle,
        SavedKind::SliderHead => MissKind::SliderHead,
        SavedKind::SliderPart => MissKind::SliderTick,
        SavedKind::Slider => MissKind::SliderEnd,
        SavedKind::Spinner => MissKind::Spinner,
    }
}

/// Every object of `map` as a frame draws it.
fn frame_objects_of(map: &Beatmap) -> Vec<FrameObject> {
    map.hit_objects
        .iter()
        .map(|o| {
            let position = o.stacked_position();
            FrameObject {
                time: o.start_time,
                position: [position.x, position.y],
                radius: OBJECT_RADIUS * o.defaults.scale,
                number: u32::try_from(o.combo.index_in_current_combo + 1).unwrap_or(0),
                spinner: matches!(o.kind, OsuHitObjectKind::Spinner(_)),
            }
        })
        .collect()
}

fn mean(values: impl Iterator<Item = f32>) -> Option<f32> {
    let (sum, n) = values
        .filter(|v| v.is_finite())
        .fold((0.0f64, 0u32), |(s, n), v| (s + f64::from(v), n + 1));
    (n > 0).then(|| (sum / f64::from(n)) as f32)
}

/// Builds the detail from `sources`.
pub fn build(sources: &Sources<'_>) -> ResultsDetail {
    let local: Vec<LocalScore> = sources
        .records
        .iter()
        .take(LOCAL)
        .map(|r| LocalScore {
            rank: rank_of_letters(letters(&r.rank)),
            score: r.total_score,
            accuracy: r.accuracy,
            mods: r.mods.join(" "),
            current: sources.current == Some((r.date, r.total_score)),
        })
        .collect();
    let personal_best = sources
        .records
        .iter()
        .find(|r| sources.current != Some((r.date, r.total_score)))
        .map(|r| (r.total_score, rank_of_letters(letters(&r.rank))));
    let mut detail = ResultsDetail {
        missing: sources.analysis.is_none(),
        local,
        personal_best,
        replay_saved: sources.replay_saved,
        slider_breaks: sources.slider_breaks,
        miss_count: sources.miss_count,
        ..ResultsDetail::default()
    };
    let Some(a) = sources.analysis else {
        return detail;
    };
    detail.hit_windows = [a.hit_windows[0], a.hit_windows[1], a.hit_windows[2]];
    detail.timings.clone_from(&a.timings);
    detail.playable = a.playable;
    detail.average_error = a.average_error;
    detail.unstable_rate = a.unstable_rate;
    detail.health.clone_from(&a.health);
    detail.miss_progress.clone_from(&a.miss_progress);
    detail
        .slider_break_progress
        .clone_from(&a.slider_break_progress);
    detail.combo_breaks = a.combo_breaks;
    detail.slider_ends_missed = a.slider_ends_missed;
    // Stable's K1/M1 and K2/M2 together; lazer's left and right when those are empty.
    let k = a.key_counts;
    let stable = [k[0] + k[2], k[1] + k[3]];
    detail.keys = if stable != [0, 0] {
        stable
    } else {
        [k[4], k[5]]
    };
    detail.aim_error = a.aim_errors.as_ref().and_then(|e| mean(e.iter().copied()));
    detail.spinner_rpm = a
        .spinner_rpm
        .as_ref()
        .and_then(|r| mean(r.iter().copied().filter(|r| *r > 0.0)));
    detail.performance = a.pp.as_ref().map(|p| Performance {
        total: p.total,
        aim: p.aim,
        speed: p.speed,
        accuracy: p.accuracy,
        full_combo: p.full_combo,
    });
    let objects = sources.map.map(frame_objects_of);
    detail.misses = a
        .misses
        .iter()
        .map(|m| MissEntry {
            kind: kind(m.kind),
            object: m.object,
            target_ms: m.target_time,
            judgement_ms: m.judgement_time,
            position: m.position,
            radius: m.radius,
            offset: m.offset,
            trajectory: m.trajectory.as_ref().map_or_else(Vec::new, |t| {
                t.iter()
                    .map(|s| CursorPoint {
                        time: s.time,
                        position: s.position,
                        held: s.actions & 3 != 0,
                        pressed: s.pressed & 3 != 0,
                    })
                    .collect()
            }),
            neighbours: match (&objects, sources.map) {
                (Some(objects), Some(map)) => {
                    let preempt = map
                        .hit_objects
                        .get(m.object as usize)
                        .map_or(0.0, |o| o.defaults.time_preempt);
                    frame_objects(objects, m.object as usize, preempt)
                }
                _ => Vec::new(),
            },
        })
        .collect();
    detail
}

fn letters(rank: &str) -> [u8; 2] {
    let mut out = [0; 2];
    for (to, from) in out.iter_mut().zip(rank.bytes()) {
        *to = from;
    }
    out
}

/// What a saved score's detail is looked up by.
pub struct ScoreRequest {
    pub id: u64,
    pub scores: PathBuf,
    pub replays: Option<PathBuf>,
    pub profile: RulesProfile,
    pub date_ms: i64,
    pub total_score: i64,
    /// The beatmap file: its MD5 names its scores, as the song select reads them, and it is
    /// read again for the misses' frames.
    pub map: PathBuf,
}

/// Builds a saved score's detail on a thread named `slam-results` and sends it to `to`.
pub fn spawn_for_score(request: ScoreRequest, to: Sender<DetailMessage>) {
    let started = std::thread::Builder::new()
        .name("slam-results".to_owned())
        .spawn(move || {
            let message = for_score(&request);
            let _ = to.send(message);
        });
    if let Err(e) = started {
        tracing::warn!("results: cannot start the thread: {e}");
    }
}

fn for_score(request: &ScoreRequest) -> DetailMessage {
    let bytes = std::fs::read(&request.map).ok();
    let hash = bytes.as_deref().map(crate::replays::md5_hex);
    let records = hash.as_deref().map_or_else(Vec::new, |hash| {
        crate::scores::load_top(&request.scores, hash, usize::MAX, request.profile)
    });
    let record = records
        .iter()
        .find(|r| r.date == request.date_ms && r.total_score == request.total_score);
    let map = record
        .filter(|r| r.analysis.as_ref().is_some_and(|a| !a.misses.is_empty()))
        .zip(bytes.as_deref())
        .and_then(|(record, bytes)| beatmap_as_played(bytes, record));
    let statistic = |key: &str| {
        record
            .and_then(|r| r.statistics.get(key))
            .copied()
            .unwrap_or(0)
    };
    let replay = record
        .and_then(|r| r.replay.as_ref())
        .zip(request.replays.as_ref())
        .map(|(name, dir)| dir.join(name))
        .filter(|path| path.is_file());
    let detail = build(&Sources {
        analysis: record.and_then(|r| r.analysis.as_ref()),
        map: map.as_ref(),
        slider_breaks: statistic("large_tick_miss"),
        miss_count: statistic("miss"),
        records: &records,
        current: record.map(|r| (r.date, r.total_score)),
        replay_saved: replay.is_some(),
    });
    DetailMessage {
        id: request.id,
        detail: Arc::new(detail),
        replay,
        practice: None,
    }
}

/// The beatmap of `bytes` as `record` played it: its mods' positions and stacking.
fn beatmap_as_played(bytes: &[u8], record: &Record) -> Option<Beatmap> {
    let mut mods = slam_osu::ModSet::new(
        record
            .mods
            .iter()
            .map(|a| slam_osu::mods::Mod::from_acronym(a))
            .collect(),
    )
    .ok()?;
    let file = slam_formats::osu::decode(bytes).ok()?.beatmap;
    mods.playable_beatmap(file).ok()
}
