//! The window with the screens (ADR-0044): the main menu, the song select and the play,
//! prepared on worker threads (ADR-0045). Opened by `slam-app` without a command. Console
//! output is not localised; UI text is.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use slam_audio::{
    AudioPosition, Backend, MixerConfig, MixerHandle, MusicConfig, MusicEvent, MusicPlayer,
    MusicPosition, Sample, StreamConfig, StreamCounters, TrackSource, VoiceGroup, VoiceId,
    VoiceParams,
};
use slam_engine::clock::now_ns;
use slam_engine::{
    Draw, DrawRateControl, Engine, EngineConfig, EngineShared, FrameInfo, TickInfo, Update,
    UpdateRateControl,
};
use slam_input::{
    CursorVisibility, InputEvent, InputKind, InputWindow, MouseButton, MouseSettings, TextInput,
    TickMapper, WinKeyBlock, WindowScale, WindowSettings, WindowState, event_ring, sdl_ticks_ns,
};
use slam_osu::mods::{
    APPROACH_RATE_STEP, Mod, ModSet, ModType, SPEED_STEP, SliderBounds, SpeedHotkeys,
    change_approach_rate, mods_for, second_page_mods_for,
};
use slam_osu::statistics::{adjusted_display_difficulty, round_bpm};
use slam_osu::{Difficulty, RulesProfile};
use slam_play::input::Input;
use slam_play::menu_overlay::MenuCues;
use slam_play::{
    Bindings, LiveInput, Offsets, PlaySession, PlaySnapshot, PlayState, PlayfieldLayout,
};
use slam_render::atlas::AtlasRegion;
use slam_render::blur::Blur;
use slam_render::shape::{SHAPE_LAYOUT, ShapeBatch};
use slam_render::sprite::{Affine, DEFAULT_SLOTS, Projection, SpriteBatch, SpriteRenderer};
use slam_render::textures::{TextureId, Textures};
use slam_render::upload::{TextureLoaderConfig, TextureState, TextureUploads, texture_loader};
use slam_render::{Color, Device, Extent, ScissorRect, TextureFormat, shaders};
use slam_text::{FontRegistry, GlyphAtlasConfig, GlyphCache, glyph_atlas};
use slam_ui::choreography::{LogoFlight, LogoPlace};
use slam_ui::cursor::CursorStyle;
use slam_ui::i18n::Localizer;
use slam_ui::intro::{Intro, IntroFrame, IntroKind, IntroSnapshot, IntroView};
use slam_ui::menu::{MainMenu, MenuInput, MenuLayout, MenuSnapshot, MenuView};
use slam_ui::results::stable::StableArt;
use slam_ui::results::{
    Results, ResultsAction, ResultsData, ResultsInput, ResultsLayout, ResultsMods, ResultsSnapshot,
    ResultsView, StatKind,
};
use slam_ui::screen::{MAX_LAYERS, Nav, Navigated, Pose, ScreenStack, Stage};
use slam_ui::settings_screen::panel::{
    PanelMotion, panel_layout, panel_pose, panel_width, push_backdrop, screen_shift,
};
use slam_ui::settings_screen::{
    KeyValue, RowWidget, SettingsAction, SettingsInput, SettingsLayout, SettingsPagePosition,
    SettingsScreen, SettingsSnapshot, SettingsView,
};
use slam_ui::song_select::{
    BeatmapDetails, DetailStats, ModColumns, ModSelect, ScoreRow, SettingValue, SongFilter,
    SongList, SongSelect, SongSelectAction, SongSelectInput, SongSelectLayout, SongSelectSnapshot,
    SongSelectStatus, SongSelectView, TileDetail,
};
use slam_ui::song_select::{MAX_VISIBLE_ROWS, RowThumb, Thumbs};
use slam_ui::theme::{CursorFx, Theme};
use slam_ui::volume::{
    Levels, MAX_VOLUME_GLYPHS, MAX_VOLUME_SHAPES, VolumeFrame, VolumeLayout, VolumeMixer,
    VolumeView,
};
use slam_ui::widgets::DropdownView;

use crate::backend::{self as render, Opened, WindowKind, WithBackend};
use crate::backgrounds::{
    BackgroundFade, BackgroundPicker, BackgroundSource, BackgroundTarget, MAX_BACKGROUNDS,
    SELECTION_DEBOUNCE_NS,
};
use crate::details::DetailsPicker;
use crate::displays::{ListsLink, ShownViews};
use crate::dropdown_views::DropdownViews;
use crate::loader::{LoaderConfig, LoaderLink, PlayOptions, SceneTrash, Trash};
use crate::multipliers;
use crate::play::fps::{
    AudioFeed, AudioMeter, AudioReading, FpsDisplay, FpsOverlay, FpsSource, MAX_FPS_GLYPHS,
};
use crate::play::pack_size;
use crate::play::scene::{CHANNELS, PlayScene, PlaySettings, Prepared, SceneGpu};
use crate::replays::{ReplayBeatmap, ReplayJob};
use crate::settings::model::ModHotkeyStyle;
use crate::settings::saver::SaveLink;
use crate::settings::{Combo, Dirs, InputSettings, KeySlot, MenuBackground, Mods, Settings};
use crate::songs::{FolderChange, SongFiles, SongsLink};

mod audio_log;
mod audio_trouble;
mod blur;
mod data_move;
mod draw_rate;
mod file_assoc;
mod host;
mod host_music;
mod hud_editor;
mod hud_layouts;
mod input;
mod intro;
mod keybinds;
pub(crate) mod language;
mod library;
pub(crate) mod live;
mod look_fade;
mod main_menu;
mod menu_music;
mod mod_choice;
pub(crate) mod mod_panel;
mod mod_presets;
pub(crate) mod mod_settings;
mod navigation;
pub mod next_track;
mod notifications;
mod opener;
mod otd;
mod output;
mod panel;
pub(crate) mod player_loader;
pub mod queue;
mod recovery;
mod reskin;
pub(crate) mod results;
mod results_layouts;
pub(crate) mod rows;
mod run;
mod scale_motion;
mod scene_look;
mod scores;
mod setup;
mod skin_builder;
mod skin_keys;
mod skin_manage;
mod sound_watch;
mod sounds_page;
mod tick;
mod toolbar;
mod ui_sounds;
mod update;
mod updates;
mod view;
mod volume;
mod welcome;

pub use draw_rate::DrawRateSwitch;
pub use intro::IntroEvents;
pub use live::play_options;
pub use mod_choice::mod_columns;
pub(crate) use mod_choice::mod_templates;
pub use otd::Demo as TabletDemo;
pub use run::{GameArgs, USAGE, interface_theme, load_settings, parse_args, run};
pub(crate) use tick::PlayerView;
pub use tick::{LayerSnapshot, PanelView, ScreenView, ShellSnapshot};
pub(crate) use welcome::WelcomePreview;

use audio_trouble::AudioTrouble;
use blur::{
    BlurKey, BlurSlot, blur_backgrounds, blurred_region, push_around, toolbar_glass_height,
};
use host::{
    Ending, MissPreview, Pending, PlayHost, PlayInput, open_audio, output_devices, silent_audio,
    style_menu,
};
use host_music::background_source;
use input::{
    CLASSIC_MOD_HOTKEYS, KEY_A, KEY_BACKSPACE, KEY_DELETE, KEY_DOWN, KEY_END, KEY_ENTER,
    KEY_ESCAPE, KEY_HOME, KEY_KEYPAD_ENTER, KEY_LEFT, KEY_RIGHT, KEY_SPACE, KEY_TAB, KEY_UP,
    MOD_HOTKEY_ROWS, ScreenInput, hotkey_of, menu_input, mods_of, results_input, settings_input,
    track, without_side_buttons,
};
use language::{LanguageSwap, LanguageViews};
use library::{ChipFit, FilterFit, PasteTarget, moved_to};
use live::{AppliedUpdateRate, AppliedVolumes, Volumes};
use menu_music::{MenuMusic, Picked, Want};
use mod_choice::SELECTED_MODS_CAPACITY;
use navigation::{
    choreographs, flying_logo_centre, menu_song_progress, play_over, shown_logo,
    unchoreographed_fade,
};
use next_track::{NextTrack, PlayerCommand};
use opener::{AppOpener, OpenOutput};
use output::{DeviceList, OutputLink, Request};
use panel::{Panel, commit_settings};
use reskin::{Reskin, Retiring};
use run::GLYPH_WARM_TIMEOUT;
use scale_motion::ScaleMotion;
use scene_look::{
    HeldPreview, LeavingLook, SceneReveal, StillPicture, retire, retire_incoming, retire_look,
    retire_preview,
};
use update::Shell;
use view::{
    FULL_THUMB_MIN_HEIGHT, LEAVE_MUSIC_MS, MAX_GLYPH_SPRITES, MAX_INTRO_OUTLINES, MAX_SHAPES,
    Resources, View,
};

#[cfg(test)]
use host::{Audio, blocks_win_key, menu_style, pick_backend, pick_device};
#[cfg(test)]
use host_music::random_track;
#[cfg(test)]
use input::{
    KEY_F1, KEY_F3, KEY_F4, KEY_F5, KEY_LEFT_ALT, KEY_LEFT_CTRL, KEY_LEFT_SHIFT, KEY_PAGE_DOWN,
    KEY_PAGE_UP, KEY_R, KEY_RIGHT_CTRL, KEY_RIGHT_SHIFT, mod_hotkey,
};
#[cfg(test)]
use intro::INTRO_MAX_WAIT_NS;
#[cfg(test)]
use library::song_rows_wanted;
#[cfg(test)]
use navigation::{ScreenKind, after_play, storyboard};
#[cfg(test)]
use panel::reset_all;
#[cfg(test)]
use run::{interface_localizer, with_songs};

