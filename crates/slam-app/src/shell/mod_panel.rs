//! The mod select panel's tiles as the selection makes them (ADR-0242): which tiles the
//! selection rules out, which have settings and keys, what the mods do to the selected
//! beatmap, the random mods, and the tiles measured for the panel's columns.

use std::sync::Arc;

use slam_osu::Difficulty;
use slam_osu::mods::{GameplayMod as _, Mod, ModSet, SettingState};
use slam_ui::song_select::mod_select::{HOTKEY_COLUMNS, MAX_COLUMNS, has_hotkey_column};
use slam_ui::song_select::{ModEffect, ModSelect, ScoreMods, TileFlags};

use super::{CLASSIC_MOD_HOTKEYS, MOD_HOTKEY_ROWS, ShellState, language};
use crate::settings::model::ModHotkeyStyle;

/// The columns random mods are picked from: reduction, increase and conversion.
const RANDOM_COLUMNS: [usize; 3] = [0, 1, 3];

/// The most mods [`ShellState::random_mods`] picks.
const RANDOM_MOST: u64 = 3;

/// How many times a random set the same as the selection is picked again.
const RANDOM_TRIES: usize = 8;

/// The letter of a key by its USB scancode (A is 4), if it is a letter.
fn letter(scancode: u16) -> Option<char> {
    (4..=29)
        .contains(&scancode)
        .then(|| char::from(b'A' + (scancode - 4) as u8))
}

/// The key a tile's mod toggles with, as its corner shows it.
fn hotkey_of(style: ModHotkeyStyle, column: usize, index: usize, acronym: &str) -> Option<char> {
    if !has_hotkey_column(column) {
        return None;
    }
    match style {
        // Lazer's keys by place belong to the first page's first columns.
        ModHotkeyStyle::Sequential if column < HOTKEY_COLUMNS => {
            letter(*MOD_HOTKEY_ROWS[column].get(index)?)
        }
        ModHotkeyStyle::Sequential => None,
        ModHotkeyStyle::Classic => CLASSIC_MOD_HOTKEYS
            .iter()
            .find(|(_, mods)| mods.contains(&acronym))
            .and_then(|(code, _)| letter(*code)),
    }
}

/// Tells every tile of `panel` which of the `selected` mods rule it out, whether its mod
/// (as in `templates`, by column and tile) has settings, and its key in `style`. Does not
/// allocate.
pub(crate) fn sync_tiles(
    panel: &mut ModSelect,
    templates: &[Vec<Mod>],
    selected: &ModSet,
    style: ModHotkeyStyle,
) {
    let columns = *panel.columns();
    for (c, acronyms) in columns.iter().enumerate().take(MAX_COLUMNS) {
        for (i, acronym) in acronyms.iter().enumerate() {
            let Some(template) = templates.get(c).and_then(|m| m.get(i)) else {
                continue;
            };
            let mut blockers: TileFlags = [0; MAX_COLUMNS];
            for (c2, others) in columns.iter().enumerate().take(MAX_COLUMNS) {
                for (i2, other) in others.iter().enumerate() {
                    if (c2, i2) == (c, i) {
                        continue;
                    }
                    if let Some(on) = selected.get(other)
                        && template.conflicts_with(on)
                    {
                        blockers[c2] |= 1 << i2;
                    }
                }
            }
            panel.set_blockers(c, i, blockers);
            panel.set_configurable(c, i, !template.setting_infos().is_empty());
            panel.set_hotkey(c, i, hotkey_of(style, c, i, acronym));
        }
    }
}

/// The next number of the xorshift `rng`.
fn next(rng: &mut u64) -> u64 {
    *rng ^= *rng << 13;
    *rng ^= *rng >> 7;
    *rng ^= *rng << 17;
    *rng
}

impl ShellState {
    /// Tells every tile which active tiles rule it out, whether its mod has settings and
    /// its key. Does not allocate.
    pub(super) fn sync_mod_tiles(&mut self) {
        let style = self.live_settings().song_select.mod_hotkeys;
        sync_tiles(
            self.song_select.mods_mut(),
            &self.mod_templates,
            &self.selected_mods,
            style,
        );
    }

