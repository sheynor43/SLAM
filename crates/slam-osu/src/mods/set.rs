//! [`ModSet`]: the mods of a play, read from a score block, a stable bitmask or a replay.

use super::*;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Beatmaps/Legacy/LegacyMods.cs
/// Bits of stable's mods bitmask that lazer converts for osu!standard.
pub(super) mod legacy {
    pub const NO_FAIL: u32 = 1;
    pub const EASY: u32 = 1 << 1;
    pub const TOUCH_DEVICE: u32 = 1 << 2;
    pub const HIDDEN: u32 = 1 << 3;
    pub const HARD_ROCK: u32 = 1 << 4;
    pub const SUDDEN_DEATH: u32 = 1 << 5;
    pub const DOUBLE_TIME: u32 = 1 << 6;
    pub const RELAX: u32 = 1 << 7;
    pub const HALF_TIME: u32 = 1 << 8;
    pub const NIGHTCORE: u32 = 1 << 9;
    pub const FLASHLIGHT: u32 = 1 << 10;
    pub const AUTOPLAY: u32 = 1 << 11;
    pub const SPUN_OUT: u32 = 1 << 12;
    pub const AUTOPILOT: u32 = 1 << 13;
    pub const PERFECT: u32 = 1 << 14;
    pub const CINEMA: u32 = 1 << 22;
    pub const TARGET: u32 = 1 << 23;
    pub const SCORE_V2: u32 = 1 << 29;
}

/// The mods of a play, in order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ModSet {
    pub(super) mods: Vec<Mod>,
}

impl ModSet {
    /// A set of the given mods; each acronym may appear once (in any letter case).
    pub fn new(mods: Vec<Mod>) -> Result<ModSet, ModError> {
        for (i, m) in mods.iter().enumerate() {
            let same = |other: &Mod| other.acronym().eq_ignore_ascii_case(m.acronym());
            if mods[..i].iter().any(same) {
                return Err(ModError::Duplicate(m.acronym().to_owned()));
            }
        }
        Ok(ModSet { mods })
    }