/// Whether `name` is the name of a settings row that can be pinned to the toolbar
/// (ADR-0168): the settings file keeps only these.
pub fn is_setting_name(name: &str) -> bool {
    rows::Row::from_name(name).is_some_and(rows::Row::pinnable)
}

/// The names of the rows that can be pinned. For tests.
#[doc(hidden)]
pub fn pinnable_setting_names() -> impl Iterator<Item = String> {
    rows::Row::ALL
        .into_iter()
        .filter(|row| row.pinnable())
        .map(|row| row.name().to_owned())
}

pub use rows::{Row, Rows, SECTIONS, round_for_save};
pub use updates::TOAST_READY as TOAST_UPDATE_READY;

/// How long the window must stay still before a size, display or position it reported
/// is saved (ADR-0073).
const WINDOW_SAVE_DELAY_NS: u64 = 500_000_000;

/// The application's screens, as the update thread holds them. The song select's state
/// lives in [`ShellState`]: its list and selection outlast a visit.
// The menu's logo keeps its visualiser's bars inline (ADR-0186): a box would allocate
// whenever the stack is cloned.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum AppScreen {
    Menu(MainMenu),
    SongSelect,
    /// The play of this id; its state lives with the window's audio, outside
    /// [`ShellState`].
    Play(u64),
    /// The score of a passed play.
    Results(Results),
    /// The screen before play (ADR-0190), while the play is prepared.
    Loader(slam_ui::player_loader::PlayerLoader),
    /// The skin builder (ADR-0193).
    SkinBuilder(Box<slam_ui::skin_builder::SkinBuilder>),
    /// The HUD layouts (ADR-0195).
    HudLayouts(Box<slam_ui::hud_screen::HudScreen>),
    /// The HUD layout editor (ADR-0252).
    HudEditor(Box<slam_ui::hud_editor::EditorScreen>),
}

