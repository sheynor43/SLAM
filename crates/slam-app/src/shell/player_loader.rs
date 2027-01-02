//! The screen before play in the shell (ADR-0190, ADR-0246): it comes in over the song
//! select when a beatmap is played, shows the card and the quick settings while the play is
//! prepared, and hands over to the play once the play is ready and the screen may go. With
//! `gameplay.player_loader` off the same screen stands in without its card and column: a
//! darkened scene with the logo in the middle until the play is ready.
//!
//! The quick settings edit a copy of the settings, as the toolbar's popups do (ADR-0168);
//! the copy is committed when the screen goes. A play prepared before a change is prepared
//! again, so that the settings read at preparation count too.

use std::path::PathBuf;
use std::sync::Arc;

use slam_osu::hit_events::HitErrorSummary;
use slam_osu::mods::GameplayMod;
use slam_ui::i18n::FluentArgs;
use slam_ui::player_loader::{
    BEATMAP_OFFSET_RANGE, BEATMAP_OFFSET_ROW, CARD_MODS, LoaderCard, LoaderEvent, LoaderLayout,
    LoaderOffset, PlayerLoader, QuickGroup, QuickRow, STABLE_STORYBOARD_ROW, STABLE_VIDEO_ROW,
};
use slam_ui::settings_screen::{RowValue, RowWidget, SettingsInput};
use slam_ui::song_select::ScoreMods;
use slam_ui::theme::Animations;

use super::rows::Row;
use super::*;
use crate::menu_sounds::MenuSound;

/// The last play of a beatmap that can be matched: the offset it was played with, its median
/// hit error, milliseconds, negative when early, and its unstable rate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LastPlay {
    pub(crate) offset: f64,
    pub(crate) median: f64,
    pub(crate) unstable_rate: f64,
}

impl LastPlay {
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/PlayerSettings/BeatmapOffsetControl.cs (computeSuggestedOffset)
    /// The offset that would have centred the play: a late player (positive error) has a
    /// smaller one, so that objects come later; an unsteady play moves it less. Whole
    /// milliseconds, in the slider's range.
    pub(crate) fn suggested(&self) -> f64 {
        const UR_CUTOFF: f64 = 90.0;
        const FACTOR: f64 = -0.0116;
        let damped = if self.unstable_rate >= UR_CUTOFF {
            (FACTOR * (self.unstable_rate - UR_CUTOFF)).exp()
        } else {
            1.0
        };
        (self.offset - self.median * damped)
            .round()
            .clamp(-BEATMAP_OFFSET_RANGE, BEATMAP_OFFSET_RANGE)
    }
}

/// The quick settings, top to bottom.
const QUICK: [(Row, QuickGroup); 10] = [
    (Row::Dim, QuickGroup::Visual),
    (Row::Gamma, QuickGroup::Visual),
    (Row::CursorSize, QuickGroup::Visual),
    (Row::BeatmapSkins, QuickGroup::Visual),
    (Row::BeatmapColours, QuickGroup::Visual),
    (Row::MusicVolume, QuickGroup::Audio),
    (Row::HitsoundVolume, QuickGroup::Audio),
    (Row::BeatmapHitsounds, QuickGroup::Audio),
    (Row::GlobalOffset, QuickGroup::Offset),
    (Row::MouseButtons, QuickGroup::Input),
];

/// The quick settings of the screen before play in stable's interface, on its bar, as stable
/// has them (ADR-0320): the background dim, then «Disable storyboard», «Ignore beatmap skin»,
/// «Ignore beatmap hitsounds» and «Disable video». SLAM has no storyboards or videos yet:
/// those two rows are shown greyed.
const STABLE_QUICK: [Option<Row>; 5] = [
    Some(Row::Dim),
    None,
    Some(Row::BeatmapSkins),
    Some(Row::BeatmapHitsounds),
    None,
];

/// The quick settings of stable's screen before play with their widgets at `settings`'
/// values. Allocates (navigation).
pub(crate) fn stable_quick_rows(rows: &Rows, settings: &Settings) -> Vec<QuickRow> {
    let mut stand_ins = [STABLE_STORYBOARD_ROW, STABLE_VIDEO_ROW].into_iter();
    STABLE_QUICK
        .iter()
        .filter_map(|&row| {
            let Some(row) = row else {
                return Some(QuickRow {
                    row: stand_ins.next()?,
                    group: QuickGroup::Visual,
                    widget: RowWidget::Toggle(slam_ui::widgets::Toggle::new(true)),
                });
            };
            let widget = rows.quick_widget(row, settings)?;
            let index = Row::ALL.iter().position(|r| *r == row)?;
            Some(QuickRow {
                row: index as u16,
                group: QuickGroup::Visual,
                widget,
            })
        })
        .collect()
}

