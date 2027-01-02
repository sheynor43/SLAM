//! The song select's side of the library: the sets found, imports, filters and typing.

use super::*;

/// Where the difficulty at `at` of `old` is in `new`, by its file: a new list may have it
/// under another number. `None` once it is gone.
pub(super) fn moved_to(
    old: &SongFiles,
    new: &SongFiles,
    at: (usize, usize),
) -> Option<(usize, usize)> {
    let path = &old.get(at.0)?.get(at.1)?.path;
    let is = |at: (usize, usize)| {
        new.get(at.0)
            .and_then(|set| set.get(at.1))
            .is_some_and(|file| file.path == *path)
    };
    if is(at) {
        return Some(at);
    }
    new.iter().enumerate().find_map(|(set, files)| {
        let difficulty = files.iter().position(|file| file.path == *path)?;
        Some((set, difficulty))
    })
}

/// The sets of the song list's rows from `first` for the thumbnail slots: only the row
/// slots are filled, the player's slots after them are left to the player.
pub(super) fn song_rows_wanted(
    first: usize,
    set_at: impl Fn(usize) -> Option<usize>,
) -> [Option<usize>; crate::thumbnails::WANTED] {
    use crate::thumbnails::{MARGIN, ROWS_END, WANTED};
    let mut wanted = [None; WANTED];
    for (i, slot) in wanted[..ROWS_END].iter_mut().enumerate() {
        *slot = (first + i).checked_sub(MARGIN).and_then(&set_at);
    }
    wanted
}

/// What the song select's filter boxes were fitted for: the choices, the collections list
/// (by identity), the scale and the language switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FilterFit {
    pub(super) sort: slam_ui::song_select::SortMode,
    pub(super) group: slam_ui::song_select::GroupMode,
    pub(super) collection: usize,
    pub(super) collections: usize,
    pub(super) scale: u32,
    pub(super) language: u64,
}

/// What the beatmap card's chips were measured for: the selected difficulty's statistics,
/// whose chips take one row or two, the scale and the language. Apart from [`FilterFit`], so
/// that a new difficulty does not lay the filter row's labels out again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ChipFit {
    pub(super) stats: Option<slam_ui::song_select::DetailStats>,
    pub(super) scale: u32,
    pub(super) language: u64,
}

/// The editor a requested paste belongs to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum PasteTarget {
    #[default]
    None,
    Settings,
    SongSearch,
}