/// The update logic without the window: input to navigation to snapshot.
pub struct ShellState {
    stack: ScreenStack<AppScreen>,
    /// The logo flying between screens (ADR-0210), until it lands.
    logo_flight: Option<LogoFlight>,
    /// Length of the running storyboard in its own ms (speed 1), for the screens without
    /// one of their own (ADR-0210).
    storyboard_ms: f32,
    theme: Theme,
    /// Layouts in pixels, the unit the draw thread lays out in.
    layout: MenuLayout,
    song_layout: SongSelectLayout,
    /// What the filter boxes of `song_layout` were fitted for (ADR-0237).
    filter_fit: Option<FilterFit>,
    chip_fit: Option<ChipFit>,
    /// The scale and language the mod panel's tiles were measured in (ADR-0242).
    mod_fit: Option<(u32, u64)>,
    /// The skin the mod panel's save form was last told is in use (ADR-0242).
    skin_in_use: Option<Option<String>>,
    results_layout: ResultsLayout,
    /// The skin builder's layout (ADR-0193).
    builder_layout: slam_ui::skin_builder::BuilderLayout,
    /// The skin builder's thread and what it last answered (ADR-0193).
    builder_link: crate::skin_builder::BuilderLink,
    builder: skin_builder::BuilderSide,
    /// The HUD layouts' thread, last list and pictures (ADR-0195).
    layouts_link: crate::hud_layouts::worker::LayoutsLink,
    layouts_store: Option<crate::hud_layouts::LayoutStore>,
    layouts: hud_layouts::LayoutsSide,
    /// The layout editor's (ADR-0252).
    editor: hud_editor::EditorSide,
    /// The results layouts' thread, list and pictures (ADR-0301).
    results_layouts: Box<results_layouts::ResultsSide>,
    /// The settings' results layouts button was pressed: the screen opens after the input.
    results_layouts_request: bool,
    /// The settings panel comes back when the screen its button opened closes.
    back_to_settings: bool,
    /// The settings' HUD layouts button was pressed: the screen opens after the input.
    layouts_request: bool,
    /// The update tick the builder's snapshot carries.
    builder_seq: u32,
    /// The settings' skin builder button was pressed: the builder opens after the input.
    builder_request: bool,
    /// The sizes of the skin's results images when the results are in the skin's look: their
    /// buttons are elsewhere then and the screen scrolls (ADR-0161).
    ranking_art: Option<StableArt>,
    settings_layout: SettingsLayout,
    song_select: SongSelect,
    /// The library's end, without a songs folder `None`.
    songs: Option<SongsLink>,
    /// New display lists for the settings screen (ADR-0072); `None` in tests.
    displays: Option<ListsLink>,
    /// The refresh rate of the display the window is on.
    window_refresh: slam_input::WindowRefresh,
    /// The `.osu` files of the song select's list, by set and difficulty.
    files: Arc<SongFiles>,
    /// The lists before the first publication, kept so that replacing them frees nothing
    /// on the update thread.
    _empty: (Arc<SongList>, Arc<SongFiles>, Arc<str>),
    /// The songs folder as the settings row shows it; empty without one. Replaced only when
    /// the text changes.
    songs_folder: Arc<str>,
    /// What the library thread said last; a load in progress shows over it.
    library_status: SongSelectStatus,
    /// A difficulty is being prepared to play.
    loading: bool,
    /// A difficulty to prepare, not yet taken by [`ShellState::take_play_request`].
    play_request: Option<(usize, usize)>,
    /// The `.osu` file of the last play asked for from the song select: what Retry plays.
    last_file: Option<PathBuf>,
    /// Where the results details come back to (ADR-0248): the loader's for plays, the
    /// threads' for saved scores.
    details_tx: std::sync::mpsc::Sender<crate::results_detail::DetailMessage>,
    details_rx: std::sync::mpsc::Receiver<crate::results_detail::DetailMessage>,
    /// A play's detail that came before its results screen.
    pending_detail: Option<(u64, Arc<slam_ui::results::board::ResultsDetail>)>,
    /// The replay files of the last results screens, by their data's id.
    results_replays: Vec<(u64, PathBuf)>,
    /// The replays of practiced attempts by results screen, for the miss browser's preview
    /// only, with where practice started them (ADR-0265): the newest 8.
    results_practice: Vec<(u64, PathBuf, Option<f64>)>,
    /// The beatmaps of the last results screens, by their data's id (ADR-0249).
    results_maps: Vec<(u64, PathBuf)>,
    /// Where the loader sends the miss browser's previews (ADR-0249).
    previews_tx: std::sync::mpsc::Sender<crate::miss_preview::PreviewMessage>,
    previews_rx: std::sync::mpsc::Receiver<crate::miss_preview::PreviewMessage>,
    /// The preview shown or asked for last: its request id (0: none asked, the saved
    /// cursor plays), the results' id and the miss.
    preview_asked: Option<(u64, u64, usize)>,
    preview_next: u64,
    /// A preview request the play host has not sent yet.
    preview_request: Option<crate::miss_preview::PreviewRequest>,
    /// Every results screen's data stays here until a navigation finds this the last
    /// reference: the update tick and the snapshot buffers only change counts, never free.
    held_results: Vec<Arc<ResultsData>>,
    /// The beatmap line of `last_file` for the results.
    last_title: String,
    /// The mapper and star rating of the last play asked for (ADR-0161).
    last_info: results::PlayInfo,
    /// The results ask to play `last_file` again, not yet taken by
    /// [`ShellState::take_retry_request`].
    retry_request: bool,
    /// The id of the last score opened from the song select's list.
    viewed_id: u64,
    /// The results went back to the song select: the track they played on stops, not yet
    /// taken by [`ShellState::take_track_stop`].
    track_stop: bool,
    /// The settings screen opened: its device list is to be made again (ADR-0089), not yet
    /// taken by [`ShellState::take_device_list_request`].
    device_list_request: bool,
    /// A Feedback row was pressed: the page to open, not yet taken by
    /// [`ShellState::take_feedback_request`].
    feedback_request: Option<crate::feedback::Kind>,
    /// The game's data folder, opened by the General section's button; none when the
    /// platform has no data directory.
    data_dir: Option<std::path::PathBuf>,
    /// Raised by the screenshot hotkey, taken by the draw thread (ADR-0206).
    screenshot_request: Arc<AtomicBool>,
    /// The format and quality the draw side reads with the request (ADR-0206).
    screenshot_encoding: Arc<std::sync::atomic::AtomicU32>,
    /// What became of the screenshots; none without the saver thread.
    screenshots: Option<crate::screenshots::Link>,
    /// The settings in force: what the file said, then what the settings screen committed.
    settings: Settings,
    /// The options of the settings screen's dropdowns, fixed for the run.
    rows: Rows,
    /// The rate the audio output runs at, 0 until it is known: the settings' latency line.
    audio_rate: u32,
    /// The fonts the settings panel's hints are measured with, to size its rows.
    fonts: Option<Arc<FontRegistry>>,
    /// Measures the settings panel's text fields for the pointer and the scrolling.
    edit_measure: Option<slam_ui::settings_screen::EditMeasure>,
    /// Measures the song select's search text for its pointer (ADR-0237).
    search_measure: Option<slam_ui::song_select::SearchMeasure>,
    /// Copies to and pastes from the system clipboard (through the window's thread).
    clipboard: slam_input::Clipboard,
    /// Whose paste the clipboard is reading for: the text goes back to it, not to whatever
    /// is on top by the time it arrives (the panel may have closed meanwhile).
    paste_target: PasteTarget,
    /// The "Tablet" section: OpenTabletDriver through its daemon (ADR-0166).
    otd: otd::OtdSection,
    /// The window's pointer and place on the desktop, for the tablet page's pen dot.
    pointer: Option<slam_input::PointerWatch>,
    menu_focus_losses: u32,
    /// The settings being edited while the screen is open; committed when it closes.
    editing: Option<Settings>,
    /// Settings to write to the file, not yet taken by [`ShellState::take_save_request`].
    save_request: Option<Box<Settings>>,
    /// The volume overlay (ADR-0145): it changes the audio levels of `settings`.
    volume: VolumeMixer,
    /// The toast of the last saved replay and its file (ADR-0154).
    toast: slam_ui::toast::Toast,
    toast_path: Option<PathBuf>,
    /// The practice key while it is held over the play (ADR-0265).
    practice_key: Option<Input>,
    /// How far the play's interface is hidden, 0 to 1, on its way to 0 or 1 since the
    /// player last pressed its key (lazer's `ToggleInGameInterface`, Shift+Tab). Kept for
    /// the next plays of this run, as stable keeps it.
    hud_hidden: slam_ui::anim::Towards,
    /// How far the window is out of focus, 0 to 1, easing: the music goes quieter by it.
    unfocused: slam_ui::anim::Towards,
    notifications: notifications::NotificationSide,
    /// The data folder on its way to another place (ADR-0270).
    data_move: data_move::DataMoveSide,
    /// What happened to the audio output, to tell the player (ADR-0318).
    audio_trouble: Option<(AudioTrouble, output::Reason)>,
    /// The settings closed: without an output the host asks for one again (ADR-0318).
    settings_closed: bool,
    /// The welcome window over the screens (ADR-0269).
    welcome: welcome::WelcomeSide,
    /// What the skin toast says, and the xorshift that picks the random skin (ADR-0201).
    toast_text: slam_ui::toast::ToastText,
    skin_rng: u64,
    skin_osd: slam_ui::skin_osd::SkinOsd,
    /// The key bound to the settings and its name, for the key hints.
    hint_key: (Option<crate::settings::model::Combo>, Arc<str>),
    /// The menus' toolbar (ADR-0168), whether its popup edits a copy of the settings
    /// (`editing`) to commit on closing, and the clock it shows: minutes into the local day,
    /// read again at `clock_at_ns`.
    toolbar: slam_ui::toolbar::Toolbar,
    toolbar_chip_text: slam_ui::toolbar::ChipTextWidths,
    toolbar_drag: Option<toolbar::Drag>,
    /// The positions the items make for the dragged one while it is held: the others ease
    /// to them (live parting, ADR-0235). Replaces the saved positions until the drop.
    toolbar_parting: Option<slam_ui::toolbar::ToolbarPositions>,
    /// The bar's items on their way to their places, and how far they are (ADR-0235).
    toolbar_ease: slam_ui::toolbar::ItemEase,
    toolbar_shift: [f32; slam_ui::toolbar::ITEM_COUNT],
    toolbar_thrown: Option<slam_ui::toolbar::ThrownPin>,
    toolbar_selected_pin: Option<u16>,
    toolbar_pin_pulse: Option<(u16, u64)>,
    toolbar_pin_feedback: Option<(usize, u64)>,
    popup_editing: bool,
    /// The screen before play edits a copy of the settings (ADR-0190).
    loader_editing: bool,
    /// Its quick settings changed after the play was asked for.
    loader_dirty: bool,
    /// Its card, and a counter that tells one card from the next.
    loader_card: slam_ui::player_loader::LoaderCard,
    loader_key: u64,
    /// Its groups folded to their headers, kept until the game closes (ADR-0246).
    loader_collapsed: [bool; slam_ui::player_loader::GROUPS],
    /// Beatmap offsets by beatmap file, until the app quits (stored with the library in
    /// #175), and the last play of each that its offset can be matched to.
    beatmap_offsets: HashMap<PathBuf, f64>,
    last_plays: HashMap<PathBuf, player_loader::LastPlay>,
    /// The beatmap file of the screen before play.
    loader_map: Option<PathBuf>,
    /// The difficulty last played from the song select.
    last_play: Option<(usize, usize)>,
    /// The play about to start, or started, out of the screen before play in its intro:
    /// its background's dim there (ADR-0249). The draw side shows that background until
    /// the play's scene is in, rather than black.
    soft_start: Option<f32>,
    clock: u16,
    clock_at_ns: u64,
    /// How far the toolbar is in (ADR-0178), and the music player's state: what plays, the
    /// texts of its set (by the set's key) and what the player asked for since the shell
    /// last took it.
    toolbar_slide: slam_ui::toolbar::Slide,
    toolbar_auto_until: u64,
    toolbar_pointer_seen: bool,
    now_playing: slam_ui::toolbar::NowPlayingFrame,
    now_text: slam_ui::toolbar::NowPlayingText,
    /// The playing track's text widths (the target of `now_text.widths`, which eases).
    now_widths: [f32; 2],
    /// Width of the "nothing is playing" line at the design size.
    nothing_width: f32,
    now_width_ease: slam_ui::toolbar::WidthEase,
    /// The player's size and the pill's position, easing to the settings' (ADR-0233).
    now_look_ease: slam_ui::toolbar::WidthEase,
    now_key: Option<u64>,
    /// The player's texts must be measured again (the theme changed).
    now_stale: bool,
    /// The player model last published to the toolbar: the picker's revision.
    player_revision: u64,
    /// What else the model follows (ADR-0234): the playlist whose card is open, the map
    /// selected on the song select and the track that plays.
    player_view: PlayerView,
    music_commands: toolbar::MusicCommands,
    /// What the player asked of the queue and the playlists since the shell last took it.
    player_commands: Vec<PlayerCommand>,
    /// The queue, the playlists and the rules for the next track (ADR-0232): here and not
    /// in the audio host, so that they work without an audio output.
    next_track: NextTrack,
    /// Picks the menu's random tracks and shuffles (xorshift).
    rng: u64,
    /// Files dropped on the window and the thread that imports them (ADR-0169).
    imports: Option<crate::import::Imports>,
    /// The file associations' thread and offer (ADR-0204).
    assoc: file_assoc::AssocSide,
    /// The self-updater's state (ADR-0185).
    updates: updates::UpdatesSection,
    /// An install finished: the window closes and the new build starts.
    quit_request: bool,
    /// The mods the next play takes: they outlast a play and the results, and are not saved.
    selected_mods: ModSet,
    /// The rules profile the mod panel is laid out for (ADR-0150): the settings' choice, followed
    /// by [`ShellState::sync_rules`]. A play in progress keeps the one it started with.
    rules: RulesProfile,
    /// The panel's mods with default settings, by column and tile: a toggle clones one
    /// (`Mod::from_acronym` allocates).
    mod_templates: Vec<Vec<Mod>>,
    /// The mods of each pinned preset, parsed once so that comparing them with the
    /// selection allocates nothing (ADR-0175).
    preset_mods: Vec<Vec<Mod>>,
    /// The skin each preset keeps, by position (ADR-0242).
    preset_skins: Vec<Option<String>>,
    /// The mod select's selection being built on a toggle; kept for its capacity.
    mod_buffer: Vec<Mod>,
    /// What the mod speed hotkeys remember of the selection.
    speed_hotkeys: SpeedHotkeys,
    /// The bounds of the settings panel's sliders, kept as lazer's bindables keep them.
    slider_bounds: SliderBounds,
    /// The settings panel's rows and the settings they stand for.
    setting_rows: mod_settings::SettingRows,
    /// The difficulty (and library state) the rows' beatmap values were built for.
    setting_rows_for: Option<(usize, usize, usize)>,
    /// The modifier keys held, by [`modifier_bit`]: left and right Control, Shift and Alt.
    modifiers: u8,
    /// The settings panel, open or sliding out (ADR-0095).
    panel: Option<Panel>,
    /// Where the settings list was when the panel went: its scroll and the sidebar's pick,
    /// put back when it opens again; not saved (ADR-0136).
    settings_position: (f32, Option<usize>),
    settings_page_position: Option<SettingsPagePosition>,
    /// The play shows its pause or fail menu: the settings panel may open over it.
    play_menu: bool,
    /// The settings panel closed with changes not yet looked at by the play (ADR-0096).
    settings_changed: bool,
    /// Formats the search texts of the settings panel as it opens; `None` in tests.
    localizer: Option<Arc<Localizer>>,
    /// The key a key row took, until it is released: its OS repeats are not navigation
    /// (ADR-0092). 0 when none.
    captured_key: u16,
    /// Last cursor position in pixels.
    cursor: [f32; 2],
    /// Input arrives in window points, layout is in pixels.
    pixels_per_point: f32,
    /// The window in pixels the screens are laid out for.
    size: [f32; 2],
    /// The beatmap whose music plays in the menus (ADR-0119).
    menu_track: Option<(usize, usize)>,
    /// Where the menu music is, in ms of its track.
    menu_track_ms: Option<f64>,
    /// The menu music's spectrum now, when known (ADR-0186).
    menu_spectrum: [f32; slam_audio::SPECTRUM_BINS],
    menu_spectrum_known: bool,
    /// The selected difficulty's beat, once read (ADR-0167).
    beat_timing: Option<slam_ui::song_select::beat::BeatTiming>,
    /// The chosen skin's folder, for its menu background, and the songs folder and skin
    /// name it was made from (ADR-0119).
    menu_skin: Option<Arc<Path>>,
    menu_skin_of: (Option<PathBuf>, Option<String>, u64),
    /// Watches the `Skins` folder (ADR-0200); `None` without the thread.
    skin_watch: Option<crate::skin_watch::SkinWatch>,
    /// What the watch's target was made from: songs folder, skin and profile names.
    skin_watch_of: (Option<PathBuf>, Option<String>, Option<String>),
    /// Counts the reloads of the skins in use (ADR-0200): a new value loads the menu's skin
    /// again and prepares a running play again.
    skin_generation: u64,
    /// The `Skins` folder changed and the library thread was not asked to list it yet.
    skins_unlisted: bool,
    /// Whether the library thread was told to show the beatmaps' own script (ADR-0315).
    library_original: bool,
    /// The text an input method is composing (ADR-0315), shown at the caret.
    composition: slam_ui::widgets::composition::Composition,
    /// The thread that renames, exports and trashes skins (ADR-0210), started by the first
    /// action, and the skin whose rename field is open.
    skin_worker: Option<crate::skin_manage::SkinWorker>,
    skin_rename_of: Option<String>,
    /// The skin changed by a key while the panel was closed: its presets are asked for when
    /// it opens (ADR-0201).
    presets_due: bool,
    /// Interface sounds noted this tick (ADR-0120).
    ui_sounds: ui_sounds::UiSoundQueue,
    /// What the sounds compare with, as of the last tick.
    ui_seen: sound_watch::Seen,
    /// The page of the interface sounds (ADR-0255).
    sounds: sounds_page::SoundsPage,
    /// Play of the main menu was acted on this tick.
    ui_play_pressed: bool,
    /// Characters in the song select's search and the settings' search at the last tick,
    /// for the typing sounds (ADR-0167).
    ui_typed: (usize, usize),
    /// Asks for the song select's background; without a menu texture loader `None`.
    backgrounds: Option<BackgroundPicker>,
    /// Asks for the song list's thumbnails; without a menu texture loader `None` (ADR-0127).
    thumbnails: Option<crate::thumbnails::Thumbnails>,
    /// The update tick's number, for the thumbnails' release.
    thumb_seq: u32,
    /// Loads the skin's cursor for the menus (ADR-0124); without it the skin's cursor is
    /// SLAM's.
    skin_cursor: Option<crate::menu_cursor::SkinCursorLink>,
    /// Loads the skin's results screen images (ADR-0158); without it the screen is SLAM's.
    ranking_link: Option<crate::ranking_skin::RankingLink>,
    /// Loads the images of the settings panel's skin preview strip while the panel is open.
    preview_link: Option<crate::skin_preview::PreviewLink>,
    /// What the strip was last asked to show.
    preview_wish: Option<Arc<crate::skin_preview::PreviewWish>>,
    /// Asks for the selected difficulty's statistics; without a library thread `None`.
    details: Option<DetailsPicker>,
    /// The startup intro until it is over; `None` when off (ADR-0114).
    intro: Option<Intro>,
    /// Set by the draw thread once it has shown a frame: the intro's clock starts then,
    /// not while the draw thread still prepares its device and glyphs.
    intro_gate: Arc<AtomicBool>,
    /// When the first frame was seen shown: the intro waits a little for the menu's
    /// background from then on (ADR-0256).
    intro_waits_from: Option<u64>,
    /// The play host has picked the menu's first track, or there is none to pick.
    first_track_known: bool,
    /// The intro started or was skipped since the play host last asked: it plays or fades
    /// out the intro's sound.
    intro_events: IntroEvents,
}