/// How much darker the scene gets going from the song select to the play: the song select's
/// dim to the play's (ADR-0246).
fn scene_dim(settings: &Settings) -> f32 {
    let song = settings.song_select.background_dim as f32;
    let play = settings.gameplay.dim as f32;
    if song >= 1.0 {
        0.0
    } else {
        (1.0 - (1.0 - play) / (1.0 - song)).clamp(0.0, 1.0)
    }
}

/// The quick settings of the screen before play with their widgets at `settings`' values,
/// and the beatmap's offset at `beatmap_offset`, first in the offset's card. Allocates
/// (navigation).
pub(crate) fn quick_rows(rows: &Rows, settings: &Settings, beatmap_offset: f64) -> Vec<QuickRow> {
    let mut quick: Vec<QuickRow> = QUICK
        .iter()
        .filter_map(|&(row, group)| {
            let widget = rows.quick_widget(row, settings)?;
            let index = Row::ALL.iter().position(|r| *r == row)?;
            Some(QuickRow {
                row: index as u16,
                group,
                widget,
            })
        })
        .collect();
    let at = quick
        .iter()
        .position(|r| r.group == QuickGroup::Offset)
        .unwrap_or(quick.len());
    quick.insert(
        at,
        QuickRow {
            row: BEATMAP_OFFSET_ROW,
            group: QuickGroup::Offset,
            widget: RowWidget::Slider(slam_ui::widgets::Slider::new(
                -BEATMAP_OFFSET_RANGE,
                BEATMAP_OFFSET_RANGE,
                1.0,
                beatmap_offset,
            )),
        },
    );
    quick
}

impl ShellState {
    /// The screen before play for difficulty `difficulty` of set `set`; without it (the
    /// setting off), the darkened scene that stands in for it (ADR-0246). Allocates the
    /// card's texts (navigation).
    pub(super) fn enter_loader(
        &mut self,
        set: usize,
        difficulty: usize,
        now_ns: u64,
    ) -> Option<Nav<AppScreen>> {
        if !self.settings.gameplay.player_loader {
            // The scene darkens from the song select's dim to the play's.
            let dim = scene_dim(&self.settings);
            return Some(Nav::Push(AppScreen::Loader(PlayerLoader::direct(
                dim, now_ns,
            ))));
        }
        let row = self.song_select.list().sets.get(set)?;
        let diff = row.difficulties.get(difficulty)?;
        let file = self.files.get(set)?.get(difficulty)?;
        let base = Difficulty {
            drain_rate: file.drain_rate.clamp(0.0, 10.0),
            circle_size: file.circle_size.clamp(0.0, 10.0),
            overall_difficulty: file.overall_difficulty.clamp(0.0, 10.0),
            approach_rate: file.approach_rate.clamp(0.0, 10.0),
            slider_multiplier: 1.0,
            slider_tick_rate: 1.0,
        };
        let shown = adjusted_display_difficulty(base, &self.selected_mods);
        let columns = mod_columns(self.rules);
        let mods = ScoreMods::from_acronyms(self.selected_mods.mods().iter().map(|m| m.acronym()));
        let mut mod_details = [slam_ui::song_select::mod_select::TileDetail::None; CARD_MODS];
        for (detail, m) in mod_details.iter_mut().zip(self.selected_mods.mods()) {
            *detail = super::mod_choice::tile_detail(m);
        }
        let mut mod_kinds = [u8::MAX; CARD_MODS];
        for (kind, acronym) in mod_kinds.iter_mut().zip(mods.iter()) {
            if let Some(column) = columns.iter().position(|c| c.contains(&acronym)) {
                *kind = slam_ui::song_select::mod_select::column_kind(column) as u8;
            }
        }
        let map = self.file(set, difficulty).cloned();
        let offset = map.as_ref().map_or(0.0, |map| self.beatmap_offset(map));
        let last = map
            .as_ref()
            .and_then(|map| self.last_plays.get(map).copied());
        let offset_texts = self.offset_texts(last);
        self.loader_map = map;
        self.loader_key = self.loader_key.wrapping_add(1);
        self.loader_card = LoaderCard {
            key: self.loader_key,
            title: Arc::from(row.title.as_str()),
            artist: Arc::from(row.artist.as_str()),
            version: Arc::from(diff.version.as_str()),
            stars: diff.stars,
            stats: [
                shown.circle_size,
                shown.approach_rate,
                shown.overall_difficulty,
                shown.drain_rate,
            ],
            mods,
            mod_kinds,
            mod_details,
            offset: offset_texts,
        };
        // Stable's interface has its own screen: a bar of settings along the bottom, no card
        // (ADR-0320).
        let stable = self.settings.general.ui_style == crate::settings::UiStyle::Stable;
        let quick = if stable {
            stable_quick_rows(&self.rows, &self.settings)
        } else {
            quick_rows(&self.rows, &self.settings, offset)
        };
        self.close_popup();
        self.editing = Some(self.settings.clone());
        self.loader_editing = true;
        self.loader_dirty = false;
        let mut loader = if stable {
            PlayerLoader::stable(&quick, scene_dim(&self.settings), now_ns)
        } else {
            PlayerLoader::new(&quick, self.loader_collapsed, now_ns)
        };
        loader.set_suggestion(last.map(|last| last.suggested()));
        Some(Nav::Push(AppScreen::Loader(loader)))
    }