impl ShellState {
    /// Asks for the thumbnails of the song list's rows in view and fills `out` with the
    /// loaded ones (ADR-0127). Neither blocks nor allocates.
    pub(super) fn tick_thumbnails(&mut self, out: &mut crate::thumbnails::ThumbSnapshot) {
        use crate::thumbnails::{MARGIN, ROWS_END};
        let Some(thumbnails) = &mut self.thumbnails else {
            *out = crate::thumbnails::ThumbSnapshot::default();
            return;
        };
        self.thumb_seq = self.thumb_seq.wrapping_add(1);
        let song_select = &self.editing.as_ref().unwrap_or(&self.settings).song_select;
        let full = song_select.thumbnail_style == crate::settings::ThumbnailStyle::Full;
        // Full-plate thumbnails are a wide, larger crop (ADR-0174).
        let height = song_select.thumbnails.height().map(|h| {
            if full {
                h.max(FULL_THUMB_MIN_HEIGHT)
            } else {
                h
            }
        });
        thumbnails.set_wide(full, self.thumb_seq);
        let first = self.song_select.first_row();
        let song_select = &self.song_select;
        let mut wanted = song_rows_wanted(first, |flat| match song_select.row_at_index(flat) {
            Some(slam_ui::song_select::Row::Set(set)) => Some(set),
            _ => None,
        });
        // The player's: the playing track's set, and the queue's rows while the queue shows.
        wanted[ROWS_END] = self.menu_track.map(|(set, _)| set);
        if let Some((index, first)) = self.toolbar.detail_window() {
            let model = &self.now_text.model;
            let slots = &mut wanted[ROWS_END..];
            for (row, entry) in model.open_tracks(index).iter().enumerate().skip(first) {
                if let Some(slot) = slam_ui::toolbar::queue_slot(row, first)
                    && entry.set != u32::MAX
                {
                    slots[slot] = Some(entry.set as usize);
                }
            }
        } else if let Some((tab, first)) = self.toolbar.panel_window() {
            let model = &self.now_text.model;
            let slots = &mut wanted[ROWS_END..];
            match tab {
                slam_ui::toolbar::PanelTab::Queue => {
                    for (row, entry) in model.queue.iter().enumerate().skip(first) {
                        if let Some(slot) = slam_ui::toolbar::queue_slot(row, first) {
                            slots[slot] = Some(entry.set as usize);
                        }
                    }
                }
                slam_ui::toolbar::PanelTab::Playlists => {
                    for (row, playlist) in model.playlists.iter().enumerate().skip(first) {
                        for tile in 0..usize::from(playlist.sets_known) {
                            if let Some(slot) = slam_ui::toolbar::playlist_slot(row, tile, first) {
                                slots[slot] = Some(playlist.sets[tile] as usize);
                            }
                        }
                    }
                }
            }
        }
        let handles = thumbnails.tick(self.thumb_seq, height, &self.files, &wanted);
        out.seq = self.thumb_seq;
        out.enabled = height.is_some();
        out.full = full;
        out.handles.copy_from_slice(&handles[MARGIN..ROWS_END]);
        out.player.copy_from_slice(&handles[ROWS_END..]);
    }

    /// The selected difficulty's details with the selected mods. Neither blocks nor
    /// allocates.
    pub(super) fn beatmap_details(&mut self, now_ns: u64) -> Option<BeatmapDetails> {
        let selected = self.song_select.selected();
        // On the main menu the beat is the menu music's (ADR-0186).
        let on_menu = matches!(self.stack.top(), AppScreen::Menu(_));
        let followed = if on_menu {
            self.menu_track.or(selected)
        } else {
            selected
        };
        let read = self
            .details
            .as_mut()
            .map(|details| details.tick(now_ns, &self.files, followed, self.rules))
            .unwrap_or_default();
        let (statistics, scores) = (read.statistics, read.scores);
        self.beat_timing = read.timing;
        self.song_select
            .mods_mut()
            .set_effect(slam_ui::song_select::ModEffect::default());
        let (set, difficulty) = selected?;
        let file = self.files.get(set)?.get(difficulty)?;
        let base = Difficulty {
            drain_rate: file.drain_rate.clamp(0.0, 10.0),
            circle_size: file.circle_size.clamp(0.0, 10.0),
            overall_difficulty: file.overall_difficulty.clamp(0.0, 10.0),
            approach_rate: file.approach_rate.clamp(0.0, 10.0),
            // Not shown, and no mod changes the others by them.
            slider_multiplier: 1.0,
            slider_tick_rate: 1.0,
        };
        let shown = adjusted_display_difficulty(base, &self.selected_mods);
        let rate = self.selected_mods.rate().rate;
        self.sync_mod_effect((set, difficulty), base, shown, statistics.as_ref());
        Some(BeatmapDetails {
            circle_size: shown.circle_size,
            approach_rate: shown.approach_rate,
            overall_difficulty: shown.overall_difficulty,
            drain_rate: shown.drain_rate,
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Select/BeatmapTitleWedge.cs (updateLengthAndBpmStatistics)
            stats: statistics.map(|s| DetailStats {
                length_ms: (s.length / rate).round_ties_even().max(0.0) as u64,
                bpm_minimum: round_bpm(s.bpm_minimum, rate),
                bpm_maximum: round_bpm(s.bpm_maximum, rate),
                bpm_most_common: round_bpm(s.bpm_most_common, rate),
                circles: s.circles,
                sliders: s.sliders,
                spinners: s.spinners,
            }),
            scores,
        })
    }

