//! The mod presets of the mod select panel (ADR-0175, ADR-0242): the presets live in the
//! settings (`song_select.mod_presets`), the panel's presets column shows them with their
//! names and skins, and the shell applies, saves and removes them.

use std::sync::Arc;

use slam_ui::song_select::{PresetEntry, SaveSkin};

use super::ShellState;
use crate::mod_presets::{MAX, compose, encode, label, parse, same, split};

impl ShellState {
    /// Gives the panel the presets in the settings; call after they or the skins changed.
    pub(super) fn sync_presets(&mut self) {
        let skins = self.rows.skins();
        let entries: Arc<[PresetEntry]> = self
            .settings
            .song_select
            .mod_presets
            .iter()
            .map(|p| {
                let parts = split(p);
                let skin = parts.skin.map(str::to_owned);
                PresetEntry {
                    name: parts.name.to_owned(),
                    mods: label(p),
                    skin_missing: skin.as_ref().is_some_and(|s| !skins.iter().any(|k| k == s)),
                    skin,
                }
            })
            .collect();
        self.song_select.set_mod_presets(entries);
        self.preset_mods = self
            .settings
            .song_select
            .mod_presets
            .iter()
            .map(|p| parse(p).unwrap_or_default())
            .collect();
        self.preset_skins = self
            .settings
            .song_select
            .mod_presets
            .iter()
            .map(|p| split(p).skin.map(str::to_owned))
            .collect();
        self.sync_pinned();
    }

    /// Tells the presets column which preset the selected mods are, if any.
    pub(super) fn sync_pinned(&mut self) {
        // Compared as mods, in no order, without allocating: this runs at every toggle.
        // A preset that keeps a skin is current only with that skin in use.
        let mods = self.selected_mods.mods();
        let skin = self.live_settings().skin.name.as_deref();
        let current = (!mods.is_empty())
            .then(|| {
                self.preset_mods.iter().enumerate().position(|(i, p)| {
                    p.len() == mods.len()
                        && mods.iter().all(|m| p.contains(m))
                        && self.preset_skins.get(i).is_none_or(|kept| {
                            kept.as_deref().is_none_or(|kept| Some(kept) == skin)
                        })
                })
            })
            .flatten();
        self.song_select.set_current_preset(current);
    }

    /// Changes the presets (the settings in force and the settings screen's edit of them),
    /// saves and tells the footer.
    fn edit_presets(&mut self, change: impl Fn(&mut Vec<String>)) {
        change(&mut self.settings.song_select.mod_presets);
        if let Some(editing) = &mut self.editing {
            change(&mut editing.song_select.mod_presets);
        }
        self.save_settings();
        self.sync_presets();
    }

    /// The save form's Save (or Enter): keeps the selected mods as a preset, with the name
    /// typed and, if the form says so, the skin in use. A preset that is there already (the
    /// same mods and skin) is not kept twice; neither is a thirteenth.
    pub(super) fn pin_preset(&mut self, now_ns: u64) {
        let form = self
            .song_select
            .mods()
            .save_form()
            .copied()
            .unwrap_or_default();
        self.song_select.mods_mut().close_save_form();
        if let Some(index) = form.editing {
            self.edit_preset(index, form.name.as_str().trim(), form.skin);
            return;
        }
        let mods = self.selected_mods.mods();
        if mods.is_empty() {
            return;
        }
        let skin = match form.skin {
            SaveSkin::Current => self.live_settings().skin.name.clone(),
            SaveSkin::Keep => None,
        };
        let text = compose(form.name.as_str().trim(), &encode(mods), skin.as_deref());
        let presets = &self.settings.song_select.mod_presets;
        if presets.len() >= MAX {
            return;
        }
        // The same mods and skin are a preset already: say which, keep nothing.
        if let Some(existing) = presets.iter().find(|p| same(p, &text)) {
            let parts = split(existing);
            let name = if parts.name.is_empty() {
                label(existing)
            } else {
                parts.name.to_owned()
            };
            self.show_dynamic_notice(crate::import::TOAST_PRESET_EXISTS, name, now_ns);
            return;
        }
        self.edit_presets(|presets| presets.push(text.clone()));
    }

    /// The form on the preset `index`: gives it the name `name` and, with
    /// [`SaveSkin::Current`], the skin in use (its skin stays otherwise).
    fn edit_preset(&mut self, index: usize, name: &str, skin: SaveSkin) {
        let Some(text) = self.settings.song_select.mod_presets.get(index) else {
            return;
        };
        let parts = split(text);
        let skin = match skin {
            SaveSkin::Current => self.live_settings().skin.name.clone(),
            SaveSkin::Keep => parts.skin.map(str::to_owned),
        };
        let edited = compose(name, parts.mods, skin.as_deref());
        self.replace_preset(index, edited);
    }