impl ShellState {
    pub fn new(theme: Theme, width: f32, height: f32, pixels_per_point: f32) -> ShellState {
        let (details_tx, details_rx) = std::sync::mpsc::channel();
        let (previews_tx, previews_rx) = std::sync::mpsc::channel();
        let empty: (Arc<SongList>, Arc<SongFiles>, Arc<str>) =
            (Arc::default(), Arc::from([]), Arc::from(""));
        let mut song_select = SongSelect::new();
        song_select.set_list(Arc::clone(&empty.0), SongFilter::default());
        song_select.set_scanning_text(Arc::clone(&empty.2));
        *song_select.mods_mut() = ModSelect::new(mod_columns(RulesProfile::default()));
        let mut state = ShellState {
            stack: ScreenStack::new(AppScreen::Menu(MainMenu::new())),
            logo_flight: None,
            storyboard_ms: 0.0,
            layout: MenuLayout::new(width, height, &theme),
            song_layout: SongSelectLayout::new(width, height, &theme)
                .with_mod_columns(&mod_columns(RulesProfile::default())),
            filter_fit: None,
            chip_fit: None,
            mod_fit: None,
            skin_in_use: None,
            results_layout: ResultsLayout::new(width, height, &theme),
            builder_layout: slam_ui::skin_builder::BuilderLayout::new(width, height, &theme),
            builder_link: crate::skin_builder::BuilderLink::none(),
            builder: skin_builder::BuilderSide::default(),
            layouts_link: crate::hud_layouts::worker::LayoutsLink::none(),
            layouts_store: None,
            layouts: hud_layouts::LayoutsSide::default(),
            editor: hud_editor::EditorSide::default(),
            results_layouts: Box::default(),
            results_layouts_request: false,
            back_to_settings: false,
            layouts_request: false,
            builder_seq: 0,
            builder_request: false,
            ranking_art: None,
            settings_layout: panel_layout(width, height, &theme),
            song_select,
            songs: None,
            displays: None,
            window_refresh: slam_input::WindowRefresh::default(),
            files: Arc::clone(&empty.1),
            songs_folder: Arc::clone(&empty.2),
            _empty: empty,
            library_status: SongSelectStatus::NoFolder,
            loading: false,
            play_request: None,
            last_file: None,
            last_title: String::new(),
            last_info: results::PlayInfo::default(),
            held_results: Vec::new(),
            details_tx,
            details_rx,
            pending_detail: None,
            results_replays: Vec::with_capacity(8),
            results_practice: Vec::with_capacity(8),
            results_maps: Vec::with_capacity(8),
            previews_tx,
            previews_rx,
            preview_asked: None,
            preview_next: 0,
            preview_request: None,
            retry_request: false,
            viewed_id: u64::MAX,
            track_stop: false,
            device_list_request: false,
            feedback_request: None,
            data_dir: Dirs::detect().map(|dirs| dirs.data),
            screenshot_request: Arc::default(),
            screenshot_encoding: Arc::default(),
            screenshots: None,
            settings: Settings::default(),
            rows: Rows::new(&Settings::default()),
            audio_rate: 0,
            fonts: None,
            edit_measure: None,
            search_measure: None,
            clipboard: slam_input::Clipboard::default(),
            paste_target: PasteTarget::None,
            pointer: None,
            menu_focus_losses: 0,
            otd: otd::OtdSection::new(Dirs::detect().map(|dirs| otd::presets::file_in(&dirs.data))),
            editing: None,
            save_request: None,
            volume: VolumeMixer::new(),
            toast: slam_ui::toast::Toast::new(&theme),
            toast_path: None,
            practice_key: None,
            hud_hidden: slam_ui::anim::Towards::default(),
            unfocused: slam_ui::anim::Towards::default(),
            notifications: notifications::NotificationSide::default(),
            welcome: welcome::WelcomeSide::default(),
            data_move: data_move::DataMoveSide::default(),
            audio_trouble: None,
            settings_closed: false,
            toast_text: slam_ui::toast::ToastText::default(),
            skin_rng: now_ns() | 1,
            skin_osd: slam_ui::skin_osd::SkinOsd::default(),
            hint_key: (None, Arc::from("")),
            toolbar: slam_ui::toolbar::Toolbar::new(),
            toolbar_chip_text: slam_ui::toolbar::ChipTextWidths::default(),
            toolbar_drag: None,
            toolbar_parting: None,
            toolbar_ease: slam_ui::toolbar::ItemEase::default(),
            toolbar_shift: [0.0; slam_ui::toolbar::ITEM_COUNT],
            toolbar_thrown: None,
            toolbar_selected_pin: None,
            toolbar_pin_pulse: None,
            toolbar_pin_feedback: None,
            popup_editing: false,
            loader_editing: false,
            loader_dirty: false,
            loader_card: slam_ui::player_loader::LoaderCard::default(),
            loader_key: 0,
            loader_collapsed: slam_ui::player_loader::DEFAULT_COLLAPSED,
            beatmap_offsets: HashMap::new(),
            last_plays: HashMap::new(),
            loader_map: None,
            last_play: None,
            soft_start: None,
            clock: slam_ui::toolbar::NO_CLOCK,
            clock_at_ns: 0,
            toolbar_slide: slam_ui::toolbar::Slide::default(),
            toolbar_auto_until: 0,
            toolbar_pointer_seen: false,
            now_playing: slam_ui::toolbar::NowPlayingFrame::default(),
            now_text: slam_ui::toolbar::NowPlayingText::default(),
            now_widths: [0.0; 2],
            nothing_width: 0.0,
            now_width_ease: slam_ui::toolbar::WidthEase::default(),
            now_look_ease: slam_ui::toolbar::WidthEase::default(),
            now_key: None,
            now_stale: true,
            player_revision: u64::MAX,
            player_view: PlayerView::default(),
            music_commands: toolbar::MusicCommands::default(),
            player_commands: Vec::new(),
            next_track: NextTrack::default(),
            // Any non-zero seed; the clock makes each run's first track differ.
            rng: now_ns() | 1,
            imports: None,
            assoc: file_assoc::AssocSide::default(),
            updates: updates::UpdatesSection::new(None),
            quit_request: false,
            // An empty set is always compatible; the capacity keeps a toggle from allocating.
            selected_mods: ModSet::new(Vec::with_capacity(SELECTED_MODS_CAPACITY))
                .unwrap_or_default(),
            preset_mods: Vec::new(),
            preset_skins: Vec::new(),
            rules: RulesProfile::default(),
            mod_templates: mod_templates(RulesProfile::default()),
            mod_buffer: Vec::with_capacity(SELECTED_MODS_CAPACITY),
            speed_hotkeys: SpeedHotkeys::default(),
            slider_bounds: SliderBounds::default(),
            setting_rows: mod_settings::SettingRows::default(),
            setting_rows_for: None,
            modifiers: 0,
            panel: None,
            settings_position: (0.0, None),
            settings_page_position: None,
            play_menu: false,
            settings_changed: false,
            localizer: None,
            captured_key: 0,
            theme,
            cursor: [0.0, 0.0],
            pixels_per_point,
            size: [width, height],
            menu_track: None,
            menu_track_ms: None,
            menu_spectrum: [0.0; slam_audio::SPECTRUM_BINS],
            menu_spectrum_known: false,
            beat_timing: None,
            menu_skin: None,
            skin_cursor: None,
            ranking_link: None,
            preview_link: None,
            preview_wish: None,
            menu_skin_of: (None, None, 0),
            skin_watch: None,
            skin_watch_of: (None, None, None),
            skin_generation: 0,
            skins_unlisted: false,
            library_original: false,
            composition: Default::default(),
            skin_worker: None,
            skin_rename_of: None,
            presets_due: false,
            ui_sounds: ui_sounds::UiSoundQueue::default(),
            ui_seen: sound_watch::Seen::default(),
            sounds: sounds_page::SoundsPage::default(),
            ui_play_pressed: false,
            ui_typed: (0, 0),
            backgrounds: None,
            thumbnails: None,
            thumb_seq: 0,
            details: None,
            intro: None,
            intro_gate: Arc::new(AtomicBool::new(false)),
            intro_waits_from: None,
            first_track_known: false,
            intro_events: IntroEvents::default(),
        };
        state.song_select.mods_mut().set_theme(&state.theme);
        state.sync_mod_tiles();
        state.name_hint_key();
        state
    }