    /// Measures the song select's search text for its pointer and scroll, and hands what a
    /// copy or cut selected to the clipboard.
    pub(super) fn sync_song_search(&mut self) {
        if let Some(measure) = &mut self.search_measure {
            measure.sync(&mut self.song_select, &self.song_layout, &self.theme);
        }
        if let Some(clip) = self.song_select.take_clip() {
            self.clipboard.copy(clip.as_str());
        }
    }

    /// Fits the filter boxes the song select hit-tests to the texts the draw side shows
    /// (ADR-0237): measured when the language, the choice, the collections or the scale
    /// change, not every frame. Allocates then.
    pub(super) fn refit_song_filters(&mut self) {
        let (Some(fonts), Some(localizer)) = (&self.fonts, &self.localizer) else {
            return;
        };
        let state = self.song_select.filter_state();
        let language = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            localizer.language().hash(&mut hasher);
            hasher.finish()
        };
        let scale = self.song_layout.scale.to_bits();
        let fit = FilterFit {
            sort: state.sort,
            group: state.group,
            collection: state.collection,
            collections: Arc::as_ptr(&state.collections).cast::<()>() as usize,
            scale,
            language,
        };
        let filters_stale = self.filter_fit != Some(fit);
        if filters_stale {
            self.filter_fit = Some(fit);
            let labels = language::filter_labels(localizer);
            let widths = slam_ui::song_select::measure_filter_boxes(
                Arc::clone(fonts),
                &self.theme,
                &labels,
                &self.song_layout,
                &state,
            );
            self.song_layout.filters.fit(widths);
        }
        // The chips are measured only when the statistics, the scale or the language
        // changed: a difficulty with the same numbers costs nothing here.
        let chips = ChipFit {
            stats: self.song_select.detail_stats(),
            scale,
            language,
        };
        if self.chip_fit == Some(chips) && !filters_stale {
            return;
        }
        self.chip_fit = Some(chips);
        let rows = slam_ui::song_select::measure_chip_rows(
            Arc::clone(fonts),
            &self.theme,
            &language::detail_labels(localizer),
            &self.song_layout,
            chips.stats.as_ref(),
        );
        self.song_layout = self.song_layout.with_chip_rows(rows, &self.theme);
    }

    /// The `.osu` file of a difficulty of the song select's list.
    pub fn file(&self, set: usize, difficulty: usize) -> Option<&PathBuf> {
        self.files.get(set)?.get(difficulty).map(|f| &f.path)
    }

    /// The song select's selected difficulty, if any.
    pub fn selected(&self) -> Option<(usize, usize)> {
        self.song_select.selected()
    }

    /// The library's files, by set and difficulty.
    pub fn files(&self) -> &SongFiles {
        &self.files
    }

    /// Hands the files dropped since the last tick to the import thread (none during a play)
    /// and shows the outcome of the imports that finished; a new beatmap or skin makes the
    /// library list its folders again (ADR-0169).
    pub(super) fn receive_imports(&mut self, now_ns: u64) {
        // Files dropped during a play wait in the queue for the way out (ADR-0169).
        let playing = matches!(self.stack.top(), AppScreen::Play(_));
        while !playing
            && let Some(path) = self
                .imports
                .as_ref()
                .and_then(|imports| imports.drops.poll())
        {
            // Over the skin builder, images and sounds go to the profile (ADR-0193).
            if self.builder_drop(&path) || self.editor_drop(&path) {
                continue;
            }
            let Some(imports) = &self.imports else {
                return;
            };
            let targets = crate::import::Targets {
                songs: self.settings.paths.songs.clone(),
                replays: imports.replays.clone(),
                hud_layouts: imports.hud_layouts.clone(),
                results_layouts: imports.results_layouts.clone(),
                unnamed_layout: self
                    .localizer
                    .as_ref()
                    .map(|l| l.format("import-unnamed-layout", None).into_owned()),
            };
            if imports
                .importer
                .submit(crate::import::Job { path, targets })
            {
                self.notifications.import_started();
            }
        }
        let mut rescan = false;
        let mut layouts = false;
        let mut results_layouts = false;
        let mut imported_skin = None;
        while let Some(report) = self
            .imports
            .as_ref()
            .and_then(|imports| imports.importer.poll())
        {
            self.notifications.import_finished();
            rescan |= matches!(
                report.result,
                Ok(crate::import::Kind::Beatmap | crate::import::Kind::Skin)
            );
            layouts |= matches!(report.result, Ok(crate::import::Kind::HudLayout));
            results_layouts |= matches!(report.result, Ok(crate::import::Kind::ResultsLayout));
            if matches!(report.result, Ok(crate::import::Kind::Skin))
                && let Some(name) = report.folder
            {
                // The name is the second line of the toast (ADR-0203).
                self.show_dynamic_notice(
                    crate::import::variant(&report.result),
                    name.clone(),
                    now_ns,
                );
                imported_skin = Some(name);
                continue;
            }
            self.show_notice(crate::import::variant(&report.result), now_ns);
            // A press on a new set's notice leads to it.
            if matches!(report.result, Ok(crate::import::Kind::Beatmap))
                && let (Some(name), Some(songs)) = (&report.folder, &self.settings.paths.songs)
            {
                let id = self.notifications.toast_id;
                self.notifications.note_imported_map(id, songs.join(name));
            }
        }
        if rescan && let Some(songs) = &mut self.songs {
            songs.rescan();
        }
        // The new skin is the one in use (ADR-0203). The skin row lists it once the
        // rescan above (it lists the skins too) has come back: `change_folder` then builds
        // the dropdown again from the settings, which already name the skin.
        if let Some(name) = imported_skin {
            self.skins_unlisted = true;
            self.select_skin(Some(name));
        }
        // The new layout shows in the settings and on the layouts screen (ADR-0197).
        if layouts {
            self.layouts_link
                .send(crate::hud_layouts::worker::Request::List);
        }
        if results_layouts {
            self.results_layouts
                .send(crate::hud_layouts::worker::Request::List);
        }
    }

    /// Writes the filter row's choices into the settings and saves them.
    pub(super) fn save_filters(&mut self) {
        let choice = self.song_select.filter_choice();
        let apply = |s: &mut crate::settings::Settings| {
            s.song_select.sort = choice.sort;
            s.song_select.group = choice.group;
            s.song_select.collection.clone_from(&choice.collection);
            s.song_select.star_min = choice.star_min;
            s.song_select.star_max = choice.star_max;
        };
        apply(&mut self.settings);
        if let Some(editing) = &mut self.editing {
            apply(editing);
        }
        self.save_settings();
    }

    /// Opens the song select on the set imported into `dir`, from the menu, or selects it on
    /// the song select. A set the list does not have yet (its folder is still being read)
    /// is selected when a list brings it.
    pub(super) fn go_to_imported_set(&mut self, dir: &Path, now_ns: u64) {
        let key = crate::songs::set_key(dir);
        if !self.select_set_by_key(key) {
            self.notifications.wanted_set = Some(key);
        }
        if matches!(self.stack.top(), AppScreen::Menu(_)) {
            let _ = self.navigate_screens(Nav::Push(AppScreen::SongSelect), now_ns);
        }
    }

    /// Selects the first difficulty of the set of `key`, unless the filters hide it.
    /// Whether the list has it.
    fn select_set_by_key(&mut self, key: u64) -> bool {
        let Some(set) = self
            .song_select
            .list()
            .sets
            .iter()
            .position(|set| set.key == key)
        else {
            return false;
        };
        self.song_select.select((set, 0));
        true
    }

    /// Takes the newest list the library thread published, if any.
    pub(super) fn receive_songs(&mut self) {
        let Some(published) = self.songs.as_mut().and_then(SongsLink::latest) else {
            return;
        };
        let old = if published.refresh {
            self.song_select
                .refresh_list(published.list, published.filter)
        } else {
            self.song_select.set_list(published.list, published.filter)
        };
        if let Some(songs) = &mut self.songs {
            songs.retire_filter(old);
        }
        self.library_status = published.status;
        if !self.loading {
            self.song_select.set_status(published.status);
        }
        self.song_select.set_scanning_text(published.scanning_text);
        self.song_select.set_collections(published.collections);
        self.files = published.files;
        if let Some(key) = self.notifications.wanted_set
            && self.select_set_by_key(key)
        {
            self.notifications.wanted_set = None;
        }
        if let Some(mut change) = published.change {
            self.change_folder(&mut change);
            if let Some(songs) = &mut self.songs {
                songs.retire(change);
            }
        }
        // Every publication brings a new `Arc`; the text rarely changes.
        if *published.folder != *self.songs_folder {
            self.songs_folder = published.folder;
            if let Some(panel) = &mut self.panel {
                panel.screen.set_value_text(Arc::clone(&self.songs_folder));
            }
        }
    }

    /// Takes the songs folder and its skins the player chose (ADR-0064): the next play finds
    /// the skin there, and the settings screen lists them. The old values go back into
    /// `change`, to be freed by the library thread.
    fn change_folder(&mut self, change: &mut FolderChange) {
        std::mem::swap(&mut self.settings.paths.songs, &mut change.songs);
        self.rows.swap_skins(&mut change.skins);
        self.measure_pin_menu();
        self.refresh_skin_panel(change.texts.as_mut());
    }

    /// Types `text` into the open settings panel's search (ADR-0095), else the song
    /// select's (ADR-0065); other screens take no text.
    /// Where the caret of the field typed text goes to is, in the area's pixels, for an
    /// input method's composition and its candidates (ADR-0315): the settings' search or
    /// rename field, or the song select's search or mod search. Elsewhere, a place under
    /// the middle of the area, so that a composition still shows.
    pub(super) fn text_caret(&self) -> slam_ui::widgets::composition::Caret {
        let caret = if self.settings_open() {
            self.panel
                .as_ref()
                .and_then(|panel| panel.screen.text_caret(&self.settings_layout))
        } else if matches!(self.stack.top(), AppScreen::SongSelect) {
            self.song_select.text_caret(&self.song_layout, &self.theme)
        } else {
            None
        };
        caret.unwrap_or_else(|| {
            let [width, height] = self.size;
            let scale = self.theme.scale(height);
            let field = slam_ui::menu::Rect {
                x: width * 0.3,
                y: height * 0.75,
                width: width * 0.4,
                height: 40.0 * scale,
            };
            slam_ui::widgets::composition::Caret {
                field,
                x: field.x,
                font_size: 20.0 * scale,
                surface: slam_render::Color {
                    a: 1.0,
                    ..self.theme.bg[3]
                },
            }
        })
    }

    pub(super) fn type_text(&mut self, text: &str, now_ns: u64) {
        if self.settings_open() {
            self.ui_sounds.push(crate::menu_sounds::MenuSound::Type);
            if let Some(panel) = &mut self.panel {
                for c in text.chars() {
                    panel
                        .screen
                        .input(SettingsInput::Type(c), &self.settings_layout);
                }
            }
            self.sync_text_fields();
            return;
        }
        if matches!(self.stack.top(), AppScreen::SkinBuilder(_)) {
            self.builder_type(text, now_ns);
            return;
        }
        if matches!(self.stack.top(), AppScreen::HudLayouts(_)) {
            self.layouts_type(text, now_ns);
            return;
        }
        if !matches!(self.stack.top(), AppScreen::SongSelect) {
            return;
        }
        self.song_select.type_text(text, &self.song_layout);
    }

    /// Asks the library thread to show the folder picker (ADR-0064). A full command ring
    /// drops the click; the player clicks again.
    pub(super) fn pick_folder(&mut self) {
        if let Some(songs) = &mut self.songs {
            songs.pick_folder();
        }
    }
}