    /// Tells the panel what the selected mods do to the selected difficulty `at`: its
    /// difficulty `base` and with the mods `shown`, its stars, BPM and length. Does not
    /// allocate.
    pub(super) fn sync_mod_effect(
        &mut self,
        at: (usize, usize),
        base: Difficulty,
        shown: Difficulty,
        statistics: Option<&slam_osu::statistics::BeatmapStatistics>,
    ) {
        let row = self
            .song_select
            .list()
            .sets
            .get(at.0)
            .and_then(|set| set.difficulties.get(at.1));
        let stars = row.and_then(|r| r.stars).map_or(f64::NAN, f64::from);
        let nomod = row
            .and_then(|r| r.nomod_stars.or(r.stars))
            .map_or(f64::NAN, f64::from);
        let rate = self.selected_mods.rate().rate;
        let pair = |before: f32, after: f32| [f64::from(before), f64::from(after)];
        let (bpm, length_ms) = statistics.map_or(([f64::NAN; 2], [f64::NAN; 2]), |s| {
            (
                [s.bpm_most_common, s.bpm_most_common * rate],
                [s.length, s.length / rate],
            )
        });
        self.song_select.mods_mut().set_effect(ModEffect {
            shown: true,
            stars: [nomod, stars],
            approach_rate: pair(base.approach_rate, shown.approach_rate),
            overall_difficulty: pair(base.overall_difficulty, shown.overall_difficulty),
            circle_size: pair(base.circle_size, shown.circle_size),
            drain_rate: pair(base.drain_rate, shown.drain_rate),
            bpm,
            length_ms,
        });
    }

    /// «Random mods»: a random set of one to three mods that go together, from the
    /// reduction, increase and conversion columns, with their default settings; mods that
    /// need configuring are left out. Not while a play loads.
    pub(super) fn random_mods(&mut self) {
        if self.loading {
            return;
        }
        // The tiles the search shows, of the reduction, increase and conversion columns.
        let visible = self.song_select.mods().visible();
        let all: Vec<&Mod> = RANDOM_COLUMNS
            .iter()
            .filter_map(|&c| Some((c, self.mod_templates.get(c)?)))
            .flat_map(|(c, mods)| {
                mods.iter()
                    .enumerate()
                    .filter(move |(i, _)| visible[c] >> i & 1 != 0)
                    .map(|(_, m)| m)
            })
            .filter(|m| !m.requires_configuration())
            .collect();
        let rng = &mut self.rng;
        let current = &self.selected_mods;
        let mut picked: Vec<Mod> = Vec::with_capacity(RANDOM_MOST as usize);
        // A set that is the selection already is picked again, a few times at most.
        for _ in 0..RANDOM_TRIES {
            let mut candidates = all.clone();
            let wanted = 1 + next(rng) % RANDOM_MOST;
            picked.clear();
            while (picked.len() as u64) < wanted && !candidates.is_empty() {
                let pick = (next(rng) % candidates.len() as u64) as usize;
                let m = candidates.swap_remove(pick);
                if !picked.iter().any(|b| b.conflicts_with(m)) {
                    picked.push(m.clone());
                }
            }
            let same = picked.len() == current.mods().len()
                && picked.iter().all(|m| current.get(m.acronym()).is_some());
            if !same {
                break;
            }
        }
        if picked.is_empty() {
            return;
        }
        self.selected_mods.apply_selection(&picked);
        self.sync_mod_flags();
    }

    /// Selects the mods of a listed score (the score menu's "use mods"), the speed it was
    /// played at included: the only setting a record keeps. Not while a play loads.
    pub(super) fn use_score_mods(&mut self, mods: ScoreMods, rate: Option<f32>) {
        if self.loading {
            return;
        }
        self.mod_buffer.clear();
        for acronym in mods.iter() {
            let found = self
                .mod_templates
                .iter()
                .flatten()
                .find(|m| slam_osu::GameplayMod::acronym(*m) == acronym);
            self.mod_buffer.extend(found.cloned());
        }
        self.selected_mods.apply_selection(&self.mod_buffer);
        if let Some(rate) = rate.filter(|r| (r - 1.0).abs() > 0.001) {
            // To the two decimals the settings step by.
            let rate = (f64::from(rate) * 100.0).round() / 100.0;
            for acronym in ["DT", "NC", "HT", "DC"] {
                if self.selected_mods.get(acronym).is_some() {
                    self.selected_mods.set_setting_state(
                        acronym,
                        "speed_change",
                        SettingState::Number(Some(rate)),
                        &mut self.slider_bounds,
                    );
                }
            }
        }
        self.sync_mod_flags();
    }

    /// Measures the panel's tiles (their texts' lines) when the scale or the language
    /// changed, and gives the search the localized mod names. Allocates then.
    pub(super) fn refit_mod_panel(&mut self) {
        let (Some(fonts), Some(localizer)) = (&self.fonts, &self.localizer) else {
            return;
        };
        let language = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            localizer.language().hash(&mut hasher);
            hasher.finish()
        };
        let fit = (self.song_layout.scale.to_bits(), language);
        if self.mod_fit == Some(fit) {
            return;
        }
        self.mod_fit = Some(fit);
        let labels = language::song_select_labels(localizer, self.live_settings());
        let measure = slam_ui::song_select::measure_mod_select(
            Arc::clone(fonts),
            &self.theme,
            &labels,
            &self.song_layout.mods,
        );
        self.song_layout.mods.fit(&measure);
        let names: Arc<[Vec<String>]> = labels
            .mod_texts
            .iter()
            .map(|column| column.iter().map(|texts| texts.name.clone()).collect())
            .collect();
        self.song_select.mods_mut().set_names(names);
    }
}