    /// What the next play takes from the settings (ADR-0048), with the skins' reload count
    /// (ADR-0200).
    pub fn play_options(&self) -> PlayOptions {
        PlayOptions {
            skin_generation: self.skin_generation,
            ..live::play_options(self.settings())
        }
    }

    /// Keeps the skin watch's target on the skin in use and takes what changed on disk
    /// (ADR-0200): a new list goes to the library thread to be read, a changed skin is
    /// loaded again by the menu and prepared again for a running play. Allocates only
    /// when the songs folder, skin or profile changes.
    fn follow_skins(&mut self) {
        // The list follows the setting as it is edited (ADR-0315); with the library's
        // command ring full, asked again on the next tick.
        let original = self
            .editing
            .as_ref()
            .unwrap_or(&self.settings)
            .general
            .original_metadata;
        if original != self.library_original
            && let Some(songs) = &mut self.songs
            && songs.set_original_metadata(original)
        {
            self.library_original = original;
        }
        let Some(watch) = &mut self.skin_watch else {
            return;
        };
        let settings = self.editing.as_ref().unwrap_or(&self.settings);
        let songs = settings.paths.songs.as_deref();
        let name = settings.skin.name.as_deref();
        let profile = settings.skin.profile.as_deref();
        if (
            self.skin_watch_of.0.as_deref(),
            self.skin_watch_of.1.as_deref(),
            self.skin_watch_of.2.as_deref(),
        ) != (songs, name, profile)
        {
            self.skin_watch_of = (
                songs.map(Path::to_path_buf),
                name.map(str::to_owned),
                profile.map(str::to_owned),
            );
            watch.set_target(crate::skin_watch::Target {
                root: songs.and_then(crate::settings::skins::skins_root),
                skin: name.map(str::to_owned),
                profile: live::skin_profile(settings).map(|choice| choice.file),
            });
        }
        let changes = watch.poll();
        // With the library's command ring full, asked again on the next tick.
        self.skins_unlisted |= changes.list;
        if self.skins_unlisted
            && let Some(songs) = &mut self.songs
        {
            self.skins_unlisted = !songs.refresh_skins();
        }
        if changes.skin {
            self.skin_generation = self.skin_generation.wrapping_add(1);
            // A running play is prepared again and takes the new look in its pause.
            self.settings_changed = true;
        }
    }

    /// Whether an install finished and the window should close to start the new build; reads
    /// once.
    pub fn take_quit_request(&mut self) -> bool {
        std::mem::take(&mut self.quit_request)
    }

    /// Asks the draw thread for a screenshot of its next frame (ADR-0206).
    fn request_screenshot(&mut self) {
        self.ui_sounds.push(crate::menu_sounds::MenuSound::Shutter);
        let general = &self.editing.as_ref().unwrap_or(&self.settings).general;
        let encoding = crate::screenshots::Encoding {
            format: general.screenshot_format,
            quality: general.screenshot_quality,
        };
        self.screenshot_encoding
            .store(encoding.pack(), Ordering::Release);
        self.screenshot_request.store(true, Ordering::Release);
    }

    /// Shows the outcome of the screenshots that finished. Allocates only on one.
    fn receive_screenshots(&mut self, now_ns: u64) {
        use crate::screenshots::Outcome;
        while let Some(outcome) = self.screenshots.as_ref().and_then(|link| link.poll()) {
            match outcome {
                Outcome::Saved(name) => {
                    let path = self
                        .data_dir
                        .as_ref()
                        .map(|dir| dir.join("screenshots").join(&name));
                    if let Some(path) = path {
                        self.show_file_notice(
                            crate::import::TOAST_SCREENSHOT_SAVED,
                            Some(name),
                            path,
                            true,
                            now_ns,
                        );
                    } else {
                        self.show_dynamic_notice(
                            crate::import::TOAST_SCREENSHOT_SAVED,
                            name,
                            now_ns,
                        );
                    }
                }
                Outcome::Failed => self.show_notice(crate::import::TOAST_SCREENSHOT_FAILED, now_ns),
                Outcome::Unsupported => {
                    self.show_notice(crate::import::TOAST_SCREENSHOT_UNSUPPORTED, now_ns)
                }
            }
        }
    }

    /// The rules profile of the next play: what the mod panel is laid out for.
    pub fn rules(&self) -> RulesProfile {
        self.rules
    }

    /// Follows the settings' rules profile (the settings screen's edits count at once): lays the
    /// mod panel out for it and drops the mods it does not offer from the selection, keeping
    /// the others. A change while a play runs affects the next play only: the play holds the
    /// mods it started with. Allocates, on that change only.
    pub fn sync_rules(&mut self) {
        let rules = self.live_settings().gameplay.rules;
        if rules == self.rules {
            return;
        }
        self.rules = rules;
        let was_open = self.song_select.mods().is_open();
        *self.song_select.mods_mut() = ModSelect::new(mod_columns(rules));
        if was_open {
            self.song_select.mods_mut().open();
        }
        self.mod_templates = mod_templates(rules);
        let [width, height] = self.size;
        self.song_layout =
            SongSelectLayout::new(width, height, &self.theme).with_mod_columns(&mod_columns(rules));
        self.filter_fit = None;
        self.chip_fit = None;
        self.mod_fit = None;
        self.skin_in_use = None;
        self.song_select.mods_mut().set_theme(&self.theme);
        self.sync_presets();
        let offered = rules.offered_mods(&self.selected_mods);
        if offered != self.selected_mods {
            self.selected_mods.apply_selection(offered.mods());
        }
        self.sync_mod_flags();
    }

    /// Measures which toggles' hints fit one line in the panel as laid out now. Allocates:
    /// call it as the panel opens.
    fn measure_hints(&mut self) {
        let (Some(fonts), Some(localizer)) = (&self.fonts, &self.localizer) else {
            return;
        };
        let mut labels = self.rows.labels(localizer);
        let hints: Vec<&str> = labels.rows.iter().map(|row| row.hint.as_str()).collect();
        let short =
            slam_ui::settings_screen::short_hints(Arc::clone(fonts), &self.settings_layout, &hints);
        self.rows.set_short_hints(short);
        // The names and values that wrap make their rows taller; the displays' and the
        // devices' options are the ones only the rows know.
        for (row, options) in self.rows.outside_options(localizer) {
            if let Some(labels) = labels.rows.get_mut(row) {
                labels.options = options;
            }
        }
        let specs = self.rows.specs(&self.settings);
        let grows = slam_ui::settings_screen::measure_rows(
            Arc::clone(fonts),
            &self.settings_layout,
            &specs,
            &labels,
        );
        self.rows.set_grows(grows);
        let options = slam_ui::settings_screen::measure_options(
            Arc::clone(fonts),
            &self.settings_layout,
            &specs,
            &labels,
        );
        self.rows.set_option_grows(options);
    }

    /// The page a Feedback row asked to open, once; the caller opens it off the update tick.
    pub fn take_feedback_request(&mut self) -> Option<crate::feedback::Kind> {
        self.feedback_request.take()
    }

    /// Whether a play is on a visible layer, in a transition too (ADR-0047).
    pub fn gameplay_visible(&self, now_ns: u64) -> bool {
        self.stack
            .layers(now_ns)
            .iter()
            .flatten()
            .any(|(screen, _)| matches!(screen, AppScreen::Play(_)))
    }

    /// Whether a difficulty is being prepared to play.
    pub fn is_loading(&self) -> bool {
        self.loading
    }

    /// The difficulty the player asked to play, once; it is then loading.
    pub fn take_play_request(&mut self) -> Option<(usize, usize)> {
        self.play_request.take()
    }

    /// The results asked to play the last beatmap again, once; it is then loading. The
    /// file is [`ShellState::last_file`].
    pub fn take_retry_request(&mut self) -> bool {
        std::mem::take(&mut self.retry_request)
    }

    /// Whether the track playing under the results should stop, once.
    pub fn take_track_stop(&mut self) -> bool {
        std::mem::take(&mut self.track_stop)
    }

    /// The beatmap line of the last play asked for.
    pub fn last_title(&self) -> &str {
        &self.last_title
    }

    /// What the results of the last play asked for say of its beatmap (ADR-0161).
    pub fn last_info(&self) -> &results::PlayInfo {
        &self.last_info
    }

