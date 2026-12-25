//! Star rating and SS performance of an osu!standard beatmap (ADR-0134, ADR-0151), computed
//! by `rosu-pp`, without mods or with the mods of a [`RatingMods`].
//!
//! The values are used for ordering and showing difficulties in the song list. They are
//! not part of gameplay, so nothing here is deterministic-critical; cached values must be
//! discarded when [`CALCULATOR_VERSION`] changes.

use std::io;
use std::path::Path;

use crate::judgement::{HitResult, Statistics};
use crate::{Mod, ModSet, RulesProfile};

/// The version of the calculator behind the values; part of every cache key. Keep in sync
/// with the pinned `rosu-pp` version in the workspace manifest.
pub const CALCULATOR_VERSION: &str = "rosu-pp 4.0.1";

/// A beatmap's star rating and the performance of an SS on it (ADR-0151).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rating {
    /// The star rating.
    pub stars: f32,
    /// The pp of an SS: full combo at 100 % accuracy.
    pub pp: f32,
}

/// Performance of an actual score, calculated after the play (ADR-0247).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PerformanceBreakdown {
    /// Star rating of the played difficulty with its mods.
    pub stars: f64,
    /// Total performance in pp.
    pub total: f64,
    /// Aim component of the performance.
    pub aim: f64,
    /// Speed component of the performance.
    pub speed: f64,
    /// Accuracy component of the performance.
    pub accuracy: f64,
    /// Flashlight component of the performance.
    pub flashlight: f64,
    /// Full combo at the same 100 and 50 counts, with misses replaced by 300s and all
    /// slider parts hit.
    pub full_combo: f64,
}

/// What of a mod selection changes the star rating and the performance, in a form that is
/// `Copy` and compares by [`RatingMods::key`] (ADR-0151). `Default` is no mods.
#[derive(Debug, Clone, Copy)]
pub struct RatingMods {
    /// Stable's bitmask of the mods ([`ModSet::to_legacy`]), only the bits that change the
    /// rating ([`RATING_BITS`]).
    pub legacy: u32,
    /// Mods and settings without a stable bit: [`RatingMods::CLASSIC`] and the others.
    pub flags: u8,
    /// The gameplay rate; 0 means the mods' own (1 without rate mods).
    pub rate: f64,
    /// Difficulty Adjust's circle size, approach rate, overall difficulty and drain rate;
    /// NaN where the beatmap's value is kept.
    pub adjust: [f32; 4],
}

/// The stable bits that change the star rating or the performance in `rosu-pp`: NF, EZ,
/// TD, HD, HR, DT, RX, HT, NC, FL, SO, AP. Sudden Death, Perfect, Autoplay, Cinema,
/// ScoreV2 and Target do not.
pub const RATING_BITS: u32 = 1 | 2 | 4 | 8 | 16 | 64 | 128 | 256 | 512 | 1024 | 4096 | 8192;

impl RatingMods {
    /// Classic is selected.
    pub const CLASSIC: u8 = 1;
    /// Classic without its "no slider head accuracy" setting.
    pub const CLASSIC_HEAD_ACCURACY: u8 = 2;
    /// Traceable is selected.
    pub const TRACEABLE: u8 = 4;
    /// Hidden fades only the approach circles.
    pub const HIDDEN_APPROACH_ONLY: u8 = 8;
    /// Blinds is selected: it changes the performance, not the stars.
    pub const BLINDS: u8 = 16;

    /// No mods.
    pub const NONE: RatingMods = RatingMods {
        legacy: 0,
        flags: 0,
        rate: 0.0,
        adjust: [f32::NAN; 4],
    };

