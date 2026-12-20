//! The main menu's Continue card follows the identity of the last started difficulty.

use slam_ui::menu::{MenuAction, MenuResumeSize, MenuView};

use super::language::ResumeTrack;
use super::{AppScreen, Nav, Navigated, ShellState};

#[derive(Default)]
pub(super) struct ResumeCard {
    keys: Option<(u64, u64)>,
    indices: Option<(usize, usize)>,
    pub track: Option<ResumeTrack>,
    size: Option<MenuResumeSize>,
}

impl ShellState {
    /// A play really started: record its difficulty, rather than a request that may fail.
    pub(super) fn record_last_play(&mut self) {
        let Some(file) = self.last_file.as_ref() else {
            return;
        };
        if self.settings.song_select.last_played.as_ref() != Some(file) {
            self.settings.song_select.last_played = Some(file.clone());
            if let Some(editing) = &mut self.editing {
                editing.song_select.last_played = Some(file.clone());
            }
            self.save_request = Some(Box::new(self.settings.clone()));
        }
        self.update_resume_availability();
    }

    /// Finds the saved file in the current library. Loading another folder or removing
    /// a difficulty hides the card; rescanning can restore it when the file returns.
    pub(super) fn update_resume_availability(&mut self) {
        let found = self
            .settings
            .song_select
            .last_played
            .as_ref()
            .and_then(|file| {
                let cached = self
                    .menu_resume
                    .indices
                    .filter(|&(set, difficulty)| self.file(set, difficulty) == Some(file));
                cached.or_else(|| {
                    self.files.iter().enumerate().find_map(|(set, files)| {
                        files.iter().position(|f| f.path == *file).map(|d| (set, d))
                    })
                })
            });
        let Some((set, difficulty)) = found else {
            self.menu_resume = ResumeCard::default();
            return;
        };
        self.menu_resume.indices = Some((set, difficulty));
        let Some(set) = self.song_select.list().sets.get(set) else {
            return;
        };
        let Some(difficulty) = set.difficulties.get(difficulty) else {
            return;
        };
        let keys = Some((set.key, difficulty.key));
        // The rating may only arrive after the initial library publication. Retain the
        // last played rating once known, even as the song select recalculates for other mods.
        if self.menu_resume.keys == keys
            && (difficulty.stars.is_none()
                || self
                    .menu_resume
                    .track
                    .as_ref()
                    .is_some_and(|track| track.star.is_some()))
        {
            return;
        }
        self.menu_resume.keys = keys;
        self.menu_resume.track = Some(ResumeTrack {
            title: format!("{} — {}", set.artist, set.title),
            detail: difficulty.version.clone(),
            star: difficulty.stars.map(|stars| format!("{stars:.2}")),
        });
        self.measure_resume_card();
    }

    /// The canonical card size only depends on the text and font style, so resizing the
    /// window and live changes to menu scale do not create new text layouts.
    pub(super) fn measure_resume_card(&mut self) {
        self.menu_resume.size = self.menu_resume.track.as_ref().and_then(|track| {
            let fonts = self.fonts.as_ref()?;
            let localizer = self.localizer.as_ref()?;
            let labels = track.labels(localizer);
            Some(MenuView::measure_resume(
                fonts.clone(),
                &self.theme,
                &labels,
            ))
        });
    }

    pub(super) fn sync_menu_resume(&mut self) {
        if let AppScreen::Menu(menu) = self.stack.top_mut() {
            menu.set_resume_size(self.menu_resume.size);
        }
    }

    /// Routes a menu action, also for the delayed transition after its Play button fills.
    pub(super) fn act_on_main_menu(&mut self, action: MenuAction, now_ns: u64) -> Navigated {
        match action {
            MenuAction::Play => self.navigate_screens(Nav::Push(AppScreen::SongSelect), now_ns),
            MenuAction::Continue => {
                if let Some((set, difficulty)) = self.menu_resume.keys
                    && self.song_select.select_difficulty_by_key(set, difficulty)
                {
                    if self.song_select.filter_choice() != self.settings.song_select.filter_choice()
                    {
                        self.save_filters();
                    }
                    return self.navigate_screens(Nav::Push(AppScreen::SongSelect), now_ns);
                }
                Navigated::Stay
            }
            MenuAction::Settings => {
                self.open_settings(now_ns);
                Navigated::Stay
            }
            MenuAction::Skins => {
                self.open_skin_builder(now_ns);
                Navigated::Stay
            }
            MenuAction::Exit => Navigated::Exit,
        }
    }
}