    /// The `.osu` file of the last play asked for.
    pub fn last_file(&self) -> Option<&PathBuf> {
        self.last_file.as_ref()
    }

    /// Ends a load: with the id of a started play, its screen comes in (over the results
    /// of the play it retries, in their place), else the screen that asked takes input
    /// again. Navigation.
    /// Whether the song select says that nothing plays without an audio output (#317).
    pub fn set_no_audio(&mut self, no_audio: bool) {
        self.song_select.set_no_audio(no_audio);
    }

    /// Whether a play is the top screen.
    pub fn playing(&self) -> bool {
        matches!(self.stack.top(), AppScreen::Play(_))
    }

    /// Sets whether the play shows its pause or fail menu, over which the settings panel
    /// may open (ADR-0095).
    pub fn set_play_menu(&mut self, shown: bool) {
        self.play_menu = shown;
    }

    /// Gives the settings panel the localizer for its search texts.
    pub fn set_localizer(&mut self, localizer: Arc<Localizer>) {
        self.localizer = Some(localizer);
        // The playlists' detail texts are in the language in force.
        self.player_revision = u64::MAX;
        self.measure_pin_menu();
        self.measure_nothing_playing();
        self.lay_out_layouts(true);
        self.editor.forget_texts();
    }

    /// Keeps the window's title bar height for the windowed resolution row (ADR-0073).
    pub fn set_title_bar(&mut self, top: i32) {
        self.rows.set_title_bar(top);
    }

    /// Input points now map to `pixels_per_point` layout pixels.
    pub fn set_pixels_per_point(&mut self, pixels_per_point: f32) {
        self.pixels_per_point = pixels_per_point;
    }

    /// Where the replay toast is in the window (ADR-0154).
    pub(crate) fn toast_layout(&self) -> slam_ui::toast::ToastLayout {
        self.toast.layout(self.size[0], self.size[1], &self.theme)
    }

    /// Captures a click or right swipe on the notification toast (ADR-0238).
    fn toast_input(&mut self, kind: InputKind, now_ns: u64) -> bool {
        use slam_ui::toast::ToastRelease;

        let layout = self
            .toast
            .layout_at(self.size[0], self.size[1], &self.theme, now_ns);
        let [x, y] = self.cursor;
        match kind {
            InputKind::MouseMove { .. } => {
                if self.toast.move_gesture(x, y, &layout, now_ns, &self.theme) {
                    true
                } else {
                    self.toast.pointer(x, y, &layout, now_ns);
                    false
                }
            }
            InputKind::MouseButton {
                button: MouseButton::Left,
                down: true,
            } => self.toast.begin_gesture(x, y, &layout, now_ns),
            InputKind::MouseButton {
                button: MouseButton::Left,
                down: false,
            } => {
                match self
                    .toast
                    .release_gesture(x, y, &layout, now_ns, &self.theme)
                {
                    ToastRelease::Click => {
                        self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                        self.answer_notice(self.notifications.toast_id, true, now_ns);
                    }
                    ToastRelease::Dismiss => {
                        self.ui_sounds.push(crate::menu_sounds::MenuSound::Close);
                        self.notifications
                            .history
                            .remove(self.notifications.toast_id);
                    }
                    ToastRelease::Consumed => {}
                    ToastRelease::None => return false,
                }
                true
            }
            _ => false,
        }
    }

    /// Whether the pointer is on the main menu's tile of links, with nothing over it.
    fn on_menu_links(&self) -> bool {
        matches!(self.stack.top(), AppScreen::Menu(menu) if menu.links_hovered())
            && !self.settings_open()
            && !self.welcome_open()
            && !self.notifications.panel.is_open()
            && !self.toolbar.popup_open()
            && !self.toolbar.pin_menu_open()
            && !self.toolbar.player_open()
    }

    /// Follows the key bound to the settings with its name. Allocates, on a new key only.
    fn name_hint_key(&mut self) {
        let combo = self.settings.hotkeys.toggle_settings;
        if self.hint_key.0 != combo {
            let name = combo.map(crate::settings::keys::combo_name);
            self.hint_key = (combo, Arc::from(name.unwrap_or_default()));
        }
    }

    /// What the line of key hints says now.
    fn hints_frame(&mut self, now_ns: u64) -> slam_ui::key_hints::HintsFrame {
        // Rare: the key was bound anew.
        self.name_hint_key();
        slam_ui::key_hints::HintsFrame {
            context: self.hint_context(now_ns),
            settings_key: Arc::clone(&self.hint_key.1),
        }
    }

    /// The screen and state the key hints are for; `None` while something lies over the
    /// screen (it has its own), in a transition and on screens without the line. The
    /// notification centre and the settings panel keep the screen's line (ADR-0290).
    fn hint_context(&self, now_ns: u64) -> Option<slam_ui::key_hints::HintContext> {
        use slam_ui::key_hints::HintContext;
        if self.intro.is_some()
            || self.stack.in_transition(now_ns)
            || self.welcome_open()
            || self.toolbar.popup_open()
            || self.toolbar.pin_menu_open()
            || self.toolbar.player_open()
        {
            return None;
        }
        match self.stack.top() {
            AppScreen::Menu(menu) if menu.exit_progress(now_ns) > 0.0 => None,
            AppScreen::Menu(menu) if menu.is_open() => Some(HintContext::MenuOpen),
            AppScreen::Menu(_) => Some(HintContext::MenuClosed {
                hold: self.settings.general.menu_style.ui() == slam_ui::menu::MenuStyle::Slam,
            }),
            AppScreen::SongSelect if self.song_select.mods().is_open() => None,
            AppScreen::SongSelect if !self.song_select.query().is_empty() => {
                Some(HintContext::SongSearch)
            }
            AppScreen::SongSelect => Some(HintContext::SongSelect),
            AppScreen::Results(results) if results.browsing() => Some(HintContext::ResultsMisses),
            AppScreen::Results(_) => Some(HintContext::Results),
            _ => None,
        }
    }

    pub fn stack(&self) -> &ScreenStack<AppScreen> {
        &self.stack
    }

    pub fn song_select(&self) -> &SongSelect {
        &self.song_select
    }

    /// Lays the screens out for a window of `width` × `height` pixels.
    pub fn set_size(&mut self, width: f32, height: f32) {
        self.size = [width, height];
        self.layout = MenuLayout::new(width, height, &self.theme);
        self.song_layout = SongSelectLayout::new(width, height, &self.theme)
            .with_mod_columns(&mod_columns(self.rules));
        self.filter_fit = None;
        self.chip_fit = None;
        self.mod_fit = None;
        self.song_select.mods_mut().set_theme(&self.theme);
        self.lay_out_results();
        self.settings_layout = panel_layout(width, height, &self.theme);
        self.builder_layout = slam_ui::skin_builder::BuilderLayout::new(width, height, &self.theme);
        self.lay_out_layouts(false);
        self.editor_resized();
    }

    /// The beatmap whose music plays in the menus, as set and difficulty (ADR-0119).
    pub fn set_menu_track(&mut self, at: Option<(usize, usize)>) {
        self.menu_track = at;
    }

    /// Where the menu music is, in ms of its track (ADR-0167).
    pub fn set_menu_track_ms(&mut self, ms: Option<f64>) {
        self.menu_track_ms = ms;
    }

    /// The menu music's spectrum now, or `None` when not known (ADR-0186).
    pub fn set_menu_spectrum(&mut self, spectrum: Option<&[f32; slam_audio::SPECTRUM_BINS]>) {
        self.menu_spectrum_known = spectrum.is_some();
        if let Some(spectrum) = spectrum {
            self.menu_spectrum = *spectrum;
        }
    }

    /// The skin folder whose menu background the menu shows; made again only when the
    /// songs folder or the skin changes, or the skin is reloaded (allocates then).
    pub(crate) fn menu_skin(&mut self) -> Option<&Arc<Path>> {
        let settings = self.editing.as_ref().unwrap_or(&self.settings);
        let songs = settings.paths.songs.as_deref();
        let name = settings.skin.name.as_deref();
        if (
            self.menu_skin_of.0.as_deref(),
            self.menu_skin_of.1.as_deref(),
            self.menu_skin_of.2,
        ) != (songs, name, self.skin_generation)
        {
            // A new `Arc` even for the same folder: the menu's loaders compare it by pointer,
            // so a reload (ADR-0200) loads the skin again.
            self.menu_skin_of = (
                songs.map(Path::to_path_buf),
                name.map(str::to_owned),
                self.skin_generation,
            );
            self.menu_skin = crate::settings::skins::skin_path(songs, name).map(Arc::from);
        }
        self.menu_skin.as_ref()
    }

    /// What the settings panel's skin preview shows: the menu skin and the profile chosen
    /// over it. The same `Arc` until either changes (a reload, ADR-0200, makes a new one).
    fn skin_preview_wish(&mut self) -> Arc<crate::skin_preview::PreviewWish> {
        let skin = self.menu_skin().cloned();
        let settings = self.editing.as_ref().unwrap_or(&self.settings);
        if let Some(wish) = &self.preview_wish
            && crate::skin_watch::same_folder(wish.skin.as_ref(), skin.as_ref())
            && wish.profile_name.as_deref() == settings.skin.profile.as_deref()
        {
            return Arc::clone(wish);
        }
        let wish = Arc::new(crate::skin_preview::PreviewWish {
            skin,
            profile_name: settings.skin.profile.clone(),
            profile: live::skin_profile(settings),
        });
        self.preview_wish = Some(Arc::clone(&wish));
        wish
    }