    /// What of `mods` changes the rating. Does not allocate.
    pub fn of(mods: &ModSet) -> RatingMods {
        let mut out = RatingMods::NONE;
        out.legacy = mods.to_legacy() & RATING_BITS;
        for m in mods.mods() {
            match m {
                Mod::Classic(settings) => {
                    out.flags |= RatingMods::CLASSIC;
                    if !settings.no_slider_head_accuracy {
                        out.flags |= RatingMods::CLASSIC_HEAD_ACCURACY;
                    }
                }
                Mod::Traceable => out.flags |= RatingMods::TRACEABLE,
                Mod::Blinds => out.flags |= RatingMods::BLINDS,
                Mod::Hidden {
                    only_fade_approach_circles: true,
                } => out.flags |= RatingMods::HIDDEN_APPROACH_ONLY,
                Mod::DifficultyAdjust(da) => {
                    let value = |v: Option<f32>| v.unwrap_or(f32::NAN);
                    out.adjust = [
                        value(da.circle_size),
                        value(da.approach_rate),
                        value(da.overall_difficulty),
                        value(da.drain_rate),
                    ];
                }
                _ => {}
            }
        }
        let rate = mods.true_gameplay_rate();
        if rate != 1.0 {
            out.rate = rate;
        }
        out
    }

    /// The mods of a [`RatingMods::key`].
    pub fn from_key(key: [u64; 4]) -> RatingMods {
        let low = |v: u64| f32::from_bits(v as u32);
        let high = |v: u64| f32::from_bits((v >> 32) as u32);
        RatingMods {
            legacy: key[0] as u32,
            flags: (key[0] >> 32) as u8,
            rate: f64::from_bits(key[1]),
            adjust: [low(key[2]), high(key[2]), low(key[3]), high(key[3])],
        }
    }

    /// Whether these are no mods at all, so the nomod rating applies.
    pub fn is_none(&self) -> bool {
        self.key() == RatingMods::NONE.key()
    }

    /// The fields as plain bits: equal keys mean equal ratings. NaNs compare equal here.
    pub fn key(&self) -> [u64; 4] {
        let a = |i: usize| u64::from(self.adjust[i].to_bits());
        [
            u64::from(self.legacy) | (u64::from(self.flags) << 32),
            self.rate.to_bits(),
            a(0) | (a(1) << 32),
            a(2) | (a(3) << 32),
        ]
    }

    /// The mods as `rosu-pp` takes them, with the settings that change the rating.
    fn rosu(&self) -> rosu_pp::model::mods::GameMods {
        use rosu_pp::model::mods::rosu_mods::{
            GameMod, GameModIntermode, GameMode, GameModsIntermode,
        };

        let mut set = GameModsIntermode::from_bits(self.legacy);
        if self.flags & RatingMods::CLASSIC != 0 {
            set.insert(GameModIntermode::Classic);
        }
        if self.flags & RatingMods::TRACEABLE != 0 {
            set.insert(GameModIntermode::Traceable);
        }
        if self.flags & RatingMods::BLINDS != 0 {
            set.insert(GameModIntermode::Blinds);
        }
        let mut lazer = set.with_mode(GameMode::Osu);
        for m in lazer.iter_mut() {
            match m {
                GameMod::HiddenOsu(hidden) => {
                    hidden.only_fade_approach_circles =
                        Some(self.flags & RatingMods::HIDDEN_APPROACH_ONLY != 0);
                }
                GameMod::ClassicOsu(classic) => {
                    classic.no_slider_head_accuracy =
                        Some(self.flags & RatingMods::CLASSIC_HEAD_ACCURACY == 0);
                }
                _ => {}
            }
        }
        lazer.into()
    }
}

impl Default for RatingMods {
    fn default() -> RatingMods {
        RatingMods::NONE
    }
}

impl PartialEq for RatingMods {
    fn eq(&self, other: &RatingMods) -> bool {
        self.key() == other.key()
    }
}

impl Eq for RatingMods {}

/// Nomod star rating of the `.osu` file `bytes`. Maps `rosu-pp` flags as too suspicious to
/// calculate are an error, so a malicious file cannot stall the caller.
pub fn stars_from_bytes(bytes: &[u8]) -> io::Result<f32> {
    Ok(rating_from_bytes(bytes, &RatingMods::NONE)?.stars)
}

