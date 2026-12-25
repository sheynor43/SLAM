//! The mods chosen in the song select: the panel's columns, the choice and its settings.

use super::*;

/// The setting a selected mod shows after its acronym, as lazer's `ExtendedIconInformation`:
/// a speed off the default, or the approach rate when it is the only setting Difficulty
/// Adjust changes. Does not allocate.
pub(super) fn tile_detail(m: &Mod) -> TileDetail {
    if let Some(speed) = m.custom_speed() {
        return TileDetail::Speed((speed * 100.0).round() as u16);
    }
    match m {
        Mod::DifficultyAdjust(d)
            if d.circle_size.is_none()
                && d.drain_rate.is_none()
                && d.overall_difficulty.is_none() =>
        {
            d.approach_rate.map_or(TileDetail::None, |ar| {
                TileDetail::ApproachRate((ar * 10.0).round() as i16)
            })
        }
        _ => TileDetail::None,
    }
}

/// The Conversion column without Classic, for the stable profile (ADR-0150). Must stay in step
/// with `mods_for(ModType::Conversion)`; a test checks that.
pub(super) const CONVERSION_WITHOUT_CLASSIC: &[&str] = &["DA", "MR"];

/// The second page's difficulty increase in the stable profile: only the mods that leave
/// lazer's judgement alone (ADR-0300). Must stay in step with
/// `second_page_mods_for(ModType::DifficultyIncrease)`; a test checks that.
pub(super) const STABLE_SECOND_INCREASE: &[&str] = &["FL", "BL"];

/// The second page's automation in the stable profile: Cinema, without Spun Out, whose
/// stable spinners are not modelled. Must stay in step with
/// `second_page_mods_for(ModType::Automation)`; a test checks that.
pub(super) const STABLE_SECOND_AUTOMATION: &[&str] = &["CN"];

/// The columns of the mod select panel: lazer's mod types, with the mods SLAM has and the
/// profile offers, on two pages (ADR-0300): the first page's reduction, increase,
/// automation, conversion and fun, then the second page's increase, automation,
/// conversion, fun and system.
pub fn mod_columns(profile: RulesProfile) -> ModColumns {
    let lazer = profile == RulesProfile::Lazer;
    [
        mods_for(ModType::DifficultyReduction),
        mods_for(ModType::DifficultyIncrease),
        mods_for(ModType::Automation),
        if lazer {
            mods_for(ModType::Conversion)
        } else {
            CONVERSION_WITHOUT_CLASSIC
        },
        mods_for(ModType::Fun),
        if lazer {
            second_page_mods_for(ModType::DifficultyIncrease)
        } else {
            STABLE_SECOND_INCREASE
        },
        if lazer {
            second_page_mods_for(ModType::Automation)
        } else {
            STABLE_SECOND_AUTOMATION
        },
        // Alternate and Single Tap only block presses: the stable profile has them too.
        second_page_mods_for(ModType::Conversion),
        if lazer {
            second_page_mods_for(ModType::Fun)
        } else {
            &[]
        },
        if lazer {
            second_page_mods_for(ModType::System)
        } else {
            &[]
        },
    ]
}

/// The panel's mods with default settings, by column and tile, for `profile`.
pub(crate) fn mod_templates(profile: RulesProfile) -> Vec<Vec<Mod>> {
    mod_columns(profile)
        .iter()
        .map(|c| c.iter().map(|a| Mod::from_acronym(a)).collect())
        .collect()
}

/// The mods the player can have selected at the most (every tile of the panel).
pub(super) const SELECTED_MODS_CAPACITY: usize = 32;

impl ShellState {
    /// The mods the mod select has selected.
    pub fn selected_mods(&self) -> &ModSet {
        &self.selected_mods
    }

    /// A toggle of the mod select panel: the active tiles in column order, as lazer's overlay
    /// has them, make the new selection (which drops what the added mod conflicts with); then
    /// every tile shows what is selected. Does not allocate.
    pub(super) fn toggle_mod(&mut self, column: usize, index: usize) {
        self.mod_buffer.clear();
        for (c, i, acronym, active) in self.song_select.mods().iter() {
            if active != (c == column && i == index) {
                // The selected instance stays, with its settings.
                let selected = self.selected_mods.get(acronym).cloned();
                self.mod_buffer
                    .extend(selected.or_else(|| self.mod_templates.get(c)?.get(i).cloned()));
            }
        }
        self.selected_mods.apply_selection(&self.mod_buffer);
        self.sync_mod_flags();
    }

    /// Deselects every mod.
    pub(super) fn deselect_mods(&mut self) {
        self.selected_mods.apply_selection(&[]);
        self.sync_mod_flags();
    }

    /// Ctrl+Up/Down: the speed of the selection by `delta` (ADR-0056). A play being
    /// prepared has taken the mods already, so nothing changes while it loads.
    pub(super) fn change_mod_speed(&mut self, delta: f64) {
        if self.loading {
            return;
        }
        self.speed_hotkeys
            .change_speed(&mut self.selected_mods, delta);
        self.sync_mod_flags();
    }