    /// Notes the sounds the pause or fail menu asked for (ADR-0157): they play as the other
    /// menus' sounds (ADR-0120).
    pub fn note_menu_cues(&mut self, cues: MenuCues) {
        use crate::menu_sounds::MenuSound;
        for (cued, sound) in [
            (cues.hover, MenuSound::Hover),
            (cues.confirm, MenuSound::Enter),
            (cues.click, MenuSound::Click),
        ] {
            if cued {
                self.ui_sounds.push(sound);
            }
        }
    }

    /// The interface sounds noted since the last call (ADR-0120).
    pub fn take_ui_sounds(&mut self) -> [bool; crate::menu_sounds::MenuSound::ALL.len()] {
        self.ui_sounds.take()
    }

    /// Notes a key sound when the length of a search grew or shrank (ADR-0167).
    fn note_typing_sounds(&mut self) {
        use crate::menu_sounds::MenuSound;
        let songs = self.song_select.query().as_str().chars().count();
        // A closed panel has no search: its count restarts, silently.
        let settings = self
            .settings_screen()
            .map(|screen| screen.search().as_str().chars().count());
        let shown = settings.unwrap_or(0);
        let mut note = |now: usize, before: usize| {
            if now > before {
                self.ui_sounds.push(MenuSound::Type);
            } else if now < before {
                self.ui_sounds.push(MenuSound::Erase);
            }
        };
        note(songs, self.ui_typed.0);
        if settings.is_some() {
            note(shown, self.ui_typed.1);
        }
        self.ui_typed = (songs, shown);
    }

    /// The theme the screens are laid out with.
    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// Lays the screens out with `theme` (another colour scheme or interface scale,
    /// ADR-0117, ADR-0118) when it differs from the one in force. Measures chip labels
    /// when entering the chip style, which allocates once on that style change.
    pub fn set_theme(&mut self, theme: Theme) {
        if theme != self.theme {
            let entered_chips = theme.pinned_style == slam_ui::toolbar::PinnedStyle::Chips
                && self.theme.pinned_style != theme.pinned_style;
            // The rows' text widths follow the fonts of the theme (not its interface scale,
            // which the rows take at draw time).
            let restyled = !theme.same_style(&self.theme);
            if restyled {
                self.player_revision = u64::MAX;
            }
            self.theme = theme;
            self.now_stale = true;
            if restyled {
                self.measure_nothing_playing();
            }
            if entered_chips {
                self.measure_pin_menu();
            }
            let [width, height] = self.size;
            self.set_size(width, height);
            if restyled && self.panel.is_some() {
                // The open panel's names fit another layout: SLAM's or stable's (ADR-0320).
                self.measure_hints();
                if let Some(panel) = &mut self.panel {
                    self.rows.refresh(
                        &mut panel.screen,
                        self.editing.as_ref().unwrap_or(&self.settings),
                    );
                }
            }
        }
    }

    /// Consumes any window focus loss, including one followed by a focus gain.
    fn menu_focus_lost(&mut self) -> bool {
        let Some(pointer) = &self.pointer else {
            return false;
        };
        let focused = pointer.keyboard_focused();
        let losses = pointer.keyboard_focus_losses();
        let lost = !focused || losses != self.menu_focus_losses;
        self.menu_focus_losses = losses;
        lost
    }

    pub fn handle(&mut self, events: &[InputEvent], now_ns: u64) -> Navigated {
        let focus_lost = self.menu_focus_lost();
        if focus_lost && let AppScreen::Menu(menu) = self.stack.top_mut() {
            menu.cancel_pending_actions();
        }
        for event in events {
            // The shell takes window modes from the window itself (`Shell::sync_window`).
            if let InputKind::WindowMode(_) = event.kind {
                continue;
            }
            // Before the intro and the screens: lazer takes the volume keys first.
            if self.volume_input(event.kind, now_ns) {
                continue;
            }
            if self.welcome_input(event.kind, now_ns) {
                continue;
            }
            if self.notification_input(event.kind, now_ns) {
                continue;
            }
            // A popup the player opened from the toolbar comes before the toast, which may
            // stand over it in the same corner (ADR-0238).
            let popup = self.toolbar.popup_open();
            // The toast is over every screen (ADR-0154); the volume overlay set the cursor.
            if !popup && self.toast_input(event.kind, now_ns) {
                continue;
            }
            // The toolbar over the menus, and the pin toggle of the settings rows
            // (ADR-0168).
            if self.toolbar_customization_input(event.kind, now_ns)
                || self.toolbar_input(event.kind, now_ns)
                || self.pin_input(event.kind, now_ns)
            {
                continue;
            }
            if popup && self.toast_input(event.kind, now_ns) {
                continue;
            }
            if self.intro_input(event.kind, now_ns) {
                continue;
            }
            if self.editor_input(event.kind, now_ns) {
                continue;
            }
            // An input method's composition (ADR-0315): shown at the caret until typed. Its
            // keys are the method's meanwhile: they do not edit, walk or close anything.
            if let InputKind::Composition(piece) = event.kind {
                self.composition
                    .take(piece.text.as_str(), piece.first, piece.last, piece.cursor);
                continue;
            }
            if self.composition.is_active()
                && matches!(
                    event.kind,
                    InputKind::Key { down: true, .. } | InputKind::KeyRepeat { .. }
                )
            {
                continue;
            }
            if let InputKind::Text(text) = event.kind {
                self.composition.clear();
                // The OS sends a key's text after the key itself: a key a key row took
                // (until it is released), or any key while one listens, is a binding,
                // not a search (#473).
                let listening = self.panel.as_ref().is_some_and(|p| p.screen.is_listening());
                if self.captured_key == 0 && !listening {
                    self.type_text(text.as_str(), now_ns);
                }
                continue;
            }
            if !self.settings_open()
                && !self.toolbar.popup_open()
                && !self.notifications.panel.is_open()
                && let InputKind::Key {
                    scancode: KEY_ESCAPE,
                    down,
                } = event.kind
                && matches!(self.stack.top(), AppScreen::Menu(_))
            {
                let lost = focus_lost || self.menu_focus_lost();
                if let AppScreen::Menu(menu) = self.stack.top_mut() {
                    if lost {
                        menu.cancel_pending_actions();
                    } else if let Some(action) = menu.input(
                        MenuInput::Escape { down },
                        &self.layout,
                        event.time_ns.min(now_ns),
                    ) && self.act_on_main_menu(action, now_ns) == Navigated::Exit
                    {
                        return Navigated::Exit;
                    }
                }
                continue;
            }
            let Some(input) = self.screen_input(event.kind) else {
                continue;
            };
            if input == ScreenInput::ToggleFps {
                self.toggle_fps();
                continue;
            }
            if input == ScreenInput::Screenshot {
                self.request_screenshot();
                continue;
            }
            if input == ScreenInput::ToggleSettings {
                self.toggle_settings(now_ns);
                continue;
            }
            if let ScreenInput::SkinKey(switch) = input {
                self.switch_skin(switch, now_ns);
                continue;
            }
            if self.settings_open() {
                self.panel_input(input, now_ns);
                continue;
            }
            if input == ScreenInput::Paste {
                // The window's thread reads the clipboard; the text comes back to `tick`.
                if matches!(self.stack.top(), AppScreen::SongSelect) {
                    self.paste_target = PasteTarget::SongSearch;
                    self.clipboard.request_paste();
                }
                continue;
            }
            self.song_select
                .set_shift(mods_of(self.modifiers).contains(Mods::SHIFT));
            let common = input.common();
            let mut open_panel = false;
            let nav = match self.stack.top_mut() {
                AppScreen::Menu(menu) => {
                    let hotkey = match input {
                        ScreenInput::MenuHotkey(item) => Some(MenuInput::Hotkey(item)),
                        _ => None,
                    };
                    let action = common
                        .and_then(menu_input)
                        .or(hotkey)
                        .and_then(|input| menu.input(input, &self.layout, now_ns));
                    if let Some(action) = action
                        && self.act_on_main_menu(action, now_ns) == Navigated::Exit
                    {
                        return Navigated::Exit;
                    }
                    None
                }
                AppScreen::SongSelect if let ScreenInput::ModSpeed(delta) = input => {
                    self.change_mod_speed(delta);
                    None
                }
                AppScreen::SongSelect if matches!(input, ScreenInput::Rescan) => {
                    if let Some(songs) = &mut self.songs {
                        songs.rescan();
                    }
                    None
                }
                AppScreen::SongSelect if let ScreenInput::ApproachRate(delta) = input => {
                    self.change_approach_rate(delta);
                    None
                }
                AppScreen::SongSelect => {
                    match common.and_then(|input| self.song_select.input(input, &self.song_layout))
                    {
                        // Back while loading cancels the load and stays.
                        Some(SongSelectAction::Back) if self.loading => {
                            self.play_request = None;
                            self.set_loading(false);
                            None
                        }
                        Some(SongSelectAction::Back) => Some(Nav::Pop),
                        // The footer's options open the settings (ADR-0210).
                        Some(SongSelectAction::Options) => {
                            open_panel = true;
                            None
                        }
                        Some(SongSelectAction::ToggleMod { column, index }) => {
                            self.toggle_mod(column, index);
                            let on = self.song_select.mods().is_active(column, index);
                            self.ui_sounds.push(if on {
                                crate::menu_sounds::MenuSound::ToggleOn
                            } else {
                                crate::menu_sounds::MenuSound::ToggleOff
                            });
                            None
                        }
                        Some(SongSelectAction::DeselectMods) => {
                            self.ui_sounds
                                .push(crate::menu_sounds::MenuSound::ToggleOff);
                            self.deselect_mods();
                            None
                        }
                        Some(SongSelectAction::ApplyPreset(index)) => {
                            self.ui_sounds
                                .push(crate::menu_sounds::MenuSound::ClickSoft);
                            self.apply_preset(index, now_ns);
                            None
                        }
                        Some(SongSelectAction::RemovePreset(index)) => {
                            self.remove_preset(index);
                            None
                        }
                        Some(SongSelectAction::PinPreset) => {
                            self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                            self.pin_preset(now_ns);
                            None
                        }
                        Some(SongSelectAction::RemovePresetSkin(index)) => {
                            self.ui_sounds
                                .push(crate::menu_sounds::MenuSound::ClickSoft);
                            self.remove_preset_skin(index);
                            None
                        }
                        Some(SongSelectAction::UpdatePreset(index)) => {
                            self.ui_sounds
                                .push(crate::menu_sounds::MenuSound::ClickSoft);
                            self.update_preset(index);
                            None
                        }
                        Some(SongSelectAction::ModSettings { column, index }) => {
                            self.show_mod_settings(column, index);
                            None
                        }
                        Some(SongSelectAction::RandomMods) => {
                            self.ui_sounds.push(crate::menu_sounds::MenuSound::Random);
                            self.random_mods();
                            None
                        }
                        Some(SongSelectAction::SetModSetting { row, value }) => {
                            self.ui_sounds.push(match value {
                                SettingValue::Toggle(true) => {
                                    crate::menu_sounds::MenuSound::ToggleOn
                                }
                                SettingValue::Toggle(false) => {
                                    crate::menu_sounds::MenuSound::ToggleOff
                                }
                                _ => crate::menu_sounds::MenuSound::SliderStep,
                            });
                            self.apply_setting(row, Some(value));
                            None
                        }
                        Some(SongSelectAction::ResetModSetting { row }) => {
                            self.ui_sounds
                                .push(crate::menu_sounds::MenuSound::ClickSoft);
                            self.apply_setting(row, None);
                            None
                        }
                        Some(SongSelectAction::ChooseFolder) => {
                            self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                            self.pick_folder();
                            None
                        }
                        Some(SongSelectAction::FiltersChanged) => {
                            // Dragging the star range steps like any slider.
                            self.ui_sounds
                                .push(if self.song_select.filter_bar().is_dragging() {
                                    crate::menu_sounds::MenuSound::SliderStep
                                } else {
                                    crate::menu_sounds::MenuSound::ClickSoft
                                });
                            self.save_filters();
                            None
                        }
                        Some(SongSelectAction::OpenScore { row }) => self.open_score(&row, now_ns),
                        Some(SongSelectAction::UseScoreMods { mods, rate }) => {
                            self.ui_sounds
                                .push(crate::menu_sounds::MenuSound::ClickSoft);
                            self.use_score_mods(mods, rate);
                            None
                        }
                        Some(SongSelectAction::ShowScoreReplay { row }) => {
                            self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                            self.show_score_replay(&row);
                            None
                        }
                        Some(SongSelectAction::Play { set, difficulty }) => {
                            if let Some(file) = self.file(set, difficulty) {
                                self.last_file = Some(file.clone());
                                self.last_title = self.beatmap_title(set, difficulty);
                                self.last_info = self.play_info(set, difficulty);
                                self.play_request = Some((set, difficulty));
                                self.last_play = Some((set, difficulty));
                                self.ui_sounds.push(crate::menu_sounds::MenuSound::Play);
                                self.set_loading(true);
                                self.enter_loader(set, difficulty, now_ns)
                            } else {
                                None
                            }
                        }
                        None => None,
                    }
                }
                AppScreen::Results(results) => {
                    let action = results_input(input)
                        .and_then(|input| results.input(input, &self.results_layout, now_ns));
                    match action {
                        // Back while loading cancels the load and stays.
                        Some(ResultsAction::Back) if self.loading => {
                            self.retry_request = false;
                            self.set_loading(false);
                            None
                        }
                        Some(ResultsAction::Back) => {
                            // After a play its track stops; a saved score opened from the
                            // song select goes back to its music playing on (ADR-0249).
                            self.track_stop = !results.viewed();
                            Some(Nav::Pop)
                        }
                        Some(ResultsAction::Retry) => {
                            if !self.loading && self.last_file.is_some() {
                                self.ui_sounds.push(crate::menu_sounds::MenuSound::Play);
                                self.retry_request = true;
                                self.set_loading(true);
                            }
                            None
                        }
                        // The replay file in the file manager (ADR-0248).
                        Some(ResultsAction::Export) => {
                            let id = results.data().id;
                            if let Some((_, path)) =
                                self.results_replays.iter().find(|(of, _)| *of == id)
                            {
                                crate::reveal::reveal(path.clone());
                            }
                            None
                        }
                        None => None,
                    }
                }
                // The play takes its input from the window's play host.
                AppScreen::Play(_) => None,
                AppScreen::Loader(_) => self.loader_input(input),
                AppScreen::SkinBuilder(_) => self.builder_input(input, now_ns),
                AppScreen::HudLayouts(_) => self.layouts_input(input, now_ns),
                // Takes its input before this.
                AppScreen::HudEditor(_) => None,
            };
            if open_panel {
                self.open_settings(now_ns);
            }
            if let Some(nav) = nav
                && self.navigate_screens(nav, now_ns) == Navigated::Exit
            {
                return Navigated::Exit;
            }
        }
        let blocked = self.settings_open()
            || self.welcome_open()
            || self.toolbar.popup_open()
            || self.notifications.panel.is_open()
            || self.menu_focus_lost();
        if let AppScreen::Menu(menu) = self.stack.top_mut() {
            if blocked {
                menu.cancel_pending_actions();
            } else if let Some(action) = menu.take_action(now_ns) {
                return self.act_on_main_menu(action, now_ns);
            }
        }
        Navigated::Stay
    }
}