/// The star rating and SS performance of the `.osu` file `bytes` with `mods`, by lazer's
/// formula. Suspicious maps are an error, as in [`stars_from_bytes`].
pub fn rating_from_bytes(bytes: &[u8], mods: &RatingMods) -> io::Result<Rating> {
    let map = checked_map(bytes)?;
    let difficulty = rating_difficulty(mods, true);
    let attributes = difficulty.calculate(&map);
    let stars = attributes.stars();
    // No hit counts given: a full combo of 300s.
    let pp = rosu_pp::Performance::new(attributes)
        .difficulty(difficulty)
        .lazer(true)
        .calculate()
        .pp();
    Ok(Rating {
        stars: stars as f32,
        pp: pp as f32,
    })
}

fn checked_map(bytes: &[u8]) -> io::Result<rosu_pp::Beatmap> {
    let map = rosu_pp::Beatmap::from_bytes(bytes)?;
    map.check_suspicion()
        .map_err(|sus| io::Error::new(io::ErrorKind::InvalidData, format!("{sus:?}")))?;
    Ok(map)
}

fn rating_difficulty(mods: &RatingMods, lazer: bool) -> rosu_pp::Difficulty {
    let mut difficulty = rosu_pp::Difficulty::new().mods(mods.rosu()).lazer(lazer);
    if mods.rate > 0.0 {
        difficulty = difficulty.clock_rate(mods.rate);
    }
    let [cs, ar, od, hp] = mods.adjust;
    if !cs.is_nan() {
        difficulty = difficulty.cs(cs, false);
    }
    if !ar.is_nan() {
        difficulty = difficulty.ar(ar, false);
    }
    if !od.is_nan() {
        difficulty = difficulty.od(od, false);
    }
    if !hp.is_nan() {
        difficulty = difficulty.hp(hp, false);
    }
    difficulty
}

/// Performance of a passed osu!standard attempt of the original `.osu` `bytes`.
/// The calculator uses the profile's scoring model and the actual mod settings, combo and
/// judgement counts. Call on a worker, as with [`rating_from_bytes`].
pub fn performance_from_bytes(
    bytes: &[u8],
    mods: &ModSet,
    profile: RulesProfile,
    statistics: &Statistics,
) -> io::Result<PerformanceBreakdown> {
    use rosu_pp::osu::{Osu, OsuPerformance};

    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "beatmap file too large",
        ));
    }
    let map = checked_map(bytes)?;
    let lazer = profile == RulesProfile::Lazer;
    let difficulty = rating_difficulty(&RatingMods::of(mods), lazer);
    let attributes = difficulty
        .calculate_for_mode::<Osu>(&map)
        .map_err(io::Error::other)?;
    let n300 = statistics.count(HitResult::Great);
    let n100 = statistics.count(HitResult::Ok);
    let n50 = statistics.count(HitResult::Meh);
    let misses = statistics.count(HitResult::Miss);
    let performance = OsuPerformance::new(attributes.clone())
        .difficulty(difficulty.clone())
        .combo(statistics.max_combo)
        .n300(n300)
        .n100(n100)
        .n50(n50)
        .misses(misses)
        .large_tick_hits(statistics.count(HitResult::LargeTickHit))
        .small_tick_hits(statistics.count(HitResult::SmallTickHit))
        .slider_end_hits(statistics.count(HitResult::SliderTailHit));
    // The live score is normalized even under the stable rules profile. With no legacy
    // ScoreV1 total available, rosu-pp estimates slider breaks from the combo.
    let actual = performance.calculate().map_err(io::Error::other)?;
    let full_combo = OsuPerformance::new(attributes)
        .difficulty(difficulty)
        .n300(n300.saturating_add(misses))
        .n100(n100)
        .n50(n50)
        .misses(0)
        .calculate()
        .map_err(io::Error::other)?;
    let result = PerformanceBreakdown {
        stars: actual.stars(),
        total: actual.pp,
        aim: actual.pp_aim,
        speed: actual.pp_speed,
        accuracy: actual.pp_acc,
        flashlight: actual.pp_flashlight,
        full_combo: full_combo.pp,
    };
    if [
        result.stars,
        result.total,
        result.aim,
        result.speed,
        result.accuracy,
        result.flashlight,
        result.full_combo,
    ]
    .into_iter()
    .any(|value| !value.is_finite())
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "non-finite performance",
        ));
    }
    Ok(result)
}

