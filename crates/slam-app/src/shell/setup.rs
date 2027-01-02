//! The links to the worker threads, given to the state when the game starts.

use super::*;

impl ShellState {
    /// A shell whose song select shows the selected difficulty's length, BPM and objects
    /// (ADR-0067); the difficulty values show without it.
    pub fn with_details(mut self, details: DetailsPicker) -> ShellState {
        self.details = Some(details);
        self
    }

    /// A shell whose song select shows the selected beatmap's background (ADR-0066).
    pub fn with_skin_cursor(mut self, link: crate::menu_cursor::SkinCursorLink) -> ShellState {
        self.skin_cursor = Some(link);
        self
    }

    /// A shell that follows the menu skin's results screen (ADR-0158).
    pub fn with_builder_link(mut self, link: crate::skin_builder::BuilderLink) -> ShellState {
        self.builder_link = link;
        self
    }

    pub fn with_ranking_link(mut self, link: crate::ranking_skin::RankingLink) -> ShellState {
        self.ranking_link = Some(link);
        self
    }

    pub fn with_preview_link(mut self, link: crate::skin_preview::PreviewLink) -> ShellState {
        self.preview_link = Some(link);
        self
    }

    pub fn with_backgrounds(mut self, backgrounds: BackgroundPicker) -> ShellState {
        self.backgrounds = Some(backgrounds);
        self
    }

    /// A shell whose song list shows thumbnails (ADR-0127).
    pub fn with_thumbnails(mut self, thumbnails: crate::thumbnails::Thumbnails) -> ShellState {
        self.thumbnails = Some(thumbnails);
        self
    }

    /// A shell that follows the `Skins` folder with this thread's help (ADR-0200).
    pub fn with_skin_watch(mut self, watch: crate::skin_watch::SkinWatch) -> ShellState {
        self.skin_watch = Some(watch);
        self
    }

    /// A shell whose song select shows what the library thread publishes; without a
    /// link, it says that no songs folder was given.
    pub fn with_songs(mut self, songs: SongsLink) -> ShellState {
        self.library_status = SongSelectStatus::Scanning { sets: 0 };
        self.song_select.set_status(self.library_status);
        self.songs = Some(songs);
        self
    }

    /// A shell that keeps itself up to date with this thread's help (ADR-0185).
    pub fn with_updater(mut self, updater: crate::update::Updater) -> ShellState {
        self.updates = updates::UpdatesSection::new(Some(updater));
        self
    }

    /// A shell whose screenshot hotkey asks `link`'s draw side for a frame and which shows
    /// the outcomes (ADR-0206).
    pub fn with_screenshots(mut self, link: crate::screenshots::Link) -> ShellState {
        self.screenshot_request = link.request();
        self.screenshot_encoding = link.encoding();
        self.screenshots = Some(link);
        self
    }

    /// A shell that imports the files dropped on the window (ADR-0169).
    pub fn with_imports(mut self, imports: crate::import::Imports) -> ShellState {
        self.imports = Some(imports);
        self
    }

    /// A shell whose settings screen lists the skin folders `skins` as the library thread
    /// would (ADR-0064): the screenshots' skin list.
    pub fn with_skins(mut self, mut skins: Vec<String>) -> ShellState {
        self.rows.swap_skins(&mut skins);
        self.measure_pin_menu();
        self.sync_presets();
        self
    }

    /// A shell whose frame rates follow the display of the window `refresh` is of.
    pub fn with_window_refresh(mut self, refresh: slam_input::WindowRefresh) -> ShellState {
        self.window_refresh = refresh;
        self.follow_refresh_rate();
        self
    }

    /// A shell whose settings screen lists the displays the window reports (ADR-0072).
    pub fn with_displays(mut self, displays: ListsLink) -> ShellState {
        self.displays = Some(displays);
        self
    }

    /// A shell that opens `data_dir` from the General section's button.
    #[cfg(test)]
    pub(super) fn with_data_dir(mut self, data_dir: Option<std::path::PathBuf>) -> ShellState {
        self.data_dir = data_dir;
        self
    }

    /// A shell whose player starts from these playlists (loaded at startup).
    pub fn with_playlists(mut self, playlists: crate::playlists::Playlists) -> ShellState {
        self.next_track = NextTrack::new(playlists);
        self
    }

    /// A shell for a window started with `settings`.
    pub fn with_settings(mut self, settings: Settings) -> ShellState {
        self.rows = Rows::new(&settings);
        self.settings = settings;
        self.sync_rules();
        self.refresh_pins();
        self.sync_presets();
        self.song_select
            .set_filter_choice(&self.settings.song_select.filter_choice());
        // The mod panel's multipliers, before a mod is first picked.
        self.sync_mod_flags();
        // Named here, not on the first tick.
        self.name_hint_key();
        self
    }

    /// A shell that measures the settings panel's hints with `fonts`, so that a toggle's row
    /// is as tall as its hint's lines.
    pub fn with_fonts(mut self, fonts: Arc<FontRegistry>) -> ShellState {
        self.edit_measure = Some(slam_ui::settings_screen::EditMeasure::new(
            Arc::clone(&fonts),
            &self.theme,
        ));
        self.search_measure = Some(slam_ui::song_select::SearchMeasure::new(
            Arc::clone(&fonts),
            &self.theme,
        ));
        self.fonts = Some(fonts);
        self.measure_pin_menu();
        self
    }

    /// A shell that copies to and pastes from the system clipboard through `clipboard`.
    pub fn with_clipboard(mut self, clipboard: slam_input::Clipboard) -> ShellState {
        self.clipboard = clipboard;
        self
    }

    /// A shell whose settings screen offers the output devices the backend lists (#286).
    pub fn with_devices(mut self, devices: Vec<slam_audio::DeviceInfo>) -> ShellState {
        self.rows
            .set_devices(devices, self.settings.audio.device.as_deref());
        self
    }

    /// A shell that knows where the pointer is on the desktop (the window's pointer handle),
    /// for the pen dot of the tablet page.
    pub fn with_pointer(mut self, pointer: slam_input::PointerWatch) -> ShellState {
        self.menu_focus_losses = pointer.keyboard_focus_losses();
        self.pointer = Some(pointer);
        self
    }
}