/// Where the player goes when a play ends: the results of a passed play replace it, a
/// failed or quit play is popped back to the song select.
/// How long the texts fade in again after a language switch, ms at speed 1 (ADR-0210).
const TEXT_REFRESH_MS: f32 = 220.0;

/// The part of the storyboard out of a play the player left over which its picture stays
/// up and goes to black (ADR-0249).
const PLAY_SHOWN: f32 = 0.55;

/// How long a screen without a storyboard part fades (ADR-0210).
const UNCHOREOGRAPHED_FADE_MS: f32 = 300.0;
/// How long the play's interface takes to hide or come back (lazer's HUD overlay: 300 ms,
/// OutQuint).
const HUD_TOGGLE_NS: u64 = 300_000_000;
/// How long the music takes to go quieter or louder as the window loses or gets focus.
const UNFOCUSED_FADE_NS: u64 = 400_000_000;

/// How long a play's track may take to open.
const TRACK_TIMEOUT_NS: u64 = 10_000_000_000;

/// How long the mixer must have had no voice before a quit play's samples may go: longer
/// than any output buffer, so that it has taken every command queued before the stop.
const VOICES_IDLE_NS: u64 = 100_000_000;

/// How long the last picture of a play is kept for its way out: longer than the storyboard
/// at the slowest animation speed.
const LAST_PLAY_NS: u64 = 2_500_000_000;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/Containers/ScalingContainer.cs (TRANSITION_DURATION)
/// How long the scaled area takes to a new size or place, ms.
const SCALING_MS: f32 = 500.0;

/// Events of a tick the side-button filter keeps room for; one tick has far fewer.
const SIDE_FILTER_CAPACITY: usize = 256;

/// Texture ids the blurred backgrounds are drawn by: past any the registry hands out.
const BLUR_TEXTURES: [TextureId; 2] = [TextureId(u32::MAX - 1), TextureId(u32::MAX - 2)];

const GLASS_TEXTURES: [TextureId; 2] = [TextureId(u32::MAX - 3), TextureId(u32::MAX - 4)];
const LOADER_BLUR_TEXTURES: [TextureId; 2] = [TextureId(u32::MAX - 5), TextureId(u32::MAX - 6)];

/// How much of the theme's background covers the beatmap's under the results screen B.
const RESULTS_B_DIM: f32 = 0.72;

/// The longest a shown play's new look loads behind its old one before it takes over
/// whatever is missing (ADR-0202).
const INCOMING_MAX_WAIT_NS: u64 = 2_000_000_000;

/// The longest a new play's scene loads unseen before it shows whatever is missing
/// (ADR-0246): the play's clock runs meanwhile, inside its lead-in.
const SCENE_MAX_WAIT_NS: u64 = 1_000_000_000;

/// How long a new play's scene rises from black once loaded (ADR-0246).
const SCENE_REVEAL_NS: u64 = 250_000_000;

/// How long the HUD fades in after the scene is shown (ADR-0246).
const HUD_REVEAL_NS: u64 = 600_000_000;

/// How long a play's old look fades over its new one.
const LOOK_FADE_NS: u64 = 280_000_000;

/// The picture of the old look, for the renderer.
const LOOK_TEXTURE: TextureId = TextureId(u32::MAX - 10);

/// The Fluent key of a judgement row's label.
fn results_label_key(kind: StatKind) -> &'static str {
    match kind {
        StatKind::Great => "results-great-label",
        StatKind::Ok => "results-ok-label",
        StatKind::Meh => "results-meh-label",
        StatKind::Miss => "results-miss-label",
        StatKind::SliderTick => "results-slider-tick-label",
        StatKind::SliderEnd | StatKind::SliderTail => "results-slider-end-label",
        StatKind::SpinnerBonus => "results-spinner-bonus-label",
        StatKind::SpinnerSpin => "results-spinner-spin-label",
    }
}

#[cfg(test)]
mod settings_tests;

#[cfg(test)]
mod tests;

/// The hold of quick retry and quick exit the settings ask for, in nanoseconds.
fn hold_ns(settings: &Settings) -> u64 {
    (settings.gameplay.hold_to_confirm_ms.max(0.0) * 1e6) as u64
}