/// The performance of a score at every object of a play: lazer's `TimedDifficultyAttributes`
/// with its calculator. Building one goes through the whole beatmap: on a worker only.
#[derive(Debug, Clone)]
pub struct TimedPerformance {
    /// The difficulty of the beatmap up to and with each object.
    attributes: Vec<rosu_pp::osu::OsuDifficultyAttributes>,
    difficulty: rosu_pp::Difficulty,
    lazer: bool,
    /// Slider heads are judged as large ticks (Classic's "no slider head accuracy").
    heads_are_ticks: bool,
}

impl TimedPerformance {
    /// The performance of plays of the original `.osu` `bytes`; `None` once `cancelled` says
    /// that nobody waits for it.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Difficulty/DifficultyCalculator.cs (CalculateTimed)
    pub fn new(
        bytes: &[u8],
        mods: &ModSet,
        profile: RulesProfile,
        cancelled: &dyn Fn() -> bool,
    ) -> io::Result<Option<TimedPerformance>> {
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "beatmap file too large",
            ));
        }
        let map = checked_map(bytes)?;
        let lazer = profile == RulesProfile::Lazer;
        let rated = RatingMods::of(mods);
        let difficulty = rating_difficulty(&rated, lazer);
        let gradual = rosu_pp::osu::OsuGradualDifficulty::new(difficulty.clone(), &map)
            .map_err(io::Error::other)?;
        let mut attributes = Vec::with_capacity(map.hit_objects.len());
        for a in gradual {
            if cancelled() {
                return Ok(None);
            }
            attributes.push(a);
        }
        Ok(Some(TimedPerformance {
            attributes,
            difficulty,
            lazer,
            heads_are_ticks: rated.flags & RatingMods::CLASSIC != 0
                && rated.flags & RatingMods::CLASSIC_HEAD_ACCURACY == 0,
        }))
    }

    /// The pp of the score `statistics` once the object at `index` has ended; `None` without
    /// objects or for a value that is not finite.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/PerformancePointsCounter.cs (onJudgementChanged)
    pub fn at(&self, index: usize, statistics: &Statistics) -> Option<f64> {
        let index = index.min(self.attributes.len().checked_sub(1)?);
        let count = |result| statistics.count(result);
        let judged = [
            HitResult::Great,
            HitResult::Ok,
            HitResult::Meh,
            HitResult::Miss,
        ]
        .map(count)
        .iter()
        .sum();
        let mut attributes = self.attributes[index].clone();
        // The calculator takes ticks that are not hit yet for missed ones; lazer has the count
        // of the missed.
        if self.lazer {
            attributes.n_large_ticks =
                count(HitResult::LargeTickHit) + count(HitResult::LargeTickMiss);
            // The calculator adds those heads itself.
            if self.heads_are_ticks {
                attributes.n_large_ticks = attributes
                    .n_large_ticks
                    .saturating_sub(attributes.n_sliders);
            }
        }
        let pp = rosu_pp::osu::OsuPerformance::new(attributes)
            .difficulty(self.difficulty.clone())
            // And objects without a judgement for 300s: after a fail none count.
            .passed_objects(judged)
            .combo(statistics.max_combo)
            .n300(statistics.count(HitResult::Great))
            .n100(statistics.count(HitResult::Ok))
            .n50(statistics.count(HitResult::Meh))
            .misses(statistics.count(HitResult::Miss))
            .large_tick_hits(statistics.count(HitResult::LargeTickHit))
            .small_tick_hits(statistics.count(HitResult::SmallTickHit))
            .slider_end_hits(statistics.count(HitResult::SliderTailHit))
            .calculate()
            .ok()?
            .pp;
        pp.is_finite().then_some(pp)
    }
}