    /// The offset card's texts about `last`. Allocates (navigation).
    fn offset_texts(&self, last: Option<LastPlay>) -> LoaderOffset {
        let format = |key: &str, ms: f64| {
            let mut args = FluentArgs::new();
            args.set("ms", ms as i64);
            self.localizer
                .as_ref()
                .map_or_else(String::new, |l| l.format(key, Some(&args)).into_owned())
        };
        let Some(last) = last else {
            return LoaderOffset {
                note: Arc::from(format("player-loader-offset-none", 0.0)),
                ..LoaderOffset::default()
            };
        };
        let ms = last.suggested();
        let off = last.median.round().abs();
        let note = if off == 0.0 {
            "player-loader-offset-on-time"
        } else if last.median < 0.0 {
            "player-loader-offset-early"
        } else {
            "player-loader-offset-late"
        };
        LoaderOffset {
            button: Arc::from(format("player-loader-offset-match", ms)),
            matched: Arc::from(format("player-loader-offset-matched", ms)),
            note: Arc::from(format(note, off)),
        }
    }

    /// The offset of the beatmap file `map`: as the +/- keys in play or the screen before
    /// play left it, for the session.
    pub(super) fn beatmap_offset(&self, map: &PathBuf) -> f64 {
        self.beatmap_offsets.get(map).copied().unwrap_or(0.0)
    }

    /// A play of `map` left with `offset`; `timing` are the hit errors to match and the offset
    /// they were made at ([`PlaySession::timing`]), if there are any: without them the play
    /// before it stays, as lazer's. Allocates (navigation).
    pub(super) fn note_play_end(
        &mut self,
        map: PathBuf,
        offset: f64,
        timing: Option<(HitErrorSummary, f64)>,
    ) {
        if let Some((errors, offset)) = timing
            && let Some(median) = errors.median
        {
            let last = LastPlay {
                offset,
                median,
                unstable_rate: errors.unstable_rate.unwrap_or(0.0),
            };
            self.last_plays.insert(map.clone(), last);
        }
        self.beatmap_offsets.insert(map, offset);
    }

    /// The layout of the screen before play on top, if it is.
    pub(super) fn loader_layout(&self) -> Option<LoaderLayout> {
        let AppScreen::Loader(loader) = self.stack.top() else {
            return None;
        };
        Some(loader.layout(self.size[0], self.size[1], &self.theme))
    }

    /// Input for the screen before play; the navigation it asks for.
    pub(super) fn loader_input(&mut self, input: ScreenInput) -> Option<Nav<AppScreen>> {
        let layout = self.loader_layout()?;
        let AppScreen::Loader(loader) = self.stack.top_mut() else {
            return None;
        };
        let event = match input {
            ScreenInput::Common(SongSelectInput::PointerMove { x, y }) => {
                loader.pointer(x, y, &layout)
            }
            ScreenInput::Common(SongSelectInput::PointerPress { x, y }) => {
                loader.press(x, y, &layout)
            }
            ScreenInput::Release => loader.release(&layout),
            ScreenInput::Common(input) | ScreenInput::Repeat(input) => {
                let key = match input {
                    SongSelectInput::Left => SettingsInput::Left,
                    SongSelectInput::Right => SettingsInput::Right,
                    // They step a value being typed.
                    SongSelectInput::Up => SettingsInput::Up,
                    SongSelectInput::Down => SettingsInput::Down,
                    SongSelectInput::Scroll { lines } => SettingsInput::Scroll { lines },
                    SongSelectInput::Activate => SettingsInput::Activate,
                    SongSelectInput::Back => SettingsInput::Back,
                    SongSelectInput::DeselectMods | SongSelectInput::Erase => SettingsInput::Erase,
                    _ => return None,
                };
                loader.key(key, &layout)
            }
            _ => None,
        };
        match event? {
            LoaderEvent::Absorbed => None,
            LoaderEvent::Folded { collapsed } => {
                // Kept for the next time the screen comes in, until the game closes.
                let folded = collapsed.iter().filter(|c| **c).count();
                let before = self.loader_collapsed.iter().filter(|c| **c).count();
                self.loader_collapsed = collapsed;
                self.ui_sounds.push(if folded > before {
                    MenuSound::Collapse
                } else {
                    MenuSound::Expand
                });
                None
            }
            LoaderEvent::Changed { row, value } if row == usize::from(BEATMAP_OFFSET_ROW) => {
                self.ui_sounds.push(super::sound_watch::of_value(value));
                // The play starting reads it then: nothing is prepared again.
                if let (Some(map), RowValue::Slider(offset)) = (&self.loader_map, value) {
                    match self.beatmap_offsets.get_mut(map) {
                        Some(kept) => *kept = offset,
                        None => {
                            self.beatmap_offsets.insert(map.clone(), offset);
                        }
                    }
                }
                None
            }
            LoaderEvent::Changed { row, value } => {
                self.ui_sounds.push(super::sound_watch::of_value(value));
                if let Some(editing) = &mut self.editing {
                    self.rows.apply(editing, row, value);
                }
                self.loader_dirty = true;
                None
            }
            LoaderEvent::Back => {
                // The play being prepared is dropped.
                self.play_request = None;
                self.set_loading(false);
                self.commit_loader();
                Some(Nav::Pop)
            }
        }
    }