    /// The mods of a lazer score block, in order.
    pub fn from_api(mods: &[ApiMod]) -> Result<ModSet, ModError> {
        ModSet::new(mods.iter().map(Mod::from_api).collect())
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/OsuRuleset.cs (ConvertFromLegacyMods)
    /// The mods of stable's bitmask, in lazer's order. Nightcore implies Double Time and
    /// Perfect implies Sudden Death, as in stable; bits lazer does not convert for
    /// osu!standard (keys, Fade In, Random, Mirror, ...) are ignored.
    pub fn from_legacy(mask: u32) -> ModSet {
        use legacy::*;
        let has = |bit: u32| mask & bit != 0;
        let mut mods = Vec::new();
        let mut add = |acronym: &str| mods.push(Mod::from_acronym(acronym));

        if has(NIGHTCORE) {
            add("NC");
        } else if has(DOUBLE_TIME) {
            add("DT");
        }
        if has(PERFECT) {
            add("PF");
        } else if has(SUDDEN_DEATH) {
            add("SD");
        }
        if has(AUTOPILOT) {
            add("AP");
        }
        if has(CINEMA) {
            add("CN");
        } else if has(AUTOPLAY) {
            add("AT");
        }
        let rest = [
            (EASY, "EZ"),
            (FLASHLIGHT, "FL"),
            (HALF_TIME, "HT"),
            (HARD_ROCK, "HR"),
            (HIDDEN, "HD"),
            (NO_FAIL, "NF"),
            (RELAX, "RX"),
            (SPUN_OUT, "SO"),
            (TARGET, "TP"),
            (TOUCH_DEVICE, "TD"),
            (SCORE_V2, "SV2"),
        ];
        for (bit, acronym) in rest {
            if has(bit) {
                add(acronym);
            }
        }
        ModSet { mods }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Ruleset.cs (ConvertToLegacyMods)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/OsuRuleset.cs (ConvertToLegacyMods)
    /// Stable's bitmask of the set, as lazer writes it into a replay. Nightcore adds Double
    /// Time, Perfect adds Sudden Death and Cinema adds Autoplay; mods without a bit (Classic,
    /// Daycore, Traceable, ...) add nothing, and rate mods give their bit at any speed.
    pub fn to_legacy(&self) -> u32 {
        use legacy::*;
        self.mods
            .iter()
            .map(|m| match m.acronym() {
                "NF" => NO_FAIL,
                "EZ" => EASY,
                "HD" => HIDDEN,
                "HR" => HARD_ROCK,
                "PF" => PERFECT | SUDDEN_DEATH,
                "SD" => SUDDEN_DEATH,
                "NC" => NIGHTCORE | DOUBLE_TIME,
                "DT" => DOUBLE_TIME,
                "RX" => RELAX,
                "HT" => HALF_TIME,
                "FL" => FLASHLIGHT,
                "CN" => CINEMA | AUTOPLAY,
                "AT" => AUTOPLAY,
                "SV2" => SCORE_V2,
                "AP" => AUTOPILOT,
                "SO" => SPUN_OUT,
                "TP" => TARGET,
                "TD" => TOUCH_DEVICE,
                _ => 0,
            })
            .fold(0, |mask, bit| mask | bit)
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Scoring/Legacy/LegacyScoreDecoder.cs (Parse)
    /// The mods of a replay from its parts: the score block's mods when it has a non-empty
    /// block, otherwise the bitmask, plus Classic for versions before lazer. The version is
    /// not checked against the block: the `.osr` decoder reads a block only from versions that
    /// have one.
    pub fn from_replay_parts(
        version: i32,
        legacy_mask: u32,
        score_info: Option<&ScoreInfo>,
    ) -> Result<ModSet, ModError> {
        if let Some(info) = score_info {
            return ModSet::from_api(&info.mods);
        }
        let mut set = ModSet::from_legacy(legacy_mask);
        if version < FIRST_LAZER_VERSION {
            set.mods.push(Mod::Classic(ClassicSettings::default()));
        }
        Ok(set)
    }

    /// The mods of a decoded replay, see [`ModSet::from_replay_parts`].
    pub fn from_replay(replay: &Replay) -> Result<ModSet, ModError> {
        let info = replay.score_info()?;
        ModSet::from_replay_parts(replay.version, replay.mods, info.as_ref())
    }

    /// The playable beatmap of a decoded `.osu` file with these mods applied, see
    /// [`Beatmap::from_file_with_mods`]. Mods may keep state from their beatmap hooks and
    /// [`perform_fail`](Self::perform_fail), so each play (and each retry) takes a fresh clone
    /// of the selected set, as lazer deep-clones the mods for every `Player`.
    pub fn playable_beatmap(&mut self, file: osu_file::Beatmap) -> Result<Beatmap, BeatmapError> {
        Beatmap::from_file_with_mods(file, &mut self.mods)
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Utils/ModUtils.cs (CheckCompatibleSet)
    /// Whether lazer allows these mods together: no mod lists another of the set as
    /// incompatible. Duplicates are already refused by [`ModSet::new`]. The error names the
    /// first offending pair in set order.
    pub fn check_compatible(&self) -> Result<(), ModError> {
        for (i, m) in self.mods.iter().enumerate() {
            for (j, other) in self.mods.iter().enumerate() {
                if i != j && m.lists_incompatible(other) {
                    return Err(ModError::Incompatible(
                        m.acronym().to_owned(),
                        other.acronym().to_owned(),
                    ));
                }
            }
        }
        Ok(())
    }

    /// The mods in order.
    pub fn mods(&self) -> &[Mod] {
        &self.mods
    }

    /// The mod with the given acronym.
    pub fn get(&self, acronym: &str) -> Option<&Mod> {
        self.mods.iter().find(|m| m.acronym() == acronym)
    }

    /// Whether SLAM implements every mod of the set.
    pub fn is_supported(&self) -> bool {
        self.mods.iter().all(Mod::is_supported)
    }

    /// Whether the set has an automation mod (Autoplay, Cinema, Relax, Autopilot): the game
    /// makes part of the input, so a recorded replay cannot be judged from its frames alone
    /// (ADR-0153).
    pub fn has_automation(&self) -> bool {
        self.mods
            .iter()
            .any(|m| matches!(m, Mod::Autoplay | Mod::Cinema | Mod::Relax | Mod::Autopilot))
    }

    /// Whether the game plays the whole beatmap by itself: Autoplay, or Cinema, which is
    /// Autoplay with the playfield hidden.
    pub fn is_autoplay(&self) -> bool {
        self.mods
            .iter()
            .any(|m| matches!(m, Mod::Autoplay | Mod::Cinema))
    }

    /// Whether the set has Cinema: the playfield and the HUD are hidden.
    pub fn is_cinema(&self) -> bool {
        self.mods.iter().any(|m| matches!(m, Mod::Cinema))
    }

    /// The lazer `APIMod`s of the set.
    pub fn to_api(&self) -> Vec<ApiMod> {
        self.mods.iter().map(Mod::to_api).collect()
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Utils/ModUtils.cs (CalculateRateWithMods)
    /// The combined speed change: rates multiplied in mod order, starting from 1.
    pub fn rate(&self) -> RateChange {
        let mut rate = RateChange {
            rate: 1.0,
            frequency: 1.0,
        };
        for change in self.mods.iter().filter_map(GameplayMod::rate) {
            rate.rate *= change.rate;
            rate.frequency *= change.frequency;
        }
        rate
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/GameplayClockExtensions.cs (GetTrueGameplayRate)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModNightcore.cs (ApplyToTrack)
    /// The gameplay rate at full playback speed, as lazer's gameplay clock reports it: the
    /// product of the track's frequency adjustments times the product of its tempo adjustments.
    /// It equals [`ModSet::rate`] but for rounding, which this reproduces.
    pub fn true_gameplay_rate(&self) -> f64 {
        self.gameplay_rate_of(GameplayMod::rate)
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModTimeRamp.cs (ModTimeRamp, ApplyToTrack)
    /// The track's speed change in the song select's preview: Wind Up and Wind Down play
    /// their final rate there (lazer applies the ramp at infinity for the preview).
    pub fn preview_rate(&self) -> RateChange {
        let mut rate = RateChange {
            rate: 1.0,
            frequency: 1.0,
        };
        let changes = self.mods.iter().filter_map(|m| match m {
            Mod::WindUp(r) | Mod::WindDown(r) => Some(r.change_at(r.final_rate)),
            _ => m.rate(),
        });
        for change in changes {
            rate.rate *= change.rate;
            rate.frequency *= change.frequency;
        }
        rate
    }

    /// The mod whose speed changes during the play, if the set has one: Wind Up, Wind Down
    /// or Adaptive Speed, which exclude each other.
    pub fn varying_speed(&self) -> Option<&Mod> {
        self.mods
            .iter()
            .find(|m| matches!(m, Mod::WindUp(_) | Mod::WindDown(_) | Mod::AdaptiveSpeed(_)))
    }

    fn gameplay_rate_of(&self, rate: impl Fn(&Mod) -> Option<RateChange>) -> f64 {
        let mut frequency = 1.0;
        let mut tempo = 1.0;
        for change in self.mods.iter().filter_map(rate) {
            frequency *= change.frequency;
            // Each mod's tempo adjustment is the speed over its frequency adjustment: the speed
            // for Double Time without pitch, 1 with it, the speed over the default for
            // Nightcore and Daycore.
            tempo *= change.rate / change.frequency;
        }
        // The clock runs forwards: the sign of its rate is 1.
        1.0 * frequency * tempo
    }

    /// Clears the state a play leaves in the mods (Easy's used lives), as lazer's deep clone
    /// for a new `Player` copies only the settings.
    pub fn reset_play_state(&mut self) {
        for m in &mut self.mods {
            if let Mod::Easy { lives_used, .. } = m {
                *lives_used = 0;
            }
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (CheckModsAllowFailure)
    /// Asks the mods in order whether the player fails; stops at the first that prevents it,
    /// so later mods keep their state (lazer's `All(m => m.PerformFail())`). Mods may change
    /// the current `health`.
    pub fn perform_fail(&mut self, health: &mut f64) -> bool {
        self.mods.iter_mut().all(|m| m.perform_fail(health))
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Scoring/HealthProcessor.cs (meetsAnyFailCondition)
    /// Whether any mod's [fail condition](GameplayMod::fail_condition) is met by `judgement`.
    pub fn meets_fail_condition(&self, judgement: &Judgement, target: Target) -> bool {
        self.mods
            .iter()
            .any(|m| m.fail_condition(judgement, target))
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModAccuracyChallenge.cs (ApplyToScoreProcessor)
    /// Whether a mod fails the play at the score processor's accuracy and maximum accuracy
    /// (Accuracy Challenge); check after each judgement the score processor applies.
    pub fn fails_on_accuracy(&self, accuracy: f64, maximum_accuracy: f64) -> bool {
        self.mods.iter().any(|m| match m {
            Mod::AccuracyChallenge(a) => a.fails(accuracy, maximum_accuracy),
            _ => false,
        })
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (PerformFail)
    /// Whether a failed play restarts the beatmap: any mod asks for it.
    pub fn restart_on_fail(&self) -> bool {
        self.mods.iter().any(GameplayMod::restart_on_fail)
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Scoring/ScoreMultiplierCalculator.cs (CalculateFor)
    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Scoring/OsuScoreMultiplierCalculatorV2.cs
    /// The score multiplier of the set. The V2 table first takes its combinations in its own
    /// order, each of two mods neither of which an earlier one took; the remaining mods then
    /// multiply their own multipliers. Combinations with mods SLAM does not implement are
    /// left out, so the result is lazer's only for a [`supported`](Self::is_supported) set.
    pub fn score_multiplier(&self, context: &MultiplierContext<'_>) -> f64 {
        use multiplier::hidden_v2;
        let position = |f: fn(&Mod) -> bool| self.mods.iter().position(f);
        let hidden = |m: &Mod| matches!(m, Mod::Hidden { .. });
        let mut taken = 0u64;
        let mut result = 1.0;
        if context.version == MultiplierVersion::V2 {
            // `hiddenMultiplier(hidden, otherModsProvideTimingInfo: true)` times the other's.
            let with_timing = |h: &Mod, other: &Mod| {
                let Mod::Hidden {
                    only_fade_approach_circles,
                } = h
                else {
                    return 1.0;
                };
                let other = match other {
                    Mod::Deflate { start_scale } => fun::deflate_multiplier(*start_scale),
                    _ => 1.0,
                };
                hidden_v2(*only_fade_approach_circles, true) * other
            };
            type Combination = (fn(&Mod) -> bool, fn(&Mod) -> bool);
            let combinations: [Combination; 8] = [
                (hidden, |m| matches!(m, Mod::Blinds)),
                (hidden, |m| matches!(m, Mod::Wiggle { .. })),
                (hidden, |m| matches!(m, Mod::Grow { .. })),
                (hidden, |m| matches!(m, Mod::Deflate { .. })),
                (hidden, |m| matches!(m, Mod::Repel { .. })),
                (hidden, |m| matches!(m, Mod::Depth { .. })),
                (
                    |m| matches!(m, Mod::Traceable),
                    |m| matches!(m, Mod::Blinds),
                ),
                (
                    |m| matches!(m, Mod::Flashlight(_)),
                    |m| matches!(m, Mod::FreezeFrame),
                ),
            ];
            for (n, (first, second)) in combinations.into_iter().enumerate() {
                // A set longer than the mask (only a score block brings one) keeps the rest single.
                let (Some(a), Some(b)) = (position(first), position(second)) else {
                    continue;
                };
                if a >= 64 || b >= 64 {
                    continue;
                }
                if taken >> a & 1 != 0 || taken >> b & 1 != 0 {
                    continue;
                }
                taken |= 1 << a | 1 << b;
                result *= match n {
                    0 | 6 => BLINDS_V2,
                    // `1 + (flashlightMultiplier(flashlight) - 1) / 2`.
                    7 => match &self.mods[a] {
                        Mod::Flashlight(f) => 1.0 + (f.multiplier_v2() - 1.0) / 2.0,
                        _ => 1.0,
                    },
                    _ => with_timing(&self.mods[a], &self.mods[b]),
                };
            }
        }
        for (i, m) in self.mods.iter().enumerate() {
            if i >= 64 || taken >> i & 1 == 0 {
                result *= m.score_multiplier(context);
            }
        }
        result
    }
}