/// The largest `.osu` file rated; a bigger one counts as not computable (ADR-0135).
pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// Nomod star rating of the `.osu` file at `path`; a file over [`MAX_FILE_BYTES`] is an
/// error.
pub fn stars_from_path(path: &Path) -> io::Result<f32> {
    Ok(rating_from_path(path, &RatingMods::NONE)?.stars)
}

/// The star rating and SS performance of the `.osu` file at `path` with `mods`; a file
/// over [`MAX_FILE_BYTES`] is an error.
pub fn rating_from_path(path: &Path, mods: &RatingMods) -> io::Result<Rating> {
    let file = std::fs::File::open(path)?;
    if file.metadata()?.len() > MAX_FILE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "beatmap file too large",
        ));
    }
    let mut bytes = Vec::new();
    // The limit holds even if the file grows while it is read.
    io::Read::read_to_end(&mut io::Read::take(file, MAX_FILE_BYTES + 1), &mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "beatmap file too large",
        ));
    }
    rating_from_bytes(&bytes, mods)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timed_performance_holds_through_a_slider_and_after_a_fail() {
        let map: &[u8] = include_bytes!("../tests/data/slider-samples.osu");
        let timed = TimedPerformance::new(map, &ModSet::default(), RulesProfile::Lazer, &|| false)
            .unwrap()
            .unwrap();
        let mut statistics = Statistics::default();
        for _ in 0..3 {
            statistics.apply(HitResult::Great);
        }
        let before = timed.at(2, &statistics).unwrap();
        // The head and a tick of the next slider: nothing is missed, so nothing is lost.
        let mut inside = statistics;
        inside.apply(HitResult::LargeTickHit);
        inside.apply(HitResult::LargeTickHit);
        assert!(timed.at(2, &inside).unwrap() >= before - 1e-9);
        let mut missed = statistics;
        missed.apply(HitResult::LargeTickMiss);
        assert!(timed.at(2, &missed).unwrap() <= before);
        // Objects that pass without counting are not taken for hits: more of them than
        // judgements give no more than as many hits would.
        let last = timed.attributes.len() - 1;
        let mut hit = statistics;
        for _ in 3..=last {
            hit.apply(HitResult::Great);
        }
        assert!(timed.at(last, &statistics).unwrap() <= timed.at(last, &hit).unwrap());
        // Nobody waits: nothing is calculated.
        let cancelled =
            TimedPerformance::new(map, &ModSet::default(), RulesProfile::Lazer, &|| true);
        assert!(cancelled.unwrap().is_none());
    }

    #[test]
    fn the_heads_classic_counts_as_ticks_are_not_taken_for_missed_ones() {
        use crate::mods::ClassicSettings;
        let map: &[u8] = include_bytes!("../tests/data/slider-samples.osu");
        let mods = ModSet::new(vec![Mod::Classic(ClassicSettings::default())]).unwrap();
        let timed = TimedPerformance::new(map, &mods, RulesProfile::Lazer, &|| false)
            .unwrap()
            .unwrap();
        let last = timed.attributes.len() - 1;
        let attributes = timed.attributes[last].clone();
        assert!(attributes.n_sliders > 0);
        let mut perfect = Statistics::default();
        let heads_and_ticks = attributes.n_sliders + attributes.n_large_ticks;
        for (result, count) in [
            (HitResult::Great, last as u32 + 1),
            (HitResult::LargeTickHit, heads_and_ticks),
            (HitResult::SmallTickHit, attributes.n_sliders),
        ] {
            for _ in 0..count {
                perfect.apply(result);
            }
        }
        perfect.max_combo = attributes.max_combo;
        let full = rosu_pp::osu::OsuPerformance::new(attributes)
            .difficulty(timed.difficulty.clone())
            .calculate()
            .unwrap();
        let shown = timed.at(last, &perfect).unwrap();
        assert!((shown - full.pp).abs() < 1e-6, "{shown} vs {}", full.pp);
    }

    const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/");

    #[test]
    fn matches_rosu_pp_directly() {
        let path = format!("{DATA}hitobject-combo-offset.osu");
        let map = rosu_pp::Beatmap::from_path(&path).unwrap();
        let expected = rosu_pp::Difficulty::new().calculate(&map).stars();
        let got = f64::from(stars_from_path(Path::new(&path)).unwrap());
        assert!((got - expected).abs() < 1e-4, "{got} vs {expected}");
        assert!(got > 0.0);
    }

    #[test]
    fn rating_matches_rosu_pp_with_mods() {
        let path = format!("{DATA}hitobject-combo-offset.osu");
        let map = rosu_pp::Beatmap::from_path(&path).unwrap();
        let bits = 8 | 64; // HD | DT;
        let attrs = rosu_pp::Difficulty::new()
            .mods(bits)
            .lazer(true)
            .calculate(&map);
        let pp = rosu_pp::Performance::new(attrs.clone())
            .mods(bits)
            .lazer(true)
            .calculate()
            .pp();
        let mods = ModSet::from_legacy(bits);
        let got = rating_from_path(Path::new(&path), &RatingMods::of(&mods)).unwrap();
        assert!((f64::from(got.stars) - attrs.stars()).abs() < 1e-4);
        assert!((f64::from(got.pp) - pp).abs() < 1e-2, "{} vs {pp}", got.pp);
        let nomod = rating_from_path(Path::new(&path), &RatingMods::NONE).unwrap();
        assert!(got.stars > nomod.stars && got.pp > nomod.pp && nomod.pp > 0.0);
    }

    #[test]
    fn performance_uses_actual_counts_combo_mods_and_profile() {
        use rosu_pp::osu::{Osu, OsuPerformance};

        let bytes = b"osu file format v14\n[General]\nMode: 0\n[Difficulty]\nOverallDifficulty:7\nApproachRate:8\n[HitObjects]\n128,192,1000,1,0\n256,192,1200,1,0\n384,192,1400,1,0\n";
        let map = rosu_pp::Beatmap::from_bytes(bytes).unwrap();
        let mods = ModSet::from_legacy(64);
        let mut stats = Statistics::default();
        stats.counts[HitResult::Great.index()] = 1;
        stats.counts[HitResult::Ok.index()] = 1;
        stats.counts[HitResult::Miss.index()] = 1;
        stats.max_combo = 2;
        for profile in [RulesProfile::Lazer, RulesProfile::Stable] {
            let lazer = profile == RulesProfile::Lazer;
            let difficulty = rosu_pp::Difficulty::new()
                .mods(64u32)
                .lazer(lazer)
                .clock_rate(1.5);
            let attrs = difficulty.calculate_for_mode::<Osu>(&map).unwrap();
            let perf = OsuPerformance::new(attrs)
                .difficulty(difficulty)
                .combo(2)
                .n300(1)
                .n100(1)
                .n50(0)
                .misses(1);
            let expected = perf.calculate().unwrap();
            let actual = performance_from_bytes(bytes, &mods, profile, &stats).unwrap();
            assert!((actual.total - expected.pp).abs() < 1e-8);
            assert!((actual.aim - expected.pp_aim).abs() < 1e-8);
            assert!((actual.speed - expected.pp_speed).abs() < 1e-8);
            assert!((actual.accuracy - expected.pp_acc).abs() < 1e-8);
            assert!(actual.full_combo > actual.total);
        }
    }

    #[test]
    fn rating_mods_keep_what_changes_the_rating() {
        assert!(RatingMods::of(&ModSet::default()).is_none());
        let dt = RatingMods::of(&ModSet::from_legacy(64));
        assert!(!dt.is_none());
        assert_eq!(dt.rate, 1.5);
        let classic = RatingMods::of(&ModSet::new(vec![Mod::from_acronym("CL")]).unwrap());
        assert!(classic.flags & RatingMods::CLASSIC != 0 && !classic.is_none());
        let mut da = Mod::from_acronym("DA");
        if let Mod::DifficultyAdjust(settings) = &mut da {
            settings.approach_rate = Some(9.5);
        }
        let da = RatingMods::of(&ModSet::new(vec![da]).unwrap());
        assert_eq!(da.adjust[1], 9.5);
        assert!(da.adjust[0].is_nan());
        assert_ne!(da.key(), RatingMods::NONE.key());
        assert_eq!(RatingMods::from_key(da.key()).key(), da.key());
        let both = RatingMods::of(
            &ModSet::new(vec![Mod::from_acronym("CL"), Mod::from_acronym("HR")]).unwrap(),
        );
        assert_eq!(RatingMods::from_key(both.key()), both);
    }

    #[test]
    fn settings_without_a_stable_bit_change_the_rating() {
        let path = format!("{DATA}hitobject-combo-offset.osu");
        let rate = |mods: Vec<Mod>| {
            let mods = RatingMods::of(&ModSet::new(mods).unwrap());
            rating_from_path(Path::new(&path), &mods).unwrap()
        };
        let nomod = rate(Vec::new());
        // Traceable has no stable bit; rosu-pp gives it a bonus.
        let traceable = rate(vec![Mod::Traceable]);
        assert_ne!(traceable.pp, nomod.pp);
        // Blinds has none either; it raises the performance, not the stars.
        let blinds = rate(vec![Mod::Blinds]);
        assert!(blinds.pp > nomod.pp, "{} {}", blinds.pp, nomod.pp);
        assert_eq!(blinds.stars, nomod.stars);
        let hidden = |approach_only| Mod::Hidden {
            only_fade_approach_circles: approach_only,
        };
        assert_ne!(rate(vec![hidden(true)]).pp, rate(vec![hidden(false)]).pp);
        let mods = RatingMods::of(&ModSet::new(vec![hidden(true)]).unwrap());
        assert_ne!(
            mods.key(),
            RatingMods::of(&ModSet::new(vec![hidden(false)]).unwrap()).key()
        );
        // Bits that change nothing do not leave the nomod rating.
        assert!(RatingMods::of(&ModSet::new(vec![Mod::from_acronym("SD")]).unwrap()).is_none());
    }

    #[test]
    fn difficulty_overrides_change_the_rating() {
        let path = format!("{DATA}hitobject-combo-offset.osu");
        let mut mods = RatingMods::NONE;
        mods.adjust = [7.0, 10.0, 10.0, f32::NAN];
        let high = rating_from_path(Path::new(&path), &mods).unwrap();
        let nomod = rating_from_path(Path::new(&path), &RatingMods::NONE).unwrap();
        // The map has no [Difficulty] section: every value is 5.
        assert!(
            high.stars > nomod.stars && high.pp > nomod.pp,
            "{high:?} vs {nomod:?}"
        );
    }

    #[test]
    fn oversized_files_are_not_rated() {
        let path = std::env::temp_dir().join(format!("slam-stars-big-{}.osu", std::process::id()));
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(MAX_FILE_BYTES + 1).unwrap();
        drop(file);
        let err = stars_from_path(&path).unwrap_err();
        let _ = std::fs::remove_file(&path);
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn garbage_gives_no_nan() {
        if let Ok(stars) = stars_from_bytes(b"not a beatmap") {
            assert!(stars.is_finite());
        }
    }

    #[test]
    fn version_matches_manifest() {
        let manifest = include_str!("../../../Cargo.toml");
        let pinned = CALCULATOR_VERSION.strip_prefix("rosu-pp ").unwrap();
        assert!(manifest.contains(&format!("rosu-pp = \"={pinned}\"")));
    }
}