    /// The preset's menu: drops its skin.
    pub(super) fn remove_preset_skin(&mut self, index: usize) {
        let Some(text) = self.settings.song_select.mod_presets.get(index) else {
            return;
        };
        let parts = split(text);
        let edited = compose(parts.name, parts.mods, None);
        self.replace_preset(index, edited);
    }

    /// The preset's menu: gives it the selected mods, keeping its name and skin.
    pub(super) fn update_preset(&mut self, index: usize) {
        let mods = self.selected_mods.mods();
        let Some(text) = self.settings.song_select.mod_presets.get(index) else {
            return;
        };
        if mods.is_empty() {
            return;
        }
        let parts = split(text);
        let edited = compose(parts.name, &encode(mods), parts.skin);
        self.replace_preset(index, edited);
    }

    /// Puts `text` in place of the preset `index`, unless another preset is the same mods
    /// and skin already; saves and tells the panel.
    fn replace_preset(&mut self, index: usize, text: String) {
        let presets = &self.settings.song_select.mod_presets;
        if presets
            .iter()
            .enumerate()
            .any(|(i, p)| i != index && same(p, &text))
        {
            return;
        }
        self.edit_presets(|presets| {
            if let Some(preset) = presets.get_mut(index) {
                preset.clone_from(&text);
            }
        });
    }

    /// Gives the save form the skin in use when it changed, and the presets column which
    /// preset is current with it. Allocates then only.
    pub(super) fn sync_skin_in_use(&mut self) {
        let skin = &self.live_settings().skin.name;
        if self.skin_in_use.as_ref() == Some(skin) {
            return;
        }
        let skin = skin.clone();
        self.song_select
            .set_skin_in_use(skin.as_deref().map(Arc::from));
        self.skin_in_use = Some(skin);
        self.sync_pinned();
    }

    /// Right click on a preset: removes it.
    pub(super) fn remove_preset(&mut self, index: usize) {
        if index < self.settings.song_select.mod_presets.len() {
            self.song_select.mods_mut().preset_removed(index);
            self.edit_presets(|presets| {
                if index < presets.len() {
                    presets.remove(index);
                }
            });
        }
    }

    /// Click on a preset: selects its mods, as they were kept, and switches to its skin
    /// when it keeps one. A skin that is gone leaves the skin as it is and says so; the mods
    /// go on all the same. Not while a play loads.
    pub(super) fn apply_preset(&mut self, index: usize, now_ns: u64) {
        if self.loading {
            return;
        }
        let Some(mods) = self.preset_mods.get(index).filter(|m| !m.is_empty()) else {
            return;
        };
        // A preset kept in the other profile may hold mods this one does not offer.
        let rules = self.rules;
        self.mod_buffer.clear();
        self.mod_buffer.extend(
            mods.iter()
                .filter(|m| rules.offers_mod(slam_osu::GameplayMod::acronym(*m)))
                .cloned(),
        );
        self.selected_mods.apply_selection(&self.mod_buffer);
        self.sync_mod_flags();
        let skin = self
            .settings
            .song_select
            .mod_presets
            .get(index)
            .and_then(|p| split(p).skin.map(str::to_owned));
        if let Some(skin) = skin {
            if self.rows.skins().contains(&skin) {
                if self.settings.skin.name.as_deref() != Some(skin.as_str()) {
                    self.select_skin(Some(skin.clone()));
                    // The skin changed with the mods: the window of a skin key says so.
                    let (_, at) = self.rows.skin_choice(&self.settings);
                    self.show_skin_osd(at, 1, now_ns);
                }
            } else {
                self.show_dynamic_notice(crate::import::TOAST_PRESET_SKIN, skin, now_ns);
            }
        }
    }

    /// A tile's gear, a right click on it or Tab: shows the mod's settings under its tile,
    /// selecting the mod first when it is not selected. Does nothing for a mod without
    /// settings, or while a play loads.
    pub(super) fn show_mod_settings(&mut self, column: usize, index: usize) {
        if self.loading {
            return;
        }
        let Some(template) = self
            .mod_templates
            .get(column)
            .and_then(|mods| mods.get(index))
        else {
            return;
        };
        if template.setting_infos().is_empty() {
            return;
        }
        if !self.song_select.mods().is_active(column, index) {
            self.toggle_mod(column, index);
        }
        self.open_mod_settings(column, index);
    }

    /// Opens the settings of the tile `index` of `column`, with the rows of its mod.
    pub(super) fn open_mod_settings(&mut self, column: usize, index: usize) {
        let acronym = self.song_select.mods().columns()[column]
            .get(index)
            .copied();
        self.build_setting_rows(acronym);
        self.song_select.mods_mut().open_settings(column, index);
    }
}