    /// Ctrl+F3/F4: the approach rate by `delta` from the selected difficulty's (ADR-0056);
    /// not while a play loads.
    pub(super) fn change_approach_rate(&mut self, delta: f64) {
        if self.loading {
            return;
        }
        let Some((set, difficulty)) = self.song_select.selected() else {
            return;
        };
        let Some(file) = self.files.get(set).and_then(|s| s.get(difficulty)) else {
            return;
        };
        change_approach_rate(&mut self.selected_mods, file.approach_rate, delta);
        self.sync_mod_flags();
    }

    /// Makes the panel's tiles show the selection and its settings; the speed hotkeys and
    /// the slider bounds observe it, and the settings rows follow it. As in lazer, a change
    /// of which mods are selected collapses the settings panel, and selecting a mod that
    /// needs configuring expands it.
    /// Selects the mod `acronym` alone, for the tour's watched play (`crate::tour`).
    pub fn select_mod_alone(&mut self, acronym: &str) {
        let found = self
            .mod_templates
            .iter()
            .flatten()
            .find(|m| slam_osu::GameplayMod::acronym(*m) == acronym)
            .cloned();
        if let Some(found) = found {
            self.selected_mods.apply_selection(&[found]);
            self.sync_mod_flags();
        }
    }

    pub(super) fn sync_mod_flags(&mut self) {
        self.speed_hotkeys.observe(&self.selected_mods);
        self.slider_bounds.observe(&self.selected_mods);
        let before = self.song_select.mods().active_flags();
        let columns = *self.song_select.mods().columns();
        let difficulty = self
            .song_select
            .selected()
            .and_then(|(set, difficulty)| self.files.get(set)?.get(difficulty))
            .map_or(multipliers::NEUTRAL_DIFFICULTY, multipliers::difficulty_of);
        for (c, acronyms) in columns.iter().enumerate() {
            for (i, acronym) in acronyms.iter().enumerate() {
                let selected = self.selected_mods.get(acronym);
                let mods = self.song_select.mods_mut();
                mods.set_active(c, i, selected.is_some());
                mods.set_detail(c, i, selected.map_or(TileDetail::None, tile_detail));
                let shown = selected.unwrap_or_else(|| multipliers::default_mod(acronym));
                mods.set_multiplier(c, i, multipliers::mod_multiplier(shown, &difficulty));
            }
        }
        let total = multipliers::set_multiplier(&self.selected_mods, &difficulty);
        self.song_select.mods_mut().set_total_multiplier(total);
        let after = self.song_select.mods().active_flags();
        self.sync_mod_tiles();
        self.rebuild_setting_rows();
        self.sync_pinned();
        if before == after {
            return;
        }
        // A mod that needs configuring opens its settings as it comes on (ADR-0242).
        let configure = columns.iter().enumerate().find_map(|(c, acronyms)| {
            acronyms.iter().enumerate().find_map(|(i, acronym)| {
                let new = (after[c] & !before[c]) >> i & 1 != 0;
                (new && self
                    .selected_mods
                    .get(acronym)
                    .is_some_and(Mod::requires_configuration))
                .then_some((c, i))
            })
        });
        if let Some((c, i)) = configure {
            self.open_mod_settings(c, i);
        }
    }

    /// Gives the open settings the rows of their mod, with the beatmap values of the
    /// selected difficulty.
    pub(super) fn rebuild_setting_rows(&mut self) {
        let mods = self.song_select.mods();
        let open = mods
            .customisation()
            .open_tile()
            .filter(|_| mods.customisation().is_expanded())
            .and_then(|(c, i)| mods.columns()[c].get(i).copied());
        self.build_setting_rows(open);
    }

    /// Gives the settings the rows of the selected mod `acronym` (none: no rows).
    pub(super) fn build_setting_rows(&mut self, acronym: Option<&str>) {
        self.setting_rows_for = Some(self.rows_key());
        let file = self
            .song_select
            .selected()
            .and_then(|(set, difficulty)| self.files.get(set)?.get(difficulty));
        self.setting_rows.build(
            &self.selected_mods,
            Some(acronym.unwrap_or("")),
            &self.slider_bounds,
            file,
        );
        self.song_select
            .mods_mut()
            .set_setting_rows(self.setting_rows.rows());
    }

    /// What the rows' beatmap values depend on: the selected difficulty and the library's
    /// files.
    pub(super) fn rows_key(&self) -> (usize, usize, usize) {
        let (set, difficulty) = self.song_select.selected().unwrap_or((usize::MAX, 0));
        (
            set,
            difficulty,
            Arc::as_ptr(&self.files).cast::<()>() as usize,
        )
    }

    /// The settings panel changed a row (`Some`) or reset it (`None`): writes it to the mod.
    pub(super) fn apply_setting(&mut self, row: usize, value: Option<SettingValue>) {
        if self.loading {
            return;
        }
        let Some(target) = self.setting_rows.target(row) else {
            return;
        };
        // A percentage comes back a hundred times its value.
        let value = value.map(|v| match v {
            SettingValue::Number(n) if mod_settings::is_percent(target.key) => {
                SettingValue::Number(n / 100.0)
            }
            v => v,
        });
        let state = value.map_or_else(|| target.kind.default_state(), mod_settings::state_of);
        self.selected_mods.set_setting_state(
            target.acronym,
            target.key,
            state,
            &mut self.slider_bounds,
        );
        self.sync_mod_flags();
    }
}