    /// Commits what the quick settings changed, when the screen goes another way.
    pub(super) fn commit_loader_now(&mut self) {
        self.commit_loader();
    }

    /// Commits what the quick settings changed, once.
    fn commit_loader(&mut self) {
        if !std::mem::take(&mut self.loader_editing) {
            return;
        }
        if commit_settings(
            &mut self.settings,
            &mut self.editing,
            &mut self.save_request,
        ) {
            self.settings_changed = true;
        }
    }

    /// Once per tick: the screen before play starts going when it may. A play prepared
    /// before the quick settings changed is asked for again with them.
    pub(super) fn tick_loader(&mut self, now_ns: u64) {
        let theme = self.theme;
        let dirty = self.loader_dirty;
        let AppScreen::Loader(loader) = self.stack.top_mut() else {
            return;
        };
        loader.advance(now_ns, &theme);
        if !loader.may_leave(now_ns, &theme) {
            return;
        }
        if dirty {
            loader.set_prepared(false, now_ns);
            self.loader_dirty = false;
            self.commit_loader();
            self.editing = Some(self.settings.clone());
            self.loader_editing = true;
            self.play_request = self.last_play;
            return;
        }
        loader.leave(now_ns);
        self.commit_loader();
    }

    /// The window's play host has the play prepared: the screen before play may go. A
    /// play that `starts_in_break` (its intro) shows its background lighter than its dim:
    /// the screen goes to that rather than to black (ADR-0249).
    pub fn set_play_prepared(&mut self, now_ns: u64, starts_in_break: bool) {
        // Cinema's background has no dim (lazer's `ModCinema.ApplyToPlayer`).
        let dim = if self.selected_mods.is_cinema() {
            0.0
        } else {
            self.settings.gameplay.dim as f32
        };
        let intro = (dim - slam_play::background::BREAK_LIGHTEN_AMOUNT).max(0.0);
        self.soft_start = starts_in_break.then_some(intro);
        let target = starts_in_break.then(|| {
            let song = self.settings.song_select.background_dim as f32;
            let play = intro;
            if song >= 1.0 {
                0.0
            } else {
                (1.0 - (1.0 - play) / (1.0 - song)).clamp(0.0, 1.0)
            }
        });
        if let AppScreen::Loader(loader) = self.stack.top_mut() {
            if let Some(target) = target {
                loader.set_out_dim(target);
            }
            loader.set_prepared(true, now_ns);
            // Without the card nothing holds the play: the logo goes at once (ADR-0246).
            if loader.is_direct() {
                loader.leave(now_ns);
            }
        }
    }

    /// Whether a prepared play may start at `now_ns`: at once, or once the screen before
    /// play has gone out.
    pub fn play_may_start(&self, now_ns: u64) -> bool {
        match self.stack.top() {
            AppScreen::Loader(loader) => loader.gone(now_ns, &self.theme),
            _ => true,
        }
    }

    /// The play comes in over the screen before play, in its place, out of the black the
    /// screen went to (ADR-0191): a plain fade, without the slide. At once when the
    /// animations are off.
    pub(super) fn replace_loader(&mut self, play: AppScreen, now_ns: u64) {
        let length_ns = self.theme.transition_ns(slam_ui::screen::TRANSITION_NS);
        if self.theme.animations != Animations::Off {
            self.stack.set_animations(Animations::Reduced, length_ns);
        }
        self.stack.navigate(Nav::Replace(play), now_ns);
        self.stack.set_animations(self.theme.animations, length_ns);
    }

    /// The card of the screen before play, for the snapshot.
    pub fn loader_card(&self) -> &LoaderCard {
        &self.loader_card
    }
}

#[cfg(test)]
mod tests;
